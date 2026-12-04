//! What is switched off (G-98): an edit of it switches it on and says so, or is refused with the reason, as the table of the rule says for its
//! kind (`pn_views::awake::RULE`); by hand, by typing, with a key, as a drag, as a command. And every power button names what it switches.
use pn_base::{FrameRate, Id, Time, Vec2, vec2};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{EditPhase, Event, Headless, MouseButton, Node as UiNode, Role, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;

/// A clip with a node (a window in it) and an effect, a clip with sound and an effect on it, a title, a transition, strips with everything.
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
    a.fx = vec![Effect::new(100, "gaussian_blur")];
    let mut b = clip(12, 6, 4);
    b.head = Some(Transition { kind: "cross_dissolve".into(), dur: Time::SECOND, ..Default::default() });
    let mut t = Clip { id: 13, kind: ClipKind::Title, name: "Title".into(), start: Time::SECOND * 10, dur: Time::SECOND * 4, ..Default::default() };
    t.gen_params.set_text("text", "words");
    let mut s = clip(21, 0, 6);
    s.afx = vec![Effect::new(110, "reverb")];
    let track = |id: Id, kind: TrackKind, v: Vec<Clip>| Arc::new(Track { id, kind, clips: v.into_iter().map(Arc::new).collect(), ..Default::default() });
    let mut strip = Track { id: 902, kind: TrackKind::Audio, clips: vec![Arc::new(s)], ..Default::default() };
    strip.afx = vec![Effect::new(120, "de_esser")];
    let mut q = Sequence {
        id: 900,
        name: "EP01".into(),
        width: 1920,
        height: 1080,
        rate: FrameRate::new(25, 1),
        video: vec![track(901, TrackKind::Video, vec![a, b, t])],
        audio: vec![Arc::new(strip)],
        ..Default::default()
    };
    q.markers.push(Marker { id: 70, t: Time::SECOND * 3, name: "here".into(), ..Default::default() });
    p.active_sequence = p.add_sequence(q);
    p
}
struct Rig {
    sh: Shell,
    h: Headless,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
fn call(r: &Rig, tool: &str, a: Value) -> Value {
    r.sh.s.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
impl Rig {
    fn new(page: Page) -> Rig {
        pn_views::strings::register();
        set_thread_lang(Some(Lang::En));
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
        for _ in 0..12 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.dump()));
        self.settle();
    }
    fn event(&mut self, e: Event) {
        self.h.event(e);
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    /// A pull in steps of a hand; the words that stood at the pointer in the middle of it.
    fn pull_words(&mut self, from: Vec2, by: Vec2) -> Vec<String> {
        self.event(Event::MouseMove { pos: from, delta: vec2(0.0, 0.0) });
        self.event(Event::MouseDown { pos: from, button: MouseButton::Left, clicks: 1 });
        for i in 1..=8 {
            self.event(Event::MouseMove { pos: from + by * (i as f32 / 8.0), delta: by * 0.125 });
        }
        let words = self.all(|n| n.path.ends_with("drag.words")).iter().map(|n| n.label.clone()).collect();
        self.event(Event::MouseUp { pos: from + by, button: MouseButton::Left });
        self.settle();
        words
    }
    fn choose(&mut self, o: Obj) {
        self.sh.s.sel.set([o.clone()]);
        self.sh.s.sel.lead = Some(o);
        self.sh.s.sub.clear();
        self.sh.s.held = true;
        self.settle();
    }
    fn all(&self, f: impl Fn(&UiNode) -> bool) -> Vec<UiNode> {
        self.h.tree().nodes.iter().filter(|n| f(n)).cloned().collect()
    }
    #[track_caller]
    fn path(&self, what: &str, f: impl Fn(&UiNode) -> bool) -> String {
        self.all(f).first().unwrap_or_else(|| panic!("no {what}:\n{}", self.h.dump())).path.clone()
    }
    fn p(&self) -> ProjectRef {
        self.sh.s.app.engine.doc.snapshot()
    }
    fn steps(&self) -> usize {
        self.sh.s.app.engine.doc.position().0
    }
    /// What was said since `n` messages.
    fn said(&self, n: usize) -> Vec<String> {
        self.sh.s.notices[n.min(self.sh.s.notices.len())..].iter().map(|x| x.text.clone()).collect()
    }
    fn clip(&self, id: Id) -> ClipRef {
        self.p().active().unwrap().clip(id).unwrap().clone()
    }
}
/// (a) of the review: a parameter that was disabled.
#[test]
fn a_disabled_parameter_comes_on_with_its_value() {
    for how in ["pulled", "typed", "pulled number", "key"] {
        let mut r = Rig::new(Page::Edit);
        r.choose(Obj::Clip(11));
        call(&r, "param_set", json!({"target": "clip:11", "values": {"opacity": 80}}));
        call(&r, "param_set", json!({"target": "clip:11", "values": {"opacity": {"enabled": false}}}));
        r.settle();
        let off = |r: &Rig| r.clip(11).video.is_off("opacity");
        assert!(off(&r));
        let (n, said) = (r.steps(), r.sh.s.notices.len());
        let slider = r.path("slider", |n| n.addr == "clip:11.opacity" && n.role == Role::Slider);
        let value = r.path("value", |n| n.addr == "clip:11.opacity" && n.role == Role::Number);
        match how {
            "pulled" => r.run(&format!("drag {slider} -15 0")),
            "pulled number" => r.run(&format!("drag {value} -20 0")),
            "typed" => r.run(&format!("set {value} 40")),
            _ => {
                r.sh.s.set_sub(Obj::Param("clip:11.opacity".into()));
                r.settle();
                r.run("key [");
            }
        }
        let v = r.clip(11).video.float(schemas::clip_video(), "opacity", Time::ZERO);
        assert!(!off(&r) && v != 80.0, "{how}: off {}, {v}, {:?}", off(&r), r.said(said));
        assert_eq!(r.steps(), n + 1, "{how}");
        let s = r.said(said);
        assert!(s.len() == 1 && s[0].starts_with("Opacity") && s[0].ends_with("is on now, so that you can see the change"), "{how}: {s:?}");
        assert!(r.sh.s.app.engine.doc.undo() && off(&r), "{how}: one undo takes both back");
    }
}
/// What the rule (G-98) says, beside the table in the code: an edit of the thing itself, an edit of something in it.
const SAYS: [(&str, &str, &str); 11] = [
    ("Parameter", "On", "On"),
    ("Group", "On", "On"),
    ("Band", "On", "On"),
    ("Keyframe", "On", "On"),
    ("Node", "On", "Refused"),
    ("Window", "On", "Refused"),
    ("Effect", "On", "Refused"),
    ("Transition", "On", "Refused"),
    ("Clip", "Refused", "Refused"),
    ("Track", "AsItIs", "AsItIs"),
    ("Listed", "AsItIs", "AsItIs"),
];
/// Something that is off, and an edit of it or of something in it.
struct Case {
    kind: &'static str,
    inside: bool,
    /// What a person calls it, in the message.
    name: &'static str,
    /// Commands that switch it off.
    off: Vec<(&'static str, Value)>,
    /// Commands that a person edits with.
    edits: Vec<(&'static str, Value)>,
    /// It is off.
    is: fn(&Rig) -> bool,
}
fn set(target: &str, param: &str, v: Value) -> (&'static str, Value) {
    ("param_set", json!({"target": target, "values": {param: v}}))
}
fn node(r: &Rig) -> Node {
    r.clip(11).grade.as_ref().unwrap().node(401).unwrap().clone()
}
fn strip(r: &Rig) -> Arc<Track> {
    r.p().active().unwrap().audio[0].clone()
}
fn effect(r: &Rig, id: Id) -> Effect {
    let q = r.p().active().unwrap().clone();
    let v = q.tracks().flat_map(|t| t.clips.iter().flat_map(|c| c.fx.iter().chain(&c.afx)).chain(&t.afx)).find(|e| e.id == id).cloned();
    v.unwrap()
}
fn cases() -> Vec<Case> {
    let off = |target: &str, param: &str| set(target, param, json!({"enabled": false}));
    let node_addr = "node:11/401";
    let curve = ("grade", json!({"op": "set_curve", "targets": [node_addr], "curve": "y", "points": [[0.0, 0.0], [0.5, 0.7], [1.0, 1.0]]}));
    let keyed = |n: f64| ("keyframe", json!({"op": "add", "target": "clip:11", "param": "opacity", "at": 2.0, "v": n}));
    let key_off = ("keyframe", json!({"op": "edit", "edits": [{"target": "clip:11", "param": "opacity", "at": 2.0, "enabled": false}]}));
    let in_clip = |v: Vec<(&'static str, Value)>, n: &'static str, id: &'static str, is: fn(&Rig) -> bool| Case { kind: "Clip", inside: true, name: n, off: vec![set(id, "enabled", json!(false))], edits: v, is };
    let mut v = vec![
        Case {
            kind: "Parameter",
            inside: false,
            name: "Opacity · C011",
            off: vec![set("clip:11", "opacity", json!(80)), off("clip:11", "opacity")],
            edits: vec![set("clip:11", "opacity", json!(40)), keyed(30.0), ("keyframe", json!({"op": "edit", "edits": [{"target": "clip:11", "param": "opacity", "at": 2.0, "v": 20, "add": true}]}))],
            is: |r| r.clip(11).video.is_off("opacity"),
        },
        Case {
            kind: "Parameter",
            inside: false,
            name: "Saturation",
            off: vec![set(node_addr, "saturation", json!(1.5)), off(node_addr, "saturation")],
            edits: vec![set(node_addr, "saturation", json!(0.5)), ("grade_node", json!({"op": "set", "node": node_addr, "values": {"saturation": 0.5}}))],
            is: |r| node(r).params.is_off("saturation"),
        },
        Case {
            kind: "Parameter",
            inside: false,
            name: "Opacity · Window 1",
            off: vec![set("window:402", "opacity", json!(50)), off("window:402", "opacity")],
            edits: vec![set("window:402", "opacity", json!(40)), ("grade_node", json!({"op": "window_set", "window": "window:402", "values": {"opacity": 30}}))],
            is: |r| node(r).windows[0].params.is_off("opacity"),
        },
        Case {
            kind: "Parameter",
            inside: false,
            name: "",
            off: vec![set("fx:100", "radius", json!(9)), off("fx:100", "radius")],
            edits: vec![set("fx:100", "radius", json!(20))],
            is: |r| effect(r, 100).params.is_off("radius"),
        },
        Case { kind: "Parameter", inside: false, name: "A1", off: vec![set("track:A1", "volume", json!(-9)), off("track:A1", "volume")], edits: vec![set("track:A1", "volume", json!(-3))], is: |r| strip(r).audio.is_off("volume") },
        Case {
            kind: "Parameter",
            inside: false,
            name: "Title",
            off: vec![set("title:13", "size", json!(90)), off("title:13", "size")],
            edits: vec![set("title:13", "size", json!(60))],
            is: |r| r.clip(13).gen_params.is_off("size"),
        },
        Case {
            kind: "Group",
            inside: false,
            name: "Compressor · A1",
            off: vec![set("track:A1", "comp_on", json!(false))],
            edits: vec![set("track:A1", "comp_threshold", json!(-30)), ("keyframe", json!({"op": "add", "target": "track:A1", "param": "comp_threshold", "at": 2.0}))],
            is: |r| strip(r).audio.float(schemas::track_audio(), "comp_on", Time::ZERO) < 0.5,
        },
        Case {
            kind: "Group",
            inside: false,
            name: "Qualifier",
            off: vec![set(node_addr, "qual_on", json!(false))],
            edits: vec![set(node_addr, "qual_hue", json!([0.2, 0.3])), set(node_addr, "qual_sat", json!([0.2, 0.5]))],
            is: |r| node(r).params.float(schemas::node(), "qual_on", Time::ZERO) < 0.5,
        },
        Case {
            kind: "Group",
            inside: false,
            name: "Title",
            off: vec![set("title:13", "shadow", json!(false))],
            edits: vec![set("title:13", "shadow_blur", json!(9))],
            is: |r| r.clip(13).gen_params.float(schemas::title(), "shadow", Time::ZERO) < 0.5,
        },
        Case {
            kind: "Group",
            inside: false,
            name: "Title",
            off: vec![set("title:13", "d3", json!(false))],
            edits: vec![set("title:13", "d3_depth", json!(9)), set("title:13", "d3_fov", json!(50)), set("title:13", "d3_light_gain", json!(2))],
            is: |r| r.clip(13).gen_params.float(schemas::title(), "d3", Time::ZERO) < 0.5,
        },
        Case {
            kind: "Band",
            inside: false,
            name: "Band 3 · A1",
            off: vec![set("track:A1", "eq_on", json!(true)), set("track:A1", "eq3_type", json!("off"))],
            edits: vec![set("track:A1", "eq3_freq", json!(900)), set("track:A1", "eq3_gain", json!(5))],
            is: |r| strip(r).audio.float(schemas::track_audio(), "eq3_type", Time::ZERO) < 0.5,
        },
        Case {
            kind: "Keyframe",
            inside: false,
            name: "Opacity · C011",
            off: vec![keyed(50.0), ("keyframe", json!({"op": "add", "target": "clip:11", "param": "opacity", "at": 4.0, "v": 10})), key_off],
            edits: vec![
                ("param_set", json!({"target": "clip:11", "values": {"opacity": 40}, "at": 2.0})),
                ("keyframe", json!({"op": "edit", "edits": [{"target": "clip:11", "param": "opacity", "at": 2.0, "v": 20}]})),
                ("keyframe", json!({"op": "edit", "edits": [{"target": "clip:11", "param": "opacity", "at": 2.0, "interp": "hold"}]})),
            ],
            is: |r| r.clip(11).video.keys("opacity").unwrap().iter().any(|k| k.off),
        },
        Case {
            kind: "Node",
            inside: false,
            name: "Node",
            off: vec![set(node_addr, "enabled", json!(false))],
            edits: vec![
                set(node_addr, "gain", json!([1.2, 1.0, 1.0, 1.0])),
                set(node_addr, "lut_mix", json!(0.5)),
                curve.clone(),
                ("keyframe", json!({"op": "add", "target": node_addr, "param": "saturation", "at": 2.0})),
                ("grade_node", json!({"op": "window_add", "node": node_addr, "shape": "circle"})),
                ("grade_node", json!({"op": "set", "node": node_addr, "values": {"contrast": 1.2}})),
            ],
            is: |r| !node(r).enabled,
        },
        Case {
            kind: "Node",
            inside: true,
            name: "Node",
            off: vec![set(node_addr, "enabled", json!(false))],
            edits: vec![
                set("window:402", "center", json!([0.4, 0.4])),
                set("window:402", "invert", json!(true)),
                ("grade_node", json!({"op": "window_set", "window": "window:402", "invert": true})),
                ("grade_node", json!({"op": "window_set", "window": "window:402", "values": {"size": [0.2, 0.2]}})),
                ("keyframe", json!({"op": "add", "target": "window:402", "param": "center", "at": 2.0})),
            ],
            is: |r| !node(r).enabled,
        },
        Case {
            kind: "Window",
            inside: false,
            name: "Window",
            off: vec![set("window:402", "enabled", json!(false))],
            edits: vec![
                set("window:402", "center", json!([0.4, 0.4])),
                set("window:402", "invert", json!(true)),
                set("window:402", "operation", json!("subtract")),
                ("grade_node", json!({"op": "window_set", "window": "window:402", "combine": "subtract"})),
                ("keyframe", json!({"op": "add", "target": "window:402", "param": "center", "at": 2.0})),
            ],
            is: |r| node(r).windows[0].disabled,
        },
        Case {
            kind: "Effect",
            inside: false,
            name: "Gaussian Blur",
            off: vec![set("fx:100", "enabled", json!(false))],
            edits: vec![set("fx:100", "radius", json!(20)), ("keyframe", json!({"op": "add", "target": "fx:100", "param": "radius", "at": 2.0}))],
            is: |r| !effect(r, 100).enabled,
        },
        Case { kind: "Effect", inside: false, name: "Reverb · C021", off: vec![set("fx:110", "enabled", json!(false))], edits: vec![set("fx:110", "mix", json!(20))], is: |r| !effect(r, 110).enabled },
        Case { kind: "Effect", inside: false, name: "A1", off: vec![set("fx:120", "enabled", json!(false))], edits: vec![set("fx:120", "threshold", json!(-20))], is: |r| !effect(r, 120).enabled },
        Case {
            kind: "Transition",
            inside: false,
            name: "Cross Dissolve",
            off: vec![set("transition:12.head", "enabled", json!(false))],
            edits: vec![set("transition:12.head", "type", json!("wipe"))],
            is: |r| r.clip(12).head.as_ref().unwrap().off,
        },
        in_clip(
            vec![
                set("clip:11", "opacity", json!(40)),
                set("clip:11", "position", json!([30.0, 10.0])),
                set("clip:11", "fade_in", json!(1.0)),
                keyed(30.0),
                set(node_addr, "gain", json!([1.2, 1.0, 1.0, 1.0])),
                curve.clone(),
                set("window:402", "center", json!([0.4, 0.4])),
                set("fx:100", "radius", json!(20)),
                ("lut", json!({"op": "apply", "targets": [node_addr], "lut": ""})),
                ("grade", json!({"op": "auto", "clips": ["clip:11"]})),
            ],
            "C011",
            "clip:11",
            |r| !r.clip(11).enabled,
        ),
        in_clip(vec![set("transition:12.head", "type", json!("wipe"))], "C012", "clip:12", |r| !r.clip(12).enabled),
        in_clip(vec![set("title:13", "size", json!(60)), set("title:13", "text", json!("other")), set("title:13", "shadow_blur", json!(4))], "Title", "clip:13", |r| !r.clip(13).enabled),
        in_clip(vec![set("clip:21", "volume", json!(-6)), set("clip:21", "pan", json!(0.3)), set("fx:110", "mix", json!(20))], "C021", "clip:21", |r| !r.clip(21).enabled),
        Case {
            kind: "Track",
            inside: false,
            name: "",
            off: vec![set("track:A1", "enabled", json!(false))],
            edits: vec![set("track:A1", "volume", json!(-6)), set("fx:120", "threshold", json!(-20)), set("clip:21", "volume", json!(-6))],
            is: |r| strip(r).muted,
        },
        Case {
            kind: "Track",
            inside: true,
            name: "",
            off: vec![set("track:V1", "enabled", json!(false))],
            edits: vec![set("clip:11", "opacity", json!(40)), set(node_addr, "saturation", json!(0.5)), set("fx:100", "radius", json!(20))],
            is: |r| r.p().active().unwrap().video[0].muted,
        },
        Case {
            kind: "Listed",
            inside: false,
            name: "",
            off: vec![set("marker:70", "enabled", json!(false))],
            edits: vec![set("marker:70", "name", json!("there")), set("marker:70", "time", json!(2.0))],
            is: |r| r.p().active().unwrap().markers[0].off,
        },
        Case {
            kind: "Listed",
            inside: true,
            name: "",
            off: vec![set("timeline:900", "enabled", json!(false))],
            edits: vec![set("clip:11", "opacity", json!(40)), set("timeline:900", "name", json!("EP02"))],
            is: |r| r.p().active().unwrap().off,
        },
    ];
    // names, marks, lengths: as they are, whatever is off
    for (what, target) in [("Clip", "clip:11"), ("Clip", "clip:13")] {
        let is: fn(&Rig) -> bool = if target == "clip:11" { |r| !r.clip(11).enabled } else { |r| !r.clip(13).enabled };
        v.push(Case { kind: what, inside: false, name: "as it is", off: vec![set(target, "enabled", json!(false))], edits: vec![set(target, "name", json!("other")), set(target, "label", json!("orange"))], is });
    }
    v.push(Case {
        kind: "Transition",
        inside: false,
        name: "as it is",
        off: vec![set("transition:12.head", "enabled", json!(false))],
        edits: vec![set("transition:12.head", "duration", json!(0.5))],
        is: |r| r.clip(12).head.as_ref().unwrap().off,
    });
    v.push(Case { kind: "Node", inside: false, name: "as it is", off: vec![set(node_addr, "enabled", json!(false))], edits: vec![set(node_addr, "label", json!("skin"))], is: |r| !node(r).enabled });
    v.push(Case { kind: "Window", inside: false, name: "as it is", off: vec![set("window:402", "enabled", json!(false))], edits: vec![set("window:402", "name", json!("face"))], is: |r| node(r).windows[0].disabled });
    v
}
/// Every way a command of a person comes: at once, as a drag, as a drag that is taken back in the middle.
#[derive(Copy, Clone, Debug, PartialEq)]
enum Way {
    Once,
    Drag,
    Esc,
}
impl Rig {
    fn act(&mut self, way: Way, tool: &str, a: &Value) {
        let Rig { sh, h, .. } = self;
        let mut go = |phase: Option<EditPhase>| {
            let mut once = true;
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
                sh.ui(ui);
                match (std::mem::take(&mut once), phase) {
                    (false, _) => {}
                    (_, None) => drop(sh.s.run(ui, tool, a.clone())),
                    (_, Some(p)) => sh.s.set(ui, p, "edit", tool, a.clone()),
                }
            });
        };
        match way {
            Way::Once => go(None),
            _ => {
                go(Some(EditPhase::Begin));
                go(Some(EditPhase::Change));
                go(Some(if way == Way::Drag { EditPhase::End } else { EditPhase::Cancel }));
            }
        }
        self.settle();
    }
}
#[test]
fn each_kind_of_thing_that_is_off_has_one_answer_to_every_edit() {
    let mut wrong: Vec<String> = vec![];
    for case in cases() {
        let says = SAYS.iter().find(|s| s.0 == case.kind).unwrap();
        let answer = match (case.name, case.inside) {
            ("as it is", _) => "AsItIs",
            (_, false) => says.1,
            (_, true) => says.2,
        };
        for (tool, a) in &case.edits {
            for way in [Way::Once, Way::Drag, Way::Esc] {
                let mut r = Rig::new(Page::Edit);
                for (t, x) in &case.off {
                    call(&r, t, x.clone());
                }
                r.settle();
                let at = format!("{} {}, {tool} {a}, {way:?}", case.kind, if case.inside { "inside" } else { "itself" });
                assert!((case.is)(&r), "{at}: it is off before");
                let (before, steps, said) = (r.p(), r.steps(), r.sh.s.notices.len());
                // (an edit that commands refuse proves nothing: it goes through where nothing is off)
                r.act(way, tool, a);
                let (off, n, m) = ((case.is)(&r), r.steps() - steps, r.said(said));
                let same = Arc::ptr_eq(&before, &r.p()) || serde_json::to_value(&*before).unwrap() == serde_json::to_value(&*r.p()).unwrap();
                let ok = match (answer, way) {
                    (_, Way::Esc) if answer != "Refused" => same && off && n == 0 && m.is_empty(),
                    ("On", _) => {
                        let fine = !off && n == 1 && m.len() == 1 && m[0].contains(case.name) && m[0].contains(" on now, so that you can ");
                        fine && r.sh.s.app.engine.doc.undo() && (case.is)(&r)
                    }
                    ("Refused", _) => same && off && n == 0 && m.len() == 1 && m[0].contains(case.name) && m[0].ends_with("is off: switch it on first"),
                    _ => !same && off && n == 1 && m.is_empty(),
                };
                if !ok {
                    wrong.push(format!("{at}: {answer}, but off {off}, steps {n}, same {same}, {m:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
}
/// The table in the code is the one the rule says, and each thing in it was gone over above, with each answer it has.
#[test]
fn the_rule_is_one_table_and_all_of_it_is_gone_over() {
    let code: Vec<[String; 3]> = pn_views::awake::RULE.iter().map(|(w, i, o)| [format!("{w:?}"), format!("{i:?}"), format!("{o:?}")]).collect();
    let says: Vec<[String; 3]> = SAYS.iter().map(|s| [s.0.into(), s.1.into(), s.2.into()]).collect();
    assert_eq!(code, says);
    let v = cases();
    for (kind, itself, inside) in SAYS {
        assert!(v.iter().any(|c| c.kind == kind), "{kind} has no case");
        if inside != itself && kind != "Window" && kind != "Effect" && kind != "Transition" {
            assert!(v.iter().any(|c| c.kind == kind && c.inside), "{kind} has no case of an edit in it");
        }
    }
}
/// Where a hand takes hold, and where it pulls.
fn grip(r: &Rig, how: &str) -> (Vec2, Vec2) {
    let at = |what: &str, f: &dyn Fn(&UiNode) -> bool| r.all(|n| f(n)).first().unwrap_or_else(|| panic!("no {what}:\n{}", r.h.dump())).rect.center();
    match how {
        "slider" => (at(how, &|n| n.addr == "clip:11.opacity" && n.role == Role::Slider), vec2(-30.0, 0.0)),
        "number" => (at(how, &|n| n.addr == "clip:11.opacity" && n.role == Role::Number), vec2(-30.0, 0.0)),
        "wheel" => (at(how, &|n| n.addr.ends_with(".gain") && n.path.ends_with("puck")), vec2(30.0, -20.0)),
        "curve" => (at(how, &|n| n.path.ends_with("curves/curves")), vec2(10.0, -60.0)),
        "outline" => (at(how, &|n| n.path.ends_with("window.402/body")) + vec2(60.0, 60.0), vec2(50.0, 20.0)),
        "edge" => (at(how, &|n| n.path.ends_with("window.402/right")), vec2(-50.0, 0.0)),
        "volume" => (at(how, &|n| n.addr == "clip:21.volume" && n.role == Role::Slider), vec2(-30.0, 0.0)),
        "blur" => (at(how, &|n| n.addr == "fx:100.radius" && n.role == Role::Slider), vec2(20.0, 0.0)),
        _ => panic!("{how}"),
    }
}
/// By hand, where the review found silence (R5): why nothing moves stands at the pointer as long as the hand pulls, one message says it, the
/// model is as it was; and what is switched on says so.
#[test]
fn a_pull_of_what_is_off_moves_it_or_says_why_not() {
    let node_off = || set("node:11/401", "enabled", json!(false));
    let clip_off = || set("clip:11", "enabled", json!(false));
    type Row = (Page, Obj, &'static [&'static str], (&'static str, Value), &'static str, bool);
    let window = || Obj::Window(11, 401, 402);
    let rows: Vec<Row> = vec![
        (Page::Edit, Obj::Clip(11), &["slider", "number", "blur"], clip_off(), "C011", false),
        (Page::Edit, Obj::Clip(21), &["volume"], set("clip:21", "enabled", json!(false)), "C021", false),
        (Page::Color, Obj::Clip(11), &["wheel", "curve"], clip_off(), "C011", false),
        (Page::Color, window(), &["outline", "edge"], node_off(), "Node · 01", false),
        (Page::Color, window(), &["outline", "edge"], set("window:402", "enabled", json!(false)), "Window · Window 1", true),
        (Page::Color, Obj::Clip(11), &["wheel", "curve"], node_off(), "Node · 01", true),
        (Page::Edit, Obj::Clip(11), &["blur"], set("fx:100", "enabled", json!(false)), "Gaussian Blur", true),
    ];
    let mut wrong = vec![];
    for (page, o, hows, (tool, a), name, on) in rows {
        for how in hows {
            let mut r = Rig::new(page);
            r.choose(if let Obj::Window(c, ..) = o { Obj::Clip(c) } else { o.clone() });
            if matches!(o, Obj::Window(..)) {
                r.sh.s.set_sub(o.clone());
                r.settle();
            }
            if *how == "blur" {
                r.run("scroll edit/inspector/body/scroll 0 -420");
            }
            call(&r, tool, a.clone());
            r.settle();
            let (before, steps, said) = (r.p(), r.steps(), r.sh.s.notices.len());
            let (from, by) = grip(&r, how);
            let words = r.pull_words(from, by);
            let (n, m) = (r.steps() - steps, r.said(said));
            let same = serde_json::to_value(&*before).unwrap() == serde_json::to_value(&*r.p()).unwrap();
            let why = format!("{name} is off: switch it on first");
            let ok = match on {
                true => !same && n == 1 && m.len() == 1 && m[0].contains(name) && m[0].contains(" on now, so that you can "),
                false => same && n == 0 && m == [why.clone()] && words == [why.clone()] && !r.h.dump().contains("drag.words"),
            };
            if !ok {
                wrong.push(format!("{page:?} {how}, {tool} {a}: same {same}, steps {n}, {m:?}, at the pointer {words:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
}
/// What a power button says that it switches is the thing it switches (R6), whatever is selected, muted or off beside it.
#[test]
fn a_power_button_names_what_it_switches() {
    let mut wrong = vec![];
    let mut seen = std::collections::BTreeSet::new();
    let window = Obj::Window(11, 401, 402);
    let subjects: Vec<(Page, Vec<Obj>, Option<Obj>)> = vec![
        (Page::Edit, vec![Obj::Clip(11)], None),
        (Page::Edit, vec![Obj::Clip(11)], Some(Obj::Node(11, 401))),
        (Page::Edit, vec![Obj::Clip(11)], Some(window.clone())),
        (Page::Edit, vec![Obj::Clip(11)], Some(Obj::Fx(0, 100))),
        (Page::Edit, vec![Obj::Clip(12)], Some(Obj::Transition(12, pn_views::Edge::Head))),
        (Page::Edit, vec![Obj::Clip(13)], None),
        (Page::Edit, vec![Obj::Clip(21)], None),
        (Page::Edit, vec![Obj::Clip(21)], Some(Obj::Fx(0, 110))),
        (Page::Color, vec![Obj::Clip(11)], Some(window)),
        (Page::Audio, vec![Obj::Track(902)], None),
        (Page::Audio, vec![Obj::Bus(0)], None),
        (Page::Audio, vec![Obj::Track(902)], Some(Obj::Fx(0, 120))),
    ];
    for lang in [Lang::En, Lang::Zh] {
        let word = |on: bool| match (lang, on) {
            (Lang::Zh, true) => "停用",
            (Lang::Zh, false) => "启用",
            (_, true) => "Disable",
            (_, false) => "Enable",
        };
        for (page, sel, sub) in &subjects {
            // the thing itself on, and off (muted): the verb of the selected object is another word then
            for muted in [false, true] {
                let mut r = Rig::new(*page);
                set_thread_lang(Some(lang));
                let Rig { sh, .. } = &mut r;
                sh.s.sel.set(sel.clone());
                sh.s.sel.lead = sel.last().cloned();
                sh.s.held = true;
                if muted {
                    match &sel[0] {
                        Obj::Clip(i) => drop(call(&r, "param_set", json!({"target": format!("clip:{i}"), "values": {"enabled": false}}))),
                        Obj::Track(_) => drop(call(&r, "param_set", json!({"target": "track:A1", "values": {"enabled": false}}))),
                        _ => drop(call(&r, "param_set", json!({"target": "master", "values": {"volume": -3}}))),
                    }
                }
                if let Some(o) = sub {
                    r.sh.s.set_sub(o.clone());
                }
                r.settle();
                let buttons = r.all(|n| n.path.ends_with("/enable") && n.role == Role::Toggle);
                for b in &buttons {
                    let section = b.path.trim_end_matches("/enable");
                    let Some(head) = r.all(|n| n.path == section).into_iter().next() else {
                        wrong.push(format!("{} has no head", b.path));
                        continue;
                    };
                    let on = b.flags.has(pn_ui::prelude::Flags::CHECKED);
                    let want = format!("{} · {}", word(on), head.label);
                    if b.label != want {
                        wrong.push(format!("{page:?} {sel:?} {sub:?} off {muted}, {}: \"{}\", it switches \"{}\"", b.path, b.label, head.label));
                    }
                    seen.insert(section.rsplit('/').next().unwrap().to_string());
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} wrong, {} kinds of groups:\n{}", wrong.len(), seen.len(), wrong[..wrong.len().min(30)].join("\n"));
    println!("{} kinds of groups: {seen:?}", seen.len());
    assert!(seen.len() > 30, "{seen:?}");
}
// ---------------------------------------------------------------- the small findings of the same round
/// 11: an edit that ended the bypass and is taken back, in the middle or by undo, gives it back; a message about a step goes with the step.
#[test]
fn one_undo_takes_the_bypass_and_the_message_back() {
    for how in ["Esc", "undo of a drag", "undo of an edit"] {
        let mut r = Rig::new(Page::Color);
        r.choose(Obj::Clip(11));
        r.sh.s.toggles.bypass = true;
        r.settle();
        let said = r.sh.s.notices.len();
        let a = set("node:11/401", "saturation", json!(0.5));
        match how {
            "Esc" => r.act(Way::Esc, a.0, &a.1),
            "undo of a drag" => r.act(Way::Drag, a.0, &a.1),
            _ => r.act(Way::Once, a.0, &a.1),
        }
        if how == "Esc" {
            assert!(r.sh.s.toggles.bypass && r.said(said).is_empty(), "{how}: {:?}", r.said(said));
            continue;
        }
        assert!(!r.sh.s.toggles.bypass && r.said(said).len() == 1, "{how}: {:?}", r.said(said));
        let text = r.said(said)[0].clone();
        assert!(r.h.dump().contains(&text), "{how}: it is shown");
        assert!(r.sh.s.app.engine.doc.undo());
        r.settle();
        assert!(r.sh.s.toggles.bypass, "{how}: the bypass is back");
        assert!(!r.h.dump().contains(&text), "{how}: the message is gone");
        // switched off by hand it stays off
        r.sh.s.toggles.bypass = false;
        r.settle();
        assert!(!r.sh.s.toggles.bypass, "{how}");
    }
    let mut r = Rig::new(Page::Color);
    r.choose(Obj::Clip(11));
    call(&r, "param_set", json!({"target": "node:11/401", "values": {"enabled": false}}));
    r.settle();
    let said = r.sh.s.notices.len();
    let a = set("node:11/401", "saturation", json!(0.5));
    r.act(Way::Drag, a.0, &a.1);
    let text = r.said(said)[0].clone();
    assert!(r.h.dump().contains(&text), "{text}");
    assert!(r.sh.s.app.engine.doc.undo());
    r.settle();
    assert!(!r.h.dump().contains(&text), "{text} stands though it was taken back");
}
/// 13: the power of a group at its defaults says that there is nothing to disable.
#[test]
fn the_power_of_an_untouched_group_says_so() {
    let mut r = Rig::new(Page::Edit);
    r.choose(Obj::Clip(11));
    let b = r.all(|n| n.path.ends_with("clip∕crop/enable"));
    let (steps, at) = (r.steps(), b[0].rect.center());
    r.event(Event::MouseMove { pos: at, delta: vec2(0.0, 0.0) });
    r.event(Event::MouseDown { pos: at, button: MouseButton::Left, clicks: 1 });
    r.event(Event::MouseUp { pos: at, button: MouseButton::Left });
    r.event(Event::MouseMove { pos: vec2(800.0, 300.0), delta: vec2(0.0, 0.0) });
    r.settle();
    assert_eq!(r.steps(), steps);
    assert!(r.h.dump().contains("Crop: everything is at its default, there is nothing to disable"), "{}", r.h.dump());
    // one with a change is switched off
    call(&r, "param_set", json!({"target": "clip:11", "values": {"opacity": 80}}));
    r.settle();
    let at = r.all(|n| n.path.ends_with("clip∕composite/enable"))[0].rect.center();
    r.event(Event::MouseDown { pos: at, button: MouseButton::Left, clicks: 1 });
    r.event(Event::MouseUp { pos: at, button: MouseButton::Left });
    r.settle();
    assert!(r.clip(11).video.is_off("opacity"));
}
/// 8: a clip keeps its name when nothing is typed, on the timeline and in the Inspector, and it is said.
#[test]
fn a_name_is_not_emptied() {
    for how in ["timeline", "inspector"] {
        let mut r = Rig::new(Page::Edit);
        let steps = r.steps();
        match how {
            "timeline" => r.run("click edit/timeline/tracks/clip.11\nkey enter"),
            _ => {
                r.choose(Obj::Media(7));
                let f = r.path("name", |n| n.path.ends_with("media∕general/name/value"));
                r.run(&format!("click {f}"));
            }
        }
        assert!(r.h.ui.editing_text(), "{how}");
        r.run("key cmd+a\nkey backspace\nkey enter");
        assert_eq!((&*r.clip(11).name, &*r.p().media[&7].name, r.steps()), ("C011", "A001", steps), "{how}");
        assert!(r.h.dump().contains("A name is needed"), "{how}: {}", r.h.dump());
        // emptied on the way to another name it is that name
        match how {
            "timeline" => r.run("click edit/timeline/tracks/clip.11\nkey enter"),
            _ => r.run(&format!("click {}", r.path("name", |n| n.path.ends_with("media∕general/name/value")))),
        }
        r.run("key cmd+a\nkey backspace\ntype B002\nkey enter");
        let now = if how == "timeline" { r.clip(11).name.to_string() } else { r.p().media[&7].name.to_string() };
        assert_eq!((now.as_str(), r.steps()), ("B002", steps + 1), "{how}");
    }
}
/// Keywords are a list that may be empty: a field that is cleared takes them away, in one step, and says nothing.
#[test]
fn keywords_are_emptied() {
    let mut r = Rig::new(Page::Edit);
    r.choose(Obj::Media(7));
    let words = |r: &Rig| r.p().media[&7].keywords.iter().map(|k| k.to_string()).collect::<Vec<_>>();
    let field = |r: &Rig| r.path("keywords", |n| n.path.ends_with("media∕general/keywords/value"));
    r.run(&format!("click {}", field(&r)));
    r.run("key cmd+a\ntype sea, rain\nkey enter");
    assert_eq!(words(&r), ["sea", "rain"]);
    let steps = r.steps();
    r.run(&format!("click {}", field(&r)));
    assert!(r.h.ui.editing_text());
    r.run("key cmd+a\nkey backspace\nkey enter");
    assert!(words(&r).is_empty() && r.steps() == steps + 1, "{:?} {}", words(&r), r.steps());
    assert!(r.sh.s.notices.iter().count() == 0, "{}", r.h.dump());
}
/// 9: what is no colour is refused with the words, not swallowed letter by letter.
#[test]
fn letters_that_are_no_hex_are_refused_with_the_reason() {
    let mut r = Rig::new(Page::Edit);
    r.choose(Obj::Clip(13));
    let steps = r.steps();
    let f = r.path("hex", |n| n.path.ends_with("title∕text/color/hex"));
    r.run(&format!("click {f}\nkey cmd+a\ntype zzzzzz\nkey enter"));
    assert_eq!(r.steps(), steps);
    assert!(r.h.dump().contains(pn_ui::i18n::tr("ui.hex_form").text), "{}", r.h.dump());
    r.run("key cmd+a\ntype ff0000\nkey enter");
    assert_eq!(r.steps(), steps + 1);
}
/// 6: the tick says whether the sides are together.
#[test]
fn softness_that_was_pulled_apart_is_not_together() {
    let mut r = Rig::new(Page::Color);
    r.choose(Obj::Clip(11));
    r.sh.s.set_sub(Obj::Window(11, 401, 402));
    r.settle();
    let ticked = |r: &Rig| r.path("box", |n| n.path.ends_with("desk.link_soft") && n.flags.has(pn_ui::prelude::Flags::CHECKED));
    r.run("click color/secondary/tabs/windows");
    r.sh.s.set_sub(Obj::Window(11, 401, 402));
    r.settle();
    let path = ticked(&r);
    call(&r, "param_set", json!({"target": "window:402", "values": {"softness": [0.1, 0.4, 0.1, 0.1]}}));
    r.settle();
    assert!(r.all(|n| n.path == path && n.flags.has(pn_ui::prelude::Flags::CHECKED)).is_empty(), "they are apart");
    let soft = |r: &Rig| node(r).windows[0].params.value(schemas::window(), "softness", Time::ZERO);
    let v = r.all(|n| n.addr.starts_with("window:402.softness") && n.role == Role::Number);
    assert!(v.len() >= 2, "each side has its number: {v:?}");
    // a number of one side leaves the other
    r.run(&format!("set {} 20", v[0].path));
    assert_eq!((soft(&r)[0], soft(&r)[1]), (0.2, 0.4));
    let steps = r.steps();
    r.run(&format!("click {path}"));
    assert_eq!((soft(&r), r.steps()), ([0.2; 4], steps + 1), "together they are equal");
    assert!(!r.all(|n| n.path == path && n.flags.has(pn_ui::prelude::Flags::CHECKED)).is_empty());
}
/// 2: one act has one name.
#[test]
fn a_keyframe_is_set() {
    pn_views::strings::register();
    for lang in [Lang::En, Lang::Zh] {
        set_thread_lang(Some(lang));
        let want = pn_views::registry::CMDS.iter().find(|c| c.id == "keyframe.set").map(|c| pn_ui::i18n::pick(c.en, c.zh)).unwrap();
        for k in ["ui.keyframe_add", "keys.add"] {
            assert_eq!(pn_ui::i18n::tr(k).text, want, "{k}");
        }
        for k in ["ui.line_hint", "tl.hint_line", "tl.hint_lane", "keyrows.hint"] {
            let t = pn_ui::i18n::tr(k).text;
            assert!(!t.contains("添加") && !t.contains("makes a keyframe"), "{k}: {t}");
        }
    }
}
