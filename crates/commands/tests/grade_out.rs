//! Gate V-6, run 13 (target/scratch/review13-agent/agent-use-13.md): what a clip is graded by is its group's grade before, its own nodes and its group's grade
//! after. Whatever writes or copies a grade has all of it, or says what of it is not there: X1 (CDL), X2 (LUT), X3 (names, numbers, looks, stills, copies).
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

fn run(app: &App, tool: &str, a: Value) -> Result<(Value, Vec<u8>)> {
    let o = pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:alice", ..Ctx::none() }, tool, a))?;
    Ok((o.json, o.images.into_iter().next().map(|i| i.bytes).unwrap_or_default()))
}
#[track_caller]
fn ok(app: &App, tool: &str, a: Value) -> Value {
    run(app, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).0
}
fn said(o: &Value) -> Vec<String> {
    o["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect()
}
/// What a LUT leaves out of a grade, as it is said. What it says of its own accuracy ("approximated: a LUT of 33 points is up to … ΔE2000"; the export
/// measures its table on every code, color-lut-export) is no part of the grade left out: a table of 33 points is near enough for the pictures here.
fn left(w: Vec<String>) -> Vec<String> {
    w.into_iter().filter(|w| !w.starts_with("approximated: a LUT of ")).collect()
}
struct Kit {
    app: Arc<App>,
    dir: PathBuf,
    a: String,
    b: String,
    group: String,
    _home: Home,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// Two clips of one picture: `a` in a group, `b` by itself.
fn kit(n: &str) -> Kit {
    let _home = Home::new();
    let dir = std::env::temp_dir().join(format!("pn-grade-out-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    // colours and greys
    let mut m = pn_media::Image { w: 128, h: 72, px: vec![[0.0, 0.0, 0.0, 1.0]; 128 * 72], color_space: "srgb".into() };
    for (i, p) in m.px.iter_mut().enumerate() {
        let (x, y) = ((i % 128) as f32 / 127.0, (i / 128) as f32 / 71.0);
        *p = if y < 0.4 { [x, x, x, 1.0] } else { [x, (y - 0.4) / 0.6, 1.0 - x, 1.0] };
    }
    std::fs::write(dir.join("p.png"), pn_media::encode_image(&m, pn_media::ImageFormat::Png16, 1.0).unwrap()).unwrap();
    let app = App::new(Engine::new());
    ok(&app, "project", json!({"op": "new", "name": "out", "rate": "25", "discard": true}));
    let m = ok(&app, "media_import", json!({"paths": [dir.join("p.png")]}))["imported"][0]["id"].as_str().unwrap().to_string();
    ok(&app, "timeline", json!({"op": "create", "name": "one", "rate": "25", "size": [128, 72]}));
    let put = |at: f64| ok(&app, "place", json!({"source": {"media": m, "duration": 1}, "mode": "overwrite", "at": at, "track": "V1"}))["video"][0].as_str().unwrap().to_string();
    let (a, b) = (put(0.0), put(1.0));
    let g = ok(&app, "grade_group", json!({"op": "add", "clips": [a], "name": "Look"}));
    let group = app.project().groups.first().map(|g| format!("group:{}", g.id)).unwrap_or_else(|| panic!("{g}"));
    Kit { app, dir, a, b, group, _home }
}
impl Kit {
    fn ok(&self, tool: &str, a: Value) -> Value {
        ok(&self.app, tool, a)
    }
    /// A node of the clip's own grade: the first, or one behind it.
    fn own(&self, clip: &str, n: usize) -> String {
        let id: Id = clip[5..].parse().unwrap();
        let nodes = || self.app.project().active().unwrap().clip(id).unwrap().grade.as_ref().map(|g| g.nodes.iter().map(|n| n.id).collect::<Vec<_>>()).unwrap_or_default();
        while nodes().len() <= n {
            // (the first of an ungraded clip comes with the second)
            if n == 0 && nodes().is_empty() {
                self.ok("param_set", json!({"target": format!("node:{id}/1"), "values": {"exposure": 0.1}}));
                self.ok("grade", json!({"op": "reset", "clips": [clip], "node": nodes()[0]}));
            } else {
                self.ok("grade_node", json!({"op": "add", "clip": clip, "connect": "serial", "kind": "corrector"}));
            }
        }
        format!("node:{id}/{}", nodes()[n])
    }
    /// The node of a side of the group.
    fn of_group(&self, side: &str) -> String {
        let has = || self.app.project().groups[0].clone();
        let pick = |g: &GradeGroup| if side == "before" { g.pre.clone() } else { g.post.clone() };
        if pick(&has()).is_none() {
            self.ok("grade_group", json!({"op": "grade", "group": self.group, "side": side}));
        }
        let g = pick(&has()).unwrap_or_else(|| panic!("no grade {side}: {:?}", has()));
        format!("node:{}/{}", self.group, g.nodes[0].id)
    }
    fn picture(&self, clip: &str) -> Vec<f32> {
        let (o, png) = run(&self.app, "frame_get", json!({"op": "frame", "clip": clip, "width": 128, "format": "png"})).unwrap();
        let f = self.dir.join("seen.png");
        std::fs::write(&f, png).unwrap_or_else(|e| panic!("{o}: {e}"));
        pn_media::load_image(&f).unwrap().px.iter().flat_map(|p| [p[0] * 255.0, p[1] * 255.0, p[2] * 255.0]).collect()
    }
}
fn differ(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.len() as f32
}
/// Things that a node can do: the name, what sets it on an address, and whether a CDL and a LUT can hold it.
fn doings() -> Vec<(&'static str, Value, bool, bool)> {
    vec![
        ("gain", json!({"gain": [1.4, 1.0, 0.8, 1.1]}), true, true),
        ("lift", json!({"lift": [0.05, 0.0, 0.0, 0.02]}), true, true),
        ("gamma", json!({"gamma": [1.1, 1.0, 0.9, 1.2]}), true, true),
        ("offset", json!({"offset": [0.04, 0.0, -0.03, 0.0]}), true, true),
        ("saturation", json!({"saturation": -60}), true, true),
        ("exposure", json!({"exposure": 0.6}), false, true),
        ("temp", json!({"temp": 60}), false, true),
        ("contrast", json!({"contrast": 40}), true, true),
        ("shadows", json!({"shadows": 30}), false, true),
        ("blur", json!({"blur": 8}), false, false),
        ("sharpen", json!({"sharpen": 200}), false, false),
        ("mid_detail", json!({"mid_detail": 80}), false, false),
        ("mix", json!({"gain": [2, 2, 2, 1], "mix": 0.5}), false, true),
        ("window", json!({"gain": [2, 1, 1, 1]}), false, false),
        ("curve", json!({}), false, true),
        ("lut", json!({}), false, true),
        ("keys", json!({"gain": {"keys": [{"t": 0, "v": [1, 1, 1, 1]}, {"t": 0.5, "v": [2, 1, 1, 1]}]}}), false, false),
    ]
}
const PLACES: [&str; 6] = ["own", "second", "before", "after", "own and after", "own and before"];
impl Kit {
    /// Puts it there; the addresses.
    fn put(&self, place: &str, what: &str, v: &Value) -> Vec<String> {
        let nodes = match place {
            "own" => vec![self.own(&self.a, 0)],
            "second" => vec![self.own(&self.a, 1)],
            "before" | "after" => vec![self.of_group(place)],
            both => vec![self.own(&self.a, 0), self.of_group(both.rsplit(' ').next().unwrap())],
        };
        for n in &nodes {
            if v.as_object().is_some_and(|o| !o.is_empty()) {
                self.ok("param_set", json!({"target": n, "values": v}));
            }
            match what {
                "window" => drop(self.ok("grade_node", json!({"op": "window_add", "node": n, "shape": "circle"}))),
                "curve" => drop(self.ok("grade", json!({"op": "set_curve", "targets": [n], "curve": "y", "points": [[0, 0], [0.5, 0.7], [1, 1]]}))),
                "lut" => drop(self.ok("grade_node", json!({"op": "set", "node": n, "values": {"lut": "builtin:teal_orange"}}))),
                _ => {}
            }
        }
        nodes
    }
}
#[test]
fn x1_a_cdl_is_of_what_grades_the_clip_or_says_it() {
    let k = kit("cdl");
    let base = k.app.project();
    let plain = k.picture(&k.b);
    let (mut bad, mut n, mut carried) = (vec![], 0, 0);
    for place in PLACES {
        for (what, v, holds, _) in doings() {
            for ext in ["cdl", "ccc", "cc"] {
                k.app.engine.doc.reset((*base).clone());
                let nodes = k.put(place, what, &v);
                let seen = k.picture(&k.a);
                let name = format!("{place}, {what}, {ext}");
                if differ(&seen, &plain) < 0.3 {
                    bad.push(format!("{name}: it does nothing"));
                    continue;
                }
                let path = k.dir.join(format!("x.{ext}"));
                let o = k.ok("grade", json!({"op": "cdl_export", "clips": [k.a], "path": path, "overwrite": true}));
                let w = said(&o);
                if o["taken"][0]["node"].as_str() != Some(nodes[0].as_str()) || o["taken"][0]["clip"].as_str() != Some(k.a.as_str()) {
                    bad.push(format!("{name}: taken {}, not {}", o["taken"], nodes[0]));
                }
                k.ok("grade", json!({"op": "cdl_import", "clips": [k.b], "path": path}));
                let d = differ(&k.picture(&k.b), &seen);
                n += 1;
                if w.is_empty() && d > 0.6 {
                    bad.push(format!("{name}: differs by {d:.1} and nothing is said"));
                }
                if holds && !place.contains(' ') {
                    carried += 1;
                    if d > 0.6 || !w.is_empty() {
                        bad.push(format!("{name}: differs by {d:.1}, says {w:?}; a CDL can hold it"));
                    }
                }
                if !holds && w.is_empty() {
                    bad.push(format!("{name}: is not in a CDL, and nothing is said"));
                }
                // what of a group is not in it is named as it is for a clip
                if place.contains(' ') && !w.iter().any(|w| w.contains(&format!("of the group 'Look' ({})", &place[8..]))) {
                    bad.push(format!("{name}: the group is not named: {w:?}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} of {n}: {:#?}", bad.len(), &bad[..bad.len().min(20)]);
    assert!(n == 306 && carried == 72, "{n}, {carried}");
}
/// What is beside a clip's own nodes and its group: clips inside of a compound, the timeline's grade, video effects, a grade that is off.
#[test]
fn x1_what_lies_around_a_clip_is_named() {
    let k = kit("around");
    let path = k.dir.join("x.cdl");
    let export = |clips: Value| k.ok("grade", json!({"op": "cdl_export", "clips": clips, "path": path, "overwrite": true}));
    k.ok("edit", json!({"op": "rename", "clips": [k.b], "name": "b"}));
    assert!(said(&export(json!([k.a, k.b]))).is_empty(), "neutral clips in an empty group");
    let o = export(json!([k.a]));
    assert!(o["taken"][0]["node"].is_null(), "{o}");
    // off: nothing grades it
    k.put("own", "gain", &json!({"gain": [2, 1, 1, 1]}));
    k.put("before", "exposure", &json!({"exposure": 1}));
    k.ok("grade", json!({"op": "disable", "clips": [k.a]}));
    let o = export(json!([k.a]));
    assert!(o["taken"][0]["node"].as_str() == Some(k.of_group("before").as_str()) && said(&o).iter().any(|w| w.contains("grading control 'Exposure' of the group 'Look' (before)")), "{o}");
    k.ok("grade", json!({"op": "enable", "clips": [k.a]}));
    // a node that nothing leads to
    let mut p = (*k.app.project()).clone();
    let (id, s) = (p.new_id(), p.active_sequence);
    let mut n = Node { id, ..Default::default() };
    n.params.set_f(schemas::node(), "saturation", 0.2).unwrap();
    let c = p.clip_mut(s, k.b[5..].parse().unwrap()).unwrap();
    c.grade = Some(Arc::new(Grade { nodes: vec![n], output: 0, ..Default::default() }));
    k.app.engine.doc.reset(p);
    let o = export(json!([k.b]));
    assert!(o["taken"][0]["node"].is_null() && said(&o).is_empty(), "{o}");
    // effects of the clip, the grade of the timeline
    k.ok("fx", json!({"op": "add", "clips": [k.a], "type": "vignette"}));
    k.ok("grade_node", json!({"op": "add", "clip": format!("timeline:{}", k.app.project().active_sequence), "kind": "corrector"}));
    assert!(!said(&export(json!([k.a]))).iter().any(|w| w.contains("grade of the timeline")), "neutral");
    let t = k.app.project().active().unwrap().grade.as_ref().unwrap().nodes.last().unwrap().id;
    k.ok("param_set", json!({"target": format!("node:timeline:{}/{t}", k.app.project().active_sequence), "values": {"exposure": 0.5}}));
    let w = said(&export(json!([k.a])));
    for x in ["video effects", "the grade of the timeline", "grading control 'Exposure' of the group 'Look' (before)"] {
        assert!(w.iter().any(|w| w.contains(x)), "no '{x}' in {w:#?}");
    }
    // a compound holds graded clips: they are named, and how many
    k.put("second", "gain", &json!({"gain": [2, 1, 1, 1]}));
    k.ok("grade", json!({"op": "reset", "clips": [k.b]}));
    k.ok("param_set", json!({"target": k.own(&k.b, 0), "values": {"gain": [2, 1, 1, 1]}}));
    k.ok("compound", json!({"op": "create", "clips": [k.a, k.b], "name": "pair"}));
    let c = k.app.project().active().unwrap().video.iter().flat_map(|t| &t.clips).find(|c| c.kind == ClipKind::Compound).map(|c| format!("clip:{}", c.id)).unwrap();
    let w = said(&export(json!([c])));
    assert!(w.iter().any(|w| w.contains("grades of clips inside compound clips (2×")), "{w:#?}");
}
/// What a LUT of a clip makes of its picture, and the picture without what a LUT cannot hold.
#[test]
fn x2_a_lut_is_of_what_grades_the_clip_or_says_it() {
    let k = kit("lut");
    let base = k.app.project();
    let source = pn_media::load_image(&k.dir.join("p.png")).unwrap();
    let path = k.dir.join("x.cube");
    let export = || {
        let o = k.ok("lut", json!({"op": "export", "clip": k.a, "path": path, "size": 33, "overwrite": true}));
        let l = pn_color::Lut::load(&path).unwrap();
        let px: Vec<f32> = source.px.iter().flat_map(|p| l.sample([p[0], p[1], p[2]]).map(|x| x.clamp(0.0, 1.0) * 255.0)).collect();
        (left(said(&o)), px)
    };
    let (w, px) = export();
    let floor = differ(&px, &k.picture(&k.b));
    assert!(w.is_empty() && floor < 2.0, "{w:?} {floor}");
    let (mut bad, mut n, mut carried) = (vec![], 0, 0);
    for place in PLACES {
        for (what, v, _, holds) in doings() {
            k.app.engine.doc.reset((*base).clone());
            let nodes = k.put(place, what, &v);
            let seen = k.picture(&k.a);
            let (w, px) = export();
            let d = differ(&px, &seen);
            let name = format!("{place}, {what}");
            n += 1;
            if w.is_empty() && d > floor + 1.5 {
                bad.push(format!("{name}: differs by {d:.1} and nothing is said"));
            }
            if holds {
                carried += 1;
                if !w.is_empty() || d > floor + 1.5 {
                    bad.push(format!("{name}: differs by {d:.1}, says {w:?}; a LUT can hold it"));
                }
            } else {
                if w.is_empty() {
                    bad.push(format!("{name}: is not in a LUT, and nothing is said"));
                }
                for (at, of) in nodes.iter().zip(if place.contains(' ') { vec!["", &place[8..]] } else if ["before", "after"].contains(&place) { vec![place] } else { vec![""] }) {
                    let want = if of.is_empty() { !w.iter().all(|w| w.contains("of the group")) } else { w.iter().any(|w| w.contains(&format!("of the group 'Look' ({of})"))) };
                    if !want {
                        bad.push(format!("{name}: {at} is not named: {w:?}"));
                    }
                }
                // and it is not mixed into the colours: the table is the one of the clip without it
                if ["blur", "sharpen", "mid_detail"].contains(&what) {
                    k.app.engine.doc.reset((*base).clone());
                    let bare = differ(&px, &k.picture(&k.b));
                    if bare > floor + 0.5 {
                        bad.push(format!("{name}: is in the table: {bare:.1}"));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} of {n}: {:#?}", bad.len(), &bad[..bad.len().min(20)]);
    assert!(n == 102 && carried == 72, "{n}, {carried}");
    // what nothing leads to is not looked at
    let mut p = (*base).clone();
    let (id, s) = (p.new_id(), p.active_sequence);
    let mut node = Node { id, ..Default::default() };
    node.params.set_f(schemas::node(), "blur", 20.0).unwrap();
    p.clip_mut(s, k.a[5..].parse().unwrap()).unwrap().grade = Some(Arc::new(Grade { nodes: vec![node.clone()], output: 0, ..Default::default() }));
    p.groups[0].post = Some(Arc::new(Grade { nodes: vec![node], output: 0, ..Default::default() }));
    k.app.engine.doc.reset(p);
    let (w, px) = export();
    assert!(w.is_empty() && differ(&px, &k.picture(&k.a)) < floor + 0.5, "{w:?}");
}
/// A collection names each clip once and is read back by the clips it was written of; a broken number is refused with its line.
#[test]
fn x3_a_collection_is_read_back() {
    let k = kit("ccc");
    let media = format!("media:{}", k.app.project().active().unwrap().clip(k.a[5..].parse().unwrap()).unwrap().media);
    let more: Vec<String> = (2..5).map(|i| k.ok("place", json!({"source": {"media": media, "duration": 1}, "mode": "overwrite", "at": i, "track": "V1"}))["video"][0].as_str().unwrap().to_string()).collect();
    let all: Vec<&String> = [&k.a, &k.b].into_iter().chain(&more).collect();
    k.ok("edit", json!({"op": "rename", "clips": [more[2]], "name": "odd & <one>"}));
    for (i, c) in all.iter().enumerate() {
        k.ok("grade", json!({"op": "cdl_set", "clips": [c], "slope": [1.0 + i as f64 * 0.1, 1, 1], "offset": [0, 0, 0], "power": [1, 1, 1], "sat": 1}));
    }
    let pictures: Vec<Vec<f32>> = all.iter().map(|c| k.picture(c)).collect();
    for ext in ["ccc", "cdl"] {
        let path = k.dir.join(format!("all.{ext}"));
        // the order of the clips in the call is nothing
        let o = k.ok("grade", json!({"op": "cdl_export", "clips": [more[1], k.b, more[2], k.a, more[0]], "path": path, "overwrite": true}));
        assert!(o["count"] == 5 && said(&o).iter().any(|w| w.contains("3 clips have the name of another one") && w.contains("'p.png' is 'p.png 2'")), "{o}");
        k.ok("grade", json!({"op": "reset", "clips": all}));
        let o = k.ok("grade", json!({"op": "cdl_import", "clips": all, "path": path}));
        assert_eq!(o["taken"].as_array().unwrap().iter().map(|t| t["correction"].as_str().unwrap()).collect::<Vec<_>>(), ["p.png", "p.png 2", "p.png 3", "p.png 4", "odd & <one>"], "{o}");
        all.iter().zip(&pictures).for_each(|(c, p)| assert!(differ(&k.picture(c), p) < 0.5, "{ext} {c}"));
        // one of them, by its place among those of its name
        k.ok("grade", json!({"op": "reset", "clips": all}));
        k.ok("grade", json!({"op": "cdl_import", "clips": [more[0]], "path": path}));
        assert!(differ(&k.picture(&more[0]), &pictures[2]) < 0.5);
        // a part of those of one name, written and read by itself
        k.ok("grade", json!({"op": "cdl_set", "clips": [k.b], "slope": [1.7, 1, 1], "offset": [0, 0, 0], "power": [1, 1, 1], "sat": 1}));
        k.ok("grade", json!({"op": "cdl_set", "clips": [more[1]], "slope": [1.9, 1, 1], "offset": [0, 0, 0], "power": [1, 1, 1], "sat": 1}));
        let part = k.dir.join(format!("part.{ext}"));
        k.ok("grade", json!({"op": "cdl_export", "clips": [more[1], k.b], "path": part, "overwrite": true}));
        let was = [k.picture(&k.b), k.picture(&more[1])];
        k.ok("grade", json!({"op": "reset", "clips": all}));
        k.ok("grade", json!({"op": "cdl_import", "clips": [more[1], k.b], "path": part}));
        assert!(differ(&k.picture(&k.b), &was[0]) < 0.5 && differ(&k.picture(&more[1]), &was[1]) < 0.5);
        // a clip fewer: which is which cannot be told, and nothing is done
        k.ok("edit", json!({"op": "rename", "clips": [k.b], "name": "other"}));
        let before = k.app.project();
        for clips in [json!([k.a, more[0], more[1]]), json!([k.a])] {
            let e = format!("{:#}", run(&k.app, "grade", json!({"op": "cdl_import", "clips": clips, "path": path})).unwrap_err());
            assert!(e.contains("4 corrections for clips called 'p.png'") && e.contains("'p.png 4'") && e.contains("there are 3"), "{e}");
        }
        assert!(k.app.project() == before);
        k.ok("edit", json!({"op": "rename", "clips": [k.b], "name": "p.png"}));
        k.ok("grade", json!({"op": "cdl_import", "clips": all, "path": path}));
    }
    // two of one name in somebody else's file, and numbers that are none
    let cc = |id: &str, slope: &str| format!("<ColorCorrection id=\"{id}\">\n<SOPNode>\n<Slope>{slope}</Slope>\n<Offset>0 0 0</Offset>\n<Power>1 1 1</Power>\n</SOPNode>\n</ColorCorrection>\n");
    let f = k.dir.join("theirs.ccc");
    let before = k.app.project();
    for (text, words) in [
        (cc("p.png", "1 1 1") + &cc("p.png", "2 1 1"), vec!["2 corrections called 'p.png'"]),
        (cc("p.png", "a b c"), vec!["line 3", "Slope of 'p.png' is 'a b c'", "three numbers"]),
        (cc("other", "1 1 1") + &cc("p.png", "1 2"), vec!["line 10", "three numbers"]),
        (cc("p.png", "-1 1 1"), vec!["line 3", "at least 0"]),
    ] {
        std::fs::write(&f, text).unwrap();
        let e = format!("{:#}", run(&k.app, "grade", json!({"op": "cdl_import", "clips": [k.a], "path": f})).unwrap_err());
        words.iter().for_each(|w| assert!(e.contains(w), "no '{w}' in {e}"));
    }
    assert!(k.app.project() == before);
    // what the wheels cannot hold is said
    std::fs::write(&f, cc("p.png", "99 1 1")).unwrap();
    let o = k.ok("grade", json!({"op": "cdl_import", "clips": [k.a], "path": f}));
    assert!(o["clamped"].to_string().contains("gain"), "{o}");
}
/// Whatever copies the grade of a clip says of its group; what is put on a clip in a group says that the group goes on.
#[test]
fn x3_a_copy_of_a_grade_says_what_the_group_does() {
    let k = kit("copies");
    let app = &k.app;
    k.put("own", "gain", &json!({"gain": [1.5, 1, 1, 1]}));
    let empty = app.project();
    k.put("after", "exposure", &json!({"exposure": 0.5, "contrast": 20}));
    k.put("before", "curve", &json!({}));
    k.ok("grade_node", json!({"op": "set", "node": k.of_group("after"), "values": {"lut": "builtin:teal_orange"}}));
    let full = app.project();
    let words = ["the group 'Look' (", "before: curves", "after: Contrast, Exposure, LUT builtin:teal_orange"];
    let b = &k.b;
    let saved = |k: &Kit| k.ok("grade", json!({"op": "save", "clip": k.a, "name": "s"}));
    let mut bad = vec![];
    // taken from a clip of the group
    let takes: [(&str, Box<dyn Fn() -> Value>); 6] = [
        ("copy", Box::new(|| k.ok("grade", json!({"op": "copy", "clip": k.a})))),
        ("apply from", Box::new(|| k.ok("grade", json!({"op": "apply", "from": k.a, "clips": [b]})))),
        ("save", Box::new(|| saved(&k))),
        ("grab", Box::new(|| k.ok("still", json!({"op": "grab", "clip": k.a})))),
        ("paste attributes", Box::new(|| { k.ok("edit", json!({"op": "copy", "clips": [k.a]})); k.ok("edit", json!({"op": "paste_attributes", "clips": [b]})) })),
        ("paste what", Box::new(|| { k.ok("edit", json!({"op": "copy", "clips": [k.a]})); k.ok("edit", json!({"op": "paste_attributes", "clips": [b], "what": ["grade"]})) })),
    ];
    for (name, f) in &takes {
        app.engine.doc.reset((*full).clone());
        let w = said(&f());
        if !w.iter().any(|w| words.iter().all(|x| w.contains(x)) && w.contains(&format!("{}'s own nodes", k.a)) && w.contains("not in it")) {
            bad.push(format!("{name}: {w:?}"));
        }
        // a group that does nothing is nothing to speak of
        app.engine.doc.reset((*empty).clone());
        let w = said(&f());
        if w.iter().any(|w| w.contains("group")) {
            bad.push(format!("{name}, an empty group: {w:?}"));
        }
        // a person sees the group
        app.engine.doc.reset((*full).clone());
    }
    app.engine.doc.reset((*full).clone());
    let w = said(&{ k.ok("edit", json!({"op": "copy", "clips": [k.a]})); k.ok("edit", json!({"op": "paste_attributes", "clips": [b], "what": ["transform"]})) });
    if !w.is_empty() {
        bad.push(format!("no grade is pasted: {w:?}"));
    }
    // put on a clip of the group
    let path = saved(&k)["path"].clone();
    let cdl = k.dir.join("c.cdl");
    k.ok("grade", json!({"op": "cdl_export", "clips": [k.a], "path": cdl}));
    let full = app.project();
    let puts: [(&str, Box<dyn Fn() -> Value>); 7] = [
        ("load", Box::new(|| k.ok("grade", json!({"op": "load", "path": path, "clips": [k.a]})))),
        ("apply", Box::new(|| k.ok("grade", json!({"op": "apply", "from": b, "clips": [k.a]})))),
        ("reset", Box::new(|| k.ok("grade", json!({"op": "reset", "clips": [k.a]})))),
        ("cdl_set", Box::new(|| k.ok("grade", json!({"op": "cdl_set", "clips": [k.a], "slope": [1, 1, 1]})))),
        ("cdl_import", Box::new(|| k.ok("grade", json!({"op": "cdl_import", "clips": [k.a], "path": cdl})))),
        ("still", Box::new(|| { let id = k.ok("still", json!({"op": "grab", "clip": b}))["id"].clone(); k.ok("still", json!({"op": "apply", "id": format!("still:{id}"), "clips": [k.a]})) })),
        ("paste attributes", Box::new(|| { k.ok("edit", json!({"op": "copy", "clips": [b]})); k.ok("edit", json!({"op": "paste_attributes", "clips": [k.a]})) })),
    ];
    k.ok("param_set", json!({"target": k.own(b, 0), "values": {"saturation": -50}}));
    let full = { let _ = full; app.project() };
    for (name, f) in &puts {
        app.engine.doc.reset((*full).clone());
        let w = said(&f());
        if !w.iter().any(|w| words.iter().all(|x| w.contains(x)) && w.contains(k.a.as_str()) && w.contains("goes on")) {
            bad.push(format!("{name}: {w:?}"));
        }
    }
    // a match is of the pictures in the working space, with what groups do, and sets the clip's own
    app.engine.doc.reset((*full).clone());
    let o = k.ok("grade", json!({"op": "match", "clips": [b], "reference": k.a}));
    if !o["taken"].as_str().is_some_and(|t| t.contains("in the working space") && t.contains("groups") && t.contains("own")) {
        bad.push(format!("match: {o}"));
    }
    // which is seen by whoever looks at the clip
    app.engine.doc.reset((*full).clone());
    let o = k.ok("grade", json!({"op": "get", "clips": [k.a, b]}));
    let (g, none) = (&o["grades"][0]["group"], &o["grades"][1]["group"]);
    if !(g["name"] == "Look" && g["group"] == k.group.as_str() && g["after"][0]["values"]["exposure"] == 0.5 && g["after"][0]["address"] == k.of_group("after").as_str() && g["before"][0]["curves"].is_object() && none.is_null()) {
        bad.push(format!("get: {o}"));
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}
/// The own grade of a multicam clip that is set aside for its angle's (`multicam op=grade per=angle`) is in no list of corrections, and nothing is said to be missing of it.
#[test]
fn a_grade_that_is_set_aside_is_in_no_file() {
    let k = kit("aside");
    let m = *k.app.project().media.keys().next().unwrap();
    let other = k.dir.join("q.png");
    std::fs::copy(k.dir.join("p.png"), &other).unwrap();
    let n = k.ok("media_import", json!({"paths": [other]}))["imported"][0]["id"].as_str().unwrap().to_string();
    let cam = k.ok("compound", json!({"op": "multicam", "media": [format!("media:{m}"), n], "offsets": [0, 0], "name": "cam"}))["timeline"].clone();
    let c = k.ok("place", json!({"source": {"kind": "multicam", "timeline": cam, "duration": 1}, "mode": "overwrite", "at": 4, "track": "V1"}))["video"][0].as_str().unwrap().to_string();
    k.ok("param_set", json!({"target": k.own(&c, 0), "values": {"gain": [2, 1, 1, 1], "temp": 40, "blur": 8}}));
    let cdl = k.dir.join("c.cdl");
    let file = || {
        let o = k.ok("grade", json!({"op": "cdl_export", "clips": [c], "path": cdl, "overwrite": true}));
        (std::fs::read_to_string(&cdl).unwrap().lines().filter(|l| ["<Slope>", "<Offset>", "<Power>", "<Saturation>"].iter().any(|t| l.contains(t))).collect::<String>(), said(&o))
    };
    let set = |per: &str| drop(k.ok("multicam", json!({"op": "grade", "clip": c, "per": per})));
    let (on, told) = file();
    assert!(["Temperature", "Blur"].iter().all(|c| told.iter().any(|w| w.contains(c))), "{told:?}");
    set("angle");
    let (off, told) = file();
    assert!(on != off && off.contains("1.000000 1.000000 1.000000"), "{on} {off}");
    assert!(told.is_empty(), "{told:?}");
    set("over");
    assert_eq!(file().0, on);
}
