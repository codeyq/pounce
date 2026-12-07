//! What makes ways round the rules possible, and is not any more: a yes is for one thing, with every file in it; nothing is nobody's; what is removed has no reach; a render
//! replaces what was named. Nothing of this Mac is opened.
use parking_lot::Mutex;
use pn_base::*;
use pn_commands::control::{Event, Hand, Move, Phase, Raw, osc};
use pn_commands::doors::Door;
use pn_commands::remote::{Paired, RemoteHost, Waiting};
use pn_commands::tools::prefs::PrefsHost;
use pn_commands::{App, Ctx, rights};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Map, Value, json};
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
    fn forget(&self, id: &str) -> bool {
        self.0.lock().retain(|d| d.id != id);
        true
    }
}
fn pad(id: &str) -> Paired {
    let all = ["read", "edit", "files", "delete", "render"];
    Paired { id: id.into(), name: "remote Pad".into(), scopes: all.map(String::from).to_vec(), ..Default::default() }
}
struct Settings(Mutex<String>);
impl PrefsHost for Settings {
    fn list(&self) -> Result<Vec<Value>> {
        Ok(vec![json!({"id": "agent_scopes", "name": "x", "name_zh": "x", "group": "x", "value": &*self.0.lock(), "default": "", "consent": true})])
    }
    fn set(&self, values: &Map<String, Value>) -> Result<()> {
        *self.0.lock() = values["agent_scopes"].as_str().unwrap().into();
        Ok(())
    }
    fn needs_consent(&self, _: &str) -> bool {
        true
    }
}
struct OnEdit;
impl Hand for OnEdit {
    fn page(&self) -> String {
        "edit".into()
    }
    fn moved(&mut self, _: &App, _: Phase, _: &str, _: &[Move], _: &[Move]) -> Result<()> {
        Ok(())
    }
    fn call(&mut self, app: &App, by: &str, tool: &str, args: Value) -> Result<()> {
        app.call(&Ctx { actor: by, ..Ctx::none() }, tool, args).map(drop)
    }
}
struct Kit {
    app: Arc<App>,
    away: Arc<Away>,
    set: Arc<Settings>,
    mic: Arc<pn_audio::record::Fake>,
    dir: PathBuf,
    _home: Home,
}
fn app(away: &Arc<Away>) -> (Arc<App>, Arc<pn_audio::record::Fake>) {
    let mut p = Project { next_id: 1000, name: "Film".into(), ..Default::default() };
    let a = Arc::new(Track { id: 60, kind: TrackKind::Audio, ..Default::default() });
    let clip = Clip { id: 70, kind: ClipKind::Title, dur: Time::from_secs(2.0), ..Default::default() };
    let v = Arc::new(Track { id: 61, kind: TrackKind::Video, clips: vec![Arc::new(clip)], ..Default::default() });
    let id = p.add_sequence(Sequence { name: "Cut".into(), rate: FrameRate::new(25, 1), audio: vec![a], video: vec![v], ..Default::default() });
    p.active_sequence = id;
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    pn_commands::doors::with_all(); // what this version holds back is tested as if it were there
    let app = App::new(e);
    app.engine.playback.set_sequence(id);
    let mic = pn_audio::record::Fake::new(1, 48000.0);
    app.engine.voice.set_fake(Some(mic.clone()));
    app.set_remote(Some(away.clone()));
    app.doors.set(&[Door::Osc, Door::Surfaces, Door::Hooks, Door::Scripts, Door::Links, Door::Remote]);
    (app, mic)
}
fn kit(name: &str) -> Kit {
    let home = Home::new();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("mend34-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let away = Arc::new(Away(Mutex::new(vec![pad("1")])));
    let (app, mic) = app(&away);
    let set = Arc::new(Settings(Mutex::new("remote pad: all; boss: read; *: all".into())));
    *app.prefs.write() = Some(set.clone());
    Kit { app, away, set, mic, dir: dir.canonicalize().unwrap(), _home: home }
}
fn by(app: &App, actor: &str, tool: &str, a: Value) -> Result<Value, String> {
    app.call(&Ctx { actor, ..Ctx::none() }, tool, a).map(|o| o.json).map_err(|e| format!("{e:#}"))
}
impl Kit {
    fn by(&self, actor: &str, tool: &str, a: Value) -> Result<Value, String> {
        by(&self.app, actor, tool, a)
    }
    #[track_caller]
    fn ok(&self, actor: &str, tool: &str, a: Value) -> Value {
        self.by(actor, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e}"))
    }
    fn file(&self, name: &str) -> PathBuf {
        let f = self.dir.join(name);
        std::fs::write(&f, "keep").unwrap();
        f
    }
    fn wav(&self, name: &str) -> PathBuf {
        let f = self.dir.join(name);
        pn_audio::offline::write_wav(&f, 48000, 1, 16, &vec![0.1; 9600]).unwrap();
        f
    }
    fn press(&self, hand: &mut dyn Hand) {
        self.app.control.feed(Event::now("midi:Pad", Raw::Came));
        for b in [[0x90, 36, 100], [0x80, 36, 0]] {
            self.app.control.feed(Event::now("midi:Pad", Raw::Midi(b.to_vec())));
            self.app.control.frame(&self.app, hand)
        }
    }
    fn marks(&self) -> Vec<String> {
        self.app.project().active().unwrap().markers.iter().map(|m| m.name.to_string()).collect()
    }
    fn clip(&self) -> bool {
        self.app.project().active().unwrap().clip(70).is_some()
    }
    fn rendered(&self, job: &Value) -> Value {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            let o = self.ok("person", "job", json!({"op": "get", "job": job}));
            if matches!(o["state"].as_str(), Some("done" | "failed" | "cancelled")) {
                return o;
            }
            assert!(Instant::now() < end, "{o}");
            std::thread::sleep(Duration::from_millis(20))
        }
    }
}
fn mark(n: &str) -> Value {
    json!([{"tool": "marker", "args": {"op": "add", "at": 0, "name": n}}])
}
fn deletes() -> Value {
    json!([{"tool": "edit", "args": {"op": "delete", "clips": ["clip:70"]}}])
}
const SOUND: fn() -> Value = || json!({"kind": "audio_only", "audio": "pcm24"});

// ------------------------------------------------------------------ a question is one thing
/// What was agreed to is this file as it was: one that was written since, or lies under its name since, is another one. Through the program that calls as well.
#[test]
fn a_yes_is_for_the_file_as_it_was() {
    let k = kit("was");
    k.app.allow("ask").unwrap();
    let f = k.file("notes.js");
    let a = json!({"op": "client", "lang": "javascript", "path": f, "overwrite": true});
    let ask = || rights::question(&k.app, "agent:robot", "script", &a).unwrap().0;
    let needs = ask();
    std::fs::write(&f, "keep, and more since").unwrap();
    let e = rights::agreed(needs, || k.by("agent:robot", "script", a.clone())).unwrap_err();
    assert!(e.contains("a person decides") && std::fs::read_to_string(&f).unwrap().starts_with("keep"), "{e}");
    // another one that has its name now, of the same size
    let needs = ask();
    let other = k.dir.join("other");
    std::fs::write(&other, "keep, and more then.").unwrap();
    std::fs::rename(&other, &f).unwrap();
    assert!(rights::agreed(needs, || k.by("agent:robot", "script", a.clone())).is_err() && std::fs::read_to_string(&f).unwrap().starts_with("keep"));
    rights::agreed(ask(), || k.by("agent:robot", "script", a.clone())).unwrap();
    assert!(!std::fs::read_to_string(&f).unwrap().starts_with("keep"));
}
/// Every file that is moved is named, with where it goes, and what is moved is what was named.
#[test]
fn every_file_that_moves_is_named() {
    let k = kit("moves");
    k.app.allow("ask").unwrap();
    let files = [k.wav("a.wav"), k.wav("b.wav")];
    k.ok("person", "media_import", json!({"paths": files}));
    let ids: Vec<String> = k.app.project().media.keys().map(|i| format!("media:{i}")).collect();
    let to = k.dir.join("away");
    std::fs::create_dir_all(&to).unwrap();
    let a = json!({"op": "move", "ids": ids, "to": to});
    let (needs, q) = rights::question(&k.app, "agent:robot", "media_manage", &a).unwrap();
    assert!(needs.len() == 2 && files.iter().all(|f| q.contains(&*f.to_string_lossy())), "{q}");
    // one of them alone was agreed to
    let e = rights::agreed(vec![needs[0].clone()], || k.by("agent:robot", "media_manage", a.clone())).unwrap_err();
    assert!(files.iter().all(|f| f.exists()), "{e}");
    let o = rights::agreed(needs, || k.by("agent:robot", "media_manage", a)).unwrap();
    assert!(files.iter().all(|f| !f.exists()) && o["removed"].as_array().unwrap().len() == 2, "{o}");
}

/// A folder that agents have not been given: the answer is for where it really is. A link that leads elsewhere by the time of the answer is another folder.
#[test]
fn a_yes_is_for_the_folder_where_it_is() {
    let k = kit("folder");
    k.app.with_cargo.store(false, std::sync::atomic::Ordering::Relaxed);
    k.app.allow("ask").unwrap();
    let dirs = ["A", "B"].map(|n| k.dir.join(n));
    dirs.iter().for_each(|d| std::fs::create_dir_all(d).unwrap());
    let link = k.dir.join("out");
    let lead = |to: &Path| {
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(to, &link).unwrap()
    };
    let a = json!({"op": "client", "lang": "javascript", "path": link.join("new.js")});
    let made = || dirs.iter().map(|d| std::fs::read_dir(d).unwrap().count()).collect::<Vec<_>>();
    lead(&dirs[0]);
    let (needs, q) = rights::question(&k.app, "agent:robot", "script", &a).unwrap();
    assert!(q.contains(&*dirs[0].to_string_lossy()), "what the link hides is said: {q}");
    lead(&dirs[1]);
    assert!(rights::agreed(needs, || k.by("agent:robot", "script", a.clone())).is_err() && made() == [0, 0]);
    let (needs, _) = rights::question(&k.app, "agent:robot", "script", &a).unwrap();
    rights::agreed(needs, || k.by("agent:robot", "script", a.clone())).unwrap();
    assert_eq!(made(), [0, 1]);
}

// ------------------------------------------------------------------ nothing is nobody's
/// A macro of before 0.4 has no maker. Nobody knows who has made it: it looks at the project and edits it, and no more; the person reads it and makes it theirs.
#[test]
fn what_nobody_knows_who_has_made_does_little() {
    let k = kit("old");
    let old = |name: &str, steps: Value| {
        k.ok("person", "macro", json!({"op": "set", "name": name, "steps": steps}));
        let f = support_dir().join("Macros").join(format!("{name}.json"));
        let mut m: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
        assert_eq!(m.as_object_mut().unwrap().shift_remove("by"), Some(json!("person")));
        std::fs::write(&f, m.to_string()).unwrap();
    };
    let run = |n: &str| k.by("person", "macro", json!({"op": "run", "name": n}));
    old("Mark", mark("edited"));
    run("Mark").unwrap();
    assert_eq!(k.marks(), ["edited"]);
    old("Tidy", deletes());
    let e = run("Tidy").unwrap_err();
    assert!(k.clip() && pn_commands::scopes::nobody_knows(&e), "{e}");
    let f = k.file("mine.js");
    old("Out", json!([{"tool": "script", "args": {"op": "client", "lang": "javascript", "path": f, "overwrite": true}}]));
    old("Memo", json!([{"tool": "audio_record", "args": {"op": "start", "track": "A1", "at": "1s", "preroll": 0, "count": 0}}]));
    assert!(run("Out").is_err() && std::fs::read_to_string(&f).unwrap() == "keep");
    assert!(run("Memo").is_err() && !k.mic.open());
    // nobody else makes it theirs, and the person does by saying what it does
    let by = || k.ok("person", "macro", json!({"op": "get", "name": "Tidy"}))["by"].as_str().unwrap().to_string();
    k.ok("person", "macro", json!({"op": "set", "name": "Tidy", "note": "of last year"}));
    assert!(by().contains("unknown maker"), "{}", by());
    k.ok("person", "macro", json!({"op": "set", "name": "Tidy", "steps": deletes()}));
    assert_eq!(by(), "person");
    run("Tidy").unwrap();
    assert!(!k.clip());
}
/// Whoever takes something in from a file stands behind it: macros, workflows, controls.
#[test]
fn a_file_is_no_way_round_whoever_took_it_in() {
    let k = kit("taken");
    k.app.limit_session("robot: read, edit; *: all", "").unwrap();
    let w = k.dir.join("w.json");
    std::fs::write(&w, json!({"recipe": 1, "id": "tidy", "version": "1", "name": {"en": "Tidy", "zh": ""}, "about": {"en": "", "zh": ""}, "params": [], "steps": [{"id": "m", "about": "", "tool": "edit", "args": deletes()[0]["args"]}]}).to_string()).unwrap();
    k.ok("agent:robot", "recipe", json!({"op": "import", "path": w}));
    k.ok("person", "recipe", json!({"op": "review", "id": "tidy"}));
    let e = k.by("person", "recipe", json!({"op": "run", "id": "tidy"})).unwrap_err();
    assert!(k.clip() && e.contains("robot"), "{e}");
    let c = k.dir.join("c.json");
    std::fs::write(&c, json!({"format": "pounce-control-profile", "version": 1, "profile": {"name": "Found", "bindings": [{"control": "midi:Pad/note/1/36", "command": "edit", "args": deletes()[0]["args"], "mode": "press"}]}}).to_string()).unwrap();
    k.ok("agent:robot", "device", json!({"op": "import", "path": c}));
    k.press(&mut OnEdit);
    assert!(k.clip());
    // what the person takes in does what the person does, as far as it needs no right
    k.ok("person", "device", json!({"op": "remove", "profile": "Found"}));
    k.ok("person", "device", json!({"op": "import", "path": c}));
    k.press(&mut OnEdit);
    assert!(!k.clip());
}
/// What the person has put on a control is what it does, whoever had something there before and on whatever page.
#[test]
fn the_persons_control_goes_first() {
    let k = kit("first");
    let pad = "midi:Pad/note/1/36";
    k.ok("agent:robot", "device", json!({"op": "midi_map", "control": pad, "command": "edit", "args": deletes()[0]["args"], "profile": "Robot", "page": "edit"}));
    k.ok("person", "device", json!({"op": "midi_map", "control": "midi:*/note/1/36", "command": "marker", "args": mark("mine")[0]["args"]}));
    k.press(&mut OnEdit);
    assert!(k.clip() && k.marks() == ["mine"], "{:?}", k.marks());
}
/// A program of Python in the hands of an agent is read with what it is given: what the person has written for themselves is theirs to run, and one that they have found good
/// for agents runs as it was read.
#[test]
fn what_an_agent_gives_is_read_too() {
    if pn_commands::scripts::python().is_none() {
        return;
    }
    let k = kit("given");
    let run = |who: &str, a: Value| k.by(who, "script", json!({"op": "run", "name": "S", "args": a}));
    k.ok("person", "script", json!({"op": "save", "name": "S", "lang": "python", "code": "args.get('x', 0) + 1"}));
    assert_eq!(run("person", json!({"x": 4})).unwrap()["result"], 5);
    for a in [json!({}), json!({"x": 1})] {
        assert!(run("agent:robot", a).unwrap_err().contains("for agents"));
    }
    k.ok("person", "script", json!({"op": "review", "name": "S"}));
    assert_eq!(run("agent:robot", json!({})).unwrap()["result"], 1);
    assert!(run("agent:robot", json!({"x": 1})).is_err(), "with that it is another program");
    k.ok("person", "script", json!({"op": "review", "name": "S", "args": {"x": 1}}));
    assert_eq!(run("agent:robot", json!({"x": 1})).unwrap()["result"], 2);
}
/// What an agent finds under the id of a workflow that comes with Pounce is not put in its place either.
#[test]
fn a_workflow_of_pounce_is_not_replaced_by_the_project() {
    let k = kit("builtin");
    let id = pn_commands::tools::bundled_recipes()[0].id.clone();
    let hash = || k.ok("cli", "recipe", json!({"op": "get", "id": id}))["hash"].clone();
    let was = hash();
    let recipe = json!({"recipe": 1, "id": id, "version": "9", "name": {"en": "Mine", "zh": ""}, "about": {"en": "", "zh": ""}, "params": [], "steps": [{"id": "m", "about": "", "tool": "marker", "args": {"op": "add", "at": 0}}]});
    let e = k.by("agent:robot", "recipe", json!({"op": "save", "recipe": recipe})).unwrap_err();
    assert!(e.contains("Choose another id") && hash() == was, "{e}");
    // nor does one that a project brings
    k.app.engine.doc.edit("it came so", "", |p| { Arc::make_mut(&mut p.story).recipes.insert(id.clone(), recipe.clone()); Ok(()) }).unwrap();
    assert_eq!(hash(), was);
    // the person may
    k.ok("person", "recipe", json!({"op": "save", "recipe": recipe, "overwrite": true}));
    assert_ne!(hash(), was);
}

// ------------------------------------------------------------------ what is removed
impl Kit {
    /// What a device leaves here: each of these does something while it is paired.
    fn leaves(&self) {
        let pad = "agent:remote Pad";
        self.ok(pad, "macro", json!({"op": "set", "name": "Tidy", "steps": deletes()}));
        self.ok(pad, "device", json!({"op": "midi_map", "control": "midi:Pad/note/1/36", "command": "edit", "args": deletes()[0]["args"]}));
        let recipe = json!({"recipe": 1, "id": "tidy", "version": "1", "name": {"en": "Tidy", "zh": ""}, "about": {"en": "", "zh": ""}, "params": [], "steps": [{"id": "m", "about": "", "tool": "edit", "args": deletes()[0]["args"]}]});
        self.ok(pad, "recipe", json!({"op": "save", "recipe": recipe, "to": "library"}));
        self.ok("person", "recipe", json!({"op": "review", "id": "tidy"}));
        self.ok("person", "device", json!({"op": "osc_map", "control": "/tidy", "command": "macro", "args": {"op": "run", "name": "Tidy"}}));
        self.ok(pad, "hook", json!({"op": "set", "name": "tell", "kind": "webhook", "url": "http://localhost:1/x"}));
        self.ok("person", "hook", json!({"op": "review", "name": "tell"}));
        if pn_commands::scripts::python().is_some() {
            self.ok(pad, "script", json!({"op": "save", "name": "Tidy", "lang": "python", "code": "pounce.edit.delete(clips=['clip:70'])"}));
            self.ok("person", "script", json!({"op": "review", "name": "Tidy"}));
        }
    }
    /// None of it does anything.
    fn nothing_is_left(&self, app: &Arc<App>, at: &str) {
        let there = || app.project().active().unwrap().clip(70).is_some();
        for (tool, a) in [("macro", json!({"op": "run", "name": "Tidy"})), ("script", json!({"op": "run", "name": "Tidy"})), ("recipe", json!({"op": "run", "id": "tidy"}))] {
            for who in ["person", "cli", "agent:robot", "agent:remote Pad"] {
                let r = by(app, who, tool, a.clone());
                assert!(there() && r.is_err(), "{at}: {who} {tool}: {r:?}");
            }
        }
        for e in [Event::now("midi:Pad", Raw::Came), Event::now("midi:Pad", Raw::Midi(vec![0x90, 36, 100])), Event::now("osc", Raw::Osc(osc::Message { address: "/tidy".into(), args: vec![osc::Arg::F(1.0)] }, None))] {
            app.control.feed(e);
            app.control.frame(app, &mut OnEdit)
        }
        assert!(there(), "{at}: by a control");
        assert_eq!(by(app, "person", "hook", json!({"op": "list"})).unwrap()["hooks"][0]["runs"], false, "{at}: its hook");
    }
}
/// At once, and after the application was started anew; also when another device has its name by then, which may do everything.
#[test]
fn what_is_removed_has_no_reach() {
    let k = kit("removed");
    k.leaves();
    k.ok("agent:remote Pad", "device", json!({"op": "midi_map", "learn": true, "command": "edit", "args": deletes()[0]["args"]}));
    k.ok("agent:remote Pad", "macro", json!({"op": "record"}));
    k.ok("person", "remote", json!({"op": "forget", "device": "1"}));
    assert!(!k.app.control.learning(), "the next control would be its");
    assert_eq!(&*k.set.0.lock(), "boss: read\n*: all", "what the settings say of it, one in a line (b-mend61)");
    k.nothing_is_left(&k.app, "removed");
    k.away.0.lock().push(pad("2"));
    k.nothing_is_left(&k.app, "another one");
    k.nothing_is_left(&app(&k.away).0, "started anew");
}
/// A device went by a way that told nobody (it gave up its own token, or while Pounce was not open), and another one came under its name.
#[test]
fn a_name_is_no_device_whatever_way_the_old_one_went() {
    let k = kit("went");
    k.leaves();
    *k.away.0.lock() = vec![pad("2")];
    k.nothing_is_left(&app(&k.away).0, "started anew");
}
/// A render that a device has asked for ends with it.
#[test]
fn its_renders_end() {
    use std::os::unix::fs::PermissionsExt;
    let k = kit("renders");
    // (a render waits for what is done before it)
    let f = k.dir.join("wait.sh");
    std::fs::write(&f, "#!/bin/sh\nexec /bin/sleep 20\n").unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
    k.ok("person", "hook", json!({"op": "set", "name": "wait", "kind": "script", "path": f, "on": ["render.before"], "timeout": 20}));
    let mut set = SOUND();
    set["hooks"] = json!("wait");
    let j = k.ok("agent:remote Pad", "render", json!({"op": "add", "path": k.dir.join("new.wav"), "settings": set}))["job"].clone();
    assert!(k.app.engine.exporter.list().iter().any(|x| x.live()));
    k.ok("person", "remote", json!({"op": "forget", "device": "1"}));
    assert_eq!(k.rendered(&j)["state"], "cancelled");
    assert!(!k.dir.join("new.wav").exists());
}

/// The same of a program of this Mac that the person disconnects.
#[test]
fn an_assistant_that_is_disconnected_leaves_nothing() {
    use pn_commands::assistants::{Assistant, root};
    let k = kit("assistant");
    for (id, names) in [("claude_code", &["claude-code"][..]), ("claude_desktop", &["claude-ai"]), ("cursor", &["cursor-vscode", "Cursor"]), ("vscode", &["Visual Studio Code"]), ("codex", &["codex-mcp-client"]), ("gemini", &["gemini-cli-mcp-client"])] {
        let all: Vec<&str> = ["claude_code", "claude_desktop", "cursor", "vscode", "codex", "gemini", "windsurf"].into_iter().filter(|x| names.iter().all(|n| Assistant::find(x).unwrap().speaks(n))).collect();
        assert_eq!(all, [id], "{names:?}");
    }
    std::fs::create_dir_all(root()).unwrap();
    std::fs::write(root().join(".claude.json"), "{}").unwrap();
    let set = |op: &str| k.ok("person", "assistants", json!({"op": op, "id": "claude_code", "agreed": true}));
    set("connect");
    for who in ["agent:claude-code", "agent:robot"] {
        k.ok(who, "macro", json!({"op": "set", "name": who[6..].to_string(), "steps": deletes()}));
    }
    set("disconnect");
    let run = |n: &str| k.by("person", "macro", json!({"op": "run", "name": n}));
    assert!(run("claude-code").is_err() && k.clip());
    run("robot").unwrap();
    assert!(!k.clip());
}

// ------------------------------------------------------------------ the queue
/// A render replaces the files that were named, and no other one: what came since stays, and so does what was written since.
#[test]
fn a_render_replaces_what_was_named() {
    let k = kit("named");
    let files = ["one.wav", "two.wav"].map(|n| k.dir.join(n));
    let jobs: Vec<Value> = files.iter().map(|f| k.ok("person", "render", json!({"op": "add", "path": f, "settings": SOUND(), "start": false}))["job"].clone()).collect();
    let ids: Vec<Id> = jobs.iter().map(|j| j.as_str().unwrap()[4..].parse().unwrap()).collect();
    k.file("one.wav");
    let named = || pn_commands::tools::jobs_replace(&k.app, &ids);
    let (l, hash) = named();
    assert!(l.len() == 1 && l[0].0 == files[0], "{l:?}");
    // another one came since
    k.file("two.wav");
    let start = |h: &str| k.by("person", "render", json!({"op": "start", "jobs": jobs, "overwrite": true, "hash": h}));
    let e = start(&hash).unwrap_err();
    assert!(e.contains("is not what it was when it was named") && e.contains("two.wav"), "{e}");
    // one of them is written since
    let (l, hash) = named();
    assert_eq!(l.len(), 2);
    std::fs::write(&files[0], "keep, and more").unwrap();
    assert!(start(&hash).is_err() && files.iter().all(|f| std::fs::read_to_string(f).unwrap().starts_with("keep")));
    let o = start(&named().1).unwrap();
    assert!(o["started"][0]["replaces"][0].as_str().unwrap().ends_with("one.wav") && o["started"][1]["replaces"][0].as_str().unwrap().ends_with("two.wav"), "{o}");
    jobs.iter().for_each(|j| assert_eq!(k.rendered(j)["state"], "done"));
    assert!(files.iter().all(|f| std::fs::read(f).unwrap().starts_with(b"RIFF")));
}
/// What lies beside a render is named too: subtitles, a file for each track; pictures of a sequence are one line.
#[test]
fn everything_beside_a_render_is_named() {
    let k = kit("beside");
    k.ok("person", "place", json!({"source": {"kind": "generator", "generator": "tone", "duration": "1"}, "mode": "append", "audio_track": "A1"}));
    k.ok("person", "subtitle", json!({"op": "add", "text": "t", "at": 0, "dur": 1}));
    let set = json!({"kind": "audio_only", "audio": "pcm24", "audio_tracks": "main_and_tracks", "sidecar": "srt"});
    let j = k.ok("person", "render", json!({"op": "add", "path": k.dir.join("film.wav"), "settings": set, "start": false}))["job"].clone();
    let id: Id = j.as_str().unwrap()[4..].parse().unwrap();
    k.ok("person", "render", json!({"op": "start", "job": j}));
    let o = k.rendered(&j);
    assert_eq!(o["state"], "done", "{o}");
    let made: Vec<String> = std::fs::read_dir(&k.dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    let mut named: Vec<String> = pn_commands::tools::jobs_replace(&k.app, &[id]).0.iter().map(|f| f.0.file_name().unwrap().to_string_lossy().into_owned()).collect();
    let mut want = made.clone();
    (named.sort(), want.sort());
    assert!(named == want && want.len() >= 3, "named {named:?}, made {made:?}");
    // pictures with numbers
    let l: Vec<PathBuf> = (0..9).map(|i| k.file(&format!("shot.{i:06}.png"))).chain([k.file("film.mov")]).collect();
    let said = rights::listed(&l);
    assert!(said.len() == 2 && said.iter().any(|x| x.1 == 9 && x.0.ends_with("shot.[000000-000008].png")), "{said:?}");
}
/// What the person has said of their own job holds on a control, as before; an agent's hand in it takes the word away.
#[test]
fn a_job_has_its_maker() {
    let k = kit("maker");
    let f = k.file("mine.wav");
    let j = k.ok("person", "render", json!({"op": "add", "path": k.dir.join("new.wav"), "settings": SOUND(), "start": false}))["job"].clone();
    let set = |who: &str, v: Value| k.ok(who, "param_set", json!({"target": j, "values": v}));
    set("person", json!({"collision": "replace", "file_name": "mine"}));
    k.ok("person", "device", json!({"op": "midi_map", "control": "midi:Pad/note/1/36", "command": "render", "args": {"op": "start"}}));
    // (until what was begun has ended)
    let go = || {
        k.press(&mut OnEdit);
        let end = Instant::now() + Duration::from_secs(60);
        while k.app.engine.exporter.list().iter().any(|x| x.live()) {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(10))
        }
    };
    // an agent has changed what the person made of it
    set("agent:robot", json!({"file_name": "mine", "audio": "pcm16"}));
    go();
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "keep");
    // (the person's hand in it afterwards is no word about the file)
    set("person", json!({"audio": "pcm24"}));
    go();
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "keep");
    // nor is its name, when that has the name of the timeline in it, which an agent gives
    set("person", json!({"collision": "ask", "file_name": "{timeline}"}));
    set("person", json!({"collision": "replace"}));
    k.ok("agent:robot", "timeline", json!({"op": "rename", "timeline": format!("timeline:{}", k.app.project().active_sequence), "name": "mine"}));
    go();
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "keep");
    // by saying it again it is
    set("person", json!({"collision": "ask"}));
    set("person", json!({"collision": "replace"}));
    go();
    assert_eq!(k.rendered(&j)["state"], "done");
    assert!(std::fs::read(&f).unwrap().starts_with(b"RIFF"), "the person's own control does what it did before");
}

/// What is being made is ended by whoever has begun it, and by the person: recordings, runs, scripts.
#[test]
fn nobody_takes_away_what_others_are_making() {
    let k = kit("making");
    let start = json!({"op": "start", "track": "A1", "at": "1s", "preroll": 0, "count": 0});
    k.ok("person", "audio_record", start.clone());
    for op in ["cancel", "stop"] {
        let e = k.by("agent:robot", "audio_record", json!({"op": op})).unwrap_err();
        assert!(e.contains("begun by the person") && k.app.engine.voice.busy(), "{op}: {e}");
    }
    k.ok("person", "audio_record", json!({"op": "cancel"}));
    k.app.allow("record").unwrap();
    k.ok("agent:robot", "audio_record", start.clone());
    assert!(k.by("agent:boss", "audio_record", json!({"op": "cancel"})).unwrap_err().contains("begun by robot"));
    k.ok("agent:robot", "audio_record", json!({"op": "cancel"}));
    k.ok("agent:robot", "audio_record", start);
    k.ok("person", "audio_record", json!({"op": "cancel"}));
    let recipe = json!({"recipe": 1, "id": "two", "version": "1", "name": {"en": "Two", "zh": ""}, "about": {"en": "", "zh": ""}, "params": [], "steps": [{"id": "m", "about": "", "tool": "marker", "args": {"op": "add", "at": 0}}, {"id": "n", "about": "", "tool": "marker", "args": {"op": "add", "at": 1}}]});
    k.ok("person", "recipe", json!({"op": "save", "recipe": recipe}));
    let run = k.ok("person", "recipe", json!({"op": "start", "id": "two"}))["run"].clone();
    assert!(k.by("agent:robot", "recipe", json!({"op": "stop", "run": run})).unwrap_err().contains("theirs to end"));
    k.ok("person", "recipe", json!({"op": "stop", "run": run}));
}

// ------------------------------------------------------------------ hooks
/// The person gives a hook of an agent more time: they have not read what it runs by that.
#[test]
fn a_hand_in_a_hook_is_no_review() {
    let k = kit("hand");
    k.ok("agent:robot", "hook", json!({"op": "set", "name": "tell", "kind": "webhook", "url": "http://localhost:1/x"}));
    let runs = || k.ok("person", "hook", json!({"op": "list"}))["hooks"][0]["runs"].clone();
    k.ok("person", "hook", json!({"op": "set", "name": "tell", "timeout": 20}));
    assert_eq!(runs(), false);
    k.ok("person", "hook", json!({"op": "review", "name": "tell"}));
    k.ok("person", "hook", json!({"op": "set", "name": "tell", "timeout": 30}));
    assert_eq!(runs(), true, "what they have read, and change themselves");
    k.app.allow("replace").unwrap();
    k.ok("agent:robot", "hook", json!({"op": "set", "name": "tell", "timeout": 10}));
    assert_eq!(runs(), false);
}
/// A hook finds what lies beside it, and a program that macOS loads runs where it lies.
#[test]
fn a_hook_knows_where_it_lies() {
    use std::os::unix::fs::PermissionsExt;
    let k = kit("hook");
    let out = k.dir.join("out");
    let f = k.dir.join("up.sh");
    std::fs::write(&f, format!("#!/bin/sh\necho \"$POUNCE_SCRIPT $0\" > '{}'\n", out.display())).unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
    for (n, p) in [("script", f.clone()), ("program", "/usr/bin/true".into())] {
        k.ok("person", "hook", json!({"op": "set", "name": n, "kind": "script", "path": p}));
        let r = k.ok("person", "hook", json!({"op": "test", "name": n}));
        assert_eq!(r["ok"], true, "{n}: {r}");
    }
    let said = std::fs::read_to_string(&out).unwrap();
    assert!(said.starts_with(&*f.to_string_lossy()) && !said.trim().ends_with(&*f.to_string_lossy()), "{said}");
    assert_eq!(std::path::Path::new(said.trim().rsplit(' ').next().unwrap()).parent(), f.parent(), "what lies beside it is found");
    let left: Vec<_> = std::fs::read_dir(&k.dir).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left.len(), 2, "nothing of it is left: {left:?}");
}
