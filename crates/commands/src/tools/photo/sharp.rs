//! Which photo of several of one thing is the sharpest, and why: looked at in the picture that its camera stored, at the eyes where a person looks into the camera; and in
//! which of them somebody has their eyes closed. It is said; nothing is decided and nothing is changed.
use super::*;
use pn_vision::frames::Picture;
use pn_vision::geom::Box2;
use pn_vision::{apple, faces};

/// Longest side of the picture that is looked at, and of the one in which faces are found.
const SIDE: u32 = 4096;
const SMALL: usize = 1400;
/// As much sharper than the middle one of them is seen.
const SEEN: f64 = 0.06;
/// Eyes that are less open than this are closed, when those of the same person are as open as this in a third of the other photos: somebody who looks down, laughs or
/// wears dark glasses is as they are.
const OPEN: f32 = 0.3;
const WIDE: f32 = 0.6;
/// Faces of a photo whose eyes are looked at, and the pixels that one is wide at the least.
const FACES: usize = 16;
const FACE: f32 = 110.0;

/// Light of a picture, 0..1.
struct Grey {
    w: usize,
    h: usize,
    v: Vec<f32>,
}
/// How much light differs from one pixel to the next, and between places that are further apart (the mean of its squares).
fn steps(g: &Grey, x0: usize, y0: usize, n: usize) -> [f64; 2] {
    let at = |x: usize, y: usize| g.v[y * g.w + x] as f64;
    let (mut near, mut far) = (0.0, 0.0);
    for y in (y0 + 2..y0 + n - 6).step_by(2) {
        for x in (x0 + 2..x0 + n - 6).step_by(2) {
            near += (at(x + 1, y) - at(x, y)).powi(2) + (at(x, y + 1) - at(x, y)).powi(2);
            // (the mean of three about places that are further apart)
            let m = |x: usize, y: usize| (at(x - 1, y) + at(x, y) + at(x + 1, y) + at(x, y - 1) + at(x, y + 1)) / 5.0;
            far += (m(x + 4, y) - m(x, y)).powi(2) + (m(x, y + 4) - m(x, y)).powi(2)
        }
    }
    let k = ((n - 8) / 2).pow(2) as f64;
    [near / k, far / k]
}
/// What in a place neither an edge nor a slope says, as the variance of noise: that of its middle pixel, for edges are few of them.
fn rough(g: &Grey, x0: usize, y0: usize, n: usize) -> f64 {
    let at = |x: usize, y: usize| g.v[y * g.w + x] as f64;
    let of = |x: usize, y: usize| (at(x - 1, y - 1) + at(x + 1, y - 1) + at(x - 1, y + 1) + at(x + 1, y + 1) - 2.0 * (at(x - 1, y) + at(x + 1, y) + at(x, y - 1) + at(x, y + 1)) + 4.0 * at(x, y)).abs();
    let mut r: Vec<f64> = (1..n - 1).step_by(2).flat_map(|y| (1..n - 1).map(move |x| (x, y))).map(|(x, y)| of(x0 + x, y0 + y)).collect();
    let m = r.len() / 2;
    // (the middle of what a bell of 1 gives is 0.6745, and the squares of these weights are 36 together)
    (*r.select_nth_unstable_by(m, f64::total_cmp).1 / 0.6745 / 6.0).powi(2)
}
/// What noise has of both, where a picture is smoothest.
fn noise(g: &Grey) -> [f64; 2] {
    const N: usize = 32;
    let (cols, rows) = (g.w / N, g.h / N);
    let mean = |x0: usize, y0: usize| (0..N * N / 4).map(|j| g.v[(y0 + j / (N / 2) * 2) * g.w + x0 + j % (N / 2) * 2]).sum::<f32>() / (N * N / 4) as f32;
    // (what is cut off has none)
    let of = |i: usize| {
        let (x, y) = (i % cols * N, i / cols * N);
        (0.04..0.96).contains(&mean(x, y)).then(|| {
            let [near, far] = steps(g, x, y, N);
            // (edges are no noise: where there is nothing smooth they are all that differs)
            let near = near.min(6.5 * rough(g, x, y, N));
            [near, far.min(near * 0.5)]
        })
    };
    let mut v: Vec<[f64; 2]> = (0..cols * rows).step_by((cols * rows / 600).max(1)).filter_map(of).collect();
    v.sort_by(|a, b| a[0].total_cmp(&b[0]));
    v.truncate(v.len().div_ceil(8));
    [0, 1].map(|k| v.iter().map(|s| s[k]).sum::<f64>() / v.len().max(1) as f64)
}
/// How much of its contrast a place has from one pixel to the next: what is blurred has little of it, however much light or contrast there is. Where there is nothing to
/// see, or no more than noise, there is nothing to say. (Noise differs from place to place: some more than it is elsewhere is taken off.)
fn fine(g: &Grey, noise: [f64; 2], x0: usize, y0: usize, n: usize) -> Option<f64> {
    let [near, far] = steps(g, x0, y0, n);
    let (near, left) = (near - 1.5 * noise[0], far - 1.5 * noise[1]);
    (left > 2e-4 && left > 2.0 * noise[1]).then(|| (near.max(0.0) / left).sqrt())
}
/// Sharpness of a picture or of a part of it, by its sharpest places. None: nothing in it has an edge.
fn sharpness(g: &Grey, noise: [f64; 2], part: Option<Box2>) -> Option<f64> {
    let b = part.unwrap_or(Box2::FULL);
    let (x0, y0) = ((b.x.max(0.0) * g.w as f32) as usize, (b.y.max(0.0) * g.h as f32) as usize);
    let (x1, y1) = (((b.r() * g.w as f32) as usize).min(g.w), ((b.b() * g.h as f32) as usize).min(g.h));
    let n = (x1.saturating_sub(x0).min(y1.saturating_sub(y0)) / 2).clamp(24, 64);
    let (cols, rows) = (x1.saturating_sub(x0) / n, y1.saturating_sub(y0) / n);
    let mut v: Vec<f64> = (0..cols * rows).filter_map(|i| fine(g, noise, x0 + i % cols * n, y0 + i / cols * n, n)).collect();
    v.sort_by(|a, b| b.total_cmp(a));
    // (one place is chance)
    let most = v.len().div_ceil(8).max(v.len().min(3));
    (!v.is_empty()).then(|| v[..most].iter().sum::<f64>() / most as f64)
}
#[derive(Clone, Debug, Default)]
struct Seen {
    whole: Option<f64>,
    /// At the eyes of the largest face.
    eyes: Option<f64>,
    /// Everybody whose eyes can be told: where their face is, and how far their eyes are open.
    faces: Vec<(Box2, f32)>,
}
/// How far the eyes of a face are open, looked at closely.
fn open(img: &pn_media::Image, b: &Box2) -> Option<f32> {
    let (w, h) = (img.w as f32, img.h as f32);
    if b.w * w < FACE {
        return None;
    }
    let side = (b.w * w).max(b.h * h) * 2.0;
    let (cx, cy) = (b.center()[0] * w, b.center()[1] * h);
    let k = (side / 480.0).max(1.0);
    let n = (side / k) as u32;
    let rgb: Vec<u8> = (0..n * n)
        .flat_map(|i| {
            let at = |v: f32, most: f32| v.clamp(0.0, most - 1.0) as usize;
            let (x, y) = (at(cx - side / 2.0 + ((i % n) as f32 + 0.5) * k, w), at(cy - side / 2.0 + ((i / n) as f32 + 0.5) * k, h));
            // (as much as a pixel of it is wide)
            let m = k.round().max(1.0) as usize;
            let mut s = [0f32; 3];
            for j in 0..m * m {
                let p = img.px[(y + j / m).min(img.h as usize - 1) * img.w as usize + (x + j % m).min(img.w as usize - 1)];
                (0..3).for_each(|c| s[c] += p[c].clamp(0.0, 1.0))
            }
            s.map(|v| (v / (m * m) as f32 * 255.0).round() as u8)
        })
        .collect();
    let pic = Picture::from_rgb(n, n, &rgb);
    let off = |f: &apple::Face| (f.bounds.center()[0] - 0.5).hypot(f.bounds.center()[1] - 0.5);
    let found = apple::faces(&pic, true, false).ok()?;
    let f = found.iter().min_by(|a, b| off(a).total_cmp(&off(b))).filter(|f| off(f) < 0.2)?;
    // (of a head that is turned away, or lies, nothing can be told)
    if f.yaw.abs() > 0.5 || f.roll.abs() > 0.6 {
        return None;
    }
    faces::eye_openness(&pic, f)
}
/// Two faces that may be one: the one as large as the other, and how far apart they are, in widths, when the camera went by `by` meanwhile.
fn apart(a: &Box2, b: &Box2, by: [f32; 2]) -> Option<f32> {
    let (p, q) = (a.center(), b.center());
    (0.6..1.7).contains(&(b.h / a.h)).then(|| ((q[0] - p[0] - by[0]) / a.w).hypot((q[1] - p[1] - by[1]) / a.h))
}
/// How far everything went from one photo to another: so that the most faces meet one.
fn went(a: &Seen, b: &Seen) -> [f32; 2] {
    let by = |p: &Box2, q: &Box2| [q.center()[0] - p.center()[0], q.center()[1] - p.center()[1]];
    let meet = |d: &[f32; 2]| a.faces.iter().filter(|f| b.faces.iter().any(|g| apart(&f.0, &g.0, *d).is_some_and(|x| x < 0.4))).count();
    let mut all = vec![[0.0; 2]];
    all.extend(a.faces.iter().flat_map(|f| b.faces.iter().map(move |g| by(&f.0, &g.0))));
    // (of several the one that is the least of a way)
    all.sort_by(|x, y| x[0].hypot(x[1]).total_cmp(&y[0].hypot(y[1])));
    all.into_iter().rev().max_by_key(meet).unwrap_or_default()
}
/// Of each photo how many have their eyes closed, and how many people there are.
fn closed(v: &[Seen]) -> Vec<(usize, usize)> {
    let there = |i: usize, j: usize, f: &(Box2, f32)| {
        let by = went(&v[i], &v[j]);
        let near = v[j].faces.iter().filter_map(|g| Some((apart(&f.0, &g.0, by)?, g.1))).min_by(|a, b| a.0.total_cmp(&b.0));
        near.filter(|x| x.0 < 0.7).map(|x| x.1)
    };
    let shut = |i: usize, f: &(Box2, f32)| {
        let others: Vec<f32> = (0..v.len()).filter(|j| *j != i).filter_map(|j| there(i, j, f)).collect();
        let wide = others.iter().filter(|o| **o >= WIDE).count();
        wide > 0 && wide * 3 >= others.len()
    };
    (0..v.len()).map(|i| (v[i].faces.iter().filter(|f| f.1 < OPEN && shut(i, f)).count(), v[i].faces.len())).collect()
}
fn look(m: &MediaItem) -> Result<Seen> {
    let img = pn_media::preview(std::path::Path::new(&m.path), SIDE)?;
    let (w, h) = (img.w as usize, img.h as usize);
    let g = Grey { w, h, v: img.px.iter().map(|p| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]).collect() };
    let k = w.max(h).div_ceil(SMALL).max(1);
    let (sw, sh) = (w / k, h / k);
    ensure!(sw > 32 && sh > 32, "'{}' has no picture", m.name);
    let rgb: Vec<u8> = (0..sw * sh).flat_map(|i| { let p = img.px[i / sw * k * w + i % sw * k]; [0, 1, 2].map(|c| (p[c].clamp(0.0, 1.0) * 255.0).round() as u8) }).collect();
    let pic = Picture::from_rgb(sw as u32, sh as u32, &rgb);
    let found = apple::faces(&pic, true, false).unwrap_or_default();
    let face = found.iter().max_by(|a, b| (a.bounds.w * a.bounds.h).total_cmp(&(b.bounds.w * b.bounds.h)));
    let eyes = face.map(|f| match f.landmarks.as_ref().map(|l| [&l.left_eye, &l.right_eye].into_iter().flatten().copied().collect::<Vec<[f32; 2]>>()).filter(|p| !p.is_empty()) {
        Some(p) => {
            let of = |i: usize| p.iter().fold((f32::MAX, f32::MIN), |r, q| (r.0.min(q[i]), r.1.max(q[i])));
            let ((x0, x1), (y0, y1)) = (of(0), of(1));
            let pad = (x1 - x0) * 0.2;
            Box2::new(x0 - pad, y0 - pad, x1 - x0 + 2.0 * pad, y1 - y0 + 2.0 * pad)
        }
        None => f.bounds,
    });
    let grain = noise(&g);
    let mut all: Vec<&apple::Face> = found.iter().collect();
    all.sort_by(|a, b| b.bounds.area().total_cmp(&a.bounds.area()));
    let faces = all.iter().take(FACES).filter_map(|f| Some((f.bounds, open(&img, &f.bounds)?))).collect();
    Ok(Seen { whole: sharpness(&g, grain, None), eyes: eyes.and_then(|b| sharpness(&g, grain, Some(b))), faces })
}
/// Which of them, how much sharper than the one in the middle, and whether the eyes were what was looked at. None: none is sharper than the others.
fn best(v: &[Seen]) -> Option<(usize, f64, bool)> {
    // what is compared is the same in all of them
    let eyes = v.len() > 1 && v.iter().all(|s| s.eyes.is_some());
    let of = |s: &Seen| if eyes { s.eyes } else { s.whole };
    // closed eyes are no choice where others are open: one of those in which the fewest are closed
    let closed = closed(v);
    let least = closed.iter().map(|c| c.0).min().unwrap_or(0);
    let of_those = || v.iter().enumerate().filter(|(i, _)| closed[*i].0 == least);
    let mut all: Vec<f64> = of_those().filter_map(|(_, s)| of(s)).collect();
    all.sort_by(f64::total_cmp);
    let middle = *all.get((all.len().max(1) - 1) / 2)?;
    let (i, s) = of_those().filter_map(|(i, s)| Some((i, of(s)?))).max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)))?;
    let by = s / middle.max(1e-9) - 1.0;
    (all.len() > 1 && by > SEEN).then_some((i, by, eyes))
}
pub(super) fn sharpest(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let list = photos(&p, a)?;
    // several that are named are compared with one another; one stands for its set, an album for each of its sets
    let together = a.get("ids").is_some() && list.len() > 1;
    let units: Vec<Vec<Photo>> = if together {
        vec![list]
    } else {
        let mut v: Vec<Vec<Photo>> = vec![];
        let all = if a.get("ids").is_some() { let mut m = sets::mates(&p, &list); m.extend(list); m } else { list };
        for x in all.into_iter().filter(|x| x.1.group != 0) {
            match v.iter_mut().find(|s| s[0].1.group == x.1.group) {
                Some(s) => s.push(x),
                None => v.push(vec![x]),
            }
        }
        v.iter_mut().for_each(|s| s.sort_by_key(|x| x.1.start));
        v.retain(|s| s.len() > 1);
        v
    };
    ensure!(!units.is_empty(), "a photo is compared with others: name several, or one of a set (photo op=group makes sets)");
    let flat: Vec<&Photo> = units.iter().flatten().collect();
    let seen = all_of(c, flat.len(), "looking", &|i| {
        let m = p.media.get(&flat[i].1.media).with_context(|| format!("media:{}", flat[i].1.media))?;
        Ok(look(m).map_err(|e| format!("{e:#}")))
    })?;
    let mut at = 0;
    let sets: Vec<Value> = units
        .iter()
        .map(|u| {
            let of = &seen[at..at + u.len()];
            at += u.len();
            let v: Vec<Seen> = of.iter().map(|s| s.clone().unwrap_or_default()).collect();
            let shut = closed(&v);
            let rows: Vec<Value> = u.iter().zip(of).zip(shut).map(|((x, s), (shut, people))| match s {
                Err(why) => json!({"clip": cid(x.1.id), "why_not": why}),
                Ok(s) => {
                    let mut o = json!({"clip": cid(x.1.id), "sharpness": s.whole.map(|v| round(v, 3))});
                    if let Some(e) = s.eyes {
                        o["at_the_eyes"] = json!(round(e, 3))
                    }
                    if shut > 0 {
                        (o["eyes_closed"], o["closed"], o["people"]) = (json!(true), json!(shut), json!(people))
                    }
                    o
                }
            }).collect();
            let mut o = json!({"photos": rows});
            match best(&v) {
                Some((i, by, eyes)) => {
                    o["sharpest"] = json!(cid(u[i].1.id));
                    o["sharper_percent"] = json!((by * 100.0).round());
                    o["seen_at"] = json!(if eyes { "eyes" } else { "photo" })
                }
                None => o["note"] = json!("none of them is sharper than the others"),
            }
            o
        })
        .collect();
    Ok(json!({"sets": sets}).into())
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Stripes and spots, blurred by so many pixels, as bright as is said.
    fn scene(blur: f32, light: f32, noise: f32) -> Grey {
        let (w, h) = (512, 384);
        let edge = |d: f32| (d / blur.max(0.5) + 0.5).clamp(0.0, 1.0);
        let v = (0..w * h).map(|i| {
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            let s = (x + 0.3 * y).rem_euclid(37.0);
            // (one number says nothing of the next)
            let n = (0..2).fold(i as u32 + 1, |n, _| { let n = (n ^ n >> 15).wrapping_mul(2_246_822_519); (n ^ n >> 13).wrapping_mul(3_266_489_917) });
            let n = (n >> 16) as f32 / 65535.0 - 0.5;
            light * (0.2 + 0.5 * edge(s - 10.0) * edge(28.0 - s)) + noise * n
        });
        Grey { w, h, v: v.collect() }
    }
    #[test]
    fn blur_is_told_from_light_and_noise() {
        let of = |g: &Grey| sharpness(g, noise(g), None);
        let s = |b, l, n| of(&scene(b, l, n)).unwrap();
        let crisp = s(1.0, 1.0, 0.0);
        assert!(crisp > 1.3 * s(3.0, 1.0, 0.0) && s(3.0, 1.0, 0.0) > 1.1 * s(6.0, 1.0, 0.0));
        assert!((s(1.0, 0.5, 0.0) / crisp - 1.0).abs() < 0.01, "darker is not softer");
        assert!(s(1.0, 1.0, 0.01) > 1.2 * s(3.0, 1.0, 0.02), "noise is no detail");
        println!("{crisp:.3} {:.3} {:.3} {:.3}", s(4.0, 1.0, 0.08), s(1.0, 1.0, 0.08), s(4.0, 1.0, 0.02));
        assert!(crisp > 1.3 * s(4.0, 1.0, 0.08) && s(1.0, 1.0, 0.08) > 1.3 * s(4.0, 1.0, 0.02), "nor is much of it");
        assert!(of(&Grey { w: 200, h: 200, v: vec![0.4; 40000] }).is_none());
    }
    #[test]
    fn the_sharpest_is_offered_or_none_is() {
        let of = |v: f64| Seen { whole: Some(v), ..Default::default() };
        assert_eq!(best(&[of(1.0), of(1.3), of(1.02)]).map(|b| (b.0, b.2)), Some((1, false)));
        assert_eq!(best(&[of(1.0), of(1.03), of(1.02)]).map(|b| b.0), None, "as sharp as one another");
        assert_eq!(best(&[of(1.0), Seen::default()]).map(|b| b.0), None, "there is nothing to compare it with");
        // a person: the eyes count, and whether they are open
        let eye = |e: f64, open: f32| Seen { whole: Some(2.0 - e), eyes: Some(e), faces: vec![(Box2::new(0.4, 0.3, 0.1, 0.15), open)] };
        assert_eq!(best(&[eye(0.6, 0.9), eye(0.9, 0.8), eye(0.7, 0.9)]).map(|b| (b.0, b.2)), Some((1, true)));
        assert_eq!(best(&[eye(0.6, 0.9), eye(0.9, 0.1), eye(0.8, 0.9)]).map(|b| b.0), Some(2));
        assert_eq!(best(&[eye(0.6, 0.1), eye(0.9, 0.1), eye(0.7, 0.2)]).map(|b| b.0), Some(1), "who never has them open is as they are");
    }
    /// Somebody's eyes are closed where they are open in another photo, also when the camera moved; nobody is taken for who sits beside them.
    #[test]
    fn who_has_closed_eyes_is_told() {
        let row = |by: f32, open: &[f32]| Seen { faces: open.iter().enumerate().map(|(i, o)| (Box2::new(0.1 + by + i as f32 * 0.15, 0.3, 0.1, 0.15), *o)).collect(), ..Default::default() };
        let v = [row(0.0, &[0.9, 0.1, 0.8, 0.1]), row(0.06, &[0.9, 0.9, 0.1, 0.1]), row(-0.08, &[0.8, 0.8, 0.9, 0.2]), row(0.02, &[0.7, 0.9])];
        assert_eq!(closed(&v), [(1, 4), (1, 4), (0, 4), (0, 2)]);
        assert_eq!(closed(&[row(0.0, &[0.1, 0.9])]), [(0, 2)], "one alone says nothing");
    }
}
