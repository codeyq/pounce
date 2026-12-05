//! DNG files made from known scene light: 16-bit Bayer, sRGB primaries behind a white balance.
#![allow(dead_code)]
use std::path::Path;

pub const BLACK: f64 = 512.0;
pub const WHITE: f64 = 16383.0;
/// Response of the sensor to neutral light (red, green, blue).
pub const NEUTRAL: [f64; 3] = [0.5, 1.0, 0.7];
/// Linear sRGB of XYZ (D65).
const M: [f64; 9] =
    [3.2404542, -1.5371385, -0.4985314, -0.9692660, 1.8760108, 0.0415560, 0.0556434, -0.2040259, 1.0572252];

/// `light(x, y)`: linear sRGB scene light, 1 = what saturates green. `date`: EXIF ("2026:09:03 06:45:12").
pub fn write(path: &Path, w: u32, h: u32, date: &str, light: impl Fn(u32, u32) -> [f64; 3]) {
    write_with(path, w, h, date, light, vec![])
}
/// As a camera took it: one part of a second at f/2.8, and the neutral of a white balance (as `NEUTRAL`).
pub fn write_taken(path: &Path, (w, h): (u32, u32), date: &str, shutter: u32, neutral: [f64; 3], light: impl Fn(u32, u32) -> [f64; 3]) {
    let ratio = |a: u32, b: u32| [a, b].into_iter().flat_map(u32::to_le_bytes).collect::<Vec<u8>>();
    let white = neutral.iter().flat_map(|v| ratio((v * 1e6).round() as u32, 1_000_000)).collect();
    write_all(path, w, h, date, &M, light, vec![(50728, 5, 3, white)], vec![(33434, 5, 1, ratio(1, shutter)), (33437, 5, 1, ratio(28, 10))])
}
/// With more tags: (tag, type, count, bytes).
pub fn write_with(path: &Path, w: u32, h: u32, date: &str, light: impl Fn(u32, u32) -> [f64; 3], more: Vec<(u16, u16, u32, Vec<u8>)>) {
    write_by(path, w, h, date, &M, light, more)
}
/// By a sensor with other colours: `m` is what it sees of XYZ, and `light` is in its colours.
pub fn write_by(path: &Path, w: u32, h: u32, date: &str, m: &[f64; 9], light: impl Fn(u32, u32) -> [f64; 3], more: Vec<(u16, u16, u32, Vec<u8>)>) {
    write_all(path, w, h, date, m, light, more, vec![])
}
#[allow(clippy::too_many_arguments)]
fn write_all(path: &Path, w: u32, h: u32, date: &str, m: &[f64; 9], light: impl Fn(u32, u32) -> [f64; 3], more: Vec<(u16, u16, u32, Vec<u8>)>, taken: Vec<(u16, u16, u32, Vec<u8>)>) {
    let mut px = Vec::with_capacity((w * h * 2) as usize);
    for y in 0..h {
        for x in 0..w {
            let c = [[0, 1], [1, 2]][(y & 1) as usize][(x & 1) as usize];
            let v = (light(x, y)[c] * NEUTRAL[c]).clamp(0.0, 1.0);
            px.extend(((BLACK + v * (WHITE - BLACK)).round() as u16).to_le_bytes())
        }
    }
    let le16 = |v: &[u16]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    let le32 = |v: &[u32]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    let ratio = |v: f64| [(v * 1e6).round() as i32, 1_000_000].into_iter().flat_map(i32::to_le_bytes).collect::<Vec<u8>>();
    let text = |s: &str| [s.as_bytes(), &[0]].concat();
    // camera RGB of XYZ: white at D65 gives NEUTRAL
    let matrix: Vec<u8> = (0..9).flat_map(|i| ratio(m[i] * NEUTRAL[i / 3])).collect();
    let neutral: Vec<u8> = NEUTRAL.iter().flat_map(|v| ratio(*v)).collect();
    // (tag, type, count, bytes); the strip is found at the end
    let mut dir: Vec<(u16, u16, u32, Vec<u8>)> = vec![
        (254, 4, 1, le32(&[0])),
        (256, 4, 1, le32(&[w])),
        (257, 4, 1, le32(&[h])),
        (258, 3, 1, le16(&[16])),
        (259, 3, 1, le16(&[1])),
        (262, 3, 1, le16(&[32803])),
        (271, 2, 0, text("Pounce")),
        (272, 2, 0, text("Synthetic DNG")),
        (273, 4, 1, vec![]),
        (274, 3, 1, le16(&[1])),
        (277, 3, 1, le16(&[1])),
        (278, 4, 1, le32(&[h])),
        (279, 4, 1, le32(&[w * h * 2])),
        (284, 3, 1, le16(&[1])),
        (306, 2, 0, text(date)),
        (33421, 3, 2, le16(&[2, 2])),
        (33422, 1, 4, vec![0, 1, 1, 2]),
        (34665, 4, 1, vec![]),
        (50706, 1, 4, vec![1, 4, 0, 0]),
        (50707, 1, 4, vec![1, 1, 0, 0]),
        (50708, 2, 0, text("Pounce Synthetic DNG")),
        (50714, 3, 1, le16(&[BLACK as u16])),
        (50717, 4, 1, le32(&[WHITE as u32])),
        (50721, 10, 9, matrix),
        (50728, 5, 3, neutral),
        (50730, 10, 1, ratio(0.0)),
        (50778, 3, 1, le16(&[21])),
    ];
    dir.retain(|e| more.iter().all(|m| m.0 != e.0));
    dir.extend(more);
    dir.sort_by_key(|e| e.0);
    let exif: Vec<(u16, u16, u32, Vec<u8>)> = vec![(36867, 2, 0, text(date)), (34855, 3, 1, le16(&[100]))];
    let mut exif = exif;
    exif.extend(taken);
    exif.sort_by_key(|e| e.0);
    let size = |d: &[(u16, u16, u32, Vec<u8>)]| 2 + d.len() * 12 + 4;
    let exif_at = 8 + size(&dir);
    let mut blob_at = exif_at + size(&exif);
    let mut blob: Vec<u8> = vec![];
    let mut put = |d: &[(u16, u16, u32, Vec<u8>)], strip: &mut Option<usize>| -> Vec<u8> {
        let mut out = le16(&[d.len() as u16]);
        for (tag, kind, count, data) in d {
            let n = if *kind == 2 { data.len() as u32 } else { *count };
            out.extend(le16(&[*tag, *kind]));
            out.extend(le32(&[n]));
            let value = match tag {
                273 => {
                    *strip = Some(out.len());
                    vec![0; 4]
                }
                34665 => le32(&[exif_at as u32]),
                _ if data.len() <= 4 => {
                    let mut v = data.clone();
                    v.resize(4, 0);
                    v
                }
                _ => {
                    let at = blob_at as u32;
                    blob.extend(data);
                    blob_at += data.len();
                    if data.len() % 2 == 1 {
                        blob.push(0);
                        blob_at += 1;
                    }
                    le32(&[at])
                }
            };
            out.extend(value);
        }
        out.extend(le32(&[0]));
        out
    };
    let (mut strip, mut none) = (None, None);
    let mut main = put(&dir, &mut strip);
    let exif = put(&exif, &mut none);
    dir.clear();
    let data_at = (8 + main.len() + exif.len() + blob.len()) as u32;
    if let Some(s) = strip {
        main[s..s + 4].copy_from_slice(&data_at.to_le_bytes());
    }
    let mut f = b"II\x2a\0".to_vec();
    f.extend(8u32.to_le_bytes());
    for part in [main, exif, blob, px] {
        f.extend(part)
    }
    std::fs::write(path, f).unwrap()
}
/// Patches of a chart, four by two, in linear sRGB.
pub const CHART: [[f64; 3]; 8] = [
    [0.18, 0.18, 0.18],
    [0.9, 0.9, 0.9],
    [0.25, 0.025, 0.025],
    [0.03, 0.2, 0.03],
    [0.03, 0.03, 0.25],
    [0.4, 0.3, 0.05],
    [0.01, 0.01, 0.01],
    [0.36, 0.36, 0.36],
];
pub fn chart(x: u32, y: u32, w: u32, h: u32) -> [f64; 3] {
    CHART[((y * 2 / h).min(1) * 4 + (x * 4 / w).min(3)) as usize]
}
