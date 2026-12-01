//! One request from arrival to response: where its messages go, and what may still be sent (mcp-spec.md 3.8, 4.1, 11.1, 11.2).

use crate::peer::Peer;
use crate::proto::*;
use crate::server::Core;
use crate::wire::{self, Id, Outbox, RpcError};
use parking_lot::Mutex;
use pn_base::life::Life;
use serde_json::{Map, Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub(crate) type Obj = Map<String, Value>;

/// Where the messages that belong to one request go.
pub(crate) trait Sink: Send + Sync {
    /// Something that precedes the response. Droppable messages give way when the client is behind.
    fn notify(&self, msg: Vec<u8>, droppable: bool);
    /// The response with its HTTP status.
    fn respond(&self, msg: Vec<u8>, status: u16);
    /// There will be no response.
    fn cancelled(&self) {}
    /// The client can receive and answer a request here.
    fn can_ask(&self) -> bool;
    /// The client receives what precedes a response.
    fn streams(&self) -> bool {
        true
    }
}
pub(crate) struct LineSink(pub Arc<Outbox>);
impl Sink for LineSink {
    fn notify(&self, msg: Vec<u8>, droppable: bool) {
        _ = self.0.offer(msg, if droppable { 1 << 20 } else { usize::MAX })
    }
    fn respond(&self, msg: Vec<u8>, status: u16) {
        _ = self.0.push(msg, Some(status))
    }
    fn can_ask(&self) -> bool {
        true
    }
}
/// Collects the responses of a 2025-03-26 batch.
pub(crate) struct BatchSink {
    out: Arc<dyn Sink>,
    st: Mutex<BatchSt>,
}
#[derive(Default)]
struct BatchSt {
    expect: Option<usize>,
    cancelled: usize,
    got: Vec<Vec<u8>>,
}
impl BatchSink {
    pub fn new(out: &Arc<dyn Sink>) -> Arc<BatchSink> {
        Arc::new(BatchSink { out: out.clone(), st: Mutex::default() })
    }
    /// How many responses belong to the batch.
    pub fn expect(&self, n: usize) {
        self.update(|st| st.expect = Some(n))
    }
    fn update(&self, f: impl FnOnce(&mut BatchSt)) {
        let mut st = self.st.lock();
        f(&mut st);
        if st.expect == Some(st.got.len() + st.cancelled) {
            st.expect = None;
            match &st.got.join(&b","[..])[..] {
                [] => self.out.cancelled(),
                body => self.out.respond([b"[", body, b"]"].concat(), 200),
            }
        }
    }
}
impl Sink for BatchSink {
    fn notify(&self, msg: Vec<u8>, droppable: bool) {
        self.out.notify(msg, droppable)
    }
    fn respond(&self, msg: Vec<u8>, _: u16) {
        self.update(|st| st.got.push(msg))
    }
    fn cancelled(&self) {
        self.update(|st| st.cancelled += 1)
    }
    fn can_ask(&self) -> bool {
        self.out.can_ask()
    }
}

/// One request from arrival to response. The gate makes sure that there is at most one response, none after a cancellation, and nothing after the response.
pub(crate) struct Call {
    pub id: Id,
    pub method: String,
    pub client: Arc<Client>,
    pub meta: Obj,
    pub peer: Arc<Peer>,
    pub sink: Arc<dyn Sink>,
    /// Least severe level the client wants to see.
    pub log_level: Option<usize>,
    /// Holds the serial lane.
    pub lane: AtomicBool,
    cancelled: AtomicBool,
    /// What the handler does ends with it; a job that it begins goes on once the answer has named it.
    pub life: Arc<Life>,
    gate: Mutex<Gate>,
}
struct Gate {
    open: bool,
    progress: f64,
    at: Option<Instant>,
}
impl Call {
    pub fn new(
        id: Id,
        method: String,
        client: Arc<Client>,
        meta: Obj,
        peer: &Arc<Peer>,
        sink: &Arc<dyn Sink>,
        log_level: Option<usize>,
    ) -> Arc<Call> {
        let gate = Mutex::new(Gate { open: true, progress: f64::NEG_INFINITY, at: None });
        let (lane, cancelled) = (AtomicBool::new(false), AtomicBool::new(false));
        Arc::new(Call { id, method, client, meta, peer: peer.clone(), sink: sink.clone(), log_level, lane, cancelled, life: Life::new(), gate })
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst) || self.life.is_over()
    }
    pub fn notify(&self, msg: Vec<u8>, droppable: bool) {
        if self.gate.lock().open {
            self.sink.notify(msg, droppable);
        }
    }
    pub fn progress(&self, done: f64, total: f64, message: &str, interval: Duration) {
        let Some(token) = self.meta.get("progressToken").filter(|t| t.is_string() || t.is_number()) else { return };
        let mut g = self.gate.lock();
        let (now, last) = (Instant::now(), total > 0.0 && done >= total);
        if !g.open || !done.is_finite() || done <= g.progress || (!last && g.at.is_some_and(|t| now - t < interval)) {
            return;
        }
        (g.progress, g.at) = (done, Some(now));
        let number = |f: f64| if f.fract() == 0.0 && f.abs() < 9e15 { json!(f as i64) } else { json!(f) };
        let mut p = json!({"progressToken": token, "progress": number(done)});
        if total > 0.0 {
            p["total"] = number(total);
        }
        if !message.is_empty() {
            p["message"] = message.into();
        }
        self.sink.notify(wire::notification("notifications/progress", Some(&p)), true);
    }
    pub fn reply(&self, r: Result<Obj, RpcError>) {
        let (rev, cfg) = (self.client.rev, &self.peer.core.cfg);
        let r = r.and_then(|body| {
            let bytes = wire::response(&self.id, &envelope(&self.peer.core, &self.method, body, rev));
            if bytes.len() <= cfg.max_reply {
                Ok(bytes)
            } else {
                Err(RpcError::internal(format!(
                    "The result of {} bytes exceeds the limit of {} bytes per message",
                    bytes.len(),
                    cfg.max_reply
                )))
            }
        });
        match r {
            Ok(bytes) => self.finish(bytes, 200),
            Err(e) => self.finish(wire::error(Some(&self.id), &e), e.status(rev.modern())),
        }
    }
    pub fn finish(&self, msg: Vec<u8>, status: u16) {
        let mut g = self.gate.lock();
        if std::mem::replace(&mut g.open, false) {
            // Forgotten first: the client may reuse the id as soon as it sees the response.
            self.peer.forget(&self.id);
            self.life.answered();
            self.sink.respond(msg, status);
        }
    }
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        let mut g = self.gate.lock();
        let open = std::mem::replace(&mut g.open, false);
        if open {
            self.peer.forget(&self.id);
            self.sink.cancelled();
        }
        drop(g);
        // no answer will name what it has begun
        if open {
            self.life.end();
        }
        // Whatever the handler is waiting for, it need not any more.
        self.peer.unexpect_for(&self.id);
        self.peer.core.jobs.poke();
    }
}
/// Adds what the era requires on every result.
fn envelope(core: &Core, method: &str, mut body: Obj, rev: Rev) -> Value {
    if !rev.modern() {
        return body.into();
    }
    let kind = body.shift_remove("resultType").unwrap_or_else(|| json!("complete"));
    let complete = kind == "complete";
    let mut m = Map::from_iter([("resultType".to_string(), kind)]);
    let mut meta = body.shift_remove("_meta").and_then(|v| if let Value::Object(m) = v { Some(m) } else { None }).unwrap_or_default();
    m.extend(body);
    let live = match method {
        "server/discover" | "tools/list" | "prompts/list" | "resources/templates/list" => Some(false),
        "resources/list" | "resources/read" => Some(true),
        _ => None,
    };
    if let Some(live) = live.filter(|_| complete) {
        m.entry("ttlMs").or_insert(json!(if live { 0 } else { core.cfg.ttl_ms }));
        m.entry("cacheScope").or_insert(json!(if live { "private" } else { "public" }));
    }
    meta.entry(SERVER_INFO).or_insert_with(|| core.info.short());
    m.insert("_meta".into(), meta.into());
    m.into()
}
