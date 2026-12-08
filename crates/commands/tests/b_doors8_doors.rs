//! b-doors8: hooks and scripts as 0.7.0 lets them out: what a script starts has no way to Pounce and is ended with it, what is printed is seen, what is stopped stays stopped, whose
//! word a hook is whatever the clock says. (judged-fecc51aaf-a; the tests of the judge are in judge50a_*.) Sound alone is rendered, nothing leaves this Mac; every script, hook and
//! program here ends by itself.
use parking_lot::Mutex;
use pn_base::*;
use pn_commands::doors::Door;
use pn_commands::{App, Ctx, hooks, scripts};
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
fn kit(name: &str, doors: &[Door]) -> Kit {
    let home = Home::new();
    let mut p = Project { next_id: 100, name: "Film".into(), ..Default::default() };
    let t = Arc::new(Track { id: 60, kind: TrackKind::Audio, ..Default::default() });
    let clip = Clip { id: 70, kind: ClipKind::Title, dur: Time::from_secs(0.4), ..Default::default() };
    let v = Arc::new(Track { id: 61, kind: TrackKind::Video, clips: vec![Arc::new(clip)], ..Default::default() });
    p.active_sequence = p.add_sequence(Sequence { name: "Cut".into(), rate: FrameRate::new(25, 1), audio: vec![t], video: vec![v], ..Default::default() });
    let app = App::new(Engine::with(Document::new(p)));
    app.doors.set(doors);
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("b-doors8-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    Kit { app, dir: dir.canonicalize().unwrap(), _home: home }
}
#[track_caller]
fn until(what: &str, secs: f64, f: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs_f64(secs);
    while !f() {
        assert!(Instant::now() < end, "never: {what}");
        std::thread::sleep(Duration::from_millis(10))
    }
}
fn python() -> bool {
    let there = scripts::python().is_some();
    if !there {
        skips::missing("python3")
    }
    there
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
    fn py(&self, code: &str) -> Value {
        self.ok("person", "script", json!({"op": "run", "lang": "python", "code": code, "timeout": 60}))
    }
    /// The same on a thread of its own, with what it prints as it comes.
    fn away(&self, code: &str, secs: f64) -> (std::sync::mpsc::Receiver<Result<Value, String>>, Arc<Mutex<Vec<String>>>) {
        let (app, code, lines) = (self.app.clone(), code.to_string(), Arc::new(Mutex::new(vec![])));
        let (tx, rx) = std::sync::mpsc::channel();
        let said = lines.clone();
        sys::spawn("test", sys::Qos::Utility, move || {
            let progress = |_: f64, l: &str| said.lock().push(l.to_string());
            let c = Ctx { actor: "person", progress: &progress, cancelled: &|| false };
            _ = tx.send(app.call(&c, "script", json!({"op": "run", "lang": "python", "code": code, "timeout": secs})).map(|o| o.json).map_err(|e| format!("{e:#}")))
        });
        (rx, lines)
    }
    fn file(&self, name: &str) -> String {
        self.dir.join(name).display().to_string()
    }
    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.join(name)).unwrap_or_default()
    }
    fn lines(&self, name: &str) -> usize {
        self.read(name).lines().count()
    }
    fn pid(&self, name: &str) -> Option<i32> {
        self.read(name).trim().parse().ok()
    }
    fn program(&self, name: &str, text: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let f = self.dir.join(name);
        std::fs::write(&f, text).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        f
    }
    fn hook(&self, name: &str, on: &str, text: &str) {
        let f = self.program(&format!("{name}.sh"), &format!("#!/bin/sh\n{}\n", text.replace("HERE", &self.dir.display().to_string())));
        self.ok("person", "hook", json!({"op": "set", "name": name, "kind": "script", "path": f, "on": [on]}));
    }
    fn timelines(&self) -> Vec<String> {
        self.app.project().sequences.values().map(|s| s.name.clone()).collect()
    }
}

// ------------------------------------------------------------------ what a script starts
const CALL: &str = r#"{"call": "timeline", "args": {"op": "create", "name": "Not mine"}, "key": "", "n": 1}"#;
/// A program that a script starts has nothing of what Pounce and the script say to each other, whatever way it is started; nor has a copy of the script that it forks.
#[test]
fn what_a_script_starts_has_no_way_to_pounce() {
    if !python() {
        return;
    }
    let k = kit("way", &[Door::Scripts]);
    std::fs::write(k.dir.join("call"), format!("{CALL}\n")).unwrap();
    let f = k.file("call");
    // into every descriptor that it has; and what it can read of any
    let all = format!("for i in 1 2 3 4 5 6 7 8 9; do cat '{f}' 1>&$i; done 2>/dev/null; for i in 0 3 4 5 6 7 8 9; do cat <&$i; done 2>/dev/null; true");
    let code = format!(
        "import subprocess, os, multiprocessing, __main__\nsh = {all:?}\nsubprocess.run(['/bin/sh', '-c', sh], close_fds=False, timeout=10)\nsubprocess.run(sh, shell=True, timeout=10)\nos.system(sh)\nos.popen(sh).read()\nos.waitpid(os.posix_spawn('/bin/sh', ['sh', '-c', sh], os.environ), 0)\n\
         def theirs():\n    try:\n        pounce.timeline.create(name='Not mine')\n    except PounceError as e:\n        print('refused:', e)\n    try:\n        os.write(__main__._OUT, open({f:?}, 'rb').read())\n    except OSError:\n        print('closed')\n\
         multiprocessing.get_context('fork').Process(target=theirs).start()\nmultiprocessing.active_children()[0].join(10)\n\
         pid = os.fork()\nif pid == 0:\n    theirs()\n    os.system(sh)\nelse:\n    os.waitpid(pid, 0)\n    pounce.timeline.create(name='Mine')\n'the script' if pid else 'a copy of it'"
    );
    let r = k.py(&code);
    assert_eq!(k.timelines(), ["Cut", "Mine"], "{r}");
    assert_eq!((&r["calls"], &r["result"]), (&json!(1), &json!("the script")), "{r}");
    let said: Vec<&str> = r["printed"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    let n = |x: &str| said.iter().filter(|l| l.starts_with(x)).count();
    assert!(n("refused: commands are called by the script itself") == 2 && n("closed") == 2, "{said:?}");
    assert!(n(CALL) >= 5, "what they wrote is printed: {said:?}");
    // the same of the program that a script turns into
    let r = k.py(&format!("import os\nos.execv('/bin/sh', ['sh', '-c', {all:?}])"));
    assert_eq!(k.timelines(), ["Cut", "Mine"]);
    assert!(r["calls"] == 0 && r["result"].is_null() && r["printed"].to_string().contains("Not mine"), "{r}");
    // and of a line on the pipe itself that the script did not write (a file that Python loads when it begins, a library): it has not the mark
    let r = k.py(&format!("import os, __main__\nos.write(__main__._OUT, open({f:?}, 'rb').read())\n'done'"));
    assert!(k.timelines() == ["Cut", "Mine"] && r["printed"] == json!([CALL]) && r["result"] == "done", "{r}");
}
/// What a script prints and what its programs print is seen in the order in which it came, as it comes.
#[test]
fn what_is_printed_is_seen() {
    if !python() {
        return;
    }
    let k = kit("printed", &[Door::Scripts]);
    let r = k.py("import subprocess, sys\nprint('one')\nsubprocess.run(['/bin/echo', 'two'])\nsubprocess.run('echo three >&2', shell=True)\nprint('four', file=sys.stderr)\nsys.__stdout__.write('five\\n')\nprint('调色 é')\nsubprocess.run(['/usr/bin/printf', '1 %%\\r50 %%\\r100 %%\\na\\r\\n\\n'])\nprint('x' * 50000)\nsubprocess.run(['/usr/bin/printf', 'the last'])\n0");
    let said: Vec<&str> = r["printed"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert_eq!(said, ["one", "two", "three", "four", "five", "调色 é", "100 %", "a", "", &"x".repeat(20_000), "the last"]);
    // it waits for nothing: what it prints before a command, and while one runs, is seen before that is over
    k.ok("person", "script", json!({"op": "save", "name": "slow", "lang": "python", "code": "import time\ntime.sleep(3)"}));
    let (run, lines) = k.away("import subprocess\nsubprocess.Popen('sleep 1; echo meanwhile', shell=True)\nprint('before')\npounce.script.run(name='slow')\nprint('after')", 60.0);
    until("it is seen", 20.0, || lines.lock().iter().any(|l| l == "meanwhile"));
    assert!(!lines.lock().iter().any(|l| l == "after"), "{:?}", lines.lock());
    assert_eq!(run.recv_timeout(Duration::from_secs(60)).unwrap().unwrap()["printed"], json!(["before", "meanwhile", "after"]));
    // of one that fails too, and of what Python itself complains of
    let e = format!("{:#}", k.by("person", "script", json!({"op": "run", "lang": "python", "code": "import subprocess, warnings\nsubprocess.run(['/bin/echo', 'so far'])\nraise ValueError('no luck')"})).unwrap_err());
    assert!(e.contains("ValueError: no luck (line 3)") && e.contains("It printed: so far"), "{e}");
}
/// A script, or a program that it has started, that prints a great deal: it is not held up, not even while a command runs; Pounce keeps the beginning, and no more memory than that.
#[test]
fn who_prints_a_great_deal() {
    if !python() {
        return;
    }
    let k = kit("great", &[Door::Scripts]);
    k.ok("person", "script", json!({"op": "save", "name": "slow", "lang": "python", "code": "import time\ntime.sleep(5)"}));
    let use_ = || sys::process_use(std::process::id() as i32).map_or(0, |u| u.memory);
    let before = use_();
    // (lines, and one that has no end)
    let code = format!(
        "import subprocess, time\nt = time.time()\na = subprocess.Popen('/usr/bin/yes a line of it | /usr/bin/head -c 200000000; echo over > {:?}', shell=True)\nb = subprocess.Popen('/usr/bin/head -c 200000000 /dev/zero', shell=True)\npounce.script.run(name='slow')\nw = [a.poll(), b.poll()]\na.wait()\nb.wait()\nw",
        k.file("over")
    );
    let (run, _) = k.away(&code, 100.0);
    let (end, mut most) = (Instant::now() + Duration::from_secs(120), before);
    let r = loop {
        most = most.max(use_());
        if let Ok(r) = run.recv_timeout(Duration::from_millis(10)) {
            break r.unwrap();
        }
        assert!(Instant::now() < end, "it does not end")
    };
    assert_eq!(r["result"], json!([0, 0]), "they were held up while a command ran");
    let l = r["printed"].as_array().unwrap();
    assert!(l.len() < 20_000 && l.iter().any(|x| x == "a line of it") && l.last().unwrap() == "…", "{} {}", l.len(), l.last().unwrap());
    assert!(most - before < 80 << 20, "Pounce took {} MB for it", (most - before) >> 20);
}
/// Threads of a script each get the answer to their own call; and those that are still at it when its last line is done are waited for, as in every program.
#[test]
fn threads_get_their_own_answers() {
    if !python() {
        return;
    }
    let k = kit("threads", &[Door::Scripts]);
    let r = k.py("import threading, time\nbad = []\ndef ask(i):\n    for n in range(15):\n        name = '%d %d' % (i, n)\n        got = pounce.marker.add(at='0.1', name=name)\n        if name not in str(got) and pounce.call('marker', op='list', nothing=None) is None:\n            bad.append(got)\n        try:\n            pounce.timeline.activate(timeline='none called ' + name)\n            bad.append('went through')\n        except PounceError as e:\n            if name not in str(e):\n                bad.append(str(e))\nl = [threading.Thread(target=ask, args=(i,)) for i in range(6)]\n[t.start() for t in l]\n[t.join() for t in l]\ndef late():\n    time.sleep(1)\n    pounce.timeline.create(name='Late')\n    print('late')\nthreading.Thread(target=late).start()\nbad");
    assert_eq!(r["result"], json!([]));
    assert!(k.timelines().contains(&"Late".to_string()) && r["printed"] == json!(["late"]), "{r}");
}
/// A script that turns into another program has the same time, is stopped like any, and ends as that ends.
#[test]
fn a_script_that_becomes_a_program_is_a_script() {
    if !python() {
        return;
    }
    let k = kit("exec", &[Door::Scripts]);
    let e = |code: &str| format!("{:#}", k.by("person", "script", json!({"op": "run", "lang": "python", "code": code, "timeout": 3})).unwrap_err());
    assert!(e("import os\nos.execv('/bin/sh', ['sh', '-c', 'echo bad; exit 7'])").contains("the script ended: code 7"));
    let t = Instant::now();
    let said = e("import os\nos.execv('/bin/sleep', ['sleep', '20'])");
    assert!(said.contains("did not end within 3 s") && t.elapsed() < Duration::from_secs(12), "{said} {:?}", t.elapsed());
    let (run, _) = k.away("import os\nos.execv('/bin/sh', ['sh', '-c', 'echo it runs; sleep 1.5; echo it is over'])", 60.0);
    let r = run.recv_timeout(Duration::from_secs(30)).unwrap().unwrap();
    assert_eq!(r["printed"], json!(["it runs", "it is over"]));
    assert!(k.app.scripts.list().is_empty());
}
/// Whatever ends a script (Stop, the switch, its time) ends what it has started, whether it ends by itself or not; what does not listen is listed until it is over. (The programs end by themselves after 25 and 9 s.)
#[test]
fn what_it_has_started_ends_with_it() {
    if !python() {
        return;
    }
    let k = kit("ends", &[Door::Scripts]);
    for (how, waits) in [("time", "while True:\n    pounce.project_get()"), ("switch", "while True:\n    pounce.project_get()"), ("stop", "import time\ntime.sleep(30)")] {
        let code = format!("import subprocess\np = subprocess.Popen(['/bin/sleep', '25'])\nopen({:?}, 'w').write(str(p.pid))\n{waits}", k.file(how));
        let (run, _) = k.away(&code, if how == "time" { 4.0 } else { 60.0 });
        until("it has started something", 20.0, || k.pid(how).is_some());
        let pid = k.pid(how).unwrap();
        match how {
            "switch" => k.app.doors.set(&[]),
            "stop" => drop(k.ok("person", "script", json!({"op": "stop"}))),
            _ => {}
        }
        let e = run.recv_timeout(Duration::from_secs(40)).unwrap().unwrap_err();
        assert!(!sys::process_alive(pid), "{how}: {e}, and what it has started goes on");
        assert!(k.app.scripts.list().is_empty() && !e.contains("goes on"), "{how}: {e}");
        k.app.doors.set(&[Door::Scripts]);
    }
    // one that does not listen
    let code = format!("import subprocess, time\np = subprocess.Popen(['/bin/sh', '-c', \"trap '' TERM; echo $$ > {}; for i in 1 2 3 4 5 6 7 8 9; do /bin/sleep 1; done\"])\ntime.sleep(30)", k.file("deaf"));
    let (run, _) = k.away(&code, 60.0);
    until("it has started something", 20.0, || k.pid("deaf").is_some());
    let pid = k.pid("deaf").unwrap();
    k.ok("person", "script", json!({"op": "stop"}));
    let e = run.recv_timeout(Duration::from_secs(40)).unwrap().unwrap_err();
    assert!(sys::process_alive(pid) && e.contains("what it has started does not listen and goes on"), "{e}");
    assert_eq!(k.app.scripts.go_on().len(), 1, "it is in the list");
    until("it is over", 30.0, || k.app.scripts.list().is_empty());
    assert!(!sys::process_alive(pid));
}
/// What a script that has ended well leaves behind goes on, and may print as much as it likes: nobody listens, and it is not ended by that.
#[test]
fn what_it_leaves_behind_goes_on() {
    if !python() {
        return;
    }
    let k = kit("leaves", &[Door::Scripts]);
    let t = Instant::now();
    let r = k.py(&format!("import subprocess\nsubprocess.Popen('/bin/sleep 2; /usr/bin/yes | /usr/bin/head -c 1000000; echo $? > {:?}', shell=True)\nprint('begun')", k.file("over")));
    assert!(t.elapsed() < Duration::from_millis(1900) && r["printed"] == json!(["begun"]), "{r} {:?}", t.elapsed());
    until("it has ended in order", 20.0, || k.read("over").trim() == "0");
}

// ------------------------------------------------------------------ hooks
/// Stop of one by its name: it does not begin behind the one that runs, and the others do; and the next time it runs again.
#[test]
fn one_is_stopped_before_it_begins() {
    let k = kit("stop-one", &[Door::Hooks]);
    k.hook("a", "project.saved", "echo x >> 'HERE/first'; /bin/sleep 2");
    k.hook("b", "project.saved", "echo x >> 'HERE/second'");
    k.hook("c", "project.saved", "echo x >> 'HERE/third'");
    let save = || k.ok("person", "project", json!({"op": "save", "path": k.dir.join("film.pounce")}));
    save();
    until("the first one runs", 20.0, || k.lines("first") == 1);
    let o = k.ok("person", "hook", json!({"op": "stop", "name": "b"}));
    assert_eq!(o["stopped"], 0, "(it did not run yet)");
    assert!(k.app.hooks_settle(Duration::from_secs(30)));
    assert_eq!([k.lines("second"), k.lines("third")], [0, 1]);
    k.ok("person", "param_set", json!({"target": "clip:70", "values": {"opacity": 40}}));
    save();
    assert!(k.app.hooks_settle(Duration::from_secs(30)));
    assert_eq!([k.lines("first"), k.lines("second"), k.lines("third")], [2, 1, 2]);
    // all of them, with one that stands in line behind the event; what comes after that runs
    k.ok("person", "param_set", json!({"target": "clip:70", "values": {"opacity": 50}}));
    save();
    until("the first one runs", 20.0, || k.lines("first") == 3);
    k.ok("person", "hook", json!({"op": "stop"}));
    k.ok("person", "param_set", json!({"target": "clip:70", "values": {"opacity": 60}}));
    save();
    assert!(k.app.hooks_settle(Duration::from_secs(30)));
    assert_eq!([k.lines("first"), k.lines("second"), k.lines("third")], [4, 2, 3]);
    // (a save that is put together with one that stood in line when all was stopped is none of those)
    for i in 0..6 {
        k.ok("person", "param_set", json!({"target": "clip:70", "values": {"opacity": 70 + i}}));
        save();
    }
    k.ok("person", "hook", json!({"op": "stop"}));
    k.ok("person", "param_set", json!({"target": "clip:70", "values": {"opacity": 90}}));
    save();
    assert!(k.app.hooks_settle(Duration::from_secs(40)));
    assert_eq!([k.lines("second"), k.lines("third")], [3, 4]);
}
/// One that waits for its next attempt is among those that run (Stop is beside it), and the switch ends it as well.
#[test]
fn one_that_is_tried_again_is_seen() {
    let k = kit("tries", &[Door::Hooks]);
    k.hook("upload", "render.after", "echo x >> 'HERE/tried'; exit 1");
    k.ok("person", "hook", json!({"op": "set", "name": "upload", "retries": 5}));
    for stop in [true, false] {
        let n = k.lines("tried");
        let app = k.app.clone();
        let (tx, run) = std::sync::mpsc::channel();
        sys::spawn("test", sys::Qos::Utility, move || _ = tx.send(app.call(&Ctx { actor: "person", ..Ctx::none() }, "hook", json!({"op": "test", "name": "upload"})).map(|o| o.json["error"].clone()).unwrap_or_default()));
        // (the rest after the third attempt is two seconds)
        until("three attempts", 30.0, || k.lines("tried") == n + 3);
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(k.app.hooks.running(), ["upload"]);
        assert!(k.app.doors.now().iter().any(|d| d.0 == Door::Hooks && d.1 == "upload"), "the words of the switch");
        if stop {
            assert_eq!(k.ok("person", "hook", json!({"op": "stop", "name": "upload"}))["stopped"], 1)
        } else {
            k.app.doors.set(&[])
        }
        let e: Value = run.recv_timeout(Duration::from_secs(60)).unwrap();
        assert!(e.as_str().unwrap().contains(if stop { "it was stopped; it was not run again" } else { "switched off" }), "{e}");
        assert!(k.app.hooks.running().is_empty() && k.lines("tried") == n + 3, "{}", k.lines("tried"));
    }
}
/// What the person makes under a name that an agent has taken, has nothing of the agent's; what they have made or found good themselves is changed as before.
#[test]
fn what_is_made_by_the_person_is_theirs() {
    let k = kit("theirs", &[Door::Hooks]);
    let f = k.program("tidy.sh", "#!/bin/sh\n");
    let set = |who: &str, name: &str, more: Value| {
        let mut a = json!({"op": "set", "name": name});
        more.as_object().unwrap().iter().for_each(|(k, v)| a[k] = v.clone());
        k.ok(who, "hook", a);
        hooks::all().unwrap().into_iter().find(|h| h.name == name).unwrap()
    };
    // (a notification runs without a review: what it has besides is of no use to it, and would be to a program)
    set("agent:robot", "tidy", json!({"kind": "notify", "args": ["--everything"], "timeout": 500, "retries": 5, "all_jobs": true}));
    let h = set("person", "tidy", json!({"kind": "script", "path": f, "on": ["render.after"]}));
    assert!(h.held().is_none() && h.args.is_empty() && h.timeout == 10.0 && h.retries == 0 && !h.all_jobs && h.by == "person", "{h:?}");
    let h = set("person", "tidy", json!({"args": ["--mine"]}));
    assert!(h.held().is_none() && h.args == ["--mine"]);
    let h = set("person", "tidy", json!({"kind": "script", "timeout": 60}));
    assert!(h.held().is_none() && h.args == ["--mine"], "their own stays: {h:?}");
    // found good, it was read with its arguments
    set("agent:robot", "other", json!({"kind": "script", "path": f, "args": ["--all"]}));
    k.ok("person", "hook", json!({"op": "review", "name": "other"}));
    let h = set("person", "other", json!({"path": f, "timeout": 60}));
    assert!(h.held().is_none() && h.args == ["--all"], "{h:?}");
    // the time alone is no word for what it does
    set("agent:robot", "third", json!({"kind": "script", "path": f, "args": ["--all"]}));
    assert!(set("person", "third", json!({"timeout": 60})).held().is_some());
}
/// For which renders a hook runs is said with what it does.
#[test]
fn a_hook_says_for_which_renders() {
    let h = |on: &[&str], all_jobs| hooks::Hook { on: on.iter().map(|e| e.to_string()).collect(), all_jobs, ..Default::default() }.when();
    assert_eq!(h(&["render.after"], true), "on render.after, for every render, also of agents");
    assert_eq!(h(&["render.before", "render.after"], false), "on render.before, render.after, for renders that you name it for");
    assert_eq!(h(&["project.saved"], true), "on project.saved");
}
/// The hooks of a job are the person's whatever the clock says and wherever the project is saved; not when somebody else has changed what is rendered under which name.
#[test]
fn whose_hooks_they_are_is_no_matter_of_place_and_time() {
    let k = kit("place", &[Door::Hooks]);
    k.hook("publish", "render.after", "true");
    for d in ["one", "two"] {
        std::fs::create_dir_all(k.dir.join(d)).unwrap()
    }
    k.ok("person", "project", json!({"op": "save_as", "path": k.dir.join("one/film.pounce")}));
    k.ok("person", "media_location", json!({"op": "set", "values": {"renders": "Renders"}}));
    k.ok("person", "render", json!({"op": "set", "job": "job:0", "values": {"kind": "audio_only", "audio": "pcm24", "file_name": "{timeline} {date} {time}{second}"}}));
    k.ok("person", "param_set", json!({"target": "job:0", "values": {"hooks": "publish"}}));
    let job = k.ok("person", "render", json!({"op": "add", "start": false}))["job"].as_str().unwrap().to_string();
    let id: Id = job.trim_start_matches("job:").parse().unwrap();
    let theirs = || [pn_commands::tools::hooks_of_person(&k.app, 0), pn_commands::tools::hooks_of_person(&k.app, id)];
    assert_eq!(theirs(), [true; 2]);
    std::thread::sleep(Duration::from_millis(1100));
    assert_eq!(theirs(), [true; 2], "a second later");
    k.ok("person", "project", json!({"op": "save_as", "path": k.dir.join("two/film.pounce")}));
    assert_eq!(theirs(), [true; 2], "saved elsewhere");
    // (known of the file as well: opened again, it is the person's)
    k.ok("person", "project", json!({"op": "save"}));
    k.ok("person", "project", json!({"op": "open", "path": k.dir.join("two/film.pounce")}));
    assert_eq!(theirs(), [true; 2], "opened again");
    let t = k.app.project().active_sequence;
    k.ok("person", "param_set", json!({"target": format!("timeline:{t}"), "values": {"name": "By the person"}}));
    assert_eq!(theirs(), [true; 2], "the person has given the timeline another name");
    k.ok("agent:robot", "param_set", json!({"target": format!("timeline:{t}"), "values": {"name": "By an agent"}}));
    assert_eq!(theirs(), [false; 2], "an agent has");
}

// ------------------------------------------------------------------ the library of scripts
/// What was found good of a text is taken back with all that it was found good for, and nothing else is.
#[test]
fn what_is_asked_about_again() {
    let k = kit("again", &[Door::Scripts]);
    let py = scripts::Lang::Python;
    for (name, code) in [("Tidy", "print(args)"), ("Other", "print(args, 2)")] {
        k.ok(if name == "Tidy" { "agent:robot" } else { "agent:other" }, "script", json!({"op": "save", "name": name, "lang": "python", "code": code}));
        for a in [json!({}), json!({"n": 1}), json!({"n": 2})] {
            k.ok("person", "script", json!({"op": "review", "name": name, "args": a}));
        }
    }
    let good = |code: &str| [Value::Null, json!({}), json!({"n": 1}), json!({"n": 2}), json!({"n": 3})].map(|a| scripts::reviewed_run(py, code, &a));
    assert_eq!(good("print(args)"), [true, true, true, true, false]);
    k.app.forget_agent("robot");
    assert_eq!(good("print(args)"), [false; 5]);
    assert!(!scripts::reviewed(py, "print(args)"));
    assert_eq!(good("print(args, 2)"), [true, true, true, true, false], "that of another agent");
}
/// A name in one line, with nothing in it that is not seen: whoever keeps it.
#[test]
fn names_are_what_they_look_like() {
    let k = kit("names", &[Door::Scripts]);
    for who in ["person", "agent:robot"] {
        for name in ["Tidy\nup", "Tidy\u{202e}pu", "Tidy\u{200b}", "Tidy\tup", "Tidy  up"] {
            let e = k.by(who, "script", json!({"op": "save", "name": name, "lang": "javascript", "code": "1"})).unwrap_err();
            assert!(format!("{e:#}").contains("one line"), "{e:#}");
        }
    }
    k.ok("person", "script", json!({"op": "save", "name": " 整理 (2) é ", "lang": "javascript", "code": "1"}));
    assert_eq!(k.ok("person", "script", json!({"op": "list"}))["scripts"][0]["name"], "整理 (2) é");
}
