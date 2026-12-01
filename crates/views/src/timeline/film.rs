//! Pictures on clips (6.5): tiles at fixed steps of media time, so that panning and zooming inside an octave never ask again; decoded and
//! taken through the display transform in the background.
use super::jobs::Latest;
use super::kept::{self, Kept};
use parking_lot::Mutex;
use pn_base::*;
use pn_color::{Drt, DrtParams, Lut, space};
use pn_gpu::{Tex, fmt, gpu};
use pn_model::camera_rules::Reading;
use pn_model::*;
use pn_render::luts::LutStore;
use pn_ui::prelude::Ui;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// Heights of stored tiles in pixels.
const CLASSES: [u32; 3] = [96, 192, 384];
/// Textures kept.
const BUDGET: u64 = 160 << 20;
/// Edge of the baked display transform.
const LUT_N: usize = 25;

/// Work that is asked for at a time.
const ASKS: usize = 400;
const WORKER: &str = "pounce.film";

/// What the pictures of clips cost, in numbers of things that do not depend on how fast the machine is.
#[derive(Default)]
struct Counters {
    decoded: AtomicU64,
    read: AtomicU64,
    failed: AtomicU64,
    missing: AtomicU64,
    asked: AtomicU64,
    elsewhere: AtomicU64,
    frames: AtomicU64,
    most_asks: AtomicU64,
    most_takes: AtomicU64,
    most_lookups: AtomicU64,
}
static COUNTS: Counters = Counters { decoded: AtomicU64::new(0), read: AtomicU64::new(0), failed: AtomicU64::new(0), missing: AtomicU64::new(0), asked: AtomicU64::new(0), elsewhere: AtomicU64::new(0), frames: AtomicU64::new(0), most_asks: AtomicU64::new(0), most_takes: AtomicU64::new(0), most_lookups: AtomicU64::new(0) };
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Counts {
    /// Pictures that a decoder made; read from the disk instead.
    pub decoded: u64,
    pub read: u64,
    /// Tries that gave no picture.
    pub failed: u64,
    /// Pictures that the last frame wanted and had nothing for.
    pub missing: u64,
    /// Pictures that the last frame asked for: with 0 everything is there.
    pub asked: u64,
    /// Made on another thread than the film's own (the interface's, for one): never.
    pub elsewhere: u64,
    pub frames: u64,
    /// The most that one frame asked for, took over and looked up.
    pub most_asks: u64,
    pub most_takes: u64,
    pub most_lookups: u64,
}
/// Empties the folder of kept pictures: they are made again.
pub fn forget() {
    Kept::app().clean()
}
/// Pictures in that folder: every one that was made, once.
pub fn on_disk() -> u64 {
    Kept::app().count()
}
/// Since the start, or since the last `reset`.
pub fn counts(reset: bool) -> Counts {
    let c = &COUNTS;
    let v = |x: &AtomicU64| if reset { x.swap(0, Relaxed) } else { x.load(Relaxed) };
    Counts { decoded: v(&c.decoded), read: v(&c.read), failed: v(&c.failed), missing: c.missing.load(Relaxed), asked: c.asked.load(Relaxed), elsewhere: v(&c.elsewhere), frames: v(&c.frames), most_asks: v(&c.most_asks), most_takes: v(&c.most_takes), most_lookups: v(&c.most_lookups) }
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Key {
    media: Id,
    /// The recording that the item is now.
    file: u64,
    stream: u32,
    /// Media time.
    t: i64,
    /// How far from it the picture may be: `coarse`.
    coarse: u8,
    class: u8,
    look: u32,
    decode: Decode,
}
pub struct Job {
    path: PathBuf,
    decode: Decode,
    /// The recording, where the path is that of a small copy of it.
    recording: Option<(PathBuf, Decode)>,
    /// The time that lies between two tiles: the key frame next to its time stands for a tile where it is no further away than that.
    step: Time,
    look: Arc<Look>,
}
struct Tile {
    /// None: it could not be made.
    tex: Option<Tex>,
    used: u64,
    bytes: u64,
    /// When it is tried again, and how often it was tried.
    again: Option<Instant>,
    tries: u32,
}
/// The pause before a picture that could not be made is tried again: a second, and twice as long each time, up to a minute. Decoders fail for a
/// while when many are asked; a file that cannot be read is not asked for every frame.
fn pause(tries: u32) -> Duration {
    Duration::from_secs((1u64 << tries.saturating_sub(1).min(6)).min(60))
}
/// What turns camera code values into the colours of the interface; baked once, in the background.
pub struct Look {
    space: String,
    exposure: f32,
    /// The levels that it is read with, where the small pictures are made with the others.
    levels: Option<bool>,
    pipe: ColorPipeline,
    drt: String,
    contrast: f32,
    lut: OnceLock<Option<Lut>>,
}
impl Look {
    fn same(&self, o: &Look) -> bool {
        self.space == o.space && self.levels == o.levels && self.exposure == o.exposure && self.pipe == o.pipe && self.drt == o.drt && self.contrast == o.contrast
    }
    fn lut(&self) -> Option<&Lut> {
        self.lut.get_or_init(|| self.bake()).as_ref()
    }
    /// The stages of `pn_render::Plan::stages` without nodes, ending in sRGB at SDR peak: what the viewer shows on an SDR display.
    fn bake(&self) -> Option<Lut> {
        let (src, srgb) = (space(&self.space), space("srgb"));
        let gain = 2f64.powf(self.exposure as f64);
        let load = |id: &str| (!id.is_empty()).then(|| LutStore::global().lut(id).ok()).flatten();
        let look = load(&self.pipe.look);
        let drt = DrtParams::new(Drt::parse(&self.drt), src.gamut, srgb, 100.0).contrast(self.contrast as f64);
        let camera = if self.pipe.mode == PipelineMode::Lut { load(&self.pipe.lut) } else { None };
        if camera.is_none() && look.is_none() && self.levels.is_none() && (self.pipe.mode == PipelineMode::Bypass || src == srgb) && gain == 1.0 {
            return None;
        }
        let d = |v: [f32; 3]| v.map(|x| x as f64);
        let s = |v: [f64; 3]| v.map(|x| x.clamp(0.0, 1.0) as f32);
        let mix = |a: [f32; 3], b: [f32; 3], k: f32| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k);
        Some(Lut::from_fn(LUT_N, "thumbnail", |v| {
            let v = self.levels.map_or(v, |full| relevelled(v, full));
            let expose = |v: [f64; 3]| if gain == 1.0 { v } else { v.map(|x| src.tf.encode(src.tf.decode(x) * gain)) };
            // small pictures of linear light are encoded for eight bits
            let x = expose(if src.tf == pn_color::Transfer::Linear { d(v).map(|x| pn_color::Transfer::Srgb.decode(x)) } else { d(v) });
            let out = match (&camera, self.pipe.mode) {
                (Some(l), _) => {
                    let (input, _) = pn_render::lut_input_space(&self.pipe, src);
                    let x = if input == src { x } else { src.convert(input, x) };
                    let o = space(if self.pipe.lut_output.is_empty() { "rec709" } else { &self.pipe.lut_output });
                    let y = mix(s(x), l.sample(s(x)), self.pipe.lut_mix);
                    s(o.convert(srgb, d(y)))
                }
                (None, PipelineMode::Bypass) => s(x),
                _ if src.scene_referred() => s(drt.apply(x.map(|c| src.tf.decode(c)))),
                _ => s(src.convert(srgb, x)),
            };
            match &look {
                Some(l) => mix(out, l.sample(out), self.pipe.look_mix),
                None => out,
            }
        }))
    }
}
/// RGB that was made of codes with the one range, as the other one has it: luma 219 and chroma 224 steps of 255, or 255 of both.
fn relevelled([r, g, b]: [f32; 3], full: bool) -> [f32; 3] {
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let (to, k) = if full { ((y * 219.0 + 16.0) / 255.0, 224.0 / 255.0) } else { ((y * 255.0 - 16.0) / 219.0, 255.0 / 224.0) };
    [r, g, b].map(|v| (to + (v - y) * k).clamp(0.0, 1.0))
}
/// How often each file was asked for, and how often it was said of it that there is none.
#[cfg(test)]
static ASKED: Mutex<Option<HashMap<PathBuf, (usize, usize)>>> = Mutex::new(None);
/// Files of which there was no picture when they were asked last: said when that changes, not each time.
static NONE: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);
fn picture(k: &Key, path: &Path, decode: &Decode, step: Time) -> Option<(u32, u32, Vec<u8>)> {
    let _p = perf::scope("film");
    // (recordings with few key frames: seconds away from its place it would be another shot)
    let exact = || k.coarse == 0 || pn_media::key_frame_off(path, k.stream, Time(k.t)).is_ok_and(|d| d > step);
    let h = CLASSES[k.class as usize];
    #[cfg(test)]
    {
        ASKED.lock().get_or_insert_default().entry(path.to_path_buf()).or_default().0 += 1;
    }
    let key = || kept::key(path, k.stream, k.t, h, k.coarse, decode);
    let name = key();
    if let Some(x) = name.and_then(|n| Kept::app().get(n)) {
        COUNTS.read.fetch_add(1, Relaxed);
        return Some(x);
    }
    match pn_media::thumbnail_as(path, k.stream, Time(k.t), h * 3, h, exact(), decode) {
        Ok(x) => {
            COUNTS.decoded.fetch_add(1, Relaxed);
            // (not of a file that was replaced meanwhile)
            if let Some(n) = name.filter(|n| key().is_some_and(|now| now.0 == n.0)) {
                Kept::app().put(n, x.0, x.1, &x.2)
            }
            if NONE.lock().as_mut().is_some_and(|n| n.remove(path)) {
                logd!("timeline", "pictures of {} again", path.display())
            }
            Some(x)
        }
        Err(e) => {
            COUNTS.failed.fetch_add(1, Relaxed);
            if NONE.lock().get_or_insert_default().insert(path.to_path_buf()) {
                #[cfg(test)]
                {
                    ASKED.lock().get_or_insert_default().entry(path.to_path_buf()).or_default().1 += 1;
                }
                logd!("timeline", "no picture of {}: {e:#}", path.display())
            }
            None
        }
    }
}
fn make(gone: &Mutex<HashSet<PathBuf>>, k: &Key, j: Job) -> Option<(Tex, u64)> {
    if !std::thread::current().name().is_some_and(|n| n.starts_with(WORKER)) {
        COUNTS.elsewhere.fetch_add(1, Relaxed);
    }
    let of = |path: &Path, decode: &Decode| picture(k, path, decode, j.step).map(|x| graded(x, &j.look));
    let Some((recording, decode)) = &j.recording else { return of(&j.path, &j.decode) };
    if !gone.lock().contains(&j.path) {
        let made = of(&j.path, &j.decode);
        // one that is there and cannot be decoded just now is tried again
        if made.is_some() || j.path.exists() {
            return made;
        }
        gone.lock().insert(j.path.clone());
    }
    of(recording, decode)
}
fn graded((w, h, mut px): (u32, u32, Vec<u8>), look: &Look) -> (Tex, u64) {
    if let Some(l) = look.lut() {
        for p in px.as_chunks_mut::<4>().0 {
            let v = l.sample([p[2], p[1], p[0]].map(|x| x as f32 / 255.0)).map(|x| (x * 255.0 + 0.5) as u8);
            (p[0], p[1], p[2]) = (v[2], v[1], v[0]);
        }
    }
    (gpu().main.texture_from(w, h, fmt::BGRA8, &px), (w * h * 4) as u64)
}
/// Media as the film sees it, kept while the media item is the same object.
struct Source {
    item: Arc<MediaItem>,
    look: u32,
    aspect: f32,
    /// What its pictures are made of: the small copy, or the recording.
    path: PathBuf,
    decode: Decode,
    /// The recording, where the path is that of the small copy.
    recording: Option<(PathBuf, Decode)>,
}
#[derive(Default)]
pub struct Film {
    work: Option<Latest<Key, Job, Option<(Tex, u64)>>>,
    /// Small copies that were not there when they were asked. The document looks whether they come back: the item is another one then.
    gone: Arc<Mutex<HashSet<PathBuf>>>,
    tiles: HashMap<Key, Tile>,
    bytes: u64,
    /// With how it is read: most recordings are read in one way.
    sources: HashMap<Id, Vec<(Reading, Source)>>,
    looks: Vec<Arc<Look>>,
    /// Project whose colour settings the looks were made for.
    project: Option<ProjectRef>,
    frame: u64,
    asks: Vec<(Key, Job)>,
    lookups: u64,
    missing: u64,
    /// When the first of the failed pictures in sight is tried again.
    soonest: Option<Instant>,
    /// How far its clock is ahead (tests).
    ahead: Duration,
}
impl Film {
    fn now(&self) -> Instant {
        Instant::now() + self.ahead
    }
    /// Once per frame before the tiles are asked for.
    pub fn begin(&mut self, ui: &Ui, p: &ProjectRef) {
        let now = self.now();
        self.frame += 1;
        self.asks.clear();
        if self.project.as_ref().is_none_or(|q| !Arc::ptr_eq(q, p)) {
            let same = self.project.as_ref().is_some_and(|q| q.color == p.color && q.camera_rules == p.camera_rules);
            self.sources.retain(|id, s| same && p.media.get(id).is_some_and(|m| s.iter().all(|s| Arc::ptr_eq(m, &s.1.item))));
            self.project = Some(p.clone());
        }
        if let Some(w) = &self.work {
            let done = w.results();
            COUNTS.most_takes.fetch_max(done.len() as u64, Relaxed);
            for (k, r) in done {
                let (tex, bytes) = r.map_or((None, 0), |(t, b)| (Some(t), b));
                self.bytes += bytes;
                let tries = self.tiles.get(&k).map_or(0, |o| o.tries) + 1;
                let again = tex.is_none().then(|| now + pause(tries));
                if let Some(old) = self.tiles.insert(k, Tile { tex, used: self.frame, bytes, again, tries }) {
                    self.bytes -= old.bytes;
                }
            }
        } else {
            let gone = self.gone.clone();
            self.work = Some(Latest::new(WORKER, 3, ui.waker(), move |k, j| make(&gone, k, j)));
        }
        if self.bytes > BUDGET {
            let mut v: Vec<(u64, Key)> = self.tiles.iter().filter(|(_, t)| t.used + 2 < self.frame).map(|(k, t)| (t.used, k.clone())).collect();
            v.sort_unstable_by_key(|x| x.0);
            for (_, k) in v {
                if self.bytes < BUDGET * 3 / 4 {
                    break;
                }
                if let Some(t) = self.tiles.remove(&k) {
                    self.bytes -= t.bytes;
                }
            }
        }
    }
    /// After everything visible has asked.
    pub fn end(&mut self, ui: &mut Ui) {
        if let Some(at) = self.soonest.take() {
            // an idle window draws that frame too
            ui.repaint_after(at.saturating_duration_since(self.now()).as_secs_f32() + 0.02);
        }
        if let Some(w) = &self.work {
            // asked left to right, lane by lane: the head of every clip comes first
            let mut asks = std::mem::take(&mut self.asks);
            asks.truncate(ASKS);
            COUNTS.frames.fetch_add(1, Relaxed);
            COUNTS.most_asks.fetch_max(asks.len() as u64, Relaxed);
            COUNTS.asked.store(asks.len() as u64, Relaxed);
            COUNTS.most_lookups.fetch_max(std::mem::take(&mut self.lookups), Relaxed);
            COUNTS.missing.store(std::mem::take(&mut self.missing), Relaxed);
            w.submit(asks);
        }
    }
    fn source(&mut self, p: &Project, media: Id, input: &Reading) -> Option<&Source> {
        let at = |s: &Film| s.sources.get(&media).and_then(|v| v.iter().position(|x| x.0 == *input));
        if at(self).is_none() {
            let m = p.media.get(&media)?;
            let v = m.info.video.first()?;
            let read = p.read_as(m, input);
            let pipe = p.resolve_pipeline(None, Some(&read));
            let levels = read.full_range().filter(|f| *f != v.tags.full_range && v.codec != "image" && !v.raw);
            let look = Look { space: read.color_space().into(), exposure: read.exposure, levels, pipe, drt: p.color.drt.clone(), contrast: p.color.contrast, lut: OnceLock::new() };
            let look = match self.looks.iter().position(|l| l.same(&look)) {
                Some(i) => i,
                None => {
                    self.looks.push(Arc::new(look));
                    self.looks.len() - 1
                }
            };
            let aspect = if v.height > 0 { (v.width as f32 / v.height as f32).clamp(0.2, 4.0) } else { 16.0 / 9.0 };
            let own = (PathBuf::from(&m.path), read.source());
            let ((path, decode), recording) = if m.proxy().is_empty() { (own, None) } else { ((PathBuf::from(m.proxy()), Decode::default()), Some(own)) };
            if recording.is_some() {
                self.gone.lock().remove(&path);
            }
            let s = Source { item: m.clone(), look: look as u32, aspect, path, decode, recording };
            self.sources.entry(media).or_default().push((input.clone(), s));
        }
        let i = at(self)?;
        self.sources.get(&media).map(|v| &v[i].1)
    }
    fn ask(&mut self, key: &Key, input: &Reading, step: i64, look: u32) {
        let Some((_, s)) = self.sources.get(&key.media).and_then(|v| v.iter().find(|x| x.0 == *input)) else { return };
        let job = Job { path: s.path.clone(), decode: key.decode, recording: s.recording.clone(), step: Time(step), look: self.looks[look as usize].clone() };
        self.asks.push((key.clone(), job));
    }
    /// Width over height of a media item's picture.
    pub fn aspect(&mut self, p: &Project, media: Id) -> Option<f32> {
        self.source(p, media, &Reading::default()).filter(|s| !s.item.offline).map(|s| s.aspect)
    }
    /// The tile of a recording for media time `t`, as `input` reads it, `px` device pixels high; tiles lie `step` flicks of media time apart. The closest coarser one until it is
    /// ready.
    pub fn tile(&mut self, p: &Project, (media, input): (Id, &Reading), stream: u32, t: Time, step: i64, px: f32) -> Option<Tex> {
        self.lookups += 1;
        let (look, file, decode) = {
            let s = self.source(p, media, input)?;
            (s.look, s.item.info.stamp(), s.decode)
        };
        let class = CLASSES.iter().position(|c| *c as f32 >= px * 0.8).unwrap_or(CLASSES.len() - 1) as u8;
        let step = step.max(1);
        let mut key = Key { media, file, stream, t: t.0.max(0).div_euclid(step) * step, coarse: coarse(step), class, look, decode };
        let (frame, now) = (self.frame, self.now());
        if let Some(x) = self.tiles.get_mut(&key) {
            x.used = frame;
            if x.tex.is_some() {
                return x.tex.clone();
            }
            if let Some(at) = x.again {
                if at <= now {
                    self.ask(&key, input, step, look);
                } else {
                    self.soonest = Some(self.soonest.map_or(at, |s| s.min(at)));
                }
            }
        } else {
            self.ask(&key, input, step, look);
        }
        // a neighbour of a coarser octave or another height stands in
        for k in 0..4 {
            let s = step << k;
            key.coarse = coarse(s);
            for c in [class, 0, 1, 2] {
                key.class = c;
                key.t = t.0.max(0).div_euclid(s) * s;
                if let Some(x) = self.tiles.get_mut(&key) {
                    x.used = frame;
                    if x.tex.is_some() {
                        return x.tex.clone();
                    }
                }
            }
        }
        self.missing += 1;
        None
    }
}
/// 0: the frame itself is shown. Where tiles lie further apart than a third of a second, the key frame that is no further away than the tile next to it, in
/// steps of two.
fn coarse(step: i64) -> u8 {
    let x = step as f64 * 3.0 / FLICKS as f64;
    if x <= 1.0 { 0 } else { 1 + x.log2().floor() as u8 }
}
/// Media time between tiles that each cover `span` flicks: a power of two of a frame, constant within a zoom octave.
pub fn step_for(span: f64, frame: Time) -> i64 {
    let f = frame.0.max(1) as f64;
    let k = (span / f).max(1.0).log2().floor() as u32;
    frame.0.max(1) << k.min(40)
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A decoder that fails for a while (the system's do, when many are asked) costs time, not the picture: it comes when decoders work again. One
    /// that goes on failing is asked seldom, not every frame.
    #[cfg(debug_assertions)]
    #[test]
    fn a_picture_that_failed_is_tried_again() {
        use pn_ui::prelude::{Headless, Ui};
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        let kit = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../media/kit/Patterns/counter-25.mp4");
        if !kit.exists() {
            pn_base::skips::missing("media/kit");
            return;
        }
        let dir = std::env::temp_dir().join(format!("pn-film-again-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.mp4");
        std::fs::copy(&kit, &f).unwrap();
        let info = pn_media::probe(&f).unwrap();
        let mut p = Project { next_id: 1, ..Default::default() };
        let m = p.add_media(MediaItem { name: "m".into(), path: f.to_string_lossy().into_owned(), info, ..Default::default() });
        let p: ProjectRef = Arc::new(p);
        let asked = Arc::new(AtomicUsize::new(0));
        let bad = {
            let (f, n) = (f.clone(), asked.clone());
            pn_media::inject::rule(move |x, sample| (x == f).then(|| {
                n.fetch_add(sample.is_none() as usize + sample.is_some() as usize, SeqCst);
                -12909
            }))
        };
        pn_media::inject::set_patience(Some(Duration::from_millis(5)));
        let (mut film, mut h) = (Film::default(), Headless::new(200.0, 100.0, 1.0));
        let mut frame = |film: &mut Film| -> (bool, bool) {
            let mut out = (false, false);
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
                film.begin(ui, &p);
                let there = film.tile(&p, (m, &Reading::default()), 0, Time::ZERO, FrameRate::new(25, 1).frame_dur().0, 96.0).is_some();
                out = (there, film.tiles.values().any(|t| t.tex.is_none()));
                film.end(ui);
            });
            std::thread::sleep(Duration::from_millis(4));
            out
        };
        let t = Instant::now();
        while !frame(&mut film).1 {
            assert!(t.elapsed() < Duration::from_secs(60), "nothing failed: the test tests nothing");
        }
        // it goes on failing: 1.5 seconds of frames are a try or two
        let (before, t) = (asked.load(SeqCst), Instant::now());
        while t.elapsed() < Duration::from_millis(1500) {
            assert!(!frame(&mut film).0);
        }
        assert!(asked.load(SeqCst) - before <= 20 * before.max(1), "{} tries after {before}", asked.load(SeqCst));
        let said = ASKED.lock().as_ref().unwrap()[&f];
        assert!(said.0 > 1 && said.1 == 1, "asked and said: {said:?}");
        drop(bad);
        let (mut came, mut n, t) = (false, 0, Instant::now());
        // on a machine that is busy a frame takes seconds: what counts is also how many there were
        while !came && (t.elapsed() < Duration::from_secs(30) || n < 60) {
            came = frame(&mut film).0;
            n += 1;
        }
        pn_media::inject::set_patience(None);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(came, "the picture never came, in {n} frames");
    }
    #[test]
    fn steps_are_octaves() {
        let f = FrameRate::new(24, 1).frame_dur();
        assert_eq!(step_for(f.0 as f64 * 0.4, f), f.0);
        assert_eq!(step_for(f.0 as f64 * 7.9, f), f.0 * 4);
        assert_eq!(step_for(f.0 as f64 * 8.0, f), f.0 * 8);
        // every tile of a coarse octave is also one of the finer ones
        for span in [3.0, 17.0, 300.0] {
            assert_eq!(step_for(f.0 as f64 * span * 2.0, f) % step_for(f.0 as f64 * span, f), 0);
        }
    }
    #[test]
    fn looks() {
        let l = Look { space: "srgb".into(), exposure: 0.0, levels: None, pipe: ColorPipeline { mode: PipelineMode::Managed, ..Default::default() }, drt: "pounce".into(), contrast: 1.0, lut: OnceLock::new() };
        assert!(l.lut().is_none());
        // camera log becomes a normal picture: mid grey near the middle, black dark, white bright
        let l = Look { space: "slog3-sgamut3cine".into(), ..l };
        let lut = Look { lut: OnceLock::new(), ..l }.bake().unwrap();
        let g = lut.sample([0.41; 3]);
        assert!((g[0] - g[2]).abs() < 0.02 && g[1] > 0.3 && g[1] < 0.6, "{g:?}");
        assert!(lut.sample([0.095; 3])[1] < 0.06 && lut.sample([0.9; 3])[1] > 0.9);
    }
    /// The strip of a recording that has taken the place of another one is made anew, and never shows the old one meanwhile.
    #[test]
    fn a_replaced_recording_has_a_strip_of_its_own() {
        use pn_ui::prelude::{Headless, Ui};
        let dir = std::env::temp_dir().join(format!("pounce-film-replaced-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.png");
        let png = |v: f32| {
            let _ = std::fs::remove_file(&f);
            pn_media::save_image(&f, &pn_media::Image { w: 32, h: 18, px: vec![[v, 0.0, 0.0, 1.0]; 576], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
        };
        png(1.0);
        let mut p = Project::default();
        let m = p.add_media(pn_engine::import::item(&f).unwrap());
        let one = Arc::new(p);
        png(0.1);
        let mut p = Project::clone(&one);
        Arc::make_mut(p.media.get_mut(&m).unwrap()).info = pn_media::probe(&f).unwrap();
        let two = Arc::new(p);
        let (mut film, mut h) = (Film::default(), Headless::new(200.0, 100.0, 1.0));
        let mut frame = |film: &mut Film, p: &ProjectRef| -> bool {
            let mut there = false;
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
                film.begin(ui, p);
                there = film.tile(p, (m, &Reading::default()), 0, Time::ZERO, FLICKS, 96.0).is_some();
                film.end(ui);
            });
            std::thread::sleep(Duration::from_millis(4));
            there
        };
        let t = Instant::now();
        while !frame(&mut film, &one) {
            assert!(t.elapsed() < Duration::from_secs(120));
        }
        assert!(!frame(&mut film, &two), "the strip of the old recording is shown");
        while !frame(&mut film, &two) {
            assert!(t.elapsed() < Duration::from_secs(120));
        }
        let files: std::collections::HashSet<u64> = film.tiles.keys().map(|k| k.file).collect();
        assert_eq!(files.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// The strip of a clip is what the clip reads: another colour space, other levels, whatever its medium and another clip of it say.
    #[test]
    fn a_strip_is_what_its_clip_reads() {
        use pn_ui::prelude::{Headless, Ui};
        let f = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../media/kit/Patterns/ramp-25.mov");
        if !f.exists() {
            eprintln!("media/kit is missing: skipped");
            return;
        }
        let mut p = Project::default();
        let item = pn_engine::import::item(&f).unwrap();
        let m = p.add_media(item.clone());
        // the same said of a medium
        let log = p.add_media(MediaItem { color_space_override: "nlog".into(), ..item.clone() });
        let wide = p.add_media(MediaItem { range_override: Some(true), ..item });
        let p = Arc::new(p);
        let (none, nlog, full) = (Reading::default(), Reading { space: "nlog".into(), full: None, ..Default::default() }, Reading { space: String::new(), full: Some(true), ..Default::default() });
        let asked = [(m, &none), (m, &nlog), (m, &full), (log, &none), (wide, &none), (wide, &Reading { full: Some(false), ..Default::default() }), (log, &Reading { space: "rec709".into(), full: None, ..Default::default() })];
        let (mut film, mut h) = (Film::default(), Headless::new(200.0, 100.0, 1.0));
        let t = Instant::now();
        let tiles: Vec<Tex> = loop {
            let mut got: Vec<Option<Tex>> = vec![];
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
                film.begin(ui, &p);
                got = asked.iter().map(|a| film.tile(&p, *a, 0, Time::ZERO, FLICKS, 96.0)).collect();
                film.end(ui);
            });
            if let Some(v) = got.into_iter().collect() {
                break v;
            }
            std::thread::sleep(Duration::from_millis(4));
            assert!(t.elapsed() < Duration::from_secs(120));
        };
        let px: Vec<Vec<[f32; 4]>> = tiles.iter().map(|x| pn_render::output::read_image(&gpu().background, x, "srgb").unwrap().px).collect();
        // Rec.709 in a Rec.709 project is shown as sRGB has it: the codes are found back, then they are those of the other levels
        let of = |v: f32| pn_color::Transfer::Gamma24.encode(pn_color::Transfer::Srgb.decode(v as f64));
        let as_shown = |v: f64| pn_color::Transfer::Srgb.encode(pn_color::Transfer::Gamma24.decode(v)) as f32;
        let mut n = 0;
        for (a, b) in px[0].iter().zip(&px[2]).filter(|(a, _)| a[0] == a[1] && a[1] == a[2] && a[0] > 0.08) {
            let want = as_shown((of(a[1]) * 219.0 + 16.0) / 255.0);
            assert!((b[1] - want).abs() < 0.012, "{a:?}: {} instead of {want}", b[1]);
            n += 1;
        }
        assert!(n > 2000, "{n} grey pixels");
        // what is said of a clip is what is said of a medium, and wins over it
        assert!(px[1] == px[3] && px[2] == px[4] && px[0] == px[5] && px[0] == px[6]);
        let apart = |a: &[[f32; 4]], b: &[[f32; 4]]| a.iter().zip(b).map(|(a, b)| (a[1] - b[1]).abs()).fold(0.0, f32::max);
        assert!(apart(&px[0], &px[1]) > 0.1 && apart(&px[0], &px[2]) > 0.02);
        // each reading has a strip of its own
        assert_eq!(film.tiles.len(), 7);
    }
    /// The strip of a sequence is of its pictures, that of a still under the same path of the file.
    #[test]
    fn a_sequence_and_a_still_of_one_file() {
        let dir = std::env::temp_dir().join(format!("pounce-film-run-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = |k: u32| dir.join(format!("a{k}.png"));
        let i = pn_media::Image { w: 32, h: 18, px: vec![[0.5, 0.5, 0.5, 1.0]; 576], color_space: "srgb".into() };
        (1..=3).for_each(|k| pn_media::save_image(&f(k), &i, pn_media::ImageFormat::Png8, 1.0).unwrap());
        let run = Pictures::run(1, 3);
        let mut p = Project::default();
        let ids = [run, Pictures::One].map(|how| p.add_media(pn_engine::import::item_as(&f(1), Decode { pictures: how, ..Default::default() }).unwrap()));
        let p = Arc::new(p);
        let (mut film, mut h) = (Film::default(), pn_ui::prelude::Headless::new(200.0, 100.0, 1.0));
        let mut asked = vec![];
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
            film.begin(ui, &p);
            ids.iter().for_each(|m| drop(film.tile(&p, (*m, &Reading::default()), 0, Time::ZERO, FLICKS, 96.0)));
            asked = film.asks.iter().map(|a| (a.0.media, a.1.decode.pictures)).collect();
            film.end(ui);
        });
        assert_eq!(asked, [(ids[0], p.media[&ids[0]].pictures()), (ids[1], Pictures::One)]);
        assert!(matches!(asked[0].1, Pictures::Run { first: 1, frames: 3, .. }));
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// The small copy of a recording that is gone (a camera's LRF, a proxy) is asked for once, however much is drawn and however long; the strip is of the
    /// recording, as it is without one. When the file is back, the document says so, and it is used again.
    #[test]
    fn a_stand_in_that_is_gone() {
        use pn_ui::prelude::{Headless, Ui};
        let dir = std::env::temp_dir().join(format!("pounce-film-gone-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = |p: &Path, v: f32| pn_media::save_image(p, &pn_media::Image { w: 32, h: 18, px: vec![[v, 0.0, 0.0, 1.0]; 576], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
        let f = dir.join("a.png");
        png(&f, 1.0);
        let item = pn_engine::import::item(&f).unwrap();
        let mut p = Project::default();
        let small = |k: usize| dir.join(format!("small{k}.png"));
        let all: Vec<Id> = (0..50).map(|k| p.add_media(MediaItem { proxy_path: small(k).to_string_lossy().into_owned(), ..item.clone() })).collect();
        let mut p = Arc::new(p);
        let (mut film, mut h) = (Film::default(), Headless::new(200.0, 100.0, 1.0));
        let mut draw = |film: &mut Film, p: &ProjectRef, k: i64| -> usize {
            let mut there = 0;
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
                film.begin(ui, p);
                // it is scrolled and zoomed meanwhile
                let step = FLICKS << (k / 200);
                there = all.iter().flat_map(|m| (0..4).map(move |i| (*m, i + k / 100))).filter(|(m, i)| film.tile(p, (*m, &Reading::default()), 0, Time(i * step), step, 96.0).is_some()).count();
                film.end(ui);
            });
            std::thread::sleep(Duration::from_millis(2));
            film.ahead += Duration::from_millis(100);
            there
        };
        let each = || -> Vec<usize> { (0..50).map(|k| ASKED.lock().as_ref().and_then(|a| a.get(&small(k)).copied()).unwrap_or((0, 0)).0).collect() };
        let patient = |film: &mut Film, p: &ProjectRef, k: i64, draw: &mut dyn FnMut(&mut Film, &ProjectRef, i64) -> usize| {
            let t = Instant::now();
            while draw(film, p, k) < 200 {
                assert!(t.elapsed() < Duration::from_secs(120), "the strip is of the recording");
            }
        };
        // a minute
        (0..600).for_each(|k| drop(draw(&mut film, &p, k)));
        patient(&mut film, &p, 599, &mut draw);
        let asked = each();
        eprintln!("asked for what is gone: {} times, at most {} for one file", asked.iter().sum::<usize>(), asked.iter().max().unwrap());
        // (three threads may have begun when the first says so)
        assert!(asked.iter().all(|n| (1..=3).contains(n)), "{asked:?}");
        // the document has found it: nothing is asked either, also of what is drawn for the first time
        for m in Arc::make_mut(&mut p).media.values_mut() {
            Arc::make_mut(m).proxy_gone = true
        }
        (600..640).for_each(|k| drop(draw(&mut film, &p, k)));
        patient(&mut film, &p, 640, &mut draw);
        assert_eq!(each(), asked);
        // it is back
        (0..50).for_each(|k| png(&small(k), 0.5));
        for m in Arc::make_mut(&mut p).media.values_mut() {
            Arc::make_mut(m).proxy_gone = false
        }
        (800..840).for_each(|k| drop(draw(&mut film, &p, k)));
        patient(&mut film, &p, 840, &mut draw);
        assert!(each().iter().zip(&asked).all(|(a, b)| a > b), "{:?}", each());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
