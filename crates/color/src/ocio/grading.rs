//! The grading transforms of version 2: GradingPrimaryTransform (here), GradingToneTransform (`tone`), GradingRGBCurveTransform (`mod.rs`), as OpenColorIO
//! 2.5.0 reads and applies them (src/OpenColorIO/OCIOYaml.cpp, ops/gradingprimary/GradingPrimary.cpp and GradingPrimaryOpCPU.cpp, BSD-3-Clause, Copyright
//! Contributors to the OpenColorIO Project). Primary grades are steps that there are already: matrices, powers that mirror, a range that holds.
use super::{Node, Op, V, nums, number, only, text};
use crate::clf::Curve;
use pn_base::*;

/// Red, green, blue, and the master that goes with all three.
#[derive(Clone, Copy, Debug)]
pub(super) struct Rgbm {
    pub c: V,
    pub m: f64,
}
impl Rgbm {
    /// Each channel with the master: added, or times.
    pub fn plus(&self) -> V {
        self.c.map(|c| c + self.m)
    }
    pub fn times(&self) -> V {
        self.c.map(|c| c * self.m)
    }
}
/// `{rgb: [r, g, b], master: m}`: both are there (OCIOYaml.cpp, load of GradingRGBM).
pub(super) fn rgbm(n: &Node, key: &str, or: f64) -> Result<Rgbm> {
    let Some(v) = n.get(key) else { return Ok(Rgbm { c: [or; 3], m: or }) };
    only(v, &["rgb", "master"]).with_context(|| format!("line {}: {key}", v.line))?;
    let rgb = nums(v, "rgb")?.unwrap_or_default();
    let m = v.get("master").map(number).transpose()?;
    match (rgb.as_slice(), m) {
        ([r, g, b], Some(m)) => Ok(Rgbm { c: [*r, *g, *b], m }),
        _ => bail!("line {}: {key} has rgb (three numbers) and master, both", v.line),
    }
}
/// The style of a grading transform: log, linear or video (GradingStyleFromString, any case).
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Style {
    Log,
    Lin,
    Video,
}
pub(super) fn style(n: &Node) -> Result<Style> {
    Ok(match text(n, "style").to_ascii_lowercase().as_str() {
        "log" | "" => Style::Log,
        "linear" => Style::Lin,
        "video" => Style::Video,
        s => bail!("line {}: the style '{s}' is not known: log, linear or video", n.line),
    })
}
fn scaled(k: V, o: V) -> Op {
    Op::Matrix(std::array::from_fn(|r| std::array::from_fn(|c| if c == 3 { o[r] } else if c == r { k[r] } else { 0.0 })))
}
/// Around a pivot: (x - p) * k + p.
fn about(k: V, p: f64) -> Op {
    scaled(k, k.map(|k| p * (1.0 - k)))
}
/// sign * |x - black| / range ^ gamma * range + black.
fn gamma(g: V, black: f64, white: f64) -> Vec<Op> {
    if g.iter().all(|g| *g as f32 == 1.0) {
        return vec![];
    }
    let range = white - black;
    vec![scaled([1.0 / range; 3], [-black / range; 3]), Op::Curve(g.map(|g| Curve::Pow(g, 1, true))), scaled([range; 3], [black; 3])]
}
/// sign * |x / pivot| ^ contrast * pivot.
fn lin_contrast(c: V, pivot: f64) -> Vec<Op> {
    if c.iter().all(|c| *c as f32 == 1.0) {
        return vec![];
    }
    vec![scaled([1.0 / pivot; 3], [0.0; 3]), Op::Curve(c.map(|c| Curve::Pow(c, 1, true))), scaled([pivot; 3], [0.0; 3])]
}
/// Luma of Rec.709 (GradingPrimaryOpCPU.cpp, ApplySaturation).
fn saturation(s: f64) -> Op {
    const L: V = [0.2126, 0.7152, 0.0722];
    Op::Matrix(std::array::from_fn(|r| std::array::from_fn(|c| if c == 3 { 0.0 } else { (1.0 - s) * L[c] + if c == r { s } else { 0.0 } })))
}
/// GradingPrimaryTransform, in the direction asked (the way back as OpenColorIO has it, where it says what a value of 0 does).
pub(super) fn primary(n: &Node, forward: bool) -> Result<Vec<Op>> {
    only(n, &["style", "brightness", "contrast", "gamma", "offset", "exposure", "lift", "gain", "pivot", "saturation", "clamp"])?;
    let st = style(n)?;
    let (b, c, g) = (rgbm(n, "brightness", 0.0)?, rgbm(n, "contrast", 1.0)?, rgbm(n, "gamma", 1.0)?);
    let (o, e, l, gain) = (rgbm(n, "offset", 0.0)?, rgbm(n, "exposure", 0.0)?, rgbm(n, "lift", 0.0)?, rgbm(n, "gain", 1.0)?);
    let sat = n.get("saturation").map(number).transpose()?.unwrap_or(1.0);
    let (mut pivot, mut black, mut white) = (if st == Style::Log { -0.2 } else { 0.18 }, 0.0, 1.0);
    if let Some(p) = n.get("pivot") {
        only(p, &["contrast", "black", "white"]).with_context(|| format!("line {}: pivot", p.line))?;
        ensure!(!p.map().is_empty(), "line {}: at least one of the pivot values must be provided", p.line);
        pivot = p.get("contrast").map(number).transpose()?.unwrap_or(pivot);
        black = p.get("black").map(number).transpose()?.unwrap_or(black);
        white = p.get("white").map(number).transpose()?.unwrap_or(white);
    }
    let (mut lo, mut hi) = (None, None);
    if let Some(k) = n.get("clamp") {
        only(k, &["black", "white"]).with_context(|| format!("line {}: clamp", k.line))?;
        ensure!(!k.map().is_empty(), "line {}: at least one of the clamp values must be provided", k.line);
        lo = k.get("black").map(number).transpose()?;
        hi = k.get("white").map(number).transpose()?;
    }
    // GradingPrimary::validate
    const LEAST: f64 = 0.01 - 0.000001;
    ensure!(st == Style::Lin || g.c.iter().chain([&g.m]).all(|x| *x >= LEAST), "line {}: gamma below 0.01", n.line);
    ensure!(st != Style::Lin || c.c.iter().chain([&c.m]).all(|x| *x >= LEAST), "line {}: contrast below 0.01", n.line);
    ensure!(white - black >= LEAST, "line {}: the black pivot is not below the white one", n.line);
    ensure!(lo.zip(hi).is_none_or(|(a, b)| a <= b), "line {}: the black clamp is not below the white one", n.line);
    let clamp = (lo.is_some() || hi.is_some()).then_some(Op::Range { scale: 1.0, offset: 0.0, min: lo, max: hi });
    let back_sat = (sat != 1.0).then(|| saturation(1.0 / if sat != 0.0 { sat } else { 1.0 }));
    let ops: Vec<Option<Op>> = match (st, forward) {
        (Style::Log, true) => {
            let p = 0.5 + pivot * 0.5;
            let mut v = vec![Some(scaled([1.0; 3], b.plus().map(|x| x * 6.25 / 1023.0))), Some(about(c.times(), p))];
            v.extend(gamma(g.times().map(|x| 1.0 / x), black, white).into_iter().map(Some));
            v.extend([(sat != 1.0).then(|| saturation(sat)), clamp]);
            v
        }
        (Style::Log, false) => {
            let p = 0.5 + pivot * 0.5;
            let mut v = vec![clamp, back_sat];
            v.extend(gamma(g.times(), black, white).into_iter().map(Some));
            v.extend([Some(about(c.times().map(|x| 1.0 / if x == 0.0 { 1.0 } else { x }), p)), Some(scaled([1.0; 3], b.plus().map(|x| -x * 6.25 / 1023.0)))]);
            v
        }
        (Style::Lin, true) => {
            let p = 0.18 * 2f64.powf(pivot);
            let mut v = vec![Some(scaled([1.0; 3], o.plus())), Some(scaled(e.plus().map(|x| 2f64.powf(x)), [0.0; 3]))];
            v.extend(lin_contrast(c.times(), p).into_iter().map(Some));
            v.extend([(sat != 1.0).then(|| saturation(sat)), clamp]);
            v
        }
        (Style::Lin, false) => {
            let p = 0.18 * 2f64.powf(pivot);
            let mut v = vec![clamp, back_sat];
            v.extend(lin_contrast(c.times().map(|x| 1.0 / x), p).into_iter().map(Some));
            v.extend([Some(scaled(e.plus().map(|x| 1.0 / 2f64.powf(x)), [0.0; 3])), Some(scaled([1.0; 3], o.plus().map(|x| -x)))]);
            v
        }
        (Style::Video, f) => {
            let gains = gain.times().map(|x| if x == 0.0 { 1.0 } else { x });
            let lift = l.plus();
            let shift: V = std::array::from_fn(|i| o.plus()[i] + lift[i]);
            let den: V = std::array::from_fn(|i| white / gains[i] + lift[i] - black);
            if f {
                let slope = den.map(|d| (white - black) / if d == 0.0 { 1.0 } else { d });
                let mut v = vec![Some(scaled([1.0; 3], shift)), Some(about(slope, black))];
                v.extend(gamma(g.times().map(|x| 1.0 / x), black, white).into_iter().map(Some));
                v.extend([(sat != 1.0).then(|| saturation(sat)), clamp]);
                v
            } else {
                let slope = den.map(|d| d / (white - black));
                let mut v = vec![clamp, back_sat];
                v.extend(gamma(g.times(), black, white).into_iter().map(Some));
                v.extend([Some(about(slope, black)), Some(scaled([1.0; 3], shift.map(|x| -x)))]);
                v
            }
        }
    };
    Ok(ops.into_iter().flatten().collect())
}
