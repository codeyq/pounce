//! What is plain around a hole: a sky, snow, a wall, also where thin things lie in front of it (twigs, wires). It goes on into the hole from around it: its colours
//! from those around the hole, and from there as those of what is copied go on (Pérez, Gangnet, Blake, "Poisson image editing", SIGGRAPH 2003). The render solves that, in
//! the colours that a photo has where it is laid: here they are others, and a little difference of colours becomes much when a photo is developed. So it is
//! looked at as if it were of one colour here; nothing is copied from where something lies in front of it, and nothing of that goes on into the hole.
use super::areas::{Way, differ, power};
use super::fill::Img;
use super::skyline::Line;
use rayon::prelude::*;

pub struct Plain {
    /// Known cells that show it.
    pub shows: Vec<bool>,
    /// Cells where something lies in front of it, there or beside.
    pub front: Vec<bool>,
    /// What is added to the colours of cells (code values) so that it is of one colour everywhere, and that colour.
    add: Vec<[f32; 3]>,
    mean: [f32; 3],
    /// How much of the rim of the hole it is.
    rim: f32,
    /// Of a hole that only a part of is it: where that ends (`skyline`).
    pub line: Option<Line>,
}
/// Cells around one that tell what is plain there.
const NEAR: i32 = 2;
/// How far what is of one colour differs (powers of e), and how far on the whole.
const SAME: f32 = 0.12;
const ROUGH: f32 = 0.045;
/// How much of a place has to show it, and how much where it is copied from.
const SHOWN: f32 = 0.35;
const CLEAN: f32 = 0.97;
/// How far its colours go from one place to the next, two cells on (powers of e).
const STEP: f32 = 0.08;
/// How far what does not hang together may differ (powers of e): a sky to both sides of a trunk.
const LIKE: f32 = 0.35;
/// How far its colours on two sides of a hole are apart at most (powers of e), but for a slope: what lies between them otherwise is an edge, as that of a cloud, and goes on
/// better as it is copied.
const OTHER: f32 = 0.3;
/// Cells across of what lies in front of it, at most, as halves.
const FRONT: i32 = 6;
/// Cells to each side that its colours are the mean of where it is looked at as if it had one.
const SLOW: i32 = 10;
/// How much of it is seen between what lies in front of it.
const BETWEEN: f32 = 0.12;
/// How much of the rim of a hole has to be plain, with what lies in front of it, and how much has to show it.
const RIM: f32 = 0.7;
const SEEN: f32 = 0.4;

/// What is plain around a hole, where most of what is around it is. `fine`: the same picture as `img`, `k` times as large.
pub fn find(img: &Img, fine: &Img, k: i32, hole: &[bool], taken: &[bool]) -> Option<Plain> {
    let (w, h) = (img.w as i32, img.h as i32);
    let inside = |x: i32, y: i32| x >= 0 && y >= 0 && x < w && y < h;
    let luma = |c: [f32; 3]| 0.3 * c[0] + 0.55 * c[1] + 0.15 * c[2];
    let table: Vec<f32> = (0..=1024).map(|i| power(i as f32 / 1024.0)).collect();
    let ln = |v: f32| { let x = v.clamp(0.0, 1.0) * 1024.0; let i = (x as usize).min(1023); table[i] + (table[i + 1] - table[i]) * (x - i as f32) };
    // of every known cell the colour that most of what is around it has, and how much of it that is
    let step = (k / 2).max(1);
    let away = distance(hole, w, h);
    let tell = |far: i32| -> Vec<Option<([f32; 3], f32, f32)>> {
        let one = |i: i32| {
            if hole[i as usize] || away[i as usize] > far {
                return None;
            }
            let (x, y) = (i % w, i / w);
            let mut px: Vec<([f32; 3], f32, [f32; 2])> = Vec::with_capacity(128);
            for v in ((y - NEAR) * k..(y + NEAR + 1) * k).step_by(step as usize) {
                for u in ((x - NEAR) * k..(x + NEAR + 1) * k).step_by(step as usize) {
                    if u >= 0 && v >= 0 && inside(u / k, v / k) && !hole[(v / k * w + u / k) as usize] {
                        let c = fine.px[(v * w * k + u) as usize].map(ln);
                        px.push((c, luma(c), [u as f32, v as f32]))
                    }
                }
            }
            px.sort_by(|a, b| a.1.total_cmp(&b.1));
            let n = px.len() as f32;
            let within = |m: f32| px.iter().filter(move |p| (p.1 - m).abs() < SAME);
            let m = [0.25, 0.5, 0.75].map(|q| px[((n - 1.0) * q) as usize].1).into_iter().max_by_key(|m| within(*m).count())?;
            let mut m = m;
            for _ in 0..2 {
                m = within(m).map(|p| p.1).sum::<f32>() / within(m).count().max(1) as f32
            }
            let a = within(m).count() as f32;
            let mean = |f: &dyn Fn(&([f32; 3], f32, [f32; 2])) -> f32| within(m).map(f).sum::<f32>() / a;
            let c = [0, 1, 2].map(|k| mean(&|p| p.0[k]));
            // (how far it differs from a slope)
            let (l, o) = (mean(&|p| p.1), [0, 1].map(|k| mean(&|p| p.2[k])));
            let slope = [0, 1].map(|k| { let v = mean(&|p| (p.2[k] - o[k]).powi(2)); mean(&|p| (p.1 - l) * (p.2[k] - o[k])).powi(2) / v.max(1e-6) });
            let rough = (mean(&|p| (p.1 - l).powi(2)) - slope[0] - slope[1]).max(0.0).sqrt();
            (a > 0.0).then_some((c, a / n, rough))
        };
        (0..w * h).into_par_iter().map(one).collect()
    };
    let evenly = |most: &[Option<([f32; 3], f32, f32)>]| -> Vec<bool> {
        let one = |i: i32| {
            let Some((c, share, rough)) = most[i as usize] else { return false };
            let (x, y) = (i % w, i / w);
            share >= SHOWN
                && rough <= ROUGH
                && [(2, 0), (-2, 0), (0, 2), (0, -2)].iter().all(|(a, b)| !inside(x + a, y + b) || most[((y + b) * w + x + a) as usize].is_none_or(|o| (0..3).all(|k| (o.0[k] - c[k]).abs() < STEP)))
        };
        (0..w * h).into_par_iter().map(one).collect()
    };
    // (most holes are not in anything plain: that is seen at their rim)
    let rim: Vec<usize> = (0..(w * h) as usize).filter(|i| !hole[*i] && away[*i] <= 3).collect();
    let part = |v: &dyn Fn(usize) -> bool| rim.iter().filter(|i| v(**i)).count() as f32 / rim.len().max(1) as f32;
    let first = evenly(&tell(5));
    if part(&|i| first[i]) < SEEN {
        return None;
    }
    let most = tell(i32::MAX);
    let even = evenly(&most);
    // what of it begins at the hole: of what hangs together the most, and what is nearly of its colours there
    let mut piece = vec![u32::MAX; (w * h) as usize];
    let mut parts: Vec<(Vec<i32>, [f32; 3])> = vec![];
    for i in (0..w * h).filter(|i| even[*i as usize] && away[*i as usize] <= 6) {
        if piece[i as usize] != u32::MAX {
            continue;
        }
        let n = parts.len() as u32;
        let mut all = vec![i];
        piece[i as usize] = n;
        let mut next = 0;
        while next < all.len() {
            for (a, b) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (x, y) = (all[next] % w + a, all[next] / w + b);
                let j = (y * w + x) as usize;
                if inside(x, y) && even[j] && piece[j] == u32::MAX {
                    piece[j] = n;
                    all.push(j as i32)
                }
            }
            next += 1
        }
        all.retain(|i| away[*i as usize] <= 6);
        let m = all.len() as f32;
        let c = all.iter().filter_map(|i| most[*i as usize]).fold([0f32; 3], |s, c| [0, 1, 2].map(|k| s[k] + c.0[k] / m));
        parts.push((all, c))
    }
    // what is beside it, or straight across the hole from it, is the same if it is nearly of its colours (a sky on both sides of a trunk, but not the snow below it)
    let main = (0..parts.len()).max_by_key(|n| parts[*n].0.len())?;
    let like = |n: usize| { let d = [0, 1, 2].map(|k| parts[n].1[k] - parts[main].1[k]); d.iter().all(|v| v.abs() < LIKE) && (d[0] - d[1]).abs().max((d[2] - d[1]).abs()) < LIKE * 0.7 };
    let mut across = vec![0; parts.len() * parts.len()];
    let (mut apart, mut pairs) = (0, 0);
    for i in (0..w * h).filter(|i| hole[*i as usize]) {
        let ends = [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|(a, b)| {
            let (mut x, mut y, mut n) = (i % w, i / w, 0);
            while inside(x, y) && hole[(y * w + x) as usize] {
                (x, y, n) = (x + a, y + b, n + 1)
            }
            let at = |d: i32| { let (x, y) = (x + a * d, y + b * d); inside(x, y).then_some((y * w + x) as usize) };
            // (how far it is, what of it is there, its colour there and a little farther on)
            (n, at(3).map_or(u32::MAX, |i| piece[i]), [at(3), at(9)].map(|i| i.and_then(|i| most[i]).map(|m| m.0)))
        });
        let k = if ends[0].0 + ends[1].0 <= ends[2].0 + ends[3].0 { 0 } else { 2 };
        let (p, q) = (ends[k].1, ends[k + 1].1);
        if p != u32::MAX && q != u32::MAX {
            let ([c, d], [e, f]) = (ends[k].2, ends[k + 1].2);
            if let (Some(c), Some(e)) = (c, e) {
                // how far both sides are apart, but for what is a slope that goes on from one of them to the other
                let far = |i: usize| { let (t, l) = (e[i] - c[i], (ends[k].0 + ends[k + 1].0 + 6) as f32 / 6.0); let s: Vec<f32> = [d.map(|d| c[i] - d[i]), f.map(|f| f[i] - e[i])].into_iter().flatten().map(|v| v * l).collect(); (t.abs() - (s.iter().sum::<f32>() / s.len().max(1) as f32 * t.signum()).max(0.0)).max(0.0) };
                let d = (0..3).map(far).fold(0.0, f32::max);
                apart += (d > OTHER) as usize;
                pairs += 1
            }
            across[p as usize * parts.len() + q as usize] += 1;
            across[q as usize * parts.len() + p as usize] += 1
        }
    }
    if apart * 10 > pairs && pairs * 5 > hole.iter().filter(|v| **v).count() {
        return None;
    }
    let mut one = vec![false; parts.len()];
    one[main] = true;
    let mut todo = vec![main];
    while let Some(n) = todo.pop() {
        let far = distance(&piece.iter().map(|p| *p == n as u32).collect::<Vec<_>>(), w, h);
        for m in (0..parts.len()).filter(|m| like(*m)) {
            if !one[m] && (across[n * parts.len() + m] >= 12 || parts[m].0.iter().any(|i| far[*i as usize] <= FRONT)) {
                one[m] = true;
                todo.push(m)
            }
        }
    }
    let shows: Vec<bool> = piece.iter().map(|n| *n != u32::MAX && one[*n as usize]).collect();
    // what lies in front of it: what is not it, and has it all around
    let wide: Vec<bool> = distance(&shows, w, h).iter().map(|d| *d <= FRONT).collect();
    let none: Vec<bool> = (0..(w * h) as usize).map(|i| !wide[i] && !hole[i]).collect();
    let inner = distance(&none, w, h);
    // or where it is seen between what lies there (a tree without leaves)
    let told: Vec<[f32; 3]> = most.iter().map(|m| m.map_or([0.0; 3], |m| m.0)).collect();
    let behind = soft(&told, &shows, w, h, 8);
    let between = |i: usize| -> f32 {
        let (x, y) = (i as i32 % w, i as i32 / w);
        let c = behind[i].unwrap_or(parts[main].1);
        let (mut some, mut n) = (0, 0);
        for v in ((y - NEAR) * k..(y + NEAR + 1) * k).step_by(step as usize) {
            for u in ((x - NEAR) * k..(x + NEAR + 1) * k).step_by(step as usize) {
                if u >= 0 && v >= 0 && inside(u / k, v / k) && !hole[(v / k * w + u / k) as usize] {
                    let p = fine.px[(v * w * k + u) as usize].map(ln);
                    n += 1;
                    some += (0..3).all(|k| (p[k] - c[k]).abs() < SAME * 1.5) as i32
                }
            }
        }
        some as f32 / n.max(1) as f32
    };
    let front: Vec<bool> = (0..(w * h) as usize).into_par_iter().map(|i| !hole[i] && !shows[i] && (inner[i] > FRONT || !even[i] && away[i] <= 24 && between(i) > BETWEEN)).collect();
    let own = part(&|i| shows[i] || front[i]);
    if own < RIM || part(&|i| shows[i]) < SEEN {
        return None;
    }
    // (a wire that goes on behind a bird stays)
    let thin = |x: f32, y: f32, across: [f32; 2]| {
        (-3..=3).any(|d| {
            let (u, v) = ((x + across[0] * d as f32 * 0.4) * k as f32, (y + across[1] * d as f32 * 0.4) * k as f32);
            let (a, b) = ((u / k as f32) as i32, (v / k as f32) as i32);
            u >= 0.0 && v >= 0.0 && inside(a, b) && !hole[(b * w + a) as usize] && most[(b * w + a) as usize].is_some_and(|m| (luma(fine.px[(v as i32 * w * k + u as i32) as usize].map(ln)) - luma(m.0)).abs() > SAME * 1.5)
        })
    };
    let spots: Vec<bool> = (0..(w * h) as usize).map(|i| !hole[i] && away[i] <= 5 && (front[i] || shows[i] && most[i].is_some_and(|m| m.1 < CLEAN))).collect();
    if through(&spots, hole, &away, w, h, &thin) {
        return None;
    }
    // (and so does a post behind a sign: what is seen on both sides of the hole, and nothing between)
    let solid: Vec<bool> = (0..(w * h) as usize).into_par_iter().map(|i| !hole[i] && !shows[i] && away[i] <= 3 && between(i) < BETWEEN).collect();
    let goes = (0..w * h)
        .filter(|i| hole[*i as usize])
        .map(|i| {
            let ends = [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|(a, b)| {
                let (mut x, mut y) = (i % w, i / w);
                while inside(x, y) && hole[(y * w + x) as usize] {
                    (x, y) = (x + a, y + b)
                }
                let (x, y) = (x + a, y + b);
                if inside(x, y) { Some((y * w + x) as usize).filter(|j| solid[*j]) } else { None }
            });
            [0, 2].iter().any(|k| ends[*k].zip(ends[*k + 1]).is_some_and(|(p, q)| differ(img.px[p], img.px[q]) < 0.1)) as usize
        })
        .sum::<usize>();
    if goes * 20 > hole.iter().filter(|v| **v).count() {
        return None;
    }
    let bare: Vec<bool> = (0..(w * h) as usize).map(|i| shows[i] && most[i].is_some_and(|m| m.1 >= CLEAN)).collect();
    let dirty: Vec<bool> = (0..(w * h) as usize).map(|i| !bare[i] && !hole[i]).collect();
    let near = distance(&dirty, w, h);
    let clean: Vec<bool> = (0..(w * h) as usize).map(|i| bare[i] && !taken[i] && near[i] > 1).collect();
    let front = (0..(w * h) as usize).map(|i| front[i] || shows[i] && !clean[i]).collect();
    Plain::of(img, shows, front, &clean, own, None)
}
impl Plain {
    /// `clean`: where nothing else is, nor beside it.
    pub fn of(img: &Img, shows: Vec<bool>, front: Vec<bool>, clean: &[bool], rim: f32, line: Option<Line>) -> Option<Plain> {
        // its colours, as they go over into each other, and what they are on the whole
        let code: Vec<[f32; 3]> = (0..clean.len()).into_par_iter().map(|i| if clean[i] { img.px[i] } else { [0.0; 3] }).collect();
        let slow = soft(&code, clean, img.w as i32, img.h as i32, SLOW);
        let n = clean.iter().filter(|v| **v).count();
        if n < 200 {
            return None;
        }
        let mean = [0, 1, 2].map(|k| clean.iter().zip(&img.px).filter(|x| *x.0).map(|x| x.1[k]).sum::<f32>() / n as f32);
        let add = slow.iter().map(|c| c.map_or([0.0; 3], |c| [0, 1, 2].map(|k| mean[k] - c[k]))).collect();
        Some(Plain { shows, front, add, mean, rim, line })
    }
    /// The picture as if it were of nearly one colour (`even`: how nearly, 0..1), with nothing in front of it; `k` times as large as the cells.
    pub fn without(&self, img: &Img, k: usize, even: f32) -> Img {
        let w = img.w / k;
        let px = (0..img.px.len())
            .into_par_iter()
            .map(|i| {
                let (x, y) = (i % img.w, i / img.w);
                if self.line.as_ref().is_some_and(|l| !l.side(y / k * w + x / k)) {
                    return img.px[i];
                }
                let a = self.between(w, x as f32 / k as f32, y as f32 / k as f32, k);
                let c = if self.front[y / k * w + x / k] { [0, 1, 2].map(|k| self.mean[k] - a[k]) } else { img.px[i] };
                [0, 1, 2].map(|k| c[k] + a[k] * even)
            })
            .collect();
        Img { w: img.w, h: img.h, px }
    }
    /// Places of a hole that can only be it: it is beside them on every side where anything is, or, where it is nearly everywhere around the hole, not something else on
    /// both sides.
    pub fn only(&self, hole: &[bool], w: i32, h: i32) -> Vec<bool> {
        let inside = |x: i32, y: i32| x >= 0 && y >= 0 && x < w && y < h;
        (0..w * h)
            .into_par_iter()
            .map(|i| {
                let beside = [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|(a, b)| {
                    let (mut x, mut y) = (i % w, i / w);
                    while inside(x, y) && hole[(y * w + x) as usize] {
                        (x, y) = (x + a, y + b)
                    }
                    let (u, v) = (x + a * 3, y + b * 3);
                    inside(u, v).then(|| (v * w + u) as usize).filter(|j| !hole[*j]).map(|j| self.shows[j] || self.front[j])
                });
                let not = beside.map(|v| v == Some(false));
                hole[i as usize] && beside.contains(&Some(true)) && if self.rim > 0.8 { !(not[0] && not[1] || not[2] && not[3]) } else { !not.contains(&true) }
            })
            .collect()
    }
    /// Ways on which each of these places comes from where it lies open: few of them.
    pub fn ways(&self, of: &[bool], w: i32, h: i32) -> Vec<Way> {
        let all: Vec<i32> = (0..w * h).filter(|i| of[*i as usize]).collect();
        let some: Vec<i32> = all.iter().step_by((all.len() / 2000).max(1)).copied().collect();
        let sets: Vec<(Way, Vec<u64>)> = (0..(2 * w / 3) * (2 * h / 3))
            .into_par_iter()
            .filter_map(|k| {
                let s = [(k % (2 * w / 3)) * 3 - w, (k / (2 * w / 3)) * 3 - h];
                let mut set = vec![0u64; some.len().div_ceil(64)];
                for (n, i) in some.iter().enumerate() {
                    let (x, y) = (i % w + s[0], i / w + s[1]);
                    if x >= 0 && y >= 0 && x < w && y < h && self.shows[(y * w + x) as usize] && !self.front[(y * w + x) as usize] {
                        set[n / 64] |= 1 << (n % 64)
                    }
                }
                set.iter().any(|v| *v != 0).then_some((s, set))
            })
            .collect();
        let mut left = vec![u64::MAX; some.len().div_ceil(64)];
        let mut o = vec![];
        while o.len() < 16 {
            let new = |set: &[u64]| set.iter().zip(&left).map(|(a, b)| (a & b).count_ones()).sum::<u32>();
            // (of those that give as much the nearest)
            let Some((s, set)) = sets.iter().max_by_key(|(s, set)| (new(set), -(s[0].abs() + s[1].abs()))) else { break };
            if new(set) == 0 {
                break;
            }
            o.push(*s);
            left.iter_mut().zip(set).for_each(|(a, b)| *a &= !b)
        }
        o
    }
    /// What is added at a place (in cells) of a picture of parts of cells, `k` a side.
    fn between(&self, w: usize, x: f32, y: f32, k: usize) -> [f32; 3] {
        let h = self.add.len() / w;
        let (x, y) = ((x + 0.5 / k as f32 - 0.5).clamp(0.0, w as f32 - 1.0), (y + 0.5 / k as f32 - 0.5).clamp(0.0, h as f32 - 1.0));
        let (a, b) = (x as usize, y as usize);
        let (u, v) = (x - a as f32, y - b as f32);
        let at = |a: usize, b: usize| self.add[b.min(h - 1) * w + a.min(w - 1)];
        let (p, q, r, s) = (at(a, b), at(a + 1, b), at(a, b + 1), at(a + 1, b + 1));
        [0, 1, 2].map(|c| (p[c] * (1.0 - u) + q[c] * u) * (1.0 - v) + (r[c] * (1.0 - u) + s[c] * u) * v)
    }
}
/// Whether something thin goes straight through a hole, across it and not along it. `spots`: cells around the hole where something lies in front of what is plain;
/// `thin`: whether something thin is at a place (cells), across this way.
fn through(spots: &[bool], hole: &[bool], away: &[i32], w: i32, h: i32, thin: &dyn Fn(f32, f32, [f32; 2]) -> bool) -> bool {
    // the places where it comes to the rim, small ones
    let mut seen = vec![false; spots.len()];
    let mut at: Vec<[f32; 2]> = vec![];
    for i in 0..spots.len() {
        if !spots[i] || seen[i] {
            continue;
        }
        seen[i] = true;
        let mut all = vec![i as i32];
        let mut next = 0;
        while next < all.len() {
            let (x, y) = (all[next] % w, all[next] / w);
            for (a, b) in (-1..=1).flat_map(|b| (-1..=1).map(move |a| (x + a, y + b))) {
                let j = (b * w + a) as usize;
                if a >= 0 && b >= 0 && a < w && b < h && spots[j] && !seen[j] {
                    seen[j] = true;
                    all.push(j as i32)
                }
            }
            next += 1
        }
        let near: Vec<&i32> = all.iter().filter(|i| away[**i as usize] <= 2).collect();
        if !near.is_empty() && all.len() <= 90 {
            let n = near.len() as f32;
            at.push([near.iter().map(|i| (**i % w) as f32 + 0.5).sum::<f32>() / n, near.iter().map(|i| (**i / w) as f32 + 0.5).sum::<f32>() / n])
        }
    }
    if at.len() > 8 {
        return false;
    }
    let straight = |p: [f32; 2], q: [f32; 2]| -> bool {
        let d = [q[0] - p[0], q[1] - p[1]];
        let len = d[0].hypot(d[1]);
        let dir = [d[0] / len, d[1] / len];
        let across = [-dir[1], dir[0]];
        let goes = |p: [f32; 2], s: f32| (1..=8).filter(|k| thin(p[0] + dir[0] * s * *k as f32, p[1] + dir[1] * s * *k as f32, across)).count() >= 7;
        if len < 4.0 || !goes(p, -1.0) || !goes(q, 1.0) {
            return false;
        }
        // how far the hole reaches across it
        let (mut a, mut b) = (0f32, 0f32);
        for i in (0..w * h).filter(|i| hole[*i as usize]) {
            let v = [(i % w) as f32 + 0.5 - p[0], (i / w) as f32 + 0.5 - p[1]];
            let d = v[0] * across[0] + v[1] * across[1];
            (a, b) = (a.min(d), b.max(d))
        }
        b - a > len / 3.0
    };
    (0..at.len()).any(|i| (i + 1..at.len()).any(|j| straight(at[i], at[j])))
}
/// How many cells it is to the next one of these (as a king walks).
pub fn distance(of: &[bool], w: i32, h: i32) -> Vec<i32> {
    let mut d: Vec<i32> = of.iter().map(|v| if *v { 0 } else { i32::MAX / 2 }).collect();
    let at = |x: i32, y: i32, d: &[i32]| if x >= 0 && y >= 0 && x < w && y < h { d[(y * w + x) as usize] } else { i32::MAX / 2 };
    for i in 0..w * h {
        let (x, y) = (i % w, i / w);
        let m = [(-1, 0), (-1, -1), (0, -1), (1, -1)].iter().map(|(a, b)| at(x + a, y + b, &d)).min().unwrap_or(0) + 1;
        d[i as usize] = d[i as usize].min(m)
    }
    for i in (0..w * h).rev() {
        let (x, y) = (i % w, i / w);
        let m = [(1, 0), (1, 1), (0, 1), (-1, 1)].iter().map(|(a, b)| at(x + a, y + b, &d)).min().unwrap_or(0) + 1;
        d[i as usize] = d[i as usize].min(m)
    }
    d
}
/// The mean of these cells around each (three times over squares of `r` cells to each side).
pub fn soft(v: &[[f32; 3]], of: &[bool], w: i32, h: i32, r: i32) -> Vec<Option<[f32; 3]>> {
    let mut a: Vec<[f32; 4]> = v.iter().zip(of).map(|(c, o)| if *o { [c[0], c[1], c[2], 1.0] } else { [0.0; 4] }).collect();
    for _ in 0..3 {
        for (n, m, along, across) in [(h, w, 1, w), (w, h, w, 1)] {
            let mut o = vec![[0f32; 4]; a.len()];
            for line in 0..n {
                let at = |i: i32| (line * across + i * along) as usize;
                let mut s = [0f32; 4];
                for i in -r..m {
                    if i + r < m { let c = a[at(i + r)]; (0..4).for_each(|k| s[k] += c[k]) }
                    if i - r > 0 { let c = a[at(i - r - 1)]; (0..4).for_each(|k| s[k] -= c[k]) }
                    if i >= 0 { o[at(i)] = s.map(|v| v / (2 * r + 1) as f32) }
                }
            }
            a = o
        }
    }
    a.iter().map(|c| (c[3] > 0.02).then(|| [c[0] / c[3], c[1] / c[3], c[2] / c[3]])).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    const W: usize = 160;
    const H: usize = 120;
    /// What is found plain around a hole in a picture.
    fn around(hole: &dyn Fn(f32, f32) -> bool, px: &dyn Fn(f32, f32) -> [f32; 3]) -> Option<Plain> {
        let hash = |a: f32, b: f32| ((a * 12.9898 + b * 78.233).sin() * 43758.547).fract().abs();
        let of = |k: usize| Img { w: W * k, h: H * k, px: (0..W * H * k * k).map(|i| { let (x, y) = (((i % (W * k)) as f32 + 0.5) / k as f32, ((i / (W * k)) as f32 + 0.5) / k as f32); px(x, y).map(|v| v + (hash(x, y) - 0.5) * 0.01) }).collect() };
        let h: Vec<bool> = (0..W * H).map(|i| hole((i % W) as f32 + 0.5, (i / W) as f32 + 0.5)).collect();
        find(&of(1), &of(4), 4, &h, &h)
    }
    /// The same of a sky that is bluer above, with something thin and dark in it.
    fn sky(hole: &dyn Fn(f32, f32) -> bool, dark: &dyn Fn(f32, f32) -> bool) -> Option<Plain> {
        around(hole, &|x, y| if dark(x, y) { [0.2, 0.17, 0.15] } else { let t = y / H as f32; [0.35 + 0.35 * t, 0.5 + 0.2 * t, 0.75 + 0.1 * t] })
    }
    /// Twigs in front of a sky are in front of it, and it is plain between them; where they are nothing is copied from. A pattern is not plain.
    #[test]
    fn a_sky_is_plain_behind_twigs() {
        let hole = |x: f32, y: f32| (x - 60.0).hypot(y - 50.0) < 22.0;
        let twig = |x: f32, y: f32| x < 92.0 && ((x + y * 0.4 + 4.0 * (y * 0.23).sin()).rem_euclid(13.0) < 0.9 || (y - x * 0.3 + 5.0 * (x * 0.19).sin()).rem_euclid(17.0) < 0.9);
        let p = sky(&hole, &twig).expect("a sky is not plain");
        let clean: Vec<bool> = (0..W * H).map(|i| p.shows[i] && !p.front[i]).collect();
        let share = |f: &dyn Fn(usize) -> bool, v: &[bool]| (0..W * H).filter(|i| f(*i) && v[*i]).count() as f32 / (0..W * H).filter(|i| f(*i)).count() as f32;
        let (left, right) = (|i: usize| i % W < 88 && !hole((i % W) as f32 + 0.5, (i / W) as f32 + 0.5), |i: usize| i % W > 98);
        assert!(share(&right, &clean) > 0.95, "{} of the sky", share(&right, &clean));
        assert!(share(&left, &clean) < 0.15, "{} is copied from between twigs", share(&left, &clean));
        assert!(share(&left, &p.shows) > 0.6, "{} of it shows between twigs", share(&left, &p.shows));
        // bricks
        let p = sky(&hole, &|x, y| (y % 4.0) < 1.0 || ((x + (y / 4.0).floor() * 5.0) % 10.0) < 1.0);
        assert!(p.is_none(), "bricks are plain")
    }
    /// A bird on a wire: the wire goes on behind it, and that is not left to what is plain. A wire that a stroke goes along is gone.
    #[test]
    fn a_wire_goes_on_behind_a_bird() {
        let wire = |x: f32, y: f32| (y - 50.0 - x * 0.1).abs() < 0.6;
        assert!(sky(&|x, y| (x - 60.0).hypot(y - 54.0) < 12.0, &wire).is_none(), "behind a bird");
        assert!(sky(&|x, y| x > 30.0 && x < 110.0 && (y - 50.0 - x * 0.1).abs() < 4.0, &wire).is_some(), "along it")
    }
    /// The edge of a cloud that goes through a hole is not plain, however soft it is; a sky that becomes lighter to one side as much is.
    #[test]
    fn the_edge_of_a_cloud_is_no_slope() {
        let hole = |x: f32, y: f32| (x - 60.0).hypot(y - 60.0) < 26.0;
        let of = |v: f32| [v, v + 0.05, v + 0.1];
        assert!(around(&hole, &|x, _| { let t = ((x - 40.0) / 40.0).clamp(0.0, 1.0); of(0.45 + 0.2 * t * t * (3.0 - 2.0 * t)) }).is_none(), "the edge of a cloud");
        assert!(around(&hole, &|x, _| of(0.45 + 0.2 * (x - 31.0) / 58.0)).is_some(), "a slope")
    }
}
