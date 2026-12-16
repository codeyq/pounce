//! A walk with a camera on a gimbal (DJI Osmo Pocket 4 at 59.94 frames a second, feedback of 0.18.0), drawn: a wall far away and the ground, or a ceiling,
//! near. What the rolling shutter is measured to be, and what measuring it does to the motion. Run `-- --ignored --nocapture` for the numbers of every mode.
use pn_base::FrameRate;
use pn_vision::camera::*;
use pn_vision::geom::*;
use pn_vision::image::*;
use pn_vision::stabilize::*;
use pn_vision::synth::*;
use std::sync::Arc;

const W: f64 = 960.0;
const H: f64 = 540.0;
const C: P2 = [480.0, 270.0];
const FOCAL: f64 = 560.0;
const FPS: f64 = 60000.0 / 1001.0;

/// A camera on a gimbal, walking: where it is (metres) and how it looks (radians: yaw, pitch, roll) at frame t.
#[derive(Clone, Copy)]
struct Walk {
    speed: f64,
    bob: f64,
    sway: f64,
    pan: f64,
    jitter: f64,
    roll: f64,
}
impl Walk {
    fn at(&self, t: f64) -> ([f64; 3], [f64; 3]) {
        let s = t / FPS;
        let tau = std::f64::consts::TAU;
        let pos = [
            self.sway * (tau * 0.95 * s).sin() + 0.3 * self.sway * (tau * 0.43 * s + 1.0).sin(),
            self.bob * (tau * 1.9 * s).sin() + 0.35 * self.bob * (tau * 3.8 * s + 0.7).sin(),
            self.speed * s,
        ];
        let (a, b, c) = (shake(51, 0.03, 0.1), shake(52, 0.03, 0.1), shake(53, 0.03, 0.1));
        let look = [self.pan * s + self.jitter * a(t), self.jitter * b(t), self.roll * c(t)];
        (pos, look)
    }
}
/// What the gimbal's turning does to the picture: a shift and a roll about the middle.
fn turned(look: [f64; 3]) -> Mat3 {
    about(C, 1.0, look[2], [-FOCAL * look[0], -FOCAL * look[1]])
}
/// A wall far away, facing the camera: its pixels at t = 0 -> screen at t.
fn far(w: Walk, depth: f64) -> impl Fn(f64) -> Mat3 + Send + Sync + Clone {
    move |t| {
        let (p, l) = w.at(t);
        let k = depth / (depth - p[2]);
        compose(&turned(l), &about(C, k, 0.0, [-FOCAL * p[0] / (depth - p[2]), -FOCAL * p[1] / (depth - p[2])]))
    }
}
/// The ground, `height` below the camera.
fn ground(w: Walk, height: f64) -> impl Fn(f64) -> Mat3 + Send + Sync + Clone {
    move |t| {
        let (p, l) = w.at(t);
        let (f, h) = (FOCAL, height);
        // centered: (u, w) of t = 0 -> screen
        let m = Mat3([f * h, -f * p[0], 0.0, 0.0, f * (h - p[1]), 0.0, 0.0, -p[2], f * h]);
        let m = translation(C).mul(&m).mul(&translation([-C[0], -C[1]]));
        compose(&turned(l), &normalized(&m))
    }
}
fn scene(w: Walk, parallax: bool, readout: f64) -> (Scene, Box<dyn Fn(f64) -> Mat3>) {
    near(w, if parallax { Near::Ground } else { Near::Nothing }, readout)
}
#[derive(Copy, Clone, Debug, PartialEq)]
enum Near {
    Nothing,
    Ground,
    Ceiling,
}
fn near(w: Walk, near: Near, readout: f64) -> (Scene, Box<dyn Fn(f64) -> Mat3>) {
    let (a, b) = (Texture::with(71, 0.6), Texture::with(72, 0.6));
    let back = far(w, 25.0);
    let mut layers = vec![];
    match near {
        Near::Ground => layers.push(Layer::new(&a, ground(w, 1.3)).shaped(vec![[-5000.0, 300.0], [5960.0, 300.0], [5960.0, 9000.0], [-5000.0, 9000.0]])),
        Near::Ceiling => layers.push(Layer::new(&a, ground(w, -0.9)).shaped(vec![[-5000.0, -9000.0], [5960.0, -9000.0], [5960.0, 240.0], [-5000.0, 240.0]])),
        Near::Nothing => {}
    }
    layers.push(Layer::new(&b, back.clone()));
    (Scene::new(W as usize, H as usize, layers).noise(0.003).rolling(readout), Box::new(back))
}
fn analyse(s: &Scene, n: usize, readout: Readout) -> CameraPath {
    let pyr = |t: f64| Arc::new(Pyramid::build(s.frame(t), 5));
    let mut t = CameraTracker::new(0, pyr(0.0), CameraOptions { readout, ..Default::default() });
    for i in 1..n {
        t.step(pyr(i as f64));
    }
    t.finish()
}
/// Output (centered px of the stabilised picture) -> the far wall's own pixels: scale, roll, shift, per frame.
fn shown(s: &Stabilization, back: &dyn Fn(f64) -> Mat3, n: usize, zoom: f64) -> Vec<[f64; 4]> {
    (0..n)
        .map(|i| {
            let m = s.transform(i as i64, 1.0, zoom);
            let probes = [[0.25, 0.25], [0.75, 0.25], [0.75, 0.75], [0.25, 0.75], [0.5, 0.5]];
            let world: Vec<P2> = probes.iter().map(|u| apply(&inverse(&back(i as f64)), { let q = apply(&m, *u); [q[0] * W, q[1] * H] })).collect();
            // similarity from output px to world px, least squares
            let out: Vec<P2> = probes.iter().map(|u| [u[0] * W, u[1] * H]).collect();
            let (mo, mw) = (mean(&out), mean(&world));
            let (mut a, mut b, mut d) = (0.0, 0.0, 0.0);
            for (o, w) in out.iter().zip(&world) {
                let (x, y) = (o[0] - mo[0], o[1] - mo[1]);
                let (u, v) = (w[0] - mw[0], w[1] - mw[1]);
                a += x * u + y * v;
                b += x * v - y * u;
                d += x * x + y * y;
            }
            let (a, b) = (a / d, b / d);
            [a.hypot(b).ln(), b.atan2(a), mw[0], mw[1]]
        })
        .collect()
}
fn mean(v: &[P2]) -> P2 {
    let n = v.len() as f64;
    [v.iter().map(|p| p[0]).sum::<f64>() / n, v.iter().map(|p| p[1]).sum::<f64>() / n]
}
fn gauss(v: &[f64], sigma: f64) -> Vec<f64> {
    let r = (sigma * 3.0).ceil() as i64;
    (0..v.len() as i64)
        .map(|i| {
            let (mut s, mut w) = (0.0, 0.0);
            for k in -r..=r {
                let j = (i + k).clamp(0, v.len() as i64 - 1) as usize;
                let g = (-0.5 * (k as f64 / sigma).powi(2)).exp();
                s += g * v[j];
                w += g;
            }
            s / w
        })
        .collect()
}
/// RMS of what lies between `short` and `long` frames (Gaussian sigmas), away from the ends.
fn band(v: &[f64], short: f64, long: f64) -> f64 {
    let (a, b) = (gauss(v, short), gauss(v, long));
    let edge = (long * 2.0) as usize;
    let d: Vec<f64> = (edge..v.len() - edge).map(|i| a[i] - b[i]).collect();
    (d.iter().map(|x| x * x).sum::<f64>() / d.len() as f64).sqrt()
}
fn report(name: &str, v: &[[f64; 4]]) {
    let col = |c: usize| v.iter().map(|x| x[c]).collect::<Vec<f64>>();
    let (s, r, x, y) = (col(0), col(1), col(2), col(3));
    // breathing: 0.15 .. 1.5 s; shake: faster than 0.15 s
    let (lo, hi) = (0.08 * FPS, 0.6 * FPS);
    println!(
        "{name:<42} slow: zoom {:.3} %  roll {:.3} deg  shift {:.2} px {:.2} px | fast: zoom {:.3} % roll {:.3} deg shift {:.2} px",
        band(&s, lo, hi) * 100.0,
        band(&r, lo, hi).to_degrees(),
        band(&x, lo, hi),
        band(&y, lo, hi),
        band(&s, 1.0, lo) * 100.0,
        band(&r, 1.0, lo).to_degrees(),
        band(&y, 1.0, lo),
    );
}

#[test]
#[ignore = "experiment"]
fn readouts() {
    let n = 240;
    let base = Walk { speed: 0.0, bob: 0.0, sway: 0.0, pan: 0.0, jitter: 0.0, roll: 0.0 };
    for (name, w) in [
        ("bob", Walk { bob: 0.04, ..base }),
        ("sway", Walk { sway: 0.08, ..base }),
        ("forward walk", Walk { speed: 1.4, bob: 0.03, sway: 0.04, ..base }),
        ("look around", Walk { pan: 0.5, jitter: 0.004, ..base }),
        ("walk and look", Walk { speed: 1.4, bob: 0.03, sway: 0.04, pan: 0.4, jitter: 0.003, ..base }),
    ] {
        for parallax in [false, true] {
            for readout in [0.0, 0.4] {
                let (s, _) = scene(w, parallax, readout);
                let p = analyse(&s, n, Readout::Measure);
                println!("{name:<14} parallax {parallax:<5} readout {readout}: measured {:.3}", p.readout);
            }
        }
    }
}

#[test]
#[ignore = "experiment"]
fn explore() {
    let n = 480;
    let walk = Walk { speed: 1.3, bob: 0.03, sway: 0.05, pan: 0.03, jitter: 0.0015, roll: 0.0004 };
    for (parallax, readout) in [(false, 0.0), (true, 0.0), (true, 0.4)] {
        let (s, back) = scene(walk, parallax, readout);
        let t0 = std::time::Instant::now();
        for rs in [Readout::Off, Readout::Measure] {
            let p = analyse(&s, n, rs);
            println!("--- parallax {parallax}, readout {readout}, {rs:?}: measured readout {:.3}, {:?}", p.readout, t0.elapsed());
            let still = Stabilization::new(1, 0, FrameRate::new(60000, 1001), p.clone(), Settings::default()).unwrap();
            report("as shot", &shown(&still, &*back, n, 0.0).iter().enumerate().map(|(i, _)| {
                let m = inverse(&back(i as f64));
                let o = apply(&m, C);
                let e = apply(&m, [C[0] + 100.0, C[1]]);
                [((e[0] - o[0]).hypot(e[1] - o[1]) / 100.0).ln(), (e[1] - o[1]).atan2(e[0] - o[0]), o[0], o[1]]
            }).collect::<Vec<_>>());
            for (name, model, method, zoom) in [
                ("similarity gauss 1.5 s, 1.15", Model::Similarity, Method::Gaussian { seconds: 1.5 }, 1.15),
                ("similarity gauss 1.5 s, 3.0", Model::Similarity, Method::Gaussian { seconds: 1.5 }, 3.0),
                ("translation gauss 1.5 s, 1.15", Model::Translation, Method::Gaussian { seconds: 1.5 }, 1.15),
                ("similarity cinematic, 1.15", Model::Similarity, Method::Cinematic, 1.15),
                ("translation cinematic, 1.15", Model::Translation, Method::Cinematic, 1.15),
            ] {
                let set = Settings { model, method, max_zoom: zoom, rolling_shutter: true, ..Default::default() };
                let st = Stabilization::new(1, 0, FrameRate::new(60000, 1001), p.clone(), set).unwrap();
                let z = (0..n as i64).map(|i| st.enlargement(i)).fold(0.0, f64::max);
                report(&format!("{name} (zoom {z:.3})"), &shown(&st, &*back, n, 0.0));
            }
        }
    }
}

/// "rolling_shutter auto reported a readout of 2 to 10 ms" on clips of one camera, whose readout is one. A walk moves near things more than far ones; where
/// they are below (the ground) or above (a ceiling, branches), the rows bend as if read later or sooner, and that was taken for the shutter's readout. A
/// readout is now taken only where the halves of the picture agree on it: what is measured is the readout that was drawn, or none (and the rows are left
/// as they are). Turning the camera (looking around), which bends every part alike, is still measured.
#[test]
fn a_readout_is_what_the_whole_picture_agrees_on() {
    let n = 240;
    let base = Walk { speed: 0.0, bob: 0.0, sway: 0.0, pan: 0.0, jitter: 0.0, roll: 0.0 };
    let (walk, fast) = (Walk { speed: 1.3, bob: 0.03, sway: 0.05, pan: 0.03, jitter: 0.0015, roll: 0.0004 }, Walk { speed: 2.0, bob: 0.06, sway: 0.08, pan: 0.03, jitter: 0.0015, roll: 0.0004 });
    let mut bad = vec![];
    // (before: 0.307, 0.129 and 0.221 were measured of the first three, 5.1, 2.2 and 3.7 ms at 59.94 frames a second)
    for (name, w, near_by, readout, must) in [
        ("a fast walk under a ceiling", fast, Near::Ceiling, 0.0, false),
        ("bobbing and looking under a ceiling", Walk { bob: 0.05, pan: 0.15, jitter: 0.003, ..base }, Near::Ceiling, 0.0, false),
        ("a walk on the ground", walk, Near::Ground, 0.4, false),
        ("looking around", Walk { pan: 0.5, jitter: 0.004, ..base }, Near::Ground, 0.4, true),
        ("looking around", Walk { pan: 0.5, jitter: 0.004, ..base }, Near::Nothing, 0.4, true),
    ] {
        let (s, _) = near(w, near_by, readout);
        let got = analyse(&s, n, Readout::Measure).readout;
        let say = format!("{name} ({near_by:?}), drawn with a readout of {readout}: measured {got:.3}");
        println!("{say}");
        let right = (got - readout).abs() <= 0.1 * readout.max(0.5);
        if !(right || (got == 0.0 && !must)) {
            bad.push(say);
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Measuring a rolling shutter fitted the motion of every frame again from two frames alone; where it found none, that motion stayed. On a walk with near
/// ground it rolled and zoomed the steadied picture four times as much as the motion the registrar had measured. What it finds is now a change of that
/// motion, and none is no change.
#[test]
fn a_rolling_shutter_of_nothing_leaves_the_motion_as_it_was_measured() {
    // (before: the motion of a frame changed by 0.005 of the picture's height)
    let n = 480;
    let walk = Walk { speed: 1.3, bob: 0.03, sway: 0.05, pan: 0.03, jitter: 0.0015, roll: 0.0004 };
    let (s, _) = scene(walk, true, 0.0);
    let (off, on) = (analyse(&s, n, Readout::Off), analyse(&s, n, Readout::Measure));
    let most = off.motion.iter().zip(&on.motion).map(|(a, b)| a.m.0.iter().zip(b.m.0).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max)).fold(0.0, f64::max);
    println!("readout {:.3}; the motion differs by {most:e} at most", on.readout);
    assert!(on.readout > 0.0 || most == 0.0, "readout {}, the motion differs by {most}", on.readout);
}

#[test]
#[ignore = "experiment"]
fn readouts2() {
    let base = Walk { speed: 0.0, bob: 0.0, sway: 0.0, pan: 0.0, jitter: 0.0, roll: 0.0 };
    for (name, w) in [
        ("explore walk", Walk { speed: 1.3, bob: 0.03, sway: 0.05, pan: 0.03, jitter: 0.0015, roll: 0.0004 }),
        ("fast walk", Walk { speed: 2.0, bob: 0.06, sway: 0.08, pan: 0.03, jitter: 0.0015, roll: 0.0004 }),
        ("bob and look", Walk { bob: 0.05, pan: 0.15, jitter: 0.003, ..base }),
        ("sway and look", Walk { sway: 0.1, pan: 0.15, jitter: 0.003, ..base }),
    ] {
        for near_by in [Near::Ground, Near::Ceiling] {
            for readout in [0.0, 0.4] {
                for n in [240, 480] {
                    let (s, _) = near(w, near_by, readout);
                    let (off, on) = (analyse(&s, n, Readout::Off), analyse(&s, n, Readout::Measure));
                    let most = off.motion.iter().zip(&on.motion).map(|(a, b)| a.m.0.iter().zip(b.m.0).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max)).fold(0.0, f64::max);
                    println!("{name:<14} {near_by:?} readout {readout} n {n}: measured {:.3}, motion differs {most:.2e}", on.readout);
                }
            }
        }
    }
}
