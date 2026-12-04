//! Bodies: boxes, balls, tubes, and what outlines become when they are given a depth.
use crate::math::{V, add, cross, mul, sub, unit};
use crate::mesh::{Mesh, Soup};
use crate::outline::{self, P, Region};
use std::f64::consts::{PI, TAU};

/// What a solid is made as. Sizes are whole widths, middles are at 0.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Shape {
    Plane,
    Disc,
    Box,
    Ball,
    Cylinder,
    Cone,
    /// Share of the thickness of the tube in the whole.
    Torus(f64),
    Capsule,
}
fn v(x: f64, y: f64, z: f64) -> V {
    [x, y, z]
}
/// A grid of places with normals and texture places, as two triangles for every field. `at`: 0..1 along and across.
fn grid(s: &mut Soup, nu: usize, nv: usize, face: u32, at: impl Fn(f64, f64) -> (V, V)) {
    let p = |i: usize, j: usize| at(i as f64 / nu as f64, j as f64 / nv as f64);
    let uv = |i: usize, j: usize| [i as f64 / nu as f64, j as f64 / nv as f64];
    for j in 0..nv {
        for i in 0..nu {
            let (a, b, c, d) = (p(i, j), p(i + 1, j), p(i + 1, j + 1), p(i, j + 1));
            let (ua, ub, uc, ud) = (uv(i, j), uv(i + 1, j), uv(i + 1, j + 1), uv(i, j + 1));
            s.push([a.0, b.0, c.0], Some([a.1, b.1, c.1]), [ua, ub, uc], 0, face);
            s.push([a.0, c.0, d.0], Some([a.1, c.1, d.1]), [ua, uc, ud], 0, face)
        }
    }
}
fn disc(s: &mut Soup, n: usize, face: u32, y: f64, up: f64, r: [f64; 2]) {
    let p = |i: usize| (i as f64 / n as f64 * TAU).sin_cos();
    for i in 0..n {
        let ((s0, c0), (s1, c1)) = (p(i), p((i + 1) % n));
        let nrm = v(0., up, 0.);
        let (a, b) = (v(c0 * r[0], y, s0 * r[1]), v(c1 * r[0], y, s1 * r[1]));
        let uv = [[0.5, 0.5], [0.5 + c0 * 0.5, 0.5 + s0 * 0.5], [0.5 + c1 * 0.5, 0.5 + s1 * 0.5]];
        s.push([v(0., y, 0.), a, b], Some([nrm; 3]), uv, 0, face)
    }
}
/// `around`: pieces of a circle.
pub fn solid(shape: Shape, size: V, around: usize) -> Mesh {
    let mut s = Soup::default();
    let [w, h, d] = size.map(|x| x.abs() * 0.5);
    let n = around.clamp(3, 512);
    // what is round has the normals of the ellipsoid that it is
    let round = |c: V, e: V| unit(std::array::from_fn(|i| if e[i] > 1e-9 { c[i] / e[i] } else { 0.0 }));
    match shape {
        // it looks at whoever sees it from in front
        Shape::Plane => grid(&mut s, 1, 1, 0, |x, y| (v((2. * x - 1.) * w, (2. * y - 1.) * h, 0.), v(0., 0., -1.))),
        Shape::Disc => {
            for i in 0..n {
                let ((s0, c0), (s1, c1)) = ((i as f64 / n as f64 * TAU).sin_cos(), ((i + 1) as f64 / n as f64 * TAU).sin_cos());
                let uv = [[0.5, 0.5], [0.5 + c0 * 0.5, 0.5 + s0 * 0.5], [0.5 + c1 * 0.5, 0.5 + s1 * 0.5]];
                s.push([v(0., 0., 0.), v(c0 * w, s0 * h, 0.), v(c1 * w, s1 * h, 0.)], Some([v(0., 0., -1.); 3]), uv, 0, 0)
            }
        }
        Shape::Box => {
            // right, down and normal of every face, as it is seen from outside
            let faces = [
                (v(1., 0., 0.), v(0., 1., 0.), v(0., 0., -1.)),
                (v(0., 0., 1.), v(0., 1., 0.), v(1., 0., 0.)),
                (v(-1., 0., 0.), v(0., 1., 0.), v(0., 0., 1.)),
                (v(0., 0., -1.), v(0., 1., 0.), v(-1., 0., 0.)),
                (v(1., 0., 0.), v(0., 0., -1.), v(0., -1., 0.)),
                (v(1., 0., 0.), v(0., 0., 1.), v(0., 1., 0.)),
            ];
            for (i, (r, dn, nrm)) in faces.into_iter().enumerate() {
                grid(&mut s, 1, 1, i as u32, |x, y| {
                    let p = add(nrm, add(mul(r, 2. * x - 1.), mul(dn, 2. * y - 1.)));
                    (v(p[0] * w, p[1] * h, p[2] * d), nrm)
                })
            }
        }
        Shape::Ball => grid(&mut s, n, (n / 2).max(2), 0, |x, y| {
            let ((sx, cx), (sy, cy)) = ((x * TAU).sin_cos(), (y * PI).sin_cos());
            // the middle of a picture looks at whoever sees it
            let p = v(-sx * sy * -1., -cy, cx * sy);
            let p = v(-p[0], p[1], p[2]);
            (v(p[0] * w, p[1] * h, p[2] * d), round(p, v(w, h, d)))
        }),
        Shape::Cylinder => {
            grid(&mut s, n, 1, 0, |x, y| {
                let (sx, cx) = (x * TAU).sin_cos();
                (v(-sx * w, (2. * y - 1.) * h, cx * d), round(v(-sx, 0., cx), v(w, 0., d)))
            });
            disc(&mut s, n, 1, -h, -1., [w, d]);
            disc(&mut s, n, 2, h, 1., [w, d])
        }
        Shape::Cone => {
            let slope = w.max(d) / (2. * h).max(1e-9);
            grid(&mut s, n, 1, 0, |x, y| {
                let (sx, cx) = (x * TAU).sin_cos();
                let nrm = round(v(-sx, 0., cx), v(w, 0., d));
                (v(-sx * w * y, (2. * y - 1.) * h, cx * d * y), unit(v(nrm[0], -slope, nrm[2])))
            });
            disc(&mut s, n, 2, h, 1., [w, d])
        }
        Shape::Torus(t) => {
            let r = (t.clamp(0.01, 0.99) * w * 0.5).min(h.max(1e-6));
            let big = w - r;
            let k = d / w.max(1e-9);
            let tall = h / r.max(1e-9);
            let tall = tall.min(1.0);
            grid(&mut s, n, (n / 2).max(3), 0, |x, y| {
                let ((sx, cx), (sy, cy)) = ((x * TAU).sin_cos(), (y * TAU).sin_cos());
                let p = v(-sx * (big + r * cy), r * sy * tall, cx * (big + r * cy) * k);
                (p, unit(v(-sx * cy, sy, cx * cy)))
            })
        }
        Shape::Capsule => {
            let r = w.min(h);
            let half = h - r;
            let m = (n / 4).max(2);
            grid(&mut s, n, m * 2 + 1, 0, |x, y| {
                let k = y * (m * 2 + 1) as f64;
                let (a, off) = if k <= m as f64 { (k / m as f64 * PI * 0.5, -half) } else { ((k - 1.0) / m as f64 * PI * 0.5, half) };
                let ((sx, cx), (sy, cy)) = ((x * TAU).sin_cos(), a.sin_cos());
                let p = v(-sx * sy, -cy, cx * sy);
                (v(p[0] * r, p[1] * r + off, p[2] * r * d / w.max(1e-9)), p)
            })
        }
    }
    Mesh::new(s)
}

/// How outlines become bodies.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Extrude {
    pub depth: f64,
    /// How far the front is drawn in and the edge goes back.
    pub bevel: f64,
    pub edge: Edge,
    /// The back too.
    pub both: bool,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Edge {
    /// Straight.
    Flat,
    /// A quarter of a circle outwards.
    Round,
    /// A quarter of a circle inwards.
    Hollow,
    /// A step, then straight.
    Step,
}
/// Materials of a body: what is in front, at its sides, on its bevel, at its back.
pub const FRONT: u32 = 0;
pub const SIDE: u32 = 1;
pub const BEVEL: u32 = 2;
pub const BACK: u32 = 3;
/// Corners where lines turn by less are smooth.
const SMOOTH: f64 = 0.82;
/// The front is at z 0, the back at `depth`. Lines have y down, as in the picture.
pub fn extrude(lines: Vec<Vec<P>>, e: &Extrude) -> Soup {
    let mut s = Soup::default();
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for p in lines.iter().flatten() {
        lo = [lo[0].min(p[0]), lo[1].min(p[1])];
        hi = [hi[0].max(p[0]), hi[1].max(p[1])]
    }
    let wide = [(hi[0] - lo[0]).max(1e-9), (hi[1] - lo[1]).max(1e-9)];
    let uv = move |p: P| [(p[0] - lo[0]) / wide[0], (p[1] - lo[1]) / wide[1]];
    let depth = e.depth.max(0.0);
    let bevel = e.bevel.max(0.0).min(if e.both { depth * 0.5 } else { depth });
    // how much is drawn in and how far back, from the front to where the side begins
    let steps: Vec<(f64, f64)> = if bevel <= 0.0 {
        vec![(0.0, 0.0)]
    } else {
        let q = |n: usize, f: &dyn Fn(f64) -> (f64, f64)| (0..=n).map(|i| f(i as f64 / n as f64 * PI * 0.5)).collect::<Vec<_>>();
        match e.edge {
            Edge::Flat => vec![(1.0, 0.0), (0.0, 1.0)],
            Edge::Round => q(8, &|a| (1.0 - a.sin(), 1.0 - a.cos())),
            Edge::Hollow => q(8, &|a| (a.cos(), a.sin())),
            Edge::Step => vec![(1.0, 0.0), (1.0, 0.35), (0.5, 0.35), (0.0, 1.0)],
        }
    };
    for r in outline::regions(lines) {
        let ways = outline::inwards(&r, bevel);
        let drawn = |k: f64| -> Vec<Vec<P>> {
            r.lines
                .iter()
                .zip(&ways)
                .map(|(c, w)| c.iter().zip(w).map(|(p, (d, by))| [p[0] + d[0] * by * k, p[1] + d[1] * by * k]).collect())
                .collect()
        };
        let top = Region { lines: drawn(steps[0].0) };
        let flat: Vec<P> = top.lines.iter().flatten().copied().collect();
        for t in outline::triangles(&top) {
            let p = t.map(|i| flat[i]);
            s.push(p.map(|p| v(p[0], p[1], 0.)), Some([v(0., 0., -1.); 3]), p.map(uv), FRONT, 0)
        }
        let base = if e.both { Region { lines: drawn(steps[0].0) } } else { Region { lines: r.lines.clone() } };
        let flat: Vec<P> = base.lines.iter().flatten().copied().collect();
        if depth > 0.0 {
            for t in outline::triangles(&base) {
                let p = [t[0], t[2], t[1]].map(|i| flat[i]);
                s.push(p.map(|p| v(p[0], p[1], depth)), Some([v(0., 0., 1.); 3]), p.map(uv), BACK, 0)
            }
        }
        // rings from the front to the back
        let mut rings: Vec<(Vec<Vec<P>>, f64, u32)> = vec![];
        for (k, z) in &steps {
            rings.push((drawn(*k), z * bevel, BEVEL))
        }
        if depth > 0.0 {
            if e.both && bevel > 0.0 {
                for (i, (k, z)) in steps.iter().rev().enumerate() {
                    rings.push((drawn(*k), depth - z * bevel, if i == 0 { SIDE } else { BEVEL }))
                }
            } else {
                rings.push((r.lines.clone(), depth, SIDE))
            }
        }
        for w in rings.windows(2) {
            let ((a, za, _), (b, zb, mat)) = (&w[0], &w[1]);
            for c in 0..a.len() {
                let n = a[c].len();
                let way = |i: usize| -> P {
                    let (p, q) = (r.lines[c][i % n], r.lines[c][(i + 1) % n]);
                    let l = (q[0] - p[0]).hypot(q[1] - p[1]).max(1e-12);
                    [(q[0] - p[0]) / l, (q[1] - p[1]) / l]
                };
                let quad = |i: usize| {
                    let j = (i + 1) % n;
                    [v(a[c][i][0], a[c][i][1], *za), v(a[c][j][0], a[c][j][1], *za), v(b[c][j][0], b[c][j][1], *zb), v(b[c][i][0], b[c][i][1], *zb)]
                };
                let normal = |i: usize| {
                    let q = quad(i % n);
                    // outside is to the right of the line
                    let m = cross(sub(q[1], q[0]), sub(q[3], q[0]));
                    let m = if m == [0.0; 3] { cross(sub(q[1], q[0]), sub(q[2], q[1])) } else { m };
                    unit(m)
                };
                let mut along = 0.0;
                for i in 0..n {
                    let q = quad(i);
                    let own = normal(i);
                    let d = way(i);
                    let (before, after) = (way(i + n - 1), way(i + 1));
                    let join = |o: P, m: V| if d[0] * o[0] + d[1] * o[1] > SMOOTH { unit(add(own, m)) } else { own };
                    let (n0, n1) = (join(before, normal(i + n - 1)), join(after, normal(i + 1)));
                    let long = (q[1][0] - q[0][0]).hypot(q[1][1] - q[0][1]);
                    let (u0, u1) = (along / wide[0], (along + long) / wide[0]);
                    let (v0, v1) = (za / wide[1], zb / wide[1]);
                    along += long;
                    let face = 1 + c as u32;
                    s.push([q[0], q[3], q[2]], Some([n0, n0, n1]), [[u0, v0], [u0, v1], [u1, v1]], *mat, face);
                    s.push([q[0], q[2], q[1]], Some([n0, n1, n1]), [[u0, v0], [u1, v1], [u1, v0]], *mat, face)
                }
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{dot, len};
    /// Volume by the theorem of Gauss, and whether every normal looks to the side that its triangle turns to.
    fn volume(m: &Mesh) -> (f64, bool) {
        let f = |p: [f32; 3]| p.map(f64::from);
        let mut s = 0.0;
        let mut same = true;
        for (t, a) in m.tris.iter().zip(&m.attrs) {
            let (p, q, r) = (f(t.p0), f(t.p1), f(t.p2));
            let g = cross(sub(q, p), sub(r, p));
            s += dot(p, cross(q, r)) / 6.0;
            same &= [a.n0, a.n1, a.n2].iter().all(|n| dot(f(*n), unit(g)) > 0.2)
        }
        (s, same)
    }
    #[test]
    fn solids_have_their_volume_and_look_outwards() {
        let z = [200.0, 300.0, 100.0];
        let e = |a: f64, b: f64| assert!((a / b - 1.0).abs() < 0.01, "{a} of {b}");
        for (s, want) in [
            (Shape::Box, 6e6),
            (Shape::Ball, 4.0 / 3.0 * PI * 100.0 * 150.0 * 50.0),
            (Shape::Cylinder, PI * 100.0 * 50.0 * 300.0),
            (Shape::Cone, PI * 100.0 * 50.0 * 300.0 / 3.0),
        ] {
            let (got, same) = volume(&solid(s, z, 128));
            e(got.abs(), want);
            assert!(same && got > 0.0, "{s:?}: {got} {same}")
        }
        let (t, same) = volume(&solid(Shape::Torus(0.4), [200.0; 3], 160));
        e(t, 2.0 * PI * PI * 60.0 * 40.0f64.powi(2) / 1.0 * 0.25 * (20.0f64 / 20.0) * ((100.0 - 20.0) / 60.0));
        assert!(same);
        let (c, same) = volume(&solid(Shape::Capsule, [100.0, 300.0, 100.0], 160));
        e(c, PI * 2500.0 * 200.0 + 4.0 / 3.0 * PI * 125000.0);
        assert!(same);
        for s in [Shape::Plane, Shape::Disc] {
            let m = solid(s, z, 64);
            assert!(m.attrs.iter().zip(&m.tris).all(|(a, t)| {
                let f = |p: [f32; 3]| p.map(f64::from);
                a.n0 == [0., 0., -1.] && dot(cross(sub(f(t.p1), f(t.p0)), sub(f(t.p2), f(t.p0))), f(a.n0)).abs() > 0.0
            }))
        }
    }
    #[test]
    fn bodies_of_outlines_are_closed() {
        let square = vec![[0., 0.], [100., 0.], [100., 100.], [0., 100.]];
        let hole = vec![[30., 30.], [70., 30.], [70., 70.], [30., 70.]];
        let m = |e: Extrude| Mesh::new(extrude(vec![square.clone(), hole.clone()], &e));
        let plain = Extrude { depth: 20.0, bevel: 0.0, edge: Edge::Flat, both: false };
        let (got, same) = volume(&m(plain));
        assert!((got.abs() - 8400.0 * 20.0).abs() < 1e-3 && same && got > 0.0, "{got} {same}");
        for edge in [Edge::Flat, Edge::Round, Edge::Hollow, Edge::Step] {
            for both in [false, true] {
                let b = m(Extrude { depth: 20.0, bevel: 5.0, edge, both });
                let (got, _) = volume(&b);
                assert!(got < 8400.0 * 20.0 && got > 8400.0 * 12.0, "{edge:?} {both}: {got}");
                // closed: what goes through it goes in as often as out
                let edges = open_edges(&b);
                assert_eq!(edges, 0, "{edge:?} {both}");
                assert_eq!(b.mats, 4)
            }
        }
        // flat bevels take away what they are: mitred prisms around the outline and around the hole
        let (got, _) = volume(&m(Extrude { depth: 20.0, bevel: 5.0, edge: Edge::Flat, both: false }));
        let side = |l: f64| 4.0 * (l * 25.0 / 2.0);
        let want = 8400.0 * 20.0 - (side(100.0) - 4.0 * 2.0 * 125.0 / 6.0 * 1.0) - (side(40.0) + 4.0 * 2.0 * 125.0 / 6.0);
        assert!((got - want).abs() < 1.0, "{got} {want}")
    }
    /// Edges that are not met once in each direction.
    fn open_edges(m: &Mesh) -> usize {
        use std::collections::HashMap;
        let k = |p: [f32; 3]| p.map(|v| (v * 1000.0).round() as i64);
        let mut e: HashMap<([i64; 3], [i64; 3]), i32> = HashMap::new();
        for t in &m.tris {
            let p = [k(t.p0), k(t.p1), k(t.p2)];
            for i in 0..3 {
                let (a, b) = (p[i], p[(i + 1) % 3]);
                if a < b { *e.entry((a, b)).or_default() += 1 } else { *e.entry((b, a)).or_default() -= 1 }
            }
        }
        e.values().filter(|v| **v != 0).count()
    }
    #[test]
    fn nothing_is_longer_than_one() {
        let m = solid(Shape::Ball, [10.0; 3], 32);
        assert!(m.attrs.iter().all(|a| (len(a.n0.map(f64::from)) - 1.0).abs() < 1e-5))
    }
}
