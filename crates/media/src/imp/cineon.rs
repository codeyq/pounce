//! Cineon reader and writer: 10 bits of film log, three codes a word. The places of the header are those of Kodak, "Cineon Image File Format" (version 4.5):
//! the generic header from 0 on (the channels from 196 on, 28 bytes each; the data format from 680 on), origination from 712 on, film from 1024 on. Safe
//! code: every access is bounds checked.
use super::ways::Way;
use crate::Image;
use pn_base::*;

const MAGIC: [u8; 4] = [0x80, 0x2a, 0x5f, 0xd7];
/// The one space that these files hold.
pub const SPACE: &str = "cineon";
struct View<'a> {
    d: &'a [u8],
    le: bool,
}
impl View<'_> {
    fn u8(&self, o: usize) -> u8 {
        self.d.get(o).copied().unwrap_or(0)
    }
    fn u32(&self, o: usize) -> u32 {
        let b = [self.u8(o), self.u8(o + 1), self.u8(o + 2), self.u8(o + 3)];
        if self.le { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) }
    }
    fn text(&self, o: usize, n: usize) -> String {
        let t = self.d.get(o..o + n).unwrap_or(&[]);
        let t = &t[..t.iter().position(|b| *b == 0).unwrap_or(t.len())];
        if t.iter().all(|b| (32..127).contains(b)) { String::from_utf8_lossy(t).trim().to_string() } else { String::new() }
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub w: u32,
    pub h: u32,
    pub channels: usize,
    /// Frames per second, 0 = not stated.
    pub rate: f32,
    pub date: String,
    pub device: String,
    pub slate: String,
    at: usize,
    row: usize,
    /// In which way its lines run; `w` is how long one is, `h` how many there are.
    pub way: Way,
}
pub fn is_cineon(d: &[u8]) -> bool {
    d.starts_with(&MAGIC) || d.starts_with(&[0xd7, 0x5f, 0x2a, 0x80])
}
pub fn info(d: &[u8]) -> Result<Info> {
    ensure!(is_cineon(d) && d.len() >= 712, "not a Cineon file");
    let v = View { d, le: !d.starts_with(&MAGIC) };
    let channels = v.u8(193) as usize;
    ensure!(matches!(channels, 1 | 3), "Cineon files of {channels} channels are not supported");
    let (w, h) = (v.u32(200), v.u32(204));
    ensure!((1..=65536).contains(&w) && (1..=65536).contains(&h), "Cineon size {w}x{h} is out of range");
    for c in 0..channels {
        let o = 196 + c * 28;
        ensure!((v.u8(o + 2), v.u32(o + 4), v.u32(o + 8)) == (10, w, h), "Cineon files whose channels are not all of 10 bits and one size are not supported");
    }
    // one pixel after the other, three codes of 10 bits in a word, from its highest bit on
    ensure!(v.u8(680) == 0 && v.u8(681) == 5, "Cineon files of this packing are not supported");
    let padding = match v.u32(684) {
        u32::MAX => 0,
        p => p as usize,
    };
    let row = (w as usize * channels).div_ceil(3).checked_mul(4).and_then(|n| n.checked_add(padding)).context("Cineon file too large")?;
    let film = d.len() >= 1308 && v.u32(12) >= 1024;
    let rate = f32::from_bits(v.u32(1072));
    let day = (v.text(132, 12), v.text(144, 12));
    Ok(Info {
        w,
        h,
        channels,
        rate: if film && rate.is_finite() && (1.0..=1000.0).contains(&rate) { rate } else { 0.0 },
        date: format!("{} {}", day.0, day.1).trim().to_string(),
        device: v.text(832, 64),
        slate: if film { v.text(1108, 200) } else { String::new() },
        at: v.u32(4) as usize,
        row,
        way: Way::cineon(v.u8(192)),
    })
}
pub fn read(d: &[u8]) -> Result<Image> {
    let i = info(d)?;
    let (w, h, n) = (i.w as usize, i.h as usize, i.channels);
    let need = i.row.checked_mul(h).and_then(|b| b.checked_add(i.at)).context("Cineon file too large")?;
    ensure!(d.len() + i.row >= need && i.at >= 712, "Cineon file is truncated ({} of {need} bytes)", d.len());
    let le = !d.starts_with(&MAGIC);
    let mut px = vec![[0f32, 0., 0., 1.]; w * h];
    let mut codes: Vec<f32> = Vec::with_capacity(w * n + 3);
    for (y, row) in px.chunks_mut(w).enumerate() {
        codes.clear();
        let at = i.at + y * i.row;
        for b in d.get(at.min(d.len())..(at + i.row).min(d.len())).unwrap_or(&[]).as_chunks::<4>().0 {
            let word = if le { u32::from_le_bytes(*b) } else { u32::from_be_bytes(*b) };
            codes.extend([22, 12, 2].map(|s| (word >> s & 0x3ff) as f32 / 1023.0));
        }
        codes.resize(w * n, 0.0);
        for (p, c) in row.iter_mut().zip(codes.chunks_exact(n)) {
            (0..3).for_each(|k| p[k] = c[k.min(n - 1)]);
        }
    }
    Ok(i.way.turn(Image { w: i.w, h: i.h, px, color_space: SPACE.into() }))
}
/// A picture of film log: these files say no other curve, so that a picture of another one is refused.
pub fn write(img: &Image) -> Result<Vec<u8>> {
    let (w, h) = (img.w as usize, img.h as usize);
    ensure!(w > 0 && h > 0 && img.px.len() == w * h, "image is empty");
    ensure!(img.color_space == SPACE, "Cineon files hold film log: choose the color space cineon for them, or DPX, which says its space");
    const HEADER: usize = 2048;
    let mut o = vec![0u8; HEADER];
    let mut put = |at: usize, b: &[u8]| o[at..at + b.len()].copy_from_slice(b);
    let und = u32::MAX.to_be_bytes();
    put(0, &MAGIC);
    for (at, v) in [(4, HEADER as u32), (8, 1024), (12, 1024), (16, 0), (20, (HEADER + w * h * 4) as u32)] {
        put(at, &v.to_be_bytes());
    }
    put(24, b"V4.5");
    put(192, &[0, 3]);
    for c in 0..3usize {
        let at = 196 + c * 28;
        put(at, &[0, c as u8 + 1, 10, 0]);
        put(at + 4, &img.w.to_be_bytes());
        put(at + 8, &img.h.to_be_bytes());
        // codes and the densities they mean
        for (k, v) in [0.0f32, 0.0, 1023.0, 2.046].into_iter().enumerate() {
            put(at + 12 + k * 4, &v.to_be_bytes());
        }
    }
    // white, red, green and blue of Rec.709
    for (k, v) in [0.3127f32, 0.329, 0.64, 0.33, 0.30, 0.60, 0.15, 0.06].into_iter().enumerate() {
        put(420 + k * 4, &v.to_be_bytes());
    }
    put(680, &[0, 5, 0, 0]);
    put(712, &und);
    put(716, &und);
    put(832, b"Pounce");
    for at in [928, 932, 936, 1028, 1032, 1068, 1072] {
        put(at, &und);
    }
    put(1024, &[0xff; 3]);
    o.reserve(w * h * 4);
    let q = |v: f32| (v.clamp(0.0, 1.0) * 1023.0).round() as u32;
    for p in &img.px {
        o.extend((q(p[0]) << 22 | q(p[1]) << 12 | q(p[2]) << 2).to_be_bytes())
    }
    Ok(o)
}
/// Where the rate of the frames lies.
pub const RATE: usize = 1072;
#[cfg(test)]
mod tests {
    use super::*;
    fn picture(w: u32, h: u32) -> Image {
        let px = (0..w * h).map(|i| [i * 3 % 1024, (i * 3 + 1) % 1024, (i * 3 + 2) % 1024].map(|c| c as f32 / 1023.0)).map(|c| [c[0], c[1], c[2], 1.0]).collect();
        Image { w, h, px, color_space: SPACE.into() }
    }
    #[test]
    fn codes_are_exact() {
        let img = picture(37, 11);
        let d = write(&img).unwrap();
        let r = read(&d).unwrap();
        assert_eq!((r.w, r.h, r.color_space.as_str()), (37, 11, "cineon"));
        for (a, b) in img.px.iter().zip(&r.px) {
            assert!((0..3).all(|c| (a[c] * 1023.0).round() == (b[c] * 1023.0).round()));
        }
        let mut other = img.clone();
        other.color_space = "rec709".into();
        assert!(write(&other).is_err_and(|e| e.to_string().contains("film log")));
        // the other byte order, and lines from the bottom
        let mut e = d.clone();
        e[0..4].reverse();
        for o in [4usize, 8, 12, 200, 204, 228, 232, 256, 260, 684].into_iter().chain((2048..e.len()).step_by(4)) {
            e[o..o + 4].reverse();
        }
        assert_eq!(read(&e).unwrap().px, r.px);
        let mut e = d.clone();
        e[192] = 1;
        let f = read(&e).unwrap();
        assert_eq!((f.px[0], f.px[10 * 37]), (r.px[10 * 37], r.px[0]));
        e[192] = 2;
        assert_eq!(read(&e).unwrap().px[0], r.px[36]);
    }
    #[test]
    fn hostile_input() {
        let d = write(&picture(8, 8)).unwrap();
        for n in 0..d.len() {
            let _ = read(&d[..n]);
        }
        for (i, v) in (0..2048).flat_map(|i| [0u8, 1, 0xff, 0x80].map(|v| (i, v))) {
            let mut e = d.clone();
            e[i] = v;
            let _ = read(&e);
        }
        let mut e = d.clone();
        for o in [200, 204, 228, 232, 256, 260] {
            e[o..o + 4].copy_from_slice(&65536u32.to_be_bytes());
        }
        assert!(read(&e).is_err_and(|e| e.to_string().contains("truncated")));
        assert!(read(&MAGIC).is_err() && read(&[]).is_err());
    }
}
