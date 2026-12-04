//! Makes the decisions of `pn_vision::sky` (crates/vision/src/sky/trees.bin) from pictures whose sky is known: scenes that are drawn here, and stills of the scenes of
//! pn-testgen with their skies (pairs NAME-pic.png and NAME-sky.png, the sky magenta: `gen still` with shaders whose sky is that colour). Nothing of anybody else's.
//!
//! `sky_train DIR OUT` (DIR: the pairs). The same pictures make the same file. The file that comes with the program is two sets, one after the other, whose mean
//! is taken: GROUNDS=8 and GROUNDS=9, each with DRAWN=3000 EACH=5 TREES=100 PER=300, of 204 pairs:
//! the scenes ocean_golden, alpine_lake, dunes, cloud_ridge, milky_way, aurora, desert_road, rice_terraces, highway_dusk with the seeds 2 to 8 at 0.4, 2.3 and 4.7 s
//! (`gen still SCENE --t T --seed S --size 480x270`, or 270x480 where seed and the number of the moment add up to a multiple of four, `--spp 6 --dur 6`; their sky
//! the same with `PN_TESTGEN_SHADERS` set to shaders whose primary rays that miss everything return the colour (0.5, 0, 0.5)), and city_neon, still_life,
//! portrait, waterfall, forest_path with the seeds 2 to 4 at 1.7 seed − 2 s, which have none. The kit (seed 1) is not among them.
use pn_base::*;
use pn_vision::frames::Picture;
use pn_vision::sky::look::{Looks, V3, again, first, small};
use pn_vision::sky::trees::{DEEP, Forest, Tree};
use rayon::prelude::*;

// ------------------------------------------------------------------ numbers by chance, always the same
#[derive(Clone)]
struct Dice(u64);
impl Dice {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn of(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.next()
    }
    fn is(&mut self, p: f64) -> bool {
        self.next() < p
    }
    fn pick(&mut self, n: usize) -> usize {
        ((self.next() * n as f64) as usize).min(n - 1)
    }
}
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
fn fbm(mut x: f64, mut y: f64, s: u64, n: u64) -> f64 {
    let (mut a, mut r, mut t) = (0.5, 0.0, 0.0);
    for k in 0..n {
        r += a * noise(x, y, s + k);
        t += a;
        (x, y) = (x * 1.6 - y * 1.2 + 3.1, x * 1.2 + y * 1.6 + 7.7);
        a *= 0.5
    }
    r / t
}
type C = [f64; 3];
fn mix(a: C, b: C, t: f64) -> C {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t.clamp(0.0, 1.0))
}
fn times(a: C, k: f64) -> C {
    a.map(|v| v * k)
}
// ------------------------------------------------------------------ scenes
struct Shot {
    p: Picture,
    /// 1: sky.
    t: Vec<f32>,
}
/// A sky: a colour at every place.
fn sky(d: &mut Dice) -> Box<dyn Fn(f64, f64) -> C + Sync + Send> {
    let s = (d.next() * 1e9) as u64;
    let grey = d.of(0.35, 0.95);
    let (top, low): (C, C) = match d.pick(8) {
        0 | 1 => ([d.of(0.1, 0.4), d.of(0.3, 0.6), d.of(0.6, 0.95)], [d.of(0.55, 0.85), d.of(0.7, 0.9), d.of(0.8, 1.0)]),
        2 => ([d.of(0.2, 0.5), d.of(0.4, 0.7), d.of(0.65, 0.95)], [d.of(0.4, 0.7), d.of(0.55, 0.8), d.of(0.8, 1.0)]),
        3 => ([grey, grey * d.of(0.98, 1.03), grey * d.of(0.98, 1.06)], [grey * d.of(0.9, 1.1), grey * d.of(0.9, 1.1), grey * d.of(0.9, 1.1)]),
        4 => ([d.of(0.15, 0.45), d.of(0.15, 0.4), d.of(0.3, 0.6)], [d.of(0.8, 1.0), d.of(0.45, 0.8), d.of(0.2, 0.5)]),
        5 => ([d.of(0.45, 0.8), d.of(0.35, 0.6), d.of(0.15, 0.4)], [d.of(0.7, 1.0), d.of(0.5, 0.8), d.of(0.2, 0.5)]),
        6 => ([d.of(0.01, 0.12), d.of(0.03, 0.2), d.of(0.06, 0.3)], [d.of(0.05, 0.3), d.of(0.08, 0.35), d.of(0.1, 0.4)]),
        _ => ([d.of(0.3, 0.6), d.of(0.4, 0.65), d.of(0.5, 0.75)], [d.of(0.7, 0.95), d.of(0.7, 0.95), d.of(0.7, 0.95)]),
    };
    let power = d.of(0.6, 1.8);
    let dark = top[1] < 0.25;
    let clouds = d.pick(5);
    let (sx, sy, cover, hard) = (d.of(0.8, 5.0), d.of(1.5, 9.0), d.of(0.36, 0.62), if d.is(0.4) { d.of(6.0, 25.0) } else { d.of(1.5, 6.0) });
    let cc: C = match d.pick(5) {
        0 | 1 => times([1.0, 1.0, 1.0], d.of(0.75, 1.0)),
        2 => times([1.0, 0.98, 0.96], d.of(0.4, 0.75)),
        3 => times(top, d.of(0.1, 0.5)),
        _ => [d.of(0.8, 1.0), d.of(0.55, 0.85), d.of(0.35, 0.7)],
    };
    let cc = if dark { mix(times(cc, 0.3), top, 0.3) } else { cc };
    let shade = d.of(0.0, 0.5);
    let near = d.of(0.0, 1.2);
    let sun = d.is(0.35).then(|| (d.of(0.1, 1.6), d.of(0.1, 0.6), d.of(0.008, 0.12), d.of(0.5, 3.0)));
    let stars = if dark && d.is(0.7) { d.of(0.0, 0.012) } else { 0.0 };
    let band = (dark && d.is(0.5)).then(|| (d.of(-1.5, 1.5), d.of(0.1, 0.5)));
    let streaks = clouds == 4;
    // lit at their edges and dark inside, or the other way round; a second layer above the first
    let core = d.is(0.45).then(|| (d.of(0.2, 1.1), d.of(2.0, 9.0)));
    let edge: C = mix(cc, [1.0, 0.97, 0.9], d.of(0.0, 0.8));
    // against the light: dark clouds with bright edges over most of it, the light between them
    let back = clouds > 0 && d.is(0.3);
    let (cc, edge, core, cover, low) = match back {
        true => (times([1.0, 0.92, 0.8], d.of(0.08, 0.35)), [d.of(0.85, 1.0), d.of(0.75, 0.95), d.of(0.5, 0.8)], Some((d.of(0.5, 1.0), d.of(2.0, 6.0))), d.of(0.25, 0.48), [d.of(0.8, 1.0), d.of(0.65, 0.9), d.of(0.35, 0.7)]),
        false => (cc, edge, core, cover, low),
    };
    let layer = d.is(0.3).then(|| (d.of(0.6, 3.0), d.of(3.0, 14.0), d.of(0.4, 0.6), d.of(0.2, 0.8)));
    let warp = d.of(0.0, 0.6);
    Box::new(move |x, y| {
        let mut c = mix(top, low, (y * 1.3).clamp(0.0, 1.0).powf(power));
        if clouds > 0 {
            // (clouds that go away from the camera are smaller near the horizon)
            let k = 1.0 + near * (y * 2.0).min(2.0);
            let (u, v) = (x * sx * k, if streaks { y * sy * 2.5 * k } else { y * sy * k });
            let (u, v) = (u + warp * (noise(u * 2.0, v * 2.0, s + 21) - 0.5), v + warp * (noise(u * 2.0, v * 2.0, s + 22) - 0.5));
            if let Some((a, b, t, k)) = layer {
                c = mix(c, times([1.0, 1.0, 1.0], 0.9 * (top[1] + 0.3).min(1.0)), k * ((fbm(x * a, y * b, s + 31, 4) - t) * 4.0).clamp(0.0, 1.0))
            }
            let n = fbm(u, v, s, 5);
            let a = ((n - cover) * hard).clamp(0.0, 1.0);
            let sh = 1.0 - shade * fbm(u * 2.3 + 5.0, v * 2.3, s + 11, 4);
            let q = match core {
                Some((deep, fast)) => mix(edge, times(cc, 1.0 - deep.min(0.9)), ((n - cover) * fast).clamp(0.0, 1.0)),
                None => times(cc, sh),
            };
            c = mix(c, q, a)
        }
        if let Some((a, b, r, k)) = sun {
            let q = (x - a).hypot(y - b);
            c = mix(c, [1.0, 0.95, 0.82], k * (-(q / r).powi(2)).exp() + 0.4 * k * (-q / (3.0 * r)).exp())
        }
        if let Some((m, b)) = band {
            let q = (x * m - y + 0.3) / b;
            let n = fbm(x * 6.0, y * 6.0, s + 5, 5);
            c = mix(c, [0.55 * n + 0.1, 0.6 * n + 0.08, 0.6 * n + 0.1], 0.8 * (-q * q).exp())
        }
        if stars > 0.0 && hash((x * 300.0) as i64, (y * 300.0) as i64, s) < stars {
            c = mix(c, [1.0, 1.0, 1.0], hash((x * 300.0) as i64, (y * 300.0) as i64, s + 1))
        }
        c
    })
}
/// How many kinds of ground are drawn: 8 leaves out the last one, snow in patches on rock (the first set of the file was made without it).
static GROUNDS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(9);
/// What is not sky: a colour at every place.
fn ground(d: &mut Dice) -> Box<dyn Fn(f64, f64) -> C + Sync + Send> {
    let s = (d.next() * 1e9) as u64;
    let bright = d.of(0.5, 1.3);
    let col: C = match d.pick(9) {
        0 | 1 => [d.of(0.2, 0.5), d.of(0.35, 0.6), d.of(0.1, 0.3)],
        2 => { let g = d.of(0.3, 0.7); [g, g * d.of(0.85, 1.0), g * d.of(0.75, 1.0)] }
        3 => [d.of(0.5, 0.8), d.of(0.3, 0.55), d.of(0.15, 0.4)],
        4 => times([1.0, 1.0, 1.03], d.of(0.7, 1.0)),
        5 => times([1.0, 0.95, 1.0], d.of(0.03, 0.2)),
        6 => [d.of(0.05, 0.3), d.of(0.15, 0.45), d.of(0.25, 0.55)],
        7 => { let g = d.of(0.1, 0.4); [g * 0.9, g, g * 1.15] }
        _ => [d.of(0.1, 0.9), d.of(0.1, 0.9), d.of(0.1, 0.9)],
    };
    let col = times(col, bright);
    let (a, b) = (d.of(3.0, 60.0), d.of(3.0, 90.0));
    let depth = d.of(0.1, 1.2);
    let fall = d.of(-0.6, 0.6);
    match d.pick(GROUNDS.load(std::sync::atomic::Ordering::Relaxed)) {
        0..=2 => Box::new(move |x, y| times(col, (1.0 - 0.5 * depth + depth * fbm(x * a, y * b, s, 5)) * (1.0 + fall * (y - 0.5)))),
        // snow lying in patches on dark rock, as white as clouds
        8 => { let (u, v, t) = (d.of(4.0, 30.0), d.of(4.0, 30.0), d.of(0.35, 0.65)); let (rock, snow) = (times([1.0, 0.98, 1.0], d.of(0.12, 0.45)), times([1.0, 1.0, 1.03], d.of(0.8, 0.98))); let k = d.of(4.0, 40.0); Box::new(move |x, y| mix(rock, snow, (fbm(x * u + y * 2.0, y * v, s, 4) - t) * k)) }
        // soft: sand, snow, a field far away, what shines
        3 => { let (f, w) = (d.of(0.5, 3.0), d.of(0.02, 0.2)); let tone = col; Box::new(move |x, y| { let n = fbm(x * f, y * f * 2.0, s, 3); let r = (fbm(x * 8.0, y * 8.0, s + 3, 2) * 60.0).sin() * 0.03; times(tone, 0.75 + 0.5 * ((n - 0.5) * 6.0).tanh() * (1.0 - w) * 0.5 + r) }) }
        // water
        4 => { let (u, v, k) = (d.of(8.0, 40.0), d.of(40.0, 160.0), d.of(0.05, 0.5)); let glit = d.is(0.4).then(|| d.of(0.2, 1.5)); Box::new(move |x, y| { let n = fbm(x * u, y * v, s, 3); let mut c = times(col, 0.7 + k * (n - 0.5) * 2.0 + 0.2 * y); if let Some(g) = glit { let w = (-((x - g) / (0.05 + 0.25 * y)).powi(2)).exp(); if n * w > 0.45 { c = [1.0, 0.95, 0.8] } } c }) }
        // houses
        5 => { let (u, v) = (d.of(8.0, 30.0), d.of(8.0, 26.0)); let lit = d.is(0.3); let (w0, n0) = (d.of(0.3, 0.9), d.of(0.02, 0.1)); Box::new(move |x, y| { let (p, q) = ((x * u).fract(), (y * v).fract()); let wall = w0 * (0.7 + 0.5 * hash((x * 1.7) as i64, 0, s)) + n0 * (noise(x * 60.0, y * 60.0, s) - 0.5); if p > 0.28 && p < 0.72 && q > 0.25 && q < 0.75 { if lit && hash((x * u) as i64, (y * v) as i64, s) > 0.6 { [0.95, 0.8, 0.45] } else { [0.12, 0.16, 0.2] } } else { [wall, wall * 0.95, wall * 0.88] } }) }
        // light and shadow on rocks and snow
        6 => { let (u, v, t) = (d.of(4.0, 20.0), d.of(4.0, 20.0), d.of(0.35, 0.6)); let lo = times(col, d.of(0.15, 0.5)); Box::new(move |x, y| { let n = fbm(x * u + y * 3.0, y * v, s, 5); mix(lo, col, (n - t) * 12.0) }) }
        // a road, a floor
        _ => { let g = d.of(0.1, 0.5); let mid = d.of(0.5, 1.2); Box::new(move |x, y| { let w = 0.02 + (y - 0.4).max(0.0) * 0.9; let n = 0.06 * (noise(x * 90.0, y * 120.0, s) - 0.5); if (x - mid).abs() < w { [g + n, g + n, g + n] } else { times(col, 0.8 + 0.4 * noise(x * 30.0, y * 70.0, s)) } }) }
    }
}
fn scene(seed: u64) -> Shot {
    let mut d = Dice(seed.wrapping_mul(7919) + 13);
    let d = &mut d;
    let (w, h) = [(480usize, 270usize), (480, 270), (270, 480), (360, 270)][d.pick(4)];
    let wide = w as f64 / h as f64;
    let s = (d.next() * 1e9) as u64;
    let up = sky(d);
    let (far, near) = (ground(d), ground(d));
    // where the sky ends
    let base = d.of(0.12, 0.92);
    let (amp, rough, lean, vee) = (if d.is(0.3) { 0.0 } else { d.of(0.02, 0.35) }, d.of(0.5, 4.0), if d.is(0.25) { d.of(-0.35, 0.35) } else { 0.0 }, if d.is(0.2) { d.of(-0.4, 0.4) } else { 0.0 });
    let (mode, step) = (d.pick(10), d.of(2.0, 8.0));
    let fine = if d.is(0.5) { d.of(0.0, 0.05) } else { 0.0 };
    let ends = move |x: f64| {
        let mut y = base + lean * (x - wide / 2.0) + vee * (x - wide / 2.0).abs();
        y += match mode {
            0 | 1 => amp * (hash((x * step).floor() as i64, 3, s) - 0.5) * 2.0,
            _ => amp * (fbm(x * rough, 1.0, s, 6) - 0.5) * 2.0,
        };
        y + fine * (noise(x * 40.0, 0.0, s + 2) - 0.5)
    };
    // a second, nearer thing
    let second = d.is(0.5).then(|| (d.of(0.05, 0.35), d.of(0.02, 0.2), d.of(0.6, 3.0)));
    // haze where the ground begins
    let haze = if d.is(0.35) { (d.of(0.1, 0.95), d.of(0.02, 0.25)) } else { (0.0, 1.0) };
    let kind = d.pick(20);
    // what stands before it
    let poles: Vec<(f64, f64, f64)> = if d.is(0.2) { (0..1 + d.pick(4)).map(|_| (d.of(0.0, wide), d.of(0.003, 0.015), d.of(0.0, 0.5))).collect() } else { vec![] };
    let cables: Vec<(f64, f64, f64)> = if d.is(0.15) { (0..1 + d.pick(4)).map(|_| (d.of(0.0, 0.5), d.of(-0.2, 0.3), d.of(0.002, 0.005))).collect() } else { vec![] };
    let trees: Vec<(f64, f64, f64, f64)> = if d.is(0.2) { (0..1 + d.pick(3)).map(|_| (d.of(0.0, wide), d.of(0.1, 0.6), d.of(0.06, 0.3), d.of(0.3, 0.5))).collect() } else { vec![] };
    let person = d.is(0.12).then(|| (d.of(0.2, wide - 0.2), d.of(0.15, 0.5), d.of(0.05, 0.14), [d.of(0.05, 0.8), d.of(0.05, 0.8), d.of(0.05, 0.8)]));
    let block = d.is(0.15).then(|| (d.of(0.2, wide - 0.2), d.of(0.1, 0.5), d.of(0.1, 0.45), d.of(0.3, 1.0), d.is(0.6)));
    let plane = d.is(0.06).then(|| (d.of(0.2, wide - 0.2), d.of(0.1, 0.5), d.of(0.3, 0.7)));
    let gate = (kind == 0).then(|| (d.of(0.3, wide - 0.3), d.of(0.12, 0.55), d.of(0.02, 0.3), d.of(0.5, 0.95), d.is(0.4)));
    let mirror = (kind == 3).then(|| (d.of(0.02, 0.2), d.of(0.5, 0.95), d.of(0.02, 0.12)));
    let none = kind == 1;
    // a street: houses whose walls may be light and even, up to the upper edge or not, the sky between them
    let street: Vec<(f64, f64, f64, f64, C, f64, f64, f64)> = if kind == 4 || kind == 5 {
        (0..1 + d.pick(5))
            .map(|_| {
                let light = d.of(0.35, 0.97);
                let wall = [light * d.of(0.9, 1.05), light * d.of(0.88, 1.0), light * d.of(0.8, 1.0)];
                (d.of(-0.3, wide), d.of(0.15, 0.9), if d.is(0.4) { -0.1 } else { d.of(-0.05, 0.6) }, d.of(-0.15, 0.15), wall, d.of(6.0, 30.0), d.of(5.0, 25.0), d.of(0.0, 1.0))
            })
            .collect()
    } else {
        vec![]
    };
    let all = kind == 2;
    let dark = d.of(0.05, 0.35);
    let grain = if d.is(0.5) { d.of(0.0, 0.03) } else { 0.008 };
    let at = |x: f64, y: f64| -> (C, bool) {
        if none {
            return (near(x, y), false);
        }
        let edge = ends(x);
        let mut c = if all || y < edge { (up(x, y), true) } else {
            let k = haze.0 * (-(y - edge) / haze.1).exp();
            (mix(far(x, y), up(x, edge), k), false)
        };
        if all {
            return c;
        }
        if let Some((a, b, f)) = second && y > edge.max(base) + a * 0.5 + b * (fbm(x * f, 9.0, s + 7, 5) - 0.5) * 2.0 && y > edge {
            c = (near(x, y), false)
        }
        if let Some((a, k, wave)) = mirror {
            let shore = base + amp + a;
            if y > shore {
                let n = wave * (noise(x * 20.0, y * 90.0, s + 3) - 0.5);
                let r = 2.0 * shore - y + n;
                let seen = if r < ends(x) { up(x, r.max(0.0)) } else { far(x, r) };
                c = (times(seen, k).map(|v| v + n * 0.5), false)
            }
        }
        if trees.iter().any(|(cx, cy, r, t)| ((x - cx).hypot((y - cy) * 0.9) < *r && fbm(x * 30.0, y * 30.0, s + 4, 4) > *t) || ((x - cx).abs() < 0.05 * r + 0.004 && y > *cy)) {
            let g = dark * (0.5 + 1.2 * noise(x * 80.0, y * 80.0, s));
            c = ([g * 0.8, g, g * 0.5], false)
        }
        for (x0, w0, top, lean, wall, u, v, glass) in &street {
            let x1 = x0 + w0 + lean * (1.0 - y);
            if x >= *x0 + lean * (1.0 - y) && x < x1 && y > *top {
                let (p, q) = (((x - x0) * u).fract(), ((y - top) * v).fract());
                let window = p > 0.25 && p < 0.75 && q > 0.2 && q < 0.7;
                c = (if window { mix([0.15, 0.18, 0.22], up(x, y), glass * 0.6) } else { times(*wall, 0.96 + 0.06 * noise(x * 50.0, y * 50.0, s + 9)) }, false)
            }
        }
        if let Some((cx, cy, r, f)) = person {
            let body = (x - cx).abs() < r * 1.9 - 0.5 * (cy + 2.5 * r - y).max(0.0) && y > cy + r * 1.1;
            if (x - cx).hypot(y - cy) < r { c = ([0.78, 0.58, 0.48], false) } else if body { c = (times(f, 0.7 + 0.5 * noise(x * 40.0, y * 40.0, s)), false) }
        }
        if let Some((cx, cy, r, v, win)) = block && (x - cx).abs() < r && y > cy {
            let hole = win && ((x * 9.0).fract() - 0.5).abs() < 0.2 && ((y * 7.0).fract() - 0.5).abs() < 0.25;
            c = (if hole { [0.2, 0.22, 0.25] } else { times([1.0, 0.98, 0.95], v * (0.97 + 0.06 * noise(x * 40.0, y * 40.0, s))) }, false)
        }
        if let Some((cx, cy, v)) = plane && (((x - cx).abs() < 0.13 && (y - cy).abs() < 0.016) || ((x - cx).abs() < 0.025 && (y - cy).abs() < 0.07)) {
            c = ([v, v, v * 1.05], false)
        }
        if poles.iter().any(|(a, b, t)| (x - a).abs() < *b && y > *t) || cables.iter().any(|(a, b, t)| (y - a - b * (x - wide / 2.0).powi(2)).abs() < *t) {
            c = (times([1.0, 0.9, 0.85], dark * 0.6), false)
        }
        if let Some((cx, r, a, b, round)) = gate {
            let inside = (x - cx).abs() < r && y > a && y < b && (!round || y > a + r * 0.6 || ((x - cx) / r).powi(2) + ((y - a - r * 0.6) / (r * 0.6)).powi(2) < 1.0);
            if !inside { c = (near(x, y), false) }
        }
        c
    };
    let mut bgra = Vec::with_capacity(w * h * 4);
    let mut t = Vec::with_capacity(w * h);
    let mut n = d.clone();
    for j in 0..h {
        for i in 0..w {
            let (mut c, mut k) = ([0.0; 3], 0.0);
            for (a, b) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let (q, is) = at((i as f64 + a) / h as f64, (j as f64 + b) / h as f64);
                (0..3).for_each(|q_| c[q_] += q[q_] / 4.0);
                k += is as u8 as f64 / 4.0
            }
            let g = [0, 1, 2].map(|_| (n.next() + n.next() - 1.0) * grain);
            bgra.extend([c[2] + g[0], c[1] + g[1], c[0] + g[2], 1.0].map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8));
            t.push(k as f32)
        }
    }
    Shot { p: Picture { w: w as u32, h: h as u32, bgra }, t }
}
/// Pairs of a folder.
fn pairs(dir: &std::path::Path) -> Result<Vec<Shot>> {
    let mut names: Vec<std::path::PathBuf> = std::fs::read_dir(dir)?.flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().ends_with("-pic.png")).collect();
    names.sort();
    names
        .par_iter()
        .map(|f| {
            let a = pn_media::load_image(f)?;
            let of = |c: &[f32; 4]| [c[2], c[1], c[0], 1.0].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
            let p = Picture { w: a.w, h: a.h, bgra: a.px.iter().flat_map(of).collect() };
            let m = std::path::PathBuf::from(f.to_string_lossy().replace("-pic.png", "-sky.png"));
            let t = match m.is_file() {
                true => pn_media::load_image(&m)?.px.iter().map(|c| (((c[0] + c[2]) / 2.0 - c[1]) / 0.28).clamp(0.0, 1.0)).map(|v| (v > 0.5) as u8 as f32).collect(),
                false => vec![0.0; (a.w * a.h) as usize],
            };
            Ok(Shot { p, t })
        })
        .collect()
}
/// The same picture as another camera, another curve, another light would have it, a part of it, mirrored.
fn otherwise(s: &Shot, seed: u64) -> Shot {
    let mut d = Dice(seed.wrapping_mul(104729) + 5);
    let d = &mut d;
    let (w, h) = (s.p.w as usize, s.p.h as usize);
    let k = if d.is(0.6) { d.of(0.55, 1.0) } else { 1.0 };
    let (cw, ch) = (((w as f64 * k) as usize).max(32), ((h as f64 * k) as usize).max(32));
    let (x0, y0) = ((d.next() * (w - cw) as f64) as usize, (d.next() * (h - ch) as f64) as usize);
    let flip = d.is(0.5);
    let gain = 2f64.powf(d.of(-1.2, 0.8));
    let wb = [d.of(0.8, 1.25), 1.0, d.of(0.8, 1.25)];
    let sat = d.of(0.35, 1.3);
    let curve = d.pick(6);
    let (gamma, foot) = (d.of(0.65, 1.5), d.of(0.0, 0.12));
    let tf = [pn_color::Transfer::SLog3, pn_color::Transfer::NLog, pn_color::Transfer::AppleLog, pn_color::Transfer::DLog][d.pick(4)];
    let lift = d.of(0.0, 0.08);
    let grain = if d.is(0.5) { d.of(0.0, 0.03) } else { 0.0 };
    let (mut bgra, mut t) = (Vec::with_capacity(cw * ch * 4), Vec::with_capacity(cw * ch));
    for j in 0..ch {
        for i in 0..cw {
            let q = (y0 + j) * w + x0 + if flip { cw - 1 - i } else { i };
            let c: C = [2, 1, 0].map(|k| s.p.bgra[q * 4 + k] as f64 / 255.0);
            let y = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
            let c: C = std::array::from_fn(|k| {
                let v = (y + (c[k] - y) * sat).max(0.0);
                let l = v.powf(2.2) * gain * wb[k];
                match curve {
                    0 | 1 => v,
                    2 | 3 => foot + (1.0 - foot) * l.max(0.0).powf(gamma / 2.2),
                    _ => tf.encode(l) + lift,
                }
            });
            let g = [0, 1, 2].map(|_| (d.next() + d.next() - 1.0) * grain);
            bgra.extend([c[2] + g[0], c[1] + g[1], c[0] + g[2], 1.0].map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8));
            t.push(s.t[q])
        }
    }
    Shot { p: Picture { w: cw as u32, h: ch as u32, bgra }, t }
}
// ------------------------------------------------------------------ making the decisions
const BINS: usize = 64;
/// Rows of numbers in bins, and what each of them is.
struct Rows {
    x: Vec<Vec<u8>>,
    y: Vec<f32>,
    w: Vec<f32>,
    cuts: Vec<Vec<f32>>,
}
impl Rows {
    fn new(x: Vec<Vec<f32>>, y: Vec<f32>, w: Vec<f32>) -> Rows {
        let cuts: Vec<Vec<f32>> = x
            .par_iter()
            .map(|c| {
                let mut v: Vec<f32> = c.iter().step_by((c.len() / 20_000).max(1)).copied().collect();
                v.sort_by(f32::total_cmp);
                let mut q: Vec<f32> = (1..BINS).map(|k| v[(k * v.len() / BINS).min(v.len() - 1)]).collect();
                q.dedup();
                q
            })
            .collect();
        let x = x.par_iter().zip(&cuts).map(|(c, q)| c.iter().map(|v| q.partition_point(|t| *v > *t) as u8).collect()).collect();
        Rows { x, y, w, cuts }
    }
}
fn forest(r: &Rows, trees: usize, rate: f32) -> Forest {
    let n = r.y.len();
    let mut f = vec![0f32; n];
    let mut out = vec![];
    for t in 0..trees {
        let (g, hs): (Vec<f32>, Vec<f32>) = (0..n).into_par_iter().map(|i| { let p = 1.0 / (1.0 + (-f[i]).exp()); ((r.y[i] - p) * r.w[i], (p * (1.0 - p)).max(1e-4) * r.w[i]) }).unzip();
        let mut leaf = vec![0u8; n];
        let mut asks = [(0u16, 0f32); DEEP];
        // (a part of the columns for every tree: they are less alike)
        let mut d = Dice(t as u64 * 31 + 7);
        let cols: Vec<usize> = (0..r.x.len()).filter(|_| d.is(0.6)).collect();
        for level in 0..DEEP {
            let leaves = 1 << level;
            let best = cols
                .par_iter()
                .map(|c| {
                    let mut hist = vec![[0f64; 2]; leaves * BINS];
                    let x = &r.x[*c];
                    for i in 0..n {
                        let k = &mut hist[leaf[i] as usize * BINS + x[i] as usize];
                        k[0] += g[i] as f64;
                        k[1] += hs[i] as f64
                    }
                    let mut gain = vec![0f64; BINS];
                    for l in 0..leaves {
                        let row = &hist[l * BINS..(l + 1) * BINS];
                        let (tg, th) = row.iter().fold((0.0, 0.0), |a, v| (a.0 + v[0], a.1 + v[1]));
                        let (mut lg, mut lh) = (0.0, 0.0);
                        for b in 0..BINS - 1 {
                            lg += row[b][0];
                            lh += row[b][1];
                            let (rg, rh) = (tg - lg, th - lh);
                            gain[b] += lg * lg / (lh + 20.0) + rg * rg / (rh + 20.0) - tg * tg / (th + 20.0)
                        }
                    }
                    let (b, v) = gain.iter().enumerate().take(r.cuts[*c].len()).fold((0, -1.0), |a, (b, v)| if *v > a.1 { (b, *v) } else { a });
                    (v, *c, b)
                })
                .reduce(|| (-1.0, 0, 0), |a, b| if b.0 > a.0 || b.0 == a.0 && b.1 < a.1 { b } else { a });
            let (_, c, b) = best;
            asks[level] = (c as u16, r.cuts[c][b]);
            let x = &r.x[c];
            leaf.par_iter_mut().enumerate().for_each(|(i, l)| *l |= ((x[i] as usize > b) as u8) << level);
        }
        let mut sum = [[0f64; 2]; 1 << DEEP];
        for i in 0..n {
            sum[leaf[i] as usize][0] += g[i] as f64;
            sum[leaf[i] as usize][1] += hs[i] as f64
        }
        let says: [f32; 1 << DEEP] = std::array::from_fn(|l| (rate as f64 * sum[l][0] / (sum[l][1] + 20.0)) as f32);
        f.par_iter_mut().zip(&leaf).for_each(|(v, l)| *v += says[*l as usize]);
        out.push(Tree { asks, says })
    }
    Forest(out)
}
/// What is said after the stages that there are.
fn said(stages: &[Forest], l: &Looks, s: &pn_vision::sky::look::Small) -> Vec<f32> {
    let mut p = vec![];
    for (k, f) in stages.iter().enumerate() {
        let e = if k == 0 { f.sum(l) } else { let mut all = l.all.clone(); all.extend(again(s, &p)); f.sum(&Looks { n: l.n, all }) };
        p = e.iter().map(|v| 1.0 / (1.0 + (-v).exp())).collect()
    }
    p
}
fn truth(s: &Shot, w: usize, h: usize) -> Vec<f32> {
    let m = pn_vision::sky::look::small(&Picture { w: s.p.w, h: s.p.h, bgra: s.t.iter().flat_map(|v| [(v * 255.0) as u8; 4]).collect() });
    assert_eq!((m.w, m.h), (w, h));
    m.c.iter().map(|c: &V3| c[0]).collect()
}
fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let (dir, out) = (a.get(1).context("sky_train DIR OUT")?, a.get(2).context("sky_train DIR OUT")?);
    let num = |k: &str, d: usize| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let (drawn, each, trees, per) = (num("DRAWN", 900), num("EACH", 4), num("TREES", 64), num("PER", 420));
    GROUNDS.store(num("GROUNDS", 9).clamp(8, 9), std::sync::atomic::Ordering::Relaxed);
    if let Ok(f) = std::env::var("SHEET") {
        // (to be looked at)
        let (tw, th, nx, ny) = (200usize, 112usize, 9usize, 9usize);
        let mut rgb = vec![0u8; tw * nx * th * ny * 3];
        for k in 0..nx * ny {
            let s = scene(k as u64 + 100);
            for y in 0..th {
                for x in 0..tw {
                    let (u, v) = (x * s.p.w as usize / tw, y * s.p.h as usize / th);
                    let q = v * s.p.w as usize + u;
                    let o = ((k / nx * th + y) * tw * nx + k % nx * tw + x) * 3;
                    for c in 0..3 { rgb[o + c] = (s.p.bgra[q * 4 + 2 - c] as f32 * if s.t[q] > 0.5 { 1.0 } else if y % 8 == 0 && x % 4 < 2 { 0.5 } else { 1.0 }) as u8 }
                }
            }
        }
        std::fs::write(f, pn_vision::synth::png(tw * nx, th * ny, &rgb))?;
        return Ok(());
    }
    let base = pairs(std::path::Path::new(dir))?;
    println!("{} pairs, {drawn} drawn scenes, {each} ways of each pair", base.len());
    let mut shots: Vec<Shot> = (0..drawn).into_par_iter().map(|k| { let s = scene(k as u64 + 100); if k % 3 == 0 { otherwise(&s, k as u64) } else { s } }).collect();
    // (fold: by what it is a picture of)
    let mut fold: Vec<usize> = (0..drawn).map(|k| k % 2).collect();
    let more: Vec<Shot> = (0..base.len() * each).into_par_iter().map(|k| { let s = &base[k / each]; if k % each == 0 { Shot { p: s.p.clone(), t: s.t.clone() } } else { otherwise(s, k as u64 + 7) } }).collect();
    fold.extend((0..more.len()).map(|k| (k / each / 3) % 2));
    shots.extend(more);
    println!("{} pictures", shots.len());
    // [fold or all][stage]
    let mut made: [Vec<Forest>; 3] = Default::default();
    for stage in 0..3 {
        let rows: Vec<(usize, Vec<Vec<f32>>, Vec<f32>, Vec<f32>)> = shots
            .par_iter()
            .enumerate()
            .map(|(k, s)| {
                let m = small(&s.p);
                let l = first(&m);
                let t = truth(s, m.w, m.h);
                let p = said(&made[1 - fold[k]], &l, &m);
                let mut d = Dice(k as u64 * 17 + stage as u64);
                let n = m.w * m.h;
                // everywhere, and more of them where sky and the rest meet
                let near = |i: usize| { let (x, y) = (i % m.w, i / m.w); [(3i32, 0i32), (-3, 0), (0, 3), (0, -3)].iter().any(|(a, b)| { let (u, v) = ((x as i32 + a).clamp(0, m.w as i32 - 1) as usize, (y as i32 + b).clamp(0, m.h as i32 - 1) as usize); (t[v * m.w + u] - t[i]).abs() > 0.5 }) };
                let mut at: Vec<usize> = vec![];
                while at.len() < per {
                    let i = d.pick(n);
                    if (t[i] - 0.5).abs() > 0.3 && (near(i) || at.len() < per * 4 / 5 || d.is(0.02)) {
                        at.push(i)
                    }
                }
                let mut all = l.all;
                if stage > 0 { all.extend(again(&m, &p)) }
                let x: Vec<Vec<f32>> = all.iter().map(|c| at.iter().map(|i| c[*i]).collect()).collect();
                let y: Vec<f32> = at.iter().map(|i| (t[*i] > 0.5) as u8 as f32).collect();
                (k, x, y, vec![1.0; per])
            })
            .collect();
        let gather = |of: &dyn Fn(usize) -> bool| -> Rows {
            let cols = rows[0].1.len();
            let x: Vec<Vec<f32>> = (0..cols).map(|c| rows.iter().filter(|r| of(fold[r.0])).flat_map(|r| r.1[c].iter().copied()).collect()).collect();
            Rows::new(x, rows.iter().filter(|r| of(fold[r.0])).flat_map(|r| r.2.clone()).collect(), rows.iter().filter(|r| of(fold[r.0])).flat_map(|r| r.3.clone()).collect())
        };
        let t0 = std::time::Instant::now();
        let f: Vec<Forest> = [0usize, 1, 2].iter().map(|k| if *k < 2 && stage == 2 { Forest::default() } else { forest(&gather(&|g| *k == 2 || g == *k), trees, 0.18) }).collect();
        println!("stage {stage}: {} columns, {:.1} s", rows[0].1.len(), t0.elapsed().as_secs_f64());
        drop(rows);
        for (m, f) in made.iter_mut().zip(f) { m.push(f) }
        // how good it is on pictures that it was not made of
        if stage < 2 {
            let mut v: Vec<f64> = shots.par_iter().enumerate().filter(|(k, _)| k % 5 == 0).map(|(k, s)| {
                let m = small(&s.p);
                let p = said(&made[1 - fold[k]], &first(&m), &m);
                let t = truth(s, m.w, m.h);
                let (mut i, mut u) = (0.0, 0.0);
                for q in 0..p.len() { i += (p[q] > 0.5 && t[q] > 0.5) as u8 as f64; u += (p[q] > 0.5 || t[q] > 0.5) as u8 as f64 }
                if u > 0.0 { i / u } else { 1.0 }
            }).collect();
            v.sort_by(f64::total_cmp);
            println!("  others: mean {:.4}, tenth {:.3}, quarter {:.3}, half {:.3}; below 0.95: {:.1} %", v.iter().sum::<f64>() / v.len() as f64, v[v.len() / 10], v[v.len() / 4], v[v.len() / 2], 100.0 * v.iter().filter(|x| **x < 0.95).count() as f64 / v.len() as f64);
        }
    }
    let mut b = vec![];
    made[2].iter().for_each(|f| f.write(&mut b));
    std::fs::write(out, &b)?;
    println!("{} bytes", b.len());
    Ok(())
}
