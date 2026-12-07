//! Borders that go through a hole: the edge between two things (a wall and the roof before it) that runs straight into the hole on one side and out of it on another,
//! far enough on both that it is no chance. What lies on the one side of it in the hole is made of what lies on that side outside of it, and what lies along it of what
//! lies along it, so that it goes on straight (the lines of Sun, Yuan, Jia, Shum, "Image completion with structure propagation", SIGGRAPH 2005, found by themselves).
use super::areas::{Grid, Way, differ, hue};

/// What it costs a place to come from the other side of a border.
pub const OVER: f32 = 0.3;
/// Borders, at most.
const MOST: usize = 3;
/// Ways along each, at most.
const WAYS: usize = 40;
/// Cells that a border goes on straight outside of the hole, at least, on both sides of it; and as a share of what is hidden of it.
const LEAST: f32 = 8.0;
const SHARE: f32 = 0.15;
/// Cells beside it that go with it.
const BESIDE: f32 = 10.0;
/// Cells that it is followed outside of the hole, at most.
const FOLLOW: i32 = 60;
/// How far two sides of it are apart, at least (colours, and how far they are of other ones).
const APART: f32 = 0.06;

/// A line: where it comes into the hole, along it and across it (of length one), how long it is in the hole, how far it was followed before and behind that.
#[derive(Clone, Debug)]
pub struct Border {
    at: [f32; 2],
    dir: [f32; 2],
    across: [f32; 2],
    len: f32,
    seen: [f32; 2],
}
fn dot(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}
/// An edge: where, how strong, and the way across it (the tensor of the steps of all colours: Bigün and Granlund, "Optimal orientation detection of linear symmetry",
/// ICCV 1987).
#[derive(Copy, Clone)]
struct Edge {
    at: [f32; 2],
    strong: f32,
    across: [f32; 2],
}
fn edge(g: &Grid, x: i32, y: i32) -> Option<Edge> {
    let (w, h) = (g.img.w as i32, g.img.h as i32);
    let ok = |x: i32, y: i32| x >= 0 && y >= 0 && x < w && y < h && !g.taken[(y * w + x) as usize];
    let (mut j, mut n) = ([0f32; 3], 0.0);
    for b in -1..=1 {
        for a in -1..=1 {
            let (u, v) = (x + a, y + b);
            if [(u + 1, v), (u - 1, v), (u, v + 1), (u, v - 1)].iter().all(|q| ok(q.0, q.1)) {
                for c in 0..3 {
                    let (gx, gy) = (0.5 * (g.img.at(u + 1, v)[c] - g.img.at(u - 1, v)[c]), 0.5 * (g.img.at(u, v + 1)[c] - g.img.at(u, v - 1)[c]));
                    j = [j[0] + gx * gx, j[1] + gx * gy, j[2] + gy * gy]
                }
                n += 1.0
            }
        }
    }
    let all = j[0] + j[2];
    let one = ((j[0] - j[2]).powi(2) + 4.0 * j[1] * j[1]).sqrt();
    if n < 6.0 || one < all * 0.6 {
        return None;
    }
    let a = 0.5 * (2.0 * j[1]).atan2(j[0] - j[2]);
    Some(Edge { at: [x as f32, y as f32], strong: all / n, across: [a.cos(), a.sin()] })
}
/// The colours on both sides of a line at a place (none: they are not known).
fn sides(g: &Grid, p: [f32; 2], across: [f32; 2]) -> Option<[[f32; 3]; 2]> {
    let (w, h) = (g.img.w as i32, g.img.h as i32);
    let mut o = [[0f32; 3]; 2];
    for (k, s) in [1.0, -1.0].into_iter().enumerate() {
        for d in [1.5, 2.5, 3.5] {
            let (x, y) = ((p[0] + across[0] * s * d).round() as i32, (p[1] + across[1] * s * d).round() as i32);
            if x < 0 || y < 0 || x >= w || y >= h || g.taken[(y * w + x) as usize] {
                return None;
            }
            let c = g.img.px[(y * w + x) as usize];
            (0..3).for_each(|i| o[k][i] += c[i] / 3.0)
        }
    }
    Some(o)
}
fn unlike(a: [f32; 3], b: [f32; 3]) -> f32 {
    differ(a, b) + 0.5 * hue(a, b)
}
/// How far a line goes on from `p` as it is there, along `dir`.
fn follow(g: &Grid, p: [f32; 2], dir: [f32; 2], across: [f32; 2], strong: f32, own: &[[f32; 3]; 2]) -> f32 {
    let (mut far, mut missed) = (0, 0);
    for k in 1..=FOLLOW {
        let q = [p[0] + dir[0] * k as f32, p[1] + dir[1] * k as f32];
        let there = [0.0, 1.0, -1.0].iter().any(|d| {
            let r = [q[0] + across[0] * d, q[1] + across[1] * d];
            let Some(e) = edge(g, r[0].round() as i32, r[1].round() as i32) else { return false };
            let Some(s) = sides(g, r, across) else { return false };
            let gap = unlike(own[0], own[1]);
            e.strong > strong * 0.25 && dot(e.across, across).abs() > 0.94 && (0..2).all(|i| unlike(s[i], own[i]) < gap * 0.6)
        });
        if there {
            far = k;
            missed = 0
        } else {
            missed += 1;
            if missed > 2 {
                break;
            }
        }
    }
    far as f32
}
/// The borders that go through a hole, the surest first.
pub fn borders(g: &Grid) -> Vec<Border> {
    let (w, h) = (g.img.w as i32, g.img.h as i32);
    let hole = |x: i32, y: i32| x >= 0 && y >= 0 && x < w && y < h && g.hole[(y * w + x) as usize];
    let mut all: Vec<Edge> = vec![];
    for y in 0..h {
        for x in 0..w {
            if !g.taken[(y * w + x) as usize] && (-6..=6).any(|k| hole(x + k, y) || hole(x, y + k) || hole(x + k, y + k) || hole(x + k, y - k)) && let Some(e) = edge(g, x, y) {
                // (the middle of it)
                let more = [1.0, -1.0].iter().any(|d| edge(g, (e.at[0] + e.across[0] * d).round() as i32, (e.at[1] + e.across[1] * d).round() as i32).is_some_and(|o| o.strong > e.strong));
                if e.strong > 1e-4 && !more {
                    all.push(e)
                }
            }
        }
    }
    all.sort_by(|a, b| b.strong.total_cmp(&a.strong));
    all.truncate(240);
    let side: Vec<Option<[[f32; 3]; 2]>> = all.iter().map(|e| sides(g, e.at, e.across)).collect();
    let mut found: Vec<(f32, Border)> = vec![];
    for (i, p) in all.iter().enumerate() {
        let Some(own) = side[i] else { continue };
        let gap = unlike(own[0], own[1]);
        if gap < APART {
            continue;
        }
        for (j, q) in all.iter().enumerate().skip(i + 1) {
            let d = [q.at[0] - p.at[0], q.at[1] - p.at[1]];
            let len = d[0].hypot(d[1]);
            if len < 10.0 {
                continue;
            }
            let dir = [d[0] / len, d[1] / len];
            let turn = dot(p.across, q.across);
            if dot(dir, p.across).abs() > 0.12 || dot(dir, q.across).abs() > 0.12 || turn.abs() < 0.97 {
                continue;
            }
            // of the same colours on the same sides
            let Some(o) = side[j] else { continue };
            let o = if turn > 0.0 { o } else { [o[1], o[0]] };
            if (0..2).any(|k| unlike(o[k], own[k]) > gap * 0.5) {
                continue;
            }
            // with the hole between them
            let inside = (0..20).filter(|k| { let t = (*k as f32 + 0.5) / 20.0 * len; hole((p.at[0] + dir[0] * t).round() as i32, (p.at[1] + dir[1] * t).round() as i32) }).count();
            if inside < 13 {
                continue;
            }
            let n = [-dir[1], dir[0]];
            let across = if dot(n, p.across) < 0.0 { [-n[0], -n[1]] } else { n };
            let before = follow(g, p.at, [-dir[0], -dir[1]], across, p.strong, &own);
            let least = LEAST.max(len * SHARE);
            if before < least {
                continue;
            }
            let behind = follow(g, q.at, dir, across, p.strong, &own);
            if behind < least {
                continue;
            }
            found.push((before.min(behind) * gap, Border { at: p.at, dir, across, len, seen: [before, behind] }))
        }
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out: Vec<Border> = vec![];
    for (_, b) in found {
        let end = |b: &Border, k: f32| [b.at[0] + b.dir[0] * b.len * k, b.at[1] + b.dir[1] * b.len * k];
        let same = |o: &Border| (0..=1).all(|k| { let p = end(&b, k as f32); dot([p[0] - o.at[0], p[1] - o.at[1]], o.across).abs() < 3.0 });
        if out.len() < MOST && !out.iter().any(same) {
            out.push(b)
        }
    }
    out
}
impl Border {
    /// How far a place is from it (to which side), where it is along it.
    fn place(&self, x: f32, y: f32) -> (f32, f32) {
        let v = [x - self.at[0], y - self.at[1]];
        (dot(v, self.across), dot(v, self.dir))
    }
    /// How wrong it is that a place comes on a way: 1 from the other side of it.
    pub fn wrong(&self, x: i32, y: i32, s: Way) -> f32 {
        let (d, t) = self.place(x as f32, y as f32);
        if t < -self.seen[0] || t > self.len + self.seen[1] {
            return 0.0;
        }
        let (e, _) = self.place((x + s[0]) as f32, (y + s[1]) as f32);
        if d.abs() < 1.5 || e.abs() < 1.5 {
            return ((d - e).abs() / 2.0).min(1.0);
        }
        if (d > 0.0) != (e > 0.0) {
            return 1.0;
        }
        // (what lies along it, as a strip of metal along the edge of a roof, comes from along it)
        if d.abs().min(e.abs()) < BESIDE { ((d - e).abs() / 12.0).min(0.5) } else { 0.0 }
    }
    /// Ways along it, from as far as it was seen.
    pub fn ways(&self, g: &Grid) -> Vec<Way> {
        let (w, h) = (g.img.w as i32, g.img.h as i32);
        let cells: Vec<(i32, i32)> = (0..w * h).filter(|i| g.hole[*i as usize]).map(|i| (i % w, i / w)).filter(|(x, y)| { let (d, t) = self.place(*x as f32, *y as f32); d.abs() < 2.0 && t > -1.0 && t < self.len + 1.0 }).collect();
        let mut o: Vec<Way> = vec![];
        let reach = (self.len + self.seen[0].max(self.seen[1])) as i32;
        for k in -reach..=reach {
            let s = [(self.dir[0] * k as f32).round() as i32, (self.dir[1] * k as f32).round() as i32];
            // (ways go in whole cells: those that lie along it)
            if k.abs() < 3 || (s[0] as f32 * self.across[0] + s[1] as f32 * self.across[1]).abs() > 0.3 {
                continue;
            }
            // (what of it can be taken from there)
            let some = cells.iter().filter(|(x, y)| { let (a, b) = (x + s[0], y + s[1]); let t = self.place(a as f32, b as f32).1; a >= 0 && b >= 0 && a < w && b < h && !g.taken[(b * w + a) as usize] && t > -self.seen[0] && t < self.len + self.seen[1] }).count();
            if some * 6 > cells.len() && !o.contains(&s) {
                o.push(s)
            }
        }
        // (not all: each takes time)
        let step = o.len().div_ceil(WAYS).max(1);
        o.into_iter().step_by(step).collect()
    }
}
