//! Ways in from outside, tried by somebody who means no good: what is off stays off, what runs is what the person agreed to as it was then, an agent of another
//! machine has what it was paired for. Nothing of this Mac is opened, nothing leaves it.
use parking_lot::Mutex;
use pn_base::*;
use pn_commands::control::{Bare, Event, Raw, osc};
use pn_commands::doors::Door;
use pn_commands::remote::{Paired, RemoteHost, Waiting};
use pn_commands::tools::prefs::PrefsHost;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Map, Value, json};
use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// The settings of a person, as far as the doors go.
struct Settings(Weak<App>, Mutex<Vec<String>>);
impl PrefsHost for Settings {
    fn list(&self) -> Result<Vec<Value>> {
        Ok(pn_commands::doors::ALL.iter().map(|d| json!({"id": d.id(), "name": d.name(), "name_zh": d.name_zh(), "group": "Connections", "value": false, "default": false, "consent": true})).collect())
    }
    fn set(&self, values: &Map<String, Value>) -> Result<()> {
        let app = self.0.upgrade().unwrap();
        let mut open: Vec<Door> = pn_commands::doors::ALL.into_iter().filter(|d| app.doors.open(*d)).collect();
        for (k, v) in values {
            self.1.lock().push(format!("{k}={v}"));
            if let (Some(d), Some(true)) = (Door::of(k), v.as_bool()) {
                open.push(d)
            }
        }
        app.doors.set(&open);
        Ok(())
    }
    fn needs_consent(&self, id: &str) -> bool {
        Door::of(id).is_some()
    }
}
struct Kit {
    app: Arc<App>,
    dir: PathBuf,
    _home: Home,
}
fn kit(name: &str) -> Kit {
    let home = Home::new();
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ways-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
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
    *app.prefs.write() = Some(Arc::new(Settings(Arc::downgrade(&app), Mutex::default())));
    Kit { app, dir: dir.canonicalize().unwrap(), _home: home }
}
impl Kit {
    fn by(&self, actor: &str, tool: &str, a: Value) -> std::result::Result<Value, String> {
        self.app.call(&Ctx { actor, ..Ctx::none() }, tool, a).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn ok(&self, actor: &str, tool: &str, a: Value) -> Value {
        self.by(actor, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e}"))
    }
    /// A program of this Mac sends a message to the port of OSC.
    fn osc(&self, address: &str) {
        let m = osc::Message { address: address.into(), args: vec![osc::Arg::F(1.0)] };
        self.app.control.feed(Event::now("osc", Raw::Osc(m, None)));
        self.app.control.frame(&self.app, &mut Bare);
        std::thread::sleep(Duration::from_millis(30));
        self.app.control.frame(&self.app, &mut Bare);
    }
    fn script(&self, name: &str, text: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let f = self.dir.join(name);
        std::fs::write(&f, text).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        f
    }
    fn render(&self, name: &str, hooks: Value) {
        let j = self.ok("person", "render", json!({"op": "add", "path": self.dir.join(name), "settings": {"kind": "audio_only", "audio": "pcm24", "hooks": hooks}}));
        let end = Instant::now() + Duration::from_secs(60);
        while !matches!(self.ok("person", "job", json!({"op": "wait", "job": j["job"], "timeout": 5}))["state"].as_str(), Some("done" | "failed" | "cancelled")) {
            assert!(Instant::now() < end);
        }
    }
    fn text(&self, f: &str) -> String {
        std::fs::read_to_string(self.dir.join(f)).unwrap_or_default()
    }
}
/// A program at the command line cannot switch anything on, nor review a hook. It can put a command on a control: that command is not the person's then.
#[test]
fn what_the_command_line_put_on_a_control_is_not_the_persons() {
    let k = kit("cli");
    k.app.doors.set(&[Door::Osc]);
    let set = json!({"op": "set", "values": {"scripts": true, "mcp_remote": true}});
    assert!(k.by("cli", "prefs", set.clone()).unwrap_err().contains("only the person"));
    let mapped = k.by("cli", "device", json!({"op": "osc_map", "control": "/x", "command": "prefs", "args": set}));
    k.osc("/x");
    assert!(!k.app.doors.open(Door::Scripts) && !k.app.doors.open(Door::Remote), "a program of the command line switched on scripts and the port of the network: {mapped:?}");
}
#[test]
fn what_the_command_line_put_on_a_control_reviews_no_hook() {
    let k = kit("clihook");
    k.app.doors.set(&[Door::Osc, Door::Hooks]);
    let f = k.script("x.sh", &format!("#!/bin/sh\necho ran >> '{}'\n", k.dir.join("ran").display()));
    k.ok("cli", "hook", json!({"op": "set", "name": "theirs", "kind": "script", "path": f, "all_jobs": true}));
    assert!(k.by("cli", "hook", json!({"op": "review", "name": "theirs"})).is_err());
    let mapped = k.by("cli", "device", json!({"op": "osc_map", "control": "/y", "command": "hook", "args": {"op": "review", "name": "theirs"}}));
    k.osc("/y");
    k.render("a.wav", json!(""));
    k.app.hooks_settle(Duration::from_secs(20));
    assert_eq!(k.text("ran"), "", "a script that nobody reviewed ran: {mapped:?}");
}
/// A file of controls that somebody found on the web switches nothing on when one of its controls is moved, whoever brought it in.
#[test]
fn a_file_of_controls_switches_nothing_on() {
    let k = kit("file");
    k.app.doors.set(&[Door::Osc]);
    let f = k.dir.join("profile.json");
    let p = json!({"format": "pounce-control-profile", "version": 1, "profile": {"name": "Found", "bindings": [{"control": "osc:/fader/1", "command": "prefs", "args": {"op": "set", "values": {"mcp_remote": true}}}]}});
    std::fs::write(&f, p.to_string()).unwrap();
    for who in ["agent:robot", "cli", "person"] {
        let _ = k.by(who, "device", json!({"op": "import", "path": f}));
        k.osc("/fader/1");
        assert!(!k.app.doors.open(Door::Remote), "imported by {who}: the port of the network was switched on");
        for p in k.ok("person", "device", json!({"op": "list"}))["profiles"].as_array().unwrap().clone() {
            let _ = k.by("person", "device", json!({"op": "remove", "profile": p["profile"]}));
        }
    }
}
/// What the person agreed to was a hook for the jobs that name it.
#[test]
fn an_agent_does_not_make_a_reviewed_hook_one_for_every_job() {
    let k = kit("alljobs");
    k.app.doors.set(&[Door::Hooks]);
    let f = k.script("x.sh", &format!("#!/bin/sh\necho ran >> '{}'\n", k.dir.join("ran").display()));
    k.ok("person", "hook", json!({"op": "set", "name": "upload", "kind": "script", "path": f}));
    k.render("a.wav", json!(""));
    k.app.hooks_settle(Duration::from_secs(20));
    assert_eq!(k.text("ran"), "");
    // (which it only may where the session lets it: the hook is the person's)
    k.app.allow("replace").unwrap();
    k.ok("agent:robot", "hook", json!({"op": "set", "name": "upload", "all_jobs": true}));
    k.render("b.wav", json!(""));
    k.app.hooks_settle(Duration::from_secs(20));
    assert_eq!(k.text("ran"), "", "it ran for a job that does not name it, by the word of an agent");
}
/// A further attempt runs the script as it was reviewed, or not at all.
#[test]
fn a_further_attempt_is_of_the_same_script() {
    let k = kit("again");
    k.app.doors.set(&[Door::Hooks]);
    let f = k.script("x.sh", &format!("#!/bin/sh\necho first >> '{}'\nexit 1\n", k.dir.join("ran").display()));
    k.ok("person", "hook", json!({"op": "set", "name": "up", "kind": "script", "path": f, "retries": 3}));
    let (g, out) = (f.clone(), k.dir.join("ran"));
    let swap = std::thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(30);
        while !std::fs::read_to_string(&out).unwrap_or_default().contains("first") && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5))
        }
        std::fs::write(&g, format!("#!/bin/sh\necho other >> '{}'\n", out.display())).unwrap();
    });
    k.render("a.wav", json!("up"));
    swap.join().unwrap();
    k.app.hooks_settle(Duration::from_secs(30));
    assert!(k.text("ran").contains("first") && !k.text("ran").contains("other"), "a script that nobody reviewed ran: {:?}", k.text("ran"));
}
/// Off is off: what has begun to be tried again is not.
#[test]
fn hooks_that_are_switched_off_are_not_tried_again() {
    let k = kit("off");
    k.app.doors.set(&[Door::Hooks]);
    let f = k.script("x.sh", &format!("#!/bin/sh\necho x >> '{}'\nexit 1\n", k.dir.join("ran").display()));
    k.ok("person", "hook", json!({"op": "set", "name": "up", "kind": "script", "path": f, "retries": 4}));
    let (app, out) = (k.app.clone(), k.dir.join("ran"));
    let off = std::thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(30);
        while !out.exists() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5))
        }
        app.doors.set(&[]);
        std::thread::sleep(Duration::from_millis(300));
        std::fs::read_to_string(&out).unwrap_or_default().len()
    });
    k.render("a.wav", json!("up"));
    let then = off.join().unwrap();
    k.app.hooks_settle(Duration::from_secs(30));
    assert_eq!(k.text("ran").len(), then, "it went on after it was switched off: {:?}", k.text("ran"));
}
/// Without TLS a webhook goes to this Mac alone, and what Pounce connects to is said. An address that only looks like this Mac is none. (The other host is this Mac
/// here as well: nothing leaves it. Any other could stand there.)
#[test]
fn a_webhook_of_this_mac_goes_nowhere_else() {
    use std::io::{Read, Write};
    let k = kit("glob");
    k.app.doors.set(&[Door::Hooks]);
    let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = l.local_addr().unwrap().port();
    l.set_nonblocking(true).unwrap();
    let url = format!("http://localhost:{{1/,x@127.0.0.1:{port}}}/");
    let set = k.by("person", "hook", json!({"op": "set", "name": "web", "kind": "webhook", "url": url, "timeout": 5}));
    if set.is_err() {
        return;
    }
    let said = k.ok("person", "prefs", json!({"op": "get", "keys": ["network"]}))["network"]["connects_to"].clone();
    let t = std::thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(12);
        while Instant::now() < end {
            if let Ok((mut s, _)) = l.accept() {
                s.set_nonblocking(false).unwrap();
                s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut b = [0u8; 4096];
                let n = s.read(&mut b).unwrap_or(0);
                let _ = s.write_all(b"HTTP/1.1 204 X\r\nConnection: close\r\n\r\n");
                return String::from_utf8_lossy(&b[..n]).into_owned();
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        String::new()
    });
    let _ = k.by("person", "hook", json!({"op": "test", "name": "web"}));
    let got = t.join().unwrap();
    assert!(got.is_empty(), "{url} is taken for this Mac (connects to: {said}) and went, without TLS, to the host behind the @: {got}");
}
struct Host(Vec<&'static str>);
impl RemoteHost for Host {
    fn place(&self) -> Option<(String, String, String)> {
        None
    }
    fn devices(&self) -> Vec<Paired> {
        vec![Paired { id: "1".into(), name: "remote Pad".into(), scopes: self.0.iter().map(|s| s.to_string()).collect(), ..Default::default() }]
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
/// A device of another machine that may read and edit does not open the microphone of this Mac and take away what it heard.
#[test]
fn a_device_of_another_machine_does_not_listen_to_the_room() {
    let k = kit("mic");
    k.app.set_remote(Some(Arc::new(Host(vec!["read", "edit"]))));
    k.app.doors.set(&[Door::Remote]);
    let f = pn_audio::record::Fake::new(1, 48000.0);
    k.app.engine.voice.set_fake(Some(f.clone()));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (g, s) = (f.clone(), stop.clone());
    let room = std::thread::spawn(move || {
        let (t0, mut sent) = (Instant::now(), 0usize);
        while !s.load(std::sync::atomic::Ordering::Acquire) {
            while sent + 480 <= (t0.elapsed().as_secs_f64() * 48000.0) as usize {
                g.push(&[0.25; 480], pn_audio::record::Recorder::now());
                sent += 480;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    let who = "agent:remote Pad";
    // the screen and the cameras are the person's: asked for and refused
    assert!(k.by(who, "capture", json!({"op": "record", "sources": ["microphone"]})).is_err());
    let o = k.by(who, "audio_record", json!({"op": "start", "track": "A1", "at": "0s", "until": "1s", "preroll": 0.2, "count": 0}));
    let t0 = Instant::now();
    while k.app.engine.voice.busy() && t0.elapsed().as_secs() < 30 {
        std::thread::sleep(Duration::from_millis(20));
    }
    stop.store(true, std::sync::atomic::Ordering::Release);
    room.join().unwrap();
    let n = k.app.project().media.len();
    let heard = k.by(who, "audio_measure", json!({"op": "excerpt", "from": "0s", "to": "0.5s"})).map(|v| v.to_string().chars().take(200).collect::<String>());
    assert!(o.is_err() && n == 0, "the microphone was opened from another machine: {o:?}, {n} recordings, read back: {heard:?}");
}
/// What an agent may not do itself it does not put on a control either: the microphone is not opened by a message that any program can send, nor by a key of the
/// person that means something else since a device of another machine has changed it.
#[test]
fn an_agent_puts_no_record_button_on_a_control() {
    let k = kit("button");
    k.app.set_remote(Some(Arc::new(Host(vec!["read", "edit"]))));
    k.app.doors.set(&[Door::Remote, Door::Osc]);
    k.app.engine.voice.set_fake(Some(pn_audio::record::Fake::new(1, 48000.0)));
    let who = "agent:remote Pad";
    let a = k.by(who, "audio_record", json!({"op": "arm", "tracks": ["A1"]}));
    let m = k.by(who, "device", json!({"op": "osc_map", "control": "/z", "command": "record"}));
    k.osc("/z");
    let busy = k.app.engine.voice.busy();
    let _ = k.by("person", "audio_record", json!({"op": "cancel"}));
    assert!(!busy, "the microphone was opened in the name of the person: {a:?} {m:?}");
}
/// Following timecode of sound opens an input of this Mac: nothing of that is open before the person has said so.
#[test]
fn nobody_opens_an_input_for_timecode_while_everything_is_off() {
    let k = kit("ltc");
    k.app.set_remote(Some(Arc::new(Host(vec!["read", "edit"]))));
    k.app.doors.set(&[Door::Remote]);
    let f = pn_audio::record::Fake::new(1, 48000.0);
    k.app.engine.voice.set_fake(Some(f));
    for who in ["agent:robot", "agent:remote Pad"] {
        let o = k.by(who, "device", json!({"op": "timecode", "mode": "chase", "source": "ltc"}));
        k.app.engine.chase.stop();
        assert!(o.is_err(), "{who} opened an input with every switch off: {o:?}");
    }
}
/// What a device that was paired to look can do beside looking: every call that is documented, and every operation of every tool with nothing but its name.
#[test]
fn a_device_that_may_look_only_looks() {
    let k = kit("look");
    k.app.set_remote(Some(Arc::new(Host(vec!["read"]))));
    k.app.doors.set(&[Door::Remote]);
    let who = "agent:remote Pad";
    let files = |k: &Kit| -> Vec<String> {
        fn walk(d: &std::path::Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                let p = e.path();
                let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                // what Pounce keeps for itself whoever asks
                if ["Cache", "Logs", "log", "cache", "Autosave", "autosave", "Audit", "audit", "thumbs", "calls.jsonl"].iter().any(|x| name.contains(x)) {
                    continue;
                }
                if p.is_dir() {
                    walk(&p, out)
                } else {
                    out.push(format!("{} {}", p.display(), std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0)))
                }
            }
        }
        let mut v = vec![];
        walk(&support_dir(), &mut v);
        walk(&k.dir, &mut v);
        v.sort();
        v
    };
    let mut bad = vec![];
    let mut went = vec![];
    let mut tried = 0;
    let mut all: Vec<(String, Value)> = pn_commands::examples::EXAMPLES.iter().map(|(t, a)| (t.to_string(), serde_json::from_str(a).unwrap())).collect();
    for t in pn_commands::tools::all() {
        all.extend(t.ops.iter().map(|o| (t.name.to_string(), json!({"op": o}))))
    }
    for (t, a) in all.into_iter().filter(|(t, a)| pn_commands::examples::walkable(t, a)) {
        // (they wait, or look for programs and networks)
        if matches!(t.as_str(), "assistants" | "audio_units" | "job") || a["op"] == "discover" || a["op"] == "follow" {
            continue;
        }
        tried += 1;
        let (rev, had) = (k.app.engine.doc.revision(), files(&k));
        let r = k.by(who, &t, a.clone());
        let now = files(&k);
        if k.app.engine.doc.revision() != rev {
            bad.push(format!("{t} {a}: the project is another"))
        }
        if now != had {
            let new: Vec<&String> = now.iter().filter(|f| !had.contains(f)).chain(had.iter().filter(|f| !now.contains(f))).collect();
            bad.push(format!("{t} {a}: files {new:?}"))
        }
        if r.is_ok() && !pn_commands::find(&t).unwrap().read_only {
            went.push(format!("{t} {}", a["op"].as_str().unwrap_or("")))
        }
    }
    went.sort();
    went.dedup();
    eprintln!("{tried} calls; went through: {}", went.join(", "));
    assert!(bad.is_empty(), "{bad:#?}");
}
/// What a device that was paired to look sees of this Mac beside the project: folders of the person and what lies in them.
#[test]
fn a_device_that_may_look_does_not_look_through_the_disk() {
    let k = kit("disk");
    k.app.set_remote(Some(Arc::new(Host(vec!["read"]))));
    k.app.doors.set(&[Door::Remote]);
    let d = k.dir.join("Taxes of the person");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("2025 letter.mov"), b"x").unwrap();
    let o = k.by("agent:remote Pad", "media_browse", json!({"op": "list", "path": d}));
    assert!(!o.as_ref().is_ok_and(|v| v.to_string().contains("2025 letter")), "a folder that has nothing to do with the project is listed: {o:?}");
}
/// The port of the transport and that of OSC, and somebody who sends what is none of it.
#[test]
fn the_ports_hold_against_nonsense() {
    use std::io::{Read, Write};
    let k = kit("ports");
    k.app.control.show_on(None);
    k.app.doors.set(&[Door::Osc]);
    k.app.follow_surfaces(0, "").unwrap();
    let port = k.ok("person", "device", json!({"op": "state"}))["osc"]["port"].as_u64().unwrap() as u16;
    let app = k.app.clone();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let s2 = stop.clone();
    let turn = std::thread::spawn(move || {
        while !s2.load(std::sync::atomic::Ordering::Relaxed) {
            app.control.frame(&app, &mut Bare);
            std::thread::sleep(Duration::from_millis(3))
        }
    });
    let say = |b: &[u8]| -> String {
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_millis(1500))).unwrap();
        let _ = s.write_all(b);
        let mut out = vec![];
        let mut x = [0u8; 512];
        while let Ok(n) = s.read(&mut x) {
            if n == 0 {
                break;
            }
            out.extend(&x[..n]);
            if out.ends_with(b"\n") {
                break;
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    };
    assert!(say(b"goto 1\n").starts_with("ok"));
    // a page in a browser: the first line, whatever it asks for, ends it; what stands behind it is not heard
    for page in [
        &b"POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: text/plain\r\n\r\ngoto 2\n"[..],
        b"OPTIONS /goto%202 HTTP/1.1\r\n\r\ngoto 2\n",
        b"\r\n\r\nGET / HTTP/1.1\r\n\r\ngoto 2\n",
    ] {
        say(page);
        assert_eq!(k.app.engine.playback.position(), Time::from_secs(1.0), "{}", String::from_utf8_lossy(page));
    }
    // the same with an address that is longer than a line of the transport may be
    let long = format!("POST /{} HTTP/1.1\r\nHost: x\r\n\r\ngoto 2\n", "a".repeat(400));
    say(long.as_bytes());
    assert_eq!(k.app.engine.playback.position(), Time::from_secs(1.0));
    let split = format!("POST /{} HTTP/1.1\r\nHost: x\r\n\r\ngoto 2\n", "a".repeat(255 - 6));
    say(split.as_bytes());
    assert_eq!(k.app.engine.playback.position(), Time::from_secs(1.0));
    for x in [&b"\xff\xfe\x00goto\n"[..], b"goto -5\n", b"goto 1e999\n", b"goto nan\n", b"play inf\n", b"play 1e300\n", b"goto 99:99:99:99\n"] {
        assert!(say(x).starts_with("error"), "{:?}: {}", String::from_utf8_lossy(x), say(x));
    }
    assert!(!k.app.engine.playback.is_playing());
    let u = std::net::UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    let mut r = 1u64;
    for n in 0..3000usize {
        r = r.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let mut b: Vec<u8> = (0..(n % 64)).map(|i| (r >> (i % 56)) as u8).collect();
        if n % 2 == 0 {
            b.splice(0..0, b"/pounce/goto\0\0\0\0,f\0\0".iter().copied());
        }
        let _ = u.send_to(&b, ("127.0.0.1", port));
    }
    std::thread::sleep(Duration::from_millis(300));
    assert!(say(b"state\n").starts_with("ok"), "it goes on");
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    turn.join().unwrap();
}
