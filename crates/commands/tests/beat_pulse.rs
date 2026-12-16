//! `pan_zoom op=beats`: pictures come closer for a moment, or shake, on the beats of the music, and are as they were between them.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::json;

fn zoom(c: &Clip, t: f64) -> f32 {
    c.video.v2(schemas::clip_video(), schemas::cv::ZOOM, c.local_time(Time::from_secs(t))).x
}
fn position(c: &Clip, t: f64) -> [f32; 2] {
    let v = c.video.v2(schemas::clip_video(), schemas::cv::POSITION, c.local_time(Time::from_secs(t)));
    [v.x, v.y]
}
#[test]
fn pictures_pulse_with_the_music() {
    let Some(f) = movie() else { return };
    let k = empty("beat-pulse");
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [320, 180]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    let c: Vec<String> = [("0s", "5s"), ("2s", "7s")].iter().map(|(i, o)| k.ok("place", json!({"source": {"media": m, "in": i, "out": o, "audio": false}, "mode": "append"}))["video"][0].as_str().unwrap().to_string()).collect();
    let e = k.no("pan_zoom", json!({"op": "beats"}));
    assert!(e.contains("no music with a beat"), "{e}");
    k.ok("sound_library", json!({"op": "compose", "style": "upbeat", "seed": 3}));
    let was = k.p();
    let o = k.ok("pan_zoom", json!({"op": "beats"}));
    println!("{o}");
    assert_eq!(o["clips"].as_array().unwrap().len(), 2, "{o}");
    let p = k.p();
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    let s = p.active().unwrap();
    let id = |x: &String| x.trim_start_matches("clip:").parse::<u64>().unwrap();
    let x = s.clip(id(&c[0])).unwrap();
    // on a beat it is closer, and shortly before it as it was
    let keys: Vec<Keyframe> = x.video.keys("zoom").map(|k| k.to_vec()).unwrap_or_default();
    let peaks: Vec<f64> = keys.iter().filter(|k| k.v[0] > 1.05).map(|k| (x.start + k.t - x.key_origin).secs()).collect();
    assert!(peaks.len() >= 4, "{keys:?}");
    for t in &peaks {
        assert!((zoom(x, *t) - 1.08).abs() < 1e-3 && (zoom(x, t - 0.05) - 1.0).abs() < 1e-3, "{t}: {} {}", zoom(x, *t), zoom(x, t - 0.05));
        assert!(zoom(x, t + 0.1) < 1.08 && zoom(x, t + 0.1) > 1.0, "{t}: it goes back softly: {}", zoom(x, t + 0.1));
    }
    // between beats it is as it was; the length and place of the clip stay
    assert!((zoom(x, peaks[0] + 0.45) - 1.0).abs() < 1e-3 || peaks.windows(2).any(|w| w[1] - w[0] < 0.5));
    let y = was.active().unwrap().clip(id(&c[0])).unwrap();
    assert_eq!((x.start, x.dur), (y.start, y.dur));
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(k.p().active().unwrap().video, was.active().unwrap().video);
    // a shake moves it and brings it back; it is a little closer all the time: by twice the shake (2 % of the width) of the height, the shorter side
    k.ok("pan_zoom", json!({"op": "beats", "clips": [c[1]], "kind": "shake"}));
    let p = k.p();
    let x = p.active().unwrap().clip(id(&c[1])).unwrap();
    assert!((zoom(x, x.start.secs() + 0.1) - (1.0 + 2.0 * 6.4 / 180.0)).abs() < 1e-3, "{}", zoom(x, x.start.secs() + 0.1));
    let keys: Vec<Keyframe> = x.video.keys("position").map(|k| k.to_vec()).unwrap_or_default();
    let moved = keys.iter().filter(|k| k.v[0].hypot(k.v[1]) > 5.0).count();
    assert!(moved >= 4, "{keys:?}");
    let end = x.end().secs() - 0.01;
    assert!(position(x, end)[0].abs() < 0.5 && position(x, end)[1].abs() < 0.5);
    // what moves already is left alone
    let e = k.no("pan_zoom", json!({"op": "beats", "clips": [c[1]]}));
    assert!(e.contains("moves already"), "{e}");
}
