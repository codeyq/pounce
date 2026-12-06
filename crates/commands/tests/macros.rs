//! Macros: what was recorded does the same again, also with other objects and values.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

fn fresh(name: &str) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "M", "rate": "25", "size": [320, 180], "discard": true}));
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [320, 180]}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "gradient", "duration": "100f"}, "mode": "append"}));
    k
}
fn state(k: &Kit) -> String {
    let mut p = Project::clone(&k.p());
    (p.uuid, p.path, p.ui, p.origins) = (String::new(), String::new(), Value::Null, Default::default());
    pn_model::serialize::project_bytes(&p, None).unwrap()
}
#[test]
fn what_was_recorded_happens_again() {
    let n = format!("m{}", std::process::id());
    let k = fresh("macro");
    k.ok("macro", json!({"op": "record"}));
    assert!(k.no("macro", json!({"op": "record"})).contains("already"));
    let r = k.ok("title", json!({"op": "add", "text": "One", "at": "10f", "dur": "30f"}));
    let title = r["clip"].as_str().or(r["clips"][0].as_str()).unwrap_or_else(|| panic!("{r}")).to_string();
    k.ok("param_set", json!({"targets": [title.replace("clip", "title")], "values": {"size": 90}}));
    k.ok("edit", json!({"op": "nudge", "clips": [title], "dt": "5f"}));
    k.ok("timeline_get", json!({}));
    k.ok("marker", json!({"op": "add", "at": "50f", "name": "here"}));
    assert!(k.run("edit", json!({"op": "delete", "clips": ["clip:9999"]})).is_err(), "what failed is not recorded");
    let s = k.ok("macro", json!({"op": "state"}));
    assert_eq!((s["recording"].as_bool(), s["steps"].as_u64()), (Some(true), Some(4)), "{s}");
    let m = k.ok("macro", json!({"op": "stop", "name": n, "note": "a title"}));
    let made = state(&k);
    // what a step made is named by the step
    assert!(m["steps"][2]["args"]["clips"][0].as_str().unwrap().starts_with("$0."), "{m}");
    // the same beginning, the same end
    let o = fresh("macro-again");
    let r = o.ok("macro", json!({"op": "run", "name": n}));
    assert_eq!(r["undo_steps"], 1, "{r}");
    assert_eq!(state(&o), made);
    let before = state(&fresh("macro-before"));
    o.ok("history", json!({"op": "undo"}));
    assert_eq!(state(&o), before, "one step back");
    // rehearsed
    let d = o.ok("macro", json!({"op": "run", "name": n, "dry_run": true}));
    assert!(d["diff"].is_object() && state(&o) == before);
    // other ids: it still finds its own title
    o.ok("marker", json!({"op": "add", "at": "1f", "name": "another id"}));
    o.ok("macro", json!({"op": "run", "name": n}));
    let p = o.p();
    let t = p.active().unwrap().video.last().unwrap().clips[0].clone();
    assert_eq!((t.start, t.gen_params.text("text")), (FrameRate::new(25, 1).from_frame(15), "One"));
    // with parameters
    let mut steps = m["steps"].clone();
    steps[0]["args"]["text"] = json!("{words}");
    steps[3]["args"]["name"] = json!("mark {words}");
    steps[2]["args"]["dt"] = json!("{shift}");
    k.ok("macro", json!({"op": "set", "name": n, "steps": steps, "params": [{"name": "words", "default": "Two"}, {"name": "shift", "default": "5f"}]}));
    o.ok("history", json!({"op": "undo"}));
    o.ok("macro", json!({"op": "run", "name": n, "values": {"words": "Three"}}));
    let p = o.p();
    assert_eq!(p.active().unwrap().video.last().unwrap().clips[0].gen_params.text("text"), "Three");
    assert!(p.active().unwrap().markers.iter().any(|m| m.name == "mark Three"));
    assert!(o.no("macro", json!({"op": "run", "name": n, "values": {"nope": 1}})).contains("words, shift"));
    // files, names
    let f = k.dir.join("m.json");
    k.ok("macro", json!({"op": "export", "name": n, "path": f}));
    k.ok("macro", json!({"op": "import", "path": f, "name": format!("{n}b")}));
    k.ok("macro", json!({"op": "rename", "name": format!("{n}b"), "to": format!("{n}c")}));
    let l = k.ok("macro", json!({"op": "list"}));
    let names: Vec<&str> = l["macros"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str()).collect();
    assert!(names.contains(&n.as_str()) && names.contains(&format!("{n}c").as_str()) && !names.contains(&format!("{n}b").as_str()));
    for x in [n.clone(), format!("{n}c")] {
        k.ok("macro", json!({"op": "remove", "name": x}));
    }
    assert!(k.no("macro", json!({"op": "run", "name": n})).contains("no macro"));
}
/// A drag is one step with its last value; one that was taken back is none. A failing step takes everything back.
#[test]
fn drags_and_failures() {
    let n = format!("d{}", std::process::id());
    let k = fresh("macro-drag");
    let c = format!("clip:{}", k.p().active().unwrap().video[0].clips[0].id);
    // (the person records it: a macro that an agent records or names is the agent's, and what it does is noted as what an AI did)
    let person = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
    k.run_as(&person, "macro", json!({"op": "record"})).unwrap();
    let doc = &k.app.engine.doc;
    let drag = |values: &[f64], keep: bool| {
        doc.gesture_begin("Opacity");
        for v in values {
            pn_gpu::autorelease(|| k.app.gesture_call(&pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() }, "param_set", json!({"targets": [c], "values": {"opacity": v}}))).unwrap();
        }
        if keep { doc.gesture_commit() } else { doc.gesture_cancel() }
    };
    drag(&[90.0, 70.0, 40.0], true);
    drag(&[10.0, 5.0], false);
    let m = k.run_as(&person, "macro", json!({"op": "stop", "name": n})).unwrap();
    assert_eq!(m["steps"].as_array().unwrap().len(), 1, "{m}");
    assert_eq!(m["steps"][0]["args"]["values"]["opacity"], 40.0);
    let o = fresh("macro-drag-2");
    // (by the person, whose drag it was: what an agent does to a clip is noted with it, as what an AI did)
    o.run_as(&person, "macro", json!({"op": "run", "name": n})).unwrap();
    assert_eq!(state(&o), state(&k));
    o.run_as(&person, "history", json!({"op": "undo"})).unwrap();
    let before = state(&o);
    // (the person's macro is the person's to replace: an agent makes one of its own under that name)
    k.run_as(&person, "macro", json!({"op": "remove", "name": n})).unwrap();
    k.ok("macro", json!({"op": "set", "name": n, "steps": [{"tool": "marker", "args": {"op": "add", "at": "5f", "name": "x"}}, {"tool": "edit", "args": {"op": "delete", "clips": ["clip:99999"]}}]}));
    assert!(o.no("macro", json!({"op": "run", "name": n})).contains("no clip"));
    assert_eq!(state(&o), before, "nothing of it stayed");
    assert!(k.no("macro", json!({"op": "set", "name": n, "steps": [{"tool": "nothing", "args": {}}]})).contains("no command"));
    assert!(k.no("macro", json!({"op": "set", "name": n, "steps": [{"tool": "macro", "args": {"op": "run", "name": n}}]})).contains("cannot be a step"));
    k.ok("macro", json!({"op": "remove", "name": n}));
    k.ok("macro", json!({"op": "record"}));
    assert!(k.no("macro", json!({"op": "stop", "name": n})).contains("nothing was recorded"));
    assert!(k.no("macro", json!({"op": "stop", "name": n})).contains("no macro is being recorded"));
}
/// A parameter that stands twice in a text, and one whose value is in Chinese: both places have it (script-macro, "replay with parameters").
#[test]
fn a_parameter_stands_in_several_places() {
    let k = fresh("macro-twice");
    let n = format!("t{}", std::process::id());
    k.ok("macro", json!({"op": "set", "name": n, "steps": [{"tool": "marker", "args": {"op": "add", "at": "{at}", "name": "{who}, {who} & {at}", "note": "{who}"}}], "params": [{"name": "who", "default": "A"}, {"name": "at", "default": "7f"}]}));
    k.ok("macro", json!({"op": "run", "name": n, "values": {"who": "乙"}}));
    k.ok("macro", json!({"op": "run", "name": n, "values": {"at": "9f"}}));
    let m: Vec<(String, String)> = k.p().active().unwrap().markers.iter().map(|m| (m.name.to_string(), m.note.to_string())).collect();
    assert!(m.contains(&("乙, 乙 & 7f".into(), "乙".into())) && m.contains(&("A, A & 9f".into(), "A".into())), "{m:?}");
    k.ok("macro", json!({"op": "remove", "name": n}));
}
