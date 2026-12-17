//! From pictures to mask tracks: segmentation per frame, instances followed through the clip.
use super::finish::{Edges, Plate, finished_up};
use super::{Mask, MaskTrack, Subject};
use crate::apple::{self, Instances, Level, PersonSegmenter};
use crate::frames::*;
use crate::geom::Box2;
use pn_base::*;
use pn_media::VideoSource;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

#[derive(Copy, Clone, Debug)]
pub struct SegmentOptions {
    pub subject: Subject,
    /// Longest side of the mask.
    pub size: u32,
    /// 0 = every frame on its own, 1 = strongest temporal smoothing.
    pub steady: f32,
    /// Follow the edges of the picture.
    pub refine: bool,
    /// Of a photo, parts of faces: of whoever is at this place alone.
    pub at: Option<[f32; 2]>,
}
impl Default for SegmentOptions {
    fn default() -> Self {
        SegmentOptions { subject: Subject::People, size: 960, steady: 0.7, refine: true, at: None }
    }
}

/// Assigns the instances of each frame to running numbers by overlap with where they were.
#[derive(Default)]
pub struct Follower {
    last: Vec<Seen>,
    next: u32,
}
struct Seen {
    id: u32,
    mask: Mask,
    /// Where it has anything (`extent`).
    ext: Extent,
    /// Normalized center and its motion per frame.
    at: [f32; 2],
    v: [f32; 2],
    missing: u32,
}
/// The first row and column where a mask has anything, and those after the last. None: it has nothing.
type Extent = Option<[i64; 4]>;
fn extent(m: &Mask) -> Extent {
    let w = m.w.max(1) as usize;
    let (mut e, mut any) = ([i64::MAX, i64::MAX, 0, 0], false);
    for (y, row) in m.v.chunks(w).enumerate() {
        // (most rows have nothing: that is seen of many places at once)
        if row.iter().fold(0, |a, v| a | v) == 0 {
            continue;
        }
        let Some(a) = row.iter().position(|v| *v > 0) else { continue };
        let b = row.iter().rposition(|v| *v > 0).unwrap_or(a);
        e = [e[0].min(a as i64), e[1].min(y as i64), e[2].max(b as i64 + 1), y as i64 + 1];
        any = true
    }
    any.then_some(e)
}
/// The box of what either of two has (`b` moved by `d`), within a picture of `w` x `h`: [x0, y0, x1, y1]. None: neither has anything.
fn either(a: Extent, b: Extent, d: [i64; 2], w: i64, h: i64) -> Option<[i64; 4]> {
    let b = b.map(|b| [b[0] + d[0], b[1] + d[1], b[2] + d[0], b[3] + d[1]]);
    let e = match (a, b) {
        (Some(a), Some(b)) => [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])],
        (Some(e), None) | (None, Some(e)) => e,
        (None, None) => return None,
    };
    Some([e[0].clamp(0, w), e[1].clamp(0, h), e[2].clamp(0, w), e[3].clamp(0, h)])
}
/// `moved_iou` of the places where either has anything (`extent`): outside of them both are nothing, and add nothing to the sums.
fn moved_iou_in(a: &Mask, ea: Extent, b: &Mask, eb: Extent, d: [f32; 2]) -> f32 {
    if (a.w, a.h) != (b.w, b.h) {
        return moved_iou(a, b, d);
    }
    let (dx, dy) = ((d[0] * a.w as f32).round() as i64, (d[1] * a.h as f32).round() as i64);
    let (w, h) = (a.w as i64, a.h as i64);
    let (mut i, mut u) = (0u64, 0u64);
    // (every other row and column from 0, as `moved_iou` looks at them)
    let Some([x0, y0, x1, y1]) = either(eb, ea, [dx, dy], w, h) else { return 0.0 };
    for y in (y0 & !1..y1).step_by(2) {
        let row = &b.v[(y * b.w as i64) as usize..];
        let sy = y - dy;
        if sy < 0 || sy >= h {
            u += (x0 & !1..x1).step_by(2).map(|x| row[x as usize] as u64).sum::<u64>();
            continue;
        }
        let from = &a.v[(sy * w) as usize..][..w as usize];
        // (the places where `a` has some too, from an even one on; beside them it is nothing. The sums of a row fit into 32 bits)
        let x0 = x0 & !1;
        let a0 = ((x0.max(dx) + 1) & !1).min(x1).max(x0);
        let a1 = ((x1.min(w + dx) + 1) & !1).min(x1).max(a0);
        let alone = |v: &[u8]| v.iter().step_by(2).map(|v| *v as u32).sum::<u32>();
        u += (alone(&row[x0 as usize..a0 as usize]) + alone(&row[a1 as usize..x1.max(a1) as usize])) as u64;
        if a1 > a0 {
            let p = &row[a0 as usize..a1 as usize];
            let q = &from[(a0 - dx) as usize..((a1 - dx) as usize).min(w as usize)];
            let (p2, q2) = (p.as_chunks::<2>().0, q.as_chunks::<2>().0);
            let n = p2.len().min(q2.len());
            i += p2[..n].iter().zip(&q2[..n]).map(|(p, q)| p[0].min(q[0]) as u32).sum::<u32>() as u64;
            u += p2[..n].iter().zip(&q2[..n]).map(|(p, q)| p[0].max(q[0]) as u32).sum::<u32>() as u64;
            for (p, q) in p[2 * n..].iter().zip(&q[2 * n..]).step_by(2) {
                i += *p.min(q) as u64;
                u += *p.max(q) as u64
            }
        }
    }
    if u == 0 { 0.0 } else { i as f32 / u as f32 }
}
/// `Mask::iou` of the places where either has anything.
fn iou_in(a: &Mask, ea: Extent, b: &Mask, eb: Extent) -> f32 {
    if (a.w, a.h) != (b.w, b.h) {
        return 0.0;
    }
    let (mut i, mut u) = (0u64, 0u64);
    if let Some([x0, y0, x1, y1]) = either(ea, eb, [0, 0], a.w as i64, a.h as i64) {
        let w = a.w as usize;
        for y in y0 as usize..y1 as usize {
            let (p, q) = (&a.v[y * w + x0 as usize..y * w + x1 as usize], &b.v[y * w + x0 as usize..y * w + x1 as usize]);
            i += p.iter().zip(q).map(|(p, q)| *p.min(q) as u32).sum::<u32>() as u64;
            u += p.iter().zip(q).map(|(p, q)| *p.max(q) as u32).sum::<u32>() as u64
        }
    }
    if u == 0 { 1.0 } else { i as f32 / u as f32 }
}
pub(super) fn centroid(m: &Mask) -> [f32; 2] {
    // (whole numbers, which a float holds exactly: in any order the same)
    let (mut s, mut x, mut y) = (0u64, 0u64, 0u64);
    for (j, row) in m.v.chunks(m.w.max(1) as usize).enumerate() {
        let n = row.iter().map(|v| *v as u32).sum::<u32>() as u64;
        if n == 0 {
            continue;
        }
        s += n;
        x += row.iter().zip(0u32..).map(|(v, i)| (*v as u32 * i) as u64).sum::<u64>();
        y += n * j as u64
    }
    let [s, x, y] = [s, x, y].map(|v| v as f64);
    if s == 0.0 { [0.5, 0.5] } else { [((x / s + 0.5) / m.w as f64) as f32, ((y / s + 0.5) / m.h as f64) as f32] }
}
fn moved_iou(a: &Mask, b: &Mask, d: [f32; 2]) -> f32 {
    let (dx, dy) = ((d[0] * a.w as f32).round() as i64, (d[1] * a.h as f32).round() as i64);
    let (w, h) = (a.w as i64, a.h as i64);
    let (mut i, mut u) = (0u64, 0u64);
    for y in (0..h).step_by(2) {
        let row = &b.v[(y * b.w as i64) as usize..];
        let sy = y - dy;
        if sy < 0 || sy >= h {
            // (nothing of `a` lies here: what `b` has is all of the union)
            u += (0..w).step_by(2).map(|x| row[x as usize] as u64).sum::<u64>();
            continue;
        }
        let from = &a.v[(sy * w) as usize..][..w as usize];
        // (sums of whole numbers: in any order the same)
        for x in (0..w).step_by(2) {
            let p = row[x as usize];
            let sx = x - dx;
            let q = if sx < 0 || sx >= w { 0 } else { from[sx as usize] };
            i += p.min(q) as u64;
            u += p.max(q) as u64;
        }
    }
    if u == 0 { 0.0 } else { i as f32 / u as f32 }
}
impl Follower {
    /// Number of each mask; the same number means the same thing as in earlier frames.
    pub fn assign(&mut self, masks: &[Mask]) -> Vec<u32> {
        let mut pairs: Vec<(f32, usize, usize)> = vec![];
        // (each mask's middle once; a pair whose middles are too far apart is none, whatever its overlap)
        let middles: Vec<[f32; 2]> = masks.iter().map(centroid).collect();
        let exts: Vec<Extent> = masks.iter().map(extent).collect();
        for (i, s) in self.last.iter().enumerate() {
            for (j, m) in masks.iter().enumerate() {
                let k = (s.missing + 1) as f32;
                let d = middles[j];
                let far = (d[0] - s.at[0] - s.v[0] * k).hypot(d[1] - s.at[1] - s.v[1] * k);
                if far.is_nan() || far >= 0.25 {
                    continue;
                }
                // where it would be if it went on moving, or simply stayed; the actual displacement settles large motions
                let o = moved_iou_in(&s.mask, s.ext, m, exts[j], [s.v[0] * k, s.v[1] * k])
                    .max(iou_in(&s.mask, s.ext, m, exts[j]))
                    .max(moved_iou_in(&s.mask, s.ext, m, exts[j], [d[0] - s.at[0], d[1] - s.at[1]]) * 0.8);
                if o > 0.25 {
                    pairs.push((o - far, i, j));
                }
            }
        }
        pairs.sort_by(|a, b| b.0.total_cmp(&a.0).then((a.1, a.2).cmp(&(b.1, b.2))));
        let (mut owner, mut used) = (vec![None; masks.len()], vec![false; self.last.len()]);
        for (_, i, j) in pairs {
            if owner[j].is_none() && !used[i] {
                (owner[j], used[i]) = (Some(i), true);
            }
        }
        let mut ids = vec![];
        for (j, m) in masks.iter().enumerate() {
            let at = middles[j];
            match owner[j] {
                Some(i) => {
                    let s = &mut self.last[i];
                    let k = (s.missing + 1) as f32;
                    s.v = [0.5 * s.v[0] + 0.5 * (at[0] - s.at[0]) / k, 0.5 * s.v[1] + 0.5 * (at[1] - s.at[1]) / k];
                    (s.at, s.mask, s.ext, s.missing) = (at, m.clone(), exts[j], 0);
                    ids.push(s.id);
                }
                None => {
                    self.next += 1;
                    self.last.push(Seen { id: self.next, mask: m.clone(), ext: exts[j], at, v: [0.0; 2], missing: 0 });
                    ids.push(self.next);
                }
            }
        }
        for (i, u) in used.iter().enumerate() {
            if !u {
                self.last[i].missing += 1;
            }
        }
        self.last.retain(|s| s.missing <= 12);
        ids
    }
    /// What the system takes for one thing in a frame and saw as several in the frame before (two flowers that it sees together now and then) stays several:
    /// each place of it goes to the one of those that it is nearest to within it.
    pub fn kept_apart(&self, masks: Vec<Mask>) -> Vec<Mask> {
        let mut out = vec![];
        // (how much of each is sure, once; and of what is both, only where both have anything)
        let own: Vec<u64> = self.last.iter().map(|s| if s.missing == 0 { s.mask.v.iter().map(|v| (*v > 127) as u32).sum::<u32>() as u64 } else { 0 }).collect();
        for m in masks {
            let e = extent(&m);
            let inside = |s: &Seen| -> u64 {
                let (Some(a), Some(b)) = (s.ext, e) else { return 0 };
                let [x0, y0, x1, y1] = [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])].map(|v| v as usize);
                let w = m.w as usize;
                (y0..y1.max(y0)).map(|y| s.mask.v[y * w + x0..y * w + x1.max(x0)].iter().zip(&m.v[y * w + x0..y * w + x1.max(x0)]).map(|(v, w)| (*v.min(w) > 127) as u32).sum::<u32>() as u64).sum()
            };
            // (those that it holds most of)
            let held: Vec<&Mask> = self.last.iter().zip(&own).filter(|(s, _)| s.missing == 0 && (s.mask.w, s.mask.h) == (m.w, m.h)).filter(|(s, own)| **own > 0 && inside(s) * 2 >= **own).map(|(s, _)| &s.mask).collect();
            if held.len() < 2 {
                out.push(m);
                continue;
            }
            let (w, h) = (m.w as usize, m.h as usize);
            let mut of = vec![u32::MAX; w * h];
            let mut q: VecDeque<usize> = VecDeque::new();
            let [x0, y0, x1, y1] = e.unwrap_or_default().map(|v| v as usize);
            for (k, x) in held.iter().enumerate() {
                for i in (y0..y1).flat_map(|y| y * w + x0..y * w + x1) {
                    if m.v[i] > 127 && x.v[i] > 127 && of[i] == u32::MAX {
                        of[i] = k as u32;
                        q.push_back(i)
                    }
                }
            }
            while let Some(i) = q.pop_front() {
                let (x, y) = (i % w, i / w);
                for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
                    if nx < w && ny < h && m.v[ny * w + nx] > 0 && of[ny * w + nx] == u32::MAX {
                        of[ny * w + nx] = of[i];
                        q.push_back(ny * w + nx)
                    }
                }
            }
            for k in 0..held.len() as u32 {
                out.push(Mask { w: m.w, h: m.h, v: m.v.iter().zip(&of).map(|(v, o)| if *o == k { *v } else { 0 }).collect() })
            }
        }
        out
    }
}
/// The instance under a normalized point, the smallest one when several overlap.
pub fn pick(masks: &[Mask], p: [f32; 2]) -> Option<usize> {
    (0..masks.len()).filter(|i| masks[*i].at(p) > 0.5).min_by(|a, b| masks[*a].area().total_cmp(&masks[*b].area()))
}
/// How near a place has to be to a thing, of the size of the thing, for a press there to be on it where nothing else stands out.
const NEAR: f32 = 0.12;
/// Of things none of which is at a place, the one that is nearest to it, if it is near (the glass of a windscreen shows what is behind it, and neither network
/// has it; a press just beside an edge). None: none is.
pub(super) fn near(masks: &[Mask], p: [f32; 2]) -> Option<usize> {
    let off = |m: &Mask| -> Option<f32> {
        let (w, h) = (m.w as usize, m.h as usize);
        let step = (w.max(h) / 512).max(1);
        let q = [p[0] * w as f32, p[1] * h as f32];
        let (mut d, mut lo, mut hi) = (f32::MAX, [f32::MAX; 2], [f32::MIN; 2]);
        for y in (0..h).step_by(step) {
            for x in (0..w).step_by(step).filter(|x| m.v[y * w + x] >= 128) {
                d = d.min((x as f32 + 0.5 - q[0]).hypot(y as f32 + 0.5 - q[1]));
                (lo, hi) = ([lo[0].min(x as f32), lo[1].min(y as f32)], [hi[0].max(x as f32), hi[1].max(y as f32)]);
            }
        }
        (d <= NEAR * (hi[0] - lo[0]).max(hi[1] - lo[1])).then_some(d / w.max(h) as f32)
    };
    (0..masks.len()).filter(|i| masks[*i].at(p) <= 0.5).filter_map(|i| Some((i, off(&masks[i])?))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)
}

/// What stands at a place (0..1) of a frame: a person, or a thing in front of the background (also one that somebody holds: `held`). None: only background.
/// `view` must be a display view.
pub fn subject_at(src: &Arc<dyn VideoSource>, frame: i64, view: View, size: u32, p: [f32; 2]) -> Result<Option<Subject>> {
    let pic = grab(src, frame, &Want::picture(size.max(320), view))?.picture.context("no picture")?;
    let masks = |k: Instances| -> Result<Vec<Mask>> {
        Ok(apple::instance_masks(&pic, k)?.iter().map(|m| Mask::from_raw(m, pic.w, pic.h)).filter(|m| m.area() > 2e-4).collect())
    };
    let people = masks(Instances::Person)?;
    if let Some(m) = pick(&people, p).and_then(|k| people.get(k)) {
        let (faces, boxes) = witnessed(&pic)?;
        let seen: Vec<Box2> = boxes.into_iter().filter(|b| covered(m, b) > 0.3).collect();
        if !seen.is_empty() {
            // (unless it is something that they hold, or that they are on and that the network gives with them)
            let with: Vec<Mask> = masks(Instances::Foreground)?.into_iter().filter(|f| f.at(p) > 0.5).collect();
            let mut detected = super::held::Detected::new(faces);
            if ridden(&pic, m, &with, &seen, &mut detected, p)?.is_some() || super::held::at(&pic, m, &super::held::with(m, &with), &seen, p, &mut detected)?.is_some() {
                return Ok(Some(Subject::Objects));
            }
            return Ok(Some(Subject::EachPerson));
        }
    }
    let things = masks(Instances::Foreground)?;
    if pick(&things, p).is_some() {
        return Ok(Some(Subject::Objects));
    }
    // (one that stands out from what is around it, though not in the whole frame; else one that is near: the glass of a windscreen)
    Ok((super::pressed::stands_out(&pic, p)? || near(&things, p).is_some()).then_some(Subject::Objects))
}
/// Of the things that stand out, people are things of their own: somebody whom a detector sees too is taken out of the thing that they are in (a rider out
/// of the horse, the one who holds a dog out of the dog), and is a thing of its own. Where the network of people gives them with much of the thing beyond
/// where the detectors see them (a rider with the neck and the legs of the horse), only what is theirs is (`held::own`): else the thing falls in two.
/// `asked`: the masks of people of the picture where they were asked for at the same time as those of things (`segment`); else they are asked for here.
fn without_people(p: &Picture, things: Vec<Mask>, asked: Option<Result<Vec<apple::RawMask>>>, before: bool) -> Result<Found> {
    let found = |masks: Vec<Mask>| Ok(Found { masks, given: false, before, hangs: None });
    if things.is_empty() {
        return found(things);
    }
    let people = match asked {
        Some(r) => r?,
        None => apple::instance_masks(p, Instances::Person)?,
    };
    let people: Vec<Mask> = people.iter().map(|m| Mask::from_raw(m, p.w, p.h)).filter(|m| m.area() > 2e-4).collect();
    if !people.iter().any(|m| things.iter().any(|t| within(m, t))) {
        return found(things);
    }
    let (faces, boxes) = witnessed(p)?;
    let people: Vec<Mask> = people.into_iter().filter(|m| boxes.iter().any(|b| covered(m, b) > 0.3)).collect();
    // (what the detectors of faces, bodies and hands see, for all whom `held::own` looks at)
    parted(p, Sight { things, people, boxes, detected: super::held::Detected::new(faces) }, before)
}
/// What the networks and the detectors see in a picture: the things, the people whom a detector sees too, where those see them, and what else they say.
struct Sight {
    things: Vec<Mask>,
    people: Vec<Mask>,
    boxes: Vec<Box2>,
    detected: super::held::Detected,
}
/// The people of a picture taken out of the things that they are in (`without_people`).
fn parted(p: &Picture, mut all: Sight, before: bool) -> Result<Found> {
    let sum = |a: &Mask| a.v.iter().map(|v| *v as u64).sum::<u64>();
    all.detected.hangs = false;
    let Sight { things, people, boxes, detected } = &mut all;
    let (w, h) = (p.w as usize, p.h as usize);
    let (mut out, mut given) = (vec![], false);
    for t in things.iter() {
        let inside: Vec<&Mask> = people.iter().filter(|m| within(m, t)).collect();
        if inside.is_empty() {
            out.push(t.clone());
            continue;
        }
        // (of them, what is theirs, where the network of people gives them with much of the thing beyond where the detectors see them: a rider with the
        // neck and the legs of the horse)
        let mut own = vec![];
        for m in inside {
            let seen: Vec<Box2> = boxes.iter().filter(|b| covered(m, b) > 0.3).copied().collect();
            let theirs = super::held::own(p, m, t, &seen, detected, false, before)?;
            given |= theirs.as_ref().is_some_and(|x| x.1);
            let theirs = theirs.map(|x| x.0);
            own.push(theirs.unwrap_or_else(|| m.clone()))
        }
        let inside: Vec<&Mask> = own.iter().collect();
        // where they are, and a little round it: what of the thing follows the edge of a person is the person's
        let mut near = vec![false; w * h];
        inside.iter().for_each(|m| near.iter_mut().zip(&m.v).for_each(|(n, v)| *n |= *v >= 128));
        widen(&mut near, w, super::one::rim(p.w, p.h));
        let rest = Mask { w: t.w, h: t.h, v: t.v.iter().zip(&near).map(|(v, n)| if *n { 0 } else { *v }).collect() };
        for m in inside {
            out.push(Mask { w: t.w, h: t.h, v: t.v.iter().zip(&m.v).map(|(a, b)| *a.min(b)).collect() })
        }
        if sum(&rest) * 20 > sum(t) {
            out.push(rest)
        }
    }
    let hangs = detected.hangs;
    Ok(Found { masks: out, given, before, hangs: hangs.then_some(all) })
}
/// Whether a press (0..1) on somebody as the network of people gives them (`m`) is on a thing that it gives with them, not on them: on the neck or the body of
/// the horse that they ride. `with`: what stands out at the press; `seen`: where the detectors see them. None: it is on them, or
/// nothing tells; true: the lines of their body say that they cannot be there; false: only that it lies far from their face or their trunk.
pub(super) fn ridden(p: &Picture, m: &Mask, with: &[Mask], seen: &[Box2], detected: &mut super::held::Detected, at: [f32; 2]) -> Result<Option<bool>> {
    let Some(t) = with.iter().find(|t| within(m, t)) else { return Ok(None) };
    let own = super::held::own(p, m, t, seen, detected, true, false)?;
    // (what is just beside them is theirs, as `without_people` has it: it is of no thing there)
    Ok(own.filter(|own| !beside(&own.0, at, super::one::rim(p.w, p.h))).map(|own| own.1))
}
/// Whether a mask has a place within `r` pixels of one (0..1).
fn beside(m: &Mask, at: [f32; 2], r: usize) -> bool {
    let (w, h) = (m.w as usize, m.h as usize);
    let (x, y) = (((at[0] * w as f32) as usize).min(w.saturating_sub(1)), ((at[1] * h as f32) as usize).min(h.saturating_sub(1)));
    (y.saturating_sub(r)..(y + r + 1).min(h)).any(|v| m.v[v * w + x.saturating_sub(r)..v * w + (x + r + 1).min(w)].iter().any(|v| *v >= 128))
}
/// Of somebody as the network of people gives them (`m`, a mask of the picture), what is theirs, where it gives them with a thing that they are on. `before`:
/// it did so in the frame that was pressed on (then less is enough in this one, `held::own`). None: they are as they are.
pub(super) fn theirs(p: &Picture, m: &Mask, before: bool) -> Result<Option<Mask>> {
    let (faces, boxes) = witnessed(p)?;
    let seen: Vec<Box2> = boxes.into_iter().filter(|b| covered(m, b) > 0.3).collect();
    if seen.is_empty() {
        return Ok(None);
    }
    let things: Vec<Mask> = apple::instance_masks(p, Instances::Foreground)?.iter().map(|t| Mask::from_raw(t, p.w, p.h)).collect();
    let Some(t) = things.iter().find(|t| within(m, t)) else { return Ok(None) };
    Ok(super::held::own(p, m, t, &seen, &mut super::held::Detected::new(faces), true, before)?.map(|x| x.0))
}
/// The things of a frame as they were found without the others.
struct Found<L = Sight> {
    masks: Vec<Mask>,
    /// The lines of somebody's body say that they are given with the thing that they are on.
    given: bool,
    /// What it was told of the frame before (that it was so there: then less is enough in this one, `held::own`); and where what was found hangs on that, what
    /// it was found in.
    before: bool,
    hangs: Option<L>,
}
/// The things of a frame when it is known whether it was so in the frame before (`given`, afterwards whether it is in this one): what was found, where it was told that or
/// does not hang on it, else what is found when it is looked for again in what the networks and the detectors saw. So neither how many frames are looked at at once nor what was known when one was begun
/// changes anything: the things of every frame are those that one frame after the other would have.
fn settled<L>(given: &mut bool, mut found: Found<L>, again: impl FnOnce(L, bool) -> Result<Found<L>>) -> Result<Vec<Mask>> {
    if found.before != *given && let Some(all) = found.hangs.take() {
        found = again(all, *given)?
    }
    *given = found.given;
    Ok(found.masks)
}
/// A frame whose things are looked for now.
type Looking = (i64, Arc<Picture>, std::thread::JoinHandle<Result<Found>>);
/// The frames of a film whose sky is looked for, from where they were read to where each look at the sky is held against the ones around it (`hold`).
#[derive(Default)]
struct Skies {
    /// Number, picture, what was found (of a frame that was looked at), and whether another shot begins with it.
    wait: VecDeque<(i64, Picture, Option<Mask>, bool)>,
    /// The last look of this shot, as it was settled, and its number.
    before: Option<super::hold::Settled>,
    last: Option<i64>,
    /// The same, as it is when nothing was looked at before `LEAD` frames before the next piece: it takes the place of the other one look before that piece, whose first frame goes by that look too. So a film looked at
    /// in one has the bytes of its pieces, which do not know what was before.
    young: Option<super::hold::Settled>,
    /// A look at this shot found its sky only without the grain of the picture: grain is of a recording, not of a frame, so it is taken out in all of them.
    grain: bool,
}
/// So many frames before a piece its sky is looked for already: so many looks that all that was said before them is forgotten, and the one that its first frame goes by.
pub(super) const LEAD: i64 = SKY * (super::hold::FORGETS as i64 + 1);
impl Skies {
    /// A look held against the ones around it, as it goes on from `before`.
    fn settled(before: Option<&super::hold::Settled>, this: &super::hold::Look, after: &[&super::hold::Look]) -> Result<super::hold::Settled> {
        let (m, so_far) = super::hold::held(before, this, after)?;
        Ok(super::hold::Settled { look: super::hold::Look { p: this.p.clone(), m }, so_far })
    }
    /// The look `index` of this shot, settled.
    fn settle(&mut self, index: i64, this: &super::hold::Look, after: &[&super::hold::Look]) -> Result<Mask> {
        if let Some(last) = self.last.replace(index) {
            if (index + SKY) / super::PIECE > (last + SKY) / super::PIECE && let Some(y) = self.young.take() {
                self.before = Some(y)
            }
            if self.young.is_some() || (index + LEAD) / super::PIECE > (last + LEAD) / super::PIECE {
                self.young = Some(Skies::settled(self.young.as_ref(), this, after)?)
            }
        }
        let now = Skies::settled(self.before.as_ref(), this, after)?;
        let m = now.look.m.clone();
        self.before = Some(now);
        Ok(m)
    }
    /// The picture that was read last goes on in this one: what is unlike it place by place is the same view, moved (a camera held in a hand over dark things before a light sky). That one waits still: a look waits for those after it.
    fn goes_on(&self, p: &Picture) -> Result<bool> {
        Ok(match self.wait.back() { Some(x) => super::hold::goes_on(&x.1, p)? > SAME_VIEW, None => false })
    }
    fn look(&mut self, p: &Picture, raw: bool, cut: bool) -> Result<Mask> {
        let (m, grain) = super::photo::film_sky_of(p, raw, self.grain && !cut)?;
        if grain && m.area() > 0.0 && (cut || !self.grain) {
            // (those of the shot that wait for it are looked at once more so)
            if !cut {
                let from = self.wait.iter().rposition(|x| x.3).unwrap_or(0);
                for x in self.wait.iter_mut().skip(from).filter(|x| x.2.is_some()) {
                    x.2 = Some(super::photo::film_sky_of(&x.1, raw, true)?.0)
                }
            }
            self.grain = true
        } else if cut {
            self.grain = false
        }
        Ok(m)
    }
    fn push(&mut self, index: i64, p: Picture, found: Option<Mask>, cut: bool) {
        self.wait.push_back((index, p, found, cut))
    }
    /// The next frame with its mask (none where nobody looked), when all that has a say in it is there. `end`: no more frames come.
    fn next(&mut self, end: bool) -> Result<Option<(i64, Picture, Vec<Mask>)>> {
        let Some(first) = self.wait.front() else { return Ok(None) };
        if first.2.is_some() {
            let shot = self.wait.iter().skip(1).take_while(|x| !x.3);
            let over = self.wait.iter().skip(1).any(|x| x.3);
            if !end && !over && shot.filter(|x| x.2.is_some()).count() < super::hold::AFTER {
                return Ok(None);
            }
        }
        let Some((index, p, found, cut)) = self.wait.pop_front() else { return Ok(None) };
        if cut {
            (self.before, self.young, self.last) = (None, None, None)
        }
        let Some(m) = found else { return Ok(Some((index, p, vec![]))) };
        let this = super::hold::Look { p, m };
        // (the pictures of the looks after it are lent for this)
        let mut after: Vec<(usize, super::hold::Look)> = vec![];
        for (k, x) in self.wait.iter_mut().enumerate().take_while(|x| !x.1.3) {
            if after.len() < super::hold::AFTER && let Some(m) = &x.2 {
                after.push((k, super::hold::Look { p: std::mem::take(&mut x.1), m: m.clone() }))
            }
        }
        let m = self.settle(index, &this, &after.iter().map(|l| &l.1).collect::<Vec<_>>());
        after.into_iter().for_each(|(k, l)| self.wait[k].1 = l.p);
        Ok(Some((index, this.p, vec![m?])))
    }
}
/// Frames of a film whose things are looked for at once: what is found in one hangs on the one before only by `Found::before` (`settled`), and the networks of
/// the system and the colours of a cut are waited for side by side.
const AT_ONCE: usize = 3;
/// The things of a frame, people as things of their own (`without_people`). `ahead`: something stood out in the frame that was looked at last; the masks
/// of people that are asked for then are asked for at the same time as those of things. What is found is the same either way. `before`: see `Found`.
fn things_of(p: &Picture, ahead: &AtomicBool, before: bool) -> Result<Found> {
    let (things, people) = match ahead.load(Relaxed) {
        true => {
            let (a, b) = rayon::join(|| apple::instance_masks(p, Instances::Foreground), || apple::instance_masks(p, Instances::Person));
            (a?, Some(b))
        }
        false => (apple::instance_masks(p, Instances::Foreground)?, None),
    };
    ahead.store(!things.is_empty(), Relaxed);
    let things = things.iter().map(|m| Mask::from_raw(m, p.w, p.h)).collect();
    without_people(p, things, people, before)
}
/// Places that are on, and those within `r` of one along a row, then within `r` of one of all those along a column.
fn widen(on: &mut [bool], w: usize, r: usize) {
    if on.is_empty() {
        return;
    }
    // (how many places ago one was on, there and back)
    let far = r + 1;
    for row in on.chunks_mut(w) {
        let was: Vec<bool> = row.to_vec();
        let mut d = far;
        row.iter_mut().zip(&was).for_each(|(o, v)| { d = if *v { 0 } else { (d + 1).min(far) }; *o |= d <= r });
        d = far;
        row.iter_mut().zip(&was).rev().for_each(|(o, v)| { d = if *v { 0 } else { (d + 1).min(far) }; *o |= d <= r })
    }
    let (was, far) = (on.to_vec(), far as u32);
    let mut step = |row: &mut [bool], was: &[bool], d: &mut [u32]| row.iter_mut().zip(was).zip(d).for_each(|((o, v), d)| { *d = if *v { 0 } else { (*d + 1).min(far) }; *o |= *d < far });
    let mut d = vec![far; w];
    on.chunks_mut(w).zip(was.chunks(w)).for_each(|(row, was)| step(row, was, &mut d));
    d.fill(far);
    on.chunks_mut(w).zip(was.chunks(w)).rev().for_each(|(row, was)| step(row, was, &mut d))
}
/// Where so much of somebody as the network of people has them lies beyond their reach as the detectors see them (`beyond`), it has them with something else.
pub(super) const BEYOND: f32 = 1.0 / 3.0;
/// How much of a mask of somebody lies beyond the boxes where detectors see them, each widened by a tenth of its size on every side (as `held` has their reach).
pub(super) fn beyond(m: &Mask, seen: &[Box2]) -> f32 {
    let (w, h) = (m.w as usize, m.h as usize);
    // (the columns and rows of each box once)
    let round = super::held::ROUND;
    let within = |n: usize, at: f32, size: f32| -> Vec<bool> { (0..n).map(|i| { let q = (i as f32 + 0.5) / n as f32; q >= at - size * round && q <= at + size * (1.0 + round) }).collect() };
    let boxes: Vec<(Vec<bool>, Vec<bool>)> = seen.iter().map(|b| (within(w, b.x, b.w), within(h, b.y, b.h))).collect();
    let (mut all, mut out, mut near) = (0usize, 0usize, vec![false; w]);
    for (y, row) in m.v.chunks(w.max(1)).enumerate() {
        near.fill(false);
        boxes.iter().filter(|b| b.1[y]).for_each(|b| near.iter_mut().zip(&b.0).for_each(|(n, b)| *n |= *b));
        row.iter().zip(&near).for_each(|(v, n)| { all += (*v >= 128) as usize; out += (*v >= 128 && !n) as usize })
    }
    out as f32 / all.max(1) as f32
}
/// Somebody (a mask of people) who is in a thing, not beside it: half of them at least.
fn within(m: &Mask, t: &Mask) -> bool {
    (m.w, m.h) == (t.w, t.h) && m.v.iter().zip(&t.v).map(|(a, b)| *a.min(b) as u64).sum::<u64>() * 2 >= m.v.iter().map(|v| *v as u64).sum::<u64>()
}
/// Share of a box that a mask covers.
pub(crate) fn covered(m: &Mask, b: &Box2) -> f32 {
    let b = b.clamped();
    let mut s = 0.0;
    for j in 0..12 {
        for i in 0..12 {
            s += m.at([b.x + b.w * (i as f32 + 0.5) / 12.0, b.y + b.h * (j as f32 + 0.5) / 12.0]);
        }
    }
    s / 144.0
}
/// Places where an independent detector sees somebody.
pub(crate) fn witnesses(p: &Picture) -> Result<Vec<Box2>> {
    Ok(witnessed(p)?.1)
}
/// `witnesses`, and the faces that it found.
pub(super) fn witnessed(p: &Picture) -> Result<(Vec<apple::Face>, Vec<Box2>)> {
    // (the three detectors at once: each answers what it answers alone, and they are put together in the same order)
    let (faces, (upper, whole)) = rayon::join(|| apple::faces(p, false, false), || rayon::join(|| apple::people(p, true), || apple::people(p, false)));
    let faces = faces?;
    let mut v: Vec<Box2> = faces.iter().map(|f| f.bounds).collect();
    v.extend(upper?.iter().map(|b| b.0));
    v.extend(whole?.iter().map(|b| b.0));
    Ok((faces, v))
}
/// The part of somebody that the network of everybody has to see.
const SEEN: f64 = 0.25;
/// Frames between two checks of person masks against the face and body detectors.
const WITNESS: i64 = 5;
/// Neighbours used on either side.
pub(super) const REACH: i64 = 2;
/// The sky is looked for in every so many frames, and goes along with the picture between them: what knows it takes as long as ten frames of film may.
pub(super) const SKY: i64 = 4;
/// Frames that are so much unlike (on average, of 255) are of two shots: some of their pixels, and the parts of the picture in the large (a camera that moves over leaves or windows changes every pixel of
/// them from frame to frame, and no part of the picture much).
const CUT: f32 = 24.0;
const LARGE: f32 = 10.0;
/// Where so much of a picture is in the one before it, wherever it went there, no other shot begins. (130 photographs as a camera moves over them by up to 24 pixels of 640: 0.84 at least; 645 pairs of two of them: 0.77 at most, 0.46
/// in all but two of a hundred.)
const SAME_VIEW: f32 = 0.8;
/// What a picture is like: some of its pixels, and the mean colours of 16 by 9 parts of it.
#[derive(Default)]
struct Like {
    spots: Vec<u8>,
    parts: Vec<u8>,
}
impl Like {
    fn of(p: &Picture) -> Like {
        let (w, h) = (p.w as usize, p.h as usize);
        let spots = (0..64 * 36).flat_map(|i| { let o = ((i / 64 * 2 + 1) * h / 72 * w + (i % 64 * 2 + 1) * w / 128) * 4; [p.bgra[o], p.bgra[o + 1], p.bgra[o + 2]] }).collect();
        let mut sum = vec![[0u32; 4]; 16 * 9];
        for y in (0..h).step_by(2) {
            let row = y * 9 / h * 16;
            for x in (0..w).step_by(2) {
                let (o, s) = ((y * w + x) * 4, &mut sum[row + x * 16 / w]);
                (0..3).for_each(|k| s[k] += p.bgra[o + k] as u32);
                s[3] += 1
            }
        }
        Like { spots, parts: sum.iter().flat_map(|s| [0, 1, 2].map(|k| (s[k] / s[3].max(1)) as u8)).collect() }
    }
    /// Whether another shot begins with this one after `was`.
    fn is_cut(&self, was: &Like) -> bool {
        let off = |a: &[u8], b: &[u8]| if a.len() != b.len() { f32::MAX } else { a.iter().zip(b).map(|(x, y)| x.abs_diff(*y) as f32).sum::<f32>() / a.len().max(1) as f32 };
        off(&self.spots, &was.spots) > CUT && off(&self.parts, &was.parts) > LARGE
    }
}
struct Entry {
    index: i64,
    plate: Plate,
    /// Instance number and raw mask.
    raw: Vec<(u32, Mask)>,
    /// Each raw mask on the GPU, put there when it is first finished with (`finish::up`).
    up: Vec<std::sync::OnceLock<pn_gpu::Tex>>,
}
impl Entry {
    fn new(index: i64, plate: Plate, raw: Vec<(u32, Mask)>) -> Entry {
        Entry { index, plate, up: raw.iter().map(|_| std::sync::OnceLock::new()).collect(), raw }
    }
    /// The raw mask of an instance on the GPU, and its size, if it has one.
    fn up(&self, id: u32) -> Option<(&pn_gpu::Tex, (u32, u32))> {
        let k = self.raw.iter().position(|r| r.0 == id)?;
        let m = &self.raw[k].1;
        Some((self.up[k].get_or_init(|| super::finish::up(m)), (m.w, m.h)))
    }
}
/// The masks of the entry at `k` of the window, finished with its neighbours within `reach`: of every instance that it or they have.
fn finished_at(window: &[Arc<Entry>], k: usize, reach: i64, steady: f32, edges: Edges) -> Result<Vec<(u32, Mask)>> {
    // (what the system makes of the masks that go to the GPU is let go here, also on a thread of its own)
    pn_gpu::autorelease(|| finishing(window, k, reach, steady, edges))
}
fn finishing(window: &[Arc<Entry>], k: usize, reach: i64, steady: f32, edges: Edges) -> Result<Vec<(u32, Mask)>> {
    let e = &window[k];
    let mut ids: Vec<u32> = window.iter().flat_map(|w| w.raw.iter().map(|r| r.0)).collect();
    ids.sort_unstable();
    ids.dedup();
    // (the motion to its neighbours is the same for all of its masks)
    let (mut out, mut flows) = (vec![], super::finish::Flows::new());
    for id in ids {
        let own = e.up(id);
        // a frame on which the subject was missed takes part only through its neighbours
        let mut near: Vec<(i64, &Plate, &pn_gpu::Tex, (u32, u32))> = window
            .iter()
            .filter(|w| w.index != e.index && (w.index - e.index).abs() <= reach)
            .filter_map(|w| { let (t, size) = w.up(id)?; Some((w.index - e.index, &w.plate, t, size)) })
            .collect();
        if own.is_none() && near.len() < 2 {
            continue;
        }
        if own.is_none() {
            near.sort_by_key(|x| x.0.abs());
        }
        // (as large as its own mask, or as the nearest neighbour's where it has none)
        let size = match own {
            Some(o) => o.1,
            None => near[0].3,
        };
        let near: Vec<(i64, &Plate, &pn_gpu::Tex)> = near.iter().map(|x| (x.0, x.1, x.2)).collect();
        out.push((id, finished_up(&e.plate, own.map(|o| o.0), size, &near, steady, edges, &mut flows)?));
    }
    Ok(out)
}
/// Segments frames `from..=to`; one track per subject, only those that cover a visible area for at least a few frames. `view` must be a display view.
/// The person segmentation networks invent people in empty pictures, so a person counts only when a face or body detector saw one there too.
pub fn segment(
    src: &Arc<dyn VideoSource>,
    media: u64,
    stream: u32,
    from: i64,
    to: i64,
    view: View,
    o: &SegmentOptions,
    ctl: &Ctl,
) -> Result<Vec<MaskTrack>> {
    segment_by(src, media, stream, from, to, view, o, ctl, AT_ONCE)
}
/// `segment`, with so many frames looked at at once where things are looked for (a test says that it gives the same masks however many).
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub fn segment_by(
    src: &Arc<dyn VideoSource>,
    media: u64,
    stream: u32,
    from: i64,
    to: i64,
    view: View,
    o: &SegmentOptions,
    ctl: &Ctl,
    at_once: usize,
) -> Result<Vec<MaskTrack>> {
    ensure!(from <= to, "no frames to segment");
    // a photo is one picture, and looked at longer
    let photo = o.size >= super::PHOTO && src.frame_count() == 1;
    let land = o.subject.of_land();
    let mut seg = (o.subject == Subject::People && !photo).then(|| PersonSegmenter::new(Level::Accurate));
    // (the edges of small parts of a face, and of the sky between leaves, are finer than what looks for edges)
    let looked = photo && matches!(o.subject, Subject::People | Subject::EachPerson);
    let refine = o.refine && (!o.subject.of_face() || o.subject == Subject::Hair && !photo || o.subject == Subject::Clothes) && !(photo && o.subject == Subject::Sky) && land.is_none();
    let edges = match o.subject {
        _ if !refine => Edges::Stay,
        Subject::People | Subject::EachPerson | Subject::Objects => Edges::Gently,
        // (the sky as well: laid on the edges of the picture so, it is nearer to the true one along branches and twigs, and on the kit; 
        _ => Edges::Moved,
    };
    let raw = matches!(view, View::Display(s) if s.tf.is_log() || s.tf == pn_color::Transfer::Linear);
    let film_sky = o.subject == Subject::Sky && !photo;
    let reach = if film_sky { SKY } else { REACH };
    // (of the sky: the frame that was looked at last, and what the last one of all was like)
    let (mut looked_at, mut like): (Option<i64>, _) = (None, Like::default());
    let mut skies = Skies::default();
    let mut follow = Follower::default();
    let mut window: VecDeque<Arc<Entry>> = VecDeque::new();
    let mut tracks: Vec<MaskTrack> = vec![];
    let mut dims = (0, 0);
    let mut confirmed: Vec<u32> = vec![];
    let (mut people, mut known) = (Follower::default(), vec![]);
    // (of things: something stood out in the frame that was looked at last; and frames that are looked at now, in their order)
    let ahead = Arc::new(AtomicBool::new(false));
    let mut looking: VecDeque<Looking> = VecDeque::new();
    // (whether somebody was given with the thing that they are on in the frame that was settled last)
    let mut given = false;
    // (what was finished of the frame `index`, into the tracks)
    let put = |tracks: &mut Vec<MaskTrack>, index: i64, done: Vec<(u32, Mask)>, dims: (u32, u32)| {
        let empty = Mask::empty(dims.0, dims.1);
        for (id, m) in done {
            let t = match tracks.iter_mut().find(|t| t.instance == id) {
                Some(t) => t,
                None => {
                    tracks.push(MaskTrack::new(media, stream, o.subject, id, index, dims.0, dims.1));
                    tracks.last_mut().unwrap()
                }
            };
            while t.first + (t.len() as i64) < index {
                t.push(&empty);
            }
            t.push(&m);
        }
    };
    let (steady, done) = (o.steady, |h: std::thread::JoinHandle<Result<Vec<(u32, Mask)>>>| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)));
    let mut k = 0usize;
    // (a frame is finished on a thread of its own while the next one is looked at: the system looks at pictures where the GPU finishes masks)
    let mut pending: Option<(i64, std::thread::JoinHandle<Result<Vec<(u32, Mask)>>>)> = None;
    // (what was found in a frame, in their order: which thing each is, and the frames that can be finished now)
    let mut then = |index: i64, p: &Picture, masks: Vec<Mask>| -> Result<()> {
        dims = (p.w, p.h);
        let least = if o.subject.of_face() { 1e-6 } else if photo { 2e-5 } else { 2e-4 };
        // (that there is no sky is known as well)
        let masks: Vec<Mask> = masks.into_iter().filter(|m| film_sky || m.area() > least).collect();
        let masks = if o.subject == Subject::Objects { follow.kept_apart(masks) } else { masks };
        let ids = if matches!(o.subject, Subject::People | Subject::Sky) || land.is_some() { vec![1; masks.len()] } else { follow.assign(&masks) };
        if looked {
            confirmed = ids.clone()
        }
        if !matches!(o.subject, Subject::Objects | Subject::Sky) && land.is_none() && !looked && !o.subject.of_face() && (index - from) % WITNESS == 0 && ids.iter().any(|i| !confirmed.contains(i)) {
            let boxes = witnesses(p)?;
            confirmed.extend(
                ids.iter()
                    .zip(&masks)
                    .filter(|(i, m)| !confirmed.contains(i) && boxes.iter().any(|b| covered(m, b) > 0.3))
                    .map(|(i, _)| *i)
                    .collect::<Vec<_>>(),
            );
        }
        let e = Arc::new(Entry::new(index, Plate::new(p)?, ids.into_iter().zip(masks).collect()));
        if let Some((i, h)) = pending.take() {
            put(&mut tracks, i, done(h)?, dims)
        }
        window.push_back(e);
        if window.len() as i64 > reach {
            let (w, i): (Vec<Arc<Entry>>, i64) = (window.iter().cloned().collect(), window[k].index);
            pending = Some((i, std::thread::spawn(move || finished_at(&w, k, reach, steady, edges))));
            if k as i64 == reach {
                window.pop_front();
            } else {
                k += 1
            }
        }
        Ok(())
    };
    let found = |h: std::thread::JoinHandle<Result<Found>>| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e));
    // every frame has its mask, also one that only repeats its neighbour
    let read = read_all(src, Order::new(from, to), &Want::picture(o.size.max(320), view), ctl, |f| {
        let p = f.picture.context("no picture")?;
        if o.subject == Subject::Objects && !photo {
            let p = Arc::new(p);
            let (q, ahead_, class) = (p.clone(), ahead.clone(), sys::thread_qos());
            looking.push_back((f.index, p, std::thread::spawn(move || { sys::set_thread_qos(class); things_of(&q, &ahead_, given) })));
            if looking.len() >= at_once && let Some((i, p, h)) = looking.pop_front() {
                let masks = settled(&mut given, found(h)?, |all, before| parted(&p, all, before))?;
                then(i, &p, masks)?
            }
            return Ok(true);
        }
        let masks: Vec<Mask> = match (&mut seg, o.subject) {
            (Some(s), _) => {
                let mut all = Mask::from_raw(&s.next(&p)?, p.w, p.h);
                // what it misses of somebody the network that sees people one by one has: of those whom both see in part, or a detector sees
                let each: Vec<Mask> = apple::instance_masks(&p, Instances::Person)?.iter().map(|m| Mask::from_raw(m, p.w, p.h)).filter(|m| m.area() > 2e-4).collect();
                let ids = people.assign(&each);
                for (id, m) in ids.iter().zip(&each).filter(|x| !known.contains(x.0)).collect::<Vec<_>>() {
                    let (own, both) = m.v.iter().zip(&all.v).fold((0u64, 0u64), |(a, b), (x, y)| (a + *x as u64, b + *x.min(y) as u64));
                    if both as f64 >= SEEN * own as f64 {
                        known.push(*id)
                    }
                }
                if (f.index - from) % WITNESS == 0 && ids.iter().any(|i| !known.contains(i)) {
                    let boxes = witnesses(&p)?;
                    let seen: Vec<u32> = ids.iter().zip(&each).filter(|(i, m)| !known.contains(i) && boxes.iter().any(|b| covered(m, b) > 0.3)).map(|x| *x.0).collect();
                    known.extend(seen)
                }
                for (_, m) in ids.iter().zip(&each).filter(|x| known.contains(x.0)) {
                    all.v.iter_mut().zip(&m.v).for_each(|(a, b)| *a = (*a).max(*b))
                }
                vec![all]
            }
            (None, Subject::People) => super::photo::everybody(&p)?,
            (None, Subject::EachPerson) if photo => super::photo::each(&p)?,
            (None, Subject::EachPerson) => {
                apple::instance_masks(&p, Instances::Person)?.iter().map(|m| Mask::from_raw(m, p.w, p.h)).collect()
            }
            (None, Subject::Sky) if photo => vec![super::photo::sky(&p, raw)?],
            (None, _) if land.is_some() => vec![super::photo::land(&p, raw, land.unwrap_or(&[]))?],
            (None, Subject::Sky) => {
                let now = Like::of(&p);
                let cut = now.is_cut(&like) && !skies.goes_on(&p)?;
                like = now;
                let looks = cut || looked_at.is_none_or(|i| f.index - i >= SKY) || f.index == to;
                let found = if looks {
                    looked_at = Some(f.index);
                    Some(skies.look(&p, raw, cut)?)
                } else {
                    None
                };
                // (a frame goes on when the looks that its own is held against are there)
                skies.push(f.index, p, found, cut);
                while let Some((i, p, m)) = skies.next(false)? {
                    then(i, &p, m)?
                }
                return Ok(true);
            }
            (None, of) if of.of_face() => {
                let all = if matches!(of, Subject::FaceSkin | Subject::Skin | Subject::Hair | Subject::Clothes) { super::hair::find(&p, of, photo)? } else { super::parts::find(&p, of, photo)? };
                match o.at.filter(|_| photo) {
                    Some(q) => super::parts::of_one(&p, all, of, q)?.into_iter().collect(),
                    None => all,
                }
            }
            (None, Subject::Objects) => things_of(&p, &ahead, false)?.masks,
            (None, _) => apple::instance_masks(&p, Instances::Foreground)?.iter().map(|m| Mask::from_raw(m, p.w, p.h)).collect(),
        };
        then(f.index, &p, masks)?;
        Ok(true)
    });
    if read.is_ok() {
        while let Some((i, p, m)) = skies.next(true)? {
            then(i, &p, m)?
        }
    }
    // (also after an error nobody goes on looking)
    for (i, p, h) in looking {
        let masks = found(h);
        if read.is_ok() {
            let masks = settled(&mut given, masks?, |all, before| parted(&p, all, before))?;
            then(i, &p, masks)?
        }
    }
    read?;
    if let Some((i, h)) = pending.take() {
        put(&mut tracks, i, done(h)?, dims)
    }
    let w: Vec<Arc<Entry>> = window.iter().cloned().collect();
    while k < w.len() {
        put(&mut tracks, w[k].index, finished_at(&w, k, reach, steady, edges)?, dims);
        k += 1;
    }
    let total = (to - from + 1) as usize;
    let least = (total / 20).clamp(1, 5);
    tracks.retain(|t| {
        (matches!(o.subject, Subject::Objects | Subject::Sky) || land.is_some() || o.subject.of_face() || confirmed.contains(&t.instance)) && t.frames.iter().filter(|f| !f.is_empty()).count() >= least
    });
    let empty = Mask::empty(dims.0, dims.1);
    for t in &mut tracks {
        while t.first + (t.len() as i64) <= to {
            t.push(&empty);
        }
    }
    Ok(tracks)
}

#[cfg(test)]
mod tests {
    use super::super::tests::disc;
    use super::*;
    /// The things of a film whose frames hang on the one before are those that one frame after the other would have, however many are looked at at once and whatever
    /// was known of the frame before when each was begun: frames that answer otherwise when it was so before (and say so), frames that do not, in any order.
    #[test]
    fn frames_looked_at_at_once_are_those_of_one_after_the_other() {
        let mut r = crate::fit::Rng::new(19);
        for _ in 0..200 {
            let n = 1 + (r.unit() * 12.0) as usize;
            // (of each frame: what is so in it when it was not so before, and when it was)
            let film: Vec<[bool; 2]> = (0..n).map(|_| [r.unit() < 0.3, r.unit() < 0.7]).collect();
            let look = |i: usize, before: bool| {
                let [not, so] = film[i];
                let given = if before { so } else { not };
                Found { masks: vec![Mask { w: 1, h: 1, v: vec![i as u8 * 2 + given as u8] }], given, before, hangs: (not != so).then_some(i) }
            };
            let (mut before, mut want) = (false, vec![]);
            for i in 0..n {
                let f = look(i, before);
                before = f.given;
                want.push(f.masks)
            }
            for _ in 0..4 {
                let (mut given, mut again) = (false, 0);
                let got: Vec<Vec<Mask>> = (0..n).map(|i| settled(&mut given, look(i, r.unit() < 0.5), |j, b| { again += 1; assert_eq!(i, j); Ok(look(j, b)) }).unwrap()).collect();
                assert!(got == want && again <= film.iter().filter(|f| f[0] != f[1]).count(), "{film:?}");
            }
        }
    }
    /// What lies near somebody, and how much of somebody lies beyond where they are seen, are what the code before gave (2026-12-15, kept here), which
    /// looked around every place: reaches from none to wider than the picture, pictures of one row and two columns, boxes within and across its edges.
    #[test]
    fn what_is_near_and_what_is_beyond_are_what_they_were() {
        let mut r = crate::fit::Rng::new(4);
        for (w, h) in [(2usize, 1usize), (2, 40), (40, 1), (64, 33), (200, 150)] {
            for far in [0usize, 1, 3, 7, 60] {
                for full in [0.0, 0.01, 0.2] {
                    let on: Vec<bool> = (0..w * h).map(|_| r.unit() < full).collect();
                    let mut near = on.clone();
                    for (step, n) in [(1usize, w), (w, h)] {
                        let was = near.clone();
                        for i in 0..w * h {
                            let k = if step == 1 { i % w } else { i / w };
                            if !was[i] && (1..=far).any(|d| (k >= d && was[i - d * step]) || (k + d < n && was[i + d * step])) {
                                near[i] = true
                            }
                        }
                    }
                    let mut now = on;
                    widen(&mut now, w, far);
                    assert!(now == near, "{w}x{h}, {far}, {full}");
                }
            }
            let m = Mask { w: w as u32, h: h as u32, v: (0..w * h).map(|_| (r.unit() * 255.9) as u8).collect() };
            for n in 0..4 {
                let seen: Vec<Box2> = (0..n).map(|_| { let q = [r.unit() as f32 * 1.2 - 0.2, r.unit() as f32 * 1.2 - 0.2]; Box2::new(q[0], q[1], r.unit() as f32 * 0.5, r.unit() as f32 * 0.5) }).collect();
                let round = crate::mask::held::ROUND;
                let near = |i: usize| { let q = [((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32]; seen.iter().any(|b| q[0] >= b.x - b.w * round && q[0] <= b.x + b.w * (1.0 + round) && q[1] >= b.y - b.h * round && q[1] <= b.y + b.h * (1.0 + round)) };
                let (all, out) = (0..w * h).filter(|i| m.v[*i] >= 128).fold((0usize, 0usize), |(a, o), i| (a + 1, o + !near(i) as usize));
                assert_eq!(beyond(&m, &seen).to_bits(), (out as f32 / all.max(1) as f32).to_bits(), "{w}x{h}, {n} boxes");
            }
        }
    }
    #[test]
    fn instances_keep_their_numbers() {
        let mut f = Follower::default();
        let at = |i: usize| {
            vec![disc(320, 180, [60.0 + 6.0 * i as f32, 90.0], 25.0, 2.0), disc(320, 180, [250.0 - 5.0 * i as f32, 80.0], 30.0, 2.0)]
        };
        let first = f.assign(&at(0));
        for i in 1..8 {
            let mut m = at(i);
            // the detector lists them in any order
            if i % 2 == 1 {
                m.reverse();
            }
            let mut ids = f.assign(&m);
            if i % 2 == 1 {
                ids.reverse();
            }
            assert_eq!(ids, first, "frame {i}");
        }
        // one disappears for a moment and comes back, something new gets a new number
        assert_eq!(f.assign(&at(8)[..1]), vec![first[0]]);
        assert_eq!(f.assign(&at(9)), first);
        let mut m = at(10);
        m.push(disc(320, 180, [160.0, 30.0], 12.0, 2.0));
        assert_eq!(f.assign(&m)[2], 3);
        assert_eq!(pick(&at(0), [60.0 / 320.0, 0.5]), Some(0));
        assert_eq!(pick(&at(0), [0.02, 0.02]), None);
    }
    /// Pressed just beside a thing where none is (on its glass), the press is on the nearest; far from every thing, on none; on one, `pick` says which.
    #[test]
    fn a_press_beside_a_thing_is_on_it() {
        let (a, b) = (disc(320, 180, [80.0, 90.0], 40.0, 2.0), disc(320, 180, [240.0, 90.0], 25.0, 2.0));
        let both = [a, b];
        assert_eq!(near(&both, [128.0 / 320.0, 0.5]), Some(0), "8 pixels beside a thing 80 wide");
        assert_eq!(near(&both, [269.0 / 320.0, 0.5]), Some(1), "4 pixels beside one 50 wide");
        assert_eq!(near(&both, [160.0 / 320.0, 0.5]), None, "between them, far from both");
        assert_eq!(near(&both, [80.0 / 320.0, 0.5]), None, "on one");
    }
    /// Somebody whom the network of people gives with the neck and the forelegs of the horse that they ride reaches far beyond where the detectors see
    /// them; somebody as they are, and somebody whose arm reaches a little beyond the box, do not.
    #[test]
    fn a_rider_given_with_the_horse_reaches_beyond_where_they_are_seen() {
        let of = |f: &dyn Fn(f32, f32) -> bool| Mask { w: 320, h: 180, v: (0..320 * 180).map(|i| if f((i % 320) as f32 + 0.5, (i / 320) as f32 + 0.5) { 255 } else { 0 }).collect() };
        let rider = |x: f32, y: f32| (100.0..140.0).contains(&x) && (20.0..120.0).contains(&y);
        let seen = [Box2::new(100.0 / 320.0, 20.0 / 180.0, 40.0 / 320.0, 100.0 / 180.0)];
        assert!(beyond(&of(&rider), &seen) < 0.01);
        let arm = of(&|x, y| rider(x, y) || (140.0..152.0).contains(&x) && (50.0..58.0).contains(&y));
        assert!(beyond(&arm, &seen) < BEYOND, "{}", beyond(&arm, &seen));
        let horse = of(&|x, y| rider(x, y) || (140.0..230.0).contains(&x) && (60.0..110.0).contains(&y) || (190.0..205.0).contains(&x) && (110.0..170.0).contains(&y));
        assert!(beyond(&horse, &seen) > BEYOND, "{}", beyond(&horse, &seen));
    }
    /// `kept_apart` as it was before what it looks at was bounded to where the masks are.
    fn kept_apart_before(f: &Follower, masks: Vec<Mask>) -> Vec<Mask> {
        let mut out = vec![];
        for m in masks {
            let on = |x: &Mask| x.v.iter().zip(&m.v).fold((0u64, 0u64), |(a, b), (v, w)| (a + (*v > 127) as u64, b + (*v > 127 && *w > 127) as u64));
            let held: Vec<&Mask> = f.last.iter().filter(|s| s.missing == 0 && (s.mask.w, s.mask.h) == (m.w, m.h)).map(|s| &s.mask).filter(|x| { let (own, inside) = on(x); own > 0 && inside * 2 >= own }).collect();
            if held.len() < 2 {
                out.push(m);
                continue;
            }
            let (w, h) = (m.w as usize, m.h as usize);
            let mut of = vec![u32::MAX; w * h];
            let mut q: VecDeque<usize> = VecDeque::new();
            for (k, x) in held.iter().enumerate() {
                for i in 0..w * h {
                    if m.v[i] > 127 && x.v[i] > 127 && of[i] == u32::MAX {
                        of[i] = k as u32;
                        q.push_back(i)
                    }
                }
            }
            while let Some(i) = q.pop_front() {
                let (x, y) = (i % w, i / w);
                for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
                    if nx < w && ny < h && m.v[ny * w + nx] > 0 && of[ny * w + nx] == u32::MAX {
                        of[ny * w + nx] = of[i];
                        q.push_back(ny * w + nx)
                    }
                }
            }
            for k in 0..held.len() as u32 {
                out.push(Mask { w: m.w, h: m.h, v: m.v.iter().zip(&of).map(|(v, o)| if *o == k { *v } else { 0 }).collect() })
            }
        }
        out
    }
    /// What the follower measures of where masks are is what it measured of every place: overlaps of masks anywhere (at the edges, of none, of two that do
    /// not meet), moved by anything (also out of the picture), and what a frame holds of the things of the one before, numbers and masks alike.
    #[test]
    fn what_is_measured_where_masks_are_is_what_every_place_gave() {
        let mut r = crate::fit::Rng::new(3);
        let (w, h) = (161u32, 97u32);
        let mut masks = vec![Mask::empty(w, h)];
        for _ in 0..12 {
            masks.push(disc(w, h, [r.unit() as f32 * 180.0 - 10.0, r.unit() as f32 * 110.0 - 6.0], 3.0 + r.unit() as f32 * 40.0, 2.0))
        }
        let mut one = Mask::empty(w, h);
        *one.v.last_mut().unwrap() = 200;
        masks.push(one);
        // (the middles as each place of its own gave them)
        for m in &masks {
            let (mut s, mut x, mut y) = (0f64, 0f64, 0f64);
            for (i, v) in m.v.iter().enumerate() {
                s += *v as f64;
                x += *v as f64 * (i as u32 % m.w) as f64;
                y += *v as f64 * (i as u32 / m.w) as f64;
            }
            let middle = if s == 0.0 { [0.5, 0.5] } else { [((x / s + 0.5) / m.w as f64) as f32, ((y / s + 0.5) / m.h as f64) as f32] };
            assert_eq!(centroid(m).map(f32::to_bits), middle.map(f32::to_bits));
        }
        for a in &masks {
            for b in &masks {
                assert_eq!(iou_in(a, extent(a), b, extent(b)).to_bits(), a.iou(b).to_bits());
                for d in [[0.0, 0.0], [0.1, -0.05], [-0.7, 0.3], [1.2, 0.0], [0.013, 0.027], [-0.0031, 0.5], [0.0063, 0.011], [-0.0189, -0.02], [0.99, 0.0], [-0.99, 0.0], [-1.3, 0.1]] {
                    assert_eq!(moved_iou_in(a, extent(a), b, extent(b), d).to_bits(), moved_iou(a, b, d).to_bits(), "{d:?}");
                }
            }
        }
        for round in 0..20 {
            let mut f = Follower::default();
            let n = 2 + round % 4;
            let first: Vec<Mask> = (0..n).map(|_| disc(w, h, [r.unit() as f32 * 160.0, r.unit() as f32 * 96.0], 8.0 + r.unit() as f32 * 30.0, 2.0)).collect();
            f.assign(&first);
            // (what is both of two of them, and some of the others)
            let both = Mask { w, h, v: first[0].v.iter().zip(&first[1].v).map(|(a, b)| *a.max(b)).collect() };
            let next: Vec<Mask> = std::iter::once(both).chain(first[1..].iter().cloned()).chain(std::iter::once(masks[round % masks.len()].clone())).collect();
            assert_eq!(f.kept_apart(next.clone()), kept_apart_before(&f, next), "round {round}");
        }
    }
    /// Two that the system sees as one in a frame and as two in the frame before stay two, and keep their numbers; one stays one.
    #[test]
    fn what_was_two_the_frame_before_stays_two() {
        let mut f = Follower::default();
        let (a, b) = (disc(320, 180, [100.0, 90.0], 40.0, 2.0), disc(320, 180, [190.0, 90.0], 40.0, 2.0));
        let ids = f.assign(&[a.clone(), b.clone()]);
        let both = Mask { w: 320, h: 180, v: a.v.iter().zip(&b.v).enumerate().map(|(i, (x, y))| if (i / 320).abs_diff(90) < 6 && (100..190).contains(&(i % 320)) { 255 } else { *x.max(y) }).collect() };
        let kept = f.kept_apart(vec![both]);
        assert_eq!(kept.len(), 2);
        assert!(kept[0].iou(&a) > 0.9 && kept[1].iou(&b) > 0.9, "{} {}", kept[0].iou(&a), kept[1].iou(&b));
        assert_eq!(f.assign(&kept), ids);
        assert_eq!(f.kept_apart(vec![a.clone()]).len(), 1);
    }
}
