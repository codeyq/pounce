//! Clip transforms beyond placement: lens distortion, motion blur, 3D rotation, sampling of reduced pictures.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};

const W: u32 = 640;
const H: u32 = 360;

fn layer(f: &FrameRef, place: Value, t: f64, o: &RenderOpts) -> Pic {
    let mut s = Setup::new(W, H);
    for (k, x) in place.as_object().unwrap() {
        s.clip.video.set_json(schemas::clip_video(), k, x, None).unwrap()
    }
    let (p, q) = s.build();
    let o = RenderOpts { transparent: true, ..o.clone() };
    let f = f.clone();
    render_at(&p, &q, q.rate.snap_down(Time::from_secs(t)), &o, &move |_: &Need| Some(f.clone()))
}
fn white() -> FrameRef {
    frame(&Pic::from_fn(W as usize, H as usize, |_, _, _, _| [1.0; 4]))
}
fn area(p: &Pic) -> f64 {
    p.px.iter().map(|c| c[3] as f64).sum()
}

#[test]
fn distortion_bends_the_outline() {
    let o = opts(W, H);
    let f = white();
    let place = |d: f32| json!({"distort": d, "zoom": [0.8, 0.8]});
    let straight = layer(&f, place(0.0), 0.0, &o);
    let (barrel, pin) = (layer(&f, place(0.6), 0.0, &o), layer(&f, place(-0.6), 0.0, &o));
    // barrel pulls the corners in, pincushion pushes them out; the middle of the sides and the centre hardly move
    assert!(
        area(&barrel) < area(&straight) * 0.97 && area(&pin) > area(&straight) * 1.03,
        "{} {} {}",
        area(&barrel),
        area(&straight),
        area(&pin)
    );
    let corner = (70usize, 40usize);
    assert!(straight.at(corner.0, corner.1)[3] > 0.99 && barrel.at(corner.0, corner.1)[3] < 0.01);
    let c = layer(&scene_frame(Scene::Chart, W as usize, H as usize), place(0.3), 0.0, &o);
    let s = layer(&scene_frame(Scene::Chart, W as usize, H as usize), place(0.0), 0.0, &o);
    assert!(psnr(&c.crop(312, 172, 16, 16), &s.crop(312, 172, 16, 16)) > 30.0);
    for d in [-1.0, 1.0] {
        assert!(layer(&f, json!({"distort": d, "rotation": 30, "zoom": [3, 3]}), 0.0, &o).finite());
    }
}
#[test]
fn motion_blur_spreads_light_over_the_shutter() {
    // a bright square crossing 600 px in one second: 25 px per frame at 24 fps
    let f = white();
    let moving = |blur: f32| json!({"zoom": [0.2, 0.2], "motion_blur": blur, "position": {"keys": [{"t": 0.0, "v": [-300, 0]}, {"t": 1.0, "v": [300, 0]}]}});
    let o = opts(W, H);
    let (sharp, half, full) = (layer(&f, moving(0.0), 0.5, &o), layer(&f, moving(0.5), 0.5, &o), layer(&f, moving(1.0), 0.5, &o));
    let edge = |p: &Pic| (0..W as usize).map(|x| p.at(x, 180)[3]).filter(|a| *a > 0.02 && *a < 0.98).count();
    assert!(edge(&sharp) <= 4, "{}", edge(&sharp));
    assert!(
        (edge(&half) as f32 / 25.0 - 1.0).abs() < 0.25 && (edge(&full) as f32 / 50.0 - 1.0).abs() < 0.2,
        "{} {}",
        edge(&half),
        edge(&full)
    );
    // coverage is moved, not created
    assert!((area(&half) / area(&sharp) - 1.0).abs() < 0.01 && (area(&full) / area(&sharp) - 1.0).abs() < 0.01);
    // the ramp of a moving edge is linear
    let row: Vec<f32> = (0..W as usize / 2).map(|x| full.at(x, 180)[3]).filter(|a| *a > 0.02 && *a < 0.98).collect();
    for (i, a) in row.iter().enumerate() {
        let want = row[0] + (row[row.len() - 1] - row[0]) * i as f32 / (row.len() - 1) as f32;
        assert!((a - want).abs() < 0.03, "{i}: {a} want {want}");
    }
    // nothing moves, nothing blurs
    let still = json!({"zoom": [0.2, 0.2], "motion_blur": 1.0});
    assert!(layer(&f, still, 0.5, &o).px == layer(&f, json!({"zoom": [0.2, 0.2]}), 0.5, &o).px);
    // a spinning picture stays sharp at its centre
    let spin = |b: f32| json!({"motion_blur": b, "zoom": [1.5, 1.5], "rotation": {"keys": [{"t": 0.0, "v": 0}, {"t": 1.0, "v": 360}]}});
    let ch = scene_frame(Scene::Chart, W as usize, H as usize);
    let (a, b) = (layer(&ch, spin(0.0), 0.5, &o), layer(&ch, spin(1.0), 0.5, &o));
    assert!(psnr(&a.crop(316, 176, 8, 8), &b.crop(316, 176, 8, 8)) > 25.0);
    assert!(psnr(&a.crop(0, 0, 60, 60), &b.crop(0, 0, 60, 60)) < 35.0);
}
#[test]
fn turned_away_pictures_behave() {
    let f = white();
    let o = opts(W, H);
    let mut last = f64::MAX;
    for a in [0.0, 30.0, 60.0, 80.0, 89.0] {
        for k in ["pitch", "yaw"] {
            let p = layer(&f, json!({k: a}), 0.0, &o);
            assert!(p.finite(), "{k} {a}");
            for c in &p.px {
                assert!((0.0..=1.001).contains(&c[3]) && (c[3] < 0.02 || (c[0] / c[3] - 1.0).abs() < 0.01), "{k} {a}: {c:?}");
            }
            // left and right (or top and bottom) mirror each other
            let m = layer(&f, json!({k: -a}), 0.0, &o);
            assert!((area(&p) - area(&m)).abs() < area(&p) * 0.01 + 4.0, "{k} {a}: {} {}", area(&p), area(&m));
        }
        let now = area(&layer(&f, json!({"yaw": a}), 0.0, &o));
        assert!(now < last + 1.0, "yaw {a}: {now} after {last}");
        last = now;
    }
    // close to the camera parts of the picture lie behind it: no smears, no repeats
    for (pitch, yaw) in [(89.0, 89.0), (80.0, -70.0), (-60.0, 60.0)] {
        let p = layer(
            &scene_frame(Scene::Chart, W as usize, H as usize),
            json!({"pitch": pitch, "yaw": yaw, "zoom": [8, 8], "position": [200, 100]}),
            0.0,
            &o,
        );
        assert!(p.finite(), "{pitch} {yaw}");
    }
}
/// Pictures rendered at preview size (effects, nested sequences, titles) are composited pixel for pixel, not softened as if they were full size.
#[test]
fn intermediate_pictures_stay_sharp_in_previews() {
    for q in [Quality::Normal, Quality::High] {
        for k in [1u32, 2, 3] {
            let o = RenderOpts { quality: q, ..RenderOpts::new(W / k, H / k) };
            let f = scene_frame(Scene::Chart, W as usize, H as usize);
            let direct = layer(&f, json!({}), 0.0, &o);
            let mut s = Setup::new(W, H);
            s.clip.fx = vec![effect("invert", json!({})), effect("invert", json!({}))];
            let (p, sq) = s.build();
            let via = render_at(&p, &sq, Time::ZERO, &RenderOpts { transparent: true, ..o }, &move |_: &Need| Some(f.clone()));
            let db = psnr(&direct, &via);
            assert!(db > 60.0, "1/{k} {q:?}: {db:.1} dB");
        }
    }
}
