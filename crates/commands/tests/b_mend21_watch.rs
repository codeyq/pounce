//! media-watch-folder (b-mend21) through the command: how long a watched folder waits is set and listed, kept when it is watched anew, refused out of its range;
//! an item that grew after it came says so in media_get.
mod common;
use common::*;
use serde_json::json;
use std::time::{Duration, Instant};

#[test]
fn the_wait_of_a_folder() {
    let k = empty("m21-wait");
    let d = k.dir.join("in");
    std::fs::create_dir_all(&d).unwrap();
    let o = k.ok("media_import", json!({"watch": d}));
    assert_eq!(o["watched"][0]["wait"], json!(2.0), "{o}");
    k.ok("media_import", json!({"watch": d, "wait": 9.5, "dry_run": true}));
    assert_eq!(k.app.engine.watched.folders()[0].wait, None, "a rehearsal changes nothing");
    let o = k.ok("media_import", json!({"watch": d, "wait": 9.5}));
    assert_eq!(o["watched"][0]["wait"], json!(9.5), "{o}");
    // (watched anew without it, it stays)
    let o = k.ok("media_import", json!({"watch": d}));
    assert_eq!(o["watched"][0]["wait"], json!(9.5), "{o}");
    let o = k.ok("media_import", json!({"watch": d, "wait": 0}));
    assert_eq!((o["watched"][0]["wait"].clone(), k.app.engine.watched.folders()[0].wait), (json!(2.0), None), "0 is the default");
    for (a, why) in [
        (json!({"watch": d, "wait": -1}), "from 0 to 3600"),
        (json!({"watch": d, "wait": 3601}), "from 0 to 3600"),
        (json!({"watch": d, "wait": "long"}), "expected number"),
        (json!({"watch": d, "wait": 5, "stop": true}), "not with stop"),
        (json!({"paths": [d], "wait": 5}), "wait is for watch"),
    ] {
        let e = k.no("media_import", a.clone());
        assert!(e.contains(why), "{a}: {e}");
    }
    k.ok("media_import", json!({"watch": d, "stop": true}));
}
/// What came before it was whole says so where it is looked at: how long it was, and how long the folder waited.
#[test]
fn what_grew_says_so() {
    let k = empty("m21-grew");
    let d = k.dir.join("in");
    std::fs::create_dir_all(&d).unwrap();
    let f = k.dir.join("a.ts");
    let ok = std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=160x90:rate=25,trim=end_frame=100", "-c:v", "libx264", "-g", "25", "-f", "mpegts", "-threads", "4"]).arg(&f).status().is_ok_and(|s| s.success());
    if !ok {
        pn_base::skips::missing("ffmpeg");
        return;
    }
    let data = std::fs::read(&f).unwrap();
    k.ok("media_import", json!({"watch": d}));
    let t = Instant::now();
    let at = |s: f64| pn_gpu::autorelease(|| pn_engine::watched::poll(&k.app.engine, t + Duration::from_secs_f64(s), pn_engine::watched::REST)).len();
    std::fs::write(d.join("a.ts"), &data[..data.len() / 188 / 2 * 188]).unwrap();
    assert_eq!((0..16).map(|i| at(i as f64 * 0.5)).sum::<usize>(), 1);
    std::fs::write(d.join("a.ts"), &data).unwrap();
    assert_eq!((16..60).map(|i| at(i as f64 * 0.5)).sum::<usize>(), 0);
    let o = k.ok("media_get", json!({}));
    let g = &o["items"][0]["grew"];
    assert!(g["was_s"].as_f64().is_some_and(|x| x > 0.5 && x < 3.0) && g["waited_s"] == json!(5.0), "{o}");
    assert!(g["text"].as_str().unwrap().contains("it grew after it came"), "{o}");
    assert!((o["items"][0]["duration_s"].as_f64().unwrap() - 4.0).abs() < 0.1, "{o}");
    k.ok("media_import", json!({"watch": d, "stop": true}));
}
