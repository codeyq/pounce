//! b-replay6, fx-sky: below something large the sky goes on (`sky/parts.rs`, `Slope`): a sky without clouds changes downwards, and what is seen of it below a roof, a bridge or a cliff changes on as it did above; water shows it the other
//! way round. All of these were drawn when the rule was there, and are measured as they came. (How pictures are drawn and measured is the judges'.)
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
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/scratch/b_replay6/sky");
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
/// The sky of an evening.
fn dusk(y: f64) -> C {
    mix([0.28, 0.3, 0.52], [0.98, 0.72, 0.5], y * 1.3)
}
fn concrete(x: f64, y: f64, g: f64, s: u64) -> C {
    let k = g + 0.06 * fbm(x * 14.0, y * 14.0, s);
    [k, k, k * 0.97]
}
/// Below roofs, decks and rock the sky goes on.
#[test]
fn below_something_large_there_is() {
    all_reach(&[
        ("a market hall in the evening", iou("a market hall in the evening", WIDE, &|x, y| {
            let roof = y > 0.2 - 0.06 * x && y < 0.36 - 0.06 * x;
            let post = [0.3, 0.8, 1.3].iter().any(|p| (x - p).abs() < 0.02) && y > 0.2;
            if y > 0.76 { (concrete(x, y, 0.3, 1), false) } else if roof { (concrete(x, y, 0.14, 2), false) } else if post { ([0.12, 0.1, 0.1], false) } else { (dusk(y), true) }
        })),
        ("a bridge of iron", iou("a bridge of iron", WIDE, &|x, y| {
            let deck = y > 0.24 && y < 0.42;
            let pier = [0.35, 1.2].iter().any(|p| (x - p).abs() < 0.06) && y >= 0.42;
            if y > 0.74 - 0.05 * fbm(x * 6.0, 0.0, 3) { (leaves(x, y, 4), false) } else if deck || pier { (concrete(x, y, 0.16, 5), false) } else { (blue(y), true) }
        })),
        ("an arch of rock", iou("an arch of rock", TALL, &|x, y| {
            let k = 0.7 + 0.5 * fbm(x * 9.0, y * 9.0, 6);
            let hole = ((x - 0.28) / 0.2).powi(2) + ((y - 0.62) / 0.16).powi(2) < 1.0;
            if y < 0.22 + 0.05 * fbm(x * 6.0, 0.0, 7) { (blue(y * 0.8), true) } else if hole && y < 0.7 { (blue(y * 0.8), true) } else { ([0.72 * k, 0.46 * k, 0.32 * k], false) }
        })),
        ("a gate", iou("a gate", WIDE, &|x, y| {
            let beam = (y > 0.12 && y < 0.2) || (y > 0.28 && y < 0.34 && x > 0.4 && x < 1.4);
            let leg = [0.5, 1.3].iter().any(|p| (x - p).abs() < 0.04) && y > 0.12;
            if y > 0.8 { (grass(x, y, 8), false) } else if beam || leg { ([0.62, 0.2, 0.14].map(|v| v * (0.85 + 0.2 * noise(x * 20.0, y * 20.0, 9))), false) } else { (mix(blue(y), [0.85, 0.88, 0.92], 0.25), true) }
        })),
    ]);
}
/// Below land there is none, also where it is as blue and as even as the sky: lakes of an evening, a lagoon behind an island, a pool.
#[test]
fn below_land_there_is_none() {
    all_reach(&[
        ("a lake of an evening", iou("a lake of an evening", WIDE, &|x, y| if y < 0.38 - 0.08 * fbm(x * 3.0, 0.0, 11) { (dusk(y), true) } else if y < 0.46 { ([0.12, 0.1, 0.14], false) } else if y < 0.9 { (dusk(0.9 - y).map(|v| v * 0.9), false) } else { (grass(x, y, 12).map(|v| v * 0.4), false) })),
        ("a lagoon behind an island", iou("a lagoon behind an island", WIDE, &|x, y| if y < 0.36 - 0.05 * fbm(x * 8.0, 0.0, 13) { (blue(y), true) } else if y < 0.44 { (leaves(x, y, 14), false) } else if y < 0.86 { let g = 0.02 * (noise(x * 12.0, y * 60.0, 15) - 0.5); (mix([0.12, 0.36, 0.56], [0.42, 0.76, 0.8], (y - 0.44) * 2.2).map(|v| v + g), false) } else { ([0.86, 0.8, 0.66].map(|v| v + 0.05 * (noise(x * 80.0, y * 80.0, 16) - 0.5)), false) })),
        ("a pool", iou("a pool", WIDE, &|x, y| { let pool = y > 0.6 && y < 0.85 && x > 0.3 + 0.4 * (0.85 - y) && x < 1.5 - 0.4 * (0.85 - y); if y < 0.3 - 0.05 * fbm(x * 9.0, 0.0, 17) { (blue(y), true) } else if y < 0.52 { (leaves(x, y, 18), false) } else if pool { let g = 0.03 * (fbm(x * 20.0, y * 30.0, 19) - 0.5); (mix([0.36, 0.66, 0.8], [0.5, 0.78, 0.88], (y - 0.6) * 4.0).map(|v| v + g), false) } else { (concrete(x, y, 0.62, 20).map(|v| v * 1.1), false) } })),
        ("a mirror of wet sand", iou("a mirror of wet sand", TALL, &|x, y| if y < 0.4 { (mix(blue(y * 1.4), [0.9, 0.9, 0.9], 0.2), true) } else if y < 0.46 { (leaves(x, y, 21).map(|v| v + 0.05), false) } else if y < 0.8 { (mix(blue((0.86 - y) * 1.4), [0.9, 0.9, 0.9], 0.2).map(|v| v * 0.93), false) } else { ([0.5, 0.42, 0.34].map(|v| v + 0.06 * (noise(x * 90.0, y * 90.0, 22) - 0.5)), false) })),
    ]);
}
/// What is said of every place of a picture, and how much of what lies below the land is still sky then: the open sky is said down to 0.4, land to 0.52, what lies below it to 0.8. `f`: the colour of a place.
fn left_below(f: &dyn Fn(f64, f64) -> C) -> f64 {
    let (w, h) = (224usize, 126usize);
    let place = |i: usize| (((i % w) as f64 + 0.5) / h as f64, ((i / w) as f64 + 0.5) / h as f64);
    let below = |y: f64| (0.52..0.8).contains(&y);
    let all: Vec<C> = (0..w * h).map(|i| { let (x, y) = place(i); if y < 0.4 || below(y) { f(x, y) } else { leaves(x, y, 41) } }).collect();
    let bgra = all.iter().flat_map(|c| [c[2], c[1], c[0], 1.0].map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)).collect();
    let p = Picture { w: w as u32, h: h as u32, bgra };
    let mut said: Vec<f32> = (0..w * h).map(|i| { let y = place(i).1; if y < 0.4 { 0.99 } else if below(y) { 0.96 } else { 0.02 } }).collect();
    sky::parts::out(&p, &sky::look::small(&p), &mut said);
    let of: Vec<usize> = (0..w * h).filter(|i| (0.56..0.76).contains(&place(*i).1)).collect();
    of.iter().filter(|i| said[**i] > 0.5).count() as f64 / of.len() as f64
}
/// Each condition of the rule by itself: what goes on is sky; what is turned upside down, uneven, rough, of another colour is not; and nothing is known below a sky that is the same everywhere, or has clouds.
#[test]
fn what_goes_on_and_what_does_not() {
    let pale = |y: f64| [0.45 + 0.16 * y, 0.6 + 0.13 * y, 0.8 + 0.05 * y];
    let shift = |c: C, d: f64| c.map(|v| v + d);
    let v = left_below(&|_, y| pale(y));
    assert!(v > 0.95, "it goes on: {v}");
    for (what, f) in [
        ("upside down", Box::new(|_, y| if y < 0.4 { pale(y) } else { pale(0.92 - y) }) as Box<dyn Fn(f64, f64) -> C>),
        ("lighter on one side", Box::new(|x, y| if y < 0.4 { pale(y) } else { shift(pale(y), 0.16 * (x / 1.78 - 0.5)) })),
        ("rough", Box::new(|x, y| if y < 0.4 { pale(y) } else { shift(pale(y), 0.16 * (hash((x * 126.0) as i64, (y * 126.0) as i64, 42) - 0.5)) })),
        ("of another colour", Box::new(|_, y| if y < 0.4 { pale(y) } else { let c = pale(y); [c[0] - 0.12, c[1], c[2]] })),
        ("the same everywhere", Box::new(|_, _| [0.72, 0.73, 0.75])),
        ("clouds", Box::new(|x, y| if y < 0.4 { mix(pale(y), [0.75, 0.75, 0.8], ((fbm(x * 3.0, y * 6.0, 43) - 0.45) * 4.0).clamp(0.0, 0.5)) } else { mix(pale(y), [0.75, 0.75, 0.8], 0.15) })),
    ] {
        let v = left_below(&*f);
        println!("{what}: {v:.3}");
        assert!(v < 0.05, "{what}: {v}")
    }
}
/// What the rule does not reach: a sky with clouds and one that is the same everywhere say nothing of how they go on. (Only measured.)
#[test]
#[ignore = "a tool: what is not reached"]
fn not_reached() {
    let hall = |sky: &dyn Fn(f64, f64) -> C, x: f64, y: f64| {
        let roof = y > 0.16 + 0.05 * x && y < 0.28 + 0.05 * x;
        if y > 0.72 { (grass(x, y, 31), false) } else if roof { (concrete(x, y, 0.25, 32), false) } else { (sky(x, y), true) }
    };
    // (the deck itself is taken for sky: grey, and as even)
    iou("a flyover of concrete", WIDE, &|x, y| {
        let deck = y > 0.24 && y < 0.42;
        let pier = [0.35, 1.2].iter().any(|p| (x - p).abs() < 0.06) && y >= 0.42;
        if y > 0.74 - 0.05 * fbm(x * 6.0, 0.0, 3) { (leaves(x, y, 4), false) } else if deck || pier { (concrete(x, y, 0.45, 5), false) } else { (blue(y), true) }
    });
    iou("clouds below a roof", WIDE, &|x, y| hall(&|x, y| clouds(x, y, 33), x, y));
    iou("an overcast sky below a roof", WIDE, &|x, y| hall(&|x, y| { let g = 0.7 + 0.03 * fbm(x * 2.0, y * 3.0, 34); [g, g, g * 1.02] }, x, y));
}
