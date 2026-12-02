//! color-sizing by commands: the five places are parameters of their objects, keyed, told in order; presets go to another place and another frame; blanking has
//! its shape; a still lies where its reference sizing says when it is compared with; another frame and another project keep what was seen.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

fn film(k: &Kit, size: [u32; 2]) -> (Id, Id) {
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": size}));
    let c: Id = k.ok("place", json!({"source": {"kind": "generator", "generator": "gradient", "duration": "2s"}, "mode": "append"}))["video"][0].as_str().unwrap()[5..].parse().unwrap();
    let n = k.ok("grade_node", json!({"op": "add", "clip": format!("clip:{c}")}))["node"].as_u64().unwrap();
    (c, n)
}
fn picture(k: &Kit, at: f64, w: u32, h: u32) -> Vec<[f32; 4]> {
    let q = k.app.engine.active().unwrap();
    k.app.engine.render_frame(&q, Time::from_secs(at), &pn_render::RenderOpts::new(w, h)).unwrap().px
}
fn far(a: &[[f32; 4]], b: &[[f32; 4]]) -> f32 {
    a.iter().zip(b).flat_map(|(a, b)| (0..3).map(move |k| (a[k] - b[k]).abs())).fold(0.0, f32::max)
}
fn steps(k: &Kit) -> usize {
    k.app.engine.doc.position().0
}
#[test]
fn every_place_is_set_keyed_told_and_taken_back() {
    let _home = pn_base::Home::new();
    let k = empty("sizing");
    let (c, n) = film(&k, [640, 360]);
    let q = k.app.project().active().unwrap().id;
    let (clip, node, line) = (format!("clip:{c}"), format!("node:{c}/{n}"), format!("timeline:{q}"));
    let plain = picture(&k, 0.5, 64, 36);
    let before = serde_json::to_string(&*k.app.project()).unwrap();
    for (target, values) in [
        (&clip, json!({"input_position": [40, 0], "input_rotation": 10})),
        (&clip, json!({"position": [0, 30], "zoom": 0.8})),
        (&node, json!({"sizing": {"zoom": 1.3, "flip_h": true, "key_moves": true}})),
        (&line, json!({"sizing": {"rotation": 15, "blanking": [0, 0, 40, 40]}})),
        (&"timeline".to_string(), json!({"pitch": 12})),
    ] {
        let (was, at) = (picture(&k, 0.5, 64, 36), steps(&k));
        k.ok("param_set", json!({"target": target, "values": values}));
        assert_eq!(steps(&k), at + 1, "{target} is one step");
        assert!(far(&picture(&k, 0.5, 64, 36), &was) > 0.02, "{target} {values} is seen");
    }
    // in the order in which they apply
    let o = k.ok("sizing", json!({"op": "get", "clip": clip, "at": "0.5s"}));
    let rows: Vec<(String, String)> = o["order"].as_array().unwrap().iter().map(|r| (r["place"].as_str().unwrap().into(), r["target"].as_str().unwrap().into())).collect();
    assert_eq!(rows.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(), [vec!["input", "edit"], vec!["node"; rows.len() - 3], vec!["output"]].concat());
    assert_eq!((rows[0].1.as_str(), rows.last().unwrap().1.as_str()), (clip.as_str(), line.as_str()));
    let of = |place: &str, t: &str| o["order"].as_array().unwrap().iter().find(|r| r["place"] == place && r["target"] == t).unwrap()["values"].clone();
    assert_eq!(of("input", &clip), json!({"position": [40, 0], "rotation": 10}));
    assert_eq!(of("edit", &clip), json!({"position": [0, 30], "zoom": [0.8, 0.8]}));
    assert_eq!(of("node", &node), json!({"zoom": [1.3, 1.3], "flip_h": true}));
    assert_eq!(of("output", &line), json!({"rotation": 15, "pitch": 12, "blanking": [0, 0, 40, 40]}));
    // keyed: in the time of the clip, and of the timeline
    for (target, param) in [(&clip, "input_position"), (&node, "position"), (&line, "position")] {
        k.ok("keyframe", json!({"op": "add", "target": target, "param": param, "at": "0s", "value": [0, 0]}));
        k.ok("keyframe", json!({"op": "add", "target": target, "param": param, "at": "1s", "value": [100, 0]}));
        let v = k.ok("param_get", json!({"target": format!("{target}.{param}"), "at": "0.5s"}));
        assert!((v["params"][0]["value"][0].as_f64().unwrap() - 50.0).abs() < 1.0, "{target}: {v}");
    }
    assert!(k.ok("sizing", json!({"op": "get", "clip": clip, "at": "0.48s"}))["order"].as_array().unwrap().iter().all(|r| r["place"] == "edit" || (r["values"]["position"][0].as_f64().unwrap_or(48.0) - 48.0).abs() < 2.0));
    // taken back to the byte
    while steps(&k) > 0 && serde_json::to_string(&*k.app.project()).unwrap() != before {
        k.ok("history", json!({"op": "undo"}));
    }
    assert_eq!(serde_json::to_string(&*k.app.project()).unwrap(), before);
    assert!(far(&picture(&k, 0.5, 64, 36), &plain) < 1e-6);
}
#[test]
fn presets_go_to_another_place_and_another_frame() {
    let _home = pn_base::Home::new();
    let a = empty("sizing-presets");
    let (c, n) = film(&a, [640, 360]);
    let node = format!("node:{c}/{n}");
    a.ok("param_set", json!({"target": node, "values": {"position": [64, -18], "zoom": [0.7, 0.8], "rotation": 20, "flip_v": true}}));
    let want = picture(&a, 0.5, 64, 36);
    a.ok("sizing", json!({"op": "save", "target": node, "name": "Aside"}));
    a.ok("sizing", json!({"op": "reset", "target": node}));
    assert!(far(&picture(&a, 0.5, 64, 36), &want) > 0.05);
    // the output of a frame twice as large: the same picture
    let b = empty("sizing-presets-b");
    film(&b, [1280, 720]);
    let at = steps(&b);
    b.ok("sizing", json!({"op": "apply", "place": "output", "name": "Aside"}));
    assert_eq!(steps(&b), at + 1);
    // (the edge of a picture is a pixel's: a share of them may differ there)
    let got = picture(&b, 0.5, 64, 36);
    let off = got.iter().zip(&want).filter(|(a, b)| (0..3).any(|k| (a[k] - b[k]).abs() > 0.02)).count();
    assert!(off * 100 < got.len() * 8, "{off} of {}", got.len());
    let q = b.app.project().active().unwrap().clone();
    assert_eq!(q.sizing.value(schemas::output_sizing(), "position", Time::ZERO)[..2], [128.0, -36.0]);
    // onto clips, inside of their frames and where those lie; what the preset does not have stays
    let clip = format!("clip:{}", q.video[0].clips[0].id);
    b.ok("param_set", json!({"target": clip, "values": {"pitch": 5}}));
    b.ok("sizing", json!({"op": "apply", "targets": ["track:V1 and video"], "name": "Aside"}));
    b.ok("sizing", json!({"op": "apply", "target": clip, "place": "input", "name": "Aside"}));
    let x = b.app.project().active().unwrap().video[0].clips[0].clone();
    let v = |id: &str| x.video.value(schemas::clip_video(), id, Time::ZERO);
    assert_eq!((v("position")[0], v("input_position")[0], v("input_rotation")[0], v("pitch")[0]), (128.0, 128.0, 20.0, 5.0));
    b.ok("sizing", json!({"op": "reset", "target": clip, "place": "input"}));
    let x = b.app.project().active().unwrap().video[0].clips[0].clone();
    assert!(x.video.iter().all(|p| !p.id.starts_with("input_")) && x.video.value(schemas::clip_video(), "position", Time::ZERO)[0] == 128.0);
    // blanking has its shape, in every frame
    for (size, name, aspect) in [([1920u32, 1080u32], "2.39:1", 2.39), ([1920, 1080], "4:3", 4.0 / 3.0), ([1920, 1080], "9:16", 9.0 / 16.0), ([1080, 1920], "1:1", 1.0), ([2048, 858], "1.85:1", 1.85)] {
        b.ok("timeline", json!({"op": "create", "name": name, "rate": "25", "size": size}));
        b.ok("sizing", json!({"op": "apply", "place": "output", "name": name}));
        let q = b.app.project().active().unwrap().clone();
        let v = q.sizing.value(schemas::output_sizing(), "blanking", Time::ZERO);
        let (w, h) = (size[0] as f32 - v[0] - v[1], size[1] as f32 - v[2] - v[3]);
        assert!((w / h / aspect - 1.0).abs() < 2e-3 && v[0] == v[1] && v[2] == v[3] && (v[0] == 0.0 || v[2] == 0.0), "{name} in {size:?}: {v:?}");
    }
    // what cannot be says why, and nothing is done
    let no = |a: &Kit, v: Value, why: &str| {
        let e = a.no("sizing", v.clone());
        assert!(e.contains(why), "{v}: {e}");
    };
    no(&b, json!({"op": "apply", "target": "clip:999", "name": "Aside"}), "clip");
    no(&a, json!({"op": "apply", "target": node, "name": "2.39:1"}), "blanking alone");
    no(&a, json!({"op": "apply", "target": node, "name": "Nothing"}), "there is no sizing preset");
    no(&a, json!({"op": "apply", "target": node, "place": "output", "name": "Aside"}), "output sizing is of timelines");
    no(&a, json!({"op": "save", "target": node, "name": "Empty"}), "nothing is sized");
    no(&a, json!({"op": "save", "target": node, "name": "Mirrored"}), "comes with Pounce");
    no(&a, json!({"op": "preset_remove", "name": "Mirrored"}), "comes with Pounce");
    a.ok("param_set", json!({"target": node, "values": {"zoom": 2}}));
    no(&a, json!({"op": "save", "target": node, "name": "Aside"}), "already");
    a.ok("sizing", json!({"op": "save", "target": node, "name": "Aside", "overwrite": true}));
    a.ok("sizing", json!({"op": "preset_remove", "name": "Aside"}));
    assert!(a.ok("sizing", json!({"op": "presets"}))["presets"].as_array().unwrap().iter().all(|p| p["delivered"] == true));
    let no = |v: Value, why: &str| {
        let e = a.no("param_set", v.clone());
        assert!(e.contains(why), "{v}: {e}");
    };
    no(json!({"target": format!("clip:{c}"), "values": {"sizing": {"zoom": 2}}}), "a clip has two");
    no(json!({"target": node, "values": {"sizing": {"size": 2}}}), "not 'size'");
    a.ok("place", json!({"source": {"kind": "adjustment", "duration": "1s"}, "track": "V2", "mode": "on_top", "at": 0}));
    let adj = a.app.project().active().unwrap().video.iter().flat_map(|t| &t.clips).find(|c| c.kind == ClipKind::Adjustment).unwrap().id;
    no(json!({"target": format!("clip:{adj}"), "values": {"input_zoom": 2}}), "none of its own");
}
#[test]
fn a_still_lies_where_its_reference_sizing_says() {
    let _home = pn_base::Home::new();
    let k = empty("sizing-still");
    let (c, _) = film(&k, [640, 360]);
    let clip = format!("clip:{c}");
    let id = k.ok("still", json!({"op": "grab", "clip": clip, "at": "0.5s"}))["id"].as_u64().unwrap();
    let still = format!("still:{id}");
    let apart = |k: &Kit| k.ok("frame_compare", json!({"a": still, "b": "0.5s", "metrics": ["psnr"]}));
    let same = apart(&k);
    // the same picture moved on both sides is the same again
    let psnr = |v: &Value| v["psnr_db"].as_f64().unwrap_or(99.0);
    assert!(psnr(&same) > 45.0, "{same}");
    k.ok("param_set", json!({"target": still, "values": {"sizing": {"zoom": 0.6, "rotation": 30}}}));
    assert!(psnr(&apart(&k)) < 25.0);
    k.ok("param_set", json!({"target": "timeline", "values": {"zoom": 0.6, "rotation": 30}}));
    let again = apart(&k);
    assert!(psnr(&again) > 34.0, "{again}");
    // it has no time
    let e = k.no("keyframe", json!({"op": "add", "target": still, "param": "zoom", "at": "0.5s", "value": 2}));
    assert!(e.contains("no keyframes"), "{e}");
    let e = k.no("param_set", json!({"target": still, "values": {"blanking": [1, 1, 1, 1]}}));
    assert!(e.contains("blanking"), "{e}");
    // it is there after the project was written and read
    let p: Project = serde_json::from_value(serde_json::to_value(&*k.app.project()).unwrap()).unwrap();
    assert_eq!(p.stills[0].sizing, k.app.project().stills[0].sizing);
}
/// A timeline that is made twice as large, or that another one shows: what was seen is seen.
#[test]
fn another_frame_shows_the_same() {
    let k = empty("sizing-frame");
    let (c, n) = film(&k, [640, 360]);
    k.ok("param_set", json!({"target": format!("clip:{c}"), "values": {"input_position": [60, 20], "input_zoom": 0.8}}));
    k.ok("param_set", json!({"target": format!("node:{c}/{n}"), "values": {"position": [-50, 10]}}));
    k.ok("param_set", json!({"target": "timeline", "values": {"position": [30, 15], "blanking": [0, 0, 36, 18]}}));
    let want = picture(&k, 0.5, 320, 180);
    k.ok("timeline", json!({"op": "settings", "values": {"size": [1280, 720]}}));
    let got = picture(&k, 0.5, 320, 180);
    let off = got.iter().zip(&want).filter(|(a, b)| (0..3).any(|k| (a[k] - b[k]).abs() > 0.01)).count();
    assert!(off * 100 < got.len() * 2, "{off} of {}", got.len());
    // inside of another timeline it looks as it does by itself
    let inner = k.app.project().active().unwrap().id;
    k.ok("timeline", json!({"op": "create", "name": "Outer", "rate": "25", "size": [1280, 720]}));
    k.ok("place", json!({"source": {"kind": "compound", "timeline": format!("timeline:{inner}")}, "mode": "append"}));
    let nested = picture(&k, 0.5, 320, 180);
    let off = nested.iter().zip(&got).filter(|(a, b)| (0..3).any(|k| (a[k] - b[k]).abs() > 0.01)).count();
    assert!(off * 100 < got.len() * 3, "{off} of {}", got.len());
}
