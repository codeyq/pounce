//! Whole jobs on a frame source, the way commands call them.
mod common;
#[path = "common/people.rs"]
#[allow(dead_code)]
mod people;
use common::Reel;
use people::*;
use pn_base::*;
use pn_color::space;
use pn_media::VideoSource;
use pn_model::schemas::{self, wp};
use pn_model::{Clip, Window, WindowType};
use pn_vision::camera::CameraOptions;
use pn_vision::cloud::*;
use pn_vision::frames::*;
use pn_vision::geom::*;
use pn_vision::image::Gray;
use pn_vision::keys::clip_frames;
use pn_vision::point::PointOptions;
use pn_vision::synth::*;
use pn_vision::track::*;
use pn_vision::*;
use std::sync::Arc;

/// Rendered luma frames as a video source.
fn footage(s: Scene, n: i64) -> Arc<dyn VideoSource> {
    let frames: Vec<Gray> = (0..n).map(|i| s.frame(i as f64)).collect();
    let (w, h) = (s.w as u32, s.h as u32);
    Reel::luma8(w, h, n, move |i, x, y| (frames[i as usize].px[y * w as usize + x] >> 8) as u8).refusing(7).shared()
}
fn pictures(v: Vec<Picture>) -> Arc<dyn VideoSource> {
    let (w, h, n) = (v[0].w, v[0].h, v.len() as i64);
    Reel::bgra(w, h, n, move |i, x, y| {
        let o = (y * w as usize + x) * 4;
        let b = &v[i as usize].bgra;
        [b[o + 2], b[o + 1], b[o]]
    })
    .shared()
}
const N: i64 = 30;
fn truth(t: f64) -> Mat3 {
    about([320.0, 180.0], 1.0 + 0.006 * t, 0.008 * t, [3.0 * t, 1.5 * t])
}
fn moving() -> Arc<dyn VideoSource> {
    let tex = Texture::new(301);
    footage(Scene::new(640, 360, vec![Layer::new(&tex, truth)]).noise(0.004), N)
}
#[test]
fn a_window_is_tracked_both_ways_into_editable_keys() {
    let src = moving();
    // an ellipse window placed at frame 12
    let mut w = Window { kind: WindowType::Circle, ..Default::default() };
    let s = schemas::window();
    w.params.set(s, "center", [0.55, 0.5, 0.0, 0.0], None).unwrap();
    w.params.set(s, "size", [0.16, 0.25, 0.0, 0.0], None).unwrap();
    let aspect = 640.0 / 360.0;
    let region = Region::of_window(&w, Time::ZERO, aspect);
    let seen = std::cell::RefCell::new(vec![]);
    let last = std::cell::Cell::new(0.0);
    let ctl = Ctl {
        progress: &|p| {
            assert!(p >= last.get());
            last.set(p)
        },
        cancelled: &|| false,
    };
    let t = track_region(&src, &region, 12, 0, N - 1, &TrackOptions::default(), &ctl, |s, p| {
        assert!(!p.is_empty());
        seen.borrow_mut().push(s.frame);
        true
    })
    .unwrap();
    assert_eq!(*seen.borrow(), (13..N).chain((0..12).rev()).collect::<Vec<_>>());
    assert!((last.get() - 1.0).abs() < 1e-9 && t.samples.len() == N as usize && t.unreliable(0.5).is_empty());
    // a clip that shows the footage at double speed, starting at source frame 4
    let rate = src.info().rate;
    let clip = Clip { start: rate.from_frame(100), dur: rate.from_frame(13), src_in: rate.from_frame(4), speed: 2.0, ..Default::default() };
    let at = clip_frames(&clip, rate, src.as_ref());
    let tol = 4e-4;
    let k = t.window_keys(&at, WindowBase::of(&w, Time::ZERO), tol);
    assert!(k.error <= tol && k.pos.len() < at.len(), "{} keys for {} frames, error {}", k.pos.len(), at.len(), k.error);
    k.apply(&mut w, t.dof).unwrap();
    // the rendered ellipse follows the picture: its center and a rim point
    for (key, f) in &at {
        let (c, p) = (w.params.v2(s, wp::CENTER, *key), w.params.v2(s, wp::TRACK_POS, *key));
        let scale = w.params.f(s, wp::TRACK_SCALE, *key) as f64;
        let turn = (w.params.f(s, wp::TRACK_ROTATION, *key) as f64).to_radians();
        let m = compose(&truth(*f as f64), &inverse(&truth(12.0)));
        let here = [(c.x + p.x) as f64 * 640.0, (c.y + p.y) as f64 * 360.0];
        let want = apply(&m, [0.55 * 640.0, 0.5 * 360.0]);
        assert!(dist(here, want) < 0.5, "frame {f}: {here:?} {want:?}");
        // the end of the horizontal axis, as the renderer places it
        let rim = [here[0] + 0.16 * 640.0 * scale * turn.cos(), here[1] + 0.16 * 640.0 * scale * turn.sin()];
        assert!(dist(rim, apply(&m, [(0.55 + 0.16) * 640.0, 180.0])) < 0.8, "frame {f}");
    }
    let j = serde_json::to_string(&t).unwrap();
    assert_eq!(serde_json::from_str::<PlaneTrack>(&j).unwrap(), t);
}
#[test]
fn stopping_keeps_what_exists_and_cancelling_reports_it() {
    let src = moving();
    let r = Region::Rect { center: [0.5, 0.5], size: [0.2, 0.25], rotation: 0.0 };
    let t = track_region(&src, &r, 0, 0, N - 1, &TrackOptions::default(), &Ctl::NONE, |s, _| s.frame < 9).unwrap();
    assert_eq!(t.samples.len(), 10);
    let n = std::cell::Cell::new(0);
    let ctl = Ctl { progress: &|_| n.set(n.get() + 1), cancelled: &|| n.get() >= 5 };
    assert!(
        format!("{:#}", track_region(&src, &r, 0, 0, N - 1, &TrackOptions::default(), &ctl, |_, _| true).unwrap_err())
            .contains("cancelled")
    );
    // errors say what is wrong
    assert!(track_region(&src, &r, 0, 0, 500, &TrackOptions::default(), &Ctl::NONE, |_, _| true).is_err());
    let flat = Reel::luma8(320, 180, 5, |_, _, _| 100).shared();
    assert!(
        format!("{:#}", track_region(&flat, &r, 0, 0, 4, &TrackOptions::default(), &Ctl::NONE, |_, _| true).unwrap_err())
            .contains("too little texture")
    );
    assert!(
        format!("{:#}", track_points(&flat, &[[0.5, 0.5]], 0, 0, 4, 320, &PointOptions::default(), &Ctl::NONE, |_, _| true).unwrap_err())
            .contains("nothing to track")
    );
}
#[test]
fn points_are_tracked_both_ways() {
    let src = moving();
    let p = [[0.45, 0.45], [0.62, 0.55]];
    let t = track_points(&src, &p, 15, 0, N - 1, 1920, &PointOptions::default(), &Ctl::NONE, |_, _| true).unwrap();
    for (t, p) in t.iter().zip(p) {
        assert_eq!(t.samples.len(), N as usize);
        for s in &t.samples {
            let m = compose(&truth(s.frame as f64), &inverse(&truth(15.0)));
            let e = dist([s.p[0] * 640.0, s.p[1] * 360.0], apply(&m, [p[0] * 640.0, p[1] * 360.0]));
            assert!(e < 0.25, "frame {}: {e} px", s.frame);
        }
    }
    let pair = PointTrack::pair(&t[0], &t[1]).unwrap();
    let q = pair.pose(pair.at(N - 1).unwrap());
    let want = Pose::from_matrix(&compose(&truth((N - 1) as f64), &inverse(&truth(15.0))), [0.0; 2]).unwrap();
    assert!((q.scale / want.scale - 1.0).abs() < 0.003 && (q.rotation - want.rotation).abs() < 0.003, "{q:?} {want:?}");
}
#[test]
fn stabilization_from_source_to_file_to_renderer() {
    let (x, y) = (shake(1, 0.08, 0.25), shake(2, 0.08, 0.25));
    let f = move |t: f64| translation([0.8 * t + 4.0 * x(t), 3.5 * y(t)]);
    let tex = Texture::new(302);
    let src = footage(Scene::new(640, 360, vec![Layer::new(&tex, f.clone())]).noise(0.004), 60);
    let st =
        stabilize::analyze(&src, 0x1234_5678_9abc_def0, 0, 0, 59, &CameraOptions::default(), stabilize::Settings::default(), &Ctl::NONE)
            .unwrap();
    let dir = std::env::temp_dir().join(format!("pn-vision-clips-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a.pnstab");
    st.save(&path).unwrap();
    let st = stabilize::Stabilization::load(&path, 0x1234_5678_9abc_def0).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(st.covers(0) && st.covers(59) && !st.covers(60));
    // what a fixed output position shows, in world pixels: a smooth path
    let world: Vec<P2> = (0..60)
        .map(|i| apply(&inverse(&f(i as f64)), apply(&unit_to_px(&st.transform(i, 1.0, 1.0), 640.0, 360.0), [320.0, 180.0])))
        .collect();
    let jerk = |v: &[P2]| {
        v.windows(4).map(|w| (0..2).map(|c| (w[3][c] - 3.0 * w[2][c] + 3.0 * w[1][c] - w[0][c]).abs()).sum::<f64>()).sum::<f64>()
    };
    let raw: Vec<P2> = (0..60).map(|i| apply(&inverse(&f(i as f64)), [320.0, 180.0])).collect();
    assert!(jerk(&world) < jerk(&raw) * 0.02, "{} of {}", jerk(&world), jerk(&raw));
}
#[test]
fn people_jobs_run_on_one_clip() {
    let place = |i: usize| [0.22 + 0.5 * i as f32 / 23.0, 0.42];
    let src = pictures(
        (0..24)
            .map(|i| {
                portrait(
                    640,
                    360,
                    &[Place {
                        who: Person { lids: if (10..14).contains(&i) { 0.0 } else { 1.0 }, ..Person::cast(0) },
                        head: place(i),
                        size: 0.15,
                    }],
                    1.0,
                )
            })
            .collect(),
    );
    let srgb = space("srgb");
    let view = View::Display(srgb);
    // faces: one track, the closed eyes are noticed
    let t = faces::analyze(&src, 9, 0, 23, 3, view, &[], &Ctl::NONE).unwrap();
    assert_eq!(t.len(), 1);
    let closed: Vec<i64> = t[0].samples.iter().filter(|s| s.eyes.is_some_and(|e| e < 0.45)).map(|s| s.frame).collect();
    assert_eq!(closed, vec![12], "{:?}", t[0].samples.iter().map(|s| (s.frame, s.eyes)).collect::<Vec<_>>());
    let best = t[0].best().unwrap().frame;
    assert!(best != 12);
    // quality: the best frame is not the one with closed eyes
    let q =
        quality::analyze(&src, 0, 23, srgb, &quality::QualityOptions { step: 3, prints: false, ..Default::default() }, &Ctl::NONE).unwrap();
    assert_eq!(q.len(), 8);
    assert!(q.iter().all(|f| f.exposure > 0.6 && f.face_sharpness.is_some()) && q[4].flaws().contains(&quality::Flaw::EyesClosed));
    assert_ne!(quality::best_frames(&q, 1, 0, |_| 0.0), vec![12]);
    // shot size
    let sizes: Vec<_> = [0i64, 9, 21]
        .iter()
        .map(|f| {
            let p = grab(&src, *f, &Want::picture(640, view)).unwrap().picture.unwrap();
            shot::shot_size(&apple::faces(&p, false, false).unwrap(), &[])
        })
        .collect();
    assert_eq!(shot::typical_size(&sizes), Some(shot::ShotSize::MediumClose), "{sizes:?}");
    // reframe to 9:16: the head stays inside
    let seen = reframe::sight(&src, 0, 23, 4, view, &Ctl::NONE).unwrap();
    let p = reframe::ReframePath::plan(&seen, 0, 23, &[], 16.0 / 9.0, &reframe::ReframeOptions::default()).unwrap();
    for c in &p.crops {
        let h = place(c.frame as usize);
        assert!((h[0] as f64 - c.center[0]).abs() < c.width * 0.5, "frame {}: head {} crop {:?}", c.frame, h[0], c);
    }
    // the box tracker follows the head
    let b = Box2::centered(place(0), 0.15 * 1.7 * 9.0 / 16.0, 0.15 * 2.1);
    let t = object::track_box(&src, b, 0, 0, 23, view, &Ctl::NONE, |_| true).unwrap();
    assert_eq!(t.samples.len(), 24);
    let end = t.samples[23].bounds.center();
    assert!((end[0] - place(23)[0]).abs() < 0.03, "{end:?}");
    // colors and palette from the same frames
    let f = grab(&src, 0, &Want::pixels(320, View::Code)).unwrap().pixels.unwrap();
    let mut s = stats::StatsBuilder::new(srgb);
    s.add(&f, &[Box2::centered(place(0), 0.1, 0.25)]);
    let s = s.finish();
    assert!(s.skin.is_some_and(|k| k.confidence > 0.9 && (20.0..80.0).contains(&k.hue)), "{:?}", s.skin);
    let colors = palette::dominant(&grab(&src, 0, &Want::pixels(320, view)).unwrap().pixels.unwrap(), 6);
    assert!(colors.len() >= 3, "{colors:?}");
}
