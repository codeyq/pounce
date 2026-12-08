//! b-doors7: panels of others are held to what the person has agreed to, for exactly that folder, wherever their calls come from. No page is opened here but where it says so
//! (the helper `pounce-web`: cargo build -p pn-media --bin pounce-web). Nothing leaves this Mac.
use pn_base::*;
use pn_commands::doors::Door;
use pn_commands::{App, Ctx, panels};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

fn scratch() -> &'static Path {
    static D: OnceLock<PathBuf> = OnceLock::new();
    D.get_or_init(|| {
        let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("b-doors7-panels-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d.canonicalize().unwrap()
    })
}
struct K {
    app: Arc<App>,
    _home: Home,
}
fn kit() -> K {
    let home = Home::new();
    pn_commands::doors::with_all();
    let app = App::new(Engine::new());
    app.doors.set(&[Door::Panels]);
    let k = K { app, _home: home };
    k.ok("person", "timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [320, 180]}));
    k
}
impl K {
    fn by(&self, actor: &str, tool: &str, v: Value) -> Result<Value> {
        self.app.call(&Ctx { actor, ..Ctx::none() }, tool, v).map(|o| o.json)
    }
    #[track_caller]
    fn ok(&self, actor: &str, tool: &str, v: Value) -> Value {
        self.by(actor, tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}"))
    }
    #[track_caller]
    fn no(&self, actor: &str, tool: &str, v: Value) -> String {
        format!("{:#}", self.by(actor, tool, v.clone()).map(|o| panic!("{tool} {v}: {o}")).unwrap_err())
    }
    fn install(&self, at: &str, name: &str, tools: &[&str], scopes: &[&str]) {
        self.ok("person", "script", json!({"op": "panel_install", "path": folder(at, name, tools, scopes), "overwrite": true}));
    }
}
fn folder(at: &str, name: &str, tools: &[&str], scopes: &[&str]) -> PathBuf {
    let d = scratch().join(at);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("pounce-panel.json"), json!({"name": name, "entry": "index.html", "permissions": {"tools": tools, "scopes": scopes}}).to_string()).unwrap();
    std::fs::write(d.join("index.html"), "<!doctype html><html><body></body></html>").unwrap();
    d
}
/// In the name of a panel nothing is done that the person has not agreed to: the commands and the scopes of the one that is installed, of another one that takes its place those
/// of that one, of one that was removed or never was there nothing.
#[test]
fn a_panel_may_do_what_was_agreed_to() {
    let k = kit();
    let who = "agent:panel Marks";
    let mark = || k.by(who, "marker", json!({"op": "add", "at": "0s", "name": "m"}));
    assert!(mark().is_err(), "nobody has installed it");
    k.install("a", "Marks", &["marker"], &["read", "edit"]);
    mark().unwrap();
    assert!(k.no(who, "project_get", json!({})).contains("may call marker (its manifest), not project_get"));
    // whatever it is wrapped in
    for (t, a) in [("batch", json!({"ops": [{"tool": "marker", "args": {"op": "add", "at": "1s"}}]})), ("command_run", json!({"id": "marker", "args": {"op": "add", "at": "1s"}})), ("script", json!({"op": "stop"}))] {
        assert!(k.no(who, t, a).contains("one by one"), "{t}");
    }
    // another one in its place, that may look
    k.install("b", "Marks", &["marker"], &["read"]);
    assert!(format!("{:#}", mark().unwrap_err()).contains("needs the scope edit"));
    k.ok(who, "marker", json!({"op": "list"}));
    // the person's scopes for its name take away, and give nothing
    k.app.set_limits("panel Marks: all", "").unwrap();
    assert!(mark().is_err());
    k.app.set_limits("", "").unwrap();
    k.ok("person", "script", json!({"op": "panel_remove", "name": "Marks"}));
    assert!(k.by(who, "marker", json!({"op": "list"})).is_err(), "it was removed");
}
/// One that was not given files is a guest: it is told what belongs to the project, whatever commands its manifest names. One that was is told more: the person has read so.
#[test]
fn without_files_it_is_a_guest() {
    let k = kit();
    let d = scratch().join("private");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("holiday.mov"), b"").unwrap();
    let asks = [("prefs", json!({"op": "get"})), ("project", json!({"op": "recent"})), ("media_browse", json!({"op": "list", "path": d})), ("device", json!({"op": "list"}))];
    let tools: Vec<&str> = asks.iter().map(|a| a.0).collect();
    k.install("guest", "Guest", &tools, &["read", "edit", "render", "delete"]);
    for (t, a) in &asks {
        let e = k.no("agent:panel Guest", t, a.clone());
        assert!(e.contains("A panel that was not given files sees what belongs to the project"), "{t}: {e}");
    }
    k.install("given", "Given", &tools, &["read", "files"]);
    let o = k.ok("agent:panel Given", "media_browse", json!({"op": "list", "path": d}));
    assert!(o.to_string().contains("holiday.mov"), "{o}");
}
/// What is agreed to is one folder: another one that lies there by then is not installed, what is changed in the library afterwards is not opened, and what came before anything was agreed to neither.
#[test]
fn it_is_that_folder_and_no_other() {
    let k = kit();
    let d = folder("that", "That", &[], &["read"]);
    let o = k.ok("person", "script", json!({"op": "panel_install", "path": d, "dry_run": true}));
    assert!(o["panel"]["scopes"] == json!(["read"]) && o["replaces"] == false, "{o}");
    let hash = o["panel"]["mark"].clone();
    std::fs::write(d.join("index.html"), "<!doctype html><html><body>another</body></html>").unwrap();
    let e = k.no("person", "script", json!({"op": "panel_install", "path": d, "hash": hash}));
    assert!(e.contains("another one than the one that was read") && k.ok("person", "script", json!({"op": "panels"}))["panels"] == json!([]), "{e}");
    k.ok("person", "script", json!({"op": "panel_install", "path": d}));
    assert_eq!(k.ok("person", "script", json!({"op": "panels"}))["panels"][0]["agreed"], true);
    // one that may do more takes its place: that is said
    folder("that", "That", &["marker"], &["read", "edit", "delete"]);
    let o = k.ok("person", "script", json!({"op": "panel_install", "path": d, "dry_run": true}));
    assert_eq!((&o["replaces"], &o["more"]), (&json!(true), &json!({"tools": ["marker"], "scopes": ["edit", "delete"]})), "{o}");
    // changed where it lies
    let kept = support_dir().join("Panels/That");
    std::fs::write(kept.join("pounce-panel.json"), json!({"name": "That", "entry": "index.html", "permissions": {"tools": ["marker"], "scopes": ["read", "edit"]}}).to_string()).unwrap();
    assert_eq!(k.ok("person", "script", json!({"op": "panels"}))["panels"][0]["agreed"], false);
    assert!(format!("{:#}", panels::open(&k.app, "That", [100, 100], 1.0).unwrap_err()).contains("install it again"));
    assert!(k.by("agent:panel That", "marker", json!({"op": "add", "at": "0s"})).is_err(), "what it says of itself now is nobody's word");
}
/// At the command line with the person's word, and not without: a program that types there installs nothing.
#[test]
fn the_command_line_needs_a_word() {
    let k = kit();
    let d = folder("cli", "Cli", &[], &[]);
    for dry in [true, false] {
        assert!(k.no("cli", "script", json!({"op": "panel_install", "path": d, "dry_run": dry})).contains("only the person at this Mac installs a panel"));
    }
    let f = pn_media::web::panel::Folder::read(&d).unwrap();
    k.app.activity.grant("cli", &panels::token(&f));
    k.ok("cli", "script", json!({"op": "panel_install", "path": d}));
    // (that word was for this one)
    std::fs::write(d.join("more.js"), "1").unwrap();
    assert!(k.by("cli", "script", json!({"op": "panel_install", "path": d, "overwrite": true})).is_err());
    k.app.allow("review").unwrap();
    k.ok("cli", "script", json!({"op": "panel_install", "path": d, "overwrite": true}));
}
