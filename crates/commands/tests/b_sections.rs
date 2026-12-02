//! clip-inspector-presets: one section of the inspector of a clip is kept under a name and put into others: they have then what was stored, value for value
//! and key for key, and of that section nothing else; what is not of it stays.
mod cutting;
use cutting::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

fn home() -> Home {
    Home::new()
}
#[test]
fn every_section_comes_back_as_it_was_stored() {
    let _h = home();
    let mut seen = vec![];
    for sound in [false, true] {
        let s = if sound { schemas::clip_audio() } else { schemas::clip_video() };
        let mut groups: Vec<&str> = s.defs.iter().map(|d| d.group).collect();
        groups.dedup();
        groups.sort();
        groups.dedup();
        for g in groups {
            let k = kit();
            let (a, b) = if sound { (k.a[0], k.a[2]) } else { (k.v[0], k.v[2]) };
            // every parameter of the section another value than its default, one of them keyed; the last of several is at its default where it is
            // stored, and is there again what it was where it is applied
            let of_group: Vec<&ParamDef> = s.defs.iter().filter(|d| d.group == g && d.ty != ParamType::Str).collect();
            let plain = of_group.last().filter(|_| of_group.len() > 1).map(|d| d.id);
            assert!(g != "transform" || plain.is_some());
            let mut p = Project::clone(&k.app.project());
            let mut keyed = None;
            for (id, n) in [(a, 1.0f32), (b, 2.0)] {
                let c = p.clip_mut(k.s, id).unwrap();
                let set = if sound { &mut c.audio } else { &mut c.video };
                for d in s.defs.iter().filter(|d| id != a || plain != Some(d.id)) {
                    let mid = |x: f32| (d.smin + (d.smax - d.smin) * (0.2 + 0.15 * x * n)).clamp(d.min, d.max);
                    let v = match d.ty {
                        ParamType::Str => continue,
                        ParamType::Bool => [1.0 - d.def[0], 0.0, 0.0, 0.0],
                        ParamType::Choice => [(d.def[0] + 1.0) % d.choices.len().max(1) as f32, 0.0, 0.0, 0.0],
                        _ => [mid(1.0), mid(1.3), mid(1.6), mid(1.9)],
                    };
                    let v: [f32; 4] = std::array::from_fn(|i| if i < d.ty.comps() { v[i] } else { 0.0 });
                    let _ = set.set(s, d.id, v, None);
                    if d.group == g && keyed.is_none_or(|x| x == d.id) && !d.ty.discrete() && id == a {
                        let mut w = v;
                        w[0] = d.def[0];
                        let keys = vec![Keyframe::vec(f(5), v), Keyframe { interp: Interp::Bezier, ease: [0.2, 0.1, 0.6, 0.9], ..Keyframe::vec(f(30), w) }];
                        if set.set_keys(s, d.id, keys).is_ok() {
                            keyed = Some(d.id)
                        }
                    }
                }
            }
            k.app.engine.doc.reset(p);
            let before = k.clip(b);
            let o = k.call("library", json!({"op": "save", "from": c(a), "kind": "section", "section": g, "name": format!("my {g}")}));
            let key = o["key"].as_str().unwrap().to_string();
            k.once("library", json!({"op": "apply", "keys": [key], "clips": [c(b)]}));
            let (x, y) = (k.clip(a), k.clip(b));
            let (from, to, was) = if sound { (&x.audio, &y.audio, &before.audio) } else { (&x.video, &y.video, &before.video) };
            for d in s.defs {
                let same = |u: &ParamSet, w: &ParamSet| u.to_view(s, None).get(d.id).cloned().unwrap_or(Value::Null) == w.to_view(s, None).get(d.id).cloned().unwrap_or(Value::Null);
                if d.group == g {
                    assert!(same(from, to), "{g}.{}: {:?} {:?}", d.id, from.to_view(s, None).get(d.id), to.to_view(s, None).get(d.id));
                } else {
                    assert!(same(to, was), "{g}: {} is not of it and changed", d.id);
                }
            }
            if let Some(id) = keyed {
                assert_eq!(from.keys(id), to.keys(id), "{g}.{id}: key for key");
            }
            // nothing but that section, in one step
            k.undo();
            assert_eq!(k.clip(b), before);
            seen.push(format!("{}{g}", if sound { "sound." } else { "picture." }));
        }
    }
    println!("{seen:?}");
    assert!(["picture.transform", "picture.crop", "picture.composite", "picture.lens", "sound.volume"].iter().all(|x| seen.iter().any(|s| s == x)), "{seen:?}");
}
/// Keyframes count from the first frame that is seen, whatever of the clip was cut away.
#[test]
fn keys_lie_from_the_beginning_of_what_is_seen() {
    let _h = home();
    let k = kit();
    for (at, v) in [("10f", 100), ("30f", 140)] {
        k.call("keyframe", json!({"op": "add", "target": c(k.v[0]), "param": "opacity", "at": at, "value": v - 60}));
    }
    k.call("trim", json!({"op": "resize", "clip": c(k.v[0]), "edge": "head", "delta": "6f"}));
    k.call("trim", json!({"op": "resize", "clip": c(k.v[2]), "edge": "head", "delta": "3f"}));
    let key = k.call("library", json!({"op": "save", "from": c(k.v[0]), "kind": "section", "section": "composite"}))["key"].clone();
    k.once("library", json!({"op": "apply", "keys": [key], "clips": [c(k.v[2])]}));
    let s = schemas::clip_video();
    let (a, b) = (k.clip(k.v[0]), k.clip(k.v[2]));
    for n in 0..40 {
        let (x, y) = (a.video.float(s, "opacity", a.local_time(a.start + f(n))), b.video.float(s, "opacity", b.local_time(b.start + f(n))));
        assert!((x - y).abs() < 1e-3, "frame {n}: {x} {y}");
    }
}
#[test]
fn what_does_not_fit_is_refused() {
    let _h = home();
    let k = kit();
    k.call("param_set", json!({"target": c(k.v[0]), "values": {"zoom": [1.5, 1.5]}}));
    let key = k.call("library", json!({"op": "save", "from": c(k.v[0]), "kind": "section", "section": "transform", "name": "closer"}))["key"].as_str().unwrap().to_string();
    for (a, why) in [
        (json!({"op": "apply", "keys": [key], "clips": [c(k.a[0])]}), "of a picture, and none of the clips is"),
        (json!({"op": "apply", "keys": ["own:999"], "clips": [c(k.v[1])]}), "there is no preset"),
        (json!({"op": "save", "from": c(k.v[0]), "kind": "section", "section": "volume"}), "has no section 'volume'"),
        (json!({"op": "save", "from": c(k.v[0]), "kind": "section"}), "section"),
        (json!({"op": "set", "keys": [key], "values": {"opacity": 50}}), "values do not fit"),
    ] {
        let e = k.no("library", a);
        assert!(e.contains(why), "{e}");
    }
    let fx = k.call("library", json!({"op": "save", "type": "fx:gaussian_blur", "values": {"radius": 9}, "name": "soft"}))["key"].clone();
    assert!(k.no("library", json!({"op": "apply", "keys": [fx], "clips": [c(k.v[1])]})).contains("op=apply is for sections"));
    // of pictures and sound together the pictures take it
    let o = k.once("library", json!({"op": "apply", "keys": [key], "clips": [c(k.v[1]), c(k.a[1])]}));
    assert_eq!(o["applied"], json!([c(k.v[1])]), "{o}");
    assert_eq!(k.clip(k.v[1]).video.get(schemas::clip_video(), schemas::cv::ZOOM, Time::ZERO)[0], 1.5);
    // a preset is listed, named anew, taken away and put back
    let listed = || k.call("library", json!({"op": "list", "kind": "section"}))["own"].as_array().map_or(0, Vec::len);
    assert_eq!(listed(), 1, "{}", k.call("library", json!({"op": "list", "kind": "section"})));
    k.call("library", json!({"op": "remove", "keys": [key]}));
    assert_eq!(listed(), 0);
}
