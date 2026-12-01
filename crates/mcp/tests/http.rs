//! HTTP transport: rows 81 to 89 of mcp-spec.md 19.3, and abuse of the HTTP layer itself.
mod common;
use common::*;
use pn_mcp::testing::{HttpLink, HttpReply};
use pn_mcp::*;
use serde_json::{Value, json};
use std::io::{BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

const TOKEN: &str = "0123456789abcdef0123456789abcdef";
fn start(cfg: HttpConfig) -> (HttpServer, HttpLink, std::sync::Arc<Probe>) {
    let (srv, probe) = server(fast());
    let h = HttpServer::start(&srv, cfg).unwrap();
    let link = HttpLink::new(h.addr(), h.token());
    (h, link, probe)
}
fn open() -> HttpConfig {
    HttpConfig { token: None, ..HttpConfig::default() }
}
fn list() -> Value {
    modern(1, "tools/list", json!({}))
}
/// Posts `m` with some headers replaced, or removed by an empty value.
fn post(link: &HttpLink, m: &Value, change: &[(&str, &str)]) -> HttpReply {
    post_raw(link, m.to_string().as_bytes(), &link.headers(m), change)
}
fn post_raw(link: &HttpLink, body: &[u8], headers: &[(String, String)], change: &[(&str, &str)]) -> HttpReply {
    let mut h = headers.to_vec();
    for (k, v) in change {
        h.retain(|x| !x.0.eq_ignore_ascii_case(k));
        if !v.is_empty() {
            h.push((k.to_string(), v.to_string()));
        }
    }
    http_raw(link.addr, &link.raw("POST", &h, body))
}
/// Sends bytes, returns everything until the server closes.
fn talk(addr: SocketAddr, bytes: &[u8]) -> String {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(LONG)).unwrap();
    let _ = s.write_all(bytes);
    let mut out = vec![];
    let _ = s.read_to_end(&mut out);
    String::from_utf8_lossy(&out).into_owned()
}
fn status(reply: &str) -> u16 {
    reply.split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0)
}

#[test]
fn t81_host_and_origin() {
    let (_h, link, _) = start(open());
    let port = link.addr.port();
    let host = |h: &str| {
        let m = list();
        let raw = String::from_utf8(link.raw("POST", &link.headers(&m), m.to_string().as_bytes())).unwrap();
        http_raw(link.addr, raw.replace(&format!("Host: {}", link.addr), h).as_bytes())
    };
    for good in [format!("127.0.0.1:{port}"), format!("localhost:{port}"), format!("LOCALHOST:{port}"), format!("[::1]:{port}")] {
        assert_eq!(host(&format!("Host: {good}")).status, 200, "{good}");
    }
    for bad in [
        "Host: evil.example.com".to_string(),
        format!("Host: evil.example.com:{port}"),
        "Host: localhost".into(),
        "Host: 127.0.0.1:1".into(),
        "X: y".into(),
        format!("Host: 127.0.0.1:{port}\r\nHost: evil"),
        format!("Host: 127.0.0.1:{port}.evil.com"),
    ] {
        let r = host(&bad);
        assert_eq!(r.status, 403, "{bad}");
        assert!(r.messages[0]["error"]["code"] == -32600 && r.messages[0].get("id").is_none());
    }
    for (o, want) in [
        ("http://evil.example.com", 403),
        ("null", 403),
        ("http://localhost.evil.com", 403),
        ("http://localhost:1:2", 403),
        ("file://", 403),
        ("http://user@localhost", 403),
        (&format!("http://localhost:{port}"), 200),
        ("https://127.0.0.1", 200),
        ("http://[::1]:6274", 200),
    ] {
        assert_eq!(post(&link, &list(), &[("Origin", o)]).status, want, "{o}");
    }
}
#[test]
fn t82_token() {
    let (h, link, _) = start(HttpConfig { token: Some(TOKEN.into()), ..HttpConfig::default() });
    assert_eq!(h.token(), Some(TOKEN));
    assert_eq!(post(&link, &list(), &[]).status, 200);
    assert_eq!(post(&link, &list(), &[("Authorization", &format!("bearer  {TOKEN}"))]).status, 200);
    for bad in ["", "Bearer wrong", "Bearer", &format!("Basic {TOKEN}"), &format!("Bearer {TOKEN}x"), TOKEN] {
        let r = post(&link, &list(), &[("Authorization", bad)]);
        assert_eq!((r.status, r.header("WWW-Authenticate")), (401, Some("Bearer")), "{bad}");
    }
    for p in [
        "/.well-known/oauth-protected-resource",
        "/.well-known/oauth-protected-resource/mcp",
        "/.well-known/oauth-authorization-server",
        "/",
        "/mcp/",
        "/other",
    ] {
        assert_eq!(status(&talk(link.addr, format!("GET {p} HTTP/1.1\r\nHost: {}\r\n\r\n", link.addr).as_bytes())), 404, "{p}");
    }
    // Every other method is guarded as well.
    for m in ["GET", "DELETE", "OPTIONS"] {
        assert_eq!(status(&talk(link.addr, format!("{m} /mcp HTTP/1.1\r\nHost: {}\r\n\r\n", link.addr).as_bytes())), 401);
    }
    assert!(
        HttpServer::start(&server(fast()).0, HttpConfig { addr: ([0, 0, 0, 0], 0).into(), ..HttpConfig::default() }).is_err(),
        "loopback only"
    );
    let dir = std::env::temp_dir().join(format!("pn-mcp-token-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let t = load_token(&dir.join("token")).unwrap();
    assert!(t.len() == 64 && load_token(&dir.join("token")).unwrap() == t);
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(dir.join("token")).unwrap().permissions()) & 0o777, 0o600);
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn t83_content_type_and_options() {
    let (_h, link, _) = start(open());
    for (ct, want) in [
        ("text/plain", 415),
        ("", 415),
        ("application/x-www-form-urlencoded", 415),
        ("application/json; charset=utf-8", 200),
        ("APPLICATION/JSON", 200),
        ("application/jsonx", 415),
    ] {
        assert_eq!(post(&link, &list(), &[("Content-Type", ct)]).status, want, "{ct}");
    }
    let r = talk(
        link.addr,
        format!(
            "OPTIONS /mcp HTTP/1.1\r\nHost: {}\r\nOrigin: http://localhost:1\r\nAccess-Control-Request-Method: POST\r\n\r\n",
            link.addr
        )
        .as_bytes(),
    );
    assert!(status(&r) == 405 && r.contains("Allow: ") && !r.to_lowercase().contains("access-control"), "{r}");
}
#[test]
fn t84_85_headers() {
    let (_h, link, _) = start(open());
    let m = call(1, "echo", json!({"text": "x"}));
    let b64 = |s: &str| format!("=?base64?{}?=", pn_base::base64_encode(s.as_bytes()));
    let cases = [
        (vec![("Mcp-Method", "")], 400),
        (vec![("Mcp-Method", "tools/list")], 400),
        (vec![("Mcp-Method", "Tools/call")], 400),
        (vec![("Mcp-Name", "")], 400),
        (vec![("Mcp-Name", "other")], 400),
        (vec![("MCP-Protocol-Version", "")], 400),
        (vec![("MCP-Protocol-Version", "2025-11-25")], 400),
        (vec![("mcp-METHOD", "tools/call"), ("MCP-name", "   echo  ")], 200),
    ];
    for (h, want) in cases {
        let r = post(&link, &m, &h);
        assert_eq!(r.status, want, "{h:?}");
        if want == 400 {
            assert!(r.messages[0]["error"]["code"] == -32020 && r.messages[0]["id"] == 1, "{}", r.messages[0]);
        }
    }
    for (name, want) in [
        (b64("echo"), 200),
        (b64("other"), 400),
        ("=?base64?****?=".into(), 400),
        ("=?base64?ZWNobw?=".into(), 400),
        ("=?BASE64?ZWNobw==?=".into(), 400),
        ("=?base64?/w==?=".into(), 400),
    ] {
        assert_eq!(post(&link, &m, &[("Mcp-Name", &name)]).status, want, "{name}");
    }
    // A name outside ASCII arrives encoded and is then simply unknown.
    let r = post(&link, &modern(1, "tools/call", json!({"name": "Hello, 世界"})), &[]);
    assert_eq!((r.status, &r.messages[0]["error"]["code"]), (200, &json!(-32602)));
    // Header and body disagree about the version: mismatch; both agree on an unknown one: unsupported.
    let mut v = list();
    v["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"] = json!("2027-03-30");
    let r = post(&link, &v, &[("MCP-Protocol-Version", "2026-07-28")]);
    assert_eq!((r.status, &r.messages[0]["error"]["code"]), (400, &json!(-32020)));
    let r = post(&link, &v, &[]);
    assert_eq!((r.status, &r.messages[0]["error"]["code"]), (400, &json!(-32022)));
    // The header alone makes it modern, so the missing _meta is the fault.
    let r = post(&link, &legacy(1, "tools/list", Value::Null), &[("MCP-Protocol-Version", "2026-07-28")]);
    assert_eq!((r.status, &r.messages[0]["error"]["code"]), (400, &json!(-32602)));
    // Both headers twice.
    let mut h = link.headers(&m);
    h.push(("Mcp-Name".into(), "echo".into()));
    assert_eq!(post_raw(&link, m.to_string().as_bytes(), &h, &[]).status, 400);
}
#[test]
fn t86_methods() {
    let (_h, link, _) = start(HttpConfig { sessions: false, ..open() });
    for m in ["GET", "DELETE", "PUT", "PATCH", "HEAD", "TRACE", "BREW"] {
        let r = talk(link.addr, format!("{m} /mcp HTTP/1.1\r\nHost: {}\r\nAccept: text/event-stream\r\n\r\n", link.addr).as_bytes());
        assert!(status(&r) == 405 && r.contains("Allow: POST\r\n"), "{m} {r}");
    }
    // Sessions do not exist here, and headers about them are ignored.
    let r = post(&link, &list(), &[("Mcp-Session-Id", "abc"), ("Last-Event-ID", "5")]);
    assert!(r.status == 200 && r.header("mcp-session-id").is_none());
    let r = post(&link, &legacy(1, "tools/list", Value::Null), &[]);
    assert!(r.status == 200 && r.messages[0]["result"]["tools"].is_array(), "sessionless legacy needs no initialize");
    assert_eq!(post(&link, &legacy(1, "tools/list", Value::Null), &[("MCP-Protocol-Version", "2031-01-01")]).status, 400);
    assert_eq!(post(&link, &json!({"jsonrpc": "2.0", "id": 1, "result": {}}), &[]).status, 400);
    assert_eq!(post(&link, &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}), &[]).status, 202);
}
#[test]
fn t87_sessions() {
    let (h, link, _) = start(HttpConfig { session_ttl: ms(300), max_sessions: 3, ..open() });
    let r = link.post(&init(0, "2025-11-25")).unwrap();
    let sid = r.header("MCP-Session-Id").unwrap().to_string();
    assert!(sid.len() == 32 && sid.bytes().all(|b| b.is_ascii_hexdigit()));
    let t = legacy(1, "tools/list", Value::Null);
    let with = |s: &str| post(&link, &t, &[("Mcp-Session-Id", s)]);
    assert_eq!(with(&sid).status, 200);
    assert_eq!(with("").status, 400);
    assert_eq!(with("nope").status, 404);
    assert_eq!(post(&link, &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}), &[("Mcp-Session-Id", "nope")]).status, 404);
    assert_eq!(post(&link, &t, &[("MCP-Protocol-Version", "2031-01-01")]).status, 400);
    // A modern request needs no session and ignores one.
    assert_eq!(post(&link, &list(), &[("Mcp-Session-Id", "nope")]).status, 200);
    let del = |s: &str| {
        status(&talk(link.addr, format!("DELETE /mcp HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n{s}\r\n", link.addr).as_bytes()))
    };
    assert_eq!(del(""), 405);
    let header = format!("Mcp-Session-Id: {sid}\r\n");
    let mut s = TcpStream::connect(link.addr).unwrap();
    write!(s, "DELETE /mcp HTTP/1.1\r\nHost: {}\r\n{header}\r\n", link.addr).unwrap();
    assert_eq!(HttpReply::read(&mut BufReader::new(s), &mut |_| {}).unwrap().status, 204);
    assert_eq!(with(&sid).status, 404);
    let get = |s: &str| {
        status(&talk(
            link.addr,
            format!("GET /mcp HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nAccept: text/event-stream\r\n{s}\r\n", link.addr).as_bytes(),
        ))
    };
    assert_eq!(get(""), 405);
    // The oldest session makes room, and unused ones expire.
    let ids: Vec<String> = (0..5).map(|_| post(&link, &init(0, "2025-06-18"), &[]).header("mcp-session-id").unwrap().to_string()).collect();
    assert_eq!(with(&ids[0]).status, 404);
    assert_eq!(with(&ids[4]).status, 200);
    std::thread::sleep(ms(700));
    assert_eq!(post(&link, &list(), &[]).status, 200);
    eventually("expired", || with(&ids[4]).status == 404);
    // A second stream replaces the first.
    let sid = post(&link, &init(0, "2025-11-25"), &[]).header("mcp-session-id").unwrap().to_string();
    let open = || {
        let mut s = TcpStream::connect(link.addr).unwrap();
        write!(s, "GET /mcp HTTP/1.1\r\nHost: {}\r\nAccept: text/event-stream\r\nMcp-Session-Id: {sid}\r\n\r\n", link.addr).unwrap();
        s.set_read_timeout(Some(LONG)).unwrap();
        let mut b = [0; 16];
        s.read_exact(&mut b).unwrap();
        assert!(b.starts_with(b"HTTP/1.1 200"));
        s
    };
    let mut a = open();
    let _b = open();
    let mut rest = String::new();
    let _ = a.read_to_string(&mut rest);
    assert!(rest.ends_with("0\r\n\r\n"), "{rest}");
    drop(h);
}
#[test]
fn t88_bodies_and_connections() {
    let (_h, link, _) = start(HttpConfig { max_body: 100_000, ..open() });
    let m = call(1, "echo", json!({"text": "chunky"})).to_string();
    let head = |extra: &str| {
        let mut b = format!("POST /mcp HTTP/1.1\r\nHost: {}\r\n{extra}", link.addr);
        link.headers(&serde_json::from_str(&m).unwrap()).iter().for_each(|(k, v)| b += &format!("{k}: {v}\r\n"));
        b + "\r\n"
    };
    // Chunked, with extensions and trailers, in pieces of all sizes.
    for n in [1, 2, 3, 7, 1000] {
        let mut body = String::new();
        for c in m.as_bytes().chunks(n) {
            body += &format!("{:X};ext=\"a;b\"\r\n{}\r\n", c.len(), std::str::from_utf8(c).unwrap());
        }
        let raw = head("Transfer-Encoding: Chunked\r\n") + &body + "0\r\nTrailer: x\r\n\r\n";
        let mut s = TcpStream::connect(link.addr).unwrap();
        for c in raw.as_bytes().chunks(n * 37) {
            s.write_all(c).unwrap();
        }
        let r = HttpReply::read(&mut BufReader::new(s), &mut |_| {}).unwrap();
        assert!(r.status == 200 && r.messages[0]["result"]["content"][0]["text"] == "chunky");
    }
    // Expect: 100-continue.
    let mut s = TcpStream::connect(link.addr).unwrap();
    s.set_read_timeout(Some(LONG)).unwrap();
    s.write_all(head(&format!("Content-Length: {}\r\nExpect: 100-continue\r\n", m.len())).as_bytes()).unwrap();
    let mut c = [0; 25];
    s.read_exact(&mut c).unwrap();
    assert_eq!(&c, b"HTTP/1.1 100 Continue\r\n\r\n");
    s.write_all(m.as_bytes()).unwrap();
    assert_eq!(HttpReply::read(&mut BufReader::new(&s), &mut |_| {}).unwrap().status, 200);
    // Too large: refused before it is read, however it is sent.
    let big = call(1, "echo", json!({"text": "x".repeat(200_000)}));
    assert_eq!(post(&link, &big, &[]).status, 413);
    assert_eq!(status(&talk(link.addr, (head("Content-Length: 99999999999999999999\r\n")).as_bytes())), 413);
    assert_eq!(status(&talk(link.addr, (head("Transfer-Encoding: chunked\r\n") + "FFFFFFF\r\n").as_bytes())), 413);
    let r = talk(link.addr, head("Content-Length: 5000000\r\nExpect: 100-continue\r\n").as_bytes());
    assert!(status(&r) == 413 && !r.contains("100 Continue"));
    // Keep-alive and pipelining: answers in order, also when the first is slow.
    let mut s = TcpStream::connect(link.addr).unwrap();
    let mut batch = vec![];
    for i in 0..20 {
        let m = if i == 0 { call(0, "sleep", json!({"ms": 100})) } else { call(i, "noargs", json!({})) };
        batch.extend(link.raw("POST", &link.headers(&m), m.to_string().as_bytes()));
        batch.extend(b"\r\n");
    }
    s.write_all(&batch).unwrap();
    let mut r = BufReader::new(s);
    for i in 0..20 {
        assert_eq!(HttpReply::read(&mut r, &mut |_| {}).unwrap().messages[0]["id"], i);
    }
    // HTTP/1.0 closes, and streams without chunks.
    let mut p = call(4, "progress", json!({}));
    p["params"]["_meta"]["progressToken"] = json!(4);
    let mut raw = String::from_utf8(link.raw("POST", &link.headers(&p), p.to_string().as_bytes())).unwrap();
    raw = raw.replace("HTTP/1.1", "HTTP/1.0");
    let out = talk(link.addr, raw.as_bytes());
    assert!(out.contains("text/event-stream") && !out.contains("chunked") && out.matches("data: ").count() == 6, "{out}");
    let raw =
        String::from_utf8(link.raw("POST", &link.headers(&list()), list().to_string().as_bytes())).unwrap().replace("HTTP/1.1", "HTTP/1.0");
    assert!(talk(link.addr, raw.as_bytes()).contains("Connection: close"));
}
#[test]
fn malformed_requests() {
    let (_h, link, _) = start(HttpConfig { head_timeout: ms(400), body_timeout: ms(400), ..open() });
    let host = format!("Host: {}\r\n", link.addr);
    let cases = [
        ("GARBAGE\r\n\r\n".to_string(), 400),
        ("\x16\x03\x01\x02\x00\x01".into(), 400),
        (format!("POST  /mcp HTTP/1.1\r\n{host}\r\n"), 400),
        (format!("POST /mcp HTTP/2.0\r\n{host}\r\n"), 505),
        (format!("POST /mcp FTP/1.1\r\n{host}\r\n"), 400),
        (format!("P\u{e9}ST /mcp HTTP/1.1\r\n{host}\r\n"), 400),
        (format!("POST /mcp HTTP/1.1\r\n{host}No colon\r\n\r\n"), 400),
        (format!("POST /mcp HTTP/1.1\r\n{host}Bad name: x\r\n\r\n"), 400),
        (format!("POST /mcp HTTP/1.1\r\n{host} folded: x\r\n\r\n"), 400),
        (format!("POST /mcp HTTP/1.1\r\n{host}A: b\nC: d\r\n\r\n"), 400),
        (format!("POST /mcp HTTP/1.1\r\n{host}A: \x01\r\n\r\n"), 400),
        (format!("POST /mcp HTTP/1.1\r\n{host}{}\r\n", "X: y\r\n".repeat(200)), 400),
        (format!("POST /mcp HTTP/1.1\r\n{host}X: {}\r\n\r\n", "y".repeat(40_000)), 431),
        (
            format!(
                "POST /mcp HTTP/1.1\r\n{host}Content-Type: application/json\r\nContent-Length: 5\r\nTransfer-Encoding: chunked\r\n\r\n"
            ),
            400,
        ),
        (format!("POST /mcp HTTP/1.1\r\n{host}Content-Type: application/json\r\nContent-Length: 5\r\nContent-Length: 6\r\n\r\n"), 400),
        (format!("POST /mcp HTTP/1.1\r\n{host}Content-Type: application/json\r\nContent-Length: -5\r\n\r\n"), 400),
        (format!("POST /mcp HTTP/1.1\r\n{host}Content-Type: application/json\r\nTransfer-Encoding: gzip, chunked\r\n\r\n"), 501),
        (format!("POST /mcp HTTP/1.1\r\n{host}Content-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n"), 400),
        (format!("POST /mcp HTTP/1.1\r\n{host}Content-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n1\r\nab\r\n"), 400),
        (
            format!("POST /mcp HTTP/1.1\r\n{host}Content-Type: application/json\r\nContent-Length: 4\r\nConnection: close\r\n\r\n{{\"a\""),
            400,
        ),
        // Slow: the head, and the body, never end.
        (format!("POST /mcp HTTP/1.1\r\n{host}X: "), 408),
        (format!("POST /mcp HTTP/1.1\r\n{host}Content-Type: application/json\r\nContent-Length: 100\r\n\r\n{{"), 408),
    ];
    for (raw, want) in &cases {
        let r = talk(link.addr, raw.as_bytes());
        assert_eq!(status(&r), *want, "{raw:?} -> {r}");
    }
    // Closing right away leaves nothing behind, and the server lives on.
    for _ in 0..20 {
        drop(TcpStream::connect(link.addr).unwrap());
    }
    assert_eq!(post(&link, &list(), &[]).status, 200);
}
/// A client that trickles one byte at a time runs into the deadline, while others are served.
#[test]
fn slow_loris() {
    let (_h, link, _) = start(HttpConfig { head_timeout: ms(500), idle_timeout: ms(500), ..open() });
    let addr = link.addr;
    let slow: Vec<_> = (0..20)
        .map(|_| {
            std::thread::spawn(move || {
                let mut s = TcpStream::connect(addr).unwrap();
                for b in std::iter::repeat_n(b"POST /mcp HTTP/1.1\r\nX: ", 100).flatten() {
                    if s.write_all(&[*b]).is_err() {
                        return;
                    }
                    std::thread::sleep(ms(40));
                }
                panic!("never cut off");
            })
        })
        .collect();
    for _ in 0..10 {
        assert_eq!(post(&link, &list(), &[]).status, 200);
        std::thread::sleep(ms(20));
    }
    slow.into_iter().for_each(|t| t.join().unwrap());
    // Silence after a request: the connection is closed without an answer.
    let m = list();
    let mut s = TcpStream::connect(addr).unwrap();
    s.write_all(&link.raw("POST", &link.headers(&m), m.to_string().as_bytes())).unwrap();
    s.set_read_timeout(Some(LONG)).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    assert_eq!(out.matches("HTTP/1.1").count(), 1);
}
#[test]
fn too_many_connections() {
    let (_h, link, _) = start(HttpConfig { max_connections: 5, ..open() });
    let held: Vec<_> = (0..5).map(|_| TcpStream::connect(link.addr).unwrap()).collect();
    std::thread::sleep(ms(50));
    assert_eq!(status(&talk(link.addr, b"GET / HTTP/1.1\r\n\r\n")), 503);
    drop(held);
    let m = list();
    let raw = link.raw("POST", &link.headers(&m), m.to_string().replace(' ', "").as_bytes());
    let mut close = String::from_utf8(raw).unwrap();
    close = close.replacen("\r\n", "\r\nConnection: close\r\n", 1);
    eventually("room again", || status(&talk(link.addr, close.as_bytes())) == 200);
}
/// A client that never reads its stream: the buffer is bounded, the stream is dropped, others do not notice.
#[test]
fn t89_client_that_does_not_read() {
    let (srv, _) = server(Config { update_interval: Duration::ZERO, list_interval: Duration::ZERO, ..fast() });
    let h = HttpServer::start(&srv, HttpConfig { write_timeout: ms(500), ..open() }).unwrap();
    let link = HttpLink::new(h.addr(), None);
    let uri = format!("pounce://media/{}", "x".repeat(4000));
    let m = modern(1, "subscriptions/listen", json!({"notifications": {"resourceSubscriptions": [uri]}}));
    let mut s = TcpStream::connect(h.addr()).unwrap();
    s.write_all(&link.raw("POST", &link.headers(&m), m.to_string().as_bytes())).unwrap();
    std::thread::sleep(ms(100));
    let before = pn_base::sys::resident_memory();
    // 40 MB of notifications. Each is the first of its interval, so nothing is coalesced.
    for i in 0..10_000 {
        srv.registry().resource_updated(uri.clone());
        if i % 500 == 0 {
            assert_eq!(post(&link, &list(), &[]).status, 200);
            std::thread::sleep(ms(5));
        }
    }
    let grown = pn_base::sys::resident_memory().saturating_sub(before);
    assert!(grown < 64 << 20, "{grown}");
    // It is cut off as soon as a write has been stuck for the timeout: after what was buffered, the connection ends.
    eventually("dropped", || srv.watched_resources().is_empty());
    s.set_read_timeout(Some(LONG)).unwrap();
    let (mut n, mut b) = (0, vec![0; 1 << 20]);
    let end = loop {
        match s.read(&mut b) {
            Ok(k) if k > 0 => n += k,
            r => break r,
        }
    };
    assert!(end.is_ok() || end.as_ref().unwrap_err().kind() == std::io::ErrorKind::ConnectionReset, "{end:?}");
    assert!(n > 0 && n < 20 << 20, "{n} bytes were buffered");
    assert_eq!(post(&link, &list(), &[]).status, 200);
}
/// Stopping the server ends streams, cuts off idle connections and does not wait for slow calls.
#[test]
fn stop_is_prompt() {
    let (mut h, link, _) = start(open());
    let m = modern(1, "subscriptions/listen", json!({"notifications": {"toolsListChanged": true}}));
    let mut s = TcpStream::connect(link.addr).unwrap();
    s.write_all(&link.raw("POST", &link.headers(&m), m.to_string().as_bytes())).unwrap();
    let idle = TcpStream::connect(link.addr).unwrap();
    let c = call(2, "sleep", json!({"ms": 20_000}));
    let mut busy = TcpStream::connect(link.addr).unwrap();
    busy.write_all(&link.raw("POST", &link.headers(&c), c.to_string().as_bytes())).unwrap();
    std::thread::sleep(ms(150));
    let t = Instant::now();
    h.stop();
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
    let mut out = String::new();
    s.set_read_timeout(Some(LONG)).unwrap();
    let _ = s.read_to_string(&mut out);
    assert!(out.contains("acknowledged") && out.contains("\"resultType\":\"complete\"") && out.ends_with("0\r\n\r\n"), "{out}");
    for mut x in [idle, busy] {
        x.set_read_timeout(Some(LONG)).unwrap();
        assert!(matches!(x.read(&mut [0; 10]), Ok(0) | Err(_)));
    }
    assert!(TcpStream::connect_timeout(&link.addr, ms(500)).is_err());
}
