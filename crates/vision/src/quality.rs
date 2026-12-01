//! How good a picture is: sharpness, exposure, shake, eyes; and which frames show a shot best.
use crate::camera::CameraPath;
use crate::faces::FaceTrack;
use crate::frames::*;
use crate::geom::*;
use crate::image::Gray;
use crate::path::{gaussian, running_median};
use crate::stats::StatsBuilder;
use crate::{apple, search};
use pn_base::*;
use pn_color::ColorSpace;
use pn_media::VideoSource;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sharpness {
    /// 0 blurred .. 1 crisp, of the sharpest textured parts: a soft background does not make a picture soft.
    pub score: f32,
    /// 0..1: how much more the picture is blurred along one direction than across it.
    pub motion_blur: f32,
    /// Share of the picture with enough texture to judge.
    pub evidence: f32,
}
/// Energy of the steps between neighbours along one axis, before and after a strong blur along it, per pixel. A crisp picture loses most of its energy
/// to the blur, a soft one keeps it (after Crete et al. 2007, in energies so that noise can be subtracted).
fn step_energy(v: &[f32], w: usize, h: usize, horizontal: bool) -> (f32, f32) {
    let (n, m) = if horizontal { (w, h) } else { (h, w) };
    let at = |line: usize, i: usize| if horizontal { v[line * w + i] } else { v[i * w + line] };
    let (mut before, mut after) = (0.0f32, 0.0f32);
    let mut row = vec![0.0f32; n];
    for line in 0..m {
        for (i, r) in row.iter_mut().enumerate() {
            *r = if i == 0 || i + 1 == n { at(line, i) } else { 0.25 * at(line, i - 1) + 0.5 * at(line, i) + 0.25 * at(line, i + 1) };
        }
        for i in 5..n.saturating_sub(4) {
            before += (row[i] - row[i - 1]).powi(2);
            after += ((row[i + 4] - row[i - 5]) / 9.0).powi(2);
        }
    }
    let count = (m * n.saturating_sub(9)).max(1) as f32;
    (before / count, after / count)
}
/// Standard deviation of the noise in a block (Immerkaer 1996).
fn noise(v: &[f32], w: usize, h: usize) -> f32 {
    let mut s = 0.0f32;
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let p = |dx: usize, dy: usize| v[(y + dy - 1) * w + x + dx - 1];
            s += (p(0, 0) - 2.0 * p(1, 0) + p(2, 0) - 2.0 * p(0, 1) + 4.0 * p(1, 1) - 2.0 * p(2, 1) + p(0, 2) - 2.0 * p(1, 2) + p(2, 2))
                .abs();
        }
    }
    s * 1.2533 / (6.0 * ((w - 2) * (h - 2)) as f32)
}
/// Sharpness of a luma picture, or of a part of it.
pub fn sharpness(g: &Gray, part: Option<&Box2>) -> Sharpness {
    let b = part.map(|b| b.clamped()).unwrap_or(Box2::FULL);
    let (x0, y0) = ((b.x * g.w as f32) as usize, (b.y * g.h as f32) as usize);
    let (x1, y1) = (((b.r() * g.w as f32).ceil() as usize).min(g.w), ((b.b() * g.h as f32).ceil() as usize).min(g.h));
    let (w, h) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
    let side = ((w as f32 * h as f32 / 84.0).sqrt() as usize).clamp(24, 160);
    if w < 24 || h < 24 {
        return Sharpness::default();
    }
    let (cols, rows) = ((w / side).max(1), (h / side).max(1));
    let (tw, th) = (w / cols, h / rows);
    let blocks: Vec<Vec<f32>> = (0..rows * cols)
        .map(|k| {
            (0..th).flat_map(|y| g.row(y0 + k / cols * th + y)[x0 + k % cols * tw..][..tw].iter().map(|p| *p as f32 / 65535.0)).collect()
        })
        .collect();
    // the flattest blocks tell how much is noise
    let mut floor: Vec<f32> = blocks.iter().map(|b| noise(b, tw, th)).collect();
    let i = floor.len() / 8;
    let n2 = floor.select_nth_unstable_by(i, f32::total_cmp).1.powi(2);
    // white noise of variance n2 leaves 0.25 n2 in the steps and about 0.0093 n2 in the blurred ones
    let judge = |b: &[f32], horizontal: bool| {
        let (before, after) = step_energy(b, tw, th, horizontal);
        let (before, after) = ((before - 0.25 * n2).max(0.0), (after - 0.0093 * n2).max(0.0));
        ((after / before.max(1e-12)).sqrt().min(1.0), before)
    };
    // (softness of the softer axis, along x, along y)
    let mut tiles: Vec<(f32, f32, f32)> = vec![];
    for b in &blocks {
        let ((a, ea), (c, ec)) = (judge(b, true), judge(b, false));
        // texture of a flat wall is noise
        if ea.max(ec) > (0.0022f32).powi(2).max(0.35 * n2) {
            tiles.push((a.max(c), a, c));
        }
    }
    if tiles.is_empty() {
        return Sharpness::default();
    }
    let evidence = tiles.len() as f32 / blocks.len() as f32;
    tiles.sort_by(|a, b| a.0.total_cmp(&b.0));
    let top = &tiles[..tiles.len().div_ceil(4)];
    let soft = top.iter().map(|t| t.0).sum::<f32>() / top.len() as f32;
    let (ha, va) =
        (tiles.iter().map(|t| t.1).sum::<f32>() / tiles.len() as f32, tiles.iter().map(|t| t.2).sum::<f32>() / tiles.len() as f32);
    Sharpness { score: ((SOFT - soft) / (SOFT - CRISP)).clamp(0.0, 1.0), motion_blur: ((ha - va).abs() / 0.3).clamp(0.0, 1.0), evidence }
}
/// Share of the step amplitude that survives the blur: a picture with the 1/f spectrum of natural scenes down to the pixel, and one out of focus.
const CRISP: f32 = 0.50;
const SOFT: f32 = 0.90;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Flaw {
    Blurred,
    MotionBlurred,
    Underexposed,
    Overexposed,
    Shaky,
    EyesClosed,
    Empty,
}
/// Numbers of one frame.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FrameQuality {
    pub frame: i64,
    pub sharpness: Sharpness,
    /// Sharpness of the largest face, when there is one.
    pub face_sharpness: Option<f32>,
    /// Median tone in stops around middle grey, and shares of clipped pixels.
    pub tone: f32,
    pub clipped_high: f32,
    pub clipped_low: f32,
    /// 0..1
    pub exposure: f32,
    /// Least open pair of eyes among the faces that matter.
    pub eyes: Option<f32>,
    /// Vision's overall judgement, -1..1.
    pub aesthetics: Option<f32>,
    /// Descriptor for choosing frames that differ (empty when not asked for).
    pub print: Vec<f32>,
}
impl FrameQuality {
    /// 0..1, all things considered. `shake`: 0 calm .. 1 unusable.
    pub fn total(&self, shake: f32) -> f32 {
        let sharp = self.face_sharpness.map(|f| 0.65 * f + 0.35 * self.sharpness.score).unwrap_or(self.sharpness.score);
        let eyes = self.eyes.map(|e| ((e - 0.25) / 0.4).clamp(0.0, 1.0)).unwrap_or(1.0);
        let taste = self.aesthetics.map(|a| ((a + 0.6) / 1.4).clamp(0.0, 1.0)).unwrap_or(0.6);
        (0.40 * sharp + 0.25 * self.exposure + 0.20 * taste + 0.15 * (1.0 - self.sharpness.motion_blur))
            * (0.35 + 0.65 * eyes)
            * (1.0 - 0.5 * shake)
    }
    pub fn flaws(&self) -> Vec<Flaw> {
        let mut v = vec![];
        if self.sharpness.evidence < 0.03 && self.face_sharpness.is_none() {
            v.push(Flaw::Empty);
        } else if self.face_sharpness.unwrap_or(self.sharpness.score) < 0.25 {
            v.push(if self.sharpness.motion_blur > 0.35 { Flaw::MotionBlurred } else { Flaw::Blurred });
        }
        if self.clipped_high > 0.10 || self.tone > 2.2 {
            v.push(Flaw::Overexposed);
        }
        if self.tone < -4.0 || self.clipped_low > 0.45 {
            v.push(Flaw::Underexposed);
        }
        if self.eyes.is_some_and(|e| e < 0.45) {
            v.push(Flaw::EyesClosed);
        }
        v
    }
}
fn exposure(tone: f32, high: f32, low: f32) -> f32 {
    // anything between two stops under and one stop over the middle is deliberate
    let off = (-2.2 - tone).max(tone - 1.0).max(0.0);
    ((1.0 - off / 3.0).clamp(0.0, 1.0) * (1.0 - high * 5.0).clamp(0.0, 1.0) * (1.0 - low * 1.2).clamp(0.1, 1.0)).clamp(0.0, 1.0)
}
#[derive(Copy, Clone, Debug)]
pub struct QualityOptions {
    /// Every n-th frame.
    pub step: u32,
    /// Also ask Vision for faces and eyes, for an overall judgement, and for descriptors.
    pub faces: bool,
    pub aesthetics: bool,
    pub prints: bool,
}
impl Default for QualityOptions {
    fn default() -> Self {
        QualityOptions { step: 10, faces: true, aesthetics: true, prints: true }
    }
}
/// Quality of sampled frames of `from..=to`. `space`: color space of the footage.
pub fn analyze(
    src: &Arc<dyn VideoSource>,
    from: i64,
    to: i64,
    space: ColorSpace,
    o: &QualityOptions,
    ctl: &Ctl,
) -> Result<Vec<FrameQuality>> {
    let picture = (o.faces || o.aesthetics || o.prints).then_some((1280, View::Display(space)));
    let want = Want { luma: Some((1280, 1)), picture, pixels: Some((256, View::Code)) };
    let mut out = vec![];
    read(src, Order::new(from, to).every(o.step), &want, ctl, |f| {
        out.push(judge(
            f.index,
            &f.luma.context("no luma picture")?.levels[0],
            &f.pixels.context("no pixels")?,
            f.picture.as_ref(),
            space,
            o,
        )?);
        Ok(true)
    })?;
    Ok(out)
}
/// Quality of one frame: luma about 1280 pixels wide, a small picture in code values of `space`, and a display view for Vision.
pub fn judge(frame: i64, g: &Gray, px: &Pixels, p: Option<&Picture>, space: ColorSpace, o: &QualityOptions) -> Result<FrameQuality> {
    let mut b = StatsBuilder::new(space);
    b.add(px, &[]);
    let s = b.finish();
    let mut q = FrameQuality {
        frame,
        sharpness: sharpness(g, None),
        tone: s.tone[5],
        clipped_high: s.clipped_high,
        clipped_low: s.clipped_low,
        ..Default::default()
    };
    q.exposure = exposure(q.tone, q.clipped_high, q.clipped_low);
    if let Some(p) = p {
        if o.faces {
            let f = apple::faces(p, true, false)?;
            let largest = f.iter().map(|f| f.bounds.h).fold(0.0, f32::max);
            // background faces do not count
            let main: Vec<&apple::Face> = f.iter().filter(|f| f.bounds.h > largest * 0.5 && f.bounds.h > 0.04).collect();
            q.eyes = main.iter().filter_map(|f| crate::faces::eye_openness(p, f)).reduce(f32::min);
            q.face_sharpness = main
                .iter()
                .max_by(|a, b| a.bounds.h.total_cmp(&b.bounds.h))
                .map(|f| sharpness(g, Some(&f.bounds.scaled(1.1))))
                .filter(|s| s.evidence > 0.0)
                .map(|s| s.score);
        }
        if o.aesthetics {
            q.aesthetics = Some(apple::aesthetics(p)?.0);
        }
        if o.prints {
            q.print = search::describe(0, frame, p, false)?.print;
        }
    }
    Ok(q)
}

// ------------------------------------------------------------------ shake
/// Shake of every frame: what is left of the frame-to-frame motion after removing everything slower than about half a second; RMS over the picture
/// in pixels of a 1080-line picture, averaged over half a second.
pub fn shake(path: &CameraPath, fps: f64) -> Vec<f32> {
    let n = path.len();
    let mut out = vec![0.0; n];
    let k = gaussian((fps * 0.25).max(1.0));
    let r = k.len() / 2;
    for (a, b) in path.shots() {
        let v: Vec<[f64; 4]> = (a..b)
            .map(|i| {
                if i == a {
                    return [0.0; 4];
                }
                let p = Pose::from_matrix(&path.motion[i].m, [0.0; 2]).unwrap_or_default();
                [p.pos[0], p.pos[1], p.scale.ln() * 0.5, p.rotation * 0.5]
            })
            .collect();
        let m = v.len();
        // the slow part follows sudden starts and stops exactly: those are intended, not shake
        let w = (fps * 0.25).round().max(2.0) as usize;
        let slow: Vec<Vec<f64>> = (0..4).map(|c| running_median(&v[1.min(m - 1)..].iter().map(|x| x[c]).collect::<Vec<_>>(), w)).collect();
        let rest: Vec<f64> =
            (0..m).map(|i| if i == 0 { 0.0 } else { (0..4).map(|c| (v[i][c] - slow[c][i - 1]).powi(2)).sum::<f64>() }).collect();
        for i in 0..m {
            let (mut s, mut n) = (0.0, 0.0);
            for (j, c) in k.iter().enumerate() {
                let q = i as i64 + j as i64 - r as i64;
                // the first frame of a shot has no motion of its own
                if q >= 1 && q < m as i64 {
                    s += c * rest[q as usize];
                    n += c;
                }
            }
            out[a + i] = if n > 0.0 { ((s / n).sqrt() * 1080.0) as f32 } else { 0.0 };
        }
    }
    out
}
/// Shake in pixels of a 1080-line picture -> 0 calm .. 1 unusable.
pub fn shake_penalty(px: f32) -> f32 {
    ((px - 0.8) / 9.0).clamp(0.0, 1.0)
}

// ------------------------------------------------------------------ shots and best frames
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ShotQuality {
    pub first: i64,
    pub last: i64,
    /// Medians over the sampled frames.
    pub sharpness: f32,
    pub exposure: f32,
    /// Pixels of a 1080-line picture.
    pub shake: f32,
    /// Share of the face samples with closed eyes.
    pub eyes_closed: f32,
    /// 0..1: worth keeping.
    pub keeper: f32,
    /// Flaws of more than half of the frames.
    pub flaws: Vec<Flaw>,
    pub best_frame: i64,
}
fn median(mut v: Vec<f32>) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let m = v.len() / 2;
    *v.select_nth_unstable_by(m, f32::total_cmp).1
}
/// Quality of each shot. `shots`: first and last frame; `shake`: per frame of `path` or empty.
pub fn shots(frames: &[FrameQuality], shots: &[(i64, i64)], shake: Option<(&CameraPath, &[f32])>, faces: &[FaceTrack]) -> Vec<ShotQuality> {
    let shake = shake.filter(|(_, v)| !v.is_empty());
    let jolt =
        |f: i64| shake.map(|(p, v)| v.get((f - p.first).clamp(0, v.len() as i64 - 1) as usize).copied().unwrap_or(0.0)).unwrap_or(0.0);
    shots
        .iter()
        .map(|(first, last)| {
            let v: Vec<&FrameQuality> = frames.iter().filter(|q| q.frame >= *first && q.frame <= *last).collect();
            let mut s = ShotQuality { first: *first, last: *last, best_frame: (*first + *last) / 2, ..Default::default() };
            if v.is_empty() {
                return s;
            }
            let n = v.len() as f32;
            s.sharpness = median(v.iter().map(|q| q.face_sharpness.unwrap_or(q.sharpness.score)).collect());
            s.exposure = median(v.iter().map(|q| q.exposure).collect());
            s.shake = median((*first..=*last).step_by(((last - first) / 64 + 1) as usize).map(jolt).collect());
            let eyes: Vec<f32> = faces
                .iter()
                .flat_map(|t| &t.samples)
                .filter(|x| x.frame >= *first && x.frame <= *last)
                .filter_map(|x| x.eyes)
                .chain(v.iter().filter(|_| faces.is_empty()).filter_map(|q| q.eyes))
                .collect();
            s.eyes_closed = eyes.iter().filter(|e| **e < 0.45).count() as f32 / eyes.len().max(1) as f32;
            let mut all: Vec<Flaw> = v.iter().flat_map(|q| q.flaws()).collect();
            all.sort_unstable();
            let mut kinds = all.clone();
            kinds.dedup();
            s.flaws = kinds.into_iter().filter(|f| all.iter().filter(|g| *g == f).count() as f32 > n * 0.5).collect();
            if shake_penalty(s.shake) > 0.35 {
                s.flaws.push(Flaw::Shaky);
            }
            s.keeper = median(v.iter().map(|q| q.total(shake_penalty(jolt(q.frame)))).collect()) * (1.0 - 0.4 * s.eyes_closed);
            s.best_frame = best_frames(&v.into_iter().cloned().collect::<Vec<_>>(), 1, 0, jolt).first().copied().unwrap_or(s.best_frame);
            s
        })
        .collect()
}
/// The `n` best frames, at least `gap` frames apart and, when descriptors are there, showing different things. Frames next to the ends of the list are
/// avoided (transitions, camera being started). `shake`: pixels of a 1080-line picture at a frame.
pub fn best_frames(frames: &[FrameQuality], n: usize, gap: i64, shake: impl Fn(i64) -> f32) -> Vec<i64> {
    let mut v: Vec<(f32, usize)> = frames
        .iter()
        .enumerate()
        .map(|(i, q)| {
            let edge = if frames.len() >= 5 && (i == 0 || i + 1 == frames.len()) { 0.75 } else { 1.0 };
            (q.total(shake_penalty(shake(q.frame))) * edge, i)
        })
        .collect();
    v.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let alike = |a: &FrameQuality, b: &FrameQuality| {
        a.print.len() == b.print.len() && !a.print.is_empty() && a.print.iter().zip(&b.print).map(|(x, y)| x * y).sum::<f32>() > 0.94
    };
    let mut out: Vec<usize> = vec![];
    // first different things, then whatever is far enough apart
    for strict in [true, false] {
        for (_, i) in &v {
            if out.len() >= n {
                break;
            }
            let q = &frames[*i];
            if !out.contains(i) && out.iter().all(|j| (frames[*j].frame - q.frame).abs() >= gap && !(strict && alike(&frames[*j], q))) {
                out.push(*i);
            }
        }
    }
    out.into_iter().map(|i| frames[i].frame).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{Model, Motion};
    use crate::synth::{Layer, Scene, Texture};
    fn blurred(g: &Gray, sx: f64, sy: f64) -> Gray {
        let pass = |g: &Gray, s: f64, horizontal: bool| {
            if s <= 0.0 {
                return g.clone();
            }
            let k = gaussian(s);
            let r = k.len() as i64 / 2;
            Gray::from_fn(g.w, g.h, |x, y| {
                k.iter()
                    .enumerate()
                    .map(|(i, w)| {
                        let d = i as i64 - r;
                        let (x, y) = (x as i64, y as i64);
                        w * if horizontal { g.at(x + d, y) } else { g.at(x, y + d) } as f64
                    })
                    .sum()
            })
        };
        pass(&pass(g, sx, true), sy, false)
    }
    #[test]
    fn sharpness_falls_with_blur_and_ignores_noise_and_background() {
        let tex = Texture::new(81);
        let s = Scene::new(640, 360, vec![Layer::new(&tex, |_| Mat3::ID)]);
        let g = s.frame(0.0);
        let v: Vec<f32> = [0.0, 1.0, 2.0, 4.0, 8.0].iter().map(|b| sharpness(&blurred(&g, *b, *b), None).score).collect();
        assert!(v.windows(2).all(|w| w[0] >= w[1]) && v[0] > 0.5 && v[2] < 0.35 && v[3] < 0.1, "{v:?}");
        // noise on a blurred picture is not sharpness
        let noisy = Scene::new(640, 360, vec![Layer::new(&tex, |_| Mat3::ID)]).noise(0.006);
        let soft = {
            let b = blurred(&g, 4.0, 4.0);
            let n = noisy.frame(0.0);
            Gray::new(
                640,
                360,
                b.px.iter().zip(&n.px).zip(&g.px).map(|((b, n), g)| (*b as i64 + *n as i64 - *g as i64).clamp(0, 65535) as u16).collect(),
            )
        };
        assert!(sharpness(&soft, None).score < 0.15, "{:?}", sharpness(&soft, None));
        assert!(
            (sharpness(&noisy.frame(0.0), None).score - v[0]).abs() < 0.08,
            "noise on a crisp picture: {:?}",
            sharpness(&noisy.frame(0.0), None)
        );
        // a sharp subject in front of a soft background is sharp
        let b = blurred(&g, 8.0, 8.0);
        let mixed = Gray::from_fn(640, 360, |x, y| {
            if (200.0..440.0).contains(&x) && (90.0..270.0).contains(&y) {
                g.at(x as i64, y as i64) as f64
            } else {
                b.at(x as i64, y as i64) as f64
            }
        });
        assert!(sharpness(&mixed, None).score > 0.45, "{:?}", sharpness(&mixed, None));
        assert!(sharpness(&mixed, Some(&Box2::new(0.0, 0.0, 0.25, 0.3))).score < 0.2);
        // direction
        let m = sharpness(&blurred(&g, 6.0, 0.0), None);
        assert!(m.motion_blur > 0.4 && sharpness(&g, None).motion_blur < 0.15, "{m:?}");
        assert_eq!(sharpness(&Gray::from_fn(200, 200, |_, _| 0.5), None).evidence, 0.0);
    }
    fn q(frame: i64, sharp: f32, exposure: f32, eyes: Option<f32>) -> FrameQuality {
        FrameQuality {
            frame,
            sharpness: Sharpness { score: sharp, motion_blur: 0.0, evidence: 0.8 },
            exposure,
            eyes,
            tone: -1.0,
            aesthetics: Some(0.3),
            ..Default::default()
        }
    }
    #[test]
    fn best_frames_avoid_flaws_and_repeat_themselves_not() {
        let mut v: Vec<FrameQuality> = (0..20).map(|i| q(i * 10, 0.5, 0.9, Some(0.9))).collect();
        v[4].sharpness.score = 0.95;
        v[5].sharpness.score = 0.97;
        v[5].eyes = Some(0.2);
        v[12].sharpness.score = 0.9;
        v[13].sharpness.score = 0.89;
        v[0].sharpness.score = 1.0;
        let f = best_frames(&v, 3, 25, |_| 0.0);
        assert_eq!(f[..2], [40, 120], "{f:?}");
        assert!(!f.contains(&50) && f.len() == 3);
        // the same picture is not chosen twice while something else is there
        v[4].print = vec![1.0, 0.0];
        v[12].print = vec![0.999, 0.04];
        v[8].print = vec![0.0, 1.0];
        assert_eq!(best_frames(&v[..14], 2, 25, |_| 0.0)[0], 40);
        assert_ne!(best_frames(&v[..14], 2, 25, |_| 0.0)[1], 120);
        // a frame in a jolt loses
        assert_ne!(best_frames(&v, 1, 0, |f| if f == 40 { 12.0 } else { 0.0 })[0], 40);
    }
    #[test]
    fn shots_without_a_measured_camera_have_no_shake() {
        let v: Vec<FrameQuality> = (0..4).map(|i| q(i, 0.7, 0.9, None)).collect();
        let p = CameraPath { first: 0, aspect: 1.5, model: Default::default(), readout: 0.0, motion: vec![] };
        assert_eq!(shots(&v, &[(0, 3)], Some((&p, &[])), &[])[0].shake, 0.0);
    }
    #[test]
    fn seeded_defects_are_reported() {
        let mut v: Vec<FrameQuality> = (0..10).map(|i| q(i, 0.7, 0.9, None)).collect();
        v.extend((10..20).map(|i| q(i, 0.1, 0.9, None)));
        v.extend((20..30).map(|i| FrameQuality {
            tone: 3.0,
            clipped_high: 0.4,
            exposure: exposure(3.0, 0.4, 0.0),
            ..q(i, 0.7, 0.0, None)
        }));
        v.extend((30..40).map(|i| FrameQuality { tone: -5.0, exposure: exposure(-5.0, 0.0, 0.1), ..q(i, 0.7, 0.0, None) }));
        v.extend((40..50).map(|i| q(i, 0.7, 0.9, Some(0.1))));
        let s = shots(&v, &[(0, 9), (10, 19), (20, 29), (30, 39), (40, 49)], None, &[]);
        assert_eq!(
            s.iter().map(|s| s.flaws.clone()).collect::<Vec<_>>(),
            vec![vec![], vec![Flaw::Blurred], vec![Flaw::Overexposed], vec![Flaw::Underexposed], vec![Flaw::EyesClosed]]
        );
        assert!(s[1..].iter().all(|x| x.keeper < s[0].keeper * 0.8), "{:?}", s.iter().map(|s| s.keeper).collect::<Vec<_>>());
        assert!((s[4].eyes_closed - 1.0).abs() < 1e-6 && (0..=9).contains(&s[0].best_frame));
    }
    #[test]
    fn shake_is_measured_in_pixels_and_smooth_moves_are_calm() {
        let path = |f: &dyn Fn(f64) -> P2| CameraPath {
            first: 0,
            aspect: 16.0 / 9.0,
            model: Model::Similarity,
            readout: 0.0,
            motion: (0..120)
                .map(|i| {
                    let (a, b) = (f(i as f64 - 1.0), f(i as f64));
                    Motion {
                        m: if i == 0 { Mat3::ID } else { translation([b[0] - a[0], b[1] - a[1]]) },
                        confidence: 1.0,
                        cut: false,
                        sigma: 0.0,
                        depth: None,
                    }
                })
                .collect(),
        };
        let still = shake(&path(&|_| [0.0; 2]), 30.0);
        let pan = shake(&path(&|t| [0.01 * t, 0.0]), 30.0);
        let (x, y) = (crate::synth::shake(5, 0.1, 0.3), crate::synth::shake(6, 0.1, 0.3));
        let hand = shake(&path(&|t| [0.01 * t + 0.004 * x(t), 0.004 * y(t)]), 30.0);
        assert!(still.iter().all(|v| *v < 1e-3) && pan[10..110].iter().all(|v| *v < 0.05), "{:?}", &pan[10..14]);
        let m = median(hand[10..110].to_vec());
        assert!((2.0..12.0).contains(&m) && shake_penalty(m) > 0.1 && shake_penalty(0.5) == 0.0, "{m}");
    }
}
