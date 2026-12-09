//! What is out of focus around a hole: the blur behind a portrait. There nothing is sharp, and whatever has an edge is seen at once. What is copied there meets what is around it and
//! itself as softly: the render solves its colours so that they go over into each other a few cells wide.
use super::fill::Img;
use super::plain::distance;
use rayon::prelude::*;

/// The least that a colour changes from one part of a cell to the next where there is an edge (code values), and how much more than noise does.
const EDGE: f32 = 0.008;
const NOISE: f32 = 1.2;
/// How much of all that there is within `WIDE` parts of an edge one part of it is, where the edge is sharp, and where that is sure.
const SHARP: f32 = 0.13;
const SURE: f32 = 0.2;
const WIDE: i32 = 8;
/// Cells around a hole that tell how sharp it is there. Within `FAR` cells of them colours differ by so much (code values) where there is anything that could be sharp; farther than
/// `NEAR` nothing is looked at.
const RIM: std::ops::RangeInclusive<i32> = 2..=7;
const FAR: i32 = 6;
const NEAR: i32 = 16;
const DIFFER: f32 = 0.08;
/// How much of what is around a hole has to have something like that in it, and how much of that may be sharp; how much of people.
const SOME: f32 = 0.15;
const FEW: f32 = 0.12;
const NONE: f32 = 0.01;
/// Cells that it takes colours to go over into others, at least and at most.
const OVER: [f32; 2] = [6.0, 32.0];

/// What is out of focus.
pub struct Soft {
    /// Cells of the hole, and those that it goes over into.
    pub cells: Vec<bool>,
    /// Cells that it takes colours to go over into others.
    pub over: f32,
}
/// Where hardly anything around a hole is in focus, the cells of the hole and those that it goes over into: what is as soft. `fine`: the picture in parts of cells, `k` a side;
/// `gone`: cells that say nothing (the hole, and other things that go); `taken`: those, and people in front of what is there, who count only if they are out of focus too.
pub fn find(fine: &Img, k: usize, hole: &[bool], gone: &[bool], taken: &[bool]) -> Option<Soft> {
    let (w, h) = (fine.w / k, fine.h / k);
    let (fw, fh) = (fine.w as i32, fine.h as i32);
    // (only what is near the hole tells anything)
    let away = distance(hole, w as i32, h as i32);
    let here = |i: usize| !hole[i] && away[i] <= NEAR;
    // (without the noise of single parts)
    let even: Vec<[f32; 3]> = (0..fw * fh).into_par_iter().map(|i| if away[(i / fw) as usize / k * w + (i % fw) as usize / k] > NEAR + 1 { [0.0; 3] } else { (0..9).fold([0f32; 3], |s, n| { let c = fine.at(i % fw + n % 3 - 1, i / fw + n / 3 - 1); [0, 1, 2].map(|k| s[k] + c[k] / 9.0) }) }).collect();
    let known = |x: i32, y: i32| x >= 0 && y >= 0 && x < fw && y < fh && !hole[y as usize / k * w + x as usize / k];
    // of every cell the darkest and the lightest, how much it changes at most from one part to the next, and its noise
    let of = |i: usize| -> ([f32; 3], [f32; 3], f32, f32) {
        let (mut lo, mut hi, mut step, mut noise) = ([f32::MAX; 3], [f32::MIN; 3], 0f32, 0f32);
        for n in 0..k * k {
            let (x, y) = ((i % w * k + n % k) as i32, (i / w * k + n / k) as i32);
            let at = |x: i32, y: i32| even[(y * fw + x) as usize];
            let c = at(x, y);
            let own = fine.px[(y * fw + x) as usize];
            (0..3).for_each(|k| (lo[k], hi[k]) = (lo[k].min(c[k]), hi[k].max(c[k])));
            noise += (own[1] - c[1]).powi(2) / (k * k) as f32;
            for (a, b) in [(1, 0), (0, 1)] {
                // (nothing of the hole is in what is told of it)
                if known(x + a * 2, y + b * 2) && known(x - a * 2, y - b * 2) {
                    let (p, q) = (at(x + a, y + b), at(x - a, y - b));
                    step = (0..3).map(|k| (p[k] - q[k]).abs() / 2.0).fold(step, f32::max)
                }
            }
        }
        (lo, hi, step, noise.sqrt())
    };
    let cells: Vec<_> = (0..w * h).into_par_iter().map(|i| if here(i) { of(i) } else { ([f32::MAX; 3], [f32::MIN; 3], 0.0, 0.0) }).collect();
    let mut noise: Vec<f32> = (0..w * h).filter(|i| here(*i)).map(|i| cells[i].3).collect();
    noise.sort_by(f32::total_cmp);
    let least = EDGE.max(NOISE * noise.get(noise.len() / 5).copied().unwrap_or(0.0));
    let r = (WIDE as usize).div_ceil(k) as i32;
    let spread = |at: usize, r: i32, step: usize| {
        let (x, y) = ((at % w) as i32, (at / w) as i32);
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for v in ((y - r)..=(y + r)).step_by(step).filter(|v| (0..h as i32).contains(v)) {
            for u in ((x - r)..=(x + r)).step_by(step).filter(|u| (0..w as i32).contains(u)) {
                let c = &cells[v as usize * w + u as usize];
                (0..3).for_each(|k| (lo[k], hi[k]) = (lo[k].min(c.0[k]), hi[k].max(c.1[k])))
            }
        }
        (0..3).map(|k| hi[k] - lo[k]).fold(1e-6, f32::max)
    };
    let edge: Vec<f32> = (0..w * h).into_par_iter().map(|i| if cells[i].2 < least { 0.0 } else { cells[i].2 / spread(i, r, 1) }).collect();
    let soft = |of: &dyn Fn(usize) -> bool, few: f32| {
        let rim: Vec<usize> = (0..w * h).filter(|i| RIM.contains(&away[*i]) && of(*i)).collect();
        let some = rim.iter().filter(|i| spread(**i, FAR, 2) > DIFFER).count() as f32;
        !rim.is_empty() && some >= SOME * rim.len() as f32 && rim.iter().filter(|i| edge[**i] > SHARP).count() as f32 <= few * some
    };
    if !soft(&|i| !taken[i], FEW) {
        return None;
    }
    let people = soft(&|i| taken[i] && !gone[i], NONE);
    // (what is in focus is in front of it)
    let near = distance(&edge.iter().map(|v| *v > SURE).collect::<Vec<_>>(), w as i32, h as i32);
    // (no edge of what is made is sharper than the sharpest around it)
    let rim: Vec<usize> = (0..w * h).filter(|i| RIM.contains(&away[*i]) && !taken[*i] && edge[*i] <= SHARP).collect();
    let of = |f: &dyn Fn(usize) -> f32, share: f32| { let mut v: Vec<f32> = rim.iter().map(|i| f(*i)).collect(); v.sort_by(f32::total_cmp); v.get(((v.len() as f32 - 1.0) * share) as usize).copied().unwrap_or(0.0) };
    let apart = (0..3).map(|c| of(&|i| cells[i].1[c], 0.95) - of(&|i| cells[i].0[c], 0.05)).fold(0.0, f32::max);
    let over = (1.5 * apart / (of(&|i| cells[i].2, 0.98) * k as f32).max(1e-4)).clamp(OVER[0], OVER[1]);
    Some(Soft { cells: (0..w * h).map(|i| hole[i] || !gone[i] && near[i] > 1 && (people || !taken[i])).collect(), over })
}
