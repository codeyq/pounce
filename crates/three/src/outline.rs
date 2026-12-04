//! Areas in the plane that closed lines bound, and triangles that fill them: for text and shapes that become bodies.
//!
//! Lines do not cross each other (who makes them sees to that). Holes are joined to what they are in by a bridge, then ears are cut (D. Eberly, Triangulation by
//! Ear Clipping). What is degenerate ends all the same: every step takes a corner away.
pub type P = [f64; 2];

/// Corners of one area; more are thinned out.
pub const MOST: usize = 8192;

pub fn area(c: &[P]) -> f64 {
    let n = c.len();
    (0..n).map(|i| c[i][0] * c[(i + 1) % n][1] - c[(i + 1) % n][0] * c[i][1]).sum::<f64>() * 0.5
}
fn inside(p: P, c: &[P]) -> bool {
    let n = c.len();
    let mut on = false;
    for i in 0..n {
        let (a, b) = (c[i], c[(i + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            on = !on
        }
    }
    on
}
/// Lines without corners that are none.
pub fn cleaned(c: &[P], least: f64) -> Vec<P> {
    let mut v: Vec<P> = vec![];
    for p in c.iter().filter(|p| p[0].is_finite() && p[1].is_finite()) {
        if v.last().is_none_or(|q: &P| (q[0] - p[0]).hypot(q[1] - p[1]) > least) {
            v.push(*p)
        }
    }
    while v.len() > 1 && (v[0][0] - v[v.len() - 1][0]).hypot(v[0][1] - v[v.len() - 1][1]) <= least {
        v.pop();
    }
    if v.len() > MOST {
        let k = v.len().div_ceil(MOST);
        v = v.into_iter().step_by(k).collect()
    }
    v
}
/// One outside (turning to the left in a plane with y up: positive area) and its holes (turning the other way).
#[derive(Clone, Debug, Default)]
pub struct Region {
    pub lines: Vec<Vec<P>>,
}
/// Which lines bound which areas: what lies in an odd number of others is a hole of the smallest around it.
pub fn regions(lines: Vec<Vec<P>>) -> Vec<Region> {
    let lines: Vec<Vec<P>> = lines.into_iter().filter(|c| c.len() >= 3 && area(c).abs() > 1e-9).take(4096).collect();
    let around: Vec<Vec<usize>> = (0..lines.len())
        .map(|i| {
            // (a point of it that is none of the other's: the middle of its first edge)
            let m = [(lines[i][0][0] + lines[i][1][0]) * 0.5, (lines[i][0][1] + lines[i][1][1]) * 0.5];
            (0..lines.len()).filter(|j| *j != i && area(&lines[*j]).abs() > area(&lines[i]).abs() && inside(m, &lines[*j])).collect()
        })
        .collect();
    let turned = |c: &[P], positive: bool| -> Vec<P> { if (area(c) > 0.0) == positive { c.to_vec() } else { c.iter().rev().copied().collect() } };
    let mut out: Vec<(usize, Region)> = vec![];
    for i in 0..lines.len() {
        if around[i].len() % 2 == 0 {
            out.push((i, Region { lines: vec![turned(&lines[i], true)] }))
        }
    }
    for i in 0..lines.len() {
        if around[i].len() % 2 == 1 {
            let host = around[i].iter().filter(|j| around[**j].len() % 2 == 0).min_by(|a, b| area(&lines[**a]).abs().total_cmp(&area(&lines[**b]).abs()));
            if let Some(r) = host.and_then(|h| out.iter_mut().find(|o| o.0 == *h)) {
                r.1.lines.push(turned(&lines[i], false))
            }
        }
    }
    out.into_iter().map(|x| x.1).collect()
}
fn turn(a: P, b: P, c: P) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}
fn within(p: P, a: P, b: P, c: P) -> bool {
    turn(a, b, p) >= 0.0 && turn(b, c, p) >= 0.0 && turn(c, a, p) >= 0.0
}
/// Triangles (turning to the left) of an area, as places in its lines one after the other.
pub fn triangles(r: &Region) -> Vec<[usize; 3]> {
    let pts: Vec<P> = r.lines.iter().flatten().copied().collect();
    if r.lines.is_empty() || pts.len() > MOST * 4 {
        return vec![];
    }
    let mut ring: Vec<usize> = (0..r.lines[0].len()).collect();
    // holes, the one that reaches farthest right first
    let mut holes: Vec<Vec<usize>> = vec![];
    let mut at = r.lines[0].len();
    for h in &r.lines[1..] {
        holes.push((at..at + h.len()).collect());
        at += h.len()
    }
    let right = |h: &[usize]| h.iter().copied().max_by(|a, b| pts[*a][0].total_cmp(&pts[*b][0]).then(b.cmp(a))).unwrap_or(0);
    holes.sort_by(|a, b| pts[right(b)][0].total_cmp(&pts[right(a)][0]));
    for h in holes {
        let m = right(&h);
        let p = pts[m];
        // the edge that is met first to the right
        let mut best: Option<(f64, usize)> = None;
        for i in 0..ring.len() {
            let (a, b) = (pts[ring[i]], pts[ring[(i + 1) % ring.len()]]);
            if (a[1] <= p[1]) == (b[1] <= p[1]) {
                continue;
            }
            let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if x >= p[0] && best.is_none_or(|q| x < q.0) {
                best = Some((x, if a[0] > b[0] { i } else { (i + 1) % ring.len() }))
            }
        }
        let Some((x, mut see)) = best else { continue };
        // corners that lie in between are seen rather than the one of the edge
        let q = pts[ring[see]];
        let (a, b, c) = (p, [x, p[1]], q);
        let mut slope = f64::INFINITY;
        for i in 0..ring.len() {
            let v = pts[ring[i]];
            let t = turn(a, b, c);
            let on = if t >= 0.0 { within(v, a, b, c) } else { within(v, a, c, b) };
            if !on || v == q || v == p {
                continue;
            }
            let s = ((v[1] - p[1]) / (v[0] - p[0]).max(1e-12)).abs();
            if s < slope {
                slope = s;
                see = i
            }
        }
        let k = h.iter().position(|i| *i == m).unwrap_or(0);
        let mut bridge: Vec<usize> = vec![ring[see]];
        bridge.extend(h[k..].iter().chain(&h[..k]));
        bridge.push(m);
        bridge.push(ring[see]);
        ring.splice(see..=see, bridge);
    }
    ears(&pts, ring)
}
fn ears(pts: &[P], mut ring: Vec<usize>) -> Vec<[usize; 3]> {
    let mut out = Vec::with_capacity(ring.len());
    let mut i = 0;
    let mut missed = 0;
    while ring.len() > 3 {
        let n = ring.len();
        i %= n;
        let (a, b, c) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
        let (pa, pb, pc) = (pts[a], pts[b], pts[c]);
        let t = turn(pa, pb, pc);
        let ear = t > 0.0
            && !ring.iter().any(|v| {
                let p = pts[*v];
                *v != a && *v != b && *v != c && p != pa && p != pb && p != pc && within(p, pa, pb, pc)
            });
        // a corner that is none goes without a triangle
        if ear || t == 0.0 || missed > n {
            if t > 0.0 {
                out.push([a, b, c])
            }
            ring.remove(i);
            missed = 0;
            // (not always the same corner: no long slivers)
            i += 1
        } else {
            missed += 1;
            i += 1
        }
    }
    if ring.len() == 3 && turn(pts[ring[0]], pts[ring[1]], pts[ring[2]]) > 0.0 {
        out.push([ring[0], ring[1], ring[2]])
    }
    out
}
/// How far every corner of an area goes inwards, and its way for 1: straight away from both of its edges, no farther than half of what is free there.
pub fn inwards(r: &Region, by: f64) -> Vec<Vec<(P, f64)>> {
    let edges: Vec<(P, P)> = r.lines.iter().flat_map(|c| (0..c.len()).map(move |i| (c[i], c[(i + 1) % c.len()]))).collect();
    r.lines
        .iter()
        .map(|c| {
            let n = c.len();
            (0..n)
                .map(|i| {
                    let (a, p, b) = (c[(i + n - 1) % n], c[i], c[(i + 1) % n]);
                    let un = |d: P| {
                        let l = d[0].hypot(d[1]).max(1e-12);
                        [d[0] / l, d[1] / l]
                    };
                    let (d, e) = (un([p[0] - a[0], p[1] - a[1]]), un([b[0] - p[0], b[1] - p[1]]));
                    // inside is to the left
                    let (nd, ne) = ([-d[1], d[0]], [-e[1], e[0]]);
                    let m = un([nd[0] + ne[0], nd[1] + ne[1]]);
                    let long = 1.0 / (m[0] * nd[0] + m[1] * nd[1]).max(0.35);
                    let way = [m[0] * long, m[1] * long];
                    // free: until the next edge on the way
                    let mut free = f64::INFINITY;
                    for (u, v) in &edges {
                        if *u == p || *v == p {
                            continue;
                        }
                        let (s, k) = ([v[0] - u[0], v[1] - u[1]], [u[0] - p[0], u[1] - p[1]]);
                        let det = m[0] * s[1] - m[1] * s[0];
                        if det.abs() < 1e-12 {
                            continue;
                        }
                        let t = (k[0] * s[1] - k[1] * s[0]) / det;
                        let w = (k[0] * m[1] - k[1] * m[0]) / det;
                        if t > 1e-9 && (-1e-9..=1.0 + 1e-9).contains(&w) {
                            free = free.min(t)
                        }
                    }
                    (way, by.min(free * 0.45 / long))
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn filled(r: &Region) -> f64 {
        let p: Vec<P> = r.lines.iter().flatten().copied().collect();
        triangles(r).iter().map(|t| turn(p[t[0]], p[t[1]], p[t[2]]) * 0.5).sum()
    }
    fn circle(c: P, r: f64, n: usize) -> Vec<P> {
        (0..n).map(|i| (i as f64 / n as f64 * std::f64::consts::TAU).sin_cos()).map(|(s, k)| [c[0] + r * k, c[1] + r * s]).collect()
    }
    #[test]
    fn triangles_cover_the_area() {
        let comb: Vec<P> = (0..40).flat_map(|i| [[i as f64 * 2.0, 0.0], [i as f64 * 2.0 + 1.0, 30.0 + (i % 3) as f64]]).chain([[80.0, 0.0], [80.0, -5.0], [0.0, -5.0]]).collect();
        let cases: Vec<Vec<Vec<P>>> = vec![
            vec![vec![[0., 0.], [10., 0.], [10., 10.], [0., 10.]]],
            vec![comb],
            vec![circle([0., 0.], 10.0, 60), circle([0., 0.], 5.0, 40)],
            vec![circle([0., 0.], 30.0, 90), circle([-10., 0.], 5.0, 30), circle([10., 3.], 6.0, 30), circle([0., -15.], 4.0, 12), circle([0., 15.], 4.0, 13)],
            // an island in a hole, and something beside it
            vec![circle([0., 0.], 30.0, 90), circle([0., 0.], 20.0, 60), circle([0., 0.], 10.0, 30), circle([100., 0.], 5.0, 9)],
        ];
        for (i, c) in cases.into_iter().enumerate() {
            let want: f64 = regions(c.clone()).iter().map(|r| r.lines.iter().map(|l| area(l)).sum::<f64>()).sum();
            let got: f64 = regions(c).iter().map(filled).sum();
            assert!((got - want).abs() < 1e-6 * want, "{i}: {got} of {want}")
        }
    }
    #[test]
    fn whatever_it_is_it_ends() {
        let mut x = 7u64;
        for n in [3usize, 4, 7, 50, 200] {
            let c: Vec<P> = (0..n)
                .map(|_| {
                    let mut r = || {
                        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                        (x >> 40) as f64 % 97.0
                    };
                    [r(), r()]
                })
                .collect();
            for r in regions(vec![c.clone(), c.iter().map(|p| [p[0] * 0.5 + 20.0, p[1] * 0.5 + 20.0]).collect()]) {
                triangles(&r);
                inwards(&r, 5.0);
            }
        }
    }
    #[test]
    fn inwards_is_as_far_as_is_said_and_no_farther_than_is_free() {
        let r = &regions(vec![vec![[0., 0.], [100., 0.], [100., 40.], [0., 40.]]])[0];
        for (p, (w, d)) in r.lines[0].iter().zip(&inwards(r, 5.0)[0]) {
            let q = [p[0] + w[0] * d, p[1] + w[1] * d];
            assert!((q[0] - if p[0] == 0.0 { 5.0 } else { 95.0 }).abs() < 1e-9 && (q[1] - if p[1] == 0.0 { 5.0 } else { 35.0 }).abs() < 1e-9, "{q:?}")
        }
        for (p, (w, d)) in r.lines[0].iter().zip(&inwards(r, 500.0)[0]) {
            let q = [p[0] + w[0] * d, p[1] + w[1] * d];
            assert!((q[1] - 20.0).abs() <= 20.0 && (q[1] - 20.0) * (p[1] - 20.0) >= 0.0, "{q:?}")
        }
    }
}
