//! Scripts and intents (script-lang, script-os): Python of this Mac over the commands; what may run, and what may not.
use pn_base::*;
use pn_commands::doors::Door;
use pn_commands::scripts::{self, clients, intents};
use pn_commands::{App, Ctx, tools};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Kit {
    app: Arc<App>,
    dir: std::path::PathBuf,
    _home: Home,
}
fn kit(name: &str) -> Kit {
    let home = Home::new();
    let mut p = Project { next_id: 100, ..Default::default() };
    let mut m = MediaItem { id: 9, name: "take.mov".into(), path: "/none/take.mov".into(), offline: true, ..Default::default() };
    m.info.meta.insert("camera.model".into(), "NIKON Zf".into());
    p.media.insert(9, Arc::new(m));
    pn_commands::doors::with_all(); // what this version holds back is tested as if it were there
    let app = App::new(Engine::with(Document::new(p)));
    app.doors.set(&[Door::Scripts]);
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("scripts-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    Kit { app, dir, _home: home }
}
impl Kit {
    fn by(&self, actor: &str, a: Value) -> Result<Value> {
        self.app.call(&Ctx { actor, ..Ctx::none() }, "script", a).map(|o| o.json)
    }
    fn ok(&self, a: Value) -> Value {
        self.by("person", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}"))
    }
    fn no(&self, actor: &str, a: Value) -> String {
        format!("{:#}", self.by(actor, a.clone()).err().unwrap_or_else(|| panic!("{a} went through")))
    }
    fn py(&self, code: &str) -> Value {
        self.ok(json!({"op": "run", "lang": "python", "code": code}))
    }
}
fn here() -> bool {
    let there = scripts::python().is_some();
    if !there {
        skips::missing("python3")
    }
    there
}
/// Every command and every operation of the registry is in the client, under its own name, and in Python they are methods that can be called.
#[test]
fn the_clients_are_the_registry() {
    let k = kit("registry");
    let want: Vec<(String, Vec<String>)> = tools::all().iter().map(|t| (t.name.to_string(), t.ops.iter().map(|o| o.to_string()).collect())).collect();
    for text in [clients::python_body().to_string(), clients::javascript_body().to_string(), clients::python_file("/x"), clients::javascript_file("/x")] {
        let line = text.lines().find(|l| l.contains("TOOLS = ") && l.contains('{')).unwrap();
        let t: Value = serde_json::from_str(line[line.find('{').unwrap()..].trim_end_matches(';')).unwrap();
        assert_eq!(t.as_object().unwrap().len(), want.len());
        for (n, ops) in &want {
            assert_eq!(t[n], json!(ops), "{n}");
        }
    }
    if !here() {
        return;
    }
    // the object that a script has: each of them is there, and calls itself
    let r = k.py("import keyword\nmissing = []\nfor tool, ops in TOOLS.items():\n    t = getattr(pounce, tool, None)\n    if not callable(t):\n        missing.append(tool)\n    for op in ops:\n        m = getattr(t, op + '_' if keyword.iskeyword(op) else op, None)\n        if not callable(m):\n            missing.append(tool + '.' + op)\n[len(TOOLS), sum(len(o) for o in TOOLS.values()), missing]" .replace("TOOLS", "pounce_tools()").replace("missing = []", "missing = []\ndef pounce_tools():\n    import sys\n    return sys.modules['__main__'].TOOLS").as_str());
    assert_eq!(r["result"], json!([want.len(), want.iter().map(|w| w.1.len()).sum::<usize>(), []]), "{r}");
}
#[test]
fn python_calls_commands() {
    if !here() {
        return;
    }
    let k = kit("python");
    let r = k.py("pounce.timeline.create(name='A', rate='25')\nprint('made', 'A')\nfor i in range(3):\n    pounce.marker.add(at=str(i), name='m%d' % i)\nlen(pounce.marker.list()['markers'])");
    assert_eq!((&r["result"], &r["printed"], &r["calls"]), (&json!(3), &json!(["made A"]), &json!(5)), "{r}");
    // it is in the history, a step for each, and is undone as everything is
    let h = k.app.engine.doc.history();
    assert_eq!(h.iter().filter(|e| e.actor == "cli").count(), 4, "{h:?}");
    // a refusal is an exception, with its words
    let r = k.py("try:\n    pounce.timeline.activate(timeline='none of that name')\nexcept PounceError as e:\n    str(e)\n    words = str(e)\nwords");
    assert!(r["result"].as_str().unwrap().contains("none of that name"), "{r}");
    // what is not caught ends it: where, why, and what was called before
    let e = k.no("person", json!({"op": "run", "lang": "python", "code": "pounce.marker.add(at='4')\nx = 1\nprint('so far')\nraise ValueError('no luck')"}));
    assert!(e.contains("ValueError: no luck (line 4)") && e.contains("1 commands were called") && e.contains("so far"), "{e}");
    let e = k.no("person", json!({"op": "run", "lang": "python", "code": "x = 1\nif x\n  y = 2"}));
    assert!(e.contains("SyntaxError") && e.contains("line 2"), "{e}");
    // arguments
    let r = k.ok(json!({"op": "run", "lang": "python", "code": "args['n'] * 2", "args": {"n": 21}}));
    assert_eq!(r["result"], 42);
    assert_eq!(k.py("class X: pass\nX")["result"].as_str().map(|s| s.contains("class")), Some(true));
    // one in the library, and the examples
    k.ok(json!({"op": "save", "name": "count", "lang": "python", "code": "len(pounce.marker.list()['markers'])"}));
    assert_eq!(k.ok(json!({"op": "run", "name": "count"}))["result"], 4);
    assert!(k.no("person", json!({"op": "save", "name": "count", "lang": "python", "code": "1"})).contains("already"));
    let r = k.ok(json!({"op": "run", "name": "markers_to_text"}));
    assert!(r["printed"].as_array().unwrap().len() == 4 && r["printed"][1].as_str().unwrap().starts_with("01:00:01:00 m1") | r["printed"][1].as_str().unwrap().starts_with("00:00:01:00 m1"), "{r}");
    for _ in 0..2 {
        // (the second time there is nothing to do)
        k.ok(json!({"op": "run", "name": "rename_by_camera"}));
    }
    assert_eq!(k.app.project().media[&9].name, "NIKON Zf take.mov");
    let b = k.ok(json!({"op": "remove", "name": "count"}))["back"].clone();
    k.ok(b);
    assert_eq!(k.ok(json!({"op": "list"}))["scripts"][0]["name"], "count");
}
/// A script that does not end is ended: by its time, by whoever stops it, by whoever cancels, and when scripts are switched off.
#[test]
fn a_script_is_ended() {
    if !here() {
        return;
    }
    let k = kit("ends");
    let forever = "import time, os\nprint(os.getpid())\nwhile True:\n    time.sleep(0.01)";
    let t = Instant::now();
    let e = k.no("person", json!({"op": "run", "lang": "python", "code": forever, "timeout": 6}));
    assert!(e.contains("did not end within 6 s") && t.elapsed() < Duration::from_secs(20), "{e}");
    let pid: i32 = e.rsplit("It printed: ").next().unwrap().trim().trim_end_matches('.').parse().unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    while sys::process_alive(pid) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20))
    }
    assert!(!sys::process_alive(pid));
    for how in 0..3 {
        let app = k.app.clone();
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let c2 = cancel.clone();
        let h = sys::spawn("test", sys::Qos::Utility, move || {
            let cancelled = || c2.load(std::sync::atomic::Ordering::Relaxed);
            let c = Ctx { actor: "person", cancelled: &cancelled, progress: &|_, _| {} };
            let r = app.call(&c, "script", json!({"op": "run", "lang": "python", "code": "while True: pass", "timeout": 60})).map(|o| o.json).map_err(|e| format!("{e:#}"));
            assert!(r.is_err());
        });
        let end = Instant::now() + Duration::from_secs(20);
        while k.app.scripts.list().is_empty() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10))
        }
        assert!(k.app.doors.now().iter().any(|d| d.0 == Door::Scripts && d.1 == "script"), "the window says that one runs");
        let t = Instant::now();
        match how {
            0 => assert_eq!(k.ok(json!({"op": "stop"}))["stopped"], 1),
            1 => cancel.store(true, std::sync::atomic::Ordering::Relaxed),
            _ => k.app.doors.set(&[]),
        }
        h.join().unwrap();
        assert!(t.elapsed() < Duration::from_secs(6));
        k.app.doors.set(&[Door::Scripts]);
        assert!(k.app.scripts.list().is_empty());
    }
    // what it says is not without end
    let r = k.py("for i in range(40000):\n    print('x' * 100)");
    assert!(r["printed"].as_array().unwrap().len() < 12_000, "{}", r["printed"].as_array().unwrap().len());
    // one that calls itself is ended too
    k.ok(json!({"op": "save", "name": "deep", "lang": "python", "code": "pounce.script.run(name='deep')"}));
    let e = k.no("person", json!({"op": "run", "name": "deep"}));
    assert!(e.contains("deep"), "{e}");
}
/// Off by itself; what nobody has reviewed is not run for an agent or a program; and an agent's script is the agent: its rights, its name in the history.
#[test]
fn a_script_is_no_way_round() {
    let k = kit("rights");
    k.app.doors.set(&[]);
    for lang in ["python", "javascript"] {
        assert!(k.no("person", json!({"op": "run", "lang": lang, "code": "1"})).contains("off on this Mac"));
    }
    k.app.doors.set(&[Door::Scripts]);
    let code = "pounce.timeline.create(name='By a script')";
    for who in ["agent:robot", "cli"] {
        let e = k.no(who, json!({"op": "run", "lang": "python", "code": code}));
        assert!(e.contains("nobody has reviewed"), "{who}: {e}");
        assert!(k.no(who, json!({"op": "review", "lang": "python", "code": code})).contains("only the person"));
    }
    // kept by an agent: still nobody's word; through a batch, a wrapper, an intent: the same
    k.by("agent:robot", json!({"op": "save", "name": "mine", "lang": "python", "code": code})).unwrap();
    assert!(k.no("agent:robot", json!({"op": "run", "name": "mine"})).contains("nobody has reviewed"));
    let c = Ctx { actor: "agent:robot", ..Ctx::none() };
    assert!(k.app.call(&c, "command_run", json!({"id": "script", "args": {"op": "run", "name": "mine"}})).is_err());
    assert!(k.no("agent:robot", json!({"op": "intent", "name": "run_script", "args": {"name": "mine"}})).contains("nobody has reviewed"));
    let l = tools::script::unread_scripts("script", &json!({"op": "intent", "name": "run_script", "args": {"name": "mine"}}));
    assert!(l.len() == 1 && l[0].code == code, "the window is told what to ask about");
    assert_eq!(k.app.engine.doc.history().len(), 1, "nothing was done");
    if !here() {
        return;
    }
    k.ok(json!({"op": "review", "name": "mine"}));
    k.app.set_limits("robot: read", "").unwrap();
    let e = k.no("agent:robot", json!({"op": "run", "name": "mine"}));
    assert!(e.contains("not allowed"), "{e}");
    assert_eq!(k.app.engine.doc.history().len(), 1, "nothing was done");
    k.app.set_limits("robot: read, edit, render, files, delete", "").unwrap();
    k.by("agent:robot", json!({"op": "run", "name": "mine"})).unwrap();
    assert_eq!(k.app.engine.doc.history().last().unwrap().actor, "agent:robot");
    // a script of any name is a script, and takes nothing that was reviewed away
    for n in ["Reviewed", "Reviewed scripts", "../Reviewed scripts"] {
        k.by("agent:robot", json!({"op": "save", "name": n, "lang": "python", "code": "1", "overwrite": true})).unwrap();
    }
    k.by("agent:robot", json!({"op": "run", "name": "mine"})).unwrap();
    // another text is another script
    k.by("agent:robot", json!({"op": "save", "name": "mine", "lang": "python", "code": "print(1)", "overwrite": true})).unwrap();
    assert!(k.no("agent:robot", json!({"op": "run", "name": "mine"})).contains("nobody has reviewed"));
    // a rehearsal runs nothing
    let o = k.by("agent:robot", json!({"op": "run", "name": "mine", "dry_run": true})).unwrap();
    assert!(o["dry_run"] == true && o["reviewed"] == false);
    assert!(k.no("person", json!({"op": "run", "lang": "python", "code": "pounce.script.stop()"})).contains("cannot stop"));
}
/// A program outside of Pounce: the file is Python, and says who it is.
#[test]
fn the_client_file_is_written() {
    let k = kit("client");
    let f = k.dir.join("pounce.py");
    let o = k.ok(json!({"op": "client", "lang": "python", "path": f}));
    assert_eq!(o["commands"], tools::all().len());
    assert!(k.no("person", json!({"op": "client", "lang": "python", "path": f})).contains("xist"));
    let j = k.dir.join("pounce.js");
    k.ok(json!({"op": "client", "lang": "javascript", "path": j}));
    if let Some(p) = scripts::python() {
        let o = std::process::Command::new(p).args(["-I", "-c", "import ast,sys; ast.parse(open(sys.argv[1]).read())"]).arg(&f).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    }
}
/// The harness of intents: each does what its command does, with the same answer, for whoever asks; a link is read and nothing is done by reading it.
#[test]
fn intents_do_what_they_say() {
    let k = kit("intents");
    k.app.call(&Ctx::none(), "timeline", json!({"op": "create", "name": "A", "rate": "25"})).unwrap();
    k.app.call(&Ctx::none(), "place", json!({"source": {"kind": "generator", "generator": pn_model::schemas::GENERATORS[0].id, "duration": "4"}, "mode": "append"})).unwrap();
    let l = k.ok(json!({"op": "intents"}));
    assert_eq!(l["intents"].as_array().unwrap().len(), intents::ALL.len());
    let go = |name: &str, a: Value| k.ok(json!({"op": "intent", "name": name, "args": a}));
    go("go_to", json!({"time": "2"}));
    assert_eq!(k.app.engine.playback.position(), Time::from_secs(2.0));
    go("play", json!({}));
    assert!(k.app.engine.playback.is_playing());
    go("stop", json!({}));
    assert!(!k.app.engine.playback.is_playing());
    go("add_marker", json!({"name": "here", "time": "1"}));
    assert_eq!(k.app.project().active().unwrap().markers[0].name, "here");
    assert_eq!(go("state", json!({}))["answer"]["app"], "Pounce");
    let film = k.dir.join("film.pounce");
    k.app.call(&Ctx::none(), "project", json!({"op": "save_as", "path": film})).unwrap();
    k.app.call(&Ctx::none(), "macro", json!({"op": "set", "name": "two", "steps": [{"tool": "marker", "args": {"op": "add", "at": "3"}}]})).unwrap();
    go("run_macro", json!({"name": "two"}));
    assert_eq!(k.app.project().active().unwrap().markers.len(), 2);
    go("save_project", json!({}));
    go("open_project", json!({"path": film}));
    assert_eq!(k.app.project().active().unwrap().markers.len(), 2);
    let o = k.ok(json!({"op": "intent", "name": "add_marker", "args": {}, "dry_run": true}));
    assert!(o["dry_run"] == true && k.app.project().active().unwrap().markers.len() == 2);
    for (n, a, words) in [("quit", json!({}), "no intent"), ("go_to", json!({}), "needs time"), ("play", json!({"fast": "yes"}), "no 'fast'"), ("open_project", json!({"path": "film"}), "root of the disk"), ("go_to", json!({"time": 3}), "a text")] {
        let e = k.no("person", json!({"op": "intent", "name": n, "args": a}));
        assert!(e.contains(words), "{e}");
    }
    // links and AppleScript are off until the person has switched them on
    assert!(format!("{:#}", k.app.link("pounce://intent/play").err().unwrap()).contains("off on this Mac"));
    assert!(format!("{:#}", k.app.apple_event("intent", "play", "").unwrap_err()).contains("off on this Mac"));
    k.app.doors.set(&[Door::Links]);
    let (i, m) = k.app.link("pounce://intent/add_marker?name=x").unwrap();
    assert!(i.reach == intents::Does::Changes && i.words(&m) == "Add marker: x" && k.app.project().active().unwrap().markers.len() == 2, "reading it does nothing");
    let a: Value = serde_json::from_str(&k.app.apple_event("intent", "go_to", r#"{"time": "1"}"#).unwrap()).unwrap();
    assert!(a.is_object() && k.app.engine.playback.position() == Time::from_secs(1.0));
    let a: Value = serde_json::from_str(&k.app.apple_event("command", "project_get", "").unwrap()).unwrap();
    assert_eq!(a["project"]["name"], "film");
    k.app.apple_event("command", "marker", r#"{"op": "add", "at": "0"}"#).unwrap();
    assert!(k.app.engine.doc.history().iter().any(|e| e.actor == "agent:AppleScript"), "it is an agent");
    assert!(k.app.apple_event("command", "marker", "{").is_err() && k.app.apple_event("command", "no_such", "").is_err() && k.app.apple_event("intent", "go_to", "[]").is_err());
}
/// The four that `intents_do_what_they_say` leaves out: media into a bin, a render by its preset and file (as it would be called: nothing is encoded), a recipe, a
/// script.
#[test]
fn the_other_intents_do_what_they_say_too() {
    let k = kit("intents2");
    k.app.call(&Ctx::none(), "timeline", json!({"op": "create", "name": "A", "rate": "25"})).unwrap();
    let f = k.dir.join("tone.wav");
    pn_audio::offline::write_wav(&f, 48_000, 1, 24, &vec![0.1; 48_000]).unwrap();
    k.app.call(&Ctx::none(), "media_set", json!({"op": "bin_create", "name": "From outside"})).unwrap();
    k.ok(json!({"op": "intent", "name": "import_media", "args": {"path": f, "bin": "From outside"}}));
    let p = k.app.project();
    let m = p.media.values().find(|m| m.path.ends_with("tone.wav")).unwrap_or_else(|| panic!("{:?}", p.media));
    assert!(p.bins.iter().any(|b| b.id == m.bin && b.name == "From outside"), "bin {} of {:?}", m.bin, p.bins);
    let would = |name: &str, a: Value| {
        let o = k.ok(json!({"op": "intent", "name": name, "args": a, "dry_run": true}));
        (o["tool"].as_str().unwrap().to_string(), o["args"].clone())
    };
    let out = k.dir.join("film.mov");
    assert_eq!(would("render", json!({"preset": "Master", "path": out})), ("render".into(), json!({"op": "add", "preset": "Master", "path": out})));
    assert_eq!(would("run_recipe", json!({"id": "x"})), ("recipe".into(), json!({"op": "run", "id": "x"})));
    assert_eq!(would("run_script", json!({"name": "x"})), ("script".into(), json!({"op": "run", "name": "x"})));
}
