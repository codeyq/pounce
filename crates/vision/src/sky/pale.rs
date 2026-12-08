//! A white sky over snow, or over anything that has nearly its colours: what lies between them is a line at which hardly anything changes, and where the sky is said to end there may be
//! none at all. Then the line is looked for: whatever has its colours belongs to the sky or to the ground, whichever it can be reached from with less change on the way.
use super::look::{Small, boxed};

/// So much of the edge of the sky lies where nothing changes by as much as this.
const SHARE: f32 = 0.4;
const STEP: f32 = 0.035;
/// So near to the colours of the sky it can be either.
const NEAR: f32 = 0.14;

/// How much of the edge of what is said to be sky lies where nothing changes.
fn loose(s: &Small, p: &[f32], soft: &[Vec<f32>; 3]) -> f32 {
    let (w, h) = (s.w, s.h);
    let d = (w.max(h) / 56).max(2);
    let (mut weak, mut all) = (0.0, 0.0);
    for y in d..h - d {
        for x in d..w - d {
            let i = y * w + x;
            for (j, a, b) in [(i + w, i - (d - 1) * w, i + d * w), (i + 1, i + 1 - d, i + d)] {
                if (p[i] > 0.5) != (p[j] > 0.5) {
                    all += 1.0;
                    weak += ((0..3).map(|k| (soft[k][a] - soft[k][b]).abs()).fold(0.0, f32::max) < STEP) as u8 as f32
                }
            }
        }
    }
    if all > 0.0 { weak / all } else { 0.0 }
}
/// How much changes on the way from some places to each.
fn ways(w: usize, h: usize, soft: &[Vec<f32>; 3], from: impl Fn(usize) -> bool) -> Vec<f32> {
    let mut d: Vec<f32> = (0..w * h).map(|i| if from(i) { 0.0 } else { f32::MAX / 4.0 }).collect();
    // (what changes slowly, over the whole of a sky, is no line)
    let step = |i: usize, j: usize, far: f32| far * 0.0004 + ((0..3).map(|k| (soft[k][i] - soft[k][j]).abs()).fold(0.0, f32::max) - 0.003).max(0.0);
    for _ in 0..4 {
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let mut v = d[i];
                if x > 0 { v = v.min(d[i - 1] + step(i, i - 1, 1.0)) }
                if y > 0 {
                    v = v.min(d[i - w] + step(i, i - w, 1.0));
                    if x > 0 { v = v.min(d[i - w - 1] + step(i, i - w - 1, 1.4)) }
                    if x + 1 < w { v = v.min(d[i - w + 1] + step(i, i - w + 1, 1.4)) }
                }
                d[i] = v
            }
        }
        for y in (0..h).rev() {
            for x in (0..w).rev() {
                let i = y * w + x;
                let mut v = d[i];
                if x + 1 < w { v = v.min(d[i + 1] + step(i, i + 1, 1.0)) }
                if y + 1 < h {
                    v = v.min(d[i + w] + step(i, i + w, 1.0));
                    if x > 0 { v = v.min(d[i + w - 1] + step(i, i + w - 1, 1.4)) }
                    if x + 1 < w { v = v.min(d[i + w + 1] + step(i, i + w + 1, 1.4)) }
                }
                d[i] = v
            }
        }
    }
    d
}
/// Lays the edge of the sky on such a line.
pub fn lined(s: &Small, p: &mut [f32]) {
    let (w, h, n) = (s.w, s.h, s.w * s.h);
    let soft: [Vec<f32>; 3] = std::array::from_fn(|k| boxed(&s.c.iter().map(|c| c[k]).collect::<Vec<_>>(), w, h, 1, 1));
    if loose(s, p, &soft) < SHARE {
        return;
    }
    let (top, low) = ((h / 8).max(2), (h / 10).max(2));
    let sky = |i: usize| i < top * w && p[i] > 0.5;
    let land = |i: usize| i >= (h - low) * w && p[i] < 0.5;
    let many = (0..top * w).filter(|i| sky(*i)).count();
    if many * 2 < top * w || (0..n).filter(|i| land(*i)).count() * 2 < low * w {
        return;
    }
    let mean: [f32; 3] = std::array::from_fn(|k| (0..top * w).filter(|i| sky(*i)).map(|i| s.c[i][k]).sum::<f32>() / many as f32);
    // (only of a sky without colour: a blue one is told from what is below it)
    if mean.iter().fold(0f32, |a, b| a.max(*b)) - mean.iter().fold(1f32, |a, b| a.min(*b)) > 0.08 {
        return;
    }
    let (a, b) = (ways(w, h, &soft, sky), ways(w, h, &soft, land));
    for i in 0..n {
        if (0..3).all(|k| (soft[k][i] - mean[k]).abs() < NEAR) {
            p[i] = 1.0 / (1.0 + (-9.0 * (b[i] - a[i]) / (a[i] + b[i] + 1e-4)).exp())
        }
    }
}
