//! Keyers, masks, shadows, borders.
use super::*;

pub(super) static M: Module = Module::new("fx.matte", &[include_str!("matte.metal")]);

/// Matte display of a key (VIEW choices).
pub(super) const VIEW_MATTE: i32 = 1;
const VIEW_SOURCE: i32 = 2;

/// Colour of the screen everywhere: certain screen pixels, holes filled from their surroundings (quarter size, premultiplied by confidence),
/// and the same without anything smaller than its lighting. `quarter`: the picture in linear light.
fn clean_plate(c: &mut Ctx, quarter: &Tex, u: &[[f32; 4]; 4]) -> Result<(Tex, Tex)> {
    let (w, h) = (quarter.width(), quarter.height());
    let rough = c.pass(&M, "mk_screen").ins(&[quarter]).u(u).at(w.div_ceil(4), h.div_ceil(4), fmt::RGBA16F)?;
    let rough = filled(c, rough)?;
    let near = blur::gaussian_low(c, &rough, h as f32 * 0.1)?.0;
    let screen = c.pass(&M, "mk_screen_strict").ins(&[quarter, &near]).u(u).like(quarter)?;
    let plate = filled(c, screen)?;
    // how the screen is lit around here: by what is lit, not by the shadows on it (a large one would darken what it is compared with)
    let lit = c.pass(&M, "mk_lit").ins(&[&plate]).u(u).like(&plate)?;
    let wide = blur::gaussian_low(c, &lit, h as f32 * 0.12)?.0;
    Ok((blur::gaussian(c, &plate, 1.5, 1.5)?, wide))
}
/// Holes filled from their surroundings.
pub(crate) fn filled(c: &mut Ctx, t: Tex) -> Result<Tex> {
    let lib = M.lib()?;
    let (pull, push) = (gpu().compute_pipeline(&lib, "mk_pull", &[])?, gpu().compute_pipeline(&lib, "mk_push", &[])?);
    let mut down = vec![t];
    while down.last().is_some_and(|x| x.width().max(x.height()) > 2) {
        let s = &down[down.len() - 1];
        down.push(c.tex(s.width().div_ceil(2), s.height().div_ceil(2), fmt::RGBA16F))
    }
    let up: Vec<Tex> = down[..down.len() - 1].iter().map(|s| c.tex(s.width(), s.height(), fmt::RGBA16F)).collect();
    // twenty small steps in one encoder
    c.cmd.compute("mk_fill", |e| {
        let mut run = |p: &ComputePso, out: &Tex, ins: &[&Tex]| {
            e.pipeline(p);
            e.tex(0, out);
            ins.iter().enumerate().for_each(|(i, t)| e.tex(4 + i, t));
            e.dispatch(out.width() as usize, out.height() as usize)
        };
        for i in 1..down.len() {
            run(&pull, &down[i], &[&down[i - 1]])
        }
        for i in (0..up.len()).rev() {
            run(&push, &up[i], &[&down[i], up.get(i + 1).unwrap_or(&down[i + 1])])
        }
    });
    Ok(up.into_iter().next().unwrap_or_else(|| down.remove(0)))
}
/// Standard normal distribution function (logistic approximation is enough to place a matte edge).
fn phi(x: f32) -> f32 {
    1.0 / (1.0 + (-1.702 * x).exp())
}
/// `below`: what the layer is composited over (for light wrap).
pub(crate) fn chroma_key(c: &mut Ctx, p: &P, t: &Tex, below: Option<&Tex>, info: &mut RenderInfo) -> Result<Tex> {
    let view = p.i("view");
    if view == VIEW_SOURCE {
        return Ok(t.clone());
    }
    let key = c.linear_color(p.v("color"));
    let l = c.space.gamut.luma().map(|x| x as f32);
    let ky = key[0] * l[0] + key[1] * l[1] + key[2] * l[2];
    let spill = c.linear_color(p.v("spill_color"));
    let wrap = p.pct("light_wrap");
    if wrap > 0.0 && below.is_none() {
        info.warn("fx", "chroma_key: light wrap needs a picture below the layer".into())
    }
    let u = [
        [key[0], key[1], key[2], ky],
        [p.pct("tolerance"), p.pct("softness"), p.pct("shadows"), p.pct("despill")],
        [p.f("clip_black"), p.f("clip_white").max(p.f("clip_black") + 0.01), 0.0, 0.0],
        [spill[0], spill[1], spill[2], if below.is_some() { wrap } else { 0.0 }],
    ];
    let quarter = c.pass(&M, "mk_quarter").ins(&[t]).u(&u).at(t.width().div_ceil(4), t.height().div_ceil(4), fmt::RGBA16F)?;
    let (plate, wide) = clean_plate(c, &quarter, &u)?;
    let fore = c.pass(&M, "mk_fore").ins(&[&quarter, &plate, &wide]).u(&u);
    let fore = fore.at(t.width().div_ceil(8), t.height().div_ceil(8), fmt::RGBA16F)?;
    let fore = filled(c, fore)?;
    let (shrink, soft) = (p.f("shrink") * c.px, p.f("blur") * c.px * 0.5);
    let wraps = below.filter(|_| wrap > 0.0);
    if shrink.abs() <= 0.05 && soft <= 0.0 && wraps.is_none() {
        // nothing else reads the matte: no picture of it
        let ins = [t, t, &plate, t, t, &wide, &fore];
        return c.pass(&M, "mk_comp").modes(&[view, 0, 1]).ins(&ins).u(&u).out(t);
    }
    // without shadows there is one channel
    let f = if p.pct("shadows") > 0.0 { Fmt::RG16Float } else { fmt::R16F };
    let mut m = c.pass(&M, "mk_matte").ins(&[t, &plate, &wide, &fore]).u(&u).at(t.width(), t.height(), f)?;
    if shrink.abs() > 0.05 {
        let sigma = shrink.abs().max(0.5) * 0.8;
        let cut = phi(shrink / sigma);
        m = blur::gaussian(c, &m, sigma, sigma)?;
        m = c.pass(&M, "mk_shift").ins(&[&m]).u(&[[cut - 0.1, cut + 0.1, 0.0, 0.0]]).like(&m)?
    }
    if soft > 0.0 {
        m = blur::gaussian(c, &m, soft, soft)?
    }
    let (edge, back) = match wraps {
        Some(b) => {
            let s = t.height() as f32 * 0.012;
            (blur::gaussian(c, &m, s, s)?, blur::gaussian(c, b, s * 1.5, s * 1.5)?)
        }
        _ => (m.clone(), t.clone()),
    };
    c.pass(&M, "mk_comp").modes(&[view, 0, 0]).ins(&[t, &m, &plate, &edge, &back, &wide, &fore]).u(&u).out(t)
}
pub(crate) fn luma_key(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let view = p.i("view");
    if view == VIEW_SOURCE {
        return Ok(t.clone());
    }
    let u = [[p.f("low"), p.f("high"), p.f("low_soft"), p.f("high_soft")], [p.on("invert") as u8 as f32, 0.0, 0.0, 0.0]];
    let mut m = c.pass(&M, "mk_luma").ins(&[t]).u(&u).at(t.width(), t.height(), fmt::R16F)?;
    let soft = p.f("blur") * c.px * 0.5;
    if soft > 0.0 {
        m = blur::gaussian(c, &m, soft, soft)?
    }
    c.pass(&M, "mk_apply").modes(&[if view == VIEW_MATTE { 1 } else { 0 }, 0]).ins(&[t, &m]).out(t)
}
pub(crate) fn shape_mask(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (w, h) = (t.width() as f32, t.height() as f32);
    let (ctr, size, a) = (p.v("center"), p.v("size"), p.rad("rotation"));
    let u = [
        [ctr[0] * w, ctr[1] * h, (size[0] * w).max(0.01), (size[1] * h).max(0.01)],
        [a.cos(), a.sin(), p.pct("roundness"), p.i("sides").max(3) as f32],
        [p.f("feather") * c.px, p.on("invert") as u8 as f32, 0.0, 0.0],
    ];
    c.pass(&M, "mk_shape").modes(&[0, p.i("shape")]).ins(&[t]).u(&u).out(t)
}
pub(crate) fn drop_shadow(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let only = p.on("only");
    let color = c.code_color(p.v("color"));
    let opacity = p.pct("opacity") * color[3];
    if opacity <= 0.0 && !only {
        return Ok(t.clone());
    }
    // 0° up, clockwise; the shadow falls in that direction
    let (a, d, s) = (p.rad("angle"), p.f("distance") * c.px, p.f("blur") * c.px * 0.5);
    let alpha = c.pass(&M, "mk_alpha").ins(&[t]).at(t.width(), t.height(), fmt::R16F)?;
    let soft = blur::gaussian(c, &alpha, s, s)?;
    let u = [[color[0], color[1], color[2], opacity], [a.sin() * d, -a.cos() * d, p.pct("spread"), only as u8 as f32]];
    c.pass(&M, "mk_shadow").ins(&[t, &soft]).u(&u).out(t)
}
/// Signed distance (output px, negative inside) to the outline of `t`: alpha = 1/2, or the level set `at` of a distance picture. `reach`:
/// largest distance that must be right. Half size, R32F.
fn distance(c: &mut Ctx, t: &Tex, size: (u32, u32), at: Option<f32>, reach: f32, offset: f32) -> Result<Tex> {
    let (w, h) = (size.0.div_ceil(2), size.1.div_ceil(2));
    let cell = [size.0 as f32 / w as f32, size.1 as f32 / h as f32];
    let texel = [size.0 as f32 / t.width() as f32, size.1 as f32 / t.height() as f32];
    let u = |step: f32| [[step, at.is_some() as u8 as f32, at.unwrap_or(0.0), offset], [cell[0], cell[1], texel[0], texel[1]]];
    // (two floats a cell: on which side it is does not change on the way and is read again at the end)
    let mut s = c.pass(&M, "mk_jfa_seed").ins(&[t]).u(&u(0.0)).at(w, h, Fmt::RG32Float)?;
    let mut step = ((reach / cell[0]).max(1.0) as u32 + 2).next_power_of_two();
    while step >= 1 {
        s = c.pass(&M, "mk_jfa").ins(&[&s]).u(&u(step as f32)).like(&s)?;
        step /= 2
    }
    s = c.pass(&M, "mk_jfa").ins(&[&s]).u(&u(1.0)).like(&s)?;
    c.pass(&M, "mk_jfa_sd").ins(&[&s, t]).u(&u(0.0)).at(w, h, fmt::R32F)
}
pub(crate) fn border(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (width, radius, softness) = (p.f("width") * c.px, p.f("radius") * c.px, p.f("softness") * c.px);
    let color = c.code_color(p.v("color"));
    let opacity = p.pct("opacity") * color[3];
    let draws = width > 0.0 && opacity > 0.0;
    if !draws && radius <= 0.0 {
        return Ok(t.clone());
    }
    let size = (t.width(), t.height());
    let (lo, hi) = [(-width, 0.0), (-width * 0.5, width * 0.5), (0.0, width)][p.i("position").clamp(0, 2) as usize];
    let reach = width + softness + 4.0;
    let mut sd = distance(c, t, size, None, reach + radius, 0.0)?;
    if radius > 0.0 {
        // eroding and dilating by the radius rounds every convex corner
        sd = distance(c, &sd, size, Some(-radius), reach + radius, -radius)?
    }
    let u = [[color[0], color[1], color[2], if draws { opacity } else { 0.0 }], [lo, hi, softness, (radius > 0.0) as u8 as f32]];
    c.pass(&M, "mk_border").ins(&[t, &sd]).u(&u).out(t)
}
