//! Tracking results: a plane followed through frames, and what it drives.
pub use crate::fit::Dof;
use crate::fit::{FitOptions, Pair, fit};
use crate::geom::*;
use crate::keys::{fit_keys, linear};
pub use crate::register::{PointState, Status, TrackPoint};
use pn_base::*;
use pn_model::schemas::{self, wp};
use pn_model::{Keyframe, Window, eval_keys};
use serde::{Deserialize, Serialize};

/// One frame of a plane track.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlaneSample {
    pub frame: i64,
    /// Reference frame -> this frame, normalized coordinates, row major.
    pub matrix: [f64; 9],
    pub status: Status,
    /// 0..1
    pub confidence: f32,
    /// Features that agree, and features that should be visible.
    pub inliers: u32,
    pub visible: u32,
    /// Residual of the agreeing features in thousandths of the picture height.
    pub residual: f32,
}
/// A region of the picture followed through a frame range.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlaneTrack {
    pub reference: i64,
    /// Width / height of the upright picture.
    pub aspect: f64,
    /// Point the pose refers to (normalized), and the typical radius of the region in picture heights.
    pub center: P2,
    pub radius: f64,
    pub dof: Dof,
    /// Ascending.
    pub samples: Vec<PlaneSample>,
}
/// Keyframes of the tracking parameters of a grading window.
#[derive(Clone, Debug, Default)]
pub struct WindowKeys {
    pub pos: Vec<Keyframe>,
    pub scale: Vec<Keyframe>,
    pub rotation: Vec<Keyframe>,
    /// Perspective: empty where none was measured and the window had none.
    pub shear: Vec<Keyframe>,
    pub persp: Vec<Keyframe>,
    /// Largest distance between the keyed and the tracked rim of the region, picture heights.
    pub error: f64,
}
/// Tracking state of a window before the track: the result is relative to what was seen at the reference frame.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct WindowBase {
    pub pos: P2,
    pub scale: f64,
    /// Degrees.
    pub rotation: f64,
    /// What it turns about and how it is tilted there. None: not at all, and it does not become so.
    pub tilt: Option<Tracked>,
}
impl Default for WindowBase {
    fn default() -> Self {
        WindowBase { pos: [0.0; 2], scale: 1.0, rotation: 0.0, tilt: None }
    }
}
impl WindowBase {
    pub fn of(w: &Window, t: Time) -> WindowBase {
        let (s, p) = (schemas::window(), &w.params);
        let q = p.v2(s, wp::TRACK_POS, t);
        WindowBase {
            pos: [q.x as f64, q.y as f64],
            scale: p.f(s, wp::TRACK_SCALE, t) as f64,
            rotation: p.f(s, wp::TRACK_ROTATION, t) as f64,
            tilt: None,
        }
    }
    /// With the tilt of the window, and room for that of the track.
    pub fn tilted(w: &Window, t: Time, aspect: f64) -> WindowBase {
        WindowBase { tilt: Some(Tracked::of(w, t, aspect)), ..WindowBase::of(w, t) }
    }
}
impl PlaneTrack {
    pub fn at(&self, frame: i64) -> Option<&PlaneSample> {
        self.samples.binary_search_by_key(&frame, |s| s.frame).ok().map(|i| &self.samples[i])
    }
    fn square(&self) -> Mat3 {
        scaling(self.aspect, 1.0)
    }
    /// Motion in units of the picture height.
    fn square_matrix(&self, s: &PlaneSample) -> Mat3 {
        normalized(&self.square().mul(&Mat3(s.matrix)).mul(&scaling(1.0 / self.aspect, 1.0)))
    }
    fn square_center(&self) -> P2 {
        [self.center[0] * self.aspect, self.center[1]]
    }
    /// Position, scale, rotation, shear and perspective; lengths in picture heights.
    pub fn pose(&self, s: &PlaneSample) -> Pose {
        Pose::from_matrix(&self.square_matrix(s), self.square_center()).unwrap_or_default()
    }
    /// Adds a frame at either end. Frames already present are replaced.
    pub fn push(&mut self, s: PlaneSample) {
        match self.samples.binary_search_by_key(&s.frame, |x| x.frame) {
            Ok(i) => self.samples[i] = s,
            Err(i) => self.samples.insert(i, s),
        }
    }
    /// Frame ranges (inclusive) whose result should be checked by eye.
    pub fn unreliable(&self, min_confidence: f32) -> Vec<(i64, i64)> {
        let mut out: Vec<(i64, i64)> = vec![];
        for s in self.samples.iter().filter(|s| s.status == Status::Lost || s.confidence < min_confidence) {
            match out.last_mut() {
                Some(l) if l.1 + 1 == s.frame => l.1 = s.frame,
                _ => out.push((s.frame, s.frame)),
            }
        }
        out
    }
    /// Replaces lost frames between two found ones by a smooth motion that joins them. Lost frames at the ends keep the last known motion.
    pub fn fill_gaps(&mut self) {
        let c = self.square_center();
        let poses: Vec<Pose> = self.samples.iter().map(|s| self.pose(s)).collect();
        let found: Vec<usize> = (0..self.samples.len()).filter(|i| self.samples[*i].status != Status::Lost).collect();
        if found.is_empty() {
            return;
        }
        let vec = |p: &Pose| [p.pos[0], p.pos[1], p.scale.ln(), p.rotation, p.shear[0], p.shear[1], p.persp[0], p.persp[1]];
        let back = |v: [f64; 8]| Pose { pos: [v[0], v[1]], scale: v[2].exp(), rotation: v[3], shear: [v[4], v[5]], persp: [v[6], v[7]] };
        let set =
            |s: &mut PlaneSample, p: &Pose, a: f64| s.matrix = normalized(&scaling(1.0 / a, 1.0).mul(&p.matrix(c)).mul(&scaling(a, 1.0))).0;
        let aspect = self.aspect;
        for w in found.windows(2).filter(|w| w[1] > w[0] + 1) {
            let (a, b) = (w[0], w[1]);
            let (pa, pb) = (vec(&poses[a]), vec(&poses[b]));
            // speed on either side, when the neighbours are known
            let side = |i: usize, j: usize| -> Option<[f64; 8]> {
                (found.contains(&i) && found.contains(&j)).then(|| std::array::from_fn(|k| vec(&poses[j])[k] - vec(&poses[i])[k]))
            };
            let n = (b - a) as f64;
            let mean: [f64; 8] = std::array::from_fn(|k| (pb[k] - pa[k]) / n);
            let (va, vb) = (a.checked_sub(1).and_then(|i| side(i, a)).unwrap_or(mean), side(b, b + 1).unwrap_or(mean));
            for i in a + 1..b {
                let t = (i - a) as f64 / n;
                let (h0, h1, h2, h3) =
                    (2.0 * t * t * t - 3.0 * t * t + 1.0, t * t * t - 2.0 * t * t + t, -2.0 * t * t * t + 3.0 * t * t, t * t * t - t * t);
                let v: [f64; 8] = std::array::from_fn(|k| h0 * pa[k] + h1 * n * va[k] + h2 * pb[k] + h3 * n * vb[k]);
                set(&mut self.samples[i], &back(v), aspect);
            }
        }
        let (first, last) = (found[0], *found.last().unwrap());
        let (head, tail) = (self.samples[first].matrix, self.samples[last].matrix);
        self.samples[..first].iter_mut().for_each(|s| s.matrix = head);
        self.samples[last + 1..].iter_mut().for_each(|s| s.matrix = tail);
    }
    /// Keyframes for `track_pos`, `track_scale` and `track_rotation` of a grading window. `at`: (key time, source frame) pairs the clip shows
    /// (`keys::clip_frames`); frames outside the track are skipped. Between keys the rim of the region stays within `tolerance` picture heights
    /// of the tracked motion (2e-4 is about 0.2 px at 1080p); the bound always holds. Shear and perspective are written with `WindowBase::tilted`
    /// only. Both components of `track_pos` share one timing per key, so between two keys a window moves on a straight line: a fast, strongly
    /// curved path needs a key every frame or two, straight and eased moves need a handful.
    pub fn window_keys(&self, at: &[(Time, i64)], base: WindowBase, tolerance: f64) -> WindowKeys {
        if let Some(b) = base.tilt {
            return self.tilted_keys(at, &b, tolerance);
        }
        let mut last = f64::NAN;
        let rows: Vec<(Time, [f64; 4])> = at
            .iter()
            .filter_map(|(t, f)| {
                let p = self.pose(self.at(*f)?);
                // continuous angle: a key at 179 degrees and one at -179 must not turn the long way round
                let mut a = p.rotation;
                if last.is_finite() {
                    a += ((last - a) / std::f64::consts::TAU).round() * std::f64::consts::TAU;
                }
                last = a;
                Some((
                    *t,
                    [base.pos[0] + p.pos[0] / self.aspect, base.pos[1] + p.pos[1], base.scale * p.scale, base.rotation + a.to_degrees()],
                ))
            })
            .collect();
        if rows.is_empty() {
            return WindowKeys::default();
        }
        let (times, values): (Vec<Time>, Vec<[f64; 4]>) = rows.into_iter().unzip();
        let r = self.radius.max(1e-3);
        let unit = base.scale.max(1e-6);
        // half of the budget for the position, a quarter each for size and angle; tightened until the sum holds
        let mut k = 1.0;
        loop {
            let e = tolerance * k;
            let out = WindowKeys {
                pos: fit_keys(&times, &values.iter().map(|v| [v[0], v[1]]).collect::<Vec<_>>(), [e * 0.5 / self.aspect, e * 0.5]),
                scale: fit_keys(&times, &values.iter().map(|v| [v[2]]).collect::<Vec<_>>(), [e * 0.25 / r * unit]),
                rotation: fit_keys(&times, &values.iter().map(|v| [v[3]]).collect::<Vec<_>>(), [(e * 0.25 / r).to_degrees()]),
                ..Default::default()
            };
            // measured with the evaluation the renderer uses, so the bound is the one that is seen
            let error = times
                .iter()
                .zip(&values)
                .map(|(t, v)| {
                    let (p, s, a) = (
                        eval_keys(&out.pos, *t, false),
                        eval_keys(&out.scale, *t, false)[0] as f64,
                        eval_keys(&out.rotation, *t, false)[0] as f64,
                    );
                    let d = ((p[0] as f64 - v[0]) * self.aspect).hypot(p[1] as f64 - v[1]);
                    d + ((s - v[2]).abs() / unit * r).hypot((a - v[3]).abs().to_radians() * r * v[2] / unit)
                })
                .fold(0.0, f64::max);
            if error <= tolerance {
                return WindowKeys { error, ..out };
            }
            if k < 0.05 {
                // a tolerance below what keys can hold: one on every frame
                let each = |f: fn(&[f64; 4]) -> Vec<f64>| times.iter().zip(&values).map(|(t, v)| linear(*t, &f(v))).collect::<Vec<_>>();
                return WindowKeys {
                    pos: each(|v| vec![v[0], v[1]]),
                    scale: each(|v| vec![v[2]]),
                    rotation: each(|v| vec![v[3]]),
                    ..Default::default()
                };
            }
            k *= 0.7;
        }
    }
    /// The same with shear and perspective: the whole motion since the window was made, about the point it turns about.
    fn tilted_keys(&self, at: &[(Time, i64)], base: &Tracked, tolerance: f64) -> WindowKeys {
        let (c, before) = (base.center, base.matrix());
        let mut last = base.pose.rotation;
        let rows: Vec<(Time, Pose)> = at
            .iter()
            .filter_map(|(t, f)| {
                let mut p = Pose::from_matrix(&compose(&self.square_matrix(self.at(*f)?), &before), c)?;
                p.rotation += ((last - p.rotation) / std::f64::consts::TAU).round() * std::f64::consts::TAU;
                last = p.rotation;
                Some((*t, p))
            })
            .collect();
        if rows.is_empty() {
            return WindowKeys::default();
        }
        let (times, poses): (Vec<Time>, Vec<Pose>) = rows.into_iter().unzip();
        let r = self.radius.max(1e-3);
        // the rim as it was before the window moved at all
        let rim: Vec<P2> = (0..8).map(|i| i as f64 * std::f64::consts::FRAC_PI_4).map(|a| [c[0] + r * a.cos(), c[1] + r * a.sin()]).collect();
        let size = poses.iter().map(|p| p.scale).fold(0.0, f64::max).max(1e-6);
        let keys = |e: f64| WindowKeys {
            pos: fit_keys(&times, &poses.iter().map(|p| [p.pos[0] / self.aspect, p.pos[1]]).collect::<Vec<_>>(), [e * 0.4 / self.aspect, e * 0.4]),
            scale: fit_keys(&times, &poses.iter().map(|p| [p.scale]).collect::<Vec<_>>(), [e * 0.15 / r]),
            rotation: fit_keys(&times, &poses.iter().map(|p| [p.rotation.to_degrees()]).collect::<Vec<_>>(), [(e * 0.15 / (r * size)).to_degrees()]),
            shear: fit_keys(&times, &poses.iter().map(|p| p.shear).collect::<Vec<_>>(), [e * 0.15 / (r * size); 2]),
            persp: fit_keys(&times, &poses.iter().map(|p| p.persp).collect::<Vec<_>>(), [e * 0.15 / (r * r * size); 2]),
            error: 0.0,
        };
        let off = |out: &WindowKeys| {
            let mut worst = 0f64;
            for (t, p) in times.iter().zip(&poses) {
                let v = |k: &[Keyframe]| eval_keys(k, *t, false).map(|x| x as f64);
                let (a, s, o, h, q) = (v(&out.pos), v(&out.scale), v(&out.rotation), v(&out.shear), v(&out.persp));
                let seen = Pose { pos: [a[0] * self.aspect, a[1]], scale: s[0], rotation: o[0].to_radians(), shear: [h[0], h[1]], persp: [q[0], q[1]] };
                let (x, y) = (seen.matrix(c), p.matrix(c));
                worst = rim.iter().map(|p| dist(apply(&x, *p), apply(&y, *p))).fold(worst, f64::max)
            }
            worst
        };
        let mut k = 1.0;
        loop {
            let out = keys(tolerance * k);
            let error = off(&out);
            if error <= tolerance {
                return WindowKeys { error, ..out };
            }
            if k < 0.05 {
                // one on every frame
                let each = |f: &dyn Fn(&Pose) -> Vec<f64>| times.iter().zip(&poses).map(|(t, p)| linear(*t, &f(p))).collect::<Vec<_>>();
                let out = WindowKeys {
                    pos: each(&|p| vec![p.pos[0] / self.aspect, p.pos[1]]),
                    scale: each(&|p| vec![p.scale]),
                    rotation: each(&|p| vec![p.rotation.to_degrees()]),
                    shear: each(&|p| p.shear.to_vec()),
                    persp: each(&|p| p.persp.to_vec()),
                    error: 0.0,
                };
                return WindowKeys { error: off(&out), ..out };
            }
            k *= 0.7;
        }
    }
}
impl WindowKeys {
    /// Writes the keys of the enabled parts into the window; a part that never moves becomes a plain value.
    pub fn apply(&self, w: &mut Window, dof: Dof) -> Result<()> {
        let s = schemas::window();
        let mut put = |id: &str, keys: &[Keyframe]| -> Result<()> {
            match keys {
                [] => Ok(()),
                k if k.iter().all(|x| x.v == k[0].v) => {
                    w.params.reset(id);
                    w.params.set(s, id, k[0].v, None)
                }
                k => w.params.replace_keys(s, id, k.to_vec()),
            }
        };
        if dof.pan || dof.tilt {
            put("track_pos", &self.pos)?;
        }
        if dof.zoom {
            put("track_scale", &self.scale)?;
        }
        if dof.rotate {
            put("track_rotation", &self.rotation)?;
        }
        if dof.perspective {
            put("track_shear", &self.shear)?;
            put("track_persp", &self.persp)?;
        }
        Ok(())
    }
}

/// One point followed through frames.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PointTrack {
    pub reference: i64,
    pub aspect: f64,
    pub samples: Vec<PointSample>,
}
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PointSample {
    pub frame: i64,
    pub p: P2,
    pub status: Status,
    pub confidence: f32,
}
impl PointTrack {
    pub fn at(&self, frame: i64) -> Option<&PointSample> {
        self.samples.binary_search_by_key(&frame, |s| s.frame).ok().map(|i| &self.samples[i])
    }
    /// The motion of one point as that of a region of `radius` picture heights around it: position only.
    pub fn plane(&self, radius: f64) -> Option<PlaneTrack> {
        let c = self.at(self.reference)?.p;
        let mut t =
            PlaneTrack { reference: self.reference, aspect: self.aspect, center: c, radius, dof: Dof::TRANSLATION, samples: vec![] };
        for s in &self.samples {
            t.push(PlaneSample {
                frame: s.frame,
                matrix: translation([s.p[0] - c[0], s.p[1] - c[1]]).0,
                status: s.status,
                confidence: s.confidence,
                inliers: 1,
                visible: 1,
                residual: 0.0,
            });
        }
        Some(t)
    }
    /// One motion from several patterns that were followed over the same frames: that which has them all closest, pattern by pattern on its own where
    /// one is lost. One gives a position, two a size and an angle, four and more a perspective, as far as `dof` goes.
    pub fn group(list: &[PointTrack], dof: Dof) -> Option<PlaneTrack> {
        let a = list.first()?;
        if list.len() == 1 {
            return a.plane(0.05);
        }
        let k = a.aspect;
        // (the fit thinks in pixels)
        const H: f64 = 1000.0;
        let sq = |p: P2| [p[0] * k * H, p[1] * H];
        let start: Vec<P2> = list.iter().map(|t| t.at(t.reference).map(|s| sq(s.p))).collect::<Option<_>>()?;
        let n = start.len() as f64;
        let mid = [0, 1].map(|c| start.iter().map(|p| p[c]).sum::<f64>() / n);
        let radius = start.iter().map(|p| dist(*p, mid)).sum::<f64>() / n;
        if radius < 1e-3 {
            return None;
        }
        let most = match list.len() {
            2 => Dof::SIMILARITY,
            3 => Dof::AFFINE,
            _ => Dof::PERSPECTIVE,
        };
        let dof = if dof.count() <= most.count() { dof } else { most };
        let mut t = PlaneTrack { reference: a.reference, aspect: k, center: [mid[0] / (k * H), mid[1] / H], radius: radius / H, dof, samples: vec![] };
        for s in &a.samples {
            let now: Vec<Option<&PointSample>> = list.iter().map(|t| t.at(s.frame)).collect();
            let there: Vec<(usize, &PointSample)> = now.iter().enumerate().filter_map(|(i, s)| Some((i, (*s)?))).filter(|s| s.1.status != Status::Lost).collect();
            let pairs: Vec<Pair> = there.iter().map(|(i, s)| Pair::new(start[*i], sq(s.p))).collect();
            // as many degrees as the patterns that are there can say
            let can = match pairs.len() {
                0 | 1 => Dof::TRANSLATION,
                2 => Dof::SIMILARITY,
                3 => Dof::AFFINE,
                _ => Dof::PERSPECTIVE,
            };
            let d = if dof.count() <= can.count() { dof } else { can };
            let m = match pairs.len() {
                0 => None,
                1 => Some(translation([pairs[0].b[0] - pairs[0].a[0], pairs[0].b[1] - pairs[0].a[1]])),
                _ => fit(&pairs, &FitOptions { dof: d, center: mid, radius, threshold: 10.0 * radius.max(1.0), rounds: 60 }, None).map(|f| f.matrix),
            };
            let all = pairs.len() == list.len();
            t.push(PlaneSample {
                frame: s.frame,
                matrix: m.map_or(Mat3::ID.0, |m| normalized(&scaling(1.0 / (k * H), 1.0 / H).mul(&m).mul(&scaling(k * H, H))).0),
                status: if m.is_none() { Status::Lost } else if all { Status::Tracked } else { Status::Weak },
                confidence: there.iter().map(|s| s.1.confidence).fold(1.0, f32::min) * (m.is_some() as u8 as f32),
                inliers: pairs.len() as u32,
                visible: list.len() as u32,
                residual: 0.0,
            });
        }
        t.fill_gaps();
        Some(t)
    }
    /// Rotation, scale and position from two points tracked over the same frames.
    pub fn pair(a: &PointTrack, b: &PointTrack) -> Option<PlaneTrack> {
        let (pa, pb) = (a.at(a.reference)?.p, b.at(a.reference)?.p);
        let k = a.aspect;
        let sq = |p: P2| [p[0] * k, p[1]];
        let center = [(pa[0] + pb[0]) * 0.5, (pa[1] + pb[1]) * 0.5];
        let dof = Dof::SIMILARITY;
        let mut t = PlaneTrack { reference: a.reference, aspect: k, center, radius: dist(sq(pa), sq(pb)) * 0.5, dof, samples: vec![] };
        for s in &a.samples {
            let Some(o) = b.at(s.frame) else { continue };
            let (d, e) = ([sq(pb)[0] - sq(pa)[0], sq(pb)[1] - sq(pa)[1]], [sq(o.p)[0] - sq(s.p)[0], sq(o.p)[1] - sq(s.p)[1]]);
            let n = d[0] * d[0] + d[1] * d[1];
            if n < 1e-12 {
                return None;
            }
            let (x, y) = ((d[0] * e[0] + d[1] * e[1]) / n, (d[0] * e[1] - d[1] * e[0]) / n);
            let m = similarity(x, y, [sq(s.p)[0] - x * sq(pa)[0] + y * sq(pa)[1], sq(s.p)[1] - y * sq(pa)[0] - x * sq(pa)[1]]);
            let matrix = normalized(&scaling(1.0 / k, 1.0).mul(&m).mul(&scaling(k, 1.0))).0;
            let status = if s.status == Status::Lost || o.status == Status::Lost { Status::Lost } else { Status::Tracked };
            t.push(PlaneSample {
                frame: s.frame,
                matrix,
                status,
                confidence: s.confidence.min(o.confidence),
                inliers: 2,
                visible: 2,
                residual: 0.0,
            });
        }
        Some(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn track(n: i64, f: impl Fn(f64) -> Pose) -> PlaneTrack {
        let mut t = PlaneTrack { reference: 0, aspect: 16.0 / 9.0, center: [0.4, 0.6], radius: 0.2, dof: Dof::SIMILARITY, samples: vec![] };
        let c = t.square_center();
        for i in 0..n {
            let m = normalized(&scaling(9.0 / 16.0, 1.0).mul(&f(i as f64).matrix(c)).mul(&scaling(16.0 / 9.0, 1.0)));
            t.push(PlaneSample {
                frame: i,
                matrix: m.0,
                status: Status::Tracked,
                confidence: 1.0,
                inliers: 50,
                visible: 50,
                residual: 0.0,
            });
        }
        t
    }
    fn wave(x: f64) -> Pose {
        Pose {
            pos: [0.3 * (x * 0.05).sin(), 0.1 * (x * 0.07).cos() - 0.1],
            scale: 1.0 + 0.3 * (x * 0.04).sin(),
            rotation: 3.0 + x * 0.02,
            ..Default::default()
        }
    }
    #[test]
    fn window_keys_reproduce_the_motion_in_the_renderer_convention() {
        let t = track(200, wave);
        let r = FrameRate::new(24, 1);
        let at: Vec<(Time, i64)> = (0..200).map(|i| (r.from_frame(i), i)).collect();
        let tol = 3e-4;
        let k = t.window_keys(&at, WindowBase::default(), tol);
        assert!(k.error <= tol && k.scale.len() < 14 && k.rotation.len() <= 4, "{} {} {}", k.error, k.scale.len(), k.rotation.len());
        let mut w = Window::default();
        k.apply(&mut w, Dof::SIMILARITY).unwrap();
        for i in 0..200 {
            let b = WindowBase::of(&w, r.from_frame(i));
            let p = wave(i as f64);
            // the rendered circle: center + track_pos, radius * scale
            assert!((b.pos[0] * 16.0 / 9.0 - p.pos[0]).hypot(b.pos[1] - p.pos[1]) < tol * 1.01, "{i}");
            assert!((b.scale - p.scale).abs() * 0.2 < tol * 1.01 && (b.rotation - p.rotation.to_degrees()).abs() < 0.1, "{i}: {b:?} {p:?}");
        }
        // continues across the half turn: 3.0 + 4 rad without a jump
        assert!(k.rotation.windows(2).all(|w| w[1].v[0] > w[0].v[0]));
    }
    #[test]
    fn straight_and_eased_moves_need_few_keys() {
        // 400 px of eased pan along a slanted line at 1080p with 0.02 px of tracking noise
        let ease = |x: f64| {
            let t = (x / 199.0).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let noise = |x: f64| ((x * 12.9898).sin() * 43758.5453).fract() * 2e-5;
        let t = track(200, |x| Pose { pos: [0.37 * ease(x) + noise(x), -0.12 * ease(x) + noise(x + 7.0)], ..Default::default() });
        let at: Vec<(Time, i64)> = (0..200).map(|i| (FrameRate::new(24, 1).from_frame(i), i)).collect();
        for (tol, most) in [(3e-4, 12), (1e-3, 6)] {
            let k = t.window_keys(&at, WindowBase::default(), tol);
            assert!(k.error <= tol && k.pos.len() <= most, "{tol}: {} keys, error {}", k.pos.len(), k.error);
        }
    }
    #[test]
    fn a_base_offset_is_kept_and_still_parts_become_values() {
        let t = track(50, |_| Pose { pos: [0.1, 0.0], ..Default::default() });
        let at: Vec<(Time, i64)> = (0..50).map(|i| (Time(i * 1000), i)).collect();
        let base = WindowBase { pos: [0.05, 0.02], scale: 1.5, rotation: 10.0, tilt: None };
        let mut w = Window::default();
        t.window_keys(&at, base, 2e-4).apply(&mut w, Dof::SIMILARITY).unwrap();
        assert!(!w.params.any_animated());
        let b = WindowBase::of(&w, Time::ZERO);
        assert!((b.pos[0] - 0.05 - 0.1 * 9.0 / 16.0).abs() < 1e-6 && (b.scale - 1.5).abs() < 1e-6 && (b.rotation - 10.0).abs() < 1e-4);
    }
    /// With shear and perspective, from a window that is tilted already: what the keys make of the rim is the measured motion after what there was.
    #[test]
    fn tilted_keys_hold_the_whole_motion() {
        let f = |x: f64| Pose { pos: [0.003 * x, 0.02 * (x * 0.1).sin()], scale: 1.0 + 0.004 * x, rotation: 0.006 * x, shear: [0.003 * x, -0.002 * x], persp: [0.012 * x, -0.008 * x] };
        let mut t = track(60, f);
        // lost for a while: perspective is bridged as the rest is
        for i in 25..33 {
            t.samples[i].status = Status::Lost;
            t.samples[i].matrix = Mat3::ID.0;
        }
        t.fill_gaps();
        let at: Vec<(Time, i64)> = (0..60).map(|i| (FrameRate::new(24, 1).from_frame(i), i)).collect();
        for (shear, persp) in [([0.0; 2], [0.0; 2]), ([0.2, -0.1], [0.5, 0.3])] {
            let mut w = Window { kind: pn_model::WindowType::Linear, ..Default::default() };
            let s = schemas::window();
            for (id, v) in [("center", [t.center[0] as f32, t.center[1] as f32]), ("track_shear", shear), ("track_persp", persp)] {
                w.params.set(s, id, [v[0], v[1], 0.0, 0.0], None).unwrap()
            }
            let before = Tracked::of(&w, Time::ZERO, t.aspect).matrix();
            let k = t.window_keys(&at, WindowBase::tilted(&w, Time::ZERO, t.aspect), 3e-4);
            assert!(k.error <= 3e-4 && k.persp.len() > 1 && k.persp.len() < 30, "{} keys, {}", k.persp.len(), k.error);
            k.apply(&mut w, Dof::PERSPECTIVE).unwrap();
            let c = [t.center[0] * t.aspect, t.center[1]];
            for (time, i) in &at {
                let (got, want) = (Tracked::of(&w, *time, t.aspect).matrix(), compose(&t.square_matrix(&t.samples[*i as usize]), &before));
                for a in 0..12 {
                    let a = a as f64 * std::f64::consts::TAU / 12.0;
                    let p = [c[0] + t.radius * a.cos(), c[1] + t.radius * a.sin()];
                    assert!(dist(apply(&got, p), apply(&want, p)) < 4e-4, "frame {i}: {}", dist(apply(&got, p), apply(&want, p)))
                }
            }
            // without it the same track leaves the window flat
            let mut w = Window::default();
            let k = t.window_keys(&at, WindowBase::of(&w, Time::ZERO), 3e-4);
            k.apply(&mut w, Dof::SIMILARITY).unwrap();
            assert!(k.persp.is_empty() && Tracked::of(&w, at[40].0, t.aspect).plain());
        }
    }
    #[test]
    fn gaps_are_bridged_smoothly_and_reported() {
        let f = |x: f64| Pose { pos: [0.004 * x + 0.02 * (x * 0.05).sin(), 0.0], scale: 1.0 + 0.002 * x, ..Default::default() };
        let mut t = track(100, f);
        for i in (30..45).chain(90..100) {
            t.samples[i].status = Status::Lost;
            t.samples[i].matrix = Mat3::ID.0;
            t.samples[i].confidence = 0.0;
        }
        t.fill_gaps();
        for i in 30..45 {
            assert!((t.pose(&t.samples[i]).pos[0] - f(i as f64).pos[0]).abs() < 2e-4, "{i}");
        }
        assert_eq!(t.samples[95].matrix, t.samples[89].matrix);
        assert_eq!(t.unreliable(0.5), vec![(30, 44), (90, 99)]);
    }
    #[test]
    fn two_points_make_a_pose() {
        let mk = |p: P2, f: &dyn Fn(f64) -> P2| PointTrack {
            reference: 0,
            aspect: 2.0,
            samples: (0..10)
                .map(|i| {
                    let q = f(i as f64);
                    PointSample { frame: i, p: [p[0] + q[0], p[1] + q[1]], status: Status::Tracked, confidence: 1.0 }
                })
                .collect(),
        };
        let (a, b) = (mk([0.4, 0.5], &|t| [0.0, -0.01 * t]), mk([0.6, 0.5], &|t| [0.0, 0.01 * t]));
        let t = PointTrack::pair(&a, &b).unwrap();
        let p = t.pose(&t.samples[9]);
        // the pair turns about its middle
        assert!(p.pos[0].hypot(p.pos[1]) < 1e-9 && (p.rotation - (0.09f64 / 0.2).atan()).abs() < 1e-9, "{p:?}");
    }
}
