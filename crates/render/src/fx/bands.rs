//! Contrast by the size of detail (clarity), and light scattered by a filter in front of the lens (diffusion).
use super::*;

pub(super) static M: Module = Module::new("fx.bands", &[include_str!("bands.metal")]);

/// Where the bands begin and end, sigma in px@1080: texture is finer than the first, structure coarser than the second.
pub(super) const BANDS: [f32; 3] = [2.5, 20.0, 160.0];
const BAND: f32 = 0.9203;
pub(crate) fn clarity(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let gains = ["structure", "clarity", "texture"].map(|k| p.pct(k));
    if gains.iter().all(|g| *g == 0.0) {
        return Ok(t.clone());
    }
    // a band between two blurs of which one is eight times the other lets through 0.9203 of a wave in its middle: the setting is what comes out
    let gains = [gains[0] / BAND, gains[1] / BAND, gains[2]];
    // brightness by its coverage
    let y = c.pass(&spatial::M, "sp_detail").modes(&[1, 1]).ins(&[t]).at(t.width(), t.height(), Fmt::RG16Float)?;
    let mut low = vec![];
    for (i, s) in BANDS.iter().enumerate() {
        // a band that nothing is done to is not looked for
        let used = match i {
            0 => gains[2] != 0.0 || gains[1] != 0.0,
            1 => gains[1] != 0.0 || gains[0] != 0.0,
            _ => gains[0] != 0.0 || p.pct("midtones") > 0.0,
        };
        let s = s * c.px;
        low.push(if used { blur::gaussian(c, &y, s, s)? } else { y.clone() })
    }
    let coded = c.space.scene_referred();
    let code = |x: f64| c.space.tf.encode(x) as f32;
    let (black, white) = if coded || pn_color::is_hdr(c.space) { (code(0.0), code(1.0)) } else { (0.0, 1.0) };
    let u = [[gains[0], gains[1], gains[2], p.pct("midtones")], [black, white, 0.2 * (white - black), 0.0]];
    c.pass(&M, "bd_clarity").ins(&[t, &y, &low[0], &low[1], &low[2]]).u(&u).like(t)
}
/// What the filter makes of a point of light: sigma as a share of the size, share of the scattered light.
pub(super) const HALO: [(f32, f32); 4] = [(0.06, 0.28), (0.18, 0.28), (0.5, 0.26), (1.2, 0.18)];
/// Sigma of the veil, as a share of the height.
const VEIL: f32 = 0.35;
pub(crate) struct Diffusion {
    pub strength: f32,
    /// Output px.
    pub size: f32,
    pub highlights: f32,
    pub black: f32,
}
pub(crate) fn diffuse(c: &mut Ctx, t: &Tex, d: &Diffusion) -> Result<Tex> {
    if d.strength <= 0.0 && d.black <= 0.0 {
        return Ok(t.clone());
    }
    // the narrow part of the halo has to be seen: at a size where it is finer than two pixels everything is done at that of the picture
    let f = if HALO[0].0 * d.size * 0.5 < 1.5 { 1 } else { 2 };
    let u = [[d.strength * 0.8, d.highlights, d.black * 0.15, 1.0 / f as f32]];
    let (w, h) = (t.width().div_ceil(2), t.height().div_ceil(2));
    let x = c.pass(&M, "bd_scatter").modes(&[f as i32]).ins(&[t]).u(&u).at(t.width().div_ceil(f), t.height().div_ceil(f), fmt::RGBA16F)?;
    // reading it back (and making it smaller) softens by a little itself
    let own = 1.0 / 3.0 + if f == 2 { 1.0 / 12.0 } else { 0.0 };
    let list = HALO.map(|(s, k)| (((s * d.size * 0.5 / f as f32).powi(2) - own).max(0.0).sqrt(), k));
    let halo = blur::multi_gaussian(c, &x, &list)?;
    let veil = if d.black > 0.0 {
        let l = c.pass(&spatial::M, "sp_lin_half").modes(&[0, 1]).ins(&[t]).at(w, h, fmt::RGBA16F)?;
        blur::gaussian_low(c, &l, h as f32 * VEIL)?.0
    } else {
        dummy2()
    };
    c.pass(&M, "bd_diffuse").ins(&[t, &halo, &veil]).u(&u).like(t)
}
pub(crate) fn diffusion(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let d = Diffusion {
        strength: p.pct("strength"),
        size: p.f("size") * c.px,
        highlights: p.pct("highlights"),
        black: p.pct("black"),
    };
    diffuse(c, t, &d)
}
