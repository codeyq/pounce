//! b-parts7, fx-sky ("sky IoU >= 0.95 on fixtures"): white skies over snow, glass fronts that show the sky, and what they must not be taken for: fences, branches and lattices before the
//! sky, whose gaps are sky. None of these is what the rules were made on (judge18 `skies_drawn_otherwise` has those).
use pn_vision::frames::Picture;
use pn_vision::mask::Mask;
use pn_vision::sky;

fn hash(x: i64, y: i64, s: u64) -> f64 {
    let mut v = (x as u64).wrapping_mul(0xD6E8_FEB8_6659_FD93) ^ (y as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ s.wrapping_mul(0xA076_1D64_78BD_642F);
    v ^= v >> 31;
    v = v.wrapping_mul(0x94D0_49BB_1331_11EB);
    v ^= v >> 29;
    (v & 0xffff) as f64 / 65535.0
}
fn noise(x: f64, y: f64, s: u64) -> f64 {
    let (i, j) = (x.floor(), y.floor());
    let f = |t: f64| t * t * (3.0 - 2.0 * t);
    let (u, v) = (f(x - i), f(y - j));
    let h = |a: i64, b: i64| hash(i as i64 + a, j as i64 + b, s);
    (h(0, 0) * (1.0 - u) + h(1, 0) * u) * (1.0 - v) + (h(0, 1) * (1.0 - u) + h(1, 1) * u) * v
}
type C = [f64; 3];
fn mix(a: C, b: C, t: f64) -> C {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t.clamp(0.0, 1.0))
}
fn finished(p: &Picture) -> Mask {
    let raw = sky::mask(p);
    let plate = pn_vision::mask::Plate::new(p).unwrap();
    pn_vision::mask::finish(&plate, &raw, &[], 0.0, true).unwrap()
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
            let g = |k: u64| (hash(i as i64, j as i64, 91 + k) - 0.5) * 0.02;
            bgra.extend([c[2] + g(1), c[1] + g(2), c[0] + g(3), 1.0].map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8));
            t.push(s > 0.5)
        }
    }
    let p = Picture { w: w as u32, h: h as u32, bgra };
    let m = finished(&p);
    let (mut both, mut any) = (0.0, 0.0);
    for (a, b) in m.v.iter().zip(&t) {
        both += (*a > 127 && *b) as u8 as f64;
        any += (*a > 127 || *b) as u8 as f64
    }
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/scratch/b-parts7-sky");
    let _ = std::fs::create_dir_all(dir);
    let rgb: Vec<u8> = (0..h).flat_map(|y| p.bgra[y * w * 4..(y + 1) * w * 4].chunks(4).flat_map(|c| [c[2], c[1], c[0]]).chain((0..w).flat_map(|x| [m.v[y * w + x]; 3]).collect::<Vec<_>>()).collect::<Vec<_>>()).collect();
    let _ = std::fs::write(format!("{dir}/{}.png", name.replace(' ', "-")), pn_vision::synth::png(w * 2, h, &rgb));
    let k = both / f64::max(any, 1.0);
    println!("{name}: IoU {k:.3}");
    k
}
const WIDE: (usize, usize) = (480, 270);
fn day(y: f64) -> C {
    mix([0.22, 0.42, 0.8], [0.66, 0.8, 0.93], y * 1.3)
}
fn ground(x: f64, y: f64, s: u64) -> C {
    let g = 0.2 + 0.2 * noise(x * 40.0, y * 50.0, s);
    [g, g * 0.95, g * 0.8]
}
#[track_caller]
fn all_reach(rows: &[(&str, f64)]) {
    let low: Vec<_> = rows.iter().filter(|r| r.1 < 0.95).collect();
    assert!(low.is_empty(), "below 0.95: {low:?}");
}
/// A white or grey sky over snow, hardly told from it by its colours: a hill, trees before it, a slope, a fog bank of a sky that is darker than the snow.
#[test]
fn white_skies_over_snow() {
    let snow = |x: f64, y: f64, s: u64| -> C { let g = 0.94 - 0.06 * y + 0.02 * noise(x * 9.0, y * 18.0, s); [g, g, g + 0.03] };
    let white = |x: f64, y: f64, l: f64, s: u64| -> C { let g = l + 0.03 * noise(x * 3.0, y * 5.0, s); [g, g, g + 0.015] };
    all_reach(&[
        ("a hill of snow", iou("a hill of snow", WIDE, &|x, y| if y < 0.58 - 0.2 * (-((x - 1.1) / 0.5).powi(2)).exp() { (white(x, y, 0.85, 3), true) } else if noise(x * 18.0, y * 18.0, 5) > 0.78 { ([0.22, 0.2, 0.2], false) } else { (snow(x, y, 4), false) })),
        ("trees in the snow", iou("trees in the snow", WIDE, &|x, y| {
            let tree = (0..9).any(|k| { let cx = 0.1 + 0.2 * k as f64 + 0.05 * hash(k, 0, 3); let top = 0.35 + 0.15 * hash(k, 1, 3); let t = (y - top) / (0.68 - top); t > 0.0 && t < 1.0 && (x - cx).abs() < 0.055 * t });
            if tree { let g = 0.1 + 0.08 * noise(x * 60.0, y * 60.0, 9); ([g * 0.8, g, g * 0.8], false) } else if y < 0.62 { (white(x, y, 0.86, 7), true) } else { (snow(x, y, 8), false) }
        })),
        ("a grey sky over bright snow", iou("a grey sky over bright snow", WIDE, &|x, y| if y < 0.5 + 0.12 * (x - 0.9) { (white(x, y, 0.72, 13), true) } else if noise(x * 14.0, y * 30.0, 15) > 0.82 { ([0.3, 0.28, 0.27], false) } else { (snow(x, y, 14), false) })),
        ("an upright one", iou("an upright one", (270, 480), &|x, y| if y < 0.55 + 0.05 * (x * 9.0).sin() { (white(x, y, 0.87, 23), true) } else if noise(x * 30.0, y * 30.0, 25) > 0.75 { ([0.2, 0.2, 0.22], false) } else { (snow(x, y, 24), false) })),
    ]);
}
/// Glass that shows the sky, of other sizes, with other lines, before a sky of another colour: it is none.
#[test]
fn glass_that_shows_the_sky() {
    let panes = |x: f64, y: f64, a: f64, b: f64| (x / a).rem_euclid(1.0) < 0.07 || (y / b).rem_euclid(1.0) < 0.07;
    let dusk = |y: f64| mix([0.2, 0.22, 0.45], [0.95, 0.65, 0.4], y * 1.5);
    all_reach(&[
        ("a tower at the side", iou("a tower at the side", WIDE, &|x, y| if x > 1.2 && y > 0.12 { (if panes(x, y, 0.09, 0.1) { [0.2, 0.22, 0.25] } else { mix(day(0.75 - 0.6 * y), [0.2, 0.25, 0.3], 0.3) }, false) } else if y < 0.8 { (day(y), true) } else { (ground(x, y, 3), false) })),
        ("a low front at dusk", iou("a low front at dusk", WIDE, &|x, y| if (x - 0.8).abs() < 0.5 && y > 0.42 { (if panes(x, y, 0.125, 0.11) { [0.1, 0.1, 0.12] } else { mix(dusk(0.15 + 0.2 * y), [0.1, 0.1, 0.12], 0.2) }, false) } else if y < 0.78 { (dusk(y), true) } else { (ground(x, y, 5).map(|v| v * 0.4), false) })),
        ("two towers", iou("two towers", WIDE, &|x, y| if ((x - 0.4).abs() < 0.16 && y > 0.2) || ((x - 1.35).abs() < 0.2 && y > 0.3) { (if panes(x, y, 0.08, 0.085) { [0.3, 0.3, 0.33] } else { mix(day(1.0 - y), [0.55, 0.6, 0.65], 0.35) }, false) } else if y < 0.85 { (day(y), true) } else { (ground(x, y, 7), false) })),
    ]);
}
/// What shows between bars, wires, twigs and leaves is sky, however many lines there are before it.
#[test]
fn gaps_in_what_stands_before_it_are_sky() {
    all_reach(&[
        ("a lattice", iou("a lattice", WIDE, &|x, y| { let bar = (x * 7.0).rem_euclid(1.0) < 0.06 || (y * 7.0).rem_euclid(1.0) < 0.06; if bar && x > 0.5 && x < 1.5 { ([0.15, 0.15, 0.16], false) } else if y < 0.8 { (day(y), true) } else { (ground(x, y, 11), false) } })),
        ("a frame of steel", iou("a frame of steel", WIDE, &|x, y| { let bar = [0.3, 0.6, 0.9, 1.2, 1.5].iter().any(|c| (x - c).abs() < 0.008) || [0.2, 0.4, 0.6].iter().any(|c| (y - c).abs() < 0.008); if bar && y > 0.19 { ([0.25, 0.2, 0.18], false) } else if y < 0.75 { (day(y), true) } else { (ground(x, y, 13), false) } })),
        ("twigs", iou("twigs", WIDE, &|x, y| { let twig = (0..14).any(|k| { let a = 0.4 + 0.18 * k as f64; let (dx, dy) = (x - 0.2 - 0.1 * k as f64, y - 0.75); let n = -dx * a.sin() - dy * a.cos(); let t = dx * a.cos() - dy * a.sin(); t > 0.0 && t < 0.6 && n.abs() < 0.004 }); if twig { ([0.12, 0.1, 0.08], false) } else if y < 0.75 { (day(y), true) } else { (ground(x, y, 17), false) } })),
    ]);
}
/// A picture without sky has none: walls of tiles.
#[test]
fn where_there_is_none_there_is_none() {
    for (name, f) in [
        ("tiles", Box::new(|x: f64, y: f64| -> C { if (x * 9.0).rem_euclid(1.0) < 0.06 || (y * 9.0).rem_euclid(1.0) < 0.06 { [0.4, 0.4, 0.4] } else { let g = 0.75 + 0.05 * hash((x * 9.0) as i64, (y * 9.0) as i64, 5); [g, g * 0.97, g * 0.92] } }) as Box<dyn Fn(f64, f64) -> C>),
        ("tiles of a bath", Box::new(|x: f64, y: f64| -> C { if (x * 12.0).rem_euclid(1.0) < 0.08 || (y * 12.0).rem_euclid(1.0) < 0.08 { [0.75, 0.77, 0.8] } else { let g = hash((x * 12.0) as i64, (y * 12.0) as i64, 9); [0.3 + 0.1 * g, 0.5 + 0.1 * g, 0.65 + 0.1 * g] } })),
    ] {
        let (w, h) = WIDE;
        let bgra = (0..w * h).flat_map(|i| { let c = f(((i % w) as f64 + 0.5) / h as f64, ((i / w) as f64 + 0.5) / h as f64); [c[2], c[1], c[0], 1.0].map(|v| (v * 255.0) as u8) }).collect();
        let m = sky::mask(&Picture { w: w as u32, h: h as u32, bgra });
        let share = m.v.iter().filter(|v| **v > 127).count() as f64 / m.v.len() as f64;
        println!("{name}: {share:.3}");
        assert!(share < 0.02, "{name}: {share}");
    }
}
