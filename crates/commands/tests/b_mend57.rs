//! b-mend57: what stands beside judge 44a's faults 1 to 8 . No network, no window, no device; the worker of this
//! process stands for another Mac, a folder for shared storage; nothing runs on the hardware encoder. Every test has a home of its own (`Home`).
mod common;
use common::*;
use pn_commands::Ctx;
use pn_engine::farm;
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};

const PERSON: Ctx = Ctx { actor: "person", progress: &|_, _| {}, cancelled: &|| false };
fn person(k: &Kit, tool: &str, a: Value) -> Value {
    k.run_as(&PERSON, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
/// A project of the person with a timeline and a grey picture of the pool.
fn grey(name: &str) -> (Kit, Value) {
    let k = empty(name);
    person(&k, "project", json!({"op": "new", "name": "P", "rate": "24", "size": [128, 72]}));
    person(&k, "timeline", json!({"op": "create", "name": "Film", "rate": "24", "size": [128, 72]}));
    let f = k.dir.join("grey.png");
    let img = pn_media::Image { w: 64, h: 36, px: vec![[0.4, 0.4, 0.4, 1.0]; 64 * 36], color_space: "srgb".into() };
    std::fs::write(&f, pn_media::encode_image(&img, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    let m = person(&k, "media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    person(&k, "place", json!({"source": {"media": m, "duration": 1}, "mode": "append"}));
    (k, m)
}
fn first_clip(k: &Kit) -> String {
    format!("clip:{}", k.p().active().unwrap().video[0].clips[0].id)
}
fn agent_in(k: &Kit, timeline: &str) -> bool {
    let o = k.ok("deliver", json!({"op": "credentials", "timeline": timeline}));
    o["film"].as_array().unwrap().iter().any(|d| d["by"] == "t")
}
/// Whether the clip of the timeline of this name is the agent's own doing (its notes, not those of the project that every film has).
fn clip_of_agent(k: &Kit, timeline: &str) -> bool {
    let p = k.p();
    let s = p.sequences.values().find(|s| s.name == timeline).unwrap_or_else(|| panic!("no timeline {timeline}"));
    s.video[0].clips[0].by_ai.contains_key("t")
}
/// The person's own timeline of the same picture, made now; its clip.
fn later(k: &Kit, m: &Value, name: &str) -> String {
    person(k, "timeline", json!({"op": "create", "name": name, "rate": "24", "size": [128, 72]}));
    person(k, "place", json!({"source": {"media": m, "duration": 1}, "mode": "append"}));
    first_clip(k)
}

// ------------------------------------------------------------------ ai-provenance: the library
/// Every kind of thing of the library that reaches a film: an agent keeps it, the person takes it into a timeline of their own, and the film of that
/// timeline names the agent. The same thing kept by the person names nobody (the look). Judge 44a's test is the memory; these are the others.
#[test]
fn what_an_agent_keeps_in_the_library_is_in_what_the_person_makes_of_it() {
    let _home = pn_base::Home::new();
    let (k, m) = grey("b57-library");
    // the person's own look names nobody (before an agent did anything to the project)
    let src = later(&k, &m, "Mine source");
    let sn = person(&k, "grade_node", json!({"op": "add", "clip": src}))["node"].as_u64().unwrap();
    person(&k, "param_set", json!({"target": format!("node:{}/{sn}", &src[5..]), "values": {"exposure": -1}}));
    let mine = person(&k, "grade", json!({"op": "save", "clip": src, "name": "b57 mine"}))["path"].as_str().unwrap().to_string();
    let b = later(&k, &m, "Mine");
    person(&k, "grade", json!({"op": "load", "clip": b, "path": mine}));
    assert!(!agent_in(&k, "Mine") && !clip_of_agent(&k, "Mine"), "the person's own look is said to be an agent's: {}", k.ok("deliver", json!({"op": "credentials", "timeline": "Mine"})));
    k.ok("timeline", json!({"op": "activate", "timeline": "Film"}));
    let a = first_clip(&k);
    let n = k.ok("grade_node", json!({"op": "add", "clip": a}))["node"].as_u64().unwrap();
    k.ok("param_set", json!({"target": format!("node:{}/{n}", &a[5..]), "values": {"exposure": 2, "contrast": 20}}));
    let mut missing = vec![];
    // the agent keeps, while its timeline is open
    let look = k.ok("grade", json!({"op": "save", "clip": a, "name": "b57 look"}))["path"].as_str().unwrap().to_string();
    k.ok("grade_node", json!({"op": "preset_save", "clip": a, "node": n, "name": "b57 node", "params": ["contrast"]}));
    let own = k.ok("library", json!({"op": "save", "type": "fx:gaussian_blur", "values": {"radius": 20}, "name": "b57 blur"}))["key"].as_str().unwrap().to_string();
    let made = person(&k, "library", json!({"op": "save", "type": "fx:vignette", "values": {"amount": 0.7}, "name": "b57 vignette"}))["key"].as_str().unwrap().to_string();
    k.ok("library", json!({"op": "default", "keys": [made]}));
    let cube = k.dir.join("b57 warm.cube");
    std::fs::write(&cube, "LUT_3D_SIZE 2\n0.1 0 0\n1 0.1 0\n0.1 0.9 0\n1 0.9 0\n0 0 0.8\n1 0 0.8\n0 0.9 0.8\n1 1 0.8\n").unwrap();
    let o = k.ok("lut", json!({"op": "import", "paths": [cube]}));
    let lut = o["imported"][0].as_str().or(o["imported"][0]["path"].as_str()).unwrap_or_else(|| panic!("{o}")).to_string();
    let node = format!("node:{}/{n}", &a[5..]);
    k.ok("param_set", json!({"target": node, "values": {"position": [16, -8], "zoom": [0.7, 0.8], "rotation": 20}}));
    k.ok("sizing", json!({"op": "save", "target": node, "name": "b57 sizing"}));
    // the person takes each into a timeline of their own
    let b = later(&k, &m, "Look");
    person(&k, "grade", json!({"op": "load", "clip": b, "path": look}));
    if !clip_of_agent(&k, "Look") {
        missing.push("a look (grade op=load path)")
    }
    let b = later(&k, &m, "Node");
    let bn = person(&k, "grade_node", json!({"op": "add", "clip": b}))["node"].as_u64().unwrap();
    person(&k, "grade_node", json!({"op": "preset_apply", "clip": b, "node": bn, "name": "b57 node"}));
    if !clip_of_agent(&k, "Node") {
        missing.push("a preset of a node")
    }
    let b = later(&k, &m, "Own");
    person(&k, "fx", json!({"op": "add", "target": b, "type": own}));
    if !clip_of_agent(&k, "Own") {
        missing.push("a preset of an effect (fx type=own:)")
    }
    let b = later(&k, &m, "Default");
    person(&k, "fx", json!({"op": "add", "target": b, "type": "vignette"}));
    if !clip_of_agent(&k, "Default") {
        missing.push("the preset that an agent made what an effect starts with")
    }
    let b = later(&k, &m, "Lut");
    person(&k, "lut", json!({"op": "apply", "clips": [b], "lut": lut}));
    if !clip_of_agent(&k, "Lut") {
        missing.push("a LUT of the library")
    }
    let b = later(&k, &m, "Sizing");
    let bn = person(&k, "grade_node", json!({"op": "add", "clip": b}))["node"].as_u64().unwrap();
    person(&k, "sizing", json!({"op": "apply", "target": format!("node:{}/{bn}", &b[5..]), "name": "b57 sizing"}));
    if !clip_of_agent(&k, "Sizing") {
        missing.push("a preset of sizing")
    }
    assert!(missing.is_empty(), "what an agent kept in the library is in no film of what the person made of it: {missing:?}");
}
/// A render preset that an agent kept, which the person's job takes: the credentials of the job name the agent. And the default preset of new
/// projects that an agent made: the project that the person makes is of the agent's colour.
#[test]
fn a_render_preset_or_the_default_of_new_projects_that_an_agent_made_is_in_the_film() {
    let _home = pn_base::Home::new();
    let (k, _) = grey("b57-presets");
    k.ok("render_preset", json!({"op": "save", "name": "b57 render", "values": {"codec": "av1", "audio": "none", "size": [64, 36]}}));
    let j = person(&k, "render", json!({"op": "add", "path": k.dir.join("b57.mp4"), "preset": "user:b57 render", "start": false}))["job"].clone();
    let o = k.ok("deliver", json!({"op": "credentials", "job": j}));
    assert!(o.to_string().contains("\"t\""), "the person's job of the agent's render preset names nobody: {o}");
    k.ok("param_set", json!({"target": "project", "values": {"working": "acescct"}}));
    k.ok("project_template", json!({"op": "preset_save", "name": "b57 project"}));
    k.ok("project_template", json!({"op": "preset_default", "name": "b57 project"}));
    person(&k, "project", json!({"op": "new", "name": "Q", "rate": "24", "size": [128, 72], "discard": true}));
    assert!(k.p().by_ai.contains_key("t"), "the new project of the agent's default preset names nobody: {:?}", k.p().by_ai);
}

// ------------------------------------------------------------------ ai-provenance: defaults of timelines made later
/// Judge 44a, fault 2, "read: the same kind": the scaling that an agent sets for timelines made later is in the film of the person's timeline made
/// then; once the person sets it again, a timeline made after that is not the agent's.
#[test]
fn how_an_agent_sets_timelines_made_later_is_in_their_film() {
    let _home = pn_base::Home::new();
    let (k, m) = grey("b57-defaults");
    k.ok("param_set", json!({"target": "project", "values": {"scaling": "fill"}}));
    assert!(k.p().by_ai.get("t").is_some_and(|w| w.contains("default:scaling")), "the agent's default is not noted: {:?}", k.p().by_ai);
    later(&k, &m, "Later");
    assert!(agent_in(&k, "Later"), "the agent set how the timeline Later scales its pictures");
    assert!(!agent_in(&k, "Film"), "a timeline made before is not of the agent's default");
    person(&k, "param_set", json!({"target": "project", "values": {"scaling": "fit"}}));
    later(&k, &m, "After");
    assert!(!agent_in(&k, "After"), "the person set the scaling of timelines made later themselves: {:?}", k.p().by_ai);
}

// ------------------------------------------------------------------ core-revert-readonly: the person's revert
/// The lead's reading of judge 44a's fault 7: the person's revert is the saved state, hash for hash, and nothing is unsaved.
#[test]
fn what_the_person_reverts_is_the_saved_state() {
    let _home = pn_base::Home::new();
    let (k, _) = grey("b57-revert");
    let f = k.dir.join("film.pounce");
    person(&k, "project", json!({"op": "save_as", "path": f}));
    let state = |k: &Kit| {
        let i = k.app.engine.doc.position().0;
        k.ok("history", json!({"op": "list", "state": true, "limit": 1000}))["entries"][i]["state"].as_str().unwrap().to_string()
    };
    let saved = state(&k);
    let a = first_clip(&k);
    let n = k.ok("grade_node", json!({"op": "add", "clip": a}))["node"].as_u64().unwrap();
    k.ok("param_set", json!({"target": format!("node:{}/{n}", &a[5..]), "values": {"exposure": 1}}));
    let o = person(&k, "project", json!({"op": "revert", "discard": true}));
    assert!(state(&k) == saved && o["state"].as_str() == Some(saved.as_str()) && !k.app.engine.doc.dirty(), "the person's revert is not the saved state: {} for {saved} ({o})", state(&k));
}

// ------------------------------------------------------------------ core-revert-readonly: no secret is kept by what records calls
/// Every argument that carries a secret (the mark of `secrets`), given with a planted value by the person and by an agent, while a macro is recorded
/// and the audit writes: the value is in no file of the home and the project's folder, in no line of the log, and in no answer of an agent that looks
/// (the macro, the log of calls, the history, events, the project). A recorder that is added and keeps what is called fails here, wherever it writes.
#[test]
fn no_secret_is_kept_by_whatever_records_what_is_called() {
    let home = pn_base::Home::new();
    let (k, _) = grey("b57-secrets");
    person(&k, "project", json!({"op": "save_as", "path": k.dir.join("film.pounce")}));
    let planted = "PLANTED-b57-4af1";
    let mut calls = vec![];
    for t in pn_commands::tools::all() {
        let s = t.input_schema();
        for (arg, _) in s["properties"].as_object().into_iter().flatten().filter(|(_, p)| p["writeOnly"] == true) {
            for op in t.ops.iter().copied().chain(t.ops.is_empty().then_some("")) {
                calls.push((t.name, json!({"op": op, arg.as_str(): planted})));
            }
        }
    }
    assert!(calls.len() >= 8, "{}", calls.len());
    let call = |who: &'static str, tool: &str, a: Value| drop(pn_gpu::autorelease(|| k.app.call(&Ctx { actor: who, ..Ctx::none() }, tool, a)));
    // in a batch (which a macro does not take as a step), then each by itself while a macro is recorded
    for (t, a) in &calls {
        for who in ["person", "agent:t"] {
            call(who, "batch", json!({"ops": [{"tool": t, "args": a}]}));
            call(who, "command_run", json!({"id": t, "args": a}));
        }
    }
    k.ok("macro", json!({"op": "record"}));
    for (t, a) in &calls {
        for who in ["person", "agent:t"] {
            call(who, t, a.clone());
        }
    }
    k.ok("timeline", json!({"op": "create", "name": "After", "rate": "24", "size": [64, 36]}));
    let stopped = k.ok("macro", json!({"op": "stop", "name": "b57 seen"})).to_string();
    let mut seen = vec![];
    if stopped.contains(planted) {
        seen.push("macro op=stop".to_string())
    }
    for (tool, a) in [
        ("macro", json!({"op": "get", "name": "b57 seen"})),
        ("history", json!({"op": "log", "format": "full", "limit": 1000})),
        ("history", json!({"op": "list", "limit": 1000})),
        ("events", json!({"op": "list"})),
        ("project_get", json!({})),
        ("recipe", json!({"op": "from_log", "name": "b57 recipe"})),
    ] {
        if let Ok(o) = k.run(tool, a.clone()) {
            if o.to_string().contains(planted) {
                seen.push(format!("{tool} {a}"))
            }
        }
    }
    let mut files = vec![];
    fn walk(d: &Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() { walk(&p, out) } else { out.push(p) }
        }
    }
    walk(home.path(), &mut files);
    walk(&k.dir, &mut files);
    walk(&pn_base::diag::log_dir(), &mut files);
    for f in files {
        if std::fs::read(&f).is_ok_and(|b| b.windows(planted.len()).any(|w| w == planted.as_bytes())) {
            seen.push(f.display().to_string())
        }
    }
    assert!(seen.is_empty(), "a secret was kept by what records calls:\n{}", seen.join("\n"));
}

// ------------------------------------------------------------------ out-remote
fn picture(name: &Path, rgb: [f32; 3]) {
    let img = pn_media::Image { w: 64, h: 36, px: vec![[rgb[0], rgb[1], rgb[2], 1.0]; 64 * 36], color_space: "srgb".into() };
    std::fs::write(name, pn_media::encode_image(&img, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
}
/// As judge 44a's: a second of a red still of the shared folder whose footage has a second name in the folder, sent to it.
fn sent(name: &str) -> (Kit, std::path::PathBuf, String) {
    let k = empty(name);
    person(&k, "project", json!({"op": "new", "name": "P", "rate": "24", "size": [320, 180]}));
    person(&k, "timeline", json!({"op": "create", "name": "Film", "rate": "24", "size": [320, 180]}));
    let dir = k.dir.join("storage");
    std::fs::create_dir_all(dir.join("foot")).unwrap();
    std::fs::create_dir_all(dir.join("library")).unwrap();
    picture(&dir.join("foot/still.png"), [1.0, 0.0, 0.0]);
    std::fs::hard_link(dir.join("foot/still.png"), dir.join("library/still.png")).unwrap();
    let m = person(&k, "media_import", json!({"paths": [dir.join("foot/still.png")]}))["imported"][0]["id"].clone();
    person(&k, "place", json!({"source": {"media": m, "duration": 1}, "mode": "append"}));
    let job = person(&k, "render", json!({"op": "add", "path": k.dir.join("a.mp4"), "settings": {"codec": "av1", "audio": "none"}, "start": false}))["job"].clone();
    let id = person(&k, "deliver", json!({"op": "dispatch", "job": job, "folder": dir}))["id"].as_str().unwrap().to_string();
    (k, dir, id)
}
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
/// Allow lets this Mac read what the refusals of the job named, and says which, in which folder: failures that somebody wrote into the folder in the
/// place of this Mac's, which name another file, let nothing of the job's own be read. And job.json written anew in its place (same inode) is another
/// job.
#[test]
fn allow_lets_this_mac_read_what_was_named_and_no_other() {
    let _home = pn_base::Home::new();
    let (k, dir, id) = sent("b57-farm-named");
    let d = dir.join("Pounce renders/jobs").join(&id);
    let j = render_for(&k, &dir, &id, 120);
    assert!(why(&j).contains("foot/still.png"), "refused for its two names: {}", why(&j));
    // what somebody else writes in the place of this Mac's refusals: failures that name a file that the job does not read
    for n in 0..farm::TRIES {
        let o = json!({"node": "Studio", "error": format!("{}/foot/other.png {}[{id}])", dir.display(), farm::MANY)});
        std::fs::write(d.join(format!("failed-{n}.json")), o.to_string()).unwrap();
    }
    let told = farm::jobs(&dir).into_iter().find(|j| j.id == id).map(|j| farm::told(&j)).unwrap();
    assert!(told["files"].to_string().contains("other.png") && !told["files"].to_string().contains("still.png"), "the job's refusals name their files: {told}");
    let o = person(&k, "deliver", json!({"op": "node_add", "allow": [id]}));
    assert!(o["jobs"][0]["files"].as_array().is_some_and(Vec::is_empty), "nothing named is read by the job: {o}");
    person(&k, "deliver", json!({"op": "retry", "id": id, "folder": dir}));
    let j = render_for(&k, &dir, &id, 120);
    assert!(why(&j).contains("foot/still.png") && why(&j).contains("has more than one name"), "what no refusal named was allowed: {:?}", j.state);
    // named now by this Mac's own refusal: allowed, and the answer says which file, in which folder
    let o = person(&k, "deliver", json!({"op": "node_add", "allow": [id]}));
    let files = o["jobs"][0]["files"].to_string();
    assert!(files.contains("foot/still.png") && o["jobs"][0]["folder"].as_str().is_some_and(|f| f.ends_with("storage")), "{o}");
    // job.json written anew in its place: another job
    let f = d.join("job.json");
    let mut text = std::fs::read_to_string(&f).unwrap();
    text.push(' ');
    std::fs::OpenOptions::new().write(true).truncate(true).open(&f).unwrap().write_all_text(&text);
    person(&k, "deliver", json!({"op": "retry", "id": id, "folder": dir}));
    let j = render_for(&k, &dir, &id, 120);
    assert!(!matches!(j.state, farm::State::Done(_)) && why(&j).contains("has more than one name"), "job.json written anew is rendered as allowed: {:?}", j.state);
}
trait WriteAll {
    fn write_all_text(self, s: &str);
}
impl WriteAll for std::fs::File {
    fn write_all_text(mut self, s: &str) {
        use std::io::Write;
        self.write_all(s.as_bytes()).unwrap()
    }
}
