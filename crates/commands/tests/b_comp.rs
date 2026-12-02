//! Compositions through their commands: viewers of nodes (comp-viewers), keyframes of nodes (comp-curves), groups and macros (comp-macro), notes, instances,
//! versions, what is kept (comp-organize), layers and mattes of files (comp-channels), lenses (comp-warp), custom nodes (comp-custom).
mod common;
use common::*;
use pn_base::*;
use pn_media::Image as Img;
use pn_model::*;
use pn_render::RenderOpts;
use serde_json::{Value, json};
use std::path::PathBuf;

#[path = "../../media/tests/common/exr.rs"]
mod exr;

const W: usize = 320;
const H: usize = 180;
/// A still of many colours, as a file.
fn still(dir: &std::path::Path) -> PathBuf {
    let path = dir.join("busy.png");
    let px = (0..W * H)
        .map(|i| {
            let (x, y) = ((i % W) as f32 / W as f32, (i / W) as f32 / H as f32);
            let r = |s: u32| pixel_code::rand([(i % W) as f64, (i / W) as f64, s as f64]) as f32 * 0.2;
            [0.1 + 0.6 * x + r(1), 0.1 + 0.6 * y + r(2), 0.4 + r(3), 1.0]
        })
        .collect();
    let img = Img { w: W as u32, h: H as u32, px, color_space: "srgb".into() };
    std::fs::write(&path, pn_media::encode_image(&img, pn_media::ImageFormat::Png16, 1.0).unwrap()).unwrap();
    path
}
/// A timeline of 320 x 180 with a clip of the still, and a composition of it: (kit, composition, its loader).
fn kit(name: &str) -> (Kit, u64, u64) {
    let k = empty(name);
    let dir = scratch(&format!("{name}-files"));
    let m = k.ok("media_import", json!({"paths": [still(&dir)]}));
    let id = m["media"][0]["id"].as_str().or(m["ids"][0].as_str()).map(str::to_string).unwrap_or_else(|| format!("media:{}", k.p().media.keys().next().unwrap()));
    k.ok("timeline", json!({"op": "create", "name": "T", "size": [W, H], "rate": "24"}));
    k.ok("place", json!({"source": {"media": id, "duration": "4s"}, "mode": "append"}));
    let clip = k.p().active().unwrap().video.iter().flat_map(|t| &t.clips).next().unwrap().id;
    let c = k.ok("comp", json!({"op": "create", "clips": [format!("clip:{clip}")]}));
    let comp: u64 = c["comp"].as_str().unwrap()[5..].parse().unwrap();
    let loader = k.p().comp(comp).unwrap().nodes[0].id;
    (k, comp, loader)
}
fn node(v: &Value) -> u64 {
    v["node"].as_str().unwrap().rsplit('/').next().unwrap().parse().unwrap()
}
fn add(k: &Kit, comp: u64, mut v: Value) -> u64 {
    (v["op"], v["comp"]) = (json!("add"), json!(comp));
    node(&k.ok("comp", v))
}
/// The picture that a command gave.
fn shown(k: &Kit, mut v: Value) -> (Value, Img) {
    let dir = scratch(&format!("b-comp-frames-{}", new_uuid()));
    let path = dir.join(format!("{}.png", new_uuid()));
    (v["op"], v["path"]) = (json!("frame"), json!(path));
    let o = k.ok("frame_save", v);
    (o, pn_media::load_image(&path).unwrap())
}
/// The composition with that node as its output, drawn by itself, of a project without what its clip has around it.
fn offline(k: &Kit, p: &Project, comp: u64, n: u64, t: Time) -> Img {
    let mut q = p.clone();
    let clip = q.active().unwrap().video.iter().flat_map(|t| &t.clips).find(|c| c.comp == comp).unwrap().id;
    std::sync::Arc::make_mut(q.comps.get_mut(&comp).unwrap()).output = n;
    let q = std::sync::Arc::new(q);
    let s = q.active().unwrap().clone();
    let o = RenderOpts { exact: true, quality: pn_render::Quality::High, only: Some(clip), ..RenderOpts::new(W as u32, H as u32) };
    k.app.engine.picture(&pn_render::Plan::build(&q, &s, t, &o)).unwrap().image
}
fn off(a: &Img, b: &Img) -> f32 {
    assert_eq!((a.w, a.h), (b.w, b.h));
    a.px.iter().zip(&b.px).map(|(x, y)| (0..3).map(|c| (x[c] - y[c]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max)
}

// ------------------------------------------------------------------ comp-viewers
#[test]
fn the_frame_of_a_node_is_what_the_node_makes() {
    let (k, c, l) = kit("b-comp-node");
    let b = add(&k, c, json!({"kind": "filter.defocus", "after": l, "values": {"radius": 60}}));
    let g = add(&k, c, json!({"kind": "gain", "after": b, "values": {"exposure": -1}}));
    let m = add(&k, c, json!({"kind": "mask.ellipse"}));
    k.ok("comp", json!({"op": "connect", "comp": c, "from": m, "to": g, "port": "mask"}));
    let s = add(&k, c, json!({"kind": "shape.star"}));
    // the clip is moved, graded, faded and has an effect: none of it is of the node
    let clip = k.p().active().unwrap().video.iter().flat_map(|t| &t.clips).find(|x| x.comp == c).unwrap().id;
    k.ok("param_set", json!({"target": format!("clip:{clip}"), "values": {"position": [40, 10], "opacity": 50, "fade_in": 2.0}}));
    k.ok("fx", json!({"op": "add", "target": format!("clip:{clip}"), "type": "invert"}));
    // nor what lies above it
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "4s"}, "mode": "on_top", "at": 0}));
    let plain = {
        // what it is compared with is drawn of the clip as it was
        let mut q = Project::clone(&k.p());
        let s = q.active().unwrap().id;
        let x = q.clip_mut(s, clip).unwrap();
        x.video = Default::default();
        x.set_fade_in(Time::ZERO);
        x.fx.clear();
        q
    };
    let alone = |n: u64, t: Time| offline(&k, &plain, c, n, t);
    for n in [l, b, g] {
        let (o, got) = shown(&k, json!({"node": format!("comp:{c}/{n}"), "at": 1.0}));
        assert_eq!(o["node"], json!(format!("comp:{c}/{n}")));
        assert!(off(&got, &alone(n, Time::SECOND)) < 2e-3, "node {n}");
    }
    // at another moment another picture, where it moves
    k.ok("keyframe", json!({"op": "add", "target": format!("comp:{c}/{g}"), "param": "exposure", "at": 0.0, "value": 0}));
    k.ok("keyframe", json!({"op": "add", "target": format!("comp:{c}/{g}"), "param": "exposure", "at": 2.0, "value": -4}));
    let (_, a) = shown(&k, json!({"node": format!("comp:{c}/{g}"), "at": 0.0}));
    let (_, b2) = shown(&k, json!({"node": format!("comp:{c}/{g}"), "at": 2.0}));
    assert!(off(&a, &b2) > 0.1);
    // a channel is that channel as grey
    let (_, whole) = shown(&k, json!({"node": format!("comp:{c}/{b}"), "at": 1.0}));
    for (i, ch) in ["red", "green", "blue"].iter().enumerate() {
        let (o, got) = shown(&k, json!({"node": format!("comp:{c}/{b}"), "at": 1.0, "channel": ch}));
        assert_eq!(o["channel"], json!(ch));
        for (x, w) in got.px.iter().zip(&whole.px) {
            assert!((0..3).all(|c| (x[c] - w[i]).abs() < 1e-3), "{ch}: {x:?}, not {w:?}")
        }
    }
    // a mask and a shape are seen as what they cover
    for n in [m, s] {
        let (_, got) = shown(&k, json!({"node": format!("comp:{c}/{n}"), "at": 1.0}));
        let (mid, corner) = (got.px[H / 2 * W + W / 2], got.px[0]);
        assert!(mid[0] > 0.9 && corner[0] < 0.1 && (mid[0] - mid[1]).abs() < 1e-3, "{mid:?} {corner:?}");
    }
    let (_, al) = shown(&k, json!({"node": format!("comp:{c}/{s}"), "at": 1.0, "channel": "alpha"}));
    assert!(al.px[0][0] > 0.99, "a shape that is looked at is a whole picture");
    // a part is the crop of the whole, and no more is made
    let (_, whole) = shown(&k, json!({"node": format!("comp:{c}/{g}"), "at": 1.0}));
    let (o, part) = shown(&k, json!({"node": format!("comp:{c}/{g}"), "at": 1.0, "crop": [0.25, 0.5, 0.5, 0.25]}));
    assert_eq!((part.w, part.h, &o["crop"]), (160, 45, &json!([0.25, 0.5, 0.5, 0.25])));
    for y in 0..45usize {
        for x in 0..160usize {
            let (a, b) = (part.px[y * 160 + x], whole.px[(y + 90) * W + x + 80]);
            assert!((0..3).all(|c| (a[c] - b[c]).abs() < 3e-3), "{x} {y}: {a:?}, not {b:?}")
        }
    }
    // what cannot be shown says why
    assert!(k.no("frame_get", json!({"op": "frame", "node": format!("comp:{c}/9999")})).contains("9999"));
    let e = k.no("frame_get", json!({"op": "frame", "node": format!("comp:{c}/{g}"), "at": 30.0}));
    assert!(e.contains("not shown") || e.contains("end"), "{e}");
    assert!(k.no("frame_get", json!({"op": "frame", "node": format!("comp:{c}/{g}"), "channel": "depth"})).contains("depth"));
}

// ------------------------------------------------------------------ comp-curves
/// Keyframes of a node: what is set, eased, looped, reversed, stretched is the formula at every sample, and the table says the same.
#[test]
fn keyframes_of_nodes_are_their_formula() {
    let (k, c, l) = kit("b-comp-keys");
    let n = add(&k, c, json!({"kind": "gain", "after": l}));
    let t = format!("comp:{c}/{n}");
    let keys = |list: Value| k.ok("param_set", json!({"target": t, "values": {"exposure": {"keys": list}}}));
    let value = |s: f64| {
        let p = k.p();
        let x = p.comp(c).unwrap().find(n).unwrap();
        x.params.value(x.schema().unwrap(), "exposure", Time::from_secs(s))[0] as f64
    };
    let same = |what: &str, f: &dyn Fn(f64) -> f64| {
        for i in 0..=1000 {
            let s = i as f64 * 0.004;
            let (g, w) = (value(s), f(s));
            assert!((g - w).abs() < 2e-4, "{what} at {s}: {g}, not {w}")
        }
    };
    let bezier = |x1: f64, y1: f64, x2: f64, y2: f64, x: f64| {
        let c = |a: f64, b: f64, t: f64| 3.0 * (1.0 - t) * (1.0 - t) * t * a + 3.0 * (1.0 - t) * t * t * b + t * t * t;
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..60 {
            let m = (lo + hi) * 0.5;
            if c(x1, x2, m) < x { lo = m } else { hi = m }
        }
        c(y1, y2, lo)
    };
    keys(json!([{"t": 0.5, "v": -1}, {"t": 1.5, "v": 2, "interp": "bezier", "ease": [0.3, 0.0, 0.6, 1.0]}, {"t": 2.5, "v": 0, "interp": "hold"}, {"t": 3.0, "v": 1}]));
    let shape = |s: f64| {
        if s < 0.5 { -1.0 } else if s < 1.5 { -1.0 + 3.0 * (s - 0.5) } else if s < 2.5 { 2.0 - 2.0 * bezier(0.3, 0.0, 0.6, 1.0, s - 1.5) } else if s < 3.0 { 0.0 } else { 1.0 }
    };
    same("linear, eased, held", &shape);
    // backwards: the same course the other way round in the same time
    k.ok("keyframe", json!({"op": "reverse", "target": t, "param": "exposure"}));
    same("reversed", &|s| {
        let m = 3.5 - s;
        // (every key keeps its value: where a value was held it is that of the key that comes first now)
        if s < 1.0 { 1.0 } else if s >= 3.0 { -1.0 } else { shape(m) }
    });
    k.ok("keyframe", json!({"op": "reverse", "target": t, "param": "exposure"}));
    same("reversed twice", &shape);
    // a part of them
    keys(json!([{"t": 0, "v": 0}, {"t": 1, "v": 4}, {"t": 2, "v": 1}, {"t": 4, "v": 3}]));
    k.ok("keyframe", json!({"op": "reverse", "edits": [{"target": t, "param": "exposure", "at": 1.0}, {"target": t, "param": "exposure", "at": 2.0}]}));
    let part = |s: f64| if s < 1.0 { s } else if s < 2.0 { 1.0 + 3.0 * (s - 1.0) } else { 4.0 - 0.5 * (s - 2.0) };
    same("a part reversed", &part);
    // stretched about its beginning: twice as far apart
    keys(json!([{"t": 0.5, "v": 0}, {"t": 1.0, "v": 2}, {"t": 1.5, "v": -1}]));
    let e: Vec<Value> = [0.5, 1.0, 1.5].iter().map(|s| json!({"target": t, "param": "exposure", "at": s})).collect();
    k.ok("keyframe", json!({"op": "scale", "edits": e, "factor": 2}));
    let wide = |s: f64| if s < 0.5 { 0.0 } else if s < 1.5 { 2.0 * (s - 0.5) } else if s < 2.5 { 2.0 - 3.0 * (s - 1.5) } else { -1.0 };
    same("stretched", &wide);
    // loops
    keys(json!([{"t": 1, "v": 0}, {"t": 2, "v": 3}]));
    for (mode, f) in [
        ("loop", (|s: f64| 3.0 * (s - 1.0).rem_euclid(1.0)) as fn(f64) -> f64),
        ("ping_pong", |s| { let x = (s - 1.0).rem_euclid(2.0); 3.0 * if x <= 1.0 { x } else { 2.0 - x } }),
        ("relative", |s| 3.0 * (s - 1.0)),
    ] {
        k.ok("keyframe", json!({"op": "loop", "target": t, "param": "exposure", "mode": mode}));
        for i in 0..1000 {
            let s = i as f64 * 0.004 + 0.0013;
            let (g, w) = (value(s), f(s));
            // (where a loop begins anew it jumps)
            let jump = mode == "loop" && ((s - 1.0).rem_euclid(1.0) < 1e-3 || (s - 1.0).rem_euclid(1.0) > 1.0 - 1e-3);
            assert!(jump || (g - w).abs() < 2e-3, "{mode} at {s}: {g}, not {w}")
        }
    }
    // the table: every moment, every parameter, what it is there
    k.ok("keyframe", json!({"op": "loop", "target": t, "param": "exposure", "mode": "stay"}));
    k.ok("keyframe", json!({"op": "add", "target": t, "param": "saturation", "at": 1.5, "value": 0.25}));
    let o = k.ok("keyframe", json!({"op": "sheet", "target": t}));
    let cols: Vec<&str> = o["columns"].as_array().unwrap().iter().map(|c| c["param"].as_str().unwrap()).collect();
    assert_eq!(cols, ["exposure", "saturation"]);
    let rows = o["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    let cell = |r: usize, c: usize| (rows[r]["cells"][c]["v"].as_f64().unwrap(), rows[r]["cells"][c]["key"].as_bool().unwrap());
    assert_eq!([cell(0, 0), cell(1, 0), cell(2, 0)], [(0.0, true), (1.5, false), (3.0, true)]);
    assert_eq!([cell(0, 1), cell(1, 1), cell(2, 1)], [(0.25, false), (0.25, true), (0.25, false)]);
    let o = k.ok("keyframe", json!({"op": "sheet", "target": format!("comp:{c}"), "from": 1.2, "to": 1.8}));
    assert_eq!(o["rows"].as_array().unwrap().len(), 1);
    // of a clip that begins later: its rows are moments of the timeline, its values those there
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "4s"}, "mode": "append"}));
    let two = k.p().active().unwrap().video[0].clips.last().unwrap().id;
    for (at, v) in [(5.0, 20), (7.0, 80)] {
        k.ok("keyframe", json!({"op": "add", "target": format!("clip:{two}"), "param": "opacity", "at": at, "value": v}));
    }
    let o = k.ok("keyframe", json!({"op": "sheet", "targets": [t, format!("clip:{two}")], "from": 4.5}));
    let rows: Vec<(f64, f64)> = o["rows"].as_array().unwrap().iter().map(|r| (r["at"]["s"].as_f64().unwrap(), r["cells"].as_array().unwrap().last().unwrap()["v"].as_f64().unwrap())).collect();
    assert_eq!(rows, [(5.0, 20.0), (7.0, 80.0)]);
    assert!(k.no("keyframe", json!({"op": "reverse", "target": t, "param": "contrast"})).contains("no keyframes"));
    assert!(k.no("keyframe", json!({"op": "reverse", "target": t, "param": "nix"})).contains("nix"));
    // one step, and back
    let before = k.p().comp(c).unwrap().clone();
    k.ok("keyframe", json!({"op": "reverse", "target": t, "param": "exposure"}));
    assert_ne!(*k.p().comp(c).unwrap(), before);
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(*k.p().comp(c).unwrap(), before);
}

// ------------------------------------------------------------------ comp-macro
/// An instance of a macro is the group it was saved of: in the same composition, in another project, with its pages, sliders and names; other values change
/// that instance alone.
#[test]
fn a_macro_is_its_group() {
    let (k, c, l) = kit("b-comp-macro");
    let b = add(&k, c, json!({"kind": "filter.defocus", "after": l, "values": {"radius": 30}}));
    let g = add(&k, c, json!({"kind": "gain", "after": b, "values": {"exposure": -0.5}}));
    let grp = node(&k.ok("comp", json!({"op": "group", "comp": c, "nodes": [b, g], "name": "Soft"})));
    let r = k.ok("comp", json!({"op": "publish", "comp": c, "node": b, "param": "radius", "name": "Softness"}))["id"].as_str().unwrap().to_string();
    let e = k.ok("comp", json!({"op": "publish", "comp": c, "node": g, "param": "exposure", "name": "Light"}))["id"].as_str().unwrap().to_string();
    // the editor: names, pages, sliders, order
    k.ok("comp", json!({"op": "publish_set", "comp": c, "group": grp, "id": r, "name": "Blur", "page": "Lens", "range": [0, 80]}));
    k.ok("comp", json!({"op": "publish_set", "comp": c, "group": grp, "id": e, "place": 0, "page": "Light"}));
    let schema = |k: &Kit, c: u64, n: u64| k.p().comp(c).unwrap().find(n).unwrap().schema().unwrap();
    let s = schema(&k, c, grp);
    assert_eq!(s.defs.iter().map(|d| (d.en, d.group, d.smin, d.smax)).collect::<Vec<_>>(), [("Light", "Light", -4.0, 4.0), ("Blur", "Lens", 0.0, 80.0)]);
    for (bad, w) in [
        (json!({"range": [5, 1]}), "smaller"),
        (json!({"range": [0, 1e9]}), "more than"),
        (json!({"place": 7}), "places"),
        (json!({"name": " "}), "name"),
    ] {
        let mut a = json!({"op": "publish_set", "comp": c, "group": grp, "id": r});
        bad.as_object().unwrap().iter().for_each(|(k, v)| a[k.as_str()] = v.clone());
        let e = k.no("comp", a);
        assert!(e.contains(w), "{bad}: {e}");
    }
    k.ok("param_set", json!({"target": format!("comp:{c}/{grp}"), "values": {r.as_str(): 45}}));
    let (_, want) = shown(&k, json!({"at": 1.0}));
    let saved = k.ok("comp", json!({"op": "macro_save", "comp": c, "node": grp, "name": "b-comp Soft", "overwrite": true}));
    // an instance beside it, in its place
    let inst = node(&k.ok("comp", json!({"op": "macro_add", "comp": c, "name": "b-comp Soft"})));
    assert_eq!(schema(&k, c, inst).defs.iter().map(|d| (d.id, d.en, d.group, d.smin, d.smax)).collect::<Vec<_>>(), schema(&k, c, grp).defs.iter().map(|d| (d.id, d.en, d.group, d.smin, d.smax)).collect::<Vec<_>>());
    k.ok("comp", json!({"op": "connect", "comp": c, "from": l, "to": inst}));
    k.ok("comp", json!({"op": "connect", "comp": c, "from": inst, "to": 0}));
    let (_, got) = shown(&k, json!({"at": 1.0}));
    assert_eq!(off(&got, &want), 0.0, "the instance is the group");
    // another value of the instance is none of the group
    k.ok("param_set", json!({"target": format!("comp:{c}/{inst}"), "values": {r.as_str(): 0}}));
    let (_, other) = shown(&k, json!({"at": 1.0}));
    assert!(off(&other, &want) > 0.02);
    k.ok("comp", json!({"op": "connect", "comp": c, "from": grp, "to": 0}));
    let (_, again) = shown(&k, json!({"at": 1.0}));
    assert_eq!(off(&again, &want), 0.0);
    // in another project
    let (k2, c2, l2) = kit("b-comp-macro2");
    let inst = node(&k2.ok("comp", json!({"op": "macro_add", "comp": c2, "path": saved["path"]})));
    k2.ok("comp", json!({"op": "connect", "comp": c2, "from": l2, "to": inst}));
    k2.ok("comp", json!({"op": "connect", "comp": c2, "from": inst, "to": 0}));
    let (_, got) = shown(&k2, json!({"at": 1.0}));
    assert!(off(&got, &want) < 1e-4);
    assert!(k.ok("comp", json!({"op": "macro_list"}))["macros"].as_array().unwrap().iter().any(|m| m["name"] == "b-comp Soft" && m["parameters"] == json!(["Light", "Blur"])));
    let _ = std::fs::remove_file(saved["path"].as_str().unwrap());
}

// ------------------------------------------------------------------ comp-organize
#[test]
fn notes_instances_versions_by_command() {
    let (k, c, l) = kit("b-comp-organize");
    let g = add(&k, c, json!({"kind": "gain", "after": l}));
    let get = |k: &Kit| k.ok("comp", json!({"op": "get", "comp": c}));
    // notes, underlays, bookmarks
    let m = k.ok("comp", json!({"op": "annotate", "comp": c, "note": "note", "text": "key first", "rect": [10, 20, 200, 80]}))["mark"].as_u64().unwrap();
    k.ok("comp", json!({"op": "annotate", "comp": c, "note": "underlay", "text": "sky", "rect": [0, 0, 400, 300], "color": "blue"}));
    k.ok("comp", json!({"op": "annotate", "comp": c, "note": "bookmark", "text": "start", "rect": [0, 0, 800, 600]}));
    k.ok("comp", json!({"op": "annotate", "comp": c, "mark": m, "text": "key done"}));
    let o = get(&k);
    assert_eq!(o["marks"].as_array().unwrap().iter().map(|m| (m["note"].as_str().unwrap(), m["text"].as_str().unwrap())).collect::<Vec<_>>(), [("note", "key done"), ("underlay", "sky"), ("bookmark", "start")]);
    assert_eq!(o["marks"][0]["rect"], json!([10.0, 20.0, 200.0, 80.0]));
    k.ok("comp", json!({"op": "annotate", "comp": c, "mark": m, "remove": true}));
    assert_eq!(get(&k)["marks"].as_array().unwrap().len(), 2);
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(get(&k)["marks"].as_array().unwrap().len(), 3);
    for (a, w) in [(json!({"mark": 99999}), "99999"), (json!({"text": "x"}), "note is required"), (json!({"note": "note", "rect": [0, 0, 0, 0]}), "place"), (json!({"mark": m, "group": 99999}), "group")] {
        let mut a = a;
        (a["op"], a["comp"]) = (json!("annotate"), json!(c));
        let e = k.no("comp", a);
        assert!(e.contains(w), "{e}");
    }
    // instances
    let i = node(&k.ok("comp", json!({"op": "instance", "comp": c, "node": g})));
    k.ok("param_set", json!({"target": format!("comp:{c}/{i}"), "values": {"exposure": 1.5}}));
    let of = |n: u64| k.p().comp(c).unwrap().find(n).unwrap().params.float(comp_kinds::kind("gain").unwrap().schema, "exposure", Time::ZERO);
    assert_eq!((of(g), of(i)), (1.5, 1.5));
    assert_eq!(get(&k)["nodes"].as_array().unwrap().iter().find(|n| n["node"] == json!(format!("comp:{c}/{i}"))).unwrap()["instance_of"], json!(format!("comp:{c}/{g}")));
    k.ok("comp", json!({"op": "independent", "comp": c, "nodes": [i]}));
    k.ok("param_set", json!({"target": format!("comp:{c}/{i}"), "values": {"exposure": -1}}));
    assert_eq!((of(g), of(i)), (1.5, -1.0));
    // versions
    assert_eq!(k.ok("comp", json!({"op": "version_add", "comp": c, "node": g, "name": "dark"}))["version"], json!(2));
    k.ok("param_set", json!({"target": format!("comp:{c}/{g}"), "values": {"exposure": -3}}));
    k.ok("comp", json!({"op": "version_choose", "comp": c, "node": g, "number": 1}));
    assert_eq!(of(g), 1.5);
    k.ok("comp", json!({"op": "version_choose", "comp": c, "node": g, "number": 2}));
    assert_eq!(of(g), -3.0);
    assert!(k.no("comp", json!({"op": "version_choose", "comp": c, "node": g, "number": 5})).contains("5"));
    assert_eq!(k.ok("comp", json!({"op": "version_remove", "comp": c, "node": g, "number": 2}))["versions"], json!(1));
    assert_eq!(of(g), 1.5);
    // a router: a wire goes through it, and nothing else
    let (_, before) = shown(&k, json!({"at": 1.0}));
    let r = add(&k, c, json!({"kind": "router", "to": g, "port": 0}));
    assert_eq!(k.p().comp(c).unwrap().find(g).unwrap().input(0), r);
    let (_, after) = shown(&k, json!({"at": 1.0}));
    assert_eq!(off(&before, &after), 0.0);
    // kept on disk: by command, told
    k.ok("comp", json!({"op": "cache", "comp": c, "nodes": [g], "on": true}));
    assert_eq!(k.ok("comp", json!({"op": "cache", "comp": c}))["nodes"], json!([format!("comp:{c}/{g}")]));
    let mk = add(&k, c, json!({"kind": "mask.rect"}));
    assert!(k.no("comp", json!({"op": "cache", "comp": c, "node": mk, "on": true})).contains("mask"));
}

// ------------------------------------------------------------------ comp-custom
#[test]
fn custom_nodes_are_checked_kept_and_used() {
    let (k, c, l) = kit("b-comp-custom");
    let o = k.ok("comp", json!({"op": "check", "code": "param gain = 2 in 0..4 \"Gain\";\nout = a * gain + near(a, 4, 0) * 0;"}));
    assert_eq!((o["sound"].as_bool(), o["values"][0]["id"].as_str(), o["reach"].as_f64(), o["readings"].as_u64()), (Some(true), Some("gain"), Some(4.0), Some(1)));
    let o = k.ok("comp", json!({"op": "check", "code": "out = a\n  * zz;"}));
    assert_eq!((o["sound"].as_bool(), o["problem"]["kind"].as_str(), o["problem"]["line"].as_u64(), o["problem"]["column"].as_u64()), (Some(false), Some("name"), Some(2), Some(5)));
    assert!(k.ok("comp", json!({"op": "check"}))["functions_of_each_number"].as_array().unwrap().len() > 20);
    // into a composition, with a value of its own
    let code = "node \"Boost\"; param gain = 2 in 0..4 \"Gain\"; out = vec4(a.rgb * gain, a.a);";
    let n = add(&k, c, json!({"kind": "custom", "after": l, "values": {"code": code, "gain": 0.5}}));
    assert_eq!(k.p().comp(c).unwrap().find(n).unwrap().label, "Boost");
    let (_, a) = shown(&k, json!({"at": 1.0}));
    let g = add(&k, c, json!({"kind": "gain", "after": l, "values": {"gain": [0.5, 0.5, 0.5, 1]}}));
    let (_, b) = shown(&k, json!({"node": format!("comp:{c}/{g}"), "at": 1.0}));
    assert!(off(&a, &b) < 2e-3, "{}", off(&a, &b));
    // its value is a parameter like others: set, keyed, linked
    k.ok("param_set", json!({"target": format!("comp:{c}/{n}"), "values": {"gain": 1.25}}));
    k.ok("keyframe", json!({"op": "add", "target": format!("comp:{c}/{n}"), "param": "gain", "at": 1.0, "value": 1}));
    assert!(k.no("param_set", json!({"target": format!("comp:{c}/{n}"), "values": {"nix": 1}})).contains("nix"));
    let e = k.no("param_set", json!({"target": format!("comp:{c}/{n}"), "values": {"code": "out = a *;"}}));
    assert!(e.contains("syntax error at line 1, column 10"), "{e}");
    let e = k.no("comp", json!({"op": "add", "comp": c, "kind": "custom", "values": {"code": "a * nix"}}));
    assert!(e.contains("name error"), "{e}");
    // the library
    let name = "b-comp Boost";
    let f = k.ok("comp", json!({"op": "script_save", "comp": c, "node": n, "name": name, "overwrite": true}));
    assert!(k.ok("comp", json!({"op": "script_list"}))["scripts"].as_array().unwrap().iter().any(|s| s["script"] == name && s["values"] == json!(["gain"]) && s["name"] == "Boost"));
    let m = add(&k, c, json!({"kind": "custom", "script": name, "after": l}));
    assert_eq!(k.p().comp(c).unwrap().find(m).unwrap().params.text("code"), code);
    assert!(k.no("comp", json!({"op": "add", "comp": c, "kind": "gain", "script": name})).contains("custom"));
    // a file that somebody else wrote is read like one of one's own: what is not of the language is refused, where it is wrong
    let bad = PathBuf::from(f["path"].as_str().unwrap()).with_file_name("b-comp evil.pouncenode");
    std::fs::write(&bad, "#include <metal_stdlib>\nkernel void x() {}").unwrap();
    let e = k.no("comp", json!({"op": "add", "comp": c, "kind": "custom", "script": "b-comp evil"}));
    assert!(e.contains("syntax error at line 1"), "{e}");
    // names of the library, no files of elsewhere
    assert!(k.no("comp", json!({"op": "add", "comp": c, "kind": "custom", "script": bad})).contains("library"));
    let _ = std::fs::remove_file(&bad);
    let _ = std::fs::remove_file(f["path"].as_str().unwrap());
}

// ------------------------------------------------------------------ comp-warp
/// A lens is found by lines that are straight: bent by known numbers, they give them back.
#[test]
fn a_lens_is_calibrated_by_straight_lines() {
    let (k, c, l) = kit("b-comp-lens");
    let n = add(&k, c, json!({"kind": "warp.lens", "after": l}));
    let one = 0.5 * (W as f64).hypot(H as f64);
    for (k1, k2) in [(0.12, 0.0), (-0.18, 0.04), (0.05, -0.02)] {
        // straight lines as the lens shows them
        let seen = |x: f64, y: f64| {
            let p = [(x - 0.5) * W as f64 / one, (y - 0.5) * H as f64 / one];
            let r = p[0] * p[0] + p[1] * p[1];
            let m = 1.0 + r * (k1 + r * k2);
            [0.5 + p[0] * m * one / W as f64, 0.5 + p[1] * m * one / H as f64]
        };
        let mut lines = vec![];
        for i in 0..5 {
            let y = 0.08 + 0.2 * i as f64;
            lines.push((0..9).map(|j| seen(0.05 + 0.11 * j as f64, y)).collect::<Vec<_>>());
            let x = 0.06 + 0.2 * i as f64;
            lines.push((0..9).map(|j| seen(x, 0.05 + 0.11 * j as f64)).collect::<Vec<_>>());
        }
        lines.push((0..9).map(|j| seen(0.1 + 0.09 * j as f64, 0.2 + 0.07 * j as f64)).collect::<Vec<_>>());
        let o = k.ok("comp", json!({"op": "calibrate", "comp": c, "node": n, "lines": lines}));
        let (a, b) = (o["k1"].as_f64().unwrap(), o["k2"].as_f64().unwrap());
        assert!((a - k1).abs() < 2e-3 && (b - k2).abs() < 4e-3, "{a} {b}, not {k1} {k2}");
        assert!(o["off_px"].as_f64().unwrap() < 0.01, "{o}");
        let x = k.p().comp(c).unwrap().find(n).unwrap().clone();
        assert!((x.params.float(x.schema().unwrap(), "k1", Time::ZERO) as f64 - k1).abs() < 2e-3);
        assert!((x.params.float(x.schema().unwrap(), "k2", Time::ZERO) as f64 - k2).abs() < 4e-3);
    }
    for (lines, w) in [(json!([]), "lines"), (json!([[[0.1, 0.1], [0.2, 0.2]]]), "three points"), (json!([[[0.2, 0.5], [0.5, 0.5], [0.8, 0.5]]]), "nothing about the lens")] {
        let e = k.no("comp", json!({"op": "calibrate", "comp": c, "node": n, "lines": lines}));
        assert!(e.contains(w), "{e}");
    }
    assert!(k.no("comp", json!({"op": "calibrate", "comp": c, "node": l, "lines": [[[0, 0], [1, 0], [1, 1]]]})).contains("lens"));
}
/// The grid begins where the picture is, and as many points as it has.
#[test]
fn a_new_grid_changes_nothing() {
    let (k, c, l) = kit("b-comp-grid");
    let (_, before) = shown(&k, json!({"at": 1.0}));
    let n = add(&k, c, json!({"kind": "warp.grid", "after": l, "values": {"columns": 4, "rows": 2}}));
    let x = k.p().comp(c).unwrap().find(n).unwrap().clone();
    assert_eq!(x.shapes[0].states[0].points.len(), 15);
    let (_, after) = shown(&k, json!({"at": 1.0}));
    assert_eq!(off(&before, &after), 0.0);
    // one point is dragged: the picture moves there
    let mut pts: Vec<Value> = x.shapes[0].states[0].points.iter().map(|p| json!(p.p)).collect();
    pts[7] = json!([0.55, 0.6]);
    k.ok("comp", json!({"op": "shape_set", "comp": c, "node": n, "shape": x.shapes[0].id.to_string(), "points": pts}));
    let (_, moved) = shown(&k, json!({"at": 1.0}));
    assert!(off(&before, &moved) > 0.05);
}

// ------------------------------------------------------------------ comp-channels
const CRYPTO: [(&str, u32); 3] = [("ball", 0x3f1a_2b3c), ("floor", 0x40aa_bb01), ("sky wall", 0x3e77_0011)];
/// A picture of passes: beauty, what it is made of, depth, normals, and which thing is where.
fn passes(dir: &std::path::Path) -> PathBuf {
    let path = dir.join("passes.exr");
    let mut ch = vec![];
    for c in ["B", "G", "R", "A"] {
        ch.push(exr::ch(c, 2));
    }
    for p in ["diffuse", "emission", "specular"] {
        for c in ["B", "G", "R"] {
            ch.push(exr::ch(&format!("{p}.{c}"), 2))
        }
    }
    for c in ["X", "Y", "Z"] {
        ch.push(exr::ch(&format!("N.{c}"), 2))
    }
    for i in 0..2 {
        for c in ["B", "G", "R", "A"] {
            ch.push(exr::ch(&format!("CryptoObject{i:02}.{c}"), 2))
        }
    }
    ch.push(exr::ch("depth.Z", 2));
    ch.sort_by(|a, b| a.name.cmp(&b.name));
    let part = |p: &str, c: usize, x: i32, y: i32| -> f32 {
        let r = pixel_code::rand([x as f64, y as f64, (c + p.len() * 7) as f64]) as f32;
        match p {
            "diffuse" => 0.1 + 0.3 * r,
            "specular" => 0.2 * r,
            _ => 0.05 + 0.15 * r,
        }
    };
    let value = move |name: &str, x: i32, y: i32| -> f32 {
        let (l, c) = name.rsplit_once('.').unwrap_or(("", name));
        let k = ["R", "G", "B"].iter().position(|n| *n == c).unwrap_or(3);
        match l {
            "" if c == "A" => 1.0,
            "" => part("diffuse", k, x, y) + part("specular", k, x, y) + part("emission", k, x, y),
            "N" => match c { "X" => -0.75, "Y" => 0.25, _ => 0.5 + x as f32 / W as f32 },
            "depth" => x as f32 * 0.5 - 20.0,
            "CryptoObject00" | "CryptoObject01" => {
                // the ball in the middle with a soft rim, the floor below, the wall above
                let d = ((x as f32 - 160.0).hypot(y as f32 - 90.0) - 40.0) / 4.0;
                let ball = (0.5 - d).clamp(0.0, 1.0);
                let behind = if y >= 90 { 1 } else { 2 };
                let ids: Vec<(u32, f32)> = [(CRYPTO[0].1, ball), (CRYPTO[behind].1, 1.0 - ball)].into_iter().filter(|v| v.1 > 0.0).collect();
                let mut ids = ids;
                ids.sort_by(|a, b| b.1.total_cmp(&a.1));
                let i = if l.ends_with('0') { 0 } else { 2 };
                let at = |n: usize| ids.get(n).copied().unwrap_or((0, 0.0));
                match c { "R" => f32::from_bits(at(i).0), "G" => at(i).1, "B" => f32::from_bits(at(i + 1).0), _ => at(i + 1).1 }
            }
            p => part(p, k, x, y),
        }
    };
    let manifest = json!(CRYPTO.iter().map(|(n, id)| (n.to_string(), json!(format!("{id:08x}")))).collect::<serde_json::Map<_, _>>()).to_string();
    let mut p = exr::Part::new(W as i32, H as i32, 3, ch, value);
    p.attrs = vec![
        ("cryptomatte/1a2b3c4/name", "string", b"CryptoObject".to_vec()),
        ("cryptomatte/1a2b3c4/hash", "string", b"MurmurHash3_32".to_vec()),
        ("cryptomatte/1a2b3c4/conversion", "string", b"uint32_to_float32".to_vec()),
        ("cryptomatte/1a2b3c4/manifest", "string", manifest.into_bytes()),
    ];
    std::fs::write(&path, exr::file(&[p], false, &zlib)).unwrap();
    path
}
/// Stored, not packed: a zlib stream of blocks.
fn zlib(d: &[u8]) -> Vec<u8> {
    let mut o = vec![0x78, 0x01];
    let mut it = d.chunks(65535).peekable();
    while let Some(c) = it.next() {
        o.push(it.peek().is_none() as u8);
        o.extend((c.len() as u16).to_le_bytes());
        o.extend((!(c.len() as u16)).to_le_bytes());
        o.extend(c);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for x in d {
        a = (a + *x as u32) % 65521;
        b = (b + a) % 65521
    }
    o.extend((b << 16 | a).to_be_bytes());
    o
}
fn exr_kit(name: &str) -> (Kit, u64, String) {
    let k = empty(name);
    let dir = scratch(&format!("{name}-files"));
    k.ok("media_import", json!({"paths": [passes(&dir)]}));
    let id = format!("media:{}", k.p().media.keys().next().unwrap());
    k.ok("timeline", json!({"op": "create", "name": "T", "size": [W, H], "rate": "24"}));
    k.ok("place", json!({"source": {"media": id, "duration": "2s"}, "mode": "append"}));
    let clip = k.p().active().unwrap().video.iter().flat_map(|t| &t.clips).next().unwrap().id;
    let c = k.ok("comp", json!({"op": "create", "clips": [format!("clip:{clip}")]}));
    let comp: u64 = c["comp"].as_str().unwrap()[5..].parse().unwrap();
    (k, comp, id)
}
#[test]
fn passes_rebuild_the_beauty() {
    let (k, c, media) = exr_kit("b-comp-passes");
    let o = k.ok("comp", json!({"op": "passes", "comp": c, "media": media}));
    let of = |n: &str| o["nodes"].as_array().unwrap().iter().find(|x| x["layer"] == n).map(node).unwrap_or_else(|| panic!("{n}: {o}"));
    let beauty = k.p().comp(c).unwrap().nodes[0].id;
    let (_, want) = shown(&k, json!({"node": format!("comp:{c}/{beauty}"), "at": 0.5}));
    // what the beauty is made of, added
    let a = add(&k, c, json!({"kind": "merge", "values": {"operator": "plus"}}));
    let b = add(&k, c, json!({"kind": "merge", "values": {"operator": "plus"}}));
    for (from, to, port) in [(of("diffuse"), a, "bg"), (of("specular"), a, "fg"), (a, b, "bg"), (of("emission"), b, "fg")] {
        k.ok("comp", json!({"op": "connect", "comp": c, "from": from, "to": to, "port": port}));
    }
    let (_, got) = shown(&k, json!({"node": format!("comp:{c}/{b}"), "at": 0.5}));
    assert!(off(&got, &want) < 3e-3, "{}", off(&got, &want));
    let (_, less) = shown(&k, json!({"node": format!("comp:{c}/{a}"), "at": 0.5}));
    assert!(off(&less, &want) > 0.02, "every pass counts");
    // numbers stay numbers: a depth of 20 is 20, a normal of -0.75 is -0.75, whatever colours are
    let (z, n) = (of("depth"), of("N"));
    for (id, what) in [(z, "depth"), (n, "N")] {
        let x = k.p().comp(c).unwrap().find(id).unwrap().clone();
        assert!(x.params.float(x.schema().unwrap(), "data", Time::ZERO) > 0.5, "{what} is read as numbers");
    }
    let m = add(&k, c, json!({"kind": "channel.depth", "values": {"near": 20, "far": 100}}));
    k.ok("comp", json!({"op": "connect", "comp": c, "from": z, "to": m, "port": 0}));
    // (looked at as the alpha of white)
    let white = add(&k, c, json!({"kind": "color", "values": {"color": "#ffffff"}}));
    let cut = add(&k, c, json!({"kind": "alpha.set", "after": white}));
    k.ok("comp", json!({"op": "connect", "comp": c, "from": m, "to": cut, "port": "matte"}));
    let (_, got) = shown(&k, json!({"node": format!("comp:{c}/{cut}"), "at": 0.5, "channel": "alpha"}));
    for x in (0..W).step_by(7) {
        let (g, want) = (got.px[90 * W + x][0], ((x as f32 * 0.5 - 20.0 - 20.0) / 80.0).clamp(0.0, 1.0));
        assert!((g - want).abs() < 0.003, "{x}: {g}, not {want}");
    }
    // normals by a program that looks at them
    let t = add(&k, c, json!({"kind": "custom", "values": {"code": "vec4(0, 0, 0, a.r == -0.75 && a.g == 0.25 && abs(a.b - 0.5 - x) < 0.01 ? 1 : 0)"}}));
    k.ok("comp", json!({"op": "connect", "comp": c, "from": n, "to": t, "port": "a"}));
    let (_, got) = shown(&k, json!({"node": format!("comp:{c}/{t}"), "at": 0.5, "channel": "alpha"}));
    assert!(got.px.iter().all(|p| p[0] > 0.99), "{:?}", got.px[100]);
    // asked for again nothing is there twice
    let media = k.p().media.len();
    k.ok("comp", json!({"op": "passes", "comp": c, "media": format!("media:{}", k.p().media.keys().next().unwrap())}));
    assert_eq!(k.p().media.len(), media);
}
#[test]
fn things_are_picked_by_their_names() {
    let (k, c, media) = exr_kit("b-comp-crypto");
    let n = add(&k, c, json!({"kind": "channel.crypto"}));
    assert!(k.no("comp", json!({"op": "crypto", "comp": c, "node": n})).contains("media"));
    k.ok("comp", json!({"op": "set", "comp": c, "node": n, "values": {"media": media}}));
    let o = k.ok("comp", json!({"op": "crypto", "comp": c, "node": n}));
    assert_eq!(o["layers"][0]["layer"], json!("CryptoObject"));
    let mut names: Vec<&str> = o["layers"][0]["names"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    names.sort();
    assert_eq!(names, ["ball", "floor", "sky wall"]);
    // by a place in the picture
    let o = k.ok("comp", json!({"op": "pick", "comp": c, "node": n, "at_xy": [0.5, 0.5]}));
    assert_eq!(o["picked"], json!(["ball"]));
    // at its rim what covers more: a quarter is the ball, the rest the floor
    let o = k.ok("comp", json!({"op": "pick", "comp": c, "node": n, "at_xy": [160.5 / W as f64, 131.5 / H as f64]}));
    assert_eq!(o["picked"], json!(["ball", "floor"]));
    k.ok("comp", json!({"op": "pick", "comp": c, "node": n, "names": ["floor"], "add": false}));
    // the matte as the alpha of white
    let white = add(&k, c, json!({"kind": "color", "values": {"color": "#ffffff"}}));
    let cut = add(&k, c, json!({"kind": "alpha.set", "after": white}));
    k.ok("comp", json!({"op": "connect", "comp": c, "from": n, "to": cut, "port": 1}));
    let see = || shown(&k, json!({"node": format!("comp:{c}/{cut}"), "at": 0.5, "channel": "alpha"})).1;
    let a = see();
    for y in (0..H).step_by(5) {
        for x in (0..W).step_by(3) {
            let d = ((x as f32 - 160.0).hypot(y as f32 - 90.0) - 40.0) / 4.0;
            let want = (0.5 - d).clamp(0.0, 1.0);
            let g = a.px[y * W + x][0];
            assert!((g - want).abs() < 0.03, "{x} {y}: {g}, not {want}");
        }
    }
    // more, by name; out again; what is not there
    let o = k.ok("comp", json!({"op": "pick", "comp": c, "node": n, "names": ["floor"]}));
    assert_eq!(o["picked"], json!(["ball", "floor"]));
    let b = see();
    assert!(b.px[170 * W + 10][0] > 0.99 && b.px[10 * W + 10][0] < 0.01 && b.px[90 * W + 160][0] > 0.99);
    let o = k.ok("comp", json!({"op": "pick", "comp": c, "node": n, "names": ["ball"], "add": false}));
    assert_eq!(o["picked"], json!(["floor"]));
    assert!(see().px[85 * W + 160][0] < 0.01);
    let e = k.no("comp", json!({"op": "pick", "comp": c, "node": n, "names": ["flour"]}));
    assert!(e.contains("floor"), "{e}");
    // an id by its digits; a mask is inverted and joined like others
    k.ok("param_set", json!({"target": format!("comp:{c}/{n}"), "values": {"pick": "3e770011", "invert": true}}));
    let i = see();
    assert!(i.px[10 * W + 10][0] < 0.01 && i.px[170 * W + 10][0] > 0.99);
    assert!(k.no("comp", json!({"op": "crypto", "comp": c, "node": k.p().comp(c).unwrap().nodes[0].id})).contains("Cryptomatte"));
}
