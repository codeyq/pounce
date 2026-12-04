//! Floors (6, 7): the envelope of a spectrum.
use crate::Error;
use crate::bits::{Bits, End, ilog};
use crate::book::Book;
use crate::tables::INVERSE_DB;

pub enum Floor {
    Zero(Zero),
    One(One),
}
pub struct Zero {
    order: usize,
    rate: f64,
    map: usize,
    bits: u32,
    offset: f64,
    books: Vec<usize>,
}
#[derive(Default)]
pub struct One {
    classes: Vec<usize>,
    of: Vec<Class>,
    multiplier: usize,
    x: Vec<u32>,
    /// Places by their x; for each place those beside it, of the ones before it (9.2.4, 9.2.5).
    sorted: Vec<usize>,
    beside: Vec<(usize, usize)>,
}
struct Class {
    dims: usize,
    bits: u32,
    master: usize,
    books: Vec<Option<usize>>,
}
/// What a packet says of a floor.
pub enum Curve {
    Zero { amplitude: u32, c: Vec<f32> },
    One { y: Vec<i32>, on: Vec<bool> },
}
impl Floor {
    pub fn read(b: &mut Bits, books: &[Book]) -> Result<Floor, Error> {
        match b.u(16)? {
            0 => {
                let (order, rate, map, bits, offset) = (b.u(8)? as usize, b.u(16)? as f64, b.u(16)? as usize, b.u(6)?, b.u(8)? as f64);
                let n = b.u(4)? + 1;
                let list = (0..n).map(|_| Ok(b.u(8)? as usize)).collect::<Result<Vec<_>, Error>>()?;
                if order == 0 || rate == 0.0 || map == 0 || list.iter().any(|i| books.get(*i).is_none_or(|x| !x.has_vectors())) {
                    return Err(Error("a floor makes no sense"));
                }
                Ok(Floor::Zero(Zero { order, rate, map, bits, offset, books: list }))
            }
            1 => Ok(Floor::One(One::read(b, books)?)),
            _ => Err(Error("a floor of another kind")),
        }
    }
    /// None: the channel is silent in this packet.
    pub fn decode(&self, b: &mut Bits, books: &[Book]) -> Result<Option<Curve>, End> {
        match self {
            Floor::Zero(f) => f.decode(b, books),
            Floor::One(f) => f.decode(b, books),
        }
    }
    /// The spectrum is multiplied with the curve.
    pub fn apply(&self, c: &Curve, spectrum: &mut [f32]) {
        match (self, c) {
            (Floor::Zero(f), Curve::Zero { amplitude, c }) => f.apply(*amplitude, c, spectrum),
            (Floor::One(f), Curve::One { y, on }) => f.apply(y, on, spectrum),
            _ => spectrum.fill(0.0),
        }
    }
}
impl Zero {
    /// 6.2.2.
    fn decode(&self, b: &mut Bits, books: &[Book]) -> Result<Option<Curve>, End> {
        let amplitude = b.u(self.bits)?;
        if amplitude == 0 {
            return Ok(None);
        }
        let k = b.u(ilog(self.books.len() as u32))? as usize;
        let book = &books[*self.books.get(k).ok_or(End)?];
        let (mut c, mut last) = (vec![], 0.0);
        let mut v = vec![0.0; book.dims];
        while c.len() < self.order {
            book.vector(b, &mut v)?;
            c.extend(v.iter().map(|x| x + last));
            last = c.last().copied().unwrap_or(0.0);
        }
        c.truncate(self.order);
        Ok(Some(Curve::Zero { amplitude, c }))
    }
    /// 6.2.3.
    fn apply(&self, amplitude: u32, c: &[f32], spectrum: &mut [f32]) {
        let n = spectrum.len();
        let bark = |x: f64| 13.1 * (0.00074 * x).atan() + 2.24 * (0.000_000_018_5 * x * x).atan() + 0.0001 * x;
        let map = |i: usize| ((bark(self.rate * i as f64 / (2.0 * n as f64)) * self.map as f64 / bark(0.5 * self.rate)).floor() as usize).min(self.map - 1);
        let cos: Vec<f64> = c.iter().map(|c| (*c as f64).cos()).collect();
        let mut i = 0;
        while i < n {
            let at = map(i);
            let w = (std::f64::consts::PI * at as f64 / self.map as f64).cos();
            let of = |first: usize| cos.iter().skip(first).step_by(2).map(|x| 4.0 * (x - w) * (x - w)).product::<f64>();
            let (p, q) = if c.len() % 2 == 1 { ((1.0 - w * w) * of(1), 0.25 * of(0)) } else { ((1.0 - w) / 2.0 * of(1), (1.0 + w) / 2.0 * of(0)) };
            let top = ((1u64 << self.bits) - 1) as f64;
            let v = (0.115_129_25 * (amplitude as f64 * self.offset / (top * (p + q).sqrt()) - self.offset)).exp() as f32;
            let v = if v.is_finite() { v } else { 0.0 };
            while i < n && map(i) == at {
                spectrum[i] *= v;
                i += 1;
            }
        }
    }
}
const RANGES: [i32; 4] = [256, 128, 86, 64];
impl One {
    /// 7.2.2.
    fn read(b: &mut Bits, books: &[Book]) -> Result<One, Error> {
        let mut me = One { classes: (0..b.u(5)?).map(|_| Ok(b.u(4)? as usize)).collect::<Result<_, Error>>()?, ..Default::default() };
        let known = |i: usize| if i < books.len() { Ok(i) } else { Err(Error("a floor of a book that is not there")) };
        for _ in 0..me.classes.iter().max().map_or(0, |m| m + 1) {
            let (dims, bits) = (b.u(3)? as usize + 1, b.u(2)?);
            let master = if bits > 0 { known(b.u(8)? as usize)? } else { 0 };
            let list = (0..1 << bits).map(|_| match b.u(8)? { 0 => Ok(None), n => known(n as usize - 1).map(Some) }).collect::<Result<_, Error>>()?;
            me.of.push(Class { dims, bits, master, books: list });
        }
        me.multiplier = b.u(2)? as usize + 1;
        let range = b.u(4)?;
        me.x = vec![0, 1 << range];
        for c in &me.classes {
            for _ in 0..me.of[*c].dims {
                me.x.push(b.u(range)?);
            }
        }
        if me.x.len() > 65 {
            return Err(Error("a floor has too many places"));
        }
        me.sorted = (0..me.x.len()).collect();
        me.sorted.sort_by_key(|i| me.x[*i]);
        if me.sorted.windows(2).any(|w| me.x[w[0]] == me.x[w[1]]) {
            return Err(Error("a floor has a place twice"));
        }
        for i in 0..me.x.len() {
            let before = |low: bool| (0..i).filter(|j| (me.x[*j] < me.x[i]) == low).min_by_key(|j| me.x[*j].abs_diff(me.x[i])).unwrap_or(0);
            me.beside.push((before(true), before(false)));
        }
        Ok(me)
    }
    /// 7.2.3, and the first step of 7.2.4.
    fn decode(&self, b: &mut Bits, books: &[Book]) -> Result<Option<Curve>, End> {
        if !b.flag()? {
            return Ok(None);
        }
        let range = RANGES[self.multiplier - 1];
        let first = ilog(range as u32 - 1);
        let mut coded = vec![b.u(first)? as i32, b.u(first)? as i32];
        for c in &self.classes {
            let c = &self.of[*c];
            let mut v = if c.bits > 0 { books[c.master].scalar(b)? } else { 0 };
            for _ in 0..c.dims {
                coded.push(match c.books[(v & ((1 << c.bits) - 1)) as usize] {
                    Some(k) => books[k].scalar(b)? as i32,
                    None => 0,
                });
                v >>= c.bits;
            }
        }
        let (mut y, mut on) = (coded.clone(), vec![false; coded.len()]);
        (on[0], on[1]) = (true, true);
        for i in 2..coded.len() {
            let (lo, hi) = self.beside[i];
            let said = point(self.x[lo] as i32, y[lo], self.x[hi] as i32, y[hi], self.x[i] as i32);
            let (above, below, val) = (range - said, said, coded[i]);
            y[i] = said;
            if val == 0 {
                continue;
            }
            (on[lo], on[hi], on[i]) = (true, true, true);
            y[i] = if val >= above.min(below).saturating_mul(2) {
                if above > below { val.saturating_sub(below).saturating_add(said) } else { said.saturating_sub(val).saturating_add(above - 1) }
            } else if val % 2 == 1 {
                said - (val + 1) / 2
            } else {
                said + val / 2
            };
        }
        Ok(Some(Curve::One { y, on }))
    }
    /// The second step of 7.2.4.
    fn apply(&self, y: &[i32], on: &[bool], spectrum: &mut [f32]) {
        let n = spectrum.len();
        let m = self.multiplier as i32;
        let (mut lx, mut ly) = (0usize, y[self.sorted[0]].saturating_mul(m));
        for &i in self.sorted.iter().skip(1).filter(|i| on[**i]) {
            let (hx, hy) = (self.x[i] as usize, y[i].saturating_mul(m));
            line(lx, ly, hx, hy, spectrum);
            (lx, ly) = (hx, hy);
            if lx >= n {
                return;
            }
        }
        line(lx, ly, n, ly, spectrum);
    }
}
/// 9.2.6.
fn point(x0: i32, y0: i32, x1: i32, y1: i32, x: i32) -> i32 {
    let (dy, adx) = (y1 as i64 - y0 as i64, (x1 - x0).max(1) as i64);
    let off = (dy.abs() * (x - x0) as i64 / adx).min(i32::MAX as i64 / 2) as i32;
    if dy < 0 { y0.saturating_sub(off) } else { y0.saturating_add(off) }
}
/// 9.2.7, and the table.
fn line(x0: usize, y0: i32, x1: usize, y1: i32, spectrum: &mut [f32]) {
    let (dy, adx) = (y1 as i64 - y0 as i64, x1.saturating_sub(x0) as i64);
    if adx <= 0 {
        return;
    }
    let base = dy / adx;
    let sy = if dy < 0 { base - 1 } else { base + 1 };
    let ady = dy.abs() - base.abs() * adx;
    let (mut y, mut err) = (y0 as i64, 0);
    let n = spectrum.len();
    for (k, s) in spectrum[x0.min(n)..x1.min(n)].iter_mut().enumerate() {
        if k > 0 {
            err += ady;
            if err >= adx {
                err -= adx;
                y += sy;
            } else {
                y += base;
            }
        }
        *s *= INVERSE_DB[y.clamp(0, 255) as usize];
    }
}
