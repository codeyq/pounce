//! Test server and raw wire access over pipes, Unix sockets and HTTP.
#![allow(dead_code)]

use pn_mcp::testing::{HttpLink, HttpReply};
use pn_mcp::*;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}
pub const SEC: Duration = Duration::from_secs(1);
pub const LONG: Duration = Duration::from_secs(10);
pub const PNG: &[u8] = b"\x89PNG\r\n\x1a\nfake";

/// What the handlers did.
#[derive(Default)]
pub struct Probe {
    /// Names committed by `edit`, in order.
    pub applied: Mutex<Vec<String>>,
    /// `sleep` calls that began, and that noticed a cancellation.
    pub started: AtomicUsize,
    pub stopped: AtomicUsize,
    /// Files replaced by `overwrite`.
    pub written: AtomicUsize,
}
impl Probe {
    pub fn applied(&self) -> Vec<String> {
        self.applied.lock().unwrap().clone()
    }
}
/// Polls until `f` holds.
pub fn eventually(what: &str, f: impl Fn() -> bool) {
    let end = Instant::now() + LONG;
    while !f() {
        assert!(Instant::now() < end, "timed out: {what}");
        std::thread::sleep(ms(2));
    }
}
pub fn fast() -> Config {
    Config { list_interval: ms(30), update_interval: ms(30), progress_interval: Duration::ZERO, ..Config::default() }
}

/// Ends a test process that hangs, so that no orphan stays behind. Counts running time only: the load guard may pause us.
pub fn watchdog() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        std::thread::spawn(|| {
            (0..1500).for_each(|_| std::thread::sleep(ms(200)));
            eprintln!("watchdog: tests hang");
            std::process::abort();
        });
    });
}

pub fn server(cfg: Config) -> (Server, Arc<Probe>) {
    watchdog();
    let (reg, p) = (Registry::new(), Arc::new(Probe::default()));
    let mut info = ServerInfo::new("test", "1.0");
    info.instructions = "Test server.".into();
    let srv = Server::new(info, &reg, cfg);
    srv.register_job_tools();
    let d = "Test tool used by the wire tests of the MCP layer.";
    let sleep = |c: &CallCtx, ms: u64| {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end && !c.is_cancelled() {
            std::thread::sleep(Duration::from_millis(2));
        }
        c.check()
    };
    let p1 = p.clone();
    let p2 = p.clone();
    let p3 = p.clone();
    reg.tools([
        Tool::new("echo", d).title("Echo").read_only().input(s::obj().must("text", s::string("Text to return"))).handler(|_, a| Ok(a["text"].as_str().unwrap_or("").to_string())),
        Tool::new("sleep", d).title("Sleep").read_only().input(s::obj().prop("ms", s::int("Milliseconds").default(100))).handler(move |c, a| {
            p1.started.fetch_add(1, SeqCst);
            let r = sleep(c, a["ms"].as_u64().unwrap_or(0));
            p1.stopped.fetch_add(r.is_err() as usize, SeqCst);
            r.map(|_| "slept")
        }),
        Tool::new("edit", d).title("Edit").input(s::obj().must("name", s::string("Name")).prop("ms", s::int("Milliseconds").default(0))).handler(move |c, a| {
            sleep(c, a["ms"].as_u64().unwrap_or(0))?;
            p2.applied.lock().unwrap().push(a["name"].as_str().unwrap_or("").into());
            Ok(format!("applied {}", a["name"]))
        }),
        Tool::new("progress", d)
            .title("Progress")
            .read_only()
            .input(s::obj().prop("steps", s::int("Steps").default(5)).prop("ms", s::int("Milliseconds per step").default(2)))
            .handler(move |c, a| {
                let n = a["steps"].as_u64().unwrap_or(0);
                for i in 0..n {
                    c.progress(i as f64, n as f64, "working");
                    // Not increasing: must not be sent.
                    c.progress(i as f64, n as f64, "again");
                    c.progress(-1.0, 0.0, "");
                    sleep(c, a["ms"].as_u64().unwrap_or(0))?;
                }
                Ok("done")
            }),
        Tool::new("boom", d).title("Boom").read_only().handler(|_, _| -> pn_base::Result<ToolOutput> { panic!("secret detail") }),
        Tool::new("fail", d).title("Fail").read_only().handler(|_, _| -> pn_base::Result<ToolOutput> { pn_base::bail!("time 95.0 is past the end. Pass a time from 0 to 62.44.") }),
        Tool::new("noargs", d).title("No arguments").read_only().handler(|_, _| Ok("fine")),
        Tool::new("typed", d)
            .title("Typed")
            .read_only()
            .input(
                s::obj()
                    .prop("time", s::string("Seconds or timecode"))
                    .prop("max_edge", s::int("Longest side").range(160, 2576).default(1280))
                    .prop("format", s::choice("Format", &["jpeg", "png"]).default("jpeg"))
                    .req(&["time"]),
            )
            .handler(|_, a| Ok(a.to_string())),
        Tool::new("stats", d)
            .title("Stats")
            .read_only()
            .output(s::obj().must("n", s::int("Number")).prop("name", s::string("Name")))
            .handler(|_, _| Ok(ToolOutput::json(json!({"n": 5, "name": "剪辑 \"x\"\n"})).and_text("five"))),
        Tool::new("mixed", d).title("Mixed").read_only().handler(|_, _| {
            Ok(ToolOutput::json(json!({"a": 1}))
                .and(Content::image(PNG.to_vec(), "image/png"))
                .and(Content::audio(vec![1, 2, 3], "audio/wav"))
                .and(Content::link("file:///tmp/a.mov", "a.mov", "video/quicktime")))
        }),
        Tool::new("big", d).title("Big").read_only().input(s::obj().must("images", s::int("Number of 2 MB images"))).handler(|_, a| {
            Ok(ToolOutput::from(vec![Content::image(vec![7; 2_000_000], "image/jpeg"); a["images"].as_u64().unwrap_or(1) as usize]).and_text("caption"))
        }),
        Tool::new("overwrite", d).title("Overwrite").destructive().input(s::obj().prop("overwrite", s::boolean("Replace the file").default(false)).prop("path", s::string("File").default("a"))).handler(move |c, a| {
            if a["overwrite"] != true {
                c.confirm("confirm_overwrite", "cut_v3.mov already exists. Replace it?", "Pass overwrite: true to replace it.")?;
            }
            p3.written.fetch_add(1, SeqCst);
            Ok("replaced")
        }),
        Tool::new("form", d).title("Form").handler(|c, _| {
            let f = s::obj().prop("name", s::string("Name").title("Name")).prop("count", s::int("Count").range(1, 5).title("Count")).req(&["name"]);
            Ok(format!("{:?}", c.elicit("f", "Who?", f)?))
        }),
        Tool::new("render", d).title("Render").long_running().input(s::obj().prop("ms", s::int("Milliseconds").default(50)).prop("fail", s::boolean("Fail").default(false))).handler(|c, a| {
            let (n, fail) = (a["ms"].as_u64().unwrap_or(0) / 5, a["fail"] == true);
            c.job("Render", move |j| {
                for i in 0..n {
                    j.check()?;
                    j.progress(i as f64, n as f64, format!("frame {i}"));
                    std::thread::sleep(Duration::from_millis(5));
                }
                pn_base::ensure!(!fail, "disk full");
                Ok(ToolOutput::text("rendered").and(Content::link("file:///tmp/out.mov", "out.mov", "video/quicktime")))
            })
        }),
        Tool::new("whoami", d).title("Who am I").read_only().handler(|c, _| {
            let x = c.client();
            Ok(json!({"name": x.name, "rev": x.rev.as_str(), "elicit": x.can_elicit(), "tasks": x.has_tasks(), "cwd": x.cwd, "meta": c.meta()}))
        }),
    ]);
    reg.resource(
        Resource::new("pounce://project", "project", "application/json")
            .title("Project")
            .read(|_| Ok(vec![ResourceBody::json("pounce://project", &json!({"name": "demo"}))])),
    );
    reg.template(
        Template::new("pounce://sequence/{sequence_id}", "sequence", "application/json")
            .read(|_, uri, v| {
                Ok(if v["sequence_id"].starts_with("seq_") {
                    vec![ResourceBody::json(uri, &json!({"id": v["sequence_id"]}))]
                } else {
                    vec![]
                })
            })
            .list(|_| Ok(vec![Resource::new("pounce://sequence/seq_1", "seq_1", "application/json")]))
            .complete("sequence_id", |_, p, _| Ok((1..200).map(|i| format!("seq_{i}")).filter(|s| s.starts_with(p)).collect())),
    );
    reg.template(
        Template::new("pounce://media/{id}", "media", "video/quicktime")
            .read(|_, uri, _| Ok(vec![ResourceBody::text(uri, "text/plain", "media")])),
    );
    reg.prompt(
        Prompt::new("rough_cut", "Assemble selects")
            .title("Rough cut")
            .arg("target_seconds", "Target duration", true)
            .complete(|_, p, _| Ok(["30", "60", "90"].iter().filter(|x| x.starts_with(p)).map(|s| s.to_string()).collect()))
            .get(|_, a| Ok(PromptOutput::user(format!("Build {} s", a["target_seconds"])))),
    );
    (srv, p)
}

// ------------------------------------------------------------------ raw wire access
pub fn meta() -> Value {
    json!({"io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientCapabilities": {}})
}
pub fn meta_with(caps: Value) -> Value {
    json!({"io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientCapabilities": caps})
}
pub fn modern(id: impl Into<Value>, method: &str, mut params: Value) -> Value {
    params["_meta"] = params.get("_meta").cloned().unwrap_or_else(meta);
    json!({"jsonrpc": "2.0", "id": id.into(), "method": method, "params": params})
}
pub fn legacy(id: impl Into<Value>, method: &str, params: Value) -> Value {
    let mut m = json!({"jsonrpc": "2.0", "id": id.into(), "method": method});
    if !params.is_null() {
        m["params"] = params;
    }
    m
}
pub fn call(id: impl Into<Value>, tool: &str, args: Value) -> Value {
    modern(id, "tools/call", json!({"name": tool, "arguments": args}))
}
pub fn init(id: impl Into<Value>, version: &str) -> Value {
    legacy(id, "initialize", json!({"protocolVersion": version, "capabilities": {}, "clientInfo": {"name": "raw", "version": "1"}}))
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Kind {
    Pipe,
    Unix,
    Http,
}
pub const ALL: [Kind; 3] = [Kind::Pipe, Kind::Unix, Kind::Http];
pub const LINES: [Kind; 2] = [Kind::Pipe, Kind::Unix];

pub struct Reply {
    pub status: Option<u16>,
    pub body: Option<Value>,
}
impl Reply {
    pub fn code(&self) -> i64 {
        self.body.as_ref().map_or(0, |b| b["error"]["code"].as_i64().unwrap_or(0))
    }
    pub fn result(&self) -> &Value {
        let b = self.body.as_ref().expect("no answer");
        assert!(b.get("error").is_none(), "{b}");
        &b["result"]
    }
    /// Expects an error, its id (absent = None) and, over HTTP, its status.
    #[track_caller]
    pub fn error(&self, code: i64, id: Option<Value>, http: u16) {
        let b = self.body.as_ref().expect("no answer");
        assert_eq!(b["error"]["code"], code, "{b}");
        assert_eq!(b.get("id"), id.as_ref(), "{b}");
        if let Some(s) = self.status {
            assert_eq!(s, http, "{b}");
        }
    }
}

/// One server with one raw connection.
pub struct Rig {
    pub kind: Kind,
    pub srv: Server,
    pub probe: Arc<Probe>,
    w: Option<Box<dyn Write + Send>>,
    rx: Option<Receiver<Vec<u8>>>,
    pub http: Option<HttpServer>,
    pub unix: Option<UnixServer>,
    pub link: Option<HttpLink>,
    n: i64,
}
/// Shuts the sending side down when dropped: the reader's clone keeps the socket open.
pub struct HalfClose(pub UnixStream);
impl Write for HalfClose {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.write(b)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl Drop for HalfClose {
    fn drop(&mut self) {
        _ = self.0.shutdown(std::net::Shutdown::Write)
    }
}
pub fn temp_socket() -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    PathBuf::from(format!("/tmp/pn-mcp-test-{}-{}/s.sock", std::process::id(), N.fetch_add(1, SeqCst)))
}
impl Drop for Rig {
    fn drop(&mut self) {
        self.w.take();
        if let Some(mut u) = self.unix.take() {
            u.stop();
            let _ = std::fs::remove_dir_all(u.path().parent().unwrap());
        }
    }
}
/// Every line must be one JSON message.
fn read_lines(r: impl std::io::Read + Send + 'static) -> Receiver<Vec<u8>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut r = BufReader::new(r);
        let mut l = Vec::new();
        while r.read_until(b'\n', &mut l).is_ok_and(|n| n > 0) {
            assert_eq!(l.pop(), Some(b'\n'));
            serde_json::from_slice::<Value>(&l).unwrap_or_else(|e| panic!("not JSON ({e}): {}", String::from_utf8_lossy(&l)));
            if tx.send(std::mem::take(&mut l)).is_err() {
                return;
            }
        }
    });
    rx
}
impl Rig {
    pub fn new(kind: Kind) -> Rig {
        Rig::with(kind, fast())
    }
    pub fn with(kind: Kind, cfg: Config) -> Rig {
        let (srv, probe) = server(cfg);
        let mut rig = Rig { kind, srv: srv.clone(), probe, w: None, rx: None, http: None, unix: None, link: None, n: 1000 };
        match kind {
            Kind::Pipe => {
                let ((r1, w1), (r2, w2)) = (std::io::pipe().unwrap(), std::io::pipe().unwrap());
                std::thread::spawn(move || serve_stream(&srv, r1, w2));
                rig.w = Some(Box::new(w1));
                rig.rx = Some(read_lines(r2));
            }
            Kind::Unix => {
                let u = UnixServer::at(&srv, &temp_socket()).unwrap();
                let s = UnixStream::connect(u.path()).unwrap();
                rig.rx = Some(read_lines(s.try_clone().unwrap()));
                rig.w = Some(Box::new(HalfClose(s)));
                rig.unix = Some(u);
            }
            Kind::Http => {
                let h = HttpServer::start(&srv, HttpConfig { token: None, ..HttpConfig::default() }).unwrap();
                rig.link = Some(HttpLink::new(h.addr(), None));
                rig.http = Some(h);
            }
        }
        rig
    }
    /// Initialized legacy connection.
    pub fn legacy(kind: Kind, version: &str) -> Rig {
        Rig::legacy_with(kind, version, json!({}), fast())
    }
    pub fn legacy_with(kind: Kind, version: &str, caps: Value, cfg: Config) -> Rig {
        let mut r = Rig::with(kind, cfg);
        let mut i = init(0, version);
        i["params"]["capabilities"] = caps;
        assert_eq!(r.rpc(&i).result()["protocolVersion"], version);
        r.rpc(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        r
    }
    pub fn close_input(&mut self) {
        self.w = None
    }
    pub fn send_bytes(&mut self, b: &[u8]) {
        let w = self.w.as_mut().expect("line transport");
        w.write_all(b).unwrap();
        w.flush().unwrap();
    }
    pub fn send(&mut self, m: &Value) {
        self.send_bytes(format!("{m}\n").as_bytes())
    }
    pub fn recv_bytes(&mut self, t: Duration) -> Option<Vec<u8>> {
        self.rx.as_ref().expect("line transport").recv_timeout(t).ok()
    }
    pub fn recv(&mut self, t: Duration) -> Option<Value> {
        self.recv_bytes(t).map(|l| serde_json::from_slice(&l).unwrap())
    }
    /// Next message, which must be there soon.
    #[track_caller]
    pub fn next(&mut self) -> Value {
        self.recv(LONG).expect("no message")
    }
    /// The answer to `id`; other messages in between are dropped.
    #[track_caller]
    pub fn answer(&mut self, id: impl Into<Value>) -> Value {
        let id = id.into();
        loop {
            let m = self.next();
            if m.get("id") == Some(&id) && m.get("method").is_none() {
                return m;
            }
        }
    }
    /// Nothing was written since the last message: the next one answers a probe.
    #[track_caller]
    pub fn silent(&mut self) {
        self.n += 1;
        let id = json!(format!("probe-{}", self.n));
        self.send(&modern(id.clone(), "server/discover", json!({})));
        let m = self.next();
        assert_eq!(m["id"], id, "unexpected message {m}");
    }
    pub fn http_post(&self, body: &[u8], headers: &[(&str, &str)]) -> HttpReply {
        let link = self.link.as_ref().unwrap();
        let m: Value = serde_json::from_slice(body).unwrap_or_default();
        let mut h = link.headers(&m);
        for (k, v) in headers {
            h.retain(|x| !x.0.eq_ignore_ascii_case(k));
            if !v.is_empty() {
                h.push((k.to_string(), v.to_string()));
            }
        }
        http_raw(link.addr, &link.raw("POST", &h, body))
    }
    /// One message and what comes back for it.
    pub fn rpc(&mut self, m: &Value) -> Reply {
        self.rpc_bytes(m.to_string().as_bytes())
    }
    pub fn rpc_bytes(&mut self, body: &[u8]) -> Reply {
        if self.kind == Kind::Http {
            let r = self.http_post(body, &[]);
            if let Some(s) = r.header("mcp-session-id") {
                *self.link.as_ref().unwrap().session.lock() = Some(s.into());
            }
            return Reply { status: Some(r.status), body: r.messages.into_iter().find(|m| m.get("method").is_none()) };
        }
        let m: Value = serde_json::from_slice(body).unwrap_or_default();
        self.send_bytes(&[body, b"\n"].concat());
        if m.get("method").is_some() && m.get("id").is_none() && m["jsonrpc"] == "2.0" {
            self.silent();
            return Reply { status: None, body: None };
        }
        loop {
            let m = self.next();
            if m.get("method").is_none() {
                return Reply { status: None, body: Some(m) };
            }
        }
    }
}
pub fn http_raw(addr: std::net::SocketAddr, bytes: &[u8]) -> HttpReply {
    let mut s = std::net::TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(LONG)).unwrap();
    s.write_all(bytes).unwrap();
    HttpReply::read(&mut BufReader::new(s), &mut |_| {}).unwrap()
}
