//! Noise of light that is known: the photograph without it is nearer to that light, and what there is of detail stays.
#[path = "../../media/tests/common/dng.rs"]
mod dng;
use pn_media::Light;
use pn_model::Develop;
use pn_vision::clean::clean;
use pn_vision::merge::stack::Noise;
use pn_vision::synth::Texture;

const W: u32 = 1100;
const H: u32 = 900;
/// Chance that is the same every time.
fn random(x: u32, y: u32, k: u32) -> f64 {
    let mut s = (x as u64) << 40 ^ (y as u64) << 16 ^ k as u64;
    let mut sum = 0.0;
    for _ in 0..6 {
        s = s.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (s ^ (s >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        sum += ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    (sum - 3.0) * std::f64::consts::SQRT_2
}
fn off(a: &Light, b: &Light, x0: usize, x1: usize) -> f64 {
    let (mut s, mut n) = (0.0, 0.0);
    for y in 20..a.h - 20 {
        for x in x0..x1 {
            let (p, q) = (a.at(x, y), b.at(x, y));
            s += (0..3).map(|c| (p[c] as f64 - q[c] as f64).powi(2)).sum::<f64>();
            n += 3.0
        }
    }
    f64::sqrt(s / n)
}
#[test]
fn noise_goes_and_detail_stays() {
    let dir = std::env::temp_dir().join(format!("pounce-clean-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let t = Texture::new(5);
    // at the left a wall, at the right stones; `twigs`: dense small things everywhere
    let see = |x: u32, y: u32| { let d = t.at(x as f64, y as f64) as f64; if x < W / 2 { [0.18, 0.16, 0.13] } else { [0.05 + 0.35 * d * d, 0.04 + 0.3 * d * d, 0.04 + 0.2 * d * d] } };
    // the colours of a sensor overlap more than those of a display
    let a = pn_color::Mat3([0.78, 0.2, 0.02, 0.1, 0.75, 0.15, 0.02, 0.2, 0.78]);
    let m = a.mul(&pn_color::Gamut::Rec2020.to_xyz().inverse()).0;
    let twigs = |x: u32, y: u32| { let v = 0.05 + 0.3 * (random(x / 2, y / 3, 9) * 0.2 + 0.5).clamp(0.0, 1.0); [v, v * 0.9, v * 0.7] };
    let shoot = |name: &str, noise: f64, see: &dyn Fn(u32, u32) -> [f64; 3]| {
        let f = dir.join(name);
        dng::write_by(&f, W, H, "2026:05:04 10:00:00", &m, |x, y| { let c = a.apply(see(x, y)); std::array::from_fn(|k| c[k] + (noise * (c[k] + 1e-3) / dng::NEUTRAL[k]).sqrt() * random(x, y, k as u32)) }, vec![]);
        pn_media::light(&f, &Develop { noise: Some(0), sharpness: Some(0), ..Default::default() }).unwrap()
    };
    let (truth, noisy) = (shoot("a.dng", 0.0, &see), shoot("b.dng", 2.5e-3, &see));
    let n = Noise::of(&noisy);
    // what the noise is, where nothing but noise is (and the stones are none)
    let wide = off(&noisy, &truth, 30, W as usize / 2 - 30).powi(2);
    let says = n.var(0.16) as f64;
    println!("{says:.6} of {wide:.6}");
    let t0 = std::time::Instant::now();
    let l = clean(&noisy, n.shot, n.read, 1.0, &|_| true).unwrap();
    let (wall, stones) = ((30, W as usize / 2 - 30), (W as usize / 2 + 30, W as usize - 30));
    let (a, b) = (off(&noisy, &truth, wall.0, wall.1), off(&l, &truth, wall.0, wall.1));
    let (c, d) = (off(&noisy, &truth, stones.0, stones.1), off(&l, &truth, stones.0, stones.1));
    println!("{n:?} {:?}\nwall {a:.5} -> {b:.5}, stones {c:.5} -> {d:.5}", t0.elapsed());
    assert!(b < a * 0.3 && d < c * 0.4, "{b} of {a}, {d} of {c}");
    // thin red things keep their colour
    let threads = |x: u32, _: u32| if x % 40 < 3 { [0.22, 0.07, 0.06] } else { [0.16, 0.15, 0.14] };
    let (red, some) = (shoot("e.dng", 0.0, &threads), shoot("f.dng", 8e-4, &threads));
    let k = Noise::of(&some);
    let thin = clean(&some, k.shot, k.read, 1.0, &|_| true).unwrap();
    let colour = |l: &Light| (40..l.h - 40).flat_map(|y| (1..27).map(move |i| (i * 40 + 1, y))).map(|(x, y)| { let p = l.at(x, y); (p[0] - p[1]) as f64 }).sum::<f64>();
    println!("red threads {:.3}, noisy {:.3}", colour(&thin) / colour(&red), colour(&some) / colour(&red));
    assert!(colour(&thin) > 0.55 * colour(&red), "{}", colour(&thin) / colour(&red));
    // no spots of colour are left on the wall: red and blue against green, over squares of 6 and of 24 pixels, and from one pixel to the next
    let spots = |l: &Light, n: usize| {
        let (mut s, mut k) = (0.0, 0.0);
        for y in (24..l.h - 24 - n).step_by(n) {
            for x in (wall.0..wall.1 - n).step_by(n) {
                let mut m = [0f64; 2];
                (0..n * n).for_each(|i| { let (p, q) = (l.at(x + i % n, y + i / n), truth.at(x + i % n, y + i / n)); m[0] += ((p[0] - p[1]) - (q[0] - q[1])) as f64; m[1] += ((p[2] - p[1]) - (q[2] - q[1])) as f64 });
                s += (m[0] / (n * n) as f64).powi(2) + (m[1] / (n * n) as f64).powi(2);
                k += 2.0
            }
        }
        f64::sqrt(s / k)
    };
    for (n, most) in [(1, 0.06), (6, 0.2), (24, 0.5)] {
        println!("spots of {n}: {:.6} -> {:.6}", spots(&noisy, n), spots(&l, n));
        assert!(spots(&l, n) < spots(&noisy, n) * most, "spots of {n}: {} of {}", spots(&l, n), spots(&noisy, n))
    }
    // its light is as bright as it was
    let mean = |l: &Light| { let mut s = 0.0; for y in 20..l.h - 20 { for x in wall.0..wall.1 { s += l.at(x, y)[1] as f64 } } s / ((l.h - 40) * (wall.1 - wall.0)) as f64 };
    assert!((mean(&l) / mean(&noisy) - 1.0).abs() < 0.004, "{} {}", mean(&l), mean(&noisy));
    // where it is put together of tiles, nothing is seen
    let step = 704;
    let edge = |x: usize| (40..l.h - 40).map(|y| (l.at(x, y)[1] - l.at(x - 1, y)[1]) as f64).sum::<f64>().abs() / (l.h - 80) as f64;
    let others = (step - 40..step - 4).map(edge).fold(0.0, f64::max);
    assert!(edge(step) < others * 1.5 + 2e-4, "{} {others}", edge(step));
    // nothing of it is nothing
    let same = clean(&noisy, n.shot, n.read, 0.0, &|_| true).unwrap();
    assert!(off(&same, &noisy, wall.0, stones.1) < a * 0.02);
    // of small things that differ by more than noise does, nothing goes: in a photograph with little noise the network is no worse than none
    let (truth, little) = (shoot("c.dng", 0.0, &twigs), shoot("d.dng", 6e-5, &twigs));
    let l = clean(&little, 6e-5, 1e-6, 1.0, &|_| true).unwrap();
    let (was, is) = (off(&little, &truth, 30, 1070), off(&l, &truth, 30, 1070));
    println!("twigs {was:.5} -> {is:.5}");
    assert!(is < was * 1.15, "{is} of {was}");
    std::fs::remove_dir_all(&dir).unwrap();
}
