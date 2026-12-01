//! title-presets, "user presets": a title that was saved in the library is placed again as it was, in another project, with other words, and changed and
//! taken away like the delivered ones.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

struct Kit(Arc<App>);
impl Kit {
    fn new() -> Kit {
        Kit::of(640, 360)
    }
    fn of(width: u32, height: u32) -> Kit {
        let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { name: "T".into(), width, height, rate: FrameRate::new(25, 1), video: vec![Arc::new(Track { id: 10, ..Default::default() })], ..Default::default() });
        Kit(App::new(Engine::with(Document::new(p))))
    }
    fn call(&self, tool: &str, v: Value) -> std::result::Result<Value, String> {
        self.0.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, v).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn ok(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e}"))
    }
    /// A title of two seconds at `at`: its id.
    #[track_caller]
    fn title(&self, at: &str, mut source: Value) -> Id {
        source["kind"] = json!("title");
        source["duration"] = json!("2s");
        let o = self.ok("place", json!({"source": source, "at": at, "mode": "overwrite"}));
        o["video"][0].as_str().unwrap_or_else(|| panic!("{o}"))[5..].parse().unwrap()
    }
    fn clip(&self, id: Id) -> Arc<Clip> {
        self.0.project().active().unwrap().clip(id).unwrap().clone()
    }
    /// What is seen a second behind `at`.
    fn picture(&self, at: i64) -> Vec<[f32; 4]> {
        let q = self.0.project().active().unwrap().clone();
        self.0.engine.render_frame(&q, Time::SECOND * (at + 1), &pn_render::RenderOpts::new(640, 360)).unwrap().px
    }
    /// All that the title is, set or not.
    fn params(&self, id: Id) -> Vec<(&'static str, [f32; 4], String)> {
        let g = &self.clip(id).gen_params;
        schemas::title().defs.iter().map(|d| (d.id, g.value(schemas::title(), d.id, Time::ZERO), if d.ty == ParamType::Str { g.text(d.id).to_string() } else { String::new() })).collect()
    }
}
fn ink(px: &[[f32; 4]]) -> usize {
    px.iter().filter(|p| p[0].max(p[1]).max(p[2]) > 0.05).count()
}
#[test]
fn a_title_of_the_library_is_placed_as_it_was() {
    let _home = pn_base::Home::new();
    let k = Kit::new();
    // made of a delivered one that moves in and has a box, changed in what it says, its size, its colour and its place
    let a = k.title("0s", json!({"preset": "boxed", "text": "Mirror"}));
    k.ok("param_set", json!({"target": format!("title:{a}"), "values": {"size": 180, "color": [0.9, 0.4, 0.1, 1.0], "position": [0.4, 0.45], "tracking": 40}}));
    let want = (k.params(a), k.picture(0));
    assert!(ink(&want.1) > 2000);
    let o = k.ok("library", json!({"op": "save", "from": format!("clip:{a}"), "name": "Chapter"}));
    let key = o["key"].as_str().unwrap_or_else(|| panic!("{o}")).to_string();
    assert!(key.starts_with("own:"));
    // in this project and in another one, by its key alone
    let b = k.title("4s", json!({"preset": key}));
    let parted = |x: Vec<(&'static str, [f32; 4], String)>| x.into_iter().zip(want.0.clone()).filter(|(x, y)| x != y).collect::<Vec<_>>();
    assert!(parted(k.params(b)).is_empty(), "{:?}", parted(k.params(b)));
    assert!(k.picture(4) == want.1, "the same picture");
    let z = Kit::new();
    let c = z.title("0s", json!({"preset": key}));
    assert!(z.params(c) == want.0 && z.picture(0) == want.1, "in another project");
    // in an upright timeline too, where the delivered ones have other sizes
    let u = Kit::of(360, 640);
    let c9 = u.title("0s", json!({"preset": key}));
    assert!(parted(u.params(c9)).is_empty(), "upright: {:?}", parted(u.params(c9)));
    // with other words the rest stays
    let d = z.title("4s", json!({"preset": key, "text": "Bell"}));
    let mut w = want.0.clone();
    w.iter_mut().find(|x| x.0 == "text").unwrap().2 = "Bell".into();
    assert!(z.params(d) == w, "the words and nothing else");
    let other = z.picture(4);
    assert!(other != want.1 && ink(&other) > 1000, "other words");
    // it stands among the presets of titles and among nothing else, and what was placed before does not follow what is done to it
    let listed = |k: &Kit, kind: &str| k.ok("library", json!({"op": "list", "kind": kind}))["own"].to_string().contains(&key);
    assert!(listed(&z, "title") && !listed(&z, "fx"));
    k.ok("library", json!({"op": "set", "keys": [key], "values": {"size": 40}}));
    assert!(k.params(b) == want.0, "a title that was placed stays");
    let e = k.title("8s", json!({"preset": key}));
    assert_eq!(k.clip(e).gen_params.value(schemas::title(), "size", Time::ZERO)[0], 40.0);
    assert!(ink(&k.picture(8)) < ink(&want.1));
    // and taken away
    k.ok("library", json!({"op": "remove", "keys": [key]}));
    let why = k.call("place", json!({"source": {"kind": "title", "preset": key, "duration": "2s"}, "at": "12s", "mode": "overwrite"})).unwrap_err();
    assert!(why.contains("there is no preset") && why.contains(&key), "{why}");
    assert!(!listed(&z, "title"));
    // an effect's preset is none of a title
    let f = k.ok("fx", json!({"op": "add", "target": format!("clip:{a}"), "effect": "gaussian_blur"}));
    let fx = f["fx"][0].as_str().unwrap_or_else(|| panic!("{f}")).to_string();
    let o = k.ok("library", json!({"op": "save", "from": fx, "name": "Soft"}));
    let why = k.call("place", json!({"source": {"kind": "title", "preset": o["key"], "duration": "2s"}, "at": "12s", "mode": "overwrite"})).unwrap_err();
    assert!(why.contains("there is no preset"), "{why}");
}
