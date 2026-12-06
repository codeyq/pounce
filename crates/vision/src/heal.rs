//! What repairs a place of a photograph: from where it is taken. One place for a spot (what is around it there is as here), or a patchwork for what is larger:
//! for every place of the hole the place it is copied from, so that the same patchwork is laid at any size of the picture, in full detail.
use crate::frames::Picture;
use crate::mask::{Mask, away};
use pn_base::*;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

mod areas;
pub(crate) mod cut;
mod fill;
mod find;
mod outline;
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
#[serde(default)]
pub struct Patches {
    /// Left, top, right, bottom.
    pub area: [f32; 4],
    pub w: u32,
    pub h: u32,
    /// Parts of a cell that the ways are told in (0: whole cells).
    #[serde(skip_serializing_if = "none")]
    pub part: u8,
    /// The ways that there are, in parts of cells.
    pub ways: Vec<[i16; 2]>,
    /// Row by row: the way of so many cells ("3x12 0x4"); 0: nothing is copied there, n: way n - 1.
    pub cells: String,
    /// How much lighter it is than where it comes from: of every block of cells, for each way in it, red, green and blue (one byte each, base64).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub light: String,
}
fn nothing(v: &f32) -> bool {
    *v == 0.0
}
/// The share of a photo that is replaced, where that is more than is made without traces most of the time. `off`: how badly it meets.
pub fn too_much(share: f32, off: f32) -> f32 {
    if share > 0.03 && off > 0.5 { (share * 1e4).round() / 1e4 } else { 0.0 }
}
fn none(v: &u8) -> bool {
    *v == 0
}
/// Cells that have one light together, and the most there is of it (a power of e).
const BLOCK: usize = 4;
const LIGHT: f32 = 0.7;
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
        let cell = |i: u32| { let (x, y) = from(i % w, i / w); (y * self.w + x) as usize };
        let v: Vec<Option<[i16; 2]>> = (0..w * h).map(|i| old[cell(i)].map(|d| way(d, quarters))).collect();
        let mut o = Patches::of([a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])], w, h, &v);
        o.part = self.part;
        let lit = self.light();
        if lit.is_empty() { o } else { o.lit(&v, &(0..w * h).map(|i| lit[cell(i)]).collect::<Vec<_>>()) }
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
    fn lit(mut self, v: &[Option<[i16; 2]>], light: &[[f32; 3]]) -> Patches {
        let (w, h) = (self.w as usize, self.h as usize);
        let n = w.div_ceil(BLOCK);
        let mut sum: std::collections::HashMap<(usize, [i16; 2]), ([f32; 3], f32)> = Default::default();
        for (i, s) in v.iter().enumerate().filter_map(|(i, s)| Some((i, (*s)?))) {
            let e = sum.entry((i / w / BLOCK * n + i % w / BLOCK, s)).or_default();
            (0..3).for_each(|k| e.0[k] += light[i][k]);
            e.1 += 1.0
        }
        let d: Vec<u8> = Patches::blocks(w, h, v).iter().flat_map(|b| { let (s, n) = sum[b]; s.map(|v| (v / n / LIGHT * 127.0).round().clamp(-127.0, 127.0) as i8 as u8) }).collect();
        if d.iter().any(|v| *v != 0) {
            self.light = base64_encode(&d)
        }
        self
    }
    /// For every cell how much lighter it is than where it comes from (powers of e); empty: nowhere.
    pub fn light(&self) -> Vec<[f32; 3]> {
        let v = self.ways();
        let (w, h) = (self.w as usize, self.h as usize);
        let Some(d) = base64_decode(&self.light).ok().filter(|d| !d.is_empty()) else { return vec![] };
        let of: std::collections::HashMap<(usize, [i16; 2]), [f32; 3]> =
            Patches::blocks(w, h, &v).into_iter().zip(d.as_chunks::<3>().0).map(|(b, c)| (b, c.map(|v| v as i8 as f32 / 127.0 * LIGHT))).collect();
        let n = w.div_ceil(BLOCK);
        (0..w * h)
            .map(|i| {
                let Some(s) = v[i] else { return [0.0; 3] };
                // between the blocks around it that have the same way
                let at = |x: usize| (x as f32 + 0.5) / BLOCK as f32 - 0.5;
                let (x, y) = (at(i % w), at(i / w));
                let (mut t, mut m) = ([0f32; 3], 0.0);
                for (a, b) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (u, q) = (x.floor() + a as f32, y.floor() + b as f32);
                    let k = (1.0 - (x - u).abs()) * (1.0 - (y - q).abs());
                    if u >= 0.0 && q >= 0.0 && (u as usize) < n && k > 0.0 {
                        if let Some(c) = of.get(&(q as usize * n + u as usize, s)) {
                            (0..3).for_each(|c2| t[c2] += c[c2] * k);
                            m += k
                        }
                    }
                }
                if m > 0.0 { t.map(|v| v / m) } else { [0.0; 3] }
            })
            .collect()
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
fn patchwork(p: &Picture, area: [f32; 4], covered: &(dyn Fn([f32; 2]) -> bool + Sync), not: &(dyn Fn([f32; 2]) -> bool + Sync), people: Option<&Mask>, seed: u64, was: &[[f32; 2]]) -> Option<(Patches, f32)> {
    let Filled { area, w, h, part, ways, light, off } = fill(p, area, covered, not, people, seed, was)?;
    // only what is in the hole is kept
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for i in (0..w * h).filter(|i| ways[*i].is_some()) {
        (x0, y0, x1, y1) = (x0.min(i % w), y0.min(i / w), x1.max(i % w + 1), y1.max(i / w + 1))
    }
    if x1 <= x0 {
        return None;
    }
    let at = |k: usize, c: usize, n: usize| area[k] + (area[k + 2] - area[k]) * c as f32 / n as f32;
    let inner = |i: usize| (i / (x1 - x0) + y0) * w + i % (x1 - x0) + x0;
    let (nw, nh) = (x1 - x0, y1 - y0);
    let v: Vec<Option<[i16; 2]>> = (0..nw * nh).map(|i| ways[inner(i)].map(|s| s.map(|v| v as i16))).collect();
    let l: Vec<[f32; 3]> = (0..nw * nh).map(|i| light[inner(i)]).collect();
    let mut o = Patches::of([at(0, x0, w), at(1, y0, h), at(0, x1, w), at(1, y1, h)], nw as u32, nh as u32, &v);
    o.part = part as u8;
    Some((o.lit(&v, &l), off))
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
    /// The whole of what the stroke is over, and what it left of it.
    pub thing: Option<&'a Thing>,
    pub left: Option<&'a Mask>,
    /// What is there now: another result comes from elsewhere.
    pub was: Option<&'a Patches>,
}
/// `patchwork` of what a stroke covers, or of the whole thing that it is over, and a little around it, and of what it left of it; and how badly it meets (`Filled::off`).
pub fn of_stroke(p: &Picture, s: &Spot, o: &Around, seed: u64) -> Option<(Patches, f32)> {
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
        return patchwork(p, area, &|q| far(&s.points, q, aspect) <= r, &other, o.people, seed, &was);
    }
    let near = match o.thing { Some(t) => Some(wide(p, &t.mask)?), None => None };
    let stays = |q: [f32; 2]| o.thing.and_then(|t| t.stay.as_ref()).is_some_and(|m| m.at(q) > 0.25);
    for e in [near.as_ref(), o.left].into_iter().flatten().filter_map(|m| m.bounds()) {
        area = [area[0].min(e.x), area[1].min(e.y), area[2].max(e.x + e.w), area[3].max(e.y + e.h)]
    }
    let of_it = |q: [f32; 2]| !stays(q) && near.as_ref().is_some_and(|m| m.at(q) > 0.3) || !stays(q) && o.left.is_some_and(|m| m.at(q) > 0.3);
    patchwork(p, area, &|q| of_it(q) || far(&s.points, q, aspect) <= r, &other, o.people, seed, &was)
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
    patchwork(p, [e.x, e.y, e.x + e.w, e.y + e.h], &|q| near.at(q) > 0.3 && o.stay.at(q) < 0.25 && !o.stand.iter().any(|f| f.away(q, aspect) < 0.16), &|q| o.all.at(q) > 0.1, None, seed, &[]).map(|x| x.0)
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
    /// How much of what a stroke replaces comes from a part of a drawn photo.
    fn comes_from(p: &Picture, s: &Spot, people: Option<&Mask>, there: &dyn Fn(f32, f32) -> bool) -> f32 {
        let f = of_stroke(p, s, &Around { not: &[], people, thing: None, left: None, was: None }, 1).unwrap().0;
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
        let f = of_stroke(&p, &s, &Around { not: &[], people: None, thing: None, left: None, was: None }, 1).unwrap().0;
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
