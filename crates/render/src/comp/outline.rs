//! Outlines on the CPU: curves to lines, trimming, dashes, strokes with joins and caps, ready-made shapes. Frame pixels, y down.
use pn_model::vector::{VPoint, cubic};

pub(crate) type P = [f64; 2];
/// A flattened outline.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Line {
    pub pts: Vec<P>,
    pub closed: bool,
    /// Soft band inside and outside at every point; empty: hard.
    pub feather: Vec<[f64; 2]>,
}
pub(crate) fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}
pub(crate) fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1]]
}
pub(crate) fn mul(a: P, k: f64) -> P {
    [a[0] * k, a[1] * k]
}
pub(crate) fn len(a: P) -> f64 {
    a[0].hypot(a[1])
}
fn dist_to(p: P, a: P, b: P) -> f64 {
    let (e, v) = (sub(b, a), sub(p, a));
    let k = ((v[0] * e[0] + v[1] * e[1]) / (e[0] * e[0] + e[1] * e[1]).max(1e-18)).clamp(0.0, 1.0);
    len(sub(v, mul(e, k)))
}
/// Points of a cubic (without the first) so that no chord is further than `tol` from it.
fn flatten(a: P, h1: P, h2: P, b: P, tol: f64, out: &mut Vec<(P, f64)>) {
    let flat = dist_to(h1, a, b).max(dist_to(h2, a, b));
    // a chord over 1/n of it is at most the second derivative / 8 n² away, and that is at most six times the larger second difference
    let second = |p: P, q: P, r: P| len(add(sub(p, q), sub(r, q)));
    let n = ((second(a, h1, h2).max(second(h1, h2, b)) * 0.75 / tol).max(0.0).sqrt().ceil() as usize).clamp(1, 256);
    let straight = flat < 1e-9;
    let n = if straight { 1 } else { n.max(2) };
    for i in 1..=n {
        let t = i as f64 / n as f64;
        out.push((if i == n { b } else { cubic(a, h1, h2, b, t) }, t))
    }
}
/// Points of a cubic without its first.
pub(crate) fn curve(a: P, h1: P, h2: P, b: P, tol: f64) -> impl Iterator<Item = P> {
    let mut out = vec![];
    flatten(a, h1, h2, b, tol, &mut out);
    out.into_iter().map(|x| x.0)
}
/// An outline in frame pixels. `map`: its points -> frame pixels; `k`: px per px@1080.
pub(crate) fn line(points: &[VPoint], open: bool, map: &dyn Fn(P) -> P, k: f64, tol: f64) -> Line {
    let n = points.len();
    let soft = points.iter().any(|p| p.feather != [0.0; 2]);
    let at = |p: [f32; 2]| map([p[0] as f64, p[1] as f64]);
    let f = |p: &VPoint| p.feather.map(|x| x as f64 * k);
    let mut l = Line { closed: !open, ..Default::default() };
    if n == 0 {
        return l;
    }
    l.pts.push(at(points[0].p));
    if soft {
        l.feather.push(f(&points[0]))
    }
    for i in 0..if open { n - 1 } else { n } {
        let (a, b) = (&points[i], &points[(i + 1) % n]);
        let mut out = vec![];
        flatten(at(a.p), at(a.h_out), at(b.h_in), at(b.p), tol, &mut out);
        let (fa, fb) = (f(a), f(b));
        let last = i + 1 == n;
        for (j, (p, t)) in out.iter().enumerate() {
            if last && j + 1 == out.len() {
                break;
            }
            l.pts.push(*p);
            if soft {
                l.feather.push([0, 1].map(|c| fa[c] + (fb[c] - fa[c]) * t))
            }
        }
    }
    l
}
impl Line {
    pub fn closed(pts: Vec<P>) -> Line {
        Line { pts, closed: true, feather: vec![] }
    }
    fn lengths(&self) -> Vec<f64> {
        let n = self.pts.len();
        let m = if self.closed { n } else { n.saturating_sub(1) };
        (0..m).map(|i| len(sub(self.pts[(i + 1) % n], self.pts[i]))).collect()
    }
    /// The piece from `a` to `b` along it (closed ones go around).
    fn piece(&self, d: &[f64], a: f64, b: f64) -> Line {
        let total: f64 = d.iter().sum();
        let n = self.pts.len();
        let mut out = Line::default();
        if total <= 0.0 || b - a <= 1e-9 {
            return out;
        }
        let at = |x: f64| -> (usize, f64) {
            let mut x = if self.closed { x.rem_euclid(total) } else { x.clamp(0.0, total) };
            for (i, l) in d.iter().enumerate() {
                if x <= *l || i + 1 == d.len() {
                    return (i, if *l > 0.0 { (x / l).min(1.0) } else { 0.0 });
                }
                x -= l
            }
            (0, 0.0)
        };
        let point = |(i, t): (usize, f64)| {
            let (p, q) = (self.pts[i], self.pts[(i + 1) % n]);
            add(p, mul(sub(q, p), t))
        };
        let (mut i, t) = at(a);
        out.pts.push(point((i, t)));
        let mut pos = a + d[i] * (1.0 - t);
        while pos < b - 1e-9 && out.pts.len() < 1 << 16 {
            i += 1;
            if i == d.len() {
                if !self.closed {
                    break;
                }
                i = 0
            }
            out.pts.push(self.pts[i]);
            pos += d[i]
        }
        let (j, u) = at(b);
        out.pts.push(point((j, u)));
        out.pts.dedup_by(|x, y| len(sub(*x, *y)) < 1e-9);
        out
    }
    /// What is left between two shares of the length, moved by `offset` shares.
    pub fn trimmed(&self, start: f64, end: f64, offset: f64) -> Option<Line> {
        let (a, b) = (start.min(end), start.max(end));
        if a <= 0.0 && b >= 1.0 {
            return Some(self.clone());
        }
        let d = self.lengths();
        let total: f64 = d.iter().sum();
        if b - a <= 0.0 || total <= 0.0 {
            return None;
        }
        if self.closed {
            return Some(self.piece(&d, (a + offset) * total, (b + offset) * total));
        }
        let (a, b) = ((a + offset).clamp(0.0, 1.0), (b + offset).clamp(0.0, 1.0));
        (b > a).then(|| self.piece(&d, a * total, b * total))
    }
    pub fn dashed(&self, dash: f64, gap: f64, offset: f64) -> Vec<Line> {
        let d = self.lengths();
        let total: f64 = d.iter().sum();
        let step = dash + gap;
        if dash <= 0.0 || step <= 1e-3 || total <= 0.0 || total / step > 4000.0 {
            return vec![self.clone()];
        }
        let mut out = vec![];
        // around a closed outline the pattern fits a whole number of times
        let (step, dash) = match self.closed {
            true => {
                let k = total / (total / step).round().max(1.0) / step;
                (step * k, dash * k)
            }
            false => (step, dash),
        };
        let mut x = -(offset.rem_euclid(step));
        if self.closed {
            while x < total - 1e-6 - (offset.rem_euclid(step)) {
                out.push(self.piece(&d, x, x + dash));
                x += step
            }
        } else {
            while x < total {
                let (a, b) = (x.max(0.0), (x + dash).min(total));
                if b > a {
                    out.push(self.piece(&d, a, b))
                }
                x += step
            }
        }
        out.retain(|l| l.pts.len() > 1);
        out
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Join {
    Miter,
    Round,
    Bevel,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Cap {
    Butt,
    Round,
    Square,
}
#[derive(Copy, Clone, Debug)]
pub(crate) struct Stroke {
    pub width: f64,
    pub join: Join,
    pub cap: Cap,
    pub miter: f64,
}
/// Pieces (all turning the same way) whose union is the stroke of a line.
pub(crate) fn stroke(l: &Line, s: &Stroke, tol: f64) -> Vec<Vec<P>> {
    let r = s.width * 0.5;
    let mut pts = l.pts.clone();
    pts.dedup_by(|a, b| len(sub(*a, *b)) < 1e-9);
    if l.closed && pts.len() > 1 && len(sub(pts[0], pts[pts.len() - 1])) < 1e-9 {
        pts.pop();
    }
    let n = pts.len();
    let mut out: Vec<Vec<P>> = vec![];
    if r <= 0.0 || n == 0 {
        return out;
    }
    let steps = |angle: f64| ((angle.abs() / (2.0 * (1.0 - (tol / r).min(1.0)).acos().max(0.05))).ceil() as usize).clamp(1, 256);
    let fan = |c: P, from: f64, sweep: f64| -> Vec<P> {
        let k = steps(sweep);
        (0..=k).map(|i| from + sweep * i as f64 / k as f64).map(|a| add(c, [a.cos() * r, a.sin() * r])).collect()
    };
    let put = |out: &mut Vec<Vec<P>>, mut p: Vec<P>| {
        let area: f64 = (0..p.len()).map(|i| (p[i], p[(i + 1) % p.len()])).map(|(a, b)| a[0] * b[1] - a[1] * b[0]).sum();
        if area.abs() < 1e-12 {
            return;
        }
        if area < 0.0 {
            p.reverse()
        }
        out.push(p)
    };
    if n == 1 {
        match s.cap {
            Cap::Round => put(&mut out, fan(pts[0], 0.0, std::f64::consts::TAU)),
            Cap::Square => put(&mut out, vec![[-r, -r], [r, -r], [r, r], [-r, r]].into_iter().map(|d| add(pts[0], d)).collect()),
            Cap::Butt => {}
        }
        return out;
    }
    let m = if l.closed && n > 2 { n } else { n - 1 };
    let dir = |i: usize| {
        let d = sub(pts[(i + 1) % n], pts[i]);
        mul(d, 1.0 / len(d))
    };
    let normal = |d: P| [-d[1] * r, d[0] * r];
    // on the inner side of a corner the sides of its two pieces meet, so that no pixel is covered twice; none where the curve is tighter than the stroke
    let inner_of = |i: usize| -> Option<(P, bool)> {
        if m != n && (i == 0 || i + 1 == n) {
            return None;
        }
        let (d0, d1) = (dir((i + m - 1) % m), dir(i % m));
        let (cross, dot) = (d0[0] * d1[1] - d0[1] * d1[0], d0[0] * d1[0] + d0[1] * d1[1]);
        let shorter = len(sub(pts[i], pts[(i + n - 1) % n])).min(len(sub(pts[(i + 1) % n], pts[i])));
        if cross.abs() < 1e-12 || dot <= -0.99 || r * ((1.0 - dot) / (1.0 + dot)).max(0.0).sqrt() > 0.5 * shorter {
            return None;
        }
        // (the normals point to the inner side of a corner that turns with them)
        let side = cross.signum() / (1.0 + dot);
        Some((add(pts[i], mul(add(normal(d0), normal(d1)), side)), cross > 0.0))
    };
    for i in 0..m {
        let (a, b, v) = (pts[i], pts[(i + 1) % n], normal(dir(i)));
        let mut q = match inner_of(i) {
            Some((x, true)) => vec![sub(a, v), a, x],
            Some((x, false)) => vec![x, a, add(a, v)],
            None => vec![sub(a, v), add(a, v)],
        };
        q.extend(match inner_of((i + 1) % n) {
            Some((x, true)) => vec![x, b, sub(b, v)],
            Some((x, false)) => vec![add(b, v), b, x],
            None => vec![add(b, v), sub(b, v)],
        });
        put(&mut out, q)
    }
    for i in 0..n {
        let inner = m == n || (i > 0 && i + 1 < n);
        if inner {
            let (d0, d1) = (dir((i + m - 1) % m), dir(i % m));
            let cross = d0[0] * d1[1] - d0[1] * d1[0];
            let dot = (d0[0] * d1[0] + d0[1] * d1[1]).clamp(-1.0, 1.0);
            if cross.abs() < 1e-9 && dot > 0.0 {
                continue;
            }
            // the outer side of the corner
            let side = if cross > 0.0 { -1.0 } else { 1.0 };
            let (p, v0, v1) = (pts[i], mul(normal(d0), side), mul(normal(d1), side));
            match s.join {
                Join::Round => {
                    let a0 = v0[1].atan2(v0[0]);
                    let mut sweep = v1[1].atan2(v1[0]) - a0;
                    sweep -= std::f64::consts::TAU * (sweep / std::f64::consts::TAU).round();
                    let mut f = fan(p, a0, sweep);
                    f.push(p);
                    put(&mut out, f)
                }
                Join::Miter => {
                    // length of the miter over the width: 1 / sin(half of the corner's angle)
                    let half = ((1.0 + dot) * 0.5).sqrt();
                    let tip = add(v0, v1);
                    let l = len(tip);
                    if half > 1e-6 && 1.0 / half <= s.miter && l > 1e-9 {
                        put(&mut out, vec![p, add(p, v0), add(p, mul(tip, r / half / l)), add(p, v1)])
                    } else {
                        put(&mut out, vec![p, add(p, v0), add(p, v1)])
                    }
                }
                Join::Bevel => put(&mut out, vec![p, add(p, v0), add(p, v1)]),
            }
        } else {
            let (p, d) = if i == 0 { (pts[0], mul(dir(0), -1.0)) } else { (pts[n - 1], dir(n - 2)) };
            let v = normal(d);
            match s.cap {
                Cap::Butt => {}
                Cap::Round => put(&mut out, fan(p, d[1].atan2(d[0]) - std::f64::consts::FRAC_PI_2, std::f64::consts::PI)),
                Cap::Square => {
                    let e = mul(d, r);
                    put(&mut out, vec![add(p, v), add(add(p, v), e), add(sub(p, v), e), sub(p, v)])
                }
            }
        }
    }
    out
}

// ------------------------------------------------------------------ ready-made shapes about the origin
pub(crate) fn rectangle(w: f64, h: f64, radius: f64, tol: f64) -> Vec<P> {
    let (x, y) = (w * 0.5, h * 0.5);
    let r = radius.min(x).min(y).max(0.0);
    if r <= 0.0 {
        return vec![[-x, -y], [x, -y], [x, y], [-x, y]];
    }
    let k = ((std::f64::consts::FRAC_PI_2 / (2.0 * (1.0 - (tol / r).min(1.0)).acos().max(0.02))).ceil() as usize).clamp(2, 64);
    let mut out = vec![];
    for (c, (cx, cy)) in [(x - r, -(y - r)), (x - r, y - r), (-(x - r), y - r), (-(x - r), -(y - r))].into_iter().enumerate() {
        for i in 0..=k {
            let a = (c as f64 - 1.0 + i as f64 / k as f64) * std::f64::consts::FRAC_PI_2;
            out.push([cx + a.cos() * r, cy + a.sin() * r])
        }
    }
    out
}
pub(crate) fn ellipse(w: f64, h: f64, tol: f64) -> Vec<P> {
    let r = (w.max(h) * 0.5).max(1e-6);
    let n = ((std::f64::consts::PI / (1.0 - (tol / r).min(1.0)).acos().max(0.005)).ceil() as usize).clamp(8, 720);
    (0..n).map(|i| i as f64 / n as f64 * std::f64::consts::TAU).map(|a| [a.cos() * w * 0.5, a.sin() * h * 0.5]).collect()
}
/// Corners on an ellipse, the first one up; `inner`: share of the radius of the corners between them (1: none).
pub(crate) fn star(w: f64, h: f64, points: usize, inner: f64, polygon: bool) -> Vec<P> {
    let n = if polygon { points } else { points * 2 };
    (0..n)
        .map(|i| {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            let k = if polygon || i % 2 == 0 { 1.0 } else { inner };
            [a.sin() * w * 0.5 * k, -a.cos() * h * 0.5 * k]
        })
        .collect()
}
/// Corners rounded by arcs of a radius (as far as their sides allow).
pub(crate) fn rounded(p: &[P], radius: f64, tol: f64) -> Vec<P> {
    let n = p.len();
    if radius <= 0.0 || n < 3 {
        return p.to_vec();
    }
    let mut out = vec![];
    for i in 0..n {
        let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
        let (u, v) = (sub(a, b), sub(c, b));
        let (lu, lv) = (len(u), len(v));
        if lu < 1e-9 || lv < 1e-9 {
            out.push(b);
            continue;
        }
        let (u, v) = (mul(u, 1.0 / lu), mul(v, 1.0 / lv));
        let half = ((u[0] * v[0] + u[1] * v[1]).clamp(-1.0, 1.0)).acos() * 0.5;
        if half < 1e-3 || half > std::f64::consts::FRAC_PI_2 - 1e-3 {
            out.push(b);
            continue;
        }
        let cut = (radius / half.tan()).min(lu * 0.5).min(lv * 0.5);
        let r = cut * half.tan();
        let mid = add(u, v);
        let center = add(b, mul(mid, r / half.sin() / len(mid)));
        let (s, e) = (add(b, mul(u, cut)), add(b, mul(v, cut)));
        let (a0, a1) = ((s[1] - center[1]).atan2(s[0] - center[0]), (e[1] - center[1]).atan2(e[0] - center[0]));
        let mut sweep = a1 - a0;
        sweep -= std::f64::consts::TAU * (sweep / std::f64::consts::TAU).round();
        let k = ((sweep.abs() / (2.0 * (1.0 - (tol / r.max(1e-9)).min(1.0)).acos().max(0.05))).ceil() as usize).clamp(2, 64);
        out.extend((0..=k).map(|j| a0 + sweep * j as f64 / k as f64).map(|x| add(center, [x.cos() * r, x.sin() * r])))
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    fn area(p: &[P]) -> f64 {
        (0..p.len()).map(|i| (p[i], p[(i + 1) % p.len()])).map(|(a, b)| a[0] * b[1] - a[1] * b[0]).sum::<f64>() * 0.5
    }
    #[test]
    fn curves_stay_within_the_tolerance() {
        let e = pn_model::vector::ellipse([0.5, 0.5], [0.4, 0.3]);
        let l = line(&e, false, &|p| [p[0] * 1920.0, p[1] * 1080.0], 1.0, 0.1);
        let (a, b) = (0.4 * 1920.0, 0.3 * 1080.0);
        for (p, q) in l.pts.iter().zip(l.pts.iter().cycle().skip(1)) {
            let m = mul(add(*p, *q), 0.5);
            let d = (((m[0] - 960.0) / a).powi(2) + ((m[1] - 540.0) / b).powi(2)).sqrt();
            // (the curve itself is 0.2 px beside the ellipse at the most)
            assert!((d - 1.0).abs() * a < 0.1 + 0.22, "{d}");
        }
        // (as many as it takes: four quarters of 51 pieces)
        assert!(l.pts.len() < 210, "{}", l.pts.len());
        // handles far from the chord: where the curve is tightest no chord is further away than it may be
        let (a, h, g, b) = ([75.0, 25.0], [75.0, 70.0], [-75.0, 70.0], [-75.0, 25.0]);
        let mut out = vec![(a, 0.0)];
        flatten(a, h, g, b, 0.08, &mut out);
        for w in out.windows(2) {
            let far = (1..16).map(|i| w[0].1 + (w[1].1 - w[0].1) * i as f64 / 16.0).map(|t| dist_to(cubic(a, h, g, b, t), w[0].0, w[1].0)).fold(0.0, f64::max);
            assert!(far <= 0.08, "{far}");
        }
        assert!((area(&ellipse(200.0, 100.0, 0.05)) - std::f64::consts::PI * 5000.0).abs() < 25.0);
        let r = rectangle(100.0, 60.0, 10.0, 0.01);
        assert!((area(&r) - (6000.0 - (4.0 - std::f64::consts::PI) * 100.0)).abs() < 1.0);
        let t = rounded(&rectangle(100.0, 60.0, 0.0, 0.1), 10.0, 0.01);
        assert!((area(&t) - area(&r)).abs() < 1.0);
    }
    #[test]
    fn trimming_and_dashes_measure_the_length() {
        let sq = Line::closed(vec![[0., 0.], [10., 0.], [10., 10.], [0., 10.]]);
        let l = |l: &Line| l.pts.windows(2).map(|w| len(sub(w[1], w[0]))).sum::<f64>();
        assert!((l(&sq.trimmed(0.1, 0.6, 0.0).unwrap()) - 20.0).abs() < 1e-9);
        // over the start of a closed outline
        let t = sq.trimmed(0.0, 0.5, 0.75).unwrap();
        assert!((l(&t) - 20.0).abs() < 1e-9 && len(sub(t.pts[0], [0.0, 10.0])) < 1e-9, "{:?}", t.pts);
        let open = Line { pts: vec![[0., 0.], [100., 0.]], ..Default::default() };
        assert!((l(&open.trimmed(0.2, 0.9, 0.3).unwrap()) - 50.0).abs() < 1e-9, "an open one ends at its end");
        let d = open.dashed(10.0, 5.0, 0.0);
        assert_eq!((d.len(), d[1].pts[0]), (7, [15.0, 0.0]));
        let d = open.dashed(10.0, 5.0, 12.0);
        assert!((d[0].pts[0][0] - 3.0).abs() < 1e-9, "{:?}", d[0]);
        let d = sq.dashed(3.0, 2.0, 1.0);
        assert!((d.iter().map(l).sum::<f64>() - 24.0).abs() < 1e-6, "{}", d.iter().map(l).sum::<f64>());
    }
    #[test]
    fn strokes_cover_what_they_should() {
        // coverage by sampling the union of the pieces
        let inside = |pieces: &[Vec<P>], p: P| {
            pieces.iter().any(|q| {
                (0..q.len()).all(|i| {
                    let (a, b) = (q[i], q[(i + 1) % q.len()]);
                    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) >= -1e-9
                })
            })
        };
        let corner = Line { pts: vec![[0., 0.], [100., 0.], [100., 100.]], ..Default::default() };
        let st = |join, cap| Stroke { width: 20.0, join, cap, miter: 4.0 };
        let m = stroke(&corner, &st(Join::Miter, Cap::Butt), 0.05);
        assert!(inside(&m, [109.0, -9.0]) && !inside(&m, [-1.0, 0.0]) && inside(&m, [50.0, 9.9]) && !inside(&m, [50.0, 10.1]));
        let b = stroke(&corner, &st(Join::Bevel, Cap::Square), 0.05);
        assert!(!inside(&b, [109.0, -9.0]) && inside(&b, [104.0, -5.0]) && inside(&b, [-9.0, 0.0]));
        let r = stroke(&corner, &st(Join::Round, Cap::Round), 0.05);
        assert!(inside(&r, [106.0, -6.0]) && !inside(&r, [108.0, -8.0]) && inside(&r, [-9.5, 0.0]) && !inside(&r, [-9.5, 9.0]));
        // a sharp corner past the limit is bevelled
        let sharp = Line { pts: vec![[0., 0.], [100., 0.], [0., 10.]], ..Default::default() };
        let s = stroke(&sharp, &st(Join::Miter, Cap::Butt), 0.05);
        assert!(!inside(&s, [125.0, 1.0]));
        assert!(stroke(&Line { pts: vec![[5., 5.]], ..Default::default() }, &st(Join::Round, Cap::Round), 0.05).len() == 1);
    }
}
