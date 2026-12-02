//! Outlines of clips by hand (clip-mask): drawn with the pen on the picture, set by the rows of the Inspector, and, where tracking has made several of them
//! smaller and turned them, each pulled without moving the others. And the percent of one stretch of a ramp, typed (clip-speed-ramp).
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::inspector::{Inspector, Width};
use pn_views::session::Page;
use pn_views::viewer::Viewer;
use pn_views::{Obj, Session};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
const SIDE: f32 = 360.0;
struct Rig {
    s: Session,
    v: Viewer,
    i: Inspector,
    h: Headless,
    _home: pn_base::Home,
}
fn frame(s: &mut Session, v: &mut Viewer, i: &mut Inspector, ui: &mut Ui) {
    if ui.cmds.get("play.toggle").is_none() {
        ui.cmds.register(pn_views::registry::CMDS);
    }
    s.begin_frame();
    s.sync_subject(ui);
    pn_views::verbs::update(s, ui);
    let mut r = ui.screen();
    let side = r.cut_r(SIDE);
    v.ui(ui, s, r);
    i.ui(ui, s, side, Width::Narrow);
    for c in ui.drain::<pn_ui::prelude::Subject>() {
        s.choose(&c.0);
    }
    pn_views::inspector::requests(ui, s);
    pn_views::verbs::dispatch(s, ui);
    s.end_frame();
}
fn solid(p: &mut Project, start: i64, frames: i64) -> Clip {
    let mut k = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), name: "plane".into(), start: R.from_frame(start), dur: R.from_frame(frames), ..Default::default() };
    k.gen_params.set(schemas::generator("solid").unwrap(), "color", [0.5, 0.5, 0.5, 1.0], None).unwrap();
    k
}
fn project() -> (Project, Id) {
    let mut p = Project::default();
    let c = solid(&mut p, 0, 100);
    let id = c.id;
    let t = Track { id: p.new_id(), target: true, clips: vec![Arc::new(c)], ..Default::default() };
    let q = p.add_sequence(Sequence { name: "EP01".into(), rate: R, width: 1920, height: 1080, video: vec![Arc::new(t)], ..Default::default() });
    p.active_sequence = q;
    (p, id)
}
impl Rig {
    fn new(p: Project) -> Rig {
        pn_views::strings::register();
        pn_ui::i18n::set_thread_lang(Some(pn_ui::i18n::Lang::En));
        let _home = pn_base::Home::new();
        let mut s = Session::new(App::new(Engine::with(Document::new(p))));
        s.page = Page::Edit;
        s.toggles.snap = false;
        Rig { s, v: Viewer::default(), i: Inspector::default(), h: Headless::new(1400.0, 1200.0, 1.0), _home }
    }
    fn step(&mut self) {
        let Rig { s, v, i, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui| frame(s, v, i, ui));
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { s, v, i, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui| frame(s, v, i, ui)) {
            panic!("{script}: {e:#}\n{}", h.dump());
        }
        self.step();
    }
    #[track_caller]
    fn ready(&mut self) {
        let t0 = Instant::now();
        loop {
            self.step();
            std::thread::sleep(Duration::from_millis(3));
            let pb = self.s.app.engine.playback.clone();
            let at = pb.sequence().map(|q| q.rate.to_frame(pb.position()));
            let v = pb.view();
            let rev = self.s.f.rev;
            if self.h.ui.frame_no() > 12 && pb.current().is_some_and(|c| Some(c.frame) == at && (c.tex.width(), c.tex.height()) == (v.w, v.h) && c.rev == rev) {
                break;
            }
            assert!(t0.elapsed() < Duration::from_secs(60), "the picture never came");
        }
        for _ in 0..3 {
            self.step();
        }
    }
    #[track_caller]
    fn call(&self, tool: &str, a: Value) -> Value {
        self.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn clip(&self, id: Id) -> ClipRef {
        self.s.app.engine.doc.snapshot().active().unwrap().clip(id).unwrap().clone()
    }
    fn steps(&self) -> usize {
        self.s.app.engine.doc.position().0
    }
    fn undo(&mut self) {
        assert!(self.s.app.engine.doc.undo());
        self.ready();
    }
    #[track_caller]
    fn rect(&self, path: &str) -> Rect {
        self.h.tree().find(path).unwrap_or_else(|| panic!("no {path} in\n{}", self.h.dump())).rect
    }
    fn has(&self, path: &str) -> bool {
        self.h.tree().find(path).is_some()
    }
    fn subject(&mut self, id: Id, fx: Id) {
        self.s.click(Obj::Clip(id), None);
        self.s.set_sub(Obj::Fx(id, fx));
        self.ready();
    }
    /// The numbers of the row of a parameter, by its address.
    #[track_caller]
    fn numbers(&self, addr: &str) -> Vec<String> {
        let v: Vec<String> = self.h.tree().nodes.iter().filter(|n| n.addr.starts_with(addr) && n.role == pn_ui::prelude::Role::Number).map(|n| n.path.clone()).collect();
        assert!(!v.is_empty(), "no number of {addr} in\n{}", self.h.dump());
        v
    }
    fn pull(&mut self, a: Vec2, d: Vec2) {
        self.run(&format!("mouse {} {}\ndown {} {}", a.x, a.y, a.x, a.y));
        for i in 1..=8 {
            let p = a + d * (i as f32 / 8.0);
            self.run(&format!("mouse {} {}", p.x, p.y));
        }
        let p = a + d;
        self.run(&format!("up {} {}", p.x, p.y));
        self.ready();
    }
    fn click(&mut self, p: Vec2) {
        self.run(&format!("mouse {} {}\ndown {} {}\nup {} {}", p.x, p.y, p.x, p.y, p.x, p.y));
    }
}
/// Where a place of the picture of a clip is on the screen.
fn screen(pic: Rect, zoom: f32, position: [f32; 2], rotation: f32, q: [f32; 2]) -> Vec2 {
    let (x, y) = ((q[0] - 0.5) * 1920.0 * zoom, (q[1] - 0.5) * 1080.0 * zoom);
    let (s, c) = rotation.to_radians().sin_cos();
    let (x, y) = (x * c - y * s + position[0] + 960.0, x * s + y * c + position[1] + 540.0);
    vec2(pic.x + x / 1920.0 * pic.w, pic.y + y / 1080.0 * pic.h)
}
/// The pen: presses make corners, a drag a curve, the first point closes; the points are those of the picture, wherever it lies; one step, as the command.
#[test]
fn an_outline_is_drawn_on_the_picture() {
    for (zoom, position, rotation) in [(1.0f32, [0.0f32, 0.0], 0.0f32), (0.6, [200.0, -90.0], 25.0)] {
        let (p, id) = project();
        let mut r = Rig::new(p);
        r.ready();
        r.call("param_set", json!({"target": format!("clip:{id}"), "values": {"zoom": [zoom, zoom], "position": position, "rotation": rotation}}));
        r.s.click(Obj::Clip(id), None);
        r.ready();
        let pic = r.rect("viewer/program");
        let at = |q: [f32; 2]| screen(pic, zoom, position, rotation, q);
        let steps = r.steps();
        r.run("command mask.pen");
        assert!(r.has("pen") && r.s.viewer.pen.is_some(), "{}", r.h.dump());
        assert!(r.h.tree().nodes.iter().any(|n| n.label == "Drawing an outline"), "the header says so: {}", r.h.dump());
        let corners = [[0.3f32, 0.3], [0.7, 0.32], [0.65, 0.7], [0.35, 0.66]];
        for q in [corners[0], corners[1]] {
            r.click(at(q));
        }
        // the third one is a curve
        let (a, h) = (at(corners[2]), at([0.6, 0.78]));
        r.run(&format!("mouse {} {}\ndown {} {}\nmouse {} {}\nmouse {} {}\nup {} {}", a.x, a.y, a.x, a.y, (a.x + h.x) / 2.0, (a.y + h.y) / 2.0, h.x, h.y, h.x, h.y));
        // one too many is taken back
        r.click(at([0.1, 0.9]));
        assert_eq!(r.s.viewer.pen.as_ref().unwrap().pts.len(), 4);
        r.run("key backspace");
        assert_eq!(r.s.viewer.pen.as_ref().unwrap().pts.len(), 3, "a point, not the clip");
        assert_eq!(r.s.app.engine.doc.snapshot().active().unwrap().video[0].clips.len(), 1);
        r.click(at(corners[3]));
        assert_eq!(r.steps(), steps, "nothing is done before it is closed");
        r.click(at(corners[0]) + vec2(3.0, -2.0));
        assert!(r.s.viewer.pen.is_none());
        assert_eq!(r.steps(), steps + 1, "one step");
        let e = r.clip(id).fx[0].clone();
        assert_eq!((e.kind.as_str(), e.masks.len()), ("mask", 1));
        assert!(matches!(r.s.sub.lead, Some(Obj::Fx(c, f)) if c == id && f == e.id), "its handles are there: {:?}", r.s.sub.lead);
        let pts = e.masks[0].at(Time::ZERO);
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 2e-3 && (a[1] - b[1]).abs() < 3e-3;
        assert!(pts.len() == 4 && pts.iter().zip(corners).all(|(p, q)| near(p.p, q)), "{pts:?}");
        assert!(near(pts[2].h_out, [0.6, 0.78]) && near(pts[2].h_in, [0.7, 0.62]), "{:?}", pts[2]);
        assert!(pts.iter().enumerate().all(|(i, p)| i == 2 || p.h_in == p.p && p.h_out == p.p), "corners: {pts:?}");
        r.undo();
        assert!(r.clip(id).fx.is_empty());
        // as the command does
        let points: Vec<Value> = pts.iter().map(|p| json!({"p": p.p, "in": p.h_in, "out": p.h_out})).collect();
        r.call("mask", json!({"op": "add", "target": format!("clip:{id}"), "shape": "path", "points": points}));
        assert_eq!(r.clip(id).fx[0].masks[0].at(Time::ZERO), pts);
    }
}
/// The ways out: Esc, playing and the command again leave no trace; Return and a double click close; two points are no outline; a second one is drawn into
/// the same effect.
#[test]
fn the_pen_is_left_and_closed() {
    let (p, id) = project();
    let mut r = Rig::new(p);
    r.ready();
    r.s.click(Obj::Clip(id), None);
    r.ready();
    let pic = r.rect("viewer/program");
    let at = |q: [f32; 2]| screen(pic, 1.0, [0.0; 2], 0.0, q);
    let held = r.s.app.engine.doc.snapshot();
    for way in ["key esc", "command mask.pen", "command play.toggle"] {
        r.run("command mask.pen");
        for q in [[0.3, 0.3], [0.6, 0.3], [0.5, 0.6]] {
            r.click(at(q));
        }
        r.run(way);
        r.step();
        assert!(r.s.viewer.pen.is_none(), "{way}");
        assert!(Arc::ptr_eq(&r.s.app.engine.doc.snapshot(), &held) || r.s.app.engine.doc.snapshot() == held, "{way}: something was done");
        r.s.app.engine.playback.pause();
        r.s.app.engine.playback.seek(Time::ZERO, false);
        r.ready();
    }
    r.run("command mask.pen");
    r.click(at([0.3, 0.3]));
    r.click(at([0.6, 0.3]));
    r.run("key enter");
    assert!(r.s.viewer.pen.is_some() && format!("{:?}", r.h.ui.said()).contains("three points"), "{:?}", r.h.ui.said());
    r.click(at([0.5, 0.6]));
    r.run("key enter");
    r.ready();
    assert!(r.s.viewer.pen.is_none() && r.clip(id).fx[0].masks.len() == 1);
    // the effect is the subject now: the next one is one of it, by a double click
    r.run("command mask.pen");
    for q in [[0.1, 0.7], [0.2, 0.7], [0.2, 0.9]] {
        r.click(at(q));
        for _ in 0..40 {
            r.step();
        }
    }
    let e = at([0.1, 0.9]);
    use pn_ui::prelude::{Event, MouseButton};
    r.run(&format!("mouse {} {}", e.x, e.y));
    for clicks in [1, 2] {
        r.h.event(Event::MouseDown { pos: e, button: MouseButton::Left, clicks });
        r.step();
        r.h.event(Event::MouseUp { pos: e, button: MouseButton::Left });
        r.step();
    }
    r.ready();
    let masks = r.clip(id).fx[0].masks.clone();
    assert_eq!((r.clip(id).fx.len(), masks.len(), masks[1].at(Time::ZERO).len()), (1, 2, 4), "{:?}", masks.iter().map(|m| m.at(Time::ZERO).len()).collect::<Vec<_>>());
}
/// The rows of an outline: how it joins (what is lit in the list is seen and changes nothing), feather, expand, opacity, inverted, off, gone, and the opacity
/// of all; each is the command with that value, as one step.
#[test]
fn outlines_have_rows() {
    let (p, id) = project();
    let mut r = Rig::new(p);
    r.ready();
    let target = format!("clip:{id}");
    r.call("mask", json!({"op": "add", "target": target, "shape": "ellipse"}));
    r.call("mask", json!({"op": "add", "target": target, "shape": "rectangle"}));
    let e = r.clip(id).fx[0].clone();
    let m: Vec<Id> = e.masks.iter().map(|m| m.id).collect();
    r.subject(id, e.id);
    let fx = format!("fx:{}", e.id);
    let mut typed = |r: &mut Rig, addr: String, text: &str, args: Value| {
        let before = r.s.app.engine.doc.snapshot();
        let steps = r.steps();
        let path = r.numbers(&addr)[0].clone();
        r.run(&format!("set {path} {text}"));
        r.ready();
        assert_eq!(r.steps(), steps + 1, "{addr}: one step");
        let by_hand = r.clip(id).fx[0].clone();
        assert_ne!(by_hand, e, "{addr}: nothing happened");
        r.undo();
        assert_eq!(r.s.app.engine.doc.snapshot(), before, "{addr}: undone");
        let mut a = args;
        a["target"] = json!(fx);
        r.call("mask", a.clone());
        assert_eq!(r.clip(id).fx[0], by_hand, "{addr}: not {a}");
        r.undo();
    };
    for k in [0usize, 1] {
        let one = format!("fx:{}.outline{}", e.id, m[k]);
        let set = |more: Value| {
            let mut a = json!({"op": "set", "shape": m[k].to_string()});
            for (x, v) in more.as_object().unwrap() {
                a[x] = v.clone()
            }
            a
        };
        typed(&mut r, format!("{one}.expand"), "-24.5", set(json!({"expand": -24.5})));
        typed(&mut r, format!("{one}.shape_opacity"), "40", set(json!({"opacity": 0.4})));
    }
    typed(&mut r, format!("fx:{}.outlines.opacity", e.id), "55", json!({"op": "place", "values": {"opacity": 0.55}}));
    // two numbers
    let kids = r.numbers(&format!("fx:{}.outline{}.feather", e.id, m[0]));
    assert_eq!(kids.len(), 2, "{kids:?}");
    r.run(&format!("set {} 12", kids[0]));
    r.run(&format!("set {} 30", kids[1]));
    r.ready();
    let f = r.clip(id).fx[0].masks[0].at(Time::ZERO);
    assert!(f.iter().all(|p| p.feather == [12.0, 30.0]), "{:?}", f[0]);
    // joined: the list is run through, and one is chosen
    let steps = r.steps();
    let list = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/join")).unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
    r.run(&format!("click {list}"));
    for _ in 0..10 {
        r.step();
    }
    let held = r.s.app.engine.doc.snapshot();
    r.run("key down");
    for _ in 0..20 {
        r.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(r.s.preview.as_ref().is_some_and(|p| p.contains("Subtract")), "what is lit is seen: {:?}", r.s.preview);
    assert_eq!((r.steps(), r.s.app.engine.doc.snapshot().active().unwrap().clip(id).unwrap().fx[0].masks[1].op), (steps, held.active().unwrap().clip(id).unwrap().fx[0].masks[1].op));
    r.run("key enter");
    r.ready();
    assert_eq!((r.steps(), r.clip(id).fx[0].masks[1].op), (steps + 1, pn_model::vector::ShapeOp::Subtract));
    // the buttons of the first one
    let button = |r: &Rig, name: &str| r.h.tree().nodes.iter().find(|n| n.path.contains(&format!("outline.{}", m[0])) && n.path.ends_with(name)).unwrap_or_else(|| panic!("{name}: {}", r.h.dump())).path.clone();
    let b = button(&r, "invert");
    r.run(&format!("click {b}"));
    r.ready();
    assert!(r.clip(id).fx[0].masks[0].invert);
    let b = button(&r, "/on");
    r.run(&format!("click {b}"));
    r.ready();
    assert!(r.clip(id).fx[0].masks[0].off);
    let b = button(&r, "remove");
    r.run(&format!("click {b}"));
    r.ready();
    assert_eq!(r.clip(id).fx[0].masks.iter().map(|x| x.id).collect::<Vec<_>>(), [m[1]]);
}
/// Several outlines that tracking has made smaller and turned: a point of one is pulled and the others stay where they are, to a tenth of a point of the
/// screen; so do all that stay when one is taken away.
#[test]
fn the_others_stay_where_they_are() {
    for animated in [false, true] {
        let (p, id) = project();
        let mut r = Rig::new(p);
        r.ready();
        let target = format!("clip:{id}");
        for pts in [json!([[0.15, 0.2], [0.35, 0.25], [0.25, 0.45]]), json!([[0.6, 0.55], [0.85, 0.6], [0.7, 0.85]])] {
            r.call("mask", json!({"op": "add", "target": target, "shape": "path", "points": pts}));
        }
        let e = r.clip(id).fx[0].clone();
        let m: Vec<Id> = e.masks.iter().map(|m| m.id).collect();
        let fx = format!("fx:{}", e.id);
        if animated {
            // the first one changes over time as well
            r.call("mask", json!({"op": "set", "target": fx, "shape": m[0].to_string(), "points": [[0.15, 0.2], [0.35, 0.25], [0.25, 0.45]], "key": true, "at": "0"}));
            r.call("mask", json!({"op": "set", "target": fx, "shape": m[0].to_string(), "points": [[0.2, 0.25], [0.45, 0.3], [0.3, 0.6]], "key": true, "at": "3.2s"}));
        }
        r.call("mask", json!({"op": "place", "target": fx, "values": {"track_scale": 0.5, "track_rotation": 30, "track_pos": [0.03, -0.02]}}));
        r.subject(id, e.id);
        let points = |r: &Rig, k: usize| -> Vec<Vec2> { r.h.tree().nodes.iter().filter(|n| n.path.contains(&format!("outline.{}", m[k])) && n.path.contains("point")).map(|n| n.rect.center()).collect() };
        let (a, b) = (points(&r, 0), points(&r, 1));
        assert!(a.len() == 3 && b.len() == 3, "{a:?} {b:?}\n{}", r.h.dump());
        let steps = r.steps();
        r.pull(b[1], vec2(24.0, -15.0));
        assert_eq!(r.steps(), steps + 1);
        let (a2, b2) = (points(&r, 0), points(&r, 1));
        assert!((b2[1] - b[1] - vec2(24.0, -15.0)).len() < 1.0, "it goes where the hand goes: {b:?} {b2:?}");
        for (x, y) in a.iter().zip(&a2).chain([(&b[0], &b2[0]), (&b[2], &b2[2])]) {
            assert!((*x - *y).len() < 0.15, "animated {animated}: moved by {:?}", *y - *x);
        }
        // at another time too
        r.s.place_playhead(R.from_frame(60), false);
        r.ready();
        let there = points(&r, 0);
        r.undo();
        let was = points(&r, 0);
        assert!(there.iter().zip(&was).all(|(x, y)| (*x - *y).len() < 0.3), "animated {animated}, at 60: {there:?} {was:?}");
        r.s.place_playhead(Time::ZERO, false);
        r.ready();
        // one is gone
        let a = points(&r, 0);
        r.call("mask", json!({"op": "delete", "target": fx, "shape": m[1].to_string()}));
        r.ready();
        for (x, y) in a.iter().zip(points(&r, 0)) {
            assert!((*x - y).len() < 0.15, "animated {animated}, the other one gone: moved by {:?}", y - *x);
        }
    }
}
/// The percent of one stretch of a ramp, typed and reset in the Inspector: `speed op=stretch` of that stretch, as one step; the others keep theirs.
#[test]
fn the_percent_of_a_stretch_is_typed() {
    let mut p = Project::default();
    let info = MediaInfo { duration: R.from_frame(2000), video: vec![VideoStream { rate: R, duration: R.from_frame(2000), width: 1920, height: 1080, frames: 2000, ..Default::default() }], ..Default::default() };
    let m = p.new_id();
    p.media.insert(m, Arc::new(MediaItem { id: m, name: "A".into(), path: "/nowhere/a.mov".into(), info, offline: true, ..Default::default() }));
    let id = p.new_id();
    let c = Clip { id, media: m, name: "c".into(), dur: R.from_frame(200), src_in: R.from_frame(100), ..Default::default() };
    let t = Track { id: p.new_id(), target: true, clips: vec![Arc::new(c)], ..Default::default() };
    let q = p.add_sequence(Sequence { name: "EP01".into(), rate: R, width: 1920, height: 1080, video: vec![Arc::new(t)], ..Default::default() });
    p.active_sequence = q;
    let mut r = Rig::new(p);
    let target = format!("clip:{id}");
    r.call("speed", json!({"op": "points", "clip": target, "ripple": false, "points": [{"t": 0, "src": 4}, {"t": 2, "src": 6}, {"t": 5, "src": 12}, {"t": 8, "src": 15}]}));
    r.s.click(Obj::Clip(id), None);
    for _ in 0..8 {
        r.step();
    }
    for k in pn_views::inspector::grid::known(&mut r.h.ui) {
        r.h.ui.persist.set_bool(&format!("section/{k}"), true);
    }
    for _ in 0..6 {
        r.step();
    }
    let speeds = |r: &Rig| -> Vec<f64> { r.clip(id).remap.windows(2).map(|w| (w[1].src - w[0].src).secs() / (w[1].t - w[0].t).secs()).collect() };
    assert!(speeds(&r).iter().zip([1.0, 2.0, 1.0]).all(|(a, b)| (a - b).abs() < 1e-6), "{:?}", speeds(&r));
    for (i, percent, at) in [(1usize, 50.0f64, "3s"), (0, 400.0, "1s"), (2, 25.0, "6s")] {
        let before = r.s.app.engine.doc.snapshot();
        let (steps, was) = (r.steps(), speeds(&r));
        let path = r.numbers(&format!("{target}.stretch{i}"))[0].clone();
        r.run(&format!("set {path} {percent}"));
        for _ in 0..4 {
            r.step();
        }
        assert_eq!(r.steps(), steps + 1, "stretch {i}: one step");
        let now = speeds(&r);
        for (k, (a, b)) in now.iter().zip(&was).enumerate() {
            let want = if k == i { percent / 100.0 } else { *b };
            assert!((a - want).abs() < 1e-3, "stretch {i} at {percent} %: {now:?}");
        }
        let by_hand = r.clip(id);
        assert!(r.s.app.engine.doc.undo());
        r.step();
        assert_eq!(r.s.app.engine.doc.snapshot(), before);
        r.call("speed", json!({"op": "stretch", "clip": target, "at": at, "percent": percent}));
        assert_eq!(r.clip(id), by_hand, "not the command");
        assert!(r.s.app.engine.doc.undo());
        r.step();
    }
}
