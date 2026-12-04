//! Plug-ins of pictures as commands (fx-plugin, color-shader-plugin): what is put into the library and what is refused, whose word it takes, hot reload, versions,
//! projects that name what is not here, sealed kernels.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::plug;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pn_gpu::shader_host!();

fn by(app: &Arc<App>, who: &str, tool: &str, a: Value) -> Result<Value> {
    app.call(&Ctx { actor: who, ..Ctx::none() }, tool, a).map(|o| o.json)
}
#[track_caller]
fn ok(app: &Arc<App>, who: &str, tool: &str, a: Value) -> Value {
    by(app, who, tool, a.clone()).unwrap_or_else(|e| panic!("{who} {tool} {a}: {e:#}"))
}
#[track_caller]
fn no(app: &Arc<App>, who: &str, tool: &str, a: Value, why: &str) {
    match by(app, who, tool, a.clone()) {
        Ok(o) => panic!("{who} {tool} {a} was accepted: {o}"),
        Err(e) => assert!(format!("{e:#}").contains(why), "{who} {tool} {a}: {e:#}"),
    }
}
/// A timeline with a grey clip.
fn film() -> (Arc<App>, String) {
    let app = App::new(Engine::new());
    ok(&app, "person", "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 64]}));
    let o = ok(&app, "person", "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 4}, "mode": "append"}));
    let clip = o["video"][0].as_str().unwrap_or_else(|| panic!("{o}")).to_string();
    (app, clip)
}
/// The colour in the middle of the frame, 0..1.
fn pixel(app: &Arc<App>) -> [f64; 3] {
    let o = ok(app, "agent:t", "frame_get", json!({"op": "pixel", "at": 1, "xy": [32, 32]}));
    let find = |v: &Value| -> Option<[f64; 3]> { v.as_array().filter(|l| l.len() >= 3 && l.iter().all(Value::is_number)).map(|l| [0, 1, 2].map(|i| l[i].as_f64().unwrap())) };
    fn walk(v: &Value, f: &dyn Fn(&Value) -> Option<[f64; 3]>) -> Option<[f64; 3]> {
        f(v).or_else(|| match v {
            Value::Object(o) => o.get("rgb").and_then(f).or_else(|| o.values().find_map(|x| walk(x, f))),
            Value::Array(l) => l.iter().find_map(|x| walk(x, f)),
            _ => None,
        })
    }
    walk(o.get("pixels").unwrap_or(&o), &find).unwrap_or_else(|| panic!("{o}"))
}
fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    let k = if a.iter().any(|v| *v > 1.5) { 255.0 } else { 1.0 };
    (0..3).all(|i| (a[i] / k - b[i]).abs() < 0.02)
}
fn scratch(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/plugs").join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// A plug-in that paints one colour over the picture.
fn write(dir: &Path, id: &str, version: &str, rgb: &str) {
    std::fs::create_dir_all(dir).unwrap();
    let m = json!({"pounce_plugin": 1, "id": id, "version": version, "kind": "effect", "name": {"en": "Paint", "zh": "涂色"}, "about": {"en": "Paints.", "zh": "涂色。"}, "category": "color", "light": "display",
        "params": [{"id": "level", "name": {"en": "Level", "zh": "电平"}, "type": "float", "default": 1, "min": 0, "max": 1}]});
    std::fs::write(dir.join("plugin.json"), serde_json::to_vec_pretty(&m).unwrap()).unwrap();
    std::fs::write(dir.join("kernels.metal"), format!("float4 shade(Pixel at, Params p, Picture source) {{ return float4(float3({rgb}) * p.level, 1.0); }}\n")).unwrap();
}
fn listed(app: &Arc<App>, key: &str) -> Value {
    let o = ok(app, "agent:t", "fx", json!({"op": "list"}));
    o["plug_ins"].as_array().into_iter().flatten().find(|p| p["type"] == key).cloned().unwrap_or(Value::Null)
}
const UNREAD: &str = "was not reviewed on this Mac";

/// It is put into the library, reviewed by a person, and then an effect as any other: added, set, keyed, described, undone; a grade node; a node of a composition.
#[test]
fn a_package_becomes_an_effect() {
    let _home = Home::new();
    let (app, clip) = film();
    let dir = scratch("effect").join("paint.pounceplug");
    write(&dir, "cmd.effect", "1.0.0", "1.0, 0.0, 0.0");
    // a rehearsal puts nothing there
    let o = ok(&app, "agent:t", "fx", json!({"op": "install", "path": dir, "dry_run": true}));
    assert!(o["done"] == false && o["type"] == "plug:cmd.effect@1" && listed(&app, "plug:cmd.effect@1").is_null(), "{o}");
    let o = ok(&app, "agent:t", "fx", json!({"op": "install", "path": dir}));
    assert!(o["installed"] == "plug:cmd.effect@1" && o["reviewed"] == false && o["drawn"] == false && o["note"].as_str().unwrap().contains(UNREAD), "{o}");
    // whoever adds it now is told that it is not drawn; the picture is as it was
    let before = pixel(&app);
    let o = ok(&app, "agent:t", "fx", json!({"op": "add", "target": clip, "type": "plug:cmd.effect@1"}));
    assert!(o["plug_ins"][0].as_str().unwrap().contains(UNREAD), "{o}");
    let fx = o["fx"][0].as_str().unwrap().to_string();
    assert!(near(pixel(&app), before.map(|v| if before.iter().any(|x| *x > 1.5) { v / 255.0 } else { v })));
    let l = listed(&app, "plug:cmd.effect@1");
    ok(&app, "person", "fx", json!({"op": "review", "type": "plug:cmd.effect@1", "hash": l["hash"]}));
    assert!(near(pixel(&app), [1.0, 0.0, 0.0]), "{:?}", pixel(&app));
    // parameters, keyframes, schema, undo
    ok(&app, "agent:t", "param_set", json!({"target": fx, "values": {"level": 0.5}}));
    assert!(near(pixel(&app), [0.5, 0.0, 0.0]), "{:?}", pixel(&app));
    ok(&app, "agent:t", "param_set", json!({"target": fx, "values": {"mix": 50}}));
    ok(&app, "agent:t", "keyframe", json!({"op": "add", "target": fx, "param": "level", "at": 0, "value": 1}));
    let o = ok(&app, "agent:t", "schema_get", json!({"kind": "effect", "id": "plug:cmd.effect@1"}));
    assert!(o["params"].as_array().unwrap().iter().any(|p| p["id"] == "level" && p.to_string().contains("电平")), "{o}");
    assert!(ok(&app, "agent:t", "schema_get", json!({"kind": "effects", "text": "Paint"}))["video"].to_string().contains("plug:cmd.effect@1"));
    for _ in 0..3 {
        assert!(app.engine.doc.undo());
    }
    assert!(near(pixel(&app), [1.0, 0.0, 0.0]));
    ok(&app, "agent:t", "param_set", json!({"target": fx, "values": {"level": null}}));
    ok(&app, "agent:t", "fx", json!({"op": "remove", "fx": fx}));
    // a grade node: the id without its number is the newest version
    let o = ok(&app, "agent:t", "grade_node", json!({"op": "add", "clip": clip, "kind": "fx", "fx": "plug:cmd.effect"}));
    assert!(o.to_string().contains("node"), "{o}");
    let g = app.project().active().unwrap().video[0].clips[0].grade.clone().unwrap();
    assert!(g.nodes.iter().any(|n| n.fx == "plug:cmd.effect@1"));
    // (a node works on the numbers of its space: red of them is no red of the display, and red)
    let red = |c: [f64; 3]| c[0] > 0.9 && c[1] < 0.1 && c[2] < 0.1;
    assert!(red(pixel(&app).map(|v| v as f64)), "{:?}", pixel(&app));
    // a node of a composition
    let o = ok(&app, "agent:t", "comp", json!({"op": "create", "name": "C"}));
    let comp = o["comp"].as_str().unwrap_or_else(|| panic!("{o}")).to_string();
    ok(&app, "agent:t", "comp", json!({"op": "add", "comp": comp, "kind": "fx.plug:cmd.effect@1"}));
    assert!(ok(&app, "agent:t", "comp", json!({"op": "kinds", "kind": "fx.plug:cmd.effect@1"})).to_string().contains("level"));
    // out of the library: kept aside, kept in the project, said
    let o = ok(&app, "agent:t", "fx", json!({"op": "uninstall", "type": "plug:cmd.effect@1"}));
    assert!(o["used_here"] == 2, "{o}");
    assert!(!red(pixel(&app).map(|v| v as f64)) && listed(&app, "plug:cmd.effect@1").is_null());
    no(&app, "agent:t", "fx", json!({"op": "add", "target": clip, "type": "plug:cmd.effect@1"}), "plug:cmd.effect@1");
}
/// What a person has reviewed is known on this Mac for exactly that; an agent does not review, however it calls, and what it changes is another one.
#[test]
fn a_review_is_of_this_mac_and_of_one_package() {
    let home = Home::new();
    let (app, clip) = film();
    let dir = scratch("review").join("p.pounceplug");
    write(&dir, "cmd.review", "1.0.0", "0.0, 1.0, 0.0");
    let key = "plug:cmd.review@1";
    ok(&app, "person", "fx", json!({"op": "install", "path": dir}));
    assert_eq!(listed(&app, key)["reviewed"], false, "what comes from a file is read by a person first, whoever brings it");
    ok(&app, "person", "fx", json!({"op": "add", "target": clip, "type": key}));
    let review = json!({"op": "review", "type": key});
    for who in ["agent:t", "cli", ""] {
        no(&app, who, "fx", review.clone(), "only the person");
    }
    no(&app, "agent:t", "command_run", json!({"id": "fx", "args": review}), "only the person");
    assert!(by(&app, "agent:t", "batch", json!({"ops": [{"tool": "fx", "args": review}]})).is_err());
    app.activity.set_driver("agent:t");
    no(&app, "person", "fx", review.clone(), "only the person");
    app.activity.set_driver("");
    app.allow("all").unwrap();
    no(&app, "agent:t", "fx", review.clone(), "only the person");
    assert!(!near(pixel(&app), [0.0, 1.0, 0.0]));
    // nor does it write what is known of reviews, or a plug-in into the library
    let known = home.path().join("Plug-ins/Reviewed.json");
    for (tool, a) in [("history", json!({"op": "log", "path": known, "overwrite": true})), ("fx", json!({"op": "new", "to": home.path().join("Plug-ins/cmd.sneak@1")})), ("fx", json!({"op": "seal", "path": dir, "to": home.path().join("Plug-ins/cmd.sneak@1"), "password": "abcd"}))] {
        assert!(by(&app, "agent:t", tool, a.clone()).is_err(), "{tool} {a}");
    }
    // a rehearsed review is none; a review of something else than what was read is none
    assert_eq!(ok(&app, "person", "fx", json!({"op": "review", "type": key, "dry_run": true}))["done"], false);
    no(&app, "person", "fx", json!({"op": "review", "type": key, "hash": "0"}), "read it again");
    assert_eq!(listed(&app, key)["reviewed"], false);
    let project = app.project();
    ok(&app, "person", "fx", json!({"op": "review", "type": key, "hash": listed(&app, key)["hash"]}));
    assert!(*app.project() == *project && listed(&app, key)["reviewed"] == true && near(pixel(&app), [0.0, 1.0, 0.0]));
    // another sign of it, anywhere: another one, and the picture is as it was without
    write(&dir, "cmd.review", "1.0.1", "0.0, 0.9, 0.0");
    ok(&app, "agent:t", "fx", json!({"op": "install", "path": dir}));
    assert!(listed(&app, key)["reviewed"] == false && listed(&app, key)["version"] == "1.0.1");
    assert!(pixel(&app)[1] / pixel(&app)[0].max(1e-6) < 5.0, "{:?}", pixel(&app));
    // the person was asked about exactly this (the window, the terminal): that is their review, once
    let u = pn_commands::tools::plug::unread_plugins("fx", &json!({"op": "add", "target": clip, "type": key}));
    assert!(u.len() == 1 && u[0].name[1] == "涂色" && u[0].what[0] == "effect 1.0.1", "{u:?}");
    for wrapped in [json!({"tool": "batch", "args": {"ops": [{"tool": "fx", "args": {"op": "add", "target": clip, "type": key}}]}}), json!({"tool": "place", "args": {"source": {"kind": "generator", "generator": key}}}), json!({"tool": "library", "args": {"op": "apply", "key": format!("fx:{key}")}})] {
        assert_eq!(pn_commands::tools::plug::unread_plugins(wrapped["tool"].as_str().unwrap(), &wrapped["args"]).len(), 1, "{wrapped}");
    }
    app.activity.grant("t", &u[0].token);
    ok(&app, "agent:t", "fx", json!({"op": "add", "target": clip, "type": key}));
    assert!(listed(&app, key)["reviewed"] == true && near(pixel(&app), [0.0, 0.9, 0.0]), "{:?}", pixel(&app));
    // another Mac has not seen any of it, and has no plug-in either: the project opens, says so, keeps it and shows the picture without it
    let file = scratch("review-project").join("a.pounce");
    ok(&app, "person", "project", json!({"op": "save_as", "path": file}));
    let count = |app: &Arc<App>| app.project().active().unwrap().video[0].clips[0].fx.len();
    let n = count(&app);
    {
        let _there = Home::new();
        plug::forget(key);
        let other = App::new(Engine::new());
        ok(&other, "person", "project", json!({"op": "open", "path": file}));
        assert_eq!(count(&other), n);
        assert!(!near(pixel(&other), [0.0, 0.9, 0.0]));
        let o = ok(&other, "agent:t", "project", json!({"op": "validate"}));
        assert!(o.to_string().contains("cmd.review@1 is not on this Mac"), "{o}");
        // it is there again as soon as it is, with the values that it had
        ok(&other, "person", "fx", json!({"op": "install", "path": dir}));
        assert!(ok(&other, "agent:t", "project", json!({"op": "validate"})).to_string().contains("cmd.review@1 was not reviewed"));
        ok(&other, "person", "fx", json!({"op": "review", "type": key}));
        assert!(near(pixel(&other), [0.0, 0.9, 0.0]) && !ok(&other, "agent:t", "project", json!({"op": "validate"})).to_string().contains("cmd.review"));
    }
}
/// What is written in a folder that is followed is seen at once; what is wrong there is told, and the last one that was sound is drawn on.
#[test]
fn what_is_changed_is_seen_at_once() {
    let _home = Home::new();
    let (app, clip) = film();
    let dir = scratch("hot").join("hot.pounceplug");
    write(&dir, "cmd.hot", "1.0.0", "1.0, 0.0, 0.0");
    let key = "plug:cmd.hot@1";
    ok(&app, "person", "fx", json!({"op": "install", "path": dir, "follow": true}));
    ok(&app, "person", "fx", json!({"op": "add", "target": clip, "type": key}));
    ok(&app, "person", "fx", json!({"op": "review", "type": key, "follow": true}));
    assert!(near(pixel(&app), [1.0, 0.0, 0.0]));
    let until = |what: &str, f: &dyn Fn() -> bool| {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed() < Duration::from_secs(20), "{what} was not seen");
            std::thread::sleep(Duration::from_millis(50));
        }
        t.elapsed()
    };
    write(&dir, "cmd.hot", "1.0.0", "0.0, 0.0, 1.0");
    // (nothing is asked of the library here: it is watched)
    let took = until("another colour", &|| plug::find(key).is_some_and(|p| p.package.msl.contains("0.0f, 0.0f, 1.0f")));
    println!("seen after {took:?}");
    assert!(near(pixel(&app), [0.0, 0.0, 1.0]));
    // a new parameter is there at once, what was set stays
    let o = app.project().active().unwrap().video[0].clips[0].fx[0].id;
    ok(&app, "agent:t", "param_set", json!({"target": format!("fx:{o}"), "values": {"level": 0.5}}));
    // a mistake: told, and drawn as before
    std::fs::write(dir.join("kernels.metal"), "float4 shade(Pixel at, Params p, Picture source) { return nowhere; }").unwrap();
    until("a mistake", &|| pn_engine::plug::known(key).is_some_and(|k| k.problem.contains("there is no 'nowhere' here")));
    assert!(listed(&app, key)["problem"].as_str().unwrap().contains("kernels.metal: name error at line 1") && near(pixel(&app), [0.0, 0.0, 0.5]));
    write(&dir, "cmd.hot", "1.0.0", "0.0, 1.0, 1.0");
    until("the mend", &|| pn_engine::plug::known(key).is_some_and(|k| k.problem.is_empty()));
    assert!(near(pixel(&app), [0.0, 0.5, 0.5]));
    // followed without the word of a person: every change waits for a review
    let dir = scratch("hot-agent").join("hot.pounceplug");
    write(&dir, "cmd.hotter", "1.0.0", "1.0, 0.0, 0.0");
    ok(&app, "agent:t", "fx", json!({"op": "install", "path": dir, "follow": true}));
    ok(&app, "person", "fx", json!({"op": "review", "type": "plug:cmd.hotter@1"}));
    assert_eq!(listed(&app, "plug:cmd.hotter@1")["reviewed"], true);
    write(&dir, "cmd.hotter", "1.0.0", "0.0, 1.0, 0.0");
    until("the change", &|| plug::find("plug:cmd.hotter@1").is_some_and(|p| !p.reviewed));
    // one that comes to the same name from another folder is not what the person follows
    let other = scratch("hot-other").join("hot.pounceplug");
    write(&other, "cmd.hot", "1.0.0", "0.2, 0.9, 0.1");
    ok(&app, "agent:t", "fx", json!({"op": "install", "path": other, "follow": true}));
    assert!(listed(&app, key)["reviewed"] == false && !near(pixel(&app), [0.1, 0.45, 0.05]));
}
/// Malformed packages are refused in words, and nothing of them is put anywhere.
#[test]
fn malformed_packages_are_refused() {
    let home = Home::new();
    let (app, _) = film();
    let at = scratch("bad");
    let dir = at.join("p.pounceplug");
    let try_it = |why: &str| {
        for dry in [true, false] {
            no(&app, "agent:t", "fx", json!({"op": "install", "path": dir, "dry_run": dry}), why);
        }
        let lib = home.path().join("Plug-ins");
        let there: Vec<_> = std::fs::read_dir(&lib).into_iter().flatten().flatten().filter(|e| !["Reviewed.json", "Compiled.json", ".Removed"].iter().any(|n| e.file_name() == *n)).collect();
        assert!(there.is_empty(), "{why}: {there:?}");
    };
    no(&app, "agent:t", "fx", json!({"op": "install", "path": at.join("nothing")}), "there is nothing at");
    std::fs::create_dir_all(&dir).unwrap();
    try_it("there is no plugin.json in it");
    std::fs::write(dir.join("plugin.json"), "{").unwrap();
    try_it("plugin.json");
    write(&dir, "cmd.bad", "1.0.0", "1.0, 0.0, 0.0");
    std::fs::remove_file(dir.join("kernels.metal")).unwrap();
    try_it("there is no file 'kernels.metal'");
    // a way out of the folder
    std::os::unix::fs::symlink("/etc/hosts", dir.join("kernels.metal")).unwrap();
    try_it("is no file of its own");
    std::fs::remove_file(dir.join("kernels.metal")).unwrap();
    std::fs::write(dir.join("kernels.metal"), [0xff, 0xfe, 0x00]).unwrap();
    try_it("is no text");
    std::fs::write(dir.join("kernels.metal"), "x".repeat(200_000)).unwrap();
    try_it("is longer than");
    std::fs::write(dir.join("kernels.metal"), "kernel void shade(device float* x [[buffer(0)]]) { while (true) {} }").unwrap();
    try_it("kernels.metal: syntax error at line 1, column 1");
    std::fs::write(dir.join("kernels.metal"), "float4 shade(Pixel at, Params p, Picture source) { while (true) {} return float4(0); }").unwrap();
    try_it("end that is known");
    std::fs::write(at.join("x.txt"), "x").unwrap();
    no(&app, "agent:t", "fx", json!({"op": "install", "path": at.join("x.txt")}), "is no plug-in");
}
/// Of versions: a newer one of the same first number takes the place, another first number stands beside it, what projects could not use is refused.
#[test]
fn versions_are_kept_apart() {
    let _home = Home::new();
    let (app, clip) = film();
    let dir = scratch("versions").join("v.pounceplug");
    let put = |v: &str, rgb: &str| write(&dir, "cmd.version", v, rgb);
    put("1.0.0", "1.0, 0.0, 0.0");
    ok(&app, "person", "fx", json!({"op": "install", "path": dir}));
    ok(&app, "person", "fx", json!({"op": "review", "type": "plug:cmd.version@1"}));
    ok(&app, "person", "fx", json!({"op": "add", "target": clip, "type": "plug:cmd.version"}));
    // the same version that is another one
    put("1.0.0", "0.0, 1.0, 0.0");
    no(&app, "person", "fx", json!({"op": "install", "path": dir}), "raise its version");
    put("2.0.0", "0.0, 1.0, 0.0");
    ok(&app, "person", "fx", json!({"op": "install", "path": dir}));
    assert!(listed(&app, "plug:cmd.version@1")["version"] == "1.0.0" && listed(&app, "plug:cmd.version@2")["version"] == "2.0.0");
    assert!(near(pixel(&app), [1.0, 0.0, 0.0]), "a project stays with the version that it was made with");
    put("1.2.0", "0.5, 0.0, 0.0");
    let o = ok(&app, "person", "fx", json!({"op": "install", "path": dir}));
    assert_eq!(o["replaces"], "1.0.0");
    // (what it was is kept aside)
    let aside = pn_engine::plug::folder().join(".Removed/cmd.version@1");
    assert!(std::fs::read_to_string(aside.join("kernels.metal")).unwrap().contains("1.0, 0.0, 0.0"));
    put("1.1.0", "0.4, 0.0, 0.0");
    no(&app, "person", "fx", json!({"op": "install", "path": dir}), "which is newer");
    // a parameter that is gone
    put("1.3.0", "0.5, 0.0, 0.0");
    let m: Value = serde_json::from_slice(&std::fs::read(dir.join("plugin.json")).unwrap()).unwrap();
    let mut x = m.clone();
    x["params"][0]["id"] = "other".into();
    std::fs::write(dir.join("plugin.json"), x.to_string()).unwrap();
    std::fs::write(dir.join("kernels.metal"), "float4 shade(Pixel at, Params p, Picture source) { return float4(p.other); }").unwrap();
    no(&app, "person", "fx", json!({"op": "install", "path": dir}), "the parameter 'level' is gone");
    let o = ok(&app, "person", "fx", json!({"op": "install", "path": dir, "overwrite": true}));
    assert!(o["breaks"][0].as_str().unwrap().contains("'level'"), "{o}");
}
/// A shader of a person: one file, added to a clip or a node in one call; its mistakes are told by file, line and kind.
#[test]
fn a_shader_is_added_from_its_file() {
    let _home = Home::new();
    let (app, clip) = film();
    let dir = scratch("shader");
    let f = dir.join("Cmd Swap.metal");
    std::fs::write(&f, "/*{\"light\": \"display\", \"params\": [{\"id\": \"k\", \"name\": {\"en\": \"Amount\", \"zh\": \"强度\"}, \"type\": \"float\", \"default\": 1, \"min\": 0, \"max\": 1}]}*/\nfloat4 shade(Pixel at, Params p, Picture source) {\n    float4 c = source.sample(at.uv);\n    return float4(mix(c.rgb, float3(0.0, 0.0, 1.0), p.k), c.a);\n}\n").unwrap();
    ok(&app, "person", "fx", json!({"op": "add", "target": clip, "type": "shader", "path": f}));
    let key = "plug:shader.cmd-swap@1";
    assert_eq!(app.project().active().unwrap().video[0].clips[0].fx[0].kind, key);
    ok(&app, "person", "fx", json!({"op": "review", "type": key}));
    assert!(near(pixel(&app), [0.0, 0.0, 1.0]), "{:?}", pixel(&app));
    // once more: it is there
    ok(&app, "person", "fx", json!({"op": "add", "target": clip, "type": "shader", "path": f}));
    assert_eq!(listed(&app, key)["reviewed"], true);
    std::fs::write(&f, "float4 shade(Pixel at, Params p, Picture source) {\n    return source.sample(at.uw);\n}\n").unwrap();
    no(&app, "person", "fx", json!({"op": "add", "target": clip, "type": "shader", "path": f}), "Cmd Swap.metal: name error at line 2, column 29");
    no(&app, "person", "fx", json!({"op": "add", "target": clip, "type": "gaussian_blur", "path": f}), "path goes with type=shader");
    // another text of the same version takes its place with a word alone, and is another one
    std::fs::write(&f, "float4 shade(Pixel at, Params p, Picture source) {\n    return float4(0.0, 1.0, 0.0, 1.0);\n}\n").unwrap();
    no(&app, "person", "fx", json!({"op": "add", "target": clip, "type": "shader", "path": f}), "the parameter 'k' is gone");
    ok(&app, "person", "fx", json!({"op": "add", "target": clip, "type": "shader", "path": f, "overwrite": true}));
    assert!(listed(&app, key)["reviewed"] == false && !near(pixel(&app), [0.0, 1.0, 0.0]));
    // one that is followed is drawn as it is written
    let live = dir.join("Cmd Live.metal");
    let say = |rgb: &str| std::fs::write(&live, format!("/*{{\"light\": \"display\"}}*/\nfloat4 shade(Pixel at, Params p, Picture source) {{ return float4({rgb}, 1.0); }}\n")).unwrap();
    say("1.0, 0.0, 0.0");
    ok(&app, "person", "fx", json!({"op": "add", "target": clip, "type": "shader", "path": live, "follow": true}));
    ok(&app, "person", "fx", json!({"op": "review", "type": "plug:shader.cmd-live@1", "follow": true}));
    assert!(near(pixel(&app), [1.0, 0.0, 0.0]), "{:?}", pixel(&app));
    say("0.0, 1.0, 1.0");
    let t = Instant::now();
    while !plug::find("plug:shader.cmd-live@1").is_some_and(|p| p.package.msl.contains("0.0f, 1.0f, 1.0f")) {
        assert!(t.elapsed() < Duration::from_secs(20), "the change was not seen");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(near(pixel(&app), [0.0, 1.0, 1.0]), "{:?}", pixel(&app));
    // one to begin with
    let o = ok(&app, "agent:t", "fx", json!({"op": "new", "to": dir.join("Mine.pounceplug"), "kind": "transition", "name": "Mine"}));
    assert!(o["plugin"]["id"] == "own.mine", "{o}");
    assert_eq!(ok(&app, "agent:t", "fx", json!({"op": "install", "path": dir.join("Mine.pounceplug")}))["kind"], "transition");
}
/// Sealed kernels are drawn where the password was given, and read by nobody.
#[test]
fn sealed_kernels_are_drawn_and_not_read() {
    let home = Home::new();
    let (app, clip) = film();
    let at = scratch("sealed");
    write(&at.join("open.pounceplug"), "cmd.sealed", "1.0.0", "0.25, 0.5, 0.75");
    let to = at.join("shut.pounceplug");
    no(&app, "agent:t", "fx", json!({"op": "seal", "path": at.join("open.pounceplug"), "to": to, "password": "abc"}), "at least four");
    ok(&app, "agent:t", "fx", json!({"op": "seal", "path": at.join("open.pounceplug"), "to": to, "password": "open sesame é"}));
    let all = |d: &Path| -> String { std::fs::read_dir(d).unwrap().flatten().map(|e| String::from_utf8_lossy(&std::fs::read(e.path()).unwrap_or_default()).into_owned()).collect() };
    assert!(!all(&to).contains("float4") && !all(&to).contains("0.25") && !to.join("kernels.metal").exists());
    let key = "plug:cmd.sealed@1";
    let o = ok(&app, "person", "fx", json!({"op": "install", "path": to}));
    assert!(o["sealed"] == true && o["drawn"] == false && o["why"].as_str().unwrap().contains("is sealed"), "{o}");
    ok(&app, "person", "fx", json!({"op": "add", "target": clip, "type": key}));
    ok(&app, "person", "param_set", json!({"target": format!("fx:{}", app.project().active().unwrap().video[0].clips[0].fx[0].id), "values": {"level": 1.0}}));
    no(&app, "person", "fx", json!({"op": "review", "type": key, "password": "open sesame"}), "not the password");
    ok(&app, "person", "fx", json!({"op": "review", "type": key, "password": "open sesame e\u{301}"}));
    assert!(near(pixel(&app), [0.25, 0.5, 0.75]), "{:?}", pixel(&app));
    // nobody reads them: not in the list, not in the library, not in the log
    let o = ok(&app, "agent:t", "fx", json!({"op": "list", "type": key}));
    assert!(o["kernels"].is_string() && !o.to_string().contains("shade("), "{o}");
    let lib = home.path().join("Plug-ins");
    for d in [lib.clone(), lib.join("cmd.sealed@1")] {
        let t = all(&d);
        assert!(!t.contains("shade(") && !t.contains("sesame"), "{}", d.display());
    }
    assert!(!ok(&app, "agent:t", "history", json!({"op": "log", "limit": 50})).to_string().contains("sesame"));
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(lib.join("Keys.json")).unwrap().permissions().mode() & 0o777, 0o600);
    // added with its password in one call
    ok(&app, "person", "fx", json!({"op": "uninstall", "type": key}));
    let o = ok(&app, "person", "fx", json!({"op": "add", "target": clip, "type": "shader", "path": to, "password": "open sesame é"}));
    assert!(o["fx"].is_array() && listed(&app, key)["sealed"] == true, "{o}");
    // damaged ones are told
    let f = to.join("kernels.sealed");
    let t = std::fs::read_to_string(&f).unwrap();
    std::fs::write(&f, t.replace("\"data\": \"", "\"data\": \"AAAA")).unwrap();
    no(&app, "person", "fx", json!({"op": "install", "path": to, "overwrite": true, "password": "open sesame é"}), "not the password");
}
