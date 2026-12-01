//! S7 of V-6, round 8: a folder that was copied with its media works with its own copy of them, not with the recordings of the folder that it came
//! from. And what agents leave of autosaves and of a damaged file, as calls.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn room(n: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/copied").join(format!("{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn tone(p: &Path, hz: f64, level: f32) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    let v: Vec<f32> = (0..96_000).map(|i| ((i / 2) as f64 * hz * std::f64::consts::TAU / 48e3).sin() as f32 * level).collect();
    pn_media::write_wav(p, 48000, 2, 16, &v).unwrap();
}
/// A whole folder, as the Finder copies it.
fn copy(a: &Path, b: &Path) {
    std::fs::create_dir_all(b).unwrap();
    for e in std::fs::read_dir(a).unwrap().flatten() {
        let (p, to) = (e.path(), b.join(e.file_name()));
        if std::fs::symlink_metadata(&p).unwrap().is_symlink() {
            std::os::unix::fs::symlink(std::fs::read_link(&p).unwrap(), to).unwrap();
        } else if p.is_dir() {
            copy(&p, &to)
        } else if !p.to_string_lossy().ends_with(".lock") {
            std::fs::copy(&p, &to).unwrap();
        }
    }
}
fn call(app: &App, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a)).map(|o| o.json)
}
fn ok(app: &App, tool: &str, a: Value) -> Value {
    call(app, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
/// `a/film.pounce` with a tone and a run of sounds beside it, one in the folder next to it, and one far away.
fn film(d: &Path) -> Arc<App> {
    tone(&d.join("a/media/one.wav"), 440.0, 0.5);
    tone(&d.join("a/two.wav"), 550.0, 0.5);
    tone(&d.join("shared/three.wav"), 660.0, 0.5);
    tone(&d.join("far/four.wav"), 770.0, 0.5);
    let app = App::new(Engine::new());
    app.allow("all").unwrap();
    ok(&app, "project", json!({"op": "new", "name": "film", "rate": "25", "size": [320, 180], "discard": true}));
    let all: Vec<PathBuf> = ["a/media/one.wav", "a/two.wav", "shared/three.wav", "far/four.wav"].map(|p| d.join(p)).into();
    ok(&app, "media_import", json!({"paths": all}));
    let ids: Vec<String> = app.project().media.keys().map(|i| format!("media:{i}")).collect();
    ok(&app, "timeline", json!({"op": "from_media", "name": "T", "media": ids}));
    ok(&app, "project", json!({"op": "save_as", "path": d.join("a/film.pounce")}));
    app
}
fn path(app: &App, name: &str) -> PathBuf {
    let p = app.project();
    PathBuf::from(&p.media.values().find(|m| m.name.starts_with(name)).unwrap_or_else(|| panic!("{name}")).path)
}
fn proxy(app: &App, name: &str) -> PathBuf {
    PathBuf::from(&app.project().media.values().find(|m| m.name.starts_with(name)).unwrap().proxy_path)
}
fn id(app: &App, name: &str) -> String {
    format!("media:{}", app.project().media.values().find(|m| m.name.starts_with(name)).unwrap().id)
}
fn said(app: &App, name: &str) -> Value {
    let o = ok(app, "media_get", json!({"ids": [id(app, name)]}));
    let items = o["media"].as_array().or(o["items"].as_array()).unwrap_or_else(|| panic!("{o}"));
    items[0]["beside"].clone()
}
fn notes(o: &Value) -> Vec<String> {
    o["notes"].as_array().into_iter().flatten().map(|v| v.as_str().unwrap().to_string()).collect()
}
fn lufs(app: &App) -> f64 {
    let o = ok(app, "audio_measure", json!({"op": "loudness", "from": 0, "to": "2s"}));
    o["integrated_lufs"].as_f64().or(o["integrated"].as_f64()).or(o["lufs"].as_f64()).unwrap_or_else(|| panic!("{o}"))
}

#[test]
fn a_copied_folder_uses_its_own_media() {
    let _home = Home::new();
    let d = room("folder");
    let app = film(&d);
    let file = |f: &str| d.join(f).join("film.pounce");
    // its own folder: nothing to say
    let o = ok(&app, "project", json!({"op": "open", "path": file("a")}));
    assert!(notes(&o).is_empty(), "{o}");
    assert_eq!((path(&app, "one"), said(&app, "one")), (d.join("a/media/one.wav"), Value::Null));
    ok(&app, "marker", json!({"op": "add", "at": "1s", "name": "m"}));
    ok(&app, "project", json!({"op": "save"}));
    // small copies: beside it, in a folder of the project, and far away
    let small = |n: &str| d.join(format!("a/{n}"));
    std::fs::create_dir_all(d.join("a/small")).unwrap();
    for f in [small("small/one.mov"), small("two.LRF"), d.join("far/small.mov")] {
        std::fs::write(f, "small").unwrap();
    }
    app.engine
        .doc
        .edit("small copies", "", |p| {
            for m in p.media.values_mut() {
                let f = match m.name.as_str() { "one.wav" => small("small/one.mov"), "two.wav" => small("two.LRF"), _ => continue };
                Arc::make_mut(m).proxy_path = f.to_string_lossy().into_owned()
            }
            Ok(())
        })
        .unwrap();
    ok(&app, "project", json!({"op": "save"}));
    copy(&d.join("a"), &d.join("b"));
    copy(&d.join("a"), &d.join("deep/er/c"));
    // (another one is none)
    std::fs::write(d.join("deep/er/c/two.LRF"), "another").unwrap();
    let o = ok(&app, "project", json!({"op": "open", "path": file("b")}));
    assert_eq!(path(&app, "one"), d.join("b/media/one.wav"));
    assert_eq!(path(&app, "two"), d.join("b/two.wav"));
    // where the old place is the place of all of them
    assert_eq!(path(&app, "three"), d.join("shared/three.wav"));
    assert_eq!(path(&app, "four"), d.join("far/four.wav"));
    // once, with the names
    let n = notes(&o);
    assert_eq!(n.len(), 1, "{n:?}");
    assert!(n[0].starts_with("2 media ") && n[0].contains("one.wav") && n[0].contains("two.wav") && !n[0].contains("three"), "{n:?}");
    let s = said(&app, "one").to_string();
    assert!(s.contains(d.join("a/media/one.wav").to_str().unwrap()), "{s}");
    assert_eq!((said(&app, "three"), said(&app, "four")), (Value::Null, Value::Null));
    assert_eq!(o["offline_media"], json!([]));
    assert!(o["unsaved_because"].is_null() && !app.engine.doc.dirty(), "opening changes nothing: {o}");
    assert_eq!((proxy(&app, "one"), proxy(&app, "two")), (d.join("b/small/one.mov"), d.join("b/two.LRF")));
    // what happens in the old folder is nothing to this one
    let before = lufs(&app);
    tone(&d.join("a/media/one.wav"), 440.0, 0.01);
    let o = ok(&app, "media_get", json!({}));
    assert!(o["replaced_media"].is_null(), "{o}");
    assert!((lufs(&app) - before).abs() < 0.05);
    // an older version of it: the same
    let v = ok(&app, "project", json!({"op": "versions"}));
    let one = v["versions"][0]["path"].as_str().unwrap_or_else(|| panic!("{v}")).to_string();
    assert!(Path::new(&one).starts_with(d.join("b")), "{one}");
    ok(&app, "project", json!({"op": "restore", "path": one}));
    assert_eq!(path(&app, "one"), d.join("b/media/one.wav"), "restore");
    assert!(app.project().active().unwrap().markers.is_empty(), "it is the state before");
    ok(&app, "history", json!({"op": "undo"}));
    assert_eq!(path(&app, "one"), d.join("b/media/one.wav"), "undo");
    let o = ok(&app, "project", json!({"op": "open", "path": file("b"), "version": one, "discard": true}));
    assert_eq!(path(&app, "one"), d.join("b/media/one.wav"), "version");
    assert_eq!(notes(&o).len(), 1, "{o}");
    // another depth: the folder beside it is not beside this one
    ok(&app, "project", json!({"op": "open", "path": file("deep/er/c"), "discard": true}));
    assert_eq!(path(&app, "two"), d.join("deep/er/c/two.wav"));
    assert_eq!(path(&app, "three"), d.join("shared/three.wav"));
    assert_eq!(path(&app, "four"), d.join("far/four.wav"));
    assert_eq!((proxy(&app, "one"), proxy(&app, "two")), (d.join("deep/er/c/small/one.mov"), d.join("a/two.LRF")));
    // saved, it is where its media are: nothing to say any more
    ok(&app, "project", json!({"op": "open", "path": file("b"), "discard": true}));
    ok(&app, "marker", json!({"op": "add", "at": "0.5s", "name": "n"}));
    ok(&app, "project", json!({"op": "save"}));
    let text = std::fs::read_to_string(file("b")).unwrap();
    assert!(!text.contains(d.join("a/").to_str().unwrap()), "{text}");
    let o = ok(&app, "project", json!({"op": "open", "path": file("b")}));
    assert!(notes(&o).is_empty() && said(&app, "one").is_null(), "{o}");
    // the old one is what it was
    let o = ok(&app, "project", json!({"op": "open", "path": file("a")}));
    assert_eq!(path(&app, "one"), d.join("a/media/one.wav"));
    assert!(notes(&o).is_empty(), "{o}");
    let _ = std::fs::remove_dir_all(&d);
}
/// Only what is the recording: the old place counts when something else lies beside the project, and when it is the same file.
#[test]
fn what_lies_beside_is_the_recording_or_it_is_not_taken() {
    let _home = Home::new();
    let d = room("identity");
    let app = film(&d);
    let file = |f: &str| d.join(f).join("film.pounce");
    let (a, b) = (d.join("a"), d.join("b"));
    copy(&a, &b);
    // another recording of the same length under the name, with the time of the old one
    tone(&b.join("media/one.wav"), 441.0, 0.5);
    let t = std::fs::metadata(a.join("media/one.wav")).unwrap().modified().unwrap();
    std::fs::File::options().write(true).open(b.join("media/one.wav")).unwrap().set_modified(t).unwrap();
    // the same one, touched
    std::fs::File::options().write(true).open(b.join("two.wav")).unwrap().set_modified(t + std::time::Duration::from_secs(99)).unwrap();
    let o = ok(&app, "project", json!({"op": "open", "path": file("b")}));
    assert_eq!((path(&app, "one"), path(&app, "two")), (a.join("media/one.wav"), b.join("two.wav")));
    let n = notes(&o);
    assert_eq!(n.len(), 2, "{n:?}");
    assert!(n.iter().any(|l| l.starts_with("1 media ") && l.contains("two.wav") && !l.contains("one.wav")), "{n:?}");
    assert!(n.iter().any(|l| l.contains("another recording") && l.contains("one.wav") && !l.contains("two.wav")), "{n:?}");
    let s = said(&app, "one").to_string();
    assert!(s.contains("another recording") && s.contains(b.join("media/one.wav").to_str().unwrap()), "{s}");
    // shorter, longer, empty, a folder, nothing
    let first = std::fs::read(a.join("two.wav")).unwrap();
    for (k, with) in [Some(first[..first.len() - 1].to_vec()), Some([&first[..], b"x"].concat()), Some(vec![]), None].into_iter().enumerate() {
        std::fs::remove_file(b.join("two.wav")).unwrap_or_default();
        match with {
            Some(w) => std::fs::write(b.join("two.wav"), w).unwrap(),
            None => std::fs::create_dir(b.join("two.wav")).unwrap(),
        }
        ok(&app, "project", json!({"op": "open", "path": file("b"), "discard": true}));
        assert_eq!(path(&app, "two"), a.join("two.wav"), "{k}");
    }
    std::fs::remove_dir(b.join("two.wav")).unwrap();
    // what cannot be read, or never ends
    std::fs::write(b.join("two.wav"), &first).unwrap();
    std::fs::set_permissions(b.join("two.wav"), std::os::unix::fs::PermissionsExt::from_mode(0o000)).unwrap();
    ok(&app, "project", json!({"op": "open", "path": file("b"), "discard": true}));
    assert_eq!((path(&app, "two"), said(&app, "two")), (a.join("two.wav"), Value::Null));
    std::fs::remove_file(b.join("two.wav")).unwrap();
    assert!(std::process::Command::new("mkfifo").arg(b.join("two.wav")).status().unwrap().success());
    ok(&app, "project", json!({"op": "open", "path": file("b"), "discard": true}));
    assert_eq!((path(&app, "two"), said(&app, "two")), (a.join("two.wav"), Value::Null));
    std::fs::remove_file(b.join("two.wav")).unwrap();
    let o = ok(&app, "project", json!({"op": "open", "path": file("b"), "discard": true}));
    assert_eq!(path(&app, "two"), a.join("two.wav"));
    assert!(!notes(&o).iter().any(|l| l.contains("two.wav")) && said(&app, "two").is_null(), "nothing lies there: {o}");
    // the old place is gone: what lies beside it, as ever
    std::fs::write(b.join("two.wav"), &first).unwrap();
    std::fs::rename(a.join("two.wav"), a.join("gone.wav")).unwrap();
    ok(&app, "project", json!({"op": "open", "path": file("b"), "discard": true}));
    assert_eq!(path(&app, "two"), b.join("two.wav"));
    std::fs::rename(a.join("gone.wav"), a.join("two.wav")).unwrap();
    // the same file by another way: a link to the folder, a link to the media, a hard link
    std::os::unix::fs::symlink(&a, d.join("way")).unwrap();
    let o = ok(&app, "project", json!({"op": "open", "path": file("way"), "discard": true}));
    assert!(notes(&o).is_empty() && path(&app, "two") == a.join("two.wav"), "{o}");
    let l = d.join("linked");
    std::fs::create_dir_all(&l).unwrap();
    std::fs::copy(file("a"), l.join("film.pounce")).unwrap();
    std::os::unix::fs::symlink(a.join("media"), l.join("media")).unwrap();
    std::fs::hard_link(a.join("two.wav"), l.join("two.wav")).unwrap();
    let o = ok(&app, "project", json!({"op": "open", "path": file("linked"), "discard": true}));
    assert!(notes(&o).is_empty(), "{o}");
    assert_eq!((path(&app, "one"), path(&app, "two")), (a.join("media/one.wav"), a.join("two.wav")));
    // an item of which nothing is known
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(file("b")).unwrap()).unwrap();
    for m in v["media"].as_object_mut().unwrap().values_mut() {
        let i = m["info"].as_object_mut().unwrap();
        for k in ["file_size", "fingerprint", "mtime_ns"] {
            i.remove(k);
        }
    }
    std::fs::write(file("b"), v.to_string()).unwrap();
    let o = ok(&app, "project", json!({"op": "open", "path": file("b"), "discard": true}));
    assert_eq!(path(&app, "two"), a.join("two.wav"), "{o}");
    assert!(notes(&o).is_empty(), "nothing is known of it: {o}");
    let _ = std::fs::remove_dir_all(&d);
}
/// S6, as the reviewer found it: the file is cut, an older version is opened and saved.
#[test]
fn a_damaged_file_takes_no_ones_place() {
    let _home = Home::new();
    let d = room("cut");
    let app = film(&d);
    let f = d.join("a/film.pounce");
    let person = |n: &str| {
        app.call(&Ctx { actor: "person", ..Ctx::none() }, "marker", json!({"op": "add", "at": "1s", "name": n})).unwrap();
        app.call(&Ctx { actor: "person", ..Ctx::none() }, "project", json!({"op": "save"})).unwrap();
        std::fs::read(&f).unwrap()
    };
    person("first");
    let theirs = person("theirs");
    ok(&app, "marker", json!({"op": "add", "at": "1.5s", "name": "agent"}));
    ok(&app, "project", json!({"op": "save"}));
    let kept = pn_model::serialize::saves_of(&f);
    assert_eq!(std::fs::read(kept.join("person.pounce")).unwrap(), theirs);
    let whole = std::fs::read(&f).unwrap();
    std::fs::write(&f, &whole[..whole.len() / 2]).unwrap();
    assert!(call(&app, "project", json!({"op": "open", "path": f, "discard": true})).is_err());
    ok(&app, "project", json!({"op": "open", "path": f, "version": kept.join("1.pounce"), "discard": true}));
    ok(&app, "marker", json!({"op": "add", "at": "0.5s", "name": "on"}));
    ok(&app, "project", json!({"op": "save"}));
    assert_eq!(std::fs::read(kept.join("person.pounce")).unwrap(), theirs);
    assert_eq!(std::fs::read(kept.join("1.pounce")).unwrap(), whole[..whole.len() / 2]);
    let _ = std::fs::remove_dir_all(&d);
}
