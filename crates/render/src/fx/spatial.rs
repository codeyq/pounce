//! Neighbourhood operations of grade nodes: noise reduction, midtone detail, blur, sharpen, mist, matte clean-up. Pictures are straight
//! node-space RGB; `weights` carries the source alpha (if any) so that nothing invisible bleeds into the picture.
use super::*;
use crate::grade::Spatial;

pub(super) static M: Module = Module::new("fx.spatial", &[include_str!("spatial.metal")]);

/// What the network finds; over time, then in the frame. `near`: the frames beside it that are looked at. What one strength of both asks for stands where the node
/// sets neither itself. The player does not wait for the network: while it plays, both of them by its strength stand there.
pub(crate) fn denoise(c: &mut Ctx, s: &Spatial, input: &Tex, near: &[(i32, Tex)]) -> Result<Tex> {
    let (net, hurried) = (s.nr_net > 0.0, c.env.plan.hurried());
    if net && !hurried {
        let t = nr::film(c, input, near, s.nr_range, s.nr_net / 100.0)?;
        return denoise(c, &Spatial { nr_net: 0.0, nr_both: 0.0, nr_frames: 0, ..*s }, &t, &[]);
    }
    let (mut t, k) = (input.clone(), s.nr_both.max(s.nr_net) / 100.0);
    let time = if s.own_temporal() { [s.nr_t_luma, s.nr_t_chroma, s.nr_motion].map(|v| v / 100.0) } else { [0.65 * k, 0.65 * k, 0.5] };
    if s.temporal() && !near.is_empty() {
        t = nr::temporal(c, &t, near, nr::Temporal { luma: time[0], chroma: time[1], motion: time[2], range: s.nr_range }, false)?
    }
    let frame = if s.spatial_nr() {
        nr::Spatial { luma: s.nr_luma / 100.0, chroma: s.nr_chroma / 100.0, radius: s.nr_radius, mode: s.nr_mode, blend: s.nr_blend / 100.0, alpha: false }
    } else {
        nr::Spatial { luma: 0.45 * k, chroma: 0.45 * k, radius: 1, mode: 1, blend: 1.0, alpha: false }
    };
    if frame.luma > 0.0 || frame.chroma > 0.0 {
        t = nr::spatial(c, &t, &frame)?
    }
    Ok(t)
}
/// Midtone detail, blur, sharpen, mist (in this order).
/// How far the work of a node looks around a pixel, in pixels of a frame `h` high (`k`: of those of the timeline).
pub(crate) fn reach(s: &Spatial, k: f32, h: u32) -> f32 {
    let h = h as f32;
    let blur = 1.5 * s.blur * k * s.blur_rgb.iter().fold(0.0f32, |a, b| a.max(*b));
    let sharp = if s.sharpen > 0.0 { 3.0 * s.sharpen_radius * k } else { 0.0 };
    // (the widest of the halos of mist, at half the size; the second of the guided filters of local contrast)
    let mist = if s.mist > 0.0 { 0.33 * h } else { 0.0 };
    let mid = if s.mid_detail != 0.0 { 0.06 * h } else { 0.0 };
    let nr = if s.spatial_nr() { 4.0 * s.nr_radius.max(1) as f32 * k } else { 0.0 };
    // (what the network sees of a place, and the slow changes around it)
    let net = if s.nr_net > 0.0 { 96.0 } else { 0.0 };
    16.0 + blur.max(sharp).max(mist).max(mid).max(nr).max(net)
}
pub(crate) fn detail(c: &mut Ctx, s: &Spatial, input: &Tex, weights: Option<&Tex>) -> Result<Tex> {
    let mut t = if weights.is_some() { premultiply(c, input, weights)? } else { input.clone() };
    if s.mid_detail != 0.0 {
        t = local_contrast(c, &t, s.mid_detail / 100.0)?
    }
    if s.blur > 0.0 {
        t = blur_rgb(c, &t, s.blur * c.k * 0.5, s.blur_rgb, weights.is_some())?
    }
    if s.sharpen > 0.0 && s.sharpen_rgb != [0.0; 3] {
        let how = Sharpen {
            amount: s.sharpen / 100.0,
            sigma: s.sharpen_radius * c.k,
            coring: s.sharpen_coring / 100.0,
            edges: 0.0,
            luma: true,
            alpha: weights.is_some(),
            rgb: s.sharpen_rgb,
        };
        t = sharpen(c, &t, &how)?
    }
    if s.mist > 0.0 && s.mist_rgb != [0.0; 3] {
        t = mist(c, &t, s.mist / 100.0, s.mist_rgb, weights.is_some())?
    }
    if weights.is_some() {
        t = unpremultiply(c, &t, weights)?
    }
    Ok(t)
}
/// Every channel with its own share of the radius, and its own coverage: what is blurred further takes in more of what is transparent.
fn blur_rgb(c: &mut Ctx, t: &Tex, sigma: f32, rgb: [f32; 3], alpha: bool) -> Result<Tex> {
    if rgb[0] == rgb[1] && rgb[1] == rgb[2] {
        let s = sigma * rgb[0];
        return if s > 0.0 { blur::gaussian(c, t, s, s) } else { Ok(t.clone()) };
    }
    let mut each: Vec<Tex> = vec![];
    for (i, k) in rgb.iter().enumerate() {
        each.push(match rgb[..i].iter().position(|x| x == k) {
            Some(same) => each[same].clone(),
            None if *k > 0.0 => blur::gaussian(c, t, sigma * k, sigma * k)?,
            None => t.clone(),
        })
    }
    c.pass(&M, "sp_channels").modes(&[0, alpha as i32]).ins(&[&each[0], &each[1], &each[2]]).like(t)
}
pub(crate) struct Sharpen {
    pub amount: f32,
    /// Output px.
    pub sigma: f32,
    /// Detail below this many code values is left alone.
    pub coring: f32,
    /// Contrast of an edge that is sharpened; less is left alone. 0: everything is.
    pub edges: f32,
    /// Brightness only (colour edges keep their saturation) or per channel.
    pub luma: bool,
    /// The picture is premultiplied by a meaningful alpha (otherwise w is a key and ignored).
    pub alpha: bool,
    /// Share of the detail that red, green and blue get.
    pub rgb: [f32; 3],
}
/// Unsharp mask with coring and halo limiting: overshoot beyond the local range is compressed.
pub(crate) fn sharpen(c: &mut Ctx, t: &Tex, s: &Sharpen) -> Result<Tex> {
    let modes = [s.luma as i32, s.alpha as i32];
    // local means are taken over what is visible: (Y·a, a) or premultiplied colour
    let src = c.pass(&M, "sp_detail").modes(&modes).ins(&[t]);
    let src = if s.luma { src.at(t.width(), t.height(), Fmt::RG16Float)? } else { src.like(t)? };
    let sigma = s.sigma.max(0.15);
    let low = blur::gaussian(c, &src, sigma, sigma)?;
    // what an edge of the picture has in the softened one: its steepness there times this is its contrast (a camera's own softness of 0.7 px)
    let width = (2.0 * std::f32::consts::PI * (sigma * sigma + 0.5)).sqrt();
    c.pass(&M, "sp_sharpen")
        .modes(&modes)
        .ins(&[t, &src, &low])
        .u(&[[s.amount, s.coring, 0.35, s.edges], [s.rgb[0], s.rgb[1], s.rgb[2], width]])
        .out(t)
}
/// Edge-aware local contrast around mid scales (self-guided filter on reduced luma).
pub(crate) fn local_contrast(c: &mut Ctx, t: &Tex, amount: f32) -> Result<Tex> {
    let (w, h) = (t.width(), t.height());
    let y = c.pass(&M, "sp_luma").ins(&[t]).at(w, h, fmt::R16F)?;
    let a = guided(c, &y, h as f32 * 0.005, 0.035)?;
    let b = guided(c, &y, h as f32 * 0.018, 0.06)?;
    let k = if amount >= 0.0 { amount * 1.6 } else { amount * 0.85 };
    c.pass(&M, "sp_local").ins(&[t, &y, &a, &b]).u(&[[k, 0.0, 0.0, 0.0]]).like(t)
}
/// Edge-preserving base layer of a luma picture. `sigma` px, `eps` in code values.
pub(crate) fn guided(c: &mut Ctx, y: &Tex, sigma: f32, eps: f32) -> Result<Tex> {
    // moments at a reduced size chosen so that the window stays a few pixels wide
    let k = ((sigma / 2.5).max(1.0).log2().floor() as u32).min(4);
    let mut l = y.clone();
    for _ in 0..k {
        l = blur::down2(c, &l)?
    }
    let s = sigma / (1u32 << k) as f32;
    let m = c.pass(&M, "sp_moments").ins(&[&l]).at(l.width(), l.height(), Fmt::RG16Float)?;
    let m = blur::gaussian(c, &m, s, s)?;
    let ab = c.pass(&M, "sp_guided_ab").ins(&[&m]).u(&[[eps * eps, 0.0, 0.0, 0.0]]).like(&m)?;
    let ab = blur::gaussian(c, &ab, s * 0.7, s * 0.7)?;
    let u = [[1.0 / (1u32 << k) as f32, 0.0, 0.0, 0.0]];
    c.pass(&M, "sp_guided").ins(&[y, &ab]).u(&u).at(y.width(), y.height(), fmt::R16F)
}
/// Diffusion filter: a share of the light is scattered into a wide halo (linear light, energy preserving).
pub(crate) fn mist(c: &mut Ctx, t: &Tex, amount: f32, rgb: [f32; 3], alpha: bool) -> Result<Tex> {
    let half =
        c.pass(&M, "sp_lin_half").modes(&[0, alpha as i32]).ins(&[t]).at(t.width().div_ceil(2), t.height().div_ceil(2), fmt::RGBA16F)?;
    let h = half.height() as f32;
    let halo = blur::multi_gaussian(c, &half, &[(h * 0.0025, 0.30), (h * 0.007, 0.30), (h * 0.02, 0.24), (h * 0.055, 0.16)])?;
    c.pass(&M, "sp_mist")
        .modes(&[0, alpha as i32])
        .ins(&[t, &halo])
        .u(&[[amount * 0.5, 0.5, 0.0, 0.0], [rgb[0], rgb[1], rgb[2], 0.0]])
        .like(t)
}
/// What is done to the key of a qualifier, in this order. Lengths in timeline pixels.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct Finesse {
    pub denoise: f32,
    /// Clean black and clean white: what lies up to and from there on is all out and all in.
    pub black: f32,
    pub white: f32,
    /// + grows, - shrinks.
    pub grow: f32,
    pub blur: f32,
    pub inout: f32,
    /// Levels of the finished key.
    pub clip: [f32; 2],
}
impl Finesse {
    pub fn of(n: &pn_model::Node, t: Time) -> Finesse {
        use pn_model::schemas::{self, np};
        let s = schemas::node();
        let (c, l) = (n.params.get(s, np::QUAL_CLEAN, t), n.params.get(s, np::QUAL_CLIP, t));
        Finesse { denoise: c[0], black: c[1], white: c[2], grow: n.params.f(s, np::QUAL_GROW, t), blur: c[3], inout: n.params.f(s, np::QUAL_INOUT, t), clip: [l[0], l[1]] }
    }
    /// Of an outline; None: nothing is to be done.
    pub fn of_outline(p: &pn_model::ParamSet, t: Time) -> Option<Finesse> {
        use pn_model::schemas::{self, wp};
        let s = schemas::window();
        let (c, l) = (p.get(s, wp::MATTE_CLEAN, t), p.get(s, wp::MATTE_CLIP, t));
        let f = Finesse { denoise: c[0], black: c[1], white: c[2], grow: p.f(s, wp::MATTE_GROW, t), blur: c[3], inout: p.f(s, wp::MATTE_INOUT, t), clip: [l[0], l[1]] };
        (f.spatial() || f.black > 0.0 || f.white < 1.0).then_some(f)
    }
    /// It looks beyond the pixel, or comes after something that does (clean black and white alone are done with the qualifier).
    pub fn spatial(&self) -> bool {
        self.denoise > 0.0 || self.blur > 0.0 || self.grow != 0.0 || self.inout != 0.0 || self.clipped()
    }
    fn clipped(&self) -> bool {
        self.clip[0] > 0.0 || self.clip[1] < 1.0
    }
}
pub(crate) fn matte(c: &mut Ctx, input: &Tex, m: &Finesse) -> Result<Tex> {
    let Finesse { denoise, black, white, grow, blur, inout, clip } = *m;
    let mut t = pick(c, input)?;
    if denoise > 0.0 {
        let d = (denoise / 100.0).min(1.0);
        for i in 0..2 {
            let u = [[(d * 6.0).min(1.0), (1.0 + i as f32) * c.k.max(0.5), 0.0, 0.0]];
            t = c.pass(&M, "sp_matte_median").ins(&[&t]).u(&u).like(&t)?
        }
        let sigma = d * 6.0 * c.k;
        t = blur::gaussian(c, &t, sigma, sigma)?;
        t = c.pass(&M, "sp_matte_sharpen").ins(&[&t]).u(&[[1.0 + d * 1.5, 0.0, 0.0, 0.0]]).like(&t)?;
    }
    t = c.pass(&M, "sp_matte_levels").ins(&[&t]).u(&[[black, white.max(black + 1e-3), 0.0, 0.0]]).like(&t)?;
    if grow != 0.0 {
        t = super::key::grow(c, &t, grow)?
    }
    if blur > 0.0 {
        let sigma = blur * c.k * 0.5;
        t = blur::gaussian(c, &t, sigma, sigma)?
    }
    if inout != 0.0 {
        t = c.pass(&M, "sp_matte_inout").ins(&[&t]).u(&[[inout, 0.0, 0.0, 0.0]]).like(&t)?
    }
    if m.clipped() {
        t = super::key::levels(c, &t, clip[0], clip[1])?
    }
    Ok(t)
}
pub(crate) fn key_blur(c: &mut Ctx, input: &Tex, radius: f32) -> Result<Tex> {
    let t = pick(c, input)?;
    let sigma = radius * c.k * 0.5;
    blur::gaussian(c, &t, sigma, sigma)
}
/// Matte channel of a node image as a single-channel picture.
fn pick(c: &mut Ctx, t: &Tex) -> Result<Tex> {
    let channel = if t.format() == fmt::R16F { 0.0f32 } else { 1.0 };
    c.pass(&M, "sp_matte_pick").ins(&[t]).u(&[[channel, 0.0, 0.0, 0.0]]).at(t.width(), t.height(), fmt::R16F)
}
/// A picture where its sizing takes it, with what it covers of the frame in its alpha; or a key, which is not there outside.
pub(crate) fn sized(c: &mut Ctx, x: &crate::sizing::Sizing, t: &Tex, weights: Option<&Tex>, key: bool) -> Result<Tex> {
    let (w, h) = (t.width() as f64, t.height() as f64);
    let (fw, fh) = (c.env.plan.seq.width.max(1) as f64, c.env.plan.seq.height.max(1) as f64);
    // (far away: nothing of it is seen)
    let m = x.back(fw, fh).unwrap_or(Mat3([0., 0., -9., 0., 0., -9., 0., 0., 1.]));
    let m = Mat3::diag(w, h, 1.0).mul(&m).mul(&Mat3::diag(1.0 / w, 1.0 / h, 1.0));
    if key {
        return distort::projective(c, t, &[m], blur::Edge::Transparent, false);
    }
    let pre = premultiply(c, t, weights)?;
    let o = distort::projective(c, &pre, &[m], blur::Edge::Transparent, false)?;
    unpremultiply(c, &o, None)
}
