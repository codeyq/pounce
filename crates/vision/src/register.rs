//! Drift-free registration of a region (or the whole picture) through a sequence.
//!
//! Features are measured against an *anchor* picture, not against the previous frame: each feature's template is warped by the predicted
//! motion and aligned with sub-pixel precision in the current frame, so errors do not add up. Frame-to-frame tracking only supplies the
//! prediction. A new anchor is taken when the view has changed too much; older anchors are used again when the view comes back.
use crate::fit::*;
use crate::geom::*;
use crate::image::*;
use crate::klt::*;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Tracked,
    /// Followed, but with little evidence: occlusion, blur, few features.
    Weak,
    /// Not found; the motion is predicted or interpolated.
    Lost,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointState {
    Inlier,
    /// Found, but moving differently (occluder, reflection, moving part).
    Outlier,
    /// Not found or outside the picture.
    Missing,
}
/// A feature as shown over the picture.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrackPoint {
    pub id: u32,
    /// Normalized position in the current frame.
    pub p: P2,
    pub state: PointState,
    /// Placed by hand.
    pub manual: bool,
}

#[derive(Copy, Clone, Debug)]
pub struct Options {
    pub dof: Dof,
    pub features: usize,
    /// Patch radius in working pixels.
    pub patch: usize,
    /// Farther than this from the common motion is an outlier, working pixels.
    pub threshold: f64,
    /// Frames an anchor may serve; 0 = as long as it matches.
    pub anchor_age: u32,
    /// Fewer agreeing features than this is "lost".
    pub min_inliers: usize,
    /// Follow the whole picture wherever the camera goes instead of one region: every anchor covers the full frame, and the reference moves along
    /// with the newest anchor. `Step::motion` is what counts then.
    pub roam: bool,
}
impl Default for Options {
    fn default() -> Self {
        Options { dof: Dof::SIMILARITY, features: 200, patch: 10, threshold: 1.5, anchor_age: 0, min_inliers: 6, roam: false }
    }
}
#[derive(Clone, Debug)]
pub struct Step {
    /// Reference picture -> current picture, working pixels.
    pub matrix: Mat3,
    /// Last found picture (normally the previous one) -> current picture.
    pub motion: Mat3,
    pub status: Status,
    /// 0..1
    pub confidence: f32,
    pub inliers: usize,
    pub visible: usize,
    /// Residual of the inliers, working pixels.
    pub rms: f64,
    /// Expected error at the rim of the region, working pixels.
    pub sigma: f64,
}

#[derive(Clone)]
struct Feature {
    id: u32,
    p: P2,
    manual: bool,
}
struct Anchor {
    pyr: Arc<Pyramid>,
    /// Reference -> anchor.
    h: Mat3,
    features: Vec<Feature>,
    born: u32,
}
/// How one feature was found in the current frame.
#[derive(Copy, Clone)]
struct Found {
    q: P2,
    ncc: f32,
}

const MIN_NCC: f32 = 0.72;
const MAX_ANCHORS: usize = 12;
/// Frames between attempts to return to an older anchor.
const REVISIT: u32 = 6;

pub struct Registrar {
    o: Options,
    /// Region in reference pixels.
    outline: Vec<P2>,
    center: P2,
    radius: f64,
    anchors: Vec<Anchor>,
    active: usize,
    prev: Arc<Pyramid>,
    /// Reference -> previous frame, and the frame before.
    h: Mat3,
    before: Mat3,
    /// Reference -> the last frame that was found (`h` coasts during a loss).
    found: Mat3,
    frame: u32,
    lost: u32,
    next_id: u32,
    points: Vec<TrackPoint>,
    /// Roaming: features found by the last two steps, agreeing or not, as they lie in the previous and in the current picture.
    pairs: Vec<(P2, P2)>,
    /// Roaming: where each feature was last found.
    trail: HashMap<u32, P2>,
    /// What lies in front, pixels of the picture that comes next: features under it are not looked at.
    hidden: Vec<Vec<P2>>,
}

impl Registrar {
    /// `outline`: the region in pixels of `first`. None when it holds too little texture to be tracked.
    pub fn new(first: Arc<Pyramid>, outline: Vec<P2>, center: P2, o: Options) -> Option<Registrar> {
        Registrar::behind(first, outline, center, o, vec![])
    }
    /// The same behind something: features are found where it is not.
    pub fn behind(first: Arc<Pyramid>, outline: Vec<P2>, center: P2, o: Options, hidden: Vec<Vec<P2>>) -> Option<Registrar> {
        let (w, h) = (first.w() as f64, first.h() as f64);
        let seen = clip(&outline, [0.0, 0.0, w, h]);
        if seen.len() < 3 {
            return None;
        }
        let radius = (area(&outline) / std::f64::consts::PI).sqrt().max(8.0);
        let mut r = Registrar {
            o,
            outline,
            center,
            radius,
            anchors: vec![],
            active: 0,
            prev: first.clone(),
            h: Mat3::ID,
            before: Mat3::ID,
            found: Mat3::ID,
            frame: 0,
            lost: 0,
            next_id: 1,
            points: vec![],
            pairs: vec![],
            trail: HashMap::new(),
            hidden,
        };
        let features = r.detect(&first, &Mat3::ID, &[]);
        let enough = features.len() >= o.min_inliers;
        r.trail = features.iter().map(|f| (f.id, f.p)).collect();
        r.points = features
            .iter()
            .map(|f| TrackPoint { id: f.id, p: [f.p[0] / w, f.p[1] / h], state: PointState::Inlier, manual: false })
            .collect();
        r.anchors.push(Anchor { pyr: first, h: Mat3::ID, features, born: 0 });
        enough.then_some(r)
    }
    /// The whole picture of `first`, followed wherever the camera goes.
    pub fn roaming(first: Arc<Pyramid>, o: Options) -> Option<Registrar> {
        let (w, h) = (first.w() as f64, first.h() as f64);
        Registrar::new(first, vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]], [w * 0.5, h * 0.5], Options { roam: true, ..o })
    }
    pub fn points(&self) -> &[TrackPoint] {
        &self.points
    }
    /// What lies in front in the next picture, in its pixels.
    pub fn hide(&mut self, what: Vec<Vec<P2>>) {
        self.hidden = what
    }
    fn covered(&self, p: P2) -> bool {
        self.hidden.iter().any(|h| inside(h, p))
    }
    /// Roaming: every feature found by the last two steps (previous picture, current picture). Both positions are measured against the same anchor,
    /// so they are as precise as the anchor allows without inheriting anything from its age.
    pub(crate) fn pairs(&self) -> &[(P2, P2)] {
        &self.pairs
    }
    /// Region outline as it lies in a picture under a reference -> picture motion.
    fn outline_on(&self, h: &Mat3) -> Vec<P2> {
        if self.o.roam { self.outline.clone() } else { self.outline.iter().map(|p| apply(h, *p)).collect() }
    }
    fn center_on(&self, h: &Mat3) -> P2 {
        if self.o.roam { self.center } else { apply(h, self.center) }
    }
    /// Corners of the region as it lies in a picture. `near`: only close to these points (empty = anywhere).
    fn detect(&mut self, pyr: &Pyramid, h: &Mat3, near: &[P2]) -> Vec<Feature> {
        let poly = self.outline_on(h);
        let b = bounds(&poly);
        let extent = (b[2] - b[0]).min(b[3] - b[1]).min(pyr.h() as f64);
        // coarser pictures are less noisy; small regions need every pixel
        let l = if extent >= 240.0 && pyr.levels.len() > 1 { 1 } else { 0 };
        let k = (1u32 << l) as f64;
        let a = area(&clip(&poly, [0.0, 0.0, pyr.w() as f64, pyr.h() as f64]));
        let spacing = (a / self.o.features.max(1) as f64).sqrt() * 0.6;
        let o = CornerOptions {
            max: self.o.features,
            spacing: spacing.clamp(4.0, 40.0) / k,
            cell: (spacing * 2.5).clamp(16.0, 160.0) / k,
            ..Default::default()
        };
        let scaled: Vec<P2> = poly.iter().map(|p| [p[0] / k, p[1] / k]).collect();
        let reach = spacing * 2.5;
        let keep = |p: P2| inside(&scaled, p) && !self.covered([p[0] * k, p[1] * k]) && (near.is_empty() || near.iter().any(|q| dist(*q, [p[0] * k, p[1] * k]) < reach));
        let found = corners(&pyr.levels[l], [b[0] / k, b[1] / k, b[2] / k, b[3] / k], keep, &o);
        found
            .into_iter()
            .map(|c| {
                let id = self.next_id;
                self.next_id += 1;
                Feature { id, p: [c.p[0] * k, c.p[1] * k], manual: false }
            })
            .collect()
    }
    /// Anchor -> picture under a reference -> picture motion.
    fn anchor_to(&self, i: usize, h: &Mat3) -> Mat3 {
        compose(h, &inverse(&self.anchors[i].h))
    }
    fn on_screen(&self, p: P2, margin: f64) -> bool {
        p[0] > -margin && p[1] > -margin && p[0] < self.prev.w() as f64 + margin && p[1] < self.prev.h() as f64 + margin
    }

    /// Next frame of the sequence.
    pub fn step(&mut self, cur: Arc<Pyramid>) -> Step {
        self.frame += 1;
        let predicted = self.predict(&cur);
        let mut best = predicted.and_then(|h| self.measure(self.active, &h, &cur));
        let offer = |m: Option<Measure>, best: &mut Option<Measure>| {
            if let Some(m) = m {
                if best.as_ref().is_none_or(|b| m.fit.inliers > b.fit.inliers) {
                    *best = Some(m);
                }
            }
        };
        if self.lost == 0 && best.as_ref().is_none_or(|b| b.ratio() < 0.5) {
            // something large may have pulled the prediction along: going on as before, or not moving, may explain more
            let steady = compose(&compose(&self.h, &inverse(&self.before)), &self.h);
            for h in [steady, self.h] {
                let m = self.measure(self.active, &h, &cur);
                offer(m, &mut best);
            }
        }
        if best.as_ref().is_none_or(|b| b.ratio() < 0.35) && self.active != 0 && !self.o.roam {
            // the newest anchor may have been taken under bad conditions
            if let Some(h) = predicted {
                for i in (0..self.anchors.len()).rev().filter(|i| *i != self.active).take(2) {
                    let m = self.measure(i, &h, &cur);
                    offer(m, &mut best);
                }
            }
        }
        if best.as_ref().is_none_or(|b| b.ratio() < 0.2) {
            let m = self.reacquire(&cur);
            offer(m, &mut best);
        }
        let out = match best.filter(|m| self.believable(m)) {
            Some(m) => self.accept(self.restrain(m), &cur),
            None => self.miss(),
        };
        self.prev = cur;
        out
    }
    /// Enough agreement not to be chance: among many wrong matches a handful always fits some motion. A whole picture may disagree with itself far
    /// more than a region (rolling shutter bends it, things move in it), and its features are too spread out to agree by accident.
    fn believable(&self, m: &Measure) -> bool {
        let n = m.fit.inliers;
        let share = if self.o.roam { 10 } else { 3 };
        n >= self.o.min_inliers + self.o.dof.count() / 2 && n * share >= m.found && (n * 12 >= m.visible || n >= 30)
    }
    /// When too little of the region is visible to fix every degree of freedom, only the motion since the last frame is taken from the features, with
    /// as few degrees of freedom as needed: a window that keeps its shape for a moment is better than one that bends away from a few points.
    fn restrain(&self, mut m: Measure) -> Measure {
        if self.o.roam
            || self.lost > 0
            || m.fit.sigma < 0.8
            || !(self.o.dof.perspective || self.o.dof.shear || self.o.dof.zoom || self.o.dof.rotate)
        {
            return m;
        }
        let a = &self.anchors[m.anchor];
        let before = self.anchor_to(m.anchor, &self.h);
        let pairs: Vec<Pair> = a
            .features
            .iter()
            .zip(&m.state)
            .filter(|(_, s)| s.0 == PointState::Inlier)
            .map(|(f, s)| Pair::new(apply(&before, f.p), s.1))
            .collect();
        for dof in [Dof::SIMILARITY, Dof::TRANSLATION] {
            let dof = Dof {
                pan: self.o.dof.pan,
                tilt: self.o.dof.tilt,
                zoom: dof.zoom && self.o.dof.zoom,
                rotate: dof.rotate && self.o.dof.rotate,
                ..dof
            };
            if dof.count() >= self.o.dof.count() {
                continue;
            }
            let fo = FitOptions { dof, center: self.center_on(&self.h), radius: self.radius, threshold: self.o.threshold, rounds: 60 };
            if let Some(f) = fit(&pairs, &fo, Some(&Mat3::ID)) {
                if f.inliers * 2 >= pairs.len() && f.sigma < m.fit.sigma {
                    m.h = compose(&f.matrix, &self.h);
                    (m.fit.sigma, m.fit.rms) = (f.sigma, m.fit.rms.max(f.rms));
                    if f.sigma < 0.8 {
                        break;
                    }
                }
            }
        }
        m
    }
    /// Expected reference -> current motion from frame-to-frame tracking.
    fn predict(&self, cur: &Pyramid) -> Option<Mat3> {
        if self.lost > 0 {
            return Some(self.h);
        }
        let m = self.anchor_to(self.active, &self.h);
        // a spread-out subset is enough for a prediction. Only features that agreed last time: a covered one sits on whatever covers it and would
        // follow that instead
        let (w, h) = (self.prev.w() as f64, self.prev.h() as f64);
        let mut list: Vec<P2> = self
            .points
            .iter()
            .filter(|p| p.state == PointState::Inlier)
            .map(|p| [p.p[0] * w, p.p[1] * h])
            .filter(|p| self.on_screen(*p, -2.0) && !self.covered(*p))
            .take(90)
            .collect();
        if list.len() < 6 {
            list =
                self.anchors[self.active].features.iter().map(|f| apply(&m, f.p)).filter(|p| self.on_screen(*p, -2.0)).take(90).collect();
        }
        if list.is_empty() {
            return None;
        }
        let steady = compose(&self.h, &inverse(&self.before));
        let top = self.prev.levels.len() - 1;
        let guess = self.best_guess(&list, &[Mat3::ID, steady], cur);
        let k = Klt { r: 8, top: top.min(3), bottom: 1.min(top), interp: Interp::Linear };
        let pairs: Vec<Pair> = list
            .par_iter()
            .map_init(Default::default, |(s, buf): &mut (Scratch, Vec<f32>), p| {
                let h = k.track(&self.prev, cur, *p, apply(&guess, *p), s, buf)?;
                (h.ncc > 0.6).then_some(Pair { a: *p, b: h.p, w: h.ncc as f64 })
            })
            .flatten()
            .collect();
        let dof = if pairs.len() >= 12 { Dof::AFFINE } else { Dof::SIMILARITY };
        let center = self.center_on(&self.h);
        let f = fit(&pairs, &FitOptions { dof, center, radius: self.radius, threshold: 4.0, rounds: 120 }, Some(&guess));
        let d = match f {
            Some(f) if f.inliers * 3 >= pairs.len() && f.inliers >= 3 => f.matrix,
            _ => guess,
        };
        Some(compose(&d, &self.h))
    }
    /// The motion (previous -> current) that explains the features best, extended by an exhaustive coarse search when none does.
    fn best_guess(&self, list: &[P2], candidates: &[Mat3], cur: &Pyramid) -> Mat3 {
        let l = 2.min(self.prev.levels.len() - 1);
        let k = (1u32 << l) as f64;
        let probe: Vec<(P2, Template)> = {
            let (mut s, step) = (Scratch::default(), (list.len() / 16).max(1));
            list.iter()
                .step_by(step)
                .filter_map(|p| Some((*p, Template::new(&self.prev.levels[l], [p[0] / k, p[1] / k], 7, &mut s)?)))
                .collect()
        };
        if probe.is_empty() {
            return Mat3::ID;
        }
        let (mut s, mut buf) = (Scratch::default(), vec![]);
        let mut quality = |m: &Mat3| {
            let mut v: Vec<f32> = probe
                .iter()
                .map(|(p, t)| {
                    let q = apply(m, *p);
                    t.score(&cur.levels[l], [q[0] / k, q[1] / k], &mut s, &mut buf)
                })
                .collect();
            let mid = v.len() / 2;
            *v.select_nth_unstable_by(mid, f32::total_cmp).1
        };
        let mut best = (f32::MIN, Mat3::ID);
        for c in candidates {
            let q = quality(c);
            if q > best.0 + 0.02 {
                best = (q, *c);
            }
        }
        if best.0 < 0.55 {
            let b = self.region_on(&self.h, &self.prev);
            if let Some(d) = coarse_shift(&self.prev, &Mat3::ID, &b, cur, 30.0, 0.35) {
                let m = translation(d);
                if quality(&m) > best.0 {
                    return m;
                }
            }
        }
        best.1
    }
    /// The visible part of the region in a picture.
    fn region_on(&self, h: &Mat3, pyr: &Pyramid) -> Vec<P2> {
        clip(&self.outline_on(h), [0.0, 0.0, pyr.w() as f64, pyr.h() as f64])
    }
    /// Aligns every feature of an anchor with the current frame and fits the motion.
    fn measure(&self, anchor: usize, h: &Mat3, cur: &Pyramid) -> Option<Measure> {
        let a = &self.anchors[anchor];
        let m = self.anchor_to(anchor, h);
        let o = Align { interp: Interp::Fine, steps: 14, eps: 0.004, reach: self.o.patch as f64 * 0.8 };
        let margin = -(self.o.patch as f64) * 0.4;
        let found: Vec<Option<Option<Found>>> = a
            .features
            .par_iter()
            .map_init(Default::default, |(s, buf): &mut (Scratch, Vec<f32>), f| {
                let q = apply(&m, f.p);
                if !self.on_screen(q, margin) || self.covered(q) {
                    return None;
                }
                let j = jacobian(&m, f.p);
                let det = j[0] * j[3] - j[1] * j[2];
                if !(det > 0.05 && det < 20.0) {
                    return Some(None);
                }
                let inv = [j[3] / det, -j[1] / det, -j[2] / det, j[0] / det];
                let hit = Template::warped(&a.pyr.levels[0], f.p, inv, self.o.patch).and_then(|t| t.align(&cur.levels[0], q, &o, s, buf));
                Some(hit.filter(|h| h.converged && h.ncc > MIN_NCC).map(|h| Found { q: h.p, ncc: h.ncc }))
            })
            .collect();
        let visible = found.iter().filter(|f| f.is_some()).count();
        // a region is fitted as a motion from the reference, so that disabled parts stay neutral over the whole track; a roaming camera from the anchor
        let (back, start) = if self.o.roam { (Mat3::ID, m) } else { (inverse(&a.h), *h) };
        let mut pairs = vec![];
        let mut index = vec![];
        for (i, f) in found.iter().enumerate() {
            if let Some(Some(f)) = f {
                pairs.push(Pair { a: apply(&back, a.features[i].p), b: f.q, w: (f.ncc as f64).powi(2) });
                index.push(i);
            }
        }
        if pairs.len() < self.o.min_inliers {
            return None;
        }
        let fo = FitOptions { dof: self.o.dof, center: self.center, radius: self.radius, threshold: self.o.threshold, rounds: 200 };
        let fit = fit(&pairs, &fo, Some(&start))?;
        if fit.inliers < self.o.min_inliers {
            return None;
        }
        let mut state: Vec<(PointState, P2)> = a.features.iter().map(|f| (PointState::Missing, apply(&m, f.p))).collect();
        let mut ncc = vec![];
        for (k, i) in index.iter().enumerate() {
            state[*i] = (if fit.inlier[k] { PointState::Inlier } else { PointState::Outlier }, pairs[k].b);
            if fit.inlier[k] {
                ncc.push(found[*i].unwrap().unwrap().ncc);
            }
        }
        let mid = ncc.len() / 2;
        let ncc = *ncc.select_nth_unstable_by(mid, f32::total_cmp).1;
        let h = if self.o.roam { compose(&fit.matrix, &a.h) } else { fit.matrix };
        Some(Measure { anchor, h, fit, state, visible, ncc, found: pairs.len() })
    }
    /// Looks for the region from scratch around the last known place.
    fn reacquire(&self, cur: &Pyramid) -> Option<Measure> {
        let range = (0.12 + 0.03 * self.lost as f64).min(0.5);
        let mut best: Option<Measure> = None;
        let mut order: Vec<usize> = vec![self.active];
        if self.active != 0 {
            order.push(0);
        }
        for i in order {
            let a = &self.anchors[i];
            let m = self.anchor_to(i, &self.h);
            let region = self.region_on(&a.h, &a.pyr);
            let Some(d) = coarse_shift(&a.pyr, &m, &region, cur, 30.0, range) else { continue };
            let h = compose(&translation(d), &self.h);
            if let Some(f) = self.measure(i, &h, cur) {
                if best.as_ref().is_none_or(|b| f.fit.inliers > b.fit.inliers) {
                    best = Some(f);
                }
            }
        }
        best.filter(|m| m.ratio() > 0.25)
    }
    fn miss(&mut self) -> Step {
        self.lost += 1;
        // coast on the last motion for a moment, then stay
        let v = compose(&self.h, &inverse(&self.before));
        self.before = self.h;
        if self.lost <= 3 {
            self.h = compose(&v, &self.h);
        }
        self.pairs.clear();
        let motion = compose(&self.h, &inverse(&self.before));
        let (w, h) = (self.prev.w() as f64, self.prev.h() as f64);
        let m = self.anchor_to(self.active, &self.h);
        self.points = self.anchors[self.active]
            .features
            .iter()
            .map(|f| {
                let q = apply(&m, f.p);
                TrackPoint { id: f.id, p: [q[0] / w, q[1] / h], state: PointState::Missing, manual: f.manual }
            })
            .collect();
        Step { matrix: self.h, motion, status: Status::Lost, confidence: 0.0, inliers: 0, visible: 0, rms: 0.0, sigma: f64::INFINITY }
    }
    fn accept(&mut self, m: Measure, cur: &Arc<Pyramid>) -> Step {
        let (w, h) = (cur.w() as f64, cur.h() as f64);
        // confidence: how much of what should be visible agrees, how well it pins the motion down, how alike it looks
        let ramp = |x: f64, a: f64, b: f64| ((x - a) / (b - a)).clamp(0.0, 1.0);
        let agree = ramp(m.fit.inliers as f64 / m.visible.max(1) as f64, 0.08, 0.55);
        let many = ramp(m.fit.inliers as f64, 0.0, 14.0);
        let sharp = 1.0 / (1.0 + (m.fit.sigma / 0.6).powi(2));
        let alike = ramp(m.ncc as f64, 0.6, 0.85);
        let confidence = (agree * many.sqrt() * sharp * (0.4 + 0.6 * alike)).sqrt() as f32;
        let status = if confidence >= 0.55 { Status::Tracked } else { Status::Weak };
        let motion = compose(&m.h, &inverse(&self.found));
        self.before = if self.lost > 0 { m.h } else { self.h };
        (self.h, self.found) = (m.h, m.h);
        self.lost = 0;
        self.active = m.anchor;
        if self.o.roam {
            let seen: Vec<(u32, P2)> = self.anchors[m.anchor]
                .features
                .iter()
                .zip(&m.state)
                .filter(|(_, s)| s.0 != PointState::Missing)
                .map(|(f, s)| (f.id, s.1))
                .collect();
            self.pairs = seen.iter().filter_map(|(id, q)| Some((*self.trail.get(id)?, *q))).collect();
            self.trail = seen.into_iter().collect();
        }
        self.points = self.anchors[m.anchor]
            .features
            .iter()
            .zip(&m.state)
            .map(|(f, (s, q))| TrackPoint { id: f.id, p: [q[0] / w, q[1] / h], state: *s, manual: f.manual })
            .collect();
        let step = Step {
            matrix: self.h,
            motion,
            status,
            confidence,
            inliers: m.fit.inliers,
            visible: m.visible,
            rms: m.fit.rms,
            sigma: m.fit.sigma,
        };
        self.consider_anchor(&m, cur);
        step
    }
    /// A new anchor when the view has moved on; an old one when it has come back.
    fn consider_anchor(&mut self, m: &Measure, cur: &Arc<Pyramid>) {
        let a = &self.anchors[self.active];
        let rel = self.anchor_to(self.active, &self.h);
        let Some(p) = Pose::from_matrix(&rel, self.center_on(&a.h)) else { return };
        let turned = p.rotation.abs() > 0.45 || !(0.66..1.5).contains(&p.scale) || p.shear[0].hypot(p.shear[1]) > 0.35;
        let total = a.features.len().max(1);
        let drained = (m.visible as f64) < total as f64 * 0.6;
        let changed = m.ncc < 0.86 && m.fit.inliers * 10 < m.visible * 7;
        let aged = self.o.anchor_age > 0 && self.frame - a.born >= self.o.anchor_age;
        let enough = m.fit.inliers >= self.o.min_inliers * 2;
        // a region must never take a new reference while something may be covering it: everything found has to move as one
        let whole = enough && m.fit.inliers * 10 >= m.found * 8 && m.fit.sigma < 0.6;
        // a whole picture has nothing in front of it, but agreement wears off as its near and far parts drift apart: renewed before that hurts
        let worn = self.o.roam && m.fit.inliers * 20 < m.visible * 13;
        let coherent = whole || (self.o.roam && enough);
        // (a roaming camera never goes back: correcting accumulated error in one frame would look like a jolt)
        if self.active != 0 && self.frame.is_multiple_of(REVISIT) && !self.o.roam {
            // the oldest anchor that shows the same view carries the least accumulated error
            for i in 0..self.active {
                let r = self.anchor_to(i, &self.h);
                let Some(q) = Pose::from_matrix(&r, apply(&self.anchors[i].h, self.center)) else { continue };
                let close = q.rotation.abs() < 0.3 && (0.75..1.33).contains(&q.scale) && q.shear[0].hypot(q.shear[1]) < 0.2;
                let shown = self.anchors[i].features.iter().filter(|f| self.on_screen(apply(&r, f.p), 0.0)).count();
                if close && shown * 10 >= self.anchors[i].features.len() * 7 {
                    if let Some(n) = self.measure(i, &self.h, cur) {
                        if n.fit.inliers * 10 >= n.visible * 5 && n.fit.sigma < 0.4 && n.ncc > 0.85 {
                            self.active = i;
                            (self.h, self.found) = (n.h, n.h);
                            return;
                        }
                    }
                }
            }
        }
        if !(coherent && (turned || drained || changed || aged || worn)) {
            return;
        }
        let near: Vec<P2> = m.state.iter().filter(|s| s.0 == PointState::Inlier).map(|s| s.1).collect();
        let restrict = if self.o.roam || (drained && !changed) { vec![] } else { near };
        let h = self.h;
        let features = self.detect(cur, &h, &restrict);
        if features.len() < self.o.min_inliers * 2 {
            return;
        }
        let manual: Vec<Feature> = a_manual(&self.anchors[self.active], &m.state);
        if self.o.roam {
            // the new anchor becomes the reference: matrices never grow, however far the camera travels
            self.before = compose(&self.before, &inverse(&h));
            (self.h, self.found) = (Mat3::ID, Mat3::ID);
            self.trail = features.iter().chain(&manual).map(|f| (f.id, f.p)).collect();
            self.anchors =
                vec![Anchor { pyr: cur.clone(), h: Mat3::ID, features: manual.into_iter().chain(features).collect(), born: self.frame }];
            self.active = 0;
            self.show_anchor(cur);
            return;
        }
        if self.anchors.len() >= MAX_ANCHORS {
            // keep the first one (the reference view) and the newest ones
            self.anchors.remove(1);
        }
        self.anchors.push(Anchor { pyr: cur.clone(), h, features: manual.into_iter().chain(features).collect(), born: self.frame });
        self.active = self.anchors.len() - 1;
        self.show_anchor(cur);
    }
    /// The points of a fresh anchor: all of them are where they were found.
    fn show_anchor(&mut self, cur: &Pyramid) {
        let (w, h) = (cur.w() as f64, cur.h() as f64);
        self.points = self.anchors[self.active]
            .features
            .iter()
            .map(|f| TrackPoint { id: f.id, p: [f.p[0] / w, f.p[1] / h], state: PointState::Inlier, manual: f.manual })
            .collect();
    }

    // ---- interactive
    /// Adds a point at a normalized position of the current frame. Returns its id, None when there is nothing to track there.
    pub fn add_point(&mut self, p: P2) -> Option<u32> {
        let px = [p[0] * self.prev.w() as f64, p[1] * self.prev.h() as f64];
        let m = inverse(&self.anchor_to(self.active, &self.h));
        let q = apply(&m, px);
        let a = &self.anchors[self.active];
        Template::new(&a.pyr.levels[0], q, self.o.patch, &mut Scratch::default())?;
        let id = self.next_id;
        self.next_id += 1;
        self.anchors[self.active].features.push(Feature { id, p: q, manual: true });
        self.points.push(TrackPoint { id, p, state: PointState::Inlier, manual: true });
        Some(id)
    }
    /// Removes the points for which `f` holds (current frame, normalized) from every later step. Returns how many.
    pub fn remove_points(&mut self, f: impl Fn(&TrackPoint) -> bool) -> usize {
        let gone: Vec<u32> = self.points.iter().filter(|p| f(p)).map(|p| p.id).collect();
        self.points.retain(|p| !gone.contains(&p.id));
        for a in &mut self.anchors {
            a.features.retain(|p| !gone.contains(&p.id));
        }
        gone.len()
    }
}
/// Hand-placed points survive a change of anchor at their measured position.
fn a_manual(a: &Anchor, state: &[(PointState, P2)]) -> Vec<Feature> {
    a.features
        .iter()
        .zip(state)
        .filter(|(f, s)| f.manual && s.0 == PointState::Inlier)
        .map(|(f, s)| Feature { p: s.1, ..f.clone() })
        .collect()
}
struct Measure {
    anchor: usize,
    /// Reference -> current.
    h: Mat3,
    fit: Fit,
    state: Vec<(PointState, P2)>,
    visible: usize,
    found: usize,
    ncc: f32,
}
impl Measure {
    fn ratio(&self) -> f64 {
        self.fit.inliers as f64 / self.visible.max(1) as f64
    }
}

/// Exhaustive search for a region at thumbnail size. `a` shows the region (`poly`, pixels of a); `m` maps a to the expected place in `b`
/// . `detail`: size of the region in the search, pixels. Returns the extra displacement in pixels of b, None when nothing stands out. `range`: share of the picture width.
pub(crate) fn coarse_shift(a: &Pyramid, m: &Mat3, poly: &[P2], b: &Pyramid, detail: f64, range: f64) -> Option<P2> {
    if poly.len() < 3 {
        return None;
    }
    let there: Vec<P2> = poly.iter().map(|p| apply(m, *p)).collect();
    let bb = bounds(&there);
    let size = (bb[2] - bb[0]).max(bb[3] - bb[1]).max(8.0);
    // the level at which the region is about as large as wanted
    let l = ((size / detail).log2().floor().max(0.0) as usize).min(b.levels.len() - 1).min(a.levels.len() - 1);
    let k = (1u32 << l) as f64;
    let (ia, ib) = (&a.levels[l], &b.levels[l]);
    let inv = inverse(m);
    let step = ((size / k / detail).ceil()).max(1.0);
    let mut samples: Vec<(i64, i64, f32)> = vec![];
    let (x0, y0) = ((bb[0] / k).floor(), (bb[1] / k).floor());
    let (nx, ny) = (((bb[2] - bb[0]) / k / step).ceil() as i64, ((bb[3] - bb[1]) / k / step).ceil() as i64);
    for j in 0..=ny {
        for i in 0..=nx {
            let q = [(x0 + i as f64 * step + 0.5) * k, (y0 + j as f64 * step + 0.5) * k];
            let p = apply(&inv, q);
            if !inside(poly, p) {
                continue;
            }
            let (x, y) = (p[0] / k - 0.5, p[1] / k - 0.5);
            let (fx, fy) = ((x - x.floor()) as f32, (y - y.floor()) as f32);
            let (ix, iy) = (x.floor() as i64, y.floor() as i64);
            let v = (ia.at(ix, iy) * (1.0 - fx) + ia.at(ix + 1, iy) * fx) * (1.0 - fy)
                + (ia.at(ix, iy + 1) * (1.0 - fx) + ia.at(ix + 1, iy + 1) * fx) * fy;
            samples.push(((x0 + i as f64 * step) as i64, (y0 + j as f64 * step) as i64, v));
        }
    }
    if samples.len() < 24 {
        return None;
    }
    let r = ((ib.w as f64 * range).ceil() as i64).clamp(4, 64);
    let ncc = |dx: i64, dy: i64| -> f32 {
        let (mut n, mut sa, mut sb, mut saa, mut sbb, mut sab) = (0f32, 0f32, 0f32, 0f32, 0f32, 0f32);
        for (x, y, a) in &samples {
            let (x, y) = (x + dx, y + dy);
            if x < 0 || y < 0 || x >= ib.w as i64 || y >= ib.h as i64 {
                continue;
            }
            let b = ib.px[y as usize * ib.w + x as usize] as f32 / 65535.0;
            n += 1.0;
            sa += a;
            sb += b;
            saa += a * a;
            sbb += b * b;
            sab += a * b;
        }
        if n < samples.len() as f32 * 0.35 {
            return -1.0;
        }
        let (va, vb) = (saa - sa * sa / n, sbb - sb * sb / n);
        if va < 1e-6 || vb < 1e-6 { -1.0 } else { (sab - sa * sb / n) / (va * vb).sqrt() }
    };
    let best = (-r..=r)
        .into_par_iter()
        .map(|dy| {
            (-r..=r)
                .map(|dx| {
                    // slightly prefer near places so that flat scores do not wander
                    let d = ((dx * dx + dy * dy) as f32).sqrt() / r as f32;
                    (ncc(dx, dy) - 0.03 * d, dx, dy)
                })
                .fold((f32::MIN, 0, 0), |a, b| if b.0 > a.0 { b } else { a })
        })
        .reduce(|| (f32::MIN, 0, 0), |a, b| if b.0 > a.0 || (b.0 == a.0 && (b.2, b.1) < (a.2, a.1)) { b } else { a });
    if best.0 < 0.5 {
        return None;
    }
    // parabola through the neighbours
    let peak = |m: f32, c: f32, p: f32| {
        let d = m - 2.0 * c + p;
        if d < -1e-6 { (0.5 * (m - p) / d).clamp(-0.5, 0.5) as f64 } else { 0.0 }
    };
    let c = ncc(best.1, best.2);
    let fx = peak(ncc(best.1 - 1, best.2), c, ncc(best.1 + 1, best.2));
    let fy = peak(ncc(best.1, best.2 - 1), c, ncc(best.1, best.2 + 1));
    Some([(best.1 as f64 + fx) * k, (best.2 as f64 + fy) * k])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::*;
    fn quad() -> Vec<P2> {
        vec![[300.0, 150.0], [660.0, 150.0], [660.0, 400.0], [300.0, 400.0]]
    }
    fn pyr(s: &Scene, t: f64) -> Arc<Pyramid> {
        Arc::new(Pyramid::build(s.frame(t), 5))
    }
    #[test]
    fn coarse_search_finds_a_far_jump() {
        let tex = Texture::new(5);
        let s = Scene::new(960, 540, vec![Layer::new(&tex, |t| translation([137.0 * t, -84.0 * t]))]);
        let d = coarse_shift(&pyr(&s, 0.0), &Mat3::ID, &quad(), &pyr(&s, 1.0), 30.0, 0.35).unwrap();
        assert!(dist(d, [137.0, -84.0]) < 4.0, "{d:?}");
    }
    #[test]
    fn follows_a_turning_zooming_region_without_drift() {
        let tex = Texture::new(6);
        let c = [480.0, 275.0];
        let truth = move |t: f64| {
            about(c, 1.0 + 0.25 * (t * 0.11).sin(), 0.3 * (t * 0.07).sin(), [60.0 * (t * 0.09).sin(), 30.0 * (t * 0.13).sin()])
        };
        let s = Scene::new(960, 540, vec![Layer::new(&tex, truth)]).noise(0.006);
        let mut r = Registrar::new(pyr(&s, 0.0), quad(), c, Options::default()).unwrap();
        let mut worst = 0.0f64;
        for i in 1..60 {
            let st = r.step(pyr(&s, i as f64));
            assert_eq!(st.status, Status::Tracked, "frame {i}: {st:?}");
            for q in quad() {
                worst = worst.max(dist(apply(&st.matrix, q), apply(&truth(i as f64), q)));
            }
        }
        assert!(worst < 0.2, "worst corner error {worst}");
    }
    #[test]
    fn interactive_points() {
        let tex = Texture::new(7);
        let s = Scene::new(960, 540, vec![Layer::new(&tex, |t| translation([3.0 * t, 0.0]))]);
        let mut r = Registrar::new(pyr(&s, 0.0), quad(), [480.0, 275.0], Options::default()).unwrap();
        r.step(pyr(&s, 1.0));
        let n = r.points().len();
        let gone = r.remove_points(|p| p.p[0] < 0.5);
        assert!(gone > 20 && r.points().len() == n - gone);
        let id = r.add_point([0.4, 0.4]).unwrap();
        let st = r.step(pyr(&s, 2.0));
        assert!(r.points().iter().any(|p| p.id == id && p.state == PointState::Inlier && p.manual));
        assert!(st.status == Status::Tracked && dist(apply(&st.matrix, [480.0, 275.0]), [486.0, 275.0]) < 0.05);
        assert!(r.points().iter().filter(|p| !p.manual).all(|p| p.p[0] > 0.49));
        // nothing to hold on to in a flat picture
        let flat = Arc::new(Pyramid::build(Gray::from_fn(640, 360, |_, _| 0.5), 4));
        assert!(Registrar::new(flat, vec![[100.0, 100.0], [300.0, 100.0], [300.0, 250.0]], [200.0, 150.0], Options::default()).is_none());
    }
}
