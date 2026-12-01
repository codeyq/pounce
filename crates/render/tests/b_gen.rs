//! Generators that move (title-generators): the leader and its hand, noise, the clock of the timeline, against formulas written here.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::f64::consts::TAU;

fn shot(kind: &str, v: Value, w: u32, h: u32, t: f64, dur: f64, start_tc: Option<Time>) -> Pic {
    let mut s = Setup::new(w, h);
    let schema = schemas::generator(kind).unwrap();
    s.clip.kind = ClipKind::Generator;
    s.clip.media = 0;
    s.clip.generator = kind.into();
    s.clip.dur = Time::from_secs(dur);
    for (k, x) in v.as_object().unwrap() {
        s.clip.gen_params.set_json(schema, k, x, None).unwrap()
    }
    let (p, mut q) = s.build();
    if let Some(tc) = start_tc {
        Arc::make_mut(&mut q).start_tc = tc
    }
    render_at(&p, &q, q.rate.snap_down(Time::from_secs(t)), &RenderOpts { transparent: true, ..opts(w, h) }, &|_: &Need| None)
}
use std::sync::Arc;

/// The hand of the leader goes round once a second, clockwise from the top; behind it the field is darker, two rings stand, and the number is the seconds that
/// are left.
#[test]
fn the_leader_counts_down() {
    let (w, h) = (640u32, 360u32);
    let dur = 10.0;
    // of 24 frames a second
    for t in [0.0, 0.25, 0.5, 0.75, 4.125, 9.0 + 5.0 / 24.0] {
        let p = shot("countdown", json!({}), w, h, t, dur, None);
        let left = dur - t;
        let share = (left.ceil().max(1.0) - left).clamp(0.0, 1.0);
        // on a circle between the number and the rings: what is behind the hand is dark, what is before it is light
        let (mut wrong, mut n) = (0, 0);
        for i in 0..720 {
            let a = i as f64 / 720.0;
            let d = (a - share).rem_euclid(1.0);
            // not at the hand, the cross and the start
            let line = (a * 4.0 - (a * 4.0).round()).abs() < 0.12;
            if line || d < 0.02 || d > 0.98 || a < 0.02 || a > 0.98 {
                continue;
            }
            let r = 0.45 * h as f64;
            let (x, y) = (0.5 * w as f64 + r * (a * TAU).sin(), 0.5 * h as f64 - r * (a * TAU).cos());
            let v = p.at(x as usize, y as usize)[0];
            n += 1;
            wrong += ((v < 0.56) != (a < share)) as u32
        }
        assert!(n > 250 && wrong == 0, "at {t}: {wrong} of {n}");
        // the hand itself
        if share > 0.0 {
            let a = share * TAU;
            let r = 0.45 * h as f64;
            let dark = (-3..=3).map(|k| p.at((0.5 * w as f64 + r * a.sin() + k as f64 * a.cos()) as usize, (0.5 * h as f64 - r * a.cos() + k as f64 * a.sin()) as usize)[0]).fold(1.0f32, f32::min);
            assert!(dark < 0.35, "at {t}: no hand ({dark})")
        }
        // rings
        for r in [0.40, 0.335] {
            let a = TAU * 0.13;
            let v = p.at((0.5 * w as f64 + r * h as f64 * a.sin()) as usize, (0.5 * h as f64 - r * h as f64 * a.cos()) as usize)[0];
            assert!(v > 0.8, "at {t}: no ring at {r} ({v})")
        }
    }
    // the same second the same number, the next another one: by the pictures at the same place of the hand
    let mid = |t: f64| shot("countdown", json!({}), w, h, t, dur, None).crop(240, 100, 160, 160);
    let far = |a: &Pic, b: &Pic| a.px.iter().zip(&b.px).filter(|(x, y)| (x[0] - y[0]).abs() > 0.3).count();
    assert!(far(&mid(0.5), &mid(1.5)) > 300 && far(&mid(3.5), &mid(4.5)) > 200);
    // counted from the end of the clip: a clip of 6 seconds shows at 0.5 s what one of 10 shows at 4.5 s
    assert!(far(&shot("countdown", json!({}), w, h, 0.5, 6.0, None), &shot("countdown", json!({}), w, h, 4.5, 10.0, None)) == 0);
}
/// Noise: as bright as grey in the mean, by its contrast (0.35 + 2.4 x share), its features as large as its scale, moving at its speed; the same every time.
#[test]
fn noise_has_its_scale_and_contrast() {
    let (w, h) = (640u32, 360u32);
    let at = |v: Value, t: f64| shot("noise", v, w, h, t, 10.0, None);
    let stats = |p: &Pic| {
        let n = p.px.len() as f64;
        let m = p.px.iter().map(|c| c[0] as f64).sum::<f64>() / n;
        (m, (p.px.iter().map(|c| (c[0] as f64 - m).powi(2)).sum::<f64>() / n).sqrt())
    };
    let base = json!({"scale": 60, "contrast": 10, "speed": 1});
    let with = |k: &str, x: f64| {
        let mut v = base.clone();
        v[k] = json!(x);
        v
    };
    let a = at(base.clone(), 1.0);
    assert!(a.px.iter().all(|c| c[0] == c[1] && c[1] == c[2] && c[3] == 1.0), "grey");
    let ((m, s), (m2, s2)) = (stats(&a), stats(&at(with("contrast", 20.0), 1.0)));
    assert!((m - 0.5).abs() < 0.03 && (m2 - 0.5).abs() < 0.05 && (s2 / s - (0.35 + 2.4 * 0.2) / (0.35 + 2.4 * 0.1)).abs() < 0.03, "{m} {s} {m2} {s2}");
    let least = stats(&at(with("contrast", 0.0), 1.0)).1;
    assert!((least / s - 0.35 / (0.35 + 2.4 * 0.1)).abs() < 0.03, "{least}");
    // the same picture twice as large: scale 120 at the middle is scale 60 stretched
    let b = at(with("scale", 120.0), 1.0);
    let mut worst = 0f32;
    for y in 60..300 {
        for x in 60..580 {
            let (u, v) = (320.0 + (x as f32 + 0.5 - 320.0) * 2.0, 180.0 + (y as f32 + 0.5 - 180.0) * 2.0);
            let (u, v) = (u - 0.5, v - 0.5);
            if u < 1.0 || v < 1.0 || u > 637.0 || v > 357.0 {
                continue;
            }
            let (i, j, fx, fy) = (u as usize, v as usize, u.fract(), v.fract());
            let g = |i: usize, j: usize| b.at(i, j)[0];
            let s = (g(i, j) * (1.0 - fx) + g(i + 1, j) * fx) * (1.0 - fy) + (g(i, j + 1) * (1.0 - fx) + g(i + 1, j + 1) * fx) * fy;
            worst = worst.max((s - a.at(x, y)[0]).abs())
        }
    }
    assert!(worst < 0.02, "{worst}");
    // it moves with its speed, not without one; the same time is the same picture, twice the speed is the same a half as late
    assert!(at(base.clone(), 1.0).px == a.px && at(base.clone(), 1.5).px != a.px);
    assert!(at(with("speed", 0.0), 1.0).px == at(with("speed", 0.0), 3.0).px);
    let (x, y) = (at(with("speed", 2.0), 1.0), at(with("speed", 1.0), 2.0));
    assert!(max_diff(&x, &y) < 2e-3, "{}", max_diff(&x, &y));
}
/// The timecode of a frame is that of the timeline, from its first timecode on: a picture of the same numbers is the same wherever they come from.
#[test]
fn the_clock_is_that_of_the_timeline() {
    let (w, h) = (640u32, 360u32);
    let at = |t: f64, tc: f64| shot("timecode", json!({}), w, h, t, 10.0, Some(Time::from_secs(tc)));
    assert!(at(2.0, 3600.0).px == at(0.0, 3602.0).px && at(2.0, 3600.0).px != at(2.0, 0.0).px);
    let f = 1.0 / 24.0;
    assert!(at(1.0, 0.0).px != at(1.0 + f, 0.0).px && at(1.0, 0.0).px == at(0.0, 1.0).px);
}
