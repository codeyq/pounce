//! The outputs of video cards in the window (hw-video-io): the section Video outputs of the settings and the menu of displays, against the simulated driver
//! (crates/media/tests/video_out/driver.c). Headless window; no device of this Mac is opened.
use pn_commands::{App, Ctx};
use pn_engine::{Engine, video_out};
use pn_ui::prelude::*;
use pn_views::session::Page;
use pn_views::shell::Shell;
use serde_json::json;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[path = "../../media/tests/video_out/built.rs"]
mod built;

/// Hosts the plug-in when this program is started as the helper.
#[test]
fn helper() {
    if std::env::var_os("POUNCE_OFX_BE_HELPER").is_some() {
        let _ = pn_media::ofx::host::run();
        std::process::exit(0)
    }
}
fn dir() -> PathBuf {
    std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("video-out-window-{}", std::process::id()))
}
struct Rig {
    sh: Shell,
    h: Headless,
    paint: pn_ui::render::Renderer,
    _home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        self.sh.s.app.engine.video_out.stop();
        for f in ["frames.bin", "open", "closed"] {
            let _ = std::fs::remove_file(dir().join(f));
        }
        let _ = std::fs::remove_dir(dir());
    }
}
impl Rig {
    fn new() -> Rig {
        std::fs::create_dir_all(dir()).unwrap();
        pn_media::ofx::set_helper(std::env::current_exe().unwrap(), &["--exact", "helper", "--test-threads=1", "-q"], &[("POUNCE_OFX_BE_HELPER", "1"), ("POUNCE_SIM_CARD", dir().to_str().unwrap())]);
        let _home = pn_base::Home::new();
        std::fs::create_dir_all(video_out::folder()).unwrap();
        std::fs::copy(built::driver(), video_out::folder().join("Simulated.dylib")).unwrap();
        let app = App::new(Engine::new());
        app.engine.sound.set_silent();
        app.call(&Ctx::none(), "timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [1920, 1080]})).unwrap();
        app.call(&Ctx::none(), "place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": 4}, "mode": "append"})).unwrap();
        let mut h = Headless::new(1728.0, 1400.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app), h, paint: pn_ui::render::Renderer::new().unwrap(), _home };
        *r.sh.s.app.ui.write() = Some(r.sh.host.clone());
        pn_views::prefs::install(&r.sh.s.app);
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    fn settle(&mut self) {
        for _ in 0..6 {
            let Rig { sh, h, .. } = self;
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(Duration::from_millis(4));
        }
        let Rig { sh, h, .. } = self;
        h.settle(0.5, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn node(&self, end: &str) -> Option<pn_ui::core::Node> {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with(end)).cloned()
    }
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let end = Instant::now() + Duration::from_secs(30);
        while !f(self) {
            assert!(Instant::now() < end, "{what}: {}", self.h.dump().lines().filter(|l| l.contains("video_out")).collect::<Vec<_>>().join("\n"));
            self.settle()
        }
    }
    fn run(&mut self, s: &str) {
        let Rig { sh, h, .. } = self;
        h.run(s, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{s}: {e}"));
        self.settle()
    }
    /// A call of an agent while the window goes on.
    fn agent(&mut self, tool: &'static str, a: serde_json::Value) -> Result<serde_json::Value, String> {
        let app = self.sh.s.app.clone();
        let (tx, answer) = std::sync::mpsc::channel();
        let call = pn_base::sys::spawn("test.asks", pn_base::sys::Qos::UserInitiated, move || {
            let _ = tx.send(app.call(&Ctx { actor: "agent:robot", ..Ctx::none() }, tool, a).map(|o| o.json).map_err(|e| format!("{e:#}")));
        });
        let end = Instant::now() + Duration::from_secs(30);
        while !call.is_finished() {
            assert!(Instant::now() < end, "{tool} did not answer");
            let host = self.sh.host.clone();
            for e in host.replay(&mut self.h.ui) {
                self.h.event(e);
            }
            let Rig { sh, h, .. } = self;
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            host.after(&mut self.h.ui, &mut self.paint);
            std::thread::sleep(Duration::from_millis(2));
        }
        call.join().unwrap();
        answer.recv().unwrap()
    }
    /// Scrolls until it is in view.
    #[track_caller]
    fn show(&mut self, end: &str) {
        for _ in 0..400 {
            let n = self.node(end).unwrap_or_else(|| panic!("no {end}"));
            if n.visible.h > n.rect.h - 1.0 {
                break;
            }
            let dy = if n.rect.y > 700.0 { -120.0 } else { 120.0 };
            let scroll = self.node("inspector/body/scroll").map_or("edit/inspector/body/scroll".into(), |n| n.path);
            self.run(&format!("scroll {scroll} 0 {dy}"));
        }
    }
    /// Presses something of the section, once it is in view.
    #[track_caller]
    fn press(&mut self, end: &str) {
        self.show(end);
        let path = self.node(end).unwrap().path;
        self.run(&format!("click {path}"))
    }
    /// The line of the menu of displays for an output: opened, looked at, pressed or left.
    fn menu(&mut self, name: &str, press: bool) -> Option<bool> {
        self.run("rclick top/window.second");
        let n = self.h.tree().nodes.iter().find(|n| n.label == format!("Picture on {name}")).cloned();
        match &n {
            Some(n) if press => self.run(&format!("click {}", n.path)),
            _ => self.run("key escape"),
        }
        n.map(|n| n.flags.has(pn_ui::core::a11y::Flags::CHECKED))
    }
}
#[test]
fn a_card_is_allowed_started_seen_and_ended() {
    pn_ui::i18n::set_thread_lang(Some(Lang::En));
    let mut r = Rig::new();
    r.h.ui.persist.set_bool("section/app/video_out", true);
    r.h.ui.run("connections.show");
    r.until("the plug-in is asked about", |r| r.node("video_out.may.Simulated").is_some_and(|n| n.label == "Allow: Simulated"));
    assert!(r.node("video_out.ask.Simulated").is_some_and(|n| n.label.contains("a program of another maker")) && r.node("video_out.start.Simulated∕sdi").is_none());
    // the hand of an agent allows nothing
    r.show("video_out.may.Simulated");
    let path = r.node("video_out.may.Simulated").unwrap().path;
    let said = r.agent("ui_control", json!({"op": "act", "path": path, "gesture": "click"}));
    for _ in 0..20 {
        r.settle()
    }
    assert!(!video_out::plugins()[0].allowed, "{said:?}");
    r.press("video_out.may.Simulated");
    r.until("allowed", |r| r.node("video_out.start.Simulated∕sdi").is_some());
    assert!(video_out::plugins()[0].allowed && r.node("video_out.ask.Simulated").is_none());
    // shown: the format that fits the timeline
    r.press("video_out.start.Simulated∕sdi");
    r.until("it is on", |r| r.node("video_out.on").is_some_and(|n| n.label == "Simulated SDI · 1080p25 · SDR"));
    assert_eq!((r.menu("Simulated SDI", false), r.menu("Simulated HDMI", false), r.menu("Nothing", false)), (Some(true), Some(false), None));
    // what is seen there has the pixels of the card, though the viewer is smaller
    let side = r.node("viewer/program").map(|n| n.rect.w).unwrap_or(0.0);
    assert!(side < 1800.0, "{side}");
    r.until("the pixels of the card", |r| r.sh.s.app.engine.playback.on_screen().is_some_and(|f| f.tex.width() == 1920));
    r.until("bars", |_| built::frames(&dir()).last().is_some_and(|f| f.w == 1920 && f.luma(200, 200) > 300));
    // ended in the menu of displays, and begun again there
    assert_eq!(r.menu("Simulated SDI", true), Some(true));
    r.until("it is off", |r| r.sh.s.app.engine.video_out.status().is_none());
    assert_eq!(r.menu("Simulated SDI", true), Some(false));
    r.until("it is on again", |r| r.sh.s.app.engine.video_out.status().is_some());
    r.until("the section says it", |r| r.node("video_out.end").is_some());
    r.press("video_out.end");
    r.until("ended", |r| r.sh.s.app.engine.video_out.status().is_none());
    // not allowed any more
    r.press("video_out.may.Simulated");
    r.until("not allowed", |r| r.node("video_out.start.Simulated∕sdi").is_none() && !video_out::plugins()[0].allowed);
}
