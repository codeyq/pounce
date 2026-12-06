//! ICC profiles for registry color spaces (matrix + tone curve, v2.4 display class), and recognition of embedded ones. Deterministic bytes.
use pn_color::{Category, Mat3, Transfer, bradford, find_space};

const D50: (f64, f64) = (0.345_702_914_918_790_9, 0.358_538_596_679_932_2);
/// When every profile was made.
const DATE: [u16; 6] = [2026, 1, 1, 0, 0, 0];
/// Marks profiles written by Pounce so that the exact registry id comes back on load.
const PREFIX: &str = "Pounce ";

fn fixed(v: f64) -> [u8; 4] {
    ((v * 65536.0).round() as i32).to_be_bytes()
}
fn xyz(v: [f64; 3]) -> Vec<u8> {
    let mut o = b"XYZ \0\0\0\0".to_vec();
    for x in v {
        o.extend(fixed(x))
    }
    o
}
/// textDescriptionType with an ASCII part only.
fn description(s: &str) -> Vec<u8> {
    let mut o = b"desc\0\0\0\0".to_vec();
    o.extend((s.len() as u32 + 1).to_be_bytes());
    o.extend(s.as_bytes());
    o.extend([0; 1 + 4 + 4 + 2 + 1 + 67]);
    o
}
fn curve(tf: Transfer) -> Vec<u8> {
    let mut o = b"curv\0\0\0\0".to_vec();
    if tf == Transfer::Linear {
        o.extend(0u32.to_be_bytes());
        return o;
    }
    const N: usize = 1024;
    o.extend((N as u32).to_be_bytes());
    let white = tf.decode(1.0);
    for i in 0..N {
        let v = tf.decode(i as f64 / (N - 1) as f64) / white;
        o.extend(((v.clamp(0.0, 1.0) * 65535.0).round() as u16).to_be_bytes())
    }
    o
}
/// Profile of a display or linear registry space; None for camera, log and HDR transfer functions, which ICC v2 cannot express.
pub fn profile(id: &str) -> Option<Vec<u8>> {
    let d = find_space(id)?;
    if !matches!(d.cat, Category::Display | Category::Linear) || matches!(d.space.tf, Transfer::Pq | Transfer::Hlg) {
        return None;
    }
    let m = bradford(d.space.gamut.white(), D50).mul(&d.space.gamut.to_xyz());
    let col = |c: usize| xyz([m.0[c], m.0[3 + c], m.0[6 + c]]);
    let trc = curve(d.space.tf);
    let mut chad = b"sf32\0\0\0\0".to_vec();
    let Mat3(c) = bradford(d.space.gamut.white(), D50);
    for v in c {
        chad.extend(fixed(v))
    }
    let text = |s: &str| {
        let mut o = b"text\0\0\0\0".to_vec();
        o.extend(s.as_bytes());
        o.push(0);
        o
    };
    let d50 = pn_color::white_xyz(D50);
    let tags: Vec<([u8; 4], Vec<u8>)> = vec![
        (*b"desc", description(&format!("{PREFIX}{}", d.id))),
        (*b"cprt", text("CC0")),
        (*b"wtpt", xyz(d50)),
        (*b"chad", chad),
        (*b"rXYZ", col(0)),
        (*b"gXYZ", col(1)),
        (*b"bXYZ", col(2)),
        (*b"rTRC", trc.clone()),
        (*b"gTRC", trc.clone()),
        (*b"bTRC", trc),
    ];
    let mut head = vec![0u8; 128];
    head[8..12].copy_from_slice(&0x0240_0000u32.to_be_bytes());
    head[12..24].copy_from_slice(b"mntrRGB XYZ ");
    for (i, v) in DATE.iter().enumerate() {
        head[24 + i * 2..26 + i * 2].copy_from_slice(&v.to_be_bytes())
    }
    head[36..40].copy_from_slice(b"acsp");
    head[40..44].copy_from_slice(b"APPL");
    for (i, v) in d50.iter().enumerate() {
        head[68 + i * 4..72 + i * 4].copy_from_slice(&fixed(*v))
    }
    let mut out = head;
    out.extend((tags.len() as u32).to_be_bytes());
    let mut body: Vec<u8> = vec![];
    let base = 132 + tags.len() * 12;
    let mut placed: Vec<(usize, usize)> = vec![];
    for (i, (_, data)) in tags.iter().enumerate() {
        // identical curves share their bytes
        let same = tags[..i].iter().position(|t| t.1 == *data);
        placed.push(match same {
            Some(k) => placed[k],
            None => {
                let at = base + body.len();
                body.extend(data);
                body.resize(body.len().next_multiple_of(4), 0);
                (at, data.len())
            }
        });
    }
    for ((name, _), (at, n)) in tags.iter().zip(&placed) {
        out.extend(name);
        out.extend((*at as u32).to_be_bytes());
        out.extend((*n as u32).to_be_bytes());
    }
    out.extend(body);
    let n = out.len() as u32;
    out[0..4].copy_from_slice(&n.to_be_bytes());
    Some(out)
}
/// The system stamps the profile it embeds with the present time; the same picture is to be the same file. The date of the profile is put
/// back, in a PNG by replacing the (compressed) profile with ours.
pub fn undated(mut file: Vec<u8>, id: &str) -> Vec<u8> {
    let date: Vec<u8> = DATE.iter().flat_map(|v| v.to_be_bytes()).collect();
    if file.starts_with(b"\x89PNG") {
        let Some(p) = profile(id).and_then(|p| super::exr::zlib(&p)) else { return file };
        let mut at = 8;
        while let Some(n) = file.get(at..at + 4).map(|n| u32::from_be_bytes([n[0], n[1], n[2], n[3]]) as usize) {
            if file.get(at + 4..at + 8) == Some(b"iCCP") {
                let mut data = b"iCCPPounce\0\0".to_vec();
                data.extend(&p);
                let mut chunk = (data.len() as u32 - 4).to_be_bytes().to_vec();
                chunk.extend(&data);
                chunk.extend(crc32(&data).to_be_bytes());
                file.splice(at..(at + 12 + n).min(file.len()), chunk);
                break;
            }
            at += 12 + n
        }
        return file;
    }
    // elsewhere the profile lies open: class, colour space and connection space, the date, the signature. Of a TIFF it is where its tag says
    // (a file of 16 bits can be some hundred MB, and its pixels are none of it)
    let (from, to) = tiff_profile(&file).unwrap_or((0, file.len()));
    let mut i = from;
    while i + 28 <= to {
        if file[i] == b'm' && &file[i..i + 12] == b"mntrRGB XYZ " && &file[i + 24..i + 28] == b"acsp" {
            file[i + 12..i + 24].copy_from_slice(&date)
        }
        i += 1
    }
    file
}
/// Where the profile of a TIFF lies (its tag 34675 in the first directory), if it is one.
fn tiff_profile(f: &[u8]) -> Option<(usize, usize)> {
    let big = match f.get(0..4)? {
        b"II*\0" => false,
        b"MM\0*" => true,
        _ => return None,
    };
    let u16_at = |o: usize| f.get(o..o + 2).map(|b| if big { u16::from_be_bytes([b[0], b[1]]) } else { u16::from_le_bytes([b[0], b[1]]) });
    let u32_at = |o: usize| f.get(o..o + 4).map(|b| if big { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) });
    let ifd = u32_at(4)? as usize;
    (0..u16_at(ifd)? as usize).find_map(|k| {
        let e = ifd + 2 + 12 * k;
        (u16_at(e)? == 34675).then(|| {
            let (n, at) = (u32_at(e + 4)? as usize, u32_at(e + 8)? as usize);
            (n > 4 && at.checked_add(n)? <= f.len()).then_some((at, at + n))
        })?
    })
}
fn crc32(d: &[u8]) -> u32 {
    !d.iter().fold(!0u32, |c, b| (0..8).fold(c ^ *b as u32, |c, _| if c & 1 == 1 { 0xedb8_8320 ^ c >> 1 } else { c >> 1 }))
}
/// Registry id of an embedded profile written by Pounce.
pub fn identify(icc: &[u8]) -> Option<&'static str> {
    let at = icc.windows(PREFIX.len()).position(|w| w == PREFIX.as_bytes())? + PREFIX.len();
    let s = &icc[at..];
    let id = std::str::from_utf8(&s[..s.iter().position(|c| *c == 0)?]).ok()?;
    find_space(id).map(|d| d.id)
}
/// Nearest linear registry space for EXR chromaticities (rx, ry, gx, gy, bx, by, wx, wy).
pub fn linear_from_chromaticities(c: &[f32; 8]) -> Option<&'static str> {
    pn_color::SPACES.iter().filter(|d| d.space.tf == Transfer::Linear).find_map(|d| {
        let (r, g, b, w) = d.space.gamut.primaries();
        let p = [r.0, r.1, g.0, g.1, b.0, b.1, w.0, w.1];
        p.iter().zip(c).all(|(a, b)| (a - *b as f64).abs() < 2e-3).then_some(d.id)
    })
}
/// Chromaticities of a registry space as EXR stores them.
pub fn chromaticities(id: &str) -> Option<[f32; 8]> {
    let (r, g, b, w) = find_space(id)?.space.gamut.primaries();
    Some([r.0, r.1, g.0, g.1, b.0, b.1, w.0, w.1].map(|v| v as f32))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Of a TIFF the date is put back in its profile and nowhere else: pixels that happen to look like a profile stay, and a file of
    /// hundreds of MB is not read through.
    #[test]
    fn a_tiff_is_undated_in_its_profile_alone() {
        let p = profile("p3d65-g26").unwrap();
        let mut stamped = p.clone();
        stamped[24..36].copy_from_slice(&[0x07, 0xea, 0, 12, 0, 6, 0, 3, 0, 4, 0, 5]);
        // header, one directory of one entry (the profile), the profile, then "pixels" that hold the same bytes
        let mut f = b"II*\0".to_vec();
        f.extend(8u32.to_le_bytes());
        f.extend(1u16.to_le_bytes());
        let at = 8 + 2 + 12 + 4;
        f.extend(34675u16.to_le_bytes());
        f.extend(7u16.to_le_bytes());
        f.extend((stamped.len() as u32).to_le_bytes());
        f.extend((at as u32).to_le_bytes());
        f.extend(0u32.to_le_bytes());
        f.extend(&stamped);
        let pixels = f.len();
        f.extend(&stamped);
        f.resize(f.len() + (300 << 20), 0x5a);
        let t = std::time::Instant::now();
        let out = undated(f.clone(), "p3d65-g26");
        println!("{} MB in {:.1} ms", out.len() >> 20, t.elapsed().as_secs_f64() * 1e3);
        assert_eq!(&out[at + 24..at + 36], &p[24..36], "the profile's date");
        assert_eq!(&out[pixels..pixels + stamped.len()], &stamped[..], "pixels");
        assert_eq!(out.len(), f.len());
    }
    #[test]
    fn profiles() {
        for id in ["rec709", "rec709-g22", "p3d65-g26", "rec2020", "linear-rec2020"] {
            let p = profile(id).unwrap();
            assert_eq!(p.len(), u32::from_be_bytes(p[..4].try_into().unwrap()) as usize);
            assert_eq!(p.len() % 4, 0);
            assert_eq!(identify(&p), Some(id));
            // colorants add up to the D50 white
            let get = |n: &[u8; 4]| {
                let k = (0..10).find(|k| &p[132 + k * 12..136 + k * 12] == n).unwrap();
                let at = u32::from_be_bytes(p[136 + k * 12..140 + k * 12].try_into().unwrap()) as usize;
                std::array::from_fn::<f64, 3, _>(|i| {
                    i32::from_be_bytes(p[at + 8 + i * 4..at + 12 + i * 4].try_into().unwrap()) as f64 / 65536.0
                })
            };
            let (r, g, b) = (get(b"rXYZ"), get(b"gXYZ"), get(b"bXYZ"));
            for (i, w) in [0.9642, 1.0, 0.8249].iter().enumerate() {
                assert!((r[i] + g[i] + b[i] - w).abs() < 2e-3, "{id}")
            }
        }
        assert!(profile("slog3-sgamut3cine").is_none() && profile("pq").is_none() && profile("nope").is_none());
        assert_eq!(linear_from_chromaticities(&chromaticities("acescg").unwrap()), Some("acescg"));
        assert_eq!(linear_from_chromaticities(&chromaticities("aces2065-1").unwrap()), Some("aces2065-1"));
        assert_eq!(linear_from_chromaticities(&chromaticities("srgb").unwrap()), Some("linear-rec709"));
    }
}
