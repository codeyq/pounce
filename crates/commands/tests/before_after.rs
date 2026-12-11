//! `grade op=before_after`: what a grade does is shown in the film.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

/// Two shots of a picture, and a colour; the first one is graded.
fn film(name: &str) -> (Kit, Vec<String>) {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [640, 360]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [640, 360]}));
    let (w, h) = (640u32, 360u32);
    let f = k.dir.join("a.png");
    std::fs::write(&f, pn_media::encode_image(&pn_media::Image { w, h, px: vec![[0.4, 0.4, 0.4, 1.0]; (w * h) as usize], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    let c: Vec<String> = ["4s", "4s", "20f"].iter().map(|d| k.ok("place", json!({"source": m, "mode": "append", "duration": d}))["video"][0].as_str().unwrap().to_string()).collect();
    k.ok("param_set", json!({"target": format!("node:{}/1", c[0].trim_start_matches("clip:")), "values": {"gain": [1.0, 0.2, 0.2, 1.0]}}));
    k.ok("param_set", json!({"target": format!("node:{}/1", c[2].trim_start_matches("clip:")), "values": {"gain": [1.0, 0.2, 0.2, 1.0]}}));
    (k, c)
}
fn seen(k: &Kit, t: f64) -> pn_media::Image {
    let q = k.app.engine.active().unwrap();
    pn_gpu::autorelease(|| k.app.engine.render_frame(&q, Time::from_secs(t), &pn_render::RenderOpts::new(640, 360)).unwrap())
}
#[test]
fn what_a_grade_does_is_shown() {
    let (k, c) = film("before-after");
    let was = k.p();
    let o = k.ok("grade", json!({"op": "before_after", "clips": c, "words": ["Before", "After"]}));
    assert_eq!((o["shots"].as_array().unwrap().len(), o["left"].as_array().unwrap().len()), (1, 2), "{o}");
    assert_eq!((&o["left"][0]["why"], &o["left"][1]["why"], &o["shots"][0]["as"]), (&json!("has no grade"), &json!("too short"), &json!("ungraded")));
    let p = k.p();
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    let s = p.active().unwrap();
    assert_eq!(s.duration(), was.active().unwrap().duration());
    assert_eq!(s.video[0].clips.len(), 4);
    assert_eq!(s.video.iter().flat_map(|t| &t.clips).filter(|c| c.kind == ClipKind::Title).map(|c| (c.gen_params.text("text").to_string(), c.start.secs(), c.end().secs())).collect::<Vec<_>>(), [("Before".to_string(), 0.0, 2.4), ("After".to_string(), 2.0, 4.0)]);
    // grey, then red; in the middle a line with grey on one side of it and red on the other
    let red = |i: &pn_media::Image, x: u32| { let p = i.px[(120 * i.w + x) as usize]; p[0] - p[1] };
    let (a, m, b) = (seen(&k, 0.5), seen(&k, 2.0), seen(&k, 3.5));
    assert!(red(&a, 320).abs() < 0.02 && red(&b, 320) > 0.1, "{} {}", red(&a, 320), red(&b, 320));
    assert!((red(&m, 20) - red(&m, 620)).abs() > 0.1, "{} {}", red(&m, 20), red(&m, 620));
    let light = (0..640usize).map(|x| m.px[120 * 640 + x][..3].iter().copied().fold(1.0, f32::min)).fold(0.0, f32::max);
    assert!(light > 0.7, "a white line: {light}");
    // one step takes all of it back
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(k.p().active().unwrap().video[0].clips.len(), 3);
    // as it was recorded, where that is asked for; without words
    let o = k.ok("grade", json!({"op": "before_after", "clips": [c[1]], "before": "recorded"}));
    assert_eq!((&o["shots"][0]["as"], o["shots"][0]["titles"].as_array().unwrap().len()), (&json!("recorded"), 0));
    let e = k.no("grade", json!({"op": "before_after", "clips": [c[2]]}));
    assert!(e.contains("too short"), "{e}");
    let e: Value = json!(k.no("grade", json!({"op": "before_after", "clips": [c[0]], "words": ["one"]})));
    assert!(e.as_str().unwrap().contains("two"), "{e}");
}
/// To look at: BEFORE_PICTURES=folder, of recordings in log of media/kit.
#[test]
fn pictures_of_before_and_after() {
    let Some(to) = std::env::var_os("BEFORE_PICTURES") else { return };
    let k = empty("before-after-pictures");
    let kit = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../../media/kit");
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [1920, 1080]}));
    for (i, f) in ["SONY ILCE-7RM5", "NIKON Z f", "DJI Mini 4 Pro"].iter().enumerate() {
        let Some(f) = std::fs::read_dir(kit.join(f)).unwrap().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| ["mp4", "mov"].contains(&e.to_string_lossy().to_lowercase().as_str()))) else { continue };
        let o = k.ok("media_import", json!({"paths": [f]}));
        let c = k.ok("place", json!({"source": {"media": o["imported"][0]["id"], "in": "0s", "out": "3s"}, "mode": "append"}))["video"][0].clone();
        k.ok("grade", json!({"op": "auto", "clips": [c]}));
        let o = k.ok("grade", json!({"op": "before_after", "clips": [c], "words": ["原片", "调色后"]}));
        println!("{} {o}", f.display());
        for (n, t) in [(0, 0.8), (1, 1.4), (2, 2.4)] {
            let q = k.app.engine.active().unwrap();
            let img = pn_gpu::autorelease(|| k.app.engine.render_frame(&q, Time::from_secs(i as f64 * 3.0 + t), &pn_render::RenderOpts::new(960, 540)).unwrap());
            pn_media::save_image(&std::path::Path::new(&to).join(format!("ba_{i}_{n}.jpg")), &img, pn_media::ImageFormat::Jpeg, 0.9).unwrap();
        }
    }
}
