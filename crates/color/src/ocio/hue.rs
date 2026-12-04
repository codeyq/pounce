//! GradingHueCurveTransform (OpenColorIO 2.5): eight curves over hue, saturation and luma, read and fitted as OpenColorIO 2.5.0 does it (BSD-3-Clause,
//! Copyright Contributors to the OpenColorIO Project): src/OpenColorIO/OCIOYaml.cpp (load of GradingHueCurveTransform and of a GradingBSplineCurve),
//! ops/gradinghuecurve/GradingHueCurve.cpp (the kind of each curve), ops/gradingrgbcurve/GradingBSplineCurve.cpp (validate, isIdentity, PrepHueCurveData,
//! EstimateHueSlopes, CalcKsi, FitHueSpline, computeKnotsAndCoefsForHueCurve) and GradingBSplineCurve.h (MAX_NUM_KNOTS, MAX_NUM_COEFS). What it does with
//! them, both ways: `ops::Hue`. A curve that is not written is the one OpenColorIO has by default, and that is the identity of its kind: it does nothing.
use super::grading::{Style, style};
use super::ops::{Hue, Op, Spline};
use super::{Node, nums, only, text};
use pn_base::*;
use std::sync::Arc;

/// The kinds of curves (BSplineType of OpenColorTypes.h, but B_SPLINE).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    /// sat-sat, lum-lum: they rise; the identity is the diagonal (DIAGONAL_B_SPLINE).
    Diagonal,
    /// hue-hue: it rises and goes round (HUE_HUE_B_SPLINE).
    HueHue,
    /// hue-sat, hue-lum: a gain that goes round; the identity is 1 (PERIODIC_1_B_SPLINE).
    Round1,
    /// hue-fx: a shift that goes round; the identity is 0 (PERIODIC_0_B_SPLINE).
    Round0,
    /// lum-sat, sat-lum: a gain; the identity is 1 (HORIZONTAL1_B_SPLINE).
    Flat1,
}
use Shape::*;
/// The curves in OpenColorIO's order (HueCurveType) and the kind of each (GetBSplineTypeForHueCurveType).
pub const NAMES: [&str; 8] = ["hue_hue", "hue_sat", "hue_lum", "lum_sat", "sat_sat", "lum_lum", "sat_lum", "hue_fx"];
const SHAPES: [Shape; 8] = [HueHue, Round1, Round1, Flat1, Diagonal, Diagonal, Flat1, Round0];
/// Knots and coefficients of all eight curves together, at most (KnotsCoefs::MAX_NUM_KNOTS and MAX_NUM_COEFS, OpenColorIO 2.5).
const KNOTS: usize = 120;
const COEFS: usize = 360;

/// GradingHueCurveTransform: no step where every curve is the identity of its kind (isNoOp).
pub(super) fn hue(n: &Node) -> Result<Vec<Op>> {
    let mut keys = vec!["style", "hsy_transform"];
    keys.extend(NAMES);
    only(n, &keys)?;
    let style = match style(n)? {
        Style::Log => 0,
        Style::Lin => 1,
        Style::Video => 2,
    };
    let hsy = match text(n, "hsy_transform").as_str() {
        "" => true,
        "none" => false,
        s => bail!("line {}: hsy_transform is '{s}': none is known", n.line),
    };
    let mut curves: [Spline; 8] = Default::default();
    for (i, name) in NAMES.iter().enumerate() {
        if let Some(c) = n.get(name) {
            curves[i] = curve(c, SHAPES[i]).with_context(|| format!("line {}: {name}", c.line))?
        }
    }
    let knots: usize = curves.iter().filter(|c| !c.pieces.is_empty()).map(|c| c.knots.len()).sum();
    let coefs: usize = curves.iter().map(|c| c.pieces.len() * 3).sum();
    ensure!(knots <= KNOTS && coefs <= COEFS, "line {}: the curves of hue have {knots} knots and {coefs} coefficients: at most {KNOTS} and {COEFS} together", n.line);
    if curves.iter().all(|c| c.pieces.is_empty()) {
        return Ok(vec![]);
    }
    Ok(vec![Op::Hue { curves: Arc::new(Hue { style, hsy, curves }), back: false }])
}
/// `{control_points: [x, y, ...], slopes: [...]}`, held to what GradingBSplineCurveImpl::validate allows.
fn curve(c: &Node, shape: Shape) -> Result<Spline> {
    only(c, &["control_points", "slopes"])?;
    let v = nums(c, "control_points")?.context("a curve has no control_points")?;
    ensure!(v.len() % 2 == 0, "points are pairs");
    let p: Vec<[f64; 2]> = v.chunks(2).map(|p| [p[0], p[1]]).collect();
    let n = p.len();
    let slopes = nums(c, "slopes")?.unwrap_or_else(|| vec![0.0; n]);
    ensure!(slopes.len() == n, "a curve has as many slopes as points: {} and {n}", slopes.len());
    ensure!(n >= 2, "a curve has {n} points: 2 to 256 are read");
    ensure!(p.windows(2).all(|w| w[1][0] >= w[0][0]), "the points of a curve go from left to right");
    let round = matches!(shape, HueHue | Round0 | Round1);
    if shape == HueHue {
        ensure!(p[0][0] >= 0.0 && p[n - 1][0] <= 1.0, "the hues of its points lie from 0 to 1");
    }
    if matches!(shape, Diagonal | HueHue) {
        // (hue-hue goes on round: its last point, one lower, comes before its first)
        let first = if shape == HueHue { p[n - 1][1] - 1.0 } else { f64::MIN };
        ensure!(std::iter::once(first).chain(p.iter().map(|p| p[1])).collect::<Vec<_>>().windows(2).all(|w| w[1] >= w[0]), "its points go up from left to right");
    }
    ensure!(!(n == 2 && round && (1.0 - (p[1][0] - p[0][0])).abs() < 1e-3), "its two points lie one turn apart, where they are the same");
    Ok(fitted(shape, &p, &slopes))
}
/// computeKnotsAndCoefsForHueCurve: none where it is the identity of its kind with the slopes it estimates itself (isIdentity).
fn fitted(shape: Shape, p: &[[f64; 2]], slopes: &[f64]) -> Spline {
    let given = slopes.iter().any(|s| *s != 0.0);
    let identity = match shape {
        Diagonal | HueHue => p.iter().all(|p| p[0] == p[1]),
        Round0 => p.iter().all(|p| p[1] == 0.0),
        Round1 | Flat1 => p.iter().all(|p| p[1] == 1.0),
    };
    if identity && !given {
        return Spline::default();
    }
    let round = matches!(shape, HueHue | Round0 | Round1);
    let flat = matches!(shape, Round0 | Round1 | Flat1);
    let p = prepared(p, round, flat);
    let s = if given {
        let mut s = slopes.to_vec();
        if round {
            // (both ends take the last slope: so the code of 2.5 has it)
            let last = s[s.len() - 1];
            s.insert(0, last);
            s.push(last)
        }
        s
    } else {
        // (hue-hue is a diagonal, but its slopes are estimated as those of the flat ones)
        estimated(&p, round, flat || shape == HueHue)
    };
    fit(&p, &s)
}
/// PrepHueCurveData: brought round into 0 to 1, in order, no closer than 2e-3 of the whole, and one more at each end from the other one round.
fn prepared(p: &[[f64; 2]], round: bool, flat: bool) -> Vec<[f64; 2]> {
    let mut v: Vec<[f64; 2]> = p.iter().map(|&[x, y]| match () {
        _ if round && x < 0.0 => [x + 1.0, if flat { y } else { y + 1.0 }],
        _ if round && x >= 1.0 => [x - 1.0, if flat { y } else { y - 1.0 }],
        _ => [x, y],
    }).collect();
    // (in order as OpenColorIO's own sort leaves them: the least of the rest each time, swapped in)
    let n = v.len();
    for i in 0..n {
        let m = (i..n).fold(i, |m, j| if v[j][0] < v[m][0] { j } else { m });
        v.swap(i, m)
    }
    const TOL: f64 = 2e-3;
    let span = v[n - 1][0] - v[0][0];
    for i in 1..n {
        if v[i][0] - v[i - 1][0] < span * TOL {
            v[i][0] = v[i - 1][0] + span * TOL
        }
    }
    if !flat {
        let span = v[n - 1][1] - v[0][1];
        for i in 1..n {
            if v[i][1] - v[i - 1][1] < span * TOL {
                v[i][1] = v[i - 1][1] + span * TOL
            }
        }
    }
    if round {
        let l = v[n - 1];
        v.insert(0, [l[0] - 1.0, if flat { l[1] } else { l[1] - 1.0 }]);
        let f = v[1];
        v.push([f[0] + 1.0, if flat { f[1] } else { f[1] + 1.0 }]);
    }
    v
}
/// EstimateHueSlopes.
fn estimated(p: &[[f64; 2]], round: bool, flat: bool) -> Vec<f64> {
    let n = p.len();
    let sec: Vec<f64> = p.windows(2).map(|w| (w[1][1] - w[0][1]) / (w[1][0] - w[0][0])).collect();
    let mut len: Vec<f64> = p.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).collect();
    if n == 2 {
        return vec![sec[0]; 2];
    }
    let mut s = vec![0.0];
    if flat {
        for i in 1..n - 1 {
            let d = sec[i] + sec[i - 1];
            let d = if d.abs() < 1e-3 { if d < 0.0 { -1e-3 } else { 1e-3 } } else { d };
            // (flat where it turns)
            s.push(if sec[i] * sec[i - 1] <= 0.0 { 0.0 } else { 2.0 * sec[i] * sec[i - 1] / d })
        }
        s.push(0.5 * (3.0 * sec[n - 2] - s[n - 2]));
        s[0] = 0.5 * (3.0 * sec[0] - s[1]);
    } else {
        // (secants of one slope count as one length)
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
        s.extend((1..n - 1).map(|k| (len[k] * sec[k] + len[k - 1] * sec[k - 1]) / (len[k] + len[k - 1])));
        s.push((0.5 * (3.0 * sec[n - 2] - s[n - 2])).max(0.01));
        s[0] = (0.5 * (3.0 * sec[0] - s[1])).max(0.01);
    }
    // slopes that would not keep the shape are made less
    for i in 0..n - 1 {
        let k = if s[i].abs() > s[i + 1].abs() { 0.8 } else { 0.2 };
        let near = s[i] + k * (s[i + 1] - s[i]);
        let scale = if near != 0.0 { 0.75 * 2.0 * sec[i] / near } else { 1.0 };
        if scale < 1.0 {
            s[i] *= scale;
            s[i + 1] *= scale
        }
    }
    if round {
        s[0] = s[n - 2];
        s[n - 1] = s[1]
    }
    s
}
/// FitHueSpline: a parabola between two points, or two that meet at a knot between them.
fn fit(p: &[[f64; 2]], s: &[f64]) -> Spline {
    let mut x = Spline { knots: vec![p[0][0]], pieces: vec![] };
    for i in 0..p.len() - 1 {
        let ([a, ya], [b, yb]) = (p[i], p[i + 1]);
        let (dx, sec) = (b - a, (yb - ya) / (b - a));
        if (s[i] + s[i + 1] - 2.0 * sec).abs() <= 1e-5 {
            x.pieces.push([0.5 * (s[i + 1] - s[i]) / dx, s[i], ya])
        } else {
            let k = ksi(p, s, i);
            let bar = (2.0 * sec - s[i + 1]) + (s[i + 1] - s[i]) * (k - a) / dx;
            let eta = (bar - s[i]) / (k - a);
            x.pieces.push([0.5 * eta, s[i], ya]);
            x.pieces.push([0.5 * (s[i + 1] - bar) / (b - k), bar, ya + s[i] * (k - a) + 0.5 * eta * (k - a) * (k - a)]);
            x.knots.push(k)
        }
        x.knots.push(b)
    }
    x
}
/// CalcKsi: the knot between two points.
fn ksi(p: &[[f64; 2]], s: &[f64], i: usize) -> f64 {
    const K: f64 = 0.2;
    let ([a, ya], [b, yb]) = (p[i], p[i + 1]);
    let dx = b - a;
    let (mut sec, mut m0, mut m1) = ((yb - ya) / dx, s[i], s[i + 1]);
    if sec < 0.0 {
        (sec, m0, m1) = (-sec, -m0, -m1)
    }
    let mid = a + 0.5 * dx;
    let (left, right) = (a + dx * K, b - dx * K);
    let (top, bottom, lo, hi) = if m0 > m1 { (right, left, m1, m0) } else { (left, right, m0, m1) };
    let dm = hi - lo;
    let bend = 1.0 - 0.5 * K;
    let (high, low) = (lo + bend * dm, lo + (1.0 - bend) * dm);
    let (most, more) = (hi * 4.0, hi * 1.1);
    let alpha = ((dm / hi.max(0.01) - 0.05) / (0.75 - 0.05)).clamp(0.0, 1.0);
    let (top, bottom) = (mid + alpha * (top - mid), mid + alpha * (bottom - mid));
    if sec >= most {
        mid
    } else if sec > more {
        top + (sec - more) / (most - more) * (mid - top)
    } else if sec >= high {
        top
    } else if sec > low && high != low {
        bottom + (sec - low) / (high - low) * (top - bottom)
    } else {
        bottom
    }
}
