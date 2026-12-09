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
    let Spatial { luma, chroma, radius, mode, blend, alpha } = *s;
    // (measured beside the smaller pictures: `Ctx::overlap`)
    let blocks = blocks(c, t, alpha)?;
    let (sy, sc) = (portion(luma.max(chroma * 0.35)), portion(chroma));
    let levels = radius.clamp(0, 2) as usize;
    let (mut pyr, mut level) = (vec![t.clone()], None);
    for i in 0..levels {
        pyr.push(blur::down2(c, &pyr[i])?);
        if level.is_none() {
            level = Some(of_whole(c, &blocks, 1)?)
        }
    }
    let level = level.map_or_else(|| of_whole(c, &blocks, 1), Ok)?;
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
        ];
        let corr = diff.as_ref().unwrap_or(src);
        let u = [[sy * fall(0.5), sc * fall(0.62), blend, 0.0]];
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
/// What the network goes on from.
fn own_of(c: &mut Ctx, fused: &Tex) -> Result<Tex> {
    spatial(c, fused, &Spatial { luma: 0.45, chroma: 0.45, radius: 1, mode: 1, blend: 1.0, alpha: false })
}
/// What the network for film makes of it (`pn_vision::film_noise`): `amount` 0..1 of the way there.
pub(crate) fn film(c: &mut Ctx, t: &Tex, near: &[(i32, Tex)], range: pn_model::FlowRange, amount: f32) -> Result<Tex> {
    let (near, per, level) = film_sees(c, t, near, range)?;
    let (q, f) = (c.env.q, film_noise::Film { frame: t, near: &near, per, level: &level });
    let net = networks::of(&c.env.plan.project, nets::For::FilmNoise)?.net;
    let made = film_noise::fused(c.cmd, q, &f)?;
    let own = own_of(c, &made[0])?;
    film_noise::clean(c.cmd, q, &net, &f, &made, &own, amount)
}
type Sees = (Vec<(Tex, Tex)>, [f32; 2], Tex);
fn film_sees(c: &mut Ctx, t: &Tex, near: &[(i32, Tex)], range: pn_model::FlowRange) -> Result<Sees> {
    let mut noise = level(c, t)?;
    let a = around(c, t, near, film_noise::NEAR, range)?;
    let (w, h) = (t.width(), t.height());
    let per = [w as f32 / a.size.0 as f32, h as f32 / a.size.1 as f32];
    if let Some(p) = a.pics.first() {
        let n = a.pics.len().min(2) - 1;
        let step = 16 * ((w as f32 * h as f32 / 5e5).sqrt().round() as u32).max(1);
        let apart = c.pass(&M, "nr_apart").ins(&[t, p, &a.pics[n], &a.flows[0], &a.flows[n]]).u(&[[step as f32, per[0], per[1], 0.0]]).at(w.div_ceil(step), h.div_ceil(step), Fmt::RG16Float)?;
        let apart = measure(c, &apart)?;
        noise = c.pass(&M, "nr_most").ins(&[&noise, &apart]).at(1, 1, Fmt::RG16Float)?
    }
    Ok((a.pics.into_iter().zip(a.flows).collect(), per, noise))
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
    let (near, per, level) = film_sees(&mut c, t, &near, Default::default())?;
    let f = film_noise::Film { frame: t, near: &near, per, level: &level };
    let made = film_noise::fused(c.cmd, q, &f)?;
    let own = own_of(&mut c, &made[0])?;
    let b = [0; 2].map(|_| q.buffer(w * h * film_noise::SEEN.0 * 2));
    film_noise::seen(&mut cmd, &f, &made, &own, [0, 0], (w, h), &b[0])?;
    film_noise::seen(&mut cmd, &film_noise::Film { frame: clean, ..f }, &made, &own, [0, 0], (w, h), &b[1])?;
    let l = q.buffer(8);
    cmd.copy_to_buffer(&level, &l);
    cmd.commit().wait()?;
    let [x, y] = b;
    Ok([x, y, l])
}
