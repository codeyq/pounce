//! `title.add` (the owner: "where do I add text?"): every way to it, what it makes, what stands in its way, and that it is found by the words
//! people look for.
use pn_base::{FrameRate, Id, Time, Vec2, vec2};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Event, Headless, MouseButton, Node as UiNode, Role, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;

fn project(timeline: bool) -> Project {
    let mut p = Project { next_id: 5000, name: "Film".into(), ..Default::default() };
    let clip = |id: Id, at: i64| Clip { id, kind: ClipKind::Generator, generator: "solid".into(), name: format!("C{id:03}"), start: Time::SECOND * at, dur: Time::SECOND * 6, ..Default::default() };
    let track = |id: Id, kind: TrackKind, v: Vec<Clip>| Arc::new(Track { id, kind, clips: v.into_iter().map(Arc::new).collect(), ..Default::default() });
    if timeline {
        let q = Sequence {
            id: 900,
            name: "EP01".into(),
            width: 1920,
            height: 1080,
            rate: FrameRate::new(25, 1),
            video: vec![track(901, TrackKind::Video, vec![clip(11, 0), clip(12, 6)])],
            audio: vec![track(902, TrackKind::Audio, vec![])],
            ..Default::default()
        };
        p.active_sequence = p.add_sequence(q);
    }
    p
}
struct Rig {
    sh: Shell,
    h: Headless,
    _home: pn_base::Home,
}
impl Rig {
    fn of(page: Page, lang: Lang, size: (f32, f32), timeline: bool) -> Rig {
        pn_views::strings::register();
        set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let sh = Shell::new(App::new(Engine::with(Document::new(project(timeline)))));
        *sh.s.app.ui.write() = Some(sh.host.clone());
        let mut r = Rig { sh, h: Headless::new(size.0, size.1, 1.0), _home };
        r.sh.s.page = page;
        r.sh.s.begin_frame();
        if timeline {
            r.sh.s.place_playhead(Time::SECOND * 2, false);
        }
        r.settle();
        r
    }
    fn new(page: Page) -> Rig {
        Rig::of(page, Lang::Zh, (1728.0, 1117.0), true)
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..16 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.dump()));
        self.settle();
    }
    fn press(&mut self, at: Vec2, button: MouseButton) {
        let Rig { sh, h, .. } = self;
        for e in [Event::MouseMove { pos: at, delta: vec2(0.0, 0.0) }, Event::MouseDown { pos: at, button, clicks: 1 }, Event::MouseUp { pos: at, button }] {
            h.event(e);
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
        self.settle();
    }
    fn all(&self, f: impl Fn(&UiNode) -> bool) -> Vec<UiNode> {
        self.h.tree().nodes.iter().filter(|n| f(n)).cloned().collect()
    }
    #[track_caller]
    fn one(&self, what: &str, f: impl Fn(&UiNode) -> bool) -> UiNode {
        self.all(f).into_iter().next().unwrap_or_else(|| panic!("no {what}:\n{}", self.h.dump()))
    }
    fn seq(&self) -> SequenceRef {
        self.sh.s.app.engine.doc.snapshot().active().unwrap().clone()
    }
    fn titles(&self) -> Vec<(usize, ClipRef)> {
        self.seq().video.iter().enumerate().flat_map(|(i, t)| t.clips.iter().filter(|c| c.kind == ClipKind::Title).map(move |c| (i, c.clone()))).collect()
    }
    fn steps(&self) -> usize {
        self.sh.s.app.engine.doc.position().0
    }
    fn undo(&mut self) {
        assert!(self.sh.s.app.engine.doc.undo());
        self.settle();
    }
    fn call(&self, tool: &str, a: Value) -> Value {
        self.sh.s.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    /// What an agent asks for while the window goes on.
    fn agent(&mut self, tool: &'static str, a: Value) -> Result<Value, String> {
        let app = self.sh.s.app.clone();
        let got = Arc::new(std::sync::Mutex::new(None));
        let out = got.clone();
        let t = pn_base::sys::spawn("agent", pn_base::sys::Qos::UserInitiated, move || {
            let o = app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, a).map(|o| o.json).map_err(|e| format!("{e:#}"));
            *out.lock().unwrap() = Some(o);
        });
        let mut paint = pn_ui::render::Renderer::new().unwrap();
        while !t.is_finished() {
            let host = self.sh.host.clone();
            for e in host.replay(&mut self.h.ui) {
                self.h.event(e);
            }
            let Rig { sh, h, .. } = self;
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            host.after(&mut self.h.ui, &mut paint);
        }
        self.settle();
        t.join().unwrap();
        let o = got.lock().unwrap().take();
        o.unwrap()
    }
    /// Names of the first entries of the palette for what is typed.
    fn found(&mut self, q: &str) -> Vec<String> {
        self.run(&format!("key cmd+k\ntype {q}"));
        let v = self.all(|n| n.path.contains("palette") && n.role == Role::MenuItem).into_iter().map(|n| n.path.rsplit('/').next().unwrap_or("").to_string()).collect();
        self.run("key escape");
        v
    }
}
/// One basic title on top of what lies at the playhead, one step; it is the selection, its text is chosen: what is typed replaces it; undone, it
/// is as before.
fn is_made(r: &mut Rig, how: &str, before: &ProjectRef, steps: usize) {
    let v = r.titles();
    assert_eq!(v.len(), 1, "{how}: {}", r.h.dump());
    let (track, c) = &v[0];
    assert!(*track == 1 && c.start == Time::SECOND * 2, "{how}: V{} {:?}", track + 1, c.start);
    assert_eq!((c.gen_params.text("text"), r.steps()), ("标题", steps + 1), "{how}");
    assert_eq!(r.sh.s.app.engine.doc.history().last().unwrap().label, "添加标题 · 基础标题", "{how}");
    assert_eq!(r.sh.s.sel.iter().cloned().collect::<Vec<_>>(), [Obj::Clip(c.id)], "{how}");
    assert!(r.h.ui.editing_text(), "{how}: nothing is typed into");
    r.run("type 海边的清晨");
    // (where an agent has put the keyboard the person does not type)
    let text = if how == "agent" { "标题" } else { "海边的清晨" };
    assert_eq!(r.titles()[0].1.gen_params.text("text"), text, "{how}: the text is replaced");
    r.run("key escape");
    while r.steps() > steps {
        r.undo();
    }
    let same = serde_json::to_value(&**before).unwrap() == serde_json::to_value(&*r.sh.s.app.engine.doc.snapshot()).unwrap();
    assert!(same && r.titles().is_empty(), "{how}: one undo takes it back");
}
#[test]
fn every_way_to_it_makes_the_same_title() {
    for how in ["command", "key", "button", "context menu of a track's empty place", "context menu below the tracks", "palette", "agent"] {
        let mut r = Rig::new(Page::Edit);
        let (before, steps) = (r.sh.s.app.engine.doc.snapshot(), r.steps());
        match how {
            "command" => r.run("command title.add"),
            "key" => r.run("key ctrl+t"),
            "button" => {
                let b = r.one("button", |n| n.path.ends_with("editbar/title.add"));
                assert_eq!((b.label.as_str(), b.reason.as_str()), ("添加标题", ""));
                r.press(b.rect.center(), MouseButton::Left);
            }
            "context menu of a track's empty place" | "context menu below the tracks" => {
                let c = r.one("clip", |n| n.path.ends_with("tracks/clip.12")).rect;
                let a1 = r.one("track", |n| n.path.ends_with("timeline/A1/enabled")).rect;
                let y = if how.ends_with("place") { c.cy() } else { a1.b() + 60.0 };
                r.press(vec2(c.r() + 60.0, y), MouseButton::Right);
                let m = r.one("entry", |n| n.role == Role::MenuItem && n.command == "title.add");
                assert_eq!(m.label, "添加标题");
                assert!(r.all(|n| n.role == Role::MenuItem && n.command == "subtitle.add").len() == 1, "{how}");
                r.press(m.rect.center(), MouseButton::Left);
                // (the press put the playhead nowhere else)
                assert_eq!(r.sh.s.f.t, Time::SECOND * 2, "{how}");
            }
            "palette" => r.run("key cmd+k\ntype 文字\nkey enter"),
            _ => {
                r.agent("command_run", json!({"id": "title.add"})).unwrap();
                r.settle();
            }
        }
        is_made(&mut r, how, &before, steps);
    }
}
/// The same as opening the basic title of the library.
#[test]
fn it_is_the_basic_title_of_the_library() {
    let made = |open: bool| {
        let mut r = Rig::new(Page::Edit);
        if open {
            let Rig { sh, h, .. } = &mut r;
            let mut once = true;
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
                if std::mem::take(&mut once) {
                    pn_views::browser::apply::open(&mut sh.s, ui, &Obj::Preset("title:basic".into()));
                }
                sh.ui(ui);
            });
            r.settle();
        } else {
            r.run("command title.add");
            r.run("key escape");
        }
        (serde_json::to_value(&*r.sh.s.app.engine.doc.snapshot()).unwrap()["sequences"].clone(), r.sh.s.app.engine.doc.history().last().unwrap().label.clone())
    };
    assert_eq!(made(true), made(false));
}
/// On the other pages it is made as well; where no Inspector has the text it is typed in the picture.
#[test]
fn on_every_page() {
    for page in [Page::Media, Page::Edit, Page::Color, Page::Audio] {
        for inspector in [true, false] {
            let mut r = Rig::new(page);
            if !inspector && page == Page::Edit {
                r.run("command panel.inspector");
                assert!(r.all(|n| n.path.contains("/inspector/")).is_empty());
            }
            let steps = r.steps();
            r.run("key ctrl+t");
            assert_eq!((r.titles().len(), r.steps()), (1, steps + 1), "{page:?}");
            let typing = r.h.ui.editing_text();
            if typing {
                r.run("type words");
                let t = r.titles()[0].1.gen_params.text("text").to_string();
                assert!(t.contains("words"), "{page:?} {inspector}: {t}");
            }
            assert!(typing || page == Page::Media || page == Page::Audio, "{page:?} {inspector}: nothing to type into\n{}", r.h.dump());
        }
    }
}
#[test]
fn without_a_timeline_it_says_why() {
    let mut r = Rig::of(Page::Edit, Lang::Zh, (1728.0, 1117.0), false);
    let steps = r.steps();
    let why = r.h.ui.cmds.reason("title.add").map(str::to_string).expect("a reason");
    assert!(why.contains("时间线"), "{why}");
    r.run("key ctrl+t");
    assert_eq!(r.steps(), steps);
    assert!(r.sh.s.notices.iter().any(|n| n.text.contains(&why)) || r.h.dump().contains(&why), "{}", r.h.dump());
    let e = r.agent("command_run", json!({"id": "title.add"})).unwrap_err();
    assert!(e.contains("timeline") || e.contains("时间线"), "{e}");
}
/// A locked top track is left alone: the title goes above it. With every track locked the reason is said.
#[test]
fn over_a_locked_track() {
    let mut r = Rig::new(Page::Edit);
    r.call("track", json!({"op": "add", "kind": "video"}));
    r.call("param_set", json!({"target": "track:V2", "values": {"locked": true}}));
    r.settle();
    r.run("command title.add");
    let (track, n) = (r.titles()[0].0, r.seq().video.len());
    assert!(track == 2 && n == 3 && r.seq().video[1].clips.is_empty(), "V{} of {n}", track + 1);
    let mut r = Rig::new(Page::Edit);
    r.call("param_set", json!({"target": "track:V1", "values": {"locked": true}}));
    r.settle();
    let (steps, said) = (r.steps(), r.sh.s.notices.len());
    r.run("command title.add");
    // it is on a track of its own, or it says what is in the way; never nothing
    match r.titles().as_slice() {
        [(track, _)] => assert!(*track == 1 && r.steps() == steps + 1),
        _ => assert!(r.steps() == steps && r.sh.s.notices.len() > said, "nothing, and no word"),
    }
}
#[test]
fn the_palette_finds_it_by_the_words_people_look_for() {
    let mut r = Rig::new(Page::Edit);
    for q in ["文字", "标题", "字", "text", "title", "添加标题"] {
        let v = r.found(q);
        assert!(v.first().is_some_and(|x| x.contains("title.add")), "{q}: {:?}", &v[..v.len().min(8)]);
    }
    for q in ["字幕", "subtitle", "caption"] {
        let v = r.found(q);
        assert!(v.iter().take(3).any(|x| x.contains("subtitle.add")), "{q}: {:?}", &v[..v.len().min(8)]);
    }
    // with words it is the title with these words
    let steps = r.steps();
    r.run("key cmd+k\ntype 添加标题 海边\nkey enter");
    assert_eq!((r.titles()[0].1.gen_params.text("text"), r.steps()), ("海边", steps + 1));
}
/// What fits stands in the bar, the rest in its menu; the title is in the bar at the sizes people use, the marker beside it.
#[test]
fn the_bar_has_it_at_every_size() {
    for lang in [Lang::Zh, Lang::En] {
        for (w, h) in [(1280.0, 800.0), (1440.0, 900.0), (1728.0, 1117.0), (2560.0, 1440.0)] {
            let mut r = Rig::of(Page::Edit, lang, (w, h), true);
            let bar = r.all(|n| n.path.contains("editbar/") && !n.command.is_empty());
            let names: Vec<&str> = bar.iter().map(|n| n.command.as_str()).collect();
            assert!(names.contains(&"title.add") && names.contains(&"marker.add"), "{lang:?} {w}: {names:?}");
            for p in bar.windows(2) {
                assert!(p[0].rect.r() <= p[1].rect.x + 0.5, "{lang:?} {w}: {} {}", p[0].command, p[1].command);
            }
            let zoom = r.one("zoom", |n| n.path.ends_with("editbar/fit")).rect;
            assert!(bar.iter().all(|n| n.rect.r() <= zoom.x), "{lang:?} {w}");
            let more = r.all(|n| n.path.ends_with("editbar/more"));
            assert_eq!(more.is_empty(), names.len() == 11, "{lang:?} {w}: {names:?}");
            if let Some(m) = more.first() {
                r.press(m.rect.center(), MouseButton::Left);
                let menu: Vec<String> = r.all(|n| n.role == Role::MenuItem).into_iter().map(|n| n.command).collect();
                assert_eq!(menu.len() + names.len(), 11, "{menu:?}");
                assert!(menu.iter().all(|c| !names.contains(&c.as_str())), "{menu:?} {names:?}");
            }
            println!("{lang:?} {w}: {} in the bar", names.len());
        }
    }
}
/// The Inspector of a preset has its category in the language of the interface.
#[test]
fn a_category_is_named_in_the_language_of_the_interface() {
    for (lang, want) in [(Lang::Zh, "标题"), (Lang::En, "Titles")] {
        let mut r = Rig::of(Page::Edit, lang, (1728.0, 1117.0), true);
        r.sh.s.sel.set([Obj::Preset("title:basic".into())]);
        r.sh.s.sel.lead = Some(Obj::Preset("title:basic".into()));
        r.settle();
        assert!(r.all(|n| n.path.contains("/category")).iter().any(|n| n.value == want), "{lang:?}: {}", r.h.dump());
    }
    set_thread_lang(Some(Lang::Zh));
    let all = schemas::VIDEO_FX.iter().chain(schemas::AUDIO_FX).chain(schemas::TRANSITIONS).chain(schemas::GENERATORS).chain([schemas::title()]);
    let foreign: Vec<&str> = all.map(|s| s.category).filter(|c| pn_views::inspector::fx::category(c).chars().all(|x| x.is_ascii())).collect();
    assert!(foreign.is_empty(), "{foreign:?}");
}
