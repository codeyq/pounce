//! Items of the cutting room in the window: places that are locked, tracks in order, changes taken over, roles, the options of the timeline, the pace, what is drawn on
//! markers, fields of one's own and lists of metadata.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;

type Id = pn_base::Id;
const R: FrameRate = FrameRate::new(25, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
fn item(p: &mut Project, name: &str, code: i64) -> Id {
    let d = f(4000);
    let info = MediaInfo { duration: d, start_tc: Some(900_000 + code), tc_rate: Some(R), video: vec![VideoStream { codec: "h264".into(), rate: R, duration: d, width: 1920, height: 1080, frames: 4000, par: 1.0, ..Default::default() }], ..Default::default() };
    p.add_media(MediaItem { name: name.into(), path: format!("/nowhere/{name}"), info, offline: true, ..Default::default() })
}
/// V1: a [0, 50) b [50, 100) c [150, 1150) of one recording; V2 one of another [20, 40) (a generator); V3 empty; A1 empty.
struct Rig {
    sh: Shell,
    h: Headless,
    m: [Id; 2],
    v: [Id; 3],
    top: Id,
    s: Id,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Rig {
    fn new() -> Rig {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let mut p = Project { name: "T".into(), next_id: 1000, ..Default::default() };
        let m = [item(&mut p, "one.mov", 0), item(&mut p, "two.mov", 100)];
        let mut v = [0; 3];
        let mut clips = vec![];
        for (i, (at, d, src)) in [(0, 50, 100), (50, 50, 300), (150, 1000, 500)].into_iter().enumerate() {
            let c = Clip { id: p.new_id(), media: m[0], name: format!("c{i}"), start: f(at), dur: f(d), src_in: f(src), ..Default::default() };
            v[i] = c.id;
            clips.push(Arc::new(c));
        }
        let t = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), name: "top".into(), start: f(20), dur: f(20), ..Default::default() };
        let top = t.id;
        let track = |p: &mut Project, kind, clips| Arc::new(Track { id: p.new_id(), kind, clips, ..Default::default() });
        let video = vec![track(&mut p, TrackKind::Video, clips), track(&mut p, TrackKind::Video, vec![]), track(&mut p, TrackKind::Video, vec![Arc::new(t)])];
        let audio = vec![track(&mut p, TrackKind::Audio, vec![])];
        let s = p.add_sequence(Sequence { name: "EP01".into(), rate: R, width: 1920, height: 1080, video, audio, ..Default::default() });
        p.active_sequence = s;
        let e = Engine::with(Document::new(p));
        e.sound.set_silent();
        let mut sh = Shell::new(App::new(e));
        sh.s.page = Page::Edit;
        let mut h = Headless::new(2600.0, 1600.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, m, v, top, s, _home };
        r.settle();
        r
    }
    fn frames(&mut self, n: usize) {
        let Rig { sh, h, .. } = self;
        for _ in 0..n {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    fn settle(&mut self) {
        self.frames(4);
        let Rig { sh, h, .. } = self;
        h.settle(0.5, &mut |ui: &mut Ui| sh.ui(ui));
    }
    #[track_caller]
    fn go(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.dump()));
        self.frames(2);
    }
    fn cmd(&mut self, id: &str) {
        self.h.ui.run(id);
        self.settle();
    }
    fn select(&mut self, ids: &[Id]) {
        self.sh.s.sel.clear();
        ids.iter().for_each(|i| self.sh.s.sel.add(Obj::Clip(*i)));
        self.sh.s.hold();
        self.settle();
    }
    fn at(&mut self, n: i64) {
        self.sh.s.place_playhead(f(n), false);
        self.settle();
    }
    fn head(&self) -> i64 {
        R.to_frame(self.sh.s.app.engine.playback.position())
    }
    fn p(&self) -> ProjectRef {
        self.sh.s.app.engine.doc.snapshot()
    }
    fn seq(&self) -> SequenceRef {
        self.p().active().unwrap().clone()
    }
    fn clip(&self, id: Id) -> ClipRef {
        self.seq().clip(id).cloned().unwrap_or_else(|| panic!("clip {id} is gone"))
    }
    #[track_caller]
    fn call(&mut self, tool: &str, a: Value) -> Value {
        let o = self.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        self.settle();
        o
    }
    /// A setting, as the window of the settings sets it.
    #[track_caller]
    fn set(&mut self, key: &str, v: Value) {
        let mut p = self.sh.s.prefs.clone();
        p.set(key, &v).unwrap_or_else(|e| panic!("{key} {v}: {e}"));
        self.sh.s.set_prefs(p);
        self.settle();
    }
    fn undo(&mut self) {
        self.sh.s.app.engine.doc.undo();
        self.settle();
    }
    /// One step of the history with the command's name; what was before.
    #[track_caller]
    fn once(&mut self, id: &str) -> ProjectRef {
        let before = self.p();
        self.cmd(id);
        let after = self.p();
        assert!(*after != *before, "{id} did nothing: {:?} {:?}", self.said(), self.why(id));
        self.sh.s.app.engine.doc.undo();
        assert!(*self.p() == *before, "{id} is more than one step");
        self.sh.s.app.engine.doc.redo();
        self.settle();
        let name = pn_views::registry::CMDS.iter().find(|d| d.id == id).unwrap().en;
        let last = pn_views::history::step_name(self.sh.s.app.engine.doc.history().last().unwrap());
        assert!(last.starts_with(name), "{id} is called '{last}'");
        before
    }
    fn said(&self) -> String {
        self.h.ui.said().map(|s| s.0.to_string()).unwrap_or_default()
    }
    /// Pictures for people: `POUNCE_SHOTS=directory`.
    fn shot(&mut self, name: &str) {
        if let Ok(d) = std::env::var("POUNCE_SHOTS") {
            self.h.save_png(format!("{d}/b_edit-{name}.png")).unwrap();
        }
    }
    /// What is said anywhere in the window.
    fn told(&self) -> String {
        format!("{} {}", self.said(), self.h.dump())
    }
    fn why(&self, id: &str) -> String {
        self.h.ui.cmds.reason(id).unwrap_or_default().to_string()
    }
    fn on(&self, id: &str) -> bool {
        self.h.ui.cmds.is_on(id)
    }
    fn node(&self, path: &str) -> Rect {
        self.h.tree().find(path).unwrap_or_else(|| panic!("no {path} in\n{}", self.h.dump())).rect
    }
    fn has(&self, path: &str) -> bool {
        self.h.tree().find(path).is_some()
    }
}
/// edit-position-lock: a command of a track and of the timeline; what is locked cannot be moved, trimmed or taken away and says why, and can be graded.
#[test]
fn places_are_locked_by_command() {
    for id in ["track.positionLock", "timeline.positionLock"] {
        let mut r = Rig::new();
        r.select(&[r.v[0]]);
        if id.starts_with("track") {
            let t = r.seq().video[0].id;
            r.sh.s.sel.replace(Obj::Track(t));
            r.settle();
        }
        r.once(id);
        assert!(r.on(id) && r.seq().holds(&r.seq().video[0]), "{id}");
        r.shot(id);
        r.select(&[r.v[0]]);
        let was = r.p();
        for verb in ["object.remove", "object.nudgeForward", "object.removeClose"] {
            if r.h.ui.cmds.get(verb).is_none() {
                continue;
            }
            r.cmd(verb);
            assert!(*r.p() == *was, "{id}: {verb}");
        }
        // by hand: the edge and the clip stay, and it is said why
        let c = r.node(&format!("edit/timeline/tracks/clip.{}", r.v[0]));
        let y = c.b() - 6.0;
        r.go(&format!("mouse {} {y}\ndown {} {y}\nmouse {} {y}\nwait 0.1", c.cx(), c.cx(), c.cx() + 60.0));
        let hint = r.h.dump();
        r.go(&format!("up {} {y}", c.cx() + 60.0));
        assert!(*r.p() == *was, "{id}: dragged");
        assert!(hint.contains("osition") || r.said().contains("osition"), "{id}: {:?}", r.said());
        // its colours and levels are changed as ever
        r.call("param_set", json!({"target": format!("clip:{}", r.v[0]), "values": {"opacity": 50}}));
        assert!(*r.p() != *was);
        r.undo();
        // and again: free
        if id.starts_with("track") {
            let t = r.seq().video[0].id;
            r.sh.s.sel.replace(Obj::Track(t));
            r.settle();
        }
        r.cmd(id);
        assert!(!r.on(id) && !r.seq().holds(&r.seq().video[0]), "{id}");
        r.select(&[r.v[0]]);
        r.cmd("object.remove");
        assert!(r.seq().clip(r.v[0]).is_none(), "{id}: {}", r.said());
    }
}
/// edit-cleanup-tracks: one command for each, one step; where there is nothing to do it says so.
#[test]
fn tracks_are_put_in_order() {
    let mut r = Rig::new();
    let top = r.top;
    let track = |r: &Rig| r.seq().find(top).unwrap().1;
    assert_eq!(r.seq().video.iter().position(|t| t.clips.iter().any(|c| c.id == top)), Some(2));
    r.once("tracks.lowest");
    assert_eq!(r.seq().video.iter().position(|t| t.clips.iter().any(|c| c.id == top)), Some(1), "it lies over a clip of V1");
    r.undo();
    r.once("tracks.removeEmpty");
    assert_eq!((r.seq().video.len(), r.seq().audio.len()), (2, 1), "one track of sound stays");
    r.cmd("tracks.lowest");
    assert!(r.told().contains("in order"), "{}", r.told());
    // of several chosen clips only these
    r.undo();
    r.select(&[r.v[0], r.v[1]]);
    let was = r.p();
    r.cmd("tracks.compact");
    assert!(*r.p() == *was, "the chosen ones lie low already");
    let _ = track;
}
/// edit-compare: the rows of the Index have what they would make, one row is taken over by its button and all by one; a state of the timeline is in the list.
#[test]
fn changes_are_taken_over_in_the_index() {
    let mut r = Rig::new();
    r.call("snapshot", json!({"op": "add", "name": "first"}));
    let s = r.s;
    r.call("timeline", json!({"op": "duplicate", "timeline": format!("timeline:{s}"), "name": "EP01 v2"}));
    let copy = r.p().sequences.values().find(|q| q.name == "EP01 v2").map(|q| q.clone()).unwrap();
    r.call("timeline", json!({"op": "activate", "timeline": format!("timeline:{}", copy.id)}));
    let v: Vec<Id> = copy.video[0].clips.iter().map(|c| c.id).collect();
    r.call("trim", json!({"op": "resize", "clip": format!("clip:{}", v[0]), "edge": "tail", "delta": "-10f"}));
    r.call("edit", json!({"op": "delete", "clips": [format!("clip:{}", v[1])]}));
    r.call("marker", json!({"op": "add", "at": "30f", "name": "here"}));
    r.call("timeline", json!({"op": "activate", "timeline": format!("timeline:{s}")}));
    let mut list = pn_views::browser::versus::Versus::default();
    let area = pn_base::rect(0.0, 0.0, 600.0, 700.0);
    let mut go = |r: &mut Rig, script: &str| {
        let Rig { sh, h, .. } = r;
        h.run(script, &mut |ui: &mut Ui| {
            sh.s.begin_frame();
            let q = sh.s.seq().cloned().unwrap();
            list.ui(ui, &mut sh.s, area, &q, "");
            sh.s.end_frame();
        })
        .unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.dump()));
        h.dump()
    };
    let rows = |d: &str| d.lines().filter(|l| l.contains("row.") && !l.contains("take")).count();
    let d = go(&mut r, "wait 0.05");
    assert!(d.contains("trimmed") && d.contains("added") && d.contains("Marker"), "{d}");
    let was = rows(&d);
    assert_eq!(was, 3, "{d}");
    // one of them
    let before = r.p();
    go(&mut r, "hover row.0\nwait 0.05\nclick take.0\nwait 0.1");
    let d = go(&mut r, "wait 0.05");
    assert!(*r.p() != *before, "{d}");
    assert_eq!(rows(&d), was - 1, "{d}");
    r.sh.s.app.engine.doc.undo();
    assert!(*r.p() == *before, "one step");
    // all of them
    go(&mut r, "wait 0.05\nclick take_all\nwait 0.1");
    let d = go(&mut r, "wait 0.05");
    assert!(d.contains("No differences"), "{d}");
    let q = r.seq();
    assert_eq!((q.video[0].clips.len(), q.markers.len(), q.video[0].clips[0].dur), (2, 1, f(40)));
    // an older state is in the list
    go(&mut r, "click with\nwait 0.2");
    let d = go(&mut r, "wait 0.05");
    assert!(d.contains("EP01 · first"), "{d}");
}
/// edit-roles: given by command, seen on it, chosen and heard alone by it, and the clips have its colour where the setting says so.
#[test]
fn roles_by_command() {
    let mut r = Rig::new();
    r.select(&[r.v[0]]);
    assert!(r.why("role.select").contains("no role"), "{}", r.why("role.select"));
    r.once("role.dialogue");
    assert_eq!((r.clip(r.v[0]).role.as_str(), r.on("role.dialogue"), r.on("role.music")), ("dialogue", true, false));
    r.select(&[r.v[2]]);
    r.cmd("role.dialogue");
    r.select(&[r.v[0]]);
    r.cmd("role.select");
    let mut sel: Vec<Id> = r.sh.s.sel.iter().filter_map(|o| if let Obj::Clip(c) = o { Some(*c) } else { None }).collect();
    sel.sort();
    assert_eq!(sel, [r.v[0], r.v[2]]);
    r.cmd("role.solo");
    assert!(r.on("role.solo") && [r.v[0], r.v[2]].iter().all(|c| r.sh.s.solo.contains(&Obj::Clip(*c))) && !r.sh.s.solo.contains(&Obj::Clip(r.v[1])));
    r.cmd("role.solo");
    assert!(!r.on("role.solo") && r.sh.s.solo.is_empty());
    r.once("role.none");
    assert_eq!((r.clip(r.v[0]).role.as_str(), r.clip(r.v[2]).role.as_str()), ("", ""));
}
/// fast-close-up: the command is there for a clip under the playhead, and says what it needs.
#[test]
fn a_close_up_needs_a_shot() {
    let mut r = Rig::new();
    r.select(&[r.v[2]]);
    r.at(10);
    assert!(r.why("clip.closeUp").contains("not in this clip"), "{}", r.why("clip.closeUp"));
    r.at(160);
    assert_eq!(r.why("clip.closeUp"), "");
}
/// edit-fixed-playhead-misc: what is scrolled and zoomed goes as the settings say.
#[test]
fn the_timeline_goes_as_it_is_set() {
    let mut r = Rig::new();
    let lane = r.node("edit/timeline/list");
    let look = |r: &mut Rig, origin: i64, head: i64| {
        r.sh.s.place_playhead(f(head), false);
        r.frames(2);
        r.sh.s.tl.scale = 2.0 * R.fps();
        r.sh.s.tl.origin = f(origin);
        r.frames(3);
    };
    let origin = |r: &Rig| r.sh.s.tl.origin.0 as f64 / R.frame_dur().0 as f64;
    let (x, y) = (lane.x + lane.w * 0.7, lane.y + 40.0);
    let scroll = |r: &mut Rig, dx: f32, dy: f32| r.go(&format!("mouse {x} {y}\nscroll edit/timeline/ruler {dx} {dy}"));
    // as it is without being set: along, and zooming about the pointer
    look(&mut r, 100, 400);
    scroll(&mut r, -100.0, 0.0);
    let moved = origin(&r) - 100.0;
    assert!(moved > 30.0 && r.head() == 400, "{moved}");
    // the playhead stays in the middle: what is scrolled is the time under it, by as much
    r.set("timeline.fixed_playhead", json!(true));
    look(&mut r, 300, 800);
    r.frames(6);
    let mid = |r: &Rig| origin(r) + lane.w as f64 / 2.0 / (r.sh.s.tl.scale / R.fps());
    assert!((mid(&r) - 800.0).abs() < 2.0, "{}", mid(&r));
    scroll(&mut r, -100.0, 0.0);
    r.frames(6);
    assert!((r.head() as f64 - 800.0 - moved).abs() < 2.0, "{} for {moved}", r.head());
    assert!((mid(&r) - r.head() as f64).abs() < 2.0, "{} {}", mid(&r), r.head());
    // also where the timeline begins
    look(&mut r, 0, 300);
    r.frames(6);
    scroll(&mut r, 100.0, 0.0);
    r.frames(6);
    assert!((r.head() as f64 - 300.0 + moved).abs() < 2.0, "{} for {moved}", r.head());
    r.at(600);
    r.frames(6);
    assert!((mid(&r) - 600.0).abs() < 2.0, "wherever it is put: {}", mid(&r));
    r.set("timeline.fixed_playhead", json!(false));
    // zoom about the pointer or the playhead
    for (how, about) in [("pointer", false), ("playhead", true)] {
        let x = lane.cx();
        r.set("timeline.zoom", json!(how));
        look(&mut r, 100, 200);
        let ppf = |r: &Rig| r.sh.s.tl.scale / R.fps();
        let screen = |r: &Rig, t: f64| lane.x as f64 + (t - origin(r)) * ppf(r);
        let under = origin(&r) + (x - lane.x) as f64 / ppf(&r);
        let (head0, under0) = (screen(&r, 200.0), screen(&r, under));
        r.go(&format!("mouse {x} {y}\npinch edit/timeline/ruler 0.4"));
        r.frames(30);
        assert!(ppf(&r) > 2.2, "{how}: {}", ppf(&r));
        let (head1, under1) = (screen(&r, 200.0), screen(&r, under));
        assert_eq!(((head1 - head0).abs() < 1.5, (under1 - under0).abs() < 1.5), (about, !about), "{how}: {head0} {head1}, {under0} {under1}");
    }
    r.set("timeline.zoom", json!("pointer"));
    // along and across at once, or the greater of the two alone
    let s = r.s;
    let tall = |p: &mut Project| {
        p.seq_mut(s)?.video.iter_mut().for_each(|t| Arc::make_mut(t).height = 500.0);
        Ok(())
    };
    r.sh.s.app.engine.doc.edit("tall", "", tall).unwrap();
    r.settle();
    for (how, by, along, across) in [("both", (-100, 60), true, true), ("one", (-100, 60), true, false), ("one", (-40, 100), false, true)] {
        r.set("timeline.scroll", json!(how));
        look(&mut r, 100, 200);
        r.sh.s.tl.scroll_video = 200.0;
        r.frames(2);
        let was = r.sh.s.tl.scroll_video;
        r.go(&format!("mouse {x} {y}\nscroll edit/timeline/list {} {}", by.0, by.1));
        r.frames(20);
        assert_eq!(((origin(&r) - 100.0).abs() > 5.0, (r.sh.s.tl.scroll_video - was).abs() > 5.0), (along, across), "{how} {by:?}: {} {was} {}", origin(&r), r.sh.s.tl.scroll_video);
    }
    r.undo();
    r.set("timeline.scroll", json!("both"));
    // the clip under the playhead is chosen, or not
    for on in [true, false] {
        r.set("timeline.selection", json!(on));
        r.sh.s.sel.clear();
        r.sh.s.place_playhead(f(10), true);
        r.settle();
        assert_eq!(r.sh.s.sel.iter().any(|o| *o == Obj::Clip(r.v[0])), on, "{on}");
    }
}
/// edit-fixed-playhead-misc: markers go with a ripple or stay, by a command of the timeline.
#[test]
fn markers_go_with_a_ripple_or_stay() {
    for stay in [false, true] {
        let mut r = Rig::new();
        r.call("marker", json!({"op": "add", "at": "160f", "name": "m"}));
        if stay {
            r.once("timeline.rippleMarkers");
        }
        assert_eq!(r.on("timeline.rippleMarkers"), !stay);
        r.call("edit", json!({"op": "ripple_delete", "clips": [format!("clip:{}", r.v[0])]}));
        assert_eq!(R.to_frame(r.seq().markers[0].t), if stay { 160 } else { 110 });
    }
}
/// fast-pace-check: marked on the timeline by the limits of the settings, and listed in the Index.
#[test]
fn the_pace_is_seen() {
    let mut r = Rig::new();
    assert!(!r.h.tree().nodes.iter().any(|n| n.path.contains("/pace.")));
    r.set("timeline.pace", json!(true));
    r.set("timeline.pace_long", json!(30.0));
    r.frames(4);
    let words = |r: &Rig, c: Id| r.h.tree().nodes.iter().find(|n| n.path.ends_with(&format!("pace.{c}"))).map(|n| n.label.to_string()).unwrap_or_default();
    r.shot("pace");
    assert!(words(&r, r.v[2]).to_lowercase().contains("long") && words(&r, r.v[0]).is_empty(), "{:?} {:?}", words(&r, r.v[2]), words(&r, r.v[0]));
    r.set("timeline.pace_long", json!(50.0));
    r.frames(4);
    assert!(words(&r, r.v[2]).is_empty(), "{:?}", words(&r, r.v[2]));
}
/// edit-annotations: one drag in the picture makes one shape on a new marker; another one is added to it; it is seen where it was drawn, and cleared.
#[test]
fn a_shape_is_drawn_on_the_picture() {
    let mut r = Rig::new();
    r.at(30);
    let picture = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.label == "Drawing on the picture").map(|n| n.rect);
    r.cmd("annotate.rectangle");
    assert!(r.on("annotate.rectangle"));
    let a = picture(&r).expect("the picture is drawn on");
    let (x, y) = (a.cx() - 60.0, a.cy() - 40.0);
    let drag = |r: &mut Rig, dx: f32, dy: f32| r.go(&format!("mouse {x} {y}\ndown {x} {y}\nmouse {} {}\nmouse {} {}\nup {} {}", x + dx / 2.0, y + dy / 2.0, x + dx, y + dy, x + dx, y + dy));
    drag(&mut r, 100.0, 60.0);
    r.shot("annotate");
    let m = r.seq().markers.clone();
    assert_eq!((m.len(), R.to_frame(m[0].t), m[0].shapes.len()), (1, 30, 1), "{}", r.said());
    let d = &m[0].shapes[0];
    assert_eq!((d.kind, d.points.len()), (DrawingKind::Rectangle, 2));
    let pic = r.h.tree().nodes.iter().find(|n| n.label == "Annotation").map(|n| n.rect).expect("it is shown");
    let want = [(x - pic.x) / pic.w, (y - pic.y) / pic.h];
    assert!((d.points[0][0] - want[0]).abs() < 0.01 && (d.points[0][1] - want[1]).abs() < 0.01, "{:?} {want:?}", d.points);
    assert!((d.points[1][0] - d.points[0][0] - 100.0 / pic.w).abs() < 0.01);
    assert!(!r.on("annotate.rectangle"), "one drag, one shape");
    r.cmd("annotate.stroke");
    drag(&mut r, 80.0, -30.0);
    assert_eq!((r.seq().markers.len(), r.seq().markers[0].shapes.len()), (1, 2));
    r.undo();
    assert_eq!(r.seq().markers[0].shapes.len(), 1, "one step each");
    // a press that is no drag draws nothing, Esc leaves
    r.cmd("annotate.line");
    let was = r.p();
    r.go(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}"));
    r.cmd("annotate.line");
    r.go("key escape");
    assert!(!r.on("annotate.line") && *r.p() == *was);
    // not seen at another time, nor where they are hidden
    let shown = |r: &Rig| r.h.tree().nodes.iter().any(|n| n.label == "Annotation");
    r.sh.s.sel.clear();
    r.at(120);
    assert!(!shown(&r));
    r.at(30);
    assert!(shown(&r));
    r.cmd("viewer.annotations");
    assert!(!shown(&r));
    r.cmd("viewer.annotations");
    r.once("annotate.clear");
    assert!(r.seq().markers[0].shapes.is_empty() && !r.why("annotate.clear").is_empty());
}
/// media-metadata-custom: the Inspector has a row for each field, as its kind is, for all chosen items at once; media-metadata-csv: what a list would change is shown
/// before it is written.
#[test]
fn fields_and_lists_in_the_window() {
    let mut r = Rig::new();
    r.call("media_table", json!({"op": "define", "name": "unit", "kind": "choice", "choices": ["Main", "Second"]}));
    r.call("media_table", json!({"op": "define", "name": "checked", "kind": "checkbox"}));
    r.call("media_table", json!({"op": "define", "name": "lens_mm", "kind": "number"}));
    r.sh.s.sel.clear();
    r.m.iter().for_each(|m| r.sh.s.sel.add(Obj::Media(*m)));
    r.settle();
    let find = |r: &Rig, end: &str| r.h.tree().nodes.iter().find(|n| n.path.ends_with(end)).map(|n| n.path.to_string());
    let p = find(&r, "custom/checked/value").unwrap_or_else(|| panic!("no row of 'checked'\n{}", r.h.dump()));
    let before = r.p();
    r.go(&format!("click {p}"));
    let has = |r: &Rig, f: &str| r.m.map(|m| r.p().media[&m].fields.get(f).cloned().unwrap_or_default());
    assert_eq!(has(&r, "checked"), ["yes", "yes"], "all that are chosen");
    r.undo();
    assert!(*r.p() == *before, "one step");
    r.shot("fields");
    let p = find(&r, "custom/lens_mm/value").unwrap();
    r.go(&format!("set {p} 85"));
    assert_eq!(has(&r, "lens_mm"), ["85", "85"]);
    // what is none is said and not written
    r.go(&format!("set {p} wide"));
    assert_eq!(has(&r, "lens_mm"), ["85", "85"]);
    assert!(r.told().contains("is a number"), "{}", r.told());
    // a list
    let file = std::env::temp_dir().join(format!("pn-b-edit-{}.csv", std::process::id()));
    std::fs::write(&file, "file,field:unit\none.mov,Second\nthree.mov,Main\n").unwrap();
    r.h.platform().open_answers.push_back(vec![file.clone()]);
    r.cmd("media.importList");
    r.frames(10);
    let d = r.h.dump();
    r.shot("list");
    assert!(d.contains("Cells that change: 1") && d.contains("rows without a match: 1 (lines 3)"), "{d}");
    assert_eq!(has(&r, "unit"), ["", ""], "nothing is written yet");
    let p = find(&r, "/import").unwrap_or_else(|| panic!("{d}"));
    r.go(&format!("click {p}"));
    assert_eq!(has(&r, "unit"), ["Second", ""]);
    let _ = std::fs::remove_file(&file);
}
/// play-guides-rulers: a drag out of a ruler makes a guide where it is let go; what is dragged in the picture snaps to it within half a pixel, and not where it is hidden;
/// a locked one stays; one that is dragged back goes.
#[test]
fn guides_by_hand() {
    let mut r = Rig::new();
    r.at(30);
    r.cmd("viewer.rulers");
    let left = r.h.tree().nodes.iter().find(|n| n.label == "Ruler down").map(|n| n.rect).expect("a ruler");
    let pic = |r: &mut Rig| {
        // the frame on the screen, by two guides of known places
        let g = r.seq().guides.clone();
        r.call("timeline", json!({"op": "guides", "guides": [{"upright": true, "at": 0.0}, {"upright": true, "at": 1.0}, {"at": 0.0}, {"at": 1.0}]}));
        let v: Vec<Rect> = r.h.tree().nodes.iter().filter(|n| n.label == "Guide").map(|n| n.rect).collect();
        assert_eq!(v.len(), 4);
        r.undo();
        assert_eq!(r.seq().guides, g);
        rect(v[0].cx(), v[2].cy(), v[1].cx() - v[0].cx(), v[3].cy() - v[2].cy())
    };
    let p = pic(&mut r);
    // out of the ruler to 30 % of the frame
    let (x, y) = (left.cx(), left.cy());
    let to = p.x + p.w * 0.3;
    r.go(&format!("mouse {x} {y}\ndown {x} {y}\nmouse {} {y}\nmouse {to} {y}\nup {to} {y}", (x + to) / 2.0));
    let g = r.seq().guides.clone();
    assert_eq!((g.len(), g[0].upright), (1, true), "{}", r.said());
    assert!(((g[0].at - 0.3) * 1920.0).abs() < 1920.0 / p.w + 0.5 && ((g[0].at * 1920.0).round() - g[0].at * 1920.0).abs() < 0.01, "{}", g[0].at);
    r.shot("guides");
    // a clip that is dragged so that its middle comes near it stands on it
    r.call("timeline", json!({"op": "guides", "guides": [{"upright": true, "at": 0.3}]}));
    let top = r.top;
    let drag = |r: &mut Rig, dx: f32| {
        r.select(&[top]);
        r.h.ui.run("tool.transform");
        r.settle();
        let (x, y) = (p.cx() + 30.0, p.cy() + 30.0);
        r.go(&format!("mouse {x} {y}\ndown {x} {y}\nmouse {} {y}\nmouse {} {y}\nwait 0.05\nup {} {y}", x + dx / 2.0, x + dx, x + dx));
        let at = r.clip(top).video.value(schemas::clip_video(), "position", Time::ZERO)[0];
        r.undo();
        at
    };
    let near = -(0.2 * p.w) + 3.0;
    let on = drag(&mut r, near);
    assert!((on - (0.3 - 0.5) * 1920.0).abs() < 0.5, "{on}");
    r.cmd("viewer.ownGuides");
    let off = drag(&mut r, near);
    assert!((off - on).abs() > 1.0, "where it is hidden nothing snaps to it: {off} {on}");
    r.cmd("viewer.ownGuides");
    // a locked one stays where it is, a free one goes back into its ruler
    r.call("timeline", json!({"op": "guides", "guides": [{"upright": true, "at": 0.3, "locked": true}]}));
    let back = |r: &mut Rig| r.go(&format!("mouse {to} {y}\ndown {to} {y}\nmouse {} {y}\nmouse {x} {y}\nup {x} {y}", (x + to) / 2.0));
    r.sh.s.sel.clear();
    r.settle();
    back(&mut r);
    assert_eq!(r.seq().guides.len(), 1, "it is locked");
    r.call("timeline", json!({"op": "guides", "guides": [{"upright": true, "at": 0.3}]}));
    back(&mut r);
    assert_eq!(r.seq().guides.len(), 0);
    r.undo();
    r.once("guides.clear");
    assert!(r.seq().guides.is_empty() && !r.why("guides.clear").is_empty());
}
/// play-viewer-misc: the playheads go together, the surround has squares, the timecode has a window, the data say the file and what it is, the playhead has a shadow.
#[test]
fn options_of_the_viewer() {
    let mut r = Rig::new();
    r.sh.s.sel.replace(Obj::Media(r.m[0]));
    r.sh.s.show_source(r.m[0]);
    r.settle();
    r.at(200);
    r.sh.s.app.engine.source.seek(f(1000), false);
    r.settle();
    r.cmd("toggle.gang");
    let source = |r: &Rig| R.to_frame(r.sh.s.app.engine.source.position());
    r.at(260);
    assert_eq!((r.head(), source(&r)), (260, 1060), "the source goes with the timeline");
    r.sh.s.app.engine.source.seek(f(1010), false);
    r.settle();
    assert_eq!((r.head(), source(&r)), (210, 1010), "and the timeline with the source");
    r.cmd("toggle.gang");
    r.at(300);
    assert_eq!(source(&r), 1010);
    // around the picture
    assert!(!r.h.tree().nodes.iter().any(|n| n.label == "Checker"));
    r.set("surround", json!("checker"));
    r.frames(4);
    assert!(r.h.tree().nodes.iter().any(|n| n.label == "Checker"));
    // a window of its own
    r.sh.s.sel.clear();
    r.at(160);
    r.cmd("viewer.timecode");
    let w = r.h.platform().windows.iter().find(|w| w.key == "timecode").map(|w| w.opts.title.clone());
    assert_eq!(w.as_deref(), Some("Timecode"));
    let say = r.h.dump();
    let want = R.timecode(160, false);
    assert!(say.contains(&want), "{want} in {say}");
    r.cmd("viewer.timecode");
    r.frames(2);
    assert!(!r.h.platform().windows.iter().any(|w| w.key == "timecode"));
    // what is shown: its file, and what that is
    let rows = pn_views::viewer::overlay::file_rows(&r.p().media[&r.m[0]]);
    assert_eq!(rows, [("viewer.data_file", "one.mov".to_string()), ("viewer.data_info", "1920×1080 · 25 · h264".to_string())]);
    // playing stops where a frame was dropped since it began, where that is set
    use pn_views::viewer::header::stops;
    assert_eq!([stops(true, true, 4, 5), stops(true, true, 4, 4), stops(false, true, 4, 5), stops(true, false, 4, 5)], [true, false, false, false]);
    // how far the shadow of the playhead reaches
    let shadow = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.ends_with("timeline/shadow")).map(|n| n.rect);
    assert!(shadow(&r).is_none());
    r.sh.s.tl.scale = 2.0 * R.fps();
    r.sh.s.tl.origin = f(0);
    r.set("timeline.shadow", json!(2.0));
    r.frames(4);
    r.shot("options");
    let b = shadow(&r).expect("a shadow");
    let ppf = r.sh.s.tl.scale / R.fps();
    assert!((b.w as f64 - 100.0 * ppf).abs() < 2.0, "two seconds on either side: {} at {ppf}", b.w);
}
/// fast-timecode-overlay: one command places the source over what was recorded at the same time; painting shows where it would lie while the source is dragged, and
/// places it when it is let go.
#[test]
fn the_source_is_placed_at_its_timecode() {
    let mut r = Rig::new();
    assert!(r.why("place.timecode").contains("timecode"), "{}", r.why("place.timecode"));
    let m = r.m[1];
    r.sh.s.sel.replace(Obj::Media(m));
    r.sh.s.show_source(m);
    r.settle();
    assert_eq!(r.why("place.timecode"), "");
    // c (150-1150) shows 500-1500 of the one, that is 400-1400 of the other; b 300-350 and a 100-150 of it 200-250 and 0-50
    let before = r.once("place.timecode");
    let placed = |r: &Rig| -> Vec<(i64, i64, i64)> {
        let q = r.seq();
        let mut v: Vec<_> = q.video.iter().flat_map(|t| &t.clips).filter(|c| c.media == m).map(|c| (R.to_frame_round(c.start), R.to_frame_round(c.dur), R.to_frame_round(c.src_in))).collect();
        v.sort();
        v
    };
    assert_eq!(placed(&r), [(0, 50, 0), (50, 50, 200), (150, 1000, 400)]);
    assert!(*r.p() != *before);
    r.undo();
    // by hand
    r.cmd("toggle.paintOverlay");
    assert!(r.on("toggle.paintOverlay"));
    let seek = |r: &mut Rig, n: i64| {
        r.sh.s.app.engine.source.seek(f(n), true);
        r.frames(3);
    };
    seek(&mut r, 450);
    r.go("mouse 1300 4\ndown 1300 4");
    seek(&mut r, 480);
    seek(&mut r, 500);
    let shown: Vec<Rect> = r.h.tree().nodes.iter().filter(|n| n.path.contains("painted")).map(|n| n.rect).collect();
    r.shot("painting");
    assert!(shown.len() == 1 && placed(&r).is_empty(), "where it would lie is shown, nothing is placed yet: {shown:?}");
    let ppf = (r.sh.s.tl.scale / R.fps()) as f32;
    assert!((shown[0].w - 50.0 * ppf).abs() < 2.0, "{shown:?} at {ppf}");
    r.go("up 1300 4");
    r.settle();
    assert_eq!(placed(&r), [(200, 50, 450)], "{}", r.said());
    r.undo();
    assert!(placed(&r).is_empty(), "one step");
    r.cmd("toggle.paintOverlay");
    assert!(!r.on("toggle.paintOverlay"));
    seek(&mut r, 600);
    assert!(placed(&r).is_empty());
}
/// edit-fixed-playhead-misc: skimming goes on as long as its key is held.
#[test]
fn skimming_by_a_held_key() {
    let mut r = Rig::new();
    let skims = |r: &Rig| pn_views::browser::card::skims(&r.h.ui, &r.sh.s);
    r.sh.s.toggles.skim = false;
    assert!(!skims(&r));
    r.go("keydown shift+s\nwait 0.6");
    assert!(skims(&r), "held");
    r.go("keyup shift+s\nwait 0.1");
    assert!(!skims(&r) && !r.sh.s.toggles.skim, "let go: as it was");
}
/// media-bin-windows: two bins are seen at once, each with its own view and filter, which it has again when it is opened again; the pool stays at its bin.
#[test]
fn bins_have_windows_of_their_own() {
    let mut r = Rig::new();
    let [a, b] = ["Dailies", "Music"].map(|n| r.call("media_set", json!({"op": "bin_create", "name": n}))["bin"].as_u64().unwrap());
    let m = r.m;
    for (m, b) in m.into_iter().zip([a, b]) {
        r.call("media_set", json!({"op": "bin_move", "ids": [format!("media:{m}")], "bin": b}));
    }
    let shown = |r: &Rig, bin: Id, text: &str| {
        let w = r.h.ui.window_named(&format!("bin.{bin}"));
        w.is_some_and(|w| r.h.tree().nodes.iter().any(|n| n.win == w && n.label == text))
    };
    let button = |r: &Rig, bin: Id, text: &str| {
        let w = r.h.ui.window_named(&format!("bin.{bin}")).expect("the window");
        r.h.tree().nodes.iter().find(|n| n.win == w && n.label == text).map(|n| n.path.to_string()).unwrap_or_else(|| panic!("no {text} in {:?}", r.h.tree().nodes.iter().filter(|n| n.win == w).map(|n| (&n.path, &n.label)).collect::<Vec<_>>()))
    };
    for x in [a, b] {
        r.sh.s.sel.replace(Obj::Bin(x));
        r.settle();
        r.cmd("bin.window");
    }
    let titles: Vec<String> = r.h.platform().windows.iter().filter(|w| w.key.starts_with("bin.")).map(|w| w.opts.title.clone()).collect();
    assert_eq!(titles, ["Dailies", "Music"]);
    assert!(shown(&r, a, "one.mov") && !shown(&r, a, "two.mov") && shown(&r, b, "two.mov") && !shown(&r, b, "one.mov"), "each has what is in it");
    r.shot("bins");
    let main = r.sh.s.media.bin;
    // one of them as a table, with a filter; the other stays as it is
    let t = button(&r, a, "Table");
    r.go(&format!("click {t}"));
    let f = button(&r, b, "Search");
    r.go(&format!("click {f}\ntype nothing like it\nkey enter\nwait 0.3"));
    r.settle();
    let on = |r: &Rig, bin: Id| {
        let w = r.h.ui.window_named(&format!("bin.{bin}")).unwrap();
        r.h.tree().nodes.iter().any(|n| n.win == w && n.label == "Table" && n.flags.has(pn_ui::prelude::Flags::CHECKED))
    };
    assert!(on(&r, a) && !on(&r, b) && !shown(&r, b, "two.mov") && shown(&r, a, "one.mov"));
    assert_eq!(r.sh.s.media.bin, main, "the pool stays at its bin");
    // closed and opened again: as they were
    r.sh.s.win.bins.clear();
    r.settle();
    assert!(!r.h.platform().windows.iter().any(|w| w.key.starts_with("bin.")));
    for x in [a, b] {
        r.sh.s.sel.replace(Obj::Bin(x));
        r.settle();
        r.cmd("bin.window");
    }
    let filter = |r: &Rig, bin: Id| {
        let w = r.h.ui.window_named(&format!("bin.{bin}")).unwrap();
        r.h.tree().nodes.iter().find(|n| n.win == w && n.label == "Search").map(|n| n.value.clone()).unwrap_or_default()
    };
    assert!(on(&r, a) && !on(&r, b) && !shown(&r, b, "two.mov") && shown(&r, a, "one.mov"), "its view and its filter are kept");
    assert_eq!((filter(&r, a).as_str(), filter(&r, b).as_str()), ("", "nothing like it"));
    // a bin that goes takes its window along
    r.call("media_set", json!({"op": "bin_remove", "bin": b}));
    r.settle();
    assert!(!r.h.platform().windows.iter().any(|w| w.key == format!("bin.{b}")));
}
/// fast-synced-angles: what was recorded at the time under the playhead is seen beside each other, another list at another time; a press lays one over the timeline.
#[test]
fn synced_angles_are_seen_and_laid() {
    let mut r = Rig::new();
    r.at(400);
    r.cmd("viewer.synced");
    let tiles = |r: &Rig| -> Vec<(String, String, bool)> { r.h.tree().nodes.iter().filter(|n| n.path.contains("/synced.")).map(|n| (n.label.to_string(), n.value.clone(), n.flags.has(pn_ui::prelude::Flags::CHECKED))).collect() };
    // c2 shows frame 750 of the one there, that is 650 of the other
    assert_eq!(tiles(&r), [("one.mov".to_string(), "30.000".to_string(), true), ("two.mov".to_string(), "26.000".to_string(), false)]);
    r.shot("synced");
    // a (0-50) shows 100-150 of the one, where the other began
    r.at(10);
    assert_eq!(tiles(&r).len(), 2);
    r.at(120);
    assert!(tiles(&r).is_empty() && r.told().contains("Nothing else was recorded"), "in the gap: {:?}", tiles(&r));
    r.at(400);
    let p = r.h.tree().nodes.iter().find(|n| n.path.contains("/synced.") && n.label == "two.mov").map(|n| n.path.to_string()).unwrap();
    let was = r.p();
    r.go(&format!("click {p}"));
    r.settle();
    let m = r.m[1];
    let x = r.seq().video.iter().flat_map(|t| &t.clips).find(|c| c.media == m).cloned().unwrap_or_else(|| panic!("{}", r.told()));
    assert_eq!((R.to_frame(x.start), R.to_frame(x.end()), R.to_frame(x.src_in)), (400, 1150, 650));
    assert!(tiles(&r).iter().any(|t| t.0 == "two.mov" && t.2), "now it is what is shown");
    r.undo();
    assert!(*r.p() == *was, "one step");
    r.cmd("viewer.synced");
    assert!(tiles(&r).is_empty());
}
