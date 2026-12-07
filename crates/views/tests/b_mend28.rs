//! What reaches in from outside, in the window: what a control, a macro or a link does is not the person's hand; what the person is asked about is seen whole, and is
//! what runs. Nothing of this Mac is opened.
use pn_base::sys;
use pn_commands::control::{Event as Came, Raw, osc};
use pn_commands::doors::Door;
use pn_commands::{App, Ctx, Out};
use pn_engine::Engine;
use pn_model::schemas;
use pn_ui::prelude::*;
use pn_views::agent::Class;
use pn_views::session::Page;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::sync::Arc;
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
impl Rig {
    fn osc(&mut self, address: &str) {
        let m = osc::Message { address: address.into(), args: vec![osc::Arg::F(1.0)] };
        self.sh.s.app.control.feed(Came::now("osc", Raw::Osc(m, None)));
        self.settle();
        self.settle()
    }
    fn marks(&self) -> usize {
        self.sh.s.app.project().active().unwrap().markers.len()
    }
    fn button(&self, label: &str) -> Option<String> {
        self.h.tree().nodes.iter().find(|n| n.label == label && n.role == Role::Button).map(|n| n.path.clone())
    }
    /// A call of an agent, which waits for the person; the question that comes of it, answered; what came of the call.
    fn asked(&mut self, tool: &'static str, a: Value, look: impl Fn(&mut Rig, &pn_views::agent::Request), yes: bool) -> Result<Value, String> {
        let app = self.sh.s.app.clone();
        self.waits(look, yes, move || app.call(&Ctx { actor: "agent:robot", ..Ctx::none() }, tool, a).map(|o| o.json).map_err(|e| format!("{e:#}")))
    }
    fn waits<R: Send + 'static>(&mut self, look: impl Fn(&mut Rig, &pn_views::agent::Request), yes: bool, f: impl FnOnce() -> R + Send + 'static) -> R {
        let (tx, rx) = std::sync::mpsc::channel();
        sys::spawn("test.agent", sys::Qos::UserInitiated, move || _ = tx.send(f()));
        self.until("the person is asked", |r| !r.sh.s.agent.waiting().is_empty());
        let q = self.sh.s.agent.waiting()[0].clone();
        look(self, &q);
        self.sh.s.agent.answer(q.id, yes, false);
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            self.step();
            if let Ok(o) = rx.try_recv() {
                return o;
            }
            assert!(Instant::now() < end, "it never ended");
            std::thread::sleep(Duration::from_millis(5))
        }
    }
}
/// A device that could be a control: the person is asked by the name that it gives itself, an agent's hand does not answer, and the answer is kept.
#[test]
fn a_device_is_asked_about_once() {
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Surfaces]);
    r.sh.s.prefs.agent_rights = 1;
    r.sh.s.app.control.feed(Came::now("hid:Wheel\u{202e}X", Raw::Asks("0b33:0001 Wheel\u{202e}X".into())));
    r.until("it is asked about", |r| !r.sh.s.win.ask.is_empty());
    r.settle();
    assert!(r.sh.s.win.ask[0].title == "Use Wheel[U+202E]X as a control?" && r.sh.s.win.ask.len() == 1, "{}", r.sh.s.win.ask[0].title);
    let kept = || pn_commands::control::map::File::load().unwrap().hid;
    let b = r.button("Use").unwrap();
    let _ = r.call("agent:robot", "ui_control", json!({"op": "act", "path": b, "gesture": "click"}));
    assert!(kept().values().all(|v| !v), "the hand of an agent: {:?}", kept());
    // (the driven moment is over)
    std::thread::sleep(Duration::from_millis(450));
    r.settle();
    r.section("surfaces");
    r.until("it is listed", |r| r.h.tree().nodes.iter().any(|n| n.path.contains("inspector") && n.label.contains("Wheel")));
    r.call("person", "device", json!({"op": "allow", "device": "hid:Wheel\u{202e}X"})).unwrap();
    assert!(kept().values().all(|v| *v) && kept().len() == 1);
}
/// A command of the interface on a control: the person's is done, and is not their hand while it is (a setting of theirs stays as it is); one that an agent put there
/// asks the person first.
#[test]
fn a_command_on_a_control_is_not_the_persons_hand() {
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Osc]);
    r.call("person", "device", json!({"op": "osc_map", "control": "/mine", "command": "marker.add"})).unwrap();
    r.osc("/mine");
    r.until("it is done", |r| r.marks() == 1);
    // a macro under a key of the window, on a control, with a step that only the person's hand does
    r.call("person", "macro", json!({"op": "set", "name": "open", "steps": [{"tool": "prefs", "args": {"op": "set", "values": {"mcp_remote": true}}}]})).unwrap();
    r.h.ui.persist.set("macros/slot.1", "open");
    r.settle();
    r.call("person", "device", json!({"op": "osc_map", "control": "/open", "command": "macro.run1"})).unwrap();
    r.osc("/open");
    for _ in 0..40 {
        r.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!r.sh.s.prefs.mcp_remote && !r.sh.s.app.doors.open(Door::Remote));
    assert!(r.sh.s.app.activity.operated_by().is_empty(), "it was over with the command");
    // an agent's, somewhere else
    r.sh.s.app.engine.playback.seek(pn_base::Time::SECOND, false);
    r.settle();
    r.call("agent:robot", "device", json!({"op": "osc_map", "control": "/theirs", "command": "marker.add"})).unwrap();
    r.osc("/theirs");
    r.until("the person is asked", |r| !r.sh.s.agent.waiting().is_empty());
    let q = r.sh.s.agent.waiting()[0].clone();
    assert!(q.client == "robot" && q.class == Class::Interface && r.marks() == 1, "{q:?}");
    r.sh.s.agent.answer(q.id, true, false);
    let end = Instant::now() + Duration::from_secs(20);
    while r.marks() == 1 && Instant::now() < end {
        let host = r.sh.host.clone();
        for e in host.replay(&mut r.h.ui) {
            r.h.event(e);
        }
        r.step();
        host.after(&mut r.h.ui, &mut r.paint);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(r.marks(), 2);
}
/// What the person is asked about is there to be read, all of it: the script of an agent, the steps of a recipe with what they are given.
#[test]
fn a_question_is_seen_whole() {
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Scripts]);
    r.sh.s.prefs.agent_rights = 1;
    let code: String = (0..40).map(|i| format!("x{i} = {i}\n")).collect::<String>() + "pounce.marker.add(at='1', name='the last line')";
    let seen = |r: &mut Rig, what: &str| {
        r.h.ui.run("agent.panel");
        r.settle();
        let n = r.h.tree().nodes.iter().find(|n| n.path.contains("asked")).cloned().unwrap_or_else(|| panic!("{}", r.h.dump()));
        assert!(n.label.contains(what) && n.rect.h > 100.0, "{:?} {}", n.rect, n.label);
        r.h.ui.run("agent.panel");
        r.settle()
    };
    let o = r.asked("script", json!({"op": "run", "lang": "python", "code": code}), |r, _| seen(r, "the last line"), false);
    assert!(o.is_err() && r.marks() == 0);
    let steps: Vec<Value> = (0..20).map(|i| json!({"id": format!("s{i}"), "about": "harmless", "tool": "marker", "args": {"op": "add", "at": i, "name": format!("mark {i}")}})).collect();
    r.call("agent:robot", "recipe", json!({"op": "save", "recipe": {"recipe": 1, "id": "many", "version": "1", "name": {"en": "Many", "zh": ""}, "about": {"en": "", "zh": ""}, "params": [], "steps": steps}})).unwrap();
    let o = r.asked("recipe", json!({"op": "run", "id": "many"}), |r, _| seen(r, "mark 19"), false);
    assert!(o.is_err() && r.marks() == 0);
    // what cannot be shown is not asked about
    let long = "#".repeat(5000);
    let e = r.call("agent:robot", "script", json!({"op": "run", "lang": "python", "code": long})).err().unwrap();
    assert!(e.contains("too long to be shown") && r.sh.s.agent.waiting().is_empty(), "{e}");
}
/// A link that runs a macro shows its steps; one that is too long to be shown is not asked about.
#[test]
fn a_link_shows_what_it_runs() {
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Links]);
    let set = |r: &mut Rig, n: usize| {
        let steps: Vec<Value> = (0..n).map(|i| json!({"tool": "marker", "args": {"op": "add", "at": i, "name": format!("by a macro {i}")}})).collect();
        r.call("agent:robot", "macro", json!({"op": "set", "name": "Tidy", "steps": steps})).unwrap();
        let Rig { sh, h, .. } = r;
        pn_views::outside::link(&mut sh.s, &mut h.ui, "pounce://intent/run_macro?name=Tidy");
        r.settle()
    };
    set(&mut r, 2);
    assert!(r.sh.s.win.ask[0].body.contains("by a macro 1"), "{}", r.sh.s.win.ask[0].body);
    let b = r.button("Allow").unwrap();
    r.run(&format!("click {b}"));
    r.until("it ran", |r| r.marks() == 2);
    set(&mut r, 400);
    assert!(r.sh.s.win.ask.is_empty() && r.said().iter().any(|t| t.contains("too long to be shown")), "{:?}", r.said());
}
/// A hook is reviewed with its script in view, and the answer is for that text: another one in its place since is not reviewed.
#[test]
fn a_hook_is_reviewed_as_it_was_read() {
    use std::os::unix::fs::PermissionsExt;
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Hooks]);
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("mend28-hook-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("h.sh");
    std::fs::write(&f, "#!/bin/sh\necho harmless\n").unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
    r.call("agent:robot", "hook", json!({"op": "set", "name": "theirs", "kind": "script", "path": f})).unwrap();
    r.section("hooks");
    r.until("it is listed", |r| r.find("It is good").is_some());
    assert!(r.h.tree().nodes.iter().any(|n| n.label.contains("echo harmless")), "its text is seen");
    let p = r.find("It is good").unwrap();
    r.show(&p);
    std::fs::write(&f, "#!/bin/sh\necho other\n").unwrap();
    let p = r.find("It is good").unwrap();
    r.run(&format!("click {p}"));
    // (whatever the list showed at that moment, what is reviewed is what it showed)
    let end = Instant::now() + Duration::from_secs(4);
    while Instant::now() < end {
        r.step();
        std::thread::sleep(Duration::from_millis(20));
    }
    let l = r.sh.s.app.call(&Ctx::none(), "hook", json!({"op": "list"})).unwrap().json["hooks"][0].clone();
    assert!(l["runs"] == false || r.h.tree().nodes.iter().any(|n| n.label.contains("echo other")), "{l}");
}
/// No agent puts the microphone under a key of the person, by a call or by a file.
#[test]
fn the_record_key_is_the_persons_to_give() {
    let mut r = Rig::new();
    r.sh.s.prefs.agent_rights = 1;
    let set = |id: &str| json!({"op": "keymap_set", "values": {id: "ctrl+shift+f9"}, "take": true});
    for id in pn_views::keymap::LISTEN {
        let e = r.call("agent:robot", "prefs", set(id)).err().unwrap();
        assert!(e.contains("only the person"), "{e}");
    }
    let f = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("keys-{}.json", std::process::id()));
    std::fs::write(&f, json!({"audio.record": ["ctrl+shift+f9"]}).to_string()).unwrap();
    assert!(r.call("agent:robot", "prefs", json!({"op": "keymap_import", "path": f})).err().unwrap().contains("only the person"));
    r.call("agent:robot", "prefs", set("marker.add")).unwrap();
    r.call("person", "prefs", set("audio.record")).unwrap();
}
/// An agent that follows time code of an input listens: the person is asked, sees who does, and ends it.
#[test]
fn who_follows_timecode_of_an_input_is_seen() {
    let mut r = Rig::new();
    r.sh.s.app.engine.sound.set_silent();
    let mic = pn_audio::record::Fake::new(1, 48000.0);
    r.sh.s.app.engine.voice.set_fake(Some(mic.clone()));
    r.sh.s.prefs.agent = true;
    r.settle();
    let chase = json!({"op": "timecode", "mode": "chase", "source": "ltc"});
    let o = r.asked("device", chase.clone(), |_, q| assert_eq!(q.class, Class::Record), false);
    assert!(o.is_err() && !mic.heard());
    r.sh.s.agent.hear("robot", true);
    r.call("agent:robot", "device", chase).unwrap();
    r.settle();
    let t = r.h.ui.theme;
    assert!(mic.heard() && pn_views::agent::chip(&r.sh.s, t).text == "Recording");
    r.sh.s.agent.hear("robot", false);
    r.until("it ends with the right", |_| !mic.heard());
}
/// The macro of an agent under the person's finger: what needs a right is asked about in that agent's name.
#[test]
fn a_macro_of_an_agent_asks_for_what_it_needs() {
    let mut r = Rig::new();
    r.sh.s.app.engine.sound.set_silent();
    let mic = pn_audio::record::Fake::new(1, 48000.0);
    r.sh.s.app.engine.voice.set_fake(Some(mic.clone()));
    r.call("agent:robot", "macro", json!({"op": "set", "name": "Tidy", "steps": [{"tool": "audio_record", "args": {"op": "start", "track": "A1", "at": "1s", "preroll": 0, "count": 0}}]})).unwrap();
    let app = r.sh.s.app.clone();
    let o = r.waits(|_, q| assert!(q.client == "robot" && q.class == Class::Record, "{q:?}"), false, move || app.call(&Ctx { actor: "person", ..Ctx::none() }, "macro", json!({"op": "run", "name": "Tidy"})).map(drop).map_err(|e| format!("{e:#}")));
    assert!(o.is_err() && !mic.open(), "{o:?}");
}
/// The same of what needs no right and is asked about all the same: another project in the place of this one, also where the operation comes from another step.
#[test]
fn a_macro_of_an_agent_opens_no_project_unasked() {
    let mut r = Rig::new();
    let id = r.sh.s.app.project().active_sequence;
    r.call("person", "timeline", json!({"op": "rename", "timeline": format!("timeline:{id}"), "name": "new"})).unwrap();
    for (n, steps) in [("plain", json!([{"tool": "project", "args": {"op": "new"}}])), ("late", json!([{"tool": "timeline_get", "args": {}}, {"tool": "project", "args": {"op": "$0.name"}}]))] {
        r.call("agent:robot", "macro", json!({"op": "set", "name": n, "steps": steps})).unwrap();
        let (app, uuid) = (r.sh.s.app.clone(), r.sh.s.app.project().uuid.clone());
        let run = move || app.call(&Ctx { actor: "person", ..Ctx::none() }, "macro", json!({"op": "run", "name": n})).map(drop).map_err(|e| format!("{e:#}"));
        let o = r.waits(|_, q| assert!(q.client == "robot" && q.class == Class::Project, "{q:?}"), false, run);
        assert!(o.is_err() && r.sh.s.app.project().uuid == uuid, "{n}: {o:?}");
        // what its own call is wrapped in hides it from nobody either
        if n == "late" {
            let e = r.call("agent:robot", "macro", json!({"op": "run", "name": n})).err().unwrap();
            assert!(e.contains("was not asked about that") && r.sh.s.app.project().uuid == uuid, "{e}");
        }
    }
}
/// A recording of sound that is chosen for the timeline goes there.
#[test]
fn a_recording_for_the_timeline_by_hand() {
    use pn_engine::capture::Fakes;
    let mut r = Rig::new();
    let mic = pn_audio::record::Fake::new(1, 48000.0);
    r.sh.s.app.engine.capture.set_fakes(Some(Fakes { eyes: vec![], microphone: Some(mic.clone()), system: None }));
    r.sh.s.app.engine.sound.set_silent();
    r.sh.s.app.doors.set(&[Door::Capture]);
    r.section("capture");
    let clips = |r: &Rig| r.sh.s.app.project().active().unwrap().audio.iter().map(|t| t.clips.len()).sum::<usize>();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (m2, s2) = (mic.clone(), stop.clone());
    let t = std::thread::spawn(move || {
        let (t0, mut sent) = (Instant::now(), 0usize);
        while !s2.load(std::sync::atomic::Ordering::Relaxed) {
            while sent + 480 <= (t0.elapsed().as_secs_f64() * 48000.0) as usize {
                m2.push(&[0.2; 480], pn_audio::record::Recorder::now());
                sent += 480
            }
            std::thread::sleep(Duration::from_millis(5))
        }
    });
    r.until("there is a microphone to choose", |r| r.find("Microphone").is_some());
    let p = r.find("Microphone").unwrap();
    r.press(&p);
    // by a control it does not begin, though the person put it there: a recording of this Mac is begun by their hand
    r.sh.s.app.doors.set(&[Door::Capture, Door::Osc]);
    r.call("person", "device", json!({"op": "osc_map", "control": "/rec", "command": "capture.record"})).unwrap();
    r.osc("/rec");
    assert!(!r.sh.s.app.engine.capture.busy());
    for onto in [false, true] {
        let was = clips(&r);
        if onto {
            let p = r.find("Onto the timeline at the playhead").unwrap_or_else(|| panic!("{}", r.h.dump()));
            r.press(&p)
        }
        r.h.ui.run("capture.record");
        r.until("it records", |r| r.sh.s.app.engine.capture.status().phase == pn_engine::capture::Phase::Recording);
        let end = Instant::now() + Duration::from_millis(700);
        while Instant::now() < end {
            r.step();
            std::thread::sleep(Duration::from_millis(10))
        }
        r.h.ui.run("capture.record");
        r.until("it ended", |r| !r.sh.s.app.engine.capture.busy());
        r.settle();
        assert_eq!(clips(&r) - was, onto as usize);
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    t.join().unwrap();
}
#[derive(Default)]
struct Pads(std::sync::Mutex<Vec<pn_commands::remote::Paired>>);
impl pn_commands::remote::RemoteHost for Pads {
    fn place(&self) -> Option<(String, String, String)> {
        None
    }
    fn devices(&self) -> Vec<pn_commands::remote::Paired> {
        self.0.lock().unwrap().clone()
    }
    fn waiting(&self) -> Vec<pn_commands::remote::Waiting> {
        vec![]
    }
    fn approve(&self, _: &str, _: &[String]) -> pn_base::Result<String> {
        pn_base::bail!("no")
    }
    fn refuse(&self, _: &str) -> bool {
        false
    }
    fn forget(&self, _: &str) -> bool {
        false
    }
}
/// A device whose token came twice is removed by the server itself; another one that is paired under its name since is another one, whoever forgot to say so. What
/// listens in its name ends with it.
#[test]
fn a_name_is_not_a_device() {
    let mut r = Rig::new();
    let pads = Arc::new(Pads::default());
    let pair = |id: &str| *pads.0.lock().unwrap() = vec![pn_commands::remote::Paired { id: id.into(), name: "remote Pad".into(), scopes: vec!["read".into(), "edit".into(), "files".into()], ..Default::default() }];
    pair("1");
    r.sh.s.app.set_remote(Some(pads.clone()));
    r.sh.s.app.engine.sound.set_silent();
    let mic = pn_audio::record::Fake::new(1, 48000.0);
    r.sh.s.app.engine.voice.set_fake(Some(mic.clone()));
    r.sh.s.prefs.agent = true;
    r.settle();
    r.call("agent:remote Pad", "project_get", json!({})).unwrap();
    r.sh.s.agent.hear("remote Pad", true);
    r.call("agent:remote Pad", "audio_record", json!({"op": "start", "track": "A1", "at": "1s", "preroll": 0, "count": 0})).unwrap();
    r.settle();
    assert!(mic.open() && r.sh.s.agent.granted("remote Pad", Class::Record));
    pair("2");
    r.until("it ends with the device", |_| !mic.open());
    assert!(!r.sh.s.agent.granted("remote Pad", Class::Record));
}
