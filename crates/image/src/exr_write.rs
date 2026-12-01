//! Packing of OpenEXR chunks: what `exr` reads.
use crate::exr::{Compression, Kind};

/// The values of a channel in a chunk: lines one after the other, little-endian.
pub struct Plane {
    pub name: String,
    pub kind: Kind,
    pub data: Vec<u8>,
}
/// Makes a zlib stream.
pub type Deflate<'a> = dyn Fn(&[u8]) -> Vec<u8> + Sync + 'a;

fn size(k: Kind) -> usize { if k == Kind::Half { 2 } else { 4 } }
/// A chunk of `w` by `h`, as a file has it; channels in the order of their names.
pub fn pack(c: Compression, planes: &[Plane], w: usize, h: usize, zlib: &Deflate) -> Vec<u8> {
    let mut raw = Vec::with_capacity(planes.iter().map(|p| p.data.len()).sum());
    for y in 0..h {
        for p in planes {
            let n = w * size(p.kind);
            raw.extend_from_slice(&p.data[y * n..(y + 1) * n]);
        }
    }
    let small = match c {
        Compression::None => None,
        Compression::Rle => Some(runs(&predicted(&raw))),
        Compression::Zip | Compression::Zips => Some(zlib(&predicted(&raw))),
        Compression::Piz => Some(piz(planes, w, h)),
        Compression::Dwaa | Compression::Dwab => Some(dwa(planes, w, h, zlib)),
        // (nothing writes these)
        Compression::Pxr24 | Compression::B44 | Compression::B44a => None,
    };
    small.filter(|z| z.len() < raw.len()).unwrap_or(raw)
}
/// The halves of words apart from each other, and differences of bytes.
fn predicted(raw: &[u8]) -> Vec<u8> {
    let half = raw.len().div_ceil(2);
    let mut t = vec![0u8; raw.len()];
    for (i, b) in raw.iter().enumerate() {
        t[if i % 2 == 0 { i / 2 } else { half + i / 2 }] = *b;
    }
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
struct Bits { d: Vec<u8>, acc: u64, n: u32, total: usize }
impl Bits {
    fn put(&mut self, v: u64, k: u32) {
        for part in [k.saturating_sub(32), k.min(32)] {
            if part == 0 {
                continue;
            }
            // the upper ones of a long code first
            let v = if part == k.min(32) { v & ((1u64 << part) - 1) } else { v >> 32 };
            self.acc = self.acc << part | v;
            self.n += part;
            while self.n >= 8 {
                self.n -= 8;
                self.d.push((self.acc >> self.n) as u8);
            }
        }
        self.total += k as usize;
    }
    fn end(mut self) -> (Vec<u8>, usize) {
        if self.n > 0 {
            self.d.push((self.acc << (8 - self.n)) as u8);
        }
        (self.d, self.total)
    }
}
/// Lengths of codes for how often symbols occur.
fn lengths(freq: &[u64]) -> Vec<u32> {
    let used: Vec<usize> = (0..freq.len()).filter(|i| freq[*i] > 0).collect();
    let mut out = vec![0u32; freq.len()];
    if used.len() < 2 {
        used.iter().for_each(|i| out[*i] = 1);
        return out;
    }
    // (how often, node); parents of nodes, leaves first
    let mut heap: std::collections::BinaryHeap<std::cmp::Reverse<(u64, usize)>> = used.iter().enumerate().map(|(n, i)| std::cmp::Reverse((freq[*i], n))).collect();
    let mut parent = vec![0usize; used.len() * 2];
    let mut next = used.len();
    while let (Some(a), true) = (heap.pop(), !heap.is_empty()) {
        let Some(b) = heap.pop() else { break };
        (parent[a.0.1], parent[b.0.1]) = (next, next);
        heap.push(std::cmp::Reverse((a.0.0 + b.0.0, next)));
        next += 1;
    }
    let root = next - 1;
    let mut depth = vec![0u32; next];
    for n in (0..root).rev() {
        depth[n] = depth[parent[n]] + 1;
    }
    used.iter().enumerate().for_each(|(n, i)| out[*i] = depth[n]);
    out
}
fn huffman(v: &[u16]) -> Vec<u8> {
    if v.is_empty() {
        return vec![];
    }
    let mut freq = vec![0u64; 65537];
    v.iter().for_each(|x| freq[*x as usize] += 1);
    let from = freq.iter().position(|n| *n > 0).unwrap_or(0);
    // the symbol of runs is the one behind the last
    let to = freq.iter().rposition(|n| *n > 0).unwrap_or(0) + 1;
    freq[to] = 1;
    let len = lengths(&freq[from..=to]);
    let mut n = [0u64; 59];
    len.iter().for_each(|l| n[(*l as usize).min(58)] += 1);
    n[0] = 0;
    let (mut code, mut first) = (0u64, [0u64; 59]);
    for l in (1..59).rev() {
        first[l] = code;
        code = (code + n[l]) >> 1;
    }
    let codes: Vec<(u64, u32)> = len
        .iter()
        .map(|l| {
            let k = (*l as usize).min(58);
            if k > 0 {
                first[k] += 1;
            }
            (first[k].wrapping_sub(1), k as u32)
        })
        .collect();
    let mut t = Bits::default();
    let mut i = 0;
    while i < len.len() {
        let z = len[i..].iter().take(255 + 6).take_while(|l| **l == 0).count();
        match z {
            6.. => {
                t.put(63, 6);
                t.put(z as u64 - 6, 8);
            }
            2..=5 => t.put(59 + z as u64 - 2, 6),
            _ => t.put(len[i] as u64, 6),
        }
        i += if z >= 2 { z } else { 1 };
    }
    let mut b = Bits::default();
    let (rc, rl) = codes[to - from];
    let mut i = 0;
    while i < v.len() {
        let run = v[i..].iter().take(256).take_while(|x| **x == v[i]).count();
        let (c, l) = codes[v[i] as usize - from];
        b.put(c, l);
        if run > 1 && rl as usize + 8 < l as usize * (run - 1) {
            b.put(rc, rl);
            b.put(run as u64 - 1, 8);
            i += run;
        } else {
            i += 1;
        }
    }
    let (table, _) = t.end();
    let (data, bits) = b.end();
    [&(from as u32).to_le_bytes()[..], &(to as u32).to_le_bytes(), &(table.len() as u32).to_le_bytes(), &(bits as u32).to_le_bytes(), &[0; 4], &table, &data].concat()
}
fn pair(a: u16, b: u16, small: bool) -> (u16, u16) {
    if small {
        let (a, b) = (a as i16 as i32, b as i16 as i32);
        (((a + b) >> 1) as u16, (a - b) as u16)
    } else {
        let a = (a as i32 + 0x8000) & 0xffff;
        let (m, d) = ((a + b as i32) >> 1, a - b as i32);
        (if d < 0 { (m + 0x8000) & 0xffff } else { m } as u16, (d & 0xffff) as u16)
    }
}
/// The wavelet that `exr::wavelet` takes back.
fn wavelet(v: &mut [u16], w: usize, step: usize, h: usize, line: usize, small: bool) {
    let (mut p, mut p2) = (1, 2);
    while p2 <= w.min(h) {
        let mut y = 0;
        while y + p2 <= h {
            let mut x = 0;
            while x + p2 <= w {
                let at = [y * line + x * step, y * line + (x + p) * step, (y + p) * line + x * step, (y + p) * line + (x + p) * step];
                let (a, b) = pair(v[at[0]], v[at[1]], small);
                let (c, d) = pair(v[at[2]], v[at[3]], small);
                (v[at[0]], v[at[2]]) = pair(a, c, small);
                (v[at[1]], v[at[3]]) = pair(b, d, small);
                x += p2;
            }
            if w & p != 0 {
                let (i, j) = (y * line + x * step, (y + p) * line + x * step);
                (v[i], v[j]) = pair(v[i], v[j], small);
            }
            y += p2;
        }
        if h & p != 0 {
            let mut x = 0;
            while x + p2 <= w {
                let (i, j) = (y * line + x * step, y * line + (x + p) * step);
                (v[i], v[j]) = pair(v[i], v[j], small);
                x += p2;
            }
        }
        p = p2;
        p2 <<= 1;
    }
}
fn words(v: &[u8]) -> Vec<u16> { v.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect() }
fn piz(planes: &[Plane], w: usize, h: usize) -> Vec<u8> {
    let all: Vec<(usize, Vec<u16>)> = planes.iter().map(|p| (size(p.kind) / 2, words(&p.data))).collect();
    // which values there are (zero always is)
    let mut there = vec![0u8; 8192];
    all.iter().flat_map(|x| &x.1).for_each(|v| there[*v as usize >> 3] |= 1 << (v & 7));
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
    let small = k - 1 < 1 << 14;
    let mut out = vec![];
    for (n, v) in &all {
        let mut v: Vec<u16> = v.iter().map(|x| lut[*x as usize]).collect();
        for j in 0..*n {
            wavelet(&mut v[j..], w, *n, h, w * n, small);
        }
        out.extend(v);
    }
    let z = huffman(&out);
    [&(lo as u16).to_le_bytes()[..], &(hi as u16).to_le_bytes(), if lo <= hi { &there[lo..=hi] } else { &[] }, &(z.len() as u32).to_le_bytes(), &z].concat()
}
// ------------------------------------------------------------------ DWA
const LUMA: [u8; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56, 14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113, 92, 49, 64, 78, 87, 103, 121, 120, 101, 72,
    92, 95, 98, 112, 100, 103, 99,
];
const CHROMA: [u8; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99, 47, 66, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99,
];
/// What a value may be off by in the curve that is even to the eye, as other programs have it.
const ERROR: f32 = 45.0 / 100_000.0;
fn nonlinear(x: f32) -> f32 {
    let a = x.abs();
    if !a.is_finite() {
        return 0.0;
    }
    (if a <= 1.0 { a.powf(1.0 / 2.2) } else { a.ln() / 9.025_013f32.ln() + 1.0 }).copysign(x)
}
/// The half with the fewest bits that is near enough.
fn coarse(x: f32, most: f32) -> u16 {
    if x.abs() <= most {
        return 0;
    }
    let h = half::f16::from_f32(x).to_bits();
    for k in (1..=10u32).rev() {
        // (over the end of the fraction into the next power of two is right, too)
        let near = (h as u32 + (1 << (k - 1))) & !((1 << k) - 1);
        let v = half::f16::from_bits(near as u16);
        if near & 0x7fff < 0x7c00 && (v.to_f32() - x).abs() <= most {
            return v.to_bits();
        }
    }
    h
}
fn dct(v: &[f32; 64], basis: &[[f32; 8]; 8]) -> [f32; 64] {
    let mut t = [0f32; 64];
    for y in 0..8 {
        for k in 0..8 {
            t[y * 8 + k] = (0..8).map(|x| v[y * 8 + x] * basis[k][x]).sum();
        }
    }
    std::array::from_fn(|i| (0..8).map(|y| t[y * 8 + i % 8] * basis[i / 8][y]).sum())
}
/// Blocks of one channel or of three that belong together.
fn blocks(of: &[&Plane], w: usize, h: usize, ac: &mut Vec<u16>, dc: &mut Vec<u16>) {
    let basis = crate::exr::basis();
    let planes: Vec<Vec<f32>> = of
        .iter()
        .map(|p| match p.kind {
            Kind::Half => p.data.as_chunks::<2>().0.iter().map(|b| nonlinear(half::f16::from_le_bytes(*b).to_f32())).collect(),
            _ => p.data.as_chunks::<4>().0.iter().map(|b| nonlinear(half::f16::from_f32(f32::from_le_bytes(*b)).to_f32())).collect(),
        })
        .collect();
    let mut mine: Vec<Vec<u16>> = vec![vec![]; of.len()];
    for by in (0..h).step_by(8) {
        for bx in (0..w).step_by(8) {
            let mut v: Vec<[f32; 64]> = planes.iter().map(|d| std::array::from_fn(|i| d[(by + i / 8).min(h - 1) * w + (bx + i % 8).min(w - 1)])).collect();
            if let [r, g, b] = v.as_mut_slice() {
                for i in 0..64 {
                    let x = [r[i], g[i], b[i]];
                    r[i] = 0.2126 * x[0] + 0.7152 * x[1] + 0.0722 * x[2];
                    g[i] = -0.1146 * x[0] - 0.3854 * x[1] + 0.5 * x[2];
                    b[i] = 0.5 * x[0] - 0.4542 * x[1] - 0.0458 * x[2];
                }
            }
            for (k, v) in v.iter().enumerate() {
                let c = dct(v, &basis);
                let (table, least) = if k == 0 { (&LUMA, 10.0) } else { (&CHROMA, 17.0) };
                let z: [u16; 64] = std::array::from_fn(|i| {
                    let at = crate::exr::ZIGZAG[i];
                    if i == 0 { half::f16::from_f32(c[0]).to_bits() } else { coarse(c[at], ERROR * table[at] as f32 / least) }
                });
                mine[k].push(z[0]);
                let mut i = 1;
                while i < 64 {
                    let n = z[i..].iter().take_while(|x| **x == 0).count();
                    if n + i == 64 {
                        ac.push(0xff00);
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
}
fn dwa(planes: &[Plane], w: usize, h: usize, zlib: &Deflate) -> Vec<u8> {
    let (mut ac, mut dc, mut rle, mut unknown) = (vec![], vec![], vec![], vec![]);
    let find = |n: &str| planes.iter().position(|c| c.name == n && c.kind != Kind::Uint);
    let set = [find("R"), find("G"), find("B")];
    if let [Some(r), Some(g), Some(b)] = set {
        blocks(&[&planes[r], &planes[g], &planes[b]], w, h, &mut ac, &mut dc);
    }
    let whole = set.iter().all(Option::is_some);
    for (k, p) in planes.iter().enumerate().filter(|x| !(whole && set.contains(&Some(x.0)))) {
        match p.name.as_str() {
            "R" | "G" | "B" | "Y" if p.kind != Kind::Uint => blocks(&[&planes[k]], w, h, &mut ac, &mut dc),
            "A" => {
                let n = size(p.kind);
                (0..n).for_each(|j| rle.extend(p.data.iter().skip(j).step_by(n)));
            }
            _ => unknown.extend_from_slice(&p.data),
        }
    }
    let z = |d: &[u8]| if d.is_empty() { vec![] } else { zlib(d) };
    let le = |v: &[u16]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let rr = runs(&rle);
    let (unknown_z, dc_z, rle_z) = (z(&unknown), z(&predicted(&le(&dc))), z(&rr));
    let ac_z = huffman(&ac);
    let mut rules: Vec<u8> = vec![];
    for (s, csc, scheme, kinds) in [("R", 1u8, 1u8, &[1u8, 2][..]), ("G", 2, 1, &[1, 2]), ("B", 3, 1, &[1, 2]), ("Y", 0, 1, &[1, 2]), ("A", 0, 2, &[0, 1, 2])] {
        for k in kinds {
            rules.extend(s.as_bytes());
            rules.extend([0, csc << 4 | scheme << 2, *k]);
        }
    }
    let head = [2, unknown.len(), unknown_z.len(), ac_z.len(), dc_z.len(), rle_z.len(), if rle.is_empty() { 0 } else { rr.len() }, rle.len(), ac.len(), dc.len(), 0];
    let mut o: Vec<u8> = head.iter().flat_map(|v| (*v as u64).to_le_bytes()).collect();
    o.extend((rules.len() as u16 + 2).to_le_bytes());
    o.extend(rules);
    [o, unknown_z, ac_z, dc_z, rle_z].concat()
}
