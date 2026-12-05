//! Before 0.4.0: what this version does not have is shut whatever anybody says; whose a file is; what a saved call acts on; which folders agents have. No device of this
//! Mac is opened, nothing leaves it.
use pn_base::*;
use pn_commands::control::{Bare, Event, Raw, osc};
use pn_commands::doors::{self, Door};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pn_gpu::shader_host!();

struct Kit {
    app: Arc<App>,
    dir: PathBuf,
    _home: Home,
}
/// As this version is: nothing here opens what it holds back.
fn kit(name: &str) -> Kit {
    let home = Home::new();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("mend38-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project { next_id: 1000, name: "Film".into(), ..Default::default() };
    let a = Arc::new(Track { id: 60, kind: TrackKind::Audio, ..Default::default() });
    let clip = Clip { id: 70, kind: ClipKind::Title, dur: Time::from_secs(2.0), ..Default::default() };
    let v = Arc::new(Track { id: 61, kind: TrackKind::Video, clips: vec![Arc::new(clip)], ..Default::default() });
    let id = p.add_sequence(Sequence { name: "Cut".into(), width: 64, height: 36, rate: FrameRate::new(25, 1), audio: vec![a], video: vec![v], ..Default::default() });
    p.active_sequence = id;
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    let app = App::new(e);
    app.engine.playback.set_sequence(id);
    app.doors.set(&doors::ALL);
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
    fn osc(&self, address: &str) {
        self.app.control.feed(Event::now("osc", Raw::Osc(osc::Message { address: address.into(), args: vec![] }, None)));
        self.app.control.frame(&self.app, &mut Bare);
        self.app.control.frame(&self.app, &mut Bare);
    }
    fn wav(&self, name: &str, v: f32) -> PathBuf {
        let f = self.dir.join(name);
        pn_audio::offline::write_wav(&f, 48000, 1, 16, &vec![v; 9600]).unwrap();
        f
    }
}

// ------------------------------------------------------------------ what this version does not have
/// Scripts, hooks and agents of other machines: the settings say on, and they are shut for everybody; what is to stay is there.
#[test]
fn what_is_held_back_is_shut() {
    let k = kit("held");
    assert_eq!(doors::HELD, [Door::Scripts, Door::Hooks, Door::Remote]);
    for d in doors::ALL {
        assert_eq!(k.app.doors.open(d), !doors::HELD.contains(&d), "{d:?}");
    }
    assert!(k.app.doors.now().iter().all(|d| !doors::HELD.contains(&d.0)));
    for who in ["person", "cli", "agent:robot"] {
        for (tool, a) in [
            ("script", json!({"op": "run", "lang": "javascript", "code": "1"})),
            ("script", json!({"op": "save", "name": "x", "lang": "javascript", "code": "1"})),
            ("script", json!({"op": "list"})),
            ("script", json!({"op": "client", "lang": "python", "path": k.dir.join("p.py")})),
            ("hook", json!({"op": "list"})),
            ("hook", json!({"op": "set", "name": "x", "kind": "notify"})),
            ("hook", json!({"op": "remove", "name": "x"})),
            ("remote", json!({"op": "state"})),
            ("remote", json!({"op": "approve", "code": "AAAA-BBBB"})),
            ("render", json!({"op": "add", "path": k.dir.join("a.wav"), "settings": {"kind": "audio_only", "hooks": ["notify"]}})),
            ("script", json!({"op": "intent", "name": "run_script", "args": {"name": "x"}})),
        ] {
            let e = k.by(who, tool, a.clone()).unwrap_err();
            assert!(e.contains("not in this version") || e.contains("no intent 'run_script'"), "{who} {tool} {a}: {e}");
            // and by no wrapper
            let e = k.by(who, "command_run", json!({"id": tool, "args": a})).unwrap_err();
            assert!(e.contains("not in this version") || e.contains("no intent 'run_script'"), "{who} {tool}: {e}");
        }
    }
    assert!(std::fs::read_dir(&k.dir).unwrap().next().is_none(), "nothing was written");
    // links, Shortcuts and AppleScript stay
    let l = k.ok("person", "script", json!({"op": "intents"}));
    let names: Vec<&str> = l["intents"].as_array().unwrap().iter().filter_map(|i| i["name"].as_str()).collect();
    assert!(names.contains(&"render") && names.contains(&"run_macro") && !names.contains(&"run_script"), "{names:?}");
    k.ok("person", "script", json!({"op": "intent", "name": "add_marker", "args": {"name": "x"}}));
    assert!(k.app.link("pounce://intent/run_script?name=x").is_err() && k.app.link("pounce://intent/play").is_ok());
}
/// What somebody has from before is not run and not deleted.
#[test]
fn what_is_there_from_before_stays() {
    let k = kit("before");
    let ran = k.dir.join("ran");
    let f = k.dir.join("up.sh");
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(&f, format!("#!/bin/sh\necho x > '{}'\n", ran.display())).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mut h = pn_commands::hooks::Hook { name: "up".into(), kind: "script".into(), all_jobs: true, path: f.display().to_string(), by: "person".into(), ..Default::default() };
    h.reviewed = h.hash();
    assert!(h.held().is_none(), "the person has reviewed it: {:?}", h.held());
    pn_commands::hooks::store(vec![h]).unwrap();
    let all = || std::fs::read(support_dir().join("Hooks.json")).unwrap();
    let was = all();
    let o = k.ok("person", "render", json!({"op": "add", "path": k.dir.join("a.wav"), "settings": {"kind": "audio_only", "audio": "pcm16"}}));
    assert_eq!(k.rendered(&o["job"])["state"], "done", "a render does not mind");
    k.ok("person", "project", json!({"op": "save_as", "path": k.dir.join("film.pounce")}));
    assert!(k.app.hooks_settle(Duration::from_secs(60)) && !ran.exists() && all() == was);
}
/// Nobody reads of what is not there: the help, the lists of commands, Shortcuts.
#[test]
fn nobody_reads_of_it() {
    let k = kit("help");
    let (t, h) = (k.ok("agent:robot", "schema_get", json!({"kind": "tools"})), k.ok("person", "help", json!({"op": "topics"})));
    let names = |v: &Value, k: &str| v.as_array().unwrap().iter().map(|x| x[k].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let t = [names(&t["tools"], "name"), names(&h["topics"], "id")].concat();
    for n in ["script", "hook", "remote"] {
        assert!(!t.contains(&n.to_string()) && !t.contains(&format!("command:{n}")), "{n}");
        assert!(k.by("agent:robot", "schema_get", json!({"kind": "tool", "id": n})).is_err() && k.by("person", "help", json!({"op": "get", "id": n})).is_err(), "{n}");
    }
    assert!(t.contains(&"macro".to_string()) && t.contains(&"command:macro".to_string()));
    assert!(!pn_commands::scripts::intents::swift().contains("RunScript") && pn_commands::scripts::intents::swift().contains("RunMacro"));
}
/// OSC comes from programs of this Mac: hosts of the network that somebody has named before send nothing, and nothing is sent to them.
#[test]
fn osc_is_of_this_mac() {
    let k = kit("osc");
    assert!(!doors::network() && doors::held_setting("osc_hosts") && doors::held_setting("app.osc.hosts") && !doors::held_setting("osc_port"));
    k.app.follow_surfaces(0, "192.168.1.66, 192.168.1.67:9001").unwrap();
    assert!(!k.app.control.on_network());
    k.app.doors.set(&[]);
    k.app.follow_surfaces(0, "").unwrap();
}
/// Only tests switch it on: the sources of the program do not.
#[test]
fn nothing_opens_it() {
    fn look(d: &Path, bad: &mut Vec<String>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                if !matches!(e.file_name().to_str(), Some("tests" | "target" | "e2e")) {
                    look(&p, bad)
                }
            } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("commands/src/doors.rs") {
                let t = std::fs::read_to_string(&p).unwrap();
                // (what stands behind it is a test)
                let t = t.split("#[cfg(test)]").next().unwrap_or("");
                if t.contains("with_all()") || t.contains("POUNCE_HELD") {
                    bad.push(p.display().to_string())
                }
            }
        }
    }
    let mut bad = vec![];
    look(&Path::new(env!("CARGO_MANIFEST_DIR")).join(".."), &mut bad);
    assert!(bad.is_empty(), "{bad:?}");
}

// ------------------------------------------------------------------ whose a file is
/// What an agent has made it makes again without a question; what the person has done with it since is theirs.
#[test]
fn an_agent_makes_its_own_file_again() {
    let k = kit("own");
    let f = k.dir.join("draft.wav");
    let go = |over: bool| k.by("agent:robot", "render", json!({"op": "add", "path": f, "settings": {"kind": "audio_only", "audio": "pcm16"}, "overwrite": over}));
    let o = go(false).unwrap();
    assert_eq!(k.rendered(&o["job"])["state"], "done");
    let o = go(true).unwrap();
    assert_eq!(k.rendered(&o["job"])["state"], "done", "its own");
    // a still, by a command of its own
    let p = k.dir.join("a.png");
    for over in [false, true] {
        k.ok("agent:robot", "frame_save", json!({"op": "frame", "at": ["0"], "path": p, "overwrite": over}));
    }
    for f in [&f, &p] {
        let mut b = std::fs::read(f).unwrap();
        b.push(0);
        std::fs::write(f, b).unwrap();
    }
    let e = go(true).unwrap_err();
    assert!(e.contains("draft.wav"), "{e}");
    assert!(k.by("agent:robot", "frame_save", json!({"op": "frame", "at": ["0"], "path": p, "overwrite": true})).is_err());
    // (the person and the terminal are not asked as agents are)
    k.ok("cli", "frame_save", json!({"op": "frame", "at": ["0"], "path": p, "overwrite": true}));
}

// ------------------------------------------------------------------ what a saved call acts on
/// A command on a control, and a step of a macro, however the number is written; what one undo takes back is held to nothing.
#[test]
fn a_saved_call_acts_on_what_was_meant() {
    let k = kit("meant");
    let (a, b, c) = (k.wav("a.wav", 0.1), k.wav("b.wav", 0.2), k.wav("c.wav", 0.3));
    let to = k.dir.join("away");
    std::fs::create_dir_all(&to).unwrap();
    k.ok("person", "media_import", json!({"paths": [a]}));
    let id = *k.app.project().media.keys().next().unwrap();
    k.ok("person", "device", json!({"op": "osc_map", "control": "/away", "command": "media_manage", "args": {"op": "move", "ids": [id], "to": to}}));
    k.ok("person", "macro", json!({"op": "set", "name": "Away", "steps": [{"tool": "media_manage", "args": {"op": "move", "ids": [id.to_string()], "to": to}}]}));
    k.ok("person", "macro", json!({"op": "set", "name": "Label", "steps": [{"tool": "media_set", "args": {"op": "set", "ids": [format!("media:{id}")], "values": {"label": "orange"}}}]}));
    k.ok("agent:robot", "media_relink", json!({"op": "set", "id": format!("media:{id}"), "path": b}));
    k.osc("/away");
    let e = k.by("person", "macro", json!({"op": "run", "name": "Away"})).unwrap_err();
    assert!(a.exists() && b.exists() && e.contains("a.wav") && e.contains("b.wav"), "{e}");
    k.ok("person", "macro", json!({"op": "run", "name": "Label"}));
    // a note does not say anew what it means; saying its steps again does
    k.ok("person", "macro", json!({"op": "set", "name": "Away", "note": "x"}));
    assert!(k.by("person", "macro", json!({"op": "run", "name": "Away"})).is_err());
    k.ok("person", "media_relink", json!({"op": "set", "id": format!("media:{id}"), "path": a}));
    k.osc("/away");
    assert!(!a.exists() && b.exists() && c.exists(), "what was meant goes");
}

// ------------------------------------------------------------------ folders
/// A folder that the person chooses for a project is one for agents too; one that an agent has chosen is not, and no other one that stands there.
#[test]
fn only_the_person_gives_a_folder() {
    let k = kit("folders");
    k.app.with_cargo.store(false, std::sync::atomic::Ordering::Relaxed);
    let [film, private, theirs] = ["Film", "Private", "Theirs"].map(|n| k.dir.join(n));
    for d in [&film, &private, &theirs] {
        std::fs::create_dir_all(d).unwrap();
    }
    k.ok("person", "project", json!({"op": "save_as", "path": film.join("film.pounce")}));
    let write = |d: &Path| k.by("agent:robot", "frame_save", json!({"op": "frame", "at": ["0"], "path": d.join("a.png")}));
    k.app.allow("place").unwrap();
    k.ok("agent:robot", "media_location", json!({"op": "set", "values": {"stills": private}}));
    assert!(pn_engine::chosen::folder(&k.app.project(), &private.display().to_string()).is_some(), "Pounce writes there by itself");
    assert!(!pn_engine::chosen::all(&k.app.project()).contains(&private), "and no agent has it by that");
    k.ok("person", "media_location", json!({"op": "set", "values": {"renders": theirs}}));
    let all = pn_engine::chosen::all(&k.app.project());
    assert!(all.contains(&theirs) && !all.contains(&private), "{all:?}");
    write(&theirs).unwrap();
}
