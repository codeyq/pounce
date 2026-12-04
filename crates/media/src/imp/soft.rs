//! AV1 and VP9 that this Mac's hardware does not decode, on the processor: dav1d and filmcraft-vp9, several pictures and the tiles of each at a time.
//! 8 bits stay 8, 10 stay 10 and 12 stay 12; what is cut to 4:2:0, 4:2:2 or 4:4:4 stays so, 4:4:0 becomes 4:4:4.
use super::{dav1d, vt};
use crate::{NewPixelBuffer, PixelBuffer};
use filmcraft_vp9 as vp9;
use pn_base::*;
use pn_demux::VideoDesc;
use std::collections::VecDeque;
use std::sync::Arc;

/// A stream that nothing of the system is to decode here. (Whether it decodes 4:2:2, 4:4:4 and 12 bits is asked of it.)
pub fn needed(codec: &str) -> bool {
    let Some(code) = fourcc(codec) else { return false };
    #[cfg(debug_assertions)]
    if crate::inject::no_hardware(codec) {
        return true;
    }
    vt::register_supplemental();
    !vt::hardware_supported(code)
}
fn fourcc(codec: &str) -> Option<u32> {
    match codec {
        "av1" => Some(pn_gpu::fourcc(b"av01")),
        "vp9" => Some(pn_gpu::fourcc(b"vp09")),
        _ => None,
    }
}
/// What the hardware of no Mac takes, or not of every one (an M4 makes nothing of AV1 of 16 x 16), so that the system is asked with a picture of it.
pub fn rare(d: &VideoDesc) -> bool {
    let (small, large) = (d.coded_w.min(d.coded_h), d.coded_w.max(d.coded_h));
    d.bit_depth > 10 || !matches!(d.chroma, 400 | 420) || small < 128 || large > 4096
}

/// How colours are cut.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Cut {
    Mono,
    C420,
    C422,
    C440,
    C444,
}
impl Cut {
    fn steps(self) -> (usize, usize) {
        match self {
            Cut::Mono | Cut::C420 => (2, 2),
            Cut::C422 => (2, 1),
            Cut::C440 => (1, 2),
            Cut::C444 => (1, 1),
        }
    }
}
#[derive(Clone)]
enum Of {
    Av1(dav1d::Picture),
    Vp9(Arc<vp9::Picture>),
}
/// A decoded picture, as the decoder has it.
#[derive(Clone)]
pub struct Picture {
    of: Of,
    pub width: u32,
    pub height: u32,
    pub bits: u8,
    pub cut: Cut,
    /// Green, blue and red instead of luma and colours.
    pub rgb: bool,
    pub full: bool,
    /// 0 left, 2 top left.
    pub siting: u8,
}
impl Picture {
    fn av1(p: dav1d::Picture) -> Picture {
        let a = p.about();
        let cut = match a.layout {
            0 => Cut::Mono,
            1 => Cut::C420,
            2 => Cut::C422,
            _ => Cut::C444,
        };
        // (matrix_coefficients 0 is the identity: Rec. ITU-T H.273)
        Picture { width: a.width, height: a.height, bits: a.bits as u8, cut, rgb: cut == Cut::C444 && a.matrix == 0, full: a.full != 0, siting: if a.siting == 2 { 2 } else { 0 }, of: Of::Av1(p) }
    }
    fn vp9(p: vp9::Picture) -> Picture {
        let cut = match (p.subsampling_x, p.subsampling_y) {
            (true, true) => Cut::C420,
            (true, false) => Cut::C422,
            (false, true) => Cut::C440,
            (false, false) => Cut::C444,
        };
        // (color_space 7 is sRGB: VP9 Bitstream and Decoding Process Specification 0.6, 7.2.2)
        let (rgb, full) = (p.color.color_space == 7 && cut == Cut::C444, p.color.full_range);
        Picture { width: p.width, height: p.height, bits: p.bit_depth as u8, cut, rgb, full, siting: 0, of: Of::Vp9(Arc::new(p)) }
    }
    pub fn bytes(&self) -> usize {
        let (sx, sy) = self.cut.steps();
        let one = self.width as usize * self.height as usize * self.deep();
        one + 2 * one / (sx * sy)
    }
    /// Bytes of a sample.
    fn deep(&self) -> usize {
        1 + (self.bits > 8) as usize
    }
    /// A line of a plane, as many samples as the picture has (an odd size has one more sample of colours).
    fn line(&self, plane: usize, y: usize) -> &[u8] {
        let (sx, sy) = if plane == 0 { (1, 1) } else { self.cut.steps() };
        let (w, h) = ((self.width as usize).div_ceil(sx) * self.deep(), (self.height as usize).div_ceil(sy));
        let y = y.min(h - 1);
        match &self.of {
            Of::Av1(p) => p.line(plane, y, w),
            Of::Vp9(p) => {
                let stride = if plane == 0 { p.y_stride } else { p.uv_stride } * self.deep();
                let d: &[u8] = match [&p.y, &p.u, &p.v][plane] {
                    vp9::Plane::U8(v) => v,
                    vp9::Plane::U16(v) => bytemuck::cast_slice(v),
                };
                &d[y * stride..][..w]
            }
        }
    }
    /// Every sample of it, plane after plane, two bytes each where it has more than 8 bits: as other decoders write it.
    #[cfg(test)]
    pub fn raw(&self) -> Vec<u8> {
        let mut o = vec![];
        for i in 0..if self.cut == Cut::Mono { 1 } else { 3 } {
            let sy = if i == 0 { 1 } else { self.cut.steps().1 };
            for y in 0..(self.height as usize).div_ceil(sy) {
                o.extend_from_slice(self.line(i, y));
            }
        }
        o
    }
    /// The picture as the renderer takes it. An odd size has a line or a column more, which is not shown.
    pub fn write(&self, threads: usize) -> Result<PixelBuffer> {
        let (w, h) = (self.width as usize, self.height as usize);
        if self.rgb {
            return self.write_rgb(threads);
        }
        let code: &[u8; 4] = match (self.bits, self.cut) {
            (8, Cut::Mono | Cut::C420) => b"420v",
            (8, Cut::C422) => b"422v",
            (8, _) => b"444v",
            (_, Cut::Mono | Cut::C420) => b"x420",
            (_, Cut::C422) => b"x422",
            _ => b"x444",
        };
        let (sx, sy) = match self.cut {
            Cut::C440 => (1, 1),
            c => c.steps(),
        };
        let mut pb = PixelBuffer::new(w.next_multiple_of(sx) as u32, h.next_multiple_of(sy) as u32, pn_gpu::fourcc(code))?;
        let (full_w, shift) = (w.next_multiple_of(sx), 16 - self.bits as u32);
        pb.map_write_all(|planes| {
            let [luma, colours] = planes else { bail!("the buffer has other planes") };
            each_line(luma.0, luma.1, h.next_multiple_of(sy), threads, |y, out| {
                let from = self.line(0, y);
                if self.bits == 8 {
                    copy_line(from, out, full_w);
                } else {
                    shift_line(bytemuck::cast_slice(from), out, full_w, shift);
                }
            });
            let rows = h.div_ceil(sy);
            each_line(colours.0, colours.1, rows, threads, |y, out| match (self.bits, self.cut) {
                (8, Cut::Mono) => out[..full_w].fill(128),
                (_, Cut::Mono) => out[..full_w * 2].as_chunks_mut::<2>().0.fill(0x8000u16.to_le_bytes()),
                (8, Cut::C440) => {
                    // (each line of colours lies between two of luma)
                    let near = |p| (self.line(p, y / 2), self.line(p, if y % 2 == 0 { (y / 2).saturating_sub(1) } else { y / 2 + 1 }));
                    let ((u, u2), (v, v2)) = (near(1), near(2));
                    let of = |a: u8, b: u8| ((a as u16 * 3 + b as u16 + 2) >> 2) as u8;
                    for (x, o) in out[..w * 2].as_chunks_mut::<2>().0.iter_mut().enumerate() {
                        *o = [of(u[x], u2[x]), of(v[x], v2[x])];
                    }
                }
                (_, Cut::C440) => {
                    let near = |p| -> (&[u16], &[u16]) {
                        let l = self.line(p, if y % 2 == 0 { (y / 2).saturating_sub(1) } else { y / 2 + 1 });
                        (bytemuck::cast_slice(self.line(p, y / 2)), bytemuck::cast_slice(l))
                    };
                    let ((u, u2), (v, v2)) = (near(1), near(2));
                    let of = |a: u16, b: u16| ((((a as u32 * 3 + b as u32) << shift) + 2) >> 2) as u16;
                    for (x, o) in out[..w * 4].as_chunks_mut::<4>().0.iter_mut().enumerate() {
                        let ([a, b], [c, d]) = (of(u[x], u2[x]).to_le_bytes(), of(v[x], v2[x]).to_le_bytes());
                        *o = [a, b, c, d];
                    }
                }
                (8, _) => {
                    let (u, v) = (self.line(1, y), self.line(2, y));
                    for ((o, u), v) in out.as_chunks_mut::<2>().0.iter_mut().zip(u).zip(v) {
                        *o = [*u, *v];
                    }
                }
                _ => {
                    let (u, v): (&[u16], &[u16]) = (bytemuck::cast_slice(self.line(1, y)), bytemuck::cast_slice(self.line(2, y)));
                    for ((o, u), v) in out.as_chunks_mut::<4>().0.iter_mut().zip(u).zip(v) {
                        let ([a, b], [c, d]) = ((u << shift).to_le_bytes(), (v << shift).to_le_bytes());
                        *o = [a, b, c, d];
                    }
                }
            });
            Ok(())
        })??;
        Ok(pb.freeze())
    }
    /// Green, blue and red. What the stream calls black and white is 0 and 1; beyond them, where it leaves room, stays as it is.
    fn write_rgb(&self, threads: usize) -> Result<PixelBuffer> {
        let (w, h, max) = (self.width as usize, self.height as usize, (1u32 << self.bits) - 1);
        let at = |line: &[u8], x: usize| if self.bits == 8 { line[x] as usize } else { u16::from_le_bytes([line[x * 2], line[x * 2 + 1]]) as usize & max as usize };
        let fill = |pb: &mut NewPixelBuffer, px: usize, f: &(dyn Fn(&mut [u8], [usize; 3]) + Sync)| {
            pb.map_write(0, |d, row| {
                each_line(d, row, h, threads, |y, out| {
                    let [g, b, r] = [0, 1, 2].map(|p| self.line(p, y));
                    for (x, o) in out[..w * px].chunks_exact_mut(px).enumerate() {
                        f(o, [at(r, x), at(g, x), at(b, x)]);
                    }
                })
            })
        };
        if self.full && self.bits == 8 {
            let mut pb = PixelBuffer::new(w as u32, h as u32, pn_gpu::fourcc(b"BGRA"))?;
            fill(&mut pb, 4, &|o, [r, g, b]| o.copy_from_slice(&[b as u8, g as u8, r as u8, 255]))?;
            return Ok(pb.freeze());
        }
        let step = (1u32 << (self.bits - 8)) as f32;
        let table: Vec<u16> = (0..=max)
            .map(|c| if self.full { ((c * 65535 + max / 2) / max) as u16 } else { half::f16::from_f32((c as f32 - 16.0 * step) / (219.0 * step)).to_bits() })
            .collect();
        let one = if self.full { u16::MAX } else { half::f16::ONE.to_bits() };
        let mut pb = PixelBuffer::new(w as u32, h as u32, pn_gpu::fourcc(if self.full { b"l64r" } else { b"RGhA" }))?;
        fill(&mut pb, 8, &|o, c| {
            for (o, v) in o.as_chunks_mut::<2>().0.iter_mut().zip([table[c[0]], table[c[1]], table[c[2]], one]) {
                *o = v.to_le_bytes();
            }
        })?;
        Ok(pb.freeze())
    }
}
fn copy_line(from: &[u8], out: &mut [u8], w: usize) {
    out[..from.len()].copy_from_slice(from);
    if w > from.len() {
        out[from.len()] = from[from.len() - 1];
    }
}
fn shift_line(from: &[u16], out: &mut [u8], w: usize, shift: u32) {
    for (o, v) in out.as_chunks_mut::<2>().0.iter_mut().zip(from) {
        *o = (v << shift).to_le_bytes();
    }
    if w > from.len() {
        out[from.len() * 2..][..2].copy_from_slice(&(from[from.len() - 1] << shift).to_le_bytes());
    }
}
/// Every line of a plane, large pictures by several threads.
fn each_line(d: &mut [u8], stride: usize, rows: usize, threads: usize, f: impl Fn(usize, &mut [u8]) + Sync) {
    if rows * stride < 1 << 20 || threads < 2 {
        return d.chunks_mut(stride).take(rows).enumerate().for_each(|(y, l)| f(y, l));
    }
    let (part, all) = (rows.div_ceil(threads), (rows * stride).min(d.len()));
    std::thread::scope(|s| {
        for (k, part_of) in d[..all].chunks_mut(part * stride).enumerate() {
            let f = &f;
            s.spawn(move || part_of.chunks_mut(stride).enumerate().for_each(|(y, l)| f(k * part + y, l)));
        }
    });
}

enum Dec {
    Av1(dav1d::Decoder),
    Vp9(Box<vp9::Decoder>),
}
/// A place in a stream from which it is gone on. Samples go in as they lie in the file; pictures come out in that order, each with the number of its sample.
pub struct Stream {
    d: Dec,
    /// Samples whose pictures have not come yet.
    under_way: VecDeque<u32>,
    out: VecDeque<(u32, Picture)>,
    /// The last sample that has no picture, or a wrong one.
    pub lost: Option<u32>,
    /// Pixels that a picture may have.
    most: u64,
    one: usize,
    /// VP9: samples that show several pictures, and how many of them are still to come. The last one is seen.
    several: VecDeque<(u32, u32)>,
}
/// So many pixels a picture may have, whatever the container says of their size: streams change theirs, and some containers know the smallest one. Damage has no
/// more of them, so that it takes no more memory than a picture of 8K.
const ROOM: u64 = 8192 * 4352;
impl Stream {
    /// `codec`: "av1" or "vp9"; the size is the container's.
    pub fn new(codec: &str, (w, h): (u32, u32), threads: usize) -> Result<Stream> {
        let most = (w as u64 * h as u64).clamp(ROOM, 1 << 28);
        let d = match codec {
            "av1" => Dec::Av1(dav1d::Decoder::new(threads as u32, most as u32).context("no decoder for AV1")?),
            "vp9" => Dec::Vp9(Box::new(vp9::Decoder::with_threads(threads))),
            c => bail!("{c} is not decoded in software"),
        };
        Ok(Stream { d, under_way: VecDeque::new(), out: VecDeque::new(), lost: None, most, one: 0, several: VecDeque::new() })
    }
    /// Pictures that are under way at a time when it runs.
    pub fn ahead(&self) -> u32 {
        match &self.d {
            Dec::Av1(d) => d.delay(),
            Dec::Vp9(d) => (d.threads() as u32 / 2).clamp(1, 6),
        }
    }
    /// Pictures that are under way can be had at any time. dav1d's can at the end alone: one that is drained and then gone on with stands still for ever before long
    /// (1.5.2 and 1.5.4, `dtest` in , since it waits for the wrong one of its places.
    pub fn drains(&self) -> bool {
        matches!(self.d, Dec::Vp9(_))
    }
    /// What it takes in memory: references, and what is under way.
    pub fn bytes(&self) -> usize {
        self.one * (8 + self.under_way.len())
    }
    pub fn has_under_way(&self, sample: u32) -> bool {
        self.under_way.contains(&sample)
    }
    /// The next sample. Err: nothing of it makes sense.
    pub fn feed(&mut self, sample: u32, data: &[u8]) -> Result<()> {
        self.under_way.push_back(sample);
        let mut wrong = None;
        match &mut self.d {
            Dec::Av1(d) => {
                let mut said = d.send(data, sample as i64);
                let mut got = vec![];
                // (one that is full gives a picture first; asked once a sample, it keeps what is under way)
                for _ in 0..256 {
                    match d.picture() {
                        Ok(p) => got.extend(p),
                        Err(()) => wrong = Some("a picture is lost"),
                    }
                    if said != dav1d::Said::Full {
                        break;
                    }
                    said = d.push();
                }
                if said != dav1d::Said::Taken {
                    wrong = Some("a sample makes no sense");
                }
                got.into_iter().for_each(|p| self.came_av1(p));
            }
            Dec::Vp9(d) => {
                if vp9_pixels(data).is_some_and(|n| n > self.most) {
                    wrong = Some("a picture far larger than the others");
                } else {
                    let shown = vp9_shown(data);
                    if shown > 1 {
                        self.several.push_back((sample, shown));
                    }
                    match d.decode(data, sample as i64) {
                        Ok(v) => v.into_iter().for_each(|p| self.came(p.pts as u32, Picture::vp9(p))),
                        Err(e) => {
                            logd!("media", "VP9: {e}");
                            wrong = Some("a sample makes no sense")
                        }
                    }
                }
            }
        }
        if let Some(e) = wrong {
            // (of the samples that are under way it is the last one or one before; which, the pictures say that come)
            if matches!(self.d, Dec::Vp9(_)) {
                self.under_way.retain(|s| *s != sample);
                self.lost = self.lost.max(Some(sample));
            }
            bail!("{e}");
        }
        Ok(())
    }
    fn came_av1(&mut self, p: dav1d::Picture) {
        let at = p.about().tag as u32;
        self.came(at, Picture::av1(p));
    }
    /// A sample's picture came: those before it that have none will not get one.
    fn came(&mut self, at: u32, p: Picture) {
        while self.several.front().is_some_and(|s| s.0 < at) {
            self.several.pop_front();
        }
        if let Some(s) = self.several.front_mut().filter(|s| s.0 == at && s.1 > 1) {
            s.1 -= 1;
            return;
        }
        while let Some(s) = self.under_way.front().copied().filter(|s| *s <= at) {
            self.under_way.pop_front();
            if s < at {
                self.lost = self.lost.max(Some(s));
            }
        }
        self.one = p.bytes();
        self.out.push_back((at, p));
    }
    /// Nothing more goes in (for AV1, ever): the next picture of what is under way. False: nothing is.
    pub fn drain(&mut self) -> bool {
        if self.under_way.is_empty() {
            return false;
        }
        match &mut self.d {
            Dec::Av1(d) => {
                // (errors of pictures that do not come stand between those that do)
                for _ in 0..self.under_way.len() + 8 {
                    match d.picture() {
                        Ok(Some(p)) => {
                            self.came_av1(p);
                            return true;
                        }
                        Ok(None) => break,
                        Err(()) => {}
                    }
                }
            }
            Dec::Vp9(d) => {
                for p in d.flush() {
                    self.came(p.pts as u32, Picture::vp9(p));
                }
                if !self.out.is_empty() {
                    return true;
                }
            }
        }
        self.lost = self.lost.max(self.under_way.back().copied());
        self.under_way.clear();
        false
    }
    /// The pictures that came.
    pub fn came_out(&mut self) -> impl Iterator<Item = (u32, Picture)> + '_ {
        self.out.drain(..)
    }
}
/// How many pictures a sample shows: VP9 Bitstream and Decoding Process Specification 0.6, Annex B (the sizes of the pictures of a superframe stand at its end,
/// between two bytes that say how many there are) and 6.2 (show_existing_frame, show_frame).
fn vp9_shown(d: &[u8]) -> u32 {
    let shows = |f: &[u8]| {
        let (Some(b), next) = (f.first(), f.get(1).copied().unwrap_or(0)) else { return 0 };
        // (profile 3 has a bit more before them)
        let bits = if b >> 4 & 3 == 3 { (*b as u16) << 9 | (next as u16) << 1 } else { (*b as u16) << 8 | next as u16 };
        (bits >> 11 & 1 == 1 || bits >> 9 & 1 == 1) as u32
    };
    let Some(last) = d.last().filter(|b| **b & 0xe0 == 0xc0) else { return shows(d) };
    let (n, size) = ((last & 7) as usize + 1, (last >> 3 & 3) as usize + 1);
    let len = 2 + n * size;
    if d.len() < len || d[d.len() - len] != *last {
        return shows(d);
    }
    let sizes = d[d.len() - len + 1..d.len() - 1].chunks(size).map(|c| c.iter().rev().fold(0usize, |v, b| v << 8 | *b as usize));
    let mut at = 0usize;
    let mut shown = 0;
    for s in sizes {
        shown += d.get(at..(at + s).min(d.len())).map_or(0, shows);
        at = at.saturating_add(s).min(d.len());
    }
    shown
}
/// How many pixels the first picture of a sample says that it has, where it says it: VP9 Bitstream and Decoding Process Specification 0.6, 6.2 (uncompressed_header)
/// and Annex B (a superframe begins with its first picture).
fn vp9_pixels(d: &[u8]) -> Option<u64> {
    let mut at = 0usize;
    let mut f = |n: usize| {
        let mut v = 0u64;
        for _ in 0..n {
            v = v << 1 | (*d.get(at / 8)? >> (7 - at % 8) & 1) as u64;
            at += 1;
        }
        Some(v)
    };
    if f(2)? != 2 {
        return None;
    }
    let profile = f(1)? | f(1)? << 1;
    if profile == 3 {
        f(1)?;
    }
    // show_existing_frame
    if f(1)? == 1 {
        return None;
    }
    let (inter, shown, resilient) = (f(1)? == 1, f(1)? == 1, f(1)? == 1);
    let colours = |f: &mut dyn FnMut(usize) -> Option<u64>| {
        if profile >= 2 {
            f(1)?;
        }
        if f(3)? == 7 {
            f((profile & 1) as usize)?;
        } else {
            f(1 + if profile & 1 == 1 { 3 } else { 0 })?;
        }
        Some(())
    };
    if !inter {
        f(24)?;
        colours(&mut f)?;
    } else {
        let intra = !shown && f(1)? == 1;
        if !resilient {
            f(2)?;
        }
        if intra {
            f(24)?;
            if profile > 0 {
                colours(&mut f)?;
            }
            f(8)?;
        } else {
            f(8 + 3 * 4)?;
            for _ in 0..3 {
                // found_ref: as large as a picture that is there
                if f(1)? == 1 {
                    return None;
                }
            }
        }
    }
    Some((f(16)? + 1) * (f(16)? + 1))
}
#[cfg(test)]
mod tests;
