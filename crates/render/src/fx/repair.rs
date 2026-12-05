//! Repairs (fx-restore-dust, fx-object-removal): dust and marks that one frame has, dead pixels, patches from elsewhere, frames that are replaced, things that are
//! taken away. What other frames know of a place is brought there along the motion around it; what nobody knows is made from what is beside it.
use super::*;

pub(super) static M: Module = Module::new("fx.repair", &[include_str!("repair.metal")]);

/// Effects that are drawn here and look at other moments of their clip.
pub(crate) const KINDS: [&str; 3] = ["dust", "repair_frame", "remove"];

/// In the list of the echoes of a layer: the frames of its recording before and behind the one that is shown (two of one side where the other has none), however
/// fast it is played. They are further away than any moment of a timeline that is asked for.
pub(crate) const BEFORE: i32 = -(1 << 24);
pub(crate) const BEHIND: i32 = 1 << 24;
/// Some effect compares a frame with those beside it in the recording.
pub(crate) fn compares(fx: &[Effect], t: Time) -> bool {
    fx.iter().any(|f| {
        let s = schemas::video_fx(&f.kind).filter(|_| f.enabled && f.kind == "dust");
        s.is_some_and(|s| P::new(s, &f.params, t).f("mix") > 0.0)
    })
}
/// The frames of a recording that stand for the one before and the one behind the one that is shown: how many frames away they are. `between`: what is shown lies
/// between that one and the next, which has what is in either of them. `there`: the recording has such a frame.
pub(crate) fn beside(back: bool, between: bool, there: impl Fn(i32) -> bool) -> [Option<i32>; 2] {
    let dir = if back { -1 } else { 1 };
    let far = if between { 2 } else { 1 };
    let (before, behind) = ([-dir, -2 * dir], [far * dir, (far + 1) * dir]);
    match (there(before[0]), there(behind[0])) {
        (true, true) => [Some(before[0]), Some(behind[0])],
        (true, false) => [Some(before[0]), Some(before[1]).filter(|k| there(*k))],
        (false, true) => [Some(behind[1]).filter(|k| there(*k)), Some(behind[0])],
        (false, false) => [None, None],
    }
}
/// The moments that they look at, as frames of the timeline from this one. `shows`: which frame of its source is shown so far away (`source_frame`); `have`: the frames
/// beside it in the recording are there.
pub(crate) fn moments(f: &Effect, t: Time, rate: FrameRate, shows: &dyn Fn(i32) -> Option<i64>, have: bool) -> Vec<i32> {
    if !KINDS.contains(&f.kind.as_str()) || !f.enabled {
        return vec![];
    }
    let Some(s) = schemas::video_fx(&f.kind) else { return vec![] };
    let p = P::new(s, &f.params, t);
    if p.f("mix") <= 0.0 {
        return vec![];
    }
    match f.kind.as_str() {
        "dust" if have => vec![],
        "dust" => vec![-1, 1, -2, 2],
        "repair_frame" => good(&p, t, rate, shows).map_or(vec![], |(a, b)| [a, b].into_iter().flatten().collect()),
        "remove" if p.i("fill") == 0 => away(p.i("frames"), p.i("looks")),
        _ => vec![],
    }
}
/// Frames on both sides, the nearest first: as many as are looked at, ever further apart.
fn away(far: i32, looks: i32) -> Vec<i32> {
    let (far, looks) = (far.max(1), looks.max(1));
    let mut v: Vec<i32> = vec![];
    for i in 1..=looks {
        let k = ((far as f32) * (i as f32 / looks as f32).powf(1.4)).round().max(i as f32) as i32;
        let k = k.min(far.max(i));
        if !v.contains(&k) {
            v.extend([k, -k])
        }
    }
    v
}
/// Which frame of its source a clip shows at a moment of the timeline (beyond the ends of a recording its first or its last one, which is no other).
pub(crate) fn source_frame(p: &Project, s: &Sequence, c: &Clip, tl: Time) -> Option<i64> {
    let shown = p.shown(c, TrackKind::Video, tl);
    let of_recording = || {
        let m = p.read_by(c)?;
        let v = m.info.video.get(c.stream as usize).or(m.info.video.first()).filter(|v| !m.info.is_still() && v.rate.fps() > 0.0)?;
        Some(shown.frame(&crate::plan::even(v, 1)))
    };
    match c.kind {
        ClipKind::Media => of_recording(),
        ClipKind::Compound | ClipKind::Multicam => p.seq(c.sequence).map(|n| shown.frame(&n.frames())),
        _ => None,
    }
    // (what is no recording is another picture at every moment)
    .or_else(|| Some(s.rate.to_frame_round(tl)))
}
/// Of a frame that is replaced: how many frames of the timeline away the last good one before it and the first one behind it are. A frame of the recording that is
/// shown where frames are replaced is not good anywhere. None: it is not replaced.
fn good(p: &P, t: Time, rate: FrameRate, shows: &dyn Fn(i32) -> Option<i64>) -> Option<(Option<i32>, Option<i32>)> {
    if !p.on("active") {
        return None;
    }
    let one = rate.frame_dur();
    let on = |d: i32| p.at(t + Time(one.0 * d as i64)).on("active");
    const FAR: i32 = 120;
    let mut bad: Vec<Option<i64>> = vec![None, shows(0)];
    let mut side = |dir: i32| {
        (1..FAR).map(|d| d * dir).find(|d| {
            let f = shows(*d);
            if on(*d) && !bad.contains(&f) {
                bad.push(f)
            }
            !bad.contains(&f)
        })
    };
    let before = side(-1);
    Some((before, side(1)))
}
/// Whether there is a good frame before and behind one that an effect of a clip replaces at a moment of the timeline. None: it replaces nothing there.
pub fn good_beside(p: &Project, s: &Sequence, c: &Clip, fx: Id, tl: Time) -> Option<[bool; 2]> {
    let f = c.fx.iter().find(|f| f.id == fx && f.kind == "repair_frame")?;
    let one = s.rate.frame_dur();
    let lt = c.local_time(tl);
    let shows = |k: i32| source_frame(p, s, c, tl + Time(one.0 * k as i64));
    good(&P::new(schemas::video_fx("repair_frame")?, &f.params, lt), lt, s.rate, &shows).map(|(a, b)| [a.is_some(), b.is_some()])
}
/// Where a clip has frames replaced and there is no good one to make them from.
pub fn without_good(p: &Project, s: &Sequence, c: &Clip) -> Option<Time> {
    for f in c.fx.iter().filter(|f| f.enabled && f.kind == "repair_frame") {
        // its first, its middle and its last moment between two keys
        let all = c.start..=c.end();
        let mut cuts: Vec<Time> = f.params.keys("active").into_iter().flat_map(|k| k.iter().map(|k| c.start + (k.t - c.key_origin))).chain([c.start, c.end()]).filter(|t| all.contains(t)).collect();
        cuts.sort();
        for (a, b) in cuts.iter().zip(&cuts[1..]) {
            let n = s.rate.to_frame_round(*b - *a);
            let bad = [0, n / 2, n - 1].into_iter().filter(|k| (0..n).contains(k)).map(|k| *a + s.rate.frame_dur() * k).find(|t| good_beside(p, s, c, f.id, *t) == Some([false; 2]));
            if bad.is_some() {
                return bad;
            }
        }
    }
    None
}
/// A picture of one moment, as the effect would see it.
fn moment(r: &Renderer, cmd: &mut Cmd, env: &Env, l: &Layer, f: &Effect, k: i32, info: &mut RenderInfo) -> Result<Option<(Tex, Arc<Layer>)>> {
    match l.echoes.iter().find(|e| e.0 == k) {
        Some((_, e)) => Ok(r.layer_before(cmd, env, e, f.id, info)?.map(|t| (t, e.clone()))),
        None => Ok(None),
    }
}
/// The source frame that a layer shows.
fn index(env: &Env, l: &Layer) -> Option<i64> {
    match l.content {
        Content::Frame { need, .. } => env.plan.needs.get(need).and_then(|n| env.frames.frame(n)).map(|f| f.index),
        _ => None,
    }
}
fn luma_of(c: &mut Ctx, t: &Tex, (bw, bh): (u32, u32)) -> Result<Tex> {
    flow::luma(c, t, bw, bh, [0.0, 0.0, 1.0, 1.0], [0.25, 0.5, 0.25, 1.0])
}
/// How what is here moves to other pictures, not counting what lies in the masks (frame-sized): found again from what is around it.
fn ways(c: &mut Ctx, t: &Tex, others: &[&Tex], hole: Option<&Tex>) -> Result<Vec<Tex>> {
    let size = flow::base_size(t.width(), t.height());
    let mut bases = vec![luma_of(c, t, size)?];
    for x in others {
        bases.push(luma_of(c, x, size)?)
    }
    let pyr = flow::pyramids(c, bases)?;
    let pairs: Vec<flow::Pair> = pyr[1..].iter().map(|p| (&pyr[0][..], &p[..], None)).collect();
    let flows = flow::estimate(c, &pairs)?;
    match hole {
        None => Ok(flows),
        Some(m) => again(c, &flows, m),
    }
}
/// Motion in the mask from what is around it.
fn again(c: &mut Ctx, flows: &[Tex], m: &Tex) -> Result<Vec<Tex>> {
    flows
        .iter()
        .map(|f| {
            let t = c.pass(&M, "rp_hole").ins(&[f, m]).at(f.width(), f.height(), fmt::RGBA32F)?;
            flow::filled(c, t)
        })
        .collect()
}
/// A picture brought to where things are here, and where it is known.
fn warped(c: &mut Ctx, t: &Tex, way: &Tex, hidden: Option<&Tex>) -> Result<[Tex; 2]> {
    let (w, h) = (t.width(), t.height());
    let (o, there) = (c.tex(w, h, fmt::RGBA16F), c.tex(w, h, fmt::R16F));
    c.pass(&M, "rp_warp").modes(&[hidden.is_some() as i32]).ins(&[t, way, hidden.unwrap_or(way)]).into(&[&o, &there])?;
    Ok([o, there])
}
/// Wider by so many px and soft.
fn wider(c: &mut Ctx, m: &Tex, grow: f32, feather: f32) -> Result<Tex> {
    let mut m = m.clone();
    if grow > 0.3 {
        let b = blur::gaussian(c, &m, grow * 0.6, grow * 0.6)?;
        m = c.pass(&M, "rp_level").ins(&[&b]).u(&[[0.02, 0.12, 0.0, 0.0]]).like(&b)?
    }
    if feather > 0.3 {
        let b = blur::gaussian(c, &m, feather * 0.5, feather * 0.5)?;
        m = c.pass(&M, "rp_level").ins(&[&b]).u(&[[0.15, 0.85, 0.0, 0.0]]).like(&b)?
    }
    Ok(m)
}
/// Known values spread into what is not known (premultiplied by how much is known).
pub(super) fn spread(c: &mut Ctx, t: &Tex) -> Result<Tex> {
    let mut lv = vec![t.clone()];
    while lv.last().is_some_and(|x| x.width() > 2 && x.height() > 2) {
        let s = &lv[lv.len() - 1];
        lv.push(c.pass(&M, "rp_down").ins(&[s]).at(s.width().div_ceil(2), s.height().div_ceil(2), fmt::RGBA16F)?)
    }
    let mut cur = lv.pop().context("no levels")?;
    while let Some(s) = lv.pop() {
        cur = c.pass(&M, "rp_up").ins(&[&s, &cur]).like(&s)?
    }
    Ok(cur)
}
/// What is not known of a picture (alpha 0, premultiplied), made from what is around it by patches of the rest that go on as its edges do: from a size at which the hole is small to the finer ones
/// (Wexler, Shechtman, Irani, "Space-time completion of video", IEEE PAMI 29 (2007); the search is that of Barnes and others, "PatchMatch", SIGGRAPH 2009).
fn from_around(c: &mut Ctx, t: &Tex, seed: f32) -> Result<Tex> {
    // (at a quarter of a UHD picture: what is made up has no finer detail than that)
    let s = (t.width() as f32 / 960.0).max(1.0);
    let (w, h) = (((t.width() as f32 / s) as u32).max(16), ((t.height() as f32 / s) as u32).max(16));
    let mut known = vec![if s > 1.0 { c.pass(&M, "rp_take").ins(&[t]).at(w, h, fmt::RGBA16F)? } else { t.clone() }];
    while known.len() < 5 && known.last().is_some_and(|x| x.width().min(x.height()) >= 48) {
        let x = &known[known.len() - 1];
        known.push(c.pass(&M, "rp_down").ins(&[x]).at(x.width().div_ceil(2), x.height().div_ceil(2), fmt::RGBA16F)?)
    }
    let mut x = spread(c, known.last().context("no levels")?)?;
    let mut f: Option<Tex> = None;
    let coarsest = known.len() - 1;
    for (n, k) in known.iter().enumerate().rev() {
        let (w, h) = (k.width(), k.height());
        let hole = c.pass(&M, "rp_gap").ins(&[k]).at(w, h, fmt::R16F)?;
        x = c.pass(&M, "rp_fill").ins(&[k, &x]).at(w, h, fmt::RGBA16F)?;
        if let Some(was) = f {
            let finer = c.pass(&M, "rp_finer").ins(&[&was, &hole]).at(w, h, fmt::RGBA32F)?;
            x = c.pass(&M, "rp_vote").ins(&[&x, &hole, &finer]).like(&x)?;
            f = Some(finer)
        }
        let reach = if n == coarsest { w.max(h) as f32 } else { 24.0 };
        for turn in 0..if n == coarsest { 8 } else { 3 } {
            for (i, step) in [0i32, 8, 4, 2, 1].into_iter().enumerate() {
                let fresh = f.is_none();
                let was = f.unwrap_or_else(|| x.clone());
                let u = [[step as f32, reach / (1 << (turn + i).min(5)) as f32, seed + (n * 64 + turn * 5 + i) as f32, fresh as u8 as f32]];
                f = Some(c.pass(&M, "rp_match").ins(&[&x, &hole, &was]).u(&u).at(w, h, fmt::RGBA32F)?)
            }
            if let Some(f) = &f {
                x = c.pass(&M, "rp_vote").ins(&[&x, &hole, f]).like(&x)?
            }
        }
    }
    if s > 1.0 { c.pass(&M, "rp_take").ins(&[&x]).at(t.width(), t.height(), fmt::RGBA16F) } else { Ok(x) }
}
/// What is known of a hole (straight, alpha = how much) laid into the picture: without a seam, with what nobody knows made from around.
fn heal(c: &mut Ctx, t: &Tex, known: &Tex, hole: &Tex, soft: &Tex, seam: f32, around: bool, seed: f32) -> Result<Tex> {
    let near = blur::gaussian(c, hole, 5.0 * c.px.max(0.4), 5.0 * c.px.max(0.4))?;
    let s = c.pass(&M, "rp_seam").ins(&[t, known, hole, &near]).at(t.width(), t.height(), fmt::RGBA16F)?;
    let s = if seam > 0.0 { spread(c, &s)? } else { s };
    let rest = match around {
        false => known.clone(),
        // what other frames told is there by then, and what is made goes on from it
        true => {
            let told = c.pass(&M, "rp_told").ins(&[t, known, &s, hole]).u(&[[seam, 0.0, 0.0, 0.0]]).at(t.width(), t.height(), fmt::RGBA16F)?;
            from_around(c, &told, seed)?
        }
    };
    c.pass(&M, "rp_heal").ins(&[t, known, &s, &rest, soft]).u(&[[seam, 0.0, 0.0, 0.0]]).like(t)
}
fn show(c: &mut Ctx, t: &Tex, m: &Tex) -> Result<Tex> {
    let white = if pn_color::is_hdr(c.space) && c.space == c.env.plan.out { c.space.tf.encode(1.0) as f32 } else { 1.0 };
    c.pass(&M, "rp_show").ins(&[t, m]).u(&[[white, 0.0, 0.0, 0.0]]).like(t)
}
/// Places of a text of numbers: rows of `n`.
pub(crate) fn rows<const N: usize>(text: &str) -> Vec<[f32; N]> {
    let v: Vec<Vec<f64>> = serde_json::from_str(text).unwrap_or_default();
    v.into_iter().filter(|r| r.len() >= N && r.iter().all(|x| x.is_finite())).map(|r| std::array::from_fn(|i| r[i] as f32)).collect()
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn run(r: &Renderer, cmd: &mut Cmd, env: &Env, l: &Layer, f: &Effect, input: &Tex, space: ColorSpace, info: &mut RenderInfo) -> Result<Tex> {
    let s = schemas::video_fx(&f.kind).context("unknown effect")?;
    let p = P::new(s, &f.params, l.local_t);
    match f.kind.as_str() {
        "dust" => dust(r, cmd, env, l, f, &p, input, space, info),
        "repair_frame" => frame(r, cmd, env, l, f, &p, input, space, info),
        _ => remove(r, cmd, env, l, f, &p, input, space, info),
    }
}
#[allow(clippy::too_many_arguments)]
fn dust(r: &Renderer, cmd: &mut Cmd, env: &Env, l: &Layer, f: &Effect, p: &P, t: &Tex, space: ColorSpace, info: &mut RenderInfo) -> Result<Tex> {
    // the nearest frame on each side that is another one: those of the recording, else of the timeline
    let own = index(env, l);
    let mut sides: Vec<Tex> = vec![];
    for side in [[BEFORE, -1, -2], [BEHIND, 1, 2]] {
        for k in side {
            let other = l.echoes.iter().find(|e| e.0 == k).is_some_and(|e| own.is_none() || index(env, &e.1) != own);
            if other && let Some((x, _)) = moment(r, cmd, env, l, f, k, info)? {
                sides.push(x);
                break;
            }
        }
        if sides.is_empty() {
            sides.push(t.clone())
        }
    }
    if sides.len() < 2 {
        sides.push(t.clone())
    }
    let have = [!sides[0].ptr_eq(t), !sides[1].ptr_eq(t)];
    let stamps: Vec<[f32; 4]> = match own {
        Some(i) => {
            let to = onto_frame(env, l);
            rows::<4>(p.text("stamps"))
                .into_iter()
                .filter(|s| s[0].round() as i64 == i)
                .take(64)
                .map(|[_, x, y, r]| {
                    let (a, b) = (to([x, y]), to([x, y + r]));
                    [a[0], a[1], (b[0] - a[0]).hypot(b[1] - a[1]), 0.0]
                })
                .collect()
        }
        None => vec![],
    };
    let mut ctx = Ctx::new(cmd, env, l.local_t, space);
    let c = &mut ctx;
    let (w, h) = (t.width(), t.height());
    let find = p.on("find") && have[0] && have[1];
    if !find && stamps.is_empty() {
        return if p.on("show_mask") { let z = c.pass(&M, "rp_none").ins(&[t]).at(w, h, fmt::R16F)?; show(c, t, &z) } else { Ok(t.clone()) };
    }
    let mut m = c.pass(&M, "rp_none").ins(&[t]).at(w, h, fmt::R16F)?;
    let both: Vec<&Tex> = sides.iter().collect();
    if find {
        // a mark has no motion of its own: what does not fit either side is found again from what is around it, and then looked at
        let way = ways(c, t, &both, None)?;
        let [a, _] = warped(c, &sides[0], &way[0], None)?;
        let [b, _] = warped(c, &sides[1], &way[1], None)?;
        let least = 0.13 * (0.12f32).powf(p.pct("sensitivity"));
        let least = least * c.k.min(1.0).sqrt().max(0.5);
        let off = c.pass(&M, "rp_off").ins(&[t, &a, &b]).u(&[[least * 1.2, 0.0, 0.0, 0.0]]).at(w, h, fmt::R16F)?;
        let off = wider(c, &off, 4.0 * c.px.max(0.5), 0.0)?;
        let way = again(c, &way, &off)?;
        let [a, ia] = warped(c, &sides[0], &way[0], None)?;
        let [b, ib] = warped(c, &sides[1], &way[1], None)?;
        m = c.pass(&M, "rp_spike").ins(&[t, &a, &b, &ia, &ib]).u(&[[least, p.f("kind"), 0.0, 0.0]]).at(w, h, fmt::R16F)?;
        // of what is wider than dust nothing is left
        let s = (p.f("size") * c.px).max(1.5);
        let wide = blur::gaussian(c, &m, s * 0.5, s * 0.5)?;
        let core = c.pass(&M, "rp_level").ins(&[&wide]).u(&[[0.62, 0.7, 0.0, 0.0]]).like(&wide)?;
        let back = blur::gaussian(c, &core, s, s)?;
        m = c.pass(&M, "rp_small").ins(&[&m, &wide, &back]).like(&m)?;
        m = wider(c, &m, (p.f("grow") * c.px).max(0.7), 0.0)?
    }
    if !stamps.is_empty() {
        m = c.pass(&M, "rp_stamps").ins(&[&m]).u(&[[stamps.len() as f32, 0.0, 0.0, 0.0]]).data(&stamps).like(&m)?
    }
    if p.on("show_mask") {
        return show(c, t, &m);
    }
    // once more without it: how what is around it moves
    let hole = wider(c, &m, 2.0 * c.px.max(0.5), 0.0)?;
    let way = ways(c, t, &both, Some(&hole))?;
    let [a, ia] = warped(c, &sides[0], &way[0], None)?;
    let [b, ib] = warped(c, &sides[1], &way[1], None)?;
    let none = c.pass(&M, "rp_none").ins(&[t]).at(w, h, fmt::R16F)?;
    let known = c.pass(&M, "rp_both").ins(&[&a, &b, if have[0] { &ia } else { &none }, if have[1] { &ib } else { &none }]).at(w, h, fmt::RGBA16F)?;
    let soft = blur::gaussian(c, &m, 0.7 * c.px.max(0.4), 0.7 * c.px.max(0.4))?;
    let soft = c.pass(&M, "rp_level").ins(&[&soft]).u(&[[0.05, 0.5, 0.0, 0.0]]).like(&soft)?;
    heal(c, t, &known, &hole, &soft, 0.7, !(have[0] && have[1]), (p.time().0 % 977) as f32)
}
#[allow(clippy::too_many_arguments)]
fn frame(r: &Renderer, cmd: &mut Cmd, env: &Env, l: &Layer, f: &Effect, p: &P, t: &Tex, space: ColorSpace, info: &mut RenderInfo) -> Result<Tex> {
    let one = env.plan.seq.rate.frame_dur();
    let shows = |k: i32| source_frame(&env.plan.project, &env.plan.seq, &l.clip, l.seq_t + Time(one.0 * k as i64));
    let Some((lo, hi)) = good(p, l.local_t, env.plan.seq.rate, &shows) else { return Ok(t.clone()) };
    if lo.is_none() && hi.is_none() {
        info.warn("repair_frame", "no good frame is near: what is bad is shown as it is".into())
    }
    let mut get = |cmd: &mut Cmd, k: Option<i32>| -> Result<Option<Tex>> {
        match k {
            Some(k) => Ok(moment(r, cmd, env, l, f, k, info)?.map(|x| x.0)),
            None => Ok(None),
        }
    };
    let by = p.i("by");
    let a = if by != 2 { get(cmd, lo)? } else { None };
    let b = if by != 1 || a.is_none() { get(cmd, hi)? } else { None };
    let mut ctx = Ctx::new(cmd, env, l.local_t, space);
    let c = &mut ctx;
    let (a, b) = match (a, b) {
        (Some(a), Some(b)) => (a, b),
        (Some(x), None) | (None, Some(x)) => return Ok(x),
        (None, None) => return Ok(t.clone()),
    };
    let (lo, hi) = (lo.unwrap_or(-1) as f32, hi.unwrap_or(1) as f32);
    let k = -lo / (hi - lo);
    if by == 3 {
        return c.pass(&M, "rp_mix").ins(&[&a, &b]).u(&[[k, 0.0, 0.0, 0.0]]).like(t);
    }
    c.overlap(|c| {
        let size = flow::base_size(t.width(), t.height());
        let bases = vec![luma_of(c, &a, size)?, luma_of(c, &b, size)?];
        let pyr = flow::pyramids(c, bases)?;
        let [ab, ba] = flow::both_ways(c, &pyr[0], &pyr[1], None)?;
        let mid = flow::at_time(c, &pyr[0][0], &pyr[1][0], &ab, &ba, k)?;
        c.pass(&M, "rp_between").ins(&[&a, &b, &mid, &ab, &ba]).u(&[[k, 0.0, 0.0, 0.0]]).like(t)
    })
}
/// Where what is to be removed is in a layer, over the frame: its outlines, or the people or things that were found.
fn covered(r: &Renderer, cmd: &mut Cmd, env: &Env, l: &Layer, f: &Effect, what: i32, space: ColorSpace, info: &mut RenderInfo) -> Result<Option<Tex>> {
    match what {
        0 => comp::effect_mask(&mut Ctx::new(cmd, env, l.local_t, space), f, outlined(env, l)),
        k => {
            let of = if k == 1 { OutlineOf::People } else { OutlineOf::Objects };
            let Some(m) = r.laid(cmd, env, l, pn_vision::mask::open(of, WHO), "remove", info)? else { return Ok(None) };
            // outlines say which of them
            match comp::effect_mask(&mut Ctx::new(cmd, env, l.local_t, space), f, outlined(env, l))? {
                Some(o) => Ctx::new(cmd, env, l.local_t, space).pass(&M, "rp_both_masks").ins(&[&m, &o]).like(&m).map(Some),
                None => Ok(Some(m)),
            }
        }
    }
}
#[allow(clippy::too_many_arguments)]
fn remove(r: &Renderer, cmd: &mut Cmd, env: &Env, l: &Layer, f: &Effect, p: &P, t: &Tex, space: ColorSpace, info: &mut RenderInfo) -> Result<Tex> {
    let what = p.i("what");
    let Some(m) = covered(r, cmd, env, l, f, what, space, info)? else {
        if what == 0 {
            info.warn("fx", "remove: it has no outline yet that says what goes".into())
        }
        return Ok(t.clone());
    };
    let px = env.plan.opts.h as f32 / 1080.0;
    let (grow, feather) = (p.f("grow") * px, p.f("feather") * px);
    let hole = {
        let mut c = Ctx::new(cmd, env, l.local_t, space);
        let m = wider(&mut c, &m, grow, 0.0)?;
        if p.on("show_mask") {
            return show(&mut c, t, &m);
        }
        m
    };
    let known = {
        let mut c = Ctx::new(cmd, env, l.local_t, space);
        c.pass(&M, "rp_none").ins(&[t]).at(t.width(), t.height(), fmt::RGBA16F)?
    };
    let mut known = known;
    let own = index(env, l);
    if p.i("fill") == 0 {
        // (motion next to the thing is its own in part)
        let shy = wider(&mut Ctx::new(cmd, env, l.local_t, space), &hole, 10.0 * px, 0.0)?;
        // from frame to frame on either side: what is far away is found from what is nearer. (the last one, what is hidden in it, the way there)
        let mut last: [Option<(Tex, Tex, Tex)>; 2] = [None, None];
        for k in away(p.i("frames"), p.i("looks")) {
            let Some((x, e)) = moment(r, cmd, env, l, f, k, info)? else { continue };
            if own.is_some() && index(env, &e) == own {
                continue;
            }
            let (there, there_shy) = match covered(r, cmd, env, &e, f, what, space, info)? {
                Some(m) => {
                    let mut c = Ctx::new(cmd, env, l.local_t, space);
                    let m = wider(&mut c, &m, grow + 2.0 * px, 0.0)?;
                    let s = wider(&mut c, &m, 10.0 * px, 0.0)?;
                    (m, s)
                }
                None => {
                    let z = Ctx::new(cmd, env, l.local_t, space).pass(&M, "rp_none").ins(&[t]).at(t.width(), t.height(), fmt::R16F)?;
                    (z.clone(), z)
                }
            };
            let mut ctx = Ctx::new(cmd, env, l.local_t, space);
            let c = &mut ctx;
            let side = (k > 0) as usize;
            let (from, gone) = last[side].as_ref().map_or((t.clone(), shy.clone()), |x| (x.0.clone(), x.1.clone()));
            let (way, next) = c.overlap(|c| -> Result<_> {
                let step = ways(c, &from, &[&x], Some(&gone))?;
                // what is here and not there (behind the thing, there) moved nowhere: that is found again from around it too
                let [w, seen] = warped(c, &x, &step[0], Some(&there))?;
                let off = c.pass(&M, "rp_gone").ins(&[&from, &w, &seen, &gone]).u(&[[0.05, 0.0, 0.0, 0.0]]).at(t.width(), t.height(), fmt::R16F)?;
                let off = wider(c, &off, 8.0 * px, 0.0)?;
                let step = again(c, &step, &off)?.swap_remove(0);
                let way = match &last[side] {
                    Some((.., before)) => c.pass(&M, "rp_chain").ins(&[before, &step]).like(&step)?,
                    None => step,
                };
                let [w, seen] = warped(c, &x, &way, Some(&there))?;
                Ok((way, c.pass(&M, "rp_under").ins(&[&known, &w, &seen]).like(&known)?))
            })?;
            known = next;
            last[side] = Some((x, there_shy, way))
        }
    }
    let mut ctx = Ctx::new(cmd, env, l.local_t, space);
    let c = &mut ctx;
    let soft = wider(c, &hole, 0.0, feather)?;
    heal(c, t, &known, &hole, &soft, 1.0, true, 1.0)
}
/// The pixels of a sensor that are always wrong, put right from what is beside them.
pub(crate) fn dead_pixels(c: &mut Ctx, l: &Layer, p: &P, t: &Tex) -> Result<Tex> {
    let (sw, sh) = fill::source_size(c.env.plan, l);
    let to = onto_frame(c.env, l);
    let at = |x: f32, y: f32| to([(x + 0.5) / sw as f32, (y + 0.5) / sh as f32]);
    let list: Vec<[f32; 4]> = rows::<2>(p.text("map")).into_iter().take(256).map(|[x, y]| { let q = at(x, y); [q[0], q[1], 0.0, 0.0] }).collect();
    if list.is_empty() {
        return Ok(t.clone());
    }
    let one = { let (a, b) = (at(0.0, 0.0), at(0.0, 1.0)); (b[0] - a[0]).hypot(b[1] - a[1]) };
    let r = (p.f("size") * one * 0.75).max(0.35);
    c.pass(&M, "rp_dead").ins(&[t]).u(&[[list.len() as f32, r, p.pct("strength"), p.on("show_mask") as u8 as f32]]).data(&list).like(t)
}
/// What lies in the outlines, replaced by what lies elsewhere in the picture.
pub(crate) fn patch(c: &mut Ctx, l: &Layer, f: &Effect, p: &P, t: &Tex, info: &mut RenderInfo) -> Result<Tex> {
    let lies = outlined(c.env, l);
    let Some(m) = comp::effect_mask(c, f, lies)? else {
        info.warn("fx", "patch: it has no outline yet that says where it lies".into());
        return Ok(t.clone());
    };
    let to = onto_frame(c.env, l);
    let w = P::new(schemas::window(), &f.mask_params, c.t);
    let mid = f.outlines_middle(c.t).unwrap_or([0.5, 0.5]);
    let (d, k, r) = (w.v("track_pos"), w.f("track_scale"), w.rad("track_rotation"));
    let here = to([mid[0] + d[0], mid[1] + d[1]]);
    let from = p.v("from");
    // where it is taken from goes along with the outline, or stays where it is
    let there = match p.on("follow") {
        true => {
            let aspect = { let (a, b, c) = (to([0.0, 0.0]), to([1.0, 0.0]), to([0.0, 1.0])); (b[0] - a[0]).hypot(b[1] - a[1]) / (c[0] - a[0]).hypot(c[1] - a[1]).max(1e-6) };
            let (x, y) = ((from[0] - mid[0]) * aspect, from[1] - mid[1]);
            let (x, y) = ((x * r.cos() - y * r.sin()) * k, (x * r.sin() + y * r.cos()) * k);
            to([mid[0] + d[0] + x / aspect, mid[1] + d[1] + y])
        }
        false => to([from[0], from[1]]),
    };
    let (a, s) = (p.rad("rotation"), 1.0 / p.f("scale").max(0.01));
    let (cs, sn) = (a.cos() * s, a.sin() * s);
    let u = [[cs, sn, there[0] - cs * here[0] - sn * here[1], -sn], [cs, there[1] + sn * here[0] - cs * here[1], (p.pct("exposure")).exp2(), 0.0]];
    let known = c.pass(&M, "rp_patch").ins(&[t]).u(&u).at(t.width(), t.height(), fmt::RGBA16F)?;
    let hole = wider(c, &m, 0.0, 0.0)?;
    let soft = wider(c, &m, 0.0, p.f("feather") * c.px)?;
    heal(c, t, &known, &hole, &soft, p.pct("match"), false, 0.0)
}
