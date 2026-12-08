//! fx-artistic, style transfer: what a model that a person gave (`pn_vision::style`) makes of the picture. It sees the whole frame at its own size, as a display shows it. Steady: what it makes
//! of the frames beside this one is taken too, each along the motion of what is shown, where it shows the same; so a frame depends on the frames around it and on nothing that was drawn before.
use super::*;

pub(super) static M: Module = Module::new("fx.style", &[include_str!("style.metal")]);
/// Frames on each side that a steady style looks at.
pub(super) const AROUND: i32 = 2;

pub(crate) fn run(c: &mut Ctx, p: &P, t: &Tex, near: &[(i32, Tex)], info: &mut RenderInfo) -> Result<Tex> {
    let style = match networks::style(&c.env.plan.project) {
        Ok(s) => s,
        Err(why) => {
            if !info.warnings.contains(&why) {
                info.warn("network", why)
            }
            return Ok(t.clone());
        }
    };
    let (w, h) = (t.width(), t.height());
    let (mw, mh) = (style.width, style.height);
    // the picture as large as it fits
    let k = (mw as f32 / w as f32).min(mh as f32 / h as f32);
    let fit = [w as f32 * k / mw as f32, h as f32 * k / mh as f32, 1.0 / k, p.pct("stability").clamp(0.0, 1.0)];
    let u = [fit, [p.on("keep_colors") as u8 as f32, 0.0, 0.0, 0.0]];
    // (too small to say how anything moves)
    let near: Vec<&Tex> = near.iter().filter(|_| fit[3] > 0.0 && w >= 32 && h >= 32).map(|n| &n.1).collect();
    // what the model sees of each, read back when the GPU has drawn it
    let mut seen = vec![];
    for x in std::iter::once(t).chain(near.iter().copied()) {
        let s = c.pass(&M, "st_seen").ins(&[x]).u(&u).at(mw, mh, fmt::RGBA8)?;
        let b = c.env.q.buffer(mw as usize * mh as usize * 4);
        c.cmd.copy_to_buffer(&s, &b);
        seen.push(b)
    }
    std::mem::replace(c.cmd, c.env.q.cmd("style")).commit().wait()?;
    let made: Vec<Tex> = seen.iter().map(|b| {
        let out = style.made(&b.read::<u8>(0, mw as usize * mh as usize * 4))?;
        Ok(c.env.q.texture_from(mw, mh, fmt::BGRA8, &out))
    }).collect::<Result<_>>()?;
    let mut sum = c.pass(&M, "st_first").ins(&[&made[0]]).at(mw, mh, fmt::RGBA16F)?;
    if !near.is_empty() {
        let (bw, bh) = flow::base_size(w, h);
        let bases: Vec<Tex> = std::iter::once(t).chain(near).map(|x| flow::luma(c, x, bw, bh, [0.0, 0.0, 1.0, 1.0], [0.25, 0.5, 0.25, 1.0])).collect::<Result<_>>()?;
        let all = flow::pyramids(c, bases)?;
        let pairs: Vec<flow::Pair> = all[1..].iter().map(|b| (&all[0][..], &b[..], None)).collect();
        let ways = flow::estimate(c, &pairs)?;
        for (i, way) in ways.iter().enumerate() {
            sum = c.pass(&M, "st_add").ins(&[&sum, &made[i + 1], way, &all[0][0], &all[i + 1][0]]).u(&u).at(mw, mh, fmt::RGBA16F)?
        }
    }
    c.pass(&M, "st_put").ins(&[t, &sum]).u(&u).like(t)
}
