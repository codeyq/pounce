//! What repairs a place of a photograph: from where it is taken. One place for a spot (what is around it there is as here), or a patchwork for what is larger:
//! for every place of the hole the place it is copied from, so that the same patchwork is laid at any size of the picture, in full detail.
use crate::frames::Picture;
use crate::mask::{Mask, away};
use pn_base::*;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

mod areas;
mod border;
pub(crate) mod cut;
mod fill;
mod find;
mod focus;
mod gain;
mod guide;
mod hangs;
mod outline;
mod plain;
mod seams;
mod skyline;
mod thing;
use fill::{Filled, fill};
pub use find::{Behind, Dust, dust, people_behind, pupil, red_eyes, same_dust};
pub use outline::outline;
pub use thing::{Thing, over, people, rest, thing};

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
    /// The whole of the thing that the stroke is over goes.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub whole: bool,
    /// The stroke is over a part of a thing that stands out: the whole of it could go.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub more: bool,
    /// More than can be made well from what is around it: so much of the photo is replaced (0: it is not too much).
    #[serde(skip_serializing_if = "nothing")]
    pub large: f32,
    /// What was found there (a person).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
}
/// Where everything in a part of a photo is copied from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "Kept", into = "Kept")]
pub struct Patches {
    /// Left, top, right, bottom.
    pub area: [f32; 4],
    pub w: u32,
    pub h: u32,
    /// Parts of a cell that the ways are told in (0: whole cells).
    pub part: u8,
    /// The ways that there are, in parts of cells.
    pub ways: Vec<[i16; 2]>,
    /// Row by row: the way of so many cells ("3x12 0x4"); 0: nothing is copied there, n: way n - 1.
    pub cells: String,
    /// How much lighter it is than where it comes from: of every block of cells, for each way in it, red, green and blue (one byte each, base64).
    pub light: String,
    /// Where ways meet, the way of every part of a cell (`part` a side), row by row as `cells`: 0 as its cell says, n way n - 1. Empty: the cells say all.
    pub seams: String,
    /// What is plain (a sky), row by row as `cells`: 1 for cells that are made of it and take their colours from around the hole, and for cells around it that show
    /// it. Empty: nothing is.
    pub plain: String,
    /// Of a hole that only a part of is plain (a sky above a hill) where nothing but that is seen, around the hole and where it is made from: a part of the cells of the
    /// photo (left, top, across, down, from the first cell here), and row by row as `cells` 1 for those. Empty: there is no such thing.
    pub reach: [i32; 4],
    pub open: String,
    /// What is out of focus, row by row as `cells`: 1 for cells of the hole that are made as softly as what is around it, and for cells around it that they go over into.
    /// Empty: nothing is.
    pub soft: String,
    /// Cells that it takes colours to go over into others there.
    pub over: f32,
    /// Places where something that the stroke is over goes on beyond it, and is cut off there.
    pub left: Vec<[f32; 2]>,
}
/// How a film keeps it. What came after the first (`reach`, `open`, `left`, `soft`, `over`) stands behind the last of the cells, after a "~": versions that do not know it read the cells up to
/// there, and write them back as they were.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    area: [f32; 4],
    w: u32,
    h: u32,
    #[serde(skip_serializing_if = "none")]
    part: u8,
    ways: Vec<[i16; 2]>,
    cells: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    light: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    seams: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    plain: String,
}
impl From<Patches> for Kept {
    fn from(p: Patches) -> Kept {
        let Patches { area, w, h, part, ways, mut cells, light, seams, plain, reach: [x, y, across, down], open, soft, over, left } = p;
        if !open.is_empty() || !left.is_empty() || !soft.is_empty() {
            let left: Vec<String> = left.iter().map(|q| format!("{},{}", q[0], q[1])).collect();
            cells += &format!(" ~ {x},{y},{across},{down} | {open} | {}", left.join(" "));
            if !soft.is_empty() {
                cells += &format!(" | {soft} | {over}")
            }
        }
        Kept { area, w, h, part, ways, cells, light, seams, plain }
    }
}
impl From<Kept> for Patches {
    fn from(k: Kept) -> Patches {
        let (cells, more) = k.cells.split_once(" ~ ").unwrap_or((&k.cells, ""));
        let mut more = more.split('|').map(str::trim);
        let reach: Vec<i32> = more.next().unwrap_or("").split(',').filter_map(|v| v.parse().ok()).collect();
        let (reach, open) = (reach.try_into().unwrap_or_default(), more.next().unwrap_or("").to_string());
        let left = more.next().unwrap_or("").split_ascii_whitespace().filter_map(|q| { let (x, y) = q.split_once(',')?; Some([x.parse().ok()?, y.parse().ok()?]) }).filter(|q: &[f32; 2]| q.iter().all(|v| v.is_finite())).collect();
        let soft = more.next().unwrap_or("").to_string();
        let over = more.next().and_then(|v| v.parse().ok()).filter(|v| (0.0..=MOST as f32).contains(v)).unwrap_or(0.0);
        Patches { area: k.area, w: k.w, h: k.h, part: k.part, ways: k.ways, cells: cells.to_string(), light: k.light, seams: k.seams, plain: k.plain, reach, open, soft, over, left }
    }
}
fn nothing(v: &f32) -> bool {
    *v == 0.0
}
/// The share of a photo that is replaced, where that is more than is made without traces most of the time. `off`: how badly it meets.
pub fn too_much(share: f32, off: f32) -> f32 {
    if share > 0.03 && off > 0.5 { (share * 1e4).round() / 1e4 } else { 0.0 }
}
/// Numbers in runs: "3x12 0x4".
fn runs(v: &[usize]) -> String {
    v.chunk_by(|a, b| a == b).map(|c| format!("{}x{}", c[0], c.len())).collect::<Vec<_>>().join(" ")
}
/// Runs of 1 and others: which are 1.
fn ones(v: &str, all: usize) -> Vec<bool> {
    let mut o = Vec::with_capacity(all);
    for c in v.split_ascii_whitespace() {
        let Some((k, n)) = c.split_once('x').and_then(|(k, n)| Some((k, n.parse::<usize>().ok()?))) else { break };
        o.resize(o.len() + n.min(all - o.len()), k == "1")
    }
    o.resize(all, false);
    o
}
fn none(v: &u8) -> bool {
    *v == 0
}
/// Cells that have one light together, and the most there is of it (a power of e).
const BLOCK: usize = 4;
const LIGHT: f32 = 0.7;
/// Cells around a hole that tell what is plain around it.
const AROUND: usize = 8;
/// Cells a side that may be told of it, and how far away they begin.
const MOST: i32 = 1024;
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
    /// Places where something that the stroke is over goes on beyond it, and is cut off there.
    pub fn left(&self) -> &[[f32; 2]] {
        self.patches.as_ref().map_or(&[], |p| &p.left)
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
    /// For every cell whether it is plain, or shows what is plain around the hole; none: nothing is.
    pub fn plain(&self) -> Option<Vec<bool>> {
        (!self.plain.is_empty()).then(|| ones(&self.plain, (self.w * self.h) as usize))
    }
    /// For every cell whether it is out of focus; none: nothing is.
    pub fn soft(&self) -> Option<Vec<bool>> {
        (!self.soft.is_empty()).then(|| ones(&self.soft, (self.w * self.h) as usize))
    }
    /// Where nothing but what is plain is seen (`reach`, and its cells row by row); none: all of the hole is that, or nothing.
    pub fn open(&self) -> Option<([i32; 4], Vec<bool>)> {
        let [x, y, w, h] = self.reach;
        // (a file may say anything)
        (!self.open.is_empty() && [w, h].iter().all(|v| (1..=MOST).contains(v)) && [x, y].iter().all(|v| (-MOST..=MOST).contains(v))).then(|| (self.reach, ones(&self.open, (w * h) as usize)))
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
        let cell = |i: u32| { let (x, y) = from(i % w, i / w); (y * self.w + x) as usize };
        let v: Vec<Option<[i16; 2]>> = (0..w * h).map(|i| old[cell(i)].map(|d| way(d, quarters))).collect();
        let mut o = Patches::of([a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])], w, h, &v);
        o.part = self.part;
        o.left = self.left.iter().map(|q| turned(*q, quarters)).collect();
        if let Some(v) = self.plain() {
            o.plain = runs(&(0..w * h).map(|i| v[cell(i)] as usize).collect::<Vec<_>>())
        }
        o.over = self.over;
        if let Some(v) = self.soft() {
            o.soft = runs(&(0..w * h).map(|i| v[cell(i)] as usize).collect::<Vec<_>>())
        }
        if let Some(([l, t, bw, bh], v)) = self.open() {
            let (nw, nh) = if quarters % 2 == 1 { (bh, bw) } else { (bw, bh) };
            let (pw, ph) = (self.w as i32, self.h as i32);
            o.reach = match quarters % 4 {
                1 => [ph - t - bh, l, nw, nh],
                2 => [pw - l - bw, ph - t - bh, nw, nh],
                3 => [t, pw - l - bw, nw, nh],
                _ => [l, t, nw, nh],
            };
            let from = |x: i32, y: i32| match quarters % 4 { 1 => (y, nw - 1 - x), 2 => (nw - 1 - x, nh - 1 - y), 3 => (nh - 1 - y, x), _ => (x, y) };
            o.open = runs(&(0..nw * nh).map(|i| { let (x, y) = from(i % nw, i / nw); v[(y * bw + x) as usize] as usize }).collect::<Vec<_>>())
        }
        let lit = self.light();
        let o = if lit.is_empty() { o } else { o.lit(&v, &(0..w * h).map(|i| lit[cell(i)]).collect::<Vec<_>>()) };
        let Some(fine) = self.fine() else { return o };
        // (the parts turn as the cells do)
        let k = self.part.max(1) as u32;
        let (fw, fh, ow) = (w * k, h * k, self.w * k);
        let from = |x: u32, y: u32| match quarters % 4 {
            1 => (y, fw - 1 - x),
            2 => (fw - 1 - x, fh - 1 - y),
            3 => (fh - 1 - y, x),
            _ => (x, y),
        };
        let parts: Vec<Option<[i16; 2]>> = (0..fw * fh).map(|i| { let (x, y) = from(i % fw, i / fw); fine[(y * ow + x) as usize].map(|d| way(d, quarters)) }).collect();
        o.seamed(&parts)
    }
    fn of(area: [f32; 4], w: u32, h: u32, v: &[Option<[i16; 2]>]) -> Patches {
        let mut ways: Vec<[i16; 2]> = v.iter().flatten().copied().collect();
        ways.sort_unstable();
        ways.dedup();
        let cells = runs(&v.iter().map(|x| x.map_or(0, |x| ways.binary_search(&x).map_or(0, |k| k + 1))).collect::<Vec<_>>());
        Patches { area, w, h, ways, cells, ..Default::default() }
    }
    /// Blocks with the ways in each, in the order in which their light is written.
    fn blocks(w: usize, h: usize, v: &[Option<[i16; 2]>]) -> Vec<(usize, [i16; 2])> {
        let mut o = vec![];
        for y in (0..h).step_by(BLOCK) {
            for x in (0..w).step_by(BLOCK) {
                let b = y / BLOCK * w.div_ceil(BLOCK) + x / BLOCK;
                let from = o.len();
                for s in (y..(y + BLOCK).min(h)).flat_map(|y| (x..(x + BLOCK).min(w)).filter_map(move |x| v[y * w + x])) {
                    if !o[from..].contains(&(b, s)) {
                        o.push((b, s))
                    }
                }
            }
        }
        o
    }
    fn lit(self, v: &[Option<[i16; 2]>], light: &[[f32; 3]]) -> Patches {
        let l = Patches::block_light(self.w as usize, self.h as usize, v, light);
        self.with_light(&l)
    }
    /// The light of every way of every block (in the order of `blocks`): the mean of its cells.
    fn block_light(w: usize, h: usize, v: &[Option<[i16; 2]>], light: &[[f32; 3]]) -> Vec<[f32; 3]> {
        let n = w.div_ceil(BLOCK);
        let mut sum: std::collections::HashMap<(usize, [i16; 2]), ([f32; 3], f32)> = Default::default();
        for (i, s) in v.iter().enumerate().filter_map(|(i, s)| Some((i, (*s)?))) {
            let e = sum.entry((i / w / BLOCK * n + i % w / BLOCK, s)).or_default();
            (0..3).for_each(|k| e.0[k] += light[i][k]);
            e.1 += 1.0
        }
        Patches::blocks(w, h, v).iter().map(|b| { let (s, n) = sum[b]; s.map(|v| v / n) }).collect()
    }
    /// For every cell how much lighter it is than where it comes from (powers of e); empty: nowhere.
    pub fn light(&self) -> Vec<[f32; 3]> {
        self.light_of(1, &self.ways())
    }
    /// The same of every part of a cell, of the ways that `fine` gives them.
    pub fn fine_light(&self, fine: &[Option<[i16; 2]>]) -> Vec<[f32; 3]> {
        self.light_of(self.part.max(1) as usize, fine)
    }
    /// `v`: the ways of the cells, each cut into `k` × `k` parts.
    fn light_of(&self, k: usize, v: &[Option<[i16; 2]>]) -> Vec<[f32; 3]> {
        let Some(d) = base64_decode(&self.light).ok().filter(|d| !d.is_empty()) else { return vec![] };
        let lit: Vec<[f32; 3]> = d.as_chunks::<3>().0.iter().map(|c| c.map(|v| v as i8 as f32 / 127.0 * LIGHT)).collect();
        let mix = Mix::new(self, k);
        (0..v.len())
            .map(|i| {
                let Some(s) = v[i] else { return [0.0; 3] };
                let mut t = [0f32; 3];
                for (e, a) in mix.at(i, s).into_iter().flatten() {
                    let c = lit.get(e as usize).copied().unwrap_or_default();
                    (0..3).for_each(|n| t[n] += c[n] * a)
                }
                t
            })
            .collect()
    }
    /// Light of these ways of blocks (in the order of `blocks`), written down as it is kept.
    fn with_light(mut self, light: &[[f32; 3]]) -> Patches {
        let d: Vec<u8> = light.iter().flat_map(|c| c.map(|v| (v / LIGHT * 127.0).round().clamp(-127.0, 127.0) as i8 as u8)).collect();
        self.light = if d.iter().any(|v| *v != 0) { base64_encode(&d) } else { String::new() };
        self
    }
}
/// How the light of a part of a cell is made of the light of the ways of the blocks around it (`Patches::blocks`): between the blocks around it that have its way.
/// The render lays what this says, and the light is solved in it (`gain`).
pub(crate) struct Mix {
    of: std::collections::HashMap<(usize, [i16; 2]), u32>,
    /// Blocks across and down; parts of a cell, parts across.
    n: i64,
    m: i64,
    k: usize,
    fw: usize,
}
impl Mix {
    pub(crate) fn new(p: &Patches, k: usize) -> Mix {
        let (w, h) = (p.w as usize, p.h as usize);
        let of = Patches::blocks(w, h, &p.ways()).into_iter().enumerate().map(|(i, b)| (b, i as u32)).collect();
        Mix { of, n: w.div_ceil(BLOCK) as i64, m: h.div_ceil(BLOCK) as i64, k, fw: w * k }
    }
    /// How many ways of blocks there are.
    pub(crate) fn len(&self) -> usize {
        self.of.len()
    }
    /// The number of way `s` of the block `u` across and `q` down, if it has that.
    pub(crate) fn entry(&self, u: i64, q: i64, s: [i16; 2]) -> Option<u32> {
        if u >= 0 && q >= 0 && u < self.n && q < self.m { self.of.get(&(q as usize * self.n as usize + u as usize, s)).copied() } else { None }
    }
    /// Blocks across and down.
    pub(crate) fn blocks(&self) -> (i64, i64) {
        (self.n, self.m)
    }
    /// Of part `i` (row by row, `k` a side of a cell) with way `s`: which ways of blocks, and how much of each (together one; none: no light).
    pub(crate) fn at(&self, i: usize, s: [i16; 2]) -> [Option<(u32, f32)>; 4] {
        let k = self.k;
        let at = |x: usize| (x as f32 + 0.5) / k as f32 / BLOCK as f32 - 0.5;
        let (x, y) = (at(i % self.fw), at(i / self.fw));
        let mut o = [None; 4];
        let mut m = 0.0;
        for (n, (a, b)) in [(0, 0), (1, 0), (0, 1), (1, 1)].into_iter().enumerate() {
            let (u, q) = (x.floor() + a as f32, y.floor() + b as f32);
            let k = (1.0 - (x - u).abs()) * (1.0 - (y - q).abs());
            if k > 0.0 {
                if let Some(e) = self.entry(u as i64, q as i64, s) {
                    o[n] = Some((e, k));
                    m += k
                }
            }
        }
        if m > 0.0 {
            return o.map(|e| e.map(|(e, a)| (e, a / m)));
        }
        // (a part beside a seam may have the way of a cell in the next block)
        let (u, q) = (x.round() as i64, y.round() as i64);
        let near = (-1..=1).flat_map(|b| (-1..=1).map(move |a| (a, b))).filter_map(|(a, b)| Some(((a * a + b * b), self.entry(u + a, q + b, s)?))).min_by_key(|e| e.0);
        [near.map(|e| (e.1, 1.0)), None, None, None]
    }
}
impl Patches {
    /// For every part of a cell (row by row, `part` a side) its way in parts of cells; none: the cells say all.
    pub fn fine(&self) -> Option<Vec<Option<[i16; 2]>>> {
        if self.seams.is_empty() {
            return None;
        }
        let (k, w) = (self.part.max(1) as usize, self.w as usize);
        let (fw, all) = (w * k, w * k * self.h as usize * k);
        let cells = self.ways();
        let own = |f: usize| cells[f / fw / k * w + f % fw / k];
        let mut v = Vec::with_capacity(all);
        for c in self.seams.split_ascii_whitespace() {
            let Some((code, n)) = c.split_once('x').and_then(|(k, n)| Some((k.parse::<usize>().ok()?, n.parse::<usize>().ok()?))) else { break };
            for _ in 0..n.min(all - v.len()) {
                v.push(match code.checked_sub(1) { Some(i) => self.ways.get(i).copied(), None => own(v.len()) })
            }
        }
        while v.len() < all {
            v.push(own(v.len()))
        }
        Some(v)
    }
    /// The same with `seams` of these ways of the parts of cells.
    fn seamed(mut self, fine: &[Option<[i16; 2]>]) -> Patches {
        let (k, w) = (self.part.max(1) as usize, self.w as usize);
        let fw = w * k;
        self.seams.clear();
        if k < 2 || fine.len() != fw * self.h as usize * k {
            return self;
        }
        let cells = self.ways();
        let code: Vec<usize> = (0..fine.len())
            .map(|f| if fine[f] == cells[f / fw / k * w + f % fw / k] { 0 } else { fine[f].and_then(|s| self.ways.binary_search(&s).ok()).map_or(0, |i| i + 1) })
            .collect();
        if code.iter().all(|c| *c == 0) {
            return self;
        }
        self.seams = runs(&code);
        self
    }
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
/// `people`: where somebody is; what is not theirs is not taken from them.
pub fn source(p: &Picture, spot: &Spot, not: &[Spot], people: Option<&Mask>) -> Option<[f32; 2]> {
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
    let people = people.filter(|m| ring.iter().filter(|q| m.at(**q) > 0.5).count() * 2 < ring.len());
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
        if !inner.iter().map(go).all(|q| free(&q) && people.is_none_or(|m| m.at(q) < 0.15)) {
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
/// Where everything in a hole is copied from. `covered`: whether a place (shares of the photo) belongs to it. `area`: what it lies in.
fn patchwork(p: &Picture, area: [f32; 4], covered: &(dyn Fn([f32; 2]) -> bool + Sync), not: &(dyn Fn([f32; 2]) -> bool + Sync), o: &Around, (stroke, radius): (&[[f32; 2]], f32), seed: u64, was: &[[f32; 2]]) -> Option<(Patches, f32, Vec<[f32; 2]>)> {
    let Filled { area, w, h, part, ways, light, off, parts, fine: img, hole, taken, plain, open, soft, over, sky } = fill(p, area, covered, not, o, seed, was)?;
    let aspect = p.w as f32 / p.h.max(1) as f32;
    let to = |q: [f32; 2]| [area[0] + (area[2] - area[0]) * q[0] / w as f32, area[1] + (area[3] - area[1]) * q[1] / h as f32];
    let onto = |q: [f32; 2]| { let q = thing::onto(stroke, to(q), aspect); [(q[0] - area[0]) / (area[2] - area[0]) * w as f32, (q[1] - area[1]) / (area[3] - area[1]) * h as f32] };
    let left = if stroke.is_empty() { vec![] } else { hangs::cut_off(&hangs::Made { fine: &img, k: part, hole: &hole, of: &ways, light: &light, plain: &plain, sky: &sky }, &onto, radius / (area[3] - area[1]) * h as f32) };
    let left = left.into_iter().map(|i| to([(i % w) as f32 + 0.5, (i / w) as f32 + 0.5])).collect();
    // only what is in the hole is kept
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for i in (0..w * h).filter(|i| ways[*i].is_some()) {
        (x0, y0, x1, y1) = (x0.min(i % w), y0.min(i / w), x1.max(i % w + 1), y1.max(i / w + 1))
    }
    if x1 <= x0 {
        return None;
    }
    if !plain.is_empty() || !soft.is_empty() {
        // (what is plain goes on from what is around it, and so does what is out of focus)
        (x0, y0, x1, y1) = (x0.saturating_sub(AROUND), y0.saturating_sub(AROUND), (x1 + AROUND).min(w), (y1 + AROUND).min(h))
    }
    let at = |k: usize, c: usize, n: usize| area[k] + (area[k + 2] - area[k]) * c as f32 / n as f32;
    let inner = |i: usize| (i / (x1 - x0) + y0) * w + i % (x1 - x0) + x0;
    let (nw, nh) = (x1 - x0, y1 - y0);
    let v: Vec<Option<[i16; 2]>> = (0..nw * nh).map(|i| ways[inner(i)].map(|s| s.map(|v| v as i16))).collect();
    let l: Vec<[f32; 3]> = (0..nw * nh).map(|i| light[inner(i)]).collect();
    let mut o = Patches::of([at(0, x0, w), at(1, y0, h), at(0, x1, w), at(1, y1, h)], nw as u32, nh as u32, &v);
    o.part = part as u8;
    if !plain.is_empty() {
        o.plain = runs(&(0..nw * nh).map(|i| plain[inner(i)] as usize).collect::<Vec<_>>())
    }
    if !soft.is_empty() {
        o.soft = runs(&(0..nw * nh).map(|i| soft[inner(i)] as usize).collect::<Vec<_>>());
        o.over = (over * 10.0).round() / 10.0
    }
    if !open.is_empty() {
        // (what lies around the hole, and what it is made of)
        let mut b = [x0, y0, x1, y1];
        for (i, s) in ways.iter().enumerate().filter_map(|(i, s)| Some((i, (*s)?))) {
            let at = |v: usize, s: i32, n: usize| { let c = v as i32 + s.div_euclid(part.max(1)); ((c - 4).clamp(0, n as i32) as usize, (c + 6).clamp(0, n as i32) as usize) };
            let ((l, r), (t, u)) = (at(i % w, s[0], w), at(i / w, s[1], h));
            b = [b[0].min(l), b[1].min(t), b[2].max(r), b[3].max(u)]
        }
        let (bw, bh) = (b[2] - b[0], b[3] - b[1]);
        o.reach = [b[0] as i32 - x0 as i32, b[1] as i32 - y0 as i32, bw as i32, bh as i32];
        o.open = runs(&(0..bw * bh).map(|i| open[(i / bw + b[1]) * w + i % bw + b[0]] as usize).collect::<Vec<_>>())
    }
    let k = part.max(1) as usize;
    let o = if parts.is_empty() {
        o
    } else {
        let fine: Vec<Option<[i16; 2]>> = (0..nw * k * nh * k).map(|i| parts[(i / (nw * k) + y0 * k) * w * k + i % (nw * k) + x0 * k].map(|s| s.map(|v| v as i16))).collect();
        o.seamed(&fine)
    };
    // the light of the cells, and then as finely as the seams run
    let was = Patches::block_light(nw, nh, &v, &l);
    let lit = gain::even(&o, &gain::Around { fine: &img, hole: &hole, taken: &taken, w, at: [x0, y0] }, &was);
    Some((o.with_light(&lit), off, left))
}
impl Patches {
    /// How much of the photo is replaced.
    pub fn share(&self) -> f32 {
        let n = self.ways().iter().flatten().count() as f32;
        (self.area[2] - self.area[0]) * (self.area[3] - self.area[1]) * n / (self.w * self.h).max(1) as f32
    }
    /// The ways that most of it comes on, in shares of the photo.
    fn mostly(&self) -> Vec<[f32; 2]> {
        let v = self.ways();
        let n = v.iter().flatten().count();
        let part = self.part.max(1) as f32;
        let unit = [0, 1].map(|k| (self.area[k + 2] - self.area[k]) / [self.w, self.h][k].max(1) as f32 / part);
        self.ways.iter().filter(|s| v.iter().filter(|w| w.as_ref() == Some(s)).count() * 12 > n).map(|s| [s[0] as f32 * unit[0], s[1] as f32 * unit[1]]).collect()
    }
}
/// What a stroke is made anew with.
pub struct Around<'a> {
    /// What else is repaired: nothing is taken from there.
    pub not: &'a [Spot],
    /// Where people are: what is not theirs is not made of them, and what is theirs is made of nothing else.
    pub people: Option<&'a Mask>,
    /// Where the sky is.
    pub sky: Option<&'a Mask>,
    /// The whole of what the stroke is over, and what it left of it.
    pub thing: Option<&'a Thing>,
    pub left: Option<&'a Mask>,
    /// What is there now: another result comes from elsewhere.
    pub was: Option<&'a Patches>,
}
/// `patchwork` of what a stroke covers, or of the whole thing that it is over, and a little around it, and of what it left of it; how badly it meets (`Filled::off`), and where
/// something is cut off that goes on beyond it.
pub fn of_stroke(p: &Picture, s: &Spot, o: &Around, seed: u64) -> Option<(Patches, f32, Vec<[f32; 2]>)> {
    if s.points.is_empty() {
        return None;
    }
    let aspect = p.w as f32 / p.h.max(1) as f32;
    // (a little more than is laid: its soft rim is copied too)
    let r = s.radius * 1.08 + 1.0 / p.h as f32;
    let other = |q: [f32; 2]| o.not.iter().any(|n| n.id != s.id && !n.off && far(&n.points, q, aspect) < n.radius);
    let was = o.was.map(Patches::mostly).unwrap_or_default();
    let mut area = bounds(&s.points, r, aspect);
    if o.thing.is_none() && o.left.is_none() {
        return patchwork(p, area, &|q| far(&s.points, q, aspect) <= r, &other, o, (&s.points, r), seed, &was);
    }
    let near = match o.thing { Some(t) => Some(wide(p, &t.mask)?), None => None };
    let stays = |q: [f32; 2]| o.thing.and_then(|t| t.stay.as_ref()).is_some_and(|m| m.at(q) > 0.25);
    for e in [near.as_ref(), o.left].into_iter().flatten().filter_map(|m| m.bounds()) {
        area = [area[0].min(e.x), area[1].min(e.y), area[2].max(e.x + e.w), area[3].max(e.y + e.h)]
    }
    let of_it = |q: [f32; 2]| !stays(q) && near.as_ref().is_some_and(|m| m.at(q) > 0.3) || !stays(q) && o.left.is_some_and(|m| m.at(q) > 0.3);
    patchwork(p, area, &|q| of_it(q) || far(&s.points, q, aspect) <= r, &other, o, (&s.points, r), seed, &was)
}
/// A mask and a little around it: shadows at its foot, hair. At most 512 long.
fn wide(p: &Picture, m: &Mask) -> Option<Mask> {
    let aspect = p.w as f32 / p.h.max(1) as f32;
    let b = m.bounds()?;
    let r = (b.w * aspect).max(b.h) * 0.035 + 2.0 / p.h as f32;
    let k = 512.0 / p.w.max(p.h) as f32;
    let (w, h) = (((p.w as f32 * k) as u32).max(1), ((p.h as f32 * k) as u32).max(1));
    let v = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let q = [((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32];
            let on = m.at(q) > 0.3 || [1.0, 0.5].iter().any(|s| (0..12).map(|k| k as f32 * std::f32::consts::TAU / 12.0).any(|a| m.at([q[0] + a.cos() * r * s / aspect, q[1] + a.sin() * r * s]) > 0.3));
            on as u8 * 255
        })
        .collect();
    Some(Mask { w, h, v })
}
/// `patchwork` of what a mask covers (a person in the background), and a little around it, but nothing of those who stay; it is not copied from anybody.
pub fn of_mask(p: &Picture, m: &Mask, o: &Behind, seed: u64) -> Option<Patches> {
    let near = wide(p, m)?;
    let e = near.bounds()?;
    let aspect = p.w as f32 / p.h.max(1) as f32;
    patchwork(p, [e.x, e.y, e.x + e.w, e.y + e.h], &|q| near.at(q) > 0.3 && o.stay.at(q) < 0.25 && !o.stand.iter().any(|f| f.away(q, aspect) < 0.16), &|q| o.all.at(q) > 0.1, &Around { not: &[], people: None, sky: None, thing: None, left: None, was: None }, (&[], 0.0), seed, &[]).map(|x| x.0)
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
    /// Where seams were moved off the cells, the parts of cells turn with their photo as the cells do; where they say what their cells say, nothing is written.
    #[test]
    fn parts_of_cells_turn_with_their_photo() {
        let cells: Vec<Option<[i16; 2]>> = (0..12).map(|i| (i % 5 != 0).then_some([i % 3, 1 - i % 2])).collect();
        let mut p = Patches::of([0.125, 0.25, 0.5, 0.75], 4, 3, &cells);
        p.part = 2;
        let same: Vec<Option<[i16; 2]>> = (0..8 * 6).map(|f| cells[f / 8 / 2 * 4 + f % 8 / 2]).collect();
        assert!(p.clone().seamed(&same).seams.is_empty());
        // a part of the third cell has the way of the second one
        let mut fine = same.clone();
        fine[4] = cells[1];
        let p = p.seamed(&fine);
        assert_eq!(p.fine().as_ref(), Some(&fine), "{}", p.seams);
        // and the second and the last cell are plain
        let p = Patches { plain: "0x1 1x1 0x9 1x1".into(), ..p };
        let s = Spot { points: vec![[0.25, 0.5]], radius: 0.125, patches: Some(p), amount: 1.0, ..Default::default() };
        let plain = s.turned(1, 2.0).patches.unwrap().plain().unwrap();
        assert_eq!((0..12).filter(|i| plain[*i]).collect::<Vec<_>>(), [5, 9]);
        assert_eq!(s.turned(1, 2.0).turned(1, 0.5).turned(1, 2.0).turned(1, 0.5), s);
        // the first part of the photo is the last one of the first row now, the one right of it below that, and the one that was moved is where its cell went
        let one = s.turned(1, 2.0).patches.unwrap().fine().unwrap();
        let turn = |w: Option<[i16; 2]>| w.map(|[x, y]| [-y, x]);
        assert_eq!((one.len(), one[5], one[11], one[4 * 6 + 5]), (48, turn(fine[0]), turn(fine[1]), turn(fine[4])));
        assert_eq!(s.turned(2, 2.0).patches.unwrap().fine().unwrap()[47], fine[0].map(|[x, y]| [-x, -y]));
    }
    /// How much of what a stroke replaces comes from a part of a drawn photo.
    fn comes_from(p: &Picture, s: &Spot, people: Option<&Mask>, there: &dyn Fn(f32, f32) -> bool) -> f32 {
        let f = of_stroke(p, s, &Around { not: &[], people, sky: None, thing: None, left: None, was: None }, 1).unwrap().0;
        let (v, part) = (f.ways(), f.part.max(1) as f32);
        let (mut on, mut n) = (0.0, 0.0);
        for (i, way) in v.iter().enumerate().filter_map(|(i, w)| Some((i, w.as_ref()?))) {
            let at = |k: usize, c: f32, m: u32| f.area[k] + (f.area[k + 2] - f.area[k]) * (c + 0.5) / m as f32;
            let q = [at(0, (i as u32 % f.w) as f32 + way[0] as f32 / part, f.w), at(1, (i as u32 / f.w) as f32 + way[1] as f32 / part, f.h)];
            n += 1.0;
            on += there(q[0], q[1]) as u8 as f32
        }
        on / n
    }
    fn drawn(w: u32, h: u32, f: impl Fn(f32, f32) -> [f32; 3]) -> Picture {
        let rgb: Vec<u8> = (0..w * h).flat_map(|i| f((i % w) as f32, (i / w) as f32).map(|v| v.clamp(0.0, 255.0) as u8)).collect();
        Picture::from_rgb(w, h, &rgb)
    }
    /// A bin on a pavement before a wall is replaced by pavement, though the road beside it is smooth and needs no seams.
    #[test]
    fn a_pavement_is_no_road() {
        let hash = |a: f32, b: f32| ((a * 12.9898 + b * 78.233).sin() * 43758.547).fract().abs();
        let kerb = |y: f32| 330.0 - y * 0.25;
        let p = drawn(600, 450, |x, y| {
            let grain = hash(x, y) * 5.0;
            if (395.0..480.0).contains(&x) && (130.0..310.0).contains(&y) {
                return [220.0, 205.0, 40.0];
            }
            if x < kerb(y) {
                return [107.0 + grain; 3];
            }
            if x > 478.0 {
                return [205.0 + grain, 210.0 + grain, 216.0 + grain];
            }
            let row = (y / 14.0).floor();
            let shift = hash(row, 3.0) * 30.0;
            let stone = (hash(((x + shift) / 26.0).floor(), row) - 0.5) * 44.0;
            let joint = (y % 14.0 < 2.5 || (x + shift) % 26.0 < 2.5) as u8 as f32 * 45.0;
            [126.0 + stone - joint + grain, 116.0 + stone - joint + grain, 102.0 + stone - joint + grain]
        });
        let s = Spot { points: [155.0, 220.0, 285.0].map(|y| [437.0 / 600.0, y / 450.0]).to_vec(), radius: 54.0 / 450.0, amount: 1.0, ..Default::default() };
        let road = comes_from(&p, &s, None, &|x, y| x * 600.0 < kerb(y * 450.0));
        assert!(road < 0.05, "{road} of it is road")
    }
    /// A dish before the edge of a roof, which runs aslant with a strip of metal along it: the wall goes on above it and the tiles below it, and so does the strip.
    #[test]
    fn the_edge_of_a_roof_goes_on_behind_a_dish() {
        let hash = |a: f32, b: f32| ((a * 12.9898 + b * 78.233).sin() * 43758.547).fract().abs();
        let across = |x: f32, y: f32| (x - 300.0) * 0.73 + (y - 225.0) * 0.68;
        let p = drawn(600, 450, |x, y| {
            let (d, grain) = (across(x, y), hash(x, y) * 10.0);
            if (x - 290.0).hypot(y - 235.0) < 62.0 {
                [95.0, 97.0, 100.0]
            } else if d < -8.0 {
                [205.0 + grain, 88.0 + grain, 75.0 + grain]
            } else if d < 8.0 {
                [150.0 + grain, 156.0 + grain, 165.0 + grain]
            } else {
                let row = y % 22.0;
                let shade = if row < 4.0 { -55.0 } else { -row * 1.2 };
                [170.0 + shade + grain, 82.0 + shade * 0.5 + grain, 62.0 + shade * 0.4 + grain]
            }
        });
        let s = Spot { points: vec![[290.0 / 600.0, 235.0 / 450.0]], radius: 70.0 / 450.0, amount: 1.0, ..Default::default() };
        let f = of_stroke(&p, &s, &Around { not: &[], people: None, sky: None, thing: None, left: None, was: None }, 1).unwrap().0;
        let (v, part) = (f.ways(), f.part.max(1) as f32);
        // wall, strip or tiles (not at the edges between them)
        let what = |x: f32, y: f32, rim: f32| { let d = across(x, y); if (d.abs() - 8.0).abs() < rim { None } else { Some((d > -8.0) as u8 + (d > 8.0) as u8) } };
        let (mut off, mut n) = ([0.0; 3], [0.0; 3]);
        for (i, way) in v.iter().enumerate().filter_map(|(i, w)| Some((i, w.as_ref()?))) {
            let at = |k: usize, c: f32, m: u32| f.area[k] + (f.area[k + 2] - f.area[k]) * (c + 0.5) / m as f32;
            let place = |a: f32, b: f32| [at(0, (i as u32 % f.w) as f32 + a, f.w) * 600.0, at(1, (i as u32 / f.w) as f32 + b, f.h) * 450.0];
            let (q, from) = (place(0.0, 0.0), place(way[0] as f32 / part, way[1] as f32 / part));
            if let Some(k) = what(q[0], q[1], 3.0) {
                n[k as usize] += 1.0;
                off[k as usize] += (what(from[0], from[1], 0.0) != Some(k)) as u8 as f32
            }
        }
        let off = [0, 1, 2].map(|k| off[k] / n[k]);
        assert!(off.iter().all(|v| *v < 0.08), "of the wall, the strip and the tiles {off:?} is something else")
    }
    /// Twigs before a sky that a stroke goes over: it is made of sky where no twig is, and all of it takes its colours from around.
    #[test]
    fn a_sky_is_made_of_sky() {
        let hash = |a: f32, b: f32| ((a * 12.9898 + b * 78.233).sin() * 43758.547).fract().abs();
        let twig = |x: f32, y: f32| x < 420.0 && y < 300.0 && ((x + y * 0.4) % 34.0 < 3.0 || (y - x * 0.3).rem_euclid(43.0) < 3.0);
        let p = drawn(600, 450, |x, y| if twig(x, y) { [60.0, 52.0, 45.0] } else { let (n, t) = (hash(x, y) * 4.0, (x + y * 2.0) / 1500.0); [95.0 + 110.0 * t + n, 135.0 + 70.0 * t + n, 200.0 + 30.0 * t + n] });
        let s = Spot { points: vec![[0.2, 0.2], [0.45, 0.2], [0.45, 0.35], [0.2, 0.35]], radius: 0.12, amount: 1.0, ..Default::default() };
        // (a cell is larger than a twig)
        let near = |x: f32, y: f32| (0..9).any(|k| twig(x * 600.0 + (k % 3) as f32 * 2.0 - 2.0, y * 450.0 + (k / 3) as f32 * 2.0 - 2.0));
        let twigs = comes_from(&p, &s, None, &near);
        assert!(twigs < 0.01, "{twigs} of it is twigs");
        let f = of_stroke(&p, &s, &Around { not: &[], people: None, sky: None, thing: None, left: None, was: None }, 1).unwrap().0;
        let plain = f.plain().expect("nothing is plain");
        let (of_it, all) = f.ways().iter().zip(&plain).filter(|x| x.0.is_some()).fold((0, 0), |s, x| (s.0 + *x.1 as i32, s.1 + 1));
        assert_eq!(of_it, all, "cells of the hole that take their colours from around")
    }
    /// A photo of a hill, more or less rough, under a sky that is bluer above and lighter to one side, with a pole before both; where the sky is in it; and the edge of the hill at a place.
    fn hill(pole: bool, rough: f32) -> (Picture, Mask, impl Fn(f32) -> f32) {
        let hash = |a: f32, b: f32| ((a * 12.9898 + b * 78.233).sin() * 43758.547).fract().abs();
        let edge = |x: f32| 250.0 + 0.11 * (x - 300.0) + 5.0 * (x / 45.0).sin();
        let on = move |x: f32, y: f32| pole && (x - 300.0).abs() < 9.0 && (60.0..400.0).contains(&y);
        let p = drawn(600, 450, move |x, y| {
            let grain = hash(x, y) * 4.0;
            if on(x, y) {
                return [72.0, 74.0, 78.0];
            }
            if y < edge(x) {
                let t = (x + y * 2.0) / 1500.0;
                return [95.0 + 110.0 * t + grain, 135.0 + 70.0 * t + grain, 200.0 + 30.0 * t + grain];
            }
            let clump = (hash((x / 7.0).floor(), (y / 5.0).floor()) - 0.5) * rough;
            [112.0 + clump + grain, 118.0 + clump + grain, 62.0 + clump + grain]
        });
        let sky = Mask { w: 600, h: 450, v: (0..600 * 450).map(|i| { let (x, y) = ((i % 600) as f32, (i / 600) as f32); (y < edge(x) && !on(x, y)) as u8 * 255 }).collect() };
        (p, sky, edge)
    }
    /// A pole that stands half before the sky and half before a hill: above the edge of the hill its place is made of sky, which takes its colours from around, and below
    /// it of the hill; and the edge goes on through it, without a step.
    #[test]
    fn the_edge_of_a_hill_goes_on_behind_a_pole() {
        // (of grass that is rough a piece fits better here or there than where its edge is)
        [40.0, 130.0].into_iter().for_each(|r| the_edge_goes_on(r, false));
        // (and where a piece of the sky beside the pole was not seen as such)
        the_edge_goes_on(40.0, true)
    }
    fn the_edge_goes_on(rough: f32, missed: bool) {
        let (p, mut sky, edge) = hill(true, rough);
        if missed {
            (0..600 * 450).filter(|i| (225..292).contains(&(i % 600)) && (130..210).contains(&(i / 600))).for_each(|i| sky.v[i] = 0)
        }
        let s = Spot { points: vec![[0.5, 72.0 / 450.0], [0.5, 390.0 / 450.0]], radius: 26.0 / 450.0, amount: 1.0, ..Default::default() };
        let f = of_stroke(&p, &s, &Around { not: &[], people: None, sky: Some(&sky), thing: None, left: None, was: None }, 1).unwrap().0;
        let k = f.part.max(1) as usize;
        let (fw, fh) = (f.w as usize * k, f.h as usize * k);
        let cells = f.ways();
        let ways = f.fine().unwrap_or_else(|| (0..fw * fh).map(|i| cells[i / fw / k * f.w as usize + i % fw / k]).collect());
        let size = [(f.area[2] - f.area[0]) * 600.0 / fw as f32, (f.area[3] - f.area[1]) * 450.0 / fh as f32];
        let at = |x: f32, y: f32| [f.area[0] * 600.0 + (x + 0.5) * size[0], f.area[1] * 450.0 + (y + 0.5) * size[1]];
        // what is laid on a part of a cell: how far above the edge it is where it comes from (none: it is the pole)
        let above = |x: usize, y: usize| ways[y * fw + x].map(|s| { let q = at(x as f32 + s[0] as f32, y as f32 + s[1] as f32); edge(q[0]) - q[1] });
        let (mut wrong, mut n, mut steps) = (0.0, 0.0, vec![]);
        for x in 0..fw {
            let column: Vec<(f32, f32)> = (0..fh).filter_map(|y| Some((at(x as f32, y as f32)[1], above(x, y)?))).collect();
            let here = edge(at(x as f32, 0.0)[0]);
            for (y, a) in &column {
                if (y - here).abs() > 6.0 {
                    n += 1.0;
                    wrong += ((*a > 0.0) != (*y < here)) as u8 as f32
                }
            }
            // where the sky ends in this column
            if let Some(i) = column.iter().position(|(_, a)| *a < 0.0).filter(|i| *i > 0) {
                steps.push(column[i].0 - here)
            }
        }
        let wrong = wrong / f32::max(n, 1.0);
        assert!(wrong < 0.01, "{wrong} of it is sky below the edge, or hill above it");
        assert!(steps.len() > 20, "the edge is nowhere");
        let jump = steps.windows(2).map(|w| (w[0] - w[1]).abs()).fold(0.0, f32::max);
        println!("the edge is off by {:.1} at most, and jumps by {jump:.1}", steps.iter().fold(0f32, |a, b| a.max(b.abs())));
        assert!(steps.iter().all(|v| v.abs() < 5.0) && jump < 3.0, "of a hill that is {rough} rough the edge is off by {steps:?}");
        // the sky is plain up to the edge, and nothing below it is
        let (plain, (_, open)) = (f.plain().expect("nothing is plain"), f.open().expect("it ends nowhere"));
        assert!(open.iter().any(|v| *v) && !open.iter().all(|v| *v));
        let cell = [size[0] * k as f32, size[1] * k as f32];
        for i in (0..cells.len()).filter(|i| cells[*i].is_some()) {
            let q = [f.area[0] * 600.0 + ((i % f.w as usize) as f32 + 0.5) * cell[0], f.area[1] * 450.0 + ((i / f.w as usize) as f32 + 0.5) * cell[1]];
            let d = edge(q[0]) - q[1];
            assert!(d.abs() < cell[1] * 3.5 || plain[i] == (d > 0.0), "{d} px above the edge plain is {}", plain[i])
        }
    }
    /// What shows nothing but sky turns with its photo: four quarters are what it was, and after one the cells are where they are then.
    #[test]
    fn the_sky_of_a_hole_turns_with_its_photo() {
        let cells: Vec<Option<[i16; 2]>> = (0..12).map(|i| (i % 5 != 0).then_some([i % 3, 1 - i % 2])).collect();
        // cells from two left of the patches and one above them: five across and three down
        let p = Patches { plain: "1x3 0x9".into(), reach: [-2, -1, 5, 3], open: "1x2 0x6 1x1 0x6".into(), left: vec![[0.25, 0.75]], soft: "0x2 1x3 0x7".into(), over: 6.0, part: 1, ..Patches::of([0.125, 0.25, 0.5, 0.75], 4, 3, &cells) };
        let s = Spot { points: vec![[0.25, 0.5]], radius: 0.125, patches: Some(p.clone()), amount: 1.0, ..Default::default() };
        let one = s.turned(1, 2.0);
        assert_eq!(one.left(), [[0.25, 0.25]]);
        let q = one.patches.unwrap();
        // (three across and four down now: what was one above is one to the right of them)
        let ((r, v), (was, old)) = (q.open().unwrap(), p.open().unwrap());
        assert_eq!(r, [1, -2, 3, 5]);
        for (i, on) in old.iter().enumerate() {
            let (x, y) = (i as i32 % was[2] + was[0], i as i32 / was[2] + was[1]);
            let (u, w) = (2 - y - r[0], x - r[1]);
            assert_eq!(v[(w * r[2] + u) as usize], *on, "cell {x}, {y}")
        }
        for (n, turns) in [(1, 4), (2, 2), (3, 4)] {
            let mut t = s.clone();
            (0..turns).for_each(|k| t = t.turned(n, if n % 2 == 1 && k % 2 == 1 { 0.5 } else { 2.0 }));
            assert_eq!(t, s, "{turns} times {n} quarters")
        }
    }
    /// A version that does not know what came later reads the cells up to it, and what it writes back is what it read: nothing is lost on the way through it.
    #[test]
    fn what_came_later_goes_through_versions_before() {
        #[derive(Serialize, Deserialize)]
        struct Before {
            area: [f32; 4],
            w: u32,
            h: u32,
            part: u8,
            ways: Vec<[i16; 2]>,
            cells: String,
            #[serde(default)]
            plain: String,
        }
        let cells: Vec<Option<[i16; 2]>> = (0..12).map(|i| (i % 5 != 0).then_some([i % 3, 1 - i % 2])).collect();
        let plain = Patches { plain: "1x3 0x9".into(), part: 2, ..Patches::of([0.125, 0.25, 0.5, 0.75], 4, 3, &cells) };
        let sky = Patches { reach: [-2, -1, 5, 3], open: "1x2 0x6 1x1 0x6".into(), ..plain.clone() };
        let soft = Patches { plain: String::new(), soft: "1x5 0x7".into(), over: 8.3, ..plain.clone() };
        for p in [soft.clone(), Patches { left: vec![[0.25, 0.75]], ..soft }, plain.clone(), sky.clone(), Patches { left: vec![[0.25, 0.1234567]], ..plain }, Patches { left: vec![[0.25, 0.75], [0.5, 1e-9]], ..sky }] {
            let text = serde_json::to_string(&p).unwrap();
            assert_eq!(serde_json::from_str::<Patches>(&text).unwrap(), p);
            let before: Before = serde_json::from_str(&text).unwrap();
            // (as it reads them)
            let read = before.cells.split_ascii_whitespace().map_while(|c| { let (k, n) = c.split_once('x')?; Some((k.parse::<usize>().ok()?, n.parse::<usize>().ok()?)) }).collect::<Vec<_>>();
            assert_eq!(read.iter().map(|x| x.1).sum::<usize>(), 12, "{}", before.cells);
            assert_eq!(serde_json::from_str::<Patches>(&serde_json::to_string(&before).unwrap()).unwrap(), p)
        }
        // what a file says wrongly is none
        for cells in ["0x12 ~ ", "0x12 ~ 1,2 | 1x4", "0x12 ~ a,b,c,d | | x,y 0.1", "0x12 ~ 1,2,3,4 | 1x1 | nan,0.5"] {
            let p: Patches = serde_json::from_value(serde_json::json!({"w": 4, "h": 3, "cells": cells})).unwrap();
            assert!(p.left.is_empty() && p.cells == "0x12", "{cells}: {p:?}")
        }
    }
    /// A speck that a stroke around it leaves in the middle goes with the thing when all of that goes, and is laid as what is beside it; nothing else changes.
    #[test]
    fn nothing_stays_in_the_middle_of_a_thing() {
        let hash = |a: f32, b: f32| ((a * 12.9898 + b * 78.233).sin() * 43758.547).fract().abs();
        let p = drawn(600, 450, |x, y| if (x - 300.0).hypot(y - 225.0) < 50.0 { [200.0, 40.0, 50.0] } else { [130.0, 120.0, 105.0].map(|c| c + (hash((x / 4.0).floor(), (y / 4.0).floor()) - 0.5) * 30.0) });
        let ring: Vec<[f32; 2]> = (0..=24).map(|k| k as f32 / 24.0 * std::f32::consts::TAU).map(|a| [(300.0 + a.cos() * 31.0) / 600.0, (225.0 + a.sin() * 31.0) / 450.0]).collect();
        let s = Spot { points: ring, radius: 24.0 / 450.0, amount: 1.0, ..Default::default() };
        let none = Mask { w: 4, h: 3, v: vec![0; 12] };
        let of = |left: Option<&Mask>| { let f = of_stroke(&p, &s, &Around { not: &[], people: None, sky: None, thing: None, left, was: None }, 1).unwrap().0; (f.ways(), f) };
        let ((was, f), (now, g)) = (of(None), of(Some(&none)));
        assert_eq!((f.w, f.h), (g.w, g.h));
        let mid = |f: &Patches| { let at = |k: usize, v: f32, n: u32| ((v - f.area[k]) / (f.area[k + 2] - f.area[k]) * n as f32) as usize; at(1, 0.5, f.h) * f.w as usize + at(0, 0.5, f.w) };
        assert!(was[mid(&f)].is_none() && now[mid(&g)].is_some(), "the speck: {:?} and {:?}", was[mid(&f)], now[mid(&g)]);
        assert!(was.iter().zip(&now).all(|(a, b)| a.is_none() || a == b), "the rest is another one")
    }
    /// Of a pole of which a stroke covers the upper part it is said that it goes on below it, before a hill as before the sky; of one that a stroke covers nothing is.
    #[test]
    fn what_goes_on_beyond_a_stroke_is_told() {
        let (p, sky, _) = hill(true, 40.0);
        let of = |from: f32, to: f32, sky: Option<&Mask>| { let s = Spot { points: vec![[0.5, from / 450.0], [0.5, to / 450.0]], radius: 26.0 / 450.0, amount: 1.0, ..Default::default() }; of_stroke(&p, &s, &Around { not: &[], people: None, sky, thing: None, left: None, was: None }, 1).unwrap().2 };
        for m in [None, Some(&sky)] {
            assert_eq!(of(72.0, 390.0, m), Vec::<[f32; 2]>::new(), "over all of it");
            for (to, what) in [(180.0, "before the sky"), (310.0, "before the hill")] {
                let v = of(72.0, to, m);
                assert!(v.len() == 1 && (v[0][0] * 600.0 - 300.0).abs() < 12.0 && (v[0][1] * 450.0 - to - 28.0).abs() < 12.0, "{what} it ends at {v:?}")
            }
        }
        // nothing is cut where only the sky, the hill and its edge are
        let (p, sky, _) = hill(false, 40.0);
        for y in [120.0, 250.0, 350.0] {
            let s = Spot { points: vec![[0.5, y / 450.0], [0.55, y / 450.0]], radius: 40.0 / 450.0, amount: 1.0, ..Default::default() };
            let v = of_stroke(&p, &s, &Around { not: &[], people: None, sky: Some(&sky), thing: None, left: None, was: None }, 1).unwrap().2;
            assert!(v.is_empty(), "at {y} something is cut: {v:?}")
        }
    }
    /// A pavement of stones in rows: of the hole of a thing on it, the seams between the areas of a patchwork run where both sides lay the same, not straight
    /// along the cells: what both lay at a seam differs much less than at the seams of the cells alone.
    #[test]
    fn seams_run_where_both_sides_agree() {
        let hash = |a: f32, b: f32| ((a * 12.9898 + b * 78.233).sin() * 43758.547).fract().abs();
        let (w, h) = (600u32, 450u32);
        let p = drawn(w, h, |x, y| {
            if (x - 300.0).hypot(y - 230.0) < 70.0 {
                return [200.0, 40.0, 50.0];
            }
            let row = (y / 17.0).floor();
            let shift = hash(row, 3.0) * 40.0;
            let stone = (hash(((x + shift) / 31.0).floor(), row) - 0.5) * 50.0;
            let joint = (y % 17.0 < 2.5 || (x + shift) % 31.0 < 2.5) as u8 as f32 * 60.0;
            let grain = hash(x, y) * 8.0;
            [130.0 + stone - joint + grain, 120.0 + stone - joint + grain, 105.0 + stone - joint + grain]
        });
        let s = Spot { points: vec![[0.5, 230.0 / 450.0]], radius: 80.0 / 450.0, amount: 1.0, ..Default::default() };
        let f = of_stroke(&p, &s, &Around { not: &[], people: None, sky: None, thing: None, left: None, was: None }, 1).unwrap().0;
        let fine = f.fine().expect("the seams stay where the cells have them");
        let k = f.part.max(1) as usize;
        let (fw, fh) = (f.w as usize * k, f.h as usize * k);
        let cells = f.ways();
        let coarse: Vec<Option<[i16; 2]>> = (0..fw * fh).map(|i| cells[i / fw / k * f.w as usize + i % fw / k]).collect();
        // what a way lays on a part of a cell
        let size = [(f.area[2] - f.area[0]) * w as f32 / fw as f32, (f.area[3] - f.area[1]) * h as f32 / fh as f32];
        let lay = |i: usize, s: [i16; 2]| {
            let (x, y) = ((f.area[0] * w as f32 + ((i % fw) as f32 + 0.5 + s[0] as f32) * size[0]) as u32, (f.area[1] * h as f32 + ((i / fw) as f32 + 0.5 + s[1] as f32) * size[1]) as u32);
            let q = (y.min(h - 1) * w + x.min(w - 1)) as usize * 4;
            [0, 1, 2].map(|c| p.bgra[q + 2 - c] as f32 / 255.0)
        };
        let differ = |a: [f32; 3], b: [f32; 3]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
        // (in the light that each way has there, as it is laid)
        let at_seams = |v: &[Option<[i16; 2]>]| {
            let light = f.fine_light(v);
            let lit = |c: [f32; 3], i: usize| [0, 1, 2].map(|k| c[k] * light.get(i).map_or(1.0, |l| (l[k] / 2.2).exp()));
            let (mut s, mut n) = (0.0, 0.0);
            for i in 0..fw * fh {
                for j in [i + 1, i + fw].into_iter().filter(|j| *j < fw * fh && (*j != i + 1 || j % fw != 0)) {
                    if let (Some(a), Some(b)) = (v[i], v[j]) && a != b {
                        s += differ(lit(lay(i, a), i), lit(lay(i, b), j)) + differ(lit(lay(j, a), i), lit(lay(j, b), j));
                        n += 1.0
                    }
                }
            }
            (s / f32::max(n, 1.0), n)
        };
        let ((was, along), (now, seams)) = (at_seams(&coarse), at_seams(&fine));
        println!("along the cells {was:.3} ({along} places), moved {now:.3} ({seams})");
        assert!(along > 40.0 && now < was * 0.85, "{now} where the cells had {was}")
    }
    /// How far what the areas of a patchwork lay, in the light they have there, is lighter or darker than what meets it (powers of e): where two of them meet (of
    /// every two, all along), and where they meet what is around the hole (`outside`: whether a place of the photo is outside it).
    fn steps(p: &Picture, f: &Patches, outside: &dyn Fn(f32, f32) -> bool) -> (f32, f32) {
        let k = f.part.max(1) as usize;
        let (fw, fh) = (f.w as usize * k, f.h as usize * k);
        let cells = f.ways();
        let of_cells = |i: usize| cells[i / fw / k * f.w as usize + i % fw / k];
        let fine = f.fine();
        let ways: Vec<Option<[i16; 2]>> = fine.clone().unwrap_or_else(|| (0..fw * fh).map(of_cells).collect());
        let light: Vec<[f32; 3]> = match &fine {
            Some(v) => f.fine_light(v),
            None => { let l = f.light(); (0..fw * fh).map(|i| l.get(i / fw / k * f.w as usize + i % fw / k).copied().unwrap_or_default()).collect() }
        };
        let size = [(f.area[2] - f.area[0]) * p.w as f32 / fw as f32, (f.area[3] - f.area[1]) * p.h as f32 / fh as f32];
        // the light of a place of the photo, the mean of what is around it
        let look = |x: f32, y: f32| {
            let mut s = [0f32; 3];
            for (a, b) in (-1..=1).flat_map(|b| (-1..=1).map(move |a| (a, b))) {
                let (u, v) = ((x as i64 + a).clamp(0, p.w as i64 - 1) as usize, (y as i64 + b).clamp(0, p.h as i64 - 1) as usize);
                (0..3).for_each(|c| s[c] += areas::power(p.bgra[(v * p.w as usize + u) * 4 + 2 - c] as f32 / 255.0) / 9.0)
            }
            s
        };
        let at = |i: usize, dx: f32, dy: f32| ((f.area[0] * p.w as f32 + ((i % fw) as f32 + 0.5 + dx) * size[0]), (f.area[1] * p.h as f32 + ((i / fw) as f32 + 0.5 + dy) * size[1]));
        let lay = |i: usize, s: [i16; 2], dx: f32, dy: f32| { let (x, y) = at(i, s[0] as f32 + dx, s[1] as f32 + dy); look(x, y) };
        let lit = |c: [f32; 3], l: [f32; 3]| [0, 1, 2].map(|n| c[n] + l[n]);
        let (mut seams, mut rims): (std::collections::HashMap<([i16; 2], [i16; 2]), ([f32; 3], f32)>, std::collections::HashMap<[i16; 2], ([f32; 3], f32)>) = Default::default();
        for i in 0..fw * fh {
            let Some(a) = ways[i] else { continue };
            for (dx, dy) in [(1i64, 0i64), (0, 1), (-1, 0), (0, -1)] {
                let (u, v) = ((i % fw) as i64 + dx, (i / fw) as i64 + dy);
                let j = (u >= 0 && v >= 0 && u < fw as i64 && v < fh as i64).then(|| v as usize * fw + u as usize);
                match j.and_then(|j| ways[j].map(|b| (j, b))) {
                    Some((j, b)) if a != b && dx + dy > 0 => {
                        let (p, q) = (lit(lay(i, a, 0.0, 0.0), light[i]), lit(lay(i, b, 0.0, 0.0), light[j]));
                        let (r, t) = (lit(lay(i, a, dx as f32, dy as f32), light[i]), lit(lay(i, b, dx as f32, dy as f32), light[j]));
                        let e = seams.entry((a.min(b), a.max(b))).or_default();
                        let sign = if a < b { 0.5 } else { -0.5 };
                        (0..3).for_each(|n| e.0[n] += sign * (p[n] - q[n] + r[n] - t[n]));
                        e.1 += 1.0
                    }
                    None => {
                        let (x, y) = at(i, dx as f32, dy as f32);
                        if outside(x, y) {
                            let (c, o) = (lit(lay(i, a, dx as f32, dy as f32), light[i]), look(x, y));
                            let e = rims.entry(a).or_default();
                            (0..3).for_each(|n| e.0[n] += c[n] - o[n]);
                            e.1 += 1.0
                        }
                    }
                    _ => {}
                }
            }
        }
        let rms = |v: Vec<([f32; 3], f32)>| { let n: f32 = v.iter().map(|x| x.1).sum(); (v.iter().map(|(s, m)| s.iter().map(|c| (c / m).powi(2)).sum::<f32>() / 3.0 * m).sum::<f32>() / n.max(1.0)).sqrt() };
        (rms(seams.into_values().collect()), rms(rims.into_values().collect()))
    }
    /// A brick wall that a lamp lights from one side, or light from above, with a thing before it: what is copied from where it is light and from where it is dark
    /// meets as light as the one the other is, and so does what it is laid beside.
    #[test]
    fn areas_in_other_light_meet() {
        let hash = |a: f32, b: f32| ((a * 12.9898 + b * 78.233).sin() * 43758.547).fract().abs();
        let (w, h) = (600u32, 450u32);
        let s = Spot { points: vec![[0.5, 0.5]], radius: 100.0 / 450.0, amount: 1.0, ..Default::default() };
        let lamp = |x: f32, _: f32| 1.4 / (1.0 + ((x - 60.0) / 220.0).powi(2));
        let sky = |_: f32, y: f32| 1.25 - 0.9 * y / 450.0;
        for (name, light) in [("a lamp", &lamp as &dyn Fn(f32, f32) -> f32), ("the sky", &sky)] {
            let p = drawn(w, h, |x, y| {
                if (x - 300.0).hypot(y - 225.0) < 90.0 {
                    return [30.0, 90.0, 170.0];
                }
                let row = (y / 15.0).floor();
                let joint = if y % 15.0 < 2.0 || (x + row * 11.0) % 30.0 < 2.0 { -35.0 } else { 0.0 };
                let rough = (hash((x / 3.0).floor(), (y / 3.0).floor()) - 0.5) * 16.0 + (hash(x, y) - 0.5) * 8.0;
                [150.0, 140.0, 125.0].map(|c| (c + rough + joint) * light(x, y))
            });
            let f = of_stroke(&p, &s, &Around { not: &[], people: None, sky: None, thing: None, left: None, was: None }, 1).unwrap().0;
            let (seam, rim) = steps(&p, &f, &|x, y| (x - 300.0).hypot(y - 225.0) > 110.0);
            println!("{name}: where areas meet {seam:.4}, at the rim {rim:.4}");
            assert!(seam < 0.006 && rim < 0.02, "in the light of {name} areas differ by {seam} where they meet, by {rim} at the rim")
        }
    }
    /// What stands beside people is not made of them, however well they would fit; what is within somebody is made of nothing else.
    #[test]
    fn a_wall_is_not_made_of_people() {
        // a post in a wall is covered by a sign; the only other thing like it is the tie of somebody
        let p = drawn(600, 450, |x, y| {
            let grain = ((x * 12.9898 + y * 78.233).sin() * 43758.547).fract() * 6.0;
            if (x - 400.0).hypot(y - 100.0) < 30.0 { return [40.0, 60.0, 170.0] }
            if (x - 400.0).abs() < 14.0 && (56.0..144.0).contains(&y) || (x - 300.0).abs() < 14.0 && y > 20.0 { [70.0 + grain, 44.0 + grain, 40.0 + grain] } else { [150.0 + grain; 3] }
        });
        let on = |x: f32, y: f32| (x * 600.0 - 300.0).abs() < 55.0 && y * 450.0 > 10.0;
        let m = Mask { w: 300, h: 225, v: (0..300 * 225).map(|i| on((i % 300) as f32 / 300.0, (i / 300) as f32 / 225.0) as u8 * 255).collect() };
        let at = |x: f32, y: f32| Spot { points: vec![[x / 600.0, y / 450.0]], radius: 36.0 / 450.0, amount: 1.0, ..Default::default() };
        let (without, with) = (comes_from(&p, &at(400.0, 100.0), None, &on), comes_from(&p, &at(400.0, 100.0), Some(&m), &on));
        assert!(without > 0.3, "{without}: they would fit");
        assert!(with == 0.0, "{with} of the wall is somebody");
        let own = comes_from(&p, &at(300.0, 250.0), Some(&m), &on);
        assert!(own > 0.99, "{own} of somebody is somebody")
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
        let f = of_stroke(&p, &s, &Around { not: &[], people: None, sky: None, thing: None, left: None, was: None }, 1).unwrap().0;
        let (v, part) = (f.ways(), f.part.max(1) as f32);
        let (mut blue, mut n) = (0, 0);
        for (i, way) in v.iter().enumerate().filter_map(|(i, w)| Some((i, w.as_ref()?))) {
            let at = |k: usize, c: f32, m: u32| f.area[k] + (f.area[k + 2] - f.area[k]) * (c + 0.5) / m as f32;
            let (x, y) = (at(0, (i as u32 % f.w) as f32 + way[0] as f32 / part, f.w), at(1, (i as u32 / f.w) as f32 + way[1] as f32 / part, f.h));
            let q = (((y * h as f32) as u32).min(h - 1) * w + ((x * w as f32) as u32).min(w - 1)) as usize * 3;
            n += 1;
            blue += (rgb[q + 2] > 120) as i32
        }
        assert!(n > 100 && blue * 50 < n, "{blue} of {n} come from a badge")
    }
}
