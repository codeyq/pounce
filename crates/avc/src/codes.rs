//! How codes are found: those of CAVLC (9.2), the bin strings of CABAC (9.3.2), made from the tables as they stand in the document.
use crate::tables::*;
use std::sync::OnceLock;

/// The codes of one column of a table: which row a code is, and how long it is.
pub struct Vlc {
    /// By the next eight bits.
    short: Box<[(u8, u8); 256]>,
    /// Longer codes: the next sixteen bits, length, row.
    long: Vec<(u32, u32, u8)>,
}
impl Vlc {
    fn new<'a>(column: impl Iterator<Item = &'a str>) -> Vlc {
        let mut v = Vlc { short: Box::new([(0, 0); 256]), long: vec![] };
        for (row, code) in column.enumerate().filter(|(_, c)| *c != "-") {
            let n = code.len() as u32;
            let value = number(code);
            if n <= 8 {
                let first = (value << (8 - n)) as usize;
                v.short[first..first + (1 << (8 - n))].fill((row as u8, n as u8));
            } else {
                v.long.push((value << (16 - n), n, row as u8));
            }
        }
        v
    }
    /// The row that the next sixteen bits begin with, and the length of its code (0: there is none).
    #[inline(always)]
    pub fn find(&self, next: u32) -> (u8, u8) {
        let s = self.short[(next >> 8) as usize & 255];
        if s.1 > 0 { s } else { self.longer(next) }
    }
    fn longer(&self, next: u32) -> (u8, u8) {
        self.long.iter().find(|(code, n, _)| (next ^ code) >> (16 - n) == 0).map_or((0, 0), |l| (l.2, l.1 as u8))
    }
}
fn number(code: &str) -> u32 {
    code.bytes().fold(0, |v, b| v << 1 | u32::from(b == b'1'))
}
/// Bin strings, bin by bin: where a bin leads, or the number of the string that it ends.
pub struct Bins(Vec<[Step; 2]>);
#[derive(Copy, Clone)]
pub enum Step {
    To(u8),
    Is(u8),
}
impl Bins {
    fn new(strings: &[&str]) -> Bins {
        let mut b = Bins(vec![]);
        b.add(strings, "");
        b
    }
    /// The strings that begin so.
    fn add(&mut self, strings: &[&str], start: &str) -> Step {
        if let Some(k) = strings.iter().position(|s| *s == start) {
            return Step::Is(k as u8);
        }
        let at = self.0.len();
        self.0.push([Step::Is(0); 2]);
        for (bin, c) in ["0", "1"].into_iter().enumerate() {
            let next = format!("{start}{c}");
            if strings.iter().any(|s| s.starts_with(&next)) {
                self.0[at][bin] = self.add(strings, &next);
            }
        }
        Step::To(at as u8)
    }
    /// From the first bin on: `bin` gives the next one by its number and those before it (the first one the lowest bit).
    #[inline(always)]
    pub fn read(&self, mut bin: impl FnMut(u32, u32) -> bool) -> u32 {
        let (mut at, mut n, mut before) = (0u8, 0, 0);
        loop {
            let b = bin(n, before);
            match self.0[at as usize][usize::from(b)] {
                Step::To(next) => at = next,
                Step::Is(k) => return k as u32,
            }
            before |= u32::from(b) << n;
            n += 1;
        }
    }
}
pub struct Books {
    /// By nC: 0 and 1, 2 and 3, 4 to 7, 8 and above, -1, -2; the row of COEFF_TOKEN.
    pub tokens: [Vlc; 6],
    /// By tzVlcIndex from 1 on.
    pub zeros: [Vlc; 15],
    /// Of the DC of chroma: 4:2:0 and 4:2:2.
    pub zeros_dc: [Vec<Vlc>; 2],
    /// By zerosLeft from 1 on.
    pub runs: [Vlc; 7],
    pub i: Bins,
    pub p: Bins,
    pub b: Bins,
    pub p_sub: Bins,
    pub b_sub: Bins,
}
pub fn books() -> &'static Books {
    static B: OnceLock<Books> = OnceLock::new();
    B.get_or_init(|| Books {
        tokens: std::array::from_fn(|c| Vlc::new(COEFF_TOKEN.iter().map(|r| r.2[c]))),
        zeros: std::array::from_fn(|c| if c < 7 { Vlc::new(TOTAL_ZEROS_1.iter().map(|r| r[c])) } else { Vlc::new(TOTAL_ZEROS_8.iter().map(|r| r[c - 7])) }),
        zeros_dc: [
            (0..3).map(|c| Vlc::new(TOTAL_ZEROS_DC.iter().map(|r| r[c]))).collect(),
            (0..7).map(|c| Vlc::new(TOTAL_ZEROS_DC422.iter().map(|r| r[c]))).collect(),
        ],
        runs: std::array::from_fn(|c| Vlc::new(RUN_BEFORE.iter().map(|r| r[c]))),
        i: Bins::new(&I_BINS),
        p: Bins::new(&P_BINS),
        b: Bins::new(&B_BINS),
        p_sub: Bins::new(&P_SUB_BINS),
        b_sub: Bins::new(&B_SUB_BINS),
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn columns() -> Vec<Vec<&'static str>> {
        let mut o: Vec<Vec<&str>> = (0..6).map(|c| COEFF_TOKEN.iter().map(|r| r.2[c]).collect()).collect();
        o.extend((0..7).map(|c| TOTAL_ZEROS_1.iter().map(|r| r[c]).collect()));
        o.extend((0..8).map(|c| TOTAL_ZEROS_8.iter().map(|r| r[c]).collect()));
        o.extend((0..3).map(|c| TOTAL_ZEROS_DC.iter().map(|r| r[c]).collect()));
        o.extend((0..7).map(|c| TOTAL_ZEROS_DC422.iter().map(|r| r[c]).collect()));
        o.extend((0..7).map(|c| RUN_BEFORE.iter().map(|r| r[c]).collect()));
        o
    }
    #[test]
    fn every_code_is_found_and_nothing_else() {
        for column in columns() {
            let v = Vlc::new(column.iter().copied());
            for next in 0..1u32 << 16 {
                let text = format!("{next:016b}");
                let is: Vec<usize> = (0..column.len()).filter(|k| column[*k] != "-" && text.starts_with(column[*k])).collect();
                assert!(is.len() < 2, "no code is the beginning of another: {column:?}");
                let want = is.first().map_or((0, 0), |k| (*k as u8, column[*k].len() as u8));
                assert_eq!(v.find(next), want, "{text} of {column:?}");
            }
        }
    }
    #[test]
    fn every_string_of_bins_is_read() {
        let b = books();
        let all: [(&[&str], &Bins); 5] = [(&I_BINS, &b.i), (&P_BINS, &b.p), (&B_BINS, &b.b), (&P_SUB_BINS, &b.p_sub), (&B_SUB_BINS, &b.b_sub)];
        for (strings, bins) in all {
            for (k, s) in strings.iter().enumerate() {
                let mut read = String::new();
                let got = bins.read(|n, before| {
                    assert_eq!((n as usize, before), (read.len(), read.bytes().rev().fold(0, |v, b| v << 1 | u32::from(b == b'1'))));
                    read.push(s.as_bytes()[n as usize] as char);
                    read.ends_with('1')
                });
                assert_eq!((got as usize, read.as_str()), (k, *s));
            }
            let room: f64 = strings.iter().map(|s| 0.5f64.powi(s.len() as i32)).sum();
            assert_eq!(room, 1.0, "no string of bins leads nowhere: {strings:?}");
        }
    }
    #[test]
    fn scans_visit_every_place_once() {
        fn all<const N: usize>(mut s: [u8; N]) {
            s.sort_unstable();
            assert!(s.iter().enumerate().all(|(i, v)| i == *v as usize));
        }
        all(ZIGZAG4);
        all(FIELD4);
        all(ZIGZAG8);
        all(FIELD8);
    }
    /// What the tables are like by the document's own words.
    #[test]
    fn tables_are_what_the_document_says_of_them() {
        // 9.3.1.1: the contexts that all slices share begin alike in all
        assert!((0..11).chain(60..70).all(|c| CONTEXTS[c].iter().all(|x| *x == CONTEXTS[c][0])));
        // 9.3.3.2: states are ordered by a falling probability, 63 is the one that does not adapt
        assert!((0..4).all(|q| (1..63).all(|p| LPS[p][q] <= LPS[p - 1][q])));
        assert!(LPS[63] == [2; 4] && AFTER_LPS[63] == 63 && (1..62).all(|p| AFTER_LPS[p] <= p as u8));
        // every pattern once
        for k in 0..2 {
            let mut v: Vec<u8> = CODED_BLOCK_PATTERN.iter().map(|c| if k == 0 { c.0 } else { c.1 }).collect();
            v.sort_unstable();
            assert_eq!(v, (0..48).collect::<Vec<u8>>());
        }
        assert!(COEFF_TOKEN.iter().all(|(ones, total, _)| ones <= total && *ones < 4 && *total < 17));
    }
}
