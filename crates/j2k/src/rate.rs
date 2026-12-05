//! Rate allocation over the whole picture (PCRD, after Taubman: truncation points on the convex hull of rate and distortion, one slope for all
//! code-blocks) and the packets that come of it (T.800 Annex B.10).
use crate::t1enc::{Coded, FRAC, Job, SIGN};
use crate::t2::{self, BitWriter, TagTree};
use rayon::prelude::*;

/// A way to cut a code-block that is on its hull.
#[derive(Clone, Copy, Debug, Default)]
pub struct Point {
    /// How much of the error a byte takes away, from the point before on.
    pub slope: f32,
    /// Its bytes, and where they begin in the block's.
    pub rate: u32,
    pub at: u32,
    /// Bytes of the cleanup segment (HT).
    pub cleanup: u32,
    pub passes: u8,
    /// Missing bit-planes.
    pub zero: u8,
}
/// A code-block, coded.
#[derive(Default)]
pub struct Block {
    data: Vec<u8>,
    /// Rates rising, slopes falling.
    hull: Vec<Point>,
    /// Everything (what a slope of 0 chooses: all passes, or HT's finest).
    full: Option<Point>,
    /// The coder stopped before the last bit-plane.
    pub cut: bool,
    mb: u8,
}
impl Block {
    /// A block of Part 1: cut behind any of its passes. `weight`: what a squared quantization step counts in the picture.
    pub fn of(c: Coded, weight: f32, mb: u8) -> Block {
        let point = |i: usize, rate: u32| Point { slope: 0.0, rate, at: 0, cleanup: 0, passes: i as u8 + 1, zero: c.zero };
        let mut gain = 0.0;
        let points = c.passes.iter().enumerate().map(|(i, p)| {
            gain += (p.gain * weight) as f64;
            (point(i, p.rate), gain)
        });
        let hull = hull(points);
        let full = c.passes.last().map(|p| point(c.passes.len() - 1, p.rate));
        Block { data: c.data, hull, full, cut: c.cut, mb }
    }
    /// HT: one cleanup pass at a bit-plane p. Without a limit of bytes a block is coded at its finest one; with one, at those that the allocation may want
    /// (`few`: the two next to the slope that the job says; else all from there up), and it chooses among them.
    pub fn ht(j: &Job, weight: f32, cut: bool, few: bool) -> Block {
        let Job { v, stride, w, h, mb, least, .. } = *j;
        let mut b = Block { mb, ..Block::default() };
        let or = (0..h).flat_map(|y| &v[y * stride..][..w]).fold(0, |a, x| a | x) & !SIGN;
        if or >> FRAC == 0 {
            return b;
        }
        let bits = 32 - (or >> FRAC).leading_zeros();
        // the bit-planes that are coded, the coarsest first
        let wanted: Vec<u32> = if !cut {
            vec![0]
        } else if least <= 0.0 {
            (0..bits).rev().collect()
        } else {
            let Some((fine, coarse)) = planes(j, bits, least) else {
                b.cut = true;
                return b;
            };
            b.cut = fine > 0;
            (fine..if few { (coarse + 1).min(bits) } else { bits }).rev().collect()
        };
        let mut q = vec![0i32; w * h];
        for (q, v) in q.chunks_exact_mut(w).zip(v.chunks(stride)) {
            for (q, x) in q.iter_mut().zip(v) {
                let i = ((x & !SIGN) >> FRAC) as i32;
                *q = if x & SIGN != 0 { -i } else { i };
            }
        }
        // the squared error of every bit-plane, in quantization steps
        let error = |p: u32| -> f64 {
            let (s, half) = (FRAC + p, (1i32 << (FRAC + p)) >> 1);
            let row = |y: usize| {
                v[y * stride..][..w].iter().fold(0f32, |a, x| {
                    let m = (x & !SIGN) as i32;
                    let k = m >> s;
                    let r = if k > 0 { (k << s) + half } else { 0 };
                    let d = (m - r) as f32;
                    a + d * d
                }) as f64
            };
            (0..h).map(row).sum::<f64>() / (1u64 << (2 * FRAC)) as f64
        };
        let empty = error(30 - FRAC);
        let mut pts: Vec<(Point, f64)> = vec![];
        for p in wanted {
            let e = pn_htj2k::encode(&q, w, w, h, mb, p as u8);
            if e.passes == 0 {
                continue;
            }
            let rate = e.data.len() as u32;
            let point = Point { slope: 0.0, rate, at: b.data.len() as u32, cleanup: e.cleanup as u32, passes: e.passes, zero: e.zero };
            // (everything is the finest bit-plane, whatever its size)
            b.full = Some(point);
            b.data.extend_from_slice(&e.data);
            pts.push((point, (empty - error(p)) * weight as f64));
        }
        pts.sort_by(|a, b| a.0.rate.cmp(&b.0.rate).then(b.1.total_cmp(&a.1)));
        b.hull = hull(pts.into_iter());
        b
    }
    /// The point that a slope chooses: the last whose slope is at least it; everything at 0.
    #[inline]
    fn chosen(&self, lambda: f32) -> Option<&Point> {
        if lambda <= 0.0 {
            return self.full.as_ref();
        }
        let n = self.hull.iter().take_while(|p| p.slope >= lambda).count();
        n.checked_sub(1).map(|k| &self.hull[k])
    }
}
/// HT: the finest and the coarsest bit-plane that the allocation may want of a block where a byte is worth about `least` of the error (None: nothing),
/// from how many of its coefficients have which size. (Each of size 2^m to 2^(m+1) that is left out is an error of 7/3 · 4^m in the mean, each that is coded one of
/// 4^p / 12; what a plane takes is what it costs to say which are coded, their signs, and their bits.)
fn planes(j: &Job, bits: u32, least: f32) -> Option<(u32, u32)> {
    let mut of = [0u32; 33];
    for row in j.v.chunks(j.stride).take(j.h) {
        for x in &row[..j.w] {
            of[(32 - ((x & !SIGN) >> FRAC).leading_zeros()) as usize] += 1;
        }
    }
    let all = (j.w * j.h) as f32;
    let left: f32 = (0..33).map(|m| of[m] as f32 * 4f32.powi(m as i32 - 1) * 7.0 / 3.0).sum();
    let (mut fine, mut coarse) = ((left, None), (left, None));
    let (mut n, mut above, mut missing) = (0.0f32, 0.0f32, left);
    for p in (0..bits).rev() {
        above += n;
        let here = of[p as usize + 1] as f32;
        n += here;
        missing -= here * 4f32.powi(p as i32) * 7.0 / 3.0;
        if n == 0.0 {
            continue;
        }
        let f = n / all;
        let which = if f < 1.0 { -all * (f * f.log2() + (1.0 - f) * (1.0 - f).log2()) } else { 0.0 };
        let bytes = (0.85 * which + 2.0 * n + above) / 8.0;
        let error = missing + n * 4f32.powi(p as i32) / 12.0;
        for (best, least) in [(&mut fine, least), (&mut coarse, 2.0 * least)] {
            let cost = error + least * bytes;
            if cost < best.0 {
                *best = (cost, Some(p));
            }
        }
    }
    fine.1.map(|p| (p, coarse.1.unwrap_or(p).max(p + 1)))
}
/// The points of the convex hull (what PCRD can choose), of points with rising rates and the error that each takes away in all.
fn hull(points: impl Iterator<Item = (Point, f64)>) -> Vec<Point> {
    let mut h: Vec<Point> = vec![];
    let mut gains: Vec<f64> = vec![];
    for (mut p, g) in points {
        if g <= gains.last().copied().unwrap_or(0.0) {
            continue;
        }
        loop {
            let (r0, g0) = h.last().map_or((0, 0.0), |l| (l.rate, gains[h.len() - 1]));
            p.slope = if p.rate > r0 { ((g - g0) / (p.rate - r0) as f64) as f32 } else { f32::INFINITY };
            match h.last() {
                Some(l) if p.slope >= l.slope => {
                    h.pop();
                    gains.pop();
                }
                _ => break,
            }
        }
        h.push(p);
        gains.push(g);
    }
    h
}

/// Slopes and bytes, in steps of a 32nd of an octave: enough to find where bytes run out, without sorting all of them.
const FINE: u32 = 18;
const STEPS: usize = (0x7f80_0000 >> FINE) + 1;
fn step_of(slope: f32) -> usize {
    (slope.max(0.0).to_bits() >> FINE) as usize
}
/// Slopes of every component at which a picture keeps to its bytes, about, from some of its blocks: each with its component, and for how many it
/// stands. 0: everything fits.
pub fn slopes(some: &[(&Block, usize, f64)], comps: usize, frame: Option<usize>, component: Option<usize>) -> Vec<f32> {
    let mut sum = vec![vec![0.0f64; STEPS]; comps];
    for (b, c, times) in some {
        let mut last = 0;
        for p in &b.hull {
            sum[*c][step_of(p.slope)] += (p.rate - last) as f64 * times;
            last = p.rate;
        }
    }
    for s in sum.iter_mut() {
        let mut n = 0.0;
        for v in s.iter_mut().rev() {
            n += *v;
            *v = n;
        }
    }
    steps(&sum, frame, component).into_iter().map(|i| f32::from_bits((i as u32) << FINE)).collect()
}
/// The highest step of every component at which the picture is over its bytes, where `bytes` says what a component takes from a step on (0: never);
/// one that is over its own has a step for itself, and the others what it leaves.
pub fn steps(bytes: &[Vec<f64>], frame: Option<usize>, component: Option<usize>) -> Vec<usize> {
    let n = bytes.len();
    let find = |of: &dyn Fn(usize) -> bool, most: f64| {
        (0..bytes[0].len()).rev().find(|i| (0..n).filter(|c| of(*c)).map(|c| bytes[c][*i]).sum::<f64>() > most).unwrap_or(0)
    };
    let (mut at, mut own) = (vec![0usize; n], vec![false; n]);
    // (a few of a hundred are headers)
    let mut left = frame.map_or(f64::MAX, |f| f as f64 * 0.97);
    for _ in 0..=n {
        let i = find(&|c| !own[c], left.max(1.0));
        (0..n).filter(|c| !own[*c]).for_each(|c| at[c] = i);
        let Some(limit) = component.map(|l| l as f64 * 0.98) else { break };
        let Some(c) = (0..n).find(|c| !own[*c] && bytes[*c][at[*c]] > limit) else { break };
        own[c] = true;
        at[c] = find(&|x| x == c, limit);
        left -= limit;
    }
    at
}

/// A packet's blocks: of every band how many across and down, and the first of them.
pub struct Pack {
    pub comp: usize,
    /// A tile-part begins with it.
    pub first: bool,
    pub lists: Vec<(u32, u32, u32)>,
}
/// A packet: its header (SOP and EPH with it), the bytes of its body, the slope it was made with.
pub struct Packet {
    head: Vec<u8>,
    body: usize,
    lambda: f32,
}
impl Packet {
    pub fn len(&self) -> usize {
        self.head.len() + self.body
    }
    pub fn write(&self, k: &Pack, blocks: &[Block], o: &mut Vec<u8>) {
        o.extend_from_slice(&self.head);
        for b in k.blocks(blocks) {
            if let Some(p) = b.chosen(self.lambda) {
                o.extend_from_slice(&b.data[p.at as usize..][..p.rate as usize]);
            }
        }
    }
}
impl Pack {
    fn blocks<'a>(&'a self, all: &'a [Block]) -> impl Iterator<Item = &'a Block> {
        self.lists.iter().flat_map(|l| &all[l.2 as usize..][..(l.0 * l.1) as usize])
    }
    /// The packet that a slope makes (B.10).
    fn packet(&self, all: &[Block], lambda: f32, sop: bool, eph: bool) -> Packet {
        let mut w = BitWriter::new();
        let mut body = 0;
        if self.blocks(all).any(|b| b.chosen(lambda).is_some()) {
            w.bit(1);
            for &(across, down, first) in &self.lists {
                let list = &all[first as usize..][..(across * down) as usize];
                let mut incl = TagTree::new(across, down);
                let mut zero = TagTree::new(across, down);
                for (n, b) in list.iter().enumerate() {
                    let ch = b.chosen(lambda);
                    incl.set(n, if ch.is_some() { 0 } else { 1 });
                    zero.set(n, ch.map_or(b.mb as i32, |k| k.zero as i32));
                }
                incl.finish();
                zero.finish();
                for (n, b) in list.iter().enumerate() {
                    incl.encode(&mut w, n, 1);
                    let Some(p) = b.chosen(lambda) else { continue };
                    zero.encode(&mut w, n, p.zero as i32 + 1);
                    t2::write_passes(&mut w, p.passes);
                    // segment lengths: one segment, or HT's cleanup and refinement
                    let two = [(1, p.cleanup), (p.passes as u32 - 1, p.rate - p.cleanup.min(p.rate))];
                    let one = [(p.passes as u32, p.rate)];
                    let segs: &[(u32, u32)] = if p.cleanup > 0 && p.passes > 1 { &two } else { &one };
                    let mut lblock = 3u32;
                    while segs.iter().any(|(n, len)| *len as u64 >= 1u64 << (lblock + t2::floor_log2(*n))) {
                        lblock += 1;
                    }
                    for _ in 3..lblock {
                        w.bit(1);
                    }
                    w.bit(0);
                    for (n, len) in segs {
                        w.bits(*len, lblock + t2::floor_log2(*n));
                    }
                    body += p.rate as usize;
                }
            }
        } else {
            w.bit(0);
        }
        let mut head = if sop { vec![0xff, 0x91, 0, 4, 0, 0] } else { vec![] };
        head.extend(w.finish());
        if eph {
            head.extend_from_slice(&[0xff, 0x92]);
        }
        Packet { head, body, lambda }
    }
}
/// The codestream does not fit, however much is cut: so many bytes.
#[derive(Debug)]
pub struct Over(pub usize);
/// What limits the bytes.
pub struct Rates<'a> {
    pub packs: &'a [&'a [Pack]],
    pub comps: usize,
    /// Bytes that are there whatever is cut.
    pub fixed: usize,
    /// Bytes of a component beside its packets, for every tile-part.
    pub part: usize,
    pub budget: Option<usize>,
    pub component: Option<usize>,
    pub sop: bool,
    pub eph: bool,
}
/// The packets of every tile, and the slope of every component.
pub struct Allocated {
    pub packets: Vec<Vec<Packet>>,
    pub lambda: Vec<f32>,
}
impl Rates<'_> {
    fn packets(&self, all: &[Vec<Block>], lambda: &[f32]) -> Vec<Vec<Packet>> {
        let of = |(packs, blocks): (&&[Pack], &Vec<Block>)| {
            packs.par_iter().with_min_len(4).map(|k| k.packet(blocks, lambda[k.comp], self.sop, self.eph)).collect()
        };
        self.packs.iter().zip(all).map(of).collect()
    }
    /// Bytes of the packets of every component, and of their bodies alone.
    fn sizes(&self, packets: &[Vec<Packet>]) -> Vec<(usize, usize)> {
        let mut per = vec![(0, 0); self.comps];
        for (packs, packets) in self.packs.iter().zip(packets) {
            for (k, p) in packs.iter().zip(packets) {
                per[k.comp].0 += p.len() + if k.first { self.part } else { 0 };
                per[k.comp].1 += p.body;
            }
        }
        per
    }
    /// The slope of some components at which the bodies of their packets have at most `bytes` bytes, and as many as can be.
    fn slope(&self, all: &[Vec<Block>], of: &[bool], bytes: usize) -> f32 {
        let each = |f: &mut dyn FnMut(f32, u32)| {
            for (packs, blocks) in self.packs.iter().zip(all) {
                for k in packs.iter().filter(|k| of[k.comp]) {
                    for b in k.blocks(blocks) {
                        let mut last = 0;
                        for p in &b.hull {
                            f(p.slope, p.rate - last);
                            last = p.rate;
                        }
                    }
                }
            }
        };
        let mut sum = vec![0usize; STEPS];
        each(&mut |s, n| sum[step_of(s)] += n as usize);
        let mut n = 0;
        let Some(i) = (0..sum.len()).rev().find(|i| {
            n += sum[*i];
            n > bytes
        }) else {
            return f32::MIN_POSITIVE;
        };
        // inside of the step: one after the other
        n -= sum[i];
        let mut here: Vec<(f32, u32)> = vec![];
        each(&mut |s, n| {
            if step_of(s) == i {
                here.push((s, n))
            }
        });
        here.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        let mut k = 0;
        let mut found = f32::from_bits((i as u32 + 1) << FINE);
        while k < here.len() {
            // (all of one slope are taken or none)
            let s = here[k].0;
            while k < here.len() && here[k].0 == s {
                n += here[k].1 as usize;
                k += 1;
            }
            if n > bytes {
                break;
            }
            found = s;
        }
        found
    }
    /// One slope for all components, then higher ones for those that are over their own bytes (and what they leave goes to the others).
    pub fn allocate(&self, all: &[Vec<Block>]) -> Result<Allocated, Over> {
        let mut lambda = vec![0.0f32; self.comps];
        let mut packets = self.packets(all, &lambda);
        let mut sizes = self.sizes(&packets);
        let total = |s: &[(usize, usize)]| {
            self.fixed + s.iter().map(|x| x.0).sum::<usize>() - if self.part > 0 { self.parts() * self.part } else { 0 }
        };
        let over =
            |s: &[(usize, usize)]| self.budget.is_some_and(|b| total(s) > b) || self.component.is_some_and(|b| s.iter().any(|x| x.0 > b));
        if !over(&sizes) {
            return Ok(Allocated { packets, lambda });
        }
        // components that keep to their own bytes
        let mut own = vec![false; self.comps];
        let frame = self.budget.unwrap_or(usize::MAX);
        loop {
            // the bytes of the frame, of those that have no limit of their own
            let free: Vec<bool> = own.iter().map(|x| !x).collect();
            if free.contains(&true) && (self.budget.is_some() && total(&sizes) != frame) {
                self.fit(all, &free, &mut lambda, &mut packets, &mut sizes, frame, &|s| total(s));
            }
            let Some(limit) = self.component else { break };
            let Some(c) = (0..self.comps).filter(|c| !own[*c]).max_by_key(|c| sizes[*c].0).filter(|c| sizes[*c].0 > limit) else { break };
            own[c] = true;
            let alone: Vec<bool> = (0..self.comps).map(|x| x == c).collect();
            self.fit(all, &alone, &mut lambda, &mut packets, &mut sizes, limit, &|s| s[c].0);
        }
        if over(&sizes) {
            return Err(Over(total(&sizes)));
        }
        Ok(Allocated { packets, lambda })
    }
    fn parts(&self) -> usize {
        self.packs.iter().flat_map(|p| p.iter()).filter(|k| k.first).count()
    }
    /// The slope of the components `of` with which `size` is at most `most` and as near to it as can be: the bytes of headers are known when the packets
    /// are made, and are taken off for the next try.
    #[allow(clippy::too_many_arguments)]
    fn fit(
        &self,
        all: &[Vec<Block>],
        of: &[bool],
        lambda: &mut [f32],
        packets: &mut Vec<Vec<Packet>>,
        sizes: &mut Vec<(usize, usize)>,
        most: usize,
        size: &dyn Fn(&[(usize, usize)]) -> usize,
    ) {
        let body = |s: &[(usize, usize)]| s.iter().zip(of).filter(|x| *x.1).map(|x| x.0.1).sum::<usize>();
        let mut set = |l: f32, packets: &mut Vec<Vec<Packet>>, sizes: &mut Vec<(usize, usize)>| {
            lambda.iter_mut().zip(of).filter(|x| *x.1).for_each(|x| *x.0 = l);
            *packets = self.packets(all, lambda);
            *sizes = self.sizes(packets);
        };
        // (what everything would take: everything coded, and all of it is sent)
        let mut bytes = (most + body(sizes)).saturating_sub(size(sizes));
        let (mut best, mut last): (Option<(usize, f32)>, f32) = (None, -1.0);
        let mut more = 8;
        for _ in 0..24 {
            let l = self.slope(all, of, bytes);
            if l == last {
                if best.is_some() {
                    break;
                }
                // (too few bytes less to leave anything out)
                bytes = bytes.saturating_sub(more);
                more *= 2;
                continue;
            }
            last = l;
            set(l, packets, sizes);
            let n = size(sizes);
            if n <= most {
                if best.is_none_or(|b| b.0 < n) {
                    best = Some((n, l));
                }
                if most - n <= most / 4096 {
                    return;
                }
                bytes += most - n;
            } else {
                // (a little more than what is over: where there was a way that fits, the next one is between)
                bytes = bytes.saturating_sub(n - most + (n - most) / 8 + if best.is_some() { 16 } else { 0 });
            }
        }
        match best {
            Some((n, l)) => {
                if size(sizes) != n {
                    set(l, packets, sizes);
                }
            }
            // nothing but headers
            None => set(f32::INFINITY, packets, sizes),
        }
    }
}
