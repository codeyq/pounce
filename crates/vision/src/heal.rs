//! What repairs a place of a photograph: from where it is taken. One place for a spot (what is around it there is as here), or a patchwork for what is larger:
//! for every place of the hole the place it is copied from, so that the same patchwork is laid at any size of the picture, in full detail.
//!
//! The patchwork is found from coarse to fine by patches that fit what is around (Wexler, Shechtman, Irani, "Space-time completion of video", IEEE PAMI 29 (2007)),
//! searched as Barnes and others do ("PatchMatch", SIGGRAPH 2009), and then pulled together into areas that are copied as a whole, as "Statistics of patch offsets for
//! image completion" (He, Sun, ECCV 2012) shows that they are.
use crate::fit::Rng;
use crate::frames::Picture;
use crate::mask::away;
use pn_base::*;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

mod find;
pub use find::{Dust, dust, people_behind, red_eyes, same_dust};

/// What is done to a place.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    /// What lies there goes, made from what is around.
    #[default]
    Remove,
    /// As it is elsewhere, in the light of here.
    Heal,
    /// As it is elsewhere.
    Clone,
    RedEye,
}
/// A repaired place of a photo. Places are shares of the photo, sizes of its height.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Spot {
    pub id: u32,
    pub how: How,
    /// A spot, or the middle of a stroke.
    pub points: Vec<[f32; 2]>,
    pub radius: f32,
    pub soft: f32,
    /// Where it is taken from, from here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<[f32; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patches: Option<Patches>,
    pub amount: f32,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
    /// Dust on the sensor: at the same place of every photo of its camera.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dust: bool,
    /// What was found there (a person).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
}
/// Where everything in a part of a photo is copied from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Patches {
    /// Left, top, right, bottom.
    pub area: [f32; 4],
    pub w: u32,
    pub h: u32,
    /// The ways that there are, in cells.
    pub ways: Vec<[i16; 2]>,
    /// Row by row: the way of so many cells ("3x12 0x4"); 0: nothing is copied there, n: way n - 1.
    pub cells: String,
}
/// A place of a photo (0..1), after the photo was turned by so many quarters clockwise.
pub fn turned([x, y]: [f32; 2], quarters: u16) -> [f32; 2] {
    match quarters % 4 {
        1 => [1.0 - y, x],
        2 => [1.0 - x, 1.0 - y],
        3 => [y, 1.0 - x],
        _ => [x, y],
    }
}
/// The same of a way.
fn way<T: std::ops::Neg<Output = T>>([x, y]: [T; 2], quarters: u16) -> [T; 2] {
    match quarters % 4 {
        1 => [-y, x],
        2 => [-x, -y],
        3 => [y, -x],
        _ => [x, y],
    }
}
impl Spot {
    /// The same spot of a photo that was turned by so many quarters clockwise. `shape`: the width of the photo over its height before that.
    pub fn turned(&self, quarters: u16, shape: f32) -> Spot {
        let side = quarters % 2 == 1;
        Spot {
            points: self.points.iter().map(|q| turned(*q, quarters)).collect(),
            radius: if side { self.radius / shape } else { self.radius },
            from: self.from.map(|f| way(f, quarters)),
            patches: self.patches.as_ref().map(|p| p.turned(quarters)),
            ..self.clone()
        }
    }
}
/// The spots of an effect `retouch`; what cannot be read is none.
pub fn spots(text: &str) -> Vec<Spot> {
    serde_json::from_str(text).unwrap_or_default()
}
impl Patches {
    /// For every cell: in it or not, and the way in cells.
    pub fn ways(&self) -> Vec<Option<[i16; 2]>> {
        let mut v = vec![];
        for c in self.cells.split_ascii_whitespace() {
            let Some((k, n)) = c.split_once('x').and_then(|(k, n)| Some((k.parse::<usize>().ok()?, n.parse::<usize>().ok()?))) else { break };
            let n = n.min((self.w * self.h) as usize - v.len());
            v.resize(v.len() + n, k.checked_sub(1).and_then(|k| self.ways.get(k).copied()));
        }
        v.resize((self.w * self.h) as usize, None);
        v
    }
    fn turned(&self, quarters: u16) -> Patches {
        let (a, b) = (turned([self.area[0], self.area[1]], quarters), turned([self.area[2], self.area[3]], quarters));
        let (w, h) = if quarters % 2 == 1 { (self.h, self.w) } else { (self.w, self.h) };
        let old = self.ways();
        // where each cell was before
        let from = |x: u32, y: u32| match quarters % 4 {
            1 => (y, w - 1 - x),
            2 => (w - 1 - x, h - 1 - y),
            3 => (h - 1 - y, x),
            _ => (x, y),
        };
        let v: Vec<Option<[i16; 2]>> = (0..w * h).map(|i| { let (x, y) = from(i % w, i / w); old[(y * self.w + x) as usize].map(|d| way(d, quarters)) }).collect();
        Patches::of([a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])], w, h, &v)
    }
    fn of(area: [f32; 4], w: u32, h: u32, v: &[Option<[i16; 2]>]) -> Patches {
        let mut ways: Vec<[i16; 2]> = v.iter().flatten().copied().collect();
        ways.sort_unstable();
        ways.dedup();
        let mut cells = String::new();
        let mut i = 0;
        while i < v.len() {
            let n = v[i..].iter().take_while(|x| **x == v[i]).count();
            let k = v[i].map_or(0, |x| ways.binary_search(&x).map_or(0, |k| k + 1));
            cells += &format!("{}{k}x{n}", if i == 0 { "" } else { " " });
            i += n
        }
        Patches { area, w, h, ways, cells }
    }
}

// ------------------------------------------------------------------ pictures
/// A picture to look at, 0..1.
#[derive(Clone)]
struct Img {
    w: usize,
    h: usize,
    px: Vec<[f32; 3]>,
}
impl Img {
    fn at(&self, x: i32, y: i32) -> [f32; 3] {
        self.px[y.clamp(0, self.h as i32 - 1) as usize * self.w + x.clamp(0, self.w as i32 - 1) as usize]
    }
    /// Half as large; what is in the hole says nothing.
    fn half(&self, hole: &[bool]) -> (Img, Vec<bool>) {
        let (w, h) = (self.w.div_ceil(2), self.h.div_ceil(2));
        let mut px = Vec::with_capacity(w * h);
        let mut gone = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let (mut s, mut n, mut g) = ([0f32; 3], 0.0, 0);
                for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (a, b) = ((x * 2 + i).min(self.w - 1), (y * 2 + j).min(self.h - 1));
                    let k = b * self.w + a;
                    if hole[k] {
                        g += 1
                    } else {
                        (0..3).for_each(|c| s[c] += self.px[k][c]);
                        n += 1.0
                    }
                }
                px.push(if n > 0.0 { s.map(|v| v / n) } else { [0.0; 3] });
                gone.push(g > 0)
            }
        }
        (Img { w, h, px }, gone)
    }
}
/// A part of a picture (shares of it) at another size, every place the mean of what it covers.
fn cut(p: &Picture, area: [f32; 4], w: usize, h: usize) -> Img {
    let (kx, ky) = ((area[2] - area[0]) * p.w as f32 / w as f32, (area[3] - area[1]) * p.h as f32 / h as f32);
    let (x0, y0) = (area[0] * p.w as f32, area[1] * p.h as f32);
    let (nx, ny) = (kx.ceil().clamp(1.0, 16.0) as usize, ky.ceil().clamp(1.0, 16.0) as usize);
    let px = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            let mut s = [0f32; 3];
            for b in 0..ny {
                for a in 0..nx {
                    let (u, v) = (x0 + (x + (a as f32 + 0.5) / nx as f32) * kx, y0 + (y + (b as f32 + 0.5) / ny as f32) * ky);
                    let q = ((v as i64).clamp(0, p.h as i64 - 1) as usize * p.w as usize + (u as i64).clamp(0, p.w as i64 - 1) as usize) * 4;
                    (0..3).for_each(|c| s[c] += p.bgra[q + 2 - c] as f32)
                }
            }
            s.map(|v| v / (nx * ny) as f32 / 255.0)
        })
        .collect();
    Img { w, h, px }
}

// ------------------------------------------------------------------ one place
/// Distance of a place from a stroke, in heights of the photo.
pub fn far(points: &[[f32; 2]], q: [f32; 2], aspect: f32) -> f32 {
    let s = |p: &[f32; 2]| [p[0] * aspect, p[1]];
    let q = s(&q);
    match points {
        [] => f32::MAX,
        [p] => away(q, s(p), s(p)),
        _ => points.windows(2).map(|v| away(q, s(&v[0]), s(&v[1]))).fold(f32::MAX, f32::min),
    }
}
fn bounds(points: &[[f32; 2]], r: f32, aspect: f32) -> [f32; 4] {
    let e = |k: usize, f: fn(f32, f32) -> f32| points.iter().map(|p| p[k]).fold(points[0][k], f);
    [e(0, f32::min) - r / aspect, e(1, f32::min) - r, e(0, f32::max) + r / aspect, e(1, f32::max) + r]
}
/// From where a spot is taken: where the surroundings look most as they do here, nothing stands out, and none of `not` is. (From here, in shares of the photo.)
pub fn source(p: &Picture, spot: &Spot, not: &[Spot]) -> Option<[f32; 2]> {
    if spot.points.is_empty() {
        return None;
    }
    let aspect = p.w as f32 / p.h.max(1) as f32;
    let r = spot.radius.max(1.5 / p.h as f32);
    let b = bounds(&spot.points, r * 1.7, aspect);
    // what is around it, and what is in it, at so many places
    let long = ((b[2] - b[0]) * aspect).max(b[3] - b[1]);
    let n = ((long / r * 5.0) as usize).clamp(14, 72);
    let (mut ring, mut inner) = (vec![], vec![]);
    for j in 0..n {
        for i in 0..n {
            let q = [b[0] + (b[2] - b[0]) * (i as f32 + 0.5) / n as f32, b[1] + (b[3] - b[1]) * (j as f32 + 0.5) / n as f32];
            let d = far(&spot.points, q, aspect);
            if d < r {
                inner.push(q)
            } else if d < r * 1.6 && q.iter().all(|v| (0.0..1.0).contains(v)) && !not.iter().any(|s| s.id != spot.id && far(&s.points, q, aspect) < s.radius) {
                ring.push(q)
            }
        }
    }
    if ring.len() < 8 {
        return None;
    }
    let at = |q: [f32; 2]| {
        let k = ((q[1] * p.h as f32) as usize).min(p.h as usize - 1) * p.w as usize + ((q[0] * p.w as f32) as usize).min(p.w as usize - 1);
        [0, 1, 2].map(|c| p.bgra[k * 4 + 2 - c] as f32 / 255.0)
    };
    let here: Vec<[f32; 3]> = ring.iter().map(|q| at(*q)).collect();
    let spread = |v: &[[f32; 3]]| {
        let n = v.len().max(1) as f32;
        let m = [0, 1, 2].map(|c| v.iter().map(|x| x[c]).sum::<f32>() / n);
        (m, v.iter().map(|x| (0..3).map(|c| (x[c] - m[c]).powi(2)).sum::<f32>()).sum::<f32>() / n)
    };
    let rough = spread(&here).1;
    let (wide, tall) = ((b[2] - b[0]) * aspect, b[3] - b[1]);
    let tries: Vec<[f32; 2]> = (0..1600)
        .map(|i| {
            // a sunflower: evenly, the nearest first
            let k = (i as f32 + 0.5) / 1600.0;
            let (d, a) = (r * 2.2 + k.sqrt() * k.sqrt() * (r * 14.0 + long * 1.5), i as f32 * 2.399_963);
            [d * a.cos() / aspect, d * a.sin()]
        })
        .filter(|o| o[0].abs() * aspect > wide * 0.62 || o[1].abs() > tall * 0.62 || spot.points.len() > 1)
        .collect();
    let cost = |o: &[f32; 2]| -> Option<f32> {
        let go = |q: &[f32; 2]| [q[0] + o[0], q[1] + o[1]];
        if !inner.iter().chain(&ring).all(|q| go(q).iter().all(|v| (0.0..1.0).contains(v))) {
            return None;
        }
        // not out of itself, nor out of what is repaired elsewhere
        let free = |q: &[f32; 2]| far(&spot.points, *q, aspect) > r * 1.05 && !not.iter().any(|s| s.id != spot.id && !s.off && far(&s.points, *q, aspect) < s.radius);
        if !inner.iter().map(go).all(|q| free(&q)) {
            return None;
        }
        let there: Vec<[f32; 3]> = ring.iter().map(|q| at(go(q))).collect();
        let d: Vec<[f32; 3]> = here.iter().zip(&there).map(|(a, b)| [0, 1, 2].map(|c| a[c] - b[c])).collect();
        let (light, off) = spread(&d);
        let inside = spread(&inner.iter().map(|q| at(go(q))).collect::<Vec<_>>()).1;
        // (its light is taken over, so that it counts little; what is rougher than around here is something)
        Some(off + 0.12 * light.iter().map(|v| v * v).sum::<f32>() + (inside - rough * 1.2).max(0.0) * 0.8 + 2e-5 * (o[0] * aspect).hypot(o[1]) / r)
    };
    tries.par_iter().filter_map(|o| Some((cost(o)?, *o))).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
}

// ------------------------------------------------------------------ a patchwork
/// Half of a patch.
const R: i32 = 3;
/// Cells that a hole is long, at most.
const LONG: f32 = 112.0;
/// Where everything in a hole is copied from. `covered`: how much a place (shares of the photo) belongs to it. `area`: what it lies in.
pub fn patchwork(p: &Picture, area: [f32; 4], covered: &(dyn Fn([f32; 2]) -> bool + Sync), not: &(dyn Fn([f32; 2]) -> bool + Sync), seed: u64) -> Option<Patches> {
    let aspect = p.w as f32 / p.h.max(1) as f32;
    let (hw, hh) = ((area[2] - area[0]) * aspect, area[3] - area[1]);
    let long = hw.max(hh);
    // a cell, in heights of the photo: not smaller than its pixels
    let cell = (long / LONG).max(1.0 / p.h as f32);
    // what is around it as far as it is wide, and a little more
    let m = (long * 1.1 + cell * 24.0).min(1.0);
    let snap = |v: f32| (v / cell).round() * cell;
    let wide = [(area[0] - m / aspect).max(0.0), (area[1] - m).max(0.0), (area[2] + m / aspect).min(1.0), (area[3] + m).min(1.0)];
    let (w, h) = ((snap((wide[2] - wide[0]) * aspect) / cell) as usize, (snap(wide[3] - wide[1]) / cell) as usize);
    if w < 16 || h < 16 {
        return None;
    }
    let img = cut(p, wide, w, h);
    let place = |i: usize| [wide[0] + (wide[2] - wide[0]) * ((i % w) as f32 + 0.5) / w as f32, wide[1] + (wide[3] - wide[1]) * ((i / w) as f32 + 0.5) / h as f32];
    let hole: Vec<bool> = (0..w * h).into_par_iter().map(|i| covered(place(i))).collect();
    // nothing is copied out of other things that are to go
    let taken: Vec<bool> = (0..w * h).into_par_iter().map(|i| hole[i] || not(place(i))).collect();
    if !hole.iter().any(|v| *v) || hole.iter().all(|v| *v) {
        return None;
    }
    let taken = without_strangers(&img, &hole, taken, (long / cell * 0.12) as i32 + 6);
    let ways = solve(&img, &hole, &taken, seed)?;
    Some(Patches::of(wide, w as u32, h as u32, &ways))
}
/// What is copied has colours that are there around the hole: otherwise a badge on a suit is filled with another badge. Where that leaves too little, everything counts.
fn without_strangers(v: &Img, hole: &[bool], taken: Vec<bool>, ring: i32) -> Vec<bool> {
    let (w, h) = (v.w as i32, v.h as i32);
    let is = |x: i32, y: i32, m: &[bool]| x >= 0 && y >= 0 && x < w && y < h && m[(y * w + x) as usize];
    const TO: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, -1), (1, -1), (-1, 1)];
    let cell = |c: &[f32; 3]| c.map(|v| (v * 13.0).round() as i32);
    let mut has = std::collections::HashSet::new();
    for i in (0..w * h).filter(|i| !taken[*i as usize]) {
        let (x, y) = (i % w, i / w);
        if TO.iter().any(|(a, b)| (2..=ring).step_by(2).any(|k| is(x + a * k, y + b * k, hole))) {
            let c = cell(&v.px[i as usize]);
            for k in 0..27 {
                has.insert([c[0] + k % 3 - 1, c[1] + k / 3 % 3 - 1, c[2] + k / 9 - 1]);
            }
        }
    }
    let odd: Vec<bool> = v.px.iter().map(|c| !has.contains(&cell(c))).collect();
    // (single pixels are noise)
    let out: Vec<bool> = (0..w * h)
        .map(|i| taken[i as usize] || (-2..=2).map(|b| (-2..=2).filter(|a| is(i % w + a, i / w + b, &odd)).count()).sum::<usize>() > 8)
        .collect();
    let n = |m: &[bool]| m.iter().filter(|t| !**t).count();
    if n(&out) > hole.iter().filter(|v| **v).count().max(200) { out } else { taken }
}
struct Level {
    img: Img,
    hole: Vec<bool>,
    /// Middles of patches that have nothing of the hole.
    free: Vec<bool>,
}
impl Level {
    fn new(img: Img, hole: Vec<bool>, taken: &[bool]) -> Level {
        let (w, h) = (img.w as i32, img.h as i32);
        let free = (0..w * h)
            .into_par_iter()
            .map(|i| {
                let (x, y) = (i % w, i / w);
                x >= R && y >= R && x < w - R && y < h - R && (-R..=R).all(|j| (-R..=R).all(|k| !taken[((y + j) * w + x + k) as usize]))
            })
            .collect();
        Level { img, hole, free }
    }
    fn fits(&self, a: i32, b: i32) -> bool {
        a >= 0 && b >= 0 && a < self.img.w as i32 && b < self.img.h as i32 && self.free[(b * self.img.w as i32 + a) as usize]
    }
}
/// How far two patches differ; more than `most` is as good as any.
fn apart(v: &Img, x: i32, y: i32, a: i32, b: i32, most: f32) -> f32 {
    let mut s = 0.0;
    for j in -R..=R {
        for i in -R..=R {
            let (p, q) = (v.at(x + i, y + j), v.at(a + i, b + j));
            s += (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)
        }
        if s > most {
            return s;
        }
    }
    s
}
fn solve(img: &Img, hole: &[bool], taken: &[bool], seed: u64) -> Option<Vec<Option<[i16; 2]>>> {
    // from fine to coarse, until the hole is small
    let mut levels = vec![(img.clone(), hole.to_vec(), taken.to_vec())];
    let thick = |hole: &[bool], w: usize| {
        let rows = hole.chunks(w).map(|r| r.iter().filter(|v| **v).count()).max().unwrap_or(0);
        rows.min((0..w).map(|x| hole.iter().skip(x).step_by(w).filter(|v| **v).count()).max().unwrap_or(0))
    };
    while levels.len() < 6 {
        let (i, h, t) = &levels[levels.len() - 1];
        if thick(h, i.w) <= 6 || i.w.min(i.h) < 4 * (2 * R as usize + 1) {
            break;
        }
        let (img, gone) = i.half(h);
        let out = i.half(t).1;
        levels.push((img, gone, out))
    }
    let mut levels: Vec<Level> = levels.into_iter().map(|(i, h, t)| Level::new(i, h, &t)).collect();
    while levels.last().is_some_and(|l| !l.free.iter().any(|v| *v)) {
        levels.pop();
    }
    let mut rng = Rng::new(seed ^ 0x51ed);
    let mut was: Option<(usize, Vec<[i32; 2]>)> = None;
    let mut out = vec![];
    for (n, l) in levels.iter_mut().enumerate().rev() {
        let (w, h) = (l.img.w as i32, l.img.h as i32);
        let free: Vec<i32> = (0..w * h).filter(|i| l.free[*i as usize]).collect();
        if free.is_empty() {
            return None;
        }
        let all: Vec<i32> = (0..w * h).filter(|i| l.hole[*i as usize]).collect();
        // where every place is taken from
        let mut f: Vec<[i32; 2]> = vec![[0; 2]; (w * h) as usize];
        let any = |rng: &mut Rng| { let q = free[rng.below(free.len())]; [q % w, q / w] };
        for i in &all {
            let (x, y) = (i % w, i / w);
            f[*i as usize] = match &was {
                Some((pw, g)) => {
                    let o = g[(y / 2) as usize * pw + (x / 2) as usize];
                    let q = [x + o[0] * 2, y + o[1] * 2];
                    if l.fits(q[0], q[1]) { q } else { any(&mut rng) }
                }
                None => any(&mut rng),
            }
        }
        // the first guess: what is around spread into it, or what the coarser one says
        if was.is_none() {
            smear(&mut l.img, &l.hole)
        } else {
            vote(l, &all, &f)
        }
        let turns = if n + 1 == levels_len(&was, n) { 14 } else { 6 };
        for turn in 0..turns {
            let mut best: Vec<f32> = vec![f32::MAX; (w * h) as usize];
            for i in &all {
                let (x, y) = (i % w, i / w);
                let q = f[*i as usize];
                best[*i as usize] = apart(&l.img, x, y, q[0], q[1], f32::MAX)
            }
            for pass in 0..2 {
                let back = (turn + pass) % 2 == 1;
                let d = if back { 1 } else { -1 };
                let mut one = |i: i32| {
                    let (x, y) = (i % w, i / w);
                    let k = i as usize;
                    let mut test = |q: [i32; 2], f: &mut Vec<[i32; 2]>, best: &mut Vec<f32>| {
                        if l.fits(q[0], q[1]) && q != f[k] {
                            let c = apart(&l.img, x, y, q[0], q[1], best[k]);
                            if c < best[k] {
                                (best[k], f[k]) = (c, q)
                            }
                        }
                    };
                    for (a, b) in [(d, 0), (0, d)] {
                        let (u, v) = (x + a, y + b);
                        if u >= 0 && v >= 0 && u < w && v < h && l.hole[(v * w + u) as usize] {
                            let q = f[(v * w + u) as usize];
                            test([q[0] - a, q[1] - b], &mut f, &mut best)
                        }
                    }
                    let mut r = w.max(h) as f64;
                    while r >= 1.0 {
                        let q = f[k];
                        let s = |rng: &mut Rng| ((rng.unit() * 2.0 - 1.0) * r) as i32;
                        let t = [q[0] + s(&mut rng), q[1] + s(&mut rng)];
                        test(t, &mut f, &mut best);
                        r *= 0.5
                    }
                };
                if back { all.iter().rev().for_each(|i| one(*i)) } else { all.iter().for_each(|i| one(*i)) }
            }
            vote(l, &all, &f)
        }
        together(l, &all, &mut f, if n == 0 { 6 } else { 2 });
        let ways: Vec<[i32; 2]> = (0..w * h).map(|i| if l.hole[i as usize] { [f[i as usize][0] - i % w, f[i as usize][1] - i / w] } else { [0; 2] }).collect();
        if n == 0 {
            out = (0..(w * h) as usize).map(|i| l.hole[i].then(|| ways[i].map(|v| v as i16))).collect();
        }
        was = Some((w as usize, ways))
    }
    (!out.is_empty()).then_some(out)
}
/// The number of the level that has none before it.
fn levels_len(was: &Option<(usize, Vec<[i32; 2]>)>, n: usize) -> usize {
    if was.is_none() { n + 1 } else { 0 }
}
/// What is around a hole, spread into it.
fn smear(v: &mut Img, hole: &[bool]) {
    let (w, h) = (v.w as i32, v.h as i32);
    let mut known: Vec<bool> = hole.iter().map(|x| !x).collect();
    while known.iter().any(|k| !k) {
        let edge: Vec<(usize, [f32; 3])> = (0..w * h)
            .filter(|i| !known[*i as usize])
            .filter_map(|i| {
                let (mut s, mut n) = ([0f32; 3], 0.0);
                for (a, b) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, -1), (1, -1), (-1, 1)] {
                    let (x, y) = (i % w + a, i / w + b);
                    if x >= 0 && y >= 0 && x < w && y < h && known[(y * w + x) as usize] {
                        (0..3).for_each(|c| s[c] += v.px[(y * w + x) as usize][c]);
                        n += 1.0
                    }
                }
                (n > 0.0).then(|| (i as usize, s.map(|v| v / n)))
            })
            .collect();
        if edge.is_empty() {
            return;
        }
        for (i, c) in edge {
            (v.px[i], known[i]) = (c, true)
        }
    }
}
/// Every place becomes what the patches over it say, those that fit better count more.
fn vote(l: &mut Level, all: &[i32], f: &[[i32; 2]]) {
    let (w, h) = (l.img.w as i32, l.img.h as i32);
    let cost: Vec<f32> = all.par_iter().map(|i| { let q = f[*i as usize]; apart(&l.img, i % w, i / w, q[0], q[1], f32::MAX) }).collect();
    let mut sorted = cost.clone();
    sorted.sort_by(f32::total_cmp);
    let sigma = sorted[sorted.len() * 3 / 4].max(1e-4);
    let mut weight = vec![0f32; (w * h) as usize];
    all.iter().zip(&cost).for_each(|(i, c)| weight[*i as usize] = (-c / (2.0 * sigma)).exp().max(1e-4));
    let new: Vec<[f32; 3]> = all
        .par_iter()
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let (mut s, mut n) = ([0f32; 3], 0f32);
            for j in -R..=R {
                for k in -R..=R {
                    let (a, b) = (x + k, y + j);
                    if a < 0 || b < 0 || a >= w || b >= h || !l.hole[(b * w + a) as usize] {
                        continue;
                    }
                    let q = f[(b * w + a) as usize];
                    let g = weight[(b * w + a) as usize];
                    let c = l.img.at(q[0] - k, q[1] - j);
                    (0..3).for_each(|m| s[m] += c[m] * g);
                    n += g
                }
            }
            s.map(|v| v / n.max(1e-9))
        })
        .collect();
    all.iter().zip(new).for_each(|(i, c)| l.img.px[*i as usize] = c)
}
/// Neighbours are copied from neighbours where that fits nearly as well: areas of one way, as few seams as possible.
fn together(l: &Level, all: &[i32], f: &mut [[i32; 2]], turns: usize) {
    let (w, h) = (l.img.w as i32, l.img.h as i32);
    const NEAR: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, -1), (1, -1), (-1, 1)];
    let mut costs: Vec<f32> = all.par_iter().map(|i| { let q = f[*i as usize]; apart(&l.img, i % w, i / w, q[0], q[1], f32::MAX) }).collect();
    costs.sort_by(f32::total_cmp);
    let seam = (costs[costs.len() / 2] * 0.35).max(2e-3);
    for turn in 0..turns {
        let mut one = |i: i32| {
            let (x, y) = (i % w, i / w);
            let way = |k: i32, f: &[[i32; 2]]| [f[k as usize][0] - k % w, f[k as usize][1] - k / w];
            let around: Vec<[i32; 2]> = NEAR.iter().map(|(a, b)| (x + a, y + b)).filter(|(a, b)| *a >= 0 && *b >= 0 && *a < w && *b < h && l.hole[(b * w + a) as usize]).map(|(a, b)| way(b * w + a, f)).collect();
            let own = way(i, f);
            let mut tries = vec![own];
            around.iter().for_each(|o| if !tries.contains(o) { tries.push(*o) });
            let best = tries
                .into_iter()
                .filter(|o| l.fits(x + o[0], y + o[1]))
                .map(|o| (apart(&l.img, x, y, x + o[0], y + o[1], f32::MAX) + seam * around.iter().filter(|n| **n != o).count() as f32, o))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, o)) = best {
                f[i as usize] = [x + o[0], y + o[1]]
            }
        };
        if turn % 2 == 0 { all.iter().for_each(|i| one(*i)) } else { all.iter().rev().for_each(|i| one(*i)) }
    }
}
/// `patchwork` of what a stroke covers.
pub fn of_stroke(p: &Picture, s: &Spot, not: &[Spot], seed: u64) -> Option<Patches> {
    if s.points.is_empty() {
        return None;
    }
    let aspect = p.w as f32 / p.h.max(1) as f32;
    // (a little more than is laid: its soft rim is copied too)
    let r = s.radius * 1.08 + 1.0 / p.h as f32;
    patchwork(p, bounds(&s.points, r, aspect), &|q| far(&s.points, q, aspect) <= r, &|q| not.iter().any(|n| n.id != s.id && !n.off && far(&n.points, q, aspect) < n.radius), seed)
}
/// `patchwork` of what a mask covers (a person), and a little around it.
pub fn of_mask(p: &Picture, m: &crate::mask::Mask, seed: u64) -> Option<Patches> {
    let aspect = p.w as f32 / p.h.max(1) as f32;
    let b = m.bounds()?;
    let r = (b.w * aspect).max(b.h) * 0.035 + 2.0 / p.h as f32;
    let near = |q: [f32; 2]| (0..8).map(|k| k as f32 * std::f32::consts::TAU / 8.0).any(|a| m.at([q[0] + a.cos() * r / aspect, q[1] + a.sin() * r]) > 0.3);
    let area = [b.x - r / aspect, b.y - r, b.x + b.w + r / aspect, b.y + b.h + r];
    patchwork(p, area, &|q| m.at(q) > 0.3 || near(q), &|_| false, seed)
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A spot of a photo that is turned four times is what it was, and once it has its cells where they are.
    #[test]
    fn a_spot_turns_with_its_photo() {
        let cells: Vec<Option<[i16; 2]>> = (0..12).map(|i| (i % 5 != 0).then_some([i, 1 - i])).collect();
        let s = Spot { points: vec![[0.25, 0.5], [0.125, 0.75]], radius: 0.125, from: Some([0.25, -0.5]), patches: Some(Patches::of([0.125, 0.25, 0.5, 0.75], 4, 3, &cells)), amount: 1.0, ..Default::default() };
        let one = s.turned(1, 2.0);
        assert_eq!((one.points[0], one.radius, one.from), ([0.5, 0.25], 0.0625, Some([0.5, 0.25])));
        let p = one.patches.as_ref().unwrap();
        assert_eq!((p.area, p.w, p.h), ([0.25, 0.125, 0.75, 0.5], 3, 4));
        // the first cell of the photo is the last one of the first row now; the one right of it lies below that
        assert_eq!((p.ways()[2], p.ways()[5]), (cells[0], cells[1].map(|[x, y]| [-y, x])));
        assert_eq!(one.turned(1, 0.5).turned(1, 2.0).turned(1, 0.5), s);
        assert_eq!(one.turned(3, 0.5), s);
        assert_eq!(s.turned(2, 2.0), one.turned(1, 0.5));
    }
    /// A badge on a plain suit is filled with the suit, not with the other badge that lies beside it.
    #[test]
    fn a_badge_is_not_filled_with_another() {
        let (w, h) = (400u32, 300u32);
        let badge = |x: f32, y: f32, c: [f32; 2]| ((x - c[0]).hypot(y - c[1]) < 24.0) as u8 as f32;
        let rgb: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                let (x, y) = ((i % w) as f32, (i / w) as f32);
                let fold = (x * 0.09 + y * 0.03).sin() * 12.0;
                let (a, b) = (badge(x, y, [130.0, 150.0]), badge(x, y, [240.0, 150.0]));
                let mark = if (x * 0.5).sin() * (y * 0.5).cos() > 0.0 { [30.0, 60.0, 160.0] } else { [230.0, 230.0, 220.0] };
                let c = [225.0 + fold, 110.0 + fold, 40.0 + fold];
                let k = (a + b).min(1.0);
                [0, 1, 2].map(|i| (c[i] * (1.0 - k) + mark[i] * k) as u8)
            })
            .collect();
        let p = Picture::from_rgb(w, h, &rgb);
        let s = Spot { points: vec![[130.0 / w as f32, 0.5]], radius: 30.0 / h as f32, amount: 1.0, ..Default::default() };
        let f = of_stroke(&p, &s, &[], 1).unwrap();
        let v = f.ways();
        let (mut blue, mut n) = (0, 0);
        for (i, way) in v.iter().enumerate().filter_map(|(i, w)| Some((i, w.as_ref()?))) {
            let at = |k: usize, c: f32, m: u32| f.area[k] + (f.area[k + 2] - f.area[k]) * (c + 0.5) / m as f32;
            let (x, y) = (at(0, (i as u32 % f.w) as f32 + way[0] as f32, f.w), at(1, (i as u32 / f.w) as f32 + way[1] as f32, f.h));
            let q = (((y * h as f32) as u32).min(h - 1) * w + ((x * w as f32) as u32).min(w - 1)) as usize * 3;
            n += 1;
            blue += (rgb[q + 2] > 120) as i32
        }
        assert!(n > 100 && blue * 50 < n, "{blue} of {n} come from a badge")
    }
}
