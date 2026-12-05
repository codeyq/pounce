//! Control surfaces in the window, and the light that says what is open (hw-midi, hw-hid, hw-osc, mcp-remote). No device and no port of this Mac is opened:
//! the window of a test follows no settings with its ports, what a device says is fed.
use pn_base::sys;
use pn_commands::control::{Event, Raw};
use pn_commands::doors::{ALL, Door};
use pn_commands::{App, Ctx, Out};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::*;
use pn_views::session::Page;
use pn_views::shell::Shell;
use serde_json::{Value, json};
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
    fn midi(&mut self, b: &[u8]) {
        self.sh.s.app.control.feed(Event::now("midi:Desk", Raw::Midi(b.to_vec())));
        self.step()
    }
    fn steps(&self) -> usize {
        self.sh.s.app.engine.doc.history().len()
    }
    fn volume(&self) -> f32 {
        self.sh.s.app.project().active().unwrap().audio[0].audio.float(schemas::track_audio(), "volume", pn_base::Time::ZERO)
    }
}
/// Off until the person has switched it on; on, it is said at the bottom of the window, and is switched off there. An agent cannot, whatever its rights: not
/// by the command, not by the window's view, not by its hand in the window.
#[test]
fn what_is_open_is_said_and_only_the_person_opens() {
    let mut r = Rig::new();
    assert!(r.node("bottom/open").is_none() && !r.sh.s.app.doors.any());
    r.sh.s.prefs.agent_rights = 1;
    r.settle();
    for d in ALL {
        for (tool, a) in [
            ("prefs", json!({"op": "set", "values": {d.id(): true}})),
            ("prefs", json!({"op": "set", "values": {format!("app.{}", d.id()): "on"}})),
            ("batch", json!({"ops": [{"tool": "prefs", "args": {"op": "set", "values": {d.id(): 1}}}]})),
            ("command_run", json!({"id": "prefs", "args": {"op": "set", "values": {d.id(): true}}})),
            ("ui_control", json!({"op": "set_view", "values": {format!("app.{}", d.id()): true}})),
        ] {
            let e = r.call("agent:robot", tool, a).err().unwrap_or_else(|| panic!("{} was switched on", d.id()));
            assert!(e.contains("person") || e.contains("cannot run inside a batch"), "{e}");
        }
        assert!(!r.sh.s.app.doors.open(d), "{}", d.id());
    }
    assert!(r.sh.s.agent.waiting().is_empty(), "nobody is asked either");
    let e = r.call("agent:robot", "prefs", json!({"op": "set", "values": {"mcp.remote": true}})).err().unwrap();
    assert!(e.contains("mcp_remote"), "{e}");
    // nor does a file of settings, or a line of the command line that nobody agreed to
    let e = r.call("cli", "prefs", json!({"op": "set", "values": {"osc": true}})).err().unwrap();
    assert!(e.contains("--allow connections"), "{e}");
    // the hand of an agent in the window
    r.h.ui.run("connections.show");
    r.settle();
    let p = r.h.tree().nodes.iter().find(|n| n.label == "OSC" && n.path.ends_with("/osc/value")).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    for _ in 0..400 {
        let Some(n) = r.h.tree().nodes.iter().find(|n| n.path == p).cloned() else { break };
        if n.visible.h > n.rect.h - 1.0 {
            break;
        }
        r.run(&format!("scroll edit/inspector/body/scroll 0 {}", if n.rect.y > 700.0 { -120.0 } else { 120.0 }));
    }
    r.settle();
    let o = r.call("agent:robot", "ui_control", json!({"op": "act", "path": p, "gesture": "click"}));
    for _ in 0..40 {
        r.step();
        std::thread::sleep(Duration::from_millis(30))
    }
    assert!(!r.sh.s.app.doors.any(), "an agent's click: {:?}", o.map(|o| o.json));
    // the same place by hand
    r.run(&format!("click {p}"));
    r.until("the person's click", |r| r.sh.s.app.doors.open(Door::Osc));
    r.run(&format!("click {p}"));
    r.until("and again", |r| !r.sh.s.app.doors.any());
    // the person
    r.call("person", "prefs", json!({"op": "set", "values": {"osc": true, "scripts": true}})).unwrap();
    r.settle();
    assert!(r.sh.s.app.doors.open(Door::Osc) && r.sh.s.app.doors.open(Door::Scripts));
    r.sh.s.app.doors.tell(Door::Osc, "port 9000");
    r.settle();
    let light = r.node("bottom/open").expect("the light is there");
    let said = r.h.tree().nodes.iter().find(|n| n.path == light).unwrap().value.clone();
    assert!(said.contains("OSC · port 9000") && said.contains("Scripts"), "{said}");
    r.run(&format!("click {light}"));
    r.settle();
    let off = r.h.tree().nodes.iter().find(|n| n.label == "Switch off OSC").map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("click {off}"));
    r.settle();
    assert!(!r.sh.s.app.doors.open(Door::Osc) && r.sh.s.app.doors.open(Door::Scripts));
    // an agent may switch off, with the person's word as for every setting of theirs; nothing of it opens
    r.call("person", "prefs", json!({"op": "set", "values": {"scripts": false}})).unwrap();
    r.settle();
    assert!(!r.sh.s.app.doors.any());
}
/// What a device moves is one step, the window shows it, a key of the person ends the gesture, and the mouse goes first.
#[test]
fn a_fader_of_a_device_is_a_fader_of_the_window() {
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Surfaces]);
    r.call("cli", "device", json!({"op": "protocol", "device": "Desk", "protocol": "mcu"})).unwrap();
    r.sh.s.app.control.feed(Event::now("midi:Desk", Raw::Came));
    r.settle();
    let n = r.steps();
    for v in [0x50u8, 0x40, 0x30] {
        r.midi(&[0xe0, 0, v]);
        // a hand that hesitates
        for _ in 0..10 {
            r.step();
            std::thread::sleep(Duration::from_millis(15))
        }
        assert!(r.sh.s.dragging(), "it goes on");
    }
    let want = pn_base::fader::fader_db(0x30 as f32 * 128.0 / 16383.0);
    assert!((r.volume() - want).abs() < 0.02, "{} {want}", r.volume());
    assert!(r.sh.s.dragging(), "a drag is a drag");
    r.until("the hand rests", |r| !r.sh.s.dragging());
    assert_eq!(r.steps(), n + 1);
    // a key ends it: undo takes back the movement and nothing else
    r.midi(&[0xe0, 0, 0x10]);
    assert!(r.sh.s.dragging());
    r.run("key cmd+z");
    r.settle();
    assert!((r.volume() - want).abs() < 0.02, "{}", r.volume());
    assert!(!r.sh.s.dragging());
    r.run("key cmd+z");
    r.settle();
    assert_eq!(r.volume(), 0.0);
    // selecting a strip is a click on it
    r.midi(&[0x90, 0x18, 0x7f, 0x18, 0]);
    r.settle();
    let a = r.sh.s.sel.iter().map(|o| r.sh.s.addr(o)).collect::<Vec<_>>();
    assert!(a.iter().any(|a| a.starts_with("track:")), "{a:?}");
}
/// While it plays, in a writing mode, a fader of a device writes automation as the window's does.
#[test]
fn a_device_rides_automation() {
    let mut r = Rig::new();
    r.sh.s.app.doors.set(&[Door::Surfaces]);
    r.call("cli", "device", json!({"op": "protocol", "device": "Desk", "protocol": "mcu"})).unwrap();
    r.call("cli", "audio_automation", json!({"op": "mode", "targets": ["track:A1"], "mode": "latch"})).unwrap();
    r.sh.s.app.control.feed(Event::now("midi:Desk", Raw::Came));
    r.sh.s.toggles.automation = true;
    r.settle();
    r.sh.s.app.engine.playback.play(1.0);
    r.until("it plays", |r| r.sh.s.app.engine.playback.position().secs() > 0.2);
    for v in [0x50u8, 0x48, 0x40, 0x38] {
        r.midi(&[0xe0, 0, v]);
        for _ in 0..4 {
            r.step();
            std::thread::sleep(Duration::from_millis(20))
        }
    }
    r.sh.s.app.engine.playback.pause();
    r.until("it is written", |r| r.sh.s.app.project().active().unwrap().audio[0].audio.animated("volume"));
    r.settle();
    r.call("cli", "history", json!({"op": "undo"})).unwrap();
    r.settle();
    assert!(!r.sh.s.app.project().active().unwrap().audio[0].audio.animated("volume"), "one step");
}
/// A parameter is clicked, its command is run, a control is moved: from then on it is that control's; the Inspector lists it, and takes it away.
#[test]
fn a_control_is_learnt_in_the_window() {
    let mut r = Rig::new();
    assert!(r.h.ui.cmds.reason("surface.learn").is_some_and(|w| w.contains("Switch on")), "{:?}", r.h.ui.cmds.reason("surface.learn"));
    r.sh.s.app.doors.set(&[Door::Surfaces]);
    r.settle();
    let a = r.sh.s.app.project().active().unwrap().video[0].clips[0].id;
    r.sh.s.click(pn_views::Obj::Clip(a), None);
    r.settle();
    assert!(r.h.ui.cmds.reason("surface.learn").is_some_and(|w| w.contains("parameter")));
    r.h.ui.choose_subject(&format!("clip:{a}.opacity"));
    r.settle();
    assert_eq!(r.h.ui.cmds.reason("surface.learn"), None, "{}", r.h.ui.subject());
    r.h.ui.run("surface.learn");
    r.settle();
    assert!(r.sh.s.app.control.learning());
    let m = sys::hid::Moved { device: "Pad".into(), control: "x".into(), value: 200, range: (0, 255), relative: false };
    r.sh.s.app.control.feed(Event::now("hid:Pad", Raw::Came));
    r.sh.s.app.control.feed(Event::now("hid:Pad", Raw::Hid(m.clone())));
    r.settle();
    let opacity = |r: &Rig| r.sh.s.app.project().active().unwrap().clip(a).unwrap().video.value(schemas::clip_video(), "opacity", pn_base::Time::ZERO)[0];
    assert_eq!(opacity(&r), 100.0);
    r.sh.s.app.control.feed(Event::now("hid:Pad", Raw::Hid(sys::hid::Moved { value: 51, ..m })));
    r.until("it follows", |r| (opacity(r) - 20.0).abs() < 0.01);
    r.until("the gesture is over", |r| !r.sh.s.dragging());
    r.h.ui.persist.set_bool("section/app/surfaces", true);
    r.h.ui.run("connections.show");
    r.settle();
    r.run("scroll edit/inspector/body/scroll 0 -90000");
    r.settle();
    let row = r.h.tree().nodes.iter().find(|n| n.label == "Remove hid:Pad/x").map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    for _ in 0..60 {
        let Some(n) = r.h.tree().nodes.iter().find(|n| n.path == row).cloned() else { break };
        if n.visible.h > n.rect.h - 1.0 {
            break;
        }
        r.run("scroll edit/inspector/body/scroll 0 60");
    }
    r.run(&format!("click {row}"));
    r.until("it is gone", |r| r.sh.s.app.control.kept().unwrap().profiles.iter().all(|p| p.bindings.is_empty()));
}
/// Every switch is a setting of the person's, off by itself, in both languages.
#[test]
fn every_switch_is_a_setting() {
    for d in ALL {
        let x = pn_views::prefs::find(d.id()).unwrap_or_else(|| panic!("{} is no setting", d.id()));
        assert!(x.consent && (x.get)(&Default::default()) == pn_views::prefs::Val::N(0.0), "{}", d.id());
        assert_eq!((x.en, x.zh), (d.name(), d.name_zh()));
    }
    assert!(pn_views::prefs::find("mcp.remote").is_some_and(|d| d.id == "mcp_remote"));
    assert!(pn_views::prefs::Prefs::default().doors().is_empty());
}
