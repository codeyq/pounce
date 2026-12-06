//! One way of doing things (judge 39, "a person's first hour"), as agents meet it: one name for a group of photos and of clips, one verb for writing
//! pictures and sound.
mod cutting;
mod photos;
use photos::*;
use serde_json::{Value, json};

/// A burst of three, a photo, a burst of two.
fn day() -> Vec<Taken> {
    let mut v: Vec<Taken> = (0..3).map(|i| Taken { at: i, moved: 0.02 * i as f32, ..USUAL }).collect();
    v.push(Taken { at: 200, scene: 1, ..USUAL });
    v.extend((0..2).map(|i| Taken { at: 400 + i, scene: 2, moved: 0.01 * i as f32, ..USUAL }));
    v
}
fn names(o: &Value) -> Vec<String> {
    o["photos"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap().to_string()).collect()
}
/// The search asks `group:` of photos that are developed together; `set:`, what it was called before, is still understood.
#[test]
fn photos_of_a_group_are_found_by_group() {
    let d = desk("b-one-group");
    d.album(&day());
    d.f.call("photo", json!({"op": "group", "album": "A"}));
    let find = |t: &str| names(&d.f.call("photo", json!({"op": "list", "album": "A", "text": t})));
    assert_eq!(find("group:yes").len(), 5);
    assert_eq!(find("group:no").len(), 1);
    assert_eq!(find("group:3").len(), 3);
    for (old, new) in [("set:yes", "group:yes"), ("set:no", "group:no"), ("set:>=2", "group:>=2")] {
        assert_eq!(find(old), find(new), "{old}");
    }
    // the fields that the search names
    let fields: Vec<&str> = pn_engine::query::FIELDS.iter().map(|f| f.0).collect();
    assert!(fields.contains(&"group") && !fields.contains(&"set"), "{fields:?}");
}
/// Writing pictures and sound is rendering, other files are saved: the tools say so in both languages.
#[test]
fn the_tools_say_render_and_save() {
    let render = pn_commands::tools::all().iter().find(|t| t.name == "render").unwrap();
    assert_eq!((render.title, render.title_zh), ("Render", "渲染"));
    let bad: Vec<String> = pn_commands::tools::all().iter().filter(|t| t.title.to_lowercase().contains("export") || t.title_zh.contains("导出")).map(|t| t.name.to_string()).collect();
    assert!(bad.is_empty(), "{bad:?}");
    let f = pn_commands::App::new(pn_engine::Engine::with(pn_model::Document::new(pn_model::Project::default())));
    let page = f.call(&pn_commands::Ctx::none(), "help", json!({"op": "get", "id": "command:photo", "language": "zh"})).map(|o| o.json.to_string()).unwrap_or_default();
    assert!(page.contains("渲染照片") && !page.contains("导出"), "{page}");
}
