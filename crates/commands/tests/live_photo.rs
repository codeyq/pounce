//! `render op=live`: what is said before a photo that moves is made. (The movie needs the encoder: media, tests/write.rs.)
mod common;
use common::*;
use serde_json::json;

#[test]
fn a_photo_that_moves_is_prepared() {
    let k = empty("live-photo");
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [1280, 720]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [1280, 720]}));
    let to = k.dir.join("IMG_0001");
    let e = k.no("render", json!({"op": "live", "path": to}));
    assert!(e.contains("not in the film"), "{e}");
    k.ok("place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": "10s"}, "mode": "append"}));
    // rehearsed: nothing is written
    for (at, dur, secs) in [("5s", None, 3.0), ("0s", None, 3.0), ("9.9s", Some("2s"), 2.0)] {
        let mut a = json!({"op": "live", "path": to, "at": at, "dry_run": true});
        if let Some(d) = dur {
            a["dur"] = json!(d)
        }
        let o = k.ok("render", a);
        assert_eq!((o["seconds"].as_f64(), o["photo"].as_str().unwrap().ends_with("IMG_0001.jpg"), o["movie"].as_str().unwrap().ends_with("IMG_0001.mov")), (Some(secs), true, true), "{o}");
    }
    assert_eq!(std::fs::read_dir(&k.dir).unwrap().flatten().filter(|f| f.file_name().to_string_lossy().starts_with("IMG_")).count(), 0);
    let e = k.no("render", json!({"op": "live", "path": to, "dur": "20s"}));
    assert!(e.contains("from 1 to 10"), "{e}");
    // what is there stays
    std::fs::write(to.with_extension("mov"), "x").unwrap();
    let e = k.no("render", json!({"op": "live", "path": to, "at": "1s"}));
    assert!(e.contains("IMG_0001.mov"), "{e}");
}
