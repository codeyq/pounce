//! Lateral colour fringes: a lens that shows red and blue a little larger or smaller than green. Found in one picture by the edges that lie across the way out from the
//! middle: along that way each channel is laid on green.
use rayon::prelude::*;

/// What was found: how many pixels red and blue lie too far out at the corner of the picture, and how many edges say so.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fringes {
    pub red: f64,
    pub blue: f64,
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
/// `at`: red, green and blue of a pixel, as they are seen (codes, not light). None: there are too few edges, or they do not agree.
pub fn find(w: usize, h: usize, at: &(dyn Fn(usize, usize) -> [f32; 3] + Sync)) -> Option<Fringes> {
    if w < 200 || h < 200 {
        return None;
    }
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
    // how far out the edge lies (1: the corner), how steep it is, and how much further out red and blue have it
    let found: Vec<(f64, f64, [Option<f64>; 2])> = cells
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
            Some((r / far, s, [off(0), off(2)]))
        })
        .collect();
    let middle = |v: &mut Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    let of = |k: usize| -> Option<(f64, usize)> {
        // the steepest ones: in fine detail the colours of a sensor are guessed from green, and lie where it does
        let mut v: Vec<(f64, f64)> = found.iter().filter_map(|f| Some((f.1, f.2[k]? / f.0))).collect();
        v.sort_by(|a, b| b.0.total_cmp(&a.0));
        v.truncate((v.len() / 6).max(60));
        let mut v: Vec<f64> = v.into_iter().map(|x| x.1).collect();
        if v.len() < 24 {
            return None;
        }
        let m = middle(&mut v);
        let mut d: Vec<f64> = v.iter().map(|x| (x - m).abs()).collect();
        // half of them lie within a pixel of what they say together, else they say nothing
        (middle(&mut d) < 1.0).then_some((m, v.len()))
    };
    let (red, blue) = (of(0)?, of(1)?);
    Some(Fringes { red: red.0, blue: blue.0, edges: red.1.min(blue.1) })
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Blocks of other greys and colours, through a lens that shows red and blue too large by so many pixels at the corner.
    fn seen(red: f64, blue: f64) -> Option<Fringes> {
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
                let (x, y) = ((i % w) as f64 + 0.5 - w as f64 * 0.5, (i / w) as f64 + 0.5 - h as f64 * 0.5);
                let of = |k: usize, px: f64| scene(x / (1.0 + px / far), y / (1.0 + px / far), k) as f32;
                [of(0, red), of(1, 0.0), of(2, blue)]
            })
            .collect();
        find(w, h, &|x, y| px[y * w + x])
    }
    #[test]
    fn a_lens_that_shows_red_larger() {
        for (r, b) in [(2.5, -1.5), (0.0, 0.0), (-0.8, 3.0)] {
            let f = seen(r, b).expect("edges");
            println!("{r} {b}: {f:?}");
            assert!((f.red - r).abs() < 0.2 && (f.blue - b).abs() < 0.2, "{r} {b}: {f:?}");
        }
        assert!(find(800, 600, &|_, _| [0.5; 3]).is_none());
    }
}
