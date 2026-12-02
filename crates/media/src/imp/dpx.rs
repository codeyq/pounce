//! DPX (SMPTE 268M) reader and writer. Safe code: every access is bounds checked.
//! Reads 8, 10, 12 and 16-bit RGB, RGBA and luma, either byte order, uncompressed: filled (method A and B) or packed, the colours in one element or in
//! one each. Writes 10-bit (filled, method A), 12-bit (filled to 16) and 16-bit RGB, big endian.
use super::ways::Way;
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
    pub bits: u8,
    pub components: u8,
    /// Red, green and blue are in elements of their own.
    pub apart: bool,
    /// In which way its lines run; `w` is how long one is, `h` how many there are.
    pub way: Way,
    /// Frames per second, 0 = not stated.
    pub rate: f32,
    pub transfer: u8,
    pub colorimetry: u8,
    /// As eight digits; None = not stated.
    pub timecode: Option<u32>,
    /// What wrote it, when, from which device, the slate.
    pub creator: String,
    pub date: String,
    pub device: String,
    pub slate: String,
    /// The space, where Pounce wrote it.
    pub tag: String,
}
/// Bytes of an element's description, and where the first one lies.
const ELEMENT: usize = 72;
const FIRST: usize = 780;
pub fn is_dpx(d: &[u8]) -> bool {
    d.starts_with(b"SDPX") || d.starts_with(b"XPDS")
}
pub fn info(d: &[u8]) -> Result<Info> {
    ensure!(is_dpx(d) && d.len() >= 820, "not a DPX file");
    let v = View { d, le: d.starts_with(b"XPDS") };
    let kind = |k: usize| v.u8(FIRST + k * ELEMENT + 20);
    let apart = (1..=8).contains(&v.u16(770)) && v.u16(770) >= 3 && [kind(0), kind(1), kind(2)] == [1, 2, 3];
    let components = match v.u8(800) {
        1 if apart => 3,
        1..=6 => 1,
        50 => 3,
        51 => 4,
        c => bail!("unsupported DPX image element (descriptor {c})"),
    };
    let rate = [1724, 1940].iter().map(|o| f32::from_bits(v.u32(*o))).find(|r| r.is_finite() && (1.0..=1000.0).contains(r)).unwrap_or(0.0);
    // (the television header is there when the picture begins behind it; all zero with no rate is an empty one)
    let tc = Some(v.u32(1920)).filter(|t| *t != u32::MAX && d.len() >= 1924 && v.u32(4) >= 1924 && (*t != 0 || rate > 0.0));
    let film = v.u32(4) >= 1920 && d.len() >= 1920;
    let i = Info {
        w: v.u32(772),
        h: v.u32(776),
        bits: v.u8(803),
        components,
        apart,
        way: Way::dpx(v.u16(768)),
        rate,
        transfer: v.u8(801),
        colorimetry: v.u8(802),
        timecode: tc,
        creator: v.text(160, 100),
        date: date(&v.text(136, 24)),
        device: if film { v.text(1556, 32) } else { String::new() },
        slate: if film { v.text(1764, 100) } else { String::new() },
        tag: d.get(160..260).and_then(|c| c.strip_prefix(b"Pounce\0space=")).map(|t| t.iter().take_while(|b| b.is_ascii_graphic()).map(|b| *b as char).collect()).unwrap_or_default(),
    };
    ensure!((1..=65536).contains(&i.w) && (1..=65536).contains(&i.h), "DPX size {}x{} is out of range", i.w, i.h);
    ensure!(matches!(i.bits, 8 | 10 | 12 | 16), "unsupported DPX bit depth {} (8, 10, 12 and 16 are supported)", i.bits);
    Ok(i)
}
/// "2026:12:01:10:11:12PST" as "2026-12-01T10:11:12".
fn date(s: &str) -> String {
    let n: Vec<&str> = s.get(..19).unwrap_or("").split(':').collect();
    let digits = n.len() == 6 && n.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    if digits { format!("{}-{}-{}T{}:{}:{}", n[0], n[1], n[2], n[3], n[4], n[5]) } else { String::new() }
}
/// Registry id of the space that the file states.
pub fn color_space(i: &Info) -> String {
    if pn_color::find_space(&i.tag).is_some() {
        return i.tag.clone();
    }
    match i.transfer {
        2 => "linear-rec709",
        // printing density and logarithmic: film
        1 | 3 => "cineon",
        11 | 12 => "aces2065-1",
        _ => "rec709",
    }
    .into()
}
/// Where an element's samples lie.
struct Element {
    at: usize,
    row: usize,
    packing: u16,
}
fn element(v: &View, i: &Info, k: usize, per_pixel: usize) -> Result<Element> {
    let o = FIRST + k * ELEMENT;
    ensure!(v.u8(o + 23) == i.bits, "DPX elements of several depths are not supported");
    ensure!(v.u16(o + 26) == 0, "run-length encoded DPX is not supported");
    let packing = v.u16(o + 24);
    ensure!(packing <= 2, "DPX packing {packing} is not known");
    let at = match v.u32(o + 28) {
        0 | u32::MAX => v.u32(4),
        x => x,
    } as usize;
    let padding = match v.u32(o + 32) {
        u32::MAX => 0,
        p => p as usize,
    };
    let (n, lines) = (i.w as usize * per_pixel, i.h as usize);
    let bytes = match (i.bits, packing) {
        (8, _) => n,
        (10 | 12, 0) => (n * i.bits as usize).div_ceil(32) * 4,
        (10, _) => n.div_ceil(3) * 4,
        _ => n * 2,
    };
    // lines end with a word; some writers end them with a sample, and some leave out what would fill the last one
    let row = bytes.next_multiple_of(4).checked_add(padding).context("DPX too large")?;
    let need = row.checked_mul(lines - 1).and_then(|b| b.checked_add(at)?.checked_add(bytes)).context("DPX too large")?;
    let tight = padding == 0 && !i.apart && v.d.len() < need && v.d.len() >= at.saturating_add(bytes * lines);
    ensure!((tight || v.d.len() >= need) && at >= 768, "DPX file is truncated ({} of {need} bytes)", v.d.len());
    Ok(Element { at, row: if tight { bytes } else { row }, packing })
}
/// The samples of a line, one after the other.
fn line(v: &View, e: &Element, bits: u8, y: usize, n: usize, one: bool, out: &mut Vec<u16>) {
    out.clear();
    let at = e.at + y * e.row;
    let d = v.d.get(at.min(v.d.len())..(at + e.row).min(v.d.len())).unwrap_or(&[]);
    let (le, n16) = (v.le, |b: &[u8; 2], le: bool| if le { u16::from_le_bytes(*b) } else { u16::from_be_bytes(*b) });
    let n32 = |b: &[u8; 4]| if le { u32::from_le_bytes(*b) } else { u32::from_be_bytes(*b) };
    match (bits, e.packing) {
        (8, _) => out.extend(d.iter().take(n).map(|b| *b as u16)),
        (16, _) => out.extend(d.as_chunks::<2>().0.iter().take(n).map(|b| n16(b, le))),
        (10 | 12, 0) => {
            // one after the other from the lowest bit of each word on
            let (mut have, mut left) = (0u64, 0u32);
            let mut words = d.as_chunks::<4>().0.iter();
            while out.len() < n {
                if left < bits as u32 {
                    let Some(w) = words.next() else { break };
                    have |= (n32(w) as u64) << left;
                    left += 32;
                }
                out.push((have & ((1 << bits) - 1)) as u16);
                have >>= bits;
                left -= bits as u32;
            }
        }
        (12, p) => out.extend(d.as_chunks::<2>().0.iter().take(n).map(|b| if p == 1 { n16(b, le) >> 4 } else { n16(b, le) & 0xfff })),
        (_, p) => {
            let low = if p == 1 { 2 } else { 0 };
            for w in d.as_chunks::<4>().0 {
                let w = n32(w) >> low;
                // three a word: of colours the first one is highest, of a single channel it is lowest
                let three = [w >> 20 & 0x3ff, w >> 10 & 0x3ff, w & 0x3ff].map(|c| c as u16);
                out.extend(if one { [three[2], three[1], three[0]] } else { three });
            }
        }
    }
    out.resize(n, 0);
}
pub fn read(d: &[u8]) -> Result<Image> {
    let i = info(d)?;
    let v = View { d, le: d.starts_with(b"XPDS") };
    let (w, h, n) = (i.w as usize, i.h as usize, i.components as usize);
    let (count, per) = if i.apart { (3, 1) } else { (1, n) };
    let elements = (0..count).map(|k| element(&v, &i, k, per)).collect::<Result<Vec<_>>>()?;
    let max = ((1u32 << i.bits) - 1) as f32;
    let mut px = vec![[0f32, 0., 0., 1.]; w * h];
    let mut codes = Vec::new();
    for (k, e) in elements.iter().enumerate() {
        for (y, row) in px.chunks_mut(w).enumerate() {
            line(&v, e, i.bits, y, w * per, per == 1, &mut codes);
            for (p, c) in row.iter_mut().zip(codes.chunks_exact(per)) {
                for (j, c) in c.iter().enumerate() {
                    p[k + j] = *c as f32 / max;
                }
                if n == 1 {
                    (p[1], p[2]) = (p[0], p[0])
                }
            }
        }
    }
    Ok(i.way.turn(Image { w: i.w, h: i.h, px, color_space: color_space(&i) }))
}
/// What the header calls the curve and the colours of a space.
fn stated(space: &str) -> (u8, u8) {
    let Some(s) = pn_color::find_space(space) else { return (6, 6) };
    if space == "cineon" {
        // logarithmic, primaries of a monitor of 709
        return (3, 6);
    }
    match (s.space.tf, s.space.gamut) {
        (pn_color::Transfer::Linear, g) => (2, if g == pn_color::Gamut::Rec709 { 6 } else { 0 }),
        (_, pn_color::Gamut::Rec709) if !s.space.scene_referred() => (6, 6),
        // (what it has no word for is the user's)
        _ => (0, 0),
    }
}
pub fn write(img: &Image, bits: u8) -> Result<Vec<u8>> {
    let (w, h) = (img.w as usize, img.h as usize);
    ensure!(w > 0 && h > 0 && img.px.len() == w * h, "image is empty");
    ensure!(matches!(bits, 10 | 12 | 16), "DPX of {bits} bits is not written");
    const HEADER: usize = 2048;
    let row = if bits == 10 { w * 4 } else { (w * 6).next_multiple_of(4) };
    let total = HEADER + row * h;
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
    // (the space behind the name, where other programs do not look: the header has words for few)
    let tag = format!("Pounce\0space={}", img.color_space);
    put(160, &tag.as_bytes()[..tag.len().min(99)]);
    put(660, &und);
    put(768, &0u16.to_be_bytes());
    put(770, &1u16.to_be_bytes());
    put(772, &img.w.to_be_bytes());
    put(776, &img.h.to_be_bytes());
    // image element 0: what black and white are, as codes and as densities
    let (transfer, colour) = stated(&img.color_space);
    put(780, &0u32.to_be_bytes());
    put(784, &0u32.to_be_bytes());
    put(788, &und);
    put(792, &((1u32 << bits) - 1).to_be_bytes());
    put(796, &und);
    if transfer == 3 {
        put(788, &0f32.to_be_bytes());
        put(796, &2.048f32.to_be_bytes());
    }
    put(800, &[50, transfer, colour, bits]);
    put(804, &u16::from(bits != 16).to_be_bytes());
    put(806, &0u16.to_be_bytes());
    put(808, &(HEADER as u32).to_be_bytes());
    put(812, &0u32.to_be_bytes());
    put(816, &0u32.to_be_bytes());
    // square pixels; film and television: nothing is said
    put(1628, &1u32.to_be_bytes());
    put(1632, &1u32.to_be_bytes());
    for at in [1416, 1420, 1712, 1716, 1720, 1724, 1728, 1920, 1924, 1932, 1936, 1940, 1944, 1948, 1952, 1956, 1960, 1964, 1968] {
        put(at, &und);
    }
    put(1928, &[0xff; 3]);
    o.reserve(row * h);
    let max = ((1u32 << bits) - 1) as f32;
    let q = |v: f32| (v.clamp(0.0, 1.0) * max).round() as u32;
    for line in img.px.chunks(w) {
        match bits {
            10 => line.iter().for_each(|p| o.extend((q(p[0]) << 22 | q(p[1]) << 12 | q(p[2]) << 2).to_be_bytes())),
            b => {
                let shift = if b == 12 { 4 } else { 0 };
                line.iter().for_each(|p| (0..3).for_each(|c| o.extend(((q(p[c]) << shift) as u16).to_be_bytes())));
                o.resize(o.len().next_multiple_of(4), 0);
            }
        }
    }
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn picture(w: u32, h: u32, bits: u8, space: &str) -> Image {
        let max = ((1u32 << bits) - 1) as f32;
        let px = (0..w * h).map(|i| [5, 7, 11].map(|k| (i * k * 13 % (1 << bits)) as f32 / max)).map(|c| [c[0], c[1], c[2], 1.]).collect();
        Image { w, h, px, color_space: space.into() }
    }
    /// Every code of every depth comes back, in lines of every remainder.
    #[test]
    fn codes_are_exact() {
        for (bits, w) in [(10u8, 37u32), (12, 37), (16, 37), (12, 38), (16, 4)] {
            let n = 1u32 << bits;
            let max = (n - 1) as f32;
            let h = n.div_ceil(w * 3) + 1;
            let px: Vec<[f32; 4]> = (0..w * h).map(|i| [((i * 3) % n) as f32 / max, ((i * 3 + 1) % n) as f32 / max, ((i * 3 + 2) % n) as f32 / max, 1.]).collect();
            let img = Image { w, h, px, color_space: "rec709".into() };
            let d = write(&img, bits).unwrap();
            let r = read(&d).unwrap();
            assert_eq!((r.w, r.h, info(&d).unwrap().bits), (w, h, bits));
            for (i, (a, b)) in img.px.iter().zip(&r.px).enumerate() {
                for c in 0..3 {
                    assert_eq!((b[c] * max).round() as u32, (a[c] * max).round() as u32, "{bits} bits, pixel {i}");
                }
            }
        }
    }
    /// The space is the one that was written; what the header itself says is what others read.
    #[test]
    fn what_the_header_says() {
        for (space, transfer) in [("rec709", 6), ("linear-rec709", 2), ("cineon", 3), ("slog3-sgamut3cine", 0), ("acescg", 2)] {
            let d = write(&picture(8, 8, 10, space), 10).unwrap();
            let i = info(&d).unwrap();
            assert_eq!((i.transfer, i.creator.as_str(), read(&d).unwrap().color_space.as_str()), (transfer, "Pounce", space));
            assert_eq!((i.rate, i.timecode), (0.0, None));
        }
        // files of others: by their words
        let mut d = write(&picture(8, 8, 10, "rec709"), 10).unwrap();
        d[160..260].fill(0);
        d[160..165].copy_from_slice(b"Other");
        d[136..158].copy_from_slice(b"2026:12:01:10:11:12PST");
        d[1556..1562].copy_from_slice(b"Arriscan"[..6].try_into().unwrap());
        d[1764..1769].copy_from_slice(b"S1T02");
        for (code, want) in [(1u8, "cineon"), (2, "linear-rec709"), (3, "cineon"), (6, "rec709"), (4, "rec709")] {
            d[801] = code;
            assert_eq!(color_space(&info(&d).unwrap()), want, "{code}");
        }
        let i = info(&d).unwrap();
        assert_eq!((i.creator.as_str(), i.date.as_str(), i.device.as_str(), i.slate.as_str()), ("Other", "2026-12-01T10:11:12", "Arrisc", "S1T02"));
    }
    #[test]
    fn hostile_input() {
        for bits in [10, 12, 16] {
            let d = write(&picture(8, 8, bits, "rec709"), bits).unwrap();
            for n in 0..d.len() {
                let _ = read(&d[..n]);
            }
            for i in 0..2048 {
                for v in [0u8, 1, 3, 0xff, 0x80] {
                    let mut e = d.clone();
                    e[i] = v;
                    let _ = read(&e);
                }
            }
        }
        // sizes that lie cost nothing
        let mut d = write(&picture(8, 8, 10, "rec709"), 10).unwrap();
        d[772..776].copy_from_slice(&65536u32.to_be_bytes());
        d[776..780].copy_from_slice(&65536u32.to_be_bytes());
        assert!(read(&d).is_err_and(|e| e.to_string().contains("truncated")));
        assert!(read(b"SDPX").is_err() && read(&[]).is_err());
    }
}
