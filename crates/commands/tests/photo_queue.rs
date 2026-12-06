//! Photos are rendered as jobs of the one render queue: queued, rendered in turn, waited for, cancelled, held, undone in one step and kept in the file of the
//! project; `photo op=export` is the same job, waited for.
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
fn a_job_of_photos_waits_is_cancelled_held_and_undone() {
    let d = desk("pq-turn");
    let clips = d.album(&[USUAL, Taken { at: 5, scene: 1, ..USUAL }]);
    let ex = &d.f.app.engine.exporter;
    let to = d.dir.join("held");
    // undo of the add is one step
    let before = queue(&d).len();
    let o = d.f.call("render", json!({"op": "add", "photos": "A", "values": {"format": "png"}, "path": to, "start": false}));
    assert_eq!(o["started"], false);
    assert!(queue(&d)[0].photos.as_ref().unwrap().clips.is_empty(), "an album: what it has when the job runs");
    d.f.undo();
    assert_eq!(queue(&d).len(), before, "one step");
    // the Mac rests: a job that is begun waits, and is cancelled while it waits; nothing is written
    assert!(ex.rest(Duration::from_secs(5)));
    let o = d.f.call("render", json!({"op": "add", "photos": [clips[0]], "values": {"format": "png"}, "path": d.dir.join("cancelled")}));
    assert_eq!(d.f.call("job", json!({"op": "get", "job": o["job"]}))["state"], "queued");
    d.f.call("render", json!({"op": "cancel", "job": o["job"]}));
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
