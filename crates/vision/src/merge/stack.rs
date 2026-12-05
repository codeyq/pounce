//! Photographs of the same thing from the same place, one over the other, in linear light: every pixel is the mean of what the photographs saw there, each weighed by
//! how little noise it has (light of several exposures is merged by the inverse of its variance: Hasinoff, Durand, Freeman: Noise-optimal capture for high dynamic
//! range photography, 2010). What a sensor could not hold counts nothing, and neither does what was not there in the first photograph: leaves, people, waves.
use half::f16;
use pn_media::Light;
use rayon::prelude::*;

/// Pixels of a side of the squares in which photographs are compared.
const CELL: usize = 4;

/// What a photograph makes of even light: variance = `shot` x light + `read`.
#[derive(Copy, Clone, Debug, Default)]
pub struct Noise {
    pub shot: f32,
    pub read: f32,
}
impl Noise {
    pub fn var(&self, v: f32) -> f32 {
        self.shot * v.max(0.0) + self.read
    }
    /// As a photograph shows it, in its calmest places: pixels that differ from what lies at both sides of them. (What is everywhere may be leaves.)
    pub fn of(l: &Light) -> Noise {
        const FAR: usize = 3;
        const BINS: usize = 28;
        const SIDE: usize = 12;
        if l.w < SIDE + FAR * 2 || l.h < SIDE {
            return Noise { shot: 1e-4, read: 1e-7 };
        }
        // squares, at most some 60,000 of them
        let (nx, ny) = ((l.w - FAR * 2) / SIDE, l.h / SIDE);
        let step = ((nx * ny) as f64 / 60_000.0).sqrt().ceil() as usize;
        let all: Vec<(usize, f32)> = (0..ny)
            .step_by(step)
            .collect::<Vec<_>>()
            .into_par_iter()
            .flat_map_iter(|j| {
                (0..nx).step_by(step).filter_map(move |i| {
                    let (mut sum, mut sq) = (0f32, 0f32);
                    for y in j * SIDE..(j + 1) * SIDE {
                        let row = &l.px[y * l.w + FAR + i * SIDE - FAR..][..SIDE + FAR * 2];
                        for x in FAR..FAR + SIDE {
                            let [a, b, c] = [row[x - FAR], row[x], row[x + FAR]].map(|p| p[1].to_f32());
                            sum += b;
                            sq += (2.0 * b - a - c).powi(2)
                        }
                    }
                    let n = (SIDE * SIDE) as f32;
                    // half stops from 2^-12
                    let at = ((sum / n).max(1e-9).log2() + 12.0) * 2.0;
                    (at >= 0.0 && (at as usize) < BINS && sum / n < l.full * 0.7).then_some((at as usize, sq / n / 6.0))
                })
            })
            .collect();
        let mut bins: Vec<Vec<f32>> = vec![vec![]; BINS];
        all.into_iter().for_each(|(i, v)| bins[i].push(v));
        let said: Vec<(f32, f32)> = bins
            .iter_mut()
            .enumerate()
            .filter(|b| b.1.len() > 24)
            .map(|(i, b)| {
                // (of squares that are alike, one in twenty has three quarters of what they have in the mean)
                let n = b.len() / 20;
                (((i as f32 + 0.5) / 2.0 - 12.0).exp2(), *b.select_nth_unstable_by(n, f32::total_cmp).1 / 0.75)
            })
            .collect();
        // a line through them, each as exact as it is large
        let (mut a, mut b, mut c, mut d, mut e) = (0f64, 0f64, 0f64, 0f64, 0f64);
        for (v, s) in &said {
            let (v, s) = (*v as f64, (*s as f64).max(1e-12));
            let w = 1.0 / (s * s);
            (a, b, c, d, e) = (a + w * v * v, b + w * v, c + w, d + w * v * s, e + w * s)
        }
        let det = a * c - b * b;
        let (mut shot, mut read) = if det > 1e-9 * a * c { ((c * d - b * e) / det, (a * e - b * d) / det) } else { (0.0, 0.0) };
        if shot <= 0.0 || read < 0.0 {
            // through nothing: light alone
            shot = if a > 0.0 { d / a } else { 1e-4 };
            read = 0.0
        }
        // (a picture without any noise is never believed all the way: it was rounded)
        Noise { shot: (shot as f32).clamp(1e-7, 1.0), read: (read as f32).clamp(1e-10, 1.0) }
    }
}
/// What one photograph does to the others.
#[derive(Copy, Clone, Debug, Default)]
pub struct Added {
    /// Share of the picture in which it shows something else, which is left out.
    pub moved: f32,
    /// Share in which it was needed: the ones before it held no light there.
    pub new: f32,
}
pub struct Stack {
    pub w: usize,
    pub h: usize,
    cols: usize,
    rows: usize,
    /// Light times weight, and the weight: one over the variance.
    acc: Vec<[f32; 4]>,
    /// How well a photograph held the light of a pixel, 0..255: the best of them.
    held: Vec<u8>,
}
/// A square of a photograph: its light, its brightest channel, how much there is of it.
#[derive(Copy, Clone, Default)]
struct Cell {
    mean: [f32; 3],
    /// Pixels that it has, that it could hold, and that can be compared.
    there: f32,
    held: f32,
    both: f32,
    /// What the squares of the sum say, and how far its pixels are from them.
    sum: [f32; 3],
    weight: f32,
    off: f32,
}
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// A square counts as little as the least of those about it, softly; what is a pixel of it counts no more than it does (`far` is larger than `soft`).
fn spread(v: &[f32], cols: usize, rows: usize, far: usize, soft: usize) -> Vec<f32> {
    let pass = |v: &[f32], least: bool| -> Vec<f32> {
        let r = if least { far } else { soft };
        (0..cols * rows)
            .into_par_iter()
            .with_min_len(4096)
            .map(|i| {
                let (x, y) = (i % cols, i / cols);
                let (mut m, mut s, mut n) = (f32::MAX, 0.0, 0.0);
                for y in y.saturating_sub(r)..=(y + r).min(rows - 1) {
                    for x in x.saturating_sub(r)..=(x + r).min(cols - 1) {
                        let q = v[y * cols + x];
                        m = m.min(q);
                        s += q;
                        n += 1.0
                    }
                }
                if least { m } else { s / n }
            })
            .collect()
    };
    pass(&pass(v, true), false)
}
/// How well a photograph holds the light of each pixel, 0..255: one that is beside a full one has some of its light.
fn holds(px: &[[f16; 3]], w: usize, full: f32) -> Vec<u8> {
    let most: Vec<u8> = px
        .par_iter()
        .with_min_len(1 << 14)
        .map(|p| {
            let m = p[0].to_f32().max(p[1].to_f32()).max(p[2].to_f32()) / full;
            if m.is_nan() { 0 } else { (255.0 * (1.0 - smooth(0.86, 0.97, m))) as u8 }
        })
        .collect();
    let h = px.len() / w;
    let mut out = vec![0u8; px.len()];
    out.par_chunks_mut(w).enumerate().for_each(|(y, o)| {
        let rows = [y.saturating_sub(1), y, (y + 1).min(h - 1)].map(|y| &most[y * w..(y + 1) * w]);
        let col: Vec<u8> = (0..w).map(|x| rows[0][x].min(rows[1][x]).min(rows[2][x])).collect();
        (0..w).for_each(|x| o[x] = col[x.saturating_sub(1)].min(col[x]).min(col[(x + 1).min(w - 1)]))
    });
    out
}
impl Stack {
    pub fn new(w: usize, h: usize) -> Stack {
        let (cols, rows) = (w.div_ceil(CELL), h.div_ceil(CELL));
        Stack { w, h, cols, rows, acc: vec![[0.0; 4]; w * h], held: vec![0; w * h] }
    }
    /// `px`: a photograph that lies on the first one; `gain` times as bright, it is as bright as that. `full`: the light at which it is full, before that.
    /// The first is the one that the others have to agree with.
    pub fn add(&mut self, px: &[[f16; 3]], gain: f32, full: f32, n: Noise) -> Added {
        let (w, cols, rows) = (self.w, self.cols, self.rows);
        assert_eq!(px.len(), self.acc.len(), "another size");
        let first = self.held.iter().all(|s| *s == 0);
        let holds = holds(px, w, full);
        let (acc, was) = (&self.acc, &self.held);
        let cells: Vec<Cell> = (0..rows)
            .into_par_iter()
            .flat_map_iter(|cy| {
                let mut line = vec![Cell::default(); cols];
                let ys = cy * CELL..((cy + 1) * CELL).min(self.h);
                for y in ys.clone() {
                    for x in 0..w {
                        let i = y * w + x;
                        let p = px[i];
                        if p[0].is_nan() {
                            continue;
                        }
                        let c = &mut line[x / CELL];
                        c.there += 1.0;
                        c.held += holds[i] as f32 / 255.0;
                        let v = p.map(|v| v.to_f32() * gain);
                        if holds[i] < 128 || !first && was[i] < 128 {
                            continue;
                        }
                        c.both += 1.0;
                        let a = acc[i];
                        let k = 1.0 / a[3].max(1e-12);
                        for i in 0..3 {
                            c.mean[i] += v[i];
                            c.sum[i] += a[i] * k
                        }
                        c.weight += a[3]
                    }
                }
                for c in &mut line {
                    let k = 1.0 / c.both.max(1.0);
                    (0..3).for_each(|i| { c.mean[i] *= k; c.sum[i] *= k });
                    c.weight *= k;
                    c.held /= c.there.max(1.0)
                }
                for y in ys.filter(|_| !first) {
                    for x in 0..w {
                        let i = y * w + x;
                        let p = px[i];
                        if !p[0].is_nan() && holds[i] >= 128 && was[i] >= 128 {
                            let a = acc[i];
                            line[x / CELL].off += (p[1].to_f32() * gain - a[1] / a[3].max(1e-12)).abs()
                        }
                    }
                }
                line.iter_mut().for_each(|c| c.off /= c.both.max(1.0));
                line
            })
            .collect();
        let full = full * gain;
        // variance of a pixel of it, in the light of the first
        let var = |v: f32| gain * gain * n.var(v / gain);
        let same: Vec<f32> = if first {
            vec![1.0; cells.len()]
        } else {
            let one: Vec<f32> = (0..cells.len())
                .into_par_iter()
                .map(|i| {
                    let c = &cells[i];
                    if c.both < (CELL * CELL / 4) as f32 {
                        return 1.0;
                    }
                    let (x, y) = (i % cols, i / cols);
                    let at = |x: usize, y: usize| { let o = &cells[y * cols + x]; if o.both > 0.0 { o.sum[1] } else { c.sum[1] } };
                    // light that changes from square to square may lie a third of a pixel beside itself
                    let slope = (at((x + 1).min(cols - 1), y) - at(x.saturating_sub(1), y)).abs().max((at(x, (y + 1).min(rows - 1)) - at(x, y.saturating_sub(1))).abs()) / (2 * CELL) as f32;
                    let mut far = 0f32;
                    let noise = var(c.sum[1]) + 1.0 / c.weight.max(1e-12);
                    for k in 0..3 {
                        let d = c.mean[k] - c.sum[k];
                        // (what is made of a mosaic has noise that its neighbours share; red and blue have more of it)
                        let v = noise * if k == 1 { 0.25 } else { 0.6 } + (0.035 * c.sum[k]).powi(2) + (slope * 0.7).powi(2);
                        far = far.max(d * d / v)
                    }
                    let rough = (c.off - 0.8 * noise.sqrt()).max(0.0);
                    let v = noise * 0.25 + (0.05 * c.sum[1]).powi(2) + (slope * 2.0).powi(2);
                    far = far.max(rough * rough / v);
                    1.0 - smooth(5.0, 12.0, far)
                })
                .collect();
            // one square that differs is noise; where many do, something moved, and it is larger than what is seen of it
            let mean = |i: usize| {
                let (x, y) = (i % cols, i / cols);
                let (mut s, mut n) = (0.0, 0.0);
                for y in y.saturating_sub(1)..=(y + 1).min(rows - 1) {
                    for x in x.saturating_sub(1)..=(x + 1).min(cols - 1) {
                        s += one[y * cols + x];
                        n += 1.0
                    }
                }
                s / n
            };
            let some: Vec<f32> = (0..one.len()).into_par_iter().map(|i| smooth(0.55, 0.85, mean(i))).collect();
            spread(&some, cols, rows, 3, 2)
        };
        let weights: Vec<f32> = cells
            .par_iter()
            .zip(&same)
            .map(|(c, same)| {
                // (the light that is known so far says how much noise it has: what is darker by chance would count more)
                let v = if first || c.both == 0.0 { c.mean[1] } else { c.sum[1] };
                let v = if c.both == 0.0 { full } else { v };
                same.max(1e-7) / var(v).max(1e-12)
            })
            .collect();
        // what no photograph could hold is at least as bright as the one says that let in least
        let floor = (1e-5 * full.powi(5)).clamp(1e-12, 1e-2);
        self.acc.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            let fy = ((y as f32 + 0.5) / CELL as f32 - 0.5).clamp(0.0, (rows - 1) as f32);
            let (j, v) = (fy as usize, fy.fract());
            let (a, b) = (&weights[j * cols..(j + 1) * cols], &weights[(j + 1).min(rows - 1) * cols..]);
            for (x, o) in row.iter_mut().enumerate() {
                let p = px[y * w + x];
                if p[0].is_nan() {
                    continue;
                }
                let fx = ((x as f32 + 0.5) / CELL as f32 - 0.5).clamp(0.0, (cols - 1) as f32);
                let (i, u) = (fx as usize, fx.fract());
                let i1 = (i + 1).min(cols - 1);
                let k = (a[i] * (1.0 - u) + a[i1] * u) * (1.0 - v) + (b[i] * (1.0 - u) + b[i1] * u) * v;
                let k = k * (holds[y * w + x] as f32 / 255.0).max(floor);
                (0..3).for_each(|c| o[c] += p[c].to_f32() * gain * k);
                o[3] += k
            }
        });
        let n = cells.len() as f32;
        let new = holds.par_iter().zip(&self.held).filter(|(h, s)| **h > 127 && **s < 128).count() as f32 / holds.len() as f32;
        self.held.par_iter_mut().zip(&holds).for_each(|(s, h)| *s = (*s).max(*h));
        Added { moved: same.iter().filter(|s| **s < 0.5).count() as f32 / n, new }
    }
    /// Where every photograph was full: share of the picture.
    pub fn lost(&self) -> f32 {
        self.held.par_iter().filter(|s| **s < 128).count() as f32 / self.held.len().max(1) as f32
    }
    pub fn light(self, like: &Light) -> Light {
        let px = self.acc.par_iter().map(|a| { let k = 1.0 / a[3].max(1e-20); [0, 1, 2].map(|c| f16::from_f32(a[c] * k)) }).collect();
        Light { w: self.w, h: self.h, px, full: like.full, kelvin: like.kelvin, tint: like.tint }
    }
}

/// How much brighter `b` has to be to be as bright as `a`, where both hold their light: what a file says of an exposure is rounded.
pub fn gain(a: &Light, b: &[[f16; 3]], said: f32) -> f32 {
    let step = (a.px.len() / 400_000).max(1);
    let mut r: Vec<f32> = (0..a.px.len())
        .step_by(step)
        .filter_map(|i| {
            let (p, q) = (a.px[i].map(f16::to_f32), b[i].map(f16::to_f32));
            let most = |p: [f32; 3]| p[0].max(p[1]).max(p[2]);
            // (the brighter one says which: the darker one has noise, that is as often too bright as too dark)
            let bright = most(p).max(most(q)) / a.full;
            (bright > 0.12 && bright < 0.7 && p[1].min(q[1]) > 1e-4).then(|| p[1] / q[1])
        })
        .filter(|r| (r / said).log2().abs() < 0.7)
        .collect();
    if r.len() < 200 {
        return said;
    }
    let n = r.len() / 2;
    *r.select_nth_unstable_by(n, f32::total_cmp).1
}
/// Exposures merged into one, or a burst: `first` is the one that the others are laid on and have to agree with; `gain`: how much brighter each is made.
pub struct Job<'a> {
    first: &'a Light,
    noise: Noise,
    stack: Stack,
}
/// What became of a photograph.
#[derive(Clone, Debug)]
pub struct Told {
    pub added: Added,
    pub gain: f32,
    /// Pixels by which it lay elsewhere, and what was left of that.
    pub moved: f64,
    pub rms: f64,
}
impl<'a> Job<'a> {
    pub fn new(first: &'a Light) -> Job<'a> {
        let mut stack = Stack::new(first.w, first.h);
        let noise = Noise::of(first);
        stack.add(&first.px, 1.0, first.full, noise);
        Job { first, noise, stack }
    }
    /// Err: it does not show what the first one shows.
    pub fn add(&mut self, l: &Light, said: f32) -> Result<Told, String> {
        use super::place;
        let noise = Noise::of(l);
        // (a border between light and dark lies where it is seen to lie, which a sensor that is full moves)
        let dark = |n: &Noise, gain: f32| 3.0 * gain * n.var(0.01 / gain).sqrt();
        let both = place::Both { low: dark(&self.noise, 1.0).max(dark(&noise, said)).clamp(0.002, 0.1), top: 0.75 * self.first.full.min(l.full * said) };
        let (looked, p) = rayon::join(|| place::pyramid(self.first, 1.0, both), || place::pyramid(l, said, both));
        let a = place::place(&place::Looked::new(&looked), &place::Looked::new(&p), crate::fit::Dof::PERSPECTIVE).ok_or("it does not show the same thing")?;
        let f = place::Field::find(&looked, &p, &a.m);
        drop((looked, p));
        let px = place::laid(l, &a.m, Some(&f), self.first.w, self.first.h);
        let g = gain(self.first, &px, said);
        let added = self.stack.add(&px, g, l.full, noise);
        let c = [self.first.w as f64 * 0.5, self.first.h as f64 * 0.5];
        Ok(Told { added, gain: g, moved: crate::geom::dist(crate::geom::apply(&a.m, c), c), rms: a.rms })
    }
    pub fn lost(&self) -> f32 {
        self.stack.lost()
    }
    pub fn light(self) -> Light {
        self.stack.light(self.first)
    }
}
