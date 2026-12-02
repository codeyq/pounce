//! clip-auto-reframe on pictures: what is picked, or what catches the eye, stays inside of the safe box of a narrower timeline in 98 of 100 frames, the
//! move is smooth, and it goes sideways alone or up and down alone when that is asked for.
mod cutting;
use cutting::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

const N: usize = 100;
const W: usize = 640;
const H: usize = 360;
/// The middle of the thing in frame `i`, in pixels of the recording.
fn at(i: usize) -> (f32, f32) {
    let t = i as f32 / (N - 1) as f32;
    (110.0 + 420.0 * (t * t * (3.0 - 2.0 * t)), 180.0 + 60.0 * (t * 5.0).sin())
}
fn film(name: &str, size: (u32, u32)) -> Film {
    picture_film(name, N, (W, H), size, |i, x, y| {
        let g = 0.32 + 0.05 * (x * 0.021).sin() * (y * 0.033).cos();
        let (cx, cy) = at(i);
        let d = (x - cx).hypot((y - cy) * 0.8);
        if d < 34.0 {
            let s = if ((x - cx) * 0.25).sin() * ((y - cy) * 0.2).cos() > 0.0 { 0.25 } else { 0.0 };
            [0.95, 0.45 + s, 0.05]
        } else {
            [g, g * 1.05, g * 1.1]
        }
    })
}
/// The middle of the thing in a picture of the timeline, as shares of its frame.
fn seen(f: &Film, n: i64) -> Option<[f64; 2]> {
    let s = f.app.project().active().unwrap().clone();
    let p = f.picture(n);
    let (mut a, mut b, mut k) = (0.0, 0.0, 0.0);
    for (i, c) in p.iter().enumerate() {
        if c[0] > 0.7 && c[2] < 0.3 {
            a += (i % s.width as usize) as f64 + 0.5;
            b += (i / s.width as usize) as f64 + 0.5;
            k += 1.0;
        }
    }
    (k > 20.0).then(|| [a / k / s.width as f64, b / k / s.height as f64])
}
fn position(f: &Film, n: i64) -> [f64; 3] {
    let (c, s) = (f.clip(), schemas::clip_video());
    let t = c.key_origin + R.from_frame(n);
    let (p, z) = (c.video.get(s, schemas::cv::POSITION, t), c.video.get(s, schemas::cv::ZOOM, t));
    [p[0] as f64, p[1] as f64, z[0] as f64]
}
#[test]
fn what_is_picked_stays_in_the_safe_box() {
    for (name, size, more) in [
        ("point", (180u32, 320u32), json!({"point": [0.5, 0.5]})),
        ("square", (240, 240), json!({"point": [0.5, 0.5]})),
        ("eye", (180, 320), json!({"subject": "salient"})),
    ] {
        let f = film(name, size);
        let mut a = json!({"op": "reframe", "clips": [f.clip], "margin": 0.08});
        if more.get("point").is_some() {
            // where it lies in the frame of the timeline at the middle of the clip, as the timeline shows it now
            let (x, y) = at(50);
            let k = (size.0 as f64 / W as f64).min(size.1 as f64 / H as f64);
            a["point"] = json!([0.5 + (x as f64 - W as f64 / 2.0) * k / size.0 as f64, 0.5 + (y as f64 - H as f64 / 2.0) * k / size.1 as f64]);
            a["at"] = json!("50f");
        } else {
            a["subject"] = more["subject"].clone();
        }
        let o = f.call("stabilize", a);
        let inside = (0..N as i64).filter(|n| seen(&f, *n).is_some_and(|p| p.iter().all(|x| (0.1..=0.9).contains(x)))).count();
        println!("{name}: {inside} of {N} inside, {o}");
        assert!(inside * 100 >= N * 98, "{name}: {inside} of {N}");
        // smooth: its speed has no jumps
        let v: Vec<[f64; 3]> = (0..N as i64).map(|n| position(&f, n)).collect();
        let jump = v.windows(3).map(|w| ((w[2][0] - 2.0 * w[1][0] + w[0][0]).abs() + (w[2][1] - 2.0 * w[1][1] + w[0][1]).abs()) / size.0 as f64).fold(0.0, f64::max);
        assert!(jump < 0.012, "{name}: {jump} of the width a frame a frame");
        // nothing but keys of position and zoom, one step takes them back
        let c = f.clip();
        assert!(c.video.iter().all(|x| ["position", "zoom", "fit"].contains(&&*x.id)) && c.video.animated("position"), "{name}");
        f.undo();
        assert!(!f.clip().video.animated("position"));
    }
}
#[test]
fn sideways_alone_and_up_and_down_alone() {
    let moves = |f: &Film| {
        let v: Vec<[f64; 3]> = (0..N as i64).map(|n| position(f, n)).collect();
        let span = |c: usize| v.iter().map(|x| x[c]).fold(f64::MIN, f64::max) - v.iter().map(|x| x[c]).fold(f64::MAX, f64::min);
        (span(0), span(1))
    };
    let point = |f: &Film, more: Value| {
        let s = f.app.project().active().unwrap().clone();
        let k = (s.width as f64 / W as f64).min(s.height as f64 / H as f64);
        let (x, y) = at(50);
        let mut a = json!({"op": "reframe", "clips": [f.clip], "max_zoom": 1.8, "at": "50f", "point": [0.5 + (x as f64 - W as f64 / 2.0) * k / s.width as f64, 0.5 + (y as f64 - H as f64 / 2.0) * k / s.height as f64]});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        f.call("stabilize", a);
    };
    let f = film("pan", (180, 320));
    point(&f, json!({}));
    let both = moves(&f);
    f.undo();
    point(&f, json!({"tilt": false}));
    let pan = moves(&f);
    f.undo();
    point(&f, json!({"pan": false}));
    let tilt = moves(&f);
    println!("both {both:?}, sideways {pan:?}, up and down {tilt:?}");
    assert!(both.0 > 100.0 && pan.0 > 100.0 && pan.1 < 1.0, "{both:?} {pan:?}");
    assert!(tilt.0 < 1.0, "{tilt:?}");
    // the shape of the timeline and that of the recording are the same: there is nothing to choose
    let f = film("same", (W as u32, H as u32));
    assert!(f.no("stabilize", json!({"op": "reframe", "clips": [f.clip]})).contains("shape of the timeline already"));
    let _ = Time::ZERO;
}
