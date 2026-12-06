//! Every act of the parameter component, as what it does to the project.
use super::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::prelude::Headless;

/// Clips 11 and 12 on V1 (1 s .. 5 s, 5 s .. 9 s), title 13 on V2, sound 21 on A1 linked to 11.
pub fn session() -> Session {
    crate::strings::register();
    let mut p = Project { next_id: 1000, ..Default::default() };
    let mut m = MediaItem { id: 7, name: "A001".into(), path: "/no/A001.mov".into(), ..Default::default() };
    m.info.video.push(VideoStream { width: 3840, height: 2160, rate: FrameRate::new(25, 1), frames: 1000, duration: Time::SECOND * 40, ..Default::default() });
    m.info.audio.push(AudioStream { sample_rate: 48000, channels: 2, ..Default::default() });
    m.info.duration = Time::SECOND * 40;
    m.info.color_space = "nlog".into();
    m.info.color_reason = "N-Log tag".into();
    m.info.color_confidence = 0.98;
    m.info.meta.insert("camera.model".into(), "NIKON Z f".into());
    p.add_media(m);
    let clip = |id: Id, at: i64, kind: ClipKind| Clip { id, kind, media: if kind == ClipKind::Media { 7 } else { 0 }, name: format!("C{id:03}"), start: Time::SECOND * at, dur: Time::SECOND * 4, ..Default::default() };
    let mut a = clip(11, 1, ClipKind::Media);
    a.link = 5;
    a.fx = vec![Effect::new(31, "gaussian_blur"), Effect::new(32, "film_grain")];
    let mut b = clip(12, 5, ClipKind::Media);
    b.fx = vec![Effect::new(33, "gaussian_blur")];
    b.head = Some(Transition { kind: "dip_to_color".into(), ..Default::default() });
    let mut t = clip(13, 2, ClipKind::Title);
    t.gen_params.set_text("text", "Hello");
    let mut s = clip(21, 1, ClipKind::Media);
    s.link = 5;
    let track = |id: Id, kind: TrackKind, v: Vec<Clip>| Arc::new(Track { id, kind, clips: v.into_iter().map(Arc::new).collect(), ..Default::default() });
    let q = Sequence {
        name: "EP01".into(),
        width: 1920,
        height: 1080,
        rate: FrameRate::new(25, 1),
        video: vec![track(1, TrackKind::Video, vec![a, b]), track(2, TrackKind::Video, vec![t])],
        audio: vec![track(3, TrackKind::Audio, vec![s])],
        ..Default::default()
    };
    let id = p.add_sequence(q);
    p.active_sequence = id;
    Session::new(App::new(Engine::with(Document::new(p))))
}
struct Rig {
    s: Session,
    h: Headless,
}
impl Rig {
    fn new() -> Rig {
        let mut r = Rig { s: session(), h: Headless::new(400.0, 300.0, 1.0) };
        r.on(|s, ui| {
            ui.cmds.register(crate::registry::CMDS);
            s.place_playhead(Time::SECOND * 3, false);
        });
        r
    }
    /// One frame in which something happens once.
    fn on(&mut self, f: impl FnOnce(&mut Session, &mut Ui)) {
        let (s, mut f) = (&mut self.s, Some(f));
        self.h.step(1.0 / 60.0, &mut |ui| {
            s.begin_frame();
            if let Some(f) = f.take() {
                f(s, ui);
            }
            s.end_frame();
        });
    }
    fn act(&mut self, objs: &[Obj], t: Table, id: &str, a: ParamAct) {
        self.on(|s, ui| {
            let mut p = Params::table(s, objs, t, |_| true).expect("parameters");
            assert!(p.index(id).is_some(), "{id}");
            p.with_ui(ui);
            p.push(id, a);
            p.flush(ui, s);
        })
    }
    fn set(&mut self, objs: &[Obj], t: Table, id: &str, v: [f32; 4], comps: u8, phase: EditPhase) {
        self.act(objs, t, id, ParamAct::Set { v, comps, delta: None, phase })
    }
    /// Shown values of a parameter.
    fn v(&mut self, objs: &[Obj], t: Table, id: &str) -> [f32; 4] {
        self.s.begin_frame();
        let p = Params::table(&self.s, objs, t, |_| true).expect("parameters");
        p.val_of(id).expect("value").v
    }
    fn clip(&self, i: Id) -> ClipRef {
        self.s.app.engine.doc.snapshot().active().unwrap().clip(i).unwrap().clone()
    }
    fn video(&self, i: Id, id: &str) -> [f32; 4] {
        let c = self.clip(i);
        c.video.value(schemas::clip_video(), id, c.local_time(Time::SECOND * 3))
    }
    fn bytes(&self) -> String {
        serde_json::to_string(&*self.s.app.engine.doc.snapshot()).unwrap()
    }
    fn steps(&self) -> usize {
        self.s.app.engine.doc.history().len()
    }
    fn undo(&self) -> bool {
        self.s.app.engine.doc.undo()
    }
}
const A: Obj = Obj::Clip(11);
const B: Obj = Obj::Clip(12);
fn f(x: f32) -> [f32; 4] {
    [x, 0.0, 0.0, 0.0]
}

#[test]
fn values_are_shown_in_their_units_and_stored_in_the_models() {
    let mut r = Rig::new();
    let before = r.bytes();
    r.set(&[A], Table::Main, "zoom", [150.0, 150.0, 0.0, 0.0], 3, EditPhase::Once);
    assert_eq!(r.video(11, "zoom")[..2], [1.5, 1.5]);
    assert_eq!(r.v(&[A], Table::Main, "zoom")[..2], [150.0, 150.0]);
    assert!(r.s.app.engine.doc.undo_label().unwrap().ends_with("C011"));
    assert!(r.undo());
    assert_eq!(r.bytes(), before, "undo is byte-identical");
    // fades are counted in frames
    r.set(&[A], Table::Own, "fade_in", f(25.0), 1, EditPhase::Once);
    assert_eq!(r.clip(11).fade_in, Time::SECOND);
    assert_eq!(r.v(&[A], Table::Own, "fade_in")[0], 25.0);
    // degrees, decibels and pixels are what they are
    r.set(&[A], Table::Main, "rotation", f(45.0), 1, EditPhase::Once);
    assert_eq!(r.video(11, "rotation")[0], 45.0);
    r.set(&[Obj::Clip(21)], Table::Audio, "volume", f(-6.0), 1, EditPhase::Once);
    assert_eq!(r.clip(21).audio.float(schemas::clip_audio(), "volume", Time::ZERO), -6.0);
}
#[test]
fn a_drag_is_one_step_and_esc_takes_it_back() {
    let mut r = Rig::new();
    let (before, n) = (r.bytes(), r.steps());
    r.set(&[A], Table::Main, "opacity", f(90.0), 1, EditPhase::Begin);
    for x in [80.0, 60.0, 40.0] {
        r.set(&[A], Table::Main, "opacity", f(x), 1, EditPhase::Change);
        assert_eq!(r.video(11, "opacity")[0], x, "live");
    }
    r.set(&[A], Table::Main, "opacity", f(40.0), 1, EditPhase::End);
    assert_eq!((r.steps(), r.video(11, "opacity")[0]), (n + 1, 40.0));
    r.undo();
    assert_eq!(r.bytes(), before);
    r.set(&[A], Table::Main, "opacity", f(10.0), 1, EditPhase::Begin);
    r.set(&[A], Table::Main, "opacity", f(5.0), 1, EditPhase::Change);
    r.set(&[A], Table::Main, "opacity", f(100.0), 1, EditPhase::Cancel);
    assert_eq!(r.bytes(), before, "cancelled");
    assert!(!r.s.dragging());
}
#[test]
fn several_objects_keep_their_differences() {
    let mut r = Rig::new();
    let both = [A, B];
    r.set(&[B], Table::Main, "opacity", f(50.0), 1, EditPhase::Once);
    r.s.begin_frame();
    let p = Params::table(&r.s, &both, Table::Main, |_| true).unwrap();
    let v = p.val_of("opacity").unwrap();
    assert!(v.mixed && (v.lo, v.hi) == (50.0, 100.0) && p.mixed("opacity") && !p.mixed("rotation"));
    let n = r.steps();
    // relative to the beginning of the gesture, whatever the steps were
    let rel = |x: f32, d: f32, phase| ParamAct::Set { v: f(x), comps: 1, delta: Some(f(d)), phase };
    r.act(&both, Table::Main, "opacity", rel(100.0, 0.0, EditPhase::Begin));
    r.act(&both, Table::Main, "opacity", rel(90.0, -10.0, EditPhase::Change));
    r.act(&both, Table::Main, "opacity", rel(75.0, -15.0, EditPhase::Change));
    r.act(&both, Table::Main, "opacity", rel(75.0, 0.0, EditPhase::End));
    assert_eq!((r.video(11, "opacity")[0], r.video(12, "opacity")[0], r.steps()), (75.0, 25.0, n + 1));
    // one more step by key
    r.act(&both, Table::Main, "opacity", rel(80.0, 5.0, EditPhase::Once));
    assert_eq!((r.video(11, "opacity")[0], r.video(12, "opacity")[0]), (80.0, 30.0));
    // an absolute value goes to all of them
    r.set(&both, Table::Main, "opacity", f(60.0), 1, EditPhase::Once);
    assert_eq!((r.video(11, "opacity")[0], r.video(12, "opacity")[0]), (60.0, 60.0));
    // a component that was not touched stays what it is in each of them
    r.set(&[A], Table::Main, "position", [10.0, 20.0, 0.0, 0.0], 3, EditPhase::Once);
    r.set(&[B], Table::Main, "position", [30.0, 40.0, 0.0, 0.0], 3, EditPhase::Once);
    r.set(&both, Table::Main, "position", [5.0, 20.0, 0.0, 0.0], 1, EditPhase::Once);
    assert_eq!((r.video(11, "position")[..2].to_vec(), r.video(12, "position")[..2].to_vec()), (vec![5.0, 20.0], vec![5.0, 40.0]));
    r.undo();
    assert_eq!(r.video(12, "position")[..2], [30.0, 40.0]);
}
#[test]
fn reset_and_disable() {
    let mut r = Rig::new();
    let before = r.bytes();
    r.set(&[A], Table::Main, "opacity", f(40.0), 1, EditPhase::Once);
    let set = r.bytes();
    r.act(&[A], Table::Main, "opacity", ParamAct::Enable(false));
    assert_eq!(r.video(11, "opacity")[0], 100.0, "a disabled parameter is its default (G-29)");
    assert_eq!(r.v(&[A], Table::Main, "opacity")[0], 40.0, "and shows what it was set to");
    r.s.begin_frame();
    let p = Params::table(&r.s, &[A], Table::Main, |_| true).unwrap();
    assert!(p.val_of("opacity").unwrap().off && p.group_off("composite") && p.modified(Some("composite")));
    r.act(&[A], Table::Main, "opacity", ParamAct::Enable(true));
    assert_eq!(r.bytes(), set);
    r.act(&[A], Table::Main, "opacity", ParamAct::Reset);
    assert_eq!(r.bytes(), before);
    // a whole group in one step
    r.set(&[A], Table::Main, "rotation", f(10.0), 1, EditPhase::Once);
    r.set(&[A], Table::Main, "position", [1.0, 2.0, 0.0, 0.0], 3, EditPhase::Once);
    let (n, set) = (r.steps(), r.bytes());
    r.on(|s, ui| {
        let mut p = Params::table(s, &[A], Table::Main, |_| true).unwrap();
        p.enable_group("transform", false);
        p.flush(ui, s);
    });
    assert_eq!((r.steps(), r.video(11, "rotation")[0], r.video(11, "position")[0]), (n + 1, 0.0, 0.0));
    r.undo();
    assert_eq!(r.bytes(), set);
    r.on(|s, ui| {
        let mut p = Params::table(s, &[A], Table::Main, |_| true).unwrap();
        p.reset_group("transform");
        p.flush(ui, s);
    });
    assert_eq!(r.bytes(), before);
}
#[test]
fn keyframes() {
    let mut r = Rig::new();
    r.set(&[A], Table::Main, "opacity", f(80.0), 1, EditPhase::Once);
    r.act(&[A], Table::Main, "opacity", ParamAct::Key);
    assert_eq!(r.clip(11).video.keys("opacity").unwrap().len(), 1);
    r.on(|s, _| s.place_playhead(Time::SECOND * 4, false));
    r.set(&[A], Table::Main, "opacity", f(20.0), 1, EditPhase::Once);
    assert_eq!(r.clip(11).video.keys("opacity").unwrap().len(), 2, "an animated parameter gets a keyframe at the playhead");
    r.on(|s, _| s.place_playhead(Time::SECOND * 18 / 5, false));
    r.s.begin_frame();
    let p = Params::table(&r.s, &[A], Table::Main, |_| true).unwrap();
    let v = p.val_of("opacity").unwrap();
    assert_eq!((v.key, v.prev, v.next, v.v[0]), (KeyState::Between, true, true, 44.0));
    r.act(&[A], Table::Main, "opacity", ParamAct::KeyNext);
    assert_eq!(r.s.f.t, Time::SECOND * 4);
    r.act(&[A], Table::Main, "opacity", ParamAct::KeyPrev);
    assert_eq!(r.s.f.t, Time::SECOND * 3);
    // reset of an animated parameter: the default at the playhead (G-31)
    r.act(&[A], Table::Main, "opacity", ParamAct::Reset);
    let k = r.clip(11).video.keys("opacity").unwrap().clone();
    assert_eq!((k.len(), k[0].v[0], k[1].v[0]), (2, 100.0, 20.0));
    // outside of the clip it says why it cannot be edited (G-06)
    r.on(|s, _| s.place_playhead(Time::SECOND * 20, false));
    r.s.begin_frame();
    let p = Params::table(&r.s, &[A], Table::Main, |_| true).unwrap();
    assert!(p.val_of("opacity").unwrap().reason.is_some() && p.val_of("rotation").unwrap().reason.is_none());
    r.on(|s, _| s.place_playhead(Time::SECOND * 4, false));
    r.act(&[A], Table::Main, "opacity", ParamAct::ClearDrivers);
    assert!(r.clip(11).video.keys("opacity").is_none());
    assert_eq!(r.video(11, "opacity")[0], 20.0, "the value stays (G-28)");
    // the diamond takes a keyframe away again
    r.act(&[A], Table::Main, "rotation", ParamAct::Key);
    r.act(&[A], Table::Main, "rotation", ParamAct::Key);
    assert!(r.clip(11).video.keys("rotation").is_none());
}
#[test]
fn keyframes_of_several_objects_are_half_filled() {
    let mut r = Rig::new();
    r.on(|s, _| s.place_playhead(Time::SECOND * 3, false));
    r.act(&[A], Table::Main, "opacity", ParamAct::Key);
    let state = |r: &mut Rig| {
        r.s.begin_frame();
        Params::table(&r.s, &[A, B], Table::Main, |_| true).unwrap().val_of("opacity").unwrap().key
    };
    assert_eq!(state(&mut r), KeyState::Mixed);
    let n = r.steps();
    r.act(&[A, B], Table::Main, "opacity", ParamAct::Key);
    assert_eq!((state(&mut r), r.steps()), (KeyState::On, n + 1));
}
#[test]
fn keyframes_travel_through_the_clipboard() {
    let mut r = Rig::new();
    for (t, v) in [(2, 0.0), (4, 100.0)] {
        r.on(|s, _| s.place_playhead(Time::SECOND * t, false));
        r.act(&[A], Table::Main, "opacity", ParamAct::Key);
        r.set(&[A], Table::Main, "opacity", f(v), 1, EditPhase::Once);
    }
    r.act(&[A], Table::Main, "opacity", ParamAct::Copied);
    let text = pn_ui::prelude::Platform::clipboard_text(r.h.platform()).expect("text");
    assert!(text.contains("\"keyframes\""), "{text}");
    r.act(&[B], Table::Main, "opacity", ParamAct::PasteKeys(text.clone()));
    let k = r.clip(12).video.keys("opacity").unwrap().clone();
    // the same distance to the head of the clip
    assert_eq!(k.iter().map(|k| (k.t, k.v[0])).collect::<Vec<_>>(), [(Time::SECOND, 0.0), (Time::SECOND * 3, 100.0)]);
    // a parameter of another shape refuses them and stays what it is
    let before = r.bytes();
    r.act(&[B], Table::Main, "position", ParamAct::PasteKeys(text));
    assert_eq!(r.bytes(), before);
}
#[test]
fn texts_choices_and_expressions() {
    let mut r = Rig::new();
    let t = Obj::Clip(13);
    r.act(std::slice::from_ref(&t), Table::Content, "text", ParamAct::Text { s: "Two\nlines".into(), phase: EditPhase::Once });
    assert_eq!(r.clip(13).gen_params.text("text"), "Two\nlines");
    // the first entry of the list of fonts means automatic
    let before = r.bytes();
    // resting on a choice shows it and changes nothing
    r.set(&[A], Table::Main, "blend", f(3.0), 1, EditPhase::Change);
    assert_eq!(r.bytes(), before);
    r.set(&[A], Table::Main, "blend", f(0.0), 1, EditPhase::Cancel);
    r.set(&[A], Table::Main, "blend", f(3.0), 1, EditPhase::Once);
    assert_eq!(r.video(11, "blend")[0], 3.0);
    // an expression is evaluated once; out of range it is refused
    r.act(&[A], Table::Main, "opacity", ParamAct::Expr("100/4".into()));
    assert_eq!(r.video(11, "opacity")[0], 25.0);
    let before = r.bytes();
    r.act(&[A], Table::Main, "opacity", ParamAct::Expr("4000".into()));
    assert_eq!(r.bytes(), before);
}
#[test]
fn own_properties_are_parameters() {
    let mut r = Rig::new();
    r.act(&[A, B], Table::Own, "name", ParamAct::Text { s: "Sky".into(), phase: EditPhase::Once });
    assert_eq!((&*r.clip(11).name, &*r.clip(12).name), ("Sky", "Sky"));
    r.set(&[A], Table::Own, "label", f(1.0), 1, EditPhase::Once);
    assert_eq!(r.clip(11).label, LabelColor::Orange);
    r.set(&[A], Table::Own, "enabled", f(0.0), 1, EditPhase::Once);
    assert!(!r.clip(11).enabled);
    r.set(&[A], Table::Own, "reverse", f(1.0), 1, EditPhase::Once);
    assert!(r.clip(11).reverse);
    let m = Obj::Media(7);
    r.s.begin_frame();
    let p = Params::own(&r.s, std::slice::from_ref(&m), |_| true).unwrap();
    let i = p.index("color_space").unwrap();
    assert!(p.value(i).source == Source::Auto && p.desc(i).choices[0].text.contains("N-Log"), "{:?}", p.desc(i).choices[0]);
    let at = p.desc(i).choices.iter().position(|c| c.key == "slog3-sgamut3cine").unwrap();
    r.set(std::slice::from_ref(&m), Table::Own, "color_space", f(at as f32), 1, EditPhase::Once);
    assert_eq!(r.s.app.project().media[&7].color_space_override, "slog3-sgamut3cine");
    r.act(&[m], Table::Own, "color_space", ParamAct::Reset);
    assert_eq!(r.s.app.project().media[&7].color_space_override, "");
    let q = r.s.seq().unwrap().id;
    r.set(&[Obj::Timeline(q)], Table::Own, "size", [1080.0, 1920.0, 0.0, 0.0], 3, EditPhase::Once);
    let s = r.s.app.project().active().unwrap().clone();
    assert_eq!((s.width, s.height), (1080, 1920));
    assert_eq!(LookCtx::of(&{ r.s.begin_frame(); r.s }).size, (1080, 1920));
}
#[test]
fn every_address_leads_back_to_its_parameter() {
    let mut r = Rig::new();
    r.s.begin_frame();
    let s = &r.s;
    let q = s.seq().unwrap().id;
    let all = [
        (A, vec![Table::Main, Table::Own]),
        (Obj::Clip(21), vec![Table::Audio, Table::Own]),
        (Obj::Clip(13), vec![Table::Content]),
        (Obj::Fx(11, 31), vec![Table::Main, Table::Own]),
        (Obj::Transition(12, Edge::Head), vec![Table::Main, Table::Own]),
        (Obj::Track(3), vec![Table::Main, Table::Own]),
        (Obj::Media(7), vec![Table::Own]),
        (Obj::Project, vec![Table::Own]),
        (Obj::Timeline(q), vec![Table::Own]),
        (Obj::Bus(0), vec![Table::Main]),
        (Obj::Job(0), vec![Table::Main]),
    ];
    let mut n = 0;
    for (o, tables) in all {
        for t in tables {
            let p = Params::table(s, std::slice::from_ref(&o), t, |_| true).unwrap_or_else(|| panic!("{o:?} {t:?}"));
            for i in 0..p.count() {
                let a = p.addr(i).to_string();
                let (o2, t2, id) = s.param_at(&a).unwrap_or_else(|| panic!("{a}"));
                assert_eq!((&o2, t2, id.as_str()), (&o, t, p.def(i).id), "{a}");
                let name = title_of(&a, s.seq().map(|q| &**q));
                assert_eq!(name, p.desc(i).name, "{a}");
                assert_eq!(s.subject_at(&a), Obj::Param(a.as_str().into()));
                n += 1;
            }
        }
    }
    assert!(n > 250, "{n}");
    assert_eq!(s.subject_at("fx:31"), Obj::Fx(11, 31));
    assert_eq!(s.object_at("transition:12.head"), Some(Obj::Transition(12, Edge::Head)));
}
#[test]
fn a_locked_track_says_so() {
    let mut r = Rig::new();
    r.s.app.call(&Ctx::none(), "track", json!({"op": "set", "track": "V1", "values": {"locked": true}})).unwrap();
    r.s.begin_frame();
    let p = Params::table(&r.s, &[A], Table::Main, |_| true).unwrap();
    assert!(p.val_of("opacity").unwrap().reason.is_some_and(|x| x.contains("V1")));
}
#[test]
fn pins_belong_to_the_interface() {
    let mut r = Rig::new();
    let before = r.bytes();
    r.act(&[A], Table::Main, "opacity", ParamAct::Pin);
    assert!(pins::is_pinned(&r.h.ui, "clip_video", "opacity"));
    r.act(&[A], Table::Main, "opacity", ParamAct::Pin);
    assert!(pins::all(&r.h.ui).is_empty());
    assert_eq!(r.bytes(), before);
}
#[test]
fn requests_are_passed_on() {
    let mut r = Rig::new();
    r.act(&[A], Table::Main, "opacity", ParamAct::Why);
    let mut got = vec![];
    r.on(|_, ui| got = ui.drain::<ParamRequest>());
    assert!(got.len() == 1 && got[0].addr == "clip:11.opacity" && got[0].act == ParamAct::Why);
}
#[test]
fn a_node_is_made_by_the_first_change() {
    let mut r = Rig::new();
    let n = Obj::Node(11, 0);
    r.set(&[n], Table::Main, "exposure", f(0.5), 1, EditPhase::Once);
    let g = r.clip(11).grade.clone().expect("a grade");
    assert_eq!(g.nodes.len(), 1);
    assert_eq!(g.nodes[0].params.float(schemas::node(), "exposure", Time::ZERO), 0.5);
    r.s.begin_frame();
    let p = Params::of(&r.s, &[Obj::Node(11, g.nodes[0].id)], false, |_| true).unwrap();
    assert_eq!(p.v("exposure")[0], 0.5);
    // several clips: only those that have the node
    assert!(r.undo() && r.clip(11).grade.is_none());
}

/// Sixty clips of several kinds with random values, keyframes and disabled parameters.
fn crowd(seed: u64) -> (Session, Vec<Obj>) {
    let mut s = session();
    let mut x = seed | 1;
    let mut below = move |n: usize| {
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        (x.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize % n
    };
    let mut objs = vec![];
    s.app.engine.doc.edit("x", "", |p| {
        let q = p.active_sequence;
        let (v, a) = (p.sequences[&q].video[0].id, p.sequences[&q].audio[0].id);
        for k in 0..60 {
            let id = p.new_id();
            let kind = [ClipKind::Media, ClipKind::Media, ClipKind::Media, ClipKind::Title, ClipKind::Generator][below(5)];
            let mut c = Clip { id, kind, media: if kind == ClipKind::Media { 7 } else { 0 }, name: format!("N{}", below(2)), start: Time::SECOND * (20 + 4 * k), dur: Time::SECOND * 4, ..Default::default() };
            if kind == ClipKind::Generator {
                c.generator = "solid".into();
            }
            c.label = [LabelColor::None, LabelColor::Blue][below(2)];
            c.enabled = below(3) > 0;
            c.fade_in = Time::SECOND * below(2) as i64;
            c.note = ["", "", "n"][below(3)].into();
            for (set, schema) in [(&mut c.video, schemas::clip_video()), (&mut c.audio, schemas::clip_audio())] {
                for d in schema.defs.iter() {
                    if d.ty == ParamType::Str || below(4) > 0 {
                        continue;
                    }
                    let v = [0, 1, 2, 3].map(|_| d.min.max(-9.0) + (d.max.min(9.0) - d.min.max(-9.0)) * below(3) as f32 / 2.0);
                    let _ = set.set(schema, d.id, v, None);
                    if below(4) == 0 {
                        let _ = set.add_key(schema, d.id, Keyframe::vec(Time::SECOND * below(5) as i64, v));
                    }
                    if below(6) == 0 {
                        let _ = set.set_off(schema, d.id, true);
                    }
                }
            }
            objs.push(Obj::Clip(id));
            let t = if below(4) == 0 { a } else { v };
            p.track_mut(q, t)?.clips.push(Arc::new(c));
        }
        Ok(())
    }).unwrap();
    s.begin_frame();
    (s, objs)
}
/// The table of many objects says what the tables of the single objects say together.
#[test]
fn many_objects_are_read_like_single_ones() {
    for seed in 1..=12 {
        let (mut s, objs) = crowd(seed * 77);
        for at in [1, 50, 120] {
            s.place_playhead(Time::SECOND * at, false);
            s.begin_frame();
            for table in [Table::Main, Table::Audio, Table::Own] {
                let single: Vec<Params> = objs.iter().filter_map(|o| Params::table(&s, std::slice::from_ref(o), table, |_| true)).collect();
                // twice: the second comes from the cache
                for _ in 0..2 {
                    let many = Params::table(&s, &objs, table, |_| true).unwrap();
                    assert_eq!(many.objects(), objs.len());
                    for r in &many.rows {
                        let of: Vec<&Row> = single.iter().filter_map(|p| p.rows.iter().find(|x| x.def.id == r.def.id)).collect();
                        assert_eq!(of.len(), objs.len(), "{table:?} {} is listed although not every object has it", r.def.id);
                        let n = r.def.ty.comps();
                        let mixed = of.iter().any(|x| if r.def.ty == ParamType::Str { x.text != of[0].text } else { x.v[..n] != of[0].v[..n] });
                        // (of one clip that has a fit of its own and one that has that of its timeline, which is the same)
                        let own = r.def.id == "fit" && of.iter().any(|x| x.modified) && of.iter().any(|x| !x.modified);
                        assert_eq!(r.mixed, mixed || own, "seed {seed} {table:?} {}", r.def.id);
                        assert_eq!(r.v, of[0].v, "{table:?} {}", r.def.id);
                        assert_eq!(r.text, of[0].text);
                        if r.def.ty != ParamType::Str {
                            let lo = of.iter().map(|x| x.lo).fold(f32::MAX, f32::min);
                            let hi = of.iter().map(|x| x.hi).fold(f32::MIN, f32::max);
                            assert_eq!((r.lo, r.hi), (lo, hi), "{table:?} {}", r.def.id);
                        }
                        let on = |k: KeyState| of.iter().filter(|x| x.key == k).count();
                        let key = match (on(KeyState::None), on(KeyState::On)) {
                            (n, _) if n == of.len() => KeyState::None,
                            (0, n) if n == of.len() => KeyState::On,
                            (0, 0) => KeyState::Between,
                            _ => KeyState::Mixed,
                        };
                        assert_eq!(r.key, key, "{table:?} {}", r.def.id);
                        assert_eq!((r.prev, r.next), (of.iter().any(|x| x.prev), of.iter().any(|x| x.next)), "{table:?} {}", r.def.id);
                        assert_eq!(r.off, of.iter().all(|x| x.off), "{table:?} {}", r.def.id);
                        assert_eq!(r.outside, of.iter().map(|x| x.outside).sum::<usize>(), "{table:?} {}", r.def.id);
                    }
                    let shared = single[0].rows.iter().filter(|x| single.iter().all(|p| p.rows.iter().any(|y| y.def.id == x.def.id))).count();
                    assert_eq!(many.rows.len(), shared, "{table:?}");
                    for (i, o) in objs.iter().enumerate() {
                        assert_eq!(many.address(i), s.table_addr(o, table));
                    }
                }
            }
        }
    }
}
/// What is kept is used only while nothing it shows has changed.
#[test]
fn kept_tables_follow_every_change() {
    let (mut s, objs) = crowd(5);
    let read = |s: &Session, t: Table, id: &str| Params::table(s, &objs, t, |d| d.id == id).map(|p| (p.rows[0].lo, p.rows[0].hi, p.rows[0].mixed)).unwrap();
    let Obj::Clip(last) = *objs.last().unwrap() else { unreachable!() };
    let q = s.f.p.active_sequence;
    let set = |s: &mut Session, v: f32| {
        s.app.engine.doc.edit("x", "", |p| p.clip_mut(q, last)?.video.set_f(schemas::clip_video(), "opacity", v)).unwrap();
        s.begin_frame();
    };
    set(&mut s, 3.0);
    let a = read(&s, Table::Main, "opacity");
    assert_eq!(read(&s, Table::Main, "opacity"), a);
    set(&mut s, 77.0);
    let single = Params::table(&s, &objs[objs.len() - 1..], Table::Main, |d| d.id == "opacity").unwrap().rows[0].v[0];
    assert!(read(&s, Table::Main, "opacity").1 >= single);
    s.app.engine.doc.undo();
    s.begin_frame();
    assert_eq!(read(&s, Table::Main, "opacity"), a);
    // an animated value follows the playhead
    s.app.engine.doc.edit("x", "", |p| {
        let c = p.clip_mut(q, last)?;
        c.video.add_key(schemas::clip_video(), "rotation", Keyframe::new(Time::ZERO, -300.0))?;
        c.video.add_key(schemas::clip_video(), "rotation", Keyframe::new(Time::SECOND * 4, 300.0))
    }).unwrap();
    s.begin_frame();
    let start = s.seq().unwrap().clip(last).unwrap().start;
    let mut seen = vec![];
    for k in 0..4 {
        s.place_playhead(start + Time::SECOND * k, false);
        s.begin_frame();
        seen.push(read(&s, Table::Main, "rotation"));
    }
    assert!(seen.windows(2).all(|w| w[0] != w[1]), "{seen:?}");
    // another selection is another table
    let few = Params::table(&s, &objs[..30], Table::Main, |_| true).unwrap();
    assert_eq!((few.objects(), Params::table(&s, &objs, Table::Main, |_| true).unwrap().objects()), (30, 60));
}

/// A timeline of 5 tracks of clips with gaps, grades of different length and labels, transitions, links, audio; some clips have nothing.
pub fn mixed() -> Session {
    let mut p = Project::default();
    let r = FrameRate::new(24, 1);
    let mut x = 7u64;
    let mut rnd = |n: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x % n
    };
    let mut lists: Vec<Vec<Arc<Track>>> = vec![vec![], vec![]];
    for k in 0..5 {
        let mut t = Track { id: p.new_id(), kind: if k < 3 { TrackKind::Video } else { TrackKind::Audio }, locked: k == 2, ..Default::default() };
        let mut at = 0;
        for i in 0..24i64 {
            at += if rnd(3) == 0 { 3 } else { 0 };
            let mut c = Clip { id: p.new_id(), start: r.from_frame(at), dur: r.from_frame(10 + rnd(5) as i64), name: format!("c{}", rnd(4)), link: 1 + rnd(30), enabled: rnd(4) != 0, ..Default::default() };
            at = r.to_frame(c.end());
            if rnd(3) > 0 {
                let mut g = Grade::default();
                for _ in 0..1 + rnd(3) {
                    let id = 1 + g.nodes.len() as Id;
                    g.nodes.push(Node { id, label: ["", "A", "Skin"][rnd(3) as usize].into(), enabled: rnd(3) != 0, lut_mix: rnd(2) as f32, ..Default::default() });
                }
                c.grade = Some(Arc::new(g));
            }
            if i > 0 && rnd(4) == 0 {
                c.head = Some(Transition { off: rnd(2) == 0, align: rnd(2) as f32, dur: r.from_frame(2 + rnd(6) as i64), ..Default::default() });
            }
            t.clips.push(Arc::new(c));
        }
        lists[if k < 3 { 0 } else { 1 }].push(Arc::new(t));
    }
    let (video, audio) = (lists.remove(0), lists.remove(0));
    p.active_sequence = p.add_sequence(Sequence { rate: r, video, audio, width: 64, height: 36, ..Default::default() });
    let mut s = Session::new(App::new(Engine::with(Document::new(p))));
    s.begin_frame();
    s
}
/// The values found directly for large selections are those that the commands give.
#[test]
fn own_values_found_at_once_are_the_ones_asked_by_name() {
    let s = mixed();
    let q = s.seq().unwrap().clone();
    let mut targets = vec![];
    for c in q.tracks().flat_map(|t| &t.clips) {
        targets.push(Target::Clip(c.id));
        targets.extend([Target::Transition(c.id, true), Target::Transition(c.id, false)]);
        targets.push(Target::Node(c.id, 0));
        targets.extend(c.grade.iter().flat_map(|g| g.nodes.iter().map(|n| Target::Node(c.id, n.id))));
        targets.push(Target::Node(c.id, 99));
    }
    let mut compared = 0;
    for t in &targets {
        for d in own::table(t).unwrap().defs.iter() {
            let want = own::get(&s.f.p, Some(&q), t, d.id);
            let found = match Found::of(&s, t) {
                Found::Clip(c) => own::clip_value(&s.f.p, c, d.id),
                Found::Node(n) => own::node_value(n, d.id),
                Found::Transition(x) => own::transition_value(x, d.id),
                Found::Other => continue,
            };
            // a transition that is not there: `get` has nothing, and it is asked by name
            assert_eq!(found, want, "{t:?} {}", d.id);
            compared += 1;
        }
    }
    assert!(compared > 1500, "{compared} values compared");
    // two nodes that are the same for certain have the same value
    let nodes: Vec<&Node> = q.tracks().flat_map(|t| &t.clips).filter_map(|c| c.grade.as_ref()).flat_map(|g| &g.nodes).collect();
    let all = [None].into_iter().chain(nodes.iter().map(|n| Some(*n)));
    for a in all.clone() {
        for b in all.clone().take(40) {
            for id in ["label", "enabled", "lut", "lut_mix"] {
                assert!(!own::node_same(a, b, id) || own::node_value(a, id) == own::node_value(b, id), "{id}");
            }
        }
    }
}
/// The many-clips paths of the interface give what the paths for few give.
#[test]
fn large_selections_are_summed_like_small_ones() {
    let mut s = mixed();
    let q = s.seq().unwrap().clone();
    let all: Vec<Id> = q.tracks().flat_map(|t| &t.clips).map(|c| c.id).collect();
    for first in [0usize, 17, 60] {
        for n in [1usize, 5, 8, 9, 30, 120] {
            s.sel.clear();
            for i in all.iter().cycle().skip(first).take(n).copied() {
                s.sel.add(Obj::Clip(i));
            }
            s.hold();
            let picked = s.picked();
            assert_eq!(picked.clips.len(), n.min(all.len()));
            let ids: Vec<Id> = picked.clips.iter().map(|c| c.1.id).collect();
            assert_eq!(ids, s.sel.iter().map(|o| if let Obj::Clip(i) = o { *i } else { unreachable!() }).collect::<Vec<_>>());
            for ((k, c), (pk, t, i)) in picked.clips.iter().zip(picked.places()) {
                assert_eq!((*k, q.list(pk)[t].clips[i].id), (q.list(pk)[t].kind, c.id));
            }
            let objs: Vec<Obj> = s.sel.iter().cloned().collect();
            assert!(picked.is(&objs));
            // the parts of the inspector
            let parts = crate::inspector::clip::parts(&s, &objs);
            let video: Vec<Obj> = objs.iter().filter(|o| matches!(o, Obj::Clip(i) if s.is_video(*i))).cloned().collect();
            assert_eq!(parts.video, video);
            assert_eq!(parts.audio, crate::inspector::clip::audio_clips(&s, &objs));
            // pictures of the target
            let target: Vec<Id> = s.target_video().iter().map(|c| c.id).collect();
            let slow: Vec<Id> = s.target_clips().into_iter().filter(|c| s.is_video(c.id)).map(|c| c.id).collect();
            assert_eq!(target, slow);
            // a node of the timeline's own grade is the same one for every clip
            let o = Obj::Node(q.id, 3);
            let one: Vec<Obj> = objs.iter().filter_map(|x| if let Obj::Clip(i) = x { s.same_part(&o, s.clip_ref(*i)?) } else { None }).collect();
            assert_eq!(s.same_nodes(q.id, 3, objs.iter()).collect::<Vec<_>>(), one);
            assert_eq!(one.len(), objs.len());
            // the same node in the other clips
            for c in picked.clips.iter().filter_map(|c| c.1.grade.as_ref().map(|g| (c.1.id, g.clone()))).take(4) {
                for node in &c.1.nodes {
                    let o = Obj::Node(c.0, node.id);
                    let one: Vec<Obj> = objs.iter().filter_map(|x| if let Obj::Clip(i) = x { s.same_part(&o, s.clip_ref(*i)?) } else { None }).collect();
                    assert_eq!(s.same_nodes(c.0, node.id, objs.iter()).collect::<Vec<_>>(), one);
                }
            }
        }
    }
}
/// A threshold nobody set is the number in use, marked automatic; typing makes it a value, also one that equals the default or what was found; reset
/// goes back; the first keyframe holds it (G-89).
#[test]
fn an_automatic_threshold_is_the_number_in_use() {
    let mut r = Rig::new();
    let added = r.s.app.call(&Ctx::none(), "fx", json!({"op": "add", "target": "clip:11", "type": "halation"})).unwrap().json;
    let fx = added["fx"].as_array().map_or(added["fx"].clone(), |v| v[0].clone());
    let id: Id = fx.as_str().unwrap().trim_start_matches("fx:").parse().unwrap();
    let o = [Obj::Fx(11, id)];
    // N-Log clips at 12.5 times white: 0.65 in what is bright there
    let want = 0.65 * 12.5f32.powf(0.73);
    let shown = |r: &mut Rig| {
        r.s.begin_frame();
        let p = Params::table(&r.s, &o, Table::Main, |_| true).unwrap();
        let i = p.index("threshold").unwrap();
        (p.value(i).v[0], p.value(i).source == Source::Auto, p.rows[i].modified, p.note(i).map(str::to_string), p.rows[i].desc.def[0])
    };
    let (v, auto, modified, note, def) = shown(&mut r);
    assert!((v - want).abs() < 0.01 && auto && !modified && (def - want).abs() < 0.01, "{v} {auto} {modified}");
    assert!(note.as_deref().is_some_and(|n| n.contains("12.5")), "{note:?}");
    assert!(!r.bytes().contains("\"threshold\""), "nothing is stored that nobody set");
    // typing the default of a display makes it a value that stays
    r.set(&o, Table::Main, "threshold", f(0.65), 1, EditPhase::Once);
    let (v, auto, modified, note, _) = shown(&mut r);
    assert!((v - 0.65).abs() < 1e-6 && !auto && modified && note.is_none(), "{v} {auto} {modified} {note:?}");
    let set = r.s.app.engine.doc.snapshot();
    let c = set.active().unwrap().clip(11).unwrap().clone();
    assert!(c.fx.iter().find(|x| x.id == id).is_some_and(|x| !x.params.is_default("threshold")));
    // so does typing what was found
    r.set(&o, Table::Main, "threshold", f(want), 1, EditPhase::Once);
    let (v, auto, modified, ..) = shown(&mut r);
    assert!((v - want).abs() < 0.01 && !auto && modified);
    // reset goes back to what is found, not to the number of the default
    r.act(&o, Table::Main, "threshold", ParamAct::Reset);
    let (v, auto, modified, ..) = shown(&mut r);
    assert!((v - want).abs() < 0.01 && auto && !modified, "{v} {auto} {modified}");
    // the first keyframe holds the number in use
    r.act(&o, Table::Main, "threshold", ParamAct::Key);
    let c = r.clip(11);
    let k = c.fx.iter().find(|x| x.id == id).unwrap().params.keys("threshold").unwrap().clone();
    assert!((k[0].v[0] - want).abs() < 0.01, "{k:?}");
}
/// A part of a fade says under its number how long all of it is, and how much fits beside the other fade; a part of a title says what is not in it.
#[test]
fn parts_say_what_they_are_parts_of() {
    let note = |r: &mut Rig, o: Obj, t: Table, id: &str| {
        r.s.begin_frame();
        let p = Params::table(&r.s, &[o], t, |_| true).expect("parameters");
        let i = p.index(id).expect(id);
        (p.note(i).map(str::to_string), p.rows[i].desc.max)
    };
    let mut r = Rig::new();
    r.set(&[A], Table::Own, "fade_in", f(50.0), 1, EditPhase::Once);
    assert_eq!(note(&mut r, A, Table::Own, "fade_in"), (None, 100.0));
    assert_eq!(note(&mut r, A, Table::Own, "fade_out").1, 50.0);
    let call = |r: &mut Rig, v: Value| r.s.app.call(&Ctx::none(), "edit", v).unwrap().json;
    // (the clip begins at 1 s)
    call(&mut r, json!({"op": "split", "at": "45f", "clips": ["clip:11"], "linked": false}));
    let near = |x: f32, y: f32| assert!((x - y).abs() < 1e-3, "{x} {y}");
    near(r.v(&[A], Table::Own, "fade_in")[0], 20.0);
    let n = note(&mut r, A, Table::Own, "fade_in");
    assert!(n.0.as_ref().is_some_and(|n| n.contains("50 ")), "{n:?}");
    let right = r.s.app.engine.doc.snapshot().active().unwrap().video[0].clips[1].id;
    near(r.v(&[Obj::Clip(right)], Table::Own, "fade_in")[0], 30.0);
    // a number makes it a whole one
    r.set(&[Obj::Clip(right)], Table::Own, "fade_in", f(10.0), 1, EditPhase::Once);
    assert_eq!((note(&mut r, Obj::Clip(right), Table::Own, "fade_in").0, r.clip(right).fade_in_part), (None, Beyond::default()));
    // a title from 2 s on
    r.set(&[Obj::Clip(13)], Table::Content, "anim_in", f(2.0), 1, EditPhase::Once);
    r.set(&[Obj::Clip(13)], Table::Content, "anim_out", f(2.0), 1, EditPhase::Once);
    call(&mut r, json!({"op": "split", "at": "75f", "clips": ["clip:13"]}));
    let t2 = r.s.app.engine.doc.snapshot().active().unwrap().video[1].clips[1].id;
    let n = |r: &mut Rig, c: Id, id: &str| note(r, Obj::Clip(c), Table::Content, id).0;
    assert_eq!((n(&mut r, 13, "anim_in"), n(&mut r, t2, "anim_out")), (None, None));
    assert_eq!(n(&mut r, 13, "anim_out").as_deref(), Some(tr("param.after_cut").text));
    assert_eq!(n(&mut r, t2, "anim_in").as_deref(), Some(tr("param.before_cut").text));
}
/// Keyframes of contrast and saturation that 0.4.x put on the clipboard of the Mac (no `minor`) said the factor; pasted, they are what they were:
/// values as the number of now, handles as steps of it. Those of now and of other parameters stay as they are.
#[test]
fn keys_that_041_copied_are_what_they_were() {
    let more = Factor { k: 1.0, said: pn_model::spoken::Spoken::MORE };
    let then = json!({"pounce": "keyframes", "keys": [{"t": 0.0, "v": [1.2], "handles": [[0.1], [-0.05]]}, {"t": 1.0, "v": [0.5]}], "axes": [1.5, [{"t": 0.0, "v": [0.0]}]]});
    let now = keys_of_04(then, more);
    assert_eq!(now["keys"], json!([{"t": 0.0, "v": [20], "handles": [[10], [-5]]}, {"t": 1.0, "v": [-50]}]), "{now}");
    assert_eq!(now["axes"], json!([50, [{"t": 0.0, "v": [-100]}]]), "{now}");
}
/// Keyframes of contrast that 0.5 copies say the numbers of 0.4 in `keys` (what 0.4.x pastes: the kept factor) and those of now beside them: 0.4.x reads them as
/// they are, 0.5 pastes those of now, and what 0.4.x copies again (no `now`, no version) is brought up to the same.
#[test]
fn keys_that_05_copies_are_read_by_041_as_they_are() {
    let more = Factor { k: 1.0, said: pn_model::spoken::Spoken::MORE };
    let k = vec![pn_model::Keyframe::new(pn_base::Time::ZERO, 1.2), pn_model::Keyframe::new(pn_base::Time::from_secs(1.0), 0.5)];
    let then = key_list(&k, 1, more, pn_base::Time::ZERO, true);
    let now = key_list(&k, 1, more, pn_base::Time::ZERO, false);
    assert_eq!((then[0]["v"].clone(), then[1]["v"].clone(), now[0]["v"].clone(), now[1]["v"].clone()), (json!([1.2]), json!([0.5]), json!([20]), json!([-50])));
    let copied = json!({"pounce": "keyframes", "minor": 8, "keys": then, "now": {"keys": now}});
    assert_eq!(keys_to_paste(copied.clone(), more)["keys"], json!(now));
    // 0.4.x pastes `keys` and copies them again without a version
    let again = json!({"pounce": "keyframes", "keys": copied["keys"]});
    assert_eq!(keys_to_paste(again, more)["keys"][1]["v"], json!([-50]));
}

