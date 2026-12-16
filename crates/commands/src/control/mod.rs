//! Control surfaces: MIDI, HID and OSC. A control moves what a person would move, through the same commands: one undo step per gesture, and what changes, by
//! whatever hand, is seen on the device. Which control does what is the person's (`map`), and no device is opened before the person has allowed it (`doors`).
pub mod hui;
pub mod keys;
pub mod map;
pub mod mcu;
pub mod midi;
pub mod osc;

use crate::activity::Activity;
use crate::doors::Door;
use crate::*;
use map::{Binding, Chosen, File, Mode, Spot};
use midi::In;
use pn_audio::device::midi as ports;
use std::collections::{BTreeMap, VecDeque};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Where the answer to a line of the transport goes.
pub struct Reply(pub std::sync::mpsc::Sender<String>);
pub enum Raw {
    Came,
    Gone,
    Refused,
    /// An HID device that the person has to be asked about: what the answer is kept under.
    Asks(String),
    Midi(Vec<u8>),
    Hid(sys::hid::Moved),
    Osc(osc::Message, Option<SocketAddr>),
    Line(String, Reply),
}
/// Something a device did.
pub struct Event {
    /// "midi:X-Touch", "hid:ShuttleXpress", "osc", "transport".
    pub device: String,
    pub raw: Raw,
    at: Instant,
}
impl Event {
    pub fn now(device: &str, raw: Raw) -> Event {
        Event { device: device.into(), raw, at: Instant::now() }
    }
}
/// Where what is shown on a device goes.
pub trait Out: Send + Sync {
    fn midi(&self, device: &str, bytes: &[u8]);
    fn osc(&self, to: SocketAddr, m: &osc::Message);
    fn peers(&self) -> Vec<SocketAddr> {
        vec![]
    }
}
/// One parameter of a gesture.
#[derive(Clone, Debug, PartialEq)]
pub struct Move {
    pub target: String,
    pub values: serde_json::Map<String, Value>,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Begin,
    Change,
    End,
}
/// The hand that does what a control says. The window has one that does it as its own controls do; this one is for a session without a window.
pub trait Hand {
    fn chosen(&self, app: &App) -> Chosen {
        under_playhead(app)
    }
    /// The page that is shown.
    fn page(&self) -> String {
        String::new()
    }
    /// All of a gesture, as far as it went; `fresh` came now.
    fn moved(&mut self, app: &App, phase: Phase, label: &str, all: &[Move], fresh: &[Move]) -> Result<()>;
    fn call(&mut self, app: &App, by: &str, tool: &str, args: Value) -> Result<()>;
    /// A command of the interface.
    fn verb(&mut self, _app: &App, _by: &str, id: &str) -> Result<()> {
        bail!("{id} is a command of the interface, which is not open")
    }
    fn said(&mut self, _: &str) {}
}
fn under_playhead(app: &App) -> Chosen {
    let Ok(seq) = active(app) else { return Chosen::default() };
    let chosen = app.selection().into_iter().find(|i| seq.clip(*i).is_some());
    let t = app.playhead(&seq);
    let clip = chosen.or_else(|| seq.video.iter().rev().find_map(|x| x.clips.iter().find(|c| c.contains(t)).map(|c| c.id)));
    let node = clip.and_then(|c| seq.clip(c)).and_then(|c| c.grade.as_ref().and_then(|g| g.nodes.first()).map(|n| (c.id, n.id)));
    Chosen { clip, node, bank: 0 }
}
pub struct Bare;
impl Hand for Bare {
    fn moved(&mut self, app: &App, phase: Phase, label: &str, all: &[Move], _: &[Move]) -> Result<()> {
        let doc = &app.engine.doc;
        match phase {
            Phase::Begin => doc.gesture_begin(label),
            Phase::End => {
                doc.gesture_commit();
                return Ok(());
            }
            Phase::Change => {}
        }
        app.gesture_call(&Ctx { actor: "person", ..Ctx::none() }, "batch", steps(all)).map(drop)
    }
    fn call(&mut self, app: &App, by: &str, tool: &str, args: Value) -> Result<()> {
        app.call(&Ctx { actor: by, ..Ctx::none() }, tool, args).map(drop)
    }
}
/// The parameters of a gesture as one call.
pub fn steps(all: &[Move]) -> Value {
    json!({"ops": all.iter().map(|m| json!({"tool": "param_set", "args": {"target": m.target, "values": m.values, "at": "playhead"}})).collect::<Vec<_>>()})
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Protocol {
    #[default]
    Plain,
    Mcu,
    Hui,
}
impl Protocol {
    pub fn parse(s: &str) -> Result<Protocol> {
        Ok(match s {
            "mcu" => Protocol::Mcu,
            "hui" => Protocol::Hui,
            "midi" | "plain" => Protocol::Plain,
            _ => bail!("protocol: mcu, hui or midi, not '{s}'"),
        })
    }
    fn id(self) -> &'static str {
        ["midi", "mcu", "hui"][self as usize]
    }
}
#[derive(Default)]
struct Device {
    there: bool,
    problem: String,
    /// It waits for the person's answer, or was refused: what that is kept under.
    key: String,
    protocol: Protocol,
    parser: midi::Parser,
    hui: hui::Reader,
    /// What it shows, by place.
    shown: BTreeMap<String, Vec<u8>>,
    /// Faders that are held.
    held: std::collections::BTreeSet<String>,
    counters: BTreeMap<String, i64>,
    pinged: Option<Instant>,
}
/// What somebody asked to learn.
#[derive(Clone, Debug)]
struct Learn {
    binding: Binding,
    profile: String,
    page: String,
    until: Instant,
    /// From OSC, and not from a desk: a datagram, which any program can send, takes nothing that a desk is taught, nor the other way round.
    osc: bool,
    /// Addresses that came when it was asked for, and when they came last: what goes on without a rest comes by itself, and is not what somebody moves.
    noise: BTreeMap<String, Instant>,
}
impl Learn {
    fn takes(&mut self, osc: bool, control: &str) -> bool {
        self.osc == osc && self.noise.get_mut(control).is_none_or(|t| std::mem::replace(t, Instant::now()).elapsed() >= NOISE)
    }
}
/// What comes again within this time comes without a rest.
const NOISE: Duration = Duration::from_millis(1500);
struct Gesture {
    label: String,
    /// By target and parameter: the value as it is set.
    all: BTreeMap<(String, String), (Spot, f64)>,
    last: Instant,
}
#[derive(Default)]
struct Inner {
    file: Option<File>,
    problem: String,
    devices: BTreeMap<String, Device>,
    learn: Option<Learn>,
    learnt: Option<Binding>,
    /// Addresses of OSC that came lately, and when.
    heard: VecDeque<(String, Instant)>,
    bank: usize,
    gesture: Option<Gesture>,
    /// Values that a device set a moment ago: nothing is sent back to the control meanwhile.
    touched: BTreeMap<String, Instant>,
    /// Controls that meet their value (`pickup`).
    met: BTreeMap<String, bool>,
    last_at: BTreeMap<String, f64>,
    /// Controls that move their value as long as they are held off the middle.
    rates: BTreeMap<String, (Binding, f64, Instant)>,
    on: BTreeMap<String, bool>,
    seen: VecDeque<Value>,
    unknown: VecDeque<String>,
    osc_shown: BTreeMap<(SocketAddr, String), f64>,
    shuttle: f64,
    last_shown: Option<(u64, Time, bool, usize, String, Instant)>,
    /// HID devices that nobody has asked the person about yet.
    asks: Vec<String>,
}
#[derive(Default)]
struct Live {
    midi: Option<Arc<ports::Midi>>,
    hid: Option<sys::hid::Hid>,
    osc: Option<osc::Osc>,
    problem: BTreeMap<&'static str, String>,
    place: Option<osc::Place>,
}
#[derive(Default)]
pub struct Surfaces {
    queue: Arc<Queue>,
    m: Mutex<Inner>,
    live: Mutex<Live>,
    out: RwLock<Option<Arc<dyn Out>>>,
    /// A gesture is open.
    moving: AtomicBool,
    frames: AtomicU64,
    /// The keymap of the window, while there is one (`set_keymap`).
    keymap: RwLock<Option<Arc<keys::Keymap>>>,
    /// Counts what is kept as it changes: whoever shows it looks again.
    changed: AtomicU64,
}
#[derive(Default)]
struct Queue {
    v: Mutex<VecDeque<Event>>,
    any: AtomicBool,
    wake: RwLock<Option<Box<dyn Fn() + Send + Sync>>>,
}
impl Queue {
    fn put(&self, e: Event) {
        let mut v = self.v.lock();
        // (nobody looks: the oldest go)
        if v.len() >= 4096 {
            v.pop_front();
        }
        v.push_back(e);
        self.any.store(true, Ordering::Release);
        drop(v);
        if let Some(w) = &*self.wake.read() {
            w()
        }
    }
}
const CLOSED: &str = "it stays closed until the person at this Mac has said yes to it (Settings > Control surfaces)";
/// A gesture is over so long after its last movement, when nothing is held.
const REST: Duration = Duration::from_millis(400);
/// So long what a device set is not sent back to the control that set it.
const ECHO: Duration = Duration::from_millis(250);
/// Addresses of OSC that need no mapping begin so (`known_address`); what the controls of a desk are called that need none (`built_in`).
const KNOWN: &str = "osc:/pounce/";
/// What is answered, and never asked: with an error, with the time code.
const ERROR: &str = "/pounce/error";
const TIMECODE: &str = "/pounce/timecode";
const BUILT_IN: [&str; 23] = ["fader", "knob", "knob_press", "mute", "solo", "select", "rec", "wheel", "bank", "channel", "play", "stop", "rewind", "forward", "to_start", "to_end", "record", "cycle", "undo", "save", "marker", "auto", "touch"];
impl Surfaces {
    /// Something came: whoever draws the window looks.
    pub fn set_waker(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.queue.wake.write() = Some(Box::new(f))
    }
    /// What a device did, as if it had come from it.
    pub fn feed(&self, e: Event) {
        self.queue.put(e)
    }
    /// Where what is shown goes (tests; the ports of this Mac otherwise).
    pub fn show_on(&self, o: Option<Arc<dyn Out>>) {
        self.frames.store(o.is_some() as u64, Ordering::Release);
        *self.out.write() = o
    }
    /// Nothing to do: nothing came, nothing moves, no device is there.
    pub fn idle(&self) -> bool {
        !self.queue.any.load(Ordering::Acquire) && !self.moving.load(Ordering::Acquire) && self.frames.load(Ordering::Acquire) == 0
    }
    /// A gesture goes on, or a control is held: look again soon.
    pub fn busy(&self) -> bool {
        self.moving.load(Ordering::Acquire) || !self.m.lock().rates.is_empty()
    }
    /// Whoever does something else now does it after the gesture, not within it.
    pub fn settle(&self, app: &App, hand: &mut dyn Hand) {
        if self.moving.load(Ordering::Acquire) {
            let g = self.m.lock().gesture.take();
            self.end(app, hand, g)
        }
    }
    fn end(&self, app: &App, hand: &mut dyn Hand, g: Option<Gesture>) {
        self.moving.store(false, Ordering::Release);
        if let Some(g) = g {
            let all = moves(&g);
            let _ = hand.moved(app, Phase::End, &g.label, &all, &[]);
        }
    }
    /// The ports follow what is allowed. `wanted` limits the MIDI and HID devices by name. Where no device of the person is opened (`pn_base::person::devices`:
    /// tests, whatever Cargo starts) nothing listens but to virtual MIDI devices that the program named itself.
    pub fn follow(&self, app: &App, place: &osc::Place, wanted: fn(&str) -> bool) {
        let (surfaces, osc_on) = (app.doors.open(Door::Surfaces), app.doors.open(Door::Osc));
        // (devices of the network that somebody has named before stay in the settings, and send nothing here)
        let here = osc::Place { port: place.port, ..Default::default() };
        let place = if doors::network() { place } else { &here };
        let mut l = self.live.lock();
        if !surfaces {
            (l.midi, l.hid) = (None, None);
            l.problem.remove("midi");
            let mut m = self.m.lock();
            m.devices.clear();
            m.learn = None
        } else {
            if l.midi.is_none() && ports::may_listen() {
                let q = self.queue.clone();
                let engine = app.engine.clone();
                let mtc = engine.chase.midi_in();
                l.midi = ports::Midi::listen(wanted, move |n| {
                    // time code and the keys of the sampler are read as they come, in time, before anything else
                    if let ports::News::Bytes(d, b) = &n {
                        let host = pn_audio::device::host_time_ns();
                        if mtc.bytes(d, b, host) | engine.foley.bytes(d, b, host) {
                            return;
                        }
                    }
                    q.put(match n {
                        ports::News::Came(d) => Event::now(&format!("midi:{d}"), Raw::Came),
                        ports::News::Gone(d) => Event::now(&format!("midi:{d}"), Raw::Gone),
                        ports::News::Bytes(d, b) => Event::now(&format!("midi:{d}"), Raw::Midi(b)),
                    })
                })
                .map(Arc::new);
                if l.midi.is_none() {
                    l.problem.insert("midi", "MIDI of this Mac does not answer".into());
                }
            }
            if l.hid.is_none() {
                let q = self.queue.clone();
                // what the person has said of each of them, as it is when the device comes
                let may = move |s: &sys::hid::Seen| match File::load().map(|f| f.hid.get(&s.key()).copied()) {
                    _ if !wanted(&s.name()) => sys::hid::May::Never,
                    Ok(Some(true)) => sys::hid::May::Open,
                    Ok(None) => sys::hid::May::Ask,
                    _ => sys::hid::May::Wait,
                };
                l.hid = sys::hid::Hid::listen(may, move |n| {
                    q.put(match n {
                        sys::hid::News::Came(d) => Event::now(&format!("hid:{d}"), Raw::Came),
                        sys::hid::News::Gone(d) => Event::now(&format!("hid:{d}"), Raw::Gone),
                        sys::hid::News::Refused(d) => Event::now(&format!("hid:{d}"), Raw::Refused),
                        sys::hid::News::Asks(s) => Event::now(&format!("hid:{}", s.name()), Raw::Asks(s.key())),
                        sys::hid::News::Moved(m) => Event::now(&format!("hid:{}", m.device), Raw::Hid(m)),
                    })
                })
            }
        }
        if !osc_on || l.place.as_ref().is_some_and(|p| p != place) {
            l.osc = None;
            l.place = None;
            l.problem.remove("osc");
        }
        if osc_on && l.osc.is_none() {
            let q = self.queue.clone();
            match osc::Osc::listen(place.clone(), Some("Pounce"), move |e| q.put(e)) {
                Ok(o) => {
                    l.osc = Some(o);
                    l.problem.remove("osc");
                }
                Err(e) => {
                    l.problem.insert("osc", format!("{e:#}"));
                }
            }
            l.place = Some(place.clone())
        }
        self.frames.store((l.midi.is_some() || l.osc.is_some() || self.out.read().is_some()) as u64, Ordering::Release);
        drop(l);
        self.tell(app);
    }
    /// What the window says of it.
    fn tell(&self, app: &App) {
        let l = self.live.lock();
        let m = self.m.lock();
        let there: Vec<&str> = m.devices.iter().filter(|d| d.1.there).filter_map(|d| d.0.split_once(':').map(|x| x.1)).collect();
        let mut words = there.join(", ");
        if let Some(p) = l.problem.get("midi") {
            words = p.clone()
        }
        let osc = match (&l.osc, l.problem.get("osc")) {
            (_, Some(p)) => p.clone(),
            (Some(o), None) if l.place.as_ref().is_some_and(|p| !p.hosts.is_empty()) => format!("port {}, {} hosts", o.port(), l.place.as_ref().map_or(0, |p| p.hosts.len())),
            (Some(o), None) => format!("port {}", o.port()),
            _ => String::new(),
        };
        drop((l, m));
        if app.doors.open(Door::Surfaces) {
            app.doors.tell(Door::Surfaces, &words)
        }
        if app.doors.open(Door::Osc) {
            app.doors.tell(Door::Osc, &osc)
        }
    }
    fn file<'a>(&self, m: &'a mut Inner) -> &'a mut File {
        if m.file.is_none() {
            self.changed.fetch_add(1, Ordering::AcqRel);
            m.file = Some(File::load().unwrap_or_else(|e| {
                m.problem = format!("{e:#}");
                File::default()
            }))
        }
        m.file.get_or_insert_with(File::default)
    }
    /// Changes what is kept. A file that cannot be read is not written over.
    pub fn change<R>(&self, f: impl FnOnce(&mut File) -> Result<R>) -> Result<R> {
        let mut x = File::load()?;
        let r = f(&mut x)?;
        x.store()?;
        let mut m = self.m.lock();
        for (n, d) in m.devices.iter_mut() {
            let p = n.strip_prefix("midi:").and_then(|n| x.protocols.get(n)).and_then(|p| Protocol::parse(p).ok()).unwrap_or_default();
            if d.protocol != p {
                d.protocol = p;
                d.shown.clear()
            }
        }
        // (what is held at this moment goes on only while it is there)
        m.rates.retain(|_, r| x.profiles.iter().any(|p| p.bindings.contains(&r.0)));
        (m.file, m.problem) = (Some(x), String::new());
        m.last_shown = None;
        self.changed.fetch_add(1, Ordering::AcqRel);
        Ok(r)
    }
    /// How often what is kept has changed here: the keys of a page are looked at again when it does.
    pub fn changes(&self) -> u64 {
        self.changed.load(Ordering::Acquire)
    }
    /// The keys that profiles have on a page (`keys::on`).
    pub fn keys_on(&self, page: &str) -> Vec<keys::On> {
        let mut m = self.m.lock();
        keys::on(self.file(&mut m), page)
    }
    /// The keymap of the window, as it is now: what a key is mapped over is said by it.
    pub fn set_keymap(&self, k: keys::Keymap) {
        let mut w = self.keymap.write();
        if w.as_deref() != Some(&k) {
            *w = Some(Arc::new(k))
        }
    }
    /// The keymap that the window has, or (without one) that the settings say; an error where neither is known.
    pub fn keymap(&self, app: &App) -> Result<Arc<keys::Keymap>> {
        if let Some(k) = self.keymap.read().clone() {
            return Ok(k);
        }
        let unknown = "which keys the commands have is known only where the application runs";
        let h = app.prefs.read().clone().context(unknown)?;
        let o = h.keymap(&json!({"op": "get"}))?;
        let mut k = keys::Keymap::new();
        for c in o["commands"].as_array().context(unknown)? {
            let s = |n: &str| c[n].as_str().unwrap_or("").to_string();
            for key in c["keys"].as_array().into_iter().flatten().filter_map(Value::as_str).filter_map(|k| keys::written(k).ok()) {
                k.entry(key).or_insert_with(|| keys::Has { id: s("id"), en: s("name"), zh: s("name_zh") });
            }
        }
        Ok(Arc::new(k))
    }
    pub fn kept(&self) -> Result<File> {
        File::load()
    }
    /// The next control that is moved gets this binding: of a desk, or (`osc`) an address of OSC.
    pub fn learn(&self, binding: Binding, profile: &str, page: &str, time: Duration, osc: bool) {
        let mut m = self.m.lock();
        let noise = m.heard.iter().filter(|h| h.1.elapsed() < NOISE).cloned().collect();
        m.learn = Some(Learn { binding, profile: profile.into(), page: page.into(), until: Instant::now() + time, osc, noise });
        m.learnt = None
    }
    /// Something is taught at this moment: by OSC (true), or by a desk.
    pub fn learns_osc(&self) -> Option<bool> {
        self.m.lock().learn.as_ref().filter(|l| l.until > Instant::now()).map(|l| l.osc)
    }
    pub fn forget_learn(&self) -> bool {
        self.m.lock().learn.take().is_some()
    }
    pub fn learning(&self) -> bool {
        self.m.lock().learn.as_ref().is_some_and(|l| l.until > Instant::now())
    }
    /// The person learns a control in the window: the next key that is pressed there is one too, as a control of a desk or an address of OSC is. (What an
    /// agent or a script learns takes no key of the person's hand.)
    pub fn learns_keys(&self) -> bool {
        self.m.lock().learn.as_ref().is_some_and(|l| l.until > Instant::now() && l.binding.by_hand())
    }
    /// What was learnt last.
    pub fn learnt(&self) -> Option<Binding> {
        self.m.lock().learnt.clone()
    }
    pub fn state(&self) -> Value {
        let l = self.live.lock();
        let mut m = self.m.lock();
        self.file(&mut m);
        let devices: Vec<Value> = m
            .devices
            .iter()
            .map(|(n, d)| {
                let mut o = json!({"device": n, "there": d.there});
                if n.starts_with("midi:") {
                    o["protocol"] = json!(d.protocol.id())
                }
                if !d.problem.is_empty() {
                    o["problem"] = json!(d.problem)
                }
                if !d.key.is_empty() {
                    o["closed"] = json!(true)
                }
                o
            })
            .collect();
        let mut o = json!({"devices": devices, "moved": m.seen, "unknown_addresses": m.unknown, "bank": m.bank + 1, "learning": m.learn.as_ref().is_some_and(|l| l.until > Instant::now())});
        if let Some(b) = &m.learnt {
            o["learnt"] = json!(b)
        }
        if let Some(x) = &l.osc {
            o["osc"] = json!({"port": x.port(), "address": x.address().map(|a| a.to_string()), "transport": x.port(), "peers": x.peers().iter().map(|p| p.to_string()).collect::<Vec<_>>(), "refused_senders": x.strangers()})
        }
        let problems: Vec<&String> = l.problem.values().chain(Some(&m.problem).filter(|p| !p.is_empty())).collect();
        if !problems.is_empty() {
            o["problems"] = json!(problems)
        }
        o
    }
    /// Hosts of the network may send.
    pub fn on_network(&self) -> bool {
        self.live.lock().place.as_ref().is_some_and(|p| !p.hosts.is_empty())
    }
    /// HID devices that the person is to be asked about, by the names that they give themselves: each is told once.
    pub fn take_asks(&self) -> Vec<String> {
        std::mem::take(&mut self.m.lock().asks)
    }
    /// The person's answer about an HID device: opened now, whenever it comes, or not.
    pub fn allow(&self, device: &str, yes: bool) -> Result<String> {
        let name = if device.starts_with("hid:") { device.to_string() } else { format!("hid:{device}") };
        let key = self.m.lock().devices.get(&name).map(|d| d.key.clone()).filter(|k| !k.is_empty());
        let known = || self.kept().ok()?.hid.into_keys().find(|k| k.split_once(' ').is_some_and(|k| format!("hid:{}", k.1) == name));
        let key = key.or_else(known).with_context(|| format!("there is no device '{device}' to say that of; device(op=list) shows them"))?;
        self.change(|f| {
            f.hid.insert(key, yes);
            Ok(())
        })?;
        self.m.lock().asks.retain(|a| *a != name);
        self.live.lock().hid.iter().for_each(|h| h.again());
        Ok(name)
    }
    /// What an agent has put on controls goes with it.
    pub fn forget(&self, agent: &str) -> Result<()> {
        let by = |w: &str| w.strip_prefix("agent:").is_some_and(|w| activity::each(w).any(|w| w == agent));
        let its = |b: &Binding| by(&b.by);
        {
            // (what it wanted to teach, and what it would be: the next control that is moved is nobody's)
            let mut m = self.m.lock();
            m.learn = m.learn.take().filter(|l| !its(&l.binding));
            m.learnt = m.learnt.take().filter(|b| !its(b));
        }
        let f = self.kept()?;
        if !f.profiles.iter().any(|p| p.bindings.iter().any(its)) && !f.protocols_by.values().any(|w| by(w)) {
            return Ok(());
        }
        self.change(|f| {
            f.profiles.iter_mut().for_each(|p| p.bindings.retain(|b| !its(b)));
            let said: Vec<String> = f.protocols_by.iter().filter(|x| by(x.1)).map(|x| x.0.clone()).collect();
            for d in said {
                f.protocols.remove(&d);
                f.protocols_by.remove(&d);
            }
            Ok(())
        })
    }
    /// Does anything listen to HID devices?
    pub fn hid_listens(&self) -> bool {
        self.live.lock().hid.is_some()
    }
    /// MIDI devices of this Mac while they are open: what they are, and sending to them (the time code that goes out).
    pub fn midi_port(&self) -> Option<std::sync::Weak<ports::Midi>> {
        self.live.lock().midi.as_ref().map(Arc::downgrade)
    }
    pub fn protocol_of(&self, device: &str) -> Option<Protocol> {
        self.m.lock().devices.get(device).map(|d| d.protocol)
    }
    // -------------------------------------------------------------- what came
    /// Once per frame: what came is done, what changed is shown.
    pub fn frame(&self, app: &App, hand: &mut dyn Hand) {
        if self.idle() {
            return;
        }
        let events: Vec<Event> = {
            let mut q = self.queue.v.lock();
            self.queue.any.store(false, Ordering::Release);
            q.drain(..).collect()
        };
        let mut told = false;
        for e in events {
            told |= matches!(e.raw, Raw::Came | Raw::Gone | Raw::Refused | Raw::Asks(_));
            self.one(app, hand, e)
        }
        if told {
            self.tell(app)
        }
        self.held_rates(app, hand);
        let over = {
            let mut m = self.m.lock();
            let held = m.devices.values().any(|d| !d.held.is_empty());
            let done = m.gesture.as_ref().is_some_and(|g| !held && g.last.elapsed() >= REST);
            if done { m.gesture.take() } else { None }
        };
        if over.is_some() {
            self.end(app, hand, over)
        }
        self.show(app, hand)
    }
    fn one(&self, app: &App, hand: &mut dyn Hand, e: Event) {
        match e.raw {
            Raw::Came => {
                let mut m = self.m.lock();
                let p = e.device.strip_prefix("midi:").and_then(|n| self.file(&mut m).protocols.get(n).cloned()).and_then(|p| Protocol::parse(&p).ok()).unwrap_or_default();
                m.devices.insert(e.device, Device { there: true, protocol: p, ..Default::default() });
                m.last_shown = None
            }
            Raw::Gone => {
                let mut m = self.m.lock();
                if let Some(d) = m.devices.get_mut(&e.device) {
                    *d = Device { protocol: d.protocol, ..Default::default() }
                }
                m.rates.retain(|c, _| !c.starts_with(&format!("{}/", e.device)))
            }
            Raw::Asks(key) => {
                let mut m = self.m.lock();
                m.asks.push(e.device.clone());
                m.devices.insert(e.device, Device { key, problem: CLOSED.into(), ..Default::default() });
            }
            Raw::Refused => {
                let mut m = self.m.lock();
                m.devices.insert(e.device, Device { problem: "macOS does not let Pounce open it (System Settings › Privacy & Security › Input Monitoring), or another program has it".into(), ..Default::default() });
            }
            Raw::Midi(b) => {
                let news: Vec<(String, In, u32)> = {
                    let mut m = self.m.lock();
                    let Some(d) = m.devices.get_mut(&e.device) else { return };
                    let all = d.parser.feed(&b);
                    let v = all
                        .iter()
                        .filter_map(|x| match d.protocol {
                            Protocol::Plain => midi::plain(x),
                            Protocol::Mcu => mcu::read(x).map(|(n, i)| (n, i, 0)),
                            Protocol::Hui => d.hui.read(x).map(|(n, i)| (n, i, 0)),
                        })
                        .collect();
                    if d.protocol == Protocol::Hui && b.windows(3).any(|w| w == [0x90, 0, 0x7f]) {
                        d.pinged = Some(Instant::now())
                    }
                    v
                };
                for (name, i, raw) in news {
                    self.control(app, hand, &e.device, &name, i, raw as i64, 127, e.at)
                }
            }
            Raw::Hid(x) => {
                let (lo, hi) = x.range;
                let i = if x.relative {
                    In::By(x.value as f64)
                } else if x.control.starts_with("button/") || (lo, hi) == (0, 1) {
                    In::Pressed(x.value != 0)
                } else if hi > lo {
                    In::At((x.value - lo) as f64 / (hi - lo) as f64)
                } else {
                    In::Pressed(x.value != 0)
                };
                self.control(app, hand, &e.device, &x.control, i, x.value - lo, hi - lo, e.at)
            }
            Raw::Osc(m, from) => self.osc(app, hand, m, from),
            Raw::Line(l, r) => {
                let a = self.line(app, hand, &l).unwrap_or_else(|e| format!("error {e:#}"));
                let _ = r.0.send(a.replace(['\n', '\r'], " "));
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn control(&self, app: &App, hand: &mut dyn Hand, device: &str, name: &str, i: In, raw: i64, most: i64, at: Instant) {
        let control = format!("{device}/{name}");
        let page = hand.page();
        let (binding, learnt) = {
            let mut m = self.m.lock();
            m.seen.retain(|v| v["control"] != control.as_str());
            m.seen.push_front(json!({"control": control, "value": match i { In::At(x) => json!((x * 1e3).round() / 1e3), In::By(x) => json!({"by": x}), In::Pressed(b) => json!(b) }}));
            m.seen.truncate(12);
            if let Some(n) = name.strip_prefix("touch/") {
                let n = format!("fader/{n}");
                if let Some(d) = m.devices.get_mut(device) {
                    if i == In::Pressed(true) {
                        d.held.insert(n);
                    } else {
                        // the motor goes to where the value is
                        d.held.remove(&n);
                        d.shown.remove(&n);
                    }
                }
                return;
            }
            // a release teaches nothing
            let learn = m.learn.take().filter(|l| l.until > Instant::now());
            let mut learnt = None;
            if let Some(mut l) = learn {
                // (a key is of the person's hand: learnt by the person in the window whatever else is, for it is no datagram, and never by an agent or a script)
                let takes = if keys::is_key(&control) { l.binding.by_hand() } else { l.takes(false, &control) };
                if i == In::Pressed(false) || !takes {
                    m.learn = Some(l)
                } else {
                    learnt = Some(l)
                }
            }
            (self.file(&mut m).of(&control, &page).cloned(), learnt)
        };
        if let Some(l) = learnt {
            let mut b = l.binding.clone();
            b.control = control;
            if b.mode == Mode::Absolute {
                b.mode = match i {
                    In::By(_) => Mode::Relative,
                    In::Pressed(_) if b.param.is_empty() => Mode::Press,
                    In::Pressed(_) => Mode::Toggle,
                    _ => Mode::Absolute,
                }
            }
            match self.learns(b.clone(), &l) {
                Ok(()) => {
                    hand.said(&format!("{} → {}", b.control, b.what()));
                    self.m.lock().learnt = Some(b)
                }
                Err(e) => self.m.lock().problem = format!("{e:#}"),
            }
            return;
        }
        let protocol = self.protocol_of(device).unwrap_or_default();
        let r = Activity::by_hand(true, || match binding {
            // (what works by itself is the person's as much as what they have put there)
            Some(b) if b.own() || !self.by_itself(&control) => self.bound(app, hand, &control, &b, i, raw, most, at),
            _ if protocol != Protocol::Plain => self.built_in(app, hand, &control, name, i, at),
            _ => Ok(()),
        });
        if let Err(e) = r {
            hand.said(&format!("{e:#}"));
            self.m.lock().problem = format!("{control}: {e:#}")
        }
    }
    /// This control does something without a mapping: the keys and faders of a desk, the addresses of Pounce's own. What anybody but the person puts there does not
    /// come before it.
    pub(crate) fn by_itself(&self, control: &str) -> bool {
        let Some((device, name)) = control.split_once('/').filter(|_| !control.starts_with("osc:")) else { return control.starts_with(KNOWN) };
        let desk = |d: &str| self.protocol_of(d).is_some_and(|p| p != Protocol::Plain);
        // ("midi:*/…" is of every device)
        let any = || { let m = self.m.lock(); m.devices.keys().cloned().collect::<Vec<_>>() };
        BUILT_IN.contains(&name.split('/').next().unwrap_or("")) && if device.ends_with(":*") { any().iter().any(|d| desk(d)) } else { desk(device) }
    }
    /// A control was moved for somebody who learns: what the person has put on it stays.
    fn learns(&self, b: Binding, l: &Learn) -> Result<()> {
        if !b.own() && self.kept()?.theirs(&b.control).is_some() {
            bail!("{} has something that the person has put there: an agent learns another control, or names this one (the person is asked)", b.control)
        }
        self.bind(b, &l.profile, Some(&l.page))
    }
    /// A binding takes the place of the one that its control had in that profile.
    pub fn bind(&self, b: Binding, profile: &str, page: Option<&str>) -> Result<()> {
        b.check()?;
        self.change(|f| {
            let p = f.profile(profile);
            if let Some(x) = page.filter(|x| !x.is_empty() || p.bindings.is_empty()) {
                p.page = x.into()
            }
            p.bindings.retain(|x| x.control != b.control);
            p.bindings.push(b);
            Ok(())
        })
    }
    /// Steps of a control that counts.
    fn turned(&self, control: &str, mode: Mode, i: In, raw: i64, most: i64) -> Option<f64> {
        if let In::By(x) = i {
            return Some(x);
        }
        Some(match mode {
            Mode::Relative => if raw > 63 { raw as f64 - 128.0 } else { raw as f64 },
            Mode::RelativeSign => mcu::ticks(raw as u8),
            Mode::RelativeOffset => raw as f64 - 64.0,
            Mode::Counter => {
                let mut m = self.m.lock();
                let device = control.rsplit_once('/').map_or("", |x| x.0).to_string();
                let d = m.devices.entry(device).or_default();
                let was = d.counters.insert(control.into(), raw)?;
                let n = most + 1;
                let mut by = raw - was;
                if by > n / 2 {
                    by -= n
                } else if by < -n / 2 {
                    by += n
                }
                by as f64
            }
            _ => return None,
        })
    }
    /// In the name of whoever has put it there, also where it only moves a value.
    #[allow(clippy::too_many_arguments)]
    fn bound(&self, app: &App, hand: &mut dyn Hand, control: &str, b: &Binding, i: In, raw: i64, most: i64, at: Instant) -> Result<()> {
        if b.own() {
            return self.moved(app, hand, control, b, i, raw, most, at);
        }
        let who = doors::in_name(app, &b.by, "controls");
        app.activity.set_up("control", &who, || self.moved(app, hand, control, b, i, raw, most, at))
    }
    #[allow(clippy::too_many_arguments)]
    fn moved(&self, app: &App, hand: &mut dyn Hand, control: &str, b: &Binding, i: In, raw: i64, most: i64, at: Instant) -> Result<()> {
        if b.param.is_empty() {
            return self.command(app, hand, control, b, i, raw, most);
        }
        let Some(s) = self.spot(app, hand, &b.param)? else { return Ok(()) };
        let now = self.value_of(&s);
        let v = match (b.mode, i) {
            (Mode::Rate, In::At(x)) => {
                let off = (x - 0.5) * 2.0;
                let mut m = self.m.lock();
                if off.abs() < 0.08 {
                    m.rates.remove(control);
                } else {
                    let since = m.rates.get(control).map_or(at, |r| r.2);
                    m.rates.insert(control.into(), (b.clone(), off, since));
                }
                return Ok(());
            }
            (mode, i) if mode.turns() || matches!(i, In::By(_)) => {
                let Some(n) = self.turned(control, mode, i, raw, most) else { return Ok(()) };
                let step = b.step.unwrap_or(1.0 / 128.0);
                s.value_at(b, s.at(b, now) + n * step)
            }
            (Mode::Toggle, In::Pressed(true)) => {
                let (lo, hi) = s.ends(b);
                match s.def.ty {
                    ParamType::Choice => if now + 1.0 > hi { lo } else { now + 1.0 },
                    _ => if (now - hi).abs() < (now - lo).abs() { lo } else { hi },
                }
            }
            (Mode::Toggle, In::At(x)) => {
                // a button that says 127 and 0
                let was = self.m.lock().on.insert(control.into(), x > 0.5).unwrap_or(false);
                if was || x <= 0.5 {
                    return Ok(());
                }
                let (lo, hi) = s.ends(b);
                if (now - hi).abs() < (now - lo).abs() { lo } else { hi }
            }
            (Mode::Hold, i) => {
                let (lo, hi) = s.ends(b);
                let on = match i { In::Pressed(p) => p, In::At(x) => x > 0.5, In::By(_) => return Ok(()) };
                if on { hi } else { lo }
            }
            (_, In::Pressed(false)) => return Ok(()),
            (_, In::Pressed(true)) => s.ends(b).1,
            (Mode::Pickup, In::At(x)) => {
                let here = s.at(b, now);
                let mut m = self.m.lock();
                let was = m.last_at.insert(control.into(), x);
                // moved by another hand since: it has to be met again
                let fresh = m.touched.get(control).is_some_and(|t| t.elapsed() < Duration::from_secs(1));
                let met = m.met.get(control).copied().unwrap_or(false) && (fresh || (was.unwrap_or(x) - here).abs() < 0.03);
                let crossed = was.is_some_and(|w| (w - here) * (x - here) <= 0.0) || (x - here).abs() < 0.015;
                m.met.insert(control.into(), met || crossed);
                if !(met || crossed) {
                    return Ok(());
                }
                drop(m);
                s.value_at(b, x)
            }
            (_, In::At(x)) => s.value_at(b, x),
            _ => return Ok(()),
        };
        self.set(app, hand, control, s, v)
    }
    fn chosen(&self, app: &App, hand: &dyn Hand) -> Chosen {
        Chosen { bank: self.m.lock().bank, ..hand.chosen(app) }
    }
    fn spot(&self, app: &App, hand: &dyn Hand, name: &str) -> Result<Option<Spot>> {
        let seq = active(app)?;
        let a = map::address(&seq, &self.chosen(app, hand), name)?;
        map::spot(app, &seq, &a, app.playhead(&seq)).map(Some)
    }
    /// The value in use, or the one of the gesture that is not seen yet.
    fn value_of(&self, s: &Spot) -> f64 {
        let m = self.m.lock();
        let key = (s.target.clone(), key_of(s));
        m.gesture.as_ref().and_then(|g| g.all.get(&key)).map_or(s.value, |x| x.1)
    }
    /// One movement of a gesture.
    fn set(&self, app: &App, hand: &mut dyn Hand, control: &str, s: Spot, v: f64) -> Result<()> {
        let v = s.fits(v);
        // (the mouse drags something: the device waits, and what it says last counts)
        let mut m = self.m.lock();
        m.touched.insert(control.into(), Instant::now());
        if m.gesture.is_none() && (v - s.value).abs() < 1e-9 {
            return Ok(());
        }
        let begins = m.gesture.is_none();
        let name = s.name();
        let key = (s.target.clone(), key_of(&s));
        let g = m.gesture.get_or_insert_with(|| Gesture { label: name.clone(), all: BTreeMap::new(), last: Instant::now() });
        g.last = Instant::now();
        let fresh = Move { target: s.target.clone(), values: [(s.id.clone(), s.json(v))].into_iter().collect() };
        g.all.insert(key, (s, v));
        let (label, all) = (g.label.clone(), moves(g));
        drop(m);
        self.moving.store(true, Ordering::Release);
        let r = hand.moved(app, if begins { Phase::Begin } else { Phase::Change }, &label, &all, &[fresh]);
        // (what it took to do it is no rest of the hand)
        if let Some(g) = &mut self.m.lock().gesture {
            g.last = Instant::now()
        }
        if r.is_err() && begins {
            // nothing was begun: the step is not there
            let g = self.m.lock().gesture.take();
            self.end(app, hand, g);
        }
        r
    }
    fn held_rates(&self, app: &App, hand: &mut dyn Hand) {
        let now = Instant::now();
        let all: Vec<(String, Binding, f64, f64)> = {
            let mut m = self.m.lock();
            m.rates.iter_mut().map(|(c, (b, off, since))| (c.clone(), b.clone(), *off, std::mem::replace(since, now))).map(|(c, b, o, s)| (c, b, o, (now - s).as_secs_f64().min(0.1))).collect()
        };
        for (c, b, off, dt) in all {
            let Ok(Some(s)) = self.spot(app, hand, &b.param) else { continue };
            let v = s.value_at(&b, s.at(&b, self.value_of(&s)) + off * dt * b.step.unwrap_or(0.5));
            let _ = self.set(app, hand, &c, s, v);
        }
    }
    /// What a control does, whatever kind of control it is: in the name of whoever put it there, and as what was set up earlier (`Activity::set_up`).
    fn does(&self, app: &App, hand: &mut dyn Hand, by: &str, tool: &str, args: Value) -> Result<()> {
        let who = doors::in_name(app, by, "controls");
        app.activity.set_up("control", &who, || if tool.contains('.') || tool.starts_with("select:") { hand.verb(app, &who, tool) } else { hand.call(app, &who, tool, args) })
    }
    #[allow(clippy::too_many_arguments)]
    fn command(&self, app: &App, hand: &mut dyn Hand, control: &str, b: &Binding, i: In, raw: i64, most: i64) -> Result<()> {
        crate::rolling::control(app, &b.by, &b.command)?;
        let turn = (b.mode.turns() || matches!(i, In::By(_))).then(|| self.turned(control, b.mode, i, raw, most)).flatten();
        match b.command.as_str() {
            "jog" => {
                let n = turn.or(match i { In::Pressed(true) => Some(b.step.unwrap_or(1.0)), _ => None });
                return n.map_or(Ok(()), |n| self.jog(app, n * b.step.filter(|_| turn.is_some()).unwrap_or(1.0)));
            }
            "shuttle" => {
                let x = match i { In::At(x) => (x - 0.5) * 2.0, In::By(n) => n, In::Pressed(_) => return Ok(()) };
                return self.shuttle(app, x);
            }
            _ => {}
        }
        let pressed = match i {
            In::Pressed(p) => p,
            In::At(x) => {
                let was = self.m.lock().on.insert(control.into(), x > 0.5).unwrap_or(false);
                x > 0.5 && !was
            }
            In::By(n) => n > 0.0,
        };
        if !pressed {
            return Ok(());
        }
        if map::WORDS.contains(&b.command.as_str()) {
            return self.word(app, hand, &b.by, &b.command);
        }
        crate::meant::still(app, &b.command, &b.args, &b.means)?;
        self.does(app, hand, &b.by, &b.command, if b.args.is_null() { json!({}) } else { b.args.clone() })
    }
    fn jog(&self, app: &App, n: f64) -> Result<()> {
        let n = n.round() as i64;
        if n != 0 {
            let pb = &app.engine.playback;
            if pb.is_playing() {
                pb.pause()
            }
            pb.step_frames(n)
        }
        Ok(())
    }
    /// -1 … 1: how far a shuttle is held; the speeds of a deck.
    fn shuttle(&self, app: &App, x: f64) -> Result<()> {
        const SPEEDS: [f64; 8] = [0.0, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0];
        let n = (x.abs().min(1.0) * 7.0).round() as usize;
        let v = SPEEDS[n] * x.signum();
        let mut m = self.m.lock();
        if std::mem::replace(&mut m.shuttle, v) == v {
            return Ok(());
        }
        drop(m);
        let pb = &app.engine.playback;
        if v == 0.0 { pb.pause() } else { pb.play(v) }
        Ok(())
    }
    fn word(&self, app: &App, hand: &mut dyn Hand, by: &str, w: &str) -> Result<()> {
        let pb = &app.engine.playback;
        let seq = active(app);
        match w {
            "play" => pb.play(1.0),
            "stop" => pb.pause(),
            "play_stop" => pb.toggle(),
            "rewind" | "forward" => {
                let s = pb.state();
                let sign = if w == "rewind" { -1.0 } else { 1.0 };
                let v = if s.playing && s.speed * sign >= 2.0 { (s.speed * 2.0).clamp(-64.0, 64.0) } else { 2.0 * sign };
                pb.play(v)
            }
            "to_start" => pb.seek(Time::ZERO, false),
            "to_end" => pb.seek(seq?.duration(), false),
            "bank_left" | "bank_right" | "channel_left" | "channel_right" => {
                let n = seq.map(|s| map::strips(&s).len()).unwrap_or(0);
                let by = if w.starts_with("bank") { 8 } else { 1 };
                let mut m = self.m.lock();
                let top = n.saturating_sub(1) / by * by;
                m.bank = if w.ends_with("left") { m.bank.saturating_sub(by) } else { (m.bank + by).min(if by == 8 { top.max(m.bank) } else { n.saturating_sub(1) }) };
                m.met.clear()
            }
            "record" => return self.does(app, hand, by, "audio_record", json!({"op": if app.engine.voice.status().phase == pn_engine::takes::Phase::Idle { "start" } else { "stop" }})),
            _ => bail!("'{w}' is no word of the transport"),
        }
        Ok(())
    }
    /// What the controls of a mixer desk do by themselves.
    fn built_in(&self, app: &App, hand: &mut dyn Hand, control: &str, name: &str, i: In, at: Instant) -> Result<()> {
        let (row, n) = name.split_once('/').unwrap_or((name, ""));
        let seq = active(app)?;
        // (whoever said what the device speaks)
        let by = &{ let mut m = self.m.lock(); device_of(control).and_then(|d| self.file(&mut m).protocols_by.get(d).cloned()).unwrap_or_else(|| "person".into()) };
        let b = |param: String, mode: Mode, step: Option<f64>| Binding { control: control.into(), param, mode, step, by: by.clone(), ..Default::default() };
        let strip = |n: &str| -> Result<String> { map::address(&seq, &Chosen { bank: self.m.lock().bank, ..Default::default() }, &format!("strip:{n}.x")).map(|a| a.trim_end_matches(".x").to_string()) };
        let pressed = i == In::Pressed(true);
        match row {
            "fader" if n == "master" => self.bound(app, hand, control, &b("master.volume".into(), Mode::Absolute, None), i, 0, 0, at),
            "fader" => self.bound(app, hand, control, &b(format!("strip:{n}.volume"), Mode::Absolute, None), i, 0, 0, at),
            "knob" => self.bound(app, hand, control, &b(format!("strip:{n}.pan"), Mode::Relative, Some(1.0 / 100.0)), i, 0, 0, at),
            "knob_press" if pressed => {
                let s = self.spot(app, hand, &format!("strip:{n}.pan"))?.context("no strip")?;
                self.set(app, hand, control, s, 0.0)
            }
            "mute" | "solo" if pressed => {
                let key = if row == "mute" { "muted" } else { "solo" };
                let a = strip(n)?;
                let on = state_of(&seq, &a).is_some_and(|s| if row == "mute" { s.0 } else { s.1 });
                match a.strip_prefix("track:") {
                    Some(t) => self.does(app, hand, by, "track", json!({"op": "set", "track": t, "values": {key: !on}})),
                    None => self.does(app, hand, by, "audio_bus", json!({"op": "set", "bus": a.strip_prefix("bus:"), "values": {key: !on}})),
                }
            }
            "select" if pressed => {
                let a = strip(n)?;
                self.does(app, hand, by, &format!("select:{a}"), Value::Null).or_else(|_| self.does(app, hand, by, "ui_control", json!({"op": "select", "objects": [a]})))
            }
            "rec" if pressed => {
                let a = strip(n)?;
                let t = a.strip_prefix("track:").context("only tracks are recorded on")?;
                let id = seq.audio.iter().find(|x| seq.track_label(x.id) == t).map(|t| t.id).unwrap_or(0);
                let armed = app.engine.voice.armed();
                let mut l: Vec<String> = armed.iter().filter(|x| x.track != id).map(|x| seq.track_label(x.track)).collect();
                if l.len() == armed.len() {
                    l.push(t.into())
                }
                self.does(app, hand, by, "audio_record", json!({"op": "arm", "tracks": if l.is_empty() { json!("none") } else { json!(l) }}))
            }
            "wheel" => if let In::By(x) = i { self.jog(app, x) } else { Ok(()) },
            "bank" | "channel" if pressed => self.word(app, hand, by, &format!("{row}_{n}")),
            "play" | "stop" | "rewind" | "forward" | "to_start" | "to_end" | "record" if pressed => self.word(app, hand, by, row),
            "cycle" if pressed => self.does(app, hand, by, "playback", json!({"op": "loop", "on": !app.engine.playback.state().looping})),
            "undo" if pressed => self.does(app, hand, by, "history", json!({"op": "undo"})),
            "save" if pressed => self.does(app, hand, by, "project", json!({"op": "save"})),
            "marker" if pressed => self.does(app, hand, by, "marker", json!({"op": "add", "at": "playhead"})),
            "auto" if pressed => {
                // of the tracks that are armed or chosen nothing is known here: of all strips of the bank
                let mode = n;
                let bank = self.m.lock().bank;
                let targets: Vec<String> = map::strips(&seq).into_iter().skip(bank).take(8).map(|s| s.0).collect();
                self.does(app, hand, by, "audio_automation", json!({"op": "mode", "targets": targets, "mode": mode}))
            }
            _ => Ok(()),
        }
    }
    // -------------------------------------------------------------- OSC and lines
    fn osc(&self, app: &App, hand: &mut dyn Hand, msg: osc::Message, from: Option<SocketAddr>) {
        // what somebody else answers is no call: two that answer each other would never end (another Pounce that names this one, a program that sends back what it does not know)
        if msg.address == ERROR || msg.address == TIMECODE && !msg.args.is_empty() {
            return;
        }
        let control = format!("osc:{}", msg.address);
        let page = hand.page();
        let bindings: Vec<Binding> = {
            let mut m = self.m.lock();
            m.seen.retain(|v| v["control"] != control.as_str());
            m.seen.push_front(json!({"control": control, "value": msg.args.iter().map(|a| a.number().map_or_else(|| json!(a.text()), |n| json!(n))).collect::<Vec<_>>()}));
            m.seen.truncate(12);
            m.learn = m.learn.take().filter(|l| l.until > Instant::now());
            let taught = m.learn.take_if(|l| l.takes(true, &control));
            m.heard.retain(|h| h.0 != control && h.1.elapsed() < NOISE);
            m.heard.push_back((control.clone(), Instant::now()));
            let more = m.heard.len().saturating_sub(64);
            m.heard.drain(..more);
            if let Some(l) = taught {
                drop(m);
                let mut b = l.binding.clone();
                b.control = control.clone();
                match self.learns(b.clone(), &l) {
                    Ok(()) => {
                        hand.said(&format!("{} → {}", b.control, b.what()));
                        self.m.lock().learnt = Some(b)
                    }
                    Err(e) => self.m.lock().problem = format!("{e:#}"),
                }
                return;
            }
            let itself = control.starts_with(KNOWN);
            self.file(&mut m).all_of(&control, &page).into_iter().filter(|b| b.own() || !itself && !b.control.starts_with(KNOWN)).cloned().collect()
        };
        let at = Instant::now();
        let r = if !bindings.is_empty() {
            bindings.iter().try_for_each(|b| {
                let i = match msg.args.first() {
                    None => In::Pressed(true),
                    Some(osc::Arg::T(x)) => In::Pressed(*x),
                    Some(a) => In::At(a.number().context("a number is expected")?),
                };
                // a number beyond 0..1 is one in the unit of the parameter, when its ends are said
                let i = match (i, b.min, b.max) {
                    (In::At(x), Some(lo), Some(hi)) => In::At((x - lo) / (hi - lo)),
                    (In::At(x), ..) if b.mode.turns() => In::By(x),
                    (i, ..) => i,
                };
                let i = if b.param.is_empty() && let In::At(x) = i && !b.mode.turns() && !matches!(b.command.as_str(), "jog" | "shuttle") { In::Pressed(x > 0.5) } else { i };
                let i = match (b.command.as_str(), i) {
                    ("jog", In::At(x)) => In::By(x),
                    ("shuttle", In::At(x)) => In::At(x / 2.0 + 0.5),
                    (_, i) => i,
                };
                let name = format!("osc:{}", b.control.trim_start_matches("osc:"));
                // (it comes from a program: it is the person's hand where they have taken in the file that says what it does)
                let theirs = b.by.strip_prefix("import:").is_some_and(|f| !f.starts_with(doors::UNKNOWN));
                Activity::by_hand(theirs, || self.bound(app, hand, &name, b, i, 0, 127, at))
            })
        } else {
            self.known_address(app, hand, &msg, from)
        };
        if let Err(e) = r {
            let words = format!("{e:#}");
            self.m.lock().problem = format!("{control}: {words}");
            self.answer(from, ERROR, vec![osc::Arg::S(format!("{}: {words}", msg.address))])
        }
    }
    fn answer(&self, to: Option<SocketAddr>, address: &str, args: Vec<osc::Arg>) {
        let Some(to) = to else { return };
        let m = osc::Message { address: address.into(), args };
        if let Some(o) = &*self.out.read() {
            return o.osc(to, &m);
        }
        if let Some(o) = &self.live.lock().osc {
            o.send(to, &m);
        }
    }
    /// Addresses that need no mapping.
    fn known_address(&self, app: &App, hand: &mut dyn Hand, msg: &osc::Message, from: Option<SocketAddr>) -> Result<()> {
        let Some(rest) = msg.address.strip_prefix("/pounce/") else { return self.unknown(&msg.address) };
        let number = || msg.args.first().and_then(|a| a.number()).context("a number is expected");
        let parts: Vec<&str> = rest.split('/').collect();
        match parts[..] {
            ["play" | "stop" | "play_stop" | "rewind" | "forward" | "to_start" | "to_end" | "bank_left" | "bank_right"] => {
                // (a button that is let go says 0)
                if msg.args.first().and_then(|a| a.number()) == Some(0.0) { Ok(()) } else { self.word(app, hand, "person", parts[0]) }
            }
            ["goto"] => {
                let a = msg.args.first().context("where to: seconds or a timecode")?;
                let v = match a {
                    osc::Arg::S(s) => json!(s),
                    a => json!(a.number().context("where to: seconds or a timecode")?),
                };
                self.go(app, &v)
            }
            ["timecode"] => {
                let (tc, _) = self.where_now(app)?;
                self.answer(from, TIMECODE, vec![osc::Arg::S(tc)]);
                Ok(())
            }
            ["strip", n, what @ ("volume" | "pan")] => {
                let b = Binding { control: format!("osc:{}", msg.address), param: format!("strip:{n}.{what}"), by: "person".into(), ..Default::default() };
                self.bound(app, hand, &b.control, &b, In::At(number()?), 0, 127, Instant::now())
            }
            ["strip", n, what @ ("mute" | "solo")] => {
                let seq = active(app)?;
                let a = map::address(&seq, &Chosen { bank: self.m.lock().bank, ..Default::default() }, &format!("strip:{n}.x"))?;
                let a = a.trim_end_matches(".x");
                let on = number()? > 0.5;
                let key = if what == "mute" { "muted" } else { "solo" };
                if state_of(&seq, a).is_some_and(|s| (if what == "mute" { s.0 } else { s.1 }) == on) {
                    return Ok(());
                }
                match a.strip_prefix("track:") {
                    Some(t) => self.does(app, hand, "person", "track", json!({"op": "set", "track": t, "values": {key: on}})),
                    None => self.does(app, hand, "person", "audio_bus", json!({"op": "set", "bus": a.strip_prefix("bus:"), "values": {key: on}})),
                }
            }
            ["master", "volume"] => {
                let b = Binding { control: format!("osc:{}", msg.address), param: "master.volume".into(), by: "person".into(), ..Default::default() };
                self.bound(app, hand, &b.control, &b, In::At(number()?), 0, 127, Instant::now())
            }
            _ => self.unknown(&msg.address),
        }
    }
    fn unknown(&self, a: &str) -> Result<()> {
        let mut m = self.m.lock();
        m.unknown.retain(|x| x != a);
        m.unknown.push_front(a.into());
        m.unknown.truncate(50);
        bail!("nothing listens to this address")
    }
    fn where_now(&self, app: &App) -> Result<(String, Time)> {
        let seq = active(app)?;
        let t = app.playhead(&seq);
        Ok((time_json(&seq, t)["tc"].as_str().unwrap_or("").to_string(), t))
    }
    fn go(&self, app: &App, to: &Value) -> Result<()> {
        let seq = active(app)?;
        let v = match to {
            // (as everybody writes it)
            Value::String(s) if !s.trim().is_empty() => json!(s.trim()),
            Value::Number(_) => to.clone(),
            _ => bail!("where to: seconds or a timecode (01:00:05:00)"),
        };
        let t = parse_time(&v, app, &seq).with_context(|| format!("{v} is no time of this timeline"))?;
        ensure!(t >= Time::ZERO, "{v} is before the beginning");
        app.engine.playback.seek(t, false);
        Ok(())
    }
    /// The transport in words: play, stop, goto, timecode, state, speed.
    fn line(&self, app: &App, hand: &mut dyn Hand, l: &str) -> Result<String> {
        let (w, rest) = l.split_once(char::is_whitespace).map_or((l, ""), |x| (x.0, x.1.trim()));
        let pb = &app.engine.playback;
        Ok(match w.to_ascii_lowercase().as_str() {
            "play" => {
                let v = if rest.is_empty() { 1.0 } else { rest.parse::<f64>().ok().filter(|v| (0.1..=64.0).contains(&v.abs())).context("play takes a speed, 0.1 to 64, negative = backwards")? };
                active(app)?;
                pb.play(v);
                "ok".into()
            }
            "stop" | "pause" => {
                pb.pause();
                "ok".into()
            }
            "goto" => {
                ensure!(!rest.is_empty(), "goto takes a timecode (01:00:05:00), seconds (12.5), frames (300f), or start, end");
                self.go(app, &json!(rest))?;
                format!("ok {}", self.where_now(app)?.0)
            }
            "timecode" => format!("ok {}", self.where_now(app)?.0),
            "state" => {
                let s = pb.state();
                format!("ok {} {} {}", if s.playing { "playing" } else { "stopped" }, s.speed, self.where_now(app)?.0)
            }
            "to_start" | "to_end" | "rewind" | "forward" => {
                self.word(app, hand, "person", w)?;
                "ok".into()
            }
            "help" => "ok play [speed], stop, goto TIME, timecode, state, to_start, to_end, rewind, forward, bye".into(),
            w => bail!("there is no command '{w}': play, stop, goto, timecode, state, help, bye"),
        })
    }
    // -------------------------------------------------------------- what is shown
    fn show(&self, app: &App, hand: &dyn Hand) {
        let Ok(seq) = active(app) else { return };
        let (rev, t, playing, page) = (app.engine.doc.revision(), app.playhead(&seq), app.engine.playback.is_playing(), hand.page());
        let meters = app.engine.sound.opened().filter(|_| playing).map(|_| app.engine.sound.meters());
        let mut m = self.m.lock();
        let m = &mut *m;
        let now = Instant::now();
        // nothing moved: nothing is computed
        let mark = (rev, t, playing, m.bank, page.clone());
        let same = m.last_shown.as_ref().is_some_and(|l| (l.0, l.1, l.2, l.3, l.4.clone()) == mark);
        let recent = m.last_shown.as_ref().is_some_and(|l| now - l.5 < Duration::from_millis(33));
        m.touched.retain(|_, x| now - *x < Duration::from_secs(2));
        let echo = m.touched.values().any(|x| now - *x >= ECHO);
        let empty = m.devices.values().any(|d| d.there && d.protocol != Protocol::Plain && d.shown.is_empty());
        if (same && !echo && !empty && meters.is_none()) || (recent && !empty) {
            return;
        }
        m.last_shown = Some((mark.0, mark.1, mark.2, mark.3, mark.4, now));
        let chosen = Chosen { bank: m.bank, ..hand.chosen(app) };
        let held = |m: &Inner, control: &str| m.touched.get(control).is_some_and(|x| now - *x < ECHO);
        let mut send: Vec<(String, Vec<u8>)> = vec![];
        let mut told: Vec<(SocketAddr, osc::Message)> = vec![];
        // desks
        let names: Vec<String> = m.devices.iter().filter(|d| d.1.there && d.1.protocol != Protocol::Plain).map(|d| d.0.clone()).collect();
        for n in names {
            let protocol = m.devices[&n].protocol;
            let mut want: Vec<(String, Vec<u8>)> = vec![];
            for (name, b) in desk(app, &seq, &chosen, protocol, t, playing, meters.as_ref()) {
                let control = format!("{n}/{name}");
                let grip = m.devices[&n].held.contains(&name) || held(m, &control);
                if !grip {
                    want.push((name, b))
                }
            }
            let Some(d) = m.devices.get_mut(&n) else { continue };
            if protocol == Protocol::Hui && d.pinged.is_none_or(|p| p.elapsed() > Duration::from_secs(1)) {
                d.pinged = Some(now);
                send.push((n.clone(), hui::PING.to_vec()))
            }
            for (k, b) in want {
                if d.shown.get(&k) != Some(&b) {
                    send.push((n.clone(), b.clone()));
                    d.shown.insert(k, b);
                }
            }
        }
        // controls that are bound
        let bindings: Vec<Binding> = self.file(m).on(&page).into_iter().filter(|b| !b.param.is_empty()).cloned().collect();
        let out = self.out.read().clone();
        let peers = match &out {
            Some(o) => o.peers(),
            None => self.live.lock().osc.as_ref().map(|o| o.peers()).unwrap_or_default(),
        };
        for b in bindings {
            let Ok(a) = map::address(&seq, &chosen, &b.param) else { continue };
            let Ok(s) = map::spot(app, &seq, &a, t) else { continue };
            let at = s.at(&b, s.value);
            if b.control.starts_with("osc:") {
                let v = if b.min.is_some() && b.max.is_some() { if b.factors { s.said.keep(s.value) } else { s.value } } else { at };
                for p in &peers {
                    let key = (*p, b.control.clone());
                    if m.osc_shown.get(&key).is_none_or(|x| (x - v).abs() > 1e-6) {
                        m.osc_shown.insert(key, v);
                        told.push((*p, osc::Message { address: b.control.trim_start_matches("osc:").into(), args: vec![osc::Arg::F(v as f32)] }))
                    }
                }
                continue;
            }
            let Some((device, name)) = b.control.split_once('/') else { continue };
            if !device.starts_with("midi:") || b.mode.turns() || b.mode == Mode::Rate {
                continue;
            }
            let Some(bytes) = midi::plain_out(name, at) else { continue };
            let all: Vec<String> = m.devices.keys().filter(|d| *d == device || device == "midi:*" && d.starts_with("midi:")).cloned().collect();
            for dev in all {
                let control = format!("{dev}/{name}");
                if held(m, &control) || m.devices[&dev].protocol != Protocol::Plain || !m.devices[&dev].there {
                    continue;
                }
                if let Some(d) = m.devices.get_mut(&dev).filter(|d| d.shown.get(name) != Some(&bytes)) {
                    d.shown.insert(name.into(), bytes.clone());
                    send.push((dev, bytes.clone()))
                }
            }
        }
        let strips = map::strips(&seq);
        for p in &peers {
            for (i, (a, _)) in strips.iter().skip(m.bank).take(8).enumerate() {
                for w in ["volume", "pan"] {
                    let Ok(s) = map::spot(app, &seq, &format!("{a}.{w}"), t) else { continue };
                    let address = format!("/pounce/strip/{}/{w}", i + 1);
                    let v = s.at(&Binding::default(), s.value);
                    let key = (*p, format!("osc:{address}"));
                    if !held(m, &key.1) && m.osc_shown.get(&key).is_none_or(|x| (x - v).abs() > 1e-6) {
                        m.osc_shown.insert(key, v);
                        told.push((*p, osc::Message { address, args: vec![osc::Arg::F(v as f32)] }))
                    }
                }
            }
        }
        let gone: Vec<(SocketAddr, String)> = m.osc_shown.keys().filter(|k| !peers.contains(&k.0)).cloned().collect();
        gone.iter().for_each(|k| _ = m.osc_shown.remove(k));
        match out {
            Some(o) => {
                send.iter().for_each(|(d, b)| o.midi(d.trim_start_matches("midi:"), b));
                told.iter().for_each(|(p, x)| o.osc(*p, x))
            }
            None => {
                let l = self.live.lock();
                if let Some(x) = &l.midi {
                    send.iter().for_each(|(d, b)| _ = x.send(d.trim_start_matches("midi:"), b))
                }
                if let Some(x) = &l.osc {
                    told.iter().for_each(|(p, b)| _ = x.send(*p, b))
                }
            }
        }
    }
}
/// The MIDI device of "midi:X-Touch/fader/1".
fn device_of(control: &str) -> Option<&str> {
    Some(control.strip_prefix("midi:")?.split_once('/')?.0)
}
fn active(app: &App) -> Result<SequenceRef> {
    app.project().active().cloned().context("no active timeline")
}
fn key_of(s: &Spot) -> String {
    s.comp.map_or(s.id.clone(), |c| format!("{}[{c}]", s.id))
}
/// The parameters of a gesture, a target at a time.
fn moves(g: &Gesture) -> Vec<Move> {
    let mut v: Vec<Move> = vec![];
    for ((target, _), (s, x)) in &g.all {
        let j = s.json(*x);
        match v.iter_mut().find(|m| m.target == *target) {
            None => v.push(Move { target: target.clone(), values: [(s.id.clone(), j)].into_iter().collect() }),
            Some(m) => match (m.values.get_mut(&s.id), &j) {
                // components of one parameter
                (Some(Value::Array(a)), Value::Array(b)) => a.iter_mut().zip(b).filter(|(_, b)| !b.is_null()).for_each(|(a, b)| *a = b.clone()),
                _ => _ = m.values.insert(s.id.clone(), j),
            },
        }
    }
    v
}
/// (muted, solo, armed or not known) of a strip.
fn state_of(seq: &Sequence, a: &str) -> Option<(bool, bool, Id)> {
    if let Some(l) = a.strip_prefix("track:") {
        return seq.audio.iter().find(|t| seq.track_label(t.id) == l).map(|t| (t.muted, t.solo, t.id));
    }
    let l = a.strip_prefix("bus:")?;
    seq.buses.iter().find(|b| seq.bus_label(b.id) == l).map(|b| (b.muted, b.solo, 0))
}
/// All that a desk shows, by the place where it shows it.
fn desk(app: &App, seq: &SequenceRef, c: &Chosen, protocol: Protocol, t: Time, playing: bool, meters: Option<&pn_audio::meter::MeterFrame>) -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<(String, Vec<u8>)> = vec![];
    let all = map::strips(seq);
    let none = Binding::default();
    let armed: Vec<Id> = app.engine.voice.armed().iter().map(|a| a.track).collect();
    let mcu = protocol == Protocol::Mcu;
    let (mut top, mut low) = (String::new(), String::new());
    for i in 0..8u8 {
        let n = i + 1;
        let s = all.get(c.bank + i as usize);
        let vol = s.and_then(|s| map::spot(app, seq, &format!("{}.volume", s.0), t).ok());
        let pan = s.and_then(|s| map::spot(app, seq, &format!("{}.pan", s.0), t).ok());
        let at = vol.as_ref().map_or(0.0, |x| x.at(&none, x.value));
        let turn = pan.as_ref().map(|x| x.at(&none, x.value));
        let st = s.and_then(|s| state_of(seq, &s.0)).unwrap_or_default();
        let name = s.map_or("", |s| s.1.as_str());
        if mcu {
            v.push((format!("fader/{n}"), mcu::fader(i, at)));
            v.push((format!("knob/{n}"), mcu::ring(i, turn)));
            for (row, on) in [(0, st.2 != 0 && armed.contains(&st.2)), (1, st.1), (2, st.0)] {
                v.push((format!("lamp/{row}/{n}"), mcu::strip_lamp(row, i, on)))
            }
            top += &mcu::cell(name, 6);
            top.push(' ');
            low += &mcu::cell(&vol.as_ref().map_or(String::new(), |x| if x.value <= -70.0 { "-inf".into() } else { format!("{:+.1}", x.value) }), 6);
            low.push(' ');
            if let Some(f) = meters {
                let m = f.tracks.iter().chain(&f.buses).find(|x| s.is_some() && x.track == seq.audio.iter().map(|t| t.id).chain(seq.buses.iter().map(|b| b.id)).nth(c.bank + i as usize).unwrap_or(0));
                let p = m.map_or(0.0, |m| m.bus.peak[0].max(m.bus.peak[1]));
                v.push((format!("meter/{n}"), mcu::meter(i, 20.0 * (p.max(1e-6) as f64).log10())))
            }
        } else {
            v.push((format!("fader/{n}"), hui::fader(i, at)));
            v.push((format!("knob/{n}"), hui::ring(i, turn)));
            for (row, on) in [("rec", st.2 != 0 && armed.contains(&st.2)), ("solo", st.1), ("mute", st.0)] {
                v.extend(hui::strip_lamp(row, i, on).map(|b| (format!("lamp/{row}/{n}"), b)))
            }
            v.push((format!("name/{n}"), hui::name(i, name)))
        }
    }
    let tc = time_json(seq, t)["tc"].as_str().unwrap_or("").to_string();
    if mcu {
        let m = map::spot(app, seq, "master.volume", t).ok();
        v.push(("fader/master".into(), mcu::fader(8, m.map_or(0.0, |x| x.at(&none, x.value)))));
        v.push(("text/1".into(), mcu::text(0, &top)));
        v.push(("text/2".into(), mcu::text(56, &low)));
        for (i, b) in mcu::time(&tc).into_iter().enumerate() {
            v.push((format!("time/{i}"), b))
        }
        for (w, on) in [("play", playing), ("stop", !playing)] {
            v.extend(mcu::button(w).map(|n| (format!("lamp/{w}"), mcu::lamp(n, on))))
        }
    } else {
        v.push(("time".into(), hui::time(&tc)));
        for (w, on) in [("play", playing), ("stop", !playing)] {
            v.extend(hui::lamp(w, on).map(|b| (format!("lamp/{w}"), b)))
        }
    }
    v
}
