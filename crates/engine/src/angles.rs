//! The angles of a multicam clip, all playing along with the programme.
//!
//! The grid takes what the decoders have left: its frames are read ahead as background work, it never waits for one past the moment it is for,
//! and when angles come late (or the programme drops a picture) every picture of the grid is skipped but every second, third, … one, until it
//! keeps up. How many pictures a second it really shows is told. Frames are decoded in full, so that a cut to an angle finds them in the cache and
//! a decoder that is about to pass where it has to go on. The grid reads in windows of its own: those of the programme are never moved.
use crate::frames::{FrameServer, Reader};
use crate::playback::Playback;
use parking_lot::{Condvar, Mutex};
use pn_audio::Assets;
use pn_base::*;
use pn_gpu::{fmt, gpu};
use pn_media::{FrameRef, Priority};
use pn_model::*;
use pn_render::scopes::Source as Shot;
use pn_render::{Need, Plan, Quality, RenderOpts, Renderer};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU32, Ordering::*};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// Every n-th picture that the grid may come down to; then one picture a second.
const STEPS: [u32; 7] = [1, 2, 3, 4, 6, 8, 12];
/// The programme has caught up after a cut when it has this many pictures ahead again; until then, and this long at most, the decoders are its own.
const CAUGHT: u32 = 4;
const CATCH: (Duration, Duration) = (Duration::from_millis(70), Duration::from_millis(600));
/// Frames after a start or a jump in which nothing is held against the angles.
const WARM: u32 = 45;
/// Footage with long groups of pictures is decoded whole up to this step: larger ones cost as much, so keyframes follow it.
const WHOLE: usize = 3;
/// The grid stops when nobody has asked for it this long.
const UNSEEN: Duration = Duration::from_millis(600);
/// Pictures kept: the one shown and those that are made ahead.
const KEEP: usize = 3;

/// Recordings that ran at the same time, as the angles of a timeline that is in no project (fast-synced-angles). Its time is that of the recording which lies on the
/// programme: what that shows at a moment is where the others are looked at.
pub struct Beside {
    pub project: ProjectRef,
    pub seq: Id,
    /// The clip of the programme.
    pub clip: Id,
}
impl PartialEq for Beside {
    /// Made once for a moment: another one is another thing.
    fn eq(&self, o: &Beside) -> bool {
        Arc::ptr_eq(&self.project, &o.project) && (self.seq, self.clip) == (o.seq, o.clip)
    }
}
impl std::fmt::Debug for Beside {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Beside({}, {})", self.seq, self.clip)
    }
}
impl Beside {
    /// `list`: recordings, and their own time when the clip shows `at` of its source.
    pub fn of(p: &Project, c: &Clip, at: Time, list: &[(Id, Time)]) -> Beside {
        let mut q = Project { next_id: p.next_id, color: p.color.clone(), camera_rules: p.camera_rules.clone(), default_rate: p.default_rate, ..Default::default() };
        let mut video = vec![];
        for (id, source) in list {
            let Some(m) = p.media.get(id) else { continue };
            q.media.insert(*id, m.clone());
            // (where it begins in the time of the other, which may be before that)
            let begins = at - *source;
            let (start, src_in) = (begins.max(Time::ZERO), (Time::ZERO - begins).max(Time::ZERO));
            let k = Clip { id: q.new_id(), media: *id, start, src_in, dur: m.info.duration - src_in, name: m.name.clone(), ..Default::default() };
            let clips = if k.dur.0 > 0 { vec![Arc::new(k)] } else { vec![] };
            video.push(Arc::new(Track { id: q.new_id(), kind: TrackKind::Video, clips, ..Default::default() }));
        }
        let v = p.media.get(&c.media).and_then(|m| m.info.video.first());
        let (rate, w, h) = v.filter(|v| v.rate.num > 0).map_or((p.default_rate, p.default_w, p.default_h), |v| (v.rate, v.width, v.height));
        let seq = q.add_sequence(Sequence { rate, width: w.max(16) & !1, height: h.max(16) & !1, video, ..Default::default() });
        Beside { project: Arc::new(q), seq, clip: c.id }
    }
}
/// What the grid shows and how large.
#[derive(Clone, Debug, PartialEq)]
pub struct AngleView {
    /// Multicam timeline, and the track of the programme that shows it.
    pub multicam: Id,
    pub track: Id,
    /// Angles [first, first + count).
    pub first: usize,
    pub count: usize,
    /// One cell in pixels.
    pub w: u32,
    pub h: u32,
    pub ungraded: bool,
    pub proxy: bool,
    /// Recordings beside a clip of `track`, in place of a multicam clip (`multicam` is that clip then).
    pub beside: Option<Arc<Beside>>,
}
/// One moment of the grid.
pub struct AngleFrame {
    /// Frame of the programme it is for.
    pub frame: i64,
    /// By angle, from `AngleView::first` on; None: it recorded nothing here, or nothing of it is there yet.
    pub shots: Vec<Option<Arc<Shot>>>,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct AngleStats {
    /// Angles with a picture at this moment.
    pub angles: u32,
    /// Frames a second of the programme, and of the grid.
    pub rate: f32,
    pub fps: f32,
    /// Every how many frames of the programme the grid changes.
    pub step: u32,
    /// Pictures of angles since it began: in time, and kept standing because the next one was late.
    pub shown: u64,
    pub late: u64,
}
#[derive(Default)]
struct State {
    view: Option<AngleView>,
    seen: Option<Instant>,
    made: VecDeque<Arc<AngleFrame>>,
    levels: Vec<f32>,
    stats: AngleStats,
    /// When pictures came, and the share of late angles in each.
    times: VecDeque<(Instant, f32)>,
    jumps: u64,
    running: bool,
    quit: bool,
}
pub struct AngleFeed {
    playback: Arc<Playback>,
    frames: Arc<FrameServer>,
    assets: Arc<dyn Assets>,
    m: Mutex<State>,
    cv: Condvar,
    in_flight: Arc<AtomicU32>,
    wake: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}
impl AngleFeed {
    pub fn new(playback: Arc<Playback>, frames: Arc<FrameServer>, assets: Arc<dyn Assets>) -> Arc<AngleFeed> {
        Arc::new(AngleFeed { playback, frames, assets, m: Mutex::default(), cv: Condvar::new(), in_flight: Arc::default(), wake: Mutex::default() })
    }
    /// Called whenever a moment of the grid is ready.
    pub fn on_frame(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.wake.lock() = Some(Arc::new(f))
    }
    /// What is to be seen; call it for every picture of the window while it is. The grid follows the programme while that plays.
    pub fn show(self: &Arc<Self>, v: AngleView) {
        let mut g = self.m.lock();
        g.seen = Some(Instant::now());
        if g.view.as_ref() != Some(&v) {
            g.view = Some(v);
            g.made.clear();
        }
        if !g.running && !g.quit {
            g.running = true;
            let me = Arc::downgrade(self);
            sys::spawn("pounce.angles", sys::Qos::UserInitiated, move || run(me));
        }
        self.cv.notify_all();
    }
    /// The grid at a frame of the programme: the newest moment that is not after it.
    pub fn current(&self, frame: i64, speed: f64) -> Option<Arc<AngleFrame>> {
        let mut g = self.m.lock();
        let due = |f: &AngleFrame| if speed >= 0.0 { f.frame <= frame } else { f.frame >= frame };
        while g.made.len() > 1 && due(&g.made[1]) {
            g.made.pop_front();
        }
        g.made.front().filter(|f| due(f)).or(g.made.front()).cloned()
    }
    /// Peak levels of the angles shown, in dB, as they were recorded.
    pub fn levels(&self) -> Vec<f32> {
        self.m.lock().levels.clone()
    }
    pub fn stats(&self) -> AngleStats {
        self.m.lock().stats.clone()
    }
    /// Lets go of everything (nothing plays any more, another project).
    pub fn rest(&self) {
        let mut g = self.m.lock();
        g.view = None;
        g.made.clear();
        g.levels.clear();
        g.stats = AngleStats::default();
        g.times.clear();
    }
}
impl Drop for AngleFeed {
    fn drop(&mut self) {
        self.m.lock().quit = true;
        self.cv.notify_all();
    }
}
/// What of the programme a picture is for.
struct At {
    project: ProjectRef,
    inner: SequenceRef,
    /// Time in the multicam timeline.
    t: Time,
    /// Programme frames a second, and the same for the grid.
    rate: FrameRate,
    dir: i32,
    /// The clip that is seen, and its angle.
    clip: Id,
    angle: Option<usize>,
}
fn at(project: &ProjectRef, seq: &SequenceRef, v: &AngleView, frame: i64, dir: i32) -> Option<At> {
    let t = seq.rate.from_frame(frame.max(0));
    if let Some(b) = &v.beside {
        let c = seq.track(v.track)?.at(t).map(|x| x.1).filter(|c| c.id == b.clip)?;
        let inner = b.project.seq(b.seq)?.clone();
        let source = inner.rate.snap_down(c.source_time(t).max(Time::ZERO));
        let dir = if c.speed_at(t) < 0.0 { -dir } else { dir };
        return Some(At { project: b.project.clone(), t: source, inner, rate: seq.rate, dir, clip: c.id, angle: None });
    }
    let c = seq.track(v.track)?.at(t).map(|x| x.1).filter(|c| c.is_nested() && c.sequence == v.multicam)?;
    let inner = project.seq(v.multicam)?.clone();
    let source = inner.rate.snap_down(c.source_time(t).max(Time::ZERO));
    let speed = c.speed_at(t);
    Some(At { project: project.clone(), t: source, inner, rate: seq.rate, dir: if speed < 0.0 { -dir } else { dir }, clip: c.id, angle: (c.kind == ClipKind::Multicam).then_some(c.angle as usize) })
}
/// The recording of an angle at a moment.
fn shown_by(a: &At, i: usize) -> Option<ClipRef> {
    a.inner.video.get(i).filter(|t| !t.muted)?.at(a.t).map(|x| x.1.clone()).filter(|c| c.enabled)
}
/// Its plan; None draws nothing.
fn plan(a: &At, v: &AngleView, c: Option<Id>) -> Plan {
    let o = RenderOpts {
        quality: Quality::Draft,
        live: true,
        bypass_grades: v.ungraded,
        bypass_fx: v.ungraded,
        proxy: v.proxy,
        only: Some(c.unwrap_or(Id::MAX)),
        ..RenderOpts::new(v.w.max(16), v.h.max(16))
    };
    Plan::build(&a.project, &a.inner, a.t, &o)
}
/// The plans of the angles at a moment.
fn plans(a: &At, v: &AngleView) -> Vec<Option<(Plan, ClipRef)>> {
    (v.first..v.first + v.count).map(|i| shown_by(a, i).map(|c| (plan(a, v, Some(c.id)), c))).collect()
}
fn cached(fs: &FrameServer, n: &Need, near: i64) -> Option<FrameRef> {
    let s = fs.source(&n.path, n.stream).ok()?;
    let i = (s.frame_at(n.t) + n.step as i64).clamp(0, (s.frame_count() - 1).max(0));
    if near == 0 { s.try_get(i) } else { s.try_get_near(i, near) }
}
/// How the grid keeps up: the step it goes in, and when it may try a smaller one.
struct Pace {
    step: usize,
    /// Ticks, late pictures and pictures since the last decision.
    ticks: u32,
    late: u32,
    all: u32,
    calm: u32,
    patience: u32,
    dropped: u64,
    /// Frames until it is judged: files are opened, decoders find their place.
    warm: u32,
}
impl Pace {
    fn new(dropped: u64) -> Pace {
        Pace { step: 0, ticks: 0, late: 0, all: 0, calm: 0, patience: 90, dropped, warm: WARM }
    }
    /// Only keyframes are decoded, and shown for whatever is asked.
    fn keyframes(&self) -> bool {
        self.step >= STEPS.len()
    }
    fn every(&self, rate: FrameRate) -> i64 {
        STEPS.get(self.step).map_or(rate.nominal().max(2), |s| *s as i64)
    }
    /// Where to begin: with what a decoder surely has left besides the programme. It is found out from there what it really has.
    fn begin(&mut self, pixels_per_second: f64, long: bool) {
        const SURE: f64 = 1.25e9;
        let over = pixels_per_second / SURE;
        // skipping pictures of a group saves little
        self.step = if long && over > 3.0 { STEPS.len() } else { STEPS.iter().position(|s| *s as f64 >= over).unwrap_or(STEPS.len()) };
        if self.keyframes() {
            self.patience = 3600;
        }
    }
    fn slower(&mut self, long: bool, much: bool) {
        self.step = if long && self.step >= WHOLE { STEPS.len() } else { (self.step + 1 + much as usize).min(STEPS.len()) };
        if long && self.step > WHOLE {
            self.step = STEPS.len();
        }
        // what did not hold is tried again less and less often
        self.patience = (self.patience * 2).clamp(if self.keyframes() { 900 } else { 0 }, 7200);
        (self.ticks, self.late, self.all, self.calm) = (0, 0, 0, 0);
    }
    fn faster(&mut self, long: bool) {
        self.step = if long && self.step > WHOLE { WHOLE } else { self.step.saturating_sub(1) };
    }
    /// After a tick of `every` frames: `late` of `all` pictures were not there; `dropped` pictures of the programme so far. `long`: groups of
    /// pictures among the angles.
    fn tick(&mut self, late: u32, all: u32, skipped: bool, dropped: u64, every: u32, long: bool) {
        if self.warm > 0 {
            self.warm = self.warm.saturating_sub(every.max(1));
            self.dropped = dropped;
            return;
        }
        self.ticks += 1;
        self.late += late + if skipped { all } else { 0 };
        self.all += all + if skipped { all } else { 0 };
        let hurt = dropped > self.dropped;
        self.dropped = dropped;
        // the programme comes first; a picture it lost weighs more than a grid that stands still
        if hurt || (self.ticks >= 12 && self.late * 8 > self.all) {
            if self.keyframes() {
                (self.ticks, self.late, self.all, self.calm) = (0, 0, 0, 0);
            } else {
                let much = self.late * 2 > self.all;
                self.slower(long, much);
            }
        } else if self.ticks >= 12 || self.ticks * every >= 120 {
            // nearly all in time is calm
            self.calm = if self.late * 40 <= self.all { self.calm + self.ticks * every } else { 0 };
            (self.ticks, self.late, self.all) = (0, 0, 0);
            if self.step > 0 && self.calm >= self.patience {
                self.faster(long);
                self.calm = 0;
            }
        }
    }
}
fn run(me: Weak<AngleFeed>) {
    let mut pace = Pace::new(0);
    let mut last: Option<(Id, i64)> = None;
    let mut started = Instant::now();
    let mut paced: Option<(Id, usize, usize, bool)> = None;
    let mut ahead = 0;
    let mut readers: HashMap<usize, Reader> = HashMap::new();
    // the step of the windows that were announced, and the frame up to which they reach: after a change of the step the next ones begin behind
    // it, a window that goes back makes the decoder of a long group start over
    let (mut stepped, mut hold) = (1i64, None::<i64>);
    // what was seen last, and since when: what the programme loses at a cut is not the grid's doing
    let mut seen: (Id, Instant) = (0, Instant::now());
    let mut giving_way = false;
    let mut shown: HashMap<usize, Arc<Shot>> = HashMap::new();
    loop {
        let Some(f) = me.upgrade() else { return };
        let view = {
            let mut g = f.m.lock();
            if g.quit {
                return;
            }
            let idle = g.seen.is_none_or(|s| s.elapsed() > UNSEEN);
            if idle {
                g.running = false;
                g.made.clear();
                return;
            }
            g.view.clone()
        };
        let st = f.playback.state();
        let project = f.playback.project();
        let seq = f.playback.sequence();
        let (Some(v), Some(seq), true) = (view, seq, st.playing) else {
            // standing still the window asks for exact pictures itself
            if last.take().is_some() {
                shown.clear();
                let mut g = f.m.lock();
                g.times.clear();
                g.stats.fps = 0.0;
                g.levels.iter_mut().for_each(|l| *l = -120.0);
            }
            let mut g = f.m.lock();
            f.cv.wait_for(&mut g, Duration::from_millis(15));
            continue;
        };
        if last.is_none() {
            started = Instant::now();
            hold = None;
            (pace.warm, pace.dropped) = (WARM, f.playback.stats().dropped);
            f.m.lock().stats = AngleStats::default();
        }
        let dir: i64 = if st.speed >= 0.0 { 1 } else { -1 };
        let here = seq.rate.to_frame(st.t);
        // a cut under the playhead: the programme has to come from a key frame, now
        if let Some(a) = at(&project, &seq, &v, here, dir as i32).filter(|a| a.clip != seen.0) {
            giving_way = seen.0 != 0;
            seen = (a.clip, Instant::now());
            for (i, c) in (v.first..v.first + v.count).filter_map(|i| Some((i, shown_by(&a, i)?))) {
                if let Some(r) = readers.get(&i) {
                    // what was announced and not begun is not wanted any more
                    r.hint(&plan(&a, &v, Some(c.id)), 0, 1, seq.rate);
                }
            }
        }
        if giving_way {
            let since = seen.1.elapsed();
            if since < CATCH.0 || since < CATCH.1 && f.playback.stats().ahead < CAUGHT {
                // standing still here is no jump
                last = Some((seq.id, here));
                std::thread::sleep(Duration::from_millis(2));
                continue;
            }
            giving_way = false;
        }
        let every = pace.every(seq.rate) * (st.speed.abs().max(1.0).round() as i64);
        // a keyframe near the moment is as good as it gets
        let near = if pace.keyframes() { every } else { 0 };
        // the next multiple of the step that lies ahead
        let next = if dir > 0 { (here + 1 + every - 1).div_euclid(every) * every } else { (here - 1).div_euclid(every) * every };
        let same = last.filter(|l| l.0 == seq.id).map(|l| l.1);
        let jumped = same.is_some_and(|l| (next - l) * dir > 4 * every || (next - l) * dir < -every);
        if same.is_some_and(|l| (next - l) * dir <= 0) && !jumped {
            std::thread::sleep(Duration::from_micros(if every > 1 { 4000 } else { 2000 }));
            continue;
        }
        let Some(a) = at(&project, &seq, &v, next, dir as i32) else {
            last = Some((seq.id, next));
            std::thread::sleep(Duration::from_millis(4));
            continue;
        };
        let list = plans(&a, &v);
        let footage: Vec<&VideoStream> = list.iter().flatten().filter_map(|(_, c)| project.media.get(&c.media)?.info.video.first()).collect();
        let long = footage.iter().any(|v| !v.intra_only);
        if paced.as_ref() != Some(&(v.multicam, v.first, v.count, v.proxy)) {
            // what the decoders have left was found out for another grid
            paced = Some((v.multicam, v.first, v.count, v.proxy));
            pace = Pace::new(f.playback.stats().dropped);
            if !v.proxy {
                pace.begin(footage.iter().map(|v| v.coded_w as f64 * v.coded_h as f64 * v.rate.fps()).sum(), long);
            }
            continue;
        }
        // decoders run ahead in the steps the grid goes in
        if jumped || last.is_none() {
            (pace.warm, hold, stepped) = (WARM, None, every);
        }
        let at_cut = seen.1.elapsed() < Duration::from_millis(700);
        // the programme is catching up: decoders belong to it
        if f.playback.stats().ahead < 3 && started.elapsed() > Duration::from_millis(500) {
            if !at_cut {
                pace.tick(v.count as u32, v.count as u32, false, f.playback.stats().dropped, every as u32, long);
            }
            last = Some((seq.id, next));
            std::thread::sleep(Duration::from_millis(3));
            continue;
        }
        let window = |every: i64| (6 / every.clamp(1, 6)) as u32;
        if every != stepped {
            let reach = window(stepped) as i64 * stepped;
            hold = Some(next + dir * reach);
            pace.warm = pace.warm.max(reach as u32);
            stepped = every;
        }
        if hold.is_none_or(|h| (next - h) * dir >= 0) {
            hold = None;
            let slow = FrameRate::new(a.rate.num, a.rate.den * every.max(1) as i32);
            ahead += every;
            let look = ahead >= 8;
            if look {
                ahead = 0;
            }
            for (k, x) in list.iter().enumerate() {
                let i = v.first + k;
                let r = readers.entry(i).or_insert_with(|| f.frames.reader(Priority::Prefetch));
                // the programme reads its angle itself
                if let Some((p, _)) = x.as_ref().filter(|_| a.angle != Some(i)) {
                    r.hint(p, a.dir, window(every), slow);
                }
                // recordings that begin within the next half second
                if look {
                    let of = |n: i64| {
                        let b = at(&project, &seq, &v, next + dir * n, dir as i32)?;
                        let c = shown_by(&b, i).map(|c| c.id);
                        Some(plan(&b, &v, c))
                    };
                    let span = seq.rate.nominal() / 2;
                    if let Some(later) = of(span) {
                        let nothing;
                        let now = match x {
                            Some((p, _)) => p,
                            None => {
                                nothing = plan(&a, &v, None);
                                &nothing
                            }
                        };
                        r.hint_next(now, &later, span, &of, a.dir, 2, slow);
                    }
                }
            }
        }
        let due = {
            let frames = ((next - here) * dir) as f64 / st.speed.abs().max(0.05);
            Instant::now() + Duration::from_secs_f64((frames / seq.rate.fps() - (st.t - seq.rate.from_frame(here)).secs().abs()).clamp(0.0, 0.5))
        };
        // until it is time, then with what is there
        let margin = Duration::from_millis(6);
        let missing = loop {
            let missing: Vec<usize> = list
                .iter()
                .enumerate()
                .filter_map(|(i, p)| p.as_ref().map(|p| (i, p)))
                .filter(|(_, (p, _))| p.all_needs().iter().any(|n| cached(&f.frames, n, near).is_none()))
                .map(|x| x.0)
                .collect();
            if missing.is_empty() || Instant::now() + margin >= due {
                break missing;
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        while f.in_flight.load(Acquire) >= 3 {
            std::thread::sleep(Duration::from_millis(1));
        }
        let q = &gpu().background;
        let mut cmd = q.cmd("angles");
        let mut shots: Vec<Option<Arc<Shot>>> = Vec::with_capacity(list.len());
        for (i, p) in list.iter().enumerate() {
            let Some((plan, _)) = p else {
                shown.remove(&i);
                shots.push(None);
                continue;
            };
            let late = missing.contains(&i);
            let near = if late { 2 * every } else { near };
            let have = !late || plan.all_needs().iter().all(|n| cached(&f.frames, n, near).is_some());
            if have {
                let look = |n: &Need| cached(&f.frames, n, near);
                let tex = plan.target(q, fmt::RGBA16F);
                match Renderer::global().render(&mut cmd, plan, &look, &tex, q) {
                    Ok(_) => {
                        shown.insert(i, Arc::new(Shot { tex, space: plan.out, rendering: plan.rendering() }));
                    }
                    Err(e) => logw!("angles", "{e:#}"),
                }
            }
            // what is late keeps its last picture
            shots.push(shown.get(&i).cloned());
        }
        let skipped = same.is_some_and(|l| (next - l) * dir > every) && !jumped;
        let angles = list.iter().flatten().count() as u32;
        let dropped = f.playback.stats().dropped;
        if at_cut {
            // catching up after a cut says nothing about what can be kept up
            pace.dropped = dropped;
        } else {
            pace.tick(missing.len() as u32, angles, skipped, dropped, every as u32, long);
        }
        last = Some((seq.id, next));
        let levels = levels(&f, &a, &v);
        {
            let mut g = f.m.lock();
            if jumped {
                g.made.clear();
                g.jumps += 1;
            }
            g.levels = levels;
            let late = missing.len() as u64;
            g.stats.angles = angles;
            g.stats.rate = seq.rate.fps() as f32;
            g.stats.step = every as u32;
            g.stats.late += late;
            g.stats.shown += angles as u64 - late;
        }
        // what the window samples is finished: it is shown once the pictures are there
        let (jumps, lost) = (f.m.lock().jumps, missing.len() as f32 / angles.max(1) as f32);
        let me = me.clone();
        f.in_flight.fetch_add(1, AcqRel);
        cmd.on_done(move |_| {
            let Some(f) = me.upgrade() else { return };
            f.in_flight.fetch_sub(1, AcqRel);
            let now = Instant::now();
            let mut g = f.m.lock();
            if g.jumps != jumps {
                return;
            }
            g.made.push_back(Arc::new(AngleFrame { frame: next, shots }));
            while g.made.len() > KEEP {
                g.made.pop_front();
            }
            g.times.push_back((now, lost));
            while g.times.front().is_some_and(|t| now - t.0 > Duration::from_secs(1)) {
                g.times.pop_front();
            }
            // what an angle really changes in a second, on average
            g.stats.fps = g.times.iter().map(|t| 1.0 - t.1).sum();
            drop(g);
            let w = f.wake.lock().clone();
            if let Some(w) = w {
                w()
            }
        });
        cmd.commit();
    }
}
/// Peak of each angle around a moment, dB; the sound of the angle's track as it was recorded.
fn levels(f: &AngleFeed, a: &At, v: &AngleView) -> Vec<f32> {
    (v.first..v.first + v.count)
        .map(|i| {
            let quiet = -120.0f32;
            let Some(c) = a.inner.audio.get(i).and_then(|t| t.at(a.t)).map(|x| x.1) else { return quiet };
            let Some(m) = a.project.media.get(&c.media).filter(|m| c.kind == ClipKind::Media && m.info.has_audio()) else { return quiet };
            let Some(x) = f.assets.get(m, c.stream, 48000) else { return quiet };
            let at = c.source_time(a.t).to_scale(48000);
            let mut peaks = vec![];
            for ch in 0..x.channels().min(2) {
                x.peaks(0, ch, at / 256, at / 256 + 8, &mut peaks);
            }
            let p = peaks.iter().flat_map(|p| [p[0].abs(), p[1].abs()]).fold(0.0f32, f32::max);
            20.0 * p.max(1e-6).log10()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    /// fast-synced-angles: recordings beside a clip are looked at where their clocks say, whatever the clip does, and not where they did not run.
    #[test]
    fn recordings_beside_a_clip_are_at_its_moment() {
        let r = FrameRate::new(25, 1);
        let f = |n: i64| r.from_frame(n);
        let mut p = Project { next_id: 100, ..Default::default() };
        let mut add = |n: &str, len: i64| {
            let info = MediaInfo { duration: f(len), video: vec![VideoStream { rate: r, frames: len, duration: f(len), width: 64, height: 36, ..Default::default() }], ..Default::default() };
            p.add_media(MediaItem { name: n.into(), path: format!("/nowhere/{n}"), info, offline: true, ..Default::default() })
        };
        let (a, b, c) = (add("a", 500), add("b", 500), add("c", 200));
        // a shows from its 100th frame on, at double speed
        let clip = Clip { id: p.new_id(), media: a, start: f(10), dur: f(100), src_in: f(100), speed: 2.0, ..Default::default() };
        // b began 75 frames before it, c 150 after
        let at_first = clip.source_time(f(10));
        let beside = Arc::new(Beside::of(&p, &clip, at_first, &[(a, f(100)), (b, f(175)), (c, f(100 - 150))]));
        let k = Track { id: p.new_id(), clips: vec![Arc::new(clip.clone())], ..Default::default() };
        let track = k.id;
        let s = p.add_sequence(Sequence { rate: r, video: vec![Arc::new(k)], ..Default::default() });
        let (p, s) = (Arc::new(p.clone()), p.seq(s).unwrap().clone());
        let v = AngleView { multicam: clip.id, track, first: 0, count: 3, w: 64, h: 36, ungraded: false, proxy: false, beside: Some(beside) };
        let seen = |frame: i64| {
            let x = at(&p, &s, &v, frame, 1)?;
            Some([0, 1, 2].map(|i| shown_by(&x, i).map(|k| r.to_frame(k.source_time(x.t)))))
        };
        assert_eq!(seen(10), Some([Some(100), Some(175), None]));
        assert_eq!(seen(35), Some([Some(150), Some(225), Some(0)]), "twice as fast, together");
        assert_eq!(seen(60), Some([Some(200), Some(275), Some(50)]));
        assert_eq!((seen(9), seen(110)), (None, None), "beside the clip there is nothing");
    }
    #[test]
    fn it_begins_with_what_is_sure() {
        let begin = |n: f64, w: f64, h: f64, long: bool| {
            let mut p = Pace::new(0);
            p.begin(n * w * h * 60.0, long);
            p.every(FrameRate::new(60, 1))
        };
        assert_eq!(begin(9.0, 1920.0, 1080.0, true), 1);
        assert_eq!((begin(2.0, 3840.0, 2160.0, true), begin(4.0, 3840.0, 2160.0, true)), (1, 2));
        assert_eq!((begin(9.0, 3840.0, 2160.0, true), begin(9.0, 3840.0, 2160.0, false)), (60, 4));
    }
    #[test]
    fn the_grid_gives_way_and_comes_back() {
        let rate = FrameRate::new(60, 1);
        let mut p = Pace { warm: 0, ..Pace::new(0) };
        let tick = |p: &mut Pace, late: u32, dropped: u64, long: bool| {
            let every = p.every(rate) as u32;
            p.tick(late, 9, false, dropped, every, long)
        };
        // everything in time: every frame
        (0..500).for_each(|_| tick(&mut p, 0, 0, true));
        assert_eq!(p.every(rate), 1);
        // a third is late: fewer pictures
        (0..24).for_each(|_| tick(&mut p, 3, 0, true));
        assert!(p.every(rate) >= 2);
        // a picture of the programme was lost: at once
        let s = p.every(rate);
        tick(&mut p, 0, 1, true);
        assert!(p.every(rate) > s);
        // long groups that cannot be decoded: keyframes
        (0..80).for_each(|_| tick(&mut p, 9, 1, true));
        assert!(p.keyframes() && p.every(rate) == 60);
        // it recovers, slower after each failure
        let mut n = 0;
        p.patience = 90;
        while p.every(rate) > 1 && n < 100_000 {
            tick(&mut p, 0, 1, true);
            n += 1;
        }
        assert!(p.every(rate) == 1 && n > 100, "{n}");
        // one late picture in a hundred is nothing
        (0..1000).for_each(|k| tick(&mut p, (k % 50 == 0) as u32, 1, true));
        assert_eq!(p.every(rate), 1);
        // pictures that stand alone are skipped one by one
        let mut p = Pace { warm: 0, ..Pace::new(0) };
        let mut seen = vec![];
        for _ in 0..200 {
            let late = if p.every(rate) < 12 { 4 } else { 0 };
            tick(&mut p, late, 0, false);
            if seen.last() != Some(&p.every(rate)) {
                seen.push(p.every(rate));
            }
        }
        assert_eq!(seen[..6], [1, 2, 3, 4, 6, 8]);
    }
}
