//! New tones: split tone, monochrome, colours drawn towards one, threshold.
use super::*;

pub(super) static M: Module = Module::new("fx.tones", &[include_str!("tones.metal")]);

const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];
/// What a tint adds at its fullest: the colour about its own luminance (then it adds none), or about the middle.
pub(super) fn tone_of(v: [f32; 4], preserve: bool) -> [f32; 4] {
    let y = if preserve { v[0] * LUMA[0] + v[1] * LUMA[1] + v[2] * LUMA[2] } else { 0.5 };
    [v[0] - y, v[1] - y, v[2] - y, 0.0]
}
/// Codes of a display, whatever the picture is encoded in: the tints are shares of its range.
fn shown(v: [f32; 4]) -> [f32; 4] {
    let code = |x: f32| Transfer::Srgb.decode(x as f64).powf(1.0 / 2.4) as f32;
    [code(v[0]), code(v[1]), code(v[2]), v[3]]
}
pub(crate) struct Split {
    pub shadows: [f32; 4],
    pub highlights: [f32; 4],
    pub strength: f32,
    /// -1..1
    pub balance: f32,
    pub preserve: bool,
}
pub(crate) fn split(c: &mut Ctx, t: &Tex, s: &Split) -> Result<Tex> {
    if s.strength <= 0.0 {
        return Ok(t.clone());
    }
    let u = [
        tone_of(shown(s.shadows), s.preserve),
        tone_of(shown(s.highlights), s.preserve),
        [s.strength, 0.5 - 0.35 * s.balance, 0.0, 0.0],
    ];
    c.pass(&M, "to_split").ins(&[t]).u(&u).out(t)
}
pub(crate) fn split_tone(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let s = Split {
        shadows: p.v("shadows"),
        highlights: p.v("highlights"),
        strength: p.pct("strength"),
        balance: p.pct("balance"),
        preserve: p.on("preserve"),
    };
    split(c, t, &s)
}
/// A scanned negative as the scene was: density above the base, from the thinnest to the densest part, is light from the darkest to the brightest.
pub(crate) fn negative(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (base, thin, dense) = (p.v("base"), p.v("thin"), p.v("dense"));
    let bw = (p.i("film") == 1) as u8 as f32;
    c.pass(&M, "to_negative").ins(&[t]).u(&[[base[0], base[1], base[2], bw], [thin[0], thin[1], thin[2], p.f("range")], [dense[0], dense[1], dense[2], 0.0]]).like(t)
}
pub(crate) fn monochrome(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let amount = p.pct("amount");
    if amount <= 0.0 {
        return Ok(t.clone());
    }
    let w = ["red", "green", "blue"].map(|k| p.pct(k));
    let sum: f32 = w.iter().sum();
    // weights that make nothing of white cannot be brought back to it
    let k = if p.on("normalize") && sum > 0.01 { 1.0 / sum } else { 1.0 };
    c.pass(&M, "to_mono").ins(&[t]).u(&[[w[0] * k, w[1] * k, w[2] * k, amount], [0.0; 4], [0.0; 4]]).like(t)
}
pub(crate) fn color_compress(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let part = ["hue", "saturation", "luminance"].map(|k| p.pct(k));
    if part.iter().all(|x| *x <= 0.0) {
        return Ok(t.clone());
    }
    let v = p.v("target").map(|x| Transfer::Srgb.decode(x as f64) as f32);
    let y = (v[0] * LUMA[0] + v[1] * LUMA[1] + v[2] * LUMA[2]).max(1e-5);
    let q = [(2.0 * v[0] - v[1] - v[2]) * 0.408_248_3 / y, (v[1] - v[2]) * std::f32::consts::FRAC_1_SQRT_2 / y];
    let range = p.rad("range");
    let u = [[q[0], q[1], y, 0.0], [range, range * p.pct("softness"), 0.0, 0.0], [part[0], part[1], part[2], 0.0]];
    c.pass(&M, "to_compress").ins(&[t]).u(&u).like(t)
}
pub(crate) fn threshold(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let u = [c.code_color(p.v("dark")), c.code_color(p.v("light")), [p.f("level"), p.pct("softness"), 0.0, 0.0]];
    c.pass(&M, "to_threshold").ins(&[t]).u(&u).out(t)
}
