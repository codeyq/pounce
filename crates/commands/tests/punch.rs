//! `pan_zoom op=punch`: every other shot of the same recording comes closer; long ones are cut where sentences begin.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

/// A film of one picture, in pieces of these seconds.
fn film(name: &str, pieces: &[f64]) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [640, 360]}));
    k.ok("timeline", json!({"op": "create", "name": "Talk", "rate": "25", "size": [640, 360]}));
    let (w, h) = (640u32, 360u32);
    let px = (0..w * h).map(|i| { let (x, y) = (i % w, i / w); [x as f32 / w as f32, y as f32 / h as f32, ((x / 20 + y / 20) % 2) as f32 * 0.5, 1.0] }).collect();
    let f = k.dir.join("talk.png");
    std::fs::write(&f, pn_media::encode_image(&pn_media::Image { w, h, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    for s in pieces {
        k.ok("place", json!({"source": m, "mode": "append", "duration": format!("{s}s")}));
    }
    k
}
fn zooms(k: &Kit) -> Vec<f32> {
    let p = k.p();
    let sc = schemas::clip_video();
    p.active().unwrap().video[0].clips.iter().map(|c| (c.video.v2(sc, schemas::cv::ZOOM, c.key_origin).x * 100.0).round() / 100.0).collect()
}
#[test]
fn every_other_shot_comes_closer() {
    let k = film("punch", &[2.0, 2.0, 2.0, 2.0, 2.0]);
    let o = k.ok("pan_zoom", json!({"op": "punch"}));
    assert_eq!(zooms(&k), [1.0, 1.15, 1.0, 1.15, 1.0], "{o}");
    assert_eq!(o["closer"].as_array().unwrap().len(), 2);
    // the picture fills the frame as before
    let p = k.p();
    let s = p.active().unwrap();
    let c = &s.video[0].clips[1];
    let g = pn_render::geometry(c, c.key_origin, 640.0, 360.0, s, 640, 360);
    assert!(g.bounds[0] <= 0.01 && g.bounds[1] <= 0.01 && g.bounds[2] >= 639.99 && g.bounds[3] >= 359.99, "{:?}", g.bounds);
    // again: as close, not closer still; another amount: that
    k.ok("pan_zoom", json!({"op": "punch"}));
    assert_eq!(zooms(&k), [1.0, 1.15, 1.0, 1.15, 1.0]);
    k.ok("pan_zoom", json!({"op": "punch", "amount": 1.3}));
    assert_eq!(zooms(&k), [1.0, 1.3, 1.0, 1.3, 1.0]);
    // (the second time nothing changed: no step)
    for _ in 0..2 {
        k.ok("history", json!({"op": "undo"}));
    }
    assert_eq!(zooms(&k), [1.0; 5], "one step each");
    // only those that are named
    let ids: Vec<Id> = k.p().active().unwrap().video[0].clips.iter().map(|c| c.id).collect();
    k.ok("pan_zoom", json!({"op": "punch", "clips": [format!("clip:{}", ids[2]), format!("clip:{}", ids[3])]}));
    assert_eq!(zooms(&k), [1.0, 1.0, 1.0, 1.15, 1.0]);
}
#[test]
fn what_moves_is_left_alone_and_gaps_begin_anew() {
    let k = film("punch-left", &[2.0, 2.0, 2.0, 2.0]);
    let ids: Vec<Id> = k.p().active().unwrap().video[0].clips.iter().map(|c| c.id).collect();
    k.ok("pan_zoom", json!({"op": "set", "clips": [format!("clip:{}", ids[1])], "preset": "zoom_in"}));
    let was = k.p().active().unwrap().clip(ids[1]).unwrap().video.clone();
    let o = k.ok("pan_zoom", json!({"op": "punch"}));
    assert_eq!(k.p().active().unwrap().clip(ids[1]).unwrap().video, was);
    assert_eq!(o["left"][0]["why"], "moves already", "{o}");
    let z = zooms(&k);
    assert_eq!((z[0], z[2], z[3]), (1.0, 1.15, 1.0), "{z:?}");
    // a shot after a gap begins wide
    let k = film("punch-gap", &[2.0, 2.0, 2.0, 2.0]);
    let ids: Vec<Id> = k.p().active().unwrap().video[0].clips.iter().map(|c| c.id).collect();
    k.ok("edit", json!({"op": "delete", "clips": [format!("clip:{}", ids[1])]}));
    k.ok("pan_zoom", json!({"op": "punch"}));
    assert_eq!(zooms(&k), [1.0, 1.0, 1.15]);
}
#[test]
fn long_shots_are_cut_where_sentences_begin() {
    let k = film("punch-long", &[20.0]);
    let o = k.ok("pan_zoom", json!({"op": "punch"}));
    assert!(o["cut"] == 0 && o["note"].is_string() && zooms(&k) == [1.0], "nothing says where sentences begin: {o}");
    let lines: Vec<Value> = [0.2, 3.0, 6.5, 10.0, 13.2, 17.0].windows(2).map(|w| json!({"text": "A sentence.", "start": w[0], "end": w[1] - 0.2})).collect();
    k.ok("subtitle", json!({"op": "add_many", "items": lines}));
    let dry = k.ok("pan_zoom", json!({"op": "punch", "dry_run": true}));
    assert_eq!(zooms(&k), [1.0], "{dry}");
    let o = k.ok("pan_zoom", json!({"op": "punch"}));
    assert_eq!((o["cut"].as_u64(), zooms(&k)), (Some(2), vec![1.0, 1.15, 1.0]), "{o}");
    let p = k.p();
    let at: Vec<f64> = p.active().unwrap().video[0].clips.iter().map(|c| c.start.secs()).collect();
    assert!((at[1] - 6.52).abs() < 0.05 && (at[2] - 13.2).abs() < 0.05, "{at:?}");
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(zooms(&k), [1.0]);
    let o = k.ok("pan_zoom", json!({"op": "punch", "split": false}));
    assert!(o["cut"] == 0 && zooms(&k) == [1.0], "{o}");
}
