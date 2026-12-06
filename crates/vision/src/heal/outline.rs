//! What a repaired place replaces, as a line around it.
use super::{Spot, bounds, far};
use std::collections::HashMap;

/// Lines around what is replaced, in shares of the photo. Each is closed.
pub fn outline(s: &Spot, aspect: f32) -> Vec<Vec<[f32; 2]>> {
    // (above 0: inside)
    let cells = s.patches.as_ref().filter(|_| s.whole || s.points.is_empty());
    let (area, n): ([f32; 4], [usize; 2]) = match cells {
        Some(p) => (p.area, [p.w as usize, p.h as usize]),
        None if s.points.is_empty() => return vec![],
        None => {
            let b = bounds(&s.points, s.radius, aspect);
            let (w, h) = ((b[2] - b[0]) * aspect, b[3] - b[1]);
            // a line of a stroke needs some places across it, also when it is long and thin
            let cell = (w.max(h) / 160.0).max(s.radius / 8.0).max(1e-5);
            (b, [(w / cell).ceil().max(8.0) as usize, (h / cell).ceil().max(8.0) as usize])
        }
    };
    let ways = cells.map(|p| p.ways());
    let (w, h) = (n[0] + 2, n[1] + 2);
    let place = |x: f32, y: f32| [area[0] + (area[2] - area[0]) * (x - 0.5) / n[0] as f32, area[1] + (area[3] - area[1]) * (y - 0.5) / n[1] as f32];
    let v: Vec<f32> = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let rim = x == 0 || y == 0 || x == w - 1 || y == h - 1;
            match &ways {
                _ if rim => -1.0,
                Some(v) => if v[(y - 1) * n[0] + x - 1].is_some() { 1.0 } else { -1.0 },
                None => (s.radius - far(&s.points, place(x as f32, y as f32), aspect)) / s.radius.max(1e-6),
            }
        })
        .collect();
    // where the line crosses the sides of every square, and which crossings it joins
    let key = |x: usize, y: usize, down: bool| (y * w + x) * 2 + down as usize;
    let cross = |k: usize| {
        let (i, down) = (k / 2, k % 2 == 1);
        let j = if down { i + w } else { i + 1 };
        let t = v[i] / (v[i] - v[j]);
        let (x, y) = ((i % w) as f32, (i / w) as f32);
        if down { place(x, y + t) } else { place(x + t, y) }
    };
    let mut to: HashMap<usize, Vec<usize>> = HashMap::new();
    for y in 0..h - 1 {
        for x in 0..w - 1 {
            let i = y * w + x;
            let c = [v[i] > 0.0, v[i + 1] > 0.0, v[i + w + 1] > 0.0, v[i + w] > 0.0];
            let side = [key(x, y, false), key(x + 1, y, true), key(x, y + 1, false), key(x, y, true)];
            let cut: Vec<usize> = (0..4).filter(|k| c[*k] != c[(*k + 1) % 4]).map(|k| side[k]).collect();
            for p in cut.chunks(2).filter(|p| p.len() == 2) {
                to.entry(p[0]).or_default().push(p[1]);
                to.entry(p[1]).or_default().push(p[0])
            }
        }
    }
    let mut out = vec![];
    let mut all: Vec<usize> = to.keys().copied().collect();
    all.sort_unstable();
    for k in all {
        let mut line = vec![];
        let mut at = k;
        while let Some(next) = to.get_mut(&at).and_then(Vec::pop) {
            if let Some(v) = to.get_mut(&next) {
                if let Some(n) = v.iter().position(|b| *b == at) {
                    v.swap_remove(n);
                }
            }
            line.push(cross(at));
            at = next
        }
        if line.len() > 2 {
            out.push(line)
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    /// The line lies as far from the stroke as it reaches, all around it, and is one.
    #[test]
    fn the_line_is_around_what_is_replaced() {
        let s = Spot { points: vec![[0.3, 0.4], [0.6, 0.4], [0.6, 0.7]], radius: 0.05, ..Default::default() };
        let l = outline(&s, 1.5);
        assert_eq!(l.len(), 1, "{:?}", l.iter().map(Vec::len).collect::<Vec<_>>());
        for q in &l[0] {
            let d = far(&s.points, *q, 1.5);
            assert!((d - 0.05).abs() < 0.004, "{q:?} is {d} from the stroke")
        }
        let wide = |k: usize| l[0].iter().map(|q| q[k]).fold(f32::MIN, f32::max) - l[0].iter().map(|q| q[k]).fold(f32::MAX, f32::min);
        assert!((wide(0) - (0.3 + 0.1 / 1.5)).abs() < 0.01 && (wide(1) - 0.4).abs() < 0.01, "{} {}", wide(0), wide(1))
    }
}
