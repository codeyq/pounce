//! The steps that the transforms of a configuration are made of. Exact in f64 here; `code` writes the same for the shader (`ocio_run` of fx/ocio.metal), which
//! takes every step as it is: nothing is baked into a table that the configuration does not have itself.
//!
//! Semantics and constants: OpenColorIO 2.5.0 (BSD-3-Clause, Copyright Contributors to the OpenColorIO Project), src/OpenColorIO/ops; the numbers it is
//! held to: tests/ocio.rs.
use crate::aces2::Aces2;
use crate::clf::{Curve, half, unhalf};
use pn_base::*;
use std::sync::Arc;

pub type V = [f64; 3];
#[derive(Clone, Debug)]
pub enum Op {
    /// Rows with an offset.
    Matrix([[f64; 4]; 3]),
    /// Held between, after a scale and an offset.
    Range { scale: f64, offset: f64, min: Option<f64>, max: Option<f64> },
    Curve([Curve; 3]),
    /// A table per channel over `from`..`to`, or over every half float; the way back where the table rises (of one over half floats: `HalfBack`).
    Lut1 { rows: Arc<Vec<[f32; 3]>>, from: [f64; 3], to: [f64; 3], half: bool, back: bool },
    /// The way back of a table over every half float (`rows` as it goes forward), as OpenColorIO finds it.
    HalfBack { rows: Arc<Vec<[f32; 3]>>, inv: Arc<HalfInv> },
    /// Red fastest.
    Lut3 { n: usize, table: Arc<Vec<[f32; 3]>>, from: [f64; 3], to: [f64; 3], tetra: bool },
    Cdl { slope: V, offset: V, power: V, sat: f64, clamp: bool, back: bool },
    /// Red, green, blue, and one for all of them behind (before, on the way back).
    Spline { curves: [Spline; 4], back: bool },
    Fixed { what: Fixed, back: bool },
    /// Linear AP1 to linear RGB of the limiting gamut, 1 = 100 nits.
    Aces2 { model: Arc<Aces2>, back: bool },
    /// A curve of pieces for each channel (none: it is left as it is), as the grading transforms of tones are made.
    Pieces([Arc<Vec<Piece>>; 3]),
    /// GradingHueCurveTransform, or (`back`) its way back.
    Hue { curves: Arc<Hue>, back: bool },
}
/// GradingHueCurveTransform of OpenColorIO 2.5: from RGB to hue, saturation and luma (`hsy`; else the channels are taken as those), eight curves over them,
/// and back to RGB. What it does both ways, every constant and every rule: OpenColorIO 2.5.0, src/OpenColorIO/ops/gradinghuecurve/GradingHueCurveOpCPU.cpp
/// (GradingHueCurveFwdOpCPU::apply, GradingHueCurveRevOpCPU::apply, LogLinConstants), ops/fixedfunction/FixedFunctionOpCPU.cpp (applyRGBToHSY,
/// applyHSYToRGB) and ops/gradingrgbcurve/GradingBSplineCurve.cpp (KnotsCoefs::evalCurve, evalCurveRev, evalCurveRevHue). How the curves are read and
/// fitted: `hue.rs`.
#[derive(Clone, Debug, PartialEq)]
pub struct Hue {
    /// 0 log, 1 linear light (its luma goes through a logarithm while the curves of luma are read), 2 video.
    pub style: u8,
    pub hsy: bool,
    /// hue-hue, hue-sat, hue-lum, lum-sat, sat-sat, lum-lum, sat-lum, hue-fx (HueCurveType of OpenColorTypes.h); empty: the identity of its kind (the hue
    /// itself, a gain of 1, or a shift of 0).
    pub curves: [Spline; 8],
}
/// What the way back of a table over every half float searches (Lut1DOpData::initializeFromForward and InvLut1DRendererHalfCode::updateData of OpenColorIO
/// 2.5.0): the table made monotone (a reversal is held flat), with signs such that both halves rise; of each channel whether it rises (by 0 and 1), the value
/// at +0 where the halves part, and the first and last entries searched of zero and above and of below zero (flat ends are left out).
#[derive(Clone, Debug, PartialEq)]
pub struct HalfInv {
    pub table: Vec<[f32; 3]>,
    pub up: [bool; 3],
    pub bisect: [f32; 3],
    pub ends: [[u32; 4]; 3],
}
impl HalfInv {
    fn of(rows: &[[f32; 3]]) -> HalfInv {
        // 15360 is 1.0, 31743 the largest half below infinity (31744), 32768 is -0, 64511 the least above -infinity (64512)
        let mut t = rows.to_vec();
        let (mut up, mut bisect, mut ends) = ([true; 3], [0.0; 3], [[0; 4]; 3]);
        for c in 0..3 {
            let rise = t[0][c] < t[15360][c];
            let mut prev = t[0][c];
            for r in &mut t[1..=31744] {
                if rise != (r[c] > prev) { r[c] = prev } else { prev = r[c] }
            }
            // (below zero the other way, from +0 on: halves do not overlap)
            let mut prev = t[0][c];
            for r in &mut t[32768..=64512] {
                if rise == (r[c] > prev) { r[c] = prev } else { prev = r[c] }
            }
            let flat_end = |mut e: usize, least: usize| {
                while e > least && t[e - 1][c] == t[e][c] {
                    e -= 1
                }
                e
            };
            let flat_start = |mut s: usize, e: usize| {
                while s < e && t[s + 1][c] == t[s][c] {
                    s += 1
                }
                s
            };
            let (e, ne) = (flat_end(31743, 0), flat_end(64511, 32768));
            ends[c] = [flat_start(0, e), e, flat_start(32768, ne), ne].map(|x| x as u32);
            (up[c], bisect[c]) = (rise, t[0][c]);
            for (i, r) in t.iter_mut().enumerate() {
                if rise == (i >= 32768) {
                    r[c] = -r[c]
                }
            }
        }
        HalfInv { table: t, up, bisect, ends }
    }
    /// FindLutInvHalf: where between `a` and `b` (searched up to `b`, held from `a` to `b`) the value lies, as a half float and what lies between it and the
    /// next. (Of blue below its bisection OpenColorIO 2.5.0 takes red's sign: a slip that only tells where red and blue go opposite ways; not followed.)
    fn find(&self, c: usize, a: usize, b: usize, flip: f64, y: f64) -> f64 {
        let t = &self.table;
        let cv = (y * flip).max(t[a][c] as f64).min(t[b][c] as f64);
        let mut lo = a + t[a..b].partition_point(|r| (r[c] as f64) < cv);
        if lo > a {
            lo -= 1
        }
        let hi = if lo < b { lo + 1 } else { lo };
        let (p, q) = (t[lo][c] as f64, t[hi][c] as f64);
        let d = if q > p { (cv - p) / (q - p) } else { 0.0 };
        let (x0, x1) = (unhalf(lo as u16), unhalf(lo as u16 + 1));
        x0 + d * (x1 - x0)
    }
    fn apply(&self, v: V) -> V {
        std::array::from_fn(|c| {
            let [s, e, ns, ne] = self.ends[c].map(|x| x as usize);
            let flip = if self.up[c] { 1.0 } else { -1.0 };
            if self.up[c] == (v[c] >= self.bisect[c] as f64) { self.find(c, s, e, flip, v[c]) } else { self.find(c, ns, ne, -flip, v[c]) }
        })
    }
}
const LUMA: V = [0.2126, 0.7152, 0.0722];
/// Where saturation of linear light leaves its low part, and its constant (applyRGBToHSY: maxLum, minLum = maxLum * 0.1, k).
const HSY_HI: f64 = 0.01;
const HSY_LO: f64 = 0.001;
const HSY_K: f64 = 0.15;
/// applyRGBToHSY: hue with magenta at 0 (0 to 1), saturation of each style, luma of Rec.709.
fn rgb_hsy(v: V, style: u8) -> V {
    let (lo, hi) = (v[0].min(v[1]).min(v[2]), v[0].max(v[1]).max(v[2]));
    let y: f64 = (0..3).map(|i| LUMA[i] * v[i]).sum();
    let dist: f64 = v.iter().map(|x| (x - y).abs()).sum();
    let s = match style {
        1 => {
            let sum = v[0] + v[1] + v[2];
            let (high, low) = (dist / (0.07 * dist + 1e-6).max(HSY_K + sum), dist * 5.0);
            let a = ((y - HSY_LO) / (HSY_HI - HSY_LO)).clamp(0.0, 1.0);
            (low + a * (high - low)) * 1.4
        }
        0 => dist * 4.0,
        _ => dist * 1.25,
    };
    let mut h = 0.0;
    if lo != hi {
        let d = hi - lo;
        h = if v[0] == hi { 1.0 + (v[1] - v[2]) / d } else if v[1] == hi { 3.0 + (v[2] - v[0]) / d } else { 5.0 + (v[0] - v[1]) / d } * (1.0 / 6.0)
    }
    [h, s, y]
}
/// applyHSYToRGB.
fn hsy_rgb([h, s, y]: V, style: u8) -> V {
    let mut h = h - 1.0 / 6.0;
    if y < 0.0 {
        h += 0.5
    }
    let h = (h - h.floor()) * 6.0;
    let c = [(h - 3.0).abs() - 1.0, 2.0 - (h - 2.0).abs(), 2.0 - (h - 4.0).abs()].map(|x| x.clamp(0.0, 1.0));
    let now: f64 = (0..3).map(|i| LUMA[i] * c[i]).sum();
    let c = c.map(|x| x * y / now);
    let dist: f64 = c.iter().map(|x| (x - y).abs()).sum();
    let gain = match style {
        1 => {
            let sum = c[0] + c[1] + c[2];
            let s = s / 1.4;
            let s1 = (s * (HSY_K + 3.0 * y) / (-s * sum + s * 3.0 * y + dist).max(1e-6)).min(50.0);
            let s0 = s / (dist * 5.0).max(1e-10);
            let a = ((y - HSY_LO) / (HSY_HI - HSY_LO)).clamp(0.0, 1.0);
            if a == 1.0 {
                s1
            } else if a == 0.0 {
                s0
            } else {
                let qa = dist * 5.0 * (1.0 - a) * (sum - 3.0 * y);
                let qb = dist * 5.0 * (1.0 - a) * (HSY_K + 3.0 * y) + dist * a - s * (sum - 3.0 * y);
                let qc = -s * (HSY_K + 3.0 * y);
                let d = (qb * qb - 4.0 * qa * qc).sqrt();
                let g = 2.0 * qc / (-d - qb);
                if g >= 0.0 { g } else { 2.0 * qc / (-d - qb + 2.0 * d) }
            }
        }
        0 => s / (dist * 4.0).max(1e-10),
        _ => s / (dist * 1.25).max(1e-10),
    };
    c.map(|x| y + gain * (x - y))
}
/// Luma of linear light to a logarithm with a line below it, and back (LogLinConstants of GradingHueCurveOpCPU.cpp).
const HUE_SHIFT: f64 = -0.000157849851665374;
fn hue_log(y: f64) -> f64 {
    if y < 0.0041318374739483946 { y * 363.034608563 - 7.0 } else { ((y + HUE_SHIFT) / (0.18 + HUE_SHIFT)).log2() }
}
fn hue_lin(y: f64) -> f64 {
    if y < -5.5 { (y + 7.0) / 363.034608563 } else { y.exp2() * (0.18 + HUE_SHIFT) - HUE_SHIFT }
}
/// evalCurve: where there is no curve, what it is without one.
fn curve_at(c: &Spline, x: f64, none: f64) -> f64 {
    if c.pieces.is_empty() { none } else { c.at(x) }
}
/// evalCurveRevHue: the way back of hue-hue, or of hue-fx (`fx`: what it gives is added to the hue), first brought round into the range of the curve.
fn curve_round_back(c: &Spline, y: f64, fx: bool) -> f64 {
    let Some(last) = c.pieces.last() else { return y };
    let n = c.pieces.len();
    let add = |k: f64| if fx { k } else { 0.0 };
    let t = c.knots[n] - c.knots[n - 1];
    let (lo, hi) = (c.pieces[0][2] + add(c.knots[0]), (last[0] * t + last[1]) * t + last[2] + add(c.knots[n]));
    let y = if y < lo { y + (lo - y).ceil() } else if y > hi { y - (y - hi).ceil() } else { y };
    let mut i = 0;
    while i + 1 < n {
        if y < c.pieces[i + 1][2] + add(c.knots[i + 1]) {
            break;
        }
        i += 1
    }
    let [a, b, k] = c.pieces[i];
    let (b, e) = (b + if fx { 1.0 } else { 0.0 }, k + add(c.knots[i]) - y);
    // (the root; where there is none, the nearest: OpenColorIO gives no number there)
    c.knots[i] + (-2.0 * e) / ((b * b - 4.0 * a * e).max(0.0).sqrt() + b)
}
impl Hue {
    fn apply(&self, v: V, back: bool) -> V {
        let c = &self.curves;
        let lin = self.style == 1;
        let [mut h, mut s, mut y] = if self.hsy { rgb_hsy(v, self.style) } else { v };
        if !back {
            if lin {
                y = hue_log(y)
            }
            let hue_sat = curve_at(&c[1], h, 1.0).max(0.0);
            let mut hue_lum = curve_at(&c[2], h, 1.0).max(0.0);
            h = curve_at(&c[0], h, h);
            s = curve_at(&c[4], s, s).max(0.0);
            let lum_sat = curve_at(&c[3], y, 1.0).max(0.0);
            s *= lum_sat * hue_sat;
            let sat_lum = curve_at(&c[6], s, 1.0).max(0.0);
            y = curve_at(&c[5], y, y);
            if lin {
                y = hue_lin(y)
            }
            // (less where there is little saturation, where the hue is noise; none where there is none, where it has no way back)
            hue_lum = 1.0 - (1.0 - hue_lum) * s.min(1.0);
            // (video shifts as log does on the CPU; the shader of OpenColorIO 2.5.0 scales it as linear: the CPU is followed)
            y = if lin { y * hue_lum * sat_lum } else { y + (hue_lum + sat_lum - 2.0) * 0.1 };
            h -= h.floor();
            h += curve_at(&c[7], h, 0.0);
        } else {
            h = curve_round_back(&c[7], h, true);
            h = curve_round_back(&c[0], h, false);
            h -= h.floor();
            let hue_sat = curve_at(&c[1], h, 1.0).max(0.0);
            let hue_lum = curve_at(&c[2], h, 1.0).max(0.0);
            s = s.max(0.0);
            let sat_lum = curve_at(&c[6], s, 1.0).max(0.0);
            let hue_lum = 1.0 - (1.0 - hue_lum) * s.min(1.0);
            y = if lin { y / (hue_lum * sat_lum).max(0.01) } else { y - (hue_lum + sat_lum - 2.0) * 0.1 };
            if lin {
                y = hue_log(y)
            }
            y = if c[5].pieces.is_empty() { y } else { c[5].back(y) };
            let lum_sat = curve_at(&c[3], y, 1.0).max(0.0);
            if lin {
                y = hue_lin(y)
            }
            s /= (lum_sat * hue_sat).max(0.01);
            s = c[4].back(s).max(0.0);
        }
        if self.hsy { hsy_rgb([h, s, y], self.style) } else { [h, s, y] }
    }
}
/// One stretch of a curve, from where it begins (`lo`) to where the next one does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub lo: f64,
    pub is: Bend,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bend {
    /// a (x - at)^2 + b (x - at) + c
    Quad { at: f64, a: f64, b: f64, c: f64 },
    /// s u + o, where u is the root of a u^2 + b u + e - p x = 0 that rises with x
    Root { p: f64, e: f64, a: f64, b: f64, s: f64, o: f64 },
}
impl Bend {
    pub fn at(&self, x: f64) -> f64 {
        match *self {
            Bend::Quad { at, a, b, c } => {
                let t = x - at;
                (a * t + b) * t + c
            }
            Bend::Root { p, e, a, b, s, o } => {
                let c = e - p * x;
                let d = (b * b - 4.0 * a * c).max(0.0).sqrt();
                s * (-2.0 * c) / (d + b) + o
            }
        }
    }
    /// The same the other way round (it rises).
    fn back(&self) -> Bend {
        match *self {
            Bend::Quad { at, a, b, c } if a == 0.0 => Bend::Quad { at: c, a: 0.0, b: 1.0 / b, c: at },
            Bend::Quad { at, a, b, c } => Bend::Root { p: 1.0, e: c, a, b, s: 1.0, o: at },
            Bend::Root { p, e, a, b, s, o } => Bend::Quad { at: o, a: a / (p * s * s), b: b / (p * s), c: e / p },
        }
    }
}
/// Where a curve of pieces is at x.
pub fn piece_at(v: &[Piece], x: f64) -> f64 {
    match v.iter().rposition(|p| p.lo <= x) {
        Some(i) => v[i].is.at(x),
        None => v.first().map_or(x, |p| p.is.at(x)),
    }
}
/// The curve the other way round: where each piece begins is where it was.
fn pieces_back(v: &[Piece]) -> Result<Vec<Piece>> {
    let out: Vec<Piece> = v.iter().map(|p| Piece { lo: if p.lo == f64::NEG_INFINITY { p.lo } else { p.is.at(p.lo) }, is: p.is.back() }).collect();
    ensure!(out.windows(2).all(|w| w[1].lo >= w[0].lo) && out.iter().all(|p| !p.lo.is_nan()), "a curve of tones that does not rise is not inverted");
    Ok(out)
}
#[derive(Clone, Debug, PartialEq)]
pub enum Fixed {
    /// Width of the hue (1 / radians), 1 - scale, and whether the hue is kept.
    RedMod { width: f64, less: f64, hue: bool },
    Glow { gain: f64, mid: f64 },
    /// Y ^ gamma over Y, with these weights, Y no less than.
    Surround { gamma: f64, luma: V, least: f64 },
    GamutComp { limit: V, threshold: V, power: f64 },
    Hsv,
    XyY,
    UvY,
    Luv,
    Pq,
    /// Mirror, break (in light), power, scale and offset of the gamma; base, log slope and offset, lin slope and offset of the logarithm.
    GammaLog([f64; 10]),
    /// Base, two breaks; two logarithms of log slope, log offset, lin slope, lin offset; the line between them.
    DoubleLog([f64; 13]),
    /// The roll of the white of ACES 1 for a display of another white.
    Roll(f64),
}
/// A quadratic spline with its knots.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spline {
    pub knots: Vec<f64>,
    /// A, B, C of each piece, about its first knot.
    pub pieces: Vec<[f64; 3]>,
}
impl Spline {
    /// Through points with slopes (none, or all 0: they are estimated).
    pub fn new(points: &[[f64; 2]], slopes: &[f64]) -> Result<Spline> {
        let n = points.len();
        ensure!((2..=256).contains(&n), "a curve has {n} points: 2 to 256 are read");
        ensure!(points.iter().flatten().all(|x| x.is_finite()) && points.windows(2).all(|w| w[1][0] > w[0][0]), "the points of a curve go from left to right");
        if points.iter().all(|p| p[0] == p[1]) && slopes.iter().all(|s| *s == 0.0) {
            return Ok(Spline::default());
        }
        let mut s = if slopes.len() == n && slopes.iter().any(|s| *s != 0.0) { slopes.to_vec() } else { Spline::estimated(points) };
        let (mut x, at) = Spline::fitted(points, &s);
        if Spline::steadied(points, &mut s, &at) {
            x = Spline::fitted(points, &s).0
        }
        ensure!(x.knots.iter().chain(x.pieces.iter().flatten()).all(|v| v.is_finite()), "a curve is no function");
        Ok(x)
    }
    fn estimated(p: &[[f64; 2]]) -> Vec<f64> {
        let n = p.len();
        let sec: Vec<f64> = p.windows(2).map(|w| (w[1][1] - w[0][1]) / (w[1][0] - w[0][0])).collect();
        let mut len: Vec<f64> = p.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).collect();
        if n == 2 {
            return vec![sec[0]; 2];
        }
        let mut i = 0;
        loop {
            let mut j = i;
            let mut all = len[i];
            while j < n - 2 && (sec[j + 1] - sec[j]).abs() < 1e-6 {
                all += len[j + 1];
                j += 1
            }
            len[i..=j].fill(all);
            if j + 3 >= n {
                break;
            }
            i = j + 1
        }
        let mut s = vec![0.0];
        s.extend((1..n - 1).map(|k| (len[k] * sec[k] + len[k - 1] * sec[k - 1]) / (len[k] + len[k - 1])));
        s.push((0.5 * (3.0 * sec[n - 2] - s[n - 2])).max(0.01));
        s[0] = (0.5 * (3.0 * sec[0] - s[1])).max(0.01);
        s
    }
    /// The second: for every knot the piece of the points that it stands in (None: it is a point).
    fn fitted(p: &[[f64; 2]], s: &[f64]) -> (Spline, Vec<Option<usize>>) {
        let mut x = Spline { knots: vec![p[0][0]], pieces: vec![] };
        let mut at = vec![None];
        for i in 0..p.len() - 1 {
            let ([a, ya], [b, yb]) = (p[i], p[i + 1]);
            let (dx, sec) = (b - a, (yb - ya) / (b - a));
            if (s[i] + s[i + 1] - 2.0 * sec).abs() < 1e-6 {
                x.pieces.push([0.5 * (s[i + 1] - s[i]) / dx, s[i], ya])
            } else {
                let (u, v) = (s[i] - sec, s[i + 1] - sec);
                let k = match () {
                    _ if u * v >= 0.0 => (a + b) * 0.5,
                    _ if u.abs() > v.abs() => b + u * dx / (s[i + 1] - s[i]),
                    _ => a + v * dx / (s[i + 1] - s[i]),
                };
                let bar = (2.0 * sec - s[i + 1]) + (s[i + 1] - s[i]) * (k - a) / dx;
                let eta = (bar - s[i]) / (k - a);
                x.pieces.push([0.5 * eta, s[i], ya]);
                x.pieces.push([0.5 * (s[i + 1] - bar) / (b - k), bar, ya + s[i] * (k - a) + 0.5 * eta * (k - a) * (k - a)]);
                x.knots.push(k);
                at.push(Some(i))
            }
            x.knots.push(b);
            at.push(None)
        }
        (x, at)
    }
    /// Slopes that would let the curve fall are made less.
    fn steadied(p: &[[f64; 2]], s: &mut [f64], at: &[Option<usize>]) -> bool {
        let mut done = false;
        let (first, _) = Spline::fitted(p, s);
        for (j, i) in at.iter().enumerate().filter_map(|(j, i)| Some((j, (*i)?))) {
            let k = first.knots[j];
            let ([a, ya], [b, yb]) = (p[i], p[i + 1]);
            let bar = (2.0 * (yb - ya) - (k - a) * s[i] - (b - k) * s[i + 1]) / (b - a);
            if bar < 0.0 {
                done = true;
                let sec = (yb - ya) / (b - a);
                let blend = ((k - a) * s[i] + (b - k) * s[i + 1]) / (b - a);
                let aim = (0.01 * 0.5 * (s[i] + s[i + 1])).min(sec);
                let by = (2.0 * sec - aim) / blend;
                s[i] *= by;
                s[i + 1] *= by
            }
        }
        done
    }
    fn at(&self, x: f64) -> f64 {
        let Some(last) = self.pieces.last() else { return x };
        let n = self.pieces.len();
        let (a, b) = (self.knots[0], self.knots[n]);
        if x <= a {
            return (x - a) * self.pieces[0][1] + self.pieces[0][2];
        }
        if x >= b {
            let t = b - self.knots[n - 1];
            return (x - b) * (2.0 * last[0] * t + last[1]) + (last[0] * t + last[1]) * t + last[2];
        }
        let i = (self.knots.partition_point(|k| *k <= x) - 1).min(n - 1);
        let t = x - self.knots[i];
        let p = self.pieces[i];
        (p[0] * t + p[1]) * t + p[2]
    }
    fn back(&self, y: f64) -> f64 {
        let Some(last) = self.pieces.last() else { return y };
        let n = self.pieces.len();
        let (a, b) = (self.knots[0], self.knots[n]);
        let (ya, t) = (self.pieces[0][2], b - self.knots[n - 1]);
        let yb = (last[0] * t + last[1]) * t + last[2];
        if y <= ya {
            let s = self.pieces[0][1];
            return if s.abs() < 1e-5 { a } else { (y - ya) / s + a };
        }
        if y >= yb {
            let s = 2.0 * last[0] * t + last[1];
            return if s.abs() < 1e-5 { b } else { (y - yb) / s + b };
        }
        let i = (0..n).rev().find(|i| self.pieces[*i][2] <= y).unwrap_or(0);
        let [p, q, r] = self.pieces[i];
        let c = r - y;
        let d = (q * q - 4.0 * p * c).max(0.0).sqrt();
        self.knots[i] + (-2.0 * c) / (d + q)
    }
}
fn hue_weight([r, g, b]: V, width: f64) -> f64 {
    let hue = (3f64.sqrt() * (g - b)).atan2(2.0 * r - (g + b));
    let k = hue * width + 2.0;
    let j = k.trunc();
    let t = k - j;
    // the pieces of a cubic B-spline
    let c = match j as i64 {
        0 if k >= 0.0 => [0.25, 0.0, 0.0, 0.0],
        1 => [-0.75, 0.75, 0.75, 0.25],
        2 => [0.75, -1.5, 0.0, 1.0],
        3 => [-0.25, 0.75, -0.75, 0.25],
        _ => return 0.0,
    };
    c[3] + t * (c[2] + t * (c[1] + t * c[0]))
}
fn sat_weight(v: V) -> f64 {
    let (lo, hi) = (v[0].min(v[1]).min(v[2]), v[0].max(v[1]).max(v[2]));
    (hi.max(1e-10) - lo.max(1e-10)) / hi.max(1e-2)
}
fn glow_of([r, g, b]: V) -> (f64, f64) {
    let chroma = (b * (b - g) + g * (g - r) + r * (r - b)).max(0.0).sqrt();
    let x = (sat_weight([r, g, b]) - 0.4) * 5.0;
    let sign = 1f64.copysign(x);
    let t = (1.0 - 0.5 * sign * x).max(0.0);
    ((b + g + r + 1.75 * chroma) / 3.0, (1.0 + sign * (1.0 - t * t)) * 0.5)
}
const PIVOT: f64 = 0.03;
impl Fixed {
    fn apply(&self, v: V, back: bool) -> V {
        match self {
            Fixed::RedMod { width, less, hue } => {
                let [r, g, b] = v;
                let f = hue_weight(v, *width);
                if f <= 0.0 {
                    return v;
                }
                let to = if back {
                    let lo = g.min(b);
                    let (a, q, c) = (f * less - 1.0, r - f * (PIVOT + lo) * less, f * PIVOT * lo * less);
                    (-q - (q * q - 4.0 * a * c).max(0.0).sqrt()) / (2.0 * a)
                } else {
                    r + f * sat_weight(v) * (PIVOT - r) * less
                };
                match (hue, g >= b) {
                    (false, _) => [to, g, b],
                    (true, true) => [to, (g - b) / (r - b).max(1e-10) * (to - b) + b, b],
                    (true, false) => [to, g, (b - g) / (r - g).max(1e-10) * (to - g) + g],
                }
            }
            Fixed::Glow { gain, mid } => {
                let (yc, s) = glow_of(v);
                let k = gain * s;
                let by = match () {
                    _ if yc >= mid * 2.0 => 0.0,
                    _ if back && yc <= (1.0 + k) * mid * 2.0 / 3.0 => -k / (1.0 + k),
                    _ if back => k * (mid / yc - 0.5) / (k * 0.5 - 1.0),
                    _ if yc <= mid * 2.0 / 3.0 => k,
                    _ => k * (mid / yc - 0.5),
                };
                v.map(|x| x * (1.0 + by))
            }
            Fixed::Surround { gamma, luma, least } => {
                let y: f64 = (0..3).map(|i| luma[i] * v[i]).sum();
                let y = (if *least > 1e-9 { y.abs() } else { y }).max(*least);
                // (the luminance that comes out has its power, so the way back has the power of it)
                let g = if back { 1.0 / gamma } else { *gamma };
                let k = y.powf(g - 1.0);
                v.map(|x| x * k)
            }
            Fixed::GamutComp { limit, threshold, power } => {
                let ach = v[0].max(v[1]).max(v[2]);
                std::array::from_fn(|i| {
                    if ach == 0.0 {
                        return 0.0;
                    }
                    let (l, t) = (limit[i], threshold[i]);
                    let scale = (l - t) / (((1.0 - t) / (l - t)).powf(-power) - 1.0).powf(1.0 / power);
                    let d = (ach - v[i]) / ach.abs();
                    if d < t || back && d >= t + scale {
                        return v[i];
                    }
                    let n = (d - t) / scale;
                    let p = n.powf(*power);
                    let c = if back { t + scale * (-(p / (p - 1.0))).powf(1.0 / power) } else { t + scale * n / (1.0 + p).powf(1.0 / power) };
                    ach - c * ach.abs()
                })
            }
            Fixed::Hsv if !back => {
                let (hi, lo) = (v[0].max(v[1]).max(v[2]), v[0].min(v[1]).min(v[2]));
                let d = hi - lo;
                let mut h = 0.0;
                let mut s = 0.0;
                if hi != lo {
                    if hi != 0.0 {
                        s = d / hi
                    }
                    h = if v[0] == hi { (v[1] - v[2]) / d } else if v[1] == hi { 2.0 + (v[2] - v[0]) / d } else { 4.0 + (v[0] - v[1]) / d };
                    if h < 0.0 {
                        h += 6.0
                    }
                    h /= 6.0
                }
                // (light below zero)
                let mut val = hi;
                if lo < 0.0 {
                    val += lo
                }
                if -lo > hi {
                    s = (hi - lo) / -lo
                }
                [h, s, val]
            }
            Fixed::Hsv => {
                const MOST: f64 = 1.999;
                let h = (v[0] - v[0].floor()) * 6.0;
                let sat = v[1].clamp(0.0, MOST);
                let val = v[2];
                let rgb = [(h - 3.0).abs() - 1.0, 2.0 - (h - 2.0).abs(), 2.0 - (h - 4.0).abs()].map(|x| x.clamp(0.0, 1.0));
                let (mut hi, mut lo) = (val, val * (1.0 - sat));
                if sat > 1.0 {
                    lo = val * (1.0 - sat) / (2.0 - sat);
                    hi = val - lo
                }
                if val < 0.0 {
                    lo = val / (2.0 - sat);
                    hi = val - lo
                }
                let d = hi - lo;
                rgb.map(|x| x * d + lo)
            }
            Fixed::XyY if !back => {
                let d = v[0] + v[1] + v[2];
                let d = if d == 0.0 { 0.0 } else { 1.0 / d };
                [v[0] * d, v[1] * d, v[1]]
            }
            Fixed::XyY => {
                let d = if v[1] == 0.0 { 0.0 } else { 1.0 / v[1] };
                [v[2] * v[0] * d, v[2], v[2] * (1.0 - v[0] - v[1]) * d]
            }
            Fixed::UvY if !back => {
                let d = v[0] + 15.0 * v[1] + 3.0 * v[2];
                let d = if d == 0.0 { 0.0 } else { 1.0 / d };
                [4.0 * v[0] * d, 9.0 * v[1] * d, v[1]]
            }
            Fixed::UvY => {
                let d = if v[1] == 0.0 { 0.0 } else { 1.0 / v[1] };
                [9.0 / 4.0 * v[2] * v[0] * d, v[2], v[2] / 12.0 * (36.0 - 9.0 * v[0] - 60.0 * v[1]) * d]
            }
            Fixed::Luv if !back => {
                let d = v[0] + 15.0 * v[1] + 3.0 * v[2];
                let d = if d == 0.0 { 0.0 } else { 1.0 / d };
                let (u, w) = (4.0 * v[0] * d, 9.0 * v[1] * d);
                let l = if v[1] <= 0.008856451679 { 9.0329629629629608 * v[1] } else { 1.16 * v[1].cbrt() - 0.16 };
                [l, 13.0 * l * (u - 0.19783001), 13.0 * l * (w - 0.46831999)]
            }
            Fixed::Luv => {
                let d = if v[0] == 0.0 { 0.0 } else { 0.076923076923076927 / v[0] };
                let (u, w) = (v[1] * d + 0.19783001, v[2] * d + 0.46831999);
                let t = (v[0] + 0.16) * 0.86206896551724144;
                let y = if v[0] <= 0.08 { 0.11070564598794539 * v[0] } else { t * t * t };
                let d = if w == 0.0 { 0.0 } else { 0.25 / w };
                [9.0 * y * u * d, y, y * (12.0 - 3.0 * u - 20.0 * w) * d]
            }
            Fixed::Pq if !back => v.map(|x| crate::transfer::nits_to_pq(x.abs() * 100.0).copysign(x)),
            Fixed::Pq => v.map(|x| (crate::transfer::pq_to_nits(x.abs()) / 100.0).copysign(x)),
            Fixed::GammaLog(k) => {
                let [mirror, at, power, scale, off, base, ls, lo, xs, xo] = *k;
                let fwd = |x: f64| if x < at { scale * (x + off).powf(power) } else { ls * (xs * x + xo).ln() / base.ln() + lo };
                let m = if back { fwd(mirror) } else { mirror };
                v.map(|x| {
                    let sign = 1f64.copysign(x - m);
                    let e = (x - m).abs() + m;
                    sign * match back {
                        false => fwd(e),
                        true if e < fwd(at) => (e / scale).powf(1.0 / power) - off,
                        true => (base.powf((e - lo) / ls) - xo) / xs,
                    }
                })
            }
            Fixed::DoubleLog(k) => {
                let [base, b1, b2, ls1, lo1, xs1, xo1, ls2, lo2, xs2, xo2, s, o] = *k;
                let f1 = |x: f64| ls1 * (xs1 * x + xo1).ln() / base.ln() + lo1;
                let f2 = |x: f64| ls2 * (xs2 * x + xo2).ln() / base.ln() + lo2;
                v.map(|x| match back {
                    false if x <= b1 => f1(x),
                    false if x >= b2 => f2(x),
                    false => s * x + o,
                    true if x <= f1(b1) => (base.powf((x - lo1) / ls1) - xo1) / xs1,
                    true if x >= f2(b2) => (base.powf((x - lo2) / ls2) - xo2) / xs2,
                    true => (x - o) / s,
                })
            }
            Fixed::Roll(white) => {
                // ACES 1: roll_white of ODT_Common, on x -> -x
                let (x0, w, y0) = (-1.0, 0.5, -white);
                let x1 = x0 + w;
                let (a, b) = (y0 - x1 + w, 2.0 * (x1 - y0) - w);
                v.map(|x| {
                    let t = (-x - x0) / w;
                    if t < 0.0 {
                        -(t * b + y0)
                    } else if t > 1.0 {
                        x
                    } else {
                        -((t * a + b) * t + y0)
                    }
                })
            }
        }
    }
}
fn cell(rows: &[[f32; 3]], x: f64, c: usize) -> f64 {
    let m = rows.len() - 1;
    let p = x.clamp(0.0, 1.0) * m as f64;
    let i = (p as usize).min(m.saturating_sub(1));
    let (a, b) = (rows[i][c] as f64, rows[(i + 1).min(m)][c] as f64);
    a + (b - a) * (p - i as f64)
}
/// Where in a rising (or falling) table a value lies, 0 to 1.
fn place(rows: &[[f32; 3]], y: f64, c: usize) -> f64 {
    let m = rows.len() - 1;
    let up = rows[m][c] >= rows[0][c];
    let (mut a, mut b) = (0usize, m);
    // the last entry that is not beyond it
    while b - a > 1 {
        let k = (a + b) / 2;
        if (rows[k][c] as f64 <= y) == up { a = k } else { b = k }
    }
    let (p, q) = (rows[a][c] as f64, rows[b][c] as f64);
    let t = if p == q { 0.0 } else { ((y - p) / (q - p)).clamp(0.0, 1.0) };
    (a as f64 + t) / m as f64
}
impl Op {
    pub fn apply(&self, v: V) -> V {
        match self {
            Op::Matrix(m) => std::array::from_fn(|r| m[r][0] * v[0] + m[r][1] * v[1] + m[r][2] * v[2] + m[r][3]),
            Op::Range { scale, offset, min, max } => v.map(|x| {
                let x = x * scale + offset;
                let x = min.map_or(x, |m| x.max(m));
                max.map_or(x, |m| x.min(m))
            }),
            Op::Curve(c) => std::array::from_fn(|i| c[i].apply(v[i])),
            Op::Lut1 { rows, half: true, back: false, .. } => std::array::from_fn(|c| {
                let h = half(v[c]);
                let up = if h & 0x7fff < 0x7bff { h + 1 } else { h };
                let (a, b) = (unhalf(h), unhalf(up));
                let t = if a == b { 0.0 } else { ((v[c] - a) / (b - a)).clamp(0.0, 1.0) };
                let (x, y) = (rows[h as usize][c] as f64, rows[up as usize][c] as f64);
                x + (y - x) * t
            }),
            Op::Lut1 { rows, from, to, back: false, .. } => std::array::from_fn(|c| cell(rows, (v[c] - from[c]) / (to[c] - from[c]), c)),
            Op::Lut1 { rows, from, to, .. } => std::array::from_fn(|c| from[c] + (to[c] - from[c]) * place(rows, v[c], c)),
            Op::Lut3 { n, table, from, to, tetra } => {
                let at = |i: [usize; 3]| table[i[2] * n * n + i[1] * n + i[0]].map(f64::from);
                let p: V = std::array::from_fn(|c| ((v[c] - from[c]) / (to[c] - from[c])).clamp(0.0, 1.0) * (n - 1) as f64);
                let i = p.map(|x| (x as usize).min(n - 2));
                let f: V = std::array::from_fn(|c| p[c] - i[c] as f64);
                if *tetra {
                    let mut order = [0, 1, 2];
                    order.sort_by(|a, b| f[*b].total_cmp(&f[*a]));
                    let mut k = i;
                    let mut last = at(k);
                    let mut out = last;
                    for a in order {
                        k[a] += 1;
                        let next = at(k);
                        (0..3).for_each(|c| out[c] += (next[c] - last[c]) * f[a]);
                        last = next
                    }
                    return out;
                }
                let mut out = [0.0; 3];
                for k in 0..8usize {
                    let d: [usize; 3] = std::array::from_fn(|c| k >> c & 1);
                    let w: f64 = (0..3).map(|c| if d[c] == 1 { f[c] } else { 1.0 - f[c] }).product();
                    let x = at(std::array::from_fn(|c| i[c] + d[c]));
                    (0..3).for_each(|c| out[c] += x[c] * w)
                }
                out
            }
            Op::Cdl { slope, offset, power, sat, clamp, back } => {
                const L: V = [0.2126, 0.7152, 0.0722];
                let held = |v: V| if *clamp { v.map(|x| x.clamp(0.0, 1.0)) } else { v };
                let pow = |x: f64, p: f64| if !clamp && x < 0.0 { x } else { x.powf(p) };
                let saturated = |v: V, s: f64| {
                    let y: f64 = (0..3).map(|i| L[i] * v[i]).sum();
                    v.map(|x| y + s * (x - y))
                };
                if *back {
                    let v = held(saturated(held(v), 1.0 / sat));
                    let v: V = std::array::from_fn(|i| pow(v[i], 1.0 / power[i]));
                    held(std::array::from_fn(|i| (v[i] - offset[i]) / slope[i]))
                } else {
                    let v = held(std::array::from_fn(|i| v[i] * slope[i] + offset[i]));
                    held(saturated(std::array::from_fn(|i| pow(v[i], power[i])), *sat))
                }
            }
            Op::Spline { curves, back: false } => std::array::from_fn(|i| curves[3].at(curves[i].at(v[i]))),
            Op::Spline { curves, .. } => std::array::from_fn(|i| curves[i].back(curves[3].back(v[i]))),
            Op::Fixed { what, back } => what.apply(v, *back),
            Op::Aces2 { model, back: false } => model.forward(v, 1.0),
            Op::Aces2 { model, .. } => model.inverse(v, 1.0),
            Op::Pieces(c) => std::array::from_fn(|i| piece_at(&c[i], v[i])),
            Op::HalfBack { inv, .. } => inv.apply(v),
            Op::Hue { curves, back } => curves.apply(v, *back),
        }
    }
    pub fn inverse(&self) -> Result<Op> {
        Ok(match self {
            Op::Matrix(m) => {
                let k = crate::matrix::Mat3(std::array::from_fn(|i| m[i / 3][i % 3]));
                let inv = k.inverse();
                ensure!(inv.0.iter().all(|x| x.is_finite()), "a matrix has no inverse");
                let o = inv.apply([m[0][3], m[1][3], m[2][3]]);
                Op::Matrix(std::array::from_fn(|r| [inv.0[r * 3], inv.0[r * 3 + 1], inv.0[r * 3 + 2], -o[r]]))
            }
            Op::Range { scale, offset, min, max } => {
                ensure!(*scale != 0.0, "a range has no inverse");
                let at = |x: f64| (x - offset) / scale;
                Op::Range { scale: 1.0 / scale, offset: -offset / scale, min: min.map(at), max: max.map(at) }
            }
            Op::Curve(c) => Op::Curve(c.map(|c| match c {
                Curve::Plain(b, f) => Curve::Plain(b, !f),
                Curve::Log { lin, log, base, brk, forward } => Curve::Log { lin, log, base, brk, forward: !forward },
                Curve::Pow(g, below, f) => Curve::Pow(g, below, !f),
                Curve::Mon(g, o, f, m) => Curve::Mon(g, o, !f, m),
            })),
            Op::Lut1 { rows, half: true, .. } => {
                ensure!(rows.len() == 65536, "LUT1D over half floats has 65536 entries, not {}", rows.len());
                Op::HalfBack { rows: rows.clone(), inv: Arc::new(HalfInv::of(rows)) }
            }
            Op::HalfBack { rows, .. } => Op::Lut1 { rows: rows.clone(), from: [0.0; 3], to: [1.0; 3], half: true, back: false },
            Op::Lut1 { rows, from, to, half, back } => {
                let one_way = (0..3).all(|c| {
                    let up = rows[rows.len() - 1][c] >= rows[0][c];
                    rows.windows(2).all(|w| if up { w[1][c] >= w[0][c] } else { w[1][c] <= w[0][c] })
                });
                ensure!(one_way, "a table that rises and falls is not inverted");
                Op::Lut1 { rows: rows.clone(), from: *from, to: *to, half: *half, back: !back }
            }
            Op::Lut3 { .. } => bail!("a table of three dimensions is not inverted"),
            Op::Cdl { slope, offset, power, sat, clamp, back } => {
                ensure!(slope.iter().chain(power).all(|x| *x > 0.0) && *sat > 0.0, "a CDL with a slope, power or saturation of 0 has no inverse");
                Op::Cdl { slope: *slope, offset: *offset, power: *power, sat: *sat, clamp: *clamp, back: !back }
            }
            Op::Spline { curves, back } => Op::Spline { curves: curves.clone(), back: !back },
            Op::Fixed { what: Fixed::Roll(_), .. } => bail!("the roll of the white is not inverted"),
            Op::Fixed { what, back } => Op::Fixed { what: what.clone(), back: !back },
            Op::Aces2 { model, back } => Op::Aces2 { model: model.clone(), back: !back },
            Op::Pieces(c) => Op::Pieces([pieces_back(&c[0])?.into(), pieces_back(&c[1])?.into(), pieces_back(&c[2])?.into()]),
            Op::Hue { curves, back } => Op::Hue { curves: curves.clone(), back: !back },
        })
    }
    /// It changes nothing.
    fn idle(&self) -> bool {
        match self {
            Op::Matrix(m) => (0..3).all(|r| (0..4).all(|c| (m[r][c] - (r == c) as u8 as f64).abs() < 1e-12)),
            Op::Range { scale, offset, min: None, max: None } => *scale == 1.0 && *offset == 0.0,
            Op::Cdl { slope, offset, power, sat, clamp: false, .. } => *slope == [1.0; 3] && *offset == [0.0; 3] && *power == [1.0; 3] && *sat == 1.0,
            Op::Spline { curves, .. } => curves.iter().all(|c| c.pieces.is_empty()),
            Op::Pieces(c) => c.iter().all(|c| c.is_empty()),
            Op::Hue { curves, .. } => curves.curves.iter().all(|c| c.pieces.is_empty()),
            Op::Curve(c) => c.iter().all(|c| matches!(c, Curve::Pow(g, 2 | 1, _) if *g == 1.0)),
            _ => false,
        }
    }
    pub fn tables(&self) -> usize {
        match self {
            Op::Lut1 { rows, .. } => rows.len() * 12,
            Op::HalfBack { rows, inv } => (rows.len() + inv.table.len()) * 12,
            Op::Lut3 { table, .. } => table.len() * 12,
            _ => 0,
        }
    }
}
pub fn inverted(ops: &[Op]) -> Result<Vec<Op>> {
    ops.iter().rev().map(Op::inverse).collect()
}
/// The same in fewer steps: what does nothing goes, matrices beside each other are one.
pub fn fewer(ops: Vec<Op>) -> Vec<Op> {
    let mut out: Vec<Op> = vec![];
    for o in ops {
        if o.idle() {
            continue;
        }
        if let (Some(Op::Matrix(a)), Op::Matrix(b)) = (out.last(), &o) {
            let m = std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| b[r][k] * a[k][c]).sum::<f64>() + if c == 3 { b[r][3] } else { 0.0 }));
            out.pop();
            if !Op::Matrix(m).idle() {
                out.push(Op::Matrix(m))
            }
            continue;
        }
        out.push(o)
    }
    out
}
/// A spline for the shader: how many pieces; then (where there are) the end, its value and its slope, and of each piece its knot, A, B and C.
fn spline_code(c: &Spline, w: &mut Vec<f64>) {
    let n = c.pieces.len();
    w.push(n as f64);
    if n == 0 {
        return;
    }
    let last = c.pieces[n - 1];
    let t = c.knots[n] - c.knots[n - 1];
    w.extend([c.knots[n], (last[0] * t + last[1]) * t + last[2], 2.0 * last[0] * t + last[1]]);
    for i in 0..n {
        w.extend([c.knots[i], c.pieces[i][0], c.pieces[i][1], c.pieces[i][2]])
    }
}
/// A list of steps for the shader: for each its number, how many floats follow, those floats. `models`: what of ACES 2.0 is in it, read beside it.
pub fn code(ops: &[Op]) -> Result<(Vec<f32>, Vec<(Arc<Aces2>, bool)>)> {
    let mut out: Vec<f32> = vec![ops.len() as f32];
    let mut models = vec![];
    for o in ops {
        let mut w: Vec<f64> = vec![];
        let mut table: &[[f32; 3]] = &[];
        let n = match o {
            Op::Matrix(m) => {
                w.extend(m.iter().flatten());
                1
            }
            Op::Range { scale, offset, min, max } => {
                w.extend([*scale, *offset, min.unwrap_or(-3e38), max.unwrap_or(3e38)]);
                2
            }
            Op::Curve(c) => {
                for c in c {
                    w.extend(match *c {
                        Curve::Plain(b, f) => [0.0, f as u8 as f64, b.log2(), 0.0, 0.0, 0.0, 0.0, 0.0],
                        // (below the break the line, in numbers that are ready)
                        Curve::Log { lin, log, base, brk, forward } => {
                            let k = log[0] / base.log2();
                            let curve = |x: f64| k * (lin[0] * x + lin[1]).max(f32::MIN_POSITIVE as f64).log2() + log[1];
                            let (at, slope) = brk.unwrap_or((-3e38, 0.0));
                            let edge = if brk.is_some() { curve(at) } else { -3e38 };
                            [if forward { 1.0 } else { 2.0 }, k, log[1], lin[0], lin[1], at, slope, edge]
                        }
                        Curve::Pow(g, below, f) => [3.0, if f { g } else { 1.0 / g }, below as f64, 0.0, 0.0, 0.0, 0.0, 0.0],
                        Curve::Mon(g, o, f, m) => {
                            let at = o / (g - 1.0);
                            let slope = (g - 1.0) / o * (o * g / ((g - 1.0) * (1.0 + o))).powf(g);
                            [4.0, f as u8 as f64, g, o, at, slope, m as u8 as f64, 0.0]
                        }
                    })
                }
                3
            }
            Op::HalfBack { inv, .. } => {
                // (of the kind 3; from and to are not read) of each channel its sign, its bisection, the first and last entries searched of both halves
                w.extend([inv.table.len() as f64, 3.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0]);
                for c in 0..3 {
                    w.extend([if inv.up[c] { 1.0 } else { -1.0 }, inv.bisect[c] as f64]);
                    w.extend(inv.ends[c].map(f64::from))
                }
                table = &inv.table;
                4
            }
            Op::Lut1 { rows, from, to, half, back } => {
                w.extend([rows.len() as f64, if *half { 1.0 } else if *back { 2.0 } else { 0.0 }]);
                w.extend(from);
                w.extend(to);
                table = rows;
                4
            }
            Op::Lut3 { n, table: t, from, to, tetra } => {
                w.extend([*n as f64, *tetra as u8 as f64]);
                w.extend(from);
                w.extend(to);
                table = t;
                5
            }
            Op::Cdl { slope, offset, power, sat, clamp, back } => {
                w.extend(slope.iter().chain(offset).chain(power));
                w.extend([*sat, *clamp as u8 as f64, *back as u8 as f64]);
                6
            }
            Op::Spline { curves, back } => {
                w.push(*back as u8 as f64);
                curves.iter().for_each(|c| spline_code(c, &mut w));
                7
            }
            Op::Fixed { what, back } => {
                w.push(*back as u8 as f64);
                match what {
                    Fixed::RedMod { width, less, hue } => w.extend([0.0, *width, *less, *hue as u8 as f64]),
                    Fixed::Glow { gain, mid } => w.extend([1.0, *gain, *mid]),
                    Fixed::Surround { gamma, luma, least } => {
                        w.extend([2.0, if *back { 1.0 / gamma } else { *gamma } - 1.0, *least]);
                        w.extend(luma)
                    }
                    Fixed::GamutComp { limit, threshold, power } => {
                        let scale: V = std::array::from_fn(|i| (limit[i] - threshold[i]) / (((1.0 - threshold[i]) / (limit[i] - threshold[i])).powf(-power) - 1.0).powf(1.0 / power));
                        w.extend([3.0, *power]);
                        w.extend(threshold.iter().chain(&scale))
                    }
                    Fixed::Hsv => w.push(4.0),
                    Fixed::XyY => w.push(5.0),
                    Fixed::UvY => w.push(6.0),
                    Fixed::Luv => w.push(7.0),
                    Fixed::Pq => w.push(8.0),
                    Fixed::GammaLog(k) => {
                        let [mirror, at, power, scale, off, base, ls, lo, xs, xo] = *k;
                        let fwd = |x: f64| if x < at { scale * (x + off).powf(power) } else { ls * (xs * x + xo).ln() / base.ln() + lo };
                        // (where it is mirrored and where it breaks, on the side that comes in)
                        w.extend(if *back { [9.0, fwd(mirror), fwd(at)] } else { [9.0, mirror, at] });
                        w.extend([power, scale, off, base.log2(), ls, lo, xs, xo])
                    }
                    Fixed::DoubleLog(k) => {
                        let log = |x: f64, k: &[f64]| k[0] * (k[2] * x + k[3]).ln() / k[4].ln() + k[1];
                        let of = |i: usize| [k[i], k[i + 1], k[i + 2], k[i + 3], k[0]];
                        w.extend(if *back { [10.0, log(k[1], &of(3)), log(k[2], &of(7))] } else { [10.0, k[1], k[2]] });
                        w.push(k[0].log2());
                        w.extend(&k[3..])
                    }
                    Fixed::Roll(x) => w.extend([11.0, *x]),
                }
                8
            }
            Op::Aces2 { model, back } => {
                ensure!(models.is_empty(), "two output transforms of ACES 2.0 in a row are not drawn");
                models.push((model.clone(), *back));
                9
            }
            Op::Pieces(c) => {
                // for each channel: how many, then of each where it begins, its kind and six numbers
                for v in c {
                    w.push(v.len() as f64);
                    for p in v.iter() {
                        w.push(p.lo.max(-3e38));
                        w.extend(match p.is {
                            Bend::Quad { at, a, b, c } => [0.0, at, a, b, c, 0.0, 0.0],
                            Bend::Root { p, e, a, b, s, o } => [1.0, p, e, a, b, s, o],
                        })
                    }
                }
                10
            }
            Op::Hue { curves, back } => {
                // the way back, the style, hue-saturation-luma; each curve as a step of splines has it
                w.extend([*back as u8 as f64, curves.style as f64, curves.hsy as u8 as f64]);
                curves.curves.iter().for_each(|c| spline_code(c, &mut w));
                11
            }
        };
        out.push(n as f32);
        out.push((w.len() + table.len() * 3) as f32);
        out.extend(w.iter().map(|x| *x as f32));
        out.extend(table.iter().flatten())
    }
    Ok((out, models))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// RGB to hue, saturation and luma and back, of every style: tests/cpu/ops/fixedfunction/FixedFunctionOpCPU_tests.cpp of OpenColorIO 2.5.0,
    /// RGB_TO_HSY_LIN (1e-6 there), RGB_TO_HSY_LOG (codes of 12 and 16 bits, 1e-5), RGB_TO_HSY_VID (1e-6); both ways, within what it allows.
    #[test]
    fn hue_saturation_and_luma_as_opencolorio_has_them() {
        let lin: [([f64; 3], [f64; 3]); 8] = [
            ([-0.075290, 0.078996, -0.108397], [0.470554752, 9.12594033, 0.0326650218]),
            ([0.3, 0.4, 0.5], [0.75, 0.22196741, 0.38596]),
            ([0.05, 0.03, 0.04], [0.08333333, 0.12976444, 0.034974]),
            ([0.01, 0.01, -0.05], [0.333333333333, 0.606036032, 0.0056680]),
            ([0.05, -0.005, -0.05], [0.241666666667, 0.8372990325, 0.0034440]),
            ([-0.048, 0.01, 0.05], [0.734693877551, 0.752099600, 0.0005572]),
            ([0.3, -0.4, 0.5], [0.96296296, 9.7034, -0.1862]),
            ([-0.055, 0.01, 0.05], [0.730158730159, 0.811517000, -0.0009310]),
        ];
        let log = [([1800.0 / 4095.0, 1200.0 / 4095.0, 900.0 / 4095.0], [14563.0 / 65535.0, 64392.0 / 65535.0, 20899.0 / 65535.0]), ([40.0 / 4095.0, 440.0 / 4095.0, 1000.0 / 4095.0], [50061.0 / 65535.0, 64310.0 / 65535.0, 6328.0 / 65535.0])];
        let vid = [([0.12152557820082, 0.70731294155121, 0.26879417896271], [0.54190051555634, 1.0851333141327, 0.55111348628998]), ([0.53938156366348, 1.3418402671814, 0.74459171295166], [0.54262113571167, 1.4824789762497, 1.1281162500381])];
        // (relative above 1, as EqualWithSafeRelError with 1 as the least)
        let off = |a: V, b: V| (0..3).map(|i| (a[i] - b[i]).abs() / b[i].abs().max(1.0)).fold(0.0, f64::max);
        for (style, set, limit) in [(1u8, &lin[..], 1e-6), (0, &log[..], 1e-5), (2, &vid[..], 1e-6)] {
            for (rgb, hsy) in set {
                assert!(off(rgb_hsy(*rgb, style), *hsy) <= limit, "{style}: {rgb:?} is {:?}, not {hsy:?}", rgb_hsy(*rgb, style));
                assert!(off(hsy_rgb(*hsy, style), *rgb) <= limit, "{style}: {hsy:?} is {:?}, not {rgb:?}", hsy_rgb(*hsy, style));
            }
        }
    }
}
