//! Triangles (or balls) and the tree that rays go through. The tree is made by one thread in one order, so it is the same for the same triangles, and no deeper
//! than the stack of the kernel that walks it.
use crate::math::{V, add, cross, dot, len, mul, sub, unit};
use pn_base::hash64;

/// Triangles of one thing.
pub const MOST: usize = 2_000_000;
/// Nodes between the root of a tree and its leaves: of a mesh, of things. Whoever goes through both keeps as many (`space.metal`: 64).
pub const DEEPEST: usize = 41;
pub const DEEPEST_THINGS: usize = 21;
/// Levels that are parted by area; below them in halves.
const BY_AREA: usize = 20;
pub const BY_AREA_THINGS: usize = 8;
const LEAF: usize = 4;

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Tri {
    pub p0: [f32; 3],
    /// Which of the materials of its thing.
    pub mat: u32,
    pub p1: [f32; 3],
    /// Which face of it: edges between faces are sharp.
    pub face: u32,
    pub p2: [f32; 3],
    pub pad: u32,
}
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Attr {
    pub n0: [f32; 3],
    pub u0: f32,
    pub n1: [f32; 3],
    pub v0: f32,
    pub n2: [f32; 3],
    pub u1: f32,
    pub v1: f32,
    pub u2: f32,
    pub v2: f32,
    /// Of every corner: sRGB codes and coverage, 8 bits each, red lowest.
    pub color: [u32; 3],
    /// The second set of texture places.
    pub uv2: [[f32; 2]; 3],
}
/// What a corner has beside its place and its normal.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Of {
    pub uv: [f64; 2],
    pub uv2: [f64; 2],
    pub color: u32,
}
impl Attr {
    pub fn set_uv(&mut self, uv: [[f32; 2]; 3]) {
        (self.u0, self.v0, self.u1, self.v1, self.u2, self.v2) = (uv[0][0], uv[0][1], uv[1][0], uv[1][1], uv[2][0], uv[2][1])
    }
    pub fn uv(&self) -> [[f32; 2]; 3] {
        [[self.u0, self.v0], [self.u1, self.v1], [self.u2, self.v2]]
    }
}
/// Two boxes and what is in them: `n` 0: the node `a`; more: so many triangles from `a`; less: nothing.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Node {
    pub lo0: [f32; 3],
    pub a0: u32,
    pub hi0: [f32; 3],
    pub n0: i32,
    pub lo1: [f32; 3],
    pub a1: u32,
    pub hi1: [f32; 3],
    pub n1: i32,
}
/// Triangles before they are ordered.
#[derive(Clone, Debug, Default)]
pub struct Soup {
    pub tris: Vec<Tri>,
    pub attrs: Vec<Attr>,
    /// Balls: middle `p0`, radius `p1[0]`.
    pub balls: bool,
}
pub const WHITE: u32 = u32::MAX;
impl Soup {
    /// `n`: normals at its corners, which say what is outside (its corners are put in the order that says the same: seen from outside to the left in a plane with
    /// y up); of none the triangle is flat.
    pub fn push(&mut self, p: [V; 3], n: Option<[V; 3]>, uv: [[f64; 2]; 3], mat: u32, face: u32) {
        self.push_all(p, n, uv.map(|uv| Of { uv, uv2: [0.0; 2], color: WHITE }), mat, face)
    }
    pub fn push_all(&mut self, mut p: [V; 3], mut n: Option<[V; 3]>, mut of: [Of; 3], mat: u32, face: u32) {
        if self.tris.len() >= MOST || !p.iter().flatten().all(|v| v.is_finite() && v.abs() < 1e9) {
            return;
        }
        let mut g = cross(sub(p[1], p[0]), sub(p[2], p[0]));
        if !(len(g) > 0.0) {
            return;
        }
        if let Some(n) = &mut n
            && dot(g, add(add(n[0], n[1]), n[2])) < 0.0
        {
            p.swap(1, 2);
            n.swap(1, 2);
            of.swap(1, 2);
            g = mul(g, -1.0)
        }
        let flat = unit(g);
        let n = n.map_or([flat; 3], |n| n.map(|x| if len(x) > 0.5 && x.iter().all(|v| v.is_finite()) { x } else { flat }));
        let f = |v: V| v.map(|x| x as f32);
        self.tris.push(Tri { p0: f(p[0]), mat, p1: f(p[1]), face, p2: f(p[2]), pad: 0 });
        let sound = |x: [f64; 2]| x.map(|v| if v.is_finite() { v.clamp(-1e6, 1e6) as f32 } else { 0.0 });
        let mut a = Attr { n0: f(n[0]), n1: f(n[1]), n2: f(n[2]), color: of.map(|o| o.color), uv2: of.map(|o| sound(o.uv2)), ..Default::default() };
        a.set_uv(of.map(|o| sound(o.uv)));
        self.attrs.push(a)
    }
    pub fn ball(&mut self, at: V, radius: f64, color: u32) {
        if self.tris.len() >= MOST || !at.iter().all(|v| v.is_finite() && v.abs() < 1e9) || !(radius > 0.0 && radius < 1e9) {
            return;
        }
        self.balls = true;
        self.tris.push(Tri { p0: at.map(|v| v as f32), p1: [radius as f32, 0.0, 0.0], ..Default::default() });
        self.attrs.push(Attr { color: [color; 3], ..Default::default() })
    }
}
/// What rays go through. Never changed once it is made.
#[derive(Debug)]
pub struct Mesh {
    pub tris: Vec<Tri>,
    pub attrs: Vec<Attr>,
    pub nodes: Vec<Node>,
    pub lo: [f32; 3],
    pub hi: [f32; 3],
    pub balls: bool,
    /// It has a second set of texture places.
    pub two: bool,
    /// Its materials are 0 to one less than this.
    pub mats: u32,
    /// Says what it is.
    pub key: u64,
}
#[derive(Copy, Clone)]
struct Bounds {
    lo: [f32; 3],
    hi: [f32; 3],
}
impl Bounds {
    const NONE: Bounds = Bounds { lo: [f32::INFINITY; 3], hi: [f32::NEG_INFINITY; 3] };
    fn with(self, o: &Bounds) -> Bounds {
        Bounds { lo: std::array::from_fn(|i| self.lo[i].min(o.lo[i])), hi: std::array::from_fn(|i| self.hi[i].max(o.hi[i])) }
    }
    fn area(&self) -> f32 {
        let d: [f32; 3] = std::array::from_fn(|i| (self.hi[i] - self.lo[i]).max(0.0));
        if self.hi[0] < self.lo[0] { 0.0 } else { d[0] * d[1] + d[1] * d[2] + d[2] * d[0] }
    }
}
fn bounds_of(t: &Tri, balls: bool) -> Bounds {
    if balls {
        let r = t.p1[0];
        return Bounds { lo: t.p0.map(|v| v - r), hi: t.p0.map(|v| v + r) };
    }
    Bounds { lo: std::array::from_fn(|i| t.p0[i].min(t.p1[i]).min(t.p2[i])), hi: std::array::from_fn(|i| t.p0[i].max(t.p1[i]).max(t.p2[i])) }
}
struct Maker {
    boxes: Vec<Bounds>,
    mids: Vec<[f32; 3]>,
    order: Vec<u32>,
    nodes: Vec<Node>,
    leaf: usize,
    by_area: usize,
}
/// A child: its box, where it is, how many it holds.
type Child = (Bounds, u32, i32);
impl Maker {
    fn make(&mut self, from: usize, to: usize, deep: usize) -> Child {
        let n = to - from;
        let all = self.order[from..to].iter().fold(Bounds::NONE, |b, i| b.with(&self.boxes[*i as usize]));
        if n == 0 {
            return (Bounds::NONE, 0, -1);
        }
        if n <= self.leaf {
            return (all, from as u32, n as i32);
        }
        let at = self.split(from, to, deep);
        // (its place first: the root is 0)
        let place = self.nodes.len();
        self.nodes.push(Node { lo0: [0.0; 3], a0: 0, hi0: [0.0; 3], n0: -1, lo1: [0.0; 3], a1: 0, hi1: [0.0; 3], n1: -1 });
        let a = self.make(from, at, deep + 1);
        let b = self.make(at, to, deep + 1);
        self.nodes[place] = Node { lo0: a.0.lo, a0: a.1, hi0: a.0.hi, n0: a.2, lo1: b.0.lo, a1: b.1, hi1: b.0.hi, n1: b.2 };
        (all, place as u32, 0)
    }
    /// Where the triangles of a part are parted: by the least of the areas times counts of sixteen cuts along each axis, or in halves where it is deep already.
    fn split(&mut self, from: usize, to: usize, deep: usize) -> usize {
        let mut c = Bounds::NONE;
        for i in &self.order[from..to] {
            let m = self.mids[*i as usize];
            c = c.with(&Bounds { lo: m, hi: m })
        }
        const BINS: usize = 16;
        let mut best = (f32::INFINITY, 0, 0);
        if deep < self.by_area {
            for axis in 0..3 {
                let (lo, w) = (c.lo[axis], c.hi[axis] - c.lo[axis]);
                if !(w > 0.0) {
                    continue;
                }
                let mut bins = [(Bounds::NONE, 0usize); BINS];
                for i in &self.order[from..to] {
                    let k = (((self.mids[*i as usize][axis] - lo) / w * BINS as f32) as usize).min(BINS - 1);
                    bins[k].0 = bins[k].0.with(&self.boxes[*i as usize]);
                    bins[k].1 += 1
                }
                let mut right = [(0.0f32, 0usize); BINS];
                let mut b = (Bounds::NONE, 0);
                for k in (1..BINS).rev() {
                    b = (b.0.with(&bins[k].0), b.1 + bins[k].1);
                    right[k] = (b.0.area(), b.1)
                }
                let mut l = (Bounds::NONE, 0);
                for k in 1..BINS {
                    l = (l.0.with(&bins[k - 1].0), l.1 + bins[k - 1].1);
                    if l.1 == 0 || right[k].1 == 0 {
                        continue;
                    }
                    let cost = l.0.area() * l.1 as f32 + right[k].0 * right[k].1 as f32;
                    if cost < best.0 {
                        best = (cost, axis, k)
                    }
                }
            }
        }
        if best.0.is_finite() {
            let (_, axis, k) = best;
            let (lo, w) = (c.lo[axis], c.hi[axis] - c.lo[axis]);
            let mids = &self.mids;
            let left = |i: &u32| (((mids[*i as usize][axis] - lo) / w * BINS as f32) as usize).min(BINS - 1) < k;
            let part: Vec<u32> = self.order[from..to].iter().copied().filter(left).collect();
            let rest: Vec<u32> = self.order[from..to].iter().copied().filter(|i| !left(i)).collect();
            let at = from + part.len();
            self.order[from..at].copy_from_slice(&part);
            self.order[at..to].copy_from_slice(&rest);
            return at;
        }
        // halves along the longest side
        let axis = (0..3).max_by(|a, b| (c.hi[*a] - c.lo[*a]).total_cmp(&(c.hi[*b] - c.lo[*b]))).unwrap_or(0);
        let mids = &self.mids;
        self.order[from..to].sort_by(|a, b| mids[*a as usize][axis].total_cmp(&mids[*b as usize][axis]).then(a.cmp(b)));
        from + (to - from) / 2
    }
}
/// A tree over boxes: its nodes and the order of what they hold (leaves of one).
pub fn tree(boxes: &[([f32; 3], [f32; 3])], leaf: usize, by_area: usize) -> (Vec<Node>, Vec<u32>) {
    let boxes: Vec<Bounds> = boxes.iter().map(|b| Bounds { lo: b.0, hi: b.1 }).collect();
    let mids = boxes.iter().map(|b| std::array::from_fn(|i| (b.lo[i] + b.hi[i]) * 0.5)).collect();
    let order = (0..boxes.len() as u32).collect();
    let n = boxes.len();
    let mut m = Maker { boxes, mids, order, nodes: vec![], leaf: leaf.max(1), by_area };
    let (b, a, k) = m.make(0, n, 0);
    if k != 0 {
        // all of it in one leaf, or nothing
        m.nodes.push(Node { lo0: b.lo, a0: a, hi0: b.hi, n0: k, lo1: [0.0; 3], a1: 0, hi1: [0.0; 3], n1: -1 })
    }
    (m.nodes, m.order)
}
impl Mesh {
    pub fn new(s: Soup) -> Mesh {
        let boxes: Vec<([f32; 3], [f32; 3])> = s.tris.iter().map(|t| bounds_of(t, s.balls)).map(|b| (b.lo, b.hi)).collect();
        let (nodes, order) = tree(&boxes, LEAF, BY_AREA);
        let all = boxes.iter().fold(Bounds::NONE, |b, x| b.with(&Bounds { lo: x.0, hi: x.1 }));
        let tris: Vec<Tri> = order.iter().map(|i| s.tris[*i as usize]).collect();
        let attrs: Vec<Attr> = order.iter().map(|i| s.attrs[*i as usize]).collect();
        let key = hash64(bytemuck::cast_slice(&attrs), hash64(bytemuck::cast_slice(&tris), s.balls as u64));
        let mats = tris.iter().map(|t| t.mat + 1).max().unwrap_or(1);
        let two = attrs.iter().any(|a| a.uv2 != [[0.0; 2]; 3]);
        Mesh { nodes, lo: all.lo, hi: all.hi, balls: s.balls, two, mats, key, tris, attrs }
    }
    pub fn is_empty(&self) -> bool {
        self.tris.is_empty()
    }
    pub fn bytes(&self) -> usize {
        self.tris.len() * (size_of::<Tri>() + size_of::<Attr>()) + self.nodes.len() * size_of::<Node>()
    }
    /// Corners of its box.
    pub fn corners(&self) -> [V; 8] {
        std::array::from_fn(|k| std::array::from_fn(|i| if k >> i & 1 == 0 { self.lo[i] as f64 } else { self.hi[i] as f64 }))
    }
    /// The nearest thing that a ray meets: how far, and which triangle (the reference of the kernel).
    pub fn hit(&self, o: V, d: V) -> Option<(f64, usize)> {
        let mut best: Option<(f64, usize)> = None;
        for (i, t) in self.tris.iter().enumerate() {
            if let Some(x) = meets(t, self.balls, o, d).filter(|x| best.is_none_or(|b| *x < b.0)) {
                best = Some((x, i))
            }
        }
        best
    }
    /// The same through the tree.
    pub fn hit_by_tree(&self, o: V, d: V) -> Option<(f64, usize)> {
        let mut best: Option<(f64, usize)> = None;
        let mut stack = vec![0u32];
        while let Some(n) = stack.pop() {
            let Some(n) = self.nodes.get(n as usize) else { continue };
            for (lo, hi, a, k) in [(n.lo0, n.hi0, n.a0, n.n0), (n.lo1, n.hi1, n.a1, n.n1)] {
                if k < 0 || !enters(lo, hi, o, d, best.map_or(f64::INFINITY, |b| b.0)) {
                    continue;
                }
                if k == 0 {
                    stack.push(a);
                    continue;
                }
                for i in a as usize..a as usize + k as usize {
                    if let Some(x) = meets(&self.tris[i], self.balls, o, d).filter(|x| best.is_none_or(|b| *x < b.0)) {
                        best = Some((x, i))
                    }
                }
            }
        }
        best
    }
    /// How deep its tree is.
    pub fn deep(&self) -> usize {
        fn of(m: &Mesh, n: u32, deep: usize) -> usize {
            let x = &m.nodes[n as usize];
            [(x.a0, x.n0), (x.a1, x.n1)].iter().map(|(a, k)| if *k == 0 { of(m, *a, deep + 1) } else { deep + 1 }).max().unwrap_or(deep)
        }
        if self.nodes.is_empty() { 0 } else { of(self, 0, 0) }
    }
}
fn enters(lo: [f32; 3], hi: [f32; 3], o: V, d: V, far: f64) -> bool {
    let (mut a, mut b) = (0.0f64, far);
    for i in 0..3 {
        let inv = 1.0 / d[i];
        let (x, y) = ((lo[i] as f64 - o[i]) * inv, (hi[i] as f64 - o[i]) * inv);
        if x.is_nan() || y.is_nan() {
            continue;
        }
        a = a.max(x.min(y) - 1e-6);
        b = b.min(x.max(y) + 1e-6)
    }
    a <= b
}
fn meets(t: &Tri, ball: bool, o: V, d: V) -> Option<f64> {
    let v = |p: [f32; 3]| p.map(f64::from);
    if ball {
        let (c, r) = (sub(o, v(t.p0)), t.p1[0] as f64);
        let (a, b, k) = (dot(d, d), dot(c, d), dot(c, c) - r * r);
        let q = b * b - a * k;
        if q < 0.0 {
            return None;
        }
        return [(-b - q.sqrt()) / a, (-b + q.sqrt()) / a].into_iter().find(|x| *x > 0.0);
    }
    let (a, b, c) = (v(t.p0), v(t.p1), v(t.p2));
    let (e, f) = (sub(b, a), sub(c, a));
    let p = cross(d, f);
    let det = dot(e, p);
    if det == 0.0 {
        return None;
    }
    let s = sub(o, a);
    let u = dot(s, p) / det;
    let q = cross(s, e);
    let w = dot(d, q) / det;
    let x = dot(f, q) / det;
    (u >= 0.0 && w >= 0.0 && u + w <= 1.0 && x > 0.0).then_some(x)
}
/// Normals at the corners of triangles that share places: the mean of what meets there, by angle, where faces turn by less than `crease` (degrees).
pub fn smooth(tris: &mut [(/* places */ [V; 3], /* normals */ [V; 3])], crease: f64) {
    use std::collections::HashMap;
    let key = |p: V| p.map(|v| ((v * 1e4).round() as i64, v.is_sign_negative()).0);
    let mut at: HashMap<[i64; 3], Vec<(usize, f64, V)>> = HashMap::new();
    for (i, (p, _)) in tris.iter().enumerate() {
        let g = unit(cross(sub(p[1], p[0]), sub(p[2], p[0])));
        for k in 0..3 {
            let (a, b) = (unit(sub(p[(k + 1) % 3], p[k])), unit(sub(p[(k + 2) % 3], p[k])));
            at.entry(key(p[k])).or_default().push((i, dot(a, b).clamp(-1.0, 1.0).acos(), g))
        }
    }
    let least = crease.to_radians().cos();
    for (i, (p, n)) in tris.iter_mut().enumerate() {
        let own = unit(cross(sub(p[1], p[0]), sub(p[2], p[0])));
        for k in 0..3 {
            let mut s = [0.0; 3];
            // (a place where very many meet: those first)
            for (j, a, g) in at.get(&key(p[k])).into_iter().flatten().take(256) {
                if *j == i || dot(*g, own) >= least {
                    s = add(s, mul(*g, *a))
                }
            }
            n[k] = if len(s) > 1e-9 { unit(s) } else { own }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn numbers(seed: u64, n: usize) -> Vec<f64> {
        let mut x = seed;
        (0..n)
            .map(|_| {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                (x >> 33) as f64 / (1u64 << 31) as f64
            })
            .collect()
    }
    #[test]
    fn a_tree_finds_what_is_there() {
        for n in [0usize, 1, 3, 7, 500, 3000] {
            let r = numbers(n as u64 + 1, n * 9);
            let mut s = Soup::default();
            for i in 0..n {
                let c: V = std::array::from_fn(|k| r[i * 9 + k] * 100.0);
                let e = |j: usize| -> V { std::array::from_fn(|k| c[k] + (r[(i * 9 + 3 + j * 3 + k) % (n * 9)] - 0.5) * 12.0) };
                s.push([c, e(0), e(1)], None, [[0.0; 2]; 3], 0, 0)
            }
            let m = Mesh::new(s);
            assert!(m.deep() <= DEEPEST);
            let q = numbers(99, 600);
            let mut met = 0;
            for k in 0..100 {
                let o = [q[k * 6] * 100.0, q[k * 6 + 1] * 100.0, -50.0];
                let d = [q[k * 6 + 2] - 0.5, q[k * 6 + 3] - 0.5, 1.0];
                assert_eq!(m.hit(o, d), m.hit_by_tree(o, d));
                met += m.hit(o, d).is_some() as usize
            }
            assert!(n < 3000 || met > 50, "{met}")
        }
    }
    #[test]
    fn a_tree_is_never_too_deep() {
        // all in one place, and each far beyond the one before
        let mut s = Soup::default();
        for i in 0..4000 {
            let x = if i % 2 == 0 { 1.0 } else { 1.004f64.powi(i) };
            s.push([[x, 0., 0.], [x + 0.1, 0., 0.], [x, 0.1, 0.]], None, [[0.0; 2]; 3], 0, 0)
        }
        let m = Mesh::new(s);
        assert!(m.deep() <= DEEPEST, "{}", m.deep());
        assert_eq!(m.tris.len(), 4000);
        // things, as many as a scene has, each far beyond the one before: whoever goes through keeps what is to be gone through still
        let boxes: Vec<([f32; 3], [f32; 3])> = (0..4096).map(|i| 1.02f32.powi(i.min(3900))).map(|x| ([x, 0.0, 0.0], [x * 1.0001, 1.0, 1.0])).collect();
        let (nodes, order) = tree(&boxes, 1, BY_AREA_THINGS);
        fn most(nodes: &[Node], at: u32) -> usize {
            let n = &nodes[at as usize];
            // (both children are put, one is taken)
            [(n.n0, n.a0), (n.n1, n.a1)].iter().filter(|c| c.0 == 0).map(|c| 1 + most(nodes, c.1)).max().unwrap_or(1)
        }
        assert!(most(&nodes, 0) <= DEEPEST_THINGS && order.len() == 4096, "{}", most(&nodes, 0));
        // the largest mesh: every level by area parts one off, then halves
        assert!(BY_AREA + (MOST as f64 / LEAF as f64).log2().ceil() as usize + 1 <= DEEPEST && DEEPEST + DEEPEST_THINGS < 64)
    }
    #[test]
    fn what_is_no_triangle_is_left_out() {
        let mut s = Soup::default();
        s.push([[f64::NAN, 0., 0.], [1., 0., 0.], [0., 1., 0.]], None, [[0.0; 2]; 3], 0, 0);
        s.push([[0.; 3], [1., 0., 0.], [2., 0., 0.]], None, [[0.0; 2]; 3], 0, 0);
        s.ball([0.0; 3], f64::INFINITY, WHITE);
        assert!(Mesh::new(s).is_empty())
    }
}
