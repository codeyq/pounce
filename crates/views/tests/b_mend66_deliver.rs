//! b-mend66, out-encoder-advanced, the window's part: "Highest quality" beside a constant rate is dimmed and says why (I-5), and the check of a job that has both says which of them holds, in
//! every language of the interface.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

struct Rig {
    sh: Shell,
    h: Headless,
    _home: pn_base::Home,
}
impl Rig {
    fn new() -> Rig {
        set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let mut p = Project { next_id: 1000, ..Default::default() };
        let v = Track { id: 5, clips: vec![Arc::new(Clip { id: 51, kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND * 10, ..Default::default() })], ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { name: "Trip".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), video: vec![Arc::new(v)], ..Default::default() });
        let sh = Shell::new(App::new(Engine::with(Document::new(p))));
        let mut h = Headless::new(1728.0, 3200.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, _home };
        r.sh.s.page = Page::Deliver;
        r.settle();
        r
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..4 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(Duration::from_millis(4));
        }
        h.settle(1.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
        self.settle();
    }
    fn set(&mut self, values: Value) {
        let app = self.sh.s.app.clone();
        app.call(&Ctx::none(), "param_set", json!({"target": "job:0", "values": values})).unwrap_or_else(|e| panic!("{values}: {e:#}"));
        self.settle()
    }
    /// What the row of the setting says of why it is dimmed.
    fn why(&self) -> String {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with("group.advanced/best_quality")).unwrap_or_else(|| panic!("no such row in\n{}", self.h.dump())).reason.clone()
    }
    /// What the check says, as soon as it has looked.
    fn finding(&mut self, there: bool) -> Option<String> {
        for _ in 0..60 {
            let f = self.h.tree().nodes.iter().find(|n| n.path.ends_with("job/finding.best_quality")).map(|n| n.label.clone());
            if f.is_some() == there {
                return f;
            }
            self.settle()
        }
        self.h.tree().nodes.iter().find(|n| n.path.ends_with("job/finding.best_quality")).map(|n| n.label.clone())
    }
}
#[test]
fn highest_quality_beside_a_constant_rate_says_why_not() {
    let mut r = Rig::new();
    let app = r.sh.s.app.clone();
    app.call(&Ctx::none(), "render", json!({"op": "set", "job": "job:0", "preset": "h264_1080", "values": {"bitrate_mbps": 12}})).unwrap();
    r.settle();
    r.run("click scroll/job.0\nscroll inspector/body/scroll 0 -4000");
    // with a variable rate it is there to be chosen
    r.set(json!({"best_quality": true}));
    assert_eq!((r.why(), r.finding(false)), (String::new(), None));
    // with a constant one it is dimmed, whether it is on or not; of one that is on the check says it too
    r.set(json!({"rate_control": "constant"}));
    assert!(r.why().contains("no effect with a constant rate"), "{:?}", r.why());
    let f = r.finding(true).expect("the check says it");
    assert!(f.contains("Highest quality") && f.contains("the rate is kept") && f.contains("Variable") && !f.contains("rate_control"), "{f}");
    let mut all = std::collections::HashSet::new();
    for l in Lang::ALL {
        set_thread_lang(Some(l));
        r.settle();
        let (why, said) = (r.why(), r.finding(true).expect("the check says it"));
        assert!(l == Lang::En || !why.contains("no effect") && !said.contains("no effect"), "{l:?}: {why} / {said}");
        assert!(all.insert(why) && all.insert(said), "{l:?}");
    }
    set_thread_lang(Some(Lang::En));
    r.set(json!({"best_quality": false}));
    assert!(r.why().contains("no effect with a constant rate") && r.finding(false).is_none());
    // the encoders of the processor keep a rate either way
    r.set(json!({"best_quality": true, "codec": "av1"}));
    assert_eq!((r.why(), r.finding(false)), (String::new(), None));
}
