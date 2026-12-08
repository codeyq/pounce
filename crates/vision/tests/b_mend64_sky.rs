//! b-mend64, fx-sky ("sky IoU >= 0.95 on fixtures"): fronts that the sun shines on are no sky; the sky around a low sun is, whatever stands before it. (How pictures are drawn and
//! measured is judge 47a's.)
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
            let g = |k: u64| (hash(i as i64, j as i64, 191 + k) - 0.5) * 0.02;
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
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/scratch/b_mend64/sky");
    let _ = std::fs::create_dir_all(dir);
    let rgb: Vec<u8> = (0..h).flat_map(|y| p.bgra[y * w * 4..(y + 1) * w * 4].chunks(4).flat_map(|c| [c[2], c[1], c[0]]).chain((0..w).flat_map(|x| [m.v[y * w + x]; 3]).collect::<Vec<_>>()).collect::<Vec<u8>>()).collect();
    let _ = std::fs::write(format!("{dir}/{}.png", name.replace(' ', "-")), pn_vision::synth::png(w * 2, h, &rgb));
    let k = both / f64::max(any, 1.0);
    println!("{name}: IoU {k:.3}");
    k
}
const WIDE: (usize, usize) = (480, 270);
fn day(x: f64, y: f64) -> C {
    mix(mix([0.2, 0.4, 0.78], [0.68, 0.82, 0.94], y * 1.2), [0.95, 0.95, 0.96], ((fbm(x * 2.5, y * 5.0, 3) - 0.5) * 3.0).clamp(0.0, 0.9))
}
fn field(x: f64, y: f64, s: u64) -> C {
    let g = 0.14 + 0.26 * fbm(x * 40.0, y * 60.0, s);
    [g * 0.75, g, g * 0.45]
}
/// A wall of plaster: the light falls off along it, stains, a grain as large as the hand, joints.
fn plaster(x: f64, y: f64, c: C, s: u64) -> C {
    let k = 0.82 + 0.22 * fbm(x * 7.0, y * 7.0, s) + 0.16 * (noise(x * 140.0, y * 140.0, s + 9) - 0.5) - 0.12 * y + if (y * 18.0).fract() < 0.06 { -0.1 } else { 0.0 };
    c.map(|v| v * k)
}
fn all_reach(all: &[(&str, f64)]) {
    let low: Vec<_> = all.iter().filter(|r| r.1 < 0.95).collect();
    assert!(low.is_empty(), "below 0.95: {low:?}");
}
fn street(x: f64, y: f64) -> C {
    let g = 0.28 + 0.1 * noise(x * 40.0, y * 40.0, 61);
    [g, g, g * 1.02]
}
/// A wall with rows of windows, so many across and down.
fn wall(x: f64, y: f64, c: C, (across, down): (f64, f64), s: u64) -> C {
    let w = ((x * across).rem_euclid(1.0) - 0.5).abs() < 0.22 && ((y * down).rem_euclid(1.0) - 0.5).abs() < 0.28;
    if w { let g = 0.16 + 0.06 * noise(x * 30.0, y * 30.0, s + 5); [g, g * 1.1, g * 1.25] } else { plaster(x, y, c, s) }
}
#[test]
fn fronts_in_the_sun_are_none() {
    let clear = |y: f64| mix([0.25, 0.45, 0.82], [0.62, 0.78, 0.94], y * 1.3);
    all_reach(&[
        ("bricks under a clear sky", iou("bricks under a clear sky", (270, 480), &|x, y| if y > 0.82 { (street(x, y), false) } else if x > 0.3 + 0.1 * y { (wall(x, y, [0.78, 0.5, 0.4], (14.0, 11.0), 62), false) } else { (clear(y), true) })),
        ("a yellow house under clouds", iou("a yellow house under clouds", WIDE, &|x, y| if y > 0.8 { (street(x, y), false) } else if x < 0.75 && y > 0.06 { (wall(x, y, [0.92, 0.8, 0.5], (9.0, 8.0), 63), false) } else { (day(x, y * 0.7), true) })),
        ("a lane between two fronts", iou("a lane between two fronts", (270, 480), &|x, y| {
            if y > 0.85 { (street(x, y), false) } else if x < 0.2 - 0.05 * y { (wall(x, y, [0.85, 0.6, 0.5], (18.0, 13.0), 64), false) } else if x > 0.38 + 0.04 * y { (wall(x, y, [0.8, 0.74, 0.6], (20.0, 14.0), 65), false) } else { (mix(day(x, y * 0.5), [0.8, 0.86, 0.93], 0.3), true) }
        })),
    ]);
}
#[test]
fn the_sky_around_a_low_sun_is() {
    let sun = |x: f64, y: f64, at: f64| { let d = ((x - at).powi(2) + ((y - 0.5) * 1.1).powi(2)).sqrt(); mix(mix([0.3, 0.35, 0.6], [0.9, 0.62, 0.48], y * 1.3), [1.0, 0.88, 0.55], (1.0 - d / 0.45).clamp(0.0, 1.0)) };
    all_reach(&[
        ("a truss before the sun", iou("a truss before the sun", WIDE, &|x, y| {
            let deck = (y - 0.45).abs() < 0.2;
            let bar = deck && (((y - 0.45).abs() - 0.2).abs() < 0.012 || (x * 6.0).rem_euclid(1.0) < 0.06 || ((x * 6.0).rem_euclid(1.0) - (y - 0.25) / 0.4).abs() < 0.05);
            if y > 0.75 { (field(x, y, 71), false) } else if bar { ([0.07, 0.06, 0.07], false) } else { (sun(x, y, 0.9), true) }
        })),
        ("lanterns before the sun", iou("lanterns before the sun", WIDE, &|x, y| {
            let (u, v) = ((x * 11.0).rem_euclid(1.0) - 0.5, (y * 9.0).rem_euclid(1.0) - 0.5);
            let lantern = x > 0.8 && y > 0.1 && y < 0.6 && u * u + v * v < 0.05;
            if y > 0.75 { (field(x, y, 72), false) } else if lantern { ([0.12, 0.08, 0.08], false) } else { (sun(x, y, 1.25), true) }
        })),
        ("scaffolding at the left", iou("scaffolding at the left", WIDE, &|x, y| {
            let bar = x < 0.8 && y > 0.1 && ((x * 8.0).fract() < 0.07 || (y * 7.0).fract() < 0.07);
            if y > 0.7 { (field(x, y, 73), false) } else if bar { ([0.09, 0.08, 0.09], false) } else { (sun(x, y, 0.35), true) }
        })),
    ]);
}
