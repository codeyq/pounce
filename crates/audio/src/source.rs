//! Where samples come from: media assets (conformed PCM), channel mapping/downmix, and sliding windows for resamplers.
use parking_lot::{Condvar, Mutex};
use pn_base::{Result, Time, bail, logw};
use pn_media::AudioAsset;
use pn_model::{ClipKind, MediaInfo, MediaItem, Project, Sequence};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// Supplies decoded audio to the mixer. `get` is called while voices are prepared, on the mix thread too: it must not take long.
pub trait Assets: Send + Sync {
    fn get(&self, media: &MediaItem, stream: u32, rate: u32) -> Option<Arc<dyn AudioAsset>>;
    /// Why `get` gives nothing, where something is known about it.
    fn why(&self, _media: &MediaItem, _stream: u32, _rate: u32) -> Option<String> {
        None
    }
    /// Waits until everything handed out is open, at most this long (start of playback).
    fn settle(&self, _most: Duration) {}
}

/// Assets through pn-media, kept open while this object lives. Opening a file means parsing its index, which can take long on a slow disk: it
/// happens on helper threads. Until then an asset reads as silence; `wait_ready` waits for it and reports why it can not be opened.
#[derive(Default)]
pub struct MediaAssets {
    open: Mutex<HashMap<Key, Entry>>,
    openers: Arc<Openers>,
    /// Instead of pn-media.
    how: OnceLock<OpenFn>,
    /// Files whose sound was made again, in order.
    renewed: Mutex<Vec<String>>,
}
pub type OpenFn = fn(&Path, u32, u32) -> Result<Arc<dyn AudioAsset>>;
/// Path, stream, rate, and the stamp of the file: one that was replaced is opened anew.
type Key = (String, u32, u32, u64);
struct Entry {
    asset: Arc<Opening>,
    used: Instant,
}
/// More idle assets than this are closed when they have not been asked for lately.
const KEEP: usize = 96;
const IDLE: Duration = Duration::from_secs(30);
/// A file that could not be opened is tried again after this time (it may have come back).
const RETRY: Duration = Duration::from_secs(10);
impl MediaAssets {
    /// Files are opened by this (tests: slow and failing media).
    pub fn opening_with(how: OpenFn) -> MediaAssets {
        MediaAssets { how: OnceLock::from(how), ..Default::default() }
    }
    /// The same for assets that somebody has already; before the first file is opened.
    pub fn open_with(&self, how: OpenFn) {
        let _ = self.how.set(how);
    }
    /// Sound of a stream that is open already, at whatever rate.
    pub fn opened(&self, media: &MediaItem, stream: u32) -> Option<Arc<dyn AudioAsset>> {
        let open = self.open.lock();
        open.iter().find(|(k, _)| k.0 == media.path && k.1 == stream && k.3 == media.info.stamp()).map(|(_, e)| e.asset.clone() as Arc<dyn AudioAsset>)
    }
    /// The sound of a file was made again: the next that asks for it gets the new one.
    pub fn renewed(&self, path: &str) {
        self.open.lock().retain(|k, _| k.0 != path);
        self.renewed.lock().push(path.into());
    }
    /// Files whose sound was made again, from the `n`-th on.
    pub fn renewed_since(&self, n: usize) -> Vec<String> {
        self.renewed.lock().get(n..).map(<[String]>::to_vec).unwrap_or_default()
    }
    /// Drops everything that only this cache still references.
    pub fn trim(&self) {
        self.open.lock().retain(|_, e| Arc::strong_count(&e.asset) > 1)
    }
}
impl Assets for MediaAssets {
    fn get(&self, media: &MediaItem, stream: u32, rate: u32) -> Option<Arc<dyn AudioAsset>> {
        if media.offline || media.path.is_empty() {
            return None;
        }
        // what the import found out about the stream stands in for the file until that is open
        let known = media.info.audio.get(stream as usize);
        if known.is_none() && (media.info.has_audio() || media.info.has_video()) {
            return None;
        }
        let key = (media.path.clone(), stream, rate, media.info.stamp());
        let now = Instant::now();
        let mut open = self.open.lock();
        if let Some(e) = open.get_mut(&key) {
            match e.asset.real.get() {
                Some(Err(_)) if now - e.used < RETRY => return None,
                Some(Err(_)) => {}
                // what is under this name in here is not what the stamp says
                _ if e.asset.other.load(Ordering::Acquire) => {}
                _ => {
                    e.used = now;
                    return Some(e.asset.clone());
                }
            }
        }
        if open.len() > KEEP {
            // a conform in progress would have to start over
            let done = |a: &Opening| a.ready() >= a.frames();
            open.retain(|_, e| Arc::strong_count(&e.asset) > 1 || now - e.used < IDLE || !done(&e.asset));
        }
        let how = *self.how.get().unwrap_or(&(pn_media::open_audio as OpenFn));
        let mut asset = Opening { path: media.path.clone().into(), stream, rate, channels: 0, frames: 0, how, real: OnceLock::new(), orphan: AtomicBool::new(false), info: media.info.clone(), other: AtomicBool::new(false) };
        let facts = known.filter(|s| s.channels > 0 && s.duration > Time::ZERO && s.start + s.duration > Time::ZERO);
        match facts {
            Some(s) => {
                asset.channels = s.channels;
                asset.frames = (s.start + s.duration).to_scale(rate as i64);
            }
            None => {
                // nothing is known: there is no way around opening it now
                drop(open);
                if let Some((c, n)) = asset.force().ok().map(|a| (a.channels(), a.frames())) {
                    (asset.channels, asset.frames) = (c, n);
                }
                open = self.open.lock();
            }
        }
        let asset = Arc::new(asset);
        open.insert(key, Entry { asset: asset.clone(), used: now });
        drop(open);
        if asset.real.get().is_none() {
            self.openers.push(asset.clone());
        }
        (!matches!(asset.real.get(), Some(Err(_)))).then_some(asset as Arc<dyn AudioAsset>)
    }
    fn why(&self, media: &MediaItem, stream: u32, rate: u32) -> Option<String> {
        let key = (media.path.clone(), stream, rate, media.info.stamp());
        self.open.lock().get(&key)?.asset.real.get()?.as_ref().err().cloned()
    }
    fn settle(&self, most: Duration) {
        let end = Instant::now() + most;
        let mut g = self.openers.state.lock();
        while g.unfinished > 0 {
            if self.openers.cv.wait_until(&mut g, end).timed_out() {
                return;
            }
        }
    }
}
/// An asset and the frames of it that are about to be needed.
pub(crate) type Need = (Arc<dyn AudioAsset>, i64, i64);
/// Asks for the media that sounds between two times of a sequence, so that it opens side by side.
pub(crate) fn announce(
    p: &Project,
    s: &Sequence,
    angle: Option<u32>,
    range: (Time, Time),
    rate: u32,
    assets: &dyn Assets,
    depth: u8,
    out: &mut Vec<Need>,
) {
    for (i, t) in s.audio.iter().enumerate() {
        if angle.map_or(t.muted, |a| a as usize != i) {
            continue;
        }
        for c in t.clips.iter().filter(|c| c.enabled && c.start < range.1 && c.end() > range.0) {
            let (a, b) = (c.source_time(range.0.max(c.start)), c.source_time(range.1.min(c.end())));
            let (a, b) = (a.min(b), a.max(b));
            // what is put into the sound field plays through decoders, which are made ahead
            if crate::plan::put_into_field(p, c) {
                crate::sound_field::prepare(crate::field::MAX_ORDER, rate)
            }
            match c.kind {
                ClipKind::Media => {
                    for m in p.media_item(c.media).into_iter().flat_map(|m| m.info.streams(c.stream).into_iter().filter_map(|s| assets.get(m, s, rate))) {
                        out.push((m, a.to_scale(rate as i64), b.to_scale(rate as i64)));
                    }
                }
                ClipKind::Compound | ClipKind::Multicam if depth < crate::engine::MAX_DEPTH => {
                    if let Some(n) = p.seq(c.sequence) {
                        let only = (c.kind == ClipKind::Multicam).then_some(c.angle);
                        let n = &crate::recorded::heard(p, n, only, crate::recorded::Recorded::of(c), t.feed.format, 0);
                        announce(p, n, only, (a, b + Time(1)), rate, assets, depth + 1, out);
                    }
                }
                _ => {}
            }
        }
    }
}
/// What sounds between two times is opened, and what is still being conformed is conformed from there. Returns at once; asked again later it
/// finds the files open. `may`: files that may be opened for this.
pub fn prepare(p: &Project, s: &Sequence, range: (Time, Time), rate: u32, assets: &dyn Assets, may: &(dyn Fn(&Path) -> bool + Sync)) {
    struct Only<'a>(&'a dyn Assets, &'a (dyn Fn(&Path) -> bool + Sync));
    impl Assets for Only<'_> {
        fn get(&self, m: &MediaItem, stream: u32, rate: u32) -> Option<Arc<dyn AudioAsset>> {
            if (self.1)(Path::new(&m.path)) { self.0.get(m, stream, rate) } else { None }
        }
    }
    let mut need = vec![];
    announce(p, s, None, range, rate, &Only(assets, may), 0, &mut need);
    // decoders of sound fields are made ahead, not by the first block that plays one
    for m in p.media.values() {
        for s in 0..m.info.audio.len() as u32 {
            if let Some((order, _)) = crate::sound_field::field_of(m, s) {
                crate::sound_field::prepare(order, rate)
            }
        }
    }
    for (a, from, to) in need {
        if a.ready() < to.min(a.frames()) {
            a.read(from.max(0), &mut vec![0.0; a.channels().max(1) as usize])
        }
    }
}
/// A few threads that open files and go away when there is nothing to do.
#[derive(Default)]
struct Openers {
    state: Mutex<OpenState>,
    cv: Condvar,
}
#[derive(Default)]
struct OpenState {
    queue: VecDeque<Arc<Opening>>,
    threads: usize,
    unfinished: usize,
}
impl Openers {
    fn push(self: &Arc<Self>, a: Arc<Opening>) {
        let mut g = self.state.lock();
        g.queue.push_back(a);
        g.unfinished += 1;
        if g.threads < 6 {
            let me = self.clone();
            match std::thread::Builder::new().name("audio-open".into()).spawn(move || {
                // whoever asked may be waiting
                pn_base::sys::set_thread_qos(pn_base::sys::Qos::UserInitiated);
                me.work()
            }) {
                Ok(_) => g.threads += 1,
                // whoever waits for the asset opens it
                Err(e) => {
                    logw!("audio", "cannot start a thread: {e}");
                    if g.threads == 0 {
                        g.queue.iter().for_each(|a| a.orphan.store(true, Ordering::Release));
                    }
                }
            }
        }
    }
    fn work(&self) {
        let mut g = self.state.lock();
        while let Some(a) = g.queue.pop_front() {
            drop(g);
            // a decoder bug must not leave waiters behind
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| a.force().is_ok()));
            g = self.state.lock();
            g.unfinished -= 1;
            self.cv.notify_all();
        }
        g.threads -= 1;
    }
}
/// An asset whose file is opened in the background. It has the shape the container announces, whatever is in the file.
struct Opening {
    path: PathBuf,
    stream: u32,
    rate: u32,
    channels: u32,
    frames: i64,
    how: OpenFn,
    real: OnceLock<std::result::Result<Arc<dyn AudioAsset>, String>>,
    /// No helper thread opens it.
    orphan: AtomicBool,
    /// The recording it is of.
    info: MediaInfo,
    /// Another one had taken its place when it was opened: whoever asked hears it, nobody after them.
    other: AtomicBool,
}
impl Opening {
    fn force(&self) -> Result<&Arc<dyn AudioAsset>> {
        let r = self.real.get_or_init(|| {
            let r = (self.how)(&self.path, self.stream, self.rate);
            if !pn_media::still(&self.path, &self.info) {
                self.other.store(true, Ordering::Release)
            }
            r.map_err(|e| {
                logw!("audio", "cannot open audio of {}: {e:#}", self.path.display());
                format!("{e:#}")
            })
        });
        match r {
            Ok(a) => Ok(a),
            Err(e) => bail!("{e}"),
        }
    }
    fn real(&self) -> Option<&Arc<dyn AudioAsset>> {
        self.real.get().and_then(|r| r.as_ref().ok())
    }
}
impl AudioAsset for Opening {
    fn sample_rate(&self) -> u32 {
        self.rate
    }
    fn channels(&self) -> u32 {
        self.channels
    }
    fn frames(&self) -> i64 {
        self.real().map_or(self.frames, |a| a.frames())
    }
    fn ready(&self) -> i64 {
        self.real().map_or(0, |a| a.ready())
    }
    fn read(&self, start: i64, out: &mut [f32]) {
        match self.real() {
            Some(a) if a.channels() == self.channels => a.read(start, out),
            Some(a) => adapt(&**a, self.channels as usize, start, out),
            None => out.fill(0.0),
        }
    }
    fn wait_ready(&self, up_to: i64) -> Result<()> {
        self.force()?.wait_ready(up_to)
    }
    fn wait_until(&self, up_to: i64, stop: &dyn Fn() -> bool) -> Result<()> {
        // the file opens on a helper thread; a slow disk does not answer whoever wants to stop
        while self.real.get().is_none() && !self.orphan.load(Ordering::Acquire) {
            if stop() {
                return Err(pn_media::MediaError::new(pn_media::Fault::Cancelled, "cancelled").into());
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        self.force()?.wait_until(up_to, stop)
    }
    fn peaks(&self, level: u32, channel: u32, a: i64, b: i64, out: &mut Vec<[f32; 2]>) {
        match self.real() {
            Some(r) => r.peaks(level, channel, a, b, out),
            None => out.extend((a..b).map(|_| [0.0; 2])),
        }
    }
    fn rms(&self, level: u32, channel: u32, a: i64, b: i64, out: &mut Vec<f32>) {
        match self.real() {
            Some(r) => r.rms(level, channel, a, b, out),
            None => out.extend((a..b).map(|_| 0.0)),
        }
    }
    fn peak_levels(&self) -> u32 {
        self.real().map_or(1, |a| a.peak_levels())
    }
    fn damage(&self) -> Vec<pn_media::Damage> {
        self.real().map_or_else(Vec::new, |a| a.damage())
    }
}
/// Reads an asset that has another number of channels than announced: missing ones are silent, surplus ones dropped.
fn adapt(a: &dyn AudioAsset, channels: usize, start: i64, out: &mut [f32]) {
    const N: usize = 1024;
    let c = a.channels().max(1) as usize;
    let mut buf = [0.0f32; N];
    let step = N / c;
    if step == 0 || channels == 0 {
        return out.fill(0.0);
    }
    for (k, o) in out.chunks_mut(step * channels).enumerate() {
        let n = o.len() / channels;
        a.read(start + (k * step) as i64, &mut buf[..n * c]);
        for (o, f) in o.chunks_exact_mut(channels).zip(buf.chunks_exact(c)) {
            for (i, v) in o.iter_mut().enumerate() {
                *v = f.get(i).copied().unwrap_or(0.0);
            }
        }
    }
}

/// In-memory asset: generated sounds, tests, bounced stems.
pub struct MemAsset {
    rate: u32,
    channels: u32,
    data: Vec<f32>,
    ready: AtomicI64,
}
impl MemAsset {
    /// `data` is interleaved.
    pub fn new(rate: u32, channels: u32, data: Vec<f32>) -> MemAsset {
        let n = data.len() as i64 / channels.max(1) as i64;
        MemAsset { rate, channels, data, ready: AtomicI64::new(n) }
    }
    pub fn mono(rate: u32, data: Vec<f32>) -> MemAsset {
        MemAsset::new(rate, 1, data)
    }
    /// Pretend only the first `n` frames have been conformed.
    pub fn set_ready(&self, n: i64) {
        self.ready.store(n, Ordering::Release)
    }
    pub fn data(&self) -> &[f32] {
        &self.data
    }
}
impl AudioAsset for MemAsset {
    fn sample_rate(&self) -> u32 {
        self.rate
    }
    fn channels(&self) -> u32 {
        self.channels
    }
    fn frames(&self) -> i64 {
        self.data.len() as i64 / self.channels as i64
    }
    fn ready(&self) -> i64 {
        self.ready.load(Ordering::Acquire)
    }
    fn read(&self, start: i64, out: &mut [f32]) {
        let c = self.channels as usize;
        let n = (out.len() / c) as i64;
        let end = self.ready();
        let (a, b) = (start.clamp(0, end), (start + n).clamp(0, end));
        if a >= b {
            out.fill(0.0);
            return;
        }
        let pre = (a - start) as usize * c;
        let len = (b - a) as usize * c;
        out[..pre].fill(0.0);
        out[pre..pre + len].copy_from_slice(&self.data[a as usize * c..b as usize * c]);
        out[pre + len..].fill(0.0);
    }
    fn wait_ready(&self, _: i64) -> Result<()> {
        self.ready.store(self.frames(), Ordering::Release);
        Ok(())
    }
    fn peaks(&self, level: u32, channel: u32, a: i64, b: i64, out: &mut Vec<[f32; 2]>) {
        let bin = 256i64 << (2 * level);
        let c = self.channels as usize;
        for i in a..b {
            let (s, e) = ((i * bin).clamp(0, self.frames()), ((i + 1) * bin).clamp(0, self.frames()));
            let mut m = [0.0f32; 2];
            for f in s..e {
                let v = self.data[f as usize * c + channel as usize];
                m = [m[0].min(v), m[1].max(v)];
            }
            out.push(m);
        }
    }
    fn peak_levels(&self) -> u32 {
        8
    }
}

/// How the channels of a source reach the stereo bus.
#[derive(Clone, Debug, PartialEq)]
pub enum ChannelMap {
    /// Channel n to both sides.
    Both(usize),
    /// Two channels straight through.
    Pair(usize, usize),
    /// Gains per source channel.
    Matrix(Vec<[f32; 2]>),
    Silent,
}
/// `mode` as in `Clip::channel_mode`: 0 = all/stereo, 1 = left→both, 2 = right→both, 3 = mono mix, 4+n = channel n→both.
/// Multichannel sources are downmixed per ITU-R BS.775 (centre and surrounds -3 dB, LFE dropped) in SMPTE order L R C LFE Ls Rs unless
/// `layout` lists channel labels.
pub fn channel_map(channels: usize, mode: u8, layout: &str) -> ChannelMap {
    if channels == 0 {
        return ChannelMap::Silent;
    }
    let down = || -> Vec<[f32; 2]> {
        const H: f32 = std::f32::consts::FRAC_1_SQRT_2;
        // a scene of sound: two cardioids, to the left and to the right (W + Y, W - Y; SN3D). B-format has W 3 dB down, and X before Y
        if layout.starts_with("ambisonic") && channels >= 4 {
            let (w, y, at) = match layout {
                l if l.ends_with("n3d") => (0.5, 0.5 / 3f32.sqrt(), 1),
                l if l.ends_with("b-format") => (H, 0.5, 2),
                _ => (0.5, 0.5, 1),
            };
            let mut m = vec![[0.0; 2]; channels];
            (m[0], m[at]) = ([w; 2], [y, -y]);
            return m;
        }
        let label = |l: &str| -> Option<[f32; 2]> {
            Some(match l.to_ascii_lowercase().as_str() {
                "l" | "fl" | "left" => [1.0, 0.0],
                "r" | "fr" | "right" => [0.0, 1.0],
                "c" | "fc" | "center" | "centre" => [H, H],
                "lfe" | "sub" => [0.0, 0.0],
                "ls" | "sl" | "lb" | "bl" | "lrs" | "rl" | "lss" | "lw" => [H, 0.0],
                "rs" | "sr" | "rb" | "br" | "rrs" | "rr" | "rss" | "rw" => [0.0, H],
                "cs" | "bc" | "s" => [0.5, 0.5],
                "m" | "mono" => [1.0, 1.0],
                _ => return None,
            })
        };
        let named: Vec<Option<[f32; 2]>> = layout.split([' ', ',', '/', '|']).filter(|s| !s.is_empty()).map(label).collect();
        if named.len() == channels && named.iter().all(Option::is_some) {
            return named.into_iter().flatten().collect();
        }
        let smpte: &[&str] = match channels {
            3 => &["l", "r", "c"],
            4 => &["l", "r", "ls", "rs"],
            5 => &["l", "r", "c", "ls", "rs"],
            6 => &["l", "r", "c", "lfe", "ls", "rs"],
            7 => &["l", "r", "c", "lfe", "cs", "ls", "rs"],
            8 => &["l", "r", "c", "lfe", "ls", "rs", "lb", "rb"],
            _ => &[],
        };
        (0..channels).map(|c| smpte.get(c).and_then(|l| label(l)).unwrap_or(if c % 2 == 0 { [1.0, 0.0] } else { [0.0, 1.0] })).collect()
    };
    match mode {
        0 => match channels {
            1 => ChannelMap::Both(0),
            2 => ChannelMap::Pair(0, 1),
            _ => ChannelMap::Matrix(down()),
        },
        1 => ChannelMap::Both(0),
        2 => ChannelMap::Both(if channels > 1 { 1 } else { 0 }),
        3 => match channels {
            1 => ChannelMap::Both(0),
            2 => ChannelMap::Matrix(vec![[0.5, 0.5]; 2]),
            _ => ChannelMap::Matrix(down().into_iter().map(|[l, r]| [(l + r) * 0.5; 2]).collect()),
        },
        n => {
            let c = n as usize - 4;
            if c < channels { ChannelMap::Both(c) } else { ChannelMap::Silent }
        }
    }
}
impl ChannelMap {
    /// What goes to the left and the right from every channel, of interleaved frames.
    pub fn apply_matrix(m: &[[f32; 2]], x: &[f32], channels: usize, l: &mut [f32], r: &mut [f32]) {
        for ((l, r), f) in l.iter_mut().zip(r.iter_mut()).zip(x.chunks_exact(channels)) {
            let (mut a, mut b) = (0.0, 0.0);
            for (v, g) in f.iter().zip(m) {
                a += v * g[0];
                b += v * g[1];
            }
            *l = a;
            *r = b;
        }
    }
    /// Interleaved source frames to planar stereo.
    pub fn apply(&self, x: &[f32], channels: usize, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(r.len());
        let (l, r) = (&mut l[..n], &mut r[..n]);
        match self {
            ChannelMap::Silent => {
                l.fill(0.0);
                r.fill(0.0);
            }
            ChannelMap::Both(c) => {
                for ((l, r), f) in l.iter_mut().zip(r.iter_mut()).zip(x.chunks_exact(channels)) {
                    *l = f[*c];
                    *r = f[*c];
                }
            }
            ChannelMap::Pair(a, b) => {
                if channels == 2 && (*a, *b) == (0, 1) {
                    for ((l, r), f) in l.iter_mut().zip(r.iter_mut()).zip(x.as_chunks::<2>().0) {
                        *l = f[0];
                        *r = f[1];
                    }
                } else {
                    for ((l, r), f) in l.iter_mut().zip(r.iter_mut()).zip(x.chunks_exact(channels)) {
                        *l = f[*a];
                        *r = f[*b];
                    }
                }
            }
            ChannelMap::Matrix(m) => ChannelMap::apply_matrix(m, x, channels, l, r),
        }
    }
}

/// Contiguous sliding window over a stereo stream addressed by absolute (virtual) frame index.
pub(crate) struct Window {
    l: Vec<f32>,
    r: Vec<f32>,
    base: i64,
    len: usize,
}
impl Window {
    /// `cap` must be at least twice the largest span ever requested.
    pub fn new(cap: usize) -> Window {
        Window { l: vec![0.0; cap], r: vec![0.0; cap], base: 0, len: 0 }
    }
    pub fn clear(&mut self) {
        self.len = 0
    }
    /// Makes [lo, hi) available, calling `fetch(start, l, r)` for what is missing.
    pub fn ensure(&mut self, lo: i64, hi: i64, mut fetch: impl FnMut(i64, &mut [f32], &mut [f32])) {
        let cap = self.l.len();
        debug_assert!((hi - lo) as usize <= cap, "window of {} frames in {cap}", hi - lo);
        let end = self.base + self.len as i64;
        if self.len == 0 || lo < self.base || lo > end {
            self.base = lo;
            self.len = 0;
        }
        if hi - self.base > cap as i64 {
            let drop = ((lo - self.base) as usize).min(self.len);
            self.l.copy_within(drop..self.len, 0);
            self.r.copy_within(drop..self.len, 0);
            self.len -= drop;
            self.base += drop as i64;
        }
        let have = self.base + self.len as i64;
        if hi > have {
            let n = (hi - have) as usize;
            let at = self.len;
            fetch(have, &mut self.l[at..at + n], &mut self.r[at..at + n]);
            self.len += n;
        }
    }
    pub fn left(&self) -> &[f32] {
        &self.l[..self.len]
    }
    pub fn right(&self) -> &[f32] {
        &self.r[..self.len]
    }
    pub fn base(&self) -> i64 {
        self.base
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_model::{AudioStream, MediaInfo};
    static GATE: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());
    /// "slow" opens when the gate does, "gone" fails, "mono" has other channels than announced.
    fn opener(p: &Path, _: u32, rate: u32) -> Result<Arc<dyn AudioAsset>> {
        let ramp = |n: usize| (0..n).map(|i| i as f32).collect::<Vec<f32>>();
        match p.to_str().unwrap() {
            "/slow" => {
                let mut g = GATE.0.lock();
                while !*g {
                    GATE.1.wait(&mut g);
                }
                Ok(Arc::new(MemAsset::new(rate, 2, ramp(2000))))
            }
            "/mono" => Ok(Arc::new(MemAsset::mono(rate, ramp(3000)))),
            _ => bail!("no such file"),
        }
    }
    fn item(path: &str, channels: u32) -> MediaItem {
        let audio = vec![AudioStream { channels, sample_rate: 48000, duration: Time::from_scale(900, 48000), ..Default::default() }];
        MediaItem { path: path.into(), info: MediaInfo { audio, ..Default::default() }, ..Default::default() }
    }
    #[test]
    fn files_open_without_holding_up_the_mix() {
        let m = MediaAssets::opening_with(opener);
        let a = m.get(&item("/slow", 2), 0, 48000).unwrap();
        // the gate is shut: the asset already has its announced shape and is silent
        assert_eq!((a.channels(), a.frames(), a.ready(), a.sample_rate()), (2, 900, 0, 48000));
        let mut x = [1.0f32; 8];
        a.read(10, &mut x);
        assert_eq!(x, [0.0; 8]);
        m.settle(Duration::from_millis(5));
        assert_eq!(a.ready(), 0);
        let b = m.get(&item("/slow", 2), 0, 48000).unwrap();
        *GATE.0.lock() = true;
        GATE.1.notify_all();
        m.settle(Duration::from_secs(20));
        assert_eq!((a.frames(), a.ready(), b.ready()), (1000, 1000, 1000));
        a.read(10, &mut x);
        assert_eq!(x, [20.0, 21.0, 22.0, 23.0, 24.0, 25.0, 26.0, 27.0]);
        assert_eq!(m.open.lock().len(), 1);
        drop((a, b));
        m.trim();
        assert!(m.open.lock().is_empty());
        // streams that do not exist are not opened at all
        assert!(m.get(&item("/slow", 2), 3, 48000).is_none());
        let silent = MediaItem { offline: true, ..item("/slow", 2) };
        assert!(m.get(&silent, 0, 48000).is_none());
    }
    #[test]
    fn failures_are_reported_and_not_retried_at_once() {
        let m = MediaAssets::opening_with(opener);
        let a = m.get(&item("/gone", 2), 0, 48000).unwrap();
        let e = a.wait_ready(0).unwrap_err();
        assert!(e.to_string().contains("no such file"), "{e}");
        assert!(m.get(&item("/gone", 2), 0, 48000).is_none());
        // without any facts it has to be opened on the spot
        assert!(m.get(&MediaItem { path: "/gone2".into(), ..Default::default() }, 0, 48000).is_none());
        let b = m.get(&MediaItem { path: "/mono".into(), ..Default::default() }, 0, 48000).unwrap();
        assert_eq!((b.channels(), b.ready()), (1, 3000));
    }
    static READ: Mutex<Vec<i64>> = Mutex::new(Vec::new());
    /// Never conformed, and tells where it is read.
    struct Raw;
    impl AudioAsset for Raw {
        fn sample_rate(&self) -> u32 {
            48000
        }
        fn channels(&self) -> u32 {
            2
        }
        fn frames(&self) -> i64 {
            480_000
        }
        fn ready(&self) -> i64 {
            0
        }
        fn read(&self, start: i64, out: &mut [f32]) {
            READ.lock().push(start);
            out.fill(0.0)
        }
        fn wait_ready(&self, _: i64) -> Result<()> {
            Ok(())
        }
        fn peaks(&self, _: u32, _: u32, _: i64, _: i64, _: &mut Vec<[f32; 2]>) {}
        fn peak_levels(&self) -> u32 {
            0
        }
    }
    #[test]
    fn what_is_prepared_is_opened_and_conformed_from_there() {
        let m = MediaAssets::opening_with(|_, _, _| Ok(Arc::new(Raw)));
        let mut p = Project::default();
        for id in [7, 8] {
            p.media.insert(id, Arc::new(MediaItem { id, ..item(&format!("/raw{id}"), 2) }));
        }
        let c = |id, media, at: i64, src: i64| {
            let t = |s: i64| Time::SECOND * s;
            Arc::new(pn_model::Clip { id, media, start: t(at), dur: t(5), src_in: t(src), ..Default::default() })
        };
        let t = pn_model::Track { id: 1, kind: pn_model::TrackKind::Audio, clips: vec![c(2, 7, 0, 3), c(3, 8, 5, 0)], ..Default::default() };
        let s = Sequence { audio: vec![Arc::new(t)], ..Default::default() };
        let at = |s: f64| Time::from_secs(s);
        // asked for the first time the file is only opened; nobody waits for it
        // not what may not be opened
        prepare(&p, &s, (at(1.0), at(2.0)), 48000, &m, &|_| false);
        assert!(m.open.lock().is_empty());
        let all = |_: &Path| true;
        prepare(&p, &s, (at(1.0), at(2.0)), 48000, &m, &all);
        m.settle(Duration::from_secs(20));
        READ.lock().clear();
        prepare(&p, &s, (at(1.0), at(2.0)), 48000, &m, &all);
        assert_eq!(*READ.lock(), [4 * 48000], "from where it sounds");
        // across the cut the next file too
        prepare(&p, &s, (at(4.5), at(6.5)), 48000, &m, &all);
        m.settle(Duration::from_secs(20));
        READ.lock().clear();
        prepare(&p, &s, (at(4.5), at(6.5)), 48000, &m, &all);
        assert_eq!(*READ.lock(), [(7.5 * 48000.0) as i64, 0]);
    }
    #[test]
    fn announced_channels_are_kept() {
        let m = MediaAssets::opening_with(opener);
        let a = m.get(&item("/mono", 2), 0, 48000).unwrap();
        a.wait_ready(900).unwrap();
        assert_eq!(a.channels(), 2);
        let mut x = vec![9.0f32; 5000];
        a.read(100, &mut x);
        assert!(x.as_chunks::<2>().0.iter().enumerate().all(|(i, f)| *f == [(100 + i) as f32, 0.0]));
    }
    #[test]
    fn downmix_is_itu() {
        let h = std::f32::consts::FRAC_1_SQRT_2;
        assert_eq!(channel_map(6, 0, ""), ChannelMap::Matrix(vec![[1., 0.], [0., 1.], [h, h], [0., 0.], [h, 0.], [0., h]]));
        assert_eq!(channel_map(6, 0, "C L R Ls Rs LFE"), ChannelMap::Matrix(vec![[h, h], [1., 0.], [0., 1.], [h, 0.], [0., h], [0., 0.]]));
        assert_eq!(channel_map(2, 0, "stereo"), ChannelMap::Pair(0, 1));
        assert_eq!(channel_map(1, 0, ""), ChannelMap::Both(0));
        assert_eq!(channel_map(2, 2, ""), ChannelMap::Both(1));
        assert_eq!(channel_map(8, 4 + 7, ""), ChannelMap::Both(7));
        assert_eq!(channel_map(2, 4 + 7, ""), ChannelMap::Silent);
        let (mut l, mut r) = ([0.0; 2], [0.0; 2]);
        channel_map(2, 3, "").apply(&[1.0, 0.0, 0.5, 0.5], 2, &mut l, &mut r);
        assert_eq!((l, r), ([0.5, 0.5], [0.5, 0.5]));
    }
    #[test]
    fn mem_asset_pads_with_silence() {
        let a = MemAsset::new(48000, 2, (0..20).map(|x| x as f32).collect());
        let mut o = [9.0; 8];
        a.read(-2, &mut o);
        assert_eq!(o, [0., 0., 0., 0., 0., 1., 2., 3.]);
        a.read(9, &mut o);
        assert_eq!(o, [18., 19., 0., 0., 0., 0., 0., 0.]);
        a.set_ready(5);
        a.read(4, &mut o);
        assert_eq!(o, [8., 9., 0., 0., 0., 0., 0., 0.]);
    }
    #[test]
    fn window_slides() {
        let mut w = Window::new(64);
        let mut calls = vec![];
        for lo in (0..500).step_by(7) {
            w.ensure(lo, lo + 30, |s, l, r| {
                calls.push((s, l.len()));
                for (i, (l, r)) in l.iter_mut().zip(r).enumerate() {
                    *l = (s + i as i64) as f32;
                    *r = -*l;
                }
            });
            let o = (lo - w.base()) as usize;
            for i in 0..30 {
                assert_eq!(w.left()[o + i], (lo + i as i64) as f32);
                assert_eq!(w.right()[o + i], -(lo + i as i64) as f32);
            }
        }
        assert!(calls.iter().skip(1).all(|c| c.1 <= 7), "only new frames are read");
        w.ensure(-10, 5, |s, l, _| l.iter_mut().enumerate().for_each(|(i, l)| *l = (s + i as i64) as f32));
        assert_eq!(w.left()[0], -10.0);
    }
}
