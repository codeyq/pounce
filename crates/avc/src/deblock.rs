//! The deblocking filter (8.7).
use crate::head::{Head, Pps};
use crate::mb::{Kind, Mb, Motion, Shape, qpc};
use crate::tables::{ALPHA, BETA, TC0};

/// What an edge is filtered with. Strength 0: not at all.
#[derive(Copy, Clone)]
struct Limits {
    alpha: i32,
    beta: i32,
    /// By strength, from 1 on.
    tc: [i32; 3],
}
impl Limits {
    /// 8.7.2.2, and tC0 of 8.7.2.3.
    fn new(qp: i32, h: &Head, depth: u32) -> Limits {
        let a = (qp + h.alpha).clamp(0, 51) as usize;
        let b = (qp + h.beta).clamp(0, 51) as usize;
        let up = 1 << depth;
        Limits { alpha: ALPHA[a] as i32 * up, beta: BETA[b] as i32 * up, tc: [0, 1, 2].map(|s| TC0[s][a] as i32 * up) }
    }
}
/// A line of samples across an edge (8.7.2.3, 8.7.2.4): p is before `at`, q behind, `d` apart.
fn luma(p: &mut [u16], at: usize, d: usize, l: &Limits, strength: u8, max: i32) {
    let g = |p: &[u16], i: isize| p[at.wrapping_add_signed(i * d as isize)] as i32;
    let (p0, p1, q0, q1) = (g(p, -1), g(p, -2), g(p, 0), g(p, 1));
    if (p0 - q0).abs() >= l.alpha || (p1 - p0).abs() >= l.beta || (q1 - q0).abs() >= l.beta {
        return;
    }
    let (p2, q2) = (g(p, -3), g(p, 2));
    let (ap, aq) = ((p2 - p0).abs() < l.beta, (q2 - q0).abs() < l.beta);
    if strength == 4 {
        let near = (p0 - q0).abs() < (l.alpha >> 2) + 2;
        if ap && near {
            let p3 = g(p, -4);
            p[at - d] = ((p2 + 2 * p1 + 2 * p0 + 2 * q0 + q1 + 4) >> 3) as u16;
            p[at - 2 * d] = ((p2 + p1 + p0 + q0 + 2) >> 2) as u16;
            p[at - 3 * d] = ((2 * p3 + 3 * p2 + p1 + p0 + q0 + 4) >> 3) as u16;
        } else {
            p[at - d] = ((2 * p1 + p0 + q1 + 2) >> 2) as u16;
        }
        if aq && near {
            let q3 = g(p, 3);
            p[at] = ((p1 + 2 * p0 + 2 * q0 + 2 * q1 + q2 + 4) >> 3) as u16;
            p[at + d] = ((p0 + q0 + q1 + q2 + 2) >> 2) as u16;
            p[at + 2 * d] = ((2 * q3 + 3 * q2 + q1 + q0 + p0 + 4) >> 3) as u16;
        } else {
            p[at] = ((2 * q1 + q0 + p1 + 2) >> 2) as u16;
        }
        return;
    }
    let t = l.tc[strength as usize - 1];
    let tc = t + i32::from(ap) + i32::from(aq);
    let delta = ((((q0 - p0) << 2) + (p1 - q1) + 4) >> 3).clamp(-tc, tc);
    if ap {
        p[at - 2 * d] = (p1 + ((p2 + ((p0 + q0 + 1) >> 1) - 2 * p1) >> 1).clamp(-t, t)) as u16;
    }
    if aq {
        p[at + d] = (q1 + ((q2 + ((p0 + q0 + 1) >> 1) - 2 * q1) >> 1).clamp(-t, t)) as u16;
    }
    p[at - d] = (p0 + delta).clamp(0, max) as u16;
    p[at] = (q0 - delta).clamp(0, max) as u16;
}
/// The same of colour (chromaStyleFilteringFlag).
fn chroma(p: &mut [u16], at: usize, d: usize, l: &Limits, strength: u8, max: i32) {
    let (p0, p1, q0, q1) = (p[at - d] as i32, p[at - 2 * d] as i32, p[at] as i32, p[at + d] as i32);
    if (p0 - q0).abs() >= l.alpha || (p1 - p0).abs() >= l.beta || (q1 - q0).abs() >= l.beta {
        return;
    }
    if strength == 4 {
        p[at - d] = ((2 * p1 + p0 + q1 + 2) >> 2) as u16;
        p[at] = ((2 * q1 + q0 + p1 + 2) >> 2) as u16;
        return;
    }
    let tc = l.tc[strength as usize - 1] + 1;
    let delta = ((((q0 - p0) << 2) + (p1 - q1) + 4) >> 3).clamp(-tc, tc);
    p[at - d] = (p0 + delta).clamp(0, max) as u16;
    p[at] = (q0 - delta).clamp(0, max) as u16;
}
/// A whole picture; `slices` by their number (from 1). `motion` is empty where every picture stands alone.
pub fn picture(shape: &Shape, planes: &mut [Vec<u16>; 3], mbs: &[Mb], motion: &[Motion], slices: &[(&Head, &Pps)]) {
    if slices.iter().all(|s| s.0.deblock == 1) {
        return;
    }
    let w = shape.w;
    for n in 0..w * shape.h {
        let (mx, my) = if shape.mixed { (n / 2 % w, n / 2 / w * 2 + n % 2) } else { (n % w, n / w) };
        let m = &mbs[my * w + mx];
        if m.kind == Kind::None {
            continue;
        }
        let Some(&(h, p)) = slices.get((m.slice as usize).wrapping_sub(1)) else { continue };
        if h.deblock != 1 {
            Edges { shape, mbs, motion, mx, my, m, h, p, max: (1 << shape.bits) - 1 }.filter(planes);
        }
    }
}
struct Edges<'a> {
    shape: &'a Shape,
    mbs: &'a [Mb],
    motion: &'a [Motion],
    mx: usize,
    my: usize,
    m: &'a Mb,
    h: &'a Head,
    p: &'a Pps,
    max: i32,
}
/// Coefficients in the block of 4, or in the one of 8 that holds it (bS 2 of 8.7.2.1).
fn coded(m: &Mb, b: usize) -> bool {
    if m.t8 {
        let q = b / 8 * 8 + b % 4 / 2 * 2;
        [q, q + 1, q + 4, q + 5].into_iter().any(|b| m.nz[b] > 0)
    } else {
        m.nz[b] > 0
    }
}
/// The pictures that two blocks are predicted from differ, or their vectors do (bS 1 of 8.7.2.1).
fn moves(a: &Motion, x: usize, b: &Motion, y: usize, limit: i32) -> bool {
    let q = |b: usize| b / 8 * 2 + b % 4 / 2;
    let (k, l) = ([a.keys[0][q(x)], a.keys[1][q(x)]], [b.keys[0][q(y)], b.keys[1][q(y)]]);
    let far = |m: usize, n: usize| {
        let (u, v) = (a.mv[m][x], b.mv[n][y]);
        (u[0] as i32 - v[0] as i32).abs() >= 4 || (u[1] as i32 - v[1] as i32).abs() >= limit
    };
    if k == l {
        if k[0] == k[1] { (far(0, 0) || far(1, 1)) && (far(0, 1) || far(1, 0)) } else { far(0, 0) || far(1, 1) }
    } else if k[0] == l[1] && k[1] == l[0] {
        far(0, 1) || far(1, 0)
    } else {
        true
    }
}
impl Edges<'_> {
    /// Where a plane of the macroblock begins, how far apart its lines are: luma 0, chroma 1 and 2.
    fn place(&self, plane: usize) -> (usize, usize, usize) {
        let (mw, mh) = if plane == 0 { (16, 16) } else { (8, self.shape.ch) };
        let s = self.shape.w * mw;
        if self.m.field {
            let low = self.my & 1;
            (((self.my - low) * mh + low) * s + self.mx * mw, 2 * s, mh)
        } else {
            (self.my * mh * s + self.mx * mw, s, mh)
        }
    }
    fn neighbour(&self, idx: usize) -> Option<&Mb> {
        self.mbs.get(idx).filter(|n| n.kind != Kind::None && (self.h.deblock == 0 || n.slice == self.m.slice))
    }
    fn limits(&self, plane: usize, other: &Mb) -> Limits {
        let depth = self.shape.bits - 8;
        let q = |m: &Mb| match plane {
            0 => m.qp as i32,
            k => qpc(m.qp as i32, self.p.qp_offset[k - 1], 6 * depth as i32),
        };
        Limits::new((q(self.m) + q(other) + 1) >> 1, self.h, depth)
    }
    fn line(&self, p: &mut [u16], plane: usize, at: usize, d: usize, l: &Limits, strength: u8) {
        match (strength, plane) {
            (0, _) => {}
            (_, 0) => luma(p, at, d, l, strength, self.max),
            _ => chroma(p, at, d, l, strength, self.max),
        }
    }
    /// The macroblock on the left that holds a line of this one, and which line of it that is (table 6-4).
    fn left_of(&self, y: usize, h: usize) -> (usize, usize) {
        let w = self.shape.w;
        let idx = self.my * w + self.mx - 1;
        if !self.shape.mixed {
            return (idx, y);
        }
        let low = self.my & 1;
        let pair = idx - low * w;
        match (self.m.field, self.mbs[pair].field) {
            (false, true) => (pair + (y & 1) * w, (y + low * h) >> 1),
            (true, false) if y < h / 2 => (pair, 2 * y + low),
            (true, false) => (pair + w, 2 * y + low - h),
            _ => (pair + low * w, y),
        }
    }
    /// How strongly the border between a block of another macroblock (or of this one) and one of this one is filtered; `intra` is what it is where either
    /// is intra. (A block of a field and one of a frame are never predicted from the same picture.)
    fn strength(&self, idx: usize, x: usize, y: usize, intra: u8) -> u8 {
        let n = &self.mbs[idx];
        if n.kind != Kind::Inter || self.m.kind != Kind::Inter {
            return intra;
        }
        if coded(n, x) || coded(self.m, y) {
            return 2;
        }
        // (note 3: lines of a field lie twice as far apart)
        let limit = if self.m.field || self.shape.field { 2 } else { 4 };
        let own = self.my * self.shape.w + self.mx;
        match (self.motion.get(idx), self.motion.get(own)) {
            (Some(a), Some(b)) => u8::from(moves(a, x, b, y, limit)),
            _ => 0,
        }
    }
    fn filter(&self, planes: &mut [Vec<u16>; 3]) {
        let own = self.my * self.shape.w + self.mx;
        // of the inner edges, as they are before anything is filtered
        let inner = |down: bool, e: usize| -> [u8; 4] {
            std::array::from_fn(|i| {
                let (x, y) = if down { (e * 4 + i - 4, e * 4 + i) } else { (i * 4 + e - 1, i * 4 + e) };
                self.strength(own, x, y, 3)
            })
        };
        let across: [[u8; 4]; 3] = std::array::from_fn(|e| inner(false, e + 1));
        let down: [[u8; 4]; 3] = std::array::from_fn(|e| inner(true, e + 1));
        for (plane, p) in planes.iter_mut().enumerate() {
            self.vertical(p, plane, &across);
            self.horizontal(p, plane, &down);
        }
    }
    fn vertical(&self, p: &mut [u16], plane: usize, inner: &[[u8; 4]; 3]) {
        let (at, s, h) = self.place(plane);
        if self.mx > 0 {
            let mut last: Option<(usize, usize, Limits, u8)> = None;
            for y in 0..h {
                let (n, line) = self.left_of(y, h);
                let (row, mine) = (line * 16 / h / 4, y * 16 / h / 4);
                let (l, strength) = match last {
                    Some((of, b, l, k)) if of == n && b == row * 4 + mine => (l, k),
                    _ => match self.neighbour(n) {
                        Some(o) => (self.limits(plane, o), self.strength(n, row * 4 + 3, mine * 4, 4)),
                        None => break,
                    },
                };
                last = Some((n, row * 4 + mine, l, strength));
                self.line(p, plane, at + y * s, 1, &l, strength);
            }
        }
        let l = self.limits(plane, self.m);
        for e in 1..4 {
            let x = match (plane, self.m.t8) {
                (0, true) if e != 2 => continue,
                (0, _) => e * 4,
                // colours have half as many columns, and edges where every second one of luma lies
                _ if e != 2 => continue,
                _ => 4,
            };
            for y in 0..h {
                self.line(p, plane, at + y * s + x, 1, &l, inner[e - 1][y * 16 / h / 4]);
            }
        }
    }
    fn horizontal(&self, p: &mut [u16], plane: usize, inner: &[[u8; 4]; 3]) {
        let (at, s, h) = self.place(plane);
        let wide = if plane == 0 { 16 } else { 8 };
        let w = self.shape.w;
        let (low, idx) = (self.my & 1, self.my * w + self.mx);
        let mut edge = |at: usize, d: usize, l: &Limits, strength: [u8; 4]| {
            for x in 0..wide {
                self.line(p, plane, at + x, d, l, strength[x * 4 / wide]);
            }
        };
        let from = |n: usize, intra: u8| -> [u8; 4] { std::array::from_fn(|i| self.strength(n, 12 + i, i, intra)) };
        if !self.shape.mixed {
            if self.my > 0
                && let Some(o) = self.neighbour(idx - w)
            {
                edge(at, s, &self.limits(plane, o), from(idx - w, if self.shape.field { 3 } else { 4 }));
            }
        } else if low == 1 && !self.m.field {
            edge(at, s, &self.limits(plane, &self.mbs[idx - w]), from(idx - w, 4));
        } else if self.my >= 2 {
            let pair = (self.my - low - 2) * w + self.mx;
            let above_field = self.mbs[pair].field;
            if !self.m.field && above_field {
                // both fields of what lies above, with the lines of each
                for f in 0..2 {
                    if let Some(o) = self.neighbour(pair + f * w) {
                        edge(at + f * s, 2 * s, &self.limits(plane, o), from(pair + f * w, 3));
                    }
                }
            } else {
                let of = if self.m.field && above_field && low == 0 { pair } else { pair + w };
                if let Some(o) = self.neighbour(of) {
                    let frames = !self.m.field && !above_field;
                    edge(at, s, &self.limits(plane, o), from(of, if frames { 4 } else { 3 }));
                }
            }
        }
        let l = self.limits(plane, self.m);
        for e in 1..4 {
            let y = match (plane, self.m.t8, h) {
                (0, true, _) if e != 2 => continue,
                (0, ..) => e * 4,
                (_, _, 8) if e != 2 => continue,
                (_, _, 8) => 4,
                _ => e * 4,
            };
            edge(at + y * s, s, &l, inner[e - 1]);
        }
    }
}
