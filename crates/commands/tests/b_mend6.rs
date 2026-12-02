//! What is asked nowhere else: repaired sounds, charts, groups and pages of writing.
mod common;
use common::*;
use pn_model::*;
use serde_json::json;
use std::sync::Arc;

/// The matte of a sequence begins where the loader of its pictures does: a clip that was trimmed, and then made a composition.
#[test]
fn a_matte_begins_where_its_pictures_do() {
    let k = empty("mend6-matte");
    let rate = pn_base::FrameRate::new(24, 1);
    k.app.engine.doc.edit("", "", |p| {
        let v = VideoStream { width: 64, height: 64, rate, frames: 48, duration: rate.from_frame(48), ..Default::default() };
        let m = MediaItem { id: 7, name: "seq".into(), path: "/nowhere/shot.0001.exr".into(), offline: true, info: MediaInfo { container: "image_sequence".into(), duration: rate.from_frame(48), video: vec![v], ..Default::default() }, ..Default::default() };
        p.media.insert(7, Arc::new(m.clone()));
        p.media.insert(8, Arc::new(MediaItem { id: 8, path: "/nowhere/other.0001.exr".into(), ..m }));
        p.next_id = p.next_id.max(1000);
        let c = Clip { id: 900, media: 7, dur: rate.from_frame(20), src_in: rate.from_frame(12), ..Default::default() };
        let t = Track { id: 901, clips: vec![Arc::new(c)], ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { name: "T".into(), rate, width: 64, height: 64, video: vec![Arc::new(t)], ..Default::default() });
        Ok(())
    }).unwrap();
    let c = k.ok("comp", json!({"op": "create", "clips": ["clip:900"]}))["comp"].as_str().unwrap()[5..].parse::<u64>().unwrap();
    let begins = |m: &str| {
        let o = k.ok("comp", json!({"op": "add", "comp": c, "kind": "channel.crypto", "media": m}));
        let n: u64 = o["node"].as_str().unwrap().rsplit('/').next().unwrap().parse().unwrap();
        k.p().comp(c).unwrap().find(n).unwrap().src_in
    };
    assert_eq!(begins("media:7"), rate.from_frame(12));
    assert_eq!(begins("media:8"), pn_base::Time::ZERO, "other files have their own beginning");
}
/// A particle of Arabic or Hebrew is written with its word; what only ends like one is another word.
#[test]
fn particles_are_no_part_of_a_word() {
    let k = empty("mend6-terms");
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    k.ok("subtitle", json!({"op": "add", "text": "We stayed at Sayram Lake.", "at": 1.0, "dur": 2.0}));
    k.ok("subtitle", json!({"op": "language", "language": "en"}));
    let go = |language: &str, term: &str, text: &str| {
        let r = k.run("subtitle", json!({"op": "translate", "language": language, "glossary": {"Sayram Lake": term}, "texts": [text]}));
        if r.is_ok() {
            k.ok("history", json!({"op": "undo"}));
        }
        r.is_ok()
    };
    for (text, there) in [("أقمنا بسيرام أمس", true), ("وبسيرام أقمنا", true), ("السيرام", true), ("فكالسيرام", true), ("أقمنا قسيرام أمس", false), ("سيرامي", false), ("أقمنا هناك", false)] {
        assert_eq!(go("ar", "سيرام", text), there, "{text}");
    }
    for (text, there) in [("型号3很好", true), ("新型号3", true), ("型号30很好", false), ("型号3A", false), ("型号3、型号30", true)] {
        assert_eq!(go("zh", "型号3", text), there, "{text}");
    }
}
/// A template has the keyframes of an effect's outlines and of their tracking, counted from where the title begins that it was made of (K5 of the judge).
#[test]
fn a_template_has_the_keyframes_of_outlines() {
    use pn_base::Time;
    use pn_model::vector::{VPoint, VShape, VState};
    let k = empty("mend6-template");
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    let id = |v: &serde_json::Value| -> u64 { v.as_str().unwrap().rsplit(':').next().unwrap().parse().unwrap() };
    let t = id(&k.ok("title", json!({"op": "add", "text": "名", "at": 0, "dur": 3}))["clip"]);
    let s = |x: f64| Time::from_secs(x);
    k.app.engine.doc.edit("", "", |p| {
        let (e, m) = (p.new_id(), p.new_id());
        let state = |t: f64, x: f32| VState { t: s(t), points: vec![VPoint::corner(x, 0.1), VPoint::corner(x + 0.2, 0.1), VPoint::corner(x, 0.4)], interp: Interp::Linear, ..Default::default() };
        let mut e = Effect::new(e, "gaussian_blur");
        e.masks.push(Arc::new(VShape { id: m, states: vec![state(0.6, 0.1), state(2.4, 0.7)], ..Default::default() }));
        e.mask_params.set_keys(schemas::window(), "rotation", vec![Keyframe::new(s(0.4), 0.0), Keyframe::new(s(2.6), 120.0)])?;
        p.clip_mut(p.active_sequence, t)?.fx.push(e);
        Ok(())
    }).unwrap();
    // (its head is not where its own time begins)
    k.ok("trim", json!({"op": "resize", "clip": format!("clip:{t}"), "edge": "head", "delta": "12f"}));
    k.ok("title", json!({"op": "template_save", "clip": format!("clip:{t}"), "name": "判 轮廓", "overwrite": true}));
    let n = id(&k.ok("title", json!({"op": "template_apply", "name": "判 轮廓", "at": 6}))["clip"]);
    let p = k.p();
    let q = p.active().unwrap();
    let (a, b) = (q.clip(t).unwrap(), q.clip(n).unwrap());
    let of = |c: &Clip, x: f64| {
        let l = c.local_time(c.start + s(x));
        (c.fx[0].masks[0].at(l)[0].p[0], c.fx[0].mask_params.float(schemas::window(), "rotation", l))
    };
    for i in 0..50 {
        let x = i as f64 * 0.05;
        let (u, v) = (of(a, x), of(b, x));
        assert!((u.0 - v.0).abs() < 1e-3 && (u.1 - v.1).abs() < 0.1, "{x}: {u:?} {v:?}");
    }
    assert!((of(a, 0.0).1 - of(a, 2.0).1).abs() > 50.0);
}
/// The frame of a node is not that of the output sizing.
#[test]
fn a_node_has_no_sizing() {
    let k = empty("mend6-sizing");
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    let c = k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2s"}, "mode": "append"}));
    let o = k.ok("comp", json!({"op": "create", "clips": [c["video"][0]]}));
    let comp = o["comp"].as_str().unwrap()[5..].to_string();
    let l = k.p().comp(comp.parse().unwrap()).unwrap().nodes[0].id;
    let see = || {
        let path = scratch(&format!("mend6-sizing-{}", pn_model::new_uuid())).join("f.png");
        k.ok("frame_save", json!({"op": "frame", "node": format!("comp:{comp}/{l}"), "at": 1.0, "path": path}));
        pn_media::load_image(&path).unwrap()
    };
    let whole = || {
        let path = scratch(&format!("mend6-sizing-{}", pn_model::new_uuid())).join("f.png");
        k.ok("frame_save", json!({"op": "frame", "at": 1.0, "path": path}));
        pn_media::load_image(&path).unwrap()
    };
    let (was, all) = (see(), whole());
    let t = k.p().active().unwrap().id;
    k.ok("param_set", json!({"target": format!("timeline:{t}"), "values": {"sizing": {"rotation": 25, "zoom": 0.5}}}));
    assert_ne!(all.px, whole().px, "the sizing is there");
    let now = see();
    let d = was.px.iter().zip(&now.px).flat_map(|(a, b)| (0..3).map(move |c| (a[c] - b[c]).abs())).fold(0.0f32, f32::max);
    assert!(d < 3e-3, "{d}");
}
