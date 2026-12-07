//! aud-voice-tools in the window: Audio › Speak text… opens Voices in the application's Inspector, a text is said at the playhead by a press, Say again
//! brings a clip's text back and says it again in its place, and the word of a person is written down and taken back there. The voices of the system
//! are a stand-in (`voices::pretend`): nothing speaks, nothing is heard.
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_speech::apple::voices::{self, Said, Voice};
use pn_ui::core::{Event, Phase};
use pn_ui::prelude::*;
use pn_views::session::Page;
use pn_views::shell::Shell;
use pn_views::Obj;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

pn_gpu::shader_host!();

struct Rig {
    sh: Shell,
    h: Headless,
    _home: pn_base::Home,
}
impl Rig {
    fn new() -> Rig {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        voices::pretend(Some(Box::new(|q| {
            let v = vec![Voice { id: "test.voice".into(), name: "Test".into(), language: "en-US".into(), quality: "default".into() }];
            Ok((v, q.map(|(text, _, way)| Said { rate: 22050, samples: vec![0.1; (text.chars().count() as f64 * 0.05 / way.speed as f64 * 22050.0) as usize] })))
        })));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        let call = |tool: &str, a: Value| app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
        call("timeline", json!({"op": "create", "name": "Main", "rate": "25"}));
        call("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "4"}, "mode": "append"}));
        let mut h = Headless::new(3600.0, 3000.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app), h, _home };
        *r.sh.s.app.ui.write() = Some(r.sh.host.clone());
        pn_views::prefs::install(&r.sh.s.app);
        r.sh.host.set_limit(Duration::from_secs(180));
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
    /// Scrolls the Inspector until the element is seen whole.
    fn reveal(&mut self, path: &str) {
        for _ in 0..300 {
            let nodes = self.h.tree().nodes.clone();
            let Some(n) = nodes.iter().find(|n| n.path == path) else { return };
            if n.visible.h > n.rect.h - 1.0 {
                return;
            }
            let root: String = path.split('/').take(4).collect::<Vec<_>>().join("/");
            let Some(c) = nodes.iter().filter(|m| m.path.starts_with(&root) && m.visible.h > 12.0).map(|m| m.visible.center()).nth(2) else { return };
            self.h.event(Event::MouseMove { pos: c, delta: vec2(0.0, 0.0) });
            self.h.event(Event::Scroll { pos: c, delta: vec2(0.0, if n.rect.y < c.y { 160.0 } else { -160.0 }), precise: true, phase: Phase::Changed });
            self.step();
        }
    }
    #[track_caller]
    fn click(&mut self, path: &str) {
        self.reveal(path);
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(&format!("click {path}"), &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{path}: {e:#}");
        }
        self.settle();
    }
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let t = Instant::now();
        while !f(self) {
            assert!(t.elapsed() < Duration::from_secs(60), "{what}:\n{}", self.h.dump());
            self.settle();
        }
        self.settle();
    }
    fn node(&self, part: &str, label: &str) -> Option<String> {
        self.h.tree().nodes.iter().find(|n| n.label == label && n.path.contains(part)).map(|n| n.path.clone())
    }
    fn reads(&self, what: &str) -> bool {
        self.h.tree().nodes.iter().any(|n| n.label.contains(what) || n.value.contains(what))
    }
    #[track_caller]
    fn press(&mut self, label: &str) {
        let p = self.node("app/voices/", label).unwrap_or_else(|| panic!("{label}:\n{}", self.h.dump()));
        self.click(&p)
    }
    fn speech(&self) -> Vec<(pn_base::Id, pn_base::Time, String)> {
        let p = self.sh.s.app.project();
        let s = p.seq(p.active_sequence).unwrap();
        s.audio.iter().flat_map(|t| &t.clips).filter_map(|c| p.media.get(&c.media).and_then(|m| m.fields.get("speech_text")).map(|t| (c.id, c.start, t.clone()))).collect()
    }
}
/// The menu opens the section; what is written is said at the playhead by a press, in one step of undo; Say again brings it back and says it again in its place.
#[test]
fn a_text_is_said_in_the_window() {
    let mut r = Rig::new();
    r.sh.s.app.engine.playback.seek(pn_base::Time::SECOND, false);
    r.h.ui.run("audio.speak");
    r.settle();
    r.until("the section", |r| r.node("app/voices/", "Say at playhead").is_some() && r.reads("Test · en-US"));
    // nothing written: the press says why
    assert!(r.h.tree().nodes.iter().any(|n| n.label == "Say at playhead" && n.path.contains("app/voices/") && n.reason == "Write what is said first"), "{}", r.h.dump());
    r.sh.s.win.voices.text = "Hello from the window".into();
    r.settle();
    r.press("Say at playhead");
    r.until("said", |r| r.speech().len() == 1);
    let (id, at, text) = r.speech()[0].clone();
    assert_eq!((at, text.as_str()), (pn_base::Time::SECOND, "Hello from the window"));
    // Say again: the clip's text comes back, is changed, and is said in its place
    r.sh.s.sel.replace(Obj::Clip(id));
    r.settle();
    r.sh.s.win.voices.text.clear();
    r.h.ui.run("audio.sayAgain");
    r.settle();
    assert_eq!(r.sh.s.win.voices.text, "Hello from the window");
    r.sh.s.win.voices.text = "Hello again".into();
    r.settle();
    r.press("Say again in its place");
    r.until("said again", |r| r.speech().first().is_some_and(|x| x.2 == "Hello again"));
    assert_eq!(r.speech().len(), 1);
    assert_eq!(r.speech()[0].0, id);
    r.h.ui.run("edit.undo");
    r.until("undone", |r| r.speech().first().is_some_and(|x| x.2 == "Hello from the window"));
}
/// The word of a person is written down in the window and taken back there.
#[test]
fn a_consent_is_written_down_and_taken_back() {
    let mut r = Rig::new();
    r.h.ui.persist.set_bool("section/app/voices/consents", true);
    r.h.ui.run("audio.consents");
    r.settle();
    r.until("the section", |r| r.node("app/voices/", "Write Down").is_some());
    // the fields are filled as a person types them
    for (label, text) in [("Whose voice", "Ann Example"), ("Day they agreed", "2026-12-01"), ("What for", "the film")] {
        let p = r.node("app/voices/", label).unwrap_or_else(|| panic!("{label}:\n{}", r.h.dump()));
        r.click(&p);
        let Rig { sh, h, .. } = &mut r;
        h.run(&format!("type {text}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        r.settle();
    }
    r.press("They agreed");
    r.press("Write Down");
    r.until("written", |r| r.sh.s.app.project().consents.len() == 1);
    let c = r.sh.s.app.project().consents[0].clone();
    assert!(c.agreed && c.who == "Ann Example" && c.when == "2026-12-01" && c.purpose == "the film" && c.written_by == "person", "{c:?}");
    r.until("listed", |r| r.reads("Ann Example agreed on 2026-12-01: the film"));
    r.press("Take back the record of Ann Example");
    r.until("taken back", |r| r.sh.s.app.project().consents.is_empty());
}
