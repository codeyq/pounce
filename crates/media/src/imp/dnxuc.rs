//! DNxUncompressed, as SMPTE RDD 50:2019 describes it: every picture is a 'pack' box (5.1) of boxes of a 32-bit little-endian size and a fourcc; a
//! component is a 'sinf' (5.3.1: width, height, packing, layout) and an 'sdat' (5.3.2), in an 'icmp' (5.3.3, in any order) or, if it is the only one,
//! alone; 'fill' and what is not known is passed over. Packings that are read (5.4, Tables 1 and 2), every code as it is:
//! - y208, y408, rg08 (5.4.1, 5.4.2, 5.4.13): a byte a sample;
//! - y210, y410, rg10 (5.4.3, 5.4.4, 5.4.14): a block of the 8 highest bits of the samples of a line, then one of their 2 lowest, four to a byte, the
//!   first in the lowest bits (the figures of 5.4.4 and 5.4.14), the block filled to a whole byte;
//! - y212, y412, rg12 (5.4.5, 5.4.6, 5.4.15): the same with the 4 lowest bits, two to a byte, the first in the lowest four (the figure of 5.4.5:
//!   Y0 above Cb in the first byte);
//! - y216, y416, rg16, and the '10.6' and '12.4' of 4.21 and 4.22 (y2p6, y4p6, rgp6, y2p4, y4p4, rgp4) (5.4.7, 5.4.8, 5.4.16): 16 bits,
//!   little-endian; lines of 4:2:2 are filled to whole 8 bytes (5.4.7);
//! - RGB of S2.14 (rgS1: 4.9, 5.4.16), of half floats (' rgh', 5.4.17) and of floats (' rgf', 5.4.18), little-endian;
//! - alpha in a component of its own: ' a08', ' a16' (5.4.19, 5.4.20), of the size of the picture, row by row.
//!
//! Not read, and said so: Y'CbCr of S2.14 and of floats (no picture buffer that the renderer takes holds them as they are), planes of colours
//! (5.4.19 to 5.4.25), alpha of runs ('rl08', 'rl16', 5.4.26). RDD 50 has no packing of 4:2:0.
//!
//! The buffers: 8 bits of Y'CbCr in '422v' and '444v', 10 bits (and '10.6') in 'x422' and 'x444', 12 and 16 bits in 'sv22' and 'sv44', the code at
//! the top of 16 bits; with alpha 's4as', as `dnx_alpha` makes it (colours of 4:2:2 over every second sample, between them their mean). Of full range
//! (as the file says) in 'sv22', 'sv44' and 's4as' the largest code is the largest of 16 bits and the colours lie evenly around 32768, as the renderer
//! reads 16 bits of full range. RGB of 8 bits in 'BGRA', of more in 'l64r' (the largest code is the largest of 16 bits, as rg10 always was), of floats
//! in 'RGhA' and 'RGfA'. A packing that is not read is refused when the file is opened (`VTrack::open`, by what `pn_demux` says of the first picture).
use crate::*;

/// A component: its packing and size, and its samples.
pub struct Part<'a> {
    pub kind: [u8; 4],
    pub width: u32,
    pub height: u32,
    pub data: &'a [u8],
}
/// The picture of a pack, and its alpha.
pub struct Packed<'a> {
    pub picture: Part<'a>,
    pub alpha: Option<Part<'a>>,
}
/// Boxes one after another: (type, payload).
fn boxes(d: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    let mut at = 0usize;
    std::iter::from_fn(move || {
        let head = d.get(at..at + 8)?;
        let size = u32::from_le_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let kind: [u8; 4] = head[4..8].try_into().ok()?;
        if size < 8 || at + size > d.len() {
            return None;
        }
        let payload = &d[at + 8..at + size];
        at += size;
        Some((kind, payload))
    })
}
fn part<'a>(info: &'a [u8], data: &'a [u8]) -> Option<Part<'a>> {
    let i = info.get(..13)?;
    Some(Part { width: u32::from_le_bytes(i[0..4].try_into().ok()?), height: u32::from_le_bytes(i[4..8].try_into().ok()?), kind: i[8..12].try_into().ok()?, data })
}
/// Packings of alpha (RDD 50 Table 2).
pub fn is_alpha(kind: &[u8; 4]) -> bool {
    matches!(kind, b" a08" | b" a16" | b"rl08" | b"rl16")
}
/// Of what the container says of the first picture (the packing of its picture, then that of its alpha if it has one: `pn_demux` mxf), the packing that
/// is not read, if one is.
pub fn unread(said: &[u8]) -> Option<[u8; 4]> {
    let mut parts = said.as_chunks::<4>().0.iter();
    let picture = parts.next().copied().unwrap_or(*b"    ");
    if describe(&picture).is_none() {
        return Some(picture);
    }
    parts.find(|k| !matches!(*k, b" a08" | b" a16")).copied()
}
/// The picture of a 'pack': its first component that is not alpha, and the first that is.
pub fn unpack(d: &[u8]) -> Option<Packed<'_>> {
    let (kind, pack) = boxes(d).next()?;
    if &kind != b"pack" {
        return None;
    }
    let (mut parts, mut info, mut data) = (vec![], None, None);
    for (k, p) in boxes(pack) {
        match &k {
            b"icmp" => {
                let (mut i, mut s) = (None, None);
                for (k2, p2) in boxes(p) {
                    match &k2 {
                        b"sinf" => i = i.or(Some(p2)),
                        b"sdat" => s = s.or(Some(p2)),
                        _ => {}
                    }
                }
                parts.extend(i.zip(s).and_then(|(i, s)| part(i, s)));
            }
            b"sinf" => info = info.or(Some(p)),
            b"sdat" => data = data.or(Some(p)),
            _ => {}
        }
    }
    parts.extend(info.zip(data).and_then(|(i, s)| part(i, s)));
    let picture = parts.remove(parts.iter().position(|p| !is_alpha(&p.kind))?);
    let alpha = parts.into_iter().find(|p| is_alpha(&p.kind));
    Some(Packed { picture, alpha })
}
/// How the samples of a packing lie.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sample {
    /// Codes of 8, 10 or 12 bits: the 8 highest in a block, the lowest in another.
    Code(u8),
    /// 16 bits, little-endian, whose largest value is this (uint16: FFFFh; '10.6': FFC0h; '12.4': FFF0h; 4.21, 4.22).
    Word(u16),
    /// S2.14, little-endian (4.9).
    Fixed,
    Half,
    Float,
}
struct Form {
    buffer: &'static [u8; 4],
    sample: Sample,
    bits: u8,
    chroma: u16,
    rgb: bool,
}
fn describe(kind: &[u8; 4]) -> Option<Form> {
    use Sample::*;
    let (sample, chroma, rgb) = match kind {
        b"y208" => (Code(8), 422, false),
        b"y408" => (Code(8), 444, false),
        b"rg08" => (Code(8), 444, true),
        b"y210" => (Code(10), 422, false),
        b"y410" => (Code(10), 444, false),
        b"rg10" => (Code(10), 444, true),
        b"y212" => (Code(12), 422, false),
        b"y412" => (Code(12), 444, false),
        b"rg12" => (Code(12), 444, true),
        b"y216" => (Word(0xffff), 422, false),
        b"y416" => (Word(0xffff), 444, false),
        b"rg16" => (Word(0xffff), 444, true),
        b"y2p6" => (Word(0xffc0), 422, false),
        b"y4p6" => (Word(0xffc0), 444, false),
        b"rgp6" => (Word(0xffc0), 444, true),
        b"y2p4" => (Word(0xfff0), 422, false),
        b"y4p4" => (Word(0xfff0), 444, false),
        b"rgp4" => (Word(0xfff0), 444, true),
        b"rgS1" => (Fixed, 444, true),
        b" rgh" => (Half, 444, true),
        b" rgf" => (Float, 444, true),
        _ => return None,
    };
    let bits = match sample {
        Code(b) => b,
        Word(0xffc0) => 10,
        Word(0xfff0) => 12,
        Word(_) | Fixed | Half => 16,
        Float => 32,
    };
    let buffer: &[u8; 4] = match (rgb, sample, chroma) {
        (true, Code(8), _) => b"BGRA",
        (true, Code(_) | Word(_), _) => b"l64r",
        (true, Half, _) => b"RGhA",
        (true, _, _) => b"RGfA",
        (false, Code(8), 422) => b"422v",
        (false, Code(8), _) => b"444v",
        (false, Code(10) | Word(0xffc0), 422) => b"x422",
        (false, Code(10) | Word(0xffc0), _) => b"x444",
        (false, _, 422) => b"sv22",
        (false, _, _) => b"sv44",
    };
    Some(Form { buffer, sample, bits, chroma, rgb })
}
/// The pixel buffer of a packing (without alpha), and its bits and colours (bits, 422/444, RGB).
pub fn form(kind: &[u8; 4]) -> Option<(&'static [u8; 4], u8, u16, bool)> {
    describe(kind).map(|f| (f.buffer, f.bits, f.chroma, f.rgb))
}
/// Bytes of a line of `n` samples.
fn line_bytes(sample: Sample, n: usize, chroma: u16) -> usize {
    match sample {
        Sample::Code(8) => n,
        Sample::Code(10) => n + n.div_ceil(4),
        Sample::Code(_) => n + n.div_ceil(2),
        // (5.4.7: lines of 4:2:2 of 16 bits end on whole 8 bytes)
        Sample::Word(_) | Sample::Fixed if chroma == 422 => (n * 2).next_multiple_of(8),
        Sample::Word(_) | Sample::Fixed | Sample::Half => n * 2,
        Sample::Float => n * 4,
    }
}
/// The `n` samples of a line, as they are (the bits of floats).
fn samples(line: &[u8], n: usize, sample: Sample, out: &mut Vec<u32>) -> Option<()> {
    out.clear();
    match sample {
        Sample::Code(8) => out.extend(line.get(..n)?.iter().map(|v| *v as u32)),
        Sample::Code(bits) => {
            // the 8 highest bits of each, then the lowest, the first in the lowest bits of its byte
            let low = bits as usize - 8;
            let per = 8 / low;
            let (hi, lo) = (line.get(..n)?, line.get(n..n + n.div_ceil(per))?);
            let mask = (1u8 << low) - 1;
            out.extend((0..n).map(|k| (hi[k] as u32) << low | (lo[k / per] >> (k % per * low) & mask) as u32));
        }
        Sample::Word(_) | Sample::Fixed | Sample::Half => out.extend(line.get(..n * 2)?.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b) as u32)),
        Sample::Float => out.extend(line.get(..n * 4)?.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b))),
    }
    Some(())
}
/// The picture of a 'pack' of `w` by `h`; `full_range`: its codes of Y'CbCr are of full range (what the file says).
pub fn picture(d: &[u8], w: u32, h: u32, full_range: bool) -> Result<NewPixelBuffer> {
    let Packed { picture: p, alpha } = unpack(d).context("no picture in the DNxUncompressed sample")?;
    ensure!((p.width, p.height) == (w, h), "a picture of {} by {} where the file says {w} by {h}", p.width, p.height);
    let f = describe(&p.kind).with_context(|| format!("DNxUncompressed packed as '{}' is not read", String::from_utf8_lossy(&p.kind)))?;
    ensure!(!(f.chroma == 422 && w % 2 == 1), "4:2:2 of an odd width");
    let (wu, hu) = (w as usize, h as usize);
    // components of a line, and its bytes
    let n = wu * if f.chroma == 422 { 2 } else { 3 };
    let row = line_bytes(f.sample, n, f.chroma);
    ensure!(p.data.len() >= row * hu, "{} bytes instead of {}", p.data.len(), row * hu);
    // alpha: its samples and its largest one
    let alpha = match alpha {
        Some(a) => {
            let (plane, two) = (matches!(&a.kind, b" a08" | b" a16"), &a.kind == b" a16");
            ensure!(plane, "DNxUncompressed packed as '{}' is not read", String::from_utf8_lossy(&a.kind));
            ensure!((a.width, a.height) == (w, h), "a picture of {} by {} where the file says {w} by {h}", a.width, a.height);
            let arow = wu * if two { 2 } else { 1 };
            ensure!(a.data.len() >= arow * hu, "{} bytes instead of {}", a.data.len(), arow * hu);
            Some((a.data, two))
        }
        None => None,
    };
    let amax: u32 = if alpha.is_some_and(|a| a.1) { 65535 } else { 255 };
    let buffer: &[u8; 4] = match (f.rgb, alpha) {
        (false, Some(_)) => b"s4as",
        (true, Some((_, true))) if f.buffer == b"BGRA" => b"l64r",
        _ => f.buffer,
    };
    // a sample of Y'CbCr in 16 bits: the code at the top; one of RGB in 'l64r': the largest code is the largest of 16 bits
    let wide = |c: u32| -> u16 {
        match f.sample {
            Sample::Code(b) => (c << (16 - b)) as u16,
            _ => c as u16,
        }
    };
    // Y'CbCr of full range where the renderer takes the samples as codes of 16 bits ('sv22', 'sv44', 's4as': `yuv_matrix` of 16 bits): the largest code
    // is the largest of 16 bits, and the colours lie evenly around 32768 as they lie around their middle code. (Of video range the code at the top is exact
    // there; in buffers of 8 and 10 bits, which say their bits, it is exact of both ranges.) A line is laid out as of video range, then made so: of video
    // range nothing more is done.
    let most = match f.sample {
        Sample::Code(b) => ((1u32 << b) - 1) << (16 - b),
        Sample::Word(m) => m as u32,
        _ => 65535,
    };
    let stretch = full_range && !f.rgb && most < 65535 && matches!(buffer, b"sv22" | b"sv44" | b"s4as");
    let luma = |v: u16| -> u16 { (((v as u32).min(most) * 65535 + most / 2) / most) as u16 };
    let colour = |v: u16| -> u16 {
        let (d, m) = ((v as i64 - 32768) * 65535, most as i64);
        (32768 + (d + d.signum() * (m / 2)) / m).clamp(0, 65535) as u16
    };
    // (samples of colour of a line: of 4:2:2 in 'sv22' one pair for two, in 's4as' a pair for each)
    let colours = if buffer == b"sv22" { wu } else { wu * 2 };
    let full = |c: u32| -> u16 {
        let max = match f.sample {
            Sample::Code(b) => (1u32 << b) - 1,
            Sample::Word(m) => m as u32,
            _ => 65535,
        };
        ((c.min(max) * 65535 + max / 2) / max) as u16
    };
    let light = |c: u32| -> f32 {
        match f.sample {
            Sample::Fixed => c as u16 as i16 as f32 / 16384.0,
            Sample::Half => half::f16::from_bits(c as u16).to_f32(),
            _ => f32::from_bits(c),
        }
    };
    let mut pb = PixelBuffer::new(w, h, pn_gpu::fourcc(buffer))?;
    let (mut s, mut a): (Vec<u32>, Vec<u32>) = (Vec::with_capacity(n), Vec::with_capacity(wu));
    pb.map_write_all(|planes| -> Result<()> {
        for y in 0..hu {
            samples(&p.data[y * row..][..row], n, f.sample, &mut s).context("a line ends early")?;
            a.clear();
            match alpha {
                Some((d, false)) => a.extend(d[y * wu..][..wu].iter().map(|v| *v as u32)),
                Some((d, true)) => a.extend(d[y * wu * 2..][..wu * 2].as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b) as u32)),
                // (only RGB has a channel of alpha that is always there)
                None if f.rgb => a.resize(wu, amax),
                None => {}
            }
            match (f.rgb, buffer, &mut *planes) {
                (true, b"BGRA", [px]) => {
                    for ((o, c), al) in px.0[y * px.1..][..wu * 4].as_chunks_mut::<4>().0.iter_mut().zip(s.as_chunks::<3>().0).zip(&a) {
                        *o = [c[2] as u8, c[1] as u8, c[0] as u8, *al as u8];
                    }
                }
                (true, b"l64r", [px]) => {
                    // l64r: red, green, blue, alpha of 16 bits, little-endian (CVPixelBuffer.h)
                    for ((o, c), al) in px.0[y * px.1..][..wu * 8].as_chunks_mut::<8>().0.iter_mut().zip(s.as_chunks::<3>().0).zip(&a) {
                        let al = ((al * 65535 + amax / 2) / amax) as u16;
                        let [r, g, b, a] = [full(c[0]), full(c[1]), full(c[2]), al].map(u16::to_le_bytes);
                        *o = [r[0], r[1], g[0], g[1], b[0], b[1], a[0], a[1]];
                    }
                }
                (true, b"RGhA", [px]) => {
                    // half floats as they are; alpha as a half float of 0 to 1 (as `dnx_alpha::kept` does beside light)
                    for ((o, c), al) in px.0[y * px.1..][..wu * 8].as_chunks_mut::<8>().0.iter_mut().zip(s.as_chunks::<3>().0).zip(&a) {
                        let al = half::f16::from_f32(*al as f32 / amax as f32).to_bits();
                        let [r, g, b, a] = [c[0] as u16, c[1] as u16, c[2] as u16, al].map(u16::to_le_bytes);
                        *o = [r[0], r[1], g[0], g[1], b[0], b[1], a[0], a[1]];
                    }
                }
                (true, _, [px]) => {
                    // RGfA: floats as they are, S2.14 as the float it stands for
                    for ((o, c), al) in px.0[y * px.1..][..wu * 16].as_chunks_mut::<16>().0.iter_mut().zip(s.as_chunks::<3>().0).zip(&a) {
                        let v = [light(c[0]), light(c[1]), light(c[2]), *al as f32 / amax as f32];
                        for (k, x) in v.iter().enumerate() {
                            o[k * 4..k * 4 + 4].copy_from_slice(&x.to_le_bytes());
                        }
                    }
                }
                (false, b"s4as", [l, c, al]) => {
                    let put = |plane: &mut (&mut [u8], usize), i: usize, v: u16| plane.0[y * plane.1 + i * 2..][..2].copy_from_slice(&v.to_le_bytes());
                    if f.chroma == 422 {
                        // Cb Y0 Cr Y1; colours over every second sample, between them the mean (as `dnx_alpha`)
                        let q = s.as_chunks::<4>().0;
                        for x in 0..wu {
                            put(l, x, wide(q[x / 2][if x % 2 == 0 { 1 } else { 3 }]));
                            for part in 0..2 {
                                let at = |i: usize| wide(q[i.min(q.len() - 1)][part * 2]) as u32;
                                let v = if x % 2 == 0 { at(x / 2) } else { (at(x / 2) + at(x / 2 + 1) + 1) / 2 };
                                put(c, x * 2 + part, v as u16);
                            }
                        }
                    } else {
                        for (x, q) in s.as_chunks::<3>().0.iter().enumerate() {
                            put(l, x, wide(q[0]));
                            put(c, x * 2, wide(q[1]));
                            put(c, x * 2 + 1, wide(q[2]));
                        }
                    }
                    for (x, v) in a.iter().enumerate() {
                        put(al, x, ((v * 65535 + amax / 2) / amax) as u16);
                    }
                }
                (false, _, [l, c]) => {
                    let eight = f.sample == Sample::Code(8);
                    let put = |plane: &mut (&mut [u8], usize), i: usize, v: u32| {
                        if eight {
                            plane.0[y * plane.1 + i] = v as u8;
                        } else {
                            plane.0[y * plane.1 + i * 2..][..2].copy_from_slice(&wide(v).to_le_bytes());
                        }
                    };
                    if f.chroma == 422 {
                        // Cb Y0 Cr Y1
                        for (x, q) in s.as_chunks::<4>().0.iter().enumerate() {
                            put(l, x * 2, q[1]);
                            put(l, x * 2 + 1, q[3]);
                            put(c, x * 2, q[0]);
                            put(c, x * 2 + 1, q[2]);
                        }
                    } else {
                        // Y Cb Cr
                        for (x, q) in s.as_chunks::<3>().0.iter().enumerate() {
                            put(l, x, q[0]);
                            put(c, x * 2, q[1]);
                            put(c, x * 2 + 1, q[2]);
                        }
                    }
                }
                _ => bail!("the buffer has other planes"),
            }
            if let ([l, c, ..], true) = (&mut *planes, stretch) {
                for v in l.0[y * l.1..][..wu * 2].as_chunks_mut::<2>().0 {
                    *v = luma(u16::from_le_bytes(*v)).to_le_bytes()
                }
                for v in c.0[y * c.1..][..colours * 2].as_chunks_mut::<2>().0 {
                    *v = colour(u16::from_le_bytes(*v)).to_le_bytes()
                }
            }
        }
        Ok(())
    })??;
    Ok(pb)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn bx(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        [&(8 + payload.len() as u32).to_le_bytes()[..], kind, payload].concat()
    }
    /// A pack as RDD 50 lays it out, with fill and a component box.
    pub fn pack(kind: &[u8; 4], w: u32, h: u32, data: &[u8], in_icmp: bool) -> Vec<u8> {
        let info = bx(b"sinf", &[&w.to_le_bytes()[..], &h.to_le_bytes(), kind, &[0]].concat());
        let pair = [info, bx(b"sdat", data)].concat();
        let inner = if in_icmp { bx(b"icmp", &pair) } else { pair };
        bx(b"pack", &[bx(b"fill", &[0; 5]), inner].concat())
    }
    fn read(pb: NewPixelBuffer, plane: usize, w: usize, h: usize, bytes: usize) -> Vec<u8> {
        pb.freeze().map_read(plane, |d, row| (0..h).flat_map(|y| d[y * row..][..w * bytes].to_vec()).collect()).unwrap()
    }
    /// Every packing that is read gives back its codes: 10 bits from both blocks.
    #[test]
    fn codes_come_back() {
        // y210, 2 x 1: Cb Y0 Cr Y1 = 0x101, 0x2fe, 0x003, 0x3ff
        let codes = [0x101u16, 0x2fe, 0x003, 0x3ff];
        let hi: Vec<u8> = codes.iter().map(|c| (c >> 2) as u8).collect();
        let lo = [codes.iter().enumerate().fold(0u8, |a, (k, c)| a | ((c & 3) as u8) << (k * 2))];
        let d = pack(b"y210", 2, 1, &[hi, lo.to_vec()].concat(), true);
        let pb = picture(&d, 2, 1, false).unwrap();
        let y = read(pb, 0, 2, 1, 2);
        let got: Vec<u16> = y.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b) >> 6).collect();
        assert_eq!(got, [0x2fe, 0x3ff]);
        let pb = picture(&d, 2, 1, false).unwrap();
        let c = read(pb, 1, 2, 1, 2);
        let got: Vec<u16> = c.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b) >> 6).collect();
        assert_eq!(got, [0x101, 0x003]);
        // y208 and rg08
        let d = pack(b"y208", 2, 1, &[10, 20, 30, 40], false);
        assert_eq!(read(picture(&d, 2, 1, false).unwrap(), 0, 2, 1, 1), [20, 40]);
        let d = pack(b"rg08", 1, 1, &[1, 2, 3], false);
        assert_eq!(read(picture(&d, 1, 1, false).unwrap(), 0, 1, 1, 4), [3, 2, 1, 255]);
        // what is not as the file says is an error
        assert!(picture(&d, 2, 1, false).is_err());
        assert!(picture(&pack(b" y2h", 2, 1, &[0; 8], false), 2, 1, false).is_err());
        assert!(picture(&d[..d.len() - 1], 1, 1, false).is_err());
    }
}
