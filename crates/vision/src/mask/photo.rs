//! Masks of photographs: there is one picture of each, so that more can be looked at than in a frame of film.
use super::Mask;
use super::segment::{covered, witnesses};
use crate::apple::{self, Instances, Level, PersonSegmenter};
use crate::frames::Picture;
use crate::geom::Box2;
use pn_base::*;

/// People that are looked for by themselves.
const MOST: usize = 24;
/// A part of a picture as a mask of the whole of it.
fn into(p: &Picture, at: &Box2, part: &Picture, m: &Mask) -> Mask {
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
fn centre(b: &Box2) -> [f32; 2] {
    [b.x + b.w * 0.5, b.y + b.h * 0.5]
}
/// Everybody in a photo, one by one. The system tells four people apart at a time: whoever a detector sees and no mask covers is looked for in a part of the picture
/// around them.
pub(super) fn each(p: &Picture) -> Result<Vec<Mask>> {
    let masks = |p: &Picture| -> Result<Vec<Mask>> { Ok(apple::instance_masks(p, Instances::Person)?.iter().map(|m| Mask::of(m, p.w, p.h)).filter(|m| m.area() > 2e-5).collect()) };
    let faces: Vec<Box2> = apple::faces(p, false, false)?.iter().map(|f| f.bounds).collect();
    let boxes = witnesses(p)?;
    let mut out: Vec<Mask> = masks(p)?.into_iter().filter(|m| boxes.iter().any(|b| covered(m, b) > 0.3)).collect();
    // faces first: they say best where one person is
    let around = |b: &Box2, face: bool, k: f32| {
        let (c, w, h) = (centre(b), b.w, b.h);
        // a head has shoulders to both sides and a body below it
        let (l, t, r, d) = if face { (w * 2.6 * k, h * 1.6, w * 2.6 * k, h * 6.5 * k) } else { (w * 0.75, h * 0.6, w * 0.75, h * 0.75) };
        let (x0, y0, x1, y1) = ((c[0] - l).max(0.0), (c[1] - t).max(0.0), (c[0] + r).min(1.0), (c[1] + d).min(1.0));
        Box2::new(x0, y0, x1 - x0, y1 - y0)
    };
    let todo = faces.iter().map(|b| (b, true)).chain(boxes.iter().map(|b| (b, false))).take(MOST * 2);
    for (b, face) in todo {
        if out.len() >= MOST || out.iter().any(|m| m.at(centre(b)) > 0.5 || covered(m, b) > 0.35) {
            continue;
        }
        // (in a crowd there are more than four in a part of it as well: then nearer)
        for k in if face { &[1.0, 0.6, 0.38][..] } else { &[1.0] } {
            let area = around(b, face, *k);
            if area.w * (p.w as f32) < 48.0 || area.h * (p.h as f32) < 48.0 {
                break;
            }
            let part = p.crop(&area);
            let q = centre(b);
            let at = [(q[0] - area.x) / area.w, (q[1] - area.y) / area.h];
            let found = masks(&part)?;
            let Some(m) = super::pick(&found, at).and_then(|k| found.get(k)) else { continue };
            let mut m = into(p, &area, &part, m);
            // whom another mask has already is not here as well
            for o in &out {
                m.v.iter_mut().zip(&o.v).for_each(|(a, b)| *a = a.saturating_sub(*b))
            }
            if m.at(q) > 0.5 {
                out.push(m);
                break;
            }
        }
    }
    Ok(out)
}
/// Everybody together: each of them, with the finer edges (hair) of the network that sees people as one, and nothing that it sees where nobody is.
pub(super) fn everybody(p: &Picture) -> Result<Vec<Mask>> {
    let each = each(p)?;
    let mut all = Mask::empty(p.w, p.h);
    for m in &each {
        all.v.iter_mut().zip(&m.v).for_each(|(a, b)| *a = (*a).max(*b))
    }
    if each.is_empty() {
        return Ok(vec![]);
    }
    // where somebody is, and a little around it
    let n = (p.w.max(p.h) / 96).max(1);
    let (w, h) = (p.w.div_ceil(n), p.h.div_ceil(n));
    let mut near = Mask::empty(w, h);
    for (i, v) in all.v.iter().enumerate().filter(|v| *v.1 > 100) {
        let (x, y) = (i as u32 % p.w / n, i as u32 / p.w / n);
        for j in y.saturating_sub(1)..=(y + 1).min(h - 1) {
            for k in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                let c = &mut near.v[(j * w + k) as usize];
                *c = (*c).max(*v)
            }
        }
    }
    let fine = Mask::of(&PersonSegmenter::new(Level::Accurate).next(p)?, p.w, p.h);
    for (i, (a, b)) in all.v.iter_mut().zip(&fine.v).enumerate() {
        if b > a {
            let (x, y) = (i as u32 % p.w / n, i as u32 / p.w / n);
            if near.v[(y * w + x) as usize] > 0 {
                *a = *b
            }
        }
    }
    Ok(vec![all])
}
/// The sky, without those who stand in front of it.
pub(super) fn sky(p: &Picture) -> Result<Mask> {
    let mut m = crate::sky::photo(p);
    if m.area() > 0.0 {
        for o in apple::instance_masks(p, Instances::Person)?.iter().map(|o| Mask::of(o, p.w, p.h)) {
            m.v.iter_mut().zip(&o.v).for_each(|(a, b)| *a = a.saturating_sub(*b))
        }
    }
    Ok(m)
}
