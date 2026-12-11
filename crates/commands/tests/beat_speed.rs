//! `speed op=beats`: the speed of pictures goes with the music.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::json;

/// How fast a clip runs at a time of the timeline.
fn speed(c: &Clip, t: f64) -> f64 {
    let at = |t: f64| c.source_time(Time::from_secs(t)).secs();
    (at(t + 0.02) - at(t - 0.02)) / 0.04
}
#[test]
fn pictures_go_with_the_music() {
    let Some(f) = movie() else { return };
    let k = empty("beat-speed");
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [320, 180]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    let c: Vec<String> = [("0s", "5s"), ("2s", "7s"), ("3s", "3.4s")].iter().map(|(i, o)| k.ok("place", json!({"source": {"media": m, "in": i, "out": o, "audio": false}, "mode": "append"}))["video"][0].as_str().unwrap().to_string()).collect();
    let e = k.no("speed", json!({"op": "beats"}));
    assert!(e.contains("no music with a beat"), "{e}");
    k.ok("sound_library", json!({"op": "compose", "style": "upbeat", "seed": 3}));
    let was = k.p();
    let o = k.ok("speed", json!({"op": "beats"}));
    println!("{o}");
    assert_eq!((o["clips"].as_array().unwrap().len(), &o["left"][0]["why"]), (2, &json!("has no beat inside")), "{o}");
    let p = k.p();
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    let (s, b) = (p.active().unwrap(), was.active().unwrap());
    assert_eq!(s.duration(), b.duration());
    for id in &c[..2] {
        let id = id.trim_start_matches("clip:").parse().unwrap();
        let (x, y) = (s.clip(id).unwrap(), b.clip(id).unwrap());
        assert_eq!((x.start, x.dur), (y.start, y.dur));
        // it begins and ends with what it did, and shows the same at every beat
        let points: Vec<&RemapPoint> = x.remap.iter().collect();
        assert!(points.len() >= 4, "{points:?}");
        for q in &points {
            let t = x.start + q.t - x.key_origin;
            assert!((x.source_time(t.min(x.end())).secs() - y.source_time(t.min(y.end())).secs()).abs() < 0.03);
        }
        // slow on a beat, fast before the next one
        for q in &points[1..points.len() - 1] {
            let t = (x.start + q.t - x.key_origin).secs();
            let (before, after) = (speed(x, t - 0.05), speed(x, t + 0.05));
            assert!(before > 1.7 && after < 0.8, "{t}: {before} then {after}");
        }
    }
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(k.p().active().unwrap().video, b.video);
    // a little of it
    k.ok("speed", json!({"op": "beats", "clips": [c[0]], "strength": 0.2}));
    let p = k.p();
    let x = p.active().unwrap().clip(c[0].trim_start_matches("clip:").parse().unwrap()).unwrap();
    let fastest = (5..480).map(|i| speed(x, i as f64 / 100.0)).fold(0.0, f64::max);
    assert!(fastest > 1.1 && fastest < 1.7, "{fastest}");
}
