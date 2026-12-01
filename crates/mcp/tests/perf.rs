//! Latency of sequential calls. Prints p50 and p99; `cargo test --release -p pn-mcp --test perf -- --nocapture`.
mod common;
use common::*;
use pn_mcp::testing::{HttpLink, HttpReply, Setup};
use pn_mcp::*;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

/// Times `f` and returns the median.
fn measure(label: &str, n: usize, mut f: impl FnMut(usize)) -> Duration {
    (0..n / 20).for_each(&mut f);
    let mut t: Vec<Duration> = (0..n)
        .map(|i| {
            let t = Instant::now();
            f(i);
            t.elapsed()
        })
        .collect();
    let total: Duration = t.iter().sum();
    t.sort();
    println!(
        "{label}: {n} calls, p50 {:.0} µs, p99 {:.0} µs, max {:.1} ms, {:.0} calls/s",
        us(t[n / 2]),
        us(t[n * 99 / 100]),
        us(t[n - 1]) / 1e3,
        n as f64 / total.as_secs_f64()
    );
    t[n / 2]
}
fn us(d: Duration) -> f64 {
    d.as_secs_f64() * 1e6
}
/// A client with as little overhead as possible.
struct Bare(BufReader<UnixStream>, Vec<u8>);
impl Bare {
    fn new(p: &Path) -> Bare {
        Bare(BufReader::with_capacity(1 << 20, UnixStream::connect(p).unwrap()), vec![])
    }
    fn ask(&mut self, m: &Value) -> &[u8] {
        let line = format!("{m}\n");
        self.0.get_mut().write_all(line.as_bytes()).unwrap();
        self.1.clear();
        self.0.read_until(b'\n', &mut self.1).unwrap();
        assert!(self.1.starts_with(b"{\"jsonrpc\":\"2.0\",\"id\":"));
        &self.1
    }
}
#[test]
fn latency() {
    let (srv, _) = server(Config::default());
    srv.registry().tool(
        Tool::new("picture", "x").read_only().handler(|_, _| Ok(ToolOutput::image(vec![7; 100_000], "image/jpeg").and_text("Frame 1"))),
    );
    let u = UnixServer::at(&srv, &temp_socket()).unwrap();
    let n = 10_000;
    let mut b = Bare::new(u.path());
    let p50 = measure("unix socket, read-only tool", n, |i| _ = b.ask(&call(i, "echo", json!({"text": "hello"}))));
    let few = n / 5;
    measure("unix socket, mutating tool ", few, |i| _ = b.ask(&call(i, "edit", json!({"name": "x"}))));
    measure("unix socket, 100 KB image   ", few / 2, |i| assert!(b.ask(&call(i, "picture", json!({}))).len() > 130_000));
    measure("unix socket, tools/list     ", few / 2, |i| _ = b.ask(&modern(i, "tools/list", json!({}))));
    let c = TestClient::unix(u.path(), Setup::modern()).unwrap();
    measure("test client                 ", few, |_| _ = c.call("echo", json!({"text": "hello"})).unwrap());
    let (shim, _) = server(Config::default());
    Shim::new(u.path()).attach(&shim).unwrap();
    let c = TestClient::with(&shim, Setup::modern());
    measure("shim to unix socket         ", few, |_| _ = c.call("echo", json!({"text": "hello"})).unwrap());
    let h = HttpServer::start(&srv, HttpConfig::default()).unwrap();
    let link = HttpLink::new(h.addr(), h.token());
    let mut r = BufReader::new(TcpStream::connect(h.addr()).unwrap());
    r.get_ref().set_nodelay(true).unwrap();
    measure("HTTP, kept alive            ", few, |i| {
        let m = call(i, "echo", json!({"text": "hello"}));
        let raw = link.raw("POST", &link.headers(&m), m.to_string().as_bytes());
        r.get_mut().write_all(&raw).unwrap();
        assert_eq!(HttpReply::read(&mut r, &mut |_| {}).unwrap().status, 200);
    });
    // Everything in flight at once.
    let t = Instant::now();
    let c = TestClient::unix(u.path(), Setup::modern()).unwrap();
    let all: Vec<_> = (0..n).map(|_| c.call_start("echo", json!({"text": "hello"}))).collect();
    all.iter().for_each(|p| assert!(p.wait(LONG).is_some()));
    println!("pipelined: {:.0} calls/s", n as f64 / t.elapsed().as_secs_f64());
    std::fs::remove_dir_all(u.path().parent().unwrap()).unwrap();
    // The target is 0.3 ms; this only catches accidents on a busy machine.
    assert!(p50 < ms(3), "{p50:?}");
}
