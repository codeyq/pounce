//! One connection: classification, era, the method tables of both eras, calls in flight (mcp-spec.md 3, 4, 6 to 12).

use crate::call::{BatchSink, Call, LineSink, Obj, Sink};
use crate::content::tool_result;
use crate::exec::Work;
use crate::handlers::perform;
use crate::http::Head;
use crate::proto::*;
use crate::registry::{Change, Tables, Tool};
use crate::server::{Core, Sub};
use crate::util::{b64url, nearest};
use crate::wire::{self, Id, Outbox, RpcError};
use crossbeam_channel::Sender;
use parking_lot::{Condvar, Mutex};
use pn_base::{loge, logw};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// One connection (stdio, socket), one legacy HTTP session, or one modern HTTP request.
pub(crate) struct Peer {
    pub core: Arc<Core>,
    pub transport: Transport,
    /// Everything for a line connection; unsolicited messages for an HTTP session.
    pub out: Arc<Outbox>,
    /// Somebody reads `out`.
    pub streaming: AtomicBool,
    pub st: Mutex<PeerSt>,
    sink: Arc<dyn Sink>,
    pub serial: u64,
    run: Mutex<RunSt>,
    run_cv: Condvar,
    closed: AtomicBool,
    /// Errors without id that may still be sent, and since when.
    errors: Mutex<(f64, Instant)>,
    /// Who it is for certain: the name under which its token was given.
    who: std::sync::OnceLock<String>,
    /// Nothing that it says counts before it has said this key; then it has that name.
    key: std::sync::OnceLock<(String, String)>,
}
#[derive(Default)]
pub(crate) struct PeerSt {
    pub legacy: Option<Legacy>,
    pub cwd: Option<String>,
    /// Who sent the last request.
    pub client: Option<Arc<Client>>,
    inflight: HashMap<Id, Arc<Call>>,
    /// Our own requests to the client, with the call that waits for the answer.
    asks: HashMap<String, (Id, Sender<Value>)>,
}
/// Session state of the legacy era.
pub(crate) struct Legacy {
    pub client: Arc<Client>,
    pub info: Value,
    pub initialized: bool,
    pub subs: HashSet<String>,
    level: usize,
}
#[derive(Default)]
struct RunSt {
    active: usize,
    q: VecDeque<(bool, usize, Work)>,
    bytes: usize,
}
/// What became of one inbound message.
pub(crate) enum Accepted {
    Request,
    Notification,
    Reply,
    Bad(Option<Id>, RpcError),
}

impl Peer {
    pub fn new(core: &Arc<Core>, transport: Transport, out: Arc<Outbox>) -> Arc<Peer> {
        static SERIAL: AtomicU64 = AtomicU64::new(1);
        let line = transport != Transport::Http;
        let p = Arc::new(Peer {
            core: core.clone(),
            transport,
            sink: Arc::new(LineSink(out.clone())),
            out,
            streaming: AtomicBool::new(line),
            st: Mutex::default(),
            serial: SERIAL.fetch_add(1, Ordering::Relaxed),
            run: Mutex::default(),
            run_cv: Condvar::new(),
            closed: AtomicBool::new(false),
            errors: Mutex::new((10.0, Instant::now())),
            who: std::sync::OnceLock::new(),
            key: std::sync::OnceLock::new(),
        });
        if line {
            p.attach();
        }
        p
    }
    /// It is this one, whatever it calls itself.
    pub fn is(&self, who: &str) {
        let _ = self.who.set(who.into());
    }
    pub fn who(&self) -> Option<&str> {
        self.who.get().map(String::as_str)
    }
    fn named(&self, mut c: Client) -> Client {
        if let Some(w) = self.who.get() {
            (c.name, c.given) = (w.clone(), true)
        }
        c
    }
    /// It has to say this key before anything else, and is called so then.
    pub fn only_with(&self, key: &str, name: &str) {
        let _ = self.key.set((key.into(), name.into()));
    }
    /// The first line of a connection that needs a key.
    fn shows(&self, v: &Value) -> bool {
        let Some((key, name)) = self.key.get().filter(|_| self.who.get().is_none()) else { return true };
        let said = v["key"].as_str().unwrap_or("");
        // (every letter is looked at, however many are right)
        let same = said.len() == key.len() && said.bytes().zip(key.bytes()).fold(0, |x, (a, b)| x | (a ^ b)) == 0;
        if same && v.get("pounceShim").is_some() && !key.is_empty() {
            self.is(name)
        }
        self.who.get().is_some()
    }
    /// From now on this peer receives change notifications.
    pub fn attach(self: &Arc<Self>) {
        let mut v = self.core.peers.lock();
        v.retain(|p| p.strong_count() > 0);
        v.push(Arc::downgrade(self));
    }
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }
    pub fn wants(&self, c: &Change) -> bool {
        self.st.lock().legacy.as_ref().is_some_and(|l| l.initialized && if let Change::Updated(u) = c { l.subs.contains(u) } else { true })
    }
    pub fn initialized(&self) -> bool {
        self.st.lock().legacy.as_ref().is_some_and(|l| l.initialized)
    }
    pub fn rev(&self) -> Option<Rev> {
        self.st.lock().legacy.as_ref().map(|l| l.client.rev)
    }
    /// Queues an unsolicited message.
    pub fn push(&self, msg: Vec<u8>) {
        if self.streaming.load(Ordering::SeqCst) {
            self.out.offer(msg, 4 << 20);
        }
    }
    pub fn forget(&self, id: &Id) {
        self.st.lock().inflight.remove(id);
    }
    pub fn expect(&self, id: &str, call: &Id, tx: Sender<Value>) {
        self.st.lock().asks.insert(id.into(), (call.clone(), tx));
    }
    pub fn unexpect(&self, id: &str) {
        self.st.lock().asks.remove(id);
    }
    pub fn unexpect_for(&self, call: &Id) {
        self.st.lock().asks.retain(|_, a| a.0 != *call)
    }
    /// Error for a bad message. Those without id are limited to bursts of ten and one per second, so that two confused peers cannot play ping-pong.
    pub fn reject(&self, id: Option<Id>, e: RpcError) {
        if id.is_none() {
            let mut b = self.errors.lock();
            let now = Instant::now();
            *b = ((b.0 + (now - b.1).as_secs_f64()).min(10.0), now);
            if b.0 < 1.0 {
                return;
            }
            b.0 -= 1.0;
            logw!("mcp", "bad message: {e}");
        }
        self.out.offer(wire::error(id.as_ref(), &e), 1 << 20);
    }
    /// One line of a stdio or socket connection.
    pub fn line(self: &Arc<Self>, raw: &[u8]) {
        let sink = self.sink.clone();
        let parsed = wire::parse(raw);
        if !parsed.as_ref().map_or_else(|_| self.shows(&Value::Null), |v| self.shows(v)) {
            logw!("mcp", "a program without the key was turned away");
            return self.close();
        }
        let r = match parsed {
            Err(e) => Err(e),
            Ok(Value::Array(a)) => self.batch(a, &sink).map(|_| ()),
            Ok(v) if v.get("pounceShim").is_some() => {
                self.shim_hello(&v);
                Ok(())
            }
            Ok(v) => match self.message(v, raw, &sink, None) {
                Accepted::Bad(id, e) => {
                    self.reject(id, e);
                    Ok(())
                }
                _ => Ok(()),
            },
        };
        if let Err(e) = r {
            self.reject(None, e);
        }
    }
    /// A shim introduces itself and passes on what its client negotiated.
    fn shim_hello(self: &Arc<Self>, v: &Value) {
        let core = &self.core;
        let mut st = self.st.lock();
        st.cwd = v["cwd"].as_str().map(str::to_string);
        if let Some(rev) = v["legacy"]["protocolVersion"].as_str().and_then(Rev::parse).filter(|r| !r.modern()) {
            let l = &v["legacy"];
            let client = self.named(Client::new(&l["clientInfo"], l["capabilities"].clone(), rev, self.transport, st.cwd.clone()));
            st.legacy =
                Some(Legacy { client: client.into(), info: l["clientInfo"].clone(), initialized: true, subs: HashSet::new(), level: 1 });
        }
        drop(st);
        let hello = json!({"pounceEngine": 1, "build": core.cfg.build, "pid": std::process::id(), "registry": core.reg.fingerprint()});
        self.out.push(hello.to_string().into_bytes(), None);
    }
    /// Array of messages. Only the 2025-03-26 revision has them. Returns whether a response follows.
    pub fn batch(self: &Arc<Self>, items: Vec<Value>, out: &Arc<dyn Sink>) -> Result<bool, RpcError> {
        if self.rev() != Some(Rev::V2025_03_26) {
            return Err(RpcError::invalid("JSON-RPC batching is not supported by this protocol version"));
        }
        let out_of_place =
            |m: &Value| m["method"].as_str().is_some_and(|method| method == "initialize" || is_modern(method, m.get("params"), None));
        if items.is_empty() || items.iter().any(out_of_place) {
            return Err(RpcError::invalid("Invalid Request: empty batch, or a request that cannot be part of one"));
        }
        let b = BatchSink::new(out);
        let (sink, mut expect): (Arc<dyn Sink>, usize) = (b.clone(), 0);
        for m in items {
            let raw = m.to_string().into_bytes();
            match self.message(m, &raw, &sink, None) {
                Accepted::Request => expect += 1,
                Accepted::Bad(id, e) => {
                    expect += 1;
                    sink.respond(wire::error(id.as_ref(), &e), 400);
                }
                _ => {}
            }
        }
        if expect > 0 {
            b.expect(expect);
        }
        Ok(expect > 0)
    }
    /// One JSON-RPC message.
    pub fn message(self: &Arc<Self>, v: Value, raw: &[u8], sink: &Arc<dyn Sink>, head: Option<&Head>) -> Accepted {
        let Value::Object(mut m) = v else { return Accepted::Bad(None, RpcError::invalid("Invalid Request: a message must be an object")) };
        let id = m.get("id").map(Id::parse);
        if m.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return Accepted::Bad(id.flatten(), RpcError::invalid("Invalid Request: 'jsonrpc' must be \"2.0\""));
        }
        let method = match m.shift_remove("method") {
            Some(Value::String(s)) => s,
            Some(_) => return Accepted::Bad(id.flatten(), RpcError::invalid("Invalid Request: 'method' must be a string")),
            None if id.is_some() && (m.contains_key("result") || m.contains_key("error")) => {
                self.reply(id.flatten(), m, raw);
                return Accepted::Reply;
            }
            None => return Accepted::Bad(None, RpcError::invalid("Invalid Request: neither a request, a notification nor a response")),
        };
        let params = m.shift_remove("params");
        match id {
            None => {
                self.notification(&method, params, head);
                Accepted::Notification
            }
            Some(None) => Accepted::Bad(None, RpcError::invalid("Invalid Request: 'id' must be a string or an integer")),
            Some(Some(id)) => {
                self.request(id, method, params, raw, sink, head);
                Accepted::Request
            }
        }
    }
    /// A client's answer to one of our requests.
    fn reply(&self, id: Option<Id>, mut m: Obj, raw: &[u8]) {
        if let Some(f) = self.core.forward.get() {
            return f.reply(raw);
        }
        let Some(Id::Str(id)) = id else { return };
        if let (Some((_, tx)), Some(r)) = (self.st.lock().asks.remove(&id), m.shift_remove("result")) {
            let _ = tx.try_send(r);
        }
    }
    fn notification(self: &Arc<Self>, method: &str, params: Option<Value>, head: Option<&Head>) {
        match method {
            "notifications/initialized" => {
                if let Some(l) = &mut self.st.lock().legacy {
                    l.initialized = true;
                }
                if let Some(f) = self.core.forward.get() {
                    f.session_changed(self);
                }
            }
            // Modern HTTP cancels by closing the stream; there this peer has no calls.
            "notifications/cancelled" => {
                let Some(id) = params.as_ref().and_then(|p| Id::parse(&p["requestId"])) else { return };
                let call = self.st.lock().inflight.get(&id).cloned();
                if let Some(c) = call {
                    c.cancel();
                    if let Some(f) = self.core.forward.get() {
                        f.cancelled(&c);
                    }
                } else if head.is_none() {
                    let n = self.core.subs.lock().extract_if(.., |s| s.peer == self.serial && s.id == id).count();
                    if let Some(f) = self.core.forward.get().filter(|_| n > 0) {
                        f.session_changed(self);
                    }
                }
            }
            _ => {}
        }
    }
    fn request(self: &Arc<Self>, id: Id, method: String, params: Option<Value>, raw: &[u8], sink: &Arc<dyn Sink>, head: Option<&Head>) {
        let (client, params, meta) = match self.prepare(&method, params, head) {
            Ok(r) => r,
            Err((e, modern)) => return sink.respond(wire::error(Some(&id), &e), e.status(modern)),
        };
        let modern = client.rev.modern();
        let log_level = if modern {
            meta.get(LOG_LEVEL).and_then(Value::as_str).and_then(|l| LOG_LEVELS.iter().position(|x| *x == l))
        } else {
            self.st.lock().legacy.as_ref().map(|l| l.level)
        };
        let call = Call::new(id, method, client, meta, self, sink, log_level);
        let listening = self.core.subs.lock().iter().any(|s| s.peer == self.serial && s.id == call.id);
        {
            let mut st = self.st.lock();
            if listening || st.inflight.contains_key(&call.id) || self.is_closed() {
                drop(st);
                let e = RpcError::invalid("Invalid Request: a request with this id is in progress");
                return sink.respond(wire::error(Some(&call.id), &e), e.status(modern));
            }
            st.inflight.insert(call.id.clone(), call.clone());
            // The shim listens on its own behalf.
            if call.method != "subscriptions/listen" {
                st.client = Some(call.client.clone());
            }
        }
        if let Some(f) = self.core.forward.get().filter(|f| f.wants(&call.method)) {
            return f.forward(&call, raw);
        }
        let r = match call.method.as_str() {
            "tools/call" | "resources/list" | "resources/read" | "prompts/get" | "completion/complete" => {
                return self.dispatch(call, params, raw.len());
            }
            "subscriptions/listen" => match self.listen(&call, &params) {
                Ok(()) => return,
                Err(e) => Err(e),
            },
            m => self.answer(m, &call, &params),
        };
        call.reply(r);
    }

    // -------------------------------------------------------------- era
    /// Chooses the era from the message itself and checks what it demands. The error comes with the era it is to be reported in.
    fn prepare(&self, method: &str, params: Option<Value>, head: Option<&Head>) -> Result<(Arc<Client>, Obj, Obj), (RpcError, bool)> {
        let modern = is_modern(method, params.as_ref(), head);
        let params = match params {
            None => Map::new(),
            Some(Value::Object(m)) => m,
            Some(_) => {
                return Err((RpcError::params("Invalid params: params must be an object").http(if modern { 400 } else { 200 }), modern));
            }
        };
        let meta = params.get("_meta").and_then(Value::as_object).cloned().unwrap_or_default();
        let client = if modern { self.modern_client(method, &params, &meta, head) } else { self.legacy_client(method, head) };
        client.map(|c| (c, params, meta)).map_err(|e| (e, modern))
    }
    fn modern_client(&self, method: &str, params: &Obj, meta: &Obj, head: Option<&Head>) -> Result<Arc<Client>, RpcError> {
        let (Some(version), Some(caps)) =
            (meta.get(PROTOCOL_VERSION).and_then(Value::as_str), meta.get(CLIENT_CAPS).filter(|c| c.is_object()))
        else {
            return Err(RpcError::params(format!("Invalid params: _meta must carry {PROTOCOL_VERSION} and {CLIENT_CAPS}")).http(400));
        };
        if let Some(h) = head {
            h.expect("MCP-Protocol-Version", version, false)?;
        }
        let Some(rev) = Rev::parse(version).filter(|r| r.modern()) else {
            let data = json!({"supported": Rev::names(true), "requested": version});
            return Err(RpcError::new(wire::UNSUPPORTED_VERSION, "Unsupported protocol version").with(data));
        };
        if let Some(h) = head {
            h.expect("Mcp-Method", method, false)?;
            let key = match method {
                "tools/call" | "prompts/get" => "name",
                "resources/read" => "uri",
                "tasks/get" | "tasks/update" | "tasks/cancel" => "taskId",
                _ => "",
            };
            if let Some(v) = params.get(key).and_then(Value::as_str) {
                h.expect("Mcp-Name", v, true)?;
            }
            if let Some(t) =
                params.get("name").and_then(Value::as_str).filter(|_| method == "tools/call").and_then(|n| self.core.reg.get_tool(n))
            {
                h.expect_params(&t.input, params.get("arguments").unwrap_or(&Value::Null))?;
            }
        }
        const METHODS: [&str; 13] = [
            "server/discover",
            "tools/list",
            "tools/call",
            "resources/list",
            "resources/templates/list",
            "resources/read",
            "prompts/list",
            "prompts/get",
            "completion/complete",
            "subscriptions/listen",
            "tasks/get",
            "tasks/update",
            "tasks/cancel",
        ];
        if !METHODS.contains(&method) {
            return Err(RpcError::no_method(method));
        }
        if meta.get(LOG_LEVEL).is_some_and(|l| !l.as_str().is_some_and(|l| LOG_LEVELS.contains(&l))) {
            return Err(RpcError::params("Invalid params: unknown log level"));
        }
        let info = meta.get(CLIENT_INFO).unwrap_or(&Value::Null);
        Ok(self.named(Client::new(info, caps.clone(), rev, self.transport, self.st.lock().cwd.clone())).into())
    }
    fn legacy_client(&self, method: &str, head: Option<&Head>) -> Result<Arc<Client>, RpcError> {
        let header = head.and_then(|h| h.get("mcp-protocol-version")).map(str::trim).filter(|_| method != "initialize");
        let rev = match header.map(Rev::parse) {
            Some(Some(r)) => r,
            Some(None) => {
                let data = json!({"supported": Rev::names(false), "requested": header});
                return Err(RpcError::invalid("Bad Request: Unsupported protocol version").with(data));
            }
            None => Rev::V2025_03_26,
        };
        let client = match &self.st.lock().legacy {
            Some(l) => l.client.clone(),
            None if self.transport == Transport::Http || ["initialize", "ping"].contains(&method) => {
                self.named(Client::new(&Value::Null, json!({}), rev.min(Rev::LATEST_LEGACY), self.transport, None)).into()
            }
            None => return Err(RpcError::invalid("Server not initialized")),
        };
        const METHODS: [&str; 12] = [
            "initialize",
            "ping",
            "tools/list",
            "tools/call",
            "resources/list",
            "resources/templates/list",
            "resources/read",
            "resources/subscribe",
            "resources/unsubscribe",
            "prompts/list",
            "prompts/get",
            "completion/complete",
        ];
        if METHODS.contains(&method) || (method == "logging/setLevel" && self.core.cfg.logging) {
            Ok(client)
        } else {
            Err(RpcError::no_method(method))
        }
    }

    // -------------------------------------------------------------- methods that are answered at once
    fn answer(self: &Arc<Self>, method: &str, call: &Arc<Call>, p: &Obj) -> Result<Obj, RpcError> {
        let (core, rev) = (&self.core, call.client.rev);
        if method == "prompts/list" {
            core.reg.refreshed();
        }
        let t = core.reg.tables();
        let text = |k: &str| p.get(k).and_then(Value::as_str);
        let v = match method {
            "server/discover" => json!({
                "supportedVersions": Rev::names(true), "capabilities": core.capabilities(rev, true), "instructions": core.info.instructions,
                "_meta": {SERVER_INFO: core.info.full(rev)},
            }),
            "initialize" => self.initialize(p)?,
            "ping" => json!({}),
            "tools/list" => self.page("tools", t.tools.values().map(|x| x.to_json(rev)).collect(), p)?,
            "prompts/list" => self.page("prompts", t.prompts.values().map(|x| x.to_json(rev)).collect(), p)?,
            "resources/templates/list" => self.page("resourceTemplates", t.templates.values().map(|x| x.to_json(rev)).collect(), p)?,
            "resources/subscribe" | "resources/unsubscribe" => {
                let uri = text("uri").ok_or_else(|| RpcError::params("Invalid params: uri must be a string"))?;
                let on = method == "resources/subscribe";
                if on && t.resource(uri).is_none() {
                    return Err(not_found(uri, rev));
                }
                if let Some(l) = &mut self.st.lock().legacy {
                    if on {
                        l.subs.insert(uri.into())
                    } else {
                        l.subs.remove(uri)
                    };
                }
                if let Some(f) = core.forward.get() {
                    f.session_changed(self);
                }
                json!({})
            }
            "logging/setLevel" => {
                let level = text("level")
                    .and_then(|l| LOG_LEVELS.iter().position(|x| *x == l))
                    .ok_or_else(|| RpcError::params("Invalid params: unknown log level"))?;
                if let Some(l) = &mut self.st.lock().legacy {
                    l.level = level;
                }
                json!({})
            }
            "tasks/get" | "tasks/update" | "tasks/cancel" => {
                if !call.client.has_tasks() {
                    return Err(RpcError::missing_capability(json!({"extensions": {TASKS: {}}})));
                }
                let id = text("taskId").ok_or_else(|| RpcError::params("Invalid params: taskId must be a string"))?;
                let unknown = || RpcError::params("Unknown or expired taskId");
                if !core.jobs.may(&call.client.name, id) {
                    return Err(unknown());
                }
                match method {
                    "tasks/get" => {
                        let task = core.jobs.task(id, true, |tool, out| {
                            let tool = t.tool(tool).cloned().unwrap_or_else(|| Tool::new(tool, "").into());
                            tool_result(out, &tool, &call.client, &core.cfg).into()
                        });
                        task.ok_or_else(unknown)?.into()
                    }
                    "tasks/cancel" => core.jobs.cancel(id).then(|| json!({})).ok_or_else(unknown)?,
                    _ => {
                        let r = p
                            .get("inputResponses")
                            .and_then(Value::as_object)
                            .ok_or_else(|| RpcError::params("Invalid params: inputResponses must be an object"))?;
                        core.jobs.answer(id, r).then(|| json!({})).ok_or_else(unknown)?
                    }
                }
            }
            m => return Err(RpcError::no_method(m)),
        };
        if let Value::Object(m) = v { Ok(m) } else { Ok(Map::new()) }
    }
    fn initialize(self: &Arc<Self>, p: &Obj) -> Result<Value, RpcError> {
        let asked = p
            .get("protocolVersion")
            .and_then(Value::as_str)
            .ok_or_else(|| RpcError::params("Invalid params: protocolVersion must be a string"))?;
        let rev = Rev::parse(asked).filter(|r| !r.modern()).unwrap_or(Rev::LATEST_LEGACY);
        let (info, caps) = (p.get("clientInfo").cloned().unwrap_or_default(), p.get("capabilities").cloned().unwrap_or_else(|| json!({})));
        let mut st = self.st.lock();
        let client = self.named(Client::new(&info, caps, rev, self.transport, st.cwd.clone()));
        st.legacy = Some(Legacy { client: client.into(), info, initialized: false, subs: HashSet::new(), level: 1 });
        drop(st);
        // Without a channel of its own (sessionless HTTP) there are no change notifications.
        let push = self.transport != Transport::Http || self.core.peers().iter().any(|p| p.serial == self.serial);
        Ok(json!({
            "protocolVersion": rev.as_str(), "capabilities": self.core.capabilities(rev, push), "serverInfo": self.core.info.full(rev), "instructions": self.core.info.instructions,
        }))
    }
    /// Cuts a list into pages. Everything is on one page unless it gets very long, because not every client paginates.
    pub fn page(&self, key: &str, items: Vec<Value>, p: &Obj) -> Result<Value, RpcError> {
        let cfg = &self.core.cfg;
        let (mut starts, mut bytes) = (vec![0], 0);
        for (i, item) in items.iter().enumerate() {
            bytes += item.to_string().len();
            let first = starts[starts.len() - 1];
            if i > first && (i - first >= cfg.page_items || bytes > cfg.page_bytes) {
                starts.push(i);
                bytes = item.to_string().len();
            }
        }
        let cursor = |start: &usize| b64url(format!("{key}:{start}").as_bytes());
        let n = match p.get("cursor").filter(|c| !c.is_null()) {
            None => 0,
            // Only cursors that were issued.
            Some(c) => {
                (1..starts.len()).find(|n| c.as_str() == Some(&cursor(&starts[*n]))).ok_or_else(|| RpcError::params("Invalid cursor"))?
            }
        };
        let end = starts.get(n + 1);
        let page: Vec<Value> = items.into_iter().take(*end.unwrap_or(&usize::MAX)).skip(starts[n]).collect();
        let mut r = json!({key: page});
        if let Some(end) = end {
            r["nextCursor"] = cursor(end).into();
        }
        Ok(r)
    }
    fn listen(self: &Arc<Self>, call: &Arc<Call>, p: &Obj) -> Result<(), RpcError> {
        let bad = |m: &str| RpcError::params(format!("Invalid params: {m}"));
        let f = p.get("notifications").and_then(Value::as_object).ok_or_else(|| bad("notifications must be an object"))?;
        if f.contains_key("taskIds") && !call.client.has_tasks() {
            return Err(RpcError::missing_capability(json!({"extensions": {TASKS: {}}})));
        }
        let flag = |k: &str| match f.get(k) {
            None | Some(Value::Null) => Ok(false),
            Some(Value::Bool(b)) => Ok(*b),
            _ => Err(bad(&format!("{k} must be true or false"))),
        };
        let (tools, prompts, resources) = (flag("toolsListChanged")?, flag("promptsListChanged")?, flag("resourcesListChanged")?);
        let uris = match f.get("resourceSubscriptions") {
            None | Some(Value::Null) => None,
            Some(Value::Array(a)) if a.iter().all(Value::is_string) => {
                Some(a.iter().filter_map(Value::as_str).map(str::to_string).collect::<Vec<_>>())
            }
            _ => return Err(bad("resourceSubscriptions must be a list of strings")),
        };
        if !call.sink.streams() {
            return Err(RpcError::invalid("subscriptions/listen needs Accept: text/event-stream"));
        }
        let t = self.core.reg.tables();
        let uris = uris.map(|u| u.into_iter().filter(|u| t.resource(u).is_some()).collect::<Vec<_>>());
        let mut accepted = Map::new();
        for (k, on) in [("toolsListChanged", tools), ("promptsListChanged", prompts), ("resourcesListChanged", resources)] {
            if on {
                accepted.insert(k.into(), true.into());
            }
        }
        if let Some(u) = &uris {
            accepted.insert("resourceSubscriptions".into(), u.clone().into());
        }
        let ack = json!({"_meta": {SUBSCRIPTION: call.id}, "notifications": accepted});
        {
            let mut subs = self.core.subs.lock();
            if subs.iter().filter(|s| s.peer == self.serial).count() >= 16 || subs.len() >= 1024 {
                return Err(RpcError::internal("Subscription limit reached"));
            }
            // Under the lock, so that nothing can precede the acknowledgement.
            call.sink.notify(wire::notification("notifications/subscriptions/acknowledged", Some(&ack)), false);
            subs.push(Sub {
                peer: self.serial,
                id: call.id.clone(),
                tools,
                prompts,
                resources,
                uris: uris.into_iter().flatten().collect(),
                sink: call.sink.clone(),
            });
        }
        // The subscription, not the call, now owns the id.
        self.forget(&call.id);
        if let Some(f) = self.core.forward.get() {
            f.session_changed(self);
        }
        Ok(())
    }
    pub fn is_subscribed(&self) -> bool {
        self.core.subs.lock().iter().any(|s| s.peer == self.serial)
    }
    /// Ends this peer's subscriptions with both messages that the specification asks for.
    pub fn end_subs(&self, reason: &str) {
        let subs: Vec<Sub> = self.core.subs.lock().extract_if(.., |s| s.peer == self.serial).collect();
        for s in subs {
            if self.transport != Transport::Http {
                s.sink.notify(wire::notification("notifications/cancelled", Some(&json!({"requestId": s.id, "reason": reason}))), false);
            }
            let r = json!({"resultType": "complete", "_meta": {SUBSCRIPTION: s.id, SERVER_INFO: self.core.info.short()}});
            s.sink.respond(wire::response(&s.id, &r), 200);
        }
    }

    // -------------------------------------------------------------- methods that run on the pool
    fn dispatch(self: &Arc<Self>, call: Arc<Call>, params: Obj, weight: usize) {
        if matches!(call.method.as_str(), "prompts/get" | "completion/complete") {
            self.core.reg.refreshed();
        }
        let t = self.core.reg.tables();
        let serial = match self.check_call(&t, &call, &params) {
            Ok(tool) => tool.is_some_and(|t| !t.parallel),
            Err(e) => return call.reply(Err(e)),
        };
        let work: Work = Box::new(move || {
            call.lane.store(serial, Ordering::SeqCst);
            let turn = Turn(call);
            let call = &turn.0;
            if !call.is_cancelled() {
                let start = Instant::now();
                let own = call.life.clone();
                let r = catch_unwind(AssertUnwindSafe(|| pn_base::life::of(own, || perform(&call.peer.core, &t, call, params))));
                call.reply(r.unwrap_or_else(|_| {
                    loge!("mcp", "{} panicked", call.method);
                    Err(RpcError::internal("Internal error"))
                }));
                // Codex gives up after 60 s.
                if start.elapsed() > Duration::from_secs(30) {
                    logw!("mcp", "{} took {:.1} s", call.method, start.elapsed().as_secs_f32());
                }
            }
        });
        let mut run = self.run.lock();
        if run.active < self.core.cfg.max_inflight {
            run.active += 1;
            drop(run);
            self.launch(serial, work);
        } else {
            run.bytes += weight;
            run.q.push_back((serial, weight, work));
        }
    }
    /// Protocol faults are found before anything is queued. Returns the tool of a `tools/call`.
    fn check_call(&self, t: &Tables, call: &Call, p: &Obj) -> Result<Option<Arc<Tool>>, RpcError> {
        let name = || p.get("name").and_then(Value::as_str).ok_or_else(|| RpcError::params("Invalid params: name must be a string"));
        if p.get("arguments").is_some_and(|a| !a.is_null() && !a.is_object()) {
            return Err(RpcError::params("Invalid params: arguments must be an object"));
        }
        let unknown = |kind: &str, n: &str, names: Vec<&str>| {
            let hint = nearest(n, names).map(|x| format!(". Did you mean {x}?")).unwrap_or_default();
            RpcError::params(format!("Unknown {kind}: {n}{hint}"))
        };
        match call.method.as_str() {
            "tools/call" => {
                let n = name()?;
                match (t.tool(n), (self.core.cfg.elsewhere)(n)) {
                    (Some(t), _) => Ok(Some(t.clone())),
                    // not listed, but there: the answer says how it is called
                    (None, Some((true, _))) => Ok(None),
                    (None, Some((false, how))) => Err(RpcError::params(format!("Unknown tool: {n}. {how}"))),
                    (None, None) => Err(unknown("tool", n, t.tools.keys().map(String::as_str).collect())),
                }
            }
            "prompts/get" => {
                let n = name()?;
                t.prompts.get(n).map(|_| None).ok_or_else(|| unknown("prompt", n, t.prompts.keys().map(String::as_str).collect()))
            }
            "resources/read" => {
                p.get("uri").and_then(Value::as_str).map(|_| None).ok_or_else(|| RpcError::params("Invalid params: uri must be a string"))
            }
            _ => Ok(None),
        }
    }
    fn launch(&self, serial: bool, work: Work) {
        if serial { self.core.lane.enter(work) } else { self.core.pool.spawn(work) }
    }
    fn done(&self) {
        let mut run = self.run.lock();
        match run.q.pop_front().filter(|_| !self.is_closed()) {
            Some((serial, weight, work)) => {
                run.bytes -= weight;
                drop(run);
                self.launch(serial, work);
            }
            None => run.active -= 1,
        }
        self.run_cv.notify_all();
    }
    /// Backpressure: returns when the client may send more.
    pub fn throttle(&self) {
        let cfg = &self.core.cfg;
        let behind = |run: &RunSt| {
            run.q.len() >= cfg.max_queued
                || run.bytes > cfg.max_message
                || self.out.backlog() > 32 << 20
                || self.core.forward.get().is_some_and(|f| f.backlog() >= cfg.max_queued)
        };
        let mut run = self.run.lock();
        while behind(&run) && !self.is_closed() && !self.out.is_closed() {
            self.run_cv.wait_for(&mut run, Duration::from_millis(20));
        }
    }
    /// The client will send nothing more: lets calls finish for a moment, ends subscriptions, writes what is queued and closes. Nothing is finished
    /// for one who is `gone`.
    pub fn eof(&self, gone: &dyn Fn() -> bool) {
        let end = Instant::now() + self.core.cfg.eof_grace;
        while Instant::now() < end && !self.st.lock().inflight.is_empty() && !self.out.is_closed() && !gone() {
            std::thread::sleep(Duration::from_millis(2));
        }
        self.end_subs("connection closed");
        self.out.flush(Duration::from_millis(50));
        self.close();
    }
    /// The connection is gone: cancels its calls and forgets it. Jobs go on.
    pub fn close(&self) {
        if self.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        let calls: Vec<Arc<Call>> = {
            let mut st = self.st.lock();
            st.asks.clear();
            st.inflight.values().cloned().collect()
        };
        calls.iter().for_each(|c| c.cancel());
        if let Some(f) = self.core.forward.get() {
            calls.iter().for_each(|c| f.cancelled(c));
        }
        self.core.subs.lock().retain(|s| s.peer != self.serial);
        self.run.lock().q.clear();
        self.run_cv.notify_all();
        self.out.close();
    }
}
/// A running call. Whatever happens, its end lets the next ones run.
struct Turn(Arc<Call>);
impl Drop for Turn {
    fn drop(&mut self) {
        if self.0.lane.swap(false, Ordering::SeqCst) {
            self.0.peer.core.lane.leave();
        }
        self.0.peer.done();
    }
}
/// Spec 3.3: the body decides, then the method, then the HTTP header.
pub(crate) fn is_modern(method: &str, params: Option<&Value>, head: Option<&Head>) -> bool {
    let meta = params.map(|p| &p["_meta"]).and_then(Value::as_object);
    meta.is_some_and(|m| [PROTOCOL_VERSION, CLIENT_INFO, CLIENT_CAPS].iter().any(|k| m.contains_key(*k)))
        || method == "server/discover"
        || (method != "initialize"
            && head.and_then(|h| h.get("mcp-protocol-version")).and_then(|v| Rev::parse(v.trim())).is_some_and(Rev::modern))
}
pub(crate) fn not_found(uri: &str, rev: Rev) -> RpcError {
    RpcError::new(if rev.modern() { wire::INVALID_PARAMS } else { wire::RESOURCE_NOT_FOUND }, "Resource not found")
        .with(json!({"uri": uri}))
}
