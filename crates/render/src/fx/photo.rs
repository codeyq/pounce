//! Haze and detail as photographs have them (`method` precise): what is done keeps to the edges of things.
use super::*;

pub(super) static M: Module = Module::new("fx.photo", &[include_str!("photo.metal")]);

pub(crate) fn dehaze(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (amount, sat) = (p.pct("amount"), p.pct("saturation"));
    if amount == 0.0 && sat == 0.0 {
        return Ok(t.clone());
    }
    let (w, h) = (t.width().div_ceil(4), t.height().div_ceil(4));
    let q = c.px / 4.0;
    let mut d = c.pass(&M, "ph_haze_prep").ins(&[t]).at(w, h, fmt::RGBA16F)?;
    let r = (12.0 * q).round().max(1.0);
    for [x, y, most] in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 1.0], [0.0, 1.0, 1.0]] {
        d = c.pass(&M, "ph_haze_open").ins(&[&d]).u(&[[x, y, r, most]]).like(&d)?
    }
    let (mut air, mut first) = (d.clone(), 0.0f32);
    while first < 0.5 || air.width() > 1 || air.height() > 1 {
        air = c.pass(&M, "ph_haze_air").ins(&[&air]).u(&[[first, 0.0, 0.0, 0.0]]).at(air.width().div_ceil(4), air.height().div_ceil(4), fmt::RGBA32F)?;
        first = 1.0
    }
    let mut g = c.pass(&M, "ph_haze_guide").ins(&[&d, &air]).at(w, h, Fmt::RG16Float)?;
    for i in 0..((10.0 * q).max(1.0).log2().ceil() as i32 + 2) {
        g = c.pass(&M, "ph_haze_even").ins(&[&g]).u(&[[2f32.powi(i), 0.0, 0.0, 0.0]]).like(&g)?
    }
    c.pass(&M, "ph_haze").ins(&[t, &g, &air]).u(&[[amount, p.pct("shadows"), sat, 0.25]]).like(t)
}
/// Bases of a brightness, each wider than the one before (sigma in px), with what is across an edge (a step of so many codes) left out.
fn bases(c: &mut Ctx, y: &Tex, sigma: &[f32], edge: f32) -> Result<Vec<Tex>> {
    let (mut t, mut had, mut out) = (y.clone(), 0.0f32, vec![]);
    for s in sigma {
        // nine places at a distance have a variance of half its square; the distances double
        let more = (s * s - had).max(0.0);
        let n = ((6.0 * more + 1.0).log2() * 0.5).ceil().max(1.0);
        let first = (6.0 * more / (4f32.powf(n) - 1.0)).sqrt();
        for i in 0..n as i32 {
            t = c.pass(&M, "ph_base").ins(&[&t]).u(&[[first * 2f32.powi(i), 1.0 / edge, 0.0, 0.0]]).like(&t)?
        }
        (had, _) = (s * s, out.push(t.clone()))
    }
    Ok(out)
}
pub(crate) fn clarity(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let gains = ["structure", "clarity", "texture"].map(|k| p.pct(k));
    if gains.iter().all(|g| *g == 0.0) {
        return Ok(t.clone());
    }
    let y = c.pass(&spatial::M, "sp_luma").ins(&[t]).at(t.width(), t.height(), fmt::R16F)?;
    // (as far as something is asked for)
    let n = if gains[0] != 0.0 || p.pct("midtones") > 0.0 { 3 } else if gains[1] != 0.0 { 2 } else { 1 };
    let sigma: Vec<f32> = bands::BANDS[..n].iter().map(|s| s * c.px).collect();
    let mut low = bases(c, &y, &sigma, EDGE)?;
    low.resize(3, y.clone());
    let code = |x: f64| c.space.tf.encode(x) as f32;
    let (black, white) = if c.space.scene_referred() || pn_color::is_hdr(c.space) { (code(0.0), code(1.0)) } else { (0.0, 1.0) };
    let beside = (c.px * 0.35).round().clamp(1.0, 3.0);
    c.pass(&M, "ph_detail").ins(&[t, &y, &low[0], &low[1], &low[2]]).u(&[[gains[0], gains[1], gains[2], p.pct("midtones")], [black, white, beside, 0.0]]).like(t)
}
/// A step of so many codes is an edge (a stop of light is 0.073 of them).
const EDGE: f32 = 0.07;
/// The picture with the brightness and the colour that are around each place, up to its edges. The colour goes no further from its own than a camera is off beside one.
pub(crate) fn around(c: &mut Ctx, t: &Tex, light: bool, colour: bool) -> Result<Tex> {
    let y = c.pass(&spatial::M, "sp_luma").ins(&[t]).at(t.width(), t.height(), fmt::R16F)?;
    let base = if light {
        // (a pixel of an edge is of one side here and of the other there: even along the edge)
        let s = (c.px * 0.3).clamp(0.6, 1.2);
        let b = bases(c, &y, &[LIGHT.0 * c.px], LIGHT.1)?.remove(0);
        blur::gaussian(c, &b, s, s)?
    } else {
        y
    };
    let k = if colour {
        let (w, h) = (t.width().div_ceil(2), t.height().div_ceil(2));
        let s = (COLOUR * c.px * 0.5).max(1.5);
        let a = c.pass(&M, "ph_colour_first").ins(&[t]).at(w, h, fmt::RGBA32F)?;
        let b = c.pass(&M, "ph_colour_second").ins(&[t]).at(w, h, Fmt::RG16Float)?;
        let (a, b) = (blur::gaussian(c, &a, s, s)?, blur::gaussian(c, &b, s, s)?);
        let k = c.pass(&M, "ph_colour_line").ins(&[&a, &b]).at(w, h, fmt::RGBA16F)?;
        blur::gaussian(c, &k, s * 0.6, s * 0.6)?
    } else {
        dummy2()
    };
    // (it is only gone by: half floats are enough, and half of the memory)
    c.pass(&M, "ph_around").modes(&[colour as i32]).ins(&[t, &base, &k]).at(t.width(), t.height(), fmt::RGBA16F)
}
/// How far `around` looks, in pixels of a frame `h` high.
pub(crate) fn reach(light: bool, colour: bool, h: u32) -> f32 {
    let far = if light { 3.0 * LIGHT.0 + 4.0 } else { 0.0 };
    16.0 + far.max(if colour { 6.5 * COLOUR } else { 0.0 }) * h as f32 / 1080.0
}
/// How far around, sigma in px@1080; of light also how large a step of codes is an edge.
const LIGHT: (f32, f32) = (22.0, 0.05);
const COLOUR: f32 = 7.0;
