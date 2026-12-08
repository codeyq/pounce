//! Recording the screen, windows, cameras, microphones and the sound of the system at once (hw-screen-capture). Every source gets a file of its own; what they
//! have in common is the host time: pictures are taken into frames by when they were there, sound is placed to the sample by when it was heard. So they fit
//! together on a timeline, however late each of them came.
use crate::sound::Sound;
use parking_lot::Mutex;
use pn_audio::device::host_time_ns;
use pn_audio::record::{Fake, Recorded, Recorder, Source};
use pn_base::{AnyError, Context, FrameRate, Id, Result, Time, anyhow, bail, ensure, logw, output, sys};
use pn_media::capture::{OnPicture, OnSound, Picture, Seen};
use pn_media::{AudioCodec, PixelBuffer, VideoCodec, WriterSettings};
use pn_model::edit::{PlaceMode, SourceSpec, place};
use pn_model::*;
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::time::{Duration, Instant};

/// Facts that a recording carries in its metadata: which were made together, and how many seconds after the first one it begins.
pub const GROUP: &str = "capture.group";
pub const BEGINS: &str = "capture.begins";
pub const SOURCE: &str = "capture.source";
/// Rates at which a picture is never farther than 20 ms from when it was there.
pub const RATES: [(i32, i32); 6] = [(25, 1), (30000, 1001), (30, 1), (50, 1), (60000, 1001), (60, 1)];
/// How long a frame waits for a picture that is on its way.
const LAG: Duration = Duration::from_millis(600);
/// Pictures that wait to be encoded.
const MOST: usize = 180;

/// A screen or camera that is none: somebody pushes its pictures.
pub struct FakeEye {
    pub seen: Seen,
    on: Mutex<Option<OnPicture>>,
}
impl FakeEye {
    pub fn new(id: &str, width: u32, height: u32) -> Arc<FakeEye> {
        Arc::new(FakeEye { seen: Seen { id: id.into(), name: format!("Fake {id}"), width, height, ..Default::default() }, on: Mutex::new(None) })
    }
    /// A capture stick that is none: these sizes, each with these rates.
    pub fn stick(id: &str, formats: Vec<pn_media::capture::Format>) -> Arc<FakeEye> {
        let (width, height) = formats.first().map_or((0, 0), |f| (f.width, f.height));
        Arc::new(FakeEye { seen: Seen { id: id.into(), name: format!("Fake {id}"), width, height, external: true, formats, ..Default::default() }, on: Mutex::new(None) })
    }
    pub fn push(&self, pixels: &PixelBuffer, host: u64) {
        let f = self.on.lock().clone();
        if let Some(f) = f {
            f(Picture { host, pixels: pixels.clone(), timecode: None })
        }
    }
    /// Somebody looks.
    pub fn open(&self) -> bool {
        self.on.lock().is_some()
    }
    pub(crate) fn attach(&self, on: OnPicture) {
        *self.on.lock() = Some(on)
    }
    pub(crate) fn close(&self) {
        *self.on.lock() = None
    }
}
/// What there is instead of the sources of this Mac.
#[derive(Clone, Default)]
pub struct Fakes {
    pub eyes: Vec<Arc<FakeEye>>,
    pub microphone: Option<Arc<Fake>>,
    pub system: Option<Arc<Fake>>,
}
#[derive(Clone)]
pub struct Plan {
    /// "display:1", "window:12", "camera:…".
    pub pictures: Vec<String>,
    /// "" = the system's default; a device by its identifier. None: no microphone.
    pub microphone: Option<String>,
    /// The sound of the system.
    pub system: bool,
    pub rate: FrameRate,
    pub codec: VideoCodec,
    pub dir: PathBuf,
    pub name: String,
    /// Where on a timeline it goes; None: into the bin alone.
    pub at: Option<(Id, Time)>,
    /// Of cameras and capture sticks: the size that they give (`Seen::formats`); None: as they are set.
    pub format: Option<(u32, u32)>,
    /// Time code of the first frame, in frames; None: the time of day.
    pub timecode: Option<i64>,
    /// Of a capture card: the first frame of its time code that is recorded and the first that is not any more, and how long the first is waited for. The file has each of them.
    pub gate: Option<(i64, i64, Duration)>,
    /// What the tape is called that it comes from.
    pub reel: String,
    /// The time code is counted as drop frame (29.97, 59.94). The time of day always is where the rate has it: so it keeps to the clock.
    pub drop_frame: bool,
    /// The film that it is for (`Document::opened`); None: the one that is open.
    pub opened: Option<u64>,
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Idle,
    Starting,
    Recording,
    Finishing,
}
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct One {
    pub source: String,
    pub frames: u64,
    /// Frames that show the picture before again because none came, and pictures that were lost because the encoder could not keep up.
    pub repeated: u64,
    pub lost: u64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error: String,
}
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Made {
    pub source: String,
    pub path: String,
    pub media: Id,
    pub clip: Id,
    /// Seconds after the beginning of the recording.
    pub begins: f64,
    pub seconds: f64,
}
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Status {
    pub phase: Phase,
    pub seconds: f64,
    pub sources: Vec<One>,
    /// What came of the last one.
    pub made: Vec<Made>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error: String,
    /// What of it was not kept, and why, while the rest was.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lost: Vec<String>,
}
#[derive(Default)]
struct Shared {
    status: Mutex<Status>,
    stop: AtomicBool,
    cancel: AtomicBool,
    /// Host time at which it begins and ends, ns; 0: not yet.
    begins: AtomicU64,
    ends: AtomicU64,
}
pub struct Capture {
    doc: Arc<Document>,
    sound: Arc<Sound>,
    sh: Arc<Shared>,
    run: Mutex<Option<std::thread::JoinHandle<()>>>,
    fakes: Mutex<Option<Fakes>>,
    told: Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>,
}
/// Pictures of one source, as they come.
#[derive(Default)]
struct Queue {
    v: Mutex<VecDeque<Picture>>,
    lost: AtomicU64,
}
impl Queue {
    fn put(&self, p: Picture) {
        let mut v = self.v.lock();
        // (in the order in which they were there)
        if v.back().is_some_and(|b| b.host >= p.host) {
            return;
        }
        if v.len() >= MOST {
            v.pop_front();
            self.lost.fetch_add(1, AcqRel);
        }
        v.push_back(p)
    }
}
enum Eye {
    Real(pn_media::capture::Stream),
    Fake(Arc<FakeEye>),
    Card(pn_media::card::Listening),
}
impl Eye {
    fn ended(&self) -> Option<String> {
        match self {
            Eye::Real(s) => s.ended(),
            Eye::Fake(_) => None,
            Eye::Card(c) => c.card().ended(),
        }
    }
}
impl Drop for Eye {
    fn drop(&mut self) {
        if let Eye::Fake(f) = self {
            *f.on.lock() = None
        }
    }
}
impl Capture {
    pub fn new(doc: Arc<Document>, sound: Arc<Sound>) -> Capture {
        Capture { doc, sound, sh: Arc::default(), run: Mutex::new(None), fakes: Mutex::new(None), told: Arc::default() }
    }
    /// Tests: recordings come from here and never from this Mac.
    pub fn set_fakes(&self, f: Option<Fakes>) {
        *self.fakes.lock() = f
    }
    pub fn fakes(&self) -> Option<Fakes> {
        self.fakes.lock().clone()
    }
    /// Called when its state is another.
    pub fn on_change(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.told.lock() = Some(Arc::new(f))
    }
    /// Nothing of this Mac is recorded here.
    pub fn silent(&self) -> bool {
        self.fakes.lock().is_none() && self.sound.is_silent()
    }
    pub fn status(&self) -> Status {
        let mut s = self.sh.status.lock().clone();
        let b = self.sh.begins.load(Acquire);
        if s.phase == Phase::Recording && b > 0 {
            s.seconds = host_time_ns().saturating_sub(b) as f64 * 1e-9
        }
        s
    }
    pub fn busy(&self) -> bool {
        self.sh.status.lock().phase != Phase::Idle
    }
    pub fn start(&self, plan: Plan) -> Result<()> {
        ensure!(!self.busy(), "something is being recorded already");
        if let Some(t) = self.run.lock().take() {
            let _ = t.join();
        }
        ensure!(!plan.pictures.is_empty() || plan.microphone.is_some() || plan.system, "nothing is chosen to be recorded");
        ensure!(plan.pictures.len() <= 4, "up to four screens, windows and cameras at once");
        // (a camera gives pictures at its rate, which is that of the file: films and television have theirs. A screen is looked at as often as the rate)
        let cameras = !plan.pictures.is_empty() && plan.pictures.iter().all(|p| p.starts_with("camera:"));
        let rates: &[(i32, i32)] = if cameras { &pn_media::capture::RATES } else { &RATES };
        ensure!(rates.iter().any(|r| FrameRate::new(r.0, r.1) == plan.rate), "it is recorded at {} frames per second", rates.iter().map(|r| FrameRate::new(r.0, r.1).to_string()).collect::<Vec<_>>().join(", "));
        ensure!(plan.format.is_none() || cameras, "a size is that of cameras and capture sticks alone");
        ensure!(plan.timecode.is_none_or(|t| t >= 0 && t < plan.rate.to_frame(Time::SECOND * 86_400)), "time code of the first frame: within a day");
        for (i, x) in plan.pictures.iter().enumerate() {
            ensure!(!plan.pictures[..i].contains(x), "{x} is recorded only once")
        }
        let (opened, p) = self.doc.here();
        ensure!(plan.opened.is_none_or(|o| o == opened), "another film was opened: what is recorded is not for that one");
        if let Some((seq, at)) = plan.at {
            let s = p.seq(seq).context("no such timeline")?;
            ensure!(at >= Time::ZERO, "the place on '{}' is before its beginning", s.name)
        }
        ensure!(!self.silent(), "recording is off here: devices are not used (POUNCE_AUDIO=null)");
        pn_base::ground::folder(&plan.dir)?;
        for a in [&self.sh.begins, &self.sh.ends] {
            a.store(0, Release)
        }
        self.sh.stop.store(false, Release);
        self.sh.cancel.store(false, Release);
        *self.sh.status.lock() = Status { phase: Phase::Starting, ..Default::default() };
        let (doc, sound, sh, fakes, told) = (self.doc.clone(), self.sound.clone(), self.sh.clone(), self.fakes.lock().clone(), self.told.clone());
        let tell = move || {
            let f = told.lock().clone();
            if let Some(f) = f {
                f()
            }
        };
        tell();
        let t = sys::spawn("pounce.capture", sys::Qos::UserInitiated, move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| roll(&plan, opened, &doc, &sound, &sh, fakes.as_ref(), &tell))).unwrap_or_else(|_| Err(anyhow!("internal error while recording (see log)")));
            let mut s = sh.status.lock();
            match r {
                Ok(m) => s.made = m,
                Err(e) => {
                    logw!("capture", "{e:#}");
                    s.error = format!("{e:#}")
                }
            }
            s.phase = Phase::Idle;
            drop(s);
            tell()
        });
        *self.run.lock() = Some(t);
        Ok(())
    }
    /// Ends it, as `stop` does, and waits for nothing.
    pub fn let_go(&self) {
        self.sh.stop.store(true, Release)
    }
    /// Ends it, and waits until the files are in the project.
    pub fn stop(&self) -> Result<Vec<Made>> {
        self.end(false)
    }
    /// Ends it; nothing of it is kept.
    pub fn cancel(&self) -> Result<()> {
        self.end(true).map(drop)
    }
    fn end(&self, cancel: bool) -> Result<Vec<Made>> {
        self.sh.cancel.store(cancel, Release);
        self.sh.stop.store(true, Release);
        if let Some(t) = self.run.lock().take() {
            let _ = t.join();
        }
        let s = self.sh.status.lock();
        // (what ended by itself is kept, and `status` says why it did)
        ensure!(s.error.is_empty() || !s.made.is_empty(), "{}", s.error);
        Ok(s.made.clone())
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        self.sh.stop.store(true, Release);
        if let Some(t) = self.run.get_mut().take() {
            let _ = t.join();
        }
    }
}
fn free_name(dir: &Path, name: &str, what: &str, ext: &str, chosen: &mut Vec<PathBuf>) -> PathBuf {
    let clean = |s: &str| s.chars().map(|c| if matches!(c, '/' | ':' | '\\') || c.is_control() { '-' } else { c }).collect::<String>().trim().to_string();
    let base = match clean(name) {
        n if n.is_empty() => "Recording".to_string(),
        n => n,
    };
    let what = clean(what);
    // (those of this recording are not all there yet)
    let p = (1..).map(|n| dir.join(format!("{base} {n:02} {what}.{ext}"))).find(|p| std::fs::symlink_metadata(p).is_err() && !chosen.contains(p)).unwrap_or_else(|| dir.join(format!("{base}.{ext}")));
    chosen.push(p.clone());
    p
}
fn kind(id: &str) -> &'static str {
    match id.split(':').next().unwrap_or("") {
        "camera" => "Camera",
        "window" => "Window",
        _ => "Screen",
    }
}
/// How many frames are in a file, and what ended it, where nobody did.
type Wrote = (i64, Option<AnyError>);
/// One source of pictures and what is made of it.
struct Writing {
    id: String,
    path: PathBuf,
    q: Arc<Queue>,
    thread: Option<(std::thread::JoinHandle<()>, Arc<Mutex<Option<Result<Wrote>>>>)>,
    eye: Option<Eye>,
    /// The name that the file got.
    made: Arc<Mutex<PathBuf>>,
}
/// Files that got a name; what is not kept goes, however it ended: these files, whatever has the names that were planned for them.
#[derive(Default)]
struct Began(Vec<Arc<Mutex<PathBuf>>>, bool);
impl Drop for Began {
    fn drop(&mut self) {
        if !self.1 {
            self.0.iter().for_each(|f| _ = output::unmake(&f.lock()))
        }
    }
}
/// Sound is in its file from the beginning: a new one under the first free name, also when another process takes one in the same moment.
fn sound_file(r: &mut Recorder, plan: &Plan, what: &str, names: &mut Vec<PathBuf>) -> Result<PathBuf> {
    for _ in 0..1000 {
        let p = free_name(&plan.dir, &plan.name, what, "wav", names);
        match r.start(&p) {
            Err(e) if crate::takes::is_taken(&e) => {}
            r => return r.map(|_| p),
        }
    }
    bail!("no free file name")
}
fn roll(plan: &Plan, opened: u64, doc: &Arc<Document>, sound: &Arc<Sound>, sh: &Arc<Shared>, fakes: Option<&Fakes>, tell: &dyn Fn()) -> Result<Vec<Made>> {
    let listen = || Arc::new(pn_audio::listen::Listen::default());
    // (declared first: whatever writes into them has ended when they go)
    let mut files = Began::default();
    let mut names = vec![];
    // sound first: it waits for nobody
    let mut heard: Vec<(String, Recorder, PathBuf)> = vec![];
    let mut system: Option<Arc<Fake>> = None;
    if let Some(uid) = &plan.microphone {
        let src = match fakes {
            Some(f) => Source::Fake(f.microphone.clone().context("there is no microphone")?),
            None if uid.is_empty() => Source::Default,
            None => Source::Uid(uid.clone()),
        };
        let mut r = Recorder::open(&src, listen())?;
        r.by_host = true;
        let path = sound_file(&mut r, plan, "Microphone", &mut names)?;
        files.0.push(Arc::new(Mutex::new(path.clone())));
        heard.push(("microphone".into(), r, path))
    }
    if plan.system {
        let f = match fakes {
            Some(f) => f.system.clone().context("the sound of the system is not there")?,
            None => Fake::new(2, 48000.0),
        };
        let mut r = Recorder::open(&Source::Fake(f.clone()), listen())?;
        r.by_host = true;
        let path = sound_file(&mut r, plan, "System", &mut names)?;
        files.0.push(Arc::new(Mutex::new(path.clone())));
        heard.push(("system".into(), r, path));
        system = Some(f)
    }
    let _ = sound;
    let onto: Option<OnSound> = system.clone().filter(|_| fakes.is_none()).map(|f| Arc::new(move |x: &[f32], host: u64| f.push(x, host)) as OnSound);
    // a screen that nobody looks at carries the sound of the system when no screen is recorded
    let mut pictures: Vec<(String, bool)> = plan.pictures.iter().map(|p| (p.clone(), true)).collect();
    if onto.is_some() && !plan.pictures.iter().any(|p| !p.starts_with("camera:")) {
        let d = pn_media::capture::displays().into_iter().find(|d| d.main).context("there is no display whose sound could be recorded")?;
        pictures.push((d.id, false))
    }
    let mut onto = onto;
    let mut eyes: Vec<Writing> = vec![];
    // the moment of the first frame of a gate, and whether its last one is past
    let gated: Arc<(AtomicU64, AtomicBool)> = Arc::default();
    for (id, wanted) in pictures {
        let q = Arc::new(Queue::default());
        let q2 = q.clone();
        let (gate, gated2) = (plan.gate, gated.clone());
        let dur = plan.rate.frame_dur().secs() * 1e9;
        // the system has few buffers of its own and stops while they are held: a picture is copied as it comes
        let on: OnPicture = Arc::new(move |p| {
            if wanted {
                // of a tape: the frames that were asked for, each at its place, whatever the clocks of the card and of this Mac say
                let mut host = p.host;
                if let Some((from, to, _)) = gate {
                    let Some(t) = p.timecode.filter(|t| *t >= from) else { return };
                    if t >= to {
                        return gated2.1.store(true, Release);
                    }
                    let first = match gated2.0.load(Acquire) {
                        0 => {
                            let f = host.saturating_sub(((t - from) as f64 * dur) as u64).max(1);
                            gated2.0.store(f, Release);
                            f
                        }
                        f => f,
                    };
                    host = first + ((t - from) as f64 * dur).round() as u64
                }
                match own(&p.pixels) {
                    Ok(pixels) => q2.put(Picture { host, pixels, timecode: p.timecode }),
                    Err(e) => {
                        q2.lost.fetch_add(1, AcqRel);
                        logw!("capture", "{e:#}")
                    }
                }
            }
        });
        let eye = match fakes {
            _ if id.starts_with(pn_media::card::PREFIX) => Eye::Card(pn_media::card::open(&id, plan.format.map(|(w, h)| (w, h, plan.rate.fps())))?.listen(on)),
            Some(f) => {
                let e = f.eyes.iter().find(|e| e.seen.id == id).with_context(|| format!("{id} is not there"))?.clone();
                *e.on.lock() = Some(on);
                Eye::Fake(e)
            }
            None if id.starts_with("camera:") => Eye::Real(pn_media::capture::camera_as(&id, on, plan.format.map(|(w, h)| (w, h, plan.rate.fps())))?),
            None => Eye::Real(pn_media::capture::screen(&id, plan.rate.fps(), on, onto.take())?),
        };
        let path = if wanted { free_name(&plan.dir, &plan.name, kind(&id), if plan.codec == VideoCodec::Av1 { "mp4" } else { "mov" }, &mut names) } else { PathBuf::new() };
        eyes.push(Writing { id, path, q, thread: None, eye: Some(eye), made: Arc::default() })
    }
    // it begins when all of them are there
    let end = Instant::now() + plan.gate.map_or(Duration::from_secs(8), |g| g.2);
    let there = |eyes: &[Writing]| eyes.iter().filter(|e| !e.path.as_os_str().is_empty()).all(|e| !e.q.v.lock().is_empty());
    while !there(&eyes) && !sh.stop.load(Acquire) {
        if let Some((id, why)) = eyes.iter().find_map(|e| e.eye.as_ref()?.ended().map(|w| (e.id.clone(), w))) {
            bail!("{id}: {why}")
        }
        if Instant::now() > end {
            let late: Vec<String> = eyes.iter().filter(|e| !e.path.as_os_str().is_empty() && e.q.v.lock().is_empty()).map(|e| e.id.clone()).collect();
            bail!("no picture came from {}", late.join(", "))
        }
        std::thread::sleep(Duration::from_millis(5))
    }
    let t0 = plan.gate.map_or(0, |_| gated.0.load(Acquire));
    let t0 = if t0 > 0 { t0 } else { host_time_ns() };
    sh.begins.store(t0, Release);
    {
        let mut s = sh.status.lock();
        s.phase = Phase::Recording;
        s.sources = eyes.iter().filter(|e| !e.path.as_os_str().is_empty()).map(|e| One { source: e.id.clone(), ..Default::default() }).collect()
    }
    tell();
    for (i, e) in eyes.iter_mut().filter(|e| !e.path.as_os_str().is_empty()).enumerate() {
        // (the name that it gets when it is whole)
        let made: Arc<Mutex<PathBuf>> = Arc::default();
        files.0.push(made.clone());
        let (q, sh, path, rate, codec, tc) = (e.q.clone(), sh.clone(), e.path.clone(), plan.rate, plan.codec, (plan.timecode, plan.drop_frame));
        let out: Arc<Mutex<Option<Result<Wrote>>>> = Arc::default();
        e.made = made.clone();
        let o2 = out.clone();
        let t = sys::spawn("pounce.capture.write", sys::Qos::UserInitiated, move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| write(&q, &sh, i, &path, rate, codec, tc, t0, &made))).unwrap_or_else(|_| Err(anyhow!("internal error while recording (see log)")));
            *o2.lock() = Some(r)
        });
        e.thread = Some((t, out))
    }
    let mut gone = vec![];
    while !sh.stop.load(Acquire) && !gated.1.load(Acquire) {
        std::thread::sleep(Duration::from_millis(5));
        for e in &eyes {
            if let Some(why) = e.eye.as_ref().and_then(Eye::ended) {
                // one that went away ends all of them: what there is is kept
                logw!("capture", "{}: {why}", e.id);
                gone.push(format!("{}: {why}", e.id));
                sh.status.lock().sources.iter_mut().filter(|s| s.source == e.id).for_each(|s| s.error = why.clone());
                sh.stop.store(true, Release)
            }
            if e.thread.as_ref().is_some_and(|t| t.0.is_finished()) {
                sh.stop.store(true, Release)
            }
        }
        for h in heard.iter().filter(|h| !h.1.alive() || h.1.broke()) {
            if !h.1.alive() {
                gone.push(format!("{}: the device went away", h.0))
            }
            sh.stop.store(true, Release)
        }
    }
    let t1 = match plan.gate {
        // (half a frame before the first that is not wanted)
        Some((from, to, _)) if gated.1.load(Acquire) => t0 + (((to - from) as f64 - 0.5) * plan.rate.frame_dur().secs() * 1e9) as u64,
        _ => host_time_ns(),
    };
    sh.ends.store(t1, Release);
    sh.status.lock().phase = Phase::Finishing;
    tell();
    // what was on its way when it ended
    std::thread::sleep(Duration::from_millis(60));
    let sounds: Vec<(String, PathBuf, Result<Recorded>)> = heard.iter_mut().map(|(n, r, p)| (n.clone(), p.clone(), r.stop())).collect();
    drop(heard);
    let mut frames: Vec<(String, PathBuf, Result<Wrote>)> = vec![];
    for e in eyes.iter_mut() {
        if let Some(t) = e.thread.take() {
            let _ = t.0.join();
            let r = t.1.lock().take().unwrap_or_else(|| Err(anyhow!("internal error while recording (see log)")));
            frames.push((e.id.clone(), e.made.lock().clone(), r));
        }
        e.eye = None
    }
    if sh.cancel.load(Acquire) {
        return Ok(vec![]);
    }
    files.1 = true;
    keep(plan, opened, doc, sh, (t0, t1), sounds, frames, gone)
}
/// Frames at a constant rate: each shows what was there at its time, to half a frame. A picture that does not come is shown again.
#[allow(clippy::too_many_arguments)]
fn write(q: &Queue, sh: &Shared, i: usize, path: &Path, rate: FrameRate, codec: VideoCodec, tc: (Option<i64>, bool), t0: u64, made: &Mutex<PathBuf>) -> Result<Wrote> {
    let first = q.v.lock().front().cloned().context("no picture")?;
    let (w, h) = (first.pixels.width() & !1, first.pixels.height() & !1);
    let (start, drop_frame) = match tc {
        (Some(t), drop) => (Some(t), drop),
        (None, _) => (time_of_day().and_then(|s| clock(rate, s)), rate.has_drop_frame()),
    };
    let set = WriterSettings {
        codec,
        width: w,
        height: h,
        rate,
        bitrate: 0,
        quality: 0.75,
        gop_secs: 1.0,
        primaries: 1,
        transfer: 1,
        matrix: 1,
        full_range: false,
        audio: AudioCodec::None,
        faststart: false,
        start_timecode: start,
        drop_frame,
        keeps: true,
        ..Default::default()
    };
    let mut m = pn_media::create_writer(path, &set)?;
    let mut now = first.pixels.clone();
    // one that was handed to the encoder is not handed to it again: it may still be reading it
    let mut used = true;
    let mut have = false;
    let half = rate.frame_dur().secs() * 0.5;
    let mut n = 0i64;
    let mut repeated = 0u64;
    // (a picture came for this frame, and it is still waited for)
    let mut waiting = false;
    let mut broke = None;
    let host = |t: f64| t0 as f64 + t * 1e9;
    loop {
        let at = rate.from_frame(n).secs();
        let until = host(at + half);
        // what was there by then
        let mut fresh = false;
        let mut beyond = false;
        {
            let mut v = q.v.lock();
            while v.front().is_some_and(|p| p.host as f64 <= until) {
                if let Some(p) = v.pop_front() {
                    now = p.pixels;
                    (fresh, have, used) = (true, true, false)
                }
            }
            beyond |= !v.is_empty();
        }
        let ended = sh.ends.load(Acquire);
        if ended > 0 && host(at) >= ended as f64 {
            break;
        }
        // one that belongs here may still be on its way: until a later one is there, nobody knows
        let late = host_time_ns() as f64 >= until + LAG.as_nanos() as f64;
        if !beyond && !late && !(ended > 0 && host_time_ns() > ended + LAG.as_nanos() as u64) {
            waiting |= fresh;
            std::thread::sleep(Duration::from_millis(2));
            continue;
        }
        let fresh = fresh | std::mem::take(&mut waiting);
        repeated += (!fresh && have) as u64;
        // a window that became another size is fitted into the frame it began with
        // it ends here (the disk is full, the encoder gave up), and what there is is kept
        if let Err(e) = fitted(&now, w, h, m.as_ref(), used).and_then(|pb| m.append_video(n, pb)) {
            broke = Some(e);
            break;
        }
        used = true;
        n += 1;
        if n % 8 == 0 {
            let mut s = sh.status.lock();
            if let Some(x) = s.sources.get_mut(i) {
                (x.frames, x.repeated, x.lost) = (n as u64, repeated, q.lost.load(Relaxed))
            }
        }
    }
    if n == 0 {
        m.cancel();
        return Err(broke.unwrap_or_else(|| anyhow!("the recording ended before it had a frame")));
    }
    // (where nothing could be kept, what ended it is why)
    let (at, why) = match m.finish_kept() {
        Ok(x) => x,
        Err(e) => return Err(broke.unwrap_or(e)),
    };
    *made.lock() = at;
    let mut s = sh.status.lock();
    if let Some(x) = s.sources.get_mut(i) {
        (x.frames, x.repeated, x.lost) = (n as u64, repeated, q.lost.load(Relaxed))
    }
    Ok((n, broke.or(why)))
}
/// The frame whose time code is the time of day `s` (seconds since midnight): counted as drop frame where the rate has it, which keeps to the clock
/// (SMPTE ST 12-1: at 29.97 two labels of every minute but each tenth are left out); elsewhere the labels of whole seconds are those of the clock.
pub fn clock(rate: FrameRate, s: f64) -> Option<i64> {
    let (n, secs) = (rate.nominal().max(1), s.max(0.0));
    let whole = secs.floor() as i64;
    let ff = (((secs - whole as f64) * n as f64).floor() as i64).min(n - 1);
    let label = format!("{:02}:{:02}:{:02}{}{ff:02}", whole / 3600 % 24, whole / 60 % 60, whole % 60, if rate.has_drop_frame() { ';' } else { ':' });
    rate.parse_timecode(&label).map(|x| x.0)
}
/// Seconds since midnight with their fraction, for the timecode of what is recorded: the frame of the moment, not the first one of its second.
fn time_of_day() -> Option<f64> {
    let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?;
    let t = sys::local_time(d.as_secs() as i64);
    let n: Vec<f64> = t.get(11..19)?.split(':').filter_map(|x| x.parse().ok()).collect();
    (n.len() == 3).then(|| n[0] * 3600.0 + n[1] * 60.0 + n[2] + d.subsec_nanos() as f64 / 1e9)
}
/// A picture of the system as one of ours.
fn own(p: &PixelBuffer) -> Result<PixelBuffer> {
    let mut out = PixelBuffer::new(p.width(), p.height(), p.format())?;
    for i in 0..out.planes() {
        let rows = out.plane_size(i).1 as usize;
        p.map_read(i, |src, sb| {
            out.map_write(i, |dst, db| {
                for (d, s) in dst.chunks_exact_mut(db).zip(src.chunks_exact(sb)).take(rows) {
                    let n = sb.min(db);
                    d[..n].copy_from_slice(&s[..n])
                }
            })
        })??
    }
    Ok(out.freeze())
}
/// The picture as the encoder takes it: as it is, where it has its size and its form and was not given to it before; else what of it fits, plane by plane.
fn fitted(p: &PixelBuffer, w: u32, h: u32, m: &dyn pn_media::MovieWriter, used: bool) -> Result<PixelBuffer> {
    let mut out = m.pixel_buffer()?;
    if !used && (p.width(), p.height()) == (w, h) && p.format() == out.format() {
        return Ok(p.clone());
    }
    ensure!(p.planes() == out.planes() && matches!(&out.format().to_be_bytes(), b"420v" | b"420f"), "this codec does not take pictures of the screen as they come; use h264 or hevc");
    for i in 0..out.planes() {
        let (pw, ph) = out.plane_size(i);
        let (sw, sh) = p.plane_size(i);
        let wide = if i == 0 { 1 } else { 2 };
        let cols = (pw.min(sw) * wide) as usize;
        let black = if i == 0 { 16 } else { 128 };
        p.map_read(i, |src, sb| {
            out.map_write(i, |dst, db| {
                for y in 0..ph as usize {
                    let row = &mut dst[y * db..y * db + (pw * wide) as usize];
                    row.fill(black);
                    if y < sh as usize {
                        row[..cols].copy_from_slice(&src[y * sb..y * sb + cols])
                    }
                }
            })
        })??
    }
    Ok(out.freeze())
}
/// The files become media of the project that was open when it began, and clips where that was asked for: one step. The files are kept in any case. `gone`: what ended
/// it, where nobody did.
#[allow(clippy::too_many_arguments)]
fn keep(plan: &Plan, opened: u64, doc: &Arc<Document>, sh: &Shared, (t0, t1): (u64, u64), sounds: Vec<(String, PathBuf, Result<Recorded>)>, frames: Vec<(String, PathBuf, Result<Wrote>)>, mut gone: Vec<String>) -> Result<Vec<Made>> {
    let mut errors = vec![];
    let mut items: Vec<(String, MediaItem, bool, f64, Time)> = vec![];
    let ns = |h: u64| (h as i128 - t0 as i128) as f64 * 1e-9;
    for (id, path, r) in frames {
        match r.and_then(|w| Ok((w, crate::import::item(&path)?))) {
            Ok(((n, broke), m)) => {
                gone.extend(broke.map(|e| format!("{id}: {e:#}")));
                // (the last ones may not be in it, where it broke)
                let n = m.info.video.first().map_or(n, |v| v.frames.min(n));
                items.push((id, m, true, 0.0, plan.rate.from_frame(n)))
            }
            Err(e) => errors.push(format!("{id}: {e:#}")),
        }
    }
    for (id, path, r) in sounds {
        let silent = r.as_ref().is_ok_and(|r| r.frames == 0);
        match r.and_then(|r| {
            ensure!(r.frames > 0, "nothing was heard");
            if !r.broke.is_empty() {
                gone.push(format!("{id}: {}", r.broke))
            }
            // (from where it is now: the folder may have got another name)
            Ok((Time::from_scale(r.frames as i64, r.rate as i64), ns(r.host), crate::import::item(&r.path)?))
        }) {
            Ok((long, begins, m)) => items.push((id, m, false, begins, long)),
            Err(e) => {
                // (what was heard stays, whatever is wrong with it)
                if silent {
                    output::unmake(&path);
                }
                errors.push(format!("{id}: {e:#}"))
            }
        }
    }
    ensure!(!items.is_empty(), "{}", if errors.is_empty() { "nothing was recorded".into() } else { errors.join("; ") });
    let group = format!("{t0:x}");
    let long = Time::from_secs(ns(t1));
    let mut at = None;
    let (mut made, _) = doc.edit_in(Some(opened), None, "Record", "", |p| {
        let mut made = vec![];
        let bin = bin(p);
        // (whose timeline is gone is in the bin all the same)
        at = plan.at.filter(|x| p.seq(x.0).is_some());
        let mut clips: Vec<Id> = vec![];
        let (mut video_on, mut audio_on) = (vec![], vec![]);
        for (id, item, picture, begins, dur) in &items {
            let mut item = item.clone();
            for (k, v) in [(GROUP, group.clone()), (BEGINS, format!("{begins:.6}")), (SOURCE, id.clone())] {
                item.info.meta.insert(k.into(), v);
            }
            item.bin = bin;
            if !plan.reel.is_empty() {
                item.info.reel = plan.reel.clone()
            }
            let path = item.path.clone();
            let media = p.add_media(item);
            let mut m = Made { source: id.clone(), path, media, clip: 0, begins: *begins, seconds: dur.secs() };
            if let Some((seq, at)) = at {
                let rate = p.seq(seq).context("no such timeline")?.rate;
                let start = rate.snap(at);
                if *picture {
                    let track = track_for(p, seq, TrackKind::Video, start, start + *dur, kind(id), &video_on)?;
                    video_on.push(track);
                    let src = SourceSpec { media, want_video: true, want_audio: false, ..Default::default() };
                    let placed = place(p, seq, &src, PlaceMode::Overwrite, start, Some(track), None, None)?;
                    m.clip = *placed.video.first().context("the recording was not placed")?
                } else {
                    let name = if id == "system" { "System" } else { "Microphone" };
                    let track = track_for(p, seq, TrackKind::Audio, start, start + long, name, &audio_on)?;
                    audio_on.push(track);
                    // from the sample that was heard when the pictures begin
                    let b = Time::from_secs(*begins);
                    let (from, late) = ((Time::ZERO - b).max(Time::ZERO), b.max(Time::ZERO));
                    let on = rate.snap(start + late + rate.frame_dur() - Time(1)).max(start);
                    let from = from + (on - start - late).max(Time::ZERO);
                    let stop = (start + long).min(on + (*dur - from));
                    ensure!(stop > on, "the sound ended before the pictures began");
                    let src = SourceSpec { media, want_video: false, want_audio: true, src_in: Some(from), src_out: Some(from + (stop - on)), ..Default::default() };
                    let placed = place(p, seq, &src, PlaceMode::Overwrite, on, None, Some(track), None)?;
                    let clip = *placed.audio.first().context("the recording was not placed")?;
                    let c = p.clip_mut(seq, clip)?;
                    // to the sample, not to the frame
                    c.src_in = from;
                    c.dur = c.dur.min(*dur - from);
                    m.clip = clip
                }
                clips.push(m.clip)
            }
            made.push(m)
        }
        if let (Some((seq, _)), true) = (at, clips.len() > 1) {
            let link = p.new_id();
            for c in &clips {
                p.clip_mut(seq, *c)?.link = link
            }
        }
        Ok(made)
    })?;
    if !errors.is_empty() {
        logw!("capture", "{}", errors.join("; "));
        sh.status.lock().lost = errors
    }
    if !gone.is_empty() {
        sh.status.lock().error = format!("{:#}", crate::takes::ended(&gone.join("; ")))
    }
    if plan.at.is_some() && at.is_none() {
        let mut s = sh.status.lock();
        if s.error.is_empty() {
            s.error = crate::takes::GONE.into()
        }
    }
    made.sort_by(|a, b| a.source.cmp(&b.source));
    Ok(made)
}
/// A track of that name that is free there, else a new one.
fn track_for(p: &mut Project, seq: Id, kind: TrackKind, a: Time, b: Time, name: &str, taken: &[Id]) -> Result<Id> {
    let s = p.seq(seq).cloned().context("no timeline")?;
    let l = if kind == TrackKind::Video { &s.video } else { &s.audio };
    if let Some(t) = l.iter().find(|t| t.name == name && !t.locked && !taken.contains(&t.id) && t.clips.iter().all(|c| c.start >= b || c.end() <= a)) {
        return Ok(t.id);
    }
    pn_model::edit::add_track(p, seq, kind, None, name)
}
fn bin(p: &mut Project) -> Id {
    const NAME: &str = "Recordings";
    if let Some(b) = p.bins.iter().find(|b| b.name == NAME && b.parent == 0 && !b.trash) {
        return b.id;
    }
    let id = p.new_id();
    p.bins.push(Bin { id, name: NAME.into(), ..Default::default() });
    id
}
/// What can be recorded; nothing is opened and nobody is asked.
pub fn sources(c: &Capture) -> BTreeMap<&'static str, Vec<Seen>> {
    let mut m = BTreeMap::new();
    let (mut screens, mut windows, mut cameras) = (vec![], vec![], vec![]);
    match c.fakes() {
        Some(f) => {
            for e in &f.eyes {
                match e.seen.id.split(':').next().unwrap_or("") {
                    "camera" => cameras.push(e.seen.clone()),
                    "window" => windows.push(e.seen.clone()),
                    _ => screens.push(e.seen.clone()),
                }
            }
        }
        None if c.silent() => {}
        None => {
            screens = pn_media::capture::displays();
            cameras = pn_media::capture::cameras();
            if pn_media::capture::may_see_screen() {
                windows = pn_media::capture::windows().unwrap_or_default()
            }
        }
    }
    // (inputs of capture cards that the person has looked for)
    cameras.extend(pn_media::card::known().iter().map(|i| i.seen()));
    m.insert("screens", screens);
    m.insert("windows", windows);
    m.insert("cameras", cameras);
    m
}
