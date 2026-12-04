//! Frames of films of a sensor (CinemaDNG) whose light is known: every packing, lossless JPEG of every predictor, strips and tiles, both byte orders.
#![allow(dead_code)]
use std::path::Path;

/// Response of the sensor to neutral light (red, green, blue).
pub const NEUTRAL: [f64; 3] = [0.5, 1.0, 0.7];
/// Linear sRGB of XYZ (D65): IEC 61966-2-1.
const M: [f64; 9] = [3.2404542, -1.5371385, -0.4985314, -0.9692660, 1.8760108, 0.0415560, 0.0556434, -0.2040259, 1.0572252];
/// Balanced sensor to XYZ of D50: sRGB, adapted by Bradford.
const FORWARD: [f64; 9] = [0.4360747, 0.3850649, 0.1430804, 0.2225045, 0.7168786, 0.0606169, 0.0139322, 0.0971045, 0.7141733];
#[derive(Clone)]
pub struct Form {
    pub bits: u32,
    /// 0: uncompressed; 1 to 7: lossless JPEG of this predictor.
    pub jpeg: u8,
    /// Shape of the JPEG: 0 as the piece, 1 two components beside each other, 2 two rows as two components.
    pub shape: u8,
    pub tile: Option<(u32, u32)>,
    /// Rows of a strip, 0: all.
    pub strip: u32,
    pub big: bool,
    pub pattern: [u8; 4],
    pub black: [u16; 4],
    /// Codes are square roots, and a table says what they stand for.
    pub curve: bool,
    /// A forward matrix.
    pub forward: bool,
    /// Two calibrations, of which the one of the light counts.
    pub two: bool,
    /// Sensels that are not exposed: left, top, right, bottom.
    pub mask: [u32; 4],
    /// The JPEG begins anew with every so many rows.
    pub restart: u32,
    pub rate: (i32, i32),
}
pub const PLAIN: Form =
    Form { bits: 16, jpeg: 0, shape: 0, tile: None, strip: 0, big: false, pattern: [0, 1, 1, 2], black: [512; 4], curve: false, forward: false, two: false, mask: [0; 4], restart: 0, rate: (24, 1) };
/// What the sensels of the stored picture say, before any packing.
pub fn codes(f: &Form, w: u32, h: u32, light: &dyn Fn(u32, u32) -> [f64; 3]) -> Vec<u16> {
    let full = ((1u32 << f.bits) - 1) as f64;
    let [l, t, r, b] = f.mask;
    let mut v = vec![];
    for y in 0..h + t + b {
        for x in 0..w + l + r {
            let inside = x >= l && y >= t && x < l + w && y < t + h;
            if !inside {
                v.push((full * 0.7) as u16);
                continue;
            }
            let (x, y) = (x - l, y - t);
            let c = f.pattern[((y & 1) * 2 + (x & 1)) as usize] as usize;
            let s = (light(x, y)[c] * NEUTRAL[c]).clamp(0.0, 1.0);
            let black = f.black[((y & 1) * 2 + (x & 1)) as usize] as f64;
            let most = *f.black.iter().max().unwrap() as f64;
            let white = if f.curve { 65535.0 } else { full };
            // (what white is above the highest black is so for every sensel)
            let linear = black + s * (white - most);
            v.push(if f.curve { ((linear / 65535.0).sqrt() * full).round() } else { linear.round() }.clamp(0.0, full) as u16)
        }
    }
    v
}
fn packed(f: &Form, v: &[u16], w: usize) -> Vec<u8> {
    let mut out = vec![];
    for row in v.chunks(w) {
        match f.bits {
            8 => out.extend(row.iter().map(|v| *v as u8)),
            16 => row.iter().for_each(|v| out.extend(if f.big { v.to_be_bytes() } else { v.to_le_bytes() })),
            n => {
                let (mut acc, mut have) = (0u32, 0);
                for v in row {
                    acc = acc << n | *v as u32;
                    have += n;
                    while have >= 8 {
                        have -= 8;
                        out.push((acc >> have) as u8);
                        acc &= (1 << have) - 1;
                    }
                }
                if have > 0 {
                    out.push((acc << (8 - have)) as u8)
                }
            }
        }
    }
    out
}
/// Lossless JPEG (T.81, annex H). Every category has a code of five bits.
pub fn jpeg(v: &[u16], (w, h, nf): (usize, usize, usize), bits: u32, predictor: u8, restart: usize) -> Vec<u8> {
    assert_eq!(v.len(), w * h * nf);
    let mut o = vec![0xff, 0xd8, 0xff, 0xc4, 0, 36, 0];
    o.extend([0, 0, 0, 0, 17, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    o.extend(0..17u8);
    o.extend([0xff, 0xc3, 0, 8 + 3 * nf as u8, bits as u8]);
    o.extend((h as u16).to_be_bytes());
    o.extend((w as u16).to_be_bytes());
    o.push(nf as u8);
    (0..nf as u8).for_each(|c| o.extend([c, 0x11, 0]));
    if restart > 0 {
        o.extend([0xff, 0xdd, 0, 4]);
        o.extend(((w * restart) as u16).to_be_bytes());
    }
    o.extend([0xff, 0xda, 0, 6 + 2 * nf as u8, nf as u8]);
    (0..nf as u8).for_each(|c| o.extend([c, 0]));
    o.extend([predictor, 0, 0]);
    let (mut acc, mut have) = (0u64, 0u32);
    let mut put = |o: &mut Vec<u8>, v: u32, n: u32, end: bool| {
        acc = acc << n | v as u64;
        have += n;
        if end && have % 8 > 0 {
            let more = 8 - have % 8;
            acc = acc << more | ((1 << more) - 1);
            have += more;
        }
        while have >= 8 {
            have -= 8;
            let b = (acc >> have) as u8;
            o.push(b);
            if b == 255 {
                o.push(0)
            }
            acc &= (1 << have) - 1;
        }
    };
    let long = w * nf;
    for y in 0..h {
        let fresh = y == 0 || restart > 0 && y % restart == 0;
        if fresh && y > 0 {
            put(&mut o, 0, 0, true);
            o.extend([0xff, 0xd0 + ((y / restart - 1) % 8) as u8]);
        }
        for k in 0..long {
            let at = |y: usize, k: usize| v[y * long + k] as i32;
            let p = if k < nf {
                if fresh { 1 << (bits - 1) } else { at(y - 1, k) }
            } else if fresh {
                at(y, k - nf)
            } else {
                let (a, u, l) = (at(y, k - nf), at(y - 1, k), at(y - 1, k - nf));
                match predictor {
                    1 => a,
                    2 => u,
                    3 => l,
                    4 => a + u - l,
                    5 => a + ((u - l) >> 1),
                    6 => u + ((a - l) >> 1),
                    _ => (a + u) >> 1,
                }
            };
            // (modulo 65536: H.1.2.1)
            let d = (at(y, k) - p) as i16 as i32;
            let cat = if d == -32768 { 16 } else { 32 - d.unsigned_abs().leading_zeros() };
            put(&mut o, cat, 5, false);
            if (1..16).contains(&cat) {
                put(&mut o, (if d < 0 { d - 1 } else { d }) as u32 & ((1 << cat) - 1), cat, false);
            }
        }
    }
    put(&mut o, 0, 0, true);
    o.extend([0xff, 0xd9]);
    o
}
struct Tags {
    big: bool,
    list: Vec<(u16, u16, u32, Vec<u8>)>,
}
impl Tags {
    fn b16(&self, v: u16) -> [u8; 2] {
        if self.big { v.to_be_bytes() } else { v.to_le_bytes() }
    }
    fn b32(&self, v: u32) -> [u8; 4] {
        if self.big { v.to_be_bytes() } else { v.to_le_bytes() }
    }
    fn bytes(&mut self, tag: u16, v: &[u8]) {
        self.list.push((tag, 1, v.len() as u32, v.to_vec()))
    }
    fn short(&mut self, tag: u16, v: &[u16]) {
        let d = v.iter().flat_map(|v| self.b16(*v)).collect();
        self.list.push((tag, 3, v.len() as u32, d))
    }
    fn long(&mut self, tag: u16, v: &[u32]) {
        let d = v.iter().flat_map(|v| self.b32(*v)).collect();
        self.list.push((tag, 4, v.len() as u32, d))
    }
    fn text(&mut self, tag: u16, v: &str) {
        self.list.push((tag, 2, v.len() as u32 + 1, [v.as_bytes(), &[0]].concat()))
    }
    fn ratio(&mut self, tag: u16, kind: u16, v: &[f64]) {
        let d = v.iter().flat_map(|v| [self.b32((v * 1e6).round() as i32 as u32), self.b32(1_000_000)].concat()).collect();
        self.list.push((tag, kind, v.len() as u32, d))
    }
}
/// The file of frame `n`; its timecode begins at 10:00:00:00.
pub fn file(f: &Form, w: u32, h: u32, n: u32, light: &dyn Fn(u32, u32) -> [f64; 3]) -> Vec<u8> {
    let v = codes(f, w, h, light);
    let [l, t, r, b] = f.mask;
    let (sw, sh) = (w + l + r, h + t + b);
    let (pw, ph) = f.tile.unwrap_or((sw, if f.strip > 0 { f.strip } else { sh }));
    let mut pieces: Vec<Vec<u8>> = vec![];
    for py in 0..sh.div_ceil(ph) {
        for px in 0..sw.div_ceil(pw) {
            // (a tile is always whole; a strip is as high as there are rows)
            let rows = if f.tile.is_some() { ph } else { ph.min(sh - py * ph) };
            let mut q = vec![0u16; (pw * rows) as usize];
            for y in 0..rows {
                for x in 0..pw {
                    let (sx, sy) = ((px * pw + x).min(sw - 1), (py * ph + y).min(sh - 1));
                    q[(y * pw + x) as usize] = v[(sy * sw + sx) as usize];
                }
            }
            pieces.push(match f.jpeg {
                0 => packed(f, &q, pw as usize),
                p => {
                    let (pw, rows) = (pw as usize, rows as usize);
                    let shape = match f.shape {
                        0 => (pw, rows, 1),
                        1 => (pw / 2, rows, 2),
                        _ => (pw, rows / 2, 2),
                    };
                    jpeg(&q, shape, f.bits, p, f.restart as usize)
                }
            });
        }
    }
    let mut g = Tags { big: f.big, list: vec![] };
    let full = (1u32 << f.bits) - 1;
    g.long(254, &[0]);
    g.long(256, &[sw]);
    g.long(257, &[sh]);
    g.short(258, &[f.bits as u16]);
    g.short(259, &[if f.jpeg > 0 { 7 } else { 1 }]);
    g.short(262, &[32803]);
    g.text(271, "Pounce");
    g.text(272, "Synthetic film");
    g.short(274, &[1]);
    g.short(277, &[1]);
    g.short(284, &[1]);
    g.text(306, "2026:12:01 10:00:00");
    let sizes: Vec<u32> = pieces.iter().map(|p| p.len() as u32).collect();
    let (at, len) = if f.tile.is_some() { (324, 325) } else { (273, 279) };
    if let Some((a, b)) = f.tile {
        g.long(322, &[a]);
        g.long(323, &[b]);
    } else {
        g.long(278, &[ph]);
    }
    g.long(at, &vec![0; pieces.len()]);
    g.long(len, &sizes);
    g.short(33421, &[2, 2]);
    g.bytes(33422, &f.pattern);
    g.short(34855, &[800]);
    g.bytes(50706, &[1, 3, 0, 0]);
    g.bytes(50707, &[1, 1, 0, 0]);
    g.text(50708, "Pounce Synthetic film");
    if f.curve {
        g.short(50712, &(0..=full).map(|i| (65535.0 * (i as f64 / full as f64).powi(2)).round() as u16).collect::<Vec<_>>());
    }
    g.short(50713, &[2, 2]);
    g.short(50714, &f.black);
    g.long(50717, &[if f.curve { 65535 } else { full }]);
    let own: Vec<f64> = (0..9).map(|i| M[i] * NEUTRAL[i / 3]).collect();
    if f.two {
        // of the lamp: a matrix that mixes the colours
        let other: Vec<f64> = (0..9).map(|i| own[(i + 3) % 9]).collect();
        g.ratio(50721, 10, &other);
        g.ratio(50722, 10, &own);
        g.short(50778, &[17]);
        g.short(50779, &[21]);
        if f.forward {
            g.ratio(50964, 10, &FORWARD.iter().rev().copied().collect::<Vec<_>>());
            g.ratio(50965, 10, &FORWARD);
        }
    } else {
        g.ratio(50721, 10, &own);
        g.short(50778, &[21]);
        if f.forward {
            g.ratio(50964, 10, &FORWARD);
        }
    }
    g.ratio(50728, 5, &NEUTRAL);
    g.ratio(50730, 10, &[0.0]);
    if f.mask != [0; 4] {
        g.long(50829, &[t, l, t + h, l + w]);
    }
    let rate = (f.rate.0 as f64 / f.rate.1 as f64).round() as u32;
    let bcd = |v: u32| ((v / 10) << 4 | v % 10) as u8;
    g.bytes(51043, &[bcd(n % rate), bcd(n / rate % 60), bcd(n / rate / 60), 0x10, 0, 0, 0, 0]);
    let d = [g.b32(f.rate.0 as u32), g.b32(f.rate.1 as u32)].concat();
    g.list.push((51044, 10, 1, d));
    g.text(51081, "A001");
    g.list.sort_by_key(|e| e.0);
    let dir = 8 + 2 + g.list.len() * 12 + 4;
    let mut blob_at = dir;
    for e in &g.list {
        if e.3.len() > 4 {
            blob_at += e.3.len().next_multiple_of(2)
        }
    }
    // where the pieces lie
    let mut place = blob_at as u32;
    let places: Vec<u8> = pieces
        .iter()
        .flat_map(|p| {
            let at = place;
            place += p.len() as u32;
            g.b32(at)
        })
        .collect();
    g.list.iter_mut().find(|e| e.0 == at).unwrap().3 = places;
    let mut out = if f.big { b"MM\0\x2a".to_vec() } else { b"II\x2a\0".to_vec() };
    out.extend(g.b32(8));
    out.extend(g.b16(g.list.len() as u16));
    let (mut blob, mut at) = (vec![], dir);
    for (tag, kind, count, d) in &g.list {
        out.extend(g.b16(*tag));
        out.extend(g.b16(*kind));
        out.extend(g.b32(*count));
        if d.len() <= 4 {
            let mut v = d.clone();
            v.resize(4, 0);
            out.extend(v)
        } else {
            out.extend(g.b32(at as u32));
            blob.extend(d);
            blob.resize(blob.len().next_multiple_of(2), 0);
            at += d.len().next_multiple_of(2);
        }
    }
    out.extend(g.b32(0));
    out.extend(blob);
    pieces.iter().for_each(|p| out.extend(p));
    out
}
/// A film of `n` frames; the path of its first one.
pub fn film(dir: &Path, name: &str, f: &Form, w: u32, h: u32, n: u32, light: impl Fn(u32, u32, u32) -> [f64; 3]) -> std::path::PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    for i in 0..n {
        std::fs::write(dir.join(format!("{name}_{i:06}.dng")), file(f, w, h, i, &|x, y| light(i, x, y))).unwrap();
    }
    dir.join(format!("{name}_000000.dng"))
}
