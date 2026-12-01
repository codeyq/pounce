//! The rules of a smart bin by hand: rows and groups of the Inspector, the question as text, one step each.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Obj, Page, Shell};
use std::sync::Arc;

struct T {
    sh: Shell,
    hl: Headless,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl T {
    fn new(query: &str) -> T {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let mut p = Project { next_id: 1000, name: "T".into(), ..Default::default() };
        for (id, name, rating, key) in [(7, "a.mov", 4, "night"), (8, "b.mov", 0, "night"), (9, "c.mov", 5, "day")] {
            let mut info = MediaInfo { duration: Time::SECOND, ..Default::default() };
            info.video.push(VideoStream { rate: FrameRate::new(25, 1), duration: Time::SECOND, width: 1920, height: 1080, frames: 25, ..Default::default() });
            p.media.insert(id, Arc::new(MediaItem { id, name: name.into(), path: format!("/nowhere/{name}"), rating, keywords: vec![key.into()], info, offline: true, ..Default::default() }));
        }
        p.bins.push(Bin { id: 50, name: "Best".into(), query: query.into(), ..Default::default() });
        let q = Sequence { name: "EP01".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), ..Default::default() };
        p.active_sequence = p.add_sequence(q);
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Edit;
        let mut hl = Headless::new(1728.0, 1117.0, 2.0);
        hl.platform().inset = 72.0;
        let mut t = T { sh, hl, _home };
        t.frames(4);
        t.sh.s.sel.set(vec![Obj::Bin(50)]);
        t.sh.s.sel.lead = Some(Obj::Bin(50));
        t.frames(4);
        t
    }
    fn frames(&mut self, n: usize) {
        let T { sh, hl, .. } = self;
        for _ in 0..n {
            hl.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    fn go(&mut self, script: &str) {
        let T { sh, hl, .. } = self;
        hl.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", hl.dump().lines().filter(|l| l.contains("inspector") || l.contains("popup")).collect::<Vec<_>>().join("\n")));
        self.frames(3);
    }
    fn query(&self) -> String {
        self.sh.s.app.engine.doc.snapshot().bins[0].query.clone()
    }
    fn at(&self) -> usize {
        self.sh.s.app.engine.doc.position().0
    }
}
#[test]
fn rules_are_rows() {
    let mut t = T::new("rating:>=3 key:night");
    let n = t.at();
    let rows = |t: &T| t.hl.tree().nodes.iter().filter(|x| x.path.contains("rules/") && x.path.ends_with("/field")).map(|x| x.value.clone()).collect::<Vec<_>>();
    assert_eq!(rows(&t), ["Rating", "Keyword"]);
    t.go("click rules/g/match/any");
    assert_eq!(t.query(), "rating:>=3 | key:night");
    t.go("click rules/g/rules.group");
    assert_eq!(t.query(), "rating:>=3 | key:night | (key:\"\" key:\"\")");
    assert_eq!(rows(&t).len(), 4);
    t.go("click g2/r2-0/value\ntype day\nkey enter");
    assert_eq!(t.query(), "rating:>=3 | key:night | (key:day key:\"\")");
    // Return alone, and what Esc takes back, change nothing
    t.go("click g2/r2-0/value\nkey enter");
    t.go("click g2/r2-0/value\ntype sun\nkey escape");
    t.go("click rules/text\ntype x\nkey escape");
    assert_eq!((t.query().as_str(), t.at()), ("rating:>=3 | key:night | (key:day key:\"\")", n + 3));
    // which field, how it is compared
    t.go("click g2/r2-1/field");
    t.go("type rating\nkey enter");
    assert_eq!(t.query(), "rating:>=3 | key:night | (key:day rating:>=3)");
    t.go("click g2/r2-1/how");
    t.go("click popup/rules.op.less");
    assert_eq!(t.query(), "rating:>=3 | key:night | (key:day rating:<3)");
    t.go("click g2/rules.not");
    assert_eq!(t.query(), "rating:>=3 | key:night | -(key:day rating:<3)");
    t.go("click rules/g/r1/rules.remove");
    assert_eq!(t.query(), "rating:>=3 | -(key:day rating:<3)");
    assert_eq!(t.at(), n + 7, "every change is one step");
    // the question itself
    t.go("click rules/text\nkey cmd+a\ntype cam:zf\nkey enter");
    assert_eq!((t.query().as_str(), rows(&t)), ("cam:zf", vec!["Camera".to_string()]));
    for _ in 0..8 {
        t.sh.s.app.engine.doc.undo();
    }
    t.frames(3);
    assert_eq!((t.query().as_str(), t.at()), ("rating:>=3 key:night", n));
    // the last rule goes: it is a smart bin still
    let mut t = T::new("key:night");
    t.go("click rules/g/r0/rules.remove");
    assert!(!t.query().is_empty() && rows(&t).len() <= 1, "{}", t.query());
}
