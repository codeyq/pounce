//! Wire curves and the automatic arrangement.
use super::*;

/// Cubic from an output to an input with horizontal tangents.
pub fn wire_path(a: Vec2, b: Vec2, k: f32) -> [Vec2; 4] {
    // (a short wire has short tangents: with longer ones it would run back and forth)
    let least = if b.x > a.x { (24.0 * k).min(b.x - a.x) } else { 24.0 * k };
    let t = least.max(0.5 * (b.x - a.x).abs());
    [a, vec2(a.x + t, a.y), vec2(b.x - t, b.y), b]
}
/// Distance of a point to a cubic.
pub fn curve_distance(p: &[Vec2; 4], m: Vec2) -> f32 {
    let (mut lo, mut hi) = (p[0], p[0]);
    for q in p {
        lo = vec2(lo.x.min(q.x), lo.y.min(q.y));
        hi = vec2(hi.x.max(q.x), hi.y.max(q.y));
    }
    if m.x < lo.x - 20.0 || m.x > hi.x + 20.0 || m.y < lo.y - 20.0 || m.y > hi.y + 20.0 {
        return f32::MAX;
    }
    let mut best = f32::MAX;
    let mut a = p[0];
    for i in 1..=32 {
        let b = crate::render::bezier_at(*p, i as f32 / 32.0);
        let e = b - a;
        let w = m - a;
        let t = ((w.x * e.x + w.y * e.y) / (e.x * e.x + e.y * e.y).max(1e-6)).clamp(0.0, 1.0);
        best = best.min((w - e * t).len());
        a = b;
    }
    best
}
/// Free space between two bands of a wrapped layout.
const BAND: f32 = 32.0;
/// Tidy layout: left to right in processing order, columns 120, rows 104. `wires` are (from, to) node indices.
pub fn arrange(n: usize, wires: &[(usize, usize)]) -> Vec<Vec2> {
    arrange_wrapped(n, wires, usize::MAX)
}
/// Tidy layout that goes on in a second band below when there are more than `cols` columns.
pub fn arrange_wrapped(n: usize, wires: &[(usize, usize)], cols: usize) -> Vec<Vec2> {
    let cols = cols.max(2);
    let mut depth = vec![0usize; n];
    for _ in 0..n {
        let mut moved = false;
        for (a, b) in wires.iter().filter(|(a, b)| a < &n && b < &n && a != b) {
            if depth[*b] < depth[*a] + 1 && depth[*a] < n {
                depth[*b] = depth[*a] + 1;
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    // Wires that skip columns get a place in every column they cross, so that they do not run behind cards.
    let count = depth.iter().max().map_or(0, |m| m + 1);
    let mut all = depth.clone();
    let mut links: Vec<(usize, usize)> = vec![];
    for (a, b) in wires.iter().filter(|(a, b)| a < &n && b < &n && depth[*a] < depth[*b]) {
        let mut from = *a;
        for d in depth[*a] + 1..depth[*b] {
            all.push(d);
            links.push((from, all.len() - 1));
            from = all.len() - 1;
        }
        links.push((from, *b));
    }
    let mut row = vec![0f32; all.len()];
    for d in 0..count {
        let mut here: Vec<usize> = (0..all.len()).filter(|i| all[*i] == d).collect();
        let want: Vec<f32> = (0..all.len())
            .map(|i| {
                let src: Vec<f32> = links.iter().filter(|w| w.1 == i && all[w.0] < d).map(|w| row[w.0]).collect();
                if src.is_empty() { 0.0 } else { src.iter().sum::<f32>() / src.len() as f32 }
            })
            .collect();
        // Cards before the wires that pass them.
        here.sort_by(|a, b| want[*a].total_cmp(&want[*b]).then((*a >= n).cmp(&(*b >= n))).then(a.cmp(b)));
        let mut next = f32::MIN;
        for i in here {
            row[i] = want[i].max(next);
            next = row[i] + 1.0;
        }
    }
    // Height of every band from the rows that cards in it use.
    let bands = count.div_ceil(cols);
    let span = |b: usize| {
        let rows = (0..n).filter(|i| depth[*i] / cols == b).map(|i| row[i]);
        rows.fold((f32::MAX, f32::MIN), |s, r| (s.0.min(r), s.1.max(r)))
    };
    let mut top = vec![0f32; bands.max(1)];
    let mut y = 0.0;
    for (b, t) in top.iter_mut().enumerate() {
        let (lo, hi) = span(b);
        if lo > hi {
            continue;
        }
        // the first band keeps its rows where they are
        *t = if b == 0 { 0.0 } else { y - lo * GRAPH_GRID.y };
        y = *t + (hi + 1.0) * GRAPH_GRID.y + BAND;
    }
    (0..n)
        .map(|i| {
            let (b, c) = (depth[i] / cols, depth[i] % cols);
            vec2(c as f32 * GRAPH_GRID.x, (row[i] * GRAPH_GRID.y + top.get(b).copied().unwrap_or(0.0)).round())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_short_wire_runs_forward() {
        for dx in [4.0f32, 7.0, 12.0, 40.0] {
            let p = wire_path(vec2(0.0, 0.0), vec2(dx, 5.0), 0.6);
            let mut x = 0.0;
            for i in 1..=32 {
                let q = crate::render::bezier_at(p, i as f32 / 32.0);
                assert!(q.x >= x - 1e-3, "{dx}: {} after {x}", q.x);
                x = q.x;
            }
        }
    }
    #[test]
    fn layout_is_left_to_right_without_overlap() {
        // source → a → mixer ← b ← source, mixer → out
        let w = [(0, 1), (0, 2), (1, 3), (2, 3), (3, 4)];
        let p = arrange(5, &w);
        for (a, b) in w {
            assert!(p[b].x >= p[a].x + GRAPH_GRID.x);
        }
        for i in 0..5 {
            for j in 0..i {
                assert!((p[i] - p[j]).len() >= GRAPH_GRID.y.min(GRAPH_GRID.x) - 0.1);
            }
        }
        // Long chains go on in bands that do not touch.
        let chain: Vec<(usize, usize)> = (0..11).map(|i| (i, i + 1)).collect();
        let p = arrange_wrapped(12, &chain, 5);
        assert!(p.iter().all(|p| p.x <= 4.0 * GRAPH_GRID.x));
        assert!(p[5].x == 0.0 && p[5].y >= p[4].y + GRAPH_GRID.y && p[10].y >= p[9].y + GRAPH_GRID.y);
        assert_eq!(arrange_wrapped(5, &w, 100), arrange(5, &w));
        // A cycle does not hang.
        arrange(3, &[(0, 1), (1, 2), (2, 0)]);
    }
    #[test]
    fn wire_hit_distance() {
        let p = wire_path(vec2(0.0, 0.0), vec2(200.0, 0.0), 1.0);
        assert!(curve_distance(&p, vec2(100.0, 4.0)) < 4.1);
        assert!(curve_distance(&p, vec2(100.0, 12.0)) > 11.0);
        assert_eq!(curve_distance(&p, vec2(100.0, 400.0)), f32::MAX);
    }
}
