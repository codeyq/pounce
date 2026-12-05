//! comp-io: a shot folder for a compositor elsewhere (plates of OpenEXR whose colour space every file and an OpenColorIO configuration name), versions that come back
//! into it replace the plate by themselves; loaders of files and savers in compositions, one picture of them for an editor of pictures. Pictures are written and
//! read: the encoder is not used.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::RenderOpts;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn exr(f: &Path, (w, h): (u32, u32), v: f32, space: &str) {
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    pn_media::save_image(f, &pn_media::Image { w, h, px: vec![[v, v, v, 1.0]; (w * h) as usize], color_space: space.into() }, pn_media::ImageFormat::Exr, 1.0).unwrap();
}
/// Pictures whose grey says which they are: `v0` and 0.01 more each.
fn recording(k: &Kit, name: &str, n: usize, v0: f32) -> String {
    let d = k.dir.join(name);
    for i in 0..n {
        exr(&d.join(format!("{name}.{i:04}.exr")), (64, 36), v0 + i as f32 * 0.01, "linear-rec709");
    }
    k.ok("media_import", json!({"paths": [d.join(format!("{name}.0000.exr"))], "as_sequence": true, "rate": "25"}))["imported"][0]["id"].as_str().unwrap().to_string()
}
/// A recording of 60 frames and a cut of two shots of it: 10..20, 30..36.
fn film(name: &str) -> (Kit, Vec<String>, String) {
    let k = empty(name);
    let mut p = Project::default();
    (p.color.working, p.color.output, p.color.drt) = ("linear-rec709".into(), "linear-rec709".into(), "none".into());
    p.active_sequence = edit::new_sequence(&mut p, "T", FrameRate::new(25, 1), 64, 36, 1, 1).unwrap();
    k.app.engine.doc.reset(p);
    let a = recording(&k, "A", 60, 0.1);
    let mut clips = vec![];
    for (i, o) in [(10.0 / 25.0, 20.0 / 25.0), (30.0 / 25.0, 36.0 / 25.0)] {
        clips.push(k.ok("place", json!({"source": {"media": a, "in": i, "out": o}, "mode": "append"}))["video"][0].as_str().unwrap().to_string());
    }
    (k, clips, a)
}
fn grey(f: usize) -> f32 {
    0.1 + f as f32 * 0.01
}
/// The grey of frames of the timeline.
fn greys(k: &Kit, frames: std::ops::Range<i64>) -> Vec<f32> {
    let p = k.p();
    let s = p.active().unwrap().clone();
    frames
        .map(|f| {
            let i = pn_gpu::autorelease(|| k.app.engine.render_frame(&s, s.rate.from_frame(f), &RenderOpts::new(64, 36))).unwrap();
            i.px[(i.w * (i.h / 2) + i.w / 2) as usize][1]
        })
        .collect()
}
#[track_caller]
fn near(got: &[f32], want: &[f32], what: &str) {
    assert!(got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.002), "{what}: {got:?}, {want:?}");
}
/// The text of a string attribute of an OpenEXR file.
fn said(f: &Path, name: &str) -> Option<String> {
    let d = std::fs::read(f).unwrap();
    let key = format!("{name}\0string\0");
    let i = d.windows(key.len()).position(|w| w == key.as_bytes())? + key.len();
    let n = u32::from_le_bytes(d[i..i + 4].try_into().unwrap()) as usize;
    Some(String::from_utf8_lossy(&d[i + 4..i + 4 + n]).into_owned())
}
/// The primaries and white of an OpenEXR file (chromaticities).
fn primaries(f: &Path) -> Option<[f32; 8]> {
    let d = std::fs::read(f).unwrap();
    let key = b"chromaticities\0chromaticities\0";
    let i = d.windows(key.len()).position(|w| w == key)? + key.len() + 4;
    Some(std::array::from_fn(|k| f32::from_le_bytes(d[i + k * 4..i + k * 4 + 4].try_into().unwrap())))
}
fn sorted(d: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(d).unwrap().map(|e| e.unwrap().path()).collect();
    v.sort();
    v
}
#[test]
fn a_shot_folder_is_what_a_compositor_reads() {
    let (k, clips, _) = film("b-comp-io-folder");
    let out = k.dir.join("out");
    // shots are named first
    let e = k.no("interchange", json!({"op": "export", "format": "vfx", "path": out}));
    assert!(e.contains("name of its own"), "{e}");
    assert!(!out.join("config.ocio").exists());
    k.ok("vfx", json!({"op": "name", "clips": clips}));
    let e = k.no("interchange", json!({"op": "export", "format": "vfx", "path": out, "embed": true}));
    assert!(e.contains("does not take embed"), "{e}");
    let o = k.ok("interchange", json!({"op": "export", "format": "vfx", "path": out, "handles": "4f"}));
    assert_eq!(o["shots"].as_array().unwrap().len(), 2, "{o}");
    // the configuration is the one of OpenColorIO, and knows what the plates are
    let text = std::fs::read_to_string(out.join("config.ocio")).unwrap();
    assert_eq!(text, pn_color::ocio::configs::named("cg-config-v1.0.0_aces-v1.3_ocio-v2.1").unwrap().1);
    let cfg = pn_color::ocio::Config::parse(&text, &out).unwrap();
    assert!(cfg.space("ACES2065-1").is_some() && text.contains("- !<Rule> {name: Default, colorspace: ACES2065-1}"));
    // every frame of the shot and its handles, numbered from 1001, in ACES2065-1 with its name and primaries
    for (shot, first, frames) in [("SH0010", 10 - 4, 10 + 8), ("SH0020", 30 - 4, 6 + 8)] {
        let files = sorted(&out.join(shot).join("plate"));
        assert_eq!(files.len(), frames, "{shot}");
        assert_eq!(files[0].file_name().unwrap().to_string_lossy(), format!("{shot}_plate.1001.exr"));
        assert_eq!(said(&files[0], "pounceColorSpace").as_deref(), Some("aces2065-1"));
        let ap0 = primaries(&files[0]).unwrap();
        assert!((ap0[0] - 0.7347).abs() < 1e-4 && (ap0[1] - 0.2653).abs() < 1e-4 && (ap0[6] - 0.32168).abs() < 1e-4, "{ap0:?}");
        // a grey is a grey in either light
        for (i, f) in files.iter().enumerate() {
            let img = pn_media::load_image(f).unwrap();
            let c = img.px[(img.w * (img.h / 2) + img.w / 2) as usize];
            assert!((c[1] - grey(first + i)).abs() < 2e-3 && (c[0] - c[2]).abs() < 2e-3, "{shot} {i}: {c:?} not {}", grey(first + i));
        }
        let s: Value = serde_json::from_slice(&std::fs::read(out.join(shot).join(format!("{shot}.json"))).unwrap()).unwrap();
        assert_eq!((s["frames"].clone(), s["cut"].clone(), s["colour_space"].clone()), (json!([1001, 1000 + frames]), json!([1005, 1000 + frames - 4]), json!("ACES2065-1")), "{s}");
        assert!(out.join(shot).join("renders").is_dir());
    }
    // its renders are watched, and nothing of them goes into the pool
    let w = k.app.engine.watched.folders();
    assert!(w.iter().filter(|f| f.returns && f.path.ends_with("renders")).count() == 2, "{:?}", w.iter().map(|f| &f.path).collect::<Vec<_>>());
    // written again only when that is said
    let e = k.no("interchange", json!({"op": "export", "format": "vfx", "path": out}));
    assert!(e.contains("exist") || e.contains("replace") || e.contains("there"), "{e}");
}
/// The words of a shot say the timecode of its first and its last frame: that of the recording, handles counted.
#[test]
fn the_timecode_of_a_plate() {
    let (k, clips, a) = film("comp-io-tc");
    let mut p = Project::clone(&k.p());
    let m = p.media.get_mut(&a[6..].parse().unwrap()).map(std::sync::Arc::make_mut).unwrap();
    (m.info.start_tc, m.info.tc_rate) = (Some(90_000), Some(FrameRate::new(25, 1)));
    k.app.engine.doc.reset(p);
    k.ok("vfx", json!({"op": "name", "clips": clips}));
    let out = k.dir.join("out");
    k.ok("interchange", json!({"op": "export", "format": "vfx", "path": out, "handles": "4f"}));
    let s: Value = serde_json::from_slice(&std::fs::read(out.join("SH0010/SH0010.json")).unwrap()).unwrap();
    assert_eq!((&s["timecode"], &s["frames"]), (&json!(["01:00:00:06", "01:00:00:23"]), &json!([1001, 1018])), "{s}");
}
/// A version of a shot: as many frames as its plate, the grey of the version and frame.
fn version(dir: &Path, file: &str, n: usize, v0: f32) {
    for i in 0..n {
        exr(&dir.join(format!("{file}.{:04}.exr", 1001 + i)), (64, 36), v0 + i as f32 * 0.002, "aces2065-1");
    }
}
fn polled(k: &Kit) {
    let t = Instant::now();
    for s in [0, 5, 10] {
        pn_gpu::autorelease(|| pn_engine::watched::poll(&k.app.engine, t + Duration::from_secs(s), pn_engine::watched::REST));
    }
}
#[test]
fn a_rendered_version_replaces_the_plate_by_itself() {
    let (k, clips, _) = film("b-comp-io-back");
    k.ok("vfx", json!({"op": "name", "clips": clips}));
    let out = k.dir.join("out");
    k.ok("interchange", json!({"op": "export", "format": "vfx", "path": out, "handles": "4f"}));
    let was = greys(&k, 0..16);
    near(&was, &(0..16).map(|f| if f < 10 { grey(10 + f) } else { grey(30 + f - 10) }).collect::<Vec<_>>(), "the cut");
    let renders = out.join("SH0010").join("renders");
    // one that is not whole yet is not placed; the plate stays
    version(&renders, "SH0010_comp_v002", 5, 0.5);
    polled(&k);
    near(&greys(&k, 0..16), &was, "a part of a version");
    let pool = k.p().media.len();
    version(&renders, "SH0010_comp_v002", 18, 0.5);
    polled(&k);
    let by = |v0: f32| -> Vec<f32> {
        let mut v: Vec<f32> = (0..10).map(|f| v0 + (4 + f) as f32 * 0.002).collect();
        v.extend(&was[10..]);
        v
    };
    near(&greys(&k, 0..16), &by(0.5), "the render, frame for frame where the plate stood");
    assert_eq!(k.p().media.len(), pool + 1, "the version alone came into the pool");
    // a next one replaces it by itself; one step back is the one before
    version(&renders, "SH0010_comp_v003", 18, 0.7);
    polled(&k);
    near(&greys(&k, 0..16), &by(0.7), "the next render");
    k.app.engine.doc.undo();
    near(&greys(&k, 0..16), &by(0.5), "undone");
    // a version of the other shot is placed on it
    version(&out.join("SH0020").join("renders"), "SH0020_comp_v001", 14, 0.3);
    polled(&k);
    let mut want = by(0.5);
    want[10..].copy_from_slice(&(0..6).map(|f| 0.3 + (4 + f) as f32 * 0.002).collect::<Vec<_>>());
    near(&greys(&k, 0..16), &want, "the second shot");
}
/// The renders that are watched as returns.
fn returns(k: &Kit) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = k.app.engine.watched.folders().into_iter().filter(|f| f.returns).map(|f| f.path).collect();
    v.sort();
    v
}
/// The shot folders of a project are its own: the export names them in the step of its plates, which one undo takes away; they are watched while it is open
/// and again when it is opened.
#[test]
fn shot_folders_are_watched_again_when_their_project_is_opened() {
    let (k, clips, _) = film("b-comp-io-again");
    k.ok("vfx", json!({"op": "name", "clips": clips}));
    let out = k.dir.join("out");
    let both = vec![out.join("SH0010").join("renders"), out.join("SH0020").join("renders")];
    let timelines = k.p().sequences.len();
    k.ok("interchange", json!({"op": "export", "format": "vfx", "path": out, "handles": "4f"}));
    assert_eq!(k.p().folders.shots, vec![out.to_string_lossy().to_string()]);
    assert_eq!(returns(&k), both);
    // one step: the plates and the folder
    k.app.engine.doc.undo();
    assert_eq!((k.p().folders.shots.len(), k.p().sequences.len()), (0, timelines));
    assert_eq!(returns(&k), Vec::<PathBuf>::new(), "a folder that the project does not name is not watched");
    k.app.engine.doc.redo();
    assert_eq!(returns(&k), both);
    let file = k.dir.join("film.pounce");
    k.ok("project", json!({"op": "save_as", "path": file}));
    assert!(std::fs::read_to_string(&file).unwrap().contains("\"shots\""), "the file names it");
    let was = greys(&k, 0..16);
    // another project: none of them; what comes meanwhile is placed when it is opened again
    k.ok("project", json!({"op": "new", "name": "n", "discard": true}));
    assert_eq!(returns(&k), Vec::<PathBuf>::new());
    version(&both[0], "SH0010_comp_v002", 18, 0.5);
    k.ok("project", json!({"op": "open", "path": file}));
    assert_eq!(returns(&k), both);
    polled(&k);
    let mut want: Vec<f32> = (0..10).map(|f| 0.5 + (4 + f) as f32 * 0.002).collect();
    want.extend(&was[10..]);
    near(&greys(&k, 0..16), &want, "a version that came while the project was closed");
    let steps = k.app.engine.doc.history().len();
    polled(&k);
    assert_eq!(k.app.engine.doc.history().len(), steps, "it is placed once");
    // and what comes now
    version(&both[1], "SH0020_comp_v001", 14, 0.3);
    polled(&k);
    want[10..].copy_from_slice(&(0..6).map(|f| 0.3 + (4 + f) as f32 * 0.002).collect::<Vec<_>>());
    near(&greys(&k, 0..16), &want, "a version after the project was opened again");
}
#[test]
fn files_in_and_out_of_a_composition() {
    let (k, clips, a) = film("b-comp-io-nodes");
    // a loader of a file: the file comes into the pool with it, in one step; one that is there is used
    let comp = k.ok("comp", json!({"op": "create", "name": "C"}))["comp"].as_str().unwrap().to_string();
    let pool = k.p().media.len();
    let f = k.dir.join("still.exr");
    exr(&f, (64, 36), 0.42, "linear-rec709");
    let n = k.ok("comp", json!({"op": "add", "comp": comp, "kind": "media", "path": f}))["node"].as_str().unwrap().to_string();
    let p = k.p();
    let id: Id = comp[5..].parse().unwrap();
    let node = p.comp(id).unwrap().find(n.rsplit('/').next().unwrap().parse().unwrap()).unwrap().clone();
    assert!(node.media != 0 && Path::new(&p.media[&node.media].path) == f && p.media.len() == pool + 1);
    k.app.engine.doc.undo();
    assert!(k.p().media.len() == pool && k.p().comp(id).unwrap().nodes.len() == 0, "one step");
    let rec = k.p().media.values().find(|m| m.path.contains("A.0000")).unwrap().path.clone();
    k.ok("comp", json!({"op": "add", "comp": comp, "kind": "media", "path": rec}));
    assert_eq!(k.p().media.len(), pool, "{a} is used");
    let e = k.no("comp", json!({"op": "add", "comp": comp, "kind": "blur", "path": f}));
    assert!(e.contains("path is of a loader"), "{e}");
    // a saver writes what comes into it, frame by frame, from its first number
    let c = k.ok("comp", json!({"op": "create", "clips": [clips[0]]}))["comp"].as_str().unwrap().to_string();
    let e = k.no("comp", json!({"op": "write", "comp": c}));
    assert!(e.contains("no saver"), "{e}");
    let g = k.p().comp(c[5..].parse().unwrap()).unwrap().clone();
    let loader = g.nodes.iter().find(|n| n.kind == "media").unwrap().id;
    let s = k.ok("comp", json!({"op": "add", "comp": c, "kind": "saver", "after": loader}))["node"].as_str().unwrap().to_string();
    let e = k.no("comp", json!({"op": "write", "comp": c}));
    assert!(e.contains("has no file"), "{e}");
    let set = |v: Value| k.ok("param_set", json!({"target": s, "values": v}));
    set(json!({"path": k.dir.join("w/sh_comp.####.exr"), "first": 1001}));
    std::fs::create_dir_all(k.dir.join("w")).unwrap();
    let o = k.ok("comp", json!({"op": "write", "comp": c}));
    assert_eq!(o["written"][0]["files"], 10, "{o}");
    let files = sorted(&k.dir.join("w"));
    assert_eq!(files.iter().map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>(), (1001..1011).map(|n| format!("sh_comp.{n}.exr")).collect::<Vec<_>>());
    for (i, f) in files.iter().enumerate() {
        let img = pn_media::load_image(f).unwrap();
        assert!((img.px[0][1] - grey(10 + i)).abs() < 2e-3, "{i}: {:?}", img.px[0]);
    }
    assert_eq!(said(&files[0], "pounceColorSpace").as_deref(), Some("linear-rec709"));
    // a picture for an editor of pictures: the moment alone, in its format and space
    set(json!({"path": k.dir.join("w/frame.tif"), "format": "tiff16", "space": "srgb"}));
    let o = k.ok("comp", json!({"op": "write", "comp": c, "at": 0.2}));
    assert!(o["written"][0]["files"] == 1 && o["written"][0]["space"] == "srgb", "{o}");
    let img = pn_media::load_image(&k.dir.join("w/frame.1006.tif")).unwrap();
    let want = pn_color::Transfer::Srgb.encode(grey(15) as f64) as f32;
    assert!((img.px[0][1] - want).abs() < 2e-3, "{:?} not {want}", img.px[0]);
    let e = k.no("comp", json!({"op": "write", "comp": c, "at": 0.2, "node": s.rsplit('/').next().unwrap().parse::<u64>().unwrap() + 100}));
    assert!(e.contains("no node"), "{e}");
}
