//! What every shot of a media file is like: quality, movement, framing, colour, what it shows. Measured once, kept on disk.
use crate::horizon::{self, Horizon};
use pn_base::*;
use pn_media::VideoSource;
use pn_model::MediaItem;
use pn_vision::camera::{CameraOptions, CameraPath, CameraTracker};
use pn_vision::frames::{Ctl, Order, Picture, View, Want, read, read_all};
use pn_vision::image::Pyramid;
use pn_vision::quality::{self, Flaw, FrameQuality, QualityOptions};
use pn_vision::shot::{self, Move, ShotSize};
use pn_vision::{apple, search, stats};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::path::PathBuf;
use std::sync::Arc;

/// Counts changes of what is measured: files of another version are measured again.
pub const VERSION: u32 = 1;

/// A descriptor of what a picture shows, unit length, one byte per number.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Print(Vec<i8>);
impl Print {
    pub fn new(v: &[f32]) -> Print {
        // the largest number is about three times the typical one: nothing is cut off
        let top = v.iter().fold(1e-9f32, |m, x| m.max(x.abs()));
        Print(v.iter().map(|x| (x / top * 127.0).round() as i8).collect())
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// 0 unrelated .. 1 the same picture.
    pub fn likeness(&self, o: &Print) -> f32 {
        if self.0.len() != o.0.len() || self.0.is_empty() {
            return 0.0;
        }
        let (mut ab, mut aa, mut bb) = (0i64, 0i64, 0i64);
        for (x, y) in self.0.iter().zip(&o.0) {
            let (x, y) = (*x as i64, *y as i64);
            ab += x * y;
            aa += x * x;
            bb += y * y;
        }
        let c = ab as f64 / ((aa as f64).sqrt() * (bb as f64).sqrt()).max(1e-9);
        // as `search::similarity`: unrelated pictures are around 0.35
        ((c - 0.35) / 0.65).clamp(0.0, 1.0) as f32
    }
}
impl Serialize for Print {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        let b: Vec<u8> = self.0.iter().map(|x| *x as u8).collect();
        s.serialize_str(&base64_encode(&b))
    }
}
impl<'de> Deserialize<'de> for Print {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Print, D::Error> {
        let s = String::deserialize(d)?;
        let b = base64_decode(&s).map_err(serde::de::Error::custom)?;
        Ok(Print(b.into_iter().map(|x| x as i8).collect()))
    }
}

/// One looked-at frame.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sample {
    /// Seconds in the source.
    pub t: f64,
    pub frame: i64,
    /// 0..1, all things considered (sharpness, exposure, open eyes, taste, shake).
    pub good: f32,
    pub sharp: f32,
    /// Vision's overall judgement, -1..1.
    pub taste: Option<f32>,
    pub eyes: Option<f32>,
    /// Stops around middle grey.
    pub tone: f32,
    /// OKLab mean of the picture as a viewer sees it.
    pub lab: [f32; 3],
    /// Lightness of the darkest and brightest tenth.
    pub span: [f32; 2],
    /// Where the content of the picture goes, picture heights per second (right and down are positive), and its growth (natural logarithm per second).
    pub flow: [f32; 2],
    pub growth: f32,
    /// Pixels of a 1080-line picture.
    pub shake: f32,
    /// How much changes from frame to frame, 0..1 per second.
    pub change: f32,
    /// Where one looks first, 0..1.
    pub eye: [f32; 2],
    pub faces: u8,
    pub people: u8,
    /// Height of the largest face.
    pub face: f32,
    pub horizon: Option<Horizon>,
    pub labels: Vec<(String, f32)>,
    pub print: Print,
    /// Difference hash, see `search`.
    pub hash: u64,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Span {
    pub start: f64,
    pub end: f64,
    pub kind: String,
    /// Picture heights per second, (zoom, push) logarithm of the size per second, (roll) degrees per second.
    pub speed: f32,
    pub confidence: f32,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shot {
    pub first: i64,
    pub last: i64,
    /// Seconds in the source; `end` is the end of the last frame.
    pub start: f64,
    pub end: f64,
    /// 0..1: worth keeping.
    pub keeper: f32,
    pub sharp: f32,
    pub exposure: f32,
    pub shake: f32,
    pub flaws: Vec<String>,
    /// A picture of something useful rather than of something beautiful: a test chart, a document, a screen.
    pub utility: bool,
    pub size: Option<ShotSize>,
    pub people: u32,
    pub moves: Vec<Span>,
    pub labels: Vec<(String, f32)>,
    /// Degrees, where most samples show a horizon.
    pub tilt: Option<f32>,
    pub samples: Vec<Sample>,
}
impl Shot {
    pub fn secs(&self) -> f64 {
        self.end - self.start
    }
    pub fn near(&self, t: f64) -> Option<&Sample> {
        self.samples.iter().min_by(|a, b| (a.t - t).abs().total_cmp(&(b.t - t).abs()))
    }
    pub fn within(&self, a: f64, b: f64) -> impl Iterator<Item = &Sample> {
        let pad = if b - a < 0.6 { 0.5 } else { 0.0 };
        // (what was looked at once is so all the time)
        let once = self.samples.len() == 1;
        self.samples.iter().filter(move |s| once || s.t >= a - pad && s.t <= b + pad)
    }
    /// How lively a stretch is, 0..1: camera and what moves in the picture.
    pub fn energy(&self, a: f64, b: f64) -> f32 {
        let (mut e, mut n) = (0.0, 0.0);
        for s in self.within(a, b) {
            let speed = s.flow[0].hypot(s.flow[1]) / 0.35 + s.growth.abs() / 0.3;
            e += (0.55 * speed + 0.45 * s.change / 0.25).min(1.0);
            n += 1.0;
        }
        if n > 0.0 { e / n } else { 0.0 }
    }
    /// What the camera does most of the time.
    pub fn movement(&self) -> &str {
        self.moves.iter().max_by(|a, b| (a.end - a.start).total_cmp(&(b.end - b.start))).map_or("static", |m| m.kind.as_str())
    }
    /// The same thing seen at about the same size: the likeness of the most alike pair of samples.
    pub fn likeness(&self, o: &Shot) -> f32 {
        let mut m = 0.0f32;
        for a in self.samples.iter().step_by(2) {
            for b in o.samples.iter().step_by(2) {
                m = m.max(a.print.likeness(&b.print));
            }
        }
        m
    }
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Facts {
    pub version: u32,
    pub fingerprint: u64,
    pub fps: f64,
    pub frames: i64,
    pub aspect: f64,
    pub shots: Vec<Shot>,
    /// A photograph: one picture, which stands as long as it is wanted.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub still: bool,
}

// ------------------------------------------------------------------ measuring
#[derive(Copy, Clone, Debug)]
pub struct Options {
    /// Looked-at frames per second.
    pub per_second: f64,
}
impl Default for Options {
    fn default() -> Self {
        Options { per_second: 2.0 }
    }
}
/// Every shot of a moving picture. `src` as `pn_vision::frames::of_media` gives it.
pub fn analyze(src: &Arc<dyn VideoSource>, m: &MediaItem, o: &Options, ctl: &Ctl) -> Result<Facts> {
    let n = src.frame_count();
    ensure!(n > 0, "'{}' has no frames", m.name);
    let fps = src.info().rate.fps().max(1.0);
    let space = pn_color::space(m.color_space());
    // of 100 frames a second every second one tells the same about the camera
    let stride = if fps > 80.0 { 2 } else { 1 };
    let part = |a: f64, b: f64| move |x: f64| a + (b - a) * x;
    let p1 = part(0.0, 0.5);
    let (path, change) = camera(src, n, stride, &Ctl { progress: &|x| (ctl.progress)(p1(x)), cancelled: ctl.cancelled })?;
    let rate = fps / stride as f64;
    let jolt = quality::shake(&path, rate);
    let moves = shot::camera_moves(&path, rate);
    let frame = |i: i64| i * stride;
    let secs = |f: i64| src.frame_pts(f.clamp(0, n - 1)).secs();
    let mut shots: Vec<Shot> = path
        .shots()
        .into_iter()
        .map(|(a, b)| {
            let (first, last) = (frame(a as i64), (frame(b as i64) - 1).min(n - 1));
            let last = if b == path.len() { n - 1 } else { last };
            Shot { first, last, start: secs(first), end: secs(last) + 1.0 / fps, ..Default::default() }
        })
        .collect();
    let step = (fps / o.per_second.max(0.1)).round().max(1.0) as i64;
    let want = Want { luma: Some((1280, 1)), picture: Some((1280, View::Display(space))), pixels: Some((256, View::Code)) };
    let q = QualityOptions { step: step as u32, faces: true, aesthetics: false, prints: false };
    let p2 = part(0.5, 1.0);
    let half = (step / 2).min((n - 1) / 2);
    let mut seen: Vec<Look> = vec![];
    read(src, Order::new(half, n - 1).every(step as u32), &want, &Ctl { progress: &|x| (ctl.progress)(p2(x)), cancelled: ctl.cancelled }, |f| {
        let p = f.picture.as_ref().context("no picture")?;
        let g = &f.luma.as_ref().context("no luma picture")?.levels[0];
        let mut k = quality::judge(f.index, g, f.pixels.as_ref().context("no pixels")?, Some(p), space, &q)?;
        let (taste, utility) = apple::aesthetics(p)?;
        k.aesthetics = Some(taste);
        seen.push(look(k, utility, p, m.pictured())?);
        Ok(true)
    })?;
    for s in &mut shots {
        fill(s, &seen, &path, &jolt, &change, rate, stride, &secs);
        s.moves = moves
            .iter()
            .filter(|x| frame(x.first) <= s.last && frame(x.last) >= s.first)
            .map(|x| Span {
                start: secs(frame(x.first).max(s.first)),
                end: secs(frame(x.last).min(s.last)) + 1.0 / fps,
                kind: name_of(x.kind),
                speed: x.speed,
                confidence: x.confidence,
            })
            .collect();
    }
    let i = src.info();
    Ok(Facts { version: VERSION, fingerprint: m.pictured(), fps, frames: n, aspect: i.width.max(1) as f64 / i.height.max(1) as f64, shots, still: false })
}
/// As long as a photograph can stand, in seconds.
pub const PHOTO: f64 = 20.0;
/// A photograph, by the picture that its camera stored (`pn_media::preview`).
pub fn photo(img: &pn_media::Image, m: &MediaItem) -> Result<Facts> {
    let (w, h) = (img.w as usize, img.h as usize);
    ensure!(w >= 32 && h >= 32 && img.px.len() >= w * h, "'{}' has no picture", m.name);
    // as it was turned by hand
    let turn = m.decode.turn % 360;
    let (tw, th) = if turn % 180 == 90 { (h, w) } else { (w, h) };
    let at = |x: usize, y: usize| {
        let (x, y) = match turn {
            90 => (y, h - 1 - x),
            180 => (w - 1 - x, h - 1 - y),
            270 => (w - 1 - y, x),
            _ => (x, y),
        };
        let c = img.px[y * w + x];
        [c[0], c[1], c[2]].map(|v| v.clamp(0.0, 1.0))
    };
    let rgb: Vec<u8> = (0..tw * th).flat_map(|i| at(i % tw, i / tw).map(|v| (v * 255.0).round() as u8)).collect();
    let p = Picture::from_rgb(tw as u32, th as u32, &rgb);
    let k = tw.max(th).div_ceil(256).max(1);
    let (sw, sh) = (tw / k, th / k);
    let px = pn_vision::frames::Pixels { w: sw as u32, h: sh as u32, px: (0..sw * sh).map(|i| at(i % sw * k + k / 2, i / sw * k + k / 2)).collect() };
    let mut q = quality::judge(0, &p.luma(), &px, Some(&p), pn_color::space("srgb"), &QualityOptions { step: 1, faces: true, aesthetics: false, prints: false })?;
    let (taste, utility) = apple::aesthetics(&p)?;
    q.aesthetics = Some(taste);
    let fps = 25.0;
    let frames = (PHOTO * fps) as i64;
    let judged = quality::shots(std::slice::from_ref(&q), &[(0, frames - 1)], None, &[]);
    let l = look(q, utility, &p, m.pictured())?;
    let s = Sample { good: l.q.total(0.0), ..l.s };
    let mut labels: Vec<(String, f32)> = s.labels.iter().filter(|x| x.1 >= 0.15).cloned().collect();
    labels.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let shot = Shot {
        first: 0,
        last: frames - 1,
        start: 0.0,
        end: PHOTO,
        keeper: judged.first().map_or(0.0, |j| j.keeper),
        sharp: s.sharp,
        exposure: judged.first().map_or(0.0, |j| j.exposure),
        flaws: judged.first().map(|j| j.flaws.iter().map(flaw).collect()).unwrap_or_default(),
        utility,
        size: shot::typical_size(&[l.size]),
        people: s.people.max(s.faces) as u32,
        labels,
        // (one picture alone does not tell a horizon from another line)
        samples: vec![s],
        ..Default::default()
    };
    Ok(Facts { version: VERSION, fingerprint: m.pictured(), fps, frames, aspect: tw as f64 / th as f64, shots: vec![shot], still: true })
}
fn name_of(m: Move) -> String {
    serde_json::to_value(m).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
}
/// Camera motion, and how much every frame differs from the one before (mean of the luma steps, code values).
fn camera(src: &Arc<dyn VideoSource>, n: i64, stride: i64, ctl: &Ctl) -> Result<(CameraPath, Vec<f32>)> {
    let o = CameraOptions { size: 640, features: 170, depth: true, ..Default::default() };
    let mut t: Option<CameraTracker> = None;
    let mut last: Option<Arc<Pyramid>> = None;
    let mut change = vec![];
    let lost = std::cell::Cell::new(0);
    read_all(src, Order::new(0, n - 1).every(stride as u32), &Want::luma(o.size, 5), ctl, |f| {
        let p = f.luma.filter(|_| !f.concealed);
        match (&mut t, &p) {
            (Some(t), Some(p)) => t.step(p.clone()),
            (Some(t), None) => t.miss(),
            (None, Some(p)) => t = Some(CameraTracker::new(0, p.clone(), o)),
            (None, None) => lost.set(lost.get() + 1),
        }
        if t.is_some() {
            change.push(match (&last, &p) {
                (Some(a), Some(b)) => step_of(a, b),
                _ => 0.0,
            });
        }
        if p.is_some() {
            last = p
        }
        Ok(true)
    })?;
    // a damaged start: what follows is measured as if it began there
    ensure!(lost.get() == 0 || t.is_some(), "no frame of the media can be read");
    Ok((t.context("no frames")?.finish(), change))
}
fn step_of(a: &Pyramid, b: &Pyramid) -> f32 {
    let (x, y) = (&a.levels[a.levels.len() - 1], &b.levels[b.levels.len() - 1]);
    if x.px.len() != y.px.len() {
        return 0.0;
    }
    x.px.iter().zip(&y.px).map(|(p, q)| p.abs_diff(*q) as f32).sum::<f32>() / 65535.0 / x.px.len().max(1) as f32
}
/// What is seen in one picture.
struct Look {
    q: FrameQuality,
    utility: bool,
    size: Option<(ShotSize, f32)>,
    s: Sample,
}
fn look(q: FrameQuality, utility: bool, p: &Picture, media: u64) -> Result<Look> {
    let faces = apple::faces(p, false, false)?;
    let people: Vec<pn_vision::geom::Box2> = apple::people(p, false)?.into_iter().map(|b| b.0).collect();
    let d = search::describe(media, q.frame, p, true)?;
    let big = faces.iter().max_by(|a, b| a.bounds.h.total_cmp(&b.bounds.h));
    let eye = match (big, people.first()) {
        (Some(f), _) => f.bounds.center(),
        // a person is looked at in the upper third
        (None, Some(b)) => [b.x + b.w * 0.5, b.y + b.h * 0.25],
        _ => attention(&apple::saliency(p)?.0),
    };
    let (lab, span) = tint(p);
    Ok(Look {
        size: shot::shot_size(&faces, &people),
        s: Sample {
            frame: q.frame,
            sharp: q.face_sharpness.unwrap_or(q.sharpness.score),
            taste: q.aesthetics,
            eyes: q.eyes,
            tone: q.tone,
            lab,
            span,
            eye,
            faces: faces.len().min(255) as u8,
            people: people.len().min(255) as u8,
            face: big.map_or(0.0, |f| f.bounds.h),
            horizon: horizon::find(&p.luma()),
            labels: d.labels.into_iter().take(12).collect(),
            print: Print::new(&d.print),
            hash: d.hash,
            ..Default::default()
        },
        q,
        utility,
    })
}
/// Middle of what catches the eye.
fn attention(m: &apple::RawMask) -> [f32; 2] {
    let (mut x, mut y, mut n) = (0.0f64, 0.0f64, 0.0f64);
    for (i, v) in m.v.iter().enumerate() {
        // the peaks, not the haze around them
        let w = (*v as f64).powi(3);
        x += w * ((i as u32 % m.w.max(1)) as f64 + 0.5);
        y += w * ((i as u32 / m.w.max(1)) as f64 + 0.5);
        n += w;
    }
    if n < 1e-9 { [0.5, 0.5] } else { [(x / n / m.w as f64) as f32, (y / n / m.h as f64) as f32] }
}
/// Mean OKLab of a picture, and lightness of its darkest and brightest tenth.
fn tint(p: &Picture) -> ([f32; 3], [f32; 2]) {
    let lin = |v: u8| {
        let x = v as f64 / 255.0;
        if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
    };
    let mut sum = [0.0f64; 3];
    let mut l = vec![];
    for c in p.bgra.as_chunks::<4>().0.iter().step_by(37) {
        let v = stats::oklab([lin(c[2]), lin(c[1]), lin(c[0])]);
        (0..3).for_each(|k| sum[k] += v[k]);
        l.push(v[0] as f32);
    }
    let n = l.len().max(1) as f64;
    l.sort_by(f32::total_cmp);
    let at = |q: f64| l.get(((l.len() as f64 - 1.0).max(0.0) * q) as usize).copied().unwrap_or(0.0);
    (sum.map(|v| (v / n) as f32), [at(0.1), at(0.9)])
}
fn median(mut v: Vec<f32>) -> Option<f32> {
    let m = v.len() / 2;
    (!v.is_empty()).then(|| *v.select_nth_unstable_by(m, f32::total_cmp).1)
}
#[allow(clippy::too_many_arguments)]
fn fill(s: &mut Shot, seen: &[Look], path: &CameraPath, jolt: &[f32], change: &[f32], rate: f64, stride: i64, secs: &dyn Fn(i64) -> f64) {
    let own: Vec<&Look> = seen.iter().filter(|l| l.q.frame >= s.first && l.q.frame <= s.last).collect();
    let w = (rate * 0.2).round().max(1.0) as usize;
    let edge = (s.first / stride) as usize;
    for l in &own {
        let i = (l.q.frame / stride) as usize;
        let (a, b) = (i.saturating_sub(w).max(edge + 1), (i + w).min(path.len().saturating_sub(1)));
        let (mut flow, mut growth, mut ch, mut k) = ([0.0f64; 2], 0.0f64, 0.0f32, 0.0f64);
        for j in a..=b {
            if path.motion.get(j).is_none_or(|m| m.cut) {
                continue;
            }
            let v = path.velocity(j, [0.0, 0.0]);
            // growth from how fast two points beside the middle part
            let (p, q) = (path.velocity(j, [-0.25, 0.0]), path.velocity(j, [0.25, 0.0]));
            flow = [flow[0] + v[0], flow[1] + v[1]];
            growth += (q[0] - p[0]) / 0.5;
            ch += change.get(j).copied().unwrap_or(0.0);
            k += 1.0;
        }
        let k = k.max(1.0);
        let shake = jolt.get(i.min(jolt.len().saturating_sub(1))).copied().unwrap_or(0.0);
        s.samples.push(Sample {
            t: secs(l.q.frame),
            good: l.q.total(quality::shake_penalty(shake)),
            flow: flow.map(|v| (v / k * rate) as f32),
            growth: (growth / k * rate) as f32,
            change: ch / k as f32 * rate as f32,
            shake,
            ..l.s.clone()
        });
    }
    let part = quality::shots(&own.iter().map(|l| l.q.clone()).collect::<Vec<_>>(), &[(s.first, s.last)], None, &[]);
    if let Some(p) = part.first().filter(|_| !own.is_empty()) {
        s.flaws = p.flaws.iter().map(flaw).collect();
        s.exposure = p.exposure;
        s.keeper = p.keeper;
    }
    s.sharp = median(s.samples.iter().map(|x| x.sharp).collect()).unwrap_or(0.0);
    s.shake = median(s.samples.iter().map(|x| x.shake).collect()).unwrap_or(0.0);
    s.keeper *= 1.0 - 0.5 * quality::shake_penalty(s.shake);
    if s.shake > 7.0 {
        s.flaws.push(flaw(&Flaw::Shaky));
    }
    s.utility = own.iter().filter(|l| l.utility).count() * 2 > own.len().max(1);
    s.size = shot::typical_size(&own.iter().map(|l| l.size).collect::<Vec<_>>());
    s.people = median(s.samples.iter().map(|x| x.people.max(x.faces) as f32).collect()).unwrap_or(0.0) as u32;
    let mut sums: std::collections::BTreeMap<&str, f32> = Default::default();
    for x in &s.samples {
        for (l, c) in &x.labels {
            *sums.entry(l).or_default() += c;
        }
    }
    let n = s.samples.len().max(1) as f32;
    let mut v: Vec<(String, f32)> = sums.into_iter().map(|(l, c)| (l.to_string(), c / n)).filter(|x| x.1 >= 0.15).collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    v.truncate(12);
    s.labels = v;
    let h: Vec<f32> = s.samples.iter().filter_map(|x| x.horizon.map(|h| h.tilt)).collect();
    // agreeing: a line that jumps about is not the horizon
    if h.len() * 2 > s.samples.len() && h.len() >= 2 {
        let m = median(h.clone()).unwrap_or(0.0);
        if h.iter().filter(|v| (**v - m).abs() < 1.5).count() * 4 >= h.len() * 3 {
            s.tilt = Some(m)
        }
    }
}
fn flaw(f: &Flaw) -> String {
    serde_json::to_value(f).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
}

// ------------------------------------------------------------------ keeping
/// Facts on disk, by what is in the file: they survive renames and belong to no project.
pub struct Shelf(pub PathBuf);
impl Default for Shelf {
    fn default() -> Self {
        Shelf(cache_dir().join("story"))
    }
}
impl Shelf {
    fn file(&self, m: &MediaItem) -> PathBuf {
        // the same picture read as another colour space looks different
        let h = hash64(format!("{}/{:?}", m.color_space(), m.full_range()).as_bytes(), VERSION as u64);
        self.0.join(format!("{:016x}-{:08x}.json", m.pictured(), h as u32))
    }
    pub fn known(&self, m: &MediaItem) -> Option<Facts> {
        if m.pictured() == 0 {
            return None;
        }
        let f: Facts = serde_json::from_slice(&std::fs::read(self.file(m)).ok()?).ok()?;
        (f.version == VERSION && f.fingerprint == m.pictured()).then_some(f)
    }
    pub fn keep(&self, m: &MediaItem, f: &Facts) -> Result<()> {
        if m.pictured() == 0 {
            return Ok(());
        }
        std::fs::create_dir_all(&self.0)?;
        write_atomic(&self.file(m), &serde_json::to_vec(f)?)
    }
    /// Known, or measured now and kept.
    pub fn get(&self, m: &Arc<MediaItem>, ctl: &Ctl) -> Result<Facts> {
        if let Some(f) = self.known(m) {
            return Ok(f);
        }
        ensure!(m.info.has_video(), "'{}' has no picture", m.name);
        ensure!(!m.offline, "'{}' is offline; relink it with media_relink", m.name);
        if m.info.is_still() {
            let path = std::path::Path::new(&m.path);
            let f = photo(&pn_media::preview(path, 1280).with_context(|| m.path.clone())?, m)?;
            ensure!(pn_media::still(path, &m.info), "'{}' was replaced while it was looked at; ask again", m.name);
            self.keep(m, &f)?;
            return Ok(f);
        }
        let o = pn_media::OpenOptions { decode: m.source(), ..Default::default() };
        let src = pn_media::open_video(std::path::Path::new(&m.path), 0, o).with_context(|| m.path.clone())?;
        let src = pn_vision::frames::of_media(src, m);
        let f = analyze(&src, m, &Options::default(), ctl)?;
        // kept under the name of what was measured, if it still is that
        src.unchanged()?;
        ensure!(pn_media::still(std::path::Path::new(&m.path), &m.info), "'{}' was replaced while it was looked at; ask again", m.name);
        self.keep(m, &f)?;
        Ok(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prints_survive_one_byte_per_number() {
        let mut s = crate::seed::Seed::new(4);
        let mut v = |bias: f32| -> Vec<f32> { (0..768).map(|_| (s.next() >> 40) as f32 / (1u64 << 24) as f32 - 0.5 + bias).collect() };
        let (a, b) = (v(0.0), v(0.0));
        let near: Vec<f32> = a.iter().zip(&b).map(|(x, y)| x + 0.2 * y).collect();
        let (pa, pb, pn) = (Print::new(&a), Print::new(&b), Print::new(&near));
        assert!(pa.likeness(&pa) > 0.999 && pa.likeness(&pb) < 0.05 && pa.likeness(&pn) > 0.9);
        let j = serde_json::to_string(&pa).unwrap();
        assert!(j.len() < 1100, "{}", j.len());
        assert_eq!(serde_json::from_str::<Print>(&j).unwrap(), pa);
    }
}
