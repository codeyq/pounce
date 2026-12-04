//! Codebooks (3): words of bits for numbers, and the vectors that numbers stand for.
use crate::Error;
use crate::bits::{Bits, End, ilog};

const FAST: u32 = 9;
const NONE: u32 = u32::MAX;
const LEAF: u32 = 1 << 31;
pub struct Book {
    pub dims: usize,
    /// Of the next `FAST` bits: the entry and how long its word is, or where the tree goes on (length 0).
    fast: Vec<(u32, u8)>,
    /// Nodes of words that are longer: the next node, or the entry with the highest bit set.
    tree: Vec<[u32; 2]>,
    /// Lookup (3.3): the values that an entry's vector is made of.
    values: Vec<f32>,
    kind: u8,
    sequence: bool,
    /// Vectors of all entries, where that is not much.
    ready: Vec<f32>,
}
/// Packed as 9.2.2 says.
fn float(v: u32) -> f32 {
    let m = (v & 0x1f_ffff) as f64;
    let e = (v >> 21 & 0x3ff) as i32;
    (if v >> 31 == 1 { -m } else { m } * 2f64.powi(e - 788)) as f32
}
/// The greatest number whose power of `dims` is not above `entries` (9.2.3).
fn lookup1(entries: u32, dims: usize) -> u32 {
    if dims == 0 {
        return 0;
    }
    let mut r = (entries as f64).powf(1.0 / dims.max(1) as f64).floor() as u64;
    let fits = |r: u64| (0..dims).try_fold(1u64, |v, _| v.checked_mul(r).filter(|v| *v <= entries as u64)).is_some();
    while fits(r + 1) {
        r += 1;
    }
    while r > 0 && !fits(r) {
        r -= 1;
    }
    r as u32
}
impl Book {
    pub fn read(b: &mut Bits, room: &mut usize) -> Result<Book, Error> {
        if b.u(24)? != 0x56_4342 {
            return Err(Error("a codebook does not begin as one"));
        }
        let (dims, entries) = (b.u(16)? as usize, b.u(24)?);
        // (as the reference decoder limits it: ilog(dimensions) + ilog(entries) <= 24)
        if ilog(dims as u32) + ilog(entries) > 24 {
            return Err(Error("a codebook is too large"));
        }
        let take = |n: usize, room: &mut usize| -> Result<(), Error> {
            *room = room.checked_sub(n).ok_or(Error("codebooks are too large"))?;
            Ok(())
        };
        take(entries as usize, room)?;
        let mut lengths = vec![0u8; entries as usize];
        if !b.flag()? {
            let sparse = b.flag()?;
            for l in &mut lengths {
                if !sparse || b.flag()? {
                    *l = b.u(5)? as u8 + 1;
                }
            }
        } else {
            let (mut at, mut len) = (0usize, b.u(5)? + 1);
            while at < entries as usize {
                let n = b.u(ilog(entries - at as u32))? as usize;
                if at + n > entries as usize || len > 32 {
                    return Err(Error("a codebook has more words than entries"));
                }
                lengths[at..at + n].fill(len as u8);
                at += n;
                len += 1;
            }
        }
        let kind = b.u(4)? as u8;
        let (mut values, mut sequence) = (vec![], false);
        match kind {
            0 => {}
            1 | 2 => {
                let (min, delta) = (float(b.u(32)?), float(b.u(32)?));
                let bits = b.u(4)? + 1;
                sequence = b.flag()?;
                let n = if kind == 1 { lookup1(entries, dims) as usize } else { entries as usize * dims };
                if b.left() < n * bits as usize {
                    return Err(Error("a codebook is cut"));
                }
                take(n, room)?;
                for _ in 0..n {
                    values.push(b.u(bits)? as f32 * delta + min);
                }
            }
            _ => return Err(Error("a codebook has another kind of lookup")),
        }
        let (fast, tree) = words(&lengths)?;
        let mut me = Book { dims, fast, tree, values, kind, sequence, ready: vec![] };
        let all = entries as usize * dims;
        if kind > 0 && all <= 1 << 16 && take(all, room).is_ok() {
            let mut v = vec![0.0; all];
            for (e, v) in v.chunks_exact_mut(dims.max(1)).enumerate() {
                me.make(e as u32, v);
            }
            me.ready = v;
        }
        Ok(me)
    }
    /// A number (3.2.1).
    pub fn scalar(&self, b: &mut Bits) -> Result<u32, End> {
        let (mut v, len) = self.fast[b.peek(FAST) as usize];
        if len > 0 {
            b.skip(len as u32)?;
            return Ok(v);
        }
        if v == NONE {
            // (no word begins so)
            b.skip(u32::MAX)?;
        }
        b.skip(FAST)?;
        loop {
            v = self.tree[v as usize][b.u(1)? as usize];
            if v == NONE {
                b.skip(u32::MAX)?;
            }
            if v >> 31 == 1 {
                return Ok(v & !LEAF);
            }
        }
    }
    pub fn has_vectors(&self) -> bool {
        self.kind > 0 && self.dims > 0
    }
    /// The vector of an entry (3.2.1, 3.3).
    fn make(&self, entry: u32, v: &mut [f32]) {
        let mut last = 0.0;
        let n = if self.kind == 1 { self.values.len() as u64 } else { 0 };
        let mut divisor = 1u64;
        for (i, o) in v.iter_mut().enumerate() {
            let k = if self.kind == 1 { (entry as u64 / divisor).checked_rem(n).unwrap_or(0) as usize } else { entry as usize * self.dims + i };
            *o = self.values.get(k).copied().unwrap_or(0.0) + last;
            if self.sequence {
                last = *o;
            }
            divisor = divisor.saturating_mul(n.max(1));
        }
    }
    /// The vector that comes next. `v` is as long as the book has dimensions.
    pub fn vector(&self, b: &mut Bits, v: &mut [f32]) -> Result<(), End> {
        let e = self.scalar(b)?;
        match self.ready.get(e as usize * self.dims..(e as usize + 1) * self.dims) {
            Some(r) => v.copy_from_slice(r),
            None => self.make(e, v),
        }
        Ok(())
    }
}
type Words = (Vec<(u32, u8)>, Vec<[u32; 2]>);
/// Words of the lengths, each the lowest that is free (3.2.1).
fn words(lengths: &[u8]) -> Result<Words, Error> {
    let mut fast = vec![(NONE, 0u8); 1 << FAST];
    let mut tree: Vec<[u32; 2]> = vec![];
    let used = lengths.iter().filter(|l| **l > 0).count();
    if used == 1 {
        // (3.2.1, errata 20150226: one bit long, whichever bit it is)
        let e = lengths.iter().position(|l| *l > 0).unwrap_or(0);
        if lengths[e] != 1 {
            return Err(Error("a codebook of one word that is longer than a bit"));
        }
        fast.fill((e as u32, 1));
        return Ok((fast, tree));
    }
    // (free words: of each length the lowest free one, left-aligned in 32 bits; 0 = none)
    let mut free = [0u32; 33];
    let mut first = true;
    for (e, &len) in lengths.iter().enumerate().filter(|x| *x.1 > 0) {
        let len = len as usize;
        let code;
        if first {
            first = false;
            code = 0u32;
            for (i, f) in free.iter_mut().enumerate().take(len + 1).skip(1) {
                *f = 1u32 << (32 - i);
            }
        } else {
            let mut z = len;
            while z > 0 && free[z] == 0 {
                z -= 1;
            }
            if z == 0 {
                return Err(Error("a codebook has too many words"));
            }
            code = free[z];
            free[z] = 0;
            for y in (z + 1..=len).rev() {
                free[y] = code + (1u32 << (32 - y));
            }
        }
        // its bits come from the highest of the word on, which is the lowest of the stream
        let bit = |i: usize| (code >> (31 - i) & 1) as usize;
        let low = (0..len.min(FAST as usize)).fold(0usize, |v, i| v | bit(i) << i);
        if len <= FAST as usize {
            for k in 0..1usize << (FAST as usize - len) {
                fast[low | k << len] = (e as u32, len as u8);
            }
            continue;
        }
        if fast[low].0 == NONE {
            fast[low] = (tree.len() as u32, 0);
            tree.push([NONE; 2]);
        }
        let mut at = fast[low].0 as usize;
        for i in FAST as usize..len {
            let b = bit(i);
            if i + 1 == len {
                tree[at][b] = e as u32 | LEAF;
                break;
            }
            if tree[at][b] == NONE {
                tree[at][b] = tree.len() as u32;
                tree.push([NONE; 2]);
            }
            at = tree[at][b] as usize;
        }
    }
    // no room is left
    if used > 1 && free.iter().skip(1).any(|f| *f != 0) {
        return Err(Error("a codebook has too few words"));
    }
    Ok((fast, tree))
}
#[cfg(test)]
mod tests {
    use super::*;
    /// The example of 3.2.1.
    #[test]
    fn the_words_of_the_specification() {
        let l = [2u8, 4, 4, 4, 4, 2, 3, 3];
        let want = ["00", "0100", "0101", "0110", "0111", "10", "110", "111"];
        let (fast, tree) = words(&l).unwrap();
        assert!(tree.is_empty());
        for (e, w) in want.iter().enumerate() {
            let low = w.bytes().enumerate().fold(0, |v, (i, c)| v | ((c - b'0') as usize) << i);
            assert_eq!(fast[low], (e as u32, w.len() as u8), "{w}");
        }
        assert!(words(&[1, 1, 1]).is_err());
        assert!(words(&[1, 2]).is_err());
        // one entry: any bit is its word
        let (fast, _) = words(&[0, 1, 0]).unwrap();
        assert!(fast.iter().all(|f| *f == (1, 1)));
        assert!(words(&[0, 2]).is_err());
        // long ones, the shortest first or last: every entry is found by its word
        for l in [(1..=20).chain([20]).collect::<Vec<u8>>(), std::iter::once(20).chain((1..=20).rev()).collect(), vec![12; 4096]] {
            let (fast, tree) = words(&l).unwrap();
            let book = Book { dims: 1, fast, tree, values: vec![], kind: 0, sequence: false, ready: vec![] };
            let mut found = vec![false; l.len()];
            // (all words of 20 bits: each begins with one of the book)
            for w in 0u32..1 << 20 {
                let d = (w.reverse_bits() >> 12).to_le_bytes();
                let mut b = Bits::new(&d);
                let e = book.scalar(&mut b).unwrap() as usize;
                assert_eq!(32 - b.left(), l[e] as usize, "{w:020b}");
                found[e] = true;
            }
            assert!(found.iter().all(|f| *f));
        }
    }
    #[test]
    fn numbers() {
        assert_eq!((lookup1(1, 1), lookup1(80, 4), lookup1(81, 4), lookup1(0, 3), lookup1(1 << 20, 2)), (1, 2, 3, 0, 1024));
        // 1 = mantissa 1, exponent 788; -1.5 = mantissa 3 with the sign, 2 to the -1
        assert_eq!((float(788 << 21 | 1), float(1 << 31 | 787 << 21 | 3)), (1.0, -1.5));
    }
}
