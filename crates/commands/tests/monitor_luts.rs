//! cm-monitor-lut: LUTs of the viewers, of the clean feed and of the scopes are settings of a project. Nothing that is rendered, saved or handed to an agent
//! is another for them; they go with a project as its other LUTs do. (That each is on its own surface alone: views `displays::a_lut_is_on_its_surface_alone`.)
mod common;
use common::*;
use pn_model::*;
use serde_json::{Value, json};

fn cube(k: &Kit, name: &str) -> String {
    let f = k.dir.join(name);
    let mut l = pn_color::Lut::identity(2);
    l.table.iter_mut().for_each(|v| *v = [1.0 - v[0], v[2], v[1] * 0.5]);
    std::fs::write(&f, l.to_cube()).unwrap();
    f.to_string_lossy().into()
}
fn film(k: &Kit) {
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
    for c in [[0.5, 0.3, 0.2, 1.0], [0.1, 0.6, 0.9, 1.0]] {
        k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "0.2s", "params": {"color": c}}, "mode": "append"}));
    }
}
/// What a render of pictures writes, by name.
fn rendered(k: &Kit, n: usize) -> Vec<(String, Vec<u8>)> {
    let d = k.dir.join(format!("out{n}"));
    let j = k.ok("render", json!({"op": "add", "path": d.join("f.png"), "settings": {"kind": "image_sequence", "image_format": "png16"}}));
    let r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
    assert_eq!(r["state"], "done", "{r}");
    let mut v: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "png")).map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap())).collect();
    v.sort();
    assert_eq!(v.len(), 10);
    v
}
/// A frame, its file, the numbers of the scopes, a still, a clip's LUT: what agents and files get.
fn others(k: &Kit, n: usize) -> Vec<Value> {
    let f = k.dir.join(format!("frame{n}.png"));
    k.ok("frame_save", json!({"op": "frame", "path": f, "at": "0.04s"}));
    let o = k.ok("scope_read", json!({"at": "0.04s"}))["frames"][0].clone();
    let pixels = k.ok("frame_get", json!({"op": "pixel", "at": "0.04s", "xy": [32, 18]}))["pixels"].clone();
    assert!(o["stats"].is_object() && pixels[0]["rgb"].is_array(), "nothing to compare: {o} {pixels}");
    vec![json!(std::fs::read(&f).unwrap()), o["stats"].clone(), pixels]
}
#[test]
fn nothing_that_is_rendered_is_another() {
    let k = empty("monitor-luts");
    film(&k);
    let (a, b) = (cube(&k, "a.cube"), cube(&k, "b.cube"));
    let (files, rest) = (rendered(&k, 0), others(&k, 0));
    k.ok("color_manage", json!({"op": "set", "values": {"monitor_lut": {"viewer": a, "feed": b, "scopes": a, "output": b}}}));
    let p = k.app.project();
    assert_eq!([&p.color.viewer_lut, &p.color.feed_lut, &p.color.scopes_lut, &p.color.output_lut], [&a, &b, &a, &b]);
    assert!(rendered(&k, 1) == files, "the files of a render");
    assert_eq!(others(&k, 1), rest);
    // one of them goes, and they are written with the project
    k.ok("color_manage", json!({"op": "set", "values": {"monitor_lut": {"viewer": ""}}}));
    let p = k.app.project();
    assert_eq!([&*p.color.viewer_lut, &*p.color.feed_lut, &*p.color.scopes_lut], ["", &b, &a]);
    let text = serde_json::to_value(&p.color).unwrap();
    assert!(text.get("viewer_lut").is_none() && text["feed_lut"] == json!(b));
    let q: ColorSettings = serde_json::from_value(text).unwrap();
    assert_eq!(q, p.color);
    assert_eq!(k.ok("color_manage", json!({"op": "get"}))["settings"]["scopes_lut"], json!(a));
    // the same by the parameters of the project
    k.ok("param_set", json!({"target": "project", "values": {"viewer_lut": b, "feed_lut": "", "output_lut": a}}));
    let p = k.app.project();
    assert_eq!([&*p.color.viewer_lut, &*p.color.feed_lut, &*p.color.scopes_lut, &*p.color.output_lut], [&*b, "", &*a, &*a]);
    // a file that goes away holds up no render
    std::fs::remove_file(&b).unwrap();
    assert!(rendered(&k, 2) == files);
}
#[test]
fn what_is_refused_says_why() {
    let k = empty("monitor-luts-no");
    film(&k);
    let before = k.app.engine.doc.position();
    for (v, says) in [
        (json!({"viewer": "/nowhere/x.cube"}), "x.cube"),
        (json!({"viewer": "builtin:nothing"}), "nothing"),
        (json!({"speaker": ""}), "viewer, feed, scopes, output"),
        (json!({"output": "/nowhere/y.cube"}), "y.cube"),
        (json!("builtin:nothing"), "viewer?, feed?, scopes?, output?"),
        (json!({"viewer": 3}), "viewer"),
    ] {
        let e = k.no("color_manage", json!({"op": "set", "values": {"monitor_lut": v}}));
        assert!(e.contains(says), "{v}: {e}");
    }
    assert_eq!(k.app.engine.doc.position(), before);
}
/// They are LUTs of the project: a package brings them along, and a LUT that lies elsewhere is found for them too.
#[test]
fn they_go_with_the_project() {
    let k = empty("monitor-luts-go");
    film(&k);
    let a = cube(&k, "a.cube");
    k.ok("color_manage", json!({"op": "set", "values": {"monitor_lut": {"feed": a}}}));
    let p = k.app.project();
    assert!(pn_engine::luts::files(&p, true).contains(&*a) && !pn_engine::luts::files(&p, false).contains(&*a));
    assert!(p.luts.iter().any(|l| l.path == a), "what it held is known");
    assert!(pn_model::places::list(&p).contains_key(&(pn_model::places::Place::Lut, a.clone())));
    // another file in its place, as for any LUT
    let other = cube(&k, "other.cube");
    let mut q = (*p).clone();
    assert_eq!(pn_model::places::rename(&mut q, |_, s| (s == a).then(|| other.clone())), 1);
    assert_eq!(q.color.feed_lut, other);
}
