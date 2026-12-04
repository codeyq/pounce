//! What agents do here: a short log of their operations for the agent panel, and the gate the interface puts in front of them (I-11, G-77).
use crate::*;
use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

/// One call of an agent.
#[derive(Clone, Debug)]
pub struct Op {
    pub id: u64,
    /// Client name without the "agent:" prefix.
    pub client: String,
    pub tool: &'static str,
    pub title: &'static str,
    pub title_zh: &'static str,
    /// The `op` argument, "" when the tool has none.
    pub op: String,
    /// Addresses named in the arguments ("clip:12", "media:3").
    pub objects: Vec<String>,
    /// Seconds since 1970.
    pub at: u64,
    /// None while it runs.
    pub took: Option<Duration>,
    pub error: Option<String>,
    pub read_only: bool,
    /// Serial of the history state before and after; equal when nothing changed.
    pub before: u64,
    pub after: u64,
    started: Instant,
}
impl Op {
    fn new(id: u64, actor: &str, t: &'static ToolDef, a: &Args, serial: u64) -> Op {
        Op {
            id,
            client: actor.strip_prefix("agent:").unwrap_or(actor).into(),
            tool: t.name,
            title: t.title,
            title_zh: t.title_zh,
            op: a.str("op").unwrap_or("").into(),
            objects: addresses(a.raw()),
            at: SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs()),
            took: None,
            error: None,
            read_only: t.read_only,
            before: serial,
            after: serial,
            started: Instant::now(),
        }
    }
    pub fn running(&self) -> bool {
        self.took.is_none()
    }
    pub fn changed(&self) -> bool {
        self.before != self.after
    }
}
/// Decides whether a call of an agent may run. Implemented by the interface.
pub trait Gate: Send + Sync {
    /// Blocks while a person decides; Err says why the call did not run and what to do.
    fn admit(&self, op: &Op, args: &Value, cancelled: &(dyn Fn() -> bool + Sync)) -> Result<()>;
    /// What an agent gets that does something which needs this right now: "allowed", "asked" or "refused".
    fn state(&self, _client: &str, _right: rights::Right) -> &'static str {
        "asked"
    }
    /// Something that needs rights was reached by operating the interface (a click, a word typed into the palette): does this agent have them?
    fn through(&self, _client: &str, needs: &[(rights::Right, String)]) -> Result<()> {
        bail!("an agent cannot {} by operating the interface", rights::words(needs))
    }
}
type Listener = Arc<dyn Fn() + Send + Sync>;
#[derive(Default)]
pub struct Activity {
    log: Mutex<VecDeque<Op>>,
    next: AtomicU64,
    rev: AtomicU64,
    gate: RwLock<Option<Arc<dyn Gate>>>,
    listener: RwLock<Option<Listener>>,
    /// Calls that were admitted and have not run yet.
    tickets: Mutex<HashSet<u64>>,
    /// What the person consented to and has not been done yet: (agent, change, when).
    consents: Mutex<Vec<(String, String, Instant)>>,
    /// Who operates the interface at this moment when it is not the person: "agent:name".
    driver: Mutex<String>,
}
thread_local! {
    /// The call of an agent that runs on this thread.
    static MAY: std::cell::RefCell<May> = const { std::cell::RefCell::new(May { needs: vec![], by: String::new(), told: vec![], said: vec![] }) };
}
type Need = (rights::Right, String);
/// What was foreseen when it was admitted and by whose word; what calls inside of it did of that, and what they said about it.
#[derive(Default)]
struct May {
    needs: Vec<Need>,
    by: String,
    told: Vec<Need>,
    said: Vec<String>,
}
/// A consent that was not used by then is none any more.
const CONSENT: Duration = Duration::from_secs(60);
fn ticket(ctx: &Ctx, t: &ToolDef, args: &Value) -> u64 {
    hash64(format!("{}/{}/{args}", ctx.actor, t.name).as_bytes(), 0)
}
const KEEP: usize = 2000;
impl Activity {
    /// Oldest first.
    pub fn log(&self) -> Vec<Op> {
        self.log.lock().iter().cloned().collect()
    }
    /// Increments with every change of the log.
    pub fn revision(&self) -> u64 {
        self.rev.load(Ordering::Acquire)
    }
    pub fn running(&self) -> usize {
        self.log.lock().iter().rev().take(64).filter(|o| o.running()).count()
    }
    /// Somebody can be asked.
    pub fn gated(&self) -> bool {
        self.gate.read().is_some()
    }
    /// The person agreed to this change by this agent (called by the gate after the answer, and by nobody else).
    pub fn grant(&self, client: &str, change: &str) {
        let mut c = self.consents.lock();
        c.retain(|x| x.2.elapsed() < CONSENT);
        c.push((client.into(), change.into(), Instant::now()));
    }
    /// Uses up a consent; false = the person was not asked about this change.
    pub(crate) fn granted(&self, client: &str, change: &str) -> bool {
        let mut c = self.consents.lock();
        c.retain(|x| x.2.elapsed() < CONSENT);
        match c.iter().position(|x| x.0 == client && x.1 == change) {
            Some(i) => {
                c.remove(i);
                true
            }
            None => false,
        }
    }
    /// The interface is operated by somebody else than the person ("" = it is not).
    pub fn set_driver(&self, who: &str) {
        let mut d = self.driver.lock();
        if *d != who {
            *d = who.into()
        }
    }
    /// Who operates the interface at this moment: "agent:name", "cli"; empty = the person.
    pub fn operated_by(&self) -> String {
        self.driver.lock().clone()
    }
    /// The agent that operates the interface at this moment.
    pub fn driver(&self) -> Option<String> {
        self.driver.lock().strip_prefix("agent:").map(str::to_string)
    }
    pub fn set_gate(&self, g: Option<Arc<dyn Gate>>) {
        *self.gate.write() = g
    }
    /// Called from the agents' threads after every change of the log.
    pub fn listen(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.listener.write() = Some(Arc::new(f))
    }
    fn changed(&self) {
        self.rev.fetch_add(1, Ordering::AcqRel);
        let f = self.listener.read().clone();
        if let Some(f) = f {
            f()
        }
    }
    fn begin(&self, actor: &str, t: &'static ToolDef, a: &Args, serial: u64) -> Op {
        let o = Op::new(self.next.fetch_add(1, Ordering::Relaxed), actor, t, a, serial);
        let mut l = self.log.lock();
        l.push_back(o.clone());
        if l.len() > KEEP {
            l.pop_front();
        }
        drop(l);
        self.changed();
        o
    }
    fn end(&self, id: u64, error: Option<String>, serial: u64) {
        if let Some(o) = self.log.lock().iter_mut().rev().find(|o| o.id == id) {
            o.took = Some(o.started.elapsed());
            o.error = error;
            o.after = serial;
        }
        self.changed();
    }
    /// Asks the gate ahead of the call, so that a server can wait for a person without holding up other calls. The same call then runs
    /// without being asked for again.
    pub(crate) fn admit(&self, app: &App, ctx: &Ctx, t: &'static ToolDef, a: &Args) -> Result<()> {
        let Some(g) = self.gate.read().clone() else { return Ok(()) };
        let serial = app.engine.doc.position().1;
        let o = Op::new(0, ctx.actor, t, a, serial);
        match g.admit(&o, a.raw(), ctx.cancelled) {
            Ok(()) => {
                self.tickets.lock().insert(ticket(ctx, t, a.raw()));
                Ok(())
            }
            Err(e) => {
                let o = self.begin(ctx.actor, t, a, serial);
                self.end(o.id, Some(format!("{e:#}")), serial);
                Err(e)
            }
        }
    }
    /// What the gate would say; None = there is no window that could ask.
    pub(crate) fn state(&self, client: &str, right: rights::Right) -> Option<&'static str> {
        Some(self.gate.read().clone()?.state(client, right))
    }
    /// What the interface does for an agent that operates it is what the agent does: a right that it does not have is not reached that way.
    pub(crate) fn through(&self, app: &App, tool: &str, args: &Value) -> Result<()> {
        let Some(client) = self.driver() else { return Ok(()) };
        let needs = rights::needed(app, tool, args);
        match self.gate.read().clone().filter(|_| !needs.is_empty()) {
            Some(g) => g.through(&client, &needs),
            None => Ok(()),
        }
    }
    /// A call inside of an agent's call (a step of a macro, what a command asks of another): what it does with a right was foreseen when the outer call
    /// was admitted, or the session has the right; whatever came to light only now is refused. A wrapper hides nothing.
    ///
    /// What it needs, and by whose word.
    pub(crate) fn within(&self, app: &App, tool: &str, args: &Value) -> Result<(Vec<Need>, String)> {
        let op = args["op"].as_str().unwrap_or("");
        if args["overwrite"] != true && !matches!(rights::touch(tool, op), Some(rights::Touch::Moves | rights::Touch::Takes)) && tool != "media_release" && (tool, op) != ("project", "seal") {
            return Ok(Default::default());
        }
        let needs = rights::needed(app, tool, args);
        let (new, by): (Vec<Need>, String) = MAY.with(|m| {
            let m = m.borrow();
            (needs.iter().filter(|n| !m.needs.contains(n)).cloned().collect(), m.by.clone())
        });
        if new.is_empty() {
            return Ok((needs, by));
        }
        ensure!(!self.gated(), "cannot {}: the person at this Mac was not asked about that; call {tool} by itself, then they are", rights::words(&new));
        let by = rights::unasked(app, &new)?;
        Ok((needs, by))
    }
    /// It did: said at once, whatever becomes of the rest.
    pub(crate) fn done(&self, app: &App, actor: &str, call: (&str, &Value), (needs, by): (Vec<Need>, String), out: &mut Value) {
        if needs.is_empty() || DRY.get() {
            return;
        }
        let said = rights::tell(app, actor, call, &needs, &by, out);
        MAY.with(|m| {
            let mut m = m.borrow_mut();
            m.told.extend(needs);
            m.said.extend(said);
        });
    }
    /// Runs `f` as an operation of an agent: logged, and only when the gate admits it.
    pub(crate) fn run(&self, app: &App, ctx: &Ctx, t: &'static ToolDef, a: &Args, f: impl FnOnce() -> Result<Out>) -> Result<Out> {
        let o = self.begin(ctx.actor, t, a, app.engine.doc.position().1);
        let (t0, rev) = (Instant::now(), app.engine.doc.revision());
        let needs = if t.read_only { vec![] } else { rights::needed(app, t.name, a.raw()) };
        // a rehearsal needs nobody's word and says what the call itself will need
        let dry = !t.read_only && (DRY.get() || a.raw().to_string().contains("\"dry_run\""));
        let later: Vec<_> = if dry { rights::would_need(app, t.name, a.raw()).into_iter().filter(|n| !needs.contains(n)).collect() } else { vec![] };
        let asked = self.gate.read().clone();
        let by = match asked.filter(|_| !self.tickets.lock().remove(&ticket(ctx, t, a.raw()))) {
            Some(g) => g.admit(&o, a.raw(), ctx.cancelled).map(|_| "the person at this Mac allowed it".to_string()),
            None if self.gated() => Ok("the person at this Mac allowed it".into()),
            None => rights::unasked(app, &needs),
        };
        let r = by.and_then(|by| {
            struct Back(May);
            impl Drop for Back {
                fn drop(&mut self) {
                    MAY.set(std::mem::take(&mut self.0))
                }
            }
            let _back = Back(MAY.replace(May { needs: needs.clone(), by: by.clone(), ..Default::default() }));
            let mut out = rights::granting(&needs, f)?;
            let inner = MAY.take();
            let own: Vec<Need> = needs.iter().filter(|n| !inner.told.contains(n)).cloned().collect();
            if !DRY.get() {
                rights::tell(app, ctx.actor, (t.name, a.raw()), &own, &by, &mut out.json);
            }
            rights::say(&mut out.json, &inner.said);
            if let Some(o) = out.json.as_object_mut().filter(|_| !later.is_empty()) {
                o.insert("needs_right".into(), later.iter().map(|(r, on)| json!({"right": r.id(), "for": on})).collect());
            }
            Ok(out)
        });
        let serial = app.engine.doc.position().1;
        self.end(o.id, r.as_ref().err().map(|e| format!("{e:#}")), serial);
        let result = r.as_ref().map(|x| &x.json).map_err(|e| format!("{e:#}"));
        let call = audit::Call { n: o.id, actor: ctx.actor, tool: t, args: a.raw(), rev: (rev, app.engine.doc.revision()), serial: (o.before, serial), took_ms: t0.elapsed().as_millis() as u64, result };
        audit::record(app, &call);
        r
    }
}
/// Object addresses in the arguments of a call, without repetition.
pub(crate) fn addresses(v: &Value) -> Vec<String> {
    const KINDS: [&str; 12] =
        ["clip:", "media:", "timeline:", "track:", "node:", "fx:", "bin:", "marker:", "window:", "job:", "still:", "transition:"];
    fn walk(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::String(s) if KINDS.iter().any(|k| s.starts_with(k)) && s.len() < 60 && !out.contains(s) => out.push(s.clone()),
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            Value::Object(o) => o.values().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = vec![];
    walk(v, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Deny;
    impl Gate for Deny {
        fn admit(&self, op: &Op, _: &Value, _: &(dyn Fn() -> bool + Sync)) -> Result<()> {
            ensure!(op.read_only, "not allowed");
            Ok(())
        }
    }
    #[test]
    fn agents_are_logged_and_gated() {
        let app = App::new(Engine::new());
        let ctx = Ctx { actor: "agent:test", ..Ctx::none() };
        app.call(&ctx, "timeline", json!({"op": "create", "name": "A"})).unwrap();
        app.call(&Ctx::none(), "timeline", json!({"op": "create", "name": "B"})).unwrap();
        let l = app.activity.log();
        assert_eq!(l.len(), 1, "only agents are logged");
        assert!(l[0].client == "test" && l[0].tool == "timeline" && l[0].op == "create" && l[0].changed() && !l[0].running());
        let h = app.engine.doc.history();
        assert_eq!(h.iter().map(|e| e.actor.as_str()).collect::<Vec<_>>(), ["", "agent:test", "cli"]);
        app.activity.set_gate(Some(Arc::new(Deny)));
        assert!(app.call(&ctx, "timeline", json!({"op": "create", "name": "C"})).is_err());
        assert!(app.call(&ctx, "project_get", json!({})).is_ok());
        assert_eq!(app.activity.log().len(), 3);
        assert_eq!(app.activity.log()[1].error.as_deref(), Some("not allowed"));
        assert_eq!(app.engine.doc.history().len(), 3, "a refused call changes nothing");
        // a batch is one operation
        app.activity.set_gate(None);
        app.call(&ctx, "batch", json!({"ops": [{"tool": "track", "args": {"op": "add", "kind": "video"}}]})).unwrap();
        assert_eq!(app.activity.log().len(), 4);
    }
    struct Once(AtomicU64);
    impl Gate for Once {
        fn admit(&self, _: &Op, _: &Value, _: &(dyn Fn() -> bool + Sync)) -> Result<()> {
            ensure!(self.0.fetch_add(1, Ordering::Relaxed) == 0, "asked again");
            Ok(())
        }
    }
    #[test]
    fn an_admitted_call_runs_once() {
        let app = App::new(Engine::new());
        let ctx = Ctx { actor: "agent:test", ..Ctx::none() };
        app.activity.set_gate(Some(Arc::new(Once(0.into()))));
        let a = json!({"op": "create", "name": "A"});
        app.admit(&ctx, "timeline", &a).unwrap();
        assert!(app.activity.log().is_empty(), "nothing ran yet");
        app.call(&ctx, "timeline", a.clone()).unwrap();
        assert!(app.call(&ctx, "timeline", a.clone()).is_err(), "the ticket is used up");
        assert!(app.admit(&ctx, "timeline", &a).is_err());
        assert_eq!(app.activity.log().last().unwrap().error.as_deref(), Some("asked again"), "a refusal is in the log");
        assert!(app.admit(&ctx, "no_such_tool", &a).is_ok(), "the call itself explains");
    }
    #[test]
    fn addresses_are_found_in_nested_arguments() {
        let v = json!({"op": "split", "clips": ["clip:3", "clip:4", "clip:3"], "x": {"y": "track:V1"}, "label": "clips: a"});
        assert_eq!(addresses(&v), ["clip:3", "clip:4", "track:V1"]);
    }
}
