//! Pictures as another program writes them: nothing of these bytes comes from Pounce.
#![allow(dead_code)]

fn crc32(d: &[u8]) -> u32 {
    !d.iter().fold(!0u32, |c, b| (0..8).fold(c ^ *b as u32, |c, _| if c & 1 != 0 { c >> 1 ^ 0xedb8_8320 } else { c >> 1 }))
}
/// zlib with stored blocks.
fn zlib(d: &[u8]) -> Vec<u8> {
    let mut o = vec![0x78, 0x01];
    let mut parts = d.chunks(65535).peekable();
    while let Some(p) = parts.next() {
        o.push(parts.peek().is_none() as u8);
        o.extend((p.len() as u16).to_le_bytes());
        o.extend((!(p.len() as u16)).to_le_bytes());
        o.extend(p);
    }
    let (a, b) = d.iter().fold((1u32, 0u32), |(a, b), x| ((a + *x as u32) % 65521, (b + (a + *x as u32) % 65521) % 65521));
    o.extend((b << 16 | a).to_be_bytes());
    o
}
fn chunk(t: &[u8; 4], d: &[u8]) -> Vec<u8> {
    let body = [&t[..], d].concat();
    [&(d.len() as u32).to_be_bytes()[..], &body, &crc32(&body).to_be_bytes()].concat()
}
/// 16-bit RGB with a profile.
pub fn png16(w: u32, h: u32, px: &[[f64; 3]], icc: &[u8]) -> Vec<u8> {
    let code = |v: f64| (v.clamp(0.0, 1.0) * 65535.0).round() as u16;
    let rows: Vec<u8> = px.chunks(w as usize).flat_map(|r| std::iter::once(0u8).chain(r.iter().flatten().flat_map(|v| code(*v).to_be_bytes())).collect::<Vec<u8>>()).collect();
    let head = [&w.to_be_bytes()[..], &h.to_be_bytes(), &[16, 2, 0, 0, 0]].concat();
    let profile = [b"profile\0\0".as_slice(), &zlib(icc)].concat();
    [b"\x89PNG\r\n\x1a\n".to_vec(), chunk(b"IHDR", &head), chunk(b"iCCP", &profile), chunk(b"IDAT", &zlib(&rows)), chunk(b"IEND", &[])].concat()
}
/// 16-bit RGB TIFF, little-endian, not compressed, with a profile (tag 34675).
pub fn tiff16(w: u32, h: u32, px: &[[f64; 3]], icc: &[u8]) -> Vec<u8> {
    let code = |v: f64| (v.clamp(0.0, 1.0) * 65535.0).round() as u16;
    let data: Vec<u8> = px.iter().flatten().flat_map(|v| code(*v).to_le_bytes()).collect();
    let (n, at) = (11u16, 8 + 2 + 11 * 12 + 4);
    let (bits, strip) = (at, at + 6);
    let profile = strip + data.len();
    let e = |tag: u16, ty: u16, count: u32, v: u32| [&tag.to_le_bytes()[..], &ty.to_le_bytes(), &count.to_le_bytes(), &v.to_le_bytes()].concat();
    let mut o = [b"II*\0".as_slice(), &8u32.to_le_bytes(), &n.to_le_bytes()].concat();
    for x in [
        e(256, 4, 1, w),
        e(257, 4, 1, h),
        e(258, 3, 3, bits as u32),
        e(259, 3, 1, 1),
        e(262, 3, 1, 2),
        e(273, 4, 1, strip as u32),
        e(277, 3, 1, 3),
        e(278, 4, 1, h),
        e(279, 4, 1, data.len() as u32),
        e(284, 3, 1, 1),
        e(34675, 7, icc.len() as u32, profile as u32),
    ] {
        o.extend(x)
    }
    o.extend(0u32.to_le_bytes());
    o.extend([16u16, 16, 16].iter().flat_map(|v| v.to_le_bytes()));
    o.extend(data);
    o.extend(icc);
    o
}
/// A profile that macOS itself has.
pub fn system_profile(name: &str) -> Vec<u8> {
    std::fs::read(format!("/System/Library/ColorSync/Profiles/{name}.icc")).unwrap_or_else(|e| panic!("{name}: {e}"))
}

// ------------------------------------------------------------------ the mathematics of profiles, written down here once more
pub type M3 = [[f64; 3]; 3];
pub fn mul(a: &M3, b: &M3) -> M3 {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}
pub fn apply(a: &M3, v: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| (0..3).map(|k| a[i][k] * v[k]).sum())
}
pub fn inverse(m: &M3) -> M3 {
    let c = |r: usize, s: usize| {
        let (a, b, x, y) = ((r + 1) % 3, (r + 2) % 3, (s + 1) % 3, (s + 2) % 3);
        m[a][x] * m[b][y] - m[a][y] * m[b][x]
    };
    let det: f64 = (0..3).map(|s| m[0][s] * c(0, s)).sum();
    std::array::from_fn(|i| std::array::from_fn(|j| c(j, i) / det))
}
const D65: (f64, f64) = (0.3127, 0.3290);
/// Of profiles (ICC.1:2022, 7.2.16).
const D50: [f64; 3] = [0.9642, 1.0, 0.8249];
fn big(x: f64, y: f64) -> [f64; 3] {
    [x / y, 1.0, (1.0 - x - y) / y]
}
/// Linear light of these primaries (white D65) to XYZ under D50, adapted by Bradford.
pub fn to_d50(p: [(f64, f64); 3]) -> M3 {
    let cols = p.map(|(x, y)| big(x, y));
    let m: M3 = std::array::from_fn(|i| std::array::from_fn(|j| cols[j][i]));
    let s = apply(&inverse(&m), big(D65.0, D65.1));
    let m: M3 = std::array::from_fn(|i| std::array::from_fn(|j| m[i][j] * s[j]));
    let b: M3 = [[0.8951, 0.2664, -0.1614], [-0.7502, 1.7135, 0.0367], [0.0389, -0.0685, 1.0296]];
    let (from, to) = (apply(&b, big(D65.0, D65.1)), apply(&b, D50));
    let k: M3 = std::array::from_fn(|i| std::array::from_fn(|j| if i == j { to[i] / from[i] } else { 0.0 }));
    mul(&mul(&inverse(&b), &mul(&k, &b)), &m)
}
pub const SRGB: [(f64, f64); 3] = [(0.64, 0.33), (0.30, 0.60), (0.15, 0.06)];
pub const P3: [(f64, f64); 3] = [(0.68, 0.32), (0.265, 0.69), (0.15, 0.06)];
pub const ADOBE: [(f64, f64); 3] = [(0.64, 0.33), (0.21, 0.71), (0.15, 0.06)];
pub const BT2020: [(f64, f64); 3] = [(0.708, 0.292), (0.170, 0.797), (0.131, 0.046)];
/// No standard has these.
pub const OWN: [(f64, f64); 3] = [(0.665, 0.318), (0.262, 0.651), (0.148, 0.052)];
/// ROMM RGB, which photographers call ProPhoto: its white is that of profiles.
pub fn romm() -> M3 {
    let cols = [(0.7347, 0.2653), (0.1596, 0.8404), (0.0366, 0.0001)].map(|(x, y)| big(x, y));
    let m: M3 = std::array::from_fn(|i| std::array::from_fn(|j| cols[j][i]));
    let s = apply(&inverse(&m), D50);
    std::array::from_fn(|i| std::array::from_fn(|j| m[i][j] * s[j]))
}
pub fn srgb_light(v: f64) -> f64 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}
pub fn srgb_code(v: f64) -> f64 {
    if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}
/// What a picture has to hold so that it is this colour of sRGB.
pub fn in_space(p: [(f64, f64); 3], code: impl Fn(f64) -> f64, srgb: [f64; 3]) -> [f64; 3] {
    apply(&inverse(&to_d50(p)), apply(&to_d50(SRGB), srgb.map(srgb_light))).map(code)
}
/// A profile (version 2, display, matrix and one gamma) of primaries.
pub fn profile(p: [(f64, f64); 3], gamma: f64, name: &str) -> Vec<u8> {
    let fixed = |v: f64| ((v * 65536.0).round() as i32).to_be_bytes();
    let xyz = |v: [f64; 3]| [b"XYZ \0\0\0\0".to_vec(), v.map(fixed).concat()].concat();
    let m = to_d50(p);
    let col = |j: usize| xyz([m[0][j], m[1][j], m[2][j]]);
    let desc = [b"desc\0\0\0\0".as_slice(), &(name.len() as u32 + 1).to_be_bytes(), name.as_bytes(), &[0; 1 + 4 + 4 + 2 + 1 + 67]].concat();
    let curve = [b"curv\0\0\0\0".as_slice(), &1u32.to_be_bytes(), &((gamma * 256.0).round() as u16).to_be_bytes(), &[0, 0]].concat();
    let tags: Vec<(&[u8; 4], Vec<u8>)> = vec![
        (b"desc", desc),
        (b"cprt", b"text\0\0\0\0none\0\0\0\0".to_vec()),
        (b"wtpt", xyz(D50)),
        (b"rXYZ", col(0)),
        (b"gXYZ", col(1)),
        (b"bXYZ", col(2)),
        (b"rTRC", curve.clone()),
        (b"gTRC", curve.clone()),
        (b"bTRC", curve),
    ];
    let mut at = 128 + 4 + tags.len() * 12;
    let (mut table, mut data) = ((tags.len() as u32).to_be_bytes().to_vec(), vec![]);
    for (t, d) in &tags {
        table.extend([&t[..], &(at as u32).to_be_bytes(), &(d.len() as u32).to_be_bytes()].concat());
        data.extend(d);
        data.resize(data.len().next_multiple_of(4), 0);
        at = 128 + 4 + tags.len() * 12 + data.len();
    }
    let size = (128 + table.len() + data.len()) as u32;
    let mut head = vec![0u8; 128];
    head[0..4].copy_from_slice(&size.to_be_bytes());
    head[8..12].copy_from_slice(&0x0210_0000u32.to_be_bytes());
    head[12..24].copy_from_slice(b"mntrRGB XYZ ");
    head[24..36].copy_from_slice(&[7, 0xea, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0]);
    head[36..40].copy_from_slice(b"acsp");
    head[68..80].copy_from_slice(&D50.map(fixed).concat());
    [head, table, data].concat()
}
