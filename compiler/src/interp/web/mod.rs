//! The built-in phrases of the `web` module (`src/stdlib/web.huco`): HTTP/1.1
//! servers (`server`, `http`) and a client.
//!
//! A `WebServer` holds its server's number, and a `Request` its connection's.

mod http;
mod server;

use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Duration;

use super::value::{RecordShape, RecordValue, Value};
use http::Parts;

/// How long the client waits for a whole response.
const CLIENT_TIME: Duration = Duration::from_secs(30);

type Out = Result<Value, String>;

/// The web phrases; `None` for any other.
pub(crate) fn phrases(name: &str, a: &[Value]) -> Option<Out> {
    Some(match name {
        "web server on port _" => serve(&a[0], "127.0.0.1"),
        "public web server on port _" => serve(&a[0], "0.0.0.0"),
        "next request to _" => next_request(&a[0]),
        "reply to _ with _" => reply(&a[0], 200, "text/plain; charset=utf-8", text(&a[1])),
        "reply to _ with status _ and _" => match &a[1] {
            Value::Int(s) if (200..=599).contains(s) => reply(&a[0], *s, "text/plain; charset=utf-8", text(&a[2])),
            _ => Err("A status must be a whole number from 200 to 599.".into()),
        },
        "reply to _ with json of _" => reply(&a[0], 200, "application/json", &super::json::encode(&a[1])),
        "reply to _ with page _" => reply(&a[0], 200, "text/html; charset=utf-8", text(&a[1])),
        "contents of url _" => get(text(&a[0])),
        "response to posting _ to url _" => post(text(&a[0]), text(&a[1])),
        _ => return None,
    })
}

fn text(v: &Value) -> &str {
    match v {
        Value::Text(t) => t,
        _ => "",
    }
}

fn record(ty: &str, fields: &[(&str, Value)]) -> Value {
    let shape = Rc::new(RecordShape { ty: ty.to_string(), choice: None, fields: fields.iter().map(|(n, _)| n.to_string()).collect() });
    Value::Record(Rc::new(RecordValue { shape, values: fields.iter().map(|(_, v)| v.clone()).collect() }))
}

fn field(v: &Value, name: &str) -> Option<i64> {
    match v {
        Value::Record(r) => match r.field(name) {
            Some(Value::Int(i)) => Some(*i),
            _ => None,
        },
        _ => None,
    }
}

fn serve(port: &Value, host: &str) -> Out {
    let Value::Int(port) = port else { return Err("A port must be a whole number.".into()) };
    let port = u16::try_from(*port).map_err(|_| format!("{port} can't be a port: ports go from 0 to 65535."))?;
    let (id, actual) = server::start(host, port)?;
    Ok(record("WebServer", &[("port", Value::Int(i64::from(actual))), ("listener", Value::Int(id))]))
}

fn next_request(web_server: &Value) -> Out {
    let id = field(web_server, "listener").ok_or("This is not a web server.")?;
    let (parts, connection) = server::next(id)?;
    Ok(request(parts, connection))
}

fn request(p: Parts, connection: i64) -> Value {
    let map = |pairs: Vec<(String, String)>| Value::Map(Rc::new(pairs.into_iter().map(|(k, v)| (Value::text(k), Value::text(v))).collect()));
    record(
        "Request",
        &[
            ("method", Value::text(p.method)),
            ("path", Value::text(p.path)),
            ("query", map(p.query)),
            ("headers", map(p.headers)),
            ("body", Value::text(p.body)),
            ("connection", Value::Int(connection)),
        ],
    )
}

fn reply(request: &Value, status: i64, kind: &str, body: &str) -> Out {
    let connection = field(request, "connection").ok_or("This is not a request.")?;
    server::reply(connection, status, kind, body)?;
    Ok(Value::Nothing)
}

fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| ureq::Agent::config_builder().timeout_global(Some(CLIENT_TIME)).build().into())
}

fn get(url: &str) -> Out {
    let response = agent().get(url).call().map_err(|e| web_error(url, &e))?;
    read_response(url, response)
}

fn post(body: &str, url: &str) -> Out {
    let kind = if serde_json::from_str::<serde_json::Value>(body).is_ok() { "application/json" } else { "text/plain; charset=utf-8" };
    let response = agent().post(url).header("Content-Type", kind).send(body).map_err(|e| web_error(url, &e))?;
    read_response(url, response)
}

fn read_response(url: &str, mut response: ureq::http::Response<ureq::Body>) -> Out {
    response.body_mut().read_to_string().map(Value::text).map_err(|e| web_error(url, &e))
}

fn web_error(url: &str, e: &ureq::Error) -> String {
    let url = shown(url);
    match e {
        ureq::Error::StatusCode(code) => format!("The web server at {url} answered with status {code}."),
        other => format!("{url} could not be reached: {other}."),
    }
}

/// A URL for messages, without a user name or password in it.
fn shown(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else { return url.to_string() };
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    match rest[..host_end].rfind('@') {
        Some(at) => format!("{scheme}://{}", &rest[at + 1..]),
        None => url.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpStream;

    fn port_of(server: &Value) -> u16 {
        u16::try_from(field(server, "port").expect("port")).expect("a port")
    }

    fn ask(port: u16, raw: &[u8]) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connects");
        s.write_all(raw).expect("writes");
        let mut answer = String::new();
        s.read_to_string(&mut answer).expect("reads");
        answer
    }

    #[test]
    fn serves_a_request_and_its_reply_once() {
        let server = serve(&Value::Int(0), "127.0.0.1").expect("serves");
        let port = port_of(&server);
        let client = std::thread::spawn(move || ask(port, b"POST /a%20b?x=1 HTTP/1.1\r\nContent-Length: 5\r\n\r\nhello"));
        let request = next_request(&server).expect("a request");
        let Value::Record(r) = &request else { panic!("not a record") };
        assert_eq!(r.field("path").map(super::super::value::text_form).as_deref(), Some("/a b"));
        assert_eq!(r.field("body").map(super::super::value::text_form).as_deref(), Some("hello"));
        reply(&request, 201, "text/plain", "made").expect("replies");
        assert!(reply(&request, 200, "text/plain", "again").is_err());
        let answer = client.join().expect("client");
        assert!(answer.starts_with("HTTP/1.1 201 Created\r\n") && answer.ends_with("\r\n\r\nmade"), "{answer}");
    }

    #[test]
    fn a_silent_client_holds_up_nobody_and_bad_requests_get_400() {
        let server = serve(&Value::Int(0), "127.0.0.1").expect("serves");
        let port = port_of(&server);
        let silent = TcpStream::connect(("127.0.0.1", port)).expect("connects");
        let bad = std::thread::spawn(move || ask(port, b"nonsense\r\n\r\n"));
        assert!(bad.join().expect("bad client").starts_with("HTTP/1.1 400"));
        let good = std::thread::spawn(move || ask(port, b"GET / HTTP/1.1\r\n\r\n"));
        let request = next_request(&server).expect("the good request");
        reply(&request, 204, "text/plain", "ignored").expect("replies");
        assert_eq!(good.join().expect("good client"), "HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
        drop(silent);
    }

    #[test]
    fn statuses_outside_200_to_599_are_refused() {
        let fake = record("Request", &[("connection", Value::Int(-1))]);
        assert!(phrases("reply to _ with status _ and _", &[fake.clone(), Value::Int(101), Value::text("x")]).is_some_and(|r| r.is_err()));
        assert!(phrases("reply to _ with status _ and _", &[fake, Value::Int(600), Value::text("x")]).is_some_and(|r| r.is_err()));
    }

    #[test]
    fn urls_in_messages_lose_their_passwords() {
        assert_eq!(shown("https://ann:secret@example.com/x?y=1"), "https://example.com/x?y=1");
        assert_eq!(shown("https://example.com/a@b"), "https://example.com/a@b");
        assert_eq!(shown("not a url"), "not a url");
    }
}
