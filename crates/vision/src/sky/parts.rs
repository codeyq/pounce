//! What is said to be sky lies in pieces, and one of them is the open sky: even, sure, up to the upper edge. The others are held against it:
//! - `shade`: what is dark and brown where the sky is bright and blue;
//! - `sure`: a piece of which nothing is sure is none, and where no piece is there is no sky at all (the roof of a tent, snow and leaves in the sun);
//! - `built`: what is rougher than the open sky, or warmer, beyond an edge that is sharp and straight is a wall; what stands by itself beside it in colours that it has nowhere is a pane;
//! - `under`: what lies below the land at which the open sky ends is a lake that shows it, snow, a white house; unless it changes on downwards as the open sky does (behind a roof, a cliff, a bridge);
//! - `ends`: an even sky ends at the first step, where what lies beyond it is not sure.
use super::look::{Small, boxed};
use super::panes::{Palette, closed};
use crate::frames::Picture;

/// Nine tenths of a piece are less sure than this: it is none, unless it lies beside one that is. The second: of a piece that is a quarter of the picture, and no rougher than `ROUGH`.
const SURE: [f32; 2] = [0.82, 0.65];
const ROUGH: f32 = 0.025;
/// How near (shares of the longer side) and how like it a piece has to be to go with one that is sure: between leaves, behind bars; further off it has to be liker.
const BESIDE: [(f32, f32); 2] = [(0.025, 0.15), (0.08, 0.06)];
/// From one place to the next within the open sky, less.
const STEP: f32 = 0.02;
/// So much warmer than the open sky (more red than blue) is a wall in the sun.
const WARM: f32 = 0.35;
/// So far from all colours of the open sky, at least, is another.
const OTHER: f32 = 0.1;
/// Land is so thick at least (share of the longer side): what is thinner is a bar, a wire, a twig.
const LAND: f32 = 0.018;
/// A sky changes by so much in the height of the picture, at least, that it can be told where it goes on.
const STEEP: f32 = 0.2;
/// So light is the sky by day, at least.
const DAY: f32 = 0.35;
/// Over three places a sky that is even changes by less.
const EVEN: f32 = 0.03;

fn beside(i: usize, w: usize, h: usize, mut f: impl FnMut(usize)) {
    let (x, y) = (i % w, i / w);
    if x > 0 { f(i - 1) }
    if x + 1 < w { f(i + 1) }
    if y > 0 { f(i - w) }
    if y + 1 < h { f(i + w) }
}
/// What a share `k` of some numbers is below.
fn below(mut v: Vec<f32>, k: f32) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let i = ((v.len() - 1) as f32 * k) as usize;
    *v.select_nth_unstable_by(i, f32::total_cmp).1
}
/// Places that hang together, of those that `is`, in the order of the uppermost of each.
fn pieces(w: usize, h: usize, is: impl Fn(usize) -> bool) -> Vec<Vec<usize>> {
    let mut seen = vec![false; w * h];
    let mut out = vec![];
    for i in 0..w * h {
        if seen[i] || !is(i) {
            continue;
        }
        seen[i] = true;
        let (mut at, mut k) = (vec![i], 0);
        while let Some(j) = at.get(k).copied() {
            k += 1;
            beside(j, w, h, |q| if !seen[q] && is(q) { seen[q] = true; at.push(q) })
        }
        out.push(at)
    }
    out
}
struct Seen<'a> {
    c: &'a [[f32; 3]],
    w: usize,
    h: usize,
    soft: [Vec<f32>; 3],
    /// How rough the picture itself is at every place.
    grain: Vec<f32>,
}
impl Seen<'_> {
    fn new<'a>(c: &'a [[f32; 3]], w: usize, h: usize, grain: Vec<f32>) -> Seen<'a> {
        Seen { c, w, h, soft: std::array::from_fn(|k| boxed(&c.iter().map(|c| c[k]).collect::<Vec<_>>(), w, h, 1, 1)), grain }
    }
    /// How much two places differ.
    fn off(&self, i: usize, j: usize) -> f32 {
        (0..3).map(|k| (self.soft[k][i] - self.soft[k][j]).abs()).fold(0.0, f32::max)
    }
    /// A share of the longer side, in places.
    fn far(&self, k: f32, least: usize) -> usize {
        ((self.w.max(self.h) as f32 * k).round() as usize).max(least)
    }
    fn warm(&self, at: &[usize]) -> f32 {
        at.iter().map(|i| self.c[*i][0] - self.c[*i][2]).sum::<f32>() / at.len().max(1) as f32
    }
    fn rough(&self, at: &[usize]) -> f32 {
        below(at.iter().map(|i| self.grain[*i]).collect(), 0.5)
    }
}
/// How far a pixel is from the mean of those beside it, at every place of the small picture: grain, joints, leaves.
fn grain(p: &Picture, w: usize, h: usize) -> Vec<f32> {
    let (pw, ph) = (p.w as usize, p.h as usize);
    let l: Vec<f32> = p.bgra.as_chunks::<4>().0.iter().map(|c| (0.0722 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.2126 * c[2] as f32) / 255.0).collect();
    let mut o = vec![[0f32; 2]; w * h];
    for y in 1..ph - 1 {
        for x in 1..pw - 1 {
            let i = y * pw + x;
            let k = &mut o[(y * h / ph) * w + x * w / pw];
            k[0] += (l[i] - 0.25 * (l[i - 1] + l[i + 1] + l[i - pw] + l[i + pw])).abs();
            k[1] += 1.0
        }
    }
    o.iter().map(|k| k[0] / k[1].max(1.0)).collect()
}
/// Takes out of what is said of every place of a small picture what only looks like sky.
pub fn out(pic: &Picture, s: &Small, p: &mut [f32]) {
    if !p.iter().any(|v| *v > 0.5) {
        return;
    }
    let l = Seen::new(&s.c, s.w, s.h, grain(pic, s.w, s.h));
    shade(&l, p);
    sure(&l, p);
    built(&l, p);
    under(&l, p);
    ends(&l, p)
}
/// By day, in a bright blue sky, nothing is dark and brown: that is wood, rock, the inside of a barn. (At dusk it is the other way round: what is dark in the sky is blue, and what is
/// bright in it is warm.)
fn shade(l: &Seen, p: &mut [f32]) {
    let n = p.len();
    let [r, g, b] = &l.soft;
    let light = |i: usize| 0.2126 * r[i] + 0.7152 * g[i] + 0.0722 * b[i];
    let day = (0..n).filter(|i| p[*i] > 0.8 && light(*i) > DAY && b[*i] > r[*i] + 0.08).count();
    if day * 25 < n {
        return;
    }
    for i in 0..n {
        let k = light(i);
        if k < 0.28 && r[i] - b[i] > 0.25 * k.max(0.02) {
            p[i] = p[i].min(0.02)
        }
    }
}
fn sure(l: &Seen, p: &mut [f32]) {
    let (w, h, n) = (l.w, l.h, p.len());
    let all = pieces(w, h, |i| p[i] > 0.5);
    let mut of = vec![None; n];
    all.iter().enumerate().for_each(|(k, v)| v.iter().for_each(|i| of[*i] = Some(k)));
    let mut keep: Vec<bool> = all
        .iter()
        .map(|v| {
            let large = if l.rough(v) > ROUGH { 0.0 } else { ((v.len() as f32 / n as f32 - 0.05) / 0.2).clamp(0.0, 1.0) };
            // (of a sky that is seen through leaves everywhere a quarter is even)
            (v.len() * 100 < n || v.iter().filter(|i| l.grain[**i] < ROUGH).count() * 4 >= v.len()) && below(v.iter().map(|i| p[*i]).collect(), 0.9) >= SURE[0] + (SURE[1] - SURE[0]) * large
        })
        .collect();
    // from those outwards: how far, and from which place
    let [near, reach] = BESIDE.map(|(k, _)| l.far(k, 3));
    let mut from: Vec<Option<(usize, usize)>> = vec![None; n];
    let mut todo: std::collections::VecDeque<usize> = (0..n).filter(|i| of[*i].is_some_and(|k: usize| keep[k])).collect();
    todo.iter().for_each(|i| from[*i] = Some((0, *i)));
    while let Some(i) = todo.pop_front() {
        let Some((d, own)) = from[i].filter(|f| f.0 < reach) else { continue };
        let mut found = vec![];
        beside(i, w, h, |q| match of[q] {
            Some(k) if !keep[k] => if l.off(q, own) < BESIDE[(d >= near) as usize].1 { found.push(k) },
            _ => if from[q].is_none() {
                from[q] = Some((d + 1, own));
                todo.push_back(q)
            },
        });
        for k in found {
            if !std::mem::replace(&mut keep[k], true) {
                all[k].iter().for_each(|q| from[*q] = Some((0, *q)));
                todo.extend(&all[k])
            }
        }
    }
    for i in 0..n {
        if of[i].is_some_and(|k| !keep[k]) || from[i].is_none_or(|f| f.0 > near) { p[i] = p[i].min(0.04) }
    }
}
/// Whether so many of some places lie on one line, two, three, and not all of them level: the edge of a layer of clouds can be.
fn straight(v: &[[f32; 2]], least: f32, shares: [f32; 3]) -> bool {
    const NEAR: f32 = 1.1;
    let mut left = v.to_vec();
    let mut upright = 0;
    for share in shares {
        let m = left.len();
        if m <= 8 {
            return false;
        }
        // (pairs of them, always the same)
        let line = |k: usize| -> Option<[f32; 3]> {
            let (a, b) = (left[k * 7919 % m], left[(k * 104_729 + m / 2) % m]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let far = dx.hypot(dy);
            (far >= least).then(|| [dy / far, -dx / far, (a[1] * dx - a[0] * dy) / far])
        };
        let on = |g: &[f32; 3], q: &[f32; 2]| (q[0] * g[0] + q[1] * g[1] + g[2]).abs() < NEAR;
        let best = (0..160).filter_map(line).map(|g| (left.iter().filter(|q| on(&g, q)).count(), g)).max_by_key(|x| x.0);
        let Some((many, g)) = best else { return false };
        if g[0].abs() >= 0.2 { upright += many }
        left.retain(|q| !on(&g, q));
        if (v.len() - left.len()) as f32 >= share * v.len() as f32 && upright * 5 >= v.len() {
            return true;
        }
    }
    false
}
/// The open sky: which places are it, its colours, how warm and how rough it is.
struct Open {
    at: Vec<bool>,
    palette: Palette,
    warm: f32,
    rough: f32,
}
fn open(l: &Seen, p: &[f32]) -> Option<Open> {
    struct Part {
        at: Vec<usize>,
        sure: f32,
        rough: f32,
        warm: f32,
        top: bool,
    }
    let (w, h, n) = (l.w, l.h, p.len());
    // (not along an edge: on one that leans a way leads from either side to the other without a step)
    let calm: Vec<bool> = (0..n).map(|i| { let mut most = 0f32; beside(i, w, h, |q| most = most.max(l.off(i, q))); most < STEP }).collect();
    let parts: Vec<Part> = pieces(w, h, |i| p[i] > 0.8 && calm[i]).into_iter().filter(|v| v.len() * 100 >= n).map(|at| Part { sure: below(at.iter().map(|i| p[*i]).collect(), 0.9), rough: l.rough(&at), warm: l.warm(&at), top: at[0] < w, at }).collect();
    let worth = |q: &Part| if q.sure >= 0.9 && q.at.len() * 25 >= n { q.at.len() as f32 * if q.top { 1.0 } else { 0.3 } * (-2.0 * q.warm).exp() / (q.rough + 0.002) } else { 0.0 };
    let best = parts.iter().max_by(|a, b| worth(a).total_cmp(&worth(b))).filter(|q| worth(q) > 0.0)?;
    // with what is as high, as sure and as even: clouds
    let all: Vec<usize> = parts.iter().filter(|q| std::ptr::eq(*q, best) || q.sure >= 0.95 && q.top && q.rough < 1.4 * best.rough && q.warm < best.warm + WARM).flat_map(|q| q.at.iter().copied()).collect();
    let mut at = vec![false; n];
    all.iter().for_each(|i| at[*i] = true);
    Some(Open { at, palette: Palette::of(&all.iter().map(|i| l.c[*i]).collect::<Vec<_>>()), warm: best.warm, rough: best.rough })
}
fn built(l: &Seen, p: &mut [f32]) {
    let (w, h, n) = (l.w, l.h, p.len());
    let Some(sky) = open(l, p) else { return };
    // how far from all of its colours a place is, also without twigs and bars; rows in which it is seen
    let plain = closed(l.c, w, h);
    let off: Vec<f32> = (0..n).map(|i| sky.palette.off(&std::array::from_fn(|k| l.soft[k][i])).min(sky.palette.off(&plain[i]))).collect();
    let limit = (3.5 * sky.palette.spread).max(OTHER);
    let level: Vec<bool> = (0..h).map(|y| sky.at[y * w..(y + 1) * w].iter().filter(|o| **o).count() * 20 > w).collect();
    let at = |x: i32, y: i32| (x >= 0 && y >= 0 && x < w as i32 && y < h as i32).then(|| y as usize * w + x as usize);
    let mut out = vec![false; n];
    // (what is sky, what is half said to be, and once more: what a wall joined to the sky stands by itself when the wall is gone)
    for said in [0.5, 0.2, 0.5] {
        // what has colours that the open sky has nowhere, with the joints between
        let mut other: Vec<bool> = (0..n).map(|i| p[i] > said && !sky.at[i] && off[i] > limit).collect();
        for wider in [true, true, false, false] {
            let was = other.clone();
            (0..n).filter(|i| was[*i] == wider).for_each(|i| beside(i, w, h, |q| other[q] = wider))
        }
        (0..n).for_each(|i| other[i] &= !sky.at[i] && off[i] > 0.5 * limit);
        let parts = pieces(w, h, |i| other[i]);
        let mut of = vec![usize::MAX; n];
        parts.iter().enumerate().for_each(|(k, v)| v.iter().for_each(|i| of[*i] = k));
        for (k, v) in parts.iter().enumerate() {
            if v.len() < (n / 1400).max(12) || v.iter().filter(|i| p[**i] > 0.5).count() * 2 < v.len() {
                continue;
            }
            // its outline: beyond it is sky, the open sky, the open sky beyond a step
            let (mut sides, mut by_sky, mut steps, mut upright, mut edge) = (0, 0, 0, 0, vec![]);
            for i in v {
                let (x, y) = ((i % w) as i32, (i / w) as i32);
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let beyond = |d: i32| at(x + d * dx, y + d * dy);
                    if beyond(1).is_some_and(|j| of[j] == k) || beyond(1).is_none() && dy < 0 {
                        continue;
                    }
                    let way = || (1..=4).map_while(beyond).take_while(|j| of[*j] != k);
                    sides += 1;
                    by_sky += way().any(|j| p[j] > 0.5) as usize;
                    if way().any(|j| sky.at[j]) {
                        edge.push([x as f32 + 0.5 * dx as f32, y as f32 + 0.5 * dy as f32]);
                        upright += dx.unsigned_abs() as usize;
                        if let [Some(a), Some(b), Some(c), Some(d)] = [-5, -2, 3, 6].map(|d| beyond(d).map(|j| l.c[j])) {
                            // (more than what changes on both sides anyway)
                            let jump = (0..3).map(|k| (c[k] - b[k] - 5.0 / 6.0 * ((b[k] - a[k]) + (d[k] - c[k]))).abs()).fold(0.0, f32::max);
                            steps += (jump > 0.05) as usize
                        }
                    }
                }
            }
            let share = |a: usize, k: f32| a as f32 >= k * sides as f32;
            let (rough, warm) = (l.rough(v), l.warm(v) > sky.warm + WARM);
            let (much, brown) = (rough > (2.0 * sky.rough).max(0.007), warm && l.warm(v) > 0.1);
            let (y0, y1) = v.iter().fold((h, 0), |a, i| (a.0.min(i / w), a.1.max(i / w)));
            // (as long as it is high, if not as its outline)
            let along = share(edge.len(), if warm { 0.12 } else { 0.35 }) || warm && upright * 5 >= (y1 - y0) * 4;
            let rougher = rough > (1.3 * sky.rough).max(sky.rough + 0.001);
            // (it stands on something, and a cloud does not)
            let wall = || (much || brown || warm && rougher) && share(sides - by_sky, 0.15) && along && steps * 5 >= edge.len() * 3 && straight(&edge, 0.12 * w.min(h) as f32, if rougher { [0.6, 0.75, 0.75] } else { [0.7, 0.85, 0.9] });
            // (beside a house there may be a cloud up to the upper edge, but none that is brown or rough)
            // (what is cut out of the sky as with scissors all around, cloth or a sign, may have more of it beside it)
            let cut = edge.len() >= 12 && steps * 20 >= edge.len() * 19;
            let pane = || !share(by_sky, if cut { 0.45 } else { 0.25 }) && if brown || much { v.len() * 12 < n } else { v.len() * 30 < n && v[0] >= w } && v.iter().filter(|i| level[**i / w]).count() * 10 >= v.len() * 7;
            if pane() || wall() {
                v.iter().for_each(|i| out[*i] = true)
            }
        }
        (0..n).filter(|i| out[*i]).for_each(|i| p[i] = p[i].min(0.02))
    }
    // with what is left around them
    for _ in 0..3 {
        let was = out.clone();
        for i in (0..n).filter(|i| !was[*i] && !sky.at[*i]) {
            let mut k = (0, 0);
            beside(i, w, h, |q| if was[q] { k.0 += 1 } else if sky.at[q] { k.1 += 1 });
            if k.0 > k.1 && (p[i] < 0.5 || off[i] > 0.5 * limit) {
                out[i] = true;
                p[i] = p[i].min(0.02)
            }
        }
    }
}
/// How a sky without clouds changes from above to below: in every colour what it begins with and by how much in the height of the picture, and how far it is from that.
struct Slope {
    from: [f32; 3],
    by: [f32; 3],
    off: f32,
    rough: f32,
}
impl Slope {
    fn of(l: &Seen, at: &[usize]) -> Option<Slope> {
        // (not along its edge, where it is mixed with what is beside it)
        let mut is = vec![0f32; l.c.len()];
        at.iter().for_each(|i| is[*i] = 1.0);
        let full = boxed(&is, l.w, l.h, 2, 2);
        let inner: Vec<usize> = at.iter().copied().filter(|i| full[*i] > 0.999).collect();
        let at = if inner.len() * 4 >= at.len() { &inner[..] } else { at };
        let n = at.len() as f32;
        let y = |i: usize| (i / l.w) as f32 / l.h as f32;
        let my = at.iter().map(|i| y(*i)).sum::<f32>() / n.max(1.0);
        let wide = at.iter().map(|i| (y(*i) - my).powi(2)).sum::<f32>();
        if at.len() < 12 || wide <= 1e-6 * n {
            return None;
        }
        let mean: [f32; 3] = std::array::from_fn(|k| at.iter().map(|i| l.soft[k][*i]).sum::<f32>() / n);
        let by: [f32; 3] = std::array::from_fn(|k| at.iter().map(|i| (y(*i) - my) * (l.soft[k][*i] - mean[k])).sum::<f32>() / wide);
        let from: [f32; 3] = std::array::from_fn(|k| mean[k] - by[k] * my);
        let off = below(at.iter().map(|i| (0..3).map(|k| (l.soft[k][*i] - from[k] - by[k] * y(*i)).abs()).fold(0.0, f32::max)).collect(), 0.9);
        Some(Slope { from, by, off, rough: l.rough(at) })
    }
    /// These places go on with it: behind a roof, a cliff, a bridge the sky changes on as it did above. What shows it upside down (water), or is white by itself (snow, a wall), does not.
    fn goes_on_in(&self, l: &Seen, at: &[usize]) -> bool {
        let dot = |a: &[f32; 3], b: &[f32; 3]| (0..3).map(|k| a[k] * b[k]).sum::<f32>();
        let steep = dot(&self.by, &self.by).sqrt();
        // (one that is the same everywhere says nothing)
        if steep < STEEP || self.off > 0.035 {
            return false;
        }
        let Some(own) = Slope::of(l, at) else { return false };
        let along = dot(&self.by, &own.by) / (steep * steep);
        let far = (0..3).map(|k| (at.iter().map(|i| l.soft[k][*i] - self.from[k] - self.by[k] * (i / l.w) as f32 / l.h as f32).sum::<f32>() / at.len() as f32).abs()).fold(0.0, f32::max);
        (0.35..2.2).contains(&along) && far < 0.08 && own.off < 0.06 && own.rough < (2.0 * self.rough).max(0.012)
    }
    /// The places of a piece that go on with it, where they end at an edge: what lies beyond is something else, and not a little more or less of the same.
    fn through(&self, l: &Seen, at: &[usize]) -> Vec<usize> {
        let (w, h, n) = (l.w, l.h, l.c.len());
        let mut of = vec![false; n];
        at.iter().for_each(|i| of[*i] = true);
        let far = |i: usize| (0..3).map(|k| (l.soft[k][i] - self.from[k] - self.by[k] * (i / w) as f32 / h as f32).abs()).fold(0.0, f32::max);
        let like: Vec<bool> = (0..n).map(|i| of[i] && far(i) < 0.1).collect();
        let mut all = vec![];
        for v in pieces(w, h, |i| like[i]).into_iter().filter(|v| v.len() >= 24 && self.goes_on_in(l, v)) {
            // with what lies around it: the nearer half is the edge itself, the other is beyond
            let (mut own, mut last) = (vec![false; n], v.clone());
            v.iter().for_each(|i| own[*i] = true);
            let (mut edge, mut beyond): (Vec<usize>, Vec<f32>) = (vec![], vec![]);
            for k in 0..4 {
                let mut next = vec![];
                last.iter().for_each(|i| beside(*i, w, h, |q| if of[q] && !own[q] { own[q] = true; next.push(q) }));
                if k < 2 { edge.extend(&next) } else { beyond.extend(next.iter().map(|i| far(*i))) }
                last = next
            }
            if below(beyond, 0.5) >= 0.16 {
                all.extend(v);
                all.extend(edge)
            }
        }
        all
    }
}
fn under(l: &Seen, p: &mut [f32]) {
    let (w, h, n) = (l.w, l.h, p.len());
    let all = pieces(w, h, |i| p[i] > 0.5);
    let up = |v: &[usize]| v.iter().filter(|i| **i < w).count() * 30 >= w && v.len() * 50 >= n;
    let mut open = vec![false; n];
    all.iter().filter(|v| up(v)).flatten().for_each(|i| open[*i] = true);
    let seen = open.contains(&true);
    let slope = Slope::of(l, &(0..n).filter(|i| open[*i]).collect::<Vec<_>>());
    let mut out = vec![false; n];
    for v in all.iter().filter(|v| !up(v) && v.len() >= 12) {
        // (along the lower edge and nowhere at the upper one)
        if v[0] >= w && v.iter().filter(|i| **i >= n - w).count() * 3 >= w {
            v.iter().for_each(|i| out[*i] = true);
            continue;
        }
        if !seen {
            continue;
        }
        let mut first = vec![h; w];
        v.iter().for_each(|i| first[i % w] = first[i % w].min(i / w));
        // in every column: how far below the open sky, and how much unlike it, lighter (green: what there is most of in light)
        let (mut land, mut unlike, mut lighter) = (vec![], vec![], vec![]);
        for x in (0..w).filter(|x| first[*x] < h) {
            if let Some(y) = (0..first[x]).rev().find(|y| open[y * w + x]) {
                let (a, b) = (y.saturating_sub(1) * w + x, (first[x] + 1).min(h - 1) * w + x);
                land.push((first[x] - y - 1) as f32);
                unlike.push(l.off(a, b));
                lighter.push(l.soft[1][b] - l.soft[1][a])
            }
        }
        let wide = first.iter().filter(|y| **y < h).count();
        let thick = land.iter().filter(|g| **g >= l.far(LAND, 3) as f32).count();
        // (below a bridge the sky goes on, and water is darker than the sky that it shows)
        let goes_on = below(land, 0.5) < 0.08 * h as f32 && below(unlike, 0.5) < 0.06 && below(lighter, 0.5) > -0.012;
        let level = v.iter().filter(|i| open[**i / w * w..(**i / w + 1) * w].iter().filter(|o| **o).count() * 20 > w).count();
        if thick * 10 < wide * 6 || goes_on || slope.as_ref().is_some_and(|s| s.goes_on_in(l, v)) {
            v.iter().for_each(|i| open[*i] = true)
        } else if level * 20 < v.len() * 7 {
            // (through the arches of a bridge that itself was taken for sky)
            let through = slope.as_ref().map_or(vec![], |s| s.through(l, v));
            through.iter().for_each(|i| open[*i] = true);
            v.iter().filter(|i| !open[**i]).for_each(|i| out[*i] = true)
        }
    }
    for _ in 0..4 {
        let was = out.clone();
        (0..n).filter(|i| was[*i]).for_each(|i| beside(i, w, h, |q| out[q] |= !open[q]))
    }
    (0..n).filter(|i| out[*i]).for_each(|i| p[i] = p[i].min(0.03))
}
fn ends(l: &Seen, p: &mut [f32]) {
    let (w, h, n) = (l.w, l.h, p.len());
    // (twigs and bars are told in the whole picture: here it is looked at without them)
    let c = closed(l.c, w, h);
    let l = &Seen::new(&c, w, h, vec![]);
    // the upper part of every large piece; how much the sky changes by itself
    let (mut from, mut steps) = (vec![], vec![]);
    for v in pieces(w, h, |i| p[i] > 0.5).iter().filter(|v| v.len() * 50 >= n) {
        let half = below(v.iter().map(|i| p[*i]).collect(), 0.5);
        let (y0, y1) = v.iter().fold((h, 0), |a, i| (a.0.min(i / w), a.1.max(i / w)));
        for i in v.iter().copied().filter(|i| p[*i] >= half) {
            if i / w <= y0 + (y1 - y0) / 3 { from.push(i) }
            if i % w + 3 < w && i + 3 * w < n && p[i + 3] >= half && p[i + 3 * w] >= half { steps.push(l.off(i, i + 3).max(l.off(i, i + 3 * w))) }
        }
    }
    let most = 0.012 + 2.5 * below(steps, 0.5);
    if from.is_empty() || most > EVEN {
        return;
    }
    let mut sky = vec![false; n];
    from.iter().for_each(|i| sky[*i] = true);
    let mean: [f32; 3] = std::array::from_fn(|k| from.iter().map(|i| c[*i][k]).sum::<f32>() / from.len() as f32);
    let (hi, lo) = mean.iter().fold((0f32, 1f32), |a, v| (a.0.max(*v), a.1.min(*v)));
    let sure = below(p.iter().copied().filter(|v| *v > 0.5).collect(), 0.5);
    if hi - lo < 0.06 && lo > 0.5 && sure < 0.95 {
        // a white sky that is itself not sure, over snow: down every column by itself, or a single gap in the line lets all of it in
        for x in 0..w {
            let mut above: Option<[f32; 3]> = None;
            for i in (0..h).map(|y| y * w + x).filter(|i| p[*i] > 0.2) {
                let c: [f32; 3] = std::array::from_fn(|k| l.soft[k][i]);
                match above {
                    Some(a) if (0..3).all(|k| (c[k] - a[k]).abs() < most) => above = Some(std::array::from_fn(|k| a[k] + (c[k] - a[k]) / 3.0)),
                    None if sky[i] => above = Some(c),
                    _ => continue,
                }
                sky[i] = true
            }
        }
        // (the line goes on from one column to the next)
        let last: Vec<f32> = (0..w).map(|x| (0..h).rev().find(|y| sky[y * w + x]).unwrap_or(0) as f32).collect();
        for x in 0..w {
            let line = below(last[x.saturating_sub(6)..(x + 7).min(w)].to_vec(), 0.5) as usize + 1;
            (line.min(h)..h).for_each(|y| sky[y * w + x] = false)
        }
    } else {
        while let Some(i) = from.pop() {
            beside(i, w, h, |q| {
                // (over three places: a soft step is one)
                let back = (3 * i).checked_sub(2 * q).filter(|b| *b < n && (b / w == q / w || b % w == q % w) && sky[*b]);
                if !sky[q] && p[q] > 0.2 && l.off(back.unwrap_or(i), q) < most {
                    sky[q] = true;
                    from.push(q)
                }
            })
        }
    }
    let mut last = vec![0; w];
    (0..n).filter(|i| sky[*i]).for_each(|i| last[i % w] = i / w);
    // what was not come to, and is unlike the sky around it
    let is: Vec<f32> = sky.iter().map(|v| *v as u8 as f32).collect();
    let r = l.far(0.036, 3);
    let (edge, own) = (boxed(&is, w, h, 2, 2), boxed(&is, w, h, r, r));
    let sum = |f: &dyn Fn(f32) -> f32| -> [Vec<f32>; 3] { std::array::from_fn(|k| boxed(&(0..n).map(|i| is[i] * f(l.soft[k][i])).collect::<Vec<_>>(), w, h, r, r)) };
    let (mean, square) = (sum(&|v| v), sum(&|v| v * v));
    for i in 0..n {
        // (not the very edge; and clouds have sky below them)
        if sky[i] || p[i] < 0.05 || own[i] < 0.02 || edge[i] > 0.3 || i / w < last[i % w] {
            continue;
        }
        let m: [f32; 3] = std::array::from_fn(|k| mean[k][i] / own[i]);
        let least = 0.03 * (0.4 + 0.6 * (m[1] / 0.5).min(1.0));
        let far = (0..3).map(|k| (l.soft[k][i] - m[k]).abs() / (3.0 * (square[k][i] / own[i] - m[k] * m[k]).max(0.0).sqrt()).max(least)).fold(0.0, f32::max);
        let q = p[i].clamp(0.004, 0.996);
        let e = (q / (1.0 - q)).ln() - 4.0 * ((far - 1.0) / 0.5).clamp(0.0, 1.0) * ((0.95 - q) / 0.1).clamp(0.0, 1.0);
        p[i] = 1.0 / (1.0 + (-e).exp())
    }
}
