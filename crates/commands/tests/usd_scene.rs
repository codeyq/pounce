//! comp-usd through its commands: a USD file is a node of things (comp op=import_3d, or op=add of kind 3d.model); its variants are listed and chosen by one
//! command (comp op=variants), one step of undo, seen in the picture; a scene is written as a USD file (comp op=export_3d) that is read back the same, and
//! drawn again it is the same picture.
mod common;
use common::*;
use pn_media::Image as Img;
use pn_three::read;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const SCENE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../three/tests/files/scene");
const W: usize = 320;
const H: usize = 180;
fn still(dir: &Path) -> PathBuf {
    let path = dir.join("grey.png");
    let img = Img { w: W as u32, h: H as u32, px: vec![[0.2, 0.2, 0.2, 1.0]; W * H], color_space: "srgb".into() };
    std::fs::write(&path, pn_media::encode_image(&img, pn_media::ImageFormat::Png16, 1.0).unwrap()).unwrap();
    path
}
/// A timeline of 320 x 180 with a clip of a still and a composition of it: (kit, composition).
fn kit(name: &str) -> (Kit, u64) {
    let k = empty(name);
    let dir = scratch(&format!("{name}-files"));
    k.ok("media_import", json!({"paths": [still(&dir)]}));
    let id = format!("media:{}", k.p().media.keys().next().unwrap());
    k.ok("timeline", json!({"op": "create", "name": "T", "size": [W, H], "rate": "24"}));
    k.ok("place", json!({"source": {"media": id, "duration": "2s"}, "mode": "append"}));
    let clip = k.p().active().unwrap().video.iter().flat_map(|t| &t.clips).next().unwrap().id;
    let c = k.ok("comp", json!({"op": "create", "clips": [format!("clip:{clip}")]}));
    (k, c["comp"].as_str().unwrap()[5..].parse().unwrap())
}
fn node(v: &Value) -> u64 {
    v.as_str().unwrap().rsplit('/').next().unwrap().parse().unwrap()
}
fn frame(k: &Kit, at: f64) -> Img {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = scratch(&format!("usd-scene-frames-{}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let path = dir.join("f.png");
    k.ok("frame_save", json!({"op": "frame", "at": at, "path": path}));
    let i = pn_media::load_image(&path).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    i
}
/// Mean difference of two pictures in a part of them (fractions of the frame), and where they differ by more than `by`.
fn differ(a: &Img, b: &Img, part: [f64; 4], by: f32) -> (f64, f64) {
    let (x0, y0, x1, y1) = ((part[0] * W as f64) as usize, (part[1] * H as f64) as usize, (part[2] * W as f64) as usize, (part[3] * H as f64) as usize);
    let (mut sum, mut far, mut n) = (0.0, 0.0, 0.0);
    for y in y0..y1 {
        for x in x0..x1 {
            let (p, q) = (a.px[y * W + x], b.px[y * W + x]);
            let d = (0..3).map(|k| (p[k] - q[k]).abs()).fold(0.0f32, f32::max);
            sum += d as f64;
            far += (d > by) as u8 as f64;
            n += 1.0
        }
    }
    (sum / n, far / n)
}
fn mean(a: &Img, part: [f64; 4]) -> [f64; 3] {
    let (x0, y0, x1, y1) = ((part[0] * W as f64) as usize, (part[1] * H as f64) as usize, (part[2] * W as f64) as usize, (part[3] * H as f64) as usize);
    let mut s = [0.0; 3];
    for y in y0..y1 {
        for x in x0..x1 {
            (0..3).for_each(|k| s[k] += a.px[y * W + x][k] as f64)
        }
    }
    s.map(|v| v / ((x1 - x0) * (y1 - y0)) as f64)
}

/// Variants: the sets of the file are told when it is brought in and by op=variants; a choice is one step, it is drawn, undo takes it back; without a
/// choice the file's own is drawn; what is not
/// there is refused with what is; a node that is added with its variants (op=add kind=3d.model) is the same.
#[test]
fn variants_are_listed_and_chosen_by_one_command() {
    let (k, c) = kit("usd-variants");
    let room = format!("{SCENE}/room.usda");
    let o = k.ok("comp", json!({"op": "import_3d", "comp": c, "path": room, "values": {"camera": true}}));
    assert_eq!(o["variants"], json!([{"prim": "/Room/Chair", "set": "color", "choices": ["red", "blue"], "chosen": "red"}, {"prim": "/Room/Chair", "set": "size", "choices": ["small", "big"], "chosen": "small"}]), "{o}");
    let n = node(&o["node"]);
    let listed = k.ok("comp", json!({"op": "variants", "comp": c, "node": n}));
    assert_eq!((listed["variants"].clone(), listed["chosen"].clone()), (o["variants"].clone(), json!("")));
    // where the chair stands in the picture: red, then blue
    let chair = [0.21, 0.22, 0.33, 0.42];
    let red = frame(&k, 0.0);
    let before = k.p().comp(c).unwrap().clone();
    let x = k.ok("comp", json!({"op": "variants", "comp": c, "node": n, "set": "color", "choice": "blue"}));
    assert_eq!(x["chosen"], "/Room/Chair{color=blue}");
    assert_eq!(x["variants"][0]["chosen"], "blue");
    assert_eq!(k.p().comp(c).unwrap().find(n).unwrap().params.text("variants"), "/Room/Chair{color=blue}");
    let blue = frame(&k, 0.0);
    let (r, b) = (mean(&red, chair), mean(&blue, chair));
    assert!(r[0] > r[2] * 1.5 && b[2] > b[0] * 1.5, "red {r:?} blue {b:?}");
    // the rest of the picture is the same
    assert!(differ(&red, &blue, [0.6, 0.0, 1.0, 0.3], 0.02).1 < 0.01);
    // another set beside it, and back to the file's own
    k.ok("comp", json!({"op": "variants", "comp": c, "node": n, "set": "size", "choice": "big", "prim": "/Room/Chair"}));
    assert_eq!(k.p().comp(c).unwrap().find(n).unwrap().params.text("variants"), "/Room/Chair{color=blue} /Room/Chair{size=big}");
    // (without a choice: the file's own)
    k.ok("comp", json!({"op": "variants", "comp": c, "node": n, "set": "size"}));
    assert_eq!(k.p().comp(c).unwrap().find(n).unwrap().params.text("variants"), "/Room/Chair{color=blue}");
    k.ok("history", json!({"op": "undo"}));
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(k.p().comp(c).unwrap().find(n).unwrap().params.text("variants"), "/Room/Chair{color=blue}");
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(*k.p().comp(c).unwrap(), before, "one step each");
    assert!(differ(&red, &frame(&k, 0.0), chair, 0.02).1 < 0.01, "undo draws it red again");
    // what is not there
    let e = k.no("comp", json!({"op": "variants", "comp": c, "node": n, "set": "colour", "choice": "blue"}));
    assert!(e.contains("/Room/Chair{color}") && e.contains("/Room/Chair{size}"), "{e}");
    let e = k.no("comp", json!({"op": "variants", "comp": c, "node": n, "set": "color", "choice": "green"}));
    assert!(e.contains("red, blue"), "{e}");
    let e = k.no("comp", json!({"op": "variants", "comp": c, "node": n, "set": "color", "choice": "blue", "prim": "/Room/Ball"}));
    assert!(e.contains("of /Room/Ball"), "{e}");
    let r = node(&o["drawn_by"]);
    assert!(k.no("comp", json!({"op": "variants", "comp": c, "node": r})).contains("kind 3d.model"));
    assert_eq!(*k.p().comp(c).unwrap(), before, "what was refused changed nothing");
    // a node that is added as any other, with its variants
    let a = k.ok("comp", json!({"op": "add", "comp": c, "kind": "3d.model", "values": {"path": room, "variants": "/Room/Chair{color=blue}"}}));
    let v = k.ok("comp", json!({"op": "variants", "comp": c, "node": node(&a["node"])}));
    assert_eq!(v["variants"][0]["chosen"], "blue");
}

/// A scene as a USD file: things that move with their materials, a light, a camera; the file holds them as they are, and drawn again from it the picture
/// is the same.
#[test]
fn a_scene_is_written_and_drawn_again_the_same() {
    let (k, c) = kit("usd-export");
    let add = |kind: &str, v: Value| node(&k.ok("comp", json!({"op": "add", "comp": c, "kind": kind, "values": v}))["node"]);
    let wire = |from: u64, to: u64, port: Value| {
        k.ok("comp", json!({"op": "connect", "comp": c, "from": from, "to": to, "port": port}));
    };
    let red = add("mat.pbr", json!({"color": [0.8, 0.1, 0.1, 1.0], "rough": 30, "metal": 0}));
    let gold = add("mat.pbr", json!({"color": [0.9, 0.7, 0.3, 1.0], "rough": 20, "metal": 100}));
    let cube = add("3d.shape", json!({"shape": "cube", "size": [240, 240, 240], "position": [-250, 0, 0], "turn": [10, 30, 0]}));
    let ball = add("3d.shape", json!({"shape": "sphere", "size": [260, 260, 260], "position": [250, 0, 100]}));
    let floor = add("3d.shape", json!({"shape": "cube", "size": [2000, 40, 2000], "position": [0, 160, 0]}));
    wire(red, cube, json!("material"));
    wire(gold, ball, json!("material"));
    // the cube goes up while the clip plays
    let addr = format!("comp:{c}/{cube}");
    k.ok("keyframe", json!({"op": "add", "target": addr, "param": "position", "at": 0.0, "vec": [-250, 0, 0]}));
    k.ok("keyframe", json!({"op": "add", "target": addr, "param": "position", "at": 1.0, "vec": [-250, -200, 0]}));
    let sun = add("3d.light", json!({"type": "sun", "position": [-400, -700, -500], "target": [0, 0, 0], "intensity": 1.0}));
    let eye = add("3d.camera", json!({"fov": 45, "position": [0, -250, -1400], "turn": [0, -10, 0]}));
    let merge = add("3d.merge", json!({}));
    for (i, t) in [cube, ball, floor, sun, eye].iter().enumerate() {
        wire(*t, merge, json!(i))
    }
    let render = add("3d.render", json!({"samples": 16, "default_light": false}));
    wire(merge, render, json!("scene"));
    k.ok("comp", json!({"op": "connect", "comp": c, "from": render, "to": 0, "port": 0}));
    let before = [frame(&k, 0.0), frame(&k, 0.5)];
    let path = k.dir.join("scene.usda");
    let o = k.ok("comp", json!({"op": "export_3d", "comp": c, "node": render, "path": path, "dur": "1s"}));
    assert_eq!((o["things"].clone(), o["lights"].clone(), o["camera"].clone(), o["frames"].clone()), (json!(3), json!(1), json!(true), json!(24)), "{o}");
    assert!(o.get("warnings").is_none(), "{o}");
    // what the file holds
    let a = read::load(&path).unwrap();
    assert!(a.notes.is_empty(), "{:?}", a.notes);
    // (colours of materials are what their swatches mean as light)
    let lin = |v: f64| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    let s = a.surfaces.iter().find(|s| (s.color[0] - lin(0.8)).abs() < 1e-3 && (s.color[1] - lin(0.1)).abs() < 1e-3).unwrap_or_else(|| panic!("the red surface: {:?}", a.surfaces));
    assert!((s.rough - 0.3).abs() < 1e-3 && s.metal == 0.0 && (s.ior - 1.5).abs() < 1e-3, "{s:?}");
    assert!(a.surfaces.iter().any(|s| s.metal == 1.0 && (s.rough - 0.2).abs() < 1e-3));
    assert!(a.parts.iter().any(|p| p.light.as_ref().is_some_and(|l| l.kind == read::LampKind::Sun)));
    let cam = a.parts.iter().find_map(|p| p.camera.clone()).unwrap();
    assert!((cam.fov - 45.0).abs() < 1e-3, "{cam:?}");
    assert!(a.moves() && (a.length - 23.0 / 24.0).abs() < 1e-9, "{}", a.length);
    // drawn again from the file, alone, with its camera and its light
    k.ok("comp", json!({"op": "remove", "comp": c, "nodes": [merge, cube, ball, floor, sun, eye, red, gold]}));
    let i = k.ok("comp", json!({"op": "import_3d", "comp": c, "path": path, "values": {"fit": 0, "unit": 100, "camera": true, "lights": true}}));
    assert_eq!(node(&i["drawn_by"]), render);
    for (t, b) in [0.0, 0.5].iter().zip(&before) {
        let again = frame(&k, *t);
        let (m, far) = differ(b, &again, [0.0, 0.0, 1.0, 1.0], 0.04);
        assert!(m < 0.004 && far < 0.003, "at {t}: {m:.4} in the mean, {:.2} % more than 4 %", far * 100.0);
    }
    // what cannot be
    assert!(k.no("comp", json!({"op": "export_3d", "comp": c, "node": render, "path": k.dir.join("x.gltf")})).contains("usda"));
    // what is there is not written over without a word; what the project uses not at all
    assert!(k.no("comp", json!({"op": "export_3d", "comp": c, "node": render, "path": path, "overwrite": true})).contains("uses it"));
    let other = k.dir.join("again.usda");
    k.ok("comp", json!({"op": "export_3d", "comp": c, "node": render, "path": other, "dur": "2f"}));
    assert!(k.no("comp", json!({"op": "export_3d", "comp": c, "node": render, "path": other})).contains("overwrite"));
}

/// "Export": pictures on surfaces go along, in a folder beside the file, as they are drawn (also those that a network of MaterialX computes); drawn again from the files alone the
/// scene is the same picture. Nothing that lies there is written over.
#[test]
fn pictures_on_surfaces_are_written_with_the_scene() {
    let (k, c) = kit("usd-pictures");
    // a wall of two halves: a picture as it is, and one that nodes compute; both tiled
    let d = k.dir.join("in");
    std::fs::create_dir_all(&d).unwrap();
    let (w, h) = (64u32, 64u32);
    let px = (0..w * h).map(|i| [((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32, if (i % w / 8 + i / w / 8) % 2 == 0 { 0.8 } else { 0.2 }, 1.0]).collect();
    std::fs::write(d.join("p.png"), pn_media::encode_image(&Img { w, h, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap()).unwrap();
    std::fs::write(
        d.join("m.mtlx"),
        r#"<?xml version="1.0"?><materialx version="1.38">
        <tiledimage name="p" type="color3"><input name="file" type="filename" value="p.png" /><input name="uvtiling" type="vector2" value="2, 2" /></tiledimage>
        <multiply name="half" type="color3"><input name="in1" type="color3" nodename="p" /><input name="in2" type="color3" value="1, 0.25, 0.5" /></multiply>
        <extract name="one" type="float"><input name="in" type="color3" nodename="p" /><input name="index" type="integer" value="2" /></extract>
        <standard_surface name="A" type="surfaceshader"><input name="base_color" type="color3" nodename="p" /><input name="specular" type="float" value="0" /></standard_surface>
        <standard_surface name="B" type="surfaceshader"><input name="base_color" type="color3" nodename="half" /><input name="specular_roughness" type="float" nodename="one" /></standard_surface>
        <surfacematerial name="Plain" type="material"><input name="surfaceshader" type="surfaceshader" nodename="A" /></surfacematerial>
        <surfacematerial name="Computed" type="material"><input name="surfaceshader" type="surfaceshader" nodename="B" /></surfacematerial></materialx>"#,
    )
    .unwrap();
    let wall = |name: &str, x: f64, m: &str| format!("    def Mesh \"{name}\"\n    {{\n        point3f[] points = [({x}, -1, 0), ({}, -1, 0), ({}, 1, 0), ({x}, 1, 0)]\n        int[] faceVertexCounts = [4]\n        int[] faceVertexIndices = [0, 1, 2, 3]\n        texCoord2f[] primvars:st = [(0, 0), (1, 0), (1, 1), (0, 1)] (interpolation = \"vertex\")\n        uniform token subdivisionScheme = \"none\"\n        rel material:binding = </W/{m}>\n    }}\n", x + 1.6, x + 1.6);
    std::fs::write(
        d.join("wall.usda"),
        format!("#usda 1.0\n(\n    defaultPrim = \"W\"\n    metersPerUnit = 1\n    upAxis = \"Y\"\n)\ndef Xform \"W\"\n{{\n{}{}    def Material \"Plain\" (references = @m.mtlx@</MaterialX/Materials/Plain>) {{}}\n    def Material \"Computed\" (references = @m.mtlx@</MaterialX/Materials/Computed>) {{}}\n    def DistantLight \"Sun\"\n    {{\n        float inputs:intensity = 3\n        bool inputs:shadow:enable = false\n    }}\n    def Camera \"Eye\"\n    {{\n        float focalLength = 22\n        float verticalAperture = 15.2908\n        float horizontalAperture = 27.1836\n        double3 xformOp:translate = (0, 0, 3.2)\n        uniform token[] xformOpOrder = [\"xformOp:translate\"]\n    }}\n}}\n", wall("Left", -1.7, "Plain"), wall("Right", 0.1, "Computed")),
    )
    .unwrap();
    let o = k.ok("comp", json!({"op": "import_3d", "comp": c, "path": d.join("wall.usda"), "values": {"fit": 0, "unit": 100, "camera": true, "lights": true}}));
    let (model, render) = (node(&o["node"]), node(&o["drawn_by"]));
    k.ok("param_set", json!({"target": format!("comp:{c}/{render}"), "values": {"samples": 64, "default_light": false}}));
    let before = frame(&k, 0.0);
    // the picture is there, two by two on either wall: red grows to the right in each of them; the green of the right one is a quarter (of light)
    let m = |x: f64, y: f64| mean(&before, [x, y, x + 0.02, y + 0.03]);
    assert!(m(0.23, 0.3)[0] > m(0.1, 0.3)[0] + 0.3 && m(0.43, 0.3)[0] > m(0.3, 0.3)[0] + 0.3, "{:?} {:?}", m(0.1, 0.3), m(0.23, 0.3));
    let (a, b) = (m(0.38, 0.4), m(0.38 + 0.456, 0.4));
    assert!(a[1] > 1.6 * b[1] && (a[0] - b[0]).abs() < 0.15, "{a:?} {b:?}");
    let out = k.dir.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let path = out.join("wall.usda");
    let o = k.ok("comp", json!({"op": "export_3d", "comp": c, "node": render, "path": path, "dur": "1f"}));
    let files: Vec<PathBuf> = o["pictures"].as_array().unwrap_or_else(|| panic!("{o}")).iter().map(|x| PathBuf::from(x.as_str().unwrap())).collect();
    assert_eq!(files.len(), 3, "{o}");
    assert!(files.iter().all(|f| f.is_file() && f.parent() == Some(&*out.join("wall_pictures"))), "{files:?}");
    assert!(!o["warnings"].to_string().contains("pictures"), "{o}");
    // the files alone, elsewhere, without those that they were made of
    let there = k.dir.join("elsewhere");
    std::fs::rename(&out, &there).unwrap();
    let a = read::load(&there.join("wall.usda")).unwrap();
    assert!(a.pictures.len() == 3 && a.pictures.iter().all(|p| matches!(p, read::Source::File(f) if f.starts_with(&there))), "{:?} {:?}", a.pictures, a.notes);
    k.ok("comp", json!({"op": "remove", "comp": c, "nodes": [model]}));
    k.ok("comp", json!({"op": "import_3d", "comp": c, "path": there.join("wall.usda"), "values": {"fit": 0, "unit": 100, "camera": true, "lights": true}}));
    let again = frame(&k, 0.0);
    let (d, far) = differ(&before, &again, [0.0, 0.0, 1.0, 1.0], 0.04);
    assert!(d < 0.004 && far < 0.004, "{d:.4} in the mean, {:.2} % more than 4 %", far * 100.0);
    // once more, over it: the pictures are the same ones, and stay; a file of somebody in that folder too
    let p = k.dir.join("more.usda");
    k.ok("comp", json!({"op": "export_3d", "comp": c, "node": render, "path": p, "dur": "1f"}));
    let mine = k.dir.join("more_pictures/mine.png");
    std::fs::write(&mine, b"mine").unwrap();
    let all = |d: &Path| std::fs::read_dir(d).unwrap().flatten().map(|e| (e.file_name(), e.metadata().unwrap().modified().unwrap())).collect::<std::collections::BTreeMap<_, _>>();
    let was = all(&k.dir.join("more_pictures"));
    k.ok("comp", json!({"op": "export_3d", "comp": c, "node": render, "path": p, "dur": "1f", "overwrite": true}));
    assert_eq!(all(&k.dir.join("more_pictures")), was);
}
