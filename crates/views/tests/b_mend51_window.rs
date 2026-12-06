#![allow(dead_code)]
//! b-mend51: the heard input of a live grade, chosen in the window (Settings › Connections › Screen and camera recording). `capture op=devices` lists the
//! input that `live_grade action=hear` opens, the stand-in where stand-ins are given, so the person can name it; what the window hears is what is chosen.
//! Headless window; the stick and the microphone are stand-ins (`FakeEye`, `record::Fake`), no device of this Mac is opened, nothing is recorded.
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
    fn with_stick(mic: Arc<pn_audio::record::Fake>) -> Rig {
        let mut r = Rig::new();
        let eye = pn_engine::capture::FakeEye::stick("camera:stick", vec![pn_media::capture::Format { width: 64, height: 36, rates: vec![25.0] }]);
        r.sh.s.app.engine.capture.set_fakes(Some(pn_engine::capture::Fakes { eyes: vec![eye.clone()], microphone: Some(mic), system: None }));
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
            let dy = if n.rect.y > 700.0 { -120.0 } else { 120.0 };
            let scroll = self.h.tree().nodes.iter().find(|x| x.path.ends_with("inspector/body/scroll")).map(|x| x.path.clone()).unwrap_or_else(|| "edit/inspector/body/scroll".into());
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

impl Rig {
    /// Opens the dropdown whose path ends so and chooses the entry that says `text`.
    fn choose(&mut self, end: &str, text: &str) {
        let at = self.reveal(end);
        let Rig { sh, h, .. } = self;
        h.run(&format!("click {at}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        self.settle();
        let item = self.h.tree().nodes.iter().filter(|n| !n.visible.is_empty() && n.label == text && !n.path.ends_with(end)).map(|n| n.path.clone()).last();
        let item = item.unwrap_or_else(|| panic!("no entry {text} of {end}: {}", self.h.dump()));
        let Rig { sh, h, .. } = self;
        h.run(&format!("click {item}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        self.settle();
    }
}

/// The person names the stand-in microphone as the heard input and begins the live grade of the ticked stick: it is heard; None: it is closed again,
/// while the live grade goes on.
#[test]
fn the_heard_input_that_the_person_chooses_is_heard() {
    let mic = pn_audio::record::Fake::new(2, 48000.0);
    let mut r = Rig::with_stick(mic.clone());
    r.press("source.camera:stick");
    r.choose("live_grade.heard", "Stand-in");
    r.press("live_grade");
    r.until("a live grade of the stick", |r| r.live().is_some_and(|s| s.source == "camera:stick"));
    r.until("the stand-in is heard", |_| mic.open());
    r.choose("live_grade.heard", "None");
    r.until("nothing is heard", |_| !mic.open());
    assert!(r.live().is_some_and(|s| !s.heard), "the live grade goes on, without an input: {:?}", r.live().map(|s| s.heard));
    r.press("live_grade.end");
    r.until("ended", |r| r.live().is_none());
}
