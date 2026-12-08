//! b-point2, fx-sky: by day what is dark and brown is no sky, and neither is what is cut out of the sky as with scissors (`sky/parts.rs`, `shade` and `built`). Pictures of either kind that
//! the rules were not set by, and skies that they must leave alone. (How they are drawn and measured is judge 51b's.)
#![allow(dead_code)]
use pn_vision::frames::Picture;
use pn_vision::mask::Mask;
use pn_vision::sky;

fn hash(x: i64, y: i64, s: u64) -> f64 {
    let mut v = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ s.wrapping_mul(0x1656_67B1_9E37_79F9);
    v ^= v >> 33;
    v = v.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    v ^= v >> 33;
    (v & 0xffff) as f64 / 65535.0
}
fn noise(x: f64, y: f64, s: u64) -> f64 {
    let (i, j) = (x.floor(), y.floor());
    let f = |t: f64| t * t * t * (t * (6.0 * t - 15.0) + 10.0);
    let (u, v) = (f(x - i), f(y - j));
    let h = |a: i64, b: i64| hash(i as i64 + a, j as i64 + b, s);
    (h(0, 0) * (1.0 - u) + h(1, 0) * u) * (1.0 - v) + (h(0, 1) * (1.0 - u) + h(1, 1) * u) * v
}
fn fbm(x: f64, y: f64, s: u64) -> f64 {
    (0..5).map(|k| noise(x * 2f64.powi(k), y * 2f64.powi(k), s + k as u64) * 0.5f64.powi(k + 1)).sum()
}
type C = [f64; 3];
fn mix(a: C, b: C, t: f64) -> C {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t.clamp(0.0, 1.0))
}
fn iou(name: &str, (w, h): (usize, usize), f: &dyn Fn(f64, f64) -> (C, bool)) -> f64 {
    let (mut bgra, mut t) = (vec![], vec![]);
    for j in 0..h {
        for i in 0..w {
            let (mut c, mut s) = ([0.0; 3], 0.0);
            for (a, b) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let (k, sky) = f((i as f64 + a) / h as f64, (j as f64 + b) / h as f64);
                (0..3).for_each(|q| c[q] += k[q] / 4.0);
                s += sky as u8 as f64 / 4.0
            }
            let g = |k: u64| (hash(i as i64, j as i64, 733 + k) - 0.5) * 0.02;
            bgra.extend([c[2] + g(1), c[1] + g(2), c[0] + g(3), 1.0].map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8));
            t.push(s > 0.5)
        }
    }
    let p = Picture { w: w as u32, h: h as u32, bgra };
    let raw = sky::mask(&p);
    let plate = pn_vision::mask::Plate::new(&p).unwrap();
    let m: Mask = pn_vision::mask::finish(&plate, &raw, &[], 0.0, true).unwrap();
    let (mut both, mut any) = (0.0, 0.0);
    for (a, b) in m.v.iter().zip(&t) {
        both += (*a > 127 && *b) as u8 as f64;
        any += (*a > 127 || *b) as u8 as f64
    }
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/scratch/b_point2/sky");
    let _ = std::fs::create_dir_all(dir);
    let rgb: Vec<u8> = (0..h).flat_map(|y| p.bgra[y * w * 4..(y + 1) * w * 4].chunks(4).flat_map(|c| [c[2], c[1], c[0]]).chain((0..w).flat_map(|x| [m.v[y * w + x]; 3]).collect::<Vec<_>>()).collect::<Vec<u8>>()).collect();
    let _ = std::fs::write(format!("{dir}/{}.png", name.replace(' ', "-")), pn_vision::synth::png(w * 2, h, &rgb));
    let k = both / f64::max(any, 1.0);
    println!("{name}: IoU {k:.3}");
    k
}
const WIDE: (usize, usize) = (480, 270);
const TALL: (usize, usize) = (270, 480);
fn all_reach(all: &[(&str, f64)]) {
    let low: Vec<_> = all.iter().filter(|r| r.1 < 0.95).collect();
    assert!(low.is_empty(), "below 0.95: {low:?}");
}
fn blue(y: f64) -> C {
    mix([0.18, 0.36, 0.72], [0.6, 0.76, 0.9], y * 1.2)
}
fn clouds(x: f64, y: f64, s: u64) -> C {
    mix(blue(y), [0.93, 0.93, 0.95], ((fbm(x * 3.0, y * 6.0, s) - 0.48) * 3.5).clamp(0.0, 0.95))
}
fn grass(x: f64, y: f64, s: u64) -> C {
    let g = 0.16 + 0.24 * fbm(x * 45.0, y * 70.0, s);
    [g * 0.8, g, g * 0.4]
}
fn leaves(x: f64, y: f64, s: u64) -> C {
    let g = 0.05 + 0.22 * noise(x * 55.0, y * 55.0, s) * (0.4 + fbm(x * 9.0, y * 9.0, s + 1));
    [g * 0.75, g, g * 0.5]
}
/// Stones with joints, each a little lighter or darker than the next.
fn stones(x: f64, y: f64, c: C, (across, down): (f64, f64), s: u64) -> C {
    let row = (y * down).floor();
    let u = x * across + 0.5 * row.rem_euclid(2.0);
    let joint = (u.fract() < 0.05) || ((y * down).fract() < 0.1);
    let k = 0.86 + 0.16 * hash(u.floor() as i64, row as i64, s) + 0.12 * (noise(x * 110.0, y * 110.0, s + 3) - 0.5) - if joint { 0.16 } else { 0.0 };
    c.map(|v| v * k)
}
/// Plaster: the light falls off along it, stains, a fine grain.
fn plaster(x: f64, y: f64, c: C, s: u64) -> C {
    let k = 0.84 + 0.18 * fbm(x * 5.0, y * 9.0, s) + 0.12 * (noise(x * 150.0, y * 150.0, s + 9) - 0.5) - 0.1 * y;
    c.map(|v| v * k)
}
fn hills(x: f64, at: f64, deep: f64, s: u64) -> f64 {
    at - deep * fbm(x * 3.0, 0.0, s)
}
fn dusk(y: f64) -> C {
    mix([0.22, 0.26, 0.45], [0.95, 0.6, 0.35], y * 1.5)
}
/// Dark things before a bright sky: an arbour, a black frame, a shed with a window, a cave of brown rock.
#[test]
fn what_is_dark_by_day_is_no_sky() {
    let wood = |x: f64, y: f64, s: u64| { let k = 0.6 + 0.5 * noise(x * 60.0, y * 8.0, s); [0.3 * k, 0.2 * k, 0.12 * k] };
    all_reach(&[
        ("an arbour", iou("an arbour", WIDE, &|x, y| { let beam = y < 0.16 || (y - 0.3).abs() < 0.03; let post = [0.1, 1.5].iter().any(|p| (x - p).abs() < 0.05); if beam || post { (wood(x, y, 3), false) } else if y > hills(x, 0.75, 0.1, 5) { (leaves(x, y, 6), false) } else { (clouds(x, y, 11), true) } })),
        ("a black frame", iou("a black frame", WIDE, &|x, y| { let pane = x > 0.35 && x < 1.5 && y > 0.12 && y < 0.8 && (x - 0.9).abs() > 0.02; if !pane { ([0.04, 0.04, 0.042], false) } else if y > hills(x, 0.66, 0.1, 8) { (grass(x, y, 9), false) } else { (blue(y), true) } })),
        ("a black barn", iou("a black barn", WIDE, &|x, y| { let door = x > 0.5 && x < 1.25 && y > 0.18; if !door { ([0.022, 0.022, 0.024], false) } else if y > hills(x, 0.64, 0.08, 12) { (grass(x, y, 13), false) } else { (blue(y), true) } })),
        ("out of a cave", iou("out of a cave", WIDE, &|x, y| { let d = ((x - 0.9) / 0.6).powi(2) + ((y - 0.62) / 0.5).powi(2) + 0.25 * (fbm(x * 5.0, y * 5.0, 14) - 0.5); if d > 1.0 { let g = 0.06 + 0.12 * fbm(x * 25.0, y * 25.0, 15); ([g, g * 0.78, g * 0.55], false) } else if y > hills(x, 0.72, 0.1, 16) { (grass(x, y, 17), false) } else { (clouds(x, y, 18), true) } })),
    ]);
}
/// Cloth before the sky: an umbrella in other colours, an awning.
#[test]
fn what_is_cut_out_of_the_sky_is_none() {
    all_reach(&[
        ("a yellow umbrella", iou("a yellow umbrella", WIDE, &|x, y| { let d = ((x - 0.7) / 0.45).powi(2) + ((y - 0.5) / 0.28).powi(2); let cloth = d < 1.0 && y < 0.5; if cloth { (if ((x - 0.7) * 9.0).floor() as i64 % 2 == 0 { [0.9, 0.72, 0.15] } else { [0.88, 0.88, 0.86] }, false) } else if (x - 0.7).abs() < 0.012 && y > 0.48 { ([0.35, 0.3, 0.25], false) } else if y > 0.8 { (grass(x, y, 22), false) } else { (blue(y), true) } })),
        ("two parasols", iou("two parasols", WIDE, &|x, y| { let of = |c: f64, t: f64| ((x - c) / 0.32).powi(2) + ((y - t) / 0.2).powi(2) < 1.0 && y < t; let a = of(0.5, 0.5); let b = of(1.3, 0.42); if a || b { (if (x * 10.0).floor() as i64 % 2 == 0 { [0.2, 0.35, 0.3] } else { [0.9, 0.9, 0.87] }, false) } else if y > 0.78 { let g = 0.72 + 0.1 * noise(x * 80.0, y * 80.0, 25); ([g, g * 0.9, g * 0.7], false) } else { (blue(y), true) } })),
    ]);
}
/// Skies that the rules leave alone: dusk, whose dark is blue and whose light is warm; dark clouds in a blue sky; clouds between towers.
#[test]
fn a_sky_stays_one() {
    let storm = |x: f64, y: f64| mix(blue(y), [0.2, 0.21, 0.23], ((fbm(x * 2.0, y * 4.0, 31) - 0.42) * 5.0).clamp(0.0, 1.0));
    all_reach(&[
        ("a deep dusk", iou("a deep dusk", WIDE, &|x, y| if y > hills(x, 0.8, 0.1, 30) { ([0.03, 0.03, 0.035], false) } else { (mix([0.05, 0.07, 0.2], [0.95, 0.55, 0.25], (y * 1.5 - 0.2).max(0.0)), true) })),
        ("dark clouds", iou("dark clouds", WIDE, &|x, y| if y > hills(x, 0.75, 0.1, 32) { (grass(x, y, 33), false) } else { (storm(x, y), true) })),
        ("clouds between towers", iou("clouds between towers", WIDE, &|x, y| { let tower = [0.35, 0.8, 1.3].iter().any(|c| (x - c).abs() < 0.12) && y > 0.1; if tower { (stones(x, y, [0.5, 0.48, 0.46], (14.0, 30.0), 34), false) } else if y > 0.85 { (stones(x, y, [0.4, 0.38, 0.36], (20.0, 40.0), 35), false) } else { (clouds(x, y, 36), true) } })),
    ]);
}
