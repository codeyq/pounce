//! Gate V-6, run 16 (target/scratch/review16-agent/agent-use-16.md): G9 (a key that is moved onto another), G10 (a LUT file that goes away in a session), G12 (values of
//! presets are kept as they are said to be).
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::sync::Arc;

fn run(app: &App, actor: &str, tool: &str, a: Value) -> Result<(Value, Vec<u8>)> {
    let o = pn_gpu::autorelease(|| app.call(&Ctx { actor, ..Ctx::none() }, tool, a))?;
    Ok((o.json, o.images.into_iter().next().map(|i| i.bytes).unwrap_or_default()))
}
#[track_caller]
fn ok(app: &App, tool: &str, a: Value) -> Value {
    run(app, "agent:alice", tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).0
}
fn film() -> (Arc<App>, String) {
    let app = App::new(Engine::new());
    ok(&app, "timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [64, 36]}));
    let c = ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "4s", "params": {"color": [0.5, 0.4, 0.3, 1.0]}}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    (app, c)
}
// ------------------------------------------------------------------ G9
#[test]
fn a_key_that_is_moved_lies_on_top() {
    for (from, to) in [(0.0, 1.0), (1.0, 0.0), (2.0, 1.0), (0.0, 2.0)] {
        let (app, c) = film();
        for (t, v) in [(0.0, 10.0), (1.0, 50.0), (2.0, 90.0)] {
            ok(&app, "keyframe", json!({"op": "add", "target": c, "param": "opacity", "at": t, "value": v}));
        }
        let keys = || {
            let l = ok(&app, "keyframe", json!({"op": "list", "target": c, "param": "opacity"})).to_string();
            let v: Value = serde_json::from_str(&l).unwrap();
            let k = v.pointer("/value/keys").cloned().unwrap_or_else(|| panic!("{l}"));
            k.as_array().unwrap().iter().map(|k| (k["t"].as_f64().or(k["s"].as_f64()).unwrap(), k["v"].as_f64().unwrap())).collect::<Vec<_>>()
        };
        let value = |t: f64| [(0.0, 10.0), (1.0, 50.0), (2.0, 90.0)].iter().find(|x| x.0 == t).unwrap().1;
        let mut want: Vec<(f64, f64)> = [0.0, 1.0, 2.0].into_iter().filter(|t| *t != from && *t != to).map(|t| (t, value(t))).collect();
        want.push((to, value(from)));
        want.sort_by(|a, b| a.0.total_cmp(&b.0));
        let before = app.engine.doc.snapshot();
        // an agent is asked first: no key is taken away unasked
        let call = json!({"op": "move", "target": c, "param": "opacity", "at": from, "to": to});
        let e = format!("{:#}", run(&app, "agent:alice", "keyframe", call.clone()).unwrap_err());
        assert!(e.contains("a key is there already") && app.engine.doc.snapshot().sequences == before.sequences, "{e}");
        let forced = |a: &Value| ok(&app, "batch", json!({"ops": [{"tool": "keyframe", "args": a}], "force": true}));
        let o = forced(&call);
        assert_eq!(keys(), want, "{from} to {to}: {o}");
        assert!(o.to_string().contains("the moved one is in its place"), "{o}");
        let moved = app.engine.doc.snapshot();
        // as op=edit does it
        app.engine.doc.undo();
        assert_eq!(app.engine.doc.snapshot().sequences, before.sequences);
        forced(&json!({"op": "edit", "edits": [{"target": c, "param": "opacity", "at": from, "to": to}]}));
        assert_eq!(app.engine.doc.snapshot().sequences, moved.sequences, "{from} to {to}");
    }
    // where nothing lies, nothing is said; one that stays where it is, stays
    let (app, c) = film();
    for (t, v) in [(0.0, 10.0), (1.0, 50.0)] {
        ok(&app, "keyframe", json!({"op": "add", "target": c, "param": "opacity", "at": t, "value": v}));
    }
    for to in [1.0, 2.0] {
        let o = ok(&app, "keyframe", json!({"op": "move", "target": c, "param": "opacity", "at": 1.0, "to": to}));
        assert!(o["warnings"].is_null(), "{o}");
    }
}
// ------------------------------------------------------------------ G10
#[test]
fn a_lut_that_went_away_is_not_shown() {
    let home = Home::new();
    let dir = std::env::temp_dir().join(format!("pn-lut-away-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let lut = dir.join("film.cube");
    let text = "LUT_3D_SIZE 2\n1 1 1\n0 1 1\n1 0 1\n0 0 1\n1 1 0\n0 1 0\n1 0 0\n0 0 0\n";
    std::fs::write(&lut, text).unwrap();
    let (app, c) = film();
    let shot = || run(&app, "agent:alice", "frame_get", json!({"op": "frame", "at": 1, "format": "png"})).unwrap();
    let bare = shot().1;
    ok(&app, "lut", json!({"op": "apply", "lut": lut, "clips": [c]}));
    let with = shot().1;
    assert!(with != bare);
    let news = |o: &Value| o["missing_luts"].to_string();
    assert_eq!(news(&ok(&app, "marker", json!({"op": "add", "at": 0}))), "null");
    let wait = || std::thread::sleep(std::time::Duration::from_millis(1200));
    std::fs::rename(&lut, dir.join("away.cube")).unwrap();
    wait();
    // the next answer says it, whatever it is of, and once; the picture is without it and says so each time
    let o = ok(&app, "marker", json!({"op": "add", "at": 1}));
    assert!(news(&o).contains("film.cube") && news(&o).contains("is not there: what uses it is shown without it"), "{o}");
    for _ in 0..2 {
        let (o, p) = shot();
        assert!(news(&o) == "null" && o["warnings"].to_string().contains("film.cube"), "{o}");
        assert!(p == bare, "it is shown as it was");
    }
    let o = ok(&app, "project", json!({"op": "validate"}));
    assert!(o["findings"].to_string().contains("film.cube is not there"), "{o}");
    // it is there again
    std::fs::rename(dir.join("away.cube"), &lut).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2200));
    let (o, p) = shot();
    assert!(news(&o).contains("is there again") && p == with && !o["warnings"].to_string().contains("film.cube"), "{o}");
    // who opens a film hears of it at once
    ok(&app, "project", json!({"op": "save_as", "path": dir.join("f.pounce")}));
    std::fs::remove_file(&lut).unwrap();
    let other = App::new(Engine::new());
    let o = ok(&other, "project", json!({"op": "open", "path": dir.join("f.pounce")}));
    assert!(news(&o).contains("film.cube") && news(&ok(&other, "project_get", json!({}))) == "null", "{o}");
    // what nobody uses any more is nothing to tell; a person is told in the window
    let o = run(&app, "person", "marker", json!({"op": "add", "at": 2})).unwrap().0;
    assert_eq!(news(&o), "null");
    std::fs::remove_dir_all(dir).unwrap();
    drop(home);
}
// ------------------------------------------------------------------ G12
#[test]
fn a_preset_holds_what_it_says() {
    let home = Home::new();
    let (app, _) = film();
    let held = |key: &str| ok(&app, "library", json!({"op": "list"}))["own"].as_array().unwrap().iter().find(|o| o["key"] == key).unwrap()["values"].clone();
    let max = 500.0;
    let o = ok(&app, "library", json!({"op": "save", "type": "fx:gaussian_blur", "name": "p", "values": {"radius": 99999}}));
    let key = o["key"].as_str().unwrap().to_string();
    let set = o["clamped"][0]["set"].as_f64().unwrap();
    assert!(set <= max && o["values"]["radius"].as_f64() == Some(set) && held(&key)["radius"].as_f64() == Some(set), "{o} {}", held(&key));
    let o = ok(&app, "library", json!({"op": "set", "keys": [key], "values": {"radius": 88888}}));
    assert!(o["clamped"][0]["set"].as_f64() == Some(set) && held(&key)["radius"].as_f64() == Some(set), "{o} {}", held(&key));
    // inside of its range it is what was given, also where it is the value that it has by itself
    for v in [3.5, set] {
        ok(&app, "library", json!({"op": "set", "keys": [key], "values": {"radius": v}}));
        assert_eq!(held(&key)["radius"].as_f64(), Some(v));
    }
    let all = ok(&app, "library", json!({"op": "save", "type": "title:basic", "name": "t", "values": {"size": 72, "text": "x", "color": "#ff0000"}}));
    let v = held(all["key"].as_str().unwrap());
    assert!(v["text"] == "x" && v["size"].is_number() && !v["color"].is_null(), "{v}");
    drop(home);
}
