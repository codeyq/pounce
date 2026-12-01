//! OpenEXR files of every kind, written here: the picture is known, and other programs read them too.
#![allow(dead_code)]
use half::f16;

#[derive(Clone, Debug)]
pub struct Ch { pub name: String, /// 0 whole numbers, 1 half, 2 float
    pub kind: u32, pub s: i32 }
pub fn ch(name: &str, kind: u32) -> Ch { Ch { name: name.into(), kind, s: 1 } }
pub struct Part<'a> {
    pub name: &'a str,
    pub compression: u8,
    /// x0, y0, x1, y1, the ends included.
    pub data: [i32; 4],
    pub display: [i32; 4],
    pub channels: Vec<Ch>,
    pub tiles: Option<(u32, u32)>,
    pub attrs: Vec<(&'static str, &'static str, Vec<u8>)>,
    /// Of a channel, at a place.
    pub value: Box<dyn Fn(&str, i32, i32) -> f32 + 'a>,
}
impl<'a> Part<'a> {
    pub fn new(w: i32, h: i32, compression: u8, channels: Vec<Ch>, value: impl Fn(&str, i32, i32) -> f32 + 'a) -> Part<'a> {
        Part { name: "", compression, data: [0, 0, w - 1, h - 1], display: [0, 0, w - 1, h - 1], channels, tiles: None, attrs: vec![], value: Box::new(value) }
    }
}
const LINES: [i32; 10] = [1, 1, 1, 16, 32, 16, 32, 32, 32, 256];
fn attr(o: &mut Vec<u8>, name: &str, kind: &str, d: &[u8]) {
    o.extend(name.as_bytes());
    o.push(0);
    o.extend(kind.as_bytes());
    o.push(0);
    o.extend((d.len() as u32).to_le_bytes());
    o.extend(d);
}
fn window(w: [i32; 4]) -> Vec<u8> { w.iter().flat_map(|v| v.to_le_bytes()).collect() }
/// A rectangle of a part: x0, y0, width, height.
type Area = [i32; 4];
fn areas(p: &Part) -> Vec<Area> {
    let [x0, y0, x1, y1] = p.data;
    let (w, h) = (x1 - x0 + 1, y1 - y0 + 1);
    match p.tiles {
        Some((tw, th)) => {
            let (tw, th) = (tw as i32, th as i32);
            (0..h).step_by(th as usize).flat_map(|y| (0..w).step_by(tw as usize).map(move |x| [x0 + x, y0 + y, tw.min(w - x), th.min(h - y)])).collect()
        }
        None => (0..h).step_by(LINES[p.compression as usize] as usize).map(|y| [x0, y0 + y, w, LINES[p.compression as usize].min(h - y)]).collect(),
    }
}
fn bytes(kind: u32, v: f32) -> Vec<u8> {
    match kind {
        0 => (v as u32).to_le_bytes().to_vec(),
        1 => f16::from_f32(v).to_le_bytes().to_vec(),
        _ => v.to_le_bytes().to_vec(),
    }
}
/// Of one channel, in lines: (how many a line, data).
fn plane(p: &Part, c: &Ch, a: Area) -> (usize, Vec<u8>) {
    let on = |v: i32| v.rem_euclid(c.s) == 0;
    let mut o = vec![];
    for y in (a[1]..a[1] + a[3]).filter(|y| on(*y)) {
        for x in (a[0]..a[0] + a[2]).filter(|x| on(*x)) {
            o.extend(bytes(c.kind, (p.value)(&c.name, x, y)));
        }
    }
    ((a[0]..a[0] + a[2]).filter(|x| on(*x)).count(), o)
}
fn by_lines(p: &Part, a: Area) -> Vec<u8> {
    let mut o = vec![];
    for y in a[1]..a[1] + a[3] {
        for c in p.channels.iter().filter(|c| y.rem_euclid(c.s) == 0) {
            o.extend((a[0]..a[0] + a[2]).filter(|x| x.rem_euclid(c.s) == 0).flat_map(|x| bytes(c.kind, (p.value)(&c.name, x, y))));
        }
    }
    o
}
fn predict(raw: &[u8]) -> Vec<u8> {
    let half = raw.len().div_ceil(2);
    let mut t = vec![0u8; raw.len()];
    raw.iter().enumerate().for_each(|(i, b)| t[if i % 2 == 0 { i / 2 } else { half + i / 2 }] = *b);
    for i in (1..t.len()).rev() {
        t[i] = t[i].wrapping_sub(t[i - 1]).wrapping_add(128);
    }
    t
}
fn runs(d: &[u8]) -> Vec<u8> {
    let mut o = vec![];
    let mut i = 0;
    while i < d.len() {
        let n = d[i..].iter().take(128).take_while(|b| **b == d[i]).count();
        if n >= 3 {
            o.extend([(n - 1) as u8, d[i]]);
            i += n;
            continue;
        }
        let from = i;
        while i < d.len() && i - from < 127 && !(i + 2 < d.len() && d[i] == d[i + 1] && d[i] == d[i + 2]) {
            i += 1;
        }
        o.push((-((i - from) as i32)) as i8 as u8);
        o.extend(&d[from..i]);
    }
    o
}
/// Bits, the highest of a byte first.
#[derive(Default)]
struct Bits { d: Vec<u8>, n: usize }
impl Bits {
    fn put(&mut self, v: u64, k: u32) {
        for i in (0..k).rev() {
            if self.n % 8 == 0 {
                self.d.push(0);
            }
            if v >> i & 1 == 1 {
                *self.d.last_mut().unwrap() |= 0x80 >> (self.n % 8);
            }
            self.n += 1;
        }
    }
}
pub fn huffman(v: &[u16]) -> Vec<u8> {
    if v.is_empty() {
        return vec![];
    }
    let mut freq = std::collections::BTreeMap::<u32, u64>::new();
    v.iter().for_each(|x| *freq.entry(*x as u32).or_default() += 1);
    let (from, to) = (*freq.keys().next().unwrap(), freq.keys().next_back().unwrap() + 1);
    // the symbol of runs
    freq.insert(to, 1);
    let mut heap: std::collections::BinaryHeap<_> = freq.iter().map(|(s, n)| std::cmp::Reverse((*n, vec![*s]))).collect();
    let mut len = vec![0u32; (to - from + 1) as usize];
    while heap.len() > 1 {
        let (a, b) = (heap.pop().unwrap().0, heap.pop().unwrap().0);
        let all = [a.1, b.1].concat();
        all.iter().for_each(|s| len[(s - from) as usize] += 1);
        heap.push(std::cmp::Reverse((a.0 + b.0, all)));
    }
    let mut n = [0u64; 59];
    len.iter().for_each(|l| n[*l as usize] += 1);
    n[0] = 0;
    let (mut code, mut first) = (0u64, [0u64; 59]);
    for l in (1..59).rev() {
        first[l] = code;
        code = (code + n[l]) >> 1;
    }
    let codes: Vec<(u64, u32)> = len.iter().map(|l| if *l == 0 { (0, 0) } else { first[*l as usize] += 1; (first[*l as usize] - 1, *l) }).collect();
    let mut t = Bits::default();
    let mut i = 0;
    while i < len.len() {
        let z = len[i..].iter().take_while(|l| **l == 0).count().min(255 + 6);
        if z >= 6 {
            t.put(63, 6);
            t.put(z as u64 - 6, 8);
            i += z;
        } else if z >= 2 {
            t.put(59 + z as u64 - 2, 6);
            i += z;
        } else {
            t.put(len[i] as u64, 6);
            i += 1;
        }
    }
    let mut b = Bits::default();
    let mut i = 0;
    while i < v.len() {
        let run = v[i..].iter().take(256).take_while(|x| **x == v[i]).count();
        let (c, l) = codes[(v[i] as u32 - from) as usize];
        b.put(c, l);
        let (rc, rl) = codes[(to - from) as usize];
        if run > 8 {
            b.put(rc, rl);
            b.put(run as u64 - 1, 8);
            i += run;
        } else {
            i += 1;
        }
    }
    [&from.to_le_bytes()[..], &to.to_le_bytes(), &(t.d.len() as u32).to_le_bytes(), &(b.n as u32).to_le_bytes(), &[0; 4], &t.d, &b.d].concat()
}
fn wavelet(v: &mut [u16], w: usize, step: usize, h: usize, line: usize, most: u16) {
    let pair = |a: u16, b: u16| -> (u16, u16) {
        if most < 1 << 14 {
            let (a, b) = (a as i16 as i32, b as i16 as i32);
            ((((a + b) >> 1) as i16) as u16, ((a - b) as i16) as u16)
        } else {
            let ao = (a as i32 + 0x8000) & 0xffff;
            let (mut m, d) = ((ao + b as i32) >> 1, ao - b as i32);
            if d < 0 {
                m = (m + 0x8000) & 0xffff;
            }
            (m as u16, (d & 0xffff) as u16)
        }
    };
    let (mut p, mut p2) = (1, 2);
    while p2 <= w.min(h) {
        let mut y = 0;
        while y + p2 <= h {
            let mut x = 0;
            while x + p2 <= w {
                let at = [y * line + x * step, y * line + (x + p) * step, (y + p) * line + x * step, (y + p) * line + (x + p) * step];
                let (a, b) = pair(v[at[0]], v[at[1]]);
                let (c, d) = pair(v[at[2]], v[at[3]]);
                (v[at[0]], v[at[2]]) = pair(a, c);
                (v[at[1]], v[at[3]]) = pair(b, d);
                x += p2;
            }
            if w & p != 0 {
                let (i, j) = (y * line + x * step, (y + p) * line + x * step);
                (v[i], v[j]) = pair(v[i], v[j]);
            }
            y += p2;
        }
        if h & p != 0 {
            let mut x = 0;
            while x + p2 <= w {
                let (i, j) = (y * line + x * step, y * line + (x + p) * step);
                (v[i], v[j]) = pair(v[i], v[j]);
                x += p2;
            }
        }
        p = p2;
        p2 <<= 1;
    }
}
fn words(v: &[u8]) -> Vec<u16> { v.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect() }
fn piz(p: &Part, a: Area) -> Vec<u8> {
    let planes: Vec<(usize, usize, Vec<u16>)> = p.channels.iter().map(|c| { let (w, d) = plane(p, c, a); (w, if c.kind == 1 { 1 } else { 2 }, words(&d)) }).collect();
    let mut there = vec![0u8; 8192];
    planes.iter().flat_map(|x| &x.2).for_each(|v| there[*v as usize >> 3] |= 1 << (v & 7));
    there[0] &= !1;
    let lo = there.iter().position(|b| *b != 0).unwrap_or(8191);
    let hi = there.iter().rposition(|b| *b != 0).unwrap_or(0);
    let mut lut = vec![0u16; 65536];
    let mut k = 0u32;
    for i in 0..65536usize {
        if i == 0 || there[i >> 3] >> (i & 7) & 1 == 1 {
            lut[i] = k as u16;
            k += 1;
        }
    }
    let most = (k - 1) as u16;
    let mut all = vec![];
    for (w, size, v) in &planes {
        let mut v: Vec<u16> = v.iter().map(|x| lut[*x as usize]).collect();
        let h = v.len() / (w * size).max(1);
        for j in 0..*size {
            wavelet(&mut v[j..], *w, *size, h, w * size, most);
        }
        all.extend(v);
    }
    let z = huffman(&all);
    [&(lo as u16).to_le_bytes()[..], &(hi as u16).to_le_bytes(), if lo <= hi { &there[lo..=hi] } else { &[] }, &(z.len() as u32).to_le_bytes(), &z].concat()
}
fn pxr24(p: &Part, a: Area, zlib: &dyn Fn(&[u8]) -> Vec<u8>) -> Vec<u8> {
    let mut o = vec![];
    for y in a[1]..a[1] + a[3] {
        for c in p.channels.iter().filter(|c| y.rem_euclid(c.s) == 0) {
            let v: Vec<u32> = (a[0]..a[0] + a[2])
                .filter(|x| x.rem_euclid(c.s) == 0)
                .map(|x| {
                    let b = bytes(c.kind, (p.value)(&c.name, x, y));
                    match c.kind { 1 => u16::from_le_bytes([b[0], b[1]]) as u32, 2 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) >> 8, _ => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) }
                })
                .collect();
            let d: Vec<u32> = v.iter().enumerate().map(|(i, x)| x.wrapping_sub(if i > 0 { v[i - 1] } else { 0 })).collect();
            for k in (0..match c.kind { 1 => 2, 2 => 3, _ => 4 }).rev() {
                o.extend(d.iter().map(|x| (x >> (k * 8)) as u8));
            }
        }
    }
    zlib(&o)
}
fn b44(p: &Part, a: Area, flat: bool) -> Vec<u8> {
    let mut o = vec![];
    for c in &p.channels {
        let (w, d) = plane(p, c, a);
        if c.kind != 1 {
            o.extend(d);
            continue;
        }
        let v = words(&d);
        let h = v.len() / w.max(1);
        for y in (0..h).step_by(4) {
            for x in (0..w).step_by(4) {
                let t: [i32; 16] = std::array::from_fn(|i| {
                    let s = v[(y + i / 4).min(h - 1) * w + (x + i % 4).min(w - 1)];
                    (if s & 0x7c00 == 0x7c00 { 0x8000 } else if s & 0x8000 != 0 { !s } else { s | 0x8000 }) as i32
                });
                let most = *t.iter().max().unwrap();
                let mut shift = 0;
                let (d, r) = loop {
                    let d: [i32; 16] = std::array::from_fn(|i| {
                        // rounded to the nearest, halves to even
                        let x = (most - t[i]) << 1;
                        let (a, s) = ((1 << shift) - 1, shift + 1);
                        (x + a + ((x >> s) & 1)) >> s
                    });
                    const OF: [(usize, usize); 15] = [(0, 4), (4, 8), (8, 12), (0, 1), (4, 5), (8, 9), (12, 13), (1, 2), (5, 6), (9, 10), (13, 14), (2, 3), (6, 7), (10, 11), (14, 15)];
                    let r: [i32; 15] = OF.map(|(x, y)| d[x] - d[y] + 0x20);
                    if r.iter().all(|x| (0..64).contains(x)) {
                        break (d, r);
                    }
                    shift += 1;
                };
                if flat && r.iter().all(|x| *x == 0x20) {
                    o.extend([(t[0] >> 8) as u8, t[0] as u8, 0xfc]);
                    continue;
                }
                let first = (most - (d[0] << shift)) as u16;
                let mut b = Bits::default();
                b.put(first as u64, 16);
                b.put(shift as u64, 6);
                r.iter().for_each(|x| b.put(*x as u64, 6));
                o.extend(b.d);
            }
        }
    }
    o
}
const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54,
    47, 55, 62, 63,
];
fn dct(v: [f32; 64]) -> [f32; 64] {
    let b = |k: usize, x: usize| if k == 0 { 0.125f32.sqrt() } else { 0.5 * ((2 * x + 1) as f32 * k as f32 * std::f32::consts::PI / 16.0).cos() };
    std::array::from_fn(|i| (0..64).map(|j| v[j] * b(i % 8, j % 8) * b(i / 8, j / 8)).sum())
}
fn nonlinear(x: f32) -> f32 {
    let a = x.abs();
    (if a <= 1.0 { a.powf(1.0 / 2.2) } else { a.ln() / 9.025_013f32.ln() + 1.0 }).copysign(x)
}
/// `deflate`: the coefficients are packed so, not with codes of Huffman.
fn dwa(p: &Part, a: Area, deflate: bool, zlib: &dyn Fn(&[u8]) -> Vec<u8>) -> Vec<u8> {
    let (mut ac, mut dc, mut rle, mut unknown) = (vec![], vec![], vec![], vec![]);
    let find = |n: &str| p.channels.iter().position(|c| c.name.rsplit('.').next() == Some(n) && c.kind != 0);
    let set = [find("R"), find("G"), find("B")];
    let mut coded = vec![false; p.channels.len()];
    let mut blocks = |of: &[usize]| {
        let planes: Vec<(usize, Vec<f32>)> = of
            .iter()
            .map(|k| {
                let c = Ch { kind: 2, ..p.channels[*k].clone() };
                let (w, d) = plane(p, &c, a);
                (w, d.as_chunks::<4>().0.iter().map(|b| nonlinear(f16::from_f32(f32::from_le_bytes(*b)).to_f32())).collect())
            })
            .collect();
        let w = planes[0].0;
        let h = planes[0].1.len() / w;
        let mut mine: Vec<Vec<u16>> = vec![vec![]; of.len()];
        for by in (0..h).step_by(8) {
            for bx in (0..w).step_by(8) {
                let mut v: Vec<[f32; 64]> = planes.iter().map(|(w, d)| std::array::from_fn(|i| d[(by + i / 8).min(h - 1) * w + (bx + i % 8).min(w - 1)])).collect();
                if v.len() == 3 {
                    for i in 0..64 {
                        let (r, g, b) = (v[0][i], v[1][i], v[2][i]);
                        (v[0][i], v[1][i], v[2][i]) = (0.2126 * r + 0.7152 * g + 0.0722 * b, -0.1146 * r - 0.3854 * g + 0.5 * b, 0.5 * r - 0.4542 * g - 0.0458 * b);
                    }
                }
                for (k, v) in v.into_iter().enumerate() {
                    let c = dct(v);
                    let z: [u16; 64] = std::array::from_fn(|i| if i > 0 && c[ZIGZAG[i]].abs() < 0.004 { 0 } else { f16::from_f32(c[ZIGZAG[i]]).to_bits() });
                    mine[k].push(z[0]);
                    let mut i = 1;
                    while i < 64 {
                        let n = z[i..].iter().take_while(|x| **x == 0).count();
                        if n + i == 64 {
                            ac.push(0xff00u16);
                            break;
                        } else if n > 1 {
                            ac.push(0xff00 | n as u16);
                            i += n;
                        } else {
                            ac.push(z[i]);
                            i += 1;
                        }
                    }
                }
            }
        }
        dc.extend(mine.concat());
    };
    if let [Some(r), Some(g), Some(b)] = set {
        blocks(&[r, g, b]);
        [r, g, b].iter().for_each(|k| coded[*k] = true);
    }
    let lossy = |c: &Ch| c.kind != 0 && c.name.ends_with('Y');
    for (k, c) in p.channels.iter().enumerate().filter(|x| !coded[x.0]) {
        if lossy(c) {
            blocks(&[k]);
            continue;
        }
        let (_, d) = plane(p, c, a);
        if c.name.ends_with('A') {
            let n = if c.kind == 1 { 2 } else { 4 };
            (0..n).for_each(|j| rle.extend(d.iter().skip(j).step_by(n)));
        } else {
            unknown.extend(d);
        }
    }
    let le = |v: &[u16]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let ac_z = if ac.is_empty() { vec![] } else if deflate { zlib(&le(&ac)) } else { huffman(&ac) };
    let dc_z = if dc.is_empty() { vec![] } else { zlib(&predict(&le(&dc))) };
    let rr = runs(&rle);
    let rle_z = if rle.is_empty() { vec![] } else { zlib(&rr) };
    let unknown_z = if unknown.is_empty() { vec![] } else { zlib(&unknown) };
    let mut rules = vec![];
    let mut rule = |s: &str, csc: u8, scheme: u8, kinds: &[u8]| {
        for k in kinds {
            rules.extend(s.as_bytes());
            rules.extend([0, csc << 4 | scheme << 2, *k]);
        }
    };
    rule("R", 1, 1, &[1, 2]);
    rule("G", 2, 1, &[1, 2]);
    rule("B", 3, 1, &[1, 2]);
    rule("Y", 0, 1, &[1, 2]);
    rule("A", 0, 2, &[0, 1, 2]);
    let head = [2, unknown.len(), unknown_z.len(), ac_z.len(), dc_z.len(), rle_z.len(), rr.len(), rle.len(), ac.len(), dc.len(), deflate as usize];
    let mut o: Vec<u8> = head.iter().flat_map(|v| (*v as u64).to_le_bytes()).collect();
    o.extend((rules.len() as u16 + 2).to_le_bytes());
    o.extend(rules);
    [o, unknown_z, ac_z, dc_z, rle_z].concat()
}
/// The whole file. `deflate`: how DWA packs its coefficients; `zlib` of somebody's.
pub fn file(parts: &[Part], deflate: bool, zlib: &dyn Fn(&[u8]) -> Vec<u8>) -> Vec<u8> {
    let multi = parts.len() > 1;
    let tiled = !multi && parts[0].tiles.is_some();
    let mut o = vec![0x76, 0x2f, 0x31, 0x01];
    o.extend((2u32 | if multi { 0x1000 } else { 0 } | if tiled { 0x200 } else { 0 }).to_le_bytes());
    let mut sorted: Vec<Vec<Ch>> = vec![];
    for p in parts {
        let mut c = p.channels.clone();
        c.sort_by(|a, b| a.name.cmp(&b.name));
        let mut list = vec![];
        for c in &c {
            list.extend(c.name.as_bytes());
            list.push(0);
            [c.kind, 0, c.s as u32, c.s as u32].iter().for_each(|v| list.extend(v.to_le_bytes()));
        }
        list.push(0);
        attr(&mut o, "channels", "chlist", &list);
        attr(&mut o, "compression", "compression", &[p.compression]);
        attr(&mut o, "dataWindow", "box2i", &window(p.data));
        attr(&mut o, "displayWindow", "box2i", &window(p.display));
        attr(&mut o, "lineOrder", "lineOrder", &[0]);
        attr(&mut o, "pixelAspectRatio", "float", &1f32.to_le_bytes());
        attr(&mut o, "screenWindowCenter", "v2f", &[0; 8]);
        attr(&mut o, "screenWindowWidth", "float", &1f32.to_le_bytes());
        if let Some((w, h)) = p.tiles {
            attr(&mut o, "tiles", "tiledesc", &[&w.to_le_bytes()[..], &h.to_le_bytes(), &[0]].concat());
        }
        if multi {
            attr(&mut o, "name", "string", p.name.as_bytes());
            attr(&mut o, "type", "string", if p.tiles.is_some() { b"tiledimage" } else { b"scanlineimage" });
            attr(&mut o, "chunkCount", "int", &(areas(p).len() as u32).to_le_bytes());
        }
        p.attrs.iter().for_each(|(n, k, d)| attr(&mut o, n, k, d));
        o.push(0);
        sorted.push(c);
    }
    if multi {
        o.push(0);
    }
    let mut body: Vec<Vec<u8>> = vec![];
    for (i, p) in parts.iter().enumerate() {
        let q = Part { channels: sorted[i].clone(), name: p.name, compression: p.compression, data: p.data, display: p.display, tiles: p.tiles, attrs: vec![], value: Box::new(|n, x, y| (p.value)(n, x, y)) };
        for a in areas(&q) {
            let raw = by_lines(&q, a);
            let z = match q.compression {
                0 => raw.clone(),
                1 => runs(&predict(&raw)),
                2 | 3 => zlib(&predict(&raw)),
                4 => piz(&q, a),
                5 => pxr24(&q, a, zlib),
                6 | 7 => b44(&q, a, q.compression == 7),
                _ => dwa(&q, a, deflate, zlib),
            };
            let d = if z.len() >= raw.len() { raw } else { z };
            let mut b = vec![];
            if multi {
                b.extend((i as u32).to_le_bytes());
            }
            match q.tiles {
                Some((tw, th)) => [(a[0] - q.data[0]) / tw as i32, (a[1] - q.data[1]) / th as i32, 0, 0].iter().for_each(|v| b.extend(v.to_le_bytes())),
                None => b.extend(a[1].to_le_bytes()),
            }
            b.extend((d.len() as u32).to_le_bytes());
            b.extend(d);
            body.push(b);
        }
    }
    let mut at = (o.len() + body.len() * 8) as u64;
    for b in &body {
        o.extend(at.to_le_bytes());
        at += b.len() as u64;
    }
    body.iter().for_each(|b| o.extend(b));
    o
}
