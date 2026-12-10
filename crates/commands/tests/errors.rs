//! `mcp-errors`: an error is enough to make the next call right. For every tool: the argument that is wrong by its name, what it expects (type, range,
//! choices), the nearest name or choice to one that is misspelt, all that are missing at once; an object that is not there by its address, with the
//! call that lists those that are. (Errors are texts; a code for machines is not part of them.)
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Map, Value, json};
use std::sync::Arc;

fn app() -> Arc<App> {
    pn_commands::doors::with_all(); // what this version holds back is tested as if it were there
    let a = App::new(Engine::new());
    // (a call that is taken by mistake renders nothing)
    a.engine.exporter.close();
    let ok = |tool: &str, v: Value| run(&a, tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e}"));
    ok("project", json!({"op": "new", "name": "film", "discard": true}));
    ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
    ok("title", json!({"op": "add", "text": "t", "at": 0, "dur": 2}));
    a
}
fn run(a: &App, tool: &str, v: Value) -> std::result::Result<Value, String> {
    pn_gpu::autorelease(|| a.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, v)).map(|o| o.json).map_err(|e| format!("{e:#}"))
}
/// The tools with their full schema; a call of one that is rehearsed where that is possible, so that a fault in the test does nothing.
fn tools() -> Vec<(&'static str, Vec<&'static str>, Value)> {
    // (what opens a device is not called, not even to see it refused)
    let ops = |t: &pn_commands::ToolDef| t.ops.iter().copied().filter(|o| !pn_commands::examples::opens(t.name, &json!({"op": o}))).collect::<Vec<_>>();
    pn_commands::tools::all().iter().filter(|t| if t.ops.is_empty() { !pn_commands::examples::opens(t.name, &json!({})) } else { !ops(t).is_empty() }).map(|t| (t.name, ops(t), t.input_schema())).collect()
}
fn call(ops: &[&str], more: Value) -> Value {
    let mut m = Map::new();
    if let Some(o) = ops.first() {
        m.insert("op".into(), json!(o));
    }
    m.extend(more.as_object().unwrap().clone());
    Value::Object(m)
}
/// Nothing was done.
fn unchanged(a: &App, rev: u64, what: &str) {
    assert_eq!(a.engine.doc.revision(), rev, "{what}: something changed");
}
#[test]
fn a_wrong_value_is_answered_with_what_is_expected() {
    let a = app();
    let rev = a.engine.doc.revision();
    let (mut n, mut bad) = (0, vec![]);
    for (tool, ops, sc) in tools() {
        for (k, p) in sc["properties"].as_object().unwrap() {
            // (the size of a watermark is none of a title, and that of a title is one of its values)
            if k == "op" || (tool, k.as_str()) == ("title", "size") {
                continue;
            }
            // (value, words that the answer has)
            let mut cases: Vec<(Value, Vec<String>)> = vec![];
            match p["type"].as_str() {
                Some("number") => cases.push((json!("abc"), vec!["number".into(), "abc".into()])),
                Some("integer") => cases.extend([(json!("abc"), vec!["abc".into(), "integer".into()]), (json!(1.5), vec!["1.5".into(), "integer".into()])]),
                Some("boolean") => cases.push((json!("maybe"), vec!["true or false".into(), "maybe".into()])),
                Some("string") if p["enum"].is_array() => {
                    let c: Vec<&str> = p["enum"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
                    cases.push((json!("no_such_choice"), vec!["no_such_choice".into(), c[0].into(), c[c.len() - 1].into()]));
                }
                Some("string") => cases.push((json!({"a": 1}), vec![])),
                Some("object") => cases.push((json!(5), vec!["object".into()])),
                Some("array") => cases.push((json!({"a": 1}), vec![])),
                _ => {}
            }
            let num = |x: &Value| x.as_f64();
            // (the range of a number in the file is no range to name)
            let num = |x: &Value| num(x).filter(|x| x.abs() < 1e30);
            if let Some(lo) = num(&p["minimum"]) {
                cases.push((json!(lo - 1.0), vec![format!("from {lo}"), format!("{}", lo - 1.0)]))
            }
            if let Some(hi) = num(&p["maximum"]) {
                cases.push((json!(hi + 1.0), vec![format!("to {hi}"), format!("{}", hi + 1.0)]))
            }
            for (v, words) in cases {
                n += 1;
                // (of an operation that takes it: of another one the argument is refused)
                let of = |o: &[&str]| { let args = call(o, json!({k: v})); (run(&a, tool, args.clone()), args) };
                let (r, args) = (0..ops.len().max(1)).map(|i| of(&ops[i.min(ops.len())..])).find(|(r, _)| !r.as_ref().is_err_and(|e| e.contains("does not take"))).unwrap_or_else(|| of(&ops));
                unchanged(&a, rev, &format!("{tool} {args}"));
                // (nobody has read yet what it uses: it takes what it has no use for)
                if pn_commands::unread(tool, args["op"].as_str().unwrap_or("")) {
                    continue;
                }
                match r {
                    Ok(_) => bad.push(format!("{tool} {args} is taken")),
                    Err(e) => {
                        let lacks: Vec<&String> = words.iter().filter(|w| !e.contains(w.as_str())).collect();
                        // (one of several is what it is one of; what is missing besides may be said first)
                        if e.contains("none were given") {
                            continue;
                        }
                        // (what only an operation takes that opens a device, and so is not called; and the assistant, which is the person's alone)
                        if e.contains("does not take") && pn_commands::find(tool).is_some_and(|t| t.ops.len() > ops.len()) || tool == "chat" && e.contains("the person's alone") {
                            continue;
                        }
                        if !e.contains(k.trim_end_matches('s')) || !lacks.is_empty() {
                            bad.push(format!("{tool} {args}: no '{k}' or {lacks:?} in: {e}"))
                        }
                    }
                }
            }
        }
    }
    unchanged(&a, rev, "wrong values");
    assert!(bad.is_empty() && n > 900, "{n} calls, {} without help: {:#?}", bad.len(), &bad[..bad.len().min(25)]);
}
#[test]
fn a_misspelt_name_is_answered_with_the_nearest() {
    let a = app();
    let rev = a.engine.doc.revision();
    let (mut n, mut bad) = (0, vec![]);
    for (tool, ops, sc) in tools() {
        // one letter too many in the name of the tool
        let e = run(&a, &format!("{tool}x"), json!({})).expect_err(tool);
        if !e.contains(tool) || !e.contains("schema_get") {
            bad.push(format!("{tool}x: {e}"))
        }
        let props = sc["properties"].as_object().unwrap();
        for k in props.keys().filter(|k| k.len() > 3) {
            n += 1;
            let wrong = format!("{}{}", &k[..k.len() - 1], "_q");
            let args = call(&ops, json!({wrong.clone(): 1}));
            match run(&a, tool, args.clone()) {
                Ok(_) => bad.push(format!("{tool} {args} is taken")),
                // the nearest one is named first, and all that there are, or that the operation takes
                Err(e) => {
                    if !e.contains(&wrong) || !e.contains("Did you mean") || !(e.contains(" takes ") && e.contains("op=") || props.keys().all(|p| e.contains(p.as_str()))) {
                        bad.push(format!("{tool}: {e}"))
                    } else if !e.split("Did you mean ").nth(1).unwrap().starts_with(k.as_str()) && !props.keys().any(|p| p != k && e.split("Did you mean ").nth(1).unwrap().starts_with(p.as_str()) && p.starts_with(&k[..2])) {
                        bad.push(format!("{tool}.{wrong}: {}", &e[..e.len().min(200)]))
                    }
                }
            }
        }
        // a misspelt operation
        for o in ops.iter().filter(|o| o.len() > 3) {
            n += 1;
            let e = run(&a, tool, json!({"op": format!("{o}zz")})).expect_err(o);
            if !e.contains("op") || !e.contains(o) {
                bad.push(format!("{tool} op={o}zz: {e}"))
            }
        }
        // what is required is named, all of it at once
        let want: Vec<&str> = sc["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        // (these tell what there is)
        if !want.is_empty() && !matches!(tool, "history" | "job") {
            n += 1;
            let e = run(&a, tool, json!({})).expect_err(tool);
            if !want.iter().all(|w| e.contains(w)) {
                bad.push(format!("{tool} {{}}: not all of {want:?} in: {e}"))
            }
        }
    }
    unchanged(&a, rev, "misspelt names");
    assert!(bad.is_empty() && n > 700, "{n} calls, {} without help: {:#?}", bad.len(), &bad[..bad.len().min(25)]);
}
/// What is not there is named, with the call that shows what is.
#[test]
fn an_object_that_is_not_there_is_named() {
    let a = app();
    let rev = a.engine.doc.revision();
    let mut bad = vec![];
    for (tool, args, what, next) in [
        ("edit", json!({"op": "delete", "clips": ["clip:999"]}), "999", "timeline_get"),
        ("trim", json!({"op": "slip", "clip": "clip:999", "delta": 1}), "999", "timeline_get"),
        ("param_get", json!({"target": "clip:999"}), "999", "timeline_get"),
        ("param_set", json!({"target": "clip:999", "values": {"opacity": 1}}), "999", "timeline_get"),
        ("param_set", json!({"target": "clip:1.nothing", "values": {"opacity": 1}}), "nothing", ""),
        ("timeline_get", json!({"timeline": "timeline:999"}), "999", "timeline"),
        ("timeline", json!({"op": "activate", "timeline": "nowhere"}), "nowhere", ""),
        ("place", json!({"source": "media:999"}), "999", "media"),
        ("media_set", json!({"op": "set", "ids": ["media:999"], "values": {"rating": 1}}), "999", ""),
        ("track", json!({"op": "remove", "track": "V99"}), "V99", ""),
        ("job", json!({"op": "wait", "job": "job:999", "timeout": 0.1}), "999", "Jobs"),
        ("render", json!({"op": "start", "job": "job:999"}), "999", ""),
        ("fx", json!({"op": "remove", "fx": "fx:999"}), "999", ""),
        ("fx", json!({"op": "add", "target": "track:V1", "type": "no_such_effect"}), "no_such_effect", ""),
        ("project", json!({"op": "open", "path": "/nowhere/x.pounce"}), "/nowhere/x.pounce", ""),
        ("project", json!({"op": "restore", "path": "backup:9"}), "backup:9", "versions"),
        ("history", json!({"op": "jump", "index": 999}), "index", "0 to"),
        ("schema_get", json!({"kind": "effect", "id": "blurr"}), "blurr", ""),
        ("command_run", json!({"id": "edt", "args": {}}), "edt", "edit"),
        ("batch", json!({"ops": [{"tool": "edt", "args": {}}]}), "edt", "edit"),
        ("media_import", json!({"paths": ["/nowhere/x.mov"]}), "/nowhere/x.mov", ""),
    ] {
        match run(&a, tool, args.clone()) {
            Ok(o) if o.to_string().contains(what) && o.to_string().contains("failed") => {}
            Ok(o) => bad.push(format!("{tool} {args} is taken: {o}")),
            Err(e) if !e.contains(what) || !e.contains(next) => bad.push(format!("{tool} {args}: no '{what}' or '{next}' in: {e}")),
            Err(_) => {}
        }
    }
    unchanged(&a, rev, "objects that are not there");
    assert!(bad.is_empty(), "{bad:#?}");
}
/// In a batch: which of them, and that nothing was done.
#[test]
fn a_batch_says_which_step_it_was() {
    let a = app();
    let (p, rev) = (a.project(), a.engine.doc.revision());
    let e = run(&a, "batch", json!({"ops": [{"tool": "marker", "args": {"op": "add", "at": 1}}, {"tool": "marker", "args": {"op": "add", "at": 2, "nme": "x"}}]})).unwrap_err();
    assert!(e.contains("nme") && e.contains("name") && e.contains('1') && e.contains("marker"), "{e}");
    assert!(a.project() == p);
    unchanged(&a, rev, "a failed batch");
}
/// A word that is like none of them is answered with what the operation takes, not with a guess; and the usual words of others are read.
#[test]
fn nothing_is_guessed() {
    let a = app();
    for (tool, args, takes) in [("variant", json!({"op": "create", "wide": 1}), "shape"), ("audio_process", json!({"op": "normalize", "target": "master", "zz": -14}), "level"), ("subtitle", json!({"op": "add_many", "things": []}), "items")] {
        let e = run(&a, tool, args.clone()).expect_err(tool);
        assert!(!e.contains("Did you mean") && e.contains(takes) && e.contains("op=") && e.len() < 300, "{tool} {args}: {e}")
    }
    for (tool, args) in [("subtitle", json!({"op": "add_many", "lines": [{"text": "A", "start": 0, "end": 1}], "dry_run": true})), ("variant", json!({"op": "create", "aspect": "1:1", "dry_run": true}))] {
        let e = run(&a, tool, args.clone()).err().unwrap_or_default();
        assert!(!e.contains("unknown argument"), "{tool} {args}: {e}")
    }
}
