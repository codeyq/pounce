//! Plug-ins of capture cards in the settings (hw-capture): they look and are allowed as those of video outputs are (b_raw7_video_out): by the person's hand, exactly that file; one that has
//! changed is asked about again. Against a card that is none (crates/media/tests/card/sim.c). Headless window; no device of this Mac is opened.
use pn_commands::doors::Door;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::capture::Fakes;
use pn_media::card;
use pn_ui::prelude::*;
use pn_views::session::Page;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

#[path = "../../media/tests/card/built.rs"]
mod built;

/// Hosts the plug-in when this program is started as the helper.
#[test]
fn helper() {
    if std::env::var_os("POUNCE_OFX_BE_HELPER").is_some() {
        let _ = pn_media::ofx::host::run();
        std::process::exit(0)
    }
}
struct Rig {
    sh: Shell,
    h: Headless,
    paint: pn_ui::render::Renderer,
    _home: pn_base::Home,
}
impl Rig {
    fn new() -> Rig {
        pn_media::ofx::set_helper(std::env::current_exe().unwrap(), &["--exact", "helper", "--test-threads=1", "-q"], &[("POUNCE_OFX_BE_HELPER", "1")]);
        let _home = pn_base::Home::new();
        built::put();
        let app = App::new(Engine::new());
        app.engine.sound.set_silent();
        app.engine.capture.set_fakes(Some(Fakes::default()));
        app.call(&Ctx::none(), "timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [1920, 1080]})).unwrap();
        let mut h = Headless::new(1728.0, 1400.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app), h, paint: pn_ui::render::Renderer::new().unwrap(), _home };
        *r.sh.s.app.ui.write() = Some(r.sh.host.clone());
        pn_views::prefs::install(&r.sh.s.app);
        r.sh.s.page = Page::Edit;
        r.settle();
        r.sh.s.app.doors.set(&[Door::Capture]);
        r
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..6 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(Duration::from_millis(4));
        }
        h.settle(0.5, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn node(&self, end: &str) -> Option<pn_ui::core::Node> {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with(end)).cloned()
    }
    fn labelled(&self, text: &str) -> bool {
        self.h.tree().nodes.iter().any(|n| n.label == text)
    }
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let end = Instant::now() + Duration::from_secs(30);
        while !f(self) {
            assert!(Instant::now() < end, "{what}: {}", self.h.dump().lines().filter(|l| l.contains("cards")).collect::<Vec<_>>().join("\n"));
            self.settle()
        }
    }
    fn run(&mut self, s: &str) {
        let Rig { sh, h, .. } = self;
        h.run(s, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{s}: {e}"));
        self.settle()
    }
    /// A call of an agent while the window goes on.
    fn agent(&mut self, tool: &'static str, a: Value) -> String {
        self.sh.s.prefs.agent = true;
        self.sh.s.prefs.agent_rights = 1;
        let app = self.sh.s.app.clone();
        let (tx, answer) = std::sync::mpsc::channel();
        let call = pn_base::sys::spawn("test.asks", pn_base::sys::Qos::UserInitiated, move || {
            let _ = tx.send(app.call(&Ctx { actor: "agent:robot", ..Ctx::none() }, tool, a).map(|o| o.json.to_string()).unwrap_or_else(|e| format!("{e:#}")));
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
        (0..20).for_each(|_| self.settle());
        answer.recv().unwrap()
    }
    /// Scrolls until it is in view.
    #[track_caller]
    fn show(&mut self, end: &str) -> String {
        for _ in 0..400 {
            let n = self.node(end).unwrap_or_else(|| panic!("no {end}"));
            if n.visible.h > n.rect.h - 1.0 {
                return n.path;
            }
            let dy = if n.rect.y > 700.0 { -120.0 } else { 120.0 };
            let scroll = self.node("inspector/body/scroll").map_or("edit/inspector/body/scroll".into(), |n| n.path);
            self.run(&format!("scroll {scroll} 0 {dy}"));
        }
        panic!("{end} is not in view")
    }
    #[track_caller]
    fn press(&mut self, end: &str) {
        let path = self.show(end);
        self.run(&format!("click {path}"))
    }
}
#[test]
fn a_plug_in_of_a_card_is_allowed_used_and_asked_about_again() {
    pn_ui::i18n::set_thread_lang(Some(Lang::En));
    let mut r = Rig::new();
    let allowed = || card::plugins().into_iter().find(|p| p.file == "Sim.dylib").unwrap().allowed;
    r.h.ui.persist.set_bool("section/app/cards", true);
    r.h.ui.run("connections.show");
    r.until("the plug-in is asked about", |r| r.node("cards.may.Sim").is_some_and(|n| n.label == "Allow: Sim"));
    assert!(r.node("cards.ask.Sim").is_some_and(|n| n.label.contains("a program of another maker")) && !r.labelled("Sim SDI"));
    // looked for: one that is not allowed is not run
    r.press("cards.look");
    (0..20).for_each(|_| r.settle());
    assert!(card::known().is_empty() && !r.labelled("Sim SDI"));
    // the hand of an agent allows nothing
    let path = r.show("cards.may.Sim");
    let said = r.agent("ui_control", json!({"op": "act", "path": path, "gesture": "click"}));
    assert!(!allowed(), "{said}");
    // the person's does, and what it has is there at once
    r.press("cards.may.Sim");
    r.until("its inputs", |r| r.labelled("Sim SDI") && r.labelled("Sim HDMI"));
    assert!(allowed() && r.node("cards.ask.Sim").is_none() && r.node("cards.may.Sim").is_some_and(|n| n.label == "Do not allow: Sim"));
    // one that is none says why
    r.press("cards.may.None");
    r.until("it says why", |r| r.node("cards.problem.None").is_some_and(|n| n.label.contains("no plug-in of a capture card")));
    // another file in its place is asked about again, and is not run
    let f = card::folder().join("Sim.dylib");
    let mut b = std::fs::read(&f).unwrap();
    b.push(0);
    std::fs::write(&f, &b).unwrap();
    r.press("cards.look");
    r.until("it is asked about again", |r| r.node("cards.ask.Sim").is_some() && r.node("cards.may.Sim").is_some_and(|n| n.label == "Allow: Sim") && !r.labelled("Sim SDI"));
    assert!(!allowed() && card::known().is_empty());
}
