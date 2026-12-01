//! The screen keyer. A pixel is `C = a F + (1 - a) B`. B, the screen at that pixel, is the clean plate (given, or estimated from what surely is
//! screen). F is not known, but its colour is one of few: that of the solid foreground around, or neutral. With the brightness of F left open,
//! `C = b B + f F'` lies in the plane of B and the direction of F, and `1 - a = b` needs no more than that plane. The candidate whose plane the
//! pixel lies closest to is right; what lies on none of them is foreground by its hue.
use crate::fx::{Ctx, Module, blur};
use crate::*;

pub(crate) static M: Module = Module::new("comp.keyer", &[include_str!("keyer.metal")]);

#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct KeyU {
    /// Linear screen colour; which channel is the screen's (one hot) in `hot`.
    pub screen: [f32; 4],
    pub hot: [f32; 4],
    pub luma: [f32; 4],
    /// Noise tolerance, density, keep shadows, invert.
    pub a: [f32; 4],
    /// Clip black, clip white, core low, core high.
    pub b: [f32; 4],
    /// Despill, how, keep light, light wrap.
    pub c: [f32; 4],
    /// Replacement of spill (luma 1).
    pub replace: [f32; 4],
    /// Given: plate, core, garbage, background.
    pub has: [f32; 4],
    /// Core shrink px, core softness px, wrap radius px, view.
    pub d: [f32; 4],
    /// Core on, px of a 1080-line frame, blur before the key (standard deviation px), -.
    pub e: [f32; 4],
}
/// What is alike, from a place on.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct Wand {
    /// Frame pixels.
    pub at: [f32; 2],
    pub tolerance: f32,
    pub softness: f32,
    /// Only what hangs together with the place.
    pub connected: bool,
}
/// How like the pixel of the wand every pixel is (R16F); of a picture of the whole frame.
pub(crate) fn wand(c: &mut Ctx, w: &Wand, t: &Tex) -> Result<Tex> {
    let (pw, ph) = (t.width(), t.height());
    let at = [(w.at[0].max(0.0) as u32).min(pw - 1), (w.at[1].max(0.0) as u32).min(ph - 1)];
    let u = [[at[0] as f32, at[1] as f32, w.tolerance, w.softness]];
    let like = c.pass(&M, "ky_like").ins(&[t]).u(&u).at(pw, ph, fmt::R16F)?;
    if !w.connected {
        return Ok(like);
    }
    // every pixel is named by the first one that it hangs together with: names are joined along rows and columns until none is left to join
    let names = c.env.q.buffer((pw * ph * 4) as usize);
    for k in ["ky_names", "ky_join", "ky_name"] {
        c.pass(&M, k).ins(&[&like]).bufs(&[&names]).dispatch(&[], pw as usize, ph as usize)?
    }
    c.pass(&M, "ky_connected").ins(&[&like]).u(&u).bufs(&[&names]).at(pw, ph, fmt::R16F)
}
pub(crate) struct Inputs<'a> {
    pub image: &'a Tex,
    pub plate: Option<&'a Tex>,
    pub core: Option<&'a Tex>,
    pub garbage: Option<&'a Tex>,
    pub background: Option<&'a Tex>,
}
/// Colour of the screen everywhere (quarter size, premultiplied by confidence).
pub(crate) fn plate(c: &mut Ctx, u: &KeyU, t: &Tex, garbage: Option<&Tex>) -> Result<Tex> {
    let (w, h) = (t.width().div_ceil(4), t.height().div_ceil(4));
    let g = garbage.cloned().unwrap_or_else(fx::dummy2);
    let rough = c.pass(&M, "ky_screen").ins(&[t, &g]).params(&[*u]).at(w, h, fmt::RGBA16F)?;
    let rough = fx::filled(c, rough)?;
    let near = blur::gaussian_low(c, &rough, t.height() as f32 * 0.1)?.0;
    let sure = c.pass(&M, "ky_strict").ins(&[t, &near, &g]).params(&[*u]).at(w, h, fmt::RGBA16F)?;
    // noise and grain of the screen are not its colour: a little blur that keeps to what is sure
    let sure = blur::gaussian(c, &sure, 1.2, 1.2)?;
    // light falls off smoothly: the quotient by a wide average is filled, not the colour itself
    let solid = fx::filled(c, sure.clone())?;
    let wide = blur::gaussian_low(c, &solid, t.height() as f32 * 0.06)?.0;
    let flat = c.pass(&M, "ky_quotient").ins(&[&sure, &wide]).like(&sure)?;
    let flat = fx::filled(c, flat)?;
    c.pass(&M, "ky_product").ins(&[&flat, &wide]).like(&sure)
}
/// The plate as a picture of the whole frame.
pub(crate) fn plate_picture(c: &mut Ctx, u: &KeyU, t: &Tex, garbage: Option<&Tex>) -> Result<Tex> {
    let p = plate(c, u, t, garbage)?;
    c.pass(&M, "ky_plate").ins(&[&p]).params(&[*u]).at(t.width(), t.height(), fmt::RGBA16F)
}
pub(crate) fn key(c: &mut Ctx, u: &KeyU, i: &Inputs) -> Result<Tex> {
    let colour = i.image;
    let (w, h) = (colour.width(), colour.height());
    // what the matte is made of; the colour stays as it is
    let seen = if u.e[2] > 0.02 { blur::gaussian(c, colour, u.e[2], u.e[2])? } else { colour.clone() };
    let t = &seen;
    let mut u = *u;
    u.has = [i.plate.is_some(), i.core.is_some(), i.garbage.is_some(), i.background.is_some()].map(|x| x as u8 as f32);
    let none = fx::dummy2();
    let p = match i.plate {
        // a given plate may have holes: they are filled like the estimated one
        Some(p) => p.clone(),
        None => plate(c, &u, t, i.garbage)?,
    };
    let raw = c.pass(&M, "ky_raw").ins(&[t, &p]).params(&[u]).at(w, h, fmt::RGBA16F)?;
    let (qw, qh) = (w.div_ceil(4), h.div_ceil(4));
    let fore = c.pass(&M, "ky_fore").ins(&[t, &raw]).params(&[u]).at(qw, qh, fmt::RGBA16F)?;
    let wide = blur::gaussian_low(c, &fore, h as f32 * 0.03)?.0;
    let near = fx::filled(c, fore)?;
    // shadows are wide: what is left of the darkening where everything thin has been taken away
    let dark = c.pass(&M, "ky_dark").ins(&[&raw]).at(qw, qh, fmt::R16F)?;
    let r = (h as f32 / 1080.0 * 3.0).max(1.0);
    let opened = erode(c, &dark, r)?;
    let opened = dilate(c, &opened, r * 1.5)?;
    let shadow = blur::gaussian(c, &opened, 1.5, 1.5)?;
    let g = i.garbage.unwrap_or(&none);
    let soft = c.pass(&M, "ky_solve").ins(&[t, &p, &raw, &near, &wide, &shadow, g]).params(&[u]).at(w, h, Fmt::RG16Float)?;
    let mut core = none.clone();
    if u.e[0] > 0.5 {
        let x = c.pass(&M, "ky_core").ins(&[&soft]).params(&[u]).at(w, h, fmt::R16F)?;
        let x = if u.d[0] > 0.05 { grow(c, &x, -u.d[0])? } else { x };
        core = if u.d[1] > 0.05 { blur::gaussian(c, &x, u.d[1] * 0.5, u.d[1] * 0.5)? } else { x }
    }
    let wraps = u.c[3] > 0.0 && i.background.is_some();
    let (edge, back) = match i.background.filter(|_| wraps) {
        Some(b) => {
            let s = u.d[2] * 0.5;
            (blur::gaussian(c, &soft, s, s)?, blur::gaussian(c, b, s, s)?)
        }
        None => (none.clone(), none.clone()),
    };
    if !wraps {
        u.c[3] = 0.0
    }
    let k = i.core.unwrap_or(&none);
    c.pass(&M, "ky_comp").ins(&[colour, &p, &soft, &core, &edge, &back, k, g]).params(&[u]).at(w, h, fmt::RGBA16F)
}
fn erode(c: &mut Ctx, t: &Tex, r: f32) -> Result<Tex> {
    grow(c, t, -r)
}
fn dilate(c: &mut Ctx, t: &Tex, r: f32) -> Result<Tex> {
    grow(c, t, r)
}
/// Moves every edge outward (> 0) or inward by exactly so many pixels: the largest (smallest) value within a disc. Parts of a pixel are a mix of
/// the two whole radii.
pub(crate) fn grow(c: &mut Ctx, t: &Tex, r: f32) -> Result<Tex> {
    let radius = r.abs();
    if radius < 0.02 {
        return Ok(t.clone());
    }
    let sign = r.signum();
    if radius > 100.0 {
        // far moves need no more than half of the pixels
        let low = blur::down2(c, t)?;
        let x = grow(c, &low, r * 0.5)?;
        return c.pass(&M, "ky_up").ins(&[&x]).like(t);
    }
    // rows: the largest of 1, 2, 4, ... neighbours to the right
    let top = radius.ceil() as u32;
    let levels = 32 - (2 * top + 1).leading_zeros();
    let mut rows = vec![t.clone()];
    for k in 1..levels.min(9) {
        let s = &rows[rows.len() - 1];
        rows.push(c.pass(&M, "ky_row").ins(&[s]).u(&[[(1u32 << (k - 1)) as f32, sign, 0.0, 0.0]]).like(s)?)
    }
    let n = rows.len() as i32;
    rows.resize(9, rows[rows.len() - 1].clone());
    let ins: Vec<&Tex> = rows.iter().collect();
    c.pass(&M, "ky_disc").modes(&[n]).ins(&ins).u(&[[radius, sign, 0.0, 0.0]]).like(t)
}
