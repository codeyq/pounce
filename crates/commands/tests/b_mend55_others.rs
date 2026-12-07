//! b-mend55: what stands beside judge 43a's faults 6, 8 and 10 . No network, no window, no device; the worker of this
//! process stands for another Mac, a folder for shared storage; nothing runs on the hardware encoder.
mod common;
use common::*;
use pn_base::*;
use parking_lot::Mutex;
use pn_commands::remote::{Paired, RemoteHost, Waiting};
use pn_commands::{App, Ctx};
use pn_engine::farm;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

const PERSON: Ctx = Ctx { actor: "person", progress: &|_, _| {}, cancelled: &|| false };
fn person(k: &Kit, tool: &str, a: Value) -> Value {
    k.run_as(&PERSON, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}

// ------------------------------------------------------------------ out-remote: what the person allowed is of one job
fn picture(name: &Path, rgb: [f32; 3]) {
    let img = pn_media::Image { w: 64, h: 36, px: vec![[rgb[0], rgb[1], rgb[2], 1.0]; 64 * 36], color_space: "srgb".into() };
    std::fs::write(name, pn_media::encode_image(&img, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
}
/// A second of a generator and a second of a red still of the shared folder, whose footage has a second name in the folder (as libraries of other
/// programs make), sent to the folder. The job's id.
fn sent(name: &str) -> (Kit, std::path::PathBuf, String) {
    let k = empty(name);
    let size = [320, 180];
    person(&k, "project", json!({"op": "new", "name": "P", "rate": "24", "size": size}));
    person(&k, "timeline", json!({"op": "create", "name": "Film", "rate": "24", "size": size}));
    let dir = k.dir.join("storage");
    std::fs::create_dir_all(dir.join("foot")).unwrap();
    std::fs::create_dir_all(dir.join("library")).unwrap();
    picture(&dir.join("foot/still.png"), [1.0, 0.0, 0.0]);
    std::fs::hard_link(dir.join("foot/still.png"), dir.join("library/still.png")).unwrap();
    picture(&k.dir.join("private.png"), [0.0, 1.0, 0.0]);
    person(&k, "place", json!({"source": {"kind": "generator", "generator": "ramp", "duration": 1}, "mode": "append"}));
    let m = person(&k, "media_import", json!({"paths": [dir.join("foot/still.png")]}))["imported"][0]["id"].clone();
    person(&k, "place", json!({"source": {"media": m, "duration": 1}, "mode": "append"}));
    let job = person(&k, "render", json!({"op": "add", "path": k.dir.join("a.mp4"), "settings": {"codec": "av1", "audio": "none"}, "start": false}))["job"].clone();
    let id = person(&k, "deliver", json!({"op": "dispatch", "job": job, "folder": dir}))["id"].as_str().unwrap().to_string();
    (k, dir, id)
}
/// This process renders for the folder as another Mac does, until the job `id` is done or has failed for good (at most `secs`).
fn render_for(k: &Kit, dir: &Path, id: &str, secs: u64) -> farm::Job {
    let w = farm::Worker::start(k.app.engine.exporter.clone(), dir, |_| {}).unwrap();
    let t = Instant::now();
    let j = loop {
        let j = farm::jobs(dir).into_iter().find(|j| j.id == id).expect("the job is in the folder");
        if matches!(j.state, farm::State::Done(_) | farm::State::Failed(_)) || t.elapsed() > Duration::from_secs(secs) {
            break j;
        }
        std::thread::sleep(Duration::from_millis(5))
    };
    drop(w);
    j
}
fn why(j: &farm::Job) -> String {
    match &j.state {
        farm::State::Failed(v) => v.iter().map(|o| o.error.clone()).collect::<Vec<_>>().join("\n"),
        s => format!("{s:?}"),
    }
}
/// Refused for its file of two names, allowed by the person, rendered.
fn allowed_once(k: &Kit, dir: &Path, id: &str) {
    let j = render_for(k, dir, id, 120);
    assert!(why(&j).contains("has more than one name") && why(&j).contains(id), "a file of two names: {}", why(&j));
    person(k, "deliver", json!({"op": "node_add", "allow": [id]}));
    person(k, "deliver", json!({"op": "retry", "id": id, "folder": dir}));
    let j = render_for(k, dir, id, 120);
    assert!(matches!(j.state, farm::State::Done(_)), "allowed by the person: {:?}", j.state);
}
/// The job that the person allowed, made again under its name in its folder (its folder moved away, job.json and project.pounce copied) and reading the
/// very footage that the person allowed: it is another job, and refused with its id.
#[test]
fn what_the_person_allowed_is_not_for_the_job_made_again() {
    let (k, dir, id) = sent("b55-farm-again");
    allowed_once(&k, &dir, &id);
    let jobs = dir.join("Pounce renders").join("jobs");
    std::fs::rename(jobs.join(&id), dir.join("old job")).unwrap();
    std::fs::create_dir(jobs.join(&id)).unwrap();
    for f in ["job.json", "project.pounce"] {
        std::fs::copy(dir.join("old job").join(f), jobs.join(&id).join(f)).unwrap();
    }
    std::fs::remove_file(dir.join("a.mp4")).unwrap();
    let j = render_for(&k, &dir, &id, 120);
    let made = dir.join("a.mp4").exists();
    assert!(!made && why(&j).contains("has more than one name") && why(&j).contains(&id), "the job made again under the allowed name is rendered as allowed (film made: {made}): {}", why(&j));
}
/// The job that the person allowed, copied into another shared folder under the same name, whose footage there is a second name of a file of this Mac:
/// it is another job, and refused with its id.
#[test]
fn what_the_person_allowed_is_not_for_the_same_job_in_another_folder() {
    let (k, dir, id) = sent("b55-farm-elsewhere");
    allowed_once(&k, &dir, &id);
    let other = k.dir.join("other storage");
    let jobs = other.join("Pounce renders").join("jobs").join(&id);
    std::fs::create_dir_all(&jobs).unwrap();
    std::fs::create_dir_all(other.join("foot")).unwrap();
    for f in ["job.json", "project.pounce"] {
        std::fs::copy(dir.join("Pounce renders").join("jobs").join(&id).join(f), jobs.join(f)).unwrap();
    }
    std::fs::hard_link(k.dir.join("private.png"), other.join("foot/still.png")).unwrap();
    let j = render_for(&k, &other, &id, 120);
    let made = other.join("a.mp4").exists();
    assert!(!made && why(&j).contains("has more than one name") && why(&j).contains(&id), "the same name in another folder is rendered as allowed (film made: {made}): {}", why(&j));
}
/// The same job, its footage swapped for a second name of a file of this Mac after the person allowed it and before it was tried again: refused again
/// with its id. And nothing is allowed of a job in a folder that this Mac does not render for.
#[test]
fn what_the_person_allowed_is_not_for_another_file_in_its_place() {
    let (k, dir, id) = sent("b55-farm-swapped");
    let e = format!("{:#}", k.run_as(&PERSON, "deliver", json!({"op": "node_add", "allow": [id]})).unwrap_err());
    assert!(e.contains("no shared folder that this Mac renders for"), "allowed in a folder that this Mac does not render for: {e}");
    let j = render_for(&k, &dir, &id, 120);
    assert!(why(&j).contains("has more than one name") && why(&j).contains(&id), "a file of two names: {}", why(&j));
    person(&k, "deliver", json!({"op": "node_add", "allow": [id]}));
    std::fs::remove_file(dir.join("foot/still.png")).unwrap();
    std::fs::hard_link(k.dir.join("private.png"), dir.join("foot/still.png")).unwrap();
    person(&k, "deliver", json!({"op": "retry", "id": id, "folder": dir}));
    let j = render_for(&k, &dir, &id, 120);
    assert!(!dir.join("a.mp4").exists() && why(&j).contains("has more than one name") && why(&j).contains(&id), "another file of two names in the place of the allowed one: {}", why(&j));
}

// ------------------------------------------------------------------ mcp-remote: a guest reads none of the person's libraries
struct Away(Mutex<Vec<Paired>>);
impl RemoteHost for Away {
    fn place(&self) -> Option<(String, String, String)> {
        None
    }
    fn devices(&self) -> Vec<Paired> {
        self.0.lock().clone()
    }
    fn waiting(&self) -> Vec<Waiting> {
        vec![]
    }
    fn approve(&self, _: &str, _: &[String]) -> Result<String> {
        bail!("no")
    }
    fn refuse(&self, _: &str) -> bool {
        false
    }
    fn forget(&self, _: &str) -> bool {
        false
    }
}
/// What the person keeps for every project, put there by the person under names that say SECRET, by every tool that keeps such a thing and can be
/// given one here (the four of judge 43a, and presets of projects, of renders, of sizes, of ingests, of settings, a template of a project), and a device
/// paired to look that calls every operation of every tool bare and every example: no answer has a name of them.
#[test]
fn a_guest_reads_none_of_the_persons_libraries_whatever_tool_keeps_them() {
    let _home = pn_base::Home::new();
    let dir = scratch("b55-guest");
    let mut p = pn_model::Project { next_id: 1000, name: "Film".into(), ..Default::default() };
    let title = pn_model::Clip { id: 70, kind: pn_model::ClipKind::Title, dur: Time::from_secs(2.0), ..Default::default() };
    let v = Arc::new(pn_model::Track { id: 61, kind: pn_model::TrackKind::Video, clips: vec![Arc::new(title)], ..Default::default() });
    let seq = pn_model::Sequence { name: "Cut".into(), width: 64, height: 36, rate: FrameRate::new(25, 1), video: vec![v], ..Default::default() };
    let id = p.add_sequence(seq);
    p.active_sequence = id;
    let e = pn_engine::Engine::with(pn_model::Document::new(p));
    e.sound.set_silent();
    let app = App::new(e);
    app.engine.playback.set_sequence(id);
    let by = |actor: &str, tool: &str, a: Value| pn_gpu::autorelease(|| app.call(&Ctx { actor, ..Ctx::none() }, tool, a)).map(|o| o.json).map_err(|e| format!("{e:#}"));
    let clip = "clip:70";
    by("person", "project", json!({"op": "save_as", "path": dir.join("Film.pounce")})).unwrap();
    let n = by("person", "grade_node", json!({"op": "add", "clip": clip})).unwrap()["node"].as_u64().unwrap();
    by("person", "param_set", json!({"target": format!("node:70/{n}"), "values": {"contrast": 20}})).unwrap();
    let mut planted = vec![];
    for (tool, a) in [
        ("grade", json!({"op": "save", "clip": clip, "name": "SECRET look"})),
        ("grade_node", json!({"op": "preset_save", "clip": clip, "node": n, "name": "SECRET node", "params": ["contrast"]})),
        ("title", json!({"op": "template_save", "clip": clip, "name": "SECRET template"})),
        ("photo", json!({"op": "export_save", "preset": "SECRET export", "values": {"format": "jpeg"}})),
        ("project_template", json!({"op": "preset_save", "name": "SECRET project preset"})),
        ("project_template", json!({"op": "save", "name": "SECRET project template"})),
        ("sizing", json!({"op": "save", "name": "SECRET sizing", "target": clip})),
        ("media_manage", json!({"op": "ingest_save", "name": "SECRET ingest"})),
        ("prefs", json!({"op": "preset_save", "name": "SECRET settings"})),
    ] {
        match by("person", tool, a.clone()) {
            Ok(_) => planted.push(format!("{tool} {}", a["op"])),
            Err(e) => eprintln!("not planted: {tool} {a}: {e}"),
        }
    }
    if pn_engine::render_presets::save("SECRET render", &pn_model::ParamSet::default(), "", "", true).is_ok() {
        planted.push("render preset".into())
    }
    eprintln!("planted: {planted:?}");
    assert!(planted.len() >= 7, "{planted:?}");
    pn_commands::doors::with_all();
    let pad = Paired { id: "1".into(), name: "remote Pad".into(), scopes: vec!["read".into()], ..Default::default() };
    app.set_remote(Some(Arc::new(Away(Mutex::new(vec![pad])))));
    app.doors.set(&[pn_commands::doors::Door::Hooks, pn_commands::doors::Door::Scripts, pn_commands::doors::Door::Remote, pn_commands::doors::Door::Osc]);
    let mut all: Vec<(String, Value)> = pn_commands::examples::EXAMPLES.iter().map(|(t, a)| (t.to_string(), serde_json::from_str(a).unwrap())).collect();
    for t in pn_commands::tools::all() {
        all.extend(t.ops.iter().map(|o| (t.name.to_string(), json!({"op": o}))));
        if t.ops.is_empty() {
            all.push((t.name.to_string(), json!({})))
        }
    }
    let (mut seen, mut tried) = (vec![], 0);
    for (t, a) in all.into_iter().filter(|(t, a)| pn_commands::examples::walkable(t, a)) {
        // (they wait, play, or look for programs and networks)
        if matches!(t.as_str(), "assistants" | "audio_units" | "job") || ["discover", "follow", "wait", "audition"].contains(&a["op"].as_str().unwrap_or("")) {
            continue;
        }
        tried += 1;
        if let Ok(o) = by("agent:remote Pad", &t, a.clone()) {
            let s = o.to_string();
            if let Some(i) = s.find("SECRET") {
                seen.push(format!("{t} {a}: …{}…", &s[i..(i + 30).min(s.len())]))
            }
        }
    }
    assert!(tried > 300, "{tried}");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(seen.is_empty(), "a device that may look read of the person's libraries ({planted:?}):\n{}", seen.join("\n"));
}

// ------------------------------------------------------------------ b-flake, beside it: lists of the process are of their application
/// Two applications in this process with copies of one project (two windows, an agent's session beside the person's): the same uuid, the same
/// numbers of media and jobs. The copy of `one`'s project that `other` opened.
fn copies(name: &str, mov: Option<std::path::PathBuf>) -> Option<(Kit, Kit, Value)> {
    let mov = mov?;
    let one = empty(&format!("{name}-one"));
    person(&one, "project", json!({"op": "new", "name": "P", "rate": "25", "size": [320, 180]}));
    let m = person(&one, "media_import", json!({"paths": [mov]}))["imported"][0]["id"].clone();
    let f = one.dir.join("p.pounce");
    person(&one, "project", json!({"op": "save_as", "path": f}));
    let other = empty(&format!("{name}-other"));
    person(&other, "project", json!({"op": "open", "path": f}));
    assert_eq!(one.p().uuid, other.p().uuid, "copies of one project");
    Some((one, other, m))
}
fn idle(k: &Kit) {
    let t = Instant::now();
    while k.app.engine.exporter.list().iter().any(|j| j.live()) && t.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(20))
    }
}
/// `media_proxy op=generate` keeps what it renders in a list of the process (`proxies.rs` `PENDING`): the other application's `status` takes the first
/// one's proxy, looks for a job of that number in its own queue, and drops it; the first one never hears what became of its proxy. (No encoder here: the
/// job ends at once; what matters is who is told.)
#[test]
fn a_proxy_is_told_to_the_application_that_asked_for_it() {
    let Some((one, other, m)) = copies("b55-proxy", movie()) else {
        eprintln!("no ffmpeg: not run");
        return;
    };
    let r = person(&one, "media_proxy", json!({"op": "generate", "ids": [m], "height": 180}));
    assert!(r["jobs"][0]["job"].is_string(), "{r}");
    idle(&one);
    let theirs = person(&other, "media_proxy", json!({"op": "status"}));
    let mine = person(&one, "media_proxy", json!({"op": "status"}));
    let told = |o: &Value| o["failed"].as_array().is_some_and(|v| !v.is_empty()) || o["attached_now"].as_array().is_some_and(|v| !v.is_empty());
    assert!(!told(&theirs), "the other application was told of the first one's proxy: {theirs}");
    assert!(told(&mine), "the first application hears nothing of its proxy: {mine}");
}
/// A window tracked in one application is followed in its viewer as it goes (`tools::tracking`, by project and window, `live.rs` `RUNS`): the other
/// application, with a copy of the project, saw the first one's outline as its own window's (and followed it with its playhead).
#[test]
fn a_running_track_is_seen_by_the_application_that_runs_it() {
    let Some((one, other, _)) = copies("b55-track", movie2()) else {
        eprintln!("no ffmpeg: not run");
        return;
    };
    let m = one.p().media.keys().next().copied().unwrap();
    for k in [&one, &other] {
        person(k, "timeline", json!({"op": "from_media", "name": "T", "media": [format!("media:{m}")]}));
    }
    let clip = one.p().active().unwrap().video[0].clips[0].id;
    assert_eq!(clip, other.p().active().unwrap().video[0].clips[0].id, "copies of one timeline");
    let mut window = String::new();
    for k in [&one, &other] {
        window = person(k, "grade_node", json!({"op": "window_add", "clip": format!("clip:{clip}"), "shape": "circle", "values": {"center": [0.5, 0.5], "size": [0.3, 0.3]}}))["window"].as_str().unwrap().to_string();
    }
    let id: Id = window.strip_prefix("window:").unwrap().parse().unwrap();
    let uuid = one.p().uuid.clone();
    let (mine, theirs) = (std::sync::atomic::AtomicUsize::new(0), std::sync::atomic::AtomicUsize::new(0));
    let progress = |_: f64, _: &str| {
        if pn_commands::tools::tracking(&one.app, &uuid, id).is_some() {
            mine.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        if pn_commands::tools::tracking(&other.app, &uuid, id).is_some() {
            theirs.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    };
    let c = Ctx { progress: &progress, actor: "person", ..Ctx::none() };
    let r = one.app.call(&c, "motion_track", json!({"op": "run", "target": window, "at": "0f", "from": "0f", "to": "60f", "direction": "forward"}));
    let (mine, theirs) = (mine.into_inner(), theirs.into_inner());
    eprintln!("track: {:?}, seen by the one {mine} times, by the other {theirs}", r.as_ref().map(|o| o.json["frames"].clone()).map_err(|e| format!("{e:#}")));
    assert!(mine > 0, "the track was never seen by the application that runs it: {:?}", r.map(|o| o.json).map_err(|e| format!("{e:#}")));
    assert_eq!(theirs, 0, "the other application sees the first one's track as its own window's");
}
