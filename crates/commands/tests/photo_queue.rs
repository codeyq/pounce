//! Photos are rendered as jobs of the one render queue: queued, rendered in turn, waited for, cancelled, held and kept in the file of the project;
//! `photo op=export` is the same job, waited for. Neither is a step: undo takes back the last edit, and the job stays.
mod cutting;
mod photos;
use photos::*;
use serde_json::{Value, json};
use std::time::Duration;

fn wait(d: &Desk, job: &Value) -> Value {
    for _ in 0..12 {
        let s = d.f.call("job", json!({"op": "wait", "job": job, "timeout": 10}));
        if !matches!(s["state"].as_str(), Some("queued" | "running")) {
            return s;
        }
    }
    panic!("{job} did not end within two minutes")
}
fn queue(d: &Desk) -> Vec<pn_model::RenderJob> {
    d.f.app.project().queue.clone()
}
fn clips_of(d: &Desk) -> Vec<String> {
    let p = d.f.app.project();
    p.sequences.values().filter(|s| s.album).flat_map(|s| s.video.iter().flat_map(|t| &t.clips)).map(|c| format!("clip:{}", c.id)).collect()
}
fn files(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with('.')).collect();
    v.sort();
    v
}

#[test]
fn photos_are_a_job_of_the_queue() {
    let d = desk("pq-job");
    let clips = d.album(&[USUAL, Taken { at: 5, scene: 1, ..USUAL }, Taken { at: 9, scene: 2, ..USUAL }]);
    let to = d.dir.join("out");
    // a job of two photos, with a preset of photos and what the call says before it
    let o = d.f.call("render", json!({"op": "add", "photos": [clips[0], clips[2]], "preset": "web", "values": {"format": "png", "metadata": "none"}, "path": to}));
    assert_eq!((o["kind"].as_str(), o["photos"].as_u64(), o["started"].as_bool()), (Some("photos"), Some(2), Some(true)), "{o}");
    let q = queue(&d);
    assert_eq!(q.len(), 1);
    let x = q[0].photos.as_ref().expect("a job of photos");
    assert_eq!((x.format.as_str(), x.within.get("long"), x.metadata.as_str(), q[0].preset.as_str()), ("png", Some(&2048.0), "none", "web"));
    assert_eq!(x.clips.len(), 2);
    let s = wait(&d, &o["job"]);
    assert_eq!(s["state"], "done", "{s}");
    assert_eq!((s["kind"].as_str(), s["photos"].as_u64(), s["folder"].as_str()), (Some("photos"), Some(2), to.to_str()), "{s}");
    assert_eq!(files(&to), ["DSC_0000.png", "DSC_0002.png"]);
    let i = pn_media::load_image(&to.join("DSC_0000.png")).unwrap();
    assert_eq!((i.w, i.h), (600, 400), "never larger than it is");
    // the list says what it is, as of every job
    let l = d.f.call("job", json!({"op": "list"}));
    let row = &l["jobs"][0];
    assert_eq!((row["kind"].as_str(), row["folder"].as_str(), row["files"].as_array().map(Vec::len)), (Some("photos"), to.to_str(), Some(2)), "{l}");
    let log = d.f.call("job", json!({"op": "log", "job": o["job"]}));
    let what: Vec<&str> = log["log"].as_array().unwrap().iter().filter_map(|l| l["what"].as_str()).collect();
    assert!(what.contains(&"queued") && what.contains(&"done"), "{log}");
    // presets of photos are among those of renders
    let p = d.f.call("render", json!({"op": "presets"}));
    assert!(p["presets"].as_array().unwrap().iter().any(|x| x["group"] == "photos" && x["id"] == "web"), "{p}");
    // what cannot be is refused before anything is queued
    let n = queue(&d).len();
    assert!(d.f.no("render", json!({"op": "add", "photos": [clips[1]], "values": {"format": "gif"}, "path": to})).contains("gif"));
    assert!(d.f.no("render", json!({"op": "add", "photos": [clips[1]], "values": {"colour": "srgb"}, "path": to})).contains("colour"));
    assert!(d.f.no("render", json!({"op": "add", "photos": [clips[1]], "preset": "nope", "path": to})).contains("full, web"));
    assert!(d.f.no("render", json!({"op": "add", "photos": [clips[0]], "values": {"format": "png"}, "path": to})).contains("overwrite"), "a file that is there");
    // photos are ids or an album, nothing else
    for v in [json!(true), json!(5), json!({"no": 1}), json!(["clip:9999"]), json!("no such album")] {
        d.f.no("render", json!({"op": "add", "photos": v, "path": to}));
    }
    assert_eq!(queue(&d).len(), n);
}
#[test]
fn a_job_of_photos_waits_is_cancelled_and_held() {
    let d = desk("pq-turn");
    let clips = d.album(&[USUAL, Taken { at: 5, scene: 1, ..USUAL }]);
    let ex = &d.f.app.engine.exporter;
    let to = d.dir.join("held");
    let o = d.f.call("render", json!({"op": "add", "photos": "A", "values": {"format": "png"}, "path": to, "start": false}));
    assert_eq!(o["started"], false);
    assert!(queue(&d)[0].photos.as_ref().unwrap().clips.is_empty(), "an album: what it has when the job runs");
    d.f.call("render", json!({"op": "remove", "job": o["job"]}));
    assert!(queue(&d).is_empty());
    // the Mac rests: a job that the person begins meanwhile waits, and is cancelled while it waits; nothing is written (what a program does, and the
    // person's hand in the window, show that the Mac is awake: b_mend_wake)
    assert!(ex.rest(Duration::from_secs(5)));
    let person = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
    let o = d.f.app.call(&person, "render", json!({"op": "add", "photos": [clips[0]], "values": {"format": "png"}, "path": d.dir.join("cancelled")})).unwrap().json;
    assert_eq!(d.f.app.call(&person, "job", json!({"op": "get", "job": o["job"]})).unwrap().json["state"], "queued");
    d.f.app.call(&person, "render", json!({"op": "cancel", "job": o["job"]})).unwrap();
    ex.wake();
    let s = wait(&d, &o["job"]);
    assert_eq!(s["state"], "cancelled", "{s}");
    assert!(files(&d.dir.join("cancelled")).is_empty());
    // one that is disabled is skipped by Render all; the one beside it is rendered
    let held = d.f.call("render", json!({"op": "add", "photos": [clips[0]], "values": {"format": "png"}, "path": to, "start": false}));
    d.f.call("render", json!({"op": "set", "job": held["job"], "enabled": false}));
    let free = d.f.call("render", json!({"op": "add", "photos": [clips[1]], "values": {"format": "png"}, "path": d.dir.join("free"), "start": false}));
    let all = d.f.call("render", json!({"op": "start"}));
    let started: Vec<&str> = all["started"].as_array().unwrap().iter().filter_map(|x| x["job"].as_str()).collect();
    assert!(started.contains(&free["job"].as_str().unwrap()) && !started.contains(&held["job"].as_str().unwrap()), "{all}");
    assert_eq!(wait(&d, &free["job"])["state"], "done");
    assert_eq!(d.f.call("job", json!({"op": "get", "job": held["job"]}))["state"], "waiting");
    assert!(files(&to).is_empty(), "nothing of the held one");
    // what it writes is changed while it waits, and the project's file keeps it
    d.f.call("render", json!({"op": "set", "job": held["job"], "values": {"within": {"long": 300}, "space": "display-p3"}, "name": "Small ones"}));
    let p = d.f.app.project();
    let text = pn_model::serialize::project_bytes(&p, None).unwrap();
    let back = pn_model::serialize::project_from_str(&text, None).unwrap();
    let j = back.queue.iter().find(|j| format!("job:{}", j.id) == held["job"].as_str().unwrap()).unwrap();
    assert_eq!(Some(j), p.queue.iter().find(|x| x.id == j.id));
    let x = j.photos.as_ref().unwrap();
    assert_eq!((x.within.get("long"), x.space.as_str(), x.format.as_str(), j.name.as_str(), j.held), (Some(&300.0), "display-p3", "png", "Small ones", true));
    assert_eq!(j.params.text("location"), to.to_string_lossy());
    // and it renders as it says when it is enabled
    d.f.call("render", json!({"op": "set", "job": held["job"], "enabled": true}));
    d.f.call("render", json!({"op": "start", "job": held["job"]}));
    assert_eq!(wait(&d, &held["job"])["state"], "done");
    let i = pn_media::load_image(&to.join("DSC_0000.png")).unwrap();
    assert_eq!((i.w, i.h), (300, 200));
}
/// Of an album the new job of the Deliver page may be one of photos, with a preset of photos: what is added, or queued as it is, renders photos.
#[test]
fn the_new_job_of_an_album_is_one_of_photos() {
    let d = desk("pq-draft");
    d.album(&[USUAL, Taken { at: 5, scene: 1, ..USUAL }]);
    let album = d.f.app.project().sequences.values().find(|s| s.album).unwrap().id;
    d.f.call("timeline", json!({"op": "activate", "timeline": format!("timeline:{album}")}));
    let to = d.dir.join("draft");
    d.f.call("render", json!({"op": "set", "job": "job:0", "photos": true, "preset": "small", "values": {"format": "png"}}));
    d.f.call("param_set", json!({"target": "job:0", "values": {"location": to}}));
    let p = d.f.app.project();
    assert_eq!((p.draft.preset.as_str(), p.draft.photos.as_ref().map(|x| x.format.as_str())), ("small", Some("png")));
    // what the window's button adds
    let person = pn_commands::Ctx { progress: &|_, _| {}, cancelled: &|| false, actor: "person" };
    let o = d.f.app.call(&person, "render", json!({"op": "add", "start": false})).unwrap().json;
    assert_eq!((o["kind"].as_str(), o["photos"].as_u64()), (Some("photos"), Some(2)), "{o}");
    // what an agent queues as it is
    let two = d.f.call("render", json!({"op": "duplicate", "job": "job:0"}));
    let q = queue(&d);
    assert_eq!(q.len(), 2);
    assert!(q.iter().all(|j| j.photos.as_ref().is_some_and(|x| x.format == "png" && x.within.get("long") == Some(&1200.0)) && j.sequence == album && j.preset == "small"), "{q:?}");
    d.f.call("render", json!({"op": "start", "job": two["job"]}));
    assert_eq!(wait(&d, &two["job"])["state"], "done");
    assert_eq!(files(&to), ["DSC_0000.png", "DSC_0001.png"]);
    // the new job is of photos or not, nothing else
    for v in [json!("yes"), json!(1), json!([clips_of(&d)[0]])] {
        d.f.no("render", json!({"op": "set", "job": "job:0", "photos": v}));
    }
    // and of a film again
    d.f.call("render", json!({"op": "set", "job": "job:0", "photos": false}));
    assert!(d.f.app.project().draft.photos.is_none());
}
#[test]
fn export_goes_through_the_queue_and_answers_as_before() {
    let d = desk("pq-export");
    d.album(&[USUAL, Taken { at: 5, scene: 1, ..USUAL }]);
    let to = d.dir.join("exported");
    let o = d.f.call("photo", json!({"op": "export", "album": "A", "folder": to, "format": "png", "space": "srgb", "metadata": "none"}));
    let rows = o["photos"].as_array().expect("the photos, as before");
    assert_eq!(rows.len(), 2, "{o}");
    assert!(rows.iter().all(|r| r["path"].as_str().is_some_and(|f| std::path::Path::new(f).is_file()) && r["size"] == json!([600, 400]) && r["clip"].is_string()), "{o}");
    assert_eq!((o["folder"].as_str(), o["format"].as_str()), (to.to_str(), Some("png")));
    // it was a job, and is one in the queue now
    let q = queue(&d);
    assert_eq!(q.len(), 1);
    assert_eq!(o["job"].as_str(), Some(format!("job:{}", q[0].id).as_str()));
    assert!(o["note"].as_str().is_some_and(|n| n.contains("render(op=add, photos")), "{o}");
    assert_eq!(d.f.call("job", json!({"op": "get", "job": o["job"]}))["state"], "done");
    // and says no as before
    assert!(d.f.no("photo", json!({"op": "export", "album": "A", "folder": to, "format": "png"})).contains("overwrite=true"));
}
/// After an export ⌘Z took the job out of the queue, and not the last edit back.
#[test]
fn undo_after_an_export_takes_back_the_edit_and_leaves_the_job() {
    let d = desk("pq-undo");
    let clips = d.album(&[USUAL, Taken { at: 5, scene: 1, ..USUAL }]);
    let doc = &d.f.app.engine.doc;
    let edit = |v: f64| drop(d.f.call("photo", json!({"op": "edit", "ids": [clips[0]], "values": {"exposure": v}, "label": format!("Exposure {v}")})));
    // what the photo is, and the jobs that are there
    let now = || -> (String, Vec<String>) {
        let p = d.f.app.project();
        let looks = p.sequences.values().filter(|s| s.album).map(|s| serde_json::to_string(&**s).unwrap()).collect();
        (looks, p.queue.iter().map(|j| format!("job:{}", j.id)).collect())
    };
    let steps = || doc.history().len();
    let was = now();
    edit(1.0);
    let one = now();
    edit(2.0);
    let (two, n) = (now(), steps());
    assert!(was.0 != one.0 && one.0 != two.0);
    // exported, queued, queued by an agent: three jobs, and no step
    let a = d.f.call("photo", json!({"op": "export", "ids": [clips[0]], "folder": d.dir.join("a"), "format": "png"}));
    let b = d.f.call("render", json!({"op": "add", "photos": [clips[0]], "values": {"format": "png"}, "path": d.dir.join("b")}));
    let agent = pn_commands::Ctx { progress: &|_, _| {}, cancelled: &|| false, actor: "agent:t" };
    let c = d.f.app.call(&agent, "render", json!({"op": "add", "photos": [clips[1]], "values": {"format": "png"}, "path": d.dir.join("c"), "start": false})).unwrap().json;
    let jobs: Vec<String> = [&a, &b, &c].iter().map(|o| o["job"].as_str().unwrap().to_string()).collect();
    assert_eq!((steps(), doc.undo_label().as_deref()), (n, Some("Exposure 2")));
    assert_eq!(wait(&d, &b["job"])["state"], "done");
    // undo is of the edits, and the jobs stay; redo as well
    for (back, looks) in [(true, &one), (true, &was), (false, &one), (false, &two), (true, &one)] {
        d.f.call("history", json!({"op": if back { "undo" } else { "redo" }}));
        assert_eq!(now(), (looks.0.clone(), jobs.clone()));
    }
    assert_eq!(d.f.call("job", json!({"op": "get", "job": a["job"]}))["state"], "done");
    // the jobs are in the file, and those who open it have them
    let f = d.dir.join("album.pounce");
    d.f.call("project", json!({"op": "save_as", "path": f}));
    assert!(!doc.dirty());
    let other = pn_commands::App::new(pn_engine::Engine::new());
    other.engine.doc.open(&f).unwrap();
    assert_eq!(other.project().queue, d.f.app.project().queue);
    // an export after that is something to save
    d.f.call("photo", json!({"op": "export", "ids": [clips[0]], "folder": d.dir.join("d"), "format": "png"}));
    assert!(doc.dirty());
    // a job is removed by a step, and that is undone
    d.f.call("render", json!({"op": "remove", "job": jobs[0]}));
    assert_eq!(queue(&d).len(), 3);
    d.f.undo();
    assert_eq!((queue(&d).len(), now().0), (4, one.0.clone()));
    // a rehearsal queues nothing; among the calls of a batch it is part of the step that they are
    let n = steps();
    d.f.call("render", json!({"op": "add", "photos": [clips[0]], "values": {"format": "png"}, "path": d.dir.join("e"), "start": false, "dry_run": true}));
    assert_eq!((queue(&d).len(), steps()), (4, n));
    d.f.call("batch", json!({"ops": [{"tool": "render", "args": {"op": "add", "photos": [clips[0]], "values": {"format": "png"}, "path": d.dir.join("f"), "start": false}}]}));
    assert_eq!((queue(&d).len(), doc.undo_label().is_some_and(|l| l != "Exposure 1")), (5, true));
    d.f.undo();
    assert_eq!(queue(&d).len(), 4);
}
/// One photo whose file is gone stops no other: they are rendered, and it is named.
#[test]
fn a_missing_photo_stops_no_other() {
    let d = desk("pq-missing");
    let clips = d.album(&[USUAL, Taken { at: 5, scene: 1, ..USUAL }, Taken { at: 9, scene: 2, ..USUAL }]);
    let p = d.f.app.project();
    let of = |c: &str| p.sequences.values().find_map(|s| s.clip(c.trim_start_matches("clip:").parse().unwrap())).and_then(|c| p.media.get(&c.media)).unwrap().clone();
    let gone = of(&clips[1]);
    let bytes = std::fs::read(&gone.path).unwrap();
    std::fs::remove_file(&gone.path).unwrap();
    let to = d.dir.join("out");
    let o = d.f.call("render", json!({"op": "add", "photos": clips, "values": {"format": "png", "metadata": "none", "name": "{name}_{n}"}, "path": to}));
    assert_eq!((o["photos"].as_u64(), &o["missing"][0]["name"]), (Some(2), &json!(gone.name)), "{o}");
    let s = wait(&d, &o["job"]);
    assert_eq!(s["state"], "done", "{s}");
    assert_eq!(files(&to), ["DSC_0000_0001.png", "DSC_0002_0003.png"], "each has the number that it would have");
    assert!(s["warnings"].to_string().contains(&gone.name), "{s}");
    // by its earlier name, and of a whole album
    let e = d.f.call("photo", json!({"op": "export", "album": "A", "folder": d.dir.join("all"), "format": "png"}));
    assert_eq!((e["photos"].as_array().map(Vec::len), &e["missing"][0]["name"]), (Some(2), &json!(gone.name)), "{e}");
    // nothing but that one: it is said, and nothing is queued
    let n = queue(&d).len();
    let e = d.f.no("render", json!({"op": "add", "photos": [clips[1]], "path": to}));
    assert!(e.contains(&gone.name) && e.contains("relink"), "{e}");
    assert_eq!(queue(&d).len(), n);
    // it is there again: the same job writes it too
    std::fs::write(&gone.path, bytes).unwrap();
    d.f.call("render", json!({"op": "start", "job": o["job"]}));
    assert_eq!(wait(&d, &o["job"])["state"], "done");
    assert_eq!(files(&to), ["DSC_0000_0001.png", "DSC_0001_0002.png", "DSC_0002_0003.png"]);
}
/// One photo that is there and cannot be read stops no other either: they are rendered, and it is named. Alone it is refused in the same words as before.
#[test]
fn a_damaged_photo_stops_no_other() {
    let d = desk("pq-damaged");
    let clips = d.album(&[USUAL, Taken { at: 5, scene: 1, ..USUAL }, Taken { at: 9, scene: 2, ..USUAL }]);
    let p = d.f.app.project();
    let of = |c: &str| p.sequences.values().find_map(|s| s.clip(c.trim_start_matches("clip:").parse().unwrap())).and_then(|c| p.media.get(&c.media)).unwrap().clone();
    // (in the middle of them, and as the first one)
    for (k, n) in [(1usize, "a"), (0, "b")] {
        let bad = of(&clips[k]);
        let bytes = std::fs::read(&bad.path).unwrap();
        std::fs::write(&bad.path, vec![7u8; bytes.len()]).unwrap();
        let to = d.dir.join(n);
        let o = d.f.call("render", json!({"op": "add", "photos": clips, "values": {"format": "png", "metadata": "none"}, "path": to}));
        let s = wait(&d, &o["job"]);
        assert_eq!(s["state"], "done", "{s}");
        let want: Vec<String> = (0..3).filter(|i| *i != k).map(|i| format!("DSC_{i:04}.png")).collect();
        assert_eq!(files(&to), want);
        assert!(s["warnings"].to_string().contains(&format!("'{}' cannot be read and was not written", bad.name)), "{s}");
        let e = d.f.call("photo", json!({"op": "export", "album": "A", "folder": d.dir.join(format!("{n}-all")), "format": "png"}));
        assert_eq!((e["photos"].as_array().map(Vec::len), &e["unread"][0]["name"]), (Some(2), &json!(bad.name)), "{e}");
        // nothing but that one
        let o = d.f.call("render", json!({"op": "add", "photos": [clips[k]], "values": {"format": "png"}, "path": d.dir.join(format!("{n}-one"))}));
        let s = wait(&d, &o["job"]);
        assert!(s["state"] == "failed" && s["error"].to_string().contains(&format!("'{}' cannot be read", bad.name)), "{s}");
        // it is whole again
        std::fs::write(&bad.path, bytes).unwrap();
        // (that it could not be read is remembered for a moment)
        let mut s = Value::Null;
        for _ in 0..12 {
            d.f.call("render", json!({"op": "start", "job": o["job"]}));
            s = wait(&d, &o["job"]);
            if s["state"] == "done" {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        assert_eq!(s["state"], "done", "{s}");
    }
}
