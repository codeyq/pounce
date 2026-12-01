//! What is not in a file, as it is told to agents: that it cannot be kept (once), and what there is to recover.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;

fn ask(app: &Arc<App>, actor: &'static str, tool: &str, a: Value) -> Value {
    app.call(&Ctx { actor, ..Ctx::none() }, tool, a).unwrap().json
}
fn edit(app: &Arc<App>, n: &str) {
    ask(app, "agent:t", "marker", json!({"op": "add", "at": "1s", "name": n}));
}
fn app() -> Arc<App> {
    let app = App::new(Engine::new());
    ask(&app, "agent:t", "project", json!({"op": "new", "name": "film", "discard": true}));
    ask(&app, "agent:t", "timeline", json!({"op": "create", "name": "t"}));
    app
}
/// Until it is so; on no machine does it take that long.
fn until(what: &str, f: impl Fn() -> bool) {
    for _ in 0..12_000 {
        if f() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("{what}");
}
fn kept(app: &Arc<App>) -> Vec<Value> {
    ask(app, "agent:t", "project", json!({"op": "recover"}))["autosaves"].as_array().cloned().unwrap_or_default()
}
fn holds(v: &Value, word: &str) -> bool {
    std::fs::read_to_string(v["path"].as_str().unwrap()).is_ok_and(|s| s.contains(word))
}

#[test]
fn work_that_cannot_be_kept_is_told_once() {
    let _home = Home::new();
    let app = app();
    app.engine.doc.keep_safe();
    edit(&app, "one");
    until("kept", || kept(&app).iter().any(|v| holds(v, "\"one\"")));
    pn_base::output::simulate_full(&support_dir(), Some(10));
    edit(&app, "two");
    until("noticed", || app.engine.doc.unkept().is_some());
    // the person is told by the window, not in the answer to a call that it makes
    assert!(ask(&app, "person", "project_get", json!({}))["unkept"].is_null());
    let said = ask(&app, "agent:t", "project_get", json!({}))["unkept"].to_string();
    assert!(said.contains("no storage space") && said.contains("project(op=save)"), "{said}");
    assert!(ask(&app, "agent:t", "project_get", json!({}))["unkept"].is_null(), "once");
    // what was kept before is whole, and it is tried again without a further edit
    assert!(kept(&app).len() == 1 && holds(&kept(&app)[0], "\"one\"") && !holds(&kept(&app)[0], "\"two\""));
    pn_base::output::simulate_full(&support_dir(), None);
    until("tried again", || holds(&kept(&app)[0], "\"two\""));
    until("over", || app.engine.doc.unkept().is_none());
}
/// An autosave that is older than its file is not offered before one that is newer.
#[test]
fn what_is_newer_than_its_file_is_offered_first() {
    let home = Home::new();
    let apps = [app(), app()];
    let dir = home.path().parent().unwrap().join(format!("films-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let touch = |p: &Path, secs: u64| std::fs::File::options().write(true).open(p).unwrap().set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs)).unwrap();
    let save = |app: &Arc<App>, n: &str| {
        let f = dir.join(format!("{n}.pounce"));
        ask(app, "agent:t", "project", json!({"op": "save_as", "path": f, "overwrite": true}));
        edit(app, n);
        let a = ask(app, "agent:t", "project", json!({"op": "autosave"}))["autosaved"].as_str().unwrap().to_string();
        (f, a)
    };
    let (f1, a1) = save(&apps[0], "one");
    let (f2, a2) = save(&apps[1], "two");
    // two was saved after its autosave, one before; two's autosave is the last that was written
    for (p, t) in [(f1.as_path(), 1000), (Path::new(&a1), 2000), (Path::new(&a2), 3000), (f2.as_path(), 4000)] {
        touch(p, t);
    }
    let v = kept(&apps[0]);
    let order: Vec<&str> = v.iter().map(|x| x["path"].as_str().unwrap()).collect();
    assert_eq!(order, [a1.as_str(), a2.as_str()], "{v:#?}");
    assert!(v[0]["file_is_newer"].is_null() && v[1]["file_is_newer"] == true, "{v:#?}");
    let _ = std::fs::remove_dir_all(dir);
}
