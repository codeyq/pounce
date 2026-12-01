//! A server: registry, jobs, everything that is connected, and change notifications.

use crate::call::{Call, Sink};
use crate::exec::{Lane, Pool, spawn};
use crate::jobs::Jobs;
use crate::peer::Peer;
use crate::proto::*;
use crate::registry::{Change, Listener, Registry, Tool};
use crate::s;
use crate::util::random;
use crate::wire::{self, Id};
use crossbeam_channel::{Receiver, RecvTimeoutError, unbounded};
use parking_lot::Mutex;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

/// An MCP server: a registry, a job table and everything that is connected. Cheap handle.
#[derive(Clone)]
pub struct Server(pub(crate) Arc<Core>);
pub(crate) struct Core {
    pub info: ServerInfo,
    pub cfg: Config,
    pub reg: Registry,
    pub jobs: Jobs,
    /// Seals `requestState`; new in every process.
    pub key: [u8; 32],
    pub pool: Arc<Pool>,
    pub lane: Lane,
    pub ask_ids: AtomicU64,
    /// Set in the shim: requests that the engine behind it answers.
    pub forward: OnceLock<Arc<dyn Forward>>,
    pub peers: Mutex<Vec<Weak<Peer>>>,
    pub subs: Mutex<Vec<Sub>>,
    listener: Arc<Listener>,
}
/// Where the shim sends requests it does not answer itself.
pub(crate) trait Forward: Send + Sync {
    fn wants(&self, method: &str) -> bool;
    fn forward(&self, call: &Arc<Call>, raw: &[u8]);
    /// The client gave up on a forwarded call.
    fn cancelled(&self, call: &Arc<Call>);
    /// An answer to a request that the engine sent to the client.
    fn reply(&self, raw: &[u8]);
    /// The client (re)initialized, or wants other change notifications.
    fn session_changed(&self, peer: &Arc<Peer>);
    fn backlog(&self) -> usize;
}

impl Server {
    pub fn new(info: ServerInfo, registry: &Registry, cfg: Config) -> Server {
        let (tx, rx) = unbounded();
        let pool = Pool::new(cfg.threads);
        let core = Arc::new_cyclic(|weak: &Weak<Core>| Core {
            info,
            reg: registry.clone(),
            jobs: Jobs::default(),
            key: random(),
            lane: Lane::new(pool.clone()),
            pool,
            ask_ids: AtomicU64::new(0),
            forward: OnceLock::new(),
            peers: Mutex::default(),
            subs: Mutex::default(),
            cfg,
            // A change that nobody is waiting for is forgotten at once: later clients list the new state anyway.
            listener: {
                let weak = weak.clone();
                Arc::new(move |c| {
                    if weak.upgrade().is_some_and(|core| core.wanted(&c)) {
                        let _ = tx.send(c);
                    }
                })
            },
        });
        registry.listen(&core.listener);
        let weak = Arc::downgrade(&core);
        spawn("mcp-notify", move || notifier(rx, weak));
        Server(core)
    }
    pub fn registry(&self) -> &Registry {
        &self.0.reg
    }
    pub fn jobs(&self) -> &Jobs {
        &self.0.jobs
    }
    pub fn info(&self) -> &ServerInfo {
        &self.0.info
    }
    pub fn config(&self) -> &Config {
        &self.0.cfg
    }
    /// Who is connected: the sender of the last request on every connection and legacy HTTP session.
    pub fn clients(&self) -> Vec<Arc<Client>> {
        self.0.peers().iter().filter_map(|p| p.st.lock().client.clone()).collect()
    }
    /// Resources that somebody is subscribed to; only these need `Registry::resource_updated`.
    pub fn watched_resources(&self) -> HashSet<String> {
        self.0.watched()
    }
    /// `job_wait`, `job_list` and `job_cancel`, the fallback for clients without tasks.
    pub fn register_job_tools(&self) {
        let id = || s::id("Id returned by the tool that started the job");
        let state = s::obj()
            .must("job_id", s::string("Id"))
            .must("state", s::choice("State", &["queued", "running", "completed", "failed", "cancelled"]))
            .must("progress", s::num("0 to 1"))
            .prop("message", s::string("What it is doing, or why it failed"))
            .prop("eta_s", s::num("Estimated seconds left"));
        let wait = "Wait for a background job (export, proxy, analysis) and return its state, progress and, once finished, its result. Answers as soon as the job ends, at the latest \
                    after wait_ms; call it again while the state is queued or running. Pass wait_ms 0 for the current state. A failed job reports the reason in message.";
        let list = "List background jobs, newest first, with id, state, title and progress. Use it to find a job whose id is not known, also one started by another client or in the app.";
        let cancel = "Stop a background job. Partial output is removed. Returns the state of the job, which is cancelled once it has stopped; a job that has already ended is left alone.";
        self.0.reg.tools([
            Tool::new(self.0.cfg.job_wait_tool.clone(), wait)
                .title("Wait for job")
                .input(s::obj().must("job_id", id()).prop("wait_ms", s::int("How long to wait").range(0, 25_000).default(20_000)))
                .output(state.clone())
                .read_only()
                .timeout_hint(Duration::from_secs(30))
                .alias("job_status")
                .handler(|c, a| c.job_wait(a["job_id"].as_str().unwrap_or(""), a["wait_ms"].as_u64().unwrap_or(0))),
            Tool::new("job_list", list)
                .title("List jobs")
                .input(s::obj().prop("limit", s::int("How many to show").range(1, 500).default(20)))
                .read_only()
                .handler(|c, a| Ok(c.job_list(a["limit"].as_u64().unwrap_or(20) as usize))),
            Tool::new("job_cancel", cancel)
                .title("Cancel job")
                .input(s::obj().must("job_id", id()))
                .output(state)
                .idempotent()
                .parallel()
                .handler(|c, a| c.job_cancel(a["job_id"].as_str().unwrap_or(""))),
        ]);
    }
    /// Ends all subscriptions gracefully and closes all connections. Jobs go on.
    pub fn shutdown(&self) {
        for p in self.0.peers() {
            p.end_subs("server shutdown");
            p.out.flush(Duration::from_millis(50));
            p.close();
        }
    }
}

// ------------------------------------------------------------------ change notifications
/// One `subscriptions/listen` stream.
pub(crate) struct Sub {
    pub peer: u64,
    pub id: Id,
    pub tools: bool,
    pub prompts: bool,
    pub resources: bool,
    pub uris: HashSet<String>,
    pub sink: Arc<dyn Sink>,
}
impl Sub {
    fn wants(&self, c: &Change) -> bool {
        match c {
            Change::Tools => self.tools,
            Change::Prompts => self.prompts,
            Change::Resources => self.resources,
            Change::Updated(u) => self.uris.contains(u),
        }
    }
}
/// Sends the first change at once and later ones at most once per interval.
fn notifier(rx: Receiver<Change>, core: Weak<Core>) {
    let mut gates: HashMap<Change, (Instant, bool)> = HashMap::new();
    loop {
        let now = Instant::now();
        let interval =
            |core: &Core, c: &Change| if matches!(c, Change::Updated(_)) { core.cfg.update_interval } else { core.cfg.list_interval };
        let mut wake: Option<Instant> = None;
        let mut due = vec![];
        gates.retain(|c, (open, pending)| {
            if *open > now {
                if *pending {
                    wake = Some(wake.map_or(*open, |w| w.min(*open)));
                }
                return true;
            }
            if *pending {
                due.push(c.clone());
            }
            *pending
        });
        for c in due {
            let Some(core) = core.upgrade() else { return };
            core.publish(&c);
            let open = now + interval(&core, &c);
            gates.insert(c, (open, false));
            wake = Some(wake.map_or(open, |w| w.min(open)));
        }
        match wake.map_or_else(|| rx.recv().map_err(|_| RecvTimeoutError::Disconnected), |w| rx.recv_deadline(w)) {
            Ok(c) => match gates.get_mut(&c) {
                Some(g) if g.0 > Instant::now() => g.1 = true,
                _ => {
                    let Some(core) = core.upgrade() else { return };
                    core.publish(&c);
                    let open = Instant::now() + interval(&core, &c);
                    gates.insert(c, (open, false));
                }
            },
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}
impl Core {
    pub fn peers(&self) -> Vec<Arc<Peer>> {
        self.peers.lock().iter().filter_map(Weak::upgrade).collect()
    }
    /// Somebody would be told.
    fn wanted(&self, c: &Change) -> bool {
        // Separate statements: a guard in the first operand of `||` would live through the second.
        let subscribed = self.subs.lock().iter().any(|s| s.wants(c));
        subscribed || self.peers().iter().any(|p| p.wants(c))
    }
    pub fn publish(&self, c: &Change) {
        let (method, params) = match c {
            Change::Tools => ("notifications/tools/list_changed", json!({})),
            Change::Prompts => ("notifications/prompts/list_changed", json!({})),
            Change::Resources => ("notifications/resources/list_changed", json!({})),
            Change::Updated(u) => ("notifications/resources/updated", json!({"uri": u})),
        };
        for s in self.subs.lock().iter().filter(|s| s.wants(c)) {
            let mut p = params.clone();
            p["_meta"] = json!({SUBSCRIPTION: s.id});
            s.sink.notify(wire::notification(method, Some(&p)), true);
        }
        for p in self.peers() {
            if p.wants(c) {
                p.push(wire::notification(method, Some(&params).filter(|p| !p.as_object().is_some_and(Map::is_empty))));
            }
        }
    }
    pub fn watched(&self) -> HashSet<String> {
        let mut all: HashSet<String> = self.subs.lock().iter().flat_map(|s| s.uris.iter().cloned()).collect();
        self.peers().iter().for_each(|p| all.extend(p.st.lock().legacy.iter().flat_map(|l| l.subs.iter().cloned())));
        all
    }
    pub fn capabilities(&self, rev: Rev, push: bool) -> Value {
        let mut c = json!({"tools": {"listChanged": push}, "resources": {"subscribe": push, "listChanged": push}, "prompts": {"listChanged": push}});
        if rev >= Rev::V2025_03_26 {
            c["completions"] = json!({});
        }
        if self.cfg.logging {
            c["logging"] = json!({});
        }
        let mut ext = self.cfg.extensions.clone();
        if rev.modern() {
            ext.insert(TASKS.into(), json!({}));
        }
        if !ext.is_empty() {
            c["extensions"] = ext.into();
        }
        c
    }
}
