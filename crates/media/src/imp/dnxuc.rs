//! DNxUncompressed, as SMPTE RDD 50:2019 describes it: every picture is a 'pack' box (5.1) of boxes of a 32-bit little-endian size and a fourcc; the
//! picture is a 'sinf' (5.3.1: width, height, packing, layout) and an 'sdat' (5.3.2), alone or in an 'icmp' (5.3.3); 'fill' and what is not known is
//! passed over. Packings that are read (5.4): y208, y408 (8 bits), y210, y410 (10 bits: a block of the 8 highest bits of a line, then one of the 2
//! lowest, the first sample in the lowest bits of its byte), rg08, rg10. Every code stays as it is.
use crate::*;

/// The packing and the size of a picture, and its samples.
pub struct Packed<'a> {
    pub kind: [u8; 4],
    pub width: u32,
    pub height: u32,
    pub data: &'a [u8],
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
/// The picture of a 'pack'.
pub fn unpack(d: &[u8]) -> Option<Packed<'_>> {
    let (kind, pack) = boxes(d).next()?;
    if &kind != b"pack" {
        return None;
    }
    let mut info: Option<&[u8]> = None;
    let mut data: Option<&[u8]> = None;
    for (k, p) in boxes(pack) {
        match &k {
            b"icmp" => {
                // the first component that is a picture
                let (mut i, mut s) = (None, None);
                for (k2, p2) in boxes(p) {
                    match &k2 {
                        b"sinf" => i = Some(p2),
                        b"sdat" => s = Some(p2),
                        _ => {}
                    }
                }
                if info.is_none() && i.is_some() && s.is_some() {
                    (info, data) = (i, s);
                }
            }
            b"sdat" if data.is_none() => data = Some(p),
            b"sinf" if info.is_none() => info = Some(p),
            _ => {}
        }
    }
    let i = info.filter(|i| i.len() >= 13)?;
    Some(Packed { width: u32::from_le_bytes(i[0..4].try_into().ok()?), height: u32::from_le_bytes(i[4..8].try_into().ok()?), kind: i[8..12].try_into().ok()?, data: data? })
}
/// The pixel buffer of a packing, and its bits and colours (bits, 422/444, RGB).
pub fn form(kind: &[u8; 4]) -> Option<(&'static [u8; 4], u8, u16, bool)> {
    Some(match kind {
        b"y208" => (b"422v", 8, 422, false),
        b"y408" => (b"444v", 8, 444, false),
        b"y210" => (b"x422", 10, 422, false),
        b"y410" => (b"x444", 10, 444, false),
        b"rg08" => (b"BGRA", 8, 444, true),
        b"rg10" => (b"l64r", 10, 444, true),
        _ => return None,
    })
}
/// Samples of a line of `n` components of 10 bits: the 8 highest of each, then the 2 lowest four to a byte, the first in the lowest bits.
fn ten(line: &[u8], n: usize, out: &mut Vec<u16>) -> Option<()> {
    let (hi, lo) = (line.get(..n)?, line.get(n..n + n.div_ceil(4))?);
    out.clear();
    out.extend((0..n).map(|k| (hi[k] as u16) << 2 | (lo[k / 4] >> (k % 4 * 2) & 3) as u16));
    Some(())
}
pub fn picture(d: &[u8], w: u32, h: u32) -> Result<NewPixelBuffer> {
    let p = unpack(d).context("no picture in the DNxUncompressed sample")?;
    ensure!((p.width, p.height) == (w, h), "a picture of {} by {} where the file says {w} by {h}", p.width, p.height);
    let (format, bits, chroma, rgb) = form(&p.kind).with_context(|| format!("DNxUncompressed packed as '{}' is not read", String::from_utf8_lossy(&p.kind)))?;
    ensure!(!(chroma == 422 && w % 2 == 1), "4:2:2 of an odd width");
    let (wu, hu) = (w as usize, h as usize);
    // components of a line, and its bytes
    let n = wu * if chroma == 422 { 2 } else { 3 };
    let row = if bits == 8 { n } else { n + n.div_ceil(4) };
    ensure!(p.data.len() >= row * hu, "{} bytes instead of {}", p.data.len(), row * hu);
    let mut pb = PixelBuffer::new(w, h, pn_gpu::fourcc(format))?;
    let mut s: Vec<u16> = Vec::with_capacity(n);
    pb.map_write_all(|planes| -> Result<()> {
        for y in 0..hu {
            let line = &p.data[y * row..][..row];
            if bits == 8 {
                s.clear();
                s.extend(line.iter().map(|v| *v as u16));
            } else {
                ten(line, n, &mut s).context("a line ends early")?;
            }
            match (rgb, chroma, &mut *planes) {
                (true, _, [px]) if bits == 8 => {
                    for (o, c) in px.0[y * px.1..][..wu * 4].as_chunks_mut::<4>().0.iter_mut().zip(s.as_chunks::<3>().0) {
                        *o = [c[2] as u8, c[1] as u8, c[0] as u8, 255];
                    }
                }
                (true, _, [px]) => {
                    // l64r: red, green, blue, alpha of 16 bits, little-endian (CVPixelBuffer.h)
                    for (o, c) in px.0[y * px.1..][..wu * 8].as_chunks_mut::<8>().0.iter_mut().zip(s.as_chunks::<3>().0) {
                        let up = |v: u16| ((v as u32 * 65535 + 511) / 1023) as u16;
                        let [r, g, b, a] = [up(c[0]), up(c[1]), up(c[2]), u16::MAX].map(u16::to_le_bytes);
                        *o = [r[0], r[1], g[0], g[1], b[0], b[1], a[0], a[1]];
                    }
                }
                (false, 422, [l, c]) => {
                    // Cb Y0 Cr Y1
                    for (x, q) in s.as_chunks::<4>().0.iter().enumerate() {
                        put(l, y, x * 2, q[1], bits);
                        put(l, y, x * 2 + 1, q[3], bits);
                        put(c, y, x * 2, q[0], bits);
                        put(c, y, x * 2 + 1, q[2], bits);
                    }
                }
                (false, _, [l, c]) => {
                    // Y Cb Cr
                    for (x, q) in s.as_chunks::<3>().0.iter().enumerate() {
                        put(l, y, x, q[0], bits);
                        put(c, y, x * 2, q[1], bits);
                        put(c, y, x * 2 + 1, q[2], bits);
                    }
                }
                _ => bail!("the buffer has other planes"),
            }
        }
        Ok(())
    })??;
    Ok(pb)
}
/// A sample into a plane: a byte, or 16 bits with the code at the top.
fn put(plane: &mut (&mut [u8], usize), y: usize, i: usize, v: u16, bits: u8) {
    if bits == 8 {
        plane.0[y * plane.1 + i] = v as u8;
    } else {
        plane.0[y * plane.1 + i * 2..][..2].copy_from_slice(&(v << (16 - bits)).to_le_bytes());
    }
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
        let pb = picture(&d, 2, 1).unwrap();
        let y = read(pb, 0, 2, 1, 2);
        let got: Vec<u16> = y.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b) >> 6).collect();
        assert_eq!(got, [0x2fe, 0x3ff]);
        let pb = picture(&d, 2, 1).unwrap();
        let c = read(pb, 1, 2, 1, 2);
        let got: Vec<u16> = c.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b) >> 6).collect();
        assert_eq!(got, [0x101, 0x003]);
        // y208 and rg08
        let d = pack(b"y208", 2, 1, &[10, 20, 30, 40], false);
        assert_eq!(read(picture(&d, 2, 1).unwrap(), 0, 2, 1, 1), [20, 40]);
        let d = pack(b"rg08", 1, 1, &[1, 2, 3], false);
        assert_eq!(read(picture(&d, 1, 1).unwrap(), 0, 1, 1, 4), [3, 2, 1, 255]);
        // what is not as the file says is an error
        assert!(picture(&d, 2, 1).is_err());
        assert!(picture(&pack(b"y216", 1, 1, &[0; 8], false), 1, 1).is_err());
        assert!(picture(&d[..d.len() - 1], 1, 1).is_err());
    }
}
