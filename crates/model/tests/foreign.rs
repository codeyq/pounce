//! Files of newer versions: opened, named, written back as they were.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::serialize::*;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

/// A project with a bit of everything, as a file.
fn rig() -> (Rig, Id, Id, Value) {
    let mut g = Rig::new(R24);
    let (v, _) = g.put(0, 0, 100);
    g.put(100, 300, 350);
    let node = mutate_grade(&mut g.p, g.s, v, |g| Ok(g.nodes[0].id)).unwrap();
    let wid = g.p.new_id();
    mutate_grade(&mut g.p, g.s, v, |g| {
        g.nodes.iter_mut().find(|n| n.id == node).unwrap().windows.push(Window { id: wid, kind: WindowType::Circle, ..Default::default() });
        Ok(())
    })
    .unwrap();
    g.p.clip_mut(g.s, v).unwrap().remap = vec![
        RemapPoint { t: Time::ZERO, src: Time::ZERO, interp: Interp::Linear, ..Default::default() },
        RemapPoint { t: Time::SECOND, src: Time::SECOND, interp: Interp::Linear, ..Default::default() },
    ];
    let j = g.p.new_id();
    g.p.queue.push(RenderJob { id: j, ..Default::default() });
    g.ok();
    let file = serde_json::from_str(&project_bytes(&g.p, None).unwrap()).unwrap();
    (g, v, node, file)
}
fn open(v: &Value) -> Project {
    project_from_str(&v.to_string(), None).unwrap()
}
fn written(p: &Project) -> Value {
    serde_json::from_str(&project_bytes(p, None).unwrap()).unwrap()
}
fn at<'v>(v: &'v mut Value, p: &str) -> &'v mut Value {
    v.pointer_mut(p).unwrap_or_else(|| panic!("no {p}"))
}
/// Pointer to the first object with this id.
fn find(v: &Value, id: Id, path: String) -> Option<String> {
    match v {
        Value::Object(o) if o.get("id").and_then(Value::as_u64) == Some(id) => Some(path),
        Value::Object(o) => o.iter().find_map(|(k, x)| find(x, id, format!("{path}/{k}"))),
        Value::Array(a) => a.iter().enumerate().find_map(|(i, x)| find(x, id, format!("{path}/{i}"))),
        _ => None,
    }
}
fn set(v: &mut Value, id: Id, key: &str, x: Value) {
    let p = find(v, id, String::new()).unwrap();
    at(v, &p)[key] = x;
}

#[test]
fn a_file_of_this_version_has_nothing_foreign() {
    let (g, _, _, file) = rig();
    let p = open(&file);
    assert!(p.foreign.is_empty(), "{:?}", p.foreign);
    let mut back = p.clone();
    back.media.values_mut().for_each(|m| Arc::make_mut(m).offline = false);
    assert!(back == g.p && written(&p) == file && file["minor"] == json!(FORMAT_MINOR));
    // a file from before there was a second number
    let mut old = file.clone();
    old.as_object_mut().unwrap().remove("minor");
    assert!(open(&old).foreign.is_empty() && written(&open(&old)) == file);
}
#[test]
fn unknown_fields_are_kept() {
    let (g, v, node, file) = rig();
    let track = g.tid("V1");
    let mut f = file.clone();
    f["nebula"] = json!({"a": [1, 2, {"b": null}], "c": 0.1});
    f["color"]["gamut_map"] = json!("soft");
    for id in [v, node, track, g.s, g.m, g.p.queue[0].id] {
        set(&mut f, id, "shimmer", json!({"id_less": [true, 7]}))
    }
    let grade = find(&f, v, String::new()).unwrap() + "/grade";
    at(&mut f, &grade)["flow"] = json!(3);
    let remap = find(&f, v, String::new()).unwrap() + "/remap/1";
    at(&mut f, &remap)["curve"] = json!("s");
    let info = find(&f, g.m, String::new()).unwrap() + "/info/video/0";
    at(&mut f, &info)["hdr_dynamic"] = json!({"x": 1});
    let p = open(&f);
    assert_eq!(written(&p), f);
    assert_eq!(written(&open(&written(&p))), f, "again and again");
    let note = p.foreign.notes.join("\n");
    for x in ["nebula", "color.gamut_map", "shimmer (6 times)", "grade.flow", "remap.curve", "hdr_dynamic"] {
        assert!(note.contains(x), "{x}: {note}")
    }
    // through edits and undo; gone with the object it belonged to, not copied
    let d = Document::new(p);
    assert!(d.snapshot().foreign.notes.join("").contains("without effect"));
    let s = g.s;
    d.edit("x", "", |p| move_clips(p, s, &[v], R24.from_frame(400), 1, PlaceMode::Overwrite, false, false)).unwrap();
    let has = |id: Id| {
        let w = written(&d.snapshot());
        find(&w, id, String::new()).map(|x| w.pointer(&x).unwrap()["shimmer"].clone())
    };
    assert_eq!(has(v), Some(json!({"id_less": [true, 7]})));
    let copy = d.edit("x", "", |p| move_clips(p, s, &[v], R24.from_frame(400), 1, PlaceMode::Overwrite, true, false)).unwrap()[0];
    assert_eq!((has(copy), has(v).is_some()), (Some(Value::Null), true));
    d.edit("x", "", |p| remove_clips(p, s, &[v], false, true)).unwrap();
    assert_eq!(has(v), None);
    d.undo();
    assert!(has(v).is_some() && written(&d.snapshot())["nebula"]["c"] == json!(0.1));
}
#[test]
fn unknown_choices_open_without_effect_and_are_kept() {
    let (g, v, node, file) = rig();
    let wid = g.c(v).grade.as_ref().unwrap().nodes.iter().find(|n| n.id == node).unwrap().windows[0].id;
    // place, what it is here, what must be off
    type Check = fn(&Project, &Rig, Id, Id) -> bool;
    let cases: Vec<(Id, &str, Check)> = vec![
        (v, "label", |p, g, v, _| p.sequences[&g.s].clip(v).unwrap().label == LabelColor::None),
        (v, "kind", |p, g, v, _| {
            let c = p.sequences[&g.s].clip(v).unwrap();
            !c.enabled && c.kind == ClipKind::Adjustment
        }),
        (v, "retime", |p, g, v, _| p.sequences[&g.s].clip(v).unwrap().retime == RetimeMode::Nearest),
        (node, "type", |p, g, v, n| {
            let gr = p.sequences[&g.s].clip(v).unwrap().grade.clone().unwrap();
            gr.nodes.iter().any(|x| x.id == n && !x.enabled && x.kind == NodeType::Corrector)
        }),
        (wid, "op", |p, g, v, n| {
            let gr = p.sequences[&g.s].clip(v).unwrap().grade.clone().unwrap();
            gr.nodes.iter().find(|x| x.id == n).unwrap().windows[0].disabled
        }),
        (wid, "type", |p, g, v, n| {
            let gr = p.sequences[&g.s].clip(v).unwrap().grade.clone().unwrap();
            gr.nodes.iter().find(|x| x.id == n).unwrap().windows[0].kind == WindowType::Unknown
        }),
        (g.tid("V1"), "kind", |p, g, _, _| p.sequences[&g.s].video[0].kind == TrackKind::Video),
        (g.m, "label", |p, g, _, _| p.media[&g.m].label == LabelColor::None),
    ];
    for (id, key, check) in cases {
        let mut f = file.clone();
        set(&mut f, id, key, json!("hyperbolic"));
        let p = open(&f);
        assert!(check(&p, &g, v, node), "{key}");
        assert!(validate::validate(&p).is_empty(), "{key}");
        assert_eq!(written(&p), f, "{key}: written back as it was");
        assert!(key == "type" && id == wid || p.foreign.notes.join("").contains("hyperbolic"), "{key}: {:?}", p.foreign.notes);
    }
    // choices inside lists without ids, and choices that carry a value
    let mut f = file.clone();
    let clip = find(&f, v, String::new()).unwrap();
    at(&mut f, &format!("{clip}/remap/1"))["interp"] = json!("bouncy");
    at(&mut f, &clip)["stabilization"] = serde_json::to_value(Stabilize::default()).unwrap();
    at(&mut f, &format!("{clip}/stabilization"))["readout"] = json!({"gyro": 12.5});
    let p = open(&f);
    assert_eq!(written(&p), f);
    assert!(p.foreign.notes.join("").contains("bouncy") && p.foreign.notes.join("").contains("gyro"), "{:?}", p.foreign.notes);
}
#[test]
fn unknown_objects_are_kept_to_the_letter() {
    let (g, v, node, file) = rig();
    let wid = g.c(v).grade.as_ref().unwrap().nodes.iter().find(|n| n.id == node).unwrap().windows[0].id;
    let mut f = file.clone();
    let p = find(&f, wid, String::new()).unwrap();
    *at(&mut f, &p) = json!({"id": wid, "type": "brush", "op": "melt", "strokes": [[0.1, null, 1e39], [0.2, 0.3, 0.4]], "flow": null, "params": {"softness": null}});
    f["nebula"] = json!([null, 1e300, {"x": null}]);
    let p = open(&f);
    assert_eq!(written(&p), f);
    assert_eq!(written(&open(&written(&p))), f);
    // a number that is none, in a field that is known, has the default: said by nobody, as ever
    let mut f = file.clone();
    let c = find(&f, v, String::new()).unwrap();
    at(&mut f, &c)["speed"] = Value::Null;
    at(&mut f, &c)["video"] = json!({"opacity": null, "rotation": 1e39});
    let p = open(&f);
    assert!(p.sequences[&g.s].clip(v).unwrap().speed == 1.0 && written(&p) == written(&open(&written(&p))));
    assert_eq!(p.foreign.notes.len(), 3, "{:?}", p.foreign.notes);
    assert!(p.foreign.notes.iter().all(|n| n.contains("clip1.mov") && (n.contains("is no number") || n.contains("is empty"))), "{:?}", p.foreign.notes);
    // a stabilisation from before its settings were in the clip
    let mut f = file.clone();
    at(&mut f, &c)["stabilization"] = json!("/x/y.pnstab");
    let p = open(&f);
    assert!(
        p.sequences[&g.s].clip(v).unwrap().stabilization.is_none() && p.foreign.notes[0].contains("stabilise them again"),
        "{:?}",
        p.foreign.notes
    );
}
#[test]
fn unknown_forms_of_parameters_are_kept() {
    let (g, v, _, file) = rig();
    let mut f = file.clone();
    let c = find(&f, v, String::new()).unwrap();
    let second = FLICKS;
    at(&mut f, &c)["video"] = json!({
        "opacity": {"k": [[0, 10, "boing"], [second, 20]]},
        "rotation": {"expr": "time * 3"},
        "zoom": {"k": [[0, [1, 1], "bezier", [0.1, 0.2, 0.3, 0.4], "off", {"weight": 2}], [second, [2, 2]]]},
        "flip_h": true,
        "anchor": {"k": [[0, [1, 1]], [second, [2, 2]]], "loop": {"after": "wander"}},
        "position": [1, 2]
    });
    let p = open(&f);
    let x = p.sequences[&g.s].clip(v).unwrap();
    let sc = schemas::clip_video();
    assert_eq!((x.video.float(sc, "opacity", Time::SECOND), x.video.float(sc, "flip_h", Time::ZERO)), (20.0, 1.0));
    let mut want = f.clone();
    at(&mut want, &c)["video"]["flip_h"] = json!(1);
    assert_eq!(written(&p), want);
    let note = p.foreign.notes.join("");
    assert!(["video.opacity", "video.rotation", "video.zoom", "video.anchor"].iter().all(|x| note.contains(x)) && !note.contains("flip_h"), "{note}");
    // a value that is set here wins
    let d = Document::new(p);
    d.edit("x", "", |p| p.clip_mut(g.s, v)?.video.set_f(sc, "opacity", 40.0)).unwrap();
    let w = written(&d.snapshot());
    let set = &w.pointer(&c).unwrap()["video"];
    assert_eq!((&set["opacity"], &set["rotation"]), (&json!(40), &json!({"expr": "time * 3"})));
}
#[test]
fn what_the_user_chooses_wins() {
    let (g, v, node, file) = rig();
    let mut f = file.clone();
    set(&mut f, v, "label", json!("chartreuse"));
    set(&mut f, node, "type", json!("warp"));
    let d = Document::new(open(&f));
    let s = g.s;
    d.edit("label", "", |p| p.clip_mut(s, v).map(|c| c.label = LabelColor::Pink)).unwrap();
    let get = |id: Id, k: &str| {
        let w = written(&d.snapshot());
        w.pointer(&find(&w, id, String::new()).unwrap()).unwrap()[k].clone()
    };
    assert_eq!((get(v, "label"), get(node, "type"), get(node, "enabled")), (json!("pink"), json!("warp"), Value::Null));
    d.undo();
    assert_eq!(get(v, "label"), json!("chartreuse"));
    d.edit("kind", "", |p| {
        mutate_grade(p, s, v, |g| {
            g.nodes.iter_mut().find(|n| n.id == node).unwrap().kind = NodeType::Transform;
            Ok(())
        })
    })
    .unwrap();
    assert_eq!(get(node, "type"), json!("transform"));
}
#[test]
fn only_files_are_read_leniently() {
    assert!(serde_json::from_value::<LabelColor>(json!("chartreuse")).is_err());
    assert!(serde_json::from_value::<ClipKind>(json!("hyperbolic")).is_err());
    let (_, _, _, mut f) = rig();
    f["bins"] = json!(5);
    assert!(project_from_str(&f.to_string(), None).unwrap_err().to_string().contains("damaged"));
    assert!(serde_json::from_value::<LabelColor>(json!("chartreuse")).is_err(), "also after a file that failed");
    assert_eq!(serde_json::from_value::<StabReadout>(json!({"ms": 3.0})).unwrap(), StabReadout::Ms(3.0));
    for k in [ClipKind::Media, ClipKind::Compound] {
        assert_eq!(serde_json::from_value::<ClipKind>(serde_json::to_value(k).unwrap()).unwrap(), k)
    }
}
#[test]
fn newer_second_numbers_open_newer_main_numbers_do_not() {
    let (_, _, _, file) = rig();
    let mut f = file.clone();
    f["minor"] = json!(FORMAT_MINOR + 3);
    let p = open(&f);
    assert!(p.foreign.notes[0].contains("newer Pounce") && written(&p) == f, "the number stays: a newer version still sees its own file");
    f["version"] = json!(FORMAT + 1);
    assert!(project_from_str(&f.to_string(), None).unwrap_err().to_string().contains("newer Pounce"));
}
/// Everything a file can hold, in a project of this version: read directly, and the same as when it is looked at closely.
#[test]
fn files_of_this_version_are_read_once() {
    let (g, v, node, _) = rig();
    let mut p = g.p.clone();
    let c = p.clip_mut(g.s, v).unwrap();
    let sc = schemas::clip_video();
    c.video.set(sc, "position", [1.5, -2.0, 0.0, 0.0], None).unwrap();
    c.video.add_key(sc, "opacity", Keyframe::new(Time::ZERO, 10.0).with(Interp::Bezier)).unwrap();
    c.video.add_key(sc, "opacity", Keyframe { off: true, ..Keyframe::new(Time::SECOND, 20.0).with(Interp::Hold) }).unwrap();
    c.video.set_off(sc, "opacity", true).unwrap();
    c.gen_params.set_text("text", "Grüße \"x\"\n");
    c.stabilization = Some(Box::new(Stabilize { readout: StabReadout::Ms(12.5), ..Default::default() }));
    c.head = Some(Transition::default());
    c.label = LabelColor::Pink;
    c.grade = Some(Arc::new(Grade { pipeline: ColorPipeline { lut: "/m/x/a.cube".into(), ..Default::default() }, ..Grade::clone(c.grade.as_ref().unwrap()) }));
    p.ui = json!({"anything": [null, 1e300, {"kind": "hyperbolic"}]});
    p.snapshots.push(Snapshot { uid: "s".into(), state: Arc::new(json!({"nebula": null, "clips": [{"id": v, "kind": "hyperbolic"}]})), ..Default::default() });
    let text = project_bytes(&p, Some(std::path::Path::new("/m/x"))).unwrap();
    assert!(text.contains("\"rel\"") && text.contains("\"places\""), "where files lie next to this one is no unknown field");
    let fast = foreign::open_known(&text).expect("read directly");
    assert_eq!(fast, look_closer(&text).unwrap());
    assert!(fast.foreign.is_empty());
    // anything else is looked at closely
    let odd: Vec<(&str, Box<dyn Fn(&mut Value)>)> = vec![
        ("field", Box::new(|f| f["nebula"] = json!(1))),
        ("field of a clip", Box::new(move |f| set(f, v, "shimmer", json!(null)))),
        ("rel of a project", Box::new(|f| f["color"]["nebula"] = json!({}))),
        ("places of a clip", Box::new(move |f| set(f, v, "places", json!({})))),
        ("choice", Box::new(move |f| set(f, v, "kind", json!("hyperbolic")))),
        ("number", Box::new(move |f| set(f, v, "speed", json!(1e39)))),
        ("no number", Box::new(move |f| set(f, v, "speed", json!(null)))),
        ("parameter", Box::new(move |f| set(f, v, "video", json!({"opacity": 1e300})))),
        ("key", Box::new(move |f| set(f, v, "video", json!({"opacity": {"k": [[0, 1, "boing"]]}})))),
        ("what repeats", Box::new(move |f| set(f, v, "video", json!({"opacity": {"k": [[0, 1], [9, 2]], "loop": {"after": "wander"}}})))),
        ("old stabilisation", Box::new(move |f| set(f, v, "stabilization", json!("/x")))),
        ("field of a stabilisation", Box::new(move |f| set(f, v, "stabilization", json!({"first": 0, "gyro": 1})))),
        ("window", Box::new(move |f| set(f, node, "windows", json!([{"id": 999, "type": "circle", "glow": 2}])))),
        ("window choice", Box::new(move |f| set(f, node, "windows", json!([{"id": 999, "type": "circle", "op": "melt"}])))),
        ("no format", Box::new(|f| drop(f.as_object_mut().unwrap().remove("format")))),
        ("newer", Box::new(|f| f["version"] = json!(99))),
    ];
    for (what, change) in odd {
        let mut f: Value = serde_json::from_str(&text).unwrap();
        change(&mut f);
        assert!(foreign::open_known(&f.to_string()).is_none(), "{what}");
    }
    assert!(foreign::open_known(&(text.clone() + "x")).is_none() && foreign::open_known(&text[..text.len() - 3]).is_none());
}
/// What a snapshot holds is kept to the letter (its hash is that of what was kept): nothing foreign is put into it, no null taken out.
#[test]
fn snapshots_are_not_touched() {
    let (g, v, _, file) = rig();
    let mut f = file.clone();
    set(&mut f, v, "shimmer", json!(1));
    let state = json!({"sequences": {"9": {"clips": [{"id": v, "speed": null}]}}, "r": null});
    f["snapshots"] = json!([{"uid": "s", "name": "n", "at": 1, "hash": "0", "state": state}]);
    f["ui"] = json!({"open": {"id": v}});
    let clip = find(&f, v, "".into()).unwrap();
    at(&mut f, &clip)["fade_in"] = Value::Null;
    let p = open(&f);
    assert_eq!(*p.snapshots[0].state, state);
    let w = written(&p);
    assert_eq!((&w["snapshots"][0]["state"], &w["ui"]), (&state, &f["ui"]));
    assert_eq!(w.pointer(&clip).unwrap()["shimmer"], json!(1));
    assert!(g.p.snapshots.is_empty());
}
/// Comments, replies and snapshots have a word for an identity: what is unknown in them stays with them when others come before.
#[test]
fn unknown_fields_follow_objects_with_a_word_for_an_id() {
    let (mut g, _, _, _) = rig();
    let note = |uid: &str| Comment { uid: uid.into(), text: uid.into(), replies: ["x", "y"].map(|r| Reply { uid: format!("{uid}{r}"), text: "r".into(), ..Default::default() }).to_vec(), ..Default::default() };
    g.p.seq_mut(g.s).unwrap().comments = vec![note("a"), note("b")];
    g.p.snapshots = ["s", "t"].map(|u| Snapshot { uid: u.into(), name: u.into(), state: Arc::new(json!({"name": "n"})), ..Default::default() }).to_vec();
    let mut f = written(&g.p);
    let seq = find(&f, g.s, String::new()).unwrap();
    at(&mut f, &format!("{seq}/comments/1"))["mood"] = json!("good");
    at(&mut f, &format!("{seq}/comments/1/replies/0"))["heart"] = json!(2);
    at(&mut f, "/snapshots/1")["pinned"] = json!(true);
    let mut p = open(&f);
    assert_eq!(written(&p), f);
    let seen = |p: &Project| {
        let w = written(p);
        let c: Vec<Value> = w.pointer(&format!("{seq}/comments")).and_then(Value::as_array).cloned().unwrap_or_default();
        let all = |k: &str, l: &[Value]| l.iter().filter(|x| !x[k].is_null()).map(|x| x["uid"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        let replies: Vec<Value> = c.iter().flat_map(|x| x["replies"].as_array().cloned().unwrap_or_default()).collect();
        (all("mood", &c), all("heart", &replies), all("pinned", w["snapshots"].as_array().map_or(&[], |v| v)))
    };
    let is = |p: &Project, a: &[&str], b: &[&str], c: &[&str]| assert_eq!(seen(p), (a.iter().map(|s| s.to_string()).collect(), b.iter().map(|s| s.to_string()).collect(), c.iter().map(|s| s.to_string()).collect()));
    is(&p, &["b"], &["bx"], &["t"]);
    // others come before
    let s = p.seq_mut(g.s).unwrap();
    s.comments.insert(0, note("new"));
    s.comments[2].replies.insert(0, Reply { uid: "bn".into(), ..Default::default() });
    p.snapshots.insert(0, Snapshot { uid: "r".into(), ..Default::default() });
    is(&p, &["b"], &["bx"], &["t"]);
    // again from a file, in another order
    let mut q = open(&written(&p));
    q.seq_mut(g.s).unwrap().comments.reverse();
    is(&q, &["b"], &["bx"], &["t"]);
    // two of one word (a damaged file): each by its place, nothing is lost
    let mut w = f.clone();
    for i in 0..2 {
        let c = at(&mut w, &format!("{seq}/comments/{i}"));
        (c["uid"], c["mood"]) = (json!("same"), json!(i));
    }
    assert_eq!(written(&open(&w)), w);
    // gone with what it belonged to
    q.seq_mut(g.s).unwrap().comments.retain(|c| c.uid != "b");
    q.snapshots.retain(|s| s.uid != "t");
    is(&q, &[], &[], &[]);
}

/// Unknown content that names its own object (a reference, a copy) is put back once.
#[test]
fn unknown_content_may_hold_the_id_of_its_object() {
    let mut g = Rig::new(R24);
    let (c, _) = g.put(0, 0, 100);
    let mut v = written(&g.p);
    let s = v["sequences"].as_object_mut().unwrap().values_mut().next().unwrap();
    let clip = &mut s["video"][0]["clips"][0];
    clip["follows"] = json!({"id": c, "glow": {"id": c, "start": 7}});
    v["minor"] = json!(FORMAT_MINOR + 1);
    assert_eq!(project_bytes(&open(&v), None).unwrap(), serde_json::to_string_pretty(&v).unwrap());
}
