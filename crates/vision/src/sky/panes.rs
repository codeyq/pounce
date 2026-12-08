//! What only looks like sky is none of it. Panes of a glass front lie behind a grid of dark lines, and have other colours than the open sky has at their height (they show another
//! part of it, or the same turned over, and less of it). A front that the sun shines on has dark windows all over it, and colours that the open sky has nowhere. What is seen
//! between leaves, wires and the bars of a fence has the colours of the sky beside it, and stays; so does what goes over into the sky beside it without a step, whatever its colours
//! are: the sky around a low sun.
use super::look::{Small, boxed};

/// How much of the sky is open at least, and how alike its colours have to be where they are said by where it is: before clouds nothing is told of panes.
const OPEN: f32 = 0.06;
const ALIKE: f32 = 0.03;
/// So much further off than they are, and at least so much: another colour.
const OTHER: f32 = 3.5;
const LEAST: f32 = 0.035;
/// Dark lines around a place, up and down as well as across: how much darker, in the mean.
const LINES: f32 = 0.0035;
/// Dark windows around it: the same.
const WINDOWS: f32 = 0.02;
/// So far from every colour of the open sky is a wall, at least.
const WALL: f32 = 0.1;
/// A step from one place to the next, beyond what changes there anyway; and the share of an outline that has one, at least.
const STEP: f32 = 0.03;
const STEPS: f32 = 0.55;

/// Powers of where a place is.
const N: usize = 8;
fn powers(x: f32, y: f32) -> [f64; N] {
    let (x, y) = (x as f64, y as f64);
    [1.0, x, y, x * x, x * y, y * y, y * y * y, x * x * x]
}
/// The weights of the powers that fit best. None: there are too few places.
fn fit(rows: &[([f64; N], [f32; 3])]) -> Option<[[f64; N]; 3]> {
    let mut m = [[0f64; N + 3]; N];
    for (p, c) in rows {
        for i in 0..N {
            (0..N).for_each(|j| m[i][j] += p[i] * p[j]);
            (0..3).for_each(|k| m[i][N + k] += p[i] * c[k] as f64)
        }
    }
    (0..N).for_each(|i| m[i][i] += 1e-6 * rows.len() as f64);
    for i in 0..N {
        let k = (i..N).max_by(|a, b| m[*a][i].abs().total_cmp(&m[*b][i].abs()))?;
        m.swap(i, k);
        if m[i][i].abs() < 1e-12 {
            return None;
        }
        for r in (0..N).filter(|r| *r != i) {
            let f = m[r][i] / m[i][i];
            for q in i..N + 3 {
                m[r][q] -= f * m[i][q]
            }
        }
    }
    Some(std::array::from_fn(|k| std::array::from_fn(|i| m[i][N + k] / m[i][i])))
}
/// The colours of the open sky: they lie along a line (from blue to the white of clouds, from one end of the evening to the other). How far a colour is from all of them.
pub(super) struct Palette {
    mean: [f32; 3],
    along: [f32; 3],
    ends: (f32, f32),
    pub(super) spread: f32,
}
impl Palette {
    pub(super) fn of(c: &[[f32; 3]]) -> Palette {
        let n = c.len().max(1) as f32;
        let mean: [f32; 3] = std::array::from_fn(|k| c.iter().map(|c| c[k]).sum::<f32>() / n);
        let mut m = [[0f32; 3]; 3];
        for c in c {
            for i in 0..3 {
                (0..3).for_each(|j| m[i][j] += (c[i] - mean[i]) * (c[j] - mean[j]) / n)
            }
        }
        let mut along = [0.577f32; 3];
        for _ in 0..30 {
            let v: [f32; 3] = std::array::from_fn(|i| (0..3).map(|j| m[i][j] * along[j]).sum());
            let l = v.iter().map(|x| x * x).sum::<f32>().sqrt();
            if l < 1e-9 {
                break;
            }
            along = v.map(|x| x / l)
        }
        let mut p = Palette { mean, along, ends: (0.0, 0.0), spread: 0.0 };
        let mut t: Vec<f32> = c.iter().map(|c| p.place(c)).collect();
        t.sort_by(f32::total_cmp);
        p.ends = t.first().zip(t.last()).map_or((0.0, 0.0), |(a, b)| (*a, *b));
        p.spread = (c.iter().map(|c| p.off(c).powi(2)).sum::<f32>() / n).sqrt();
        p
    }
    fn place(&self, c: &[f32; 3]) -> f32 {
        (0..3).map(|k| (c[k] - self.mean[k]) * self.along[k]).sum()
    }
    pub(super) fn off(&self, c: &[f32; 3]) -> f32 {
        let t = self.place(c).clamp(self.ends.0, self.ends.1);
        (0..3).map(|k| (c[k] - self.mean[k] - t * self.along[k]).powi(2)).sum::<f32>().sqrt()
    }
}
/// A picture without its dark lines: each place the least of the greatest around it.
pub(super) fn closed(c: &[[f32; 3]], w: usize, h: usize) -> Vec<[f32; 3]> {
    const R: usize = 2;
    let pass = |v: &[[f32; 3]], up: bool| -> Vec<[f32; 3]> {
        let best = |a: f32, b: f32| if up { a.max(b) } else { a.min(b) };
        let row: Vec<[f32; 3]> = (0..w * h).map(|i| (i % w).saturating_sub(R)..=(i % w + R).min(w - 1)).enumerate().map(|(i, xs)| xs.map(|x| v[i / w * w + x]).reduce(|a, b| std::array::from_fn(|k| best(a[k], b[k]))).unwrap_or_default()).collect();
        (0..w * h).map(|i| ((i / w).saturating_sub(R)..=(i / w + R).min(h - 1)).map(|y| row[y * w + i % w]).reduce(|a, b| std::array::from_fn(|k| best(a[k], b[k]))).unwrap_or_default()).collect()
    };
    pass(&pass(c, true), false)
}
/// Takes them out of what is said of every place of a small picture.
pub fn out(s: &Small, p: &mut [f32]) {
    let (w, h, n) = (s.w, s.h, s.w * s.h);
    let luma: Vec<f32> = s.c.iter().map(|c| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]).collect();
    // what is darker than what is on both sides of it: lines, so far apart; windows
    let at = |x: i32, y: i32| luma[y.clamp(0, h as i32 - 1) as usize * w + x.clamp(0, w as i32 - 1) as usize];
    let r = (w.max(h) / 18).max(3);
    let dark = |dx: i32, dy: i32, far: &[i32]| -> Vec<f32> {
        let one = |i: usize| {
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            let d = far.iter().map(|k| at(x + k * dx, y + k * dy).min(at(x - k * dx, y - k * dy)) - at(x, y)).fold(0.0, f32::max);
            if d > 0.02 { d } else { 0.0 }
        };
        boxed(&(0..n).map(one).collect::<Vec<_>>(), w, h, r, r)
    };
    let least = |a: Vec<f32>, b: Vec<f32>| -> Vec<f32> { a.into_iter().zip(b).map(|(a, b)| a.min(b)).collect() };
    let lines = least(dark(0, 1, &[2]), dark(1, 0, &[2]));
    let windows = least(dark(0, 1, &[4, 7, 11]), dark(1, 0, &[4, 7, 11]));
    let grid: Vec<bool> = (0..n).map(|i| p[i] > 0.2 && lines[i] > LINES).collect();
    let front: Vec<bool> = (0..n).map(|i| p[i] > 0.2 && windows[i] > WINDOWS).collect();
    let some = |v: &[bool]| v.iter().filter(|g| **g).count() * 200 >= n;
    let (grids, fronts) = (some(&grid), some(&front));
    if !grids && !fronts {
        return;
    }
    let soft: [Vec<f32>; 3] = std::array::from_fn(|k| boxed(&s.c.iter().map(|c| c[k]).collect::<Vec<_>>(), w, h, 1, 1));
    let colour = |i: usize| -> [f32; 3] { std::array::from_fn(|k| soft[k][i]) };
    let step = |i: usize, j: usize| (0..3).map(|k| (soft[k][i] - soft[k][j]).abs()).fold(0.0, f32::max);
    // the open sky: far from such lines (or windows), from the upper edge down without a step
    let open = |free: &dyn Fn(usize) -> bool| -> Option<Vec<bool>> {
        let mut open = vec![false; n];
        let mut todo: Vec<usize> = (0..w).filter(|i| free(*i)).collect();
        todo.iter().for_each(|i| open[*i] = true);
        while let Some(i) = todo.pop() {
            let (x, y) = (i % w, i / w);
            for (ok, j) in [(x > 0, i.wrapping_sub(1)), (x + 1 < w, i + 1), (y > 0, i.wrapping_sub(w)), (y + 1 < h, i + w)] {
                if ok && !open[j] && free(j) && step(i, j) < 0.02 {
                    open[j] = true;
                    todo.push(j)
                }
            }
        }
        (open.iter().filter(|o| **o).count() as f32 >= OPEN * n as f32).then_some(open)
    };
    // (only where the open sky is seen at the same height: what it would be further down nobody knows)
    let high = |open: &[bool]| -> Vec<bool> { (0..h).map(|y| open[y * w..(y + 1) * w].iter().filter(|o| **o).count() * 20 > w).collect() };
    let mut other = vec![0f32; n];
    if grids && let Some(open) = open(&|i| p[i] > 0.7 && lines[i] < LINES * 0.5) {
        let place = |i: usize| powers((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
        let rows: Vec<([f64; N], [f32; 3])> = (0..n).filter(|i| open[*i]).map(|i| (place(i), s.c[i])).collect();
        if let Some(k) = fit(&rows) {
            let says = |q: &[f64; N]| -> [f32; 3] { std::array::from_fn(|c| (0..N).map(|i| k[c][i] * q[i]).sum::<f64>() as f32) };
            let off = |q: &[f64; N], c: &[f32; 3]| {
                let m = says(q);
                (0..3).map(|k| (m[k] - c[k]).abs()).fold(0.0, f32::max)
            };
            let spread = (rows.iter().map(|(q, c)| off(q, c).powi(2)).sum::<f32>() / rows.len() as f32).sqrt();
            let (high, limit) = (high(&open), (OTHER * spread).max(LEAST));
            if spread <= ALIKE {
                (0..n).filter(|i| grid[*i] && high[i / w] && off(&place(*i), &colour(*i)) > limit).for_each(|i| other[i] = 1.0)
            }
        }
    }
    if fronts && let Some(open) = open(&|i| p[i] > 0.7 && windows[i] < WINDOWS * 0.5) {
        let own = Palette::of(&(0..n).filter(|i| open[*i]).map(|i| s.c[i]).collect::<Vec<_>>());
        let (high, limit) = (high(&open), (OTHER * own.spread).max(WALL));
        (0..n).filter(|i| front[*i] && high[i / w] && own.off(&colour(*i)) > limit).for_each(|i| other[i] = 1.0)
    }
    // as a whole, with the lines between them; what goes over into the sky beside it without a step is of it
    let share = boxed(&other, w, h, 2, 2);
    let taken: Vec<bool> = share.iter().map(|v| *v > 0.35).collect();
    if !taken.iter().any(|t| *t) {
        return;
    }
    let plain = closed(&s.c, w, h);
    let there = |x: i32, y: i32| (x >= 0 && y >= 0 && x < w as i32 && y < h as i32).then(|| plain[y as usize * w + x as usize]);
    let was = p.to_vec();
    let mut seen = vec![false; n];
    for first in (0..n).filter(|i| taken[*i]) {
        if std::mem::replace(&mut seen[first], true) {
            continue;
        }
        let (mut part, mut k, mut sides, mut steps) = (vec![first], 0, 0, 0);
        while let Some(i) = part.get(k).copied() {
            k += 1;
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if there(x + dx, y + dy).is_none() {
                    continue;
                }
                let j = (y + dy) as usize * w + (x + dx) as usize;
                if taken[j] {
                    if !std::mem::replace(&mut seen[j], true) {
                        part.push(j)
                    }
                } else if was[j] > 0.5 {
                    // across its outline: what is beyond what changes on both sides anyway
                    let far = |d: i32| there(x + d * dx, y + d * dy);
                    if let (Some(a), Some(b), Some(c), Some(d)) = (far(-6), far(-3), far(4), far(7)) {
                        sides += 1;
                        let jump = (0..3).map(|k| (c[k] - b[k] - 7.0 / 6.0 * ((b[k] - a[k]) + (d[k] - c[k]))).abs()).fold(0.0, f32::max);
                        steps += (jump > STEP) as usize
                    }
                }
            }
        }
        if steps as f32 >= STEPS * sides as f32 {
            part.iter().for_each(|i| p[*i] = p[*i].min(0.02))
        }
    }
}
