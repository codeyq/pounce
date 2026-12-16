//! Fields that open by themselves (T1 of the fifth review; G-07, G-18): a text is opened over an object, and after Esc, after Return and after a
//! press elsewhere the verbs are those of the object, as after a press on it. The table has every way into a text; what each verb then does is
//! compared with what it does to the same object that was pressed.
use pn_base::{FrameRate, Id, Time, Vec2, vec2};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Event, Headless, MouseButton, Node as UiNode, Role, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;

fn project() -> Project {
    let mut p = Project { next_id: 5000, name: "Film".into(), ..Default::default() };
    let mut m = MediaItem { id: 7, name: "A001".into(), path: "/no/A001.mov".into(), ..Default::default() };
    m.info.video.push(VideoStream { codec: "hevc".into(), width: 1920, height: 1080, bit_depth: 10, chroma: 420, rate: FrameRate::new(25, 1), frames: 1000, duration: Time::SECOND * 40, ..Default::default() });
    m.info.audio.push(AudioStream { codec: "pcm24".into(), sample_rate: 48000, channels: 2, bit_depth: 24, ..Default::default() });
    m.info.duration = Time::SECOND * 40;
    p.add_media(m);
    let clip = |id: Id, at: i64, dur: i64| Clip { id, kind: ClipKind::Media, media: 7, name: format!("C{id:03}"), start: Time::SECOND * at, dur: Time::SECOND * dur, src_in: Time::SECOND * 10, ..Default::default() };
    let mut a = clip(11, 0, 6);
    let mut n = Node { id: 401, kind: NodeType::Corrector, inputs: vec![0], ..Default::default() };
    n.windows.push(Window { id: 402, ..Default::default() });
    a.grade = Some(Arc::new(Grade { nodes: vec![n], output: 401, ..Default::default() }));
    a.video.set_keys(schemas::clip_video(), "opacity", vec![Keyframe::new(Time::SECOND, 80.0), Keyframe::new(Time::SECOND * 4, 40.0)]).unwrap();
    let mut b = clip(12, 6, 4);
    b.head = Some(Transition { kind: "cross_dissolve".into(), dur: Time::SECOND, ..Default::default() });
    let title = |id: Id, at: i64, dur: i64, text: &str| {
        let mut t = Clip { id, kind: ClipKind::Title, name: format!("T{id:03}"), start: Time::SECOND * at, dur: Time::SECOND * dur, ..Default::default() };
        t.gen_params.set_text("text", text);
        t
    };
    let track = |id: Id, kind: TrackKind, v: Vec<Clip>| Arc::new(Track { id, kind, name: String::new(), clips: v.into_iter().map(Arc::new).collect(), ..Default::default() });
    let mut q = Sequence {
        id: 900,
        name: "EP01".into(),
        width: 1920,
        height: 1080,
        rate: FrameRate::new(25, 1),
        video: vec![track(901, TrackKind::Video, vec![a, b]), track(903, TrackKind::Video, vec![title(13, 7, 3, "words")])],
        audio: vec![track(902, TrackKind::Audio, vec![clip(21, 0, 6)])],
        subs: vec![track(904, TrackKind::Subtitle, vec![title(31, 7, 2, "spoken")])],
        ..Default::default()
    };
    q.markers.push(Marker { id: 70, t: Time::SECOND * 5, name: "here".into(), ..Default::default() });
    p.active_sequence = p.add_sequence(q);
    p.bins.push(Bin { id: 60, name: "Day 1".into(), ..Default::default() });
    p
}
struct Rig {
    sh: Shell,
    h: Headless,
    _home: pn_base::Home,
}
impl Rig {
    fn new(page: Page) -> Rig {
        pn_views::strings::register();
        set_thread_lang(Some(Lang::Zh));
        let _home = pn_base::Home::new();
        let sh = Shell::new(App::new(Engine::with(Document::new(project()))));
        sh.s.app.engine.looks.library_now(&sh.s.app.engine.doc.snapshot());
        let mut r = Rig { sh, h: Headless::new(1728.0, 1117.0, 1.0), _home };
        r.sh.s.page = page;
        r.sh.s.begin_frame();
        r.sh.s.place_playhead(Time::SECOND * 2, false);
        r.settle();
        r
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..10 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.dump()));
        self.settle();
    }
    fn press(&mut self, at: Vec2, clicks: u32) {
        let Rig { sh, h, .. } = self;
        h.event(Event::MouseMove { pos: at, delta: vec2(0.0, 0.0) });
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        for n in 1..=clicks {
            for e in [Event::MouseDown { pos: at, button: MouseButton::Left, clicks: n }, Event::MouseUp { pos: at, button: MouseButton::Left }] {
                h.event(e);
                h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            }
        }
        self.settle();
    }
    /// The pointer where it means nothing.
    fn away(&mut self) {
        let at = self.one("bar", |n| n.path == "bottom/page.edit").rect;
        self.h.event(Event::MouseMove { pos: vec2(864.0, at.cy()), delta: vec2(0.0, 0.0) });
        self.settle();
    }
    fn all(&self, f: impl Fn(&UiNode) -> bool) -> Vec<UiNode> {
        self.h.tree().nodes.iter().filter(|n| f(n)).cloned().collect()
    }
    #[track_caller]
    fn one(&self, what: &str, f: impl Fn(&UiNode) -> bool) -> UiNode {
        self.all(f).into_iter().next().unwrap_or_else(|| panic!("no {what}:\n{}", self.h.dump()))
    }
    fn p(&self) -> ProjectRef {
        self.sh.s.app.engine.doc.snapshot()
    }
    fn page(&mut self, p: Page) {
        if self.sh.s.page != p {
            self.sh.s.page = p;
            self.settle();
        }
    }
    /// A press on a clip of the timeline, on its name.
    fn press_clip(&mut self, id: Id, clicks: u32) {
        let was = self.sh.s.page;
        self.page(Page::Edit);
        let r = self.one("clip", |n| n.path.ends_with(&format!("tracks/clip.{id}"))).rect;
        self.press(vec2(r.x + (r.w * 0.5).min(60.0), r.y + 6.0), clicks);
        self.page(was);
    }
    /// What is chosen, as everything else sees it.
    fn chosen(&self) -> String {
        let s = &self.sh.s;
        format!("{:?} lead {:?} sub {:?} subject {:?} follows {} {}", s.sel.to_vec(), s.sel.lead, s.sub.to_vec(), self.h.ui.subject(), s.clip_follows(), self.h.ui.follows())
    }
    /// What became of it, and what was said.
    fn outcome(&self, notices: usize) -> String {
        let s = &self.sh.s;
        let p = serde_json::to_value(&*self.p()).unwrap();
        let steps: Vec<String> = s.app.engine.doc.history().iter().map(|h| h.label.clone()).collect();
        let said: Vec<String> = s.notices[notices.min(s.notices.len())..].iter().map(|n| n.text.clone()).collect();
        let hint = self.h.ui.said().map(|x| x.0.to_string()).unwrap_or_default();
        let popups: Vec<String> = self.all(|n| n.role == Role::Dialog || n.role == Role::MenuItem).into_iter().map(|n| n.label).collect();
        format!("{} {steps:?} {said:?} {hint:?} {popups:?} {} {:?} {:?}", p["sequences"], self.chosen(), s.app.clipboard_kind(), self.h.ui.editing_text())
    }
}
fn newest(r: &Rig, kind: ClipKind) -> Id {
    let q = r.p().active().unwrap().clone();
    let subs = kind == ClipKind::Title;
    q.tracks().flat_map(|t| t.clips.iter()).filter(|c| c.kind == kind || subs && c.kind == ClipKind::Title).map(|c| c.id).max().unwrap()
}
/// A way into a text: where, what is done, what it is the text of, and whether Return is a new line in it.
struct Way {
    name: &'static str,
    page: Page,
    open: fn(&mut Rig),
    of: fn(&Rig) -> Obj,
    lines: bool,
}
fn title_field(r: &mut Rig, id: Id) {
    r.press_clip(id, 1);
    let f = r.one("field", |n| n.path.ends_with("title∕text/text/value")).rect;
    r.press(f.center(), 1);
}
fn ways() -> Vec<Way> {
    let new = |r: &Rig| Obj::Clip(newest(r, ClipKind::Title));
    let w = |name, page, open, of, lines| Way { name, page, open, of, lines };
    vec![
        w("add title by its key", Page::Edit, |r| r.run("key ctrl+t"), new, true),
        w("add title by its button", Page::Edit, |r| r.press(r.one("button", |n| n.path.ends_with("editbar/title.add")).rect.center(), 1), new, true),
        w("add title from the palette", Page::Edit, |r| r.run("key cmd+k\ntype 文字\nkey enter"), new, true),
        w("add title with a parameter chosen", Page::Edit, |r| {
            r.press_clip(11, 1);
            r.sh.s.set_sub(Obj::Param("clip:11.rotation".into()));
            r.settle();
            r.run("key ctrl+t")
        }, new, true),
        w("add title on Color", Page::Color, |r| r.run("key ctrl+t"), new, true),
        w("add title on Audio", Page::Audio, |r| r.run("key ctrl+t"), new, true),
        w("add title on Media", Page::Media, |r| r.run("key ctrl+t"), new, true),
        w("add title on Deliver", Page::Deliver, |r| r.run("key ctrl+t"), new, true),
        w("double-click on a title of the timeline", Page::Edit, |r| r.press_clip(13, 2), |_| Obj::Clip(13), true),
        w("double-click on a title in the picture", Page::Edit, |r| {
            r.press_clip(13, 1);
            let b = r.one("title", |n| n.path.ends_with("viewer/title/body")).rect;
            r.press(b.center(), 2);
        }, |_| Obj::Clip(13), true),
        w("open on a title", Page::Edit, |r| {
            r.press_clip(13, 1);
            r.run("key cmd+enter")
        }, |_| Obj::Clip(13), true),
        w("the field of a title", Page::Edit, |r| title_field(r, 13), |_| Obj::Clip(13), true),
        w("rename a title", Page::Edit, |r| {
            r.press_clip(13, 1);
            r.run("key enter")
        }, |_| Obj::Clip(13), false),
        w("add subtitle", Page::Edit, |r| r.run("command subtitle.add"), new, false),
        w("add subtitle with a parameter chosen", Page::Edit, |r| {
            r.press_clip(11, 1);
            r.sh.s.set_sub(Obj::Param("clip:11.rotation".into()));
            r.settle();
            r.run("command subtitle.add")
        }, new, false),
        w("double-click on a subtitle", Page::Edit, |r| r.press_clip(31, 2), |_| Obj::Clip(31), false),
        w("rename a subtitle", Page::Edit, |r| {
            r.press_clip(31, 1);
            r.run("key enter")
        }, |_| Obj::Clip(31), false),
        w("rename a clip", Page::Edit, |r| {
            r.press_clip(11, 1);
            r.run("key enter")
        }, |_| Obj::Clip(11), false),
        w("rename a clip from its menu", Page::Edit, |r| {
            let c = r.one("clip", |n| n.path.ends_with("tracks/clip.11")).rect;
            let Rig { sh, h, .. } = &mut *r;
            for e in [Event::MouseMove { pos: vec2(c.x + 60.0, c.y + 6.0), delta: vec2(0.0, 0.0) }, Event::MouseDown { pos: vec2(c.x + 60.0, c.y + 6.0), button: MouseButton::Right, clicks: 1 }, Event::MouseUp { pos: vec2(c.x + 60.0, c.y + 6.0), button: MouseButton::Right }] {
                h.event(e);
                h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            }
            r.settle();
            let m = r.one("entry", |n| n.role == Role::MenuItem && n.command == "object.edit").rect;
            r.press(m.center(), 1);
        }, |_| Obj::Clip(11), false),
        w("rename a clip in the Shots", Page::Color, |r| {
            r.press_clip(12, 1);
            r.run("key enter")
        }, |_| Obj::Clip(12), false),
        w("the speed of a clip", Page::Edit, |r| {
            r.press_clip(11, 1);
            r.run("key cmd+r")
        }, |_| Obj::Clip(11), false),
        w("the note of a clip", Page::Edit, |r| {
            r.press_clip(11, 1);
            r.run("command object.note")
        }, |_| Obj::Clip(11), true),
        w("rename a track", Page::Edit, |r| {
            let at = r.one("track", |n| n.path.ends_with("timeline/V1/enabled")).rect;
            // (between its buttons)
            r.press(vec2(at.x + 70.0, at.cy()), 1);
            r.run("key enter")
        }, |_| Obj::Track(901), false),
        w("a marker", Page::Edit, |r| {
            r.sh.s.click(Obj::Marker(70), None);
            r.settle();
            r.run("key enter")
        }, |_| Obj::Marker(70), false),
        w("the length of a transition", Page::Edit, |r| {
            r.sh.s.click(Obj::Transition(12, pn_views::Edge::Head), None);
            r.settle();
            r.run("key enter")
        }, |_| Obj::Transition(12, pn_views::Edge::Head), false),
        w("the value of a keyframe", Page::Edit, |r| {
            r.press_clip(11, 1);
            r.sh.s.set_sub(Obj::Key("clip:11.opacity".into(), Time::SECOND));
            r.settle();
            r.run("key enter")
        }, |_| Obj::Key("clip:11.opacity".into(), Time::SECOND), false),
        w("rename a node", Page::Color, |r| {
            r.press_clip(11, 1);
            r.sh.s.set_sub(Obj::Node(11, 401));
            r.settle();
            r.run("key enter")
        }, |_| Obj::Node(11, 401), false),
        w("rename a window", Page::Color, |r| {
            r.press_clip(11, 1);
            r.run("click color/secondary/tabs/windows");
            r.sh.s.set_sub(Obj::Window(11, 401, 402));
            r.settle();
            r.run("key enter")
        }, |_| Obj::Window(11, 401, 402), false),
        w("rename a media item", Page::Media, |r| {
            r.sh.s.sel.replace(Obj::Media(7));
            r.sh.s.sub.clear();
            r.settle();
            r.run("key enter")
        }, |_| Obj::Media(7), false),
        w("rename a bin", Page::Media, |r| {
            r.sh.s.sel.replace(Obj::Bin(60));
            r.sh.s.sub.clear();
            r.settle();
            r.run("key enter")
        }, |_| Obj::Bin(60), false),
        w("a new bin", Page::Media, |r| r.run("command bin.new"), |r| Obj::Bin(r.p().bins.iter().map(|b| b.id).max().unwrap()), false),
    ]
}
/// The same object, pressed by hand.
fn press_object(r: &mut Rig, o: &Obj) {
    match o {
        Obj::Clip(i) => r.press_clip(*i, 1),
        Obj::Track(_) => {
            let at = r.one("track", |n| n.path.ends_with("timeline/V1/enabled")).rect;
            // (between its buttons)
            r.press(vec2(at.x + 70.0, at.cy()), 1);
        }
        // what a press on it does (`pick_up`)
        o => {
            if let Obj::Key(..) | Obj::Node(..) | Obj::Window(..) = o {
                r.press_clip(11, 1);
            }
            r.sh.s.click(o.clone(), None);
            r.settle();
        }
    }
}
#[derive(Copy, Clone, Debug, PartialEq)]
enum End {
    Esc,
    Return,
    Press,
}
fn end(r: &mut Rig, w: &Way, e: End) {
    match e {
        End::Esc => r.run("key escape"),
        End::Return => r.run(if w.lines { "key cmd+enter" } else { "key enter" }),
        End::Press => press_elsewhere(r),
    }
}
/// Where nothing is: the empty part of the bar at the top.
fn press_elsewhere(r: &mut Rig) {
    let b = r.one("bar", |n| n.path == "top/app").rect;
    r.press(vec2(b.x + 620.0, b.cy()), 1);
}
/// The state after a way in and out of it: by itself, and after a press on the object.
fn after(w: &Way, e: End, typed: &str, by_hand: bool) -> Rig {
    let mut r = Rig::new(w.page);
    (w.open)(&mut r);
    assert!(r.h.ui.editing_text(), "{}: nothing is typed into\n{}", w.name, r.h.dump());
    if !typed.is_empty() {
        r.run(&format!("type {typed}"));
    }
    end(&mut r, w, e);
    if by_hand {
        let o = (w.of)(&r);
        // (what is chosen already is chosen by a press as well: something else in between)
        press_object(&mut r, &Obj::Clip(21));
        press_object(&mut r, &o);
        if e == End::Press {
            press_elsewhere(&mut r);
        }
    }
    r.away();
    r
}
#[test]
fn after_a_text_the_object_is_chosen_as_by_a_press() {
    let mut wrong = vec![];
    for w in ways() {
        for e in [End::Esc, End::Return, End::Press] {
            let mut r = Rig::new(w.page);
            (w.open)(&mut r);
            if !r.h.ui.editing_text() {
                wrong.push(format!("{}: nothing is typed into; popups {:?}", w.name, r.all(|n| n.role == Role::Dialog).iter().map(|n| n.path.clone()).collect::<Vec<_>>()));
                break;
            }
            let (a, b) = (after(&w, e, "5", false), after(&w, e, "5", true));
            if a.h.ui.editing_text() || a.chosen() != b.chosen() {
                wrong.push(format!("{}, {e:?}: {}typing {}\n    by a press {}", w.name, a.chosen() + " ", a.h.ui.editing_text(), b.chosen()));
            }
        }
    }
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
}
const VERBS: [&str; 14] =
    ["key d", "key cmd+c\nkey cmd+v", "key cmd+d", "key backspace", "key shift+backspace", "key r", "key [", "key s", "key cmd+x", "key enter", "key cmd+enter", "key cmd+shift+/", "key escape", "key alt+cmd+c"];
fn every_verb(part: usize) {
    let mut wrong = vec![];
    for (i, w) in ways().into_iter().enumerate().filter(|x| x.0 % 6 == part) {
        // each way with one of the ends, a new title and a new subtitle with all of them
        let ends = if i == 0 || i == 13 { vec![End::Esc, End::Return, End::Press] } else { vec![[End::Esc, End::Return, End::Press][i / 6 % 3]] };
        for e in ends {
            for v in VERBS {
                let done = |by_hand: bool| {
                    let mut r = after(&w, e, "5", by_hand);
                    let n = r.sh.s.notices.len();
                    r.run(v);
                    r.outcome(n)
                };
                let (a, b) = (done(false), done(true));
                if a != b {
                    let at = a.char_indices().zip(b.chars()).find(|(x, y)| x.1 != *y).map_or(a.len().min(b.len()), |x| x.0.0);
                    let cut = |s: &str| s.chars().skip(a[..a.floor_char_boundary(at)].chars().count().saturating_sub(40)).take(220).collect::<String>();
                    wrong.push(format!("{}, {e:?}, {}:\n    …{}\n    by a press …{}", w.name, v.replace('\n', " "), cut(&a), cut(&b)));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
}
#[test]
fn every_verb_is_the_objects_1() {
    every_verb(0)
}
#[test]
fn every_verb_is_the_objects_2() {
    every_verb(1)
}
#[test]
fn every_verb_is_the_objects_3() {
    every_verb(2)
}
#[test]
fn every_verb_is_the_objects_4() {
    every_verb(3)
}
#[test]
fn every_verb_is_the_objects_5() {
    every_verb(4)
}
#[test]
fn every_verb_is_the_objects_6() {
    every_verb(5)
}
// ---------------------------------------------------------------- the small findings of the same round
fn call(r: &Rig, tool: &str, a: Value) -> Value {
    r.sh.s.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
impl Rig {
    fn clip(&self, id: Id) -> ClipRef {
        self.p().active().unwrap().clip(id).unwrap().clone()
    }
    fn steps(&self) -> usize {
        self.sh.s.app.engine.doc.position().0
    }
    /// An edit of a person.
    fn edit(&mut self, tool: &str, a: Value) {
        let Rig { sh, h, .. } = self;
        let mut once = true;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
            sh.ui(ui);
            if std::mem::take(&mut once) {
                sh.s.run(ui, tool, a.clone());
            }
        });
        self.settle();
    }
    fn toast_button(&self) -> Option<UiNode> {
        self.all(|n| n.role == Role::Button && n.path.contains("toast") && ["打开", "解锁"].contains(&n.label.as_str())).into_iter().next()
    }
}
/// S3-3: the notice of a refusal offers what it asks for.
#[test]
fn a_refusal_offers_to_clear_the_way() {
    let node = |r: &Rig| r.clip(11).grade.as_ref().unwrap().node(401).unwrap().enabled;
    // (what is in the way, what is edited, what the button says, the step it makes, gone by now)
    type Row = (Value, (&'static str, Value), &'static str, &'static str, fn(&Rig) -> bool);
    let rows: Vec<Row> = vec![
        (json!({"target": "clip:11", "values": {"enabled": false}}), ("param_set", json!({"target": "clip:11", "values": {"rotation": 4}})), "打开", "启用 · C011", |r| r.clip(11).enabled),
        (json!({"target": "clip:13", "values": {"enabled": false}}), ("param_set", json!({"target": "title:13", "values": {"size": 40}})), "打开", "启用 · T013", |r| r.clip(13).enabled),
        (json!({"target": "node:11/401", "values": {"enabled": false}}), ("param_set", json!({"target": "window:402", "values": {"center": [0.4, 0.4]}})), "打开", "启用 · 节点 · 01", |r| r.clip(11).grade.as_ref().unwrap().node(401).unwrap().enabled),
        (json!({"target": "track:V1", "values": {"locked": true}}), ("param_set", json!({"target": "clip:11", "values": {"rotation": 4}})), "解锁", "解锁 · V1", |r| !r.p().active().unwrap().video[0].locked),
        (json!({"targets": ["track:V1", "track:V2"], "values": {"locked": true}}), ("place", json!({"source": {"kind": "generator", "generator": "solid"}, "mode": "overwrite", "at": 1})), "解锁", "解锁 · V1", |r| !r.p().active().unwrap().video[0].locked),
    ];
    for (off, (tool, a), says, step, gone) in rows {
        let mut r = Rig::new(Page::Edit);
        assert!(node(&r) && r.h.ui.cmds.reason("way.clear").is_some(), "nothing is in the way");
        call(&r, "param_set", off.clone());
        r.settle();
        let steps = r.steps();
        r.edit(tool, a.clone());
        assert_eq!(r.steps(), steps, "{tool} {a}: it is refused");
        let b = r.toast_button().unwrap_or_else(|| panic!("{off}: no action\n{}", r.h.dump()));
        assert_eq!(b.label, says, "{off}");
        r.press(b.rect.center(), 1);
        assert!(gone(&r) && r.steps() == steps + 1, "{off}: it is gone in one step");
        assert_eq!(r.sh.s.app.engine.doc.history().last().unwrap().label, step);
        assert!(r.h.ui.cmds.reason("way.clear").is_some());
        assert!(r.sh.s.app.engine.doc.undo() && !gone(&r));
    }
    // a drag offers it too
    let mut r = Rig::new(Page::Edit);
    call(&r, "param_set", json!({"target": "clip:11", "values": {"enabled": false}}));
    r.press_clip(11, 1);
    let at = r.one("slider", |n| n.addr == "clip:11.opacity" && n.role == Role::Slider).rect.center();
    for e in [Event::MouseMove { pos: at, delta: vec2(0.0, 0.0) }, Event::MouseDown { pos: at, button: MouseButton::Left, clicks: 1 }, Event::MouseMove { pos: at - vec2(30.0, 0.0), delta: vec2(-30.0, 0.0) }, Event::MouseUp { pos: at - vec2(30.0, 0.0), button: MouseButton::Left }] {
        let Rig { sh, h, .. } = &mut r;
        h.event(e);
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    r.settle();
    assert!(r.toast_button().is_some(), "{}", r.h.dump());
    r.run("command way.clear");
    assert!(r.clip(11).enabled);
    // switched on by hand there is nothing left to offer
    call(&r, "param_set", json!({"target": "clip:11", "values": {"enabled": false}}));
    r.settle();
    r.edit("param_set", json!({"target": "clip:11", "values": {"rotation": 4}}));
    assert_eq!(r.h.ui.cmds.reason("way.clear"), None);
    call(&r, "param_set", json!({"target": "clip:11", "values": {"enabled": true}}));
    r.settle();
    assert!(r.h.ui.cmds.reason("way.clear").is_some());
}
/// S3-4: a title on top needs no target track.
#[test]
fn a_title_goes_over_locked_tracks() {
    // (over the targeted track, locked or not, on the first that is open and free there)
    for (locked, on) in [(vec!["track:V1"], 1), (vec!["track:V2"], 2), (vec!["track:V1", "track:V2"], 2)] {
        let mut r = Rig::new(Page::Edit);
        call(&r, "param_set", json!({"targets": locked, "values": {"locked": true}}));
        r.settle();
        r.run("key ctrl+t");
        let q = r.p().active().unwrap().clone();
        let at = q.video.iter().position(|t| t.clips.iter().any(|c| c.id == newest(&r, ClipKind::Title))).unwrap();
        assert_eq!((at, q.video[at].locked), (on, false), "{locked:?}: V{}", at + 1);
        assert!(r.h.ui.editing_text());
    }
}
/// S3-7: an emptied name is answered, whatever it is the name of.
#[test]
fn an_emptied_name_is_answered_everywhere() {
    for what in ["clip", "track", "timeline", "project", "bin", "media", "job", "window"] {
        let page = match what {
            "bin" | "media" => Page::Media,
            "job" => Page::Deliver,
            "window" => Page::Color,
            _ => Page::Edit,
        };
        let mut r = Rig::new(page);
        call(&r, "param_set", json!({"target": "track:V1", "values": {"name": "Film"}}));
        call(&r, "render", json!({"op": "add", "start": false, "path": std::env::temp_dir().join("never.mp4"), "preset": "h264_1080"}));
        call(&r, "render", json!({"op": "set", "job": format!("job:{}", r.p().queue[0].id), "name": "Trip"}));
        r.settle();
        match what {
            "clip" => r.press_clip(11, 1),
            "track" => press_object(&mut r, &Obj::Track(901)),
            "timeline" => r.run("click top/timeline"),
            "project" => r.run("click top/project"),
            "window" => {
                r.press_clip(11, 1);
                r.run("click color/secondary/tabs/windows");
                r.sh.s.set_sub(Obj::Window(11, 401, 402));
                r.settle();
            }
            _ => {
                let o = match what {
                    "bin" => Obj::Bin(60),
                    "media" => Obj::Media(7),
                    _ => Obj::Job(r.p().queue[0].id),
                };
                r.sh.s.sel.replace(o);
                r.sh.s.sub.clear();
                r.settle();
            }
        }
        r.run("key enter");
        assert!(r.h.ui.editing_text(), "{what}: {}", r.h.dump());
        let (before, n) = (serde_json::to_value(&*r.p()).unwrap(), r.sh.s.notices.len());
        r.run("key cmd+a\nkey backspace\nkey enter");
        let said: Vec<String> = r.sh.s.notices[n..].iter().map(|x| x.text.clone()).collect();
        assert_eq!(said, ["需要名称：保持原来的"], "{what}");
        assert!(before == serde_json::to_value(&*r.p()).unwrap(), "{what}: it stays");
        // Esc says nothing
        r.run("key enter\nkey cmd+a\nkey backspace\nkey escape");
        assert_eq!(r.sh.s.notices.len(), n + 1, "{what}");
    }
}
/// S3-5: what was typed for something that is gone by now has nowhere to go, and that is said.
#[test]
fn type_again_for_what_is_gone_says_so() {
    for gone in [true, false] {
        let mut r = Rig::new(Page::Edit);
        r.press_clip(11, 1);
        let f = r.one("value", |n| n.addr == "clip:11.rotation" && n.role == Role::Number);
        // (a click types a number, G-43)
        r.press(f.rect.center(), 1);
        r.run("key cmd+a\ntype 99999999\nkey enter");
        r.press_clip(21, 1);
        assert!(r.h.ui.cmds.reason("field.again").is_none(), "{}", r.h.dump());
        if gone {
            call(&r, "edit", json!({"op": "delete", "clips": ["clip:11"]}));
            r.settle();
        }
        let n = r.sh.s.notices.len();
        r.run("command field.again");
        let said: Vec<String> = r.sh.s.notices[n..].iter().map(|x| x.text.clone()).collect();
        match gone {
            true => {
                assert_eq!(said, ["C011 已不在，没有可以重新输入的地方"]);
                assert!(!r.h.ui.editing_text() && r.h.ui.subject().is_empty() && r.h.ui.cmds.reason("field.again").is_some(), "{}", r.chosen());
            }
            false => assert!(r.h.ui.editing_text() && said.is_empty(), "{said:?}"),
        }
    }
}
/// S3-8: a hex value in the characters of a Chinese keyboard.
#[test]
fn a_full_width_hex_value_is_taken() {
    let mut r = Rig::new(Page::Edit);
    r.press_clip(13, 1);
    let steps = r.steps();
    let f = r.one("hex", |n| n.path.ends_with("title∕text/color/hex")).path;
    r.run(&format!("click {f}\nkey cmd+a\ntype ＃ＦＦ８８００\nkey enter"));
    assert_eq!(r.steps(), steps + 1, "{}", r.h.dump());
    let v = r.one("hex", |n| n.path == f).value;
    assert_eq!(v.to_uppercase().trim_start_matches('#'), "FF8800");
}
/// S3-2: between the volume line and the grips of slide and slip is a place of 6 pt and more that moves the clip.
#[test]
fn the_grips_keep_a_place_from_the_line() {
    let hint = |r: &mut Rig, x: f32, y: f32| {
        r.h.event(Event::MouseMove { pos: vec2(x, y), delta: vec2(0.0, 0.0) });
        let Rig { sh, h, .. } = r;
        for _ in 0..3 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
        r.one("hint", |n| n.path == "bottom/hint" || n.path.ends_with("/hint") && n.role == Role::Text && n.rect.y > 1000.0).value
    };
    let word = |k: &str| pn_ui::i18n::tr(Box::leak(k.to_string().into_boxed_str())).text;
    for db in [0.0, -6.0, -20.0] {
        let mut r = Rig::new(Page::Edit);
        call(&r, "param_set", json!({"target": "clip:21", "values": {"volume": db}}));
        r.settle();
        let c = r.one("clip", |n| n.path.ends_with("tracks/clip.21")).rect;
        let mut zones: Vec<(char, f32)> = vec![];
        let (mut y, x) = (c.y + 20.0, c.cx());
        let mut seen = String::new();
        while y < c.b() {
            let h = hint(&mut r, x, y);
            let z = match &h {
                h if h.contains(word("tl.hint_line")) => 'L',
                h if h.contains(word("tl.hint_slide")) || h.contains(word("tl.hint_slip")) => 'G',
                _ => 'B',
            };
            seen.push(z);
            match zones.last_mut() {
                Some(l) if l.0 == z => l.1 += 1.0,
                _ => zones.push((z, 1.0)),
            }
            y += 1.0;
        }
        // whatever stands beside the line is a place of its own
        for k in 1..zones.len().saturating_sub(1) {
            if let ((a, _), ('B', h), (b, _)) = (zones[k - 1], zones[k], zones[k + 1]) {
                if (a == 'L' && b == 'G') || (a == 'G' && b == 'L') {
                    assert!(h >= 6.0, "{db} dB: {h} pt between the line and a grip: {seen}");
                }
            }
        }
        assert!(!seen.contains("LG") && !seen.contains("GL"), "{db} dB: {seen}");
        assert!(seen.contains('L') && seen.contains('G'), "{db} dB: {seen}");
    }
}
