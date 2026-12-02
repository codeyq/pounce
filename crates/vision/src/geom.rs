//! Plane geometry: homographies, editable poses, window regions, boxes.
use pn_base::Time;
pub use pn_color::Mat3;
use pn_model::schemas::{self, wp};
use pn_model::{Window, WindowType};
use serde::{Deserialize, Serialize};

/// A point. Normalized picture coordinates unless the name says `px`.
pub type P2 = [f64; 2];

pub fn dist(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

// ------------------------------------------------------------------ homographies
pub fn apply(m: &Mat3, p: P2) -> P2 {
    let v = m.apply([p[0], p[1], 1.0]);
    let w = if v[2].abs() < 1e-12 { 1e-12f64.copysign(v[2]) } else { v[2] };
    [v[0] / w, v[1] / w]
}
/// Row-major 2 x 2 derivative of `apply(m, .)` at `p`.
pub fn jacobian(m: &Mat3, p: P2) -> [f64; 4] {
    let a = &m.0;
    let v = m.apply([p[0], p[1], 1.0]);
    let w = if v[2].abs() < 1e-12 { 1e-12f64.copysign(v[2]) } else { v[2] };
    let (x, y) = (v[0] / w, v[1] / w);
    [(a[0] - x * a[6]) / w, (a[1] - x * a[7]) / w, (a[3] - y * a[6]) / w, (a[4] - y * a[7]) / w]
}
pub fn translation(t: P2) -> Mat3 {
    Mat3([1.0, 0.0, t[0], 0.0, 1.0, t[1], 0.0, 0.0, 1.0])
}
pub fn scaling(x: f64, y: f64) -> Mat3 {
    Mat3::diag(x, y, 1.0)
}
/// Scaled so that the last element is 1 (projective equality becomes element equality).
pub fn normalized(m: &Mat3) -> Mat3 {
    let k = if m.0[8].abs() < 1e-12 { 1.0 } else { 1.0 / m.0[8] };
    Mat3(m.0.map(|v| v * k))
}
/// `a` after `b`.
pub fn compose(a: &Mat3, b: &Mat3) -> Mat3 {
    normalized(&a.mul(b))
}
pub fn inverse(m: &Mat3) -> Mat3 {
    normalized(&m.inverse())
}
/// The same motion expressed in normalized coordinates of a w x h picture.
pub fn px_to_unit(m: &Mat3, w: f64, h: f64) -> Mat3 {
    normalized(&scaling(1.0 / w, 1.0 / h).mul(m).mul(&scaling(w, h)))
}
pub fn unit_to_px(m: &Mat3, w: f64, h: f64) -> Mat3 {
    normalized(&scaling(w, h).mul(m).mul(&scaling(1.0 / w, 1.0 / h)))
}
/// Similarity x' = [[a, -b], [b, a]] x + t.
pub fn similarity(a: f64, b: f64, t: P2) -> Mat3 {
    Mat3([a, -b, t[0], b, a, t[1], 0.0, 0.0, 1.0])
}
/// Rotation (radians, clockwise on screen), scale and translation about a point.
pub fn about(c: P2, scale: f64, rotation: f64, t: P2) -> Mat3 {
    let (a, b) = (scale * rotation.cos(), scale * rotation.sin());
    Mat3([a, -b, c[0] + t[0] - a * c[0] + b * c[1], b, a, c[1] + t[1] - b * c[0] - a * c[1], 0.0, 0.0, 1.0])
}
pub fn is_finite(m: &Mat3) -> bool {
    m.0.iter().all(|v| v.is_finite())
}

// ------------------------------------------------------------------ pose
/// A plane motion split into parts an editor understands, about a center `c` (pixels, square):
/// `x' = c + pos + scale * R(rotation) * exp([[p, q], [q, -p]]) * d / (1 + persp . d)` with `d = x - c`.
/// Every orientation-preserving homography has exactly one such form.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pose {
    pub pos: P2,
    pub scale: f64,
    /// Radians, clockwise on screen (y points down).
    pub rotation: f64,
    /// Area-preserving deformation: (stretch along x against y, shear), logarithmic.
    pub shear: P2,
    /// Per pixel.
    pub persp: P2,
}
impl Default for Pose {
    fn default() -> Self {
        Pose { pos: [0.0; 2], scale: 1.0, rotation: 0.0, shear: [0.0; 2], persp: [0.0; 2] }
    }
}
/// exp of the traceless symmetric matrix [[p, q], [q, -p]] as [a, b, b, d].
pub(crate) fn sym_exp(p: f64, q: f64) -> [f64; 4] {
    let l = p.hypot(q);
    let (c, k) = (l.cosh(), if l < 1e-6 { 1.0 + l * l / 6.0 } else { l.sinh() / l });
    [c + k * p, k * q, k * q, c - k * p]
}
impl Pose {
    /// The 2 x 2 linear part (without perspective).
    pub fn linear(&self) -> [f64; 4] {
        let (c, s, e) = (self.rotation.cos() * self.scale, self.rotation.sin() * self.scale, sym_exp(self.shear[0], self.shear[1]));
        [c * e[0] - s * e[2], c * e[1] - s * e[3], s * e[0] + c * e[2], s * e[1] + c * e[3]]
    }
    pub fn matrix(&self, c: P2) -> Mat3 {
        let (a, v) = (self.linear(), self.persp);
        let t = [c[0] + self.pos[0], c[1] + self.pos[1]];
        // in centered coordinates: x' = (A d + t (1 + v.d)) / (1 + v.d)
        let m = Mat3([a[0] + t[0] * v[0], a[1] + t[0] * v[1], t[0], a[2] + t[1] * v[0], a[3] + t[1] * v[1], t[1], v[0], v[1], 1.0]);
        normalized(&m.mul(&translation([-c[0], -c[1]])))
    }
    /// None when the matrix mirrors or collapses the plane at `c`.
    pub fn from_matrix(m: &Mat3, c: P2) -> Option<Pose> {
        let m = m.mul(&translation(c));
        let k = m.0[8];
        if !is_finite(&m) || k.abs() < 1e-9 {
            return None;
        }
        let m = m.0.map(|v| v / k);
        let (t, v) = ([m[2], m[5]], [m[6], m[7]]);
        let j = [m[0] - t[0] * v[0], m[1] - t[0] * v[1], m[3] - t[1] * v[0], m[4] - t[1] * v[1]];
        let det = j[0] * j[3] - j[1] * j[2];
        if det <= 1e-12 {
            return None;
        }
        let rotation = (j[2] - j[1]).atan2(j[0] + j[3]);
        let (cs, sn) = (rotation.cos(), rotation.sin());
        let scale = det.sqrt();
        let (a, b, d) = ((cs * j[0] + sn * j[2]) / scale, (cs * j[1] + sn * j[3]) / scale, (-sn * j[1] + cs * j[3]) / scale);
        let ch = ((a + d) * 0.5).max(1.0);
        let l = ch.acosh();
        let k = if l < 1e-5 { 1.0 } else { l / l.sinh() };
        Some(Pose { pos: [t[0] - c[0], t[1] - c[1]], scale, rotation, shear: [(a - d) * 0.5 * k, b * k], persp: v })
    }
}

/// What tracking does to a grading window at `t`: the point it turns about and the motion, in picture heights (x times the aspect).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Tracked {
    pub center: P2,
    pub pose: Pose,
}
impl Tracked {
    pub fn of(w: &Window, t: Time, aspect: f64) -> Tracked {
        let (s, p) = (schemas::window(), &w.params);
        let (c, tp) = (p.v2(s, wp::CENTER, t), p.v2(s, wp::TRACK_POS, t));
        let (sh, v) = (p.v2(s, wp::TRACK_SHEAR, t), p.v2(s, wp::TRACK_PERSP, t));
        let center = match w.kind {
            WindowType::Polygon | WindowType::Bezier => {
                let pts: Vec<P2> = w.points_at(t).iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
                let poly = if w.kind == WindowType::Bezier { flatten_bezier(&pts) } else { pts };
                let n = poly.len().max(1) as f64;
                poly.iter().fold([0.0, 0.0], |a, q| [a[0] + q[0] * aspect / n, a[1] + q[1] / n])
            }
            _ => [c.x as f64 * aspect, c.y as f64],
        };
        let pose = Pose {
            pos: [tp.x as f64 * aspect, tp.y as f64],
            scale: (p.f(s, wp::TRACK_SCALE, t) as f64).max(1e-4),
            rotation: (p.f(s, wp::TRACK_ROTATION, t) as f64).to_radians(),
            shear: [sh.x as f64, sh.y as f64],
            persp: [v.x as f64, v.y as f64],
        };
        Tracked { center, pose }
    }
    /// Nothing but shift, size and angle.
    pub fn plain(&self) -> bool {
        self.pose.shear == [0.0; 2] && self.pose.persp == [0.0; 2]
    }
    pub fn matrix(&self) -> Mat3 {
        self.pose.matrix(self.center)
    }
    /// From where shift, size and angle alone bring a point of the window to where it is seen: places of the frame, 0..1. The last row is positive on the
    /// side of the horizon on which the window is. None: there is nothing to add.
    pub fn warp(&self, aspect: f64) -> Option<Mat3> {
        if self.plain() {
            return None;
        }
        let m = self.matrix().mul(&Pose { shear: [0.0; 2], persp: [0.0; 2], ..self.pose }.matrix(self.center).inverse());
        let m = scaling(1.0 / aspect, 1.0).mul(&m).mul(&scaling(aspect, 1.0));
        let k = m.apply([(self.center[0] + self.pose.pos[0]) / aspect, self.center[1] + self.pose.pos[1], 1.0])[2];
        let m = Mat3(m.0.map(|v| v / k));
        is_finite(&m).then_some(m)
    }
}
// ------------------------------------------------------------------ regions
/// The part of the picture a tracker looks at. Normalized coordinates; half extents are fractions of the picture width and height,
/// rotation is in radians in square pixels, like grading windows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Region {
    Full,
    Ellipse { center: P2, size: P2, rotation: f64 },
    Rect { center: P2, size: P2, rotation: f64 },
    Polygon(Vec<P2>),
}
impl Region {
    /// What a grading window covers at `t`, tracking included (what is seen is what gets tracked).
    pub fn of_window(w: &Window, t: Time, aspect: f64) -> Region {
        let (s, p) = (schemas::window(), &w.params);
        let (c, sz, tp) = (p.v2(s, wp::CENTER, t), p.v2(s, wp::SIZE, t), p.v2(s, wp::TRACK_POS, t));
        let (ts, tr) = (p.f(s, wp::TRACK_SCALE, t) as f64, (p.f(s, wp::TRACK_ROTATION, t) as f64).to_radians());
        let center = [(c.x + tp.x) as f64, (c.y + tp.y) as f64];
        let size = [sz.x as f64 * ts, sz.y as f64 * ts];
        let rotation = (p.f(s, wp::ROTATION, t) as f64).to_radians() + tr;
        if let Some(m) = Tracked::of(w, t, aspect).warp(aspect) {
            // an outline that is tilted is no ellipse and no rectangle: its points, as they are seen
            let flat = Window { params: { let mut q = p.clone(); q.reset("track_shear"); q.reset("track_persp"); q }, ..w.clone() };
            let region = Region::of_window(&flat, t, aspect);
            if matches!(region, Region::Full) {
                return region;
            }
            // (what is past the horizon is not seen)
            let seen = region.outline_px(aspect, 1.0).into_iter().map(|q| [q[0] / aspect, q[1]]).filter(|q| m.apply([q[0], q[1], 1.0])[2] > 1e-3);
            return Region::Polygon(seen.map(|q| apply(&m, q)).collect());
        }
        match w.kind {
            WindowType::Circle => Region::Ellipse { center, size, rotation },
            WindowType::Linear => Region::Rect { center, size, rotation },
            WindowType::Gradient | WindowType::Matte | WindowType::Unknown => Region::Full,
            WindowType::Polygon | WindowType::Bezier => {
                let pts: Vec<P2> = w.points_at(t).iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
                let poly = if w.kind == WindowType::Bezier { flatten_bezier(&pts) } else { pts };
                if poly.len() < 3 {
                    return Region::Full;
                }
                let n = poly.len() as f64;
                let m = poly.iter().fold([0.0, 0.0], |a, q| [a[0] + q[0] / n, a[1] + q[1] / n]);
                let move_to = about([m[0] * aspect, m[1]], ts, tr, [tp.x as f64 * aspect, tp.y as f64]);
                Region::Polygon(
                    poly.iter()
                        .map(|q| {
                            let r = apply(&move_to, [q[0] * aspect, q[1]]);
                            [r[0] / aspect, r[1]]
                        })
                        .collect(),
                )
            }
        }
    }
    /// Outline in pixels of a w x h picture.
    pub fn outline_px(&self, w: f64, h: f64) -> Vec<P2> {
        let place = |center: &P2, rotation: f64, d: P2| {
            let (c, s) = (rotation.cos(), rotation.sin());
            [center[0] * w + d[0] * c - d[1] * s, center[1] * h + d[0] * s + d[1] * c]
        };
        match self {
            Region::Full => vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]],
            Region::Ellipse { center, size, rotation } => (0..64)
                .map(|i| {
                    let a = i as f64 * std::f64::consts::TAU / 64.0;
                    place(center, *rotation, [a.cos() * size[0] * w, a.sin() * size[1] * h])
                })
                .collect(),
            Region::Rect { center, size, rotation } => [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .iter()
                .map(|(x, y)| place(center, *rotation, [x * size[0] * w, y * size[1] * h]))
                .collect(),
            Region::Polygon(p) => p.iter().map(|q| [q[0] * w, q[1] * h]).collect(),
        }
    }
    /// Reference point of the motion, the one the renderer transforms windows about: the window center, or the mean of polygon vertices.
    pub fn center(&self) -> P2 {
        match self {
            Region::Full => [0.5, 0.5],
            Region::Ellipse { center, .. } | Region::Rect { center, .. } => *center,
            Region::Polygon(p) => {
                let n = p.len().max(1) as f64;
                p.iter().fold([0.0, 0.0], |a, q| [a[0] + q[0] / n, a[1] + q[1] / n])
            }
        }
    }
}
/// (in handle, vertex, out handle) triples -> closed polyline.
fn flatten_bezier(p: &[P2]) -> Vec<P2> {
    let n = p.len() / 3;
    if n < 2 {
        return vec![];
    }
    let seg = (240 / n).clamp(4, 24);
    let mut out = Vec::with_capacity(n * seg);
    for i in 0..n {
        let (a, b, c, d) = (p[i * 3 + 1], p[i * 3 + 2], p[(i + 1) % n * 3], p[(i + 1) % n * 3 + 1]);
        for k in 0..seg {
            let t = k as f64 / seg as f64;
            let m = 1.0 - t;
            let w = [m * m * m, 3.0 * m * m * t, 3.0 * m * t * t, t * t * t];
            out.push([0, 1].map(|x| a[x] * w[0] + b[x] * w[1] + c[x] * w[2] + d[x] * w[3]));
        }
    }
    out
}
pub fn inside(poly: &[P2], p: P2) -> bool {
    let mut on = false;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + poly.len() - 1) % poly.len()]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            on = !on;
        }
    }
    on
}
pub fn bounds(poly: &[P2]) -> [f64; 4] {
    poly.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])
}
pub fn area(poly: &[P2]) -> f64 {
    (0..poly.len()).map(|i| (poly[i], poly[(i + 1) % poly.len()])).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f64>().abs() * 0.5
}
/// Part of a polygon inside an axis-aligned rectangle [x0, y0, x1, y1] (Sutherland-Hodgman).
pub fn clip(poly: &[P2], r: [f64; 4]) -> Vec<P2> {
    let mut v = poly.to_vec();
    for (axis, limit, sign) in [(0, r[0], 1.0), (0, r[2], -1.0), (1, r[1], 1.0), (1, r[3], -1.0)] {
        let src = std::mem::take(&mut v);
        for i in 0..src.len() {
            let (a, b) = (src[i], src[(i + 1) % src.len()]);
            let (da, db) = ((a[axis] - limit) * sign, (b[axis] - limit) * sign);
            if da >= 0.0 {
                v.push(a);
            }
            if (da >= 0.0) != (db >= 0.0) {
                let k = da / (da - db);
                v.push([a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]);
            }
        }
    }
    v
}

// ------------------------------------------------------------------ boxes
/// Axis-aligned box in normalized coordinates, origin top left.
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Box2 {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Box2 {
    pub const FULL: Box2 = Box2 { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Box2 {
        Box2 { x, y, w, h }
    }
    pub fn centered(c: [f32; 2], w: f32, h: f32) -> Box2 {
        Box2 { x: c[0] - w * 0.5, y: c[1] - h * 0.5, w, h }
    }
    pub fn r(&self) -> f32 {
        self.x + self.w
    }
    pub fn b(&self) -> f32 {
        self.y + self.h
    }
    pub fn center(&self) -> [f32; 2] {
        [self.x + self.w * 0.5, self.y + self.h * 0.5]
    }
    pub fn area(&self) -> f32 {
        self.w.max(0.0) * self.h.max(0.0)
    }
    pub fn intersect(&self, o: &Box2) -> Box2 {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        Box2 { x, y, w: (self.r().min(o.r()) - x).max(0.0), h: (self.b().min(o.b()) - y).max(0.0) }
    }
    pub fn union(&self, o: &Box2) -> Box2 {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Box2 { x, y, w: self.r().max(o.r()) - x, h: self.b().max(o.b()) - y }
    }
    pub fn clamped(&self) -> Box2 {
        self.intersect(&Box2::FULL)
    }
    pub fn contains(&self, p: [f32; 2]) -> bool {
        p[0] >= self.x && p[1] >= self.y && p[0] < self.r() && p[1] < self.b()
    }
    /// Intersection over union.
    pub fn iou(&self, o: &Box2) -> f32 {
        let i = self.intersect(o).area();
        i / (self.area() + o.area() - i).max(1e-9)
    }
    /// Scaled about its center.
    pub fn scaled(&self, k: f32) -> Box2 {
        Box2::centered(self.center(), self.w * k, self.h * k)
    }
    pub fn lerp(&self, o: &Box2, t: f32) -> Box2 {
        let f = |a: f32, b: f32| a + (b - a) * t;
        Box2 { x: f(self.x, o.x), y: f(self.y, o.y), w: f(self.w, o.w), h: f(self.h, o.h) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn near(a: &Mat3, b: &Mat3, tol: f64) -> bool {
        normalized(a).0.iter().zip(normalized(b).0).all(|(x, y)| (x - y).abs() < tol)
    }
    #[test]
    fn pose_round_trips_every_homography() {
        let c = [700.0, 400.0];
        for (i, seed) in (0..200u64).enumerate() {
            let r = |k: u64| ((seed * 7 + k).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40) as f64 / (1u64 << 24) as f64 - 0.5;
            let p = Pose {
                pos: [r(1) * 300.0, r(2) * 300.0],
                scale: (r(3) * 1.5).exp(),
                rotation: r(4) * 5.0,
                shear: [r(5) * 0.8, r(6) * 0.8],
                persp: [r(7) * 1e-3, r(8) * 1e-3],
            };
            let m = p.matrix(c);
            let q = Pose::from_matrix(&m, c).unwrap();
            assert!(near(&m, &q.matrix(c), 1e-7), "{i}");
            assert!((p.scale - q.scale).abs() < 1e-9 && (p.rotation - q.rotation).abs() < 1e-9 && dist(p.pos, q.pos) < 1e-7, "{p:?} {q:?}");
            assert!(dist(p.shear, q.shear) < 1e-6 && dist(p.persp, q.persp) < 1e-9);
            // the analytic derivative agrees with differences
            let (x, e) = ([650.0, 380.0], 1e-4);
            let j = jacobian(&m, x);
            let (a, b) = (apply(&m, [x[0] + e, x[1]]), apply(&m, [x[0] - e, x[1]]));
            assert!((j[0] - (a[0] - b[0]) / (2.0 * e)).abs() < 1e-5 && (j[2] - (a[1] - b[1]) / (2.0 * e)).abs() < 1e-5);
        }
        assert!(Pose::from_matrix(&Mat3::diag(-1.0, 1.0, 1.0), [0.0; 2]).is_none());
    }
    #[test]
    fn rotation_is_clockwise_on_screen() {
        let m = about([0.0, 0.0], 1.0, std::f64::consts::FRAC_PI_2, [0.0, 0.0]);
        let p = apply(&m, [1.0, 0.0]);
        assert!(dist(p, [0.0, 1.0]) < 1e-12);
        assert!((Pose::from_matrix(&m, [0.0, 0.0]).unwrap().rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
    }
    #[test]
    fn polygons() {
        let sq = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        assert!((area(&sq) - 100.0).abs() < 1e-12 && inside(&sq, [5.0, 5.0]) && !inside(&sq, [11.0, 5.0]));
        assert!((area(&clip(&sq, [5.0, -5.0, 20.0, 5.0])) - 25.0).abs() < 1e-12);
        let e = Region::Ellipse { center: [0.5, 0.5], size: [0.1, 0.2], rotation: 0.3 };
        let want = std::f64::consts::PI * 0.1 * 1920.0 * 0.2 * 1080.0;
        assert!((area(&e.outline_px(1920.0, 1080.0)) / want - 1.0).abs() < 0.003);
    }
    #[test]
    fn boxes() {
        let (a, b) = (Box2::new(0.0, 0.0, 0.5, 0.5), Box2::new(0.25, 0.0, 0.5, 0.5));
        assert!((a.iou(&b) - 1.0 / 3.0).abs() < 1e-6);
        assert_eq!(a.scaled(2.0).clamped(), Box2::new(0.0, 0.0, 0.75, 0.75));
    }
}
