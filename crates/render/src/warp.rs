//! Colour warps (color-mesh-warp, color-spaces.md 4.9): points of a plane of colours are taken to others, pins stay, and what lies between follows smoothly.
//! Two planes of Oklab, by shares of the lightness so that the same colour in more light is the same point: hue and saturation, and chroma along an axis against
//! lightness. The field is solved exactly at the points and baked into a grid, which is the mesh; points that reach less far than the grid can say are drawn as they are.
use pn_base::*;
use pn_color::Mat3;
use parking_lot::Mutex;
use pn_model::*;
use std::sync::{Arc, OnceLock};

/// Vertices of the baked field along each side.
pub const N: usize = 65;
/// A point that reaches less far than this (some meshes) is finer than the grid.
const NEAR: f64 = 0.2;
/// The share of the lightness that is saturation 1: no colour of Rec.709 has as much.
pub const REACH: f64 = 0.8;
/// The lightness at the top of the plane of chroma and lightness (light of 3.4 times white).
pub const TOP: f64 = 1.5;
/// Points of one plane of a node.
pub const MOST: usize = 64;

/// A place of the plane of hue and saturation (turn, 0..1) as it lies in the plane.
pub fn polar(hs: [f32; 2]) -> [f64; 2] {
    let a = hs[0] as f64 * std::f64::consts::TAU;
    [hs[1] as f64 * a.cos(), hs[1] as f64 * a.sin()]
}
/// A place of the plane of chroma (-1 to 1 along the axis) and lightness (0 to `TOP`).
pub fn upright(cl: [f32; 2]) -> [f64; 2] {
    [cl[0] as f64, cl[1] as f64 / TOP * 2.0 - 1.0]
}
fn place(p: WarpPlane, v: [f32; 2]) -> [f64; 2] {
    if p == WarpPlane::HueSat { polar(v) } else { upright(v) }
}
/// Wendland's function of compact support: smooth, 1 in the middle, nothing from 1 on.
fn bump(r: f64) -> f64 {
    if r >= 1.0 { 0.0 } else { (1.0 - r).powi(4) * (4.0 * r + 1.0) }
}
struct Source {
    at: [f64; 2],
    range: f64,
    w: [f64; 2],
}
impl Source {
    fn near(&self) -> bool {
        self.range < NEAR
    }
}
/// The field of some points.
pub struct Field {
    sources: Vec<Source>,
    /// How much of the way the points go: all of it, or as far as nothing folds over.
    pub share: f64,
}
impl Default for Field {
    fn default() -> Field {
        Field { sources: vec![], share: 1.0 }
    }
}
/// A colour that moves past its neighbours comes out on the other side of them: what is left of an area is at least this.
const LEAST: f64 = 0.05;
/// And the colours of no place go apart faster than this.
const STEEPEST: f64 = 1.5;
impl Field {
    /// `smooth`: how much wider every point reaches, 0..1. None: nothing moves.
    pub fn new(plane: WarpPlane, points: &[WarpPoint], smooth: f64) -> Option<Field> {
        let mut pts: Vec<([f64; 2], [f64; 2], f64)> = vec![];
        for p in points.iter().filter(|p| p.plane == plane).take(MOST) {
            let a = place(plane, p.from);
            let b = if p.pin { a } else { place(plane, p.to) };
            let d = [b[0] - a[0], b[1] - a[1]];
            // wide enough that nothing folds over: what is next to a point that moves moves nearly as far
            let range = (p.range as f64 * (1.0 + 2.0 * smooth)).max(2.5 * d[0].hypot(d[1])).max(0.02);
            // (a later point at the same place is meant instead)
            pts.retain(|x| (x.0[0] - a[0]).hypot(x.0[1] - a[1]) > 1e-4);
            pts.push((a, d, range))
        }
        if pts.iter().all(|p| p.1 == [0.0; 2]) {
            return None;
        }
        // a grey stays one
        if plane == WarpPlane::HueSat && !pts.iter().any(|p| p.0[0].hypot(p.0[1]) < 1e-3) {
            let r = pts.iter().map(|p| p.2).fold(0.1, f64::max);
            pts.push(([0.0; 2], [0.0; 2], r))
        }
        let n = pts.len();
        let mut m: Vec<Vec<f64>> = (0..n)
            .map(|i| {
                let mut row: Vec<f64> = (0..n).map(|j| bump((pts[i].0[0] - pts[j].0[0]).hypot(pts[i].0[1] - pts[j].0[1]) / pts[j].2)).collect();
                row.extend(pts[i].1);
                row
            })
            .collect();
        // by elimination, the largest first
        for c in 0..n {
            let best = (c..n).max_by(|a, b| m[*a][c].abs().total_cmp(&m[*b][c].abs())).unwrap_or(c);
            m.swap(c, best);
            let d = m[c][c];
            if d.abs() < 1e-9 {
                continue;
            }
            let row = m[c].clone();
            for (i, r) in m.iter_mut().enumerate().filter(|(i, _)| *i != c) {
                let k = r[c] / d;
                if k != 0.0 && i != c {
                    r.iter_mut().zip(&row).for_each(|(a, b)| *a -= k * b)
                }
            }
        }
        let w = |i: usize| {
            let d = m[i][i];
            if d.abs() < 1e-9 { [0.0; 2] } else { [m[i][n] / d, m[i][n + 1] / d] }
        };
        let sources = pts.iter().enumerate().map(|(i, p)| Source { at: p.0, range: p.2, w: w(i) }).collect();
        let mut f = Field { sources, share: 1.0 };
        f.share = f.most();
        Some(f)
    }
    /// How a place's surroundings change: the derivatives of the field.
    fn slope(&self, p: [f64; 2]) -> [f64; 4] {
        self.sources.iter().fold([0.0; 4], |o, s| {
            let (x, y) = (p[0] - s.at[0], p[1] - s.at[1]);
            let r = x.hypot(y) / s.range;
            // of (1 - r)^4 (4 r + 1): -20 r (1 - r)^3
            let k = if r >= 1.0 { 0.0 } else { -20.0 * (1.0 - r).powi(3) / (s.range * s.range) };
            [o[0] + k * x * s.w[0], o[1] + k * y * s.w[0], o[2] + k * x * s.w[1], o[3] + k * y * s.w[1]]
        })
    }
    /// As far as all of it can go.
    fn most(&self) -> f64 {
        const M: usize = 97;
        const FINE: usize = 25;
        let at = |i: usize| i as f64 / (M - 1) as f64 * 2.4 - 1.2;
        let mut share = 1.0f64;
        let mut look = |p: [f64; 2]| {
            let j = self.slope(p);
            let (trace, det) = (j[0] + j[3], j[0] * j[3] - j[1] * j[2]);
            let steep = j.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            if steep * share > STEEPEST {
                share = STEEPEST / steep
            }
            // 1 + s trace + s s det, from 1 on down
            let left = |s: f64| 1.0 + s * trace + s * s * det;
            if left(share) < LEAST {
                let (mut lo, mut hi) = (0.0, share);
                for _ in 0..30 {
                    let m = (lo + hi) * 0.5;
                    if left(m) < LEAST { hi = m } else { lo = m }
                }
                share = lo
            }
        };
        (0..M * M).for_each(|i| look([at(i % M), at(i / M)]));
        // (and where it changes between these places)
        for s in self.sources.iter().filter(|s| s.near()) {
            let by = |i: usize| (i as f64 / (FINE - 1) as f64 * 2.0 - 1.0) * s.range;
            (0..FINE * FINE).for_each(|i| look([s.at[0] + by(i % FINE), s.at[1] + by(i / FINE)]))
        }
        share
    }
    /// How far a place moves.
    pub fn at(&self, p: [f64; 2]) -> [f64; 2] {
        self.of(p, |_| true)
    }
    fn of(&self, p: [f64; 2], which: impl Fn(&Source) -> bool) -> [f64; 2] {
        self.sources.iter().filter(|s| which(s)).fold([0.0; 2], |o, s| {
            let k = self.share * bump((p[0] - s.at[0]).hypot(p[1] - s.at[1]) / s.range);
            [o[0] + k * s.w[0], o[1] + k * s.w[1]]
        })
    }
    /// The grid of what reaches far (nothing: there is none), and what does not: place, 1 / range, how far it goes.
    fn baked(&self) -> Baked {
        let at = |i: usize| i as f64 / (N - 1) as f64 * 2.0 - 1.0;
        let mut grid = vec![];
        if self.sources.iter().any(|s| !s.near() && s.w != [0.0; 2]) {
            grid.reserve(N * N * 2);
            for y in 0..N {
                for x in 0..N {
                    grid.extend(self.of([at(x), at(y)], |s| !s.near()).map(|v| v as f32))
                }
            }
        }
        let near = self.sources.iter().filter(|s| s.near() && s.w != [0.0; 2]).map(|s| [s.at[0], s.at[1], 1.0 / s.range, s.w[0] * self.share, s.w[1] * self.share].map(|v| v as f32)).collect();
        Baked { grid, near, share: self.share }
    }
}
/// A field for the shader, with how much of its way it goes.
struct Baked {
    grid: Vec<f32>,
    near: Vec<[f32; 5]>,
    share: f64,
}
/// Of both planes.
type Planes = [Option<Baked>; 2];
/// Solved once for the same points: what is drawn frame by frame only has its strength.
fn solved(points: &[WarpPoint], smooth: f64) -> Arc<Planes> {
    const KEPT: usize = 16;
    type Kept = Vec<(Vec<WarpPoint>, f64, Arc<Planes>)>;
    static ALL: OnceLock<Mutex<Kept>> = OnceLock::new();
    let all = || ALL.get_or_init(Default::default).lock();
    {
        let mut v = all();
        if let Some(i) = v.iter().position(|x| x.1 == smooth && x.0 == points) {
            let x = v.remove(i);
            let b = x.2.clone();
            v.push(x);
            return b;
        }
    }
    let b: Arc<Planes> = Arc::new([WarpPlane::HueSat, WarpPlane::ChromaLuma].map(|p| Field::new(p, points, smooth).map(|f| f.baked())));
    let mut v = all();
    if v.len() >= KEPT {
        v.remove(0);
    }
    v.push((points.to_vec(), smooth, b.clone()));
    b
}
/// What a node warps at a moment, for the shader: the matrices to the cones of Oklab and back, then the field of each plane: its grid, then what is
/// finer. `spare` of the node: where it begins, what there is (1 the grid of hue and saturation, 2 that of chroma and lightness, 4 and 8 what is finer), the axis of the
/// second. None: nothing.
pub(crate) fn bake(n: &Node, t: Time, to: &Mat3, o: &mut Vec<f32>, warnings: &mut Vec<String>) -> Option<[f32; 4]> {
    if n.warp.is_empty() {
        return None;
    }
    let s = schemas::node();
    let f = |i: usize| n.params.f(s, i, t) as f64;
    let (share, smooth) = (f(schemas::np::WARP_MIX) / 100.0, (f(schemas::np::WARP_SMOOTH) / 100.0).clamp(0.0, 1.0));
    if share <= 0.0 {
        return None;
    }
    let fields = solved(&n.warp, smooth);
    if fields.iter().all(Option::is_none) {
        return None;
    }
    let far = fields.iter().flatten().map(|f| f.share).fold(1.0, f64::min);
    if far < 0.995 {
        warnings.push(format!("a warp goes {:.0} % of its way: further colours would fold over each other (a wider range, smoothing or fewer pins near by let it go on)", far * 100.0))
    }
    let at = o.len();
    o.extend(to.0.iter().chain(&to.inverse().0).map(|v| *v as f32));
    let mut which = 0;
    for (i, x) in fields.iter().enumerate() {
        let Some(x) = x else { continue };
        if !x.grid.is_empty() {
            o.extend(x.grid.iter().map(|v| (*v as f64 * share) as f32));
            which |= 1 << i
        }
        if !x.near.is_empty() {
            o.push(x.near.len() as f32);
            o.extend(x.near.iter().flat_map(|s| [s[0], s[1], s[2], (s[3] as f64 * share) as f32, (s[4] as f64 * share) as f32]));
            which |= 4 << i
        }
    }
    let a = f(schemas::np::WARP_AXIS).to_radians();
    Some([at as f32, which as f32, a.cos() as f32, a.sin() as f32])
}
/// Oklab of light of Rec.709: lightness and the hue plane.
pub fn oklab(rgb: [f64; 3]) -> [f64; 3] {
    let c = crate::grade::OK_CONES.apply(rgb).map(f64::cbrt);
    [
        0.2104542553 * c[0] + 0.7936177850 * c[1] - 0.0040720468 * c[2],
        1.9779984951 * c[0] - 2.4285922050 * c[1] + 0.4505937099 * c[2],
        0.0259040371 * c[0] + 0.7827717662 * c[1] - 0.8086757660 * c[2],
    ]
}
/// Where a colour (light of Rec.709) lies in the plane of hue and saturation, as a point of a warp says it.
pub fn hue_sat(rgb: [f64; 3]) -> [f32; 2] {
    let [l, a, b] = oklab(rgb);
    let s = if l > 1e-4 { a.hypot(b) / l / REACH } else { 0.0 };
    [(b.atan2(a) / std::f64::consts::TAU).rem_euclid(1.0) as f32, s as f32]
}
/// The same of chroma along an axis (degrees) and lightness.
pub fn chroma_luma(rgb: [f64; 3], axis: f64) -> [f32; 2] {
    let [l, a, b] = oklab(rgb);
    let k = axis.to_radians();
    let x = if l > 1e-4 { (a * k.cos() + b * k.sin()) / l / REACH } else { 0.0 };
    [x as f32, l as f32]
}
/// The colour (light of Rec.709) of a place of the plane of hue and saturation at a lightness.
pub fn color_at(xy: [f64; 2], l: f64) -> [f64; 3] {
    let (a, b) = (xy[0] * REACH * l, xy[1] * REACH * l);
    let c = [l + 0.3963377774 * a + 0.2158037573 * b, l - 0.1055613458 * a - 0.0638541728 * b, l - 0.0894841775 * a - 1.2914855480 * b].map(|v| v * v * v);
    crate::grade::OK_CONES.inverse().apply(c)
}
