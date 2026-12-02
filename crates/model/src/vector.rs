//! Vector outlines: masks with a feather of their own at every point, shape layers, masks of effects. Positions are 0..1 of the frame with
//! (0, 0) top left, feathers are px@1080.
use crate::model::dflt;
use crate::params::{EASE_DEFAULT, Interp, bezier_ease};
use pn_base::*;
use serde::{Deserialize, Serialize};

/// Points of one outline, outlines of one node, keyed states of one outline: what is drawn at full speed.
pub const MAX_POINTS: usize = 512;
pub const MAX_OUTLINES: usize = 64;
pub const MAX_STATES: usize = 4096;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum ShapeOp {
    #[default]
    Add,
    Subtract,
    Intersect,
    Exclude,
}
crate::foreign::lenient!(ShapeOp);
impl ShapeOp {
    /// What is covered by both (coverages 0..1).
    pub fn join(self, a: f64, b: f64) -> f64 {
        match self {
            ShapeOp::Add => a + b - a * b,
            ShapeOp::Subtract => a * (1.0 - b),
            ShapeOp::Intersect => a * b,
            ShapeOp::Exclude => a + b - 2.0 * a * b,
        }
    }
}
/// A point of an outline: handles are absolute positions, equal to `p` for a corner.
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VPoint {
    pub p: [f32; 2],
    #[serde(rename = "i")]
    pub h_in: [f32; 2],
    #[serde(rename = "o")]
    pub h_out: [f32; 2],
    /// Soft band inside and outside of the outline.
    #[serde(rename = "f", default, skip_serializing_if = "dflt")]
    pub feather: [f32; 2],
}
impl VPoint {
    pub fn corner(x: f32, y: f32) -> VPoint {
        VPoint { p: [x, y], h_in: [x, y], h_out: [x, y], feather: [0.0; 2] }
    }
    fn finite(&self) -> bool {
        [self.p, self.h_in, self.h_out, self.feather].iter().flatten().all(|v| v.is_finite() && v.abs() <= 1e5)
            && self.feather.iter().all(|f| *f >= 0.0)
    }
    fn mix(a: &VPoint, b: &VPoint, k: f32) -> VPoint {
        let m = |x: [f32; 2], y: [f32; 2]| [x[0] + (y[0] - x[0]) * k, x[1] + (y[1] - x[1]) * k];
        VPoint { p: m(a.p, b.p), h_in: m(a.h_in, b.h_in), h_out: m(a.h_out, b.h_out), feather: m(a.feather, b.feather) }
    }
}
/// The outline at one moment; the segment after it goes on as `interp` says.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VState {
    pub t: Time,
    #[serde(skip_serializing_if = "dflt")]
    pub interp: Interp,
    pub points: Vec<VPoint>,
    /// How much wider (px@1080; below 0: narrower) than its points the outline is.
    #[serde(skip_serializing_if = "dflt")]
    pub expand: f32,
}
/// The most of `VState::expand`, px@1080.
pub const EXPAND: f32 = 4000.0;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VShape {
    pub id: Id,
    #[serde(skip_serializing_if = "dflt")]
    pub name: String,
    #[serde(skip_serializing_if = "dflt")]
    pub off: bool,
    #[serde(skip_serializing_if = "dflt")]
    pub open: bool,
    #[serde(skip_serializing_if = "dflt")]
    pub op: ShapeOp,
    #[serde(skip_serializing_if = "dflt")]
    pub invert: bool,
    /// 0..1.
    #[serde(skip_serializing_if = "is_one")]
    pub opacity: f32,
    /// One state: still. Sorted by time, all with the same number of points.
    pub states: Vec<VState>,
}
fn is_one(v: &f32) -> bool {
    *v == 1.0
}
impl Default for VShape {
    fn default() -> Self {
        VShape { id: 0, name: String::new(), off: false, open: false, op: ShapeOp::Add, invert: false, opacity: 1.0, states: vec![] }
    }
}
impl VShape {
    pub fn new(id: Id, points: Vec<VPoint>) -> VShape {
        VShape { id, states: vec![VState { points, ..Default::default() }], ..Default::default() }
    }
    pub fn animated(&self) -> bool {
        self.states.len() > 1
    }
    /// Its states at other times (`mirror`: the other way round).
    pub fn retime(&mut self, map: impl Fn(Time) -> Time, mirror: bool) {
        let was = std::mem::take(&mut self.states);
        if !mirror {
            self.states = was.into_iter().map(|s| VState { t: map(s.t), ..s }).collect();
        } else {
            for (i, s) in was.iter().enumerate().rev() {
                let (t, before) = (map(s.t), i.checked_sub(1).map(|k| &was[k]));
                match before {
                    // what was held until here is shown from here on; up to here what came after it
                    Some(b) if b.interp == Interp::Hold => {
                        self.states.push(VState { t: t - Time(1), interp: Interp::Hold, ..s.clone() });
                        self.states.push(VState { t, interp: Interp::Hold, ..b.clone() });
                    }
                    b => self.states.push(VState { t, interp: b.map_or(s.interp, |b| b.interp), ..s.clone() }),
                }
            }
        }
        self.states.dedup_by(|b, a| b.t <= a.t);
    }
    /// Still, as it is at a time.
    pub fn hold(&mut self, t: Time) {
        let (points, expand) = (self.at(t), self.expand_at(t));
        self.states = vec![VState { t, points, expand, ..Default::default() }];
    }
    /// The outline at a time.
    pub fn at(&self, t: Time) -> Vec<VPoint> {
        let s = &self.states;
        let i = s.partition_point(|x| x.t <= t);
        match (i.checked_sub(1).map(|i| &s[i]), s.get(i)) {
            (None, None) => vec![],
            (Some(x), None) | (None, Some(x)) => x.points.clone(),
            (Some(a), Some(b)) if a.interp == Interp::Hold || a.points.len() != b.points.len() => a.points.clone(),
            (Some(a), Some(b)) => {
                let mut k = (t.0 - a.t.0) as f64 as f32 / (b.t.0 - a.t.0).max(1) as f64 as f32;
                if a.interp != Interp::Linear {
                    k = bezier_ease(EASE_DEFAULT[0], EASE_DEFAULT[1], EASE_DEFAULT[2], EASE_DEFAULT[3], k)
                }
                a.points.iter().zip(&b.points).map(|(a, b)| VPoint::mix(a, b, k)).collect()
            }
        }
    }
    /// How much wider it is than its points at a time, px@1080.
    pub fn expand_at(&self, t: Time) -> f32 {
        let s = &self.states;
        let i = s.partition_point(|x| x.t <= t);
        match (i.checked_sub(1).map(|i| &s[i]), s.get(i)) {
            (None, None) => 0.0,
            (Some(x), None) | (None, Some(x)) => x.expand,
            (Some(a), Some(_)) if a.interp == Interp::Hold => a.expand,
            (Some(a), Some(b)) => {
                let mut k = (t.0 - a.t.0) as f64 as f32 / (b.t.0 - a.t.0).max(1) as f64 as f32;
                if a.interp != Interp::Linear {
                    k = bezier_ease(EASE_DEFAULT[0], EASE_DEFAULT[1], EASE_DEFAULT[2], EASE_DEFAULT[3], k)
                }
                a.expand + (b.expand - a.expand) * k
            }
        }
    }
    /// It is wider by `by` px@1080: at all times, with `key` (or when its states are keyed) at `t`.
    pub fn set_expand(&mut self, t: Time, by: f32, key: bool) {
        if !key && !self.animated() {
            self.states.iter_mut().for_each(|s| s.expand = by);
            return;
        }
        let points = self.at(t);
        self.set_at(t, points, true);
        if let Ok(i) = self.states.binary_search_by_key(&t, |s| s.t) {
            self.states[i].expand = by
        }
    }
    /// The outline at `t` becomes `points`; a still one without `key` is replaced, an animated one gets a state there.
    pub fn set_at(&mut self, t: Time, points: Vec<VPoint>, key: bool) {
        if !key && !self.animated() {
            let (at, expand) = self.states.first().map_or((Time::ZERO, 0.0), |s| (s.t, s.expand));
            self.states = vec![VState { t: at, points, expand, ..Default::default() }];
            return;
        }
        let expand = self.expand_at(t);
        match self.states.binary_search_by_key(&t, |s| s.t) {
            Ok(i) => self.states[i].points = points,
            Err(i) => {
                let interp = i.checked_sub(1).map_or(Interp::Linear, |j| self.states[j].interp);
                self.states.insert(i, VState { t, interp, points, expand })
            }
        }
    }
    /// Why it cannot be drawn.
    pub fn error(&self) -> Option<String> {
        let n = self.states.first().map_or(0, |s| s.points.len());
        let least = if self.open { 2 } else { 3 };
        if self.states.is_empty() || n < least {
            return Some(format!("an outline has at least {least} points, this one has {n}"));
        }
        if n > MAX_POINTS {
            return Some(format!("an outline has at most {MAX_POINTS} points, this one has {n}: simplify it"));
        }
        if self.states.len() > MAX_STATES {
            return Some(format!("an outline has at most {MAX_STATES} keyed states, this one has {}", self.states.len()));
        }
        if self.states.iter().any(|s| s.points.len() != n) {
            return Some("every keyed state of an outline has the same number of points".into());
        }
        if self.states.windows(2).any(|w| w[0].t >= w[1].t) {
            return Some("the keyed states of an outline are not in order".into());
        }
        if !self.states.iter().flat_map(|s| &s.points).all(VPoint::finite) {
            return Some("a point of an outline is not a number, too far away, or has a negative feather".into());
        }
        if !self.states.iter().all(|s| s.expand.is_finite() && s.expand.abs() <= EXPAND) {
            return Some(format!("an outline is at most {EXPAND} px wider or narrower than its points"));
        }
        (!(self.opacity.is_finite() && (0.0..=1.0).contains(&self.opacity))).then(|| "the opacity of an outline is 0 to 1".into())
    }
    /// Keeps what can be drawn. None: nothing.
    pub fn repaired(mut self) -> Option<VShape> {
        self.states.sort_by_key(|s| s.t);
        self.states.dedup_by_key(|s| s.t);
        self.states.truncate(MAX_STATES);
        for s in &mut self.states {
            s.points.retain(VPoint::finite);
            s.points.truncate(MAX_POINTS);
            s.expand = if s.expand.is_finite() { s.expand.clamp(-EXPAND, EXPAND) } else { 0.0 };
        }
        let n = self.states.first()?.points.len();
        self.states.retain(|s| s.points.len() == n);
        if !(self.opacity.is_finite() && (0.0..=1.0).contains(&self.opacity)) {
            self.opacity = 1.0
        }
        self.error().is_none().then_some(self)
    }
}

// ------------------------------------------------------------------ ready-made outlines
/// Handle length of a quarter circle.
const ARC: f32 = 0.552_284_8;
/// An ellipse about `c` with half extents `r` (0..1 of the frame).
pub fn ellipse(c: [f32; 2], r: [f32; 2]) -> Vec<VPoint> {
    [[0.0f32, -1.0f32], [1.0, 0.0], [0.0, 1.0], [-1.0, 0.0]]
        .iter()
        .map(|d| {
            let at = |x: f32, y: f32| [c[0] + x * r[0], c[1] + y * r[1]];
            // clockwise: the tangent is the direction turned by a quarter
            let t = [-d[1] * ARC, d[0] * ARC];
            VPoint { p: at(d[0], d[1]), h_in: at(d[0] - t[0], d[1] - t[1]), h_out: at(d[0] + t[0], d[1] + t[1]), feather: [0.0; 2] }
        })
        .collect()
}
pub fn rectangle(c: [f32; 2], r: [f32; 2]) -> Vec<VPoint> {
    [[-1.0f32, -1.0f32], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]]
        .iter()
        .map(|d| VPoint::corner(c[0] + d[0] * r[0], c[1] + d[1] * r[1]))
        .collect()
}
/// Smooth handles through the points of an outline (a Catmull-Rom curve).
pub fn smoothed(points: &[[f32; 2]], open: bool) -> Vec<VPoint> {
    let n = points.len();
    (0..n)
        .map(|i| {
            let p = points[i];
            let near = |k: isize| {
                let j = i as isize + k;
                if open { points[j.clamp(0, n as isize - 1) as usize] } else { points[j.rem_euclid(n as isize) as usize] }
            };
            let (a, b) = (near(-1), near(1));
            let t = [(b[0] - a[0]) / 6.0, (b[1] - a[1]) / 6.0];
            VPoint { p, h_in: [p[0] - t[0], p[1] - t[1]], h_out: [p[0] + t[0], p[1] + t[1]], feather: [0.0; 2] }
        })
        .collect()
}
/// Points of a uniform cubic B-spline as points of curves, the same outline to the last bit of its formula: the spline goes near its points, not
/// through them, and bends evenly. Feathers follow. An open one begins and ends at its ends.
pub fn b_spline(points: &[VPoint], open: bool) -> Vec<VPoint> {
    let n = points.len() as isize;
    if n < 2 {
        return points.to_vec();
    }
    let at = |i: isize, f: fn(&VPoint) -> [f32; 2]| -> [f64; 2] {
        let v = if !open {
            f(&points[i.rem_euclid(n) as usize])
        } else if i < 0 || i >= n {
            // the point beyond an end mirrors the one before it: the curve reaches the end itself
            let (e, b) = if i < 0 { (0, 1) } else { (n - 1, n - 2) };
            let (e, b) = (f(&points[e as usize]), f(&points[b as usize]));
            [2.0 * e[0] - b[0], 2.0 * e[1] - b[1]]
        } else {
            f(&points[i as usize])
        };
        v.map(f64::from)
    };
    let mix = |w: [f64; 3], i: isize, f: fn(&VPoint) -> [f32; 2]| {
        let v = [at(i - 1, f), at(i, f), at(i + 1, f)];
        [0, 1].map(|c| ((w[0] * v[0][c] + w[1] * v[1][c] + w[2] * v[2][c]) / 6.0) as f32)
    };
    (0..n).map(|i| VPoint { p: mix([1.0, 4.0, 1.0], i, |q| q.p), h_in: mix([2.0, 4.0, 0.0], i, |q| q.p), h_out: mix([0.0, 4.0, 2.0], i, |q| q.p), feather: mix([1.0, 4.0, 1.0], i, |q| q.feather) }).collect()
}
/// Inserts a point into the segment after point `i` at `k` (0..1) without changing the outline.
pub fn split(points: &[VPoint], i: usize, k: f32) -> Vec<VPoint> {
    let n = points.len();
    let (a, b) = (points[i], points[(i + 1) % n]);
    let m = |x: [f32; 2], y: [f32; 2]| [x[0] + (y[0] - x[0]) * k, x[1] + (y[1] - x[1]) * k];
    let (p01, p12, p23) = (m(a.p, a.h_out), m(a.h_out, b.h_in), m(b.h_in, b.p));
    let (q0, q1) = (m(p01, p12), m(p12, p23));
    let mid = VPoint { p: m(q0, q1), h_in: q0, h_out: q1, feather: m(a.feather, b.feather) };
    let mut out = points.to_vec();
    out[i].h_out = p01;
    out[(i + 1) % n].h_in = p23;
    out.insert(i + 1, mid);
    out
}
/// A point of the cubic from `a` to `b`.
pub fn cubic(a: [f64; 2], h1: [f64; 2], h2: [f64; 2], b: [f64; 2], t: f64) -> [f64; 2] {
    let s = 1.0 - t;
    let w = [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
    [0, 1].map(|k| a[k] * w[0] + h1[k] * w[1] + h2[k] * w[2] + b[k] * w[3])
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn states_are_mixed_point_by_point() {
        let mut s = VShape::new(1, rectangle([0.5, 0.5], [0.1, 0.1]));
        s.set_at(Time::SECOND, rectangle([0.7, 0.5], [0.1, 0.2]), true);
        assert!(s.animated() && s.error().is_none());
        let m = s.at(Time(FLICKS / 2));
        assert!((m[0].p[0] - 0.5).abs() < 1e-6 && (m[0].p[1] - 0.35).abs() < 1e-6, "{:?}", m[0]);
        assert_eq!(s.at(Time::SECOND * 5), s.states[1].points);
        s.states[0].interp = Interp::Hold;
        assert_eq!(s.at(Time(FLICKS / 2)), s.states[0].points);
        // a moment of its own
        s.set_at(Time(FLICKS / 2), rectangle([0.2, 0.2], [0.1, 0.1]), false);
        assert_eq!((s.states.len(), s.states[1].interp), (3, Interp::Hold));
    }
    #[test]
    fn splitting_keeps_the_outline() {
        let e = ellipse([0.5, 0.5], [0.3, 0.2]);
        let s = split(&e, 3, 0.3);
        assert_eq!(s.len(), 5);
        let at = |v: &[VPoint], i: usize, k: f64| {
            let (a, b) = (v[i], v[(i + 1) % v.len()]);
            cubic(a.p.map(f64::from), a.h_out.map(f64::from), b.h_in.map(f64::from), b.p.map(f64::from), k)
        };
        for k in 0..=10 {
            let k = k as f64 / 10.0;
            let (x, y) = (at(&e, 3, k * 0.3), at(&s, 3, k));
            assert!((x[0] - y[0]).abs() < 1e-6 && (x[1] - y[1]).abs() < 1e-6);
            let (x, y) = (at(&e, 3, 0.3 + k * 0.7), at(&s, 4, k));
            assert!((x[0] - y[0]).abs() < 1e-6 && (x[1] - y[1]).abs() < 1e-6);
        }
    }
    #[test]
    fn damage_is_repaired_or_dropped() {
        let mut s = VShape::new(1, rectangle([0.5, 0.5], [0.1, 0.1]));
        s.opacity = f32::NAN;
        s.states.push(VState { t: Time(-5), points: vec![VPoint::corner(0.0, 0.0)], ..Default::default() });
        assert!(s.error().is_some());
        assert!(s.clone().repaired().is_none(), "the first state has one point");
        s.states[1].points = rectangle([0.1, 0.1], [0.1, 0.1]);
        let r = s.repaired().unwrap();
        assert!(r.error().is_none() && r.states[0].t == Time(-5));
    }
}
