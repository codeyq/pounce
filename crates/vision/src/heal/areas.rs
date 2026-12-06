//! A hole filled with areas of the picture that are copied as a whole: few of them, joined where both sides agree, so that the edge of a lawn, a wall and a horizon go on
//! through it. Which ways there are is seen in the picture itself: what it has again and again at the same distance (He, Sun, "Statistics of patch offsets for image
//! completion", ECCV 2012), and what patches found (`super::solve`). Which place takes which way is a cut through a graph (Boykov, Veksler, Zabih, "Fast approximate energy
//! minimization via graph cuts", PAMI 23 (2001); Pritch and others, "Shift-map image editing", ICCV 2009).
use super::cut::Cut;
use super::fill::{Img, R, apart};
use crate::fit::Rng;
use rayon::prelude::*;

pub type Way = [i32; 2];
/// Where nothing can be copied from.
const NEVER: f32 = 1e4;
/// What it costs to copy what stands out.
const ODD: f32 = 0.06;
/// What it costs to fill a place with what is beside it on no side: a piece of a road in a pavement is smooth, and has no seams, and is no pavement.
const OTHER: f32 = 0.6;
/// How many cells beyond the hole have to agree as well.
const RIM: i32 = 2;

/// The grid, what is to be filled and where nothing is taken from.
pub struct Grid<'a> {
    pub img: &'a Img,
    pub hole: &'a [bool],
    pub taken: &'a [bool],
    /// How much what is there stands out: a sign on a wall. Such things are not made twice.
    pub odd: Vec<f32>,
    /// The mean of what is around every place, and of the hole what it goes on from: to the left and right, above and below.
    soft: Vec<[f32; 3]>,
    beside: Vec<[Option<[f32; 3]>; 4]>,
}
impl<'a> Grid<'a> {
    pub fn new(img: &'a Img, hole: &'a [bool], taken: &'a [bool]) -> Grid<'a> {
        let (w, h) = (img.w as i32, img.h as i32);
        let soft: Vec<[f32; 3]> = (0..w * h)
            .into_par_iter()
            .map(|i| {
                let (mut c, mut n) = ([0f32; 3], 0.0);
                for b in -3..=3 {
                    for a in -3..=3 {
                        let (x, y) = (i % w + a, i / w + b);
                        if x >= 0 && y >= 0 && x < w && y < h && !hole[(y * w + x) as usize] {
                            (0..3).for_each(|k| c[k] += img.px[(y * w + x) as usize][k]);
                            n += 1.0
                        }
                    }
                }
                if n > 0.0 { c.map(|v| v / n) } else { img.px[i as usize] }
            })
            .collect();
        let beside = (0..w * h)
            .into_par_iter()
            .map(|i| {
                if !hole[i as usize] {
                    return [None; 4];
                }
                [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|(a, b)| {
                    let (mut x, mut y) = (i % w, i / w);
                    while x >= 0 && y >= 0 && x < w && y < h && hole[(y * w + x) as usize] {
                        (x, y) = (x + a, y + b)
                    }
                    // (not at its edge, where something of the thing may be left)
                    let (x, y) = (x + a * 4, y + b * 4);
                    (x >= 0 && y >= 0 && x < w && y < h && !hole[(y * w + x) as usize]).then(|| soft[(y * w + x) as usize])
                })
            })
            .collect();
        Grid { img, hole, taken, odd: vec![], soft, beside }
    }
    fn size(&self) -> (i32, i32) {
        (self.img.w as i32, self.img.h as i32)
    }
    fn ok(&self, x: i32, y: i32, s: Way) -> bool {
        let (w, h) = self.size();
        let (a, b) = (x + s[0], y + s[1]);
        a >= 0 && b >= 0 && a < w && b < h && !self.taken[(b * w + a) as usize]
    }
}
/// What a picture has again and again at the same distance: the ways that fit most places around a hole, the most frequent first.
pub fn often(g: &mut Grid, n: usize, rng: &mut Rng) -> Vec<Way> {
    let (w, h) = g.size();
    let free: Vec<bool> = (0..w * h)
        .into_par_iter()
        .map(|i| { let (x, y) = (i % w, i / w); x >= R && y >= R && x < w - R && y < h - R && (-R..=R).all(|b| (-R..=R).all(|a| !g.taken[((y + b) * w + x + a) as usize])) })
        .collect();
    let all: Vec<i32> = (0..w * h).filter(|i| free[*i as usize]).collect();
    if all.len() < 64 {
        return vec![];
    }
    let least = (w.max(h) / 14).max(R * 2);
    // of every place one that is like it and not beside it
    let mut f: Vec<i32> = (0..w * h).map(|_| all[rng.below(all.len())]).collect();
    let cost = |i: i32, q: i32, most: f32| if (i % w - q % w).abs().max((i / w - q / w).abs()) < least { f32::MAX } else { apart(g.img, i % w, i / w, q % w, q / w, most) };
    let mut best: Vec<f32> = all.par_iter().map(|i| cost(*i, f[*i as usize], f32::MAX)).collect();
    for turn in 0..4 {
        let back = turn % 2 == 1;
        let d = if back { 1 } else { -1 };
        for k in 0..all.len() {
            let k = if back { all.len() - 1 - k } else { k };
            let i = all[k];
            let mut test = |q: i32, f: &mut Vec<i32>| {
                if q >= 0 && q < w * h && free[q as usize] && q != f[i as usize] {
                    let c = cost(i, q, best[k]);
                    if c < best[k] {
                        (best[k], f[i as usize]) = (c, q)
                    }
                }
            };
            for s in [d, d * w] {
                let n = i + s;
                if n >= 0 && n < w * h && free[n as usize] {
                    test(f[n as usize] - s, &mut f)
                }
            }
            let mut r = w.max(h) as f64;
            while r >= 1.0 {
                let q = f[i as usize];
                let s = |rng: &mut Rng| ((rng.unit() * 2.0 - 1.0) * r) as i32;
                let (a, b) = (q % w + s(rng), q / w + s(rng));
                if a >= 0 && b >= 0 && a < w && b < h {
                    test(b * w + a, &mut f)
                }
                r *= 0.4
            }
        }
    }
    // what has nothing like it, against what is usual around the hole
    let mut one = vec![0f32; (w * h) as usize];
    all.iter().zip(&best).filter(|x| *x.1 < f32::MAX).for_each(|(i, c)| one[*i as usize] = c.sqrt());
    let mut usual: Vec<f32> = all.iter().map(|i| one[*i as usize]).collect();
    usual.sort_by(f32::total_cmp);
    let usual = usual[usual.len() * 3 / 4].max(0.15);
    g.odd = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let (mut s, mut n) = (0.0, 0.0);
            for b in (-4..=4).step_by(2) {
                for a in (-4..=4).step_by(2) {
                    let (u, v) = (x + a, y + b);
                    if u >= 0 && v >= 0 && u < w && v < h && free[(v * w + u) as usize] {
                        s += one[(v * w + u) as usize];
                        n += 1.0
                    }
                }
            }
            (s / f32::max(n, 1.0) / usual - 1.0).clamp(0.0, 2.0)
        })
        .collect();
    let (hw, hh) = (2 * w as usize + 1, 2 * h as usize + 1);
    let mut seen = vec![0f32; hw * hh];
    for (i, c) in all.iter().zip(&best).filter(|x| *x.1 < f32::MAX) {
        let q = f[*i as usize];
        let (a, b) = ((q % w - i % w + w) as usize, (q / w - i / w + h) as usize);
        // (what is even everywhere says nothing of where something comes again)
        seen[b * hw + a] += 1.0 / (1.0 + c * 4.0);
        // what fits there fits back as well
        seen[(hh - 1 - b) * hw + hw - 1 - a] += 0.5 / (1.0 + c * 4.0)
    }
    peaks(&seen, hw, hh, n).into_iter().map(|(a, b)| [a - w, b - h]).collect()
}
/// Ways on which all of the hole comes from one place, where what is around it there is most as here.
pub fn whole(g: &Grid, n: usize) -> Vec<Way> {
    let (w, h) = g.size();
    let is = |x: i32, y: i32, m: &[bool]| x >= 0 && y >= 0 && x < w && y < h && m[(y * w + x) as usize];
    let (mut inner, mut ring) = (vec![], vec![]);
    for y in 0..h {
        for x in 0..w {
            if g.hole[(y * w + x) as usize] {
                inner.push((x, y))
            } else if !g.taken[(y * w + x) as usize] && [(3, 0), (-3, 0), (0, 3), (0, -3)].iter().any(|(a, b)| is(x + a, y + b, g.hole)) {
                ring.push((x, y))
            }
        }
    }
    if ring.is_empty() || inner.is_empty() {
        return vec![];
    }
    let step = |n: usize, most: usize| (n / most).max(1);
    let (si, sr) = (step(inner.len(), 160), step(ring.len(), 160));
    let (rw, rh) = (w / 2, h / 2);
    let mut v: Vec<(f32, Way)> = (0..rw * rh)
        .into_par_iter()
        .filter_map(|i| {
            let s = [(i % rw - rw / 2) * 4, (i / rw - rh / 2) * 4];
            let gone = |(x, y): &(i32, i32)| { let (a, b) = (x + s[0], y + s[1]); a < 0 || b < 0 || a >= w || b >= h || g.taken[(b * w + a) as usize] };
            let out = inner.iter().step_by(si).filter(|q| gone(q)).count() as f32 / inner.len().div_ceil(si) as f32;
            if out > 0.25 {
                return None;
            }
            let c: f32 = ring.iter().step_by(sr).map(|q| if gone(q) { 0.5 } else { differ(g.img.at(q.0, q.1), g.img.at(q.0 + s[0], q.1 + s[1])) }).sum::<f32>() / ring.len().div_ceil(sr) as f32;
            Some((c + out + 0.1 * (s[1].abs() * 2 + s[0].abs()) as f32 / (w + h) as f32, s))
        })
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut o: Vec<Way> = vec![];
    for (_, s) in v {
        if o.len() >= n {
            break;
        }
        if o.iter().all(|q| (q[0] - s[0]).abs().max((q[1] - s[1]).abs()) > 6) {
            o.push(s)
        }
    }
    o
}
/// The highest places of a field, none beside another.
fn peaks(v: &[f32], w: usize, h: usize, n: usize) -> Vec<(i32, i32)> {
    let soft: Vec<f32> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            let mut s = 0.0;
            for b in -2..=2i32 {
                for a in -2..=2i32 {
                    let (u, q) = (x + a, y + b);
                    if u >= 0 && q >= 0 && u < w as i32 && q < h as i32 {
                        s += v[q as usize * w + u as usize] * (-((a * a + b * b) as f32) / 2.5).exp()
                    }
                }
            }
            s
        })
        .collect();
    let mut at: Vec<usize> = (0..w * h).filter(|i| soft[*i] > 0.5).collect();
    at.sort_by(|a, b| soft[*b].total_cmp(&soft[*a]).then(a.cmp(b)));
    let mut out: Vec<(i32, i32)> = vec![];
    for i in at {
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        if out.len() >= n {
            break;
        }
        if out.iter().all(|o| (o.0 - x).abs().max((o.1 - y).abs()) > 2) {
            // (the place itself, not the middle of what is around it)
            let best = (-1..=1).flat_map(|b| (-1..=1).map(move |a| (x + a, y + b))).filter(|q| q.0 >= 0 && q.1 >= 0 && q.0 < w as i32 && q.1 < h as i32).max_by(|a, b| v[a.1 as usize * w + a.0 as usize].total_cmp(&v[b.1 as usize * w + b.0 as usize]));
            out.push(best.unwrap_or((x, y)))
        }
    }
    out
}
/// Ways that a field of them uses, the most frequent first.
pub fn used(ways: &[Option<Way>], n: usize) -> Vec<(Way, usize)> {
    let mut v: Vec<Way> = ways.iter().flatten().copied().collect();
    v.sort_unstable();
    let mut o: Vec<(Way, usize)> = vec![];
    for s in v {
        match o.last_mut() {
            Some(l) if l.0 == s => l.1 += 1,
            _ => o.push((s, 1)),
        }
    }
    o.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    o.truncate(n);
    o
}
struct Places {
    /// Where each place of the domain is.
    at: Vec<i32>,
    near: Vec<[u32; 4]>,
    /// How much of what is there has to agree (0: it is in the hole).
    known: Vec<f32>,
}
fn places(g: &Grid) -> Places {
    let (w, h) = g.size();
    let mut no = vec![u32::MAX; (w * h) as usize];
    let (mut at, mut known) = (vec![], vec![]);
    for i in 0..w * h {
        let (x, y) = (i % w, i / w);
        let hole = g.hole[i as usize];
        let rim = !hole && !g.taken[i as usize] && (-RIM..=RIM).any(|b| (-RIM..=RIM).any(|a| { let (u, v) = (x + a, y + b); u >= 0 && v >= 0 && u < w && v < h && g.hole[(v * w + u) as usize] }));
        if hole || rim {
            no[i as usize] = at.len() as u32;
            at.push(i);
            known.push(if hole { 0.0 } else { 1.0 })
        }
    }
    let near = at
        .iter()
        .map(|i| {
            let (x, y) = (i % w, i / w);
            [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|(a, b)| { let (u, v) = (x + a, y + b); if u >= 0 && v >= 0 && u < w && v < h { no[(v * w + u) as usize] } else { u32::MAX } })
        })
        .collect();
    Places { at, near, known }
}
fn differ(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}
/// What a place costs on its own: what it is copied over where the picture is known, and how far it comes.
fn alone(g: &Grid, i: i32, known: f32, s: Way, not: &[(Way, i32)]) -> f32 {
    let (w, h) = g.size();
    let (x, y) = (i % w, i / w);
    if !g.ok(x, y, s) {
        return NEVER;
    }
    let mut c = 0.0;
    if known > 0.0 {
        c += known * differ(g.img.at(x, y), g.img.at(x + s[0], y + s[1]));
        // (edges as well: what goes on has the same steps)
        c += known * 0.5 * (differ_steps(g, x, y, x + s[0], y + s[1]));
    }
    // what is as far down the picture is as far away: the ground goes on sideways
    c += 0.004 * (s[1].abs() as f32 * 2.0 + s[0].abs() as f32) / (w + h) as f32 * 8.0;
    if known == 0.0 {
        let from = ((y + s[1]) * w + x + s[0]) as usize;
        if !g.odd.is_empty() {
            c += ODD * g.odd[from]
        }
        let off = g.beside[i as usize].iter().flatten().map(|b| differ(g.soft[from], *b)).fold(f32::MAX, f32::min);
        if off < f32::MAX {
            c += OTHER * (off - 0.02).clamp(0.0, 0.15)
        }
    }
    if not.iter().any(|(o, r)| (o[0] - s[0]).abs().max((o[1] - s[1]).abs()) <= *r) {
        c += 0.5
    }
    c
}
fn differ_steps(g: &Grid, x: i32, y: i32, a: i32, b: i32) -> f32 {
    let t = |x: i32, y: i32, i: i32, j: i32| { let (p, q) = (g.img.at(x + i, y + j), g.img.at(x, y)); [p[0] - q[0], p[1] - q[1], p[2] - q[2]] };
    // (only towards what is known)
    let (w, h) = g.size();
    let mut c = 0.0;
    for (i, j) in [(1, 0), (0, 1), (-1, 0), (0, -1)] {
        let (u, v) = (x + i, y + j);
        if u >= 0 && v >= 0 && u < w && v < h && !g.taken[(v * w + u) as usize] {
            c += differ(t(x, y, i, j), t(a, b, i, j)) * 0.5
        }
    }
    c
}
/// What a seam between two places costs when they come on different ways.
fn seam(g: &Grid, i: i32, j: i32, a: Way, b: Way) -> f32 {
    if a == b {
        return 0.0;
    }
    let (w, _) = g.size();
    let at = |i: i32, s: Way| g.img.at(i % w + s[0], i / w + s[1]);
    let (p, q) = (differ(at(i, a), at(i, b)), differ(at(j, a), at(j, b)));
    // the steps across it, so that no edge ends at it
    let step = differ(sub(at(i, a), at(j, a)), sub(at(i, b), at(j, b)));
    p + q + 0.6 * step + 0.012
}
fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
/// The best way for every place of the hole and of a rim around it, and how badly it all meets. `first`: what there is; `most`: how often all ways are tried; `not`: ways that were used the last time, and how near another may come.
pub fn cut(g: &Grid, ways: &[Way], first: Option<&[Option<Way>]>, most: usize, not: &[(Way, i32)]) -> (Vec<Option<Way>>, f32) {
    let p = places(g);
    let n = p.at.len();
    let costs: Vec<Vec<f32>> = ways.par_iter().map(|s| (0..n).map(|k| alone(g, p.at[k], p.known[k], *s, not)).collect()).collect();
    // every place begins with the best for itself
    let mut l: Vec<u32> = (0..n)
        .map(|k| {
            let own = first.and_then(|f| f[p.at[k] as usize]).and_then(|s| ways.iter().position(|w| *w == s)).filter(|s| costs[*s][k] < NEVER);
            own.unwrap_or_else(|| (0..ways.len()).min_by(|a, b| costs[*a][k].total_cmp(&costs[*b][k])).unwrap_or(0)) as u32
        })
        .collect();
    let mut c = Cut::new(p.near.clone());
    let total = |l: &[u32]| -> f32 {
        (0..n).map(|k| costs[l[k] as usize][k] + [0usize, 2].iter().filter(|d| p.near[k][**d] != u32::MAX).map(|d| { let q = p.near[k][*d] as usize; between(g, &p, ways, k, q, l[k], l[q]) }).sum::<f32>()).sum()
    };
    let mut now = total(&l);
    let mut order: Vec<u32> = (0..ways.len() as u32).collect();
    let mut idle = vec![false; ways.len()];
    for turn in 0..most {
        let was = now;
        if turn % 2 == 1 { order.reverse() }
        for a in &order {
            // (what nobody took twice is not asked again)
            if idle[*a as usize] && turn > 1 {
                continue;
            }
            c.clear();
            let of = &costs[*a as usize];
            for k in 0..n {
                c.cost(k, (of[k] - costs[l[k] as usize][k]).clamp(-NEVER, NEVER));
                for d in [0usize, 2] {
                    let q = p.near[k][d];
                    if q == u32::MAX {
                        continue;
                    }
                    let q = q as usize;
                    // both stay, the one stays and the other changes, and the other way round
                    let e00 = between(g, &p, ways, k, q, l[k], l[q]);
                    let e01 = between(g, &p, ways, k, q, l[k], *a);
                    let e10 = between(g, &p, ways, k, q, *a, l[q]);
                    c.cost(k, e10 - e00);
                    c.cost(q, -e10);
                    c.pair(k, d, (e01 + e10 - e00).max(0.0), 0.0)
                }
            }
            let v = c.solve();
            let mut new = l.clone();
            v.iter().enumerate().filter(|x| *x.1).for_each(|(k, _)| new[k] = *a);
            let t = if new == l { now } else { total(&new) };
            idle[*a as usize] = t >= now - 1e-4;
            if t < now - 1e-4 {
                (l, now) = (new, t)
            }
        }
        if now > was * 0.999 {
            break;
        }
    }
    let mut of = vec![None; g.hole.len()];
    for k in 0..n {
        if costs[l[k] as usize][k] < NEVER {
            of[p.at[k] as usize] = Some(ways[l[k] as usize])
        }
    }
    (of, now)
}
fn between(g: &Grid, p: &Places, ways: &[Way], k: usize, q: usize, a: u32, b: u32) -> f32 {
    if a == b {
        return 0.0;
    }
    seam(g, p.at[k], p.at[q], ways[a as usize], ways[b as usize])
}

/// Pieces of one way, each by itself, and its way in parts of a cell: what it is copied from is moved a little until its edges meet those beside it. `fine`: the same
/// picture, `k` times as large.
pub fn fit(g: &Grid, of: &[Option<Way>], fine: &Img, k: i32) -> Vec<Option<Way>> {
    let (w, h) = g.size();
    let mut piece = vec![u32::MAX; of.len()];
    let mut ways: Vec<Way> = vec![];
    for i in 0..of.len() {
        let Some(s) = of[i] else { continue };
        if piece[i] != u32::MAX {
            continue;
        }
        let n = ways.len() as u32;
        ways.push([s[0] * k, s[1] * k]);
        piece[i] = n;
        let mut todo = vec![i as i32];
        while let Some(j) = todo.pop() {
            for (a, b) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (u, v) = (j % w + a, j / w + b);
                let q = (v * w + u) as usize;
                if u >= 0 && v >= 0 && u < w && v < h && piece[q] == u32::MAX && of[q] == Some(s) {
                    piece[q] = n;
                    todo.push(q as i32)
                }
            }
        }
    }
    // where pieces meet, and where they meet what is known
    let mut meet: Vec<Vec<(i32, u32)>> = vec![vec![]; ways.len()];
    for i in 0..of.len() as i32 {
        let p = piece[i as usize];
        if p == u32::MAX {
            continue;
        }
        for (a, b) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let (u, v) = (i % w + a, i / w + b);
            if u < 0 || v < 0 || u >= w || v >= h {
                continue;
            }
            let q = v * w + u;
            let n = piece[q as usize];
            if n != p && (n != u32::MAX || !g.taken[q as usize]) {
                meet[p as usize].push((i, n));
                meet[p as usize].push((q, n))
            }
        }
    }
    for turn in 0..3 {
        for p in 0..ways.len() {
            // (a long one is asked at some places)
            let step = (meet[p].len() / 400).max(1);
            let price = |s: Way| -> f32 {
                meet[p]
                    .iter()
                    .step_by(step)
                    .map(|(i, n)| {
                        let (x, y) = (i % w * k, i / w * k);
                        let o = if *n == u32::MAX { [0, 0] } else { ways[*n as usize] };
                        let known = *n == u32::MAX && g.hole[*i as usize];
                        if known {
                            return 0.0;
                        }
                        (0..k).flat_map(|b| (0..k).map(move |a| (a, b))).map(|(a, b)| differ(fine.at(x + a + s[0], y + b + s[1]), fine.at(x + a + o[0], y + b + o[1])).min(0.4)).sum::<f32>()
                    })
                    .sum()
            };
            let was = ways[p];
            let mut best = (price(was) * 0.98, was);
            for d in if turn == 0 { [2, 1] } else { [1, 1] } {
                let at = best.1;
                for (a, b) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, -1), (1, -1), (-1, 1)] {
                    let s = [at[0] + a * d, at[1] + b * d];
                    let c = price(s);
                    if c < best.0 {
                        best = (c, s)
                    }
                }
            }
            ways[p] = best.1
        }
    }
    piece.iter().map(|p| (*p != u32::MAX).then(|| ways[*p as usize])).collect()
}

/// Light that a code value of sRGB stands for, as a power of e.
fn power(v: f32) -> f32 {
    (if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } + 0.004).ln()
}
/// How much lighter or darker every place of the hole has to be than where it comes from (powers of e), so that pieces from places in other light go over into each other
/// and into what is around them, as Pérez and others ("Poisson image editing", SIGGRAPH 2003) do. Where they differ as things do and not as light does, nothing is taken over.
pub fn light(g: &Grid, of: &[Option<Way>], k: i32) -> Vec<[f32; 3]> {
    let (w, h) = g.size();
    // what is there without its detail, and without what is to go
    let p: Vec<[f32; 3]> = g.img.px.par_iter().map(|c| c.map(power)).collect();
    // (and how much there is of it)
    let even = |x: f32, y: f32| -> Option<([f32; 3], f32)> {
        let (x, y) = (x.round() as i32, y.round() as i32);
        let (mut s, mut q, mut n) = ([0f32; 3], 0.0, 0.0);
        for b in -2..=2 {
            for a in -2..=2 {
                let (u, v) = (x + a, y + b);
                if u >= 0 && v >= 0 && u < w && v < h && !g.hole[(v * w + u) as usize] {
                    let c = p[(v * w + u) as usize];
                    (0..3).for_each(|k| s[k] += c[k]);
                    q += c[1] * c[1];
                    n += 1.0
                }
            }
        }
        (n > 3.0).then(|| (s.map(|v| v / n), (q / n - (s[1] / n).powi(2)).max(0.0).sqrt()))
    };
    let from = |i: i32, s: Way| even((i % w) as f32 + s[0] as f32 / k as f32, (i / w) as f32 + s[1] as f32 / k as f32);
    let all: Vec<i32> = (0..w * h).filter(|i| of[*i as usize].is_some() && g.hole[*i as usize]).collect();
    // what each place is tied to: a neighbour, by how much it should differ from it, how firmly
    let ties: Vec<Vec<(i32, [f32; 3], f32)>> = all
        .par_iter()
        .map(|i| {
            let a = of[*i as usize].unwrap_or_default();
            let mut v = vec![];
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (x, y) = (i % w + dx, i / w + dy);
                if x < 0 || y < 0 || x >= w || y >= h {
                    continue;
                }
                let j = y * w + x;
                // light makes things lighter and darker, hardly ever another colour: what is of another colour is another thing
                let firm = |t: &[f32; 3]| { let (m, c) = (t[1].abs() / 0.3, (t[0] - t[1]).abs().max((t[2] - t[1]).abs()) / 0.07); 1.0 / (1.0 + m.powi(4)) / (1.0 + c.powi(4)) };
                if !g.hole[j as usize] {
                    if let (Some(o), Some(c)) = (even(x as f32, y as f32), from(j, a)) {
                        let t = [0, 1, 2].map(|k| o.0[k] - c.0[k]);
                        v.push((-1, t, firm(&t)))
                    }
                } else if let Some(b) = of[j as usize] {
                    if a == b {
                        v.push((j, [0.0; 3], 1.0))
                    } else if let (Some(ai), Some(bi), Some(aj), Some(bj)) = (from(*i, a), from(*i, b), from(j, a), from(j, b)) {
                        let t = [0, 1, 2].map(|k| 0.5 * (bi.0[k] + bj.0[k] - ai.0[k] - aj.0[k]));
                        // where both are plain (the sky, a wall) the one goes over into the other, whatever they are
                        let plain = 1.0 - ((ai.1.max(bj.1) - 0.03) / 0.07).clamp(0.0, 1.0);
                        let f = firm(&t);
                        v.push((j, t, f + (1.0 - f) * plain))
                    }
                }
            }
            v
        })
        .collect();
    let mut e = vec![[0f32; 3]; (w * h) as usize];
    for turn in 0..260 {
        let one = |n: usize, e: &mut Vec<[f32; 3]>| {
            let i = all[n] as usize;
            let (mut s, mut m) = ([0f32; 3], 1e-4);
            for (j, t, f) in &ties[n] {
                let o = if *j < 0 { [0.0; 3] } else { e[*j as usize] };
                (0..3).for_each(|k| s[k] += (o[k] + t[k]) * f);
                m += f
            }
            (0..3).for_each(|k| e[i][k] += 1.9 * (s[k] / m - e[i][k]))
        };
        if turn % 2 == 0 { (0..all.len()).for_each(|n| one(n, &mut e)) } else { (0..all.len()).rev().for_each(|n| one(n, &mut e)) }
    }
    e.iter().map(|c| c.map(|v| v.clamp(-0.7, 0.7))).collect()
}
