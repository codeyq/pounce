//! Dense optical flow and what is built on it: frame interpolation for retiming, correspondences for temporal noise reduction.
use super::*;
use pn_model::Flow;

pub(super) static M: Module = Module::new("fx.flow", &[include_str!("flow.metal")]);
const RG32F: Fmt = Fmt::RG32Float;

/// Image pyramids of single-channel luma pictures of one size, finest first; a level of all of them, then the next.
pub(crate) fn pyramids(c: &mut Ctx, bases: Vec<Tex>) -> Result<Vec<Vec<Tex>>> {
    let mut v: Vec<Vec<Tex>> = bases.into_iter().map(|t| vec![t]).collect();
    while v.iter().all(|v| v.len() < 8 && v.last().is_some_and(|t| t.width().min(t.height()) >= 40)) && !v.is_empty() {
        for v in &mut v {
            let t = blur::down2(c, &v[v.len() - 1])?;
            v.push(t);
        }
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
/// The same for what a person chose: `faster` halves it, `best` doubles it, up to the picture itself.
pub(crate) fn size_for(w: u32, h: u32, q: pn_model::FlowQuality) -> (u32, u32) {
    let (bw, bh) = base_size(w, h);
    match q {
        pn_model::FlowQuality::Faster => (bw.div_ceil(2).max(16), bh.div_ceil(2).max(16)),
        pn_model::FlowQuality::Better => (bw, bh),
        pn_model::FlowQuality::Best => ((bw * 2).min(w), (bh * 2).min(h)),
    }
}
/// How far a level looks around when nothing that is predicted fits. A step of it is a sixtieth of the picture where the level is 100 to 240 high.
fn look(range: pn_model::FlowRange, w: u32, h: u32) -> f32 {
    use pn_model::FlowRange::*;
    match (range, w.min(h)) {
        (Medium | Large, 100..240) => 12.0,
        (Large, 50..100) => 12.0,
        _ => 0.0,
    }
}
/// Two pyramids, and perhaps places (middle and half size, shares of the picture) that are the same thing in both.
pub(crate) type Pair<'a> = (&'a [Tex], &'a [Tex], Option<[[f32; 4]; 2]>);
/// Motion from the first to the second of every pair, in pixels of the finest level (RG32F). The pairs have the same sizes; a step of all of them is
/// encoded, then the next, so that they can run beside each other (`Ctx::overlap`).
pub(crate) fn estimate(c: &mut Ctx, pairs: &[Pair]) -> Result<Vec<Tex>> {
    estimate_in(c, pairs, pn_model::FlowRange::Medium)
}
pub(crate) fn estimate_in(c: &mut Ctx, pairs: &[Pair], range: pn_model::FlowRange) -> Result<Vec<Tex>> {
    let mut flows: Vec<Option<Tex>> = vec![None; pairs.len()];
    for (flow, (a, _, known)) in flows.iter_mut().zip(pairs) {
        if let (Some([p, q]), Some(top)) = (known, a.last()) {
            // what stands before the coarsest level: the motion that takes the one place to the other, less of it further away
            let (w, h) = (top.width().div_ceil(2), top.height().div_ceil(2));
            *flow = Some(c.pass(&M, "fl_known").ins(&[top]).u(&[*p, *q]).at(w, h, RG32F)?)
        }
    }
    let all = pairs.iter().map(|(a, b, _)| a.len().min(b.len())).min().unwrap_or(0);
    // what moves little is not looked for far away, where something else may look like it: an eighth of the size sees a few per cent of the picture
    let levels = if range == pn_model::FlowRange::Small { all.min(4) } else { all };
    for l in (0..levels).rev() {
        let at = |i: usize| (&pairs[i].0[l], &pairs[i].1[l]);
        let n = 0..pairs.len();
        let patches: Vec<Tex> = n
            .clone()
            .map(|i| {
                let ((pa, pb), flow) = (at(i), &flows[i]);
                let (w, h) = (pa.width(), pa.height());
                let coarse = flow.as_ref().unwrap_or(pa);
                let u = [[flow.is_some() as u8 as f32, 6.0, look(range, w, h), 0.0]];
                let pass = c.pass(&M, "fl_patch").ins(&[pa, pb, coarse]).u(&u).grid(Grid::Groups(32));
                pass.at(w.div_ceil(4) + 1, h.div_ceil(4) + 1, fmt::RGBA32F)
            })
            .collect::<Result<_>>()?;
        let mut each = |kernel: &'static str, of: &dyn Fn(usize) -> Vec<Tex>, u: [f32; 4]| -> Result<Vec<Tex>> {
            n.clone()
                .map(|i| {
                    let pa = at(i).0;
                    let ins = of(i);
                    c.pass(&M, kernel).ins(&ins.iter().collect::<Vec<_>>()).u(&[u]).at(pa.width(), pa.height(), RG32F)
                })
                .collect()
        };
        let both = |x: &Tex, i: usize| vec![x.clone(), at(i).0.clone(), at(i).1.clone()];
        let dense = each("fl_dense", &|i| both(&patches[i], i), [0.0; 4])?;
        let picked = each("fl_pick", &|i| both(&dense[i], i), [0.0; 4])?;
        let smooth = each("fl_smooth", &|i| vec![picked[i].clone(), at(i).0.clone()], [1.0, 0.0, 0.0, 0.0])?;
        flows = smooth.into_iter().map(Some).collect()
    }
    flows.into_iter().map(|f| f.context("no pyramid")).collect()
}
/// From a to b and back.
pub(crate) fn both_ways(c: &mut Ctx, a: &[Tex], b: &[Tex], known: Option<[[f32; 4]; 2]>) -> Result<[Tex; 2]> {
    both_ways_in(c, a, b, known, pn_model::FlowRange::Medium)
}
fn both_ways_in(c: &mut Ctx, a: &[Tex], b: &[Tex], known: Option<[[f32; 4]; 2]>, range: pn_model::FlowRange) -> Result<[Tex; 2]> {
    let v = estimate_in(c, &[(a, b, known), (b, a, known.map(|[p, q]| [q, p]))], range)?;
    v.try_into().map_err(|_| anyhow!("no pyramid"))
}
/// How two pictures (upright, straight) move into each other, there and back, as a frame processor takes it: `size`, in its own pixels.
/// And what is there at the new time (`at_time`).
pub(crate) fn handed(c: &mut Ctx, a: &Tex, b: &Tex, how: Flow, (fw, fh): (u32, u32), into: [&Tex; 2], t: f32) -> Result<Tex> {
    let (bw, bh) = size_for(a.width(), a.height(), how.quality);
    c.overlap(|c| -> Result<Tex> {
        let w = [0.2126, 0.7152, 0.0722, 1.0];
        let bases = vec![luma(c, a, bw, bh, [0.0, 0.0, 1.0, 1.0], w)?, luma(c, b, bw, bh, [0.0, 0.0, 1.0, 1.0], w)?];
        let p = pyramids(c, bases)?;
        let both = both_ways_in(c, &p[0], &p[1], None, how.range)?;
        for (i, o) in into.into_iter().enumerate() {
            let there = c.pass(&M, "fl_there").ins(&[&both[i], &both[1 - i], &p[i][0], &p[1 - i][0]]).at(bw, bh, fmt::RGBA32F)?;
            let f = filled(c, there)?;
            c.pass(&M, "fl_hand").ins(&[&f]).u(&[[fw as f32 / bw as f32, fh as f32 / bh as f32, 0.0, 0.0]]).into(&[o])?
        }
        at_time(c, &p[0][0], &p[1][0], &both[0], &both[1], t)
    })
}
/// Two frames and what a processor made between them, joined: what both show is brought there along its motion, what only one of them shows is the processor's.
pub(crate) fn joined(c: &mut Ctx, (a, b): (&Tex, &Tex), made: &Tex, mid: &Tex, flow: &Tex, t: f32) -> Result<Tex> {
    c.pass(&M, "fl_join").ins(&[a, b, made, mid, flow]).u(&[[t, 0.012, 0.045, 0.0]]).at(a.width(), a.height(), fmt::RGBA16F)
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
    let seen = c.pass(&M, "fl_resolve").ins(&[ab, ba]).bufs(&[&z]).at(w, h, fmt::RGBA32F)?;
    filled(c, seen)
}
/// What is not known (validity 0) from what is around it: push-pull.
pub(crate) fn filled(c: &mut Ctx, t: Tex) -> Result<Tex> {
    let mut lv = vec![t];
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
    let Flow { range, quality } = l.clip.flow;
    let (bw, bh) = size_for(rw, rh, quality);
    let weights = match a.layout {
        Layout::Rgba | Layout::Bayer { .. } => [0.2126, 0.7152, 0.0722, 1.0],
        _ => [1.0, 0.0, 0.0, 1.0],
    };
    let base = |c: &mut Ctx, f: &FrameRef| -> Result<Tex> {
        let p = &f.planes[0];
        let rect =
            [f.crop[0] / p.width() as f32, f.crop[1] / p.height() as f32, f.crop[2] / p.width() as f32, f.crop[3] / p.height() as f32];
        luma(c, p, bw, bh, rect, weights)
    };
    let (mid, ab, ba) = c.overlap(|c| -> Result<_> {
        let bases = vec![base(c, a)?, base(c, b)?];
        let p = pyramids(c, bases)?;
        let [ab, ba] = both_ways_in(c, &p[0], &p[1], None, range)?;
        Ok((at_time(c, &p[0][0], &p[1][0], &ab, &ba, mix)?, ab, ba))
    })?;
    // no more pixels than the output can show
    let (mut ow, mut oh) = (w.round().max(1.0) as u32, h.round().max(1.0) as u32);
    while ow > env.plan.opts.w * 3 / 2 && oh > env.plan.opts.h * 3 / 2 {
        (ow, oh) = (ow.div_ceil(2), oh.div_ceil(2));
    }
    let out = c.tex(ow, oh, fmt::RGBA16F);
    r.warp_frames(c.cmd, env, l, (a, b, mix), [&mid, &ab, &ba], &out)?;
    Ok(Some(out))
}
