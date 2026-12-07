//! What the person decides is theirs: the hooks that run around a job and what they are given, trying a hook, and what a device of another machine that may
//! only look reads of this Mac. (judged-eb44a8e0e-j.md 6, 11 and 13; the tests of the judge are in judge33_ways.) Nothing of this Mac is opened.
use parking_lot::Mutex;
use pn_base::*;
use pn_commands::doors::Door;
use pn_commands::remote::{Paired, RemoteHost, Waiting};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pn_gpu::shader_host!();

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
struct Kit {
    app: Arc<App>,
    dir: PathBuf,
    _home: Home,
}
fn kit(name: &str) -> Kit {
    let home = Home::new();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("b-mend46-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project { next_id: 1000, name: "Film".into(), ..Default::default() };
    let a = Arc::new(Track { id: 60, kind: TrackKind::Audio, ..Default::default() });
    let clip = Clip { id: 70, kind: ClipKind::Title, dur: Time::from_secs(2.0), ..Default::default() };
    let v = Arc::new(Track { id: 61, kind: TrackKind::Video, clips: vec![Arc::new(clip)], ..Default::default() });
    let id = p.add_sequence(Sequence { name: "Cut".into(), width: 64, height: 36, rate: FrameRate::new(25, 1), audio: vec![a], video: vec![v], ..Default::default() });
    p.active_sequence = id;
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    pn_commands::doors::with_all(); // what this version holds back is tested as if it were there
    let app = App::new(e);
    app.engine.playback.set_sequence(id);
    let pad = Paired { id: "1".into(), name: "remote Pad".into(), scopes: vec!["read".into()], ..Default::default() };
    app.set_remote(Some(Arc::new(Away(Mutex::new(vec![pad])))));
    app.doors.set(&[Door::Hooks, Door::Scripts, Door::Remote, Door::Osc]);
    Kit { app, dir: dir.canonicalize().unwrap(), _home: home }
}
impl Kit {
    fn by(&self, actor: &str, tool: &str, a: Value) -> Result<Value, String> {
        pn_gpu::autorelease(|| self.app.call(&Ctx { actor, ..Ctx::none() }, tool, a)).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn ok(&self, actor: &str, tool: &str, a: Value) -> Value {
        self.by(actor, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e}"))
    }
    /// A script that writes down what it was given: one line of POUNCE_FILE, one of the JSON, for every event.
    fn told(&self, name: &str) -> (PathBuf, PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let (f, out) = (self.dir.join(format!("{name}.sh")), self.dir.join(format!("{name}.told")));
        std::fs::write(&f, format!("#!/bin/sh\n{{ printf '%s\\n' \"$POUNCE_EVENT $POUNCE_FILE\"; /bin/cat; printf '\\n'; }} >> '{}'\n", out.display())).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        (f, out)
    }
    fn rendered(&self, job: &Value) -> Value {
        let id: Id = job.as_str().unwrap()[4..].parse().unwrap();
        let end = Instant::now() + Duration::from_secs(120);
        while self.app.engine.exporter.status(id).is_none_or(|s| s.live()) {
            assert!(Instant::now() < end, "it does not end");
            std::thread::sleep(Duration::from_millis(10))
        }
        assert!(self.app.hooks_settle(Duration::from_secs(60)));
        self.ok("person", "job", json!({"op": "get", "job": job}))
    }
}
/// What a script was told, event by event: (event, POUNCE_FILE, the JSON).
fn read(out: &Path) -> Vec<(String, String, Value)> {
    let t = std::fs::read_to_string(out).unwrap_or_default();
    let lines: Vec<&str> = t.lines().filter(|l| !l.is_empty()).collect();
    lines.chunks(2).map(|c| {
        let (e, f) = c[0].split_once(' ').unwrap_or((c[0], ""));
        (e.to_string(), f.to_string(), serde_json::from_str(c.get(1).copied().unwrap_or("null")).unwrap_or_default())
    }).collect()
}

/// A hook is given the files that the render writes (before) and has written (after): the movie or the sound, or every picture of a sequence, and never the name
/// that the call gave where nothing is written under it.
#[test]
fn a_hook_is_given_what_the_render_writes() {
    let k = kit("given");
    let (f, out) = k.told("tell");
    k.ok("person", "hook", json!({"op": "set", "name": "tell", "kind": "script", "path": f, "on": ["render.before", "render.after"], "all_jobs": true}));
    // the sound of the timeline
    let wav = k.dir.join("mix.wav");
    let j = k.ok("person", "render", json!({"op": "add", "path": wav, "settings": {"kind": "audio_only", "audio": "pcm24"}}))["job"].clone();
    assert_eq!(k.rendered(&j)["state"], "done");
    let told = read(&out);
    assert_eq!(told.len(), 2, "{told:?}");
    for (event, file, v) in &told {
        assert_eq!(Path::new(file), wav, "{event}");
        assert_eq!(v["job"]["path"], json!(wav), "{event}");
        assert_eq!(v["job"]["files"], json!([wav]), "{event}");
    }
    std::fs::remove_file(&out).unwrap();
    // three pictures, named after a file that is never written
    let png = k.dir.join("shot.png");
    let j = k.ok("person", "render", json!({"op": "add", "path": png, "settings": {"kind": "image_sequence", "image_format": "png8", "width": 64, "height": 36}, "from": "0f", "to": "3f"}))["job"].clone();
    assert_eq!(k.rendered(&j)["state"], "done");
    assert!(!png.exists());
    let told = read(&out);
    assert_eq!(told.len(), 2, "{told:?}");
    let first = k.dir.join("shot.000000.png");
    for (event, file, v) in &told {
        assert_eq!(Path::new(file), first, "{event}: the first picture");
        let files: Vec<PathBuf> = v["job"]["files"].as_array().unwrap().iter().map(|x| PathBuf::from(x.as_str().unwrap())).collect();
        assert_eq!(files, (0..3).map(|n| k.dir.join(format!("shot.{n:06}.png"))).collect::<Vec<_>>(), "{event}");
        if event == "render.after" {
            assert!(files.iter().all(|f| f.is_file()), "they were written");
        }
    }
}
/// The hooks that the person names for their job run; those that an agent names for its own do not (but the notification), and the log says why.
#[test]
fn the_person_names_the_hooks_of_a_job() {
    let k = kit("names");
    let (f, out) = k.told("mine");
    k.ok("person", "hook", json!({"op": "set", "name": "mine", "kind": "script", "path": f, "on": ["render.after"]}));
    let sound = json!({"kind": "audio_only", "audio": "pcm24", "hooks": ["mine"]});
    let j = k.ok("person", "render", json!({"op": "add", "path": k.dir.join("theirs.wav"), "settings": sound}))["job"].clone();
    assert_eq!(k.rendered(&j)["state"], "done");
    assert_eq!(read(&out).len(), 1, "the person's own job runs the hook that they named");
    let sound = json!({"kind": "audio_only", "audio": "pcm24", "hooks": ["mine", "notify"]});
    let j = k.ok("agent:robot", "render", json!({"op": "add", "path": k.dir.join("robot.wav"), "settings": sound}))["job"].clone();
    assert_eq!(k.rendered(&j)["state"], "done");
    assert_eq!(read(&out).len(), 1, "a job of an agent ran a hook of the person");
    let log = k.ok("person", "hook", json!({"op": "log"}))["log"].clone();
    let said = log.as_array().unwrap().iter().any(|r| r["hook"] == "mine" && r["ok"] == false && r["error"].as_str().is_some_and(|e| e.contains("only the person names the hooks")));
    assert!(said, "{log}");
    let notified = k.app.hooks.notices();
    assert!(notified.iter().any(|n| n.1 == "robot.wav"), "the notification reaches nothing but this Mac: {notified:?}");
    // a job of the person that an agent has changed since is not what the person named hooks for
    let sound = json!({"kind": "audio_only", "audio": "pcm24", "hooks": ["mine"]});
    let j = k.ok("person", "render", json!({"op": "add", "path": k.dir.join("later.wav"), "settings": sound, "start": false}))["job"].clone();
    let was = k.ok("person", "param_get", json!({"target": j, "all": true}));
    k.ok("agent:robot", "param_set", json!({"target": j, "values": {"sample_rate": "44100"}}));
    assert_ne!(was, k.ok("person", "param_get", json!({"target": j, "all": true})));
    k.ok("person", "render", json!({"op": "start", "job": j}));
    assert_eq!(k.rendered(&j)["state"], "done");
    assert_eq!(read(&out).len(), 1, "an agent has changed the job, and the hook that the person named for it ran");
}
/// Trying a hook is the person's: in the window, and at a terminal with their word. An agent, and a program of the command line without it, are refused.
#[test]
fn only_the_person_tries_a_hook() {
    let k = kit("try");
    let (f, out) = k.told("up");
    k.ok("person", "hook", json!({"op": "set", "name": "up", "kind": "script", "path": f}));
    for who in ["agent:robot", "cli"] {
        let e = k.by(who, "hook", json!({"op": "test", "name": "up"}));
        assert!(e.as_ref().is_err_and(|e| e.contains("only the person at this Mac tries a hook")) && !out.exists(), "{who}: {e:?}");
    }
    let o = k.ok("person", "hook", json!({"op": "test", "name": "up"}));
    assert!(o["ok"] == true && read(&out).len() == 1, "{o}");
    k.app.allow("review").unwrap();
    k.ok("cli", "hook", json!({"op": "test", "name": "up"}));
    assert_eq!(read(&out).len(), 2);
}
/// A device of another machine that was paired to look sees the project, and nothing of this Mac and the person beside it: every operation of every tool with
/// nothing but its name, the documented calls, and the same wrapped in a batch or a command of the menu.
#[test]
fn a_guest_reads_nothing_of_this_mac() {
    let k = kit("guest");
    let other = k.dir.join("Divorce.pounce");
    k.ok("person", "project", json!({"op": "save_as", "path": other}));
    k.ok("person", "project", json!({"op": "save_as", "path": k.dir.join("Film.pounce")}));
    k.ok("person", "marker", json!({"op": "add", "at": 0, "name": "of the project"}));
    k.ok("person", "hook", json!({"op": "set", "name": "tell", "kind": "webhook", "url": "https://hooks.example.com/SECRET"}));
    k.ok("person", "script", json!({"op": "save", "name": "Mine", "lang": "javascript", "code": "'SECRET'"}));
    k.ok("person", "macro", json!({"op": "set", "name": "Mine", "steps": [{"tool": "marker", "args": {"op": "add", "at": 0, "name": "SECRET"}}]}));
    k.ok("person", "device", json!({"op": "osc_map", "control": "/secret", "command": "marker", "args": {"op": "add", "at": 0, "name": "SECRET"}}));
    let recipe = json!({"recipe": 1, "id": "secret", "version": "1", "name": {"en": "SECRET", "zh": ""}, "about": {"en": "", "zh": ""}, "steps": [{"id": "a", "about": "", "tool": "app_info", "args": {}}]});
    k.ok("person", "recipe", json!({"op": "save", "recipe": recipe, "to": "library"}));
    let who = "agent:remote Pad";
    let mut all: Vec<(String, Value)> = pn_commands::examples::EXAMPLES.iter().map(|(t, a)| (t.to_string(), serde_json::from_str(a).unwrap())).collect();
    for t in pn_commands::tools::all() {
        all.extend(t.ops.iter().map(|o| (t.name.to_string(), json!({"op": o}))));
        if t.ops.is_empty() {
            all.push((t.name.to_string(), json!({})))
        }
    }
    for (t, a) in [("hook", json!({"op": "list"})), ("macro", json!({"op": "get", "name": "Mine"})), ("project", json!({"op": "recent"}))] {
        all.push(("batch".into(), json!({"ops": [{"tool": t, "args": a}]})));
        all.push(("command_run".into(), json!({"id": t, "args": a})));
    }
    let mut seen = vec![];
    let mut tried = 0;
    for (t, a) in all.into_iter().filter(|(t, a)| pn_commands::examples::walkable(t, a)) {
        // (they wait, or look for programs and networks)
        if matches!(t.as_str(), "assistants" | "audio_units" | "job") || a["op"] == "discover" || a["op"] == "follow" || a["op"] == "wait" {
            continue;
        }
        tried += 1;
        if let Ok(o) = k.by(who, &t, a.clone()) {
            let o = o.to_string();
            if o.contains("SECRET") || o.contains("Divorce") {
                seen.push(format!("{t} {a}"))
            }
        }
    }
    assert!(tried > 300, "{tried}");
    assert!(seen.is_empty(), "a device that may look at the project read of this Mac:\n{}", seen.join("\n"));
    // what belongs to the project it sees
    let o = k.ok(who, "marker", json!({"op": "list"}));
    assert!(o.to_string().contains("of the project"), "{o}");
    let e = k.by(who, "hook", json!({"op": "list"})).unwrap_err();
    assert!(e.contains("not of the project"), "{e}");
    // and one that may write files is no guest
    k.ok("person", "hook", json!({"op": "list"}));
}
/// "Read" is a list of what looks: a device paired to look is refused by its scope, before anything else is asked, whatever ends work of others, shares or locks the
/// film, keeps sets of loudspeakers or what is cached, or writes a file in a rehearsal. (judged-eb44a8e0e-j 8; the rights of every agent refuse ending the work of
/// others as well, `who_may_only_look_ends_nothing`.)
#[test]
fn who_may_only_look_is_held_to_looking() {
    let k = kit("looks");
    k.ok("person", "project", json!({"op": "save_as", "path": k.dir.join("film.pounce")}));
    let mut through = vec![];
    for (tool, a) in [
        ("tasks", json!({"op": "cancel", "id": "job:1"})),
        ("tasks", json!({"op": "pause", "id": "job:1"})),
        ("collab", json!({"op": "share", "name": "Pad"})),
        ("collab", json!({"op": "lock", "objects": ["clip:70"]})),
        ("collab", json!({"op": "lease", "objects": ["clip:70"], "seconds": 3600})),
        ("cache", json!({"op": "set", "days": 1})),
        ("cache", json!({"op": "unmark"})),
        ("audio_monitor", json!({"op": "speakers_save", "name": "Mine"})),
        ("audio_monitor", json!({"op": "speakers_remove", "name": "Mine"})),
        ("script", json!({"op": "client", "lang": "python", "path": k.dir.join("c.py"), "dry_run": true})),
    ] {
        match k.by("agent:remote Pad", tool, a.clone()) {
            Err(e) if e.contains("needs the scope") => {}
            r => through.push(format!("{tool} {a}: {r:?}")),
        }
    }
    assert!(through.is_empty(), "not refused by the scope read:\n{}", through.join("\n"));
}
