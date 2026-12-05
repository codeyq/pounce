//! Decibels at a rate: what the encoder keeps of a picture within so many bytes, against what it kept before it was made fast (b-j2k's encoder at
//! 59ca728d0, the same pictures and settings): at most a tenth of a decibel less.
mod common;
#[path = "common/picture.rs"]
mod picture;
use pn_j2k::*;

/// A picture that is more like a film than `picture::make`: soft things, edges, grain everywhere.
fn scene(w: u32, h: u32, seed: u64) -> picture::Made {
    let mut s = seed;
    let mut rnd = move || {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((s >> 33) as f64) / (1u64 << 31) as f64
    };
    let spots: Vec<[f64; 6]> = (0..40).map(|_| [rnd(), rnd(), 0.01 + rnd() * 0.2, rnd(), rnd(), rnd()]).collect();
    let mut planes = vec![vec![]; 3];
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f64 / w as f64, y as f64 / h as f64);
            let mut v = [0.2 + 0.3 * fx, 0.25 + 0.2 * fy, 0.3];
            for p in &spots {
                let d = ((fx - p[0]).powi(2) + (fy - p[1]).powi(2) * 0.3).sqrt() / p[2];
                // (an edge, soft or hard)
                let a = (1.0 - (d - 1.0) * if p[3] > 0.5 { 40.0 } else { 3.0 }).clamp(0.0, 1.0) * 0.5;
                for c in 0..3 {
                    v[c] = v[c] * (1.0 - a) + p[3 + c] * a * (0.8 + 0.2 * (d * 60.0).sin());
                }
            }
            let grain = (rnd() + rnd() - 1.0) * 0.012;
            for c in 0..3 {
                planes[c].push(((v[c] + grain).clamp(0.0, 1.0) * 4095.0) as i32);
            }
        }
    }
    picture::Made { width: w, height: h, planes: planes.into_iter().map(|p| (p, 1, 1, 12, false)).collect() }
}
#[test]
fn decibels_are_kept() {
    let mut low = vec![];
    for (name, m, was) in [
        ("made", picture::make(1998, 1080, 3, 12, false, (1, 1), 7), [[36.34, 45.20, 71.36, 77.48], [35.84, 43.14, 68.82, 77.48]]),
        ("scene", scene(1998, 1080, 5), [[47.44, 50.63, 64.84, 73.27], [47.19, 50.05, 62.56, 73.27]]),
    ] {
        for (ht, was) in [false, true].into_iter().zip(was) {
            for (rate, was) in [50e6, 100e6, 250e6, 400e6].into_iter().zip(was) {
                let p = profile::Profile::Imf { size: 2, reversible: false, main: 6, sub: 4 };
                let mut s = p.settings(m.width, m.height, 24.0, Some(rate)).unwrap();
                if ht {
                    s.ht = true;
                    s.rsiz |= 0x4000;
                }
                let d = encode(&m.picture(), &s).unwrap();
                let back: Vec<Vec<i32>> = decode(&d, &Options::default()).unwrap().components.into_iter().map(|c| c.data).collect();
                let db = picture::psnr(&back, &m.components(), 12);
                println!(
                    "{name}, {}, {} Mbit/s: {} of {} bytes, {db:.2} dB, was {was:.2}",
                    if ht { "HT" } else { "Part 1" },
                    rate / 1e6,
                    d.len(),
                    s.budget.unwrap()
                );
                assert!(d.len() <= s.budget.unwrap());
                if db < was - 0.1 {
                    low.push(format!("{name}, HT {ht}, {rate}: {db:.2} for {was:.2}"));
                }
            }
        }
    }
    assert!(low.is_empty(), "{low:#?}");
}
