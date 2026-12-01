//! color-versions (compare grid), color-split-compare, color-lightbox: every tile is the single frame of what it stands for, and a split picture is made of
//! those; what is compared, chosen and left out.
use pn_base::*;
use pn_commands::{App, Ctx, Out};
use pn_engine::Engine;
use pn_media::{Image, ImageFormat};
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

struct Rig {
    app: Arc<App>,
    dir: PathBuf,
    clips: Vec<String>,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    /// Four clips of one still, a second each, on V1; the second and the fourth are graded.
    fn new(name: &str) -> Rig {
        let dir = std::env::temp_dir().join(format!("pounce-compare-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let px = (0..160 * 90).map(|i| { let (x, y) = ((i % 160) as f32 / 160.0, (i / 160) as f32 / 90.0); [0.2 + 0.6 * x, 0.3 + 0.4 * y, 0.6 - 0.3 * x, 1.0] }).collect();
        let still = dir.join("still.png");
        pn_media::save_image(&still, &Image { w: 160, h: 90, px, color_space: "srgb".into() }, ImageFormat::Png16, 1.0).unwrap();
        let app = App::new(Engine::new());
        let mut r = Rig { app, dir, clips: vec![] };
        r.ok("project", json!({"op": "new", "name": "C", "rate": "25", "size": [160, 90], "discard": true}));
        r.ok("media_import", json!({"paths": [still]}));
        let media = *r.app.project().media.keys().next().unwrap();
        r.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [160, 90]}));
        for _ in 0..4 {
            let o = r.ok("place", json!({"source": {"media": format!("media:{media}"), "in": "0", "out": "1"}, "mode": "append"}));
            r.clips.push(o["video"][0].as_str().unwrap().to_string());
        }
        r.set(1, json!({"exposure": 1.0}));
        r.set(3, json!({"saturation": 0.0}));
        r
    }
    fn out(&self, tool: &str, a: Value) -> Out {
        pn_gpu::autorelease(|| self.app.call(&Ctx::none(), tool, a.clone())).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.out(tool, a).json
    }
    fn no(&self, tool: &str, a: Value) -> String {
        match self.app.call(&Ctx::none(), tool, a.clone()) {
            Ok(o) => panic!("{tool} {a}: {}", o.json),
            Err(e) => format!("{e:#}"),
        }
    }
    fn set(&self, i: usize, values: Value) {
        self.ok("param_set", json!({"target": format!("node:{}/1", self.clips[i].trim_start_matches("clip:")), "values": values}));
    }
    /// What an operation shows, with its numbers.
    fn shown(&self, a: Value) -> (Image, Value) {
        let mut a = a;
        a["format"] = json!("png");
        let tool = if matches!(a["op"].as_str(), Some("compare" | "lightbox")) { "frame_sheet" } else { "frame_get" };
        let o = self.out(tool, a);
        let f = self.dir.join("shown.png");
        std::fs::write(&f, &o.images[0].bytes).unwrap();
        (pn_media::load_image(&f).unwrap(), o.json)
    }
    /// The single frame at a time, as wide as a tile.
    fn frame(&self, at: f64, w: u64) -> Image {
        self.shown(json!({"op": "frame", "at": [at], "width": w})).0
    }
}
fn part(i: &Image, b: &Value) -> Image {
    let n = |k: usize| b[k].as_u64().unwrap() as u32;
    let (x, y, w, h) = (n(0), n(1), n(2), n(3));
    Image { w, h, px: (0..h).flat_map(|j| (0..w).map(move |k| (k, j))).map(|(k, j)| i.px[((y + j) * i.w + x + k) as usize]).collect(), color_space: i.color_space.clone() }
}
#[track_caller]
fn same(a: &Image, b: &Image, what: &str) {
    assert_eq!((a.w, a.h), (b.w, b.h), "{what}");
    let worst = a.px.iter().zip(&b.px).flat_map(|(a, b)| (0..3).map(|c| (a[c] - b[c]).abs()).collect::<Vec<_>>()).fold(0f32, f32::max);
    assert!(worst <= 1.5 / 255.0, "{what}: {worst}");
}
#[test]
fn versions_are_compared() {
    let r = Rig::new("versions");
    let c = &r.clips[1];
    r.ok("grade_version", json!({"op": "add", "clips": [c], "name": "cold"}));
    r.set(1, json!({"temp": -60}));
    r.ok("grade_version", json!({"op": "share", "clips": [r.clips[3]], "name": "grey"}));
    // what each of them looks like when it is in use
    let seen = |select: Value| -> Image {
        let mut a = json!({"op": "select", "clips": [c]});
        a.as_object_mut().unwrap().extend(select.as_object().unwrap().clone());
        r.ok("grade_version", a);
        let i = r.frame(1.4, 64);
        assert!(r.app.engine.doc.undo());
        i
    };
    let each = [seen(json!({"index": 0})), r.frame(1.4, 64), seen(json!({"shared": "grey"}))];
    assert!(each[0].px != each[1].px && each[1].px != each[2].px);
    let rev = r.app.engine.doc.revision();
    let (i, o) = r.shown(json!({"op": "compare", "clip": c, "with": "versions", "at": [1.4], "width": 192, "cols": 3}));
    assert_eq!(r.app.engine.doc.revision(), rev, "looking changes nothing");
    let f = o["frames"].as_array().unwrap();
    assert_eq!(f.iter().map(|x| (x["version"].as_str().unwrap().to_string(), x["current"].as_bool().unwrap(), x["shared"].as_bool().unwrap_or(false))).collect::<Vec<_>>(), [("1".into(), false, false), ("cold".into(), true, false), ("grey".to_string(), false, true)], "{o}");
    for (k, x) in f.iter().enumerate() {
        let s = x["at"]["seconds"].as_f64().or(x["at"]["s"].as_f64()).unwrap_or_else(|| panic!("{x}"));
        assert!((s - 1.4).abs() < 0.021, "at the time that is asked for: {x}");
        let tile = part(&i, &x["box"]);
        assert_eq!(tile.w, 64, "{o}");
        same(&tile, &each[k], &format!("version {k}"));
    }
    // in parts of one picture: each is that part of that version
    let (i, o) = r.shown(json!({"op": "compare", "clip": c, "at": [1.4], "width": 192, "cols": 3, "layout": "split"}));
    assert_eq!((i.w, i.h), (each[0].w, each[0].h));
    for (k, x) in o["frames"].as_array().unwrap().iter().enumerate() {
        let (a, b) = (x["strip"][0].as_u64().unwrap() as u32, x["strip"][1].as_u64().unwrap() as u32);
        assert!(x["box"].is_null() && b > a, "{o}");
        let of = |i: &Image| part(i, &json!([a, 0, b - a, i.h]));
        same(&of(&i), &of(&each[k]), &format!("part {k}"));
    }
    // a clip that has one version is that one
    let (_, o) = r.shown(json!({"op": "compare", "clip": r.clips[0]}));
    assert!(o["frames"].as_array().unwrap().len() >= 1 && o["frames"][0]["current"] == true, "{o}");
}
#[test]
fn clips_neighbours_and_stills_are_compared() {
    let r = Rig::new("others");
    let (i, o) = r.shown(json!({"op": "compare", "clip": r.clips[1], "with": "neighbours", "width": 192, "cols": 3}));
    let names = |o: &Value| o["frames"].as_array().unwrap().iter().map(|x| (x["clip"].as_str().unwrap().to_string(), x["current"] == true)).collect::<Vec<_>>();
    assert_eq!(names(&o), [(r.clips[0].clone(), false), (r.clips[1].clone(), true), (r.clips[2].clone(), false)], "{o}");
    for (k, x) in o["frames"].as_array().unwrap().iter().enumerate() {
        same(&part(&i, &x["box"]), &r.frame(k as f64 + 0.5, 64), &format!("neighbour {k}"));
    }
    let (_, o) = r.shown(json!({"op": "compare", "clip": r.clips[0], "with": "neighbours"}));
    assert_eq!(names(&o), [(r.clips[0].clone(), true), (r.clips[1].clone(), false)]);
    // the clip itself first, each once
    let (i, o) = r.shown(json!({"op": "compare", "clip": r.clips[3], "with": "clips", "clips": [r.clips[1], r.clips[3], r.clips[0]], "width": 192, "cols": 3}));
    assert_eq!(names(&o), [(r.clips[3].clone(), true), (r.clips[1].clone(), false), (r.clips[0].clone(), false)], "{o}");
    same(&part(&i, &o["frames"][1]["box"]), &r.frame(1.5, 64), "a clip");
    // stills: the pictures that were kept, beside what is seen
    r.ok("still", json!({"op": "grab", "clip": r.clips[1], "at": 1.2, "name": "bright"}));
    r.ok("still", json!({"op": "grab", "clip": r.clips[3], "at": 3.2, "name": "grey"}));
    let (i, o) = r.shown(json!({"op": "compare", "clip": r.clips[0], "with": "stills", "at": [0.2], "width": 192, "cols": 3}));
    let f = o["frames"].as_array().unwrap();
    assert!(f.len() == 3 && f[1]["name"] == "bright" && f[2]["name"] == "grey", "{o}");
    same(&part(&i, &f[0]["box"]), &r.frame(0.2, 64), "now");
    for (x, t) in [(&f[1], 1.2), (&f[2], 3.2)] {
        let (a, b) = (part(&i, &x["box"]), r.frame(t, 64));
        assert_eq!((a.w, a.h), (b.w, b.h));
        // (a still is kept in its own size and colours: the same picture, taken smaller)
        let far = a.px.iter().zip(&b.px).flat_map(|(a, b)| (0..3).map(|c| (a[c] - b[c]).abs()).collect::<Vec<_>>()).fold(0f32, f32::max);
        assert!(far < 0.04, "{far} {o}");
    }
    // a reference: itself without grades and effects, a still, another clip at its middle
    let (i, o) = r.shown(json!({"op": "compare", "clip": r.clips[1], "with": "reference", "at": [1.2], "width": 128, "cols": 2}));
    let f2 = o["frames"].as_array().unwrap();
    assert!(f2.len() == 2 && f2[0]["current"] == true && f2[1]["current"] == false, "{o}");
    let plain = r.shown(json!({"op": "frame", "at": [1.2], "width": 64, "bypass_grades": true})).0;
    same(&part(&i, &f2[0]["box"]), &r.frame(1.2, 64), "itself");
    same(&part(&i, &f2[1]["box"]), &plain, "without its grade");
    r.ok("fx", json!({"op": "add", "target": r.clips[1], "type": "mosaic", "values": {"size": 900}}));
    assert!(r.frame(1.2, 64).px.iter().zip(&r.frame(1.6, 64).px).all(|(a, b)| a == b) && r.frame(1.2, 64).px != plain.px);
    let (i, o) = r.shown(json!({"op": "compare", "clip": r.clips[1], "with": "reference", "at": [1.2], "width": 128, "cols": 2}));
    same(&part(&i, &o["frames"][1]["box"]), &plain, "and without effects");
    assert!(r.app.engine.doc.undo());
    let (i, o) = r.shown(json!({"op": "compare", "clip": r.clips[1], "with": "reference", "reference": r.clips[3], "width": 128, "cols": 2}));
    assert_eq!(o["frames"][1]["clip"], json!(r.clips[3]));
    same(&part(&i, &o["frames"][1]["box"]), &r.frame(3.5, 64), "another clip");
    let (_, o) = r.shown(json!({"op": "compare", "clip": r.clips[1], "with": "reference", "reference": f[2]["still"]}));
    assert!(o["frames"][1]["still"] == f[2]["still"], "{o}");
    for (reference, why) in [("still:999", "no still:999"), ("clip:99999", "no picture of clip:99999"), ("media:1", "neither a still"), ("that", "neither a still")] {
        let e = r.no("frame_sheet", json!({"op": "compare", "clip": r.clips[1], "with": "reference", "reference": reference}));
        assert!(e.contains(why), "{reference}: {e}");
    }
    let (_, o) = r.shown(json!({"op": "compare", "clip": r.clips[0], "with": "stills", "ids": [f[2]["still"]]}));
    assert!(o["frames"].as_array().unwrap().len() == 2 && o["frames"][1]["name"] == "grey", "{o}");
    for (a, why) in [
        (json!({"op": "compare", "clip": r.clips[0], "with": "stills", "ids": ["still:99999"]}), "99999"),
        (json!({"op": "compare", "clip": r.clips[0], "with": "clips"}), "clips"),
        (json!({"op": "compare", "clip": r.clips[0], "with": "clips", "clips": [r.clips[1]], "at": [0.1]}), "middle"),
        (json!({"op": "compare", "clip": "clip:99999"}), "99999"),
        (json!({"op": "compare", "clip": r.clips[0], "with": "others"}), "versions"),
    ] {
        let e = r.no("frame_sheet", a.clone());
        assert!(e.contains(why), "{a}: {e}");
    }
    // no clip is named: the one under the playhead
    r.ok("ui_control", json!({"op": "seek", "at": 3.5}));
    let (_, o) = r.shown(json!({"op": "compare"}));
    assert_eq!(o["frames"][0]["clip"], json!(r.clips[3]), "{o}");
}
#[test]
fn the_lightbox_shows_the_graded_clips() {
    let r = Rig::new("lightbox");
    let (i, o) = r.shown(json!({"op": "lightbox", "width": 128, "cols": 2}));
    let f = o["frames"].as_array().unwrap();
    assert!(o["kept"] == 2 && f.len() == 2 && f[0]["clip"] == json!(r.clips[1]) && f[1]["clip"] == json!(r.clips[3]) && f[0]["number"] == 2 && f[1]["number"] == 4 && f[0]["graded"] == true, "{o}");
    for (x, t) in [(&f[0], 1.48), (&f[1], 3.48)] {
        same(&part(&i, &x["box"]), &r.frame(t, 64), "a tile is the frame of its clip");
        let single = r.shown(json!({"op": "frame", "clip": x["clip"], "width": 64})).0;
        same(&part(&i, &x["box"]), &single, "and the frame that frame_get shows of the clip");
    }
    // the chosen frame of each
    for (frame, at) in [("first", 1.0), ("last", 1.96), ("middle", 1.48), ("25%", 1.24), ("0%", 1.0), ("100%", 1.96), ("5f", 1.2), ("0.4", 1.4), ("99", 1.96)] {
        let (_, o) = r.shown(json!({"op": "lightbox", "frame": frame}));
        let s = o["frames"][0]["at"]["seconds"].as_f64().or(o["frames"][0]["at"]["s"].as_f64()).unwrap_or_else(|| panic!("{o}"));
        assert!((s - at).abs() < 0.021, "{frame}: {s} instead of {at}");
    }
    // filters
    let kept = |filter: &str| r.shown(json!({"op": "lightbox", "filter": filter})).1["frames"].as_array().unwrap().iter().map(|x| x["number"].as_u64().unwrap()).collect::<Vec<_>>();
    assert_eq!((kept("all"), kept("ungraded"), kept("graded")), (vec![1, 2, 3, 4], vec![1, 3], vec![2, 4]));
    r.ok("grade_node", json!({"op": "window_add", "node": format!("node:{}/1", r.clips[1].trim_start_matches("clip:")), "shape": "circle"}));
    r.ok("edit", json!({"op": "label", "clips": [r.clips[2]], "value": "teal"}));
    assert_eq!((kept("windows"), kept("label:teal"), kept("label:Teal"), kept("space:srgb").len()), (vec![2], vec![3], vec![3], 4));
    for (filter, why) in [("label:nothing", "no colour"), ("nothing", "Use all"), ("label:pink", "no clip of 'T' is kept"), ("camera:", "Use all")] {
        let e = r.no("frame_sheet", json!({"op": "lightbox", "filter": filter}));
        assert!(e.contains(why), "{filter}: {e}");
    }
    for (frame, why) in [("110%", "0% to 100%"), ("x%", "0% to 100%"), ("soon", "first, middle, last")] {
        let e = r.no("frame_sheet", json!({"op": "lightbox", "frame": frame}));
        assert!(e.contains(why), "{frame}: {e}");
    }
    // from where it is said on, and into a file: a picture, pages
    let (_, o) = r.shown(json!({"op": "lightbox", "filter": "all", "offset": 3}));
    assert!(o["kept"] == 4 && o["frames"].as_array().unwrap().len() == 1 && o["frames"][0]["number"] == 4, "{o}");
    assert!(r.no("frame_sheet", json!({"op": "lightbox", "offset": 2})).contains("keeps 2"));
    // more than a sheet holds: which part it is, and how to go on; pages hold more
    for i in 0..30 {
        r.ok("place", json!({"source": {"media": format!("media:{}", r.app.project().media.keys().next().unwrap()), "in": "0", "out": "0.2"}, "mode": "append", "label": i.to_string()}));
    }
    let o = r.ok("frame_sheet", json!({"op": "lightbox", "filter": "all", "width": 640}));
    assert!(o["kept"] == 34 && o["frames"].as_array().unwrap().len() == 24 && o["warnings"].to_string().contains("24 of the 34") && o["warnings"].to_string().contains("offset=24"), "{o}");
    let o = r.ok("frame_sheet", json!({"op": "lightbox", "filter": "all", "width": 640, "offset": 24}));
    assert!(o["frames"].as_array().unwrap().len() == 10 && !o.to_string().contains("goes on"), "{o}");
    let o = r.ok("frame_save", json!({"op": "lightbox", "filter": "all", "path": r.dir.join("all.pdf"), "width": 640}));
    assert_eq!(o["frames"].as_array().unwrap().len(), 34);
    for _ in 0..30 {
        assert!(r.app.engine.doc.undo());
    }
    for ext in ["png", "pdf"] {
        let f = r.dir.join(format!("sheet.{ext}"));
        let o = r.ok("frame_save", json!({"op": "lightbox", "filter": "all", "path": f, "width": 128, "cols": 2}));
        assert!(f.exists() && o["frames"].as_array().unwrap().len() == 4, "{o}");
    }
    let sheet = pn_media::load_image(&r.dir.join("sheet.png")).unwrap();
    let o = r.ok("frame_sheet", json!({"op": "lightbox", "filter": "all", "width": 128, "cols": 2}));
    for (k, x) in o["frames"].as_array().unwrap().iter().enumerate() {
        same(&part(&sheet, &x["box"]), &r.frame(k as f64 + 0.48, 64), &format!("tile {k} of the file"));
    }
    let f = r.dir.join("versions.png");
    r.ok("frame_save", json!({"op": "compare", "clip": r.clips[1], "with": "neighbours", "path": f, "layout": "split"}));
    assert!(f.exists());
}
/// A render of the versions of a name: clips and groups that have one are rendered with it, the others as they are; the project stays.
#[test]
fn versions_are_rendered_by_their_name() {
    let r = Rig::new("render");
    r.ok("grade_version", json!({"op": "add", "clips": [r.clips[1]], "name": "Night"}));
    r.set(1, json!({"exposure": -2.0}));
    r.ok("grade_version", json!({"op": "select", "clips": [r.clips[1]], "index": 0}));
    r.ok("grade_version", json!({"op": "share", "clips": [r.clips[3]], "name": "Night"}));
    r.ok("grade_version", json!({"op": "add", "clips": [r.clips[3]], "name": "own"}));
    r.set(3, json!({"saturation": 1.0}));
    let g = r.ok("grade_group", json!({"op": "add", "clips": [r.clips[2]], "name": "G"}))["group"].as_str().unwrap().to_string();
    let n = r.ok("grade_group", json!({"op": "grade", "group": g, "side": "after"}))["nodes"][0].as_str().unwrap().to_string();
    r.ok("grade_version", json!({"op": "add", "clip": g, "name": "Night"}));
    r.ok("param_set", json!({"target": n, "values": {"exposure": -3.0}}));
    r.ok("grade_version", json!({"op": "select", "clip": g, "index": 0}));
    // a clip of another recording, that has none
    let other = r.dir.join("other.png");
    pn_media::save_image(&other, &Image { w: 160, h: 90, px: vec![[0.3, 0.5, 0.4, 1.0]; 160 * 90], color_space: "srgb".into() }, ImageFormat::Png16, 1.0).unwrap();
    r.ok("media_import", json!({"paths": [other]}));
    let m = r.app.project().media.values().find(|m| m.path.ends_with("other.png")).unwrap().id;
    r.ok("place", json!({"source": {"media": format!("media:{m}"), "in": "0", "out": "1"}, "mode": "append"}));
    let before = r.app.project();
    let times = [0.5, 1.5, 2.5, 3.5, 4.5];
    let plain: Vec<Image> = times.map(|t| r.frame(t, 160)).to_vec();
    let rendered = |settings: Value| -> Vec<Image> {
        times
            .iter()
            .map(|t| {
                let f = r.dir.join("out.png");
                let o = r.ok("render", json!({"op": "add", "path": f, "from": t, "to": t + 0.04, "overwrite": true, "settings": settings}));
                let job = o["job"].as_str().unwrap().to_string();
                let o = r.ok("job", json!({"op": "wait", "job": job, "timeout": 25}));
                assert!(o.to_string().contains("done"), "{o}");
                pn_media::load_image(&f).unwrap()
            })
            .collect()
    };
    let still = |v: Option<&str>| {
        let mut s = json!({"kind": "still", "image_format": "png16"});
        if let Some(v) = v {
            s["grade_version"] = json!(v)
        }
        s
    };
    let far = |a: &Image, b: &Image| a.px.iter().zip(&b.px).flat_map(|(a, b)| (0..3).map(|c| (a[c] - b[c]).abs()).collect::<Vec<_>>()).fold(0f32, f32::max);
    let as_it_is = rendered(still(None));
    for (a, b) in as_it_is.iter().zip(&plain) {
        assert!(far(a, b) < 2.0 / 255.0);
    }
    let night = rendered(still(Some("Night")));
    assert!(far(&night[4], &as_it_is[4]) < 1e-3, "a clip without one is rendered as it is");
    // (the first one has the one that its source shares)
    assert!((0..4).all(|i| far(&night[i], &as_it_is[i]) > 0.05), "{:?}", (0..4).map(|i| far(&night[i], &as_it_is[i])).collect::<Vec<_>>());
    assert!(r.app.project().sequences == before.sequences && r.app.project().groups == before.groups, "the project stays");
    // the same as with them in use
    r.ok("grade_version", json!({"op": "select", "clips": [r.clips[1]], "index": 1}));
    for i in [0, 2, 3] {
        r.ok("grade_version", json!({"op": "select", "clips": [r.clips[i]], "shared": "Night"}));
    }
    r.ok("grade_version", json!({"op": "select", "clip": g, "index": 1}));
    for (a, b) in night.iter().zip(rendered(still(None))) {
        assert!(far(a, &b) < 1e-3);
    }
    // one that nobody has is said
    let o = r.ok("render", json!({"op": "add", "path": r.dir.join("x.png"), "start": false, "settings": still(Some("Dawn"))}));
    let o = r.ok("render", json!({"op": "check", "job": o["job"]}));
    assert!(o.to_string().contains("no clip and no group has a version 'Dawn'"), "{o}");
}
/// What is tried on a tool whose entry has its own operations and nothing else: every other one of its neighbours', in every spelling that is taken for the
/// word somewhere, and what is no word; by the dispatcher, whoever calls, and by the entry itself. It shows nothing, writes nothing and gets to no movie.
/// (A clip is asked for as a strip and a file as a picture, so that nothing is encoded by this test if an entry is broken some day: a strip is the other
/// way out of what makes the movie.) How many calls were refused, and how many of its own done.
fn only_its_own(name: &str, ops: &[&str], writes: bool) -> (usize, usize) {
    let r = Rig::new(name);
    let here = || {
        let mut v: Vec<PathBuf> = std::fs::read_dir(&r.dir).unwrap().map(|e| e.unwrap().path()).collect();
        v.sort();
        v
    };
    let (before, steps) = (here(), r.app.engine.doc.position().0);
    let t = pn_commands::find(name).unwrap();
    assert_eq!(t.ops, ops);
    let get = pn_commands::find("frame_get").unwrap();
    assert!(get.ops.contains(&"clip") && t.run as usize != get.run as usize, "{name}: an entry of its own");
    let mut others: Vec<&str> = ["frame_get", "frame_save", "frame_sheet"].iter().flat_map(|n| pn_commands::find(n).unwrap().ops).copied().filter(|o| !ops.contains(o)).collect();
    others.sort_unstable();
    others.dedup();
    assert!(others.contains(&"clip") && others.contains(&"pixel"), "{others:?}");
    let spelled = |o: &str| {
        let first = o[..1].to_uppercase() + &o[1..];
        let mut v: Vec<Value> = [o.to_string(), first.clone(), o.to_uppercase(), format!(" {o}"), format!("{o} "), format!(" {first}\t"), format!("{o}\n"), o.replace('_', "-"), o.replace('_', " "), o.chars().map(|c| format!("{c} ")).collect()]
            .into_iter()
            .map(Value::from)
            .collect();
        v.extend([json!([o]), json!({"op": o})]);
        v
    };
    let mut tries: Vec<(Option<Value>, bool)> = others.iter().flat_map(|o| spelled(o)).map(|v| (Some(v), false)).collect();
    tries.extend([None, Some(Value::Null), Some(json!("")), Some(json!(" ")), Some(json!(0)), Some(json!(1.5)), Some(json!(true)), Some(json!([])), Some(json!({}))].map(|v| (v, false)));
    // its own, so that the refusals are not for something else
    tries.extend(ops.iter().flat_map(|o| spelled(o).into_iter().take(4)).map(|v| (Some(v), true)));
    let with = [
        json!({}),
        json!({"clip": r.clips[0], "as": "strip", "fps": 1}),
        json!({"clip": r.clips[0], "xy": [1, 1]}),
        json!({"at": ["0.5s"], "width": 160}),
        json!({"clips": [r.clips[0], r.clips[1]], "width": 160}),
        json!({"ids": ["media:1"], "from": "0s", "to": "0.5s"}),
        json!({"at": ["0.5s"], "path": r.dir.join("out.png"), "overwrite": true}),
        json!({"clip": r.clips[0], "path": r.dir.join("out.pdf"), "overwrite": true}),
        json!({"clip": r.clips[0], "as": "strip", "path": r.dir.join("out.jpg"), "overwrite": true}),
    ];
    // what the check of the arguments says, or the entry itself; anything else is that something was begun
    let known = [
        "One of: ".to_string(),
        "Use one of: ".into(),
        "expected ".into(),
        "unknown argument".into(),
        " does not take ".into(),
        "is required".into(),
        "missing required".into(),
        format!("{name} takes "),
        format!("{name} only looks"),
        "missing string argument 'path'".into(),
    ];
    let (mut refused, mut done) = (0, 0);
    let mut bad = vec![];
    for (op, own) in &tries {
        for rest in &with {
            let mut a = rest.clone();
            if let Some(op) = op {
                a["op"] = op.clone()
            }
            let word = op.as_ref().and_then(Value::as_str).unwrap_or("");
            let file = a.get("path").is_some();
            let mut say = |who: &str, got: Result<Out>, may: bool| {
                let may = may && (writes || !file);
                match got {
                    // a picture, shown or written as a picture, where it was asked for
                    Ok(o) if may && (o.json.get("path").is_some() == (writes && file)) && o.images.iter().all(|i| i.mime.starts_with("image/")) => done += 1,
                    Ok(o) => bad.push(format!("{who} {a}: taken: {}", o.json)),
                    Err(e) if !may && !known.iter().any(|k| format!("{e:#}").contains(k)) => bad.push(format!("{who} {a}: {e:#}")),
                    Err(_) => refused += 1,
                }
                let now = here();
                for f in now.iter().filter(|f| !before.contains(f)) {
                    if !may {
                        bad.push(format!("{who} {a}: {} was written", f.display()))
                    }
                    std::fs::remove_file(f).unwrap()
                }
            };
            for actor in ["agent:t", "cli", "person"] {
                let c = Ctx { actor, ..Ctx::none() };
                say(actor, pn_gpu::autorelease(|| r.app.call(&c, name, a.clone())), *own);
            }
            // (its own words as they are written, anything else is none of them)
            let got = pn_gpu::autorelease(|| (t.run)(&r.app, &Ctx::none(), &pn_commands::Args::new(a.clone()).unwrap()));
            say("the entry", got, *own && ops.contains(&word));
        }
    }
    println!("{name}: {refused} refused, {done} done");
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.iter().take(40).map(|b| b.chars().take(300).collect::<String>()).collect::<Vec<_>>().join("\n"));
    assert_eq!(r.app.engine.doc.position().0, steps, "it changed nothing");
    (refused, done)
}
#[test]
fn a_sheet_gets_to_nothing_but_its_own() {
    let (refused, done) = only_its_own("frame_sheet", &["compare", "lightbox"], false);
    assert!(refused > 2000 && done > 20, "{refused} {done}");
}
#[test]
fn a_kept_frame_gets_to_nothing_but_its_own() {
    let (refused, done) = only_its_own("frame_save", &["frame", "grid", "before_after", "compare", "lightbox", "contact_sheet", "media"], true);
    assert!(refused > 1000 && done > 20, "{refused} {done}");
}
