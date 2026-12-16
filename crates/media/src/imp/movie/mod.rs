//! Random-access movie decoding.
//!
//! One scheduler thread per active source owns the decode cursors (a VideoToolbox session + position each). It repeatedly picks the most
//! urgent piece of work — interactive requests, then playback windows, then prefetch and background requests — and submits ONE sample, so
//! that priorities are re-evaluated between samples. Decoding is asynchronous: frames arrive on VideoToolbox threads, go into the global
//! cache and complete whoever waits for them. Locks are never nested except `state -> cache`; no foreign code runs under a lock or on a
//! VideoToolbox thread (user callbacks run on the `exec` threads).
mod about;
mod cursor;
mod damage;
mod queue;
mod sched;
mod service;
mod thin;

use super::cache::cache;
use super::cf::os_err;
use super::track::VTrack;
use super::vt::{self, Sink};
use super::wait::{self, Done, Ticket, Waiter, cancelled, finish};
use super::{exec, format};
use crate::*;
use about::{About, Reads};
use damage::{Troubles, Verdict};
use parking_lot::{Condvar, Mutex};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering::*};
use std::time::{Duration, Instant};
use thin::{Plan, Thin};

/// Stream id of the automatic read-ahead for sequential `get` calls.
const AUTO: u64 = u64::MAX;
const MAX_CURSORS: usize = 10;
/// Decoders of one source that may be ending: a file that changes its configuration all the time does not collect them.
const ENDING: usize = 2;
/// Frames decoded past the end of a forward window (reference pictures) are kept.
const REORDER: i64 = 32;
const MAX_INTERACTIVE: usize = 8;
const MAX_PREFETCH: usize = 48;
const MAX_BACKGROUND: usize = 128;
const MAX_WAITERS: usize = 64;
const STREAM_TTL: Duration = Duration::from_secs(3);
/// Housekeeping is done this often while there is work. The watchdog counts in such rounds, so that time that the process did not get (stopped,
/// asleep, starved) is not held against a decoder.
const ROUND: Duration = Duration::from_millis(250);
/// A decoder that gives nothing back for this long is given up.
fn watchdog() -> Duration {
    #[cfg(test)]
    return Duration::from_millis(tests::WATCH.load(Relaxed));
    #[cfg(not(test))]
    Duration::from_secs(8)
}
const NONE: (i64, i64) = (i64::MAX, i64::MIN);
/// Status codes of our own.
const BAD_SAMPLE: i32 = -50_001;
const NO_PICTURE: i32 = -50_002;
/// Milliseconds since the start at which playback last announced a window: renders make room for it.
static PLAYED: AtomicU64 = AtomicU64::new(0);
fn millis() -> u64 {
    static T: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    T.get_or_init(Instant::now).elapsed().as_millis() as u64 + 10_000
}
/// Somebody watches or waits: background work keeps back.
fn attended() -> bool {
    INTERACTIVE.load(Relaxed) > 0 || millis().saturating_sub(PLAYED.load(Relaxed)) < 700
}
/// Sources that are read ahead beside what plays (hints of `Priority::Prefetch`), and when that was last announced.
static BEHIND: Mutex<Vec<(u32, u64)>> = Mutex::new(Vec::new());
/// Frames each of these windows may have under way while somebody watches: a decoder works in order, so what stands in front of the frames of
/// the programme is kept short, however many files are read. Renders, and every request, are not among them.
fn behind_cap() -> usize {
    let now = millis();
    let n = BEHIND.lock().iter().filter(|b| now.saturating_sub(b.1) < 500).count();
    (8 / n.max(1)).clamp(2, 3)
}
/// Frames a window may have under way. Only what is read beside a programme that plays depends on how many files that is (`behind`): renders have
/// what they always had, and so have all requests, which do not come here.
fn window_cap(background: bool, beside: bool, attended: bool, elsewhere: bool, behind: impl Fn() -> usize) -> usize {
    match background {
        true if attended && beside => behind(),
        true if attended => 3,
        _ if elsewhere => 4,
        _ => 12,
    }
}
/// Sources currently waiting for interactive frames: others throttle their read-ahead.
static INTERACTIVE: AtomicUsize = AtomicUsize::new(0);

/// What decoding took, as counts that do not depend on how fast the machine is.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Work {
    /// Pictures that decoders got, and those of them that were asked back.
    pub decoded: u64,
    pub shown: u64,
    /// Compressed bytes of them.
    pub bytes: u64,
    /// Decoders that were made.
    pub decoders: u64,
}
static WORK: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
impl Work {
    fn of(w: &[AtomicU64; 4]) -> Work {
        let [decoded, shown, bytes, decoders] = [0, 1, 2, 3].map(|k| w[k].load(Relaxed));
        Work { decoded, shown, bytes, decoders }
    }
    /// Of the whole process so far.
    pub fn now() -> Work {
        Work::of(&WORK)
    }
}
impl std::ops::Sub for Work {
    type Output = Work;
    fn sub(self, o: Work) -> Work {
        let d = |a: u64, b: u64| a.saturating_sub(b);
        Work { decoded: d(self.decoded, o.decoded), shown: d(self.shown, o.shown), bytes: d(self.bytes, o.bytes), decoders: d(self.decoders, o.decoders) }
    }
}
pub struct Movie {
    i: Arc<Inner>,
}
pub struct Inner {
    id: u32,
    t: VTrack,
    downscale: u8,
    /// Of a recording of both eyes: which one.
    eye: u8,
    st: Mutex<State>,
    cv: Condvar,
    /// 0 unknown, 1 hardware, 2 software.
    hw: AtomicU8,
    frame_bytes: AtomicU64,
    /// Pictures that nothing wanted refers to are left out.
    thin: Option<Thin>,
    /// How long the disk takes.
    reads: Reads,
    /// What was done so far.
    work: [AtomicU64; 4],
    /// Damage was reported; unreadable data was.
    told: AtomicBool,
    told_unread: AtomicBool,
    told_service: AtomicBool,
    /// Motion-JPEG the system decoder rejects (unusual chroma sampling) goes through ImageIO.
    software: AtomicBool,
    recovered: AtomicBool,
    /// Decoders of this source that are on their way out.
    ending: AtomicUsize,
    /// Decoders that have ended.
    ended: AtomicUsize,
    /// Of every run: the RAW processor of the system that makes its pictures, where it is chosen (`RawProcessor::System`).
    processors: Vec<Option<super::processors::Processor>>,
    /// Decoders there are, and the most there were.
    #[cfg(test)]
    alive: (AtomicUsize, AtomicUsize),
    /// The most decoders that were ending when a change of configuration made another one end (itself included), and when one was opened.
    #[cfg(test)]
    ended_at: (AtomicUsize, AtomicUsize),
}
struct Req {
    frame: i64,
    prio: Priority,
    seq: u64,
    at: Instant,
    born: Instant,
    /// Since when it waits for decoders to end, and how many of the source and of the process had ended by then.
    barred: Option<(Duration, usize, u64)>,
    /// Since when decoders fail that it needs.
    troubled: Option<Instant>,
    waiters: Vec<Waiter>,
}
impl Req {
    /// It must be answered.
    fn needed(&self) -> bool {
        self.waiters.iter().any(Waiter::needs)
    }
}
#[derive(Copy, Clone)]
struct Before {
    frame: i64,
    since: Instant,
    /// The frames that are being made (first, last), and how many samples were looked at for them.
    part: Option<(i64, i64)>,
    turns: u32,
}
/// What a window is for.
#[derive(Copy, Clone, Default)]
struct Use {
    background: bool,
    /// Beside what plays (`behind_cap`).
    beside: bool,
    /// A render: what it has passed is not needed again.
    once: bool,
}
struct Stream {
    id: u64,
    of: Use,
    next: i64,
    dir: i64,
    ahead: i64,
    step: i64,
    seen: Instant,
    lo: i64,
    hi: i64,
    shuttle: bool,
    allow: i64,
}
#[derive(Copy, Clone)]
struct Tag {
    frame: i64,
    output: bool,
    cursor: u32,
    sample: u32,
    /// Number of the decoder that has it.
    decoder: u64,
    /// Nothing depends on it.
    leaf: bool,
    /// Samples in front of it were left out.
    thin: bool,
    /// On the clock of the source.
    at: Duration,
}
#[derive(Default)]
struct State {
    closed: bool,
    running: bool,
    interactive: bool,
    seq: u64,
    tag: u64,
    cursor_seq: u32,
    reqs: Vec<Req>,
    streams: Vec<Stream>,
    /// Frames on their way from the decoder.
    flying: HashSet<i64>,
    tags: HashMap<u64, Tag>,
    broken: Vec<u32>,
    /// The time of the rounds so far (see `ROUND`).
    clock: Duration,
    /// When a cursor last gave anything back, on that clock.
    delivered: HashMap<u32, Duration>,
    troubles: Troubles,
    /// Picks so far.
    turn: u64,
    last_good: Option<(i64, PixelBuffer)>,
    last_get: i64,
    run: i32,
    /// What was looked for last, and how far back that went.
    last_target: (i64, i64),
    /// What lies in front of the frame that was looked for last is made when there is time.
    before: Option<Before>,
    /// The groups of pictures that somebody looks about in.
    about: About,
    backoff: Option<Instant>,
    outage: Option<service::Outage>,
    /// Decoders that were opened, and the newest one that decoded something.
    decoders: u64,
    works: u64,
    /// Decoders that failed, and on which samples.
    tainted: BTreeSet<(u64, u32)>,
    /// Decoded, but what it may depend on is still with the decoder.
    early: Vec<(Tag, Option<VideoFrame>, i32)>,
    /// Samples (decoder, sample) of cursors that were given up, until their decoder answers all the same.
    given_up: BTreeMap<u64, (u64, u32)>,
}
impl State {
    fn inflight(&self, cursor: u32) -> usize {
        self.tags.values().filter(|t| t.cursor == cursor).count()
    }
    fn stream(&self, id: u64) -> Option<&Stream> {
        self.streams.iter().find(|s| s.id == id)
    }
    /// A render needs this frame, and nobody else does.
    fn once(&self, frame: i64) -> bool {
        let other = |s: &Stream| !s.of.once && (s.lo..=s.hi).contains(&frame);
        self.streams.iter().any(|s| s.of.once) && !self.streams.iter().any(other) && !self.reqs.iter().any(|r| r.frame == frame && r.prio != Priority::Background)
    }
}
impl Movie {
    #[cfg(test)]
    pub fn new(id: u32, t: VTrack, o: OpenOptions) -> Movie {
        Movie::processed(id, t, o, vec![])
    }
    /// With the RAW processors of its runs.
    pub fn processed(id: u32, t: VTrack, o: OpenOptions, processors: Vec<Option<super::processors::Processor>>) -> Movie {
        let bytes = frame_bytes(&t);
        Movie {
            i: Arc::new(Inner {
                id,
                downscale: o.downscale.max(1),
                eye: if t.desc.spatial && o.decode.eye > 0 { o.decode.eye | if t.desc.crossed { vt::CROSSED } else { 0 } } else { 0 },
                thin: Thin::of(&t),
                reads: Reads::default(),
                work: Default::default(),
                t,
                st: Mutex::new(State { last_get: i64::MIN, last_target: (i64::MIN, 0), ..Default::default() }),
                cv: Condvar::new(),
                hw: AtomicU8::new(0),
                frame_bytes: AtomicU64::new(bytes),
                told: AtomicBool::new(false),
                told_unread: AtomicBool::new(false),
                told_service: AtomicBool::new(false),
                software: AtomicBool::new(false),
                recovered: AtomicBool::new(false),
                ending: AtomicUsize::new(0),
                ended: AtomicUsize::new(0),
                processors,
                #[cfg(test)]
                alive: Default::default(),
                #[cfg(test)]
                ended_at: Default::default(),
            }),
        }
    }
    pub fn track(&self) -> &VTrack {
        &self.i.t
    }
    /// Blocking get at a priority other than interactive (thumbnails).
    pub fn get_at(&self, i: i64, prio: Priority) -> Result<FrameRef> {
        self.i.get(i, prio)
    }
    pub fn path(&self) -> &Path {
        &self.i.t.path
    }
    /// Close the file until the next read; true when it is being read right now.
    pub fn release(&self) -> bool {
        self.i.release()
    }
}
impl Drop for Movie {
    fn drop(&mut self) {
        self.i.close()
    }
}
fn frame_bytes(t: &VTrack) -> u64 {
    let (w, h) = (t.desc.coded_w as u64, t.desc.coded_h as u64);
    let px = match t.runs[0].formats.first().map(|f| f.to_be_bytes()).as_ref() {
        Some(b"420v" | b"420f") => 12,
        Some(b"422v" | b"422f" | b"2vuy") => 16,
        Some(b"444v" | b"444f" | b"x420" | b"xf20") => 24,
        Some(b"x422" | b"xf22" | b"sv22" | b"BGRA") => 32,
        Some(b"s4as" | b"RGhA" | b"l64r") => 64,
        Some(b"bp16") => 16,
        _ => 48,
    };
    (w * h * px / 8).max(1 << 10)
}
impl VideoSource for Movie {
    fn info(&self) -> &VideoStream {
        &self.i.t.info
    }
    fn frame_count(&self) -> i64 {
        self.i.t.frames()
    }
    fn frame_at(&self, t: Time) -> i64 {
        self.i.t.index.at(t).unwrap_or(0) as i64
    }
    fn frame_pts(&self, i: i64) -> Time {
        self.i.t.pts(i.clamp(0, self.i.t.frames() - 1))
    }
    fn try_get(&self, i: i64) -> Option<FrameRef> {
        cache().get(self.i.id, i)
    }
    fn try_get_near(&self, i: i64, max_dist: i64) -> Option<FrameRef> {
        cache().near(self.i.id, i, max_dist)
    }
    fn get(&self, i: i64) -> Result<FrameRef> {
        self.i.get(i, Priority::Interactive)
    }
    fn want(&self, i: i64, prio: Priority, t: Ticket) {
        self.i.want(i, prio, t)
    }
    fn request(&self, i: i64, prio: Priority, done: Box<dyn FnOnce(Result<FrameRef>) + Send>) {
        self.i.request(i, prio, done)
    }
    fn hint(&self, stream: u64, next: i64, dir: i32, ahead: u32, step: u32) {
        self.i.hint(Priority::Interactive, stream, next, dir, ahead, step)
    }
    fn hint_as(&self, prio: Priority, stream: u64, next: i64, dir: i32, ahead: u32, step: u32) {
        self.i.hint(prio, stream, next, dir, ahead, step)
    }
    fn hint_once(&self, stream: u64, next: i64, dir: i32, ahead: u32, step: u32) {
        self.i.hint_of(Priority::Background, true, stream, next, dir, ahead, step)
    }
    fn unchanged(&self) -> Result<()> {
        self.i.t.file.unchanged()
    }
    fn damage(&self) -> Vec<crate::Damage> {
        self.i.damage()
    }
    fn is_hardware(&self) -> bool {
        match self.i.hw.load(Relaxed) {
            1 => true,
            2 => false,
            _ => vt::hardware_supported(format::codec_type(&self.i.t.info.codec, fourcc4(&self.i.t.info.fourcc))),
        }
    }
}
fn fourcc4(s: &str) -> [u8; 4] {
    let mut o = [b' '; 4];
    for (d, c) in o.iter_mut().zip(s.chars()) {
        *d = c as u32 as u8
    }
    o
}

// ------------------------------------------------------------------ completion (VideoToolbox threads)
impl Sink for Inner {
    fn frame(&self, tag: u64, image: Option<PixelBuffer>, status: i32) {
        let mut st = self.st.lock();
        let Some(t) = st.tags.get(&tag).copied() else { return self.too_late(&mut st, tag, status) };
        drop(st);
        let mut status = status;
        let mut made = None;
        if t.output {
            match image {
                Some(pb) => match self.make(pb, t.frame) {
                    Ok(f) => made = Some(f),
                    Err(e) => {
                        loge!("media", "{}: {e:#}", self.t.path.display());
                        status = NO_PICTURE
                    }
                },
                None if status == 0 => status = NO_PICTURE,
                None => {}
            }
        }
        let mut st = self.st.lock();
        if st.tags.remove(&tag).is_none() {
            return self.too_late(&mut st, tag, status);
        }
        let clock = st.clock;
        st.delivered.insert(t.cursor, clock);
        if status == 0 {
            self.works(&mut st, t.decoder);
            self.healed(&mut st, t.sample, t.decoder)
        } else if t.thin && self.thin.as_ref().is_some_and(|x| x.failed()) && service::blame(status) == service::Blame::Data {
            // it may be what was left out: the same again with everything
            logi!("media", "{}: a decoder fails where pictures were left out ({}); from now on everything is decoded", self.t.path.display(), os_err(status));
            if t.output {
                st.flying.remove(&t.frame);
            }
            if !st.broken.contains(&t.cursor) {
                st.broken.push(t.cursor)
            }
            self.cv.notify_all();
            return;
        } else if self.t.info.codec == "mjpeg" && !self.software.swap(true, Relaxed) {
            logi!("media", "{}: the system's JPEG decoder rejects this stream; using ImageIO", self.t.path.display());
            st.flying.remove(&t.frame);
            self.cv.notify_all();
            return;
        } else {
            // what is known to be damaged, and what depends on it, fails whatever decoder has it
            if service::blame(status) != service::Blame::Data && self.verdict(&st, t.sample) != Verdict::Damaged {
                self.outage(&mut st, status);
                if !st.broken.contains(&t.cursor) {
                    st.broken.push(t.cursor)
                }
            }
            self.spoiled(&mut st, t.sample, t.leaf, t.cursor, t.decoder, status)
        }
        // a picture says nothing before everything that it may depend on was decoded, or not: errors can come after the pictures behind them
        st.early.push((t, made, status));
        let mut ready = vec![];
        let mut k = 0;
        while k < st.early.len() {
            let e = &st.early[k].0;
            let waits = !self.t.intra() && st.tags.values().any(|x| x.decoder == e.decoder && x.sample < e.sample && !x.leaf);
            if waits { k += 1 } else { ready.push(st.early.swap_remove(k)) }
        }
        ready.sort_unstable_by_key(|e| e.0.sample);
        let answers: Vec<_> = ready.into_iter().map(|(t, made, status)| self.settle(&mut st, t, made, status)).collect();
        self.note_interactive(&mut st);
        self.cv.notify_all();
        drop(st);
        for (waiters, answer) in answers.into_iter().flatten() {
            finish(waiters, answer)
        }
    }
}
impl Inner {
    /// Pictures may be left out.
    fn thins(&self) -> bool {
        self.thin.as_ref().is_some_and(Thin::on)
    }
    fn did(&self, w: &Work) {
        for (k, n) in [w.decoded, w.shown, w.bytes, w.decoders].into_iter().enumerate() {
            self.work[k].fetch_add(n, Relaxed);
            WORK[k].fetch_add(n, Relaxed);
        }
    }
    #[cfg(test)]
    fn done(&self) -> Work {
        Work::of(&self.work)
    }
    /// The answer to a sample whose cursor was given up meanwhile, for the failure of a sample behind it. The picture is decoded again by another
    /// one, but a decoder that had not failed yet did decode: that it says nothing of this would leave it open whether the data behind it is bad.
    fn too_late(&self, st: &mut State, tag: u64, status: i32) {
        let Some((decoder, sample)) = st.given_up.remove(&tag) else { return };
        if status == 0 && st.tainted.range((decoder, 0)..(decoder, sample)).next().is_none() {
            self.worked(st, decoder)
        }
    }
    /// What a decoded sample comes to: the picture, the picture with a mark, another one that stands in, nothing (it is decoded again).
    fn settle(&self, st: &mut State, t: Tag, made: Option<VideoFrame>, status: i32) -> Option<(Vec<Waiter>, wait::Answer)> {
        if t.output {
            st.flying.remove(&t.frame);
        }
        let verdict = self.verdict(st, t.sample);
        let answer = match (made, verdict) {
            // from a decoder that failed on something in front of it
            (Some(_), Verdict::Sound) if self.behind_failure(st, &t) => None,
            (Some(f), Verdict::Sound) => {
                st.troubles.stalls.remove(&t.frame);
                st.last_good = Some((t.frame, f.pb.clone()));
                Some(Arc::new(f))
            }
            (Some(mut f), Verdict::Damaged) => {
                f.concealed = true;
                Some(Arc::new(f))
            }
            (None, Verdict::Damaged) if t.output => self.stand_in(st, t.frame),
            // decoded again before anybody sees it
            _ => None,
        };
        let hopeless = t.output && answer.is_none() && verdict == Verdict::Damaged;
        if let Some(f) = &answer {
            self.frame_bytes.store(f.bytes(), Relaxed);
            cache().insert_as(self.id, t.frame, f.clone(), st.once(t.frame));
        }
        if t.output && verdict == Verdict::Damaged && !self.told.swap(true, Relaxed) {
            logw!(
                "media",
                "{}: frame {} is damaged ({}); a neighbour stands in for it, further places are in the damage list",
                self.t.path.display(),
                t.frame,
                match status {
                    0 => "it depends on data that cannot be decoded".into(),
                    NO_PICTURE => "the decoder returned no picture".into(),
                    s => os_err(s),
                }
            )
        }
        match answer {
            // requests for undecodable leading frames are completed by the next pick
            Some(f) => Some((take_req(st, t.frame), Ok(f))),
            None if hopeless => {
                let why = format!("frame {} of {} cannot be decoded", t.frame, self.t.path.display());
                Some((take_req(st, t.frame), Err(MediaError::new(Fault::Damaged, why))))
            }
            None => None,
        }
    }
}
fn take_req(st: &mut State, frame: i64) -> Vec<Waiter> {
    match st.reqs.iter().position(|r| r.frame == frame) {
        Some(k) => st.reqs.swap_remove(k).waiters,
        None => vec![],
    }
}
impl Inner {
    fn make(&self, pb: PixelBuffer, frame: i64) -> Result<VideoFrame> {
        let t = &self.t;
        let run = t.run_of(t.sample_of(frame));
        // (what the sensor saw becomes a picture of RGB, which the renderer develops no more)
        let pb = match self.processors.get(run).and_then(Option::as_ref) {
            Some(p) => p.process(&pb)?,
            None => pb,
        };
        t.runs[run].proto.frame(pb, frame, t.pts(frame), t.dur(frame))
    }
}

#[cfg(test)]
pub(super) use tests::ALONE;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::Ask;
    use std::process::Command;
    use std::sync::Weak;
    /// The tests make decoders misbehave for all of them.
    pub(in crate::imp) static ALONE: Mutex<()> = Mutex::new(());
    /// The watchdog in ms: longer than any load can take, but where it is what is tested.
    pub(super) static WATCH: AtomicU64 = AtomicU64::new(120_000);
    struct Watch;
    impl Watch {
        fn new(ms: u64) -> Watch {
            WATCH.store(ms, Relaxed);
            Watch
        }
    }
    impl Drop for Watch {
        fn drop(&mut self) {
            WATCH.store(120_000, Relaxed)
        }
    }
    /// Streams of two sizes (320 and 480 wide) that take turns, `frames` at two per second each, in MPEG-TS; None without ffmpeg.
    pub(super) fn turns(parts: usize, frames: usize, bf: &str) -> Option<std::path::PathBuf> {
        let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/media/fixtures");
        let d = std::env::var_os("PN_MEDIA_FIXTURES").map_or(d, Into::into);
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join(format!("turns-{parts}-{frames}-{bf}.ts"));
        let part = |size: &str| {
            let src = format!("testsrc2=size={size}:rate=2,trim=end_frame={frames}");
            let a = ["-v", "error", "-f", "lavfi", "-i", &src, "-threads", "4", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-g", "10"];
            let o = Command::new("ffmpeg").args(a).args(["-bf", bf, "-f", "mpegts", "-"]).output().ok()?;
            o.status.success().then_some(o.stdout)
        };
        if !p.exists() {
            let two = [part("320x180")?, part("480x270")?];
            let all: Vec<u8> = (0..parts).flat_map(|k| two[k % 2].clone()).collect();
            let tmp = d.join(format!("tmp{}-turns-{parts}-{frames}-{bf}.ts", std::process::id()));
            std::fs::write(&tmp, all).unwrap();
            std::fs::rename(tmp, &p).unwrap();
        }
        Some(p)
    }
    /// Sixty frames of ProRes; None without ffmpeg.
    pub(super) fn intra() -> Option<std::path::PathBuf> {
        let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/media/fixtures");
        let p = std::env::var_os("PN_MEDIA_FIXTURES").map_or(d, Into::into).join("wedge.mov");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let a = [
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x180:rate=25,trim=end_frame=60",
            "-threads",
            "4",
            "-c:v",
            "prores_ks",
        ];
        if !p.exists() && !Command::new("ffmpeg").args(a).arg(&p).status().is_ok_and(|s| s.success()) {
            pn_base::skips::missing("ffmpeg");
            return None;
        }
        Some(p)
    }
    pub(super) fn movie(id: u32, p: &Path) -> Arc<Movie> {
        Arc::new(Movie::new(id, VTrack::open(p, 0).unwrap(), OpenOptions::default()))
    }
    fn need_one(m: &Arc<Movie>, i: i64) -> Result<FrameRef> {
        let ask = Ask { limit: Duration::from_secs(300), ..Ask::default() };
        crate::need(&[(m.clone() as Arc<dyn VideoSource>, i)], &ask).pop().unwrap()
    }
    fn decoders(m: &Movie) -> (usize, usize) {
        (m.i.alive.0.load(Relaxed), m.i.alive.1.load(Relaxed))
    }
    /// What the process has, in MB.
    fn footprint() -> i64 {
        // SAFETY: plain data of this process; the call fills in the struct of the version it is asked for.
        unsafe {
            let mut r: libc::rusage_info_v4 = std::mem::zeroed();
            libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V4, (&raw mut r).cast());
            (r.ri_phys_footprint >> 20) as i64
        }
    }
    /// A file that changes its configuration two hundred times does not collect decoders, and every frame is there.
    #[test]
    fn a_file_that_changes_all_the_time() {
        let _alone = ALONE.lock();
        let Some(p) = turns(200, 6, "2") else { return pn_base::skips::missing("ffmpeg") };
        let m = movie(9003, &p);
        let inner = Arc::downgrade(&m.i);
        assert_eq!(m.frame_count(), 1200);
        let check = |i: i64| {
            let f = m.get(i).unwrap_or_else(|e| panic!("frame {i}: {e:#}"));
            assert_eq!((f.index, f.concealed, f.pb.width()), (i, false, [320, 480][i as usize / 6 % 2]), "frame {i}");
        };
        let mut size = vec![];
        for round in 0..4 {
            match round {
                0 | 1 => (0..1200).for_each(check),
                2 => (0..1200).rev().for_each(check),
                _ => (0..1200).for_each(|k| check(k * 541 % 1200)),
            }
            cache().clear();
            size.push(footprint());
            // those of the cursors, as ever, and those that end
            let (now, most) = decoders(&m);
            eprintln!("round {round}: {now} decoders, {most} at most, {} MB", size[round]);
            assert!(most <= MAX_CURSORS + ENDING, "{most} decoders");
            limited(&m);
        }
        assert!(m.i.ended.load(Relaxed) > 4 * 100, "{} changes", m.i.ended.load(Relaxed));
        assert!(size[3] - size[0] < 60, "{size:?} MB");
        assert!(m.damage().is_empty());
        drop(m);
        until("all of them end", || inner.strong_count() == 0);
    }
    /// The same when the decoders do not end: there are no more than that, whoever asks is told, and another file is not affected.
    #[test]
    fn changes_wait_for_decoders_that_do_not_end() {
        let _alone = ALONE.lock();
        let _w = Watch::new(1000);
        let (Some(p), Some(q)) = (turns(200, 6, "2"), turns(1, 60, "2")) else { return pn_base::skips::missing("ffmpeg") };
        let (m, other) = (movie(9004, &p), movie(9005, &q));
        let loose = Loose;
        vt::tests::hold(usize::MAX);
        let mut failed = 0;
        // in order: every part is a change
        for i in 0..60 {
            match m.get(i) {
                Ok(f) => assert_eq!((f.concealed, f.pb.width()), (false, [320, 480][i as usize / 6 % 2]), "frame {i}"),
                Err(e) => {
                    assert_eq!(MediaError::of(&e), Some(Fault::Unavailable), "frame {i}: {e:#}");
                    failed += 1
                }
            }
            // whatever becomes of that file
            let k = i * 7 % 60;
            assert!(!other.get(k).unwrap_or_else(|e| panic!("the other file, frame {k}: {e:#}")).concealed);
        }
        let (_, most) = decoders(&m);
        eprintln!("{failed} of 60 failed, {most} decoders at most");
        assert!(failed > 0 && most <= MAX_CURSORS + ENDING, "{failed} failed, {most} decoders");
        limited(&m);
        drop(loose);
        // and goes on as soon as they end
        until("it works again", || m.get(90).is_ok());
        for i in 0..1200 {
            let f = m.get(i).unwrap_or_else(|e| panic!("frame {i}: {e:#}"));
            assert_eq!((f.concealed, f.pb.width()), (false, [320, 480][i as usize / 6 % 2]), "frame {i}");
        }
    }
    /// The limit of one file, as the scheduler keeps it: a change of configuration never makes more than `ENDING` end, and none is opened while
    /// more than that do. Not "at most `ENDING` end at any moment": decoders are given back for other reasons as well, when nobody used them
    /// for a while, when they failed, when the file is closed, and all of those at once; on a busy machine that is seen.
    fn limited(m: &Movie) {
        let (passed, opened) = (m.i.ended_at.0.load(Relaxed), m.i.ended_at.1.load(Relaxed));
        assert!(passed <= ENDING && opened <= ENDING, "{passed} ended at a change, {opened} when one was opened");
    }
    /// None is opened while more than `ENDING` decoders of the file are ending, for whatever reason; the frame comes when they have ended.
    #[test]
    fn none_is_opened_while_too_many_end() {
        let _alone = ALONE.lock();
        let Some(p) = turns(1, 60, "2") else { return pn_base::skips::missing("ffmpeg") };
        cache().clear();
        let m = movie(9007, &p);
        m.i.ending.fetch_add(ENDING + 1, Relaxed);
        m.i.request(5, Priority::Interactive, Box::new(|_| {}));
        let there = || cache().contains(9007, 5);
        until("it waits, or is there", || there() || m.i.st.lock().reqs.iter().any(|r| r.barred.is_some()));
        assert!(!there() && m.i.alive.1.load(Relaxed) == 0, "opened although {} end", ENDING + 1);
        // it goes on when there is room for one more
        m.i.ending.fetch_sub(2, Relaxed);
        m.i.ended.fetch_add(2, Relaxed);
        m.i.cv.notify_all();
        until("the frame", there);
        m.i.ending.fetch_sub(ENDING - 1, Relaxed);
        limited(&m);
    }
    /// A hundred files of that kind at once.
    #[test]
    fn many_files_that_change_all_the_time() {
        let _alone = ALONE.lock();
        let Some(p) = turns(10, 6, "2") else { return pn_base::skips::missing("ffmpeg") };
        let all: Vec<Arc<Movie>> = (0..100).map(|k| movie(9100 + k, &p)).collect();
        let movies: Vec<Weak<Inner>> = all.iter().map(|m| Arc::downgrade(&m.i)).collect();
        let (stop, peak) = (AtomicBool::new(false), AtomicUsize::new(0));
        std::thread::scope(|sc| {
            sc.spawn(|| {
                while !stop.load(Relaxed) {
                    peak.fetch_max(exec::most().1, Relaxed);
                    std::thread::sleep(Duration::from_micros(100))
                }
            });
            for i in 0..60 {
                let list: Vec<(Arc<dyn VideoSource>, i64)> = all.iter().map(|m| (m.clone() as Arc<dyn VideoSource>, i)).collect();
                for (k, r) in crate::need(&list, &Ask { limit: Duration::from_secs(120), ..Ask::default() }).into_iter().enumerate() {
                    let f = r.unwrap_or_else(|e| panic!("file {k} frame {i}: {e:#}"));
                    assert_eq!((f.index, f.concealed, f.pb.width()), (i, false, [320, 480][i as usize / 6 % 2]), "file {k} frame {i}");
                }
            }
            stop.store(true, Relaxed);
        });
        let per = movies.iter().filter_map(Weak::upgrade).map(|i| i.alive.1.load(Relaxed)).max().unwrap_or(0);
        let (most, changes) = (exec::most().0, movies.iter().filter_map(Weak::upgrade).map(|i| i.ended.load(Relaxed)).sum::<usize>());
        eprintln!("{changes} changes: {} end at once at most, {most} when asked, {per} decoders of one file", peak.load(Relaxed));
        assert!(changes > 500 && most <= exec::ENDING, "{changes} changes, {most} end");
        assert!(per <= MAX_CURSORS + ENDING, "{per}");
        drop(all);
        until("all of them end", || movies.iter().all(|w| w.strong_count() == 0));
    }
    pub(super) fn until(what: &str, f: impl Fn() -> bool) {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed() < Duration::from_secs(300), "{what}");
            std::thread::sleep(Duration::from_millis(5))
        }
    }
    struct Loose;
    impl Drop for Loose {
        fn drop(&mut self) {
            vt::tests::hold(0);
            vt::tests::WEDGED.store(false, Relaxed);
        }
    }
    /// The configuration of the codec changes inside a file and the decoder before that does not come to an end: the frames after it are there
    /// all the same, and so are those that it has and never gives back.
    #[test]
    fn a_decoder_that_does_not_end() {
        let _alone = ALONE.lock();
        let _w = Watch::new(1000);
        let Some(p) = turns(2, 50, "0") else { return pn_base::skips::missing("ffmpeg") };
        let m = movie(9002, &p);
        let inner = Arc::downgrade(&m.i);
        let s: Arc<dyn VideoSource> = m;
        let width = &|i: i64| {
            let ask = Ask { limit: Duration::from_secs(30), ..Ask::default() };
            let f = crate::need(&[(s.clone(), i)], &ask).pop().unwrap().unwrap_or_else(|e| panic!("frame {i}: {e:#}"));
            (f.concealed, f.pb.width())
        };
        assert_eq!(s.frame_count(), 100);
        // the decoder of the first part stands in front of the change; never two frames in a row, that would be playback
        for i in [40, 42, 44, 46] {
            assert_eq!(width(i), (false, 320), "frame {i}");
        }
        let loose = Loose;
        vt::tests::hold(1);
        std::thread::scope(|sc| {
            // it takes the last frames of the part and keeps them
            vt::tests::WEDGED.store(true, Relaxed);
            let late = sc.spawn(move || width(49));
            until("the last frame is with the decoder", || {
                let i = inner.upgrade().unwrap();
                let st = i.st.lock();
                st.tags.values().any(|t| t.frame == 49)
            });
            vt::tests::WEDGED.store(false, Relaxed);
            for i in [52, 70, 99] {
                assert_eq!(width(i), (false, 480), "frame {i}");
            }
            assert_eq!(late.join().unwrap(), (false, 320));
        });
        // closed meanwhile: what waits for its end keeps nothing open
        drop(s);
        let t = Instant::now();
        while inner.strong_count() > 0 {
            assert!(t.elapsed() < Duration::from_secs(30), "a decoder that does not end keeps its source");
            std::thread::sleep(Duration::from_millis(5));
        }
        drop(loose);
    }
    /// Nine angles that are read beside a programme take nothing from a render, and keep their place behind it.
    #[test]
    fn only_what_is_read_beside_a_programme_is_kept_short() {
        for n in [1, 2, 4, 9, 64] {
            let behind = || (8 / n as usize).clamp(2, 3);
            assert_eq!(window_cap(true, false, true, false, behind), 3, "a render while somebody watches");
            assert_eq!(window_cap(true, false, false, false, behind), 12, "a render alone");
            assert_eq!(window_cap(false, false, true, false, behind), 12, "what plays");
            assert!((2..=3).contains(&window_cap(true, true, true, false, behind)));
            assert_eq!(window_cap(true, true, false, false, behind), 12, "nobody watches");
        }
    }
    /// M-3: time that the process does not get (stopped, asleep, starved) is not held against a decoder.
    #[test]
    fn lost_time_does_not_count() {
        let _alone = ALONE.lock();
        let _w = Watch::new(2000);
        let Some(p) = intra() else { return };
        let m = movie(9006, &p);
        m.get(0).unwrap();
        let loose = Loose;
        vt::tests::WEDGED.store(true, Relaxed);
        std::thread::scope(|sc| {
            let late = sc.spawn(|| need_one(&m, 20));
            until("the decoder has it", || m.i.st.lock().tags.values().any(|t| t.frame == 20));
            let (tag, cursor) = m.i.st.lock().tags.iter().map(|(k, t)| (*k, t.cursor)).next().unwrap();
            {
                // nothing of this source moves
                let st = m.i.st.lock();
                let t = Instant::now();
                while t.elapsed() < Duration::from_secs(5) {
                    std::thread::sleep(Duration::from_millis(50))
                }
                drop(st);
            }
            let clock = m.i.st.lock().clock;
            until("a round", || m.i.st.lock().clock > clock);
            assert!(m.i.st.lock().tags.get(&tag).is_some_and(|t| t.cursor == cursor), "given up for time that was not there");
            // what the decoder kept it never gives back: it is given up for the time that there is
            vt::tests::WEDGED.store(false, Relaxed);
            assert_eq!(late.join().unwrap().unwrap().index, 20);
        });
        drop(loose);
    }
    /// A decoder that takes frames and never gives them back: an error after two attempts, the deadline and the stop flag before that, and the
    /// source works again when the decoder does.
    #[test]
    fn a_decoder_that_does_not_answer() {
        let _alone = ALONE.lock();
        let _w = Watch::new(1000);
        let Some(p) = intra() else { return };
        let m = Arc::new(Movie::new(9001, VTrack::open(&p, 0).unwrap(), OpenOptions::default()));
        let inner = Arc::downgrade(&m.i);
        let s: Arc<dyn VideoSource> = m;
        s.get(0).unwrap();
        let wedge = |on: bool| vt::tests::WEDGED.store(on, Relaxed);
        let need = |i: i64, ask: Ask| crate::need(&[(s.clone(), i)], &ask).pop().unwrap();
        let fault = |r: Result<FrameRef>| MediaError::of(&r.err().unwrap());
        wedge(true);
        let t = Instant::now();
        let clock = || inner.upgrade().unwrap().st.lock().clock;
        let before = clock();
        assert_eq!(fault(need(10, Ask { limit: Duration::from_millis(200), ..Ask::default() })), Some(Fault::Late));
        let stop = || t.elapsed() > Duration::from_millis(400);
        assert_eq!(fault(need(11, Ask { stop: Some(&stop), ..Ask::default() })), Some(Fault::Cancelled));
        assert!(clock() - before < Duration::from_secs(1), "before the watchdog");
        // after two attempts of one second each
        let before = clock();
        assert_eq!(fault(need(20, Ask::default())), Some(Fault::Unavailable));
        assert!(clock() - before < Duration::from_secs(8), "{:?}", clock() - before);
        wedge(false);
        assert_eq!(need(20, Ask::default()).unwrap().index, 20);
        assert!(!s.get(21).unwrap().concealed);
        // closed while the codec has frames that never come back: nothing of the source stays, above all not the open file
        wedge(true);
        assert!(need(40, Ask { limit: Duration::from_millis(200), ..Ask::default() }).is_err());
        drop(s);
        let t = Instant::now();
        while inner.strong_count() > 0 {
            assert!(t.elapsed() < Duration::from_secs(30), "a stuck decoder keeps its source");
            std::thread::sleep(Duration::from_millis(5));
        }
        wedge(false);
    }
}
