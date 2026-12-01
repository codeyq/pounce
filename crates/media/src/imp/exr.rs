//! OpenEXR: a deterministic writer of scan lines, and the header attributes that say what a picture means. Pixels are read by `exr_read`.
use super::icc;
use crate::Image;
use half::f16;
use pn_base::*;

#[link(name = "compression")]
unsafe extern "C" {
    fn compression_encode_buffer(
        dst: *mut u8,
        dst_size: usize,
        src: *const u8,
        src_size: usize,
        scratch: *mut std::ffi::c_void,
        algorithm: u32,
    ) -> usize;
}
const COMPRESSION_ZLIB: u32 = 0x205;
/// Raw deflate; None when the result would not fit (incompressible data).
fn deflate(src: &[u8]) -> Option<Vec<u8>> {
    let mut v = vec![0u8; src.len() + 64];
    // SAFETY: both buffers are valid for the given lengths; a null scratch buffer is allowed.
    let n = unsafe { compression_encode_buffer(v.as_mut_ptr(), v.len(), src.as_ptr(), src.len(), std::ptr::null_mut(), COMPRESSION_ZLIB) };
    v.truncate(n);
    (n > 0).then_some(v)
}
fn adler32(d: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for c in d.chunks(5552) {
        for x in c {
            a += *x as u32;
            b += a
        }
        a %= 65521;
        b %= 65521;
    }
    b << 16 | a
}
/// A zlib stream, whatever the data: what cannot be made smaller is stored.
pub(super) fn zlib_always(src: &[u8]) -> Vec<u8> {
    zlib(src).unwrap_or_else(|| {
        let mut o = vec![0x78, 0x01];
        let mut it = src.chunks(65535).peekable();
        if src.is_empty() {
            o.extend([1, 0, 0, 0xff, 0xff])
        }
        while let Some(c) = it.next() {
            o.push(it.peek().is_none() as u8);
            o.extend((c.len() as u16).to_le_bytes());
            o.extend((!(c.len() as u16)).to_le_bytes());
            o.extend(c);
        }
        o.extend(adler32(src).to_be_bytes());
        o
    })
}
pub(super) fn zlib(src: &[u8]) -> Option<Vec<u8>> {
    let body = deflate(src)?;
    let mut o = vec![0x78, 0x9c];
    o.extend(body);
    o.extend(adler32(src).to_be_bytes());
    Some(o)
}
/// The lines from `y0` to `y1` as a chunk.
fn block(img: &Image, y0: usize, y1: usize, alpha: bool, how: crate::Exr) -> Vec<u8> {
    use pn_image::exr::Kind;
    let w = img.w as usize;
    // channels are stored in alphabetical order
    let order: &[(usize, &str)] = if alpha { &[(3, "A"), (2, "B"), (1, "G"), (0, "R")] } else { &[(2, "B"), (1, "G"), (0, "R")] };
    let kind = if how.float { Kind::Float } else { Kind::Half };
    let planes: Vec<_> = order
        .iter()
        .map(|(c, name)| {
            let mut data = Vec::with_capacity((y1 - y0) * w * if how.float { 4 } else { 2 });
            for p in &img.px[y0 * w..y1 * w] {
                // EXR alpha is associated
                let v = if alpha && *c < 3 { p[*c] * p[3] } else { p[*c] };
                if how.float { data.extend(v.to_le_bytes()) } else { data.extend(f16::from_f32(v).to_le_bytes()) }
            }
            pn_image::exr_write::Plane { name: name.to_string(), kind, data }
        })
        .collect();
    pn_image::exr_write::pack(how.compression.of(), &planes, w, y1 - y0, &zlib_always)
}
/// `alpha`: with a channel of transparency.
pub fn write(img: &Image, alpha: bool, how: crate::Exr) -> Result<Vec<u8>> {
    let lines = how.compression.of().lines();
    let (w, h) = (img.w as usize, img.h as usize);
    ensure!(w > 0 && h > 0 && img.px.len() == w * h, "image is empty");
    let mut o = vec![0x76, 0x2f, 0x31, 0x01, 2, 0, 0, 0];
    let mut attr = |name: &str, kind: &str, data: &[u8]| {
        o.extend(name.as_bytes());
        o.push(0);
        o.extend(kind.as_bytes());
        o.push(0);
        o.extend((data.len() as u32).to_le_bytes());
        o.extend(data);
    };
    let mut ch = vec![];
    for n in if alpha { "ABGR" } else { "BGR" }.chars() {
        ch.extend([n as u8, 0]);
        for v in [if how.float { 2u32 } else { 1 }, 0, 1, 1] {
            ch.extend(v.to_le_bytes())
        }
    }
    ch.push(0);
    attr("channels", "chlist", &ch);
    if let Some(c) = icc::chromaticities(&img.color_space) {
        attr("chromaticities", "chromaticities", bytemuck::cast_slice(&c))
    }
    attr("compression", "compression", &[how.compression.of().number()]);
    let window: Vec<u8> = [0i32, 0, w as i32 - 1, h as i32 - 1].iter().flat_map(|v| v.to_le_bytes()).collect();
    attr("dataWindow", "box2i", &window);
    attr("displayWindow", "box2i", &window);
    attr("lineOrder", "lineOrder", &[0]);
    attr("pixelAspectRatio", "float", &1f32.to_le_bytes());
    attr(COLOR_SPACE, "string", img.color_space.as_bytes());
    attr("screenWindowCenter", "v2f", &[0; 8]);
    attr("screenWindowWidth", "float", &1f32.to_le_bytes());
    o.push(0);
    let count = h.div_ceil(lines);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8).min(count);
    let mut blocks: Vec<Vec<u8>> = vec![vec![]; count];
    std::thread::scope(|s| {
        for (k, part) in blocks.chunks_mut(count.div_ceil(threads)).enumerate() {
            s.spawn(move || {
                for (i, b) in part.iter_mut().enumerate() {
                    let y = (k * count.div_ceil(threads) + i) * lines;
                    *b = block(img, y, (y + lines).min(h), alpha, how)
                }
            });
        }
    });
    let mut at = (o.len() + count * 8) as u64;
    for b in &blocks {
        o.extend(at.to_le_bytes());
        at += b.len() as u64 + 8;
    }
    for (i, b) in blocks.iter().enumerate() {
        o.extend(((i * lines) as u32).to_le_bytes());
        o.extend((b.len() as u32).to_le_bytes());
        o.extend(b);
    }
    Ok(o)
}
/// Puts attributes at the end of the header of a file of `write`.
pub(super) fn insert(d: &mut Vec<u8>, attrs: &[u8]) {
    let Some(h) = end(d) else { return };
    // (the header ends with a zero; offsets of the blocks follow)
    let Some(first) = d.get(h..h + 8).and_then(|b| b.try_into().ok()).map(u64::from_le_bytes) else { return };
    let table = (first as usize).clamp(h, d.len());
    for b in d[h..table].chunks_exact_mut(8) {
        let v = u64::from_le_bytes(b.try_into().unwrap_or_default()) + attrs.len() as u64;
        b.copy_from_slice(&v.to_le_bytes());
    }
    d.splice(h - 1..h - 1, attrs.iter().copied());
}
/// Where the header ends.
fn end(d: &[u8]) -> Option<usize> {
    let text = |p: usize| d.get(p..)?.iter().take(256).position(|c| *c == 0).map(|n| p + n + 1);
    let mut p = 8;
    loop {
        if *d.get(p)? == 0 {
            return Some(p + 1);
        }
        p = text(text(p)?)?;
        let n = u32::from_le_bytes(d.get(p..p + 4)?.try_into().ok()?) as usize;
        p = p.checked_add(4)?.checked_add(n)?;
    }
}
pub fn is_exr(d: &[u8]) -> bool {
    d.starts_with(&[0x76, 0x2f, 0x31, 0x01])
}
const COLOR_SPACE: &str = "pounceColorSpace";
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Header {
    pub chromaticities: Option<[f32; 8]>,
    pub color_space: Option<String>,
    pub rate: Option<(i32, u32)>,
    /// As it is packed (`stamp`).
    pub timecode: Option<u32>,
}
/// Attributes of the first part; None when this is not an EXR file.
pub fn header(d: &[u8]) -> Option<Header> {
    if !is_exr(d) {
        return None;
    }
    let mut h = Header::default();
    let mut p = 8;
    let text = |p: &mut usize| -> Option<String> {
        let rest = d.get(*p..)?;
        let n = rest.iter().take(256).position(|c| *c == 0)?;
        *p += n + 1;
        Some(String::from_utf8_lossy(&rest[..n]).into_owned())
    };
    loop {
        let name = text(&mut p)?;
        if name.is_empty() {
            return Some(h);
        }
        let _kind = text(&mut p)?;
        let n = u32::from_le_bytes(d.get(p..p + 4)?.try_into().ok()?) as usize;
        let v = d.get(p + 4..p.checked_add(4)?.checked_add(n)?)?;
        p += 4 + n;
        match name.as_str() {
            "chromaticities" if n >= 32 => {
                h.chromaticities = Some(std::array::from_fn(|i| f32::from_le_bytes([v[i * 4], v[i * 4 + 1], v[i * 4 + 2], v[i * 4 + 3]])))
            }
            "framesPerSecond" if n >= 8 => {
                h.rate = Some((i32::from_le_bytes(v[..4].try_into().ok()?), u32::from_le_bytes(v[4..8].try_into().ok()?)))
            }
            "timeCode" if n >= 4 => h.timecode = Some(u32::from_le_bytes(v[..4].try_into().ok()?)),
            COLOR_SPACE => h.color_space = Some(String::from_utf8_lossy(v).into_owned()),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn header_round_trip() {
        let img = Image { w: 5, h: 40, px: vec![[1.5, -0.25, 1000.0, 1.0]; 200], color_space: "acescg".into() };
        let d = write(&img, true, Default::default()).unwrap();
        assert_eq!(d, write(&img, true, Default::default()).unwrap());
        let h = header(&d).unwrap();
        assert_eq!(h.color_space.as_deref(), Some("acescg"));
        assert_eq!(icc::linear_from_chromaticities(&h.chromaticities.unwrap()), Some("acescg"));
        for n in 0..d.len() {
            let _ = header(&d[..n]);
        }
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
    }
}
