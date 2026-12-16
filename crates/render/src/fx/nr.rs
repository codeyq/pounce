//! Noise reduction: spatial (multi-scale non-local means) and motion-compensated temporal.
use super::*;
use pn_vision::{film_noise, nets};

pub(super) static M: Module = Module::new("fx.nr", &[include_str!("nr.metal")]);

/// Noise standard deviation (code values) a strength of 0..1 is meant for.
fn sigma(strength: f32) -> f32 {
    0.055 * strength.powf(1.5)
}
/// Strength 0..1 in measured noise: a bit more than half takes out what there is, more also what is blotchier than it looks.
fn portion(strength: f32) -> f32 {
    3.4 * strength.powf(1.5)
}
/// Noise of blocks of a picture.
fn blocks(c: &mut Ctx, t: &Tex, alpha: bool) -> Result<Tex> {
    let fc = [(6, Const::Bool(alpha))];
    // two thousand blocks are enough (the level is right within a per cent); reading all of a large picture is what costs
    let step = 16 * ((t.width() as f32 * t.height() as f32 / 5e5).sqrt().round() as u32).max(1);
    let pass = c.pass(&M, "nr_noise").consts(&fc).ins(&[t]).u(&[[step as f32, 0.0, 0.0, 0.0]]);
    pass.at(t.width().div_ceil(step), t.height().div_ceil(step), Fmt::RG16Float)
}
/// Noise (standard deviation of luma and chroma code values) of the flat parts of a picture, 1×1.
fn measure(c: &mut Ctx, blocks: &Tex) -> Result<Tex> {
    let level = c.tex(1, 1, Fmt::RG16Float);
    // the flatter part of the picture
    let pass = c.pass(&M, "nr_level").ins(&[blocks]).u(&[[0.3, 0.0, 0.0, 0.0]]).grid(Grid::Groups(512));
    pass.dispatch(&[&level], 1, 1)?;
    Ok(level)
}
/// Noise of a picture without coverage (`measure`).
pub(crate) fn level(c: &mut Ctx, t: &Tex) -> Result<Tex> {
    let b = blocks(c, t, false)?;
    of_whole(c, &b, 0)
}
/// Noise that was measured in whole pictures, by what it is of.
static WHOLE: Mutex<std::collections::VecDeque<(u64, Tex)>> = Mutex::new(std::collections::VecDeque::new());
/// The noise of a photo is that of all of it. While somebody drags what is on the screen is drawn alone (`seen`): it goes by what was found when the whole one was drawn.
fn of_whole(c: &mut Ctx, blocks: &Tex, k: u64) -> Result<Tex> {
    let Some(key) = c.whole.map(|w| hash64(&k.to_le_bytes(), w)) else { return measure(c, blocks) };
    if c.env.plan.opts.cut.is_some()
        && let Some(t) = WHOLE.lock().iter().find(|w| w.0 == key).map(|w| w.1.clone())
    {
        c.cmd.keep(t.clone());
        return Ok(t);
    }
    let t = measure(c, blocks)?;
    if c.env.plan.opts.cut.is_none() {
        let mut v = WHOLE.lock();
        v.retain(|w| w.0 != key);
        v.push_back((key, t.clone()));
        if v.len() > 32 {
            v.pop_front();
        }
    }
    Ok(t)
}
/// What noise is measured of: the picture before this node of this clip, at this moment and size; the network sees another one.
pub(crate) fn whole(p: &Plan, l: &Layer, v: usize, s: &crate::grade::Spatial) -> u64 {
    hash64(format!("{} {} {} {:?} {v} {} {} {}", p.project.uuid, p.seq.id, l.clip.id, l.local_t, p.opts.w, p.opts.h, s.nr_net > 0.0).as_bytes(), 0x6e6f697365)
}
/// The whole picture was drawn: a part of it can be drawn as it is there.
pub(crate) fn known(p: &Plan, l: &Layer, v: usize, s: &crate::grade::Spatial) -> bool {
    let k: u64 = match s {
        s if s.nr_net > 0.0 => 0,
        s if s.spatial_nr() || s.nr_both > 0.0 => 1,
        // (over time alone: it does not go by that of the whole)
        _ => return true,
    };
    let key = hash64(&k.to_le_bytes(), whole(p, l, v, s));
    WHOLE.lock().iter().any(|w| w.0 == key)
}
/// Strengths 0..1; `radius` 0 small, 1 medium, 2 large = number of coarser levels cleaned first (blotchy, low-frequency noise).
pub(crate) struct Spatial {
    pub luma: f32,
    pub chroma: f32,
    pub radius: i32,
    /// What is compared around a pixel: 0 a window of 5 x 5, 1 of 7 x 7 (the last level of the viewer 5 x 5), 2 of 9 x 9.
    pub mode: i32,
    /// Share of the result, the picture as it was for the rest.
    pub blend: f32,
    /// The picture is premultiplied; otherwise w is a key and is kept.
    pub alpha: bool,
}
pub(crate) fn spatial(c: &mut Ctx, t: &Tex, s: &Spatial) -> Result<Tex> {
    spatial_by(c, t, s, None)
}
/// `told`: how strong the noise is (1 x 1), instead of what is measured in `t`; and of how many frames around it `t` was fused (alpha: its share of them), whose noise it
/// does not have.
fn spatial_by(c: &mut Ctx, t: &Tex, s: &Spatial, told: Option<(&Tex, usize)>) -> Result<Tex> {
    let Spatial { luma, chroma, radius, mode, blend, alpha } = *s;
    let (sy, sc) = (portion(luma.max(chroma * 0.35)), portion(chroma));
    let levels = radius.clamp(0, 2) as usize;
    let mut pyr = vec![t.clone()];
    let level = match told {
        Some((l, _)) => l.clone(),
        // (measured beside the smaller pictures: `Ctx::overlap`)
        None => {
            let blocks = blocks(c, t, alpha)?;
            of_whole(c, &blocks, 1)?
        }
    };
    for i in 0..levels {
        pyr.push(blur::down2(c, &pyr[i])?);
    }
    let fused = told.map_or(0, |t| t.1);
    let mut diff: Option<Tex> = None;
    for i in (0..=levels).rev() {
        let (last, src) = (i == 0, &pyr[i]);
        let r = match mode {
            0 => 2,
            2 => 4,
            _ if last && c.quality() != Quality::High => 2,
            _ => 3,
        };
        let fall = |f: f32| f.powi(i as i32);
        let fc = [
            (0, Const::Int(r)),
            (1, Const::Bool(!last)),
            (2, Const::Bool(diff.is_some())),
            (3, Const::Bool(luma > 0.0)),
            (4, Const::Bool(chroma > 0.0)),
            (6, Const::Bool(alpha)),
            (7, Const::Bool(fused > 0)),
        ];
        let corr = diff.as_ref().unwrap_or(src);
        let u = [[sy * fall(0.5), sc * fall(0.62), blend, fused as f32]];
        let pass = c.pass(&M, "nr_spatial").consts(&fc).ins(&[src, corr, &level]).u(&u).grid(Grid::Tiles(32));
        diff = Some(if last { pass.out(src)? } else { pass.within().at(src.width(), src.height(), fmt::RGBA16F)? });
    }
    diff.context("spatial noise reduction")
}
/// Frames around one, the nearest first, and the motion that leads from it to each, in pixels of `size`.
struct Around {
    pics: Vec<Tex>,
    flows: Vec<Tex>,
    size: (u32, u32),
}
fn around(c: &mut Ctx, t: &Tex, near: &[(i32, Tex)], most: usize, range: pn_model::FlowRange) -> Result<Around> {
    let size = flow::base_size(t.width(), t.height());
    let mut list: Vec<&(i32, Tex)> = near.iter().collect();
    list.sort_by_key(|n| n.0.abs());
    list.truncate(most);
    let pics: Vec<Tex> = list.into_iter().map(|x| x.1.clone()).collect();
    let mut bases = vec![];
    for x in std::iter::once(t).chain(&pics) {
        bases.push(flow::luma(c, x, size.0, size.1, [0.0, 0.0, 1.0, 1.0], [0.25, 0.5, 0.25, 1.0])?)
    }
    let pyr = flow::pyramids(c, bases)?;
    let pairs: Vec<flow::Pair> = pyr[1..].iter().map(|p| (&pyr[0][..], &p[..], None)).collect();
    let flows = if pairs.is_empty() { vec![] } else { flow::estimate_in(c, &pairs, range)? };
    Ok(Around { pics, flows, size })
}
/// Strengths and tolerance of motion 0..1; how far motion is looked for.
#[derive(Copy, Clone)]
pub(crate) struct Temporal {
    pub luma: f32,
    pub chroma: f32,
    pub motion: f32,
    pub range: pn_model::FlowRange,
}
/// Average with motion-compensated neighbours (pictures of other frames) wherever they agree within the assumed noise.
/// `last`: nothing comes after it (`Pass::out`).
pub(crate) fn temporal(c: &mut Ctx, t: &Tex, near: &[(i32, Tex)], how: Temporal, last: bool) -> Result<Tex> {
    let Temporal { luma, chroma, motion, range } = how;
    let (w, h) = (t.width(), t.height());
    let Around { mut pics, mut flows, size: (bw, bh) } = around(c, t, near, 6, range)?;
    let n = pics.len() as i32;
    pics.resize(6, t.clone());
    flows.resize(6, t.clone());
    let k = c.k.min(1.0).sqrt();
    let (sy, sc) = (sigma(luma) * k, sigma(chroma) * k);
    let u = [
        [sy, sc, (sy > 0.0) as u8 as f32, (sc > 0.0) as u8 as f32],
        [2.4f32.powf(motion * 2.0 - 1.0), w as f32 / bw as f32, h as f32 / bh as f32, 0.0],
    ];
    let ins: Vec<&Tex> = std::iter::once(t).chain(&pics).chain(&flows).collect();
    let pass = c.pass(&M, "nr_temporal").consts(&[(5, Const::Int(n))]).ins(&ins).u(&u);
    if last { pass.out(t) } else { pass.within().like(t) }
}
/// What the network goes on from: Pounce's own noise reduction of what was fused (`fused`, of `n` frames around it), told how much noise is left in each of its pixels:
/// that of the frame (`noise`), less what the frames around it took out (`spatial_by`). Measured in the fused picture itself, the noise was the fine texture that fusing
/// keeps, where a photograph has it everywhere (of a tennis player before a wire fence eight times the noise there was): it took the texture out with the noise, and the
/// network did not bring it back.
fn own_of(c: &mut Ctx, fused: &Tex, noise: &Tex, n: usize) -> Result<Tex> {
    spatial_by(c, fused, &Spatial { luma: 0.45, chroma: 0.45, radius: 1, mode: 1, blend: 1.0, alpha: false }, Some((noise, n)))
}
/// What the network for film makes of it (`pn_vision::film_noise`): `amount` 0..1 of the way there.
pub(crate) fn film(c: &mut Ctx, t: &Tex, near: &[(i32, Tex)], range: pn_model::FlowRange, amount: f32) -> Result<Tex> {
    let Sees { near, per, level, own, coarse, told } = film_sees(c, t, near, range)?;
    let (q, f) = (c.env.q, film_noise::Film { frame: t, near: &near, per, level: &level, fine: &own, coarse: &coarse, told: &told });
    let net = networks::of(&c.env.plan.project, nets::For::FilmNoise)?.net;
    let made = film_noise::fused(c.cmd, q, &f)?;
    let own = own_of(c, &made[0], &told, near.len())?;
    film_noise::clean(c.cmd, q, &net, &f, &made, &own, amount)
}
/// What the network sees: frames around it with their motion, in pixels of `per` of the frame's; how strong the noise is (`level`, the larger of what the frame and what
/// the frames around it say); and how strong it is for its own noise reduction (`own`): what the frame says, but no more than what the frames around it say (`nr_still`),
/// which texture does not raise. (Where nothing but noise is, the two are as near as the measures are to each other: 0.89 to 0.95 and 0.88 to 0.92 of it, at 0.8 to 3 %.)
/// `coarse`: the same of means of `film_noise::COARSE` x `COARSE` pixels, measured as `own` is; what the network changes is held to it. `told`: what its own noise
/// reduction is told, `own` and a little more where the picture has grain of its own (`nr_told`).
struct Sees {
    near: Vec<(Tex, Tex)>,
    per: [f32; 2],
    level: Tex,
    own: Tex,
    coarse: Tex,
    told: Tex,
}
/// Means of `m` x `m` pixels.
fn means(c: &mut Ctx, t: &Tex, m: u32) -> Result<Tex> {
    c.pass(&M, "nr_box").ins(&[t]).u(&[[m as f32, 0.0, 0.0, 0.0]]).at(t.width().div_ceil(m), t.height().div_ceil(m), fmt::RGBA16F)
}
fn film_sees(c: &mut Ctx, t: &Tex, near: &[(i32, Tex)], range: pn_model::FlowRange) -> Result<Sees> {
    let mut noise = level(c, t)?;
    let (mut own, mut told) = (noise.clone(), None);
    let a = around(c, t, near, film_noise::NEAR, range)?;
    let (w, h) = (t.width(), t.height());
    let per = [w as f32 / a.size.0 as f32, h as f32 / a.size.1 as f32];
    let m = film_noise::COARSE;
    let tm = means(c, t, m)?;
    let blocks_m = blocks(c, &tm, false)?;
    let mut coarse = of_whole(c, &blocks_m, 2)?;
    if let Some(p) = a.pics.first() {
        let n = a.pics.len().min(2) - 1;
        let step = 16 * ((w as f32 * h as f32 / 5e5).sqrt().round() as u32).max(1);
        let ins = [t, p, &a.pics[n], &a.flows[0], &a.flows[n]];
        let u = [[step as f32, per[0], per[1], 0.0]];
        let apart = c.pass(&M, "nr_apart").ins(&ins).u(&u).at(w.div_ceil(step), h.div_ceil(step), Fmt::RG16Float)?;
        let apart = measure(c, &apart)?;
        let still = c.pass(&M, "nr_still").ins(&ins).u(&u).at(w.div_ceil(step), h.div_ceil(step), Fmt::RG16Float)?;
        let still = measure(c, &still)?;
        own = c.pass(&M, "nr_least").ins(&[&noise, &still]).at(1, 1, Fmt::RG16Float)?;
        told = Some((noise.clone(), still));
        noise = c.pass(&M, "nr_most").ins(&[&noise, &apart]).at(1, 1, Fmt::RG16Float)?;
        // the same of the means, each of the two frames beside it at the mean its motion leads to
        let (pm, qm) = (means(c, p, m)?, means(c, &a.pics[n], m)?);
        let step = 16 * ((tm.width() as f32 * tm.height() as f32 / 5e5).sqrt().round() as u32).max(1);
        let u = [[step as f32, per[0] / m as f32, per[1] / m as f32, 0.0]];
        let still = c.pass(&M, "nr_still").ins(&[&tm, &pm, &qm, &a.flows[0], &a.flows[n]]).u(&u).at(tm.width().div_ceil(step), tm.height().div_ceil(step), Fmt::RG16Float)?;
        let still = measure(c, &still)?;
        coarse = c.pass(&M, "nr_least").ins(&[&coarse, &still]).at(1, 1, Fmt::RG16Float)?
    }
    let told = match told {
        Some((frame, still)) => c.pass(&M, "nr_told").ins(&[&frame, &still, &coarse, &own]).at(1, 1, Fmt::RG16Float)?,
        None => own.clone(),
    };
    Ok(Sees { near: a.pics.into_iter().zip(a.flows).collect(), per, level: noise, own, coarse, told })
}
/// What the network sees of a frame (0 of `frames`) and what it would see if that had no noise, for those who teach it (`examples/film_pairs.rs`): channels of
/// `w` x `h` places in layers of four, and how strong the noise is.
#[doc(hidden)]
pub fn film_pair(q: &Queue, frames: &[(i32, Tex)], clean: &Tex, w: usize, h: usize) -> Result<[Buf; 3]> {
    let t = &frames.iter().find(|f| f.0 == 0).context("no picture")?.1;
    let near: Vec<(i32, Tex)> = frames.iter().filter(|f| f.0 != 0).cloned().collect();
    let plan = Plan::build(&Arc::new(Project::default()), &Arc::new(Sequence { width: t.width(), height: t.height(), ..Default::default() }), Time::ZERO, &RenderOpts::new(t.width(), t.height()));
    let none = |_: &Need| None;
    let env = Env { plan: &plan, frames: &none, q, below: None };
    let mut cmd = q.cmd("film pair");
    let mut c = Ctx::new(&mut cmd, &env, Time::ZERO, pn_color::space("rec709"));
    let Sees { near, per, level, own, coarse, told } = film_sees(&mut c, t, &near, Default::default())?;
    let f = film_noise::Film { frame: t, near: &near, per, level: &level, fine: &own, coarse: &coarse, told: &told };
    let made = film_noise::fused(c.cmd, q, &f)?;
    let own = own_of(&mut c, &made[0], &told, near.len())?;
    let b = [0; 2].map(|_| q.buffer(w * h * film_noise::SEEN.0 * 2));
    film_noise::seen(&mut cmd, &f, &made, &own, [0, 0], (w, h), &b[0])?;
    film_noise::seen(&mut cmd, &film_noise::Film { frame: clean, ..f }, &made, &own, [0, 0], (w, h), &b[1])?;
    let l = q.buffer(8);
    cmd.copy_to_buffer(&level, &l);
    cmd.commit().wait()?;
    let [x, y] = b;
    Ok([x, y, l])
}
