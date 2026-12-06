//! What works in the depth of a picture (`mattes::depth`, 1 is nearest): the map and mattes of it, focus, haze.
use super::blurs::{self, Aperture};
use super::*;

pub(super) static M: Module = Module::new("fx.depth", &[include_str!("depth.metal")]);

/// Effects that want the depth of the clip's picture.
pub(crate) fn wanted(kind: &str, p: &P) -> bool {
    match kind {
        "depth" | "focus" | "haze" => true,
        "lens_blur" => p.i("focus") == BY_DEPTH,
        _ => false,
    }
}
/// The choice of the lens blur that goes by the depth.
pub(crate) const BY_DEPTH: i32 = 3;
/// A lens of f/1 spreads what differs in nearness by 1 over so many px of a 1080-line frame.
const OPEN: f32 = 170.0;
/// Nothing is spread further.
const MOST: f32 = 120.0;

/// The focus is on what stands out in the picture (people, an animal, a thing), wherever that is.
pub(crate) fn on_subject(kind: &str, p: &P) -> bool {
    kind == "focus" && p.i("by") == 2
}
/// Its outline. Of a photo it is as fine as a mask of photos, hair by hair, because what is sharp ends there.
pub(crate) fn subject(photo: bool) -> Outline {
    pn_vision::mask::open(OutlineOf::Objects, if photo { pn_vision::mask::PHOTO } else { 1920 })
}
/// What an effect goes by, as it is found in a photo.
pub(crate) fn in_photo(o: Outline, m: Option<&MediaItem>) -> Outline {
    if o == subject(false) && m.is_some_and(|m| m.info.is_still()) { subject(true) } else { o }
}
/// Recorded depth as a map: 1 is nearest, turned as its picture is. `rows`: black, scale, more is farther away, how it is turned; where it lies in the plane.
pub(crate) fn nearness(c: &mut Ctx, t: &Tex, rows: [[f32; 4]; 2], w: u32, h: u32) -> Result<Tex> {
    c.pass(&M, "dp_recorded").ins(&[t]).u(&rows).at(w, h, fmt::R16F)
}
/// The depth along the edges of the picture, as much as is asked for.
pub(super) fn along_edges(c: &mut Ctx, t: &Tex, d: &Tex, share: f32) -> Result<Tex> {
    along(c, t, d, share, 256.0)
}
/// The same of something that has so many cells across.
pub(super) fn along(c: &mut Ctx, t: &Tex, d: &Tex, share: f32, cells: f32) -> Result<Tex> {
    if share <= 0.0 {
        return Ok(d.clone());
    }
    let (w, h) = (t.width(), t.height());
    let f = if h >= 1080 { 4 } else if h >= 400 { 2 } else { 1 };
    let u = [[f as f32, 1.0 / f as f32, share, 0.0]];
    let pair = c.pass(&M, "dp_pair").ins(&[t, d]).u(&u).at(w.div_ceil(f), h.div_ceil(f), fmt::RGBA16F)?;
    // the edges of a map lie up to so far beside those of the picture: a cell of it
    let s = (w as f32 / cells * 3.0 / f as f32).max(1.0);
    let mean = blur::gaussian(c, &pair, s, s)?;
    let line = c.pass(&M, "dp_line").ins(&[&mean]).at(mean.width(), mean.height(), Fmt::RG16Float)?;
    let line = blur::gaussian(c, &line, s * 0.7, s * 0.7)?;
    c.pass(&M, "dp_guided").ins(&[t, d, &line]).u(&u).at(w, h, fmt::R16F)
}
pub(crate) fn depth(c: &mut Ctx, p: &P, t: &Tex, d: &Tex) -> Result<Tex> {
    let d = along_edges(c, t, d, p.pct("edges"))?;
    // (a finished picture for an HDR display has its white where its code says; everywhere else the map is shown as it is, `shows_mask`)
    let white = if pn_color::is_hdr(c.space) && c.space == c.env.plan.out { c.space.tf.encode(1.0) as f32 } else { 1.0 };
    let u = [[p.f("near"), p.f("far"), p.f("soft"), p.on("invert") as u8 as f32], [white, 0.0, 0.0, 0.0]];
    c.pass(&M, "dp_show").modes(&[p.i("view")]).ins(&[t, &d]).u(&u).like(t)
}
/// How near the thing in focus is, a texel: what is under a point, or a number. A point with keyframes goes from thing to thing, not over what lies between
/// them: between two of its keyframes the focus is as far between their things as the point is between their places.
fn in_focus(c: &mut Ctx, p: &P, d: &Tex, who: Option<&Tex>) -> Result<Tex> {
    if let Some(m) = who {
        return c.pass(&M, "dp_under").ins(&[d, m]).at(1, 1, Fmt::R32Float);
    }
    let aspect = d.width() as f32 / d.height().max(1) as f32;
    let here = p.v("point");
    let (mut a, mut b, mut far) = ([here[0], here[1]], [here[0], here[1]], 0.0);
    if let Some([x, y]) = p.around("point") {
        let (dx, dy) = (y[0] - x[0], y[1] - x[1]);
        let len = dx * dx + dy * dy;
        if len > 1e-9 {
            (a, b) = ([x[0], x[1]], [y[0], y[1]]);
            far = (((here[0] - x[0]) * dx + (here[1] - x[1]) * dy) / len).clamp(0.0, 1.0)
        }
    }
    let by = p.i("by") == 1;
    let u = [[a[0], a[1], 0.02, 0.0], [b[0], b[1], far, aspect], [1.0 - p.f("distance"), by as u8 as f32, 0.0, 0.0]];
    c.pass(&M, "dp_at").ins(&[d]).u(&u).at(1, 1, Fmt::R32Float)
}
/// Defocus by a spread for every pixel (`coc`, px of the output: in front of what is sharp below 0); `most`: none is larger.
fn defocus(c: &mut Ctx, t: &Tex, coc: &Tex, most: f32, a: &Aperture, boost: f32, level: light::Level, edge: blur::Edge) -> Result<Tex> {
    if most < 0.3 {
        return Ok(t.clone());
    }
    let (w, h) = (t.width(), t.height());
    // as of the lens blur; every tap says more here
    let budget = [1e8f32, 4e8, 1.6e9][c.quality() as usize];
    let scaled = |k: u32| most / (1u32 << k) as f32;
    let step = |r: f32| if r <= 4.0 { 1 } else { 2 };
    let work = |k: u32| (w * h) as f32 / 4f32.powi(k as i32) * std::f32::consts::PI * (scaled(k) / step(scaled(k)) as f32).powi(2);
    let k = (0..6).find(|k| work(*k) <= budget).unwrap_or(6);
    let first = k.min(2);
    let f = 1u32 << first;
    let mut base = c.pass(&M, "dp_prep").ins(&[t, coc]).u(&[[f as f32, level.scale, boost, level.threshold]]).at(w.div_ceil(f), h.div_ceil(f), fmt::RGBA16F)?;
    for _ in first..k {
        base = c.pass(&M, "dp_prep_half").ins(&[&base]).at(base.width().div_ceil(2), base.height().div_ceil(2), fmt::RGBA16F)?
    }
    let r = scaled(k).max(0.5);
    let pts = blurs::aperture(a, r, step(r), true);
    let u = [[pts.len() as f32, r, (1u32 << k) as f32, step(r) as f32]];
    let (out, over) = (c.tex(base.width(), base.height(), fmt::RGBA16F), c.tex(base.width(), base.height(), fmt::RGBA16F));
    c.pass(&M, "dp_gather").modes(&[0, edge as i32]).ins(&[&base]).u(&u).data(&pts).into(&[&out, &over])?;
    c.pass(&M, "dp_comp").ins(&[t, &out, coc, &over]).u(&[[1.0 / (1u32 << k) as f32, (1u32 << k) as f32, 0.0, 0.0]]).like(t)
}
/// `who`: the outline of what the focus is on, and that it is exact.
pub(crate) fn focus(c: &mut Ctx, p: &P, t: &Tex, d: &Tex, who: Option<(&Tex, bool)>) -> Result<Tex> {
    let per = OPEN / p.f("aperture").max(0.1) * c.px;
    let most = per.min(MOST * c.px);
    let d = along_edges(c, t, d, p.pct("edges"))?;
    let who = match who {
        Some((m, true)) => Some(m.clone()),
        Some((m, false)) => Some(along(c, t, m, p.pct("edges"), 1920.0)?),
        None => None,
    };
    let f = in_focus(c, p, &d, who.as_ref())?;
    let front = p.pct("front");
    let u = [[per, p.pct("deep") * 0.5, front, most], [0.0; 4]];
    let coc = c.pass(&M, "dp_coc").modes(&[0]).ins(&[&d, &f]).u(&u).at(t.width(), t.height(), fmt::R16F)?;
    let coc = match &who {
        Some(m) => {
            let (w, h) = (t.width().div_ceil(4), t.height().div_ceil(4));
            let s = h as f32 * 0.01;
            let soft = c.pass(&M, "dp_small").ins(&[m]).at(w, h, fmt::R16F)?;
            let soft = blur::gaussian(c, &soft, s, s)?;
            let inside = c.pass(&M, "dp_inside").ins(&[&d, &soft]).at(w, h, Fmt::RG16Float)?;
            let inside = blur::gaussian(c, &inside, 3.0 * s, 3.0 * s)?;
            // (the edge of a thing is as soft as its lens made it: what of it lies outside of the outline stays with it)
            let wide = t.height() as f32 * 0.0012;
            let m = blur::gaussian(c, m, wide, wide)?;
            c.pass(&M, "dp_spare").ins(&[&coc, &m, &inside, &f]).at(t.width(), t.height(), fmt::R16F)?
        }
        None => coc,
    };
    let a = blurs::aperture_of(p);
    let level = light::Level::of(c, p, "threshold");
    defocus(c, t, &coc, most, &a, p.pct("boost") * 6.0, level, blur::Edge::Mirror)
}
/// The lens blur by depth: sharp at a distance, over a range; the aperture opens over a feather.
pub(crate) fn lens_blur(c: &mut Ctx, p: &P, t: &Tex, d: &Tex) -> Result<Tex> {
    let radius = p.f("radius") * c.px;
    let d = along_edges(c, t, d, 0.6)?;
    let u = [[0.0; 4], [0.0; 4], [1.0 - p.f("distance"), 1.0, 0.0, 0.0]];
    let f = c.pass(&M, "dp_at").ins(&[&d]).u(&u).at(1, 1, Fmt::R32Float)?;
    let u = [[0.0, 0.0, 1.0, radius], [radius, p.f("width") * 0.5, p.f("feather"), 0.0]];
    let coc = c.pass(&M, "dp_coc").modes(&[1]).ins(&[&d, &f]).u(&u).at(t.width(), t.height(), fmt::R16F)?;
    let a = blurs::aperture_of(p);
    let level = light::Level::of(c, p, "threshold");
    defocus(c, t, &coc, radius, &a, p.pct("boost") * 6.0, level, blur::Edge::from_choice(p.i("edge")))
}
/// Thickness of the air to the farthest point at a density of 100 %.
pub(crate) const THICK: f32 = 2.5;
pub(crate) fn haze(c: &mut Ctx, p: &P, t: &Tex, d: &Tex) -> Result<Tex> {
    let thick = p.pct("density") * THICK;
    if thick <= 0.0 {
        return Ok(t.clone());
    }
    let d = along_edges(c, t, d, 0.6)?;
    let (w, h) = (t.width() as f32, t.height() as f32);
    let color = c.linear_color(p.v("color"));
    let (halo, rays) = (p.pct("halo"), p.pct("rays"));
    let at = p.v("light");
    let white = c.white();
    let level = light::Level { threshold: 0.6, scale: white, limit: 1.0, dim: 0.0 };
    let bright = if halo > 0.0 || rays > 0.0 { Some(light::bright(c, t, level, 0.4, [1.0; 4], 0.0)?) } else { None };
    let glow = match &bright {
        Some(b) if halo > 0.0 => blur::multi_gaussian(c, b, &light::falloff(60.0 * c.px))?,
        _ => dummy2(),
    };
    let beams = match bright {
        Some(b) if rays > 0.0 => light::beams(c, &b, light::From::Point([at[0], at[1]]), 0.7, 1.6)?,
        _ => dummy2(),
    };
    let u = [
        color,
        [thick, p.f("start"), p.f("height"), p.pct("falloff")],
        [at[0] * w, at[1] * h, p.pct("scatter"), halo],
        [p.pct("turbulence"), 1.0 / (p.f("scale") * c.px).max(1e-3), p.f("speed") * c.secs(), p.f("seed")],
        [rays, h, 0.0, 0.0],
    ];
    c.pass(&M, "dp_haze").ins(&[t, &d, &glow, &beams]).u(&u).like(t)
}
