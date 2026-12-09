//! The edge of the sky is as sharp as the edge in the photo. Along it, how much changes from one pixel to the next is held against how much the sky and the land differ: where
//! that is little, in fog, in haze, far away, the mask goes over as softly as the photo does, and a hill that is hardly there has as much of the sky as there is of its light in it.
//! Where the photo is sharp nothing changes.
use super::photo::{beside, even, light, near, pieces, ramp};
use crate::frames::Picture;
use crate::mask::Mask;
use rayon::prelude::*;

/// Places along the longer side of the picture that is looked at.
const ACROSS: usize = 768;
/// How far the sky goes over into the land: up into it and down, as shares of the longer side.
const UP: f32 = 0.012;
const DOWN: f32 = 0.022;
/// Where the land looks like the sky it goes so much farther.
const FARTHER: f32 = 0.7;
/// The share of what differs between sky and land that changes at the edge itself: so little and it is none, so much and it is one.
const EDGE: (f32, f32) = (0.3, 0.6);
/// And however much they differ: what changes by so much (code values, in a light sky) is an edge.
const PLAIN: (f32, f32) = (0.10, 0.20);
/// As much as that may be noise.
const GRAIN: f32 = 0.04;
/// The sky lies above the land: so steep an edge may be (1: it lies level).
const OVER: (f32, f32) = (0.35, 0.65);

fn gray(c: &[f32]) -> f32 {
    c[0] * 0.3 + c[1] * 0.5 + c[2] * 0.2
}
/// A smaller picture: the mean of the code values, of the square of how light they are, and of the mask; and how much changes at most within four pixels.
fn cells(p: &Picture, m: &Mask, k: usize, w: usize, h: usize) -> Vec<[f32; 6]> {
    let (pw, ph) = (p.w as usize, p.h as usize);
    let code = |x: usize, y: usize| { let q = (y.min(ph - 1) * pw + x.min(pw - 1)) * 4; (p.bgra[q + 2] as u32 * 3 + p.bgra[q + 1] as u32 * 5 + p.bgra[q] as u32 * 2) as f32 / 2550.0 };
    // (the mean of four side by side: there is noise in single ones)
    let across = |x: usize, y: usize| (0..4).map(|d| code(x + d, y)).sum::<f32>() / 4.0;
    let along = |x: usize, y: usize| (0..4).map(|d| code(x, y + d)).sum::<f32>() / 4.0;
    (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (x0, y0) = (i % w * k, i / w * k);
            let mut s = [0f32; 6];
            for y in y0..y0 + k {
                for x in x0..x0 + k {
                    let q = (y * pw + x) * 4;
                    let c = [p.bgra[q + 2], p.bgra[q + 1], p.bgra[q]].map(|v| v as f32 / 255.0);
                    (0..3).for_each(|j| s[j] += c[j]);
                    s[3] += gray(&c).powi(2);
                    s[4] += m.v[y * pw + x] as f32 / 255.0
                }
            }
            let mut s = s.map(|v| v / (k * k) as f32);
            for d in 0..k { s[5] = s[5].max((across(x0, y0 + d) - across(x0, y0 + d + 4)).abs()).max((along(x0 + d, y0) - along(x0 + d + 4, y0)).abs()) }
            s
        })
        .collect()
}
/// A hill is so much darker than the sky above it (code values, in a light sky), not surely sky, so rough at most, and so much of that begins at its ridge.
const DARKER: f32 = 0.08;
const SURE: f32 = 0.72;
const ROUGH: f32 = 0.03;
const SHARP: f32 = 0.65;
/// Takes out hills that stand plainly before the sky and were taken for some of it. `said`: how surely a place (shares of the photo) was said to be sky.
pub fn hills(p: &Picture, m: &mut Mask, said: &dyn Fn(f32, f32) -> f32) {
    let (pw, ph) = (p.w as usize, p.h as usize);
    let k = pw.max(ph).div_ceil(ACROSS).max(1);
    let (w, h) = (pw / k, ph / k);
    if w < 40 || h < 40 {
        return;
    }
    let n = w * h;
    let cells = cells(p, m, k, w, h);
    let mut sky = vec![false; n];
    pieces(w, h, |i| cells[i][4] > 0.5).into_iter().filter(|v| v.len() * 500 > n).flatten().for_each(|i| sky[i] = true);
    let mut far: Vec<f32> = (0..n).map(|i| if sky[i] { 1e6 } else { 0.0 }).collect();
    near(&mut far, w, h, |_| 1.0);
    // the sky above: a part of it, and some way up
    let by = (0.07 * h as f32) as usize;
    let over = even(&(0..n).map(|i| if sky[i] && far[i] > 3.0 { [gray(&cells[i]), 1.0] } else { [0.0; 2] }).collect::<Vec<_>>(), w, h, by);
    let dark: Vec<f32> = (0..n).map(|i| { let j = if i / w > by { i - by * w } else { i % w }; if !sky[i] || over[j][1] < 0.05 { return 0.0 } let r = over[j][0] / over[j][1]; (r - gray(&cells[i])) / (0.15 + 0.85 * r) }).collect();
    let mut at = vec![0u32; n];
    for (q, v) in pieces(w, h, |i| dark[i] > 0.05 && far[i] < 0.14 * h as f32).into_iter().enumerate() {
        v.iter().for_each(|i| at[*i] = q as u32 + 1);
        if v.len() * 1500 < n || !v.iter().any(|i| far[*i] <= 1.0) {
            continue;
        }
        let mean = |f: &dyn Fn(usize) -> f32| v.iter().map(|i| f(*i)).sum::<f32>() / v.len() as f32;
        // how sharp it is against the sky above it
        let (mut step, mut many, mut foot) = (0.0, 0.0, 0.0);
        for i in &v {
            if i / w < 3 || i / w + 3 >= h { continue }
            if sky[i - w] && at[i - w] != q as u32 + 1 && (1..3).all(|d| sky[i + d * w]) {
                step += (gray(&cells[i - 2 * w]) - gray(&cells[i + 2 * w])) / dark[i + 2 * w].max(0.05);
                many += 1.0
            }
            if !sky[i + w] { foot += 1.0 }
        }
        let rough = mean(&|i| (cells[i][3] - gray(&cells[i]).powi(2)).max(0.0).sqrt());
        let (dark_of, sure) = (mean(&|i| dark[i]), mean(&|i| said((i % w) as f32 / w as f32, (i / w) as f32 / h as f32)));
        // (a cloud is surely sky, or goes over into it, or ends somewhere; leaves are rougher)
        if sure > SURE || dark_of < DARKER || rough > ROUGH || many < 20.0 || step < SHARP * many || foot * 2.0 < many {
            continue;
        }
        let of = |i: usize| at[i] == q as u32 + 1;
        let mut to: Vec<f32> = (0..n).map(|i| if of(i) { 0.0 } else { 1e6 }).collect();
        near(&mut to, w, h, |_| 1.0);
        let mut within: Vec<f32> = (0..n).map(|i| if of(i) || !sky[i] { 1e6 } else { 0.0 }).collect();
        near(&mut within, w, h, |_| 1.0);
        let (x0, y0, x1, y1) = v.iter().fold((w, h, 0, 0), |a, i| (a.0.min(i % w), a.1.min(i / w), a.2.max(i % w), a.3.max(i / w)));
        for y in y0.saturating_sub(4) * k..((y1 + 5) * k).min(ph) {
            for x in x0.saturating_sub(4) * k..((x1 + 5) * k).min(pw) {
                let i = (y / k).min(h - 1) * w + (x / k).min(w - 1);
                if to[i] > 3.0 {
                    continue;
                }
                let c = (y * pw + x) * 4;
                let g = gray(&[p.bgra[c + 2], p.bgra[c + 1], p.bgra[c]].map(|v| v as f32 / 255.0));
                let r = { let j = if i / w > by { i - by * w } else { i % w }; over[j][0] / over[j][1].max(1e-3) };
                let keep = if within[i] > 3.0 && within[i] < 1e5 { 0.0 } else { ramp(0.75, 0.35, (r - g) / (0.15 + 0.85 * r) / dark_of) };
                let keep = keep / (g / r.max(1e-3)).powf(2.2).clamp(keep.max(1e-3), 1.0);
                let o = &mut m.v[y * pw + x];
                *o = (*o as f32 * keep) as u8
            }
        }
    }
}
/// Makes the edge of the sky as soft as it is in the photo.
pub fn soften(p: &Picture, m: &mut Mask) {
    let (pw, ph) = (p.w as usize, p.h as usize);
    let k = pw.max(ph).div_ceil(ACROSS).max(1);
    let (w, h) = (pw / k, ph / k);
    if w < 40 || h < 40 {
        return;
    }
    let n = w * h;
    let lin = light();
    let cells = cells(p, m, k, w, h);
    // ---- the sky as it hangs together; gaps between leaves and specks in it are neither sky nor land
    let mut sky = vec![false; n];
    pieces(w, h, |i| cells[i][4] > 0.5).into_iter().filter(|v| v.len() * 500 > n).flatten().for_each(|i| sky[i] = true);
    let mut land = vec![false; n];
    pieces(w, h, |i| !sky[i]).into_iter().filter(|v| v.len() * 1000 > n).flatten().for_each(|i| land[i] = true);
    let edge: Vec<usize> = (0..n).filter(|i| { let mut e = false; beside(*i, w, h, |j| e |= sky[j] != sky[*i]); e }).collect();
    if edge.is_empty() {
        return;
    }
    let away = |of: &dyn Fn(usize) -> bool| { let mut d: Vec<f32> = (0..n).map(|i| if of(i) { 0.0 } else { 1e6 }).collect(); near(&mut d, w, h, |_| 1.0); d };
    let (to_sky, to_rest) = (away(&|i| sky[i]), away(&|i| !sky[i]));
    // (below it and above it, from the edge itself)
    let below: Vec<f32> = (0..n).map(|i| if sky[i] { 0.5 - to_rest[i] } else { to_sky[i] - 0.5 }).collect();
    let long = w.max(h) as f32;
    let (up, down) = (UP * long, DOWN * long);
    // ---- the light of the sky beside the edge and of the land that is not in the haze any more
    let of_light = |c: &[f32]| [0, 1, 2].map(|j| lin[(c[j] * 255.0 + 0.5) as usize & 255]);
    let spread = |of: &dyn Fn(usize) -> f32| -> Vec<[f32; 3]> {
        let own: Vec<[f32; 4]> = (0..n).map(|i| { let q = of(i); if q <= 0.0 { return [0.0; 4] } let c = of_light(&cells[i]); [c[0] * q, c[1] * q, c[2] * q, q] }).collect();
        let mut all = vec![[0f32; 4]; n];
        for (r, q) in [(down * 1.5, 1.0), (down * 4.0, 0.02), (long * 0.5, 1e-4)] {
            all.iter_mut().zip(even(&own, w, h, r as usize)).for_each(|(a, m)| (0..4).for_each(|j| a[j] += m[j] * q))
        }
        all.iter().map(|a| [0, 1, 2].map(|j| a[j] / a[3].max(1e-9))).collect()
    };
    let s = spread(&|i| if sky[i] { ramp(0.5, 2.5, -below[i]) * ramp(up * 2.5, up * 0.7, -below[i]) + 1e-4 } else { 0.0 });
    // (what is dark says more: haze only adds light)
    let f = spread(&|i| if land[i] { let c = of_light(&cells[i]); let b = (0..3).map(|j| c[j] / s[i][j].max(1e-3)).sum::<f32>() / 3.0; (ramp(down * 0.3, down, below[i]) + 1e-4) * (1.05 - b.min(1.0)).powi(2) } else { 0.0 });
    // ---- how much of an edge there is at the edge
    let most = |v: &[f32], by: usize| -> Vec<f32> { (0..n).into_par_iter().map(|i| { let mut m = v[i]; for d in [by, 2 * by] { if i >= d { m = m.max(v[i - d]) } if i + d < n { m = m.max(v[i + d]) } } m }).collect() };
    let step = most(&most(&cells.iter().map(|c| c[5]).collect::<Vec<_>>(), 1), w);
    // (what changes so much in the open sky is its noise)
    let noise = { let mut v: Vec<f32> = (0..n).filter(|i| sky[*i] && below[*i] < -4.0).map(|i| step[i]).collect(); let q = v.len() / 2; if v.is_empty() { 0.0 } else { *v.select_nth_unstable_by(q, f32::total_cmp).1 } };
    let code = |v: f32| if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    // (which way the sky lies: haze lies over the land, and beside a white tower there is none)
    let lies = even(&even(&sky.iter().map(|v| [*v as u8 as f32]).collect::<Vec<_>>(), w, h, 4), w, h, 4);
    let over = |i: usize| -> f32 {
        let (x, y) = (i % w, i / w);
        let at = |x: usize, y: usize| lies[y * w + x][0];
        let (across, up) = (at((x + 3).min(w - 1), y) - at(x.saturating_sub(3), y), at(x, y.saturating_sub(3)) - at(x, (y + 3).min(h - 1)));
        ramp(OVER.0, OVER.1, up / across.hypot(up).max(1e-4))
    };
    let mut soft = vec![[0f32; 2]; n];
    for &i in &edge {
        let all = (code(gray(&s[i])) - code(gray(&f[i]))).abs();
        let bright = 0.15 + 0.85 * code(gray(&s[i]));
        let here = step[i] - noise.min(GRAIN * bright).min(step[i]);
        soft[i] = [ramp(EDGE.1, EDGE.0, here / (all + 0.02)) * ramp(PLAIN.1, PLAIN.0, here / bright), 1.0]
    }
    // (what is left out in the sky and goes over into it all around is some of it)
    let mut whole = sky.clone();
    for v in pieces(w, h, |i| !sky[i] && !land[i]) {
        let (all, many) = v.iter().fold((0.0, 0.0), |a, i| (a.0 + soft[*i][0], a.1 + soft[*i][1]));
        if all > 0.5 * many { v.iter().for_each(|i| whole[*i] = true) }
    }
    for &i in &edge {
        let mut hole = whole[i] && !sky[i];
        beside(i, w, h, |j| hole |= whole[j] && !sky[j]);
        if !hole { soft[i][0] *= over(i) }
    }
    let mut haze = vec![[0f32; 2]; n];
    for (r, q) in [(8.0, 1.0), (down * 0.8, 0.1), (down * 1.5, 0.02)] {
        haze.iter_mut().zip(even(&even(&soft, w, h, r as usize), w, h, r as usize)).for_each(|(a, m)| (0..2).for_each(|j| a[j] += m[j] * q))
    }
    let haze: Vec<f32> = haze.iter().map(|a| a[0] / a[1].max(1e-9)).collect();
    if haze.iter().all(|v| *v <= 0.0) {
        return;
    }
    let (to_sky, to_rest) = (away(&|i| whole[i]), away(&|i| !whole[i]));
    let below: Vec<f32> = (0..n).map(|i| if whole[i] { 0.5 - to_rest[i] } else { to_sky[i] - 0.5 }).collect();
    // ---- how much of the light of a place is that of the sky
    let seen = even(&cells.iter().map(|c| of_light(c)).collect::<Vec<_>>(), w, h, 1);
    let share: Vec<f32> = (0..n)
        .into_par_iter()
        .map(|i| {
            if haze[i] <= 0.0 {
                return 0.0;
            }
            let d = [0, 1, 2].map(|j| s[i][j] - f[i][j]);
            let dd: f32 = d.iter().map(|v| v * v).sum();
            let eps = (0.03 * s[i].iter().sum::<f32>()).powi(2) / 3.0 + 1e-6;
            let a = (((0..3).map(|j| (seen[i][j] - f[i][j]) * d[j]).sum::<f32>() + eps * ramp(down, -up, below[i])) / (dd + eps) / 0.93).clamp(0.0, 1.0);
            (a * gray(&s[i]) / gray(&seen[i]).max(a * gray(&s[i])).max(1e-5)).min(1.0)
        })
        .collect();
    // (down into the land, and farther where that looks like the sky)
    let mut into: Vec<f32> = whole.iter().map(|v| if *v { 0.0 } else { 1e6 }).collect();
    let even_share = even(&share.iter().map(|v| [*v]).collect::<Vec<_>>(), w, h, 2);
    near(&mut into, w, h, |i| 1.0 - FARTHER * even_share[i][0]);
    let of: Vec<[f32; 2]> = (0..n).map(|i| [share[i].max(ramp(0.0, up, -below[i])).min(ramp(down, 0.0, into[i] - 0.5)) * haze[i], haze[i]]).collect();
    m.v.par_chunks_mut(pw).enumerate().for_each(|(y, row)| {
        let v = ((y as f32 + 0.5) / k as f32 - 0.5).clamp(0.0, h as f32 - 1.0);
        let (j, fy) = (v as usize, v.fract());
        let j1 = (j + 1).min(h - 1);
        for (x, o) in row.iter_mut().enumerate() {
            let u = ((x as f32 + 0.5) / k as f32 - 0.5).clamp(0.0, w as f32 - 1.0);
            let (i, fx) = (u as usize, u.fract());
            let i1 = (i + 1).min(w - 1);
            let at = |q: usize| (of[j * w + i][q] * (1.0 - fx) + of[j * w + i1][q] * fx) * (1.0 - fy) + (of[j1 * w + i][q] * (1.0 - fx) + of[j1 * w + i1][q] * fx) * fy;
            let haze = at(1);
            if haze > 0.0 {
                *o = (*o as f32 * (1.0 - haze) + at(0) * 255.0).round() as u8
            }
        }
    })
}
