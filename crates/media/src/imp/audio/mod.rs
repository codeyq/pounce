//! Audio assets: background conform of one stream to f32 at the requested rate, cached on disk, readable while it grows.
mod decode;
pub mod dv;
pub use decode::opus_head;
mod resample;
mod store;

use super::track::FileId;
use crate::*;
use parking_lot::{Condvar, Mutex};
use pn_base::sys::{self, Qos};
use resample::Resampler;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{OnceLock, Weak};
use std::time::{Duration, Instant};
use store::{Build, Paths, Store};

/// Bump when the meaning of cached data changes.
const VERSION: u32 = 3;
/// Disk space the cache may use.
const BUDGET: u64 = 100 << 30;

/// What the decoder of the system knows of Apple Positional Audio and the container does not: how many channels it has, and what they are.
pub fn scenes(path: &Path, m: &mut MediaInfo) {
    if !m.audio.iter().any(|a| a.codec == "apac") {
        return;
    }
    let Ok(c) = pn_demux::open(path) else { return };
    for a in m.audio.iter_mut().filter(|a| a.codec == "apac") {
        let cookie = c.tracks.iter().find(|t| t.id == a.track).and_then(|t| t.audio.as_ref()).map(|d| d.cookie.clone()).unwrap_or_default();
        if let Some((channels, layout)) = decode::positional(&cookie) {
            (a.channels, a.layout) = (channels, pn_demux::layout_name(layout, channels));
        }
        // the codec is also used for loudspeakers
        if !a.layout.starts_with("ambisonic")
            && let Some(t) = m.tracks.iter_mut().find(|t| t.track == a.track)
        {
            t.role = "sound".into()
        }
    }
    if m.tracks.iter().all(|t| matches!(t.role.as_str(), "picture" | "sound" | "timecode" | "metadata")) {
        m.tracks.clear()
    }
}
/// Import facts of a plain audio file only CoreAudio can read.
pub fn probe(path: &Path) -> Result<MediaInfo> {
    let s = decode::file(path)?;
    let id = FileId::of(path)?;
    let duration = Time::from_scale(s.frames(), s.rate() as i64);
    let ext = file_ext(&path.to_string_lossy());
    let stream = pn_model::AudioStream {
        track: 1,
        codec: ext.clone(),
        sample_rate: s.rate(),
        channels: s.channels(),
        duration,
        ..Default::default()
    };
    Ok(MediaInfo {
        container: ext,
        duration,
        file_size: id.size,
        mtime_ns: id.mtime_ns,
        fingerprint: pn_demux::fingerprint(&pn_demux::Reader::open(path)?),
        audio: vec![stream],
        range_hint: -1,
        ..Default::default()
    })
}
/// Why a conform ended early.
#[derive(Clone)]
struct Failure {
    at: Instant,
    /// About the media, else about the cache (a full disk).
    fault: Option<Fault>,
    kind: std::io::ErrorKind,
    text: String,
    /// It is tried again.
    again: bool,
}
/// A conform that could not read its file, or write the cache, is tried again after this long and then ever more rarely, while somebody has the
/// sound open.
const RETRY: Duration = Duration::from_secs(2);
const PATIENCE: Duration = Duration::from_secs(60);
impl Failure {
    fn new(e: &AnyError, path: &Path) -> Failure {
        let kind = e.chain().find_map(|c| c.downcast_ref::<std::io::Error>()).map_or(std::io::ErrorKind::Other, |e| e.kind());
        let fault = MediaError::of(e);
        let again = fault.is_none_or(|f| f.of_file() || f == Fault::Cancelled);
        Failure { at: Instant::now(), fault, kind, text: format!("audio of {}: {e:#}", path.display()), again }
    }
    fn error(&self) -> AnyError {
        match self.fault {
            Some(f) => MediaError::new(f, self.text.clone()).into(),
            None => std::io::Error::new(self.kind, self.text.clone()).into(),
        }
    }
}
pub struct Asset {
    store: Arc<Store>,
    rate: u32,
    /// Where the conform stands: None while running.
    state: Mutex<Option<std::result::Result<(), Failure>>>,
    cv: Condvar,
    /// Someone is waiting for it or playing it: conform first.
    urgent: AtomicBool,
    /// The thread that conforms it.
    worker: sys::Waited,
    /// Nobody has it open any more.
    cancelled: AtomicBool,
    /// Stop reading for now (`release`).
    interrupt: AtomicBool,
    /// It was made again meanwhile: what comes of this is not kept (`forget`).
    forgotten: AtomicBool,
    /// Second of audio around which data was last brought into memory.
    warmed: AtomicI64,
}
impl AudioAsset for Asset {
    fn sample_rate(&self) -> u32 {
        self.rate
    }
    fn channels(&self) -> u32 {
        self.store.channels
    }
    fn frames(&self) -> i64 {
        self.store.frames
    }
    fn ready(&self) -> i64 {
        self.store.ready.load(Acquire)
    }
    fn read(&self, start: i64, out: &mut [f32]) {
        self.store.read(start, out);
        let s = start / self.rate as i64;
        // a system call per second of audio, not per buffer
        if self.warmed.swap(s, Relaxed) != s {
            self.store.prefetch(start, self.rate as i64 * 3);
            if self.ready() < self.store.frames {
                self.urgent.store(true, Relaxed)
            }
        }
    }
    fn wait_ready(&self, up_to: i64) -> Result<()> {
        self.wait_until(up_to, &|| false)
    }
    fn wait_until(&self, up_to: i64, stop: &dyn Fn() -> bool) -> Result<()> {
        let want = up_to.min(self.store.frames);
        // all of it is only there when the conform has ended well
        let there =
            |g: &Option<std::result::Result<(), Failure>>| matches!(g, Some(Ok(()))) || (want < self.store.frames && self.ready() >= want);
        let mut g = self.state.lock();
        // a failure that is not fresh: the disk may be back
        let old = match &*g {
            Some(Err(e)) if e.again && e.at.elapsed() > RETRY => Some(e.at),
            _ => None,
        };
        if there(&g) {
            return Ok(());
        }
        self.urgent.store(true, Relaxed);
        drop(g);
        hurry(self);
        g = self.state.lock();
        while !there(&g) {
            match &*g {
                Some(Err(e)) if Some(e.at) != old => return Err(e.error()),
                _ => {}
            }
            if stop() {
                return Err(MediaError::new(Fault::Cancelled, "cancelled").into());
            }
            // a thread of a low class may not get to run, on a busy machine, and so never see that it is urgent
            self.worker.lift(Qos::UserInitiated);
            self.cv.wait_for(&mut g, Duration::from_millis(50));
        }
        Ok(())
    }
    fn peaks(&self, level: u32, channel: u32, a: i64, b: i64, out: &mut Vec<[f32; 2]>) {
        self.store.peaks(level, channel, a, b, out)
    }
    fn rms(&self, level: u32, channel: u32, a: i64, b: i64, out: &mut Vec<f32>) {
        self.store.rms(level, channel, a, b, out)
    }
    fn damage(&self) -> Vec<Damage> {
        self.store.damage().into_iter().map(|(from, to)| Damage { from, to, fault: Fault::Damaged }).collect()
    }
    fn peak_levels(&self) -> u32 {
        store::levels(self.store.frames)
    }
}
/// Dropping the last handle stops a conform nobody needs any more.
struct Handle(Arc<Asset>);
impl Drop for Handle {
    fn drop(&mut self) {
        self.0.cancelled.store(true, Relaxed)
    }
}
impl AudioAsset for Handle {
    fn sample_rate(&self) -> u32 {
        self.0.sample_rate()
    }
    fn channels(&self) -> u32 {
        self.0.channels()
    }
    fn frames(&self) -> i64 {
        self.0.frames()
    }
    fn ready(&self) -> i64 {
        self.0.ready()
    }
    fn read(&self, start: i64, out: &mut [f32]) {
        self.0.read(start, out)
    }
    fn wait_ready(&self, up_to: i64) -> Result<()> {
        self.0.wait_ready(up_to)
    }
    fn wait_until(&self, up_to: i64, stop: &dyn Fn() -> bool) -> Result<()> {
        self.0.wait_until(up_to, stop)
    }
    fn peaks(&self, level: u32, channel: u32, a: i64, b: i64, out: &mut Vec<[f32; 2]>) {
        self.0.peaks(level, channel, a, b, out)
    }
    fn rms(&self, level: u32, channel: u32, a: i64, b: i64, out: &mut Vec<f32>) {
        self.0.rms(level, channel, a, b, out)
    }
    fn damage(&self) -> Vec<Damage> {
        self.0.damage()
    }
    fn peak_levels(&self) -> u32 {
        self.0.peak_levels()
    }
}

// ------------------------------------------------------------------ opening
#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    file: FileId,
    stream: u32,
    rate: u32,
}
type Slots = HashMap<Key, Arc<Mutex<Weak<Handle>>>>;
fn registry() -> &'static Mutex<Slots> {
    static R: OnceLock<Mutex<Slots>> = OnceLock::new();
    R.get_or_init(Default::default)
}
fn paths(k: &Key) -> Paths {
    let h = k.file.hash();
    // (recordings in several files were kept with the filling of their last packets at the joins once)
    let joined = pn_demux::spans::spans(&k.file.path).several() as u64;
    // (MP3 was kept late where the system does not know the header of its file)
    let mpeg = (pn_demux::mpeg_sound(&k.file.path) as u64) << 32;
    // (of chained Ogg the first part alone was kept)
    let ogg = (pn_demux::ogg::is(&k.file.path) as u64) << 33;
    // (of raw DV the samples that it marks as lost were kept at full scale)
    let dv = ((file_ext(&k.file.path.to_string_lossy()) == "dv") as u64) << 34;
    let h = [k.stream as u64, k.rate as u64, VERSION as u64 + joined + mpeg + ogg + dv].iter().fold(h, |h, v| hash64(&v.to_le_bytes(), h));
    let d = store::dir();
    Paths { data: d.join(format!("{h:016x}.f32")), peaks: d.join(format!("{h:016x}.peaks")) }
}
pub fn open(path: &Path, stream: u32, rate: u32) -> Result<Arc<dyn AudioAsset>> {
    ensure!((1000..=768_000).contains(&rate), "audio rate {rate} Hz is out of range (1000 to 768000)");
    let key = Key { file: FileId::of(path)?, stream, rate };
    let slot = {
        let mut r = registry().lock();
        r.retain(|_, v| Arc::strong_count(v) > 1 || v.try_lock().is_none_or(|w| w.strong_count() > 0));
        r.entry(key.clone()).or_default().clone()
    };
    // concurrent opens of one stream share the work
    let mut g = slot.lock();
    if let Some(h) = g.upgrade() {
        return Ok(h);
    }
    static CLEAN: std::sync::Once = std::sync::Once::new();
    CLEAN.call_once(|| drop(sys::spawn("pn.media.clean", Qos::Background, || store::clean(BUDGET))));
    let src = decode::open(path, stream).with_context(|| format!("opening audio of {}", path.display()))?;
    let frames = Resampler::new(src.rate(), rate, 1).map_or(src.frames(), |r| r.output_len(src.frames()));
    let p = paths(&key);
    let ready = Store::open(&p, src.channels(), frames);
    let asset = match ready {
        Some(s) => Arc::new(Asset {
            store: Arc::new(s),
            rate,
            state: Mutex::new(Some(Ok(()))),
            cv: Condvar::new(),
            urgent: AtomicBool::new(false),
            worker: Default::default(),
            cancelled: AtomicBool::new(false),
            interrupt: AtomicBool::new(false),
            forgotten: AtomicBool::new(false),
            warmed: AtomicI64::new(i64::MIN),
        }),
        None => {
            let b = Build::create(&p, src.channels(), frames)?;
            let a = Arc::new(Asset {
                store: b.store.clone(),
                rate,
                state: Mutex::new(None),
                cv: Condvar::new(),
                urgent: AtomicBool::new(false),
                worker: Default::default(),
                cancelled: AtomicBool::new(false),
                interrupt: AtomicBool::new(false),
                forgotten: AtomicBool::new(false),
                warmed: AtomicI64::new(i64::MIN),
            });
            enqueue(Job {
                asset: a.clone(),
                src: Some(src),
                build: b,
                file: key.file.clone(),
                stream,
                seq: 0,
                tries: 0,
                due: Instant::now(),
            });
            a
        }
    };
    let h = Arc::new(Handle(asset));
    *g = Arc::downgrade(&h);
    Ok(h)
}

// ------------------------------------------------------------------ background conform
struct Job {
    asset: Arc<Asset>,
    /// Opened already; a retry opens it again.
    src: Option<Box<dyn decode::Source>>,
    build: Build,
    file: FileId,
    stream: u32,
    seq: u64,
    tries: u32,
    due: Instant,
}
struct Jobs {
    q: Mutex<(Vec<Job>, usize)>,
    cv: Condvar,
    /// Threads that only do what somebody waits for.
    helpers: AtomicUsize,
}
const WORKERS: usize = 4;
fn jobs() -> &'static Jobs {
    static J: OnceLock<Jobs> = OnceLock::new();
    J.get_or_init(|| Jobs { q: Mutex::default(), cv: Condvar::new(), helpers: AtomicUsize::new(0) })
}
/// Work is bounded by the number of open assets; threads exit when idle.
fn enqueue(mut j: Job) {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    j.seq = SEQ.fetch_add(1, Relaxed);
    let mut g = jobs().q.lock();
    g.0.push(j);
    if g.1 < WORKERS {
        g.1 += 1;
        sys::spawn("pn.media.conform", Qos::Utility, || worker(false));
    }
    jobs().cv.notify_one();
}
/// Somebody waits for this: when no worker has begun it, a thread of the class of those who wait does.
fn hurry(a: &Asset) {
    let j = jobs();
    j.cv.notify_all();
    if !j.q.lock().0.iter().any(|x| std::ptr::eq(&*x.asset, a)) {
        return;
    }
    if j.helpers.fetch_add(1, AcqRel) >= WORKERS {
        j.helpers.fetch_sub(1, AcqRel);
        return;
    }
    sys::spawn("pn.media.conform", Qos::UserInitiated, || {
        struct Gone;
        impl Drop for Gone {
            fn drop(&mut self) {
                jobs().helpers.fetch_sub(1, AcqRel);
            }
        }
        let _gone = Gone;
        worker(true)
    });
}
fn worker(helps: bool) {
    loop {
        let job = {
            let mut g = jobs().q.lock();
            loop {
                #[cfg(debug_assertions)]
                if crate::inject::held(crate::inject::Turn::Queue) {
                    jobs().cv.wait_for(&mut g, Duration::from_millis(5));
                    continue;
                }
                g.0.retain(|j| !j.asset.cancelled.load(Relaxed));
                // what is being played or waited for, then first come first served
                let now = Instant::now();
                let ready = |j: &Job| {
                    j.due <= now
                        || (j.asset.urgent.load(Relaxed) && matches!(&*j.asset.state.lock(), Some(Err(e)) if e.at.elapsed() > RETRY))
                };
                let best =
                    g.0.iter()
                        .enumerate()
                        .filter(|(_, j)| ready(j) && (!helps || j.asset.urgent.load(Relaxed)))
                        .min_by_key(|(_, j)| (!j.asset.urgent.load(Relaxed), j.seq))
                        .map(|x| x.0);
                if let Some(k) = best {
                    let j = g.0.swap_remove(k);
                    // it is running from here on, as `release` sees it: what asks it to stop after this is not forgotten
                    j.asset.interrupt.store(false, Relaxed);
                    *j.asset.state.lock() = None;
                    break j;
                }
                if helps {
                    return;
                }
                if jobs().cv.wait_for(&mut g, Duration::from_secs(2)).timed_out() && g.0.is_empty() {
                    g.1 -= 1;
                    return;
                }
            }
        };
        pn_gpu::autorelease(|| run(job));
    }
}
fn run(mut j: Job) {
    #[cfg(debug_assertions)]
    crate::inject::stand();
    let a = j.asset.clone();
    let _in = a.worker.enter();
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| conform(&mut j))).unwrap_or_else(|_| Err(anyhow!("internal error")));
    let Err(e) = r else {
        // the entry gets its name
        let r = j.build.finish(!a.forgotten.load(Relaxed)).map_err(|e| Failure { again: false, ..Failure::new(&e, &j.file.path) });
        *a.state.lock() = Some(r);
        a.cv.notify_all();
        return;
    };
    if !a.cancelled.load(Relaxed) && (j.tries == 0 || !Failure::new(&e, &j.file.path).again) {
        loge!("media", "audio of {} could not be conformed: {e:#}", j.file.path.display())
    }
    let f = Failure::new(&e, &j.file.path);
    let again = f.again && !a.cancelled.load(Relaxed);
    a.urgent.store(false, Relaxed);
    *a.state.lock() = Some(Err(f));
    a.cv.notify_all();
    if again {
        j.src = None;
        j.due = Instant::now() + (RETRY * 2u32.saturating_pow(j.tries.min(5))).min(PATIENCE);
        j.tries += 1;
        let mut g = jobs().q.lock();
        g.0.push(j);
    }
}
/// Silence instead of what is no sound (float files hold what they like): one such sample would spread through every filter after it.
/// `at`: first frame of `x`.
fn sanitize(x: &mut [f32], ch: usize, at: i64, broken: &mut Vec<(i64, i64)>) {
    const LOUD: f32 = 1e9;
    for (i, f) in x.chunks_exact_mut(ch.max(1)).enumerate() {
        if f.iter().all(|v| v.abs() < LOUD) {
            continue;
        }
        f.iter_mut().filter(|v| !(v.abs() < LOUD)).for_each(|v| *v = 0.0);
        let k = at + i as i64;
        let many = broken.len() >= 4096;
        match broken.last_mut() {
            Some(l) if l.1 == k || many => l.1 = k + 1,
            _ => broken.push((k, k + 1)),
        }
    }
}
/// Goes on where an earlier attempt ended: the same file gives the same samples.
fn conform(j: &mut Job) -> Result<()> {
    let _p = perf::scope("media.conform");
    let Job { asset, src, build, file, stream, .. } = j;
    let unchanged = || -> Result<()> {
        if FileId::of(&file.path)? != *file {
            bail!(MediaError::new(Fault::Unreadable, "the file changed since it was opened"))
        }
        Ok(())
    };
    let mut src = match src.take() {
        Some(s) => s,
        None => {
            unchanged()?;
            decode::open(&file.path, *stream)?
        }
    };
    ensure!(src.channels() == asset.store.channels, "the file has another channel count now");
    let mut skip = build.position() as usize * src.channels() as usize;
    let mut rs = Resampler::new(src.rate(), asset.rate, src.channels() as usize);
    let total = src.frames() * src.channels() as i64;
    let mut given = 0i64;
    let (mut x, mut y) = (vec![], vec![]);
    let mut boosted = false;
    let mut began = Instant::now();
    let mut noted = (0, None, 0);
    let mut broken: Vec<(i64, i64)> = vec![];
    loop {
        if asset.cancelled.load(Relaxed) {
            bail!(MediaError::cancelled("the sound is no longer wanted"))
        }
        if asset.interrupt.load(Relaxed) {
            bail!(MediaError::cancelled("the volume is being released"))
        }
        if !boosted && asset.urgent.load(Relaxed) {
            boosted = true;
            sys::set_thread_qos(Qos::UserInitiated)
        }
        if !boosted {
            // what somebody listens to does not wait
            pace::breathe_after(pace::Class::Sound, began.elapsed(), &|| {
                asset.urgent.load(Relaxed) || asset.cancelled.load(Relaxed) || asset.interrupt.load(Relaxed)
            });
        }
        began = Instant::now();
        x.clear();
        let more = src.next(&mut x)?;
        sanitize(&mut x, src.channels() as usize, given / src.channels() as i64, &mut broken);
        // known before the range it is about is announced
        let last = broken.last().map_or(0, |b| b.1);
        if src.damage().len() != noted.0 || src.damage().last().copied() != noted.1 || last != noted.2 {
            noted = (src.damage().len(), src.damage().last().copied(), last);
            let scale = |f: i64, up: bool| {
                let (v, r) = (f as i128 * asset.rate as i128, src.rate() as i128);
                ((if up { (v + r - 1) / r } else { v / r }) as i64).min(asset.store.frames)
            };
            let mut list: Vec<(i64, i64)> =
                src.damage().iter().chain(&broken).map(|d| (scale(d.0, false), scale(d.1, true))).filter(|d| d.0 < d.1).collect();
            list.sort();
            asset.store.set_damage(list)
        }
        // never past the announced end, so that resampling sees the same edge as the container
        let room = (total - given).max(0) as usize;
        x.truncate(room);
        given += x.len() as i64;
        let mut put = |d: &[f32]| -> Result<()> {
            let k = skip.min(d.len());
            skip -= k;
            build.append(&d[k..])
        };
        match &mut rs {
            None => put(&x)?,
            Some(r) => {
                y.clear();
                r.push(&x, &mut y);
                if !more || given >= total {
                    r.finish(&mut y)
                }
                put(&y)?
            }
        }
        // waking waiters needs the lock so that none of them misses it
        drop(asset.state.lock());
        asset.cv.notify_all();
        if !more || given >= total {
            break;
        }
    }
    if boosted {
        sys::set_thread_qos(Qos::Utility)
    }
    // nothing is kept that was read from a file that is not this one any more
    unchanged()?;
    build.fill()
}
/// Rates that somebody may have asked for: those of the mix, of renders and of analysis.
const RATES: [u32; 12] = [8000, 11025, 16000, 22050, 24000, 32000, 44100, 48000, 88200, 96000, 176_400, 192_000];
const STREAMS: u32 = 64;
pub fn forget(path: &Path) -> Result<usize> {
    let file = FileId::of(path)?;
    // nobody finds what there is any more; what is being made goes on for those who have it and is not kept
    let mut rates = RATES.to_vec();
    let open: Vec<Arc<Mutex<Weak<Handle>>>> = {
        let mut r = registry().lock();
        let mine: Vec<Key> = r.keys().filter(|k| k.file.path == file.path).cloned().collect();
        rates.extend(mine.iter().map(|k| k.rate));
        mine.iter().filter_map(|k| r.remove(k)).collect()
    };
    for h in open.iter().filter_map(|s| s.lock().upgrade()) {
        h.0.forgotten.store(true, Relaxed)
    }
    let mut n = 0;
    for (stream, rate) in (0..STREAMS).flat_map(|s| rates.iter().map(move |r| (s, *r))) {
        let p = paths(&Key { file: file.clone(), stream, rate });
        n += std::fs::remove_file(&p.data).is_ok() as usize;
        let _ = std::fs::remove_file(&p.peaks);
        let _ = std::fs::remove_file(p.data.with_extension("bad"));
    }
    Ok(n)
}
/// Sound that is being conformed, and how far it is (0..1).
pub fn conforming() -> Vec<(PathBuf, f32)> {
    let slots: Vec<(PathBuf, Arc<Mutex<Weak<Handle>>>)> = registry().lock().iter().map(|(k, s)| (k.file.path.clone(), s.clone())).collect();
    let live = slots.into_iter().filter_map(|(p, s)| Some((p, s.try_lock()?.upgrade()?)));
    live.filter(|(_, h)| h.0.state.lock().is_none()).map(|(p, h)| (p, (h.ready() as f64 / h.frames().max(1) as f64) as f32)).collect()
}
/// Stop conforming sound of files under a path; returns the files that were being read. What only waits for its turn is not being read: its file is
/// closed here, and it tries again some time later, like what was stopped.
pub fn release(under: &Path) -> Vec<PathBuf> {
    let mut closed = vec![];
    let mut g = jobs().q.lock();
    for j in g.0.iter_mut().filter(|j| j.file.path.starts_with(under)) {
        closed.extend(j.src.take());
        j.due = Instant::now() + RETRY;
        j.asset.urgent.store(false, Relaxed);
        let e = MediaError::cancelled("the volume is being released");
        *j.asset.state.lock() = Some(Err(Failure::new(&e.into(), &j.file.path)));
        j.asset.cv.notify_all();
    }
    // (with the lock: between waiting and running there is nothing)
    let reading = stop_running(under);
    drop(g);
    // closing takes its time on a slow disk: nobody else waits for it
    drop(closed);
    reading
}
fn stop_running(under: &Path) -> Vec<PathBuf> {
    let live: Vec<(PathBuf, Arc<Handle>)> = registry()
        .lock()
        .iter()
        .filter(|(k, _)| k.file.path.starts_with(under))
        .filter_map(|(k, s)| Some((k.file.path.clone(), s.try_lock()?.upgrade()?)))
        .collect();
    live.into_iter()
        .filter(|(_, h)| h.0.state.lock().is_none())
        .map(|(p, h)| {
            h.0.interrupt.store(true, Relaxed);
            p
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Whoever waits for sound that takes long can stop waiting.
    #[test]
    fn waiting_can_be_stopped() {
        let d = std::env::temp_dir().join(format!("pn-wait-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let b = store::Build::create(&Paths { data: d.join("a.f32"), peaks: d.join("a.peaks") }, 1, 48000).unwrap();
        let a = Asset {
            store: b.store.clone(),
            rate: 48000,
            state: Mutex::new(None),
            cv: Condvar::new(),
            urgent: AtomicBool::new(false),
            worker: Default::default(),
            cancelled: AtomicBool::new(false),
            interrupt: AtomicBool::new(false),
            forgotten: AtomicBool::new(false),
            warmed: AtomicI64::new(0),
        };
        let t = Instant::now();
        let r = a.wait_until(48000, &|| t.elapsed() > Duration::from_millis(200));
        assert_eq!(MediaError::of(&r.unwrap_err()), Some(Fault::Cancelled));
        assert!(t.elapsed() < Duration::from_secs(1) && a.urgent.load(Relaxed), "{:?}", t.elapsed());
        drop(b);
        std::fs::remove_dir_all(d).unwrap();
    }
    /// A source that gives nothing until it is let go, and tells at which priority it is asked.
    struct Held {
        go: Arc<(Mutex<bool>, Condvar)>,
        /// Priority when it began, and the highest it had while it was held.
        seen: Arc<Mutex<(i32, i32)>>,
        /// Gives up being held when it was lifted to this.
        until: i32,
        given: bool,
    }
    impl decode::Source for Held {
        fn rate(&self) -> u32 {
            48000
        }
        fn channels(&self) -> u32 {
            1
        }
        fn frames(&self) -> i64 {
            4800
        }
        fn damage(&self) -> &[(i64, i64)] {
            &[]
        }
        fn next(&mut self, out: &mut Vec<f32>) -> Result<bool> {
            if self.given {
                return Ok(false);
            }
            let first = sys::thread_priority();
            *self.seen.lock() = (first, first);
            let mut g = self.go.0.lock();
            while !*g && self.seen.lock().1 < self.until {
                self.go.1.wait_for(&mut g, Duration::from_millis(5));
                let p = sys::thread_priority();
                let mut s = self.seen.lock();
                s.1 = s.1.max(p);
            }
            self.given = true;
            out.extend(vec![0.5; 4800]);
            Ok(true)
        }
    }
    fn held(d: &Path, name: &str, go: &Arc<(Mutex<bool>, Condvar)>, until: i32) -> (Arc<Asset>, Arc<Mutex<(i32, i32)>>) {
        let file = d.join(name);
        std::fs::write(&file, name).unwrap();
        let build = store::Build::create(&Paths { data: d.join(format!("{name}.f32")), peaks: d.join(format!("{name}.peaks")) }, 1, 4800).unwrap();
        let asset = Arc::new(Asset {
            store: build.store.clone(),
            rate: 48000,
            state: Mutex::new(None),
            cv: Condvar::new(),
            urgent: AtomicBool::new(false),
            worker: Default::default(),
            cancelled: AtomicBool::new(false),
            interrupt: AtomicBool::new(false),
            forgotten: AtomicBool::new(false),
            warmed: AtomicI64::new(0),
        });
        let seen = Arc::new(Mutex::new((0, 0)));
        let src = Held { go: go.clone(), seen: seen.clone(), until, given: false };
        enqueue(Job { asset: asset.clone(), src: Some(Box::new(src)), build, file: FileId::of(&file).unwrap(), stream: 0, seq: 0, tries: 0, due: Instant::now() });
        (asset, seen)
    }
    /// Sound that somebody waits for does not depend on a thread of a low class: one that has begun is lifted from the outside (it cannot raise
    /// itself while it is not scheduled, or inside of a read), and what no worker has begun is begun by a thread of its own.
    #[test]
    fn what_is_waited_for_is_lifted() {
        let d = std::env::temp_dir().join(format!("pn-lift-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let long = Instant::now();
        let late = || long.elapsed() > Duration::from_secs(60);
        // it ends being held only when it is lifted
        let never = Arc::new((Mutex::new(false), Condvar::new()));
        let (a, seen) = held(&d, "begun", &never, 31);
        while seen.lock().0 == 0 {
            assert!(!late());
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(seen.lock().1 <= 20, "a worker by itself stays low: {:?}", seen.lock());
        a.wait_until(4800, &late).unwrap();
        assert!(seen.lock().1 >= 31, "{:?}", seen.lock());
        // all the workers are busy for as long as they are held
        let go = Arc::new((Mutex::new(false), Condvar::new()));
        let busy: Vec<_> = (0..WORKERS).map(|i| held(&d, &format!("busy{i}"), &go, i32::MAX)).collect();
        while busy.iter().any(|b| b.1.lock().0 == 0) {
            assert!(!late());
            std::thread::sleep(Duration::from_millis(1));
        }
        let open = Arc::new((Mutex::new(true), Condvar::new()));
        let (b, seen) = held(&d, "queued", &open, i32::MAX);
        b.wait_until(4800, &late).unwrap();
        assert!(seen.lock().0 >= 31, "{:?}", seen.lock());
        // nobody waits for those: they stay where they are
        assert!(busy.iter().all(|x| x.1.lock().1 <= 20));
        *go.0.lock() = true;
        go.1.notify_all();
        for (x, _) in &busy {
            x.wait_until(4800, &late).unwrap();
        }
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn what_is_no_sound_is_silent() {
        let mut x = [0.5, 0.5, f32::NAN, 0.25, 0.5, f32::INFINITY, 0.5, 0.5, 1e30, 0.5];
        let mut b = vec![];
        sanitize(&mut x, 2, 100, &mut b);
        assert_eq!((x, b.as_slice()), ([0.5, 0.5, 0.0, 0.25, 0.5, 0.0, 0.5, 0.5, 0.0, 0.5], &[(101, 103), (104, 105)][..]));
        sanitize(&mut [f32::NAN; 20000], 1, 105, &mut b);
        assert_eq!(b, [(101, 103), (104, 20105)]);
        let mut many: Vec<f32> = (0..20000).map(|i| if i % 2 == 0 { f32::NAN } else { 0.0 }).collect();
        sanitize(&mut many, 1, 0, &mut b);
        assert!(b.len() <= 4096 && many.iter().all(|v| v.is_finite()));
    }
}
