//! title-templates, "template instance equals source": a clip that was trimmed, cut, fitted, dressed, linked; what does not come along is said.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

const R: FrameRate = FrameRate { num: 25, den: 1 };
fn id(v: &Value) -> Id {
    v.as_str().unwrap_or_else(|| panic!("{v}")).rsplit(':').next().unwrap().parse().unwrap()
}
fn clip(k: &Kit, c: Id) -> ClipRef {
    k.p().sequences.values().find_map(|s| s.clip(c).cloned()).unwrap()
}
fn picture(k: &Kit, t: Time) -> Vec<[f32; 4]> {
    let s = k.app.engine.active().unwrap();
    pn_gpu::autorelease(|| k.app.engine.render_frame(&s, t, &pn_render::RenderOpts { exact: true, ..pn_render::RenderOpts::new(s.width, s.height) }).unwrap().px)
}
fn far(a: &[[f32; 4]], b: &[[f32; 4]]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).flat_map(|(x, y)| (0..4).map(move |k| (x[k] - y[k]).abs())).fold(0.0, f32::max)
}
fn timeline(name: &str) -> Kit {
    let k = empty(name);
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [640, 360]}));
    k
}
fn title(k: &Kit) -> Id {
    id(&k.ok("place", json!({"source": {"kind": "title", "text": "片名 Name", "duration": "4"}, "mode": "append"}))["video"][0])
}
fn set(k: &Kit, target: String, v: Value) {
    k.ok("param_set", json!({"target": target, "values": v}));
}
fn keyed(a: f64, b: f64) -> Value {
    json!({"keys": [{"t": 0, "v": a}, {"t": 3, "v": b}]})
}
/// A composition of a title, its letters' size published and keyed.
fn card(k: &Kit) -> Id {
    let t = title(k);
    let c = k.ok("comp", json!({"op": "create", "clips": [format!("clip:{t}")], "name": "Card"}))["comp"].as_str().unwrap().to_string();
    let text = k.p().comp(c[5..].parse().unwrap()).unwrap().nodes.iter().find(|n| n.kind == "text").unwrap().id;
    k.ok("comp", json!({"op": "publish", "comp": c, "node": format!("{c}/{text}"), "param": "size", "name": "Text Size"}));
    let card = k.p().comp_users(c[5..].parse().unwrap())[0].1;
    set(k, format!("generator:{card}"), json!({"text_size": keyed(30.0, 120.0)}));
    card
}
fn head(k: &Kit, c: Id, frames: i64) {
    k.ok("trim", json!({"op": "ripple", "clip": format!("clip:{c}"), "edge": "head", "delta": format!("{frames}f")}));
}
/// The part behind a cut at this frame of the timeline.
fn cut(k: &Kit, c: Id, at: i64) -> Id {
    let x = clip(k, c);
    k.ok("edit", json!({"op": "split", "clips": [format!("clip:{c}")], "at": format!("{at}f")}));
    let p = k.p();
    let part = p.active().unwrap().video.iter().flat_map(|t| &t.clips).find(|y| y.start > x.start && y.end() == x.end()).unwrap().id;
    k.ok("edit", json!({"op": "ripple_delete", "clips": [format!("clip:{c}")]}));
    part
}
/// How far an instance of the template of a clip is from the clip, frame by frame; applied, and placed as the library does. And what was said.
fn instance(k: &Kit, c: Id, name: &str) -> (f32, String) {
    let was = clip(k, c);
    let n = R.to_frame_round(was.dur);
    let frames: Vec<Time> = [0, 1, n / 5, n / 2, 4 * n / 5, n - 2, n - 1].map(|f| was.start + R.from_frame(f)).into();
    let source: Vec<_> = frames.iter().map(|f| picture(k, *f)).collect();
    let told = k.ok("title", json!({"op": "template_save", "clip": format!("clip:{c}"), "name": name})).to_string();
    k.ok("edit", json!({"op": "delete", "clips": [format!("clip:{c}")]}));
    let mut worst = 0f32;
    for by in ["apply", "place"] {
        let at = format!("{}f", R.to_frame_round(was.start));
        let new = match by {
            "apply" => k.ok("title", json!({"op": "template_apply", "name": name, "at": at}))["clip"].clone(),
            _ => k.ok("place", json!({"source": {"kind": "generator", "generator": format!("template:{name}")}, "mode": "on_top", "at": at}))["video"][0].clone(),
        };
        let x = clip(k, id(&new));
        assert_eq!((x.start, x.dur), (was.start, was.dur), "{name} ({by})");
        let d: Vec<f32> = frames.iter().zip(&source).map(|(f, s)| far(&picture(k, *f), s)).collect();
        println!("{name}, {by}: {d:?}");
        worst = d.into_iter().fold(worst, f32::max);
        k.ok("edit", json!({"op": "delete", "clips": [new]}));
    }
    assert!(validate::validate(&k.p()).is_empty());
    (worst, told)
}

/// Whatever was done to a title or a graphic: what is kept of it is what is seen of it.
#[test]
fn an_instance_is_its_source() {
    type Make = fn(&Kit) -> Id;
    let made: [(&str, Make); 13] = [
        ("cut title with a way in and out", |k| {
            let t = title(k);
            set(k, format!("title:{t}"), json!({"anim_in": "fade", "anim_out": "slide_up", "size": keyed(30.0, 120.0)}));
            cut(k, t, 10)
        }),
        ("title of a fade that was cut", |k| {
            let t = title(k);
            set(k, format!("clip:{t}"), json!({"fade_in": "40f", "fade_out": "30f"}));
            cut(k, t, 15)
        }),
        ("trimmed title with a keyed effect in an outline", |k| {
            let t = title(k);
            k.ok("fx", json!({"op": "add", "clip": format!("clip:{t}"), "type": "gaussian_blur"}));
            let fx = format!("fx:{}", clip(k, t).fx[0].id);
            set(k, fx.clone(), json!({"radius": keyed(0.0, 40.0)}));
            k.ok("mask", json!({"op": "add", "target": fx, "shape": "ellipse"}));
            head(k, t, 30);
            t
        }),
        ("trimmed title with a keyed grade", |k| {
            let t = title(k);
            let n = k.ok("grade_node", json!({"op": "add", "clip": format!("clip:{t}")}))["node"].as_u64().unwrap();
            set(k, format!("node:{t}/{n}"), json!({"exposure": keyed(-3.0, 0.0)}));
            let w = k.ok("grade_node", json!({"op": "window_add", "node": format!("node:{t}/{n}"), "shape": "circle"}))["window"].as_str().unwrap().to_string();
            set(k, w, json!({"center": {"keys": [{"t": 0, "v": [0.2, 0.5]}, {"t": 3, "v": [0.8, 0.5]}]}}));
            head(k, t, 30);
            t
        }),
        ("title with transitions at its ends", |k| {
            let t = title(k);
            for e in ["head", "tail"] {
                k.ok("transition", json!({"op": "set", "clips": [format!("clip:{t}")], "edge": e, "type": "cross_dissolve", "dur": "20f"}));
            }
            t
        }),
        ("title whose expressions are its own", |k| {
            let t = title(k);
            set(k, format!("clip:{t}"), json!({"position": {"keys": [{"t": 0, "v": [-150, 0]}, {"t": 3, "v": [150, 40]}]}}));
            k.ok("link", json!({"op": "set", "target": format!("title:{t}.size"), "expression": format!("60 + @clip:{t}.position.x / 5")}));
            head(k, t, 20);
            t
        }),
        ("trimmed composition", |k| {
            let c = card(k);
            head(k, c, 30);
            c
        }),
        ("cut composition", |k| {
            let c = card(k);
            cut(k, c, 35)
        }),
        ("composition with a value that is off", |k| {
            let c = card(k);
            set(k, format!("generator:{c}"), json!({"text_size": {"enabled": false}}));
            c
        }),
        ("composition, dressed, in the middle", |k| {
            let c = card(k);
            set(k, format!("clip:{c}"), json!({"position": [60, -30], "opacity": 70, "fade_out": "25f"}));
            k.ok("fx", json!({"op": "add", "clip": format!("clip:{c}"), "type": "gaussian_blur"}));
            head(k, c, 12);
            c
        }),
        ("counter that was made shorter, its end keyed", |k| {
            let c = id(&k.ok("generator", json!({"op": "add", "type": "callout.counter", "at": "0", "dur": "5", "values": {"to": 500, "text_size": 80}}))["clip"]);
            set(k, format!("generator:{c}"), json!({"to": keyed(100.0, 900.0)}));
            head(k, c, 40);
            c
        }),
        ("counter that was cut", |k| {
            let c = id(&k.ok("generator", json!({"op": "add", "type": "callout.counter", "at": "0", "dur": "5", "values": {"to": 500, "text_size": 80}}))["clip"]);
            cut(k, c, 12)
        }),
        ("title that a magnifier enlarges", |k| {
            let t = title(k);
            k.ok("generator", json!({"op": "add", "type": "callout.magnifier", "clip": format!("clip:{t}"), "values": {"enlargement": [2, 2], "anim": "none"}}));
            t
        }),
    ];
    let mut wrong = vec![];
    for (name, make) in made {
        let _home = Home::new();
        let k = timeline(&format!("kept-{}", name.replace([' ', ','], "-")));
        let c = make(&k);
        let (d, told) = instance(&k, c, name);
        // (letters whose size is keyed inside of a composition are softened at their edges by less than a tenth)
        let soft = name.contains("composition");
        if d > if soft { 0.1 } else { 2e-3 } {
            wrong.push((name, d))
        }
        assert!(!told.contains("does not have"), "{name}: {told}");
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}
/// What does not come along is said, and the rest of the instance is what it was: an expression that follows another clip, the grade of a group, an external matte, an effect
/// that shows a medium, a transition out of another clip.
#[test]
fn what_stays_behind_is_said() {
    let _home = Home::new();
    let k = timeline("kept-said");
    let a = title(&k);
    let b = title(&k);
    let told = |k: &Kit, c: Id, name: &str| {
        let v = k.ok("title", json!({"op": "template_save", "clip": format!("clip:{c}"), "name": name}));
        v["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).find(|w| w.contains("does not have")).unwrap_or("").to_string()
    };
    assert_eq!(told(&k, b, "nothing"), "");
    set(&k, format!("clip:{a}"), json!({"opacity": 40}));
    k.ok("link", json!({"op": "set", "target": format!("clip:{b}.opacity"), "expression": format!("@clip:{a}.opacity")}));
    let w = told(&k, b, "linked");
    assert!(w.contains("the expression of opacity"), "{w}");
    let n = k.ok("title", json!({"op": "template_apply", "name": "linked", "at": "20"}));
    assert!(clip(&k, id(&n["clip"])).video.link("opacity").is_none());
    k.ok("link", json!({"op": "remove", "target": format!("clip:{b}.opacity")}));
    k.ok("transition", json!({"op": "set", "clips": [format!("clip:{b}")], "edge": "head", "type": "cross_dissolve", "dur": "20f"}));
    assert!(told(&k, b, "cut").contains("the transition at its head"));
    k.ok("transition", json!({"op": "remove", "clips": [format!("clip:{b}")], "edge": "head"}));
    // a matte, a group
    let dir = k.dir.join("m");
    std::fs::create_dir_all(&dir).unwrap();
    pn_media::save_image(&dir.join("m.png"), &pn_media::Image { w: 64, h: 36, px: vec![[0.5, 0.5, 0.5, 1.0]; 64 * 36], color_space: "srgb".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap();
    let m = k.ok("media_import", json!({"paths": [dir.join("m.png")]}))["imported"][0]["id"].clone();
    let n = k.ok("grade_node", json!({"op": "add", "clip": format!("clip:{b}")}))["node"].as_u64().unwrap();
    set(&k, format!("node:{b}/{n}"), json!({"matte": m, "gain": {"b": 0.2}}));
    assert!(told(&k, b, "matte").contains("the external matte"));
    let o = k.ok("title", json!({"op": "template_apply", "name": "matte", "at": "30"}));
    let g = clip(&k, id(&o["clip"])).grade.clone().unwrap();
    assert!(g.nodes.iter().all(|n| mattes::matte(n).is_none()) && g.nodes.iter().any(|n| !n.params.is_default("gain")), "the rest of it is there");
    assert!(g.nodes.iter().all(|x| clip(&k, b).grade.as_ref().unwrap().node(x.id).is_none()), "with ids of its own");
}
/// Where a template takes the place of a clip, that keeps what was done to it: its effects behind those of the template, its grade and its fade, at the times of its picture.
#[test]
fn a_template_in_the_place_of_a_clip() {
    let _home = Home::new();
    let k = timeline("kept-replaced");
    let t = title(&k);
    k.ok("fx", json!({"op": "add", "clip": format!("clip:{t}"), "type": "gaussian_blur"}));
    set(&k, format!("title:{t}"), json!({"size": keyed(30.0, 120.0)}));
    head(&k, t, 30);
    k.ok("title", json!({"op": "template_save", "clip": format!("clip:{t}"), "name": "Over"}));
    let c = id(&k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "3"}, "mode": "append"}))["video"][0]);
    k.ok("fx", json!({"op": "add", "clip": format!("clip:{c}"), "type": "glow"}));
    let fx = clip(&k, c).fx[0].id;
    set(&k, format!("fx:{fx}"), json!({"mix": {"keys": [{"t": 0, "v": 10}, {"t": 2, "v": 90}]}}));
    let n = k.ok("grade_node", json!({"op": "add", "clip": format!("clip:{c}")}))["node"].as_u64().unwrap();
    set(&k, format!("node:{c}/{n}"), json!({"exposure": keyed(-1.0, 1.0)}));
    set(&k, format!("clip:{c}"), json!({"fade_in": "12f"}));
    let was = clip(&k, c);
    k.ok("place", json!({"source": {"kind": "generator", "generator": "template:Over"}, "mode": "replace", "at": format!("{}f", R.to_frame_round(was.start))}));
    let now = clip(&k, c);
    assert_eq!((now.kind, now.start, now.dur, now.key_origin), (ClipKind::Title, was.start, was.dur, R.from_frame(30)));
    assert_eq!(now.fx.iter().map(|f| &*f.kind).collect::<Vec<_>>(), ["gaussian_blur", "glow"]);
    assert_eq!((now.fx[1].id, now.fade_in), (fx, R.from_frame(12)));
    assert_ne!(now.fx[0].id, clip(&k, t).fx[0].id, "an effect of its own");
    let s = schemas::video_fx("glow").unwrap();
    for f in [0i64, 20, 50] {
        let at = was.start + R.from_frame(f);
        let (a, b) = (was.fx[0].params.float(s, "mix", was.local_time(at)), now.fx[1].params.float(s, "mix", now.local_time(at)));
        assert!((a - b).abs() < 1e-4, "{f}: {a} {b}");
        let e = |c: &Clip| c.grade.as_ref().unwrap().node(n).unwrap().params.float(schemas::node(), "exposure", c.local_time(at));
        assert!((e(&was) - e(&now)).abs() < 1e-4, "{f}");
    }
    // the words grow as they do in the template
    assert!((now.gen_params.float(schemas::title(), "size", now.local_time(now.start)) - clip(&k, t).gen_params.float(schemas::title(), "size", clip(&k, t).key_origin)).abs() < 1e-3);
    assert!(validate::validate(&k.p()).is_empty());
}
/// A file that was made before: without its frame and its clock it is what it was. One that cannot be read is refused, and nothing is placed.
#[test]
fn older_and_damaged_files() {
    let _home = Home::new();
    let k = timeline("kept-older");
    let t = title(&k);
    set(&k, format!("clip:{t}"), json!({"position": [120, -60], "fade_in": "20f"}));
    let file = k.dir.join("new.pouncetemplate");
    k.ok("title", json!({"op": "template_save", "clip": format!("clip:{t}"), "path": file}));
    let v: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!((v["version"].as_u64(), &v["frame"]), (Some(2), &json!([640, 360])));
    let mut old = v.clone();
    for x in ["frame", "look"] {
        old.as_object_mut().unwrap().remove(x);
    }
    old["version"] = json!(1);
    let was = k.dir.join("old.pouncetemplate");
    std::fs::write(&was, old.to_string()).unwrap();
    k.ok("timeline", json!({"op": "create", "name": "L", "rate": "25", "size": [1280, 720]}));
    let at = |path: &std::path::Path, at: &str| clip(&k, id(&k.ok("title", json!({"op": "template_apply", "path": path, "at": at}))["clip"]));
    let (a, b) = (at(&was, "0"), at(&file, "10"));
    let place = |c: &Clip| { let v = c.video.value(schemas::clip_video(), "position", Time::ZERO); [v[0], v[1]] };
    assert_eq!((place(&a), a.fade_in), ([120.0, -60.0], Time::ZERO));
    assert_eq!((place(&b), b.fade_in), ([240.0, -120.0], R.from_frame(20)));
    // what is shorter than its fades has shorter ones
    let o = k.ok("title", json!({"op": "template_apply", "path": file, "at": "20", "dur": "10f"}));
    assert_eq!(clip(&k, id(&o["clip"])).fade_in, R.from_frame(10));
    // and shorter transitions
    let d = title(&k);
    for e in ["head", "tail"] {
        k.ok("transition", json!({"op": "set", "clips": [format!("clip:{d}")], "edge": e, "type": "cross_dissolve", "dur": "20f"}));
    }
    k.ok("title", json!({"op": "template_save", "clip": format!("clip:{d}"), "name": "dissolved"}));
    let o = k.ok("title", json!({"op": "template_apply", "name": "dissolved", "at": "200", "dur": "10f"}));
    assert!(clip(&k, id(&o["clip"])).head.as_ref().is_some_and(|h| h.dur <= R.from_frame(10)));
    // damaged
    let rev = k.app.engine.doc.revision();
    for (x, y) in [("fx", json!([{"id": 1, "type": "comp", "comp": 5}])), ("life", json!({"before": -5})), ("grade", json!(7)), ("head", json!({"type": "cross_dissolve", "dur": -3, "align": 0.0}))] {
        let mut bad = v.clone();
        bad["look"][x] = y;
        std::fs::write(&was, bad.to_string()).unwrap();
        let e = k.no("title", json!({"op": "template_apply", "path": was, "at": "40"}));
        assert!(e.contains("template"), "{x}: {e}");
    }
    assert_eq!(k.app.engine.doc.revision(), rev);
}
