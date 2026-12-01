//! What a matte makes of its picture: shadows inside, bevels, and the matte itself.
use super::*;

pub(super) static M: Module = Module::new("fx.relief", &[include_str!("relief.metal")]);

pub(crate) fn inner_shadow(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let color = c.code_color(p.v("color"));
    let opacity = p.pct("opacity") * color[3];
    if opacity <= 0.0 {
        return Ok(t.clone());
    }
    // 0° up, clockwise: the shadow falls in that direction, as that of `drop_shadow`
    let (a, d, s) = (p.rad("angle"), p.f("distance") * c.px, p.f("blur") * c.px * 0.5);
    let m = c.pass(&M, "rl_matte").ins(&[t]).at(t.width(), t.height(), fmt::R16F)?;
    // beyond the frame there is nothing of the picture
    let soft = if s > 0.0 { blur::gaussian_edge(c, &m, s, s, blur::Edge::Transparent)? } else { m };
    let u = [[color[0], color[1], color[2], opacity], [a.sin() * d, -a.cos() * d, p.pct("spread"), 0.0], [0.0; 4]];
    c.pass(&M, "rl_inner").ins(&[t, &soft]).u(&u).like(t)
}
pub(crate) fn bevel(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let strength = p.pct("strength");
    let size = p.f("size") * c.px;
    if strength <= 0.0 || size <= 0.0 {
        return Ok(t.clone());
    }
    // the edge is as wide as the size: an integral of a Gaussian whose slope is 1 at its steepest place
    let sigma = (size * 0.5).max(0.5).hypot(p.f("softness") * c.px * 0.5);
    let m = c.pass(&M, "rl_matte").ins(&[t]).at(t.width(), t.height(), fmt::R16F)?;
    // the slope is taken over two pixels, which softens by a third of a pixel (squared) itself
    let before = (sigma * sigma - 1.0 / 3.0).max(0.01).sqrt();
    let m = blur::gaussian_edge(c, &m, before, before, blur::Edge::Transparent)?;
    let a = p.rad("angle");
    let u = [
        c.code_color(p.v("light")),
        c.code_color(p.v("dark")),
        // the light comes from there: what rises away from it is lit
        [-a.sin(), a.cos(), sigma * std::f32::consts::TAU.sqrt(), strength],
    ];
    c.pass(&M, "rl_bevel").consts(&[(0, Const::Bool(p.i("mode") == 1))]).ins(&[t, &m]).u(&u).like(t)
}
pub(crate) fn matte_tools(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let view = p.i("view");
    if view == 2 {
        return Ok(t.clone());
    }
    let (w, h) = (t.width(), t.height());
    let (grow, soft) = (p.f("grow") * c.px, p.f("blur") * c.px * 0.5);
    let (low, high, gamma) = (p.f("low"), p.f("high"), p.f("gamma"));
    let (invert, despill) = (p.on("invert"), p.pct("despill"));
    let plain = grow == 0.0 && soft <= 0.0 && (low, high, gamma) == (0.0, 1.0, 1.0) && !invert && view == 0;
    if plain && despill <= 0.0 {
        return Ok(t.clone());
    }
    let mut m = c.pass(&M, "rl_matte").ins(&[t]).at(w, h, fmt::R16F)?;
    if grow != 0.0 {
        m = key::grow(c, &m, grow / c.k)?
    }
    if (low, high, gamma) != (0.0, 1.0, 1.0) {
        m = c.pass(&M, "rl_levels").ins(&[&m]).u(&[[low, high.max(low + 0.001), gamma, 0.0], [0.0; 4], [0.0; 4]]).like(&m)?
    }
    if soft > 0.0 {
        m = blur::gaussian(c, &m, soft, soft)?
    }
    // the channel of the screen
    let s = p.v("screen");
    let k = if s[1] >= s[0] && s[1] >= s[2] { 1.0 } else if s[2] >= s[0] { 2.0 } else { 0.0 };
    let u = [[invert as u8 as f32, (view == 1) as u8 as f32, k, p.f("despill_by")], [0.0, 0.0, 0.0, despill], [0.0; 4]];
    // where there was nothing the picture goes on with the colours that are nearest
    let beyond = if grow > 0.0 || soft > 0.0 || invert { matte::filled(c, t.clone())? } else { t.clone() };
    c.pass(&M, "rl_apply").ins(&[t, &m, &beyond]).u(&u).like(t)
}
