//! Effects of several moments of a clip: echo, stop motion, smear, time displacement. Every moment is drawn, gathered and forgotten: as many as there may be,
//! two pictures are held.
use super::*;

pub(super) static M: Module = Module::new("fx.time", &[include_str!("time.metal")]);

pub(crate) const KINDS: [&str; 4] = ["echo", "stop_motion", "smear", "time_displace"];

/// The moments that an effect shows, as frames of the timeline from this one. 0 is not among them.
pub(crate) fn moments(f: &Effect, t: Time, rate: FrameRate) -> Vec<i32> {
    if !KINDS.contains(&f.kind.as_str()) || !f.enabled {
        return vec![];
    }
    let Some(s) = schemas::video_fx(&f.kind) else { return vec![] };
    let p = P::new(s, &f.params, t);
    if p.f("mix") <= 0.0 {
        return vec![];
    }
    let n = |id: &str| p.i(id).max(1);
    match f.kind.as_str() {
        "echo" if p.pct("decay") > 0.0 => (1..=n("frames")).map(|k| k * n("spacing") * if p.on("ahead") { 1 } else { -1 }).collect(),
        "stop_motion" => match held(&p, t, rate) {
            0 => vec![],
            k => vec![-k],
        },
        "smear" => {
            let (n, ahead) = (n("frames"), if p.on("centered") { (n("frames") - 1) / 2 } else { 0 });
            (0..n).map(|k| ahead - k).filter(|k| *k != 0).collect()
        }
        "time_displace" => (1..n("frames")).map(|k| -k).collect(),
        _ => vec![],
    }
}
/// How many frames ago the picture began that a stop motion holds.
fn held(p: &P, t: Time, rate: FrameRate) -> i32 {
    let hold = p.i("hold").max(1) as i64;
    (rate.to_frame_round(t) - p.i("offset") as i64).rem_euclid(hold) as i32
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn run(r: &Renderer, cmd: &mut Cmd, env: &Env, l: &Layer, f: &Effect, input: &Tex, space: ColorSpace, info: &mut RenderInfo) -> Result<Tex> {
    let s = schemas::video_fx(&f.kind).context("unknown effect")?;
    let p = P::new(s, &f.params, l.local_t);
    let list = moments(f, l.local_t, env.plan.seq.rate);
    let held = if f.kind == "stop_motion" { held(&p, l.local_t, env.plan.seq.rate) } else { 0 };
    if list.is_empty() {
        return Ok(input.clone());
    }
    let mut shot = |cmd: &mut Cmd, k: i32| -> Result<Option<Tex>> {
        match l.echoes.iter().find(|e| e.0 == k) {
            Some((_, e)) => r.layer_before(cmd, env, e, f.id, info),
            None => Ok(None),
        }
    };
    match f.kind.as_str() {
        "stop_motion" => {
            // (where there is no such moment the one that is shown stands)
            let t = shot(cmd, list[0])?.unwrap_or_else(|| input.clone());
            let dark = p.pct("dark");
            let mut c = Ctx::new(cmd, env, l.local_t, space);
            if held == 0 || dark <= 0.0 {
                return Ok(t);
            }
            c.pass(&M, "tm_dim").ins(&[&t]).u(&[[1.0 - dark, 0.0, 0.0, 0.0]]).like(&t)
        }
        "time_displace" => {
            let n = p.i("frames").max(1);
            let (ctr, half) = (p.v("center"), (input.width() as f32).hypot(input.height() as f32) * 0.5);
            let mut c = Ctx::new(cmd, env, l.local_t, space);
            let u = [
                [ctr[0] * input.width() as f32, ctr[1] * input.height() as f32, 1.0 / half, p.on("invert") as u8 as f32],
                [1.0 / (p.f("scale") * c.px).max(1e-3), p.f("seed"), 0.0, 0.0],
            ];
            let map = c.pass(&M, "tm_map").modes(&[p.i("map")]).ins(&[input]).u(&u).at(input.width(), input.height(), fmt::R16F)?;
            let smooth = p.on("smooth") as i32;
            let mut acc = c.pass(&M, "tm_begin").ins(&[input]).u(&[[0.0; 4]]).at(input.width(), input.height(), fmt::RGBA16F)?;
            let mut last = input.clone();
            for k in 0..n {
                // a moment that is not there (before the recording) is the last one that is
                if k > 0 {
                    last = shot(cmd, -k)?.unwrap_or(last);
                }
                let mut c = Ctx::new(cmd, env, l.local_t, space);
                acc = c.pass(&M, "tm_displace").modes(&[smooth]).ins(&[&acc, &last, &map]).u(&[[k as f32, (n - 1) as f32, 0.0, 0.0]]).like(&acc)?
            }
            let mut c = Ctx::new(cmd, env, l.local_t, space);
            c.pass(&M, "tm_end").ins(&[&acc]).u(&[[1.0, 0.0, 0.0, 0.0]]).like(input)
        }
        kind => {
            let mode = if kind == "echo" { p.i("mode") } else { 0 };
            let decay = if kind == "echo" { p.pct("decay") } else { 1.0 };
            let mut c = Ctx::new(cmd, env, l.local_t, space);
            // (a sum of many needs its places behind the point)
            let held = if mode == 0 { fmt::RGBA32F } else { fmt::RGBA16F };
            let mut acc = c.pass(&M, "tm_begin").ins(&[input]).u(&[[1.0, 0.0, 0.0, 0.0]]).at(input.width(), input.height(), held)?;
            let (mut sum, mut share) = (1.0f32, 1.0f32);
            for k in list {
                share *= decay;
                // (a moment that is not there has no share)
                let Some(t) = shot(cmd, k)? else { continue };
                let mut c = Ctx::new(cmd, env, l.local_t, space);
                acc = c.pass(&M, "tm_add").modes(&[mode]).ins(&[&acc, &t]).u(&[[share, 0.0, 0.0, 0.0]]).like(&acc)?;
                sum += share
            }
            let mut c = Ctx::new(cmd, env, l.local_t, space);
            c.pass(&M, "tm_end").ins(&[&acc]).u(&[[if mode == 0 { 1.0 / sum } else { 1.0 }, 0.0, 0.0, 0.0]]).like(input)
        }
    }
}
