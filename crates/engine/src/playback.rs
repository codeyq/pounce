//! Real-time playback and scrubbing. A dedicated render thread turns the playhead (audio-clock driven) into GPU frames, a few ahead of
//! time while playing, latest-wins while scrubbing. The UI just picks `current()` each display refresh.
use crate::export::{ExportSettings, Exporter};
use crate::frames::{FrameServer, Reader};
use crate::framing::Framing;
use crate::kept_ahead::{KeptAhead, WINDOW};
use crate::photos;
use crate::rank::{self, Held, Ranked};
use crate::review::Review;
use crate::shown::Tally;
use arc_swap::{ArcSwap, ArcSwapOption};
use parking_lot::{Condvar, Mutex};
use pn_base::*;
use pn_gpu::*;
use pn_model::*;
use pn_render::*;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU8, AtomicU32, AtomicU64, Ordering::*};
use std::time::{Duration, Instant};

mod check;
mod refresh;
mod seen;
pub use check::{Came, Checked};
pub use refresh::{Pace, Refresh};
pub use seen::Detail;

pub struct ViewerFrame {
    pub tex: Tex,
    /// What is on the screen, in full, where `tex` is smaller than what is looked at.
    pub detail: Option<Detail>,
    pub seq: Id,
    pub frame: i64,
    pub t: Time,
    /// Of an album: the photo that it is a picture of (its clip), as the album was when it was drawn. A picture of one photo never stands for another.
    pub photo: Option<Id>,
    pub complete: bool,
    /// Media that could not be read, is damaged, or is late (the picture is an earlier one then), in this frame.
    pub faults: Vec<crate::frames::FrameFault>,
    pub out_space: String,
    pub peak: f32,
    pub rev: u64,
    pub serial: u64,
    /// It was not drawn for this: it was kept.
    pub kept: Option<crate::cache::From>,
    /// How its drawing ended; shared with those that show the same texture.
    state: Arc<AtomicU8>,
    /// When it was shown first (host time, ns; 0: not yet).
    pub shown: AtomicU64,
    /// Pictures of before are forgotten when another project is opened.
    epoch: u64,
}
/// Longer side of a window in which the small picture of a camera is seen to be small.
const LARGE: u32 = 1800;
/// Textures that nothing is drawn in stay for the next picture, of photos no more than so many bytes of them.
const IDLE: u64 = 192 << 20;
/// Who shows it (`Playback::shown_by`).
const BY_NOBODY: u8 = 0;
const BY_WINDOW: u8 = 1;
const BY_OTHERS: u8 = 2;
/// The GPU has not finished it; it has; it, or what it is made of, went wrong.
const DRAWING: u8 = 0;
const GOOD: u8 = 1;
const BAD: u8 = 2;
impl ViewerFrame {
    /// A picture for tests of what shows it.
    #[cfg(test)]
    pub(crate) fn of(tex: Tex, frame: i64) -> ViewerFrame {
        ViewerFrame { tex, detail: None, seq: 0, frame, t: Time::ZERO, photo: None, complete: true, faults: vec![], out_space: "rec709-g24".into(), peak: 100.0, rev: 0, serial: frame as u64, kept: None, state: Arc::new(GOOD.into()), shown: AtomicU64::new(0), epoch: 0 }
    }
    fn is(&self, s: u8) -> bool {
        self.state.load(Acquire) == s
    }
}
#[derive(Clone, Debug)]
pub struct PlayState {
    pub seq: Id,
    /// The opening of the film that `seq` is of (`Document::opened`): another film has another timeline of that number.
    of: u64,
    pub t: Time,
    pub playing: bool,
    pub speed: f64,
    /// Fast review: the speed follows the length of the clips.
    pub review: bool,
    pub looping: bool,
    pub mark_in: Option<Time>,
    pub mark_out: Option<Time>,
}
#[derive(Clone, Debug)]
pub struct ViewSettings {
    pub w: u32,
    pub h: u32,
    pub quality: Quality,
    /// Without grades and effects.
    pub bypass: bool,
    /// Without grades, without effects, without compositions: each alone (`set_bypass`).
    pub no_grades: bool,
    pub no_fx: bool,
    pub no_comps: bool,
    /// Of a timeline that shows everything around: a flat view of it (to the right, up, how wide); which eye of both (0: the one that a flat picture shows).
    pub look: Option<[f32; 3]>,
    pub eye: u8,
    pub raw: bool,
    pub proxy: bool,
    pub only: Option<Id>,
    /// The key of a node (clip, node) instead of the picture.
    pub key: Option<(Id, Id)>,
    /// This clip without its position and zoom, as it lies before it is moved: where the parts of a move over it are chosen.
    pub whole: Option<Id>,
    /// Without this node of a grade (of a clip, a group or the timeline): as if it were off.
    pub without: Option<(Id, Id)>,
    /// The output of this node of a grade (of a clip, a group or the timeline): as if the grade ended there.
    pub upto: Option<(Id, Id)>,
    pub fmt: Fmt,
    /// The picture as it is written in this colour space, instead of the project's.
    pub output: Option<String>,
    /// The picture as this job writes it: shape, bars, colour, burn-in.
    pub job: Option<Arc<ExportSettings>>,
    /// While playing pictures are decoded smaller by this much where the codec can (1, 2, 4).
    pub decode: u8,
    /// The picture is this much smaller than it could be, to keep up: nothing is decoded larger than that needs.
    pub fewer: u8,
}
impl ViewSettings {
    /// Something of the timeline is left out or laid otherwise: not the picture that is kept of it.
    pub(crate) fn altered(&self) -> bool {
        self.bypass || self.no_grades || self.no_fx || self.no_comps || self.look.is_some() || self.eye > 0 || self.whole.is_some() || self.without.is_some() || self.upto.is_some() || self.output.is_some()
    }
    /// It is looked at in the same way, as far as whoever sets it says (`set_bypass`, `set_look` are said by others).
    fn same(&self, v: &ViewSettings) -> bool {
        (self.w, self.h, self.quality, self.fmt) == (v.w, v.h, v.quality, v.fmt)
            && (self.bypass, self.no_grades, self.no_fx, self.no_comps) == (v.bypass, v.no_grades, v.no_fx, v.no_comps)
            && (self.raw, self.proxy, self.only, self.key) == (v.raw, v.proxy, v.only, v.key)
            && (self.whole, self.without, self.upto) == (v.whole, v.without, v.upto)
            && self.output == v.output
            && (self.decode, self.fewer) == (v.decode, v.fewer)
            && self.job.as_ref().map(Arc::as_ptr) == v.job.as_ref().map(Arc::as_ptr)
    }
}
/// The timeline with a clip as it lies before it is moved and scaled; a photo of an album with what was cut off.
fn unmoved(seq: &SequenceRef, id: Id) -> Option<SequenceRef> {
    let mut s = Sequence::clone(seq);
    let t = s.video.iter_mut().find(|t| t.clips.iter().any(|c| c.id == id))?;
    let c = Arc::make_mut(t).clips.iter_mut().find(|c| c.id == id)?;
    let c = Arc::make_mut(c);
    c.video.reset("position");
    c.video.reset("zoom");
    if s.album {
        c.video.reset("crop")
    }
    Some(Arc::new(s))
}
/// The timeline and its project with a node off.
fn lacking(p: &ProjectRef, seq: &SequenceRef, (owner, node): (Id, Id)) -> Option<(ProjectRef, SequenceRef)> {
    regraded(p, seq, owner, &|g| {
        g.nodes.iter_mut().find(|n| n.id == node)?.enabled = false;
        Some(())
    })
}
/// The timeline and its project with a grade that ends at one of its nodes.
fn ending(p: &ProjectRef, seq: &SequenceRef, (owner, node): (Id, Id)) -> Option<(ProjectRef, SequenceRef)> {
    regraded(p, seq, owner, &|g| {
        g.nodes.iter().any(|n| n.id == node).then(|| *g = pn_model::edit::compound::ending(g, node))
    })
}
/// The timeline and its project with another grade of a clip, a group or the timeline. None: there is nothing to change.
fn regraded(p: &ProjectRef, seq: &SequenceRef, owner: Id, f: &dyn Fn(&mut Grade) -> Option<()>) -> Option<(ProjectRef, SequenceRef)> {
    let off = |g: &mut Option<Arc<Grade>>| f(Arc::make_mut(g.as_mut()?));
    let mut s = Sequence::clone(seq);
    if s.id == owner {
        off(&mut s.grade)?;
        return Some((p.clone(), Arc::new(s)));
    }
    if let Some(t) = s.video.iter_mut().find(|t| t.clips.iter().any(|c| c.id == owner)) {
        let c = Arc::make_mut(t).clips.iter_mut().find(|c| c.id == owner)?;
        off(&mut Arc::make_mut(c).grade)?;
        return Some((p.clone(), Arc::new(s)));
    }
    let mut x = Project::clone(p);
    let g = x.groups.iter_mut().find(|g| g.id == owner)?;
    off(&mut g.pre).or_else(|| off(&mut g.post))?;
    Some((Arc::new(x), seq.clone()))
}
impl Default for ViewSettings {
    fn default() -> Self {
        ViewSettings {
            w: 1920,
            h: 1080,
            quality: Quality::Normal,
            bypass: false,
            no_grades: false,
            no_fx: false,
            no_comps: false,
            look: None,
            eye: 0,
            raw: false,
            proxy: false,
            only: None,
            key: None,
            whole: None,
            without: None,
            upto: None,
            fmt: fmt::RGBA16F,
            output: None,
            job: None,
            decode: 1,
            fewer: 1,
        }
    }
}
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Stats {
    /// Pictures that were new on the display.
    pub shown: u64,
    /// Frames that were due while playing and whose picture was never seen: drawn too late, never drawn, failed, or their source was late. What a
    /// start or a seek takes until its first picture is not counted.
    pub dropped: u64,
    pub rendered: u64,
    pub fps: f32,
    pub ahead: u32,
    pub gpu_ms: f32,
    /// Pictures that the GPU could not draw.
    pub errors: u64,
}

/// External master clock (audio). Returns timeline position when it is authoritative.
pub trait MasterClock: Send + Sync {
    fn start(&self, seq: &SequenceRef, p: &ProjectRef, t: Time, speed: f64);
    fn stop(&self);
    fn seek(&self, t: Time);
    fn scrub(&self, p: &ProjectRef, seq: &SequenceRef, t: Time);
    fn position(&self) -> Option<Time>;
    /// The position at a moment that is to come (host time, ns), as it is known already: it stands until what was begun is heard, and what is queued may take another speed or begin a loop
    /// again. None: it goes on from `position` by the speed.
    fn position_at(&self, _host: u64) -> Option<Time> {
        None
    }
    fn project_changed(&self, p: &ProjectRef);
    /// What is heard at this moment of the host clock (ns). None: nothing goes out that could be heard.
    fn heard_at(&self, _host: u64) -> Option<Time> {
        None
    }
    /// The playhead rests at `t`; playing would go on from there at `speed`. `may`: files that may be opened for it. Returns at once.
    fn rested(&self, _p: &ProjectRef, _seq: &SequenceRef, _t: Time, _speed: f64, _may: &(dyn Fn(&Path) -> bool + Sync)) {}
    /// Playback that follows repeats [from, to) without a gap; the position wraps.
    fn set_loop(&self, _range: Option<(Time, Time)>) {}
    /// What plays goes on at another speed (the direction stays) from `at` on, exactly there when that is asked for a moment before; at once when it has
    /// passed. One wish at a time: a later one takes its place.
    fn set_speed(&self, _speed: f64, _at: Time) {}
    /// The playhead has come to where it plays at this speed. False: what is heard does not yet, and has been asked to at once.
    fn speed_is(&self, _speed: f64) -> bool {
        true
    }
}
struct Inner {
    st: PlayState,
    view: ViewSettings,
    /// Playing only this stretch (`play_range`).
    range: Option<(Time, Time)>,
    /// Shown instead of the playhead while not playing (skimming).
    peek: Option<Time>,
    anchor_t: Time,
    anchor: Instant,
    /// Timeline being played and its rate, as the clock knows them.
    played: Id,
    rate: FrameRate,
    lap: Option<Lap>,
    review: Option<Review>,
    /// Where the last playing began, and how it did.
    begun: Option<Begun>,
    /// How often the end of the loop was passed since the last jump, and the frame seen last, and when the clock was read that said so.
    laps: i64,
    seen: i64,
    seen_at: Instant,
    quit: bool,
}
#[derive(Clone, Copy)]
struct Begun {
    seq: Id,
    t: Time,
    speed: f64,
    range: Option<(Time, Time)>,
    review: bool,
}
impl Inner {
    fn live(&self) -> Live {
        Live {
            playing: self.st.playing,
            t: self.st.t,
            speed: self.st.speed,
            rate: self.rate,
            lap: self.lap,
            anchor_t: self.anchor_t,
            anchor: self.anchor,
        }
    }
}
/// What the display and the position need to know of the transport, published whenever it changes: who reads it never waits for a thread that
/// holds the transport, which the scheduler may have put to sleep.
#[derive(Clone, Copy, PartialEq)]
struct Live {
    playing: bool,
    t: Time,
    speed: f64,
    rate: FrameRate,
    lap: Option<Lap>,
    anchor_t: Time,
    anchor: Instant,
}
impl Live {
    /// Time of the playhead on a clock that may run on past the end of a loop; `raw`: the master clock, None: the wall clock.
    fn clock(&self, raw: Option<Time>) -> Time {
        raw.unwrap_or_else(|| self.anchor_t + Time::from_secs(self.anchor.elapsed().as_secs_f64() * self.speed))
    }
    fn now(&self, raw: Option<Time>) -> Time {
        if !self.playing {
            return self.t;
        }
        let t = self.clock(raw);
        self.lap.map_or(t, |l| l.wrap(t, self.rate, self.speed))
    }
}
/// The transport, held to be changed; what changed is published when it is let go.
struct Change<'a> {
    g: Held<'a, { rank::TRANSPORT }, Inner>,
    live: &'a ArcSwap<Live>,
}
impl std::ops::Deref for Change<'_> {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.g
    }
}
impl std::ops::DerefMut for Change<'_> {
    fn deref_mut(&mut self) -> &mut Inner {
        &mut self.g
    }
}
impl Drop for Change<'_> {
    fn drop(&mut self) {
        let l = self.g.live();
        if **self.live.load() != l {
            self.live.store(Arc::new(l))
        }
    }
}
/// Loop [lo, hi) in frames.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Lap {
    lo: i64,
    hi: i64,
}
impl Lap {
    fn len(self) -> i64 {
        self.hi - self.lo
    }
    fn times(self, rate: FrameRate) -> (Time, Time) {
        (rate.from_frame(self.lo), rate.from_frame(self.hi))
    }
    /// Time of a clock that may run on past the end.
    fn wrap(self, t: Time, rate: FrameRate, speed: f64) -> Time {
        let (a, b) = self.times(rate);
        if (speed >= 0.0 && t >= b) || (speed < 0.0 && t < a) { a + Time((t - a).0.rem_euclid((b - a).0.max(1))) } else { t }
    }
    /// Where playing starts when it would start behind the end.
    fn enter(self, t: Time, rate: FrameRate, speed: f64) -> Time {
        let f = rate.to_frame(t);
        match speed >= 0.0 {
            true if f >= self.hi => rate.from_frame(self.lo),
            false if f < self.lo => rate.from_frame(self.hi - 1),
            _ => t,
        }
    }
    /// Frame with running number `u`: numbers go on counting across the end.
    fn frame(self, u: i64, dir: i64) -> i64 {
        if dir > 0 {
            if u < self.hi { u } else { self.lo + (u - self.lo).rem_euclid(self.len()) }
        } else if u >= self.lo {
            u
        } else {
            self.hi - 1 - (self.hi - 1 - u).rem_euclid(self.len())
        }
    }
}
/// Where playing is: frame and its running number.
struct Here {
    f: i64,
    u: i64,
}
struct Master(Arc<dyn MasterClock>);
/// What is shown instead of the document: a draft (hover preview) or the throwaway timeline of a media item (source).
#[derive(Clone)]
pub struct Program {
    pub project: ProjectRef,
    pub seq: Id,
}
pub struct Playback {
    doc: Arc<Document>,
    program: Ranked<{ rank::PROGRAM }, Option<Program>>,
    cache: ArcSwapOption<crate::cache::Cache>,
    reader: Reader,
    /// Of albums: the photos beside the one that is looked at.
    pub(crate) beside: Arc<photos::Ahead>,
    m: Ranked<{ rank::TRANSPORT }, Inner>,
    live: ArcSwap<Live>,
    /// Wakes the render thread; changed with `m` held, read without.
    dirty: AtomicU64,
    /// The last of them of which the render thread has made a still picture.
    rested: AtomicU64,
    /// Counts starts, seeks and other jumps; frames made before the last one are not shown.
    jump: AtomicU64,
    cv: Condvar,
    /// Frames to show next with their running numbers.
    queue: Ranked<{ rank::QUEUE }, VecDeque<(i64, Arc<ViewerFrame>)>>,
    cur: ArcSwapOption<ViewerFrame>,
    /// The film beside the refreshes of the display that asks (`current_for`).
    pace: Mutex<Pace>,
    /// What was shown last, with the jump and the running numbers, for displays that are not as far (`also_for`), and when one of those asked last (host time, ns).
    past: Mutex<(u64, VecDeque<(i64, Arc<ViewerFrame>)>)>,
    also: AtomicU64,
    serial: AtomicU64,
    /// Still pictures that were shown.
    stills: AtomicU64,
    /// It is being checked (`check`), with what; and what came of it the last time.
    checks: AtomicBool,
    check: Mutex<Option<check::Check>>,
    checked: Mutex<Option<Checked>>,
    tally: Ranked<{ rank::WINDOW }, Tally>,
    /// The last frame that is due, as the thread that draws knows it, and since which jump.
    end: AtomicI64,
    end_of: AtomicU64,
    /// Who said how it is looked at: nobody who still shows it, a window, those who see it elsewhere. Changed with `m` held.
    shown_by: AtomicU8,
    /// When a display last asked for a picture (host time, ns).
    asked: AtomicU64,
    /// Milliseconds after which a display that does not ask does not look (`Tally::ask`).
    away: AtomicU64,
    rendered: AtomicU64,
    gpu_us: AtomicU32,
    in_flight: AtomicU32,
    fps_win: Ranked<{ rank::WINDOW }, VecDeque<Instant>>,
    /// It calls other playbacks, and other threads ask it for the position meanwhile (Q-038): handed out, never held while it is called.
    clock: ArcSwapOption<Master>,
    wake: Ranked<{ rank::WAKE }, Option<Arc<dyn Fn() + Send + Sync>>>,
    begin: Ranked<{ rank::WAKE }, Option<Arc<dyn Fn() + Send + Sync>>>,
    /// Called on the thread that put the playhead somewhere, began or stopped.
    put: Ranked<{ rank::WAKE }, Option<Arc<dyn Fn() + Send + Sync>>>,
    /// Why the last picture could not be made, and the number of the first that was begun afterwards: one that was already being drawn does not
    /// mean that all is well again.
    failed: Ranked<{ rank::FAILED }, Option<(Arc<str>, u64)>>,
    /// Asked by the render thread alone.
    kept_ahead: Mutex<KeptAhead>,
    /// Somebody who was told of a picture panicked.
    hurt: AtomicBool,
    /// Where a loop was begun, whose picture stands there already (which jump, frame).
    head: Mutex<Option<(u64, i64)>>,
    /// The timeline in the frame of the job that is looked at.
    framing: Ranked<{ rank::FRAMING }, Option<Framed>>,
    /// The timeline whose grade ends at a node, as long as both are the same.
    ended: Mutex<Option<Ended>>,
    /// What is on the screen of the frame (`set_seen`).
    seen: Mutex<Option<[f32; 4]>>,
    /// When the last still picture was made.
    still: Ranked<{ rank::WINDOW }, Option<Instant>>,
    /// Counts what was forgotten (`forget`).
    epoch: AtomicU64,
    trouble: Ranked<{ rank::WINDOW }, Trouble>,
    errors: AtomicU64,
    arrival: ArcSwapOption<Arrival>,
    alive: AtomicBool,
    /// It has been told to end: no picture is begun any more.
    over: AtomicBool,
    mute_scrub: AtomicBool,
}
/// Receives every drawing that ends, with what is to be done then.
type Arrive = dyn Fn(GpuTiming, Box<dyn FnOnce(GpuTiming) + Send>) + Send + Sync;
struct Arrival(Box<Arrive>);
/// What the GPU could not draw lately.
#[derive(Default)]
struct Trouble {
    /// In a row.
    fails: u32,
    /// The size is divided by two to this power.
    small: u32,
    last: Option<Instant>,
    said: Option<Instant>,
}
impl Trouble {
    /// After an error the same is tried once more, then in half the size, then in a quarter. True: it is logged, which is not done for every
    /// picture of many that fail one after another.
    fn failed(&mut self, now: Instant) -> bool {
        self.fails += 1;
        self.last = Some(now);
        if self.fails > 1 {
            self.small = (self.small + 1).min(2)
        }
        let say = self.said.is_none_or(|t| now - t >= WELL);
        if say {
            self.said = Some(now)
        }
        say
    }
    fn worked(&mut self) {
        self.fails = 0
    }
    /// How much smaller a picture is drawn now: the whole size is tried again when all went well for a while.
    fn smaller(&mut self, now: Instant) -> u32 {
        if self.fails == 0 && self.last.is_none_or(|t| now - t >= WELL) {
            self.small = 0
        }
        self.small
    }
    /// How long to wait before the next try, ms.
    fn wait(&self, now: Instant) -> u64 {
        let Some(t) = self.last.filter(|_| self.fails > 0) else { return 0 };
        let all = Duration::from_millis((RETRY << (self.fails - 1).min(5)).min(5_000));
        all.saturating_sub(now - t).as_millis() as u64
    }
}
/// After this long without an error the whole size is tried again.
const WELL: Duration = Duration::from_secs(10);
/// What somebody said who panicked.
fn panicked(e: &(dyn std::any::Any + Send)) -> &str {
    e.downcast_ref::<String>().map(|s| s.as_str()).or(e.downcast_ref::<&str>().copied()).unwrap_or("")
}
/// A picture that the GPU draws, or the last one again.
enum Made {
    Drawing(Arc<ViewerFrame>),
    Held(Arc<ViewerFrame>),
}
impl Made {
    fn frame(&self) -> &Arc<ViewerFrame> {
        match self {
            Made::Drawing(v) | Made::Held(v) => v,
        }
    }
}
struct Ended {
    p: ProjectRef,
    seq: SequenceRef,
    at: (Id, Id),
    is: Option<(ProjectRef, SequenceRef)>,
}
struct Framed {
    p: ProjectRef,
    seq: SequenceRef,
    set: Arc<ExportSettings>,
    f: Framing,
}
/// The picture being waited for is not wanted any more. While the playhead is dragged there is a newer one all the time: then one is let
/// finish now and again, or nothing would be seen until the pointer rests; but a file that does not answer holds nobody up.
fn superseded(newer: bool, since_shown: Option<Duration>, waited: Duration) -> bool {
    newer && (since_shown.is_some_and(|t| t < Duration::from_millis(150)) || waited > Duration::from_millis(1500))
}
/// A picture that could not be made is tried again after this long.
const RETRY: u64 = 200;
const AHEAD: usize = 6;
/// A display that shows what is drawn later than this (ns) does not say so truly.
const FAR: u64 = 100_000_000;
/// So many of those that were shown are there still for a display that is not as far as the one that asks for them.
const PAST: usize = 3;
/// A playhead that has not been moved for this long (ms) has been put down.
const REST: u64 = 150;
/// Frames that are made ahead of it, so that playing begins with them.
const READY: i64 = 12;
impl Playback {
    pub fn new(doc: Arc<Document>, frames: Arc<FrameServer>) -> Arc<Playback> {
        let st = PlayState { seq: 0, of: 0, t: Time::ZERO, playing: false, speed: 1.0, review: false, looping: false, mark_in: None, mark_out: None };
        let p = Arc::new(Playback {
            doc: doc.clone(),
            program: Ranked::new(None),
            cache: ArcSwapOption::empty(),
            reader: frames.reader(pn_media::Priority::Interactive),
            beside: photos::Ahead::new(&frames),
            m: Ranked::new(Inner {
                st,
                view: ViewSettings::default(),
                range: None,
                peek: None,
                anchor_t: Time::ZERO,
                anchor: Instant::now(),
                played: 0,
                rate: FrameRate::default(),
                lap: None,
                review: None,
                begun: None,
                laps: 0,
                seen: 0,
                seen_at: Instant::now(),
                quit: false,
            }),
            live: ArcSwap::from_pointee(Live { playing: false, t: Time::ZERO, speed: 1.0, rate: FrameRate::default(), lap: None, anchor_t: Time::ZERO, anchor: Instant::now() }),
            dirty: 1.into(),
            rested: 0.into(),
            jump: 0.into(),
            cv: Condvar::new(),
            queue: Ranked::default(),
            cur: ArcSwapOption::empty(),
            pace: Mutex::default(),
            past: Mutex::default(),
            also: 0.into(),
            serial: AtomicU64::new(1),
            stills: 0.into(),
            checks: false.into(),
            check: Mutex::default(),
            checked: Mutex::default(),
            tally: Ranked::default(),
            end: 0.into(),
            end_of: 0.into(),
            shown_by: BY_NOBODY.into(),
            asked: 0.into(),
            away: 1000.into(),
            rendered: 0.into(),
            gpu_us: 0.into(),
            in_flight: 0.into(),
            fps_win: Ranked::default(),
            clock: ArcSwapOption::empty(),
            wake: Ranked::new(None),
            begin: Ranked::new(None),
            put: Ranked::new(None),
            failed: Ranked::new(None),
            kept_ahead: Mutex::default(),
            hurt: false.into(),
            head: Mutex::new(None),
            framing: Ranked::new(None),
            ended: Mutex::default(),
            seen: Mutex::default(),
            still: Ranked::default(),
            epoch: 0.into(),
            trouble: Ranked::default(),
            errors: 0.into(),
            arrival: ArcSwapOption::empty(),
            alive: AtomicBool::new(false),
            over: AtomicBool::new(false),
            mute_scrub: AtomicBool::new(false),
        });
        let w = Arc::downgrade(&p);
        let open = AtomicU64::new(doc.opened());
        doc.listen(move |proj, _| {
            if let Some(p) = w.upgrade() {
                // not the uuid: Save As gives the project that is open another one
                let now = p.doc.opened();
                let other = open.swap(now, AcqRel) != now;
                if other {
                    p.rest();
                }
                let c = p.master_clock();
                if let Some(c) = c {
                    c.project_changed(proj)
                }
                if p.is_playing() {
                    // the change is seen after two frames; the rest of the queue is made again
                    p.queue.lock().truncate(2);
                }
                p.invalidate()
            }
        });
        p
    }
    /// Nothing of what was open plays or is shown any more (another project takes its place).
    pub fn rest(&self) {
        self.pause();
        *self.program.lock() = None;
        {
            let mut g = self.change();
            (g.st.seq, g.st.t, g.peek) = (0, Time::ZERO, None);
            (g.range, g.lap) = (None, None);
            (g.review, g.st.review) = (None, false);
            self.jump.fetch_add(1, AcqRel);
        }
        self.queue.lock().clear();
        self.forget();
        *self.failed.lock() = None;
        self.invalidate();
    }
    /// Why there is no picture, in words.
    pub fn error(&self) -> Option<Arc<str>> {
        self.failed.lock().as_ref().map(|f| f.0.clone())
    }
    /// Shows `program` instead of the document until cleared. Position and transport stay as they are.
    pub fn set_program(&self, program: Option<Program>) {
        let mut cur = self.program.lock();
        let same = match (&*cur, &program) {
            (None, None) => true,
            (Some(a), Some(b)) => a.seq == b.seq && Arc::ptr_eq(&a.project, &b.project),
            _ => false,
        };
        if !same {
            *cur = program;
            drop(cur);
            {
                // a picture that is being queued was made before it, or sees it
                let _g = self.m.lock();
                self.jump.fetch_add(1, AcqRel);
            }
            self.queue.lock().clear();
            self.invalidate();
        }
    }
    pub fn program(&self) -> Option<Program> {
        self.program.lock().clone()
    }
    /// The project that is being shown.
    pub fn project(&self) -> ProjectRef {
        self.program.lock().as_ref().map(|x| x.project.clone()).unwrap_or_else(|| self.doc.snapshot())
    }
    /// The timeline that is being shown.
    pub fn sequence(&self) -> Option<SequenceRef> {
        let st = self.m.lock().st.clone();
        self.seq_of(&self.project(), &st)
    }
    /// The render thread starts on first use (headless tools never pay for it).
    fn ensure_thread(self: &Arc<Self>) {
        if self.alive.swap(true, AcqRel) {
            return;
        }
        let me = Arc::downgrade(self);
        sys::spawn("pounce.playback", sys::Qos::UserInteractive, move || {
            loop {
                let Some(p) = me.upgrade() else { return };
                let seen = p.dirty.load(Acquire);
                let go = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| autorelease(|| p.step())));
                match go {
                    Ok(false) => return,
                    Ok(true) => {}
                    // a picture like any other that could not be made (E-10): said, and tried again when it can be different
                    Err(e) => {
                        p.cannot(format!("internal error: {}", panicked(&*e)));
                        let playing = p.is_playing();
                        p.idle(seen, if playing { RETRY } else { 60_000 })
                    }
                }
                drop(p);
            }
        });
    }
    /// Pictures are kept, and found, here.
    pub fn set_cache(&self, c: Arc<crate::cache::Cache>) {
        self.cache.store(Some(c))
    }
    pub fn set_clock(&self, c: Arc<dyn MasterClock>) {
        self.clock.store(Some(Arc::new(Master(c))))
    }
    /// Called (on the render thread) whenever a new frame is available.
    pub fn on_frame(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.wake.lock() = Some(Arc::new(f))
    }
    /// Called when playing begins.
    pub fn on_start(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.begin.lock() = Some(Arc::new(f))
    }
    /// Called on the thread that put the playhead somewhere, began to play or stopped. (Not for every frame that is played.)
    pub fn on_put(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.put.lock() = Some(Arc::new(f))
    }
    fn was_put(&self) {
        let f = self.put.lock().clone();
        if let Some(f) = f {
            f()
        }
    }
    pub fn invalidate(&self) {
        self.dirt();
        self.cv.notify_all();
    }
    /// Everything that was asked for of a still picture is done, and that picture is the one that is shown.
    pub fn settled(&self) -> bool {
        self.rested.load(Acquire) == self.dirty.load(Acquire) && self.current().is_some_and(|c| c.complete && c.serial + 1 == self.serial.load(Relaxed))
    }
    /// What a viewer shows and how large; from now on frames are made.
    pub fn set_view(self: &Arc<Self>, v: ViewSettings) {
        self.look(v);
        // after it: the first picture has its size
        self.ensure_thread()
    }
    fn look(&self, v: ViewSettings) {
        let mut g = self.m.lock();
        self.shown_by.store(BY_WINDOW, Release);
        if !g.view.same(&v) {
            g.view = v;
            self.dirty.fetch_add(1, AcqRel);
            drop(g);
            self.cv.notify_all();
        }
    }
    /// A window shows it, as it said last (`set_view`).
    pub fn in_window(&self) -> bool {
        self.shown_by.load(Acquire) == BY_WINDOW
    }
    /// The windows show something else now: the next one that shows it says again how it looks at it.
    pub fn left_window(&self) {
        if self.in_window() {
            let _g = self.m.lock();
            let _ = self.shown_by.compare_exchange(BY_WINDOW, BY_NOBODY, AcqRel, Relaxed);
        }
    }
    /// For those who see it elsewhere (`live`): while no window shows it, it is drawn for them, so large (`size`); the timeline, and nothing that a tool of the window
    /// showed in its place.
    pub(crate) fn seen_elsewhere(self: &Arc<Self>, size: impl Fn(&Sequence) -> (u32, u32)) {
        if self.in_window() {
            return;
        }
        let Some((w, h)) = self.sequence().map(|s| size(&s)) else { return };
        {
            let mut g = self.m.lock();
            // (a window that shows it from this moment on has said how)
            if self.in_window() {
                return;
            }
            self.shown_by.store(BY_OTHERS, Release);
            let v = ViewSettings { w, h, quality: Quality::Normal, only: None, key: None, whole: None, without: None, upto: None, output: None, job: None, fewer: 1, ..g.view.clone() };
            if !g.view.same(&v) {
                g.view = v;
                self.dirty.fetch_add(1, AcqRel);
                self.cv.notify_all()
            }
        }
        self.ensure_thread()
    }
    /// How small playback decodes (1, 2, 4).
    pub fn set_decode(&self, d: u8) {
        let mut g = self.m.lock();
        if g.view.decode != d {
            g.view.decode = d;
            self.dirty.fetch_add(1, AcqRel);
            drop(g);
            self.cv.notify_all();
        }
    }
    pub fn view(&self) -> ViewSettings {
        self.m.lock().view.clone()
    }
    /// The picture without grades, without effects, without compositions, or without several of them; nothing of the project changes.
    pub fn set_bypass(&self, grades: bool, fx: bool, comps: bool) {
        let mut g = self.m.lock();
        if (g.view.no_grades, g.view.no_fx, g.view.no_comps) != (grades, fx, comps) {
            (g.view.no_grades, g.view.no_fx, g.view.no_comps) = (grades, fx, comps);
            self.dirty.fetch_add(1, AcqRel);
            drop(g);
            self.queue.lock().truncate(2);
            self.cv.notify_all();
        }
    }
    /// Where a timeline that shows everything around is looked at, and which eye of both is seen; nothing of the project changes.
    pub fn set_look(&self, look: Option<[f32; 3]>, eye: u8) {
        let mut g = self.m.lock();
        if (g.view.look, g.view.eye) != (look, eye) {
            (g.view.look, g.view.eye) = (look, eye);
            self.dirty.fetch_add(1, AcqRel);
            drop(g);
            self.queue.lock().truncate(2);
            self.cv.notify_all();
        }
    }
    /// Sound is heard while the playhead is dragged or stepped.
    pub fn set_scrub(&self, on: bool) {
        self.mute_scrub.store(!on, Relaxed)
    }
    pub fn scrubs(&self) -> bool {
        !self.mute_scrub.load(Relaxed)
    }
    fn seq_of(&self, p: &ProjectRef, st: &PlayState) -> Option<SequenceRef> {
        if let Some(x) = self.program.lock().as_ref() {
            return x.project.seq(x.seq).cloned();
        }
        // (while another film takes the place of this one, until `rest`, and when the window says what it has seen before that)
        let here = st.seq != 0 && st.of == self.doc.here().0;
        p.seq(if here { st.seq } else { p.active_sequence }).or_else(|| p.active()).cloned()
    }
    /// What the master clock says: the sound's wraps at the end of a loop, the wall clock (no master) runs on. Asked without the transport held.
    fn master(&self) -> Option<Time> {
        self.master_clock().and_then(|c| c.position())
    }
    /// The same, and when it was asked: of two threads the one that asked first may come second to what is made of it.
    fn read(&self) -> (Option<Time>, Instant) {
        let at = Instant::now();
        (self.master(), at)
    }
    fn master_clock(&self) -> Option<Arc<dyn MasterClock>> {
        self.clock.load().as_ref().map(|c| c.0.clone())
    }
    fn now(&self, g: &Inner) -> Time {
        g.live().now(self.master())
    }
    /// The transport, to be changed.
    fn change(&self) -> Change<'_> {
        Change { g: self.m.lock(), live: &self.live }
    }
    /// The render thread has something to look at.
    fn dirt(&self) {
        let _g = self.m.lock();
        self.dirty.fetch_add(1, AcqRel);
    }
    /// `now` while playing, with the running number that tells the passes of a loop apart. `at`: when the clock was read.
    fn here(g: &mut Inner, (raw, at): (Option<Time>, Instant)) -> Here {
        let raw = g.live().clock(raw);
        let f = g.rate.to_frame(g.lap.map_or(raw, |l| l.wrap(raw, g.rate, g.st.speed)));
        let dir = if g.st.speed >= 0.0 { 1 } else { -1 };
        if let Some(l) = g.lap {
            let on = dir * (g.rate.to_frame(raw) - f) / l.len();
            let back = dir * (g.seen - f);
            // read before what was seen last, by a thread that was held up: what lies behind the end of it is of the pass before, and is no news
            if at < g.seen_at {
                let before = i64::from(-2 * back >= l.len());
                return Here { f, u: f + dir * (g.laps - before).max(0) * l.len() };
            }
            // a clock that runs on past the end counts its passes since it began. One that comes back to the beginning may be read a moment past the end as well,
            // and knows of one pass: that is not how many there were
            if on > g.laps {
                g.laps = on
            } else if back > 0 && 2 * back >= l.len() {
                g.laps += 1
            }
        }
        (g.seen, g.seen_at) = (f, at);
        Here { f, u: f + dir * g.laps * g.lap.map_or(0, Lap::len) }
    }
    /// The stretch that is played: a range, the marks or the whole timeline when looping, else up to the end.
    fn stretch(seq: &Sequence, st: &PlayState, range: Option<(Time, Time)>) -> (i64, i64) {
        let end = seq.frame_count();
        let whole = (0, end);
        let (lo, hi) = match range {
            Some((a, b)) => (seq.rate.to_frame(a).max(0), seq.rate.to_frame(b).min(end)),
            None if st.looping => {
                (seq.mark_in.map_or(0, |m| seq.rate.to_frame(m)), seq.mark_out.map_or(end, |m| seq.rate.to_frame(m)).min(end))
            }
            None => whole,
        };
        if hi > lo { (lo, hi) } else { whole }
    }
    fn lap_of(seq: &Sequence, st: &PlayState, range: Option<(Time, Time)>) -> Option<Lap> {
        let (lo, hi) = Self::stretch(seq, st, range);
        (st.looping && hi > lo).then_some(Lap { lo, hi })
    }
    /// Playing starts or goes on at `t`: everything that counts from there is reset.
    fn anchor(&self, g: &mut Inner, t: Time) {
        g.st.t = t;
        g.anchor_t = t;
        g.anchor = Instant::now();
        (g.seen, g.seen_at) = (g.rate.to_frame(t), g.anchor);
        g.laps = 0;
        self.jump.fetch_add(1, AcqRel);
        self.dirty.fetch_add(1, AcqRel);
    }
    pub fn state(&self) -> PlayState {
        let raw = self.master();
        let g = self.m.lock();
        let mut s = g.st.clone();
        s.t = g.live().now(raw);
        s
    }
    pub fn position(&self) -> Time {
        let raw = self.master();
        self.live.load().now(raw)
    }
    pub fn is_playing(&self) -> bool {
        self.live.load().playing
    }
    pub fn set_sequence(&self, id: Id) {
        self.set_sequence_of(self.doc.opened(), id)
    }
    /// The same of who has seen the film at that opening (`Document::opened`): it may be another one by now.
    pub fn set_sequence_of(&self, opened: u64, id: Id) {
        let mut g = self.change();
        if (g.st.of, g.st.seq) != (opened, id) {
            (g.st.of, g.st.seq) = (opened, id);
            let was = std::mem::replace(&mut g.st.playing, false);
            (g.range, g.lap) = (None, None);
            (g.review, g.st.review) = (None, false);
            self.jump.fetch_add(1, AcqRel);
            self.dirty.fetch_add(1, AcqRel);
            drop(g);
            self.queue.lock().clear();
            let c = self.master_clock();
            if let Some(c) = c.filter(|_| was) {
                c.stop()
            }
            self.cv.notify_all();
        }
    }
    pub fn play(self: &Arc<Self>, speed: f64) {
        self.start(speed, None, false)
    }
    /// Fast review: from where it is to the end, longer clips faster than short ones (`review::stretches`).
    pub fn play_review(self: &Arc<Self>) {
        self.start(1.0, None, true)
    }
    /// What plays goes on at another speed, without a gap and in the same direction; what does not play stays where it is.
    pub fn set_speed(self: &Arc<Self>, speed: f64) {
        let raw = self.master();
        let mut g = self.change();
        if !g.st.playing || !speed.is_finite() || speed == 0.0 {
            return;
        }
        (g.review, g.st.review) = (None, false);
        let v = speed.abs().copysign(g.st.speed);
        let at = g.live().now(raw);
        self.turn(&mut g, raw, v);
        drop(g);
        if let Some(c) = self.master_clock() {
            c.speed_is(v);
            c.set_speed(v, at)
        }
    }
    /// It plays at another speed from here on; the position does not jump.
    fn turn(&self, g: &mut Inner, raw: Option<Time>, speed: f64) {
        let now = g.live().clock(raw);
        (g.anchor_t, g.anchor) = (now, Instant::now());
        g.st.speed = speed;
        self.dirty.fetch_add(1, AcqRel);
    }
    /// Fast review: the part that the playhead has come to plays at its speed, and the next change is asked for.
    fn review(&self, seq: &SequenceRef, raw: Option<Time>) {
        let clock = self.master_clock();
        let mut g = self.change();
        if !g.st.playing || g.review.is_none() {
            return;
        }
        let (now, lap, rate) = (g.live().now(raw), g.lap, g.rate);
        let Some(r) = g.review.as_mut() else { return };
        let edited = r.of != Arc::as_ptr(seq) as usize;
        if edited {
            *r = Review::new(seq)
        }
        let Some(i) = r.at(now) else { return };
        let (want, asked) = (r.list[i].speed, r.asked == Some(i));
        let next = r.after(i, lap.map(|l| l.times(rate)));
        if g.st.speed != want {
            self.turn(&mut g, raw, want)
        }
        drop(g);
        if asked {
            return;
        }
        // one wish at a time: the next one only when what is heard plays as fast as this part
        if let Some(c) = &clock {
            if !c.speed_is(want) {
                return;
            }
            match next {
                Some((v, at)) if v != want => c.set_speed(v, at),
                // what was asked for before it was edited is not to come
                _ if edited => c.set_speed(want, now),
                _ => {}
            }
        }
        let mut g = self.change();
        if let Some(r) = g.review.as_mut().filter(|r| r.of == Arc::as_ptr(seq) as usize) {
            r.asked = Some(i)
        }
    }
    /// Plays [from, to) at `speed` and stops on its last frame; with looping on it repeats. A negative speed starts at the end.
    pub fn play_range(self: &Arc<Self>, from: Time, to: Time, speed: f64) {
        if to > from {
            self.start(speed, Some((from, to)), false)
        }
    }
    /// Stretch being played by `play_range`.
    pub fn range(&self) -> Option<(Time, Time)> {
        self.m.lock().range
    }
    fn start(self: &Arc<Self>, speed: f64, range: Option<(Time, Time)>, review: bool) {
        self.ensure_thread();
        let p = self.project();
        let mut g = self.change();
        let Some(seq) = self.seq_of(&p, &g.st) else { return };
        let mut t = self.now(&g);
        let end = seq.duration();
        if let Some((a, b)) = range {
            t = if speed >= 0.0 { a } else { b - seq.rate.frame_dur() }
        } else if speed > 0.0 && t >= end - seq.rate.frame_dur() {
            t = seq.mark_in.unwrap_or(Time::ZERO)
        } else if speed < 0.0 && t <= Time::ZERO {
            t = end - seq.rate.frame_dur()
        }
        g.range = range;
        (g.played, g.rate) = (seq.id, seq.rate);
        g.lap = Self::lap_of(&seq, &g.st, range);
        if let Some(l) = g.lap {
            t = l.enter(t, seq.rate, speed)
        }
        g.st.playing = true;
        g.review = review.then(|| Review::new(&seq));
        let asked = speed;
        let speed = g.review.as_ref().map_or(speed, |r| r.speed_at(t));
        (g.st.speed, g.st.review) = (speed, review);
        self.anchor(&mut g, seq.rate.snap_down(t.max(Time::ZERO)));
        let (t0, lap) = (g.st.t, g.lap);
        g.begun = Some(Begun { seq: seq.id, t: t0, speed: asked, range, review });
        drop(g);
        self.queue.lock().clear();
        if let Some(c) = self.cache.load_full() {
            c.playing_begins()
        }
        let f = self.begin.lock().clone();
        if let Some(f) = f {
            f()
        }
        let c = self.master_clock();
        if let Some(c) = c {
            c.set_loop(lap.map(|l| l.times(seq.rate)));
            c.start(&seq, &p, t0, speed);
            self.started(&*c, t0);
        }
        self.cv.notify_all();
        self.was_put()
    }
    /// What is played changed while playing (the loop, the marks, the rate, another timeline): go on from where we are with the new one.
    fn reloop(self: &Arc<Self>, p: &ProjectRef, seq: &SequenceRef, lap: Option<Lap>) {
        let mut g = self.change();
        if !g.st.playing {
            return;
        }
        let mut t = self.now(&g);
        g.lap = lap;
        (g.played, g.rate) = (seq.id, seq.rate);
        let speed = g.st.speed;
        if let Some(l) = lap {
            t = l.enter(t, seq.rate, speed)
        }
        self.anchor(&mut g, t.max(Time::ZERO));
        let t = g.st.t;
        let speed = self.reviewed(&mut g, t).unwrap_or(speed);
        drop(g);
        self.queue.lock().clear();
        let c = self.master_clock();
        if let Some(c) = c {
            c.set_loop(lap.map(|l| l.times(seq.rate)));
            c.start(seq, p, t, speed);
            self.started(&*c, t);
        }
    }
    /// A fast review that goes on at `t`: how fast it does there.
    fn reviewed(&self, g: &mut Inner, t: Time) -> Option<f64> {
        let r = g.review.as_mut()?;
        r.asked = None;
        let v = r.speed_at(t);
        g.st.speed = v;
        Some(v)
    }
    /// The clock runs from `t`. Who paused meanwhile (the other side that started at the same time) found nothing to stop yet.
    fn started(&self, c: &dyn MasterClock, t: Time) {
        if self.is_playing() { self.moved(t) } else { c.stop() }
    }
    /// The clock has followed a jump to `t`: what was made meanwhile for its old position is discarded, or it would stand in the queue until
    /// the playhead gets there.
    fn moved(&self, t: Time) {
        let mut g = self.change();
        if g.st.playing && g.st.t == t {
            self.anchor(&mut g, t);
            self.queue.lock().clear();
        }
    }
    pub fn pause(&self) {
        if self.halt() {
            self.was_put()
        }
    }
    /// False: it does not play.
    fn halt(&self) -> bool {
        let p = self.project();
        let mut g = self.change();
        if !g.st.playing {
            return false;
        }
        let t = self.now(&g);
        if let Some(s) = self.seq_of(&p, &g.st) {
            g.st.t = s.rate.snap_down(t.max(Time::ZERO))
        }
        g.st.playing = false;
        (g.range, g.lap) = (None, None);
        (g.review, g.st.review) = (None, false);
        self.jump.fetch_add(1, AcqRel);
        self.dirty.fetch_add(1, AcqRel);
        drop(g);
        let c = self.master_clock();
        if let Some(c) = c {
            c.stop()
        }
        self.cv.notify_all();
        true
    }
    fn begun_here(&self) -> Option<Begun> {
        let here = self.sequence()?;
        let b = self.m.lock().begun.filter(|b| b.seq == here.id)?;
        // (it may have become shorter)
        Some(Begun { t: b.t.min(here.duration() - here.rate.frame_dur()).max(Time::ZERO), ..b })
    }
    /// Where the last playing of this timeline began.
    pub fn began(&self) -> Option<Time> {
        self.begun_here().map(|b| b.t)
    }
    /// Plays again from where the last playing began, as it was asked for then (its speed, its stretch). False: nothing was played yet.
    pub fn again(self: &Arc<Self>) -> bool {
        let Some(b) = self.begun_here() else { return false };
        self.seek(b.t, false);
        self.start(b.speed, b.range, b.review);
        true
    }
    /// Stops, and the playhead goes back to where the playing began. False: nothing was played yet.
    pub fn back(self: &Arc<Self>) -> bool {
        let Some(b) = self.begun_here() else { return false };
        self.pause();
        self.seek(b.t, false);
        true
    }
    pub fn toggle(self: &Arc<Self>) {
        if self.is_playing() { self.pause() } else { self.play(1.0) }
    }
    /// Exact seek (snaps down to the frame). Works while playing.
    pub fn seek(self: &Arc<Self>, t: Time, scrub_audio: bool) {
        self.seek_to(t, scrub_audio, true);
        self.was_put()
    }
    /// Seek between frames (audio work): the picture shows the frame that contains `t`.
    pub fn seek_fine(self: &Arc<Self>, t: Time, scrub_audio: bool) {
        self.seek_to(t, scrub_audio, false);
        self.was_put()
    }
    /// While not playing, show the frame at `t` instead of the playhead's (skimming). The position does not change.
    pub fn peek(self: &Arc<Self>, t: Option<Time>) {
        let mut g = self.m.lock();
        if g.peek != t {
            g.peek = t;
            self.dirty.fetch_add(1, AcqRel);
            drop(g);
            self.ensure_thread();
            self.cv.notify_all();
        }
    }
    pub fn peeked(&self) -> Option<Time> {
        self.m.lock().peek
    }
    fn seek_to(self: &Arc<Self>, t: Time, scrub_audio: bool, snap: bool) {
        self.ensure_thread();
        let p = self.project();
        let mut g = self.change();
        let Some(seq) = self.seq_of(&p, &g.st) else { return };
        let mut t = t.max(Time::ZERO);
        if snap {
            t = seq.rate.snap_down(t)
        }
        if !g.st.playing {
            (g.played, g.rate) = (seq.id, seq.rate);
        }
        if let Some(l) = g.lap {
            t = l.enter(t, g.rate, g.st.speed)
        }
        self.anchor(&mut g, t);
        let playing = g.st.playing;
        let speed = self.reviewed(&mut g, t);
        drop(g);
        self.queue.lock().clear();
        let c = self.master_clock();
        if let Some(c) = c {
            if playing {
                if let Some(v) = speed {
                    c.speed_is(v);
                }
                c.seek(t);
                self.moved(t);
            } else if scrub_audio && self.scrubs() {
                c.scrub(&p, &seq, t)
            }
        }
        self.cv.notify_all();
    }
    pub fn step_frames(self: &Arc<Self>, n: i64) {
        self.pause();
        let p = self.project();
        let st = self.state();
        if let Some(s) = self.seq_of(&p, &st) {
            let f = (s.rate.to_frame(st.t) + n).max(0);
            self.seek(s.rate.from_frame(f), true)
        }
    }
    /// Playing repeats between the marks (or the whole timeline); also while it runs.
    pub fn set_loop(&self, on: bool) {
        let mut g = self.m.lock();
        if g.st.looping != on {
            g.st.looping = on;
            self.dirty.fetch_add(1, AcqRel);
            drop(g);
            self.cv.notify_all();
        }
    }
    /// After how long a display that does not ask does not look, for tests that wait longer.
    #[doc(hidden)]
    pub fn set_away(&self, d: Duration) {
        self.away.store(d.as_millis() as u64, Relaxed)
    }
    /// How drawings end, for tests: `f` gets every one and calls on when it likes, with another result if it likes.
    #[doc(hidden)]
    pub fn set_arrival(&self, f: impl Fn(GpuTiming, Box<dyn FnOnce(GpuTiming) + Send>) + Send + Sync + 'static) {
        self.arrival.store(Some(Arc::new(Arrival(Box::new(f)))))
    }
    /// Nothing is shown any more, also not what is being drawn.
    fn forget(&self) {
        self.epoch.fetch_add(1, AcqRel);
        self.cur.store(None)
    }
    /// Shows a picture that the GPU has finished, unless a later one is shown already. Nobody waits for anybody here.
    fn show(&self, v: &Arc<ViewerFrame>) -> bool {
        loop {
            let old = self.cur.load_full();
            if self.epoch.load(Acquire) != v.epoch || old.as_ref().is_some_and(|o| o.serial >= v.serial) {
                return false;
            }
            let was = self.cur.compare_and_swap(&old, Some(v.clone()));
            if was.as_ref().map(Arc::as_ptr) != old.as_ref().map(Arc::as_ptr) {
                continue;
            }
            if self.epoch.load(Acquire) != v.epoch {
                // forgotten at the same moment
                self.cur.compare_and_swap(&Some(v.clone()), None);
                return false;
            }
            let _ = v.shown.compare_exchange(0, pn_audio::device::host_time_ns(), AcqRel, Relaxed);
            return true;
        }
    }
    /// A still picture is there.
    fn show_still(&self, v: &Arc<ViewerFrame>) {
        if self.show(v) {
            self.stills.fetch_add(1, Relaxed);
            *self.still.lock() = Some(Instant::now());
        }
    }
    /// Everything on the GPU was made anew: what was drawn before is nothing to go by, and the frame where it stands or plays is drawn now, in its size.
    pub(crate) fn gpu_is_back(&self) {
        *self.trouble.lock() = Trouble::default();
        self.queue.lock().clear();
        self.invalidate()
    }
    /// The GPU has finished a picture, or could not. `still`: it is shown now; others wait in the queue for their time.
    fn drawn(&self, v: &Arc<ViewerFrame>, g: GpuTiming, still: bool) {
        self.gpu_us.store((g.gpu_ms * 1000.0) as u32, Relaxed);
        perf::stat("viewer.gpu").add(g.gpu_ms as f32);
        v.state.store(if g.ok { GOOD } else { BAD }, Release);
        self.in_flight.fetch_sub(1, AcqRel);
        if g.ok {
            self.trouble.lock().worked();
            self.failed.lock().take_if(|f| v.serial >= f.1);
            if still {
                self.show_still(v)
            }
            self.cv.notify_all();
        } else {
            let n = self.errors.fetch_add(1, Relaxed) + 1;
            let (say, again) = {
                let mut t = self.trouble.lock();
                (t.failed(Instant::now()), t.fails > 1)
            };
            let why = "the GPU could not draw the picture";
            if say {
                loge!("playback", "{why} ({n} so far); it is tried again")
            }
            if again {
                // (one that the next try cures is not worth a banner over the picture)
                *self.failed.lock() = Some((why.into(), self.serial.load(Acquire)));
            }
            // once more, after a while
            self.dirt();
            self.cv.notify_all();
        }
        // a thread of Metal: nothing unwinds into it, and it is said
        if let Err(e) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.woke())) {
            self.hurt.store(true, Release);
            self.cannot(format!("internal error: {}", panicked(&*e)));
        }
    }
    /// The frame that was shown last: for those who look at what others see. Nothing is asked for, and nothing counted.
    pub fn on_screen(&self) -> Option<Arc<ViewerFrame>> {
        self.cur.load_full()
    }
    /// No display has asked for a picture for so long.
    pub(crate) fn unasked(&self, d: Duration) -> bool {
        pn_audio::device::host_time_ns().saturating_sub(self.asked.load(Relaxed)) > d.as_nanos() as u64
    }
    /// Frame to show right now. Call once per display refresh.
    pub fn current(&self) -> Option<Arc<ViewerFrame>> {
        self.current_at(None)
    }
    /// The same for a display that shows it at this moment of the host clock (ns): what is drawn now is seen one or two refreshes later, and is what is heard then.
    pub fn current_at(&self, host: Option<u64>) -> Option<Arc<ViewerFrame>> {
        self.current_for(host.map(|at| Refresh { at, lasts: 0 }))
    }
    /// The same for a display that says how long it stands there too: the picture whose sound is heard in the middle of that time (`refresh`). None: what is due now.
    pub fn current_for(&self, r: Option<Refresh>) -> Option<Arc<ViewerFrame>> {
        self.asked.store(pn_audio::device::host_time_ns(), Relaxed);
        self.due_for(r)
    }
    /// What a further display shows at that refresh while this film plays: no picture is used up by it, and none counted. `pace`: its own.
    pub fn also_for(&self, r: Option<Refresh>, pace: &Mutex<Pace>) -> Option<Arc<ViewerFrame>> {
        let jump = self.jump.load(Acquire);
        let live = **self.live.load();
        if !live.playing {
            return self.cur.load_full();
        }
        self.also.store(pn_audio::device::host_time_ns(), Relaxed);
        let u = self.due_at(&live, jump, r, pace);
        let dir = if live.speed >= 0.0 { 1 } else { -1 };
        let is = |f: &&(i64, Arc<ViewerFrame>)| dir * f.0 <= dir * u && f.1.is(GOOD);
        {
            let q = self.queue.lock();
            if self.jump.load(Acquire) != jump {
                return self.cur.load_full();
            }
            if let Some(f) = q.iter().rev().find(is) {
                return Some(f.1.clone());
            }
        }
        let p = self.past.lock();
        let of = p.1.iter().rev().find(is).or(p.1.front()).filter(|_| p.0 == jump).map(|f| f.1.clone());
        drop(p);
        of.or_else(|| self.cur.load_full())
    }
    /// The frame that is due, for a display or for who takes the place of one.
    pub(crate) fn due(&self) -> Option<Arc<ViewerFrame>> {
        self.due_for(None)
    }
    /// The running number of the frame that belongs to a refresh; None: to this moment.
    fn due_at(&self, live: &Live, jump: u64, r: Option<Refresh>, pace: &Mutex<Pace>) -> i64 {
        let read = self.read();
        let now = live.clock(read.0);
        let dir = if live.speed >= 0.0 { 1 } else { -1 };
        // only a loop counts its passes with the transport held
        let here = live.lap.map(|l| (l, Self::here(&mut self.m.lock(), read)));
        let Some(r) = r else { return here.map_or_else(|| live.rate.to_frame(now), |h| h.1.u) };
        let at = pn_audio::device::host_time_ns();
        let mut p = pace.lock();
        let ahead = r.at.saturating_sub(at).min(FAR) + p.middle(r, live.rate, live.speed);
        let on = now + Time::from_secs(ahead as f64 * 1e-9 * live.speed);
        let known = self.master_clock().and_then(|c| c.position_at(at + ahead));
        let then = p.steady(jump, live.speed, known.unwrap_or(on), at + ahead);
        drop(p);
        let Some((l, here)) = here else { return live.rate.to_frame(then) };
        // the end of the loop may lie between now and then
        let n = l.len();
        let far = dir * (live.rate.to_frame(l.wrap(then, live.rate, live.speed)) - here.f);
        here.u + dir * if 2 * far < -n { far + n } else { far }
    }
    fn due_for(&self, r: Option<Refresh>) -> Option<Arc<ViewerFrame>> {
        // first the count, then the clock
        let jump = self.jump.load(Acquire);
        let live = **self.live.load();
        let due = live.playing.then(|| (if live.speed >= 0.0 { 1 } else { -1 }, self.due_at(&live, jump, r, &self.pace)));
        if let Some((dir, u)) = due {
            let mut q = self.queue.lock();
            if self.jump.load(Acquire) != jump {
                // the clock was read on another side of the jump than the pictures are
                return self.cur.load_full();
            }
            // the last one that is due and drawn; those before it are too late. One that went wrong is never shown, and while one is only being
            // drawn the last one stays
            let due = q.iter().take_while(|f| dir * f.0 <= dir * u).count();
            let mut pick = None;
            let step = dir * live.speed.abs().max(1.0).round() as i64;
            let mut new = false;
            {
                let mut t = self.tally.lock();
                t.ask(jump, Instant::now(), Duration::from_millis(self.away.load(Relaxed)));
                match (0..due).rev().find(|i| q[*i].1.is(GOOD)) {
                    Some(i) => {
                        q.drain(..i);
                        pick = q.pop_front();
                        if let Some((u, f)) = &pick {
                            new = !f.faults.iter().any(|f| f.late());
                            t.show(*u, step, i as u64, new)
                        }
                    }
                    None => {
                        let bad = q.iter().take(due).take_while(|f| f.1.is(BAD)).count();
                        if let Some((u, _)) = bad.checked_sub(1).and_then(|i| q.get(i)) {
                            t.lose(*u, step, bad as u64)
                        }
                        q.drain(..bad);
                    }
                }
                // the clock runs on at the end until the player has stopped
                if self.end_of.load(Acquire) == jump {
                    let end = self.end.load(Acquire);
                    t.due(if dir > 0 { u.min(end) } else { u.max(end) }, step)
                }
            }
            drop(q);
            if let Some(p) = pick.as_ref().filter(|_| self.also_seen()) {
                let mut g = self.past.lock();
                if g.0 != jump {
                    *g = (jump, VecDeque::new())
                }
                g.1.push_back(p.clone());
                if g.1.len() > PAST {
                    g.1.pop_front();
                }
            }
            self.late(dir, u, pick.as_ref());
            if let Some((_, f)) = pick {
                if new {
                    let mut w = self.fps_win.lock();
                    w.push_back(Instant::now());
                    while w.front().is_some_and(|x| x.elapsed().as_secs_f32() > 1.0) {
                        w.pop_front();
                    }
                }
                self.show(&f);
                self.cv.notify_all();
            }
        }
        if due.is_none() {
            // (nobody is further than what stands)
            self.past.lock().1.clear()
        }
        self.cur.load_full()
    }
    /// A further display has asked of late what it shows.
    fn also_seen(&self) -> bool {
        let t = self.also.load(Relaxed);
        t > 0 && pn_audio::device::host_time_ns().saturating_sub(t) < 1_000_000_000
    }
    /// Frames between the last one that was shown and this one were not ready in time.
    fn late(&self, dir: i64, u: i64, pick: Option<&(i64, Arc<ViewerFrame>)>) {
        let (Some(c), Some(cur)) = (self.cache.load_full(), self.cur.load_full()) else { return };
        let behind = dir * (u - pick.map_or(u, |p| p.0));
        if pick.is_some_and(|p| p.1.seq == cur.seq) && behind > 0 {
            c.was_late(cur.seq, pick.map_or(0, |p| p.1.frame))
        }
    }
    pub fn stats(&self) -> Stats {
        let fps = self.fps_win.lock().len() as f32;
        let ahead = self.queue.lock().len() as u32;
        let (shown, dropped) = {
            let t = self.tally.lock();
            (t.shown, t.dropped())
        };
        Stats {
            shown: shown + self.stills.load(Relaxed),
            dropped,
            rendered: self.rendered.load(Relaxed),
            fps,
            ahead,
            gpu_ms: self.gpu_us.load(Relaxed) as f32 / 1000.0,
            errors: self.errors.load(Relaxed),
        }
    }
    pub fn reset_stats(&self) {
        self.stills.store(0, Relaxed);
        self.tally.lock().reset();
        self.errors.store(0, Relaxed);
        self.rendered.store(0, Relaxed)
    }
    fn opts(v: &ViewSettings, quality: Quality) -> RenderOpts {
        let decode = if quality == Quality::Draft { v.decode.max(v.fewer).min(4) } else { 1 };
        RenderOpts {
            quality,
            live: true,
            optimised: true,
            decode,
            bypass_grades: v.bypass || v.no_grades,
            bypass_fx: v.bypass || v.no_fx,
            bypass_comps: v.no_comps,
            look: v.look,
            eye: v.eye,
            raw: v.raw,
            proxy: v.proxy,
            only: v.only,
            key: v.key,
            output: v.output.clone(),
            ..RenderOpts::new(v.w, v.h)
        }
    }
    fn ended(&self, p: &ProjectRef, seq: &SequenceRef, at: (Id, Id)) -> Option<(ProjectRef, SequenceRef)> {
        let mut g = self.ended.lock();
        if let Some(e) = g.as_ref().filter(|e| e.at == at && Arc::ptr_eq(&e.p, p) && Arc::ptr_eq(&e.seq, seq)) {
            return e.is.clone();
        }
        let is = ending(p, seq, at);
        *g = Some(Ended { p: p.clone(), seq: seq.clone(), at, is: is.clone() });
        is
    }
    /// What is drawn at a time: the timeline, or the picture that the job writes of it, made by the code that writes it.
    fn plan(&self, p: &ProjectRef, seq: &SequenceRef, t: Time, view: &ViewSettings, quality: Quality) -> (Plan, RenderOpts) {
        let o = Self::opts(view, quality);
        let still = view.whole.filter(|_| view.job.is_none()).and_then(|id| unmoved(seq, id));
        let seq = still.as_ref().unwrap_or(seq);
        let less = view.without.filter(|_| view.job.is_none()).and_then(|w| lacking(p, seq, w));
        let (p, seq) = less.as_ref().map_or((p, seq), |x| (&x.0, &x.1));
        let ends = view.upto.filter(|_| view.job.is_none()).and_then(|at| self.ended(p, seq, at));
        let (p, seq) = ends.as_ref().map_or((p, seq), |x| (&x.0, &x.1));
        let mut g = self.framing.lock();
        let Some(set) = &view.job else {
            *g = None;
            return (Plan::build(p, seq, t, &o), o);
        };
        let o = RenderOpts {
            w: o.w,
            h: o.h,
            quality,
            exact: false,
            live: true,
            proxy: set.use_proxies || view.proxy,
            bypass_grades: set.bypass_grades || view.bypass || view.no_grades,
            bypass_fx: view.bypass || view.no_fx,
            bypass_comps: view.no_comps,
            only: view.only,
            key: view.key,
            ..Exporter::opts(p, seq, set)
        };
        if !g.as_ref().is_some_and(|f| Arc::ptr_eq(&f.p, p) && Arc::ptr_eq(&f.seq, seq) && Arc::ptr_eq(&f.set, set)) {
            let (w, h) = set.frame_size(seq);
            *g = Some(Framed { p: p.clone(), seq: seq.clone(), set: set.clone(), f: Framing::new(p, seq, set, w, h) });
        }
        let (fp, fs) = g.as_ref().expect("just made").f.at(t);
        drop(g);
        (Plan::build(&fp, &fs, t, &o), o)
    }
    #[allow(clippy::too_many_arguments)]
    fn render(
        self: &Arc<Self>,
        p: &ProjectRef,
        seq: &SequenceRef,
        frame: i64,
        view: &ViewSettings,
        playing: bool,
        rev: u64,
        stale: &dyn Fn() -> bool,
    ) -> Option<Made> {
        self.render_as(p, seq, frame, view, playing, rev, stale, true)
    }
    /// `whole`: it is what it is; else something in it stands in for a photo that is still being developed.
    #[allow(clippy::too_many_arguments)]
    fn render_as(
        self: &Arc<Self>,
        p: &ProjectRef,
        seq: &SequenceRef,
        frame: i64,
        view: &ViewSettings,
        playing: bool,
        rev: u64,
        stale: &dyn Fn() -> bool,
        whole: bool,
    ) -> Option<Made> {
        let t = seq.rate.from_frame(frame);
        let epoch = self.epoch.load(Acquire);
        // smaller after errors of the GPU
        let d = self.trouble.lock().smaller(Instant::now());
        let less = ViewSettings { w: (view.w >> d).max(16), h: (view.h >> d).max(16), ..view.clone() };
        let view = if d > 0 { &less } else { view };
        let (plan, o) = self.plan(p, seq, t, view, if playing { Quality::Draft } else { view.quality });
        let peak = plan.peak;
        let cache = self.cache.load_full();
        if let Some((found, cmd)) = cache.as_ref().and_then(|c| c.find(&plan, view, &gpu().main)) {
            let v = Arc::new(ViewerFrame {
                state: Arc::new(DRAWING.into()),
                shown: AtomicU64::new(0),
                epoch,
                tex: found.tex,
                detail: None,
                seq: seq.id,
                frame,
                t,
                photo: photos::of_frame(seq, t),
                complete: whole,
                faults: vec![],
                peak,
                out_space: p.color_of(&seq).output.clone(),
                rev,
                serial: self.serial.fetch_add(1, Relaxed),
                kept: Some(found.from),
            });
            self.begin(cmd, &v, playing);
            return Some(Made::Drawing(v));
        }
        // what is kept of its parts is not made again
        let parts = cache.as_ref().and_then(|c| c.with_parts(&plan, view));
        let on_parts = parts.is_some();
        let plan = parts.unwrap_or(plan);
        let set = self.reader.collect_until(&plan, Some(stale));
        if self.over.load(Acquire) || set.faults.iter().any(|f| f.fault == pn_media::Fault::Cancelled) {
            // nobody wants it any more
            return None;
        }
        if !whole && !set.faults.is_empty() {
            return None;
        }
        // what is only late has no picture of its own yet: the last one stays
        if set.faults.iter().any(|f| f.late()) {
            // (in an album the one before is another photo, also where the album changed under it: what is there of this one is drawn, and the rest of it when
            // it is developed)
            let same = |v: &Arc<ViewerFrame>| v.photo == photos::of_frame(seq, t);
            if let Some(v) = self.held(seq.id, view, playing).filter(same) {
                return Some(Made::Held(Arc::new(ViewerFrame {
                    state: v.state.clone(),
                    shown: AtomicU64::new(0),
                    epoch,
                    tex: v.tex.clone(),
                    detail: None,
                    seq: seq.id,
                    frame,
                    t,
                    photo: v.photo,
                    complete: false,
                    faults: set.faults.clone(),
                    peak: v.peak,
                    out_space: v.out_space.clone(),
                    rev,
                    serial: self.serial.fetch_add(1, Relaxed),
                    // an earlier one stands here: nothing of this moment was kept
                    kept: None,
                })));
            }
        }
        let lookup = self.reader.lookup(&set);
        let q = &gpu().main;
        let tex = plan.target(q, view.fmt);
        // (a player that is over does not stand in line for the GPU)
        let mut cmd = q.cmd_unless("viewer", &|| self.over.load(Acquire))?;
        let info = match Renderer::global().render(&mut cmd, &plan, &lookup, &tex, q) {
            Ok(i) => i,
            Err(e) => {
                self.cannot(format!("{e:#}"));
                return None;
            }
        };
        let v = Arc::new(ViewerFrame {
            state: Arc::new(DRAWING.into()),
            shown: AtomicU64::new(0),
            epoch,
            tex,
            detail: None,
            seq: seq.id,
            frame,
            t,
            photo: photos::of_frame(seq, t),
            complete: info.complete && whole,
            faults: set.faults.clone(),
            peak,
            out_space: o.output.unwrap_or_else(|| p.color_of(&seq).output.clone()),
            rev,
            serial: self.serial.fetch_add(1, Relaxed),
            kept: None,
        });
        let fence = self.begin(cmd, &v, playing);
        self.rendered.fetch_add(1, Relaxed);
        // what plays in a loop comes again; what plays once is kept only where that costs no frame
        let room = |c: &crate::cache::Cache| {
            !playing || self.m.lock().st.looping || c.has_room(self.gpu_us.load(Relaxed), (1e6 / seq.rate.fps().max(1.0)) as u32)
        };
        // (a photo is drawn again in no time, and at 100 % each step of a slider would be half a gigabyte of it)
        if let Some(c) = cache.filter(|c| whole && !seq.album && !on_parts && set.faults.is_empty() && room(c)) {
            c.keep(&plan, view, frame, &info, &v.tex, fence)
        }
        Some(Made::Drawing(v))
    }
    /// Hands a picture to the GPU. It is shown when the GPU has finished it, and only if it has: until then, and instead of it, what is shown
    /// stays.
    fn begin(self: &Arc<Self>, mut cmd: Cmd, v: &Arc<ViewerFrame>, playing: bool) -> Fence {
        let (me, w) = (self.clone(), v.clone());
        self.in_flight.fetch_add(1, AcqRel);
        cmd.on_done(move |g| match me.arrival.load_full() {
            Some(a) => (a.0)(g, Box::new(move |g| me.drawn(&w, g, !playing))),
            None => me.drawn(&w, g, !playing),
        });
        cmd.commit()
    }
    /// Tells the cache whose pictures are wanted. A size that is smaller for a moment (playing with few pixels, dragging) does not count.
    fn wanted(&self, seq: &Sequence, view: &ViewSettings, frame: i64, still: bool) {
        // (the size that is sent elsewhere is none that is kept)
        let sent = self.shown_by.load(Acquire) == BY_OTHERS;
        let Some(c) = self.cache.load_full().filter(|_| !sent && view.job.is_none() && self.program.lock().is_none()) else { return };
        c.see(seq.id, (still && view.quality > Quality::Draft).then_some((view.w, view.h)), view.proxy, frame, still)
    }
    /// The last picture there is of a timeline, in the size and format that is wanted. While playing also one that is still being drawn.
    fn held(&self, seq: Id, view: &ViewSettings, playing: bool) -> Option<Arc<ViewerFrame>> {
        let last = self.queue.lock().back().map(|f| f.1.clone()).filter(|v| v.is(GOOD) || playing && v.is(DRAWING));
        last.or_else(|| self.cur.load_full()).filter(|v| {
            v.seq == seq && (v.tex.width(), v.tex.height()) == (view.w, view.h) && v.tex.format() == view.fmt
        })
    }
    /// No picture, and why: said once, not for every frame.
    fn cannot(&self, why: String) {
        let next = self.serial.load(Acquire);
        let mut g = self.failed.lock();
        if g.as_ref().is_none_or(|f| *f.0 != *why) {
            loge!("playback", "render: {why}");
        }
        *g = Some((why.into(), next));
    }
    fn step(self: &Arc<Self>) -> bool {
        // first the counts, then what is shown and the clock: a change or a jump between them makes what follows out of date, and it is made again
        let (dirty, jump) = (self.dirty.load(Acquire), self.jump.load(Acquire));
        #[cfg(test)]
        tests::between(self);
        let rev = self.doc.revision();
        let p = self.project();
        let read = self.read();
        let (st, view, here, range, peek, lap, known) = {
            let mut g = self.m.lock();
            if g.quit {
                return false;
            }
            let here = g.st.playing.then(|| Self::here(&mut g, read));
            (g.st.clone(), g.view.clone(), here, g.range, g.peek, g.lap, (g.played, g.rate))
        };
        let Some(seq) = self.seq_of(&p, &st) else {
            self.reader.leave(None);
            self.forget();
            self.wait(dirty, 250);
            return true;
        };
        if let Some(here) = here {
            if st.review {
                self.review(&seq, read.0)
            }
            let dir: i64 = if st.speed >= 0.0 { 1 } else { -1 };
            let (lo, hi) = Self::stretch(&seq, &st, range);
            let want = Self::lap_of(&seq, &st, range);
            if want != lap || known != (seq.id, seq.rate) {
                self.reloop(&p, &seq, want);
                return true;
            }
            let end = if lap.is_some() { i64::MAX * dir } else if dir > 0 { hi - 1 } else { lo };
            self.end.store(end, Release);
            self.end_of.store(jump, Release);
            if lap.is_none() && ((dir > 0 && here.f >= hi) || (dir < 0 && here.f < lo)) {
                // (nobody stops it)
                self.halt();
                let f = if dir > 0 { (hi - 1).max(0) } else { lo };
                self.seek_to(seq.rate.from_frame(f), false, true);
                return true;
            }
            if self.hurt.swap(false, AcqRel) {
                self.idle(dirty, RETRY);
                return true;
            }
            // one that fails now and again is left out; when all fail, the GPU is asked less and less often
            let wait = Some(self.trouble.lock()).filter(|t| t.fails > 2).map_or(0, |t| t.wait(Instant::now()));
            if wait > 0 {
                self.wait(dirty, wait.min(100));
                return true;
            }
            let frame = |u: i64| lap.map_or(u, |l| l.frame(u, dir));
            let last = self.queue.lock().back().map(|f| f.0);
            let mult = st.speed.abs().max(1.0).round() as i64;
            let next = match last {
                Some(l) => l + dir * mult,
                None => {
                    let there = self
                        .cur
                        .load()
                        .as_ref()
                        .is_some_and(|c| (c.seq, c.frame, c.t) == (seq.id, here.f, seq.rate.from_frame(here.f)));
                    if there && lap.is_some() && self.tally.lock().last(jump).is_none() {
                        // a loop comes back to it, as it plays and not as it stood still: it is drawn when there is time
                        *self.head.lock() = Some((jump, here.f))
                    }
                    here.u + if there { dir * mult } else { 0 }
                }
            };
            let next = if dir > 0 { next.max(here.u) } else { next.min(here.u) };
            // the display may have gone on since the clock was read, and has used up the queue: nothing that it is past is drawn again, or the
            // picture would go back
            let given = if last.is_none() { self.tally.lock().last(jump) } else { None };
            let next = given.map_or(next, |g| if dir > 0 { next.max(g + mult) } else { next.min(g - mult) });
            let f = frame(next);
            let past = f < 0 || (lap.is_none() && ((dir > 0 && f >= hi.max(1)) || (dir < 0 && f < lo)));
            let (full, flying) = (self.queue.lock().len() >= AHEAD, self.in_flight.load(Acquire));
            if past || full || flying >= 3 {
                let mut head = None;
                if lap.is_some() {
                    head = self.head.lock().take_if(|h| full && flying < 3 || h.0 != jump).filter(|h| h.0 == jump)
                }
                match head.filter(|_| self.cache.load().is_some()) {
                    // (it goes into memory and nowhere else)
                    Some((_, f)) => drop(self.render(&p, &seq, f, &view, true, rev, &|| self.jump.load(Acquire) != jump)),
                    None => self.wait(dirty, 2),
                }
                return true;
            }
            self.wanted(&seq, &view, f, false);
            if let Some(c) = self.cache.load_full() {
                c.read_ahead(&p, &seq, &view, |i| frame(next + dir * mult * i))
            }
            let near = self.plan(&p, &seq, seq.rate.from_frame(f), &view, Quality::Draft).0;
            self.reader.leave(Some(&near));
            // what is kept is not decoded: the window is announced when a frame of it has to be drawn, and never past the end of a lap
            let shows = |u: i64| {
                let f = frame(u);
                let over = f < 0 || lap.is_none() && (f >= hi || f < lo);
                let plan = || self.plan(&p, &seq, seq.rate.from_frame(f), &view, Quality::Draft).0;
                over || self.cache.load().as_ref().is_some_and(|c| c.will_show(&plan(), &view))
            };
            let of = (jump, Arc::as_ptr(&p) as usize, seq.id, (view.w, view.h), dir * mult);
            let all_kept = self.kept_ahead.lock().whole(of, next, dir * mult, &shows);
            let left = lap.map_or(WINDOW, |l| if dir > 0 { l.hi - 1 - f } else { f - l.lo }).min(WINDOW);
            if !all_kept && left > 0 {
                self.kept_ahead.lock().announce();
                self.reader.hint(&near, dir as i32, left as u32, seq.rate);
            } else if all_kept && self.kept_ahead.lock().over() {
                self.reader.quiet()
            }
            // prepare sources that start within the next second, also behind the loop's end
            if next % 8 == 0 {
                let at = |k: i64| {
                    let t = seq.rate.from_frame(frame(next + dir * k));
                    (t.0 >= 0).then(|| self.plan(&p, &seq, t, &view, Quality::Draft).0)
                };
                let span = seq.rate.nominal() / 2;
                if let Some(plan) = at(span) {
                    titles::prewarm(&plan);
                    let c = self.cache.load_full();
                    let drawn = |first: &Plan| !c.as_ref().is_some_and(|c| c.will_show(first, &view));
                    self.reader.hint_next_if(&near, &plan, span, &at, dir as i32, 4, seq.rate, &drawn)
                }
            }
            if let Some(l) = lap {
                // the start of the loop has to be decoded by the time its end is reached
                let left = if dir > 0 { l.hi - f } else { f - l.lo + 1 };
                let k = (seq.rate.nominal() / 2).min(l.len());
                if left <= k && left > k - mult {
                    let first = seq.rate.from_frame(if dir > 0 { l.lo } else { l.hi - 1 });
                    let plan = self.plan(&p, &seq, first, &view, Quality::Draft).0;
                    titles::prewarm(&plan);
                    let begins = next + if dir > 0 { left } else { -left };
                    if !(0..AHEAD as i64 + 3).all(|i| shows(begins + dir * i)) {
                        self.reader.hint_again(&near, &plan, dir as i32, AHEAD as u32 + 2, seq.rate)
                    }
                }
            }
            // a jump ends the wait for a frame of the old place; one that is only late is still had
            let made = self.render(&p, &seq, f, &view, true, rev, &|| self.jump.load(Acquire) != jump);
            if all_kept && made.as_ref().is_none_or(|m| m.frame().kept.is_none()) {
                self.kept_ahead.lock().missed()
            }
            let ok = made.is_some();
            // what is being drawn tells of itself
            let there = made.as_ref().is_none_or(|m| !m.frame().is(DRAWING));
            if let Some(m) = made {
                let f = m.frame().clone();
                // a jump while it was made: it belongs to the old place
                let _g = self.m.lock();
                let mut q = self.queue.lock();
                // nor does it follow when the queue was cut meanwhile (an edit): the frames between are made again, and then this one
                if self.jump.load(Acquire) == jump && q.back().is_none_or(|b| Some(b.0) == last) {
                    q.push_back((next, f))
                }
            }
            if there {
                self.woke();
            }
            if !ok {
                self.idle(dirty, RETRY);
            }
            true
        } else {
            self.reader.leave(None);
            self.hurt.store(false, Release);
            let wait = self.trouble.lock().wait(Instant::now());
            if wait > 0 {
                // after an error of the GPU; what is wanted meanwhile is read again
                self.idle(dirty, wait);
                return true;
            }
            if self.in_flight.load(Acquire) >= 3 {
                // the GPU is behind: the newest state is drawn when it has room, not all of them one after another
                self.wait(dirty, 2);
                return true;
            }
            let f = seq.rate.to_frame(peek.unwrap_or(st.t)).max(0);
            self.wanted(&seq, &view, f, true);
            let mut pause = 60_000;
            let (began, shown) = (Instant::now(), *self.still.lock());
            let stale = || self.over.load(Acquire) || superseded(self.dirty.load(Acquire) != dirty, shown.map(|t| t.elapsed()), began.elapsed());
            let stood = if seq.album { self.stand_in(&p, &seq, f, &view, rev, &stale) } else { None };
            if stood.is_some_and(|ms| ms > 0 && !self.still_after(dirty, ms)) {
                return true;
            }
            let stood = stood.is_some();
            if stood {
                self.stand_in_large(&p, &seq, f, &view, rev, &stale)
            }
            // (what a photo shows is seen already: nobody who goes on waits until it is sharp)
            let stale = || stale() || stood && self.dirty.load(Acquire) != dirty;
            if seq.album && self.seen_first(&p, &seq, f, &view, rev, &stale).is_some() && !self.still_after(dirty, seen::WHOLE) {
                return true;
            }
            let made = self.render(&p, &seq, f, &view, false, rev, &stale);
            if seq.album && made.is_some() && peek.is_none() {
                self.read_beside(&p, &seq, f, &view)
            }
            if let Some(v) = made.as_ref().map(Made::frame) {
                self.rested.store(dirty, Release);
                if v.faults.iter().any(|f| f.passing()) {
                    // the disk may come back
                    pause = 2_000;
                }
                if self.trouble.lock().small > 0 {
                    // the whole size is tried again
                    pause = pause.min(WELL.as_millis() as u64 + 100)
                }
                self.queue.lock().clear();
            }
            // what is being drawn is shown, and told of, when it is there (`drawn`)
            match &made {
                Some(Made::Drawing(_)) => {}
                Some(Made::Held(v)) => {
                    self.show_still(v);
                    self.woke()
                }
                None => self.woke(),
            }
            // not `wait`: the GPU finishing this picture is no reason to draw it again
            if pause > 10_000 && peek.is_none() && self.still_after(dirty, REST) {
                self.put_down(&p, &seq, f, &view, st.speed, dirty)
            }
            self.idle(dirty, pause);
            true
        }
    }
    /// A photo that has to be developed first is seen at once, as it is there. Some: something of it is drawn, and for so many milliseconds nothing else happens before it is
    /// developed: somebody may only go past it, or drag its light.
    fn stand_in(self: &Arc<Self>, p: &ProjectRef, seq: &SequenceRef, f: i64, view: &ViewSettings, rev: u64, stale: &dyn Fn() -> bool) -> Option<u64> {
        let t = seq.rate.from_frame(f);
        let plan = self.plan(p, seq, t, view, view.quality).0;
        let missing = photos::missing(&self.beside.fs, &plan);
        if missing.is_empty() || self.cache.load().as_ref().is_some_and(|c| c.will_show(&plan, view)) {
            return None;
        }
        let wait = if self.beside.past(t) { photos::STAYS } else if photos::relit(p, &missing) { photos::DRAGS } else { 0 };
        // (it is developed when it is seen: both at once take as long as one after the other, and what is seen comes later)
        self.beside.leave();
        // what its camera stored as large as the window is read meanwhile: that takes one core
        if wait == 0 && view.w.max(view.h) >= LARGE && view.quality > Quality::Draft {
            if let Some((q, s)) = photos::stand_in(p, seq, &missing, true) {
                self.beside.want(vec![self.plan(&q, &s, t, view, view.quality).0])
            }
        }
        let (p, seq) = photos::stand_in(p, seq, &missing, false)?;
        self.render_as(&p, &seq, f, view, false, rev, stale, false)?;
        Some(wait)
    }
    /// What a photo shows as large as the window, as long as it is being developed. What its camera stored in that size takes longer to read than the small one that is seen
    /// first, and half as long as it takes to develop it, which goes on meanwhile.
    fn stand_in_large(self: &Arc<Self>, p: &ProjectRef, seq: &SequenceRef, f: i64, view: &ViewSettings, rev: u64, stale: &dyn Fn() -> bool) {
        if view.w.max(view.h) < LARGE || view.quality == Quality::Draft || stale() {
            return;
        }
        let plan = self.plan(p, seq, seq.rate.from_frame(f), view, view.quality).0;
        let missing = photos::missing(&self.beside.fs, &plan);
        let Some((q, s)) = photos::stand_in(p, seq, &missing, true) else { return };
        self.beside.want(vec![plan]);
        self.render_as(&q, &s, f, view, false, rev, stale, false);
    }
    /// The photos beside this one are developed, at the size that it is seen at.
    fn read_beside(&self, p: &ProjectRef, seq: &SequenceRef, f: i64, view: &ViewSettings) {
        let t = seq.rate.from_frame(f);
        let Some(forward) = self.beside.went(seq.id, t, (view.w, view.h)) else { return };
        // (photos of other sizes are drawn in other textures: those of the last ones would lie idle for seconds)
        gpu().main.shrink_pool(IDLE);
        let on = self.reader.resting().is_some();
        // (whole photos, to see whether they are sharp, take long and much memory: only the next one)
        let n = if view.w.max(view.h) > 4096 { 1 } else { usize::MAX };
        let plans = photos::beside(seq, t, forward).into_iter().take(n).filter(|_| on).map(|t| self.plan(p, seq, t, view, view.quality).0);
        self.beside.want(plans.collect())
    }
    /// The playhead rests at frame `f`: what the first pictures and the first sound of playing need is made, so that the second picture is on
    /// time. Not while it is dragged, and dropped when it moves.
    fn put_down(&self, p: &ProjectRef, seq: &SequenceRef, f: i64, view: &ViewSettings, speed: f64, dirty: u64) {
        let dir: i64 = if speed < 0.0 { -1 } else { 1 };
        let last = seq.frame_count();
        let at = |k: i64| {
            let f = f + dir * k;
            (0..last).contains(&f).then(|| self.plan(p, seq, seq.rate.from_frame(f), view, Quality::Draft).0)
        };
        let (Some(next), Some((hold, rev))) = (at(1), self.reader.resting()) else { return };
        titles::prewarm(&next);
        // what is kept of them is read as well
        if let Some(k) = self.cache.load_full() {
            k.read_ahead(p, seq, view, |i| f + dir * i)
        }
        let c = self.master_clock();
        // again and again: a window that is not renewed is forgotten, and the decoder would have to come from the key frame
        let (began, mut wait) = (Instant::now(), 250);
        while began.elapsed() < hold.kept && !(hold.strained)() {
            let Some(held) = self.reader.rest(rev, &hold, &at, dir as i32, READY as u32, seq.rate) else { break };
            if let Some(c) = &c {
                c.rested(p, seq, seq.rate.from_frame(f), speed, &|f| hold.may(f))
            }
            // the sound twice: once to open its files, once to say from where
            if held == 0 && wait > 250 {
                break;
            }
            if !self.still_after(dirty, wait.min(hold.kept.saturating_sub(began.elapsed()).as_millis() as u64)) {
                return;
            }
            wait = 2_000
        }
        self.reader.let_go()
    }
    /// Nothing has changed, also not after `ms`.
    fn still_after(&self, seen: u64, ms: u64) -> bool {
        self.idle(seen, ms);
        let g = self.m.lock();
        self.dirty.load(Acquire) == seen && !g.quit
    }
    fn woke(&self) {
        let w = self.wake.lock().clone();
        if let Some(w) = w {
            w()
        }
    }
    /// Until something changed.
    fn idle(&self, seen: u64, ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        let mut g = self.m.lock();
        while self.dirty.load(Acquire) == seen && !g.quit {
            if self.cv.wait_until(g.guard(), end).timed_out() {
                break;
            }
        }
    }
    fn wait(&self, seen: u64, ms: u64) {
        let mut g = self.m.lock();
        if self.dirty.load(Acquire) == seen && !g.quit {
            self.cv.wait_for(g.guard(), Duration::from_millis(ms));
        }
    }
    pub fn shutdown(&self) {
        self.over.store(true, Release);
        self.beside.end();
        self.m.lock().quit = true;
        self.cv.notify_all();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Tried again in its size, then smaller, less and less often; the whole size again when all was well for a while; said once in a while.
    /// The running number of a frame in a loop, whoever asks for it and however the clock answers: it goes on past the end, it comes back, it is read a moment
    /// past the end of every other pass, and a thread that asked before the end of a pass comes second to one that asked behind it.
    #[test]
    fn the_passes_of_a_loop_are_counted() {
        let r = FrameRate::new(60, 1);
        const LEN: i64 = 320;
        for dir in [1i64, -1] {
            for comes_back in [false, true] {
                let pb = Playback::new(Arc::new(Document::default()), Arc::new(FrameServer::default()));
                let mut g = pb.m.lock();
                let lap = Lap { lo: 0, hi: LEN };
                (g.lap, g.rate, g.st.playing, g.st.speed) = (Some(lap), r, true, dir as f64);
                let mut at = Instant::now();
                let first = if dir > 0 { 0 } else { LEN - 1 };
                (g.seen, g.seen_at, g.laps) = (first, at, 0);
                for n in 0..LEN * 70 {
                    at += Duration::from_millis(16);
                    let u = first + dir * n;
                    let f = lap.frame(u, dir);
                    // the middle of a frame that is counted from the beginning, or of the pass
                    let time = |x: i64| Some(r.from_frame(x) + r.frame_dur() / 2);
                    let pass = n / LEN;
                    let edge = n % LEN == 0 && pass > 0;
                    // (a clock that is read past the end knows of that one pass)
                    let read = if !comes_back { time(u) } else if edge && pass % 2 == 1 { time(f + dir * LEN) } else { time(f) };
                    let h = Playback::here(&mut g, (read, at));
                    assert_eq!((h.f, h.u), (f, u), "{dir} {comes_back}: frame {n}");
                    if comes_back && edge {
                        let held_up = Playback::here(&mut g, (time(lap.frame(u - dir, dir)), at - Duration::from_millis(5)));
                        assert_eq!(held_up.u, u - dir, "{dir}: what a thread that was held up says of pass {pass}");
                    }
                }
            }
        }
    }
    #[test]
    fn errors_of_the_gpu_are_tried_again_less_often_and_smaller() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut t = Trouble::default();
        assert_eq!((t.wait(at(0)), t.smaller(at(0))), (0, 0));
        assert!(t.failed(at(0)));
        assert_eq!((t.wait(at(0)), t.wait(at(150)), t.wait(at(200)), t.smaller(at(200))), (200, 50, 0, 0));
        let mut now = 200;
        for (wait, small) in [(400, 1), (800, 2), (1600, 2), (3200, 2), (5000, 2), (5000, 2)] {
            assert_eq!(t.failed(at(now)), now >= 10_000, "at {now}");
            assert_eq!((t.wait(at(now)), t.smaller(at(now))), (wait, small));
            now += wait;
        }
        t.worked();
        assert_eq!((t.wait(at(now)), t.smaller(at(now))), (0, 2), "still small");
        assert_eq!((t.smaller(at(now - 5000 + 9_999)), t.smaller(at(now - 5000 + 10_000))), (2, 0));
        // one error now and again never makes it small
        for k in 0..5 {
            t.failed(at(60_000 + k * 100));
            assert_eq!(t.smaller(at(60_000 + k * 100)), 0);
            t.worked();
        }
    }
    /// The sum of the red of the picture that is shown.
    fn red_if(p: &Playback) -> Option<f32> {
        let t = p.current().filter(|c| c.complete)?.tex.clone();
        let (q, n) = (&gpu().background, t.width() as usize * t.height() as usize * bytes_per_pixel(t.format()));
        let b = q.buffer(n);
        let mut cmd = q.cmd("test");
        cmd.copy_to_buffer(&t, &b);
        cmd.commit().wait().unwrap();
        // (half floats; the sum says enough)
        Some(b.read::<u16>(0, n / 2).chunks(4).map(|x| x[0] as f32).sum())
    }
    /// What is shown in the place of the project changes while the render thread is about to look at it, and as it lies there the picture is not
    /// asked for again: it is the new one that is shown. (It was looked at first and counted then: the preview that was over, or the state before
    /// the edit, stood there until the next change.)
    #[test]
    fn a_change_just_before_a_picture_is_in_it_also_unsettled() {
        let project = |color: [f32; 3]| {
            let (mut p, rate, s) = (Project::default(), FrameRate::new(24, 1), schemas::generator("gradient").unwrap());
            let mut c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "gradient".into(), dur: rate.from_frame(100), ..Default::default() };
            for k in ["color_a", "color_b"] {
                c.gen_params.set(s, k, [color[0], color[1], color[2], 1.0], None).unwrap();
            }
            let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
            let seq = p.add_sequence(Sequence { rate, width: 64, height: 36, video: vec![Arc::new(t)], ..Default::default() });
            p.active_sequence = seq;
            (p, seq)
        };
        let pb = Playback::new(Arc::new(Document::new(project([0.0; 3]).0)), Arc::new(FrameServer::default()));
        pb.set_view(ViewSettings { w: 64, h: 36, ..ViewSettings::default() });
        pb.seek(Time::ZERO, false);
        let becomes = |what: &str, want: &dyn Fn(f32) -> bool| {
            let began = Instant::now();
            loop {
                let x = red_if(&pb);
                match x.filter(|x| want(*x)) {
                    Some(x) => return x,
                    None => assert!(began.elapsed() < Duration::from_secs(30), "{what}: {x:?} stands"),
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        // at rest: the same picture for a while
        let rests = || {
            let (mut last, mut since) = (becomes("a picture", &|_| true), Instant::now());
            while since.elapsed() < Duration::from_millis(400) {
                std::thread::sleep(Duration::from_millis(10));
                let x = becomes("a picture", &|_| true);
                if x != last {
                    (last, since) = (x, Instant::now());
                }
            }
            last
        };
        let black = rests();
        let (p, seq) = project([0.8, 0.2, 0.1]);
        // a preview comes, and ends while the render thread looks
        pb.set_program(Some(Program { project: Arc::new(p), seq }));
        let lit = becomes("the preview", &|x| x > black + 1000.0);
        assert!(rests() == lit);
        let during = |f: Box<dyn FnOnce(&Arc<Playback>) + Send>| {
            let (other, (tx, rx)) = (pb.clone(), std::sync::mpsc::channel());
            BETWEEN.lock().push((
                Arc::as_ptr(&pb) as usize,
                Box::new(move || {
                    f(&other);
                    let _ = tx.send(());
                }),
            ));
            pb.invalidate();
            rx.recv_timeout(Duration::from_secs(60)).expect("the render thread looks");
        };
        during(Box::new(|pb| pb.set_program(None)));
        becomes("the preview is over", &|x| (x - black).abs() < 1.0);
        rests();
        // an edit
        during(Box::new(move |pb| {
            let to = project([0.8, 0.2, 0.1]).0;
            pb.doc
                .edit("color", "", |p| {
                    p.sequences = to.sequences.clone();
                    Ok(())
                })
                .unwrap();
            pb.invalidate()
        }));
        becomes("the edit", &|x| (x - lit).abs() < 1.0);
        pb.shutdown();
    }
    /// Pictures shown while the playhead is dragged for `ms`, a new position every 8 ms, each picture taking `takes`; the longest gap.
    fn dragged(ms: u64, takes: u64) -> (u32, u64) {
        let d = Duration::from_millis;
        let (mut n, mut now, mut last, mut gap) = (0, 0, None::<u64>, 0);
        while now < ms {
            let began = now;
            loop {
                now += 1;
                if now - began >= takes {
                    gap = gap.max(now - last.unwrap_or(0));
                    (n, last) = (n + 1, Some(now));
                    break;
                }
                if superseded(now - began >= 8 && now < ms, last.map(|t| d(now - t)), d(now - began)) {
                    break;
                }
            }
        }
        (n, gap)
    }
    /// What a test does between two reads of the render thread of one player.
    static BETWEEN: Mutex<Vec<(usize, Box<dyn FnOnce() + Send>)>> = Mutex::new(Vec::new());
    pub(super) fn between(p: &Arc<Playback>) {
        let f = {
            let mut g = BETWEEN.lock();
            g.iter().position(|x| x.0 == Arc::as_ptr(p) as usize).map(|i| g.remove(i).1)
        };
        if let Some(f) = f {
            f()
        }
    }
    fn red(p: &Playback) -> f32 {
        let hang = Instant::now();
        while !p.settled() {
            assert!(hang.elapsed() < Duration::from_secs(120), "it never rests");
            std::thread::sleep(Duration::from_millis(2));
        }
        let t = p.current().unwrap().tex.clone();
        let (q, n) = (&gpu().background, t.width() as usize * t.height() as usize * bytes_per_pixel(t.format()));
        let b = q.buffer(n);
        let mut cmd = q.cmd("test");
        cmd.copy_to_buffer(&t, &b);
        cmd.commit().wait().unwrap();
        // (half floats; the sum says enough)
        b.read::<u16>(0, n / 2).chunks(4).map(|x| x[0] as f32).sum()
    }
    /// What is shown in the place of the project changes while the render thread is about to look at it, and as it lies there the picture is not
    /// asked for again: it is the new one that is shown. (It was looked at first and counted then: the
    /// preview that was over, or the state before the edit, stood there until the next change.)
    #[test]
    fn a_change_just_before_a_picture_is_in_it() {
        let project = |color: [f32; 3]| {
            let (mut p, rate, s) = (Project::default(), FrameRate::new(24, 1), schemas::generator("gradient").unwrap());
            let mut c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "gradient".into(), dur: rate.from_frame(100), ..Default::default() };
            for k in ["color_a", "color_b"] {
                c.gen_params.set(s, k, [color[0], color[1], color[2], 1.0], None).unwrap();
            }
            let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
            let seq = p.add_sequence(Sequence { rate, width: 64, height: 36, video: vec![Arc::new(t)], ..Default::default() });
            p.active_sequence = seq;
            (p, seq)
        };
        let pb = Playback::new(Arc::new(Document::new(project([0.0; 3]).0)), Arc::new(FrameServer::default()));
        pb.set_view(ViewSettings { w: 64, h: 36, ..ViewSettings::default() });
        pb.seek(Time::ZERO, false);
        let black = red(&pb);
        let (p, seq) = project([0.8, 0.2, 0.1]);
        // a preview comes, and ends while the render thread looks
        pb.set_program(Some(Program { project: Arc::new(p), seq }));
        let lit = red(&pb);
        assert!(lit > black + 1000.0, "{black} {lit}");
        let during = |f: Box<dyn FnOnce(&Arc<Playback>) + Send>| {
            let (other, (tx, rx)) = (pb.clone(), std::sync::mpsc::channel());
            BETWEEN.lock().push((
                Arc::as_ptr(&pb) as usize,
                Box::new(move || {
                    f(&other);
                    let _ = tx.send(());
                }),
            ));
            pb.invalidate();
            rx.recv_timeout(Duration::from_secs(60)).expect("the render thread looks");
            red(&pb)
        };
        let x = during(Box::new(|pb| pb.set_program(None)));
        assert!((x - black).abs() < 1.0, "the preview is over: {x} for {black}");
        // an edit
        let x = during(Box::new(move |pb| {
            let to = project([0.8, 0.2, 0.1]).0;
            pb.doc
                .edit("color", "", |p| {
                    p.sequences = to.sequences.clone();
                    Ok(())
                })
                .unwrap();
            pb.invalidate()
        }));
        assert!((x - lit).abs() < 1.0, "the edit: {x} for {lit}");
        pb.shutdown();
    }
    /// The display asks in every refresh. A thread that holds the transport may have lost the processor: it is not waited for (`m` is held by
    /// this test all the time).
    #[test]
    fn the_display_does_not_wait_for_who_holds_the_transport() {
        let mut p = Project::default();
        let rate = FrameRate::new(24, 1);
        let c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), dur: rate.from_frame(100), ..Default::default() };
        let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
        p.add_sequence(Sequence { rate, width: 64, height: 36, video: vec![Arc::new(t)], ..Default::default() });
        let pb = Playback::new(Arc::new(Document::new(p)), Arc::new(FrameServer::default()));
        pb.set_view(ViewSettings { w: 64, h: 36, ..ViewSettings::default() });
        pb.play(1.0);
        assert!(pb.is_playing());
        let held = pb.m.lock();
        let (tx, rx) = std::sync::mpsc::channel();
        let asks = pb.clone();
        std::thread::spawn(move || {
            let a = asks.position();
            let b = asks.position();
            asks.current();
            let _ = tx.send((asks.is_playing(), b >= a && b.0 >= 0));
        });
        assert_eq!(rx.recv_timeout(Duration::from_secs(20)), Ok((true, true)), "it waited for the transport");
        drop(held);
        pb.pause();
        pb.shutdown();
    }
    #[test]
    fn a_dragged_playhead_shows_pictures_however_slow_they_are() {
        // fast ones are all shown
        assert!(dragged(1000, 5).0 >= 190);
        let (n, gap) = dragged(4000, 60);
        assert!(n >= 15 && gap <= 220, "{n} {gap}");
        let (n, gap) = dragged(4000, 500);
        assert!(n >= 5 && gap <= 700, "{n} {gap}");
        // one that never comes ends when there is something newer
        let d = Duration::from_millis;
        assert!(!superseded(false, Some(d(1)), d(60_000)), "nothing newer: it is waited for");
        assert!(superseded(true, None, d(1501)) && !superseded(true, None, d(1000)));
        assert!(superseded(true, Some(d(100)), d(1)));
    }
}
