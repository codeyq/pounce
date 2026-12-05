//! One photo of files, or of views of a picture of everything around (equirectangular EXR), to be looked at:
//! merge stack|pano OUT.png FILE... ; merge world OUT.png SKY.exr (a panorama of five views) ; merge room OUT.png SKY.exr (three exposures of one view);
//! merge files FOLDER SKY.exr writes such photographs as a camera would: three exposures, three views; merge focus OUT.png SKY.exr: near and far
use half::f16;
use pn_color::Mat3;
use pn_media::{Image, Light};
use pn_vision::merge::{pano, stack};
use rayon::prelude::*;
use std::path::Path;
use std::time::Instant;

fn says(p: &str) -> f32 {
    let m = pn_media::says(Path::new(p)).unwrap();
    let n = |k: &str| m.get(k).map(|v| v.trim_start_matches("f/")).and_then(|v| match v.split_once('/') { Some((a, b)) => Some(a.parse::<f32>().ok()? / b.parse::<f32>().ok()?), None => v.parse().ok() }).unwrap_or(1.0);
    n("shutter") * n("iso") / n("aperture").powi(2)
}
fn save(l: &Light, gain: f32, to: &str) {
    let m = pn_color::Gamut::Rec2020.to(pn_color::Gamut::Rec709).0.map(|v| v as f32);
    let px = l.px.par_iter().map(|p| {
        let p = p.map(|v| v.to_f32() * gain);
        let c = [0, 3, 6].map(|r| { let v = (m[r] * p[0] + m[r + 1] * p[1] + m[r + 2] * p[2]).max(0.0); let v = if v > 0.6 { 0.6 + 0.4 * (1.0 - (-(v - 0.6) / 0.4).exp()) } else { v }; pn_color::Transfer::Srgb.encode(v as f64) as f32 });
        [c[0], c[1], c[2], 1.0]
    }).collect();
    pn_media::save_image(Path::new(to), &Image { w: l.w as u32, h: l.h as u32, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()
}
/// A view of everything around: `focal` in widths, `gain` times as bright on a sensor that is full at 1.
fn view(sky: &Image, r: &Mat3, focal: f64, gain: f32, w: usize, h: usize, seed: u32) -> Light {
    let px = (0..w * h).into_par_iter().map(|i| {
        let d = r.apply([((i % w) as f64 + 0.5) / w as f64 - 0.5, ((i / w) as f64 + 0.5 - h as f64 * 0.5) / w as f64, focal]);
        let (x, y) = ((d[0].atan2(d[2]) / std::f64::consts::TAU + 0.5) * sky.w as f64 - 0.5, (d[1].atan2(d[0].hypot(d[2])) / std::f64::consts::PI + 0.5) * sky.h as f64 - 0.5);
        let (a, b) = (x.floor(), y.floor());
        let (u, v) = ((x - a) as f32, (y - b) as f32);
        let q = |i: f64, j: f64| sky.px[(j.clamp(0.0, sky.h as f64 - 1.0) as usize) * sky.w as usize + (i.rem_euclid(sky.w as f64)) as usize];
        let (p00, p10, p01, p11) = (q(a, b), q(a + 1.0, b), q(a, b + 1.0), q(a + 1.0, b + 1.0));
        let mut s = (i as u32).wrapping_mul(2_654_435_761) ^ seed.wrapping_mul(0x9e37_79b9);
        let mut n = 0.0;
        for _ in 0..4 { s ^= s << 13; s ^= s >> 17; s ^= s << 5; n += s as f32 / u32::MAX as f32 }
        let n = (n - 2.0) * 1.73;
        [0, 1, 2].map(|k| { let v = ((p00[k] * (1.0 - u) + p10[k] * u) * (1.0 - v) + (p01[k] * (1.0 - u) + p11[k] * u) * v) * gain; f16::from_f32(if seed == 0 { v } else { (v + n * (v * 2e-4 + 4e-7).sqrt()).clamp(0.0, 1.0) }) })
    }).collect();
    Light { w, h, px, full: 1.0, kelvin: 6504.0, tint: 0.0 }
}
fn looks(yaw: f64, pitch: f64, roll: f64) -> Mat3 {
    let (a, b, c) = (yaw.to_radians(), pitch.to_radians(), roll.to_radians());
    Mat3([a.cos(), 0.0, a.sin(), 0.0, 1.0, 0.0, -a.sin(), 0.0, a.cos()]).mul(&Mat3([1.0, 0.0, 0.0, 0.0, b.cos(), b.sin(), 0.0, -b.sin(), b.cos()])).mul(&Mat3([c.cos(), -c.sin(), 0.0, c.sin(), c.cos(), 0.0, 0.0, 0.0, 1.0]))
}
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (what, to, rest) = (a[0].as_str(), a[1].as_str(), &a[2..]);
    let gain = std::env::var("GAIN").map_or(1.0, |v| v.parse().unwrap());
    let raw = pn_model::Develop { noise: Some(0), ..Default::default() };
    let mut t = Instant::now();
    let mut lap = |s: &str| { println!("{s}: {:.2} s", t.elapsed().as_secs_f32()); t = Instant::now() };
    let stack = |first: &Light, rest: &mut dyn Iterator<Item = (Light, f32)>| {
        let mut j = stack::Job::new(first);
        for (l, g) in rest { let t = Instant::now(); println!("{:?} {:.2} s", j.add(&l, g), t.elapsed().as_secs_f32()) }
        println!("lost {}", j.lost());
        j.light()
    };
    let wide = |all: &[Light], gains: &[f32], focal: Option<f64>| {
        let small: Vec<pano::Small> = all.iter().map(pano::Small::of).collect();
        let c = pano::cameras(&small, gains, focal).unwrap();
        println!("focal {:.3}, bent {:.4}, {:.2} off, {:.2} left, {} of {}", c.focal, c.bend, c.off, c.left, c.turns.iter().flatten().count(), all.len());
        let e = std::env::var("EDGES").ok().and_then(|e| pano::Edges::of(&e)).unwrap_or(pano::Edges::Crop);
        let mut p = pano::Pano::new(&small, gains, c, std::env::var("AS").ok().and_then(|e| pano::Projection::of(&e)), e).unwrap();
        println!("{}x{} {:?} {:.0} x {:.0} degrees, {:.2} reduced, sides {:.3}", p.w, p.h, p.projection, p.wide, p.high, p.reduced, p.sides);
        for (i, l) in all.iter().enumerate() { p.add(i, l, gains[i]) }
        p.light(&all[0])
    };
    let l = match what {
        "stack" => {
            let first = pn_media::light(Path::new(&rest[0]), &raw).unwrap();
            lap("developed");
            println!("{:?} full {}", stack::Noise::of(&first), first.full);
            save(&first, gain, &to.replace(".png", "-one.png"));
            let white = pn_model::Develop { kelvin: first.kelvin as u16, tint: (first.tint * 10.0) as i16, ..raw };
            stack(&first, &mut rest[1..].iter().map(|p| (pn_media::light(Path::new(p), &white).unwrap(), says(&rest[0]) / says(p))))
        }
        "pano" => {
            let all: Vec<Light> = rest.iter().map(|p| pn_media::light(Path::new(p), &Default::default()).unwrap()).collect();
            lap("developed");
            wide(&all, &rest.iter().map(|p| says(&rest[0]) / says(p)).collect::<Vec<_>>(), pn_media::focal(Path::new(&rest[0])))
        }
        _ => {
            let sky = pn_media::load_image(Path::new(&rest[0])).unwrap();
            lap("read");
            let (w, h) = (2400, 1600);
            if what == "focus" {
                // a round thing that is near before a place that is far; what is not sharp spreads, what is near over what is behind it
                let (w, h) = (1200usize, 800usize);
                let (near, far) = (view(&sky, &looks(150.0, 25.0, 0.0), 1.3, 0.6, w, h, 0), view(&sky, &looks(40.0, 0.0, 0.0), 1.3, 0.4, w, h, 0));
                let disc = |x: f64, y: f64| ((300.0 - (x - 600.0).hypot(y - 420.0)) * 0.7).clamp(0.0, 1.0) as f32;
                let soft = |f: &(dyn Fn(usize, usize) -> [f32; 4] + Sync), r: i64| -> Vec<[f32; 4]> {
                    (0..w * h).into_par_iter().map(|i| { let (mut s, mut n) = ([0f32; 4], 0f32); for y in -r..=r { for x in -r..=r { if x * x + y * y <= r * r { let p = f((i as i64 % w as i64 + x).clamp(0, w as i64 - 1) as usize, (i as i64 / w as i64 + y).clamp(0, h as i64 - 1) as usize); (0..4).for_each(|k| s[k] += p[k]); n += 1.0 } } } s.map(|v| v / n) }).collect()
                };
                let shot = |a: i64, b: i64| {
                    let n = soft(&|x, y| { let d = disc(x as f64, y as f64); let p = near.at(x, y); [p[0] * d, p[1] * d, p[2] * d, d] }, a);
                    let f = soft(&|x, y| { let p = far.at(x, y); [p[0], p[1], p[2], 1.0] }, b);
                    Light { w, h, px: n.iter().zip(&f).map(|(n, f)| [0, 1, 2].map(|k| f16::from_f32(n[k] + f[k] * (1.0 - n[3])))).collect(), full: 1.0, kelvin: 6504.0, tint: 0.0 }
                };
                let (a, b, truth) = (shot(0, 7), shot(7, 0), shot(0, 0));
                for (n, l) in [("-a", &a), ("-b", &b), ("-true", &truth)] { save(l, gain, &to.replace(".png", &format!("{n}.png"))) }
                let mut f = pn_vision::merge::focus::Focus::new(a);
                println!("{:?}", f.add(&b, 1.0));
                save(&f.light(), gain, to);
                return;
            }
            if what == "files" {
                let write = |name: &str, l: &Light, shutter: &str, at: usize| {
                    let says = [("camera.make", "NIKON CORPORATION"), ("camera.model", "NIKON Z f"), ("lens", "NIKKOR Z 35mm f/1.8 S"), ("iso", "200"), ("aperture", "f/8"), ("shutter", shutter), ("date", &format!("2026:10:04 10:{at:02}:00"))];
                    let says = says.map(|(k, v)| (k.to_string(), v.to_string())).into_iter().collect();
                    std::fs::write(Path::new(to).join(name), pn_media::dng(l, &pn_media::Dng { says, ..Default::default() }).unwrap()).unwrap()
                };
                for (i, (g, t)) in [(0.35, "1/250"), (0.35 / 16.0, "1/4000"), (0.35 * 8.0, "1/31.25")].into_iter().enumerate() {
                    write(&format!("DSC_010{i}.dng"), &view(&sky, &looks(40.0 + i as f64 * 0.2, i as f64 * -0.15, i as f64 * 0.3), 1.3, g, w, h, i as u32 + 1), t, 1)
                }
                for i in 0..3 {
                    write(&format!("DSC_011{i}.dng"), &view(&sky, &looks(i as f64 * 27.0 - 100.0, 1.0, 0.5), 0.95, 0.35, w, h, i as u32 + 7), "1/250", 20)
                }
                return;
            }
            if what == "world" {
                let gains = [1.0, 1.6, 0.8, 1.26, 1.0];
                let all: Vec<Light> = (0..5).map(|i| view(&sky, &looks(i as f64 * 27.0 - 54.0, [-2.0, 3.0, 0.0, 2.0, -1.0][i], [0.8, -1.5, 0.3, 1.4, -0.5][i]), 0.95, 0.35 / gains[i], w, h, i as u32 + 1)).collect();
                wide(&all, &gains, None)
            } else {
                let at = |d: [f64; 3], g: f32, s: u32| view(&sky, &looks(40.0 + d[0], d[1], d[2]), 1.3, g, w, h, s);
                let first = at([0.0; 3], 0.35, 1);
                save(&first, gain, &to.replace(".png", "-one.png"));
                let truth = at([0.0; 3], 0.35, 0);
                let l = stack(&first, &mut [(at([0.3, -0.2, 0.4], 0.35 / 16.0, 2), 16.0), (at([-0.2, 0.25, -0.5], 0.35 * 16.0, 3), 1.0 / 16.0)].into_iter());
                let off: Vec<f32> = (0..l.px.len()).map(|i| ((l.px[i][1].to_f32() + 0.01) / (truth.px[i][1].to_f32() + 0.01)).log2().abs()).collect();
                println!("mean {:.4} stops off", off.iter().sum::<f32>() / off.len() as f32);
                l
            }
        }
    };
    lap("merged");
    save(&l, gain, to);
    if let Ok(f) = std::env::var("DNG") {
        std::fs::write(&f, pn_media::dng(&l, &pn_media::Dng::default()).unwrap()).unwrap();
        lap("written")
    }
}
