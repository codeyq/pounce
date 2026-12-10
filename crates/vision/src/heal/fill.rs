//! A hole in a picture filled from around it: found from coarse to fine by patches that fit what is around (Wexler, Shechtman, Irani, "Space-time completion of video",
//! IEEE PAMI 29 (2007)), searched as Barnes and others do ("PatchMatch", SIGGRAPH 2009), then put together of few areas that are copied as a whole (`areas`).
use super::areas::{self, Grid, Way};
use super::border;
use super::focus;
use super::guide::{Guide, guide};
use super::plain::{self, Plain};
use super::seams::seams;
use super::skyline;
use super::Around;
use crate::fit::Rng;
use crate::frames::Picture;
use crate::mask::Mask;
use rayon::prelude::*;

// ------------------------------------------------------------------ pictures
/// A picture to look at, 0..1.
#[derive(Clone)]
pub struct Img {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[f32; 3]>,
}
impl Img {
    pub fn at(&self, x: i32, y: i32) -> [f32; 3] {
        self.px[y.clamp(0, self.h as i32 - 1) as usize * self.w + x.clamp(0, self.w as i32 - 1) as usize]
    }
    /// Half as large; what is in the hole says nothing.
    pub fn half(&self, hole: &[bool]) -> (Img, Vec<bool>) {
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

// ------------------------------------------------------------------ a patchwork
/// Half of a patch.
pub const R: i32 = 3;
/// Parts of a cell that a way can have.
const PART: i32 = 4;
/// Cells that a hole is long, at most.
const LONG: f32 = 112.0;
/// How much larger a hole is than a place in the middle of it that goes with it, at least.
const ISLAND: usize = 60;
/// How nearly what is plain is looked at as if it were of one colour.
const EVEN: f32 = 0.5;
/// How much what a place should show counts beside the patch around it.
const TOLD: f32 = 98.0;
/// Who says what a hole should show (`guide`): of the cells, which of them are the hole, and which are not there any more.
type Say<'a> = &'a dyn Fn(&Img, &[bool], &[bool]) -> Option<Guide>;
/// Where everything in a hole is copied from.
pub struct Filled {
    /// Left, top, right, bottom of what was looked at, in shares of the photo.
    pub area: [f32; 4],
    pub w: usize,
    pub h: usize,
    /// Parts of a cell that the ways are told in.
    pub part: i32,
    pub ways: Vec<Option<Way>>,
    /// How much lighter every place is than where it comes from, as a power of e.
    pub light: Vec<[f32; 3]>,
    /// How badly it meets what is around it and itself: the cost of its seams and rim, for each place of the rim.
    pub off: f32,
    /// The way of every part of a cell (`part` a side, row by row), where seams were moved to where both sides agree; empty: as the cells say.
    pub parts: Vec<Option<Way>>,
    /// The picture in parts of cells, and which cells are the hole and where nothing is taken from.
    pub fine: Img,
    pub hole: Vec<bool>,
    pub taken: Vec<bool>,
    /// Cells of the hole that are made of what is plain, and cells around it that show it (`plain`); empty: none.
    pub plain: Vec<bool>,
    /// Of a hole that only a part of is plain: cells where nothing but that is seen (`skyline`); empty: there is no such thing.
    pub open: Vec<bool>,
    /// Cells of the hole that are made as softly as what is around it, and cells around it that they go over into (`focus`); empty: none.
    pub soft: Vec<bool>,
    /// Cells that it takes colours to go over into others there.
    pub over: f32,
    /// How much of every cell is sky; empty: nothing was said of it.
    pub sky: Vec<f32>,
}
/// `covered`: whether a place (shares of the photo) belongs to the hole. `area`: what it lies in. `not`: from where nothing is taken. `o`: what it is made
/// anew with. `was`: what another result had.
pub fn fill(p: &Picture, area: [f32; 4], covered: &(dyn Fn([f32; 2]) -> bool + Sync), not: &(dyn Fn([f32; 2]) -> bool + Sync), o: &Around, seed: u64, was: &[[f32; 2]]) -> Option<Filled> {
    let f = hole(p, area, covered, not, o, seed, was, &guide)?;
    // (of the whole of a thing nothing stays in the middle of it, unless it is somebody else)
    Some(if o.left.is_some() || o.thing.is_some_and(|t| t.stay.is_none()) { f.without_islands() } else { f })
}
fn hole(p: &Picture, area: [f32; 4], covered: &(dyn Fn([f32; 2]) -> bool + Sync), not: &(dyn Fn([f32; 2]) -> bool + Sync), o: &Around, seed: u64, was: &[[f32; 2]], say: Say) -> Option<Filled> {
    let Around { people, sky, .. } = *o;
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
    let gone = taken;
    let theirs = match people {
        Some(m) => among_people(w, &hole, gone.clone(), &|i| m.at(place(i))),
        None => gone.clone(),
    };
    let taken = without_strangers(&img, &hole, theirs.clone(), (long / cell * 0.12) as i32 + 6);
    // edges meet to a part of a cell, as far as the picture has it
    let part = ((cell * p.h as f32).round() as i32).clamp(1, PART);
    let fine = cut(p, wide, w * part as usize, h * part as usize);
    let near = (w.max(h) / 24) as i32 + 2;
    let before: Vec<(Way, i32)> = was.iter().map(|s| ([(s[0] * aspect / cell).round() as i32, (s[1] / cell).round() as i32], near)).collect();
    // `look`: the picture as places are held against each other, `base`: as it goes on on every side; `close`: the first in parts of cells; `taken`: where nothing is taken from
    let work = |look: &Img, base: &Img, close: &Img, taken: &[bool], plain: Option<&Plain>, guide: Option<&Guide>| -> Option<Work> {
        let mut rng = Rng::new(seed ^ 0xa11);
        let mut g = Grid::new(base, &hole, taken);
        g.img = look;
        // what the picture has again and again
        let again = areas::often(&mut g, 90, &mut rng);
        let all = areas::whole(&g, 16);
        // what goes on in lines, and the borders that go through the hole
        let mut lines = areas::along(&g, 8);
        g.borders = border::borders(&g);
        g.borders.iter().for_each(|b| lines.extend(b.ways(&g)));
        if let Some(p) = plain {
            let only = match &p.line { Some(l) => l.only(&hole), None => p.only(&hole, w as i32, h as i32) };
            lines.extend(p.ways(&only, w as i32, h as i32));
            g.plain = [p.shows.clone(), only];
            if let Some(l) = &p.line {
                lines.extend(l.ways(&g));
                g.line = (l.sure.clone(), l.edge(&g))
            }
        }
        // a large hole can be filled in many ways: from several beginnings, and what meets best at its seams stays
        let begins: &[u64] = if long > 0.12 { &[0, 0x9e37, 0x51f1] } else { &[0] };
        let one = |b: &u64, g: &Grid| -> Option<(Vec<Option<Way>>, f32)> {
            let found: Vec<Option<Way>> = solve(look, &hole, taken, seed ^ b, g.guide)?.into_iter().map(|w| w.map(|w| w.map(i32::from))).collect();
            // what patches found
            let mut ways: Vec<Way> = areas::used(&found, 24).into_iter().filter(|u| u.1 > 2).map(|u| u.0).collect();
            again.iter().chain(&all).chain(&lines).for_each(|s| if !ways.contains(s) { ways.push(*s) });
            Some(areas::cut(g, &ways, Some(&found), 4, &before))
        };
        let best = |g: &Grid| begins.par_iter().filter_map(|b| one(b, g)).min_by(|a, b| a.1.total_cmp(&b.1));
        // what is found without being told anything stays, unless there is something in it that hardly can be
        let mut told = g.clone();
        told.guide = guide;
        let (own, said) = rayon::join(|| best(&g), || guide.and_then(|_| best(&told)));
        let own = own?;
        let said = said.filter(|_| guide.is_some_and(|s| s.refuses(&hole, &own.0)));
        let wrong = said.is_some();
        let (l, off) = said.unwrap_or(own);
        // areas that lie a little off are moved to where they meet
        let (mut l, mut off) = (l, off);
        off += areas::slide(if wrong { &told } else { &g }, &mut l, &before);
        if wrong {
            off = areas::cost(&g, &l, &before)
        }
        let rim = (0..w * h).filter(|i| hole[*i] && (i % w == 0 || i % w + 1 == w || *i < w || i + w >= w * h || [i - 1, i + 1, i - w, i + w].iter().any(|n| !hole[*n]))).count();
        let of = areas::fit(&g, &l, close, part);
        let light = areas::light(&g, &of, part);
        let of: Vec<Option<Way>> = of.into_iter().zip(&hole).map(|(s, h)| s.filter(|_| *h)).collect();
        let parts = seams(&g, &of, &light, close, part);
        Some(Work { of, light, off: off / rim.max(1) as f32, parts })
    };
    // what is plain goes on by itself, whatever its colours are where it is copied from
    let share = |m: &Mask, i: usize| { let q = place(i); let (a, b) = ((wide[2] - wide[0]) / w as f32 / 3.0, (wide[3] - wide[1]) / h as f32 / 3.0); (0..9).map(|k| m.at([q[0] + (k % 3 - 1) as f32 * a, q[1] + (k / 3 - 1) as f32 * b])).sum::<f32>() / 9.0 };
    let above: Vec<f32> = sky.map_or(vec![], |m| (0..w * h).into_par_iter().map(|i| share(m, i)).collect());
    let whole = plain::find(&img, &fine, part, &hole, &taken);
    let soft = if whole.is_some() { None } else { focus::find(&fine, part as usize, &hole, &gone, &theirs) };
    let line = if above.is_empty() || soft.is_some() { None } else { skyline::find(&img, &hole, &taken, &above, whole.is_some()) };
    // what it should show (a sky goes on by itself)
    let say = if line.is_none() && whole.is_some() { None } else { say(&img, &hole, &gone) };
    if let Some(pl) = line.or(whole) {
        let (look, close, base) = (pl.without(&img, 1, EVEN), pl.without(&fine, part as usize, EVEN), pl.without(&img, 1, 0.0));
        // nothing is copied from what lies in front of it, nor goes on from there
        let out: Vec<bool> = (0..w * h).map(|i| taken[i] || pl.front[i]).collect();
        let below = pl.line.as_ref().and_then(|l| say.as_ref().map(|s| s.only(&|i| l.sure[i] <= -0.5)));
        if let Some(d) = work(&look, &base, &close, &out, Some(&pl), below.as_ref()).filter(|d| (0..w * h).all(|i| !hole[i] || d.of[i].is_some())) {
            // (a way is told in parts of cells: what is beside the cell that it comes from counts as well)
            let around = |i: usize, s: Way| { let at = |v: usize, s: i32, n: usize| (v as i32 + (s as f32 / part as f32).round() as i32, n as i32 - 1); let ((x, r), (y, b)) = (at(i % w, s[0], w), at(i / w, s[1], h)); (0..9).map(move |k| ((y + k / 3 - 1).clamp(0, b) * w as i32 + (x + k % 3 - 1).clamp(0, r)) as usize) };
            let from = |i: usize, s: Way| around(i, s).any(|j| pl.shows[j]);
            let open: Vec<bool> = pl.line.as_ref().map_or(vec![], |l| (0..w * h).map(|i| pl.shows[i] || hole[i] && l.above(i)).collect());
            let all = |i: usize, s: Way| around(i, s).all(|j| open[j]);
            // (of what the sky is only a part of nothing but sky: its edge is as it is copied)
            let of_it = |i: usize| if hole[i] { d.of[i].is_some_and(|s| if pl.line.is_some() { all(i, s) } else { from(i, s) }) } else { pl.shows[i] };
            let goes: Vec<bool> = (0..w * h).map(of_it).collect();
            // (and a single cell of something else among it)
            let beside = |i: usize| (0..9).filter(|k| { let (x, y) = ((i % w + k % 3).wrapping_sub(1), (i / w + k / 3).wrapping_sub(1)); x < w && y < h && hole[y * w + x] && goes[y * w + x] }).count();
            let goes: Vec<bool> = (0..w * h).map(|i| goes[i] || pl.line.is_none() && hole[i] && beside(i) >= 4).collect();
            // (how light it is where it is not plain)
            let light = areas::light(&Grid::new(&img, &hole, &out), &d.of, part);
            return Some(Filled { area: wide, w, h, part, ways: d.of, light, off: d.off, parts: d.parts, fine, hole, taken: out, plain: goes, open, soft: vec![], over: 0.0, sky: above });
        }
    }
    let d = work(&img, &img, &fine, &taken, None, say.as_ref())?;
    let (soft, over) = soft.map_or((vec![], 0.0), |s| (s.cells, s.over));
    Some(Filled { area: wide, w, h, part, ways: d.of, light: d.light, off: d.off, parts: d.parts, fine, hole, taken, plain: vec![], open: vec![], soft, over, sky: above })
}
/// What was found for a hole (`Filled`).
struct Work {
    of: Vec<Option<Way>>,
    light: Vec<[f32; 3]>,
    off: f32,
    parts: Vec<Option<Way>>,
}
/// Small places that lie in the middle of a hole, each as the cells that it is.
fn islands(hole: &[bool], w: usize) -> Vec<Vec<usize>> {
    let n = hole.iter().filter(|v| **v).count();
    let mut seen = hole.to_vec();
    let mut out = vec![];
    for i in 0..hole.len() {
        if seen[i] {
            continue;
        }
        seen[i] = true;
        let mut all = vec![i];
        let (mut next, mut outside) = (0, false);
        while next < all.len() {
            outside |= beside(all[next], w, hole.len()).len() < 4;
            for j in beside(all[next], w, hole.len()) {
                if !seen[j] {
                    seen[j] = true;
                    all.push(j)
                }
            }
            next += 1
        }
        if !outside && all.len() * ISLAND < n {
            out.push(all)
        }
    }
    out
}
/// The cells to the left and right of one, above and below it, of so many in rows of `w`.
fn beside(i: usize, w: usize, all: usize) -> Vec<usize> {
    [(i % w > 0, i.wrapping_sub(1)), (i % w + 1 < w, i + 1), (i >= w, i.wrapping_sub(w)), (i + w < all, i + w)].into_iter().filter(|j| j.0).map(|j| j.1).collect()
}
impl Filled {
    /// What lies in the middle of the hole, small as it is, goes with it: it is laid as what is beside it.
    fn without_islands(mut self) -> Filled {
        let (w, h, k) = (self.w, self.h, self.part.max(1) as usize);
        for mut all in islands(&self.hole, w) {
            // (from its rim inwards)
            while !all.is_empty() {
                let free = |i: usize, s: Way| { let at = |v: usize, s: i32| v as i32 + s.div_euclid(k as i32); let (x, y) = (at(i % w, s[0]), at(i / w, s[1])); x >= 0 && y >= 0 && x + 1 < w as i32 && y + 1 < h as i32 && !self.taken[y as usize * w + x as usize] && !all.contains(&(y as usize * w + x as usize)) };
                let new: Vec<(usize, usize)> = all.iter().filter_map(|i| beside(*i, w, w * h).into_iter().find(|j| self.ways[*j].is_some_and(|s| free(*i, s))).map(|j| (*i, j))).collect();
                if new.is_empty() {
                    break;
                }
                for (i, j) in &new {
                    (self.ways[*i], self.light[*i], self.hole[*i], self.taken[*i]) = (self.ways[*j], self.light[*j], true, true);
                    if !self.plain.is_empty() {
                        self.plain[*i] = self.plain[*j]
                    }
                    if !self.soft.is_empty() {
                        self.soft[*i] = self.soft[*j]
                    }
                    if !self.parts.is_empty() {
                        (0..k * k).for_each(|p| self.parts[(i / w * k + p / k) * w * k + i % w * k + p % k] = self.ways[*i])
                    }
                }
                all.retain(|i| !new.iter().any(|n| n.0 == *i))
            }
        }
        self
    }
}
/// A place that is not somebody's is not made of people, and one within them of nothing else. `on`: how much of a place is of somebody. Where that leaves too little of them
/// everything counts; of people it is never made.
fn among_people(w: usize, hole: &[bool], taken: Vec<bool>, on: &(dyn Fn(usize) -> f32 + Sync)) -> Vec<bool> {
    let h = hole.len() / w;
    let is = |x: i32, y: i32| x >= 0 && y >= 0 && x < w as i32 && y < h as i32 && hole[y as usize * w + x as usize];
    let people: Vec<f32> = (0..w * h).into_par_iter().map(on).collect();
    if people.iter().all(|v| *v < 0.15) {
        return taken;
    }
    const TO: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, -1), (1, -1), (-1, 1)];
    let (mut own, mut all) = (0, 0);
    for i in (0..w * h).filter(|i| !hole[*i]) {
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        if TO.iter().any(|(a, b)| [2, 4, 6].iter().any(|k| is(x + a * k, y + b * k))) {
            all += 1;
            own += (people[i] > 0.5) as i32
        }
    }
    let out = |f: &dyn Fn(f32) -> bool| -> Vec<bool> { taken.iter().zip(&people).map(|(t, v)| *t || f(*v)).collect() };
    if own * 2 < all {
        return out(&|v| v > 0.15);
    }
    let theirs = out(&|v| v < 0.5);
    let n = |m: &[bool]| m.iter().filter(|t| !**t).count();
    if own * 10 > all * 9 && n(&theirs) > hole.iter().filter(|v| **v).count().max(200) { theirs } else { taken }
}
/// What is copied has colours that are there around the hole: otherwise a badge on a suit is filled with another badge. Where that leaves too little, everything counts.
fn without_strangers(v: &Img, hole: &[bool], taken: Vec<bool>, ring: i32) -> Vec<bool> {
    let (w, h) = (v.w as i32, v.h as i32);
    let is = |x: i32, y: i32, m: &[bool]| x >= 0 && y >= 0 && x < w && y < h && m[(y * w + x) as usize];
    const TO: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, -1), (1, -1), (-1, 1)];
    // (the grey of a road and that of a brick pavement are as light, and not of one colour)
    let cell = |c: &[f32; 3]| [(c[0] + c[1] + c[2]) * 4.3, (c[0] - c[1]) * 34.0, (c[2] - c[1]) * 34.0].map(|v| v.round() as i32);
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
    /// What the hole should show.
    guide: Option<Guide>,
}
impl Level {
    /// How far two patches differ, and what is there from what there should be; more than `most` is as good as any.
    fn off(&self, x: i32, y: i32, a: i32, b: i32, most: f32) -> f32 {
        let w = self.img.w as i32;
        let e = self.guide.as_ref().map_or(0.0, |g| TOLD * g.off((y * w + x) as usize, (b * w + a) as usize));
        if e > most { e } else { e + apart(&self.img, x, y, a, b, most - e) }
    }
    fn new(img: Img, hole: Vec<bool>, taken: &[bool]) -> Level {
        let (w, h) = (img.w as i32, img.h as i32);
        let free = (0..w * h)
            .into_par_iter()
            .map(|i| {
                let (x, y) = (i % w, i / w);
                x >= R && y >= R && x < w - R && y < h - R && (-R..=R).all(|j| (-R..=R).all(|k| !taken[((y + j) * w + x + k) as usize]))
            })
            .collect();
        Level { img, hole, free, guide: None }
    }
    fn fits(&self, a: i32, b: i32) -> bool {
        a >= 0 && b >= 0 && a < self.img.w as i32 && b < self.img.h as i32 && self.free[(b * self.img.w as i32 + a) as usize]
    }
}
/// How far two patches differ; more than `most` is as good as any.
pub fn apart(v: &Img, x: i32, y: i32, a: i32, b: i32, most: f32) -> f32 {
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
fn solve(img: &Img, hole: &[bool], taken: &[bool], seed: u64, guide: Option<&Guide>) -> Option<Vec<Option<[i16; 2]>>> {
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
    if let Some(g) = guide {
        let mut g = g.clone();
        for l in &mut levels {
            let next = g.half();
            l.guide = Some(std::mem::replace(&mut g, next))
        }
    }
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
            smear(&mut l.img, &l.hole);
            if let Some(g) = &l.guide {
                all.iter().map(|i| *i as usize).filter(|i| g.sure[*i] > 0.3).for_each(|i| l.img.px[i] = g.at(i))
            }
        } else {
            vote(l, &all, &f)
        }
        let turns = if n + 1 == levels_len(&was, n) { 14 } else { 6 };
        for turn in 0..turns {
            let mut best: Vec<f32> = vec![f32::MAX; (w * h) as usize];
            for i in &all {
                let (x, y) = (i % w, i / w);
                let q = f[*i as usize];
                best[*i as usize] = l.off(x, y, q[0], q[1], f32::MAX)
            }
            for pass in 0..2 {
                let back = (turn + pass) % 2 == 1;
                let d = if back { 1 } else { -1 };
                let mut one = |i: i32| {
                    let (x, y) = (i % w, i / w);
                    let k = i as usize;
                    let mut test = |q: [i32; 2], f: &mut Vec<[i32; 2]>, best: &mut Vec<f32>| {
                        if l.fits(q[0], q[1]) && q != f[k] {
                            let c = l.off(x, y, q[0], q[1], best[k]);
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
    let cost: Vec<f32> = all.par_iter().map(|i| { let q = f[*i as usize]; l.off(i % w, i / w, q[0], q[1], f32::MAX) }).collect();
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
    let mut costs: Vec<f32> = all.par_iter().map(|i| { let q = f[*i as usize]; l.off(i % w, i / w, q[0], q[1], f32::MAX) }).collect();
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
                .map(|o| (l.off(x, y, x + o[0], y + o[1], f32::MAX) + seam * around.iter().filter(|n| **n != o).count() as f32, o))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, o)) = best {
                f[i as usize] = [x + o[0], y + o[1]]
            }
        };
        if turn % 2 == 0 { all.iter().for_each(|i| one(*i)) } else { all.iter().rev().for_each(|i| one(*i)) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A hole between a light wall and a dark one, from top to bottom: nothing tells where in it the edge is but what it is said to show. Where the edge is said to be (shares
    /// of the hole), and where everything comes from (shares of the photo).
    fn between(say: Option<&dyn Fn(f32) -> f32>) -> Vec<[f32; 2]> {
        let (w, h) = (300u32, 200u32);
        let mut rng = Rng::new(5);
        let rgb: Vec<u8> = (0..w * h).flat_map(|i| { let v = if i % w < w / 2 { 190.0 } else { 80.0 } + (rng.unit() as f32 - 0.5) * 50.0; [v as u8; 3] }).collect();
        let p = Picture::from_rgb(w, h, &rgb);
        let o = Around { not: &[], people: None, sky: None, thing: None, left: None, was: None };
        let says = |img: &Img, hole: &[bool], gone: &[bool]| {
            let (w, say) = (img.w, say?);
            let all = || (0..hole.len()).filter(|i| hole[*i]).map(|i| (i % w) as f32);
            let (x0, x1) = (all().fold(f32::MAX, f32::min), all().fold(0.0, f32::max));
            let said: Vec<[f32; 3]> = (0..hole.len()).map(|i| [say(((i % w) as f32 - x0) / (x1 - x0)); 3]).collect();
            Some(Guide::new(img, hole, gone, &said, vec![1.0; hole.len()]))
        };
        let f = hole(&p, [0.4, 0.0, 0.6, 1.0], &|q| (0.4..0.6).contains(&q[0]), &|_| false, &o, 1, &[], &says).unwrap();
        let at = |k: usize, v: f32, n: usize| f.area[k] + (f.area[k + 2] - f.area[k]) * (v + 0.5) / n as f32;
        (0..f.w * f.h).filter_map(|i| { let s = f.ways[i]?.map(|v| v as f32 / f.part as f32); Some([at(0, (i % f.w) as f32 + s[0], f.w), at(1, (i / f.w) as f32 + s[1], f.h)]) }).collect()
    }
    fn dark(v: &[[f32; 2]]) -> f32 {
        v.iter().filter(|q| q[0] > 0.5).count() as f32 / v.len() as f32
    }
    #[test]
    fn a_hole_is_filled_as_it_is_said() {
        let (left, right) = (dark(&between(Some(&|x| if x < 0.25 { 0.745 } else { 0.314 }))), dark(&between(Some(&|x| if x < 0.75 { 0.745 } else { 0.314 }))));
        assert!(left > 0.65 && right < 0.35 && right > 0.1, "an edge at a quarter: {left} of it dark, at three quarters: {right}; nothing said: {}", dark(&between(None)))
    }
    /// What was found without being told anything and can be is not made again: it stays to the last cell.
    #[test]
    fn what_can_be_stays_as_it_is() {
        let own = between(None);
        let wall = if dark(&own) > 0.5 { 0.314 } else { 0.745 };
        assert_eq!(own, between(Some(&|_| wall)));
        // (and a little of something else is nothing)
        assert!(dark(&own) < 0.01, "{}", dark(&own));
        assert_eq!(own, between(Some(&|x| if x < 0.97 { wall } else { 0.314 })))
    }
}
