//! The stdio process that MCP clients start: answers the static methods from its own copy of the registry and passes everything else on to the app or the headless engine
//! behind the Unix socket. It holds no state that matters, so it may be killed at any time (mcp-spec.md 2, 5.2).

use crate::call::Call;
use crate::content::{ToolOutput, tool_result};
use crate::exec::spawn;
use crate::line::{is_private, serve_stdio};
use crate::peer::Peer;
use crate::proto::*;
use crate::registry::{Change, Tool};
use crate::server::{Core, Forward, Server};
use crate::wire::{self, Id, Line, LineReader, RpcError};
use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::Mutex;
use pn_base::{Context, Result, logi, logw};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

type StartFn = Arc<dyn Fn() -> Result<()> + Send + Sync>;
/// `Shim::new(socket_path()).start_with(|| spawn_headless_engine()).serve(&server)`
pub struct Shim {
    socket: PathBuf,
    start: Option<StartFn>,
    timeout: Duration,
    key: Option<String>,
}
impl Shim {
    pub fn new(socket: impl Into<PathBuf>) -> Shim {
        Shim { socket: socket.into(), start: None, timeout: Duration::from_secs(15), key: None }
    }
    /// Called when nobody listens on the socket and a request needs the engine. It starts one and may return before that is ready.
    pub fn start_with(mut self, f: impl Fn() -> Result<()> + Send + Sync + 'static) -> Shim {
        self.start = Some(Arc::new(f));
        self
    }
    /// The key that the socket wants (`UnixServer::for_one`).
    pub fn key(mut self, key: impl Into<String>) -> Shim {
        self.key = Some(key.into());
        self
    }
    /// How long to wait for the engine to listen.
    pub fn timeout(mut self, d: Duration) -> Shim {
        self.timeout = d;
        self
    }
    /// Serves one client on stdin and stdout until it closes stdin. `srv` needs the registered tools, but not working handlers.
    pub fn serve(self, srv: &Server) -> Result<()> {
        self.attach(srv)?;
        serve_stdio(srv)
    }
    /// From now on `srv` forwards what it cannot answer. One server, one client.
    pub fn attach(self, srv: &Server) -> Result<()> {
        let (tx, rx) = unbounded();
        let up = Arc::new(Upstream { shim: self, core: Arc::downgrade(&srv.0), tx, st: Mutex::default() });
        let weak = Arc::downgrade(&up);
        pn_base::ensure!(srv.0.forward.set(up).is_ok(), "this server already has a shim");
        spawn("mcp-shim", move || pump(&rx, &weak));
        Ok(())
    }
}

struct Upstream {
    shim: Shim,
    core: Weak<Core>,
    tx: Sender<Cmd>,
    st: Mutex<State>,
}
#[derive(Default)]
struct State {
    conn: Option<Arc<UnixStream>>,
    /// Forwarded and not yet answered.
    open: HashMap<Id, Arc<Call>>,
    peer: Weak<Peer>,
    /// The engine has another registry: its lists count.
    differs: bool,
    /// Our own subscription at the engine: its number and the resources in it.
    listen: u64,
    watched: Option<HashSet<String>>,
}
enum Cmd {
    Call(Arc<Call>, Vec<u8>),
    /// Only of interest to a connected engine.
    Raw(Vec<u8>),
    Session,
}
fn pump(rx: &Receiver<Cmd>, up: &Weak<Upstream>) {
    while let Ok(cmd) = rx.recv() {
        let Some(up) = up.upgrade() else { return };
        match cmd {
            Cmd::Call(c, _) if c.is_cancelled() => {}
            Cmd::Call(c, raw) => {
                // A line that could not be written completely has no newline, so the engine ignores it and sending it again is safe.
                let r = up.connect().and_then(|s| up.send(&c, &s, &raw).or_else(|_| up.connect().and_then(|s| up.send(&c, &s, &raw))));
                if let Err(e) = r {
                    up.fail(&c, &format!("Pounce is not running and could not be started: {e:#}. Open Pounce and try again."));
                }
            }
            Cmd::Raw(raw) => {
                let conn = up.st.lock().conn.clone();
                if let Some(s) = conn {
                    let _ = write(&s, &raw);
                }
            }
            Cmd::Session => {
                let conn = up.st.lock().conn.clone();
                if let Some(s) = conn {
                    let _ = up.introduce(&s);
                }
            }
        }
    }
}
fn write(mut s: &UnixStream, line: &[u8]) -> std::io::Result<()> {
    s.write_all(&[line, b"\n"].concat())
}

impl Upstream {
    /// The connection to the engine, which is started if necessary.
    fn connect(self: &Arc<Self>) -> Result<Arc<UnixStream>> {
        if let Some(s) = &self.st.lock().conn {
            return Ok(s.clone());
        }
        let (end, mut started) = (Instant::now() + self.shim.timeout, false);
        let dir = self.shim.socket.parent().context("socket path without directory")?;
        let s = loop {
            match UnixStream::connect(&self.shim.socket) {
                Ok(_) if !is_private(dir) => pn_base::bail!("{} is accessible by others", dir.display()),
                Ok(s) => break Arc::new(s),
                Err(e) if started && Instant::now() >= end => return Err(e).context("it does not answer"),
                Err(_) if started => std::thread::sleep(Duration::from_millis(20)),
                Err(e) => match &self.shim.start {
                    Some(f) => {
                        logi!("mcp", "starting the engine: {e}");
                        f()?;
                        started = true;
                    }
                    None => return Err(e).with_context(|| format!("nobody listens on {}", self.shim.socket.display())),
                },
            }
        };
        s.set_write_timeout(self.core.upgrade().map(|c| c.cfg.write_timeout))?;
        {
            let mut st = self.st.lock();
            st.conn = Some(s.clone());
            (st.watched, st.differs) = (None, false);
        }
        let (up, r) = (self.clone(), s.clone());
        pn_base::ensure!(spawn("mcp-shim-read", move || up.read(&r)), "cannot start a thread");
        self.introduce(&s)?;
        Ok(s)
    }
    /// Tells the engine what the client negotiated, and subscribes to what the client wants to hear.
    fn introduce(&self, s: &UnixStream) -> Result<()> {
        let Some(core) = self.core.upgrade() else { return Ok(()) };
        let peer = self.st.lock().peer.upgrade();
        let mut hello = json!({"pounceShim": 1, "build": core.cfg.build, "pid": std::process::id()});
        if let Some(k) = &self.shim.key {
            hello["key"] = json!(k)
        }
        if let Some(p) = &peer {
            let st = p.st.lock();
            hello["cwd"] = json!(st.cwd);
            if let Some(l) = &st.legacy {
                hello["legacy"] =
                    json!({"protocolVersion": l.client.rev.as_str(), "capabilities": l.client.capabilities, "clientInfo": l.info});
            }
        }
        write(s, hello.to_string().as_bytes())?;
        let watched = core.watched();
        let mut st = self.st.lock();
        if st.watched.as_ref() == Some(&watched) {
            return Ok(());
        }
        let (old, n) = (st.watched.replace(watched.clone()).map(|_| listen_id(st.listen)), st.listen + 1);
        st.listen = n;
        drop(st);
        if let Some(old) = old {
            write(s, &wire::notification("notifications/cancelled", Some(&json!({"requestId": old}))))?;
        }
        let p = json!({
            "_meta": {PROTOCOL_VERSION: Rev::V2026_07_28.as_str(), CLIENT_CAPS: {}, CLIENT_INFO: {"name": "pounce-shim", "version": core.info.version}},
            "notifications": {"toolsListChanged": true, "promptsListChanged": true, "resourcesListChanged": true, "resourceSubscriptions": watched},
        });
        Ok(write(s, &wire::request(&Id::Str(listen_id(n)), "subscriptions/listen", Some(&p)))?)
    }
    fn send(&self, c: &Arc<Call>, s: &Arc<UnixStream>, raw: &[u8]) -> Result<()> {
        self.st.lock().open.insert(c.id.clone(), c.clone());
        if c.is_cancelled() {
            self.st.lock().open.remove(&c.id);
            return Ok(());
        }
        let r = write(s, raw);
        if r.is_err() {
            let mut st = self.st.lock();
            st.open.remove(&c.id);
            if st.conn.as_ref().is_some_and(|x| Arc::ptr_eq(x, s)) {
                st.conn = None;
            }
            drop(st);
            let _ = s.shutdown(Shutdown::Both);
        }
        Ok(r?)
    }
    /// Relays what the engine says until it goes away.
    fn read(&self, s: &Arc<UnixStream>) {
        let max = self.core.upgrade().map_or(64 << 20, |c| c.cfg.max_message);
        let mut lines = LineReader::new(&**s, max);
        while let Ok(Line::Msg(m)) = lines.next() {
            self.line(m);
        }
        let mut st = self.st.lock();
        let current = st.conn.as_ref().is_some_and(|x| Arc::ptr_eq(x, s));
        if !current {
            return;
        }
        st.conn = None;
        let lost: Vec<_> = st.open.drain().map(|x| x.1).collect();
        drop(st);
        logw!("mcp", "the engine closed the connection, {} calls lost", lost.len());
        for c in lost {
            self.fail(&c, "Pounce closed the connection during this call, so it may or may not have taken effect. Read the current state before you repeat it.");
        }
    }
    fn line(&self, raw: &[u8]) {
        /// The result is skipped, not parsed into memory.
        #[derive(Deserialize)]
        struct Head {
            id: Option<Value>,
            method: Option<String>,
            params: Option<Value>,
            #[serde(rename = "pounceEngine")]
            engine: Option<u64>,
            registry: Option<String>,
        }
        let Ok(h) = serde_json::from_slice::<Head>(raw) else { return logw!("mcp", "the engine sent something unreadable") };
        let Some(core) = self.core.upgrade() else { return };
        if h.engine.is_some() {
            let differs = h.registry.is_some_and(|r| r != core.reg.fingerprint());
            if differs && !std::mem::replace(&mut self.st.lock().differs, differs) {
                [Change::Tools, Change::Prompts, Change::Resources].into_iter().for_each(|c| core.reg.announce(c));
            }
            return;
        }
        let p = h.params.unwrap_or_default();
        let peer = self.st.lock().peer.upgrade();
        match (h.method.as_deref(), h.id.as_ref().and_then(Id::parse)) {
            (Some(m), None) if p["_meta"][SUBSCRIPTION].as_str().is_some_and(is_listen_id) => match m {
                "notifications/tools/list_changed" => core.reg.announce(Change::Tools),
                "notifications/prompts/list_changed" => core.reg.announce(Change::Prompts),
                "notifications/resources/list_changed" => core.reg.announce(Change::Resources),
                "notifications/resources/updated" => core.reg.resource_updated(p["uri"].as_str().unwrap_or("")),
                _ => {}
            },
            (Some("notifications/progress"), None) => {
                let call = self.st.lock().open.values().find(|c| c.meta.get("progressToken") == Some(&p["progressToken"])).cloned();
                if let Some(c) = call {
                    c.notify(raw.to_vec(), true);
                }
            }
            (Some("notifications/cancelled"), None) if p["requestId"].as_str().is_some_and(is_listen_id) => {}
            // Log messages, questions to the user and their withdrawal.
            (Some(_), _) => {
                if let Some(peer) = peer {
                    peer.push(raw.to_vec());
                }
            }
            (None, Some(id)) => {
                let call = self.st.lock().open.remove(&id);
                if let Some(c) = call {
                    c.finish(raw.to_vec(), 200);
                }
            }
            _ => {}
        }
    }
    fn fail(&self, c: &Call, why: &str) {
        c.reply(if c.method == "tools/call" {
            let r = self.core.upgrade().map(|core| tool_result(ToolOutput::error(why), &Tool::new("", ""), &c.client, &core.cfg));
            Ok(r.unwrap_or_default())
        } else {
            Err(RpcError::internal(why))
        });
    }
}
fn listen_id(n: u64) -> String {
    format!("pounce-shim-listen:{n}")
}
fn is_listen_id(s: &str) -> bool {
    s.starts_with("pounce-shim-listen:")
}

impl Forward for Upstream {
    fn wants(&self, method: &str) -> bool {
        match method {
            "tools/call"
            | "resources/list"
            | "resources/read"
            | "prompts/get"
            | "completion/complete"
            | "tasks/get"
            | "tasks/update"
            | "tasks/cancel" => true,
            "tools/list" | "prompts/list" | "resources/templates/list" => {
                let st = self.st.lock();
                st.differs && st.conn.is_some()
            }
            _ => false,
        }
    }
    fn forward(&self, call: &Arc<Call>, raw: &[u8]) {
        self.st.lock().peer = Arc::downgrade(&call.peer);
        let _ = self.tx.send(Cmd::Call(call.clone(), raw.to_vec()));
    }
    fn cancelled(&self, call: &Arc<Call>) {
        if self.st.lock().open.remove(&call.id).is_some() {
            let _ = self.tx.send(Cmd::Raw(wire::notification("notifications/cancelled", Some(&json!({"requestId": call.id})))));
        }
    }
    fn reply(&self, raw: &[u8]) {
        _ = self.tx.send(Cmd::Raw(raw.to_vec()))
    }
    fn session_changed(&self, peer: &Arc<Peer>) {
        self.st.lock().peer = Arc::downgrade(peer);
        let _ = self.tx.send(Cmd::Session);
    }
    fn backlog(&self) -> usize {
        self.tx.len()
    }
}
