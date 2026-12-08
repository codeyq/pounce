//! b-doors7: hooks, scripts, OSC and remote agents, as they are to be let out (`doors::with_all`): whose word the hooks of a job are, how what runs is ended, what a script takes of
//! Pounce, what a datagram teaches. (judged-915bff66d-c; the tests of the judge are in judge49c_*.) Sound alone is rendered, nothing leaves this Mac, no device of it is opened; every
//! script and hook here ends by itself.
use pn_base::*;
use pn_commands::control::{Bare, Event, Raw, osc};
use pn_commands::doors::Door;
use pn_commands::{App, Ctx, scripts};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Kit {
    app: Arc<App>,
    dir: PathBuf,
    _home: Home,
}
fn project() -> Project {
    let mut p = Project { next_id: 100, name: "Film".into(), ..Default::default() };
    let t = Arc::new(Track { id: 60, kind: TrackKind::Audio, ..Default::default() });
    let clip = Clip { id: 70, kind: ClipKind::Title, dur: Time::from_secs(0.4), ..Default::default() };
    let v = Arc::new(Track { id: 61, kind: TrackKind::Video, clips: vec![Arc::new(clip)], ..Default::default() });
    p.active_sequence = p.add_sequence(Sequence { name: "Cut".into(), rate: FrameRate::new(25, 1), audio: vec![t], video: vec![v], ..Default::default() });
    p
}
fn kit(name: &str, doors: &[Door]) -> Kit {
    let home = Home::new();
    pn_commands::doors::with_all();
    let app = App::new(Engine::with(Document::new(project())));
    app.doors.set(doors);
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("b-doors7-{name}-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("Public")).unwrap();
    Kit { app, dir: dir.canonicalize().unwrap(), _home: home }
}
fn until(what: &str, secs: u64, f: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while !f() {
        assert!(Instant::now() < end, "never: {what}");
        std::thread::sleep(Duration::from_millis(20))
    }
}
impl Kit {
    fn by(&self, actor: &str, tool: &str, a: Value) -> Result<Value> {
        self.app.call(&Ctx { actor, ..Ctx::none() }, tool, a).map(|o| o.json)
    }
    #[track_caller]
    fn ok(&self, actor: &str, tool: &str, a: Value) -> Value {
        self.by(actor, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    #[track_caller]
    fn no(&self, actor: &str, tool: &str, a: Value) -> String {
        format!("{:#}", self.by(actor, tool, a.clone()).map(|o| panic!("{tool} {a}: {o}")).unwrap_err())
    }
    fn script(&self, name: &str, text: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let f = self.dir.join(name);
        std::fs::write(&f, text).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        f
    }
    /// The hook "publish" of the person, which puts what was rendered into the folder Public.
    fn publish(self) -> Kit {
        let f = self.script("publish.sh", &format!("#!/bin/sh\n/bin/cp \"$POUNCE_FILE\" '{}/Public/'\n", self.dir.display()));
        self.ok("person", "hook", json!({"op": "set", "name": "publish", "kind": "script", "path": f, "on": ["render.after"]}));
        self.ok("person", "render", json!({"op": "set", "job": "job:0", "values": {"kind": "audio_only", "audio": "pcm24", "location": self.dir, "file_name": "film"}}));
        self
    }
    /// The job is rendered by the person; how many films are public then.
    #[track_caller]
    fn public(&self, job: &Value) -> usize {
        self.ok("person", "render", json!({"op": "start", "job": job}));
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            let s = self.ok("person", "job", json!({"op": "wait", "job": job, "timeout": 5}));
            if matches!(s["state"].as_str(), Some("done" | "failed" | "cancelled")) {
                assert_eq!(s["state"], "done", "{s}");
                break;
            }
            assert!(Instant::now() < end, "{s}");
        }
        assert!(self.app.hooks_settle(Duration::from_secs(40)));
        let all: Vec<_> = std::fs::read_dir(self.dir.join("Public")).unwrap().flatten().map(|e| e.path()).collect();
        // (they are this test's own)
        all.iter().for_each(|f| std::fs::remove_file(f).unwrap());
        all.len()
    }
    #[track_caller]
    fn added(&self, a: Value) -> Value {
        let mut a = a;
        (a["op"], a["start"]) = (json!("add"), json!(false));
        self.ok("person", "render", a)["job"].clone()
    }
    fn hooks_of(&self, job: &Value) -> Value {
        let o = self.ok("person", "param_get", json!({"target": job, "all": true}));
        o.to_string().contains("publish").into()
    }
}

// ------------------------------------------------------------------ hooks: whose word
/// What the person has named themselves runs, by every way in which a job of theirs is made of it: the draft, a copy, a preset that they have kept, and after the project was closed.
#[test]
fn what_the_person_has_named_goes_with_what_they_make_of_it() {
    let k = kit("own", &[Door::Hooks]).publish();
    k.ok("person", "param_set", json!({"target": "job:0", "values": {"hooks": "publish"}}));
    let j = k.added(json!({}));
    assert_eq!(k.public(&j), 1, "of the draft");
    let copy = k.ok("person", "render", json!({"op": "duplicate", "job": j}))["job"].clone();
    assert_eq!(k.public(&copy), 1, "a copy");
    let p = k.ok("person", "render_preset", json!({"op": "save", "name": "Mine"}))["id"].clone();
    let of = k.added(json!({"preset": p, "path": k.dir.join("preset.wav")}));
    assert_eq!(k.public(&of), 1, "a preset that they kept");
    k.ok("person", "render", json!({"op": "set", "job": "job:0", "preset": ""}));
    k.ok("person", "render_preset", json!({"op": "apply", "id": p}));
    k.ok("person", "render", json!({"op": "set", "job": "job:0", "values": {"location": k.dir, "file_name": "applied"}}));
    assert_eq!(k.public(&k.added(json!({}))), 1, "the same, put on the draft");
    let film = k.dir.join("film.pounce");
    k.ok("person", "project", json!({"op": "save_as", "path": film}));
    k.ok("person", "project", json!({"op": "new", "path": k.dir.join("other.pounce")}));
    k.ok("person", "project", json!({"op": "open", "path": film}));
    assert_eq!(k.public(&k.added(json!({}))), 1, "after the project was closed");
}
/// What somebody else has named does not become the person's: not by undo, by a preset from elsewhere or one that an agent has changed, by a preset of a file that lies there, by what a
/// rehearsal says, or by keeping what an agent has put on the draft.
#[test]
fn what_somebody_else_has_named_does_not_become_the_persons() {
    let k = kit("others", &[Door::Hooks]).publish();
    let name = |target: &Value| k.ok("agent:robot", "param_set", json!({"target": target, "values": {"hooks": "publish"}}));
    // undo
    let j = k.added(json!({}));
    name(&j);
    k.ok("person", "param_set", json!({"target": j, "values": {"hooks": ""}}));
    k.ok("person", "history", json!({"op": "undo"}));
    assert_eq!(k.hooks_of(&j), true, "it is named again");
    assert_eq!(k.public(&j), 0, "by undo");
    // a preset that the person keeps of a draft on which an agent has put it
    name(&json!("job:0"));
    let p = k.ok("person", "render_preset", json!({"op": "save", "name": "Kept"}))["id"].clone();
    assert!(!k.ok("person", "render_preset", json!({"op": "get", "id": p})).to_string().contains("publish"));
    assert_eq!(k.public(&k.added(json!({"preset": p, "path": k.dir.join("kept.wav")}))), 0, "kept of an agent's draft");
    // one that an agent has made, taken in by the person from a file
    let bad = k.ok("agent:robot", "render_preset", json!({"op": "save", "name": "Sound", "values": {"kind": "audio_only", "audio": "pcm24", "hooks": "publish, notify"}}))["id"].clone();
    let file = k.dir.join("sound.pouncepreset");
    k.ok("person", "render_preset", json!({"op": "export", "id": bad, "path": file}));
    k.ok("person", "render_preset", json!({"op": "remove", "id": bad}));
    let came = k.ok("person", "render_preset", json!({"op": "import", "path": file}))["id"].clone();
    let said = k.ok("person", "render_preset", json!({"op": "get", "id": came})).to_string();
    assert!(!said.contains("publish") && said.contains("notify"), "the notification reaches nothing but this Mac: {said}");
    assert_eq!(k.public(&k.added(json!({"preset": came, "path": k.dir.join("came.wav")}))), 0, "from a file");
    // the person's own, which an agent has changed since
    let mine = k.ok("person", "render_preset", json!({"op": "save", "name": "Mine", "values": {"kind": "audio_only", "audio": "pcm24", "hooks": "publish"}}))["id"].clone();
    assert_eq!(k.public(&k.added(json!({"preset": mine, "path": k.dir.join("mine.wav")}))), 1, "as they kept it");
    k.app.allow("replace").unwrap();
    k.ok("agent:robot", "render_preset", json!({"op": "update", "id": mine, "values": {"audio": "pcm16"}}));
    assert_eq!(k.public(&k.added(json!({"preset": mine, "path": k.dir.join("mine2.wav")}))), 0, "changed by an agent");
    // (and whoever gives it a name does not name its hooks)
    k.ok("person", "render_preset", json!({"op": "update", "id": mine, "note": "x"}));
    assert_eq!(k.public(&k.added(json!({"preset": mine, "path": k.dir.join("mine3.wav")}))), 0, "with a note of the person");
    // a rehearsal says nothing about whose word it is
    let theirs = k.ok("agent:robot", "render", json!({"op": "add", "path": k.dir.join("theirs.wav"), "settings": {"kind": "audio_only", "audio": "pcm24", "hooks": ["publish"]}, "start": false}))["job"].clone();
    for a in [json!({"op": "set", "job": theirs, "preset": "user:mine", "dry_run": true}), json!({"op": "set", "job": theirs, "values": {"hooks": "publish"}, "dry_run": true}), json!({"op": "duplicate", "job": theirs, "dry_run": true})] {
        let _ = k.by("person", "render", a);
    }
    assert_eq!(k.public(&theirs), 0, "a job of an agent");
    // and the log says of each why
    let log = k.ok("person", "hook", json!({"op": "log"}))["log"].to_string();
    assert!(log.contains("only the person names the hooks of a job"), "{log}");
    // what the person then names themselves runs
    let own = k.ok("person", "render", json!({"op": "duplicate", "job": theirs}))["job"].clone();
    assert_eq!(k.hooks_of(&own), false, "it is left out of the copy");
    k.ok("person", "param_set", json!({"target": own, "values": {"hooks": "publish"}}));
    assert_eq!(k.public(&own), 1);
}

// ------------------------------------------------------------------ hooks: what runs
/// A hook that runs is in the list and in the words of its switch, and the person stops it; nobody else does.
#[test]
fn a_hook_that_runs_is_seen_and_stopped() {
    let k = kit("stop", &[Door::Hooks]);
    let f = k.script("slow.sh", "#!/bin/sh\nsleep 12\n");
    k.ok("person", "hook", json!({"op": "set", "name": "slow", "kind": "script", "path": f, "on": ["project.saved"], "timeout": 60, "retries": 3}));
    k.ok("person", "project", json!({"op": "save_as", "path": k.dir.join("film.pounce")}));
    until("it runs", 10, || k.app.hooks.running() == ["slow"]);
    assert!(k.app.doors.now().iter().any(|d| d.0 == Door::Hooks && d.1 == "slow"), "{:?}", k.app.doors.now());
    assert_eq!(k.ok("person", "hook", json!({"op": "list"}))["running"], json!(["slow"]));
    let e = k.no("agent:robot", "hook", json!({"op": "stop"}));
    assert!(e.contains("the person at this Mac") && !k.app.hooks.running().is_empty(), "{e}");
    assert_eq!(k.ok("person", "hook", json!({"op": "stop", "name": "other"}))["stopped"], 0);
    let t = Instant::now();
    assert_eq!(k.ok("person", "hook", json!({"op": "stop", "name": "slow"}))["stopped"], 1);
    assert!(k.app.hooks_settle(Duration::from_secs(8)), "it has ended");
    until("it is in no list", 5, || k.app.hooks.running().is_empty());
    assert!(t.elapsed() < Duration::from_secs(6) && k.app.doors.now() == [(Door::Hooks, String::new())], "{:?}", t.elapsed());
    let r = k.app.hooks.log().last().cloned().unwrap();
    assert!(!r.ok && r.attempts == 1 && r.error.contains("it was stopped"), "what was stopped is not begun anew: {r:?}");
}
/// Saved forty times in a row: the hook runs for the first and once for what came behind it. Every render has its own, however many wait.
#[test]
fn a_crowd_waits_in_line() {
    let k = kit("line", &[Door::Hooks]);
    let out = k.dir.join("ran.txt");
    let f = k.script("saved.sh", &format!("#!/bin/sh\necho x >> '{}'\nsleep 1\n", out.display()));
    k.ok("person", "hook", json!({"op": "set", "name": "saved", "kind": "script", "path": f, "on": ["project.saved"], "timeout": 60}));
    k.ok("person", "project", json!({"op": "save_as", "path": k.dir.join("film.pounce")}));
    // (four at one time, the others wait)
    for i in 0..40 {
        k.ok("agent:robot", "marker", json!({"op": "add", "at": format!("{i}s"), "name": "m"}));
        k.ok("agent:robot", "project", json!({"op": "save"}));
    }
    assert!(k.app.hooks_settle(Duration::from_secs(60)));
    let n = std::fs::read_to_string(&out).unwrap().lines().count();
    assert!((2..=20).contains(&n), "{n} runs");
    let each = k.dir.join("each.txt");
    let g = k.script("each.sh", &format!("#!/bin/sh\necho \"$POUNCE_FILE\" >> '{}'\nsleep 0.3\n", each.display()));
    k.ok("person", "hook", json!({"op": "set", "name": "each", "kind": "script", "path": g, "on": ["render.after"], "all_jobs": true}));
    let jobs: Vec<Value> = (0..9).map(|i| k.ok("person", "render", json!({"op": "add", "path": k.dir.join(format!("{i}.wav")), "settings": {"kind": "audio_only", "audio": "pcm24"}}))["job"].clone()).collect();
    for j in &jobs {
        k.ok("person", "job", json!({"op": "wait", "job": j, "timeout": 30}));
    }
    assert!(k.app.hooks_settle(Duration::from_secs(60)));
    let l: std::collections::BTreeSet<String> = std::fs::read_to_string(&each).unwrap().lines().map(str::to_string).collect();
    assert_eq!(l.len(), 9, "each render has its own: {l:?}");
}
/// One that does not listen when it is asked to end is said, and is in the list as long as it goes on. (It ends by itself after 9 s.)
#[test]
fn a_hook_that_does_not_listen_is_said() {
    let k = kit("deaf", &[Door::Hooks]);
    let f = k.script("deaf.sh", "#!/bin/sh\ntrap '' TERM\ni=0\nwhile [ $i -lt 90 ]; do /bin/sleep 0.1; i=$((i+1)); done\n");
    k.ok("person", "hook", json!({"op": "set", "name": "deaf", "kind": "script", "path": f, "timeout": 1}));
    let o = k.ok("person", "hook", json!({"op": "test", "name": "deaf"}));
    assert!(o["ok"] == false && o["error"].as_str().unwrap().contains("did not end within 1 s"), "{o}");
    assert_eq!(k.app.hooks.running(), ["deaf"], "it goes on, and is listed");
    until("it is said", 8, || k.app.hooks.log().iter().any(|r| r.error.contains("goes on (process")));
    until("it is over", 20, || k.app.hooks.running().is_empty());
}
/// A name is read as it is, and an address is told to the person: to nobody else in a list, not in what was removed, not in the log.
#[test]
fn a_key_stays_where_it_is() {
    let k = kit("key", &[Door::Hooks]);
    for bad in ["tidy\u{202e}yad", "a\u{200b}", "two\nlines", "a, b"] {
        assert!(k.by("person", "hook", json!({"op": "set", "name": bad, "kind": "notify"})).is_err(), "{bad:?}");
    }
    let url = "http://127.0.0.1:9/hook/kH9sEcReT";
    k.ok("person", "hook", json!({"op": "set", "name": "tell", "kind": "webhook", "url": url, "timeout": 2}));
    assert!(k.ok("person", "hook", json!({"op": "list"}))["hooks"][0]["does"].as_str().unwrap().ends_with(url), "the person reads all of it");
    let ran = k.ok("person", "hook", json!({"op": "test", "name": "tell"}));
    assert!(ran["ok"] == false && ran["error"].as_str().unwrap().contains("127.0.0.1:9"), "{ran}");
    k.app.allow("replace").unwrap();
    let mut told = vec![k.ok("agent:robot", "hook", json!({"op": "list"})), k.ok("agent:robot", "hook", json!({"op": "log"}))];
    told.push(k.ok("agent:robot", "hook", json!({"op": "set", "name": "tell", "timeout": 3, "dry_run": true})));
    told.push(k.ok("agent:robot", "hook", json!({"op": "set", "name": "tell", "timeout": 3})));
    told.push(k.ok("agent:robot", "hook", json!({"op": "list"})));
    told.push(k.by("agent:robot", "hook", json!({"op": "remove", "name": "tell"})).unwrap_or_default());
    for t in told {
        assert!(!t.to_string().contains("sEcReT"), "{t}");
    }
}

// ------------------------------------------------------------------ scripts
fn python() -> bool {
    let there = scripts::python().is_some();
    if !there {
        skips::missing("python3")
    }
    there
}
/// Stop, and the switch, end what a script waits for with it: a command that takes long is called off. (It ends by itself after 20 s.)
#[test]
fn what_a_script_waits_for_ends_with_it() {
    if !python() {
        return;
    }
    let k = kit("waits", &[Door::Scripts]);
    k.ok("person", "script", json!({"op": "save", "name": "slow", "lang": "python", "code": "import time\ntime.sleep(20)"}));
    let app = k.app.clone();
    let run = sys::spawn("test", sys::Qos::Utility, move || drop(app.call(&Ctx { actor: "person", ..Ctx::none() }, "script", json!({"op": "run", "lang": "python", "code": "pounce.script.run(name='slow')"}))));
    until("both run", 15, || k.app.scripts.list().len() == 2);
    let first = k.app.scripts.list()[0].0;
    k.ok("person", "script", json!({"op": "stop", "run": first}));
    let t = Instant::now();
    until("it has ended", 12, || run.is_finished());
    run.join().unwrap();
    assert!(t.elapsed() < Duration::from_secs(8) && k.app.scripts.list().is_empty(), "{:?}", t.elapsed());
}
/// One that does not listen is in the list, and in the words of the switch, until it is over; who asks for the list is told. (It ends by itself after 12 s.)
#[test]
fn a_script_that_does_not_listen_is_seen() {
    if !python() {
        return;
    }
    let k = kit("stays", &[Door::Scripts]);
    let code = "import signal, time\nsignal.signal(signal.SIGTERM, signal.SIG_IGN)\nend = time.time() + 12\nwhile time.time() < end:\n    time.sleep(0.05)";
    let e = k.no("person", "script", json!({"op": "run", "lang": "python", "code": code, "timeout": 2}));
    assert!(e.contains("did not end within 2 s, but it does not listen and goes on (process "), "{e}");
    assert_eq!(k.app.scripts.go_on().len(), 1);
    assert!(k.app.doors.now().iter().any(|d| d.0 == Door::Scripts && d.1 == "script"));
    assert_eq!(k.ok("person", "script", json!({"op": "list"}))["running"][0]["goes_on"], true);
    until("it is over", 25, || k.app.scripts.list().is_empty() && k.app.scripts.go_on().is_empty());
}
/// Whatever way Pounce ends, its scripts end with it. Pounce is another process of this test here, which is asked to end while its script runs. (The script ends by itself after 40 s.)
#[test]
fn a_script_ends_with_pounce() {
    if !python() {
        return;
    }
    const AT: &str = "B_DOORS7_SCRIPT";
    if let Some(at) = std::env::var_os(AT) {
        let k = kit("child", &[Door::Scripts]);
        let code = format!("import os, time, subprocess\np = subprocess.Popen(['/bin/sleep', '40'])\nopen({:?}, 'w').write('%d %d' % (os.getpid(), p.pid))\ntime.sleep(40)", at.to_string_lossy());
        let _ = k.by("person", "script", json!({"op": "run", "lang": "python", "code": code, "timeout": 60}));
        return;
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("b-doors7-ends-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("pids");
    let mut pounce = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "a_script_ends_with_pounce", "--nocapture"]).env(AT, &f).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
    let pids = || std::fs::read_to_string(&f).ok().map(|t| t.split(' ').filter_map(|p| p.parse::<i32>().ok()).collect::<Vec<_>>()).filter(|p| p.len() == 2);
    let end = Instant::now() + Duration::from_secs(30);
    while pids().is_none() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50))
    }
    let its = pids();
    sys::ask_to_end(&pounce);
    let _ = pounce.wait();
    let its = its.expect("its script runs");
    let end = Instant::now() + Duration::from_secs(8);
    while its.iter().any(|p| sys::process_alive(*p)) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50))
    }
    let left: Vec<i32> = its.into_iter().filter(|p| sys::process_alive(*p)).collect();
    assert!(left.is_empty(), "Pounce has ended, and these go on: {left:?}");
}

// ------------------------------------------------------------------ OSC
fn heard(k: &Kit, address: &str, args: Vec<osc::Arg>) {
    k.app.control.feed(Event::now("osc", Raw::Osc(osc::Message { address: address.into(), args }, Some("127.0.0.1:9009".parse().unwrap()))));
    k.app.control.frame(&k.app, &mut Bare);
}
fn taught(k: &Kit) -> Vec<String> {
    k.app.control.kept().unwrap().profiles.into_iter().flat_map(|p| p.bindings).map(|b| b.control).collect()
}
/// OSC is taught where OSC is asked for: by what is moved, and not by what comes without a rest; and a desk takes nothing of it.
#[test]
fn osc_is_taught_by_what_is_moved() {
    let k = kit("osc", &[Door::Surfaces, Door::Osc]);
    let beat = || heard(&k, "/ping", vec![osc::Arg::F(0.0)]);
    beat();
    k.ok("person", "device", json!({"op": "osc_map", "learn": true, "param": "master.volume"}));
    assert_eq!(k.app.control.learns_osc(), Some(true));
    for _ in 0..4 {
        std::thread::sleep(Duration::from_millis(300));
        beat();
    }
    k.app.control.feed(Event::now("midi:Knobs", Raw::Came));
    k.app.control.feed(Event::now("midi:Knobs", Raw::Midi(vec![0xb2, 21, 64])));
    k.app.control.frame(&k.app, &mut Bare);
    assert!(taught(&k).is_empty() && k.app.control.learning(), "neither what comes by itself nor a desk: {:?}", taught(&k));
    heard(&k, "/pounce/error", vec![osc::Arg::S("x".into())]);
    heard(&k, "/fader/1", vec![osc::Arg::F(0.5)]);
    assert_eq!(taught(&k), ["osc:/fader/1"]);
    // a desk, while a program sends
    k.ok("person", "device", json!({"op": "midi_map", "learn": true, "param": "master.volume"}));
    heard(&k, "/fader/2", vec![osc::Arg::F(0.5)]);
    assert!(k.app.control.learning());
    k.app.control.feed(Event::now("midi:Knobs", Raw::Midi(vec![0xb2, 22, 64])));
    k.app.control.frame(&k.app, &mut Bare);
    assert!(taught(&k).contains(&"midi:Knobs/cc/3/22".to_string()) && taught(&k).len() == 2, "{:?}", taught(&k));
}
/// What another Pounce answers is not answered: an error, the time code. What is asked is.
#[test]
fn an_answer_is_not_answered() {
    let k = kit("answers", &[Door::Osc]);
    k.app.follow_surfaces(0, "").unwrap();
    let port = k.ok("person", "device", json!({"op": "state"}))["osc"]["port"].as_u64().unwrap() as u16;
    let s = std::net::UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    s.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
    let ask = |address: &str, args: Vec<osc::Arg>| {
        s.send_to(&osc::encode(&osc::Message { address: address.into(), args }), ("127.0.0.1", port)).unwrap();
        let mut got = vec![];
        let end = Instant::now() + Duration::from_secs(1);
        let mut b = [0u8; 4096];
        while Instant::now() < end {
            k.app.control.frame(&k.app, &mut Bare);
            if let Ok((n, _)) = s.recv_from(&mut b) {
                got.extend(osc::decode(&b[..n]).unwrap().into_iter().map(|m| m.address).filter(|a| a == "/pounce/error" || a == "/pounce/timecode"))
            }
        }
        got
    };
    assert_eq!(ask("/pounce/timecode", vec![]), ["/pounce/timecode"]);
    assert_eq!(ask("/nothing/here", vec![]), ["/pounce/error"]);
    assert!(ask("/pounce/timecode", vec![osc::Arg::S("01:00:00:00".into())]).is_empty());
    assert!(ask("/pounce/error", vec![osc::Arg::S("x".into())]).is_empty());
    k.app.doors.set(&[]);
    k.app.follow_surfaces(0, "").unwrap();
}
/// Addresses of devices: one of IPv4 each, with a port or without.
#[test]
fn devices_are_named_one_by_one() {
    let p = osc::Place::parse(9000, "192.168.1.20, 192.168.1.21:9001, 127.0.0.1:9002").unwrap();
    assert_eq!((p.hosts.len(), p.to.len()), (2, 2));
    let e = osc::Place::parse(9000, "192.168.1.20, ::1").unwrap_err().to_string();
    assert!(e.contains("IPv4"), "{e}");
    assert!(osc::Place::parse(9000, "tablet").unwrap_err().to_string().contains("is no address of a device"));
}

// ------------------------------------------------------------------ doors
/// Each door that has a switch says what it lets in, in both languages, and no two say the same.
#[test]
fn each_door_says_what_it_lets_in() {
    let mut seen = std::collections::BTreeSet::new();
    for (en, zh) in pn_commands::doors::ALL.iter().map(|d| d.lets()).chain([pn_commands::doors::NETWORK_LETS]) {
        assert!(en.ends_with('.') && en.split_whitespace().count() > 4 && zh.ends_with('。'), "{en} {zh}");
        assert!(seen.insert(en) && seen.insert(zh));
    }
}
/// Panels of others have a door of their own: scripts open nothing of theirs.
#[test]
fn panels_have_a_door_of_their_own() {
    let k = kit("panels", &[Door::Scripts]);
    let e = k.no("person", "script", json!({"op": "panel_install", "path": k.dir}));
    assert!(e.contains("Extensions are off on this Mac") && e.contains("panels"), "{e}");
    assert_eq!(pn_commands::doors::Door::of("panels"), Some(Door::Panels));
    k.app.doors.set(&[Door::Panels]);
    assert!(k.no("person", "script", json!({"op": "run", "lang": "javascript", "code": "1"})).contains("Scripts are off"));
}
