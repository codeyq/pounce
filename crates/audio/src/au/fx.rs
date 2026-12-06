//! A plug-in as an effect of the mixer.
//!
//! Blocks of `HOP` frames, on a fixed grid of the timeline, go to the helper and come back; `HOP` frames and what the plug-in itself is late
//! are the latency, which the mixer compensates by reading ahead. While the helper is opening, and after it crashed or hung, the sound passes
//! unchanged (equally late), and `faults` says so. So it does for a block that is no sound (the plug-in said an error, or gave numbers that are
//! none or louder than any sound): that block is left out, and the plug-in goes on. A render (any thread that is not the mix thread of the player)
//! waits for the plug-in and fails when it does.
use super::link::{Link, Trouble};
use super::wire::{EVENTS, Event, HOP};
use super::{OPEN, learn, learnt, probe};
use crate::dsp::delay::Smooth;
use crate::dsp::{Block, CH, Q};
use crate::fx::{Fx, FxCtx};
use crate::live::LiveSet;
use crossbeam_channel::{Receiver, Sender, bounded};
use parking_lot::Mutex;
use pn_base::{Context, Result, logw};
use pn_model::{ParamSchema, ParamSet};
use std::cell::Cell;
use std::sync::OnceLock;
use std::time::Duration;

thread_local! { static REALTIME: Cell<bool> = const { Cell::new(false) }; }
/// This thread makes sound for a device: plug-ins are opened elsewhere and not waited for.
pub fn realtime_thread() {
    REALTIME.set(true)
}
pub(crate) fn is_realtime() -> bool {
    REALTIME.get()
}
/// Longest wait for one block while playing; the player mixes about 60 ms ahead.
const PATIENCE: Duration = Duration::from_millis(25);

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct PluginFault {
    /// Effect id, "au:...".
    pub effect: String,
    pub problem: String,
}
fn log() -> &'static Mutex<Vec<PluginFault>> {
    static L: OnceLock<Mutex<Vec<PluginFault>>> = OnceLock::new();
    L.get_or_init(Default::default)
}
/// What went wrong with plug-ins since the last call with `clear`.
pub fn faults(clear: bool) -> Vec<PluginFault> {
    let mut l = log().lock();
    if clear { std::mem::take(&mut *l) } else { l.clone() }
}
fn report(effect: &str, problem: String, block: bool) {
    logw!("audio", "{effect}: {problem}");
    // a VST3 plug-in that crashed or hung is kept out until it is looked at again
    if block && effect.starts_with(pn_model::plugins::VST3) {
        crate::vst3::block(effect, &problem);
    }
    let mut l = log().lock();
    if !l.iter().any(|f| f.effect == effect && f.problem == problem) {
        l.push(PluginFault { effect: effect.into(), problem });
        let n = l.len();
        l.drain(..n.saturating_sub(64));
    }
}
/// What went wrong while somebody listens.
#[derive(Copy, Clone)]
enum Live {
    Crashed,
    Slow,
    /// One block was no sound.
    Block,
    /// Blocks are no sound, one after the other.
    Blocks,
    /// It is late by another number of frames.
    Moves,
    Other,
}
const MOVES: &str = "the plug-in changed its latency while it played; its delay moves where it is quiet next";
/// Reports of the mix thread, which must not wait for a lock.
fn mailbox() -> &'static Sender<(&'static str, Live)> {
    static S: OnceLock<Sender<(&'static str, Live)>> = OnceLock::new();
    S.get_or_init(|| {
        let (tx, rx) = bounded::<(&'static str, Live)>(64);
        let _ = std::thread::Builder::new().name("au-reports".into()).spawn(move || {
            while let Ok((id, what)) = rx.recv() {
                let says = match what {
                    Live::Crashed => "the plug-in crashed; its effect is off until it is open again",
                    Live::Slow => "the plug-in does not keep up; its effect is off until it is open again",
                    Live::Block => "the plug-in gave a block that is no sound; it was left out",
                    Live::Blocks => "the plug-in gives what is no sound; its effect is off until it is open again",
                    Live::Moves => MOVES,
                    Live::Other => "the plug-in failed; its effect is off until it is open again",
                };
                report(id, says.into(), matches!(what, Live::Crashed));
            }
        });
        tx
    })
}
/// One that was too slow was crashing (found out when its process had ended).
pub(super) fn crashed(kind: &'static str) {
    let _ = mailbox().try_send((kind, Live::Crashed));
}
fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}
/// Frames: plug-ins tell seconds, often in single precision, and mean whole frames.
fn whole(seconds: f64, rate: f64) -> usize {
    (seconds * rate).round().max(0.0) as usize
}
/// What a plug-in needs to be opened (again).
#[derive(Clone)]
struct Plan {
    id: String,
    rate: u32,
    state: Option<Vec<u8>>,
    /// Values of the parameters.
    values: Vec<(u32, f32)>,
    /// Frames its output is later than it says.
    off: i32,
    /// The effect that it plays, by its id in the project, and its type; 0: nobody sees it.
    effect: pn_base::Id,
    kind: &'static str,
    /// Its second input hears another track.
    keyed: bool,
}
impl Plan {
    fn late(&self, seconds: f64) -> usize {
        (whole(seconds, self.rate as f64) as i64 + self.off as i64).max(0) as usize
    }
}
fn open(p: &Plan) -> Result<(Box<Link>, f64)> {
    let mut l = Link::start_for(OPEN, p.effect, if p.kind.is_empty() { &p.id } else { p.kind })?;
    l.open(&super::address(&p.id)?, p.rate, p.state.as_deref())?;
    // buffers grow here and not in the mix thread
    let (x, mut y, mut z) = ([0.0f32; HOP], [0.0f32; HOP], [0.0f32; HOP]);
    let ev: Vec<Event> = p.values.iter().map(|v| Event { frame: 0, id: v.0, value: v.1 }).take(EVENTS).collect();
    match l.process_keyed(&x, &x, p.keyed.then_some([&x, &x]), &ev, &mut y, &mut z, OPEN) {
        // (one that has no sound for its first block has not failed)
        Ok(()) | Err(Trouble::Block(_)) => {}
        Err(e) => return Err(e.into()),
    }
    // with these values it may be another one than when it was opened
    let latency = l.info()?.latency;
    l.reset()?;
    Ok((Box::new(l), latency))
}
struct Par {
    /// Index in the live set; the plug-in's parameter; the value of choice 0.
    slot: usize,
    id: u32,
    base: f32,
    last: f32,
}
pub struct PluginFx {
    kind: &'static str,
    plan: Plan,
    state_hash: u64,
    link: Option<Box<Link>>,
    coming: Option<Receiver<Result<(Box<Link>, f64)>>>,
    wait: bool,
    tries: u8,
    failed: Option<String>,
    par: Vec<Par>,
    mix_slot: Option<usize>,
    x: [Vec<f32>; CH],
    /// What its second input hears (empty: nothing but the sound itself).
    k: [Vec<f32>; CH],
    y: [Vec<f32>; CH],
    fill: usize,
    events: Vec<Event>,
    /// Brings the plug-in's latency to whole quanta.
    pad: [Vec<f32>; CH],
    pad_at: usize,
    dry: Vec<Block>,
    /// Mix of the same time as `dry`.
    mixes: Vec<f32>,
    dry_at: usize,
    wet: Smooth,
    /// Blocks until the output of the plug-in is complete after it (re)started.
    warm: usize,
    /// Quanta for which it gave no sound; blocks without one in a row.
    none: usize,
    bad: usize,
    /// It said that it is late by another number of frames; blocks without sound since; how many frames, where this latency has no room for them.
    moving: bool,
    still: usize,
    grown: Option<usize>,
    latency: usize,
    tail: usize,
    /// An instrument: what it plays is added to what passes.
    instrument: bool,
    /// Notes it plays, at samples of the timeline: start, end, channel, pitch, velocity; by their start.
    notes: Vec<(i64, i64, u8, u8, f32)>,
    /// The next note to begin; notes that sound, by their end.
    next: usize,
    sounding: std::collections::BinaryHeap<std::cmp::Reverse<(i64, u8, u8)>>,
}
/// The notes of an effect (`notes`: what its score held when it was chosen), at a rate.
fn notes(text: &str, rate: f64) -> Vec<(i64, i64, u8, u8, f32)> {
    let Ok(v) = serde_json::from_str::<Vec<pn_model::score::Note>>(text) else { return vec![] };
    let r = rate as i64;
    let mut n: Vec<(i64, i64, u8, u8, f32)> = v.iter().map(|n| (n.t.to_scale(r), (n.t + n.dur).to_scale(r), n.channel & 0xF, n.note & 0x7F, n.velocity.min(127) as f32 / 127.0)).collect();
    n.sort_by_key(|x| (x.0, x.3));
    n
}
impl PluginFx {
    pub fn create(rate: f64, s: &'static ParamSchema, v: &ParamSet) -> Box<dyn Fx> {
        Self::with(s.id, rate, s, v, v.text("state"), "mix", 0, &|id| id.strip_prefix('p').and_then(|n| n.parse().ok()))
    }
    /// `mix`: the parameter that mixes dry and wet; `off`: frames the unit is later than it says; `number` tells which parameter of the plug-in a parameter of the table is.
    pub(crate) fn with(kind: &'static str, rate: f64, s: &'static ParamSchema, v: &ParamSet, state: &str, mix: &str, off: i32, number: &dyn Fn(&str) -> Option<u32>) -> Box<dyn Fx> {
        let wait = !REALTIME.get();
        let id = kind.strip_prefix(pn_model::plugins::AU).unwrap_or(kind).to_string();
        let known = if wait { probe(&id, false).ok() } else { super::known(&id) };
        let base = |n: u32| known.as_ref().and_then(|k| k.params.iter().find(|p| p.id == n)).filter(|p| p.choices.len() > 1 && !p.toggle).map_or(0.0, |p| p.min);
        let par: Vec<Par> = s.defs.iter().enumerate().filter_map(|(slot, d)| number(d.id).map(|n| Par { slot, id: n, base: base(n), last: f32::NAN })).collect();
        let t = pn_base::Time::ZERO;
        let values = par.iter().map(|p| (p.id, v.f(s, p.slot, t) + p.base)).collect();
        let plan = Plan { id, rate: rate as u32, state: (!state.is_empty()).then(|| pn_base::base64_decode(state).ok()).flatten(), values, off, effect: 0, kind, keyed: s.def(pn_model::duck::FX_KEY).is_some() && pn_model::duck::named(v, pn_model::duck::FX_KEY).is_some() };
        let state_hash = hash(state);
        let frames = |s: f64| whole(s, rate);
        let late = learnt(kind, state_hash, rate as u32).map(|f| f as usize);
        let late = late.unwrap_or_else(|| known.as_ref().map_or(0, |k| plan.late(k.latency)));
        let mut fx = PluginFx {
            kind,
            state_hash,
            link: None,
            coming: None,
            wait,
            tries: 0,
            failed: known.as_ref().map(|k| k.problem.clone()).filter(|p| !p.is_empty()),
            mix_slot: s.find(mix),
            x: [vec![0.0; HOP], vec![0.0; HOP]],
            k: std::array::from_fn(|_| if plan.keyed { vec![0.0; HOP] } else { vec![] }),
            y: [vec![0.0; HOP], vec![0.0; HOP]],
            fill: 0,
            events: Vec::with_capacity(EVENTS),
            pad: [vec![], vec![]],
            pad_at: 0,
            dry: vec![],
            mixes: vec![],
            dry_at: 0,
            wet: Smooth::new(rate, 0.02),
            warm: 0,
            none: 0,
            bad: 0,
            moving: false,
            still: 0,
            grown: None,
            latency: 0,
            tail: known.as_ref().map_or(0, |k| frames(k.tail)),
            instrument: known.as_ref().is_some_and(|k| k.instrument),
            notes: notes(v.text("notes"), rate),
            next: 0,
            sounding: std::collections::BinaryHeap::with_capacity(512),
            par,
            plan,
        };
        fx.sizes(late);
        // (one that plays is opened when it is known which effect it is)
        if fx.failed.is_none() && wait {
            fx.start();
        }
        Box::new(fx)
    }
    /// `late`: frames the plug-in is late.
    fn sizes(&mut self, late: usize) {
        let total = (HOP + late).next_multiple_of(Q);
        let pad = total - HOP - late;
        // (with room for a plug-in that is less late later)
        self.pad = std::array::from_fn(|_| {
            let mut v = Vec::with_capacity(total);
            v.resize(pad, 0.0);
            v
        });
        self.pad_at = 0;
        self.dry = vec![Block::ZERO; total / Q];
        self.mixes = vec![1.0; total / Q];
        self.dry_at = 0;
        self.latency = total;
    }
    fn start(&mut self) {
        self.tries += 1;
        let plan = self.plan.clone();
        if self.wait {
            match open(&plan) {
                Ok((l, late)) => {
                    let late = self.plan.late(late);
                    learn(self.kind, self.state_hash, self.plan.rate, late as u32);
                    self.sizes(late);
                    self.link = Some(l);
                }
                Err(e) => {
                    let e = format!("{e:#}");
                    report(self.kind, e.clone(), hung_or_crashed(&e));
                    self.failed = Some(e);
                }
            }
            return;
        }
        mailbox();
        let (tx, rx) = bounded(1);
        self.coming = Some(rx);
        let kind = self.kind;
        let _ = std::thread::Builder::new().name("au-open".into()).spawn(move || {
            let r = open(&plan);
            if let Err(e) = &r {
                let e = format!("{e:#}");
                let block = hung_or_crashed(&e);
                report(kind, e, block);
            }
            let _ = tx.try_send(r);
        });
    }
    /// The plug-in has come (mix thread: without waiting).
    fn arrive(&mut self) {
        let Some(r) = self.coming.as_ref().and_then(|c| c.try_recv().ok()) else { return };
        self.coming = None;
        match r {
            Ok((l, late)) => {
                let late = self.plan.late(late);
                if (HOP + late).next_multiple_of(Q) != self.latency || self.pad[0].len() != self.latency - HOP - late {
                    // the mixer has to know: the next edit or start takes it up
                    learn(self.kind, self.state_hash, self.plan.rate, late as u32);
                }
                self.link = Some(l);
                self.par.iter_mut().for_each(|p| p.last = f32::NAN);
                self.warm = self.latency / HOP + 2;
            }
            Err(_) => self.failed = Some("the plug-in does not open".into()),
        }
    }
    /// The notes that begin and end in the quantum whose input begins at timeline sample `t`.
    fn play(&mut self, t: i64) {
        let end = t + Q as i64;
        while let Some(std::cmp::Reverse((e, ch, pitch))) = self.sounding.peek().copied() {
            if e >= end || self.events.len() >= EVENTS {
                break;
            }
            self.sounding.pop();
            self.events.push(Event { frame: super::wire::NOTE | (self.fill + (e - t).max(0) as usize) as u32, id: (ch as u32) << 8 | pitch as u32, value: 0.0 });
        }
        while let Some(&(s, e, ch, pitch, vel)) = self.notes.get(self.next) {
            if s >= end || self.events.len() >= EVENTS {
                break;
            }
            self.next += 1;
            if s < t {
                continue;
            }
            self.events.push(Event { frame: super::wire::NOTE | (self.fill + (s - t) as usize) as u32, id: (ch as u32) << 8 | pitch as u32, value: vel.max(1.0 / 127.0) });
            if self.sounding.len() < self.sounding.capacity() {
                self.sounding.push(std::cmp::Reverse((e.max(s + 1), ch, pitch)));
            }
        }
    }
    fn exchange(&mut self) {
        let Some(l) = &mut self.link else { return };
        let [xl, xr] = &self.x;
        let [yl, yr] = &mut self.y;
        let key = self.plan.keyed.then(|| [&self.k[0][..], &self.k[1][..]]);
        let e = l.process_keyed(xl, xr, key, &self.events, yl, yr, if self.wait { OPEN } else { PATIENCE });
        self.events.clear();
        let Err(e) = e else {
            self.bad = 0;
            if self.moving || self.link.as_ref().is_some_and(|l| l.moves()) {
                self.move_delay()
            }
            return;
        };
        // what it gave is heard in the next quanta (and in one more, where its latency is no whole number of them): they are the dry sound
        self.none = HOP / Q + !self.pad[0].is_empty() as usize;
        self.bad += 1;
        if self.wait {
            // a render does not deliver what is another sound than it should be
            let hung = matches!(e, Trouble::Crashed(_) | Trouble::Slow(_));
            if !matches!(e, Trouble::Block(_)) {
                self.link = None;
            }
            let e = format!("{:#}", pn_base::AnyError::from(e));
            if self.failed.is_none() {
                report(self.kind, e.clone(), hung);
                self.failed = Some(e);
            }
            return;
        }
        let what = match e {
            Trouble::Block(_) if self.bad * HOP < self.plan.rate as usize => {
                if self.bad == 1 {
                    let _ = mailbox().try_send((self.kind, Live::Block));
                }
                return;
            }
            Trouble::Block(_) => Live::Blocks,
            Trouble::Crashed(_) => Live::Crashed,
            Trouble::Slow(_) => {
                l.too_slow(self.kind);
                Live::Slow
            }
            Trouble::Other(_) => Live::Other,
        };
        self.link = None;
        self.bad = 0;
        self.failed = Some(String::new());
        let _ = mailbox().try_send((self.kind, what));
    }
}
impl PluginFx {
    /// Its latency is another one: what is in it is lost when that is taken up, and what comes out stands elsewhere. So it waits for a moment in which nothing is.
    fn move_delay(&mut self) {
        if !std::mem::replace(&mut self.moving, true) {
            if self.wait {
                report(self.kind, MOVES.into(), false)
            } else {
                let _ = mailbox().try_send((self.kind, Live::Moves));
            }
        }
        let quiet = self.x.iter().chain(&self.y).flatten().all(|v| v.abs() < 1e-5);
        self.still = if quiet { self.still + 1 } else { 0 };
        if self.still < self.latency / HOP + 2 {
            return;
        }
        (self.moving, self.still) = (false, 0);
        let Some(Ok(n)) = self.link.as_mut().map(|l| l.late(if self.wait { OPEN } else { PATIENCE })) else { return };
        let late = (n as i64 + self.plan.off as i64).max(0) as usize;
        self.par.iter_mut().for_each(|p| p.last = f32::NAN);
        learn(self.kind, self.state_hash, self.plan.rate, late as u32);
        match self.latency.checked_sub(HOP + late) {
            Some(pad) => {
                for p in &mut self.pad {
                    p.clear();
                    p.resize(pad, 0.0);
                }
                self.pad_at = 0;
            }
            // (the mixer makes room)
            None => self.grown = Some(late),
        }
    }
}
/// What `link` says of a plug-in that is to be kept out (its opening has words alone).
fn hung_or_crashed(e: &str) -> bool {
    e.contains("crashed") || e.contains("does not answer")
}
impl Fx for PluginFx {
    fn belongs(&mut self, effect: pn_base::Id) {
        let first = self.plan.effect == 0;
        self.plan.effect = effect;
        if !self.wait && first && self.failed.is_none() && self.tries == 0 {
            self.start();
        }
    }
    fn latency(&self) -> usize {
        self.latency
    }
    fn ahead(&self) -> usize {
        self.latency
    }
    fn outgrown(&self) -> bool {
        self.grown.is_some()
    }
    fn grow(&mut self) {
        if let Some(late) = self.grown.take() {
            self.sizes(late)
        }
    }
    fn settle(&self, _: &LiveSet) -> usize {
        self.tail.max(self.plan.rate as usize / 4) + self.latency
    }
    fn reset(&mut self, c: &FxCtx) {
        for v in self.x.iter_mut().chain(&mut self.k).chain(&mut self.y).chain(&mut self.pad) {
            v.fill(0.0);
        }
        self.dry.fill(Block::ZERO);
        let mix = self.mix_slot.map_or(1.0, |i| c.p.f(i) * 0.01).clamp(0.0, 1.0);
        self.mixes.fill(mix);
        self.dry_at = 0;
        self.pad_at = 0;
        self.events.clear();
        self.par.iter_mut().for_each(|p| p.last = f32::NAN);
        self.fill = (c.sample + self.latency as i64).rem_euclid(HOP as i64) as usize;
        self.wet.reset();
        self.warm = 0;
        (self.none, self.bad, self.still) = (0, 0, 0);
        let t = c.sample + self.latency as i64;
        self.next = self.notes.partition_point(|n| n.0 < t);
        self.sounding.clear();
        if let Some(l) = &mut self.link
            && let Err(e) = l.reset()
        {
            self.link = None;
            self.failed = Some(format!("{e:#}"));
        }
    }
    fn process(&mut self, b: &mut Block, c: &FxCtx) {
        self.arrive();
        for p in &mut self.par {
            let v = c.p.f(p.slot) + p.base;
            if v != p.last && self.events.len() < EVENTS {
                p.last = v;
                self.events.push(Event { frame: self.fill as u32, id: p.id, value: v });
            }
        }
        if !self.notes.is_empty() {
            self.play(c.sample + self.latency as i64);
        }
        let dry = std::mem::replace(&mut self.dry[self.dry_at], *b);
        let mix = self.mix_slot.map_or(1.0, |i| c.p.f(i) * 0.01).clamp(0.0, 1.0);
        let mix = std::mem::replace(&mut self.mixes[self.dry_at], mix);
        self.dry_at = (self.dry_at + 1) % self.dry.len();
        let at = self.fill;
        let mut wet = Block::ZERO;
        for ch in 0..CH {
            self.x[ch][at..at + Q].copy_from_slice(&b.ch[ch]);
            if self.plan.keyed {
                self.k[ch][at..at + Q].copy_from_slice(&c.key.unwrap_or(&Block::ZERO).ch[ch]);
            }
            wet.ch[ch].copy_from_slice(&self.y[ch][at..at + Q]);
        }
        // (before the next block comes)
        let none = self.none > 0;
        self.none -= none as usize;
        self.fill += Q;
        if self.fill == HOP {
            self.fill = 0;
            self.exchange();
            self.warm = self.warm.saturating_sub(1);
        }
        let n = self.pad[0].len();
        if n > 0 {
            for i in 0..Q {
                for ch in 0..CH {
                    wet.ch[ch][i] = std::mem::replace(&mut self.pad[ch][self.pad_at], wet.ch[ch][i]);
                }
                self.pad_at = (self.pad_at + 1) % n;
            }
        }
        let on = self.link.is_some() && self.warm == 0;
        // a plug-in that is gone has left no sound: its part falls at once, the dry part comes in quickly. One that left a block out comes back as it began
        let (a, z) = if none {
            self.wet.set(0.0)
        } else if self.failed.is_some() && self.link.is_none() {
            (0.0, 0.0)
        } else {
            self.wet.step(if on { mix } else { 0.0 })
        };
        if self.instrument {
            // (what it plays beside what passes, at the level of its mix)
            *b = dry;
            for ch in 0..CH {
                for i in 0..Q {
                    b.ch[ch][i] += wet.ch[ch][i] * (a + (z - a) * i as f32 / Q as f32);
                }
            }
        } else if a == 1.0 && z == 1.0 {
            *b = wet;
            return;
        } else {
            *b = dry;
            b.crossfade(&wet, a, z);
        }
        if self.failed.is_some() && self.link.is_none() && !self.wait && self.coming.is_none() && self.tries < 3 {
            self.failed = None;
            self.wet.reset();
            self.start();
        }
    }
    fn fault(&self) -> Option<&str> {
        self.failed.as_deref()
    }
}
/// A block through a plug-in, outside of any mixer (tests, analysis): interleaved stereo, aligned with the input.
pub fn process_whole(id: &str, rate: u32, state: Option<&[u8]>, values: &[(u32, f32)], x: &[f32]) -> Result<Vec<f32>> {
    let (mut l, late) = open(&Plan { id: id.into(), rate, state: state.map(<[u8]>::to_vec), values: values.to_vec(), off: 0, effect: 0, kind: "", keyed: false })?;
    let late = whole(late, rate as f64);
    let frames = x.len() / 2;
    let mut out = Vec::with_capacity(x.len() + 4 * HOP);
    let at = |i: usize, c: usize| x.get(2 * i + c).copied().unwrap_or(0.0);
    let ev: Vec<Event> = values.iter().map(|v| Event { frame: 0, id: v.0, value: v.1 }).collect();
    let mut n = 0;
    while n < frames + late {
        let a: Vec<f32> = (0..HOP).map(|i| at(n + i, 0)).collect();
        let b: Vec<f32> = (0..HOP).map(|i| at(n + i, 1)).collect();
        let (mut y, mut z) = ([0.0f32; HOP], [0.0f32; HOP]);
        l.process(&a, &b, if n == 0 { &ev } else { &[] }, &mut y, &mut z, OPEN)?;
        out.extend(y.iter().zip(&z).flat_map(|p| [*p.0, *p.1]));
        n += HOP;
    }
    out.drain(..late * 2);
    out.truncate(frames * 2);
    Ok(out)
}
