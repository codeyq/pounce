//! Tier 2: tag trees, packet headers, the order of packets (T.800 Annex B).
use crate::header::{BYPASS, Global, HT, Poc, TERMALL};
use crate::tile::TileComp;
use crate::{Result, damaged};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

// ------------------------------------------------------------------ tag trees (B.10.2)
#[derive(Clone, Debug)]
pub struct TagTree {
    /// Node values (i32::MAX: not known yet) and the lowest value each is known to have, leaves first, then every level up.
    value: Vec<i32>,
    low: Vec<i32>,
    /// Width and height of every level, and where it begins.
    levels: Vec<(u32, u32, usize)>,
    /// For the encoder: whose value was said.
    known: Vec<bool>,
}
impl TagTree {
    pub fn new(w: u32, h: u32) -> TagTree {
        let mut levels = vec![];
        let (mut lw, mut lh, mut at) = (w.max(1), h.max(1), 0usize);
        loop {
            levels.push((lw, lh, at));
            at += (lw * lh) as usize;
            if lw == 1 && lh == 1 {
                break;
            }
            lw = lw.div_ceil(2);
            lh = lh.div_ceil(2);
        }
        TagTree { value: vec![i32::MAX; at], low: vec![0; at], levels, known: vec![] }
    }
    fn path(&self, leaf: usize) -> impl Iterator<Item = usize> + '_ {
        let w0 = self.levels[0].0 as usize;
        let (mut x, mut y) = (leaf % w0, leaf / w0);
        self.levels.iter().map(move |&(lw, _, at)| {
            let i = at + y * lw as usize + x;
            x /= 2;
            y /= 2;
            i
        })
    }
    /// Is the value of `leaf` below `threshold`? Reads what it needs.
    pub fn decode(&mut self, b: &mut Bits, leaf: usize, threshold: i32) -> Result<bool> {
        let mut nodes = [0usize; 32];
        let mut n = 0;
        for i in self.path(leaf) {
            nodes[n] = i;
            n += 1;
        }
        let mut low = 0;
        for k in (0..n).rev() {
            let i = nodes[k];
            if low > self.low[i] {
                self.low[i] = low;
            } else {
                low = self.low[i];
            }
            while low < threshold && low < self.value[i] {
                if b.bit()? != 0 {
                    self.value[i] = low;
                } else {
                    low += 1;
                }
            }
            self.low[i] = low;
        }
        Ok(self.value[nodes[0]] < threshold)
    }
    /// For the encoder: sets the value of a leaf; `finish` makes the nodes above the least of theirs.
    pub fn set(&mut self, leaf: usize, v: i32) {
        self.value[leaf] = v;
    }
    pub fn finish(&mut self) {
        for k in 1..self.levels.len() {
            let (lw, lh, at) = self.levels[k];
            let (cw, ch, cat) = self.levels[k - 1];
            for y in 0..lh {
                for x in 0..lw {
                    let mut m = i32::MAX;
                    for yy in 2 * y..(2 * y + 2).min(ch) {
                        for xx in 2 * x..(2 * x + 2).min(cw) {
                            m = m.min(self.value[cat + (yy * cw + xx) as usize]);
                        }
                    }
                    self.value[at + (y * lw + x) as usize] = m;
                }
            }
        }
        self.low.iter_mut().for_each(|l| *l = 0);
        self.known = vec![false; self.value.len()];
    }
    /// Writes what says whether the value of `leaf` is below `threshold` (B.10.2).
    pub fn encode(&mut self, w: &mut BitWriter, leaf: usize, threshold: i32) {
        let mut nodes = [0usize; 32];
        let mut n = 0;
        for i in self.path(leaf) {
            nodes[n] = i;
            n += 1;
        }
        if self.known.len() != self.value.len() {
            self.known = vec![false; self.value.len()];
        }
        let mut low = 0;
        for k in (0..n).rev() {
            let i = nodes[k];
            if low > self.low[i] {
                self.low[i] = low;
            } else {
                low = self.low[i];
            }
            while low < threshold {
                if low >= self.value[i] {
                    if !self.known[i] {
                        w.bit(1);
                        self.known[i] = true;
                    }
                    break;
                }
                w.bit(0);
                low += 1;
            }
            self.low[i] = low;
        }
    }
}

// ------------------------------------------------------------------ bits of packet headers (B.10.1)
pub struct Bits<'a> {
    d: &'a [u8],
    pub at: usize,
    buf: u32,
    ct: u32,
}
impl<'a> Bits<'a> {
    pub fn new(d: &'a [u8], at: usize) -> Self {
        Bits { d, at, buf: 0, ct: 0 }
    }
    #[inline]
    pub fn bit(&mut self) -> Result<u32> {
        if self.ct == 0 {
            let prev = self.buf;
            self.buf = *self.d.get(self.at).ok_or_else(|| damaged("a packet header reaches beyond its data"))? as u32;
            self.at += 1;
            self.ct = if prev == 0xff { 7 } else { 8 };
        }
        self.ct -= 1;
        Ok((self.buf >> self.ct) & 1)
    }
    pub fn bits(&mut self, n: u32) -> Result<u32> {
        let mut v = 0;
        for _ in 0..n {
            v = v << 1 | self.bit()?;
        }
        Ok(v)
    }
    /// To the end of the byte; a 0xFF is followed by the byte that holds its stuffed bit.
    pub fn align(&mut self) -> Result<()> {
        if self.buf == 0xff {
            self.d.get(self.at).ok_or_else(|| damaged("a packet header ends on 0xFF"))?;
            self.at += 1;
        }
        self.ct = 0;
        self.buf = 0;
        Ok(())
    }
}
pub struct BitWriter {
    pub out: Vec<u8>,
    buf: u32,
    ct: u32,
}
impl Default for BitWriter {
    fn default() -> Self {
        Self::new()
    }
}
impl BitWriter {
    pub fn new() -> Self {
        BitWriter { out: vec![], buf: 0, ct: 8 }
    }
    #[inline]
    pub fn bit(&mut self, b: u32) {
        self.ct -= 1;
        self.buf |= (b & 1) << self.ct;
        if self.ct == 0 {
            self.out.push(self.buf as u8);
            self.ct = if self.buf == 0xff { 7 } else { 8 };
            self.buf = 0;
        }
    }
    pub fn bits(&mut self, v: u32, n: u32) {
        for k in (0..n).rev() {
            self.bit(v >> k & 1);
        }
    }
    /// Pads the last byte; after 0xFF one more byte (B.10.1: a header never ends on 0xFF).
    pub fn finish(mut self) -> Vec<u8> {
        let full = if self.out.last() == Some(&0xff) { 7 } else { 8 };
        if self.ct != full {
            self.out.push(self.buf as u8);
        } else if self.out.last() == Some(&0xff) {
            self.out.push(0);
        }
        self.out
    }
}

/// Table B.4: the number of coding passes.
pub fn read_passes(b: &mut Bits) -> Result<u8> {
    if b.bit()? == 0 {
        return Ok(1);
    }
    if b.bit()? == 0 {
        return Ok(2);
    }
    let n = b.bits(2)?;
    if n < 3 {
        return Ok(3 + n as u8);
    }
    let n = b.bits(5)?;
    if n < 31 {
        return Ok(6 + n as u8);
    }
    Ok(37 + b.bits(7)? as u8)
}
pub fn write_passes(w: &mut BitWriter, n: u8) {
    match n {
        1 => w.bit(0),
        2 => w.bits(0b10, 2),
        3..=5 => w.bits(0b1100 | (n as u32 - 3), 4),
        6..=36 => w.bits(0b1111 << 5 | (n as u32 - 6), 9),
        _ => w.bits(0b1_1111_1111 << 7 | (n as u32 - 37), 16),
    }
}
pub fn floor_log2(n: u32) -> u32 {
    31 - n.max(1).leading_zeros()
}

// ------------------------------------------------------------------ state of code-blocks while packets are read
#[derive(Clone, Debug, Default)]
pub struct Block {
    pub included: bool,
    pub zero: u8,
    pub lblock: u8,
    /// Codeword segments: passes, bytes.
    pub segs: Vec<(u8, u32)>,
    /// The most passes the last segment may have.
    max: u8,
    pub data: Vec<u8>,
    /// Bytes that each segment gets from this packet (filled while the header is read, used for its body).
    new: Vec<u32>,
}
impl Block {
    pub fn passes(&self) -> u32 {
        self.segs.iter().map(|s| s.0 as u32).sum()
    }
}
pub struct PrecBand {
    pub incl: TagTree,
    pub zero: TagTree,
    pub blocks: Vec<Block>,
}
/// The precincts of a tile that packets say something of, by component, resolution and number. One that nothing is said of takes no memory: a precinct can
/// be a single sample (T.800 A.6.1), so there may be as many as the picture has.
pub type Precincts = BTreeMap<(u16, u8, u32), Vec<PrecBand>>;
/// The bands of precinct `p` of resolution `r`.
pub fn precinct(tc: &TileComp, r: u8, p: u32) -> Vec<PrecBand> {
    (0..tc.resolutions[r as usize].bands.len())
        .map(|b| {
            let pb = tc.precinct_band(r as usize, b, p);
            PrecBand { incl: TagTree::new(pb.w(), pb.h()), zero: TagTree::new(pb.w(), pb.h()), blocks: vec![Block::default(); pb.count()] }
        })
        .collect()
}
fn seg_max(style: u8, first: bool, prev: u8) -> u8 {
    if style & TERMALL != 0 {
        1
    } else if style & BYPASS != 0 {
        if first {
            10
        } else if prev == 1 || prev == 10 {
            2
        } else {
            1
        }
    } else {
        255
    }
}

/// Reads packet `p` of `tc`: its header from `hdr` (the tile's data, or packed headers), its body from `body`. Its precinct is made where the packet is not
/// empty. `inline`: the header lies in the body, which goes on where it ends.
pub fn read_packet(
    hdr: &mut Bits,
    body: &[u8],
    at: &mut usize,
    p: Packet,
    tc: &TileComp,
    precs: &mut Precincts,
    g: &Global,
    inline: bool,
) -> Result<()> {
    let (style, layer) = (tc.coding.style, p.layer);
    let ht = style & HT != 0;
    if hdr.bit()? == 0 {
        hdr.align()?;
        eph(hdr, g)?;
        if inline {
            *at = hdr.at;
        }
        return Ok(());
    }
    let prec = precs.entry((p.comp, p.res, p.prec)).or_insert_with(|| precinct(tc, p.res, p.prec));
    for pb in prec.iter_mut() {
        for k in 0..pb.blocks.len() {
            let blk = &mut pb.blocks[k];
            blk.new.clear();
            let inc = if !blk.included { pb.incl.decode(hdr, k, layer as i32 + 1)? } else { hdr.bit()? != 0 };
            if !inc {
                continue;
            }
            if !blk.included {
                let mut i = 1;
                while !pb.zero.decode(hdr, k, i)? {
                    i += 1;
                    if i > 74 {
                        return Err(damaged("a code-block misses more bit-planes than there are"));
                    }
                }
                blk.zero = (i - 1) as u8;
                blk.lblock = 3;
                blk.included = true;
            }
            let mut n = read_passes(hdr)? as u32;
            while hdr.bit()? == 1 {
                blk.lblock += 1;
                if blk.lblock > 32 {
                    return Err(damaged("lengths of more than 32 bits"));
                }
            }
            if blk.passes() + n > 255 {
                return Err(damaged("more than 255 coding passes"));
            }
            if ht {
                // T.814 B.3, B.4: the first contribution is 3·P0 placeholder passes and the cleanup pass in one segment (its length in
                // Lblock + ⌊log2(3·P0 + 1)⌋ bits), then the refinement passes in another; later passes go to the refinement segment
                while n > 0 {
                    let first = blk.segs.is_empty();
                    let m = if first { n - (n - 1) % 3 } else { n };
                    let bits = blk.lblock as u32 + floor_log2(m);
                    let len = hdr.bits(bits)?;
                    if first || blk.segs.len() == 1 {
                        blk.segs.push((m as u8, len));
                    } else {
                        let s = blk.segs.last_mut().expect("there is one");
                        s.0 += m as u8;
                        s.1 = s.1.saturating_add(len);
                    }
                    blk.new.push(len);
                    n -= m;
                }
                continue;
            }
            while n > 0 {
                let open = blk.segs.last().is_some_and(|s| s.0 < blk.max);
                if !open {
                    blk.max = seg_max(style, blk.segs.is_empty(), blk.max);
                    blk.segs.push((0, 0));
                }
                let s = blk.segs.last_mut().expect("there is one");
                let m = n.min((blk.max - s.0) as u32);
                let bits = blk.lblock as u32 + floor_log2(m);
                let len = hdr.bits(bits)?;
                s.0 += m as u8;
                s.1 = s.1.saturating_add(len);
                blk.new.push(len);
                n -= m;
            }
        }
    }
    hdr.align()?;
    eph(hdr, g)?;
    if inline {
        *at = hdr.at;
    }
    for pb in prec.iter_mut() {
        for blk in pb.blocks.iter_mut() {
            for &len in &blk.new {
                let end = *at + len as usize;
                let d = body.get(*at..end).ok_or_else(|| damaged("a packet's body reaches beyond the tile"))?;
                blk.data.extend_from_slice(d);
                *at = end;
            }
            blk.new.clear();
        }
    }
    Ok(())
}
fn eph(hdr: &mut Bits, g: &Global) -> Result<()> {
    // (said by the coding style; one that is missing is forgiven)
    if g.eph && hdr.d.get(hdr.at..hdr.at + 2) == Some(&[0xff, 0x92]) {
        hdr.at += 2;
    }
    Ok(())
}

// ------------------------------------------------------------------ the order of packets (B.12)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Packet {
    pub layer: u16,
    pub res: u8,
    pub comp: u16,
    pub prec: u32,
}
/// How many packets that were sent already a progression may name for each that it sends (and for each precinct of the tile): of those that encoders make,
/// far fewer. Without an end to it a list of progressions of some kilobytes would be gone through for hours.
const AGAIN: u64 = 256;
/// Every packet of a tile in the order of its progressions, one after the other; `f` says whether it goes on. Nothing is counted out before: layers (65,535)
/// times precincts (as many as samples) are more than any file has bytes.
pub fn each(tcs: &[TileComp], tile: [u32; 4], g: &Global, poc: &[Poc], f: &mut dyn FnMut(Packet) -> bool) {
    let nc = tcs.len() as u16;
    let maxr = tcs.iter().map(|t| t.resolutions.len()).max().unwrap_or(1) as u8;
    let all = [Poc { rs: 0, cs: 0, lye: g.layers, re: maxr, ce: nc, order: g.order }];
    let volumes = if poc.is_empty() { &all[..] } else { poc };
    let precs = |c: u16, r: u8| tcs[c as usize].resolutions.get(r as usize).map_or(0, |x| x.npx * x.npy);
    // the layers that each precinct has sent (one progression alone sends each once)
    let mut sent: Vec<Vec<Vec<u16>>> = match poc.is_empty() {
        true => vec![],
        false => tcs.iter().map(|t| t.resolutions.iter().map(|r| vec![0u16; (r.npx * r.npy) as usize]).collect()).collect(),
    };
    let mut left = AGAIN * (16 + tcs.iter().map(|t| t.resolutions.iter().map(|r| 1 + r.npx as u64 * r.npy as u64).sum::<u64>()).sum::<u64>());
    let mut emit = |l: u16, r: u8, c: u16, p: u32| -> bool {
        if let Some(s) = sent.get_mut(c as usize).map(|s| &mut s[r as usize][p as usize]) {
            if *s != l {
                left = left.saturating_sub(1);
                return left > 0;
            }
            *s += 1;
        }
        left += AGAIN;
        f(Packet { layer: l, res: r, comp: c, prec: p })
    };
    for v in volumes {
        let (lye, ce, re) = (v.lye.min(g.layers), v.ce.min(nc), v.re.min(maxr));
        // resolutions of components that have precincts (a tile may have no samples of some)
        let some: Vec<(u8, u16, u32)> = (v.rs..re).flat_map(|r| (v.cs..ce).map(move |c| (r, c))).map(|(r, c)| (r, c, precs(c, r))).filter(|x| x.2 > 0).collect();
        match v.order {
            0 | 1 => {
                // (layers of all resolutions, or of one after the other)
                for part in if v.order == 0 { vec![&some[..]] } else { some.chunk_by(|a, b| a.0 == b.0).collect() } {
                    for l in 0..if part.is_empty() { 0 } else { lye } {
                        for &(r, c, n) in part {
                            for p in 0..n {
                                if !emit(l, r, c, p) {
                                    return;
                                }
                            }
                        }
                    }
                }
            }
            o => {
                // where every precinct begins on the reference grid; the loops of B.12.1.3 to B.12.1.5 visit them in this order. Those of one resolution of a
                // component come in it by themselves: the next one of each is enough to find the next of all
                let key = |r: u8, c: u16, p: u32| {
                    let t = &tcs[c as usize];
                    let res = &t.resolutions[r as usize];
                    let s = t.coding.levels as u32 - r as u32;
                    let (gx, gy) = ((res.px0 + p % res.npx) as u64, (res.py0 + p / res.npx) as u64);
                    let x = ((gx << res.ppx << s) * t.comp.dx as u64).max(tile[0] as u64);
                    let y = ((gy << res.ppy << s) * t.comp.dy as u64).max(tile[1] as u64);
                    match o {
                        2 => (r as u64, y, x, c as u64),
                        3 => (y, x, c as u64, r as u64),
                        _ => (c as u64, y, x, r as u64),
                    }
                };
                let mut next: BinaryHeap<_> = some.iter().map(|&(r, c, n)| Reverse((key(r, c, 0), r, c, 0, n))).collect();
                while let Some(Reverse((_, r, c, p, n))) = next.pop() {
                    if p + 1 < n {
                        next.push(Reverse((key(r, c, p + 1), r, c, p + 1, n)));
                    }
                    for l in 0..lye {
                        if !emit(l, r, c, p) {
                            return;
                        }
                    }
                }
            }
        }
    }
}
