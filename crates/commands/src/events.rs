//! What happened, in order, with who did it (mcp-events): edits, what is selected, where the playhead is, what becomes of renders. A reader says the number
//! of the last one it knows and gets those after it, or waits for the next; none is left out and none comes twice. Programs that keep a connection are told
//! when there is something (`pounce://events`).
use crate::*;
use parking_lot::Condvar;
use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

/// Events that are kept.
const KEEP: usize = 2000;
/// A hand that moves the playhead is one event as long as it goes on.
const MOVING: Duration = Duration::from_millis(250);
pub const KINDS: [&str; 4] = ["edits", "selection", "playhead", "jobs"];
#[derive(Clone, Debug)]
pub struct Event {
    pub n: u64,
    /// Unix seconds.
    pub at: u64,
    /// One of `KINDS`.
    pub kind: &'static str,
    pub actor: String,
    pub rev: u64,
    pub what: Value,
    when: Instant,
}
#[derive(Default)]
struct Inner {
    n: u64,
    list: VecDeque<Event>,
    /// Numbers up to here were read by somebody: what was read is not put together with what follows.
    read: u64,
    playhead: Option<(Id, i64, bool)>,
    /// It was put somewhere by nobody who says who it is: the hand in the window, which is looked at with its frames.
    hand: bool,
    selection: Option<Vec<String>>,
    /// By project and number.
    jobs: BTreeMap<(String, Id), String>,
}
type Told = Box<dyn Fn(&Event) + Send + Sync>;
#[derive(Default)]
pub struct Events {
    inner: Mutex<Inner>,
    /// Held from the look at the renders until what is new is in the list: whoever looks later comes later.
    turn: Mutex<()>,
    news: Condvar,
    told: RwLock<Vec<Told>>,
}
impl Events {
    /// Those of a document, as they are made.
    pub(crate) fn of(engine: &Arc<Engine>) -> Arc<Events> {
        let e = Arc::new(Events::default());
        let (me, doc) = (Arc::downgrade(&e), engine.doc.clone());
        // (what was there before is no news)
        let first = doc.revision();
        doc.listen(move |p, rev| {
            if let Some(e) = me.upgrade().filter(|_| rev > first) {
                e.push("edits", pn_model::actor(), rev, json!({"timeline": format!("timeline:{}", p.active_sequence)}))
            }
        });
        let (me, weak) = (Arc::downgrade(&e), Arc::downgrade(engine));
        engine.exporter.on_change(move || {
            if let (Some(e), Some(g)) = (me.upgrade(), weak.upgrade()) {
                e.jobs(&g)
            }
        });
        // the playhead, by who put it there (the hand of a person is told by the window, with its frames)
        let (me, weak) = (Arc::downgrade(&e), Arc::downgrade(engine));
        engine.playback.on_put(move || {
            let actor = pn_model::actor();
            let (Some(e), Some(g)) = (me.upgrade(), weak.upgrade()) else { return };
            if actor.is_empty() {
                e.inner.lock().hand = true
            } else if let Some(q) = g.playback.sequence() {
                e.playhead(&actor, g.doc.revision(), &q, g.playback.position(), g.playback.is_playing())
            }
        });
        e
    }
    /// Called with every event, on the thread that made it.
    pub fn listen(&self, f: impl Fn(&Event) + Send + Sync + 'static) {
        self.told.write().push(Box::new(f))
    }
    fn push(&self, kind: &'static str, actor: String, rev: u64, what: Value) {
        let e = self.add(kind, actor, rev, what);
        self.tell(&e)
    }
    fn add(&self, kind: &'static str, actor: String, rev: u64, what: Value) -> Event {
        let mut i = self.inner.lock();
        let moving = kind == "playhead" && i.list.back().is_some_and(|l| l.kind == kind && l.actor == actor && l.when.elapsed() < MOVING && l.n > i.read && l.what["playing"] == what["playing"]);
        if moving {
            i.list.pop_back();
        }
        i.n += 1;
        let e = Event { n: i.n, at: versions::unix_now(), kind, actor, rev, what, when: Instant::now() };
        i.list.push_back(e.clone());
        if i.list.len() > KEEP {
            i.list.pop_front();
        }
        e
    }
    fn tell(&self, e: &Event) {
        self.news.notify_all();
        self.told.read().iter().for_each(|f| f(e));
    }
    /// What is selected now.
    pub fn selection(&self, actor: &str, rev: u64, list: Vec<String>) {
        {
            let mut i = self.inner.lock();
            if i.selection.as_ref() == Some(&list) {
                return;
            }
            let first = i.selection.replace(list.clone()).is_none() && list.is_empty();
            if first {
                return;
            }
        }
        self.push("selection", actor.into(), rev, json!({"selected": list}))
    }
    /// Where the playhead is now, and whether it runs. (While it runs it goes on by itself.)
    pub fn playhead(&self, actor: &str, rev: u64, q: &Sequence, t: Time, playing: bool) {
        let frame = q.rate.to_frame_round(t);
        {
            let mut i = self.inner.lock();
            let now = (q.id, frame, playing);
            let same = i.playhead.is_some_and(|p| p == now || p.0 == now.0 && p.2 && now.2);
            // where it stands when nobody has put it anywhere is no news
            let first = i.playhead.is_none() && frame == 0 && !playing;
            i.playhead = Some(now);
            if same || first {
                return;
            }
        }
        self.push("playhead", actor.into(), rev, json!({"timeline": format!("timeline:{}", q.id), "at": {"s": (t.secs() * 1e4).round() / 1e4, "f": frame}, "playing": playing}))
    }
    /// The window's frame: where a hand has put the playhead. (Where a command has put it is told by that, with who called.)
    pub fn hand(&self, actor: &str, rev: u64, q: &Sequence, t: Time, playing: bool) {
        if std::mem::take(&mut self.inner.lock().hand) {
            self.playhead(actor, rev, q, t, playing)
        } else if !playing && self.played() {
            self.playhead("", rev, q, t, playing)
        }
    }
    /// It played, as far as was told.
    fn played(&self) -> bool {
        self.inner.lock().playhead.is_some_and(|p| p.2)
    }
    fn jobs(&self, engine: &Engine) {
        let here = engine.doc.snapshot().uuid.clone();
        let turn = self.turn.lock();
        let mut news = vec![];
        for (s, by) in engine.exporter.list_by() {
            let state = serde_json::to_value(s.state).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
            let new = self.inner.lock().jobs.insert((s.project.clone(), s.id), state.clone()).as_ref() != Some(&state);
            if new {
                let mut w = json!({"job": format!("job:{}", s.id), "state": state});
                if !s.error.is_empty() {
                    w["error"] = json!(s.error)
                }
                if s.project != here {
                    w["project"] = json!(s.project)
                }
                news.push(self.add("jobs", by, engine.doc.revision(), w))
            }
        }
        drop(turn);
        news.iter().for_each(|e| self.tell(e))
    }
    /// The number of the last one.
    pub fn last(&self) -> u64 {
        self.inner.lock().n
    }
    /// Events after a number, of some kinds, and the number of the last one there is.
    pub fn after(&self, n: u64, kinds: &[String]) -> (Vec<Event>, u64, bool) {
        let mut i = self.inner.lock();
        i.read = i.n;
        let missed = i.list.front().is_some_and(|f| f.n > n + 1) && i.list.len() >= KEEP;
        (i.list.iter().filter(|e| e.n > n && (kinds.is_empty() || kinds.iter().any(|k| k == e.kind))).cloned().collect(), i.n, missed)
    }
    /// Until there is one after a number, or the time is over.
    fn wait(&self, n: u64, kinds: &[String], until: Instant, cancelled: &dyn Fn() -> bool) {
        let mut i = self.inner.lock();
        while !i.list.iter().any(|e| e.n > n && (kinds.is_empty() || kinds.iter().any(|k| k == e.kind))) && Instant::now() < until && !cancelled() {
            self.news.wait_for(&mut i, Duration::from_millis(100));
        }
    }
}
impl Event {
    pub fn json(&self) -> Value {
        let mut o = json!({"n": self.n, "at_unix": self.at, "kind": self.kind, "by": if self.actor.is_empty() { "somebody" } else { &self.actor }, "rev": self.rev});
        if let (Some(o), Some(w)) = (o.as_object_mut(), self.what.as_object()) {
            o.extend(w.clone())
        }
        o
    }
}
impl App {
    /// Looked at after every call: what becomes of renders, and that what played has come to its end.
    pub(crate) fn observe(&self) {
        let e = &self.engine;
        if let Some(q) = e.playback.sequence().filter(|_| !e.playback.is_playing() && self.events.played()) {
            self.events.playhead("", e.doc.revision(), &q, e.playback.position(), false)
        }
        self.events.jobs(e)
    }
}
/// `collab op=follow`.
pub(crate) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Value> {
    let kinds = a.strings("kinds");
    if let Some(k) = kinds.iter().find(|k| !KINDS.contains(&k.as_str())) {
        bail!("kinds: there is no '{k}'; there are {}", KINDS.join(", "))
    }
    let after = a.i64("after").and_then(|n| u64::try_from(n).ok()).unwrap_or(0);
    let wait = a.f64("wait").unwrap_or(0.0);
    ensure!((0.0..=value::WAIT).contains(&wait), "wait: {wait} is outside of 0 to {} s", value::WAIT);
    app.observe();
    // (a reader that outlived the program that it read)
    let there = app.events.last();
    ensure!(after <= there, "after: the last event is {there}, there is no {after} (numbers begin anew when Pounce starts). Read the state again, then follow after={there}");
    if wait > 0.0 {
        app.events.wait(after, &kinds, Instant::now() + Duration::from_secs_f64(wait), c.cancelled);
        app.observe();
    }
    let (l, last, missed) = app.events.after(after, &kinds);
    let mine = a.bool("mine") != Some(false);
    let list: Vec<Value> = l
        .iter()
        .filter(|e| mine || e.actor != c.actor)
        .map(|e| {
            let mut o = e.json();
            if e.kind == "edits" && let Some(d) = app.together.difference(e.rev) {
                o["diff"] = d
            }
            o
        })
        .collect();
    let mut o = json!({"after": after, "last": last, "events": list});
    if missed {
        o["missed"] = json!("older ones are not kept any more: read the state again")
    }
    Ok(o)
}
