//! The commands for agents, read the way an agent reads them: every op and argument explained, the same names for the same things everywhere,
//! units stated, errors that say what to do (the pitfalls of . And recipes, evaluation and variants without footage.
use pn_base::*;
use pn_commands::{App, Ctx, find};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::sync::Arc;

const NEW: [&str; 7] = ["assemble", "recipe", "qc", "collab", "variant", "media_search", "privacy"];
fn call(app: &Arc<App>, tool: &str, a: Value) -> Result<Value> {
    app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a).map(|o| o.json)
}
/// The person at this Mac.
fn person(app: &Arc<App>, tool: &str, a: Value) -> Value {
    app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
fn no(app: &Arc<App>, tool: &str, a: Value) -> String {
    match call(app, tool, a.clone()) {
        Ok(o) => panic!("{tool} {a} was accepted: {o}"),
        Err(e) => format!("{e:#}"),
    }
}
#[test]
fn every_op_and_argument_is_explained() {
    // one name, one meaning: kinds of arguments that other commands have under the same name
    let same = [("ids", "array"), ("clips", "array"), ("timeline", "string"), ("name", "string"), ("path", "string"), ("count", "integer"), ("secs", "number"), ("seed", "integer"), ("limits", "object"), ("music", "string")];
    for n in NEW {
        let t = find(n).unwrap_or_else(|| panic!("no command {n}"));
        let s = t.input_schema();
        assert!(t.desc.len() > 120 && t.desc.len() < 3200, "{n}: {} characters", t.desc.len());
        for op in t.ops {
            assert!(t.desc.contains(op), "{n}: op {op} is not explained");
        }
        for (k, v) in s["properties"].as_object().unwrap() {
            let d = v["description"].as_str().unwrap_or("");
            assert!(!d.is_empty(), "{n}.{k} has no description");
            if let Some((_, ty)) = same.iter().find(|x| x.0 == k) {
                assert!(v["type"] == *ty || v["anyOf"].is_array(), "{n}.{k} is {} and not {ty}", v["type"]);
            }
            // numbers say what they are in
            if matches!(v["type"].as_str(), Some("number")) {
                let l = d.to_lowercase();
                assert!(["second", "0..1", "0..100", "db", "score", "share", "pace", "how long", "="].iter().any(|u| l.contains(u)), "{n}.{k}: '{d}' does not say its unit or range");
            }
        }
        assert!(!t.title_zh.is_empty() && !t.title.is_empty());
        // text a model reads: no private words
        for w in ["TODO", "unwrap", "Arc<"] {
            assert!(!t.desc.contains(w), "{n}: {w}");
        }
    }
    // told in the workflow, so that they are found
    let app = App::new(Engine::new());
    let w = call(&app, "app_info", json!({"topic": "workflow"})).unwrap().to_string();
    for n in NEW {
        assert!(w.contains(n), "the workflow does not name {n}");
    }
    // found by what they do
    for (text, n) in [("montage", "assemble"), ("workflow", "recipe"), ("9:16", "variant"), ("faces", "privacy"), ("reserves", "collab"), ("plain words", "media_search"), ("clipped highlights", "qc")] {
        let l = call(&app, "schema_get", json!({"kind": "tools", "text": text})).unwrap();
        assert!(l["tools"].as_array().unwrap().iter().any(|t| t["name"] == n), "'{text}' does not find {n}");
    }
}
#[test]
fn errors_say_what_to_do() {
    let app = App::new(Engine::new());
    let e = |t: &str, a: Value, want: &[&str]| {
        let s = no(&app, t, a.clone());
        for w in want {
            assert!(s.contains(w), "{t} {a}: '{s}' does not say '{w}'");
        }
    };
    e("assemble", json!({"op": "montage"}), &["import some"]);
    e("assemble", json!({"op": "music"}), &["ids=[\"media:21\"]"]);
    e("assemble", json!({"op": "judge"}), &["no active timeline"]);
    e("assemble", json!({"op": "montage", "second": 3}), &["secs"]);
    e("assemble", json!({"op": "apply", "plan": "x"}), &["plan:3"]);
    e("recipe", json!({"op": "run", "id": "nope"}), &["beat_montage"]);
    e("recipe", json!({"op": "run", "id": "beat_montage"}), &["'music' is required"]);
    e("recipe", json!({"op": "run", "id": "beat_montage", "params": {"music": "media:1", "tempo": 3}}), &["no parameter 'tempo'", "pace"]);
    e("recipe", json!({"op": "setup", "task": "nope"}), &["close_gaps"]);
    e("variant", json!({"op": "create", "shape": "9:16"}), &["no active timeline"]);
    e("collab", json!({"op": "lease"}), &["clip:12"]);
    e("collab", json!({"op": "changes"}), &["since is required"]);
    e("media_search", json!({"query": "the"}), &["no word that can be searched for"]);
    e("privacy", json!({"op": "apply"}), &["review"]);
    e("history", json!({"op": "undo", "actor": "agent:x"}), &["no step of"]);
    e("history", json!({"op": "revert"}), &["index is required"]);
    e("media_set", json!({"op": "bin_auto", "kinds": ["colour"]}), &["camera, date"]);
    e("media_get", json!({"as": "tape"}), &["moving pictures"]);
}
#[test]
fn the_evaluation_runs_without_network_and_tells_good_from_nothing() {
    let app = App::new(Engine::new());
    let o = call(&app, "recipe", json!({"op": "eval"})).unwrap();
    let l = o["tasks"].as_array().unwrap();
    for t in l.iter().filter(|t| !t["score"].is_null()) {
        assert!(t["score"] == 1.0 && t["without_work"].as_f64().unwrap() < 0.7, "{t}");
    }
    assert!(l.len() >= 14 && o["scripted_score"] == 1.0 && o["score_without_work"].as_f64().unwrap() < 0.45, "{o}");
    for suite in ["rough_cut", "match", "qc", "recipes"] {
        assert!(l.iter().any(|t| t["suite"] == suite && t["score"] == 1.0), "{suite}: {o}");
        let one = call(&app, "recipe", json!({"op": "eval", "suite": suite})).unwrap();
        assert!(one["tasks"].as_array().unwrap().iter().all(|t| t["suite"] == suite) && one["scripted_score"] == 1.0, "{one}");
    }
    // what a client is told of the commands is enough for every call of every task, and nothing is worse than it was written down
    for t in l.iter().filter(|t| !t["score"].is_null()) {
        assert!(t["told"] == 1.0 && t.get("not_told").is_none(), "{t}");
    }
    let kept: Value = serde_json::from_str(include_str!("../../story/eval.json")).unwrap();
    let worse = o["worse_than_before"].as_array().unwrap();
    assert!(worse.iter().all(|w| w["what"] == "found"), "{worse:?}");
    let mut was = vec![];
    for t in l.iter().filter(|t| !t["score"].is_null()) {
        let k = &kept[t["task"].as_str().unwrap()];
        assert!(k["score"] == 1.0 && k["told"] == 1.0, "crates/story/eval.json: {}: {k}", t["task"]);
        was.push(k["found"].as_f64().unwrap());
    }
    // (where the words of a request lead hangs on the words of all the others: one task may change its place, not many)
    let mean = was.iter().sum::<f64>() / was.len() as f64;
    assert!(o["found"].as_f64().unwrap() >= mean - 0.1, "the requests lead to their tools less than before ({mean:.2}): {worse:?}");
    // the open project is another one
    assert!(app.project().sequences.is_empty() && app.project().media.is_empty());
    // an agent solves one through the commands
    call(&app, "recipe", json!({"op": "setup", "task": "close_gaps"})).unwrap();
    assert!(call(&app, "recipe", json!({"op": "score", "task": "close_gaps"})).unwrap()["score"].as_f64().unwrap() < 0.5);
    call(&app, "edit", json!({"op": "close_all_gaps", "track": "V1"})).unwrap();
    let s = call(&app, "recipe", json!({"op": "score", "task": "close_gaps"})).unwrap();
    assert!(s["score"] == 1.0 && s["calls"].as_u64().unwrap() >= 1, "{s}");
}
#[test]
fn recipes_are_written_reviewed_run_and_taken_along() {
    let _home = Home::new();
    let app = App::new(Engine::new());
    let ok = |t: &str, a: Value| call(&app, t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}"));
    ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 64]}));
    let r = json!({"recipe": 1, "id": "marks", "version": "1.0", "name": {"en": "Marks", "zh": "标记"}, "about": {"en": "Adds markers", "zh": "加标记"},
        "params": [{"id": "at", "kind": "data", "about": "Times.", "default": ["1", "2"]}, {"id": "title", "kind": "text", "about": "Title, or nothing."}],
        "steps": [
            {"id": "m", "about": "A marker each", "tool": "marker", "args": {"op": "add", "at": "${item}", "name": "m${index}"}, "each": "${at}"},
            {"id": "t", "about": "A title", "tool": "title", "args": {"op": "add", "preset": "basic", "text": "${title}", "at": "0", "dur": "2"}, "when": "${title}"}],
        "checks": [{"about": "as many as asked for", "tool": "timeline_get", "path": "markers.#", "is": ">=", "to": 2}]});
    assert!(ok("recipe", json!({"op": "check", "recipe": r}))["problems"].as_array().unwrap().is_empty());
    let mut bad = r.clone();
    bad["steps"][0]["tool"] = json!("markers");
    bad["steps"][1]["args"]["colour"] = json!("red");
    let p = ok("recipe", json!({"op": "check", "recipe": bad}))["problems"].to_string();
    assert!(p.contains("Similar: marker") && p.contains("no argument 'colour'"), "{p}");
    let mut bad = r.clone();
    bad["steps"][0] = json!({"id": "x", "about": "", "tool": "project", "args": {"op": "new"}});
    assert!(no(&app, "recipe", json!({"op": "save", "recipe": bad})).contains("one undo takes back"));
    let saved = person(&app, "recipe", json!({"op": "save", "recipe": r}));
    assert!(saved["reviewed"] == true && saved["diff"].to_string().contains("recipe marks added"), "{saved}");
    // rehearsed, then run: one step, with its checks
    let rev = app.engine.doc.revision();
    let dry = ok("recipe", json!({"op": "run", "id": "marks", "dry_run": true}));
    assert!(dry["checks"][0].as_str().unwrap().starts_with("ok") && app.engine.doc.revision() == rev, "{dry}");
    let n = app.engine.doc.history().len();
    let o = ok("recipe", json!({"op": "run", "id": "marks"}));
    assert!(app.engine.doc.history().len() == n + 1 && o["steps"][1]["skipped"].is_string() && o["diff"].to_string().contains("marker"), "{o}");
    assert!(app.engine.doc.undo() && app.project().active().unwrap().markers.is_empty());
    // a promise that is not kept leaves nothing
    assert!(no(&app, "recipe", json!({"op": "run", "id": "marks", "params": {"at": ["1"]}})).contains("as many as asked for"));
    assert!(app.project().active().unwrap().markers.is_empty());
    // step by step
    let s = ok("recipe", json!({"op": "start", "id": "marks", "params": {"title": "Hello"}}));
    let run = s["run"].clone();
    for i in 0..3 {
        let o = ok("recipe", json!({"op": "next", "run": run}));
        assert_eq!(o["step"], if i < 2 { "m" } else { "t" }, "{o}");
    }
    let o = ok("recipe", json!({"op": "next", "run": run}));
    assert!(o["done"] == true && o["checks"][0].as_str().unwrap().starts_with("ok"), "{o}");
    assert!(no(&app, "recipe", json!({"op": "next", "run": run})).contains("finished"));
    assert_eq!(app.engine.doc.history().len(), n + 1 + 3 - 1, "every step is one to undo: two markers and a title after the undone run");
    // out, in again: the text that was reviewed is, another one is to be read first
    let f = std::env::temp_dir().join(format!("pn-recipe-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&f);
    ok("recipe", json!({"op": "export", "id": "marks", "path": f}));
    ok("recipe", json!({"op": "remove", "id": "marks"}));
    assert_eq!(ok("recipe", json!({"op": "import", "path": f}))["reviewed"], true);
    ok("recipe", json!({"op": "remove", "id": "marks"}));
    let mut text: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
    text["about"]["en"] = json!("other words");
    std::fs::write(&f, text.to_string()).unwrap();
    let i = ok("recipe", json!({"op": "import", "path": f}));
    assert_eq!(i["reviewed"], false);
    assert!(no(&app, "recipe", json!({"op": "run", "id": "marks"})).contains("was not reviewed"));
    ok("recipe", json!({"op": "run", "id": "marks", "dry_run": true}));
    assert!(no(&app, "recipe", json!({"op": "review", "id": "marks", "note": "read"})).contains("only the person"));
    person(&app, "recipe", json!({"op": "review", "id": "marks", "note": "read"}));
    ok("recipe", json!({"op": "run", "id": "marks"}));
    // it travels with the project
    let dir = std::env::temp_dir().join(format!("pn-recipe-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    ok("project", json!({"op": "save_as", "path": dir.join("a.pounce")}));
    let other = App::new(Engine::new());
    call(&other, "project", json!({"op": "open", "path": dir.join("a.pounce")})).unwrap();
    let g = call(&other, "recipe", json!({"op": "get", "id": "marks"})).unwrap();
    assert!(g["in"] == "project" && g["reviewed"] == true, "{g}");
    // the library
    ok("recipe", json!({"op": "save", "recipe": {"recipe": 1, "id": "lib_marks", "version": "1", "name": {"en": "x", "zh": ""}, "about": {"en": "", "zh": ""}, "params": [], "steps": [{"id": "m", "about": "", "tool": "marker", "args": {"op": "add", "at": "0", "name": "l"}}]}, "to": "library", "overwrite": true}));
    assert_eq!(call(&other, "recipe", json!({"op": "get", "id": "lib_marks"})).unwrap()["in"], "library");
    ok("recipe", json!({"op": "remove", "id": "lib_marks"}));
    // what was done, made into a recipe
    ok("marker", json!({"op": "add", "at": "1.5", "name": "by hand"}));
    let l = ok("recipe", json!({"op": "from_log", "id": "again", "name": "Again"}));
    assert!(l["recipe"]["steps"].as_array().unwrap().len() >= 2 && l["left_out"].to_string().contains("recipe"), "{l}");
    assert!(l["problems"].as_array().unwrap().is_empty(), "{l}");
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_file(f);
}
/// Step by step a recipe stands at the step whose check does not hold, with nothing of it done, until it is put right; places to look at the work are
/// named; a run goes on with the text that it began with; and what was edited by hand is read before it runs.
#[test]
fn a_run_stands_until_it_is_put_right() {
    let _home = Home::new();
    let app = App::new(Engine::new());
    let ok = |t: &str, a: Value| call(&app, t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}"));
    ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 64]}));
    let id = format!("stands_{}", std::process::id());
    let recipe = |version: &str, last: &str| {
        json!({"recipe": 1, "id": id, "version": version, "name": {"en": "Stands", "zh": "停住"}, "about": {"en": "", "zh": ""},
            "params": [{"id": "name", "kind": "text", "about": "Name.", "required": true}, {"id": "n", "kind": "number", "about": "How many.", "default": 3, "min": 1, "max": 9}],
            "steps": [
                {"id": "first", "about": "The first marker", "tool": "marker", "args": {"op": "add", "at": "1", "name": "${name}"}, "look": true},
                {"id": "need", "about": "Needs more", "tool": "marker", "args": {"op": "add", "at": "2", "name": "b"}, "expect": [{"about": "as many as were asked for", "tool": "timeline_get", "path": "markers.#", "is": ">=", "to": "${n}"}]},
                {"id": "last", "about": "The last marker", "tool": "marker", "args": {"op": "add", "at": "3", "name": last}}],
            "checks": [{"about": "four in all", "tool": "timeline_get", "path": "markers.#", "is": "==", "to": 4}]})
    };
    let markers = |app: &Arc<App>| app.project().active().unwrap().markers.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
    person(&app, "recipe", json!({"op": "save", "recipe": recipe("1.0", "c")}));
    // parameters: what is needed, what is allowed, and nothing else
    for (p, why) in [(json!({}), "name"), (json!({"name": "a", "n": 10}), "outside 1 to 9"), (json!({"name": "a", "colour": 1}), "colour")] {
        let e = no(&app, "recipe", json!({"op": "start", "id": id, "params": p}));
        assert!(e.contains(why), "{p}: {e}");
    }
    let s = ok("recipe", json!({"op": "start", "id": id, "params": {"name": "a"}}));
    assert_eq!((&s["next"]["step"], &s["next"]["number"], &s["steps"]), (&json!("first"), &json!(1), &json!(3)), "{s}");
    let next = |run: &Value| call(&app, "recipe", json!({"op": "next", "run": run}));
    let run = s["run"].clone();
    let o = next(&run).unwrap();
    assert_eq!((&o["step"], &o["look"], &o["next"]["step"]), (&json!("first"), &json!(true), &json!("need")), "{o}");
    assert_eq!(markers(&app), ["a"]);
    // the check of the second does not hold: nothing of it is left
    let (p, n) = (app.project(), app.engine.doc.history().len());
    for _ in 0..2 {
        let e = format!("{:#}", next(&run).unwrap_err());
        assert!(e.contains("stands at step need") && e.contains("as many as were asked for") && e.contains("nothing of it was applied"), "{e}");
        assert!(*app.project() == *p && app.engine.doc.history().len() == n, "a step that fails leaves nothing: {:?}", markers(&app));
    }
    // while it stands, the recipe becomes another one: versions, and the run goes on with its own
    assert!(no(&app, "recipe", json!({"op": "save", "recipe": recipe("2.0", "z")})).contains("overwrite"));
    ok("recipe", json!({"op": "save", "recipe": recipe("2.0", "z"), "overwrite": true}));
    let listed = |v: &str| ok("recipe", json!({"op": "list"}))["recipes"].as_array().unwrap().iter().any(|r| r["id"] == json!(id) && r["version"] == v);
    assert!(listed("2.0") && !listed("1.0") && ok("recipe", json!({"op": "get", "id": id}))["recipe"]["version"] == "2.0");
    // put right by hand
    ok("marker", json!({"op": "add", "at": "1.5", "name": "by hand"}));
    let o = next(&run).unwrap();
    assert!(o["step"] == "need" && o["look"] == false && o["checks"][0].as_str().unwrap().starts_with("need: ok"), "{o}");
    assert_eq!(next(&run).unwrap()["step"], "last");
    let mut all = markers(&app);
    all.sort();
    assert_eq!(all, ["a", "b", "by hand", "c"], "of the text that it began with");
    // the promises at the end are asked as well
    let five = ok("marker", json!({"op": "add", "at": "5", "name": "too many"}));
    let e = format!("{:#}", next(&run).unwrap_err());
    assert!(e.contains("stands at the checks") && e.contains("four in all"), "{e}");
    ok("marker", json!({"op": "remove", "id": format!("marker:{}", five["id"])}));
    let o = next(&run).unwrap();
    assert!(o["done"] == true && o["checks"][0].as_str().unwrap().starts_with("ok four in all"), "{o}");
    // as a whole it takes the new one, once a person has read it, and says which
    assert!(no(&app, "recipe", json!({"op": "run", "id": id, "params": {"name": "a"}})).contains("was not reviewed"));
    person(&app, "recipe", json!({"op": "review", "id": id}));
    ok("marker", json!({"op": "remove", "id": format!("marker:{}", app.project().active().unwrap().markers[0].id)}));
    let e = no(&app, "recipe", json!({"op": "run", "id": id, "params": {"name": "a"}}));
    assert!(e.contains("four in all") && markers(&app).len() == 3, "{e}");
    let left: Vec<Id> = app.project().active().unwrap().markers.iter().map(|m| m.id).collect();
    for m in &left[1..] {
        ok("marker", json!({"op": "remove", "id": format!("marker:{m}")}));
    }
    let o = ok("recipe", json!({"op": "run", "id": id, "params": {"name": "a", "n": 2}, "dry_run": true}));
    assert!(o["version"] == "2.0" && markers(&app).len() == 1, "{o}");
    let o = ok("recipe", json!({"op": "run", "id": id, "params": {"name": "a", "n": 2}}));
    assert!(o["version"] == "2.0" && markers(&app).contains(&"z".to_string()) && o["params"]["n"] == 2.0, "{o}");
    // a run that was stopped is gone
    let s = ok("recipe", json!({"op": "start", "id": id, "params": {"name": "q"}}));
    ok("recipe", json!({"op": "stop", "run": s["run"]}));
    assert!(format!("{:#}", next(&s["run"]).unwrap_err()).contains("there is no"));
    // edited by hand in the library: another text, to be read first
    ok("recipe", json!({"op": "remove", "id": id}));
    let o = person(&app, "recipe", json!({"op": "save", "to": "library", "recipe": recipe("3.0", "w")}));
    // (a name that the person wrote is theirs)
    assert!(no(&app, "recipe", json!({"op": "remove", "id": id})).contains("a name that the person wrote is theirs"));
    let f = std::path::PathBuf::from(o["path"].as_str().unwrap());
    let g = ok("recipe", json!({"op": "get", "id": id}));
    assert!(g["in"] == "library" && g["reviewed"] == true, "{g}");
    let text = std::fs::read_to_string(&f).unwrap();
    std::fs::write(&f, text.replace("\"3.0\"", "\"3.1\"").replace("The last marker", "The very last marker")).unwrap();
    let g = ok("recipe", json!({"op": "get", "id": id}));
    assert!(g["recipe"]["version"] == "3.1" && g["recipe"]["steps"][2]["about"] == "The very last marker" && g["reviewed"] == false, "{g}");
    assert!(no(&app, "recipe", json!({"op": "start", "id": id, "params": {"name": "a"}})).contains("was not reviewed on this Mac as it is now"));
    person(&app, "recipe", json!({"op": "review", "id": id, "note": "read"}));
    let s = ok("recipe", json!({"op": "start", "id": id, "params": {"name": "a"}}));
    ok("recipe", json!({"op": "stop", "run": s["run"]}));
    // what cannot be read says so, and where
    std::fs::write(&f, "{ \"recipe\": 1, ").unwrap();
    let l = ok("recipe", json!({"op": "list"}));
    assert!(l["recipes"].as_array().unwrap().iter().any(|r| r["id"] == json!(id) && r["damaged"].is_string()), "{l}");
    let _ = std::fs::remove_file(f);
}
/// The encoder is not to be had in this run (its lock is sealed, or the lid is closed): nothing is said about it.
fn no_turn(e: &str) -> bool {
    let none = e.contains("POUNCE_ENCODER_LOCK") || e.contains("the lid is closed");
    if none {
        pn_base::skips::missing("a turn on the encoder")
    }
    none
}
#[test]
fn variants_render_to_files_that_are_what_they_say() {
    let app = App::new(Engine::new());
    let ok = |t: &str, a: Value| call(&app, t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}"));
    ok("timeline", json!({"op": "create", "name": "Master", "rate": "25", "size": [640, 360]}));
    ok("place", json!({"source": {"kind": "generator", "generator": "grid", "duration": "20f"}, "mode": "append"}));
    ok("variant", json!({"op": "create", "shape": "9:16"}));
    ok("variant", json!({"op": "create", "size": [360, 360], "name": "Square"}));
    let dir = std::env::temp_dir().join(format!("pn-variants-{}", std::process::id()));
    // behind: told before anything is rendered
    ok("edit", json!({"op": "rename", "clips": ["track:V1"], "name": "Renamed"}));
    assert!(no(&app, "variant", json!({"op": "render", "folder": dir})).contains("op=update"));
    ok("variant", json!({"op": "update", "timeline": "Master"}));
    let o = ok("variant", json!({"op": "render", "timeline": "Master", "folder": dir, "master": true, "settings": {"audio": "none"}}));
    let jobs = o["jobs"].as_array().unwrap();
    assert_eq!(jobs.len(), 3, "{o}");
    let mut sizes = vec![];
    for j in jobs {
        for _ in 0..20 {
            let s = ok("job", json!({"op": "wait", "job": j["job"], "timeout": 20}));
            let st = s["state"].as_str().or(s["job"]["state"].as_str()).unwrap_or("").to_string();
            if st == "done" {
                break;
            }
            if no_turn(&s.to_string()) {
                return;
            }
            assert!(!matches!(st.as_str(), "failed" | "cancelled"), "{s}");
        }
        let i = pn_media::probe(std::path::Path::new(j["path"].as_str().unwrap_or_else(|| panic!("{j}")))).unwrap();
        let v = &i.video[0];
        sizes.push((v.width, v.height, v.frames));
    }
    sizes.sort_unstable();
    assert_eq!(sizes, [(360, 360, 20), (360, 640, 20), (640, 360, 20)]);
    app.engine.shutdown(true);
    let _ = std::fs::remove_dir_all(dir);
}
