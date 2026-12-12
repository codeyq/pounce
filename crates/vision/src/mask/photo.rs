//! Masks of photographs: there is one picture of each, so that more can be looked at than in a frame of film.
use super::Mask;
use crate::apple::{self, Instances};
use crate::frames::Picture;
use crate::geom::Box2;
use crate::sky::scene::WORDS;
use pn_base::*;
use rayon::prelude::*;

/// A part of a picture as a mask of the whole of it.
pub(super) fn into(p: &Picture, at: &Box2, part: &Picture, m: &Mask) -> Mask {
    let mut out = Mask::empty(p.w, p.h);
    let (x0, y0) = ((at.x * p.w as f32).floor() as i64, (at.y * p.h as f32).floor() as i64);
    for y in 0..part.h as i64 {
        for x in 0..part.w as i64 {
            let (u, v) = (x0 + x, y0 + y);
            if u >= 0 && v >= 0 && u < p.w as i64 && v < p.h as i64 {
                out.v[(v * p.w as i64 + u) as usize] = m.v[(y * part.w as i64 + x) as usize]
            }
        }
    }
    out
}
/// Everybody in a photo, one by one.
pub(super) fn each(p: &Picture) -> Result<Vec<Mask>> {
    Ok(super::figure::each(p)?.into_iter().map(|x| x.1).collect())
}
/// Everybody together.
pub(super) fn everybody(p: &Picture) -> Result<Vec<Mask>> {
    let mut all: Option<Mask> = None;
    for m in each(p)? {
        match &mut all {
            Some(a) => a.v.iter_mut().zip(&m.v).for_each(|(a, b)| *a = (*a).max(*b)),
            None => all = Some(m),
        }
    }
    Ok(all.into_iter().collect())
}
/// The sky, without those who stand in front of it. `raw`: of camera RAW, which is dark as long as it is not developed.
pub fn sky(p: &Picture, raw: bool) -> Result<Mask> {
    let light = if raw { crate::sky::photo::lit(p) } else { None };
    let p = light.as_ref().unwrap_or(p);
    let small = less(p);
    let failed = std::cell::RefCell::new(None);
    let ask = |a: [f32; 4]| {
        let part = small.crop(&Box2::new(a[0], a[1], a[2] - a[0], a[3] - a[1]));
        let said = apple::labels(&part, 0.0).unwrap_or_else(|e| { failed.borrow_mut().get_or_insert(e); vec![] });
        WORDS.map(|names| said.iter().find(|x| names.contains(&x.0.as_str())).map_or(0.0, |x| x.1))
    };
    let mut m = crate::sky::photo::mask(p, &ask);
    if let Some(e) = failed.into_inner() {
        return Err(e);
    }
    if m.area() > 0.0 {
        for o in apple::instance_masks(p, Instances::Person)?.iter().map(|o| Mask::of(o, p.w, p.h)) {
            m.v.iter_mut().zip(&o.v).for_each(|(a, b)| *a = a.saturating_sub(*b))
        }
    }
    Ok(m)
}
/// The sky of a frame of film, which may have black bars.
pub fn film_sky(p: &Picture, raw: bool) -> Result<Mask> {
    let Some(b) = inside_bars(p) else { return Ok(with_footage(p, sky(p, raw)?)) };
    let part = p.crop(&b);
    let m = with_footage(&part, sky(&part, raw)?);
    Ok(into(p, &b, &part, &m))
}
/// How much of a piece of the sky as footage has it has to be that of the photo, and how little of what the photo has may be it.
const SHARED: f32 = 0.5;
const NONE_OF_IT: f32 = 0.1;
/// The sky of a photo, with what was made for footage (`sky::mask`): that one keeps clouds that are darker than the sky and the light below them down to the land, and
/// finds no sky in the sand below a ridge; but it takes faces and rooms for sky. So it only counts where the photo has a sky: a piece of its sky of which the photo has
/// half is taken whole, and a piece of that of the photo that does not reach the upper edge and of which it has nearly nothing is none.
fn with_footage(p: &Picture, photo: Mask) -> Mask {
    if photo.area() <= 0.0 {
        return photo;
    }
    let film = crate::sky::mask(p);
    let (w, h) = (p.w as usize, p.h as usize);
    let mut out = photo.clone();
    for v in crate::sky::photo::pieces(w, h, |i| film.v[i] > 127) {
        if v.iter().filter(|i| photo.v[**i] > 127).count() as f32 >= SHARED * v.len() as f32 {
            v.iter().for_each(|i| out.v[*i] = out.v[*i].max(film.v[*i]))
        }
    }
    for v in crate::sky::photo::pieces(w, h, |i| photo.v[i] > 127) {
        let said = v.iter().map(|i| film.v[*i] as f32).sum::<f32>() / 255.0 / v.len() as f32;
        if said < NONE_OF_IT && v.iter().all(|i| *i >= w) {
            v.iter().for_each(|i| out.v[*i] = film.v[*i])
        }
    }
    out
}
/// What lies between black bars, of a picture that has some.
pub fn inside_bars(p: &Picture) -> Option<Box2> {
    let (w, h) = (p.w as usize, p.h as usize);
    let black = |x: usize, y: usize| p.bgra[(y * w + x) * 4..][..3].iter().all(|v| *v < 18);
    let row = |y: &usize| (0..w).step_by((w / 97).max(1)).all(|x| black(x, *y));
    let column = |x: &usize| (0..h).step_by((h / 61).max(1)).all(|y| black(*x, y));
    let (top, bottom) = ((0..h / 3).take_while(row).count(), (2 * h / 3..h).rev().take_while(row).count());
    let (left, right) = ((0..w / 3).take_while(column).count(), (2 * w / 3..w).rev().take_while(column).count());
    // (a night has no bars: they are on both sides, and end somewhere)
    let both = |a: usize, b: usize, n: usize| a > 2 && b > 2 && a < n / 3 && b < n / 3 && a.abs_diff(b) * 8 < n;
    let (tall, wide) = (both(top, bottom, h), both(left, right, w));
    if !tall && !wide {
        return None;
    }
    let (y0, y1) = if tall { (top + 1, h - bottom - 1) } else { (0, h) };
    let (x0, x1) = if wide { (left + 1, w - right - 1) } else { (0, w) };
    Some(Box2::new(x0 as f32 / w as f32, y0 as f32 / h as f32, (x1 - x0) as f32 / w as f32, (y1 - y0) as f32 / h as f32))
}
/// What is said of a part is said of it small.
fn less(p: &Picture) -> Picture {
    let k = (p.w.max(p.h) / 1280).max(1);
    let (w, h) = (p.w / k, p.h / k);
    Picture { w, h, bgra: (0..(w * h) as usize).flat_map(|i| { let (x, y) = (i as u32 % w * k, i as u32 / w * k); mean(p, x, y, k) }).collect() }
}
/// Parts of a landscape (kinds of `land`), without those who stand in front of it.
pub fn land(p: &Picture, raw: bool, kinds: &[usize]) -> Result<Mask> {
    use crate::land;
    let light = if raw { crate::sky::photo::lit(p) } else { None };
    let lit = light.as_ref().unwrap_or(p);
    let small = less(lit);
    let s = crate::sky::look::small(lit);
    let find = || -> Result<_> {
        let ask = |a: [f32; 4]| -> Result<land::Said> {
            let said = apple::labels(&small.crop(&Box2::new(a[0], a[1], a[2] - a[0], a[3] - a[1])), 0.0)?;
            Ok(land::WORDS.map(|names| said.iter().find(|x| names.contains(&x.0.as_str())).map_or(0.0, |x| x.1)))
        };
        let said = land::parts(s.w, s.h).into_par_iter().map(ask).collect::<Result<Vec<_>>>()?;
        Ok((land::coarse(lit, &s, &said), land::told(&s, &said, kinds)))
    };
    let (found, sky) = rayon::join(find, || sky(p, raw));
    let ((all, told), sky, n) = (found?, sky?, s.w * s.h);
    // (where the sky ends is found more exactly by itself: up to there it is whatever else it may be)
    let sky = Some(sky).filter(|m| m.area() > 0.0);
    let q: Vec<f32> = (0..n)
        .map(|i| {
            let v: f32 = kinds.iter().map(|k| all[*k][i]).sum();
            if sky.is_some() { v / (1.0 - all[land::SKY][i]).max(0.05) } else { v }
        })
        .collect();
    let mut m = land::fine(lit, &s, &q, &told);
    if m.area() > 0.0 {
        let people = apple::instance_masks(lit, Instances::Person)?.iter().map(|o| Mask::of(o, p.w, p.h)).collect::<Vec<_>>();
        for o in sky.iter().chain(&people) {
            m.v.iter_mut().zip(&o.v).for_each(|(a, b)| *a = (*a).min(255 - *b))
        }
    }
    Ok(m)
}
fn mean(p: &Picture, x: u32, y: u32, k: u32) -> [u8; 4] {
    let mut s = [0u32; 4];
    for j in 0..k {
        for i in 0..k {
            let q = ((y + j) * p.w + x + i) as usize * 4;
            (0..4).for_each(|c| s[c] += p.bgra[q + c] as u32)
        }
    }
    s.map(|v| (v / (k * k)) as u8)
}
