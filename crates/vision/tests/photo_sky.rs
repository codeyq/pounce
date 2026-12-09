//! The sky of photographs that are drawn here, found as it is found for somebody who asks for it: at dusk and by a lake, at night, between branches, and where there is none.
//! `SKY_OUT=DIR`: the pictures with what was found in them.
mod common;
use common::Reel;
use pn_base::*;
use pn_vision::frames::{Ctl, View};
use pn_vision::mask::{Mask, PHOTO, SegmentOptions, Subject, segment};

const W: usize = 1500;
const H: usize = 1000;
type C = [f32; 3];
struct Drawn(Vec<C>);
impl Drawn {
    fn new(f: impl Fn(f32, f32) -> C) -> Drawn {
        Drawn((0..W * H).map(|i| f((i % W) as f32 + 0.5, (i / W) as f32 + 0.5)).collect())
    }
    /// Its sky; none: nothing was found.
    fn sky(&self, name: &str) -> Option<Mask> {
        let px: Vec<[u8; 3]> = self.0.iter().map(|c| c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
        let bytes: Vec<u8> = px.iter().flatten().copied().collect();
        let src = Reel::bgra(W as u32, H as u32, 1, move |_, x, y| px[y * W + x]).shared();
        let o = SegmentOptions { subject: Subject::Sky, size: PHOTO, ..Default::default() };
        let m = segment(&src, 1, 0, 0, 0, View::Display(pn_color::find_space("srgb").unwrap().space), &o, &Ctl::NONE).unwrap().first().and_then(|t| t.get(0));
        if let Ok(d) = std::env::var("SKY_OUT") {
            let k = |i: usize| m.as_ref().map_or(0.0, |m| m.v[i] as f32 / 255.0);
            let seen: Vec<u8> = (0..W * H).flat_map(|i| [0, 1, 2].map(|c| (bytes[i * 3 + c] as f32 * (1.0 - 0.6 * k(i)) + [255.0, 0.0, 60.0][c] * 0.6 * k(i)) as u8)).collect();
            std::fs::write(format!("{d}/{name}.png"), pn_vision::synth::png(W, H, &bytes)).unwrap();
            std::fs::write(format!("{d}/{name}-sky.png"), pn_vision::synth::png(W, H, &seen)).unwrap()
        }
        if let Some(m) = &m {
            assert_eq!((m.w as usize, m.h as usize), (W, H))
        }
        m
    }
}
fn hash(x: i64, y: i64, s: u64) -> f32 {
    (hash64(&[x.to_le_bytes(), y.to_le_bytes()].concat(), s) & 0xffff) as f32 / 65535.0
}
fn noise(x: f32, y: f32, s: u64) -> f32 {
    let (i, j) = (x.floor(), y.floor());
    let f = |t: f32| t * t * (3.0 - 2.0 * t);
    let (u, v) = (f(x - i), f(y - j));
    let h = |a: i64, b: i64| hash(i as i64 + a, j as i64 + b, s);
    (h(0, 0) * (1.0 - u) + h(1, 0) * u) * (1.0 - v) + (h(0, 1) * (1.0 - u) + h(1, 1) * u) * v
}
fn cloud(x: f32, y: f32, s: u64) -> f32 {
    0.55 * noise(x, y, s) + 0.3 * noise(x * 2.1, y * 2.1, s + 1) + 0.15 * noise(x * 4.3, y * 4.3, s + 2)
}
fn mix(a: C, b: C, t: f32) -> C {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
}
fn ramp(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// How much of the places for which `f` is true is in the mask.
fn share(m: &Mask, f: impl Fn(f32, f32) -> bool) -> f32 {
    let (mut s, mut n) = (0.0, 0.0);
    for i in (0..W * H).step_by(3) {
        if f((i % W) as f32 + 0.5, (i / W) as f32 + 0.5) {
            s += m.v[i] as f32 / 255.0;
            n += 1.0
        }
    }
    s / f32::max(n, 1.0)
}
/// The longest upright edge of a mask along which the picture has none, in pixels.
fn upright(d: &Drawn, m: &Mask) -> usize {
    let mut most = 0;
    for x in 2..W - 2 {
        let mut run = 0;
        for y in 0..H {
            let i = y * W + x;
            let cut = (m.v[i + 2] as i32 - m.v[i - 2] as i32).abs() > 90;
            let edge = (0..3).any(|k| (d.0[i + 2][k] - d.0[i - 2][k]).abs() > 0.035);
            run = if cut && !edge { run + 1 } else { 0 };
            most = most.max(run)
        }
    }
    most
}
// ------------------------------------------------------------------ at dusk
/// An evening sky down to a shore, with bands of cloud and the sun; below the shore a lake with all of it in it.
fn evening(x: f32, y: f32) -> C {
    let t = y / 560.0;
    let c = if t < 0.55 { mix([0.10, 0.14, 0.27], [0.44, 0.30, 0.34], t / 0.55) } else { mix([0.44, 0.30, 0.34], [0.97, 0.60, 0.24], (t - 0.55) / 0.45) };
    let band = ramp(0.5, 0.62, cloud(x / 330.0, y / 46.0, 5)) * 0.5;
    let c = c.map(|v| v * (1.0 - band));
    let d = (x - 420.0).hypot(y - 515.0);
    mix(mix(c, [1.0, 0.86, 0.5], 0.8 * (-d / 70.0).exp()), [1.0, 0.97, 0.85], ramp(30.0, 25.0, d))
}
fn shore(x: f32) -> f32 {
    560.0 - 34.0 * cloud(x / 60.0, 0.0, 9) - 10.0 * noise(x / 7.0, 0.0, 12)
}
#[test]
fn an_evening_sky_is_whole_and_the_lake_below_it_is_none() {
    let d = Drawn::new(|x, y| {
        let ground = || [0.03, 0.028, 0.03].map(|v| v + 0.015 * noise(x / 4.0, y / 4.0, 3));
        if y < shore(x) { evening(x, y) } else if y < 612.0 || y > 930.0 - 40.0 * cloud(x / 40.0, 1.0, 21) { ground() } else { evening(x + 5.0 * noise(x / 30.0, y / 5.0, 7), 1172.0 - y).map(|v| v * 0.8) }
    });
    let m = d.sky("evening").expect("a sky");
    let (sky, lake) = (share(&m, |x, y| y < shore(x) - 6.0), share(&m, |_, y| (620.0..880.0).contains(&y)));
    let (sun, low) = (share(&m, |x, y| (x - 420.0).hypot(y - 515.0) < 24.0), share(&m, |x, y| y < shore(x) - 6.0 && y > 440.0));
    println!("sky {sky:.3}, the sun {sun:.3}, above the shore {low:.3}, lake {lake:.3}, upright {}", upright(&d, &m));
    assert!(sky > 0.97 && sun > 0.95 && low > 0.95, "sky {sky}, the sun {sun}, above the shore {low}");
    assert!(lake < 0.02, "the lake {lake}");
    assert!(upright(&d, &m) < 15)
}
/// A sunrise behind banks of cloud: dark ones lie across the whole of it, and below them it goes on. Nothing in it is upright.
#[test]
fn below_a_bank_of_clouds_the_sky_goes_on() {
    let top = |x: f32| 360.0 + 26.0 * (x / 210.0).sin() + 40.0 * cloud(x / 130.0, 0.0, 31);
    let d = Drawn::new(|x, y| {
        let sky = mix([0.95, 0.62, 0.28], [0.98, 0.74, 0.42], cloud(x / 300.0, y / 60.0, 41) * 1.4 - 0.2);
        let sky = mix(sky, [0.80, 0.62, 0.50], ramp(520.0, 690.0, y));
        let bank = [0.40, 0.31, 0.32].map(|v| v + 0.05 * cloud(x / 90.0, y / 30.0, 43));
        // (a lighter one behind its upper edge, as hills lie in haze)
        let haze = top(x) - 34.0 * ramp(0.0, 1.0, ((x - 300.0) / 260.0 * std::f32::consts::PI).sin()) * ((300.0..560.0).contains(&x) as u8 as f32);
        let c = if y > top(x) && y < top(x) + 70.0 + 20.0 * cloud(x / 70.0, 3.0, 47) { bank } else if y > haze && y < top(x) { sky.map(|v| v * 0.86) } else { sky };
        let land = 700.0 - 14.0 * cloud(x / 50.0, 0.0, 51);
        if y > land { mix([0.30, 0.25, 0.24], [0.16, 0.14, 0.15], (y - land) / 120.0).map(|v| v + 0.02 * noise(x / 6.0, y / 3.0, 53)) } else { c }
    });
    let m = d.sky("banks").expect("a sky");
    // (dark as it is the bank itself may be taken for hills)
    let (sky, land) = (share(&m, |x, y| y < 660.0 && !(top(x) - 45.0..top(x) + 100.0).contains(&y)), share(&m, |_, y| y > 715.0));
    println!("sky {sky:.3}, land {land:.3}, upright {}", upright(&d, &m));
    assert!(upright(&d, &m) < 15, "an upright edge of {} pixels where there is none", upright(&d, &m));
    assert!(sky > 0.95 && land < 0.02, "sky {sky}, land {land}")
}
/// Stars, the glow above the horizon, and firs before them.
#[test]
fn a_night_sky_is_whole() {
    let fir = |x: f32| -> f32 {
        (0..40).map(|k| { let (at, high) = (k as f32 * 41.0 + 25.0 * hash(k, 0, 3), 90.0 + 190.0 * hash(k, 1, 3)); let d = (x - at).abs(); 940.0 - (high - d * 5.0).max(0.0) - 8.0 * noise(x / 3.0, 0.0, 8) }).fold(f32::MAX, f32::min)
    };
    let mut d = Drawn::new(|x, y| {
        let g = |s: u64| (hash(x as i64, y as i64, s) + hash(x as i64, y as i64, s + 9) - 1.0) * 0.035;
        if y > fir(x) { [0.012, 0.012, 0.013].map(|v| v + 0.2 * g(1).abs()) } else { let c = mix([0.075, 0.08, 0.10], [0.24, 0.21, 0.12], ramp(300.0, 950.0, y)); let way = 0.06 * ramp(170.0, 20.0, (x - 900.0 + 0.4 * y).abs()) * cloud(x / 60.0, y / 60.0, 5); [c[0] + way + g(2), c[1] + way + g(3), c[2] + way + g(4)] }
    });
    for k in 0..2600 {
        let (x, y, b) = ((hash(k, 7, 1) * (W - 2) as f32) as usize, (hash(k, 8, 1) * 900.0) as usize, hash(k, 9, 1).powi(4));
        if (y as f32) < fir(x as f32) - 3.0 { for j in [0, 1, W, W + 1] { let c = &mut d.0[y * W + x + j]; *c = c.map(|v| v + 0.15 + 0.8 * b) } }
    }
    let m = d.sky("night").expect("a sky");
    let (sky, trees) = (share(&m, |x, y| y < fir(x) - 8.0), share(&m, |x, y| y > fir(x) + 12.0));
    println!("sky {sky:.3}, trees {trees:.3}");
    assert!(sky > 0.95, "sky {sky}");
    assert!(trees < 0.06, "trees {trees}")
}
// ------------------------------------------------------------------ between branches
/// A tree: how far inside a branch every place is (0: outside).
fn tree() -> Vec<f32> {
    let mut v = vec![0f32; W * H];
    let mut todo = vec![([700.0f32, 1010.0f32], -1.5f32, 250.0f32, 46.0f32, 1i64)];
    while let Some((a, way, long, thick, id)) = todo.pop() {
        let b = [a[0] + way.cos() * long, a[1] + way.sin() * long];
        let n = (long / 2.0) as usize;
        for k in 0..=n {
            let t = k as f32 / n.max(1) as f32;
            let r = thick * (1.0 - 0.35 * t) * 0.5;
            let bend = 14.0 * (noise(t * 3.0, id as f32, 77) - 0.5);
            let (cx, cy) = (a[0] + (b[0] - a[0]) * t - way.sin() * bend * (t * (1.0 - t) * 4.0), a[1] + (b[1] - a[1]) * t + way.cos() * bend * (t * (1.0 - t) * 4.0));
            for y in (cy - r).max(0.0) as usize..=((cy + r).max(0.0) as usize).min(H - 1) {
                for x in (cx - r).max(0.0) as usize..=((cx + r).max(0.0) as usize).min(W - 1) {
                    let e = (r - (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy)).clamp(0.0, r);
                    v[y * W + x] = v[y * W + x].max(e)
                }
            }
        }
        if thick > 5.0 && id < 5000 {
            for k in 0..3 {
                let turn = (k as f32 - 1.0) * 0.62 + 0.5 * (hash(id, k, 5) - 0.5);
                todo.push((b, way + turn, long * (0.70 + 0.2 * hash(id, k, 6)), thick * (0.58 + 0.12 * hash(id, k, 7)), id * 3 + k))
            }
        }
    }
    v
}
/// A tree on a meadow before a sky, lit from the side.
fn branches(sky: C, bark: C) -> (Drawn, Vec<f32>) {
    let t = tree();
    let d = Drawn::new(|x, y| {
        let e = t[y as usize * W + x as usize];
        let s = sky.map(|v| v + 0.012 * (cloud(x / 200.0, y / 160.0, 61) - 0.5) + 0.02 * (hash(x as i64, y as i64, 2) - 0.5));
        // (furrows and scales)
        let k = 0.45 + 0.55 * ramp(0.25, 0.7, 0.6 * noise(x / 4.0, y / 11.0, 71) + 0.4 * noise(x / 2.0, y / 3.0, 73));
        let land = 850.0 - 30.0 * cloud(x / 90.0, 0.0, 81) - 8.0 * noise(x / 6.0, 0.0, 82);
        let g = 0.5 * noise(x / 3.0, y / 9.0, 83) + 0.5 * cloud(x / 160.0, y / 40.0, 84);
        let s = if y > 875.0 { mix([0.20, 0.27, 0.10], [0.42, 0.46, 0.22], g) } else if y > land { mix([0.12, 0.15, 0.09], [0.26, 0.27, 0.17], g) } else { s };
        mix(s, bark.map(|v| v * k), e / 1.2)
    });
    (d, t)
}
fn between(name: &str, sky: C, bark: C) -> (f32, f32) {
    let (d, t) = branches(sky, bark);
    let m = d.sky(name).expect("a sky");
    let at = |x: f32, y: f32| t[y as usize * W + x as usize];
    // (gaps: three pixels from any branch)
    let open = |x: f32, y: f32| [(0.0, 0.0), (3.0, 0.0), (-3.0, 0.0), (0.0, 3.0), (0.0, -3.0)].iter().all(|(a, b)| at((x + a).clamp(0.0, W as f32 - 1.0), (y + b).clamp(0.0, H as f32 - 1.0)) == 0.0);
    let (gaps, wood) = (share(&m, |x, y| y < 760.0 && open(x, y)), share(&m, |x, y| at(x, y) > 4.0));
    println!("{name}: gaps {gaps:.3}, wood {wood:.3}");
    (gaps, wood)
}
#[test]
fn white_sky_between_branches_is_sky() {
    let (gaps, wood) = between("white", [0.93, 0.94, 0.96], [0.30, 0.26, 0.23]);
    assert!(gaps > 0.93, "gaps {gaps}");
    assert!(wood < 0.1, "wood {wood}")
}
#[test]
fn bark_in_the_sun_is_no_sky() {
    let (gaps, wood) = between("bark", [0.50, 0.67, 0.80], [0.72, 0.62, 0.52]);
    assert!(gaps > 0.93, "gaps {gaps}");
    assert!(wood < 0.12, "wood {wood}")
}
// ------------------------------------------------------------------ none
#[test]
fn a_white_room_has_no_sky() {
    let d = Drawn::new(|x, y| {
        let wall = [0.91, 0.90, 0.88].map(|v| v - 0.10 * x / W as f32);
        if y > 760.0 { [0.45, 0.32, 0.22].map(|v| v + 0.06 * noise(x / 60.0, y / 4.0, 3)) } else if (900.0..1250.0).contains(&x) && (180.0..420.0).contains(&y) { mix([0.35, 0.2, 0.15], [0.2, 0.35, 0.3], noise(x / 50.0, y / 50.0, 4)) } else if (150.0..700.0).contains(&x) && (560.0..590.0).contains(&y) || (y > 590.0 && ((170.0..195.0).contains(&x) || (655.0..680.0).contains(&x))) { [0.28, 0.17, 0.10] } else { wall }
    });
    assert!(d.sky("room").is_none_or(|m| m.area() == 0.0))
}
/// A plain in the haze: the land goes over into the sky, with hills far away that are hardly there, and a tower that stands before it all.
fn plain(x: f32, y: f32) -> C {
    let grain = (hash(x as i64, y as i64, 61) - 0.5) * 0.02;
    let sky = mix([0.40, 0.58, 0.85], [0.69, 0.79, 0.91], y / PLAIN);
    let far = mix([0.69, 0.79, 0.91], [0.25, 0.35, 0.45], 0.10);
    let field = [0.20, 0.28, 0.12].map(|v| v + 0.10 * (noise(x / 40.0, y / 9.0, 63) - 0.5) + 0.05 * (noise(x / 3.0, y / 2.0, 65) - 0.5));
    let c = if y > PLAIN { mix([0.66, 0.76, 0.88], field, 1.0 - (-(y - PLAIN) / 45.0).exp()) } else if y > hill(x) { far } else { sky };
    let c = if tower(x, y) { [0.16, 0.13, 0.12] } else { c };
    c.map(|v| v + grain)
}
const PLAIN: f32 = 560.0;
fn hill(x: f32) -> f32 {
    PLAIN - 24.0 * (((x - 250.0) / 560.0).clamp(0.0, 1.0) * std::f32::consts::PI).sin() - 2.0 * cloud(x / 30.0, 0.0, 67)
}
fn tower(x: f32, y: f32) -> bool {
    (1150.0..1185.0).contains(&x) && (340.0..720.0).contains(&y)
}
/// The sky goes over into a land in haze as softly as the photo does: made darker by two stops or lighter by one and a half nothing is seen there that was not there before.
#[test]
fn a_hazy_horizon_has_no_edge() {
    let d = Drawn::new(plain);
    let m = d.sky("haze").expect("a sky");
    let of = |x: usize, y: usize| m.v[y * W + x] as f32 / 255.0;
    let lin = |v: f32| v.max(0.0).powf(2.2);
    // how light a row of some places is, as the photo has it and with the sky made lighter or darker
    let row = |x: usize, y: usize, stops: f32| (x..x + 24).map(|x| { let c = d.0[y * W + x]; lin(0.3 * c[0] + 0.5 * c[1] + 0.2 * c[2]) * (1.0 + of(x, y) * (stops.exp2() - 1.0)) }).sum::<f32>() / 24.0;
    let mut worst = [0f32; 3];
    for x in (10..W - 40).step_by(30).filter(|x| !(1100..1200).contains(x)) {
        // (the steepest of the mask within a hundredth of the height)
        let share = |y: usize| (x..x + 24).map(|x| of(x, y)).sum::<f32>() / 24.0;
        (480..680).for_each(|y| worst[0] = worst[0].max((share(y) - share(y + 10)).abs()));
        // (the photo gets darker downwards: so it does with a darker sky, but for the land in front)
        let above = row(x, 500, -2.0);
        (520..575).for_each(|y| worst[1] = worst[1].max(row(x, y, -2.0) / above));
        // (and with a lighter one no step is there that the photo has not)
        (500..640).for_each(|y| worst[2] = worst[2].max((row(x, y, 1.5) / row(x, y + 6, 1.5)).log2() - (row(x, y, 0.0) / row(x, y + 6, 0.0)).log2()));
    }
    let (sky, land) = (share(&m, |x, y| y < 480.0 && !tower(x, y)), share(&m, |_, y| y > 700.0));
    let edge = [(1145, true), (1155, false), (1180, false), (1190, true)].map(|(x, sky)| (360..500).filter(|y| (of(x, *y) > 0.9) == sky && (of(x, *y) < 0.1) != sky).count());
    println!("the steepest {:.2}, darker {:.2}, lighter {:.2}, sky {sky:.3}, land {land:.3}, the tower {edge:?}", worst[0], worst[1], worst[2]);
    assert!(sky > 0.98 && land < 0.02, "sky {sky}, land {land}");
    assert!(edge.iter().all(|n| *n > 130), "the tower: {edge:?}");
    assert!(worst[0] < 0.45, "the steepest place of the mask: {}", worst[0]);
    assert!(worst[1] < 1.6, "lighter than the darkened sky above: {}", worst[1]);
    assert!(worst[2] < 0.5, "a step where there is none: {} stops", worst[2])
}
