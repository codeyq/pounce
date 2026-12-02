//! Softness of closed outlines (GT-9): the lines where the distance to the outline is as far as the softness reaches, as the mask is made from
//! (`pn_render::grade`, a distance, not a size), and where a softness that is pulled comes to. Round corners of a box.
use super::*;

/// Distance to a closed outline: below 0 inside.
pub fn away_from(pts: &[Vec2], p: Vec2) -> f32 {
    let d = path_distance(pts, true, p).0;
    if inside_poly(pts, p) { -d } else { d }
}
/// The line on which the distance to a closed outline is `d` (outside of it; below 0: inside of it), in its pieces: edges beside each other and arcs round
/// the corners, of both only what no other part of the outline is nearer to. `step`: how far apart the places are that are looked at. A piece that ends
/// where it began is closed.
pub fn lines_at(pts: &[Vec2], d: f32, step: f32) -> Vec<Vec<Vec2>> {
    let n = pts.len();
    let mut out: Vec<Vec<Vec2>> = vec![];
    if n < 3 || d.abs() < 1e-3 || pts.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
        return out;
    }
    let (dist, eps) = (d.abs(), (d.abs() * 2e-3).max(step * 0.02));
    let on = |p: Vec2| (path_distance(pts, true, p).0 - dist).abs() <= eps && inside_poly(pts, p) == (d < 0.0);
    let normal = |i: usize| {
        let e = pts[(i + 1) % n] - pts[i];
        let l = e.len();
        (l > 1e-4).then(|| vec2(e.y, -e.x) * (1.0 / l))
    };
    // an outline that crosses itself has its inside on either hand
    for side in [1.0f32, -1.0] {
        // the way beside the whole outline, as pieces (from, to, by, round): a straight one, or an arc about a corner from one angle by another
        enum Way {
            Straight(Vec2, Vec2),
            Round(Vec2, f32, f32),
        }
        let mut way: Vec<Way> = vec![];
        let edges: Vec<(usize, Vec2)> = (0..n).filter_map(|i| normal(i).map(|m| (i, m * side))).collect();
        for (k, (i, m)) in edges.iter().enumerate() {
            let (a, b) = (pts[*i], pts[(*i + 1) % n]);
            way.push(Way::Straight(a + *m * dist, b + *m * dist));
            let next = edges[(k + 1) % edges.len()].1;
            let turn = (m.x * next.y - m.y * next.x).atan2(m.x * next.x + m.y * next.y);
            if turn.abs() > 1e-4 {
                way.push(Way::Round(pts[(*i + 1) % n], m.y.atan2(m.x), turn));
            }
        }
        let mut run: Vec<Vec2> = vec![];
        let first = out.len();
        for w in &way {
            let at = |t: f32| match w {
                Way::Straight(a, b) => *a + (*b - *a) * t,
                Way::Round(c, from, turn) => {
                    let (s, k) = (from + turn * t).sin_cos();
                    *c + vec2(k, s) * dist
                }
            };
            let len = match w {
                Way::Straight(a, b) => (*b - *a).len(),
                Way::Round(_, _, turn) => turn.abs() * dist,
            };
            // (a round one is bent: short pieces, whatever its size)
            let k = match w {
                Way::Straight(..) => (len / step).ceil().clamp(2.0, 400.0) as usize,
                Way::Round(_, _, turn) => (len / step).ceil().max(turn.abs() / 0.2).clamp(1.0, 400.0) as usize,
            };
            let mut was = on(at(0.0));
            if was && run.is_empty() {
                run.push(at(0.0));
            }
            for j in 1..=k {
                let (t0, t1) = ((j - 1) as f32 / k as f32, j as f32 / k as f32);
                let now = on(at(t1));
                if now != was {
                    // where exactly it ends or begins
                    let (mut lo, mut hi) = (t0, t1);
                    for _ in 0..10 {
                        let mid = (lo + hi) * 0.5;
                        if on(at(mid)) == was { lo = mid } else { hi = mid }
                    }
                    run.push(at(if was { lo } else { hi }));
                    if was {
                        out.push(std::mem::take(&mut run));
                    }
                }
                if now {
                    run.push(at(t1));
                }
                was = now;
            }
        }
        if !run.is_empty() {
            out.push(run);
        }
        join(&mut out, first, step * 0.75);
    }
    out.retain(|r| r.len() > 1 && r.windows(2).map(|w| (w[1] - w[0]).len()).sum::<f32>() > step * 0.5);
    out
}
/// Pieces that go on where others end are one.
fn join(v: &mut Vec<Vec<Vec2>>, first: usize, near: f32) {
    let mut i = first;
    while i < v.len() {
        let end = *v[i].last().unwrap_or(&vec2(f32::MAX, f32::MAX));
        match (first..v.len()).find(|j| *j != i && v[*j].first().is_some_and(|p| (*p - end).len() <= near)) {
            Some(j) => {
                let more = std::mem::take(&mut v[j]);
                v[i].extend(more);
                v.remove(j);
                if j < i {
                    i -= 1;
                }
            }
            None => i += 1,
        }
    }
    for r in &mut v[first..] {
        // where two pieces overlap a little the way does not go back for it
        let all = std::mem::take(r);
        for p in all {
            let back = r.len() > 1 && {
                let (a, b) = (r[r.len() - 1] - r[r.len() - 2], p - r[r.len() - 1]);
                b.len() < near && a.x * b.x + a.y * b.y < 0.0
            };
            if !back && r.last().is_none_or(|l| (*l - p).len() > near * 0.1) {
                r.push(p);
            }
        }
        if let (Some(a), Some(b)) = (r.first().copied(), r.last().copied()) {
            if r.len() > 2 && a != b && (a - b).len() <= near {
                r.push(a);
            }
        }
    }
}
/// Lines that were made in a pass before, as long as nothing about them changed.
#[derive(Clone, Default)]
pub(super) struct KeptLines {
    of: Vec<Vec2>,
    d: f32,
    step: f32,
    lines: Vec<Vec<Vec2>>,
}
impl KeptLines {
    pub fn at(&mut self, pts: &[Vec2], d: f32, step: f32) -> &Vec<Vec<Vec2>> {
        if self.d != d || self.step != step || self.of != pts {
            *self = KeptLines { of: pts.to_vec(), d, step, lines: lines_at(pts, d, step) };
        }
        &self.lines
    }
}
/// Where the middle of its outline is: what a path turns about, as tracking does (the mean of the corners it is drawn with).
pub fn path_middle(pts: &[PathPoint], bezier: bool) -> Vec2 {
    let n = pts.len();
    let mean = |v: &mut dyn Iterator<Item = Vec2>| {
        let (s, k) = v.fold((vec2(0.0, 0.0), 0.0f32), |(s, k), p| (s + p, k + 1.0));
        s * (1.0 / k.max(1.0))
    };
    if !bezier || n < 2 {
        return mean(&mut pts.iter().map(|p| p.p));
    }
    let seg = (240 / n).clamp(4, 24);
    mean(&mut (0..n).flat_map(|i| {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        (0..seg).map(move |k| crate::render::bezier_at([a.p, a.hout, b.hin, b.p], k as f32 / seg as f32))
    }))
}
/// Arcs of the corners of a box that are as round as `radius` (picture pixels, from the top left, clockwise).
pub(super) fn round_corners(g: &BoxGeom, radius: f32, map: &PictureMap, scale: f32) -> Vec<Vec<Vec2>> {
    let h = g.size * 0.5;
    let r = radius.min(h.x).min(h.y).max(0.0);
    let k = map.scale();
    if r * k.x.max(k.y) < 2.0 {
        return vec![];
    }
    let n = crate::render::arc_steps(r * k.x.max(k.y) * scale, std::f32::consts::FRAC_PI_2).max(4);
    [(-1.0f32, -1.0f32, 180.0f32), (1.0, -1.0, 270.0), (1.0, 1.0, 0.0), (-1.0, 1.0, 90.0)]
        .map(|(x, y, from)| {
            let c = vec2(x * (h.x - r), y * (h.y - r));
            (0..=n)
                .map(|i| {
                    let (s, k) = (from + 90.0 * i as f32 / n as f32).to_radians().sin_cos();
                    map.to_screen(g.center + rot(c + vec2(k, s) * r, g.rotation))
                })
                .collect()
        })
        .to_vec()
}
/// How round the corners of a box become when their arc, or the diamond on it, is pulled: the arc goes through the hand.
pub fn round_drag(g: &BoxGeom, from: Vec2, to: Vec2) -> f32 {
    let h = g.size * 0.5;
    let a = rot(from - g.center, -g.rotation);
    let (sx, sy) = (if a.x < 0.0 { -1.0 } else { 1.0 }, if a.y < 0.0 { -1.0 } else { 1.0 });
    // the radius of the arc through a place, from how far it is inside of both sides
    let of = |p: Vec2| {
        let l = rot(p - g.center, -g.rotation);
        let (x, y) = ((h.x - sx * l.x).max(0.0), (h.y - sy * l.y).max(0.0));
        x + y + (2.0 * x * y).sqrt()
    };
    (g.radius + of(to) - of(from)).clamp(0.0, h.x.min(h.y))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn star() -> Vec<Vec2> {
        vec![vec2(100.0, 100.0), vec2(300.0, 60.0), vec2(260.0, 160.0), vec2(420.0, 260.0), vec2(200.0, 200.0), vec2(140.0, 320.0)]
    }
    /// Every place of every line has the distance that it says, and nothing of that distance is missing: round the outline a ray finds it.
    #[test]
    fn lines_beside_an_outline_have_their_distance() {
        let ring: Vec<Vec2> = (0..240).map(|i| { let (s, c) = (i as f32 / 240.0 * std::f32::consts::TAU).sin_cos(); vec2(300.0 + 160.0 * c, 220.0 + 90.0 * s) }).collect();
        let crossed = vec![vec2(100.0, 100.0), vec2(300.0, 300.0), vec2(300.0, 100.0), vec2(100.0, 300.0)];
        for (name, p) in [("star", star()), ("ring", ring), ("crossed", crossed), ("backwards", star().into_iter().rev().collect())] {
            for d in [-40.0f32, -12.0, -3.0, 4.0, 30.0, 120.0] {
                let l = lines_at(&p, d, 4.0);
                for q in l.iter().flatten() {
                    assert!((away_from(&p, *q) - d).abs() < 0.3, "{name} {d}: {q:?} is {} away", away_from(&p, *q));
                }
                // a place of the plane whose distance is d (found by walking from a grid) lies on a line
                for i in 0..60 {
                    for j in 0..40 {
                        let (a, b) = (vec2(i as f32 * 10.0 - 40.0, j as f32 * 10.0 - 30.0), vec2(i as f32 * 10.0 - 30.0, j as f32 * 10.0 - 30.0));
                        let (x, y) = (away_from(&p, a) - d, away_from(&p, b) - d);
                        if x.signum() == y.signum() || (x - y).abs() < 1.0 {
                            continue;
                        }
                        let (mut lo, mut hi) = (a, b);
                        for _ in 0..24 {
                            let m = (lo + hi) * 0.5;
                            if (away_from(&p, m) - d).signum() == x.signum() { lo = m } else { hi = m }
                        }
                        // (over the outline itself the distance jumps from one side to the other)
                        if (away_from(&p, lo) - d).abs() > 0.2 {
                            continue;
                        }
                        let far = l.iter().map(|r| path_distance(r, false, lo).0).fold(f32::MAX, f32::min);
                        assert!(far < 1.5, "{name} {d}: {lo:?} is {far} from any line, {} pieces", l.len());
                    }
                }
            }
        }
        // so far inside that nothing is
        assert!(lines_at(&star(), -400.0, 4.0).is_empty());
        // a simple outline has one line outside, and it is closed
        let l = lines_at(&star(), 20.0, 4.0);
        assert!(l.len() == 1 && l[0].first() == l[0].last(), "{} pieces", l.len());
    }
    #[test]
    fn a_round_corner_goes_through_the_hand() {
        for turn in [0.0f32, 35.0] {
            let g = BoxGeom { center: vec2(200.0, 150.0), size: vec2(240.0, 120.0), rotation: turn, anchor: vec2(200.0, 150.0), radius: 30.0, ..Default::default() };
            let map = PictureMap::new(rect(0.0, 0.0, 400.0, 300.0), vec2(400.0, 300.0));
            for (i, arc) in round_corners(&g, g.radius, &map, 2.0).iter().enumerate() {
                for k in [1, arc.len() / 2, arc.len() - 2] {
                    let from = arc[k];
                    let by = (g.center - from) * (9.0 / (g.center - from).len());
                    let r = round_drag(&g, from, from + by);
                    let now = round_corners(&g, r, &map, 2.0);
                    let d = path_distance(&now[i], false, from + by).0;
                    // (as round as the box can be is the end of it)
                    assert!(r > g.radius && (d < 0.3 || r == 60.0), "{turn} corner {i} at {k}: {r}, {d} away");
                    assert!(k != arc.len() / 2 || r < 60.0, "{turn}: the middle goes with the hand");
                    assert!(round_drag(&g, from, from + by * -20.0) < 1e-3 && round_drag(&g, from, g.center) <= 60.0);
                }
            }
        }
    }
}
