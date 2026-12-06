//! Hills far away in the haze have nearly the colours of the sky and are told from it by their ridge: a line across the photo at which it gets darker from one pixel to the
//! next, and nothing below it down to what is none of the sky is as light as what is above it.
use crate::frames::Picture;
use crate::mask::Mask;
use rayon::prelude::*;

/// Pixels between two columns that are looked at.
const STEP: usize = 4;
/// How high such hills are at most, how long a ridge has to be (shares of the photo), and by how much it gets darker there.
const HIGH: f32 = 0.14;
const LONG: f32 = 0.02;
const DARKER: f32 = 0.025;

/// Takes them out of the sky of a photo.
pub fn out(p: &Picture, m: &mut Mask) {
    let (w, h) = (p.w as usize, p.h as usize);
    if (m.w, m.h) != (p.w, p.h) || w < 200 || h < 200 {
        return;
    }
    // how light a place is, of five pixels side by side: hills are bluer than what is above them
    let light = |x: usize, y: usize| -> f32 { (x.saturating_sub(2)..=(x + 2).min(w - 1)).map(|u| { let q = (y * w + u) * 4; (p.bgra[q + 1] as f32 + p.bgra[q + 2] as f32) / 510.0 }).sum::<f32>() / ((x + 2).min(w - 1) - x.saturating_sub(2) + 1) as f32 };
    // where the sky ends: from there on nothing is of it for a while
    let ends: Vec<usize> = (0..w / STEP)
        .map(|k| {
            let (mut end, mut away) = (0, 0);
            for y in 0..h {
                if m.v[y * w + k * STEP + STEP / 2] >= 128 { (end, away) = (y, 0) } else { away += 1 }
                if away > h / 60 + 3 {
                    break;
                }
            }
            end
        })
        .collect();
    let found: Vec<Option<f32>> = (0..w / STEP)
        .into_par_iter()
        .map(|k| {
            let (x, end) = (k * STEP + STEP / 2, ends[k]);
            let top = end.saturating_sub((h as f32 * HIGH) as usize).max(20);
            if end < top + 3 {
                return None;
            }
            let v: Vec<f32> = (top - 20..=end).map(|y| light(x, y)).collect();
            let mean = |a: usize, b: usize| v[a..=b].iter().sum::<f32>() / (b - a + 1) as f32;
            // the lightest of what lies below a place
            let mut most = vec![0f32; v.len() + 1];
            (0..v.len()).rev().for_each(|i| most[i] = most[i + 1].max(v[i]));
            let by = |i: usize| mean(i - 5, i - 2) - mean((i + 2).min(v.len() - 1), (i + 5).min(v.len() - 1));
            let ridge = |i: usize| {
                let (d, up) = (by(i), mean(i - 5, i - 2));
                d > DARKER && v[i - 2] - v[(i + 2).min(v.len() - 1)] > 0.5 * d && d >= by(i - 1) && d >= by(i + 1) && (mean(i - 16, i - 12) - up).abs() < 0.4 * d && most[(i + 4).min(v.len())] < up - 0.3 * d
            };
            // from below: hills lie behind hills; what is far above the last of them is a cloud
            let (mut at, mut last) = (None, v.len() - 1);
            for i in (20..v.len().saturating_sub(2)).rev() {
                if last - i > h / 30 + 4 {
                    break;
                }
                if ridge(i) { (at, last) = (Some((top - 20 + i) as f32), i) }
            }
            at
        })
        .collect();
    // those that go on from one column to the next, also past a mast
    let mut line: Vec<Option<f32>> = vec![None; found.len()];
    let least = ((w as f32 * LONG) as usize / STEP).max(8);
    let mut at = 0;
    while at < found.len() {
        let Some(mut y) = found[at] else { at += 1; continue };
        let (mut seen, mut last) = (vec![(at, y)], at);
        let mut k = at + 1;
        while k < found.len() && k - last <= 5 {
            if let Some(v) = found[k].filter(|v| (v - y).abs() <= 3.0 + 2.0 * (k - last) as f32) {
                seen.push((k, v));
                (y, last) = (v, k)
            }
            k += 1
        }
        if last - at >= least && seen.len() * 10 > (last - at) * 7 {
            for s in seen.windows(2) {
                for k in s[0].0..=s[1].0 {
                    let t = (k - s[0].0) as f32 / (s[1].0 - s[0].0) as f32;
                    line[k] = Some(s[0].1 + (s[1].1 - s[0].1) * t)
                }
            }
            at = last + 1
        } else {
            at += 1
        }
    }
    // on from its ends, as long as there is the edge, also where the haze below it is lighter
    let edge = |k: usize, y: f32| -> f32 { let (x, y) = (k * STEP + STEP / 2, y as usize); if y < 6 || y + 6 >= h { return 0.0 } (2..=5).map(|d| light(x, y - d) - light(x, y + d)).sum::<f32>() / 4.0 };
    for way in [1i64, -1] {
        let mut k = if way > 0 { 0 } else { line.len() as i64 - 1 };
        let mut on: Option<(f32, usize)> = None;
        while k >= 0 && k < line.len() as i64 {
            let i = k as usize;
            k += way;
            match (line[i], on) {
                (Some(y), _) => on = Some((y, 0)),
                (None, Some((y, lost))) => {
                    let best = (-4..=4).map(|d| (edge(i, y + d as f32) - 0.0005 * (d as f32).abs(), y + d as f32)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((0.0, y));
                    let found = best.0 > 0.4 * DARKER;
                    // (where the sky ends is the ridge of what is nearer)
                    let within = { let q = (best.1 as usize + 4).min(h - 1) * w + i * STEP + STEP / 2; m.v[q] >= 128 };
                    if !within || lost > 6 {
                        on = None;
                        continue;
                    }
                    let to = if found { best.1 } else { y };
                    line[i] = Some(to);
                    on = Some((to, if found { 0 } else { lost + 1 }))
                }
                _ => {}
            }
        }
    }
    // a ridge goes from one side of the photo, or from where something nearer hides it, to the other; the edge of a cloud ends somewhere
    let mut k = 0;
    while k < line.len() {
        if line[k].is_none() {
            k += 1;
            continue;
        }
        let to = (k..line.len()).find(|i| line[*i].is_none()).unwrap_or(line.len());
        let meets = |i: usize| i == 0 || i + 1 == line.len() || line[i].is_some_and(|y| ends[i] as f32 - y < 0.012 * h as f32);
        if !meets(k) || !meets(to - 1) {
            line[k..to].fill(None)
        }
        k = to
    }
    // the steepest place near by, for every column of the photo, and even from one to the next
    let at: Vec<Option<f32>> = (0..w)
        .into_par_iter()
        .map(|x| {
            let u = ((x as f32 - STEP as f32 * 0.5) / STEP as f32).max(0.0);
            let i = (u as usize).min(line.len().checked_sub(1)?);
            let a = line[i]?;
            let b = line.get(i + 1).copied().flatten().unwrap_or(a);
            let y = (a + (b - a) * u.fract() + 0.5) as i64;
            let g = |y: i64| light(x, y as usize - 1) - light(x, y as usize + 1);
            (y - 3..=y + 3).filter(|y| *y > 1 && *y < h as i64 - 2).max_by(|a, b| g(*a).total_cmp(&g(*b))).map(|y| y as f32)
        })
        .collect();
    for x in 0..w {
        if at[x].is_none() {
            continue;
        }
        let near: Vec<f32> = at[x.saturating_sub(4)..(x + 5).min(w)].iter().flatten().copied().collect();
        let y = near.iter().sum::<f32>() / near.len() as f32;
        for q in (y as usize).saturating_sub(1)..h {
            let v = &mut m.v[q * w + x];
            *v = (*v as f32 * (y - q as f32 + 0.5).clamp(0.0, 1.0)) as u8
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const W: u32 = 1200;
    const H: u32 = 800;
    /// A sky that gets lighter towards the horizon, hills in the haze, a wood; a cloud with a sharp lower edge above.
    fn view(hills: bool) -> (Picture, Mask) {
        let ridge = |x: f32| 360.0 + 12.0 * (x / 190.0).sin() + 5.0 * (x / 47.0).sin();
        let wood = |x: f32| 400.0 + 6.0 * (x / 30.0).sin();
        let rgb: Vec<u8> = (0..W * H)
            .flat_map(|i| {
                let (x, y) = ((i % W) as f32, (i / W) as f32);
                let mast = (x - 700.0).abs() < 1.0 && y > 320.0;
                let sky = [0.62 + 0.0005 * y, 0.74 + 0.0003 * y, 0.86];
                let c = if y > wood(x) { [0.10, 0.16, 0.08] } else if hills && (y > ridge(x) || mast) { [0.52, 0.66, 0.78] } else if (330.0..344.0).contains(&y) && x < 500.0 { [0.70, 0.78, 0.88] } else { sky };
                c.map(|v| (v * 255.0) as u8)
            })
            .collect();
        let v = (0..W * H).map(|i| if (i / W) as f32 > wood((i % W) as f32) { 0 } else { 255 }).collect();
        (Picture::from_rgb(W, H, &rgb), Mask { w: W, h: H, v })
    }
    #[test]
    fn hills_in_the_haze_are_no_sky() {
        let (p, mut m) = view(true);
        out(&p, &mut m);
        for x in (20..W - 20).step_by(37) {
            let ridge = 360.0 + 12.0 * (x as f32 / 190.0).sin() + 5.0 * (x as f32 / 47.0).sin();
            let at = |y: f32| m.v[(y as u32 * W + x) as usize];
            assert!(at(ridge - 5.0) == 255 && at(ridge + 5.0) == 0, "at {x}: {} {}", at(ridge - 5.0), at(ridge + 5.0));
        }
        // where there are none the sky stays, with its clouds
        let (p, was) = view(false);
        let mut m = was.clone();
        out(&p, &mut m);
        assert!(m.v == was.v)
    }
}
