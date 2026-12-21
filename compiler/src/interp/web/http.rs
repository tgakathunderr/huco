//! Reading HTTP/1 requests and writing replies, with limits: a request's head is
//! at most 64 KiB, its body at most 16 MiB (sent with a Content-Length), and the
//! whole request must arrive within 30 seconds, however slowly it trickles in.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

const MAX_HEAD: usize = 64 * 1024;
const MAX_BODY: usize = 16 * 1024 * 1024;
/// How long a client has to send a whole request.
pub(super) const REQUEST_TIME: Duration = Duration::from_secs(30);

/// A request as read: method, path, query, headers and body.
pub(super) struct Parts {
    pub method: String,
    pub path: String,
    pub query: Vec<(String, String)>,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

/// Reads from a connection until a deadline: each read may wait only for the
/// time that is left.
pub(super) struct Deadline<'s> {
    pub stream: &'s TcpStream,
    pub until: Instant,
}

impl Read for Deadline<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "the request took too long to arrive"));
        }
        self.stream.set_read_timeout(Some(left))?;
        let mut stream = self.stream;
        stream.read(buf)
    }
}

/// Reads one request.
pub(super) fn read_request(input: impl Read) -> Result<Parts, String> {
    let mut reader = BufReader::new(input);
    let mut head = 0;
    let mut line = String::new();
    next_line(&mut reader, &mut line, &mut head)?;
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
        next_line(&mut reader, &mut line, &mut head)?;
        let l = line.trim_end_matches(['\r', '\n']);
        if l.is_empty() {
            break;
        }
        let (name, value) = l.split_once(':').ok_or("A header of the request has no `:`.")?;
        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
    }
    let body = read_body(&mut reader, &headers)?;
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    Ok(Parts { method, path: decode(path), query: query_pairs(query), headers, body })
}

/// Reads a line of the head, counting it against the head's limit.
fn next_line(reader: &mut impl BufRead, line: &mut String, head: &mut usize) -> Result<(), String> {
    line.clear();
    let room = MAX_HEAD.saturating_sub(*head) as u64 + 1;
    let n = reader.by_ref().take(room).read_line(line).map_err(|e| format!("The request could not be read: {e}."))?;
    *head += n;
    if n == 0 || *head > MAX_HEAD || !line.ends_with('\n') {
        return Err("The request's head is missing or too long.".into());
    }
    Ok(())
}

/// The body, as long as its Content-Length says (none without one).
fn read_body(reader: &mut impl Read, headers: &[(String, String)]) -> Result<String, String> {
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

/// Undoes `%XX` and `+` in a part of a URL. A `%` not followed by two hex digits
/// stays as it is. The result may contain anything, `..` and `/` included.
pub(super) fn decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let hex = |b: u8| char::from(b).to_digit(16).and_then(|d| u8::try_from(d).ok());
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match (bytes[i], bytes.get(i + 1).copied().and_then(hex), bytes.get(i + 2).copied().and_then(hex)) {
            (b'+', _, _) => out.push(b' '),
            (b'%', Some(high), Some(low)) => {
                out.push(high * 16 + low);
                i += 2;
            }
            (b, _, _) => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Writes a reply and closes the connection. 204 and 304 replies have no body.
pub(super) fn respond(stream: &mut TcpStream, status: i64, kind: &str, body: &str) -> std::io::Result<()> {
    let _ = stream.set_write_timeout(Some(REQUEST_TIME));
    let head = if matches!(status, 204 | 304) {
        format!("HTTP/1.1 {status} {}\r\nConnection: close\r\n\r\n", reason(status))
    } else {
        format!("HTTP/1.1 {status} {}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", reason(status), body.len())
    };
    stream.write_all(head.as_bytes())?;
    if !matches!(status, 204 | 304) {
        stream.write_all(body.as_bytes())?;
    }
    stream.flush()
}

fn reason(status: i64) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        301 => "Moved Permanently",
        302 => "Found",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Status",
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
        assert_eq!(decode("%+4"), "% 4");
        assert_eq!(decode("%2e%2E"), "..");
    }

    #[test]
    fn reads_a_request() {
        let raw = b"POST /add%20one?x=1&y=two+words HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\n\r\nhello";
        let parts = read_request(&raw[..]).expect("a request");
        assert_eq!((parts.method.as_str(), parts.path.as_str(), parts.body.as_str()), ("POST", "/add one", "hello"));
        assert_eq!(parts.query, [("x".to_string(), "1".to_string()), ("y".to_string(), "two words".to_string())]);
        assert_eq!(parts.headers[0], ("host".to_string(), "x".to_string()));
    }

    #[test]
    fn refuses_what_breaks_the_limits() {
        let long_head = format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(MAX_HEAD));
        let cases: [&[u8]; 6] = [
            b"nonsense\r\n\r\n",
            b"GET / HTTP/2\r\n\r\n",
            b"GET / HTTP/1.1\r\nno colon\r\n\r\n",
            b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n",
            b"POST / HTTP/1.1\r\nContent-Length: 99999999999\r\n\r\n",
            long_head.as_bytes(),
        ];
        for raw in cases {
            assert!(read_request(raw).is_err(), "{}", String::from_utf8_lossy(&raw[..raw.len().min(60)]));
        }
        assert!(read_request(&b"POST / HTTP/1.1\r\nContent-Length: 9\r\n\r\nshort"[..]).is_err());
    }
}
