//! fx-depth-map: how near things are, guessed. Scenes are made here together with their depth; of pairs of points at least nine of ten are in the right order.
//! What the system finds of subjects is left out: its answer is none of ours.
use pn_vision::depth::maps;
use pn_vision::frames::Picture;
use pn_vision::mask::Mask;

const W: usize = 256;
const H: usize = 144;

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
/// The look of a surface at a place of it: two sizes of detail.
fn texture(x: f64, y: f64, s: u64) -> f64 {
    0.15 + 0.7 * (0.6 * noise(x * 3.0, y * 3.0, s) + 0.4 * noise(x * 9.0, y * 9.0, s + 7))
}
/// What a ray meets: distance and colour.
type Hit = (f64, [f64; 3]);
fn tone(v: f64, c: [f64; 3]) -> [f64; 3] {
    c.map(|k| (v * k).clamp(0.0, 1.0))
}
/// A picture and the distance of everything in it.
fn shot(f: impl Fn(f64, f64) -> Hit) -> (Picture, Vec<f64>) {
    let (mut bgra, mut z) = (vec![], vec![]);
    for j in 0..H {
        for i in 0..W {
            // rays through four places of a pixel
            let mut c = [0.0; 3];
            for (a, b) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let h = f((i as f64 + a - W as f64 / 2.0) / H as f64, (j as f64 + b - H as f64 / 2.0) / H as f64);
                (0..3).for_each(|k| c[k] += h.1[k] / 4.0)
            }
            z.push(f((i as f64 + 0.5 - W as f64 / 2.0) / H as f64, (j as f64 + 0.5 - H as f64 / 2.0) / H as f64).0);
            bgra.extend([c[2], c[1], c[0], 1.0].map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8))
        }
    }
    (Picture { w: W as u32, h: H as u32, bgra }, z)
}
/// Share of pairs of points, more than 2 % apart, that the map has in the right order.
fn order(m: &Mask, z: &[f64]) -> f64 {
    let (mut right, mut all) = (0.0, 0.0);
    for k in 0..60_000i64 {
        let p = |s: u64| (hash(k, 3, s) * (W * H - 1) as f64) as usize;
        let (a, b) = (p(11), p(12));
        if (z[a] / z[b]).ln().abs() < 0.02 {
            continue;
        }
        all += 1.0;
        let (x, y) = (m.v[a], m.v[b]);
        right += if x == y { 0.5 } else if (x > y) == (z[a] < z[b]) { 1.0 } else { 0.0 };
        if all >= 10_000.0 {
            break;
        }
    }
    assert!(all >= 9_000.0, "{all}");
    right / all
}
/// Upright pictures at distances, over a wall: the camera stands at `cam` and looks `pan` to the side.
fn stage(cam: [f64; 3], pan: f64, v: u64) -> impl Fn(f64, f64) -> Hit {
    // middle, half size, distance
    let cards = [([-1.6, 0.4], [0.9, 1.0], 4.0), ([1.4, 0.2], [0.8, 1.1], 5.5), ([-0.2, 1.2], [1.2, 0.9], 8.0), ([3.0, -0.8], [1.6, 1.4], 10.0), ([-4.2, -0.6], [1.5, 1.8], 12.0)];
    move |x, y| {
        // (another one: the other way round, of other stuff)
        let x = if v == 0 { x } else { -x } + pan;
        let mut hit = (24.0 - cam[2], [0.0; 3]);
        let at = |z: f64| [cam[0] + x * (z - cam[2]), cam[1] + y * (z - cam[2])];
        let w = at(24.0);
        hit.1 = tone(texture(w[0] * 0.25, w[1] * 0.25, 1 + v), [0.8, 0.9, 1.0]);
        for (n, (m, s, z)) in cards.iter().enumerate() {
            let p = at(*z);
            if z - cam[2] < hit.0 && (p[0] - m[0]).abs() < s[0] && (p[1] - m[1]).abs() < s[1] {
                hit = (z - cam[2], tone(texture(p[0], p[1], 20 + v + n as u64), [1.0, 0.95 - 0.1 * n as f64, 0.6 + 0.08 * n as f64]))
            }
        }
        hit
    }
}
/// A ground with balls that stand on it, and a sky: the camera is 1.4 above it.
fn field(cam: [f64; 3], haze: f64, v: u64) -> impl Fn(f64, f64) -> Hit {
    let balls = [(-1.3, 5.0, 0.55), (1.2, 6.5, 0.7), (0.1, 10.0, 0.9), (-3.2, 11.0, 0.8), (3.8, 14.0, 1.2), (-6.0, 22.0, 1.6)];
    move |x, y| {
        let up = 1.4 + cam[1];
        // the camera looks a little down
        let y = y + 0.12;
        let x = if v == 0 { x } else { -x };
        let mut hit = (400.0, [0.62, 0.72, 0.88]);
        if y > 1e-4 {
            let z = up / y;
            if z < 400.0 {
                let (gx, gz) = (cam[0] + x * z, cam[2] + z);
                // (what is finer than a pixel is even)
                let fine = (1.0 / (1.0 + z * z * 0.004)).min(1.0);
                hit = (z, tone(0.4 + (texture(gx * 0.5, gz * 0.5, 3 + v) - 0.5) * fine, [0.75, 0.8, 0.5]))
            }
        }
        for (n, (bx, bz, r)) in balls.iter().enumerate() {
            let (cx, cy, cz) = (bx - cam[0], up - r, bz - cam[2]);
            // |t (x, y, 1) - c| = r
            let (a, b, c) = (x * x + y * y + 1.0, x * cx + y * cy + cz, cx * cx + cy * cy + cz * cz - r * r);
            let d = b * b - a * c;
            if d > 0.0 {
                let z = (b - d.sqrt()) / a;
                if z > 0.2 && z < hit.0 {
                    let (px, py) = (x * z - cx, y * z - cy);
                    hit = (z, tone(0.35 + 0.65 * texture(px * 1.5, py * 1.5, 40 + v + n as u64), [0.95, 0.5 + 0.06 * n as f64, 0.4]))
                }
            }
        }
        // air between
        let t = (-haze * hit.0.min(60.0)).exp();
        let air = [0.80, 0.83, 0.87];
        (hit.0, std::array::from_fn(|k| hit.1[k] * t + air[k] * (1.0 - t)))
    }
}
/// Hills behind hills in haze; nothing moves, and what is near is not always low: a branch hangs over the picture.
fn hills(v: u64) -> impl Fn(f64, f64) -> Hit {
    move |x, y| {
        let x = if v == 0 { x } else { -x };
        let mut hit = (300.0, [0.45, 0.6, 0.85]);
        for n in (0..6).rev() {
            let z = 6.0 * 1.9f64.powi(n);
            let top = 0.26 - 0.09 * n as f64 + 0.09 * (noise(x * 3.0 + n as f64 * 17.0, 0.5, 60 + v + n as u64) - 0.5);
            if y > top {
                hit = (z, tone(texture(x * 6.0, y * 6.0, 70 + v + n as u64) * 0.5, [0.5, 0.65, 0.35]))
            }
        }
        if (y + 0.4 - 0.1 * (x * 3.0).sin()).abs() < 0.06 && x < 0.2 {
            hit = (3.0, tone(texture(x * 14.0, y * 14.0, 90 + v) * 0.45, [0.6, 0.45, 0.3]))
        }
        let t = (-0.022 * hit.0.min(160.0)).exp();
        let air = [0.80, 0.83, 0.87];
        (hit.0, std::array::from_fn(|k| hit.1[k] * t + air[k] * (1.0 - t)))
    }
}
/// The order in the middle of a take of so many frames.
fn taken(n: usize, f: impl Fn(usize) -> (Picture, Vec<f64>)) -> (f64, Vec<Mask>) {
    let all: Vec<(Picture, Vec<f64>)> = (0..n).map(f).collect();
    let pics: Vec<Picture> = all.iter().map(|x| x.0.clone()).collect();
    let m = maps(&pics);
    assert_eq!(m.len(), n);
    let k = n / 2;
    (order(&m[k], &all[k].1), m)
}
#[test]
fn nine_of_ten_pairs_are_in_order() {
    let mut got = vec![];
    // the camera goes sideways, up, forward, and turns against its way; every scene twice, the second one was looked at when the guess was finished
    for v in [0u64, 500] {
        let mut one = |what: &'static str, o: f64| got.push((what, v, o));
        one("cards, to the side", taken(13, |i| shot(stage([0.05 * i as f64, 0.0, 0.0], 0.0, v))).0);
        one("cards, up", taken(13, |i| shot(stage([0.0, -0.05 * i as f64, 0.0], 0.0, v))).0);
        one("cards, to the side and turning", taken(13, |i| shot(stage([0.06 * i as f64, 0.0, 0.0], -0.06 * i as f64 / 9.0, v))).0);
        one("balls on the ground, still", taken(5, |_| shot(field([0.0; 3], 0.0, v))).0);
        one("balls on the ground, to the side", taken(13, |i| shot(field([0.06 * i as f64, 0.0, 0.0], 0.0, v))).0);
        one("balls on the ground, forward", taken(13, |i| shot(field([0.0, 0.0, 0.08 * i as f64], 0.0, v))).0);
        one("balls in haze, still", taken(5, |_| shot(field([0.0; 3], 0.04, v))).0);
        one("hills in haze, still", taken(5, |_| shot(hills(v))).0);
    }
    for (what, v, o) in &got {
        println!("ORDER {what} ({v}): {:.1} %", o * 100.0)
    }
    let bad: Vec<_> = got.iter().filter(|x| x.2 < 0.9).collect();
    assert!(bad.is_empty(), "{bad:?}");
}
/// A ball that stands on the ground is as near as its foot, up to its top: nearer than the ground that is seen beside its top, and beside its middle.
#[test]
fn what_stands_is_as_near_as_its_foot() {
    for v in [0u64, 500] {
        let pics: Vec<Picture> = (0..3).map(|_| shot(field([0.0; 3], 0.0, v)).0).collect();
        let m = &maps(&pics)[1];
        let at = |x: usize, y: usize| (0..9).map(|k| m.v[(y + k / 3 - 1) * W + if v == 0 { x } else { W - 1 - x } + k % 3 - 1] as f64).sum::<f64>() / 9.0 / 255.0;
        // the nearest ball: its middle in column 91, rows 63 to 95; the ground beside it
        let (top, beside, foot) = (at(91, 70), at(40, 82), at(40, 93));
        println!("STANDS ({v}) top {top:.3}, ground of a row below its middle {beside:.3}, at its foot {foot:.3}");
        assert!(top > beside && (top - foot).abs() < 0.12, "{top} {beside} {foot}");
    }
}
/// A still scene and a camera that shakes a little with noise: the map of what stands still is calm. What jumps away leaves nothing behind.
#[test]
fn maps_are_calm_and_nothing_is_smeared() {
    let noisy = |p: Picture, i: usize| Picture { bgra: p.bgra.iter().enumerate().map(|(n, v)| if n % 4 == 3 { *v } else { (*v as f64 + (hash(n as i64, i as i64, 5) - 0.5) * 10.0).round().clamp(0.0, 255.0) as u8 }).collect(), ..p };
    let n = 34;
    let pics: Vec<Picture> = (0..n).map(|i| noisy(shot(field([0.012 * (i as f64 * 0.7).sin(), 0.006 * (i as f64 * 1.1).cos(), 0.0], 0.0, 0)).0, i)).collect();
    let m = maps(&pics);
    // (a piece is made with sixteen frames before it) points of the picture: every fourth of either way
    let mut worst = (0.0f64, 0);
    let mut mean = 0.0;
    let mut count = 0.0;
    for y in (6..H - 6).step_by(4) {
        for x in (6..W - 6).step_by(4) {
            let v: Vec<f64> = m[16..].iter().map(|m| m.v[y * W + x] as f64 / 255.0).collect();
            let a = v.iter().sum::<f64>() / v.len() as f64;
            let sd = (v.iter().map(|x| (x - a).powi(2)).sum::<f64>() / v.len() as f64).sqrt();
            mean += sd;
            count += 1.0;
            if sd > worst.0 {
                worst = (sd, y * W + x)
            }
        }
    }
    println!("CALM {:.4} on average, {:.4} at the most", mean / count, worst.0);
    assert!(mean / count < 0.015, "{}", mean / count);
    // a card that jumps from one side to the other
    let card = |right: bool| {
        move |x: f64, y: f64| {
            let c = if right { 0.45 } else { -0.45 };
            if (x - c).abs() < 0.22 && y.abs() < 0.25 { (3.0, tone(texture(x * 8.0, y * 8.0, 9), [1.0, 0.4, 0.3])) } else { (20.0, tone(0.3 + 0.3 * texture(x * 4.0, y * 4.0, 2), [0.5, 0.7, 1.0])) }
        }
    };
    let pics: Vec<Picture> = (0..16).map(|i| shot(card(i >= 8)).0).collect();
    let (m, alone) = (maps(&pics), maps(&pics[8..]));
    let at = |m: &Mask, u: f64| (0..20).map(|k| m.v[(H / 2 + k - 10) * W + ((u + W as f64 / H as f64 / 2.0) * H as f64) as usize] as f64).sum::<f64>() / 20.0 / 255.0;
    for (what, u) in [("where it was", -0.45), ("where it is", 0.45)] {
        let (a, b) = (at(&m[8], u), at(&alone[0], u));
        println!("JUMP {what}: {a:.3}, alone {b:.3}");
        assert!((a - b).abs() < 0.06, "{what}: {a} instead of {b}");
    }
}
/// What the guess makes of real takes, to be looked at: `POUNCE_DEPTH=a.mov,b.mov` (display pictures above, maps below).
#[test]
#[ignore = "pictures of footage, to be looked at"]
fn sheet_of_footage() {
    use pn_vision::frames::{Ctl, Order, View, Want, read};
    let Ok(list) = std::env::var("POUNCE_DEPTH") else { return };
    for (n, f) in list.split(',').enumerate() {
        let src = pn_media::open_video(std::path::Path::new(f), 0, pn_media::OpenOptions::default()).unwrap_or_else(|e| panic!("{f}: {e:#}"));
        let space = pn_color::find_space(&std::env::var("POUNCE_DEPTH_SPACE").unwrap_or("rec709".into())).unwrap().space;
        let mut pics = vec![];
        read(&src, Order::new(20, 50), &Want::picture(256, View::Display(space)), &Ctl::NONE, |f| {
            pics.push(f.picture.unwrap());
            Ok(true)
        })
        .unwrap();
        let t = std::time::Instant::now();
        let m = maps(&pics);
        println!("{f}: {:.1} ms a frame", t.elapsed().as_secs_f64() * 1e3 / pics.len() as f64);
        let (w, h) = (pics[0].w as usize, pics[0].h as usize);
        let mut rgb = vec![[0u8; 3]; w * 3 * h * 2];
        for (k, i) in [16usize, 22, 28].into_iter().enumerate() {
            for y in 0..h {
                for x in 0..w {
                    let c = &pics[i].bgra[(y * w + x) * 4..];
                    rgb[y * w * 3 + k * w + x] = [c[2], c[1], c[0]];
                    rgb[(y + h) * w * 3 + k * w + x] = [m[i].v[y * w + x]; 3]
                }
            }
        }
        let out = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/scratch/fx/depth-{n}.png"));
        std::fs::write(&out, pn_vision::synth::png(w * 3, h * 2, &rgb.into_iter().flatten().collect::<Vec<u8>>())).unwrap();
        println!("{}", out.display());
    }
}
