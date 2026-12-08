//! b-mend66, fx-sky: what `sky/parts.rs` takes out of the sky, and what it has to leave. (How pictures are drawn and measured is the judges'.)
//! The numbers of the rules were found on some of these too: red bricks, the corner of a tower, the gable, ochre walls, the cliff, smooth walls, shutters, awnings, blinds, the window with panes,
//! the contrail. All others were drawn when the rule was there, and are measured as they came.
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
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/scratch/b_mend66/sky");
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
/// Walls in the sun without a window, rough and smooth, from the upper edge or below it, on either side: none of the sky.
#[test]
fn walls_without_windows() {
    all_reach(&[
        ("a wall of red bricks", iou("a wall of red bricks", TALL, &|x, y| if y > 0.88 { (grass(x, y, 11), false) } else if x < 0.26 - 0.05 * y { (stones(x, y, [0.82, 0.52, 0.4], (16.0, 34.0), 12), false) } else { (blue(y), true) })),
        ("the corner of a tower", iou("the corner of a tower", WIDE, &|x, y| if y > 0.9 { (grass(x, y, 13), false) } else if x > 0.5 && x < 1.1 { (stones(x, y, [0.88, 0.8, 0.66], (11.0, 18.0), 14).map(|v| v * if x > 0.85 { 0.82 } else { 1.0 }), false) } else { (blue(y * 0.8), true) })),
        ("a yellow gable", iou("a yellow gable", WIDE, &|x, y| if y > 0.86 { (grass(x, y, 15), false) } else if x > 0.7 && y > 0.05 + 0.5 * (x - 1.3).abs() { (stones(x, y, [0.95, 0.82, 0.48], (3.0, 9.0), 16), false) } else { (blue(y), true) })),
        ("a lane of ochre walls", iou("a lane of ochre walls", TALL, &|x, y| if y > 0.86 { (grass(x, y, 111).map(|v| v * 0.9 + 0.1), false) } else if x < 0.17 - 0.06 * y || x > 0.4 + 0.05 * y { (plaster(x, y, [0.86, 0.66, 0.4], 112), false) } else { (blue(y * 0.7), true) })),
        ("a terracotta wall under clouds", iou("a terracotta wall under clouds", WIDE, &|x, y| if y > 0.88 { (grass(x, y, 115), false) } else if x < 0.7 + 0.02 * y { (plaster(x, y, [0.85, 0.5, 0.36], 116), false) } else { (clouds(x, y, 117), true) })),
        ("pink plaster", iou("pink plaster", (360, 270), &|x, y| if y > 0.9 { (grass(x, y, 120), false) } else if x > 0.55 { (plaster(x, y, [0.95, 0.75, 0.7], 121), false) } else { (blue(y), true) })),
        ("a sandstone cliff", iou("a sandstone cliff", WIDE, &|x, y| if y > 0.92 { (grass(x, y, 125), false) } else if x > 0.95 + 0.1 * fbm(x * 0.1, y * 5.0, 126) { let k = 0.7 + 0.5 * fbm(x * 8.0, y * 3.0, 127); ([0.85 * k, 0.6 * k, 0.4 * k], false) } else { (blue(y), true) })),
        ("a peach wall that leans", iou("a peach wall that leans", TALL, &|x, y| if y > 0.92 { (grass(x, y, 614), false) } else if x < 0.12 + 0.22 * y { (plaster(x, y, [0.98, 0.8, 0.66], 615), false) } else { (blue(y * 1.1), true) })),
        ("the end of a block", iou("the end of a block", WIDE, &|x, y| if y > 0.8 { (leaves(x, y, 616), false) } else if x > 0.62 && x < 1.12 && y > 0.1 { (stones(x, y, [0.84, 0.76, 0.6], (6.0, 12.0), 617), false) } else { (mix(blue(y), [0.8, 0.86, 0.93], 0.35), true) })),
        ("a salmon house", iou("a salmon house", (360, 270), &|x, y| { let roof = y > 0.2 && y < 0.38 && (x - 0.8).abs() < 0.2 + 1.2 * (y - 0.2); if y > 0.82 { (grass(x, y, 618), false) } else if roof { (stones(x, y, [0.45, 0.22, 0.18], (30.0, 30.0), 619), false) } else if y >= 0.38 && (x - 0.8).abs() < 0.36 { (plaster(x, y, [0.95, 0.7, 0.58], 620), false) } else { (blue(y), true) } })),
        ("a canyon", iou("a canyon", TALL, &|x, y| { let k = 0.75 + 0.45 * fbm(x * 6.0, y * 14.0, 621); if y > 0.9 { (grass(x, y, 622), false) } else if x < 0.15 + 0.03 * fbm(y * 8.0, 0.0, 623) || x > 0.4 - 0.04 * fbm(y * 7.0, 2.0, 623) { ([0.8 * k, 0.48 * k, 0.3 * k], false) } else { (blue(y * 0.6), true) } })),
        ("between two smooth walls", iou("between two smooth walls", WIDE, &|x, y| if y > 0.88 { (grass(x, y, 17), false) } else if x < 0.68 - 0.06 * y { ([0.93, 0.76, 0.6].map(|v| v * (1.0 - 0.12 * y)), false) } else if x > 1.05 + 0.05 * y { ([0.9, 0.7, 0.5].map(|v| v * (1.0 - 0.1 * y)), false) } else { (blue(y), true) })),
    ]);
}
/// Shutters, awnings and blinds as light as clouds, on fronts under a sky that has none.
#[test]
fn light_things_on_a_front() {
    all_reach(&[
        ("white shutters", iou("white shutters", WIDE, &|x, y| {
            let s = ((x * 9.0).rem_euclid(1.0) - 0.5).abs() < 0.22 && ((y * 6.0).rem_euclid(1.0) - 0.5).abs() < 0.3;
            if y > 0.87 { (grass(x, y, 21), false) } else if x < 1.0 { (if s { let g = 0.86 + 0.06 * noise(x * 8.0, y * 60.0, 22); [g, g, g] } else { stones(x, y, [0.7, 0.42, 0.34], (14.0, 30.0), 23) }, false) } else { (blue(y), true) }
        })),
        ("awnings over balconies", iou("awnings over balconies", TALL, &|x, y| {
            let a = (y * 8.0).rem_euclid(1.0) < 0.35 && ((x * 8.0).rem_euclid(1.0) - 0.5).abs() < 0.36;
            if y > 0.9 { (grass(x, y, 24), false) } else if x > 0.2 && y > 0.04 { (if a { let g = 0.9 + 0.05 * noise(x * 50.0, y * 10.0, 25); [g, g * 0.97, g * 0.9] } else { stones(x, y, [0.62, 0.5, 0.42], (9.0, 24.0), 26) }, false) } else { (blue(y * 0.9), true) }
        })),
        ("yellow blinds on a grey front", iou("yellow blinds on a grey front", TALL, &|x, y| {
            let s = ((x * 11.0).rem_euclid(1.0) - 0.5).abs() < 0.28 && ((y * 12.0).rem_euclid(1.0) - 0.5).abs() < 0.25;
            if y > 0.9 { (grass(x, y, 122), false) } else if x < 0.36 { (if s { let g = 0.92 + 0.05 * noise(x * 8.0, y * 60.0, 123); [g, g * 0.9, g * 0.6] } else { plaster(x, y, [0.6, 0.58, 0.55], 124) }, false) } else { (blue(y), true) }
        })),
    ]);
}
/// Clouds that the evening sun shines on are sky, however warm they are and however sharp their edges; so is a bank of them that ends at a line.
#[test]
fn clouds_of_the_evening_are_sky() {
    all_reach(&[
        ("warm clouds in a blue sky", iou("warm clouds in a blue sky", WIDE, &|x, y| if y > 0.75 { (grass(x, y, 31).map(|v| v * 0.5), false) } else { (mix(mix([0.2, 0.3, 0.55], [0.75, 0.6, 0.55], y * 1.3), mix([0.98, 0.62, 0.42], [0.55, 0.35, 0.38], fbm(x * 5.0, y * 9.0, 33)), ((fbm(x * 2.2, y * 6.0, 32) - 0.5) * 14.0).clamp(0.0, 1.0)), true) })),
        ("a bank of clouds", iou("a bank of clouds", WIDE, &|x, y| if y > 0.8 - 0.03 * fbm(x * 8.0, 0.0, 34) { (leaves(x, y, 35), false) } else if y > 0.42 + 0.01 * noise(x * 4.0, 0.0, 36) { let g = 0.62 + 0.1 * fbm(x * 3.0, y * 7.0, 37); ([g, g * 0.98, g], true) } else { (blue(y), true) })),
        ("a contrail in the evening sun", iou("a contrail in the evening sun", WIDE, &|x, y| { let band = |a: f64, b: f64, r: f64| (y - a - b * x).abs() < r && x > 0.15 && x < 1.6; if y > 0.82 { (grass(x, y, 38).map(|v| v * 0.5), false) } else if band(0.02, 0.45, 0.07) { ([0.96, 0.66, 0.46].map(|v| v + 0.04 * (noise(x * 40.0, y * 40.0, 39) - 0.5)), true) } else { (mix([0.2, 0.3, 0.56], [0.7, 0.62, 0.6], y), true) } })),
    ]);
}
/// Lakes that show the sky, fields of snow, a white house and a van under trees: below the land there is no sky.
#[test]
fn below_the_land_there_is_none() {
    all_reach(&[
        ("a lake among hills", iou("a lake among hills", WIDE, &|x, y| {
            let hill = 0.4 - 0.09 * fbm(x * 3.0, 0.0, 41);
            if y < hill { (clouds(x, y, 42), true) } else if y < 0.46 { (leaves(x, y, 43).map(|v| v * 0.8 + 0.1), false) } else if y < 0.52 - 0.05 * fbm(x * 3.0, 3.0, 41) { (leaves(x, 0.92 - y, 43).map(|v| v * 0.7 + 0.06), false) } else if y < 0.8 { (clouds(x + 0.004 * (y * 130.0).sin(), 0.92 - y, 42).map(|v| v * 0.86 + 0.02), false) } else { (grass(x, y, 44), false) }
        })),
        ("an upright lake", iou("an upright lake", TALL, &|x, y| {
            if y < 0.36 - 0.03 * fbm(x * 14.0, 0.0, 45) { (mix(blue(y * 1.6), [0.8, 0.84, 0.9], 0.3), true) } else if y < 0.42 { (leaves(x, y, 46), false) } else if y < 0.74 { (mix(blue((0.8 - y) * 1.6), [0.8, 0.84, 0.9], 0.3).map(|v| v * 0.9), false) } else { (grass(x, y, 47), false) }
        })),
        ("a field of snow below a wood", iou("a field of snow below a wood", WIDE, &|x, y| {
            if y < 0.3 - 0.06 * fbm(x * 12.0, 0.0, 48) { let g = 0.84 + 0.04 * fbm(x * 2.0, y * 4.0, 49); ([g, g, g + 0.02], true) } else if y < 0.5 + 0.03 * fbm(x * 5.0, 2.0, 48) { (leaves(x, y, 50), false) } else { let g = 0.9 - 0.06 * (y - 0.5) + 0.03 * noise(x * 6.0, y * 12.0, 51); ([g, g, g + 0.015], false) }
        })),
        ("a white house under trees", iou("a white house under trees", WIDE, &|x, y| {
            let house = x > 0.3 && x < 0.85 && y > 0.42 && y < 0.68;
            if y < 0.22 - 0.05 * fbm(x * 9.0, 0.0, 52) { let g = 0.82 + 0.06 * fbm(x * 2.0, y * 5.0, 53); ([g, g, g + 0.02], true) } else if house { let g = 0.84 + 0.02 * noise(x * 5.0, y * 5.0, 54); ([g, g, g], false) } else if y < 0.68 { (leaves(x, y, 55), false) } else { (grass(x, y, 56), false) }
        })),
        ("a pond in a park", iou("a pond in a park", WIDE, &|x, y| { let pond = ((x - 0.9) / 0.6).powi(2) + ((y - 0.72) / 0.09).powi(2) < 1.0; if y < 0.3 - 0.08 * fbm(x * 7.0, 0.0, 131) { (clouds(x, y, 132), true) } else if pond { (clouds(x, 0.75 - y * 0.8, 133).map(|v| v * 0.9), false) } else if y < 0.55 { (leaves(x, y, 134), false) } else { (grass(x, y, 135), false) } })),
        ("a frozen river", iou("a frozen river", WIDE, &|x, y| if y < 0.35 - 0.1 * fbm(x * 4.0, 0.0, 136) { (blue(y * 1.5), true) } else if y < 0.45 + 0.05 * x { (leaves(x, y, 137), false) } else if y < 0.75 { let g = 0.86 + 0.06 * fbm(x * 4.0, y * 9.0, 138); ([g * 0.97, g * 0.99, g], false) } else { (leaves(x, y, 139), false) })),
        ("a still lake at dusk", iou("a still lake at dusk", WIDE, &|x, y| { let dusk = |v: f64| mix([0.3, 0.3, 0.5], [0.98, 0.7, 0.45], v * 2.2); if y < 0.42 - 0.04 * fbm(x * 9.0, 0.0, 140) { (dusk(y), true) } else if y < 0.47 { (leaves(x, y, 141).map(|v| v * 0.4), false) } else { (dusk(0.9 - y).map(|v| v * 0.88 + 0.02 * (noise(x * 15.0, y * 120.0, 142) - 0.5)), false) } })),
        ("a lake and a jetty", iou("a lake and a jetty", WIDE, &|x, y| { let jetty = y > 0.6 && (x - 0.9).abs() < 0.03 + 0.25 * (y - 0.6); if y < 0.45 - 0.05 * fbm(x * 4.0, 0.0, 631) { (clouds(x, y, 632), true) } else if y < 0.5 { (leaves(x, y, 633).map(|v| v + 0.08), false) } else if jetty { ([0.4, 0.33, 0.27], false) } else { (clouds(x, 1.0 - y, 632).map(|v| v * 0.82 + 0.01 * (y * 300.0).sin()), false) } })),
        ("a white van under trees", iou("a white van under trees", WIDE, &|x, y| { let van = x > 0.9 && x < 1.5 && y > 0.5 && y < 0.72; if y < 0.2 - 0.06 * fbm(x * 11.0, 0.0, 634) { (mix(blue(y), [0.9, 0.92, 0.95], 0.7), true) } else if van { let g = 0.9 - 0.1 * (y - 0.5); ([g, g, g * 1.01], false) } else if y < 0.66 { (leaves(x, y, 635), false) } else { ([0.32, 0.32, 0.33].map(|v| v + 0.06 * (noise(x * 90.0, y * 90.0, 636) - 0.5)), false) } })),
    ]);
}
/// Below what is no land there is: under the deck of a bridge from side to side, in the lower panes of a window.
#[test]
fn below_a_bridge_there_is() {
    all_reach(&[
        ("the deck of a bridge", iou("the deck of a bridge", WIDE, &|x, y| {
            let deck = y > 0.3 && y < 0.345;
            let pier = y > 0.3 && ((x - 0.4).abs() < 0.03 || (x - 1.35).abs() < 0.03);
            if deck || pier { let g = 0.3 + 0.05 * noise(x * 30.0, y * 30.0, 61); ([g, g, g * 0.97], false) } else if y > 0.78 - 0.04 * fbm(x * 6.0, 0.0, 62) { (leaves(x, y, 63), false) } else { (blue(0.25 + y * 0.5), true) }
        })),
        ("a window with panes", iou("a window with panes", TALL, &|x, y| {
            let bar = [0.06, 0.28, 0.5].iter().any(|c| (x - c).abs() < 0.02) || [0.08, 0.3, 0.52, 0.74].iter().any(|c| (y - c).abs() < 0.008);
            if bar || !(0.06..0.5).contains(&x) || !(0.08..0.74).contains(&y) { let g = 0.2 + 0.03 * noise(x * 12.0, y * 12.0, 64); ([g * 1.1, g, g * 0.9], false) } else if y > 0.66 { (leaves(x, y, 65), false) } else { (blue(y), true) }
        })),
    ]);
}
/// An even sky ends at the step: rocks with snow on them under white clouds, towns at night.
#[test]
fn an_even_sky_ends_at_the_step() {
    all_reach(&[
        ("snow on rocks under white clouds", iou("snow on rocks under white clouds", WIDE, &|x, y| {
            let ridge = 0.55 - 0.3 * fbm(x * 1.8, 0.0, 71);
            if y < ridge { let g = 0.74 + 0.1 * fbm(x * 1.5, y * 3.0, 72); ([g, g, g + 0.015], true) } else if fbm(x * 10.0, y * 14.0, 73) > 0.52 { let g = 0.3 + 0.12 * noise(x * 50.0, y * 50.0, 74); ([g, g * 0.98, g], false) } else { let g = 0.92 + 0.05 * (fbm(x * 18.0, y * 18.0, 75) - 0.5); ([g, g, g], false) }
        })),
        ("roofs at night", iou("roofs at night", WIDE, &|x, y| {
            let top = 0.55 - 0.18 * hash((x * 9.0).floor() as i64, 0, 76) + 0.4 * ((x * 9.0).fract() - 0.5).abs() / 9.0;
            if y < top { (mix([0.03, 0.04, 0.1], [0.2, 0.16, 0.18], y * 1.5), true) } else { let lit = hash((x * 50.0).floor() as i64, (y * 40.0).floor() as i64, 77) > 0.85; (if lit && y > top + 0.05 { [0.85, 0.7, 0.4] } else { [0.06, 0.055, 0.06] }, false) }
        })),
        ("snow and rocks 2", iou("snow and rocks 2", WIDE, &|x, y| { let ridge = 0.5 - 0.22 * fbm(x * 2.1, 0.0, 293); if y < ridge { let g = 0.77 + 0.12 * fbm(x * 2.0, y * 4.0, 294); ([g, g, g + 0.02], true) } else if fbm(x * 11.0, y * 11.0, 295) > 0.52 { let g = 0.3 + 0.1 * noise(x * 60.0, y * 60.0, 296); ([g, g, g * 1.05], false) } else { let g = 0.91 + 0.06 * (fbm(x * 20.0, y * 20.0, 297) - 0.5); ([g, g, g], false) } })),
        ("snow and rocks 3", iou("snow and rocks 3", WIDE, &|x, y| { let ridge = 0.4 - 0.15 * fbm(x * 3.0, 0.0, 393); if y < ridge { let g = 0.76 + 0.12 * fbm(x * 1.6, y * 3.5, 394); ([g, g, g + 0.02], true) } else if fbm(x * 14.0, y * 14.0, 395) > 0.49 { let g = 0.26 + 0.1 * noise(x * 60.0, y * 60.0, 396); ([g, g, g * 1.05], false) } else { let g = 0.91 + 0.07 * (fbm(x * 20.0, y * 20.0, 397) - 0.5); ([g, g, g], false) } })),
        ("snow and rocks 4", iou("snow and rocks 4", TALL, &|x, y| { let ridge = 0.42 - 0.18 * fbm(x * 5.0, 0.0, 493); if y < ridge { let g = 0.77 + 0.11 * fbm(x * 3.0, y * 4.0, 494); ([g, g, g + 0.02], true) } else if fbm(x * 18.0, y * 18.0, 495) > 0.5 { let g = 0.28 + 0.1 * noise(x * 90.0, y * 90.0, 496); ([g, g, g * 1.05], false) } else { let g = 0.91 + 0.07 * (fbm(x * 30.0, y * 30.0, 497) - 0.5); ([g, g, g], false) } })),
        ("a town at night 2", iou("a town at night 2", WIDE, &|x, y| { let top = 0.6 - 0.3 * hash((x * 11.0).floor() as i64, 0, 241); if y < top { (mix([0.02, 0.03, 0.08], [0.17, 0.14, 0.17], y * 1.4), true) } else { let lit = hash((x * 60.0).floor() as i64, (y * 50.0).floor() as i64, 242) > 0.78; (if lit { [0.9, 0.75, 0.45] } else { [0.05, 0.05, 0.06] }, false) } })),
        ("a town at night 3", iou("a town at night 3", WIDE, &|x, y| { let top = 0.48 - 0.2 * hash((x * 17.0).floor() as i64, 0, 341); if y < top { (mix([0.02, 0.02, 0.06], [0.14, 0.12, 0.13], y * 1.8), true) } else { let lit = hash((x * 80.0).floor() as i64, (y * 70.0).floor() as i64, 342) > 0.82; (if lit { [0.85, 0.8, 0.6] } else { [0.045, 0.05, 0.055] }, false) } })),
        ("a town at night 4", iou("a town at night 4", TALL, &|x, y| { let top = 0.5 - 0.2 * hash((x * 20.0).floor() as i64, 0, 441); if y < top { (mix([0.03, 0.03, 0.08], [0.16, 0.12, 0.14], y * 1.6), true) } else { let lit = hash((x * 90.0).floor() as i64, (y * 70.0).floor() as i64, 442) > 0.8; (if lit { [0.95, 0.75, 0.45] } else { [0.05, 0.05, 0.055] }, false) } })),
    ]);
}
/// What is said of every place of a picture, and what is left of it: `f` gives a colour and what is said. Shares of `of` that are still sky.
fn left(f: &dyn Fn(f64, f64) -> (C, f32), of: &[[f64; 4]]) -> Vec<f64> {
    let (w, h) = (224usize, 126usize);
    let at = |i: usize| ((i % w) as f64 + 0.5) / h as f64;
    let all: Vec<(C, f32)> = (0..w * h).map(|i| f(at(i), ((i / w) as f64 + 0.5) / h as f64)).collect();
    let bgra = all.iter().flat_map(|(c, _)| [c[2], c[1], c[0], 1.0].map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)).collect();
    let p = Picture { w: w as u32, h: h as u32, bgra };
    let mut said: Vec<f32> = all.iter().map(|x| x.1).collect();
    sky::parts::out(&p, &sky::look::small(&p), &mut said);
    of.iter()
        .map(|[x0, y0, x1, y1]| {
            let of: Vec<usize> = (0..w * h).filter(|i| { let (x, y) = (at(*i), ((i / w) as f64 + 0.5) / h as f64); x > *x0 && x < *x1 && y > *y0 && y < *y1 }).collect();
            of.iter().filter(|i| said[**i] > 0.5).count() as f64 / of.len() as f64
        })
        .collect()
}
/// Where nothing is sure there is no sky: a light roof among leaves of which three quarters is said. As much said of gaps between leaves beside a sure sky is sky, and so is a large even
/// sky of which no more is said; something white further down is none.
#[test]
fn where_nothing_is_sure_there_is_none() {
    let roof = |x: f64, y: f64| x > 0.7 && x < 1.1 && y > 0.2 && y < 0.35;
    let v = left(&|x, y| if roof(x, y) { ([0.8, 0.8, 0.79], 0.74) } else { (leaves(x, y, 91), 0.3) }, &[[0.7, 0.2, 1.1, 0.35], [0.0, 0.0, 1.8, 1.0]]);
    assert!(v[0] < 0.01 && v[1] < 0.001, "a roof: {v:?}");
    let gap = |x: f64, y: f64| (0.43..0.5).contains(&y) && (x * 5.0).fract() < 0.4;
    let house = |x: f64, y: f64| x > 1.0 && x < 1.3 && y > 0.7 && y < 0.85;
    let v = left(&|x, y| if y < 0.4 { (blue(y), 0.99) } else if gap(x, y) { (blue(y), 0.7) } else if house(x, y) { ([0.85, 0.85, 0.85], 0.75) } else { (leaves(x, y, 92), 0.1) }, &[[0.0, 0.0, 1.8, 0.39], [0.01, 0.44, 0.07, 0.49], [1.0, 0.7, 1.3, 0.85]]);
    assert!(v[0] > 0.99 && v[1] > 0.99 && v[2] < 0.01, "the sky, a gap, a house: {v:?}");
    let v = left(&|x, y| if y < 0.6 { (mix([0.1, 0.16, 0.14], [0.14, 0.18, 0.26], y), 0.72) } else { (grass(x, y, 93), 0.02) }, &[[0.0, 0.0, 1.8, 0.58]]);
    assert!(v[0] > 0.99, "a dark sky: {v:?}");
}
/// What lies along the lower edge and nowhere at the upper one is no sky; the same the other way up is.
#[test]
fn along_the_lower_edge_there_is_none() {
    let white = |x: f64, y: f64| { let g = 0.88 + 0.02 * noise(x * 3.0, y * 3.0, 94); [g, g, g + 0.01] };
    let v = left(&|x, y| if y > 0.6 { (white(x, y), 0.95) } else { (leaves(x, y, 95), 0.1) }, &[[0.0, 0.62, 1.8, 1.0]]);
    assert!(v[0] < 0.01, "{v:?}");
    let v = left(&|x, y| if y < 0.4 { (white(x, y), 0.95) } else { (leaves(x, y, 95), 0.1) }, &[[0.0, 0.0, 1.8, 0.38]]);
    assert!(v[0] > 0.99, "{v:?}");
}
