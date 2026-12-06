//! What stays awake : displays do while a film plays or a screen is recorded.
use pn_commands::App;
use pn_engine::Engine;
use pn_engine::capture::{FakeEye, Fakes, Phase};
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Page, Shell};
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Rig {
    sh: Shell,
    h: Headless,
    _home: pn_base::Home,
}
impl Rig {
    fn new() -> Rig {
        let _home = pn_base::Home::new();
        let r = pn_base::FrameRate::new(25, 1);
        let mut p = Project::default();
        let c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), dur: r.from_frame(1000), ..Default::default() };
        let t = Track { id: p.new_id(), target: true, clips: vec![Arc::new(c)], ..Default::default() };
        p.add_sequence(Sequence { name: "EP01".into(), rate: r, width: 320, height: 180, video: vec![Arc::new(t)], ..Default::default() });
        let sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.app.engine.sound.set_silent();
        let mut r = Rig { sh, h: Headless::new(1728.0, 1077.0, 1.0), _home };
        r.sh.s.page = Page::Edit;
        r.lit();
        r
    }
    /// What displays stay on for, after a pass.
    fn lit(&mut self) -> (bool, bool) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        h.platform().lit
    }
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let t = Instant::now();
        while !f(self) {
            assert!(t.elapsed() < Duration::from_secs(40), "never happened: {what}");
            self.lit();
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
#[test]
fn displays_stay_on_while_a_film_plays() {
    let mut r = Rig::new();
    assert_eq!(r.lit(), (false, false), "nobody watches anything");
    let e = r.sh.s.app.engine.clone();
    e.playback.play(1.0);
    assert_eq!(r.lit(), (true, false));
    e.playback.pause();
    assert_eq!(r.lit(), (false, false));
}
#[test]
fn and_while_the_screen_is_recorded() {
    let mut r = Rig::new();
    let e = r.sh.s.app.engine.clone();
    let eye = FakeEye::new("display:1", 320, 180);
    e.capture.set_fakes(Some(Fakes { eyes: vec![eye], microphone: None, system: None }));
    r.sh.s.app.doors.set(&[pn_commands::doors::Door::Capture]);
    // (a codec of software)
    r.sh.s.app.call(&pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() }, "capture", json!({"op": "record", "sources": ["display:1"], "codec": "av1"})).unwrap();
    r.until("it records", |r| r.sh.s.app.engine.capture.busy());
    assert_eq!(r.lit(), (false, true));
    let _ = e.capture.cancel();
    r.until("it is over", |r| r.sh.s.app.engine.capture.status().phase == Phase::Idle);
    assert_eq!(r.lit(), (false, false));
}
