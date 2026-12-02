// SPDX-License-Identifier: LGPL-2.1-or-later. After files of FFmpeg, see NOTICE.md.
//! Look-up tables for the code books.
use crate::bits::Bits;
use crate::tables::{AC, DC, RUN};
use std::sync::OnceLock;

/// Bits looked at by the first table. Four fast symbols fit in one refill.
pub(crate) const FAST: u32 = 13;
/// A symbol in a table: bits 0..6 length in bits (0 = not in the fast table), 8..16 how far the scan position moves, 16..31 `2 * |level| + 1`,
/// 31 sign.
pub(crate) type Symbol = u32;
/// Move of the end-of-block symbol: no damaged run can reach it (63 + 63).
pub(crate) const EOB_MOVE: u32 = 128;

pub(crate) struct AcTable {
    /// Symbols whose code, sign, extension and run fit in `FAST` bits.
    pub fast: Box<[Symbol; 1 << FAST]>,
    /// Canonical code: left-aligned end of the 16-bit code values of each length, and the index of the symbol that a value of that length has.
    end: [u32; 16],
    first: [i32; 16],
    symbols: [Option<u8>; 257],
    /// 10-bit look-up: length << 8 | run.
    run: [u16; 1024],
    index_bits: u32,
}
/// First canonical code of every length (left-aligned in 16 bits, end exclusive) and the offset from code value to symbol index.
fn canonical<const N: usize>(lengths: &[u8; N], width: u32) -> ([u32; N], [i32; N]) {
    let (mut end, mut first) = ([0; N], [0; N]);
    let (mut code, mut index) = (0u32, 0i32);
    for (k, &count) in lengths.iter().enumerate() {
        first[k] = index - code as i32;
        code += count as u32;
        index += count as i32;
        end[k] = code << (width - 1 - k as u32);
        code <<= 1;
    }
    (end, first)
}
impl AcTable {
    fn new(book: usize, index_bits: u32) -> Self {
        let ac = &AC[book];
        let (end, first) = canonical(&ac.lengths, 16);
        let mut symbols = [None; 257];
        for (k, &s) in ac.symbols.iter().enumerate() {
            symbols[k + usize::from(k >= ac.eob)] = Some(s);
        }
        let mut run = [0u16; 1024];
        let (run_end, run_first) = canonical(&RUN[ac.run].lengths, 10);
        for (v, r) in run.iter_mut().enumerate() {
            let k = run_end.iter().position(|&e| (v as u32) < e).unwrap_or(9);
            let i = (v >> (9 - k)) as i32 + run_first[k];
            *r = (k as u16 + 1) << 8 | RUN[ac.run].runs[i as usize] as u16;
        }
        let mut t = AcTable { fast: vec![0; 1 << FAST].try_into().expect("size"), end, first, symbols, run, index_bits };
        for v in 0..1u32 << FAST {
            let text = (v << (32 - FAST)).to_be_bytes();
            let (s, _) = t.slow(Bits::new(&text));
            if s & 0x3f <= FAST {
                t.fast[v as usize] = s;
            }
        }
        t
    }
    /// Decodes one symbol of any length; returns it with the reader behind it.
    #[cold]
    #[inline(never)]
    pub fn slow<'a>(&self, mut r: Bits<'a>) -> (Symbol, Bits<'a>) {
        r.refill();
        let v = r.peek(16);
        let k = self.end.iter().position(|&e| v < e).unwrap_or(15);
        let index = (v >> (15 - k)) as i32 + self.first[k];
        let mut len = k as u32 + 1;
        r.skip(len);
        let Some(s) = self.symbols.get(index as usize).copied().flatten() else { return (len | EOB_MOVE << 8, r) };
        let sign = r.take(1);
        let mut level = (s >> 2) as u32 + 1;
        len += 1;
        if s & 1 != 0 {
            level += r.take(self.index_bits) << 6;
            len += self.index_bits;
        }
        let mut run = 0;
        if s & 2 != 0 {
            let e = self.run[r.peek(10) as usize] as u32;
            r.skip(e >> 8);
            len += e >> 8;
            run = e & 0xff;
        }
        (sign << 31 | (2 * level + 1) << 16 | (run + 1) << 8 | len, r)
    }
}
/// The run/level table of a code book; built at first use. Level extensions have 4 bits in 8-bit books and 6 in the others.
pub(crate) fn ac(book: usize) -> &'static AcTable {
    static T: [OnceLock<AcTable>; 6] = [const { OnceLock::new() }; 6];
    T[book].get_or_init(|| AcTable::new(book, if matches!(book, 0 | 3) { 6 } else { 4 }))
}
/// Sizes of DC differences by the next 7 bits: code length << 4 | size.
pub(crate) fn dc(bits: u8) -> &'static [u8; 128] {
    static T: [OnceLock<[u8; 128]>; 2] = [const { OnceLock::new() }; 2];
    let high = usize::from(bits > 8);
    T[high].get_or_init(|| {
        let (lengths, sizes) = &DC[high];
        let (end, first) = canonical(lengths, 7);
        std::array::from_fn(|v| {
            let k = end.iter().position(|&e| (v as u32) < e).unwrap_or(6);
            (k as u8 + 1) << 4 | sizes[((v >> (6 - k)) as i32 + first[k]) as usize]
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The books are complete prefix codes: no bit pattern lacks a symbol, none has two.
    #[test]
    fn code_books_are_complete() {
        for a in &AC {
            assert_eq!(a.lengths.iter().map(|&n| n as u32).sum::<u32>(), 257);
            assert_eq!(a.lengths.iter().enumerate().map(|(k, &n)| (n as u32) << (15 - k)).sum::<u32>(), 1 << 16);
            let mut s = a.symbols;
            s.sort_unstable();
            assert!(s.iter().enumerate().all(|(i, &v)| v as usize == i), "every (level, flags) once");
        }
        for r in &RUN {
            assert_eq!(r.lengths.iter().map(|&n| n as u32).sum::<u32>(), 62);
            assert_eq!(r.lengths.iter().enumerate().map(|(k, &n)| (n as u32) << (9 - k)).sum::<u32>(), 1 << 10);
            let mut s = r.runs;
            s.sort_unstable();
            assert!(s.iter().enumerate().all(|(i, &v)| v as usize == i + 1));
        }
        for (l, s) in &DC {
            assert_eq!(l.iter().map(|&n| n as usize).sum::<usize>(), s.len());
            assert_eq!(l.iter().enumerate().map(|(k, &n)| (n as u32) << (6 - k)).sum::<u32>(), 1 << 7);
        }
    }
    /// The fast table says the same as decoding bit by bit.
    #[test]
    fn fast_symbols_match_slow_ones() {
        for book in 0..AC.len() {
            let t = ac(book);
            let mut hit = 0;
            for v in 0..1u32 << FAST {
                let text = (v << (32 - FAST) | 0x2aaa5).to_be_bytes();
                let (s, r) = t.slow(Bits::new(&text));
                assert_eq!(r.consumed_bits() as u32, s & 0x3f);
                let f = t.fast[v as usize];
                if f != 0 {
                    hit += 1;
                    assert_eq!(f, s, "book {book} value {v:b}");
                }
            }
            assert!(hit > 7000, "{hit}");
        }
    }
}
