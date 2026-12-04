//! fx-sky: where the sky is, in pictures that were made with their sky: intersection over union at least 0.95, and nothing where there is none.
use pn_vision::frames::Picture;
use pn_vision::mask::Mask;
use pn_vision::sky;

const W: usize = 480;
const H: usize = 270;
fn hash(x: i64, y: i64, s: u64) -> f64 {
    let mut v = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ s.wrapping_mul(0x1656_67B1_9E37_79F9);
    v ^= v >> 29;
    v = v.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    v ^= v >> 32;
    (v & 0xffff) as f64 / 65535.0
}
fn noise(x: f64, y: f64, s: u64) -> f64 {
    let (i, j) = (x.floor(), y.floor());
    let f = |t: f64| t * t * (3.0 - 2.0 * t);
    let (u, v) = (f(x - i), f(y - j));
    let h = |a: i64, b: i64| hash(i as i64 + a, j as i64 + b, s);
    (h(0, 0) * (1.0 - u) + h(1, 0) * u) * (1.0 - v) + (h(0, 1) * (1.0 - u) + h(1, 1) * u) * v
}
fn fbm(mut x: f64, mut y: f64, s: u64) -> f64 {
    let (mut a, mut r) = (0.5, 0.0);
    for k in 0..5 {
        r += a * noise(x, y, s + k);
        (x, y) = (x * 1.6 - y * 1.2 + 3.1, x * 1.2 + y * 1.6 + 7.7);
        a *= 0.5
    }
    r
}
type C = [f64; 3];
fn mix(a: C, b: C, t: f64) -> C {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t.clamp(0.0, 1.0))
}
/// A picture and its sky. `f` gives a colour and whether it is sky, at x (0 to 16/9) and y (0 to 1).
fn shot(seed: u64, grain: f64, f: impl Fn(f64, f64) -> (C, bool)) -> (Picture, Mask) {
    let (mut bgra, mut m) = (vec![], vec![]);
    for j in 0..H {
        for i in 0..W {
            let (mut c, mut s) = ([0.0; 3], 0.0);
            for (a, b) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let (k, sky) = f((i as f64 + a) / H as f64, (j as f64 + b) / H as f64);
                (0..3).for_each(|q| c[q] += k[q] / 4.0);
                s += sky as u8 as f64 / 4.0
            }
            let g = |k: u64| (hash(i as i64, j as i64, seed * 31 + k) - 0.5) * grain;
            bgra.extend([c[2] + g(1), c[1] + g(2), c[0] + g(3), 1.0].map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8));
            m.push((s * 255.0) as u8)
        }
    }
    (Picture { w: W as u32, h: H as u32, bgra }, Mask { w: W as u32, h: H as u32, v: m })
}
fn blue(y: f64) -> C {
    mix([0.22, 0.42, 0.78], [0.72, 0.84, 0.95], y * 1.6)
}
fn clouds(x: f64, y: f64, s: u64, k: f64) -> C {
    let d = ((fbm(x * 3.0, y * 5.0, s) - 0.45) * 4.0).clamp(0.0, 1.0);
    let shade = 0.82 + 0.16 * fbm(x * 6.0, y * 9.0, s + 9);
    mix(blue(y), [shade, shade, shade + 0.01], d * k)
}
fn grass(x: f64, y: f64, s: u64) -> C {
    let g = 0.14 + 0.35 * fbm(x * 40.0, y * 60.0, s);
    [g * 0.8, g * 1.1, g * 0.45]
}
fn rock(x: f64, y: f64, s: u64) -> C {
    let g = 0.15 + 0.5 * fbm(x * 18.0, y * 18.0, s);
    [g, g * 0.95, g * 0.9]
}
fn house(x: f64, y: f64, s: u64) -> C {
    let (u, v) = ((x * 22.0).fract(), (y * 18.0).fract());
    let wall = 0.45 + 0.25 * hash((x * 1.2) as i64, 0, s) + 0.05 * noise(x * 60.0, y * 60.0, s);
    if u > 0.3 && u < 0.7 && v > 0.25 && v < 0.75 { [0.12, 0.16, 0.2] } else { [wall, wall * 0.92, wall * 0.82] }
}
/// Pictures with a sky: what they are, the picture, its sky.
fn scenes(seed: u64) -> Vec<(&'static str, Picture, Mask)> {
    let hills = move |x: f64| 0.5 + 0.12 * (fbm(x * 2.0, 1.0, seed) - 0.5) * 2.0 + 0.02 * noise(x * 30.0, 0.0, seed);
    let towers = move |x: f64| 0.35 + 0.35 * hash((x * 5.0).floor() as i64, 3, seed);
    let mut v = vec![];
    let mut add = |n: &'static str, s: (Picture, Mask)| v.push((n, s.0, s.1));
    add("clear, hills", shot(seed, 0.02, |x, y| if y < hills(x) { (blue(y), true) } else { (grass(x, y, seed), false) }));
    add("clouds, hills", shot(seed + 1, 0.02, |x, y| if y < hills(x) { (clouds(x, y, seed, 1.0), true) } else { (grass(x, y, seed), false) }));
    add("overcast, rocks", shot(seed + 2, 0.02, |x, y| if y < hills(x) { (mix([0.72, 0.74, 0.77], [0.86, 0.87, 0.88], fbm(x * 2.0, y * 4.0, seed)), true) } else { (rock(x, y, seed), false) }));
    add("evening, hills", shot(seed + 3, 0.02, |x, y| {
        if y < hills(x) { (mix([0.25, 0.2, 0.38], [0.98, 0.62, 0.3], (y / 0.5).powf(1.5)), true) } else { ([0.06 + 0.04 * noise(x * 40.0, y * 40.0, seed), 0.05, 0.05], false) }
    }));
    add("houses", shot(seed + 4, 0.02, |x, y| if y < towers(x) { (clouds(x, y, seed, 0.5), true) } else { (house(x, y, seed), false) }));
    add("trees", shot(seed + 5, 0.02, |x, y| {
        let crown = |cx: f64, r: f64| (x - cx).hypot((y - 0.42) * 0.8) < r && fbm(x * 34.0, y * 34.0, seed + 4) > 0.34;
        let trunk = |cx: f64| (x - cx).abs() < 0.018 && y > 0.45;
        let tree = crown(0.4, 0.26) || crown(1.25, 0.22) || trunk(0.4) || trunk(1.25);
        if tree { let g = 0.08 + 0.18 * noise(x * 90.0, y * 90.0, seed); ([g * 0.8, g, g * 0.4], false) } else if y < 0.72 { (blue(y), true) } else { (grass(x, y, seed), false) }
    }));
    add("sea", shot(seed + 6, 0.015, |x, y| if y < 0.46 { (clouds(x, y, seed, 0.7), true) } else { let g = 0.12 * noise(x * 20.0 / (y - 0.4), 8.0 / (y - 0.43), seed); ([0.08 + g, 0.22 + g, 0.34 + g], false) }));
    add("leaning", shot(seed + 7, 0.02, |x, y| if y < 0.25 + 0.3 * x { (clouds(x, y, seed, 0.8), true) } else { (rock(x, y, seed), false) }));
    add("snow", shot(seed + 8, 0.02, |x, y| {
        let m = 0.3 + 0.35 * (x - 0.9).abs() + 0.05 * (fbm(x * 7.0, 0.0, seed) - 0.5);
        if y < m { (blue(y), true) } else { let g = 0.55 + 0.45 * fbm(x * 9.0 + y * 4.0, y * 9.0, seed); ([g * 0.95, g * 0.97, g], false) }
    }));
    add("a person before it", shot(seed + 9, 0.02, |x, y| {
        let head = (x - 0.9).hypot(y - 0.3) < 0.1;
        let body = (x - 0.9).abs() < 0.2 - 0.06 * ((0.75 - y).max(0.0) / 0.4) && y > 0.4;
        if head { ([0.8, 0.6, 0.5], false) } else if body { let g = 0.15 + 0.1 * noise(x * 50.0, y * 50.0, seed); ([g + 0.3, g, g], false) } else if y < 0.62 { (clouds(x, y, seed, 0.6), true) } else { (grass(x, y, seed), false) }
    }));
    v
}
/// Soft values counted as they are.
fn iou(a: &Mask, b: &Mask) -> f64 {
    let (mut i, mut u) = (0.0, 0.0);
    for (x, y) in a.v.iter().zip(&b.v) {
        i += *x.min(y) as f64;
        u += *x.max(y) as f64
    }
    if u > 0.0 { i / u } else { 1.0 }
}
fn steep(m: &Mask) -> Mask {
    Mask { v: m.v.iter().map(|v| if *v > 127 { 255 } else { 0 }).collect(), ..m.clone() }
}
#[test]
fn the_sky_is_where_it_is() {
    let mut low = vec![];
    for seed in [3, 11, 29, 57] {
        for (name, p, truth) in scenes(seed) {
            let raw = sky::mask(&p);
            let plate = pn_vision::mask::Plate::new(&p).unwrap();
            let m = pn_vision::mask::finish(&plate, &raw, &[], 0.0, true).unwrap();
            let k = iou(&steep(&m), &steep(&truth));
            println!("{seed} {name}: raw {:.3} finished {k:.3}", iou(&steep(&raw), &steep(&truth)));
            if std::env::var_os("SHEETS").is_some() {
                let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/scratch/sky");
                std::fs::create_dir_all(dir).unwrap();
                let rgb: Vec<u8> = (0..H).flat_map(|y| p.bgra[y * W * 4..(y + 1) * W * 4].chunks(4).flat_map(|c| [c[2], c[1], c[0]]).chain((0..W).flat_map(|x| [m.v[y * W + x]; 3]).collect::<Vec<_>>()).collect::<Vec<_>>()).collect();
                std::fs::write(format!("{dir}/{seed}-{}.png", name.replace(' ', "-")), pn_vision::synth::png(W * 2, H, &rgb)).unwrap();
            }
            if k < 0.95 {
                low.push((seed, name, k))
            }
        }
    }
    assert!(low.is_empty(), "{low:?}");
}
#[test]
fn where_there_is_none_nothing_is_found() {
    let mut found = vec![];
    for seed in [5, 21] {
        let scenes = [
            ("a lawn", shot(seed, 0.02, |x, y| (grass(x, y, seed), false))),
            ("rocks", shot(seed, 0.02, |x, y| (rock(x, y, seed), false))),
            ("houses", shot(seed, 0.02, |x, y| (house(x, y, seed), false))),
            ("a picture of leaves", shot(seed, 0.02, |x, y| { let g = fbm(x * 12.0, y * 12.0, seed); ([g * 0.5, g, g * 0.2], false) })),
        ];
        for (name, s) in scenes {
            let a = sky::mask(&s.0).area();
            println!("{name}: {a:.3}");
            if a > 0.01 {
                found.push((name, a))
            }
        }
    }
    assert!(found.is_empty(), "{found:?}");
}
/// What is found in real takes, to be looked at: `POUNCE_SKY=a.mov,b.mov` (display pictures above, masks below).
#[test]
#[ignore = "pictures of footage, to be looked at"]
fn sheet_of_footage() {
    use pn_vision::frames::{View, Want, grab};
    let Ok(list) = std::env::var("POUNCE_SKY") else { return };
    let space = pn_color::find_space(&std::env::var("POUNCE_SKY_SPACE").unwrap_or("rec709".into())).unwrap().space;
    let (w, h) = (480usize, 270usize);
    let n = list.split(',').count();
    let mut rgb = vec![[0u8; 3]; w * n * h * 2];
    for (k, f) in list.split(',').enumerate() {
        let src = pn_media::open_video(std::path::Path::new(f), 0, pn_media::OpenOptions::default()).unwrap_or_else(|e| panic!("{f}: {e:#}"));
        let p = grab(&src, src.frame_count() / 2, &Want::picture(w as u32, View::Display(space))).unwrap().picture.unwrap();
        let t = std::time::Instant::now();
        let raw = sky::mask(&p);
        println!("{f}: {:.1} ms, {:.2} of the picture", t.elapsed().as_secs_f64() * 1e3, raw.area());
        let m = pn_vision::mask::finish(&pn_vision::mask::Plate::new(&p).unwrap(), &raw, &[], 0.0, true).unwrap();
        for y in 0..h.min(p.h as usize) {
            for x in 0..w.min(p.w as usize) {
                let c = &p.bgra[(y * p.w as usize + x) * 4..];
                rgb[y * w * n + k * w + x] = [c[2], c[1], c[0]];
                rgb[(y + h) * w * n + k * w + x] = [m.v[y * p.w as usize + x]; 3]
            }
        }
    }
    let out = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/sky/footage.png");
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    std::fs::write(&out, pn_vision::synth::png(w * n, h * 2, &rgb.into_iter().flatten().collect::<Vec<u8>>())).unwrap();
}
