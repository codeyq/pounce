//! Damage of tape and of compression.
use super::*;

pub(super) static M: Module = Module::new("fx.tape", &[include_str!("tape.metal")]);

/// White, and what an amplitude of one code value is in these pictures.
fn codes(c: &Ctx) -> (f32, f32) {
    let code = |x: f64| c.space.tf.encode(x) as f32;
    if pn_color::is_hdr(c.space) { (code(1.0), (code(1.0) - code(0.18)) / 0.5105) } else { (1.0, 1.0) }
}
pub(crate) fn vhs(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let v = ["noise", "tracking", "bleed", "softness", "lines", "jitter"].map(|k| p.pct(k));
    if v.iter().all(|x| *x <= 0.0) {
        return Ok(t.clone());
    }
    let frame = c.frame_index().rem_euclid(1 << 22) as u32;
    let (white, amp) = codes(c);
    let u = [
        [v[0], v[1], v[2], v[3]],
        [v[4], v[5], c.px, t.height() as f32 / c.px],
        [white, amp, 0.0, 0.0],
        [f32::from_bits(p.i("seed").max(0) as u32), f32::from_bits(frame), 0.0, 0.0],
    ];
    c.pass(&M, "tp_vhs").ins(&[t]).u(&u).like(t)
}
/// Steps of the codes of eight bits at a quality of 0..1: half is one step, as in JPEG.
pub(super) fn steps(quality: f32) -> f32 {
    let q = quality.clamp(0.01, 1.0);
    let k = if q < 0.5 { 0.5 / q } else { 2.0 - 2.0 * q };
    k.max(0.02) / 255.0
}
pub(crate) fn jpeg_damage(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    // one pixel of the coder
    let k = (p.f("block") * c.px / 8.0).max(0.05);
    let coarse = p.on("chroma");
    let size = |n: u32| (n as f32 / k).ceil().clamp(8.0, 8192.0) as u32;
    let (w, h) = (size(t.width()), size(t.height()));
    let u = [[k, steps(p.pct("quality")) * codes(c).1, coarse as u8 as f32, 0.0], [0.0; 4]];
    let x = c.pass(&M, "tp_coder").ins(&[t]).u(&u).at(w, h, fmt::RGBA16F)?;
    let half = if coarse { c.pass(&M, "tp_half").ins(&[&x]).at(w.div_ceil(2), h.div_ceil(2), fmt::RGBA16F)? } else { x.clone() };
    let y = c.pass(&M, "tp_dct").modes(&[0]).ins(&[&x]).u(&u).grid(Grid::Tiles(8)).like(&x)?;
    let ch = c.pass(&M, "tp_dct").modes(&[1]).ins(&[&half]).u(&u).grid(Grid::Tiles(8)).like(&half)?;
    c.pass(&M, "tp_decoder").ins(&[t, &y, &ch]).u(&u).like(t)
}
