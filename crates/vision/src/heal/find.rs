//! What is to be repaired, found: dust of the sensor, red eyes, people behind those that a photo is of.
use crate::frames::Picture;
use crate::landmarks as lm;
use crate::mask::Mask;
use crate::mask::figure::Figure;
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
/// How red a pixel is: its red light over the stronger of the two others. Skin and brown eyes are below 2.2, a pupil that a flash lit from behind is above.
fn redness(p: &Picture, x: i32, y: i32) -> f32 {
    let q = ((y.clamp(0, p.h as i32 - 1) as u32 * p.w + x.clamp(0, p.w as i32 - 1) as u32) * 4) as usize;
    let l = |v: u8| ((v as f32 / 255.0 + 0.055) / 1.055).powf(2.4);
    let [b, g, r] = [0, 1, 2].map(|k| l(p.bgra[q + k]));
    if r < 0.02 { 0.0 } else { r / b.max(g).max(0.004) }
}
const RED: f32 = 2.5;
/// A spot is soft to within: so much larger it is whole up to the rim of the pupil. (What is not red beside it stays as it is.)
const RIM: f32 = 1.45;
/// Something red and round.
struct Round {
    at: [f32; 2],
    r: f32,
    /// How much of the circle around it is red, and how red that is.
    full: f32,
    red: f32,
}
/// What is red and round in a part of a picture (pixels: middle, half its side). `k`: pixels that are one place.
fn rounds(p: &Picture, c: [f32; 2], half: f32, k: f32, least: f32) -> Vec<Round> {
    let n = (2.0 * half / k).ceil().clamp(3.0, 4096.0) as i32;
    let at = |i: i32| [c[0] - half + ((i % n) as f32 + 0.5) * k, c[1] - half + ((i / n) as f32 + 0.5) * k];
    let red: Vec<f32> = (0..n * n)
        .into_par_iter()
        .map(|i| {
            let q = at(i);
            if q[0] < 0.0 || q[1] < 0.0 || q[0] >= p.w as f32 || q[1] >= p.h as f32 { 0.0 } else { redness(p, q[0] as i32, q[1] as i32) }
        })
        .collect();
    let mut seen = vec![false; red.len()];
    let mut out = vec![];
    for i in 0..n * n {
        if seen[i as usize] || red[i as usize] < least {
            continue;
        }
        let (mut todo, mut all) = (vec![i], vec![]);
        seen[i as usize] = true;
        while let Some(j) = todo.pop() {
            all.push(j);
            for (a, b) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (x, y) = (j % n + a, j / n + b);
                let q = y * n + x;
                if x >= 0 && y >= 0 && x < n && y < n && !seen[q as usize] && red[q as usize] >= least {
                    seen[q as usize] = true;
                    todo.push(q)
                }
            }
        }
        let m = all.len() as f32;
        let mean = [0, 1].map(|d| all.iter().map(|j| at(*j)[d]).sum::<f32>() / m);
        // (the light of the flash in it is a hole: it counts as far as it goes)
        let mut far: Vec<f32> = all.iter().map(|j| { let q = at(*j); (q[0] - mean[0]).hypot(q[1] - mean[1]) }).collect();
        far.sort_by(f32::total_cmp);
        let r = far[((far.len() - 1) as f32 * 0.96) as usize] + k * 0.5;
        out.push(Round { at: mean, r, full: m * k * k / (std::f32::consts::PI * r * r), red: all.iter().map(|j| red[*j as usize].min(12.0)).sum::<f32>() / m })
    }
    out
}
/// The red pupil near a place: its middle and its size, as shares of the photo and in heights of it. `most`: how large it can be, and how far from there (heights).
pub fn pupil(p: &Picture, at: [f32; 2], most: f32) -> Option<([f32; 2], f32)> {
    let h = p.h as f32;
    let (c, half) = ([at[0] * p.w as f32, at[1] * h], (most * h * 2.0).max(4.0));
    let k = (half / 120.0).max(1.0);
    let best = rounds(p, c, half, k, RED).into_iter().filter_map(|b| {
        let d = (b.at[0] - c[0]).hypot(b.at[1] - c[1]);
        (b.r >= 0.9 && b.r <= most * h && d <= most * h && b.full > 0.3).then(|| (b.red.sqrt() * b.full.sqrt() * b.r / (1.0 + (d / (most * h)).powi(2) * 4.0), b))
    });
    let b = best.max_by(|a, b| a.0.total_cmp(&b.0))?.1;
    Some(([b.at[0] / p.w as f32, b.at[1] / h], (b.r * RIM + 1.0) / h))
}
/// Eyes whose pupils are red from a flash: place and size of each.
pub fn red_eyes(p: &Picture) -> Result<Vec<([f32; 2], f32)>> {
    let mut out = vec![];
    let faces = lm::look(p)?;
    for f in &faces {
        for eye in [&lm::LEFT_EYE, &lm::RIGHT_EYE] {
            let v = &f[eye.0..eye.0 + eye.1];
            let e = |k: usize, m: fn(f32, f32) -> f32| v.iter().map(|q| q[k]).fold(v[0][k], m);
            let (l, r, t, b) = (e(0, f32::min), e(0, f32::max), e(1, f32::min), e(1, f32::max));
            let wide = (r - l) * p.w as f32 / p.h as f32;
            out.extend(pupil(p, [(l + r) * 0.5, (t + b) * 0.5], wide * 0.36))
        }
    }
    if faces.is_empty() {
        out = close(p)
    }
    Ok(out)
}
/// Two eyes that fill a photo, where no face is to be seen: as large as one another, level, and of a red that nothing else of a face has.
fn close(p: &Picture) -> Vec<([f32; 2], f32)> {
    let (w, h) = (p.w as f32, p.h as f32);
    let k = (w.max(h) / 900.0).max(1.0);
    let v: Vec<Round> = rounds(p, [w * 0.5, h * 0.5], w.max(h) * 0.5, k, 4.5).into_iter().filter(|b| b.r > 0.012 * h && b.r < 0.15 * h && b.full > 0.6).collect();
    // what is around it is no longer red
    let alone = |b: &Round| (0..16).map(|i| i as f32 * std::f32::consts::TAU / 16.0).filter(|a| redness(p, (b.at[0] + a.cos() * b.r * 1.6) as i32, (b.at[1] + a.sin() * b.r * 1.6) as i32) > RED).count() < 4;
    let v: Vec<Round> = v.into_iter().filter(alone).collect();
    let mut best: Option<(f32, usize, usize)> = None;
    for i in 0..v.len() {
        for j in i + 1..v.len() {
            let (a, b) = (&v[i], &v[j]);
            let (d, r) = ([(a.at[0] - b.at[0]).abs(), (a.at[1] - b.at[1]).abs()], (a.r + b.r) * 0.5);
            let unlike = (a.r / b.r).ln().abs();
            if unlike < 0.4 && d[1] < d[0] * 0.35 && d[0] > r * 4.0 && d[0] < r * 30.0 && best.is_none_or(|x| unlike < x.0) {
                best = Some((unlike, i, j))
            }
        }
    }
    best.map_or(vec![], |(_, i, j)| [i, j].map(|i| ([v[i].at[0] / w, v[i].at[1] / h], (v[i].r * RIM + 1.0) / h)).to_vec())
}
/// People in the background of a photo, and those whom it is of.
pub struct Behind {
    pub away: Vec<Mask>,
    /// They stay as they are, to the last hair; and how they stand, so that a hand stays too.
    pub stay: Mask,
    pub stand: Vec<Figure>,
    /// Everybody: nothing is copied from there.
    pub all: Mask,
}
/// People behind those whom a photo is of: who stands much further away than the nearest, and is smaller.
pub fn people_behind(p: &Picture) -> Result<Behind> {
    let each = crate::mask::figure::each(p)?;
    let (near, large) = each.iter().fold((0f32, 0f32), |a, (f, m)| (a.0.max(f.unit), a.1.max(m.area())));
    let (mut o, mut stay) = (Behind { away: vec![], stay: Mask::empty(p.w, p.h), stand: vec![], all: Mask::empty(p.w, p.h) }, 0);
    let add = |a: &mut Mask, m: &Mask| a.v.iter_mut().zip(&m.v).for_each(|(a, b)| *a = (*a).max(*b));
    for (f, m) in each {
        add(&mut o.all, &m);
        // (twice as far away somebody is half as tall, and has a quarter of the place)
        // (what is not clearly further away stays: a member of the group is worse gone than a stranger left)
        if f.unit < near * 0.52 && m.area() < large * 0.35 {
            o.away.push(m)
        } else {
            add(&mut o.stay, &m);
            o.stand.push(f);
            stay += 1
        }
    }
    Ok(if stay == 0 { Behind { away: vec![], ..o } } else { o })
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Skin, and eyes in it: places and radii of their pupils; a brown iris around each.
    fn eyes(w: u32, h: u32, v: &[([f32; 2], f32)], red: [f32; 3]) -> Picture {
        let rgb: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                let (x, y) = ((i % w) as f32, (i / w) as f32);
                let near = v.iter().map(|(c, r)| ((x - c[0]).hypot(y - c[1]) / r, (x - c[0] - r * 0.3).hypot(y - c[1] + r * 0.3) / r)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((9.0, 9.0));
                let c = if near.1 < 0.2 { [250.0; 3] } else if near.0 < 1.0 { red } else if near.0 < 2.1 { [96.0, 68.0, 52.0] } else if near.0 < 3.4 { [214.0, 205.0, 200.0] } else { [204.0, 152.0, 124.0] };
                c.map(|v| v as u8)
            })
            .collect();
        Picture::from_rgb(w, h, &rgb)
    }
    /// A press beside a red pupil takes the pupil, as large as it is and not the brown of the eye; where none is, nothing.
    #[test]
    fn a_pupil_is_found_as_large_as_it_is() {
        let p = eyes(600, 400, &[([210.0, 180.0], 11.0)], [190.0, 36.0, 30.0]);
        let (q, r) = pupil(&p, [222.0 / 600.0, 188.0 / 400.0], 0.06).expect("a red pupil");
        assert!((q[0] * 600.0 - 210.0).abs() < 2.0 && (q[1] * 400.0 - 180.0).abs() < 2.0 && (11.0..18.5).contains(&(r * 400.0)), "{q:?} {}", r * 400.0);
        assert!(pupil(&p, [0.8, 0.8], 0.06).is_none(), "skin is none");
        assert!(pupil(&eyes(600, 400, &[([210.0, 180.0], 11.0)], [70.0, 46.0, 36.0]), [0.35, 0.45], 0.06).is_none(), "a brown eye is none")
    }
    /// Two eyes that fill a photo are found without a face; two red things that are no pair are not.
    #[test]
    fn eyes_that_fill_a_photo_are_found() {
        let two = |a: f32, b: f32, y: f32| eyes(900, 500, &[([230.0, 250.0], a), ([660.0, y], b)], [230.0, 12.0, 20.0]);
        assert_eq!(close(&two(32.0, 34.0, 256.0)).len(), 2);
        assert_eq!(close(&two(32.0, 12.0, 256.0)).len(), 0, "of two sizes");
        assert_eq!(close(&two(20.0, 20.0, 470.0)).len(), 0, "not level")
    }
}
