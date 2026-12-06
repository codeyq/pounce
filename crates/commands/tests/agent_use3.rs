//! What the third agent could do without a word (target/scratch/review3-agent/agent-use-3.md): versions of another project, links around the
//! lock, replacing without anybody being asked, values that become other values.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn dir(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-use3-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn run(app: &App, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a)).map(|o| o.json)
}
fn ok(app: &App, tool: &str, a: Value) -> Value {
    run(app, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
fn no(app: &App, tool: &str, a: Value, words: &[&str]) {
    let e = match run(app, tool, a.clone()) {
        Ok(v) => panic!("{tool} {a} was accepted: {v}"),
        Err(e) => format!("{e:#}"),
    };
    for w in words {
        assert!(e.contains(w), "{tool} {a}: no '{w}' in: {e}");
    }
}
/// A project saved `n` times under a name, so that it has backups.
fn saved(f: &Path, name: &str, n: usize) -> Arc<App> {
    let app = App::new(Engine::new());
    ok(&app, "project", json!({"op": "new", "name": format!("{name} 0"), "discard": true}));
    for i in 1..=n {
        ok(&app, "project_settings", json!({"op": "set", "values": {"name": format!("{name} {i}")}}));
        ok(&app, "project", if i == 1 { json!({"op": "save_as", "path": f}) } else { json!({"op": "save"}) });
    }
    app
}
/// X3: a version belongs to its project.
#[test]
fn a_version_is_one_of_the_project() {
    let d = dir("version");
    let (a, b) = (d.join("a.pounce"), d.join("demo.pounce"));
    drop(saved(&b, "demo", 3));
    let app = saved(&a, "film", 3);
    let own = |v: &Value| v["versions"].as_array().unwrap().clone();
    let list = own(&ok(&app, "project", json!({"op": "versions"})));
    assert_eq!(list.len(), 2, "{list:?}");
    assert_eq!(own(&ok(&app, "project", json!({"op": "versions", "path": a}))), list, "the same for a file that is not open");
    // another project, its backups, a copy of this one, anything else: not versions, whatever they are
    std::fs::copy(&a, d.join("copy.pounce")).unwrap();
    std::fs::write(d.join("text.txt"), "x").unwrap();
    let before = std::fs::read(&a).unwrap();
    for (v, why) in [
        (b.clone(), "another project ('demo 3')"),
        (d.join(".demo.pounce.saves/1.pounce"), "another project"),
        (d.join("copy.pounce"), "not one of the versions"),
        (d.join("text.txt"), "not one of the versions"),
        (d.join("missing.pounce"), "not one of the versions"),
        (a.clone(), "not one of the versions"),
    ] {
        no(&app, "project", json!({"op": "open", "path": a, "version": v}), &[why, "backup:1"]);
        no(&app, "project", json!({"op": "restore", "path": v}), &[why]);
        assert_eq!((app.project().name.as_str(), std::fs::read(&a).unwrap() == before), ("film 3", true));
    }
    // also when it was put among the backups
    std::fs::copy(&b, d.join(".a.pounce.saves/4.pounce")).unwrap();
    assert_eq!(own(&ok(&app, "project", json!({"op": "versions"}))), list, "what is listed is what is accepted");
    let o = ok(&app, "project", json!({"op": "versions"}));
    assert!(o["other_projects"][0]["name"] == "demo 3" && o["other_projects"][0]["path"].as_str().unwrap().ends_with("4.pounce"), "{o}");
    no(&app, "project", json!({"op": "open", "path": a, "version": d.join(".a.pounce.saves/4.pounce")}), &["another project ('demo 3')"]);
    no(&app, "project", json!({"op": "restore", "path": d.join(".a.pounce.saves/4.pounce")}), &["another project ('demo 3')"]);
    // those that are, by path and by what the list calls them
    for v in [list[0]["path"].clone(), list[0]["id"].clone(), json!("1")] {
        let o = ok(&app, "project", json!({"op": "open", "path": a, "version": v}));
        assert!(o["unsaved_because"].is_string() && o["name"] == "film 2", "{v}: {o}");
        ok(&app, "project", json!({"op": "open", "path": a}));
    }
    ok(&app, "project", json!({"op": "restore", "path": list[1]["path"]}));
    assert_eq!(app.project().name, "film 1");
    ok(&app, "project", json!({"op": "open", "path": a, "discard": true}));
    // of a damaged file: what is left of it says which project it is
    let whole = std::fs::read_to_string(&a).unwrap();
    std::fs::write(&a, &whole[..whole.len() / 2]).unwrap();
    no(&app, "project", json!({"op": "open", "path": a, "version": b}), &["another project ('demo 3')"]);
    assert_eq!(ok(&app, "project", json!({"op": "open", "path": a, "version": "backup:1", "discard": true}))["name"], "film 2");
    // nothing is left of it: its restore points and backups agree about it
    std::fs::write(&a, "").unwrap();
    no(&app, "project", json!({"op": "open", "path": a, "version": b}), &["demo 3"]);
    assert_eq!(ok(&app, "project", json!({"op": "open", "path": a, "version": "backup:1", "discard": true}))["name"], "film 2");
    drop(app);
    std::fs::remove_dir_all(&d).unwrap();
}
/// X4: a link is the file it points to, for opening, the lock and saving.
#[test]
fn a_link_is_the_file_it_points_to() {
    let d = dir("links");
    let (f, l) = (d.join("doc.pounce"), d.join("sub/alias.pounce"));
    std::fs::create_dir(d.join("sub")).unwrap();
    drop(saved(&f, "doc", 1));
    std::os::unix::fs::symlink("../doc.pounce", &l).unwrap();
    std::os::unix::fs::symlink("sub/alias.pounce", d.join("second.pounce")).unwrap();
    let app = App::new(Engine::new());
    for link in [&l, &d.join("second.pounce")] {
        let o = ok(&app, "project", json!({"op": "open", "path": link}));
        assert_eq!((o["path"].as_str(), app.project().path.as_str()), (f.to_str(), f.to_str().unwrap()), "{o}");
        assert!(o["note"].as_str().unwrap().contains("is a link to") && d.join(".doc.pounce.lock").exists() && !d.join("sub/.alias.pounce.lock").exists(), "{o}");
        ok(&app, "project_settings", json!({"op": "set", "values": {"name": format!("by {}", link.file_name().unwrap().to_str().unwrap())}}));
        let o = ok(&app, "project", json!({"op": "save"}));
        assert_eq!(o["saved"].as_str(), f.to_str());
        assert!(link.symlink_metadata().unwrap().file_type().is_symlink() && std::fs::read_to_string(&f).unwrap().contains("by "));
    }
    // saving to the link is saving to the file, and said
    let o = ok(&app, "project", json!({"op": "save_as", "path": l}));
    assert!(o["saved"].as_str() == f.to_str() && o["note"].as_str().unwrap().contains("link"), "{o}");
    // another process holds the file: through the link it is held as well
    let mut other = std::process::Command::new("/bin/sleep").arg("60").spawn().unwrap();
    app.engine.doc.unlock();
    let lock = json!({"host": sys::host_name(), "boot": sys::boot_id(), "pid": other.id(), "role": "pounce mcp", "since": 1, "at": 1});
    std::fs::write(d.join(".doc.pounce.lock"), lock.to_string()).unwrap();
    let b = App::new(Engine::new());
    let o = ok(&b, "project", json!({"op": "open", "path": l}));
    assert!(o["read_only"] == true && o["held_by"]["pid"] == other.id(), "{o}");
    for a in [json!({"op": "save"}), json!({"op": "save_as", "path": l, "overwrite": true})] {
        no(&b, "project", a, &["is open in pounce mcp"]);
    }
    // another project does not take its place either
    let c = saved(&d.join("other.pounce"), "other", 1);
    // (and nobody can allow an agent to replace another project)
    c.allow("replace").unwrap();
    for op in ["save_as", "save_copy", "new"] {
        let mut a = json!({"op": op, "path": l, "overwrite": true});
        if op == "new" {
            a["discard"] = json!(true)
        }
        no(&c, "project", a, &["another project"]);
    }
    drop(c);
    assert!(l.symlink_metadata().unwrap().file_type().is_symlink());
    other.kill().unwrap();
    other.wait().unwrap();
    // a link to nothing is no place to save to
    std::os::unix::fs::symlink("gone.pounce", d.join("dangling.pounce")).unwrap();
    no(&b, "project", json!({"op": "save_as", "path": d.join("dangling.pounce"), "overwrite": true}), &["link", "gone.pounce"]);
    // a circle of links neither
    std::os::unix::fs::symlink("ring.pounce", d.join("ring.pounce")).unwrap();
    no(&b, "project", json!({"op": "save_as", "path": d.join("ring.pounce"), "overwrite": true}), &["ring.pounce"]);
    drop((app, b));
    std::fs::remove_dir_all(&d).unwrap();
}
/// A file with several names: saving would give one of them another file, so it is refused until that is what is wanted.
#[test]
fn a_file_with_several_names_is_not_separated_unasked() {
    let d = dir("hard");
    let (f, l) = (d.join("doc.pounce"), d.join("second.pounce"));
    drop(saved(&f, "doc", 1));
    std::fs::hard_link(&f, &l).unwrap();
    for (open, other) in [(&l, &f), (&f, &l)] {
        let app = App::new(Engine::new());
        let o = ok(&app, "project", json!({"op": "open", "path": open}));
        assert!(o["read_only"] == true && o["note"].as_str().unwrap().contains("2 names"), "{o}");
        ok(&app, "project_settings", json!({"op": "set", "values": {"name": "changed"}}));
        let before = std::fs::read(other).unwrap();
        no(&app, "project", json!({"op": "save"}), &["2 names", "save_as", "overwrite=true"]);
        assert_eq!((std::fs::read(open).unwrap(), std::fs::read(other).unwrap()), (before.clone(), before));
        drop(app);
    }
    // another name of the open project is the open project
    let app = App::new(Engine::new());
    ok(&app, "project", json!({"op": "open", "path": f}));
    for a in [json!({"op": "save_copy", "path": l, "overwrite": true}), json!({"op": "new", "path": l, "overwrite": true, "discard": true})] {
        no(&app, "project", a, &["the open project"]);
    }
    // on purpose: this name gets the new content, the others keep what they had, and it is said
    ok(&app, "project_settings", json!({"op": "set", "values": {"name": "changed"}}));
    let before = std::fs::read(&l).unwrap();
    let o = ok(&app, "project", json!({"op": "save", "overwrite": true}));
    assert!(o["note"].as_str().unwrap().contains("separate"), "{o}");
    assert!(std::fs::read_to_string(&f).unwrap().contains("changed") && std::fs::read(&l).unwrap() == before);
    ok(&app, "project", json!({"op": "save"}));
    drop(app);
    std::fs::remove_dir_all(&d).unwrap();
}
/// A clip in a timeline, so that there is something to write.
fn with_titles(app: &App) {
    ok(app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
    ok(app, "subtitle", json!({"op": "add", "text": "one", "at": 0, "dur": 1}));
}
/// X6: what replaces a file that this session did not make, takes a project away or ejects a disk needs somebody's word, also where no window
/// can ask for it. The session has it from its start, or from the settings of this Mac.
#[test]
fn rights_hold_without_a_window() {
    let d = dir("rights");
    let (home, out) = (d.join("home"), d.join("out"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&out).unwrap();
    // a project that was there before this session
    drop(saved(&home.join("film.pounce"), "film", 1));
    let app = App::new(Engine::new());
    ok(&app, "project", json!({"op": "open", "path": home.join("film.pounce")}));
    with_titles(&app);
    ok(&app, "project", json!({"op": "save"}));
    let f = out.join("subs.srt");
    std::fs::write(&f, "somebody's").unwrap();
    let srt = |p: &Path| json!({"op": "export_srt", "track": "S1", "path": p, "overwrite": true});
    for (tool, a) in [
        ("subtitle", srt(&f)),
        ("command_run", json!({"id": "subtitle", "args": srt(&f)})),
        ("subtitle", json!({"op": "export_srt", "track": "S1", "path": f, "overwrite": "true"})),
        ("command_run", json!({"id": "subtitle", "args": {"op": "export_srt", "track": "S1", "path": f, "overwrite": "true"}})),
        ("command_run", json!({"id": "command_run", "args": {"id": "subtitle", "args": srt(&f)}})),
    ] {
        no(&app, tool, a, &["subs.srt", "nobody", "--allow replace", "Nothing was done"]);
        assert_eq!(std::fs::read(&f).unwrap(), b"somebody's");
    }
    // in the project's folder as well; over what it wrote itself it may
    std::fs::write(home.join("subs.srt"), "here").unwrap();
    no(&app, "subtitle", srt(&home.join("subs.srt")), &["subs.srt", "--allow replace"]);
    let mine = out.join("mine.srt");
    ok(&app, "subtitle", json!({"op": "export_srt", "track": "S1", "path": mine}));
    ok(&app, "subtitle", srt(&mine));
    // the person at the terminal decides alone
    let cli = |a: Value| app.call(&Ctx { actor: "cli", ..Ctx::none() }, "subtitle", a);
    cli(srt(&f)).unwrap();
    std::fs::write(&f, "somebody's").unwrap();
    // a session that was started with the right: done, said, and remembered with the project
    let app = App::new(Engine::new());
    app.allow("replace").unwrap();
    assert!(app.allow("everything").unwrap_err().to_string().contains("replace, take_over, eject, move"));
    ok(&app, "project", json!({"op": "open", "path": home.join("film.pounce")}));
    let o = ok(&app, "subtitle", srt(&f));
    assert!(o["allowed"][0].as_str().unwrap().contains("subs.srt") && o["allowed"][0].as_str().unwrap().contains("--allow replace"), "{o}");
    let n = ok(&app, "history", json!({"op": "list"}));
    assert!(n["notices"][0]["text"].as_str().unwrap().contains("subs.srt") && n["notices"][0]["actor"] == "agent:t", "{n}");
    // not for anything else
    no(&app, "media_release", json!({"volume": "/Volumes/None", "eject": true}), &["nobody", "--allow eject"]);
    // taking a project away
    let mut other = std::process::Command::new("/bin/sleep").arg("60").spawn().unwrap();
    let lock = home.join(".film.pounce.lock");
    let held = json!({"host": sys::host_name(), "boot": sys::boot_id(), "pid": other.id(), "role": "pounce mcp", "since": 1, "at": 1}).to_string();
    let b = App::new(Engine::new());
    app.engine.doc.unlock();
    std::fs::write(&lock, &held).unwrap();
    ok(&b, "project", json!({"op": "open", "path": home.join("film.pounce")}));
    no(&b, "project", json!({"op": "take_over"}), &["pounce mcp", "--allow take_over", "save_as"]);
    assert_eq!(std::fs::read_to_string(&lock).unwrap(), held);
    b.allow("take_over,eject").unwrap();
    let o = ok(&b, "project", json!({"op": "take_over"}));
    assert!(o["allowed"][0].as_str().unwrap().contains("--allow take_over"), "{o}");
    // also the one that lost it finds it in the history
    assert!(ok(&b, "history", json!({"op": "list"}))["notices"].to_string().contains("taken over"));
    other.kill().unwrap();
    other.wait().unwrap();
    drop((app, b));
    std::fs::remove_dir_all(&d).unwrap();
}
/// X6: who lost the project hears of it with the next call, whatever it is.
#[test]
fn a_lost_lock_is_told_at_once() {
    let d = dir("lost");
    let f = d.join("film.pounce");
    let app = saved(&f, "film", 1);
    with_titles(&app);
    ok(&app, "project", json!({"op": "save"}));
    assert!(ok(&app, "project_get", json!({}))["lock_lost"].is_null());
    let mut other = std::process::Command::new("/bin/sleep").arg("60").spawn().unwrap();
    std::fs::write(d.join(".film.pounce.lock"), json!({"host": sys::host_name(), "boot": sys::boot_id(), "pid": other.id(), "role": "pounce mcp", "since": 1, "at": 1}).to_string()).unwrap();
    for (tool, a) in [("app_info", json!({})), ("project_get", json!({})), ("subtitle", json!({"op": "add", "text": "two", "at": 2, "dur": 1})), ("batch", json!({"ops": [{"tool": "timeline", "args": {"op": "create"}}]}))] {
        let o = ok(&app, tool, a);
        assert!(o["lock_lost"].as_str().is_some_and(|s| s.contains("taken over by pounce mcp") && s.contains("save_as")), "{tool}: {o}");
    }
    no(&app, "edit", json!({"op": "delete", "clips": ["clip:99"]}), &["clip", "taken over by pounce mcp"]);
    let rev = app.engine.doc.revision();
    no(&app, "timeline", json!({"op": "create", "expect_rev": rev}), &["taken over by pounce mcp", "nothing was changed"]);
    assert_eq!(app.engine.doc.revision(), rev);
    // it ends: the project can be written again, and nothing is said any more
    other.kill().unwrap();
    other.wait().unwrap();
    assert!(ok(&app, "project_get", json!({}))["lock_lost"].is_null());
    ok(&app, "project", json!({"op": "save"}));
    drop(app);
    std::fs::remove_dir_all(&d).unwrap();
}
/// A process that ended and was not waited for holds nothing.
#[test]
fn a_zombie_holds_nothing() {
    let mut z = std::process::Command::new("/bin/sleep").arg("0").spawn().unwrap();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while sys::process_alive(z.id() as i32) && std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(20))
    }
    assert!(!sys::process_alive(z.id() as i32));
    z.wait().unwrap();
    assert!(sys::process_alive(std::process::id() as i32) && sys::process_alive(1), "of somebody else as well");
}
/// A timeline with clips to set things on.
fn table() -> Arc<App> {
    let app = App::new(Engine::new());
    ok(&app, "project", json!({"op": "new", "name": "x", "discard": true}));
    ok(&app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
    ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "4s"}}));
    app
}
/// X7: what cannot be meant is refused with the form of what can; what is brought into a range is told.
#[test]
fn no_value_becomes_another_without_a_word() {
    let app = table();
    let p = app.project();
    let c = format!("clip:{}", p.seq(p.active_sequence).unwrap().video[0].clips[0].id);
    let set = |v: Value| json!({"target": c, "values": v});
    let rev = app.engine.doc.revision();
    for (tool, a, words) in [
        ("param_set", set(json!({"opacity": true})), &["a number from 0 to 100", "not true"][..]),
        ("param_set", set(json!({"blend": 5})), &["one of normal|add", "not 5"]),
        ("param_set", set(json!({"blend": [5]})), &["one of normal|add"]),
        ("param_set", set(json!({"position": [1, true]})), &["2 numbers", "not true"]),
        ("param_set", set(json!({"position": [1, 2, 3]})), &["2 numbers"]),
        ("param_set", set(json!({"flip_h": 1})), &["true or false"]),
        ("param_set", set(json!({"opacity": {"add": "much"}})), &["expected a number"]),
        ("param_set", set(json!({"position": {"add": ["x", 1]}})), &["numbers"]),
        ("param_set", set(json!({"opacity": {"keys": [{"t": 0, "v": 1, "ease": [0, 1]}]}})), &["four numbers"]),
        ("param_set", set(json!({"opacity": {"keys": [{"t": 0, "v": 1, "value": 2}]}})), &["not 'value'"]),
        ("param_set", set(json!({"opacity": {"keys": [{"t": 0, "v": 1, "enabled": "no"}]}})), &["true or false"]),
        ("keyframe", json!({"op": "edit", "edits": [{"target": c, "param": "opacity", "at": 1, "v": [1, 2], "add": true}]}), &["up to 1 numbers"]),
        ("grade", json!({"op": "cdl_set", "clips": [c], "slope": [99999, 1, 1]}), &["slope", "from 0 to 1000"]),
        ("grade", json!({"op": "cdl_set", "clips": [c], "power": [0, 1, 1]}), &["power", "from 0.001"]),
        ("grade", json!({"op": "cdl_set", "clips": [c], "slope": [1, 1]}), &["list of 3 numbers", "got 2"]),
        ("grade", json!({"op": "auto", "clips": [c], "strength": 9}), &["strength", "from 0 to 1"]),
        ("stabilize", json!({"op": "set", "clips": [c], "smooth": -1}), &["smooth", "from 0 to 10"]),
        ("timeline", json!({"op": "create", "video_tracks": -1}), &["video_tracks", "from 0 to 100"]),
        ("project_settings", json!({"op": "set", "values": {"start_timecode": "99:99:99:99"}}), &["hh:mm:ss:ff", "23:59:59:24"]),
        ("project_settings", json!({"op": "set", "values": {"start_timecode": "01:00:00:25"}}), &["hh:mm:ss:ff"]),
        ("project_settings", json!({"op": "set", "values": {"timeline_rate": "0"}}), &["1 to 1000", "29.97"]),
        ("project_settings", json!({"op": "set", "values": {"lut_dirs": ["/a", 5]}}), &["not a path"]),
        ("edit", json!({"op": "move", "clips": [c], "dt": 0, "dtrack": 50}), &["dtrack 50", "track(op=add)", "up to 2"]),
        ("compound", json!({"op": "multicam", "media": ["media:1"], "offsets": [0, 1]}), &["one for each media", "2 for 1"]),
        ("select", json!({"clips": "codec:zzz"}), &["unknown codec 'zzz'", "Similar"]),
        ("media_get", json!({"space": "nope"}), &["unknown color space 'nope'", "Similar"]),
        ("media_get", json!({"fields": ["colour"]}), &["no 'colour'", "color"]),
        ("marker", json!({"op": "add", "at": format!("{c}.middel"), "name": "x"}), &["start, mid and end"]),
        ("fx", json!({"op": "reorder", "fx": "fx:1"}), &["index is required"]),
    ] {
        no(&app, tool, a, words);
    }
    assert_eq!(app.engine.doc.revision(), rev, "nothing was changed");
    // the ones that can be meant: done, and told
    let clamped = |a: Value| ok(&app, "param_set", a)["clamped"].to_string();
    assert!(clamped(set(json!({"opacity": 150}))).contains("\"asked\":150"));
    assert!(clamped(set(json!({"opacity": {"add": 500}}))).contains("\"set\":100"));
    let o = ok(&app, "grade", json!({"op": "cdl_set", "clips": [c], "slope": [900, 1, 1], "power": [0.01, 1, 1], "sat": 50}));
    for w in ["gain.r", "gamma.r", "saturation"] {
        assert!(o["clamped"].to_string().contains(w), "{o}");
    }
    let o = ok(&app, "param_set", set(json!({"opacity": {"keys": [{"t": 0, "v": 10}, {"t": 1, "v": 20}, {"t": 1, "v": 30}]}})));
    assert!(o["warnings"].to_string().contains("3 keys were given at 2 times"), "{o}");
    let o = ok(&app, "param_set", json!({"target": format!("node:{}/1", &c[5..]), "values": {"qual_lum": {"low": 0.9, "high": 0.1}}}));
    assert!(o["warnings"].to_string().contains("selects nothing"), "{o}");
    let o = ok(&app, "media_get", json!({"text": "space:nope"}));
    assert!(o["warnings"].to_string().contains("space:nope can match nothing"), "{o}");
    let o = ok(&app, "lut", json!({"op": "import", "paths": ["/x/a.wav"]}));
    assert!(o["failed"][0]["file"] == "/x/a.wav" && o["failed"][0]["error"].as_str().unwrap().contains("not a LUT"), "{o}");
    let o = ok(&app, "grade", json!({"op": "save", "clip": c, "name": "n".repeat(5000)}));
    assert!(o["warnings"].to_string().contains("80 characters"), "{o}");
    ok(&app, "grade", json!({"op": "saved_remove", "path": o["path"]}));
    // moving up by one above the top makes the one track it needs
    let o = ok(&app, "edit", json!({"op": "move", "clips": [c], "dt": 0, "dtrack": 2}));
    assert!(o["diff"].to_string().contains("V3"), "{o}");
    // and the move to the left ends at the head of the timeline, which is said
    let o = ok(&app, "edit", json!({"op": "move", "clips": [c], "dt": -100}));
    assert!(o["clamped"] == true && o["stopped_by"].as_str().unwrap().contains("starts there"), "{o}");
}
/// Every parameter of every schema, as an agent gives values to it: what is stored is what was given, or it is told, or it is refused.
#[test]
fn every_parameter_keeps_what_it_was_given() {
    use pn_model::{ParamSet, ParamType, schemas};
    let mut all: Vec<&'static pn_model::ParamSchema> =
        vec![schemas::clip_video(), schemas::clip_audio(), schemas::node(), schemas::window(), schemas::title(), schemas::track_audio(), schemas::layer(), schemas::transform_node(), schemas::job()];
    all.extend(schemas::VIDEO_FX.iter().chain(schemas::AUDIO_FX).chain(schemas::TRANSITIONS).chain(schemas::GENERATORS));
    let mut n = 0;
    pn_model::acting_as("agent:t", || {
        for s in all {
            for d in s.defs {
                let give = |v: &Value| {
                    let mut ps = ParamSet::default();
                    let told = pn_commands::value::told(|| pn_commands::value::set(&mut ps, s, d.id, v, None, None));
                    (told.0.map(|_| ps.get(s, s.find(d.id).unwrap(), Time::ZERO)), told.1, ps)
                };
                let at = format!("{}.{}", s.id, d.id);
                // the track of a ducker is written as a name and needs a timeline
                if d.id == "duck_source" {
                    continue;
                }
                let k = d.ty.comps().max(1);
                let bad: Vec<Value> = match d.ty {
                    ParamType::Str => vec![json!(5), json!(true), json!([1]), json!({"a": 1})],
                    ParamType::Bool => vec![json!(1), json!(0), json!(2), json!("maybe"), json!([1]), json!({"x": 1})],
                    ParamType::Choice => vec![json!(0), json!(1), json!(true), json!("no such choice"), json!([0]), json!(1.5)],
                    ParamType::Color => vec![json!(true), json!(1), json!("red"), json!("#12"), json!([1, "a", 1]), json!([1, 1, 1, 1, 1]), json!([])],
                    _ if k > 1 => vec![json!(true), json!([1, true]), json!(vec![1; k + 1]), json!([]), json!("abc"), json!({"nothing": 1})],
                    _ => vec![json!(true), json!(false), json!("abc"), json!([1, 2]), json!([true]), json!({"x": 1}), json!("5 parsecs")],
                };
                for v in bad {
                    n += 1;
                    assert!(give(&v).0.is_err(), "{at} = {v} was taken as {:?}", give(&v).0);
                }
                if !matches!(d.ty, ParamType::Float | ParamType::Int | ParamType::Angle | ParamType::Vec2 | ParamType::Vec3 | ParamType::Vec4) {
                    continue;
                }
                let span = (d.max - d.min).max(1.0);
                for x in [d.min, d.max, d.min + span * 0.37, d.max + span, d.min - span, d.def[0]] {
                    n += 1;
                    let v = if k > 1 { json!(vec![x; k]) } else { json!(x) };
                    let (Ok(got), told, _) = give(&v) else { panic!("{at} = {v} is refused: {:?}", give(&v).0) };
                    if got[..k].iter().any(|g| *g != x) {
                        assert!(!told.is_empty(), "{at} = {v} became {:?} without a word", &got[..k]);
                    } else {
                        assert!(told.is_empty(), "{at} = {v} was kept, but told: {told:?}");
                    }
                }
            }
        }
    });
    assert!(n > 3000, "{n}");
}
/// What an autosave belongs to is in the list, and in the answer when it is opened.
#[test]
fn autosaves_say_which_file_they_belong_to() {
    let d = dir("autosave");
    // two projects of one name
    std::fs::create_dir_all(d.join("b")).unwrap();
    let files = [d.join("film.pounce"), d.join("b/film.pounce")];
    let mut kept = vec![];
    for f in &files {
        let app = saved(f, "use3", 1);
        with_titles(&app);
        kept.push(ok(&app, "project", json!({"op": "autosave"}))["autosaved"].as_str().unwrap().to_string());
    }
    let app = App::new(Engine::new());
    let l = ok(&app, "project", json!({"op": "recover"}));
    for (f, k) in files.iter().zip(&kept) {
        let x = l["autosaves"].as_array().unwrap().iter().find(|x| x["path"] == json!(k)).unwrap_or_else(|| panic!("{l}"));
        assert!(x["belongs_to"] == json!(f) && x["name"] == "use3 1", "{x}");
    }
    let o = ok(&app, "project", json!({"op": "recover", "path": kept[1]}));
    assert!(o["belongs_to"] == json!(files[1]) && o["note"].as_str().unwrap().contains("save_as"), "{o}");
    assert!(app.project().path.is_empty() && app.project().sequences.len() == 1);
    // its own file is this project's to write, without another right; the other one's is not
    no(&app, "project", json!({"op": "save_as", "path": files[0], "overwrite": true}), &["another project"]);
    ok(&app, "project", json!({"op": "save_as", "path": files[1], "overwrite": true}));
    assert!(std::fs::read_to_string(&files[1]).unwrap().contains("\"sequences\"") && !std::fs::read_to_string(&files[1]).unwrap().contains("journal"));
    // and opens without a word about it
    assert!(ok(&app, "project", json!({"op": "open", "path": files[1]}))["notes"].is_null());
    // it is in its file now; the other one is still in none
    assert!(!std::path::Path::new(&kept[1]).exists() && std::path::Path::new(&kept[0]).exists());
    std::fs::remove_file(&kept[0]).unwrap();
    drop(app);
    std::fs::remove_dir_all(&d).unwrap();
}
#[allow(dead_code)]
#[path = "../../demux/tests/common/bmff.rs"]
mod bmff;
/// A recording that no project knows is the only one of its kind: nothing replaces it, whoever says so, not even with every right.
#[test]
fn camera_originals_are_never_replaced() {
    use bmff::*;
    let d = dir("original");
    let movie = |keys: &[&[u8]]| file(b"qt  ", &[], &moov(600, 120, &[video(visual(b"apch", 64, 36, &[]), 600, 10, 12, 64, 64, 36)], keys), &[]);
    let camera = movie(&[&qt_keys(&[("com.apple.quicktime.make", "Apple"), ("com.apple.quicktime.model", "iPhone 17 Pro")])]);
    // in the project's own folder, which is no place of the project's media
    let app = saved(&d.join("film.pounce"), "film", 1);
    app.allow("all").unwrap();
    with_titles(&app);
    std::fs::write(d.join("IMG_0001.mov"), &camera).unwrap();
    std::fs::write(d.join("IMG_0001.srt"), "flight data").unwrap();
    std::fs::write(d.join("edit.mov"), movie(&[])).unwrap();
    std::fs::write(d.join("edit.srt"), "subtitles").unwrap();
    let srt = |p: &str| json!({"op": "export_srt", "track": "S1", "path": d.join(p), "overwrite": true});
    no(&app, "subtitle", srt("IMG_0001.srt"), &["original", "Apple iPhone 17 Pro"]);
    ok(&app, "subtitle", srt("edit.srt"));
    let add = |p: &str| json!({"op": "add", "start": false, "path": d.join(p), "overwrite": true, "settings": {"codec": "prores422"}});
    no(&app, "render", add("IMG_0001.mov"), &["original", "Apple iPhone 17 Pro", "keep_both"]);
    ok(&app, "render", add("edit.mov"));
    // the person and the command line as well, and a job that was queued before the recording came to its place
    for who in ["person", "cli"] {
        let e = app.call(&Ctx { actor: who, ..Ctx::none() }, "render", add("IMG_0001.mov")).err().unwrap();
        assert!(format!("{e:#}").contains("original"), "{who}: {e:#}");
    }
    let j = ok(&app, "render", json!({"op": "add", "start": false, "path": d.join("later.wav"), "settings": {"kind": "audio_only", "audio": "pcm24"}}));
    std::fs::write(d.join("later.mov"), &camera).unwrap();
    std::fs::write(d.join("later.wav"), "its sound").unwrap();
    no(&app, "render", json!({"op": "start", "job": j["job"], "overwrite": true}), &["original"]);
    for f in ["IMG_0001.mov", "later.mov"] {
        assert!(std::fs::read(d.join(f)).unwrap() == camera);
    }
    assert_eq!(std::fs::read(d.join("IMG_0001.srt")).unwrap(), b"flight data");
    // a link to it is a name that may be replaced: the recording stays
    std::os::unix::fs::symlink("IMG_0001.mov", d.join("link.srt")).unwrap();
    ok(&app, "subtitle", srt("link.srt"));
    assert!(std::fs::read(d.join("IMG_0001.mov")).unwrap() == camera);
    drop(app);
    std::fs::remove_dir_all(&d).unwrap();
}
/// A place in a list is one of it, for every list; a number is meant, only what a person drops past the end goes to the end.
#[test]
fn places_in_lists() {
    let app = table();
    let p = app.project();
    let c = format!("clip:{}", p.seq(p.active_sequence).unwrap().video[0].clips[0].id);
    for (index, good) in [(-5, false), (-1, false), (3, false), (99, false), (2, true)] {
        let a = json!({"op": "add", "kind": "video", "index": index});
        if good { _ = ok(&app, "track", a) } else { no(&app, "track", a, &["index must be 0 to 2", &format!("not {index}")]) }
    }
    no(&app, "track", json!({"op": "move", "track": "V1", "index": -5}), &["index must be 0 to"]);
    let fx = |i: i64| json!({"op": "add", "target": c, "type": "gaussian_blur", "index": i});
    for i in [-1, 1, 99] {
        no(&app, "fx", fx(i), &["index must be 0 to 0", &format!("not {i}")]);
    }
    let a = ok(&app, "fx", fx(0))["fx"][0].clone();
    let b = ok(&app, "fx", fx(1))["fx"][0].clone();
    for i in [-1, 2] {
        no(&app, "fx", json!({"op": "reorder", "fx": b, "index": i}), &["index must be 0 to 1"]);
    }
    no(&app, "fx", json!({"op": "copy", "fx": a, "target": c, "index": -1}), &["index must be 0 to 2"]);
    ok(&app, "fx", json!({"op": "reorder", "fx": b, "index": 0}));
    // several keep their order from the place of the first
    ok(&app, "fx", json!({"op": "copy", "fxs": [a, b], "target": c, "index": 2}));
    let wav = |n: i64| json!({"op": "add", "start": false, "path": dir(&format!("places-{n}")).join("a.wav"), "settings": {"kind": "audio_only", "audio": "pcm24"}});
    let j = ok(&app, "render", wav(1))["job"].clone();
    ok(&app, "render", wav(2));
    for i in [-1, 2, 99] {
        no(&app, "render", json!({"op": "move", "job": j, "index": i}), &["index must be 0 to 1", &format!("not {i}")]);
    }
    ok(&app, "render", json!({"op": "move", "job": j, "index": 1}));
    // dropped past the end
    let person = |tool: &str, a: Value| app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a).unwrap().json;
    assert_eq!(person("render", json!({"op": "move", "job": j, "index": 7}))["index"], 1);
    person("fx", json!({"op": "reorder", "fx": b, "index": 9}));
    let order = || -> Vec<String> { app.project().seq(p.active_sequence).unwrap().clip(c[5..].parse().unwrap()).unwrap().fx.iter().map(|e| format!("fx:{}", e.id)).collect() };
    assert_eq!(order().last().map(String::as_str), b.as_str(), "the last of {:?}", order());
    for (i, at) in [(99, 4), (-3, 0)] {
        let n = person("fx", json!({"op": "add", "target": c, "type": "glow", "index": i}))["fx"][0].as_str().unwrap().to_string();
        assert_eq!(order().iter().position(|x| *x == n), Some(at), "{:?}", order());
    }
    let n = person("fx", json!({"op": "copy", "fx": a, "target": c, "index": 99}))["fx"][0].as_str().unwrap().to_string();
    assert_eq!(order().last(), Some(&n));
    person("fx", json!({"op": "move", "fx": a, "target": c, "index": 99}));
    assert_eq!(order().last().map(String::as_str), a.as_str());
    // tracks and the windows of a node
    person("track", json!({"op": "add", "kind": "video", "index": 99}));
    let top = |app: &App| app.project().seq(p.active_sequence).unwrap().video.len();
    assert_eq!(top(&app), 4);
    let w: Vec<String> = (0..2).map(|_| ok(&app, "grade_node", json!({"op": "window_add", "clip": c}))["window"].as_str().unwrap().to_string()).collect();
    no(&app, "grade_node", json!({"op": "window_set", "clip": c, "window": w[0], "index": 2}), &["index must be 0 to 1"]);
    no(&app, "grade_node", json!({"op": "window_set", "clip": c, "window": w[0], "index": -1}), &["index must be 0 to 1"]);
    person("grade_node", json!({"op": "window_set", "clip": c, "window": w[0], "index": 99}));
    let g = app.project().seq(p.active_sequence).unwrap().clip(c[5..].parse().unwrap()).unwrap().grade.clone().unwrap();
    assert_eq!(g.nodes[0].windows.iter().map(|x| format!("window:{}", x.id)).collect::<Vec<_>>(), [w[1].clone(), w[0].clone()]);
    no(&app, "history", json!({"op": "jump", "index": -1}), &["index is 0 to"]);
    for n in [1, 2] {
        std::fs::remove_dir_all(dir(&format!("places-{n}"))).unwrap();
    }
}

/// Moving, renaming and removing files of the person needs the right `move`, also where no window can ask; a rehearsal does not, and says so. What a
/// camera recorded and what is Pounce's own no agent moves, whatever right it has.
#[test]
fn files_of_the_person_stay_where_they_are() {
    use bmff::*;
    let d = dir("move");
    let (home, shelf) = (d.join("home"), d.join("shelf"));
    for x in [&home, &shelf] {
        std::fs::create_dir_all(x).unwrap();
    }
    let app = saved(&home.join("open.pounce"), "open", 1);
    let other = home.join("other.pounce");
    drop(saved(&other, "other", 1));
    let tone = home.join("tone.wav");
    pn_audio::offline::write_wav(&tone, 48000, 1, 16, &vec![0.1f32; 4800]).unwrap();
    let m = ok(&app, "media_import", json!({"paths": [tone]}));
    let m = m["imported"][0]["id"].clone();
    let all = |app: &App| -> Vec<(&'static str, Value)> {
        let _ = app;
        vec![
            ("project_manager", json!({"op": "rename", "path": other, "name": "another"})),
            ("project_manager", json!({"op": "move", "path": other, "to": shelf})),
            ("project_manager", json!({"op": "trash", "path": other})),
            ("media_manage", json!({"op": "move", "ids": [m], "to": shelf})),
        ]
    };
    let there = || other.is_file() && tone.is_file() && std::fs::read_dir(&shelf).unwrap().count() == 0 && !home.join(".Removed").exists();
    for (tool, a) in all(&app) {
        // refused, also wrapped and as it may be spelled; nothing is made on the way
        let mut odd = a.clone();
        odd["op"] = json!(a["op"].as_str().unwrap().to_uppercase());
        for (t, x) in [
            (tool, a.clone()),
            (tool, odd),
            ("command_run", json!({"id": tool, "args": a})),
            ("command_run", json!({"id": "command_run", "args": {"id": tool, "args": a}})),
        ] {
            no(&app, t, x, &["nobody", "--allow move", "Nothing was done"]);
            assert!(there(), "{tool} {a}");
        }
        // rehearsed: what it would do, and what it will need
        let mut dry = a.clone();
        dry["dry_run"] = json!(true);
        for (t, x) in [(tool, dry.clone()), ("command_run", json!({"id": tool, "args": dry}))] {
            let o = ok(&app, t, x);
            assert!(o["needs_right"][0]["right"] == "move" && o.to_string().contains("would_"), "{o}");
            assert!(there(), "{tool} {dry}");
        }
        // a wrapper that only rehearses: what is inside of it cannot say otherwise
        let mut wet = a.clone();
        wet["dry_run"] = json!(false);
        let o = ok(&app, "command_run", json!({"id": tool, "args": wet, "dry_run": true}));
        assert!(there() && o.to_string().contains("would_"), "{tool}: {o}");
        // the person at the terminal decides alone: no right is missing
        let o = app.call(&Ctx { actor: "cli", ..Ctx::none() }, tool, dry).unwrap().json;
        assert!(o["needs_right"].is_null(), "{o}");
    }
    // another right is not this one
    app.allow("replace,take_over,eject").unwrap();
    for (tool, a) in all(&app) {
        no(&app, tool, a, &["--allow move"]);
    }
    assert!(there());
    // with the right: done, said, and kept with the project; what was moved comes back
    app.allow("move").unwrap();
    let o = ok(&app, "project_manager", json!({"op": "rename", "path": other, "name": "another"}));
    assert!(o["allowed"][0].as_str().unwrap().contains("--allow move") && o["allowed"][0].as_str().unwrap().contains("renamed to"), "{o}");
    let other2 = home.join("another.pounce");
    let o = ok(&app, "project_manager", json!({"op": "trash", "path": other2}));
    let kept = o["kept"].clone();
    assert!(!other2.exists() && kept.as_str().unwrap().starts_with(home.to_str().unwrap()), "{o}");
    ok(&app, "project_manager", json!({"op": "restore", "path": kept}));
    ok(&app, "project_manager", json!({"op": "move", "path": other2, "to": shelf}));
    assert!(!other2.exists() && shelf.join("another.pounce").is_file());
    ok(&app, "media_manage", json!({"op": "move", "ids": [m], "to": shelf}));
    assert!(!tone.exists() && shelf.join("tone.wav").is_file());
    let n = ok(&app, "history", json!({"op": "list"}))["notices"].to_string();
    assert!(n.contains("tone.wav") && n.contains("another.pounce") && n.contains("agent:t"), "{n}");
    // a recording: refused with every right, for the agent alone, before anything is copied; rehearsed as well
    let camera = file(b"qt  ", &[], &moov(600, 120, &[video(visual(b"apch", 64, 36, &[]), 600, 10, 12, 64, 64, 36)], &[&qt_keys(&[("com.apple.quicktime.make", "Apple"), ("com.apple.quicktime.model", "iPhone 17 Pro")])]), &[]);
    let rec = home.join("IMG_0001.mov");
    std::fs::write(&rec, &camera).unwrap();
    let app = saved(&home.join("third.pounce"), "third", 1);
    app.allow("all").unwrap();
    let c = ok(&app, "media_import", json!({"paths": [rec]}))["imported"][0]["id"].clone();
    for dry in [false, true] {
        no(&app, "media_manage", json!({"op": "move", "ids": [c], "to": d.join("new"), "dry_run": dry}), &["original", "Apple iPhone 17 Pro", "op=copy", "Nothing was done"]);
        assert!(std::fs::read(&rec).unwrap() == camera && !d.join("new").exists());
    }
    // Pounce's own places: kept states of a project are no projects to move
    let own = pn_base::support_dir().join("Projects/x");
    std::fs::create_dir_all(&own).unwrap();
    std::fs::copy(home.join("third.pounce"), own.join("kept.pounce")).unwrap();
    for a in [json!({"op": "trash"}), json!({"op": "rename", "name": "y"}), json!({"op": "move", "to": shelf})] {
        let mut a = a;
        a["path"] = json!(own.join("kept.pounce"));
        no(&app, "project_manager", a, &["Pounce keeps for itself"]);
    }
    assert!(own.join("kept.pounce").is_file());
    // nor the command line: nobody can tell a person's shell from an agent's. The person in the window alone
    for (who, may) in [("cli", false), ("", false), ("person", true)] {
        let r = app.call(&Ctx { actor: who, ..Ctx::none() }, "media_manage", json!({"op": "move", "ids": [c], "to": d.join("new"), "dry_run": true}));
        assert_eq!(r.is_ok(), may, "{who:?}");
    }
    // whoever operates the window in place of the person is not the person
    app.activity.set_driver("agent:t");
    assert!(app.call(&Ctx { actor: "person", ..Ctx::none() }, "media_manage", json!({"op": "move", "ids": [c], "to": d.join("new"), "dry_run": true})).is_err());
    app.activity.set_driver("");
    drop(app);
    std::fs::remove_dir_all(&own).unwrap();
    std::fs::remove_dir_all(&d).unwrap();
}
/// What a macro moves is moved by whoever runs it; a recipe moves nothing.
#[test]
fn macros_and_recipes_lend_no_rights() {
    let d = dir("macro-move");
    let (home, shelf) = (d.join("home"), d.join("shelf"));
    for x in [&home, &shelf] {
        std::fs::create_dir_all(x).unwrap();
    }
    let other = home.join("other.pounce");
    drop(saved(&other, "other", 1));
    let app = saved(&home.join("open.pounce"), "open", 1);
    let old = d.join("far.srt");
    std::fs::write(&old, b"old").unwrap();
    // the library of the tests: what a run that failed left there
    const MACROS: [&str; 7] = ["rt plain", "rt values", "rt result", "rt replace", "rt frame", "rt file", "rt half"];
    for m in MACROS {
        let _ = app.call(&Ctx::none(), "macro", json!({"op": "remove", "name": m}));
    }
    let there = |n: &str| assert!(other.is_file() && std::fs::read_dir(&shelf).unwrap().count() == 0 && std::fs::read(&old).unwrap() == b"old", "{n}");
    let set = |n: &str, steps: Value, params: Value| drop(ok(&app, "macro", json!({"op": "set", "name": n, "steps": steps, "params": params})));
    let mv = json!({"tool": "project_manager", "args": {"op": "move", "path": other, "to": shelf}});
    set("rt plain", json!([mv]), json!([]));
    // the op and the place are values of the macro
    set("rt values", json!([{"tool": "project_manager", "args": {"op": "{how}", "path": "{what}", "to": shelf}}]), json!([{"name": "how", "default": "info"}, {"name": "what", "default": other}]));
    // the path is the result of another step: it is known when it runs
    set("rt result", json!([{"tool": "project_manager", "args": {"op": "info", "path": other}}, {"tool": "project_manager", "args": {"op": "move", "path": "$0.path", "to": shelf}}]), json!([]));
    // a file that exists, far away
    set("rt replace", json!([{"tool": "history", "args": {"op": "log", "path": old, "overwrite": true}}]), json!([]));
    set("rt frame", json!([{"tool": "frame_save", "args": {"op": "frame", "path": d.join("far.png"), "overwrite": true}}]), json!([]));
    std::fs::write(d.join("far.png"), b"old").unwrap();
    // from a file: what is in it is not looked at less
    let file = d.join("from.json");
    ok(&app, "macro", json!({"op": "export", "name": "rt plain", "path": file}));
    ok(&app, "macro", json!({"op": "import", "path": file, "name": "rt file"}));
    let runs = [
        json!({"op": "run", "name": "rt plain"}),
        json!({"op": "run", "name": "rt values", "values": {"how": "move"}}),
        json!({"op": "run", "name": "rt result"}),
        json!({"op": "run", "name": "rt file"}),
    ];
    for a in &runs {
        for (t, x) in [("macro", a.clone()), ("command_run", json!({"id": "macro", "args": a}))] {
            no(&app, t, x, &["--allow move"]);
            there(&a.to_string());
        }
        // a rehearsal: told, and nothing is done
        let o = ok(&app, "macro", { let mut x = a.clone(); x["dry_run"] = json!(true); x });
        assert_eq!(o["done"], json!(false), "{o}");
        there(&a.to_string());
    }
    no(&app, "macro", json!({"op": "run", "name": "rt frame"}), &["--allow replace"]);
    assert_eq!(std::fs::read(d.join("far.png")).unwrap(), b"old");
    // another right is not this one
    app.allow("replace,take_over,eject").unwrap();
    for a in &runs {
        no(&app, "macro", a.clone(), &["--allow move"]);
        there(&a.to_string());
    }
    // a recipe holds nothing of the kind: refused, also when it is there already and with every right
    app.allow("all").unwrap();
    let r = json!({"recipe": 1, "id": "rt-recipe", "version": "1", "name": {"en": "r", "zh": ""}, "about": {"en": "", "zh": ""}, "params": [],
        "steps": [{"id": "m", "about": "m", "tool": "marker", "args": {"op": "add", "at": 0, "name": "rt"}}, {"id": "x", "about": "x", "tool": "project_manager", "args": mv["args"]}]});
    let v = ok(&app, "recipe", json!({"op": "check", "recipe": r}));
    assert!(v["problems"].to_string().contains("outside of the project's history"), "{v}");
    let o = app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, "recipe", json!({"op": "save", "recipe": r}));
    if o.is_ok() {
        no(&app, "recipe", json!({"op": "review", "id": "rt-recipe"}), &["only the person"]);
        let r = app.call(&Ctx { actor: "person", ..Ctx::none() }, "recipe", json!({"op": "review", "id": "rt-recipe"}));
        assert!(r.is_err_and(|e| format!("{e:#}").contains("outside of the project's history")), "and a person finds nothing in it to approve");
        no(&app, "recipe", json!({"op": "run", "id": "rt-recipe"}), &["outside of the project's history"]);
    }
    there("recipe");
    assert!(!app.project().sequences.values().any(|s| s.markers.iter().any(|m| m.name == "rt")), "nothing of it was done");
    // with the right: done, once, and said
    for (i, a) in runs.iter().enumerate() {
        let o = ok(&app, "macro", a.clone());
        let on = shelf.join("other.pounce");
        assert!(!other.exists() && on.is_file(), "{i} {o}");
        let said = o["allowed"].as_array().unwrap();
        assert!(said.len() == 1 && said[0].as_str().unwrap().contains("--allow move") && said[0].as_str().unwrap().contains("other.pounce"), "{i} {o}");
        // what was refused or only looked at is in no notice
        let n = ok(&app, "history", json!({"op": "list"}))["notices"].as_array().unwrap().len();
        assert_eq!(n, 2 * i + 1, "{i}");
        // back, the same way
        let o = ok(&app, "project_manager", json!({"op": "move", "path": on, "to": home}));
        assert!(other.is_file() && o["allowed"][0].as_str().unwrap().contains("moved"), "{o}");
    }
    // a macro that fails at its second step says what the first one did
    set("rt half", json!([mv, {"tool": "project_manager", "args": {"op": "move", "path": home.join("nothing.pounce"), "to": shelf}}]), json!([]));
    no(&app, "macro", json!({"op": "run", "name": "rt half"}), &["step 1"]);
    assert!(shelf.join("other.pounce").is_file());
    let n = ok(&app, "history", json!({"op": "list"}))["notices"].to_string();
    assert_eq!(n.matches("--allow").count(), 9, "{n}");
    for m in MACROS {
        ok(&app, "macro", json!({"op": "remove", "name": m}));
    }
    drop(app);
    std::fs::remove_dir_all(&d).unwrap();
}
/// An agreement to replace is about the file that was there when the job was started, not about its name: what came or changed while the job waited
/// or rendered stays, and what was rendered is kept beside it. Sound and pictures, no encoder.
#[test]
fn a_job_replaces_only_what_was_there_when_it_was_started() {
    let d = dir("agreed");
    let app = saved(&d.join("film.pounce"), "film", 1);
    app.allow("all").unwrap();
    with_titles(&app);
    let at = |n: &str| d.join(n);
    let frame = |n: i64| pn_engine::export::frame_path(&at("shot.png"), n);
    let seq = |name: &str| format!("seq:{}", app.project().sequences.values().find(|q| q.name == name).unwrap().id);
    let add = |p: &Path, kind: &str, on: &str| json!({"op": "add", "start": true, "path": p, "overwrite": true, "timeline": seq(on), "settings": {"kind": kind, "audio": "pcm24", "image_format": "png8"}});
    for n in ["changed.wav", "same.wav"] {
        std::fs::write(at(n), "an earlier render").unwrap();
    }
    for n in 0..10 {
        std::fs::write(frame(n), "an earlier render").unwrap();
    }
    // one that is rendered first, and takes a while (small: its pictures would need 50 GB at 1920 × 1080, more than the disk may have free)
    ok(&app, "timeline", json!({"op": "create", "name": "long", "rate": "25", "size": [640, 360]}));
    ok(&app, "subtitle", json!({"op": "add", "text": "long", "at": 0, "dur": 600}));
    std::fs::create_dir_all(at("first")).unwrap();
    let first = ok(&app, "render", add(&at("first/f.png"), "image_sequence", "long"))["job"].clone();
    let jobs: Vec<Value> = [("changed.wav", "audio_only"), ("same.wav", "audio_only"), ("came.wav", "audio_only"), ("shot.png", "image_sequence")].iter().map(|(n, k)| ok(&app, "render", add(&at(n), k, "T"))["job"].clone()).collect();
    let status = |j: &Value| ok(&app, "job", json!({"op": "get", "job": j}));
    for (n, text) in [("changed.wav", "somebody's, another one now"), ("came.wav", "somebody's")] {
        std::fs::write(at(n), text).unwrap();
    }
    std::fs::write(frame(12), "somebody's").unwrap();
    for j in &jobs {
        assert_eq!(status(j)["state"], "queued", "the first one was too quick, the test says nothing");
    }
    ok(&app, "render", json!({"op": "cancel", "job": first}));
    let t0 = std::time::Instant::now();
    while jobs.iter().any(|j| ["queued", "running"].contains(&status(j)["state"].as_str().unwrap())) {
        assert!(t0.elapsed().as_secs() < 120, "{}", ok(&app, "job", json!({"op": "list"})));
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let read = |n: &str| std::fs::read(at(n)).unwrap_or_default();
    let said = |j: &Value| status(j).to_string();
    for (j, n, theirs, beside) in [(&jobs[0], "changed.wav", "somebody's, another one now", "changed 2.wav"), (&jobs[2], "came.wav", "somebody's", "came 2.wav")] {
        assert_eq!(read(n), theirs.as_bytes());
        assert!(read(beside).starts_with(b"RIFF"), "{}", said(j));
        assert!(said(j).contains(beside) && said(j).contains("came or changed after this job was started and is not replaced"), "{}", said(j));
        assert_eq!(status(j)["state"], "done");
    }
    // what it was agreed about is replaced
    assert!(read("same.wav").starts_with(b"RIFF") && !at("same 2.wav").exists(), "{}", said(&jobs[1]));
    assert!(!said(&jobs[1]).contains("not replaced"), "{}", said(&jobs[1]));
    // a frame that came: the job says so before it has written one
    assert_eq!(status(&jobs[3])["state"], "failed");
    assert!(said(&jobs[3]).contains("came or changed after this job was started") && said(&jobs[3]).contains("000012"), "{}", said(&jobs[3]));
    assert_eq!(std::fs::read(frame(12)).unwrap(), b"somebody's");
    assert!((0..10).all(|n| std::fs::read(frame(n)).unwrap() == b"an earlier render") && !frame(10).exists());
    // started again it is agreed about what is there now
    let j = ok(&app, "render", add(&at("shot.png"), "image_sequence", "T"))["job"].clone();
    let t0 = std::time::Instant::now();
    while status(&j)["state"] != "done" {
        assert!(t0.elapsed().as_secs() < 120, "{}", said(&j));
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!((0..25).all(|n| std::fs::read(frame(n)).unwrap().starts_with(b"\x89PNG")));
    drop(app);
    std::fs::remove_dir_all(&d).unwrap();
}
/// A small picture as a camera writes it: the camera stands in its EXIF data.
fn photo(f: &Path) {
    let img = pn_media::Image { w: 16, h: 16, px: vec![[0.2, 0.4, 0.6, 1.0]; 256], color_space: "srgb".into() };
    pn_media::save_image(f, &img, pn_media::ImageFormat::Jpeg, 0.8).unwrap();
    let jpeg = std::fs::read(f).unwrap();
    let (make, model) = (b"NIKON CORPORATION\0", b"NIKON Z f\0");
    // little endian TIFF: one directory with Make and Model, then their texts
    let at = 8 + 2 + 2 * 12 + 4;
    let entry = |tag: u16, n: usize, at: usize| [&tag.to_le_bytes()[..], &2u16.to_le_bytes(), &(n as u32).to_le_bytes(), &(at as u32).to_le_bytes()].concat();
    let tiff = [&b"II*\0"[..], &8u32.to_le_bytes(), &2u16.to_le_bytes(), &entry(0x10f, make.len(), at), &entry(0x110, model.len(), at + make.len()), &[0; 4], make, model].concat();
    let exif = [&b"Exif\0\0"[..], &tiff].concat();
    let app1 = [&[0xff, 0xe1][..], &((exif.len() + 2) as u16).to_be_bytes(), &exif].concat();
    std::fs::write(f, [&jpeg[..2], &app1, &jpeg[2..]].concat()).unwrap();
    assert!(pn_media::recorded_by(f).is_some_and(|c| c.contains("NIKON Z f")), "the picture of the test names no camera");
}
/// Of an image sequence every frame is looked at, not the first that is there.
#[test]
fn a_camera_picture_among_the_frames_of_a_sequence_is_never_replaced() {
    let d = dir("frames");
    let app = saved(&d.join("film.pounce"), "film", 1);
    app.allow("all").unwrap();
    with_titles(&app);
    let out = d.join("shot.jpg");
    let frame = |n: i64| pn_engine::export::frame_path(&out, n);
    let add = |more: Value| {
        let mut a = json!({"op": "add", "start": false, "path": out, "settings": {"kind": "image_sequence", "image_format": "jpeg"}});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        a
    };
    let job = ok(&app, "render", add(json!({})))["job"].clone();
    let start = json!({"op": "start", "job": job, "overwrite": true});
    // frames of an earlier render, and the picture of a camera among them: first, in the middle, last
    let plain = |n: i64| pn_media::save_image(&frame(n), &pn_media::Image { w: 8, h: 8, px: vec![[0.5; 4]; 64], color_space: "srgb".into() }, pn_media::ImageFormat::Jpeg, 0.8).unwrap();
    for n in 0..25 {
        plain(n);
    }
    for n in [0, 13, 24] {
        photo(&frame(n));
        let was = std::fs::read(frame(n)).unwrap();
        let name = frame(n).file_name().unwrap().to_str().unwrap().to_string();
        no(&app, "render", start.clone(), &["original", "NIKON Z f", &name]);
        no(&app, "render", add(json!({"overwrite": true})), &["original", &name]);
        assert!(std::fs::read(frame(n)).unwrap() == was);
        // the other spelling of the ending is the same place on this volume
        let upper = d.join(name.to_uppercase());
        std::fs::rename(frame(n), &upper).unwrap();
        no(&app, "render", start.clone(), &["original", "NIKON Z f"]);
        std::fs::remove_file(upper).unwrap();
        plain(n);
    }
    // one that the job does not write is none of its business
    for f in [frame(25), d.join("shot.13.jpg"), d.join("other.000013.jpg")] {
        photo(&f);
        assert!(pn_engine::export::original_at(&out, pn_engine::export::Kind::ImageSequence, (0, 25)).is_none(), "{}", f.display());
    }
    assert!(pn_engine::export::original_at(&out, pn_engine::export::Kind::ImageSequence, (0, 26)).is_some());
    drop(app);
    std::fs::remove_dir_all(&d).unwrap();
}
