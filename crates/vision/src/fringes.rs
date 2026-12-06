//! Lateral colour fringes: a lens that shows red and blue a little larger or smaller than green. Found in one picture by the edges that lie across the way out from the
//! middle: along that way each channel is laid on green.
use rayon::prelude::*;

/// What was found: how many pixels red and blue lie too far out at a distance from the middle of the lens that is that of the corner of the picture from its own middle,
/// where the middle of the lens lies (shares of the picture: a lens that is not quite on its axis has it elsewhere), and how many edges say so.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fringes {
    pub red: f64,
    pub blue: f64,
    pub center: [f64; 2],
    pub edges: usize,
}
/// Half the length of what is compared, and how far a channel may lie, in pixels.
const HALF: usize = 9;
const FAR: f64 = 6.0;
const STEP: f64 = 0.25;
/// Edges from this part of the way to the corner on are asked: nearer to the middle nothing moves.
const FROM: f64 = 0.35;
/// How alike a channel has to be to green across an edge: an edge between two colours is another one in each channel, and a lens blurs them differently.
const ALIKE: f64 = 0.85;
/// An edge across the way out: where it lies from the middle (the corner is 1 away from it), how steep it is, and how many pixels further out red and blue have it.
struct Edge {
    at: [f64; 2],
    steep: f64,
    off: [Option<f64>; 2],
}
fn edges(w: usize, h: usize, at: &(dyn Fn(usize, usize) -> [f32; 3] + Sync)) -> Vec<Edge> {
    let (cx, cy) = (w as f64 * 0.5, h as f64 * 0.5);
    let far = cx.hypot(cy);
    let read = |x: f64, y: f64| -> [f64; 3] {
        let (x, y) = (x - 0.5, y - 0.5);
        let (x0, y0) = (x.floor().clamp(0.0, w as f64 - 2.0), y.floor().clamp(0.0, h as f64 - 2.0));
        let (fx, fy) = ((x - x0).clamp(0.0, 1.0), (y - y0).clamp(0.0, 1.0));
        let (i, j) = (x0 as usize, y0 as usize);
        let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1));
        std::array::from_fn(|k| (a[k] as f64 * (1.0 - fx) + b[k] as f64 * fx) * (1.0 - fy) + (c[k] as f64 * (1.0 - fx) + d[k] as f64 * fx) * fy)
    };
    // the steepest place of each cell of a grid, along the way out
    let cell = (w.max(h) / 72).max(24);
    let edge = HALF + FAR as usize + 2;
    let cells: Vec<(usize, usize)> = (edge..h - edge).step_by(cell).flat_map(|y| (edge..w - edge).step_by(cell).map(move |x| (x, y))).collect();
    cells
        .par_iter()
        .filter_map(|(x0, y0)| {
            let mut best = (0.0, 0.0, 0.0);
            for y in (*y0..(y0 + cell).min(h - edge)).step_by(3) {
                for x in (*x0..(x0 + cell).min(w - edge)).step_by(3) {
                    let (dx, dy) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
                    let r = dx.hypot(dy);
                    if r < FROM * far {
                        continue;
                    }
                    let g = |i: f64| at((x as f64 + dx / r * i).round() as usize, (y as f64 + dy / r * i).round() as usize)[1] as f64;
                    let s = (g(2.0) - g(-2.0)).abs();
                    if s > best.0 {
                        best = (s, x as f64 + 0.5, y as f64 + 0.5)
                    }
                }
            }
            let (s, x, y) = best;
            if s < 0.12 {
                return None;
            }
            let (dx, dy) = (x - cx, y - cy);
            let r = dx.hypot(dy);
            let line = |off: f64| -> Vec<[f64; 3]> { (0..2 * HALF + 2).map(|i| { let q = i as f64 - HALF as f64 - 0.5 + off; read(x + dx / r * q, y + dy / r * q) }).collect() };
            let steps = |v: &[[f64; 3]], k: usize| -> Vec<f64> { v.windows(2).map(|p| p[1][k] - p[0][k]).collect() };
            let alike = |a: &[f64], b: &[f64]| {
                let (aa, bb, ab) = a.iter().zip(b).fold((0.0, 0.0, 0.0), |s, (x, y)| (s.0 + x * x, s.1 + y * y, s.2 + x * y));
                if aa.min(bb) < 1e-3 { 0.0 } else { ab / (aa * bb).sqrt() }
            };
            let green = steps(&line(0.0), 1);
            let n = (FAR / STEP) as i32;
            let all: Vec<Vec<[f64; 3]>> = (-n..=n).map(|i| line(i as f64 * STEP)).collect();
            let off = |k: usize| -> Option<f64> {
                let v: Vec<f64> = all.iter().map(|l| alike(&green, &steps(l, k))).collect();
                let i = (0..v.len()).max_by(|a, b| v[*a].total_cmp(&v[*b]))?;
                if v[i] < ALIKE || i == 0 || i + 1 == v.len() {
                    return None;
                }
                let (a, b, c) = (v[i - 1], v[i], v[i + 1]);
                let d = a - 2.0 * b + c;
                Some((i as f64 - n as f64 + if d.abs() > 1e-9 { 0.5 * (a - c) / d } else { 0.0 }) * STEP)
            };
            Some(Edge { at: [dx / far, dy / far], steep: s, off: [off(0), off(2)] })
        })
        .collect()
}
/// How far off the axis the middle of a lens may lie (1: the corner), and from how many pixels on that is asked.
const ASIDE: f64 = 0.45;
const ENOUGH: f64 = 0.8;
/// `at`: red, green and blue of a pixel, as they are seen (codes, not light). None: there are too few edges, they do not agree, or some part of the picture would not be better.
pub fn find(w: usize, h: usize, at: &(dyn Fn(usize, usize) -> [f32; 3] + Sync)) -> Option<Fringes> {
    if w < 200 || h < 200 {
        return None;
    }
    let found = edges(w, h, at);
    // the steepest ones of each part: in fine detail the colours of a sensor are guessed from green, and lie where it does
    let part = |q: [f64; 2]| ((q[0] * 1.8 + 1.5).clamp(0.0, 2.9) as usize, (q[1] * 2.7 + 1.5).clamp(0.0, 2.9) as usize);
    let of = |k: usize| -> Vec<([f64; 2], f64)> {
        let mut v: Vec<&Edge> = found.iter().filter(|e| e.off[k].is_some()).collect();
        v.sort_by(|a, b| b.steep.total_cmp(&a.steep));
        let most = (v.len() / 12).max(24);
        let mut had = [[0usize; 3]; 3];
        v.retain(|e| { let (i, j) = part(e.at); had[i][j] += 1; had[i][j] <= most });
        v.into_iter().filter_map(|e| Some((e.at, e.off[k]?))).collect()
    };
    let all = [of(0), of(1)];
    if all.iter().any(|v| v.len() < 24) {
        return None;
    }
    // how far out a channel lies at a place, of a lens with its middle at `c`
    let out = |q: [f64; 2], c: [f64; 2]| { let r = q[0].hypot(q[1]).max(1e-6); ((q[0] - c[0]) * q[0] + (q[1] - c[1]) * q[1]) / r };
    let middle = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    // the scale that fits best, with those that say something else counting less and less
    let scale = |v: &[([f64; 2], f64)], c: [f64; 2]| -> f64 {
        let mut s = middle(v.iter().map(|(q, m)| m / q[0].hypot(q[1])).collect());
        for _ in 0..20 {
            let (mut a, mut b) = (1e-9, 0.0);
            for (q, m) in v {
                let x = out(*q, c);
                let k = 1.0 / (1.0 + ((m - s * x) / 0.4).powi(2));
                (a, b) = (a + k * x * x, b + k * x * m)
            }
            s = b / a
        }
        s
    };
    let left = |s: [f64; 2], c: [f64; 2]| -> f64 { (0..2).map(|k| all[k].iter().map(|(q, m)| { let d = (m - s[k] * out(*q, c)) / 0.4; d * d / (1.0 + d * d) }).sum::<f64>() / all[k].len() as f64).sum() };
    let mut c = [0.0; 2];
    let mut s = [scale(&all[0], c), scale(&all[1], c)];
    if s[0].abs().max(s[1].abs()) > ENOUGH {
        // where its middle lies: what is left is least, looked for everywhere, then in steps that get smaller
        let mut least = left(s, c);
        let mut ask = |to: [f64; 2], least: &mut f64| {
            let t = [scale(&all[0], to), scale(&all[1], to)];
            let l = left(t, to);
            if to[0].hypot(to[1]) <= ASIDE && l < *least {
                (c, s, *least) = (to, t, l)
            }
            c
        };
        (0..81).for_each(|i| drop(ask([(i % 9 - 4) as f64 * 0.1, (i / 9 - 4) as f64 * 0.1], &mut least)));
        for step in [0.05, 0.025, 0.0125] {
            let at = ask([0.0; 2], &mut least);
            (0..9).for_each(|i| drop(ask([at[0] + (i % 3 - 1) as f64 * step, at[1] + (i / 3 - 1) as f64 * step], &mut least)))
        }
    }
    // half of them lie within half a pixel of what they say together
    if (0..2).any(|k| middle(all[k].iter().map(|(q, m)| (m - s[k] * out(*q, c)).abs()).collect()) > 0.6) {
        return None;
    }
    // no part of the picture gets worse: as much of it is taken back as is good for all of them
    let good = |f: f64| {
        (0..2).all(|k| {
            (0..9).all(|i| {
                let here: Vec<&([f64; 2], f64)> = all[k].iter().filter(|x| part(x.0) == (i % 3, i / 3)).collect();
                let off = |f: f64| middle(here.iter().map(|x| x.1 - f * s[k] * out(x.0, c)).collect()).abs();
                here.len() < 12 || off(f) < off(0.0) + 0.1
            })
        })
    };
    let f = [1.0, 0.85, 0.7, 0.55].into_iter().find(|f| good(*f))?;
    let s = s.map(|s| s * f);
    let far = (w as f64).hypot(h as f64) * 0.5;
    Some(Fringes { red: s[0], blue: s[1], center: [0.5 + c[0] * far / w as f64, 0.5 + c[1] * far / h as f64], edges: all[0].len().min(all[1].len()) })
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Blocks of other greys and colours, through a lens that shows red and blue too large by so many pixels at the corner.
    fn seen(red: f64, blue: f64, mid: [f64; 2]) -> Option<Fringes> {
        let (w, h) = (1500usize, 1000usize);
        let far = (w as f64 * 0.5).hypot(h as f64 * 0.5);
        let scene = |x: f64, y: f64, k: usize| {
            // edges that are soft over about a pixel
            let cell = |i: f64, j: f64| {
                let n = ((i * 12.9898 + j * 78.233).sin() * 43758.5453).fract().abs();
                0.1 + 0.8 * n + if n > 0.7 { [0.1, 0.0, -0.1][k] } else { 0.0 }
            };
            let (u, v) = ((x + 0.3 * y) / 41.0, (y - 0.2 * x) / 37.0);
            let soft = |f: f64, n: f64| ((f - 0.5) * n + 0.5).clamp(0.0, 1.0);
            let (fu, fv) = (soft((u - 0.5).rem_euclid(1.0), 30.0), soft((v - 0.5).rem_euclid(1.0), 30.0));
            let (i, j) = ((u - 0.5).floor(), (v - 0.5).floor());
            (cell(i, j) * (1.0 - fu) + cell(i + 1.0, j) * fu) * (1.0 - fv) + (cell(i, j + 1.0) * (1.0 - fu) + cell(i + 1.0, j + 1.0) * fu) * fv
        };
        let px: Vec<[f32; 3]> = (0..w * h)
            .into_par_iter()
            .map(|i| {
                let (cx, cy) = ((mid[0] - 0.5) * w as f64, (mid[1] - 0.5) * h as f64);
                let (x, y) = ((i % w) as f64 + 0.5 - w as f64 * 0.5 - cx, (i / w) as f64 + 0.5 - h as f64 * 0.5 - cy);
                let of = |k: usize, px: f64| scene(x / (1.0 + px / far) + cx, y / (1.0 + px / far) + cy, k) as f32;
                [of(0, red), of(1, 0.0), of(2, blue)]
            })
            .collect();
        find(w, h, &|x, y| px[y * w + x])
    }
    #[test]
    fn a_lens_that_shows_red_larger() {
        for (r, b) in [(2.5, -1.5), (0.0, 0.0), (-0.8, 3.0)] {
            let f = seen(r, b, [0.5; 2]).expect("edges");
            println!("{r} {b}: {f:?}");
            assert!((f.red - r).abs() < 0.2 && (f.blue - b).abs() < 0.2, "{r} {b}: {f:?}");
        }
        assert!(find(800, 600, &|_, _| [0.5; 3]).is_none());
    }
    /// A lens that sits a little aside has its middle elsewhere: left and right of the photo are told by one scale about that.
    #[test]
    fn a_lens_that_is_not_on_its_axis() {
        let f = seen(2.4, 0.4, [0.36, 0.56]).expect("edges");
        println!("{f:?}");
        // (how far out red lies at the left and at the right end of the photo)
        let at = |x: f64, s: f64, mid: f64| s * (x - mid) / 0.601;
        for x in [0.05, 0.95] {
            assert!((at(x, f.red, f.center[0]) - at(x, 2.4, 0.36)).abs() < 0.2, "{x}: {f:?}")
        }
        // on the axis one of them would be off by half a pixel and more
        assert!((at(0.05, 2.4, 0.5) - at(0.05, 2.4, 0.36)).abs() > 0.5)
    }
}
