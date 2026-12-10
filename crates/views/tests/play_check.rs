//! Test playback (play.check): it plays, and a card says what came to the screen. The display is in the hand of the test.
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::presented;
use pn_ui::prelude::{Headless, Role, Ui};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

struct Rig {
    sh: Shell,
    h: Headless,
    /// When it began: the display counts from there.
    from: Instant,
}
impl Rig {
    fn new(lang: Lang, secs: u32) -> Rig {
        set_thread_lang(Some(lang));
        let app = App::new(Engine::new());
        let call = |t: &str, a: Value| app.call(&Ctx::none(), t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}")).json;
        call("project", json!({"op": "new", "name": "film", "discard": true}));
        call("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
        call("place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": format!("{secs}s")}, "mode": "append"}));
        let mut sh = Shell::new(app);
        sh.s.page = Page::Edit;
        let mut r = Rig { sh, h: Headless::new(1440.0, 900.0, 1.0), from: Instant::now() };
        for _ in 0..10 {
            r.step(&|_| true)
        }
        r
    }
    /// A refresh; `shows`: the display shows the picture that is in it.
    fn step(&mut self, shows: &dyn Fn(u64) -> bool) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        if let Some(d) = presented::goes() {
            let n = self.from.elapsed().as_secs_f64();
            presented::came(d, if shows((n * 25.0) as u64) { 1000.0 + n } else { 0.0 })
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    #[track_caller]
    fn until(&mut self, what: &str, shows: &dyn Fn(u64) -> bool, f: impl Fn(&Rig) -> bool) {
        let t = Instant::now();
        while !f(self) {
            assert!(t.elapsed() < Duration::from_secs(60), "never: {what}; {:?} {:?}", self.sh.s.app.engine.playback.checked(), self.labels());
            self.step(shows)
        }
    }
    fn labels(&self) -> Vec<String> {
        self.h.tree().nodes.iter().filter(|n| n.path.starts_with("popup") || n.role == Role::Toast).flat_map(|n| [n.label.clone(), n.value.clone()]).filter(|l| !l.is_empty()).collect()
    }
    fn sees(&self, w: &str) -> bool {
        self.labels().iter().any(|l| l.contains(w))
    }
    fn press(&mut self, label: &str) {
        let p = self.h.tree().nodes.iter().find(|n| n.label == label && n.role == Role::Button).unwrap_or_else(|| panic!("no {label}: {:?}", self.labels())).path.clone();
        let Rig { sh, h, .. } = self;
        h.run(&format!("click {p}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap()
    }
    fn plays(&self) -> bool {
        self.sh.s.app.engine.playback.is_playing()
    }
}
/// (one test: what the display tells is one state of the process)
#[test]
fn playback_is_tested_and_a_card_tells() {
    let mut r = Rig::new(Lang::En, 6);
    r.h.ui.run("play.check");
    r.until("it plays", &|_| true, |r| r.plays());
    assert!(r.sh.s.app.engine.playback.checks());
    r.until("the card", &|_| true, |r| r.sees("frames were"));
    assert!(!r.plays());
    let o = r.sh.s.app.call(&Ctx::none(), "playback", json!({"op": "checked"})).unwrap().json;
    assert!(o["running"] == false && o["result"]["due"].as_u64().is_some_and(|n| n > 100) && o["result"].get("behind_ms").is_none(), "{o}");
    assert!(r.sees("No sound was played") && r.sees("320 × 180, 25 fps"), "{:?}", r.labels());
    r.press("Copy result");
    r.step(&|_| true);
    let text = r.h.ui.plat.clipboard_text().unwrap();
    assert!(text.contains("frames were") && text.contains("Between two frames: "), "{text}");
    // a second of which nothing comes to the screen is told
    r.press("Test again");
    r.until("it plays again", &|_| true, |r| r.plays());
    let at = (r.from.elapsed().as_secs_f64() * 25.0) as u64;
    r.until("the card again", &|n| !(at + 75..at + 100).contains(&n), |r| r.sees("frames were"));
    let o = r.sh.s.app.call(&Ctx::none(), "playback", json!({"op": "checked"})).unwrap().json;
    let n = o["result"]["missed"].as_u64().unwrap();
    assert!(n >= 20 && r.sees(&format!("{n} of ")) && r.sees("Playback resolution") && o["result"]["longest_ms"].as_f64().unwrap() > 800.0, "{o} {:?}", r.labels());
    // Space ends it: what there was until then says nothing, or little
    r.press("Test again");
    r.until("it plays once more", &|_| true, |r| r.plays());
    r.sh.s.app.engine.playback.pause();
    r.until("too little", &|_| true, |r| r.sees("Too little was played"));

    // one that is too short is refused, in words of the interface
    let mut r = Rig::new(Lang::Zh, 1);
    r.h.ui.run("play.check");
    for _ in 0..5 {
        r.step(&|_| true)
    }
    assert!(!r.plays() && r.sees("3 秒"), "{:?}", r.labels());
}
