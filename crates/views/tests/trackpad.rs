//! ui-gestures in the window, from synthetic events and through `ui_control(op=gesture)`: timeline, viewer, curves, node graph, objects.
use pn_base::{FrameRate, Id, Time};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::{MediaItem, VideoStream};
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::time::Duration;

struct Rig {
    sh: Shell,
    h: Headless,
    media: Id,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
impl Rig {
    /// Three clips of a recording of 10 s on a timeline of 25 fps.
    fn new() -> Rig {
        set_thread_lang(Some(Lang::Zh));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        let media = app
            .engine
            .doc
            .edit("media", "", |p| {
                let mut m = MediaItem { name: "C0001.MP4".into(), ..Default::default() };
                let rate = FrameRate::new(25, 1);
                m.info.video = vec![VideoStream {
                    codec: "hevc".into(),
                    rate,
                    width: 1920,
                    height: 1080,
                    frames: 250,
                    duration: rate.from_frame(250),
                    ..Default::default()
                }];
                m.info.duration = rate.from_frame(250);
                Ok(p.add_media(m))
            })
            .unwrap();
        call(&app, "timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [1920, 1080]}));
        for _ in 0..3 {
            call(&app, "place", json!({"source": format!("media:{media}"), "mode": "append"}));
        }
        let mut sh = Shell::new(app);
        sh.s.page = Page::Edit;
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, media, _home };
        r.settle();
        r
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..5 {
            self.step();
            std::thread::sleep(Duration::from_millis(3));
        }
        let Rig { sh, h, .. } = self;
        h.settle(1.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
        self.settle();
    }
    fn page(&mut self, p: Page) {
        self.h.ui.run(&format!("page.{}", p.id()));
        self.settle();
    }
    /// What an agent asks of the window while it runs.
    fn ask(&mut self, a: Value) -> Result<Value, String> {
        let app = self.sh.s.app.clone();
        *app.ui.write() = Some(self.sh.host.clone());
        let mut paint = pn_ui::render::Renderer::new().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            tx.send(app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, "ui_control", a).map(|o| o.json).map_err(|e| format!("{e:#}")))
        });
        let t0 = std::time::Instant::now();
        loop {
            if let Ok(r) = rx.try_recv() {
                *self.sh.s.app.ui.write() = None;
                self.settle();
                return r;
            }
            assert!(t0.elapsed().as_secs() < 60, "no answer");
            let host = self.sh.host.clone();
            for e in host.replay(&mut self.h.ui) {
                self.h.event(e);
            }
            self.step();
            host.after(&mut self.h.ui, &mut paint);
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    fn clips(&self) -> Vec<Id> {
        self.sh.s.seq().unwrap().video[0].clips.iter().map(|c| c.id).collect()
    }
    /// A widget's rectangle: x and width.
    #[track_caller]
    fn at(&self, path: &str) -> (f32, f32) {
        let n = self.h.tree().find(path).unwrap_or_else(|| panic!("{path}\n{}", self.h.tree().dump()));
        (n.rect.x, n.rect.w)
    }
    fn history(&self) -> usize {
        self.sh.s.app.engine.doc.history().len()
    }
}

#[test]
fn the_timeline() {
    let mut r = Rig::new();
    let c = format!("edit/timeline/tracks/clip.{}", r.clips()[1]);
    let steps = r.history();
    let (x0, w0) = r.at(&c);
    // pinch: time under the pointer stays
    let mid = x0 + w0 * 0.5;
    r.run(&format!("pinch {c} 0.5"));
    let (x1, w1) = r.at(&c);
    assert!((w1 / w0 - 1.5).abs() < 0.02 && (x1 + w1 * 0.5 - mid).abs() < 2.0, "{w0} {w1} {x0} {x1}");
    // scroll, and the same with momentum goes as far again
    r.run(&format!("scroll {c} -40 0"));
    let x2 = r.at(&c).0;
    assert!((x1 - x2 - 40.0).abs() < 1.5, "{x1} {x2}");
    r.run(&format!("fling {c} -30 0"));
    let x3 = r.at(&c).0;
    assert!((x2 - x3 - 60.0).abs() < 1.5, "{x2} {x3}");
    // to the start, where it stops
    r.run(&format!("fling {c} 4000 0"));
    assert_eq!(r.sh.s.tl.origin, Time::ZERO);
    // a double tap shows all of it and goes back
    let scale = r.sh.s.tl.scale;
    r.run(&format!("smartzoom {c}"));
    assert!(r.sh.s.tl.scale < scale);
    r.run(&format!("smartzoom {c}"));
    assert!((r.sh.s.tl.scale / scale - 1.0).abs() < 1e-6);
    assert_eq!(r.history(), steps, "looking changes nothing");
}
#[test]
fn the_viewer() {
    let mut r = Rig::new();
    // a small picture in the picture: where it is drawn says where the surface is
    let v = r.clips();
    call(&r.sh.s.app, "param_set", json!({"target": format!("clip:{}", v[0]), "values": {"zoom": [20, 20]}}));
    r.sh.s.click(Obj::Clip(v[0]), None);
    r.settle();
    let (view, body) = ("edit/viewer/program", "edit/viewer/transform/body");
    let steps = r.history();
    let (x0, w0) = r.at(body);
    r.run(&format!("pinch {view} 1.0"));
    let (x1, w1) = r.at(body);
    assert!((w1 / w0 - 2.0).abs() < 0.05, "{w0} {w1}");
    assert!(((x1 + w1 * 0.5) - (x0 + w0 * 0.5)).abs() < 2.0, "around the pointer: {x0} {x1}");
    r.run(&format!("scroll {view} -50 0"));
    let x2 = r.at(body).0;
    assert!((x1 - x2 - 50.0).abs() < 1.5, "{x1} {x2}");
    r.run(&format!("fling {view} -20 0"));
    assert!((x2 - r.at(body).0 - 40.0).abs() < 1.5);
    r.run(&format!("smartzoom {view}"));
    assert!((r.at(body).1 - w0).abs() < 1.5, "fits again: {} {w0}", r.at(body).1);
    assert_eq!(r.history(), steps, "looking changes nothing");
}
/// Where points of a graph are drawn, left to right; what is out of view is not among them.
fn points(r: &Rig, of: &str) -> Vec<(String, f32, f32)> {
    let n =
        r.h.tree()
            .nodes
            .iter()
            .filter(|n| (n.addr.contains(of) || n.path.contains(of) && n.addr.starts_with("node:")) && n.visible.w > 4.0);
    let mut x: Vec<_> = n.map(|n| (n.path.clone(), n.rect.x + n.rect.w * 0.5, n.rect.y + n.rect.h * 0.5)).collect();
    x.sort_by(|a, b| a.1.total_cmp(&b.1));
    x
}
/// Pinch, scroll, momentum and double tap on a graph with three points around its middle.
fn graph(r: &mut Rig, of: &str, across: bool) {
    let steps = r.history();
    let before = points(r, of);
    assert!(before.len() >= 3, "{of}: {before:?}\n{}", r.h.tree().dump());
    let mid = before[before.len() / 2].clone();
    let near: Vec<(String, f32, f32)> = before.iter().filter(|p| (p.1 - mid.1).abs() > 2.0).cloned().collect();
    let at = |r: &Rig, path: &str| r.h.tree().find(path).map(|n| (n.rect.x + n.rect.w * 0.5, n.rect.y + n.rect.h * 0.5));
    // the two beside the middle stay in view
    let (l, e) = (near.iter().rfind(|p| p.1 < mid.1).unwrap().clone(), near.iter().find(|p| p.1 > mid.1).unwrap().clone());
    r.run(&format!("pinch {} 0.25", mid.0));
    let (m1, l1, e1) = (at(r, &mid.0).unwrap(), at(r, &l.0).unwrap(), at(r, &e.0).unwrap());
    assert!((m1.0 - mid.1).abs() < 2.0, "{of}: the point under the pointer stays: {mid:?} {m1:?}");
    assert!(((e1.0 - l1.0) / (e.1 - l.1) - 1.25).abs() < 0.03, "{of}: {} {} {before:?}", e1.0 - l1.0, e.1 - l.1);
    let d = if across { (-12.0, 0.0) } else { (0.0, -12.0) };
    let part = |p: (f32, f32)| if across { p.0 } else { p.1 };
    r.run(&format!("scroll {} {} {}", mid.0, d.0, d.1));
    let m2 = at(r, &mid.0).unwrap();
    assert!((part(m1) - part(m2) - 12.0).abs() < 1.5, "{of}: two fingers: {m1:?} {m2:?}");
    r.run(&format!("fling {} {} {}", mid.0, d.0 / 2.0, d.1 / 2.0));
    let m3 = at(r, &mid.0).unwrap();
    assert!((part(m2) - part(m3) - 12.0).abs() < 1.5, "{of}: with its momentum: {m2:?} {m3:?}");
    r.run(&format!("smartzoom {}", mid.0));
    let m4 = at(r, &mid.0).unwrap();
    assert!((m4.0 - m3.0).abs() > 1.0 || (m4.1 - m3.1).abs() > 1.0, "{of}: a double tap fits");
    assert_eq!(r.history(), steps, "{of}: looking changes nothing");
}
#[test]
fn curves() {
    let mut r = Rig::new();
    r.page(Page::Color);
    let v = r.clips();
    let pts = json!([[0.0, 0.0], [0.4, 0.4], [0.5, 0.5], [0.6, 0.6], [1.0, 1.0]]);
    call(&r.sh.s.app, "grade", json!({"op": "set_curve", "clips": [format!("clip:{}", v[0])], "curve": "y", "points": pts}));
    r.sh.s.click(Obj::Clip(v[0]), None);
    r.settle();
    graph(&mut r, ".curves.y[", true);
}
#[test]
fn the_node_graph() {
    let mut r = Rig::new();
    r.page(Page::Color);
    let v = r.clips();
    for _ in 0..3 {
        call(&r.sh.s.app, "grade_node", json!({"op": "add", "clip": format!("clip:{}", v[0])}));
    }
    r.sh.s.click(Obj::Clip(v[0]), None);
    r.settle();
    graph(&mut r, "/nodes/graph/", true);
}
#[test]
fn a_swipe_goes_back_and_forward() {
    let mut r = Rig::new();
    let v = r.clips();
    let here = |r: &Rig| r.sh.s.playback().position();
    r.sh.s.click(Obj::Clip(v[2]), None);
    r.settle();
    let there = here(&r);
    assert!(there > Time::from_secs(19.0), "{there:?}");
    r.run("swipe edit/viewer/program left");
    assert_eq!(here(&r), Time::ZERO, "back, like ⌥←");
    r.run("swipe edit/timeline/panel right");
    assert_eq!(here(&r), there, "forward, like ⌥→, over any panel");
    r.run("swipe edit/timeline/panel up");
    assert_eq!(here(&r), there);
    let steps = r.history();
    r.run("swipe edit/viewer/program left\nswipe edit/viewer/program left");
    assert_eq!(r.history(), steps);
}
#[test]
fn a_force_click_opens_what_a_double_click_opens() {
    // a clip: the source side has its media, whatever was selected
    let seen = |r: &Rig| (r.sh.s.source.media, r.sh.s.sel.to_vec());
    let (mut a, mut b) = (Rig::new(), Rig::new());
    let c = format!("edit/timeline/tracks/clip.{}", a.clips()[1]);
    assert_eq!(a.sh.s.source.media, 0);
    a.run(&format!("dblclick {c}"));
    b.run(&format!("force {c}"));
    assert_eq!(seen(&b), seen(&a), "a clip");
    assert!(b.sh.s.source.media != 0 || b.h.tree().dump() != Rig::new().h.tree().dump());
    let steps = b.history();
    // it was no drag and no click: the clip is where it was, the next drag is one
    let start = |r: &Rig| r.sh.s.seq().unwrap().clip(r.clips()[1]).unwrap().start;
    let at = start(&b);
    b.run(&format!("force {c}\nhover edit/timeline/panel"));
    assert!(start(&b) == at && b.history() == steps);
    // a media item in the pool
    let (mut a, mut b) = (Rig::new(), Rig::new());
    let m = "edit/browser/pool/grid/rows/0/0/C0001.MP4";
    a.run(&format!("dblclick {m}"));
    b.run(&format!("force {m}"));
    assert_eq!(seen(&b), seen(&a), "a media item");
    assert_eq!(b.sh.s.source.media, b.media);
    // what is no object: a press like any other
    let mut r = Rig::new();
    let sel = r.sh.s.sel.to_vec();
    r.run("force edit/editbar/zoom");
    assert!(r.sh.s.sel.to_vec() == sel && r.sh.s.source.media == 0);
}
#[test]
fn agents_have_the_same_gestures() {
    let mut r = Rig::new();
    let c = format!("edit/timeline/tracks/clip.{}", r.clips()[1]);
    let (_, w0) = r.at(&c);
    r.ask(json!({"op": "gesture", "kind": "pinch", "path": c, "value": 0.5})).unwrap();
    assert!((r.at(&c).1 / w0 - 1.5).abs() < 0.02);
    let x = r.at(&c).0;
    r.ask(json!({"op": "gesture", "kind": "scroll", "path": c, "value": "-20 0"})).unwrap();
    assert!((x - r.at(&c).0 - 20.0).abs() < 1.5);
    r.ask(json!({"op": "gesture", "kind": "momentum", "path": c, "value": "-20 0"})).unwrap();
    assert!((x - r.at(&c).0 - 60.0).abs() < 1.5);
    r.ask(json!({"op": "gesture", "kind": "smart_zoom", "path": c})).unwrap();
    r.ask(json!({"op": "gesture", "kind": "force_click", "path": c})).unwrap();
    r.ask(json!({"op": "gesture", "kind": "swipe", "path": "edit/viewer/panel", "value": "left"})).unwrap();
    for (a, why) in [
        (json!({"op": "gesture", "kind": "wave", "path": c}), "kind"),
        (json!({"op": "gesture", "kind": "pinch", "path": "nowhere/at.all", "value": 0.1}), "nowhere"),
        (json!({"op": "gesture", "kind": "swipe", "path": c, "value": "sideways"}), "left"),
        (json!({"op": "gesture", "kind": "pinch"}), "path"),
    ] {
        let e = r.ask(a.clone()).unwrap_err();
        assert!(e.contains(why), "{a}: {e}");
    }
}
