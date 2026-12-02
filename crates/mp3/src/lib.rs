//! An encoder of MP3: Layer III of ISO/IEC 11172-3 (44.1, 48 and 32 kHz) and of 13818-3 (22.05, 24 and 16 kHz), at a constant bit rate, in safe Rust. macOS
//! has none. Written after the standard's description of the encoder; the tables and where they come from are in `tables.rs`. Long and short blocks, sum and
//! difference, noise shaped by what is heard (`hear.rs`), a reservoir of bits, and a first frame that says how long the sound is, so that what is decoded
//! begins and ends where the sound did.
#![forbid(unsafe_code)]
mod bank;
mod hear;
mod quant;
#[rustfmt::skip]
mod tables;

use bank::{Bank, Block, Tables};
use hear::Bands;
use quant::{Coded, Kind, Work};
use std::collections::VecDeque;

pub const RATES: [u32; 6] = [44100, 48000, 32000, 22050, 24000, 16000];
const KBPS: [[u32; 14]; 2] = [
    [32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320],
    [8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
];
/// Samples by which what a decoder gives out is late because of the decoder (the bank and the overlap of it: 528, and one), and because of this encoder.
const DECODER: u64 = 529;
const ENCODER: u64 = 528;

/// The bit rates that a rate of samples has, kb/s.
pub fn bitrates(rate: u32) -> Option<&'static [u32]> {
    RATES.iter().position(|r| *r == rate).map(|i| &KBPS[i / 3][..])
}

struct Writer {
    out: Vec<u8>,
    bits: usize,
}
impl Writer {
    fn new() -> Writer {
        Writer { out: vec![], bits: 0 }
    }
    fn put(&mut self, value: u32, n: usize) {
        for k in (0..n).rev() {
            if self.bits % 8 == 0 {
                self.out.push(0)
            }
            let last = self.out.len() - 1;
            self.out[last] |= ((value >> k & 1) as u8) << (7 - self.bits % 8);
            self.bits += 1;
        }
    }
}
/// The bands of one granule of every channel, with whether something begins in it: in which third.
struct Granule {
    bands: Vec<[[f32; 18]; 32]>,
    begins: Option<usize>,
}
/// A frame whose place is known: its head, and how many bytes of sound lie behind it.
struct Slot {
    head: Vec<u8>,
    room: usize,
}
pub struct Encoder {
    rate: u32,
    channels: usize,
    /// kb/s
    kbps: u32,
    kind: Kind,
    tables: Tables,
    long: Bands,
    short: Bands,
    banks: Vec<Bank>,
    /// Samples that do not fill a granule yet, by channel.
    waiting: Vec<Vec<f32>>,
    ahead: VecDeque<Granule>,
    /// Energy of the last thirds of granules.
    thirds: [f32; 3],
    before: Block,
    owed: bool,
    cut: (usize, usize),
    /// Bytes of sound that earlier frames have left, and at most.
    kept: usize,
    most_kept: usize,
    /// What the whole bytes of a frame left over, for the padding.
    rest: u32,
    slots: VecDeque<Slot>,
    sound: VecDeque<u8>,
    samples: u64,
    frames: u64,
    bytes: u64,
    crc: u16,
    peak: f32,
}
impl Encoder {
    /// `kbps` is one of `bitrates`.
    pub fn new(rate: u32, channels: u32, kbps: u32) -> Result<Encoder, String> {
        let list = |v: &[u32]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(", ");
        let at = RATES.iter().position(|r| *r == rate).ok_or_else(|| format!("MP3 has sample rates of {} Hz, not {rate}", list(&RATES)))?;
        if !(1..=2).contains(&channels) {
            return Err(format!("MP3 has 1 or 2 channels, not {channels}"));
        }
        let first = at < 3;
        if !KBPS[at / 3].contains(&kbps) {
            return Err(format!("MP3 has bit rates of {} kb/s at {rate} Hz, not {kbps}", list(&KBPS[at / 3])));
        }
        // what a bit rate has no room for is left out, so that the rest is clean
        let per = kbps as f64 / channels as f64 * if first { 1.0 } else { 1.6 };
        let top = match per {
            x if x < 32.0 => 8000.0,
            x if x < 48.0 => 11000.0,
            x if x < 64.0 => 15000.0,
            x if x < 80.0 => 16500.0,
            x if x < 96.0 => 18000.0,
            x if x < 112.0 => 19500.0,
            x if x < 160.0 => 20500.0,
            _ => 24000.0,
        };
        let cut = (((top / (rate as f64 / 2.0) * 576.0) as usize).min(576) + 1) & !1;
        let frame = (if first { 144_000 } else { 72_000 }) * kbps as usize / rate as usize;
        let mut e = Encoder {
            rate,
            channels: channels as usize,
            kbps,
            kind: Kind { first },
            tables: Tables::new(),
            long: Bands::new(&tables::LONG[at], rate, false),
            short: Bands::new(&tables::SHORT[at], rate, true),
            banks: (0..channels).map(|_| Bank::new()).collect(),
            waiting: vec![vec![]; channels as usize],
            ahead: VecDeque::new(),
            thirds: [0.0; 3],
            before: Block::Long,
            owed: false,
            cut: (cut.min(576), (cut.min(576) / 3 * 3).min(576)),
            kept: 0,
            // (a decoder keeps 7680 bits of a frame and what came before it)
            most_kept: (if first { 511 } else { 255 }).min(960usize.saturating_sub(frame)),
            rest: 0,
            slots: VecDeque::new(),
            sound: VecDeque::new(),
            samples: 0,
            frames: 0,
            bytes: 0,
            crc: 0,
            peak: 0.0,
        };
        // (lines of short blocks go up to the next band, so that no pair is cut)
        e.cut.1 = e.short.at.iter().map(|(a, n)| a + n).find(|x| *x >= e.cut.1).unwrap_or(576);
        Ok(e)
    }
    fn granules(&self) -> usize {
        if self.kind.first { 2 } else { 1 }
    }
    fn side(&self) -> usize {
        match (self.kind.first, self.channels) {
            (true, 1) => 17,
            (true, _) => 32,
            (false, 1) => 9,
            (false, _) => 17,
        }
    }
    fn header(&self, kbps: u32, padding: bool, ms: bool) -> [u8; 4] {
        let at = RATES.iter().position(|r| *r == self.rate).unwrap_or(0);
        let k = KBPS[at / 3].iter().position(|x| *x == kbps).unwrap_or(0) + 1;
        [
            0xff,
            // no checksum
            if self.kind.first { 0xfb } else { 0xf3 },
            (k as u8) << 4 | (at as u8 % 3) << 2 | (padding as u8) << 1,
            // stereo is said to be joint, with or without sum and difference; an original
            if self.channels == 1 { 3 << 6 } else { 1 << 6 | (ms as u8) << 5 } | 1 << 2,
        ]
    }
    /// Bytes of a frame that may hold what is said of the whole file.
    fn head_kbps(&self) -> u32 {
        let at = RATES.iter().position(|r| *r == self.rate).unwrap_or(0);
        let need = 4 + self.side() + 120 + 36;
        KBPS[at / 3].iter().copied().find(|k| self.frame_bytes(*k) >= need).unwrap_or(self.kbps)
    }
    fn frame_bytes(&self, kbps: u32) -> usize {
        (if self.kind.first { 144_000 } else { 72_000 }) * kbps as usize / self.rate as usize
    }
    /// Bytes at the beginning of the file that `finish` gives.
    pub fn head_len(&self) -> usize {
        self.frame_bytes(self.head_kbps())
    }
    /// Interleaved samples. What is finished is added to `out`.
    pub fn push(&mut self, x: &[f32], out: &mut Vec<u8>) {
        let ch = self.channels;
        self.samples += (x.len() / ch) as u64;
        for f in x.chunks_exact(ch) {
            for (w, v) in self.waiting.iter_mut().zip(f) {
                // (what is no number is silence)
                let v = if v.is_finite() { v.clamp(-8.0, 8.0) } else { 0.0 };
                self.peak = self.peak.max(v.abs());
                w.push(v)
            }
        }
        self.granules_of(out);
    }
    fn granules_of(&mut self, out: &mut Vec<u8>) {
        let mut at = 0;
        while self.waiting[0].len() - at >= 576 {
            let mut bands = vec![];
            for c in 0..self.channels {
                bands.push(self.banks[c].bands(&self.tables, &self.waiting[c][at..at + 576]));
            }
            at += 576;
            let begins = self.begins(&bands);
            self.ahead.push_back(Granule { bands, begins });
            if self.ahead.len() > self.granules() {
                self.frame(out)
            }
        }
        for w in &mut self.waiting {
            w.drain(..at);
        }
    }
    /// Whether the sound gets louder at once, and where.
    fn begins(&mut self, bands: &[[[f32; 18]; 32]]) -> Option<usize> {
        let mut found = None;
        for k in 0..3 {
            let e: f32 = bands.iter().flat_map(|b| b[3..].iter()).flat_map(|b| &b[6 * k..6 * k + 6]).map(|v| v * v).sum();
            let mean = (self.thirds.iter().sum::<f32>() / 3.0).max(1e-7);
            if found.is_none() && e > 10.0 * mean && e > 1e-5 {
                found = Some(k)
            }
            self.thirds = [self.thirds[1], self.thirds[2], e];
        }
        found
    }
    /// The block of the granule `g` of those that wait.
    fn block(&mut self, g: usize) -> Block {
        // (what begins in the last third of a granule lies outside of the long window that rises to it)
        let in_first = |x: Option<&Granule>| x.and_then(|x| x.begins).is_some_and(|k| k < 2);
        let late = self.ahead[g].begins == Some(2);
        let short = self.owed || in_first(self.ahead.get(g));
        let next = late || in_first(self.ahead.get(g + 1));
        self.owed = late;
        self.before = match (short, self.before, next) {
            (true, _, _) | (false, Block::Short, true) | (false, Block::Start, _) => Block::Short,
            (false, Block::Short, false) => Block::Stop,
            (false, _, true) => Block::Start,
            (false, _, false) => Block::Long,
        };
        self.before
    }
    /// One frame of the granules that wait first.
    fn frame(&mut self, out: &mut Vec<u8>) {
        let (n, ch) = (self.granules(), self.channels);
        let blocks: Vec<Block> = (0..n).map(|g| self.block(g)).collect();
        let mut lines: Vec<Vec<[f32; 576]>> = vec![];
        for block in &blocks {
            let Some(q) = self.ahead.pop_front() else { return };
            let made: Vec<[f32; 576]> = self.banks.iter_mut().zip(&q.bands).map(|(b, x)| b.lines(&self.tables, x, *block)).collect();
            lines.push(if *block == Block::Short { made.iter().map(|l| self.in_order(l)).collect() } else { made });
        }
        // what is heard of left and right, and whether their sum and difference ask for less
        type Asked = (Vec<f32>, Vec<f32>);
        let heard = |g: usize, x: &[f32; 576]| -> Asked { (if blocks[g] == Block::Short { &self.short } else { &self.long }).masking(x) };
        let mut asked: Vec<Vec<Asked>> = lines.iter().enumerate().map(|(g, l)| l.iter().map(|x| heard(g, x)).collect()).collect();
        let bands = |g: usize| if blocks[g] == Block::Short { &self.short.at } else { &self.long.at };
        let want = |a: &[Vec<Asked>]| -> f32 { a.iter().enumerate().flat_map(|(g, v)| v.iter().map(move |a| (g, a))).map(|(g, (e, t))| hear::asked(e, t, bands(g))).sum() };
        let mut ms = false;
        if ch == 2 {
            let mut other = lines.clone();
            for l in &mut other {
                let (a, b) = l.split_at_mut(1);
                for (x, y) in a[0].iter_mut().zip(b[0].iter_mut()) {
                    let r = std::f32::consts::FRAC_1_SQRT_2;
                    (*x, *y) = ((*x + *y) * r, (*x - *y) * r);
                }
            }
            let sums: Vec<Vec<Asked>> = other
                .iter()
                .zip(&asked)
                .map(|(l, a)| {
                    let least: Vec<f32> = a[0].1.iter().zip(&a[1].1).map(|(x, y)| x.min(*y)).collect();
                    l.iter().zip(0..2).map(|(x, _)| (bands_energy(x, if least.len() == 39 { &self.short.at } else { &self.long.at }), least.clone())).collect()
                })
                .collect();
            if want(&sums) < want(&asked) * 0.97 {
                (lines, asked, ms) = (other, sums, true)
            }
        }
        // the place of this frame, and what its parts may have
        let units = (if self.kind.first { 144_000 } else { 72_000 }) * self.kbps;
        let whole = self.frame_bytes(self.kbps);
        self.rest += units % self.rate;
        let padding = self.rest >= self.rate;
        if padding {
            self.rest -= self.rate
        }
        let room = whole + padding as usize - 4 - self.side();
        let mean = room * 8 / (n * ch);
        let need: Vec<Vec<f32>> = asked.iter().enumerate().map(|(g, v)| v.iter().map(|(e, t)| hear::asked(e, t, bands(g)) + 20.0).collect()).collect();
        let total: f32 = need.iter().flatten().sum();
        // a frame that is easy keeps some for one that is not
        let spare = self.kept * 8;
        let mut left = if total > (room * 8) as f32 {
            room * 8 + spare * 6 / 10
        } else if self.kept + 8 < self.most_kept {
            room * 8 * 11 / 12
        } else {
            room * 8
        };
        let mut coded: Vec<Vec<Coded>> = vec![];
        let mut open = total;
        let mut parts = n * ch;
        for g in 0..n {
            coded.push(vec![]);
            for c in 0..ch {
                // by what it asks for, but no part starves and none takes all
                let fair = left as f32 * need[g][c] / open.max(1.0);
                let each = (left / parts) as f32;
                let r = if parts == 1 { left } else { (fair * 0.7 + each * 0.3) as usize };
                let w = Work {
                    kind: self.kind,
                    bands: bands(g),
                    block: blocks[g],
                    allowed: &asked[g][c].1,
                    cut: if blocks[g] == Block::Short { self.cut.1 } else { self.cut.0 },
                };
                let q = w.code(&lines[g][c], r.min(mean * 4).min(left));
                left -= (q.bits.0 + q.bits.1).min(left);
                open -= need[g][c];
                parts -= 1;
                coded[g].push(q);
            }
        }
        let mut s = Writer::new();
        for b in self.header(self.kbps, padding, ms) {
            s.put(b as u32, 8)
        }
        s.put(self.kept as u32, if self.kind.first { 9 } else { 8 });
        s.put(0, if self.kind.first { if ch == 1 { 5 } else { 3 } } else { ch });
        if self.kind.first {
            s.put(0, 4 * ch)
        }
        let mut d = Writer::new();
        for q in coded.iter().flatten() {
            self.side_of(&mut s, q);
            self.sound_of(&mut d, q);
        }
        debug_assert_eq!(s.bits, (4 + self.side()) * 8);
        let mut bytes = d.out;
        // what nobody can keep is filled up
        let most = (self.kept + room).saturating_sub(self.most_kept);
        if bytes.len() < most {
            bytes.resize(most, 0)
        }
        self.kept = self.kept + room - bytes.len();
        self.sound.extend(bytes);
        self.slots.push_back(Slot { head: s.out, room });
        self.give(out);
    }
    /// Lines of short blocks as the stream has them: by band, then window, then line.
    fn in_order(&self, l: &[f32; 576]) -> [f32; 576] {
        let mut out = [0f32; 576];
        for (b, (at, n)) in self.short.at.iter().enumerate() {
            let w = b % 3;
            let first = (at - w * n) / 3;
            for k in 0..*n {
                out[at + k] = l[3 * (first + k) + w];
            }
        }
        out
    }
    fn side_of(&self, s: &mut Writer, q: &Coded) {
        let l = &q.layout;
        s.put((q.bits.0 + q.bits.1) as u32, 12);
        s.put(l.big as u32, 9);
        s.put(q.gain, 8);
        s.put(q.compress, if self.kind.first { 4 } else { 9 });
        if q.block == Block::Long {
            s.put(0, 1);
            for t in l.tables {
                s.put(t as u32, 5)
            }
            s.put(l.regions.0 as u32, 4);
            s.put(l.regions.1 as u32, 3);
        } else {
            s.put(1, 1);
            s.put(q.block as u32, 2);
            s.put(0, 1);
            s.put(l.tables[0] as u32, 5);
            s.put(l.tables[1] as u32, 5);
            s.put(0, 9);
        }
        if self.kind.first {
            s.put(0, 1)
        }
        s.put(q.scale as u32, 1);
        s.put(l.book_b as u32, 1);
    }
    fn sound_of(&self, d: &mut Writer, q: &Coded) {
        let from = d.bits;
        let mut at = 0;
        for (k, n) in self.kind.groups(q.block == Block::Short).into_iter().enumerate() {
            for f in &q.factors[at..at + n] {
                d.put(*f as u32, q.slen[k] as usize)
            }
            at += n;
        }
        let l = &q.layout;
        let mut i = 0;
        for (t, end) in l.tables.iter().zip(l.ends) {
            let (side, codes) = tables::PAIRS.get(*t).copied().unwrap_or((16, tables::PAIRS[24].1));
            let bits = tables::LINBITS[*t] as usize;
            while i < end {
                if *t > 0 {
                    let (x, y) = (q.value[i], q.value[i + 1]);
                    let (a, b) = if bits > 0 { (x.min(15), y.min(15)) } else { (x, y) };
                    let (c, n) = codes[a as usize * side + b as usize];
                    d.put(c, n as usize);
                    for (v, j) in [(x, i), (y, i + 1)] {
                        if bits > 0 && v >= 15 {
                            d.put(v - 15, bits)
                        }
                        if v > 0 {
                            d.put(q.negative[j] as u32, 1)
                        }
                    }
                }
                i += 2;
            }
        }
        for k in 0..l.quads {
            let v = &q.value[i + 4 * k..i + 4 * k + 4];
            let (c, n) = (if l.book_b { tables::QUADS_B } else { tables::QUADS_A })[(v[0] << 3 | v[1] << 2 | v[2] << 1 | v[3]) as usize];
            d.put(c, n as usize);
            for (j, v) in v.iter().enumerate() {
                if *v > 0 {
                    d.put(q.negative[i + 4 * k + j] as u32, 1)
                }
            }
        }
        debug_assert_eq!(d.bits - from, q.bits.0 + q.bits.1);
    }
    /// Frames whose sound is there.
    fn give(&mut self, out: &mut Vec<u8>) {
        while self.slots.front().is_some_and(|s| self.sound.len() >= s.room) {
            let Some(s) = self.slots.pop_front() else { return };
            let from = out.len();
            out.extend(&s.head);
            out.extend(self.sound.drain(..s.room));
            self.crc = crc16(self.crc, &out[from..]);
            self.frames += 1;
            self.bytes += (out.len() - from) as u64;
        }
    }
    /// The end: what is left, and the first frame, which says how long the sound is (it has its place before everything else).
    pub fn finish(mut self, out: &mut Vec<u8>) -> Vec<u8> {
        let whole = (self.granules() * 576) as u64;
        // the last sample comes out of a decoder this much later
        let need = self.samples + ENCODER + DECODER;
        // (a reader asks for several frames in a row before it takes anything for MP3)
        let total = need.max(2304).div_ceil(whole) * whole;
        // (a granule more is looked at before a frame is made)
        let zeros = (total - self.samples) as usize + 576;
        for w in &mut self.waiting {
            w.extend(std::iter::repeat_n(0.0, zeros))
        }
        self.granules_of(out);
        let left: usize = self.slots.iter().map(|s| s.room).sum::<usize>() - self.sound.len();
        self.sound.extend(std::iter::repeat_n(0, left));
        self.give(out);
        debug_assert_eq!(self.frames * whole, total);
        let pad = total - self.samples - ENCODER;
        self.head(pad as u32)
    }
    /// "Info", as it was set by Xing for constant rates, and the fields that LAME puts behind it: what a decoder leaves out at the beginning and at the end.
    /// (Readers look for the name of LAME to know that the fields are there.)
    fn head(&self, pad: u32) -> Vec<u8> {
        let kbps = self.head_kbps();
        let size = self.frame_bytes(kbps);
        let mut o = self.header(kbps, false, false).to_vec();
        o.resize(4 + self.side(), 0);
        o.extend(b"Info");
        o.extend(15u32.to_be_bytes());
        o.extend((self.frames as u32).to_be_bytes());
        o.extend(((self.bytes + size as u64).min(u32::MAX as u64) as u32).to_be_bytes());
        o.extend((0..100u32).map(|i| (i * 256 / 100) as u8));
        o.extend(0u32.to_be_bytes());
        o.extend(b"LAME     ");
        // (tag 0, constant rate; the band that is left in, in hundreds of Hz)
        o.push(1);
        o.push(((self.cut.0 as u64 * self.rate as u64 / 2 / 576 + 50) / 100) as u8);
        o.extend(self.peak.to_be_bytes());
        // no gain is said
        o.extend([0; 4]);
        o.push(0);
        o.push(self.kbps.min(255) as u8);
        let d = (ENCODER as u32) << 12 | pad.min(4095);
        o.extend(&d.to_be_bytes()[1..]);
        // noise shaping, gain of MP3, preset
        o.extend([0; 4]);
        o.extend(((self.bytes + size as u64).min(u32::MAX as u64) as u32).to_be_bytes());
        o.extend(self.crc.to_be_bytes());
        let c = crc16(0, &o);
        o.extend(c.to_be_bytes());
        o.resize(size, 0);
        o
    }
}
fn bands_energy(x: &[f32; 576], at: &[(usize, usize)]) -> Vec<f32> {
    at.iter().map(|(a, n)| x[*a..a + n].iter().map(|v| v * v).sum()).collect()
}
/// CRC-16 with the polynomial 0x8005, from the lowest bit.
fn crc16(mut c: u16, x: &[u8]) -> u16 {
    for b in x {
        c ^= *b as u16;
        for _ in 0..8 {
            c = if c & 1 == 1 { c >> 1 ^ 0xa001 } else { c >> 1 };
        }
    }
    c
}
#[cfg(test)]
mod tests {
    use super::tables::*;
    /// No code begins another, and the codes of every table are all that there can be: what is read is always one of them.
    #[test]
    fn codes_are_whole() {
        let whole = |codes: &[(u32, u8)], name: &str| {
            let text: Vec<String> = codes.iter().map(|(c, n)| format!("{c:0n$b}", n = *n as usize)).collect();
            for (i, a) in text.iter().enumerate() {
                assert!(text.iter().enumerate().all(|(j, b)| i == j || !b.starts_with(a.as_str())), "{name}: {a}");
            }
            let room: f64 = codes.iter().map(|(_, n)| 0.5f64.powi(*n as i32)).sum();
            assert_eq!(room, 1.0, "{name}");
        };
        for (i, (side, codes)) in PAIRS.iter().enumerate() {
            assert_eq!(codes.len(), side * side, "table {i}");
            if *side > 0 {
                whole(codes, &format!("table {i}"))
            }
        }
        whole(&QUADS_A, "quads A");
        whole(&QUADS_B, "quads B");
    }
    #[test]
    fn bands_are_whole_and_the_window_is_smooth() {
        for l in LONG {
            assert_eq!(l.iter().map(|x| *x as usize).sum::<usize>(), 576);
        }
        for s in SHORT {
            assert_eq!(s.iter().map(|x| *x as usize).sum::<usize>(), 192);
        }
        assert!(WINDOW.windows(3).all(|w| (w[2] - 2 * w[1] + w[0]).abs() < 100));
    }
}
