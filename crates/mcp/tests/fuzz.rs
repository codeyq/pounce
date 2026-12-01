//! Random, mutated, huge and partial input for the JSON-RPC and HTTP layers: never a panic, never a hang, never invalid output.
//! `PN_MCP_FUZZ=n` sets the number of inputs (default 20,000; a million takes less than a minute).
mod common;
use common::*;
use pn_mcp::testing::HttpLink;
use pn_mcp::*;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::Instant;

fn rounds() -> usize {
    std::env::var("PN_MCP_FUZZ").ok().and_then(|n| n.parse().ok()).unwrap_or(20_000)
}

/// xorshift64*
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 33) as usize % n.max(1)
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len())]
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
}
/// Flips, deletes, inserts, duplicates and truncates.
fn mutate(r: &mut Rng, seed: &[u8], dict: &[&str]) -> Vec<u8> {
    let mut b = seed.to_vec();
    for _ in 0..1 + r.below(6) {
        let i = r.below(b.len() + 1);
        match r.below(8) {
            0 if !b.is_empty() => {
                let i = r.below(b.len());
                b[i] ^= 1 << r.below(8);
            }
            1 if !b.is_empty() => {
                let i = r.below(b.len());
                b[i] = r.next() as u8;
            }
            2 => b.truncate(i),
            3 => {
                let n = r.below(8);
                let j = (i + n).min(b.len());
                b.drain(i..j);
            }
            4 => {
                let n = r.below(6);
                let x = r.bytes(n);
                b.splice(i..i, x);
            }
            5 if !b.is_empty() => {
                let j = r.below(b.len());
                let (a, z) = (i.min(j), i.max(j));
                let part = b[a..z].to_vec();
                b.splice(i..i, part);
            }
            _ => {
                let w = r.pick(dict).as_bytes().to_vec();
                b.splice(i..i, w);
            }
        }
    }
    b
}
fn json_seeds() -> Vec<String> {
    let mut v: Vec<Value> = vec![
        modern("p", "server/discover", json!({})),
        init(0, "2025-11-25"),
        init(0, "2025-03-26"),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 1}}),
        modern(1, "tools/list", json!({"cursor": "dG9vbHM6NQ"})),
        call(2, "typed", json!({"time": "1", "max_edge": 640, "format": "png"})),
        call("x", "echo", json!({"text": "\u{1f600}\\ud83d"})),
        call(3, "edit", json!({"name": "n"})),
        call(4, "overwrite", json!({})),
        call(5, "job_wait", json!({"job_id": "job_x", "wait_ms": 0})),
        call(6, "progress", json!({"steps": 2, "ms": 0})),
        modern(7, "resources/read", json!({"uri": "pounce://sequence/seq_1"})),
        modern(8, "prompts/get", json!({"name": "rough_cut", "arguments": {"target_seconds": "1"}})),
        modern(
            9,
            "completion/complete",
            json!({"ref": {"type": "ref/resource", "uri": "pounce://sequence/{sequence_id}"}, "argument": {"name": "sequence_id", "value": "s"}}),
        ),
        modern(
            10,
            "subscriptions/listen",
            json!({"notifications": {"toolsListChanged": true, "resourceSubscriptions": ["pounce://project"]}}),
        ),
        modern(11, "tasks/get", json!({"taskId": "job_x"})),
        legacy(12, "resources/subscribe", json!({"uri": "pounce://project"})),
        legacy(13, "ping", Value::Null),
        json!({"jsonrpc": "2.0", "id": "srv-1", "result": {"action": "accept"}}),
        json!([{"jsonrpc": "2.0", "id": 1, "method": "ping"}, {"jsonrpc": "2.0", "method": "x"}]),
        json!({"pounceShim": 1, "build": "x", "cwd": "/", "legacy": {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "x"}}}),
    ];
    let mut m = call(14, "progress", json!({"steps": 2, "ms": 0}));
    m["params"]["_meta"]["progressToken"] = json!(5);
    v.push(m);
    v.iter().map(Value::to_string).collect()
}
const JSON_DICT: &[&str] = &[
    "{",
    "}",
    "[",
    "]",
    ",",
    ":",
    "\"",
    "\\",
    "null",
    "true",
    "1e999",
    "-0",
    "18446744073709551616",
    "\\ud83d",
    "\\u0000",
    "\n",
    "\r\n",
    "\u{feff}",
    "\u{2028}",
    "[[[[[[[[",
    "\"id\":",
    "\"method\":",
    "\"jsonrpc\":\"2.0\"",
    "\"params\":[]",
    "\"_meta\":{}",
    "\"arguments\":",
    "\"io.modelcontextprotocol/protocolVersion\"",
    "\"2026-07-28\"",
    "\"tools/call\"",
    "\"initialize\"",
    "\"requestState\":\"a.b\"",
    "\"inputResponses\":{}",
    "\"pounceShim\":1",
    "\"progressToken\":1",
];
/// One connection after the other is fed garbage; whatever it answers must be valid, and a proper request must still work.
#[test]
fn json_rpc() {
    let (srv, _) = server(Config { max_message: 1 << 20, eof_grace: ms(5), ..fast() });
    let seeds = json_seeds();
    let (n, per) = (rounds(), 2000);
    let mut r = Rng(0x9e37_79b9_7f4a_7c15);
    let memory = pn_base::sys::resident_memory();
    let t = Instant::now();
    let answers = Arc::new(AtomicUsize::new(0));
    for _ in 0..n.div_ceil(per) {
        let (a, b) = UnixStream::pair().unwrap();
        let (srv2, w) = (srv.clone(), b.try_clone().unwrap());
        let server = std::thread::spawn(move || serve_stream(&srv2, &b, w));
        let (rd, count) = (a.try_clone().unwrap(), answers.clone());
        rd.set_read_timeout(Some(LONG * 3)).unwrap();
        // Reads until the marker, checking every line.
        let reader = std::thread::spawn(move || {
            let mut rd = BufReader::new(rd);
            let mut l = Vec::new();
            loop {
                l.clear();
                assert!(rd.read_until(b'\n', &mut l).expect("an answer in time") > 0, "the connection was closed");
                let v: Value = serde_json::from_slice(&l).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&l)));
                count.fetch_add(1, SeqCst);
                if v["id"] == "marker" && v.get("result").is_some() {
                    return;
                }
            }
        });
        let mut w = a;
        let mut buf = Vec::new();
        for i in 0..per {
            let seed = r.pick(&seeds).clone();
            match r.below(20) {
                0 => {
                    let len = r.below(200);
                    buf.extend(r.bytes(len));
                }
                1 => buf.extend(seed.as_bytes()),
                2 if i % 50 == 0 => buf.extend(std::iter::repeat_n(*r.pick(b"x[{\" "), 1 << (10 + r.below(12)))),
                _ => buf.extend(mutate(&mut r, seed.as_bytes(), JSON_DICT)),
            }
            if r.below(10) > 0 {
                buf.push(b'\n');
            }
            // Arbitrary pieces.
            if buf.len() > 1 + r.below(8000) {
                let k = r.below(buf.len()) + 1;
                w.write_all(&buf[..k]).unwrap();
                buf.drain(..k);
            }
        }
        w.write_all(&buf).unwrap();
        w.write_all(format!("\n{}\n", modern("marker", "tools/list", json!({}))).as_bytes()).unwrap();
        reader.join().unwrap();
        w.shutdown(std::net::Shutdown::Write).unwrap();
        server.join().unwrap();
    }
    let grown = pn_base::sys::resident_memory().saturating_sub(memory);
    println!("{n} lines in {:?}, {} answers, peak memory +{} MB", t.elapsed(), answers.load(SeqCst), grown >> 20);
    assert!(grown < 400 << 20);
}
/// Raw bytes and mutated requests against the HTTP server. Every connection ends, and the server still works.
#[test]
fn http() {
    let (srv, _) = server(fast());
    let cfg = HttpConfig {
        token: None,
        head_timeout: ms(60),
        body_timeout: ms(60),
        idle_timeout: ms(60),
        max_body: 1 << 20,
        ..HttpConfig::default()
    };
    let h = HttpServer::start(&srv, cfg).unwrap();
    let link = HttpLink::new(h.addr(), None);
    let seeds: Vec<Vec<u8>> = [modern(1, "tools/list", json!({})), call(2, "echo", json!({"text": "x"})), init(0, "2025-11-25"), legacy(3, "tools/list", Value::Null), json!([1])]
        .iter()
        .flat_map(|m| {
            let body = m.to_string();
            let chunked = format!("POST /mcp HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{body}\r\n0\r\n\r\n", h.addr(), body.len());
            [link.raw("POST", &link.headers(m), body.as_bytes()), chunked.into_bytes(), link.raw("GET", &link.headers(m), b""), link.raw("DELETE", &link.headers(m), b"")]
        })
        .collect();
    let dict = [
        "\r\n",
        "\r\n\r\n",
        "\n",
        ":",
        " ",
        "HTTP/1.1",
        "Content-Length: 5\r\n",
        "Content-Length: 99999999\r\n",
        "Transfer-Encoding: chunked\r\n",
        "Expect: 100-continue\r\n",
        "Connection: close\r\n",
        "ffffffff\r\n",
        "0\r\n\r\n",
        "Host: x\r\n",
        "\0",
        "Mcp-Session-Id: x\r\n",
        "Accept: text/event-stream\r\n",
        "=?base64?****?=",
    ];
    // Every connection uses up a port of the machine for a while.
    let n = (rounds() / 20).min(5000);
    let t = Instant::now();
    // A few clients at a time; each connection is closed by somebody within its timeouts.
    let threads: Vec<_> = (0..4u64)
        .map(|k| {
            let (seeds, addr) = (seeds.clone(), h.addr());
            std::thread::spawn(move || {
                let mut r = Rng(0xdead_beef + k * 7919);
                for _ in 0..n / 4 {
                    let b = match r.below(10) {
                        0 => {
                            let len = r.below(400);
                            r.bytes(len)
                        }
                        _ => {
                            let s = r.pick(&seeds).clone();
                            mutate(&mut r, &s, &dict)
                        }
                    };
                    let Ok(mut s) = TcpStream::connect(addr) else { continue };
                    s.set_read_timeout(Some(LONG)).unwrap();
                    let _ = s.write_all(&b);
                    if r.below(3) == 0 {
                        continue;
                    }
                    let _ = s.shutdown(std::net::Shutdown::Write);
                    let mut out = vec![];
                    let end = Instant::now();
                    let _ = s.read_to_end(&mut out);
                    assert!(end.elapsed() < LONG, "hangs on {:?}", String::from_utf8_lossy(&b));
                    assert!(out.is_empty() || out.starts_with(b"HTTP/1.1 "), "{:?}", String::from_utf8_lossy(&out));
                }
            })
        })
        .collect();
    threads.into_iter().for_each(|t| t.join().unwrap());
    println!("{n} HTTP connections in {:?}", t.elapsed());
    assert_eq!(link.post(&modern(1, "tools/list", json!({}))).unwrap().status, 200);
}
/// Random schemas and values: checking never panics, and what it accepts after conversion it also accepts strictly.
#[test]
fn schema_checks() {
    let mut r = Rng(42);
    fn value(r: &mut Rng, depth: usize) -> Value {
        match r.below(if depth > 3 { 7 } else { 9 }) {
            0 => Value::Null,
            1 => json!(r.below(2) == 0),
            2 => json!(r.next() as i64 % 1000),
            3 => json!((r.next() as i64 % 1000) as f64 / 8.0),
            4 => json!(*r.pick(&["", "a", "b", "true", "12", "1.5", "[1]", "{\"a\":1}", "剪辑", "c12"])),
            5 => json!(r.next()),
            6 => json!("x".repeat(r.below(100))),
            7 => (0..r.below(4)).map(|_| value(r, depth + 1)).collect(),
            _ => Value::Object(
                (0..r.below(4)).map(|_| (r.pick(&["a", "b", "c", "type", "items"]).to_string(), value(r, depth + 1))).collect(),
            ),
        }
    }
    fn schema(r: &mut Rng, depth: usize) -> Value {
        let mut s = json!({"type": *r.pick(&["string", "integer", "number", "boolean", "array", "object"])});
        if r.below(3) == 0 {
            s["enum"] = json!(["a", "b", "true"]);
        }
        if r.below(3) == 0 {
            s["minimum"] = json!(0);
            s["maxLength"] = json!(5);
            s["maxItems"] = json!(2);
        }
        if r.below(4) == 0 {
            s["pattern"] = json!(*r.pick(&["^a+$", "(", "[a-z]{2,}", "^(a|b)*$"]));
        }
        if depth < 3 {
            s["items"] = schema(r, depth + 1);
            for k in ["a", "b"] {
                s["properties"][k] = schema(r, depth + 1);
            }
            s["required"] = json!(["a"]);
            s["additionalProperties"] = json!(r.below(2) == 0);
        }
        if r.below(10) == 0 {
            let k = *r.pick(&["type", "properties", "required", "items", "enum", "pattern", "minimum"]);
            s[k] = value(r, 0);
        }
        s
    }
    for _ in 0..rounds() {
        let (s, v) = (schema(&mut r, 0), value(&mut r, 0));
        let mut c = v.clone();
        if schema::coerce(&s, &mut c).is_empty() {
            let again = schema::violations(&s, &c);
            assert!(again.is_empty(), "{s} accepts {v} as {c}, but then: {again:?}");
        }
        let mut lint = vec![];
        schema::lint(&s, "x", &mut lint);
    }
}
