//! Prediction from other pictures: vectors (8.4.1), samples (8.4.2).
use crate::head::Type;
use crate::mb::{Decoder, Motion, NONE, Wrong};
use crate::refs::Ref;

type Res<T> = Result<T, Wrong>;
pub type Mv = [i16; 2];
/// What a neighbouring partition says (8.4.1.3.2): whether it is there, its entry (-1: none of the list), its vector in lines of the block that asks.
#[derive(Copy, Clone, Debug)]
struct Near {
    there: bool,
    idx: i32,
    mv: [i32; 2],
}
const AWAY: Near = Near { there: false, idx: -1, mv: [0; 2] };
const UNUSED: Near = Near { there: true, idx: -1, mv: [0; 2] };
/// The number of a block of 4 in the order of the stream (6.4.3, the other way round).
fn turn(x4: usize, y4: usize) -> usize {
    let quarter = y4 / 2 * 2 + x4 / 2;
    quarter * 4 + y4 % 2 * 2 + x4 % 2
}
/// Median (5-15).
fn median(x: i32, y: i32, z: i32) -> i32 {
    x + y + z - x.min(y.min(z)) - x.max(y.max(z))
}
/// MinPositive (8-187).
fn min_positive(x: i32, y: i32) -> i32 {
    if x >= 0 && y >= 0 { x.min(y) } else { x.max(y) }
}
/// DistScaleFactor (8-197, 8-198, 8-201, 8-202) of the orders of the current picture, pic0 and pic1. None: pic0 and pic1 are shown at one time.
pub fn stretch(cur: i32, pic0: i32, pic1: i32) -> Option<i32> {
    let td = pic1.wrapping_sub(pic0).clamp(-128, 127);
    if td == 0 {
        return None;
    }
    let tb = cur.wrapping_sub(pic0).clamp(-128, 127);
    let tx = (16_384 + (td / 2).abs()) / td;
    Some(((tb * tx + 32) >> 6).clamp(-1024, 1023))
}
/// How the block that lies at the same place was coded.
struct Beside {
    mv: Mv,
    idx: i8,
    key: i32,
    how: MvScale,
}
/// vertMvScale.
#[derive(Copy, Clone)]
enum MvScale {
    OneToOne,
    FrameToField,
    FieldToFrame,
}
impl Decoder<'_, '_> {
    /// The macroblock that holds a place around this one, and the block of 4 in it (6.4.12).
    pub fn at(&self, x: i32, y: i32) -> Option<(usize, usize, usize)> {
        let (w, mx, my) = (self.shape.w, self.mx, self.my);
        let idx = my * w + mx;
        let x4 = ((x & 15) >> 2) as usize;
        if y >= 0 {
            if x >= 0 {
                return None;
            }
            let (m, line) = self.left_of(y as usize, 16);
            return (m != NONE).then_some((m as usize, 3, line / 4));
        }
        let (dx, out) = match x {
            i32::MIN..0 => (-1isize, mx == 0),
            0..16 => (0, false),
            _ => (1, mx + 1 >= w),
        };
        if out {
            return None;
        }
        let m = if !self.shape.mixed {
            if my == 0 {
                return None;
            }
            (idx - w).wrapping_add_signed(dx)
        } else {
            let low = my & 1;
            let top = my - low;
            if low == 1 && !self.cur.field {
                match dx {
                    0 => idx - w,
                    -1 => {
                        // the line above this one, of the pair on the left
                        let pair = top * w + mx - 1;
                        return if self.band.mbs[pair].field { self.mine(pair + w).then_some((pair + w, 3, 1)) } else { self.mine(pair).then_some((pair, 3, 3)) };
                    }
                    _ => return None,
                }
            } else if top < 2 {
                return None;
            } else {
                let pair = ((top - 2) * w + mx).wrapping_add_signed(dx);
                if self.cur.field && low == 0 && self.band.mbs[pair].field { pair } else { pair + w }
            }
        };
        self.mine(m).then_some((m, x4, 3))
    }
    /// What lies at a place, for a block that begins at `turn` of this macroblock.
    fn near(&self, list: usize, x: i32, y: i32, from: usize) -> Near {
        if x >= 0 && y >= 0 {
            let (x4, y4) = ((x >> 2) as usize, (y >> 2) as usize);
            if x > 15 || turn(x4, y4) >= from {
                return AWAY;
            }
            let idx = self.motion.refs[list][y4 / 2 * 2 + x4 / 2] as i32;
            return if idx < 0 { UNUSED } else { Near { there: true, idx, mv: self.motion.mv[list][y4 * 4 + x4].map(|v| v as i32) } };
        }
        let Some((m, x4, y4)) = self.at(x, y) else { return AWAY };
        let n = &self.band.motion[m];
        let mut idx = n.refs[list][y4 / 2 * 2 + x4 / 2] as i32;
        let mut mv = n.mv[list][y4 * 4 + x4].map(|v| v as i32);
        if idx < 0 {
            return UNUSED;
        }
        match (self.cur.field, self.band.mbs[m].field) {
            // (8-217), (8-218)
            (true, false) => {
                mv[1] /= 2;
                idx *= 2;
            }
            // (8-219), (8-220)
            (false, true) => {
                mv[1] *= 2;
                idx /= 2;
            }
            _ => {}
        }
        Near { there: true, idx, mv }
    }
    /// The neighbours A, B and C (or D where C is not there) of a partition (8.4.1.3.2).
    fn around(&self, list: usize, x: usize, y: usize, w: usize) -> [Near; 3] {
        let from = turn(x / 4, y / 4);
        let (x, y) = (x as i32, y as i32);
        let a = self.near(list, x - 1, y, from);
        let b = self.near(list, x, y - 1, from);
        let mut c = self.near(list, x + w as i32, y - 1, from);
        if !c.there {
            c = self.near(list, x - 1, y - 1, from);
        }
        [a, b, c]
    }
    /// The vector that a block is expected to have (8.4.1.3).
    fn expected(&self, list: usize, idx: i32, (x, y, w, h): (usize, usize, usize, usize)) -> [i32; 2] {
        let [a, b, c] = self.around(list, x, y, w);
        // (8-203) to (8-206)
        let first = match (w, h) {
            (16, 8) if y == 0 => Some(b),
            (16, 8) => Some(a),
            (8, 16) if x == 0 => Some(a),
            (8, 16) => Some(c),
            _ => None,
        };
        if let Some(n) = first.filter(|n| n.idx == idx) {
            return n.mv;
        }
        middle(idx, a, b, c)
    }
    /// Sets the vector and the entry of a block.
    fn set(&mut self, list: usize, (x, y, w, h): (usize, usize, usize, usize), mv: [i32; 2]) {
        let v = mv.map(|v| v as i16);
        for y4 in y / 4..(y + h) / 4 {
            self.motion.mv[list][y4 * 4 + x / 4..][..w / 4].fill(v);
        }
    }
    fn set_ref(&mut self, list: usize, (x, y, w, h): (usize, usize, usize, usize), idx: i8) {
        for y8 in y / 8..(y + h).div_ceil(8) {
            for x8 in x / 8..(x + w).div_ceil(8) {
                self.motion.refs[list][y8 * 2 + x8] = idx;
            }
        }
    }
    /// A vector as it was coded: expected and a difference.
    pub fn vector(&mut self, list: usize, part: (usize, usize, usize, usize), idx: i32, d: [i32; 2]) {
        let p = self.expected(list, idx, part);
        self.set(list, part, [p[0].wrapping_add(d[0]), p[1].wrapping_add(d[1])]);
    }
    pub fn entry(&mut self, list: usize, part: (usize, usize, usize, usize), idx: i8) {
        self.set_ref(list, part, idx)
    }
    /// P_Skip (8.4.1.1).
    pub fn skipped(&mut self) {
        self.set_ref(0, (0, 0, 16, 16), 0);
        self.set_ref(1, (0, 0, 16, 16), -1);
        let [a, b, c] = self.around(0, 0, 0, 16);
        let still = |n: &Near| !n.there || (n.idx == 0 && n.mv == [0, 0]);
        let mv = if still(&a) || still(&b) { [0; 2] } else { middle(0, a, b, c) };
        self.set(0, (0, 0, 16, 16), mv);
    }
    /// The field of this macroblock (or of the picture): 1 upper, 2 lower; 3 a frame.
    pub fn parity(&self) -> u8 {
        if self.cur.field { 1 + (self.my & 1) as u8 } else { self.now.parity }
    }
    /// The picture that an entry of a list is, for this macroblock.
    pub fn picture(&self, list: usize, idx: usize) -> Option<Ref> {
        if !self.cur.field {
            return self.lists[list].get(idx).cloned().flatten();
        }
        let r = self.lists[list].get(idx / 2).cloned().flatten()?;
        let own = self.parity();
        Some(r.field(if idx % 2 == 0 { own } else { 3 - own }))
    }
    fn now_poc(&self) -> i32 {
        match self.parity() {
            1 => self.now.poc[0],
            2 => self.now.poc[1],
            _ => self.now.poc[0].min(self.now.poc[1]),
        }
    }
    /// The co-located block of the corner of quarter (bx, by), in the picture that is first in the second list (8.4.1.2.1, tables 8-6 and 8-8). None: it is
    /// intra. (xc in blocks, yc in lines: the corner by direct_8x8_inference_flag.)
    fn beside(&self, r: &Ref, bx: usize, by: usize) -> Option<Beside> {
        let (w, mx) = (self.shape.w, self.mx);
        // in the picture
        let my = self.my + self.band.first / w;
        let (xc, yc) = (bx * 3, by * 12);
        let f = &r.frame;
        let half = f.motion.len() / 2;
        // topAbsDiffPOC, bottomAbsDiffPOC (8-175, 8-176)
        let nearer = || {
            let poc = self.now.poc[0].min(self.now.poc[1]);
            let d = f.poc.map(|p| p.wrapping_sub(poc).wrapping_abs());
            usize::from(d[0] >= d[1])
        };
        let (idx, yl, how) = if self.shape.field {
            let own = usize::from(self.now.parity == 2);
            if f.apart {
                ((r.parity as usize - 1) * half + my * w + mx, yc, MvScale::OneToOne)
            } else if f.mixed && f.motion[2 * my * w + mx].field {
                // (8-179)
                ((2 * my + own) * w + mx, yc, MvScale::OneToOne)
            } else {
                // (8-177), (8-178)
                ((2 * my + yc / 8) * w + mx, 2 * yc % 16, MvScale::FrameToField)
            }
        } else if f.apart {
            let pair = my / 2 * w + mx;
            // (8-180), (8-181)
            if self.cur.field { (my % 2 * half + pair, yc, MvScale::OneToOne) } else { (nearer() * half + pair, 8 * (my % 2) + 4 * (yc / 8), MvScale::FieldToFrame) }
        } else {
            let here = my * w + mx;
            match (self.cur.field, f.motion.get(here)?.field) {
                // (8-182), (8-183)
                (false, true) => ((my / 2 * 2 + nearer()) * w + mx, 8 * (my % 2) + 4 * (yc / 8), MvScale::FieldToFrame),
                (true, false) => ((my / 2 * 2 + yc / 8) * w + mx, 2 * yc % 16, MvScale::FrameToField),
                _ => (here, yc, MvScale::OneToOne),
            }
        };
        let m = f.motion.get(idx)?;
        if m.intra {
            return None;
        }
        let y4 = yl / 4;
        let q = y4 / 2 * 2 + xc / 2;
        let l = usize::from(m.refs[0][q] < 0);
        if m.refs[l][q] < 0 {
            return None;
        }
        Some(Beside { mv: m.mv[l][y4 * 4 + xc], idx: m.refs[l][q], key: m.keys[l][q], how })
    }
    /// Quarters that are told by others: `which` by bits. Spatial (8.4.1.2.2) or temporal (8.4.1.2.3).
    pub fn direct(&mut self, which: u8) {
        let first = self.picture(1, 0);
        if self.head.spatial {
            let mut idx = [-1; 2];
            let mut mv = [[0; 2]; 2];
            for list in 0..2 {
                let [a, b, c] = self.around(list, 0, 0, 16);
                // (8-184), (8-185)
                idx[list] = min_positive(a.idx, min_positive(b.idx, c.idx));
                if idx[list] >= 0 {
                    mv[list] = middle(idx[list], a, b, c);
                }
            }
            // directZeroPredictionFlag (8-188 to 8-190)
            let still = idx == [-1, -1];
            if still {
                idx = [0; 2];
            }
            for q in (0..4).filter(|q| which >> q & 1 == 1) {
                let (x, y) = (q % 2, q / 2);
                let part = (x * 8, y * 8, 8, 8);
                // colZeroFlag
                let rests = !still
                    && first.as_ref().is_some_and(|r| !r.long && self.beside(r, x, y).is_some_and(|b| b.idx == 0 && b.mv.iter().all(|v| (-1..=1).contains(v))));
                for list in 0..2 {
                    self.set_ref(list, part, idx[list] as i8);
                    let v = if idx[list] < 0 || still || (rests && idx[list] == 0) { [0; 2] } else { mv[list] };
                    self.set(list, part, v);
                }
            }
            return;
        }
        for q in (0..4).filter(|q| which >> q & 1 == 1) {
            let (x, y) = (q % 2, q / 2);
            let part = (x * 8, y * 8, 8, 8);
            let b = first.as_ref().and_then(|r| self.beside(r, x, y));
            let (mut idx, mut mv) = (0usize, [0i32; 2]);
            if let Some(b) = &b {
                mv = b.mv.map(|v| v as i32);
                let own = self.parity();
                // MapColToList0, and (8-193), (8-194)
                let key = match b.how {
                    MvScale::OneToOne => b.key,
                    MvScale::FrameToField => {
                        mv[1] /= 2;
                        b.key & !3 | own as i32
                    }
                    MvScale::FieldToFrame => {
                        mv[1] *= 2;
                        b.key | 3
                    }
                };
                let n = self.lists[0].len() * if self.cur.field { 2 } else { 1 };
                idx = (0..n).find(|i| self.picture(0, *i).is_some_and(|r| r.key() == key)).unwrap_or(0);
            }
            // (8-195), (8-196)
            let (mut a, mut c) = (mv, [0; 2]);
            if let (Some(p0), Some(p1)) = (self.picture(0, idx), &first)
                && !p0.long
                && let Some(s) = stretch(self.now_poc(), p0.poc, p1.poc)
            {
                // (8-199), (8-200)
                a = mv.map(|v| (s * v + 128) >> 8);
                c = [a[0] - mv[0], a[1] - mv[1]];
            }
            self.set_ref(0, part, idx as i8);
            self.set_ref(1, part, 0);
            self.set(0, part, a);
            self.set(1, part, c);
        }
    }
    /// Notes which pictures are meant, for what follows and for the filter.
    pub fn name_pictures(&mut self) {
        for list in 0..2 {
            for q in 0..4 {
                let i = self.motion.refs[list][q];
                self.motion.keys[list][q] = if i < 0 { -1 } else { self.picture(list, i as usize).map_or(-1, |r| r.key()) };
            }
        }
    }
    /// The whole macroblock from what its vectors point to.
    pub fn predict(&mut self) -> Res<()> {
        let m = self.motion;
        // quarters that are alike are done at once
        let alike = |q: usize| (0..2).all(|l| m.refs[l][q] == m.refs[l][0]);
        let same = |x: usize, y: usize, w: usize, h: usize| {
            (0..2).all(|l| {
                let first = m.mv[l][y / 4 * 4 + x / 4];
                (y / 4..(y + h) / 4).all(|r| m.mv[l][r * 4 + x / 4..][..w / 4].iter().all(|v| *v == first))
            })
        };
        if (1..4).all(alike) && same(0, 0, 16, 16) {
            return self.block(0, 0, 16, 16);
        }
        for q in 0..4 {
            let (x, y) = (q % 2 * 8, q / 2 * 8);
            if same(x, y, 8, 8) {
                self.block(x, y, 8, 8)?;
            } else {
                for k in 0..4 {
                    self.block(x + k % 2 * 4, y + k / 2 * 4, 4, 4)?;
                }
            }
        }
        Ok(())
    }
    fn block(&mut self, x: usize, y: usize, w: usize, h: usize) -> Res<()> {
        let q = y / 8 * 2 + x / 8;
        let mut sides = [None, None];
        for (list, side) in sides.iter_mut().enumerate() {
            let i = self.motion.refs[list][q];
            if i >= 0 {
                *side = Some((i as usize, self.picture(list, i as usize).ok_or(Wrong)?, self.motion.mv[list][y / 4 * 4 + x / 4]));
            }
        }
        let max = (1i32 << self.shape.bits) - 1;
        let ch = self.shape.ch;
        let parity = self.parity();
        // where the block lies in what it is predicted from: lines of the field, or of the frame
        let lines = if parity == 3 { self.my * 16 } else if self.cur.field { self.my / 2 * 16 } else { self.my * 16 };
        let base = self.band.first / self.shape.w * 16 / if self.cur.field { 2 } else { 1 };
        let (px, py) = ((self.mx * 16 + x) as i32, (base + lines + y) as i32);
        let mut out = [[0u16; 256]; 2];
        let mut colours = [[[0u16; 128]; 2]; 2];
        let (cw, chh, cy) = (w / 2, h * ch / 16, y * ch / 16);
        for (n, side) in sides.iter().enumerate() {
            let Some((_, r, mv)) = side else { continue };
            let (mvx, mvy) = (mv[0] as i32, mv[1] as i32);
            let width = self.shape.w * 16;
            let height = r.frame.planes[0].len() / width;
            let (first, step, rows) = match r.parity {
                1 => (0, 2, height / 2),
                2 => (1, 2, height / 2),
                _ => (0, 1, height),
            };
            let luma = View { p: &r.frame.planes[0], width, first, step, rows };
            luma_block(&luma, px + (mvx >> 2), py + (mvy >> 2), (mvx & 3) as usize, (mvy & 3) as usize, w, h, &mut out[n], max);
            let cheight = r.frame.planes[1].len() / (width / 2);
            // the lines of colour of the other field lie a quarter away (4:2:0; table 8-10)
            let shift = if ch == 8 && parity != 3 { (parity as i32 - r.parity as i32) * 2 } else { 0 };
            let (cmy, fy) = if ch == 8 {
                let v = mvy + shift;
                (v >> 3, v & 7)
            } else {
                (mvy >> 2, (mvy & 3) * 2)
            };
            for c in 0..2 {
                let v = View { p: &r.frame.planes[1 + c], width: width / 2, first, step, rows: cheight / step };
                let cpy = py * ch as i32 / 16;
                chroma_block(&v, px / 2 + (mvx >> 3), cpy + cmy, mvx & 7, fy, cw, chh, &mut colours[n][c]);
            }
        }
        let weigh = self.weights(&sides);
        let (at, s) = self.place(16, 16);
        let put = |p: &mut [u16], at: usize, s: usize, w: usize, h: usize, a: &[u16], b: &[u16], plane: usize| {
            for r in 0..h {
                let to = &mut p[at + r * s..][..w];
                let (a, b) = (&a[r * w..][..w], &b[r * w..][..w]);
                match (&sides, &weigh) {
                    ([Some(_), Some(_)], None) => to.iter_mut().zip(a.iter().zip(b)).for_each(|(t, (a, b))| *t = (a + b + 1) >> 1),
                    ([Some(_), Some(_)], Some(x)) => {
                        let ([w0, w1], [o0, o1], d) = (x.w[plane], x.o[plane], x.d[plane]);
                        let o = (o0 + o1 + 1) >> 1;
                        to.iter_mut().zip(a.iter().zip(b)).for_each(|(t, (a, b))| *t = (((*a as i32 * w0 + *b as i32 * w1 + (1 << d)) >> (d + 1)) + o).clamp(0, max) as u16);
                    }
                    (_, None) => to.copy_from_slice(if sides[0].is_some() { a } else { b }),
                    (_, Some(x)) => {
                        let k = usize::from(sides[0].is_none());
                        let (src, w, o, d) = (if k == 0 { a } else { b }, x.w[plane][k], x.o[plane][k], x.d[plane]);
                        let round = if d > 0 { 1 << (d - 1) } else { 0 };
                        to.iter_mut().zip(src).for_each(|(t, v)| *t = (((*v as i32 * w + round) >> d) + o).clamp(0, max) as u16);
                    }
                }
            }
        };
        put(self.band.y, at + y * s + x, s, w, h, &out[0], &out[1], 0);
        let (at, s) = self.place(8, ch);
        for c in 0..2 {
            put(self.band.c[c], at + cy * s + x / 2, s, cw, chh, &colours[0][c], &colours[1][c], 1 + c);
        }
        Ok(())
    }
    /// Prediction weights (8.4.3). None: each counts as much as the other, or as it is (8.4.2.3.1).
    fn weights(&self, sides: &[Option<(usize, Ref, Mv)>; 2]) -> Option<Weigh> {
        let explicit = (self.head.kind == Type::P && self.pps.weighted) || (self.head.kind == Type::B && self.pps.weighted_bi == 1);
        if explicit {
            let shift = usize::from(self.cur.field);
            let mut o = Weigh { w: [[0; 2]; 3], o: [[0; 2]; 3], d: [self.head.denominators[0], self.head.denominators[1], self.head.denominators[1]] };
            for (n, s) in sides.iter().enumerate() {
                if let Some((i, ..)) = s {
                    let x = self.head.weights[n].get(i >> shift)?;
                    for p in 0..3 {
                        (o.w[p][n], o.o[p][n]) = x[p];
                    }
                }
            }
            return Some(o);
        }
        if self.head.kind == Type::B && self.pps.weighted_bi == 2 {
            let (Some((_, a, _)), Some((_, b, _))) = (&sides[0], &sides[1]) else { return None };
            if a.long || b.long {
                return None;
            }
            let s = stretch(self.now_poc(), a.poc, b.poc)? >> 2;
            if (-64..=128).contains(&s) && s != 32 {
                // (8-277) to (8-283)
                return Some(Weigh { w: [[64 - s, s]; 3], o: [[0; 2]; 3], d: [5; 3] });
            }
        }
        None
    }
}
/// w, o and logWD of luma, Cb and Cr.
struct Weigh {
    w: [[i32; 2]; 3],
    o: [[i32; 2]; 3],
    d: [u32; 3],
}
/// 8.4.1.3.1.
fn middle(idx: i32, a: Near, mut b: Near, mut c: Near) -> [i32; 2] {
    // (8-207) to (8-210)
    if !b.there && !c.there && a.there {
        (b, c) = (a, a);
    }
    let same = [&a, &b, &c].map(|n| n.idx == idx);
    match same {
        [true, false, false] => return a.mv,
        [false, true, false] => return b.mv,
        [false, false, true] => return c.mv,
        _ => {}
    }
    // (8-212), (8-213)
    [0, 1].map(|k| median(a.mv[k], b.mv[k], c.mv[k]))
}
impl Motion {
    pub fn none() -> Motion {
        Motion { refs: [[-1; 4]; 2], keys: [[-1; 4]; 2], ..Motion::default() }
    }
}
/// A plane, or the lines of one field of it.
struct View<'a> {
    p: &'a [u16],
    width: usize,
    first: usize,
    step: usize,
    rows: usize,
}
impl View<'_> {
    /// `w` samples from (x, y) on; beyond the edges lies what lies at them.
    #[inline(always)]
    fn line(&self, x: i32, y: i32, out: &mut [u16]) {
        let y = y.clamp(0, self.rows as i32 - 1) as usize * self.step + self.first;
        let l = &self.p[y * self.width..][..self.width];
        if x >= 0 && x as usize + out.len() <= self.width {
            out.copy_from_slice(&l[x as usize..][..out.len()]);
        } else {
            for (i, o) in out.iter_mut().enumerate() {
                *o = l[(x + i as i32).clamp(0, self.width as i32 - 1) as usize];
            }
        }
    }
}
/// Samples between samples of luma (8.4.2.2.1).
#[expect(clippy::too_many_arguments)]
fn luma_block(v: &View, x: i32, y: i32, fx: usize, fy: usize, w: usize, h: usize, out: &mut [u16; 256], max: i32) {
    if fx == 0 && fy == 0 {
        for r in 0..h {
            v.line(x, y + r as i32, &mut out[r * w..][..w]);
        }
        return;
    }
    // two more on the left and above, three on the right and below
    const S: usize = 21;
    let mut s = [0u16; S * S];
    for r in 0..h + 5 {
        v.line(x - 2, y - 2 + r as i32, &mut s[r * S..][..w + 5]);
    }
    // the names of figure 8-4: G a sample, b and s half a sample to the right, h and m half a line below, j both; (8-241) to (8-261), table 8-12
    let tap = |a: i32, b: i32, c: i32, d: i32, e: i32, f: i32| a - 5 * b + 20 * c + 20 * d - 5 * e + f;
    let clip = |v: i32| v.clamp(0, max);
    let g = |x: usize, y: usize| s[(y + 2) * S + x + 2] as i32;
    let hor1 = |x: usize, r: usize| {
        let l = &s[r * S + x..][..6];
        tap(l[0] as i32, l[1] as i32, l[2] as i32, l[3] as i32, l[4] as i32, l[5] as i32)
    };
    let ver1 = |c: usize, y: usize| {
        let at = |k: usize| s[(y + k) * S + c] as i32;
        tap(at(0), at(1), at(2), at(3), at(4), at(5))
    };
    // half a sample to the right of line y, half a line below column x
    let b = |x: usize, y: usize| clip((hor1(x, y + 2) + 16) >> 5);
    let hh = |x: usize, y: usize| clip((ver1(x + 2, y) + 16) >> 5);
    let mut j = [0i32; 256];
    if fx == 2 || fy == 2 {
        if fx == 2 && fy != 0 || fy == 2 && fx != 0 {
            let mut t = [0i32; 16 * S];
            for r in 0..h + 5 {
                for c in 0..w {
                    t[r * 16 + c] = hor1(c, r);
                }
            }
            for r in 0..h {
                for c in 0..w {
                    let at = |k: usize| t[(r + k) * 16 + c];
                    j[r * w + c] = clip((tap(at(0), at(1), at(2), at(3), at(4), at(5)) + 512) >> 10);
                }
            }
        }
    }
    let mean = |a: i32, b: i32| (a + b + 1) >> 1;
    for r in 0..h {
        for c in 0..w {
            let v = match (fx, fy) {
                (1, 0) => mean(g(c, r), b(c, r)),
                (2, 0) => b(c, r),
                (3, 0) => mean(b(c, r), g(c + 1, r)),
                (0, 1) => mean(g(c, r), hh(c, r)),
                (0, 2) => hh(c, r),
                (0, 3) => mean(hh(c, r), g(c, r + 1)),
                (1, 1) => mean(b(c, r), hh(c, r)),
                (3, 1) => mean(b(c, r), hh(c + 1, r)),
                (1, 3) => mean(hh(c, r), b(c, r + 1)),
                (3, 3) => mean(b(c, r + 1), hh(c + 1, r)),
                (2, 1) => mean(b(c, r), j[r * w + c]),
                (2, 3) => mean(j[r * w + c], b(c, r + 1)),
                (1, 2) => mean(hh(c, r), j[r * w + c]),
                (3, 2) => mean(j[r * w + c], hh(c + 1, r)),
                _ => j[r * w + c],
            };
            out[r * w + c] = v as u16;
        }
    }
}
/// Samples between samples of colour (8.4.2.2.2).
#[expect(clippy::too_many_arguments)]
fn chroma_block(v: &View, x: i32, y: i32, fx: i32, fy: i32, w: usize, h: usize, out: &mut [u16; 128]) {
    let mut lines = [[0u16; 9]; 2];
    v.line(x, y, &mut lines[0][..w + 1]);
    for r in 0..h {
        let (now, next) = (r % 2, (r + 1) % 2);
        v.line(x, y + r as i32 + 1, &mut lines[next][..w + 1]);
        let (a, b) = (&lines[now], &lines[next]);
        for c in 0..w {
            // (8-270)
            let p = (8 - fx) * (8 - fy) * a[c] as i32 + fx * (8 - fy) * a[c + 1] as i32 + (8 - fx) * fy * b[c] as i32 + fx * fy * b[c + 1] as i32;
            out[r * w + c] = ((p + 32) >> 6) as u16;
        }
    }
}
