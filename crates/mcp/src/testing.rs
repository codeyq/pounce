//! MCP client for tests: both eras, over an in-process connection, a Unix socket, HTTP or a child process.

use crate::line::serve_stream;
use crate::proto::*;
use crate::server::Server;
use crate::wire::{Id, Line, LineReader, RpcError};
use crossbeam_channel::{Receiver, Sender, bounded};
use parking_lot::{Condvar, Mutex};
use pn_base::{Context, Result};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::time::{Duration, Instant};

/// How long `TestClient::request` waits.
const LIMIT: Duration = Duration::from_secs(60);

/// How the client introduces itself.
#[derive(Clone, Debug)]
pub struct Setup {
    pub rev: Rev,
    pub name: String,
    pub capabilities: Value,
}
impl Setup {
    pub fn new(rev: Rev) -> Setup {
        Setup { rev, name: "test".into(), capabilities: json!({}) }
    }
    pub fn modern() -> Setup {
        Setup::new(Rev::V2026_07_28)
    }
    pub fn legacy() -> Setup {
        Setup::new(Rev::LATEST_LEGACY)
    }
    pub fn name(mut self, n: &str) -> Setup {
        self.name = n.into();
        self
    }
    pub fn capabilities(mut self, c: Value) -> Setup {
        self.capabilities = c;
        self
    }
    /// Declares the Tasks extension.
    pub fn tasks(mut self) -> Setup {
        self.capabilities["extensions"] = json!({TASKS: {}});
        self
    }
    /// Declares form elicitation.
    pub fn forms(mut self) -> Setup {
        self.capabilities["elicitation"] = json!({});
        self
    }
}

/// `CallToolResult` as a client sees it.
#[derive(Clone, Debug)]
pub struct CallResult {
    pub raw: Value,
    pub content: Vec<Value>,
    pub structured: Option<Value>,
    pub is_error: bool,
}
impl CallResult {
    pub fn text(&self) -> String {
        self.content.iter().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n")
    }
}
impl From<Value> for CallResult {
    fn from(raw: Value) -> Self {
        let content = raw["content"].as_array().cloned().unwrap_or_default();
        CallResult { content, structured: raw.get("structuredContent").cloned(), is_error: raw["isError"] == true, raw }
    }
}
/// A request in flight.
pub struct Pending {
    pub id: Id,
    rx: Receiver<Value>,
    stream: Option<TcpStream>,
}
impl Pending {
    /// `None` if there is no answer in time, or never will be.
    pub fn wait(&self, limit: Duration) -> Option<Result<Value, RpcError>> {
        self.rx.recv_timeout(limit).ok().map(outcome)
    }
    /// HTTP only: closes the connection.
    pub fn hang_up(&self) {
        if let Some(s) = &self.stream {
            let _ = s.shutdown(Shutdown::Both);
        }
    }
}
fn outcome(mut m: Value) -> Result<Value, RpcError> {
    let Some(e) = m.get("error") else { return Ok(m["result"].take()) };
    let mut x = RpcError::new(e["code"].as_i64().unwrap_or(0), e["message"].as_str().unwrap_or(""));
    x.data = e.get("data").cloned();
    Err(x)
}

type Answer = Arc<dyn Fn(&str, &Value) -> Result<Value, RpcError> + Send + Sync>;
/// Everything that arrives and is not the answer to a pending request.
#[derive(Default)]
struct Inbox {
    pending: Mutex<HashMap<Id, Sender<Value>>>,
    rest: Mutex<Vec<Value>>,
    cv: Condvar,
    closed: AtomicBool,
    answer: Mutex<Option<Answer>>,
}
impl Inbox {
    /// Sorts one message in. For a server request that can be answered, returns the job that produces the answer.
    fn receive(&self, m: Value) -> Option<impl FnOnce() -> Value + Send + use<>> {
        let (id, method) = (m.get("id").and_then(Id::parse), m["method"].as_str().map(str::to_string));
        if let (Some(id), None) = (&id, &method) {
            if let Some(tx) = self.pending.lock().remove(id) {
                let _ = tx.send(m);
                return None;
            }
        }
        self.rest.lock().push(m.clone());
        self.cv.notify_all();
        let (id, method, f) = (id?, method?, self.answer.lock().clone()?);
        Some(move || match f(&method, &m["params"]) {
            Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
            Err(e) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": e.code, "message": e.message}}),
        })
    }
    fn wait(&self, limit: Duration, f: impl Fn(&Value) -> bool) -> Option<Value> {
        let end = Instant::now() + limit;
        let mut v = self.rest.lock();
        loop {
            if let Some(i) = v.iter().position(&f) {
                return Some(v.remove(i));
            }
            if self.cv.wait_until(&mut v, end).timed_out() {
                return None;
            }
        }
    }
    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.pending.lock().clear();
        self.cv.notify_all();
    }
}

type Writer = Arc<Mutex<Option<Box<dyn Write + Send>>>>;
enum Link {
    Lines(Writer),
    Http(HttpLink),
}
/// A connected client. Dropping it closes the connection (and ends a child process).
pub struct TestClient {
    link: Link,
    setup: Setup,
    next: AtomicI64,
    inbox: Arc<Inbox>,
    child: Option<Child>,
    /// Result of `server/discover` or `initialize`.
    pub greeting: Value,
}
impl TestClient {
    /// In-process connection, modern era.
    pub fn new(srv: &Server) -> TestClient {
        TestClient::with(srv, Setup::modern())
    }
    /// In-process connection.
    pub fn with(srv: &Server, setup: Setup) -> TestClient {
        let (a, b) = UnixStream::pair().expect("socket pair");
        let (srv, w) = (srv.clone(), b.try_clone().expect("clone"));
        std::thread::spawn(move || serve_stream(&srv, &b, w));
        TestClient::stream(a, setup).expect("handshake")
    }
    pub fn unix(path: &Path, setup: Setup) -> Result<TestClient> {
        TestClient::stream(UnixStream::connect(path).with_context(|| format!("connect {}", path.display()))?, setup)
    }
    fn stream(s: UnixStream, setup: Setup) -> Result<TestClient> {
        TestClient::raw(s.try_clone()?, SocketWriter(s), setup).handshake()
    }
    /// Runs a server as a child process and talks to its stdio.
    pub fn spawn(cmd: &mut Command, setup: Setup) -> Result<TestClient> {
        let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
        let (r, w) = (child.stdout.take().context("stdout")?, child.stdin.take().context("stdin")?);
        let mut c = TestClient::raw(r, w, setup);
        c.child = Some(child);
        c.handshake()
    }
    pub fn http(addr: SocketAddr, token: Option<&str>, setup: Setup) -> Result<TestClient> {
        let link = Link::Http(HttpLink::new(addr, token));
        TestClient { link, setup, next: AtomicI64::new(0), inbox: Arc::default(), child: None, greeting: Value::Null }.handshake()
    }
    /// Any pair of byte streams, without handshake.
    pub fn raw(r: impl Read + Send + 'static, w: impl Write + Send + 'static, setup: Setup) -> TestClient {
        let (inbox, writer): (Arc<Inbox>, Writer) = (Arc::default(), Arc::new(Mutex::new(Some(Box::new(w)))));
        let (inbox2, writer2) = (inbox.clone(), Arc::downgrade(&writer));
        std::thread::spawn(move || {
            let mut lines = LineReader::new(r, 256 << 20);
            while let Ok(Line::Msg(m)) = lines.next() {
                let v =
                    serde_json::from_slice(m).unwrap_or_else(|e| json!({"unreadable": e.to_string(), "line": String::from_utf8_lossy(m)}));
                if let (Some(answer), Some(w)) = (inbox2.receive(v), writer2.upgrade()) {
                    std::thread::spawn(move || write_line(&w, answer().to_string().as_bytes()));
                }
            }
            inbox2.close();
        });
        TestClient { link: Link::Lines(writer), setup, next: AtomicI64::new(0), inbox, child: None, greeting: Value::Null }
    }
    /// Discovers or initializes.
    pub fn handshake(mut self) -> Result<TestClient> {
        if self.setup.rev.modern() {
            self.greeting = self.request("server/discover", json!({}))?;
        } else {
            let p = json!({"protocolVersion": self.setup.rev.as_str(), "capabilities": self.setup.capabilities, "clientInfo": {"name": self.setup.name, "version": "1"}});
            self.greeting = self.request("initialize", p)?;
            self.notify("notifications/initialized", Value::Null);
        }
        Ok(self)
    }
    pub fn rev(&self) -> Rev {
        self.setup.rev
    }
    pub fn is_closed(&self) -> bool {
        self.inbox.closed.load(Ordering::SeqCst)
    }
    pub fn child(&mut self) -> Option<&mut Child> {
        self.child.as_mut()
    }
    /// Answers the server's questions (method, params) in both eras.
    pub fn on_ask(&self, f: impl Fn(&str, &Value) -> Result<Value, RpcError> + Send + Sync + 'static) {
        *self.inbox.answer.lock() = Some(Arc::new(f))
    }
    /// `params` with the `_meta` that the modern era demands.
    pub fn with_meta(&self, params: Value) -> Value {
        if !self.setup.rev.modern() {
            return params;
        }
        let mut p = if params.is_null() { json!({}) } else { params };
        if p.is_object() && !p["_meta"].is_object() {
            p["_meta"] = json!({});
        }
        for (k, v) in [
            (PROTOCOL_VERSION, json!(self.setup.rev.as_str())),
            (CLIENT_CAPS, self.setup.capabilities.clone()),
            (CLIENT_INFO, json!({"name": self.setup.name, "version": "1"})),
        ] {
            if p["_meta"].is_object() && p["_meta"].get(k).is_none() {
                p["_meta"][k] = v;
            }
        }
        p
    }
    /// Sends a request and waits for its result. Answers `input_required` results if `on_ask` is set.
    pub fn request(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        let mut p = params;
        for _ in 0..8 {
            let r =
                self.start(method, p.clone()).wait(LIMIT).unwrap_or_else(|| Err(RpcError::internal("connection closed or no answer")))?;
            let f = self.inbox.answer.lock().clone();
            let (Some(f), true) = (f, r["resultType"] == "input_required") else { return Ok(r) };
            let asked = r["inputRequests"].as_object().into_iter().flatten();
            let answers: Map<String, Value> =
                asked.filter_map(|(k, q)| Some((k.clone(), f(q["method"].as_str()?, &q["params"]).ok()?))).collect();
            p["inputResponses"] = answers.into();
            if let Some(s) = r.get("requestState") {
                p["requestState"] = s.clone();
            }
        }
        Err(RpcError::internal("too many rounds"))
    }
    /// Sends a request without waiting.
    pub fn start(&self, method: &str, params: Value) -> Pending {
        self.start_as(Id::Int(self.next.fetch_add(1, Ordering::SeqCst)), method, params)
    }
    pub fn start_as(&self, id: Id, method: &str, params: Value) -> Pending {
        let mut m = json!({"jsonrpc": "2.0", "id": id, "method": method});
        let params = self.with_meta(params);
        if !params.is_null() {
            m["params"] = params;
        }
        let (tx, rx) = bounded(1);
        let stream = match &self.link {
            Link::Lines(w) => {
                self.inbox.pending.lock().insert(id.clone(), tx);
                write_line(w, m.to_string().as_bytes());
                None
            }
            Link::Http(h) => {
                let (h, inbox) = (h.clone(), self.inbox.clone());
                let s = TcpStream::connect(h.addr).expect("connect");
                let copy = s.try_clone().ok();
                std::thread::spawn(move || {
                    let h2 = h.clone();
                    let r = h.exchange(&s, &m, &mut |v| {
                        if v.get("method").is_none() {
                            let _ = tx.send(v);
                        } else if let Some(answer) = inbox.receive(v) {
                            let h = h2.clone();
                            std::thread::spawn(move || h.post(&answer()));
                        }
                    });
                    drop(r);
                });
                copy
            }
        };
        Pending { id, rx, stream }
    }
    pub fn notify(&self, method: &str, params: Value) {
        let mut m = json!({"jsonrpc": "2.0", "method": method});
        if !params.is_null() {
            m["params"] = params;
        }
        match &self.link {
            Link::Lines(w) => write_line(w, m.to_string().as_bytes()),
            Link::Http(h) => _ = h.post(&m),
        }
    }
    /// Line transports only: one line exactly as given.
    pub fn send_raw(&self, line: &[u8]) {
        if let Link::Lines(w) = &self.link {
            write_line(w, line);
        }
    }
    pub fn cancel(&self, id: &Id) {
        self.notify("notifications/cancelled", json!({"requestId": id}))
    }
    pub fn call(&self, tool: &str, args: Value) -> Result<CallResult, RpcError> {
        self.request("tools/call", json!({"name": tool, "arguments": args})).map(Into::into)
    }
    pub fn call_start(&self, tool: &str, args: Value) -> Pending {
        self.start("tools/call", json!({"name": tool, "arguments": args}))
    }
    /// Takes the next notification or server request of this kind.
    pub fn notification(&self, method: &str, limit: Duration) -> Option<Value> {
        self.inbox.wait(limit, |m| m["method"] == method)
    }
    /// Takes the next message that belongs to no request: errors without id, batch answers, late responses.
    pub fn stray(&self, limit: Duration) -> Option<Value> {
        self.inbox.wait(limit, |m| m.get("method").is_none())
    }
    /// Line transports only: closes the sending side.
    pub fn close_input(&self) {
        if let Link::Lines(w) = &self.link {
            w.lock().take();
        }
    }
}
impl Drop for TestClient {
    fn drop(&mut self) {
        self.close_input();
        if let Some(c) = &mut self.child {
            let end = Instant::now() + Duration::from_secs(2);
            while Instant::now() < end && matches!(c.try_wait(), Ok(None)) {
                std::thread::sleep(Duration::from_millis(5));
            }
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}
fn write_line(w: &Writer, line: &[u8]) {
    if let Some(w) = w.lock().as_mut() {
        let _ = w.write_all(&[line, b"\n"].concat()).and_then(|_| w.flush());
    }
}
/// Dropping a clone of a socket does not close it, so this shuts the sending side down.
struct SocketWriter(UnixStream);
impl Write for SocketWriter {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.0.write(b)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
impl Drop for SocketWriter {
    fn drop(&mut self) {
        _ = self.0.shutdown(Shutdown::Write)
    }
}

// ------------------------------------------------------------------ HTTP
/// Minimal Streamable HTTP client; clones share the session.
#[derive(Clone)]
pub struct HttpLink {
    pub addr: SocketAddr,
    pub token: Option<String>,
    pub session: Arc<Mutex<Option<String>>>,
}
pub struct HttpReply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    /// JSON body, or the events of a stream.
    pub messages: Vec<Value>,
}
impl HttpReply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|h| h.0.eq_ignore_ascii_case(name)).map(|h| h.1.as_str())
    }
    /// Reads one response. Every message is also passed to `f` as it arrives.
    pub fn read(r: &mut impl BufRead, f: &mut dyn FnMut(Value)) -> io::Result<HttpReply> {
        let bad = |m: &str| io::Error::new(io::ErrorKind::InvalidData, m);
        let mut line = || -> io::Result<String> {
            let mut l = String::new();
            if r.read_line(&mut l)? == 0 { Err(io::ErrorKind::UnexpectedEof.into()) } else { Ok(l.trim_end().to_string()) }
        };
        let status = line()?.split(' ').nth(1).and_then(|s| s.parse().ok()).ok_or_else(|| bad("status line"))?;
        let mut reply = HttpReply { status, headers: vec![], messages: vec![] };
        loop {
            let l = line()?;
            match l.split_once(':') {
                Some((k, v)) => reply.headers.push((k.trim().into(), v.trim().into())),
                None if l.is_empty() => break,
                None => return Err(bad("header")),
            }
        }
        let chunked = reply.header("transfer-encoding").is_some_and(|t| t.eq_ignore_ascii_case("chunked"));
        let events = reply.header("content-type").is_some_and(|t| t.starts_with("text/event-stream"));
        let mut take = |v: Value, reply: &mut HttpReply| {
            reply.messages.push(v.clone());
            f(v);
        };
        if !chunked {
            let mut body = vec![0; reply.header("content-length").and_then(|n| n.parse().ok()).unwrap_or(0)];
            r.read_exact(&mut body)?;
            if !body.is_empty() {
                take(serde_json::from_slice(&body)?, &mut reply);
            }
            return Ok(reply);
        }
        let mut data = Vec::new();
        loop {
            let mut l = String::new();
            r.read_line(&mut l)?;
            let n = usize::from_str_radix(l.trim(), 16).map_err(|_| bad("chunk size"))?;
            let mut chunk = vec![0; n + 2];
            r.read_exact(&mut chunk)?;
            data.extend(&chunk[..n]);
            while let Some(i) = data.windows(2).position(|w| w == b"\n\n").filter(|_| events) {
                let event: Vec<u8> = data.drain(..i + 2).collect();
                for d in event.split(|b| *b == b'\n').filter_map(|l| l.strip_prefix(b"data: ")) {
                    take(serde_json::from_slice(d)?, &mut reply);
                }
            }
            if n == 0 {
                return Ok(reply);
            }
        }
    }
}
impl HttpLink {
    pub fn new(addr: SocketAddr, token: Option<&str>) -> HttpLink {
        HttpLink { addr, token: token.map(str::to_string), session: Arc::default() }
    }
    /// The headers a conforming client sends with this message.
    pub fn headers(&self, m: &Value) -> Vec<(String, String)> {
        let mut h = vec![
            ("Content-Type".to_string(), "application/json".to_string()),
            ("Accept".into(), "application/json, text/event-stream".into()),
        ];
        if let Some(t) = &self.token {
            h.push(("Authorization".into(), format!("Bearer {t}")));
        }
        let (method, p) = (m["method"].as_str().unwrap_or(""), &m["params"]);
        if let Some(v) = p["_meta"][PROTOCOL_VERSION].as_str() {
            h.push(("MCP-Protocol-Version".into(), v.into()));
            h.push(("Mcp-Method".into(), method.into()));
            let key = match method {
                "tools/call" | "prompts/get" => "name",
                "resources/read" => "uri",
                m if m.starts_with("tasks/") => "taskId",
                _ => "",
            };
            if let Some(n) = p[key].as_str() {
                let plain = n.bytes().all(|b| (0x21..0x7f).contains(&b));
                h.push(("Mcp-Name".into(), if plain { n.into() } else { format!("=?base64?{}?=", pn_base::base64_encode(n.as_bytes())) }));
            }
        } else if let Some(s) = self.session.lock().clone() {
            h.push(("Mcp-Session-Id".into(), s));
        }
        h
    }
    /// The bytes of a request.
    pub fn raw(&self, method: &str, headers: &[(String, String)], body: &[u8]) -> Vec<u8> {
        let mut b = format!("{method} /mcp HTTP/1.1\r\nHost: {}\r\n", self.addr);
        headers.iter().for_each(|(k, v)| b += &format!("{k}: {v}\r\n"));
        b += &format!("Content-Length: {}\r\n\r\n", body.len());
        [b.as_bytes(), body].concat()
    }
    pub fn post(&self, m: &Value) -> io::Result<HttpReply> {
        self.exchange(&TcpStream::connect(self.addr)?, m, &mut |_| {})
    }
    pub fn exchange(&self, mut s: &TcpStream, m: &Value, f: &mut dyn FnMut(Value)) -> io::Result<HttpReply> {
        s.write_all(&self.raw("POST", &self.headers(m), m.to_string().as_bytes()))?;
        let mut r = BufReader::new(s);
        // The session starts with the header, so it has to be known before the body is passed on.
        let slot = self.session.clone();
        let mut first = vec![];
        let reply = HttpReply::read(&mut r, &mut |v| {
            if m["method"] == "initialize" { first.push(v) } else { f(v) }
        })?;
        if let Some(s) = reply.header("mcp-session-id") {
            *slot.lock() = Some(s.to_string());
        }
        first.into_iter().for_each(f);
        Ok(reply)
    }
}
