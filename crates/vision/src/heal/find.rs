//! What is to be repaired, found: dust of the sensor, red eyes, people behind those that a photo is of.
use crate::apple::{self, Instances, Level, PersonSegmenter};
use crate::frames::Picture;
use crate::landmarks as lm;
use crate::mask::{Mask, seen_people};
use pn_base::*;
use rayon::prelude::*;

/// A dark spot: its place (shares of the photo), its size (heights), by how much it is darker than what is around it, and how many times the noise there that is.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Dust {
    pub at: [f32; 2],
    pub radius: f32,
    /// Of what is dark in it.
    pub size: f32,
    pub dark: f32,
    pub sure: f32,
}
fn luma(p: &Picture) -> Vec<f32> {
    p.bgra.as_chunks::<4>().0.iter().map(|c| (c[0] as f32 * 0.0722 + c[1] as f32 * 0.7152 + c[2] as f32 * 0.2126) / 255.0).collect()
}
/// What is around a place and in it: the middle, its light against that around, how even it is around, and whether it is darker than every side.
fn look(y: &[f32], (w, h): (i32, i32), (cx, cy): (f32, f32), r: f32) -> Option<(f32, f32)> {
    if cx < r * 2.4 || cy < r * 2.4 || cx > w as f32 - r * 2.4 || cy > h as f32 - r * 2.4 {
        return None;
    }
    let at = |x: f32, v: f32| y[(v as usize) * w as usize + x as usize];
    let (mut inner, mut n) = (0.0, 0.0);
    let s = (r * 0.5).max(0.5);
    for j in -2..=2 {
        for i in -2..=2 {
            let (a, b) = (i as f32 * s * 0.5, j as f32 * s * 0.5);
            if a.hypot(b) <= s {
                inner += at(cx + a, cy + b);
                n += 1.0
            }
        }
    }
    let inner = inner / n;
    // sixteen directions, three rings
    let mut side = [0f32; 16];
    for (k, v) in side.iter_mut().enumerate() {
        let a = k as f32 * std::f32::consts::TAU / 16.0;
        *v = [1.5, 1.85, 2.2].iter().map(|q| at(cx + a.cos() * r * q, cy + a.sin() * r * q)).sum::<f32>() / 3.0
    }
    let mean = side.iter().sum::<f32>() / 16.0;
    // (a slope is even: what is left of it on the other side is taken out)
    let flat: Vec<f32> = (0..8).map(|k| (side[k] + side[k + 8]) * 0.5).collect();
    let rough = (flat.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / 8.0).sqrt();
    let slope = (0..8).map(|k| (side[k] - side[k + 8]).abs() * 0.5).fold(0.0, f32::max);
    let least = side.iter().copied().fold(f32::MAX, f32::min);
    let dark = mean - inner;
    Some((if least - inner > dark * 0.35 { dark } else { 0.0 }, (rough * 1.5 + slope * 0.15).max(0.0022)))
}
/// Dust is a faint, soft shadow with nothing beside it: how dark the darkest place further around is against it, and how steep its own edge is. A leaf or a bird is
/// dark and sharp, a twig goes on.
fn lonely(y: &[f32], (w, h): (i32, i32), (cx, cy): (f32, f32), r: f32, dark: f32) -> bool {
    let at = |x: f32, v: f32| y[(v.clamp(0.0, h as f32 - 1.0) as usize) * w as usize + x.clamp(0.0, w as f32 - 1.0) as usize];
    let go = |k: usize, q: f32| { let a = k as f32 * std::f32::consts::TAU / 24.0; at(cx + a.cos() * r * q, cy + a.sin() * r * q) };
    let around: Vec<f32> = [2.6, 3.4, 4.4, 5.5].iter().flat_map(|q| (0..24).map(move |k| (k, *q))).map(|(k, q)| go(k, q)).collect();
    let mean = around.iter().sum::<f32>() / around.len() as f32;
    let least = around.iter().copied().fold(f32::MAX, f32::min);
    // light that falls off across it is even; something that stands there is not
    mean - least < dark * 0.9 + 0.03 && dark < 0.22 * mean.max(0.2)
}
/// How far the shadow of a spot goes: to where it is as bright as it is further away.
fn reach(y: &[f32], (w, h): (i32, i32), (cx, cy): (f32, f32), r: f32, dark: f32) -> f32 {
    let ring = |q: f32| {
        let v = (0..24).map(|k| k as f32 * std::f32::consts::TAU / 24.0).map(|a| ((cx + a.cos() * r * q).clamp(0.0, w as f32 - 1.0), (cy + a.sin() * r * q).clamp(0.0, h as f32 - 1.0)));
        v.map(|(x, v)| y[v as usize * w as usize + x as usize]).sum::<f32>() / 24.0
    };
    let out = (ring(3.4) + ring(3.8)) * 0.5;
    (2..14).map(|k| k as f32 * 0.25).find(|q| out - ring(*q) < dark * 0.06 + 0.001).unwrap_or(3.0).max(1.0) * r * 1.15
}
/// Radii that are looked for, in heights of the photo.
const SIZES: [f32; 5] = [0.0018, 0.0028, 0.0043, 0.0066, 0.01];
/// Small round places darker than what is evenly bright around them: dust on a sensor is seen in the sky and on walls. `sensitivity` 0 to 1.
pub fn dust(p: &Picture, sensitivity: f32) -> Vec<Dust> {
    let y = luma(p);
    let (w, h) = (p.w as i32, p.h as i32);
    let (least, sure) = (0.034 - 0.026 * sensitivity.clamp(0.0, 1.0), 9.0 - 5.0 * sensitivity.clamp(0.0, 1.0));
    let mut all: Vec<(f32, Dust)> = SIZES
        .par_iter()
        .flat_map(|s| {
            let r = (s * p.h as f32).max(1.6);
            let step = (r * 0.5).max(1.0);
            let rows = (p.h as f32 / step) as usize;
            let y = &y;
            (0..rows).into_par_iter().flat_map_iter(move |j| {
                (0..(p.w as f32 / step) as usize).filter_map(move |i| {
                    let (cx, cy) = ((i as f32 + 0.5) * step, (j as f32 + 0.5) * step);
                    let (d, noise) = look(y, (w, h), (cx, cy), r)?;
                    (d > least && d / noise > sure && lonely(y, (w, h), (cx, cy), r, d)).then(|| (d * (d / noise).min(20.0), Dust { at: [cx / p.w as f32, cy / p.h as f32], radius: reach(y, (w, h), (cx, cy), r, d) / p.h as f32, size: r / p.h as f32, dark: d, sure: d / noise }))
                })
            })
        })
        .collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let aspect = p.w as f32 / p.h as f32;
    let mut out: Vec<Dust> = vec![];
    for (_, d) in all {
        if !out.iter().any(|o| ((o.at[0] - d.at[0]) * aspect).hypot(o.at[1] - d.at[1]) < (o.radius + d.radius) * 1.1) {
            out.push(d)
        }
    }
    out
}
/// Whether the same dust is seen at a place of another photo. None: what is there is not even enough to say.
pub fn same_dust(p: &Picture, d: &Dust) -> Option<bool> {
    let y = luma_part(p, d);
    let (w, h) = (y.1 as i32, y.2 as i32);
    let r = (d.size * p.h as f32).max(1.6);
    let (dark, noise) = look(&y.0, (w, h), (y.1 as f32 * 0.5, y.2 as f32 * 0.5), r)?;
    if noise > 0.02 { None } else { Some(dark > (d.dark * 0.35).min(0.012) && dark / noise > 2.5) }
}
fn luma_part(p: &Picture, d: &Dust) -> (Vec<f32>, usize, usize) {
    let r = (d.radius * p.h as f32 * 3.0).ceil().max(8.0) as i64;
    let (cx, cy, n) = ((d.at[0] * p.w as f32) as i64, (d.at[1] * p.h as f32) as i64, (2 * r + 1) as usize);
    let v = (0..n * n)
        .map(|i| {
            let (x, y) = (cx - r + (i % n) as i64, cy - r + (i / n) as i64);
            let q = (y.clamp(0, p.h as i64 - 1) as usize * p.w as usize + x.clamp(0, p.w as i64 - 1) as usize) * 4;
            (p.bgra[q] as f32 * 0.0722 + p.bgra[q + 1] as f32 * 0.7152 + p.bgra[q + 2] as f32 * 0.2126) / 255.0
        })
        .collect();
    (v, n, n)
}
/// Eyes whose pupils are red from a flash: place and size of each.
pub fn red_eyes(p: &Picture) -> Result<Vec<([f32; 2], f32)>> {
    let mut out = vec![];
    for f in lm::look(p)? {
        for (eye, pupil) in [(&lm::LEFT_EYE, &lm::LEFT_PUPIL), (&lm::RIGHT_EYE, &lm::RIGHT_PUPIL)] {
            let v = &f[eye.0..eye.0 + eye.1];
            let wide = v.iter().map(|q| q[0]).fold(0.0, f32::max) - v.iter().map(|q| q[0]).fold(1.0, f32::min);
            let r = (wide * p.w as f32 * 0.32).max(2.0);
            let c = [f[pupil.0][0] * p.w as f32, f[pupil.0][1] * p.h as f32];
            let (mut red, mut n) = (0, 0);
            for j in -(r as i32)..=r as i32 {
                for i in -(r as i32)..=r as i32 {
                    let (x, y) = (c[0] as i32 + i, c[1] as i32 + j);
                    if (i as f32).hypot(j as f32) > r || x < 0 || y < 0 || x >= p.w as i32 || y >= p.h as i32 {
                        continue;
                    }
                    let q = ((y as u32 * p.w + x as u32) * 4) as usize;
                    let (b, g, v) = (p.bgra[q] as f32, p.bgra[q + 1] as f32, p.bgra[q + 2] as f32);
                    n += 1;
                    red += (v > 70.0 && v > 1.6 * b.max(g)) as i32
                }
            }
            if n > 0 && red as f32 / n as f32 > 0.12 {
                out.push(([c[0] / p.w as f32, c[1] / p.h as f32], r * 1.25 / p.h as f32))
            }
        }
    }
    Ok(out)
}
/// Places of a mask that hang together, the largest first.
fn islands(m: &Mask) -> Vec<Mask> {
    let (w, h) = (m.w as usize, m.h as usize);
    let mut seen = vec![false; w * h];
    let mut out = vec![];
    for i in 0..w * h {
        if seen[i] || m.v[i] < 128 {
            continue;
        }
        let (mut one, mut todo) = (Mask::empty(m.w, m.h), vec![i]);
        seen[i] = true;
        while let Some(k) = todo.pop() {
            one.v[k] = m.v[k];
            let (x, y) = (k % w, k / w);
            for (ok, q) in [(x > 0, k.wrapping_sub(1)), (x + 1 < w, k + 1), (y > 0, k.wrapping_sub(w)), (y + 1 < h, k + w)] {
                if ok && !seen[q] && m.v[q] >= 64 {
                    seen[q] = true;
                    todo.push(q)
                }
            }
        }
        out.push(one)
    }
    out.sort_by(|a, b| b.area().total_cmp(&a.area()));
    out
}
/// People behind those whom a photo is of: who is much smaller than the largest. Each with what covers them.
pub fn people_behind(p: &Picture) -> Result<Vec<Mask>> {
    let each: Vec<Mask> = apple::instance_masks(p, Instances::Person)?.iter().map(|m| Mask::of(m, p.w, p.h)).filter(|m| m.area() > 2e-5).collect();
    let mut all = Mask::of(&PersonSegmenter::new(Level::Accurate).next(p)?, p.w, p.h);
    let most = each.iter().map(|m| m.area()).fold(0.0, f32::max);
    // (an area: somebody three times as far away has a ninth of it)
    let (main, small): (Vec<Mask>, Vec<Mask>) = each.into_iter().partition(|m| m.area() > most * 0.3);
    for m in main.iter().chain(&small) {
        all.v.iter_mut().zip(&m.v).for_each(|(a, b)| *a = a.saturating_sub(if *b > 20 { 255 } else { 0 }))
    }
    let seen = seen_people(p)?;
    let rest = islands(&all).into_iter().take(12).filter(|m| (4e-5..most * 0.3).contains(&m.area())).filter(|m| seen.iter().any(|b| crate::mask::covers(m, b) > 0.2));
    Ok(small.into_iter().chain(rest).collect())
}
