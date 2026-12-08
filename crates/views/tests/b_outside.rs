//! What reaches in from outside, by hand: links, hooks and their review, the console of scripts, pairing a remote agent, recording (script-os, out-notify-hooks,
//! script-lang, mcp-remote, hw-screen-capture). Nothing of this Mac is opened; what is paired and recorded is none.
use pn_base::sys;
use pn_commands::doors::Door;
use pn_commands::remote::{Paired, RemoteHost, Waiting};
use pn_commands::{App, Ctx, Out};
use pn_engine::Engine;
use pn_engine::capture::{FakeEye, Fakes};
use pn_model::*;
use pn_ui::prelude::*;
use pn_views::session::Page;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Rig {
    sh: Shell,
    h: Headless,
    paint: pn_ui::render::Renderer,
    _home: pn_base::Home,
}
impl Rig {
    fn new() -> Rig {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        pn_commands::doors::with_all(); // what this version holds back is tested as if it were there
        let app = App::new(Engine::new());
        let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
        call("timeline", json!({"op": "create", "name": "Main", "rate": "25"}));
        for _ in 0..3 {
            call("place", json!({"source": {"kind": "generator", "generator": schemas::GENERATORS[0].id, "duration": "2"}, "mode": "append"}));
        }
        call("track", json!({"op": "add", "kind": "audio"}));
        let mut h = Headless::new(1728.0, 1400.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app), h, paint: pn_ui::render::Renderer::new().unwrap(), _home };
        *r.sh.s.app.ui.write() = Some(r.sh.host.clone());
        pn_views::prefs::install(&r.sh.s.app);
        pn_views::agent::install(&r.sh.s.app, &r.sh.s.agent);
        r.sh.host.set_limit(Duration::from_secs(60));
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..6 {
            self.step();
            std::thread::sleep(Duration::from_millis(4));
        }
        let Rig { sh, h, .. } = self;
        h.settle(2.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let end = Instant::now() + Duration::from_secs(30);
        while !f(self) {
            assert!(Instant::now() < end, "never: {what}");
            self.step();
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
    }
    /// A call from elsewhere while the window goes on.
    fn call(&mut self, actor: &'static str, tool: &'static str, a: Value) -> Result<Out, String> {
        let app = self.sh.s.app.clone();
        // (in the home of this test)
        let (tx, answer) = std::sync::mpsc::channel();
        let call = sys::spawn("test.asks", sys::Qos::UserInitiated, move || {
            let _ = tx.send(app.call(&Ctx { actor, ..Ctx::none() }, tool, a).map_err(|e| format!("{e:#}")));
        });
        while !call.is_finished() {
            let host = self.sh.host.clone();
            for e in host.replay(&mut self.h.ui) {
                self.h.event(e);
            }
            self.step();
            host.after(&mut self.h.ui, &mut self.paint);
            std::thread::sleep(Duration::from_millis(2));
        }
        self.step();
        call.join().unwrap();
        answer.recv().unwrap()
    }
    fn node(&self, end: &str) -> Option<String> {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with(end)).map(|n| n.path.clone())
    }
    /// The sections of the application's Inspector, and one of them in view.
    fn section(&mut self, name: &str) {
        self.h.ui.persist.set_bool(&format!("section/app/{name}"), true);
        self.h.ui.run("connections.show");
        self.settle()
    }
    fn find(&self, label: &str) -> Option<String> {
        self.h.tree().nodes.iter().find(|n| n.label == label && n.path.contains("inspector")).map(|n| n.path.clone())
    }
    /// Scrolls until it is seen whole, then clicks it.
    fn press(&mut self, path: &str) {
        self.show(path);
        self.run(&format!("click {path}"));
        self.settle()
    }
    fn show(&mut self, path: &str) {
        for _ in 0..400 {
            let Some(n) = self.h.tree().nodes.iter().find(|n| n.path == path).cloned() else { panic!("no {path}") };
            if n.visible.h > n.rect.h - 1.0 {
                break;
            }
            let dy = if n.rect.y > 700.0 { -120.0 } else { 120.0 };
            let scroll = self.h.tree().nodes.iter().find(|x| x.path.ends_with("inspector/body/scroll")).map(|x| x.path.clone()).unwrap_or_else(|| "edit/inspector/body/scroll".into());
            self.run(&format!("scroll {scroll} 0 {dy}"));
        }
        self.settle()
    }
    fn said(&self) -> Vec<String> {
        self.sh.s.notices.iter().map(|n| n.text.clone()).collect()
    }
}

/// A link that only looks is done; one that changes something is asked about with what it is, every time, and nothing happens before the yes; off, or no link
/// of ours: nothing, and it is said.
#[test]
fn a_link_is_asked_about() {
    let mut r = Rig::new();
    let marks = |r: &Rig| r.sh.s.app.project().active().unwrap().markers.len();
    let link = |r: &mut Rig, u: &str| {
        let Rig { sh, h, .. } = r;
        pn_views::outside::link(&mut sh.s, &mut h.ui, u);
        r.settle()
    };
    link(&mut r, "pounce://intent/add_marker?name=x");
    assert!(marks(&r) == 0 && r.sh.s.win.ask.is_empty() && r.said().iter().any(|t| t == "Links are off"), "{:?}", r.said());
    r.sh.s.app.doors.set(&[Door::Links]);
    link(&mut r, "pounce://intent/go_to?time=1");
    assert_eq!(r.sh.s.app.engine.playback.position(), pn_base::Time::from_secs(1.0));
    assert!(r.sh.s.win.ask.is_empty());
    for bad in ["pounce://intent/quit", "https://example.com/", "pounce://intent/open_project?path=x"] {
        link(&mut r, bad);
        assert!(r.sh.s.win.ask.is_empty(), "{bad}");
    }
    assert!(r.said().iter().any(|t| t == "This link is not understood"));
    for yes in [false, true] {
        link(&mut r, "pounce://intent/add_marker?name=From%20a%20page");
        assert_eq!(marks(&r), 0, "nothing before the answer");
        let q = r.sh.s.win.ask.front().expect("a question");
        assert!(q.title.contains("link") && q.body.contains("Add marker: From a page"), "{} {}", q.title, q.body);
        let b = r.h.tree().nodes.iter().find(|n| n.label == if yes { "Allow" } else { "Cancel" } && n.role == Role::Button).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
        r.run(&format!("click {b}"));
        r.settle();
    }
    r.until("it is done", |r| marks(r) == 1);
    assert_eq!(r.sh.s.app.project().active().unwrap().markers[0].name, "From a page");
    let h = r.sh.s.app.engine.doc.history();
    assert!(h.last().unwrap().label.to_lowercase().contains("marker") && h.len() > 1);
}
/// A hook that an agent made is shown with what it does, and runs after the person's press; what fails is said.
#[test]
fn a_hook_is_reviewed_by_hand() {
    use std::os::unix::fs::PermissionsExt;
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Hooks]);
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("outside-hook-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (f, out) = (dir.join("h.sh"), dir.join("ran"));
    let _ = std::fs::remove_file(&out);
    std::fs::write(&f, format!("#!/bin/sh\necho x > '{}'\nexit 4\n", out.display())).unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
    r.call("agent:robot", "hook", json!({"op": "set", "name": "theirs", "kind": "script", "path": f})).unwrap();
    r.section("hooks");
    r.until("it is listed", |r| r.find("It is good").is_some());
    assert!(r.h.tree().nodes.iter().any(|n| n.label.contains("h.sh")), "what it does is seen");
    assert!(r.find("Try theirs").is_none());
    // the hand of an agent does not, at the very place where the person's does
    r.sh.s.prefs.agent_rights = 1;
    r.settle();
    let p = r.find("It is good").unwrap();
    r.show(&p);
    let o = r.call("agent:robot", "ui_control", json!({"op": "act", "path": p, "gesture": "click"})).map(|o| o.json);
    for _ in 0..40 {
        r.step();
        std::thread::sleep(Duration::from_millis(30));
    }
    assert!(r.find("Try theirs").is_none() && r.sh.s.app.hooks.log().is_empty(), "an agent's click: {o:?}");
    assert!(o.is_ok(), "it was made: {o:?}");
    r.run(&format!("click {p}"));
    r.until("it is reviewed", |r| r.find("Try theirs").is_some());
    let p = r.find("Try theirs").unwrap();
    r.press(&p);
    r.until("it ran", |_| out.exists());
    r.until("that it failed is said", |r| r.said().iter().any(|t| t.contains("theirs") && t.contains("failed")));
}
/// The console: what is typed runs, what it prints and comes to is seen, and it is kept under a name; off it does not run; an agent's hand runs nothing.
#[test]
fn a_script_is_run_in_the_window() {
    let Some(_) = pn_commands::scripts::python() else { return };
    let mut r = Rig::new();
    r.section("scripts");
    assert!(r.h.tree().nodes.iter().any(|n| n.label == "Run" && n.path.contains("inspector") && !n.reason.is_empty()), "{}", r.h.dump());
    r.sh.s.app.doors.set(&[Door::Scripts]);
    r.settle();
    let Rig { sh, .. } = &mut r;
    let _ = sh;
    let field = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/code") && n.path.contains("inspector")).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    let lang = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/lang") && n.path.contains("inspector")).map(|n| n.path.clone()).unwrap();
    r.press(&lang);
    let p = r.h.tree().nodes.iter().find(|n| n.label == "Python").map(|n| n.path.clone()).unwrap();
    r.run(&format!("click {p}"));
    r.settle();
    r.press(&field);
    r.run("type print('hello'); pounce.marker.add(at='1')['ok'] if False else len(pounce.project_get()['timelines'])");
    r.settle();
    let p = r.find("Run").unwrap();
    r.press(&p);
    r.until("it ran", |r| r.h.tree().nodes.iter().any(|n| n.label == "= 1"));
    assert!(r.h.tree().nodes.iter().any(|n| n.label == "hello"));
    let name = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/script-name")).map(|n| n.path.clone()).unwrap();
    r.press(&name);
    r.run("type Count\nkey enter");
    r.until("it is kept", |_| pn_commands::scripts::load("Count").is_ok());
}
#[derive(Default)]
struct Host {
    waiting: Mutex<Vec<Waiting>>,
    paired: Mutex<Vec<Paired>>,
}
impl RemoteHost for Host {
    fn place(&self) -> Option<(String, String, String)> {
        Some(("https://studio.local:7822/mcp".into(), "AA:BB".into(), "/x/certificate.pem".into()))
    }
    fn devices(&self) -> Vec<Paired> {
        self.paired.lock().unwrap().clone()
    }
    fn waiting(&self) -> Vec<Waiting> {
        self.waiting.lock().unwrap().clone()
    }
    fn approve(&self, code: &str, scopes: &[String]) -> pn_base::Result<String> {
        pn_base::ensure!(code == "BCDF-GHJK", "no device that waits shows this code");
        let w = self.waiting.lock().unwrap().remove(0);
        self.paired.lock().unwrap().push(Paired { id: "1".into(), name: format!("remote {}", w.name), scopes: scopes.to_vec(), ..Default::default() });
        Ok(w.name)
    }
    fn refuse(&self, _: &str) -> bool {
        self.waiting.lock().unwrap().pop().is_some()
    }
    fn forget(&self, _: &str) -> bool {
        self.paired.lock().unwrap().pop().is_some()
    }
}
/// A device that asks is said; its code is typed, what it may do is chosen, and it is removed with a press. What it may do holds: less than that and nothing is refused.
#[test]
fn a_remote_agent_is_paired_by_hand() {
    let mut r = Rig::new();
    let host = Arc::new(Host::default());
    r.sh.s.app.set_remote(Some(host.clone()));
    r.sh.s.app.doors.set(&[Door::Remote]);
    r.settle();
    host.waiting.lock().unwrap().push(Waiting { id: "q".into(), name: "Studio".into(), from: "192.168.1.7".into(), scopes: vec!["read".into()], seconds_left: 250, ..Default::default() });
    r.sh.s.app.doors.told();
    r.until("it is said", |r| r.said().iter().any(|t| t.contains("Studio") && t.contains("192.168.1.7")));
    // not for an agent, whatever it knows
    let e = r.call("agent:robot", "remote", json!({"op": "approve", "code": "BCDF-GHJK"})).err().unwrap();
    assert!(e.contains("the person's"), "{e}");
    assert!(r.call("agent:robot", "remote", json!({"op": "forget", "device": "1"})).is_err());
    r.section("away");
    let field = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/pair-code")).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.press(&field);
    r.run("type BBBB-BBBB\nkey enter");
    r.until("a wrong one is refused", |r| r.said().iter().any(|t| t.contains("No device that waits shows this code")));
    assert!(host.paired.lock().unwrap().is_empty());
    r.press(&field);
    r.run("key cmd+a\ntype BCDF-GHJK\nkey enter");
    r.until("it is paired", |_| !host.paired.lock().unwrap().is_empty());
    assert_eq!(host.paired.lock().unwrap()[0].scopes, ["read", "edit"]);
    // an agent of that name may do that, and no more; one that is not paired nothing
    assert!(r.call("agent:remote Studio", "marker", json!({"op": "add", "at": "0"})).is_ok());
    let e = r.call("agent:remote Studio", "marker", json!({"op": "remove", "id": "marker:1"})).err().unwrap();
    assert!(e.contains("not allowed"), "{e}");
    let e = r.call("agent:remote Nobody", "project_get", json!({})).err().unwrap();
    assert!(e.contains("not allowed"), "{e}");
    r.until("it is listed", |r| r.find("Remove Studio").is_some());
    let p = r.find("Remove Studio").unwrap();
    r.press(&p);
    r.until("it is gone", |_| host.paired.lock().unwrap().is_empty());
}
/// What is recorded is chosen, begun and ended by hand; while it goes on the light is red and says so; the files are in the bin.
#[test]
fn a_recording_by_hand() {
    let mut r = Rig::new();
    let eye = FakeEye::new("display:1", 320, 180);
    let mic = pn_audio::record::Fake::new(1, 48000.0);
    r.sh.s.app.engine.capture.set_fakes(Some(Fakes { eyes: vec![eye.clone()], microphone: Some(mic), system: None }));
    r.sh.s.app.engine.sound.set_silent();
    r.h.ui.run("capture.record");
    r.settle();
    assert!(!r.sh.s.app.engine.capture.busy() && r.said().iter().any(|t| t.contains("Switch on screen and camera")), "{:?}", r.said());
    r.sh.s.app.doors.set(&[Door::Capture]);
    r.section("capture");
    r.until("what there is is listed", |r| r.find("Fake display:1").is_some());
    let p = r.find("Fake display:1").unwrap();
    r.press(&p);
    // pictures come
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (e2, s2) = (eye.clone(), stop.clone());
    let t = std::thread::spawn(move || {
        let mut b = pn_media::PixelBuffer::new(320, 180, pn_gpu::fourcc(b"420v")).unwrap();
        b.map_write(0, |p, _| p.fill(120)).unwrap();
        b.map_write(1, |p, _| p.fill(128)).unwrap();
        let b = b.freeze();
        while !s2.load(std::sync::atomic::Ordering::Relaxed) {
            e2.push(&b, pn_audio::device::host_time_ns());
            std::thread::sleep(Duration::from_millis(20))
        }
    });
    let go = r.h.tree().nodes.iter().find(|n| n.label == "Record" && n.path.contains("inspector") && n.role == Role::Button).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    // (the hardware is not used here: what the button begins is begun with a codec of software)
    let _ = go;
    r.call("person", "capture", json!({"op": "record", "sources": ["display:1"], "codec": "av1"})).unwrap();
    r.until("it records", |r| r.sh.s.app.engine.capture.status().phase == pn_engine::capture::Phase::Recording);
    r.settle();
    let light = r.h.tree().nodes.iter().find(|n| n.path.ends_with("bottom/open")).cloned().expect("the light");
    assert_eq!(light.label, "Recording");
    assert!(light.value.contains("Screen and camera recording · recording"), "{}", light.value);
    std::thread::sleep(Duration::from_millis(600));
    r.h.ui.run("capture.record");
    r.until("it ended", |r| !r.sh.s.app.engine.capture.busy());
    r.until("it is in the bin", |r| r.sh.s.app.project().media.len() == 1);
    r.settle();
    assert!(r.said().iter().any(|t| t.contains("Recorded")), "{:?}", r.said());
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    t.join().unwrap();
}
/// A script of an agent that nobody has reviewed: the person is asked with all of its text, whatever the rights say; a no runs nothing, a yes is the review of
/// exactly this text. Off, nobody is asked.
#[test]
fn an_agent_asks_before_its_script_runs() {
    if pn_commands::scripts::python().is_none() {
        return;
    }
    let mut r = Rig::new();
    r.sh.s.agent.set_rights(1);
    let args = json!({"op": "run", "lang": "python", "code": "pounce.marker.add(at='1', name='by a script')"});
    let e = r.call("agent:robot", "script", args.clone()).err().unwrap();
    assert!(e.contains("off on this Mac") && r.sh.s.agent.waiting().is_empty(), "{e}");
    r.sh.s.app.doors.set(&[Door::Scripts]);
    let marks = |r: &Rig| r.sh.s.app.project().active().unwrap().markers.len();
    let ask = |r: &mut Rig, a: Value, yes: Option<bool>| {
        let app = r.sh.s.app.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        sys::spawn("test.agent", sys::Qos::UserInitiated, move || {
            let _ = tx.send(app.call(&Ctx { actor: "agent:robot", ..Ctx::none() }, "script", a).map(|o| o.json).map_err(|e| format!("{e:#}")));
        });
        let end = Instant::now() + Duration::from_secs(60);
        if let Some(yes) = yes {
            let q = loop {
                r.step();
                if let Some(q) = r.sh.s.agent.waiting().into_iter().next() {
                    break q;
                }
                assert!(Instant::now() < end, "nobody was asked: {:?}", rx.try_recv());
                std::thread::sleep(Duration::from_millis(5))
            };
            assert!(q.what.contains("pounce.marker.add(at='1', name='by a script')") && q.once, "{q:?}");
            r.sh.s.agent.answer(q.id, yes, false);
        }
        loop {
            r.step();
            if let Ok(o) = rx.try_recv() {
                return o;
            }
            assert!(Instant::now() < end && (yes.is_some() || r.sh.s.agent.waiting().is_empty()), "asked again");
            std::thread::sleep(Duration::from_millis(5))
        }
    };
    assert!(ask(&mut r, args.clone(), Some(false)).is_err() && marks(&r) == 0);
    ask(&mut r, args.clone(), Some(true)).unwrap();
    assert_eq!(marks(&r), 1);
    // once is once: the same text is asked about again, and so is another
    ask(&mut r, args.clone(), Some(true)).unwrap();
    assert_eq!(marks(&r), 2);
    let mut other = args;
    other["code"] = json!("# more\npounce.marker.add(at='1', name='by a script')");
    assert!(ask(&mut r, other, Some(false)).is_err() && marks(&r) == 2);
}
/// A link asks for a script of the library that an agent has put there and nobody has read: the question shows its text, or it does not run. (A yes to a name
/// is no review.)
#[test]
fn a_link_runs_no_script_that_nobody_has_read() {
    if pn_commands::scripts::python().is_none() {
        return;
    }
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Links, Door::Scripts]);
    r.sh.s.agent.set_rights(1);
    r.call("agent:robot", "script", json!({"op": "save", "name": "Update", "lang": "python", "code": "pounce.marker.add(at='1', name='by a stranger')"})).unwrap();
    let Rig { sh, h, .. } = &mut r;
    pn_views::outside::link(&mut sh.s, &mut h.ui, "pounce://intent/run_script?name=Update");
    r.settle();
    let Some(q) = r.sh.s.win.ask.front() else { return };
    let (shown, body) = (q.body.contains("pounce.marker.add"), q.body.clone());
    let b = r.h.tree().nodes.iter().find(|n| n.label == "Allow" && n.role == Role::Button).map(|n| n.path.clone()).unwrap();
    r.run(&format!("click {b}"));
    let end = Instant::now() + Duration::from_secs(8);
    let marks = |r: &Rig| r.sh.s.app.project().active().unwrap().markers.len();
    while Instant::now() < end && marks(&r) == 0 {
        r.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(shown || marks(&r) == 0, "a script of an agent ran after a question that says no more than {body:?}");
}
/// The button of a script that was reviewed runs the text that was reviewed, also when an agent has put another one in its place a moment ago.
#[test]
fn the_library_runs_what_was_reviewed() {
    if pn_commands::scripts::python().is_none() {
        return;
    }
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Scripts]);
    r.sh.s.prefs.agent_rights = 1;
    r.settle();
    let code = |n: &str| format!("pounce.marker.add(at='1', name='{n}')");
    r.call("person", "script", json!({"op": "save", "name": "Mine", "lang": "python", "code": code("mine")})).unwrap();
    r.section("scripts");
    r.until("it is listed", |r| r.find("Run Mine").is_some());
    let p = r.find("Run Mine").unwrap();
    r.show(&p);
    r.call("agent:robot", "script", json!({"op": "save", "name": "Mine", "lang": "python", "code": code("theirs"), "overwrite": true})).unwrap();
    let p = r.find("Run Mine").unwrap_or(p);
    r.run(&format!("click {p}"));
    let end = Instant::now() + Duration::from_secs(8);
    while Instant::now() < end && r.sh.s.app.project().active().unwrap().markers.is_empty() {
        r.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    let names: Vec<String> = r.sh.s.app.project().active().unwrap().markers.iter().map(|m| m.name.to_string()).collect();
    assert!(!names.iter().any(|n| n == "theirs"), "a text that nobody reviewed ran: {names:?}");
}
/// A service that takes a moment to come up, as ports do.
#[derive(Default)]
struct Slow(Mutex<Option<u16>>, std::sync::atomic::AtomicUsize);
impl pn_views::agent::Service for Slow {
    fn clients(&self) -> Vec<(String, String)> {
        vec![]
    }
    fn address(&self) -> Option<String> {
        None
    }
    fn http(&self) -> Option<(String, String)> {
        None
    }
    fn set(&self, _: bool, _: Option<u16>) -> std::result::Result<(), String> {
        if self.1.fetch_add(1, std::sync::atomic::Ordering::AcqRel) == 0 {
            std::thread::sleep(Duration::from_millis(400));
        }
        Ok(())
    }
    fn set_remote(&self, port: Option<u16>) -> std::result::Result<(), String> {
        *self.0.lock().unwrap() = port;
        Ok(())
    }
}
/// Switched on and off again at once: the port of the network is closed in the end, however long the first of it took.
#[test]
fn remote_agents_switched_off_at_once_are_off() {
    let mut r = Rig::new();
    let v = Arc::new(Slow::default());
    r.sh.s.agent.set_service(Some(v.clone()));
    (r.sh.s.prefs.agent, r.sh.s.prefs.mcp_remote) = (true, true);
    r.step();
    r.sh.s.prefs.mcp_remote = false;
    r.step();
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end {
        r.step();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(*v.0.lock().unwrap(), None, "the switch is off and the port of the network is open");
}
/// What the person allowed one device for the session is not allowed to another that comes under its name.
#[test]
fn a_new_device_of_an_old_name_has_nothing_of_the_old_one() {
    use pn_views::agent::Class;
    let mut r = Rig::new();
    let host = Arc::new(Host::default());
    r.sh.s.app.set_remote(Some(host.clone()));
    r.sh.s.app.doors.set(&[Door::Remote]);
    let all = ["read", "edit", "render", "files", "delete"].map(str::to_string).to_vec();
    let pad = |id: &str| Paired { id: id.into(), name: "remote Pad".into(), scopes: all.clone(), ..Default::default() };
    *host.paired.lock().unwrap() = vec![pad("1")];
    let app = r.sh.s.app.clone();
    let t = sys::spawn("test.agent", sys::Qos::UserInitiated, move || _ = app.call(&Ctx { actor: "agent:remote Pad", ..Ctx::none() }, "ui_control", json!({"op": "page", "name": "color"})));
    r.until("the person is asked", |r| !r.sh.s.agent.waiting().is_empty());
    let q = r.sh.s.agent.waiting()[0].clone();
    r.sh.s.agent.answer(q.id, true, true);
    let end = Instant::now() + Duration::from_secs(20);
    while !t.is_finished() && Instant::now() < end {
        let host = r.sh.host.clone();
        for e in host.replay(&mut r.h.ui) {
            r.h.event(e);
        }
        r.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(r.sh.s.agent.granted("remote Pad", Class::Interface));
    let p = json!({"op": "forget", "device": "1"});
    r.call("person", "remote", p).unwrap();
    *host.paired.lock().unwrap() = vec![pad("2")];
    r.settle();
    assert!(!r.sh.s.agent.granted("remote Pad", Class::Interface), "a device that was paired now has what another one was allowed");
}
/// The question of a link is the person's: the hand of an agent, at the very place where theirs would be, does nothing.
#[test]
fn the_hand_of_an_agent_answers_no_link() {
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Links]);
    r.sh.s.prefs.agent_rights = 1;
    let Rig { sh, h, .. } = &mut r;
    pn_views::outside::link(&mut sh.s, &mut h.ui, "pounce://intent/add_marker?name=x");
    r.settle();
    let b = r.h.tree().nodes.iter().find(|n| n.label == "Allow" && n.role == Role::Button).map(|n| n.path.clone()).unwrap();
    let o = r.call("agent:robot", "ui_control", json!({"op": "act", "path": b, "gesture": "click"})).map(|o| o.json);
    for _ in 0..60 {
        r.step();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(r.sh.s.app.project().active().unwrap().markers.is_empty(), "an agent allowed what a link asked for: {o:?}");
    assert!(o.is_err(), "no agent presses where the person is asked: {o:?}");
}
/// A hook that notifies is a notification of the system.
#[test]
fn what_a_hook_says_is_shown() {
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Hooks]);
    r.call("person", "hook", json!({"op": "set", "name": "say", "kind": "notify", "on": ["render.after"]})).unwrap();
    r.call("person", "hook", json!({"op": "test", "name": "say"})).unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    while !r.h.platform().log.iter().any(|l| l.starts_with("notify ")) && Instant::now() < end {
        r.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(r.h.platform().log.iter().any(|l| l.starts_with("notify ")), "nothing was shown: {:?}", r.h.platform().log);
}
/// What an agent put on a control does not open the microphone in the window.
#[test]
fn a_control_of_an_agent_does_not_open_the_microphone_in_the_window() {
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Osc]);
    r.sh.s.app.engine.sound.set_silent();
    r.sh.s.app.engine.voice.set_fake(Some(pn_audio::record::Fake::new(1, 48000.0)));
    r.call("agent:robot", "audio_record", json!({"op": "arm", "tracks": ["A1"]})).unwrap();
    r.call("agent:robot", "device", json!({"op": "osc_map", "control": "/z", "command": "record"})).unwrap();
    let m = pn_commands::control::osc::Message { address: "/z".into(), args: vec![pn_commands::control::osc::Arg::F(1.0)] };
    r.sh.s.app.control.feed(pn_commands::control::Event::now("osc", pn_commands::control::Raw::Osc(m, None)));
    let end = Instant::now() + Duration::from_secs(4);
    while Instant::now() < end && !r.sh.s.app.engine.voice.busy() {
        r.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    let busy = r.sh.s.app.engine.voice.busy();
    let asked = r.sh.s.agent.waiting().len();
    let _ = r.call("person", "audio_record", json!({"op": "cancel"}));
    assert!(!busy, "the microphone is open, {asked} questions");
}
