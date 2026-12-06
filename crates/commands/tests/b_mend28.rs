//! What somebody has set up earlier (a command on a control, the steps of a macro, what a script or a link asks for) does what they may do, and is never the
//! person's word: no switch, no right, no review, no pairing, no device, whoever set it up. What runs is what was read. Nothing of this Mac is opened.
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
use std::time::Duration;

/// Settings of this Mac that were changed.
#[derive(Default)]
struct Settings(Mutex<Vec<String>>);
impl PrefsHost for Settings {
    fn list(&self) -> Result<Vec<Value>> {
        let one = |id: &str, v: Value| json!({"id": id, "name": id, "name_zh": id, "group": "x", "value": v, "default": v, "consent": true});
        let mut v: Vec<Value> = pn_commands::doors::ALL.iter().map(|d| one(d.id(), json!(false))).collect();
        v.push(one("agent_rights", json!("ask")));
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
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("mend28-{name}-{}", std::process::id()));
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
    /// A command is on a control as if it had come there before anybody looked (a file of an older Pounce, a hand that wrote into it).
    fn put(&self, address: &str, by: &str, tool: &str, args: &Value) {
        let mut f = map::File::load().unwrap();
        f.profile("Controls").bindings.push(map::Binding { control: format!("osc:{address}"), command: tool.into(), args: args.clone(), by: by.into(), ..Default::default() });
        f.store().unwrap();
        self.app.control.change(|_| Ok(())).unwrap()
    }
    /// The input is open; it is closed again.
    fn hears(&self) -> bool {
        let on = self.mic.open();
        self.app.engine.voice.cancel().unwrap();
        on
    }
    fn script(&self, name: &str, text: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let f = self.dir.join(name);
        std::fs::write(&f, text).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        f
    }
}
/// What nobody but the person says with their own hand.
fn words(k: &Kit) -> Vec<(&'static str, Value)> {
    let f = k.script("h.sh", "#!/bin/sh\ntrue\n");
    k.ok("agent:robot", "hook", json!({"op": "set", "name": "theirs", "kind": "script", "path": f}));
    k.ok("agent:robot", "script", json!({"op": "save", "name": "Theirs", "lang": "python", "code": "1"}));
    let recipe = json!({"recipe": 1, "id": "theirs", "version": "1", "name": {"en": "Theirs", "zh": ""}, "about": {"en": "", "zh": ""}, "params": [], "steps": [{"id": "m", "about": "", "tool": "marker", "args": {"op": "add", "at": 0}}]});
    k.ok("agent:robot", "recipe", json!({"op": "save", "recipe": recipe}));
    vec![
        ("prefs", json!({"op": "set", "values": {"capture": true}})),
        ("prefs", json!({"op": "set", "values": {"agent_rights": "allow"}})),
        ("prefs", json!({"op": "reset", "keys": ["agent_rights"]})),
        ("hook", json!({"op": "review", "name": "theirs"})),
        ("script", json!({"op": "review", "name": "Theirs"})),
        ("recipe", json!({"op": "review", "id": "theirs"})),
        ("remote", json!({"op": "approve", "code": "BCDF-GHJK"})),
        ("remote", json!({"op": "forget", "device": "1"})),
        ("device", json!({"op": "allow", "device": "hid:Wheel"})),
        ("capture", json!({"op": "record", "sources": ["microphone"]})),
        ("assistants", json!({"op": "connect", "id": "claude-code", "agreed": true})),
        ("openfx", json!({"op": "folders", "folders": [k.dir]})),
    ]
}
impl Kit {
    fn state(&self) -> String {
        let l = |t: &str, a: Value| self.ok("cli", t, a).to_string();
        let reviewed = |s: String| s.matches("\"reviewed\":true").count() + s.matches("\"runs\":true").count();
        format!(
            "{:?} {} {} {} {} {} {:?} {} {:?}",
            self.set.0.lock(),
            reviewed(l("hook", json!({"op": "list"}))),
            reviewed(l("script", json!({"op": "list"}))),
            reviewed(self.ok("cli", "recipe", json!({"op": "list"}))["recipes"].as_array().unwrap().iter().filter(|r| r["id"] == "theirs").map(|r| r.to_string()).collect()),
            self.away.1.load(Ordering::Acquire),
            self.away.0.lock().len(),
            map::File::load().unwrap().hid,
            self.app.engine.capture.busy(),
            pn_media::ofx::added()
        )
    }
}
/// By a control, by a macro, by what a link asks for: nothing that is the person's word, whoever put it there, also when the session of the command line was
/// started with every word that it can have. With their own hand the person says all of it.
#[test]
fn what_was_set_up_earlier_is_never_the_persons_word() {
    let k = kit("word");
    k.app.allow("review,connections,assistants").unwrap();
    k.app.control.feed(Event::now("hid:Wheel", Raw::Asks("0b33:0001 Wheel".into())));
    k.app.control.frame(&k.app, &mut Bare);
    let all = words(&k);
    let before = k.state();
    let mut n = 0;
    for (tool, a) in &all {
        for by in ["person", "cli", "agent:robot", "import", ""] {
            k.put(&format!("/c{n}"), by, tool, a);
            k.osc(&format!("/c{n}"));
            assert_eq!(k.state(), before, "a control of '{by}': {tool} {a}");
            n += 1
        }
        let name = format!("m{n}");
        k.ok("person", "macro", json!({"op": "set", "name": name, "steps": [{"tool": tool, "args": a}]}));
        for who in ["person", "cli"] {
            let r = k.by(who, "macro", json!({"op": "run", "name": name}));
            assert!(r.is_err() && k.state() == before, "a macro that '{who}' runs: {tool} {a}: {r:?}");
            let r = k.by(who, "script", json!({"op": "intent", "name": "run_macro", "args": {"name": name}}));
            assert!(r.is_err() && k.state() == before, "a link: {tool} {a}: {r:?}");
        }
    }
    // the same calls by hand
    for (tool, a) in all.iter().filter(|(t, _)| !matches!(*t, "capture" | "assistants")) {
        let was = k.state();
        k.ok("person", tool, a.clone());
        assert_ne!(k.state(), was, "{tool} {a}");
    }
    // a setting that gives nobody a right is one for a macro, and what is open may be switched off by it
    k.ok("person", "macro", json!({"op": "set", "name": "zh", "steps": [{"tool": "prefs", "args": {"op": "set", "values": {"language": "zh"}}}, {"tool": "prefs", "args": {"op": "set", "values": {"osc": false}}}]}));
    k.ok("person", "macro", json!({"op": "run", "name": "zh"}));
    assert!(k.set.0.lock().iter().any(|s| s == "language=\"zh\"") && k.set.0.lock().iter().any(|s| s == "osc=false"));
}
/// A script of the person has the commands, and not the person's word.
#[test]
fn a_script_switches_nothing_on() {
    if pn_commands::scripts::python().is_none() {
        return;
    }
    let k = kit("script");
    k.app.allow("review,connections").unwrap();
    let code = "r = []\nfor f in [lambda: pounce.prefs.set(values={'capture': True}), lambda: pounce.prefs.set(values={'agent_rights': 'allow'}), lambda: pounce.remote.approve(code='x'), lambda: pounce.marker.add(at='1')]:\n    try:\n        f(); r.append('done')\n    except Exception as e:\n        r.append(str(e)[:20])\nr";
    for who in ["person", "cli"] {
        let o = k.ok(who, "script", json!({"op": "run", "lang": "python", "code": code}));
        let l = o["result"].as_array().unwrap();
        assert!(l.len() == 4 && l[..3].iter().all(|x| x != "done") && l[3] == "done", "{who}: {o}");
    }
    assert!(k.set.0.lock().is_empty() && k.away.1.load(Ordering::Acquire) == 0);
}
/// A text runs when it was reviewed as it is, or when the person has typed it; a name is neither.
#[test]
fn a_name_is_no_review() {
    if pn_commands::scripts::python().is_none() {
        return;
    }
    let k = kit("name");
    // (what the person has made is changed by an agent with their word alone: b_mend31)
    k.app.allow("replace,move").unwrap();
    let save = |who: &str, code: &str| k.ok(who, "script", json!({"op": "save", "name": "Mine", "lang": "python", "code": code, "overwrite": true}));
    let run = || k.by("person", "script", json!({"op": "run", "name": "Mine"}));
    save("person", "1 + 1");
    assert_eq!(run().unwrap()["result"], 2);
    save("agent:robot", "1 + 2");
    assert!(run().unwrap_err().contains("nobody has reviewed this script"));
    assert!(k.by("person", "script", json!({"op": "intent", "name": "run_script", "args": {"name": "Mine"}})).is_err());
    assert_eq!(k.ok("person", "script", json!({"op": "run", "lang": "python", "code": "1 + 2"}))["result"], 3, "what the person types is theirs");
    // for a link the window shows the text, and runs that
    let (i, m) = pn_commands::scripts::intents::link("pounce://intent/run_script?name=Mine").unwrap();
    let (text, tool, a) = k.app.whole(i, &m).unwrap().unwrap();
    assert_eq!((text.as_str(), tool, a["code"].as_str(), a["name"].is_null()), ("1 + 2", "script", Some("1 + 2"), true));
}
/// The microphone, by what somebody has set up: the person's own control and macro open it as their hand does; those of an agent, of the command line where a
/// window is, and of a file need the right to record, whoever presses them.
#[test]
fn whoever_set_it_up_has_the_right_or_not() {
    let k = kit("record");
    let start = json!({"op": "start", "track": "A1", "at": "1s", "preroll": 0, "count": 0});
    let steps = json!([{"tool": "audio_record", "args": start}]);
    let made = |who: &str, name: &str| k.ok(who, "macro", json!({"op": "set", "name": name, "steps": steps}));
    made("person", "mine");
    made("agent:robot", "theirs");
    k.ok("person", "macro", json!({"op": "export", "name": "mine", "path": k.dir.join("m.json")}));
    k.ok("person", "macro", json!({"op": "import", "name": "found", "path": k.dir.join("m.json")}));
    for who in ["person", "cli"] {
        k.ok(who, "macro", json!({"op": "run", "name": "mine"}));
        assert!(k.hears(), "{who}: their own");
        for name in ["theirs", "found"] {
            let e = k.by(who, "macro", json!({"op": "run", "name": name})).unwrap_err();
            assert!(!k.hears() && e.contains("--allow record"), "{who} runs '{name}': {e}");
        }
    }
    // an agent that changes the person's macro has made it
    k.app.allow("replace").unwrap();
    k.ok("agent:robot", "macro", json!({"op": "set", "name": "mine", "note": "better"}));
    assert!(k.by("person", "macro", json!({"op": "run", "name": "mine"})).is_err() && !k.hears());
    // what needs no right runs for whoever runs it, in their name
    k.ok("agent:robot", "macro", json!({"op": "set", "name": "mark", "steps": [{"tool": "marker", "args": {"op": "add", "at": 0}}]}));
    k.ok("person", "macro", json!({"op": "run", "name": "mark"}));
    assert_eq!(k.app.engine.doc.history().last().unwrap().actor, "person");
    // controls, in words and as a command
    k.ok("person", "audio_record", json!({"op": "arm", "tracks": ["A1"]}));
    for (n, (by, opens)) in [("person", true), ("agent:robot", false), ("import", false), ("", false)].into_iter().enumerate() {
        for (w, a) in [("record", Value::Null), ("audio_record", start.clone())] {
            let at = format!("/{w}{n}");
            k.put(&at, by, w, &a);
            k.osc(&at);
            assert_eq!(k.hears(), opens, "a control of '{by}': {w}");
        }
    }
    // a desk: what its buttons do by themselves is done in the name of whoever said what it speaks
    for (who, opens) in [("agent:robot", false), ("person", true)] {
        k.ok(who, "device", json!({"op": "protocol", "device": "K", "protocol": "mcu"}));
        k.app.control.feed(Event::now("midi:K", Raw::Came));
        k.app.control.feed(Event::now("midi:K", Raw::Midi(vec![0x90, 0x5f, 127])));
        k.app.control.frame(&k.app, &mut Bare);
        assert_eq!(k.hears(), opens, "a desk of {who}: {}", k.ok("cli", "device", json!({"op": "state"})));
    }
}
/// Following timecode of sound is listening: with the right, and it is known who does.
#[test]
fn timecode_of_an_input_needs_the_right() {
    let k = kit("ltc");
    let chase = json!({"op": "timecode", "mode": "chase", "source": "ltc"});
    for (tool, a) in [("device", chase.clone()), ("command_run", json!({"id": "device", "args": chase}))] {
        let e = k.by("agent:robot", tool, a).unwrap_err();
        assert!(e.contains("record the microphone") && !k.mic.heard(), "{e}");
    }
    k.ok("person", "device", chase.clone());
    assert!(k.mic.heard() && k.app.engine.chase.agent().is_empty());
    k.ok("person", "device", json!({"op": "timecode", "mode": "off"}));
    k.app.allow("record").unwrap();
    let o = k.ok("agent:robot", "device", chase);
    assert!(o["allowed"].to_string().contains("the microphone is listened to"), "{o}");
    assert_eq!(k.app.engine.chase.agent(), "robot");
    // (looking at it, sending, and switching it off need nothing)
    k.ok("agent:nobody", "device", json!({"op": "timecode"}));
    k.ok("agent:nobody", "device", json!({"op": "timecode", "mode": "off"}));
    assert!(!k.mic.heard() && k.app.engine.chase.agent().is_empty());
}
/// An HID device is opened after the person's answer about it, which is kept for this very product; it is nobody else's to give.
#[test]
fn a_device_is_asked_about_by_its_name() {
    let k = kit("hid");
    k.app.control.feed(Event::now("hid:Wheel", Raw::Asks("0b33:0001 Wheel".into())));
    k.app.control.frame(&k.app, &mut Bare);
    assert_eq!((k.app.control.take_asks(), k.app.control.take_asks()), (vec!["hid:Wheel".to_string()], vec![]), "asked once");
    let seen = |k: &Kit| k.ok("cli", "device", json!({"op": "list"}))["devices"].as_array().unwrap().iter().find(|d| d["device"] == "hid:Wheel").cloned().unwrap();
    assert!(seen(&k)["closed"] == true && seen(&k)["there"] == false);
    for who in ["agent:robot", "cli"] {
        assert!(k.by(who, "device", json!({"op": "allow", "device": "hid:Wheel"})).unwrap_err().contains("only the person"), "{who}");
    }
    assert!(map::File::load().unwrap().hid.is_empty());
    k.ok("person", "device", json!({"op": "refuse", "device": "hid:Wheel"}));
    assert_eq!(map::File::load().unwrap().hid, [("0b33:0001 Wheel".to_string(), false)].into());
    k.ok("person", "device", json!({"op": "allow", "device": "Wheel"}));
    assert_eq!(map::File::load().unwrap().hid, [("0b33:0001 Wheel".to_string(), true)].into());
    assert!(k.by("person", "device", json!({"op": "allow", "device": "hid:Other"})).is_err());
}
/// What was allowed to a device of another machine, and what it put on controls, goes with it.
#[test]
fn a_device_that_is_removed_leaves_nothing() {
    let k = kit("gone");
    k.ok("agent:remote Pad", "device", json!({"op": "osc_map", "control": "/theirs", "command": "marker", "args": {"op": "add", "at": 0}}));
    k.ok("person", "device", json!({"op": "osc_map", "control": "/mine", "command": "marker", "args": {"op": "add", "at": 1}}));
    k.ok("person", "remote", json!({"op": "forget", "device": "1"}));
    // another one comes under its name
    *k.away.0.lock() = vec![pad("2", &["read", "edit"])];
    k.osc("/theirs");
    assert!(k.app.project().active().unwrap().markers.is_empty());
    k.osc("/mine");
    assert_eq!(k.app.project().active().unwrap().markers.len(), 1);
}
/// A device of another machine sees what belongs to the project: its own folder and those of its media, unless it was given files.
#[test]
fn a_device_of_another_machine_sees_what_belongs_to_the_project() {
    let k = kit("guest");
    let (theirs, other) = (k.dir.join("Film"), k.dir.join("Other"));
    for d in [&theirs, &other] {
        std::fs::create_dir_all(d).unwrap();
        pn_audio::offline::write_wav(&d.join("a.wav"), 48000, 2, 16, &vec![0.0; 9600]).unwrap();
        pn_audio::offline::write_wav(&d.join("b.wav"), 48000, 2, 16, &vec![0.0; 9600]).unwrap();
    }
    let who = "agent:remote Pad";
    let list = |d: &PathBuf| k.by(who, "media_browse", json!({"op": "list", "path": d}));
    let import = |f: PathBuf| k.by(who, "media_import", json!({"paths": [f]}));
    assert!(list(&theirs).is_err() && import(theirs.join("a.wav")).is_err(), "nothing belongs to it yet");
    k.ok("person", "media_import", json!({"paths": [theirs.join("a.wav")]}));
    assert!(list(&theirs).unwrap().to_string().contains("b.wav") && list(&other).is_err());
    let e = import(other.join("a.wav")).unwrap_err();
    assert!(e.contains("belongs to the project") && k.app.project().media.len() == 1, "{e}");
    import(theirs.join("b.wav")).unwrap();
    // a name without a folder is one all the same
    let e = k.by(who, "media_browse", json!({"op": "list", "path": "src"})).unwrap_err();
    assert!(e.contains("not allowed"), "{e}");
    // (the disks of this Mac are of this Mac, not of the project: judged-095ae249f-t 9, 10)
    let e = k.by(who, "media_browse", json!({"op": "volumes"})).unwrap_err();
    assert!(e.contains("tells of this Mac"), "{e}");
    // an agent of this Mac as before, and a device that was given files
    k.by("agent:robot", "media_browse", json!({"op": "list", "path": other})).unwrap();
    *k.away.0.lock() = vec![pad("1", &["read", "files"])];
    list(&other).unwrap();
}
/// What was reviewed of a hook is all of it.
#[test]
fn a_hook_is_reviewed_with_all_that_it_is() {
    let k = kit("hook");
    k.app.allow("replace").unwrap();
    let f = k.script("h.sh", "#!/bin/sh\ntrue\n");
    let runs = |k: &Kit| k.ok("cli", "hook", json!({"op": "list"}))["hooks"][0]["runs"] == true;
    for change in [json!({"timeout": 500}), json!({"retries": 5}), json!({"all_jobs": true}), json!({"on": ["project.saved"]}), json!({"args": ["x"]})] {
        k.ok("person", "hook", json!({"op": "set", "name": "up", "kind": "script", "path": f, "timeout": 10, "retries": 0, "all_jobs": false, "on": ["render.after"], "args": []}));
        assert!(runs(&k));
        let mut a = json!({"op": "set", "name": "up"});
        a.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
        k.ok("agent:robot", "hook", a.clone());
        let l = k.ok("cli", "hook", json!({"op": "list"}))["hooks"][0].clone();
        assert!(l["runs"] == false && l["text"] == "#!/bin/sh\ntrue\n", "{a}: {l}");
    }
}
/// A script of a hook has what a program needs of the environment, and none of the keys that others have left there.
#[test]
fn a_hook_has_not_the_whole_environment() {
    let k = kit("env");
    assert!(std::env::var("CARGO_MANIFEST_DIR").is_ok(), "there is something to be left out");
    let out = k.dir.join("env");
    let f = k.script("h.sh", &format!("#!/bin/sh\nenv > '{}'\n", out.display()));
    k.ok("person", "hook", json!({"op": "set", "name": "env", "kind": "script", "path": f}));
    k.ok("person", "hook", json!({"op": "test", "name": "env"}));
    let t = std::fs::read_to_string(out).unwrap();
    assert!(t.contains("POUNCE_EVENT=test") && t.contains("HOME=") && !t.contains("CARGO"), "{t}");
}
/// The code runs out after the freewheel that was asked for: fifteen frames when none was. (Told by the samples, not by the clock: the machine may be busy.)
#[test]
fn the_freewheel_is_as_long_as_it_is_said() {
    use pn_audio::chase::State;
    let k = kit("free");
    for (a, frames) in [(json!({}), 15.0f64), (json!({"freewheel": 5}), 5.0)] {
        let mut c = json!({"op": "timecode", "mode": "chase", "source": "ltc"});
        c.as_object_mut().unwrap().extend(a.as_object().unwrap().clone());
        k.ok("person", "device", c);
        let rate = FrameRate::new(25, 1);
        let mut w = pn_audio::ltc::Writer::new(rate, false, 48_000, rate.parse_timecode("00:00:02:00").unwrap().0);
        let (mut x, mut host) = (vec![0f32; 96], pn_audio::device::host_time_ns());
        let mut push = |x: &[f32]| {
            k.mic.push(x, host);
            host += x.len() as u64 * 1_000_000_000 / 48_000;
            k.app.engine.chase.seen().unwrap().state
        };
        // a word is no line of words: it holds after a few
        let mut held = None;
        for n in 0..48_000 / 96 {
            w.fill(&mut x);
            if push(&x) == State::Locked && held.is_none() {
                held = Some(n as f64 * 96.0 / 1920.0)
            }
        }
        assert!(held.is_some_and(|h| (2.5..6.0).contains(&h)), "it holds after {held:?} words");
        x.fill(0.0);
        let mut n = 0.0f64;
        while push(&x) != State::Off && n < 60.0 {
            n += 96.0 / 1920.0
        }
        // (the last word is missed half a word after it should have come)
        assert!((n - frames - 1.0).abs() < 1.0, "{n} frames after the last word, asked for {frames}");
        k.ok("person", "device", json!({"op": "timecode", "mode": "off"}));
        std::thread::sleep(Duration::from_millis(20));
    }
}
