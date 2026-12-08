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
    /// What somebody is asked about, whole: the answer is for that and nothing else.
    pub about: Arc<question::Question>,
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
            about: Default::default(),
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
    /// What the person is asked about for this call, a word for each: what was asked about for the whole of a call is not asked about again for its parts.
    fn asks(&self, _client: &str, _tool: &str, _args: &Value) -> Vec<String> {
        vec![]
    }
    /// What an agent gets that does something which needs this right now: "allowed", "asked" or "refused".
    fn state(&self, _client: &str, _right: rights::Right) -> &'static str {
        "asked"
    }
    /// Nothing is allowed to this agent any more: another one may come under its name.
    fn forget(&self, _client: &str) {}
    /// Something of macOS is missing for what somebody does: the person is asked for it. Ok: it was decided, look again; Err: what they said, or that they are being asked
    /// (always at once where nobody can `wait`).
    fn lacks(&self, want: &permit::Want, _wait: bool, _cancelled: &(dyn Fn() -> bool + Sync)) -> Result<()> {
        bail!("{}", want.say)
    }
    /// Something that needs rights was reached by operating the interface (a click, a word typed into the palette): does this agent have them?
    fn through(&self, _client: &str, needs: &[Need]) -> Result<()> {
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
    /// Questions that were answered ahead of their call (`Question::mark`).
    tickets: Mutex<HashSet<String>>,
    /// What the person consented to and has not been done yet: (agent, change, when).
    consents: Mutex<Vec<(String, String, Instant)>>,
    /// Who operates the interface at this moment when it is not the person: "agent:name".
    driver: Mutex<String>,
    /// The thread of the window: nobody can answer a question while that waits.
    window: Mutex<Option<std::thread::ThreadId>>,
}
thread_local! {
    /// Who started what runs on this thread, when the interface has put it there (`for_driver`).
    static DRIVER: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    /// The call of an agent that runs on this thread.
    static MAY: std::cell::RefCell<May> = const { std::cell::RefCell::new(May { needs: vec![], asked: vec![], by: String::new(), told: vec![], said: vec![] }) };
    /// What those who stand behind a call have for it.
    static HAVE: std::cell::RefCell<Vec<Word>> = const { std::cell::RefCell::new(vec![]) };
    /// What stood under a name when somebody was asked about it (`as_read`).
    static READ: std::cell::RefCell<Vec<(String, String)>> = const { std::cell::RefCell::new(vec![]) };
    /// A script that the person has written runs by their own hand (`own_script`).
    static MINE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The person's hand does this now (`by_hand`).
    static HAND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// By what it came, when it was set up earlier; and who stands behind it: whose hand it is that operates the interface, and everybody who has set up a part of it.
fn split(who: &str) -> (Option<&str>, Vec<&str>) {
    let mut l: Vec<&str> = who.split('\n').filter(|w| !w.is_empty()).collect();
    let way = l.first().and_then(|w| w.strip_prefix("by:"));
    if way.is_some() {
        l.remove(0);
    }
    (way, l)
}
/// Several agents that have made a thing together, as a list: one name in a line. No name has a line break (`doors::agent_name`; a panel's is the name of a
/// folder), so every list is read as it was made, whatever else a name has in it.
pub fn join<S: AsRef<str>>(names: &[S]) -> String {
    names.iter().map(|n| n.as_ref().replace('\n', " ")).collect::<Vec<_>>().join("\n")
}
/// The agents of a list (`join`, `doors::maker`), each by its exact name.
pub fn each(names: &str) -> impl Iterator<Item = &str> {
    names.split('\n').map(str::trim).filter(|n| !n.is_empty())
}
/// A list as it is shown to people: never read back.
pub fn shown(names: &str) -> String {
    each(names).collect::<Vec<_>>().join(" + ")
}
/// Who made something, as Pounce up to 0.5.0 kept it ("agent:claude + cursor"): as a list. Read once, where a file of then is read; it is kept as a list from then on.
/// (There were no panels then, and the name of no program has a +.)
pub(crate) fn apart(by: String) -> String {
    match by.strip_prefix("agent:") {
        Some(w) if w.contains(" + ") && !w.contains('\n') && !w.starts_with(crate::doors::PANEL) => format!("agent:{}", join(&w.split(" + ").collect::<Vec<_>>())),
        _ => by,
    }
}
use rights::Need;
/// What an agent has for a call: the right to what it needs, and the person's yes to what they are asked about.
struct Word(String, Vec<Need>, Vec<String>);
/// What was foreseen when it was admitted and by whose word; what calls inside of it did of that, and what they said about it.
#[derive(Default)]
struct May {
    needs: Vec<Need>,
    asked: Vec<String>,
    by: String,
    told: Vec<Need>,
    said: Vec<String>,
}
/// A consent that was not used by then is none any more.
const CONSENT: Duration = Duration::from_secs(60);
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
    /// Nothing is allowed to this agent any more.
    pub(crate) fn forget(&self, client: &str) {
        self.consents.lock().retain(|c| c.0 != client);
        if let Some(g) = self.gate.read().clone() {
            g.forget(client)
        }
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
        *self.window.lock() = Some(std::thread::current().id());
        let mut d = self.driver.lock();
        if *d != who {
            *d = who.into()
        }
    }
    /// Who operates the interface at this moment: "agent:name", "cli"; empty = the person. What was set up earlier and runs now (`set_up`) has "by:…" before.
    pub fn operated_by(&self) -> String {
        DRIVER.with_borrow(Clone::clone).unwrap_or_else(|| self.driver.lock().clone())
    }
    /// Runs what somebody has set up earlier: a command on a control, the steps of a macro or of a workflow, what a script or a link asks for. It does what whoever
    /// set it up (`maker`, "agent:name"; empty = the person) and whoever runs it may do, each of them, whatever is wrapped in what (`for_all`); and nothing that is
    /// the person's own word, whoever that is (`doors::person`, `doors::typed`).
    pub fn set_up<R>(&self, way: &str, maker: &str, f: impl FnOnce() -> R) -> R {
        let now = self.operated_by();
        let (outer, mut who) = split(&now);
        let names: Vec<String> = maker.strip_prefix("agent:").into_iter().flat_map(each).map(|n| format!("agent:{}", n.replace('\n', " "))).collect();
        who.extend(names.iter().map(String::as_str));
        let mut l = vec![format!("by:{}", outer.unwrap_or(way))];
        who.into_iter().for_each(|w| if !l.iter().any(|x| x == w) { l.push(w.into()) });
        // (what a control does itself is done by the hand that moves it; a macro that it runs is not)
        Activity::by_hand(way == "control" && Activity::hand(), || self.for_driver(l.join("\n"), f))
    }
    /// The person moves something with their own hand, whoever has said what it does (a key of a desk). It may end a recording (`doors::ends_recording`), and that is all: whatever
    /// else it does is judged by who set it up.
    pub fn by_hand<R>(hand: bool, f: impl FnOnce() -> R) -> R {
        struct Back(bool);
        impl Drop for Back {
            fn drop(&mut self) {
                HAND.set(self.0)
            }
        }
        let _back = Back(HAND.replace(hand));
        f()
    }
    /// For work that goes on in another thread.
    pub fn hand() -> bool {
        HAND.get()
    }
    /// By what this came, when it was set up earlier: "control", "macro", "recipe", "script", "link".
    pub fn way(&self) -> Option<String> {
        split(&self.operated_by()).0.map(str::to_string)
    }
    /// Work that the interface does off its thread is that of whoever started it, also when somebody else operates the interface by then.
    pub fn for_driver<R>(&self, who: String, f: impl FnOnce() -> R) -> R {
        struct Back(Option<String>);
        impl Drop for Back {
            fn drop(&mut self) {
                DRIVER.set(self.0.take())
            }
        }
        let _back = Back(DRIVER.replace(Some(who)));
        f()
    }
    /// The agents who stand behind what runs now, beside whoever calls it: who operates the interface, who has set it up.
    pub fn behind(&self, actor: &str) -> Vec<String> {
        split(&self.operated_by()).1.into_iter().filter(|w| *w != actor).filter_map(|w| w.strip_prefix("agent:")).map(str::to_string).collect()
    }
    /// A call that is nobody's work in the window is not that of whoever operates it at that moment: no more and no less than they may do.
    pub(crate) fn apart(&self) -> impl Drop + use<> {
        struct Back(bool);
        impl Drop for Back {
            fn drop(&mut self) {
                if self.0 {
                    DRIVER.set(None)
                }
            }
        }
        let other = DRIVER.with_borrow(Option::is_none) && self.window.lock().is_some_and(|w| w != std::thread::current().id());
        if other {
            DRIVER.set(Some(String::new()))
        }
        Back(other)
    }
    /// The same in one name: who it is said to be by.
    pub fn driver(&self) -> Option<String> {
        let l = self.behind("");
        (!l.is_empty()).then(|| join(&l))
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
        // (for what it is now, not for what is put there while somebody is asked)
        let mut o = Op::new(0, ctx.actor, t, a, serial);
        if !t.read_only {
            o.about = Arc::new(question::Question::of(app, &o.client, t.name, a.raw()))
        }
        match g.admit(&o, a.raw(), ctx.cancelled) {
            Ok(()) => {
                let mut k = self.tickets.lock();
                // (calls that never came)
                if k.len() > KEEP {
                    k.clear()
                }
                k.insert(o.about.mark().into());
                Ok(())
            }
            Err(e) => {
                let o = self.begin(ctx.actor, t, a, serial);
                self.end(o.id, Some(format!("{e:#}")), serial);
                Err(e)
            }
        }
    }
    /// Asks whether a call may run, and looks again at all that was asked about before it does: what is another thing by then was not agreed to. (Whoever calls again is
    /// asked about it as it is.)
    fn ask(&self, app: &App, g: &dyn Gate, mut o: Op, t: &'static ToolDef, args: &Value, cancelled: &(dyn Fn() -> bool + Sync)) -> Result<()> {
        let client = o.client.clone();
        if o.about.mark().is_empty() && !t.read_only {
            o.about = Arc::new(question::Question::of(app, &client, t.name, args))
        }
        let q = o.about.clone();
        g.admit(&o, args, cancelled)?;
        // (what is said by the arguments alone is what it was; what comes to need a word since has none)
        if q.needs.is_empty() && q.texts.is_empty() {
            return Ok(());
        }
        if let Some(what) = q.changed(&question::Question::of(app, &client, t.name, args)) {
            bail!("{}: it is not what the person was asked about any more ({what}). Nothing was done; call again, and they are asked about it as it is", t.name)
        }
        Ok(())
    }
    /// Who calls, by name; empty: the person at this Mac.
    pub(crate) fn caller(&self, ctx: &Ctx) -> String {
        match ctx.actor.strip_prefix("agent:") {
            Some(w) => w.to_string(),
            None => self.driver().unwrap_or(if ctx.actor == "person" { String::new() } else { ctx.actor.into() }),
        }
    }
    /// The person is asked for something of macOS, whoever calls (`permit`). Without a window there is nobody to ask, and a rehearsal asks nobody. `wait`: for the answer.
    pub(crate) fn lacks(&self, ctx: &Ctx, mut want: permit::Want, wait: bool) -> Result<()> {
        let Some(g) = self.gate.read().clone().filter(|_| !DRY.get()) else { bail!("{}", want.say) };
        want.who = self.caller(ctx);
        want.job = find(TOOL.get()).is_some_and(|t| t.slow());
        if wait {
            (ctx.progress)(0.0, "the person at this Mac is being asked")
        }
        // (nobody could answer while the window waits, and a batch holds up the edits of others)
        let wait = wait && *self.window.lock() != Some(std::thread::current().id()) && BATCH.with(|b| b.borrow().is_none());
        g.lacks(&want, wait, ctx.cancelled)
    }
    /// What the gate would say; None = there is no window that could ask.
    pub(crate) fn state(&self, client: &str, right: rights::Right) -> Option<&'static str> {
        Some(self.gate.read().clone()?.state(client, right))
    }
    /// The one place where what was set up earlier, or is done by another hand than the person's, is held to what its makers may do. Every call comes through here,
    /// whoever makes it, however it is wrapped and whatever it is called: everybody who stands behind it (`behind`) needs for it what they would need if they
    /// called it themselves. The scopes and folders of each are asked for by `call_inner`, beside those of whoever calls.
    pub(crate) fn for_all(&self, app: &App, ctx: &Ctx, t: &'static ToolDef, a: &Args, f: impl FnOnce() -> Result<Out>) -> Result<Out> {
        let who = self.behind(ctx.actor);
        if who.is_empty() || t.read_only || DRY.get() || a.bool("dry_run") == Some(true) {
            return f();
        }
        let needs = rights::needed(app, t.name, a.raw());
        let gate = self.gate.read().clone();
        let _read = self.as_read(rights::texts(app, t.name, a.raw()));
        let (mut new, mut by) = (vec![], "the person at this Mac allowed it".to_string());
        let last = join(&who);
        for client in who {
            let mut n = needs.clone();
            let mut k = gate.as_ref().map_or(vec![], |g| g.asks(&client, t.name, a.raw()));
            HAVE.with_borrow(|h| {
                let h = || h.iter().filter(|w| w.0 == client);
                n.retain(|x| !h().any(|w| w.1.contains(x)));
                k.retain(|x| !h().any(|w| w.2.contains(x)));
            });
            match &gate {
                None => by = rights::unasked(app, &needs)?,
                _ if n.is_empty() && k.is_empty() => continue,
                // the hand of an agent in the window, or nobody could answer while this waits: what it has, and no question
                Some(g) if self.way().is_none() || *self.window.lock() == Some(std::thread::current().id()) => g.through(&client, &n)?,
                Some(g) => self.ask(app, &**g, Op::new(0, &format!("agent:{client}"), t, a, app.engine.doc.position().1), t, a.raw(), ctx.cancelled)?,
            }
            new.push(Word(client, n, k))
        }
        struct Back(usize);
        impl Drop for Back {
            fn drop(&mut self) {
                HAVE.with_borrow_mut(|h| h.truncate(self.0))
            }
        }
        let _back = Back(HAVE.with_borrow_mut(|h| {
            let n = h.len();
            h.extend(new);
            n
        }));
        let mut out = rights::granting(&needs, f)?;
        // what was done with it is said where it was done, not by what it was wrapped in (of an agent's own call, by that)
        if self.way().is_some() && !ctx.actor.starts_with("agent:") && !matches!(t.name, "batch" | "macro" | "command_run" | "script" | "recipe") {
            rights::tell(app, &format!("agent:{}", shown(&last)), (t.name, a.raw()), &needs, &by, &mut out.json);
        }
        Ok(out)
    }
    /// From here on a name that this call says (a macro) is what stands under it now: whoever is asked about it meanwhile has said yes to that text and no other.
    fn as_read(&self, texts: Vec<(String, String)>) -> impl Drop + use<> {
        struct Back(usize);
        impl Drop for Back {
            fn drop(&mut self) {
                READ.with_borrow_mut(|h| h.truncate(self.0))
            }
        }
        READ.with_borrow_mut(|r| {
            let n = r.len();
            r.extend(texts);
            Back(n)
        })
    }
    /// What lies under this name ("macro 'Tidy'") is what was read.
    pub(crate) fn was_read(name: &str, hash: &str) -> Result<()> {
        let other = READ.with_borrow(|r| r.iter().any(|x| x.0 == name && x.1 != hash));
        ensure!(!other, "{name} is another one than the one that was read: it was changed meanwhile. Nothing was done");
        Ok(())
    }
    /// A script of the person, which they run by their own hand: what it makes is theirs.
    pub(crate) fn mine<R>(f: impl FnOnce() -> R) -> R {
        struct Back(bool);
        impl Drop for Back {
            fn drop(&mut self) {
                MINE.set(self.0)
            }
        }
        let _back = Back(MINE.replace(true));
        f()
    }
    pub(crate) fn own_script(&self) -> bool {
        MINE.get() && self.way().as_deref() == Some("script")
    }
    /// A call inside of an agent's call (a step of a macro, what a command asks of another): what it does with a right was foreseen when the outer call
    /// was admitted, or the session has the right; whatever came to light only now is refused. A wrapper hides nothing.
    ///
    /// What it needs, and by whose word.
    pub(crate) fn within(&self, app: &App, actor: &str, tool: &str, args: &Value) -> Result<(Vec<Need>, String)> {
        let op = args["op"].as_str().unwrap_or("");
        let client = actor.strip_prefix("agent:").unwrap_or(actor);
        // (what a part does of the interface, with other projects, with settings was asked about for the whole, or is now, where each part is a call of its own)
        let gate = self.gate.read().clone();
        let asked: Vec<String> = gate.as_ref().map_or(vec![], |g| g.asks(client, tool, args)).into_iter().filter(|k| MAY.with_borrow(|m| !m.asked.contains(k))).collect();
        if let (false, Some(g)) = (asked.is_empty(), &gate) {
            let alone = self.way().as_deref() == Some("script") && *self.window.lock() != Some(std::thread::current().id());
            ensure!(alone, "cannot {}: the person at this Mac was not asked about that; call {tool} by itself, then they are", asked.join(", "));
            let t = find(tool).context("no such tool")?;
            self.ask(app, &**g, Op::new(0, actor, t, &Args::new(args.clone())?, app.engine.doc.position().1), t, args, &|| false)?;
        }
        if args["overwrite"] != true && !matches!(rights::touch(tool, op), Some(rights::Touch::Moves | rights::Touch::Takes)) && !rights::listens(tool, args) && tool != "media_release" && (tool, op) != ("project", "seal") && !rights::named(tool) {
            return Ok(Default::default());
        }
        let needs = rights::needed(app, tool, args);
        // (what the person has answered about the microphone holds for the agent, whatever its call is wrapped in)
        let hears = || self.state(client, rights::Right::Record) == Some("allowed");
        let (new, by): (Vec<Need>, String) = MAY.with(|m| {
            let m = m.borrow();
            (needs.iter().filter(|n| !m.needs.contains(n) && !(n.0 == rights::Right::Record && hears())).cloned().collect(), m.by.clone())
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
        let mut o = self.begin(ctx.actor, t, a, app.engine.doc.position().1);
        let (t0, rev) = (Instant::now(), app.engine.doc.revision());
        let client = ctx.actor.strip_prefix("agent:").unwrap_or(ctx.actor);
        // (what the names in it mean now is what is asked about, and what runs)
        if !t.read_only {
            o.about = Arc::new(question::Question::of(app, client, t.name, a.raw()))
        }
        let needs = o.about.needs.clone();
        // a rehearsal needs nobody's word and says what the call itself will need
        let dry = !t.read_only && (DRY.get() || a.raw().to_string().contains("\"dry_run\""));
        let later: Vec<_> = if dry { rights::would_need(app, t.name, a.raw()).into_iter().filter(|n| !needs.contains(n)).collect() } else { vec![] };
        let _read = self.as_read(o.about.texts.clone());
        let gate = self.gate.read().clone();
        let asked = gate.as_ref().map_or(vec![], |g| g.asks(client, t.name, a.raw()));
        // (asked ahead, and all of it is still what they were asked about)
        let ahead = || self.tickets.lock().remove(o.about.mark());
        let by = match &gate {
            Some(_) if ahead() => Ok("the person at this Mac allowed it".into()),
            Some(g) => self.ask(app, &**g, o.clone(), t, a.raw(), ctx.cancelled).map(|_| "the person at this Mac allowed it".to_string()),
            None => rights::unasked(app, &needs),
        };
        let r = by.and_then(|by| {
            struct Back(May);
            impl Drop for Back {
                fn drop(&mut self) {
                    MAY.set(std::mem::take(&mut self.0))
                }
            }
            let _back = Back(MAY.replace(May { needs: needs.clone(), asked, by: by.clone(), ..Default::default() }));
            let mut out = rights::granting(&needs, f)?;
            let inner = MAY.take();
            let own: Vec<Need> = needs.iter().filter(|n| !inner.told.contains(n)).cloned().collect();
            if !DRY.get() {
                rights::tell(app, ctx.actor, (t.name, a.raw()), &own, &by, &mut out.json);
            }
            rights::say(&mut out.json, &inner.said);
            if let Some(o) = out.json.as_object_mut().filter(|_| !later.is_empty()) {
                o.insert("needs_right".into(), later.iter().map(|(r, on)| json!({"right": r.id(), "for": &**on})).collect());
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
