//! Many photographs of one view, and what each place is of all of them: the brightest (stars draw their lines), the mean (water becomes mist: one long exposure), or
//! what is there most of the time (who walked through is gone).
use super::{place, stack};
use half::f16;
use pn_media::Light;
use rayon::prelude::*;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Way {
    Brightest,
    Mean,
    Often,
}
/// Photographs that are held at a time until it is known what is there most of the time: bytes of them.
const HELD: usize = 5 << 30;
/// What became of a photograph: how much brighter it was made, and the pixels by which it lay elsewhere.
#[derive(Copy, Clone, Debug)]
pub struct Told {
    pub gain: f32,
    pub moved: f64,
}
pub struct Many {
    way: Way,
    first: Light,
    noise: stack::Noise,
    sum: Vec<[f32; 4]>,
    most: Vec<[f16; 3]>,
    /// Photographs, and of how many each one is.
    held: Vec<(Vec<[f16; 3]>, u32)>,
    count: usize,
}
fn lum(p: [f32; 3]) -> f32 {
    0.2627 * p[0] + 0.678 * p[1] + 0.0593 * p[2]
}
/// Means of the four quarters of a square of eight pixels: noise is of single pixels.
fn quarters(px: &[[f16; 3]], w: usize, at: usize, gain: f32) -> [f32; 4] {
    let mut q = [0f32; 4];
    for y in 0..8 {
        for x in 0..8 {
            q[(y / 4) * 2 + x / 4] += px[at + y * w + x][1].to_f32() * gain
        }
    }
    q.map(|v| v / 16.0)
}
/// Places with the most detail, by which two photographs are compared.
fn places(l: &Light) -> Vec<usize> {
    const N: usize = 8;
    let (nx, ny) = (l.w / N, l.h / N);
    let step = ((nx * ny) as f64 / 12_000.0).sqrt().ceil().max(1.0) as usize;
    let mut v: Vec<(f32, usize)> = (0..ny)
        .step_by(step)
        .flat_map(|j| (0..nx).step_by(step).map(move |i| (i, j)))
        .map(|(i, j)| {
            let at = j * N * l.w + i * N;
            let q = quarters(&l.px, l.w, at, 1.0);
            let m = q.iter().sum::<f32>() / 4.0 + 1e-4;
            (q.iter().map(|v| (v - m).abs()).sum::<f32>() / m, at)
        })
        .collect();
    v.sort_by(|a, b| b.0.total_cmp(&a.0));
    v.truncate((v.len() / 3).max(1));
    v.into_iter().map(|x| x.1).collect()
}
/// How far two photographs differ in the quarter of the places where they differ least, and the share of the places that the second one has.
fn apart(l: &Light, px: &[[f16; 3]], gain: f32, at: &[usize]) -> (f32, f32) {
    let mut v: Vec<f32> = at
        .iter()
        .filter_map(|i| {
            let (a, b) = (quarters(&l.px, l.w, *i, 1.0), quarters(px, l.w, *i, gain));
            let d: f32 = a.iter().zip(&b).map(|(a, b)| (a - b).abs()).sum::<f32>() / (a.iter().chain(&b).sum::<f32>() + 1e-4);
            d.is_finite().then_some(d)
        })
        .collect();
    let has = v.len() as f32 / at.len().max(1) as f32;
    if v.is_empty() {
        return (f32::MAX, 0.0);
    }
    let n = v.len() / 4;
    (*v.select_nth_unstable_by(n, f32::total_cmp).1, has)
}
/// Photographs that differ more than this in the places that they share best show other things.
const OTHER: f32 = 0.12;
/// How alike two pictures of a size are as a whole, -1..1.
fn alike(a: &Light, b: &Light) -> f32 {
    const N: usize = 48;
    let grid = |l: &Light| -> Vec<f32> {
        (0..N * N)
            .map(|i| {
                let (x0, y0) = ((i % N) * l.w / N, (i / N) * l.h / N);
                let (dx, dy) = ((l.w / N).max(1), (l.h / N).max(1));
                let s: f32 = (0..16).map(|k| lum(l.at((x0 + (k % 4) * dx / 4).min(l.w - 1), (y0 + (k / 4) * dy / 4).min(l.h - 1)))).sum();
                (s / 16.0 + 1e-4).ln()
            })
            .collect()
    };
    let (a, b) = (grid(a), grid(b));
    let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
    let (ma, mb) = (mean(&a), mean(&b));
    let (mut ab, mut aa, mut bb) = (0.0, 1e-9, 1e-9);
    for (x, y) in a.iter().zip(&b) {
        let (x, y) = (x - ma, y - mb);
        (ab, aa, bb) = (ab + x * y, aa + x * x, bb + y * y)
    }
    ab / (aa * bb).sqrt()
}
impl Many {
    pub fn new(way: Way, first: Light) -> Many {
        let noise = stack::Noise::of(&first);
        let sum = if way == Way::Often { vec![] } else { first.px.par_iter().map(|p| { let [r, g, b] = p.map(f16::to_f32); [r, g, b, 1.0] }).collect() };
        let most = if way == Way::Brightest { first.px.clone() } else { vec![] };
        let held = if way == Way::Often { vec![(first.px.clone(), 1)] } else { vec![] };
        Many { way, first, noise, sum, most, held, count: 1 }
    }
    /// Err: it does not show what the first one shows. Stars wander while the ground stands still, so that photographs of them are not laid on each other; others are,
    /// unless the camera stood still.
    pub fn add(&mut self, l: &Light, said: f32) -> Result<Told, String> {
        let same = (l.w, l.h) == (self.first.w, self.first.h);
        let (px, moved) = if self.way == Way::Brightest {
            if !same {
                return Err("it is not as large as the first one".into());
            }
            if alike(&self.first, l) < 0.2 {
                return Err("it does not show the same thing".into());
            }
            (l.px.clone(), 0.0)
        } else {
            self.laid(l, said, same)?
        };
        let gain = if self.way == Way::Brightest { said } else { stack::gain(&self.first, &px, said) };
        self.count += 1;
        match self.way {
            Way::Often => {
                let px = if (gain - 1.0).abs() < 1e-3 { px } else { px.par_iter().map(|p| p.map(|v| f16::from_f32(v.to_f32() * gain))).collect() };
                self.held.push((px, 1));
                if self.held.len() >= (HELD / (self.first.px.len() * 6).max(1)).clamp(3, 101) {
                    let n = self.held.iter().map(|h| h.1).sum();
                    self.held = vec![(self.often(), n)]
                }
            }
            _ => {
                self.sum.par_iter_mut().zip(&px).for_each(|(s, p)| {
                    let p = p.map(|v| v.to_f32() * gain);
                    if p[1].is_finite() {
                        *s = [s[0] + p[0], s[1] + p[1], s[2] + p[2], s[3] + 1.0]
                    }
                });
                if self.way == Way::Brightest {
                    self.most.par_iter_mut().zip(&px).for_each(|(m, p)| {
                        let p = p.map(|v| v.to_f32() * gain);
                        if lum(p) > lum(m.map(f16::to_f32)) {
                            *m = p.map(f16::from_f32)
                        }
                    })
                }
            }
        }
        Ok(Told { gain, moved })
    }
    fn laid(&self, l: &Light, said: f32, same: bool) -> Result<(Vec<[f16; 3]>, f64), String> {
        let at = places(&self.first);
        let still = if same { apart(&self.first, &l.px, said, &at).0 } else { f32::MAX };
        let both = place::Both { low: 0.003, top: 0.75 * self.first.full.min(l.full * said) };
        let (a, b) = rayon::join(|| place::pyramid(&self.first, 1.0, both), || place::pyramid(l, said, both));
        let found = place::place(&place::Looked::new(&a), &place::Looked::new(&b), crate::fit::Dof::PERSPECTIVE);
        drop((a, b));
        let (w, h) = (self.first.w as f64, self.first.h as f64);
        let Some(f) = found else {
            // (of water and leaves there is nothing to be found again: a camera that stands shows the same picture)
            if same && alike(&self.first, l) > 0.8 {
                return Ok((l.px.clone(), 0.0));
            }
            return Err("it does not show the same thing".into());
        };
        let far = |p: [f64; 2]| crate::geom::dist(crate::geom::apply(&f.m, p), p);
        let most = [[0.0, 0.0], [w, 0.0], [0.0, h], [w, h]].into_iter().map(far).fold(0.0, f64::max);
        if same && most < 0.4 {
            return Ok((l.px.clone(), 0.0));
        }
        let px = place::laid(l, &f.m, None, self.first.w, self.first.h);
        let (there, has) = apart(&self.first, &px, said, &at);
        // (what wanders, as clouds do, is followed only where nothing stands still)
        if same && still < OTHER && still <= 1.5 * there {
            return Ok((l.px.clone(), 0.0));
        }
        if there > OTHER || has < 0.5 {
            return Err("it does not show the same thing".into());
        }
        Ok((px, far([w * 0.5, h * 0.5])))
    }
    /// What is there most of the time: the one in the middle, and the mean of those that are no farther from it than noise is.
    fn often(&self) -> Vec<[f16; 3]> {
        let (held, noise) = (&self.held, self.noise);
        (0..self.first.px.len())
            .into_par_iter()
            .map_init(Vec::new, |v: &mut Vec<(f32, u32)>, i| {
                [0, 1, 2].map(|c| {
                    v.clear();
                    v.extend(held.iter().map(|h| (h.0[i][c].to_f32(), h.1)).filter(|x| x.0.is_finite()));
                    v.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
                    let all: u32 = v.iter().map(|x| x.1).sum();
                    let mut n = 0;
                    let mut mid = 0.0;
                    for (k, x) in v.iter().enumerate() {
                        n += x.1;
                        if n * 2 == all {
                            mid = (x.0 + v.get(k + 1).map_or(x.0, |y| y.0)) * 0.5;
                            break;
                        }
                        if n * 2 > all {
                            mid = x.0;
                            break;
                        }
                    }
                    let near = 2.5 * noise.var(mid).sqrt();
                    let (mut s, mut w) = (0.0, 0.0);
                    for x in v.iter().filter(|x| (x.0 - mid).abs() <= near) {
                        (s, w) = (s + x.0 * x.1 as f32, w + x.1 as f32)
                    }
                    f16::from_f32(if w > 0.0 { s / w } else { mid })
                })
            })
            .collect()
    }
    pub fn count(&self) -> usize {
        self.count
    }
    pub fn light(self) -> Light {
        let px = match self.way {
            Way::Often => self.often(),
            Way::Mean => self.sum.par_iter().map(|s| [0, 1, 2].map(|c| f16::from_f32(s[c] / s[3]))).collect(),
            Way::Brightest => {
                // of many even places the brightest is noise: there it is the mean of them
                let far = (2.0 * (self.count as f32).ln()).sqrt() * 0.9;
                let noise = self.noise;
                self.sum
                    .par_iter()
                    .zip(&self.most)
                    .map(|(s, m)| {
                        let (mean, m) = ([0, 1, 2].map(|c| s[c] / s[3]), m.map(f16::to_f32));
                        let sd = noise.var(lum(mean)).sqrt();
                        let t = (((lum(m) - lum(mean)) / sd - far) * 0.5).clamp(0.0, 1.0);
                        let t = t * t * (3.0 - 2.0 * t);
                        [0, 1, 2].map(|c| f16::from_f32(mean[c] + (m[c] - mean[c]) * t))
                    })
                    .collect()
            }
        };
        Light { px, ..self.first }
    }
}
