//! From lines to whole numbers within a number of bits: the two loops of ISO/IEC 11172-3, C.1.5.4, with the best division into regions.
use crate::bank::Block;
use crate::tables::*;

/// The largest value of the stream.
const MOST: u32 = 8191 + 15;
/// Bits of one granule of a channel, at most.
pub const LARGEST: usize = 4095;

/// Books of pairs, and the largest value that each has.
const BOOKS: [(usize, u32); 15] = [(1, 1), (2, 2), (3, 2), (5, 3), (6, 3), (7, 5), (8, 5), (9, 5), (10, 7), (11, 7), (12, 7), (13, 15), (15, 15), (16, MOST), (24, MOST)];
/// Books (from, until) that are looked at for a largest value.
fn books(max: u32) -> (usize, usize) {
    match max {
        0 => (0, 0),
        1 => (0, 3),
        2 => (1, 3),
        3 => (3, 5),
        4 | 5 => (5, 8),
        6 | 7 => (8, 11),
        8..=15 => (11, 13),
        _ => (13, 15),
    }
}
/// The table of a book for a largest value.
fn table(book: usize, max: u32) -> usize {
    let b = BOOKS[book].0;
    if b < 16 {
        return b;
    }
    let over = max.saturating_sub(15);
    (b..b + 8).find(|t| over < 1 << LINBITS[*t]).unwrap_or(b + 7)
}
#[derive(Clone)]
pub struct Coded {
    pub value: [u32; 576],
    pub negative: [bool; 576],
    pub gain: u32,
    pub factors: [u8; 39],
    /// 1: a factor is twice as much.
    pub scale: u8,
    pub compress: u32,
    pub slen: [u8; 4],
    pub block: Block,
    pub layout: Layout,
    /// Bits of the factors, and of the values.
    pub bits: (usize, usize),
}
#[derive(Clone, Copy, Default)]
pub struct Layout {
    pub big: usize,
    pub quads: usize,
    pub book_b: bool,
    pub tables: [usize; 3],
    /// Bands of the first two regions, as the stream says them.
    pub regions: (usize, usize),
    /// Where they end, in lines.
    pub ends: [usize; 3],
    pub bits: usize,
}
/// Whether the factors of a stream are those of MPEG-1 (else of MPEG-2).
#[derive(Copy, Clone, PartialEq)]
pub struct Kind {
    pub first: bool,
}
impl Kind {
    /// How many factors have each of the four lengths.
    pub fn groups(self, short: bool) -> [usize; 4] {
        if short { [9, 9, 9, 9] } else { [6, 5, 5, 5] }
    }
    /// The cheapest way to say factors: (compress, lengths, bits).
    fn factors(self, f: &[u8], short: bool) -> Option<(u32, [u8; 4], usize)> {
        let groups = self.groups(short);
        let mut need = [0u8; 4];
        let mut at = 0;
        for (k, n) in groups.iter().enumerate() {
            let most = f[at..at + n].iter().copied().max().unwrap_or(0);
            need[k] = (8 - most.leading_zeros()) as u8;
            at += n;
        }
        let bits = |s: [u8; 4]| s.iter().zip(groups).map(|(s, n)| *s as usize * n).sum::<usize>();
        if self.first {
            // two lengths: of the lower bands (6 and 5 of long ones, 18 of short ones) and of the upper ones
            let (a, b) = (need[0].max(need[1]), need[2].max(need[3]));
            SLEN.iter().enumerate().filter(|(_, (x, y))| *x >= a && *y >= b).map(|(i, (x, y))| (i as u32, [*x, *x, *y, *y])).map(|(i, s)| (i, s, bits(s))).min_by_key(|x| x.2)
        } else {
            if need[0] > 4 || need[1] > 4 || need[2] > 3 || need[3] > 3 {
                return None;
            }
            let c = ((need[0] as u32 * 5 + need[1] as u32) << 4) + ((need[2] as u32) << 2) + need[3] as u32;
            Some((c, need, bits(need)))
        }
    }
    /// The largest factor of a band.
    fn most(self, band: usize, short: bool) -> u8 {
        if band < if short { 18 } else { 11 } { 15 } else { 7 }
    }
}
/// Where the values of a granule end, which tables they have and what they cost.
pub fn layout(v: &[u32; 576], bands: &[(usize, usize)], block: Block) -> Layout {
    let mut l = Layout::default();
    let mut i = 576;
    while i > 1 && v[i - 1] == 0 && v[i - 2] == 0 {
        i -= 2
    }
    let end = i;
    while i > 3 && v[i - 4..i].iter().all(|x| *x <= 1) {
        i -= 4
    }
    (l.big, l.quads) = (i / 2, (end - i) / 4);
    let (mut a, mut b) = (0usize, 0usize);
    for q in v[i..end].chunks_exact(4) {
        let k = (q[0] << 3 | q[1] << 2 | q[2] << 1 | q[3]) as usize;
        let signs = k.count_ones() as usize;
        a += QUADS_A[k].1 as usize + signs;
        b += QUADS_B[k].1 as usize + signs;
    }
    l.book_b = b < a;
    l.bits = a.min(b);
    if i == 0 {
        return l;
    }
    // what every band costs in every book that has its values, summed up from the first band
    const NONE: u32 = 1 << 20;
    let count = bands.iter().take_while(|(s, _)| *s < i).count();
    let mut sums = [[0u32; 15]; 40];
    let mut escapes = [0u32; 40];
    let mut most = [0u32; 40];
    let largest = v[..i].iter().copied().max().unwrap_or(0);
    let last = books(largest).1;
    for (b, (s, n)) in bands[..count].iter().enumerate() {
        let x = &v[*s..(s + n).min(i)];
        let m = x.iter().copied().max().unwrap_or(0);
        most[b] = m;
        let first = books(m).0;
        let mut cost = [NONE; 15];
        if m == 0 {
            // (pairs of zeros: the shortest code of every book)
            for (k, c) in cost[..last].iter_mut().enumerate() {
                *c = x.len() as u32 / 2 * PAIRS[BOOKS[k].0].1[0].1 as u32
            }
        } else {
            let signs: u32 = x.iter().map(|v| (*v > 0) as u32).sum();
            for (k, c) in cost[..last].iter_mut().enumerate().skip(first) {
                let (side, codes) = PAIRS[BOOKS[k].0];
                let cap = side as u32 - 1;
                *c = signs + x.chunks_exact(2).map(|p| codes[(p[0].min(cap) as usize) * side + p[1].min(cap) as usize].1 as u32).sum::<u32>();
            }
        }
        escapes[b + 1] = escapes[b] + x.iter().map(|v| (*v >= 15) as u32).sum::<u32>();
        for k in 0..15 {
            sums[b + 1][k] = sums[b][k] + cost[k];
        }
    }
    // the cheapest table of bands a until b
    let region = |a: usize, b: usize| -> (u32, usize) {
        if a >= b {
            return (0, 0);
        }
        let m = most[a..b].iter().copied().max().unwrap_or(0);
        let (f, t) = books(m);
        if m == 0 {
            return (0, 0);
        }
        (f..t)
            .map(|k| {
                let t = table(k, m);
                (sums[b][k] - sums[a][k] + (escapes[b] - escapes[a]) * LINBITS[t] as u32, t)
            })
            .min_by_key(|x| x.0)
            .unwrap_or((NONE, 0))
    };
    let edge = |b: usize| if b >= count { i } else { bands[b].0 };
    if block == Block::Long {
        let mut best = (u32::MAX, 0, 0, [0; 3]);
        for r0 in 0..16.min(count) {
            let x = region(0, r0 + 1);
            if x.0 >= best.0 {
                break;
            }
            for r1 in 0..8 {
                if r0 + r1 + 2 > 22 {
                    break;
                }
                let m = (r0 + r1 + 2).min(count);
                let y = region((r0 + 1).min(count), m);
                let z = region(m, count);
                let sum = x.0 + y.0 + z.0;
                if sum < best.0 {
                    best = (sum, r0, r1, [x.1, y.1, z.1])
                }
                if m == count {
                    break;
                }
            }
        }
        l.regions = (best.1, best.2);
        l.tables = best.3;
        l.ends = [edge(best.1 + 1), edge(best.1 + best.2 + 2), i];
        l.bits += best.0 as usize;
    } else {
        // (nine bands of short blocks, eight of the others: the stream does not say it)
        let cut = if block == Block::Short { 9 } else { 8 };
        let (x, y) = (region(0, cut.min(count)), region(cut.min(count), count));
        l.tables = [x.1, y.1, 0];
        l.ends = [edge(cut), i, i];
        l.bits += (x.0 + y.0) as usize;
    }
    l
}
pub struct Work<'a> {
    pub kind: Kind,
    pub bands: &'a [(usize, usize)],
    pub block: Block,
    pub allowed: &'a [f32],
    /// Lines above are left out.
    pub cut: usize,
}
fn power(x: f64) -> f32 {
    2f64.powf(x) as f32
}
/// x to 4/3 of every value, made once.
fn powers() -> &'static [f32] {
    static P: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
    P.get_or_init(|| (0..=MOST).map(|i| (i as f64).powf(4.0 / 3.0) as f32).collect())
}
impl Work<'_> {
    fn short(&self) -> bool {
        self.block == Block::Short
    }
    /// Bands that have a factor.
    fn with_factor(&self) -> usize {
        if self.short() { 36 } else { 21 }
    }
    /// What a band is multiplied with before it is rounded.
    fn step(&self, gain: i32, factor: u8, scale: u8) -> f64 {
        (210 - gain) as f64 / 4.0 + 0.5 * (1 + scale) as f64 * factor as f64
    }
    fn round(&self, x34: &[f32; 576], gain: i32, f: &[u8; 39], scale: u8, out: &mut [u32; 576]) -> bool {
        *out = [0; 576];
        let mut fits = true;
        for (b, (s, n)) in self.bands.iter().enumerate() {
            let e = (s + n).min(self.cut);
            if *s >= e {
                continue;
            }
            let m = power(self.step(gain, f[b], scale) * 0.75);
            let mut most = 0f32;
            for (o, x) in out[*s..e].iter_mut().zip(&x34[*s..e]) {
                let v = x * m + 0.4054;
                most = most.max(v);
                *o = v as u32;
            }
            fits &= most < MOST as f32;
        }
        fits
    }
    /// The finest gain whose values take at most `room` bits.
    fn gain(&self, x34: &[f32; 576], f: &[u8; 39], scale: u8, room: usize, from: i32, v: &mut [u32; 576]) -> Option<(i32, Layout)> {
        let mut try_at = |g: i32| -> Option<Layout> {
            let mut t = [0u32; 576];
            if !self.round(x34, g, f, scale, &mut t) {
                return None;
            }
            let l = layout(&t, self.bands, self.block);
            (l.bits <= room).then(|| {
                *v = t;
                l
            })
        };
        // in steps that grow until it fits, then halved
        let (mut no, mut yes) = (-1, None);
        let (mut g, mut by) = (from.clamp(0, 255), 4);
        match try_at(g) {
            Some(l) => {
                yes = Some((g, l));
                while g > 0 {
                    g = (g - by).max(0);
                    by *= 2;
                    match try_at(g) {
                        Some(l) => yes = Some((g, l)),
                        None => {
                            no = g;
                            break;
                        }
                    }
                }
            }
            None => {
                no = g;
                while g < 255 {
                    g = (g + by).min(255);
                    by *= 2;
                    match try_at(g) {
                        Some(l) => {
                            yes = Some((g, l));
                            break;
                        }
                        None => no = g,
                    }
                }
            }
        }
        let mut yes = yes?;
        while yes.0 - no > 1 {
            let m = (yes.0 + no) / 2;
            match try_at(m) {
                Some(l) => yes = (m, l),
                None => no = m,
            }
        }
        // (`v` is of the last one that fitted, which is this one)
        Some(yes)
    }
    /// Noise of every band, as a share of what it may have.
    fn noise(&self, x: &[f32; 576], v: &[u32; 576], gain: i32, f: &[u8; 39], scale: u8) -> Vec<f32> {
        let p = powers();
        self.bands
            .iter()
            .enumerate()
            .map(|(b, (s, n))| {
                let m = power(-self.step(gain, f[b], scale));
                let sum: f32 = x[*s..s + n]
                    .iter()
                    .zip(&v[*s..s + n])
                    .map(|(x, v)| {
                        let d = x.abs() - p[*v as usize] * m;
                        d * d
                    })
                    .sum();
                sum / self.allowed[b]
            })
            .collect()
    }
    pub fn code(&self, x: &[f32; 576], room: usize) -> Coded {
        let room = room.min(LARGEST);
        let x34: [f32; 576] = std::array::from_fn(|i| x[i].abs().powf(0.75));
        let negative = std::array::from_fn(|i| x[i] < 0.0);
        let empty = Coded { value: [0; 576], negative, gain: 210, factors: [0; 39], scale: 0, compress: 0, slen: [0; 4], block: self.block, layout: Layout::default(), bits: (0, 0) };
        if x[..self.cut].iter().all(|v| v.abs() < 1e-9) {
            return empty;
        }
        let n = self.with_factor();
        let (mut f, mut scale) = ([0u8; 39], 0u8);
        let mut from = 160;
        let mut best: Option<(f32, Coded)> = None;
        let mut worse = 0;
        for _ in 0..32 {
            let Some((compress, slen, part)) = self.kind.factors(&f[..if self.short() { 36 } else { 21 }], self.short()) else { break };
            if part >= room {
                break;
            }
            let mut v = [0u32; 576];
            let Some((gain, l)) = self.gain(&x34, &f, scale, room - part, from, &mut v) else { break };
            from = gain;
            let noise = self.noise(x, &v, gain, &f, scale);
            // how far bands are above what they may have, all together and the worst one
            let over: f32 = noise.iter().map(|r| r.max(1e-9).log10().max(0.0)).sum();
            let worst = noise.iter().copied().fold(0.0, f32::max);
            let score = over + 0.5 * worst.max(1.0).log10();
            if best.as_ref().is_none_or(|b| score < b.0) {
                worse = 0;
                best = Some((score, Coded { value: v, negative, gain: gain as u32, factors: f, scale, compress, slen, block: self.block, layout: l, bits: (part, l.bits) }));
            } else {
                worse += 1;
            }
            if worst <= 1.0 || worse > 4 {
                break;
            }
            // the bands that are farthest above get one more
            let limit = worst.sqrt().max(1.0);
            let mut grown = 0;
            for (b, r) in noise[..n].iter().enumerate() {
                if *r >= limit || (*r > 1.0 && worst < 2.0) {
                    f[b] += 1;
                    grown += 1;
                }
            }
            // (all of them is the same as a finer gain)
            if grown == 0 || grown == n {
                break;
            }
            if (0..n).any(|b| f[b] > self.kind.most(b, self.short())) {
                if scale == 1 {
                    break;
                }
                scale = 1;
                for x in &mut f {
                    *x = x.div_ceil(2)
                }
            }
        }
        best.map_or(empty, |b| b.1)
    }
}
