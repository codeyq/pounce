//! Uncompressed pictures (MOV v210, 2vuy, yuvs; AVI in the same, I420, YV12 and RGB), which the system has no decoder for: they are laid out as the
//! renderer takes them, every code as it is. Safe code: a picture that is shorter than its size says is an error. How samples lie: Apple, Technical Note
//! TN2162 "Uncompressed Y'CbCr Video in QuickTime Files" (v210: six samples in four words of 32 bits, lines of whole 128 bytes; 2vuy, yuvs); Microsoft,
//! BITMAPINFOHEADER and "Recommended 8-Bit YUV Formats" (RGB lines of whole words, from below unless the height is negative; 16 bits are 5, 5 and 5 of red, green
//! and blue, or lie as three masks say (BI_BITFIELDS); 1, 2, 4 and 8 bits are numbers in a palette, the highest bits of a byte first; I420, YV12, UYVY, YUY2).
//! QuickTime's 'yuv2' lies as yuvs does, with colours that are signed: grey is 0 (Apple, QuickTime File Format, "Video sample description", compression type
//! 'yuv2' Component Video; signed as FFmpeg writes and reads it, measured from outside, and as the bytes of the recordings of samples.ffmpeg.org's mov/yuv2.mov
//! and V-codecs/YUV2 lie: around 0 and 255). Planes of 4:2:2 (AVI 'P422'): Y, then Cb and Cr of half the width and every line, as FFmpeg reads that name.
use crate::*;
use std::sync::Arc;

/// How samples lie. What the container says is in an atom ("plain": these four bytes), else the entry of the codec says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    V210,
    Uyvy,
    Yuyv,
    /// As Yuyv, with signed colours (QuickTime 'yuv2').
    Yuv2,
    /// Planes of Y, then U and V (or V and U), a quarter of it each.
    Planes { v_first: bool },
    /// Planes of Y, then U and V of half the width and every line.
    Planes422,
    /// Blue, green, red (and something that is not looked at), lines from below or from above.
    Bgr { bytes: usize, below: bool },
    /// Words of two or four bytes, in which red, green and blue lie as masks say.
    Masks { bytes: usize, masks: [u32; 3], below: bool },
    /// Numbers of 1, 2, 4 or 8 bits in a palette (blue, green, red, something that is not looked at).
    Numbers { bits: usize, palette: Arc<[[u8; 4]; 256]>, below: bool },
    /// DNxUncompressed (SMPTE RDD 50) of this packing (`dnxuc`).
    DnxUc([u8; 4]),
}
impl Kind {
    /// What the atom says of it. (`kind` reads it.)
    pub fn atom(&self) -> (String, Vec<u8>) {
        let said: Vec<u8> = match self {
            Kind::Planes { v_first } => if *v_first { b"YV12" } else { b"I420" }.to_vec(),
            Kind::Planes422 => b"P422".to_vec(),
            Kind::Yuv2 => b"yuv2".to_vec(),
            Kind::Bgr { bytes, below } => match (bytes, below) { (3, true) => b"BGR3", (3, false) => b"bgr3", (_, true) => b"BGR4", _ => b"bgr4" }.to_vec(),
            Kind::Masks { bytes, masks, below } => [b"MASK".as_slice(), &[*bytes as u8, *below as u8], &masks.map(u32::to_le_bytes).concat()].concat(),
            Kind::Numbers { bits, palette, below } => [b"NUMB".as_slice(), &[*bits as u8, *below as u8], palette.as_flattened()].concat(),
            Kind::DnxUc(k) => k.to_vec(),
            _ => vec![],
        };
        (ATOM.to_string(), said)
    }
    /// RGB whose masks are such as can be read: each of one piece, of 8 bits at most, beside the others.
    pub fn masked(bytes: usize, masks: [u32; 3], below: bool) -> Option<Kind> {
        let whole = |m: u32| m != 0 && (m >> m.trailing_zeros()).wrapping_add(1).is_power_of_two() && m.count_ones() <= 8 && (bytes == 4 || m <= 0xffff);
        (masks.iter().all(|m| whole(*m)) && masks[0] & masks[1] | masks[1] & masks[2] | masks[0] & masks[2] == 0).then_some(Kind::Masks { bytes, masks, below })
    }
}
pub const ATOM: &str = "plain";
/// What lies in a track of this codec, of this sample description (`fourcc`), with these atoms.
pub fn kind(codec: &str, fourcc: &[u8; 4], atoms: &[(String, Vec<u8>)]) -> Option<Kind> {
    let said = atoms.iter().find(|a| a.0 == ATOM).map(|a| a.1.as_slice());
    Some(match (codec, said) {
        ("v210", _) => Kind::V210,
        // (its packing, of whatever kind: one that is not read is refused when the track is opened, `VTrack::open`)
        ("dnxuc", Some(k)) => Kind::DnxUc(k.get(..4)?.try_into().ok()?),
        ("uyvy", _) => Kind::Uyvy,
        ("yuyv", Some(b"yuv2")) => Kind::Yuv2,
        ("yuyv", _) if fourcc == b"yuv2" => Kind::Yuv2,
        ("yuyv", _) => Kind::Yuyv,
        ("raw_video", Some(b"P422")) => Kind::Planes422,
        ("raw_video", Some(b"I420")) => Kind::Planes { v_first: false },
        ("raw_video", Some(b"YV12")) => Kind::Planes { v_first: true },
        ("raw_video", Some(b"BGR3")) => Kind::Bgr { bytes: 3, below: true },
        ("raw_video", Some(b"bgr3")) => Kind::Bgr { bytes: 3, below: false },
        ("raw_video", Some(b"BGR4")) => Kind::Bgr { bytes: 4, below: true },
        ("raw_video", Some(b"bgr4")) => Kind::Bgr { bytes: 4, below: false },
        ("raw_video", Some([b'M', b'A', b'S', b'K', bytes @ (2 | 4), below, m @ ..])) => {
            let m: &[u8; 12] = m.try_into().ok()?;
            return Kind::masked(*bytes as usize, std::array::from_fn(|k| u32::from_le_bytes([m[k * 4], m[k * 4 + 1], m[k * 4 + 2], m[k * 4 + 3]])), *below != 0);
        }
        ("raw_video", Some([b'N', b'U', b'M', b'B', bits @ (1 | 2 | 4 | 8), below, p @ ..])) => {
            let mut palette = [[0; 4]; 256];
            palette.iter_mut().zip(p.as_chunks::<4>().0).for_each(|(o, c)| *o = *c);
            Kind::Numbers { bits: *bits as usize, palette: Arc::new(palette), below: *below != 0 }
        }
        _ => return None,
    })
}
impl Kind {
    /// Bytes of a line, at least.
    fn line(&self, w: usize) -> usize {
        match *self {
            Kind::V210 => w.div_ceil(48) * 128,
            Kind::Uyvy | Kind::Yuyv | Kind::Yuv2 => w.next_multiple_of(2) * 2,
            Kind::Planes { .. } | Kind::Planes422 => w,
            Kind::Bgr { bytes, .. } | Kind::Masks { bytes, .. } => (w * bytes).next_multiple_of(4),
            Kind::Numbers { bits, .. } => (w * bits).div_ceil(32) * 4,
            Kind::DnxUc(_) => w,
        }
    }
    pub fn format(&self) -> &'static [u8; 4] {
        match self {
            Kind::V210 => b"x422",
            Kind::Uyvy | Kind::Yuyv | Kind::Yuv2 | Kind::Planes422 => b"422v",
            Kind::Planes { .. } => b"420v",
            Kind::Bgr { .. } | Kind::Masks { .. } | Kind::Numbers { .. } => b"BGRA",
            Kind::DnxUc(k) => super::dnxuc::form(k).map_or(b"BGRA", |f| f.0),
        }
    }
    /// A picture of `w` by `h` from its bytes; `full`: codes of Y'CbCr of full range, as the file says (DNxUncompressed lays them out by it).
    pub fn picture(&self, d: &[u8], w: u32, h: u32, full: bool) -> Result<NewPixelBuffer> {
        // (a container says what it likes)
        ensure!((1..=1 << 16).contains(&w) && (1..=1 << 16).contains(&h), "a picture of {w} by {h}");
        if let Kind::DnxUc(_) = self {
            return super::dnxuc::picture(d, w, h, full);
        }
        let (wu, hu) = (w as usize, h as usize);
        let mut row = self.line(wu);
        let all = match self {
            Kind::Planes { .. } => wu * hu + 2 * (wu.div_ceil(2) * hu.div_ceil(2)),
            Kind::Planes422 => wu * hu + 2 * (wu.div_ceil(2) * hu),
            _ => {
                // lines may be longer than they have to, by what aligns them (less than 128 bytes: TN2162's lines of whole 128 bytes); a picture that has
                // more behind it ends there (AVI's auv2 of samples.ffmpeg.org has half a picture more in every chunk, its lines lie close, as FFmpeg reads them)
                if d.len() % hu == 0 && d.len() / hu > row && d.len() / hu < row + 128 {
                    row = d.len() / hu;
                }
                // ... and those that have another name than RGB end where the picture does
                let tight = match self {
                    Kind::Numbers { bits: 8, .. } => wu,
                    Kind::Masks { bytes, .. } => wu * bytes,
                    _ => row,
                };
                if d.len() == tight * hu {
                    row = tight;
                }
                // (the last word of v210 may be cut where the picture ends)
                row * hu
            }
        };
        ensure!(d.len() >= all, "{} bytes instead of {all}", d.len());
        let mut pb = PixelBuffer::new(w, h, pn_gpu::fourcc(self.format()))?;
        pb.map_write_all(|planes| match *self {
            Kind::DnxUc(_) => bail!("DNxUncompressed is read by its own"),
            Kind::Masks { bytes, masks, below } => {
                let [p] = planes else { bail!("the buffer has other planes") };
                // (the highest code is white, the others lie evenly)
                let of = masks.map(|m| (m.trailing_zeros(), m >> m.trailing_zeros()));
                for y in 0..hu {
                    let from = if below { hu - 1 - y } else { y } * row;
                    for (o, i) in p.0[y * p.1..][..wu * 4].as_chunks_mut::<4>().0.iter_mut().zip(d[from..from + wu * bytes].chunks_exact(bytes)) {
                        let v = i.iter().rev().fold(0u32, |v, b| v << 8 | *b as u32);
                        let [r, g, b] = of.map(|(shift, max)| (((v >> shift & max) * 255 + max / 2) / max) as u8);
                        *o = [b, g, r, 255];
                    }
                }
                Ok(())
            }
            Kind::Numbers { bits, ref palette, below } => {
                let [p] = planes else { bail!("the buffer has other planes") };
                for y in 0..hu {
                    let from = if below { hu - 1 - y } else { y } * row;
                    for (x, o) in p.0[y * p.1..][..wu * 4].as_chunks_mut::<4>().0.iter_mut().enumerate() {
                        let n = d[from + x * bits / 8] >> (8 - bits - x * bits % 8) & (0xff >> (8 - bits));
                        let [b, g, r, _] = palette[n as usize];
                        *o = [b, g, r, 255];
                    }
                }
                Ok(())
            }
            Kind::Bgr { bytes, below } => {
                let [p] = planes else { bail!("the buffer has other planes") };
                for y in 0..hu {
                    let from = if below { hu - 1 - y } else { y } * row;
                    for (o, i) in p.0[y * p.1..][..wu * 4].as_chunks_mut::<4>().0.iter_mut().zip(d[from..from + wu * bytes].chunks_exact(bytes)) {
                        *o = [i[0], i[1], i[2], 255];
                    }
                }
                Ok(())
            }
            Kind::Planes { v_first } => {
                let [luma, chroma] = planes else { bail!("the buffer has other planes") };
                let (cw, ch) = (wu.div_ceil(2), hu.div_ceil(2));
                for y in 0..hu {
                    luma.0[y * luma.1..][..wu].copy_from_slice(&d[y * wu..][..wu]);
                }
                let (a, b) = d[wu * hu..][..2 * cw * ch].split_at(cw * ch);
                let (u, v) = if v_first { (b, a) } else { (a, b) };
                for y in 0..ch {
                    for (x, o) in chroma.0[y * chroma.1..][..cw * 2].as_chunks_mut::<2>().0.iter_mut().enumerate() {
                        *o = [u[y * cw + x], v[y * cw + x]];
                    }
                }
                Ok(())
            }
            Kind::Planes422 => {
                let [luma, chroma] = planes else { bail!("the buffer has other planes") };
                let cw = wu.div_ceil(2);
                for y in 0..hu {
                    luma.0[y * luma.1..][..wu].copy_from_slice(&d[y * wu..][..wu]);
                }
                let (u, v) = d[wu * hu..][..2 * cw * hu].split_at(cw * hu);
                for y in 0..hu {
                    for (x, o) in chroma.0[y * chroma.1..][..cw * 2].as_chunks_mut::<2>().0.iter_mut().enumerate() {
                        *o = [u[y * cw + x], v[y * cw + x]];
                    }
                }
                Ok(())
            }
            Kind::Uyvy | Kind::Yuyv | Kind::Yuv2 => {
                let [luma, chroma] = planes else { bail!("the buffer has other planes") };
                // (signed colours: grey is 0)
                let sign = if *self == Kind::Yuv2 { 0x80 } else { 0 };
                for y in 0..hu {
                    let (l, c) = (&mut luma.0[y * luma.1..], &mut chroma.0[y * chroma.1..]);
                    for (x, p) in d[y * row..][..wu.next_multiple_of(2) * 2].as_chunks::<4>().0.iter().enumerate() {
                        let (y0, y1, u, v) = if *self == Kind::Uyvy { (p[1], p[3], p[0], p[2]) } else { (p[0], p[2], p[1] ^ sign, p[3] ^ sign) };
                        l[x * 2] = y0;
                        if x * 2 + 1 < wu {
                            l[x * 2 + 1] = y1;
                        }
                        c[x * 2] = u;
                        c[x * 2 + 1] = v;
                    }
                }
                Ok(())
            }
            Kind::V210 => {
                let [luma, chroma] = planes else { bail!("the buffer has other planes") };
                for y in 0..hu {
                    let (l, c) = (&mut luma.0[y * luma.1..][..wu * 2], &mut chroma.0[y * chroma.1..][..wu.div_ceil(2) * 4]);
                    let mut put = |x: usize, v: [u32; 6]| {
                        // Cb Y Cr Y Cb Y | Cr Y Cb Y Cr Y, as six of each half of a group
                        for (k, v) in v.into_iter().enumerate() {
                            let b = ((v as u16) << 6).to_le_bytes();
                            let i = x + k;
                            // even places of the stream are colours, odd ones luma
                            let (to, at) = if i % 2 == 0 { (&mut *c, i) } else { (&mut *l, i - 1) };
                            if let Some(o) = to.get_mut(at..at + 2) {
                                o.copy_from_slice(&b);
                            }
                        }
                    };
                    for (g, w) in d[y * row..][..row].as_chunks::<16>().0.iter().take(wu.div_ceil(6)).enumerate() {
                        let n: [u32; 4] = std::array::from_fn(|k| u32::from_le_bytes([w[k * 4], w[k * 4 + 1], w[k * 4 + 2], w[k * 4 + 3]]));
                        let s: [u32; 12] = std::array::from_fn(|k| n[k / 3] >> (k % 3 * 10) & 0x3ff);
                        put(g * 12, [s[0], s[1], s[2], s[3], s[4], s[5]]);
                        put(g * 12 + 6, [s[6], s[7], s[8], s[9], s[10], s[11]]);
                    }
                }
                Ok(())
            }
        })??;
        Ok(pb)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn kinds() -> Vec<Kind> {
        let numbers = |bits, below| Kind::Numbers { bits, palette: Arc::new(std::array::from_fn(|n| [n as u8, 255 - n as u8, n as u8 / 2, 0])), below };
        vec![
            Kind::V210,
            Kind::Uyvy,
            Kind::Yuyv,
            Kind::Yuv2,
            Kind::Planes { v_first: false },
            Kind::Planes { v_first: true },
            Kind::Planes422,
            Kind::Bgr { bytes: 3, below: true },
            Kind::Bgr { bytes: 4, below: false },
            Kind::Masks { bytes: 2, masks: [0x7c00, 0x3e0, 0x1f], below: true },
            Kind::Masks { bytes: 4, masks: [0xff, 0xff00, 0xff0000], below: false },
            numbers(8, true),
            numbers(4, false),
            numbers(2, true),
            numbers(1, true),
        ]
    }
    /// What the atom of a kind says is that kind.
    #[test]
    fn kinds_are_told_by_their_atoms() {
        for k in kinds() {
            let codec = match k {
                Kind::V210 => "v210",
                Kind::Uyvy => "uyvy",
                Kind::Yuyv | Kind::Yuv2 => "yuyv",
                _ => "raw_video",
            };
            assert_eq!(kind(codec, b"    ", &[k.atom()]), Some(k));
        }
        // masks that are none
        for (bytes, m) in [(2, [0xf800, 0x7e0, 0]), (2, [0xf800, 0xfe0, 0x1f]), (2, [0xa000, 0x7e0, 0x1f]), (4, [0x3ff0_0000, 0xffc00, 0x3ff]), (2, [0xff0000, 0x7e0, 0x1f]), (4, [u32::MAX; 3])] {
            assert_eq!(Kind::masked(bytes, m, true), None, "{m:x?}");
        }
    }
    /// Sizes that no picture has, and pictures that are shorter than their size says: an error before anything is allocated.
    #[test]
    fn sizes_that_lie() {
        for k in kinds() {
            for (w, h) in [(0, 0), (0, 8), (8, 0), (u32::MAX, u32::MAX), (u32::MAX, 1), (1 << 16, 1 << 16), (1 << 17, 2), (64, 1 << 16)] {
                assert!(k.picture(&[0; 4096], w, h, false).is_err(), "{k:?} {w}x{h}");
            }
            let all = match k {
                Kind::Planes { .. } => 50 * 6 * 3 / 2,
                Kind::Planes422 => 50 * 6 * 2,
                _ => k.line(50) * 6,
            };
            assert!(k.picture(&vec![0; all], 50, 6, false).is_ok(), "{k:?}");
            assert!((0..all).step_by(7).chain([all - 1]).all(|n| k.picture(&vec![0; n], 50, 6, false).is_err()), "{k:?}");
        }
    }
    /// What fills up the memory of a picture's lines is not looked at, and odd widths have their last sample.
    #[test]
    fn codes_are_kept() {
        let of = |k: Kind, d: &[u8], w: u32, h: u32| -> Vec<Vec<u8>> {
            let pb = k.picture(d, w, h, false).unwrap().freeze();
            (0..if k.format() == b"BGRA" { 1 } else { 2 }).map(|p| pb.map_read(p, |d, row| (0..h as usize).flat_map(|y| d[y * row..][..w as usize].to_vec()).collect()).unwrap()).collect()
        };
        // Cb Y Cr Y, three wide: lines that are four bytes longer
        let d: Vec<u8> = (0..24).collect();
        assert_eq!(of(Kind::Uyvy, &d, 4, 2)[0], [1, 3, 5, 7, 13, 15, 17, 19]);
        assert_eq!(of(Kind::Yuyv, &d, 4, 2)[1], [1, 3, 5, 7, 13, 15, 17, 19]);
        assert_eq!(of(Kind::Uyvy, &d[..16], 3, 2)[0], [1, 3, 5, 9, 11, 13]);
        // signed colours: 0 is grey
        assert_eq!(of(Kind::Yuv2, &[16, 0, 17, 0x7f, 18, 0x80, 19, 0xff], 4, 1), [vec![16, 17, 18, 19], vec![0x80, 0xff, 0, 0x7f]]);
        // planes of 4:2:2: Y, then Cb and Cr of every line
        assert_eq!(of(Kind::Planes422, &(0..16).collect::<Vec<u8>>(), 4, 2), [vec![0, 1, 2, 3, 4, 5, 6, 7], vec![8, 12, 9, 13, 10, 14, 11, 15]]);
        // red, green and blue of 5, 6 and 5 bits; the highest code is white
        let w: Vec<u8> = [0xf800u16, 0x07e0, 0x001f, 0xffff].iter().flat_map(|v| v.to_le_bytes()).collect();
        let m = Kind::masked(2, [0xf800, 0x7e0, 0x1f], false).unwrap();
        let bgra = |k: &Kind, d: &[u8], w: u32, h: u32| -> Vec<u8> { k.picture(d, w, h, false).unwrap().freeze().map_read(0, |d, row| (0..h as usize).flat_map(|y| d[y * row..][..w as usize * 4].to_vec()).collect()).unwrap() };
        assert_eq!(bgra(&m, &w, 4, 1), [0, 0, 255, 255, 0, 255, 0, 255, 255, 0, 0, 255, 255, 255, 255, 255]);
        // numbers of four bits and of one, the highest first, three of a line of four bytes
        let palette = Arc::new(std::array::from_fn(|n| [n as u8, (n as u8).wrapping_add(100), 200u8.wrapping_sub(n as u8), 9]));
        let n = Kind::Numbers { bits: 4, palette: Arc::clone(&palette), below: true };
        assert_eq!(bgra(&n, &[0x12, 0x30, 0, 0, 0x45, 0x60, 0, 0], 3, 2), [4, 104, 196, 255, 5, 105, 195, 255, 6, 106, 194, 255, 1, 101, 199, 255, 2, 102, 198, 255, 3, 103, 197, 255]);
        let n = Kind::Numbers { bits: 1, palette, below: false };
        assert_eq!(bgra(&n, &[0xa0, 0, 0, 0], 3, 1).chunks(4).map(|c| c[0]).collect::<Vec<_>>(), [1, 0, 1]);
        // the last line comes first
        assert_eq!(of(Kind::Bgr { bytes: 4, below: true }, &d[..16], 2, 2)[0], [8, 9, 0, 1]);
        assert_eq!(of(Kind::Bgr { bytes: 4, below: false }, &d[..16], 2, 2)[0], [0, 1, 8, 9]);
    }
}
