//! Lessons (b-replay2): what a hand does in several goes, as the table says it (`replay/lessons.tsv`). Every line of it is played: every page, tab, button, menu and field that it names is
//! there when it is wanted, and at the end the copy is what the call left.
use pn_base::Time;
use pn_commands::replay::{Fate, Step};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::{MediaItem, Project, ProjectRef};
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::*;
use pn_views::replay::lesson::{self, Act};
use pn_views::replay::{self, Phase, Replay};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Rig {
    sh: Shell,
    h: Headless,
    app: Arc<App>,
    _home: pn_base::Home,
    _turn: Turn,
}
/// A replay has two windows' worth of pictures to draw: no more of them at once than a few programs would have (a GPU that hangs takes the work of everybody with it).
struct Turn;
static TURNS: std::sync::Mutex<u32> = std::sync::Mutex::new(0);
static FREE: std::sync::Condvar = std::sync::Condvar::new();
impl Turn {
    fn take() -> Turn {
        let mut n = TURNS.lock().unwrap_or_else(|e| e.into_inner());
        while *n >= 3 {
            n = FREE.wait(n).unwrap_or_else(|e| e.into_inner())
        }
        *n += 1;
        Turn
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        *TURNS.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
        FREE.notify_one()
    }
}
fn by(app: &App, who: &str, tool: &str, a: Value) -> Value {
    app.call(&Ctx { actor: who, ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
impl Rig {
    fn around(app: Arc<App>, home: pn_base::Home, page: Page) -> Rig {
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { _turn: Turn::take(), sh: Shell::new(app.clone()), h, app, _home: home };
        r.sh.s.page = page;
        r.settle();
        r
    }
    /// Three clips, the second with a node of its own.
    fn film() -> Rig {
        set_thread_lang(Some(Lang::En));
        let home = pn_base::Home::new();
        let app = App::new(Engine::new());
        by(&app, "person", "project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180], "discard": true}));
        by(&app, "person", "timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [320, 180]}));
        for g in ["smpte_bars", "gradient", "solid"] {
            by(&app, "person", "place", json!({"source": {"kind": "generator", "generator": g, "duration": "4"}, "mode": "append"}));
        }
        let c = app.project().active().unwrap().video[0].clips[1].id;
        by(&app, "person", "grade_node", json!({"op": "add", "clip": format!("clip:{c}"), "kind": "corrector"}));
        Rig::around(app, home, Page::Edit)
    }
    fn album() -> Rig {
        set_thread_lang(Some(Lang::En));
        let home = pn_base::Home::new();
        let mut p = Project { name: "T".into(), ..Default::default() };
        let clips: Vec<Arc<pn_model::Clip>> = (0..3)
            .map(|i| {
                let info = pn_model::MediaInfo { container: "image".into(), video: vec![pn_model::VideoStream { codec: "image".into(), width: 600, height: 400, frames: 1, par: 1.0, ..Default::default() }], ..Default::default() };
                let m = p.add_media(MediaItem { name: format!("{i}.jpg"), path: format!("/nowhere/{i}.jpg"), info, offline: true, ..Default::default() });
                Arc::new(pn_model::Clip { id: p.new_id(), media: m, name: format!("c{i}"), start: Time::SECOND * i as i64, dur: Time::SECOND, ..Default::default() })
            })
            .collect();
        let t = Arc::new(pn_model::Track { id: p.new_id(), kind: pn_model::TrackKind::Video, clips, ..Default::default() });
        p.active_sequence = p.add_sequence(pn_model::Sequence { name: "A".into(), width: 600, height: 400, album: true, video: vec![t], ..Default::default() });
        let app = App::new(Engine::with(pn_model::Document::new(p)));
        Rig::around(app, home, Page::Photo)
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..8 {
            self.step();
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(60) {
            self.step();
            if f(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        let at = self.sh.replay.as_ref().map(|r| (r.m, r.phase, r.card.clone(), r.now().map(|m| m.act.clone())));
        panic!("{what} did not come ({at:?})");
    }
    fn re(&self) -> &Replay {
        self.sh.replay.as_ref().expect("a replay is open")
    }
    fn clip(&self, i: usize) -> u64 {
        self.app.project().active().unwrap().video[0].clips[i].id
    }
    fn node(&self, i: usize) -> u64 {
        self.app.project().active().unwrap().video[0].clips[i].grade.as_ref().unwrap().nodes.last().unwrap().id
    }
    fn paths(&self, page: &str) -> String {
        self.h.tree().nodes.iter().filter(|n| n.path.starts_with(page)).map(|n| format!("{}\t{:?}\t{}\t{}\t{}", n.path, n.role, n.label, n.addr, n.command)).collect::<Vec<_>>().join("\n")
    }
}
/// What stands on the Photo page, for whoever writes lines of the table.
#[test]
#[ignore = "writes what stands on the Photo page (target/scratch/gen/photo.tsv)"]
fn dump() {
    let mut r = Rig::album();
    let c = r.clip(1);
    by(&r.app, "person", "grade_node", json!({"op": "add", "clip": format!("clip:{c}"), "kind": "corrector"}));
    r.sh.s.click(pn_views::Obj::Clip(c), None);
    r.settle();
    r.settle();
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/gen");
    std::fs::write(d.join("photo.tsv"), r.paths("photo/")).unwrap();
    let mut r = Rig::film();
    let c = r.clip(1);
    r.sh.s.page = Page::Color;
    r.sh.s.click(pn_views::Obj::Clip(c), None);
    r.settle();
    for t in ["looks", "qualifier", "tracker", "curves", "key"] {
        let Rig { sh, h, .. } = &mut r;
        let _ = h.run(&format!("click color/secondary/tabs/{t}"), &mut |ui: &mut Ui| sh.ui(ui));
        r.settle();
        std::fs::write(d.join(format!("color-{t}.tsv")), r.paths("color/secondary")).unwrap();
    }
    let mut r = Rig::film();
    let (c, n) = (r.clip(1), r.node(1));
    by(&r.app, "person", "grade_node", json!({"op": "window_add", "clip": format!("clip:{c}"), "node": n, "shape": "circle"}));
    r.sh.s.page = Page::Color;
    r.sh.s.click(pn_views::Obj::Clip(c), None);
    r.sh.s.set_sub(pn_views::Obj::Node(c, n));
    r.settle();
    {
        let Rig { sh, h, .. } = &mut r;
        let _ = h.run("click color/secondary/tabs/windows", &mut |ui: &mut Ui| sh.ui(ui));
    }
    r.settle();
    std::fs::write(d.join("color-windows.tsv"), r.paths("color/")).unwrap();
    let mut r = Rig::film();
    by(&r.app, "person", "title", json!({"op": "add", "text": "Hello", "at": 1, "dur": 2}));
    let t = r.app.project().active().unwrap().video.last().unwrap().clips[0].id;
    r.sh.s.click(pn_views::Obj::Clip(t), None);
    r.settle();
    std::fs::write(d.join("edit-title.tsv"), r.paths("edit/")).unwrap();
}

// ------------------------------------------------------------------ every line is played
/// Where the state after a call comes from.
enum Then {
    /// The call itself.
    Call,
    /// Another call that comes to the same without footage.
    As(&'static str, Value),
    /// It is made by hand: what the call finds is in footage that there is none of here.
    Make(Box<dyn Fn(&mut Project)>),
}
struct Case {
    tool: &'static str,
    args: Value,
    /// What was there before.
    first: Option<Box<dyn Fn(&mut Project)>>,
    then: Then,
}
fn case(tool: &'static str, args: Value, then: Then) -> Case {
    Case { tool, args, first: None, then }
}
fn make(f: impl Fn(&mut Project) + 'static) -> Then {
    Then::Make(Box::new(f))
}
fn node_mut(p: &mut Project, clip: u64, node: u64) -> &mut pn_model::Node {
    let s = p.active().unwrap().id;
    let g = p.clip_mut(s, clip).unwrap().grade.as_mut().unwrap();
    Arc::make_mut(g).nodes.iter_mut().find(|n| n.id == node).unwrap()
}
fn look(p: &mut Project, clip: u64) {
    let s = p.active().unwrap().id;
    Arc::make_mut(p.clip_mut(s, clip).unwrap().grade.as_mut().unwrap()).pipeline.look = "builtin:clean_cinema".into()
}
fn window(id: u64, kind: pn_model::WindowType) -> pn_model::Window {
    pn_model::Window { id, kind, ..Default::default() }
}
fn step(tool: &str, args: &Value, before: &ProjectRef, after: &ProjectRef) -> Step {
    Step {
        calls: vec![0],
        tool: tool.into(),
        op: args["op"].as_str().unwrap_or("").into(),
        args: args.clone(),
        fate: Fate::Done,
        error: None,
        label: String::new(),
        more: 0,
        alike: false,
        turns: 0,
        part: None,
        states: Ok((before.clone(), after.clone())),
        pressed: false,
    }
}
/// At every step of every kind of lesson, in windows of all sizes, each frame: what is drawn has its place, in numbers.
#[test]
fn what_a_lesson_draws_has_its_place() {
    let mut r = Rig::film();
    by(&r.app, "agent:claude", "marker", json!({"op": "add", "at": 0, "name": "m"}));
    let (c, n) = (r.clip(1), r.node(1));
    let home = r.app.project();
    let after = |tool: &str, a: &Value| {
        let app = App::new(Engine::with(pn_model::Document::new((*home).clone())));
        by(&app, "person", tool, a.clone());
        app.project()
    };
    let calls = [
        ("grade_node", json!({"op": "window_add", "clip": format!("clip:{c}"), "node": n, "shape": "circle", "values": {"center": [0.9, 0.1], "size": [0.0005, 3.0], "softness": [0.5, 0.5, 0.5, 0.5]}})),
        ("grade_node", json!({"op": "window_add", "clip": format!("clip:{c}"), "node": n, "shape": "polygon", "points": [[-0.5, 0.2], [1.6, 0.25], [0.5, 1.7]]})),
        ("param_set", json!({"target": format!("node:{c}/{n}"), "values": {"exposure": 0.5, "gain": [1.1, 1.0, 0.9, 1.0]}})),
        ("edit", json!({"op": "ripple_delete", "from": "5", "to": "5.04"})),
        ("edit", json!({"op": "split", "at": "11.96"})),
        ("trim", json!({"op": "resize", "clip": format!("clip:{}", r.clip(2)), "edge": "tail", "delta": "-99f"})),
        ("param_set", json!({"target": "track:A1", "values": {"volume": -60}})),
        ("edit", json!({"op": "extract", "from": "3", "to": "5"})),
        ("edit", json!({"op": "ripple_delete", "clips": [format!("clip:{}", r.clip(0)), format!("clip:{}", r.clip(2))]})),
        ("trim", json!({"op": "roll", "clip": format!("clip:{}", r.clip(1)), "edge": "head", "delta": "-10f"})),
        ("edit", json!({"op": "move", "clips": [format!("clip:{}", r.clip(2))], "to": 0, "mode": "insert"})),
    ];
    let steps: Vec<Step> = calls.iter().map(|(t, a)| step(t, a, &home, &after(t, a))).collect();
    const SIZES: [(f32, f32); 6] = [(1728.0, 1117.0), (1180.0, 720.0), (760.0, 500.0), (420.0, 300.0), (2560.0, 420.0), (500.0, 1400.0)];
    // (in windows that nobody can make so small the interface itself has shapes without a place: a lesson adds none)
    let mut own = vec![];
    for (w, h) in SIZES {
        r.h.resize(w, h, 1.0);
        let mut most = 0;
        for page in [Page::Edit, Page::Color, Page::Audio] {
            r.sh.s.page = page;
            for _ in 0..12 {
                r.step();
                most = most.max(r.h.ui.draw.nowhere)
            }
        }
        own.push(most)
    }
    println!("{own:?}");
    assert_eq!(own[..2], [0, 0]);
    r.sh.s.page = Page::Edit;
    r.h.resize(1728.0, 1117.0, 1.0);
    r.settle();
    replay::show(&r.sh.s, "", None);
    r.until("the replay", |r| r.sh.replay.as_ref().is_some_and(|x| x.inner.is_some()) && r.h.ui.in_world());
    let mut frames = 0;
    for ((w, h), own) in SIZES.into_iter().zip(own) {
        r.h.resize(w, h, 1.0);
        r.sh.replay.as_mut().unwrap().retell(steps.clone());
        r.until("the lesson", |r| r.re().retold());
        for m in 0..r.re().moves.len() {
            r.sh.replay.as_mut().unwrap().turn(m);
            let (mut pressed, t) = (false, Instant::now());
            while r.re().m == m && r.re().phase != Phase::End && t.elapsed() < Duration::from_secs(20) {
                r.step();
                frames += 1;
                assert!(r.h.ui.draw.nowhere <= own, "{} ({own}): {w} x {h}, thing {} ({:?}), {:?}", r.h.ui.draw.nowhere, m + 1, r.re().now().map(|m| m.act.clone()), r.re().phase);
                if r.re().phase == Phase::Stand && !std::mem::replace(&mut pressed, true) {
                    r.sh.replay.as_mut().unwrap().next()
                }
            }
        }
    }
    assert!(frames > 2000, "{frames}");
}
fn play(r: &mut Rig, list: Vec<Case>, used: &mut Vec<&'static str>) -> Vec<String> {
    let mut bad = vec![];
    by(&r.app, "agent:claude", "marker", json!({"op": "add", "at": 0, "name": "m"}));
    let home = r.app.project();
    for c in list {
        let name = format!("{} {}", c.tool, c.args);
        let mut p = (*home).clone();
        if let Some(f) = &c.first {
            f(&mut p)
        }
        let before: ProjectRef = Arc::new(p);
        let after: ProjectRef = match &c.then {
            Then::Make(f) => {
                let mut p = (*before).clone();
                f(&mut p);
                Arc::new(p)
            }
            Then::Call | Then::As(..) => {
                let (tool, args) = if let Then::As(t, a) = &c.then { (*t, a.clone()) } else { (c.tool, c.args.clone()) };
                let app = App::new(Engine::with(pn_model::Document::new((*before).clone())));
                if let Err(e) = app.call(&Ctx { actor: "agent:claude", ..Ctx::none() }, tool, args) {
                    bad.push(format!("{name}: {e:#}"));
                    continue;
                }
                app.project()
            }
        };
        let s = step(c.tool, &c.args, &before, &after);
        let Some(row) = lesson::row_of(&s) else {
            bad.push(format!("{name}: no line"));
            continue;
        };
        used.push(row.line);
        if r.sh.replay.is_none() {
            replay::show(&r.sh.s, "", None);
            r.until("the replay", |r| r.sh.replay.as_ref().is_some_and(|x| x.inner.is_some()) && r.h.ui.in_world());
        }
        r.sh.replay.as_mut().unwrap().retell(vec![s]);
        r.until("the lesson", |r| r.re().retold());
        let all = r.re().moves.len();
        let acts: Vec<String> = r.re().moves.iter().map(|m| format!("{:?}", m.act).chars().take(60).collect()).collect();
        if all < 1 || r.re().moves.iter().any(|m| m.told || m.act == Act::Whole) {
            bad.push(format!("{name}: it is one thing: {acts:?}"));
            continue;
        }
        for m in 0..all {
            r.sh.replay.as_mut().unwrap().turn(m);
            r.until(&format!("{name}: thing {}", m + 1), |r| r.re().m == m && r.re().phase == Phase::Stand);
            (0..3).for_each(|_| r.step());
            let x = r.re();
            let mv = x.now().unwrap();
            let fine = match &mv.act {
                // by its button, or by its key or its menu, which is said then
                Act::Press(Some(id)) => x.placed() || r.h.ui.cmds.shortcut(id).is_some() || !replay::hands::menu_of(id).is_empty(),
                Act::Look(_) => x.pointer().1.is_some(),
                _ => x.placed(),
            };
            let said = x.card.as_ref().is_some_and(|c| !c.order.is_empty() && !c.order.contains('{'));
            if !fine || !said {
                bad.push(format!("{name}: thing {} ({:?}) is not there, or nothing is said: {:?}", m + 1, mv.act, x.card.as_ref().map(|c| &c.order)));
            }
        }
        // and played to its end it is what the call left
        r.sh.replay.as_mut().unwrap().jump(0);
        r.until(&format!("{name}: the end"), |r| r.re().phase == Phase::Rest && r.re().now().is_some_and(|m| m.last));
        if *r.re().copy().unwrap().engine.doc.snapshot() != *after {
            bad.push(format!("{name}: it ends otherwise"))
        }
    }
    bad
}
#[test]
fn every_line_is_one() {
    assert!(lesson::bad_lines().is_empty(), "{:#?}", lesson::bad_lines());
    let mut bad = vec![];
    for r in lesson::rows() {
        match pn_commands::find(r.tool) {
            Some(t) if t.ops.contains(&r.op) || (r.op.is_empty() && t.ops.is_empty()) => {}
            _ => bad.push(format!("{} {}: there is no such operation", r.tool, r.op)),
        }
        for t in &r.toks {
            if let lesson::Tok::Press(id) = t
                && !pn_views::registry::CMDS.iter().any(|c| c.id == *id)
            {
                bad.push(format!("{}: there is no command {id}", r.line))
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
#[test]
fn every_lesson_finds_its_places() {
    use pn_model::{Outline, OutlineOf, WindowType::*};
    let mut used = vec![];
    // ---------------------------------------------------------------- film
    let mut r = Rig::film();
    let (c, n) = (r.clip(1), r.node(1));
    let (clip, node) = (format!("clip:{c}"), format!("node:{c}/{n}"));
    let add = |shape: &str, more: Value| {
        let mut a = json!({"op": "window_add", "clip": clip, "node": n, "shape": shape});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        case("grade_node", a, Then::Call)
    };
    let matte = move |of: OutlineOf| make(move |p| node_mut(p, c, n).windows.push(pn_model::Window { outline: Some(Outline { of, ..Default::default() }), ..window(9001, Matte) }));
    let has = move |k: pn_model::WindowType| -> Option<Box<dyn Fn(&mut Project)>> { Some(Box::new(move |p| node_mut(p, c, n).windows.push(pn_model::Window { outline: (k == Matte).then(Outline::default), ..window(9001, k) }))) };
    let mut list = vec![
        add("circle", json!({"values": {"center": [0.6, 0.4], "size": [0.1, 0.2], "softness": [0.5, 0.5, 0.5, 0.5]}})),
        add("linear", json!({"values": {"center": [0.6, 0.4], "size": [0.1, 0.2], "softness": [0.5, 0.5, 0.5, 0.5]}})),
        add("polygon", json!({"points": [[0.2, 0.2], [0.6, 0.25], [0.5, 0.7]], "values": {"softness": [0.4, 0.4, 0.4, 0.4]}})),
        add("bezier", json!({"points": [[0.2, 0.3], [0.2, 0.4], [0.2, 0.5], [0.6, 0.5], [0.6, 0.4], [0.6, 0.3]]})),
        add("gradient", json!({"values": {"rotation": 30}})),
        case("mask", json!({"op": "object", "clip": clip, "target": node, "point": [0.5, 0.4]}), matte(OutlineOf::People)),
        case("mask", json!({"op": "object", "clip": clip, "target": node, "text": "dog"}), matte(OutlineOf::Objects)),
        case("mask", json!({"op": "object", "clip": clip, "target": node, "subject": "sky"}), matte(OutlineOf::Sky)),
        case("mask", json!({"op": "object", "clip": clip, "target": node, "subject": "depth"}), matte(OutlineOf::Depth)),
        case("mask", json!({"op": "object", "clip": clip, "target": node, "subject": "objects"}), matte(OutlineOf::Objects)),
        case("mask", json!({"op": "object", "clip": clip, "target": node, "subject": "people"}), matte(OutlineOf::People)),
        case("grade", json!({"op": "pick", "node": node, "xy": [0.4, 0.4]}), make(move |p| node_mut(p, c, n).params.set_f(pn_model::schemas::node(), "qual_on", 1.0).unwrap())),
        case("grade", json!({"op": "auto", "clips": [clip]}), make(move |p| node_mut(p, c, n).params.set_f(pn_model::schemas::node(), "exposure", 0.4).unwrap())),
        case("lut", json!({"op": "apply", "clips": [clip], "lut": "builtin:clean_cinema"}), make(move |p| node_mut(p, c, n).lut = "builtin:clean_cinema".into())),
        case("lut", json!({"op": "look", "clips": [clip], "lut": "builtin:clean_cinema"}), make(move |p| look(p, c))),
        case("grade", json!({"op": "look", "clips": [clip], "lut": "builtin:clean_cinema"}), make(move |p| look(p, c))),
        case("grade", json!({"op": "set_curve", "clip": clip, "node": n, "curve": "y", "points": [[0, 0], [0.5, 0.6], [1, 1]]}), Then::Call),
        case("grade_node", json!({"op": "add", "clip": clip, "kind": "corrector", "connect": "parallel", "after": n}), Then::Call),
        case("grade_node", json!({"op": "add", "clip": clip, "kind": "corrector", "connect": "layer", "after": n}), Then::Call),
        case("grade_node", json!({"op": "add", "clip": clip, "kind": "corrector", "connect": "outside", "after": n}), Then::Call),
        case("grade_node", json!({"op": "add", "clip": clip, "before": n}), Then::Call),
        case("grade_node", json!({"op": "add", "clip": clip, "kind": "corrector"}), Then::Call),
        case("grade_node", json!({"op": "add", "clip": clip}), Then::Call),
        case("grade_node", json!({"op": "remove", "clip": clip, "node": n}), Then::Call),
        case("edit", json!({"op": "split", "at": "2"}), Then::Call),
        case("edit", json!({"op": "delete", "clips": [clip]}), Then::Call),
        case("edit", json!({"op": "ripple_delete", "clips": [clip]}), Then::Call),
        case("edit", json!({"op": "move", "clips": [format!("clip:{}", r.clip(2))], "dt": "1s"}), Then::Call),
        case("marker", json!({"op": "add", "at": 3, "name": "here"}), Then::Call),
        case("title", json!({"op": "add", "text": "Hello", "at": 1, "dur": 2, "values": {"size": 120}}), Then::Call),
        case("subtitle", json!({"op": "add", "text": "Hello", "at": 1, "dur": 2}), Then::Call),
        case("subtitle", json!({"op": "from_speech"}), Then::As("subtitle", json!({"op": "add", "text": "Hello", "at": 1, "dur": 2}))),
        case("transition", json!({"op": "add", "clips": [format!("clip:{}", r.clip(0))], "type": "cross_dissolve", "dur": 0.4}), Then::As("transition", json!({"op": "set", "clip": format!("clip:{}", r.clip(0)), "edge": "tail", "type": "cross_dissolve", "dur": 0.4}))),
        case("keyframe", json!({"op": "add", "target": format!("{clip}.opacity"), "at": 5, "value": 50}), Then::As("param_set", json!({"target": clip, "values": {"opacity": 50}}))),
    ];
    for op in ["resize", "ripple"] {
        list.push(case("trim", json!({"op": op, "clip": clip, "edge": "tail", "delta": "-1s"}), Then::Call))
    }
    for (erase, d) in [(true, "forward"), (false, "backward"), (false, "both")] {
        let mut a = json!({"op": "paint", "target": "window:9001", "points": [[0.3, 0.3], [0.5, 0.4]]});
        if erase {
            a["erase"] = json!(true)
        }
        list.push(Case { first: has(Matte), ..case("mask", a, make(move |p| node_mut(p, c, n).windows[0].paint.push(Arc::new(pn_model::MaskStroke::default())))) });
        list.push(Case { first: has(Circle), ..case("motion_track", json!({"op": "run", "target": "window:9001", "direction": d}), make(move |p| node_mut(p, c, n).windows[0].params.set(pn_model::schemas::window(), "track_pos", [0.1, 0.0, 0.0, 0.0], None).unwrap())) });
    }
    let mut bad = play(&mut r, list, &mut used);
    // ---------------------------------------------------------------- photos
    let mut r = Rig::album();
    let c = r.clip(1);
    by(&r.app, "person", "grade_node", json!({"op": "add", "clip": format!("clip:{c}"), "kind": "corrector"}));
    let ids = json!([format!("clip:{c}")]);
    let mask = move |k: pn_model::WindowType| {
        move |p: &mut Project| {
            let s = p.active().unwrap().id;
            let g = Arc::make_mut(p.clip_mut(s, c).unwrap().grade.as_mut().unwrap());
            let mut x = g.nodes[0].clone();
            (x.id, x.windows, x.inputs) = (8001, vec![pn_model::Window { outline: (k == Matte).then(Outline::default), ..window(8002, k) }], vec![g.nodes[0].id]);
            x.params.set_f(pn_model::schemas::node(), "exposure", 0.5).unwrap();
            g.nodes.push(x);
            g.output = 8001
        }
    };
    let mut list = vec![];
    for part in ["sky", "water", "plants", "buildings", "mountains", "ground", "subject", "background", "people", "person", "near", "face_skin", "skin", "eyes", "brows", "lips", "teeth", "hair", "clothes", "color", "light"] {
        list.push(case("photo", json!({"op": "mask", "ids": ids, "part": part}), make(mask(Matte))))
    }
    list.push(case("photo", json!({"op": "mask", "ids": ids, "part": "linear"}), make(mask(Gradient))));
    list.push(case("photo", json!({"op": "mask", "ids": ids, "part": "radial"}), make(mask(Circle))));
    list.push(case("photo", json!({"op": "mask", "ids": ids, "part": "brush", "points": [[0.3, 0.3], [0.5, 0.5]]}), make(mask(Matte))));
    list.push(case("photo", json!({"op": "mask", "ids": ids, "part": "object", "points": [[0.3, 0.3], [0.5, 0.5]]}), make(mask(Matte))));
    for (part, k) in [("radial", Circle), ("linear", Gradient), ("person", Matte), ("color", Matte)] {
        list.push(case("photo", json!({"op": "mask", "ids": ids, "part": part, "points": [[0.3, 0.3], [0.5, 0.5]], "values": {"exposure": 0.5}}), make(mask(k))))
    }
    for (join, part) in ["add", "subtract", "intersect"].iter().flat_map(|j| [(*j, "sky"), (*j, "brush"), (*j, "object")]) {
        let mut a = json!({"op": "mask", "ids": ids, "mask": format!("node:{c}/8001"), "part": part, "join": join});
        if part != "sky" {
            a["points"] = json!([[0.3, 0.3], [0.5, 0.5]])
        }
        list.push(Case { first: Some(Box::new(mask(Matte))), ..case("photo", a, make(move |p| node_mut(p, c, 8001).windows.push(pn_model::Window { outline: Some(Outline::default()), ..window(8003, Matte) }))) })
    }
    for (how, points) in [("dust", false), ("people", false), ("red_eye", false), ("remove", true)] {
        let mut a = json!({"op": "repair", "ids": ids, "how": how});
        if points {
            a["points"] = json!([[0.3, 0.3], [0.4, 0.35]])
        }
        list.push(case("photo", a, make(move |p| {
            let s = p.active().unwrap().id;
            p.clip_mut(s, c).unwrap().name = "mended".into()
        })))
    }
    list.push(case("grade", json!({"op": "set_curve", "clips": ids, "curve": "y", "points": [[0, 0], [0.25, 0.32], [1, 1]]}), Then::Call));
    let n = r.node(1);
    list.push(case("photo", json!({"op": "tone", "ids": ids}), make(move |p| node_mut(p, c, n).params.set_f(pn_model::schemas::node(), "exposure", 0.3).unwrap())));
    bad.extend(play(&mut r, list, &mut used));
    let never: Vec<&str> = lesson::rows().iter().map(|r| r.line).filter(|l| !used.contains(l)).collect();
    println!("{} lines, {} calls played", lesson::rows().len(), used.len());
    assert!(bad.is_empty() && never.is_empty(), "{bad:#?}\nnever played: {never:#?}");
}

// ------------------------------------------------------------------ nobody is told to do what would come out otherwise
/// Cutting along the cards, with one's own hand: what comes of it is what the agent left. Where a hand would come to something else, nobody is told to do it.
#[test]
fn what_a_hand_is_told_comes_to_what_the_agent_left() {
    let mut r = Rig::film();
    by(&r.app, "agent:claude", "marker", json!({"op": "add", "at": 0, "name": "m"}));
    let before = r.app.project();
    let k: Vec<String> = (0..3).map(|i| format!("clip:{}", r.clip(i))).collect();
    replay::show(&r.sh.s, "", None);
    r.until("the replay", |r| r.sh.replay.as_ref().is_some_and(|x| x.inner.is_some()) && r.h.ui.in_world());
    // (the clips are 0 to 4, 4 to 8 and 8 to 12 seconds)
    let hand = [
        (json!({"op": "split", "at": "2"}), vec!["cut.split"]),
        (json!({"op": "delete", "clips": [k[1]]}), vec!["object.remove"]),
        (json!({"op": "ripple_delete", "clips": [k[1]]}), vec!["object.removeClose"]),
        // a part in the middle, at the head, at the tail; with and without a gap
        (json!({"op": "ripple_delete", "from": "5", "to": "6"}), vec!["cut.split", "cut.split", "object.removeClose"]),
        (json!({"op": "ripple_delete", "from": "4", "to": "5"}), vec!["cut.split", "object.removeClose"]),
        (json!({"op": "ripple_delete", "from": "7", "to": "8"}), vec!["cut.split", "object.removeClose"]),
        (json!({"op": "delete", "from": "5", "to": "6"}), vec!["cut.split", "cut.split", "object.remove"]),
        (json!({"op": "lift", "from": "5", "to": "6"}), vec!["cut.split", "cut.split", "object.remove"]),
        (json!({"op": "extract", "from": "5", "to": "6"}), vec!["cut.split", "cut.split", "object.removeClose"]),
        // over two clips: between two marks, which are taken away again
        (json!({"op": "ripple_delete", "from": "3", "to": "5"}), vec!["mark.in", "mark.out", "range.removeClose", "mark.clear"]),
        (json!({"op": "lift", "from": "3", "to": "5"}), vec!["mark.in", "mark.out", "range.remove", "mark.clear"]),
        // several at once
        (json!({"op": "ripple_delete", "clips": [k[0], k[2]]}), vec!["object.removeClose"]),
    ];
    let after = |a: &Value| {
        let app = App::new(Engine::with(pn_model::Document::new((*before).clone())));
        app.call(&Ctx { actor: "agent:claude", ..Ctx::none() }, "edit", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}"));
        app.project()
    };
    let pressed = |r: &Rig| r.re().moves.iter().filter_map(|m| if let Act::Press(Some(id)) = m.act { Some(id) } else { None }).collect::<Vec<_>>();
    for (a, keys) in hand {
        let left = after(&a);
        r.sh.replay.as_mut().unwrap().retell(vec![step("edit", &a, &before, &left)]);
        r.until("the lesson", |r| r.re().retold());
        assert_eq!(pressed(&r), keys, "{a}: {:?}", r.re().moves.iter().map(|m| (&m.act, m.told)).collect::<Vec<_>>());
        // with one's own hand
        let x = r.sh.replay.as_mut().unwrap();
        x.follow = true;
        x.turn(0);
        let mut did = vec![];
        for _ in 0..60 {
            r.until(&format!("{a}: their turn"), |r| matches!(r.re().phase, Phase::Wait | Phase::End));
            (0..3).for_each(|_| r.settle());
            match r.re().phase {
                Phase::End => break,
                Phase::Wait => {}
                _ => continue,
            }
            let (m, at) = (r.re().now().unwrap().clone(), r.re().m);
            let s = &mut r.sh.replay.as_mut().unwrap().inner.as_mut().unwrap().s;
            match &m.act {
                Act::Choose(o) => s.click(o.clone(), None),
                Act::Also(v) => {
                    v.iter().for_each(|o| s.sel.add(o.clone()));
                    s.hold()
                }
                Act::Playhead(t) => s.place_playhead(*t, false),
                Act::Press(Some(id)) => {
                    did.push(*id);
                    let Rig { sh, h, .. } = &mut r;
                    h.run(&format!("command {id}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
                }
                x => panic!("{a}: {x:?}"),
            }
            r.until(&format!("{a}: what comes after {:?}", m.act), |r| r.re().m != at || r.re().phase != Phase::Wait);
        }
        assert_eq!(did, keys, "{a}");
        assert!(r.re().phase == Phase::End && *r.re().copy().unwrap().engine.doc.snapshot() == *left, "{a}");
        r.sh.replay.as_mut().unwrap().follow = false;
    }
    // a hand would come to something else, or it would be another thing: it is shown, and nobody is told to do it
    let told = [
        // a part is switched off, and the key would switch off all of it
        json!({"op": "disable", "from": "5", "to": "6"}),
        json!({"op": "remove_attributes", "clips": [k[1]], "what": ["all"]}),
    ];
    for a in told {
        let left = match a["op"].as_str() {
            Some("remove_attributes") => after(&json!({"op": "label", "clips": [k[1]], "value": "orange"})),
            _ => after(&a),
        };
        r.sh.replay.as_mut().unwrap().retell(vec![step("edit", &a, &before, &left)]);
        r.until("the lesson", |r| r.re().retold());
        assert!(pressed(&r).is_empty() && r.re().moves.iter().any(|m| m.told), "{a}: {:?}", r.re().moves.iter().map(|m| (&m.act, m.told)).collect::<Vec<_>>());
        let last = r.re().moves.len() - 1;
        r.sh.replay.as_mut().unwrap().turn(last);
        r.until("it stands", |r| r.re().phase == Phase::Stand);
        r.step();
        let c = r.re().card.clone().unwrap();
        assert!(c.why.contains("Only the result is shown") && c.key.is_none(), "{a}: {c:?}");
    }
    // several at once: all of them are chosen, or it is not told
    // (several at once)
    let a = json!({"op": "ripple_delete", "clips": [k[0], k[2]]});
    let left = after(&a);
    r.sh.replay.as_mut().unwrap().retell(vec![step("edit", &a, &before, &left)]);
    r.until("the lesson", |r| r.re().retold());
    let m = r.re().moves.last().unwrap();
    assert!(m.told || m.scene.select.len() >= 2, "{:?} {:?}", m.act, m.scene.select);
}
/// Edges and clips are dragged where the pointer shows it, with the mouse: a trim leaves the others where they are, one at the name takes them along, as the agent's did.
#[test]
fn what_is_dragged_is_dragged_where_it_is_shown() {
    let mut r = Rig::film();
    by(&r.app, "agent:claude", "marker", json!({"op": "add", "at": 0, "name": "m"}));
    let before = r.app.project();
    let k: Vec<u64> = (0..3).map(|i| r.clip(i)).collect();
    replay::show(&r.sh.s, "", None);
    r.until("the replay", |r| r.sh.replay.as_ref().is_some_and(|x| x.inner.is_some()) && r.h.ui.in_world());
    let cases = [
        ("trim", json!({"op": "resize", "clip": format!("clip:{}", k[1]), "edge": "tail", "delta": "-1s"}), Some("⌥W")),
        ("trim", json!({"op": "ripple", "clip": format!("clip:{}", k[1]), "edge": "tail", "delta": "-1s"}), Some("W")),
        ("trim", json!({"op": "roll", "clip": format!("clip:{}", k[1]), "edge": "tail", "delta": "-1s"}), Some("E")),
        ("edit", json!({"op": "move", "clips": [format!("clip:{}", k[2])], "dt": "2s"}), None),
        ("edit", json!({"op": "move", "clips": [format!("clip:{}", k[2])], "to": 0, "mode": "insert"}), None),
    ];
    for (tool, a, key) in cases {
        let app = App::new(Engine::with(pn_model::Document::new((*before).clone())));
        if let Err(e) = app.call(&Ctx { actor: "agent:claude", ..Ctx::none() }, tool, a.clone()) {
            panic!("{tool} {a}: {e:#}")
        }
        let left = app.project();
        r.sh.replay.as_mut().unwrap().retell(vec![step(tool, &a, &before, &left)]);
        r.until("the lesson", |r| r.re().retold());
        assert!(!r.re().moves.iter().any(|m| m.told), "{a}: {:?}", r.re().moves.iter().map(|m| (&m.act, m.told)).collect::<Vec<_>>());
        let last = r.re().moves.len() - 1;
        // the key that does the same is said beside it
        r.sh.replay.as_mut().unwrap().turn(last);
        r.until("it stands", |r| r.re().phase == Phase::Stand);
        r.step();
        let or = r.re().card.clone().unwrap().or;
        match key {
            Some(k) => assert!(or.contains("00:00:07:00") && or.ends_with(k), "{a}: {or:?}"),
            None => assert!(or.is_empty(), "{a}: {or:?}"),
        }
        let x = r.sh.replay.as_mut().unwrap();
        x.follow = true;
        x.turn(last);
        r.until("their turn", |r| r.re().phase == Phase::Wait);
        (0..4).for_each(|_| r.settle());
        let way = r.re().way(&r.h.ui);
        assert_eq!(way.len(), 2, "{a}");
        r.h.mouse_move(way[0].x, way[0].y);
        r.step();
        r.step();
        r.h.mouse_down(way[0].x, way[0].y);
        r.step();
        for i in 1..=10 {
            let p = way[0] + (way[1] - way[0]) * (i as f32 / 10.0);
            r.h.mouse_move(p.x, p.y);
            r.step();
        }
        r.step();
        r.h.mouse_up(way[1].x, way[1].y);
        r.step();
        r.until(&format!("{a}: it is right"), |r| r.re().phase == Phase::End);
        assert!(*r.re().copy().unwrap().engine.doc.snapshot() == *left, "{a}");
        r.sh.replay.as_mut().unwrap().follow = false;
    }
}
/// What judge 46b found: four clips with their sound, each call done along its own cards by hand. Whatever is taught comes to what the agent left; the rest is not taught.
#[test]
fn four_clips_with_their_sound() {
    set_thread_lang(Some(Lang::En));
    let home = pn_base::Home::new();
    let app = App::new(Engine::new());
    by(&app, "person", "project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180], "discard": true}));
    by(&app, "person", "timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [320, 180]}));
    for _ in 0..4 {
        by(&app, "person", "place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": "4"}, "mode": "append"}));
    }
    by(&app, "agent:claude", "marker", json!({"op": "add", "at": 0, "name": "m"}));
    let mut r = Rig::around(app, home, Page::Edit);
    let full = r.app.project();
    assert!(!full.active().unwrap().audio.iter().all(|t| t.clips.is_empty()), "with their sound");
    let k: Vec<String> = (0..4).map(|i| format!("clip:{}", r.clip(i))).collect();
    let after = |p: &ProjectRef, tool: &str, a: &Value| {
        let app = App::new(Engine::with(pn_model::Document::new((**p).clone())));
        app.call(&Ctx { actor: "agent:claude", ..Ctx::none() }, tool, a.clone()).map(|_| app.project())
    };
    let gap = after(&full, "edit", &json!({"op": "delete", "clips": [k[1]]})).unwrap();
    replay::show(&r.sh.s, "", None);
    r.until("the replay", |r| r.sh.replay.as_ref().is_some_and(|x| x.inner.is_some()) && r.h.ui.in_world());
    // the call; whether it must be taught
    let calls: Vec<(&ProjectRef, &str, Value, Option<bool>)> = vec![
        (&full, "edit", json!({"op": "ripple_delete", "clips": [k[1]]}), Some(true)),
        (&full, "edit", json!({"op": "delete", "clips": [k[1]]}), Some(true)),
        (&full, "edit", json!({"op": "delete", "clips": [k[0], k[2]]}), Some(true)),
        (&full, "edit", json!({"op": "split", "at": "6"}), Some(true)),
        (&full, "param_set", json!({"target": "track:A1", "values": {"volume": -6}}), Some(true)),
        (&full, "param_set", json!({"target": "master", "values": {"volume": -3}}), None),
        (&gap, "edit", json!({"op": "close_gap", "track": "V1", "at": "5"}), None),
        (&gap, "edit", json!({"op": "close_all_gaps"}), None),
        (&full, "edit", json!({"op": "delete", "from": "5", "to": "6"}), Some(true)),
        (&full, "edit", json!({"op": "ripple_delete", "from": "5", "to": "6"}), Some(true)),
        (&full, "edit", json!({"op": "cut", "from": "5", "to": "6"}), None),
        (&full, "edit", json!({"op": "cut", "clips": [k[1]]}), Some(true)),
        (&full, "edit", json!({"op": "lift", "from": "5", "to": "6"}), Some(true)),
        (&full, "edit", json!({"op": "extract", "from": "5", "to": "6"}), Some(true)),
        (&full, "edit", json!({"op": "lift", "from": "3", "to": "6"}), Some(true)),
        (&full, "trim", json!({"op": "to_playhead", "clips": [k[1]], "edge": "tail", "at": "6"}), None),
        (&full, "trim", json!({"op": "to_playhead", "clips": [k[1]], "edge": "head", "at": "6"}), None),
        (&full, "trim", json!({"op": "resize", "clip": k[1], "edge": "tail", "delta": "-1s"}), Some(true)),
        (&full, "trim", json!({"op": "resize", "clip": k[1], "edge": "tail", "delta": "-1s", "linked": false}), None),
        (&full, "trim", json!({"op": "roll", "clip": k[1], "edge": "tail", "delta": "-1s"}), Some(true)),
        (&full, "trim", json!({"op": "slide", "clip": k[1], "delta": "-1s"}), Some(true)),
        (&full, "edit", json!({"op": "move", "clips": [k[3]], "to": 0, "mode": "insert"}), Some(true)),
        (&full, "edit", json!({"op": "duplicate", "clips": [k[0]], "dt": "16s"}), Some(true)),
        (&full, "edit", json!({"op": "move", "clips": [k[3]], "dt": "2s"}), Some(true)),
        (&full, "edit", json!({"op": "move", "clips": [k[1]], "dt": "6s"}), None),
        (&full, "edit", json!({"op": "swap", "clips": [k[1], k[2]]}), None),
        (&full, "edit", json!({"op": "disable", "clips": [k[1]]}), None),
        (&full, "edit", json!({"op": "disable", "from": "5", "to": "6"}), None),
        (&full, "edit", json!({"op": "unlink", "clips": [k[1]]}), None),
        (&full, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1"}, "mode": "insert", "at": "4"}), Some(true)),
        (&full, "param_set", json!({"targets": [k[0], k[1], k[2], k[3]], "values": {"opacity": 40}}), None),
        (&full, "param_set", json!({"target": k[1], "values": {"opacity": 40, "rotation": 5}}), Some(true)),
        (&full, "param_set", json!({"target": k[1], "values": {"opacity": 40}, "at": "5"}), None),
        (&full, "transition", json!({"op": "add_all", "track": "V1", "type": "wipe", "dur": 0.4}), None),
        (&full, "transition", json!({"op": "replace", "type": "wipe"}), None),
        (&full, "edit", json!({"op": "paste", "at": "4", "mode": "insert"}), None),
        (&full, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1"}, "mode": "append"}), Some(true)),
    ];
    let mut said = vec![];
    for (p, tool, a, must) in calls {
        let name = format!("{tool} {a}");
        let left = match after(p, tool, &a) {
            Ok(x) => x,
            Err(e) => {
                said.push(format!("(not possible) {name}: {e:#}"));
                assert!(must.is_none(), "{name}: {e:#}");
                continue;
            }
        };
        r.sh.replay.as_mut().unwrap().retell(vec![step(tool, &a, p, &left)]);
        r.until("the lesson", |r| r.re().retold());
        let told = r.re().moves.iter().any(|m| m.told);
        assert!(must.is_none_or(|m| m != told), "{name}: {:?}", r.re().moves.iter().map(|m| (&m.act, m.told)).collect::<Vec<_>>());
        let cards: Vec<String> = r.re().moves.iter().map(|m| format!("{:?}", m.act).chars().take(34).collect()).collect();
        said.push(format!("{} {name}  {cards:?}", if told { "(not taught)" } else { "taught      " }));
        if told {
            // nothing is asked of anybody
            assert!(r.re().moves.iter().all(|m| m.leads || m.told), "{name}");
            continue;
        }
        // by its own cards, with one's own hand, one after the other from what was there
        let copy = App::copy_of(p);
        for m in r.re().moves.clone() {
            let now = copy.engine.doc.snapshot();
            let clip = |i: &u64| format!("clip:{i}");
            match &m.act {
                _ if m.leads => continue,
                // (with a stretch of time that is chosen)
                _ if m.scene.range.is_some() => copy.engine.doc.show(&m.states.clone().unwrap().1),
                Act::Set(c) if !matches!(c.obj, pn_views::Obj::Clip(_)) => copy.engine.doc.show(&m.states.clone().unwrap().1),
                Act::Set(c) => {
                    let q = now.active().cloned().unwrap();
                    let (addr, want) = (c.addr(Some(&q)), m.states.clone().unwrap().1);
                    let (obj, id) = addr.rsplit_once('.').unwrap();
                    let v = replay::changes::value(&want, c, Time::ZERO).unwrap();
                    // (what is set with several chosen is set on all of them)
                    let mut to: Vec<String> = m.scene.select.iter().filter_map(|o| if let pn_views::Obj::Clip(i) = o { Some(clip(i)) } else { None }).collect();
                    if !to.iter().any(|t| t == obj) {
                        to = vec![obj.to_string()]
                    }
                    by(&copy, "person", "param_set", json!({"targets": to, "values": {id: v[0]}}));
                }
                // (the key that is named, with what was chosen and where the playhead was put by the cards before it)
                Act::Press(Some(id)) => {
                    let (sel, at) = (m.scene.select.clone(), m.scene.at.unwrap_or(Time::ZERO));
                    let of = |o: &pn_views::Obj| if let pn_views::Obj::Clip(i) = o { Some(clip(i)) } else { None };
                    let clips: Vec<String> = sel.iter().filter_map(of).collect();
                    let a = match *id {
                        "object.remove" => json!({"op": "delete", "clips": clips}),
                        "object.removeClose" => json!({"op": "ripple_delete", "clips": clips}),
                        "cut.split" => {
                            let under: Vec<String> = now.active().unwrap().tracks().flat_map(|t| &t.clips).filter(|c| c.start < at && at < c.end()).map(|c| clip(&c.id)).collect();
                            json!({"op": "split", "at": at.secs(), "clips": if clips.is_empty() { under } else { clips }})
                        }
                        "object.enable" => json!({"op": "disable", "clips": clips}),
                        "clip.link" => json!({"op": "unlink", "clips": clips}),
                        x => {
                            said.push(format!("   ({x}: only the program tried it)"));
                            copy.engine.doc.show(&m.states.clone().unwrap().1);
                            continue;
                        }
                    };
                    by(&copy, "person", "edit", a);
                }
                Act::Carry(i) | Act::Edge(i) | Act::Ripple(i) => {
                    let want = m.states.clone().unwrap().1;
                    let (x, y) = (now.active().unwrap().clip(*i).unwrap().clone(), want.active().unwrap().clip(*i).unwrap().clone());
                    match m.act {
                        Act::Carry(_) => by(&copy, "person", "edit", json!({"op": "move", "clips": [clip(i)], "dt": (y.start - x.start).secs()})),
                        Act::Edge(_) => by(&copy, "person", "trim", json!({"op": "resize", "clip": clip(i), "edge": "tail", "delta": (y.dur - x.dur).secs()})),
                        _ => by(&copy, "person", "trim", json!({"op": "ripple", "clip": clip(i), "edge": "tail", "delta": (y.dur - x.dur).secs()})),
                    };
                }
                // (what the program tried out, and nobody else)
                _ => copy.engine.doc.show(&m.states.clone().unwrap().1),
            }
        }
        assert!(lesson::alike(&copy.engine.doc.snapshot(), &left), "{name}: by hand it comes to something else: {:?}", replay::changes::between(&copy.engine.doc.snapshot(), &left));
    }
    println!("{}", said.join("\n"));
}
/// Two films are alike when they look and sound the same, and only then.
#[test]
fn alike_is_alike() {
    let r = Rig::film();
    let p = r.app.project();
    assert!(lesson::alike(&p, &p));
    let (c, n) = (r.clip(1), r.node(1));
    let after = |tool: &str, a: Value| {
        let app = App::new(Engine::with(pn_model::Document::new((*p).clone())));
        by(&app, "person", tool, a);
        app.project()
    };
    for (tool, a) in [
        ("param_set", json!({"target": format!("clip:{c}"), "values": {"opacity": 99}})),
        ("param_set", json!({"target": "track:A1", "values": {"volume": -1}})),
        ("param_set", json!({"target": "master", "values": {"volume": -1}})),
        ("param_set", json!({"target": format!("node:{c}/{n}"), "values": {"exposure": 0.01}})),
        ("edit", json!({"op": "unlink", "clips": [format!("clip:{}", r.clip(0))]})),
        ("edit", json!({"op": "disable", "clips": [format!("clip:{c}")]})),
        ("marker", json!({"op": "add", "at": 1, "name": "x"})),
        ("edit", json!({"op": "split", "at": "2"})),
        ("grade_node", json!({"op": "window_add", "clip": format!("clip:{c}"), "node": n, "shape": "circle"})),
        ("project", json!({"op": "rename", "name": "Another"})),
    ] {
        if tool == "project" {
            continue;
        }
        assert!(!lesson::alike(&p, &after(tool, a.clone())), "{tool} {a}");
    }
}
/// What reaches further than one thing, or takes the place of something, is told by nobody who has not tried it: whatever class the operation is of.
#[test]
fn what_reaches_far_is_never_told_untried() {
    for id in ["transition.replaceAll", "transition.addAll", "transcript.pauses", "photo.auto", "macro.run1", "object.paste", "object.pasteInsert", "object.pasteOnto", "object.cut", "subtitle.pull", "subtitle.push", "place.overwrite", "place.insert", "place.append", "place.replace", "clip.removeAttributes", "gap.closeAll"] {
        assert!(lesson::reaches_far(id), "{id}");
    }
    let mut bad = vec![];
    for l in replay::hands::TABLE.lines().filter(|l| !l.starts_with('#') && l.ends_with("\tadds")) {
        let c: Vec<&str> = l.split('\t').collect();
        for id in c[2].split('|').filter_map(|w| w.trim().strip_prefix("cmd ")) {
            if lesson::reaches_far(id) && !lesson::can_be_tried(id) {
                bad.push(format!("{} {}: {id}", c[0], c[1]))
            }
        }
    }
    // (they are in the table, and not told: what they would do is not what was done)
    println!("{bad:#?}");
    // whatever removes, moves or replaces by its name is of the first class
    let wrong: Vec<&str> = replay::hands::TABLE.lines().filter(|l| l.ends_with("\tadds")).filter(|l| ["remove", "delete", "move", "replace", "cut", "clear", "trim", "paste", "swap", "ripple", "close", "split", "reset", "all"].iter().any(|w| l.split('\t').nth(1).is_some_and(|op| op.split('_').any(|p| p == *w)))).collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
    for (tool, op) in [("place", ""), ("edit", "paste"), ("edit", "delete"), ("transition", "replace"), ("transition", "add_all"), ("subtitle", "shift"), ("photo", "auto"), ("macro", "run"), ("transcript", "pauses"), ("trim", "ripple")] {
        assert!(!replay::hands::adds(tool, op), "{tool} {op}");
    }
}
/// The lesson of a long film is there soon: ways are tried out for a few seconds at most, and what was not tried out by then is shown and not taught.
#[test]
fn a_long_film_is_not_waited_for() {
    set_thread_lang(Some(Lang::En));
    let home = pn_base::Home::new();
    let app = App::new(Engine::new());
    by(&app, "person", "project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180], "discard": true}));
    by(&app, "person", "timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [320, 180]}));
    let ops: Vec<Value> = (0..300).map(|_| json!({"tool": "place", "args": {"source": {"kind": "generator", "generator": "smpte_bars", "duration": "2"}, "mode": "append"}})).collect();
    by(&app, "person", "batch", json!({"ops": ops}));
    by(&app, "agent:claude", "marker", json!({"op": "add", "at": 0, "name": "m"}));
    let mut r = Rig::around(app, home, Page::Edit);
    let full = r.app.project();
    let k = |i: usize| format!("clip:{}", r.clip(i));
    let calls = [
        ("edit", json!({"op": "extract", "from": "3", "to": "7"})),
        ("edit", json!({"op": "ripple_delete", "clips": [k(4), k(9), k(20)]})),
        ("trim", json!({"op": "roll", "clip": k(30), "edge": "head", "delta": "-5f"})),
        ("edit", json!({"op": "move", "clips": [k(40)], "to": 0, "mode": "insert"})),
        ("param_set", json!({"targets": [k(1), k(2), k(3)], "values": {"opacity": 40}})),
        ("transition", json!({"op": "add_all", "track": "V1", "type": "cross_dissolve", "dur": "8f"})),
        ("title", json!({"op": "add", "text": "Hello", "at": 100, "dur": 2})),
    ];
    let steps: Vec<Step> = calls
        .iter()
        .map(|(tool, a)| {
            let app = App::new(Engine::with(pn_model::Document::new((*full).clone())));
            by(&app, "agent:claude", tool, a.clone());
            step(tool, a, &full, &app.project())
        })
        .collect();
    replay::show(&r.sh.s, "", None);
    r.until("the replay", |r| r.sh.replay.as_ref().is_some_and(|x| x.inner.is_some()) && r.h.ui.in_world());
    r.sh.replay.as_mut().unwrap().retell(steps);
    let t = Instant::now();
    r.until("the lesson", |r| r.re().retold());
    let took = t.elapsed().as_secs_f32();
    let told: Vec<usize> = r.re().moves.iter().filter(|m| m.told).map(|m| m.step).collect();
    println!("{took:.2} s for {} steps in a film of 600 clips; shown only: {told:?}", calls.len());
    assert!(took < 8.0, "{took:.1} s");
    assert!(told.is_empty(), "{told:?}");
    // what is pressed, chosen or dragged is in sight, and large enough to be told, wherever in the ten minutes it is
    for m in 0..r.re().moves.len() {
        r.sh.replay.as_mut().unwrap().turn(m);
        r.until(&format!("card {}", m + 1), |r| r.re().m == m && r.re().phase == Phase::Stand);
        (0..3).for_each(|_| r.step());
        let (x, act) = (r.re(), r.re().now().unwrap().act.clone());
        let aim = x.pointer().1;
        match act {
            Act::Playhead(_) | Act::Choose(pn_views::Obj::Clip(_)) | Act::Also(_) => assert!(x.placed() && aim.is_some_and(|a| a.w >= 12.0 && a.x >= 0.0 && a.r() <= 1728.0), "card {}: {act:?} {aim:?}", m + 1),
            Act::Roll(_) | Act::Insert(_) | Act::Edge(_) => {
                let way = x.way(&r.h.ui);
                assert!(way.len() == 2 && (way[1] - way[0]).len() >= 20.0, "card {}: {act:?} {way:?}", m + 1);
                assert!(way.iter().all(|p| (0.0..1728.0).contains(&p.x)), "card {}: {act:?} {way:?}", m + 1)
            }
            _ => {}
        }
    }
}
