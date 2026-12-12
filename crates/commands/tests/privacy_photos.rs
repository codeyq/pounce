//! Faces in photos are covered as those in recordings are. (Pictures of NASA, in the public domain.)
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::json;
use std::path::Path;

fn faces(k: &Kit) -> usize {
    let q = k.app.engine.active().unwrap();
    let o = pn_render::RenderOpts { output: Some("srgb".into()), ..pn_render::RenderOpts::new(q.width.min(1200), q.height.min(1200) * q.width.min(1200) / q.width.max(1)) };
    let c = q.video[0].clips[0].clone();
    let i = pn_gpu::autorelease(|| k.app.engine.render_frame(&q, c.start, &o).unwrap());
    let rgb: Vec<u8> = i.px.iter().flat_map(|p| [p[0], p[1], p[2]].map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8)).collect();
    pn_vision::apple::faces(&pn_vision::frames::Picture::from_rgb(i.w, i.h, &rgb), false, false).unwrap().len()
}
#[test]
fn faces_of_photos_are_covered() {
    let k = empty("privacy-photos");
    k.ok("project", json!({"op": "new", "name": "P"}));
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../vision/tests/people");
    let o = k.ok("media_import", json!({"paths": [d.join("long.jpg"), d.join("cupola_two.jpg")]}));
    let ids: Vec<_> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].clone()).collect();
    k.ok("photo", json!({"op": "album", "name": "A", "ids": ids}));
    k.ok("timeline", json!({"op": "activate", "name": "A"}));
    let before = faces(&k);
    assert!(before > 0);
    let was = k.p();
    let o = k.ok("privacy", json!({"op": "find", "clips": ["track:V1"], "kinds": ["faces", "plates"]}));
    println!("{o}");
    // three people in two photos, and nothing was changed
    assert_eq!((o["covers"].as_array().unwrap().len(), o["clips"].as_u64()), (3, Some(2)), "{o}");
    assert_eq!(k.p().active().unwrap(), was.active().unwrap());
    k.ok("privacy", json!({"op": "apply", "review": o["review"]}));
    let p = k.p();
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    assert_eq!(faces(&k), 0);
    let o = k.ok("privacy", json!({"op": "check", "clips": ["track:V1"], "kinds": ["faces"]}));
    assert_eq!((&o["pass"], &o["faces_found"]), (&json!(true), &json!(0)), "{o}");
    // one step of undo
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(faces(&k), before);
}
