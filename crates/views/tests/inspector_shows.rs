//! What the Inspector shows and when it moves: a press in it leaves everything under the pointer where it is (I-10); what became the subject
//! in any other way comes into view (G-07, G-18).
use pn_base::{FrameRate, Id, Time, vec2};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Node as UiNode, Rect, Role, Ui, rect};
use pn_views::inspector::What;
use pn_views::session::Page;
use pn_views::shell::Shell;
use pn_views::{Obj, ObjDrag};
use serde_json::json;
use std::sync::Arc;

fn project() -> Project {
    let mut p = Project { next_id: 5000, ..Default::default() };
    let mut m = MediaItem { id: 7, name: "A001".into(), path: "/no/A001.mov".into(), ..Default::default() };
    m.info.video.push(VideoStream { codec: "hevc".into(), width: 3840, height: 2160, bit_depth: 10, chroma: 420, rate: FrameRate::new(25, 1), frames: 1000, duration: Time::SECOND * 40, ..Default::default() });
    m.info.audio.push(AudioStream { codec: "pcm24".into(), sample_rate: 48000, channels: 2, bit_depth: 24, ..Default::default() });
    m.info.duration = Time::SECOND * 40;
    p.add_media(m);
    let clip = |id: Id, at: i64| Clip { id, kind: ClipKind::Media, media: 7, name: format!("C{id:03}"), start: Time::SECOND * at, dur: Time::SECOND * 4, ..Default::default() };
    let mut a = clip(11, 1);
    a.link = 5;
    let n = Node { id: 401, kind: NodeType::Corrector, inputs: vec![0], ..Default::default() };
    a.grade = Some(Arc::new(Grade { nodes: vec![n], ..Default::default() }));
    a.fx = vec![Effect::new(100, "gaussian_blur"), Effect::new(101, "glow")];
    let track = |id: Id, kind: TrackKind, v: Vec<Clip>| Arc::new(Track { id, kind, clips: v.into_iter().map(Arc::new).collect(), ..Default::default() });
    let q = |id: Id, name: &str, v: Vec<Clip>| Sequence {
        id,
        name: name.into(),
        width: 1920,
        height: 1080,
        rate: FrameRate::new(25, 1),
        video: vec![track(id + 1, TrackKind::Video, v)],
        audio: vec![track(id + 2, TrackKind::Audio, vec![Clip { link: if id == 900 { 5 } else { 0 }, ..clip(id + 3, 1) }]), track(id + 4, TrackKind::Audio, vec![])],
        ..Default::default()
    };
    p.active_sequence = p.add_sequence(q(900, "EP01", vec![a, clip(12, 5)]));
    p.add_sequence(q(920, "EP02", vec![]));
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
        pn_ui::i18n::set_thread_lang(Some(pn_ui::i18n::Lang::En));
        let _home = pn_base::Home::new();
        let sh = Shell::new(App::new(Engine::with(Document::new(project()))));
        sh.s.app.engine.looks.library_now(&sh.s.app.engine.doc.snapshot());
        let mut r = Rig { sh, h: Headless::new(1728.0, 1117.0, 1.0), _home };
        r.sh.s.page = page;
        r.sh.s.begin_frame();
        r.sh.s.place_playhead(Time::SECOND * 3, false);
        r.settle();
        r
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..50 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.dump().lines().take(80).collect::<Vec<_>>().join("\n")));
        self.settle();
    }
    fn choose(&mut self, sel: Obj) {
        self.sh.s.sel.set([sel.clone()]);
        self.sh.s.sel.lead = Some(sel);
        self.sh.s.sub.clear();
        self.sh.s.held = true;
        self.settle();
    }
    fn panel(&self) -> Rect {
        self.h.tree().nodes.iter().find(|n| n.role == Role::Panel && n.path.ends_with("/inspector/panel")).unwrap().rect
    }
    fn all(&self, f: impl Fn(&UiNode) -> bool) -> Vec<UiNode> {
        self.h.tree().nodes.iter().filter(|n| f(n)).cloned().collect()
    }
    fn seen(&self, n: &UiNode) -> bool {
        n.visible.h >= n.rect.h - 1.0 && n.rect.h > 0.0
    }
    fn what(&self) -> What {
        What::of(&self.sh.s)
    }
    /// Header and hint line name one target (G-05).
    #[track_caller]
    fn same_target(&self) {
        let head = self.all(|n| n.path.ends_with("header/target"))[0].label.clone();
        let hint = self.all(|n| n.path.ends_with("bottom/hint"))[0].label.clone();
        assert!(hint == head || hint.ends_with(&format!(" · {head}")), "hint line '{hint}', header '{head}', {:?}", self.sh.s.path());
    }
    /// The panel starts at its top.
    fn top(&mut self) {
        let p = self.panel();
        let s = self.h.tree().nodes.iter().find(|n| n.path.ends_with("inspector/body/scroll")).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{p:?}"));
        self.run(&format!("scroll {s} 0 20000"));
    }
    /// Every section of the Inspector is open.
    fn open(&mut self) {
        for _ in 0..4 {
            for k in pn_views::inspector::grid::known(&mut self.h.ui) {
                self.h.ui.persist.set_bool(&format!("section/{k}"), true);
            }
            self.settle();
        }
        self.top();
    }
}
/// The panel of a timeline stays when a number of its main output is pressed, and a keyframe of it, and it is the shown timeline's.
#[test]
fn a_timeline_stays_with_its_main_output() {
    let mut r = Rig::new(Page::Edit);
    let tl = Obj::Timeline(900);
    r.choose(tl.clone());
    r.open();
    r.sh.s.set_sub(Obj::Param("master.volume".into()));
    r.settle();
    assert_eq!(r.what(), What::Objects(tl.kind(), vec![tl.clone()]), "a number");
    r.same_target();
    assert_eq!(r.sh.s.path(), [tl.clone(), Obj::Bus(0), Obj::Param("master.volume".into())]);
    // the element of the path leads to the main output itself
    r.run("click header/path/1");
    assert_eq!(r.sh.s.sel.to_vec(), [Obj::Bus(0)]);
    r.choose(tl.clone());
    r.sh.s.set_sub(Obj::Param("master.volume".into()));
    r.settle();
    r.sh.s.app.call(&Ctx::none(), "keyframe", json!({"op": "add", "target": "master", "param": "volume", "at": "2.0", "v": -3})).unwrap();
    r.settle();
    r.sh.s.set_sub(Obj::Key("master.volume".into(), Time::SECOND * 2));
    r.settle();
    assert_eq!(r.what(), What::Objects(tl.kind(), vec![tl.clone()]), "a keyframe");
    // another timeline has no part in the main output that is heard
    r.choose(Obj::Timeline(920));
    r.sh.s.set_sub(Obj::Param("master.volume".into()));
    r.settle();
    let other = Obj::Timeline(920);
    assert_ne!(r.what(), What::Objects(other.kind(), vec![other.clone()]), "not of this timeline");
    r.choose(tl);
    r.sh.s.sel.set([Obj::Timeline(900), other]);
    r.sh.s.set_sub(Obj::Param("master.volume".into()));
    r.settle();
    assert!(matches!(r.what(), What::Objects(k, _) if k == Obj::Bus(0).kind()), "several timelines show no main output: {:?}", r.what());
}
/// Values of another object in the panel of the target: its sound, the colour of the project.
#[test]
fn one_target_in_header_and_hint_line() {
    let mut r = Rig::new(Page::Edit);
    for (o, a) in [(Obj::Clip(11), "clip:903.volume"), (Obj::Clip(11), "clip:11.opacity"), (Obj::Timeline(900), "project.output"), (Obj::Timeline(900), "timeline:900.rate"), (Obj::Track(902), "track:A1.volume")] {
        r.choose(o.clone());
        r.sh.s.set_sub(Obj::Param(a.into()));
        r.settle();
        r.same_target();
        assert_eq!(r.sh.s.path().first(), Some(&o));
    }
}
/// Whoever sets the subject, and whatever was selected before: every object with every parameter, key, point and part, on every page that has
/// a header of its own.
#[test]
fn one_target_whoever_set_the_subject() {
    let key = |a: &str| Obj::Key(a.into(), Time::SECOND);
    let subs = [
        Obj::Param("track:A1.volume".into()), Obj::Param("track:A2.eq".into()), Obj::Point("track:A1.eq".into(), 2), key("track:A1.volume"), Obj::Param("track:V1.height".into()),
        Obj::Param("master.volume".into()), key("master.volume"), Obj::Param("clip:11.opacity".into()), Obj::Param("clip:12.opacity".into()), key("clip:12.opacity"),
        Obj::Param("clip:903.volume".into()), Obj::Fx(11, 100), Obj::Param("fx:100.radius".into()), Obj::Node(11, 401), Obj::Node(12, 0), Obj::Node(900, 0), Obj::Param("node:11/1.gain".into()),
        Obj::Param("project.output".into()), Obj::Param("timeline:920.rate".into()), Obj::Param("media:7.rating".into()), Obj::Param("app.memory_gb".into()), Obj::Param("ui:edit/x".into()), Obj::Param("marker:70.name".into()),
        Obj::Param("nothing:1.x".into()),
    ];
    let sels = [None, Some(Obj::Clip(11)), Some(Obj::Clip(12)), Some(Obj::Track(902)), Some(Obj::Bus(0)), Some(Obj::Timeline(900)), Some(Obj::Timeline(920)), Some(Obj::Project), Some(Obj::Media(7)), Some(Obj::App)];
    let mut bad = vec![];
    for page in [Page::Edit, Page::Audio, Page::Media, Page::Deliver] {
        let mut r = Rig::new(page);
        for sel in &sels {
            for sub in &subs {
                match sel {
                    Some(o) => {
                        r.sh.s.sel.set([o.clone()]);
                        r.sh.s.sel.lead = Some(o.clone());
                    }
                    None => r.sh.s.sel.clear(),
                }
                r.sh.s.held = sel.is_some();
                r.sh.s.sub.replace(sub.clone());
                let Rig { sh, h, .. } = &mut r;
                for _ in 0..3 {
                    h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
                }
                let head = r.all(|n| n.path.ends_with("header/target")).first().map(|n| n.label.clone()).unwrap_or_default();
                let hint = r.all(|n| n.path.ends_with("bottom/hint"))[0].label.clone();
                if !(hint == head || hint.ends_with(&format!(" · {head}"))) {
                    bad.push(format!("{page:?} {sel:?} {sub:?}: header '{head}', hint line '{hint}', {:?}", r.sh.s.path()));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} of {}\n{}", bad.len(), 4 * sels.len() * subs.len(), bad.join("\n"));
}
/// A press in the panel never moves it: every parameter, section header and switch that is cut off at an edge or whole.
#[test]
fn a_press_moves_nothing() {
    for (page, o) in [(Page::Edit, Obj::Clip(11)), (Page::Audio, Obj::Track(902)), (Page::Edit, Obj::Timeline(900))] {
        let mut r = Rig::new(page);
        r.choose(o.clone());
        r.open();
        let scroll = r.all(|n| n.path.ends_with("inspector/body/scroll"))[0].path.clone();
        let mut bad = vec![];
        let mut n = 0;
        for step in 0..12 {
            let p = r.panel();
            let list: Vec<UiNode> = r.all(|n| n.role == Role::Group && n.path.contains("inspector/body/scroll/") && !n.addr.is_empty() && n.visible.h > 6.0 && n.visible.w > 60.0);
            // the first, the last and one between
            let pick: Vec<UiNode> = [0, list.len() / 2, list.len().saturating_sub(1)].iter().filter_map(|i| list.get(*i).cloned()).collect();
            for x in pick {
                r.sh.s.sub.clear();
                r.settle();
                let Some(before) = r.h.tree().find(&x.path).map(|n| n.rect.y) else { continue };
                let c = vec2(x.visible.x + 60.0, x.visible.cy());
                if !p.contains(c) {
                    continue;
                }
                n += 1;
                r.run(&format!("mouse {} {}\ndown {} {}\nup {} {}", c.x, c.y, c.x, c.y, c.x, c.y));
                match r.h.tree().find(&x.path).map(|n| n.rect.y) {
                    Some(y) if (y - before).abs() < 0.5 => {}
                    y => bad.push(format!("{step} {o:?} {} at {before} is at {y:?}, {:?}", x.path, r.what())),
                }
                if r.sh.s.sel.lead != Some(o.clone()) {
                    r.choose(o.clone());
                }
            }
            r.run(&format!("scroll {scroll} 0 -300"));
        }
        assert!(n > 8, "{n}");
        assert!(bad.is_empty(), "{} of {n}\n{}", bad.len(), bad.join("\n"));
    }
}
/// What is chosen in a menu that lies over the panel comes into view like what is chosen anywhere.
#[test]
fn a_menu_over_the_panel_shows_what_it_chose() {
    let mut r = Rig::new(Page::Edit);
    r.choose(Obj::Clip(11));
    r.open();
    let row = |r: &Rig| r.all(|n| n.role == Role::Group && n.reset && n.addr == "clip:11.speed");
    assert!(row(&r).first().is_none_or(|n| !r.seen(n)), "the row is out of sight first: {:?}", row(&r).first().map(|n| (n.rect, n.visible)));
    // a menu whose entries lie over the panel, as that of a clip below it
    let p = r.panel();
    {
        let Rig { sh, h, .. } = &mut r;
        let id = pn_ui::prelude::Id::new("test.menu");
        let mut opened = false;
        let mut f = |ui: &mut Ui| {
            if !std::mem::replace(&mut opened, true) {
                ui.open_context_menu(id);
            }
            if let Some(c) = ui.context_menu_at(id, || pn_ui::prelude::Menu::new().cmd("clip.speed")) {
                ui.run(&c);
            }
            sh.ui(ui);
        };
        h.run(&format!("mouse {} {}", p.x + 30.0, p.y + 150.0), &mut |ui: &mut Ui| f(ui)).unwrap();
        h.run("wait 0.3", &mut |ui: &mut Ui| f(ui)).unwrap();
        let e = h.tree().nodes.iter().find(|n| n.role == Role::MenuItem && n.command == "clip.speed").unwrap_or_else(|| panic!("{}", h.dump())).rect;
        assert!(p.contains(vec2(e.cx(), e.cy())), "{p:?} {e:?}");
        h.run(&format!("mouse {} {}\nwait 0.1\ndown {} {}\nwait 0.1\nup {} {}\nwait 0.8", e.cx(), e.cy(), e.cx(), e.cy(), e.cx(), e.cy()), &mut |ui: &mut Ui| f(ui)).unwrap();
    }
    let v = row(&r);
    // its field is open over the clip, which stays the subject (G-07)
    assert!(r.sh.s.sub.is_empty() && r.h.ui.editing_text(), "{:?}", r.sh.s.sub.to_vec());
    assert!(v.first().is_some_and(|n| r.seen(n)), "out of sight: {:?}", v.first().map(|n| (n.rect, n.visible)));
}
/// An effect that is dropped on the panel, or chosen in its own menu, is the subject and in view (G-18).
#[test]
fn a_new_effect_is_seen() {
    let mut r = Rig::new(Page::Edit);
    r.choose(Obj::Clip(11));
    r.open();
    let seen = |r: &Rig| {
        let Some(Obj::Fx(_, id)) = r.sh.s.sub.lead.clone() else { return Err(format!("the subject is {:?}", r.sh.s.sub.to_vec())) };
        let v = r.all(|n| n.role == Role::Group && n.addr == format!("fx:{id}") && n.path.contains("inspector/body"));
        match v.first() {
            Some(n) if r.seen(n) => Ok(()),
            n => Err(format!("{:?}", n.map(|n| (n.path.clone(), n.rect, n.visible)))),
        }
    };
    // dropped on the first rows, the effects are further down
    let p = r.panel();
    {
        let Rig { sh, h, .. } = &mut r;
        let src = rect(20.0, 20.0, 40.0, 20.0);
        let mut f = |ui: &mut Ui| {
            sh.ui(ui);
            ui.overlay(|ui| {
                let id = pn_ui::prelude::Id::new("test.source");
                let o = ui.interact(src, id, pn_ui::prelude::Sense::CLICK | pn_ui::prelude::Sense::DRAG);
                ui.drag_source(&o, || ObjDrag(vec![Obj::Preset("fx:film_grain".into())]), |_, _| {});
            });
        };
        let (x, y) = (p.x + 120.0, p.y + 120.0);
        h.run(&format!("mouse 40 30\ndown 40 30\nmouse 60 60\nmouse {} {}\nmouse {x} {y}\nwait 0.2\nup {x} {y}\nwait 0.6", x - 30.0, y - 30.0), &mut f).unwrap();
    }
    r.settle();
    assert_eq!(r.sh.s.app.engine.doc.snapshot().active().unwrap().clip(11).unwrap().fx.len(), 3, "dropped");
    seen(&r).unwrap_or_else(|e| panic!("dropped: {e}"));
}
/// What people write about takes stands together in the Inspector, for one item or many: typed once, it is one step for all of them; what the file
/// says is seen until somebody writes, and the orientation and first timecode stand with how the file is read.
#[test]
fn takes_are_written_together() {
    let mut r = Rig::new(Page::Edit);
    let mut ids = vec![7];
    for i in 0..2 {
        let mut m = r.sh.s.app.project().media[&7].as_ref().clone();
        (m.id, m.name) = (0, format!("B{i}"));
        m.info.reel = "B001".into();
        let mut id = 0;
        r.sh.s.app.engine.doc.edit("m", "", |p| { id = p.add_media(m.clone()); Ok(()) }).unwrap();
        ids.push(id);
    }
    let has = |r: &Rig, path: &str| r.h.tree().nodes.iter().any(|n| n.path.ends_with(path));
    let value = |r: &Rig, path: &str| r.h.tree().nodes.iter().find(|n| n.path.ends_with(path)).map(|n| n.value.clone()).unwrap_or_else(|| panic!("no {path}\n{}", r.h.dump()));
    r.choose(Obj::Media(ids[1]));
    r.run("click edit/inspector/tabs/metadata");
    assert_eq!(value(&r, "take/reel"), "B001", "what the file says");
    assert!(!has(&r, "take/reel/modified") && ["scene", "shot", "take", "camera"].iter().all(|k| has(&r, &format!("take/{k}/value"))), "{}", r.h.dump());
    r.sh.s.sel.set(ids.iter().map(|i| Obj::Media(*i)).collect::<Vec<_>>());
    r.settle();
    let steps = |r: &Rig| r.sh.s.app.engine.doc.position().0;
    let n = steps(&r);
    let at = r.h.tree().nodes.iter().find(|n| n.path.ends_with("take/scene/value")).unwrap().path.clone();
    r.run(&format!("click {at}\ntype 12\nkey enter"));
    let of = |r: &Rig, f: &str| -> Vec<String> { ids.iter().map(|i| r.sh.s.app.project().media[i].field(f).to_string()).collect() };
    assert_eq!((of(&r, "scene"), steps(&r)), (vec!["12".to_string(); 3], n + 1));
    assert!(has(&r, "take/scene/modified"));
    let at = r.h.tree().nodes.iter().find(|n| n.path.ends_with("take/scene/modified")).unwrap().path.clone();
    r.run(&format!("click {at}"));
    assert_eq!(of(&r, "scene"), vec![String::new(); 3], "and taken out again");
    // how the file is read: the choices in words
    r.choose(Obj::Media(ids[1]));
    r.run("click edit/inspector/tabs/video");
    r.open();
    let at = r.h.tree().nodes.iter().find(|n| n.path.ends_with("decode/rotation/value")).unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
    assert_eq!(value(&r, "decode/rotation"), "As the file says");
    r.run(&format!("click {at}\nwait 0.3"));
    let names: Vec<String> = r.all(|n| n.role == Role::MenuItem).into_iter().map(|n| n.label).collect();
    assert_eq!(names, ["As the file says", "90° clockwise", "180°", "90° counterclockwise"]);
    r.run("key escape");
    r.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, "param_set", json!({"target": format!("media:{}", ids[1]), "values": {"rotation": "90", "start_timecode": "10:00:00:00"}})).unwrap();
    r.settle();
    assert_eq!((value(&r, "decode/rotation").as_str(), value(&r, "decode/start_timecode").as_str()), ("90° clockwise", "10:00:00:00"));
}
/// What a timeline has of its own stands in its Inspector; a clip that does not say how it is scaled shows what the timeline says, and can be given the
/// one that is usual elsewhere.
#[test]
fn a_timeline_is_set_up_in_its_inspector() {
    let mut r = Rig::new(Page::Edit);
    r.choose(Obj::Timeline(900));
    r.open();
    let path = |r: &Rig, end: &str| r.h.tree().nodes.iter().find(|n| n.path.ends_with(end)).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no {end}\n{}", r.h.dump()));
    let value = |r: &Rig, end: &str| r.h.tree().nodes.iter().find(|n| n.path.ends_with(end)).map(|n| n.value.clone()).unwrap_or_else(|| panic!("no {end}\n{}", r.h.dump()));
    assert_eq!(value(&r, "timeline∕format/scaling"), "Fit");
    let at = path(&r, "timeline∕format/scaling/value");
    r.run(&format!("click {at}\nwait 0.3"));
    let names: Vec<(String, String)> = r.all(|n| n.role == Role::MenuItem).into_iter().map(|n| (n.label, n.path)).collect();
    assert_eq!(names.iter().map(|n| n.0.as_str()).collect::<Vec<_>>(), ["Fit", "Fill", "Stretch", "None"]);
    r.run(&format!("click {}\nwait 0.2", names[1].1));
    let q = |r: &Rig| r.sh.s.app.project().seq(900).unwrap().clone();
    assert_eq!(q(&r).scaling, 1);
    // another shape at once: from the list, and the same lying
    let size = |r: &Rig| (q(r).width, q(r).height);
    let at = path(&r, "timeline∕format/size_preset");
    r.run(&format!("click {at}\nwait 0.3\ntype 9:16\nwait 0.2"));
    let tall = r.all(|n| n.path.contains("popup") && n.label.starts_with("1080 × 1920"));
    assert!(tall.len() == 1 && tall[0].label.contains("9:16"), "{}", r.h.dump());
    r.run(&format!("click {}\nwait 0.2", tall[0].path));
    assert_eq!(size(&r), (1080, 1920));
    let turn = path(&r, "timeline∕format/item.swap");
    r.run(&format!("click {turn}\nwait 0.2"));
    assert_eq!(size(&r), (1920, 1080));
    // the colour output is chosen from the list of outputs; peak and targets are numbers
    let outputs = path(&r, "timeline∕color/output/value");
    r.run(&format!("scroll edit/inspector/body/scroll 0 -160\nwait 0.3\nclick {outputs}\nwait 0.3"));
    assert!(r.all(|n| n.role == Role::MenuItem).len() > 4, "{}", r.h.dump());
    r.run("key escape");
    r.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, "timeline", json!({"op": "settings", "timeline": "timeline:900", "values": {"output": "pq", "loudness_lufs": -23}})).unwrap();
    r.settle();
    assert!(value(&r, "timeline∕color/peak_nits").starts_with("1000"), "{}", value(&r, "timeline∕color/peak_nits"));
    assert!(value(&r, "timeline∕audio/loudness_lufs").starts_with("\u{2212}23") || value(&r, "timeline∕audio/loudness_lufs").starts_with("-23"), "{}", value(&r, "timeline∕audio/loudness_lufs"));
    // the bar says what the timeline is shown in
    assert!(r.h.tree().nodes.iter().any(|n| n.path.ends_with("top/pipeline") && n.value.contains("PQ")), "{}", r.h.dump());
    // a clip: what is in use, and its own choice
    r.choose(Obj::Clip(11));
    r.open();
    let fit = |r: &Rig| value(r, "clip∕transform/fit");
    assert_eq!(fit(&r), "Fill", "as the timeline says");
    let at = path(&r, "clip∕transform/fit/value");
    r.run(&format!("click {at}\nwait 0.3"));
    let first = r.all(|n| n.role == Role::MenuItem && n.label == "Fit")[0].path.clone();
    r.run(&format!("click {first}\nwait 0.2"));
    let own = |r: &Rig| q(r).clip(11).unwrap().video.find("fit").map(|p| p.v[0]);
    assert_eq!((own(&r), fit(&r)), (Some(0.0), "Fit".to_string()));
    r.run(&format!("click {}", path(&r, "clip∕transform/fit/modified")));
    assert_eq!((own(&r), fit(&r)), (None, "Fill".to_string()));
}
