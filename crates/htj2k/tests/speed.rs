//! Speed of decoding and encoding 64x64 code-blocks of a 12-bit picture after three levels of the 5/3 wavelet transform, one
//! thread. Not run by default: `cargo test --release -p pn-htj2k --test speed -- --ignored --nocapture`.

mod mini;

use mini::Rng;
use pn_htj2k::{Coded, Options, decode, encode_with};
use std::time::Instant;

/// 12-bit samples, level-shifted: light, edges, texture and the noise of a camera.
fn picture(w: usize, h: usize) -> Vec<i32> {
    let mut rng = Rng(42);
    let mut v = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f64 / w as f64, y as f64 / h as f64);
            let mut s = 0.2 + 0.5 * fx + 0.2 * (fy * 3.0).sin();
            s += 0.06 * ((x as f64 * 0.05).sin() * (y as f64 * 0.07).cos());
            s += 0.03 * ((x as f64 * 0.9 + y as f64 * 0.4).sin());
            if ((x / 97) + (y / 61)) % 3 == 0 {
                s += 0.12;
            }
            if (x as f64 - 0.3 * w as f64).hypot(y as f64 - 0.6 * h as f64) < 0.2 * h as f64 {
                s -= 0.15;
            }
            let noise = (rng.below(17) as f64 - 8.0) + (rng.below(9) as f64 - 4.0);
            v.push(((s * 4095.0 + noise).round().clamp(0.0, 4095.0)) as i32 - 2048);
        }
    }
    v
}

/// One level of the reversible 5/3 transform (T.800 F.3.8), in place on a `w` × `h` region of rows `stride` apart: low-pass to
/// the left/top half, high-pass to the right/bottom.
fn dwt53(a: &mut [i32], stride: usize, w: usize, h: usize) {
    let lift = |x: &mut Vec<i32>| {
        let n = x.len();
        let at = |x: &Vec<i32>, i: isize| {
            let i = if i < 0 {
                -i
            } else if i >= n as isize {
                2 * (n as isize - 1) - i
            } else {
                i
            };
            x[i as usize]
        };
        for i in (1..n).step_by(2) {
            x[i] -= (at(x, i as isize - 1) + at(x, i as isize + 1)).div_euclid(2);
        }
        for i in (0..n).step_by(2) {
            x[i] += (at(x, i as isize - 1) + at(x, i as isize + 1) + 2).div_euclid(4);
        }
        let lo: Vec<i32> = x.iter().step_by(2).copied().collect();
        let hi: Vec<i32> = x.iter().skip(1).step_by(2).copied().collect();
        *x = lo.into_iter().chain(hi).collect();
    };
    for y in 0..h {
        let mut r = a[y * stride..y * stride + w].to_vec();
        lift(&mut r);
        a[y * stride..y * stride + w].copy_from_slice(&r);
    }
    for x in 0..w {
        let mut c: Vec<i32> = (0..h).map(|y| a[y * stride + x]).collect();
        lift(&mut c);
        for y in 0..h {
            a[y * stride + x] = c[y];
        }
    }
}

#[test]
#[ignore]
fn speed() {
    let (w, h) = (1024, 1024);
    let mut a = picture(w, h);
    let (mut lw, mut lh) = (w, h);
    for _ in 0..3 {
        dwt53(&mut a, w, lw, lh);
        lw /= 2;
        lh /= 2;
    }
    // 64x64 code-blocks of every sub-band (they tile the transformed picture); Mb of a 12-bit picture: up to 12 + 2 bits of gain
    let mb = 14;
    let mut blocks = vec![];
    for by in (0..h).step_by(64) {
        for bx in (0..w).step_by(64) {
            let v: Vec<i32> = (0..64).flat_map(|y| a[(by + y) * w + bx..(by + y) * w + bx + 64].to_vec()).collect();
            blocks.push(v);
        }
    }
    let n = blocks.len() * 4096;
    // HTJ2K_SPEED_REPEAT=<n>: more rounds (to look at with a profiler)
    let reps = std::env::var("HTJ2K_SPEED_REPEAT").ok().and_then(|v| v.parse().ok()).unwrap_or(5);
    for (p, refine, what) in
        [(0u8, false, "lossless"), (3, false, "bit-planes 0..3 dropped"), (3, true, "cleanup, SigProp, MagRef; bit-planes 0..3 dropped")]
    {
        let mut coded = vec![];
        let mut best_enc = f64::MAX;
        for _ in 0..reps {
            let t = Instant::now();
            coded = blocks.iter().map(|v| encode_with(v, 64, 64, 64, mb, p, Options { refine, ..Default::default() })).collect::<Vec<_>>();
            best_enc = best_enc.min(t.elapsed().as_secs_f64());
        }
        let bytes: usize = coded.iter().map(|e| e.data.len()).sum();
        let mut out = vec![0i32; 4096];
        let mut best_dec = f64::MAX;
        for _ in 0..reps {
            let t = Instant::now();
            for e in &coded {
                let c =
                    Coded { data: &e.data, cleanup: e.cleanup, passes: e.passes, mb, zero: e.zero, width: 64, height: 64, causal: false };
                decode(&c, &mut out, 64).unwrap();
            }
            best_dec = best_dec.min(t.elapsed().as_secs_f64());
        }
        eprintln!(
            "{what}: {} blocks 64x64, {:.2} bits/sample; decode {:.0} Mpixel/s, encode {:.0} Mpixel/s",
            blocks.len(),
            bytes as f64 * 8.0 / n as f64,
            n as f64 / best_dec / 1e6,
            n as f64 / best_enc / 1e6
        );
        for (v, e) in blocks.iter().zip(&coded) {
            let c = Coded { data: &e.data, cleanup: e.cleanup, passes: e.passes, mb, zero: e.zero, width: 64, height: 64, causal: false };
            decode(&c, &mut out, 64).unwrap();
            assert!(refine || v.iter().zip(&out).all(|(&a, &b)| ((a.unsigned_abs() >> p) << p) as i32 * a.signum() == b));
        }
    }
}
