//! Hooks (out-notify-hooks). What is called is a script and a server of this test, on this Mac; nothing is sent anywhere else, no sound is made.
use pn_base::*;
use pn_commands::doors::Door;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Kit {
    app: Arc<App>,
    dir: PathBuf,
    _home: Home,
}
fn kit(name: &str) -> Kit {
    let home = Home::new();
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("hooks-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project { next_id: 100, name: "Film".into(), ..Default::default() };
    let t = Arc::new(Track { id: 60, kind: TrackKind::Audio, ..Default::default() });
    let clip = Clip { id: 70, kind: ClipKind::Title, dur: Time::from_secs(0.4), ..Default::default() };
    let v = Arc::new(Track { id: 61, kind: TrackKind::Video, clips: vec![Arc::new(clip)], ..Default::default() });
    let id = p.add_sequence(Sequence { name: "Cut".into(), rate: FrameRate::new(25, 1), audio: vec![t], video: vec![v], ..Default::default() });
    p.active_sequence = id;
    pn_commands::doors::with_all(); // what this version holds back is tested as if it were there
    let app = App::new(Engine::with(Document::new(p)));
    app.doors.set(&[Door::Hooks]);
    Kit { app, dir: dir.canonicalize().unwrap(), _home: home }
}
impl Kit {
    fn by(&self, actor: &str, tool: &str, a: Value) -> Result<Value> {
        self.app.call(&Ctx { actor, ..Ctx::none() }, tool, a).map(|o| o.json)
    }
    fn ok(&self, actor: &str, tool: &str, a: Value) -> Value {
        self.by(actor, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    fn script(&self, name: &str, text: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let f = self.dir.join(name);
        std::fs::write(&f, text).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        f
    }
    /// A render of the sound alone, to its end.
    fn render(&self, name: &str, hooks: Value) -> Value {
        let j = self.ok("person", "render", json!({"op": "add", "path": self.dir.join(name), "settings": {"kind": "audio_only", "audio": "pcm24", "hooks": hooks}}));
        let id = j["job"].clone();
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            let s = self.ok("person", "job", json!({"op": "wait", "job": id, "timeout": 5}));
            if matches!(s["state"].as_str(), Some("done" | "failed" | "cancelled")) {
                assert!(self.app.hooks_settle(Duration::from_secs(40)));
                return s;
            }
            assert!(Instant::now() < end, "{s}");
        }
    }
    fn lines(&self, f: &str) -> Vec<Value> {
        let t = std::fs::read_to_string(self.dir.join(f)).unwrap_or_default();
        t.lines().map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{l}: {e}"))).collect()
    }
    fn log(&self) -> Vec<(String, String, bool, String)> {
        self.app.hooks.log().into_iter().map(|r| (r.hook, r.event, r.ok, r.error)).collect()
    }
}
/// Once per event, with JSON that is JSON: before, after; failed and cancelled are events of their own; the JSON of a render says what it made.
#[test]
fn a_script_is_called_once_for_each_event() {
    let k = kit("once");
    let out = k.dir.join("calls.jsonl");
    let f = k.script("hook.sh", &format!("#!/bin/sh\ncat >> '{o}'\nprintf '\\n' >> '{o}'\nprintf '%s %s\\n' \"$POUNCE_EVENT\" \"$POUNCE_FILE\" >> '{o}.env'\n", o = out.display()));
    k.ok("person", "hook", json!({"op": "set", "name": "upload", "kind": "script", "path": f, "on": ["render.before", "render.after", "render.failed"]}));
    let s = k.render("a.wav", json!(["upload"]));
    assert_eq!(s["state"], "done");
    let l = k.lines("calls.jsonl");
    assert_eq!(l.iter().map(|v| v["event"].as_str().unwrap()).collect::<Vec<_>>(), ["render.before", "render.after"], "{l:?}");
    assert_eq!(l[1]["job"]["path"], json!(k.dir.join("a.wav")));
    assert!(l[1]["job"]["bytes"].as_u64().unwrap() > 1000 && l[1]["job"]["state"] == "done" && l[1]["job"]["project"] == "Film", "{}", l[1]);
    assert!(l[0]["job"]["bytes"] == 0 && l[0]["at"].as_u64().unwrap() > 1_700_000_000);
    let env = std::fs::read_to_string(k.dir.join("calls.jsonl.env")).unwrap();
    assert!(env.contains(&format!("render.after {}", k.dir.join("a.wav").display())), "{env}");
    // a job that does not name it: nothing; one for all jobs: every one
    k.render("b.wav", json!([]));
    assert_eq!(k.lines("calls.jsonl").len(), 2);
    k.ok("person", "hook", json!({"op": "set", "name": "upload", "all_jobs": true}));
    k.render("c.wav", json!(""));
    k.render("d.wav", json!("upload"));
    assert_eq!(k.lines("calls.jsonl").len(), 6, "named and for all is once");
    // one that fails is told of as failed
    std::fs::write(k.dir.join("e.wav"), "x").unwrap();
    let j = k.ok("person", "render", json!({"op": "add", "path": k.dir.join("e.wav"), "overwrite": true, "start": false, "settings": {"kind": "audio_only", "audio": "pcm24"}}));
    std::fs::remove_file(k.dir.join("e.wav")).unwrap();
    std::fs::create_dir(k.dir.join("e.wav")).unwrap();
    let _ = k.by("person", "render", json!({"op": "start", "job": j["job"], "force": true, "overwrite": true}));
    let end = Instant::now() + Duration::from_secs(30);
    while !k.lines("calls.jsonl").iter().any(|v| v["event"] == "render.failed") && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50))
    }
    // the job: hooks are kept with it by name alone
    let p = serde_json::to_string(&*k.app.project()).unwrap();
    assert!(p.contains("\"upload\"") && !p.contains("hook.sh"), "what a hook does is in no project");
    // projects
    k.ok("person", "hook", json!({"op": "set", "name": "kept", "kind": "script", "path": f, "on": ["project.saved", "project.opened"]}));
    let film = k.dir.join("film.pounce");
    k.ok("person", "project", json!({"op": "save_as", "path": film}));
    assert!(k.app.hooks_settle(Duration::from_secs(20)));
    let last = k.lines("calls.jsonl").pop().unwrap();
    assert_eq!((&last["event"], &last["project"]["path"]), (&json!("project.saved"), &json!(film)), "{last}");
    k.ok("person", "project", json!({"op": "new", "path": k.dir.join("other.pounce")}));
    k.ok("person", "project", json!({"op": "open", "path": film}));
    assert!(k.app.hooks_settle(Duration::from_secs(20)));
    assert_eq!(k.lines("calls.jsonl").iter().filter(|v| v["event"] == "project.opened").count(), 1);
}
/// A hook that fails, does not end, is not there or is not a program never holds up a render, and is said.
#[test]
fn a_bad_hook_never_blocks_a_render() {
    let k = kit("bad");
    let fails = k.script("fails.sh", "#!/bin/sh\necho no luck >&2\nexit 3\n");
    let hangs = k.script("hangs.sh", "#!/bin/sh\necho $$ > \"$(dirname \"$0\")/pid\"\nexec /bin/sleep 600\n");
    let noise = k.script("noise.sh", "#!/bin/sh\nexec </dev/null\nyes >&2\n");
    let none = k.script("none.sh", "not a program");
    for (n, f, retries, time) in [("fails", &fails, 2, 5), ("hangs", &hangs, 3, 1), ("noise", &noise, 0, 1), ("none", &none, 0, 1)] {
        k.ok("person", "hook", json!({"op": "set", "name": n, "kind": "script", "path": f, "on": ["render.before", "render.after"], "retries": retries, "timeout": time}));
    }
    std::fs::remove_file(&none).unwrap();
    let t = Instant::now();
    let s = k.render("a.wav", json!(["fails", "hangs", "noise", "none", "nobody"]));
    assert_eq!(s["state"], "done", "{s}");
    assert!(t.elapsed() < Duration::from_secs(45), "{:?}", t.elapsed());
    let l = k.log();
    let of = |h: &str, e: &str| l.iter().filter(|x| x.0 == h && x.1 == e).cloned().collect::<Vec<_>>();
    for e in ["render.before", "render.after"] {
        let f = of("fails", e);
        assert!(f.len() == 1 && !f[0].2 && f[0].3.contains("no luck") && f[0].3.contains("3"), "{f:?}");
        assert!(of("hangs", e)[0].3.contains("did not end within 1 s"), "{l:?}");
        assert!(!of("noise", e)[0].2, "{l:?}");
        // it was taken away: another one than was reviewed
        assert!(of("none", e)[0].3.contains("reviewed"), "{l:?}");
    }
    assert!(of("nobody", "render.before")[0].3.contains("no hook 'nobody'"));
    let ran = k.app.hooks.log();
    assert_eq!(ran.iter().find(|r| r.hook == "fails").unwrap().attempts, 3, "two further attempts");
    assert_eq!(ran.iter().find(|r| r.hook == "hangs").unwrap().attempts, 1, "what may still go on is not begun again");
    // and it was asked to end
    let pid: i32 = std::fs::read_to_string(k.dir.join("pid")).unwrap().trim().parse().unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    while sys::process_alive(pid) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50))
    }
    assert!(!sys::process_alive(pid));
    // cancelled while a hook goes on before it: it ends at once
    k.ok("person", "hook", json!({"op": "set", "name": "hangs", "timeout": 20}));
    let j = k.ok("person", "render", json!({"op": "add", "path": k.dir.join("b.wav"), "settings": {"kind": "audio_only", "audio": "pcm24", "hooks": "hangs"}}));
    std::thread::sleep(Duration::from_millis(400));
    let t = Instant::now();
    k.ok("person", "render", json!({"op": "cancel", "job": j["job"]}));
    let end = Instant::now() + Duration::from_secs(10);
    while k.ok("person", "job", json!({"op": "get", "job": j["job"]}))["state"] != "cancelled" && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20))
    }
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
}
/// A server of this test: what it gets, and how it answers.
fn server(answers: Vec<u16>) -> (u16, Arc<Mutex<Vec<(String, Value)>>>) {
    let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = l.local_addr().unwrap().port();
    let got = Arc::new(Mutex::new(vec![]));
    let g = got.clone();
    std::thread::spawn(move || {
        for (i, s) in l.incoming().flatten().enumerate() {
            let mut r = BufReader::new(s.try_clone().unwrap());
            let (mut head, mut n) = (String::new(), 0usize);
            loop {
                let mut x = String::new();
                if r.read_line(&mut x).unwrap_or(0) == 0 || x == "\r\n" {
                    break;
                }
                if let Some(v) = x.to_ascii_lowercase().strip_prefix("content-length:") {
                    n = v.trim().parse().unwrap()
                }
                head += &x
            }
            let mut b = vec![0; n];
            if r.read_exact(&mut b).is_err() {
                continue;
            }
            g.lock().unwrap().push((head, serde_json::from_slice(&b).unwrap()));
            let code = answers.get(i).copied().unwrap_or(204);
            let more = if code == 302 { "Location: http://127.0.0.1:1/\r\n" } else { "" };
            let _ = (&s).write_all(format!("HTTP/1.1 {code} X\r\n{more}Content-Length: 0\r\nConnection: close\r\n\r\n").as_bytes());
        }
    });
    (port, got)
}
#[test]
fn a_webhook_gets_the_job_and_is_tried_again() {
    let k = kit("web");
    let (port, got) = server(vec![500, 503, 204, 302]);
    k.ok("person", "hook", json!({"op": "set", "name": "web", "kind": "webhook", "url": format!("http://127.0.0.1:{port}/job"), "on": ["render.after"], "retries": 4}));
    k.render("a.wav", json!("web"));
    let g = got.lock().unwrap().clone();
    assert_eq!(g.len(), 3, "until it was taken");
    assert!(g[0].0.starts_with("POST /job HTTP/1.1") && g[0].0.to_lowercase().contains("content-type: application/json") && g[0].0.contains("X-Pounce-Event: render.after"), "{}", g[0].0);
    assert!(g[2].1["event"] == "render.after" && g[2].1["job"]["path"] == json!(k.dir.join("a.wav")));
    assert!(k.log().iter().any(|l| l.0 == "web" && l.2));
    // it goes where it was reviewed to go, and nowhere else
    k.ok("person", "hook", json!({"op": "set", "name": "web", "retries": 0}));
    k.render("b.wav", json!("web"));
    assert!(!k.log().last().unwrap().2, "{:?}", k.log());
    // nobody there
    k.ok("person", "hook", json!({"op": "set", "name": "web", "url": "http://127.0.0.1:9/x", "timeout": 2}));
    let s = k.render("c.wav", json!("web"));
    assert!(s["state"] == "done" && !k.log().last().unwrap().2);
    for bad in ["http://example.com/x", "https://me:secret@example.com/", "file:///etc/hosts"] {
        assert!(k.by("person", "hook", json!({"op": "set", "name": "w2", "kind": "webhook", "url": bad})).is_err(), "{bad}");
    }
    // what Pounce connects to is said
    k.ok("person", "hook", json!({"op": "set", "name": "away", "kind": "webhook", "url": "https://hooks.example.com/x", "on": ["render.failed"]}));
    assert_eq!(k.ok("person", "prefs", json!({"op": "get", "keys": ["network"]}))["network"]["connects_to"], json!(["hooks.example.com"]));
}
/// Off by itself; what an agent makes does nothing before a person has reviewed it, as it is then; an agent cannot, nor a script of the command line.
#[test]
fn only_what_a_person_has_reviewed_runs() {
    let k = kit("review");
    let mark = k.dir.join("ran");
    let f = k.script("x.sh", &format!("#!/bin/sh\necho x >> '{}'\n", mark.display()));
    k.app.doors.set(&[]);
    k.ok("person", "hook", json!({"op": "set", "name": "mine", "kind": "script", "path": f, "all_jobs": true, "on": ["render.after", "project.saved"]}));
    k.render("a.wav", json!("mine"));
    assert!(!mark.exists(), "they are off");
    assert!(k.log().iter().any(|l| l.3.contains("off on this Mac")));
    assert!(format!("{:#}", k.by("person", "hook", json!({"op": "test", "name": "mine"})).unwrap_err()).contains("off on this Mac"));
    k.app.doors.set(&[Door::Hooks]);
    // an agent's
    let o = k.ok("agent:robot", "hook", json!({"op": "set", "name": "theirs", "kind": "script", "path": f, "all_jobs": true}));
    assert!(o["hook"]["runs"] == false && o["hook"]["why"].as_str().unwrap().contains("not reviewed"), "{o}");
    k.ok("person", "hook", json!({"op": "remove", "name": "mine"}));
    k.render("b.wav", json!("theirs"));
    assert!(!mark.exists());
    for who in ["agent:robot", "cli"] {
        let e = format!("{:#}", k.by(who, "hook", json!({"op": "review", "name": "theirs"})).unwrap_err());
        assert!(e.contains("only the person"), "{e}");
    }
    let hash = o["hook"]["hash"].clone();
    assert!(k.by("person", "hook", json!({"op": "review", "name": "theirs", "hash": "another"})).is_err());
    k.ok("person", "hook", json!({"op": "review", "name": "theirs", "hash": hash}));
    k.render("c.wav", json!("theirs"));
    assert_eq!(std::fs::read_to_string(&mark).unwrap(), "x\n");
    // its script is another one now
    std::fs::write(&f, format!("#!/bin/sh\necho y >> '{}'\n", mark.display())).unwrap();
    k.render("d.wav", json!("theirs"));
    assert_eq!(std::fs::read_to_string(&mark).unwrap(), "x\n");
    assert!(k.log().last().unwrap().3.contains("was changed"), "{:?}", k.log().last());
    // an agent that changes a hook of the person: it is not reviewed any more
    k.ok("person", "hook", json!({"op": "set", "name": "theirs", "kind": "script", "path": f}));
    k.app.allow("replace").unwrap();
    k.ok("agent:robot", "hook", json!({"op": "set", "name": "theirs", "args": ["more"]}));
    let l = k.ok("person", "hook", json!({"op": "list"}));
    assert_eq!(l["hooks"][0]["runs"], false, "{l}");
    // a hook that an agent made and that only shows something needs nobody's word
    k.ok("agent:robot", "hook", json!({"op": "set", "name": "say", "kind": "notify", "on": ["render.after"], "all_jobs": true}));
    k.render("e.wav", json!(""));
    assert!(k.app.hooks.notices().iter().any(|n| n.0 == "Render done" && n.1.contains("e.wav")));
    // a rehearsal makes nothing
    let o = k.ok("person", "hook", json!({"op": "set", "name": "dry", "kind": "notify", "dry_run": true}));
    assert!(o["dry_run"] == true && k.ok("person", "hook", json!({"op": "list"}))["hooks"].as_array().unwrap().iter().all(|h| h["name"] != "dry"));
    // what is there by itself: without being made
    k.ok("person", "hook", json!({"op": "remove", "name": "say"}));
    k.app.hooks.notices();
    k.render("f.wav", json!(["notify", "sound"]));
    assert!(k.app.hooks.notices().len() == 1 && k.log().iter().any(|l| l.0 == "sound" && l.2));
    // a file of a newer Pounce is neither read nor written over
    let kept = support_dir().join("Hooks.json");
    std::fs::write(&kept, r#"{"format": "pounce-hooks", "version": 9, "hooks": []}"#).unwrap();
    assert!(k.by("person", "hook", json!({"op": "set", "name": "z"})).is_err());
    assert!(std::fs::read_to_string(&kept).unwrap().contains("9"));
}
/// A server that takes the job and never answers: the webhook ends with its time and says so.
#[test]
fn a_webhook_that_is_never_answered_ends_with_its_time() {
    let k = kit("mute");
    let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = l.local_addr().unwrap().port();
    k.ok("person", "hook", json!({"op": "set", "name": "web", "kind": "webhook", "url": format!("http://127.0.0.1:{port}/x"), "timeout": 2}));
    // (it lets go after a while, so that nothing waits for ever)
    let held = std::thread::spawn(move || {
        let s = l.accept().map(|x| x.0);
        std::thread::sleep(Duration::from_secs(14));
        drop(s)
    });
    let t = Instant::now();
    let o = k.ok("person", "hook", json!({"op": "test", "name": "web"}));
    assert!(o["ok"] == false && t.elapsed() < Duration::from_secs(9), "{:?} {o}", t.elapsed());
    held.join().unwrap();
}
