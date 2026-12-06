//! A request, as little of HTTP/1.1 (RFC 9112) as a browser needs to look: a head of 8 kB at most, a body of 64 bytes at most, one request per connection.
use std::io::Read;
use std::time::Instant;

pub const HEAD: usize = 8 << 10;
pub const BODY: usize = 64;
#[derive(Debug, Default, PartialEq)]
pub struct Request {
    pub post: bool,
    pub path: String,
    pub host: String,
    pub origin: String,
    pub cookie: String,
    /// What the browser says that it is.
    pub agent: String,
    pub body: Vec<u8>,
}
fn token(b: &[u8]) -> bool {
    !b.is_empty() && b.iter().all(|c| c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(c))
}
/// The head of `b`: the request without its body, and how long that is. None: there is more to come. An error: the status that it gets.
pub fn parse(b: &[u8]) -> Result<Option<(Request, usize, usize)>, u16> {
    let Some(end) = b.windows(4).position(|w| w == b"\r\n\r\n") else {
        return if b.len() > HEAD { Err(431) } else { Ok(None) };
    };
    if end > HEAD {
        return Err(431);
    }
    let text = std::str::from_utf8(&b[..end]).map_err(|_| 400u16)?;
    let mut lines = text.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (Some(m), Some(path), Some(v), None) = (first.next(), first.next(), first.next(), first.next()) else { return Err(400) };
    if !matches!(v, "HTTP/1.1" | "HTTP/1.0") {
        return Err(505);
    }
    let mut r = Request { post: m == "POST", path: path.into(), ..Default::default() };
    if !matches!(m, "GET" | "POST") {
        return Err(405);
    }
    let mut body = None;
    for l in lines {
        let (k, v) = l.split_once(':').ok_or(400u16)?;
        // (a name with a blank behind it is how requests are smuggled)
        if !token(k.as_bytes()) || v.bytes().any(|c| c < 32 && c != 9 || c == 127) {
            return Err(400);
        }
        let v = v.trim_matches([' ', '\t']);
        let to = match &*k.to_ascii_lowercase() {
            "host" => &mut r.host,
            "origin" => &mut r.origin,
            "cookie" => &mut r.cookie,
            "user-agent" => &mut r.agent,
            "transfer-encoding" => return Err(501),
            "content-length" => {
                let n = v.parse::<usize>().ok().filter(|_| v.bytes().all(|c| c.is_ascii_digit())).ok_or(400u16)?;
                if body.is_some_and(|b| b != n) {
                    return Err(400);
                }
                if n > BODY {
                    return Err(413);
                }
                body = Some(n);
                continue;
            }
            _ => continue,
        };
        if !to.is_empty() {
            return Err(400);
        }
        *to = v.into()
    }
    Ok(Some((r, end + 4, body.unwrap_or(0))))
}
/// Reads one; whoever takes longer than until `end` is not waited for. An error of 0: nobody is there any more.
pub fn read(s: &mut impl Read, end: Instant) -> Result<Request, u16> {
    let mut b = vec![];
    let mut part = [0u8; 2048];
    loop {
        if let Some((mut r, at, n)) = parse(&b)?
            && b.len() >= at + n
        {
            r.body = b[at..at + n].to_vec();
            return Ok(r);
        }
        if Instant::now() >= end {
            return Err(408);
        }
        match s.read(&mut part) {
            Ok(0) => return Err(0),
            Ok(n) => b.extend(&part[..n]),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted) => {}
            Err(_) => return Err(0),
        }
        if b.len() > HEAD + BODY + part.len() {
            return Err(431);
        }
    }
}
/// A cookie of the request.
pub fn cookie<'a>(all: &'a str, name: &str) -> &'a str {
    all.split(';').filter_map(|c| c.trim().split_once('=')).find(|c| c.0 == name).map_or("", |c| c.1)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn status(s: &str) -> u16 {
        parse(s.as_bytes()).err().unwrap_or(200)
    }
    #[test]
    fn what_is_read() {
        let (r, at, n) = parse(b"POST /enter HTTP/1.1\r\nHost: a:1\r\nOrigin: https://a:1\r\nContent-Length: 2\r\nCookie: x=1; pounce=abc\r\n\r\nhi").unwrap().unwrap();
        assert!(r.post && r.path == "/enter" && r.host == "a:1" && n == 2 && cookie(&r.cookie, "pounce") == "abc" && cookie(&r.cookie, "y").is_empty());
        assert_eq!(at, 100);
        let mut b: &[u8] = b"POST /enter HTTP/1.1\r\nContent-Length: 2\r\n\r\nhi and more";
        assert_eq!(read(&mut b, Instant::now() + std::time::Duration::from_secs(1)).unwrap().body, b"hi");
        assert_eq!(read(&mut &b"GET / HT"[..], Instant::now() + std::time::Duration::from_secs(1)), Err(0));
        assert_eq!(read(&mut &b"GET / HT"[..], Instant::now()), Err(408));
    }
    #[test]
    fn what_is_refused() {
        for (s, want) in [
            ("GET / HTTP/2\r\n\r\n", 505),
            ("PUT / HTTP/1.1\r\n\r\n", 405),
            ("GET  / HTTP/1.1\r\n\r\n", 400),
            ("GET / HTTP/1.1\r\nno colon\r\n\r\n", 400),
            ("GET / HTTP/1.1\r\nHost : a\r\n\r\n", 400),
            ("GET / HTTP/1.1\r\nHost: a\r\nHost: b\r\n\r\n", 400),
            ("POST / HTTP/1.1\r\nContent-Length: 2\r\nContent-Length: 3\r\n\r\n", 400),
            ("POST / HTTP/1.1\r\nContent-Length: +2\r\n\r\n", 400),
            ("POST / HTTP/1.1\r\nContent-Length: 65\r\n\r\n", 413),
            ("POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n", 501),
        ] {
            assert_eq!(status(s), want, "{s}")
        }
        assert_eq!(parse(&[b'a'; HEAD]), Ok(None));
        assert_eq!(parse(&[b'a'; HEAD + 1]), Err(431));
        assert_eq!(parse(b"GET / HTTP/1.1\r\nA: \xff\r\n\r\n"), Err(400));
    }
}
