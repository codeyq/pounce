//! DPX (SMPTE 268M) reader and writer. Safe code: every access is bounds checked.
//! Reads 8, 10 (filled A/B), 12 (filled) and 16-bit RGB/RGBA/luma, either byte order, uncompressed. Writes 10-bit filled (method A) RGB big endian.
use crate::Image;
use pn_base::*;

struct View<'a> {
    d: &'a [u8],
    le: bool,
}
impl View<'_> {
    fn u8(&self, o: usize) -> u8 {
        self.d.get(o).copied().unwrap_or(0)
    }
    fn u16(&self, o: usize) -> u16 {
        let b = [self.u8(o), self.u8(o + 1)];
        if self.le { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) }
    }
    fn u32(&self, o: usize) -> u32 {
        let b = [self.u8(o), self.u8(o + 1), self.u8(o + 2), self.u8(o + 3)];
        if self.le { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) }
    }
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Info {
    pub w: u32,
    pub h: u32,
    pub bits: u8,
    pub components: u8,
    /// Frames per second, 0 = not stated.
    pub rate: f32,
    pub transfer: u8,
    pub colorimetry: u8,
    /// As eight digits; None = not stated.
    pub timecode: Option<u32>,
}
pub fn is_dpx(d: &[u8]) -> bool {
    d.starts_with(b"SDPX") || d.starts_with(b"XPDS")
}
pub fn info(d: &[u8]) -> Result<Info> {
    ensure!(is_dpx(d) && d.len() >= 820, "not a DPX file");
    let v = View { d, le: d.starts_with(b"XPDS") };
    let components = match v.u8(800) {
        1..=6 => 1,
        50 => 3,
        51 => 4,
        c => bail!("unsupported DPX image element (descriptor {c})"),
    };
    let rate = [1724, 1940].iter().map(|o| f32::from_bits(v.u32(*o))).find(|r| r.is_finite() && (1.0..=1000.0).contains(r)).unwrap_or(0.0);
    // (the television header is there when the picture begins behind it; all zero with no rate is an empty one)
    let tc = Some(v.u32(1920)).filter(|t| *t != u32::MAX && d.len() >= 1924 && v.u32(4) >= 1924 && (*t != 0 || rate > 0.0));
    let i = Info { w: v.u32(772), h: v.u32(776), bits: v.u8(803), components, rate, transfer: v.u8(801), colorimetry: v.u8(802), timecode: tc };
    ensure!((1..=65536).contains(&i.w) && (1..=65536).contains(&i.h), "DPX size {}x{} is out of range", i.w, i.h);
    ensure!(matches!(i.bits, 8 | 10 | 12 | 16), "unsupported DPX bit depth {} (8, 10, 12 and 16 are supported)", i.bits);
    Ok(i)
}
/// Registry id of the stated transfer characteristic.
pub fn color_space(i: &Info) -> &'static str {
    match i.transfer {
        2 => "linear-rec709",
        // printing density / logarithmic: no film space in the registry; code values are kept
        1 | 3 => "",
        11 | 12 => "aces2065-1",
        _ => "rec709",
    }
}
pub fn read(d: &[u8]) -> Result<Image> {
    let i = info(d)?;
    let v = View { d, le: d.starts_with(b"XPDS") };
    let (w, h, n) = (i.w as usize, i.h as usize, i.components as usize);
    ensure!(v.u16(806) == 0, "run-length encoded DPX is not supported");
    let packing = v.u16(804);
    let offset = match v.u32(808) {
        0 | u32::MAX => v.u32(4),
        o => o,
    } as usize;
    let padding = match v.u32(812) {
        u32::MAX => 0,
        p => p as usize,
    };
    ensure!(
        i.bits == 8 || i.bits == 16 || matches!(packing, 1 | 2),
        "packed {}-bit DPX is not supported (only filled to 32/16-bit words)",
        i.bits
    );
    let per_row = match i.bits {
        8 => (w * n).next_multiple_of(4),
        10 => (w * n).div_ceil(3) * 4,
        _ => (w * n * 2).next_multiple_of(4),
    } + padding;
    let need = offset.checked_add(per_row.checked_mul(h).context("DPX too large")?).context("DPX too large")?;
    // writers disagree about padding after the last row
    ensure!(d.len() + per_row >= need && offset >= 768, "DPX file is truncated ({} of {need} bytes)", d.len());
    let max = ((1u32 << i.bits) - 1) as f32;
    let mut px = vec![[0f32, 0., 0., 1.]; w * h];
    for (y, row) in px.chunks_mut(w).enumerate() {
        let base = offset + y * per_row;
        for (x, p) in row.iter_mut().enumerate() {
            for c in 0..n {
                let k = x * n + c;
                let code = match i.bits {
                    8 => v.u8(base + k) as u32,
                    16 => v.u16(base + k * 2) as u32,
                    12 => {
                        let s = v.u16(base + k * 2) as u32;
                        if packing == 1 { s >> 4 } else { s & 0xfff }
                    }
                    _ => {
                        let s = v.u32(base + k / 3 * 4);
                        let shift = if packing == 1 { 22 - 10 * (k % 3) } else { 20 - 10 * (k % 3) };
                        s >> shift & 0x3ff
                    }
                };
                p[c] = code as f32 / max;
            }
            if n == 1 {
                (p[1], p[2]) = (p[0], p[0])
            }
        }
    }
    // image orientation: 0 = left to right, top to bottom
    match v.u16(768) {
        2 => px.chunks_mut(w).for_each(|r| r.reverse()),
        1 => flip(&mut px, w),
        3 => {
            flip(&mut px, w);
            px.chunks_mut(w).for_each(|r| r.reverse())
        }
        _ => {}
    }
    Ok(Image { w: i.w, h: i.h, px, color_space: color_space(&i).into() })
}
fn flip(px: &mut [[f32; 4]], w: usize) {
    let h = px.len() / w;
    for y in 0..h / 2 {
        let (a, b) = px.split_at_mut((h - 1 - y) * w);
        a[y * w..(y + 1) * w].swap_with_slice(&mut b[..w])
    }
}
pub fn write10(img: &Image) -> Result<Vec<u8>> {
    let (w, h) = (img.w as usize, img.h as usize);
    ensure!(w > 0 && h > 0 && img.px.len() == w * h, "image is empty");
    let linear = pn_color::find_space(&img.color_space).is_some_and(|s| s.space.tf == pn_color::Transfer::Linear);
    const HEADER: usize = 2048;
    let total = HEADER + w * h * 4;
    let mut o = vec![0u8; HEADER];
    let mut put = |at: usize, b: &[u8]| o[at..at + b.len()].copy_from_slice(b);
    let und = u32::MAX.to_be_bytes();
    put(0, b"SDPX");
    put(4, &(HEADER as u32).to_be_bytes());
    put(8, b"V2.0");
    put(16, &(total as u32).to_be_bytes());
    put(20, &1u32.to_be_bytes());
    put(24, &1664u32.to_be_bytes());
    put(28, &384u32.to_be_bytes());
    put(160, b"Pounce");
    put(660, &und);
    put(768, &0u16.to_be_bytes());
    put(770, &1u16.to_be_bytes());
    put(772, &img.w.to_be_bytes());
    put(776, &img.h.to_be_bytes());
    // image element 0
    put(780, &0u32.to_be_bytes());
    put(784, &0u32.to_be_bytes());
    put(792, &1023u32.to_be_bytes());
    put(800, &[50, if linear { 2 } else { 6 }, if linear { 0 } else { 6 }, 10]);
    put(804, &1u16.to_be_bytes());
    put(806, &0u16.to_be_bytes());
    put(808, &(HEADER as u32).to_be_bytes());
    put(812, &0u32.to_be_bytes());
    put(816, &0u32.to_be_bytes());
    o.reserve(w * h * 4);
    let q = |v: f32| (v.clamp(0.0, 1.0) * 1023.0).round() as u32;
    for p in &img.px {
        o.extend((q(p[0]) << 22 | q(p[1]) << 12 | q(p[2]) << 2).to_be_bytes())
    }
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip_10() {
        let (w, h) = (37, 11);
        let px: Vec<[f32; 4]> = (0..w * h)
            .map(|i| [(i * 5 % 1024) as f32 / 1023., (i * 7 % 1024) as f32 / 1023., (i * 11 % 1024) as f32 / 1023., 1.])
            .collect();
        let img = Image { w: w as u32, h: h as u32, px, color_space: "rec709".into() };
        let d = write10(&img).unwrap();
        let r = read(&d).unwrap();
        assert_eq!((r.w, r.h, r.color_space.as_str()), (37, 11, "rec709"));
        for (a, b) in img.px.iter().zip(&r.px) {
            for c in 0..4 {
                assert!((a[c] - b[c]).abs() < 1e-6)
            }
        }
    }
    #[test]
    fn hostile_input() {
        let img = Image { w: 8, h: 8, px: vec![[0.5; 4]; 64], color_space: "rec709".into() };
        let d = write10(&img).unwrap();
        for n in 0..d.len() {
            let _ = read(&d[..n]);
        }
        for i in 0..2048 {
            for v in [0u8, 0xff, 0x80] {
                let mut e = d.clone();
                e[i] = v;
                let _ = read(&e);
            }
        }
        assert!(read(b"SDPX").is_err() && read(&[]).is_err());
    }
}
