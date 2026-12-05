//! An effect of an OpenFX plug-in that renders: its helper, the shared memory its pictures cross in, the spaces it was given. One per effect of a timeline as it is
//! now (`Whose`), and as many as what is drawn now needs: one that is passed, or that nobody used for a while, ends.
use super::host::Prim;
use super::link::{Link, gone};
use super::{Kind, Plugin, colour};
use parking_lot::Mutex;
use pn_base::{Context, Result, ensure};
use pn_color::{ColorSpace, Transfer};
use pn_gpu::{Fmt, Shared, Tex};
use pn_model::ParamSet;
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

thread_local! { static WAIT: Cell<Duration> = const { Cell::new(Duration::from_secs(20)) } }
/// How long a plug-in may stand still before it counts as hanging.
pub fn wait() -> Duration {
    WAIT.get()
}
/// The same for what this thread asks (tests).
pub fn set_wait(d: Duration) {
    WAIT.set(d.max(Duration::from_millis(1)))
}
/// What a render said besides the picture.
#[derive(Clone, Debug, Default)]
pub struct Rendered {
    /// The plug-in leaves this one of its pictures as it is here: it is the result.
    pub identity: Option<usize>,
    pub messages: Vec<String>,
    pub persistent: String,
}
/// What its picture has of the alpha beside it.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Alpha {
    /// Colours that are multiplied by it.
    #[default]
    In,
    /// Colours as they are.
    Beside,
    /// Nothing of it is clear, whatever is written there.
    Opaque,
}
/// The timeline that an instance is opened for.
#[derive(Copy, Clone, Debug)]
pub struct Opened {
    /// Its frame in pixels.
    pub w: u32,
    pub h: u32,
    pub rate: f64,
    /// How long what it stands on is.
    pub frames: f64,
    /// The space that Pounce works in there.
    pub working: ColorSpace,
    /// An effect has a second picture.
    pub second: bool,
}
/// The memory of the pictures of one size: by their clips, `Output` last.
struct Mem {
    w: u32,
    h: u32,
    pics: Vec<(Arc<Shared>, Fmt)>,
}
pub struct Instance {
    pub plugin: Arc<Plugin>,
    link: Link,
    /// The spaces of its picture and of what it makes; None: as Pounce works. Without a name: it knows nothing of spaces, and whole numbers are given as codes.
    pub source: Option<(String, ColorSpace)>,
    pub output: Option<(String, ColorSpace)>,
    /// It says that it gives a space that Pounce does not have: what it makes cannot be shown.
    pub unknown: Option<String>,
    pub alpha: Alpha,
    /// The clips that have pictures and the depth of each, `Output` last.
    pub depths: Vec<(String, String)>,
    mem: Option<Mem>,
    /// What it asked for last.
    wants: Value,
    pub how: Opened,
    /// Frames of the project's time before the first one of what it stands on (the head of a clip that is cut away).
    from: f64,
    sent: u64,
}
fn strings(v: &Value) -> Vec<String> {
    v.as_array().map(|l| l.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}
fn hash(set: &Value) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut s = std::collections::hash_map::DefaultHasher::new();
    set.to_string().hash(&mut s);
    s.finish()
}
impl Instance {
    /// Opens a plug-in in a helper of its own, with the parameters `set` of its effect at `frame`.
    pub fn open(plugin: &Plugin, how: Opened, frame: f64, set: &ParamSet) -> Result<Instance> {
        let mut link = Link::start()?;
        let j = serde_json::to_value(set)?;
        let sent = hash(&j);
        let o = link.ask(&json!({"op": "open", "bundle": plugin.bundle, "id": plugin.id, "kind": plugin.kind, "w": how.w, "h": how.h, "rate": how.rate, "frames": how.frames, "second": how.second, "frame": frame, "set": j}), &[], super::book::DESCRIBE)?;
        let plugin: Plugin = serde_json::from_value(o["plugin"].clone()).context("the helper's answer")?;
        let mut i = Instance { plugin: Arc::new(plugin), link, source: None, output: None, unknown: None, alpha: Alpha::In, depths: vec![], mem: None, wants: o["wants"].clone(), how, from: 0.0, sent };
        i.agree()?;
        Ok(i)
    }
    /// Pounce works in another space now: the pictures of the plug-in are converted from there and back.
    pub fn works_in(&mut self, space: ColorSpace) -> Result<()> {
        if self.how.working != space {
            self.how.working = space;
            self.agree()?
        }
        Ok(())
    }
    /// The pictures and spaces that the plug-in asked for.
    fn agree(&mut self) -> Result<()> {
        let wants = self.wants.clone();
        let depths: Vec<(String, String)> = serde_json::from_value(wants["depths"].clone()).context("the helper's answer")?;
        if depths != self.depths {
            (self.depths, self.mem) = (depths, None)
        }
        self.alpha = match wants["alpha"].as_str() {
            // (with "Alpha" in it, as ofxImageEffect.h has it, and without)
            Some(a) if a.to_lowercase().ends_with("unpremultiplied") => Alpha::Beside,
            Some("OfxImageOpaque") => Alpha::Opaque,
            _ => Alpha::In,
        };
        let working = self.how.working;
        if self.plugin.colour.is_empty() {
            // linear light in whole numbers has no shadows: they are given codes, as pictures of 8 and 16 bits have them
            let codes = working.tf == Transfer::Linear && self.depths.iter().any(|d| matches!(d.1.as_str(), super::abi::BitDepthShort | super::abi::BitDepthByte));
            let space = codes.then(|| (String::new(), ColorSpace { gamut: working.gamut, tf: Transfer::Srgb }));
            (self.source, self.output) = (space.clone(), space);
            return Ok(());
        }
        // what it asked for and Pounce has; otherwise the space Pounce works in, by its name, where the config has one
        let chosen = colour::choose(&strings(&wants["preferred"]), working).or_else(|| colour::name(working).map(|n| (n.to_string(), working)));
        let name = chosen.as_ref().map_or("ofx_raw".to_string(), |c| c.0.clone());
        let a = self.link.ask(&json!({"op": "colour", "source": name}), &[], super::book::DESCRIBE)?;
        let out = a["output"].as_str().unwrap_or(&name).to_string();
        // the space of what it makes is the one that it says: the one it was given, numbers as they are, or another one that Pounce has
        (self.output, self.unknown) = match colour::given(&out, working) {
            _ if out == name => (chosen.clone(), None),
            _ if colour::raw(&out) => (None, None),
            Some(s) => (Some((out, s)), None),
            None => (None, Some(out)),
        };
        self.source = chosen;
        Ok(())
    }
    pub fn pid(&self) -> u32 {
        self.link.pid()
    }
    /// What it stands on is as long as this now, and begins so far into the time that its keyframes are at (both in frames): the time of the plug-in begins with it.
    pub fn lasts(&mut self, frames: f64, from: f64) {
        if from != self.from {
            (self.from, self.sent) = (from, 0)
        }
        self.how.frames = frames.max(1.0)
    }
    /// The pictures in (as many as it has) and the one out, as textures over the memory that the helper sees too (made again when their size or depth changes).
    pub fn pictures(&mut self, w: u32, h: u32) -> Result<(Vec<Tex>, Tex)> {
        if !self.mem.as_ref().is_some_and(|m| (m.w, m.h) == (w, h)) {
            let mut pics = vec![];
            let mut list = vec![];
            for (clip, depth) in &self.depths {
                let f = super::depth(depth).with_context(|| format!("pictures of {depth}"))?;
                let row = Shared::row_bytes(w, f);
                let m = Shared::new(row * h as usize)?;
                list.push(json!({"clip": clip, "depth": depth, "len": m.len(), "row": row}));
                pics.push((m, f))
            }
            let fds: Vec<_> = pics.iter().map(|p| p.0.fd()).collect();
            self.link.ask(&json!({"op": "buffers", "w": w, "h": h, "metal": self.plugin.metal, "pictures": list}), &fds, wait())?;
            self.mem = Some(Mem { w, h, pics })
        }
        let mut t = self.mem.iter().flat_map(|m| &m.pics).map(|(m, f)| m.texture(0, w, h, *f)).collect::<Result<Vec<_>>>()?;
        let out = t.pop().context("memory")?;
        Ok((t, out))
    }
    /// Tells the plug-in what its parameters are, when they are others than it was told last: it hears of every change before it is asked for anything else.
    /// It may ask for other pictures then (`pictures` comes after this).
    pub fn hear(&mut self, frame: f64, set: &ParamSet) -> Result<()> {
        let j = serde_json::to_value(set)?;
        let h = hash(&j);
        if h != self.sent {
            self.told(json!({"op": "hear", "frame": frame, "set": j}))?;
            self.sent = h
        }
        Ok(())
    }
    /// The same of a change that nobody made now (an undo): what it answers is asked for by nobody.
    pub fn hear_only(&mut self, frame: f64, set: &ParamSet) -> Result<()> {
        let j = serde_json::to_value(set)?;
        self.sent = hash(&j);
        self.told(json!({"op": "hear", "forget": true, "frame": frame, "set": j})).map(drop)
    }
    /// The same of a change that a person or an agent makes now, or of a button that is pressed: returns the values that the plug-in set in answer
    /// (`{"pid", "v" | "text", "frame"?}`), also when it heard of the change before because it was drawn, for the project.
    pub fn answer(&mut self, press: Option<&str>, frame: f64, set: &ParamSet) -> Result<Vec<Value>> {
        let l = self.told(json!({"op": "hear", "answer": true, "press": press, "frame": frame, "set": set}))?;
        // (what comes of its answer is the project's to say, and is sent next time)
        self.sent = 0;
        Ok(l)
    }
    fn told(&mut self, mut a: Value) -> Result<Vec<Value>> {
        (a["frames"], a["from"]) = (json!(self.how.frames), json!(self.from));
        let o = self.link.ask(&a, &[], wait()).inspect_err(|_| self.sent = 0)?;
        if let Some(w) = o.get("wants") {
            self.wants = w.clone()
        }
        // (the space of what it makes may be another one whenever its parameters are)
        if o.get("wants").is_some() || !self.plugin.colour.is_empty() {
            self.agree()?
        }
        Ok(o["changes"].as_array().cloned().unwrap_or_default())
    }
    /// Renders frame `frame` (of the clip) from the pictures in to the picture out, which have `scale` pixels per pixel of the project; a transition is
    /// `progress` far. The GPU must be done writing the pictures in.
    pub fn render(&mut self, frame: f64, set: &ParamSet, scale: f64, progress: f64) -> Result<Rendered> {
        self.hear(frame, set)?;
        ensure!(self.mem.is_some(), "no pictures");
        let o = self.link.ask_patiently(&json!({"op": "render", "frame": frame, "frames": self.how.frames, "metal": self.plugin.metal, "scale": scale, "progress": progress}), wait()).inspect_err(|_| self.sent = 0)?;
        let identity = o["identity"].as_str().and_then(|n| self.depths.iter().position(|d| d.0 == n));
        Ok(Rendered { identity, messages: strings(&o["messages"]), persistent: o["persistent"].as_str().unwrap_or("").into() })
    }
    /// What its overlay draws at a frame (`pixel`: pixels of the picture per pixel of the screen).
    pub fn draw(&mut self, frame: f64, set: &ParamSet, pixel: f64) -> Result<Vec<Prim>> {
        self.hear(frame, set)?;
        let o = self.link.ask(&json!({"op": "draw", "frame": frame, "pixel": pixel}), &[], wait()).inspect_err(|_| self.sent = 0)?;
        Ok(serde_json::from_value(o["prims"].clone()).unwrap_or_default())
    }
    /// Gives the pen to the overlay (`phase` down, move, up; `at` in pixels of the picture, y up). Returns whether it took it, the values it set
    /// (`{"pid", "v" | "text", "frame"?}`) and what it draws now.
    pub fn pen(&mut self, phase: &str, at: [f64; 2], frame: f64, set: &ParamSet, pixel: f64) -> Result<(bool, Vec<Value>, Vec<Prim>)> {
        self.hear(frame, set)?;
        let o = self.link.ask(&json!({"op": "pen", "phase": phase, "at": at, "frame": frame, "pixel": pixel}), &[], wait()).inspect_err(|_| self.sent = 0)?;
        let l = o["changes"].as_array().cloned().unwrap_or_default();
        if !l.is_empty() {
            self.sent = 0
        }
        Ok((o["taken"].as_bool().unwrap_or(false), l, serde_json::from_value(o["prims"].clone()).unwrap_or_default()))
    }
}
/// Whose an instance is: an effect (a clip that is generated, the clip that a transition stands at) of a project, in a timeline of this size and rate. What a plug-in
/// was told when it was opened is of that; another timeline, and another project whose effect has the same number, have an instance of their own.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Whose {
    project: String,
    id: u64,
    kind: Kind,
    name: String,
    timeline: (u32, u32, u64, bool),
}
impl Whose {
    pub fn new(project: &str, id: u64, kind: Kind, name: &str, how: &Opened) -> Whose {
        Whose { project: project.into(), id, kind, name: name.into(), timeline: (how.w, how.h, how.rate.to_bits(), how.second) }
    }
    fn is_of(&self, project: &str, id: u64, kind: Kind, name: &str) -> bool {
        (self.id, self.kind) == (id, kind) && self.name == name && self.project == project
    }
}
/// It works for somebody else now: who cannot wait asks again.
#[derive(Copy, Clone, Debug)]
pub struct Busy;
impl std::fmt::Display for Busy {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("the plug-in is making a picture")
    }
}
impl std::error::Error for Busy {}
#[derive(Default)]
struct Pool {
    slots: HashMap<Whose, (Slot, Used)>,
    /// When those that are gone were used last: one that comes back was needed.
    past: HashMap<Whose, u64>,
    turn: u64,
    /// Somebody looks for those that nobody uses.
    watched: bool,
}
#[derive(Copy, Clone)]
struct Used {
    /// In uses of all of them, and by the clock.
    turn: u64,
    at: Instant,
    /// How many uses of others lie between two of it.
    gap: u64,
}
type Slot = Arc<Mutex<Option<Instance>>>;
/// One is passed when this many uses went by and four times what usually lies between two of its own. A cut has one behind it and one ahead; a frame with forty of
/// them has forty.
const PASSED: u64 = 4;
/// One that nobody used for so long ends.
const IDLE: Duration = Duration::from_secs(30);
fn pool() -> &'static Mutex<Pool> {
    static P: std::sync::OnceLock<Mutex<Pool>> = std::sync::OnceLock::new();
    P.get_or_init(Default::default)
}
impl Pool {
    fn slot(&mut self, of: &Whose) -> Slot {
        self.turn += 1;
        let (turn, at) = (self.turn, Instant::now());
        if let Some((s, u)) = self.slots.get_mut(of) {
            *u = Used { turn, at, gap: (turn - u.turn).min(64) };
            return s.clone();
        }
        let gap = self.past.remove(of).map_or(1, |t| (turn - t).min(64));
        // (what is let go of while it still works ends when that is done)
        self.leave(|u| turn - u.turn > PASSED.max(4 * u.gap));
        let s = Slot::default();
        self.slots.insert(of.clone(), (s.clone(), Used { turn, at, gap }));
        if !std::mem::replace(&mut self.watched, true) {
            let _ = std::thread::Builder::new().name("ofx-idle".into()).spawn(watch);
        }
        s
    }
    fn leave(&mut self, is: impl Fn(&Used) -> bool) {
        let gone: Vec<Whose> = self.slots.iter().filter(|(_, (_, u))| is(u)).map(|(k, _)| k.clone()).collect();
        if self.past.len() > 1000 {
            self.past.clear()
        }
        for k in gone {
            if let Some((_, u)) = self.slots.remove(&k) {
                self.past.insert(k, u.turn);
            }
        }
    }
}
fn watch() {
    loop {
        std::thread::sleep(Duration::from_secs(5));
        let mut p = pool().lock();
        // (one that works for longer than that is in use)
        let busy: Vec<Whose> = p.slots.iter().filter(|(_, (s, _))| s.is_locked()).map(|(k, _)| k.clone()).collect();
        for k in busy {
            if let Some((_, u)) = p.slots.get_mut(&k) {
                u.at = Instant::now()
            }
        }
        p.leave(|u| u.at.elapsed() > IDLE);
        if p.slots.is_empty() {
            p.watched = false;
            return;
        }
    }
}
/// Does something with the instance of something that a plug-in draws, which is opened when there is none (`make`). Where it works for somebody else, `patience` says how
/// long that is waited for (None: until it is done); then it is `Busy`. One that crashed or hangs ends here, and its plug-in is blocked.
pub fn with<R>(of: &Whose, patience: Option<Duration>, make: impl FnOnce() -> Result<Instance>, f: impl FnOnce(&mut Instance) -> Result<R>) -> Result<R> {
    let slot = pool().lock().slot(of);
    let mut s = match patience {
        None => slot.lock(),
        Some(d) => slot.try_lock_for(d).ok_or(Busy)?,
    };
    let r = (|| {
        let i = match &mut *s {
            Some(i) => i,
            none => none.insert(make()?),
        };
        f(i)
    })();
    if s.as_ref().is_some_and(|i| i.link.dead()) {
        *s = None
    }
    if let Err(e) = &r
        && let Some(why) = gone(e)
    {
        super::block(&of.name, &why.0)
    }
    r
}
/// Something that a plug-in draws has an instance.
pub fn living(project: &str, effect: u64, kind: Kind, id: &str) -> Vec<Whose> {
    pool().lock().slots.keys().filter(|k| k.is_of(project, effect, kind, id)).cloned().collect()
}
/// The instances that live: effect, plug-in, helper (0: it is working).
pub fn instances() -> Vec<(u64, String, u32)> {
    pool().lock().slots.iter().map(|(k, (s, _))| (k.id, k.name.clone(), s.try_lock().and_then(|i| i.as_ref().map(Instance::pid)).unwrap_or(0))).collect()
}
/// Ends every instance of a plug-in (`ofx:` or not).
pub fn drop_instances(id: &str) {
    let id = id.strip_prefix(pn_model::plugins::OFX).unwrap_or(id);
    let mut p = pool().lock();
    let is = |k: &Whose| k.name.trim_start_matches(pn_model::plugins::OFX) == id;
    p.slots.retain(|k, _| !is(k));
    p.past.retain(|k, _| !is(k))
}
