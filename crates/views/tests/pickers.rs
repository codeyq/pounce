//! The pickers of a balance in the interface (color-auto): a button at the wheel, a click in the viewer, and the place has no colour; one step, the same
//! as the command gives for that place; Esc, a node that is off, a place that cannot be it, a clip that is not shown.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_render::RenderOpts;
use pn_ui::prelude::{Flags, Headless};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

const CLIP: Id = 51;
struct Rig {
    sh: Shell,
    h: Headless,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Rig {
    /// Half of the picture has one colour, half another.
    fn new(a: [f32; 3], b: [f32; 3]) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(pn_ui::prelude::Lang::En));
        let _home = pn_base::Home::new();
        let mut p = Project { next_id: 1000, ..Default::default() };
        (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
        let mut clip = |id: Id, at: i64| {
            let mut c = Clip { id, name: "Shot".into(), kind: ClipKind::Generator, generator: "checkerboard".into(), start: Time::SECOND * at, dur: Time::SECOND * 2, ..Default::default() };
            let s = schemas::generator("checkerboard").unwrap();
            for (k, v) in [("size", json!(960)), ("a", json!([a[0], a[1], a[2], 1.0])), ("b", json!([b[0], b[1], b[2], 1.0]))] {
                c.gen_params.set_json(s, k, &v, None).unwrap();
            }
            Arc::new(c)
        };
        let v = Track { id: 5, clips: vec![clip(CLIP, 0), clip(CLIP + 1, 2)], ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { name: "EP01".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), video: vec![Arc::new(v)], ..Default::default() });
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Color;
        let mut r = Rig { sh, h: Headless::new(1728.0, 1117.0, 2.0), _home };
        r.step(6);
        r.sh.s.click(Obj::Clip(CLIP), None);
        r.step(4);
        r
    }
    fn step(&mut self, n: usize) {
        for _ in 0..n {
            let sh = &mut self.sh;
            self.h.step(1.0 / 60.0, &mut |ui| sh.ui(ui));
        }
    }
    fn run(&mut self, script: &str) {
        let sh = &mut self.sh;
        if let Err(e) = self.h.run(script, &mut |ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", self.h.dump());
        }
        self.step(3);
    }
    /// Until what runs in the background is done.
    fn settle(&mut self) {
        let t0 = Instant::now();
        loop {
            self.step(2);
            if self.sh.s.tasks.running() == 0 {
                break;
            }
            assert!(t0.elapsed() < Duration::from_secs(60), "nothing came of it");
            std::thread::sleep(Duration::from_millis(5));
        }
        self.step(4);
    }
    fn steps(&self) -> usize {
        self.sh.s.app.engine.doc.position().0
    }
    fn node(&self) -> Option<Node> {
        let p = self.sh.s.app.engine.doc.snapshot();
        let c = p.active().unwrap().clip(CLIP).unwrap().clone();
        c.grade.as_ref().map(|g| g.nodes[0].clone())
    }
    fn value(&self, id: &str) -> [f32; 4] {
        let s = schemas::node();
        self.node().map_or(s.defs[s.find(id).unwrap()].def, |n| n.params.value(s, id, Time::ZERO))
    }
    /// In the left (false) or right half of the picture in the viewer, above its middle (where the fields of the board meet).
    fn at(&self, right: bool) -> (f32, f32) {
        let r = self.h.tree().find("viewer/program").unwrap_or_else(|| panic!("{}", self.h.dump())).rect;
        (r.x + r.w * if right { 0.75 } else { 0.25 }, r.y + r.h * 0.25)
    }
    fn button(&self, id: &str) -> pn_ui::core::a11y::Node {
        self.h.tree().nodes.iter().find(|n| n.path.contains("inspector/") && n.path.ends_with(id)).cloned().unwrap_or_else(|| panic!("no {id}\n{}", self.h.dump()))
    }
    fn press(&mut self, id: &str) {
        let p = self.button(id).path;
        self.run(&format!("click {p}"));
    }
    fn pick(&mut self, id: &str, right: bool) {
        self.press(id);
        self.click(right);
        self.settle();
    }
    fn click(&mut self, right: bool) {
        let (x, y) = self.at(right);
        self.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}"));
    }
    fn picture(&self, right: bool) -> [f32; 3] {
        let q = self.sh.s.app.engine.doc.snapshot().active().unwrap().clone();
        let i = self.sh.s.app.engine.render_frame(&q, Time::ZERO, &RenderOpts::new(192, 108)).unwrap();
        let p = i.px[27 * 192 + if right { 144 } else { 48 }];
        [p[0], p[1], p[2]]
    }
    fn toasts(&self) -> String {
        self.h.dump().lines().filter(|l| l.contains("toast")).collect::<Vec<_>>().join("\n")
    }
}
fn spread(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}
const WARM: [f32; 3] = [0.56, 0.47, 0.40];
const PALE: [f32; 3] = [0.86, 0.80, 0.71];
const DARK: [f32; 3] = [0.12, 0.09, 0.14];
#[test]
fn a_grey_place_loses_its_colour() {
    let mut r = Rig::new(WARM, DARK);
    assert!(spread(r.picture(false)) > 0.1);
    let n = r.steps();
    r.pick("pick.grey", false);
    assert!(spread(r.picture(false)) < 0.008, "{:?}\n{}", r.picture(false), r.toasts());
    assert!(r.value("temp")[0].abs() > 2.0 && r.value("gain") == [1.0; 4], "by temperature and tint alone: {:?}", r.node());
    assert_eq!(r.steps(), n + 1, "one step");
    // what it set is said
    assert!(r.toasts().contains("Temperature"), "{}", r.toasts());
    // the same as the command at that place
    let got = serde_json::to_value(&r.node().unwrap().params).unwrap();
    while r.sh.s.app.engine.doc.undo() {}
    r.step(3);
    r.sh.s.app.call(&Ctx::none(), "grade", json!({"op": "pick_grey", "clip": format!("clip:{CLIP}"), "xy": [0.25, 0.25], "at": "0"})).unwrap();
    let cmd = serde_json::to_value(&r.node().unwrap().params).unwrap();
    for k in ["temp", "tint"] {
        let f = |v: &Value| v[k].as_f64().unwrap_or_else(|| panic!("{v}"));
        assert!((f(&got) - f(&cmd)).abs() < 0.3, "{got} {cmd}");
    }
}
#[test]
fn white_and_black_stand_where_they_should() {
    // which half: the other one stays away from it
    let mut r = Rig::new(PALE, DARK);
    let white = Transfer24.encode(0.9);
    r.pick("pick.white", false);
    let c = r.picture(false);
    assert!(c.iter().all(|v| (v - white).abs() < 0.01), "{c:?} {white}\n{}", r.toasts());
    assert!(r.value("gain") != [1.0; 4] && r.value("lift") == [0.0; 4]);
    while r.sh.s.app.engine.doc.undo() {}
    r.step(4);
    r.pick("pick.black", true);
    let c = r.picture(true);
    assert!(c.iter().all(|v| v.abs() < 0.01), "{c:?}\n{}", r.toasts());
    assert!(r.value("lift") != [0.0; 4] && r.value("gain") == [1.0; 4]);
    // with ⇧ it stays as light as it was
    while r.sh.s.app.engine.doc.undo() {}
    r.step(4);
    let luma = |c: [f32; 3]| 0.2126 * c[0].powf(2.4) + 0.7152 * c[1].powf(2.4) + 0.0722 * c[2].powf(2.4);
    let before = luma(r.picture(false));
    r.press("pick.white");
    r.run("mods shift");
    r.click(false);
    r.run("mods");
    r.settle();
    let c = r.picture(false);
    assert!(spread(c) < 0.01 && (luma(c) / before - 1.0).abs() < 0.03, "{c:?} {} {before}\n{}", luma(c), r.toasts());
}
struct Gamma24;
#[allow(non_upper_case_globals)]
const Transfer24: Gamma24 = Gamma24;
impl Gamma24 {
    fn encode(&self, l: f32) -> f32 {
        l.powf(1.0 / 2.4)
    }
}
#[test]
fn it_is_armed_until_the_click_or_esc() {
    let mut r = Rig::new(WARM, DARK);
    let n = r.steps();
    let on = |r: &Rig, id: &str| r.button(id).flags.has(Flags::CHECKED) || r.button(id).flags.has(Flags::SELECTED);
    r.press("pick.white");
    assert!(on(&r, "pick.white") && !on(&r, "pick.black"));
    // another one instead, and the same one again: off
    r.press("pick.black");
    assert!(on(&r, "pick.black") && !on(&r, "pick.white"));
    r.press("pick.black");
    assert!(!on(&r, "pick.black"));
    r.press("pick.grey");
    let (x, y) = r.at(false);
    r.run(&format!("mouse {x} {y}\nkey escape"));
    assert!(!on(&r, "pick.grey"));
    r.click(false);
    r.settle();
    assert_eq!(r.steps(), n, "nothing was picked");
    // one click, one pick: the next one is a click again
    r.pick("pick.grey", false);
    assert!(!on(&r, "pick.grey"));
    let n = r.steps();
    r.click(false);
    r.settle();
    assert_eq!(r.steps(), n);
}
#[test]
fn what_cannot_be_it_says_why() {
    let mut r = Rig::new(PALE, DARK);
    let n = r.steps();
    // too light to be black
    r.pick("pick.black", false);
    if r.steps() == n {
        assert!(r.toasts().contains("too light to be black"), "{}", r.toasts());
    } else {
        panic!("{:?} was black", r.picture(false));
    }
    // a clip that is not under the playhead has no place in the picture
    r.sh.s.place_playhead(Time::SECOND * 3, false);
    r.step(3);
    r.sh.s.click(Obj::Clip(CLIP), None);
    r.sh.s.place_playhead(Time::SECOND * 3, false);
    r.step(3);
    let e = r.h.ui.cmds.reason("pick.grey").map(str::to_string);
    if r.sh.s.target_node().is_some_and(|t| t.0 == CLIP) {
        assert!(e.as_deref().is_some_and(|e| e.contains("not in this clip")), "{e:?}");
    }
}
#[test]
fn a_node_that_is_off_is_switched_on() {
    let mut r = Rig::new(WARM, DARK);
    r.pick("pick.grey", false);
    let id = r.node().unwrap().id;
    r.sh.s.app.call(&Ctx::none(), "param_set", json!({"target": format!("node:{CLIP}/{id}"), "values": {"temp": 0, "tint": 0, "enabled": false}})).unwrap();
    r.step(4);
    assert!(!r.node().unwrap().enabled && spread(r.picture(false)) > 0.1);
    let n = r.steps();
    r.pick("pick.grey", false);
    assert!(r.node().unwrap().enabled && spread(r.picture(false)) < 0.008, "{:?}\n{}", r.picture(false), r.toasts());
    assert_eq!(r.steps(), n + 1);
}
