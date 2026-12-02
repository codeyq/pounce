//! Transitions by hand: the key that goes round, the place on the cut, the curve that is pulled, media that is missing, replacing from the Browser.
//! Every step is one undo step that is taken back to the byte.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Sense, Ui};
use pn_views::{Edge, Obj, ObjDrag, Page, Shell};
use std::sync::Arc;

fn rate() -> FrameRate {
    FrameRate::new(24, 1)
}
fn f(n: i64) -> Time {
    rate().from_frame(n)
}
struct T {
    sh: Shell,
    hl: Headless,
    /// (what other tests kept in a library would stand above the rows that are looked for)
    _home: Home,
}
/// V1: 10 [0,48) 12 [48,96) 14 [96,144) with their sound on A1; 14 has 5 frames of media before it, 12 has 6 after it.
fn project() -> Project {
    let mut p = Project { next_id: 1000, name: "T".into(), ..Default::default() };
    for (id, n) in [(7, 480i64), (8, 154)] {
        let v = VideoStream { rate: rate(), duration: f(n), width: 1920, height: 1080, frames: n, ..Default::default() };
        let a = AudioStream { sample_rate: 48000, channels: 2, duration: f(n), ..Default::default() };
        let info = MediaInfo { duration: f(n), video: vec![v], audio: vec![a], ..Default::default() };
        p.media.insert(id, Arc::new(MediaItem { id, name: format!("A{id:03}"), path: format!("/nowhere/{id}.mov"), info, offline: true, ..Default::default() }));
    }
    let clips = |d: Id| -> Vec<ClipRef> {
        [(10u64, 5, 7, 0, 100), (12, 6, 8, 48, 100), (14, 7, 7, 96, 5)]
            .iter()
            .map(|(i, l, m, at, src)| Arc::new(Clip { id: *i as Id + d, link: *l, media: *m, name: format!("c{}", *i as Id + d), start: f(*at), dur: f(48), src_in: f(*src), ..Default::default() }))
            .collect()
    };
    let track = |id, kind, clips| Arc::new(Track { id, kind, clips, ..Default::default() });
    let s = Sequence { name: "EP01".into(), width: 1920, height: 1080, rate: rate(), video: vec![track(1, TrackKind::Video, clips(0))], audio: vec![track(3, TrackKind::Audio, clips(1))], ..Default::default() };
    p.active_sequence = p.add_sequence(s);
    p
}
impl T {
    fn new() -> T {
        let _home = Home::new();
        pn_ui::i18n::set_lang(Lang::En);
        let mut sh = Shell::new(App::new(Engine::with(Document::new(project()))));
        sh.s.page = Page::Edit;
        let mut hl = Headless::new(1728.0, 1117.0, 2.0);
        hl.platform().inset = 72.0;
        let mut t = T { sh, hl, _home };
        t.frames(4);
        t
    }
    fn frames(&mut self, n: usize) {
        let T { sh, hl, .. } = self;
        for _ in 0..n {
            hl.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    fn go(&mut self, script: &str) {
        let T { sh, hl, .. } = self;
        hl.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", hl.dump()));
        self.frames(2);
    }
    fn select(&mut self, o: Obj) {
        self.sh.s.sel.replace(o);
        self.sh.s.held = true;
        self.frames(3);
    }
    fn head(&self, c: Id) -> Option<Transition> {
        self.sh.s.app.engine.doc.snapshot().active().unwrap().clip(c).unwrap().head.clone()
    }
    fn json(&self) -> String {
        serde_json::to_string(&*self.sh.s.app.engine.doc.snapshot()).unwrap()
    }
    /// Something that is done is one step, and gone without a trace when it is taken back; then it is done again.
    fn once(&mut self, what: &str, act: impl FnOnce(&mut T)) {
        let doc = self.sh.s.app.engine.doc.clone();
        let (before, n) = (self.json(), doc.position().0);
        act(self);
        let after = self.json();
        assert_ne!(before, after, "{what}: did nothing");
        assert_eq!(doc.position().0, n + 1, "{what}: one step");
        assert!(doc.undo());
        assert_eq!(self.json(), before, "{what}: undo");
        assert!(doc.redo());
        assert_eq!(self.json(), after, "{what}: redo");
        self.frames(3);
    }
    fn set(&mut self, args: serde_json::Value) {
        self.sh.s.app.call(&pn_commands::Ctx::none(), "transition", args).unwrap();
        self.frames(3);
    }
    /// A library item is dragged onto the cut at the head of a clip.
    fn drop_on_cut(&mut self, preset: &str, clip: Id) {
        let lane = self.hl.tree().nodes.iter().find(|n| n.addr == format!("clip:{clip}") && n.path.contains("timeline")).unwrap_or_else(|| panic!("{}", self.hl.dump())).rect;
        let (src, to) = (vec2(700.0, 8.0), vec2(lane.x + 3.0, lane.y + lane.h * 0.6));
        let o = Obj::Preset(preset.into());
        let mut frame = |script: &str| {
            let T { sh, hl, .. } = &mut *self;
            let o = o.clone();
            hl.run(script, &mut |ui: &mut Ui| {
                sh.ui(ui);
                // the top of the window plays the Browser
                let id = ui.make_id("test-source");
                let r = ui.interact(rect(680.0, 0.0, 40.0, 16.0), id, Sense::CLICK | Sense::DRAG);
                let o = o.clone();
                ui.drag_source(&r, move || ObjDrag(vec![o]), |_, _| {});
            })
            .unwrap();
        };
        frame(&format!("wait 0.02\nmouse {} {}\ndown {} {}", src.x, src.y, src.x, src.y));
        for i in 1..=6 {
            let p = src + (to - src) * (i as f32 / 6.0);
            frame(&format!("mouse {} {}", p.x, p.y));
        }
        frame(&format!("mouse {} {}", to.x + 0.5, to.y));
        frame(&format!("up {} {}\nwait 0.05", to.x, to.y));
        self.frames(2);
    }
    /// Middle of the node whose path ends like this.
    fn find(&self, end: &str) -> Vec2 {
        let n = self.hl.tree().nodes.iter().find(|n| n.path.ends_with(end)).unwrap_or_else(|| panic!("{end} is not shown\n{}", self.hl.dump()));
        n.rect.center()
    }
}
fn value(t: &Transition, id: &str) -> [f32; 4] {
    t.params.value(schemas::transition(&t.kind).unwrap(), id, Time::ZERO)
}
/// The preferred transition is one for the person, so for all tests of this process.
static PREFERRED: std::sync::Mutex<()> = std::sync::Mutex::new(());
#[test]
fn the_key_goes_round() {
    let _alone = PREFERRED.lock().unwrap_or_else(|e| e.into_inner());
    let mut t = T::new();
    t.sh.s.app.call(&pn_commands::Ctx::none(), "transition", serde_json::json!({"op": "default", "reset": true})).unwrap();
    t.select(Obj::Cut(12, Edge::Head));
    t.once("to a dissolve", |t| t.go("key shift+cmd+t"));
    assert_eq!((t.head(12).unwrap().kind.as_str(), t.head(13).unwrap().kind.as_str()), ("cross_dissolve", "audio_fade"));
    assert_eq!(t.sh.s.sel.to_vec(), [Obj::Transition(12, Edge::Head)]);
    t.once("to a smooth cut", |t| t.go("key shift+cmd+t"));
    assert_eq!(t.head(12).unwrap().kind, "morph_cut");
    t.once("to a cut", |t| t.go("key shift+cmd+t"));
    assert!(t.head(12).is_none() && t.head(13).is_none());
    assert_eq!(t.sh.s.sel.to_vec(), [Obj::Cut(12, Edge::Head)]);
    // what a person prefers is said by the interface: kind, length, place and values, of pictures and of sound
    let prefer = |t: &T, a: serde_json::Value| drop(t.sh.s.app.call(&pn_commands::Ctx::none(), "transition", a).unwrap());
    prefer(&t, serde_json::json!({"op": "default", "type": "dip_to_color", "dur": "8f", "align": "start", "values": {"hold": 2}}));
    prefer(&t, serde_json::json!({"op": "default", "sound": true, "dur": "6f"}));
    let of = |x: &Transition| (x.kind.clone(), rate().to_frame_round(x.dur), x.align);
    for key in ["shift+cmd+t", "cmd+t"] {
        t.once(key, |t| t.go(&format!("key {key}")));
        let (v, a) = (t.head(12).unwrap(), t.head(13).unwrap());
        assert_eq!((of(&v), value(&v, "hold")[0], of(&a)), (("dip_to_color".into(), 8, 0.0), 2.0, ("audio_fade".into(), 6, 0.5)), "{key}");
        if key == "shift+cmd+t" {
            // the smooth cut keeps the length and the place that are there
            t.once("to a smooth cut", |t| t.go("key shift+cmd+t"));
            assert_eq!((of(&t.head(12).unwrap()), of(&t.head(13).unwrap())), (("morph_cut".into(), 8, 0.0), ("audio_fade".into(), 6, 0.5)));
            t.once("to a cut", |t| t.go("key shift+cmd+t"));
            assert!(t.head(12).is_none() && t.head(13).is_none());
        }
    }
    prefer(&t, serde_json::json!({"op": "default", "reset": true}));
    prefer(&t, serde_json::json!({"op": "default", "sound": true, "reset": true}));
}
#[test]
fn place_curve_and_length_in_the_inspector() {
    let mut t = T::new();
    t.set(serde_json::json!({"op": "set", "edits": ["clip:12.head"], "type": "wipe", "dur": "12f"}));
    t.select(Obj::Transition(12, Edge::Head));
    for (word, align) in [("place/end", 1.0), ("place/start", 0.0), ("place/center", 0.5)] {
        let p = t.find(word);
        t.once(word, |t| t.go(&format!("mouse {0} {1}\ndown {0} {1}\nup {0} {1}", p.x, p.y)));
        assert_eq!(t.head(12).unwrap().align, align, "{word}");
    }
    // pulling a handle makes the course one's own
    let p = t.find("/ease.0");
    assert_eq!(value(&t.head(12).unwrap(), "ease")[0], 0.0);
    let before = t.json();
    t.go(&format!("mouse {} {}\ndown {} {}\nmouse {} {}\nmouse {} {}\nkey esc\nup {} {}", p.x, p.y, p.x, p.y, p.x + 10.0, p.y, p.x + 30.0, p.y + 10.0, p.x + 30.0, p.y + 10.0));
    assert_eq!(t.json(), before, "Esc leaves nothing");
    let p = t.find("/ease.0");
    t.once("pull", |t| t.go(&format!("mouse {} {}\ndown {} {}\nmouse {} {}\nmouse {} {}\nup {} {}", p.x, p.y, p.x, p.y, p.x + 20.0, p.y + 5.0, p.x + 40.0, p.y + 10.0, p.x + 40.0, p.y + 10.0)));
    let x = t.head(12).unwrap();
    let h = value(&x, "ease_from");
    assert!(value(&x, "ease")[0] == 6.0 && h[0] > 0.4 && h[1] < 0.33, "{h:?}");
    assert!((value(&x, "ease_to")[0] - 2.0 / 3.0).abs() < 0.01, "the other handle stays where the course had it");
}
/// The picture of an image wipe is one of the project's media, by name.
#[test]
fn the_picture_of_an_image_wipe_is_chosen() {
    let mut t = T::new();
    t.set(serde_json::json!({"op": "set", "edits": ["clip:12.head"], "type": "matte_wipe", "dur": "12f"}));
    t.select(Obj::Transition(12, Edge::Head));
    let shown = |t: &T| t.hl.tree().nodes.iter().find(|n| n.path.contains("/media") && (n.value.contains("A0") || n.value.contains("None"))).map(|n| n.value.clone());
    assert_eq!(shown(&t).as_deref(), Some("None"), "{}", t.hl.dump());
    t.sh.s.app.call(&pn_commands::Ctx::none(), "param_set", serde_json::json!({"targets": ["transition:12.head"], "values": {"media": "media:8"}})).unwrap();
    t.frames(3);
    assert_eq!(shown(&t).as_deref(), Some("A008"), "{}", t.hl.dump());
    // from the list: media by name
    let p = t.find("/media");
    t.go(&format!("mouse {0} {1}\ndown {0} {1}\nup {0} {1}", p.x, p.y));
    let item = t.hl.tree().nodes.iter().find(|n| n.label.contains("A007") && n.path.contains("media:7")).unwrap_or_else(|| panic!("no list\n{}", t.hl.dump())).rect.center();
    t.once("choose", |t| t.go(&format!("mouse {0} {1}\ndown {0} {1}\nup {0} {1}", item.x, item.y)));
    assert_eq!(pn_model::transition::picture(&t.head(12).unwrap()), Some(7));
}
#[test]
fn missing_media_is_said_and_mended() {
    let mut t = T::new();
    t.set(serde_json::json!({"op": "set", "edits": ["clip:14.head"], "dur": "24f"}));
    t.select(Obj::Transition(14, Edge::Head));
    let said = t.hl.tree().nodes.iter().any(|n| n.value.contains("5 frames") || n.label.contains("Spare after"));
    assert!(said, "{}", t.hl.dump());
    t.once("fit", |t| t.go("command transition.fit"));
    let x = t.head(14).unwrap();
    assert_eq!((rate().to_frame_round(x.dur), edit::frames_before(11, x.align as f64)), (11, 5));
    t.set(serde_json::json!({"op": "set", "edits": ["clip:14.head"], "dur": "24f"}));
    t.once("trim", |t| t.go("command transition.trim"));
    assert_eq!(rate().to_frame_round(t.head(14).unwrap().dur), 24);
    let p = t.sh.s.app.engine.doc.snapshot();
    let room = edit::Room::at(&p, p.active().unwrap(), 14, true).unwrap();
    assert_eq!(room.lacks(24, 12), (0, 0));
}
/// Whoever puts a transition on a cut with too little media is told how much is missing and what stands in for it, and has what mends it at hand.
/// Nothing asks (G-58), and the transition is there.
#[test]
fn too_little_media_is_said_with_what_mends_it() {
    let _alone = PREFERRED.lock().unwrap_or_else(|e| e.into_inner());
    let mut t = T::new();
    for sound in [false, true] {
        t.sh.s.app.call(&pn_commands::Ctx::none(), "transition", serde_json::json!({"op": "default", "reset": true, "sound": sound})).unwrap();
    }
    let said = |t: &T| t.sh.s.notices.last().map(|n| n.text.clone()).unwrap_or_default();
    let lacks = |t: &T, id: Id| {
        let p = t.sh.s.app.engine.doc.snapshot();
        let h = p.active().unwrap().clip(id).unwrap().head.clone().unwrap();
        let n = rate().to_frame_round(h.dur);
        edit::Room::at(&p, p.active().unwrap(), id, true).unwrap().lacks(n, edit::frames_before(n, h.align as f64))
    };
    // one cut, whichever way: 24 frames around it, of which the media has five before and six after
    let ways: [(&str, fn(&mut T)); 5] = [
        ("⌘T", |t| t.go("key cmd+t")),
        ("⇧⌘T", |t| t.go("key shift+cmd+t")),
        ("the menu", |t| t.go("command transition.add")),
        ("the Browser", |t| t.go("click tabs/transitions\ndblclick transition:cross_dissolve/row")),
        ("a drag", |t| t.drop_on_cut("transition:cross_dissolve", 14)),
    ];
    for (way, put) in ways {
        // a library item goes to the cut at the playhead
        t.sh.s.place_playhead(f(96), false);
        t.select(Obj::Cut(14, Edge::Head));
        let n = t.sh.s.notices.len();
        t.once(way, put);
        let p = t.sh.s.app.engine.doc.snapshot();
        let on: Vec<Id> = p.active().unwrap().tracks().flat_map(|k| &k.clips).filter(|c| c.head.is_some() || c.tail.is_some()).map(|c| c.id).collect();
        assert!(on.contains(&14), "{way}: {on:?}");
        assert_eq!(lacks(&t, 14), (7, 6), "{way}: the transition is there, as long as it was asked for");
        assert_eq!((said(&t).as_str(), t.sh.s.notices.len()), ("13 frames are missing: the edge frame stands", n + 1), "{way}: said once");
        assert_eq!(t.sh.s.sel.to_vec(), [Obj::Transition(14, Edge::Head)], "{way}");
        t.sh.s.app.engine.doc.undo();
        t.frames(3);
        assert!(t.head(14).is_none());
    }
    // enough media: nothing is said
    t.select(Obj::Cut(14, Edge::Head));
    let n = t.sh.s.notices.len();
    for sound in [false, true] {
        t.set(serde_json::json!({"op": "default", "dur": "8f", "sound": sound}));
    }
    t.once("a short one", |t| t.go("key cmd+t"));
    assert_eq!((lacks(&t, 14), t.sh.s.notices.len()), ((0, 0), n));
    t.sh.s.app.engine.doc.undo();
    for sound in [false, true] {
        t.set(serde_json::json!({"op": "default", "reset": true, "sound": sound}));
    }
    t.select(Obj::Cut(14, Edge::Head));
    t.once("by key", |t| t.go("key cmd+t"));
    let press = |t: &mut T, label: &str| {
        let n = t.hl.tree().nodes.iter().filter(|n| n.label.contains(label) && n.path.contains("toast")).last().unwrap_or_else(|| panic!("no {label}\n{}", t.hl.dump())).rect.center();
        t.go(&format!("mouse {0} {1}\ndown {0} {1}\nup {0} {1}", n.x, n.y));
    };
    t.once("what mends it", |t| press(t, "Fit transition"));
    assert_eq!(lacks(&t, 14), (0, 0));
    // several at once: how many, and they are selected for whatever is done next
    t.sh.s.sel.set(vec![]);
    t.frames(2);
    t.once("all", |t| t.go("command transition.addAll"));
    assert!(said(&t).ends_with("transitions have too little media"), "{}", said(&t));
    press(&mut t, "Select transitions");
    let sel = t.sh.s.sel.to_vec();
    assert!(sel.contains(&Obj::Transition(14, Edge::Head)) && sel.iter().all(|o| matches!(o, Obj::Transition(c, _) if lacks(&t, *c) != (0, 0))), "{sel:?}");
    t.once("fit all", |t| t.go("command transition.fit"));
    assert!([12, 13, 14, 15].into_iter().all(|c| lacks(&t, c) == (0, 0)));
    let n = t.sh.s.notices.len();
    t.sh.s.sel.set(vec![]);
    t.go("command transition.short");
    assert!(t.sh.s.sel.to_vec().iter().all(|o| !matches!(o, Obj::Transition(..))) && t.sh.s.notices.len() == n, "nothing to select, nothing to say");
}
#[test]
fn all_take_the_kind_of_one() {
    let mut t = T::new();
    t.set(serde_json::json!({"op": "add", "track": "V1", "dur": "8f"}));
    t.set(serde_json::json!({"op": "set", "edits": ["clip:12.head"], "type": "iris", "dur": "6f", "values": {"shape": "star"}}));
    t.select(Obj::Transition(12, Edge::Head));
    t.once("replace all", |t| t.go("command transition.replaceAll"));
    let (a, b) = (t.head(12).unwrap(), t.head(14).unwrap());
    assert_eq!((a.kind.as_str(), b.kind.as_str(), rate().to_frame_round(b.dur)), ("iris", "iris", 8));
    assert_eq!(value(&b, "shape"), value(&a, "shape"));
}
