//! Sentences of the colour items that no test said , in the window: a parameter of a node set back by key and by its dot, the grade of
//! two clips back, the middle button, nodes chosen together, their thumbnails and colours, a node in front, printer lights, the share of a curve, the hue
//! under the pointer and of the picture, the input of a clip in the inspector.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_render::RenderOpts;
use pn_ui::prelude::{Event, Headless, MouseButton, Role};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

const CLIPS: [Id; 4] = [51, 52, 53, 54];
struct Rig {
    sh: Shell,
    h: Headless,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Rig {
    fn new() -> Rig {
        Rig::of(|_, _| ())
    }
    /// Four clips of one colour, two seconds each; `f`: what else they are.
    fn of(f: impl Fn(usize, &mut Clip)) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(pn_ui::prelude::Lang::En));
        let _home = pn_base::Home::new();
        let mut p = Project { next_id: 1000, ..Default::default() };
        (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
        let clips = CLIPS
            .iter()
            .enumerate()
            .map(|(i, id)| {
                let mut c = Clip { id: *id, name: format!("Shot {}", i + 1), kind: ClipKind::Generator, generator: "solid".into(), start: Time::SECOND * 2 * i as i64, dur: Time::SECOND * 2, ..Default::default() };
                let s = schemas::generator("solid").unwrap();
                c.gen_params.set(s, s.defs[0].id, [0.5, 0.35, 0.25, 1.0], None).unwrap();
                f(i, &mut c);
                Arc::new(c)
            })
            .collect();
        let v = Track { id: 5, clips, ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { name: "EP01".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), video: vec![Arc::new(v)], ..Default::default() });
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Color;
        let mut r = Rig { sh, h: Headless::new(1728.0, 1117.0, 2.0), _home };
        r.step(6);
        r.sh.s.click(Obj::Clip(CLIPS[0]), None);
        r.step(4);
        r
    }
    fn step(&mut self, n: usize) {
        for _ in 0..n {
            let sh = &mut self.sh;
            self.h.step(1.0 / 60.0, &mut |ui| sh.ui(ui));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let sh = &mut self.sh;
        if let Err(e) = self.h.run(script, &mut |ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", self.h.dump());
        }
        self.step(3);
    }
    fn draw(&mut self, n: usize) -> Vec<u8> {
        let mut px = vec![];
        for _ in 0..n {
            self.step(1);
            px = self.h.pixels().unwrap();
            std::thread::sleep(Duration::from_millis(3));
        }
        px
    }
    fn p(&self) -> ProjectRef {
        self.sh.s.app.engine.doc.snapshot()
    }
    fn clip(&self, i: usize) -> ClipRef {
        self.p().active().unwrap().clip(CLIPS[i]).unwrap().clone()
    }
    fn grade(&self, i: usize) -> Grade {
        self.clip(i).grade.as_ref().map(|g| (**g).clone()).unwrap_or_default()
    }
    fn val(&self, i: usize, id: &str) -> [f32; 4] {
        self.grade(i).nodes.first().cloned().unwrap_or_default().params.value(schemas::node(), id, Time::ZERO)
    }
    fn steps(&self) -> usize {
        self.sh.s.app.engine.doc.position().0
    }
    fn call(&mut self, tool: &str, a: Value) -> Value {
        let r = self.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        self.step(3);
        r
    }
    fn undo(&mut self) {
        self.run("key cmd+z");
    }
    #[track_caller]
    fn rect(&self, path: &str) -> Rect {
        self.h.tree().find(path).unwrap_or_else(|| panic!("no {path}\n{}", self.h.dump())).rect
    }
    /// Pixel of the window, 0..1 sRGB.
    fn at(&self, px: &[u8], x: f32, y: f32) -> [f32; 3] {
        let w = self.h.pixel_size().0 as usize;
        let i = ((y * 2.0) as usize * w + (x * 2.0) as usize) * 4;
        [px[i], px[i + 1], px[i + 2]].map(|v| v as f32 / 255.0)
    }
    fn middle(&mut self, path: &str) {
        let c = self.rect(path);
        let pos = pn_base::vec2(c.cx(), c.cy());
        self.h.event(Event::MouseMove { pos, delta: pn_base::vec2(0.0, 0.0) });
        self.step(1);
        self.h.event(Event::MouseDown { pos, button: MouseButton::Middle, clicks: 1 });
        self.step(1);
        self.h.event(Event::MouseUp { pos, button: MouseButton::Middle });
        self.step(4);
    }
}
fn near(a: f32, b: f32, tol: f32, what: &str) {
    assert!((a - b).abs() <= tol, "{what}: {a} instead of {b}");
}
// ------------------------------------------------------------------ color-reset
/// "Reset parameter" of a node: `R` with the parameter as subject, and the dot beside its name; each one step, the others stay.
#[test]
fn a_parameter_of_a_node_is_set_back_by_key_and_by_its_dot() {
    let mut r = Rig::new();
    r.call("param_set", json!({"target": format!("node:{}/1", CLIPS[0]), "values": {"exposure": 0.8, "contrast": 40, "gain": [1.2, 1.0, 0.9, 1.1]}}));
    let path = |r: &Rig, id: &str| r.h.tree().nodes.iter().find(|n| n.reset && n.role == Role::Group && n.addr.ends_with(&format!(".{id}")) && n.path.contains("inspector")).unwrap_or_else(|| panic!("no {id}\n{}", r.h.dump())).path.clone();
    for (id, by_key) in [("exposure", true), ("contrast", false), ("gain", false)] {
        let before = (r.val(0, "exposure"), r.val(0, "contrast"), r.val(0, "gain"));
        let n = r.steps();
        let (p, c) = (path(&r, id), schemas::node().def(id).unwrap().def);
        assert_ne!(r.val(0, id), c);
        if by_key {
            // (the name makes the parameter the subject)
            let b = r.rect(&p);
            r.run(&format!("mouse {} {}\ndown {} {}\nup {} {}\nkey r", b.x + 30.0, b.cy(), b.x + 30.0, b.cy(), b.x + 30.0, b.cy()));
        } else {
            r.run(&format!("click {p}/modified"));
        }
        assert_eq!(r.val(0, id), c, "{id} is its default");
        assert_eq!(r.steps(), n + 1, "{id}: one step");
        for (k, v) in [("exposure", before.0), ("contrast", before.1), ("gain", before.2)] {
            assert!(k == id || r.val(0, k) == v, "{k} stays while {id} is set back");
        }
        assert!(r.h.tree().find(&format!("{p}/modified")).is_none(), "{id}: nothing is left to be set back");
        r.undo();
        assert_ne!(r.val(0, id), c, "{id} taken back");
    }
}
// ------------------------------------------------------------------ color-copy
/// "Apply from previous clips": from one back and from two back, by key.
#[test]
fn the_grade_of_two_clips_back() {
    let mut r = Rig::new();
    for (i, e) in [0.3f32, -0.6, 0.9].into_iter().enumerate() {
        r.call("param_set", json!({"target": format!("node:{}/1", CLIPS[i]), "values": {"exposure": e}}));
    }
    r.sh.s.click(Obj::Clip(CLIPS[3]), None);
    r.step(3);
    let n = r.steps();
    r.run("key shift+;");
    near(r.val(3, "exposure")[0], -0.6, 1e-5, "two back");
    assert_eq!(r.steps(), n + 1);
    r.run("key ;");
    near(r.val(3, "exposure")[0], 0.9, 1e-5, "one back");
    r.sh.s.click(Obj::Clip(CLIPS[1]), None);
    r.step(3);
    assert!(r.h.ui.cmds.reason("grade.fromPrev2").is_some() && r.h.ui.cmds.reason("grade.fromPrev").is_none());
}
/// "Middle-click": the middle button on a shot takes its grade for the clips that are graded now.
#[test]
fn the_middle_button_takes_a_grade() {
    let mut r = Rig::new();
    r.call("param_set", json!({"target": format!("node:{}/1", CLIPS[2]), "values": {"exposure": 0.7, "saturation": 30}}));
    r.sh.s.click(Obj::Clip(CLIPS[0]), None);
    r.step(3);
    let n = r.steps();
    r.middle("shots/cells/rows/2/shot.2");
    near(r.val(0, "exposure")[0], 0.7, 1e-5, "the current clip has it");
    near(r.val(0, "saturation")[0], 1.3, 1e-5, "all of it");
    assert_eq!((r.steps(), r.val(1, "exposure")[0]), (n + 1, 0.0), "one step, and nobody else");
    assert_eq!(r.sh.s.target_clip().map(|c| c.id), Some(CLIPS[0]), "the shot that was pressed is not gone to");
    r.undo();
    assert_eq!(r.val(0, "exposure")[0], 0.0);
    // several that are held: all of them
    r.run("click shots/cells/rows/0/shot.0\nmods cmd\nclick shots/cells/rows/1/shot.1\nmods");
    r.middle("shots/cells/rows/2/shot.2");
    near(r.val(0, "exposure")[0], 0.7, 1e-5, "held 1");
    near(r.val(1, "exposure")[0], 0.7, 1e-5, "held 2");
    // of itself there is nothing to be taken
    r.sh.s.click(Obj::Clip(CLIPS[2]), None);
    r.step(3);
    let n = r.steps();
    r.middle("shots/cells/rows/2/shot.2");
    assert_eq!(r.steps(), n);
}
// ------------------------------------------------------------------ color-nodes, color-node-ops
/// Two nodes in a row: one makes everything redder, the second one blue. The ids.
fn two(r: &mut Rig) -> (Id, Id) {
    r.call("param_set", json!({"target": format!("node:{}/1", CLIPS[0]), "values": {"offset": [0.25, -0.1, -0.1, 0.0]}}));
    let a = r.grade(0).nodes[0].id;
    let o = r.call("grade_node", json!({"op": "add", "clip": format!("clip:{}", CLIPS[0]), "after": a}));
    let b = o["node"].as_u64().unwrap();
    r.call("param_set", json!({"target": format!("node:{}/{b}", CLIPS[0]), "values": {"offset": [-0.6, 0.0, 0.5, 0.0]}}));
    r.step(6);
    (a, b)
}
/// "Thumbnail": the card of a node shows what comes out of that node.
#[test]
fn a_card_shows_what_its_node_makes() {
    let mut r = Rig::new();
    let (a, b) = two(&mut r);
    // what comes out of each, rendered by itself
    let out = |r: &Rig, n: Id| -> [f32; 3] {
        let mut p = Project::clone(&r.p());
        let sid = p.active_sequence;
        let c = p.clip_mut(sid, CLIPS[0]).unwrap();
        c.grade = Some(Arc::new(Grade { output: n, ..r.grade(0) }));
        let p = Arc::new(p);
        let q = p.active().unwrap().clone();
        let plan = pn_render::Plan::build(&p, &q, Time::ZERO, &RenderOpts::new(32, 18));
        let c = pn_render::render_image(&pn_gpu::gpu().background, &plan, &|_: &pn_render::Need| None).unwrap().0.px[100];
        // as a window shows it: sRGB
        [c[0], c[1], c[2]].map(|v| pn_color::Transfer::Srgb.encode(pn_color::Transfer::Gamma24.decode(v as f64)) as f32)
    };
    let want = [out(&r, a), out(&r, b)];
    let apart = |x: [f32; 3], y: [f32; 3]| (0..3).map(|k| (x[k] - y[k]).abs()).fold(0.0, f32::max);
    assert!(apart(want[0], want[1]) > 0.3, "{want:?}");
    let t0 = Instant::now();
    // pixels of a card that have a colour
    let count = |r: &Rig, px: &[u8], card: &str, c: [f32; 3]| {
        let b = r.rect(card);
        (0..(b.h as usize)).flat_map(|y| (0..b.w as usize).map(move |x| (x, y))).filter(|(x, y)| apart(r.at(px, b.x + *x as f32 + 0.5, b.y + *y as f32 + 0.5), c) < 0.05).count()
    };
    let mut px = r.draw(4);
    let cards = ["nodes/graph/node.1", "nodes/graph/node.2"];
    while (0..2).any(|k| count(&r, &px, cards[k], want[k]) < 300) {
        assert!(t0.elapsed() < Duration::from_secs(40), "{:?} of {want:?}", (0..2).map(|k| count(&r, &px, cards[k], want[k])).collect::<Vec<_>>());
        px = r.draw(3);
    }
    for k in 0..2 {
        assert!(count(&r, &px, cards[k], want[1 - k]) < 20, "card {k} has nothing of the other one's picture");
    }
    // it follows its node: the last one, and the first one (whose picture is made while it is not the one that is shown)
    for (k, n, offset) in [(1, b, json!([-0.2, 0.4, -0.2, 0.0])), (0, a, json!([-0.1, 0.3, 0.3, 0.0]))] {
        r.call("param_set", json!({"target": format!("node:{}/{n}", CLIPS[0]), "values": {"offset": offset}}));
        let want = out(&r, n);
        let t0 = Instant::now();
        let mut px = r.draw(3);
        while count(&r, &px, cards[k], want) < 300 {
            assert!(t0.elapsed() < Duration::from_secs(20), "card {k} does not show what its node makes now");
            px = r.draw(3);
        }
    }
}
/// "Select multiple nodes": with ⌘, by a rubber band, all of them; what is done then is done to all of them, as one step.
#[test]
fn several_nodes_are_chosen_together() {
    let mut r = Rig::new();
    let (a, b) = two(&mut r);
    let o = r.call("grade_node", json!({"op": "add", "clip": format!("clip:{}", CLIPS[0]), "after": b}));
    let c = o["node"].as_u64().unwrap();
    r.step(4);
    let chosen = |r: &Rig| {
        let mut v: Vec<Id> = r.sh.s.sub.iter().filter_map(|o| if let Obj::Node(_, n) = o { Some(*n) } else { None }).collect();
        v.sort();
        v
    };
    r.run("click nodes/graph/node.1");
    assert_eq!(chosen(&r), [a]);
    r.run("mods cmd\nclick nodes/graph/node.3\nmods");
    assert_eq!(chosen(&r), [a, c]);
    let n = r.steps();
    r.run("key d");
    let on = |r: &Rig| [a, b, c].map(|i| r.grade(0).node(i).unwrap().enabled);
    assert_eq!((on(&r), r.steps()), ([false, true, false], n + 1), "both are off, as one step");
    r.undo();
    assert_eq!(on(&r), [true; 3]);
    // a press on one of them without ⌘ is that one again
    r.run("click nodes/graph/node.2");
    assert_eq!(chosen(&r), [b]);
    // a band round the first two
    let (x, y) = (r.rect("nodes/graph/node.1"), r.rect("nodes/graph/node.2"));
    let (x0, y0) = (x.x - 6.0, x.y.min(y.y) - 6.0);
    let (x1, y1) = (y.r() - 4.0, x.b().max(y.b()) + 4.0);
    r.run(&format!("down {x0} {y0}\nmouse {} {}\nmouse {x1} {y1}\nup {x1} {y1}", (x0 + x1) * 0.5, (y0 + y1) * 0.5));
    assert_eq!(chosen(&r), [a, b], "the band");
    r.run("key backspace");
    assert_eq!(r.grade(0).nodes.iter().map(|n| n.id).collect::<Vec<_>>(), [c], "both are gone, the third stays");
}
/// "Color": chosen in the menu of a node, seen on its card, for all that are chosen; the same again takes it off. "Add before": by key.
#[test]
fn nodes_have_colours_and_go_in_front() {
    let mut r = Rig::new();
    let (a, b) = two(&mut r);
    let teal = pn_ui::prelude::LABELS.iter().find(|l| l.id == "teal").unwrap().chip(pn_ui::theme::Theme::get(Default::default()));
    let edge = |r: &mut Rig| {
        let px = r.draw(2);
        let c = r.rect("nodes/graph/node.2");
        // (the outline of a chosen card lies over a part of it)
        // (its ports are in the middle and near the bottom)
        (0..12).map(|k| r.at(&px, c.x + 0.25 + k as f32 * 0.5, c.y + c.h * 0.72)).collect::<Vec<_>>()
    };
    let is = |p: &[[f32; 3]]| p.iter().any(|p| (p[0] - teal.r).abs() < 0.08 && (p[1] - teal.g).abs() < 0.08 && (p[2] - teal.b).abs() < 0.08);
    let p = edge(&mut r);
    assert!(!is(&p), "{p:?}");
    let n = r.steps();
    r.run("click nodes/graph/node.2\nrclick nodes/graph/node.2");
    let sub = r.h.tree().nodes.iter().find(|x| x.path.contains("popup") && x.label == "Label colour").unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
    r.run(&format!("hover {sub}\nwait 0.5"));
    let chip = r.h.tree().nodes.iter().find(|x| x.path.contains("popup") && x.path.ends_with("label.teal")).unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
    r.run(&format!("click {chip}"));
    assert_eq!((r.grade(0).node(b).unwrap().color, r.grade(0).node(a).unwrap().color, r.steps()), (LabelColor::Teal, LabelColor::None, n + 1));
    r.run("mouse 820 320");
    let p = edge(&mut r);
    assert!(is(&p), "{p:?} instead of {teal:?}");
    // in front of the second one: between the two
    r.run("click nodes/graph/node.2\nkey alt+shift+n");
    let g = r.grade(0);
    let new = g.nodes.iter().map(|n| n.id).find(|i| *i != a && *i != b).unwrap();
    assert_eq!((g.node(b).unwrap().inputs.clone(), g.node(new).unwrap().inputs.clone(), g.output), (vec![new], vec![a], b));
    assert_eq!(r.sh.s.target_node(), Some((CLIPS[0], new)), "and it is the subject");
}
// ------------------------------------------------------------------ color-primaries
/// Printer lights by their commands: the same steps as by param_set, with what stands now said.
#[test]
fn printer_lights_step_by_command() {
    let mut r = Rig::new();
    let one = pn_commands::printer::step(pn_color::space("rec709-g24")) as f32;
    assert!((0.004..0.03).contains(&one), "{one}");
    let n = r.steps();
    r.run("command printer.redUp");
    let v = r.val(0, "offset");
    assert!((v[0] - one).abs() < 1e-5 && v[1..] == [0.0; 3], "{v:?} {one}");
    assert_eq!(r.steps(), n + 1);
    r.run("command printer.redUp\ncommand printer.blueDown\ncommand printer.allUp");
    let v = r.val(0, "offset");
    for (got, want) in v.iter().zip([2.0, 0.0, -1.0, 1.0]) {
        near(*got, want * one, 1e-5, "points");
    }
    // as the command of agents does it
    let mut q = Rig::new();
    q.call("param_set", json!({"target": format!("node:{}/1", CLIPS[0]), "values": {"offset": {"points": [2, 0, -1, 1]}}}));
    assert!(q.val(0, "offset").iter().zip(v).all(|(a, b)| (a - b).abs() < 1e-6), "{:?} {v:?}", q.val(0, "offset"));
    for id in ["red", "green", "blue", "all"] {
        for way in ["Up", "Down"] {
            assert!(r.h.ui.cmds.reason(&format!("printer.{id}{way}")).is_none(), "{id}{way}");
        }
    }
}
// ------------------------------------------------------------------ color-curves
/// "Per-channel intensity": the row belongs to the channel that is edited, and with Together to red, green and blue.
#[test]
fn the_share_of_a_curve_is_of_its_channel() {
    let mut r = Rig::new();
    r.call("grade", json!({"op": "set_curve", "clip": format!("clip:{}", CLIPS[0]), "curve": "rgb", "points": [[0, 0.1], [0.5, 0.7], [1, 1]]}));
    let field = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.contains("secondary/curves") && n.path.contains("curve_mix") && n.path.ends_with("/value")).unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
    let channel = |r: &mut Rig, key: &str| {
        let p = r.h.tree().nodes.iter().find(|n| n.path.contains("channels/") && (n.path.ends_with(&format!("/{key}")) || n.path.ends_with(&format!("##{key}")))).unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
        r.run(&format!("click {p}"));
    };
    channel(&mut r, "g");
    let n = r.steps();
    let f = field(&r);
    r.run(&format!("dblclick {f}\nkey cmd+a\ntype 40\nkey enter"));
    assert_eq!((r.val(0, "curve_mix"), r.steps()), ([100.0, 100.0, 40.0, 100.0], n + 1));
    // the picture has 40 % of the green curve and all of the others
    let q = r.p().active().unwrap().clone();
    let px = r.sh.s.app.engine.render_frame(&q, Time::ZERO, &RenderOpts::new(32, 18)).unwrap().px[40];
    r.call("param_set", json!({"target": format!("node:{}/1", CLIPS[0]), "values": {"curve_mix": [100, 100, 100, 100]}}));
    let all = r.sh.s.app.engine.render_frame(&r.p().active().unwrap().clone(), Time::ZERO, &RenderOpts::new(32, 18)).unwrap().px[40];
    r.call("param_set", json!({"target": format!("node:{}/1", CLIPS[0]), "values": {"curve_mix": [100, 100, 0, 100]}}));
    let none = r.sh.s.app.engine.render_frame(&r.p().active().unwrap().clone(), Time::ZERO, &RenderOpts::new(32, 18)).unwrap().px[40];
    near(px[1], none[1] + (all[1] - none[1]) * 0.4, 2e-3, "green");
    assert!((px[0] - all[0]).abs() < 1e-4 && (px[2] - all[2]).abs() < 1e-4 && (all[1] - none[1]).abs() > 0.03);
    // together: the three of them
    let t = r.h.tree().nodes.iter().find(|n| n.label == "Together").unwrap().path.clone();
    r.run(&format!("click {t}"));
    channel(&mut r, "r");
    let f = field(&r);
    r.run(&format!("dblclick {f}\nkey cmd+a\ntype 70\nkey enter"));
    assert_eq!(r.val(0, "curve_mix"), [100.0, 70.0, 70.0, 70.0]);
}
// ------------------------------------------------------------------ scope-vectorscope
/// "Hue readout": of the place under the pointer, and without one of the mean of the picture.
#[test]
fn the_vectorscope_says_the_hue() {
    let mut r = Rig::new();
    r.h.ui.persist.set("scopes", r#"{"cells":["vectorscope","vectorscope","vectorscope","vectorscope"],"count":1}"#);
    r.step(4);
    let plot = r.h.tree().nodes.iter().find(|n| n.path.contains("scopes/0/plot")).unwrap_or_else(|| panic!("{}", r.h.dump())).rect;
    let m = pn_render::scopes::margins(pn_render::scopes::Scope::Vectorscope);
    let area = rect(plot.x + m[0], plot.y + m[1], plot.w - m[0] - m[2], plot.h - m[1] - m[3]);
    let size = area.w.min(area.h);
    let hue = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.contains("scopes/0") && n.path.ends_with("hue")).map(|n| n.value.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    let numbers = |t: &str| -> Vec<f32> {
        let clean: String = t.chars().map(|c| if c.is_ascii_digit() || c == '.' { c } else { ' ' }).collect();
        clean.split_whitespace().filter_map(|x| x.parse().ok()).collect()
    };
    // a place of it: that far from the middle in that direction
    for (deg, at) in [(123.0f32, 0.4f32), (10.0, 0.25), (250.0, 0.45)] {
        // (the edge of the square is 0.55; per cent of 0.5)
        let (x, y) = (area.cx() + size * 0.5 * at / 0.55 * deg.to_radians().cos(), area.cy() - size * 0.5 * at / 0.55 * deg.to_radians().sin());
        r.run(&format!("mouse {x} {y}"));
        // (there is nothing to read before the first picture has come, however busy the machine is)
        let t0 = Instant::now();
        while !r.h.tree().nodes.iter().any(|n| n.path.contains("scopes/0") && n.path.ends_with("hue")) && t0.elapsed() < Duration::from_secs(20) {
            r.draw(2);
        }
        r.draw(2);
        let v = numbers(&hue(&r));
        assert!(v.len() == 2 && (v[0] - deg).abs() < 1.0 && (v[1] - at * 200.0).abs() < 1.5, "{deg} {at}: {} ", hue(&r));
    }
    // the mean of the picture, which is of one colour
    r.h.event(Event::MouseLeave);
    let t0 = Instant::now();
    let c = [0.5f64, 0.35, 0.25].map(|v| pn_color::Transfer::Gamma24.encode(pn_color::Transfer::Srgb.decode(v)));
    let y = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let (cb, cr) = ((c[2] - y) / 1.8556, (c[0] - y) / 1.5748);
    let want = (cr.atan2(cb).to_degrees().rem_euclid(360.0) as f32, (cb.hypot(cr) * 200.0) as f32);
    loop {
        r.draw(2);
        let found = r.h.tree().nodes.iter().find(|n| n.path.contains("scopes/0") && n.path.ends_with("hue")).map(|n| numbers(&n.value));
        if found.as_ref().is_some_and(|v| v.len() == 2 && (v[0] - want.0).abs() < 1.5 && (v[1] - want.1).abs() < 1.0) {
            break;
        }
        assert!(t0.elapsed() < Duration::from_secs(20), "{found:?} instead of {want:?}");
    }
}
// ------------------------------------------------------------------ cm-override
/// The input of a clip in the inspector: space and range, of all clips that are chosen, and of nobody else.
#[test]
fn the_input_of_a_clip_is_chosen_in_the_inspector() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/input");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("inspector.png");
    pn_media::save_image(&file, &pn_media::Image { w: 64, h: 36, px: vec![[0.5, 0.4, 0.3, 1.0]; 64 * 36], color_space: "rec709".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap();
    let mut r = Rig::new();
    r.call("media_import", json!({"paths": [file]}));
    let media = *r.p().media.keys().next().unwrap();
    for _ in 0..2 {
        r.call("place", json!({"source": {"media": format!("media:{media}"), "in": "0", "out": "2"}, "mode": "append"}));
    }
    let ids: Vec<Id> = r.p().active().unwrap().video[0].clips.iter().filter(|c| c.media == media).map(|c| c.id).collect();
    r.sh.s.page = Page::Edit;
    r.sh.s.click(Obj::Clip(ids[0]), None);
    r.step(6);
    let row = |r: &Rig, id: &str| r.h.tree().nodes.iter().find(|n| n.addr == format!("clip:{}.{id}", ids[0]) && n.reset).map(|n| n.path.clone());
    if row(&r, "range").is_none() {
        let head = r.h.tree().nodes.iter().find(|n| n.label == "Input" && n.path.contains("inspector") && n.path.ends_with("/open")).unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
        for _ in 0..30 {
            if !r.h.tree().find(&head).is_some_and(|n| n.visible.is_empty()) {
                break;
            }
            r.run("scroll edit/inspector/body/scroll 0 -120");
        }
        r.run(&format!("click {head}"));
        for _ in 0..30 {
            if row(&r, "range").is_some_and(|p| r.h.tree().find(&p).is_some_and(|n| !n.visible.is_empty())) {
                break;
            }
            r.run("scroll edit/inspector/body/scroll 0 -120");
        }
    }
    for id in ["color_space", "range"] {
        assert!(row(&r, id).is_some(), "{id}\n{}", r.h.dump());
    }
    // what the rows do is the command's
    let n = r.steps();
    let g = |r: &Rig, i: usize| r.p().active().unwrap().clip(ids[i]).unwrap().input.clone();
    let p = row(&r, "range").unwrap();
    let d = r.h.tree().nodes.iter().find(|x| x.path.starts_with(&p) && x.path != p && x.path.ends_with("value")).map(|n| n.path.clone()).unwrap_or(p);
    r.run(&format!("click {d}"));
    let full = r.h.tree().nodes.iter().find(|x| x.path.contains("popup") && x.label.eq_ignore_ascii_case("full")).unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
    r.run(&format!("click {full}"));
    assert_eq!((g(&r, 0).full, g(&r, 1).full, r.steps()), (Some(true), None, n + 1));
    // pasted onto another clip: not by itself, but as "Input", in the one step of the paste; and back
    r.run("command object.copy");
    r.sh.s.click(Obj::Clip(ids[1]), None);
    r.step(6);
    let n = r.steps();
    r.run("command object.pasteOnto");
    assert_eq!(g(&r, 1).full, None);
    let the = |r: &Rig, label: &str| r.h.tree().nodes.iter().find(|x| x.path.contains("popup/") && x.label == label).unwrap_or_else(|| panic!("no {label}\n{}", r.h.dump())).path.clone();
    let p = the(&r, "Input");
    r.run(&format!("click {p}"));
    assert_eq!((g(&r, 1), r.steps()), (g(&r, 0), n + 1), "pasted, in one step");
    r.run(&format!("click {p}"));
    assert_eq!(g(&r, 1).full, None, "left out again");
    r.run(&format!("click {p}\nkey enter"));
    assert_eq!(g(&r, 1).full, Some(true));
    r.run("command clip.removeAttributes");
    let p = the(&r, "Input");
    r.run(&format!("click {p}"));
    assert_eq!((g(&r, 1).full, g(&r, 0).full), (None, Some(true)), "taken off");
}
