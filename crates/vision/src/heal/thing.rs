//! What a stroke is over: the whole of a thing of which it covers a part.
use super::{Spot, bounds, far};
use crate::apple::{self, Instances};
use crate::frames::Picture;
use crate::geom::Box2;
use crate::mask::Mask;
use crate::mask::figure::Figure;
use crate::mask::skin::{Look, Looks};
use super::cut::Cut;
use pn_base::*;
use rayon::prelude::*;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// What a stroke is over.
pub struct Thing {
    pub mask: Mask,
    /// How much of it is under the stroke.
    pub under: f32,
    /// Of somebody: the others, who stay as they are to the last hair.
    pub stay: Option<Mask>,
}
/// A stroke is over people, most of it.
pub fn over(people: &Mask, s: &Spot) -> bool {
    s.points.iter().filter(|q| people.at(**q) > 0.5).count() * 2 > s.points.len()
}
/// Where people are in a photo, however they stand, in a small mask.
pub fn people(p: &Picture) -> Result<Mask> {
    let mut m = Mask::of(&apple::PersonSegmenter::new(apple::Level::Accurate).next(p)?, 768, (768 * p.h / p.w.max(1)).max(1));
    for o in apple::instance_masks(p, Instances::Person)?.iter().map(|o| Mask::of(o, m.w, m.h)) {
        m.v.iter_mut().zip(&o.v).for_each(|(a, b)| *a = (*a).max(*b))
    }
    Ok(m)
}
/// Somebody whom a stroke is over: when it is over their face all of them is meant. Of two who stand before each other it is the one under the stroke, and the other stays.
fn person(p: &Picture, s: &Spot, aspect: f32) -> Result<Option<Thing>> {
    let each = crate::mask::figure::each(p)?;
    let faces = apple::faces(p, false, false)?;
    let under = |q: [f32; 2]| far(&s.points, q, aspect) < s.radius;
    let mut best: Option<(f32, usize, f32)> = None;
    for (i, (_, m)) in each.iter().enumerate() {
        let (mut own, mut both, mut all) = (0f32, 0f32, 0f32);
        for y in (0..m.h).step_by(4) {
            for x in (0..m.w).step_by(4) {
                let v = m.v[(y * m.w + x) as usize] as f32 / 255.0;
                let c = under([(x as f32 + 0.5) / m.w as f32, (y as f32 + 0.5) / m.h as f32]) as u8 as f32;
                own += v;
                all += c;
                both += v * c
            }
        }
        if own < 4.0 || all < 1.0 || both / all < 0.45 {
            continue;
        }
        // how much of their face is under it
        let face = faces.iter().map(|f| f.bounds).filter(|b| m.at(b.center()) > 0.5).map(|b| {
            let at = |i: usize| { let (a, d) = (i as f32 * 2.399_963, ((i as f32 + 0.5) / 40.0).sqrt() * 0.5); [b.center()[0] + a.cos() * d * b.w, b.center()[1] + a.sin() * d * b.h] };
            (0..40).filter(|i| under(at(*i))).count() as f32 / 40.0
        });
        let of_it = (both / own).max(if face.fold(0.0, f32::max) > 0.35 { 0.55 } else { 0.0 });
        if of_it > 0.15 && best.is_none_or(|b| both / all > b.0) {
            best = Some((both / all, i, of_it))
        }
    }
    let Some((_, i, of_it)) = best else { return Ok(None) };
    let mut m = each[i].1.clone();
    if let Some(theirs) = others(p, &each, i) {
        let (w, h) = (m.w as usize, m.h as f32);
        m.v.par_iter_mut().enumerate().filter(|x| *x.1 > 0).for_each(|(k, v)| {
            let q = [((k % w) as f32 + 0.5) / w as f32, ((k / w) as f32 + 0.5) / h];
            if !under(q) {
                *v = (*v as f32 * (1.0 - theirs.at(q))) as u8
            }
        })
    }
    let stay = (each.len() > 1).then(|| {
        let (w, h) = (1024, (1024.0 / aspect).max(1.0) as u32);
        let at = |i: u32| [((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32];
        // (what the mask of the system has of him and he has not is another's)
        let all = |q: [f32; 2]| each.iter().map(|x| x.1.at(q)).fold(0.0, f32::max) - m.at(q);
        Mask { w, h, v: (0..w * h).into_par_iter().map(|i| (all(at(i)).clamp(0.0, 1.0) * 255.0) as u8).collect() }
    });
    Ok(Some(Thing { mask: m, under: of_it, stay }))
}
/// What the mask of somebody has of others who touch them: where two in dark jackets stand before each other the system takes one for a part of the other. Whose a place is
/// the colours say that each has at his limbs, and how near it is to those. None: nobody touches them.
fn others(p: &Picture, each: &[(Figure, Mask)], i: usize) -> Option<Mask> {
    let aspect = p.w as f32 / p.h as f32;
    let b = each[i].1.bounds()?;
    let near = each.iter().enumerate().filter(|x| x.0 != i).filter(|x| x.1.1.bounds().is_some_and(|o| b.scaled(1.1).intersect(&o).area() > 0.0)).map(|x| x.1).collect::<Vec<_>>();
    if near.is_empty() {
        return None;
    }
    let k = (b.w * p.w as f32).max(b.h * p.h as f32) / 180.0;
    let (w, h) = ((b.w * p.w as f32 / k).ceil().max(2.0) as usize, (b.h * p.h as f32 / k).ceil().max(2.0) as usize);
    let at = |i: usize| [b.x + ((i % w) as f32 + 0.5) * k / p.w as f32, b.y + ((i / w) as f32 + 0.5) * k / p.h as f32];
    let colour = |q: [f32; 2]| -> ([f32; 3], Look) {
        let n = (k as i64).clamp(1, 4);
        let mut c = [0f32; 3];
        for y in 0..n {
            for x in 0..n {
                let u = ((q[0] * p.w as f32) as i64 + (x - n / 2) * (k as i64 / n).max(1)).clamp(0, p.w as i64 - 1);
                let v = ((q[1] * p.h as f32) as i64 + (y - n / 2) * (k as i64 / n).max(1)).clamp(0, p.h as i64 - 1);
                let o = (v as usize * p.w as usize + u as usize) * 4;
                (0..3).for_each(|j| c[j] += p.bgra[o + 2 - j] as f32 / 255.0 / (n * n) as f32)
            }
        }
        let s = (c[0] + c[1] + c[2]).max(0.05);
        (c, [c[0] / s, c[2] / s, (0.3 * c[0] + 0.6 * c[1] + 0.1 * c[2] + 0.03).ln(), 0.0])
    };
    // (as large as both are: a body of which little is seen is told too long)
    let unit = |f: &Figure| f.unit.min(0.45);
    let mine = |q: [f32; 2]| each[i].0.away(q, aspect) * each[i].0.unit;
    let his = |q: [f32; 2]| near.iter().map(|o| (o.0.away(q, aspect) * o.0.unit, unit(&o.0))).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((9.0, 1.0));
    let cells: Vec<Option<([f32; 2], [f32; 3], Look)>> = (0..w * h).into_par_iter().map(|c| { let q = at(c); (each[i].1.at(q) > 0.5).then(|| { let (a, b) = colour(q); (q, a, b) }) }).collect();
    let list: Vec<usize> = (0..w * h).filter(|c| cells[*c].is_some()).collect();
    let cell = |n: usize| cells[list[n]].unwrap_or_default();
    let own: Vec<Look> = (0..list.len()).filter(|n| { let q = cell(*n).0; mine(q) < 0.12 * unit(&each[i].0) && his(q).0 > mine(q) }).map(|n| cell(n).2).collect();
    let other: Vec<Look> = near
        .iter()
        .flat_map(|(f, m)| (0..60 * 60).map(|i| [(i % 60) as f32 / 60.0 + 0.008, (i / 60) as f32 / 60.0 + 0.008]).filter(|q| m.at(*q) > 0.8 && f.away(*q, aspect) * f.unit < 0.3 * unit(f)).collect::<Vec<_>>())
        .map(|q| colour(q).1)
        .collect();
    if own.len() < 12 || other.len() < 12 {
        return None;
    }
    let (own, other) = (Looks::of(&own), Looks::of(&other));
    let mut no = vec![u32::MAX; w * h];
    list.iter().enumerate().for_each(|(n, c)| no[*c] = n as u32);
    let beside: Vec<[u32; 4]> = list.iter().map(|c| { let (x, y) = (c % w, c / w); [(x + 1 < w).then_some(c + 1), (x > 0).then(|| c - 1), (y + 1 < h).then_some(c + w), (y > 0).then(|| c - w)].map(|n| n.map_or(u32::MAX, |n| no[n])) }).collect();
    let mut cut = Cut::new(beside.clone());
    let step = |a: usize, b: usize| { let (a, b) = (cell(a).1, cell(b).1); (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>() };
    for n in 0..list.len() {
        let (q, _, l) = cell(n);
        let (d, e) = (mine(q) / unit(&each[i].0), { let h = his(q); h.0 / h.1 });
        // (above 0: it is rather theirs, which is the near side)
        let v = (own.off(&l) - other.off(&l)).clamp(-6.0, 6.0) + ((d - e) * 6.0).clamp(-6.0, 6.0);
        cut.cost(n, if d < 0.1 && d < e { -60.0 } else { v });
        for k in [0usize, 2] {
            if beside[n][k] != u32::MAX {
                let e = 0.5 + 6.0 * (-step(n, beside[n][k] as usize) * 400.0).exp();
                cut.pair(n, k, e, e)
            }
        }
    }
    // his is what hangs together with his limbs
    let far = cut.solve();
    let mut keep: Vec<bool> = (0..list.len()).map(|n| far[n] && mine(cell(n).0) < 0.1 * unit(&each[i].0)).collect();
    let mut todo: Vec<usize> = (0..list.len()).filter(|n| keep[*n]).collect();
    while let Some(n) = todo.pop() {
        for q in beside[n].iter().filter(|q| **q != u32::MAX).map(|q| *q as usize) {
            if far[q] && !keep[q] {
                keep[q] = true;
                todo.push(q)
            }
        }
    }
    // (the soft rim of his mask is his where he is beside it)
    let his = |x: usize, y: usize| (y.saturating_sub(1)..=(y + 1).min(h - 1)).any(|v| (x.saturating_sub(1)..=(x + 1).min(w - 1)).any(|u| no[v * w + u] != u32::MAX && keep[no[v * w + u] as usize]));
    let mut m = Mask::empty(512, (512.0 / aspect).max(1.0) as u32);
    let (mw, mh) = (m.w, m.h);
    m.v.iter_mut().enumerate().for_each(|(j, v)| {
        let q = [((j as u32 % mw) as f32 + 0.5) / mw as f32, ((j as u32 / mw) as f32 + 0.5) / mh as f32];
        let (x, y) = ((q[0] - b.x) * p.w as f32 / k, (q[1] - b.y) * p.h as f32 / k);
        if x >= 0.0 && y >= 0.0 && (x as usize) < w && (y as usize) < h && !his(x as usize, y as usize) {
            *v = 255
        }
    });
    Some(m)
}
/// The thing that a stroke is over, when one stands out there, when it is clearly one thing. `somebody`: where people are.
pub fn thing(p: &Picture, s: &Spot, somebody: Option<&Mask>) -> Result<Option<Thing>> {
    if s.points.is_empty() || p.w < 16 || p.h < 16 {
        return Ok(None);
    }
    let aspect = p.w as f32 / p.h as f32;
    // (whoever has to be asked for one by one is asked for only where somebody is)
    if somebody.is_some_and(|m| over(m, s)) && let Some(x) = person(p, s, aspect)? {
        return Ok(Some(x));
    }
    let b = bounds(&s.points, s.radius, aspect);
    let (bw, bh) = ((b[2] - b[0]) * aspect, b[3] - b[1]);
    // near to it first: in the whole photo a car in the distance is nothing
    for k in [0.8, 2.2] {
        let m = (bw.max(bh) * k).max(0.08);
        let (x0, y0, x1, y1) = ((b[0] - m / aspect).max(0.0), (b[1] - m).max(0.0), (b[2] + m / aspect).min(1.0), (b[3] + m).min(1.0));
        let area = Box2::new(x0, y0, x1 - x0, y1 - y0);
        let part = p.crop(&area);
        if part.w < 48 || part.h < 48 {
            continue;
        }
        let mut found = apple::instance_masks(&part, Instances::Foreground)?;
        found.extend(apple::instance_masks(&part, Instances::Person)?);
        let covered = |x: u32, y: u32| far(&s.points, [x0 + (x as f32 + 0.5) / part.w as f32 * area.w, y0 + (y as f32 + 0.5) / part.h as f32 * area.h], aspect) < s.radius;
        let mut best: Option<(f32, Mask, f32)> = None;
        for m in found.iter().map(|m| Mask::of(m, part.w, part.h)) {
            let (mut own, mut both, mut all, mut edge) = (0f32, 0f32, 0f32, 0f32);
            for y in (0..part.h).step_by(3) {
                for x in (0..part.w).step_by(3) {
                    let (v, c) = (m.v[(y * part.w + x) as usize] as f32 / 255.0, covered(x, y) as u8 as f32);
                    own += v;
                    all += c;
                    both += v * c;
                    // (what is cut off by the part that is looked at is not whole there; at the edge of the photo it is)
                    let cut = (x < 3 && x0 > 0.0) || (y < 3 && y0 > 0.0) || (x + 3 >= part.w && x1 < 1.0) || (y + 3 >= part.h && y1 < 1.0);
                    if cut { edge += v }
                }
            }
            if own < 12.0 || all < 1.0 || edge > 4.0 + (part.w + part.h) as f32 / 3.0 * 0.03 {
                continue;
            }
            // most of the stroke is over it, and not only a corner of it
            let (over, of_it) = (both / all, both / own);
            if over > 0.45 && of_it > 0.15 && best.as_ref().is_none_or(|b| over * of_it > b.0) {
                best = Some((over * of_it, m, of_it))
            }
        }
        let Some((_, m, of_it)) = best else { continue };
        let mut out = Mask::empty(p.w, p.h);
        let (ox, oy) = ((area.x * p.w as f32).floor() as u32, (area.y * p.h as f32).floor() as u32);
        for y in 0..part.h.min(p.h - oy) {
            for x in 0..part.w.min(p.w - ox) {
                out.v[((oy + y) * p.w + ox + x) as usize] = m.v[(y * part.w + x) as usize]
            }
        }
        return Ok(Some(Thing { mask: out, under: of_it, stay: None }));
    }
    Ok(None)
}

/// The place of a stroke that is nearest to another.
pub(super) fn onto(points: &[[f32; 2]], q: [f32; 2], aspect: f32) -> [f32; 2] {
    let one = |a: [f32; 2], b: [f32; 2]| {
        let (d, e) = ([(b[0] - a[0]) * aspect, b[1] - a[1]], [(q[0] - a[0]) * aspect, q[1] - a[1]]);
        let n = d[0] * d[0] + d[1] * d[1];
        let k = if n > 0.0 { ((e[0] * d[0] + e[1] * d[1]) / n).clamp(0.0, 1.0) } else { 0.0 };
        let o = [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k];
        (((q[0] - o[0]) * aspect).hypot(q[1] - o[1]), o)
    };
    let first = one(points[0], points[0]);
    points.windows(2).map(|w| one(w[0], w[1])).fold(first, |a, b| if b.0 < a.0 { b } else { a }).1
}
fn blurred(v: &[[f32; 3]], w: usize, h: usize) -> Vec<[f32; 3]> {
    let mean = |v: &[[f32; 3]], i: usize, n: usize, step: usize, k: usize| {
        let (lo, hi) = (k.saturating_sub(2), (k + 2).min(n - 1));
        let mut c = [0f32; 3];
        (lo..=hi).for_each(|t| (0..3).for_each(|x| c[x] += v[i + t * step - k * step][x] / (hi - lo + 1) as f32));
        c
    };
    let a: Vec<[f32; 3]> = (0..w * h).map(|i| mean(v, i, w, 1, i % w)).collect();
    (0..w * h).map(|i| mean(&a, i, h, w, i / w)).collect()
}
/// How far around a stroke a rest is looked for, in sizes of it; the cells that this is looked at in; and how much of an edge a rest has around it.
const AROUND: f32 = 0.16;
const CELLS: f32 = 360.0;
const EDGE: f32 = 0.003;
/// What a stroke has left of a thing: places that an edge cuts off from everything around, but nothing from what the stroke is over (where the photo ends nothing is
/// around), and the shadow at its foot. In its soft rim a stroke leaves something as well. `not`: nothing of it lies there (people who are told by themselves). None: it has left nothing.
pub fn rest(p: &Picture, s: &Spot, not: Option<&Mask>) -> Option<Mask> {
    if s.points.is_empty() || p.w < 16 || p.h < 16 {
        return None;
    }
    let aspect = p.w as f32 / p.h as f32;
    let b = bounds(&s.points, s.radius, aspect);
    let size = ((b[2] - b[0]) * aspect).max(b[3] - b[1]);
    let g = size * AROUND + 2.0 / p.h as f32;
    let a = [(b[0] - g / aspect * 1.1).max(0.0), (b[1] - g * 1.1).max(0.0), (b[2] + g / aspect * 1.1).min(1.0), (b[3] + g * 1.1).min(1.0)];
    let cell = ((((a[2] - a[0]) * aspect).max(a[3] - a[1]) * p.h as f32) / CELLS).max(2.0);
    let (w, h) = (((a[2] - a[0]) * p.w as f32 / cell).ceil() as usize, ((a[3] - a[1]) * p.h as f32 / cell).ceil() as usize);
    if w < 8 || h < 8 {
        return None;
    }
    let at = |i: usize| [a[0] + ((i % w) as f32 + 0.5) * cell / p.w as f32, a[1] + ((i / w) as f32 + 0.5) * cell / p.h as f32];
    let away: Vec<f32> = (0..w * h).map(|i| far(&s.points, at(i), aspect)).collect();
    // (the mean of a cell: the grain of a road is no edge)
    let mean = |i: usize| -> [f32; 3] {
        let q = at(i);
        let n = (cell as i64).clamp(1, 6);
        let mut c = [0f32; 3];
        for y in 0..n {
            for x in 0..n {
                let u = ((q[0] * p.w as f32) as i64 + (x - n / 2) * (cell as i64 / n).max(1)).clamp(0, p.w as i64 - 1);
                let v = ((q[1] * p.h as f32) as i64 + (y - n / 2) * (cell as i64 / n).max(1)).clamp(0, p.h as i64 - 1);
                let o = (v as usize * p.w as usize + u as usize) * 4;
                (0..3).for_each(|k| c[k] += p.bgra[o + k] as f32 / 255.0 / (n * n) as f32)
            }
        }
        c
    };
    let colour: Vec<[f32; 3]> = (0..w * h).map(mean).collect();
    // (what most neighbours differ by is grain, or leaves)
    let step = |i: usize, j: usize| (0..3).map(|k| (colour[i][k] - colour[j][k]).abs()).fold(0.0, f32::max);
    let mut steps: Vec<f32> = (0..w * h).filter(|i| i % w + 1 < w).map(|i| step(i, i + 1)).collect();
    let mid = steps.len() / 2;
    let dead = (*steps.select_nth_unstable_by(mid, f32::total_cmp).1 * 2.0).max(0.02);
    // how much of an edge lies between every place and some others
    let edges = |from: &dyn Fn(usize) -> bool| -> Vec<f32> {
        let key = |c: f32| Reverse((c * 1e7) as u32);
        let mut cost = vec![f32::MAX; w * h];
        let mut todo = BinaryHeap::new();
        for i in (0..w * h).filter(|i| from(*i)) {
            cost[i] = 0.0;
            todo.push((key(0.0), i))
        }
        while let Some((c, i)) = todo.pop() {
            if c < key(cost[i]) {
                continue;
            }
            let (x, y) = (i % w, i / w);
            for (ok, j) in [(x > 0, i.wrapping_sub(1)), (x + 1 < w, i + 1), (y > 0, i.wrapping_sub(w)), (y + 1 < h, i + w)] {
                if !ok {
                    continue;
                }
                let d = step(i, j);
                // (squared: grain does not add up to an edge)
                let next = cost[i] + (d - dead).max(0.0).powi(2) + 0.00001;
                if next < cost[j] {
                    cost[j] = next;
                    todo.push((key(next), j))
                }
            }
        }
        cost
    };
    let core = s.radius * (1.0 - s.soft.clamp(0.0, 0.9));
    let inside = edges(&|i| away[i] < core);
    let outside = edges(&|i| away[i] > s.radius + g);
    if outside.iter().all(|v| *v == f32::MAX) {
        return None;
    }
    let mut on: Vec<bool> = (0..w * h).map(|i| away[i] >= core && outside[i] - inside[i] > EDGE).collect();
    // a shadow: darker than what is further out, of the same colour, below the middle, and joined to the stroke
    let soft = blurred(&colour, w, h);
    let dark = |i: usize| -> bool {
        let q = at(i);
        if away[i] < core || away[i] > s.radius + g || q[1] < (b[1] + b[3]) * 0.5 {
            return false;
        }
        let p0 = onto(&s.points, q, aspect);
        let sum = |c: [f32; 3]| c[0] + c[1] + c[2];
        // (the darkest of what lies further out: a bright kerb there makes no shadow of the road before it)
        let further = [0.65f32, 0.8, 1.0].into_iter().filter(|t| s.radius + g * t > away[i]).filter_map(|t| {
            let k = (s.radius + g * t) / away[i].max(1e-6);
            let o = [p0[0] + (q[0] - p0[0]) * k, p0[1] + (q[1] - p0[1]) * k];
            let (x, y) = ((o[0] - a[0]) * p.w as f32 / cell, (o[1] - a[1]) * p.h as f32 / cell);
            (x >= 0.0 && y >= 0.0 && (x as usize) < w && (y as usize) < h).then(|| soft[y as usize * w + x as usize])
        });
        let Some(o) = further.min_by(|a, b| sum(*a).total_cmp(&sum(*b))) else { return false };
        let c = soft[i];
        let same = |k: usize| (c[k] / (sum(c) + 0.02) - o[k] / (sum(o) + 0.02)).abs() < 0.03;
        (0.15..0.75).contains(&(sum(c) / sum(o).max(1e-4))) && same(0) && same(2)
    };
    let shade: Vec<bool> = (0..w * h).map(dark).collect();
    let beside = |i: usize| [(i % w > 0, i.wrapping_sub(1)), (i % w + 1 < w, i + 1), (i >= w, i.wrapping_sub(w)), (i + w < w * h, i + w)].into_iter().filter(|x| x.0).map(|x| x.1);
    let mut todo: Vec<usize> = (0..w * h).filter(|i| shade[*i] && beside(*i).any(|j| away[j] < core)).collect();
    while let Some(i) = todo.pop() {
        if !on[i] {
            on[i] = true;
            todo.extend(beside(i).filter(|j| shade[*j] && !on[*j]))
        }
    }
    // (a few places are grain)
    if on.iter().filter(|v| **v).count() < (w * h / 4000).max(6) {
        return None;
    }
    let k = 1024.0 / p.w.max(p.h) as f32;
    let (mw, mh) = (((p.w as f32 * k.min(1.0)) as u32).max(1), ((p.h as f32 * k.min(1.0)) as u32).max(1));
    let mut m = Mask::empty(mw, mh);
    for (i, v) in m.v.iter_mut().enumerate() {
        let q = [((i as u32 % mw) as f32 + 0.5) / mw as f32, ((i as u32 / mw) as f32 + 0.5) / mh as f32];
        let (x, y) = (((q[0] - a[0]) * p.w as f32 / cell).floor(), ((q[1] - a[1]) * p.h as f32 / cell).floor());
        if x >= 0.0 && y >= 0.0 && (x as usize) < w && (y as usize) < h && on[y as usize * w + x as usize] && not.is_none_or(|m| m.at(q) < 0.1) {
            *v = 255
        }
    }
    Some(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    const W: u32 = 900;
    const H: u32 = 600;
    /// A road with grain, a kerb across it, and a dark box as wide as `to` at the left end of the photo.
    fn road(to: f32) -> Picture {
        let rgb: Vec<u8> = (0..W * H)
            .flat_map(|i| {
                let (x, y) = ((i % W) as f32, (i / W) as f32);
                let grain = ((x * 12.9898 + y * 78.233).sin() * 43758.547).fract() * 10.0;
                let kerb = if (y - 470.0).abs() < 5.0 { 60.0 } else { 0.0 };
                let v = if x < to && (180.0..420.0).contains(&y) { 38.0 + (y * 0.05).sin() * 8.0 } else { 128.0 + grain + kerb };
                [v as u8; 3]
            })
            .collect();
        Picture::from_rgb(W, H, &rgb)
    }
    /// Over the box but for a strip of its right side.
    fn stroke(to: f32) -> Spot {
        let line = |y: f32| [[0.0, y / H as f32], [(to - 60.0) / W as f32, y / H as f32]];
        Spot { points: [230.0, 300.0, 370.0].into_iter().flat_map(line).collect(), radius: 55.0 / H as f32, amount: 1.0, ..Default::default() }
    }
    /// A strip that a stroke left of a thing is found, also of one that the photo cuts off.
    #[test]
    fn what_is_left_of_a_thing_is_found() {
        // the stroke ends 25 pixels before the box
        let m = rest(&road(320.0), &stroke(300.0), None).expect("a strip was left");
        let at = |x: f32, y: f32| m.at([x / W as f32, y / H as f32]) > 0.5;
        // (above the middle, where no shadow is looked for)
        assert!(at(312.0, 240.0), "the strip");
        assert!(!at(335.0, 300.0) && !at(150.0, 450.0), "the road beside it is none of it")
    }
    /// The shadow under a thing goes with it; what is as dark further out is no shadow.
    #[test]
    fn a_shadow_goes_with_its_thing() {
        let mut p = road(220.0);
        for y in 420..460 {
            for x in 0..230 {
                let o = ((y * W + x) * 4) as usize;
                let k = 0.35 + (y - 420) as f32 / 40.0 * 0.6;
                (0..3).for_each(|c| p.bgra[o + c] = (p.bgra[o + c] as f32 * k) as u8)
            }
        }
        let m = rest(&p, &stroke(300.0), None).expect("a shadow was left");
        assert!(m.at([100.0 / W as f32, 432.0 / H as f32]) > 0.5 && m.at([100.0 / W as f32, 480.0 / H as f32]) < 0.5)
    }
    /// Over a road, or over all of a thing, nothing is left; a kerb that goes on beyond the stroke is not a rest of it.
    #[test]
    fn nothing_is_left_where_nothing_ends() {
        assert!(rest(&road(0.0), &stroke(300.0), None).is_none());
        assert!(rest(&road(220.0), &stroke(300.0), None).is_none());
        let s = Spot { points: vec![[0.3, 470.0 / H as f32], [0.5, 470.0 / H as f32]], radius: 0.05, amount: 1.0, ..Default::default() };
        assert!(rest(&road(0.0), &s, None).is_none())
    }
}
