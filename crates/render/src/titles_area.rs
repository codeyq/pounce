//! Coverage of an outline: the area of every pixel that lies inside, exactly (the sum of signed areas under its edges). CoreGraphics' own masks are
//! up to 14 steps of 8 bits away from it, glyphs drawn by CoreText at their size up to 68.

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Seg {
    Move([f64; 2]),
    Line([f64; 2]),
    Quad([f64; 2], [f64; 2]),
    Cubic([f64; 2], [f64; 2], [f64; 2]),
    Close,
}
/// How far a line may be from the curve it stands for, pixels.
const FLAT: f64 = 1.0 / 400.0;

struct Sheet {
    w: usize,
    h: usize,
    /// Change of the covered part from pixel to pixel along a row.
    a: Vec<f32>,
}
impl Sheet {
    fn line(&mut self, p: [f64; 2], q: [f64; 2]) {
        if p[1] == q[1] {
            return;
        }
        let (dir, p, q) = if p[1] < q[1] { (1.0, p, q) } else { (-1.0, q, p) };
        let slope = (q[0] - p[0]) / (q[1] - p[1]);
        let mut x = p[0];
        if p[1] < 0.0 {
            x -= p[1] * slope
        }
        let top = p[1].max(0.0) as usize;
        let bottom = (q[1].ceil().max(0.0) as usize).min(self.h);
        for y in top..bottom {
            let dy = ((y + 1) as f64).min(q[1]) - (y as f64).max(p[1]);
            if dy <= 0.0 {
                continue;
            }
            let next = x + slope * dy;
            let d = dy * dir;
            let (x0, x1) = if x < next { (x, next) } else { (next, x) };
            let row = y * self.w;
            let last = self.w - 1;
            let mut put = |i: i64, v: f64| {
                let i = i.clamp(0, last as i64) as usize;
                self.a[row + i] += v as f32
            };
            let (f0, c1) = (x0.floor(), x1.ceil());
            let (i0, i1) = (f0 as i64, c1 as i64);
            if i1 <= i0 + 1 {
                // within one column
                let m = 0.5 * (x + next) - f0;
                put(i0, d - d * m);
                put(i0 + 1, d * m);
            } else {
                let s = 1.0 / (x1 - x0);
                let (r0, r1) = (x0 - f0, x1 - c1 + 1.0);
                let a0 = 0.5 * s * (1.0 - r0) * (1.0 - r0);
                let am = 0.5 * s * r1 * r1;
                put(i0, d * a0);
                if i1 == i0 + 2 {
                    put(i0 + 1, d * (1.0 - a0 - am));
                } else {
                    let a1 = s * (1.5 - r0);
                    put(i0 + 1, d * (a1 - a0));
                    for i in i0 + 2..i1 - 1 {
                        put(i, d * s);
                    }
                    let a2 = a1 + (i1 - i0 - 3) as f64 * s;
                    put(i1 - 1, d * (1.0 - a2 - am));
                }
                put(i1, d * am);
            }
            x = next;
        }
    }
    fn coverage(&self) -> Vec<u8> {
        let mut out = vec![0u8; self.w * self.h];
        for (o, a) in out.chunks_mut(self.w).zip(self.a.chunks(self.w)) {
            let mut sum = 0f32;
            for (o, a) in o.iter_mut().zip(a) {
                sum += a;
                *o = (sum.abs().min(1.0) * 255.0 + 0.5) as u8;
            }
        }
        out
    }
}
/// The lines of an outline in pixels: `at` maps its points, y down.
fn lines(path: &[Seg], at: impl Fn([f64; 2]) -> [f64; 2], mut line: impl FnMut([f64; 2], [f64; 2])) {
    let (mut start, mut p) = ([0.0; 2], [0.0; 2]);
    let mix = |a: [f64; 2], b: [f64; 2], t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    for g in path {
        match *g {
            Seg::Move(q) => {
                line(p, start);
                p = at(q);
                start = p;
            }
            Seg::Line(q) => {
                let q = at(q);
                line(p, q);
                p = q;
            }
            Seg::Quad(c, q) => {
                let (c, q) = (at(c), at(q));
                // the largest distance of the curve from its n chords is |p - 2c + q| / (4 n²)
                let far = (p[0] - 2.0 * c[0] + q[0]).hypot(p[1] - 2.0 * c[1] + q[1]);
                let n = ((far / (4.0 * FLAT)).sqrt().ceil() as usize).clamp(1, 400);
                let mut last = p;
                for i in 1..=n {
                    let t = i as f64 / n as f64;
                    let e = if i == n { q } else { mix(mix(p, c, t), mix(c, q, t), t) };
                    line(last, e);
                    last = e;
                }
                p = q;
            }
            Seg::Cubic(c, d, q) => {
                let (c, d, q) = (at(c), at(d), at(q));
                let u = [p[0] - 2.0 * c[0] + d[0], p[1] - 2.0 * c[1] + d[1]];
                let v = [c[0] - 2.0 * d[0] + q[0], c[1] - 2.0 * d[1] + q[1]];
                let far = u[0].hypot(u[1]).max(v[0].hypot(v[1])) * 6.0;
                let n = ((far / (8.0 * FLAT)).sqrt().ceil() as usize).clamp(1, 400);
                let mut last = p;
                for i in 1..=n {
                    let t = i as f64 / n as f64;
                    let e = if i == n {
                        q
                    } else {
                        let (x, y, z) = (mix(p, c, t), mix(c, d, t), mix(d, q, t));
                        mix(mix(x, y, t), mix(y, z, t), t)
                    };
                    line(last, e);
                    last = e;
                }
                p = q;
            }
            Seg::Close => {
                line(p, start);
                p = start;
            }
        }
    }
    line(p, start);
}
fn cut(s: &Sheet, w: usize) -> Vec<u8> {
    s.coverage().chunks(w + 1).flat_map(|r| r[..w].iter().copied()).collect()
}
/// 8-bit coverage of an outline on `w` × `h` pixels; `at` maps its points to pixels, y down. Its parts may touch, but not lie over each other where
/// their edges are.
pub fn fill(path: &[Seg], w: usize, h: usize, at: impl Fn([f64; 2]) -> [f64; 2]) -> Vec<u8> {
    // a column more takes what lies beyond the right edge
    let mut s = Sheet { w: w + 1, h, a: vec![0.0; (w + 1) * h] };
    lines(path, at, |p, q| s.line(p, q));
    cut(&s, w)
}
/// An edge from its top down; `dir`: which way it was drawn.
#[derive(Copy, Clone)]
struct Edge {
    top: f64,
    bottom: f64,
    /// Its x at the height 0, and what that changes by per pixel down.
    x: f64,
    k: f64,
    dir: i32,
}
impl Edge {
    fn at(&self, y: f64) -> f64 {
        self.x + self.k * y
    }
}
/// The same of an outline whose parts lie over each other, as those of the letters of variable fonts do: what any of them covers is covered once
/// (non-zero winding). Between the heights where edges begin, end or cross, their order is the same: the outermost ones bound what is covered.
pub fn unite(path: &[Seg], w: usize, h: usize, at: impl Fn([f64; 2]) -> [f64; 2]) -> Vec<u8> {
    let mut s = Sheet { w: w + 1, h, a: vec![0.0; (w + 1) * h] };
    let mut edges: Vec<Edge> = vec![];
    lines(path, at, |p, q| {
        if p[1] != q[1] && p.iter().chain(&q).all(|v| v.is_finite()) {
            let (dir, a, b) = if p[1] < q[1] { (1, p, q) } else { (-1, q, p) };
            let k = (b[0] - a[0]) / (b[1] - a[1]);
            edges.push(Edge { top: a[1], bottom: b[1], x: a[0] - k * a[1], k, dir })
        }
    });
    edges.sort_by(|a, b| a.top.total_cmp(&b.top));
    let (mut next, mut active): (usize, Vec<Edge>) = (0, vec![]);
    let (mut cuts, mut here): (Vec<f64>, Vec<(f64, usize)>) = (vec![], vec![]);
    for y in 0..h {
        let (y0, y1) = (y as f64, (y + 1) as f64);
        active.retain(|e| e.bottom > y0);
        while next < edges.len() && edges[next].top < y1 {
            if edges[next].bottom > y0 {
                active.push(edges[next])
            }
            next += 1
        }
        if active.is_empty() {
            continue;
        }
        cuts.clear();
        cuts.extend([y0, y1]);
        for (i, e) in active.iter().enumerate() {
            cuts.extend([e.top, e.bottom].into_iter().filter(|v| *v > y0 && *v < y1));
            for f in &active[i + 1..] {
                let k = e.k - f.k;
                if k.abs() > 1e-12 {
                    let c = (f.x - e.x) / k;
                    if c > e.top.max(f.top).max(y0) && c < e.bottom.min(f.bottom).min(y1) {
                        cuts.push(c)
                    }
                }
            }
        }
        cuts.sort_by(f64::total_cmp);
        for c in cuts.windows(2) {
            let (a, b) = (c[0], c[1]);
            if b - a < 1e-10 {
                continue;
            }
            let m = 0.5 * (a + b);
            here.clear();
            here.extend(active.iter().enumerate().filter(|(_, e)| e.top <= m && e.bottom >= m).map(|(i, e)| (e.at(m), i)));
            here.sort_by(|p, q| p.0.total_cmp(&q.0));
            let mut wind = 0;
            for (_, i) in &here {
                let e = &active[*i];
                let was = wind;
                wind += e.dir;
                let (p, q) = ([e.at(a), a], [e.at(b), b]);
                match (was == 0, wind == 0) {
                    (true, false) => s.line(p, q),
                    (false, true) => s.line(q, p),
                    _ => {}
                }
            }
        }
    }
    cut(&s, w)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Seg> {
        vec![Seg::Move([x0, y0]), Seg::Line([x1, y0]), Seg::Line([x1, y1]), Seg::Line([x0, y1]), Seg::Close]
    }
    #[test]
    fn areas_are_exact() {
        let id = |p| p;
        let a = fill(&rect(1.25, 1.5, 3.5, 3.0), 6, 5, id);
        let want = |x: usize, y: usize| {
            let o = |a: f64, b: f64, i: usize| ((i + 1) as f64).min(b) - (i as f64).max(a);
            (o(1.25, 3.5, x).max(0.0) * o(1.5, 3.0, y).max(0.0) * 255.0).round() as i32
        };
        for y in 0..5 {
            for x in 0..6 {
                assert!((a[y * 6 + x] as i32 - want(x, y)).abs() <= 1, "{x} {y}: {} {}", a[y * 6 + x], want(x, y));
            }
        }
        // a circle of cubics: its area, whatever its place
        let k = 0.5522847498;
        for (cx, cy) in [(20.0, 20.0), (20.37, 19.81)] {
            let r = 14.3;
            let p = |x: f64, y: f64| [cx + x * r, cy + y * r];
            let path = [
                Seg::Move(p(1.0, 0.0)),
                Seg::Cubic(p(1.0, k), p(k, 1.0), p(0.0, 1.0)),
                Seg::Cubic(p(-k, 1.0), p(-1.0, k), p(-1.0, 0.0)),
                Seg::Cubic(p(-1.0, -k), p(-k, -1.0), p(0.0, -1.0)),
                Seg::Cubic(p(k, -1.0), p(1.0, -k), p(1.0, 0.0)),
                Seg::Close,
            ];
            let sum: f64 = fill(&path, 40, 40, id).iter().map(|v| *v as f64 / 255.0).sum();
            let area = std::f64::consts::PI * r * r;
            assert!((sum / area - 1.0).abs() < 1e-3, "{sum} {area}");
        }
        // a hole, and two that lie over each other
        let mut p = rect(1.0, 1.0, 9.0, 9.0);
        p.extend([Seg::Move([3.0, 3.0]), Seg::Line([3.0, 7.0]), Seg::Line([7.0, 7.0]), Seg::Line([7.0, 3.0]), Seg::Close]);
        let a = fill(&p, 10, 10, id);
        assert_eq!((a[5 * 10 + 5], a[2 * 10 + 2], a[0]), (0, 255, 0));
        let mut p = rect(1.0, 1.0, 5.0, 5.0);
        p.extend(rect(3.0, 3.0, 8.0, 8.0));
        let a = fill(&p, 10, 10, id);
        assert_eq!((a[4 * 10 + 4], a[2 * 10 + 2], a[7 * 10 + 7], a[10 + 7]), (255, 255, 255, 0));
        // what reaches out of the picture is cut, not folded
        let a = fill(&rect(-5.0, -5.0, 20.0, 3.5), 6, 6, id);
        assert!(
            a[..18].iter().all(|v| *v == 255) && a[18..24].iter().all(|v| (*v as i32 - 128).abs() <= 1) && a[24..].iter().all(|v| *v == 0),
            "{a:?}"
        );
    }
    #[test]
    fn parts_that_lie_over_each_other_count_once() {
        let id = |p| p;
        // two squares whose edges cross inside of pixels: exact areas
        let (p, q) = ((1.3, 1.2, 5.6, 5.7), (3.4, 3.1, 8.9, 8.5));
        for back in [false, true] {
            let mut path = rect(p.0, p.1, p.2, p.3);
            // drawn the other way around it is still there
            path.extend(if back { rect(q.0, q.3, q.2, q.1) } else { rect(q.0, q.1, q.2, q.3) });
            let a = unite(&path, 10, 10, id);
            if back {
                // opposite ways take each other away where they lie over each other
                assert_eq!(a[4 * 10 + 4], 0);
                continue;
            }
            for y in 0..10 {
                for x in 0..10 {
                    let o = |a: f64, b: f64, i: usize| (((i + 1) as f64).min(b) - (i as f64).max(a)).max(0.0);
                    let of = |r: (f64, f64, f64, f64)| o(r.0, r.2, x) * o(r.1, r.3, y);
                    let both = o(p.0.max(q.0), p.2.min(q.2), x) * o(p.1.max(q.1), p.3.min(q.3), y);
                    let want = ((of(p) + of(q) - both) * 255.0).round() as i32;
                    assert!((a[y * 10 + x] as i32 - want).abs() <= 1, "{x} {y}: {} {want}", a[y * 10 + x]);
                }
            }
        }
        // without such parts both are the same; a star that crosses itself has no hole; any outline against 16 x 16 points a pixel
        let mut seed = 11u64;
        let mut rnd = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) % 4000) as f64 / 100.0 - 8.0
        };
        for _ in 0..60 {
            let n = 3 + (rnd().abs() as usize) % 6;
            let pts: Vec<[f64; 2]> = (0..n).map(|_| [rnd(), rnd()]).collect();
            let mut path = vec![Seg::Move(pts[0])];
            path.extend(pts[1..].iter().map(|p| Seg::Line(*p)));
            path.push(Seg::Close);
            let a = unite(&path, 24, 24, id);
            let inside = |x: f64, y: f64| {
                let mut w = 0;
                for i in 0..n {
                    let (p, q) = (pts[i], pts[(i + 1) % n]);
                    if (p[1] <= y) != (q[1] <= y) && p[0] + (y - p[1]) / (q[1] - p[1]) * (q[0] - p[0]) < x {
                        w += if p[1] < q[1] { 1 } else { -1 }
                    }
                }
                w != 0
            };
            let (mut worst, mut sum) = (0.0f64, 0.0f64);
            for y in 0..24 {
                for x in 0..24 {
                    let k = (0..256).filter(|k| inside(x as f64 + ((k % 16) as f64 + 0.5) / 16.0, y as f64 + ((k / 16) as f64 + 0.5) / 16.0)).count();
                    let d = a[y * 24 + x] as f64 / 255.0 - k as f64 / 256.0;
                    worst = worst.max(d.abs());
                    sum += d;
                }
            }
            assert!(worst < 0.08 && sum.abs() < 0.6, "{pts:?}: {worst} {sum}");
        }
    }
    #[test]
    fn any_outline_is_drawn() {
        let mut seed = 5u64;
        let mut rnd = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) % 4000) as f64 / 100.0 - 8.0
        };
        for _ in 0..400 {
            let mut p = vec![Seg::Move([rnd(), rnd()])];
            for k in 0..12 {
                p.push(match k % 4 {
                    0 => Seg::Line([rnd(), rnd()]),
                    1 => Seg::Quad([rnd(), rnd()], [rnd(), rnd()]),
                    2 => Seg::Cubic([rnd(), rnd()], [rnd(), rnd()], [rnd(), rnd()]),
                    _ => Seg::Move([rnd(), rnd()]),
                })
            }
            assert_eq!(fill(&p, 24, 24, |p| p).len(), 24 * 24);
        }
    }
}
