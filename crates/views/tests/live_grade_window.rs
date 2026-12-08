//! color-live and hw-capture as a person uses them, in Settings › Connections › Screen and camera recording: the camera or capture stick that is ticked
//! is graded live by the button Live grade, or by the command of the same name (menu, palette, keys); while it goes on it can be frozen, a snapshot taken
//! and ended there; nobody else begins it through the window. The time code of a recording is typed beside the sources, and what the rate does not have
//! is refused where it is typed. Headless window; the stick is a stand-in (`FakeEye`), no device of this Mac is opened, nothing is recorded or encoded.
use pn_base::sys;
use pn_commands::doors::Door;
use pn_commands::{App, Ctx, Out};
use pn_engine::Engine;
use pn_ui::core::Platform;
use pn_ui::prelude::*;
use pn_views::session::Page;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

struct Rig {
    sh: Shell,
    h: Headless,
    paint: pn_ui::render::Renderer,
    feed: Option<(Arc<AtomicBool>, std::thread::JoinHandle<()>)>,
    _home: pn_base::Home,
}
impl Rig {
    fn new() -> Rig {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        app.call(&Ctx::none(), "timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [320, 180]})).unwrap();
        let mut h = Headless::new(1728.0, 1400.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app), h, paint: pn_ui::render::Renderer::new().unwrap(), feed: None, _home };
        *r.sh.s.app.ui.write() = Some(r.sh.host.clone());
        pn_views::prefs::install(&r.sh.s.app);
        pn_views::agent::install(&r.sh.s.app, &r.sh.s.agent);
        r.sh.host.set_limit(Duration::from_secs(60));
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    /// A stand-in stick that sends a picture every 30 ms (for at most a minute), the door of capture open, and the section shown with the stick in it.
    fn with_stick() -> Rig {
        let mut r = Rig::new();
        let eye = pn_engine::capture::FakeEye::stick("camera:stick", vec![pn_media::capture::Format { width: 64, height: 36, rates: vec![25.0] }]);
        r.sh.s.app.engine.capture.set_fakes(Some(pn_engine::capture::Fakes { eyes: vec![eye.clone()], microphone: None, system: None }));
        r.sh.s.app.doors.set(&[Door::Capture]);
        let go = Arc::new(AtomicBool::new(true));
        let g2 = go.clone();
        let feed = std::thread::spawn(move || {
            let end = std::time::Instant::now() + Duration::from_secs(60);
            while g2.load(Ordering::Acquire) && std::time::Instant::now() < end {
                let mut b = pn_media::PixelBuffer::new(64, 36, pn_gpu::fourcc(b"420v")).unwrap();
                b.map_write(0, |p, _| p.fill(90)).unwrap();
                b.map_write(1, |p, _| p.fill(128)).unwrap();
                eye.push(&b.freeze(), pn_audio::device::host_time_ns());
                std::thread::sleep(Duration::from_millis(30))
            }
        });
        r.feed = Some((go, feed));
        r.h.ui.persist.set_bool("section/app/capture", true);
        r.h.ui.run("connections.show");
        r.until("the section lists the stick", |r| r.h.tree().nodes.iter().any(|n| n.path.ends_with("source.camera:stick")));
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
        let end = std::time::Instant::now() + Duration::from_secs(20);
        while !f(self) {
            assert!(std::time::Instant::now() < end, "{what}: {}", self.h.dump());
            self.settle();
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    /// The element whose path ends so, shown where it is.
    fn at(&self, end: &str) -> Option<Node> {
        let all = || self.h.tree().nodes.iter().filter(|n| n.path.ends_with(end));
        all().find(|n| !n.visible.is_empty()).or_else(|| all().next()).cloned()
    }
    fn shown(&self, end: &str) -> Option<Node> {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with(end) && !n.visible.is_empty()).cloned()
    }
    /// Scrolls the inspector until the element is seen whole, and presses it.
    fn press(&mut self, end: &str) {
        let path = self.reveal(end);
        let Rig { sh, h, .. } = self;
        h.run(&format!("click {path}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        self.settle()
    }
    /// Scrolls the inspector until the element is seen whole: its path.
    fn reveal(&mut self, end: &str) -> String {
        for _ in 0..200 {
            let n = self.h.tree().nodes.iter().find(|n| n.path.ends_with(end)).cloned().unwrap_or_else(|| panic!("no {end}: {}", self.h.dump()));
            if n.visible.h > n.rect.h - 1.0 {
                break;
            }
            let (scroll, seen) = self.h.tree().nodes.iter().find(|x| x.path.ends_with("inspector/body/scroll")).map(|x| (x.path.clone(), x.visible)).unwrap_or_else(|| panic!("nothing scrolls: {}", self.h.dump()));
            // (towards the middle of what is seen, wherever the inspector lies)
            let dy = (seen.cy() - n.rect.cy()).clamp(-120.0, 120.0).round();
            let Rig { sh, h, .. } = self;
            h.run(&format!("scroll {scroll} 0 {dy}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        }
        self.settle();
        self.shown(end).unwrap_or_else(|| panic!("{end} is not shown: {}", self.h.dump())).path
    }
    /// A call from elsewhere while the window goes on.
    fn call(&mut self, actor: &'static str, tool: &'static str, a: Value) -> Result<Out, String> {
        let app = self.sh.s.app.clone();
        let (tx, answer) = std::sync::mpsc::channel();
        let call = sys::spawn("test.asks", sys::Qos::UserInitiated, move || {
            let _ = tx.send(app.call(&Ctx { actor, ..Ctx::none() }, tool, a).map_err(|e| format!("{e:#}")));
        });
        let end = std::time::Instant::now() + Duration::from_secs(60);
        while !call.is_finished() {
            assert!(std::time::Instant::now() < end, "{tool} did not answer");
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
    fn live(&self) -> Option<pn_engine::live_in::Status> {
        self.sh.s.app.engine.live_in.status()
    }
    fn toasts(&self) -> Vec<String> {
        self.sh.s.notices.iter().map(|n| n.text.clone()).collect()
    }
}
impl Drop for Rig {
    fn drop(&mut self) {
        self.sh.s.app.engine.live_in.stop();
        if let Some((go, feed)) = self.feed.take() {
            go.store(false, Ordering::Release);
            let _ = feed.join();
        }
    }
}

/// The person ticks the stick and presses Live grade: it is the clip of the timeline Live grade; the command says it is on; Freeze holds the picture,
/// Snapshot puts a still on that timeline, End ends it and closes the stick.
#[test]
fn the_person_grades_the_ticked_stick_live_and_ends_it() {
    let mut r = Rig::with_stick();
    let reason = r.at("live_grade").map(|n| n.reason).unwrap_or_default();
    assert!(reason.contains("Tick one camera"), "nothing ticked: Live grade says why it cannot: {reason:?}");
    r.press("source.camera:stick");
    r.press("live_grade");
    r.until("a live grade of the stick", |r| r.live().is_some_and(|s| s.source == "camera:stick"));
    let p = r.sh.s.app.project();
    let seq = p.seq(p.active_sequence).expect("the timeline of the live grade");
    assert_eq!((seq.name.as_str(), seq.video[0].clips.len()), ("Live grade", 1), "its clip is on the timeline Live grade");
    r.until("the section says it", |r| r.at("livegrade.on").is_some_and(|n| n.label.contains("Live grade") && n.label.contains("camera:stick")));
    assert!(r.h.ui.cmds.is_on(pn_views::outside::LIVE), "the command Live grade is on while it goes on");
    r.press("live_grade.freeze");
    r.until("frozen", |r| r.live().is_some_and(|s| s.frozen));
    r.press("live_grade.snapshot");
    r.until("a snapshot on the timeline of the live grade", |r| {
        let p = r.sh.s.app.project();
        p.sequences.values().find(|s| s.name == "Live grade").is_some_and(|s| s.video[0].clips.len() == 2)
    });
    r.press("live_grade.end");
    r.until("ended", |r| r.live().is_none());
    r.until("the command is off again", |r| !r.h.ui.cmds.is_on(pn_views::outside::LIVE) && r.at("live_grade").is_some());
}

/// The command (menu, palette, keys) with the stick ticked begins the same; again ends it. With nothing ticked it shows the section and says what to tick.
/// It is in the application's menu beside Record screen and camera.
#[test]
fn the_command_begins_and_ends_it_and_says_what_is_missing() {
    let mut r = Rig::with_stick();
    let menu = pn_views::menus::bar(&[]);
    let ids: Vec<String> = menu.iter().flat_map(|m| m.items.iter()).filter(|i| i.cmd).map(|i| i.id.clone()).collect();
    assert!(ids.iter().any(|i| i == pn_views::outside::LIVE), "in a menu: {ids:?}");
    r.h.ui.run(pn_views::outside::LIVE);
    r.settle();
    assert!(r.live().is_none(), "nothing ticked: nothing begins");
    assert!(r.toasts().iter().any(|t| t.contains("Tick one camera or capture stick above")), "it says what to tick: {:?}", r.toasts());
    r.press("source.camera:stick");
    r.h.ui.run(pn_views::outside::LIVE);
    r.until("begun by the command", |r| r.live().is_some());
    r.h.ui.run(pn_views::outside::LIVE);
    r.until("ended by the command", |r| r.live().is_none());
}

/// An agent that runs the command in the window, or presses the button, begins nothing: only the person opens a camera.
#[test]
fn an_agent_begins_no_live_grade_through_the_window() {
    let mut r = Rig::with_stick();
    r.sh.s.prefs.agent = true;
    r.sh.s.prefs.agent_rights = 1;
    r.press("source.camera:stick");
    let by_command = r.call("agent:claude", "ui_control", json!({"op": "command", "id": pn_views::outside::LIVE})).map(|o| o.json);
    r.settle();
    assert!(r.live().is_none(), "an agent's command began a live grade: {by_command:?}");
    let path = r.at("live_grade").expect("the button").path;
    let by_hand = r.call("agent:claude", "ui_control", json!({"op": "act", "path": path, "gesture": "click"})).map(|o| o.json);
    for _ in 0..20 {
        r.settle();
    }
    assert!(r.live().is_none(), "an agent's press began a live grade: {by_hand:?}");
}

/// The time code of a recording is typed beside the sources: one that the rate of the timeline (25) does not have is refused where it is typed, with the
/// words of the command; one that it has is taken.
#[test]
fn a_time_code_that_the_rate_does_not_have_is_refused_where_it_is_typed() {
    let mut r = Rig::with_stick();
    // (beside the sources of the section, not the playhead's own)
    r.reveal("/app/timecode");
    let field = r.shown("/app/timecode").unwrap_or_else(|| panic!("a field Timecode: {}", r.h.dump()));
    assert!(field.path.contains("/app/") && field.label == "Timecode", "{field:?}");
    assert!(!r.h.dump().contains("Drop frame needs"), "nothing is said before");
    let Rig { sh, h, .. } = &mut r;
    h.run(&format!("click {}\ntype 01:00:00;00\nkey return\nwait 0.1", field.path), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
    r.settle();
    // (the words of the command's refusal, refusals_outside)
    const WHY: &str = "Drop frame needs 29.97 or 59.94";
    let said = format!("{}\n{:?}", r.h.dump(), r.toasts());
    assert!(said.contains(WHY), "the refusal is said: {said}");
    let Rig { sh, h, .. } = &mut r;
    h.run(&format!("click {}\nkey cmd+a\ntype 01:00:00:00\nkey return\nwait 0.1", field.path), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
    r.settle();
    let now = r.at("/app/timecode").expect("the field");
    assert_eq!(now.value, "01:00:00:00", "taken: {}", r.h.dump());
    assert!(!r.h.dump().contains(WHY), "nothing refused any more: {}", r.h.dump());
}
