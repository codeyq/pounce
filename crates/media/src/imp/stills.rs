//! Still images and numbered image sequences as video sources.
use super::cache::{Photo, cache};
use super::image::{self, Picture};
use super::ident;
use super::track::FileId;
use super::wait::{self, Done, Ticket, Waiter, cancelled, finish};
use super::{animated, cdng, exec, exr_read, format, raw, runs, vector};
use crate::*;
use parking_lot::{Condvar, Mutex};
use pn_base::numbered::{self, Numbered};
use pn_base::sys::{self, Qos};
use pn_model::{Decode, Members, Numbered as Asked, Pictures as How};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// A still is usable for any length; this is what its stream reports.
pub const STILL: Time = Time(24 * 3600 * FLICKS);
const IMAGES: &[&str] = &[
    "png", "jpg", "jpeg", "jpe", "tif", "tiff", "heic", "heif", "hif", "avif", "exr", "dpx", "cin", "bmp", "gif", "webp", "jp2", "j2k", "j2c", "jph", "jhc", "jxl",
    "tga", "psd", "psb", "svg", "pdf", "ai", "apng", "dng", "arw", "cr2", "cr3", "nef", "nrw", "raf", "orf", "rw2", "pef", "srw", "3fr", "iiq", "rwl", "hdr",
];
/// Formats of film and effects, one picture a file.
const FILM: &[&str] = &["exr", "dpx", "cin", "j2c"];
pub fn is_film(p: &Path) -> bool {
    FILM.contains(&file_ext(&p.to_string_lossy()).as_str()) || cdng::is_film(p)
}
pub fn is_image(p: &Path) -> bool {
    IMAGES.contains(&file_ext(&p.to_string_lossy()).as_str()) || super::lottie::is_lottie(p)
}
/// The files behind a path: one for a still, the pictures of a sequence.
pub struct Files {
    /// By place in the sequence; where a file is missing the picture before it (at the beginning the one behind) stands in.
    pub list: Vec<PathBuf>,
    pub first: i64,
    pub gaps: Vec<i64>,
    pub sequence: bool,
}
/// Which pictures a path stands for: what is known of the item; else a run that was asked for (with holes), the files of a pattern, of a film format
/// those around it that are numbered without a hole and have its size (an import takes holes along); else the file.
pub fn meant(p: &Path, d: &Decode) -> Result<How> {
    if d.pictures != How::Auto {
        return Ok(d.pictures);
    }
    if d.numbered == Asked::Run {
        if let Some(run) = runs::around(p) {
            let (first, last) = (run[0].0, run[run.len() - 1].0);
            ensure!(last - first < 10_000_000, "image sequence numbered {first} to {last} is too sparse");
            return Ok(How::run(first, (last - first + 1) as u32));
        }
    }
    if !p.exists() {
        if let Some(n) = Numbered::pattern(p) {
            let m = n.members();
            let (Some(first), Some(last)) = (m.first(), m.last()) else { bail!("no files match {}", p.display()) };
            ensure!(last - first < 10_000_000, "image sequence numbered {first} to {last} is too sparse");
            return Ok(How::run(*first, (last - first + 1) as u32));
        }
    }
    ensure!(p.is_file(), "cannot open {}", p.display());
    if let Some((n, k)) = Numbered::of(p).filter(|_| is_film(p) && d.numbered != Asked::Single) {
        let all = n.members();
        let run = numbered::around(&all, k, 0);
        let size = |k: i64| cdng::size(&n.path(k)).or_else(|| image::facts(&n.path(k)).ok().map(|x| (x.w, x.h)));
        if let Some(own) = size(k).filter(|_| run.len() > 1) {
            let at = run.partition_point(|x| *x < k);
            let before = run[..at].iter().rev().take_while(|k| size(**k).is_none_or(|s| s == own)).count();
            let after = run[at + 1..].iter().take_while(|k| size(**k).is_none_or(|s| s == own)).count();
            if before + after > 0 {
                return Ok(How::run(k - before as i64, (before + after + 1) as u32));
            }
        }
    }
    Ok(How::One)
}
/// The files behind a path, as they are meant.
pub fn files(p: &Path, d: &Decode) -> Result<Files> {
    files_of(p, meant(p, d)?)
}
pub fn files_of(p: &Path, how: How) -> Result<Files> {
    let How::Run { first, frames, .. } = how else {
        ensure!(p.is_file(), "cannot open {}", p.display());
        return Ok(Files { list: vec![p.to_path_buf()], first: 0, gaps: vec![], sequence: false });
    };
    let n = Numbered::any(p).with_context(|| format!("{} has no number", p.display()))?;
    let mut list: Vec<PathBuf> = Vec::with_capacity(frames as usize);
    let mut gaps = vec![];
    for (i, k) in (first..first + frames as i64).enumerate() {
        match (n.has(k), list.last()) {
            (true, _) => list.push(n.path(k)),
            (false, last) => {
                gaps.push(i as i64);
                list.push(last.cloned().unwrap_or_default())
            }
        }
    }
    let Some(head) = list.iter().find(|f| !f.as_os_str().is_empty()).cloned() else {
        return Err(MediaError::new(Fault::Missing, format!("none of the {frames} pictures from {} on is there", n.path(first).display())).into());
    };
    list.iter_mut().take_while(|f| f.as_os_str().is_empty()).for_each(|f| *f = head.clone());
    Ok(Files { list, first, gaps, sequence: true })
}
/// The times of a file that is an animation: one file, one layer.
pub(super) fn animation(f: &Files, d: &Decode) -> Result<Option<animated::Times>> {
    if f.sequence || d.part > 0 { Ok(None) } else { animated::Times::of(&f.list[0]) }
}
/// The facts of the first picture that has any.
fn of_first(f: &Files, d: &Decode) -> Result<(PathBuf, image::Facts)> {
    let mut first = None;
    let mut last = None;
    for p in f.list.iter().filter(|p| last.replace(*p) != Some(*p)) {
        match image::facts_in(p, d, f.sequence) {
            Ok(x) => return Ok((p.clone(), x)),
            Err(e) => drop(first.get_or_insert(e)),
        }
    }
    Err(first.unwrap_or_else(|| anyhow!("no picture")))
}
/// What pictures are in common: so many a second (what was chosen, what the files say, else 24), in this shape (see `Pictures::Run`).
fn common(d: &Decode, how: How, x: &image::Facts) -> (FrameRate, (u32, u32)) {
    let (rate, shape) = if let How::Run { rate, shape, .. } = how { (rate, shape) } else { (None, (0, 0)) };
    (d.rate.or(rate).or(x.rate).unwrap_or(FrameRate::new(24, 1)), if shape.0 > 0 && shape.1 > 0 { shape } else { (x.w, x.h) })
}
/// The same of a sequence whose first pictures may be gone.
pub fn common_of(path: &Path, how: How, d: &Decode) -> Result<(FrameRate, (u32, u32))> {
    Ok(common(d, how, &of_first(&files_of(path, how)?, d)?.1))
}
/// What a Lottie file is.
fn animated_drawing(path: &Path, d: &Decode) -> Result<MediaInfo> {
    let film = super::lottie::Film::open(path, d.part)?;
    let id = FileId::of(path)?;
    let v = film.stream();
    Ok(MediaInfo {
        container: "animation".into(),
        duration: v.duration,
        file_size: id.size,
        mtime_ns: id.mtime_ns,
        fingerprint: pn_demux::fingerprint(&pn_demux::Reader::open(path)?),
        meta: film.meta(),
        color_space: "srgb".into(),
        color_reason: "drawn by the system".into(),
        color_confidence: 0.9,
        range_hint: 1,
        video: vec![v],
        ..Default::default()
    })
}
pub fn probe(path: &Path, d: &Decode) -> Result<MediaInfo> {
    if super::lottie::is_lottie(path) {
        return animated_drawing(path, d);
    }
    let how = meant(path, d)?;
    let f = files_of(path, how)?;
    let (file, x) = of_first(&f, d)?;
    let id = FileId::of(&file)?;
    let moving = animation(&f, d)?;
    let (rate, mut shape) = common(d, how, &x);
    let n = f.list.len() as i64;
    let duration = match &moving {
        Some(m) => m.duration(),
        None if f.sequence => rate.from_frame(n),
        None => STILL,
    };
    let mut meta = x.meta.clone();
    if let Some(m) = &moving {
        meta.insert("animation.plays".into(), if m.plays == 0 { "forever".into() } else { m.plays.to_string() });
        if m.cut {
            meta.insert("animation.cut".into(), "true".into());
        }
    }
    let mut members = Members::default();
    let mut fingerprint = pn_demux::fingerprint(&pn_demux::Reader::open(&file)?);
    if f.sequence {
        meta.insert("sequence.first".into(), f.first.to_string());
        meta.insert("sequence.last".into(), (f.first + n - 1).to_string());
        if !f.gaps.is_empty() {
            meta.insert("sequence.holes".into(), runs::spans(&f.gaps, f.first));
            meta.insert("sequence.missing".into(), f.gaps.len().to_string());
        }
        let of = Numbered::any(path).context("no number")?;
        let (before, after) = (beside(&of, f.first - 1, -1), beside(&of, f.first + n, 1));
        for (key, n) in [("sequence.before", before), ("sequence.after", after)] {
            if n > 0 {
                meta.insert(key.into(), n.to_string());
            }
        }
        members = ident::members(path, f.first, n as u32, None, true);
        let sizes = ident::sizes(path, f.first, n as u32);
        // all of them have another size than they had: then that is the size of the sequence
        if let Some((_, s)) = sizes.first().filter(|a| sizes.len() as i64 * 2 > n && sizes.iter().all(|b| a.1 == b.1)) {
            shape = *s
        }
        let other: Vec<_> = sizes.iter().filter(|s| !pn_model::same_shape(s.1, shape)).collect();
        if !other.is_empty() {
            meta.insert("sequence.shapes".into(), other.iter().map(|(i, (w, h))| format!("{i}:{w}x{h}")).collect::<Vec<_>>().join(","));
        }
        // what any of them holds
        fingerprint = members.0.iter().fold(n as u64, |h, m| hash64(&(m >> 32).to_le_bytes(), h));
    }
    // the timecode that the pictures say, else the numbers of the files; the first one that is there may not be the first of them
    let said = x.meta.get("timecode").and_then(|t| rate.parse_timecode(t)).map(|(n, drop)| {
        // (it also stands in for those that are missing before it)
        let at = (0..f.list.len() as i64).find(|i| f.list[*i as usize] == file && f.gaps.binary_search(i).is_err()).unwrap_or(0);
        ((n - at).max(0), drop)
    });
    Ok(MediaInfo {
        container: match &moving {
            Some(_) => "animation",
            None if f.sequence => "image_sequence",
            None => "image",
        }
        .into(),
        duration,
        file_size: if f.sequence { f.list.iter().enumerate().filter(|(i, _)| f.gaps.binary_search(&(*i as i64)).is_err()).filter_map(|(_, p)| std::fs::metadata(p).ok()).map(|m| m.len()).sum() } else { id.size },
        mtime_ns: id.mtime_ns,
        fingerprint,
        video: vec![moving.map_or_else(|| stream(&f, &x, shape, rate, duration), |m| m.stream(&x))],
        start_tc: f.sequence.then(|| said.map_or(f.first, |s| s.0)),
        drop_frame: f.sequence && said.is_some_and(|s| s.1),
        tc_rate: f.sequence.then_some(rate),
        meta,
        color_space: x.space,
        color_reason: x.reason,
        color_confidence: 0.9,
        range_hint: 1,
        members,
        ..Default::default()
    })
}
/// How many files are numbered on from `k`, at most a million.
fn beside(n: &Numbered, k: i64, step: i64) -> i64 {
    (0..1_000_000).take_while(|i| k + i * step >= 0 && n.has(k + i * step)).count() as i64
}
/// Pictures that lie beside a sequence since it was imported: their files.
pub fn new_beside(path: &Path, was: &MediaInfo) -> Vec<PathBuf> {
    let How::Run { first, frames, .. } = was.pictures() else { return vec![] };
    let Some(n) = Numbered::any(path) else { return vec![] };
    let had = |k: &str| was.meta.get(k).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
    // (which of them are new is known by how many there were: those are not counted again)
    let (low, high) = (first - had("sequence.before"), first + frames as i64 + had("sequence.after"));
    let before = (low - beside(&n, low - 1, -1)..low).map(|k| n.path(k));
    let after = (high..high + beside(&n, high, 1)).map(|k| n.path(k));
    before.chain(after).collect()
}
/// Pictures of a sequence that have another shape than the sequence, by their place, with their sizes.
pub fn other_shapes(path: &Path, info: &MediaInfo) -> Vec<(i64, (u32, u32))> {
    let How::Run { first, frames, shape, .. } = info.pictures() else { return vec![] };
    let one = |t: &str| {
        let (i, s) = t.split_once(':')?;
        let (w, h) = s.split_once('x')?;
        Some((i.parse().ok()?, (w.parse().ok()?, h.parse().ok()?)))
    };
    let mut sizes: BTreeMap<i64, (u32, u32)> = info.meta.get("sequence.shapes").into_iter().flat_map(|t| t.split(',')).filter_map(one).collect();
    // what was looked at since is known better
    sizes.extend(ident::sizes(path, first, frames));
    sizes.into_iter().filter(|s| (0..frames as i64).contains(&s.0) && !pn_model::same_shape(s.1, shape)).collect()
}
fn stream(f: &Files, x: &image::Facts, shape: (u32, u32), rate: FrameRate, duration: Time) -> VideoStream {
    VideoStream {
        codec: if x.kind == cdng::KIND { cdng::CODEC } else { "image" }.into(),
        profile: format!("{} {}-bit", x.kind, x.bits),
        fourcc: x.kind.clone(),
        width: shape.0,
        height: shape.1,
        coded_w: shape.0,
        coded_h: shape.1,
        par: 1.0,
        rate,
        frames: f.list.len() as i64,
        duration,
        bit_depth: x.bits,
        chroma: 0,
        alpha: x.alpha,
        raw: x.raw,
        intra_only: true,
        ..Default::default()
    }
}

// ------------------------------------------------------------------ source
struct Req {
    frame: i64,
    prio: Priority,
    seq: u64,
    waiters: Vec<Waiter>,
}
struct Stream {
    id: u64,
    next: i64,
    dir: i64,
    ahead: i64,
    step: i64,
    seen: Instant,
    /// Of a render: what it has passed is not needed again.
    once: bool,
}
#[derive(Default)]
struct State {
    closed: bool,
    workers: usize,
    seq: u64,
    reqs: Vec<Req>,
    flying: HashSet<i64>,
    failed: HashMap<i64, Fault>,
    streams: Vec<Stream>,
}
impl State {
    /// A render needs this picture, and nobody else does.
    fn once(&self, i: i64) -> bool {
        let other = |s: &Stream| !s.once && (0..=s.ahead).any(|k| s.next + k * s.step * s.dir == i);
        self.streams.iter().any(|s| s.once) && !self.streams.iter().any(other) && !self.reqs.iter().any(|r| r.frame == i && r.prio != Priority::Background)
    }
}
/// Pictures that are decoded one by one, by calls that take a while.
pub(super) trait Pictures: Send + Sync {
    fn info(&self) -> &VideoStream;
    fn count(&self) -> i64;
    fn at(&self, t: Time) -> i64;
    fn pts(&self, i: i64) -> Time;
    /// The picture; a fault when it is not what it should be.
    fn decode(&self, i: i64) -> Result<(VideoFrame, Option<Fault>)>;
    /// Pictures that are known not to be there, in order.
    fn gaps(&self) -> &[i64] {
        &[]
    }
    /// Why another picture stands in for one, in words.
    fn instead(&self, i: i64, fault: Fault) -> Option<String> {
        let _ = (i, fault);
        None
    }
    /// Refused when the file is another one than when it was opened.
    fn unchanged(&self) -> Result<()> {
        Ok(())
    }
    /// A photo of camera RAW: it is made when it is its turn. Which one it is.
    fn develops(&self) -> Option<u64> {
        None
    }
    /// A photo of camera RAW, also as its camera showed it: of those some are kept, and not as many as there is memory for.
    fn photo(&self) -> bool {
        false
    }
}
/// A picture of one plane in the middle of a larger one, which is empty around it.
fn lie_in(pb: &PixelBuffer, (w, h): (u32, u32)) -> Result<PixelBuffer> {
    ensure!(w <= 16384 && h <= 16384, "{}x{} in the shape of its sequence is larger than the 16384 pixels per side the GPU supports", pb.width(), pb.height());
    let (left, top) = (((w - pb.width()) / 2) as usize, ((h - pb.height()) / 2) as usize);
    let mut all = PixelBuffer::new(w, h, pb.format())?;
    pb.map_read(0, |from, row| {
        let px = match &pb.format().to_be_bytes() {
            b"BGRA" => 4,
            _ => 8,
        };
        let (n, own) = (pb.width() as usize * px, pb.height() as usize);
        all.map_write(0, |to, r| {
            to.fill(0);
            for y in 0..own {
                to[(y + top) * r + left * px..][..n].copy_from_slice(&from[y * row..][..n])
            }
        })
    })??;
    Ok(all.freeze())
}
/// The files of a still or a run.
struct Run {
    path: PathBuf,
    sequence: bool,
    /// The number of the first of `files`.
    first: i64,
    decode: Decode,
    view: View,
    files: Vec<PathBuf>,
    /// Frames without a file of their own, in order.
    gaps: Vec<i64>,
    info: VideoStream,
    /// The one file of a still, as it was opened. (The pictures of a run come and go one by one.)
    own: Option<FileId>,
}
struct Inner {
    id: u32,
    pics: Box<dyn Pictures>,
    st: Mutex<State>,
    cv: Condvar,
}
pub struct Stills(Arc<Inner>);
const WORKERS: usize = 4;
const MAX_QUEUE: usize = 64;

impl Stills {
    pub fn open(id: u32, path: &Path, how: How, f: Files, o: &OpenOptions) -> Result<Stills> {
        let d = &o.decode;
        if !f.sequence && super::lottie::is_lottie(&f.list[0]) {
            return Ok(Stills::of(id, Box::new(super::lottie::Moving::new(&f.list[0], d, o.view)?)));
        }
        if !f.gaps.is_empty() {
            logw!("media", "{}: {} frames of the sequence are missing; the one before stands in", path.display(), f.gaps.len())
        }
        if let Some(t) = animation(&f, d)? {
            return Ok(Stills::of(id, Box::new(animated::Moving::new(&f.list[0], t)?)));
        }
        // (a photo that is developed is opened once: the engine that says what it is develops it)
        let develops = !f.sequence && d.raw.reduce < crate::STANDS_IN && raw::is_raw(&f.list[0]);
        let x = if develops { raw::developed_next(|| of_first(&f, d)) } else { of_first(&f, d) }?.1;
        let (rate, shape) = common(d, how, &x);
        let duration = if f.sequence { rate.from_frame(f.list.len() as i64) } else { STILL };
        let info = stream(&f, &x, shape, rate, duration);
        let own = if f.sequence { None } else { Some(FileId::of_alone(&f.list[0])?) };
        Ok(Stills::of(id, Box::new(Run { path: path.to_path_buf(), first: f.first, sequence: f.sequence, decode: *d, view: o.view, info, files: f.list, gaps: f.gaps, own })))
    }
    pub(super) fn of(id: u32, pics: Box<dyn Pictures>) -> Stills {
        Stills(Arc::new(Inner { id, pics, st: Mutex::default(), cv: Condvar::new() }))
    }
}
impl Drop for Stills {
    fn drop(&mut self) {
        let w: Vec<Waiter> = {
            let mut st = self.0.st.lock();
            st.closed = true;
            st.streams.clear();
            st.reqs.drain(..).flat_map(|r| r.waiters).collect()
        };
        cache().clear_windows(self.0.id);
        cache().remove_concealed(self.0.id);
        self.0.cv.notify_all();
        finish(w, cancelled("source closed"))
    }
}
impl VideoSource for Stills {
    fn info(&self) -> &VideoStream {
        self.0.pics.info()
    }
    fn frame_count(&self) -> i64 {
        self.0.pics.count()
    }
    fn frame_at(&self, t: Time) -> i64 {
        self.0.pics.at(t).clamp(0, self.frame_count() - 1)
    }
    fn frame_pts(&self, i: i64) -> Time {
        self.0.pics.pts(i.clamp(0, self.frame_count() - 1))
    }
    fn try_get(&self, i: i64) -> Option<FrameRef> {
        cache().get(self.0.id, i)
    }
    fn try_get_near(&self, i: i64, max_dist: i64) -> Option<FrameRef> {
        cache().near(self.0.id, i, max_dist)
    }
    fn get(&self, i: i64) -> Result<FrameRef> {
        wait::collect(1, &crate::Ask::default(), |_, t| self.want(i, Priority::Interactive, t))
            .pop()
            .unwrap_or_else(|| Err(anyhow!("no answer")))
    }
    fn want(&self, i: i64, prio: Priority, t: Ticket) {
        if let Err(e) = self.0.check(i) {
            return t.answer(Err(e));
        }
        match cache().get_as(self.0.id, i, prio) {
            Some(f) => {
                self.0.seen(i, prio);
                t.answer(Ok(f))
            }
            None => self.0.enqueue(i, prio, Waiter::Need(t)),
        }
    }
    fn request(&self, i: i64, prio: Priority, done: Done) {
        exec::throttle();
        if let Err(e) = self.0.check(i) {
            return finish(vec![Waiter::Show(done)], Err(MediaError::from_error(e)));
        }
        match cache().get_as(self.0.id, i, prio) {
            Some(f) => {
                self.0.seen(i, prio);
                finish(vec![Waiter::Show(done)], Ok(f))
            }
            None => self.0.enqueue(i, prio, Waiter::Show(done)),
        }
    }
    fn forget(&self, i: i64) {
        cache().remove(self.0.id, i)
    }
    fn damage(&self) -> Vec<crate::Damage> {
        let mut bad: Vec<(i64, Fault)> = self.0.st.lock().failed.iter().map(|(i, f)| (*i, *f)).collect();
        bad.extend(self.0.pics.gaps().iter().map(|i| (*i, Fault::Unreadable)));
        bad.sort_unstable_by_key(|x| x.0);
        bad.into_iter().map(|(i, fault)| crate::Damage { from: i, to: i + 1, fault }).collect()
    }
    fn hint(&self, stream: u64, next: i64, dir: i32, ahead: u32, step: u32) {
        self.0.hint(false, stream, next, dir, ahead, step)
    }
    fn hint_once(&self, stream: u64, next: i64, dir: i32, ahead: u32, step: u32) {
        self.0.hint(true, stream, next, dir, ahead, step)
    }
    fn instead(&self, i: i64) -> Option<String> {
        let gap = self.0.pics.gaps().binary_search(&i).is_ok();
        let fault = if gap { Fault::Missing } else { *self.0.st.lock().failed.get(&i)? };
        self.0.pics.instead(i, fault)
    }
    fn is_hardware(&self) -> bool {
        false
    }
    fn unchanged(&self) -> Result<()> {
        self.0.pics.unchanged()
    }
}
impl Inner {
    fn hint(self: &Arc<Self>, once: bool, stream: u64, next: i64, dir: i32, ahead: u32, step: u32) {
        let n = self.pics.count();
        let mut st = self.st.lock();
        st.streams.retain(|s| {
            let live = s.seen.elapsed() < Duration::from_secs(3);
            if !live && s.id != stream {
                cache().set_window(self.id, s.id, None, false)
            }
            live && s.id != stream
        });
        if dir == 0 || st.closed || n == 1 {
            return cache().set_window(self.id, stream, None, false);
        }
        let v = self.pics.info();
        let bytes = v.coded_w as u64 * v.coded_h as u64 * if v.codec == "image" { 8 } else { 4 };
        let (next, dir, step) = (next.clamp(0, n - 1), dir.signum() as i64, step.max(1) as i64);
        let ahead = (ahead as i64).min(cache().allowance(bytes, cache().window_count() + 1)).min(64);
        let far = (next + dir * ahead * step).clamp(0, n - 1);
        cache().set_window(self.id, stream, Some((next.min(far), next.max(far))), once);
        st.streams.push(Stream { id: stream, next, dir, ahead, step, seen: Instant::now(), once });
        self.staff(&mut st);
        self.cv.notify_all();
    }
    fn check(&self, i: i64) -> Result<()> {
        let n = self.pics.count();
        ensure!((0..n).contains(&i), "frame {i} is outside 0..{n}");
        Ok(())
    }
    fn enqueue(self: &Arc<Self>, i: i64, prio: Priority, w: Waiter) {
        let mut dropped = vec![];
        {
            let mut st = self.st.lock();
            if st.closed {
                drop(st);
                return finish(vec![w], cancelled("source closed"));
            }
            if let Some(f) = cache().peek(self.id, i) {
                drop(st);
                return finish(vec![w], Ok(f));
            }
            st.seq += 1;
            let seq = st.seq;
            st.failed.remove(&i);
            match st.reqs.iter_mut().find(|r| r.frame == i) {
                Some(r) => {
                    r.prio = r.prio.max(prio);
                    r.seq = seq;
                    r.waiters.push(w)
                }
                None => st.reqs.push(Req { frame: i, prio, seq, waiters: vec![w] }),
            }
            // bounded queue: the oldest request for show gives way
            while st.reqs.iter().filter(|r| !r.waiters.iter().any(Waiter::needs)).count() > MAX_QUEUE {
                let Some(k) = st
                    .reqs
                    .iter()
                    .enumerate()
                    .filter(|r| !r.1.waiters.iter().any(Waiter::needs))
                    .min_by_key(|r| (r.1.prio, r.1.seq))
                    .map(|r| r.0)
                else {
                    break;
                };
                dropped.extend(st.reqs.swap_remove(k).waiters)
            }
            self.staff(&mut st);
            self.cv.notify_one();
        }
        if !dropped.is_empty() {
            finish(dropped, cancelled("superseded by a newer request"))
        }
    }
    fn staff(self: &Arc<Self>, st: &mut State) {
        if st.workers < WORKERS && st.workers <= st.flying.len() {
            st.workers += 1;
            let me = self.clone();
            sys::spawn("pn.media.image", Qos::UserInitiated, move || me.work());
        }
    }
    /// Most urgent picture nobody is decoding yet.
    fn next(&self, st: &mut State) -> Option<i64> {
        let best = st.reqs.iter().filter(|r| !st.flying.contains(&r.frame)).max_by_key(|r| {
            let b = r.waiters.iter().any(Waiter::needs);
            // blocked threads oldest first, otherwise the newest interactive request, background work in order
            (r.prio, b, if b || r.prio != Priority::Interactive { u64::MAX - r.seq } else { r.seq })
        });
        if let Some(r) = best {
            return Some(r.frame);
        }
        st.streams.retain(|s| {
            let live = s.seen.elapsed() < Duration::from_secs(3);
            if !live {
                cache().set_window(self.id, s.id, None, false)
            }
            live
        });
        let n = self.pics.count();
        st.streams.iter().find_map(|s| {
            cache().first_missing(self.id, (0..=s.ahead).map(|k| s.next + k * s.step * s.dir).take_while(|f| (0..n).contains(f)), |f| {
                st.flying.contains(&f) || st.failed.contains_key(&f)
            })
        })
    }
    fn work(self: Arc<Self>) {
        let mut st = self.st.lock();
        loop {
            if st.closed {
                break;
            }
            for r in st.reqs.iter_mut() {
                r.waiters.retain(|w| !w.dead())
            }
            st.reqs.retain(|r| !r.waiters.is_empty());
            let Some(i) = self.next(&mut st) else {
                if self.cv.wait_for(&mut st, Duration::from_secs(3)).timed_out() && st.reqs.is_empty() && st.streams.is_empty() {
                    break;
                }
                continue;
            };
            st.flying.insert(i);
            self.staff(&mut st);
            drop(st);
            // (who goes through photos with a held key has passed this one by the time it is its turn)
            let turn = self.pics.develops().map(|p| raw::turn(p, &|| self.wanted(i)));
            if let Some(None) = turn {
                st = self.st.lock();
                st.flying.remove(&i);
                continue;
            }
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pn_gpu::autorelease(|| self.decode(i))))
                .unwrap_or_else(|_| Err(anyhow!("internal error")))
                .map_err(MediaError::from_error);
            let photo = self.pics.photo().then_some(if turn.is_some() { Photo::Developed } else { Photo::StandsIn });
            drop(turn);
            // (nobody who asked for it looks at it: it is read ahead)
            let ahead = photo.is_some() && self.st.lock().reqs.iter().find(|q| q.frame == i).is_some_and(|q| q.prio < Priority::Interactive);
            match (&r, photo) {
                (Ok(f), Some(k)) => cache().insert_photo(self.id, i, f.clone(), k, ahead),
                (Ok(f), None) => {
                    let once = self.st.lock().once(i);
                    cache().insert_as(self.id, i, f.clone(), once)
                }
                (Err(_), _) => {}
            }
            st = self.st.lock();
            st.flying.remove(&i);
            if let Err(e) = &r {
                st.failed.insert(i, e.fault);
            }
            if let Some(k) = st.reqs.iter().position(|q| q.frame == i) {
                let w = st.reqs.swap_remove(k).waiters;
                drop(st);
                finish(w, r);
                st = self.st.lock()
            }
            self.cv.notify_all();
        }
        st.workers -= 1
    }
    /// A photo that is there is asked for by somebody who looks at it.
    fn seen(&self, i: i64, prio: Priority) {
        if prio == Priority::Interactive && self.pics.photo() {
            cache().seen_photo(self.id, i)
        }
    }
    /// Somebody still waits for it.
    fn wanted(&self, i: i64) -> bool {
        let st = self.st.lock();
        !st.closed && st.reqs.iter().any(|r| r.frame == i && r.waiters.iter().any(|w| !w.dead()))
    }
    fn decode(&self, i: i64) -> Result<FrameRef> {
        let (f, fault) = self.pics.decode(i)?;
        if let Some(x) = fault {
            self.st.lock().failed.insert(i, x);
        }
        Ok(Arc::new(f))
    }
}
impl Pictures for Run {
    fn info(&self) -> &VideoStream {
        &self.info
    }
    fn develops(&self) -> Option<u64> {
        (self.photo() && self.decode.raw.reduce < crate::STANDS_IN).then(|| hash64(self.files[0].as_os_str().as_encoded_bytes(), 0))
    }
    fn photo(&self) -> bool {
        !self.sequence && raw::is_raw(&self.files[0])
    }
    fn count(&self) -> i64 {
        self.files.len() as i64
    }
    fn at(&self, t: Time) -> i64 {
        if self.files.len() == 1 { 0 } else { self.info.rate.to_frame(t) }
    }
    fn pts(&self, i: i64) -> Time {
        self.info.rate.from_frame(i)
    }
    fn gaps(&self) -> &[i64] {
        &self.gaps
    }
    fn instead(&self, i: i64, fault: Fault) -> Option<String> {
        let n = Numbered::any(&self.path).filter(|_| self.files.len() > 1)?;
        let what = if fault == Fault::Missing { "is missing" } else { "cannot be read" };
        Some(format!("{} of {} {what}; its neighbour stands in", n.name(self.first + i), self.path.display()))
    }
    fn unchanged(&self) -> Result<()> {
        match &self.own {
            Some(f) if FileId::of_alone(&f.path)? != *f => bail!(MediaError::new(Fault::Unreadable, format!("{} was exchanged or changed since it was opened", f.path.display()))),
            _ => Ok(()),
        }
    }
    fn decode(&self, i: i64) -> Result<(VideoFrame, Option<Fault>)> {
        let r = self.load(i);
        // what was read is kept under the name of what was opened
        self.unchanged()?;
        // (that it went since it was opened is the same as that it was not there)
        let hurt = r.as_ref().err().is_some_and(|e| matches!(MediaError::from_ref(e).fault, Fault::Damaged | Fault::Missing));
        if !hurt || self.files.len() == 1 {
            return r.map(|p| (self.frame(i, p, self.gaps.binary_search(&i).is_ok()), None));
        }
        // a member that makes no sense: the nearest one that does stands in
        let near =
            (1..=16).flat_map(|d| [i - d, i + d]).filter(|k| (0..self.files.len() as i64).contains(k)).find_map(|k| self.load(k).ok());
        match (near, r) {
            (Some(p), Err(e)) => {
                logw!("media", "{e:#}; a neighbour stands in");
                Ok((self.frame(i, p, true), Some(MediaError::from_ref(&e).fault)))
            }
            (_, r) => r.map(|p| (self.frame(i, p, false), None)),
        }
    }
}
/// A picture as it was read.
struct Loaded {
    pb: PixelBuffer,
    planes: Vec<Tex>,
    crop: [f32; 4],
    layout: Layout,
    color: FrameColor,
}
impl Run {
    /// The picture, and where the whole of it lies in it.
    fn load(&self, i: i64) -> Result<Loaded> {
        let p = &self.files[i as usize];
        // a picture of another shape lies whole in that of its sequence
        let shape = (self.info.width, self.info.height);
        let whole = |own| (self.sequence && !pn_model::same_shape(own, shape)).then(|| pn_model::inside(own, shape));
        let framed = |pb: PixelBuffer| match whole((pb.width(), pb.height())) {
            Some(all) => lie_in(&pb, all),
            None => Ok(pb),
        };
        let mut part = None;
        if self.info.codec == cdng::CODEC {
            return self.sensor(p).with_context(|| format!("loading {}", p.display())).map_err(|e| match pn_base::bounded::read(p, pn_base::bounded::PICTURE) {
                Err(io) => anyhow!(crate::unreached(p, &io)),
                Ok(_) => e,
            });
        }
        let how = self.decode.raw.reduce;
        let made = if raw::is_raw(p) && how >= crate::STANDS_IN {
            let shown = if matches!(how, crate::AS_SHOWN | crate::AS_LIGHT) { image::as_shown(p, Some(shape).filter(|s| !self.sequence && s.0.min(s.1) > 0)) } else { image::as_shown_large(p) };
            let light = matches!(how, crate::AS_LIGHT | crate::AS_LIGHT_LARGE);
            shown.and_then(|p| if light { super::as_light::buffer(p) } else { p.buffer() }).and_then(framed)
        } else if raw::is_raw(p) {
            raw::with(p, &self.decode.raw, !self.sequence, |r| r.buffer(&self.decode.raw)).and_then(framed)
        } else if vector::is_vector(p) {
            vector::Vector::open(p, self.decode.part).and_then(|v| v.buffer(self.decode.long_side, &self.view)).and_then(|(pb, crop)| {
                part = (self.view.long > 0).then_some(crop);
                if part.is_some() { Ok(pb) } else { framed(pb) }
            })
        } else {
            let halves = if exr_read::is_file(p) { exr_read::buffer(p, self.decode.part, &|own| whole(own).is_none()) } else { Ok(None) };
            halves.and_then(|pb| match pb {
                Some(pb) => Ok(pb),
                None => Picture::open_as(p, &self.decode).and_then(|pic| match whole((pic.w, pic.h)) {
                    Some(all) => pic.buffer_inside(all),
                    None => pic.buffer(),
                }),
            })
        };
        let pb = made.with_context(|| format!("loading {}", p.display())).map_err(|e| match pn_base::bounded::read(p, pn_base::bounded::PICTURE) {
            // the system's decoders do not tell what was wrong
            Err(io) => anyhow!(crate::unreached(p, &io)),
            Ok(_) => e,
        })?;
        let planes = format::planes(&pb)?;
        let crop = part.unwrap_or([0., 0., pb.width() as f32, pb.height() as f32]);
        let color = FrameColor { matrix: 0, full_range: true, siting: 1, ..Default::default() };
        Ok(Loaded { pb, planes, crop, layout: Layout::Rgba, color })
    }
    /// A frame of a film of a sensor: its mosaic, which the renderer develops.
    fn sensor(&self, p: &Path) -> Result<Loaded> {
        let d = pn_base::bounded::read(p, pn_base::bounded::PICTURE)?;
        let f = cdng::frame(&d)?.context("it is a DNG of another kind than its film is of")?;
        ensure!((f.crop[2] as u32, f.crop[3] as u32) == (self.info.width, self.info.height), "it has another size than its film");
        let (w, h) = f.size();
        let mut pb = PixelBuffer::new(w, h, u32::from_be_bytes(*b"bp16"))?;
        pb.map_write(0, |to, row| f.mosaic(&d, to, row))??;
        let pb = pb.freeze();
        let planes = format::planes(&pb)?;
        let color = FrameColor { matrix: 0, full_range: true, siting: 1, raw_gain: f.gain, raw_matrix: f.matrix, raw_levels: f.levels(), raw_kelvin: f.kelvin, ..Default::default() };
        Ok(Loaded { pb, planes, crop: f.crop, layout: Layout::Bayer { pattern: f.pattern }, color })
    }
    fn frame(&self, i: i64, x: Loaded, concealed: bool) -> VideoFrame {
        let dur = if self.sequence { self.pts(i + 1) - self.pts(i) } else { STILL };
        VideoFrame { index: i, pts: self.pts(i), dur, crop: x.crop, layout: x.layout, color: x.color, planes: x.planes, pb: x.pb, concealed }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        assert!(is_image(Path::new("x.JPG")) && !is_image(Path::new("x.mov")));
        assert!(is_film(Path::new("x.0001.EXR")) && is_film(Path::new("x.dpx")) && !is_film(Path::new("x.0001.png")));
    }
}
