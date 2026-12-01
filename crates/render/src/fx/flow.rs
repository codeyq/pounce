//! Dense optical flow and what is built on it: frame interpolation for retiming, correspondences for temporal noise reduction.
use super::*;

pub(super) static M: Module = Module::new("fx.flow", &[include_str!("flow.metal")]);
const RG32F: Fmt = Fmt::RG32Float;

/// Image pyramid of single-channel luma pictures, finest first.
pub(crate) fn pyramid(c: &mut Ctx, base: Tex) -> Result<Vec<Tex>> {
    let mut v = vec![base];
    while v.last().is_some_and(|t| t.width().min(t.height()) >= 40) && v.len() < 8 {
        let t = blur::down2(c, &v[v.len() - 1])?;
        v.push(t);
    }
    Ok(v)
}
/// Matching luma of a picture: `rect` = normalized region of `t`, `weights` = channel weights and scale.
pub(crate) fn luma(c: &mut Ctx, t: &Tex, w: u32, h: u32, rect: [f32; 4], weights: [f32; 4]) -> Result<Tex> {
    c.pass(&M, "fl_luma").ins(&[t]).u(&[rect]).data(&[weights]).at(w, h, fmt::R16F)
}
/// Size at which motion is estimated for a picture of `w`×`h`. Finer bases cost four times as much and gain less than 0.3 dB (tests/fx_flow.rs).
pub(crate) fn base_size(w: u32, h: u32) -> (u32, u32) {
    let s = (w.max(h) as f32 / 960.0).round().max(1.0);
    (((w as f32 / s).round() as u32).max(16), ((h as f32 / s).round() as u32).max(16))
}
/// Motion from a to b in pixels of the finest level (RG32F). `known`: places (middle and half size, shares of the picture) that are the same thing in both.
pub(crate) fn estimate(c: &mut Ctx, a: &[Tex], b: &[Tex], known: Option<[[f32; 4]; 2]>) -> Result<Tex> {
    let mut flow: Option<Tex> = None;
    if let (Some([p, q]), Some(top)) = (known, a.last()) {
        // what stands before the coarsest level: the motion that takes the one place to the other, less of it further away
        let (w, h) = (top.width().div_ceil(2), top.height().div_ceil(2));
        flow = Some(c.pass(&M, "fl_known").ins(&[top]).u(&[p, q]).at(w, h, RG32F)?)
    }
    for (pa, pb) in a.iter().zip(b).rev() {
        let (w, h) = (pa.width(), pa.height());
        let coarse = flow.as_ref().unwrap_or(pa);
        // one exhaustive search, where a step of it is a sixtieth of the picture
        let search = if (100..240).contains(&w.min(h)) { 12.0 } else { 0.0 };
        let u = [[flow.is_some() as u8 as f32, 6.0, search, 0.0]];
        let pass = c.pass(&M, "fl_patch").ins(&[pa, pb, coarse]).u(&u).grid(Grid::Groups(32));
        let patch = pass.at(w.div_ceil(4) + 1, h.div_ceil(4) + 1, fmt::RGBA32F)?;
        let dense = c.pass(&M, "fl_dense").ins(&[&patch, pa, pb]).at(w, h, RG32F)?;
        let picked = c.pass(&M, "fl_pick").ins(&[&dense, pa, pb]).at(w, h, RG32F)?;
        flow = Some(c.pass(&M, "fl_smooth").ins(&[&picked, pa]).u(&[[1.0f32, 0.0, 0.0, 0.0]]).at(w, h, RG32F)?);
    }
    flow.context("no pyramid")
}
/// Motion a->b seen at time `t` between the frames (xy, validity 1), holes filled.
pub(crate) fn at_time(c: &mut Ctx, a: &Tex, b: &Tex, ab: &Tex, ba: &Tex, t: f32) -> Result<Tex> {
    let (w, h) = (a.width(), a.height());
    let z = c.env.q.buffer((w * h * 4) as usize);
    c.pass(&M, "fl_clear").bufs(&[&z]).dispatch(&[], (w * h) as usize, 1)?;
    for (dir, f, r, s, d) in [(0.0f32, ab, ba, a, b), (1.0, ba, ab, b, a)] {
        let u = [[t, w as f32, h as f32, dir]];
        c.pass(&M, "fl_splat").ins(&[f, r, s, d]).u(&u).bufs(&[&z]).dispatch(&[], w as usize, h as usize)?;
    }
    // push-pull hole filling
    let mut lv = vec![c.pass(&M, "fl_resolve").ins(&[ab, ba]).bufs(&[&z]).at(w, h, fmt::RGBA32F)?];
    while lv.last().is_some_and(|x| x.width() > 2 && x.height() > 2) && lv.len() < 9 {
        let s = &lv[lv.len() - 1];
        lv.push(c.pass(&M, "fl_fill_down").ins(&[s]).at(s.width().div_ceil(2), s.height().div_ceil(2), fmt::RGBA32F)?);
    }
    let mut cur = lv.pop().context("no levels")?;
    while let Some(s) = lv.pop() {
        cur = c.pass(&M, "fl_fill_up").ins(&[&s, &cur]).like(&s)?;
    }
    Ok(cur)
}
/// Frame between `a` and `b` at `mix`, upright, straight RGB in source code values. None: nothing to estimate from.
pub(crate) fn interpolate(
    r: &Renderer,
    cmd: &mut Cmd,
    env: &Env,
    l: &Layer,
    a: &FrameRef,
    b: &FrameRef,
    mix: f32,
    w: f64,
    h: f64,
) -> Result<Option<Tex>> {
    let mut c = Ctx::new(cmd, env, l.local_t, l.src_space);
    let (rw, rh) = (a.crop[2] as u32, a.crop[3] as u32);
    if rw < 32 || rh < 32 {
        return Ok(None);
    }
    let (bw, bh) = base_size(rw, rh);
    let weights = match a.layout {
        Layout::Rgba | Layout::Bayer { .. } => [0.2126, 0.7152, 0.0722, 1.0],
        _ => [1.0, 0.0, 0.0, 1.0],
    };
    let base = |c: &mut Ctx, f: &FrameRef| -> Result<Vec<Tex>> {
        let p = &f.planes[0];
        let rect =
            [f.crop[0] / p.width() as f32, f.crop[1] / p.height() as f32, f.crop[2] / p.width() as f32, f.crop[3] / p.height() as f32];
        let y = luma(c, p, bw, bh, rect, weights)?;
        pyramid(c, y)
    };
    let (pa, pb) = (base(&mut c, a)?, base(&mut c, b)?);
    let (ab, ba) = (estimate(&mut c, &pa, &pb, None)?, estimate(&mut c, &pb, &pa, None)?);
    let mid = at_time(&mut c, &pa[0], &pb[0], &ab, &ba, mix)?;
    // no more pixels than the output can show
    let (mut ow, mut oh) = (w.round().max(1.0) as u32, h.round().max(1.0) as u32);
    while ow > env.plan.opts.w * 3 / 2 && oh > env.plan.opts.h * 3 / 2 {
        (ow, oh) = (ow.div_ceil(2), oh.div_ceil(2));
    }
    let out = c.tex(ow, oh, fmt::RGBA16F);
    r.warp_frames(c.cmd, env, l, (a, b, mix), [&mid, &ab, &ba], &out)?;
    Ok(Some(out))
}
