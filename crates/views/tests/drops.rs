//! What a person drops past the end of a list goes to its end, whatever the list: effects of a strip in the mixer, several jobs of the queue at once.
//! (A command of an agent names a place that is one, or is refused: commands/tests/agent_use3.rs, `places_in_lists`.)
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::Project;
use pn_ui::prelude::*;
use pn_views::Obj;
use pn_views::session::Page;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::time::Duration;

struct Rig {
    sh: Shell,
    h: Headless,
    _home: pn_base::Home,
}
impl Rig {
    fn new(page: Page, make: impl Fn(&dyn Fn(&str, Value) -> Value)) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        call("timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [64, 36]}));
        call("place", json!({"source": {"kind": "generator", "generator": pn_model::schemas::GENERATORS[0].id, "duration": "2"}}));
        make(&call);
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app), h, _home };
        r.sh.s.page = page;
        r.settle();
        r
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..8 {
            self.step();
            std::thread::sleep(Duration::from_millis(4));
        }
        let Rig { sh, h, .. } = self;
        h.settle(2.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn project(&self) -> pn_model::ProjectRef {
        self.sh.s.app.engine.doc.snapshot()
    }
    /// Where the node of an object is.
    /// (an effect is in the inspector too: the one of the mixer)
    fn at(&self, addr: &str) -> Rect {
        self.h.tree().nodes.iter().find(|n| n.addr == addr && !n.visible.is_empty() && (!addr.starts_with("fx:") || n.path.contains("mixer"))).map(|n| n.visible).unwrap_or_else(|| panic!("no {addr}\n{}", self.h.dump()))
    }
    /// Pressed at one point, moved in steps, released at another.
    fn drag(&mut self, from: Vec2, to: Vec2) {
        self.h.mouse_move(from.x, from.y);
        self.step();
        self.h.mouse_down(from.x, from.y);
        self.step();
        for i in 1..=12 {
            let t = i as f32 / 12.0;
            self.h.mouse_move(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
            self.step();
        }
        self.step();
        self.h.mouse_up(to.x, to.y);
        self.settle();
    }
}
fn jobs(p: &Project) -> Vec<u64> {
    p.queue.iter().map(|j| j.id).collect()
}
#[test]
fn several_jobs_dropped_past_the_end_of_the_queue() {
    let dir = std::env::temp_dir().join(format!("pn-drops-{}", std::process::id()));
    let d = dir.clone();
    let mut r = Rig::new(Page::Deliver, move |call| {
        for n in ["a", "b", "c", "d"] {
            call("render", json!({"op": "add", "start": false, "path": d.join(format!("{n}.wav")), "settings": {"kind": "audio_only", "audio": "pcm24"}}));
        }
    });
    let was = jobs(&r.project());
    let steps = r.sh.s.app.engine.doc.history().len();
    // the first and the third are chosen, and dragged by the first, far below the last one
    r.sh.s.sel.set(vec![Obj::Job(was[0]), Obj::Job(was[2])]);
    r.settle();
    let (first, last) = (r.at(&format!("job:{}", was[0])), r.at(&format!("job:{}", was[3])));
    let from = vec2(first.x + first.w * 0.5, first.y + 8.0);
    r.drag(from, vec2(from.x, last.b() + 60.0));
    assert_eq!(jobs(&r.project()), [was[1], was[3], was[0], was[2]], "in their order, at the end; said: {:?}", r.sh.s.notices.iter().map(|n| &n.text).collect::<Vec<_>>());
    assert!(r.sh.s.app.engine.doc.history().len() > steps);
    assert!(r.sh.s.notices.is_empty(), "nothing was refused: {:?}", r.sh.s.notices.iter().map(|n| &n.text).collect::<Vec<_>>());
    // one alone, past the end as well, and to the front
    let (b, c) = (r.at(&format!("job:{}", was[1])), r.at(&format!("job:{}", was[2])));
    r.sh.s.sel.set(vec![Obj::Job(was[1])]);
    r.settle();
    r.drag(vec2(b.x + b.w * 0.5, b.y + 8.0), vec2(c.x + c.w * 0.5, c.b() + 200.0));
    assert_eq!(jobs(&r.project()), [was[3], was[0], was[2], was[1]]);
    let _ = std::fs::remove_dir_all(dir);
}
#[test]
fn effects_dropped_past_the_end_of_a_strip() {
    let mut r = Rig::new(Page::Audio, |call| {
        for t in ["compressor", "limiter", "reverb"] {
            call("fx", json!({"op": "add", "target": "track:A1", "type": t, "domain": "audio"}));
        }
        call("fx", json!({"op": "add", "target": "track:A2", "type": "compressor", "domain": "audio"}));
    });
    let list = |r: &Rig, t: usize| -> Vec<u64> { r.project().active().unwrap().audio[t].afx.iter().map(|e| e.id).collect() };
    let (a, b) = (list(&r, 0), list(&r, 1));
    assert_eq!((a.len(), b.len()), (3, 1));
    // between two others: where the line is
    let (x, y) = (r.at(&format!("fx:{}", a[0])), r.at(&format!("fx:{}", a[1])));
    r.drag(x.center(), vec2(y.center().x, y.b() - 2.0));
    assert_eq!(list(&r, 0), [a[1], a[0], a[2]]);
    let (x, y) = (r.at(&format!("fx:{}", a[2])), r.at(&format!("fx:{}", a[0])));
    r.drag(x.center(), vec2(y.center().x, y.y + 2.0));
    assert_eq!(list(&r, 0), [a[1], a[2], a[0]]);
    let (x, y) = (r.at(&format!("fx:{}", a[0])), r.at(&format!("fx:{}", a[1])));
    r.drag(x.center(), vec2(y.center().x, y.y + 2.0));
    let a = list(&r, 0);
    // the first one, below the last one of its strip
    let (x, z) = (r.at(&format!("fx:{}", a[0])), r.at(&format!("fx:{}", a[2])));
    r.drag(x.center(), vec2(z.center().x, z.b() + 8.0));
    assert_eq!(list(&r, 0), [a[1], a[2], a[0]], "said: {:?}", r.sh.s.notices.iter().map(|n| &n.text).collect::<Vec<_>>());
    // two of them, between which the third lies, to the end: they stay in their order
    let l = list(&r, 0);
    r.sh.s.sub.set(vec![Obj::Fx(0, l[0]), Obj::Fx(0, l[1])]);
    r.settle();
    let (x, z) = (r.at(&format!("fx:{}", l[0])), r.at(&format!("fx:{}", l[2])));
    r.drag(x.center(), vec2(z.center().x, z.b() + 8.0));
    assert_eq!(list(&r, 0), [l[2], l[0], l[1]]);
    r.drag(r.at(&format!("fx:{}", l[2])).center(), vec2(z.center().x, z.b() + 8.0));
    assert_eq!(list(&r, 0), l);
    // into another strip, past its end
    let (x, y) = (r.at(&format!("fx:{}", a[1])), r.at(&format!("fx:{}", b[0])));
    r.drag(x.center(), vec2(y.center().x, y.b() + 30.0));
    assert_eq!((list(&r, 0), list(&r, 1)), (vec![a[2], a[0]], vec![b[0], a[1]]), "said: {:?}", r.sh.s.notices.iter().map(|n| &n.text).collect::<Vec<_>>());
    assert!(r.sh.s.notices.is_empty(), "nothing was refused: {:?}", r.sh.s.notices.iter().map(|n| &n.text).collect::<Vec<_>>());
}
