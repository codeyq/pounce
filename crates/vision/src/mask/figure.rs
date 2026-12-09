//! People of a photo, one by one, told apart by how they stand. The system's masks of people are good where people stand apart; where they touch, or where there are
//! more than four, one mask has several of them, or somebody is in two, or in none. Joints say who is there: what masks have of several people is shared out from
//! their limbs, and who has no mask, or only a part of one, is looked at by himself.
use super::Mask;
use crate::apple::{self, Instances, LIMBS, Level, PersonSegmenter};
use crate::frames::Picture;
use crate::geom::Box2;
use pn_base::*;
use rayon::prelude::*;
use std::collections::BinaryHeap;

/// People that are looked for, and how sure a joint has to be.
const MOST: usize = 24;
const SURE: f32 = 0.25;
/// Longest side of what is shared out.
const GRID: u32 = 900;
/// How much of somebody has to stand out of the picture, as the network sees it that looks for whatever does, before what it leaves out of them is believed to be none
/// of them.
const FRONT: f32 = 0.93;
/// How wide what it leaves out is at the least, in trunks: what is narrower is how soft an edge is.
const GAP: f32 = 0.03;

/// Somebody who is there.
#[derive(Clone, Debug, Default)]
pub struct Figure {
    /// Lines of the body, from and to (0..1), and how sure they are.
    pub limbs: Vec<([f32; 2], [f32; 2], f32)>,
    pub area: Box2,
    pub head: Option<[f32; 2]>,
    /// The arms with their hands, from shoulders on, as far as their joints are seen.
    pub arms: Vec<([f32; 2], [f32; 2])>,
    /// Joints were seen, not a face or a box alone.
    pub whole: bool,
    /// As long as a trunk is, in heights of the picture.
    pub unit: f32,
}
impl Figure {
    fn of(limbs: Vec<([f32; 2], [f32; 2], f32)>, head: Option<[f32; 2]>, whole: bool, unit: f32) -> Figure {
        let e = |k: usize, m: fn(f32, f32) -> f32, s: f32| limbs.iter().flat_map(|l| [l.0[k], l.1[k]]).fold(s, m);
        let (x0, y0, x1, y1) = (e(0, f32::min, f32::MAX), e(1, f32::min, f32::MAX), e(0, f32::max, f32::MIN), e(1, f32::max, f32::MIN));
        Figure { limbs, area: Box2::new(x0, y0, x1 - x0, y1 - y0), head, whole, unit, ..Default::default() }
    }
    /// Places along the limbs, and how much each counts.
    fn places(&self) -> impl Iterator<Item = ([f32; 2], f32)> + '_ {
        self.limbs.iter().flat_map(|(a, b, s)| [0.1f32, 0.3, 0.5, 0.7, 0.9].map(|t| ([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t], *s)))
    }
    /// How much of somebody a mask has.
    pub fn in_mask(&self, m: &Mask) -> f32 {
        let (mut on, mut all) = (0.0, 0.0);
        for (q, s) in self.places().filter(|x| (0.0..1.0).contains(&x.0[0]) && (0.0..1.0).contains(&x.0[1])) {
            all += s;
            on += s * ((m.at(q) - 0.2) * 2.0).clamp(0.0, 1.0)
        }
        if all > 0.0 { on / all } else { 0.0 }
    }
}
impl Figure {
    /// How far a place is from the limbs, in trunks.
    pub fn away(&self, q: [f32; 2], k: f32) -> f32 {
        self.limbs.iter().map(|l| super::away([q[0] * k, q[1]], [l.0[0] * k, l.0[1]], [l.1[0] * k, l.1[1]])).fold(f32::MAX, f32::min) / self.unit.max(1e-3)
    }
}
fn far(a: [f32; 2], b: [f32; 2], k: f32) -> f32 {
    ((a[0] - b[0]) * k).hypot(a[1] - b[1])
}
/// Everybody whom joints, a face or the shape of a body says. `boxes`: whole people.
pub fn figures(p: &Picture, faces: &[Box2], boxes: &[Box2]) -> Result<Vec<Figure>> {
    let k = p.w as f32 / p.h as f32;
    let mut raw: Vec<apple::Body> = apple::bodies(p)?;
    for b in &mut raw {
        // a joint that lies far from the others was not seen
        let on: Vec<[f32; 2]> = b.iter().filter(|j| j[2] > SURE).map(|j| [j[0], j[1]]).collect();
        let mid = |c: usize| { let mut v: Vec<f32> = on.iter().map(|q| q[c]).collect(); v.sort_by(f32::total_cmp); v.get(v.len() / 2).copied().unwrap_or(0.0) };
        let m = [mid(0), mid(1)];
        let mut d: Vec<f32> = on.iter().map(|q| far(*q, m, k)).collect();
        d.sort_by(f32::total_cmp);
        let most = d.get(d.len() * 3 / 4).copied().unwrap_or(0.0) * 3.0 + 0.02;
        for j in b.iter_mut().filter(|j| j[2] <= SURE || far([j[0], j[1]], m, k) > most) {
            j[2] = 0.0
        }
    }
    // the legs of somebody whose upper half was seen as another body
    let (upper, lower) = ([0usize, 1, 2, 3, 4, 5, 6, 7], [15usize, 16, 17, 18]);
    let has = |b: &apple::Body, v: &[usize]| v.iter().any(|i| b[*i][2] > 0.0);
    for i in 0..raw.len() {
        if has(&raw[i], &upper) || !has(&raw[i], &lower) {
            continue;
        }
        let hips: Vec<[f32; 3]> = [12, 13, 14].iter().map(|j| raw[i][*j]).filter(|j| j[2] > 0.0).collect();
        let Some(h) = hips.first().copied() else { continue };
        let near = (0..raw.len()).filter(|o| *o != i && has(&raw[*o], &upper) && !has(&raw[*o], &lower)).find(|o| {
            let t = raw[*o].iter().filter(|j| j[2] > 0.0).map(|j| far([j[0], j[1]], [h[0], h[1]], k)).fold(f32::MAX, f32::min);
            t < 0.12
        });
        if let Some(o) = near {
            for j in 12..19 {
                if raw[o][j][2] == 0.0 {
                    raw[o][j] = raw[i][j]
                }
            }
            raw[i] = [[0.0; 3]; 19]
        }
    }
    let mut out: Vec<Figure> = vec![];
    for b in &raw {
        let on = |j: usize| (b[j][2] > 0.0).then(|| [b[j][0], b[j][1]]);
        let span = |a: usize, e: usize| Some(far(on(a)?, on(e)?, k));
        // how long a trunk is; a limb that is longer goes to a joint of somebody else
        let mut long: Vec<f32> = [span(7, 14), span(5, 12), span(6, 13), span(5, 6).map(|v| v * 1.4)].into_iter().flatten().collect();
        long.sort_by(f32::total_cmp);
        let all: f32 = { let mut v: Vec<f32> = LIMBS.iter().filter_map(|(a, e)| span(*a, *e)).collect(); v.sort_by(f32::total_cmp); v.get(v.len() / 2).copied().unwrap_or(0.0) * 1.6 };
        let unit = if long.len() > 1 { long[(long.len() - 1) / 2] } else { all };
        let mut limbs: Vec<_> = LIMBS.iter().filter(|(a, e)| span(*a, *e).is_some_and(|v| v < unit * 1.35)).filter_map(|(a, e)| Some((on(*a)?, on(*e)?, b[*a][2].min(b[*e][2])))).collect();
        let head = [0, 1, 2, 3, 4].iter().find_map(|j| on(*j).filter(|q| limbs.iter().flat_map(|l| [l.0, l.1]).any(|e| far(*q, e, k) < unit)));
        let mut arms: Vec<_> = [(5, 8), (8, 10), (6, 9), (9, 11)].iter().filter(|(a, e)| span(*a, *e).is_some_and(|v| v < unit * 1.35)).filter_map(|(a, e)| Some((on(*a)?, on(*e)?))).collect();
        // hands go on from the wrists
        for (e, w) in [(8usize, 10usize), (9, 11)] {
            if let (Some(a), Some(b)) = (on(e), on(w)) {
                if far(a, b, k) < unit * 1.35 {
                    let hand = |t: f32| (b, [b[0] + (b[0] - a[0]) * t, b[1] + (b[1] - a[1]) * t]);
                    limbs.push((b, hand(0.35).1, 0.4));
                    // (with the fingers)
                    arms.push(hand(0.7))
                }
            }
        }
        // a head of which no face is seen goes on from the neck
        if let (None, Some(n), Some(r)) = (head, on(7), [14, 12, 13].iter().find_map(|j| on(*j))) {
            let d = far(n, r, k).max(1e-4);
            limbs.push((n, [n[0] + (n[0] - r[0]) / d * unit * 0.45, n[1] + (n[1] - r[1]) / d * unit * 0.45], 0.5))
        }
        if limbs.len() >= 3 {
            let f = Figure { arms, ..Figure::of(limbs, head, true, unit) };
            if f.area.w.max(f.area.h) > 0.02 { out.push(f) }
        }
    }
    let within = |f: &Figure, b: &Box2| f.places().filter(|q| b.contains(q.0)).count() as f32 / f.places().count().max(1) as f32;
    // faces of people whose body was not seen
    for b in faces {
        let c = b.center();
        // (the joints of a head lie in its face)
        let wide = b.scaled(1.6);
        if out.iter().any(|f| f.head.is_some_and(|h| wide.contains(h))) {
            continue;
        }
        let at = |d: f32| [c[0], (c[1] + b.h * d).min(0.995)];
        // (a body without a head, below it)
        let neck = at(0.9);
        if let Some(f) = out.iter_mut().find(|f| f.head.is_none() && f.limbs.iter().flat_map(|l| [l.0, l.1]).any(|q| far(q, neck, k) < b.h * 0.8)) {
            f.head = Some(c);
            f.limbs.push((c, neck, 0.8));
            f.area = f.area.union(b);
            continue;
        }
        let mut f = Figure::of(vec![(at(-0.3), at(0.4), 0.9), (at(0.4), at(1.3), 0.7), ([c[0] - b.w * 0.3, c[1]], [c[0] + b.w * 0.3, c[1]], 0.9)], Some(c), false, b.h * 3.5);
        f.area = f.area.union(b);
        out.push(f)
    }
    for b in boxes {
        if b.h < 0.04 || out.iter().any(|f| within(f, b) > 0.6) {
            continue;
        }
        let x = b.center()[0];
        let at = |d: f32| [x, b.y + b.h * d];
        let mut f = Figure::of(vec![(at(0.12), at(0.3), 0.5), (at(0.3), at(0.55), 0.6), (at(0.55), at(0.8), 0.3)], None, false, b.h * 0.5);
        f.area = f.area.union(b);
        out.push(f)
    }
    out.sort_by(|a, b| b.area.area().total_cmp(&a.area.area()));
    out.truncate(MOST);
    Ok(out)
}
fn masks(p: &Picture) -> Result<Vec<Mask>> {
    Ok(apple::instance_masks(p, Instances::Person)?.iter().map(|m| Mask::of(m, p.w, p.h)).filter(|m| m.area() > 2e-5).collect())
}
/// Where people are, as two networks see it: what either of them has, what both have, and the masks of the one that tells people apart.
struct Seen {
    any: Mask,
    both: Mask,
    /// With what each was looked for in: where that ends no mask ends.
    parts: Vec<(Mask, Box2)>,
}
impl Seen {
    fn of(p: &Picture) -> Result<Seen> {
        let (all, parts) = rayon::join(|| PersonSegmenter::new(Level::Accurate).next(p), || masks(p));
        let (all, parts) = (Mask::of(&all?, p.w, p.h), parts?);
        // (between two of them it is half and half)
        let mut sum = Mask::empty(p.w, p.h);
        for m in &parts {
            sum.v.iter_mut().zip(&m.v).for_each(|(a, b)| *a = a.saturating_add(*b))
        }
        let mix = |f: fn(u8, u8) -> u8| Mask { v: all.v.iter().zip(&sum.v).map(|(a, b)| f(*a, *b)).collect(), ..Mask::empty(p.w, p.h) };
        Ok(Seen { any: mix(u8::max), both: mix(u8::min), parts: parts.into_iter().map(|m| (m, Box2::FULL)).collect() })
    }
    /// A part of the picture, seen by itself.
    fn add(&mut self, p: &Picture, f: &Figure) -> Result<()> {
        let k = p.w as f32 / p.h as f32;
        let size = (f.area.w * k).max(f.area.h);
        let (dx, dy) = (size * 0.45 / k, size * 0.45);
        let area = Box2::new(f.area.x - dx, f.area.y - dy, f.area.w + 2.0 * dx, f.area.h + 2.0 * dy).clamped();
        if area.w * (p.w as f32) < 64.0 || area.h * (p.h as f32) < 64.0 {
            return Ok(());
        }
        let part = p.crop(&area);
        let mut s = Seen::of(&part)?;
        // (neither sees somebody who looks like what is around him: what stands out at all)
        let here = |m: &Mask| f.in_mask(&super::photo::into(p, &area, &part, m));
        if here(&s.any) < 0.75 {
            for m in apple::instance_masks(&part, Instances::Foreground)?.iter().map(|m| Mask::of(m, part.w, part.h)) {
                if here(&m) > 0.7 {
                    s.any.v.iter_mut().zip(&m.v).for_each(|(a, b)| *a = (*a).max(*b))
                }
            }
        }
        // of him alone: somebody else is cut off by the border of the part
        let (x0, y0) = ((area.x * p.w as f32).floor(), (area.y * p.h as f32).floor());
        for m in [&mut s.any, &mut s.both] {
            m.v.par_iter_mut().enumerate().filter(|x| *x.1 > 0).for_each(|(i, v)| {
                let q = [(x0 + (i as u32 % part.w) as f32) / p.w as f32, (y0 + (i as u32 / part.w) as f32) / p.h as f32];
                *v = (*v as f32 * (1.0 - ((f.away(q, k) - 0.75) / 0.35).clamp(0.0, 1.0))) as u8
            })
        }
        for (a, b) in [(&mut self.any, &s.any), (&mut self.both, &s.both)] {
            let b = super::photo::into(p, &area, &part, b);
            a.v.iter_mut().zip(&b.v).for_each(|(a, b)| *a = (*a).max(*b))
        }
        self.parts.extend(s.parts.iter().map(|m| (super::photo::into(p, &area, &part, &m.0), area)));
        Ok(())
    }
}
/// The picture in cells.
struct Cells {
    n: u32,
    w: u32,
    h: u32,
}
impl Cells {
    fn at(&self, m: &Mask, i: usize) -> f32 {
        let (x, y) = ((i as u32 % self.w * self.n + self.n / 2).min(m.w - 1), (i as u32 / self.w * self.n + self.n / 2).min(m.h - 1));
        m.v[(y * m.w + x) as usize] as f32 / 255.0
    }
    /// 0..1 of the picture.
    fn place(&self, i: usize, p: &Picture) -> [f32; 2] {
        [((i as u32 % self.w) * self.n + self.n / 2) as f32 / p.w as f32, ((i as u32 / self.w) * self.n + self.n / 2) as f32 / p.h as f32]
    }
}
/// Every place belongs to whom it is nearest to, by a way that crosses no edge.
fn owners(p: &Picture, c: &Cells, seen: &Seen, who: &[Figure]) -> Vec<usize> {
    let (w, h, n) = (c.w, c.h, c.n);
    let count = (w * h) as usize;
    let colour: Vec<[f32; 3]> = (0..count)
        .map(|i| {
            let (x, y) = (i as u32 % w * n, i as u32 / w * n);
            let mut s = [0f32; 3];
            for (dx, dy) in [(0, 0), (n / 2, 0), (0, n / 2), (n / 2, n / 2)] {
                let o = ((y + dy).min(p.h - 1) * p.w + (x + dx).min(p.w - 1)) as usize * 4;
                (0..3).for_each(|k| s[k] += p.bgra[o + k] as f32 / 1020.0)
            }
            s
        })
        .collect();
    let on: Vec<bool> = (0..count).map(|i| c.at(&seen.any, i) > 0.12).collect();
    let says: Vec<Vec<f32>> = seen.parts.iter().map(|m| (0..count).map(|i| c.at(&m.0, i)).collect()).collect();
    // a mask says nothing of where it was looked for no further
    let within: Vec<[u32; 4]> = seen.parts.iter().map(|m| { let (b, e) = (&m.1, 2.0f32); [(b.x * p.w as f32 / n as f32 + e) as u32, (b.y * p.h as f32 / n as f32 + e) as u32, (b.r() * p.w as f32 / n as f32 - e).max(0.0) as u32, (b.b() * p.h as f32 / n as f32 - e).max(0.0) as u32] }).collect();
    let border = |k: usize, i: usize| { let (x, y, b) = (i as u32 % w, i as u32 / w, within[k]); seen.parts[k].1.w >= 0.999 && seen.parts[k].1.h >= 0.999 || (x > b[0] && y > b[1] && x < b[2] && y < b[3]) };
    // a mask with one person in it is that person's: nobody else begins there
    let mut sure = vec![(0f32, usize::MAX); count];
    for (m, v) in seen.parts.iter().zip(&says) {
        let has: Vec<f32> = who.iter().map(|f| f.in_mask(&m.0)).collect();
        let Some(one) = (0..who.len()).max_by(|a, b| has[*a].total_cmp(&has[*b])).filter(|k| has[*k] > 0.5 && has.iter().enumerate().all(|h| h.0 == *k || *h.1 < 0.35)) else { continue };
        for (s, v) in sure.iter_mut().zip(v).filter(|x| *x.1 > 0.6) {
            if *v > s.0 { *s = (*v, one) }
        }
    }
    let (mut cost, mut owner) = (vec![f32::MAX; count], vec![usize::MAX; count]);
    let key = |c: f32| std::cmp::Reverse((c * 65536.0) as u32);
    let mut todo: BinaryHeap<(std::cmp::Reverse<u32>, usize)> = BinaryHeap::new();
    for i in (0..count).filter(|i| sure[*i].1 != usize::MAX && on[*i]) {
        (cost[i], owner[i]) = (0.0, sure[i].1);
        todo.push((key(0.0), i))
    }
    for (k, f) in who.iter().enumerate() {
        for (a, e, s) in &f.limbs {
            let steps = (far(*a, *e, 1.0) * GRID as f32 * 2.0).ceil().max(1.0) as usize;
            for t in 0..=steps {
                let t = t as f32 / steps as f32;
                let q = [a[0] + (e[0] - a[0]) * t, a[1] + (e[1] - a[1]) * t];
                let (x, y) = ((q[0] * p.w as f32) as i64 / n as i64, (q[1] * p.h as f32) as i64 / n as i64);
                if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
                    continue;
                }
                let i = (y * w as i64 + x) as usize;
                // (a joint that is hidden behind somebody is less sure than one that is seen)
                let c = (1.0 - s.clamp(0.0, 1.0)) * 0.12;
                if on[i] && c < cost[i] && [usize::MAX, k].contains(&sure[i].1) {
                    (cost[i], owner[i]) = (c, k);
                    todo.push((key(c), i))
                }
            }
        }
    }
    while let Some((at, i)) = todo.pop() {
        if at < key(cost[i]) {
            continue;
        }
        let (x, y) = (i as u32 % w, i as u32 / w);
        for (ok, j) in [(x > 0, i.wrapping_sub(1)), (x + 1 < w, i + 1), (y > 0, i.wrapping_sub(w as usize)), (y + 1 < h, i + w as usize)] {
            if !ok || !on[j] {
                continue;
            }
            let d = (0..3).map(|k| (colour[i][k] - colour[j][k]).abs()).fold(0.0, f32::max);
            let wall = says.iter().enumerate().filter(|m| border(m.0, i) && border(m.0, j)).map(|m| (m.1[i] - m.1[j]).abs()).fold(0.0, f32::max);
            let next = cost[i] + 1.0 / GRID as f32 + d * 0.6 + wall * 0.5;
            if next < cost[j] {
                (cost[j], owner[j]) = (next, owner[i]);
                todo.push((key(next), j))
            }
        }
    }
    owner
}
/// Everybody in a photo, one by one, and who they are.
pub fn each(p: &Picture) -> Result<Vec<(Figure, Mask)>> {
    let faces: Vec<Box2> = apple::faces(p, false, false)?.iter().map(|f| f.bounds).collect();
    let boxes: Vec<Box2> = apple::people(p, false)?.iter().map(|b| b.0).collect();
    let mut who = figures(p, &faces, &boxes)?;
    // (nobody at all is most photos: nothing else is asked then)
    if who.is_empty() && apple::people(p, true)?.is_empty() {
        return Ok(vec![]);
    }
    // (what stands out of the picture, whoever or whatever it is)
    let (seen, front) = rayon::join(|| Seen::of(p), || front(p));
    let (mut seen, front) = (seen?, front?);
    for f in &who {
        if f.in_mask(&seen.any) < 0.9 {
            seen.add(p, f)?
        }
    }
    let n = p.w.max(p.h).div_ceil(GRID).max(1);
    let c = Cells { n, w: p.w.div_ceil(n), h: p.h.div_ceil(n) };
    let k = p.w as f32 / p.h as f32;
    let away = |f: &Figure, q: [f32; 2]| f.away(q, k);
    who.extend(masked(&seen, &who, &faces, &boxes, k));
    who.truncate(MOST);
    let owner = owners(p, &c, &seen, &who);
    let off: Vec<f32> = owner.iter().enumerate().map(|(i, o)| who.get(*o).map_or(f32::MAX, |f| away(f, c.place(i, p)))).collect();
    // what one network alone has, and is far from anybody's limbs, is a thing beside them
    let keep: Vec<f32> = (0..owner.len())
        .map(|i| {
            let both = c.at(&seen.both, i);
            both.max(1.0 - ((off[i] - 0.6) / 0.25).clamp(0.0, 1.0))
        })
        .collect();
    let mut out = vec![];
    for (k, f) in who.into_iter().enumerate() {
        let mine: Vec<f32> = owner.iter().zip(&keep).map(|(o, s)| if *o == k { *s } else { 0.0 }).collect();
        let mut m = laid(&seen.any, &c, &mine, &whole(&seen.any, &c, &mine));
        front.iter().for_each(|o| without(&mut m, &f, o, &c));
        if m.area() > 2e-5 {
            out.push((f, m))
        }
    }
    Ok(out)
}
/// Everything that stands out of a picture. None: nothing does.
fn front(p: &Picture) -> Result<Option<Mask>> {
    let mut all: Option<Mask> = None;
    for m in apple::instance_masks(p, Instances::Foreground)?.iter().map(|m| Mask::of(m, p.w, p.h)) {
        match &mut all {
            Some(a) => a.v.iter_mut().zip(&m.v).for_each(|(a, b)| *a = (*a).max(*b)),
            None => all = Some(m),
        }
    }
    Ok(all)
}
/// What is seen between an arm and the body, or behind somebody, is none of them: the networks of people fill it.
fn without(m: &mut Mask, f: &Figure, front: &Mask, c: &Cells) {
    if f.in_mask(front) < FRONT || f.head.is_some_and(|h| front.at(h) < 0.5) {
        return;
    }
    let (w, h) = (c.w as usize, c.h as usize);
    let on: Vec<bool> = (0..w * h).map(|i| c.at(m, i) > 0.5).collect();
    let gone: Vec<bool> = (0..w * h).map(|i| on[i] && c.at(front, i) < 0.3).collect();
    let (all, lost) = (on.iter().filter(|v| **v).count(), gone.iter().filter(|v| **v).count());
    if lost == 0 || lost * 2 > all {
        return;
    }
    // (so far inside of it that it is no edge)
    let r = ((GAP * 0.5 * f.unit * h as f32).round() as usize).clamp(2, 8);
    let side = |v: &[bool], i: usize, n: usize, k: usize, step: usize| (k.saturating_sub(r)..=(k + r).min(n - 1)).all(|t| v[i + t * step - k * step]);
    let free: Vec<bool> = (0..w * h).map(|i| gone[i] || !on[i] && c.at(front, i) < 0.3).collect();
    let a: Vec<bool> = (0..w * h).map(|i| side(&free, i, w, i % w, 1)).collect();
    let deep: Vec<bool> = (0..w * h).map(|i| gone[i] && side(&a, i, h, i / w, w)).collect();
    let limb = |i: usize| { let q = [((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32]; f.away(q, w as f32 / h as f32) * f.unit * (h as f32) < 1.5 };
    let (mut seen, mut take) = (vec![false; w * h], vec![false; w * h]);
    for i in 0..w * h {
        if seen[i] || !gone[i] {
            continue;
        }
        seen[i] = true;
        let (mut piece, mut todo) = (vec![], vec![i]);
        while let Some(j) = todo.pop() {
            piece.push(j);
            let (x, y) = (j % w, j / w);
            for (ok, n) in [(x > 0, j.wrapping_sub(1)), (x + 1 < w, j + 1), (y > 0, j.wrapping_sub(w)), (y + 1 < h, j + w)] {
                if ok && gone[n] && !seen[n] {
                    seen[n] = true;
                    todo.push(n)
                }
            }
        }
        if piece.iter().any(|j| deep[*j]) && !piece.iter().any(|j| limb(*j)) {
            // (with its edge)
            for j in piece {
                let (x, y) = (j % w, j / w);
                for v in y.saturating_sub(2)..=(y + 2).min(h - 1) {
                    (x.saturating_sub(2)..=(x + 2).min(w - 1)).for_each(|u| take[v * w + u] = true)
                }
            }
        }
    }
    for (i, v) in m.v.iter_mut().enumerate().filter(|x| *x.1 > 0) {
        let (x, y) = (i as u32 % m.w / c.n, i as u32 / m.w / c.n);
        if take[(y * c.w + x) as usize] {
            *v = (*v).min(front.v[i])
        }
    }
}
/// People whom a mask has and nobody stands for: where the other network, or a detector, sees somebody as well. (The networks invent people in empty pictures.)
fn masked(seen: &Seen, who: &[Figure], faces: &[Box2], boxes: &[Box2], k: f32) -> Vec<Figure> {
    let mut out: Vec<Figure> = vec![];
    for m in seen.parts.iter().filter(|m| m.1.w >= 0.999 && m.1.h >= 0.999).map(|m| &m.0).filter(|m| m.area() > 2e-4) {
        // (a part of somebody is not somebody else)
        let (mut of_one, mut all) = (0u32, 0u32);
        for i in (0..m.v.len()).step_by(((m.v.len() / 20000) | 1).max(1)).filter(|i| m.v[*i] > 127) {
            let q = [(i as u32 % m.w) as f32 / m.w as f32, (i as u32 / m.w) as f32 / m.h as f32];
            all += 1;
            of_one += who.iter().any(|f| f.away(q, k) < 0.5) as u32
        }
        if of_one * 3 > all {
            continue;
        }
        if who.iter().chain(&out).any(|f| f.in_mask(m) > 0.3) {
            continue;
        }
        let Some(b) = m.bounds() else { continue };
        let (on, both) = m.v.iter().zip(&seen.both.v).filter(|x| *x.0 > 127).fold((0u64, 0u64), |a, x| (a.0 + 1, a.1 + (*x.1 > 127) as u64));
        if both * 2 < on && !faces.iter().chain(boxes).any(|f| super::covers(m, f) > 0.3) {
            continue;
        }
        // down the middle of it
        let mid = |d: f32| {
            let y = ((b.y + b.h * d) * m.h as f32) as u32;
            let row = &m.v[(y.min(m.h - 1) * m.w) as usize..][..m.w as usize];
            let (n, s) = row.iter().enumerate().filter(|v| *v.1 > 127).fold((0usize, 0usize), |a, v| (a.0 + 1, a.1 + v.0));
            (n > 0).then(|| [(s as f32 / n as f32 + 0.5) / m.w as f32, b.y + b.h * d])
        };
        let at: Vec<[f32; 2]> = [0.1, 0.3, 0.5, 0.7, 0.9].into_iter().filter_map(mid).collect();
        if at.len() > 1 {
            let mut f = Figure::of(at.windows(2).map(|v| (v[0], v[1], 0.8)).collect(), None, false, b.h * 0.8);
            f.area = b;
            out.push(f)
        }
    }
    out
}
/// Where somebody is for sure: well inside of what the networks are at least half sure of. They are not equally sure of all of a jacket, but it is his.
fn whole(all: &Mask, c: &Cells, mine: &[f32]) -> Vec<f32> {
    let on: Vec<bool> = (0..mine.len()).map(|i| mine[i] > 0.5 && c.at(all, i) > 0.3).collect();
    let (w, h) = (c.w as usize, c.h as usize);
    // (as far inside as a soft edge is wide)
    const R: usize = 3;
    let side = |v: &[bool], i: usize, n: usize, k: usize, step: usize| (k.saturating_sub(R)..=(k + R).min(n - 1)).all(|t| v[i + t * step - k * step]) && k >= 1 && k + 1 < n;
    let a: Vec<bool> = (0..w * h).map(|i| side(&on, i, w, i % w, 1)).collect();
    (0..w * h).map(|i| side(&a, i, h, i / w, w) as u8 as f32).collect()
}
/// A mask where cells say so; between them a border goes straight. `whole`: where it has all of it.
fn laid(all: &Mask, c: &Cells, s: &[f32], whole: &[f32]) -> Mask {
    let mut m = Mask::empty(all.w, all.h);
    let (w, h, n) = (c.w, c.h, c.n);
    let at = |x: u32, y: u32| s[(y.min(h - 1) * w + x.min(w - 1)) as usize];
    let full = |x: u32, y: u32| whole[(y.min(h - 1) * w + x.min(w - 1)) as usize];
    for (y, row) in m.v.chunks_mut(all.w as usize).enumerate() {
        let fy = ((y as f32 + 0.5) / n as f32 - 0.5).max(0.0);
        let (iy, v) = (fy as u32, fy.fract());
        for (x, o) in row.iter_mut().enumerate() {
            let a = all.v[y * all.w as usize + x];
            if a == 0 {
                continue;
            }
            let fx = ((x as f32 + 0.5) / n as f32 - 0.5).max(0.0);
            let (ix, u) = (fx as u32, fx.fract());
            let t = (at(ix, iy) * (1.0 - u) + at(ix + 1, iy) * u) * (1.0 - v) + (at(ix, iy + 1) * (1.0 - u) + at(ix + 1, iy + 1) * u) * v;
            let f = (full(ix, iy) * (1.0 - u) + full(ix + 1, iy) * u) * (1.0 - v) + (full(ix, iy + 1) * (1.0 - u) + full(ix + 1, iy + 1) * u) * v;
            *o = ((a as f32).max(f * 255.0) * ((t - 0.25) * 2.0).clamp(0.0, 1.0)) as u8
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Somebody with a hand on the hip: what is seen between the arm and the body is none of them, where the network that sees it so has all the rest of them. An edge
    /// that it draws a little otherwise stays, and so does a limb that it misses.
    #[test]
    fn a_gap_between_arm_and_body_is_none_of_somebody() {
        let (w, h) = (400u32, 400u32);
        let of = |f: &dyn Fn(f32, f32) -> bool| Mask { w, h, v: (0..w * h).map(|i| if f((i % w) as f32 / 400.0, (i / w) as f32 / 400.0) { 255 } else { 0 }).collect() };
        let gap = |x: f32, y: f32| (0.34..0.43).contains(&x) && (0.49..0.6).contains(&y);
        let body = |x: f32, y: f32| (0.2..0.6).contains(&x) && (0.1..0.9).contains(&y);
        let limbs = vec![([0.48, 0.2], [0.48, 0.8], 0.9), ([0.45, 0.4], [0.23, 0.5], 0.9), ([0.23, 0.5], [0.4, 0.7], 0.9)];
        let f = Figure::of(limbs, Some([0.48, 0.15]), true, 0.4);
        let c = Cells { n: 2, w: 200, h: 200 };
        let seen = |front: &Mask| { let mut m = of(&body); without(&mut m, &f, front, &c); move |x: f32, y: f32| m.at([x, y]) };
        let m = seen(&of(&|x, y| body(x, y) && !gap(x, y) && x > 0.203));
        assert!(m(0.385, 0.545) < 0.05 && m(0.48, 0.5) > 0.95 && m(0.23, 0.5) > 0.95 && m(0.2025, 0.3) > 0.95, "{} {} {} {}", m(0.385, 0.545), m(0.48, 0.5), m(0.23, 0.5), m(0.2025, 0.3));
        // (it does not see the arm: what it says of the gap is not believed)
        let m = seen(&of(&|x, y| body(x, y) && x > 0.43));
        assert!(m(0.385, 0.545) > 0.95 && m(0.23, 0.5) > 0.95)
    }
}
