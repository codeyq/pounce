//! Motion blur of footage: light along the motion that is seen between its frames.
use super::*;

pub(super) static M: Module = Module::new("fx.motion", &[include_str!("motion.metal")]);

/// Motion of every pixel over a frame, px, at the size at which motion is found. None: nothing to compare with. `longest`: no motion is longer.
pub(crate) fn velocity(c: &mut Ctx, t: &Tex, near: &[(i32, Tex)], longest: f32) -> Result<Option<Tex>> {
    let at = |k: i32| near.iter().find(|n| n.0 == k).map(|n| n.1.clone());
    let (next, before) = (at(1), at(-1));
    let (w, h) = (t.width(), t.height());
    if w < 32 || h < 32 || (next.is_none() && before.is_none()) {
        return Ok(None);
    }
    let (bw, bh) = flow::base_size(w, h);
    // the picture and those beside it, of one size
    let bases: Vec<Tex> = std::iter::once(t)
        .chain(&next)
        .chain(&before)
        .map(|x| flow::luma(c, x, bw, bh, [0.0, 0.0, 1.0, 1.0], [0.25, 0.5, 0.25, 1.0]))
        .collect::<Result<_>>()?;
    let mut pyramids = flow::pyramids(c, bases)?.into_iter();
    let cur = pyramids.next().context("no pyramid")?;
    let there: Vec<Vec<Tex>> = pyramids.collect();
    let pairs: Vec<flow::Pair> = there.iter().map(|b| (&cur[..], &b[..], None)).collect();
    let mut each = flow::estimate(c, &pairs)?.into_iter().zip(&there).map(|(f, b)| (f, b[0].clone()));
    let f = if next.is_some() { each.next() } else { None };
    let b = if before.is_some() { each.next() } else { None };
    let has = |x: &Option<(Tex, Tex)>| x.is_some() as u8 as f32;
    // (one of them stands for the other where there is none)
    let Some(any) = f.clone().or(b.clone()) else { return Ok(None) };
    let u = [[w as f32 / bw as f32, h as f32 / bh as f32, has(&f), has(&b)], [longest, 0.0, 0.0, 0.0]];
    let (fa, ba) = (f.unwrap_or(any.clone()), b.unwrap_or(any));
    c.pass(&M, "mo_vel").ins(&[&fa.0, &ba.0, &cur[0], &fa.1, &ba.1]).u(&u).at(bw, bh, Fmt::RG16Float).map(Some)
}
/// `near`: the pictures of the frames beside this one, at the place of the effect.
pub(crate) fn vector_blur(c: &mut Ctx, p: &P, t: &Tex, near: &[(i32, Tex)]) -> Result<Tex> {
    let shutter = p.pct("shutter");
    let (w, h) = (t.width(), t.height());
    if shutter <= 0.0 {
        return Ok(t.clone());
    }
    let Some(vel) = velocity(c, t, near, p.f("longest") * c.px / shutter.max(0.01))? else { return Ok(t.clone()) };
    let (bw, bh) = (vel.width(), vel.height());
    // a tile is as long as half of the longest blur: the tiles around one hold all that can pass over it
    let k = ((p.f("longest") * c.px * 0.5 * bw as f32 / w as f32).ceil() as u32).clamp(4, 128);
    let (tw, th) = (bw.div_ceil(k), bh.div_ceil(k));
    let tile = c.pass(&M, "mo_tile").ins(&[&vel]).u(&[[k as f32, 0.0, 0.0, 0.0], [0.0; 4]]).at(tw, th, Fmt::RG16Float)?;
    let around = c.pass(&M, "mo_near").ins(&[&tile]).at(tw, th, Fmt::RG16Float)?;
    let size = [k as f32 * w as f32 / bw as f32, k as f32 * h as f32 / bh as f32];
    c.pass(&M, "mo_blur").ins(&[t, &vel, &around]).u(&[[shutter, 0.0, 0.0, 0.0], [size[0], size[1], 0.0, 0.0]]).like(t)
}
