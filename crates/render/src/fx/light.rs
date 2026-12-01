//! Glow, halation, light rays, graduated sky filter.
use super::*;

pub(super) static M: Module = Module::new("fx.light", &[include_str!("light.metal")]);

/// Where an effect of light begins. A threshold that has been set is light, as it always was. An untouched one says the same in the picture's own
/// terms: a share of what is bright in it (`Ctx::white`), and what is brighter than that counts no more than white does in a picture for a display
/// (the light of a sun glint is not its size).
#[derive(Clone, Copy)]
pub(crate) struct Level {
    pub threshold: f32,
    /// Light that the threshold is in units of; light is divided by it before anything else.
    pub scale: f32,
    /// What reaches this much above the threshold counts less; 0 = no limit.
    pub limit: f32,
}
impl Level {
    /// A threshold that is not set comes to what it is on a picture for a display, in what is bright in the clip. Set or not, the number is light of the
    /// scene: the same number gives the same picture.
    pub fn of(c: &Ctx, p: &P, id: &str) -> Level {
        let w = c.white();
        let t = p.f(id);
        if !p.on("scene_light") {
            return Level { threshold: t, scale: 1.0, limit: 0.0 };
        }
        let light = if p.auto(id) { (t * w).min(c.found.unwrap_or(f32::INFINITY)) } else { t };
        Level { threshold: light / w, scale: w, limit: (1.0 - light / w).max(0.05) }
    }
}
/// The part of a picture above a level in linear light at half size, tinted (linear rgb) and (de)saturated. Light in units of `level.scale`.
fn bright(c: &mut Ctx, t: &Tex, level: Level, knee: f32, tint: [f32; 4], sat: f32) -> Result<Tex> {
    let u = [[level.threshold, knee, 2.0, level.limit], [tint[0], tint[1], tint[2], sat], [1.0 / level.scale, 0.0, 0.0, 0.0]];
    c.pass(&M, "li_bright").ins(&[t]).u(&u).at(t.width().div_ceil(2), t.height().div_ceil(2), fmt::RGBA16F)
}
/// Sum of Gaussians whose widest component has a standard deviation of half the radius: a bright core with a long soft tail.
fn falloff(radius_px: f32) -> [(f32, f32); 4] {
    let s = radius_px * 0.5;
    [(s * 0.12, 0.24), (s * 0.28, 0.28), (s * 0.58, 0.28), (s * 1.1, 0.20)]
}
pub(crate) fn glow(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let tint = c.linear_color(p.v("color"));
    let b = Bloom {
        level: Level::of(c, p, "threshold"),
        knee: p.pct("knee"),
        radius: p.f("radius") * c.px,
        intensity: p.pct("intensity"),
        tint,
        saturation: p.pct("saturation"),
        blend: p.i("blend"),
    };
    bloom(c, t, &b)
}
pub(crate) struct Bloom {
    pub level: Level,
    /// Width of the threshold relative to it.
    pub knee: f32,
    /// Output px.
    pub radius: f32,
    pub intensity: f32,
    /// Linear.
    pub tint: [f32; 4],
    pub saturation: f32,
    /// GLOW_BLEND choice.
    pub blend: i32,
}
/// Light of the bright parts spread over their surroundings.
pub(crate) fn bloom(c: &mut Ctx, t: &Tex, b: &Bloom) -> Result<Tex> {
    if b.intensity <= 0.0 {
        return Ok(t.clone());
    }
    let h = bright(c, t, b.level, b.knee, b.tint, b.saturation)?;
    let h = blur::multi_gaussian(c, &h, &falloff(b.radius * 0.5))?;
    c.pass(&M, "li_glow").modes(&[b.blend]).ins(&[t, &h]).u(&[[b.intensity, 0.5, 0.0, 0.0]]).like(t)
}
pub(crate) fn halation(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let v = Halation {
        level: Level::of(c, p, "threshold"),
        radius: p.f("radius"),
        intensity: p.pct("intensity"),
        color: p.v("color"),
        spread: p.pct("spread"),
        background: p.pct("background"),
    };
    halate(c, t, &v)
}
pub(crate) struct Halation {
    pub level: Level,
    /// px@1080
    pub radius: f32,
    pub intensity: f32,
    pub color: [f32; 4],
    pub spread: f32,
    /// What the light of the picture under the halo is multiplied with.
    pub background: f32,
}
const HALATION_KNEE: f32 = 0.35;
pub(crate) fn halate(c: &mut Ctx, t: &Tex, v: &Halation) -> Result<Tex> {
    if v.intensity <= 0.0 && v.background == 1.0 {
        return Ok(t.clone());
    }
    let color = c.linear_color(v.color);
    let b = bright(c, t, v.level, HALATION_KNEE, [1.0; 4], -1.0)?;
    let s = v.radius * c.px * 0.25;
    let near = blur::multi_gaussian(c, &b, &[(s * 0.35, 0.6), (s * 0.8, 0.4)])?;
    let wide = blur::multi_gaussian(c, &b, &[(s * (1.0 + v.spread), 0.65), (s * (2.2 + 1.5 * v.spread), 0.35)])?;
    let u = [
        [color[0], color[1], color[2], v.level.threshold],
        [v.intensity * 2.2, 0.5, v.spread, HALATION_KNEE],
        [1.0 / v.level.scale, v.level.limit, v.background, 0.0],
    ];
    c.pass(&M, "li_halation").ins(&[t, &near, &wide]).u(&u).like(t)
}
pub(crate) fn light_rays(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (intensity, length) = (p.pct("intensity"), p.pct("length"));
    if intensity <= 0.0 || length <= 0.0 {
        return Ok(t.clone());
    }
    let tint = c.linear_color(p.v("color"));
    // rays cover much of the picture: they take half of what a halo does of the light that is far above the threshold
    let level = Level::of(c, p, "threshold");
    let level = Level { limit: level.limit * 0.5, ..level };
    let mut b = bright(c, t, level, 0.4, tint, 0.0)?;
    let ctr = p.v("center");
    let q = [ctr[0] * b.width() as f32, ctr[1] * b.height() as f32];
    // rays reach `length` of the way back to the light. Positions are geometric so that nested combs multiply out to one even comb.
    let reach = -(1.0 - length * 0.97).ln();
    let far = ctr[0].abs().max((1.0 - ctr[0]).abs()) * b.width() as f32 + ctr[1].abs().max((1.0 - ctr[1]).abs()) * b.height() as f32;
    let n = (reach * far / 1.5).cbrt().ceil().clamp(3.0, if c.quality() == Quality::Draft { 12.0 } else { 18.0 });
    let decay = 0.6 + p.pct("decay") * 5.0;
    let mut step = reach / n.powi(3);
    for _ in 0..3 {
        b = c.pass(&M, "li_rays").ins(&[&b]).u(&[[q[0], q[1], step, n], [decay, 0.0, 0.0, 0.0]]).like(&b)?;
        step *= n;
    }
    c.pass(&M, "li_glow").modes(&[0]).ins(&[t, &b]).u(&[[intensity * 1.6, 0.5, 0.0, 0.0]]).like(t)
}
pub(crate) fn sky_gradient(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (w, h) = (t.width() as f32, t.height() as f32);
    let (pos, a, color) = (p.v("position"), p.rad("angle"), c.linear_color(p.v("color")));
    // angle 0: the filter covers the top and fades downwards
    let u = [
        color,
        [pos[0] * w, pos[1] * h, -a.sin(), a.cos()],
        [p.f("softness") * h, p.pct("opacity") * color[3], p.f("blend"), p.f("exposure")],
    ];
    c.pass(&M, "li_sky").ins(&[t]).u(&u).like(t)
}
