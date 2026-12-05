//! Photographs of one thing that are sharp in different places become one that is sharp everywhere: of every detail, small and large, the photograph is taken that
//! shows most of it (Burt, Kolczynski: Enhanced image capture through fusion, 1993, with the pyramids of Burt, Adelson 1983).
use super::place::{self, Both, Looked};
use crate::fit::Dof;
use crate::geom::*;
use half::f16;
use pn_color::Mat3;
use pn_media::Light;
use rayon::prelude::*;

/// Light is compared in stops; what is darker than this is no detail.
const DARK: f32 = 0.01;
#[derive(Clone)]
struct Plane {
    w: usize,
    h: usize,
    px: Vec<[f32; 3]>,
}
const K: [f32; 5] = [0.0625, 0.25, 0.375, 0.25, 0.0625];
impl Plane {
    /// Half as wide and high.
    fn less(&self) -> Plane {
        let (w, h) = (self.w.div_ceil(2), self.h.div_ceil(2));
        let mut px = vec![[0f32; 3]; w * h];
        px.par_chunks_mut(w).enumerate().for_each(|(y, out)| {
            let rows: [usize; 5] = std::array::from_fn(|j| (y * 2 + j).saturating_sub(2).min(self.h - 1) * self.w);
            let line: Vec<[f32; 3]> = (0..self.w).map(|x| std::array::from_fn(|c| (0..5).map(|j| K[j] * self.px[rows[j] + x][c]).sum())).collect();
            for (x, o) in out.iter_mut().enumerate() {
                for j in 0..5 {
                    let p = line[(x * 2 + j).saturating_sub(2).min(self.w - 1)];
                    (0..3).for_each(|c| o[c] += K[j] * p[c])
                }
            }
        });
        Plane { w, h, px }
    }
    /// As it would be twice as large; `f` is told of each pixel.
    fn more(&self, to: &mut Plane, f: impl Fn(&mut [f32; 3], [f32; 3]) + Sync) {
        let (w, h) = (to.w, to.h);
        // of an even place three pixels of the small one are near, of an odd one two
        let near = |i: usize, n: usize| -> [(usize, f32); 3] {
            let k = i / 2;
            if i.is_multiple_of(2) { [(k.saturating_sub(1), 0.125), (k, 0.75), ((k + 1).min(n - 1), 0.125)] } else { [(k, 0.5), ((k + 1).min(n - 1), 0.5), (k, 0.0)] }
        };
        to.px.par_chunks_mut(w).enumerate().for_each(|(y, out)| {
            let rows = near(y.min(h - 1), self.h);
            let line: Vec<[f32; 3]> = (0..self.w).map(|x| std::array::from_fn(|c| rows.iter().map(|(j, k)| k * self.px[j * self.w + x][c]).sum())).collect();
            for (x, o) in out.iter_mut().enumerate() {
                let n = near(x, self.w);
                f(o, std::array::from_fn(|c| n.iter().map(|(i, k)| k * line[*i][c]).sum()))
            }
        })
    }
}
/// Details from the smallest to the largest, then what is left.
fn details(p: Plane) -> Vec<Plane> {
    let mut out = vec![p];
    while out.len() < 9 && out[out.len() - 1].w.min(out[out.len() - 1].h) > 24 {
        let n = out[out.len() - 1].less();
        out.push(n)
    }
    for i in 0..out.len() - 1 {
        let (a, b) = out.split_at_mut(i + 1);
        b[0].more(&mut a[i], |o, v| (0..3).for_each(|c| o[c] -= v[c]))
    }
    out
}
/// How much detail there is about each pixel, and of which size it is: what is large speaks for what is small inside of it.
fn strength(all: &[Plane]) -> Vec<Vec<f32>> {
    let mut out: Vec<Vec<f32>> = all[..all.len() - 1]
        .iter()
        .map(|p| {
            let mut e: Vec<f32> = p.px.par_iter().map(|v| { let d = 0.25 * v[0] + 0.6 * v[1] + 0.15 * v[2]; d * d }).collect();
            super::pano::soft(&mut e, p.w, 2, 2);
            e
        })
        .collect();
    for i in (0..out.len().saturating_sub(1)).rev() {
        let (a, b) = out.split_at_mut(i + 1);
        let (w, w2, h2) = (all[i].w, all[i + 1].w, all[i + 1].h);
        let large = &b[0];
        a[i].par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            for (x, e) in row.iter_mut().enumerate() {
                *e += 0.25 * large[(y / 2).min(h2 - 1) * w2 + (x / 2).min(w2 - 1)]
            }
        })
    }
    out
}
/// What became of a photograph: share of the picture that is from it, how much larger it shows things, and how far the points are off.
#[derive(Copy, Clone, Debug)]
pub struct Told {
    pub taken: f32,
    pub scale: f64,
    pub rms: f64,
}
pub struct Focus {
    like: Light,
    best: Vec<Plane>,
    most: Vec<Vec<f32>>,
    last: crate::image::Pyramid,
    /// From the first photograph to the one before.
    at: Mat3,
    /// What all of them show: left, top, right, bottom.
    all: [f64; 4],
}
fn stops(px: &[[f16; 3]], gain: f32, or: Option<&[[f16; 3]]>) -> Vec<[f32; 3]> {
    px.par_iter()
        .enumerate()
        .map(|(i, p)| {
            let (p, gain) = match or {
                Some(o) if p[0].is_nan() => (&o[i], 1.0),
                _ => (p, gain),
            };
            p.map(|v| (v.to_f32() * gain + DARK).ln())
        })
        .collect()
}
impl Focus {
    pub fn new(first: Light) -> Focus {
        let best = details(Plane { w: first.w, h: first.h, px: stops(&first.px, 1.0, None) });
        let most = strength(&best);
        Focus { last: place::pyramid(&first, 1.0, Both::ALL), best, most, at: Mat3::ID, all: [0.0, 0.0, first.w as f64, first.h as f64], like: first }
    }
    /// The next one, which is sharp beside where the last one was. Err: it does not show the same thing.
    pub fn add(&mut self, l: &Light, gain: f32) -> Result<Told, String> {
        let p = place::pyramid(l, gain, Both::ALL);
        let a = place::place(&Looked::new(&self.last), &Looked::new(&p), Dof::SIMILARITY).ok_or("it does not show the same thing")?;
        let m = normalized(&a.m.mul(&self.at));
        let px = place::laid(l, &m, None, self.like.w, self.like.h);
        let (w, h, back) = (l.w as f64, l.h as f64, inverse(&m));
        let c = [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]].map(|p| apply(&back, p));
        self.all = [self.all[0].max(c[0][0]).max(c[3][0]), self.all[1].max(c[0][1]).max(c[1][1]), self.all[2].min(c[1][0]).min(c[2][0]), self.all[3].min(c[2][1]).min(c[3][1])];
        let new = details(Plane { w: self.like.w, h: self.like.h, px: stops(&px, gain, Some(&self.like.px)) });
        drop(px);
        let e = strength(&new);
        let (mut taken, mut above) = (0.0, 0);
        for (i, (best, new)) in self.best.iter_mut().zip(&new).enumerate() {
            // what is left is from the one that shows most of the largest details
            let k = i.min(e.len() - 1);
            let (w, most) = (new.w, &self.most[k]);
            let wide = if i < e.len() { w } else { above };
            let at = |j: usize| if i < e.len() { j } else { (j / w * 2).min(most.len() / wide - 1) * wide + (j % w * 2).min(wide - 1) };
            let n: usize = best.px.par_iter_mut().enumerate().map(|(j, b)| { let m = e[k][at(j)] > most[at(j)] * 1.05; if m { *b = new.px[j] } m as usize }).sum();
            above = w;
            if i == 0 {
                taken = n as f32 / new.px.len() as f32
            }
        }
        for (m, e) in self.most.iter_mut().zip(&e) {
            m.par_iter_mut().zip(e).for_each(|(m, e)| if *e > *m * 1.05 { *m = *e })
        }
        self.at = m;
        self.last = p;
        let j = jacobian(&m, [w * 0.5, h * 0.5]);
        Ok(Told { taken, scale: (j[0] * j[3] - j[1] * j[2]).abs().sqrt(), rms: a.rms })
    }
    /// What all of them show.
    pub fn light(mut self) -> Light {
        for i in (0..self.best.len() - 1).rev() {
            let (a, b) = self.best.split_at_mut(i + 1);
            b[0].more(&mut a[i], |o, v| (0..3).for_each(|c| o[c] += v[c]))
        }
        let p = &self.best[0];
        let [x0, y0] = [0, 1].map(|k| self.all[k].ceil().max(0.0) as usize);
        let (x1, y1) = ((self.all[2].floor() as usize).min(p.w).max(x0 + 1), (self.all[3].floor() as usize).min(p.h).max(y0 + 1));
        let (w, h) = (x1 - x0, y1 - y0);
        let px = (0..w * h).into_par_iter().map(|i| p.px[(y0 + i / w) * p.w + x0 + i % w].map(|v| f16::from_f32((v.exp() - DARK).max(0.0)))).collect();
        Light { w, h, px, full: self.like.full, kelvin: self.like.kelvin, tint: self.like.tint }
    }
}
