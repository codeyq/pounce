//! Faces over time: tracks, open eyes, and "find this person".
//!
//! Vision has no public identity descriptor. Identity is compared through image feature prints of aligned, light-normalized face crops, averaged over
//! a whole face track and centered on the collection (what all faces have in common says nothing about who it is). That separates people well
//! within a project; it is not a biometric and its result is a suggestion the user can merge, split and name.
use crate::apple::{self, Face, Landmarks};
use crate::frames::*;
use crate::geom::Box2;
use pn_base::*;
use pn_media::VideoSource;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FaceSample {
    pub frame: i64,
    pub bounds: Box2,
    pub confidence: f32,
    /// Radians.
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    /// How usable the picture of this face is, 0..1.
    pub quality: f32,
    /// 0 closed .. 1 open; None when the eyes cannot be judged (turned away, too small).
    pub eyes: Option<f32>,
    /// Distance between the eyes as a fraction of the picture height: how close the face is.
    pub eye_distance: f32,
}
/// One face followed through consecutive samples.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FaceTrack {
    /// Fingerprint of the media the track belongs to.
    pub media: u64,
    pub id: u32,
    pub samples: Vec<FaceSample>,
    /// Mean descriptor, unit length; empty when no sample was good enough.
    pub print: Vec<f32>,
    /// Face proportions (see `proportions`), mean over the good samples.
    pub shape: Vec<f32>,
    /// Samples behind `print`.
    pub evidence: u32,
}
impl FaceTrack {
    pub fn first(&self) -> i64 {
        self.samples.first().map(|s| s.frame).unwrap_or(0)
    }
    pub fn last(&self) -> i64 {
        self.samples.last().map(|s| s.frame).unwrap_or(0)
    }
    /// The sample that shows the face best.
    pub fn best(&self) -> Option<&FaceSample> {
        self.samples.iter().max_by(|a, b| merit(a).total_cmp(&merit(b)).then(b.frame.cmp(&a.frame)))
    }
}
fn merit(s: &FaceSample) -> f32 {
    s.quality * 0.6 + s.eyes.unwrap_or(0.5) * 0.25 + (s.bounds.h * 1.5).min(0.5) - s.yaw.abs() * 0.2
}

fn center(p: &[[f32; 2]]) -> Option<[f32; 2]> {
    let n = p.len() as f32;
    (n > 0.0).then(|| [p.iter().map(|q| q[0]).sum::<f32>() / n, p.iter().map(|q| q[1]).sum::<f32>() / n])
}
/// Eye centers in pixels, left one first, as they appear in the picture.
fn eyes_px(l: &Landmarks, w: f32, h: f32) -> Option<([f32; 2], [f32; 2])> {
    let (a, b) = (center(&l.left_eye)?, center(&l.right_eye)?);
    let (a, b) = ([a[0] * w, a[1] * h], [b[0] * w, b[1] * h]);
    Some(if a[0] < b[0] { (a, b) } else { (b, a) })
}
/// How far both eyes are open, 0..1. None when the face is turned too far or too small to tell.
pub fn eye_openness(p: &Picture, f: &Face) -> Option<f32> {
    let l = f.landmarks.as_ref()?;
    let (a, b) = eyes_px(l, p.w as f32, p.h as f32)?;
    let e = (b[0] - a[0]).hypot(b[1] - a[1]);
    if e < 12.0 || f.yaw.abs() > 0.7 {
        return None;
    }
    let (cs, sn) = ((b[0] - a[0]) / e, (b[1] - a[1]) / e);
    // outline: height against width of each eye, in the frame of the eye line
    let outline = |pts: &[[f32; 2]]| -> Option<f32> {
        let (mut x, mut y) = ([f32::MAX, f32::MIN], [f32::MAX, f32::MIN]);
        for q in pts {
            let d = [q[0] * p.w as f32, q[1] * p.h as f32];
            let (u, v) = (d[0] * cs + d[1] * sn, -d[0] * sn + d[1] * cs);
            (x, y) = ([x[0].min(u), x[1].max(u)], [y[0].min(v), y[1].max(v)]);
        }
        (pts.len() >= 4 && x[1] > x[0]).then(|| (y[1] - y[0]) / (x[1] - x[0]))
    };
    let shape = (outline(&l.left_eye)? + outline(&l.right_eye)?) * 0.5;
    // picture: along the eye line an open eye goes white, dark, white; a closed lid only shades across that line, whatever the skin
    let detail = |c: [f32; 2]| {
        let (rx, ry) = (e * 0.18, e * 0.035);
        let mut all = vec![];
        let mut sum = 0.0;
        for j in -2..=2 {
            let row: Vec<f32> = (0..=20)
                .map(|i| {
                    let (u, w) = ((i as f32 / 10.0 - 1.0) * rx, j as f32 * 0.5 * ry);
                    luma(p, c[0] + u * cs - w * sn, c[1] + u * sn + w * cs)
                })
                .collect();
            // light from one side is a slope, not an iris
            let n = row.len() as f32;
            let mean = row.iter().sum::<f32>() / n;
            let slope = row.iter().enumerate().map(|(i, v)| (i as f32 - 10.0) * (v - mean)).sum::<f32>()
                / row.iter().enumerate().map(|(i, _)| (i as f32 - 10.0).powi(2)).sum::<f32>();
            let mut flat: Vec<f32> = row.iter().enumerate().map(|(i, v)| v - mean - slope * (i as f32 - 10.0)).collect();
            flat.sort_by(f32::total_cmp);
            sum += flat[18] - flat[2];
            all.extend(row);
        }
        all.sort_by(f32::total_cmp);
        sum / 5.0 / all[all.len() / 2].max(0.25)
    };
    let detail = (detail(a) + detail(b)) * 0.5;
    let ramp = |x: f32, lo: f32, hi: f32| ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    Some((0.35 * ramp(shape, 0.12, 0.30) + 0.65 * ramp(detail, 0.18, 0.60)).clamp(0.0, 1.0))
}
/// Where somebody looks, against the camera: radians to the right and up in the picture, of the head and (to the sides) of the eyes in it. None where the eyes are not seen well enough.
/// It is for comparing with the same person a moment later, not for telling what they look at.
pub fn gaze(p: &Picture, f: &Face) -> Option<[f32; 2]> {
    let l = f.landmarks.as_ref()?;
    let (w, h) = (p.w as f32, p.h as f32);
    let (a, b) = eyes_px(l, w, h)?;
    if (b[0] - a[0]).hypot(b[1] - a[1]) < 12.0 || f.yaw.abs() > 1.2 {
        return None;
    }
    // how far the iris is from the middle of its eye, in widths of that: where it is darkest (the pupils that the system tells stay near the middle)
    let off = |eye: &[[f32; 2]]| {
        let c = center(eye)?;
        let x = eye.iter().fold([f32::MAX, f32::MIN], |m, p| [m[0].min(p[0]), m[1].max(p[0])]);
        let (wide, c) = ((x[1] - x[0]) * w, [c[0] * w, c[1] * h]);
        if wide < 6.0 {
            return None;
        }
        let at = |i: i32, j: i32| luma(p, c[0] + i as f32 / 20.0 * 0.9 * wide, c[1] + j as f32 / 20.0 * 0.5 * wide);
        let all: Vec<(i32, i32, f32)> = (-10..=10).flat_map(|j| (-10..=10).map(move |i| (i, j))).map(|(i, j)| (i, j, at(i, j))).collect();
        let (lo, hi) = all.iter().fold((1.0f32, 0.0f32), |m, a| (m.0.min(a.2), m.1.max(a.2)));
        let dark = |v: f32| ((lo + 0.4 * (hi - lo) - v) / (0.4 * (hi - lo)).max(1e-3)).max(0.0).powi(2);
        let sum: f32 = all.iter().map(|a| dark(a.2)).sum();
        (sum > 1.0 && hi - lo > 0.1).then(|| [wide * wide, all.iter().map(|a| a.0 as f32 * dark(a.2)).sum::<f32>() / sum / 20.0 * 0.9])
    };
    let both: Vec<[f32; 2]> = [off(&l.left_eye), off(&l.right_eye)].into_iter().flatten().collect();
    // (of a head that is turned the eye on the far side is half hidden: the one that is seen better counts for more)
    let n: f32 = both.iter().map(|b| b[0].powi(2)).sum();
    if both.is_empty() || n <= 0.0 {
        return None;
    }
    let eye = both.iter().map(|b| b[1] * b[0].powi(2)).sum::<f32>() / n;
    // (and the more a head is turned the less its eyes are seen as they are)
    let k = 1.5 * (1.0 - f.yaw.abs() / 0.7).max(0.0);
    // (up and down the lids go with the eyes: what is dark there says nothing)
    Some([f.yaw + k * eye, -f.pitch])
}
fn luma(p: &Picture, x: f32, y: f32) -> f32 {
    let (x, y) = ((x.max(0.0) as usize).min(p.w as usize - 1), (y.max(0.0) as usize).min(p.h as usize - 1));
    let c = &p.bgra[(y * p.w as usize + x) * 4..];
    (c[0] as f32 * 0.0722 + c[1] as f32 * 0.7152 + c[2] as f32 * 0.2126) / 255.0
}
/// Upright face crop with the eyes in fixed places and normalized light. None when the face has no usable landmarks.
pub fn aligned_crop(p: &Picture, f: &Face, size: usize) -> Option<Picture> {
    let (a, b) = eyes_px(f.landmarks.as_ref()?, p.w as f32, p.h as f32)?;
    let d = [b[0] - a[0], b[1] - a[1]];
    let e = d[0].hypot(d[1]);
    if e < 8.0 {
        return None;
    }
    let (cs, sn) = (d[0] / e, d[1] / e);
    // turning the head shortens the eye distance but not the face
    let k = e / f.yaw.cos().max(0.5) * 2.8 / size as f32;
    let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
    let mut rgb: Vec<[f32; 3]> = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            let (u, v) = ((x as f32 - size as f32 * 0.5) * k, (y as f32 - size as f32 * 0.40) * k);
            let (sx, sy) =
                ((mid[0] + u * cs - v * sn).clamp(0.0, p.w as f32 - 1.001), (mid[1] + u * sn + v * cs).clamp(0.0, p.h as f32 - 1.001));
            let (ix, iy) = (sx as usize, sy as usize);
            let (fx, fy) = (sx - ix as f32, sy - iy as f32);
            let at =
                |x: usize, y: usize, c: usize| p.bgra[(y.min(p.h as usize - 1) * p.w as usize + x.min(p.w as usize - 1)) * 4 + c] as f32;
            let s = |c: usize| {
                (at(ix, iy, c) * (1.0 - fx) + at(ix + 1, iy, c) * fx) * (1.0 - fy)
                    + (at(ix, iy + 1, c) * (1.0 - fx) + at(ix + 1, iy + 1, c) * fx) * fy
            };
            rgb.push([s(2), s(1), s(0)]);
        }
    }
    let n = rgb.len() as f32;
    let mean = rgb.iter().map(|c| c.iter().sum::<f32>()).sum::<f32>() / (3.0 * n);
    let dev = (rgb.iter().map(|c| (c.iter().sum::<f32>() / 3.0 - mean).powi(2)).sum::<f32>() / n).sqrt().max(1.0);
    let bytes: Vec<u8> = rgb.iter().flat_map(|c| c.map(|v| ((v - mean) / dev * 48.0 + 118.0).clamp(0.0, 255.0) as u8)).collect();
    Some(Picture::from_rgb(size as u32, size as u32, &bytes))
}
/// Proportions of a face in units of the eye distance, for nearly frontal views: brow height, nose length, mouth height, mouth width, face width.
fn proportions(p: &Picture, f: &Face) -> Option<Vec<f32>> {
    let l = f.landmarks.as_ref()?;
    if f.yaw.abs() > 0.35 || f.pitch.abs() > 0.4 {
        return None;
    }
    let (w, h) = (p.w as f32, p.h as f32);
    let (a, b) = eyes_px(l, w, h)?;
    let d = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-3);
    let (cs, sn) = ((b[0] - a[0]) / d, (b[1] - a[1]) / d);
    // turning the head shortens the eye distance
    let e = (d / f.yaw.cos()).max(1.0);
    let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
    let place = |q: [f32; 2]| {
        let d = [q[0] * w - mid[0], q[1] * h - mid[1]];
        [(d[0] * cs + d[1] * sn) / e, (-d[0] * sn + d[1] * cs) / e]
    };
    let span = |v: &[[f32; 2]]| v.iter().map(|q| place(*q)[0]).fold([f32::MAX, f32::MIN], |r, x| [r[0].min(x), r[1].max(x)]);
    let brow = center(&[l.left_brow.clone(), l.right_brow.clone()].concat())?;
    let nose = l.nose.iter().map(|q| place(*q)[1]).fold(f32::MIN, f32::max);
    let mouth = center(&l.outer_lips)?;
    let (m, c) = (span(&l.outer_lips), span(&l.contour));
    let v = vec![-place(brow)[1], nose, place(mouth)[1], m[1] - m[0], c[1] - c[0]];
    v.iter().all(|x| x.is_finite() && x.abs() < 8.0).then_some(v)
}

// ------------------------------------------------------------------ tracks
/// Links detections of consecutive samples into tracks.
pub struct FaceTracker {
    media: u64,
    open: Vec<Open>,
    done: Vec<FaceTrack>,
    next: u32,
    /// Samples a face may be missing.
    patience: u32,
}
struct Open {
    t: FaceTrack,
    missing: u32,
    sum: Vec<f32>,
    shapes: Vec<Vec<f32>>,
    /// Merit of the descriptors taken so far: only better views are worth another one.
    taken: Vec<f32>,
}
const PRINTS: usize = 6;
impl FaceTracker {
    pub fn new(media: u64) -> FaceTracker {
        FaceTracker { media, open: vec![], done: vec![], next: 1, patience: 2 }
    }
    /// Everything before this frame belongs to another shot.
    pub fn cut(&mut self) {
        for o in std::mem::take(&mut self.open) {
            self.done.push(o.finish());
        }
    }
    /// Faces found in one sampled picture.
    pub fn add(&mut self, frame: i64, p: &Picture, found: &[Face]) -> Result<()> {
        // the best overlapping pairs first
        let mut pairs: Vec<(f32, usize, usize)> = vec![];
        for (i, o) in self.open.iter().enumerate() {
            let Some(last) = o.t.samples.last() else { continue };
            for (j, f) in found.iter().enumerate() {
                let (a, b) = (last.bounds.center(), f.bounds.center());
                let size = (last.bounds.h + f.bounds.h) * 0.5;
                let away = (a[0] - b[0]).hypot(a[1] - b[1]) / size.max(1e-4);
                let alike = (last.bounds.h / f.bounds.h.max(1e-4)).ln().abs();
                let iou = last.bounds.iou(&f.bounds);
                if iou > 0.1 || (away < 1.0 + 0.5 * o.missing as f32 && alike < 0.5) {
                    pairs.push((iou * 2.0 - away - alike, i, j));
                }
            }
        }
        pairs.sort_by(|a, b| b.0.total_cmp(&a.0).then((a.1, a.2).cmp(&(b.1, b.2))));
        let (mut used, mut taken) = (vec![false; self.open.len()], vec![false; found.len()]);
        for (_, i, j) in pairs {
            if !used[i] && !taken[j] {
                (used[i], taken[j]) = (true, true);
                self.open[i].push(frame, p, &found[j])?;
            }
        }
        for (i, u) in used.iter().enumerate() {
            self.open[i].missing = if *u { 0 } else { self.open[i].missing + 1 };
        }
        for (j, t) in taken.iter().enumerate() {
            if !t {
                let mut o = Open {
                    t: FaceTrack { media: self.media, id: self.next, ..Default::default() },
                    missing: 0,
                    sum: vec![],
                    shapes: vec![],
                    taken: vec![],
                };
                self.next += 1;
                o.push(frame, p, &found[j])?;
                self.open.push(o);
            }
        }
        let patience = self.patience;
        let (gone, stay): (Vec<Open>, Vec<Open>) = std::mem::take(&mut self.open).into_iter().partition(|o| o.missing > patience);
        self.open = stay;
        self.done.extend(gone.into_iter().map(Open::finish));
        Ok(())
    }
    pub fn finish(mut self) -> Vec<FaceTrack> {
        self.cut();
        self.done.sort_by_key(|t| (t.first(), t.id));
        self.done
    }
}
impl Open {
    fn push(&mut self, frame: i64, p: &Picture, f: &Face) -> Result<()> {
        let eyes = eye_openness(p, f);
        let eye_distance = f
            .landmarks
            .as_ref()
            .and_then(|l| eyes_px(l, p.w as f32, p.h as f32))
            .map(|(a, b)| (b[0] - a[0]).hypot(b[1] - a[1]) / p.h as f32)
            .unwrap_or(f.bounds.h * 0.4);
        let s = FaceSample {
            frame,
            bounds: f.bounds,
            confidence: f.confidence,
            yaw: f.yaw,
            pitch: f.pitch,
            roll: f.roll,
            quality: f.quality.unwrap_or(f.confidence * 0.5),
            eyes,
            eye_distance,
        };
        let m = merit(&s);
        let usable = eye_distance * p.h as f32 >= 14.0 && f.yaw.abs() < 0.8;
        if usable && (self.taken.len() < PRINTS || self.taken.iter().all(|t| m > t + 0.02)) && self.taken.len() < PRINTS * 2 {
            if let Some(c) = aligned_crop(p, f, 224) {
                let mut v = apple::feature_print(&c)?;
                unit(&mut v);
                if self.sum.is_empty() {
                    self.sum = vec![0.0; v.len()];
                }
                self.sum.iter_mut().zip(&v).for_each(|(a, b)| *a += b * m.max(0.05));
                self.taken.push(m);
            }
        }
        self.shapes.extend(proportions(p, f));
        self.t.samples.push(s);
        Ok(())
    }
    fn finish(mut self) -> FaceTrack {
        unit(&mut self.sum);
        let n = self.shapes.len() as f32;
        if let Some(d) = self.shapes.first().map(|s| s.len()) {
            self.t.shape = (0..d).map(|k| self.shapes.iter().map(|s| s[k]).sum::<f32>() / n).collect();
        }
        FaceTrack { print: self.sum, evidence: self.taken.len() as u32, ..self.t }
    }
}
fn unit(v: &mut [f32]) {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 1e-9 {
        v.iter_mut().for_each(|x| *x /= n);
    }
}
fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
/// Face tracks of frames `from..=to`, sampling every `step` frames. `view` must be a display view. `cuts`: first frames of shots.
pub fn analyze(
    src: &Arc<dyn VideoSource>,
    media: u64,
    from: i64,
    to: i64,
    step: u32,
    view: View,
    cuts: &[i64],
    ctl: &Ctl,
) -> Result<Vec<FaceTrack>> {
    let mut t = FaceTracker::new(media);
    let mut last = from;
    read(src, Order::new(from, to).every(step), &Want::picture(1280, view), ctl, |f| {
        let p = f.picture.context("no picture")?;
        if cuts.iter().any(|c| *c > last && *c <= f.index) {
            t.cut();
        }
        last = f.index;
        t.add(f.index, &p, &apple::faces(&p, true, true)?)?;
        Ok(true)
    })?;
    Ok(t.finish())
}

// ------------------------------------------------------------------ people
/// What the user said about tracks (indices into the list being grouped).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    pub same: Vec<(usize, usize)>,
    pub different: Vec<(usize, usize)>,
}
/// How alike two people must be to be grouped, on the scale of `Comparison::likeness`.
pub const SAME: f32 = 0.3;

/// Prepared descriptors of a set of tracks.
pub struct Comparison {
    v: Vec<Vec<f32>>,
    shape: Vec<Vec<f32>>,
    raw: Vec<Vec<f32>>,
    /// The collection shows clearly different faces, so what they have in common can be taken out.
    centered: bool,
    spread: Vec<f32>,
}
impl Comparison {
    pub fn new(tracks: &[FaceTrack]) -> Comparison {
        let raw: Vec<Vec<f32>> = tracks.iter().map(|t| t.print.clone()).collect();
        let used: Vec<&Vec<f32>> = raw.iter().filter(|v| !v.is_empty()).collect();
        let dim = used.first().map(|v| v.len()).unwrap_or(0);
        let n = used.len() as f32;
        // two people in one picture, or descriptors far apart: there is somebody to tell apart
        let varied = (0..used.len()).any(|i| (0..i).any(|j| dot(used[i], used[j]) < VARIED));
        let centered = used.len() >= 4 && varied;
        let mean: Vec<f32> = (0..dim).map(|d| used.iter().map(|v| v[d]).sum::<f32>() / n).collect();
        let v = raw
            .iter()
            .map(|v| {
                let mut c: Vec<f32> = v.iter().zip(&mean).map(|(a, b)| if centered { a - b } else { *a }).collect();
                unit(&mut c);
                c
            })
            .collect();
        let shape: Vec<Vec<f32>> = tracks.iter().map(|t| t.shape.clone()).collect();
        let k = shape.iter().map(|s| s.len()).max().unwrap_or(0);
        let spread = (0..k)
            .map(|d| {
                let x: Vec<f32> = shape.iter().filter_map(|s| s.get(d).copied()).collect();
                let m = x.iter().sum::<f32>() / x.len().max(1) as f32;
                (x.iter().map(|v| (v - m).powi(2)).sum::<f32>() / x.len().max(1) as f32).sqrt().max(0.03)
            })
            .collect();
        Comparison { v, shape, raw, centered, spread }
    }
    /// -1..1; people are taken for the same above `SAME`. Tracks without a descriptor are like nobody.
    pub fn likeness(&self, i: usize, j: usize) -> f32 {
        if self.v[i].is_empty() || self.v[j].is_empty() {
            return -1.0;
        }
        // in a uniform collection the raw similarity has to be very high; mapped so that both scales share the threshold
        let face = if self.centered {
            dot(&self.v[i], &self.v[j])
        } else {
            (dot(&self.raw[i], &self.raw[j]) - ALIKE) / (1.0 - ALIKE) * (1.0 - SAME) + SAME
        };
        let (a, b) = (&self.shape[i], &self.shape[j]);
        let form = if a.is_empty() || a.len() != b.len() {
            0.0
        } else {
            (a.iter().zip(b).zip(&self.spread).map(|((x, y), s)| ((x - y) / s).powi(2)).sum::<f32>() / a.len() as f32).sqrt()
        };
        // proportions only speak against: many people share them, few differ by two standard deviations from themselves
        (face - 0.10 * (form - 1.2).clamp(0.0, 2.0)).clamp(-1.0, 1.0)
    }
}
/// Raw descriptors of the same person over different tracks are at least this alike; below `VARIED` they are certainly different people.
const ALIKE: f32 = 0.95;
const VARIED: f32 = 0.93;

/// Groups tracks by person; returns one person number per track, numbered by first appearance. Tracks without a usable descriptor get their own
/// person. Faces seen in the same picture are never grouped, whatever they look like.
pub fn group(tracks: &[FaceTrack], known: &Known) -> Vec<usize> {
    let n = tracks.len();
    let c = Comparison::new(tracks);
    let different: HashSet<(usize, usize)> = known.different.iter().map(|(a, b)| (*a.min(b), *a.max(b))).collect();
    let never = |i: usize, j: usize| {
        let (a, b) = (&tracks[i], &tracks[j]);
        a.media == b.media && a.first() <= b.last() && b.first() <= a.last() || different.contains(&(i.min(j), i.max(j)))
    };
    let mut islands = Joined::new(n);
    known.same.iter().filter(|(a, b)| *a < n && *b < n).for_each(|(a, b)| islands.join(*a, *b));
    let mut same = Joined(islands.0.clone());
    // two groups are joined when their members are alike on average, so at least two of them are: what is not connected by such pairs stays apart
    for from in (0..n).step_by(ROWS) {
        let near: Vec<Vec<usize>> =
            (from..(from + ROWS).min(n)).into_par_iter().map(|i| (0..i).filter(|j| c.likeness(i, *j) > SAME).collect()).collect();
        for (i, v) in near.into_iter().enumerate() {
            v.into_iter().for_each(|j| islands.join(from + i, j))
        }
    }
    let mut sets: Vec<Vec<usize>> = vec![];
    for island in islands.sets() {
        // what the user joined is joined, whatever it looks like
        let mut start: Vec<Vec<usize>> = vec![];
        let mut of: HashMap<usize, usize> = HashMap::new();
        for i in island {
            let k = *of.entry(same.root(i)).or_insert_with(|| {
                start.push(vec![]);
                start.len() - 1
            });
            start[k].push(i)
        }
        sets.extend(linked(start, |i, j| if never(i, j) { f32::NEG_INFINITY } else { c.likeness(i, j) }))
    }
    sets.iter_mut().for_each(|s| s.sort_unstable());
    sets.sort_by_key(|s| s.iter().map(|i| (tracks[*i].media, tracks[*i].first(), *i)).min());
    let mut out = vec![0; n];
    for (p, s) in sets.iter().enumerate() {
        for i in s {
            out[*i] = p;
        }
    }
    out
}
/// Rows of the comparison of everything with everything that are in memory at once.
const ROWS: usize = 512;
/// Disjoint sets of numbers.
struct Joined(Vec<usize>);
impl Joined {
    fn new(n: usize) -> Joined {
        Joined((0..n).collect())
    }
    fn root(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }
    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root(a), self.root(b));
        self.0[a.max(b)] = a.min(b)
    }
    fn sets(&mut self) -> Vec<Vec<usize>> {
        let mut v: Vec<Vec<usize>> = vec![vec![]; self.0.len()];
        for i in 0..self.0.len() {
            let r = self.root(i);
            v[r].push(i)
        }
        v.retain(|s| !s.is_empty());
        v
    }
}
/// Joins sets from the most alike pair down while their mean likeness exceeds `SAME` (average linkage). Chains of nearest neighbours find the same
/// joins as a search for the best pair each time, in a time that grows with the square of their number.
fn linked(mut sets: Vec<Vec<usize>>, like: impl Fn(usize, usize) -> f32 + Sync) -> Vec<Vec<usize>> {
    let n = sets.len();
    if n < 2 {
        return sets;
    }
    // sums over the pairs of two sets: row y holds x < y
    let mut sum: Vec<f32> = (1..n)
        .into_par_iter()
        .flat_map_iter(|y| {
            let (sets, like) = (&sets, &like);
            (0..y).map(move |x| sets[x].iter().map(|i| sets[y].iter().map(|j| like(*i, *j)).sum::<f32>()).sum())
        })
        .collect();
    let at = |x: usize, y: usize| {
        let (x, y) = (x.min(y), x.max(y));
        y * (y - 1) / 2 + x
    };
    let mut alive: Vec<usize> = (0..n).collect();
    let mut chain: Vec<usize> = vec![];
    let mut out = vec![];
    while let Some(first) = alive.first().copied() {
        let a = *chain.last().unwrap_or(&first);
        if chain.is_empty() {
            chain.push(a)
        }
        // of equally alike ones the one before it in the chain, so that chains end
        let before = (chain.len() > 1).then(|| chain[chain.len() - 2]);
        let mean = |x: usize| sum[at(a, x)] / (sets[a].len() * sets[x].len()) as f32;
        let mut best = before.map(|b| (mean(b), b));
        for x in &alive {
            if *x != a {
                let m = mean(*x);
                if best.is_none_or(|b| m > b.0) {
                    best = Some((m, *x))
                }
            }
        }
        let gone = match best {
            Some((m, b)) if m > SAME && Some(b) == before => {
                // each other's nearest: one set
                chain.truncate(chain.len() - 2);
                for x in alive.iter().filter(|x| **x != a && **x != b) {
                    sum[at(b, *x)] += sum[at(a, *x)]
                }
                let m = std::mem::take(&mut sets[a]);
                sets[b].extend(m);
                a
            }
            Some((m, b)) if m > SAME => {
                chain.push(b);
                continue;
            }
            // nobody is like this one any more
            _ => {
                chain.pop();
                out.push(std::mem::take(&mut sets[a]));
                a
            }
        };
        alive.retain(|x| *x != gone);
    }
    out
}
/// Tracks ordered by how much they look like track `query`, best first.
pub fn find(tracks: &[FaceTrack], query: usize) -> Vec<(usize, f32)> {
    let c = Comparison::new(tracks);
    let mut v: Vec<(usize, f32)> = (0..tracks.len()).filter(|i| *i != query).map(|i| (i, c.likeness(query, i))).collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    fn track(id: u32, media: u64, frames: (i64, i64), print: Vec<f32>) -> FaceTrack {
        let s = |f| FaceSample {
            frame: f,
            bounds: Box2::new(0.4, 0.3, 0.1, 0.2),
            confidence: 0.9,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            quality: 0.5,
            eyes: Some(1.0),
            eye_distance: 0.1,
        };
        let mut print = print;
        unit(&mut print);
        FaceTrack { media, id, samples: vec![s(frames.0), s(frames.1)], print, shape: vec![], evidence: 3 }
    }
    /// A descriptor: the face everybody shares plus what is individual plus variation.
    fn print(person: usize, variation: usize) -> Vec<f32> {
        let mut r = crate::fit::Rng::new(1000 + person as u64);
        let mut q = crate::fit::Rng::new(77 + variation as u64 * 31 + person as u64);
        (0..64).map(|i| 1.0 + 0.1 * (i as f32).sin() + 0.35 * r.normal() as f32 + 0.1 * q.normal() as f32).collect()
    }
    #[test]
    fn people_are_grouped_across_media() {
        let mut t = vec![];
        for k in 0..12 {
            t.push(track(k, k as u64, (0, 50), print(k as usize % 3, k as usize)));
        }
        let g = group(&t, &Known::default());
        assert!((0..12).all(|i| g[i] == i % 3), "{g:?}");
        let f = find(&t, 4);
        assert!(f[..3].iter().all(|x| x.0 % 3 == 1) && f[2].1 > SAME && f[3].1 < SAME, "{f:?}");
    }
    #[test]
    fn faces_in_one_picture_are_different_people() {
        let t = vec![
            track(1, 5, (0, 100), print(0, 1)),
            track(2, 5, (50, 150), print(0, 2)),
            track(3, 5, (200, 300), print(0, 3)),
            track(4, 6, (0, 10), print(1, 4)),
        ];
        let g = group(&t, &Known::default());
        assert_ne!(g[0], g[1]);
        assert!(g[2] == g[0] || g[2] == g[1]);
        // the user knows better
        let k = Known { same: vec![(1, 2)], different: vec![(0, 2)] };
        let g = group(&t, &k);
        assert!(g[1] == g[2] && g[0] != g[2]);
        assert_eq!(group(&t, &k), g, "deterministic");
    }
    /// Average linkage by looking for the best pair each time.
    fn plain(mut sets: Vec<Vec<usize>>, like: impl Fn(usize, usize) -> f32) -> Vec<Vec<usize>> {
        loop {
            let mut best: Option<(f32, usize, usize)> = None;
            for x in 0..sets.len() {
                for y in x + 1..sets.len() {
                    let s = sets[x].iter().map(|i| sets[y].iter().map(|j| like(*i, *j)).sum::<f32>()).sum::<f32>()
                        / (sets[x].len() * sets[y].len()) as f32;
                    if s > SAME && best.is_none_or(|b| s > b.0) {
                        best = Some((s, x, y));
                    }
                }
            }
            let Some((_, x, y)) = best else { return sets };
            let m = sets.remove(y);
            sets[x].extend(m);
        }
    }
    #[test]
    fn fast_linkage_gives_the_same_groups_as_the_plain_one() {
        let ordered = |mut v: Vec<Vec<usize>>| {
            v.iter_mut().for_each(|s| s.sort_unstable());
            v.sort();
            v
        };
        for seed in 0..40u64 {
            let mut r = crate::fit::Rng::new(seed);
            let n = 5 + r.below(60);
            let v: Vec<Vec<f32>> = (0..n)
                .map(|i| {
                    let mut p: Vec<f32> = (0..12).map(|d| if d == i % 7 { 1.0 } else { 0.0 } + 0.45 * r.normal() as f32).collect();
                    unit(&mut p);
                    p
                })
                .collect();
            let bar: Vec<(usize, usize)> = (0..n / 3).map(|_| (r.below(n), r.below(n))).collect();
            let like = |i: usize, j: usize| {
                if bar.iter().any(|b| *b == (i, j) || *b == (j, i)) { f32::NEG_INFINITY } else { dot(&v[i], &v[j]) }
            };
            let start: Vec<Vec<usize>> = (0..n).map(|i| vec![i]).collect();
            assert_eq!(ordered(linked(start.clone(), like)), ordered(plain(start, like)), "seed {seed}");
        }
    }
    #[test]
    fn thousands_of_tracks_are_grouped_in_seconds() {
        // a season of a series: 6,000 tracks of 40 people, some of them in the picture together
        let t: Vec<FaceTrack> = (0..6000)
            .map(|k| {
                let (person, slot) = (k % 40, k / 40);
                track(
                    k as u32,
                    (slot / 4) as u64,
                    ((slot % 4) as i64 * 100 + (person % 2) as i64 * 10, (slot % 4) as i64 * 100 + 50),
                    print(person, k),
                )
            })
            .collect();
        let at = std::time::Instant::now();
        let g = group(&t, &Known::default());
        let took = at.elapsed();
        let wrong = (0..6000).filter(|k| g[*k] != g[k % 40]).count();
        assert!(wrong < 30, "{wrong} of 6000 tracks are with somebody else");
        assert!(took.as_secs() < 60, "{took:?}");
        println!("6000 tracks: {took:?}");
    }
    #[test]
    fn one_person_alone_stays_one_person() {
        // nothing to tell apart: the collection must not be split by noise
        let t: Vec<FaceTrack> = (0..6)
            .map(|k| {
                track(
                    k,
                    k as u64,
                    (0, 50),
                    (0..64).map(|i| 1.0 + 0.3 * (i as f32 * 0.7).sin() + 0.02 * ((i as u32 * 7 + k) as f32).sin()).collect(),
                )
            })
            .collect();
        assert!(group(&t, &Known::default()).iter().all(|p| *p == 0));
        assert!(group(&[], &Known::default()).is_empty());
        // no descriptor, no opinion
        let t = vec![track(1, 1, (0, 1), vec![]), track(2, 2, (0, 1), vec![])];
        assert_eq!(group(&t, &Known::default()), vec![0, 1]);
    }
}
