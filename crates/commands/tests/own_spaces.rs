//! cm-custom-spaces: a space of one's own by primaries, white point and curve, or by a pair of LUTs, in the user library. Registered sRGB and S-Log3 render as
//! the built-in ones do, as input, as working and as output space; what is no space is refused and leaves nothing; the library is read when Pounce starts.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_media::{Image, ImageFormat};
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

struct Rig {
    app: Arc<App>,
    dir: std::path::PathBuf,
    media: String,
    clip: String,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    fn new(name: &str) -> Rig {
        let _home = pn_base::Home::new();
        let dir = std::env::temp_dir().join(format!("pounce-spaces-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let px = (0..160 * 90).map(|i| { let (x, y) = ((i % 160) as f32 / 160.0, (i / 160) as f32 / 90.0); [0.05 + 0.9 * x, 0.1 + 0.8 * y, 0.7 - 0.5 * x * y, 1.0] }).collect();
        let still = dir.join("still.png");
        pn_media::save_image(&still, &Image { w: 160, h: 90, px, color_space: "srgb".into() }, ImageFormat::Png16, 1.0).unwrap();
        let mut r = Rig { app: App::new(Engine::new()), dir, media: String::new(), clip: String::new(), _home };
        r.ok("project", json!({"op": "new", "name": "S", "rate": "25", "size": [160, 90], "discard": true}));
        r.ok("media_import", json!({"paths": [still]}));
        r.media = format!("media:{}", r.app.project().media.keys().next().unwrap());
        r.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [160, 90]}));
        let m = r.media.clone();
        r.clip = r.ok("place", json!({"source": {"media": m, "in": "0", "out": "2"}, "mode": "append"}))["video"][0].as_str().unwrap().into();
        r
    }
    fn ok(&self, tool: &str, a: Value) -> Value {
        pn_gpu::autorelease(|| self.app.call(&Ctx::none(), tool, a.clone())).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn no(&self, tool: &str, a: Value) -> String {
        match self.app.call(&Ctx::none(), tool, a.clone()) {
            Ok(o) => panic!("{tool} {a}: {}", o.json),
            Err(e) => format!("{e:#}"),
        }
    }
    fn register(&self, def: Value) -> Value {
        self.ok("color_manage", json!({"op": "register", "def": def}))
    }
    fn frame(&self) -> Vec<[f32; 4]> {
        let q = self.app.project().active().unwrap().clone();
        self.app.engine.render_frame(&q, Time::ZERO, &pn_render::RenderOpts::new(160, 90)).unwrap().px
    }
    /// The frame with the still taken for a space, worked on and shown in others.
    fn in_spaces(&self, input: &str, working: &str, output: &str) -> Vec<[f32; 4]> {
        self.ok("color_manage", json!({"op": "input", "ids": [self.media], "space": input}));
        self.ok("color_manage", json!({"op": "set", "values": {"working": working, "output": output}}));
        self.frame()
    }
}
fn far(a: &[[f32; 4]], b: &[[f32; 4]]) -> f32 {
    a.iter().zip(b).flat_map(|(a, b)| (0..3).map(|c| (a[c] - b[c]).abs()).collect::<Vec<_>>()).fold(0.0, f32::max)
}
fn srgb(id: &str) -> Value {
    json!({"id": id, "name": "My sRGB", "primaries": [[0.64, 0.33], [0.30, 0.60], [0.15, 0.06]], "white": "D65", "curve": {"gamma": 2.4, "offset": 0.055, "slope": 12.92, "cut": 0.0031308}})
}
fn slog3(id: &str) -> Value {
    json!({"id": id, "name": "My S-Log3", "primaries": [[0.766, 0.275], [0.225, 0.800], [0.089, -0.087]], "white": [0.3127, 0.3290],
        "curve": {"log": {"a": 1.0 / 0.19, "b": 0.01 / 0.19, "c": 261.5 / 1023.0, "d": 420.0 / 1023.0, "e": (171.2102946929 - 95.0) / 0.01125 / 1023.0, "f": 95.0 / 1023.0, "cut": 0.01125, "base": 10}}})
}
#[test]
fn registered_spaces_render_as_the_built_in_ones() {
    let r = Rig::new("equal");
    let o = r.register(srgb("own-srgb"));
    assert!(o["space"] == "own-srgb" && o["same_as"] == "srgb" && std::path::Path::new(o["file"].as_str().unwrap()).exists(), "{o}");
    assert_eq!(r.register(slog3("own-slog3"))["same_as"], "slog3-sgamut3cine");
    for (what, a, b) in [
        ("input sRGB", ("own-srgb", "davinci-intermediate", "rec709"), ("srgb", "davinci-intermediate", "rec709")),
        ("input S-Log3", ("own-slog3", "davinci-intermediate", "rec709"), ("slog3-sgamut3cine", "davinci-intermediate", "rec709")),
        ("output sRGB", ("slog3-sgamut3cine", "davinci-intermediate", "own-srgb"), ("slog3-sgamut3cine", "davinci-intermediate", "srgb")),
        ("working S-Log3", ("slog3-sgamut3cine", "own-slog3", "rec709"), ("slog3-sgamut3cine", "slog3-sgamut3cine", "rec709")),
        ("HDR", ("own-slog3", "davinci-intermediate", "pq"), ("slog3-sgamut3cine", "davinci-intermediate", "pq")),
        ("output S-Log3", ("own-srgb", "davinci-intermediate", "own-slog3"), ("srgb", "davinci-intermediate", "slog3-sgamut3cine")),
    ] {
        r.ok("param_set", json!({"target": format!("node:{}/1", r.clip.trim_start_matches("clip:")), "values": {"exposure": 0.4, "contrast": 1.1}}));
        let (x, y) = (r.in_spaces(a.0, a.1, a.2), r.in_spaces(b.0, b.1, b.2));
        assert!(far(&x, &y) < 1e-4, "{what}: {}", far(&x, &y));
        let plain = r.in_spaces("rec709", "davinci-intermediate", "rec709");
        assert!(what == "input sRGB" || far(&y, &plain) > 0.02, "{what}: the test sees a difference");
    }
    // a file in it: its profile is that of the built-in one, but for the name; and it is read again as what it is
    let file = |out: &str, name: &str| {
        r.in_spaces("srgb", "davinci-intermediate", out);
        let f = r.dir.join(name);
        r.ok("frame_save", json!({"op": "frame", "at": ["0"], "path": f}));
        pn_media::load_image(&f).unwrap()
    };
    let (x, y) = (file("own-srgb", "own.png"), file("srgb", "built.png"));
    assert!(far(&x.px, &y.px) < 1e-4 && plain(&x.color_space) == "own-srgb" && y.color_space == "srgb", "{} {}", x.color_space, y.color_space);
    // a node and an effect that convert
    r.ok("color_manage", json!({"op": "set", "values": {"working": "davinci-intermediate", "output": "rec709"}}));
    r.ok("fx", json!({"op": "add", "target": r.clip, "type": "color_space_transform"}));
    let fx = format!("fx:{}", r.app.project().active().unwrap().video[0].clips[0].fx[0].id);
    let with = |i: &str, o: &str| {
        r.ok("param_set", json!({"target": fx, "values": {"in_space": i, "out_space": o}}));
        r.frame()
    };
    let (x, y) = (with("own-slog3", "own-srgb"), with("slog3-sgamut3cine", "srgb"));
    assert!(far(&x, &y) < 1e-4 && far(&x, &with("", "")) > 0.02);
    with("own-slog3", "own-srgb");
    // it is known wherever spaces are named
    let o = r.ok("color_manage", json!({"op": "spaces"}));
    let mine: Vec<&Value> = o["spaces"].as_array().unwrap().iter().filter(|s| !s["own"].is_null()).collect();
    assert!(mine.iter().any(|s| s["called"] == "own-srgb" && s["name"] == "My sRGB" && s["kind"] == "Display" && s["scene_referred"] == false), "{mine:?}");
    assert!(mine.iter().any(|s| s["called"] == "own-slog3" && s["kind"] == "Camera" && s["scene_referred"] == true && s["own"]["curve"]["log"]["base"] == 2), "{mine:?}");
    r.ok("color_manage", json!({"op": "rule_set", "match": "own-slog3", "mode": "managed"}));
    let o = r.ok("select", json!({"clips": ["space:own-slog3"]}));
    assert_eq!(o["count"], 0, "{o}");
    r.ok("color_manage", json!({"op": "input", "ids": [r.media], "space": "own-slog3"}));
    assert_eq!(r.ok("select", json!({"clips": ["space:own-slog3"]}))["count"], 1);
    // the project names it and is whole
    assert!(colour_ids::unknown(&r.app.project()).is_empty());
    // taken out of the library: the project carries what it uses, and what it does not is no name any more
    let was = r.frame();
    let o = r.ok("color_manage", json!({"op": "unregister", "space": "own-slog3"}));
    assert!(o["carried_by_project"][0].as_str().is_some_and(|x| plain(x) == "own-slog3"), "{o}");
    r.ok("color_manage", json!({"op": "unregister", "space": "own-srgb"}));
    assert!(far(&r.frame(), &was) == 0.0 && colour_ids::unknown(&r.app.project()).is_empty());
    r.ok("color_manage", json!({"op": "input", "ids": [r.media], "space": "own-slog3"}));
    r.ok("fx", json!({"op": "remove", "fx": fx}));
    assert!(r.no("color_manage", json!({"op": "set", "values": {"output": "own-srgb"}})).contains("unknown color space"));
}
fn plain(id: &str) -> &str {
    pn_color::own::plain(id)
}
/// Every name in the project gets its mark, wherever it stands, and the project carries what it names and nothing else.
#[test]
fn a_project_carries_what_it_names() {
    let r = Rig::new("carries");
    for (n, g) in [("c-one", 2.1), ("c-two", 2.3), ("c-three", 1.9)] {
        r.register(json!({"id": n, "primaries": "rec709", "curve": {"gamma": g}, "kind": "display"}));
    }
    let carried = || { let mut v: Vec<String> = r.app.project().spaces.iter().map(|s| plain(&s.id).to_string()).collect(); v.sort(); v };
    let marks = || {
        let mut v = vec![];
        own_spaces::each(&r.app.project(), &mut |s| if s.starts_with("c-") { v.push(s.to_string()) });
        v
    };
    assert!(carried().is_empty(), "what is only in the library is not carried");
    let clip = r.clip.trim_start_matches("clip:").to_string();
    r.ok("color_manage", json!({"op": "input", "ids": [r.media], "space": "c-one"}));
    assert_eq!(carried(), ["c-one"]);
    assert_eq!(r.app.project().spaces[0].def["curve"]["gamma"], 2.1);
    // settings, rules, what LUTs take, the timeline, nodes, effects, versions, stills, groups, jobs, compositions
    r.ok("color_manage", json!({"op": "set", "values": {"working": "c-two", "output": "c-three"}}));
    r.ok("color_manage", json!({"op": "rule_set", "match": "c-one", "mode": "managed"}));
    r.ok("timeline", json!({"op": "settings", "values": {"output": "c-three"}}));
    r.ok("grade_node", json!({"op": "add", "clip": r.clip, "kind": "transform"}));
    let node = r.app.project().active().unwrap().video[0].clips[0].grade.as_ref().unwrap().nodes.iter().find(|n| n.kind == NodeType::Transform).unwrap().id;
    r.ok("param_set", json!({"target": format!("node:{clip}/{node}"), "values": {"in_space": "c-two", "out_space": "c-one"}}));
    r.ok("fx", json!({"op": "add", "target": r.clip, "type": "color_space_transform", "values": {"in_space": "c-two"}}));
    r.ok("grade_version", json!({"op": "add", "clips": [r.clip], "name": "other"}));
    r.ok("still", json!({"op": "grab", "clip": r.clip, "name": "s"}));
    r.ok("render", json!({"op": "add", "path": r.dir.join("x.png"), "start": false, "settings": {"kind": "still", "image_format": "png16", "color_space": "c-two"}}));
    r.ok("render", json!({"op": "set", "job": "job:0", "values": {"color_space": "c-three"}}));
    let g = r.ok("grade_group", json!({"op": "add", "clips": [r.clip], "name": "G"}))["group"].as_str().unwrap().to_string();
    let n = r.ok("grade_group", json!({"op": "grade", "group": g, "side": "after"}))["nodes"][0].as_str().unwrap().to_string();
    r.ok("grade_node", json!({"op": "add", "clip": g, "after": n, "kind": "transform"}));
    let gn = r.app.project().groups[0].post.as_ref().unwrap().nodes.iter().find(|n| n.kind == NodeType::Transform).unwrap().id;
    r.ok("param_set", json!({"target": format!("node:{}/{gn}", g.trim_start_matches("group:")), "values": {"in_space": "c-three"}}));
    // wherever it stands in the file: no name without its mark
    fn bare(v: &Value, way: &str, out: &mut Vec<String>) {
        match v {
            Value::String(s) if ["c-one", "c-two", "c-three"].contains(&s.as_str()) => out.push(way.into()),
            Value::Array(l) => l.iter().enumerate().for_each(|(i, x)| bare(x, &format!("{way}/{i}"), out)),
            Value::Object(m) => m.iter().filter(|(k, _)| *k != "spaces").for_each(|(k, x)| bare(x, &format!("{way}/{k}"), out)),
            _ => {}
        }
    }
    let mut left = vec![];
    bare(&serde_json::to_value(&*r.app.project()).unwrap(), "", &mut left);
    assert!(left.is_empty(), "{left:?}");
    let v = marks();
    assert!(v.len() >= 14 && v.iter().all(|n| pn_color::own::own_space(n).is_some_and(|o| o.marked() == *n)), "{v:?}");
    assert_eq!(carried(), ["c-one", "c-three", "c-two"]);
    assert!(colour_ids::unknown(&r.app.project()).is_empty() && pn_model::validate::validate(&r.app.project()).is_empty());
    // a rehearsal and a batch say the same names as what is stored
    let o = r.ok("batch", json!({"dry_run": true, "ops": [{"tool": "color_manage", "args": {"op": "set", "values": {"output": "c-one"}}}]}));
    assert!(o.to_string().contains("c-one@"), "{o}");
    // what nothing names is not carried: one step, undone with it
    let before = r.app.project();
    let still = format!("still:{}", r.app.project().stills[0].id);
    r.ok("batch", json!({"ops": [
        {"tool": "color_manage", "args": {"op": "input", "ids": [r.media], "space": "auto"}},
        {"tool": "color_manage", "args": {"op": "rule_remove", "match": "c-one"}},
        {"tool": "edit", "args": {"op": "delete", "clips": [r.clip]}},
        {"tool": "still", "args": {"op": "remove", "id": still}},
    ]}));
    assert_eq!(carried(), ["c-three", "c-two"]);
    assert!(r.app.engine.doc.undo() && *r.app.project() == *before);
    // saved and opened: the same
    let f = r.dir.join("p.pounce");
    r.ok("project", json!({"op": "save_as", "path": f}));
    let p = pn_model::serialize::load_project(&f).unwrap();
    assert!(p.spaces == before.spaces && p.color == before.color && p.foreign.notes.is_empty(), "{:?}", p.foreign.notes);
    // into another project, by its clips and as a whole
    let other = Rig::new("carries-other");
    r.ok("edit", json!({"op": "copy", "clips": [r.clip]}));
    let load = r.app.clipboard();
    assert!(load["spaces"].as_array().is_some_and(|v| v.len() == 3));
    other.app.set_clipboard(load);
    other.ok("edit", json!({"op": "paste", "at": "20", "dtrack": 0}));
    let mut v: Vec<String> = other.app.project().spaces.iter().map(|s| plain(&s.id).to_string()).collect();
    v.sort();
    assert!(v.contains(&"c-one".to_string()) && v.contains(&"c-two".to_string()), "what the pasted clips name: {v:?}");
}
/// The text of a project file in which a definition is another one, that was never seen in this process.
fn with_definition(file: &std::path::Path, name: &str, gamma: f64) -> (String, String) {
    let text = std::fs::read_to_string(file).unwrap();
    let mut v: Value = serde_json::from_str(&text).unwrap();
    let s = v["spaces"].as_array_mut().unwrap().iter_mut().find(|s| plain(s["id"].as_str().unwrap()) == name).unwrap();
    let was = s["id"].as_str().unwrap().to_string();
    s["def"]["curve"]["gamma"] = json!(gamma);
    let new = pn_engine::spaces::parse(&s["def"], None).unwrap().0.marked();
    (serde_json::to_string(&v).unwrap().replace(&was, &new), new)
}
/// On another Mac: the library has nothing of the name, and what the project carries is used, and that is said; then it has another one, and the project
/// keeps its own, and that is said; which of them counts is chosen.
#[test]
fn another_mac_shows_the_same() {
    let r = Rig::new("mac");
    r.register(json!({"id": "mac-space", "name": "Mac Space", "primaries": "rec709", "curve": {"gamma": 2.05}, "kind": "display"}));
    r.ok("color_manage", json!({"op": "input", "ids": [r.media], "space": "mac-space"}));
    let f = r.dir.join("p.pounce");
    r.ok("project", json!({"op": "save_as", "path": f}));
    let (text, marked) = with_definition(&f, "mac-space", 1.7316);
    let given = r.dir.join("given.pounce");
    std::fs::write(&given, text).unwrap();
    // what it is to look like: the same curve by another name
    r.register(json!({"id": "mac-plain", "primaries": "rec709", "curve": {"gamma": 1.7316}, "kind": "display"}));
    r.ok("color_manage", json!({"op": "input", "ids": [r.media], "space": "mac-plain"}));
    let want = r.frame();
    r.ok("color_manage", json!({"op": "input", "ids": [r.media], "space": "mac-space"}));
    assert!(far(&want, &r.frame()) > 0.02);
    // the other Mac
    let other = pn_base::Home::new();
    assert!(pn_engine::spaces::library().spaces.is_empty());
    assert!(pn_color::find_space(&marked).is_none(), "nothing knows it yet");
    let app = App::new(Engine::new());
    let ok = |tool: &str, a: Value| pn_gpu::autorelease(|| app.call(&Ctx::none(), tool, a.clone())).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
    let frame = || {
        let q = app.project().active().unwrap().clone();
        app.engine.render_frame(&q, Time::ZERO, &pn_render::RenderOpts::new(160, 90)).unwrap().px
    };
    let o = ok("project", json!({"op": "open", "path": given, "discard": true}));
    assert!(o.to_string().contains("its colour space 'Mac Space' is not in the library, the definition that it carries is used"), "{o}");
    assert!(far(&frame(), &want) == 0.0 && colour_ids::unknown(&app.project()).is_empty());
    let spaces = || ok("color_manage", json!({"op": "spaces"}))["spaces"].as_array().unwrap().iter().find(|s| s["called"] == "mac-space").cloned().unwrap_or(Value::Null);
    let s = spaces();
    assert!(s["id"] == marked && s["in_project"] == true && s["in_library"] == "none of this name", "{s}");
    // its name means its own here, also in an edit, and it is written as it was
    let m = format!("media:{}", app.project().media.keys().next().unwrap());
    ok("color_manage", json!({"op": "input", "ids": [m], "space": "auto"}));
    assert!(app.project().spaces.is_empty());
    assert!(app.engine.doc.undo());
    ok("color_manage", json!({"op": "input", "ids": [m], "space": "mac-space"}));
    assert!(app.project().media.values().next().unwrap().color_space_override == marked);
    let again = r.dir.join("again.pounce");
    ok("project", json!({"op": "save_as", "path": again}));
    assert_eq!(pn_model::serialize::load_project(&again).unwrap().spaces, app.project().spaces);
    // nothing to choose from yet
    let no = |tool: &str, a: Value| match app.call(&Ctx::none(), tool, a.clone()) {
        Ok(o) => panic!("{tool} {a}: {}", o.json),
        Err(e) => format!("{e:#}"),
    };
    assert!(no("color_manage", json!({"op": "adopt", "space": "mac-space"})).contains("the library has no colour space 'mac-space'"));
    assert!(no("color_manage", json!({"op": "adopt", "space": "srgb"})).contains("no colour space 'srgb' of its own"));
    // the library has another one of the name
    ok("color_manage", json!({"op": "register", "def": {"id": "mac-space", "primaries": "rec709", "curve": {"gamma": 2.9}, "kind": "display"}}));
    assert!(far(&frame(), &want) == 0.0, "the project keeps its own");
    let o = ok("project", json!({"op": "open", "path": again, "discard": true}));
    assert!(o.to_string().contains("its colour space 'mac-space' is another one in the library, the project keeps its own until one is chosen"), "{o}");
    assert!(far(&frame(), &want) == 0.0 && spaces()["in_library"] == "another one of this name" && spaces()["id"] == marked);
    ok("color_manage", json!({"op": "input", "ids": [m], "space": "mac-space"}));
    assert!(app.project().media.values().next().unwrap().color_space_override == marked, "its name means its own");
    // the library's is chosen for this project: one step
    let steps = app.engine.doc.position().0;
    let o = ok("color_manage", json!({"op": "adopt", "space": "mac-space"}));
    assert!(app.engine.doc.position().0 == steps + 1 && far(&frame(), &want) > 0.05 && o["project"] != marked, "{o}");
    assert!(app.project().spaces.len() == 1 && app.project().spaces[0].def["curve"]["gamma"] == 2.9);
    assert!(no("color_manage", json!({"op": "adopt", "space": "mac-space"})).contains("nothing to choose"));
    assert!(app.engine.doc.undo() && far(&frame(), &want) == 0.0);
    // or the project's goes into the library, and what was there is kept aside
    ok("color_manage", json!({"op": "keep", "space": "mac-space"}));
    let file = pn_engine::spaces::file_of("mac-space");
    assert!(std::fs::read_to_string(&file).unwrap().contains("1.7316") && spaces()["in_library"] == "this one");
    assert!(std::fs::read_to_string(file.parent().unwrap().join("Removed/mac-space.pouncespace")).unwrap().contains("2.9"));
    let o = ok("project", json!({"op": "open", "path": again, "discard": true}));
    assert!(!o.to_string().contains("its colour space"), "nothing is said when they are the same: {o}");
    drop(app);
    drop(other);
    // a definition that is none, or another one than its mark says: said, and it has no effect
    for (change, why) in [("\"gamma\":1.7316", "\"gamma\":-3"), ("\"gamma\":1.7316", "\"gamma\":1.7317")] {
        let bad = r.dir.join("bad.pounce");
        let t = std::fs::read_to_string(&given).unwrap();
        assert!(t.contains(change));
        std::fs::write(&bad, t.replace(change, why)).unwrap();
        let p = pn_model::serialize::load_project(&bad).unwrap();
        assert!(p.foreign.notes.iter().any(|n| n.contains("its colour space 'mac-space@") && n.contains("cannot be read from it")), "{:?}", p.foreign.notes);
    }
}
/// Two projects that are open at once, with one name and two definitions: neither disturbs the other, in what is shown, in pictures that are kept, and in
/// jobs that run while the other one is worked on.
#[test]
fn two_open_projects_with_one_name() {
    let a = Rig::new("two-a");
    a.register(json!({"id": "two-space", "primaries": "rec709", "curve": {"gamma": 2.6}, "kind": "display"}));
    a.ok("color_manage", json!({"op": "input", "ids": [a.media], "space": "two-space"}));
    let f = a.dir.join("a.pounce");
    a.ok("project", json!({"op": "save_as", "path": f}));
    let (text, marked) = with_definition(&f, "two-space", 1.45);
    let given = a.dir.join("b.pounce");
    std::fs::write(&given, text).unwrap();
    let alone = a.frame();
    let b = App::new(Engine::new());
    let okb = |tool: &str, x: Value| pn_gpu::autorelease(|| b.call(&Ctx::none(), tool, x.clone())).unwrap_or_else(|e| panic!("{tool} {x}: {e:#}")).json;
    okb("project", json!({"op": "open", "path": given, "discard": true}));
    let frame_of = |app: &App| {
        let q = app.project().active().unwrap().clone();
        app.engine.render_frame(&q, Time::ZERO, &pn_render::RenderOpts::new(160, 90)).unwrap().px
    };
    let key_of = |app: &App| {
        let p = app.project();
        let q = p.active().unwrap().clone();
        pn_render::Plan::build(&p, &q, Time::ZERO, &pn_render::RenderOpts::new(160, 90)).identity().unwrap().key
    };
    let look_of = |app: &App| { let p = app.project(); let m = p.media.values().next().unwrap().clone(); pn_engine::thumbs::look_hash(&p, &m, None) };
    let (pa, pb) = (frame_of(&a.app), frame_of(&b));
    assert!(far(&pa, &alone) == 0.0 && far(&pa, &pb) > 0.05, "{}", far(&pa, &pb));
    assert!(key_of(&a.app) != key_of(&b) && look_of(&a.app) != look_of(&b), "pictures that are kept are two");
    // one name in each means its own
    let mb = format!("media:{}", b.project().media.keys().next().unwrap());
    for _ in 0..3 {
        a.ok("color_manage", json!({"op": "input", "ids": [a.media], "space": "two-space"}));
        okb("color_manage", json!({"op": "input", "ids": [mb], "space": "two-space"}));
        assert!(far(&frame_of(&a.app), &pa) == 0.0 && far(&frame_of(&b), &pb) == 0.0);
    }
    assert!(b.project().media.values().next().unwrap().color_space_override == marked && a.app.project().media.values().next().unwrap().color_space_override != marked);
    // the keys are those of the first time: what was kept is found again
    let keys = (key_of(&a.app), key_of(&b));
    for _ in 0..2 {
        assert_eq!((key_of(&a.app), key_of(&b)), keys);
    }
    // jobs of both at once, in the space as what is written, while the other project is changed and looked at
    let out = |app: &App, dir: &std::path::Path, n: &str| -> (String, std::path::PathBuf) {
        let f = dir.join(n);
        let o = pn_gpu::autorelease(|| app.call(&Ctx::none(), "render", json!({"op": "add", "path": f, "from": 0, "to": 1.0, "overwrite": true, "settings": {"kind": "image_sequence", "image_format": "png16", "color_space": "two-space"}}))).unwrap().json;
        (o["job"].as_str().unwrap().to_string(), f)
    };
    let (ja, _) = out(&a.app, &a.dir, "seq-a/a.png");
    let (jb, _) = out(&b, &a.dir, "seq-b/b.png");
    for i in 0..5 {
        a.ok("param_set", json!({"target": format!("node:{}/1", a.clip.trim_start_matches("clip:")), "values": {"exposure": 0.1 * i as f32}}));
        okb("color_manage", json!({"op": "set", "values": {"output": if i % 2 == 0 { "two-space" } else { "rec709" }}}));
    }
    for (app, j) in [(&*a.app, &ja), (&*b, &jb)] {
        let o = app.call(&Ctx::none(), "job", json!({"op": "wait", "job": j, "timeout": 25})).unwrap().json;
        assert!(o.to_string().contains("done"), "{o}");
    }
    let first = |d: &str| {
        let mut v: Vec<_> = std::fs::read_dir(a.dir.join(d)).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "png")).collect();
        v.sort();
        (pn_media::load_image(&v[0]).unwrap(), pn_media::load_image(&v[v.len() - 1]).unwrap(), v.len())
    };
    let ((a0, a1, na), (b0, b1, nb)) = (first("seq-a"), first("seq-b"));
    assert!(na == nb && na == 25);
    // input and output are the same space of the project: the picture is the still again, whichever the definition is
    let still = pn_media::load_image(&a.dir.join("still.png")).unwrap();
    for (x, who) in [(&a0, "a"), (&a1, "a, last"), (&b0, "b"), (&b1, "b, last")] {
        let worst = far(&x.px, &still.px);
        assert!(worst < 0.012, "{who}: {worst}");
    }
    assert!(plain(&a0.color_space) == "two-space" && a0.color_space != b0.color_space && b0.color_space == marked, "{} {}", a0.color_space, b0.color_space);
}
/// What is kept on the disk is read when Pounce starts; a file can be given to somebody else.
#[test]
fn the_library_is_shared() {
    let r = Rig::new("library");
    let o = r.register(json!({"id": "lib-gamma", "primaries": "rec2020", "curve": {"gamma": 2.6}, "kind": "display"}));
    let file = std::path::PathBuf::from(o["file"].as_str().unwrap());
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("pounce_color_space") && file.parent().unwrap().ends_with("Color Spaces"));
    // read again from what lies there
    let broken = file.with_file_name("broken.pouncespace");
    std::fs::write(&broken, "{\"id\": \"srgb\"}").unwrap();
    let l = pn_engine::spaces::library();
    assert!(l.broken.len() == 1 && l.broken[0].0 == "broken.pouncespace" && l.spaces.len() == 1, "{:?}", l.broken);
    // a copy under another name is not a second one
    std::fs::copy(&file, file.with_file_name("copy.pouncespace")).unwrap();
    assert!(pn_engine::spaces::library().broken.iter().any(|b| b.0 == "copy.pouncespace"));
    std::fs::remove_file(file.with_file_name("copy.pouncespace")).unwrap();
    let d = pn_color::find_space("lib-gamma").unwrap();
    assert!((d.space.tf.decode(0.5) - 0.5f64.powf(2.6)).abs() < 1e-12 && d.space.gamut.primaries() == pn_color::Gamut::Rec2020.primaries());
    // out of it: kept aside
    r.ok("color_manage", json!({"op": "unregister", "space": "lib-gamma"}));
    assert!(!file.exists() && file.parent().unwrap().join("Removed").join("lib-gamma.pouncespace").exists());
    assert!(r.no("color_manage", json!({"op": "input", "ids": [r.media], "space": "lib-gamma"})).contains("unknown color space"));
    assert!(r.no("color_manage", json!({"op": "unregister", "space": "lib-gamma"})).contains("is no colour space of the library"));
    assert!(r.no("color_manage", json!({"op": "unregister", "space": "srgb"})).contains("is no colour space of the library"));
    // from a file that somebody gave
    let given = r.dir.join("given.json");
    std::fs::write(&given, &text).unwrap();
    let o = r.register(json!({"file": given}));
    assert!(o["space"] == "lib-gamma" && file.exists());
    // the same again is the same; another one of that id is not taken
    r.register(json!({"file": given}));
    assert!(r.no("color_manage", json!({"op": "register", "def": {"id": "lib-gamma", "primaries": "rec2020", "curve": {"gamma": 2.2}}})).contains("is another one"));
    let d = pn_color::space(&r.app.call(&Ctx::none(), "color_manage", json!({"op": "register", "def": {"file": given}})).unwrap().json["marked"].as_str().unwrap().to_string());
    assert!((d.tf.decode(0.5) - 0.5f64.powf(2.6)).abs() < 1e-12);
    assert!(r.no("color_manage", json!({"op": "register", "def": {"file": r.dir.join("none.json")}})).contains("no file"));
    r.ok("color_manage", json!({"op": "unregister", "space": "lib-gamma"}));
}
/// A pair of 1D LUTs: the curve that they hold is found and is the same as the one that made them.
#[test]
fn a_pair_of_luts_is_a_curve() {
    let r = Rig::new("luts");
    let t = pn_color::space("slog3-sgamut3cine").tf;
    let write = |name: &str, f: &dyn Fn(f64) -> f64, top: f64, n: usize| {
        let mut s = format!("LUT_1D_SIZE {n}\nDOMAIN_MIN 0 0 0\nDOMAIN_MAX {top} {top} {top}\n");
        for i in 0..n {
            let v = f(i as f64 / (n - 1) as f64 * top);
            s += &format!("{v:.8} {v:.8} {v:.8}\n");
        }
        let p = r.dir.join(name);
        std::fs::write(&p, s).unwrap();
        p
    };
    let to = write("to.cube", &|v| t.decode(v), 1.0, 1024);
    let from = write("from.cube", &|x| t.encode(x), t.decode(1.0), 4096);
    let o = r.register(json!({"id": "pair-slog3", "primaries": "slog3-sgamut3cine", "luts": {"to_linear": to, "from_linear": from}}));
    assert!(o["fit_error"].as_f64().unwrap() < 1e-3 && o["definition"]["kind"] == "camera", "{o}");
    let d = pn_color::find_space(o["marked"].as_str().unwrap()).unwrap();
    for i in 1..=100 {
        let v = i as f64 / 100.0;
        assert!((d.space.tf.encode(t.decode(v)) - v).abs() < 1.2e-3, "{v}");
    }
    let (x, y) = (r.in_spaces("pair-slog3", "davinci-intermediate", "rec709"), r.in_spaces("slog3-sgamut3cine", "davinci-intermediate", "rec709"));
    assert!(far(&x, &y) < 0.006, "{}", far(&x, &y));
    let g = write("g.cube", &|v| v.powf(1.3), 1.0, 256);
    for (luts, why) in [
        (json!({"to_linear": to, "from_linear": g}), "back and forth"),
        (json!({"to_linear": to}), "from_linear is a file"),
        (json!({"to_linear": to, "from_linear": r.dir.join("none.cube")}), "from_linear"),
        (json!({"to_linear": to, "from_linear": from, "more": 1}), "has no 'more'"),
        (json!("x"), "luts: expected"),
    ] {
        let e = r.no("color_manage", json!({"op": "register", "def": {"id": "pair-bad", "primaries": "rec709", "luts": luts}}));
        assert!(e.contains(why), "{luts}: {e}");
    }
    assert!(pn_color::own::own_spaces().iter().all(|d| plain(d.id) != "pair-bad"));
    r.ok("color_manage", json!({"op": "unregister", "space": "pair-slog3"}));
}
#[test]
fn what_is_no_space_is_refused_and_leaves_nothing() {
    let r = Rig::new("bad");
    let bad = |f: &dyn Fn(&mut Value), why: &str| {
        let mut d = srgb("bad-space");
        f(&mut d);
        let e = r.no("color_manage", json!({"op": "register", "def": d}));
        assert!(e.contains(why), "{d}: {e}");
        assert!(pn_color::own::own_spaces().iter().all(|d| plain(d.id) != "bad-space"));
        assert!(!pn_engine::spaces::folder().exists() || std::fs::read_dir(pn_engine::spaces::folder()).unwrap().count() == 0);
    };
    bad(&|d| d["id"] = json!("srgb"), "that Pounce has");
    bad(&|d| d["id"] = json!("../x"), "is no id");
    bad(&|d| d["id"] = json!(""), "has an id");
    bad(&|d| d["primaries"][1] = json!([0.395, 0.195]), "on a line");
    bad(&|d| d["primaries"] = json!([[0.64, 0.33], [0.3, 0.6]]), "primaries are");
    bad(&|d| d["primaries"][0] = json!([0.64]), "red is [x, y]");
    bad(&|d| d["primaries"] = json!("nowhere"), "is no colour space");
    bad(&|d| d["white"] = json!([0.7, 0.2]), "triangle");
    bad(&|d| d["white"] = json!("D93"), "no white point");
    bad(&|d| { d.as_object_mut().unwrap().remove("white"); }, "white is");
    bad(&|d| d["curve"] = json!({"gamma": -1}), "gamma");
    bad(&|d| d["curve"] = json!({"gamma": 2.4, "offset": 0.055, "slope": 4.0, "cut": 0.0031308}), "jumps");
    bad(&|d| d["curve"] = json!({"gamma": 2.4, "offset": 0.055}), "must be a number");
    bad(&|d| d["curve"] = json!({"gamma": 2.4, "toe": 1}), "has no 'toe'");
    bad(&|d| d["curve"] = json!({"log": {"a": 1, "b": 0.01, "c": 0.2, "d": 0.5, "e": 5, "f": 0.1, "cut": 0.01, "base": 1}}), "base");
    bad(&|d| d["curve"] = json!("dlogm"), "is none of these");
    bad(&|d| d["curve"] = json!(3), "is no colour space");
    bad(&|d| { d.as_object_mut().unwrap().remove("curve"); }, "either a curve or luts");
    bad(&|d| d["luts"] = json!({}), "either a curve or luts");
    bad(&|d| d["kind"] = json!("tape"), "kind is");
    bad(&|d| d["clip"] = json!(0), "clip");
    bad(&|d| d["gama"] = json!(1), "gama");
    assert!(r.no("color_manage", json!({"op": "register"})).contains("def"));
    // the curve and the gamut of spaces that there are
    let o = r.register(json!({"id": "mixed-space", "primaries": "slog3-sgamut3cine", "curve": "vlog-vgamut", "name": "Mixed"}));
    assert!(o["same_as"].is_null() && o["definition"]["white"].is_array(), "{o}");
    let (d, v) = (pn_color::space(o["marked"].as_str().unwrap()), pn_color::space("vlog-vgamut"));
    assert!((1..20).all(|i| (d.tf.decode(i as f64 / 20.0) - v.tf.decode(i as f64 / 20.0)).abs() < 1e-4 * v.tf.decode(i as f64 / 20.0).abs().max(1.0)));
    r.ok("color_manage", json!({"op": "unregister", "space": "mixed-space"}));
}

/// A place in a file where a definition stands: it becomes one that was never seen in this process, and every name of it.
fn other_definition(text: &str, name: &str, gamma: f64) -> (String, String) {
    let mut v: Value = serde_json::from_str(text).unwrap();
    let s = v["spaces"].as_array_mut().unwrap_or_else(|| panic!("no definitions: {text}")).iter_mut().find(|s| plain(s["id"].as_str().unwrap()) == name).unwrap();
    let was = s["id"].as_str().unwrap().to_string();
    s["def"]["curve"]["gamma"] = json!(gamma);
    let new = pn_engine::spaces::parse(&s["def"], None).unwrap().0.marked();
    (serde_json::to_string(&v).unwrap().replace(&was, &new), new)
}
fn lines(o: &Value) -> Vec<String> {
    o["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
}
/// A grade that is given to somebody, and a bin, look the same on another Mac: they carry the definitions of the spaces of one's own that they name and of no
/// others, the project that takes them carries them on, and what the library has not, has otherwise, or nobody knows is said.
#[test]
fn grades_and_bins_carry_what_they_name() {
    let r = Rig::new("given");
    for (n, g) in [("given-space", 2.05), ("given-other", 1.6)] {
        r.register(json!({"id": n, "name": n, "primaries": "rec709", "curve": {"gamma": g}, "kind": "display"}));
    }
    // a grade that names it in a node, and for a LUT; the project names the other one elsewhere
    r.ok("color_manage", json!({"op": "set", "values": {"output": "given-other"}}));
    r.ok("grade_node", json!({"op": "add", "clip": r.clip, "kind": "transform"}));
    let clip = r.clip.trim_start_matches("clip:").to_string();
    let of = |app: &App| app.project().active().unwrap().video[0].clips[0].grade.as_ref().unwrap().nodes.iter().find(|n| n.kind == NodeType::Transform).map(|n| n.id);
    let node = of(&r.app).unwrap();
    r.ok("param_set", json!({"target": format!("node:{clip}/{node}"), "values": {"in_space": "given-space", "out_space": "srgb"}}));
    let saved = r.ok("grade", json!({"op": "save", "clip": r.clip, "name": "look"}))["path"].as_str().unwrap().to_string();
    let text = std::fs::read_to_string(&saved).unwrap();
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["spaces"].as_array().unwrap().iter().map(|s| plain(s["id"].as_str().unwrap()).to_string()).collect::<Vec<_>>(), ["given-space"], "what it names, and nothing else");
    // a bin with the media in the space
    let bin = r.ok("media_set", json!({"op": "bin_create", "name": "B"}))["bin"].clone();
    let t = format!("timeline:{}", r.app.project().active().unwrap().id);
    r.ok("color_manage", json!({"op": "input", "ids": [r.media], "space": "given-space"}));
    r.ok("media_set", json!({"op": "bin_move", "ids": [r.media, t], "bin": bin}));
    let file = r.dir.join("b.pouncebin");
    r.ok("bin_file", json!({"op": "export", "bin": bin, "path": file}));
    let bins = std::fs::read_to_string(&file).unwrap();
    let carried: Vec<String> = serde_json::from_str::<Value>(&bins).unwrap()["spaces"].as_array().unwrap().iter().map(|s| plain(s["id"].as_str().unwrap()).to_string()).collect();
    assert!(carried.contains(&"given-space".to_string()) && carried.len() == 2, "{carried:?} (the settings of the project stand in the file)");
    let empty = r.ok("media_set", json!({"op": "bin_create", "name": "E"}))["bin"].clone();
    // a bin that names none carries none of the clips'
    let f = r.dir.join("e.pouncebin");
    r.ok("bin_file", json!({"op": "export", "bin": empty, "path": f}));
    assert!(!std::fs::read_to_string(&f).unwrap().contains("given-space"));
    // a grade without one is written as ever
    r.ok("grade", json!({"op": "reset", "clips": [r.clip]}));
    r.ok("param_set", json!({"target": format!("node:{clip}/1"), "values": {"exposure": 0.2}}));
    let plain_one = r.ok("grade", json!({"op": "save", "clip": r.clip, "name": "plain"}))["path"].as_str().unwrap().to_string();
    assert!(!std::fs::read_to_string(&plain_one).unwrap().contains("spaces"));
    // definitions that were never seen here, as if they came from another Mac
    let (grade, marked) = other_definition(&text, "given-space", 1.8123);
    let given = r.dir.join("given.pgrade");
    std::fs::write(&given, &grade).unwrap();
    let (bins, in_bin) = other_definition(&bins, "given-space", 1.7019);
    std::fs::write(&file, &bins).unwrap();
    // what they are to look like
    r.register(json!({"id": "want-grade", "primaries": "rec709", "curve": {"gamma": 1.8123}, "kind": "display"}));
    r.register(json!({"id": "want-bin", "primaries": "rec709", "curve": {"gamma": 1.7019}, "kind": "display"}));
    r.ok("color_manage", json!({"op": "set", "values": {"output": "rec709"}}));
    r.ok("color_manage", json!({"op": "input", "ids": [r.media], "space": "auto"}));
    r.ok("grade", json!({"op": "reset", "clips": [r.clip]}));
    r.ok("grade_node", json!({"op": "add", "clip": r.clip, "kind": "transform"}));
    let n = of(&r.app).unwrap();
    r.ok("param_set", json!({"target": format!("node:{clip}/{n}"), "values": {"in_space": "want-grade", "out_space": "srgb"}}));
    let want = r.frame();
    r.ok("param_set", json!({"target": format!("node:{clip}/{n}"), "values": {"in_space": "given-space"}}));
    assert!(far(&want, &r.frame()) > 0.02);
    r.ok("grade", json!({"op": "reset", "clips": [r.clip]}));
    let bare = r.frame();
    let still = r.dir.join("still.png");

    // ------------------------------------------------------------ the other Mac
    let other = pn_base::Home::new();
    assert!(pn_engine::spaces::library().spaces.is_empty() && pn_color::find_space(&marked).is_none() && pn_color::find_space(&in_bin).is_none());
    let app = App::new(Engine::new());
    let ok = |tool: &str, a: Value| pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a.clone())).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
    let frame = || {
        let q = app.project().active().unwrap().clone();
        app.engine.render_frame(&q, Time::ZERO, &pn_render::RenderOpts::new(160, 90)).unwrap().px
    };
    let fresh = |name: &str| {
        ok("project", json!({"op": "new", "name": name, "rate": "25", "size": [160, 90], "discard": true}));
        ok("media_import", json!({"paths": [still]}));
        ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [160, 90]}));
        let m = format!("media:{}", app.project().media.keys().next().unwrap());
        ok("place", json!({"source": {"media": m, "in": "0", "out": "2"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string()
    };
    let c = fresh("N");
    assert!(far(&frame(), &bare) == 0.0);
    // the grade
    let o = ok("grade", json!({"op": "load", "path": given, "clips": [c]}));
    assert!(far(&frame(), &want) == 0.0, "{}", far(&frame(), &want));
    assert!(lines(&o).iter().any(|l| l.contains("not in the library: the definitions in the file are used") && l.contains("given-space")), "{o}");
    assert!(app.project().spaces.len() == 1 && app.project().spaces[0].id == marked && colour_ids::unknown(&app.project()).is_empty());
    // the project carries it on
    let saved = r.dir.join("taken.pounce");
    ok("project", json!({"op": "save_as", "path": saved}));
    let p = pn_model::serialize::load_project(&saved).unwrap();
    assert!(p.spaces == app.project().spaces && p.spaces[0].def["curve"]["gamma"] == 1.8123);
    // one step, and nothing is left of it
    assert!(app.engine.doc.undo() && app.project().spaces.is_empty() && far(&frame(), &bare) == 0.0);
    // its nodes alone
    let o = ok("grade_node", json!({"op": "paste", "clip": c, "path": given}));
    assert!(far(&frame(), &want) == 0.0 && app.project().spaces.len() == 1 && lines(&o).len() == 1, "{o}");
    app.engine.doc.undo();
    // looked at first: nothing is done, the same is said
    let o = ok("grade", json!({"op": "load", "path": given, "clips": [c], "dry_run": true}));
    assert!(app.project().spaces.is_empty() && lines(&o).len() == 1, "{o}");
    // the library has another one of the name: that of the file is used, and it is said
    ok("color_manage", json!({"op": "register", "def": {"id": "given-space", "primaries": "rec709", "curve": {"gamma": 2.9}, "kind": "display"}}));
    let o = ok("grade", json!({"op": "load", "path": given, "clips": [c]}));
    assert!(far(&frame(), &want) == 0.0 && lines(&o).iter().any(|l| l.contains("others of the name: those of the file are used")), "{o}");
    // saved from here it carries on what it came with
    let again = ok("grade", json!({"op": "save", "clip": c, "name": "again"}))["path"].as_str().unwrap().to_string();
    assert!(std::fs::read_to_string(again).unwrap().contains("1.8123"));
    // and so does a bin: the library has another one of the name
    let b = ok("media_set", json!({"op": "bin_create", "name": "Out"}))["bin"].clone();
    let t = format!("timeline:{}", app.project().active().unwrap().id);
    ok("media_set", json!({"op": "bin_move", "ids": [t], "bin": b}));
    let out = r.dir.join("out.pouncebin");
    ok("bin_file", json!({"op": "export", "bin": b, "path": out}));
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(v["spaces"].as_array().map(|s| s.iter().map(|s| s["def"]["curve"]["gamma"].clone()).collect::<Vec<_>>()), Some(vec![json!(1.8123)]), "{}", v["spaces"]);
    // the library has this one: nothing is said
    ok("color_manage", json!({"op": "keep", "space": "given-space"}));
    let o = ok("grade", json!({"op": "load", "path": given, "clips": [c]}));
    assert!(!lines(&o).iter().any(|l| l.contains("colour spaces")), "{o}");
    ok("color_manage", json!({"op": "unregister", "space": "given-space"}));
    // nobody knows it: it is taken, said, and something stands in for it; an edit by itself cannot set such a name
    let c = fresh("U");
    for (change, drop) in [("no definitions", true), ("a definition that is another one than its mark says", false)] {
        let mut v: Value = serde_json::from_str(&grade.replace(&marked, "gone-space@0123456789ab").replace("\"id\":\"given-space\"", "\"id\":\"gone-space\"")).unwrap();
        if drop {
            v.as_object_mut().unwrap().remove("spaces");
        }
        let f = r.dir.join("gone.pgrade");
        std::fs::write(&f, v.to_string()).unwrap();
        let o = ok("grade", json!({"op": "load", "path": f, "clips": [c]}));
        assert!(lines(&o).iter().any(|l| l.contains("not known here: others stand in for them") && l.contains("gone-space")), "{change}: {o}");
        assert!(!lines(&o).iter().any(|l| l.contains("the definitions in the file are used")), "{change}: {o}");
        assert_eq!(colour_ids::unknown(&app.project()).iter().map(|u| u.id.as_str()).collect::<Vec<_>>(), ["gone-space@0123456789ab"], "{change}");
        // what stands in: the space that the node works in
        let stands = frame();
        let node = format!("node:{}/{}", &c[5..], of(&app).unwrap());
        ok("param_set", json!({"target": node, "values": {"in_space": Value::Null}}));
        assert!(far(&frame(), &stands) == 0.0 && app.engine.doc.undo(), "{change}");
        // and the project can be worked on, saved and opened with it
        ok("marker", json!({"op": "add", "at": 0.5, "name": "x"}));
        let n = of(&app).unwrap();
        let e = app.call(&Ctx::none(), "param_set", json!({"target": format!("node:{}/{n}", &c[5..]), "values": {"out_space": "never-heard"}})).err().map(|e| format!("{e:#}")).unwrap_or_default();
        assert!(e.contains("never-heard"), "{e}");
        let saved = r.dir.join("gone.pounce");
        ok("project", json!({"op": "save_as", "path": saved, "overwrite": true}));
        assert!(pn_model::serialize::load_project(&saved).unwrap().foreign.notes.iter().any(|n| n.contains("gone-space")), "{change}");
        app.engine.doc.undo();
        app.engine.doc.undo();
        // it was let in with the file: once it is gone nothing lets it in by itself
        ok("grade", json!({"op": "load", "path": f, "clips": [c]}));
        ok("grade", json!({"op": "reset", "clips": [c]}));
        ok("grade_node", json!({"op": "add", "clip": c, "kind": "transform"}));
        let node = format!("node:{}/{}", &c[5..], of(&app).unwrap());
        let e = app.call(&Ctx::none(), "param_set", json!({"target": node, "values": {"in_space": "gone-space@0123456789ab"}})).err().map(|e| format!("{e:#}")).unwrap_or_default();
        assert!(e.contains("gone-space"), "{change}: {e}");
    }
    // the bin
    ok("project", json!({"op": "new", "name": "B", "rate": "25", "size": [160, 90], "discard": true}));
    let o = ok("bin_file", json!({"op": "import", "path": file}));
    let l = lines(&o);
    assert!(l.iter().any(|l| l.contains("not in the library") && l.contains("given-space") && !l.contains("given-other")), "{o}");
    assert!(app.project().spaces.len() == 1 && app.project().spaces[0].id == in_bin, "what comes names one; the settings of the file do not come: {:?}", app.project().spaces);
    assert!(app.project().media.values().next().unwrap().color_space_override == in_bin);
    let got = {
        ok("timeline", json!({"op": "activate", "timeline": o["timelines"][0]}));
        ok("grade", json!({"op": "reset", "clips": [format!("clip:{}", app.project().active().unwrap().video[0].clips[0].id)]}));
        frame()
    };
    ok("color_manage", json!({"op": "register", "def": {"id": "want-bin", "primaries": "rec709", "curve": {"gamma": 1.7019}, "kind": "display"}}));
    let m = format!("media:{}", app.project().media.keys().next().unwrap());
    ok("color_manage", json!({"op": "input", "ids": [m], "space": "want-bin"}));
    assert!(far(&frame(), &got) == 0.0 && far(&got, &bare) > 0.02);
    // a bin that names what nobody knows: it comes in, and is said
    let mut v: Value = serde_json::from_str(&bins.replace(&in_bin, "lost-space@0123456789ab")).unwrap();
    v.as_object_mut().unwrap().remove("spaces");
    let lost = r.dir.join("lost.pouncebin");
    std::fs::write(&lost, v.to_string()).unwrap();
    ok("project", json!({"op": "new", "name": "L", "rate": "25", "size": [160, 90], "discard": true}));
    let o = ok("bin_file", json!({"op": "import", "path": lost}));
    assert!(lines(&o).iter().any(|l| l.contains("not known here") && l.contains("lost-space")) && app.project().media.len() == 1, "{o}");
    ok("marker", json!({"op": "add", "at": 0.5, "name": "x"}));
    drop(app);
    drop(other);
}
