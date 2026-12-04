//! Outlines of cubic curves: the shapes of the format (Shapes, "Rendering Convention": ellipse, rectangle, polystar), trimmed, rounded and puckered.
/// "Approximating Ellipses with Cubic Bezier".
pub(crate) const ELLIPSE: f64 = 0.551_915_024_493_510_6;

/// x' = a x + c y + e, y' = b x + d y + f.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Mat(pub [f64; 6]);
impl Mat {
    pub const ONE: Mat = Mat([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    pub fn at(&self, p: [f64; 2]) -> [f64; 2] {
        let m = &self.0;
        [m[0] * p[0] + m[2] * p[1] + m[4], m[1] * p[0] + m[3] * p[1] + m[5]]
    }
    /// First this one, then `o`.
    pub fn then(&self, o: &Mat) -> Mat {
        let (a, b) = (&self.0, &o.0);
        Mat([
            a[0] * b[0] + a[1] * b[2],
            a[0] * b[1] + a[1] * b[3],
            a[2] * b[0] + a[3] * b[2],
            a[2] * b[1] + a[3] * b[3],
            a[4] * b[0] + a[5] * b[2] + b[4],
            a[4] * b[1] + a[5] * b[3] + b[5],
        ])
    }
    pub fn moved(x: f64, y: f64) -> Mat {
        Mat([1.0, 0.0, 0.0, 1.0, x, y])
    }
    pub fn scaled(x: f64, y: f64) -> Mat {
        Mat([x, 0.0, 0.0, y, 0.0, 0.0])
    }
    /// Clockwise in a picture that counts downwards.
    pub fn turned(degrees: f64) -> Mat {
        let (s, c) = degrees.to_radians().sin_cos();
        Mat([c, s, -s, c, 0.0, 0.0])
    }
    pub fn back(&self) -> Option<Mat> {
        let m = &self.0;
        let d = m[0] * m[3] - m[1] * m[2];
        if !d.is_finite() || d.abs() < 1e-12 {
            return None;
        }
        Some(Mat([m[3] / d, -m[1] / d, -m[2] / d, m[0] / d, (m[2] * m[5] - m[3] * m[4]) / d, (m[1] * m[4] - m[0] * m[5]) / d]))
    }
    pub fn finite(&self) -> bool {
        self.0.iter().all(|x| x.is_finite() && x.abs() < 1e9)
    }
}
/// A point with its handles, relative to it.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Node {
    pub p: [f64; 2],
    pub i: [f64; 2],
    pub o: [f64; 2],
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    pub nodes: Vec<Node>,
    pub closed: bool,
}
/// One curve, absolute.
pub type Seg = [[f64; 2]; 4];
fn add(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] + b[0], a[1] + b[1]]
}
fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
fn mul(a: [f64; 2], k: f64) -> [f64; 2] {
    [a[0] * k, a[1] * k]
}
fn lerp(a: [f64; 2], b: [f64; 2], k: f64) -> [f64; 2] {
    add(a, mul(sub(b, a), k))
}
fn len(a: [f64; 2]) -> f64 {
    a[0].hypot(a[1])
}
fn node(p: [f64; 2]) -> Node {
    Node { p, ..Default::default() }
}
fn split(s: &Seg, t: f64) -> (Seg, Seg) {
    let (ab, bc, cd) = (lerp(s[0], s[1], t), lerp(s[1], s[2], t), lerp(s[2], s[3], t));
    let (abc, bcd) = (lerp(ab, bc, t), lerp(bc, cd, t));
    let m = lerp(abc, bcd, t);
    ([s[0], ab, abc, m], [m, bcd, cd, s[3]])
}
fn point(s: &Seg, t: f64) -> [f64; 2] {
    let r = 1.0 - t;
    std::array::from_fn(|i| r * r * r * s[0][i] + 3.0 * r * r * t * s[1][i] + 3.0 * r * t * t * s[2][i] + t * t * t * s[3][i])
}
/// Lengths up to even steps of a curve.
const STEPS: usize = 64;
fn lengths(s: &Seg) -> [f64; STEPS + 1] {
    let (mut l, mut last, mut sum) = ([0.0; STEPS + 1], s[0], 0.0);
    for (i, x) in l.iter_mut().enumerate().skip(1) {
        let q = point(s, i as f64 / STEPS as f64);
        sum += len(sub(q, last));
        *x = sum;
        last = q
    }
    l
}
fn at_length(l: &[f64; STEPS + 1], want: f64) -> f64 {
    if want <= 0.0 || l[STEPS] <= 0.0 {
        return 0.0;
    }
    if want >= l[STEPS] {
        return 1.0;
    }
    let i = l.partition_point(|x| *x <= want).clamp(1, STEPS) - 1;
    (i as f64 + (want - l[i]) / (l[i + 1] - l[i]).max(1e-12)) / STEPS as f64
}
impl Path {
    pub fn segs(&self) -> Vec<Seg> {
        let n = self.nodes.len();
        let m = if self.closed { n } else { n.saturating_sub(1) };
        (0..m)
            .map(|k| {
                let (a, b) = (&self.nodes[k], &self.nodes[(k + 1) % n]);
                // (a line runs evenly)
                if a.o == [0.0; 2] && b.i == [0.0; 2] {
                    return [a.p, lerp(a.p, b.p, 1.0 / 3.0), lerp(a.p, b.p, 2.0 / 3.0), b.p];
                }
                [a.p, add(a.p, a.o), add(b.p, b.i), b.p]
            })
            .collect()
    }
    fn of(segs: &[Seg], closed: bool) -> Path {
        let mut nodes: Vec<Node> = vec![];
        for s in segs {
            match nodes.last_mut() {
                Some(l) => l.o = sub(s[1], s[0]),
                None => nodes.push(Node { p: s[0], i: [0.0; 2], o: sub(s[1], s[0]) }),
            }
            nodes.push(Node { p: s[3], i: sub(s[2], s[3]), o: [0.0; 2] })
        }
        if closed && nodes.len() > 1 {
            let last = nodes.remove(nodes.len() - 1);
            nodes[0].i = last.i
        }
        Path { nodes, closed }
    }
    pub fn through(&self, m: &Mat) -> Path {
        let t = |n: &Node| {
            let p = m.at(n.p);
            Node { p, i: sub(m.at(add(n.p, n.i)), p), o: sub(m.at(add(n.p, n.o)), p) }
        };
        Path { nodes: self.nodes.iter().map(t).collect(), closed: self.closed }
    }
    pub fn length(&self) -> f64 {
        self.segs().iter().map(|s| lengths(s)[STEPS]).sum()
    }
    pub fn reversed(&self) -> Path {
        let mut nodes: Vec<Node> = self.nodes.iter().rev().map(|n| Node { p: n.p, i: n.o, o: n.i }).collect();
        if self.closed && !nodes.is_empty() {
            // it begins where it began
            nodes.rotate_right(1)
        }
        Path { nodes, closed: self.closed }
    }
    pub fn ellipse(p: [f64; 2], s: [f64; 2]) -> Path {
        let (r, t) = ([s[0] / 2.0, s[1] / 2.0], [s[0] / 2.0 * ELLIPSE, s[1] / 2.0 * ELLIPSE]);
        let n = |x: f64, y: f64, i: [f64; 2]| Node { p: [p[0] + x, p[1] + y], i, o: [-i[0], -i[1]] };
        Path { nodes: vec![n(0.0, -r[1], [-t[0], 0.0]), n(r[0], 0.0, [0.0, -t[1]]), n(0.0, r[1], [t[0], 0.0]), n(-r[0], 0.0, [0.0, t[1]])], closed: true }
    }
    pub fn rect(p: [f64; 2], s: [f64; 2], r: f64) -> Path {
        let (l, rt, t, b) = (p[0] - s[0] / 2.0, p[0] + s[0] / 2.0, p[1] - s[1] / 2.0, p[1] + s[1] / 2.0);
        if r <= 0.0 {
            return Path { nodes: [[rt, t], [rt, b], [l, b], [l, t]].map(node).to_vec(), closed: true };
        }
        let r = r.min(s[0].abs() / 2.0).min(s[1].abs() / 2.0);
        let k = r * ELLIPSE;
        let n = |p: [f64; 2], i: [f64; 2], o: [f64; 2]| Node { p, i, o };
        let z = [0.0, 0.0];
        let nodes = vec![
            n([rt, t + r], [0.0, -k], z),
            n([rt, b - r], z, [0.0, k]),
            n([rt - r, b], [k, 0.0], z),
            n([l + r, b], z, [-k, 0.0]),
            n([l, b - r], [0.0, k], z),
            n([l, t + r], z, [0.0, -k]),
            n([l + r, t], [-k, 0.0], z),
            n([rt - r, t], z, [k, 0.0]),
        ];
        Path { nodes, closed: true }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn star(p: [f64; 2], points: f64, turn: f64, or: f64, os: f64, ir: f64, is: f64, star: bool) -> Path {
        let n = points.round().clamp(0.0, 1000.0) as usize;
        if n < 1 {
            return Path::default();
        }
        // (the turn goes the way that the picture does)
        let alpha = turn.to_radians() - std::f64::consts::FRAC_PI_2;
        let theta = std::f64::consts::PI / n as f64;
        let tau = std::f64::consts::TAU;
        let (lo, li) = (tau * or / (4.0 * n as f64) * (os / 100.0), tau * ir / (4.0 * n as f64) * (is / 100.0));
        let mut nodes = vec![];
        let mut put = |r: f64, a: f64, l: f64| {
            let v = [r * a.cos(), r * a.sin()];
            let t = if l != 0.0 && r != 0.0 { mul(v, l / r) } else { [0.0; 2] };
            nodes.push(Node { p: add(p, v), i: [t[1], -t[0]], o: [-t[1], t[0]] })
        };
        for i in 0..n {
            let beta = alpha + i as f64 * theta * 2.0;
            put(or, beta, lo);
            if star {
                put(ir, beta + theta, li)
            }
        }
        Path { nodes, closed: true }
    }
    /// The part between two shares of its length, which may go round.
    pub fn trimmed(&self, from: f64, to: f64) -> Vec<Path> {
        let segs = self.segs();
        let ls: Vec<_> = segs.iter().map(lengths).collect();
        let all: f64 = ls.iter().map(|l| l[STEPS]).sum();
        if all <= 0.0 || to - from <= 1e-9 {
            return vec![];
        }
        if to - from >= 1.0 - 1e-9 {
            return vec![self.clone()];
        }
        let part = |a: f64, b: f64| -> Vec<Seg> {
            let (a, b) = (a * all, b * all);
            let (mut at, mut out) = (0.0, vec![]);
            for (s, l) in segs.iter().zip(&ls) {
                let n = l[STEPS];
                if at + n > a + 1e-9 && at < b - 1e-9 && n > 0.0 {
                    let (x, y) = (at_length(l, a - at), at_length(l, b - at));
                    if y - x > 1e-9 {
                        let head = if y < 1.0 { split(s, y).0 } else { *s };
                        out.push(if x > 0.0 { split(&head, x / y).1 } else { head })
                    }
                }
                at += n
            }
            out
        };
        let shift = from.floor();
        let (a, b) = (from - shift, to - shift);
        if b <= 1.0 + 1e-9 {
            let p = part(a, b.min(1.0));
            return if p.is_empty() { vec![] } else { vec![Path::of(&p, false)] };
        }
        let (tail, head) = (part(a, 1.0), part(0.0, b - 1.0));
        if self.closed {
            // it goes on over its beginning
            let all: Vec<Seg> = tail.into_iter().chain(head).collect();
            return if all.is_empty() { vec![] } else { vec![Path::of(&all, false)] };
        }
        [head, tail].into_iter().filter(|p| !p.is_empty()).map(|p| Path::of(&p, false)).collect()
    }
    /// "Rounded Corners".
    pub fn rounded(&self, r: f64) -> Path {
        let n = self.nodes.len();
        if r <= 0.0 || n < 3 {
            return self.clone();
        }
        let mut out: Vec<Node> = vec![];
        let straight = |a: &Node, b: &Node| {
            let d = sub(b.p, a.p);
            let on = |t: [f64; 2]| (t[0] * d[1] - t[1] * d[0]).abs() <= 1e-3 * len(d).max(1e-9);
            on(a.o) && on(b.i)
        };
        for k in 0..n {
            let c = self.nodes[k];
            let ends = !self.closed && (k == 0 || k == n - 1);
            let (a, b) = (&self.nodes[(k + n - 1) % n], &self.nodes[(k + 1) % n]);
            if ends || !straight(a, &c) || !straight(&c, b) {
                out.push(c);
                continue;
            }
            let to = |q: [f64; 2]| {
                let d = sub(q, c.p);
                let l = len(d);
                if l <= 0.0 { c.p } else { add(c.p, mul(d, (r.min(l / 2.0)) / l)) }
            };
            let (x, y) = (to(a.p), to(b.p));
            out.push(Node { p: x, i: [0.0; 2], o: mul(sub(c.p, x), ELLIPSE) });
            out.push(Node { p: y, i: mul(sub(c.p, y), ELLIPSE), o: [0.0; 2] })
        }
        Path { nodes: out, closed: self.closed }
    }
    /// "Pucker / Bloat".
    pub fn puckered(&self, a: f64) -> Path {
        let n = self.nodes.len();
        if n == 0 || a == 0.0 {
            return self.clone();
        }
        let k = a / 100.0;
        let c = mul(self.nodes.iter().fold([0.0; 2], |s, x| add(s, x.p)), 1.0 / n as f64);
        let f = |x: &Node| {
            let p = lerp(x.p, c, k);
            Node { p, i: sub(lerp(add(x.p, x.i), c, -k), p), o: sub(lerp(add(x.p, x.o), c, -k), p) }
        };
        Path { nodes: self.nodes.iter().map(f).collect(), closed: self.closed }
    }
}
