//! Box tracking on objects whose box is known in every frame.
#[path = "common/people.rs"]
#[allow(dead_code)]
mod people;
use people::*;
use pn_vision::frames::Picture;
use pn_vision::geom::*;
use pn_vision::image::*;
use pn_vision::object::*;
use pn_vision::synth::*;
use pn_vision::track::Status;
use std::sync::Arc;

fn rgb(g: &Gray) -> Picture {
    Picture::from_rgb(g.w as u32, g.h as u32, &rgb_of(g))
}
/// (mean IoU, worst IoU, frames reported lost)
fn run(name: &str, frames: &[Picture], truth: &[Box2]) -> (f32, f32, usize) {
    let g: Vec<Arc<Pyramid>> = frames.iter().map(|f| Arc::new(Pyramid::build(f.luma(), 5))).collect();
    let mut t = ObjectTracker::new(&frames[0], &g[0], truth[0]).unwrap();
    let (mut sum, mut worst, mut lost) = (0.0, 1.0f32, 0);
    for i in 1..frames.len() {
        let (b, s, _) = t.step(&frames[i], &g[i]).unwrap();
        let iou = b.iou(&truth[i]);
        sum += iou;
        worst = worst.min(iou);
        lost += (s == Status::Lost) as usize;
    }
    let mean = sum / (frames.len() - 1) as f32;
    println!("{name}: IoU mean {mean:.3} worst {worst:.3}, lost {lost}");
    (mean, worst, lost)
}
fn card(occluded: bool) -> (Vec<Picture>, Vec<Box2>) {
    let (bg, ob, oc) = (Texture::new(61), Texture::new(62), Texture::new(63));
    let path = |t: f64| about([80.0, 60.0], 1.0 + 0.012 * t, 0.0, [250.0 + 6.0 * t, 180.0 + 40.0 * (t * 0.1).sin()]);
    let shape = vec![[0.0, 0.0], [160.0, 0.0], [160.0, 120.0], [0.0, 120.0]];
    let truth = (0..50)
        .map(|i| {
            let b = bounds(&shape.iter().map(|q| apply(&path(i as f64), *q)).collect::<Vec<_>>());
            Box2::new((b[0] / 960.0) as f32, (b[1] / 540.0) as f32, ((b[2] - b[0]) / 960.0) as f32, ((b[3] - b[1]) / 540.0) as f32)
        })
        .collect();
    let mut layers = vec![Layer::new(&ob, path).shaped(shape.clone()), Layer::new(&bg, |t| translation([-1.5 * t, 0.0])).level(0.6)];
    if occluded {
        layers.insert(
            0,
            Layer::new(&oc, |t| translation([900.0 - 14.0 * t, 0.0])).shaped(vec![[0.0, 0.0], [70.0, 0.0], [70.0, 540.0], [0.0, 540.0]]),
        );
    }
    let s = Scene::new(960, 540, layers).noise(0.006);
    ((0..50).map(|i| rgb(&s.frame(i as f64))).collect(), truth)
}
#[test]
fn rigid_objects_are_exact_even_behind_a_pole() {
    for occluded in [false, true] {
        let (f, t) = card(occluded);
        let (mean, worst, lost) = run(if occluded { "card behind a pole" } else { "card" }, &f, &t);
        assert!(mean > 0.98 && worst > 0.95 && lost == 0);
    }
}
#[test]
fn a_turning_head_is_not_lost() {
    let place = |i: usize| ([0.35 + 0.006 * i as f32, 0.42], 0.13 + 0.0012 * i as f32, 0.6 * (i as f32 * 0.14).sin());
    let frames: Vec<Picture> = (0..40)
        .map(|i| {
            let (c, s, y) = place(i);
            portrait(640, 360, &[Place { who: Person { yaw: y, ..Person::cast(1) }, head: c, size: s }], 1.0)
        })
        .collect();
    let truth: Vec<Box2> = (0..40)
        .map(|i| {
            let (c, s, _) = place(i);
            Box2::centered(c, s * 1.7 * 9.0 / 16.0, s * 2.1)
        })
        .collect();
    let (mean, worst, lost) = run("turning head", &frames, &truth);
    assert!(mean > 0.74 && worst > 0.5 && lost == 0);
}
#[test]
fn box_tracks_drive_windows() {
    let s = |f: i64, x: f32, k: f32| BoxSample {
        frame: f,
        bounds: Box2::centered([x, 0.5], 0.2 * k, 0.3 * k),
        status: Status::Tracked,
        confidence: 1.0,
    };
    let t = BoxTrack {
        reference: 0,
        aspect: 16.0 / 9.0,
        samples: (0..10).map(|i| s(i, 0.3 + 0.02 * i as f32, 1.0 + 0.05 * i as f32)).collect(),
    };
    let p = t.plane().unwrap();
    let q = p.pose(&p.samples[9]);
    assert!((q.pos[0] / (16.0 / 9.0) - 0.18).abs() < 1e-6 && (q.scale - 1.45).abs() < 1e-6 && q.rotation.abs() < 1e-9);
    assert!(
        ObjectTracker::new(
            &Picture::from_rgb(64, 64, &[100; 64 * 64 * 3]),
            &Arc::new(Pyramid::build(Gray::from_fn(64, 64, |_, _| 0.4), 2)),
            Box2::new(0.5, 0.5, 0.01, 0.01)
        )
        .is_err()
    );
}
