//! The built-in phrases of the `web` module (`src/stdlib/web.huco`): a small
//! HTTP/1.1 server, one request at a time, and a client.
//!
//! Servers and the connections of requests not yet replied to are kept here, by
//! number; a `WebServer` and a `Request` hold those numbers. Requests are read
//! with limits (headers 64 KiB, bodies 16 MiB, 30 seconds), and a request that
//! breaks them, or isn't HTTP, gets `400 Bad Request` without reaching the program.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use super::value::{RecordShape, RecordValue, Value};

const MAX_HEAD: usize = 64 * 1024;
const MAX_BODY: usize = 16 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Web {
    servers: HashMap<i64, TcpListener>,
    open: HashMap<i64, TcpStream>,
    next: i64,
}

fn web() -> &'static Mutex<Web> {
    static WEB: OnceLock<Mutex<Web>> = OnceLock::new();
    WEB.get_or_init(Mutex::default)
}

type Out = Result<Value, String>;

/// The web phrases; `None` for any other.
pub(crate) fn phrases(name: &str, a: &[Value]) -> Option<Out> {
    Some(match name {
        "web server on port _" => serve(&a[0], "127.0.0.1"),
        "public web server on port _" => serve(&a[0], "0.0.0.0"),
        "next request to _" => next_request(&a[0]),
        "reply to _ with _" => reply(&a[0], 200, "text/plain; charset=utf-8", text(&a[1])),
        "reply to _ with status _ and _" => match &a[1] {
            Value::Int(s) if (100..=599).contains(s) => reply(&a[0], *s, "text/plain; charset=utf-8", text(&a[2])),
            _ => Err("A status must be a whole number from 100 to 599.".into()),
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
    let listener = TcpListener::bind((host, port)).map_err(|e| format!("Port {port} could not be opened: {e}."))?;
    let actual = listener.local_addr().map(|a| i64::from(a.port())).unwrap_or(i64::from(port));
    let mut web = web().lock().map_err(|_| "The web server stopped working.".to_string())?;
    web.next += 1;
    let id = web.next;
    web.servers.insert(id, listener);
    Ok(record("WebServer", &[("port", Value::Int(actual)), ("listener", Value::Int(id))]))
}

fn next_request(server: &Value) -> Out {
    let id = field(server, "listener").ok_or("This is not a web server.")?;
    let listener = {
        let web = web().lock().map_err(|_| "The web server stopped working.".to_string())?;
        web.servers.get(&id).ok_or("This web server is not running.")?.try_clone().map_err(|e| e.to_string())?
    };
    loop {
        let (mut stream, _) = listener.accept().map_err(|e| format!("The web server could not take a request: {e}."))?;
        let _ = stream.set_read_timeout(Some(TIMEOUT));
        let _ = stream.set_write_timeout(Some(TIMEOUT));
        match read_request(&mut stream) {
            Ok(parts) => {
                let mut web = web().lock().map_err(|_| "The web server stopped working.".to_string())?;
                web.next += 1;
                let connection = web.next;
                web.open.insert(connection, stream);
                return Ok(request(parts, connection));
            }
            Err(problem) => {
                let _ = respond(&mut stream, 400, "text/plain; charset=utf-8", &problem);
            }
        }
    }
}

/// A request as read: method, path, query, headers and body.
struct Parts {
    method: String,
    path: String,
    query: Vec<(String, String)>,
    headers: Vec<(String, String)>,
    body: String,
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

fn read_request(stream: &mut TcpStream) -> Result<Parts, String> {
    let mut reader = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);
    let mut head = 0;
    let mut line = String::new();
    let mut next_line = |reader: &mut BufReader<TcpStream>, line: &mut String| -> Result<(), String> {
        line.clear();
        let n = reader.by_ref().take((MAX_HEAD - head) as u64 + 1).read_line(line).map_err(|e| format!("The request could not be read: {e}."))?;
        head += n;
        if n == 0 || head > MAX_HEAD || !line.ends_with('\n') {
            return Err("The request's head is missing or too long.".into());
        }
        Ok(())
    };
    next_line(&mut reader, &mut line)?;
    let mut words = line.split_whitespace();
    let (Some(method), Some(target), Some(version)) = (words.next(), words.next(), words.next()) else {
        return Err("This is not an HTTP request.".into());
    };
    if !version.starts_with("HTTP/1.") {
        return Err("Only HTTP/1 requests are understood.".into());
    }
    let (method, target) = (method.to_string(), target.to_string());
    let mut headers = Vec::new();
    loop {
        next_line(&mut reader, &mut line)?;
        let l = line.trim_end_matches(['\r', '\n']);
        if l.is_empty() {
            break;
        }
        let (name, value) = l.split_once(':').ok_or("A header of the request has no `:`.")?;
        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
    }
    let body = read_body_of(&mut reader, &headers)?;
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    Ok(Parts { method, path: decode(path), query: query_pairs(query), headers, body })
}

/// The body, as long as its Content-Length says (none without one).
fn read_body_of(reader: &mut impl Read, headers: &[(String, String)]) -> Result<String, String> {
    if headers.iter().any(|(n, v)| n == "transfer-encoding" && !v.eq_ignore_ascii_case("identity")) {
        return Err("Request bodies must be sent with a Content-Length.".into());
    }
    let length = match headers.iter().find(|(n, _)| n == "content-length") {
        Some((_, v)) => v.parse::<usize>().map_err(|_| "The Content-Length is not a number.")?,
        None => 0,
    };
    if length > MAX_BODY {
        return Err("The request's body is too big.".into());
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).map_err(|e| format!("The request's body could not be read: {e}."))?;
    String::from_utf8(body).map_err(|_| "The request's body is not UTF-8 text.".into())
}

/// `a=1&b=two+words` as pairs, decoded.
fn query_pairs(query: &str) -> Vec<(String, String)> {
    let pair = |p: &str| {
        let (k, v) = p.split_once('=').unwrap_or((p, ""));
        (decode(k), decode(v))
    };
    query.split('&').filter(|p| !p.is_empty()).map(pair).collect()
}

/// Undoes `%XX` and `+` in a part of a URL.
fn decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                match u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("zz"), 16) {
                    Ok(b) => {
                        out.push(b);
                        i += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn reply(request: &Value, status: i64, kind: &str, body: &str) -> Out {
    let connection = field(request, "connection").ok_or("This is not a request.")?;
    let stream = web().lock().map_err(|_| "The web server stopped working.".to_string())?.open.remove(&connection);
    let mut stream = stream.ok_or("This request has already been replied to.")?;
    // The client may have gone; that is no failure of the program.
    let _ = respond(&mut stream, status, kind, body);
    Ok(Value::Nothing)
}

fn respond(stream: &mut TcpStream, status: i64, kind: &str, body: &str) -> std::io::Result<()> {
    let head = format!("HTTP/1.1 {status} {}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", reason(status), body.len());
    stream.write_all(head.as_bytes())?;
    stream.write_all(body.as_bytes())?;
    stream.flush()
}

fn reason(status: i64) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        301 => "Moved Permanently",
        302 => "Found",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        500 => "Internal Server Error",
        _ => "Status",
    }
}

fn get(url: &str) -> Out {
    let response = ureq::get(url).call().map_err(|e| web_error(url, &e))?;
    read_body(url, response)
}

fn post(body: &str, url: &str) -> Out {
    let kind = if serde_json::from_str::<serde_json::Value>(body).is_ok() { "application/json" } else { "text/plain; charset=utf-8" };
    let response = ureq::post(url).header("Content-Type", kind).send(body).map_err(|e| web_error(url, &e))?;
    read_body(url, response)
}

fn read_body(url: &str, mut response: ureq::http::Response<ureq::Body>) -> Out {
    response.body_mut().read_to_string().map(Value::text).map_err(|e| web_error(url, &e))
}

fn web_error(url: &str, e: &ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(code) => format!("The web server at {url} answered with status {code}."),
        other => format!("{url} could not be reached: {other}."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_url_parts() {
        assert_eq!(decode("a+b%20c%2Fd"), "a b c/d");
        assert_eq!(decode("100%"), "100%");
        assert_eq!(decode("%zz"), "%zz");
    }

    #[test]
    fn serves_a_request_and_its_reply() {
        let server = serve(&Value::Int(0), "127.0.0.1").expect("serves");
        let port = field(&server, "port").expect("port");
        let client = std::thread::spawn(move || {
            let mut s = TcpStream::connect(("127.0.0.1", u16::try_from(port).unwrap_or(0))).expect("connects");
            s.write_all(b"POST /add%20one?x=1&y=two+words HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\n\r\nhello").expect("writes");
            let mut reply = String::new();
            s.read_to_string(&mut reply).expect("reads");
            reply
        });
        let request = next_request(&server).expect("a request");
        let Value::Record(r) = &request else { panic!("not a record") };
        assert_eq!(r.field("path").map(super::super::value::text_form).as_deref(), Some("/add one"));
        assert_eq!(r.field("body").map(super::super::value::text_form).as_deref(), Some("hello"));
        let Some(Value::Map(query)) = r.field("query") else { panic!("no query") };
        assert_eq!(super::super::value::text_form(&query[1].1), "two words");
        reply(&request, 201, "text/plain", "made").expect("replies");
        assert!(reply(&request, 200, "text/plain", "again").is_err());
        let answer = client.join().expect("client");
        assert!(answer.starts_with("HTTP/1.1 201 Created\r\n") && answer.ends_with("\r\n\r\nmade"), "{answer}");
    }

    #[test]
    fn a_bad_request_gets_400_and_the_server_waits_for_the_next() {
        let server = serve(&Value::Int(0), "127.0.0.1").expect("serves");
        let port = u16::try_from(field(&server, "port").expect("port")).unwrap_or(0);
        let client = std::thread::spawn(move || {
            let mut bad = TcpStream::connect(("127.0.0.1", port)).expect("connects");
            bad.write_all(b"nonsense\r\n\r\n").expect("writes");
            let mut answer = String::new();
            bad.read_to_string(&mut answer).expect("reads");
            let mut good = TcpStream::connect(("127.0.0.1", port)).expect("connects");
            good.write_all(b"GET / HTTP/1.1\r\n\r\n").expect("writes");
            let mut ok = String::new();
            good.read_to_string(&mut ok).expect("reads");
            (answer, ok)
        });
        let request = next_request(&server).expect("the good request");
        reply(&request, 200, "text/plain", "hi").expect("replies");
        let (bad, good) = client.join().expect("client");
        assert!(bad.starts_with("HTTP/1.1 400"), "{bad}");
        assert!(good.ends_with("hi"), "{good}");
    }
}
