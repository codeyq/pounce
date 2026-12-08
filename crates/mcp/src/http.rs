//! Streamable HTTP on the loopback interface: a minimal HTTP/1.1 server, both eras on one endpoint (mcp-spec.md 5.3).

use crate::call::Sink;
use crate::exec::spawn;
use crate::peer::{Accepted, Peer, is_modern};
use crate::proto::Transport;
use crate::server::Server;
use crate::util::{b64_strict, ct_eq, hex, new_token, random};
use crate::remote::{Gate, Verdict};
use crate::wire::{self, HEADER_MISMATCH, Id, Item, Outbox, RpcError, Take};
use parking_lot::Mutex;
use pn_base::{Context, Result, logi, logw};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct HttpConfig {
    /// Loopback only. Port 0 picks a free one.
    pub addr: SocketAddr,
    pub path: String,
    /// Bearer token; `None` only for tests.
    pub token: Option<String>,
    /// Legacy clients get a session with server requests and change notifications; without, every legacy POST stands alone.
    pub sessions: bool,
    pub session_ttl: Duration,
    pub max_sessions: usize,
    pub max_body: usize,
    pub max_connections: usize,
    /// From the first byte of a request to the end of its head, and to the end of its body.
    pub head_timeout: Duration,
    pub body_timeout: Duration,
    /// Between requests on a connection that is kept alive.
    pub idle_timeout: Duration,
    /// A client that does not read for this long is dropped.
    pub write_timeout: Duration,
    /// Interval of SSE comments.
    pub keepalive: Duration,
}
impl Default for HttpConfig {
    fn default() -> Self {
        HttpConfig {
            addr: ([127, 0, 0, 1], 0).into(),
            path: "/mcp".into(),
            token: Some(new_token()),
            sessions: true,
            session_ttl: Duration::from_secs(1800),
            max_sessions: 256,
            max_body: 16 << 20,
            max_connections: 128,
            head_timeout: Duration::from_secs(10),
            body_timeout: Duration::from_secs(60),
            idle_timeout: Duration::from_secs(75),
            write_timeout: Duration::from_secs(20),
            keepalive: Duration::from_secs(15),
        }
    }
}
/// The bearer token of this installation: created once, kept in a file that only the user can read.
pub fn load_token(path: &std::path::Path) -> Result<String> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    if let Ok(t) = std::fs::read_to_string(path) {
        if t.trim().len() >= 32 {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
            return Ok(t.trim().into());
        }
        std::fs::remove_file(path)?;
    }
    let t = new_token();
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("cannot create {}", path.display()))?;
    f.write_all(t.as_bytes())?;
    Ok(t)
}

// ------------------------------------------------------------------ request head
/// Request line and headers. Names are lower case, values trimmed.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Head {
    pub method: String,
    pub path: String,
    /// Behind the question mark.
    pub query: String,
    pub http10: bool,
    headers: Vec<(String, String)>,
}
impl Head {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|h| h.0 == name).map(|h| h.1.as_str())
    }
    fn all(&self, name: &str) -> Vec<&str> {
        self.headers.iter().filter(|h| h.0 == name).map(|h| h.1.as_str()).collect()
    }
    fn has_token(&self, name: &str, token: &str) -> bool {
        self.all(name).iter().flat_map(|v| v.split(',')).any(|t| t.split(';').next().unwrap_or("").trim().eq_ignore_ascii_case(token))
    }
    /// The header must repeat a value of the body, `encoded` ones possibly as `=?base64?…?=`.
    pub fn expect(&self, name: &str, value: &str, encoded: bool) -> Result<(), RpcError> {
        let fail = |m: String| Err(RpcError::new(HEADER_MISMATCH, format!("Header mismatch: {m}")));
        let got = match self.all(&name.to_ascii_lowercase())[..] {
            [v] => v,
            [] => return fail(format!("{name} header is missing")),
            _ => return fail(format!("{name} header is repeated")),
        };
        let b64 = got.strip_prefix("=?base64?").and_then(|v| v.strip_suffix("?=")).filter(|_| encoded);
        let plain = match b64 {
            None => got.to_string(),
            Some(b) => match b64_strict(b).and_then(|b| String::from_utf8(b).ok()) {
                Some(s) => s,
                None => return fail(format!("{name} header has invalid Base64")),
            },
        };
        if plain == value { Ok(()) } else { fail(format!("{name} header value '{plain}' does not match body value '{value}'")) }
    }
    /// `x-mcp-header` parameters, which only foreign schemas use.
    pub fn expect_params(&self, schema: &Value, args: &Value) -> Result<(), RpcError> {
        for (k, p) in schema["properties"].as_object().into_iter().flatten() {
            if let Some(n) = p["x-mcp-header"].as_str() {
                let name = format!("Mcp-Param-{n}");
                match &args[k] {
                    Value::Null => {
                        if self.get(&name.to_ascii_lowercase()).is_some() {
                            return Err(RpcError::new(
                                HEADER_MISMATCH,
                                format!("Header mismatch: {name} header without a value in the body"),
                            ));
                        }
                    }
                    Value::String(s) => self.expect(&name, s, true)?,
                    v @ Value::Number(x) if self.get(&name.to_ascii_lowercase()).and_then(|h| h.parse::<f64>().ok()) != x.as_f64() => {
                        self.expect(&name, &v.to_string(), true)?
                    }
                    Value::Number(_) => {}
                    v => self.expect(&name, &v.to_string(), true)?,
                }
            }
            self.expect_params(p, &args[k])?;
        }
        Ok(())
    }
}
const MAX_HEAD: usize = 32 << 10;
/// Parses a request head from the start of `buf`. `Ok(None)`: more bytes are needed. `Err`: HTTP status.
pub(crate) fn parse_head(buf: &[u8]) -> Result<Option<(Head, usize)>, u16> {
    let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
        return if buf.len() > MAX_HEAD {
            Err(431)
        } else if buf.contains(&0) {
            Err(400)
        } else {
            Ok(None)
        };
    };
    if end > MAX_HEAD {
        return Err(431);
    }
    let token = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b));
    // Header values are opaque bytes; what is not UTF-8 cannot equal anything we compare with.
    let text = String::from_utf8_lossy(&buf[..end]);
    let mut lines = text.split("\r\n");
    let [method, target, version] = lines.next().unwrap_or("").split(' ').collect::<Vec<_>>()[..] else { return Err(400) };
    if !token(method) || target.is_empty() || target.bytes().any(|b| !(0x21..0x7f).contains(&b)) {
        return Err(400);
    }
    let http10 = match version {
        "HTTP/1.1" => false,
        "HTTP/1.0" => true,
        v if v.starts_with("HTTP/") => return Err(505),
        _ => return Err(400),
    };
    let path = target.strip_prefix("http://").map_or(target, |t| t.find('/').map_or("/", |i| &t[i..]));
    let query = path.split('#').next().and_then(|p| p.split_once('?')).map_or("", |x| x.1);
    let mut h = Head { method: method.into(), path: path.split(['?', '#']).next().unwrap_or("").into(), query: query.into(), http10, headers: vec![] };
    for l in lines {
        let (name, value) = l.split_once(':').ok_or(400u16)?;
        if !token(name) || value.bytes().any(|b| (b < 0x20 && b != b'\t') || b == 0x7f) || h.headers.len() >= 100 {
            return Err(400);
        }
        h.headers.push((name.to_ascii_lowercase(), value.trim_matches([' ', '\t']).into()));
    }
    Ok(Some((h, end + 4)))
}
/// How long the body is. Ambiguity is refused: it is how requests are smuggled.
#[derive(Debug, PartialEq)]
pub(crate) enum BodyLen {
    Fixed(usize),
    Chunked,
}
pub(crate) fn body_len(h: &Head) -> Result<BodyLen, u16> {
    let (te, cl) = (h.all("transfer-encoding"), h.all("content-length"));
    match (&te[..], &cl[..]) {
        ([], []) => Ok(BodyLen::Fixed(0)),
        ([], [n, rest @ ..]) if rest.iter().all(|r| r == n) && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => {
            Ok(BodyLen::Fixed(n.parse().map_err(|_| 413u16)?))
        }
        ([t], []) if t.eq_ignore_ascii_case("chunked") && !h.http10 => Ok(BodyLen::Chunked),
        ([_, ..], []) => Err(501),
        _ => Err(400),
    }
}
/// Incremental decoder of a chunked body.
pub(crate) struct Chunked {
    pub out: Vec<u8>,
    max: usize,
    state: ChunkState,
}
enum ChunkState {
    Size,
    Data(usize),
    Crlf,
    Trailer(usize),
}
impl Chunked {
    pub fn new(max: usize) -> Chunked {
        Chunked { out: vec![], max, state: ChunkState::Size }
    }
    /// Consumes from the front of `buf`; `Ok(true)` at the end of the body. Asks for more by returning `Ok(false)`.
    pub fn feed(&mut self, buf: &mut Vec<u8>) -> Result<bool, u16> {
        let mut at = 0;
        let r = loop {
            let rest = &buf[at..];
            let line = || rest.windows(2).position(|w| w == b"\r\n");
            match &mut self.state {
                ChunkState::Data(n) => {
                    let k = (*n).min(rest.len());
                    self.out.extend(&rest[..k]);
                    at += k;
                    *n -= k;
                    if *n > 0 {
                        break Ok(false);
                    }
                    self.state = ChunkState::Crlf;
                }
                ChunkState::Crlf => match rest {
                    [b'\r', b'\n', ..] => {
                        at += 2;
                        self.state = ChunkState::Size;
                    }
                    [] | [b'\r'] => break Ok(false),
                    _ => break Err(400),
                },
                ChunkState::Size => {
                    let Some(i) = line() else { break if rest.len() > 1024 { Err(400) } else { Ok(false) } };
                    let digits = rest[..i].split(|b| *b == b';').next().unwrap_or(b"").trim_ascii();
                    let ok = (1..=8).contains(&digits.len()) && digits.iter().all(u8::is_ascii_hexdigit);
                    let Some(n) = std::str::from_utf8(digits).ok().filter(|_| ok).and_then(|d| usize::from_str_radix(d, 16).ok()) else {
                        break Err(400);
                    };
                    if self.out.len() + n > self.max {
                        break Err(413);
                    }
                    at += i + 2;
                    self.state = if n == 0 { ChunkState::Trailer(0) } else { ChunkState::Data(n) };
                }
                ChunkState::Trailer(total) => {
                    let Some(i) = line() else { break if *total + rest.len() > 8192 { Err(431) } else { Ok(false) } };
                    at += i + 2;
                    *total += i + 2;
                    if i == 0 {
                        break Ok(true);
                    }
                    if *total > 8192 {
                        break Err(431);
                    }
                }
            }
        };
        buf.drain(..at);
        r
    }
}

// ------------------------------------------------------------------ what carries it
/// A connection, whatever it is made of.
pub(crate) trait Net: Read + Write + Send {
    fn read_timeout(&mut self, t: Duration) -> std::io::Result<()>;
    /// Whether the client closed its end. Pipelined requests stay where they are.
    fn hung_up(&mut self) -> bool;
    fn end_writing(&mut self);
    fn close(&mut self);
}
impl Net for TcpStream {
    fn read_timeout(&mut self, t: Duration) -> std::io::Result<()> {
        self.set_read_timeout(Some(t))
    }
    fn hung_up(&mut self) -> bool {
        let _ = self.set_read_timeout(Some(Duration::from_millis(1)));
        match self.peek(&mut [0]) {
            Ok(n) => n == 0,
            Err(e) => !matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted),
        }
    }
    fn end_writing(&mut self) {
        let _ = self.shutdown(Shutdown::Write);
    }
    fn close(&mut self) {
        let _ = self.shutdown(Shutdown::Both);
    }
}
impl Net for pn_base::sys::tls::Stream {
    fn read_timeout(&mut self, t: Duration) -> std::io::Result<()> {
        self.set_read_timeout(Some(t));
        Ok(())
    }
    fn hung_up(&mut self) -> bool {
        self.ended()
    }
    fn end_writing(&mut self) {
        let _ = self.flush();
    }
    fn close(&mut self) {
        let _ = self.flush();
        self.shutdown()
    }
}

// ------------------------------------------------------------------ server
/// Running HTTP endpoint. Stops when dropped.
pub struct HttpServer {
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
}
pub(crate) struct Shared {
    srv: Server,
    cfg: HttpConfig,
    addr: SocketAddr,
    stop: AtomicBool,
    sessions: Mutex<HashMap<String, Session>>,
    conns: Mutex<HashMap<u64, Open>>,
    /// Of a server that others on the network reach: who may, and how often.
    pub(crate) gate: Option<Arc<Gate>>,
    next: AtomicU64,
}
/// One connection, and the peer whose subscription it carries.
struct Open {
    close: Box<dyn Fn() + Send>,
    from: Option<IpAddr>,
    who: Option<String>,
    peer: Weak<Peer>,
    made: Instant,
}
/// Connections from the network at one time: all of them, of one address, and those that have shown no token yet.
const FROM_NETWORK: usize = 64;
const OF_ADDRESS: usize = 12;
const STRANGERS: usize = 32;
/// One more from there has room, or is made room for: whoever has shown no token yet holds no more than half of the places, and of those that hold them the address that has most
/// gives its oldest to whoever comes. So strangers, however many connections they hold, do not keep a device of the person out.
fn room(all: &mut HashMap<u64, Open>, from: IpAddr) -> bool {
    let of = |all: &HashMap<u64, Open>, ip: Option<IpAddr>| all.values().filter(|o| o.from == ip).count();
    if all.len() >= FROM_NETWORK || of(all, Some(from)) >= OF_ADDRESS {
        return false;
    }
    let strange = |o: &Open| o.who.is_none();
    if all.values().filter(|o| strange(o)).count() < STRANGERS {
        return true;
    }
    let mut most: HashMap<Option<IpAddr>, usize> = HashMap::new();
    all.values().filter(|o| strange(o)).for_each(|o| *most.entry(o.from).or_default() += 1);
    let Some((&ip, &n)) = most.iter().max_by_key(|x| *x.1) else { return true };
    // (who holds as many as anybody waits for their own)
    if most.get(&Some(from)).is_some_and(|m| *m >= n) {
        return false;
    }
    let Some(oldest) = all.iter().filter(|(_, o)| strange(o) && o.from == ip).min_by_key(|(_, o)| o.made).map(|x| *x.0) else { return false };
    if let Some(o) = all.remove(&oldest) {
        (o.close)()
    }
    true
}
#[derive(Clone)]
struct Session {
    peer: Arc<Peer>,
    used: Instant,
    /// Number of the GET stream that currently receives unsolicited messages.
    stream: Arc<AtomicU64>,
}
impl HttpServer {
    pub fn start(srv: &Server, cfg: HttpConfig) -> Result<HttpServer> {
        pn_base::ensure!(cfg.addr.ip().is_loopback(), "refusing to listen on {}: only loopback addresses are allowed", cfg.addr);
        let l = TcpListener::bind(cfg.addr).with_context(|| format!("cannot listen on {}", cfg.addr))?;
        let shared = Arc::new(Shared {
            srv: srv.clone(),
            addr: l.local_addr()?,
            cfg,
            stop: AtomicBool::new(false),
            sessions: Mutex::default(),
            conns: Mutex::default(),
            gate: None,
            next: AtomicU64::new(1),
        });
        logi!("mcp", "HTTP endpoint http://{}{}", shared.addr, shared.cfg.path);
        let sh = shared.clone();
        let thread = std::thread::Builder::new().name("mcp-http".into()).spawn(move || accept(&l, &sh))?;
        Ok(HttpServer { shared, thread: Some(thread) })
    }
    pub fn addr(&self) -> SocketAddr {
        self.shared.addr
    }
    pub fn url(&self) -> String {
        format!("http://{}{}", self.shared.addr, self.shared.cfg.path)
    }
    pub fn token(&self) -> Option<&str> {
        self.shared.cfg.token.as_deref()
    }
    /// Ends open streams gracefully, then closes every connection.
    pub fn stop(&mut self) {
        if self.shared.stop.swap(true, Ordering::SeqCst) {
            return;
        }
        let _ = TcpStream::connect_timeout(&self.shared.addr, Duration::from_millis(500));
        self.thread.take().map(|t| t.join());
        let sessions: Vec<_> = self.shared.sessions.lock().drain().map(|x| x.1).collect();
        sessions.iter().for_each(|s| s.peer.close());
        let subscribed: Vec<_> = self.shared.conns.lock().iter().filter_map(|(n, c)| Some((*n, c.peer.upgrade()?))).collect();
        subscribed.iter().for_each(|(_, p)| p.end_subs("server shutdown"));
        // The connection threads write the last events; everything else is cut off.
        let end = Instant::now() + Duration::from_millis(500);
        while Instant::now() < end && subscribed.iter().any(|(n, _)| self.shared.conns.lock().contains_key(n)) {
            std::thread::sleep(Duration::from_millis(2));
        }
        self.shared.conns.lock().values().for_each(|c| (c.close)());
    }
}
impl Drop for HttpServer {
    fn drop(&mut self) {
        self.stop()
    }
}
fn accept(l: &TcpListener, sh: &Arc<Shared>) {
    loop {
        let conn = l.accept();
        if sh.stop.load(Ordering::SeqCst) {
            return;
        }
        let Ok((s, _)) = conn else {
            std::thread::sleep(Duration::from_millis(20));
            continue;
        };
        let _ = (s.set_nodelay(true), s.set_write_timeout(Some(sh.cfg.write_timeout)));
        let full = sh.conns.lock().len() >= sh.cfg.max_connections;
        let Some(copy) = s.try_clone().ok().filter(|_| !full) else {
            let _ = (&s).write_all(b"HTTP/1.1 503 Service Unavailable\r\nConnection: close\r\nContent-Length: 0\r\n\r\n");
            continue;
        };
        sh.take(Box::new(s), Box::new(move || _ = copy.shutdown(Shutdown::Both)), None)
    }
}
impl Shared {
    pub(crate) fn remote(srv: &Server, cfg: HttpConfig, addr: SocketAddr, gate: Arc<Gate>) -> Arc<Shared> {
        Arc::new(Shared { srv: srv.clone(), cfg, addr, stop: AtomicBool::new(false), sessions: Mutex::default(), conns: Mutex::default(), gate: Some(gate), next: AtomicU64::new(1) })
    }
    /// A connection that was accepted: served on a thread of its own until it ends.
    pub(crate) fn take(self: &Arc<Self>, s: Box<dyn Net>, close: Box<dyn Fn() + Send>, from: Option<IpAddr>) {
        let n = self.next.fetch_add(1, Ordering::AcqRel);
        {
            let mut all = self.conns.lock();
            if from.is_some_and(|ip| !room(&mut all, ip)) {
                return close();
            }
            all.insert(n, Open { close, from, who: None, peer: Weak::new(), made: Instant::now() });
        }
        self.sweep();
        let sh = self.clone();
        let ok = spawn("mcp-http-conn", move || {
            let mut c = Conn { sh: &sh, s, buf: vec![], n, from, who: None };
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| c.serve()));
            c.s.close();
            sh.conns.lock().remove(&n);
            if r.is_err() {
                logw!("mcp", "HTTP connection thread panicked");
            }
        });
        if !ok {
            self.conns.lock().remove(&n);
        }
    }
    /// How many are open, and how many of them come from there.
    pub(crate) fn open(&self, from: IpAddr) -> (usize, usize) {
        let c = self.conns.lock();
        (c.len(), c.values().filter(|o| o.from == Some(from)).count())
    }
    /// Everything ends: calls, streams, connections.
    pub(crate) fn end(&self) {
        self.stop.store(true, Ordering::SeqCst);
        let sessions: Vec<_> = self.sessions.lock().drain().map(|x| x.1).collect();
        sessions.iter().for_each(|s| s.peer.close());
        let peers: Vec<_> = self.conns.lock().values().filter_map(|c| c.peer.upgrade()).collect();
        peers.iter().for_each(|p| p.end_subs("server shutdown"));
        self.conns.lock().values().for_each(|c| (c.close)())
    }
    /// Ends what somebody has open.
    pub(crate) fn end_of(&self, who: &str) {
        let of: Vec<_> = self.sessions.lock().extract_if(|_, s| s.peer.who() == Some(who)).map(|x| x.1).collect();
        of.iter().for_each(|s| s.peer.close());
        let c = self.conns.lock();
        c.values().filter(|o| o.who.as_deref() == Some(who)).for_each(|o| (o.close)())
    }
}
impl Shared {
    /// Forgets sessions that nobody uses.
    fn sweep(&self) {
        let dead: Vec<Session> = {
            let mut m = self.sessions.lock();
            let mut dead: Vec<Session> = m
                .extract_if(|_, s| s.used.elapsed() > self.cfg.session_ttl && !s.peer.streaming.load(Ordering::SeqCst))
                .map(|x| x.1)
                .collect();
            while m.len() > self.cfg.max_sessions {
                let Some(id) = m.iter().min_by_key(|(_, s)| s.used).map(|(k, _)| k.clone()) else { break };
                dead.extend(m.remove(&id));
            }
            dead
        };
        dead.iter().for_each(|s| s.peer.close());
    }
    fn local_host(&self, host: &str) -> bool {
        let names =
            [format!("127.0.0.1:{}", self.addr.port()), format!("localhost:{}", self.addr.port()), format!("[::1]:{}", self.addr.port())];
        names.iter().any(|n| n.eq_ignore_ascii_case(host))
    }
}
/// DNS rebinding defence: pages of other sites carry their own origin.
fn local_origin(o: &str) -> bool {
    let Some(rest) = o.strip_prefix("http://").or_else(|| o.strip_prefix("https://")) else { return false };
    let host = rest.rsplit_once(':').filter(|(_, p)| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())).map_or(rest, |x| x.0);
    ["127.0.0.1", "localhost", "[::1]"].iter().any(|n| n.eq_ignore_ascii_case(host))
}

/// Collects the messages of one POST. `sse`: the client accepts a stream, so messages may precede the response.
struct HttpSink {
    out: Arc<Outbox>,
    sse: bool,
    ask: bool,
}
impl Sink for HttpSink {
    fn notify(&self, msg: Vec<u8>, droppable: bool) {
        if self.sse && !self.out.offer(msg, if droppable { 4 << 20 } else { usize::MAX }) {
            // The client does not read its stream.
            self.out.close();
        }
    }
    fn respond(&self, msg: Vec<u8>, status: u16) {
        self.out.push(msg, Some(status));
        self.out.close();
    }
    fn cancelled(&self) {
        self.out.close()
    }
    fn can_ask(&self) -> bool {
        self.sse && self.ask
    }
    fn streams(&self) -> bool {
        self.sse
    }
}

struct Conn<'a> {
    sh: &'a Arc<Shared>,
    s: Box<dyn Net>,
    buf: Vec<u8>,
    n: u64,
    from: Option<IpAddr>,
    /// Whose token the request has (of a server that others reach).
    who: Option<String>,
}
/// Why a connection ends without an answer.
struct Gone;
impl From<std::io::Error> for Gone {
    fn from(_: std::io::Error) -> Gone {
        Gone
    }
}
impl Conn<'_> {
    fn serve(&mut self) {
        while !self.sh.stop.load(Ordering::SeqCst) {
            if !matches!(self.one(), Ok(true)) {
                return;
            }
        }
    }
    /// Reads more bytes; fails at the deadline and at the end of the stream, which a stopping server brings about.
    fn fill(&mut self, end: Instant) -> Result<(), Gone> {
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Gone);
            }
            self.s.read_timeout(left)?;
            let n = self.buf.len();
            self.buf.resize(n + n.clamp(8 << 10, 1 << 20), 0);
            let r = self.s.read(&mut self.buf[n..]);
            self.buf.truncate(n + *r.as_ref().unwrap_or(&0));
            match r {
                Ok(0) => return Err(Gone),
                Ok(_) => return Ok(()),
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
                Err(_) => return Err(Gone),
            }
        }
    }
    /// One request and its response. `Ok(true)`: keep the connection.
    fn one(&mut self) -> Result<bool, Gone> {
        // (from the network, whoever has shown no token is not waited for)
        let mut end = Instant::now() + if self.sh.gate.is_some() && self.who.is_none() { self.sh.cfg.head_timeout } else { self.sh.cfg.idle_timeout };
        let mut started = false;
        if self.buf.is_empty() {
            self.buf.shrink_to(1 << 20);
        }
        let head = loop {
            // Tolerate blank lines between requests.
            while self.buf.starts_with(b"\r\n") {
                self.buf.drain(..2);
            }
            if !self.buf.is_empty() && !std::mem::replace(&mut started, true) {
                end = Instant::now() + self.sh.cfg.head_timeout;
            }
            match parse_head(&self.buf) {
                Ok(Some((h, n))) => {
                    self.buf.drain(..n);
                    break h;
                }
                Ok(None) => {}
                Err(status) => return self.refuse(status, "", None),
            }
            if self.fill(end).is_err() {
                // A request that trickles in is answered; silence between requests is not.
                return if started && Instant::now() >= end { self.refuse(408, "", None) } else { Err(Gone) };
            }
        };
        if let Some(gate) = self.sh.gate.clone() {
            return self.at_the_gate(&gate, head);
        }
        let cfg = &self.sh.cfg;
        let allowed = if cfg.sessions { "Allow: POST, GET, DELETE\r\n" } else { "Allow: POST\r\n" };
        let hosts = head.all("host");
        if !matches!(hosts[..], [h] if self.sh.local_host(h)) || head.get("origin").is_some_and(|o| !local_origin(o)) {
            return self.refuse(403, "", Some(RpcError::invalid("Forbidden: Host or Origin is not local")));
        }
        if head.path != cfg.path {
            return self.refuse(404, "", None);
        }
        if let Some(t) = &cfg.token {
            let given = head
                .get("authorization")
                .and_then(|a| a.split_once(' '))
                .filter(|(s, _)| s.eq_ignore_ascii_case("bearer"))
                .map_or("", |x| x.1.trim());
            if !ct_eq(given.as_bytes(), t.as_bytes()) {
                return self.refuse(401, "WWW-Authenticate: Bearer\r\n", None);
            }
        }
        match head.method.as_str() {
            "POST" => self.post(head),
            "GET" if cfg.sessions => self.stream(head),
            "DELETE" if cfg.sessions => self.delete(head),
            _ => self.refuse(405, allowed, None),
        }
    }
    /// A request from the network: how often, to whom, by whom; then it is a request like every other.
    fn at_the_gate(&mut self, gate: &Arc<Gate>, head: Head) -> Result<bool, Gone> {
        self.who = None;
        let from = self.from.unwrap_or(IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
        if let Some(wait) = gate.too_often(from) {
            return self.refuse(429, &format!("Retry-After: {wait}\r\n"), None);
        }
        let hosts = head.all("host");
        if !matches!(hosts[..], [h] if gate.is_host(h)) || head.get("origin").is_some_and(|o| !gate.is_origin(o)) {
            return self.refuse(403, "", Some(RpcError::invalid("Forbidden: Host or Origin is not this server")));
        }
        if head.path != self.sh.cfg.path {
            // discovery and authorization, which nobody has a token for
            let body = match head.method.as_str() {
                "POST" => match self.small_body(&head, 16 << 10)? {
                    Ok(b) => b,
                    Err(status) => return self.refuse(status, "", None),
                },
                "GET" => vec![],
                _ => return self.refuse(405, "Allow: GET, POST\r\n", None),
            };
            let a = gate.answer(&head.method, &head.path, &head.query, head.get("content-type").unwrap_or(""), &body, from);
            let extra: String = a.headers.iter().map(|(k, v)| format!("{k}: {v}\r\n")).collect();
            return self.respond_with(a.status, &extra, a.mime, a.body.as_bytes(), false);
        }
        let given = head.get("authorization").and_then(|a| a.split_once(' ')).filter(|(s, _)| s.eq_ignore_ascii_case("bearer")).map_or("", |x| x.1.trim());
        match gate.admit(given, from) {
            Verdict::Yes(who) => {
                if let Some(c) = self.sh.conns.lock().get_mut(&self.n) {
                    c.who = Some(who.clone())
                }
                self.who = Some(who)
            }
            Verdict::No(error) => {
                let e = if error.is_empty() { String::new() } else { format!(", error=\"{error}\"") };
                return self.refuse(401, &format!("WWW-Authenticate: Bearer resource_metadata=\"{}\", scope=\"{}\"{e}\r\n", gate.metadata_url(), crate::remote::SCOPES.join(" ")), None);
            }
            Verdict::Later(wait) => return self.refuse(429, &format!("Retry-After: {wait}\r\n"), None),
        }
        match head.method.as_str() {
            "POST" => self.post(head),
            "GET" if self.sh.cfg.sessions => self.stream(head),
            "DELETE" if self.sh.cfg.sessions => self.delete(head),
            _ => self.refuse(405, "Allow: POST, GET, DELETE\r\n", None),
        }
    }
    fn small_body(&mut self, head: &Head, most: usize) -> Result<Result<Vec<u8>, u16>, Gone> {
        match body_len(head) {
            Ok(BodyLen::Fixed(n)) if n <= most => self.body(head),
            Ok(BodyLen::Fixed(_)) => Ok(Err(413)),
            Ok(BodyLen::Chunked) => Ok(Err(411)),
            Err(s) => Ok(Err(s)),
        }
    }
    fn body(&mut self, head: &Head) -> Result<Result<Vec<u8>, u16>, Gone> {
        let max = self.sh.cfg.max_body;
        let len = match body_len(head) {
            Ok(BodyLen::Fixed(n)) if n > max => return Ok(Err(413)),
            Ok(l) => l,
            Err(s) => return Ok(Err(s)),
        };
        if head.has_token("expect", "100-continue") && self.buf.is_empty() && !head.http10 {
            self.s.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
        }
        let end = Instant::now() + self.sh.cfg.body_timeout;
        let mut chunks = Chunked::new(max);
        loop {
            match len {
                BodyLen::Fixed(n) if self.buf.len() >= n => return Ok(Ok(self.buf.drain(..n).collect())),
                BodyLen::Fixed(_) => {}
                BodyLen::Chunked => match chunks.feed(&mut self.buf) {
                    Ok(true) => return Ok(Ok(chunks.out)),
                    Ok(false) => {}
                    Err(s) => return Ok(Err(s)),
                },
            }
            if self.fill(end).is_err() {
                return if Instant::now() >= end { Ok(Err(408)) } else { Err(Gone) };
            }
        }
    }
    // -------------------------------------------------------------- POST
    fn post(&mut self, head: Head) -> Result<bool, Gone> {
        if !head.get("content-type").is_some_and(|c| c.split(';').next().unwrap_or("").trim().eq_ignore_ascii_case("application/json")) {
            return self.refuse(415, "", None);
        }
        let body = match self.body(&head)? {
            Ok(b) => b,
            Err(s) => return self.refuse(s, "", None),
        };
        let keep = !head.has_token("connection", "close") && (!head.http10 || head.has_token("connection", "keep-alive"));
        let v = match wire::parse(&body) {
            Ok(v) => v,
            Err(e) => return self.fail(400, None, &e, keep),
        };
        let modern = v["method"].as_str().is_some_and(|m| is_modern(m, v.get("params"), Some(&head)));
        // The peer this message belongs to: a session (legacy) or nothing but itself.
        let core = &self.sh.srv.0;
        let id = v.get("id").and_then(Id::parse);
        let mut opened = None;
        let peer = if modern || v["method"] == "initialize" || !self.sh.cfg.sessions {
            let p = Peer::new(core, Transport::Http, Arc::default());
            if let Some(w) = &self.who {
                p.is(w)
            }
            if !modern && self.sh.cfg.sessions && v["method"] == "initialize" && id.is_some() {
                p.attach();
                opened = Some(hex(&random::<16>()));
            }
            p
        } else {
            match self.session(&head) {
                Ok(s) => s.peer,
                Err((status, e)) => return self.fail(status, id.as_ref(), &e, keep),
            }
        };
        let in_session = !modern && self.sh.cfg.sessions;
        let sse = head.has_token("accept", "text/event-stream") || head.has_token("accept", "*/*");
        let sink = Arc::new(HttpSink { out: Arc::default(), sse, ask: in_session });
        let dyn_sink: Arc<dyn Sink> = sink.clone();
        let accepted = if let Value::Array(items) = v {
            match peer.batch(items, &dyn_sink) {
                Ok(true) => Accepted::Request,
                Ok(false) => Accepted::Notification,
                Err(e) => Accepted::Bad(None, e),
            }
        } else {
            peer.message(v, &body, &dyn_sink, Some(&head))
        };
        match accepted {
            Accepted::Notification => self.respond(202, "", b"", keep),
            Accepted::Reply if in_session => self.respond(202, "", b"", keep),
            Accepted::Reply => self.fail(400, None, &RpcError::invalid("Invalid Request: responses are not accepted here"), keep),
            Accepted::Bad(id, e) => self.fail(e.status(modern), id.as_ref(), &e, keep),
            Accepted::Request => {
                if peer.is_subscribed() {
                    if let Some(c) = self.sh.conns.lock().get_mut(&self.n) {
                        c.peer = Arc::downgrade(&peer);
                    }
                }
                let mut extra = String::new();
                if let Some(sid) = opened.filter(|_| peer.rev().is_some()) {
                    extra = format!("MCP-Session-Id: {sid}\r\n");
                    self.sh.sessions.lock().insert(sid, Session { peer: peer.clone(), used: Instant::now(), stream: Arc::default() });
                    self.sh.sweep();
                }
                let r = self.pump(&peer, &sink.out, &extra, &head, keep, modern);
                // Modern: hanging up cancels. Legacy: the call goes on.
                if modern {
                    peer.close();
                }
                sink.out.abandon();
                r
            }
        }
    }
    fn session(&self, head: &Head) -> Result<Session, (u16, RpcError)> {
        let Some(id) = head.get("mcp-session-id") else {
            return Err((400, RpcError::invalid("Bad Request: Mcp-Session-Id header is required")));
        };
        let mut m = self.sh.sessions.lock();
        // (a session is of whoever began it)
        let s = m.get_mut(id).filter(|s| s.peer.who() == self.who.as_deref()).ok_or((404, RpcError::invalid("Session not found")))?;
        s.used = Instant::now();
        Ok(s.clone())
    }
    /// Sends what comes out of `out`: one JSON response, or an SSE stream if something precedes it.
    fn pump(&mut self, peer: &Peer, out: &Outbox, extra: &str, head: &Head, keep: bool, modern: bool) -> Result<bool, Gone> {
        let mut sse: Option<Sse> = None;
        let start = Instant::now();
        let mut last = start;
        loop {
            // Messages wake this up. In between it only looks whether the client is still there: often for a call, rarely for a subscription.
            let poll = if peer.is_subscribed() {
                1000
            } else if start.elapsed().as_millis() < 200 {
                20
            } else {
                100
            };
            match out.take(Some(Duration::from_millis(poll))) {
                Take::Items(items) => {
                    let size = items.iter().map(|i| i.bytes.len()).sum();
                    if sse.is_none() && items.len() == 1 && items[0].last.is_some() {
                        return self.respond_with(items[0].last.unwrap_or(200), extra, "application/json", &items[0].bytes, keep);
                    }
                    let s = match &mut sse {
                        Some(s) => s,
                        None => sse.insert(Sse::begin(&mut *self.s, extra, head.http10, keep)?),
                    };
                    for i in &items {
                        s.event(&mut *self.s, i)?;
                    }
                    out.wrote(size);
                    last = Instant::now();
                }
                Take::Closed => {
                    // Cancelled, or the end of a stream.
                    let s = match &mut sse {
                        Some(s) => s,
                        None => sse.insert(Sse::begin(&mut *self.s, extra, head.http10, keep)?),
                    };
                    s.end(&mut *self.s)?;
                    return Ok(keep && s.chunked);
                }
                Take::Timeout => {
                    if self.hung_up() && (modern || sse.is_some()) {
                        return Err(Gone);
                    }
                    if self.sh.stop.load(Ordering::SeqCst) {
                        return Err(Gone);
                    }
                    if let Some(s) = sse.as_mut().filter(|_| last.elapsed() >= self.sh.cfg.keepalive) {
                        s.raw(&mut *self.s, b":\n\n")?;
                        last = Instant::now();
                    }
                }
            }
        }
    }
    /// Whether the client closed its end. Pipelined requests stay in the socket.
    fn hung_up(&mut self) -> bool {
        self.s.hung_up()
    }
    // -------------------------------------------------------------- GET, DELETE (legacy sessions)
    fn stream(&mut self, head: Head) -> Result<bool, Gone> {
        if !head.has_token("accept", "text/event-stream") || head.get("mcp-session-id").is_none() {
            return self.refuse(405, "Allow: POST, GET, DELETE\r\n", None);
        }
        let s = match self.session(&head) {
            Ok(s) => s,
            Err((status, e)) => return self.fail(status, None, &e, true),
        };
        // The newest stream receives the messages; an older one ends.
        s.stream.store(self.n, Ordering::SeqCst);
        s.peer.streaming.store(true, Ordering::SeqCst);
        let mut sse = Sse::begin(&mut *self.s, "", head.http10, false)?;
        let mut last = Instant::now();
        let n = self.n;
        let mine = || s.stream.load(Ordering::SeqCst) == n;
        let r = loop {
            if !mine() || s.peer.is_closed() || self.sh.stop.load(Ordering::SeqCst) {
                break sse.end(&mut *self.s);
            }
            let r = match s.peer.out.take(Some(Duration::from_millis(1000))) {
                Take::Items(items) => {
                    last = Instant::now();
                    let r = items.iter().try_for_each(|i| sse.event(&mut *self.s, i));
                    s.peer.out.wrote(items.iter().map(|i| i.bytes.len()).sum());
                    r
                }
                Take::Closed => break sse.end(&mut *self.s),
                Take::Timeout if self.hung_up() => break Err(Gone),
                Take::Timeout if last.elapsed() >= self.sh.cfg.keepalive => {
                    last = Instant::now();
                    sse.raw(&mut *self.s, b":\n\n")
                }
                Take::Timeout => Ok(()),
            };
            if r.is_err() {
                break r;
            }
        };
        if mine() {
            s.peer.streaming.store(false, Ordering::SeqCst);
        }
        if let Some(x) = self.sh.sessions.lock().get_mut(head.get("mcp-session-id").unwrap_or("")) {
            x.used = Instant::now();
        }
        r.map(|_| false)
    }
    fn delete(&mut self, head: Head) -> Result<bool, Gone> {
        let who = self.who.clone();
        let mine = |id: &str| {
            let mut m = self.sh.sessions.lock();
            if m.get(id).is_some_and(|s| s.peer.who() == who.as_deref()) { m.remove(id) } else { None }
        };
        match head.get("mcp-session-id").map(mine) {
            Some(Some(s)) => {
                s.peer.close();
                self.respond(204, "", b"", true)
            }
            Some(None) => self.fail(404, None, &RpcError::invalid("Session not found"), true),
            None => self.refuse(405, "Allow: POST, GET, DELETE\r\n", None),
        }
    }
    // -------------------------------------------------------------- responses
    fn respond(&mut self, status: u16, extra: &str, body: &[u8], keep: bool) -> Result<bool, Gone> {
        self.respond_with(status, extra, "", body, keep)
    }
    fn respond_with(&mut self, status: u16, extra: &str, mime: &str, body: &[u8], keep: bool) -> Result<bool, Gone> {
        let mime = if mime.is_empty() { String::new() } else { format!("Content-Type: {mime}\r\n") };
        let len = if status == 204 { String::new() } else { format!("Content-Length: {}\r\n", body.len()) };
        let conn = if keep { "" } else { "Connection: close\r\n" };
        let mut b = format!("HTTP/1.1 {status} {}\r\n{mime}{len}{extra}{conn}\r\n", reason(status)).into_bytes();
        b.extend(body);
        self.s.write_all(&b)?;
        Ok(keep)
    }
    /// JSON-RPC error after the body has been read.
    fn fail(&mut self, status: u16, id: Option<&Id>, e: &RpcError, keep: bool) -> Result<bool, Gone> {
        self.respond_with(status, "", "application/json", &wire::error(id, e), keep)
    }
    /// Refusal before the body has been read: answer, then swallow what is still coming so that the answer is not lost in a reset.
    fn refuse(&mut self, status: u16, extra: &str, e: Option<RpcError>) -> Result<bool, Gone> {
        let body = e.map(|e| wire::error(None, &e)).unwrap_or_default();
        self.respond_with(status, extra, if body.is_empty() { "" } else { "application/json" }, &body, false)?;
        self.s.end_writing();
        let end = Instant::now() + Duration::from_secs(1);
        let mut total = 0;
        while total < 32 << 20 && self.fill(end).is_ok() {
            total += self.buf.len();
            self.buf.clear();
        }
        Err(Gone)
    }
}
/// An event stream: chunked, or until the connection closes for HTTP/1.0.
struct Sse {
    chunked: bool,
}
impl Sse {
    fn begin(s: &mut dyn Net, extra: &str, http10: bool, keep: bool) -> Result<Sse, Gone> {
        let mode = if http10 {
            "Connection: close\r\n"
        } else if keep {
            "Transfer-Encoding: chunked\r\n"
        } else {
            "Transfer-Encoding: chunked\r\nConnection: close\r\n"
        };
        let h = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache, no-transform\r\nX-Accel-Buffering: no\r\n{extra}{mode}\r\n"
        );
        s.write_all(h.as_bytes())?;
        Ok(Sse { chunked: !http10 })
    }
    fn raw(&mut self, s: &mut dyn Net, data: &[u8]) -> Result<(), Gone> {
        let b = if self.chunked { [format!("{:x}\r\n", data.len()).as_bytes(), data, b"\r\n"].concat() } else { data.to_vec() };
        Ok(s.write_all(&b)?)
    }
    fn event(&mut self, s: &mut dyn Net, i: &Item) -> Result<(), Gone> {
        self.raw(s, &[b"event: message\ndata: ", &i.bytes[..], b"\n\n"].concat())
    }
    fn end(&mut self, s: &mut dyn Net) -> Result<(), Gone> {
        if self.chunked {
            s.write_all(b"0\r\n\r\n")?;
        }
        Ok(())
    }
}
fn reason(status: u16) -> &'static str {
    const R: [(u16, &str); 20] = [
        (200, "OK"),
        (201, "Created"),
        (302, "Found"),
        (202, "Accepted"),
        (204, "No Content"),
        (400, "Bad Request"),
        (401, "Unauthorized"),
        (403, "Forbidden"),
        (404, "Not Found"),
        (405, "Method Not Allowed"),
        (406, "Not Acceptable"),
        (408, "Request Timeout"),
        (413, "Content Too Large"),
        (415, "Unsupported Media Type"),
        (429, "Too Many Requests"),
        (431, "Request Header Fields Too Large"),
        (500, "Internal Server Error"),
        (501, "Not Implemented"),
        (503, "Service Unavailable"),
        (505, "HTTP Version Not Supported"),
    ];
    R.iter().find(|r| r.0 == status).map_or("Error", |r| r.1)
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Strangers of a few addresses hold as many connections as they can: a device of the person comes in, and what is paired stays.
    #[test]
    fn strangers_do_not_keep_a_device_out() {
        use std::sync::atomic::AtomicUsize;
        let ip = |i: u8| IpAddr::V4(std::net::Ipv4Addr::new(10, 0, 0, i));
        let closed = Arc::new(AtomicUsize::new(0));
        let mut all: HashMap<u64, Open> = HashMap::new();
        let mut n = 0;
        let mut come = |all: &mut HashMap<u64, Open>, i: u8, who: Option<&str>| {
            let ok = room(all, ip(i));
            if ok {
                n += 1;
                let c = closed.clone();
                all.insert(n, Open { close: Box::new(move || _ = c.fetch_add(1, Ordering::SeqCst)), from: Some(ip(i)), who: who.map(str::to_string), peer: Weak::new(), made: Instant::now() });
            }
            ok
        };
        assert!(come(&mut all, 200, Some("remote Pad")), "paired, and at work");
        for _ in 0..12 {
            (1..=6).for_each(|i| _ = come(&mut all, i, None));
        }
        let strange = |all: &HashMap<u64, Open>| all.values().filter(|o| o.who.is_none()).count();
        assert_eq!(strange(&all), STRANGERS, "half of the places, and no more");
        // another device of the person, and another one behind it
        let before = closed.load(Ordering::SeqCst);
        assert!(come(&mut all, 201, None) && come(&mut all, 202, None));
        assert_eq!((strange(&all), closed.load(Ordering::SeqCst)), (STRANGERS, before + 2), "whoever had most gave one");
        for i in [200, 201, 202] {
            assert!(all.values().any(|o| o.from == Some(ip(i))), "{i} is there");
        }
        // who has most waits, and one address has a dozen at most
        let most = (1..=6).max_by_key(|i| all.values().filter(|o| o.from == Some(ip(*i))).count()).unwrap();
        assert!(!come(&mut all, most, None));
        let mut few: HashMap<u64, Open> = HashMap::new();
        assert_eq!((0..20).filter(|_| come(&mut few, 9, None)).count(), OF_ADDRESS);
    }
}
