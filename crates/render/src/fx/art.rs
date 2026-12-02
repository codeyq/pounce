//! Artistic looks: emboss, prism, pencil, watercolor, abstraction, halftone, dither.
use super::*;

pub(super) static M: Module = Module::new("fx.art", &[include_str!("art.metal")]);

pub(crate) fn emboss(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (size, a) = (p.f("size") * c.px, p.rad("angle"));
    let grey = c.space.tf.encode(0.18) as f32;
    let u = [[a.cos() * size * 0.5, a.sin() * size * 0.5, p.pct("strength"), grey]];
    c.pass(&M, "at_emboss").modes(&[p.i("mode"), 0]).ins(&[t]).u(&u).out(t)
}
pub(crate) fn prism(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let d = p.f("distance") * c.px;
    if d <= 0.0 || p.pct("center_share") >= 1.0 {
        return Ok(t.clone());
    }
    let u = [[d, p.rad("angle"), p.i("faces").max(2) as f32, p.pct("center_share")], [p.pct("spread") * 0.25, 0.0, 0.0, 0.0]];
    c.pass(&M, "at_prism").modes(&[0, p.i("edge")]).ins(&[t]).u(&u).out(t)
}
/// What a brush of `radius` px makes of a picture, straight colours, and how much smaller it is.
fn brush(c: &mut Ctx, t: &Tex, radius: f32) -> Result<(Tex, f32)> {
    // the brush is five texels or less: what is larger is made smaller
    let k = (0..6).find(|k| radius / (1u32 << k) as f32 <= 5.0).unwrap_or(6);
    let f = 1u32 << k;
    let s = c.pass(&M, "at_small").ins(&[t]).u(&[[f as f32, 0.0, 0.0, 0.0]]).at(t.width().div_ceil(f), t.height().div_ceil(f), fmt::RGBA16F)?;
    let r = radius / f as f32;
    if r < 0.5 {
        return Ok((s, 1.0 / f as f32));
    }
    Ok((c.pass(&M, "at_brush").ins(&[&s]).u(&[[r, 0.0, 0.0, 0.0]]).like(&s)?, 1.0 / f as f32))
}
/// The picture soft by the width of a line, what a step of brightness is multiplied with to be 1 there (as of `stylize::edge_detect`), and how much of a line
/// is left where it is finer than a pixel can be.
fn for_lines(c: &mut Ctx, t: &Tex, width: f32) -> Result<(Tex, f32, f32)> {
    const DERIVATIVE: f32 = 0.36;
    let wanted = width * c.px * 0.6;
    let s = wanted.max(DERIVATIVE.sqrt());
    let pre = (s * s - DERIVATIVE).sqrt();
    Ok((blur::gaussian(c, t, pre, pre)?, s * std::f32::consts::TAU.sqrt(), (wanted / s).clamp(0.0, 1.0)))
}
pub(crate) fn pencil(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (edges, gain, thin) = for_lines(c, t, p.f("width"))?;
    let tone = blur::gaussian(c, t, 2.5 * c.px, 2.5 * c.px)?;
    let a = p.rad("angle");
    let u = [
        c.code_color(p.v("color")),
        c.code_color(p.v("paper")),
        [gain, p.pct("lines") * thin, p.pct("shade"), (p.f("spacing") * c.px).max(0.5)],
        [a.cos(), a.sin(), 1.0 / c.px, 0.0],
    ];
    c.pass(&M, "at_pencil").ins(&[t, &edges, &tone]).u(&u).out(t)
}
pub(crate) fn watercolor(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let radius = p.f("radius") * c.px;
    let (b, k) = brush(c, t, radius)?;
    // the slope of a texel of the brushed picture in the width of the brush
    let gain = (radius * k).max(0.5) * 0.8;
    let u = [[k, p.pct("edges"), p.pct("wet") * p.f("radius") * c.px * 2.2, p.pct("paper")], [p.pct("saturation"), 1.0 / c.px, p.f("seed"), gain]];
    c.pass(&M, "at_water").ins(&[t, &b]).u(&u).out(t)
}
pub(crate) fn abstraction(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (b, k) = brush(c, t, p.f("radius") * c.px)?;
    let (edges, gain, thin) = for_lines(c, t, p.f("width"))?;
    let u = [[k, p.i("levels").max(2) as f32, p.pct("softness"), p.pct("lines") * thin], [gain, 0.0, 0.0, 0.0]];
    c.pass(&M, "at_abstract").ins(&[t, &b, &edges]).u(&u).out(t)
}
/// How high the screen 0.5 + (cos x + cos y) / 4 is where it covers so many 64ths with what is higher.
pub(crate) fn screen() -> &'static [f32; 65] {
    static T: OnceLock<[f32; 65]> = OnceLock::new();
    T.get_or_init(|| {
        const N: usize = 512;
        let at = |i: usize| ((i as f64 + 0.5) / N as f64 * std::f64::consts::TAU).cos();
        let mut v: Vec<f64> = (0..N * N).map(|i| 0.5 + 0.25 * (at(i % N) + at(i / N))).collect();
        v.sort_by(|a, b| b.total_cmp(a));
        std::array::from_fn(|k| v[(k * (N * N) / 64).min(N * N - 1)] as f32)
    })
}
pub(crate) fn halftone(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (size, a) = (p.f("size") * c.px, p.rad("angle"));
    let b = blur::gaussian(c, t, size * 0.3, size * 0.3)?;
    let u = [c.linear_color(p.v("ink")), c.linear_color(p.v("paper")), [size.max(0.5), a.cos(), a.sin(), p.pct("softness")], [size / c.k.max(1e-6), 0.0, 0.0, 0.0]];
    c.pass(&M, "at_half").modes(&[p.i("mode"), 0]).ins(&[t, &b]).u(&u).data(screen()).out(t)
}
pub(crate) fn dither(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (size, strength) = ((p.f("size") * c.px).max(0.25), p.pct("strength"));
    if strength <= 0.0 {
        return Ok(t.clone());
    }
    let b = if size > 1.0 { blur::gaussian(c, t, size * 0.45, size * 0.45)? } else { t.clone() };
    let u = [[p.i("levels").max(2) as f32, size, strength, p.on("mono") as u8 as f32], [0.0; 4]];
    c.pass(&M, "at_dither").modes(&[p.i("pattern"), 0]).ins(&[t, &b]).u(&u).out(t)
}
