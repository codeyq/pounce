//! Masks of photographs: there is one picture of each, so that more can be looked at than in a frame of film.
use super::Mask;
use crate::apple::{self, Instances};
use crate::frames::Picture;
use crate::geom::Box2;
use pn_base::*;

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
/// The sky, without those who stand in front of it.
pub(super) fn sky(p: &Picture) -> Result<Mask> {
    // what is said of a part is said of it small
    let k = (p.w.max(p.h) / 1280).max(1);
    let (w, h) = (p.w / k, p.h / k);
    let small = Picture { w, h, bgra: (0..(w * h) as usize).flat_map(|i| { let (x, y) = (i as u32 % w * k, i as u32 / w * k); mean(p, x, y, k) }).collect() };
    let failed = std::cell::RefCell::new(None);
    let ask = |a: [f32; 4]| {
        let part = small.crop(&Box2::new(a[0], a[1], a[2] - a[0], a[3] - a[1]));
        let said = apple::labels(&part, 0.0).unwrap_or_else(|e| { failed.borrow_mut().get_or_insert(e); vec![] });
        let of = |names: &[&str]| said.iter().find(|x| names.contains(&x.0.as_str())).map_or(0.0, |x| x.1);
        // (of people before a white sky hardly anything is said but that they are people; a house, trees and land behind them say that they are outside)
        let outside = if of(&["interior_room"]) > 0.05 { 0.0 } else { ["outdoor", "structure", "plant", "land"].iter().map(|n| of(&[n])).fold(0.0, f32::max) };
        [of(&["sky"]), of(&["water", "snow"]), of(&["building", "domicile", "roof", "portal", "vehicle", "lamppost", "people", "chimney"]), outside]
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
