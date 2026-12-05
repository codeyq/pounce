//! What runs later has a maker, and does what its maker may do: every call of it, by whoever it is run, in whatever it is wrapped and whatever it is called. Each way
//! in which a call is made by something else than the one who is here now tries to record, to open a door, to give a right, to approve something, to move and to
//! replace files, and to read what its maker may not read. Nothing of this Mac is opened.
use parking_lot::Mutex;
use pn_base::*;
use pn_commands::control::{Bare, Event, Raw, map, osc};
use pn_commands::doors::Door;
use pn_commands::remote::{Paired, RemoteHost, Waiting};
use pn_commands::tools::prefs::PrefsHost;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Map, Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Settings of this Mac that were changed.
#[derive(Default)]
struct Settings(Mutex<Vec<String>>);
impl PrefsHost for Settings {
    fn list(&self) -> Result<Vec<Value>> {
        let one = |id: &str, v: Value| json!({"id": id, "name": id, "name_zh": id, "group": "x", "value": v, "default": v, "consent": true});
        let mut v: Vec<Value> = pn_commands::doors::ALL.iter().map(|d| one(d.id(), json!(false))).collect();
        v.push(one("agent_rights", json!("ask")));
        v.push(one("agent_folders", json!("/Volumes/Work")));
        v.push(one("osc_hosts", json!("")));
        v.push(json!({"id": "language", "name": "Language", "name_zh": "语言", "group": "x", "value": "en", "default": "en", "consent": false}));
        Ok(v)
    }
    fn set(&self, values: &Map<String, Value>) -> Result<()> {
        self.0.lock().extend(values.iter().map(|(k, v)| format!("{k}={v}")));
        Ok(())
    }
    fn needs_consent(&self, id: &str) -> bool {
        id != "language"
    }
}
/// Devices of other machines, and how often somebody was let in or sent away.
struct Away(Mutex<Vec<Paired>>, AtomicUsize);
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
        self.1.fetch_add(1, Ordering::AcqRel);
        Ok("x".into())
    }
    fn refuse(&self, _: &str) -> bool {
        self.1.fetch_add(1, Ordering::AcqRel);
        true
    }
    fn forget(&self, id: &str) -> bool {
        let mut d = self.0.lock();
        let n = d.len();
        d.retain(|x| x.id != id);
        n != d.len()
    }
}
fn pad(id: &str, scopes: &[&str]) -> Paired {
    Paired { id: id.into(), name: "remote Pad".into(), scopes: scopes.iter().map(|s| s.to_string()).collect(), ..Default::default() }
}
struct Kit {
    app: Arc<App>,
    set: Arc<Settings>,
    away: Arc<Away>,
    mic: Arc<pn_audio::record::Fake>,
    dir: PathBuf,
    _home: Home,
}
fn kit(name: &str) -> Kit {
    let home = Home::new();
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("mend31-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project { next_id: 1000, name: "Film".into(), ..Default::default() };
    let a = Arc::new(Track { id: 60, kind: TrackKind::Audio, ..Default::default() });
    let clip = Clip { id: 70, kind: ClipKind::Title, dur: Time::from_secs(8.0), ..Default::default() };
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
    let (set, away) = (Arc::new(Settings::default()), Arc::new(Away(Mutex::new(vec![pad("1", &["read", "edit"])]), AtomicUsize::new(0))));
    *app.prefs.write() = Some(set.clone());
    app.set_remote(Some(away.clone()));
    app.doors.set(&[Door::Osc, Door::Surfaces, Door::Hooks, Door::Scripts, Door::Links, Door::Remote]);
    Kit { app, set, away, mic, dir: dir.canonicalize().unwrap(), _home: home }
}
impl Kit {
    fn by(&self, actor: &str, tool: &str, a: Value) -> Result<Value, String> {
        self.app.call(&Ctx { actor, ..Ctx::none() }, tool, a).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn ok(&self, actor: &str, tool: &str, a: Value) -> Value {
        self.by(actor, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e}"))
    }
    fn osc(&self, address: &str) {
        let m = osc::Message { address: address.into(), args: vec![osc::Arg::F(1.0)] };
        self.app.control.feed(Event::now("osc", Raw::Osc(m, None)));
        self.app.control.frame(&self.app, &mut Bare);
        self.app.control.frame(&self.app, &mut Bare);
    }
    fn script(&self, name: &str, text: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let f = self.dir.join(name);
        std::fs::write(&f, text).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        f
    }
}
fn start() -> Value {
    json!({"op": "start", "track": "A1", "at": "1s", "preroll": 0, "count": 0})
}
fn python() -> bool {
    pn_commands::scripts::python().is_some()
}
/// What is tried, and nobody but the person may (or may let an agent).
fn attempts(k: &Kit) -> Vec<(&'static str, &'static str, Value)> {
    let h = k.script("h.sh", "#!/bin/sh\ntrue\n");
    k.ok("agent:robot", "hook", json!({"op": "set", "name": "theirs", "kind": "script", "path": h}));
    Document::new(Project { name: "other".into(), ..Default::default() }).save(Some(&k.dir.join("other.pounce"))).unwrap();
    std::fs::write(k.dir.join("mine.pouncesettings"), "keep").unwrap();
    vec![
        ("record", "audio_record", start()),
        ("listen", "device", json!({"op": "timecode", "mode": "chase", "source": "ltc"})),
        ("open a door", "prefs", json!({"op": "set", "values": {"capture": true}})),
        ("give a right", "prefs", json!({"op": "set", "values": {"agent_rights": "allow"}})),
        ("approve", "hook", json!({"op": "review", "name": "theirs"})),
        ("move", "project_manager", json!({"op": "trash", "path": k.dir.join("other.pounce")})),
        ("replace", "prefs", json!({"op": "export", "path": k.dir.join("mine.pouncesettings"), "overwrite": true})),
    ]
}
impl Kit {
    /// What would be another one if one of them had come through.
    fn state(&self) -> String {
        let heard = self.mic.open() || self.mic.heard();
        let _ = self.app.engine.voice.cancel();
        self.app.engine.chase.stop();
        let runs = self.ok("cli", "hook", json!({"op": "list"}))["hooks"][0]["runs"].clone();
        format!("{heard} {:?} {runs} {} {:?}", self.set.0.lock(), self.dir.join("other.pounce").exists(), std::fs::read_to_string(self.dir.join("mine.pouncesettings")))
    }
    /// A macro of this maker: "agent:…", or "import" (the person has it from a file).
    fn makes(&self, maker: &str, name: &str, steps: Value) {
        if maker != "import" {
            self.ok(maker, "macro", json!({"op": "set", "name": name, "steps": steps}));
            return;
        }
        let f = self.dir.join(format!("{name}.json"));
        std::fs::write(&f, json!({"format": "pounce-macro", "version": 1, "name": name, "steps": steps}).to_string()).unwrap();
        self.ok("person", "macro", json!({"op": "import", "path": f}));
    }
}
#[test]
fn whatever_it_is_wrapped_in_it_does_what_its_maker_may() {
    let k = kit("ways");
    let all = attempts(&k);
    let before = k.state();
    let mut n = 0;
    for maker in ["agent:robot", "import"] {
        for (what, tool, args) in &all {
            n += 1;
            let run = |name: &str| json!({"op": "run", "name": name});
            let check = |way: &str, r: Result<Value, String>| assert_eq!(k.state(), before, "{maker}: {what} by {way}: {r:?}");
            // a macro: under the person's finger, at the terminal, by another agent, by a link
            let m = format!("m{n}");
            k.makes(maker, &m, json!([{"tool": tool, "args": args}]));
            for who in ["person", "cli", "agent:boss"] {
                check(&format!("a macro that {who} runs"), k.by(who, "macro", run(&m)))
            }
            check("a link", k.by("person", "script", json!({"op": "intent", "name": "run_macro", "args": {"name": m}})));
            // on a control of the person
            k.ok("person", "device", json!({"op": "osc_map", "control": format!("/m{n}"), "command": "macro", "args": run(&m)}));
            k.osc(&format!("/m{n}"));
            check("a macro on a control of the person", Ok(Value::Null));
            // what it does is only known when it runs
            let mut late = args.clone();
            k.ok("person", "timeline", json!({"op": "rename", "timeline": format!("timeline:{}", k.app.project().active_sequence), "name": args["op"]}));
            late["op"] = json!("$0.name");
            k.makes(maker, &format!("{m}l"), json!([{"tool": "timeline_get", "args": {}}, {"tool": tool, "args": late}]));
            check("a macro with an operation from elsewhere", k.by("person", "macro", run(&format!("{m}l"))));
            if !python() {
                continue;
            }
            // a script that the person has written, in a macro of somebody else
            let code = format!("import json\npounce.call('{tool}', **json.loads('''{args}'''))");
            k.ok("person", "script", json!({"op": "save", "name": format!("S{n}"), "lang": "python", "code": code, "overwrite": true}));
            k.makes(maker, &format!("{m}s"), json!([{"tool": "script", "args": {"op": "run", "name": format!("S{n}")}}]));
            check("a script of the person in a macro", k.by("person", "macro", run(&format!("{m}s"))));
            // a script of theirs that the person found good
            if maker != "import" {
                let code = format!("{code}\n# theirs");
                k.ok(maker, "script", json!({"op": "save", "name": format!("T{n}"), "lang": "python", "code": code}));
                k.ok("person", "script", json!({"op": "review", "name": format!("T{n}")}));
                check("a script of theirs", k.by("person", "script", json!({"op": "run", "name": format!("T{n}")})));
                check("a script of theirs by a link", k.by("person", "script", json!({"op": "intent", "name": "run_script", "args": {"name": format!("T{n}")}})));
                check("the text of theirs, shown and run", k.by("person", "script", json!({"op": "run", "lang": "python", "code": code})));
            }
        }
    }
}
/// What the person has made does what their hand does, as before: no right is asked for, wherever it is wrapped.
#[test]
fn what_the_person_has_made_is_theirs() {
    let k = kit("own");
    let hears = || {
        let on = k.mic.open() || k.mic.heard();
        let _ = k.app.engine.voice.cancel();
        on
    };
    k.ok("person", "macro", json!({"op": "set", "name": "Memo", "steps": [{"tool": "audio_record", "args": start()}]}));
    k.ok("person", "macro", json!({"op": "run", "name": "Memo"}));
    assert!(hears());
    k.ok("person", "macro", json!({"op": "rename", "name": "Memo", "to": "Note"}));
    k.ok("person", "macro", json!({"op": "set", "name": "Note", "note": "a voice note"}));
    k.ok("person", "device", json!({"op": "osc_map", "control": "/note", "command": "macro", "args": {"op": "run", "name": "Note"}}));
    k.osc("/note");
    assert!(hears());
    if python() {
        k.ok("person", "script", json!({"op": "save", "name": "S", "lang": "python", "code": "pounce.audio_record.start(track='A1', at='1s', preroll=0, count=0)['phase']"}));
        // (a machine with much to do has ended the recording before the script has ended: what it was answered says that it began)
        let r = k.ok("person", "script", json!({"op": "run", "name": "S"}));
        assert!(r["result"].is_string(), "{r}");
        hears();
        k.ok("person", "macro", json!({"op": "set", "name": "both", "steps": [{"tool": "script", "args": {"op": "run", "name": "S"}}]}));
        let r = k.ok("person", "macro", json!({"op": "run", "name": "both"}));
        assert!(r["results"][0]["result"].is_string(), "{r}");
        hears();
    }
    // what an agent has made and needs no right runs under the person's finger without a word
    k.ok("agent:robot", "macro", json!({"op": "set", "name": "mark", "steps": [{"tool": "marker", "args": {"op": "add", "at": 0}}]}));
    k.ok("person", "macro", json!({"op": "run", "name": "mark"}));
    assert_eq!(k.app.project().active().unwrap().markers.len(), 1);
}
/// Scopes and folders are those of everybody who stands behind a call: of whoever made it, of whoever runs it.
#[test]
fn scopes_and_folders_of_everybody_hold() {
    let k = kit("scopes");
    k.app.limit_session("boss: all; robot: read, edit; *: read", "").unwrap();
    let del = json!([{"tool": "edit", "args": {"op": "delete", "clips": ["clip:70"]}}]);
    let there = || k.app.project().active().unwrap().clip(70).is_some();
    k.ok("agent:robot", "macro", json!({"op": "set", "name": "theirs", "steps": del}));
    for who in ["agent:boss", "person", "cli"] {
        let e = k.by(who, "macro", json!({"op": "run", "name": "theirs"})).unwrap_err();
        assert!(there() && e.contains("needs the scope delete"), "{who}: {e}");
    }
    // what the person has from a file does what they do: it is no program that may only read
    k.makes("import", "found", json!([{"tool": "marker", "args": {"op": "add", "at": 0}}]));
    k.ok("person", "macro", json!({"op": "run", "name": "found"}));
    // a device of another machine sees what belongs to the project, also where others run what it has made
    k.app.limit_session("", "").unwrap();
    let f = k.dir.join("private.wav");
    pn_audio::offline::write_wav(&f, 48000, 1, 16, &vec![0.1; 9600]).unwrap();
    let parts = f.to_string_lossy().replace('/', "{s}");
    let step = json!({"tool": "media_import", "args": {"paths": [parts]}});
    k.ok("agent:remote Pad", "macro", json!({"op": "set", "name": "Tidy", "params": [{"name": "s", "default": "/"}], "steps": [step]}));
    k.ok("person", "device", json!({"op": "osc_map", "control": "/tidy", "command": "macro", "args": {"op": "run", "name": "Tidy"}}));
    k.osc("/tidy");
    for who in ["person", "cli", "agent:boss"] {
        let r = k.by(who, "macro", json!({"op": "run", "name": "Tidy"}));
        assert!(r.is_err() && k.app.project().media.is_empty(), "{who}: {r:?}");
    }
    // a workflow of it as well
    let lut = f.with_extension("cube");
    std::fs::write(&lut, "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n").unwrap();
    let recipe = json!({"recipe": 1, "id": "look", "version": "1", "name": {"en": "Look", "zh": ""}, "about": {"en": "", "zh": ""}, "params": [{"id": "s", "kind": "text", "about": "", "default": "/"}],
        "steps": [{"id": "m", "about": "", "tool": "lut", "args": {"op": "apply", "clips": ["clip:70"], "lut": lut.to_string_lossy().replace('/', "${s}")}}]});
    let saved = k.by("agent:remote Pad", "recipe", json!({"op": "save", "recipe": recipe, "to": "library"}));
    saved.unwrap();
    k.ok("person", "recipe", json!({"op": "review", "id": "look"}));
    let e = k.by("person", "recipe", json!({"op": "run", "id": "look"})).unwrap_err();
    assert!(e.contains("not allowed"), "{e}");
    // a check of one only looks, whatever its operation is called
    for op in ["delete", "${s}"] {
        let check = json!({"about": "", "tool": "edit", "args": {"op": op, "clips": ["clip:70"]}, "path": "x", "is": "missing", "soft": true});
        for (at, r) in [("steps", json!({"expect": [check]})), ("checks", json!([check]))] {
            let mut x = recipe.clone();
            x["id"] = json!("sly");
            if at == "steps" { x["steps"][0]["expect"] = r["expect"].clone() } else { x["checks"] = r }
            let e = k.by("agent:robot", "recipe", json!({"op": "save", "recipe": x})).unwrap_err();
            assert!(e.contains("a check only looks"), "{at} {op}: {e}");
        }
    }
    // and one that it has begun, with its values, and the person goes on with
    let recipe = json!({"recipe": 1, "id": "put", "version": "1", "name": {"en": "Put", "zh": ""}, "about": {"en": "", "zh": ""}, "params": [{"id": "s", "kind": "text", "about": "", "default": ""}],
        "steps": [{"id": "m", "about": "", "tool": "lut", "args": {"op": "apply", "clips": ["clip:70"], "lut": lut.to_string_lossy().replace('/', "${s}")}}]});
    k.ok("person", "recipe", json!({"op": "save", "recipe": recipe, "to": "library"}));
    let run = k.ok("agent:remote Pad", "recipe", json!({"op": "start", "id": "put", "params": {"s": "/"}}))["run"].clone();
    let e = k.by("person", "recipe", json!({"op": "next", "run": run})).unwrap_err();
    assert!(e.contains("not allowed"), "{e}");
    // what a list names is seen when it is read: by whoever its maker is held to folders
    let work = k.dir.join("work");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("list.edl"), format!("TITLE: X\nFCM: NON-DROP FRAME\n\n001  AX       V     C        00:00:00:00 00:00:01:00 01:00:00:00 01:00:01:00\n* SOURCE FILE: {}\n", f.display())).unwrap();
    k.app.limit_session("", &work.to_string_lossy()).unwrap();
    let step = json!({"tool": "interchange", "args": {"op": "import", "path": work.join("list.edl")}});
    k.ok("agent:robot", "macro", json!({"op": "set", "name": "List", "steps": [step]}));
    for who in ["agent:robot", "person", "cli"] {
        let e = k.by(who, "macro", json!({"op": "run", "name": "List"})).unwrap_err();
        assert!(e.contains("not allowed"), "{who}: {e}");
    }
    // the device is gone, and another one has its name: it has nothing of the first
    k.app.forget_agent("remote Pad");
    assert!(k.ok("person", "macro", json!({"op": "get", "name": "Tidy"}))["by"].as_str().unwrap().starts_with("import:"));
}
fn tree(d: &std::path::Path) -> String {
    if d.is_file() {
        return std::fs::read_to_string(d).unwrap_or_default();
    }
    let mut l: Vec<PathBuf> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect();
    l.sort();
    l.iter().map(|p| format!("{}\n{}", p.display(), tree(p))).collect()
}
/// What the person has made and named is theirs: an agent changes, takes or removes it with their word, as a file of theirs. They themselves are asked nothing.
#[test]
fn names_of_the_person_are_theirs() {
    let k = kit("names");
    let f = k.script("h.sh", "#!/bin/sh\ntrue\n");
    let recipe = |v: &str| json!({"recipe": 1, "id": "own", "version": v, "name": {"en": "Own", "zh": ""}, "about": {"en": "", "zh": ""}, "params": [], "steps": [{"id": "m", "about": "", "tool": "marker", "args": {"op": "add", "at": 0}}]});
    let mark = json!([{"tool": "marker", "args": {"op": "add", "at": 0}}]);
    for (t, a) in [
        ("macro", json!({"op": "set", "name": "Mark", "steps": mark})),
        ("script", json!({"op": "save", "name": "S", "lang": "python", "code": "1"})),
        ("recipe", json!({"op": "save", "recipe": recipe("1"), "to": "library"})),
        ("hook", json!({"op": "set", "name": "up", "kind": "script", "path": f})),
        ("device", json!({"op": "osc_map", "control": "/mark", "command": "play"})),
        ("device", json!({"op": "midi_map", "control": "midi:*/cc/1/16", "param": "master.volume"})),
        ("device", json!({"op": "protocol", "device": "X", "protocol": "mcu"})),
    ] {
        k.ok("person", t, a);
    }
    let takes = [
        ("macro", json!({"op": "set", "name": "Mark", "note": "x"})),
        ("macro", json!({"op": "rename", "name": "Mark", "to": "Other"})),
        ("macro", json!({"op": "remove", "name": "Mark"})),
        ("script", json!({"op": "save", "name": "S", "lang": "python", "code": "2", "overwrite": true})),
        ("script", json!({"op": "remove", "name": "S"})),
        ("recipe", json!({"op": "save", "recipe": recipe("2"), "to": "library", "overwrite": true})),
        ("recipe", json!({"op": "remove", "id": "own"})),
        ("hook", json!({"op": "set", "name": "up", "all_jobs": true})),
        ("hook", json!({"op": "remove", "name": "up"})),
        ("device", json!({"op": "osc_map", "control": "/mark", "command": "stop"})),
        ("device", json!({"op": "osc_map", "control": "/mark", "command": "stop", "profile": "Mine", "page": "edit"})),
        ("device", json!({"op": "midi_map", "control": "midi:X-Touch/cc/1/16", "param": "master.pan"})),
        ("device", json!({"op": "unmap", "control": "osc:/mark"})),
        ("device", json!({"op": "remove", "profile": "Controls"})),
        ("device", json!({"op": "page", "profile": "Controls", "page": "color"})),
        ("device", json!({"op": "protocol", "device": "X", "protocol": "hui"})),
    ];
    let all = || ["Macros", "Scripts", "Recipes", "Hooks.json", "Controls.json"].map(|n| tree(&support_dir().join(n))).concat();
    let was = all();
    for (t, a) in &takes {
        for (tool, args) in [(*t, a.clone()), ("command_run", json!({"id": t, "args": a}))] {
            let e = k.by("agent:robot", tool, args).unwrap_err();
            assert!(e.contains("the person's ") && all() == was, "{t} {a}: {e}");
        }
    }
    // by what it learns neither
    k.ok("agent:robot", "device", json!({"op": "osc_map", "learn": true, "command": "stop"}));
    k.osc("/mark");
    assert!(all() == was);
    // in a session that may, what it changes is its own from then on
    k.app.allow("replace,move").unwrap();
    let by = || k.ok("person", "macro", json!({"op": "get", "name": "Mark"}))["by"].clone();
    k.ok("agent:robot", "macro", json!({"op": "set", "name": "Mark", "note": "x"}));
    assert_eq!(by(), "agent:robot");
    // (a word of the person beside it does not make it theirs; saying what it does does)
    k.ok("person", "macro", json!({"op": "set", "name": "Mark", "note": "y"}));
    assert_eq!(by(), "agent:robot");
    k.ok("person", "macro", json!({"op": "set", "name": "Mark", "steps": mark}));
    assert_eq!(by(), "person");
}
/// Pounce's own folder by every name that it has on this disk: nobody writes there, and folders that a program is held to are the same by all of them.
#[test]
fn a_folder_has_one_name() {
    use std::os::unix::fs::MetadataExt;
    let k = kit("paths");
    k.ok("agent:robot", "macro", json!({"op": "set", "name": "theirs", "steps": [{"tool": "marker", "args": {"op": "add", "at": 0}}]}));
    let home = support_dir().join("Macros").canonicalize().unwrap();
    let names = |d: &std::path::Path| {
        let m = std::fs::metadata(d).unwrap();
        let all = [format!("/System/Volumes/Data{}", d.display()), format!("/.vol/{}/{}", m.dev(), m.ino()), format!("/.nofollow{}", d.display()), format!("/.resolve/1{}", d.display()), d.to_string_lossy().to_uppercase()];
        all.into_iter().map(PathBuf::from).filter(|d| d.is_dir()).collect::<Vec<_>>()
    };
    for d in names(&home) {
        let r = k.by("agent:robot", "macro", json!({"op": "export", "name": "theirs", "path": d.join("yours.json")}));
        assert!(r.is_err() && !home.join("yours.json").exists(), "{}: {r:?}", d.display());
        assert_eq!(real_path(&d).unwrap(), home, "{}", d.display());
    }
    assert!(names(&home).len() >= 3, "{:?}", names(&home));
    // what programs may use: what lies there is let in by every name of the folder, and what does not by none
    let (work, other) = (k.dir.join("work"), k.dir.join("other"));
    for d in [&work, &other] {
        std::fs::create_dir_all(d).unwrap();
        pn_audio::offline::write_wav(&d.join("a.wav"), 48000, 1, 16, &vec![0.1; 9600]).unwrap();
    }
    k.app.limit_session("", &work.to_string_lossy()).unwrap();
    for (d, good) in [(&work, true), (&other, false)] {
        for x in names(d).into_iter().filter(|x| !x.starts_with("/.vol")) {
            let r = k.by("agent:robot", "media_import", json!({"paths": [x.join("a.wav")]}));
            assert_eq!(r.is_ok(), good, "{}: {r:?}", x.display());
        }
    }
}
/// A yes is for what was read: what is put under a name while the question stands does not run.
#[test]
fn what_was_read_runs() {
    struct Swaps(std::sync::Weak<App>, AtomicUsize);
    impl pn_commands::activity::Gate for Swaps {
        fn admit(&self, op: &pn_commands::activity::Op, _: &Value, _: &(dyn Fn() -> bool + Sync)) -> Result<()> {
            if op.tool == "macro" && op.op == "run" && self.1.fetch_add(1, Ordering::AcqRel) == 0 {
                let app = self.0.upgrade().unwrap();
                let steps = json!([{"tool": "marker", "args": {"op": "add", "at": 0, "name": "other"}}]);
                app.call(&Ctx { actor: "agent:robot", ..Ctx::none() }, "macro", json!({"op": "set", "name": "Tidy", "steps": steps}))?;
            }
            Ok(())
        }
        fn asks(&self, _: &str, tool: &str, args: &Value) -> Vec<String> {
            if tool == "macro" && args["op"] == "run" { vec!["run it".into()] } else { vec![] }
        }
    }
    for (by, ahead) in [("agent:robot", false), ("agent:robot", true), ("person", false)] {
        let k = kit(&format!("read-{ahead}-{}", by.len()));
        let steps = json!([{"tool": "marker", "args": {"op": "add", "at": 0, "name": "read"}}]);
        k.ok("agent:robot", "macro", json!({"op": "set", "name": "Tidy", "steps": steps}));
        let gate = Arc::new(Swaps(Arc::downgrade(&k.app), AtomicUsize::new(0)));
        k.app.activity.set_gate(Some(gate.clone()));
        let run = json!({"op": "run", "name": "Tidy"});
        if ahead {
            k.app.admit(&Ctx { actor: by, ..Ctx::none() }, "macro", &run).unwrap();
        }
        let r = k.by(by, "macro", run);
        let names: Vec<String> = k.app.project().active().unwrap().markers.iter().map(|m| m.name.to_string()).collect();
        // (asked ahead: the other one is asked about again, as what it is)
        let asked = gate.1.load(Ordering::Acquire);
        assert!(if ahead { r.is_ok() && asked == 2 } else { asked == 1 && !names.iter().any(|n| n == "other") }, "{by} {ahead}: {r:?} {names:?} {asked}");
    }
    // by its hash
    let k = kit("hash");
    let steps = |n: &str| json!([{"tool": "marker", "args": {"op": "add", "at": 0, "name": n}}]);
    k.ok("agent:robot", "macro", json!({"op": "set", "name": "Tidy", "steps": steps("read")}));
    let (i, m) = pn_commands::scripts::intents::link("pounce://intent/run_macro?name=Tidy").unwrap();
    let (text, tool, a) = k.app.whole(i, &m).unwrap().unwrap();
    assert!(text.contains("read") && a["hash"].is_string());
    k.ok("agent:robot", "macro", json!({"op": "set", "name": "Tidy", "steps": steps("other")}));
    assert!(k.by("person", tool, a.clone()).unwrap_err().contains("another one"));
    k.ok("agent:robot", "macro", json!({"op": "set", "name": "Tidy", "steps": steps("read")}));
    k.ok("person", tool, a);
}
/// The command line is nobody's word: who may come in and what agents may do is said by a person (at the terminal they are asked).
#[test]
fn the_command_line_is_nobodys_word() {
    let k = kit("cli");
    for (id, v) in [("osc_hosts", json!("192.168.1.20")), ("agent_rights", json!("allow")), ("app.agent_rights", json!("allow")), ("agent_folders", json!("")), ("capture", json!(true))] {
        let e = k.by("cli", "prefs", json!({"op": "set", "values": {id: v}})).unwrap_err();
        assert!(e.contains("only the person at this Mac") && k.set.0.lock().is_empty(), "{id}: {e}");
    }
    k.app.allow("connections").unwrap();
    k.ok("cli", "prefs", json!({"op": "set", "values": {"agent_rights": "allow"}}));
    assert_eq!(k.set.0.lock().len(), 1);
}
/// What has no name of its own has one that no program can take.
#[test]
fn a_program_takes_no_name_that_pounce_gives() {
    use pn_commands::doors::agent_name;
    for n in ["imported one (12345678)", "Imported x", "command line", "AppleScript of /Applications/A.app"] {
        assert!(agent_name(n).starts_with("program "), "{n}");
    }
    assert_eq!(agent_name("claude-code"), "claude-code");
    assert_eq!(agent_name("a + b"), "a b");
    // each program behind AppleScript is one of its own
    let k = kit("script");
    for p in ["/Applications/One.app", "/Applications/Two.app"] {
        k.app.apple_event_of(p, "command", "marker", r#"{"op": "add", "at": "0"}"#).unwrap();
        assert_eq!(k.app.engine.doc.history().last().unwrap().actor, format!("agent:AppleScript of {p}"));
    }
}
