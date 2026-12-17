//! Realtime playback: a mix-ahead thread renders into a lock-free ring, the device callback only copies, fades and counts. The player is the
//! master clock for picture sync: positions are derived from the presentation time of the device callbacks.
use crate::device::ports::{Ports, Running, Setup, pair_of};
use crate::device::{self, DeviceInfo, host_time_ns};
use crate::dsp::wsola::Wsola;
use crate::listen::{Ear, Listen};
use crate::meter::MeterFrame;
use crate::mixer::{Mixer, RenderOpts};
use crate::ring::{Cell3, Ring};
use crate::source::{Assets, announce};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, unbounded};
use parking_lot::Mutex;
use pn_base::{Id, Result, Time, logi, logw};
use pn_model::{Project, Sequence};
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering::*};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub enum DeviceChoice {
    /// Follow the system default output, also when it changes.
    Default,
    /// Stay on this device; falls back to silence while it is unplugged.
    Uid(String),
    /// No sound, real-time clock (headless).
    Null,
    /// No sound, driven by `Player::pump` (tests).
    Manual,
}
#[derive(Clone, Debug)]
pub struct PlayerConfig {
    pub rate: u32,
    pub device: DeviceChoice,
    /// Seconds mixed ahead of the device. Edits are heard after this time plus the device latency.
    pub lead: f64,
    pub opts: RenderOpts,
    /// Monitoring offsets, see `Player::set_offsets`.
    pub offsets: BTreeMap<String, f64>,
    /// See `Player::set_outputs`.
    pub buffer: u32,
    pub pairs: BTreeMap<String, [u32; 2]>,
    pub ports: Ports,
}
impl Default for PlayerConfig {
    fn default() -> Self {
        PlayerConfig { rate: 48000, device: DeviceChoice::Default, lead: 0.06, opts: RenderOpts::default(), offsets: BTreeMap::new(), buffer: 0, pairs: BTreeMap::new(), ports: Ports::default() }
    }
}
/// Longest monitoring offset, milliseconds.
pub const OFFSET_MAX: f64 = 500.0;
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct PlayerStats {
    /// Times the callback ran out of audio while playing.
    pub underruns: u64,
    pub callbacks: u64,
    /// Frames mixed but not yet played.
    pub queued: u64,
    /// Share of realtime the mix thread needs (smoothed).
    pub load: f32,
    /// None while no device is open (silent clock).
    pub device: Option<DeviceInfo>,
}

// ------------------------------------------------------------------ shared state
/// Maps ring frames to timeline samples: from `frame` on, position = t + (f - frame) * speed, wrapped into the loop.
#[derive(Clone, Copy, Debug)]
struct Mark {
    frame: u64,
    t: f64,
    speed: f64,
}
const MARKS: usize = 32;
/// Longest delay of a start by files that are still being opened or conformed.
const OPEN_WAIT: Duration = Duration::from_millis(250);
/// The pitch is kept up to this speed; what is faster is silent.
const FASTEST: f64 = 16.0;
/// Seconds within which a place that a speed was wanted from counts as passed.
const PASSED: f64 = 0.25;
const FADE: f32 = 1.0 / 240.0;
const BLOCK: usize = 512;
const RING: usize = 1 << 15;
struct Shared {
    rate: u32,
    ring: Ring,
    /// Frames below this index belong to a cancelled position.
    discard: AtomicU64,
    playing: AtomicBool,
    /// The callback may expect a continuous supply (otherwise running dry is normal).
    expect: AtomicBool,
    volume: AtomicU32,
    underruns: AtomicU64,
    callbacks: AtomicU64,
    load: AtomicU32,
    /// (host ns, ring frame, valid) of the last callback that played something.
    anchor: Cell3,
    marks: [Cell3; MARKS],
    mark_count: AtomicU64,
    /// Loop range in samples (start, end), end = 0 when off.
    looped: Cell3,
    /// Monitoring offset of the device in frames, and how many frames of it the picture of this start waits for the sound (the sound of one that
    /// is negative waits for the picture: silence is queued before it).
    offset: AtomicI64,
    shift: AtomicI64,
    /// The speed at which it plays, f64 bits.
    speed: AtomicU64,
    /// Position while stopped and until the last transport command has taken effect, f64 bits of timeline samples.
    rest: AtomicU64,
    /// Transport commands issued, and the newest one the mix thread has carried out.
    epoch: AtomicU64,
    live: AtomicU64,
    meters: Vec<Mutex<(u64, MeterFrame)>>,
    meter_count: AtomicU64,
    listen: Arc<Listen>,
}
impl Shared {
    fn push_mark(&self, m: Mark) {
        let n = self.mark_count.load(Relaxed);
        self.marks[n as usize % MARKS].set([m.frame, m.t.to_bits(), m.speed.to_bits()]);
        self.mark_count.store(n + 1, Release);
    }
    fn timeline(&self, frame: f64) -> Option<f64> {
        let n = self.mark_count.load(Acquire);
        for k in 0..n.min(MARKS as u64) {
            let [f, t, v] = self.marks[(n - 1 - k) as usize % MARKS].get();
            if f as f64 <= frame + 0.5 || k + 1 == n.min(MARKS as u64) {
                let t = f64::from_bits(t) + (frame - f as f64).max(0.0) * f64::from_bits(v);
                return Some(self.wrap(t, f64::from_bits(v)));
            }
        }
        None
    }
    fn wrap(&self, t: f64, speed: f64) -> f64 {
        let [a, b, _] = self.looped.get();
        let (a, b) = (a as i64 as f64, b as i64 as f64);
        if b <= a {
            return t;
        }
        if (speed > 0.0 && t >= b) || (speed < 0.0 && t < a) { a + (t - a).rem_euclid(b - a) } else { t }
    }
    /// The last transport command is in force.
    fn settled(&self) -> bool {
        self.live.load(Acquire) == self.epoch.load(Acquire)
    }
    fn position(&self, host: u64) -> f64 {
        self.place(host, false).0
    }
    /// The position, and whether it goes on by itself: it stands until what was begun last is heard, and while there is nothing to hear. `on`: what is not mixed yet will be, as long as
    /// it plays.
    fn place(&self, host: u64, on: bool) -> (f64, bool) {
        if self.settled() && self.playing.load(Acquire) {
            let [h, f, ok] = self.anchor.get();
            let first = self.discard.load(Acquire);
            // until a callback has played something of it, the new position has not sounded; an older anchor says nothing about it
            let frame = if ok == 0 || f < first { first as f64 } else { f as f64 + (host as f64 - h as f64) * 1e-9 * self.rate as f64 };
            let end = self.ring.written() as f64;
            let last = if on && self.expect.load(Acquire) { f64::MAX } else { end };
            let heard = frame.max(first as f64).min(last) - self.shift.load(Acquire) as f64;
            if let Some(t) = self.timeline(heard.max(first as f64)) {
                return (t, heard > first as f64 && frame < end);
            }
        }
        (f64::from_bits(self.rest.load(Acquire)), false)
    }
    /// A transport command is issued: from now on the position is `at` until it takes effect.
    fn issue(&self, at: f64) -> u64 {
        self.rest.store(at.to_bits(), Release);
        self.epoch.fetch_add(1, AcqRel) + 1
    }
    fn publish(&self, frame: u64, m: &MeterFrame) {
        let n = self.meter_count.load(Relaxed);
        if let Some(mut s) = self.meters[n as usize % self.meters.len()].try_lock() {
            s.0 = frame;
            s.1.clone_from(m);
            drop(s);
            self.meter_count.store(n + 1, Release);
        }
    }
}

// ------------------------------------------------------------------ realtime side
/// Lives in the device callback: no allocation, no locks, no system calls.
struct Reader {
    sh: Arc<Shared>,
    gain: f32,
    volume: f32,
    starved: bool,
    ear: Ear,
}
impl Reader {
    fn new(sh: Arc<Shared>) -> Reader {
        let volume = f32::from_bits(sh.volume.load(Relaxed));
        let ear = Ear::new(sh.rate);
        Reader { sh, gain: 0.0, volume, starved: false, ear }
    }
    /// One frame of a fade to silence, over 5 ms or what is left of the supply.
    fn fade_out(&mut self, rd: u64, end: u64, out: &mut [f32]) {
        self.gain = (self.gain - FADE.max(self.gain / (end - rd) as f32)).max(0.0);
        let f = self.sh.ring.get(rd);
        out[0] = f[0] * self.gain;
        out[1] = f[1] * self.gain;
    }
    fn render(&mut self, out: &mut [f32], host: u64) {
        let sh = self.sh.clone();
        let sh = &*sh;
        let n = out.len() / 2;
        sh.callbacks.fetch_add(1, Relaxed);
        let playing = sh.playing.load(Acquire);
        let mut rd = sh.ring.consumed();
        let at = |i: usize| host + (i as u64 * 1_000_000_000) / sh.rate as u64;
        let mut anchored = false;
        let mut i = 0;
        while i < n {
            let wr = sh.ring.written();
            let discard = sh.discard.load(Acquire);
            if rd < discard {
                // cancelled audio: fade out what is sounding, then jump to the new position
                if self.gain > 0.0 && rd < wr.min(discard) {
                    self.fade_out(rd, wr.min(discard), &mut out[2 * i..2 * i + 2]);
                    rd += 1;
                    i += 1;
                    continue;
                }
                rd = discard;
                self.gain = 0.0;
                anchored = false;
                continue;
            }
            if !playing {
                if self.gain > 0.0 && rd < wr {
                    self.fade_out(rd, wr, &mut out[2 * i..2 * i + 2]);
                    rd += 1;
                    i += 1;
                    continue;
                }
                self.gain = 0.0;
                break;
            }
            if rd >= wr {
                if sh.expect.load(Acquire) && !self.starved {
                    sh.underruns.fetch_add(1, Relaxed);
                }
                self.starved = true;
                self.gain = 0.0;
                break;
            }
            self.starved = false;
            if !anchored {
                anchored = true;
                sh.anchor.set([at(i), rd, 1]);
            }
            // when the supply ends inside this buffer, land softly
            let have = (wr - rd) as usize;
            let k = have.min(n - i);
            let dry = have < n - i;
            for j in 0..k {
                let f = sh.ring.get(rd + j as u64);
                let mut g = self.gain;
                if dry && k - j < 96 {
                    g *= (k - j) as f32 / 96.0;
                }
                out[2 * (i + j)] = f[0] * g;
                out[2 * (i + j) + 1] = f[1] * g;
                self.gain = (self.gain + FADE).min(1.0);
            }
            rd += k as u64;
            i += k;
            if dry {
                // landed: whatever arrives later fades in, even within this buffer
                self.gain = 0.0;
                if sh.expect.load(Acquire) {
                    sh.underruns.fetch_add(1, Relaxed);
                }
                self.starved = true;
            }
        }
        out[2 * i..].fill(0.0);
        sh.ring.set_consumed(rd);
        let to = f32::from_bits(sh.volume.load(Relaxed));
        let (v0, d) = (self.volume, (to - self.volume) / n.max(1) as f32);
        if v0 != 1.0 || d != 0.0 {
            for (j, f) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let v = v0 + d * j as f32;
                f[0] *= v;
                f[1] *= v;
            }
        }
        self.volume = to;
        self.ear.process(&sh.listen, out, host);
    }
}

// ------------------------------------------------------------------ mix thread
enum Cmd {
    /// Transport commands carry their number.
    Play {
        from: i64,
        speed: f64,
        epoch: u64,
    },
    /// Another speed, from a place of the timeline on (samples).
    Speed {
        speed: f64,
        at: f64,
    },
    Pause(u64),
    Scrub(i64, u64),
    Project(Arc<Project>, Arc<Sequence>),
    /// Takes up the project although nothing plays: its plug-ins open.
    Prepare,
    ResetLoudness,
    /// A bus that is heard instead of the main output (0: that).
    Listen(Id),
    /// Layers that are heard instead of their tracks.
    Audition(Vec<(Id, Id)>),
    Quit,
}
#[derive(PartialEq, Clone, Copy)]
enum Mode {
    Idle,
    Play,
    Scrub,
}
/// Plays the mix backwards: chunks are rendered forwards, reversed and joined by short crossfades.
struct Reverse {
    /// Timeline sample just above the next chunk.
    top: i64,
    buf: Vec<f32>,
    l: Vec<f32>,
    r: Vec<f32>,
    at: usize,
    tail: Vec<[f32; 2]>,
}
const REV: usize = 8192;
const REV_X: usize = 256;
struct MixThread {
    sh: Arc<Shared>,
    rx: Receiver<Cmd>,
    mixer: Mixer,
    assets: Arc<dyn Assets>,
    opts: RenderOpts,
    doc: Option<(Arc<Project>, Arc<Sequence>)>,
    mode: Mode,
    speed: f64,
    /// Next timeline sample to mix.
    pos: i64,
    lead: u64,
    /// Options only so that they can be lent out while `self` feeds them.
    wsola: Option<Wsola>,
    /// The sound goes through it (at the speed 1 too, when it has had another one since it began).
    warped: bool,
    /// What the position is counted from, and a speed that is wanted from somewhere on.
    mark: Mark,
    wanted: Option<(f64, f64)>,
    /// Frames of the ring at which the sound takes another speed: those of the position, and behind them what the sound waits.
    turns: VecDeque<(u64, f64)>,
    held: u64,
    rev: Reverse,
    inter: Vec<f32>,
    /// Frames of silence to queue before the sound, and the fade-in of what follows them.
    hold: u64,
    rise: f32,
}
impl MixThread {
    fn run(mut self) {
        device::promote_thread(10.0, 3.0);
        crate::au::fx::realtime_thread();
        loop {
            // commands first; only the newest of each kind matters
            let wait = match self.mode {
                Mode::Idle => None,
                _ if self.space() => Some(Duration::ZERO),
                _ => Some(Duration::from_millis(3)),
            };
            let first = match wait {
                None => match self.rx.recv() {
                    Ok(c) => Some(c),
                    Err(_) => return,
                },
                Some(d) => match self.rx.recv_timeout(d) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                },
            };
            let mut go = None;
            let mut turn = None;
            if let Some(c) = first {
                let mut next = Some(c);
                while let Some(c) = next.or_else(|| self.rx.try_recv().ok()) {
                    next = None;
                    match c {
                        Cmd::Quit => return,
                        Cmd::Project(p, s) => self.doc = Some((p, s)),
                        Cmd::Prepare => {
                            if let (Some((p, s)), true) = (self.doc.clone(), self.mode == Mode::Idle) {
                                self.mixer.set_project(&p, &s, &self.opts);
                                self.mixer.prefetch(&p, 0, &*self.assets, &self.opts);
                            }
                        }
                        Cmd::ResetLoudness => self.mixer.reset_loudness(),
                        Cmd::Audition(of) => self.opts.audition = of,
                        Cmd::Listen(bus) => {
                            self.opts.listen = bus;
                            self.mixer.listen_at(bus);
                        }
                        Cmd::Speed { speed, at } => turn = Some((speed, at)),
                        // (what was to come later does not any more)
                        c => (go, turn, self.wanted) = (Some(c), None, None),
                    }
                }
            }
            match go {
                Some(Cmd::Play { from, speed, epoch }) => {
                    if self.start(from, speed) {
                        self.sh.expect.store(true, Release);
                        self.sh.playing.store(true, Release);
                    } else {
                        self.rest();
                    }
                    self.sh.live.store(epoch, Release);
                }
                Some(Cmd::Pause(epoch)) => {
                    self.rest();
                    self.sh.live.store(epoch, Release);
                }
                Some(Cmd::Scrub(t, epoch)) => {
                    self.scrub(t);
                    self.sh.live.store(epoch, Release);
                }
                _ => {}
            }
            if turn.is_some() && self.mode == Mode::Play {
                self.wanted = turn
            }
            match self.mode {
                Mode::Play if self.space() => self.block(),
                Mode::Scrub if self.sh.ring.consumed() >= self.sh.ring.written() => {
                    self.mode = Mode::Idle;
                    self.sh.playing.store(false, Release);
                }
                _ => {}
            }
        }
    }
    fn space(&self) -> bool {
        let w = self.sh.ring.written();
        let used = w - self.sh.ring.consumed().max(self.sh.discard.load(Acquire)).min(w);
        self.mode == Mode::Play && used < self.lead && w - self.sh.ring.consumed() + (BLOCK as u64) < self.sh.ring.capacity()
    }
    /// Cancels everything queued; new audio starts at the returned ring frame.
    fn flush(&mut self) -> u64 {
        let w = self.sh.ring.written();
        self.sh.expect.store(false, Release);
        self.sh.discard.store(w, Release);
        w
    }
    /// Stops. (The caller has done this already, but a start may have been under way.)
    fn rest(&mut self) {
        self.mode = Mode::Idle;
        self.sh.expect.store(false, Release);
        self.sh.playing.store(false, Release);
    }
    /// Queues the first blocks; false when there is nothing to play.
    fn start(&mut self, from: i64, speed: f64) -> bool {
        if self.doc.is_none() || speed == 0.0 {
            return false;
        }
        let w = self.flush();
        // what sounds at once should be there: a late start is better than a hole in it
        if let Some((p, s)) = &self.doc {
            let secs = |x: f64| Time::from_secs(x * speed.abs().clamp(1.0, 16.0));
            let at = Time::from_scale(from, self.sh.rate as i64);
            let range = if speed > 0.0 { (at - Time::from_secs(0.1), at + secs(0.3)) } else { (at - secs(0.5), at) };
            let mut need = vec![];
            announce(p, s, None, range, self.sh.rate, &*self.assets, 0, &mut need);
            let end = Instant::now() + OPEN_WAIT;
            self.assets.settle(OPEN_WAIT);
            need.retain(|(a, _, e)| a.ready() < (*e).min(a.frames()));
            for (a, from, _) in &need {
                // tells the conform what is needed first
                a.read(*from, &mut vec![0.0; a.channels() as usize]);
            }
            while need.iter().any(|(a, _, e)| a.ready() < (*e).min(a.frames())) && Instant::now() < end && self.rx.is_empty() {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        // the callback may need to drain a moment before there is room again
        self.speed = speed;
        self.pos = from;
        self.mode = Mode::Play;
        self.mixer.reset();
        if let Some(w) = &mut self.wsola {
            w.reset();
        }
        self.warped = speed != 1.0;
        self.turns.clear();
        self.rev.top = from;
        self.rev.at = usize::MAX;
        self.rev.tail.clear();
        let offset = self.sh.offset.load(Acquire);
        self.sh.shift.store(offset.max(0), Release);
        self.hold = offset.min(0).unsigned_abs();
        self.held = self.hold;
        self.rise = if self.hold > 0 { 0.0 } else { 1.0 };
        self.mark = Mark { frame: w, t: from as f64, speed };
        self.sh.speed.store(speed.to_bits(), Release);
        self.sh.push_mark(self.mark);
        for _ in 0..2 {
            self.block();
        }
        true
    }
    /// A short windowed grain around `t`.
    fn scrub(&mut self, t: i64) {
        let Some((p, s)) = self.doc.clone() else { return };
        self.mode = Mode::Scrub;
        let n = (self.sh.rate as usize * 80 / 1000).next_multiple_of(64);
        let mut x = vec![0.0f32; n * 2];
        let o = RenderOpts { max_preroll: 0.1, ..self.opts.clone() };
        self.mixer.reset();
        let m = self.mixer.render(&p, &s, t - n as i64 / 4, &mut x, &*self.assets, &o);
        let frame = self.sh.ring.written() + n as u64;
        self.sh.publish(frame, m);
        let edge = n / 5;
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        for i in 0..n {
            let e = (i.min(n - 1 - i) as f32 / edge as f32).min(1.0);
            let g = 0.5 - 0.5 * (std::f32::consts::PI * e).cos();
            l[i] = x[2 * i] * g;
            r[i] = x[2 * i + 1] * g;
        }
        self.mixer.reset();
        let w = self.flush();
        (self.hold, self.rise) = (0, 1.0);
        self.sh.push_mark(Mark { frame: w, t: t as f64, speed: 0.0 });
        self.sh.ring.push(&l, &r);
        self.sh.playing.store(true, Release);
    }
    fn block(&mut self) {
        let t0 = Instant::now();
        let (mut l, mut r) = ([0.0f32; BLOCK], [0.0f32; BLOCK]);
        self.turn_at(self.sh.ring.written());
        if self.hold > 0 {
            // the picture comes first
            let k = self.hold.min(BLOCK as u64);
            self.hold -= k;
            self.sh.ring.push(&l[..k as usize], &r[..k as usize]);
            self.sh.publish(self.sh.ring.written(), &MeterFrame::default());
            return;
        }
        let w = self.sh.ring.written();
        let mut at = 0;
        while at < BLOCK {
            // up to where the sound takes another speed
            let here = w + at as u64;
            if let Some((_, v)) = self.turns.front().copied().filter(|t| t.0 <= here) {
                self.turns.pop_front();
                self.retime(v);
                continue;
            }
            let n = self.turns.front().map_or(BLOCK - at, |t| ((t.0 - here) as usize).min(BLOCK - at));
            self.sound(&mut l[at..at + n], &mut r[at..at + n]);
            at += n
        }
        if self.rise < 1.0 {
            for (l, r) in l.iter_mut().zip(&mut r) {
                *l *= self.rise;
                *r *= self.rise;
                self.rise = (self.rise + FADE).min(1.0);
            }
        }
        self.sh.ring.push(&l, &r);
        if let Some((p, _)) = &self.doc {
            let p = p.clone();
            self.mixer.prefetch(&p, 2 * self.sh.rate as i64, &*self.assets, &self.opts);
        }
        let load = t0.elapsed().as_secs_f32() / (BLOCK as f32 / self.sh.rate as f32);
        let old = f32::from_bits(self.sh.load.load(Relaxed));
        self.sh.load.store((old + (load - old) * 0.05).to_bits(), Relaxed);
    }
    /// The next frames at the speed that it has.
    fn sound(&mut self, l: &mut [f32], r: &mut [f32]) {
        let v = self.speed;
        if !self.warped {
            self.forward(l, r)
        } else if v.abs() <= FASTEST
            && let Some(mut w) = self.wsola.take()
        {
            w.process(v.abs(), l, r, &mut |a, b| self.pull(a, b));
            self.wsola = Some(w);
        }
    }
    /// The sound takes another speed here. What was mixed ahead for the old one is not lost: it goes on from there.
    fn retime(&mut self, v: f64) {
        if !self.warped && v != 1.0 {
            // (it begins with the frame that comes next, as it is)
            self.warped = true
        } else if let Some(w) = &mut self.wsola {
            w.retime(self.speed.abs(), v.abs())
        }
        self.speed = v
    }
    /// Whether the position takes the speed that is wanted within the next block of the ring, which begins at `w`: then it is settled, for the position
    /// and for the sound, which comes later by what it waits for the picture.
    fn turn_at(&mut self, w: u64) {
        let Some((v, at)) = self.wanted else { return };
        let m = self.mark;
        let here = self.sh.wrap(m.t + (w as f64 - m.frame as f64) * m.speed, m.speed);
        let mut far = (at - here) / m.speed;
        // passed: now. In a loop what lies behind is yet to come, when it is more than a moment behind
        if far < -(PASSED * self.sh.rate as f64)
            && let Some((a, b)) = self.loop_range().filter(|l| (l.0 as f64..l.1 as f64).contains(&at))
        {
            far += (b - a) as f64 / m.speed.abs()
        }
        // (and what lies behind the end of it is never reached)
        let on = self.loop_range().is_none_or(|l| if m.speed > 0.0 { at < l.1 as f64 } else { at >= l.0 as f64 }) || far < 0.0;
        if !on || far >= BLOCK as f64 {
            return;
        }
        self.wanted = None;
        let frame = w + far.max(0.0).ceil() as u64;
        let t = self.sh.wrap(m.t + (frame as f64 - m.frame as f64) * m.speed, m.speed);
        self.mark = Mark { frame, t, speed: v };
        self.sh.push_mark(self.mark);
        self.sh.speed.store(v.to_bits(), Release);
        self.turns.push_back((frame + self.held, v))
    }
    /// Next frames of the mix in playing direction.
    fn pull(&mut self, l: &mut [f32], r: &mut [f32]) {
        if self.speed > 0.0 { self.forward(l, r) } else { self.backward(l, r) }
    }
    fn loop_range(&self) -> Option<(i64, i64)> {
        let [a, b, _] = self.sh.looped.get();
        (b as i64 > a as i64).then_some((a as i64, b as i64))
    }
    fn forward(&mut self, l: &mut [f32], r: &mut [f32]) {
        let Some((p, s)) = self.doc.clone() else {
            l.fill(0.0);
            r.fill(0.0);
            return;
        };
        let mut done = 0;
        while done < l.len() {
            let mut n = (l.len() - done).min(BLOCK);
            if let Some((a, b)) = self.loop_range() {
                if self.pos >= b {
                    self.pos = a + (self.pos - a).rem_euclid(b - a);
                }
                n = n.min((b - self.pos) as usize);
            }
            let x = &mut self.inter[..n * 2];
            let m = self.mixer.render(&p, &s, self.pos, x, &*self.assets, &self.opts);
            self.sh.publish(self.sh.ring.written() + (done + n) as u64, m);
            for (i, f) in x.as_chunks::<2>().0.iter().enumerate() {
                l[done + i] = f[0];
                r[done + i] = f[1];
            }
            self.pos += n as i64;
            done += n;
        }
    }
    fn backward(&mut self, l: &mut [f32], r: &mut [f32]) {
        for i in 0..l.len() {
            if self.rev.at >= REV {
                self.reverse_chunk();
            }
            l[i] = self.rev.l[self.rev.at];
            r[i] = self.rev.r[self.rev.at];
            self.rev.at += 1;
        }
    }
    /// Renders [top - REV - X, top) and prepares REV reversed frames; the lowest X frames are kept for the next crossfade.
    fn reverse_chunk(&mut self) {
        let Some((p, s)) = self.doc.clone() else {
            self.rev.l.fill(0.0);
            self.rev.r.fill(0.0);
            self.rev.at = 0;
            return;
        };
        if let Some((a, b)) = self.loop_range() {
            if self.rev.top <= a {
                self.rev.top = b;
                self.rev.tail.clear();
            }
        }
        let n = REV + REV_X;
        let start = self.rev.top - n as i64;
        let o = RenderOpts { max_preroll: 0.1, ..self.opts.clone() };
        let m = self.mixer.render(&p, &s, start, &mut self.rev.buf, &*self.assets, &o);
        self.sh.publish(self.sh.ring.written(), m);
        for i in 0..REV {
            let f = n - 1 - i;
            let (mut x, mut y) = (self.rev.buf[2 * f], self.rev.buf[2 * f + 1]);
            if let Some(t) = self.rev.tail.get(i) {
                let k = (i as f32 + 0.5) / REV_X as f32;
                x = t[0] + (x - t[0]) * k;
                y = t[1] + (y - t[1]) * k;
            }
            self.rev.l[i] = x;
            self.rev.r[i] = y;
        }
        self.rev.tail.clear();
        self.rev.tail.extend((0..REV_X).map(|i| [self.rev.buf[2 * (REV_X - 1 - i)], self.rev.buf[2 * (REV_X - 1 - i) + 1]]));
        self.rev.top -= REV as i64;
        self.rev.at = 0;
    }
}

// ------------------------------------------------------------------ player
enum Sink {
    Closed,
    Device(Box<dyn Running>, Setup),
    /// Paced by a thread that stops when the flag is raised.
    Null(Arc<AtomicBool>),
    Manual(Box<Reader>),
}
pub struct Player {
    sh: Arc<Shared>,
    tx: Sender<Cmd>,
    mix: Mutex<Option<std::thread::JoinHandle<()>>>,
    sink: Mutex<Sink>,
    /// Latency of the open device in seconds as f64 bits; not a number: silent clock.
    output: AtomicU64,
    choice: Mutex<DeviceChoice>,
    watch: Mutex<Option<Box<dyn Send + Sync>>>,
    ports: Ports,
    /// Frames per callback, and pairs of channels by the identifier of the device.
    outputs: Mutex<(u32, BTreeMap<String, [u32; 2]>)>,
    /// The last transport command was `play` (it may not sound yet).
    wanted: AtomicBool,
    /// A speed that is wanted from a place of the timeline on, until it is given or something else is played.
    turn_to: Mutex<Option<(f64, Time)>>,
    /// Held while a transport command is given.
    turn: Mutex<()>,
    offsets: Mutex<BTreeMap<String, f64>>,
    heard_at: AtomicU64,
    auditions: Mutex<Vec<(Id, Id)>>,
}
impl Player {
    /// Never fails for want of a device: without one the clock runs silently and `stats().device` is None.
    pub fn new(cfg: PlayerConfig, assets: Arc<dyn Assets>) -> Result<Arc<Player>> {
        let sh = Arc::new(Shared {
            rate: cfg.rate,
            ring: Ring::new(RING),
            discard: AtomicU64::new(0),
            playing: AtomicBool::new(false),
            expect: AtomicBool::new(false),
            volume: AtomicU32::new(1f32.to_bits()),
            underruns: AtomicU64::new(0),
            callbacks: AtomicU64::new(0),
            load: AtomicU32::new(0),
            anchor: Cell3::new([0; 3]),
            marks: std::array::from_fn(|_| Cell3::new([0; 3])),
            mark_count: AtomicU64::new(0),
            looped: Cell3::new([0; 3]),
            offset: AtomicI64::new(0),
            shift: AtomicI64::new(0),
            speed: AtomicU64::new(1f64.to_bits()),
            rest: AtomicU64::new(0f64.to_bits()),
            epoch: AtomicU64::new(0),
            live: AtomicU64::new(0),
            meters: (0..64).map(|_| Mutex::new((0, MeterFrame::default()))).collect(),
            meter_count: AtomicU64::new(0),
            listen: Arc::new(Listen::default().at_rate(cfg.rate)),
        });
        let (tx, rx) = unbounded();
        let lead = ((cfg.lead.clamp(0.02, 0.5) * cfg.rate as f64) as u64).clamp(2 * BLOCK as u64, (RING / 2) as u64);
        let t = MixThread {
            sh: sh.clone(),
            rx,
            mixer: Mixer::new(cfg.rate),
            assets,
            opts: cfg.opts.clone(),
            doc: None,
            mode: Mode::Idle,
            speed: 1.0,
            pos: 0,
            lead,
            wsola: Some(Wsola::new(cfg.rate as f64)),
            warped: false,
            mark: Mark { frame: 0, t: 0.0, speed: 1.0 },
            wanted: None,
            turns: VecDeque::with_capacity(8),
            held: 0,
            rev: Reverse {
                top: 0,
                buf: vec![0.0; (REV + REV_X) * 2],
                l: vec![0.0; REV],
                r: vec![0.0; REV],
                at: usize::MAX,
                tail: Vec::with_capacity(REV_X),
            },
            inter: vec![0.0; BLOCK * 2],
            hold: 0,
            rise: 1.0,
        };
        let mix = std::thread::Builder::new().name("audio-mix".into()).spawn(move || t.run())?;
        let p = Arc::new(Player {
            sh,
            tx,
            mix: Mutex::new(Some(mix)),
            sink: Mutex::new(Sink::Closed),
            output: AtomicU64::new(f64::NAN.to_bits()),
            choice: Mutex::new(cfg.device.clone()),
            watch: Mutex::new(None),
            ports: cfg.ports.clone(),
            outputs: Mutex::new((cfg.buffer, cfg.pairs.clone())),
            wanted: AtomicBool::new(false),
            turn_to: Mutex::new(None),
            turn: Mutex::new(()),
            offsets: Mutex::new(cfg.offsets.clone()),
            heard_at: AtomicU64::new(0),
            auditions: Mutex::default(),
        });
        p.open();
        if matches!(cfg.device, DeviceChoice::Default | DeviceChoice::Uid(_)) {
            p.watch_devices();
        }
        Ok(p)
    }
    /// Follows hot-plug and default-device changes on a helper thread (never on the HAL's own thread).
    fn watch_devices(self: &Arc<Self>) {
        let (tx, rx) = unbounded::<()>();
        *self.watch.lock() = Some(self.ports.0.watch(Box::new(move || {
            let _ = tx.send(());
        })));
        let me: Weak<Player> = Arc::downgrade(self);
        let _ = std::thread::Builder::new().name("audio-dev".into()).spawn(move || {
            while rx.recv().is_ok() {
                // device lists settle in bursts
                std::thread::sleep(Duration::from_millis(200));
                while rx.try_recv().is_ok() {}
                let Some(p) = me.upgrade() else { return };
                p.reopen_if_needed();
            }
        });
    }
    fn reopen_if_needed(&self) {
        let stale = match (&*self.sink.lock(), &*self.choice.lock()) {
            (Sink::Device(o, _), DeviceChoice::Default) => !o.alive() || !o.is_default(),
            (Sink::Device(o, _), DeviceChoice::Uid(_)) => !o.alive(),
            (Sink::Null(_), DeviceChoice::Default | DeviceChoice::Uid(_)) | (Sink::Closed, _) => true,
            _ => false,
        };
        if stale {
            logi!("audio", "output device changed");
            self.open();
        }
    }
    fn open(&self) {
        let choice = self.choice.lock().clone();
        let mut sink = self.sink.lock();
        if let Sink::Null(stop) = &*sink {
            stop.store(true, Release);
        }
        // closing first guarantees a single consumer
        *sink = Sink::Closed;
        self.output.store(f64::NAN.to_bits(), Release);
        let uid = match &choice {
            DeviceChoice::Manual => {
                *sink = Sink::Manual(Box::new(Reader::new(self.sh.clone())));
                drop(sink);
                return self.shift_to("", true);
            }
            DeviceChoice::Null => {
                *sink = self.null();
                drop(sink);
                return self.shift_to("", true);
            }
            DeviceChoice::Default => None,
            DeviceChoice::Uid(u) => Some(u.clone()),
        };
        let mut rd = Reader::new(self.sh.clone());
        let setup = self.setup(uid);
        let r = self.ports.0.open(&setup, Box::new(move |out, host| rd.render(out, host)));
        *sink = match r {
            Ok(o) => {
                logi!("audio", "output on {} ({} Hz)", o.info().name, o.info().rate);
                self.output.store(o.info().latency.to_bits(), Release);
                Sink::Device(o, setup)
            }
            Err(e) => {
                logw!("audio", "{e:#}; playing silently");
                self.null()
            }
        };
        let uid = if let Sink::Device(o, _) = &*sink { o.info().uid.clone() } else { String::new() };
        drop(sink);
        self.shift_to(&uid, true)
    }
    /// How a device is opened now; of the default one the pair is that of the device that is.
    fn setup(&self, uid: Option<String>) -> Setup {
        let o = self.outputs.lock();
        let of = match &uid {
            Some(u) => o.1.get(u),
            None if o.1.is_empty() => None,
            None => self.ports.0.devices().iter().find(|d| d.is_default).and_then(|d| o.1.get(&d.uid)),
        };
        Setup { rate: self.sh.rate, buffer: o.0, pair: of.copied().unwrap_or_default(), uid }
    }
    /// Frames per callback of the output (0: as many as it has by itself), and which of its channels left and right go to, by the identifier of the
    /// device. What plays goes on with it.
    pub fn set_outputs(&self, buffer: u32, pairs: BTreeMap<String, [u32; 2]>) {
        *self.outputs.lock() = (buffer, pairs);
        let now = match &*self.sink.lock() {
            Sink::Device(_, s) => s.clone(),
            _ => return,
        };
        if self.setup(now.uid.clone()) != now {
            self.open()
        }
    }
    /// Channels of the device that left and right go to.
    pub fn pair(&self) -> Option<[u32; 2]> {
        match &*self.sink.lock() {
            Sink::Device(o, s) => Some(pair_of(o.info().channels, o.info().stereo, s.pair)),
            _ => None,
        }
    }
    /// The monitoring offset of the device that is open now. What plays starts again where the picture is when it is another one, and when the device
    /// is (`new`): what had been mixed for the old one is behind the picture by now, which ran on while no device asked for it.
    fn shift_to(&self, uid: &str, new: bool) {
        let ms = self.offsets.lock().get(uid).copied().filter(|x| x.is_finite()).unwrap_or(0.0).clamp(-OFFSET_MAX, OFFSET_MAX);
        let n = (ms * 1e-3 * self.sh.rate as f64).round() as i64;
        let _turn = self.turn.lock();
        if (self.sh.offset.swap(n, AcqRel) != n || new) && self.wanted.load(Acquire) {
            let at = self.sh.position(host_time_ns());
            let next = *self.turn_to.lock();
            let v = f64::from_bits(self.sh.speed.load(Acquire));
            self.begin(at.floor() as i64, v);
            // (what is to come stays to come)
            if let Some((w, t)) = next.filter(|n| (self.samples(n.1) as f64 - at) * v > 0.0) {
                self.ask(w, t)
            }
        }
    }
    /// Silent consumer running in real time.
    fn null(&self) -> Sink {
        let stop = Arc::new(AtomicBool::new(false));
        let (flag, mut rd, rate) = (stop.clone(), Reader::new(self.sh.clone()), self.sh.rate as u64);
        let r = std::thread::Builder::new().name("audio-null".into()).spawn(move || {
            device::promote_thread(5.0, 0.5);
            let mut buf = [0.0f32; 512];
            let mut t0 = host_time_ns();
            let mut n = 0u64;
            while !flag.load(Acquire) {
                let due = t0 + n * 1_000_000_000 / rate;
                let now = host_time_ns();
                if due > now {
                    std::thread::sleep(Duration::from_nanos(due - now));
                } else if now - due > 100_000_000 {
                    // held up for long: go on from here instead of racing through what was missed
                    (t0, n) = (now, 0);
                    continue;
                }
                // heard two buffers later, like on a device
                rd.render(&mut buf, due + 512 * 1_000_000_000 / rate);
                n += 256;
            }
        });
        if r.is_err() { Sink::Closed } else { Sink::Null(stop) }
    }
    /// Feeds the player from a test or an external clock (`DeviceChoice::Manual`): fills interleaved stereo that becomes audible at `host_ns`.
    pub fn pump(&self, out: &mut [f32], host_ns: u64) {
        match &mut *self.sink.lock() {
            Sink::Manual(r) => r.render(out, host_ns),
            _ => out.fill(0.0),
        }
    }

    // ---- transport
    /// Adopts an edited snapshot; playback continues without clicks.
    pub fn set_project(&self, p: &Arc<Project>, s: &Arc<Sequence>) {
        let _ = self.tx.send(Cmd::Project(p.clone(), s.clone()));
    }
    /// Takes up the project although nothing plays, so that its plug-ins are open.
    pub fn prepare(&self) {
        let _ = self.tx.send(Cmd::Prepare);
    }
    /// Starts (or restarts) playback. The position is `from` as soon as this returns, stays there until the first sample leaves the device and
    /// runs on from it without a jump. Negative speeds play backwards; the pitch is kept up to 16x (a fast review says the words, too fast to be
    /// understood, as high as they are), faster is silent.
    pub fn play(&self, from: Time, speed: f64) {
        let _turn = self.turn.lock();
        self.begin(self.samples(from), speed)
    }
    fn begin(&self, at: i64, speed: f64) {
        self.wanted.store(true, Release);
        *self.turn_to.lock() = None;
        self.sh.speed.store(speed.to_bits(), Release);
        let epoch = self.sh.issue(at as f64);
        let _ = self.tx.send(Cmd::Play { from: at, speed, epoch });
    }
    /// What plays goes on at another speed from `at` on (a place of the timeline), without a gap, a click or a jump of the position, and at its pitch:
    /// exactly there when this is called a moment before it is heard (a quarter of a second is enough), at once when it has passed. A later call takes the
    /// place of this one; `play`, `seek`, `pause` and `scrub` drop it. The direction stays (that of `speed` is not looked at), and nothing begins to play
    /// by it.
    pub fn set_speed(&self, speed: f64, at: Time) {
        let _turn = self.turn.lock();
        if self.wanted.load(Acquire) && speed.is_finite() && speed != 0.0 {
            self.ask(speed, at)
        }
    }
    fn ask(&self, speed: f64, at: Time) {
        let way = f64::from_bits(self.sh.speed.load(Acquire)).signum();
        let speed = way * speed.abs().clamp(0.1, FASTEST);
        *self.turn_to.lock() = Some((speed, at));
        let _ = self.tx.send(Cmd::Speed { speed, at: self.samples(at) as f64 });
    }
    /// The speed at which it plays now (of what is mixed, a moment before it is heard).
    pub fn speed(&self) -> f64 {
        f64::from_bits(self.sh.speed.load(Acquire))
    }
    /// Stops within 5 ms and returns the position that was audible.
    pub fn pause(&self) -> Time {
        let _turn = self.turn.lock();
        let t = self.sh.position(host_time_ns());
        self.wanted.store(false, Release);
        *self.turn_to.lock() = None;
        let epoch = self.sh.issue(t);
        self.sh.expect.store(false, Release);
        self.sh.playing.store(false, Release);
        let _ = self.tx.send(Cmd::Pause(epoch));
        self.time(t)
    }
    /// Jumps; keeps playing when playing.
    pub fn seek(&self, t: Time, speed: f64) {
        if self.wanted.load(Acquire) {
            self.play(t, speed);
        } else {
            let _turn = self.turn.lock();
            let epoch = self.sh.issue(self.samples(t) as f64);
            let _ = self.tx.send(Cmd::Pause(epoch));
        }
    }
    /// Plays a short grain at `t` (dragging the playhead). Newer calls replace older ones.
    pub fn scrub(&self, t: Time) {
        let at = self.samples(t);
        let _turn = self.turn.lock();
        self.wanted.store(false, Release);
        *self.turn_to.lock() = None;
        let epoch = self.sh.issue(at as f64);
        let _ = self.tx.send(Cmd::Scrub(at, epoch));
    }
    pub fn set_loop(&self, range: Option<(Time, Time)>) {
        let (a, b) = range.map_or((0, 0), |(a, b)| (self.samples(a), self.samples(b)));
        self.sh.looped.set([a as u64, b as u64, 0]);
    }
    /// The last `play` has taken effect: its sound is queued (false while it is being prepared, and for scrubbing).
    pub fn is_playing(&self) -> bool {
        self.sh.settled() && self.sh.playing.load(Acquire) && self.sh.expect.load(Acquire)
    }

    // ---- clock
    fn samples(&self, t: Time) -> i64 {
        t.to_scale(self.sh.rate as i64)
    }
    fn time(&self, s: f64) -> Time {
        let f = s.floor();
        Time::from_scale(f as i64, self.sh.rate as i64) + Time(((s - f) * pn_base::FLICKS as f64 / self.sh.rate as f64) as i64)
    }
    /// Timeline position that is heard (and to be shown) right now, the monitoring offset of the device included, and the host time (ns) it belongs to.
    pub fn clock(&self) -> (Time, u64) {
        let now = host_time_ns();
        (self.position_at(now), now)
    }
    /// Whether that position goes on by itself (it stands until what was begun last is heard).
    pub fn runs(&self) -> bool {
        self.sh.place(host_time_ns(), false).1
    }
    /// How often it was told to begin, to stop or to go elsewhere, also by itself (another device, another offset): what its clock said before the last time is
    /// nothing to go on from.
    pub fn turns(&self) -> u64 {
        self.sh.epoch.load(Acquire)
    }
    /// Timeline position that will be audible at a host time, e.g. the next display refresh.
    pub fn position_at(&self, host_ns: u64) -> Time {
        self.time(self.sh.position(host_ns))
    }
    /// The same of a moment that is to come, for which not everything is mixed yet: it goes on by its speed, as it is known by now (where what was begun is heard first, where another speed
    /// begins, where a loop ends).
    pub fn position_then(&self, host_ns: u64) -> Time {
        self.time(self.sh.place(host_ns, true).0)
    }

    // ---- settings and read-outs
    /// What only the listener hears.
    pub fn listen(&self) -> &Arc<Listen> {
        &self.sh.listen
    }
    /// The last frames that the output took, as they were mixed: what is heard, in front of the room. (For those who look at it: it takes nothing from the output.)
    pub fn recent(&self, frames: usize, out: &mut Vec<[f32; 2]>) {
        let end = self.sh.ring.consumed();
        // (what lies further back may be written over while it is read)
        let n = (frames as u64).min(self.sh.ring.capacity() / 4).min(end);
        out.clear();
        out.extend((end - n..end).map(|i| self.sh.ring.get(i)));
    }
    /// What the output has taken since frame `from` (u64::MAX: from now on), as `recent`, and when its first frame is heard (host time, ns). The next call goes on
    /// where this one ended, which is what it answers. Nothing is taken from the output, and nobody waits.
    pub fn taken(&self, from: u64, out: &mut Vec<[f32; 2]>) -> (u64, u64) {
        let sh = &*self.sh;
        out.clear();
        let end = sh.ring.consumed();
        // (what was thrown away was never heard; what lies far back may be written over while it is read)
        let from = from.min(end).max(sh.discard.load(Acquire).min(end)).max(end.saturating_sub(sh.ring.capacity() / 4));
        out.extend((from..end).map(|i| sh.ring.get(i)));
        let [host, at, _] = sh.anchor.get();
        (end, (host as i128 + (from as i128 - at as i128) * 1_000_000_000 / sh.rate as i128).max(0) as u64)
    }
    /// A bus that only the listener hears instead of the main output (0: that). Of a timeline that has it.
    pub fn listen_at(&self, bus: Id) {
        self.heard_at.store(bus, Release);
        let _ = self.tx.send(Cmd::Listen(bus));
    }
    /// Layers of tracks of sound that only the listener hears, each instead of its track: (track, layer).
    pub fn audition(&self, of: Vec<(Id, Id)>) {
        *self.auditions.lock() = of.clone();
        let _ = self.tx.send(Cmd::Audition(of));
    }
    pub fn auditions(&self) -> Vec<(Id, Id)> {
        self.auditions.lock().clone()
    }
    pub fn listens_at(&self) -> Id {
        self.heard_at.load(Acquire)
    }
    /// Linear output gain, smoothed.
    pub fn set_volume(&self, v: f32) {
        self.sh.volume.store(v.clamp(0.0, 4.0).to_bits(), Relaxed)
    }
    pub fn volume(&self) -> f32 {
        f32::from_bits(self.sh.volume.load(Relaxed))
    }
    pub fn set_device(self: &Arc<Self>, d: DeviceChoice) {
        let hardware = matches!(d, DeviceChoice::Default | DeviceChoice::Uid(_));
        *self.choice.lock() = d;
        self.open();
        if hardware && self.watch.lock().is_none() {
            self.watch_devices();
        }
    }
    /// What was chosen, whether it is there or not.
    pub fn device_choice(&self) -> DeviceChoice {
        self.choice.lock().clone()
    }
    /// Monitoring offsets by the identifier of the output device ("": the silent clock), in milliseconds: the sound of the device is heard so much
    /// later than it says, the picture waits for it; negative: the picture comes so much earlier. At most `OFFSET_MAX` both ways. Playback only.
    pub fn set_offsets(&self, ms: BTreeMap<String, f64>) {
        *self.offsets.lock() = ms;
        let uid = match &*self.sink.lock() {
            Sink::Device(o, _) => o.info().uid.clone(),
            _ => String::new(),
        };
        self.shift_to(&uid, false)
    }
    /// Monitoring offset of the device that is open, in milliseconds.
    pub fn offset(&self) -> f64 {
        self.sh.offset.load(Acquire) as f64 * 1000.0 / self.sh.rate as f64
    }
    pub fn devices() -> Vec<DeviceInfo> {
        Ports::default().0.devices()
    }
    pub fn rate(&self) -> u32 {
        self.sh.rate
    }
    /// How often the output asked for audio: it runs while this grows. Never waits.
    pub fn callbacks(&self) -> u64 {
        self.sh.callbacks.load(Relaxed)
    }
    /// Latency of the open device in seconds, None on the silent clock. Never waits.
    pub fn output_latency(&self) -> Option<f64> {
        let v = f64::from_bits(self.output.load(Acquire));
        v.is_finite().then_some(v)
    }
    /// Name and id of the device that sounds. Outer None: it is being opened just now; inner None: there is none.
    pub fn device_now(&self) -> Option<Option<(String, String)>> {
        let sink = self.sink.try_lock()?;
        Some(match &*sink {
            Sink::Device(o, _) => Some((o.info().name.clone(), o.info().uid.clone())),
            _ => None,
        })
    }
    pub fn stats(&self) -> PlayerStats {
        let device = match &*self.sink.lock() {
            Sink::Device(o, _) => Some(o.info().clone()),
            _ => None,
        };
        let w = self.sh.ring.written();
        PlayerStats {
            underruns: self.sh.underruns.load(Relaxed),
            callbacks: self.sh.callbacks.load(Relaxed),
            queued: w - self.sh.ring.consumed().max(self.sh.discard.load(Acquire)).min(w),
            load: f32::from_bits(self.sh.load.load(Relaxed)),
            device,
        }
    }
    pub fn reset_loudness(&self) {
        let _ = self.tx.send(Cmd::ResetLoudness);
    }
    /// Meters of what is audible now; peaks cover the last 35 ms so that a 30 Hz display misses nothing. Silent while stopped.
    pub fn meters(&self) -> MeterFrame {
        let mut out = MeterFrame::default();
        let sh = &self.sh;
        if !sh.playing.load(Acquire) {
            return out;
        }
        let [h, f, ok] = sh.anchor.get();
        let now = host_time_ns();
        let frame = if ok == 0 { return out } else { f as f64 + (now as f64 - h as f64) * 1e-9 * sh.rate as f64 - sh.shift.load(Acquire) as f64 };
        let hold = 0.035 * sh.rate as f64;
        let n = sh.meter_count.load(Acquire);
        let mut found = false;
        for k in 0..n.min(sh.meters.len() as u64) {
            let Some(s) = sh.meters[((n - 1 - k) % sh.meters.len() as u64) as usize].try_lock() else { continue };
            let end = s.0 as f64;
            // frames of the block that is sounding, and recent ones
            if end - BLOCK as f64 > frame {
                continue;
            }
            if !found {
                found = true;
                out.clone_from(&s.1);
                continue;
            }
            if end < frame - hold {
                break;
            }
            let o = &s.1;
            for c in 0..2 {
                out.master.peak[c] = out.master.peak[c].max(o.master.peak[c]);
                out.true_peak[c] = out.true_peak[c].max(o.true_peak[c]);
            }
            for (a, b) in out.tracks.iter_mut().zip(&o.tracks) {
                for c in 0..2 {
                    a.bus.peak[c] = a.bus.peak[c].max(b.bus.peak[c]);
                }
            }
        }
        out
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        *self.watch.lock() = None;
        if let Sink::Null(stop) = &*self.sink.lock() {
            stop.store(true, Release);
        }
        *self.sink.lock() = Sink::Closed;
        let _ = self.tx.send(Cmd::Quit);
        if let Some(t) = self.mix.lock().take() {
            let _ = t.join();
        }
    }
}
