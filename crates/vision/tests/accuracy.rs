//! Accuracy on rendered sequences whose motion is known exactly. Every test prints its numbers and fails when a budget is exceeded:
//! points < 0.1 px, plane corners < 0.5 px at 1080p, stabilization residual < 5 % of the input shake.
use pn_base::FrameRate;
use pn_vision::camera::*;
use pn_vision::cloud::*;
use pn_vision::geom::*;
use pn_vision::image::*;
use pn_vision::point::*;
use pn_vision::stabilize::*;
use pn_vision::synth::*;
use pn_vision::track::{Dof, Status};
use std::sync::Arc;

fn pyr(s: &Scene, t: f64) -> Arc<Pyramid> {
    Arc::new(Pyramid::build(s.frame(t), 5))
}
fn rms(v: &[f64]) -> f64 {
    (v.iter().map(|x| x * x).sum::<f64>() / v.len().max(1) as f64).sqrt()
}
fn worst(v: &[f64]) -> f64 {
    v.iter().cloned().fold(0.0, f64::max)
}
const C: P2 = [960.0, 540.0];

#[test]
fn points_at_1080p() {
    let tex = Texture::new(201);
    let truth =
        |t: f64| about(C, 1.0 + 0.12 * (t * 0.13).sin(), 0.25 * (t * 0.07).sin(), [90.0 * (t * 0.11).sin(), 50.0 * (t * 0.15).sin()]);
    let base = |tex: &Arc<Texture>| Scene::new(1920, 1080, vec![Layer::new(tex, truth)]);
    for (name, s, limit) in [
        ("clean", base(&tex), 0.1),
        ("noise 2/255", base(&tex).noise(0.008), 0.1),
        ("light -40 % .. +20 %", base(&tex).noise(0.004).light(|t| (0.9 - 0.3 * (t * 0.2).sin() as f32, 0.02)), 0.1),
        ("180 degree shutter", base(&tex).noise(0.004).blur(0.5, 4), 0.1),
    ] {
        let first = pyr(&s, 0.0);
        let c = corners(
            &first.levels[0],
            [500.0, 300.0, 1420.0, 780.0],
            |_| true,
            &CornerOptions { max: 8, spacing: 150.0, ..Default::default() },
        );
        let mut t: Vec<PointTracker> = c.iter().map(|c| PointTracker::new(first.clone(), c.p, PointOptions::default()).unwrap()).collect();
        let (mut e, mut lost) = (vec![], 0);
        for i in 1..30 {
            let g = pyr(&s, i as f64);
            for (t, c) in t.iter_mut().zip(&c) {
                let r = t.step(g.clone());
                if r.status == Status::Lost { lost += 1 } else { e.push(dist(r.p, apply(&truth(i as f64), c.p))) }
            }
        }
        println!("point  {name:<22} rms {:.3} px  worst {:.3} px  lost {lost} of {}", rms(&e), worst(&e), 29 * c.len());
        assert!(rms(&e) < limit && lost == 0);
    }
}
#[test]
fn planes_at_1080p() {
    let (tex, other) = (Texture::new(202), Texture::new(203));
    let truth = |t: f64| {
        Pose {
            pos: [110.0 * (t * 0.09).sin(), 60.0 * (t * 0.13).sin()],
            scale: 1.0 + 0.2 * (t * 0.11).sin(),
            rotation: 0.25 * (t * 0.07).sin(),
            shear: [0.1 * (t * 0.05).sin(), 0.08 * (t * 0.08).sin()],
            persp: [1.5e-4 * (t * 0.06).sin(), 1e-4 * (t * 0.1).sin()],
        }
        .matrix(C)
    };
    let region = Region::Rect { center: [0.5, 0.5], size: [0.15, 0.19], rotation: 0.1 };
    let quad = region.outline_px(1920.0, 1080.0);
    let base = || Scene::new(1920, 1080, vec![Layer::new(&tex, truth)]);
    // a board sweeps across and hides up to half of the region
    let board = Layer::new(&other, |t| translation([-900.0 + 75.0 * t, 0.0])).shaped(vec![
        [0.0, 0.0],
        [300.0, 0.0],
        [300.0, 1080.0],
        [0.0, 1080.0],
    ]);
    let mut hidden = base();
    hidden.layers.insert(0, board);
    for (name, s) in [
        ("clean", base()),
        ("noise 2/255", base().noise(0.008)),
        ("180 degree shutter", base().noise(0.004).blur(0.5, 4)),
        ("light change", base().light(|t| (0.75 + 0.3 * (t * 0.3).sin() as f32, 0.03))),
        ("occluded", hidden.noise(0.004)),
    ] {
        let mut t = CloudTracker::new(pyr(&s, 0.0), 0, &region, &TrackOptions { dof: Dof::PERSPECTIVE, ..Default::default() }).unwrap();
        let (mut e, mut lost, mut seen) = (vec![], 0, 1f64);
        for i in 1..36 {
            let p = t.step(i, pyr(&s, i as f64));
            seen = seen.min(p.inliers as f64 / p.visible.max(1) as f64);
            if p.status == Status::Lost {
                lost += 1;
                continue;
            }
            let m = unit_to_px(&Mat3(p.matrix), 1920.0, 1080.0);
            e.extend(quad.iter().map(|q| dist(apply(&m, *q), apply(&truth(i as f64), *q))));
        }
        println!(
            "plane  {name:<22} corner rms {:.3} px  worst {:.3} px  lost {lost}  at least {:.0} % of the features agree",
            rms(&e),
            worst(&e),
            seen * 100.0
        );
        assert!(rms(&e) < 0.5 && lost == 0, "{name}");
        // what is hidden is reported
        assert!((name == "occluded") == (seen < 0.8), "{name}: {seen}");
    }
}
#[test]
fn what_is_called_tracked_is_right() {
    // boards of any width and speed, hiding up to the whole region
    let (tex, other) = (Texture::new(208), Texture::new(209));
    let truth = |t: f64| {
        about([480.0, 270.0], 1.0 + 0.1 * (t * 0.15).sin(), 0.15 * (t * 0.1).sin(), [30.0 * (t * 0.12).sin(), 15.0 * (t * 0.17).sin()])
    };
    let region = Region::Rect { center: [0.5, 0.5], size: [0.13, 0.2], rotation: 0.0 };
    let quad = region.outline_px(960.0, 540.0);
    for (width, speed) in [(90.0, 12.0), (170.0, 24.0), (230.0, 30.0), (330.0, 40.0)] {
        let board = Layer::new(&other, move |t| translation([300.0 - width + speed * (t - 4.0), 0.0])).shaped(vec![
            [0.0, 0.0],
            [width, 0.0],
            [width, 540.0],
            [0.0, 540.0],
        ]);
        let s = Scene::new(960, 540, vec![board, Layer::new(&tex, truth)]).noise(0.005);
        for dof in [Dof::SIMILARITY, Dof::PERSPECTIVE] {
            let mut t = CloudTracker::new(pyr(&s, 0.0), 0, &region, &TrackOptions { dof, ..Default::default() }).unwrap();
            let mut n = [0; 3];
            let mut off = 0.0f64;
            for i in 1..36 {
                let p = t.step(i, pyr(&s, i as f64));
                n[p.status as usize] += 1;
                let m = unit_to_px(&Mat3(p.matrix), 960.0, 540.0);
                let e = quad.iter().map(|q| dist(apply(&m, *q), apply(&truth(i as f64), *q))).fold(0.0, f64::max);
                if p.status == Status::Tracked {
                    off = off.max(e);
                }
                if i == 35 {
                    assert!(p.status == Status::Tracked && e < 0.3, "board {width}: not found again, {e} px");
                }
            }
            println!(
                "plane  board {width:>3} px, {speed:>2} px/frame: tracked {} weak {} lost {}, worst corner of the tracked frames {off:.2} px",
                n[0], n[1], n[2]
            );
            assert!(off < 1.0, "board {width}: called tracked with an error of {off} px");
        }
    }
}
#[test]
fn a_lost_region_is_reported_and_found_again() {
    let (tex, other) = (Texture::new(204), Texture::new(205));
    let truth = |t: f64| translation([6.0 * t, 3.0 * (t * 0.3).sin()]);
    // everything is hidden between frames 12 and 20
    let board = Layer::new(&other, |t| translation([if (12.0..20.0).contains(&t) { 0.0 } else { -3000.0 }, 0.0])).shaped(vec![
        [0.0, 0.0],
        [960.0, 0.0],
        [960.0, 540.0],
        [0.0, 540.0],
    ]);
    let s = Scene::new(960, 540, vec![board, Layer::new(&tex, truth)]);
    let region = Region::Ellipse { center: [0.35, 0.5], size: [0.12, 0.2], rotation: 0.0 };
    let mut t = CloudTracker::new(pyr(&s, 0.0), 0, &region, &TrackOptions::default()).unwrap();
    let mut track = pn_vision::track::PlaneTrack {
        reference: 0,
        aspect: 16.0 / 9.0,
        center: region.center(),
        radius: 0.2,
        dof: Dof::SIMILARITY,
        samples: vec![t.start()],
    };
    for i in 1..34 {
        track.push(t.step(i, pyr(&s, i as f64)));
    }
    let bad = track.unreliable(0.4);
    println!("plane  hidden 12..19: reported {bad:?}");
    assert_eq!(bad, vec![(12, 19)]);
    track.fill_gaps();
    let c = [0.35 * 960.0, 0.5 * 540.0];
    let error = |i: i64| dist(apply(&unit_to_px(&Mat3(track.at(i).unwrap().matrix), 960.0, 540.0), c), apply(&truth(i as f64), c));
    assert!((20..34).all(|i| error(i) < 0.1), "{:?}", (20..34).map(error).collect::<Vec<_>>());
    assert!((12..20).all(|i| error(i) < 3.0), "bridged: {:?}", (12..20).map(error).collect::<Vec<_>>());
}

// ------------------------------------------------------------------ stabilization
const N: usize = 100;
/// World -> screen of a hand-held shot, pixels of 960 x 540.
fn hand(pan: f64) -> impl Fn(f64) -> Mat3 + Send + Sync + Clone + 'static {
    let (x, y, r, z) = (shake(21, 0.05, 0.25), shake(22, 0.05, 0.25), shake(23, 0.05, 0.2), shake(24, 0.03, 0.1));
    move |t| about([480.0, 270.0], 1.0 + 0.003 * z(t), 0.006 * r(t), [pan * t + 6.0 * x(t), 5.0 * y(t)])
}
const PROBES: [P2; 5] = [[480.0, 270.0], [150.0, 80.0], [810.0, 80.0], [150.0, 460.0], [810.0, 460.0]];
/// What is faster than about half a second in the path of the picture content, pixels RMS.
fn jitter(v: &[Vec<P2>]) -> f64 {
    let (r, mut e) = (10i64, vec![]);
    for i in r..v.len() as i64 - r {
        for p in 0..PROBES.len() {
            for c in 0..2 {
                let w: Vec<(f64, f64)> = (-r..=r).map(|k| ((-0.5 * (k as f64 / 4.0).powi(2)).exp(), v[(i + k) as usize][p][c])).collect();
                e.push(v[i as usize][p][c] - w.iter().map(|w| w.0 * w.1).sum::<f64>() / w.iter().map(|w| w.0).sum::<f64>());
            }
        }
    }
    rms(&e)
}
#[test]
fn stabilization_from_pictures_to_virtual_camera() {
    let tex = Texture::new(206);
    for (name, pan, settings) in [
        ("handheld, cinematic", 0.0, Settings::default()),
        ("slow pan, cinematic", 1.5, Settings::default()),
        ("handheld, lock", 0.0, Settings { lock: true, ..Default::default() }),
        ("slow pan, gaussian 1 s", 1.5, Settings { method: Method::Gaussian { seconds: 1.0 }, max_zoom: 1.3, ..Default::default() }),
    ] {
        let f = hand(pan);
        let s = Scene::new(960, 540, vec![Layer::new(&tex, f.clone())]).noise(0.005);
        let mut t = CameraTracker::new(0, pyr(&s, 0.0), CameraOptions { size: 960, ..Default::default() });
        for i in 1..N {
            t.step(pyr(&s, i as f64));
        }
        let st = Stabilization::new(1, 0, FrameRate::new(30, 1), t.finish(), settings).unwrap();
        // output position -> world, with and without
        let path = |on: bool| -> Vec<Vec<P2>> {
            (0..N)
                .map(|i| {
                    let m = if on { unit_to_px(&st.transform(i as i64, 1.0, 1.0), 960.0, 540.0) } else { Mat3::ID };
                    PROBES.iter().map(|p| apply(&inverse(&f(i as f64)), apply(&m, *p))).collect()
                })
                .collect()
        };
        let (before, after) = (jitter(&path(false)), jitter(&path(true)));
        println!(
            "stabil {name:<24} shake {before:.2} px -> {after:.3} px = {:.1} %  zoom {:.3}",
            after / before * 100.0,
            st.auto_zoom(0, 1.0)
        );
        assert!(after < before * 0.05, "{name}");
        for i in 0..N as i64 {
            let m = st.transform_at(i);
            assert!(
                [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]
                    .iter()
                    .all(|c| apply(&m, *c).iter().all(|v| (-1e-6..=1.0 + 1e-6).contains(v))),
                "{name}: border at frame {i}"
            );
        }
        if settings.lock {
            let v = path(true);
            let drift: Vec<f64> = v.iter().flat_map(|f| f.iter().zip(&v[0]).map(|(a, b)| dist(*a, *b)).collect::<Vec<_>>()).collect();
            println!("stabil {name:<24} largest departure from the first frame {:.3} px", worst(&drift));
            assert!(worst(&drift) < 1.0);
        }
    }
}
#[test]
fn every_result_is_the_same_every_time() {
    let tex = Texture::new(207);
    let f = hand(2.0);
    let s = Scene::new(960, 540, vec![Layer::new(&tex, f)]).noise(0.006);
    let g: Vec<Arc<Pyramid>> = (0..12).map(|i| pyr(&s, i as f64)).collect();
    let run = || {
        let mut c = CloudTracker::new(
            g[0].clone(),
            0,
            &Region::Ellipse { center: [0.5, 0.5], size: [0.15, 0.2], rotation: 0.0 },
            &TrackOptions::default(),
        )
        .unwrap();
        let mut p = PointTracker::new(g[0].clone(), [480.0, 270.0], PointOptions::default()).unwrap();
        let mut k = CameraTracker::new(0, g[0].clone(), CameraOptions { readout: Readout::Measure, ..Default::default() });
        let mut out: Vec<u64> = vec![];
        for (i, f) in g.iter().enumerate().skip(1) {
            out.extend(c.step(i as i64, f.clone()).matrix.map(f64::to_bits));
            out.extend(p.step(f.clone()).p.map(f64::to_bits));
            k.step(f.clone());
        }
        let st = Stabilization::new(1, 0, FrameRate::new(30, 1), k.finish(), Settings::default()).unwrap();
        (out, st.to_bytes())
    };
    let a = run();
    // a different number of threads must not change a bit
    let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build().unwrap();
    let b = pool.install(run);
    assert_eq!(a.0, b.0);
    assert_eq!(a.1, b.1);
}
