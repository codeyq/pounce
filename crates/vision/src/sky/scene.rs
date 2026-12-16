//! What is asked of every place of a photograph before it is said whether it is sky: what `look` asks of a frame of film, how fine what is there is, and what the system says of
//! parts of the photo and of the whole of it: snow, a lake, a white wall and the wall of a studio look like sky by themselves and not with what is around them.
use super::look::{Looks, Small, again, boxed, first, ranks};
use crate::frames::Picture;
use rayon::prelude::*;

/// Words that the system knows; of some that mean nearly the same the surest counts.
pub const WORDS: [&[&str]; 27] = [
    &["sky"],
    &["blue_sky"],
    &["cloudy"],
    &["night_sky"],
    &["sunset_sunrise"],
    &["celestial_body", "sun"],
    &["water"],
    &["lake", "river", "ocean"],
    &["snow"],
    &["land"],
    &["hill", "mountain", "cliff"],
    &["plant"],
    &["foliage", "shrub"],
    &["branch"],
    &["grass"],
    &["structure"],
    &["building", "domicile", "roof"],
    &["portal", "conveyance"],
    &["fence"],
    &["road", "path", "street"],
    &["rocks", "shore"],
    &["material", "wood_processed"],
    &["machine", "vehicle"],
    &["aircraft"],
    &["people"],
    &["outdoor"],
    &["interior_room"],
];
/// So many of them are asked for of every place; the last only says that a photo was taken inside.
const ASKED: usize = WORDS.len() - 1;
/// Where "outdoor" is among them.
const OUTDOOR: usize = 25;
/// How surely a photo of which this is said was taken outside: of people before a white sky hardly anything is said but that they are people; a house, plants and land behind them
/// say it.
pub fn outside(said: &Said) -> f32 {
    if said[26] > 0.05 { 0.0 } else { [9, 11, 15, OUTDOOR].iter().map(|k| said[*k]).fold(0.0, f32::max) }
}
/// How surely it is said to be.
pub fn outdoor(said: &Said) -> f32 {
    said[OUTDOOR]
}
/// Where what is built is: houses, doors and windows, machines.
pub const BUILT: [usize; 3] = [16, 17, 22];
/// How surely each of them is there, 0 to 1.
pub type Said = [f32; WORDS.len()];
/// What is said of a part of a photo (left, top, right, bottom in shares of it).
pub type Ask<'a> = &'a (dyn Fn([f32; 4]) -> Said + 'a);
/// What is said of a photo, and of parts of it that overlap, row by row.
pub struct Says {
    pub all: Said,
    nx: usize,
    ny: usize,
    /// The size of a part, in shares of the photo.
    part: [f32; 2],
    v: Vec<Said>,
}
impl Says {
    /// Parts of three tenths of its length, from edge to edge, each a third of itself beside the next.
    pub fn of((w, h): (usize, usize), all: Said, ask: Ask) -> Says {
        let (w, h) = (w as f32, h as f32);
        let side = (w.max(h) * 0.3).min(w).min(h);
        let many = |n: f32| ((n - side) / side * 3.0).round() as usize + 1;
        let (nx, ny) = (many(w), many(h));
        let part = [side / w, side / h];
        let at = |i: usize, n: usize, part: f32| if n > 1 { (1.0 - part) * i as f32 / (n - 1) as f32 } else { (1.0 - part) * 0.5 };
        let v = (0..nx * ny).map(|k| { let (x, y) = (at(k % nx, nx, part[0]), at(k / nx, ny, part[1])); ask([x, y, x + part[0], y + part[1]]) }).collect();
        Says { all, nx, ny, part, v }
    }
    /// How surely there is sky in the part of it where it is surest.
    pub fn most(&self) -> f32 {
        self.v.iter().fold(self.all[0], |a, v| a.max(v[0]))
    }
    /// What is said of a place: of the parts whose middles are nearest.
    pub fn at(&self, uv: [f32; 2]) -> Said {
        let along = |u: f32, n: usize, part: f32| if n > 1 { ((u - part * 0.5) / (1.0 - part) * (n - 1) as f32).clamp(0.0, (n - 1) as f32) } else { 0.0 };
        let (x, y) = (along(uv[0], self.nx, self.part[0]), along(uv[1], self.ny, self.part[1]));
        let (i, j) = (x as usize, y as usize);
        let (fx, fy) = (x - i as f32, y - j as f32);
        let g = |a: usize, b: usize| &self.v[(j + b).min(self.ny - 1) * self.nx + (i + a).min(self.nx - 1)];
        let (a, b, c, d) = (g(0, 0), g(1, 0), g(0, 1), g(1, 1));
        std::array::from_fn(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy)
    }
}
/// How much changes from pixel to pixel in every place of the small picture: of one four times as large, so that photos of every size are asked the same.
pub fn detail(p: &Picture, s: &Small) -> Vec<f32> {
    const K: usize = 4;
    let (w, h) = (s.w * K, s.h * K);
    let (kx, ky) = (p.w as f32 / w as f32, p.h as f32 / h as f32);
    let y: Vec<f32> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            let (x0, y0) = ((x * kx) as usize, (y * ky) as usize);
            let (x1, y1) = ((((x + 1.0) * kx) as usize).clamp(x0 + 1, (p.w as usize).max(x0 + 1)), (((y + 1.0) * ky) as usize).clamp(y0 + 1, (p.h as usize).max(y0 + 1)));
            let mut t = 0u32;
            for v in y0..y1 { for u in x0..x1 { let q = (v.min(p.h as usize - 1) * p.w as usize + u.min(p.w as usize - 1)) * 4; t += p.bgra[q] as u32 + 2 * p.bgra[q + 1] as u32 + p.bgra[q + 2] as u32 } }
            t as f32 / (1020 * (x1 - x0) * (y1 - y0)) as f32
        })
        .collect();
    (0..s.w * s.h)
        .into_par_iter()
        .map(|i| {
            let (x, v) = (i % s.w * K, i / s.w * K);
            let mut t = 0.0;
            for b in v..v + K { for a in x..x + K { let o = y[b * w + a]; t += (y[b * w + (a + 1).min(w - 1)] - o).abs() + (y[(b + 1).min(h - 1) * w + a] - o).abs() } }
            t / (2 * K * K) as f32
        })
        .collect()
}
fn logit(v: f32) -> f32 {
    let v = v.clamp(0.004, 0.996);
    (v / (1.0 - v)).ln()
}
/// Columns of `look` that are not asked of a photo: what was crossed on the straight way up, what is so of a row, and what lies so far above, below and beside. They give a sky
/// upright and level edges where there is nothing, and decisions without them are as good.
fn not(k: usize) -> bool {
    (27..=30).contains(&k) || (34..=60).contains(&k)
}
fn not_again(k: usize) -> bool {
    (4..=17).contains(&k)
}
fn without(v: Vec<Vec<f32>>, not: fn(usize) -> bool) -> Vec<Vec<f32>> {
    v.into_iter().enumerate().filter(|(k, _)| !not(*k)).map(|x| x.1).collect()
}
/// What is asked first. `own`: what is said of a frame of film that looks like this.
pub fn asked(s: &Small, rough: &[f32], says: &Says, own: &[f32]) -> Looks {
    let (w, h, n) = (s.w, s.h, s.w * s.h);
    let mut all = without(first(s).all, not);
    all.push(own.iter().map(|v| logit(*v)).collect());
    let d = rough.to_vec();
    let wide: Vec<Vec<f32>> = [1, 4].iter().map(|r| boxed(&d, w, h, *r, *r)).collect();
    all.push(ranks(&wide[1]));
    all.push(d);
    all.extend(wide);
    let at: Vec<Said> = (0..n).map(|i| says.at([((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32])).collect();
    for k in 0..ASKED { all.push(at.iter().map(|v| v[k]).collect()) }
    let most = says.most().max(0.001);
    all.push(at.iter().map(|v| v[0] / most).collect());
    // (of the whole only this: more of it would say which photo it is, and not what is in it)
    for k in [0, OUTDOOR] { all.push(vec![says.all[k]; n]) }
    Looks { n, all }
}
/// What is asked when something has been said (`p`) of every place.
pub fn asked_again(s: &Small, e: &Edges, p: &[f32]) -> Vec<Vec<f32>> {
    // (three that do not need each other, at once)
    let (mut all, (near, far)) = rayon::join(|| without(again(s, p), not_again), || rayon::join(|| e.flow(p, 0.03), || e.flow(p, 0.002)));
    all.push(near);
    all.push(far);
    all
}
/// What is an edge where something is asked.
pub const STEP: f32 = 0.015;
pub const LEAK: f32 = 0.001;
/// How alike a place is to those beside it: right, below, below to the right, below to the left.
pub struct Edges {
    w: usize,
    h: usize,
    v: Vec<[f32; 4]>,
}
impl Edges {
    /// `step`: so much changes at an edge; `leak`: so much goes across it all the same.
    pub fn new(s: &Small, step: f32, leak: f32) -> Edges {
        Edges::of(s.w, s.h, &s.c, step, leak)
    }
    fn of(w: usize, h: usize, c: &[[f32; 3]], step: f32, leak: f32) -> Edges {
        let y = |c: &[f32; 3]| c[0].max(c[1]).max(c[2]);
        let of = |i: usize, j: usize, far: f32| {
            let (a, b) = (&c[i], &c[j]);
            // (a step in the dark is a smaller number)
            let d = (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max) / (0.15 + 0.85 * y(a).max(y(b)));
            far * ((-d / step).exp() + leak)
        };
        let v = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let (r, b) = (x + 1 < w, y + 1 < h);
                [if r { of(i, i + 1, 1.0) } else { 0.0 }, if b { of(i, i + w, 1.0) } else { 0.0 }, if r && b { of(i, i + w + 1, 0.5) } else { 0.0 }, if x > 0 && b { of(i, i + w - 1, 0.5) } else { 0.0 }]
            })
            .collect();
        Edges { w, h, v }
    }
    /// What is said of every place, evened out over what is alike and touches: the less it is held, the further. (Least squares; conjugate gradients.)
    pub fn flow(&self, p: &[f32], hold: f32) -> Vec<f32> {
        let (w, n) = (self.w, self.w * self.h);
        let next = [1, w, w + 1, w.wrapping_sub(1)];
        let mut sum = vec![hold; n];
        for i in 0..n { for k in 0..4 { let v = self.v[i][k]; if v > 0.0 { sum[i] += v; sum[i + next[k]] += v } } }
        // (o[i] = sum[i] x[i], then o[i] -= v x[j] and o[j] -= v x[i] for every edge of every place in their order; gathered at each place, as they come to it: from
        // those before it that it is beside, in their order, then its own. The same numbers in the same order, without writing every place five times.)
        let back = [(w + 1, 2), (w, 1), (w.wrapping_sub(1), 3), (1, 0)];
        let mul = |x: &[f32], o: &mut [f32]| {
            for (m, o) in o.iter_mut().enumerate() {
                let mut a = sum[m] * x[m];
                for (d, k) in back {
                    if m >= d {
                        let v = self.v[m - d][k];
                        if v > 0.0 {
                            a -= v * x[m - d]
                        }
                    }
                }
                for k in 0..4 {
                    let v = self.v[m][k];
                    if v > 0.0 {
                        a -= v * x[m + next[k]]
                    }
                }
                *o = a
            }
        };
        let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| *a as f64 * *b as f64).sum::<f64>();
        let mut x = p.to_vec();
        let mut q = vec![0f32; n];
        mul(&x, &mut q);
        let mut r: Vec<f32> = (0..n).map(|i| hold * p[i] - q[i]).collect();
        let mut z: Vec<f32> = r.iter().zip(&sum).map(|(r, s)| r / s).collect();
        let mut d = z.clone();
        let mut rz = dot(&r, &z);
        let stop = rz * 1e-6 + 1e-12;
        for _ in 0..120 {
            mul(&d, &mut q);
            let a = rz / dot(&d, &q).max(1e-30);
            for i in 0..n { x[i] += a as f32 * d[i]; r[i] -= a as f32 * q[i]; z[i] = r[i] / sum[i] }
            let new = dot(&r, &z);
            if new < stop { break }
            let b = (new / rz) as f32;
            rz = new;
            for i in 0..n { d[i] = z[i] + b * d[i] }
        }
        x
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// The solver as it was first written, every edge sent to both of its places in their order: `flow` has to give what it gave, bit for bit.
    fn flow_before(e: &Edges, p: &[f32], hold: f32) -> Vec<f32> {
        let (w, n) = (e.w, e.w * e.h);
        let next = [1, w, w + 1, w.wrapping_sub(1)];
        let mut sum = vec![hold; n];
        for i in 0..n { for k in 0..4 { let v = e.v[i][k]; if v > 0.0 { sum[i] += v; sum[i + next[k]] += v } } }
        let mul = |x: &[f32], o: &mut [f32]| {
            for i in 0..n { o[i] = sum[i] * x[i] }
            for i in 0..n { for k in 0..4 { let v = e.v[i][k]; if v > 0.0 { let j = i + next[k]; o[i] -= v * x[j]; o[j] -= v * x[i] } } }
        };
        let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| *a as f64 * *b as f64).sum::<f64>();
        let mut x = p.to_vec();
        let mut q = vec![0f32; n];
        mul(&x, &mut q);
        let mut r: Vec<f32> = (0..n).map(|i| hold * p[i] - q[i]).collect();
        let mut z: Vec<f32> = r.iter().zip(&sum).map(|(r, s)| r / s).collect();
        let mut d = z.clone();
        let mut rz = dot(&r, &z);
        let stop = rz * 1e-6 + 1e-12;
        for _ in 0..120 {
            mul(&d, &mut q);
            let a = rz / dot(&d, &q).max(1e-30);
            for i in 0..n { x[i] += a as f32 * d[i]; r[i] -= a as f32 * q[i]; z[i] = r[i] / sum[i] }
            let new = dot(&r, &z);
            if new < stop { break }
            let b = (new / rz) as f32;
            rz = new;
            for i in 0..n { d[i] = z[i] + b * d[i] }
        }
        x
    }
    #[test]
    fn the_flow_is_what_it_was_bit_for_bit() {
        for (w, h, seed) in [(16usize, 16usize, 1u32), (37, 23, 2), (224, 126, 3), (126, 224, 4), (224, 149, 5)] {
            let mut r = seed.wrapping_mul(2_654_435_761) | 1;
            let mut rnd = move || {
                r ^= r << 13;
                r ^= r >> 17;
                r ^= r << 5;
                (r % 10_000) as f32 / 10_000.0
            };
            // a sky above, something below with a ragged edge, and grain; what is said is uneven
            let c: Vec<[f32; 3]> = (0..w * h).map(|i| { let (x, y) = (i % w, i / w); let b = if y + (x * 7 % 11) < h / 2 { 0.8 } else { 0.25 }; [b + 0.04 * rnd(), b * 0.9 + 0.04 * rnd(), b * 0.7 + 0.04 * rnd()] }).collect();
            let p: Vec<f32> = (0..w * h).map(|i| if i % w < w / 3 { rnd() } else { 0.5 * rnd() }).collect();
            for (step, leak, hold) in [(STEP, LEAK, 0.03), (STEP, LEAK, 0.002), (0.005, 1e-4, 5e-4), (0.008, 3e-4, 0.004)] {
                let e = Edges::of(w, h, &c, step, leak);
                let (now, was) = (e.flow(&p, hold), flow_before(&e, &p, hold));
                assert!(now.iter().zip(&was).all(|(a, b)| a.to_bits() == b.to_bits()), "{w}x{h}, hold {hold}");
            }
        }
    }
}
