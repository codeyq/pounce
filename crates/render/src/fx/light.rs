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
    /// What is darker than this counts less the darker it is; 0 = everything counts (`found_light::DIM`).
    pub dim: f32,
}
impl Level {
    /// A threshold that is not set comes to what it is on a picture for a display, in what is bright in the clip. Set or not, the number is light of the
    /// scene: the same number gives the same picture.
    pub fn of(c: &Ctx, p: &P, id: &str) -> Level {
        let w = c.white();
        let t = p.f(id);
        if !p.on("scene_light") {
            return Level { threshold: t, scale: 1.0, limit: 0.0, dim: 0.0 };
        }
        let light = if p.auto(id) { (t * w).min(c.found.unwrap_or(f32::INFINITY)) } else { t };
        let dim = if c.found.is_some() { pn_model::found_light::DIM / w } else { 0.0 };
        Level { threshold: light / w, scale: w, limit: (1.0 - light / w).max(0.05), dim }
    }
}
/// The part of a picture above a level in linear light at half size, tinted (linear rgb) and (de)saturated. Light in units of `level.scale`.
pub(crate) fn bright(c: &mut Ctx, t: &Tex, level: Level, knee: f32, tint: [f32; 4], sat: f32) -> Result<Tex> {
    let u = [[level.threshold, knee, 2.0, level.limit], [tint[0], tint[1], tint[2], sat], [1.0 / level.scale, level.dim, 0.0, 0.0]];
    c.pass(&M, "li_bright").ins(&[t]).u(&u).at(t.width().div_ceil(2), t.height().div_ceil(2), fmt::RGBA16F)
}
/// Sum of Gaussians whose widest component has a standard deviation of half the radius: a bright core with a long soft tail.
pub(crate) fn falloff(radius_px: f32) -> [(f32, f32); 4] {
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
        [1.0 / v.level.scale, v.level.limit, v.background, v.level.dim],
    ];
    c.pass(&M, "li_halation").ins(&[t, &near, &wide]).u(&u).like(t)
}
/// Where rays come from.
pub(crate) enum From {
    /// A place, in shares of the frame.
    Point([f32; 2]),
    /// The way they go, a unit vector.
    Direction([f32; 2]),
}
/// Light (at half size) smeared away from where it comes from: `length` of the way back to a place, or that share of the height in a direction.
pub(crate) fn beams(c: &mut Ctx, b: &Tex, from: From, length: f32, decay: f32) -> Result<Tex> {
    let mut b = b.clone();
    let (w, h) = (b.width() as f32, b.height() as f32);
    let most = if c.quality() == Quality::Draft { 12.0 } else { 18.0 };
    let taps = |far: f32| (far / 1.5).cbrt().ceil().clamp(3.0, most);
    match from {
        From::Point(ctr) => {
            let q = [ctr[0] * w, ctr[1] * h];
            // rays reach `length` of the way back to the light. Positions are geometric so that nested combs multiply out to one even comb.
            let reach = -(1.0 - length * 0.97).ln();
            let n = taps(reach * (ctr[0].abs().max((1.0 - ctr[0]).abs()) * w + ctr[1].abs().max((1.0 - ctr[1]).abs()) * h));
            let mut step = reach / n.powi(3);
            for _ in 0..3 {
                b = c.pass(&M, "li_rays").modes(&[0]).ins(&[&b]).u(&[[q[0], q[1], step, n], [decay, 0.0, 0.0, 0.0]]).like(&b)?;
                step *= n;
            }
        }
        From::Direction(v) => {
            // the same with even steps: as long as `length` of the height of the picture
            let reach = length * h;
            let n = taps(reach);
            let mut step = reach / n.powi(3);
            for _ in 0..3 {
                b = c.pass(&M, "li_rays").modes(&[3]).ins(&[&b]).u(&[[v[0], v[1], step, n], [decay / reach.max(1e-3), 0.0, 0.0, 0.0]]).like(&b)?;
                step *= n;
            }
        }
    }
    Ok(b)
}
/// `outlines`: the ones of the effect, where the light comes from them.
pub(crate) fn light_rays(c: &mut Ctx, p: &P, t: &Tex, outlines: Option<&Tex>) -> Result<Tex> {
    let (intensity, length) = (p.pct("intensity"), p.pct("length"));
    if intensity <= 0.0 || length <= 0.0 {
        return Ok(t.clone());
    }
    let tint = c.linear_color(p.v("color"));
    // rays cover much of the picture: they take half of what a halo does of the light that is far above the threshold
    let level = Level::of(c, p, "threshold");
    let level = Level { limit: level.limit * 0.5, ..level };
    let half = (t.width().div_ceil(2), t.height().div_ceil(2));
    let of = p.i("source");
    let b = match (of, outlines) {
        // what is there shines, as bright as white, whatever it shows
        (1, _) => c.pass(&M, "li_covered").modes(&[0]).ins(&[t, t]).u(&[tint]).at(half.0, half.1, fmt::RGBA16F)?,
        // the light in outlines, all of it
        (2, Some(m)) => c.pass(&M, "li_covered").modes(&[1]).ins(&[t, m]).u(&[tint]).at(half.0, half.1, fmt::RGBA16F)?,
        _ => bright(c, t, level, 0.4, tint, 0.0)?,
    };
    let ctr = p.v("center");
    let a = p.rad("angle");
    let along = p.i("from") == 1;
    let from = if along { From::Direction([a.cos(), a.sin()]) } else { From::Point([ctr[0], ctr[1]]) };
    let b = beams(c, &b, from, length, 0.6 + p.pct("decay") * 5.0)?;
    let (shimmer, blend) = (p.pct("shimmer"), p.i("blend"));
    if shimmer <= 0.0 {
        return c.pass(&M, "li_glow").modes(&[blend]).ins(&[t, &b]).u(&[[intensity * 1.6, 0.5, 0.0, 0.0]]).like(t);
    }
    let h = t.height() as f32;
    let place = if along { [a.cos(), a.sin(), 1.0 / h, 1.0] } else { [ctr[0] * t.width() as f32, ctr[1] * h, 1.0 / h, 0.0] };
    let u = [[intensity * 1.6, 0.5, shimmer, p.f("shimmer_speed") * c.secs()], place, [p.f("seed"), 0.0, 0.0, 0.0]];
    c.pass(&M, "li_shimmer").modes(&[blend]).ins(&[t, &b]).u(&u).like(t)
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
