//! The interface as agents see and drive it (`ui_control`, `ui_snapshot`): requests arrive on their threads, are executed on the interface
//! thread between or inside frames, and answered when their effect can be seen (I-11, G-16).
use crate::layout::{self, PanelId};
use crate::objects::*;
use crate::session::{Axis, Page, Session};
use crate::shell::Panels;
use crate::{palette, verbs};
use parking_lot::Mutex;
use pn_base::*;
use pn_commands::{App, UiHost};
use pn_model::TrackKind;
use pn_ui::core::{auto, doer::HOLDING};
use pn_ui::prelude::{AtHand, Event, Flags, FrameOut, Id as WidgetId, Persist, Role, Tree, Ui, Waker};
use pn_ui::render::{FrameOpts, Renderer, png};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering::*};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

type Answer = Result<(Value, Vec<u8>, &'static str)>;
enum What {
    Control(String, Value),
    Snapshot(Value),
}
struct Req {
    what: What,
    reply: Sender<Answer>,
    /// Whether it has begun, or who asked has left.
    state: Arc<AtomicU8>,
    /// The number of a command that was started. Its effect is seen in the next pass.
    ran: Option<u32>,
    /// Who asked.
    by: String,
    /// Since when it waits for the person to let go.
    waits: Option<Instant>,
}
/// What becomes of a request: exactly one of them.
const BEGUN: u8 = 1;
const LEFT: u8 = 2;
impl Req {
    fn turn(state: &AtomicU8, to: u8) -> bool {
        state.compare_exchange(0, to, AcqRel, Acquire).is_ok()
    }
    /// It is carried out now. False: who asked was told that it will not be.
    fn begin(&self) -> bool {
        Req::turn(&self.state, BEGUN) || self.state.load(Acquire) == BEGUN
    }
}
/// Script lines being replayed as input.
struct Script {
    /// Lines with their numbers, and how many there are.
    lines: VecDeque<(usize, String)>,
    total: usize,
    /// The line that is replayed.
    at: (usize, String),
    steps: VecDeque<auto::Step>,
    path: String,
    reply: Sender<Answer>,
    /// Its number: what its own events and commands come to is told apart by it (`Event::By`).
    by: u32,
    /// The field in which a person is typing was asked to settle.
    asked: bool,
    /// Widget that the last step gave the keyboard to, and the frame before that.
    focus: Option<(WidgetId, u64)>,
    /// What there was before a line that presses.
    before: Option<Look>,
    /// Since when it waits for the person to let go, and in the time of the interface.
    waits: Option<(Instant, f64)>,
    /// What lets go of what the script holds down.
    release: Vec<Event>,
    /// Why it stopped.
    failed: Option<String>,
}
impl Script {
    fn new(lines: VecDeque<String>, path: String, reply: Sender<Answer>, by: u32) -> Script {
        let lines: VecDeque<_> = lines.into_iter().enumerate().map(|(i, l)| (i + 1, l)).filter(|(_, l)| !l.trim().is_empty()).collect();
        let total = lines.back().map_or(0, |l| l.0);
        Script { total, lines, at: (0, String::new()), steps: VecDeque::new(), path, reply, by, asked: false, focus: None, before: None, waits: None, release: vec![], failed: None }
    }
    /// It ends here; what it holds down is let go.
    fn stop(&mut self, why: String) {
        self.failed = Some(why);
        self.lines.clear();
        self.steps.clear();
        let events = std::mem::take(&mut self.release);
        if !events.is_empty() {
            self.steps.push_back(auto::Step { events, dt: 1.0 / 120.0, ..Default::default() });
        }
    }
    /// What has to be undone should it stop after these events.
    fn note(&mut self, events: &[Event]) {
        for e in events {
            match e {
                Event::MouseDown { pos, button, .. } => self.release.push(Event::MouseUp { pos: *pos, button: *button }),
                Event::MouseUp { button, .. } => self.release.retain(|x| !matches!(x, Event::MouseUp { button: b, .. } if b == button)),
                Event::Key { key, .. } => self.release.push(Event::KeyUp { key: *key, mods: Default::default() }),
                Event::KeyUp { key, .. } => self.release.retain(|x| !matches!(x, Event::KeyUp { key: k, .. } if k == key)),
                Event::Mods(m) if m.is_empty() => self.release.retain(|x| !matches!(x, Event::Mods(_))),
                Event::Mods(_) => self.release.push(Event::Mods(Default::default())),
                _ => {}
            }
        }
    }
    /// The answer to one that stopped.
    fn error(&self, why: &str) -> AnyError {
        let (k, line) = &self.at;
        match self.total {
            1 => anyhow!("`{line}` did nothing: {why}"),
            n if *k == 1 => anyhow!("step 1 of {n}, `{line}`, did nothing: {why}. The script stopped there"),
            n => anyhow!("step {k} of {n}, `{line}`, did nothing: {why}. The steps before it were carried out; the script stopped there"),
        }
    }
}
#[derive(Default)]
struct Inner {
    queue: VecDeque<Req>,
    script: Option<Script>,
    /// Number of the last request that does something.
    last: u32,
    /// The last pass of the interface.
    pass: Option<Instant>,
    /// The last gesture or command of an agent.
    driven: Option<std::time::Instant>,
    /// Who made it.
    driver: String,
    /// Questions of agents stand in the window, with their answers.
    asks: bool,
    /// The person watches a replay in the window.
    replay: bool,
    /// Pictures to take after the frame.
    shots: Vec<(Value, Sender<Answer>)>,
    /// Trees to read after a recorded frame.
    trees: Vec<(Value, Sender<Answer>, u64)>,
    /// The tree is recorded until then, and then again as it was before (VoiceOver has it recorded as well).
    record: Option<Instant>,
    recorded: bool,
    frame: u64,
    selection: Vec<Id>,
    rects: Vec<(PanelId, pn_base::Rect)>,
}
pub struct Host {
    m: Mutex<Inner>,
    waker: Mutex<Waker>,
    thread: Mutex<Option<ThreadId>>,
    /// Longest wait until the interface begins with a request; three times as long for a pass after that.
    limit: Mutex<Duration>,
    pub app: Arc<App>,
}
/// Longest wait for a person to let go of a button or a key.
const HOLD: Duration = Duration::from_secs(2);
const OPEN: &str = "the person has a menu or a popover open, or holds something, which is for what is chosen now";
/// Where the person is asked something, nobody else presses: no answer is given by a hand that is not theirs, and none is prepared.
const ASKED: &str = "a question is open in the window: the person at this Mac answers requests of agents and all other questions, nobody does by operating the interface, and nothing is pressed there meanwhile";
/// Nobody else is in a replay.
const REPLAY: &str = "the person at this Mac watches a replay, which stands over the window: nothing is pressed, typed, chosen or looked at there until they leave it; commands work as ever";
impl Host {
    pub fn new(app: Arc<App>) -> Arc<Host> {
        Arc::new(Host { m: Mutex::default(), waker: Mutex::default(), thread: Mutex::default(), limit: Mutex::new(Duration::from_secs(20)), app })
    }
    pub fn attach(&self, w: Waker) {
        *self.waker.lock() = w
    }
    /// The interface thread is the one that builds frames.
    pub fn enter(&self) {
        *self.thread.lock() = Some(std::thread::current().id());
    }
    /// For tests.
    #[doc(hidden)]
    pub fn set_limit(&self, d: Duration) {
        *self.limit.lock() = d
    }
    fn ask(&self, what: What) -> Answer {
        ensure!(*self.thread.lock() != Some(std::thread::current().id()), "the interface cannot wait for itself; run the command directly");
        let (tx, rx) = channel();
        let state = Arc::new(AtomicU8::new(0));
        let limit = *self.limit.lock();
        let asked = Instant::now();
        self.m.lock().queue.push_back(Req { what, reply: tx, state: state.clone(), ran: None, by: pn_model::actor(), waits: None });
        let w = self.waker.lock().clone();
        w.wake();
        loop {
            match rx.recv_timeout((limit / 4).min(Duration::from_millis(250))) {
                Ok(a) => return a,
                Err(RecvTimeoutError::Disconnected) => bail!("the interface is closing: nothing was done"),
                Err(RecvTimeoutError::Timeout) => {}
            }
            // it has begun: it is answered when it is done, however long that takes
            let begun = state.load(Acquire) == BEGUN;
            if !begun && asked.elapsed() > limit && Req::turn(&state, LEFT) {
                bail!("the interface was busy for {} s: nothing was done, and it will not be done later", limit.as_secs());
            }
            let still = self.m.lock().pass.map_or(asked, |p| p.max(asked)).elapsed();
            if begun && still > limit * 3 {
                bail!("the interface has not gone on for {} s since it began with this: it may have been carried out. Look (ui_control state, ui_snapshot) before you try it again", still.as_secs());
            }
        }
    }
    /// A replay stands over the window: it is the person's, and nobody else presses, types or looks there.
    pub(crate) fn set_replay(&self, on: bool) {
        let mut m = self.m.lock();
        m.replay = on;
        if let Some(sc) = m.script.take_if(|_| on) {
            let _ = sc.reply.send(Err(sc.error(REPLAY)));
        }
    }
    /// Once per pass: what can be done with the session alone.
    pub fn serve(&self, s: &mut Session, panels: &mut Panels, ui: &mut Ui) {
        let reqs: Vec<Req> = {
            let mut m = self.m.lock();
            m.frame = ui.frame_no();
            m.pass = Some(Instant::now());
            m.selection = s.ids(Kind::Clip);
            m.rects = s.win.rects.clone();
            if m.record.is_some_and(|t| t < Instant::now()) {
                m.record = None;
                ui.set_recording(m.recorded);
            }
            m.queue.drain(..).collect()
        };
        let _ = panels;
        for mut r in reqs {
            // who asked was told that it is not carried out
            if r.state.load(Acquire) == LEFT {
                continue;
            }
            let state = matches!(&r.what, What::Control(op, _) if op == "state");
            if self.m.lock().replay && !state {
                let _ = r.reply.send(Err(anyhow!("{REPLAY}")));
                continue;
            }
            // a person is typing: what is typed comes first, as before a click; a request that would take the field away waits for it
            if let What::Control(op, a) = &r.what {
                let moves = matches!(op.as_str(), "select" | "page" | "set_view" | "split") || op == "command" && r.ran.is_none() && !a["value"].is_null();
                // (what is chosen stays as it is under an open menu or popover, and under a pull: they are for that)
                let holds = match ui.at_hand() {
                    Some(AtHand::Open | AtHand::Held) if moves => Some(OPEN),
                    _ if op == "command" && r.ran.is_none() && ui.person_menu() => Some(OPEN),
                    _ => None,
                };
                if let Some(why) = holds {
                    if r.waits.get_or_insert_with(Instant::now).elapsed() < HOLD {
                        self.m.lock().queue.push_back(r);
                        ui.repaint();
                    } else {
                        let _ = r.reply.send(Err(anyhow!("{op} did nothing: {why}. Try it again when they are done")));
                    }
                    continue;
                }
                match if moves { ui.settle_first() } else { Some(true) } {
                    Some(true) => {}
                    None => {
                        self.m.lock().queue.push_back(r);
                        continue;
                    }
                    Some(false) => {
                        let e = anyhow!("{op} did nothing: {}. A person is typing; ask them, or go on without the interface", ui.refused_text().unwrap_or_default());
                        let _ = r.reply.send(Err(e));
                        continue;
                    }
                }
            }
            match &r.what {
                What::Snapshot(_) if !r.begin() => {}
                What::Snapshot(a) => {
                    let mut m = self.m.lock();
                    if a["kind"] == "tree" {
                        record(&mut m, ui);
                        m.trees.push((a.clone(), r.reply, ui.frame_no()));
                    } else {
                        m.shots.push((a.clone(), r.reply));
                    }
                    ui.repaint();
                }
                What::Control(op, a) if ["act", "script", "gesture"].contains(&op.as_str()) => {
                    let mut m = self.m.lock();
                    record(&mut m, ui);
                    ui.repaint();
                    match lines(op, a) {
                        Err(e) => _ = r.reply.send(Err(e)),
                        Ok(_) if m.script.is_some() => m.queue.push_back(r),
                        Ok(_) if !r.begin() => {}
                        Ok(lines) => {
                            m.last += 1;
                            m.script = Some(Script::new(lines, a["path"].as_str().unwrap_or("").into(), r.reply, m.last))
                        }
                    }
                }
                What::Control(op, a) if op == "command" => match r.ran {
                    None if !r.begin() => {}
                    None => {
                        if ui.asking(true) {
                            let _ = r.reply.send(Err(anyhow!("{ASKED}")));
                            continue;
                        }
                        let by = {
                            let mut m = self.m.lock();
                            // (what the window shows is known while a request acts: a secret of it stays the person's, `Plat`)
                            record(&mut m, ui);
                            m.driven = Some(std::time::Instant::now());
                            m.last += 1;
                            m.last
                        };
                        s.driven = true;
                        s.app.activity.set_driver(&self.driver());
                        match ui.doing(by, |ui| command(s, ui, a)) {
                            Err(e) => _ = r.reply.send(Err(e)),
                            Ok(()) => {
                                r.ran = Some(by);
                                self.m.lock().queue.push_back(r);
                                ui.relayout();
                                ui.repaint();
                            }
                        }
                    }
                    Some(by) if ui.commands_waiting(by) => self.m.lock().queue.push_back(r),
                    Some(by) => {
                        let said: Vec<&str> = s.notices.iter().filter(|x| x.by == by).map(|x| x.text.as_str()).collect();
                        let mut o = json!({"ran": a["id"], "rev": s.app.engine.doc.revision()});
                        if !said.is_empty() {
                            o["said"] = json!(said)
                        }
                        let id = a["id"].as_str().unwrap_or("");
                        let _ = r.reply.send(match ui.take_held_back(by) {
                            Some(why) => Err(anyhow!("{id} did nothing: {why}")),
                            None => Ok((o, vec![], "")),
                        });
                    }
                },
                What::Control(..) if !r.begin() => {}
                What::Control(op, a) => {
                    let a = a.clone();
                    let list = |s: &Session| s.sel.iter().map(|o| s.addr(o)).collect::<Vec<_>>();
                    let had = list(s);
                    let v = control(s, ui, op, &a);
                    // what it has selected is told with its name (a frame's look would say that the person did)
                    let has = list(s);
                    if has != had && !r.by.is_empty() {
                        s.app.events.selection(&r.by, s.app.engine.doc.revision(), has)
                    }
                    ui.repaint();
                    let _ = r.reply.send(v.map(|v| (v, vec![], "")));
                }
            }
        }
    }
    /// Input to replay in the next frame (called by the window before every frame, and by tests).
    pub fn replay(&self, ui: &mut Ui) -> Vec<Event> {
        let mut m = self.m.lock();
        let Some(sc) = &mut m.script else { return vec![] };
        if ui.tree().nodes.is_empty() {
            // the first recorded frame is still to come
            ui.repaint();
            return vec![];
        }
        // what the step before came to
        let back = ui.take_held_back(sc.by);
        if sc.failed.is_none() {
            // (a person who pressed somewhere at that moment took it)
            let lost = sc.focus.take().filter(|(id, at)| ui.focus() != *id && ui.person_acted() <= *at).map(|(id, _)| {
                let n = ui.tree().by_id(id);
                let why = n.filter(|n| !n.reason.is_empty()).map_or(String::new(), |n| format!(": {}", n.reason));
                format!("{} does not take the keyboard{why}", n.map_or("it", |n| n.path.as_str()))
            });
            let idle = if sc.steps.is_empty() { sc.before.take().and_then(|b| b.idle(ui, &sc.at.1, self.app.engine.doc.revision())) } else { None };
            if let Some(why) = back.or(lost).or(idle) {
                sc.stop(why);
            }
        }
        let asks = m.asks || ui.asking(false);
        let Some(sc) = &mut m.script else { return vec![] };
        if asks && sc.failed.is_none() {
            // (letting go, and looking at what came of it, is not pressing)
            let presses = |s: &auto::Step| s.focus.is_some() || s.events.iter().any(|e| !matches!(e, Event::MouseUp { .. } | Event::KeyUp { .. } | Event::MouseMove { .. } | Event::Mods(_)));
            let next = sc.lines.front().filter(|l| sc.steps.is_empty() && !matches!(l.1.split_whitespace().next(), Some("wait" | "window" | "release"))).cloned();
            if next.is_some() || sc.steps.iter().any(presses) {
                sc.at = next.unwrap_or_else(|| sc.at.clone());
                sc.stop(ASKED.into())
            }
        }
        // one pointer and one keyboard: a person who holds something down goes on with what they do
        let acts = sc.lines.front().is_some_and(|l| !matches!(l.1.split_whitespace().next(), Some("wait" | "window")));
        if sc.steps.is_empty() && acts && sc.release.is_empty() && ui.person_holds() {
            // (where a frame takes long, some of them all the same)
            let (since, at) = *sc.waits.get_or_insert_with(|| (Instant::now(), ui.time()));
            if since.elapsed() < HOLD || ui.time() - at < 0.4 {
                repaint(&mut ui.out);
                return vec![];
            }
            sc.at = sc.lines.pop_front().unwrap_or_default();
            sc.stop(format!("{HOLDING}. Try it again when they let go"));
        }
        if sc.steps.is_empty() {
            sc.waits = None;
            match sc.lines.pop_front() {
                Some(l) => {
                    match auto::steps(ui, &l.1) {
                        Ok(v) => {
                            sc.before = Look::before(ui, &l.1, self.app.engine.doc.revision());
                            sc.steps = v.into();
                            // what it does is seen a frame later
                            sc.steps.push_back(auto::Step { dt: 1.0 / 120.0, ..Default::default() });
                        }
                        Err(e) => sc.stop(format!("{e:#}")),
                    }
                    sc.at = l;
                }
                None => {
                    if let Some(sc) = m.script.take() {
                        let mut o = json!({"done": true, "hint": ui.hint(), "rev": self.app.engine.doc.revision()});
                        if let Some(n) = ui.tree().find(&sc.path).filter(|_| !sc.path.is_empty()) {
                            o["element"] = node(n)
                        }
                        let _ = sc.reply.send(match &sc.failed {
                            Some(why) => Err(sc.error(why)),
                            None => Ok((o, vec![], "")),
                        });
                    }
                    return vec![];
                }
            }
        }
        // a person is typing: keys and text of somebody else are not for that field
        let keys = sc.steps.front().is_some_and(|s| s.events.iter().any(|e| matches!(e, Event::Key { .. } | Event::Text(_) | Event::Edit(_) | Event::Ime(_))));
        sc.asked &= ui.person_types();
        if keys && sc.failed.is_none() && ui.person_types() {
            if std::mem::replace(&mut sc.asked, true) {
                let why = ui.refused_text().unwrap_or_else(|| "a person is typing".into());
                sc.stop(why);
            } else {
                ui.settle_soon();
            }
            repaint(&mut ui.out);
            return vec![];
        }
        // something lies over what is meant
        if sc.failed.is_none() {
            if let Some(why) = sc.steps.front().and_then(|s| s.on).and_then(|id| ui.covered(id)) {
                // (a person's text that is refused keeps the press anyway, and is the better answer)
                sc.stop(why);
            }
        }
        m.driven = Some(std::time::Instant::now());
        // one step is one frame
        let frame = ui.frame_no();
        let more = m.script.as_mut().and_then(|sc| {
            let st = sc.steps.pop_front()?;
            if sc.failed.is_none() {
                sc.note(&st.events);
                sc.focus = st.focus.map(|id| (id, frame));
            }
            Some((sc.by, st))
        });
        drop(m);
        repaint(&mut ui.out);
        let Some((by, st)) = more else { return vec![] };
        if let Some(id) = st.focus {
            ui.doing(by, |ui| ui.set_focus(id, true));
        } else if st.events.is_empty() {
            return vec![];
        }
        // only what it puts in itself is told to it
        std::iter::once(Event::By(by)).chain(st.events).chain([Event::By(0)]).collect()
    }
    /// What happens at this moment comes from an agent's gestures or commands (or did a moment ago: effects take a frame or two).
    pub fn driven(&self) -> bool {
        let m = self.m.lock();
        m.script.is_some() || m.driven.is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(400))
    }
    /// The agent that has operated the window last.
    pub fn last(&self) -> String {
        self.m.lock().driver.clone()
    }
    /// Once per pass: questions of agents stand in the window.
    pub fn set_asks(&self, on: bool) {
        let mut m = self.m.lock();
        if m.asks != on {
            m.asks = on
        }
    }
    /// The agent whose gestures or commands these are; empty when nobody's.
    pub fn driver(&self) -> String {
        if self.driven() { self.m.lock().driver.clone() } else { String::new() }
    }
    /// A script is being replayed.
    pub fn busy(&self) -> bool {
        let m = self.m.lock();
        m.script.is_some() || !m.queue.is_empty() || !m.shots.is_empty() || !m.trees.is_empty()
    }
    /// After a frame was built: trees and pictures of it.
    pub fn after(&self, ui: &mut Ui, r: &mut Renderer) {
        let (trees, shots, rects) = {
            let mut m = self.m.lock();
            let now = ui.frame_no();
            let (ready, wait): (Vec<_>, Vec<_>) =
                std::mem::take(&mut m.trees).into_iter().partition(|t| t.2 < now && !ui.tree().nodes.is_empty());
            m.trees = wait;
            if !m.trees.is_empty() || m.script.is_some() || !m.queue.is_empty() {
                repaint(&mut ui.out);
            }
            (ready, std::mem::take(&mut m.shots), m.rects.clone())
        };
        for (a, tx, _) in trees {
            let panel = a["panel"].as_str().unwrap_or("");
            let _ = tx.send(Ok((tree(ui.tree(), panel), vec![], "")));
        }
        for (a, tx) in shots {
            match shot(ui, r, &rects, &a) {
                // cutting and compressing takes longer than a frame
                Ok(f) => _ = sys::spawn("pounce.shot", sys::Qos::UserInitiated, move || _ = tx.send(f())),
                Err(e) => _ = tx.send(Err(e)),
            }
        }
    }
}
fn repaint(o: &mut FrameOut) {
    o.repaint = true
}
fn record(m: &mut Inner, ui: &mut Ui) {
    if m.record.is_none() {
        m.recorded = ui.set_recording(true);
    }
    m.record = Some(Instant::now() + Duration::from_secs(30));
}
impl UiHost for Host {
    fn control(&self, op: &str, args: &Value) -> Result<Value> {
        if matches!(op, "command" | "act" | "script") {
            self.m.lock().driver = pn_model::actor()
        }
        self.ask(What::Control(op.into(), args.clone())).map(|r| r.0)
    }
    fn snapshot(&self, args: &Value) -> Result<(Value, Vec<u8>, &'static str)> {
        self.ask(What::Snapshot(args.clone()))
    }
    fn selection(&self) -> Vec<Id> {
        self.m.lock().selection.clone()
    }
}
// ------------------------------------------------------------------ scripts
/// Gestures of `ui_control act` as lines of the toolkit's script language.
fn lines(op: &str, a: &Value) -> Result<VecDeque<String>> {
    let text = |v: &Value| match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        v => v.to_string(),
    };
    let v = text(&a["value"]);
    if op == "script" || a["gesture"] == "script" {
        ensure!(
            !v.trim().is_empty(),
            "value holds the script, one line per step: click PATH, drag PATH dx dy, key cmd+z, type text, wait 0.2"
        );
        return Ok(v.lines().map(str::to_string).collect());
    }
    // op=gesture names what a hand does on the trackpad, act everything that can be done to an element
    const TRACKPAD: [&str; 7] = ["scroll", "momentum", "pinch", "smart_zoom", "swipe", "force_click", "touch"];
    let g = a[if op == "gesture" { "kind" } else { "gesture" }].as_str().unwrap_or("click");
    ensure!(op != "gesture" || TRACKPAD.contains(&g), "kind is one of {}; other gestures: ui_control(op=act, path, gesture)", TRACKPAD.join(", "));
    let p = a["path"].as_str().unwrap_or("");
    ensure!(!p.is_empty() || g == "key" || g == "type", "path is required: an element path from ui_snapshot(kind=tree)");
    let one = |s: String| Ok(VecDeque::from([s]));
    match g {
        "click" => one(format!("click {p}")),
        "double_click" => one(format!("dblclick {p}")),
        "right_click" => one(format!("rclick {p}")),
        "hover" => one(format!("hover {p}")),
        "press" => one(format!("press {p}")),
        "release" => one("release".into()),
        "focus" => one(format!("focus {p}")),
        "drag" if v.split_whitespace().next().is_some_and(|w| w.parse::<f32>().is_ok()) => one(format!("drag {p} {v}")),
        "drag" | "drag_to" => one(format!("dragto {p} -> {v}")),
        "scroll" => one(format!("scroll {p} {v}")),
        "pinch" => one(format!("pinch {p} {v}")),
        "momentum" => one(format!("fling {p} {v}")),
        "smart_zoom" => one(format!("smartzoom {p}")),
        "swipe" => one(format!("swipe {p} {v}")),
        "force_click" => one(format!("force {p}")),
        "touch" => one(format!("touch {p} {}", if v.trim().is_empty() { "tap" } else { v.trim() })),
        "set" => one(format!("set {p} {v}")),
        "key" => one(format!("key {v}")),
        "type" if p.is_empty() => one(format!("type {v}")),
        "type" => Ok(VecDeque::from([format!("focus {p}"), format!("type {v}")])),
        _ => bail!(
            "unknown gesture '{g}'. Use click, double_click, right_click, hover, press, release, focus, drag (dx dy), drag_to (path), scroll (dx dy), momentum (dx dy), pinch, smart_zoom, swipe (left, right), force_click, set, key, type, script"
        ),
    }
}
/// What can be seen before a line that presses: whether it came to anything.
struct Look {
    nodes: HashMap<String, (pn_base::Rect, String, u16)>,
    focus: WidgetId,
    popup: bool,
    rev: u64,
}
impl Look {
    fn of(ui: &Ui, rev: u64) -> Look {
        let mut no = Flags(0);
        [Flags::FOCUSED, Flags::HOVERED, Flags::PRESSED].iter().for_each(|f| no.set(*f, true));
        // what is said of the pointer's place is not a difference
        let hint = ui.hint();
        let list = ui.tree().nodes.iter().filter(|n| hint.is_empty() || n.value != hint);
        let nodes = list.map(|n| (n.path.clone(), (n.rect, n.value.clone(), n.flags.0 & !no.0))).collect();
        Look { nodes, focus: ui.focus(), popup: ui.any_popup(), rev }
    }
    fn before(ui: &Ui, line: &str, rev: u64) -> Option<Look> {
        let touch = line.starts_with("touch ") && [" tap", " double", " hold", " drag "].iter().any(|k| line.contains(k));
        (touch || matches!(line.split_whitespace().next(), Some("click" | "dblclick" | "tripleclick" | "rclick" | "drag" | "dragto"))).then(|| Look::of(ui, rev))
    }
    /// Why the line did nothing: it took hold of nothing (that can be dragged), and nothing is different.
    fn idle(&self, ui: &Ui, line: &str, rev: u64) -> Option<String> {
        let (verb, path) = line.trim().split_once(' ').unwrap_or((line, ""));
        // a text that the panel's own ground lies under is no button
        let text = |id| ui.tree().find(path.trim()).is_some_and(|n| n.role == Role::Text && n.id != id);
        let why = match (ui.took_hold(), verb.starts_with("drag") || verb == "touch" && path.contains(" drag ")) {
            (None, _) => "nothing at that place can be pressed",
            (Some((_, false)), true) => "what is there is not something to drag",
            (Some((id, _)), false) if text(id) => "it is only a text, nothing at that place can be pressed",
            _ => return None,
        };
        let now = Look::of(ui, rev);
        let same = self.nodes.iter().all(|(k, v)| now.nodes.get(k).is_none_or(|x| x == v));
        (same && now.focus == self.focus && now.popup == self.popup && now.rev == self.rev).then(|| why.to_string())
    }
}
// ------------------------------------------------------------------ control
fn command(s: &mut Session, ui: &mut Ui, a: &Value) -> Result<()> {
    let id = a["id"].as_str().context("id of the command is required, e.g. cut.split")?;
    ensure!(
        ui.cmds.get(id).is_some(),
        "no command '{id}'. Did you mean {}?",
        pn_commands::nearest(id, ui.cmds.iter().map(|d| d.id)).join(", ")
    );
    let value = match &a["value"] {
        Value::Null => None,
        Value::String(v) => Some(v.clone()),
        v => Some(v.to_string()),
    };
    if let Some(v) = value {
        return palette::run_with(s, ui, id, &v).map_err(|e| anyhow!("{e}"));
    }
    if let Some(r) = ui.cmds.reason(id) {
        bail!("{}: {r}", ui.cmds.label(id));
    }
    ui.run(id);
    Ok(())
}
fn control(s: &mut Session, ui: &mut Ui, op: &str, a: &Value) -> Result<Value> {
    match op {
        "state" => Ok(state(s, ui)),
        "page" => {
            let n = a["name"].as_str().with_context(|| format!("name is required: {}", Page::listed()))?;
            let p = Page::parse(n).with_context(|| format!("no page '{n}'. Pages: {}", Page::listed()))?;
            verbs::view::go_page(s, ui, p);
            Ok(json!({"page": p.id()}))
        }
        "select" => {
            let mut v: Vec<Obj> = a["clips"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(Obj::Clip).collect();
            for x in a["objects"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                v.push(parse(s, x).with_context(|| format!("no object '{x}'"))?);
            }
            select(s, v);
            Ok(json!({"selected": s.sel.iter().map(|o| s.addr(o)).collect::<Vec<_>>()}))
        }
        "stack" => {
            let ids: Vec<Id> = a["seqs"].as_array().into_iter().flatten().map(|v| pn_commands::id_of(v).filter(|i| s.f.p.sequences.contains_key(i)).with_context(|| format!("no timeline {v}"))).collect::<Result<_>>()?;
            ensure!(a["seqs"].is_null() || a["seqs"].is_array(), "seqs is a list: the source timeline, then the one that is edited");
            ensure!(ids.len() < 3, "two timelines are stacked: the source, and the one that is edited");
            let own = ids.get(1).copied().or_else(|| s.seq().map(|q| q.id));
            ensure!(ids.is_empty() || own != Some(ids[0]), "the two are one timeline");
            if let Some(o) = ids.get(1).filter(|o| s.seq().is_none_or(|q| q.id != **o)) {
                s.run(ui, "timeline", json!({"op": "activate", "timeline": format!("timeline:{o}")}));
            }
            crate::stack::set(s, ui, ids.first().copied());
            Ok(json!({"stacked": ids.first().map(|i| format!("timeline:{i}")), "edited": own.map(|i| format!("timeline:{i}"))}))
        }
        "scopes" => crate::scopes::control(s, ui, &a["values"]),
        "split" => {
            use crate::viewer::state::Tiles;
            use pn_commands::tiles::With;
            match a["mode"].as_str() {
                None => {}
                Some("off") => s.viewer.tiles = Tiles::Off,
                Some("lightbox") => s.viewer.tiles = Tiles::Lightbox,
                Some("map") if s.seq().is_some_and(|q| q.album) => s.viewer.tiles = Tiles::Map,
                Some(m) => {
                    s.viewer.with = With::of(m).with_context(|| format!("no mode '{m}'"))?;
                    s.viewer.tiles = Tiles::Compare;
                }
            }
            match a["value"].as_str() {
                None => {}
                Some("grid") => s.viewer.parts = false,
                Some("parts") => s.viewer.parts = true,
                Some(v) => bail!("value is grid or parts, not '{v}'"),
            }
            if s.viewer.tiles != Tiles::Off {
                s.toggles.compare = false
            }
            ui.repaint();
            let mode = match s.viewer.tiles {
                Tiles::Off => "off",
                Tiles::Lightbox => "lightbox",
                Tiles::Map => "map",
                Tiles::Compare => s.viewer.with.name(),
            };
            Ok(json!({"mode": mode, "value": if s.viewer.parts { "parts" } else { "grid" }}))
        }
        "menu" => {
            let mut v: Vec<Obj> = vec![];
            for x in a["objects"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                v.push(parse(s, x).with_context(|| format!("no object '{x}'"))?);
            }
            if v.is_empty() {
                v = s.subjects().into_iter().take(1).collect();
                ensure!(!v.is_empty(), "nothing is selected: name the object (objects: [\"clip:12\"])");
            }
            Ok(json!({"menus": v.iter().map(|o| crate::kinds::describe(ui, s, o)).collect::<Vec<_>>()}))
        }
        "prefs" => {
            if let Some(v) = a["values"].as_object() {
                let p = crate::prefs::set_all(&s.prefs, v)?;
                // the person was asked (`classes_of`): this is not a gesture
                consented(s, |s| s.set_prefs(p));
                ui.relayout();
            }
            Ok(json!({"settings": crate::prefs::list(&s.prefs)}))
        }
        "keymap" => {
            let (p, o) = crate::keymap::call(&s.prefs, a)?;
            if let Some(p) = p {
                consented(s, |s| s.set_prefs(p));
                crate::keyboard::apply_keys(ui, &s.prefs);
                ui.relayout();
            }
            Ok(o)
        }
        "set_view" => {
            let vals = a["values"].as_object().context("values is required, e.g. {\"toggle.snap\": true, \"viewer.falseColor\": true, \"panel.nodes\": true, \"app.ui_scale\": \"110\"}")?;
            let mut done = vec![];
            for (k, v) in vals {
                set_view(s, ui, k, v).with_context(|| k.clone())?;
                done.push(k.clone());
            }
            ui.relayout();
            Ok(json!({"set": done}))
        }
        _ => bail!("unknown op '{op}'"),
    }
}
/// What the application's selection is to be; parts (nodes, windows, parameters) become the subject.
pub fn select(s: &mut Session, v: Vec<Obj>) {
    let (parts, objs): (Vec<Obj>, Vec<Obj>) = v.into_iter().partition(|o| o.kind().is_part());
    if !objs.is_empty() || parts.is_empty() {
        s.sel.clear();
        s.sub.clear();
        for o in objs.iter().cloned() {
            s.sel.add(o);
        }
        s.sel.lead = objs.last().cloned();
        s.sel.anchor = objs.first().cloned();
        if objs.is_empty() {
            s.held = false;
        } else {
            s.hold();
        }
    }
    for o in parts {
        if let (true, Some(Obj::Clip(c))) = (s.sel.is_empty(), o.parent().filter(|p| p.kind() == Kind::Clip)) {
            s.click(Obj::Clip(c), None);
        }
        s.set_sub(o);
    }
}
/// Runs what the gate in front of the agents' calls let through, whatever gestures were played a moment ago.
fn consented(s: &mut Session, f: impl FnOnce(&mut Session)) {
    let d = std::mem::replace(&mut s.driven, false);
    f(s);
    s.driven = d
}
fn set_view(s: &mut Session, ui: &mut Ui, k: &str, v: &Value) -> Result<()> {
    if k.starts_with("app.") {
        let mut p = s.prefs.clone();
        p.set(k, v).map_err(|e| anyhow!("{e}"))?;
        consented(s, |s| s.set_prefs(p));
        return Ok(());
    }
    if k == "panel.assistant" {
        crate::chat::show(ui, v.as_bool().context("true or false")?);
        return Ok(());
    }
    if let Some(p) = k.strip_prefix("panel.") {
        let id = PanelId::parse(p)
            .with_context(|| format!("no panel '{p}'. Panels: {}", layout::ALL.iter().map(|p| p.id()).collect::<Vec<_>>().join(", ")))?;
        let on = v.as_bool().context("true or false")?;
        if let Some(r) = layout::reason(s.page, id) {
            bail!("{r}");
        }
        if on != layout::shown(ui, s.page, id) {
            layout::toggle(ui, s.page, id);
        }
        return Ok(());
    }
    if let Some(p) = k.strip_prefix("float.") {
        let id = PanelId::parse(p).filter(|p| layout::FLOATS.contains(p)).with_context(|| format!("no panel '{p}' that can have a window of its own. Panels: {}", layout::FLOATS.map(|p| p.id()).join(", ")))?;
        layout::float(ui, id, v.as_bool().context("true or false")?);
        return Ok(());
    }
    if let Some(p) = k.strip_prefix("page.") {
        let id = Page::parse(p).with_context(|| format!("no page '{p}'. Pages: {}", Page::listed()))?;
        let on = v.as_bool().context("true: in the page bar, false: hidden")?;
        return layout::hide_page(ui, id, !on).map_err(|e| anyhow!("{e}"));
    }
    match k {
        "maximize" => {
            s.win.max = match v.as_str() {
                Some(p) => Some(PanelId::parse(p).with_context(|| format!("no panel '{p}'"))?),
                None => None,
            }
        }
        "cinema" => verbs::view::set_cinema(s, ui, v.as_bool().context("true or false")?),
        "multicam.grid" => {
            let n = if v.as_str() == Some("all") { Some(0) } else { v.as_u64() };
            let n = n.and_then(|n| u8::try_from(n).ok()).filter(|n| crate::viewer::angles::GRIDS.contains(n)).context("all, 2, 4, 9, 16 or 25")?;
            crate::viewer::angles::set_grid(s, n)
        }
        "multicam.page" => s.viewer.grid_page = u32::try_from(v.as_u64().filter(|n| *n > 0).context("a page, from 1")? - 1)?,
        "timeline.origin" => s.tl.origin = Time::from_secs(v.as_f64().context("seconds")?.max(0.0)),
        "timeline.scale" => s.tl.scale = v.as_f64().context("points per second")?.clamp(0.001, 20000.0),
        "workspace" => {
            let n = v.as_str().context("the name of a workspace")?;
            if !crate::workspaces::load(s, ui, n) {
                bail!("no workspace '{n}'. Workspaces: {}", crate::workspaces::known(ui).join(", "))
            }
        }
        "workspace.save" => {
            let n = v.as_str().map(str::trim).filter(|n| !n.is_empty()).context("a name for the workspace")?;
            crate::workspaces::save(s, ui, &n.replace('/', "∕"))
        }
        "workspace.remove" => {
            let n = v.as_str().context("the name of a workspace")?;
            if !crate::workspaces::remove(s, ui, n) {
                bail!("no workspace '{n}' was kept. Kept: {}", crate::workspaces::names(ui).join(", "))
            }
        }
        // of the line of a comparison
        "wipe.softness" => {
            let x = v.as_f64().filter(|x| (0.0..=1.0).contains(x)).context("0 to 1, a share of the height of the picture")?;
            s.viewer.line.soft = x as f32;
        }
        _ => {
            let on = v.as_bool().context("true or false")?;
            if k == "play.loop" {
                if s.toggles.looping != on {
                    ui.run(k);
                }
                return Ok(());
            }
            let t = verbs::view::toggle(s, k).with_context(|| format!("no view setting '{k}'. Use command ids of toggles (toggle.snap, viewer.falseColor …), panel.<name>, app.<setting>, float.<panel> (a window of its own), page.<name> (in the page bar), workspace, workspace.save, workspace.remove, maximize, cinema, multicam.grid, multicam.page, timeline.origin, timeline.scale, wipe.softness"))?;
            *t = on;
        }
    }
    Ok(())
}
/// "V1@120f": the gap that contains this time.
pub(crate) fn gap(s: &Session, a: &str) -> Option<Obj> {
    let q = s.seq()?;
    let (label, t) = a.split_once('@')?;
    let track = q.tracks().find(|k| q.track_label(k.id).eq_ignore_ascii_case(label))?.id;
    let t = q.rate.from_frame(t.trim_end_matches('f').parse().ok()?);
    pn_model::edit::gap_at(q, track, t).map(|g| Obj::Gap(g.track, g.from))
}
/// "clip:12", "track:V1", "node:12/3", "clip:12.opacity", "project" …
pub fn parse(s: &Session, a: &str) -> Option<Obj> {
    let p = &s.f.p;
    if let Some((head, rest)) = a.split_once('.') {
        if head.starts_with("transition:")
            || (head.starts_with("clip:") && matches!(rest, "head" | "tail" | "head.transition" | "tail.transition"))
        {
            let id = head.split_once(':')?.1.parse().ok()?;
            let e = if rest.starts_with("head") { Edge::Head } else { Edge::Tail };
            return Some(if rest.ends_with("transition") || head.starts_with("transition") {
                Obj::Transition(id, e)
            } else {
                Obj::Cut(id, e)
            });
        }
        return owner_of(a).map(|_| Obj::Param(a.into()));
    }
    let (k, v) = match a.split_once(':') {
        Some(x) => x,
        None => {
            return match a {
                "app" => Some(Obj::App),
                "project" => Some(Obj::Project),
                _ => None,
            };
        }
    };
    let id = || v.parse::<Id>().ok();
    Some(match k {
        "clip" => Obj::Clip(id().filter(|i| s.seq().is_some_and(|q| q.clip(*i).is_some()))?),
        "media" => Obj::Media(id().filter(|i| p.media.contains_key(i))?),
        "bin" => Obj::Bin(id().filter(|i| p.bins.iter().any(|b| b.id == *i))?),
        "timeline" => Obj::Timeline(id().filter(|i| p.sequences.contains_key(i))?),
        "marker" => Obj::Marker(id()?),
        "gap" => gap(s, v)?,
        "still" => Obj::Still(id()?),
        "bus" => Obj::Bus(id()?),
        "job" => Obj::Job(id()?),
        "lut" => Obj::Lut(v.into()),
        "track" => {
            let q = s.seq()?;
            let n: usize = v.get(1..).and_then(|n| n.parse().ok()).unwrap_or(0);
            let t = match v.as_bytes().first()? {
                b'V' | b'v' => q.list(TrackKind::Video).get(n.checked_sub(1)?)?.id,
                b'A' | b'a' => q.list(TrackKind::Audio).get(n.checked_sub(1)?)?.id,
                b'S' | b's' => q.list(TrackKind::Subtitle).get(n.checked_sub(1)?)?.id,
                _ => id().filter(|i| q.track(*i).is_some())?,
            };
            Obj::Track(t)
        }
        _ => return owner_of(a),
    })
}
/// Everything that decides what a command would do now (G-02, G-05, G-07), plus where one is.
pub fn state(s: &Session, ui: &Ui) -> Value {
    let name = |o: &Obj| json!({"address": s.addr(o), "kind": o.kind().names().0, "name": s.name(o)});
    let target: Vec<Value> = s.target_clips().iter().map(|c| name(&Obj::Clip(c.id))).collect();
    let why = if !s.sel.is_empty() {
        match (s.held, s.clip_follows()) {
            (true, _) => "selected",
            (_, true) => "following",
            _ => "current",
        }
    } else if target.is_empty() {
        "none"
    } else {
        "under_playhead"
    };
    let mut toggles = Map::new();
    for id in verbs::view::CLUSTER.iter().chain(&verbs::view::OVERLAYS) {
        toggles.insert(id.to_string(), json!(ui.cmds.is_on(id)));
    }
    let seq = s.seq().cloned();
    let at = seq.as_ref().map(|q| q.rate.timecode(q.rate.to_frame(s.f.t + q.start_tc), q.drop_frame));
    json!({
        "page": s.page.id(),
        "displays": ui.plat.displays().iter().map(|d| json!({"name": d.name, "main": d.main, "size": [d.size.x, d.size.y], "scale": d.scale, "hz": d.hz, "edr": {"now": d.now, "most": d.headroom, "peak_nits": (d.headroom as f64 * pn_color::HDR_WHITE_NITS).round()}, "reference_mode": d.reference > 1.0, "reference": if d.reference > 1.0 { json!(d.reference) } else { Value::Null }})).collect::<Vec<_>>(),
        "project": {"name": s.f.p.name, "path": s.f.p.path, "open": s.open, "rev": s.app.engine.doc.revision(), "unsaved": s.files.unsaved()},
        "timeline": seq.as_ref().map(|q| json!({"address": format!("timeline:{}", q.id), "name": q.name})),
        "playhead": {"seconds": s.f.t.secs(), "timecode": at},
        "playing": s.f.playing,
        "axis": if s.axis() == Axis::Source { "source" } else { "timeline" },
        "selection": s.sel.iter().map(name).collect::<Vec<_>>(),
        // what the person has pointed at last, for "this" in what they say to an agent
        "pointed": s.win.point.state(ui.time()),
        "held": s.held,
        "target": target,
        "target_because": why,
        "subject": s.subjects().last().map(name),
        "path": s.path().iter().map(name).collect::<Vec<_>>(),
        "source": if let Some(r) = &s.source.reel { json!({"reel": Obj::Bin(r.bin).addr(None), "order": r.order, "shows": s.reel_at(s.app.engine.source.position()).map(|(m, t)| json!({"media": format!("media:{}", m.id), "s": t.secs()}))}) } else if s.source.media != 0 { json!(format!("media:{}", s.source.media)) } else { Value::Null },
        "toggles": toggles,
        "preview": s.preview,
        // the trim editor is under the pictures of the edit that is chosen; of a multicam clip its angles are shown
        "trim_editor": s.trim.as_ref().and_then(|t| t.edit.as_ref()).map(|e| json!({"out": e.left.map(|c| format!("clip:{c}.tail")), "in": e.right.map(|c| format!("clip:{c}.head")), "loop": s.viewer.edit_loop.is_some()})),
        "angles": crate::viewer::angles::target(s).and_then(|c| s.f.p.seq(c.sequence).cloned()).map(|q| {
            let all = q.video.len().max(q.audio.len());
            let g = crate::viewer::angles::Grid::of(s.viewer.grid, all, s.viewer.grid_page as usize);
            json!({"grid": if s.viewer.grid == 0 { json!("all") } else { json!(s.viewer.grid) }, "page": g.first / (if s.viewer.grid == 0 { 25 } else { s.viewer.grid as usize }) + 1, "pages": g.pages, "first": g.first, "shown": g.n, "of": all, "full_screen": s.viewer.grid_full, "beside": s.toggles.beside})
        }),
        "panels": layout::ALL.iter().filter(|p| layout::shown(ui, s.page, **p)).map(|p| p.id()).collect::<Vec<_>>(),
        "floating": layout::FLOATS.iter().filter(|p| layout::floating(ui, **p)).map(|p| p.id()).collect::<Vec<_>>(),
        "pages": layout::pages_shown(ui, s.page).iter().map(|p| p.id()).collect::<Vec<_>>(),
        "workspaces": {"known": crate::workspaces::known(ui), "used": crate::workspaces::used(ui)},
        "maximized": s.win.max.map(|p| p.id()),
        "cinema": s.win.cinema,
        "view": {"timeline.origin": s.tl.origin.secs(), "timeline.scale": s.tl.scale},
        "window": {"width": ui.size().x, "height": ui.size().y, "scale": ui.opts.scale, "language": pn_ui::i18n::lang().code()},
        "hint": ui.hint(),
        "agent": {"rights": (["ask", "allow", "refuse"][(s.prefs.agent_rights as usize).min(2)])},
    })
}
// ------------------------------------------------------------------ what can be seen
fn node(n: &pn_ui::prelude::Node) -> Value {
    // (what is for the eyes of the person alone is masked, as a password is)
    let mut o = json!({"path": n.path, "role": n.role.name(), "label": n.label, "rect": [n.rect.x.round(), n.rect.y.round(), n.rect.w.round(), n.rect.h.round()]});
    if !n.value.is_empty() {
        o["value"] = json!(n.value_shown())
    }
    for (k, v) in [
        ("address", &n.addr),
        ("command", &n.command),
        ("shortcut", &n.shortcut),
        ("unavailable", &n.reason),
        ("help", &n.desc),
    ] {
        if !v.is_empty() {
            o[k] = json!(v)
        }
    }
    if !n.secret.trim().is_empty() {
        o["secret"] = json!(true)
    }
    let flags: Vec<&str> = [
        (Flags::SELECTED, "selected"),
        (Flags::CHECKED, "on"),
        (Flags::EXPANDED, "expanded"),
        (Flags::FOCUSED, "focused"),
        (Flags::OFF, "disabled"),
        (Flags::MIXED, "mixed"),
    ]
    .iter()
    .filter(|f| n.flags.has(f.0))
    .map(|f| f.1)
    .collect();
    if !flags.is_empty() {
        o["state"] = json!(flags)
    }
    o
}
fn tree(t: &Tree, panel: &str) -> Value {
    let part = format!("/{panel}");
    let keep = |p: &str| panel.is_empty() || p.contains(&format!("{part}/")) || p.ends_with(&part) || p.starts_with(&format!("{panel}/"));
    let v: Vec<Value> = t.nodes.iter().filter(|n| !n.visible.is_empty() && keep(&n.path)).map(node).collect();
    json!({"elements": v, "note": "Use a path (or its unique ending) with ui_control(op=act)."})
}
fn shot(ui: &mut Ui, r: &mut Renderer, rects: &[(PanelId, pn_base::Rect)], a: &Value) -> Result<impl FnOnce() -> Answer + Send + 'static> {
    let (k, size) = (ui.draw.scale, ui.size());
    let (w, h) = ((size.x * k).round() as u32, (size.y * k).round() as u32);
    let o = FrameOpts { clear: ui.theme.bg_app, wide: false, headroom: 1.0, time: ui.time() as f32 };
    let (mut px, _) = r.render_rgba8(&mut ui.draw, w, h, &o)?;
    covered(&mut px, (w, h), k, ui.tree());
    let mut area = [0, 0, w, h];
    if let Some(p) = a["panel"].as_str().filter(|p| !p.is_empty()) {
        let id = PanelId::parse(p).with_context(|| format!("no panel '{p}'"))?;
        let x = rects.iter().find(|r| r.0 == id).with_context(|| format!("the panel '{p}' is not shown on this page"))?.1;
        let c = |v: f32, m: u32| ((v * k).round().max(0.0) as u32).min(m);
        area = [c(x.x, w), c(x.y, h), c(x.r(), w), c(x.b(), h)];
    }
    let (cw, ch) = (area[2] - area[0], area[3] - area[1]);
    ensure!(cw > 0 && ch > 0, "nothing to show");
    let want = a["width"].as_u64().unwrap_or(1600).clamp(64, 8192) as u32;
    Ok(move || {
        let mut out = Vec::with_capacity((cw * ch * 4) as usize);
        for y in area[1]..area[3] {
            let i = ((y * w + area[0]) * 4) as usize;
            out.extend_from_slice(&px[i..i + cw as usize * 4]);
        }
        let (cw, ch, out) = shrink(cw, ch, out, want);
        let info = json!({"width": cw, "height": ch, "points": [size.x, size.y], "scale": k * cw as f32 / (area[2] - area[0]) as f32});
        Ok((info, png::encode_rgba(cw, ch, &out), "image/png"))
    })
}
/// What is for the eyes of the person alone is not in a picture of the window for others: each place of it is the colour of its corner.
fn covered(px: &mut [u8], (w, h): (u32, u32), k: f32, t: &Tree) {
    for n in t.nodes.iter().filter(|n| !n.secret.trim().is_empty() && !n.visible.is_empty() && n.win == pn_ui::core::WindowId::MAIN) {
        let v = n.visible;
        let c = |x: f32, m: u32| ((x * k).round().max(0.0) as u32).min(m);
        let (x0, y0, x1, y1) = (c(v.x, w), c(v.y, h), c(v.r(), w), c(v.b(), h));
        if x0 >= x1 || y0 >= y1 {
            continue;
        }
        let at = ((y0 * w + x0) * 4) as usize;
        let ground = [px[at], px[at + 1], px[at + 2], px[at + 3]];
        for y in y0..y1 {
            let row = ((y * w + x0) * 4) as usize;
            px[row..row + ((x1 - x0) * 4) as usize].chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&ground));
        }
    }
}
/// Area average down to a width; never enlarges.
fn shrink(w: u32, h: u32, px: Vec<u8>, want: u32) -> (u32, u32, Vec<u8>) {
    if w <= want {
        return (w, h, px);
    }
    let nh = ((h as u64 * want as u64 + w as u64 / 2) / w as u64).max(1) as u32;
    let mut out = vec![0u8; (want * nh * 4) as usize];
    let span = |i: u32, n: u32, m: u32| {
        let a = (i as u64 * m as u64 / n as u64) as u32;
        (a, (((i + 1) as u64 * m as u64).div_ceil(n as u64) as u32).max(a + 1))
    };
    for y in 0..nh {
        let (y0, y1) = span(y, nh, h);
        for x in 0..want {
            let (x0, x1) = span(x, want, w);
            let mut sum = [0u32; 4];
            for yy in y0..y1 {
                for xx in x0..x1 {
                    let i = ((yy * w + xx) * 4) as usize;
                    (0..4).for_each(|c| sum[c] += px[i + c] as u32);
                }
            }
            let n = (y1 - y0) * (x1 - x0);
            let o = ((y * want + x) * 4) as usize;
            (0..4).for_each(|c| out[o + c] = ((sum[c] + n / 2) / n) as u8);
        }
    }
    (want, nh, out)
}
#[allow(unused)]
fn _keep(_: WidgetId, _: Persist) {}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gestures_become_script_lines() {
        let l = |v: Value| lines("act", &v).map(|l| l.into_iter().collect::<Vec<_>>());
        assert_eq!(l(json!({"path": "top/palette"})).unwrap(), ["click top/palette"]);
        assert_eq!(l(json!({"path": "a/b", "gesture": "drag", "value": "10 -4"})).unwrap(), ["drag a/b 10 -4"]);
        assert_eq!(l(json!({"path": "a/b", "gesture": "drag", "value": "c/d"})).unwrap(), ["dragto a/b -> c/d"]);
        assert_eq!(l(json!({"path": "q", "gesture": "type", "value": "hi"})).unwrap(), ["focus q", "type hi"]);
        assert_eq!(l(json!({"gesture": "key", "value": "cmd+z"})).unwrap(), ["key cmd+z"]);
        assert_eq!(l(json!({"gesture": "script", "value": "click a\nkey b"})).unwrap(), ["click a", "key b"]);
        assert!(l(json!({"gesture": "wave", "path": "x"})).unwrap_err().to_string().contains("double_click"));
        assert!(l(json!({})).is_err());
        let t = |v: Value| lines("gesture", &v).map(|l| l.into_iter().collect::<Vec<_>>());
        assert_eq!(t(json!({"path": "a", "kind": "pinch", "value": 0.2})).unwrap(), ["pinch a 0.2"]);
        assert_eq!(t(json!({"path": "a", "kind": "momentum", "value": "-20 0"})).unwrap(), ["fling a -20 0"]);
        assert_eq!(t(json!({"path": "a", "kind": "swipe", "value": "left"})).unwrap(), ["swipe a left"]);
        assert_eq!(t(json!({"path": "a", "kind": "force_click"})).unwrap(), ["force a"]);
        assert!(t(json!({"path": "a", "kind": "click"})).unwrap_err().to_string().contains("kind is one of"));
    }
    /// An agent looks at the window while something else has its tree recorded (VoiceOver): half a minute later it is recorded still, and not for nobody.
    #[test]
    fn the_tree_is_recorded_again_as_it_was_before_an_agent_looked() {
        use crate::shell::Shell;
        use pn_ui::prelude::Headless;
        let _home = pn_base::Home::new();
        let steps = |sh: &mut Shell, h: &mut Headless| (0..2).for_each(|_| h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui)));
        for was in [true, false] {
            let (mut sh, mut h) = (Shell::new(App::new(pn_engine::Engine::new())), Headless::new(1280.0, 800.0, 1.0));
            h.ui.set_recording(was);
            steps(&mut sh, &mut h);
            assert_eq!(h.tree().nodes.is_empty(), !was);
            // (one that looks twice is one that looks)
            (0..2).for_each(|_| record(&mut sh.host.m.lock(), &mut h.ui));
            steps(&mut sh, &mut h);
            assert!(!h.tree().nodes.is_empty(), "what it asked for");
            // its half minute is over
            sh.host.m.lock().record = Instant::now().checked_sub(Duration::from_secs(1));
            steps(&mut sh, &mut h);
            assert_eq!(h.tree().nodes.is_empty(), !was, "recorded before: {was}");
        }
    }
    #[test]
    fn pictures_are_averaged() {
        let px = vec![0, 0, 0, 255, 100, 100, 100, 255, 200, 200, 200, 255, 100, 100, 100, 255];
        assert_eq!(shrink(2, 2, px.clone(), 1), (1, 1, vec![100, 100, 100, 255]));
        assert_eq!(shrink(2, 2, px.clone(), 8).2, px);
    }
}
