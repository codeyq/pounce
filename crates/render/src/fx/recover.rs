//! Detail of soft, enlarged and moving pictures: what is there is brought out. By a series, or by a network that has seen what lenses and enlarging do.
use super::*;

pub(super) static M: Module = Module::new("fx.recover", &[include_str!("recover.metal")]);

pub(crate) fn detail(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (amount, mode) = (p.pct("amount"), p.i("mode"));
    if amount <= 0.0 {
        return Ok(t.clone());
    }
    // softness of a lens is a disc or a Gaussian of about half of its width; of an enlarged picture what enlarging spread; texture is finer than either
    let s = (p.f("radius") * c.px * [0.5, 0.42, 0.34][mode.clamp(0, 2) as usize]).max(0.3);
    let (w, h) = (t.width(), t.height());
    let y = c.pass(&M, "rc_luma").ins(&[t]).at(w, h, fmt::R16F)?;
    let b1 = blur::gaussian(c, &y, s, s)?;
    let b2 = blur::gaussian(c, &b1, s, s)?;
    let b3 = blur::gaussian(c, &b2, s, s)?;
    let u = [[amount, p.pct("noise_protect") * 0.03, p.pct("overshoot"), 0.0], [(s * 2.0).round().max(1.0), 0.0, 0.0, 0.0]];
    let net = p.i("method") == 1 && !c.env.plan.hurried();
    let b3 = if net {
        // (what a lens leaves is as wide as it was told; the player does not wait: the series stands there while it plays)
        let n = networks::of(&c.env.plan.project, pn_vision::nets::For::Detail)?.net;
        pn_vision::detail::sharper(c.cmd, c.env.q, &n, &y, pn_vision::detail::Soft { sigma: s, enlarged: mode == 1 })?
    } else {
        b3
    };
    c.pass(&M, "rc_soft").modes(&[mode, net as i32]).ins(&[t, &y, &b1, &b2, &b3]).u(&u).like(t)
}
pub(crate) fn motion(c: &mut Ctx, p: &P, t: &Tex, near: &[(i32, Tex)]) -> Result<Tex> {
    let (shutter, amount) = (p.pct("shutter"), p.pct("amount"));
    let Some(vel) = motion::velocity(c, t, near, 96.0 * c.px / shutter.max(0.05))?.filter(|_| amount > 0.0) else { return Ok(t.clone()) };
    let (w, h) = (t.width(), t.height());
    let u = [[shutter, p.pct("noise_protect") * 0.04, amount, 0.0]];
    let b = c.pass(&M, "rc_begin").ins(&[t]).at(w, h, fmt::RGBA16F)?;
    let mut x = b.clone();
    for _ in 0..p.i("steps").clamp(1, 24) {
        let r = c.pass(&M, "rc_ratio").ins(&[&x, &b, &vel]).u(&u).at(w, h, fmt::RGBA16F)?;
        x = c.pass(&M, "rc_back").ins(&[&x, &r, &vel]).u(&u).at(w, h, fmt::RGBA16F)?
    }
    c.pass(&M, "rc_end").ins(&[t, &x, &vel]).u(&u).like(t)
}
