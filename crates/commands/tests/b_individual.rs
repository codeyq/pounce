//! A file for every clip (out-individual): flat or graded, in the size and rate of the timeline or of the source, under names of their own. Pictures are
//! written: the encoder is not used.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

/// Pictures whose grey says which they are: `v0` and 0.01 more each.
fn run(k: &Kit, name: &str, n: usize, rate: &str, (w, h): (u32, u32), v0: f32) -> String {
    let d = k.dir.join(name);
    std::fs::create_dir_all(&d).unwrap();
    for i in 0..n {
        let v = v0 + i as f32 * 0.01;
        pn_media::save_image(&d.join(format!("{name}.{i:04}.exr")), &pn_media::Image { w, h, px: vec![[v, v, v, 1.0]; (w * h) as usize], color_space: "linear-rec709".into() }, pn_media::ImageFormat::Exr, 1.0).unwrap();
    }
    k.ok("media_import", json!({"paths": [d.join(format!("{name}.0000.exr"))], "as_sequence": true, "rate": rate}))["imported"][0]["id"].as_str().unwrap().to_string()
}
/// What was written: the files of each name, in order, as (size, grey).
fn written(d: &Path) -> BTreeMap<String, Vec<((u32, u32), f32)>> {
    let mut names: Vec<String> = std::fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".exr")).collect();
    names.sort();
    let mut out: BTreeMap<String, Vec<((u32, u32), f32)>> = BTreeMap::new();
    for n in names {
        let stem = n.rsplit_once('.').unwrap().0.rsplit_once('.').unwrap().0.to_string();
        let i = pn_media::load_image(&d.join(&n)).unwrap();
        out.entry(stem).or_default().push(((i.w, i.h), i.px[i.px.len() / 2 + i.w as usize / 2][1]));
    }
    out
}
fn film(name: &str) -> (Kit, [String; 2]) {
    let k = empty(name);
    let mut p = Project::default();
    (p.color.working, p.color.output, p.color.drt) = ("linear-rec709".into(), "linear-rec709".into(), "none".into());
    p.active_sequence = edit::new_sequence(&mut p, "T", FrameRate::new(25, 1), 64, 36, 1, 1).unwrap();
    k.app.engine.doc.reset(p);
    let (a, b) = (run(&k, "A", 20, "25", (64, 36), 0.1), run(&k, "B", 40, "50", (96, 54), 0.4));
    (k, [a, b])
}
fn write(k: &Kit, set: Value) -> BTreeMap<String, Vec<((u32, u32), f32)>> {
    let d = k.dir.join("out");
    let _ = std::fs::remove_dir_all(&d);
    let mut s = json!({"kind": "image_sequence", "image_format": "exr", "mode": "individual", "color_space": "linear-rec709"});
    let pattern = set["pattern"].as_str().unwrap_or("{source}").to_string();
    s.as_object_mut().unwrap().extend(set.as_object().unwrap().iter().filter(|x| x.0 != "pattern").map(|x| (x.0.clone(), x.1.clone())));
    let j = k.ok("render", json!({"op": "add", "path": d.join(format!("{pattern}.exr")), "settings": s}));
    let r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
    assert_eq!(r["state"], "done", "{r}");
    let w = written(&d);
    assert_eq!(r["frames_done"].as_u64(), Some(w.values().map(|v| v.len() as u64).sum()), "{r}");
    w
}
#[track_caller]
fn greys(got: &[((u32, u32), f32)], size: (u32, u32), want: impl Iterator<Item = f32>, what: &str) {
    let want: Vec<f32> = want.collect();
    assert_eq!(got.len(), want.len(), "{what}: {got:?}");
    for (i, (g, w)) in got.iter().zip(&want).enumerate() {
        assert!(g.0 == size && (g.1 - w).abs() < 0.002, "{what}: frame {i} is {g:?} instead of {size:?} {w}");
    }
}
#[test]
fn flat_graded_size_rate_and_handles() {
    let (k, [a, b]) = film("b-individual");
    let mut clips = vec![];
    // A 5..10 and B 10..20 of its own 50 a second
    for (m, i, o) in [(&a, 5.0 / 25.0, 10.0 / 25.0), (&b, 10.0 / 50.0, 20.0 / 50.0)] {
        clips.push(k.ok("place", json!({"source": {"media": m, "in": i, "out": o}, "mode": "append"}))["video"][0].as_str().unwrap().to_string());
    }
    // a stop more light on A
    let n = k.ok("grade_node", json!({"op": "add", "clip": clips[0]}))["node"].as_u64().unwrap();
    k.ok("param_set", json!({"target": format!("node:{}/{n}", &clips[0][5..]), "values": {"exposure": 1.0}}));
    let of_a = |f: usize| 0.1 + f as f32 * 0.01;
    let of_b = |f: usize| 0.4 + f as f32 * 0.01;
    // graded, at the size and rate of the timeline: every second picture of B, five of both
    let w = write(&k, json!({}));
    assert_eq!(w.keys().collect::<Vec<_>>(), ["A.0000-0019", "B.0000-0039"], "named after their sources");
    greys(&w["A.0000-0019"], (64, 36), (5..10).map(|f| of_a(f) * 2.0), "A, graded");
    greys(&w["B.0000-0039"], (64, 36), (0..5).map(|f| of_b(10 + f * 2)), "B");
    // flat: what the source has
    let w = write(&k, json!({"bypass_grades": true}));
    greys(&w["A.0000-0019"], (64, 36), (5..10).map(of_a), "A, flat");
    // size and rate of the source: every picture of B in its own size
    let w = write(&k, json!({"source_size": true}));
    greys(&w["A.0000-0019"], (64, 36), (5..10).map(|f| of_a(f) * 2.0), "A");
    greys(&w["B.0000-0039"], (96, 54), (10..20).map(of_b), "B, as it was recorded");
    // handles, flat, as far as there are any: A from 2 (3 before) to 13, B from 6 to 24
    let w = write(&k, json!({"source_size": true, "handles": 3, "bypass_grades": true}));
    greys(&w["A.0000-0019"], (64, 36), (2..13).map(of_a), "A with handles");
    greys(&w["B.0000-0039"], (96, 54), (7..23).map(of_b), "B with handles");
    let w = write(&k, json!({"handles": 100, "bypass_grades": true}));
    greys(&w["A.0000-0019"], (64, 36), (0..20).map(of_a), "all of A");
    // played backwards, what lies before it is what comes after it in the source
    k.ok("param_set", json!({"target": clips[0], "values": {"reverse": true}}));
    let w = write(&k, json!({"handles": 100, "bypass_grades": true}));
    greys(&w["A.0000-0019"], (64, 36), (0..20).rev().map(of_a), "all of A, backwards");
    k.ok("param_set", json!({"target": clips[0], "values": {"reverse": false}}));
    // a clip that lies half in the range is whole; one that is off is not written
    k.ok("edit", json!({"op": "disable", "clips": [clips[1]]}));
    let w = write(&k, json!({"bypass_grades": true}));
    assert_eq!(w.keys().collect::<Vec<_>>(), ["A.0000-0019"]);
}
/// Names: every clip has one of its own, whatever the pattern.
#[test]
fn every_name_is_one_file() {
    let (k, [a, b]) = film("b-individual-names");
    for (m, i, name) in [(&a, 0.0, "Wide"), (&a, 0.2, "Wide"), (&b, 0.0, "wide"), (&b, 0.2, "Close/up: 1"), (&a, 0.4, "Wide")] {
        let c = k.ok("place", json!({"source": {"media": m, "in": i, "out": i + 0.08}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
        k.ok("param_set", json!({"target": c, "values": {"name": name}}));
    }
    let names = |p: &str| write(&k, json!({"pattern": p})).keys().cloned().collect::<Vec<_>>();
    assert_eq!(names("{clip}"), ["Close_up_ 1", "Wide", "Wide 2", "Wide 4", "wide 3"]);
    assert_eq!(names("{source}"), ["A.0000-0019", "A.0000-0019 2", "A.0000-0019 3", "B.0000-0039", "B.0000-0039 2"]);
    assert_eq!(names("{n} {clip}"), ["001 Wide", "002 Wide", "003 wide", "004 Close_up_ 1", "005 Wide"]);
    // the plan says the same names before anything is written
    let p = k.app.project();
    let s = p.active().unwrap().clone();
    let set = pn_engine::export::ExportSettings { mode: pn_engine::export::Mode::Individual, ..Default::default() };
    let plan: Vec<String> = pn_engine::export::individual::parts(&p, &s, (0, s.frame_count()), &set, "{n} {clip}").into_iter().map(|x| x.name).collect();
    assert_eq!(plan, ["001 Wide", "002 Wide", "003 wide", "004 Close_up_ 1", "005 Wide"]);
}
