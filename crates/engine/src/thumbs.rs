//! Pictures for the interface: posters, filmstrips, shots, previews of looks and effects. They are made on background threads, go through the
//! same pipeline as the viewer, live in a bounded cache, and are dropped unmade when nobody asks for them any more (E-6).
//!
//! The interface never waits for a thread that makes pictures: those run in a low class, and when the processor is full (an export) one that holds
//! a lock, or was just handed it, may not run for many seconds. What is finished is published as a whole and read without a lock; what is asked for
//! goes into a queue. Only the threads that make pictures share a lock, and it is one that lends the class of who waits to who holds it.
use crate::analysis::media_timeline;
use arc_swap::{ArcSwap, ArcSwapOption};
use crossbeam_channel::{Receiver, Sender};
use parking_lot::Mutex;
use pn_base::*;
use pn_gpu::*;
use pn_media::{FrameColor, FrameRef, Layout, VideoFrame};
use pn_model::*;
use pn_render::*;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::*};
use std::sync::{Arc, Mutex as Lent, MutexGuard as LentGuard, OnceLock, Weak};
use std::time::{Duration, Instant};

/// Order of work; later ones come first.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Prio {
    /// Likely to be seen soon.
    Ahead,
    Visible,
    /// The pointer is on it.
    Pointer,
}
/// Min/max envelope of a sound, `bins` pairs over its whole length.
/// Lowest, highest and mean level of the sound, per column.
pub type Wave = Arc<Vec<[f32; 3]>>;
enum Made {
    Picture(Tex),
    Wave(Wave),
}
type Make = Box<dyn FnOnce(&Small) -> Result<Made> + Send>;
struct Job {
    prio: Prio,
    asked: Instant,
    /// Sound is decoded on its own thread: it may take long.
    sound: bool,
    ident: u64,
    at: i64,
    make: Make,
    live: Live,
}
/// What became of a job, for whoever asked: readable without a lock. And how many there are.
struct Live(Arc<AtomicU8>, Arc<AtomicU64>);
const GONE: u8 = 0;
const LIVE: u8 = 1;
const FAILED: u8 = 2;
impl Live {
    fn failed(&self) {
        self.0.store(FAILED, Release)
    }
}
impl Drop for Live {
    fn drop(&mut self) {
        let _ = self.0.compare_exchange(LIVE, GONE, AcqRel, Acquire);
        self.1.fetch_sub(1, AcqRel);
    }
}
/// What the interface tells the threads that make pictures.
enum Ask {
    Job(u64, Job),
    /// It is still wanted.
    Again(u64, Prio, Instant),
    Forget(u64),
    Clear(Arc<Ready>),
}
/// What the interface remembers of what it asked for.
struct Asked {
    prio: Prio,
    at: Instant,
    live: Arc<AtomicU8>,
    /// How often in a row it could not be made.
    failed: u32,
}
impl Asked {
    fn rests(&self) -> Duration {
        (RETRY * (1 << self.failed.min(8))).min(RARELY)
    }
}
/// Freed when nothing is locked: projects, pictures.
#[derive(Default)]
struct Gone {
    _jobs: Vec<Job>,
    _ready: Vec<Arc<Ready>>,
    _entries: Vec<Arc<Entry>>,
}
struct Entry {
    made: Made,
    used: AtomicU64,
    bytes: u64,
    ident: u64,
    at: i64,
}
/// Finished pictures. A new one is published whenever there is another picture.
#[derive(Clone, Default)]
struct Ready {
    by: HashMap<u64, Arc<Entry>>,
    /// Those of one thing by time: something to show while the exact one is made.
    near: HashMap<u64, Arc<BTreeMap<i64, u64>>>,
    bytes: u64,
}
/// Of the threads that make pictures.
#[derive(Default)]
struct State {
    jobs: HashMap<u64, Job>,
    running: HashSet<u64>,
    ready: Ready,
    /// Published before, perhaps still being read: what goes with them is freed here, not by the interface.
    old: VecDeque<Arc<Ready>>,
}
/// Nobody asked for this long: the work is stale.
const STALE: Duration = Duration::from_millis(600);
/// The same picture is asked for again so often, however often the interface looks for it.
const AGAIN: Duration = Duration::from_millis(150);
/// What could not be made is tried again after this long, then after twice as long each time.
const RETRY: Duration = Duration::from_millis(500);
const RARELY: Duration = Duration::from_secs(10);
/// One of them is for sound; photos are developed four at a time.
const WORKERS: usize = 5;
/// Of photos as they are there before they are developed.
const SOON: u64 = 0x736f_6f6e;
/// Of the places that move.
const MOVING: u64 = 0x6d6f_7669_6e67;
/// Pictures of photos are made in the class of who waits for them: nothing plays meanwhile. In a low class one that was begun stands still beside an export, and nobody else
/// may make it; and the engine that develops has locks of its own, which the viewer would wait for.
struct Up(sys::Qos);
impl Up {
    fn new() -> Up {
        let was = sys::thread_qos();
        sys::set_thread_qos(sys::Qos::UserInitiated);
        Up(was)
    }
}
impl Drop for Up {
    fn drop(&mut self) {
        sys::set_thread_qos(self.0)
    }
}
type Wake = Box<dyn Fn() + Send + Sync>;
pub struct Thumbs {
    ready: ArcSwap<Ready>,
    asks: (Sender<Ask>, Receiver<Ask>),
    /// What was asked for lately. Of the interface: no thread that makes pictures touches it.
    lately: Mutex<HashMap<u64, Asked>>,
    workers: OnceLock<Vec<std::thread::Thread>>,
    /// Of the threads that make pictures alone. Not a lock of parking_lot: that one may be handed to a thread that does not run.
    state: Lent<State>,
    /// Asked for, and neither made nor given up.
    open: Arc<AtomicU64>,
    running: AtomicU64,
    tick: AtomicU64,
    quiet: AtomicBool,
    small: Small,
    budget: AtomicU64,
    wake: ArcSwapOption<Wake>,
    /// Pictures on disk: what the folder says of them, asked again every two seconds while they are shown, and what it said first.
    marks: crate::lazy::Lazy<String, u64>,
    first: Mutex<HashMap<String, u64>>,
    marked: crate::lazy::Wake,
}
impl Default for Thumbs {
    fn default() -> Self {
        let marked = crate::lazy::Wake::default();
        Thumbs {
            marks: crate::lazy::Lazy::new("marks", 1, Some(Duration::from_secs(2)), marked.clone(), |p: &String| pn_media::mark(Path::new(p)).unwrap_or(0)),
            first: Mutex::default(),
            marked,
            ready: Default::default(),
            asks: crossbeam_channel::unbounded(),
            lately: Mutex::default(),
            workers: OnceLock::new(),
            state: Lent::default(),
            open: Arc::default(),
            running: 0.into(),
            tick: 0.into(),
            quiet: false.into(),
            small: Small::default(),
            budget: 0.into(),
            wake: ArcSwapOption::empty(),
        }
    }
}
#[derive(Copy, Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct ThumbStats {
    pub ready: usize,
    pub waiting: usize,
    pub running: usize,
    pub bytes: u64,
}
impl Thumbs {
    /// Called from a worker when a picture is finished.
    pub fn on_ready(&self, f: impl Fn() + Send + Sync + 'static) {
        let f = Arc::new(f);
        let g = f.clone();
        self.marked.set(move || g());
        self.wake.store(Some(Arc::new(Box::new(move || f()))))
    }
    /// During playback only what the pointer is on is made.
    pub fn set_quiet(&self, on: bool) {
        if self.quiet.swap(on, Relaxed) && !on {
            self.call();
        }
    }
    /// Bytes of finished pictures to keep (default 256 MB).
    pub fn set_budget(&self, bytes: u64) {
        self.budget.store(bytes, Relaxed)
    }
    pub fn stats(&self) -> ThumbStats {
        let r = self.ready.load();
        let (open, running) = (self.open.load(Acquire) as usize, self.running.load(Acquire) as usize);
        ThumbStats { ready: r.by.len(), waiting: open.saturating_sub(running), running: running.min(open), bytes: r.bytes }
    }
    pub fn clear(&self) {
        self.lately.lock().clear();
        let old = self.ready.swap(Arc::default());
        let _ = self.asks.0.send(Ask::Clear(old));
        self.call()
    }
    /// A media item at media time `t` as the viewer shows it (camera rule, LUT, look, and `grade` if given), `h` pixels high inside 16:9: the key frame next to
    /// it. While it is made, the nearest finished picture of the same item is returned if there is one.
    pub fn media(self: &Arc<Self>, p: &ProjectRef, m: &Arc<MediaItem>, grade: Option<&Arc<Grade>>, t: Time, h: u32, prio: Prio) -> Option<Tex> {
        self.picture_of(p, m, grade, t, false, h, prio)
    }
    /// The same of the frame that is at `t`, not of the key frame next to it: as long as a group of pictures takes to decode.
    pub fn media_exactly(self: &Arc<Self>, p: &ProjectRef, m: &Arc<MediaItem>, grade: Option<&Arc<Grade>>, t: Time, h: u32, prio: Prio) -> Option<Tex> {
        self.picture_of(p, m, grade, t, true, h, prio)
    }
    fn picture_of(self: &Arc<Self>, p: &ProjectRef, m: &Arc<MediaItem>, grade: Option<&Arc<Grade>>, t: Time, exact: bool, h: u32, prio: Prio) -> Option<Tex> {
        let v = m.info.video.first()?;
        let t = t.clamp(Time::ZERO, (m.info.duration - Time(1)).max(Time::ZERO));
        // key frames are found by time; a sixteenth of a second is below any GOP
        let at = t.0 / (FLICKS / 16);
        let mut k = StableHasher::default();
        (m.path.as_str(), m.info.stamp(), h, look_hash(p, m, grade)).hash(&mut k);
        let ident = k.finish();
        let key = if exact { mix(mix(ident, 0x6578_6163_7400), v.rate.to_frame(t) as u64) } else { mix(ident, at as u64) };
        if let Some(x) = self.have(key) {
            return Some(x);
        }
        let (w, h) = fit16(v.width, v.height, h);
        let (p, m, grade) = (p.clone(), m.clone(), grade.cloned());
        self.ask(key, prio, false, ident, at, move |small| {
            let f = small.get(&m, 0, t, exact, small_height(h))?;
            let (proj, seq) = upright(&p, &m, grade);
            render(&proj, &seq, Time::ZERO, w, h, |_| Some(f.clone())).map(Made::Picture)
        });
        self.near(ident, at)
    }
    /// A frame of a timeline, or one clip of it alone (`only`), `h` pixels high inside 16:9. `key` names the content: the same key is never made twice.
    pub fn timeline(self: &Arc<Self>, key: u64, p: &ProjectRef, seq: &SequenceRef, t: Time, only: Option<Id>, h: u32, prio: Prio) -> Option<Tex> {
        let key = mix(key, mix(t.0 as u64, h as u64 ^ only.unwrap_or(0) << 16));
        if let Some(x) = self.have(key) {
            return Some(x);
        }
        let (w, h) = fit16(seq.width, seq.height, h);
        let (p, seq) = (p.clone(), seq.clone());
        self.ask(key, prio, false, key, 0, move |small| {
            let _up = seq.album.then(Up::new);
            let q = turned(&p);
            let seq = q.seq(seq.id).cloned().unwrap_or(seq);
            frames_of(small, &p, &q, &seq, t, only, w, h).map(Made::Picture)
        });
        None
    }
    /// A photo of an album as `timeline` makes it, but for its light: what its camera stored of it, with everything that was done to it since. There in no time, as long as it is
    /// not developed. `key` as there.
    #[allow(clippy::too_many_arguments)]
    pub fn photo_soon(self: &Arc<Self>, key: u64, p: &ProjectRef, seq: &SequenceRef, t: Time, (clip, media): (Id, Id), h: u32, prio: Prio) -> Option<Tex> {
        let key = mix(mix(key, SOON), mix(t.0 as u64, h as u64 ^ clip << 16));
        if let Some(x) = self.have(key) {
            return Some(x);
        }
        let (w, h) = fit16(seq.width, seq.height, h);
        let (p, seq) = (p.clone(), seq.clone());
        self.ask(key, prio, false, key, 0, move |small| {
            let _up = Up::new();
            let (p, seq) = crate::photos::stand_in(&p, &seq, &[(clip, media, None)], false).context("the photo is gone")?;
            let q = turned(&p);
            let seq = q.seq(seq.id).cloned().unwrap_or(seq);
            frames_of(small, &p, &q, &seq, t, Some(clip), w, h).map(Made::Picture)
        });
        None
    }
    /// A picture of a changed project (a look, an effect, a transition before it is applied). `make` runs on a worker and returns the changed
    /// project, the timeline, the time and the clip to show alone. `key` names the result.
    pub fn draft(
        self: &Arc<Self>,
        key: u64,
        h: u32,
        prio: Prio,
        make: impl FnOnce() -> Result<(ProjectRef, SequenceRef, Time, Option<Id>)> + Send + 'static,
    ) -> Option<Tex> {
        let key = mix(key, h as u64);
        if let Some(x) = self.have(key) {
            return Some(x);
        }
        self.ask(key, prio, false, key, 0, move |small| {
            let (p, seq, t, only) = make()?;
            let q = turned(&p);
            let seq = q.seq(seq.id).cloned().unwrap_or(seq);
            let (w, h) = fit16(seq.width, seq.height, h);
            frames_of(small, &p, &q, &seq, t, only, w, h).map(Made::Picture)
        });
        None
    }
    /// The one picture of a place that moves, like `draft`: whenever it is asked for and none is being made it is made again, and takes the place of
    /// the one before. Says whether one is made.
    pub fn moving(
        self: &Arc<Self>,
        place: u64,
        h: u32,
        make: impl FnOnce() -> Result<(ProjectRef, SequenceRef, Time, Option<Id>)> + Send + 'static,
    ) -> bool {
        let key = mix(place, MOVING);
        if self.lately.lock().get(&key).is_some_and(|x| x.live.load(Acquire) != GONE) {
            return false;
        }
        self.ask(key, Prio::Pointer, false, key, 0, move |small| {
            let (p, seq, t, only) = make()?;
            let q = turned(&p);
            let seq = q.seq(seq.id).cloned().unwrap_or(seq);
            let (w, h) = fit16(seq.width, seq.height, h);
            frames_of(small, &p, &q, &seq, t, only, w, h).map(Made::Picture)
        });
        true
    }
    /// The last picture of such a place.
    pub fn moved(&self, place: u64) -> Option<Tex> {
        self.have(mix(place, MOVING))
    }
    /// It does not move any more and its picture is not kept. False when there is nothing left of it.
    pub fn forget(&self, place: u64) -> bool {
        let key = mix(place, MOVING);
        let left = self.ready.load().by.contains_key(&key) || self.lately.lock().get(&key).is_some_and(|x| x.live.load(Acquire) == LIVE);
        if left {
            let _ = self.asks.0.send(Ask::Forget(key));
            self.call()
        }
        left
    }
    /// Pictures on disk (stills), `h` pixels high inside 16:9, as they are.
    pub fn file(self: &Arc<Self>, path: &str, h: u32, prio: Prio) -> Option<Tex> {
        let path = path.to_string();
        // (what it was when it was drawn first has the key that it had before it was looked at)
        let now = self.marks.get(&path).map_or(0, |m| if self.first.lock().get(&path).is_none_or(|f| f == &*m) { 0 } else { *m });
        let mut k = StableHasher::default();
        (path.as_str(), h, "file").hash(&mut k);
        let key = mix(k.finish(), now);
        if let Some(x) = self.have(key) {
            return Some(x);
        }
        let me = Arc::downgrade(self);
        self.ask(key, prio, false, key, 0, move |_| {
            if let (Some(t), Some(m)) = (me.upgrade().filter(|_| now == 0), pn_media::mark(Path::new(&path))) {
                let mut g = t.first.lock();
                if g.len() > 10_000 {
                    g.clear()
                }
                g.entry(path.clone()).or_insert(m);
            }
            let d = Decode { pictures: Pictures::One, ..Default::default() };
            let (w, h, bgra) = pn_media::thumbnail_as(Path::new(&path), 0, Time::ZERO, h * 16 / 9, h, false, &d)?;
            Ok(Made::Picture(gpu().background.texture_from(w, h, fmt::BGRA8, &bgra)))
        });
        None
    }
    /// What a photo shows by the preview that its camera stored, `h` pixels high: nothing is developed for it.
    pub fn camera(self: &Arc<Self>, m: &Arc<MediaItem>, h: u32, prio: Prio) -> Option<Tex> {
        let mut k = StableHasher::default();
        (m.path.as_str(), m.info.stamp(), h, "camera").hash(&mut k);
        let key = k.finish();
        if let Some(x) = self.have(key) {
            return Some(x);
        }
        let v = m.info.video.first()?;
        let side = h as f64 * (v.width as f64 / v.height.max(1) as f64).max(1.0);
        let path = m.path.clone();
        self.ask(key, prio, false, key, 0, move |_| {
            let _up = Up::new();
            let i = pn_media::small_preview(Path::new(&path), side.ceil() as u32)?;
            let bgra: Vec<u8> = i.px.iter().flat_map(|p| [p[2], p[1], p[0], p[3]].map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)).collect();
            Ok(Made::Picture(gpu().background.texture_from(i.w, i.h, fmt::BGRA8, &bgra)))
        });
        None
    }
    /// Envelope of the first sound of a file.
    pub fn wave(self: &Arc<Self>, m: &Arc<MediaItem>, bins: usize, prio: Prio) -> Option<Wave> {
        let mut k = StableHasher::default();
        (m.path.as_str(), m.info.stamp(), bins, "wave").hash(&mut k);
        let key = k.finish();
        if let Some(e) = self.entry(key) {
            return if let Made::Wave(w) = &e.made { Some(w.clone()) } else { None };
        }
        let m = m.clone();
        self.ask(key, prio, true, key, 0, move |_| envelope(&m, bins).map(Made::Wave));
        None
    }
    // ---------------------------------------------------------------- cache and queue
    fn entry(&self, key: u64) -> Option<Arc<Entry>> {
        let e = self.ready.load().by.get(&key)?.clone();
        e.used.store(self.tick.fetch_add(1, Relaxed), Relaxed);
        Some(e)
    }
    fn have(&self, key: u64) -> Option<Tex> {
        if let Made::Picture(t) = &self.entry(key)?.made { Some(t.clone()) } else { None }
    }
    fn near(&self, ident: u64, at: i64) -> Option<Tex> {
        let l = self.ready.load().near.get(&ident)?.clone();
        let (a, b) = (l.range(..=at).next_back(), l.range(at..).next());
        let key = *match (a, b) {
            (Some(a), Some(b)) => if at - a.0 <= b.0 - at { a.1 } else { b.1 },
            (Some(x), None) | (None, Some(x)) => x.1,
            _ => return None,
        };
        self.have(key)
    }
    fn ask(self: &Arc<Self>, key: u64, prio: Prio, sound: bool, ident: u64, at: i64, make: impl FnOnce(&Small) -> Result<Made> + Send + 'static) {
        let now = Instant::now();
        let mut l = self.lately.lock();
        let ask = match l.get_mut(&key) {
            Some(x) if x.live.load(Acquire) == LIVE => {
                if x.prio == prio && now - x.at < AGAIN {
                    return;
                }
                (x.prio, x.at) = (prio, now);
                Ask::Again(key, prio, now)
            }
            Some(x) if x.live.load(Acquire) == FAILED && now - x.at < x.rests() => return,
            x => {
                let failed = x.filter(|x| x.live.load(Acquire) == FAILED).map_or(0, |x| x.failed + 1);
                if l.len() > 4096 {
                    l.retain(|_, x| x.live.load(Acquire) != GONE)
                }
                let live = Arc::new(AtomicU8::new(LIVE));
                l.insert(key, Asked { prio, at: now, live: live.clone(), failed });
                self.open.fetch_add(1, AcqRel);
                Ask::Job(key, Job { prio, asked: now, sound, ident, at, make: Box::new(make), live: Live(live, self.open.clone()) })
            }
        };
        drop(l);
        let _ = self.asks.0.send(ask);
        self.workers.get_or_init(|| {
            let spawn = |i: usize| {
                let me = Arc::downgrade(self);
                let q = if i == 0 { sys::Qos::UserInitiated } else { sys::Qos::Utility };
                let work = move || {
                    while let Some(t) = me.upgrade() {
                        if !autorelease(|| t.work(i == WORKERS - 1)) {
                            drop(t);
                            std::thread::park_timeout(Duration::from_millis(250));
                        }
                    }
                };
                sys::spawn(&format!("pounce.thumb{i}"), q, work).thread().clone()
            };
            (0..WORKERS).map(spawn).collect()
        });
        self.call()
    }
    /// There is something to do.
    fn call(&self) {
        self.workers.get().into_iter().flatten().for_each(|t| t.unpark())
    }
    fn state(&self) -> LentGuard<'_, State> {
        #[cfg(test)]
        assert!(!tests::INTERFACE.get(), "the interface waits for a thread that makes pictures");
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// What was asked for since.
    fn take_in(&self, g: &mut State, gone: &mut Gone) {
        while let Ok(a) = self.asks.1.try_recv() {
            match a {
                Ask::Clear(old) => {
                    gone._ready.push(old);
                    gone._jobs.extend(g.jobs.drain().map(|x| x.1));
                    g.ready = Ready::default();
                    self.publish(g, gone);
                    self.small.clear()
                }
                Ask::Forget(key) => {
                    gone._jobs.extend(g.jobs.remove(&key));
                    if let Some(e) = g.ready.by.remove(&key) {
                        g.ready.bytes -= e.bytes;
                        g.ready.near.remove(&key);
                        gone._entries.push(e);
                        self.publish(g, gone)
                    }
                }
                Ask::Again(key, prio, asked) => {
                    if let Some(j) = g.jobs.get_mut(&key) {
                        (j.asked, j.prio) = (asked, prio)
                    }
                }
                Ask::Job(key, j) if g.running.contains(&key) => gone._jobs.push(j),
                Ask::Job(key, j) => gone._jobs.extend(g.jobs.insert(key, j)),
            }
        }
    }
    fn publish(&self, g: &mut State, gone: &mut Gone) {
        g.old.push_back(self.ready.swap(Arc::new(g.ready.clone())));
        // what nobody reads any more goes
        let (read, over) = g.old.drain(..).partition(|r| Arc::strong_count(r) > 1);
        g.old = read;
        gone._ready.extend::<VecDeque<_>>(over);
    }
    /// One job. False: there is none.
    fn work(self: &Arc<Self>, sound: bool) -> bool {
        let mut gone = Gone::default();
        let mut g = self.state();
        self.take_in(&mut g, &mut gone);
        let quiet = self.quiet.load(Relaxed);
        let now = Instant::now();
        let late: Vec<u64> = g.jobs.iter().filter(|(_, j)| now - j.asked >= STALE).map(|(k, _)| *k).collect();
        gone._jobs.extend(late.iter().filter_map(|k| g.jobs.remove(k)));
        let pick = g.jobs.iter().filter(|(_, j)| j.sound == sound && (!quiet || j.prio == Prio::Pointer)).max_by_key(|(_, j)| (j.prio, j.asked)).map(|(k, _)| *k);
        let job = pick.and_then(|k| Some((k, g.jobs.remove(&k)?)));
        if let Some((k, _)) = &job {
            g.running.insert(*k);
        }
        self.running.store(g.running.len() as u64, Release);
        drop(g);
        // what they hold on to (projects) is freed with nothing locked; whoever still shows their place asks again
        drop(gone);
        if !late.is_empty() && !quiet {
            self.tell()
        }
        let Some((key, j)) = job else { return false };
        let (Job { make, live, ident, at, .. }, small) = (j, &self.small);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| make(small))).unwrap_or_else(|_| Err(anyhow!("internal error")));
        let mut gone = Gone::default();
        let mut g = self.state();
        self.take_in(&mut g, &mut gone);
        g.running.remove(&key);
        match r {
            Ok(made) => {
                let bytes = match &made {
                    Made::Picture(t) => t.width() as u64 * t.height() as u64 * bytes_per_pixel(t.format()) as u64,
                    Made::Wave(w) => w.len() as u64 * 12,
                };
                let used = self.tick.fetch_add(1, Relaxed).into();
                let r = &mut g.ready;
                r.bytes += bytes;
                Arc::make_mut(r.near.entry(ident).or_default()).insert(at, key);
                if let Some(old) = r.by.insert(key, Arc::new(Entry { made, used, bytes, ident, at })) {
                    r.bytes -= old.bytes;
                    gone._entries.push(old);
                }
                let budget = match self.budget.load(Relaxed) {
                    0 => 256 << 20,
                    b => b,
                };
                if r.bytes > budget {
                    trim(r, budget * 3 / 4, &mut gone._entries);
                }
                self.publish(&mut g, &mut gone);
            }
            Err(e) => {
                logd!("thumbs", "{e:#}");
                live.failed()
            }
        }
        self.running.store(g.running.len() as u64, Release);
        drop(g);
        // it can be asked for again from here on
        drop((gone, live));
        self.tell();
        true
    }
    fn tell(&self) {
        if let Some(w) = self.wake.load_full() {
            w()
        }
    }
}
/// Drop what was used longest ago until the cache fits.
fn trim(r: &mut Ready, to: u64, gone: &mut Vec<Arc<Entry>>) {
    let mut v: Vec<(u64, u64)> = r.by.iter().map(|(k, e)| (e.used.load(Relaxed), *k)).collect();
    v.sort_unstable();
    for (_, k) in v {
        if r.bytes <= to {
            break;
        }
        if let Some(e) = r.by.remove(&k) {
            r.bytes -= e.bytes;
            if let Some(l) = r.near.get_mut(&e.ident) {
                Arc::make_mut(l).remove(&e.at);
                if l.is_empty() {
                    r.near.remove(&e.ident);
                }
            }
            gone.push(e);
        }
    }
}
fn mix(a: u64, b: u64) -> u64 {
    hash64(&b.to_le_bytes(), a)
}
/// Everything that decides how the pixels of a media item look.
pub fn look_hash(p: &Project, m: &MediaItem, grade: Option<&Arc<Grade>>) -> u64 {
    let pl = p.resolve_pipeline(grade.map(|g| &**g), Some(m));
    let mut h = StableHasher::default();
    (pl.mode as u8, pl.lut.as_str(), pl.lut_input.as_str(), pl.lut_output.as_str(), pl.lut_mix.to_bits(), pl.look.as_str(), pl.look_mix.to_bits()).hash(&mut h);
    (m.color_space(), m.range_override, m.exposure.to_bits(), p.color.working.as_str(), p.color.drt.as_str(), m.decode).hash(&mut h);
    // (one of one's own is what it is made of)
    if let Some(n) = pn_color::own::stamp_of(m.color_space()) {
        n.hash(&mut h)
    }
    if let Some(g) = grade {
        grade_hash(g).hash(&mut h);
    }
    h.finish()
}
/// Hash of the content, so that undo and redo find their pictures again; computed once per grade.
fn grade_hash(g: &Arc<Grade>) -> u64 {
    static C: Mutex<Option<HashMap<usize, (Weak<Grade>, u64)>>> = Mutex::new(None);
    let mut c = C.lock();
    let c = c.get_or_insert_default();
    let at = Arc::as_ptr(g) as usize;
    if let Some((w, h)) = c.get(&at) {
        if w.upgrade().is_some_and(|x| Arc::ptr_eq(&x, g)) {
            return *h;
        }
    }
    let h = hash64(serde_json::to_string(&**g).unwrap_or_default().as_bytes(), 0);
    if c.len() > 4096 {
        c.retain(|_, (w, _)| w.strong_count() > 0);
    }
    c.insert(at, (Arc::downgrade(g), h));
    h
}
/// Largest size with the picture's aspect inside 16:9 of height `h`.
pub fn fit16(w: u32, h: u32, max_h: u32) -> (u32, u32) {
    let (w, h, mh) = (w.max(1) as f64, h.max(1) as f64, max_h.max(2) as f64);
    let k = (mh * 16.0 / 9.0 / w).min(mh / h);
    (((w * k).round() as u32).max(2), ((h * k).round() as u32).max(2))
}
/// Few sizes of base pictures, so that different consumers share them.
fn small_height(h: u32) -> u32 {
    [108, 180, 270, 360].into_iter().find(|x| *x >= h).unwrap_or(540)
}
/// The throwaway timeline of a media item whose base picture is upright already, with an optional grade.
fn upright(p: &Project, m: &MediaItem, grade: Option<Arc<Grade>>) -> (ProjectRef, SequenceRef) {
    let mut m = m.clone();
    for v in &mut m.info.video {
        (v.rotation, v.mirrored) = (0, false);
    }
    let (mut proj, seq) = media_timeline(p, &m, 0);
    let Some(g) = grade else { return (proj, seq) };
    let sid = seq.id;
    drop(seq);
    let q = Arc::make_mut(&mut proj);
    if let Ok(s) = q.seq_mut(sid) {
        for t in &mut s.video {
            for c in &mut Arc::make_mut(t).clips {
                Arc::make_mut(c).grade = Some(g.clone());
            }
        }
    }
    let seq = proj.seq(sid).cloned().unwrap_or_default();
    (proj, seq)
}
/// The project with every media item upright.
fn turned(p: &ProjectRef) -> ProjectRef {
    let turn = |m: &MediaItem| m.info.video.iter().any(|v| v.rotation != 0 || v.mirrored);
    if !p.media.values().any(|m| turn(m)) {
        return p.clone();
    }
    let mut q = (**p).clone();
    for m in q.media.values_mut().filter(|m| turn(m)) {
        for v in &mut Arc::make_mut(m).info.video {
            (v.rotation, v.mirrored) = (0, false);
        }
    }
    Arc::new(q)
}
/// `p`: the media as their files say they are turned, which the small pictures are made by; `q`: the same project with every item upright, as these
/// pictures are.
#[allow(clippy::too_many_arguments)]
fn frames_of(small: &Small, p: &ProjectRef, q: &ProjectRef, seq: &SequenceRef, t: Time, only: Option<Id>, w: u32, h: u32) -> Result<Tex> {
    let o = opts(w, h, only);
    let plan = Plan::build(q, seq, seq.rate.snap_down(t), &o);
    // the small pictures are RGB: they are made as the clips read their recordings
    let mut read = HashMap::new();
    plan.visit(&mut |pl, l| {
        if let Content::Frame { need, .. } = &l.content {
            let n = &pl.needs[*need];
            read.entry((n.path.clone(), n.decode, n.stream, n.levels)).or_insert_with(|| p.read_by(&l.clip));
        }
    });
    let mut set: HashMap<(String, Decode, u32, i64, Option<bool>), FrameRef> = HashMap::new();
    for n in plan.all_needs() {
        let k = (n.path.clone(), n.decode, n.stream, n.about().0, n.levels);
        if set.contains_key(&k) {
            continue;
        }
        let m = read.get(&(n.path.clone(), n.decode, n.stream, n.levels)).cloned().flatten().or_else(|| p.media.get(&n.media).cloned());
        if let Some(m) = m {
            match small.get(&m, n.stream, n.about(), true, small_height(h)) {
                Ok(f) => {
                    set.insert(k, f);
                }
                Err(e) => logd!("thumbs", "{}: {e:#}", n.path),
            }
        }
    }
    draw(&plan, |n| set.get(&(n.path.clone(), n.decode, n.stream, n.about().0, n.levels)).cloned())
}
fn opts(w: u32, h: u32, only: Option<Id>) -> RenderOpts {
    RenderOpts { output: Some("srgb".into()), peak_nits: Some(100.0), quality: Quality::Draft, only, ..RenderOpts::new(w, h) }
}
fn render(p: &ProjectRef, seq: &SequenceRef, t: Time, w: u32, h: u32, f: impl Fn(&Need) -> Option<FrameRef>) -> Result<Tex> {
    draw(&Plan::build(p, seq, t, &opts(w, h, None)), f)
}
fn draw(plan: &Plan, f: impl Fn(&Need) -> Option<FrameRef>) -> Result<Tex> {
    draw_in(plan, fmt::BGR10A2, f)
}
fn draw_in(plan: &Plan, format: Fmt, f: impl Fn(&Need) -> Option<FrameRef>) -> Result<Tex> {
    let q = &gpu().background;
    let tex = q.texture(plan.opts.w, plan.opts.h, format);
    let mut cmd = q.cmd("thumb");
    Renderer::global().render(&mut cmd, plan, &f, &tex, q)?;
    cmd.commit().wait()?;
    Ok(tex)
}
/// Decoded pictures at a small size, upright, in camera code values: what all variations are made from.
#[derive(Default)]
struct Small {
    m: Lent<HashMap<u64, (FrameRef, u64, u64)>>,
    tick: AtomicU64,
    bytes: AtomicU64,
}
const SMALL_BUDGET: u64 = 96 << 20;
impl Small {
    fn all(&self) -> LentGuard<'_, HashMap<u64, (FrameRef, u64, u64)>> {
        #[cfg(test)]
        assert!(!tests::INTERFACE.get(), "the interface waits for a thread that makes pictures");
        self.m.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn clear(&self) {
        let all = std::mem::take(&mut *self.all());
        self.bytes.store(0, Relaxed);
        drop(all)
    }
    fn get(&self, m: &MediaItem, stream: u32, t: Time, exact: bool, h: u32) -> Result<FrameRef> {
        let mut k = StableHasher::default();
        (m.path.as_str(), m.info.stamp(), stream, t.0, exact, h, m.range_override, m.source(), m.decode.turn).hash(&mut k);
        let key = k.finish();
        if let Some(e) = self.all().get_mut(&key) {
            e.1 = self.tick.fetch_add(1, Relaxed);
            return Ok(e.0.clone());
        }
        let f = make_small(m, stream, t, exact, h)?;
        ensure!(pn_media::still(Path::new(&m.path), &m.info), "{} was replaced while a picture was made of it", m.path);
        let bytes = f.bytes();
        let mut g = self.all();
        if g.insert(key, (f.clone(), self.tick.fetch_add(1, Relaxed), bytes)).is_none() {
            self.bytes.fetch_add(bytes, Relaxed);
        }
        if self.bytes.load(Relaxed) > SMALL_BUDGET {
            let mut v: Vec<(u64, u64, u64)> = g.iter().map(|(k, e)| (e.1, *k, e.2)).collect();
            v.sort_unstable();
            for (_, k, b) in v {
                if self.bytes.load(Relaxed) <= SMALL_BUDGET * 3 / 4 {
                    break;
                }
                g.remove(&k);
                self.bytes.fetch_sub(b, Relaxed);
            }
        }
        Ok(f)
    }
}
fn make_small(m: &MediaItem, stream: u32, t: Time, exact: bool, h: u32) -> Result<FrameRef> {
    let v = m.info.video.get(stream as usize).or(m.info.video.first()).context("no picture")?;
    let (w, h) = fit16(v.width, v.height, h);
    let linear = pn_color::space(m.color_space()).tf == pn_color::Transfer::Linear;
    // (a film of a sensor is a run of pictures too, and drawn as the renderer develops it)
    let sensor = m.info.container == "image_sequence" && m.is_raw_movie();
    let f = match v.codec == "image" || sensor {
        // (a photograph is upright as it is read; one that a person turned is turned by the renderer)
        true if !linear && !sensor && m.decode.turn == 0 => {
            let (w, h, bgra) = pn_media::thumbnail_as(Path::new(&m.path), stream, t, w, h, exact, &m.source())?;
            return Ok(wrap(gpu().background.texture_from(w, h, fmt::BGRA8, &bgra)));
        }
        // linear light reaches beyond white and needs more than eight bits below it
        true => {
            let reduce = if v.raw { (v.width / w.max(1)).clamp(1, 16) as u8 } else { 1 };
            let decode = Decode { raw: Develop { reduce: reduce.max(m.decode.raw.reduce), ..m.decode.raw }, ..m.source() };
            let src = pn_media::open_video(Path::new(&m.path), stream, pn_media::OpenOptions { downscale: 0, decode, ..Default::default() })?;
            src.get(src.frame_at(t))?
        }
        false => pn_media::poster(Path::new(&m.path), stream, t, exact)?,
    };
    let (p, seq) = media_timeline(&Project::default(), m, stream);
    let o = RenderOpts { raw: true, quality: Quality::Draft, ..RenderOpts::new(w, h) };
    let format = if linear { fmt::RGBA16F } else { fmt::BGR10A2 };
    Ok(wrap(draw_in(&Plan::build(&p, &seq, Time::ZERO, &o), format, |_| Some(f.clone()))?))
}
fn wrap(tex: Tex) -> FrameRef {
    static NONE: OnceLock<PixelBuffer> = OnceLock::new();
    // the renderer only looks at the planes
    let pb = NONE.get_or_init(|| PixelBuffer::new(2, 2, fourcc(b"BGRA")).expect("pixel buffer").freeze()).clone();
    let (w, h) = (tex.width() as f32, tex.height() as f32);
    let color = FrameColor { matrix: 0, full_range: true, siting: 1, ..Default::default() };
    Arc::new(VideoFrame { pb, index: 0, pts: Time::ZERO, dur: Time::SECOND, crop: [0.0, 0.0, w, h], layout: Layout::Rgba, color, planes: vec![tex], concealed: false })
}
fn envelope(m: &MediaItem, bins: usize) -> Result<Wave> {
    let a = pn_media::open_audio(Path::new(&m.path), 0, 48000)?;
    let n = a.frames();
    ensure!(n > 0 && bins > 0, "no sound");
    a.wait_ready(n)?;
    let mut out = vec![[0f32; 3]; bins];
    let mut sum = vec![(0f32, 0u32); bins];
    let top = a.peak_levels().max(1) - 1;
    let per = (n as f64 / bins as f64).max(1.0);
    // a short sound, whose columns are shorter than the blocks that are kept: from its samples
    if per < 256.0 {
        let ch = a.channels().max(1) as usize;
        let mut x = vec![0f32; n as usize * ch];
        a.read(0, &mut x);
        for (b, o) in out.iter_mut().enumerate() {
            let i = (b as f64 * n as f64 / bins as f64) as usize;
            let j = (((b + 1) as f64 * n as f64 / bins as f64) as usize).clamp((i + 1).min(n as usize), n as usize);
            let (mut e, mut k) = (0f32, 0u32);
            for v in x[i.min(j) * ch..j * ch].chunks(ch).flat_map(|f| &f[..ch.min(2)]) {
                *o = [o[0].min(*v), o[1].max(*v), 0.0];
                (e, k) = (e + v * v, k + 1)
            }
            o[2] = (e / k.max(1) as f32).sqrt()
        }
        ensure!(pn_media::still(Path::new(&m.path), &m.info), "{} was replaced while it was measured", m.path);
        return Ok(Arc::new(out));
    }
    // several blocks per column: their mean is the body of the sound
    let mut level = 0;
    while level < top && (256i64 << (2 * (level + 2))) as f64 <= per {
        level += 1
    }
    let size = (256i64 << (2 * level)) as f64;
    for c in 0..a.channels().min(2) {
        let (mut v, mut rms) = (vec![], vec![]);
        a.peaks(level, c, 0, (n as f64 / size).ceil() as i64, &mut v);
        a.rms(level, c, 0, v.len() as i64, &mut rms);
        for (i, (p, r)) in v.iter().zip(&rms).enumerate() {
            let b = ((i as f64 * size / n as f64 * bins as f64) as usize).min(bins - 1);
            out[b] = [out[b][0].min(p[0]), out[b][1].max(p[1]), 0.0];
            sum[b] = (sum[b].0 + r * r, sum[b].1 + 1);
        }
    }
    for (o, (e, k)) in out.iter_mut().zip(sum) {
        o[2] = (e / k.max(1) as f32).sqrt();
    }
    ensure!(pn_media::still(Path::new(&m.path), &m.info), "{} was replaced while it was measured", m.path);
    Ok(Arc::new(out))
}
#[cfg(test)]
mod tests {
    use super::*;
    thread_local! {
        /// This thread stands for the interface: it must not take a lock of the threads that make pictures.
        pub(super) static INTERFACE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    fn wave() -> Result<Made> {
        Ok(Made::Wave(Arc::new(vec![[0.0; 3]; 1000])))
    }
    /// Everything that a pass of the interface asks of pictures.
    fn pass(t: &Arc<Thumbs>, p: &ProjectRef, m: &Arc<MediaItem>, seq: &SequenceRef) {
        t.media(p, m, None, Time::ZERO, 90, Prio::Visible);
        t.timeline(1, p, seq, Time::ZERO, None, 90, Prio::Ahead);
        t.draft(2, 90, Prio::Pointer, || bail!("nothing"));
        t.file("/nowhere.png", 90, Prio::Visible);
        t.wave(m, 100, Prio::Visible);
        t.have(1);
        t.near(1, 1);
        t.stats();
        t.set_quiet(true);
        t.set_quiet(false);
        t.set_budget(0);
    }
    /// A thread that makes pictures holds its lock and does not run (a full processor): the interface goes on, and shows what there is. No clock:
    /// the lock is held for as long as the pass takes, and taking it there is an error, not a wait.
    #[test]
    fn the_interface_never_waits_for_a_thread_that_makes_pictures() {
        let t = Arc::new(Thumbs::default());
        t.ask(7, Prio::Visible, false, 7, 0, |_| wave());
        while t.entry(7).is_none() {
            std::thread::yield_now();
        }
        let video = VideoStream { width: 160, height: 90, ..Default::default() };
        let mut m = MediaItem { path: "/nowhere.mov".into(), ..Default::default() };
        m.info.video = vec![video];
        let (p, m, seq) = (ProjectRef::default(), Arc::new(m), SequenceRef::default());
        // both locks are held by somebody who does nothing
        let (state, small) = (t.state(), t.small.all());
        INTERFACE.set(true);
        for _ in 0..100 {
            pass(&t, &p, &m, &seq);
            assert!(t.entry(7).is_some(), "what is finished is shown meanwhile");
        }
        let asked = t.stats().waiting;
        assert!((5..200).contains(&asked), "{asked}: asked for, and not again in every pass");
        t.clear();
        assert!(t.entry(7).is_none() && t.stats().ready == 0, "cleared at once");
        INTERFACE.set(false);
        drop((state, small));
        // it goes on: what is asked for afterwards is made
        t.ask(9, Prio::Pointer, false, 9, 0, |_| wave());
        while t.entry(9).is_none() {
            t.ask(9, Prio::Pointer, false, 9, 0, |_| wave());
            std::thread::yield_now();
        }
    }
    /// What is published is never half of something, and what was read stays what it was.
    #[test]
    fn what_is_read_is_whole() {
        let t = Arc::new(Thumbs::default());
        t.set_budget(200_000);
        let quit = AtomicBool::new(false);
        std::thread::scope(|s| {
            for _ in 0..2 {
                s.spawn(|| {
                    while !quit.load(Acquire) {
                        let r = t.ready.load_full();
                        assert_eq!(r.by.values().map(|e| e.bytes).sum::<u64>(), r.bytes);
                        assert!(r.near.values().flat_map(|l| l.values()).all(|k| r.by.contains_key(k)));
                    }
                });
            }
            for i in 0..400u64 {
                t.ask(i, Prio::Visible, false, i / 8, (i % 8) as i64, |_| wave());
            }
            while t.stats().waiting + t.stats().running > 0 {
                std::thread::yield_now();
            }
            quit.store(true, Release);
        });
        let r = t.ready.load();
        assert!(r.bytes <= 200_000 && !r.by.is_empty());
    }
    /// Finished pictures are freed by those who make them: the interface only ever lets go of what it looked at.
    #[test]
    fn old_pictures_are_not_freed_by_the_interface() {
        let t = Arc::new(Thumbs::default());
        t.ask(1, Prio::Visible, false, 1, 0, |_| wave());
        while t.entry(1).is_none() {
            std::thread::yield_now();
        }
        let seen = t.ready.load_full();
        t.ask(2, Prio::Visible, false, 2, 0, |_| wave());
        while t.entry(2).is_none() {
            std::thread::yield_now();
        }
        // held back for the one that still reads it
        assert!(Arc::strong_count(&seen) >= 2 && t.state().old.iter().any(|r| Arc::ptr_eq(r, &seen)));
        drop(seen);
        t.ask(3, Prio::Visible, false, 3, 0, |_| wave());
        while t.entry(3).is_none() {
            std::thread::yield_now();
        }
        assert!(t.state().old.len() <= 2);
    }
    #[test]
    fn sizes_and_identity() {
        assert_eq!(fit16(3840, 2160, 90), (160, 90));
        assert_eq!(fit16(2160, 3840, 90), (51, 90));
        assert_eq!(fit16(4096, 1716, 90), (160, 67));
        let p = Project::default();
        let mut m = MediaItem { path: "/a.mov".into(), ..Default::default() };
        let a = look_hash(&p, &m, None);
        assert_eq!(a, look_hash(&p, &m, None));
        m.color_space_override = "nlog".into();
        assert_ne!(a, look_hash(&p, &m, None));
        let mut q = Project::default();
        q.camera_rules.push(CameraRule { matches: "nlog".into(), pipeline: ColorPipeline { mode: PipelineMode::Bypass, ..Default::default() } });
        assert_ne!(look_hash(&p, &m, None), look_hash(&q, &m, None));
    }
    /// Whatever goes wrong once (a GPU that was busy for too long, a file that was being written) is made a moment later; what never works is not tried all the time.
    #[test]
    fn what_failed_is_tried_again_soon() {
        let t = Arc::new(Thumbs::default());
        let tries = Arc::new(AtomicU64::new(0));
        let ask = |fails: u64| {
            let n = tries.clone();
            t.ask(5, Prio::Visible, false, 5, 0, move |_| if n.fetch_add(1, AcqRel) < fails { bail!("not now") } else { wave() })
        };
        let began = Instant::now();
        while t.entry(5).is_none() {
            assert!(began.elapsed() < Duration::from_secs(6), "{} tries", tries.load(Acquire));
            ask(2);
            std::thread::sleep(Duration::from_millis(5));
        }
        // after a half and after a whole second
        assert!(tries.load(Acquire) == 3 && began.elapsed() > Duration::from_millis(1400), "{:?}", began.elapsed());
        let a = |failed| Asked { prio: Prio::Visible, at: Instant::now(), live: Arc::default(), failed }.rests();
        assert_eq!([a(0), a(1), a(40)], [RETRY, RETRY * 2, RARELY]);
    }
    /// Pictures of an album are made in the class of who waits for them; the thread goes back to its own.
    #[test]
    fn photos_are_made_in_the_class_of_who_waits() {
        std::thread::spawn(|| {
            sys::set_thread_qos(sys::Qos::Utility);
            let up = Up::new();
            assert_eq!(sys::thread_qos() as u8, sys::Qos::UserInitiated as u8);
            drop(up);
            assert_eq!(sys::thread_qos() as u8, sys::Qos::Utility as u8)
        }).join().unwrap()
    }
    #[test]
    fn stale_work_is_dropped_and_the_budget_holds() {
        let t = Arc::new(Thumbs::default());
        // nothing is made while quiet
        t.set_quiet(true);
        for i in 0..100u64 {
            t.ask(i, Prio::Visible, false, i, 0, |_| Ok(Made::Wave(Arc::new(vec![[0.0; 3]; 1000]))));
        }
        std::thread::sleep(STALE + Duration::from_millis(600));
        assert_eq!(t.stats().waiting, 0);
        assert_eq!(t.stats().ready, 0);
        t.set_quiet(false);
        t.set_budget(20_000);
        for i in 0..100u64 {
            t.ask(i, Prio::Visible, false, i, 0, |_| Ok(Made::Wave(Arc::new(vec![[0.0; 3]; 1000]))));
        }
        let end = Instant::now() + Duration::from_secs(20);
        while t.stats().waiting + t.stats().running > 0 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(t.stats().bytes <= 20_000, "{:?}", t.stats());
        assert!(t.stats().ready >= 1);
    }
}
