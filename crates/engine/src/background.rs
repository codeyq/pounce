//! Background work: one list of all of it, what each piece may do right now, and why it waits.
//!
//! Work goes on by itself, in threads of whoever does it, and asks `pn_base::pace` between two pieces. What may go on is decided here, in one
//! table (`policy`): a person who plays or records has the machine, what somebody waits for goes before what nobody asked for, and a machine that
//! is hot, on its battery or told to save energy is left alone. Whatever waits says what it waits for (I-5).
//!
//! What a person pressed in the window and waits for (Auto, a mask, a render of photos that they wait on) is none of this: it goes on at once and
//! rests nowhere, also on a warm Mac (`Task::while_played`), because a pause there is a pause of the person, and the heat it saves is small beside
//! the minutes that background work takes. Only what is played or recorded holds it, so that nothing of that drops (play-background-tasks). Work of
//! agents and work behind what is shown that nobody waits for (`pn_commands::App::nobody_waits`) keep the table below. (2026-12-05: Auto on a warm
//! Mac rested 40 % of its time.)
use parking_lot::Mutex;
use pn_base::pace::{self, Class, Pace};
use pn_base::*;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// What work waits for.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// Paused by somebody.
    Paused,
    Playing,
    Recording,
    Rendering,
    /// Something that is wanted more.
    Other,
    Hot,
    Battery,
    LowPower,
    /// The Mac sleeps, or is about to: renders stand still until something shows that it is awake.
    Asleep,
}
/// What the person does and how the machine is.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Conditions {
    pub playing: bool,
    pub recording: bool,
    /// A render of the queue is running.
    pub rendering: bool,
    /// `sys::thermal_pressure`.
    pub heat: u32,
    pub battery: bool,
    pub low_power: bool,
    /// Work of the battery-shy kinds may go on without a power supply.
    pub on_battery: bool,
    /// The most wanted kind that has something to do.
    pub first: Option<Class>,
    pub paused: bool,
}
/// What work of a kind may do.
pub fn policy(c: Class, s: &Conditions) -> (Pace, Option<Why>) {
    use Class::*;
    let hold = |w| (Pace::Hold, Some(w));
    let gentle = |w| (Pace::Gentle, Some(w));
    if s.paused && c != Sound {
        return hold(Why::Paused);
    }
    if s.recording {
        return if c == Sound { gentle(Why::Recording) } else { hold(Why::Recording) };
    }
    if s.playing {
        return if c == Sound { gentle(Why::Playing) } else { hold(Why::Playing) };
    }
    match (c, s.heat) {
        (Proxies | Cache, 2..) | (Analysis, 3..) => return hold(Why::Hot),
        (Sound | Analysis, 2..) | (Proxies | Cache, 1) => return gentle(Why::Hot),
        _ => {}
    }
    if matches!(c, Proxies | Cache) {
        if s.low_power {
            return hold(Why::LowPower);
        }
        if s.battery && !s.on_battery {
            return hold(Why::Battery);
        }
    }
    if c == Cache && s.rendering {
        return hold(Why::Rendering);
    }
    // sound is cheap: it holds nobody up
    if c > Analysis && s.first.is_some_and(|f| f < c && f != Sound) {
        return hold(Why::Other);
    }
    (Pace::Free, None)
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Running,
    /// It waits; `Item::why` says for what.
    Waiting,
    Done,
    Failed,
    Cancelled,
}
impl State {
    pub fn live(self) -> bool {
        matches!(self, State::Running | State::Waiting)
    }
}
/// A line of the list.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Item {
    /// "task:12", "job:3"
    pub id: String,
    pub class: Option<Class>,
    pub title: String,
    pub state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<Why>,
    /// 0..1; None: it is not known how much there is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<f32>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
    pub elapsed: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eta: Option<f64>,
    pub can_cancel: bool,
    pub can_pause: bool,
}
/// What work of one engine may do at this moment, and what it waits for. A process may have several engines: what one of them holds back (somebody plays there,
/// something there goes first) is its own work, and not that of the others.
#[derive(Default)]
pub struct Own([Mutex<(Pace, Option<Why>)>; 4]);
impl Own {
    pub(crate) fn set(&self, c: Class, p: (Pace, Option<Why>)) {
        if std::mem::replace(&mut *self.0[c as usize].lock(), p) != p {
            pace::changed()
        }
    }
    pub fn get(&self, c: Class) -> Pace {
        self.0[c as usize].lock().0
    }
    /// What work of this kind waits for; None: it goes on.
    pub fn held(&self, c: Class) -> Option<Why> {
        let (p, w) = *self.0[c as usize].lock();
        w.filter(|_| p == Pace::Hold)
    }
    /// Between two pieces of work: waits as long as it has to, until `stop` says that nobody wants it any more.
    pub fn breathe(&self, c: Class, stop: &dyn Fn() -> bool) {
        self.breathe_after(c, Duration::from_millis(20), stop)
    }
    /// The same after a piece that took `work`.
    pub fn breathe_after(&self, c: Class, work: Duration, stop: &dyn Fn() -> bool) {
        pace::breathe_by(&|| self.get(c), work, stop)
    }
}
struct Inner {
    id: u64,
    class: Class,
    pace: Arc<Own>,
    title: Mutex<String>,
    /// f32 bits; negative: not known.
    progress: AtomicU32,
    note: Mutex<String>,
    cancel: AtomicBool,
    paused: AtomicBool,
    state: Mutex<(State, Instant)>,
    began: Instant,
    /// Time spent waiting, milliseconds.
    /// When it rested last.
    rested: Mutex<Instant>,
    idle: AtomicU64,
    /// Work for nobody in particular is not a line of its own once it has ended.
    quiet: bool,
    /// Somebody else shows it.
    hidden: bool,
    home: Weak<Background>,
}
/// One piece of work, for whoever does it. Clones are the same piece.
#[derive(Clone)]
pub struct Task(Arc<Inner>);
/// Pieces of work that are too small to rest after.
const SMALL: Duration = Duration::from_millis(10);
impl Task {
    pub fn id(&self) -> u64 {
        self.0.id
    }
    pub fn class(&self) -> Class {
        self.0.class
    }
    pub fn progress(&self, p: f32, note: &str) {
        self.0.progress.store(p.to_bits(), Relaxed);
        if !note.is_empty() {
            *self.0.note.lock() = note.into()
        }
        self.changed()
    }
    pub fn retitle(&self, t: &str) {
        *self.0.title.lock() = t.into();
        self.changed()
    }
    pub fn cancelled(&self) -> bool {
        self.0.cancel.load(Relaxed)
    }
    pub fn cancel(&self) {
        self.0.cancel.store(true, Relaxed);
        self.changed()
    }
    pub fn paused(&self) -> bool {
        self.0.paused.load(Relaxed)
    }
    pub fn pause(&self, on: bool) {
        self.0.paused.store(on, Relaxed);
        self.changed()
    }
    fn pace(&self) -> Pace {
        self.0.pace.get(self.0.class)
    }
    /// It may go on right now.
    pub fn free(&self) -> bool {
        !self.paused() && self.pace() != Pace::Hold
    }
    /// Between two pieces of work, for somebody who may stop for reasons of their own; false: it was cancelled.
    pub fn go_on(&self, stop: &dyn Fn() -> bool) -> bool {
        if self.pace() == Pace::Free && !self.paused() {
            return !self.cancelled();
        }
        let work = self.0.rested.lock().elapsed();
        if work < SMALL && !self.paused() && self.pace() == Pace::Gentle {
            // it is asked much oftener than it makes sense to rest
            return !self.cancelled();
        }
        let t = Instant::now();
        while self.paused() && !self.cancelled() && !stop() {
            std::thread::sleep(Duration::from_millis(50))
        }
        // a rest is short and looks at the flag of the task alone; whoever asked for the work has a flag of their own, which is looked at by the
        // work, and here only while it is held, for as long as that takes
        let held = || self.paused() || self.pace() == Pace::Hold;
        self.0.pace.breathe_after(self.0.class, work, &|| self.cancelled() || held() && stop());
        self.0.idle.fetch_add(t.elapsed().as_millis() as u64, Relaxed);
        *self.0.rested.lock() = Instant::now();
        !self.cancelled()
    }
    /// Between two pieces of work that a person waits for: no rest, whatever the heat; while something is played or recorded it waits, so that nothing of
    /// that drops. False: it was cancelled.
    pub fn while_played(&self, stop: &dyn Fn() -> bool) -> bool {
        let played = || self.0.home.upgrade().is_some_and(|b| { let c = b.conditions(); c.playing || c.recording });
        let t = Instant::now();
        while played() && !self.cancelled() && !stop() {
            std::thread::sleep(Duration::from_millis(20))
        }
        self.0.idle.fetch_add(t.elapsed().as_millis() as u64, Relaxed);
        !self.cancelled()
    }
    /// Between two pieces of work that waits for nothing but a word: this one is paused, or everything. False: it was cancelled.
    pub fn unless_paused(&self, stop: &dyn Fn() -> bool) -> bool {
        let t = Instant::now();
        while (self.paused() || self.0.home.upgrade().is_some_and(|b| b.all_paused())) && !self.cancelled() && !stop() {
            std::thread::sleep(Duration::from_millis(50))
        }
        self.0.idle.fetch_add(t.elapsed().as_millis() as u64, Relaxed);
        !self.cancelled()
    }
    /// Between two pieces of work of somebody who does something else when it has to wait: false then.
    pub fn breathe_if_free(&self) -> bool {
        if !self.free() || self.cancelled() {
            return false;
        }
        self.0.pace.breathe(self.0.class, &|| !self.free() || self.cancelled());
        self.free() && !self.cancelled()
    }
    /// Between two pieces of work; false: it was cancelled.
    pub fn breathe(&self) -> bool {
        let t = Instant::now();
        while self.paused() && !self.cancelled() {
            std::thread::sleep(Duration::from_millis(50))
        }
        self.0.pace.breathe(self.0.class, &|| self.cancelled());
        self.0.idle.fetch_add(t.elapsed().as_millis() as u64, Relaxed);
        !self.cancelled()
    }
    pub fn finish(&self, r: Result<(), String>) {
        let s = match &r {
            _ if self.cancelled() => State::Cancelled,
            Ok(()) => State::Done,
            Err(_) => State::Failed,
        };
        if let Err(e) = r {
            *self.0.note.lock() = e
        }
        {
            let mut g = self.0.state.lock();
            if !g.0.live() {
                return;
            }
            *g = (s, Instant::now());
        }
        if let Some(b) = self.0.home.upgrade().filter(|_| self.0.hidden || self.0.quiet && s != State::Failed) {
            b.tasks.lock().retain(|t| t.0.id != self.0.id)
        }
        self.changed()
    }
    pub fn state(&self) -> State {
        self.0.state.lock().0
    }
    fn live(&self) -> bool {
        self.state().live()
    }
    fn changed(&self) {
        if let Some(b) = self.0.home.upgrade() {
            b.changed()
        }
    }
    fn item(&self, held: Option<Why>) -> Item {
        let (s, at) = *self.0.state.lock();
        let end = if s.live() { Instant::now() } else { at };
        let elapsed = (end - self.0.began).as_secs_f64();
        let work = elapsed - self.0.idle.load(Relaxed) as f64 * 1e-3;
        let p = Some(f32::from_bits(self.0.progress.load(Relaxed))).filter(|p| *p >= 0.0);
        let why = if self.paused() { Some(Why::Paused) } else { held };
        let waits = s == State::Running && why.is_some();
        Item {
            id: format!("task:{}", self.0.id),
            class: Some(self.0.class),
            title: self.0.title.lock().clone(),
            state: if waits { State::Waiting } else { s },
            why: why.filter(|_| waits),
            progress: p,
            note: self.0.note.lock().clone(),
            elapsed,
            eta: p.filter(|p| s.live() && *p > 0.01 && work > 1.0).map(|p| work * (1.0 - p as f64) / p as f64),
            can_cancel: s.live(),
            can_pause: s.live(),
        }
    }
}
type Source = Box<dyn Fn() -> Vec<Item> + Send + Sync>;
type Sense = Box<dyn Fn(&mut Conditions) + Send + Sync>;
/// Takes "job:3" and what to do with it (None: cancel); true: it was its.
type Hand = Box<dyn Fn(&str, Option<bool>) -> bool + Send + Sync>;
type Listener = Arc<dyn Fn() + Send + Sync>;
/// Work with threads of its own: whether it has something to do, and what is called when it may go on.
struct Other {
    busy: Box<dyn Fn() -> bool + Send + Sync>,
    go: Box<dyn Fn() + Send + Sync>,
    class: Class,
}
impl Drop for Background {
    fn drop(&mut self) {
        self.release()
    }
}
pub struct Background {
    id: u64,
    /// What its work may do.
    pub(crate) pace: Arc<Own>,
    tasks: Mutex<Vec<Task>>,
    sources: Mutex<Vec<Source>>,
    hands: Mutex<Vec<Hand>>,
    senses: Mutex<Vec<Sense>>,
    others: Mutex<Vec<Other>>,
    /// Who holds everything back by hand: (name, how many).
    holds: Mutex<Vec<&'static str>>,
    paused: AtomicBool,
    /// How often everything was paused.
    pauses: AtomicU64,
    on_battery: AtomicBool,
    now: Mutex<Conditions>,
    machine: Mutex<Option<(Instant, u32, bool, bool)>>,
    next: AtomicU64,
    running: AtomicBool,
    quit: AtomicBool,
    listener: Mutex<Option<Listener>>,
    told: Mutex<Option<Instant>>,
    recent: Mutex<Option<(Instant, Arc<Vec<Item>>)>>,
    /// For tests: instead of the sensors (heat, battery, low power).
    pretend: Mutex<Option<(u32, bool, bool)>>,
}
/// While it lives everything waits for this.
pub struct Hold(Weak<Background>, &'static str);
impl Drop for Hold {
    fn drop(&mut self) {
        if let Some(b) = self.0.upgrade() {
            let mut g = b.holds.lock();
            if let Some(i) = g.iter().position(|h| *h == self.1) {
                g.remove(i);
            }
            drop(g);
            b.sense()
        }
    }
}
/// How long what has ended stays in the list.
const DONE: Duration = Duration::from_secs(30);
const FAILED: Duration = Duration::from_secs(600);
impl Default for Background {
    fn default() -> Background {
        static N: AtomicU64 = AtomicU64::new(1);
        Background {
            id: N.fetch_add(1, Relaxed),
            pace: Arc::default(),
            tasks: Mutex::default(),
            sources: Mutex::default(),
            hands: Mutex::default(),
            senses: Mutex::default(),
            others: Mutex::default(),
            holds: Mutex::default(),
            paused: false.into(),
            pauses: 0.into(),
            on_battery: false.into(),
            now: Mutex::default(),
            machine: Mutex::default(),
            next: 1.into(),
            running: false.into(),
            quit: false.into(),
            listener: Mutex::default(),
            told: Mutex::default(),
            recent: Mutex::default(),
            pretend: Mutex::default(),
        }
    }
}
impl Background {
    /// Lines of work that has a list of its own (renders, conforming).
    pub fn source(&self, f: impl Fn() -> Vec<Item> + Send + Sync + 'static) {
        self.sources.lock().push(Box::new(f))
    }
    /// Who cancels and pauses those.
    pub fn hand(&self, f: impl Fn(&str, Option<bool>) -> bool + Send + Sync + 'static) {
        self.hands.lock().push(Box::new(f))
    }
    /// Who knows what the person is doing.
    pub fn sensor(&self, f: impl Fn(&mut Conditions) + Send + Sync + 'static) {
        self.senses.lock().push(Box::new(f))
    }
    /// Work with threads of its own; `poke` says that it has something to do.
    pub fn other(&self, class: Class, busy: impl Fn() -> bool + Send + Sync + 'static, go: impl Fn() + Send + Sync + 'static) {
        self.others.lock().push(Other { busy: Box::new(busy), go: Box::new(go), class })
    }
    /// Something has begun: work, or what it has to wait for.
    pub fn poke(self: &Arc<Self>) {
        if self.busy() {
            self.sense();
            self.watch();
        }
    }
    fn busy(&self) -> bool {
        self.tasks.lock().iter().any(|t| t.live()) || self.others.lock().iter().any(|o| (o.busy)())
    }
    /// Called when the list changes, at most ten times a second.
    pub fn listen(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.listener.lock() = Some(Arc::new(f))
    }
    fn changed(&self) {
        let mut t = self.told.lock();
        if t.is_some_and(|t| t.elapsed() < Duration::from_millis(100)) {
            return;
        }
        *t = Some(Instant::now());
        drop(t);
        *self.recent.lock() = None;
        let l = self.listener.lock().clone();
        if let Some(l) = l {
            l()
        }
    }
    /// Work begins: it is in the list until it has ended. `quiet`: it disappears when it is done.
    pub fn start(self: &Arc<Self>, class: Class, title: &str, quiet: bool) -> Task {
        self.add(class, title, quiet, false)
    }
    /// Work of a command; `hidden`: whoever started it shows it.
    pub fn begin(self: &Arc<Self>, class: Class, title: &str, hidden: bool) -> Task {
        self.add(class, title, hidden, hidden)
    }
    fn add(self: &Arc<Self>, class: Class, title: &str, quiet: bool, hidden: bool) -> Task {
        let t = Task(Arc::new(Inner {
            id: self.next.fetch_add(1, Relaxed),
            class,
            pace: self.pace.clone(),
            title: Mutex::new(title.into()),
            progress: AtomicU32::new((-1f32).to_bits()),
            note: Mutex::default(),
            cancel: false.into(),
            paused: false.into(),
            state: Mutex::new((State::Running, Instant::now())),
            began: Instant::now(),
            rested: Mutex::new(Instant::now()),
            idle: 0.into(),
            quiet,
            hidden,
            home: Arc::downgrade(self),
        }));
        self.tasks.lock().push(t.clone());
        // what begins is shown at once
        *self.recent.lock() = None;
        self.sense();
        self.watch();
        self.changed();
        t
    }
    /// Work on a thread of its own; a panic is a failure.
    pub fn spawn(self: &Arc<Self>, class: Class, title: &str, f: impl FnOnce(&Task) -> Result<()> + Send + 'static) -> Task {
        let t = self.start(class, title, false);
        let t2 = t.clone();
        sys::spawn("pounce.background", sys::Qos::Utility, move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pn_gpu::autorelease(|| f(&t2))));
            t2.finish(match r {
                Ok(r) => r.map_err(|e| format!("{e:#}")),
                Err(_) => Err("internal error".into()),
            })
        });
        t
    }
    /// Everything waits while what is returned lives (a recording).
    pub fn hold(self: &Arc<Self>, what: &'static str) -> Hold {
        self.holds.lock().push(what);
        self.sense();
        Hold(Arc::downgrade(self), what)
    }
    /// Everything that is in the list, renders too, and what comes into it meanwhile. (One render that the person lets go on goes on until it is said again.)
    pub fn pause_all(&self, on: bool) {
        self.pauses.fetch_add(on as u64, AcqRel);
        self.paused.store(on, Release);
        self.sense();
        self.changed()
    }
    pub fn all_paused(&self) -> bool {
        self.paused.load(Acquire)
    }
    /// Which pause of everything it is that lasts, from 1; 0: none.
    pub(crate) fn pause_number(&self) -> u64 {
        if self.all_paused() { self.pauses.load(Acquire) } else { 0 }
    }
    /// Kept pictures and proxies are made without a power supply too.
    pub fn set_on_battery(&self, on: bool) {
        self.on_battery.store(on, Release);
        self.sense()
    }
    pub fn conditions(&self) -> Conditions {
        *self.now.lock()
    }
    #[doc(hidden)]
    pub fn pretend(&self, machine: Option<(u32, bool, bool)>) {
        *self.pretend.lock() = machine;
        *self.machine.lock() = None;
        self.sense()
    }
    /// Looks at everything and sets the pace.
    pub fn sense(&self) {
        let mut s = Conditions {
            recording: !self.holds.lock().is_empty(),
            paused: self.all_paused(),
            on_battery: self.on_battery.load(Acquire),
            first: self.tasks.lock().iter().filter(|t| t.live() && !t.paused()).map(|t| t.class()).min(),
            ..Default::default()
        };
        self.senses.lock().iter().for_each(|f| f(&mut s));
        (s.heat, s.battery, s.low_power) = self.machine_now();
        for o in self.others.lock().iter().filter(|o| (o.busy)()) {
            s.first = Some(s.first.map_or(o.class, |f| f.min(o.class)))
        }
        let before = std::mem::replace(&mut *self.now.lock(), s);
        // who has nothing to do holds nobody back: nobody would look again and take it back
        let busy = self.busy();
        for c in Class::ALL {
            let p = if busy { policy(c, &s) } else { (Pace::Free, None) };
            self.pace.set(c, p);
            pace::set(self.id, c, p.0)
        }
        self.others.lock().iter().filter(|o| policy(o.class, &s).0 != Pace::Hold).for_each(|o| (o.go)());
        if before != s {
            self.changed()
        }
    }
    fn machine_now(&self) -> (u32, bool, bool) {
        if let Some(p) = *self.pretend.lock() {
            return p;
        }
        // no test depends on how warm this Mac is, or on its power supply (`pretend` says what it is to be)
        if cfg!(test) || pn_base::person::is_of_cargo() {
            return (0, false, false);
        }
        let mut g = self.machine.lock();
        if let Some((_, a, b, c)) = g.filter(|m| m.0.elapsed() < Duration::from_secs(2)) {
            return (a, b, c);
        }
        let (a, b, c) = (sys::thermal_pressure().unwrap_or(0), sys::on_battery(), sys::low_power());
        *g = Some((Instant::now(), a, b, c));
        (a, b, c)
    }
    /// A thread that looks four times a second, as long as there is something to do.
    fn watch(self: &Arc<Self>) {
        if self.running.swap(true, AcqRel) {
            return;
        }
        let me = Arc::downgrade(self);
        sys::spawn("pounce.pace", sys::Qos::Utility, move || {
            loop {
                let Some(b) = me.upgrade() else { break };
                if b.quit.load(Acquire) || !b.busy() {
                    b.running.store(false, Release);
                    // something that began meanwhile saw this thread running
                    if b.quit.load(Acquire) || !b.busy() || b.running.swap(true, AcqRel) {
                        // nobody is held up by what was true when the last one looked
                        b.release();
                        return;
                    }
                }
                b.sense();
                drop(b);
                std::thread::sleep(Duration::from_millis(250))
            }
        });
    }
    /// Nobody is held up by this any more.
    fn release(&self) {
        for c in Class::ALL {
            self.pace.set(c, (Pace::Free, None));
            pace::set(self.id, c, Pace::Free)
        }
    }
    /// Everything, newest first; what has ended stays for a while.
    pub fn list(&self) -> Vec<Item> {
        let s = self.conditions();
        let mut g = self.tasks.lock();
        g.retain(|t| match *t.0.state.lock() {
            (State::Running | State::Waiting, _) => true,
            (State::Failed, at) => at.elapsed() < FAILED,
            (_, at) => at.elapsed() < DONE,
        });
        let mut v: Vec<Item> = g
            .iter()
            .rev()
            .filter(|t| !t.0.hidden)
            .map(|t| t.item(policy(t.class(), &s).1.filter(|_| policy(t.class(), &s).0 == Pace::Hold)))
            .collect();
        drop(g);
        self.sources.lock().iter().for_each(|f| v.extend(f()));
        v
    }
    /// The list as it was a moment ago: for whoever looks at it in every frame.
    pub fn glance(&self) -> Arc<Vec<Item>> {
        let mut g = self.recent.lock();
        if let Some((_, l)) = g.as_ref().filter(|x| x.0.elapsed() < Duration::from_millis(120)) {
            return l.clone();
        }
        let l = Arc::new(self.list());
        *g = Some((Instant::now(), l.clone()));
        l
    }
    /// Work that is going on.
    pub fn live(&self) -> usize {
        self.list().iter().filter(|i| i.state.live()).count()
    }
    pub fn cancel(&self, id: &str) -> Result<()> {
        self.act(id, None)
    }
    pub fn pause(&self, id: &str, on: bool) -> Result<()> {
        self.act(id, Some(on))
    }
    fn act(&self, id: &str, pause: Option<bool>) -> Result<()> {
        let mine = id.strip_prefix("task:").unwrap_or(id).parse::<u64>().ok();
        let t = self.tasks.lock().iter().find(|t| Some(t.id()) == mine && t.live()).cloned();
        match (t, pause) {
            (Some(t), None) => t.cancel(),
            (Some(t), Some(on)) => {
                t.pause(on);
                ensure!(on || !self.all_paused(), "everything in the background is paused, {id} too: op=resume with all=true lets it go on")
            }
            (None, _) => ensure!(self.hands.lock().iter().any(|h| h(id, pause)), "nothing like '{id}' is going on; op=list says what is"),
        }
        self.sense();
        self.changed();
        Ok(())
    }
    /// A finished line goes.
    pub fn dismiss(&self, id: &str) {
        self.tasks.lock().retain(|t| format!("task:{}", t.id()) != id || t.live());
        self.changed()
    }
    /// The process is ending.
    pub fn shutdown(&self) {
        self.quit.store(true, Release);
        self.tasks.lock().iter().for_each(|t| t.0.cancel.store(true, Relaxed));
    }
}

/// Work of an engine that has lists of its own: renders.
pub(crate) fn connect(e: &Arc<crate::Engine>) {
    let of = || Arc::downgrade(e);
    let w = of();
    e.background.sensor(move |s| {
        if let Some(e) = w.upgrade() {
            s.playing |= e.playback.is_playing() || e.source.is_playing();
            s.recording |= e.recording();
            s.rendering |= e.exporter.current().is_some_and(|j| !j.background)
        }
    });
    let (a, b) = (of(), of());
    e.background.other(
        Class::Proxies,
        move || a.upgrade().is_some_and(|e| e.exporter.list().iter().any(|j| j.background && j.live())),
        move || {
            if let Some(e) = b.upgrade() {
                e.exporter.kick()
            }
        },
    );
    // proxies go as fast as this engine lets them, whoever asked for them
    let w = of();
    e.exporter.set_pace(e.background.pace.clone(), move || {
        if let Some(e) = w.upgrade() {
            e.background.poke()
        }
    });
    // renders of the queue (exports, transcodes) wait while a person plays or records, between two frames
    let w = of();
    e.exporter.set_front(move || {
        let e = w.upgrade()?;
        if e.recording() {
            Some(Why::Recording)
        } else {
            (e.playback.is_playing() || e.source.is_playing()).then_some(Why::Playing)
        }
    });
    // and while everything is paused
    let w = of();
    e.exporter.set_paused(move || w.upgrade().map_or(0, |e| e.background.pause_number()));
    let w = of();
    e.background.source(move || w.upgrade().map_or_else(Vec::new, |e| e.exporter.list().iter().filter(|j| j.live()).map(job).collect()));
    e.background.other(Class::Sound, || !pn_media::conforming().is_empty(), || {});
    e.background.source(|| {
        let v = pn_media::conforming();
        let line = |(p, f): &(std::path::PathBuf, f32)| Item {
            id: format!("sound:{}", file_name(&p.to_string_lossy())),
            class: Some(Class::Sound),
            title: file_name(&p.to_string_lossy()).into(),
            state: State::Running,
            why: None,
            progress: Some(*f),
            note: String::new(),
            elapsed: 0.0,
            eta: None,
            can_cancel: false,
            can_pause: false,
        };
        v.iter().map(line).collect()
    });
    let w = of();
    e.background.hand(move |id, pause| {
        let (Some(e), Some(n)) = (w.upgrade(), id.strip_prefix("job:").and_then(|n| n.parse::<Id>().ok())) else { return false };
        match pause {
            None => e.exporter.cancel(n),
            Some(on) => e.exporter.pause(n, on),
        }
    });
}
fn job(j: &crate::export::JobStatus) -> Item {
    let waits = j.paused || j.held.is_some() || j.state == pn_model::JobState::Queued;
    Item {
        id: format!("job:{}", j.id),
        class: j.background.then_some(Class::Proxies),
        title: j.name.clone(),
        state: if waits { State::Waiting } else { State::Running },
        why: if j.paused { Some(Why::Paused) } else { j.held },
        progress: Some(j.progress),
        note: if j.fps > 0.0 { format!("{:.0} fps", j.fps) } else { String::new() },
        elapsed: j.elapsed,
        eta: (j.eta > 0.0).then_some(j.eta),
        can_cancel: true,
        can_pause: true,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn who_may_work() {
        use Class::*;
        let of = |s: &Conditions| Class::ALL.map(|c| policy(c, s));
        let free = (Pace::Free, None);
        let calm = Conditions::default();
        assert_eq!(of(&calm), [free; 4]);
        let hold = |w| (Pace::Hold, Some(w));
        let gentle = |w| (Pace::Gentle, Some(w));
        // a person who plays or records has the machine
        assert_eq!(
            of(&Conditions { playing: true, ..calm }),
            [gentle(Why::Playing), hold(Why::Playing), hold(Why::Playing), hold(Why::Playing)]
        );
        assert_eq!(of(&Conditions { recording: true, playing: true, ..calm })[1], hold(Why::Recording));
        // heat
        assert_eq!(of(&Conditions { heat: 1, ..calm }), [free, free, gentle(Why::Hot), gentle(Why::Hot)]);
        assert_eq!(of(&Conditions { heat: 2, ..calm }), [gentle(Why::Hot), gentle(Why::Hot), hold(Why::Hot), hold(Why::Hot)]);
        assert_eq!(of(&Conditions { heat: 4, ..calm })[1], hold(Why::Hot));
        // energy: what somebody asked for goes on
        assert_eq!(of(&Conditions { battery: true, ..calm }), [free, free, hold(Why::Battery), hold(Why::Battery)]);
        assert_eq!(of(&Conditions { battery: true, on_battery: true, ..calm }), [free; 4]);
        assert_eq!(of(&Conditions { low_power: true, on_battery: true, ..calm })[3], hold(Why::LowPower));
        // what somebody waits for goes first
        assert_eq!(of(&Conditions { first: Some(Analysis), ..calm }), [free, free, hold(Why::Other), hold(Why::Other)]);
        assert_eq!(of(&Conditions { first: Some(Proxies), ..calm }), [free, free, free, hold(Why::Other)]);
        assert_eq!(of(&Conditions { first: Some(Sound), ..calm }), [free; 4]);
        assert_eq!(of(&Conditions { rendering: true, ..calm }), [free, free, free, hold(Why::Rendering)]);
        // by hand: all but the sound that is being played
        assert_eq!(of(&Conditions { paused: true, ..calm })[1..], [hold(Why::Paused); 3]);
    }
    /// The pace is one for the process, so one test looks at all of it.
    #[test]
    fn one_list() {
        let b = Arc::new(Background::default());
        b.pretend(Some((0, false, false)));
        let until = |what: &str, f: &dyn Fn() -> bool| {
            let t = Instant::now();
            while !f() {
                assert!(t.elapsed() < Duration::from_secs(20), "{what}: {:?}", b.list());
                std::thread::sleep(Duration::from_millis(5))
            }
        };
        let n = Arc::new(AtomicU64::new(0));
        let count = n.clone();
        let t = b.spawn(Class::Proxies, "Proxy", move |t| {
            while t.breathe() {
                count.fetch_add(1, Relaxed);
                t.progress(0.5, "a.mov");
                std::thread::sleep(Duration::from_millis(2))
            }
            Ok(())
        });
        until("it runs", &|| n.load(Relaxed) > 3);
        let i = b.list().remove(0);
        assert_eq!((i.state, i.progress, i.note.as_str(), i.why), (State::Running, Some(0.5), "a.mov", None));
        let stands = |n: &AtomicU64| {
            std::thread::sleep(Duration::from_millis(60));
            let a = n.load(Relaxed);
            std::thread::sleep(Duration::from_millis(60));
            a == n.load(Relaxed)
        };
        // recording
        let h = b.hold("recording");
        assert!(stands(&n));
        assert_eq!((b.list()[0].state, b.list()[0].why), (State::Waiting, Some(Why::Recording)));
        drop(h);
        let at = n.load(Relaxed);
        until("it goes on", &|| n.load(Relaxed) > at);
        // heat and battery
        for m in [(3, false, false), (0, true, false), (0, false, true)] {
            b.pretend(Some(m));
            assert!(stands(&n), "{m:?}");
        }
        b.pretend(Some((0, false, false)));
        // something that is wanted more
        let a = b.start(Class::Analysis, "Scenes", true);
        assert!(stands(&n));
        assert_eq!(b.list().iter().find(|i| i.title == "Proxy").unwrap().why, Some(Why::Other));
        a.finish(Ok(()));
        assert!(!b.list().iter().any(|i| i.title == "Scenes"), "quiet work leaves no line");
        let at = n.load(Relaxed);
        until("it goes on", &|| n.load(Relaxed) > at);
        // by hand
        b.pause(&format!("task:{}", t.id()), true).unwrap();
        assert!(stands(&n));
        assert_eq!(b.list()[0].why, Some(Why::Paused));
        b.pause(&format!("task:{}", t.id()), false).unwrap();
        b.pause_all(true);
        assert!(stands(&n));
        // what waits can be cancelled
        b.cancel(&format!("task:{}", t.id())).unwrap();
        until("it ends", &|| t.state() == State::Cancelled);
        b.pause_all(false);
        assert!(b.cancel("task:999").is_err());
        let f = b.spawn(Class::Analysis, "Break", |_| panic!("no"));
        until("it fails", &|| f.state() == State::Failed);
        assert_eq!(b.list()[0].note, "internal error");
        b.dismiss(&format!("task:{}", f.id()));
        assert!(!b.list().iter().any(|i| i.title == "Break"));
        // on a hot machine work of small pieces leaves two thirds of the time to others: not less, and not all of it
        b.pretend(Some((2, false, false)));
        let t = b.start(Class::Analysis, "Track", true);
        let ratios: Vec<f64> = (0..6)
            .map(|_| {
                let (before, mut work) = (t.0.idle.load(Relaxed), Duration::ZERO);
                for _ in 0..40 {
                    let w = Instant::now();
                    std::thread::sleep(Duration::from_millis(4));
                    work += w.elapsed();
                    assert!(t.go_on(&|| panic!("a rest looks at its own flag")));
                }
                (t.0.idle.load(Relaxed) - before) as f64 / (work.as_secs_f64() * 1000.0)
            })
            .collect();
        // what a person waits for rests nowhere on the same hot machine, also when it is hotter; what is recorded holds it, and nothing else
        for heat in [2, 3] {
            b.pretend(Some((heat, false, false)));
            let p = b.begin(Class::Analysis, "Auto", true);
            let t0 = Instant::now();
            for _ in 0..20 {
                std::thread::sleep(Duration::from_millis(4));
                assert!(p.while_played(&|| false));
            }
            assert!(p.0.idle.load(Relaxed) < 20 && t0.elapsed() < Duration::from_millis(400), "heat {heat}: idle {} ms of {:?}", p.0.idle.load(Relaxed), t0.elapsed());
            let h = b.hold("recording");
            let q = p.clone();
            let held = std::thread::spawn(move || { let t = Instant::now(); q.while_played(&|| false); t.elapsed() });
            std::thread::sleep(Duration::from_millis(150));
            drop(h);
            assert!(held.join().unwrap() >= Duration::from_millis(120), "heat {heat}: it went on while something was recorded");
            p.finish(Ok(()));
        }
        b.pretend(Some((2, false, false)));
        // what is held, for as long as that takes, asks whoever wanted it
        b.pretend(Some((3, false, false)));
        let asked = AtomicU64::new(0);
        std::thread::sleep(SMALL);
        assert!(t.go_on(&|| asked.fetch_add(1, Relaxed) >= 2), "it was not cancelled by itself");
        assert_eq!(asked.load(Relaxed), 3);
        t.finish(Ok(()));
        b.pretend(Some((0, false, false)));
        // others use this machine as well: a rest may take longer than it was meant to, never less
        let least = ratios.iter().copied().fold(f64::MAX, f64::min);
        assert!((1.2..4.5).contains(&least), "{ratios:?}");
        until("the watch ends", &|| !b.running.load(Acquire));
        assert_eq!(Class::ALL.map(pace::get), [Pace::Free; 4]);
    }
    #[test]
    fn the_machine_says_how_it_is() {
        // whatever it is, it is an answer
        let _ = (sys::thermal_pressure(), sys::on_battery(), sys::low_power());
        assert!(sys::thermal_pressure().is_none_or(|v| v < 10));
    }
}
