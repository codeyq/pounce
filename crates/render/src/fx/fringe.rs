//! Colour fringes of a lens taken back.
use super::*;

pub(super) static M: Module = Module::new("fx.fringe", &[include_str!("fringe.metal")]);

pub(crate) fn chromatic_correction(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (w, h) = (t.width() as f32, t.height() as f32);
    let mut cur = t.clone();
    let far = w.hypot(h) * 0.5;
    let (red, blue) = (p.f("red") * c.px, p.f("blue") * c.px);
    if red != 0.0 || blue != 0.0 {
        // a channel that is `red` pixels too large at the corner of the frame is read that much further out
        let q = p.v("center");
        let u = [[q[0] * w, q[1] * h, 1.0 + red / far, 1.0 + blue / far], [0.0; 4]];
        cur = c.pass(&M, "fr_scale").ins(&[&cur]).u(&u).like(t)?
    }
    let (purple, green) = (p.pct("purple"), p.pct("green"));
    if purple > 0.0 || green > 0.0 {
        let l = c.pass(&M, "fr_light").ins(&[&cur]).at(t.width(), t.height(), Fmt::RG16Float)?;
        let (m, _) = blur::gaussian_low(c, &l, (p.f("radius") * c.px * 0.5).max(0.8))?;
        cur = c.pass(&M, "fr_defringe").ins(&[&cur, &m]).u(&[[0.0; 4], [purple, green, 0.0, 0.0]]).like(t)?
    }
    Ok(cur)
}
