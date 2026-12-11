//! Snapshots, timeline backups, checks and repairs, projects on disk, templates, presets, locations.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A timeline of titles and media that are not there: needs no files.
fn plain(name: &str, clips: usize) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "Plain", "rate": "25", "size": [320, 180], "discard": true}));
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [320, 180]}));
    for i in 0..clips {
        k.ok("place", json!({"source": {"kind": "title", "preset": "basic", "duration": "25f"}, "mode": "append"}));
        let _ = i;
    }
    k
}
fn text(p: &Project) -> String {
    let mut q = p.clone();
    q.snapshots.clear();
    (q.ui, q.path, q.uuid, q.origins) = (Value::Null, String::new(), String::new(), Default::default());
    pn_model::serialize::project_bytes(&q, None).unwrap()
}
/// Another Pounce has a project open: it keeps its name and its place, and the answer says who has it. Reading and copying it is nobody's loss.
#[test]
fn a_project_that_somebody_has_open_is_not_moved() {
    let k = plain("held", 5);
    k.app.allow("move").unwrap();
    let (lib, other) = (k.dir.join("Lib"), k.dir.join("Other"));
    for d in [&lib, &other] {
        std::fs::create_dir_all(d).unwrap();
    }
    let f = lib.join("Film.pounce");
    k.ok("project", json!({"op": "save_copy", "path": f}));
    // a process of this Mac that lives, as another Pounce would say it
    let mut child = std::process::Command::new("/bin/sleep").arg("600").spawn().unwrap();
    let note = |host: &str, boot: &str, pid: u32, at: u64| json!({"host": host, "boot": boot, "pid": pid, "role": "pounce mcp", "since": at, "at": at}).to_string();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let (host, boot) = (sys::host_name(), sys::boot_id());
    let everything = |d: &std::path::Path| {
        let mut v: Vec<(std::path::PathBuf, Vec<u8>)> = vec![];
        let mut todo = vec![d.to_path_buf()];
        while let Some(d) = todo.pop() {
            for p in std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()) {
                if p.is_dir() { todo.push(p) } else { v.push((p.clone(), std::fs::read(&p).unwrap())) }
            }
        }
        v.sort();
        v
    };
    let refused = |path: &std::path::Path, ops: &[&str], who: &str| {
        let before = everything(&k.dir);
        for op in ops {
            let mut a = json!({"op": op, "path": path});
            match *op {
                "rename" => a["name"] = json!("New"),
                "move" | "copy" => a["to"] = json!(other),
                _ => {}
            }
            let e = k.no("project_manager", a);
            assert!(e.contains(&*path.to_string_lossy()) && e.contains("is open in") && e.contains("nothing was done"), "{op}: {e}");
            assert!(e.contains(who), "{op} says who: {e}");
            assert!(everything(&k.dir) == before, "{op} moved or changed something");
        }
    };
    let lock = lib.join(".Film.pounce.lock");
    std::fs::write(&lock, note(&host, &boot, child.id(), now)).unwrap();
    refused(&f, &["rename", "move", "trash"], &format!("pounce mcp (process {}", child.id()));
    assert!(k.ok("project_manager", json!({"op": "info", "path": f}))["timelines"].is_array());
    k.ok("project_manager", json!({"op": "copy", "path": f, "to": other}));
    k.ok("project_manager", json!({"op": "duplicate", "path": f, "name": "Film 2"}));
    // one of another computer, that says it is still there
    std::fs::write(&lock, note("elsewhere.local", "", 1, now)).unwrap();
    refused(&f, &["rename", "move", "trash"], "on elsewhere");
    // in the trash, opened from there
    std::fs::remove_file(&lock).unwrap();
    let kept = k.ok("project_manager", json!({"op": "trash", "path": f}))["kept"].as_str().unwrap().to_string();
    let kept = std::path::PathBuf::from(kept);
    let there = kept.with_file_name(format!(".{}.lock", kept.file_name().unwrap().to_string_lossy()));
    std::fs::write(&there, note(&host, &boot, child.id(), now)).unwrap();
    refused(&kept, &["restore"], "pounce mcp");
    // it is gone: its lock says nothing any more, and all of it works
    child.kill().unwrap();
    child.wait().unwrap();
    k.ok("project_manager", json!({"op": "restore", "path": kept}));
    assert!(f.is_file() && !kept.exists());
    k.ok("project_manager", json!({"op": "rename", "path": f, "name": "New"}));
    assert!(lib.join("New.pounce").is_file());
}
/// A field that was not there stands in the middle of its object, and behind it where a difference is applied: the state is the same.
#[test]
fn a_state_with_a_new_field_is_not_damaged() {
    let k = plain("snap-field", 5);
    k.ok("snapshot", json!({"op": "add", "name": "before"}));
    let c = k.p().active().unwrap().video[0].clips[1].id;
    k.ok("param_set", json!({"target": format!("clip:{c}"), "values": {"note": "later"}}));
    k.ok("marker", json!({"op": "add", "at": "3f", "name": "m", "note": "n"}));
    k.ok("snapshot", json!({"op": "add", "name": "after"}));
    let with = text(&k.p());
    k.ok("snapshot", json!({"op": "add", "name": "again"}));
    k.ok("snapshot", json!({"op": "restore", "id": "before"}));
    k.ok("snapshot", json!({"op": "restore", "id": "after"}));
    assert!(text(&k.p()) == with);
    assert_eq!(k.ok("project_check", json!({"op": "report"}))["sound"], true);
}
#[test]
fn snapshots_are_differences_and_come_back_exactly() {
    let k = plain("snap", 200);
    let a = text(&k.p());
    k.ok("snapshot", json!({"op": "add", "name": "first", "note": "n"}));
    let size = |k: &Kit| pn_model::serialize::project_bytes(&k.p(), None).unwrap().len();
    let one = size(&k);
    // a small change costs a small difference
    let c = k.p().active().unwrap().video[0].clips[7].id;
    k.ok("param_set", json!({"targets": [format!("title:{c}")], "values": {"text": "changed"}}));
    k.ok("snapshot", json!({"op": "add", "name": "second"}));
    let b = text(&k.p());
    assert!(size(&k) - one < 4000, "{} more for one changed title", size(&k) - one);
    k.ok("edit", json!({"op": "delete", "clips": ["track:V1 and from:100"]}));
    k.ok("snapshot", json!({"op": "add", "name": "third"}));
    let l = k.ok("snapshot", json!({"op": "list"}));
    assert_eq!(l["snapshots"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap()).collect::<Vec<_>>(), ["first", "second", "third"]);
    for (n, want) in [("first", &a), ("second", &b)] {
        k.ok("snapshot", json!({"op": "restore", "id": n}));
        assert!(text(&k.p()) == *want, "{n}");
        assert_eq!(k.p().snapshots.len(), 3, "the snapshots stay");
    }
    // one step, and undone byte for byte
    k.ok("history", json!({"op": "undo"}));
    assert!(text(&k.p()) == a);
    // through the file
    let f = k.dir.join("p.pounce");
    k.ok("project", json!({"op": "save_as", "path": f}));
    k.ok("project", json!({"op": "open", "path": f, "discard": true}));
    k.ok("snapshot", json!({"op": "restore", "id": "second"}));
    assert!(text(&k.p()) == b);
    // compare, branch, rename, remove: what is left is still whole
    let d = k.ok("snapshot", json!({"op": "compare", "id": "first", "with": "second"}));
    assert!(d["diff"].to_string().contains("changed"), "{d}");
    let g = k.dir.join("branch.pounce");
    k.ok("snapshot", json!({"op": "branch", "id": "first", "path": g}));
    let q = pn_model::serialize::load_project(&g).unwrap();
    assert!(q.name == "Plain first" && q.uuid != k.p().uuid && q.sequences.len() == 1);
    assert!(k.no("snapshot", json!({"op": "branch", "id": "first", "path": g})).contains("overwrite=true"));
    k.ok("snapshot", json!({"op": "set", "id": "third", "name": "cut back"}));
    k.ok("snapshot", json!({"op": "remove", "id": "first"}));
    k.ok("snapshot", json!({"op": "restore", "id": "cut back"}));
    k.ok("snapshot", json!({"op": "restore", "id": "second"}));
    assert!(text(&k.p()) == b);
    assert!(k.no("snapshot", json!({"op": "restore", "id": "first"})).contains("no snapshot"));
    assert!(k.no("snapshot", json!({"op": "add", "name": "second"})).contains("already"));
}
#[test]
fn a_timeline_comes_back_beside_the_one_that_is_there() {
    let k = plain("tlb", 5);
    let s = k.p().active_sequence;
    let r = k.ok("timeline_backup", json!({"op": "keep"}));
    assert!(r["kept"].is_string(), "{r}");
    // (what was kept comes along to its place; saving keeps what was not)
    k.ok("project", json!({"op": "save_as", "path": k.dir.join("p.pounce")}));
    // the same again is not kept twice
    assert!(k.ok("timeline_backup", json!({"op": "keep"}))["kept"].is_null());
    let was = k.p().seq(s).unwrap().clone();
    k.ok("edit", json!({"op": "ripple_delete", "clips": ["track:V1 and from:2"]}));
    let now = k.p().seq(s).unwrap().clone();
    let l = k.ok("timeline_backup", json!({"op": "list"}));
    assert_eq!(l["backups"].as_array().unwrap().len(), 1, "{l}");
    let r = k.ok("timeline_backup", json!({"op": "restore", "path": l["backups"][0]["path"]}));
    let p = k.p();
    assert_eq!(p.seq(s).unwrap(), &now, "the one that is there is as it was");
    let id: Id = r["timeline"].as_str().unwrap().trim_start_matches("timeline:").parse().unwrap();
    let n = p.seq(id).unwrap();
    let brief = |s: &Sequence| s.tracks().map(|t| t.clips.iter().map(|c| (c.start, c.dur, c.name.clone(), c.gen_params.clone())).collect::<Vec<_>>()).collect::<Vec<_>>();
    assert_eq!(brief(n), brief(&was));
    assert_eq!(pn_model::validate::validate(&p), Vec::<String>::new());
    k.ok("history", json!({"op": "undo"}));
    assert!(k.p().seq(id).is_none());
    assert!(k.no("timeline_backup", json!({"op": "restore", "path": k.dir.join("p.pounce")})).contains("no backup"));
    // kept by itself when a timeline changes; not more often than every ten minutes
    let before = k.p();
    k.ok("edit", json!({"op": "delete", "clips": ["track:V1"]}));
    pn_commands::tools::keep_changed(&before, &k.p());
    assert_eq!(k.ok("timeline_backup", json!({"op": "list"}))["backups"].as_array().unwrap().len(), 1);
    // one that was never kept is
    let before = k.p();
    let t = k.ok("timeline", json!({"op": "create", "name": "Second", "rate": "25", "size": [64, 64]}))["timeline"].clone();
    pn_commands::tools::keep_changed(&before, &k.p());
    assert_eq!(k.ok("timeline_backup", json!({"op": "list", "timeline": t}))["backups"].as_array().unwrap().len(), 1);
}
/// Every fault that is put in is reported, with the call that helps; what needs no choice is repaired in one step.
#[test]
fn faults_are_reported_and_repaired() {
    let k = plain("check", 3);
    assert_eq!(k.ok("project_check", json!({"op": "report"}))["sound"], true);
    let s = k.p().active_sequence;
    k.ok("snapshot", json!({"op": "add", "name": "a"}));
    k.app
        .engine
        .doc
        .edit("faults", "", |p| {
            let r = FrameRate::new(25, 1);
            let v = VideoStream { rate: r, frames: 100, duration: r.from_frame(100), width: 64, height: 64, ..Default::default() };
            let m = p.add_media(MediaItem { name: "gone".into(), path: "/no/such/file.mov".into(), proxy_path: "/no/proxy.mov".into(), limit: Some([Time::ZERO, Time::SECOND * 100]), info: MediaInfo { video: vec![v], duration: r.from_frame(100), ..Default::default() }, ..Default::default() });
            let mut c = Clip { id: p.new_id(), media: m, start: r.from_frame(100), dur: r.from_frame(150), name: "long".into(), ..Default::default() };
            c.fx.push(Effect::new(p.new_id(), "effect_of_tomorrow"));
            let mut n = Node { id: p.new_id(), ..Default::default() };
            n.lut = "/no/lut.cube".into();
            c.grade = Some(Arc::new(Grade { output: n.id, nodes: vec![n], ..Default::default() }));
            let q = p.seq_mut(s)?;
            let mut t = Track::clone(&q.video[0]);
            Arc::make_mut(&mut t.clips[0]).gen_params.set_text("font", "No Such Font");
            t.clips.push(Arc::new(c));
            q.video[0] = Arc::new(t);
            q.comments.push(Comment { uid: "late".into(), t: Time::SECOND * 99, text: "x".into(), ..Default::default() });
            let id = p.new_id();
            p.stills.push(Still { id, name: "s".into(), image_path: "/no/still.tif".into(), ..Default::default() });
            p.snapshots[0].hash = "0".into();
            Ok(())
        })
        .unwrap();
    let r = k.ok("project_check", json!({"op": "report"}));
    let kinds: Vec<&str> = r["problems"].as_array().unwrap().iter().map(|p| p["kind"].as_str().unwrap()).collect();
    for want in ["media", "proxy", "beyond_media", "lut", "picture", "font", "snapshot", "effect", "comment"] {
        assert!(kinds.contains(&want), "{want} is missing in {kinds:?}");
    }
    assert!(r["problems"].as_array().unwrap().iter().all(|p| !p["help"].as_str().unwrap().is_empty()));
    let before = k.p();
    let r = k.ok("project_check", json!({"op": "repair"}));
    assert_eq!(r["repaired"].as_array().unwrap().len(), 4, "{r}");
    let left: Vec<&str> = r["left"].as_array().unwrap().iter().map(|p| p["kind"].as_str().unwrap()).collect();
    for gone in ["proxy", "snapshot", "comment"] {
        assert!(!left.contains(&gone), "{left:?}");
    }
    assert!(left.contains(&"media") && left.contains(&"lut"));
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(*k.p(), *before);
    // a file that is not open: its damage is told, it is not touched
    let mut v: Value = serde_json::from_str(&pn_model::serialize::project_bytes(&before, None).unwrap()).unwrap();
    let t = &mut v["sequences"][s.to_string()]["video"][0]["clips"];
    t[1]["start"] = t[0]["start"].clone();
    t[2]["media"] = json!(99999);
    let f = k.dir.join("bad.pounce");
    std::fs::write(&f, v.to_string()).unwrap();
    let r = k.ok("project_check", json!({"op": "report", "path": f}));
    let said: Vec<String> = r["problems"].as_array().unwrap().iter().filter(|p| p["kind"] == "structure").map(|p| p["what"].as_str().unwrap().into()).collect();
    assert!(said.iter().any(|w| w.contains("Recovered")), "{r}");
    assert!(r["opens"] == true && r["sound"] == false, "{r}");
    assert_eq!(std::fs::read_to_string(&f).unwrap(), v.to_string());
    assert!(k.no("project_check", json!({"op": "repair", "path": f})).contains("does not take path (it is for op=report)"));
    assert!(k.no("project_check", json!({"op": "report", "path": k.dir.join("none.pounce")})).contains("cannot read"));
    // one that could only be guessed: it would not open, and the reason is told
    v["sequences"][s.to_string()]["rate"] = json!("777/1");
    std::fs::write(&f, v.to_string()).unwrap();
    let r = k.ok("project_check", json!({"op": "report", "path": f}));
    assert!(r["opens"] == false && r["problems"][0]["what"].as_str().unwrap().contains("its frame rate is 777/1"), "{r}");
}
#[test]
fn projects_on_disk() {
    let k = plain("manager", 2);
    k.app.allow("move").unwrap();
    let (lib, other) = (k.dir.join("Library"), k.dir.join("Other"));
    std::fs::create_dir_all(lib.join("2026")).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    let (ln, on) = (format!("L{}", std::process::id()), format!("O{}", std::process::id()));
    k.ok("project", json!({"op": "save_copy", "path": lib.join("Beta.pounce")}));
    k.ok("project", json!({"op": "save_copy", "path": lib.join("2026/Alpha 10.pounce")}));
    k.ok("place", json!({"source": {"kind": "title", "preset": "basic", "duration": "25f"}, "mode": "append"}));
    k.ok("timeline", json!({"op": "create", "name": "Second"}));
    k.ok("project", json!({"op": "save_copy", "path": lib.join("Alpha 9.pounce")}));
    std::fs::write(lib.join("broken.pounce"), "{\"format\": \"pounce\", ").unwrap();
    std::fs::write(lib.join("notes.txt"), "x").unwrap();
    k.ok("project_manager", json!({"op": "library_add", "path": lib, "name": ln}));
    k.ok("project_manager", json!({"op": "library_add", "path": other, "name": on}));
    assert!(k.no("project_manager", json!({"op": "library_add", "path": lib, "name": "x"})).contains("already"));
    let list = |a: Value| {
        let mut q = json!({"op": "list", "library": ln});
        for (k, v) in a.as_object().unwrap() {
            q[k] = v.clone();
        }
        k.ok("project_manager", q)
    };
    let files = |v: &Value| v["projects"].as_array().unwrap().iter().map(|p| Path::new(p["path"].as_str().unwrap()).file_stem().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>();
    // what the folder holds, and nothing else
    let l = list(json!({}));
    assert_eq!(l["count"], 4, "{l}");
    let mut f = files(&l);
    f.sort();
    assert_eq!(f, ["Alpha 10", "Alpha 9", "Beta", "broken"]);
    assert!(l["projects"].as_array().unwrap().iter().any(|p| p["problem"].is_string()));
    assert_eq!(files(&list(json!({"text": "beta"}))), ["Beta"]);
    assert_eq!(files(&list(json!({"sort": "timelines"})))[0], "Alpha 9");
    let b = files(&list(json!({"sort": "size"})));
    assert!(b[0] == "Alpha 9" && b[3] == "broken", "{b:?}");
    // rename, duplicate, move, copy
    let p = lib.join("Beta.pounce");
    k.ok("project_manager", json!({"op": "rename", "path": p, "name": "Gamma"}));
    assert!(lib.join("Gamma.pounce").is_file() && !p.exists());
    assert!(k.no("project_manager", json!({"op": "rename", "path": lib.join("Gamma.pounce"), "name": "Alpha 9"})).contains("already"));
    let r = k.ok("project_manager", json!({"op": "duplicate", "path": lib.join("Gamma.pounce")}));
    let d = pn_model::serialize::load_project(Path::new(r["duplicate"].as_str().unwrap())).unwrap();
    let g = pn_model::serialize::load_project(&lib.join("Gamma.pounce")).unwrap();
    assert!(d.uuid != g.uuid && d.sequences == g.sequences);
    k.ok("project_manager", json!({"op": "move", "path": lib.join("Gamma.pounce"), "to": on}));
    let moved = pn_model::serialize::load_project(&other.join("Gamma.pounce")).unwrap();
    assert!(moved.sequences == g.sequences && moved.uuid == g.uuid && !lib.join("Gamma.pounce").exists());
    k.ok("project_manager", json!({"op": "copy", "path": other.join("Gamma.pounce"), "to": ln}));
    assert!(lib.join("Gamma.pounce").is_file() && other.join("Gamma.pounce").is_file());
    assert!(k.no("project_manager", json!({"op": "move", "path": lib.join("Gamma.pounce"), "to": on})).contains("Gamma"), "never over another one");
    assert!(lib.join("Gamma.pounce").is_file());
    k.ok("project_manager", json!({"op": "folder", "to": ln, "name": "New"}));
    assert!(lib.join("New").is_dir());
    // the open project is left alone
    k.ok("project", json!({"op": "save_as", "path": lib.join("Open.pounce")}));
    for (op, key, v) in [("trash", "path", json!(lib.join("Open.pounce"))), ("rename", "name", json!("x")), ("move", "to", json!(on))] {
        let mut a = json!({"op": op, "path": lib.join("Open.pounce")});
        a[key] = v;
        assert!(k.no("project_manager", a).contains("is open"), "{op}");
    }
    // the trash, and out of it
    let n = list(json!({}))["count"].as_u64().unwrap();
    let r = k.ok("project_manager", json!({"op": "trash", "path": lib.join("2026/Alpha 10.pounce")}));
    assert_eq!(list(json!({}))["count"].as_u64().unwrap(), n - 1);
    assert_eq!(files(&list(json!({"removed": true}))), ["Alpha 10"]);
    k.ok("project_manager", json!({"op": "restore", "path": r["kept"]}));
    assert!(lib.join("2026/Alpha 10.pounce").is_file());
    // check says which one is damaged and where
    let c = k.ok("project_manager", json!({"op": "library_check", "library": ln}));
    assert_eq!((c["sound"].as_u64(), c["damaged"].as_array().unwrap().len()), (Some(n - 1), 1), "{c}");
    assert!(c["damaged"][0]["problems"][0].as_str().unwrap().contains("line 1"), "{c}");
    // backup and back, with checksums
    let bk = k.dir.join("Backup");
    let r = k.ok("project_manager", json!({"op": "library_backup", "library": ln, "to": bk}));
    assert_eq!(r["projects"].as_u64(), Some(n), "{r}");
    k.ok("project_manager", json!({"op": "library_restore", "path": bk, "to": k.dir.join("Back")}));
    assert_eq!(std::fs::read(lib.join("2026/Alpha 10.pounce")).unwrap(), std::fs::read(k.dir.join("Back/2026/Alpha 10.pounce")).unwrap());
    let bad = bk.join("Gamma.pounce");
    let mut x = std::fs::read(&bad).unwrap();
    x[100] ^= 1;
    std::fs::write(&bad, x).unwrap();
    assert!(k.no("project_manager", json!({"op": "library_restore", "path": bk, "to": k.dir.join("Back2")})).contains("damaged"));
    assert!(!k.dir.join("Back2").exists());
    assert!(k.no("project_manager", json!({"op": "library_backup", "library": ln, "to": lib.join("inside")})).contains("inside"));
    for l in [&ln, &on] {
        k.ok("project_manager", json!({"op": "library_remove", "name": l}));
    }
    assert!(lib.join("Gamma.pounce").is_file(), "forgetting a library removes nothing");
}
#[test]
fn templates_and_presets() {
    // (what new projects begin with is for this test alone: others begin some at the same time)
    let _home = pn_base::Home::new();
    let k = plain("template", 3);
    let t = format!("T{}", std::process::id());
    k.ok("media_set", json!({"op": "bin_create", "name": "Music"}));
    k.ok("media_set", json!({"op": "bin_create", "name": "Best", "query": "rating:>=4"}));
    k.ok("track", json!({"op": "add", "kind": "audio", "name": "Voice"}));
    let lut = format!("{}/L/n.cube", home_dir().display());
    k.app.engine.doc.edit("rule", "", |p| { p.camera_rules.push(CameraRule { matches: "nlog".into(), pipeline: ColorPipeline { mode: PipelineMode::Lut, lut, ..Default::default() } }); Ok(()) }).unwrap();
    k.ok("variables", json!({"op": "set", "name": "client", "value": "ACME"}));
    k.ok("project_template", json!({"op": "save", "name": t, "note": "n"}));
    assert!(k.no("project_template", json!({"op": "save", "name": t})).contains("already"));
    let l = k.ok("project_template", json!({"op": "list"}));
    assert!(l["templates"].as_array().unwrap().iter().any(|x| x["name"] == json!(t) && x["bins"] == 2), "{l}");
    let was = k.p();
    let r = k.ok("project_template", json!({"op": "new", "template": t, "name": "Next", "discard": true}));
    assert_eq!(r["name"], "Next");
    let p = k.p();
    assert!(p.uuid != was.uuid && !p.uuid.is_empty());
    assert_eq!((&p.bins, &p.camera_rules, &p.vars, &p.color), (&was.bins, &was.camera_rules, &was.vars, &was.color));
    let shape = |p: &Project| p.sequences.values().map(|s| (s.name.clone(), s.rate, s.width, s.tracks().map(|t| (t.kind, t.name.clone(), t.audio.clone())).collect::<Vec<_>>())).collect::<Vec<_>>();
    assert_eq!(shape(&p), shape(&was));
    assert!(p.media.is_empty() && p.sequences.values().all(|s| s.tracks().all(|t| t.clips.is_empty())));
    // a second project from it has another identity; with a path it is saved
    let f = k.dir.join("two.pounce");
    k.ok("project_template", json!({"op": "new", "template": t, "path": f, "discard": true}));
    assert!(k.p().uuid != p.uuid && pn_model::serialize::load_project(&f).unwrap().bins.len() == 2);
    // a template for others does not say who made it
    let e = k.dir.join("t.pounce");
    k.ok("project_template", json!({"op": "export", "template": t, "path": e}));
    let s = std::fs::read_to_string(&e).unwrap();
    assert!(!s.contains(&*home_dir().to_string_lossy()) && s.contains("~/L/n.cube"), "{s}");
    k.ok("project_template", json!({"op": "import", "path": e, "name": format!("{t} b")}));
    k.ok("project_template", json!({"op": "new", "template": format!("{t} b"), "discard": true}));
    assert_eq!(k.p().camera_rules, was.camera_rules);
    // presets
    let n = format!("P{}", std::process::id());
    k.ok("project_settings", json!({"op": "set", "values": {"rate": "50", "size": [1080, 1920]}}));
    k.ok("project_template", json!({"op": "preset_save", "name": n}));
    let saved = k.p();
    k.ok("project_settings", json!({"op": "set", "values": {"rate": "24", "size": [640, 360]}}));
    k.ok("project_template", json!({"op": "preset_apply", "name": n}));
    let p = k.p();
    assert_eq!((p.default_rate, p.default_w, p.default_h, &p.color, &p.camera_rules), (saved.default_rate, 1080, 1920, &saved.color, &saved.camera_rules));
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(k.p().default_w, 640);
    let f = k.dir.join("preset.json");
    k.ok("project_template", json!({"op": "preset_export", "name": n, "path": f}));
    assert!(!std::fs::read_to_string(&f).unwrap().contains(&*home_dir().to_string_lossy()));
    k.ok("project_template", json!({"op": "preset_import", "path": f, "name": format!("{n} b")}));
    let l = k.ok("project_template", json!({"op": "preset_list"}));
    let get = |x: &str| l["presets"].as_array().unwrap().iter().find(|p| p["name"] == json!(x)).unwrap()["settings"].clone();
    assert_eq!(get(&n), get(&format!("{n} b")));
    // the default one is what a new project begins with
    k.ok("project_template", json!({"op": "preset_default", "name": n}));
    k.ok("project", json!({"op": "new", "discard": true}));
    let got = (k.p().default_w, k.p().default_rate);
    k.ok("project_template", json!({"op": "preset_default", "name": ""}));
    assert_eq!(got, (1080, FrameRate::new(50, 1)));
    for x in [n.clone(), format!("{n} b")] {
        k.ok("project_template", json!({"op": "preset_remove", "name": x}));
    }
    for x in [t.clone(), format!("{t} b")] {
        k.ok("project_template", json!({"op": "remove", "template": x}));
    }
    std::fs::write(&f, "{}").unwrap();
    assert!(k.no("project_template", json!({"op": "preset_import", "path": f})).contains("no preset"));
}
/// A volume with another name: the project opens with every path resolved, and `apply` writes it down.
#[test]
fn a_volume_that_is_called_otherwise() {
    let Some(k) = film("volume") else { return };
    let (old, new) = (k.dir.join("src"), k.dir.join("renamed volume"));
    k.ok("project", json!({"op": "save"}));
    std::fs::rename(&old, &new).unwrap();
    // the project lies elsewhere too: nothing relative helps
    let far = scratch("volume-far").join("Film.pounce");
    let t = std::fs::read_to_string(k.dir.join("Film.pounce")).unwrap();
    let mut v: Value = serde_json::from_str(&t).unwrap();
    v.as_object_mut().unwrap().remove("places");
    std::fs::write(&far, v.to_string()).unwrap();
    let r = k.ok("project", json!({"op": "open", "path": far, "discard": true}));
    assert_eq!(r["offline_media"].as_array().unwrap().len(), 2);
    let c = k.ok("media_location", json!({"op": "check"}));
    assert!(c["missing"].as_array().unwrap().len() >= 3 && c["a_rule_finds"].as_array().unwrap().is_empty(), "{c}");
    k.ok("media_location", json!({"op": "map", "from": old, "to": new}));
    let c = k.ok("media_location", json!({"op": "check"}));
    assert!(c["missing"].as_array().unwrap().is_empty() && c["a_rule_finds"].as_array().unwrap().len() >= 3, "{c}");
    let r = k.ok("project", json!({"op": "open", "path": far, "discard": true}));
    assert_eq!(r["offline_media"], json!([]));
    assert!(k.p().media.values().all(|m| Path::new(&m.path).starts_with(&new)));
    k.ok("media_location", json!({"op": "unmap", "from": old}));
    assert!(k.no("media_location", json!({"op": "unmap", "from": old})).contains("no rule"));
    // written down for good
    k.ok("project", json!({"op": "open", "path": far, "discard": true}));
    assert!(k.p().media.values().all(|m| m.offline));
    k.ok("media_location", json!({"op": "map", "from": old, "to": new}));
    let r = k.ok("media_location", json!({"op": "apply"}));
    assert!(r["renamed"].as_u64().unwrap() >= 3 && k.p().media.values().all(|m| !m.offline), "{r}");
    k.ok("media_location", json!({"op": "unmap", "from": old}));
    // folders of the project
    k.ok("media_location", json!({"op": "set", "values": {"media": "Media", "proxies": "/tmp/x"}}));
    let g = k.ok("media_location", json!({"op": "get"}));
    assert_eq!(g["folders"]["media"]["is"], json!(far.parent().unwrap().join("Media")));
    assert!(k.no("media_location", json!({"op": "set", "values": {"media": "../x"}})).contains("leaves"));
    assert!(k.no("media_location", json!({"op": "map", "from": "/", "to": "/x"})).contains("rule"));
}
/// The states that a save replaced go where the project goes, and only its own: the folder of earlier versions is shared by files of one stem.
#[test]
fn states_beside_a_project_go_along() {
    use pn_model::serialize::{saves_of, shared_saves_of};
    let k = empty("states-along");
    k.app.allow("move").unwrap();
    let make = |name: &str, n: usize| {
        let f = k.dir.join(format!("{name}.pounce"));
        k.ok("project", json!({"op": "new", "name": name, "discard": true}));
        k.ok("project", json!({"op": "save_as", "path": f}));
        for i in 0..n {
            k.ok("project_settings", json!({"op": "set", "values": {"notes": format!("{name} {i}")}}));
            k.ok("project", json!({"op": "save"}));
        }
        f
    };
    let a = make("one", 3);
    let other = make("other", 1);
    make("open", 1);
    let uuid = |f: &std::path::Path| serde_json::from_str::<Value>(&std::fs::read_to_string(f).unwrap()).unwrap()["uuid"].as_str().unwrap().to_string();
    let states = |f: &std::path::Path| {
        let mut v: Vec<(String, Vec<u8>)> = std::fs::read_dir(saves_of(f)).into_iter().flatten().flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap())).collect();
        // (whose they are says what the film is now, and the line of the film says what it was: see below)
        v.retain(|s| s.0 != "of" && s.0 != "line");
        v.sort();
        v
    };
    let was = states(&a);
    assert!(was.len() >= 2 && was.iter().all(|s| !s.1.is_empty()), "{:?}", was.iter().map(|s| &s.0).collect::<Vec<_>>());
    // by a version before: one folder for both stems
    let shared = shared_saves_of(&a);
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::copy(&a, shared.join("1.pounce")).unwrap();
    std::fs::copy(&other, shared.join("2.pounce")).unwrap();
    let id = uuid(&a);
    // (the states beside it, by their numbers)
    let own = |f: &std::path::Path| -> usize {
        let o = k.ok("project", json!({"op": "versions", "path": f}));
        o["versions"].as_array().unwrap_or_else(|| panic!("{o}")).iter().filter(|v| v["id"].as_str().is_some_and(|i| i.starts_with("backup:"))).count()
    };
    let own_was = own(&a);
    assert!(own_was >= 2, "{own_was}");
    // the line of the film goes along with it: begun where it was, every state that it held, the place where it lies now, and nothing in it is another file's
    let line = |f: &std::path::Path| std::fs::read_to_string(saves_of(f).join("line")).unwrap_or_default();
    let held = |t: &str| -> Vec<String> { t.lines().filter(|l| l.split(' ').count() == 2 && !l.starts_with("begun") && !l.starts_with("at")).map(str::to_string).collect() };
    let gaps = |t: &str| t.lines().filter(|l| *l == "?").count();
    let first = line(&a);
    // (who saves it first, an agent here, begins its line: there is nothing it would not know)
    assert!(held(&first).len() >= 2 && gaps(&first) == 0, "{first}");
    let along = |to: &std::path::Path, what: &str| {
        let t = line(to);
        assert!(t.starts_with(first.lines().next().unwrap()) && held(&first).iter().all(|s| held(&t).contains(s)), "{what}: {t}\nwas {first}");
        assert!(!t.lines().any(|l| l == "from") && gaps(&t) == gaps(&first), "{what}: {t}");
        let at = t.lines().rev().find(|l| l.starts_with("at ")).unwrap_or_else(|| panic!("{what}: {t}"));
        assert!(at.ends_with(&to.to_string_lossy().into_owned()), "{what}: {at}");
    };
    let check = |from: &std::path::Path, to: &std::path::Path, what: &str| {
        assert!(!from.exists() && !saves_of(from).exists() && states(to) == was, "{what}: {:?}", states(to).iter().map(|s| &s.0).collect::<Vec<_>>());
        assert!(shared.join("1.pounce").is_file() && shared.join("2.pounce").is_file(), "{what}: the shared folder stays");
        let here: Vec<_> = std::fs::read_dir(shared_saves_of(to)).into_iter().flatten().flatten().map(|e| e.path()).collect();
        assert!(here.len() == 1 && uuid(&here[0]) == id, "{what}: {here:?}");
        // and they are its versions: found by the film at its new place and name, which may have been written anew
        assert_eq!(uuid(to), id);
        assert_eq!(own(to), own_was, "{what}");
        along(to, what)
    };
    k.ok("project_manager", json!({"op": "rename", "path": a, "name": "two"}));
    let b = k.dir.join("two.pounce");
    check(&a, &b, "rename");
    let d = k.dir.join("elsewhere");
    std::fs::create_dir_all(&d).unwrap();
    k.ok("project_manager", json!({"op": "move", "path": b, "to": d}));
    let c = d.join("two.pounce");
    check(&b, &c, "move");
    let o = k.ok("project_manager", json!({"op": "trash", "path": c}));
    let kept = PathBuf::from(o["kept"].as_str().unwrap());
    check(&c, &kept, "trash");
    let o = k.ok("project_manager", json!({"op": "restore", "path": kept}));
    let back = PathBuf::from(o["restored"].as_str().unwrap());
    assert!(states(&back) == was && !saves_of(&kept).exists());
    along(&back, "restore");
    // a copy and a duplicate begin lines of their own, when they are saved, and leave this one as it is
    let before = line(&back);
    let copied = k.dir.join("copies");
    std::fs::create_dir_all(&copied).unwrap();
    let o = k.ok("project_manager", json!({"op": "copy", "path": back, "to": copied}));
    let twin = PathBuf::from(o["copied"].as_str().unwrap_or_else(|| panic!("{o}")));
    let o = k.ok("project_manager", json!({"op": "duplicate", "path": back}));
    let double = PathBuf::from(o["duplicate"].as_str().unwrap_or_else(|| panic!("{o}")));
    for f in [&twin, &double] {
        assert!(uuid(f) != id && line(f).is_empty(), "{}", line(f));
        k.ok("project", json!({"op": "open", "path": f, "discard": true}));
        for i in 0..2 {
            k.ok("project_settings", json!({"op": "set", "values": {"notes": format!("{} {i}", f.display())}}));
            k.ok("project", json!({"op": "save"}));
        }
        let t = line(f);
        assert!(held(&t).len() >= 2 && gaps(&t) == 0 && !held(&before).iter().any(|s| held(&t).contains(s)) && !t.contains(&format!("{}\n", back.display())), "{t}");
    }
    assert_eq!(line(&back), before, "the line of the film stays its own");
    k.ok("project", json!({"op": "open", "path": k.dir.join("open.pounce"), "discard": true}));
    // never over the states of another project: what has the name stays, and so do these
    let e = k.dir.join("three.pounce");
    std::fs::create_dir_all(saves_of(&e)).unwrap();
    std::fs::write(saves_of(&e).join("1.pounce"), "somebody's").unwrap();
    k.ok("project_manager", json!({"op": "move", "path": back, "to": k.dir}));
    let two = k.dir.join("two.pounce");
    k.ok("project_manager", json!({"op": "rename", "path": two, "name": "three"}));
    assert_eq!(std::fs::read(saves_of(&e).join("1.pounce")).unwrap(), b"somebody's");
    assert!(!saves_of(&two).exists() && own(&e) == own_was, "they are in a folder of its own");
    // a save goes on there, and another film that takes the old name has its own
    k.ok("project", json!({"op": "open", "path": e, "discard": true}));
    k.ok("project_settings", json!({"op": "set", "values": {"notes": "after it was moved"}}));
    k.ok("project", json!({"op": "save"}));
    let now = own(&e);
    assert!(now > own_was && !saves_of(&two).exists(), "{now} of {own_was}");
    let again = make("two", 2);
    assert!(uuid(&again) != id && own(&again) >= 1 && own(&e) == now && std::fs::read_dir(saves_of(&again)).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|x| x == "pounce")).all(|f| uuid(&f.path()) != id));
    assert_eq!(std::fs::read(saves_of(&e).join("1.pounce")).unwrap(), b"somebody's");
}
/// What a project looks like is seen without opening it: where it was left, else a third into it; at a place that is named; media that are gone said.
#[test]
fn a_project_shows_itself_without_being_opened() {
    let k = empty("project-picture");
    let mut p = Project { uuid: pn_model::new_uuid(), name: "Colours".into(), ..Default::default() };
    (p.color.working, p.color.output, p.color.drt) = ("rec709".into(), "rec709".into(), "none".into());
    let r = FrameRate::new(25, 1);
    let first = edit::new_sequence(&mut p, "Nothing", r, 64, 64, 1, 0).unwrap();
    let s = edit::new_sequence(&mut p, "Tall", r, 90, 160, 1, 0).unwrap();
    p.active_sequence = s;
    p.seq_mut(s).unwrap().start_tc = Time::SECOND * 3600;
    // red, green, blue, 30 frames each
    for c in [[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0f32]] {
        let spec = edit::SourceSpec { kind: ClipKind::Generator, generator: "solid".into(), src_out: Some(r.from_frame(30)), want_audio: false, ..Default::default() };
        let made = edit::place(&mut p, s, &spec, edit::PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
        p.clip_mut(s, made.video[0]).unwrap().gen_params.set(schemas::generator("solid").unwrap(), "color", c, None).unwrap();
    }
    let f = k.dir.join("Colours.pounce");
    pn_model::serialize::save_project(&p, &f).unwrap();
    let open = (k.app.engine.doc.position().0, k.app.project());
    let look = |a: Value| {
        let mut q = json!({"op": "picture", "path": f});
        a.as_object().unwrap().iter().for_each(|(i, v)| q[i] = v.clone());
        let o = pn_gpu::autorelease(|| k.app.call(&pn_commands::Ctx::none(), "project_manager", q)).unwrap();
        let file = k.dir.join("seen.jpg");
        std::fs::write(&file, &o.images[0].bytes).unwrap();
        let i = pn_media::load_image(&file).unwrap();
        let c = i.px[((i.h / 2) * i.w + i.w / 2) as usize];
        (o.json, (i.w, i.h), [0, 1, 2].map(|k| c[k] > 0.5))
    };
    let (red, green, blue) = ([true, false, false], [false, true, false], [false, false, true]);
    let (o, size, c) = look(json!({}));
    assert_eq!((o["timeline"].as_str(), o["at"].as_str(), o["frame"].as_i64(), o["name"].as_str()), (Some("Tall"), Some("01:00:01:05"), Some(30), Some("Colours")));
    assert_eq!((size, c, o.get("lacks")), ((640, 1138), green, None), "a third into it");
    let (o, size, c) = look(json!({"frame": 10, "width": 64}));
    assert_eq!((size, c, o["frame"].as_i64()), ((64, 114), red, Some(10)));
    // where the window left it
    let v = pn_commands::versions::home(&pn_model::serialize::load_project(&f).unwrap()).join("view.json");
    std::fs::create_dir_all(v.parent().unwrap()).unwrap();
    std::fs::write(&v, json!({"playhead": r.from_frame(70)}).to_string()).unwrap();
    assert_eq!(look(json!({})).2, blue);
    // (a place that is not there any more)
    std::fs::write(&v, json!({"playhead": r.from_frame(900)}).to_string()).unwrap();
    assert_eq!(look(json!({})).2, green);
    std::fs::remove_dir_all(v.parent().unwrap()).unwrap();
    assert!(k.no("project_manager", json!({"op": "picture", "path": f, "frame": 90})).contains("frame 90 is not on Tall: it has 90 frames"));
    assert!(k.no("project_manager", json!({"op": "picture", "path": f, "frame": -1})).contains("frame"));
    assert_eq!(look(json!({"frame": 89})).2, blue);
    // the active timeline has nothing: another one that has
    let mut q = p.clone();
    q.active_sequence = first;
    pn_model::serialize::save_project(&q, &f).unwrap();
    assert_eq!(look(json!({})).2, green);
    q.sequences.remove(&s);
    pn_model::serialize::save_project(&q, &f).unwrap();
    assert!(k.no("project_manager", json!({"op": "picture", "path": f})).contains("nothing on a timeline"));
    let now = (k.app.engine.doc.position().0, k.app.project());
    assert!(now.0 == open.0 && *now.1 == *open.1, "the open project is as it was");
    // media that are gone are said
    let Some(m) = movie() else { return };
    k.ok("media_import", json!({"paths": [m]}));
    let id = k.app.project().media.keys().next().copied().unwrap();
    k.ok("place", json!({"source": {"media": format!("media:{id}"), "in": "0", "out": "1s"}, "mode": "append"}));
    let g = k.dir.join("Gone.pounce");
    let mut q = Project::clone(&k.app.project());
    Arc::make_mut(q.media.get_mut(&id).unwrap()).path = k.dir.join("not there.mov").to_string_lossy().into_owned();
    (q.path, q.uuid) = (String::new(), pn_model::new_uuid());
    pn_model::serialize::save_project(&q, &g).unwrap();
    let o = k.ok("project_manager", json!({"op": "picture", "path": g}));
    assert!(o["lacks"].as_str().unwrap().contains("a.mov"), "{o}");
}
