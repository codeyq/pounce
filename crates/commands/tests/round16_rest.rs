//! Texts and answers of round 16 (target/scratch/review16-agent/agent-use-16.md, G14).
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::path::PathBuf;

fn as_(app: &App, actor: &str, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor, ..Ctx::none() }, tool, a)).map(|o| o.json)
}
#[track_caller]
fn ok(app: &App, tool: &str, a: Value) -> Value {
    as_(app, "agent:alice", tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
#[track_caller]
fn no(app: &App, tool: &str, a: Value) -> String {
    match as_(app, "agent:alice", tool, a.clone()) {
        Ok(o) => panic!("{tool} {a}: {o}"),
        Err(e) => format!("{e:#}"),
    }
}
fn said(o: &Value) -> Vec<String> {
    o["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect()
}
struct Dir(PathBuf);
impl Dir {
    fn new(n: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("pn-r16-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d.canonicalize().unwrap())
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn png(d: &Dir, n: &str, w: u32, h: u32) -> PathBuf {
    let p = d.0.join(n);
    pn_media::save_image(&p, &pn_media::Image { w, h, px: vec![[0.2, 0.4, 0.6, 1.0]; (w * h) as usize], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    p
}
fn add(app: &App, p: &std::path::Path) -> String {
    ok(app, "media_import", json!({"paths": [p]}))["imported"][0]["id"].as_str().unwrap().to_string()
}
fn film(n: &str) -> (Home, Dir, std::sync::Arc<App>) {
    let (home, d) = (Home::new(), Dir::new(n));
    let app = App::new(Engine::new());
    ok(&app, "timeline", json!({"op": "create", "name": "one", "rate": "25", "size": [64, 36]}));
    (home, d, app)
}
fn last_step(app: &App) -> String {
    ok(app, "history", json!({"op": "list"})).to_string()
}
#[test]
fn the_trash_says_what_it_does() {
    let (_home, d, app) = film("trash");
    let (a, b) = (add(&app, &png(&d, "a.png", 64, 36)), add(&app, &png(&d, "b.png", 64, 36)));
    // its name in the history; a removal is another thing
    ok(&app, "media_set", json!({"op": "trash", "ids": [a]}));
    assert!(last_step(&app).contains("Move to the Trash") && !last_step(&app).contains("Remove media"), "{}", last_step(&app));
    // only what lies in the Trash is taken out of it
    let bin = ok(&app, "media_set", json!({"op": "bin_create", "name": "day"}));
    ok(&app, "media_set", json!({"op": "bin_move", "ids": [b], "bin": bin["bin"]}));
    let lies = |app: &App, m: &str| app.project().media[&m[6..].parse::<Id>().unwrap()].bin;
    let was = (lies(&app, &a), lies(&app, &b));
    assert!(was.1 != 0);
    for ids in [json!([b]), json!([a, b])] {
        let e = no(&app, "media_set", json!({"op": "restore", "ids": ids}));
        assert!(e.contains(&format!("{b} is not in the Trash")) && e.contains("bin_move"), "{e}");
    }
    let t = format!("timeline:{}", app.project().active_sequence);
    let e = no(&app, "media_set", json!({"op": "restore", "ids": [t]}));
    assert!(e.contains(&format!("{t} is not in the Trash")), "{e}");
    assert_eq!((lies(&app, &a), lies(&app, &b)), was, "nothing was changed");
    ok(&app, "media_set", json!({"op": "restore", "ids": [a]}));
    assert_eq!(lies(&app, &a), 0);
    // one in a bin in the Trash lies in it too
    ok(&app, "media_set", json!({"op": "trash", "ids": [bin["bin"]]}));
    ok(&app, "media_set", json!({"op": "restore", "ids": [b]}));
    assert_eq!(lies(&app, &b), 0);
}
#[test]
fn an_emptied_trash_names_timelines() {
    let (_home, d, app) = film("empty");
    let one = format!("timeline:{}", app.project().active_sequence);
    ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2s"}, "mode": "append"}));
    let two = ok(&app, "timeline", json!({"op": "create", "name": "two", "rate": "25"}))["timeline"].as_str().unwrap().to_string();
    let inner = ok(&app, "timeline", json!({"op": "create", "name": "inner", "rate": "25"}))["timeline"].as_str().unwrap().to_string();
    ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2s"}, "mode": "append", "timeline": inner}));
    ok(&app, "place", json!({"source": {"kind": "compound", "timeline": inner}, "mode": "append", "timeline": two}));
    let job = ok(&app, "render", json!({"op": "add", "timeline": one, "path": d.0.join("x.mov")}))["job"].as_str().unwrap().to_string();
    ok(&app, "media_set", json!({"op": "trash", "ids": [one, inner]}));
    for dry in [true, false] {
        let o = ok(&app, "media_set", json!({"op": "trash_empty", "dry_run": dry}));
        let l = o["timelines_in_use"].as_array().unwrap_or_else(|| panic!("{o}")).clone();
        assert!(l.len() == 2 && l.iter().any(|x| x["timeline"] == one && x["name"] == "one" && x["by"] == json!([job])) && l.iter().any(|x| x["timeline"] == inner && x["by"].to_string().contains(&two)), "{o}");
    }
    // the only timeline of a film
    let o = ok(&app, "timeline", json!({"op": "delete", "timeline": two}));
    assert!(o["deleted"].is_object(), "{o}");
    ok(&app, "render", json!({"op": "remove", "job": job}));
    let o = ok(&app, "media_set", json!({"op": "trash_empty"}));
    assert!(o["removed"]["timelines"] == 2 && o["timelines_in_use"] == json!([]) && app.project().sequences.is_empty() && app.project().active_sequence == 0, "{o}");
    ok(&app, "history", json!({"op": "undo"}));
    assert_eq!(app.project().sequences.len(), 2);
}
#[test]
fn a_search_that_finds_nothing_is_said() {
    let (_home, d, app) = film("search");
    let found = |o: &Value| said(o).iter().any(|w| w.contains("finds none of the"));
    // an empty pool tells nothing about a search
    assert!(!found(&ok(&app, "media_set", json!({"op": "bin_create", "name": "early", "query": "cam:zf"}))));
    add(&app, &png(&d, "sea.png", 64, 36));
    let o = ok(&app, "media_set", json!({"op": "bin_create", "name": "zf", "query": "cam:zf"}));
    assert!(found(&o) && said(&o).iter().any(|w| w.contains("cam:zf") && w.contains("1 media")), "{o}");
    assert!(found(&ok(&app, "media_set", json!({"op": "bin_create", "name": "zf", "query": "cam:zf", "dry_run": true}))));
    let hit = ok(&app, "media_set", json!({"op": "bin_create", "name": "sea", "query": "sea"}));
    assert!(!found(&hit), "{hit}");
    assert!(!found(&ok(&app, "media_set", json!({"op": "bin_create", "name": "plain"}))));
    // the search of one that is there
    let o = ok(&app, "media_set", json!({"op": "bin_set", "bin": hit["bin"], "query": "forest"}));
    assert!(found(&o), "{o}");
    assert!(!found(&ok(&app, "media_set", json!({"op": "bin_set", "bin": hit["bin"], "query": ""}))));
    let o = as_(&app, "person", "media_set", json!({"op": "bin_create", "name": "p", "query": "cam:zf"})).unwrap();
    assert!(!found(&o), "{o}");
}
#[test]
fn a_picture_of_another_timeline_is_not_a_time() {
    let (_home, _d, app) = film("compare");
    let solid = |app: &App| ok(app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2s"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    let here = solid(&app);
    ok(&app, "timeline", json!({"op": "create", "name": "two", "rate": "25", "size": [64, 36]}));
    let there = solid(&app);
    let e = no(&app, "frame_compare", json!({"a": here, "b": there}));
    assert!(e.contains(&here) && e.contains("'one', not in 'two'") && !e.contains("timecode"), "{e}");
    let e = no(&app, "frame_compare", json!({"a": there, "b": "clip:99999"}));
    assert!(e.contains("no clip:99999 in timeline 'two'"), "{e}");
    // what scopes take is what they say they take
    let t = pn_commands::find("scope_read").unwrap();
    for text in [t.desc.to_string(), t.listed().0.to_string()] {
        assert!(text.contains("at: times; clips: ") && !text.contains("at: times, or clips"), "{text}");
    }
}
#[test]
fn one_shot_that_fits_does_not_keep_the_others() {
    let (_home, d, app) = film("reframe");
    let shot = |n: &str, w: u32, h: u32| {
        let dir = d.0.join(n);
        std::fs::create_dir_all(&dir).unwrap();
        for i in 1..=24usize {
            let mut p = pn_media::Image { w, h, px: vec![[0.1, 0.1, 0.1, 1.0]; (w * h) as usize], color_space: "srgb".into() };
            for y in h as usize / 4..h as usize / 2 {
                for x in 4 + i..24 + i {
                    p.px[y * w as usize + x] = if (x / 3 + y / 3) % 2 == 0 { [1.0, 0.8, 0.2, 1.0] } else { [0.9, 0.1, 0.1, 1.0] }
                }
            }
            pn_media::save_image(&dir.join(format!("s.{i:04}.png")), &p, pn_media::ImageFormat::Png8, 1.0).unwrap();
        }
        ok(&app, "media_import", json!({"paths": [dir], "as_sequence": true, "rate": "25"}))["imported"][0]["id"].as_str().unwrap().to_string()
    };
    let (wide, tall) = (shot("wide", 128, 72), shot("tall", 72, 128));
    ok(&app, "timeline", json!({"op": "create", "name": "tall", "rate": "25", "size": [72, 128]}));
    let put = |m: &str| ok(&app, "place", json!({"source": {"media": m}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    let (w, t, u) = (put(&wide), put(&tall), put(&tall));
    let moved = |c: &str| {
        let q = app.project().active().unwrap().clip(c[5..].parse().unwrap()).unwrap().clone();
        ["position", "zoom"].iter().any(|p| q.video.animated(p)) || serde_json::to_string(&q.video).unwrap().contains("zoom")
    };
    let o = ok(&app, "stabilize", json!({"op": "reframe", "clips": [w, t]}));
    assert!(o["clips"].as_array().is_some_and(|c| c.len() == 1 && c[0]["clip"] == w) && o["skipped"].as_array().is_some_and(|c| c.len() == 1 && c[0]["clip"] == t && c[0]["reason"].as_str().unwrap().contains("shape of the timeline already")), "{o}");
    assert!(moved(&w) && !moved(&t));
    // one alone, or all of them: refused, and nothing is a step
    let rev = app.engine.doc.revision();
    let e = no(&app, "stabilize", json!({"op": "reframe", "clips": [t]}));
    assert!(e.contains("shape of the timeline already") && !e.contains("none of the"), "{e}");
    let e = no(&app, "stabilize", json!({"op": "reframe", "clips": [t, u]}));
    assert!(e.contains("none of the 2 clips") && e.contains("shape of the timeline already"), "{e}");
    assert_eq!(app.engine.doc.revision(), rev);
}
