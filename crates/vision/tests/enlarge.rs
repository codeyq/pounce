//! A photograph with twice as many pixels each way: nearer to the one that had them than what lies smoothly between the pixels, as light as it was, and without seams.
use half::f16;
use pn_media::Light;
use pn_vision::enlarge::enlarge;

/// Light of a place of 0..1 across: branches, a fence, leaves, letters.
fn scene(x: f64, y: f64) -> [f64; 3] {
    let line = |d: f64, w: f64| d.abs() < w;
    let mut c = [0.32 + 0.2 * y, 0.4 + 0.1 * y, 0.55];
    for k in 0..14 {
        let a = 0.35 + k as f64 * 0.21;
        let d = (x - 0.07 * k as f64) * a.sin() - (y - 0.3) * a.cos();
        if line(d, 0.0016 + 0.0004 * (k % 5) as f64) { c = [0.05, 0.035, 0.02] }
    }
    if y > 0.62 && line((x * 40.0).fract() - 0.5, 0.17) { c = [0.5, 0.45, 0.36] }
    let (u, v) = ((x * 16.0).fract() - 0.5, (y * 16.0).fract() - 0.5);
    if y < 0.25 && u * u * 2.0 + v * v < 0.1 && u.abs() > 0.03 { c = [0.1, 0.22, 0.05] }
    if x > 0.6 && (0.35..0.55).contains(&y) && (u.hypot(v) - 0.28).abs() < 0.06 { c = [0.9, 0.88, 0.85] }
    c
}
const W: usize = 760;
const H: usize = 500;
/// `n` pixels across, each the light of its place.
fn photo(w: usize, h: usize) -> Light {
    const S: usize = 6;
    let px = (0..w * h).map(|i| {
        let mut s = [0.0; 3];
        for k in 0..S * S {
            let c = scene(((i % w) as f64 + ((k % S) as f64 + 0.5) / S as f64) / w as f64, ((i / w) as f64 + ((k / S) as f64 + 0.5) / S as f64) / w as f64);
            (0..3).for_each(|j| s[j] += c[j] / (S * S) as f64)
        }
        s.map(|v| f16::from_f64(v * 0.6))
    });
    Light { w, h, px: px.collect(), full: 1.0, kelvin: 5500.0, tint: 0.0 }
}
/// What half as many pixels catch of it, through a lens that is a little soft.
fn caught(l: &Light) -> Light {
    let k: Vec<f64> = (-3..=3).map(|d| (-0.5 * (d as f64 / 0.65).powi(2)).exp()).collect();
    let sum: f64 = k.iter().sum();
    let at = |x: i64, y: i64, c: usize| l.px[y.clamp(0, l.h as i64 - 1) as usize * l.w + x.clamp(0, l.w as i64 - 1) as usize][c].to_f64();
    let soft = |x: i64, y: i64, c: usize| (0..49).map(|i| k[i % 7] * k[i / 7] * at(x + i as i64 % 7 - 3, y + i as i64 / 7 - 3, c)).sum::<f64>() / (sum * sum);
    let (w, h) = (l.w / 2, l.h / 2);
    let px = (0..w * h).map(|i| std::array::from_fn(|c| { let (x, y) = ((i % w * 2) as i64, (i / w * 2) as i64); f16::from_f64((soft(x, y, c) + soft(x + 1, y, c) + soft(x, y + 1, c) + soft(x + 1, y + 1, c)) / 4.0) }));
    Light { w, h, px: px.collect(), ..l.clone() }
}
fn code(v: f16) -> f64 {
    pn_color::Transfer::Srgb.encode(v.to_f64())
}
/// How far it is from the other, in codes of a display.
fn off(a: &Light, b: &Light) -> f64 {
    let (mut s, mut n) = (0.0, 0.0);
    for y in 8..a.h - 8 {
        for x in 8..a.w - 8 {
            s += (0..3).map(|c| (code(a.px[y * a.w + x][c]) - code(b.px[y * a.w + x][c])).powi(2)).sum::<f64>();
            n += 3.0
        }
    }
    f64::sqrt(s / n)
}
/// What lies smoothly between its pixels (Keys, a = -1/2).
fn cubic(l: &Light) -> Light {
    let k = [-0.0703125, 0.8671875, 0.2265625, -0.0234375];
    let at = |x: i64, y: i64, c: usize| code(l.px[y.clamp(0, l.h as i64 - 1) as usize * l.w + x.clamp(0, l.w as i64 - 1) as usize][c]);
    let px = (0..l.w * l.h * 4).map(|i| {
        let (x, y) = ((i % (l.w * 2)) as i64, (i / (l.w * 2)) as i64);
        let (gx, gy) = (if x % 2 == 0 { -1 } else { 1 }, if y % 2 == 0 { -1 } else { 1 });
        std::array::from_fn(|c| {
            let v: f64 = (0..16).map(|j| k[j % 4] * k[j / 4] * at(x / 2 + (j as i64 % 4 - 1) * gx, y / 2 + (j as i64 / 4 - 1) * gy, c)).sum();
            f16::from_f64(pn_color::Transfer::Srgb.decode(v.max(0.0)))
        })
    });
    Light { w: l.w * 2, h: l.h * 2, px: px.collect(), ..l.clone() }
}
#[test]
fn twice_as_many_pixels_show_more() {
    let truth = photo(W * 2, H * 2);
    let small = caught(&truth);
    let l = enlarge(&small, &|_| true).unwrap();
    assert_eq!((l.w, l.h, l.px.len()), (W * 2, H * 2, W * H * 4));
    let (a, b) = (off(&l, &truth), off(&cubic(&small), &truth));
    println!("off {a:.4}, a cubic {b:.4}: {:.2} dB nearer", 20.0 * (b / a).log10());
    assert!(a < b * 0.85, "{a} {b}");
    // as light as it was, everywhere
    for c in 0..3 {
        let mean = |l: &Light| l.px.iter().map(|p| p[c].to_f64()).sum::<f64>() / l.px.len() as f64;
        assert!((mean(&l) / mean(&small) - 1.0).abs() < 0.01, "{c}: {} {}", mean(&l), mean(&small));
    }
    // a part of it alone is that part: where the pieces meet that it is made of, nothing is seen
    let (x0, y0, w, h) = (170, 90, W - 170, H - 90);
    let part = Light { w, h, px: (0..w * h).map(|i| small.px[(i / w + y0) * W + i % w + x0]).collect(), ..small.clone() };
    let p = enlarge(&part, &|_| true).unwrap();
    let mut most = 0f64;
    for y in 40..h * 2 - 40 {
        for x in 40..w * 2 - 40 {
            let (a, b) = (p.px[y * w * 2 + x], l.px[(y + y0 * 2) * W * 2 + x + x0 * 2]);
            most = (0..3).fold(most, |m, c| m.max((code(a[c]) - code(b[c])).abs()))
        }
    }
    println!("at a seam {most:.4}");
    assert!(most < 0.012, "{most}");
    assert!(enlarge(&small, &|x| x < 0.1).is_err(), "it can be stopped");
}
