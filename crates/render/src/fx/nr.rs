//! Noise reduction: spatial (multi-scale non-local means) and motion-compensated temporal.
use super::*;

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
    measure(c, &b)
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
            level = Some(measure(c, &blocks)?)
        }
    }
    let level = level.map_or_else(|| measure(c, &blocks), Ok)?;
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
/// Average with motion-compensated neighbours (pictures of other frames) wherever they agree within the assumed noise. Strengths and
/// `motion` tolerance 0..1.
/// `last`: nothing comes after it (`Pass::out`).
pub(crate) fn temporal(c: &mut Ctx, t: &Tex, near: &[(i32, Tex)], luma: f32, chroma: f32, motion: f32, last: bool) -> Result<Tex> {
    let (w, h) = (t.width(), t.height());
    let (bw, bh) = flow::base_size(w, h);
    // nearest frames first; at most three on each side
    let mut list: Vec<&(i32, Tex)> = near.iter().collect();
    list.sort_by_key(|n| n.0.abs());
    list.truncate(6);
    let mut pics: Vec<Tex> = list.into_iter().map(|x| x.1.clone()).collect();
    let mut bases = vec![];
    for x in std::iter::once(t).chain(&pics) {
        bases.push(flow::luma(c, x, bw, bh, [0.0, 0.0, 1.0, 1.0], [0.25, 0.5, 0.25, 1.0])?)
    }
    let pyr = flow::pyramids(c, bases)?;
    let cur = &pyr[0];
    let pairs: Vec<flow::Pair> = pyr[1..].iter().map(|p| (&cur[..], &p[..], None)).collect();
    let mut flows = flow::estimate(c, &pairs)?;
    let n = pics.len() as i32;
    pics.resize(6, t.clone());
    flows.resize(6, cur[0].clone());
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
