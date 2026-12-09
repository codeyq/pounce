//! A hole that lies partly in the sky and partly before what stands below it: a pole before a hill, a chimney on a roof, somebody in a field. Where the sky is around the
//! hole is known (`crate::sky`); in the hole it is above a line from where it ends on one side to where it ends on the other. Above it the sky goes on as a hole in
//! nothing but sky does (`plain`), below it what is there as it always does, and at the line the edge is copied from where it is seen: on ways that lay it where it
//! comes into the hole.
use super::areas::{Grid, SURELY, Way, differ};
use super::fill::Img;
use super::plain::{Plain, distance, soft};

/// The sky of a hole, and where it ends.
pub struct Line {
    /// Cells that are on its side: it, and what is thin in front of it (wires).
    side: Vec<bool>,
    /// Cells of the hole: 1 it is the sky, -1 it is below it, between them what is between.
    pub sure: Vec<f32>,
}
/// How much of the rim of a hole has to be sky, and how much something else.
const SOME: f32 = 0.2;
const REST: f32 = 0.05;
const MUCH: f32 = 0.2;
/// How far the sky differs from itself two cells on, mostly.
const EVEN: f32 = 0.03;
/// How much of a cell is sky where nothing else is.
const OPEN: f32 = 0.92;
/// How surely it is the sky that has its colours, and how far those differ at most (code values); how far where nothing says that it is the sky, and how far from one cell
/// to the next then.
const MAY: f32 = 0.15;
const SAME: f32 = 0.04;
const NEARLY: f32 = 0.08;
const STEP: f32 = 0.02;
/// Cells from a hole where what is there is not a rest of what was in it.
const OFF: i32 = 3;
/// Cells to both sides of what is no more than a wire, and cells around what stands on the ground that belong to it.
const THIN: i32 = 3;
const FOOT: i32 = 4;
/// Ways for every place where the sky ends at the hole, and such places, at most.
const WAYS: usize = 10;
const ENDS: usize = 4;

/// The sky of a hole that lies partly in it. `sky`: how much of every cell is sky; `plain`: what is around the hole was found plain as a whole.
pub fn find(img: &Img, hole: &[bool], taken: &[bool], sky: &[f32], plain: bool) -> Option<Plain> {
    let (w, h) = (img.w as i32, img.h as i32);
    let n = hole.len();
    let away = distance(hole, w, h);
    let around = |i: usize| (2..=OFF + 1).contains(&away[i]);
    let rim: Vec<usize> = (0..n).filter(|i| around(*i)).collect();
    let part = |f: &dyn Fn(usize) -> bool| rim.iter().filter(|i| f(**i)).count() as f32 / rim.len().max(1) as f32;
    let open: Vec<bool> = (0..n).map(|i| !hole[i] && sky[i] > OPEN).collect();
    let open = grown(img, open, hole, sky);
    let of_it = part(&|i| open[i]);
    if of_it < SOME {
        return None;
    }
    // what is thin in the sky is in front of it
    let is = |i: usize| !hole[i] && (open[i] || sky[i] > 0.5);
    let deep = distance(&(0..n).map(is).collect::<Vec<_>>(), w, h);
    let solid = distance(&(0..n).map(|i| !hole[i] && deep[i] >= THIN).collect::<Vec<_>>(), w, h);
    let side: Vec<bool> = (0..n).map(|i| is(i) || !hole[i] && solid[i] > FOOT).collect();
    if part(&|i| !side[i]) < if plain { MUCH } else { REST } {
        return None;
    }
    // (sky is in one piece, or in few, and even: what looks like it here and there in a bright wall is none)
    let mut seen = vec![false; n];
    let mut most = 0;
    for i in rim.iter().copied() {
        if !open[i] || seen[i] {
            continue;
        }
        seen[i] = true;
        let mut all = vec![i as i32];
        let mut next = 0;
        while next < all.len() {
            for (a, b) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (x, y) = (all[next] % w + a, all[next] / w + b);
                let j = (y * w + x) as usize;
                if x >= 0 && y >= 0 && x < w && y < h && open[j] && !seen[j] {
                    seen[j] = true;
                    all.push(j as i32)
                }
            }
            next += 1
        }
        most = most.max(all.iter().filter(|i| around(**i as usize)).count())
    }
    let mut steps: Vec<f32> = rim.iter().filter(|i| open[**i] && **i as i32 % w < w - 2 && open[**i + 2]).map(|i| differ(img.px[*i], img.px[*i + 2])).collect();
    let mid = steps.len() / 2;
    if (most as f32) < SOME * rim.len() as f32 || steps.is_empty() || *steps.select_nth_unstable_by(mid, f32::total_cmp).1 > EVEN {
        return None;
    }
    let sure = between(&side, hole, &away, w, h);
    let dirty = distance(&(0..n).map(|i| !hole[i] && !open[i]).collect::<Vec<_>>(), w, h);
    let clean: Vec<bool> = (0..n).map(|i| open[i] && !taken[i] && dirty[i] > 1).collect();
    Plain::of(img, open, vec![false; n], &clean, of_it, Some(Line { side, sure }))
}
/// The sky with what is of its colours and may be it (between the bars of a crane), what it goes over into without an edge (beside what stands in it, it may be missed), and
/// clouds.
fn grown(img: &Img, open: Vec<bool>, hole: &[bool], sky: &[f32]) -> Vec<bool> {
    let (w, h) = (img.w as i32, img.h as i32);
    let near = soft(&img.px, &open, w, h, 5);
    let like = |i: usize, most: f32| !hole[i] && near[i].is_some_and(|c| differ(c, img.px[i]) < most);
    let open: Vec<bool> = (0..open.len()).map(|i| open[i] || sky[i] > MAY && like(i, SAME)).collect();
    let mut all = open.clone();
    let mut todo: Vec<i32> = (0..w * h).filter(|i| open[*i as usize]).collect();
    let mut new = 0;
    while let Some(i) = todo.pop() {
        for (a, b) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let (x, y) = (i % w + a, i / w + b);
            let j = (y * w + x) as usize;
            if x >= 0 && y >= 0 && x < w && y < h && !all[j] && like(j, NEARLY) && differ(img.px[i as usize], img.px[j]) < STEP {
                all[j] = true;
                new += 1;
                todo.push(j as i32)
            }
        }
    }
    // (what goes over into all the rest of a photo is fog)
    let many = open.iter().filter(|v| **v).count();
    let mut all = if new * 4 < many { all } else { open };
    // white clouds: lighter than the sky, and it is seen below them
    let light = |i: usize| { let c = img.px[i]; 0.3 * c[0] + 0.55 * c[1] + 0.15 * c[2] };
    let of_it: Vec<f32> = (0..all.len()).filter(|i| all[*i]).map(light).collect();
    let mean = of_it.iter().sum::<f32>() / of_it.len().max(1) as f32;
    for x in 0..w as usize {
        let column = |y: i32| y as usize * w as usize + x;
        let low = (0..h).rev().find(|y| all[column(*y)]).unwrap_or(0);
        (0..low).map(column).for_each(|i| all[i] |= !hole[i] && light(i) > mean)
    }
    all
}
/// What the hole is, between what is on both sides of it: as a membrane that is held at 1 where the sky is around it and at -1 elsewhere.
fn between(side: &[bool], hole: &[bool], away: &[i32], w: i32, h: i32) -> Vec<f32> {
    let mut v: Vec<f32> = (0..hole.len()).map(|i| if hole[i] || away[i] < OFF { 0.0 } else if side[i] { 1.0 } else { -1.0 }).collect();
    let free: Vec<usize> = (0..hole.len()).filter(|i| away[*i] < OFF).collect();
    let near: Vec<[usize; 4]> = free.iter().map(|i| { let (x, y) = (*i as i32 % w, *i as i32 / w); [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|(a, b)| { let (u, q) = (x + a, y + b); if u >= 0 && q >= 0 && u < w && q < h { (q * w + u) as usize } else { *i } }) }).collect();
    for turn in 0..240 {
        let one = |k: usize, v: &mut Vec<f32>| { let i = free[k]; let m = near[k].iter().map(|j| v[*j]).sum::<f32>() * 0.25; v[i] += 1.8 * (m - v[i]) };
        if turn % 2 == 0 { (0..free.len()).for_each(|k| one(k, &mut v)) } else { (0..free.len()).rev().for_each(|k| one(k, &mut v)) }
    }
    v
}
impl Line {
    pub fn side(&self, i: usize) -> bool {
        self.side[i]
    }
    /// A place of the hole is rather sky.
    pub fn above(&self, i: usize) -> bool {
        self.sure[i] > 0.0
    }
    /// Cells of the hole that are surely sky.
    pub fn only(&self, hole: &[bool]) -> Vec<bool> {
        hole.iter().zip(&self.sure).map(|(h, v)| *h && *v > SURELY).collect()
    }
    /// Cells where the sky ends: something else is beside them, or it is beside something else.
    pub fn edge(&self, g: &Grid) -> Vec<bool> {
        let (w, h) = (g.img.w as i32, g.img.h as i32);
        (0..w * h)
            .map(|i| {
                let all = (0..9).filter_map(|k| { let (x, y) = (i % w + k % 3 - 1, i / w + k / 3 - 1); (x >= 0 && y >= 0 && x < w && y < h && !g.hole[(y * w + x) as usize]).then(|| self.side[(y * w + x) as usize]) });
                let (a, b) = all.fold((false, false), |s, v| (s.0 | v, s.1 | !v));
                !g.hole[i as usize] && a && b
            })
            .collect()
    }
    /// Ways on which the edge of the sky comes to lie where it comes into the hole, and goes on there as it is thought to.
    pub fn ways(&self, g: &Grid) -> Vec<Way> {
        let (w, h) = (g.img.w as i32, g.img.h as i32);
        let known = |x: i32, y: i32| x >= 0 && y >= 0 && x < w && y < h && !g.taken[(y * w + x) as usize];
        let away = distance(g.hole, w, h);
        // where it ends: a cell of it, and the way to the one beside it that is something else
        let ends: Vec<(i32, usize)> = (0..w * h)
            .filter(|i| known(i % w, i / w) && self.side[*i as usize])
            .flat_map(|i| [(1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().enumerate().filter(move |(_, (a, b))| { let (x, y) = (i % w + a, i / w + b); known(x, y) && !self.side[(y * w + x) as usize] }).map(move |(d, _)| (i, d)))
            .collect();
        let far = |a: i32, b: i32| (a % w - b % w).abs().max((a / w - b / w).abs());
        // those at the hole, each with what is around it
        let mut at: Vec<(i32, usize)> = ends.iter().copied().filter(|e| (1..=OFF + 1).contains(&away[e.0 as usize])).collect();
        at.sort_by_key(|e| (away[e.0 as usize] - OFF).abs());
        let mut gates: Vec<(i32, usize, Vec<i32>)> = vec![];
        for (i, d) in at {
            if gates.len() < ENDS && gates.iter().all(|o| far(o.0, i) > 6) {
                let ring = (0..w * h).filter(|j| known(j % w, j / w) && away[*j as usize] <= 8 && far(*j, i) <= 8).collect();
                gates.push((i, d, ring))
            }
        }
        let zone: Vec<i32> = (0..w * h).filter(|i| g.hole[*i as usize] && self.sure[*i as usize].abs() < 0.75).collect();
        let some = |v: &[i32], most: usize| v.iter().step_by((v.len() / most).max(1)).copied().collect::<Vec<i32>>();
        let zone = some(&zone, 90);
        let go = |i: i32, s: Way| { let (x, y) = (i % w + s[0], i / w + s[1]); known(x, y).then(|| (y * w + x) as usize) };
        // how it meets around a place where the edge comes in
        let meets = |ring: &[i32], s: Way| -> f32 { ring.iter().map(|i| match go(*i, s) { Some(j) => (self.side[j] != self.side[*i as usize]) as u8 as f32 + 1.5 * differ(g.img.px[j], g.img.px[*i as usize]).min(0.4), None => 0.6 }).sum::<f32>() / ring.len().max(1) as f32 };
        let inner = |s: Way| -> f32 { zone.iter().map(|i| { let v = self.sure[*i as usize]; match go(*i, s) { Some(j) => if self.side[j] == (v > 0.0) { 0.0 } else { v.abs() }, None => 0.4 } }).sum::<f32>() / zone.len().max(1) as f32 };
        let rings: Vec<Vec<i32>> = gates.iter().map(|q| some(&q.2, 60)).collect();
        let step = (ends.len() / 1500).max(1);
        let mut out: Vec<Way> = vec![];
        for (n, (i, d, _)) in gates.iter().enumerate() {
            let mut v: Vec<(f32, Way)> = ends
                .iter()
                .step_by(step)
                .filter(|e| e.1 == *d && far(e.0, *i) >= 4)
                .map(|e| {
                    let s = [e.0 % w - i % w, e.0 / w - i / w];
                    let others = (0..rings.len()).filter(|k| *k != n).map(|k| meets(&rings[k], s)).fold((0.0, 0.0), |s, v| (s.0 + v, s.1 + 1.0));
                    (meets(&rings[n], s) + 0.7 * others.0 / f32::max(others.1, 1.0) + 0.7 * inner(s) + 0.1 * (s[0].abs() + s[1].abs()) as f32 / (w + h) as f32, s)
                })
                .collect();
            v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            let mut took: Vec<Way> = vec![];
            for (_, s) in v {
                if took.len() < WAYS && took.iter().all(|o| (o[0] - s[0]).abs().max((o[1] - s[1]).abs()) > 2) {
                    took.push(s)
                }
            }
            took.into_iter().for_each(|s| if !out.contains(&s) { out.push(s) })
        }
        out
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A piece of a blue sky that was not seen as such is of it, and so is a white cloud in it; a white wall below it and a dark tree before it are not.
    #[test]
    fn what_was_missed_of_a_sky_is_of_it() {
        let (w, h) = (60usize, 40usize);
        let within = |x: usize, y: usize, a: [usize; 4]| (a[0]..a[2]).contains(&x) && (a[1]..a[3]).contains(&y);
        let (missed, cloud, tree, wall) = ([5, 4, 15, 12], [20, 5, 32, 11], [40, 8, 46, 28], [0, 28, 60, 40]);
        let is = |i: usize, a: [usize; 4]| within(i % w, i / w, a);
        let px = (0..w * h).map(|i| if is(i, tree) { [0.15, 0.2, 0.1] } else if is(i, cloud) || is(i, wall) { [0.92, 0.93, 0.95] } else { let t = (i / w) as f32 * 0.004; [0.35 + t, 0.55 + t, 0.85] }).collect();
        let sky: Vec<f32> = (0..w * h).map(|i| ![missed, cloud, tree, wall].iter().any(|a| is(i, *a)) as u8 as f32).collect();
        let all = grown(&Img { w, h, px }, sky.iter().map(|v| *v > OPEN).collect(), &vec![false; w * h], &sky);
        let of = |a: [usize; 4]| (0..w * h).filter(|i| is(*i, a) && all[*i]).count() as f32 / (0..w * h).filter(|i| is(*i, a)).count() as f32;
        assert_eq!([missed, cloud, tree, wall].map(of), [1.0, 1.0, 0.0, 0.0], "of what was missed, the cloud, the tree and the wall")
    }
}
