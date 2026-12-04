//! GradingToneTransform as OpenColorIO 2.5.0 has it (src/OpenColorIO/OCIOYaml.cpp, ops/gradingtone/GradingTone.cpp and GradingToneOpCPU.cpp, BSD-3-Clause,
//! Copyright Contributors to the OpenColorIO Project): midtones, highlights, whites, shadows, blacks, each of red, green and blue and then of all three, and
//! the contrast of an S; each a curve of pieces of parabolas (and of their inverses) that the CPU and the shader both follow, in single floats as
//! OpenColorIO computes where they bend. The way back is each turned round, in the other order.
use super::grading::{Style, style};
use super::ops::{Bend, Op, Piece, inverted};
use super::{Node, linlog, number, only};
use pn_base::*;
use std::sync::Arc;

/// Red, green, blue, master, and where it begins and how wide it is (or its centre and pivot).
#[derive(Clone, Copy, Debug)]
struct Msw {
    c: [f32; 4],
    start: f64,
    width: f64,
}
const ALL: f64 = f64::NEG_INFINITY;
fn quad(lo: f64, at: f32, a: f32, b: f32, c: f32) -> Piece {
    Piece { lo, is: Bend::Quad { at: at as f64, a: a as f64, b: b as f64, c: c as f64 } }
}
fn line(lo: f64, at: f32, slope: f32, c: f32) -> Piece {
    quad(lo, at, 0.0, slope, c)
}
fn rgbmsw(n: &Node, key: &str, center: bool, pivot: bool, or: (f64, f64)) -> Result<Msw> {
    let Some(v) = n.get(key) else { return Ok(Msw { c: [1.0; 4], start: or.0, width: or.1 }) };
    let (s, w) = (if center { "center" } else { "start" }, if pivot { "pivot" } else { "width" });
    only(v, &["rgb", "master", s, w]).with_context(|| format!("line {}: {key}", v.line))?;
    let rgb = super::nums(v, "rgb")?.unwrap_or_default();
    let get = |k: &str| v.get(k).map(number).transpose();
    match (rgb.as_slice(), get("master")?, get(s)?, get(w)?) {
        ([r, g, b], Some(m), Some(start), Some(width)) => Ok(Msw { c: [*r as f32, *g as f32, *b as f32, m as f32], start, width }),
        _ => bail!("line {}: {key} has rgb (three numbers), master, {s} and {w}", v.line),
    }
}
/// Of a channel (0 to 2) or of all (3): pieces where it changes, None where it does nothing.
type Curve = Option<Vec<Piece>>;
/// GradingTonePreRender::mids_precompute and GradingToneFwdOpCPU::mids.
fn mids(v: f32, width: f32, start: f32, top: f32, bottom: f32) -> Curve {
    let mid = v.clamp(0.01, 1.99);
    if mid == 1.0 {
        return None;
    }
    const HALO: f32 = 0.4;
    let (x0, x5) = (bottom, top);
    let width = width.clamp(0.01, (x5 - x0) * 0.95);
    let center = start.clamp(x0 + width * 0.51, x5 - width * 0.51);
    let x1 = center - width * 0.5;
    let x4 = x1 + width;
    let (x2, x3) = (x1 + (x4 - x1) * 0.25, x1 + (x4 - x1) * 0.75);
    let (y0, m0, m5) = (x0, 1.0f32, 1.0f32);
    let adj = (mid - 1.0) * (1.0 - 0.1);
    let (m2, m3) = (1.0 + adj, 1.0 - adj);
    let (mut m1, mut m4) = (1.0 + adj * HALO, 1.0 - adj * HALO);
    if center <= (x5 + x0) * 0.5 {
        let area = (x1 - x0) * (m1 - m0) * 0.5 + (x2 - x1) * ((m1 - m0) + (m2 - m1) * 0.5) + (center - x2) * (m2 - m0) * 0.5;
        m4 = (-0.5 * (x5 - x4) * m5 + (x4 - x3) * (0.5 * m3 - m5) + (x3 - center) * (m3 - m5) * 0.5 + area) / (-0.5 * (x5 - x3));
    } else {
        let area = (x5 - x4) * (m4 - m5) * 0.5 + (x4 - x3) * ((m4 - m5) + (m3 - m4) * 0.5) + (x3 - center) * (m3 - m5) * 0.5;
        m1 = (-0.5 * (x1 - x0) * m0 + (x2 - x1) * (0.5 * m2 - m0) + (center - x2) * (m2 - m0) * 0.5 + area) / (-0.5 * (x2 - x0));
    }
    let y1 = y0 + (m0 + m1) * (x1 - x0) * 0.5;
    let y2 = y1 + (m1 + m2) * (x2 - x1) * 0.5;
    let y3 = y2 + (m2 + m3) * (x3 - x2) * 0.5;
    let y4 = y3 + (m3 + m4) * (x4 - x3) * 0.5;
    let y5 = y4 + (m4 + m5) * (x5 - x4) * 0.5;
    let (x, y, m) = ([x0, x1, x2, x3, x4, x5], [y0, y1, y2, y3, y4, y5], [m0, m1, m2, m3, m4, m5]);
    let mut v = vec![line(ALL, x0, m0, y0)];
    for i in 0..5 {
        v.push(quad(x[i] as f64, x[i], 0.5 * (m[i + 1] - m[i]) / (x[i + 1] - x[i]), m[i], y[i]))
    }
    v.push(line(x5 as f64, x5, m5, y5));
    Some(v)
}
/// The parabolas of GradingToneFwdOpCPU's ComputeHSFwd through (x0, y0), (x1, y1), (x2, y2) with the slopes m0 and m2 at the ends.
fn faux_cubic(x0: f32, x1: f32, x2: f32, y0: f32, y1: f32, y2: f32, m0: f32, m2: f32) -> Vec<Piece> {
    let (h, k) = (x1 - x0, x2 - x1);
    vec![
        line(ALL, x0, m0, y0),
        quad(x0 as f64, x0, (y1 - y0 - m0 * h) / (h * h), m0, y0),
        quad(x1 as f64, x1, (y1 - y2 + m2 * k) / (k * k), (2.0 * y2 - 2.0 * y1 - m2 * k) / k, y1),
        line(x2 as f64, x2, m2, y2),
    ]
}
/// Highlights and shadows (highlightShadow_precompute, ComputeHSFwd, ComputeHSRev): below 1 it bends one way, above the other way round.
fn highlight_shadow(val: f32, start: f32, pivot: f32, shadow: bool) -> Result<Curve> {
    let val = if shadow { val } else { 2.0 - val };
    if val == 1.0 {
        return Ok(None);
    }
    let (x0, x2) = if shadow { (pivot, start) } else { (start, pivot) };
    let (y0, y2, x1) = (x0, x2, x0 + (x2 - x0) * 0.5);
    let k = if val < 1.0 { val } else { 2.0 - val }.max(0.01);
    let (m0, m2) = if shadow { (k, 1.0) } else { (1.0, k) };
    let y1 = if val < 1.0 {
        (0.5 / (x2 - x0)) * ((2.0 * y0 + m0 * (x1 - x0)) * (x2 - x1) + (2.0 * y2 - m2 * (x2 - x1)) * (x1 - x0))
    } else {
        (0.5 / ((x2 - x1) + (x1 - x0))) * ((2.0 * y0 + m0 * (x1 - x0)) * (x2 - x1) + (2.0 * y2 - m2 * (x2 - x1)) * (x1 - x0))
    };
    let v = faux_cubic(x0, x1, x2, y0, y1, y2, m0, m2);
    Ok(Some(if val < 1.0 { v } else { back(&v)? }))
}
fn back(v: &[Piece]) -> Result<Vec<Piece>> {
    match Op::Pieces([Arc::new(v.to_vec()), Arc::default(), Arc::default()]).inverse()? {
        Op::Pieces(c) => Ok(c[0].to_vec()),
        _ => unreachable!(),
    }
}
/// Whites and blacks (whiteBlack_precompute, ComputeWBFwd).
fn white_black(val: f32, start: f32, width: f32, black: bool) -> Curve {
    let x0 = if black { start - width } else { start };
    let x1 = if black { start } else { x0 + width };
    let test = if black { 2.0 - val } else { val };
    if test < 1.0 {
        let (m0, m1, y0, y1) = if black {
            let m0 = (2.0 - val).max(0.01);
            let y1 = x1;
            (m0, 1.0, y1 - (m0 + 1.0) * (x1 - x0) * 0.5, y1)
        } else {
            let m1 = val.max(0.01);
            (1.0, m1, x0, x0 + (1.0 + m1) * (x1 - x0) * 0.5)
        };
        return Some(vec![line(ALL, x0, m0, y0), quad(x0 as f64, x0, 0.5 * (m1 - m0) / (x1 - x0), m0, y0), line(x1 as f64, x1, m1, y1)]);
    }
    if test == 1.0 {
        return None;
    }
    // the slope rises: what is scaled about an end by the mean of the slopes goes through the parabola the other way round
    let (m0, m1, y0, y1) = if black {
        let m0 = val.max(0.01);
        (m0, 1.0f32, x1 - (m0 + 1.0) * (x1 - x0) * 0.5, x1)
    } else {
        (1.0, (2.0 - val).max(0.01), x0, 0.0)
    };
    let gain = (m0 + m1) * 0.5;
    let (a, b) = (0.5 * (m1 - m0) * (x1 - x0), m0 * (x1 - x0));
    let root = |lo: f64, e: f32, s: f32, o: f32| Piece { lo, is: Bend::Root { p: gain as f64, e: e as f64, a: a as f64, b: b as f64, s: s as f64, o: o as f64 } };
    if black {
        // t' = (t - x1) gain + x1
        let base = x1 * (1.0 - gain);
        let (t0, t1) = ((y0 - base) / gain, (y1 - base) / gain);
        Some(vec![line(ALL, t0, 1.0 / m0, (x0 - x1) / gain + x1), root(t0 as f64, y0 - base, (x1 - x0) / gain, (x0 - x1) / gain + x1), line(t1 as f64, t1, 1.0 / m1, x1)])
    } else {
        // t' = (t - x0) gain + x0; above x1 the parabola of "quadratic extrapolation for better HDR control"
        let base = x0 * (1.0 - gain);
        let t0 = (y0 - base) / gain;
        let new_y1 = (x1 - x0) / gain + x0;
        let xd = x0 + (x1 - x0) * 0.99;
        let md = 1.0 / (m0 + (xd - x0) * (m1 - m0) / (x1 - x0));
        let aa = 0.5 * (1.0 / m1 - md) / (x1 - xd);
        let bb = 1.0 / m1 - 2.0 * aa * x1;
        let cc = new_y1 - bb * x1 - aa * x1 * x1;
        Some(vec![line(ALL, t0, 1.0 / m0, x0), root(t0 as f64, y0 - base, (x1 - x0) / gain, x0), quad(x1 as f64, 0.0, aa, bb, cc)])
    }
}
/// The contrast of an S (scontrast_precompute, GradingToneFwdOpCPU::scontrast): a line through the pivot, parabolas at both ends.
fn s_contrast(v: f64, top: f32, bottom: f32, pivot: f32) -> Curve {
    let c = v as f32;
    if c == 1.0 {
        return None;
    }
    let c = if c > 1.0 { 1.0 / (1.8125 - 0.8125 * c.min(1.99)) } else { 0.28125 + 0.71875 * c.max(0.01) };
    // the top
    let (x3, y3) = (top, top);
    let y0 = pivot + (y3 - pivot) * 0.25;
    let m0 = c;
    let x0 = pivot + (y0 - pivot) / m0;
    let min_width = (x3 - x0) * 0.3;
    let mut m3 = 1.0 / m0;
    let center = (y3 - y0 - m3 * x3 + m0 * x0) / (m0 - m3);
    let (mut x1, mut x2) = (x0, 2.0 * center - x0);
    if x2 > x3 {
        x2 = x3;
        x1 = 2.0 * center - x2;
    } else if x2 - x1 < min_width {
        x2 = x1 + min_width;
        let new_center = (x2 + x1) * 0.5;
        m3 = (y3 - y0 + m0 * x0 - new_center * m0) / (x3 - new_center);
    }
    let (ty1, tx1, tx2, tm0, tm3) = (y0, x1, x2, m0, m3);
    let ty2 = ty1 + (tm0 + tm3) * (tx2 - tx1) * 0.5;
    // the bottom
    let (x0, y0) = (bottom, bottom);
    let y3 = pivot - (pivot - y0) * 0.25;
    let m3 = c;
    let x3 = pivot - (pivot - y3) / m3;
    let min_width = (x3 - x0) * 0.3;
    let mut m0 = 1.0 / m3;
    let center = (y3 - y0 - m3 * x3 + m0 * x0) / (m0 - m3);
    let (mut x2, mut x1) = (x3, 2.0 * center - x3);
    if x1 < x0 {
        x1 = x0;
        x2 = 2.0 * center - x1;
    } else if x2 - x1 < min_width {
        x1 = x2 - min_width;
        let new_center = (x2 + x1) * 0.5;
        m0 = (y3 - y0 - m3 * x3 + new_center * m3) / (new_center - x0);
    }
    let by1 = y3 - (m0 + m3) * (x2 - x1) * 0.5;
    Some(vec![
        line(ALL, x1, m0, by1),
        quad(x1 as f64, x1, 0.5 * (m3 - m0) / (x2 - x1), m0, by1),
        line(x2 as f64, pivot, c, pivot),
        quad(tx1 as f64, tx1, 0.5 * (tm3 - tm0) / (tx2 - tx1), tm0, ty1),
        line(tx2 as f64, tx2, tm3, ty2),
    ])
}
/// Of the channels apart (0 to 2) as one step, and of all of them (3) as another.
fn steps(c: [Curve; 4], out: &mut Vec<Op>) {
    let own: [Arc<Vec<Piece>>; 3] = std::array::from_fn(|i| Arc::new(c[i].clone().unwrap_or_default()));
    if own.iter().any(|v| !v.is_empty()) {
        out.push(Op::Pieces(own))
    }
    if let Some(m) = &c[3] {
        let m = Arc::new(m.clone());
        out.push(Op::Pieces([m.clone(), m.clone(), m]))
    }
}
pub(super) fn tone(n: &Node, forward: bool) -> Result<Vec<Op>> {
    only(n, &["style", "blacks", "shadows", "midtones", "highlights", "whites", "s_contrast"])?;
    let st = style(n)?;
    // the defaults of a style (GradingTone of OpenColorIO.h) and where it ends (GradingTonePreRender::FromStyle)
    let lin = st == Style::Lin;
    let pick = |l: (f64, f64), g: (f64, f64), v: (f64, f64)| match st {
        Style::Lin => l,
        Style::Log => g,
        Style::Video => v,
    };
    let blacks = rgbmsw(n, "blacks", false, false, pick((0.0, 4.0), (0.4, 0.4), (0.4, 0.4)))?;
    let shadows = rgbmsw(n, "shadows", false, true, pick((2.0, -7.0), (0.5, 0.0), (0.6, 0.0)))?;
    let midtones = rgbmsw(n, "midtones", true, false, pick((0.0, 8.0), (0.4, 0.6), (0.4, 0.7)))?;
    let highlights = rgbmsw(n, "highlights", false, true, pick((-2.0, 9.0), (0.3, 1.0), (0.2, 1.0)))?;
    let whites = rgbmsw(n, "whites", false, false, pick((0.0, 8.0), (0.4, 0.5), (0.5, 0.5)))?;
    let sc = n.get("s_contrast").map(number).transpose()?.unwrap_or(1.0);
    let (top, top_sc, bottom, pivot): (f32, f32, f32, f32) = if lin { (7.5, 6.5, -5.5, 0.0) } else { (1.0, 1.0, 0.0, 0.4) };
    let all = [blacks, shadows, midtones, highlights, whites];
    if all.iter().all(|v| v.c == [1.0; 4]) && sc == 1.0 {
        return Ok(vec![]);
    }
    // GradingTone::validate: blacks, midtones, whites 0.1 to 1.9, shadows and highlights 0.2 to 1.8, widths 0.01 or more, s_contrast 0.01 to 1.99, all a
    // millionth wider; shadows begin above their pivot, highlights below theirs
    const E: f64 = 0.000001;
    for (v, name, lo, hi) in [(&blacks, "blacks", 0.1, 1.9), (&midtones, "midtones", 0.1, 1.9), (&whites, "whites", 0.1, 1.9), (&shadows, "shadows", 0.2, 1.8), (&highlights, "highlights", 0.2, 1.8)] {
        ensure!(v.c.iter().all(|x| (lo - E..=hi + E).contains(&(*x as f64))), "line {}: {name} lie from {lo} to {hi}", n.line);
    }
    for (v, name) in [(&blacks, "blacks"), (&midtones, "midtones"), (&whites, "whites")] {
        ensure!(v.width >= 0.01 - E, "line {}: the width of {name} is below 0.01", n.line);
    }
    ensure!(shadows.start >= shadows.width + 0.01 - E, "line {}: shadows begin less than 0.01 above their pivot", n.line);
    ensure!(highlights.start <= highlights.width - (0.01 - E), "line {}: highlights begin less than 0.01 below their pivot", n.line);
    ensure!((0.01 - E..=1.99 - E).contains(&sc), "line {}: s_contrast lies from 0.01 to 1.99", n.line);
    // where whites and blacks lie after highlights and shadows (GradingTonePreRender::update), in double floats
    let hstart = highlights.start.min(highlights.width - 0.01);
    let hpivot = highlights.width;
    let hm = highlights.c[3] as f64;
    let wnew_start = faux_eval(whites.start, hstart, hpivot, hm, false);
    let wnew_end = faux_eval(whites.start + whites.width, hstart, hpivot, hm, false);
    let sstart = shadows.start.max(shadows.width + 0.01);
    let spivot = shadows.width;
    let sm = shadows.c[3] as f64;
    let bnew_start = faux_eval(blacks.start, spivot, sstart, sm, true);
    let bnew_end = faux_eval(blacks.start - blacks.width, spivot, sstart, sm, true);
    let (ws, ww, bs, bw) = (wnew_start as f32, (wnew_end - wnew_start) as f32, bnew_start as f32, (bnew_start - bnew_end) as f32);
    let mut ops = vec![];
    if lin {
        ops.push(linlog(true))
    }
    steps(std::array::from_fn(|i| mids(midtones.c[i], midtones.width as f32, midtones.start as f32, top, bottom)), &mut ops);
    let hs = |v: &Msw, shadow: bool| -> Result<[Curve; 4]> {
        let (start, pivot) = if shadow { (sstart as f32, spivot as f32) } else { (hstart as f32, hpivot as f32) };
        Ok([highlight_shadow(v.c[0], start, pivot, shadow)?, highlight_shadow(v.c[1], start, pivot, shadow)?, highlight_shadow(v.c[2], start, pivot, shadow)?, highlight_shadow(v.c[3], start, pivot, shadow)?])
    };
    steps(hs(&highlights, false)?, &mut ops);
    steps(std::array::from_fn(|i| white_black(whites.c[i], ws, ww, false)), &mut ops);
    steps(hs(&shadows, true)?, &mut ops);
    steps(std::array::from_fn(|i| white_black(blacks.c[i], bs, bw, true)), &mut ops);
    if let Some(s) = s_contrast(sc, top_sc, bottom, pivot) {
        let s = Arc::new(s);
        ops.push(Op::Pieces([s.clone(), s.clone(), s]))
    }
    if lin {
        ops.push(linlog(false))
    }
    // ClampMaxRGB: what goes beyond the largest half float does not become infinite; it is the last step either way
    let clamp = Op::Range { scale: 1.0, offset: 0.0, min: None, max: Some(65504.0) };
    let mut ops = if forward { ops } else { inverted(&ops)? };
    ops.push(clamp);
    Ok(ops)
}
/// HighlightFwdEval and ShadowFwdEval of GradingTone.cpp (in double floats).
fn faux_eval(t: f64, start: f64, pivot: f64, val: f64, shadow: bool) -> f64 {
    let (x0, x2) = (start, pivot);
    let (y0, y2, x1) = (x0, x2, x0 + (x2 - x0) * 0.5);
    let val = if shadow { val } else { 2.0 - val };
    let (k, fwd) = if val <= 1.0 { (val.max(0.01), true) } else { ((2.0 - val).max(0.01), false) };
    let (m0, m2) = if shadow { (k, 1.0) } else { (1.0, k) };
    let y1 = (0.5 / ((x2 - x1) + (x1 - x0))) * ((2.0 * y0 + m0 * (x1 - x0)) * (x2 - x1) + (2.0 * y2 - m2 * (x2 - x1)) * (x1 - x0));
    if fwd {
        let (tl, tr) = ((t - x0) / (x1 - x0), (t - x1) / (x2 - x1));
        let fl = y0 * (1.0 - tl * tl) + y1 * tl * tl + m0 * (1.0 - tl) * tl * (x1 - x0);
        let fr = y1 * (1.0 - tr) * (1.0 - tr) + y2 * (2.0 - tr) * tr + m2 * (tr - 1.0) * tr * (x2 - x1);
        let res = if t < x1 { fl } else { fr };
        let res = if t < x0 { y0 + (t - x0) * m0 } else { res };
        if t > x2 { y2 + (t - x2) * m2 } else { res }
    } else {
        let (cl, bl, al) = (y0 - t, m0 * (x1 - x0), y1 - y0 - m0 * (x1 - x0));
        let outl = (2.0 * cl) / (-(bl * bl - 4.0 * al * cl).sqrt() - bl) * (x1 - x0) + x0;
        let (cr, br, ar) = (y1 - t, 2.0 * y2 - 2.0 * y1 - m2 * (x2 - x1), y1 - y2 + m2 * (x2 - x1));
        let outr = (2.0 * cr) / (-(br * br - 4.0 * ar * cr).sqrt() - br) * (x2 - x1) + x1;
        let res = if t < y1 { outl } else { outr };
        let res = if t < y0 { x0 + (t - y0) / m0 } else { res };
        if t > y2 { x2 + (t - y2) / m2 } else { res }
    }
}
