//! Timeline tabs (6.12) by hand: opened, switched, closed, moved, duplicated, copied between.
use pn_base::{FrameRate, Id, Time};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Event, Flags, Headless, MouseButton, Role, Ui, vec2};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::time::Duration;

const R: FrameRate = FrameRate::new(25, 1);
struct Rig {
    sh: Shell,
    h: Headless,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Rig {
    /// Three timelines of a generated clip each; the first is shown, as a project shows it that was just opened.
    fn new() -> (Rig, [Id; 3]) {
        set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        let call = |t: &str, a: Value| app.call(&Ctx::none(), t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}")).json;
        call("project", json!({"op": "new", "name": "film", "discard": true}));
        for (n, s) in [("Alpha", "10"), ("Beta", "20"), ("Gamma", "30")] {
            call("timeline", json!({"op": "create", "name": n, "rate": "25", "size": [320, 180]}));
            call("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": s}, "mode": "append"}));
        }
        let p = app.project();
        let id = |n: &str| p.sequences.values().find(|s| s.name == n).unwrap().id;
        let ids = [id("Alpha"), id("Beta"), id("Gamma")];
        call("timeline", json!({"op": "activate", "timeline": format!("timeline:{}", ids[0])}));
        let mut sh = Shell::new(app);
        sh.s.page = Page::Edit;
        let mut r = Rig { sh, h: Headless::new(1728.0, 1117.0, 1.0), _home };
        r.settle();
        (r, ids)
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
        let Rig { sh, h, .. } = self;
        h.settle(0.6, &mut |ui: &mut Ui| sh.ui(ui));
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", h.dump())
        }
        self.settle();
    }
    fn p(&self) -> ProjectRef {
        self.sh.s.app.project()
    }
    fn shown(&self) -> Id {
        self.p().active_sequence
    }
    /// Timelines that have a tab, from left to right; the marked one.
    fn tabs(&self) -> (Vec<Id>, Option<Id>) {
        let mut v: Vec<_> = self.h.tree().nodes.iter().filter(|n| n.role == Role::Tab && n.path.contains("/tabs/timeline:")).collect();
        v.sort_by(|a, b| a.rect.x.total_cmp(&b.rect.x));
        let id = |n: &pn_ui::prelude::Node| pn_commands::parse_id(n.path.rsplit('/').next().unwrap()).unwrap();
        (v.iter().map(|n| id(n)).collect(), v.iter().find(|n| n.flags.has(Flags::SELECTED)).map(|n| id(n)))
    }
    fn mid(&self, id: Id) -> (f32, f32) {
        let n = self.h.tree().nodes.iter().find(|n| n.role == Role::Tab && n.path.ends_with(&format!("/tabs/timeline:{id}"))).unwrap_or_else(|| panic!("no tab of {id}\n{}", self.h.dump()));
        (n.rect.cx() - 8.0, n.rect.cy())
    }
    #[track_caller]
    fn click(&mut self, id: Id) {
        let (x, y) = self.mid(id);
        self.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}"));
    }
    fn press(&mut self, id: Id, button: MouseButton) {
        let (x, y) = self.mid(id);
        self.h.mouse_move(x, y);
        self.step();
        self.h.event(Event::MouseDown { pos: vec2(x, y), button, clicks: 1 });
        self.step();
        self.h.event(Event::MouseUp { pos: vec2(x, y), button });
        self.settle();
    }
    /// The list of the top bar, where every timeline can be opened.
    #[track_caller]
    fn open(&mut self, name: &str) {
        self.run("click top/timelines");
        let row = self.h.tree().nodes.iter().find(|n| n.path.contains("popup") && n.label == name).unwrap_or_else(|| panic!("no {name}\n{}", self.h.dump())).path.clone();
        self.run(&format!("click {row}"));
    }
}
#[test]
fn a_timeline_that_is_opened_has_a_tab_beside_the_one_that_was_shown() {
    let (mut r, [a, b, c]) = Rig::new();
    assert!(r.tabs().0.is_empty(), "one timeline needs no row");
    r.open("Gamma");
    assert_eq!((r.shown(), r.tabs()), (c, (vec![a, c], Some(c))));
    // from the first again: beside it, before the other
    r.click(a);
    assert_eq!((r.shown(), r.tabs()), (a, (vec![a, c], Some(a))));
    r.open("Beta");
    assert_eq!((r.shown(), r.tabs()), (b, (vec![a, b, c], Some(b))));
    // one that has a tab gets no second one; its card opens it too
    r.run("dblclick pool/grid/rows/0/0/Alpha");
    assert_eq!((r.shown(), r.tabs()), (a, (vec![a, b, c], Some(a))));
    // a new one
    r.run("command timeline.new");
    let (v, on) = r.tabs();
    assert!(v.len() == 4 && v[0] == a && on == Some(v[1]) && r.shown() == v[1], "{v:?} {on:?}");
    r.run("key escape\ncommand edit.undo");
    assert_eq!(r.tabs().0, [a, b, c], "a timeline that is not there has none");
}
#[test]
fn every_tab_keeps_its_place_zoom_and_playhead() {
    let (mut r, [a, _, c]) = Rig::new();
    r.open("Gamma");
    let set = |r: &mut Rig, scale: f64, origin: i64, at: i64| {
        (r.sh.s.tl.scale, r.sh.s.tl.origin) = (scale, R.from_frame(origin));
        r.sh.s.playback().seek(R.from_frame(at), false);
        r.settle();
    };
    let view = |r: &Rig| (r.sh.s.tl.scale, r.sh.s.tl.origin, r.sh.s.playback().position());
    set(&mut r, 90.0, 400, 450);
    let there = view(&r);
    r.click(a);
    set(&mut r, 140.0, 50, 75);
    let here = view(&r);
    assert!(there.2 == R.from_frame(450) && here.2 == R.from_frame(75) && there.0 != here.0, "{there:?} {here:?}");
    for _ in 0..2 {
        r.click(c);
        assert_eq!(view(&r), there);
        r.click(a);
        assert_eq!(view(&r), here);
    }
    // what is selected is of one timeline
    let clip = r.p().active().unwrap().video[0].clips[0].id;
    r.sh.s.click(Obj::Clip(clip), None);
    r.settle();
    r.click(c);
    assert!(!r.sh.s.sel.to_vec().contains(&Obj::Clip(clip)), "{:?}", r.sh.s.sel.to_vec());
}
#[test]
fn a_tab_is_closed_by_its_cross_the_middle_button_and_the_key() {
    let (mut r, [a, b, c]) = Rig::new();
    r.open("Beta");
    r.open("Gamma");
    assert_eq!(r.tabs(), (vec![a, b, c], Some(c)));
    let before = r.p();
    let there = |r: &Rig| r.p().sequences == before.sequences;
    // the cross of one that is not shown: what is shown stays
    let (x, y) = r.mid(a);
    r.run(&format!("mouse {x} {y}"));
    r.run(&format!("click tabs/timeline:{a}.close"));
    assert_eq!((r.tabs(), r.shown(), there(&r)), ((vec![b, c], Some(c)), c, true));
    // of the one that is shown: its neighbour is
    r.run(&format!("click tabs/timeline:{c}.close"));
    assert_eq!((r.tabs().0.len(), r.shown(), there(&r)), (0, b, true), "one is left: no row");
    // the last one cannot be closed, and the key says so
    r.run("key cmd+w");
    assert_eq!((r.shown(), there(&r)), (b, true));
    assert!(r.h.ui.hint().contains("the only"), "{:?}", r.h.ui.hint());
    r.open("Gamma");
    r.open("Alpha");
    assert_eq!(r.tabs(), (vec![b, c, a], Some(a)));
    r.press(c, MouseButton::Middle);
    assert_eq!((r.tabs(), there(&r)), ((vec![b, a], Some(a)), true));
    r.open("Gamma");
    assert_eq!(r.tabs(), (vec![b, a, c], Some(c)));
    r.click(a);
    r.run("key cmd+w");
    assert_eq!((r.tabs(), r.shown(), there(&r)), ((vec![b, c], Some(c)), c, true), "{:?}", r.h.ui.hint());
}
#[test]
fn a_tab_is_moved_by_hand() {
    let (mut r, [a, b, c]) = Rig::new();
    r.open("Beta");
    r.open("Gamma");
    let (x, y) = r.mid(a);
    let (z, _) = r.mid(c);
    r.run(&format!("mouse {x} {y}\ndown {x} {y}\nmouse {} {y}\nmouse {} {y}\nmouse {} {y}\nup {} {y}", (x + z) / 2.0, z, z + 30.0, z + 30.0));
    assert_eq!(r.tabs().0, [b, c, a]);
    assert_eq!(r.shown(), a, "a press shows it");
}
/// Its menu is the menu of the timeline; a duplicate is the original modulo ids, and has a tab when it is opened.
#[test]
fn a_tab_has_the_menu_of_its_timeline() {
    let (mut r, [a, b, _]) = Rig::new();
    r.open("Beta");
    r.press(a, MouseButton::Right);
    assert_eq!(r.shown(), a, "what the menu is of is shown");
    let entry = |r: &Rig, id: &str| r.h.tree().nodes.iter().find(|n| n.path.contains("popup") && n.command == id).map(|n| n.path.clone());
    for id in ["object.duplicate", "object.edit", "object.remove", "tab.close", "timeline.settings"] {
        assert!(entry(&r, id).is_some(), "{id}\n{}", r.h.dump());
    }
    let path = entry(&r, "object.duplicate").unwrap();
    r.run(&format!("click {path}"));
    let p = r.p();
    let copy = p.sequences.values().find(|s| ![a, b].contains(&s.id) && s.name == "Alpha 2").unwrap_or_else(|| panic!("{:?}", p.sequences.values().map(|s| s.name.clone()).collect::<Vec<_>>())).clone();
    let of = |i: Id| {
        let q = p.seq(i).unwrap();
        (q.rate, q.width, q.height, q.tracks().map(|t| (t.kind, t.clips.iter().map(|c| (c.start, c.dur, c.generator.clone(), c.gen_params.clone())).collect::<Vec<_>>())).collect::<Vec<_>>())
    };
    assert_eq!(of(copy.id), of(a));
    let ids = |i: Id| p.seq(i).unwrap().tracks().flat_map(|t| t.clips.iter().map(|c| c.id).chain([t.id])).collect::<std::collections::BTreeSet<Id>>();
    assert!(ids(copy.id).is_disjoint(&ids(a)));
    r.open(&copy.name);
    assert_eq!(r.tabs(), (vec![a, copy.id, b], Some(copy.id)));
    // by its menu it is closed
    r.press(b, MouseButton::Right);
    let path = entry(&r, "tab.close").unwrap();
    r.run(&format!("click {path}"));
    assert_eq!(r.tabs().0, [a, copy.id]);
}
#[test]
fn a_clip_is_copied_from_one_tab_into_another() {
    let (mut r, [a, _, c]) = Rig::new();
    let clip = r.p().seq(a).unwrap().video[0].clips[0].clone();
    r.sh.s.click(Obj::Clip(clip.id), None);
    r.settle();
    r.run("key cmd+c");
    r.open("Gamma");
    r.sh.s.playback().seek(R.from_frame(800), false);
    r.settle();
    r.run("key cmd+v");
    let p = r.p();
    let now: Vec<(Time, Time, String)> = p.seq(c).unwrap().video.iter().flat_map(|t| t.clips.iter().map(|x| (x.start, x.dur, x.generator.clone()))).collect();
    assert!(now.len() == 2 && now.contains(&(R.from_frame(800), clip.dur, clip.generator.clone())), "{now:?}");
    assert_eq!(p.seq(a).unwrap().video[0].clips.len(), 1);
    // and by hand to the other one, where it was
    r.run("command edit.undo");
    assert_eq!(r.p().seq(c).unwrap().video[0].clips.len(), 1);
}
/// Another project has its own.
#[test]
fn tabs_are_of_a_project() {
    let (mut r, [a, _, c]) = Rig::new();
    r.open("Gamma");
    assert_eq!(r.tabs().0, [a, c]);
    r.sh.s.app.call(&Ctx::none(), "project", json!({"op": "new", "name": "next", "discard": true})).unwrap();
    r.settle();
    assert!(r.tabs().0.is_empty());
    r.sh.s.app.call(&Ctx::none(), "timeline", json!({"op": "create", "name": "One", "rate": "25", "size": [320, 180]})).unwrap();
    r.settle();
    assert_eq!(r.tabs().0.len(), 0, "{:?}", r.tabs());
}
