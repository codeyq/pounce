//! Photographs of light that is known: what is made of them is compared with it.
use half::f16;
use pn_color::Mat3;
use pn_media::Light;
use pn_vision::geom::{P2, apply, inside};
use pn_vision::merge::stack::Job;
use pn_vision::synth::Texture;
use rayon::prelude::*;
use std::sync::Arc;

type See<'a> = dyn Fn(f64, f64) -> [f32; 3] + Sync + 'a;
/// A hand moves: pixels of the scene to pixels of the photograph.
fn hand(shift: P2, turn: f64, w: f64, h: f64) -> Mat3 {
    pn_vision::geom::about([w * 0.5, h * 0.5], 1.0, turn.to_radians(), shift)
}
fn random(seed: u64) -> impl FnMut() -> f32 {
    let mut s = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    move || {
        let mut sum = 0.0;
        for _ in 0..6 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            sum += (s >> 40) as f32 / (1u64 << 24) as f32
        }
        (sum - 3.0) * std::f32::consts::SQRT_2
    }
}
/// Light times `gain` on a sensor that is full at 1, with the noise of light and of reading.
fn photo(w: usize, h: usize, see: &See, m: &Mat3, gain: f32, noise: f32, seed: u64) -> Light {
    let back = m.inverse();
    let mut px = vec![[f16::ZERO; 3]; w * h];
    px.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let mut r = random(seed * 100_003 + y as u64 + 1);
        for (x, o) in row.iter_mut().enumerate() {
            let mut s = [0f32; 3];
            for (i, j) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let q = apply(&back, [x as f64 + i, y as f64 + j]);
                let v = see(q[0], q[1]);
                (0..3).for_each(|k| s[k] += v[k] * 0.25)
            }
            *o = s.map(|v| {
                let v = v * gain;
                f16::from_f32((v + (v * noise + noise * noise * 20.0).sqrt() * r()).clamp(0.0, 1.0))
            })
        }
    });
    Light { w, h, px, full: 1.0, kelvin: 5500.0, tint: 0.0 }
}
/// A dark room with a window: 14 stops.
fn room(t: &Arc<Texture>) -> impl Fn(f64, f64) -> [f32; 3] + Sync + '_ {
    move |x, y| {
        let d = t.at(x, y);
        let window = x > 360.0 && x < 620.0 && y > 80.0 && y < 330.0 && (x - 490.0).abs() > 6.0;
        let v = if window { 1.2 + 9.0 * d * d } else { 0.004 + 0.35 * d.powi(3) * if x < 200.0 { 0.06 } else { 1.0 } };
        [v * (0.8 + 0.3 * d), v, v * (1.2 - 0.3 * d)]
    }
}
fn worst(l: &Light, see: &See, keep: impl Fn(f64, f64) -> bool) -> (f32, f32) {
    // means of 3 x 3: what is asked is whether the light is right, not how sharp one pixel is
    let mut e: Vec<f32> = vec![];
    for y in (8..l.h - 8).step_by(3) {
        for x in (8..l.w - 8).step_by(3) {
            if !keep(x as f64, y as f64) {
                continue;
            }
            let (mut a, mut b) = (0.0, 0.0);
            for (i, j) in (0..9).map(|i| (i % 3, i / 3)) {
                a += l.at(x + i, y + j)[1];
                for (u, v) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                    b += see((x + i) as f64 + u, (y + j) as f64 + v)[1] * 0.25
                }
            }
            e.push((a - b) / (b + 9.0 * 0.002))
        }
    }
    let rms = (e.iter().map(|v| v * v).sum::<f32>() / e.len() as f32).sqrt();
    let n = e.len() * 995 / 1000;
    e.iter_mut().for_each(|v| *v = v.abs());
    (rms, *e.select_nth_unstable_by(n, f32::total_cmp).1)
}
fn look(name: &str, l: &Light, gain: f32) {
    let Ok(dir) = std::env::var("POUNCE_LOOK") else { return };
    let px = l.px.iter().map(|p| { let q = |i: usize| pn_color::Transfer::Srgb.encode((p[i].to_f32() * gain).clamp(0.0, 1.0) as f64) as f32; [q(0), q(1), q(2), 1.0] }).collect();
    pn_media::save_image(&std::path::Path::new(&dir).join(format!("{name}.png")), &pn_media::Image { w: l.w as u32, h: l.h as u32, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
}
const W: usize = 960;
const H: usize = 640;

/// Three exposures from a hand: what one could not hold comes from another, nothing moves, and the dark has less noise than in the one in the middle.
#[test]
fn exposures_become_one() {
    let t = Texture::new(3);
    let see = room(&t);
    let still = Mat3::ID;
    let (m0, m1) = (hand([7.3, -4.6], 0.4, W as f64, H as f64), hand([-5.2, 9.1], -0.3, W as f64, H as f64));
    let (a, b, c) = (photo(W, H, &see, &still, 1.0, 2e-4, 1), photo(W, H, &see, &m0, 1.0 / 16.0, 2e-4, 2), photo(W, H, &see, &m1, 16.0, 2e-4, 3));
    let mut j = Job::new(&a);
    // (what a file says is rounded)
    let dark = j.add(&b, 15.2).unwrap();
    let light = j.add(&c, 1.0 / 16.9).unwrap();
    println!("{dark:?}\n{light:?} lost {}", j.lost());
    let l = j.light();
    for (n, l) in [("hdr-middle", &a), ("hdr-dark", &b), ("hdr-light", &c), ("hdr", &l)] {
        look(n, l, 1.0);
        look(&format!("{n}-low"), l, 0.1)
    }
    let window = |x: f64, y: f64| x > 372.0 && x < 608.0 && y > 92.0 && y < 318.0 && (x - 490.0).abs() > 16.0;
    let shade = |x: f64, _: f64| x < 190.0;
    let (w0, w1) = (worst(&a, &see, window), worst(&l, &see, window));
    let (s0, s1) = (worst(&a, &see, shade), worst(&l, &see, shade));
    // (where 1 and 100 meet, a tenth of a pixel is ten times too much)
    let border = |x: f64, y: f64| [360.0, 484.0, 496.0, 620.0].iter().any(|b: &f64| (x - b).abs() < 6.0) && y > 74.0 && y < 336.0 || [80.0, 330.0].iter().any(|b: &f64| (y - b).abs() < 6.0) && x > 354.0 && x < 626.0;
    let all = worst(&l, &see, |x, y| !border(x, y));
    println!("window {w0:?} -> {w1:?}, shade {s0:?} -> {s1:?}, all {all:?}");
    assert!((dark.gain / 16.0 - 1.0).abs() < 0.01 && (light.gain * 16.0 - 1.0).abs() < 0.01, "{} {}", dark.gain, light.gain);
    assert!(w0.0 > 0.5 && w1.0 < 0.03 && w1.1 < 0.12, "the window: {w1:?}");
    assert!(s1.0 < s0.0 * 0.45, "the shade has noise: {s1:?} of {s0:?}");
    assert!(all.0 < 0.05, "{all:?}");
}
/// Somebody walks through the picture: the photograph has them once, where they were in the first one.
#[test]
fn what_moves_is_there_once() {
    let t = Texture::new(3);
    let see = room(&t);
    let cloth = Texture::new(9);
    let at = |x0: f64, bright: f32| {
        let (see, cloth) = (&see, &cloth);
        move |x: f64, y: f64| {
            let body = [[x0, 380.0], [x0 + 60.0, 372.0], [x0 + 84.0, 620.0], [x0 - 20.0, 620.0]];
            if inside(&body, [x, y]) { let d = cloth.at(x - x0 + 700.0, y) * bright; [d, d * 0.6, d * 0.4] } else { see(x, y) }
        }
    };
    let (s0, s1, s2) = (at(400.0, 0.3), at(470.0, 0.3), at(320.0, 0.3));
    let m = hand([3.3, -2.6], 0.2, W as f64, H as f64);
    let (a, b, c) = (photo(W, H, &s0, &Mat3::ID, 1.0, 2e-4, 1), photo(W, H, &s1, &m, 0.25, 2e-4, 2), photo(W, H, &s2, &Mat3::ID, 4.0, 2e-4, 3));
    let mut j = Job::new(&a);
    println!("{:?}\n{:?}", j.add(&b, 4.0).unwrap(), j.add(&c, 0.25).unwrap());
    let l = j.light();
    look("moved", &l, 1.0);
    look("moved-first", &a, 1.0);
    let about = |x: f64, y: f64| x > 280.0 && x < 580.0 && y > 365.0;
    let e = worst(&l, &s0, about);
    let first = worst(&a, &s0, about);
    println!("{first:?} -> {e:?}");
    assert!(e.0 < first.0 * 1.25 && e.1 < first.1 * 1.4, "{e:?} where the first has {first:?}");
}
/// Eight of a burst: a third of the noise, as sharp as one.
#[test]
fn a_burst_has_less_noise() {
    let t = Texture::new(5);
    let see = |x: f64, y: f64| { let d = t.at(x, y); [0.05 + 0.3 * d, 0.04 + 0.28 * d, 0.05 + 0.2 * d] };
    let shots: Vec<Light> = (0..8).map(|i| photo(W, H, &see, &hand([i as f64 * 1.37 - 4.0, (i * i % 5) as f64 * 0.81], i as f64 * 0.04, W as f64, H as f64), 1.0, 4e-3, 10 + i)).collect();
    let truth = photo(W, H, &see, &hand([-4.0, 0.0], 0.0, W as f64, H as f64), 1.0, 0.0, 1);
    let mut j = Job::new(&shots[0]);
    for s in &shots[1..] {
        let t = j.add(s, 1.0).unwrap();
        println!("{t:?}")
    }
    let l = j.light();
    let off = |l: &Light| {
        let d: Vec<f32> = (0..l.px.len()).filter(|i| (40..W - 40).contains(&(i % W)) && (40..H - 40).contains(&(i / W))).map(|i| l.px[i][1].to_f32() - truth.px[i][1].to_f32()).collect();
        (d.iter().map(|v| v * v).sum::<f32>() / d.len() as f32).sqrt()
    };
    look("burst-one", &shots[0], 2.0);
    look("burst", &l, 2.0);
    println!("{} -> {}", off(&shots[0]), off(&l));
    assert!(off(&l) < off(&shots[0]) * 0.42, "{} of {}", off(&l), off(&shots[0]));
}

// ------------------------------------------------------------------ panorama
use pn_vision::merge::pano::{Edges, Pano, Projection, Small, cameras};
/// A camera that looks somewhere: degrees to the right, down, and turned.
fn looks(yaw: f64, pitch: f64, roll: f64) -> Mat3 {
    let (a, b, c) = (yaw.to_radians(), pitch.to_radians(), roll.to_radians());
    let y = Mat3([a.cos(), 0.0, a.sin(), 0.0, 1.0, 0.0, -a.sin(), 0.0, a.cos()]);
    let p = Mat3([1.0, 0.0, 0.0, 0.0, b.cos(), b.sin(), 0.0, -b.sin(), b.cos()]);
    let r = Mat3([c.cos(), -c.sin(), 0.0, c.sin(), c.cos(), 0.0, 0.0, 0.0, 1.0]);
    y.mul(&p).mul(&r)
}
/// What is in a direction: land under a bright sky.
fn world(t: &Texture, d: [f64; 3]) -> [f32; 3] {
    let (yaw, pitch) = (d[0].atan2(d[2]), d[1].atan2(d[0].hypot(d[2])));
    let v = t.at(yaw * 620.0 + 2000.0, pitch * 620.0 + 900.0);
    let sky = pitch < -0.12 + 0.05 * (yaw * 3.0).sin();
    if sky { [0.35 + 0.2 * v, 0.45 + 0.2 * v, 0.7 + 0.1 * v] } else { [0.02 + 0.3 * v * v, 0.03 + 0.25 * v * v, 0.02 + 0.12 * v] }
}
/// Photographs of it: `focal` in widths. `who`: something that stands in a direction only while this one is taken.
fn turned(t: &Texture, cams: &[Mat3], focal: f64, gains: &[f32], w: usize, h: usize, who: &(dyn Fn(usize, [f64; 3]) -> Option<[f32; 3]> + Sync)) -> Vec<Light> {
    cams.iter().enumerate().map(|(n, r)| {
        let see = |x: f64, y: f64| { let d = r.apply([(x - w as f64 * 0.5) / w as f64, (y - h as f64 * 0.5) / w as f64, focal]); who(n, d).unwrap_or_else(|| world(t, d)) };
        photo(w, h, &see, &Mat3::ID, 1.0 / gains[n], 1e-4, 50 + n as u64)
    }).collect()
}
/// The share of it that is not as the world is, and how far the rest is off; whether all of it is full.
fn true_to(p: &Pano, l: &Light, at: &dyn Fn([f64; 3]) -> [f32; 3], gauge: &Mat3) -> (f32, f32, bool) {
    let (mut bad, mut n, mut sum, mut full) = (0.0, 0.0, 0.0, true);
    for y in (2..p.h - 2).step_by(3) {
        for x in (2..p.w - 2).step_by(3) {
            let mut e = [0.0f32; 2];
            for (i, j) in (0..9).map(|i| (i % 3, i / 3)) {
                let q = [x + i - 1, y + j - 1];
                e[0] += l.at(q[0], q[1])[1];
                e[1] += at(gauge.apply(p.direction((q[0] as f64 + 0.5) / p.w as f64, (q[1] as f64 + 0.5) / p.h as f64)))[1]
            }
            full &= e[0] > 0.0;
            let d = ((e[0] - e[1]) / (e[1] + 0.09)).abs();
            n += 1.0;
            if d > 0.25 { bad += 1.0 } else { sum += d }
        }
    }
    (bad / n, sum / n, full)
}
/// What the camera turned by is found, so is how wide its lens is; exposures differ; the result is the world.
#[test]
fn a_row_of_photos_is_one_wide_picture() {
    let t = Texture::new(11);
    let cams: Vec<Mat3> = (0..5).map(|i| looks(i as f64 * 21.0 - 42.0, [4.0, 2.5, 5.0, 3.0, 4.4][i], [0.8, -1.1, 0.3, 1.4, -0.5][i])).collect();
    let gains = [1.0, 1.26, 0.8, 1.0, 1.6];
    // somebody who walks to the right while they are taken, and stands half way between two of them when one is
    let who = |n: usize, d: [f64; 3]| { let (yaw, pitch) = (d[0].atan2(d[2]).to_degrees(), d[1].atan2(d[2].hypot(d[0])).to_degrees()); ((yaw - (n as f64 * 8.5 - 15.0)).abs() < 1.6 && pitch > 3.0 && pitch < 13.0).then_some([0.5, 0.04, 0.03]) };
    let all = turned(&t, &cams, 1.1, &gains, W, H, &who);
    let small: Vec<Small> = all.iter().map(Small::of).collect();
    let c = cameras(&small, &gains, None).unwrap();
    println!("focal {} (1.1), {} pixels off", c.focal, c.off);
    assert!((c.focal / 1.1 - 1.0).abs() < 0.01 && c.off < 0.6, "{} {}", c.focal, c.off);
    for (projection, edges) in [(Some(Projection::Cylindrical), Edges::Crop), (None, Edges::Fill), (Some(Projection::Spherical), Edges::Leave), (Some(Projection::Perspective), Edges::Crop)] {
        let mut p = Pano::new(&small, &gains, c.clone(), projection, edges).unwrap();
        (0..5).for_each(|i| p.add(i, &all[i], gains[i]));
        let gauge = cams[2].mul(&{ let m = p.cameras.turns[2].unwrap().0; Mat3([m[0], m[3], m[6], m[1], m[4], m[7], m[2], m[5], m[8]]) });
        let (w, h, name) = (p.w, p.h, format!("pano-{}-{edges:?}", p.projection.id()));
        // (who is there twice was not asked of the world: one of them is)
        let l = p.light(&all[0]);
        look(&name, &l, 1.0);
        let (bad, off, full) = true_to(&p, &l, &|d| world(&t, d), &gauge);
        println!("{name}: {w}x{h}, {:.0} x {:.0} degrees, {bad:.4} other, {off:.4} off, full {full}", p.wide, p.high);
        // nobody is there by half: the part of the picture that is red is as large as a whole number of them
        let red = l.px.iter().filter(|p| p[0].to_f32() > 0.3 && p[1].to_f32() < 0.15).count() as f64;
        let k = p.cameras.focal * W as f64 / p.reduced;
        let one = 3.2f64.to_radians() * (13f64.to_radians().tan() - 3f64.to_radians().tan()) * k * k;
        println!("red {:.3} of one", red / one);
        if p.projection != Projection::Perspective && edges != Edges::Fill {
            assert!(red / one > 0.9 && (red / one - (red / one).round()).abs() < 0.1, "{} persons", red / one)
        }
        if edges != Edges::Leave {
            assert!(full, "{name} has gaps");
            assert!(bad < 0.02 && off < 0.04, "{name}: {bad} {off}")
        }
    }
}

// ------------------------------------------------------------------ focus
/// A thing that goes from near to far, sharp in another place each time, and seen a little larger: the result is sharp everywhere.
#[test]
fn what_is_sharp_somewhere_is_sharp() {
    let t = Texture::new(5);
    let see = |x: f64, y: f64| { let d = t.at(x, y); [0.03 + 0.5 * d * d, 0.04 + 0.4 * d * d, 0.05 + 0.3 * d] };
    let sharp = photo(W, H, &see, &Mat3::ID, 1.0, 0.0, 1);
    let at = |n: usize| {
        let m = pn_vision::geom::about([W as f64 * 0.5, H as f64 * 0.5], 1.0 + 0.004 * n as f64, 0.0, [0.0; 2]);
        let l = photo(W, H, &see, &m, 1.0, 0.0, 1);
        // a disc that is larger the farther it is from where it is sharp
        let px = (0..W * H).into_par_iter().map(|i| {
            let (x, y) = ((i % W) as f64, (i / W) as f64);
            let r = ((x / W as f64 - (n as f64 + 0.5) / 5.0).abs() - 0.1).max(0.0) * 26.0;
            let k = r.ceil() as i64;
            let (mut s, mut n) = ([0f32; 3], 0f32);
            for j in -k..=k {
                for i in -k..=k {
                    let w = (r + 0.5 - ((i * i + j * j) as f64).sqrt()).clamp(0.0, 1.0) as f32;
                    if w > 0.0 {
                        let p = l.at((x as i64 + i).clamp(0, W as i64 - 1) as usize, (y as i64 + j).clamp(0, H as i64 - 1) as usize);
                        (0..3).for_each(|c| s[c] += p[c] * w);
                        n += w
                    }
                }
            }
            s.map(|v| f16::from_f32(v / n))
        }).collect();
        Light { px, ..l }
    };
    let all: Vec<Light> = (0..5).map(at).collect();
    let mut f = pn_vision::merge::focus::Focus::new(all[0].clone());
    for l in &all[1..] {
        println!("{:?}", f.add(l, 1.0).unwrap())
    }
    let l = f.light();
    look("focus-first", &all[0], 1.0);
    look("focus", &l, 1.0);
    let (dx, dy) = ((W - l.w) / 2, (H - l.h) / 2);
    let off = |l: &Light, dx: usize, dy: usize| {
        let d: Vec<f32> = (0..l.px.len()).map(|i| (i % l.w, i / l.w)).filter(|(x, y)| *x > 20 && *y > 20 && *x < l.w - 20 && *y < l.h - 20).map(|(x, y)| l.at(x, y)[1] - sharp.at(x + dx, y + dy)[1]).collect();
        (d.iter().map(|v| v * v).sum::<f32>() / d.len() as f32).sqrt()
    };
    let (one, it) = (off(&all[0], 0, 0), off(&l, dx, dy));
    println!("{}x{}: {one} -> {it}", l.w, l.h);
    assert!(it < one * 0.2 && l.w > W - 24, "{it} of {one}");
}

// ------------------------------------------------------------------ what is meant
use pn_vision::merge::kind::{self, Kind, One};
/// Exposures, views, a focus that goes on, and a burst: each is what it is; other things beside them are nothing.
#[test]
fn what_photographs_are_meant_for() {
    let t = Texture::new(11);
    let see = |x: f64, y: f64| { let d = t.at(x, y); [0.03 + 0.5 * d * d, 0.04 + 0.4 * d * d, 0.05 + 0.3 * d] };
    let shot = |l: &Light, time: i64, exposure: f64, iso: f64| One { time: Some(time), camera: "Z f".into(), exposure: Some(exposure), iso: Some(iso), look: kind::small(&pn_media::at_a_glance(l, None)) };
    let at = |x: f64, gain: f32, seed: u64| photo(W, H, &see, &hand([x, 2.0], 0.1, W as f64, H as f64), gain, 2e-4, seed);
    let soft = |l: &Light, right: bool| {
        let px = (0..W * H).map(|i| { let (x, y) = (i % W, i / W); if (x > W / 2) != right { return l.px[i]; } let mut s = [0f32; 3]; for j in 0..7 { for k in 0..7 { let p = l.at((x + k).saturating_sub(3).min(W - 1), (y + j).saturating_sub(3).min(H - 1)); (0..3).for_each(|c| s[c] += p[c] / 49.0) } } s.map(f16::from_f32) }).collect();
        Light { px, ..l.clone() }
    };
    let mut all = vec![];
    // three exposures, twice, then one that is alone
    for (i, e) in [0.0, -2.0, 2.0, 0.0, -2.0, 2.0].into_iter().enumerate() {
        all.push(shot(&at(i as f64, 2f32.powf(e as f32), i as u64 + 1), i as i64, e, 200.0))
    }
    all.push(shot(&at(1500.0, 1.0, 9), 200, 0.0, 200.0));
    // focus, then a burst in little light, then one in much
    let a = at(-700.0, 1.0, 10);
    all.push(shot(&soft(&a, false), 400, 0.0, 200.0));
    all.push(shot(&soft(&a, true), 402, 0.0, 200.0));
    (0..5).for_each(|i| all.push(shot(&at(2500.0 + i as f64 * 3.0, 1.0, 20 + i), 600, 0.0, 6400.0)));
    (0..5).for_each(|i| all.push(shot(&at(2900.0 + i as f64 * 3.0, 1.0, 30 + i), 900, 0.0, 100.0)));
    let found = kind::find(&all);
    println!("{found:?}");
    assert_eq!(found.iter().map(|f| (f.kind, f.from, f.to)).collect::<Vec<_>>(), [(Kind::Hdr, 0, 3), (Kind::Hdr, 3, 6), (Kind::Focus, 7, 9), (Kind::Noise, 9, 14)]);
}
