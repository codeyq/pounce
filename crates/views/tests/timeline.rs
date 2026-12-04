//! The timeline by hand: every gesture with every modifier, what it does to the project, that undo brings back every byte and Esc leaves nothing.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Sense, Ui};
use pn_views::{Obj, ObjDrag, Page, Shell};
use serde_json::json;
use std::sync::Arc;

const PPF: f64 = 4.0;
struct T {
    sh: Shell,
    hl: Headless,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
fn rate() -> FrameRate {
    FrameRate::new(24, 1)
}
fn f(n: i64) -> Time {
    rate().from_frame(n)
}
fn media(id: Id, frames: i64, video: bool) -> Arc<MediaItem> {
    let info = MediaInfo {
        duration: f(frames),
        video: if video { vec![VideoStream { rate: rate(), duration: f(frames), width: 1920, height: 1080, frames, ..Default::default() }] } else { vec![] },
        audio: vec![AudioStream { sample_rate: 48000, channels: 2, duration: f(frames), ..Default::default() }],
        ..Default::default()
    };
    // not there: nothing is decoded in these tests
    Arc::new(MediaItem { id, name: format!("A{id:03}"), path: format!("/nowhere/{id}.mov"), info, offline: true, ..Default::default() })
}
fn clip(id: Id, link: Id, media: Id, at: i64, len: i64, src: i64) -> ClipRef {
    Arc::new(Clip { id, link, media, name: format!("c{id}"), start: f(at), dur: f(len), src_in: f(src), ..Default::default() })
}
fn track(id: Id, kind: TrackKind, clips: Vec<ClipRef>) -> TrackRef {
    Arc::new(Track { id, kind, clips, ..Default::default() })
}
/// V1: 10 [0,48) 12 [48,96) 14 [96,144), gap, 16 [200,248), 18 [3000,3048); V2: 20 [60,84); A1: 11 13 15 linked to 10 12 14; A2: 30 [0,240).
fn project() -> Project {
    let mut p = Project { next_id: 1000, uuid: "00000000-0000-0000-0000-00000000test".into(), name: "T".into(), ..Default::default() };
    p.media.insert(7, media(7, 480, true));
    p.media.insert(8, media(8, 4800, false));
    let v = |k: TrackKind, d: Id| -> Vec<ClipRef> { [(10, 5, 0), (12, 6, 48), (14, 7, 96)].iter().map(|(i, l, at)| clip(i + d, *l, 7, *at, 48, 100 + at)).filter(|_| k != TrackKind::Subtitle).collect() };
    let mut v1 = v(TrackKind::Video, 0);
    v1.push(clip(16, 0, 7, 200, 48, 100));
    // far away, so that the view can be zoomed out far enough
    v1.push(clip(18, 0, 7, 3000, 48, 100));
    let s = Sequence {
        name: "EP01".into(),
        width: 1920,
        height: 1080,
        rate: rate(),
        video: vec![track(1, TrackKind::Video, v1), track(2, TrackKind::Video, vec![clip(20, 0, 7, 60, 24, 200)])],
        audio: vec![track(3, TrackKind::Audio, v(TrackKind::Audio, 1)), track(4, TrackKind::Audio, vec![clip(30, 0, 8, 0, 240, 100)])],
        markers: vec![Marker { id: 40, t: f(20), dur: Time::ZERO, name: "M".into(), note: String::new(), color: LabelColor::Blue, ..Default::default() }],
        mark_in: Some(f(160)),
        mark_out: Some(f(190)),
        ..Default::default()
    };
    p.active_sequence = p.add_sequence(s);
    p
}
impl T {
    fn new(p: Project) -> T {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Edit;
        let mut hl = Headless::new(1728.0, 1117.0, 2.0);
        hl.platform().inset = 72.0;
        let mut t = T { sh, hl, _home };
        t.frames(4);
        t.sh.s.toggles.snap = false;
        t.zoom(PPF, 0);
        t
    }
    fn frames(&mut self, n: usize) {
        let T { sh, hl, .. } = self;
        for _ in 0..n {
            hl.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    fn zoom(&mut self, ppf: f64, origin: i64) {
        self.sh.s.tl.scale = ppf * rate().fps();
        self.sh.s.tl.origin = f(origin);
        self.frames(3);
    }
    fn go(&mut self, script: &str) {
        let T { sh, hl, .. } = self;
        hl.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
    }
    fn seq(&self) -> SequenceRef {
        self.sh.s.app.engine.doc.snapshot().active().cloned().unwrap()
    }
    fn json(&self) -> String {
        serde_json::to_string(&*self.sh.s.app.engine.doc.snapshot()).unwrap()
    }
    /// What the project is, to be compared with another opening of it (`by_command`): who gave which number is not what it is.
    fn is(&self) -> String {
        unsaved::what_it_is(self.json().as_bytes()).unwrap()
    }
    /// Labels of the steps up to the present state.
    fn steps(&self) -> Vec<String> {
        let doc = &self.sh.s.app.engine.doc;
        doc.history().into_iter().take(doc.position().0 + 1).map(|h| h.label).collect()
    }
    fn undo(&mut self) {
        assert!(self.sh.s.app.engine.doc.undo(), "nothing to undo");
        self.frames(2);
    }
    /// Track label and frames of a clip.
    fn at(&self, id: Id) -> (String, i64, i64) {
        let s = self.seq();
        let (t, _, c) = s.find(id).unwrap_or_else(|| panic!("clip {id} is gone"));
        (s.track_label(t.id), s.rate.to_frame_round(c.start), s.rate.to_frame_round(c.end()))
    }
    fn has(&self, id: Id) -> bool {
        self.seq().clip(id).is_some()
    }
    fn rect(&self, id: Id) -> Rect {
        let n = self.hl.tree().find(&format!("edit/timeline/tracks/clip.{id}")).unwrap_or_else(|| panic!("clip {id} is not shown"));
        n.rect
    }
    fn node(&self, path: &str) -> Rect {
        self.hl.tree().find(path).unwrap_or_else(|| panic!("{path} is not shown")).rect
    }
    /// Middle of the body, away from grips and edges.
    fn body(&self, id: Id) -> Vec2 {
        let r = self.rect(id);
        vec2(r.x + r.w * 0.3, r.y + r.h * 0.62)
    }
    fn press(&mut self, p: Vec2) {
        self.go(&format!("mouse {} {}\ndown {} {}", p.x, p.y, p.x, p.y));
    }
    fn to(&mut self, p: Vec2) {
        self.go(&format!("mouse {} {}", p.x, p.y));
    }
    fn release(&mut self) {
        let m = self.mouse();
        self.go(&format!("up {} {}", m.x, m.y));
        self.frames(2);
    }
    fn mouse(&self) -> Vec2 {
        self.hl.ui.input.mouse
    }
    /// Press, move in steps, release; modifiers are held from before the press.
    fn drag(&mut self, a: Vec2, d: Vec2, mods: &str) {
        self.carry(a, d, mods);
        self.release();
        if !mods.is_empty() {
            self.go("mods");
        }
    }
    fn carry(&mut self, a: Vec2, d: Vec2, mods: &str) {
        self.press(a);
        if !mods.is_empty() {
            self.go(&format!("mods {mods}"));
        }
        for i in 1..=8 {
            self.to(a + d * (i as f32 / 8.0));
        }
    }
    /// Runs a gesture twice: cancelled with Esc it leaves no trace; completed it is one step that undo takes back to the byte.
    fn gesture(&mut self, name: &str, a: Vec2, d: Vec2, mods: &str, check: impl FnOnce(&T)) {
        let (before, n) = (self.json(), self.steps().len());
        self.carry(a, d, mods);
        self.go("key esc");
        assert_eq!(self.json(), before, "{name}: Esc");
        self.release();
        if !mods.is_empty() {
            self.go("mods");
        }
        assert_eq!((self.json() == before, self.steps().len()), (true, n), "{name}: nothing after Esc");
        self.drag(a, d, mods);
        assert_ne!(self.json(), before, "{name}: did nothing");
        assert_eq!(self.steps().len(), n + 1, "{name}: one step {:?}", self.steps());
        check(self);
        self.undo();
        assert_eq!(self.json(), before, "{name}: undo");
    }
    fn hold(&mut self, key: &str, down: bool) {
        use pn_ui::prelude::{Event, Key, Mods};
        let k = Key::parse(key).unwrap();
        self.hl.event(if down { Event::Key { key: k, mods: Mods::NONE, repeat: false } } else { Event::KeyUp { key: k, mods: Mods::NONE } });
        self.frames(1);
    }
}
fn px(frames: i64) -> Vec2 {
    vec2((frames as f64 * PPF) as f32, 0.0)
}

#[test]
fn moving() {
    let mut t = T::new(project());
    let lane = t.rect(10).y - t.rect(20).y;
    // in time: linked partners come along, the gap takes it
    let a = t.body(14);
    t.gesture("move", a, px(10), "", |t| {
        assert_eq!((t.at(14), t.at(15), t.at(12)), (("V1".into(), 106, 154), ("A1".into(), 106, 154), ("V1".into(), 48, 96)));
        assert!(t.steps().last().unwrap().contains("c14"), "{:?}", t.steps());
    });
    // covering: what lies under it is cut
    let a = t.body(12);
    t.gesture("overwrite", a, px(20), "", |t| {
        assert_eq!((t.at(12), t.at(14)), (("V1".into(), 68, 116), ("V1".into(), 116, 144)));
    });
    // another track
    let a = t.body(16);
    t.gesture("track", a, vec2(0.0, -lane), "", |t| assert_eq!(t.at(16), ("V2".into(), 200, 248)));
    // copy
    let a = t.body(16);
    t.gesture("copy", a, px(60), "alt", |t| {
        assert_eq!(t.at(16), ("V1".into(), 200, 248));
        assert_eq!(t.seq().video[0].clips.len(), 6);
        let Some(Obj::Clip(n)) = t.sh.s.sel.iter().last().cloned() else { panic!("{:?}", t.sh.s.sel.to_vec()) };
        assert_eq!(t.at(n), ("V1".into(), 260, 308));
    });
    // careful: a tenth, and one axis only
    let a = t.body(16);
    t.gesture("careful", a, px(100) + vec2(0.0, 3.0), "shift", |t| assert_eq!(t.at(16).0, "V1"));
    // stepped: from target to target (the in mark at 160, the end of 14 at 144 …)
    let a = t.body(16);
    t.gesture("stepped", a, px(-8), "cmd", |t| {
        let (_, s, e) = t.at(16);
        let targets = [0, 20, 48, 60, 84, 96, 144, 160, 190, 240, 200, 248];
        assert!(targets.contains(&s) || targets.contains(&e), "{s} {e}");
    });
    // insert: the upper third of a lane pushes what follows
    let r = t.rect(16);
    let a = vec2(r.x + r.w * 0.3, r.y + r.h * 0.62);
    let into = t.rect(14);
    let d = vec2(into.x - r.x, r.y + r.h * 0.15 - a.y);
    t.gesture("insert", a, d, "", |t| {
        assert_eq!((t.at(16), t.at(14)), (("V1".into(), 96, 144), ("V1".into(), 144, 192)));
    });
}
#[test]
fn several_clips_and_links() {
    let mut t = T::new(project());
    let (a, b) = (t.body(14), t.body(16));
    t.go(&format!("mouse {} {}\ndown {} {}\nup {} {}", a.x, a.y, a.x, a.y, a.x, a.y));
    assert_eq!(t.sh.s.sel.to_vec(), [Obj::Clip(14)]);
    assert!(!t.sh.s.held);
    t.go(&format!("mods cmd\nmouse {} {}\ndown {} {}\nup {} {}\nmods", b.x, b.y, b.x, b.y, b.x, b.y));
    assert_eq!(t.sh.s.sel.len(), 2);
    assert!(t.sh.s.held);
    let a = t.body(16);
    t.gesture("two", a, px(6), "", |t| {
        assert_eq!((t.at(14).1, t.at(15).1, t.at(16).1), (102, 102, 206));
        assert_eq!(t.sh.s.sel.len(), 2, "the selection stays");
    });
    // a press on a selected clip keeps the selection until the click is complete
    t.drag(a, vec2(0.0, 0.0), "");
    assert_eq!(t.sh.s.sel.to_vec(), [Obj::Clip(16)]);
    // without linked selection the sound stays
    t.sh.s.toggles.linked = false;
    let a = t.body(14);
    t.gesture("unlinked", a, px(5), "", |t| assert_eq!((t.at(14).1, t.at(15).1), (101, 96)));
    // ⇧ extends over everything between
    t.sh.s.toggles.linked = true;
    let (a, b) = (t.body(10), t.body(14));
    t.drag(a, vec2(0.0, 0.0), "");
    t.go(&format!("mods shift\nmouse {} {}\ndown {} {}\nup {} {}\nmods", b.x, b.y, b.x, b.y, b.x, b.y));
    assert_eq!(t.sh.s.sel.len(), 3);
}
/// Grips and ears are on the clip under the pointer and on one that is selected alone; clips that are held together keep their pictures free.
#[test]
fn clips_held_together_have_no_grips() {
    let mut t = T::new(project());
    let away = vec2(900.0, 1000.0);
    // (slip and slide grip, ears) of clip 12
    let seen = |t: &mut T, m: Vec2| {
        t.to(m);
        t.frames(3);
        let px = t.hl.pixels().unwrap();
        let w = t.hl.pixel_size().0 as usize;
        // bright neutral pixels: the icon of a grip, an ear; the hatched body has none
        let bright = |r: Rect| {
            let (x0, x1, y0, y1) = ((r.x * 2.0) as usize, (r.r() * 2.0) as usize, (r.y * 2.0) as usize, (r.b() * 2.0) as usize);
            (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).filter(|(x, y)| px[(y * w + x) * 4..][..3].iter().all(|v| *v > 110)).count()
        };
        let r = t.rect(12);
        let grip = |y: f32| bright(rect(r.x + r.w * 0.5 - 12.0, y, 24.0, 10.0)) > 20;
        (grip(r.b() - 12.0), grip(r.y + 17.0), bright(rect(r.x + 10.0, r.y + 15.0, 8.0, 8.0)) > 20)
    };
    assert_eq!(seen(&mut t, away), (false, false, false), "nothing selected");
    let over = t.body(12);
    assert_eq!(seen(&mut t, over), (true, true, true), "under the pointer");
    t.drag(over, vec2(0.0, 0.0), "");
    assert_eq!(seen(&mut t, away), (true, true, true), "selected alone");
    for other in [10, 14] {
        let b = t.body(other);
        t.go(&format!("mods cmd\nmouse {} {}\ndown {} {}\nup {} {}\nmods", b.x, b.y, b.x, b.y, b.x, b.y));
    }
    assert!(t.sh.s.sel.len() == 3 && t.sh.s.sel.contains(&Obj::Clip(12)));
    assert_eq!(seen(&mut t, away), (false, false, false), "three are held");
    assert_eq!(seen(&mut t, over), (true, true, true), "the one under the pointer");
}
#[test]
fn trimming() {
    let mut t = T::new(project());
    let edge = |t: &T, id: Id, tail: bool, strip: bool| {
        let r = t.rect(id);
        vec2(if tail { r.r() - 6.0 } else { r.x + 6.0 }, if strip { r.y + 6.0 } else { r.y + r.h * 0.6 })
    };
    let a = edge(&t, 16, true, false);
    t.gesture("trim tail", a, px(10), "", |t| assert_eq!(t.at(16), ("V1".into(), 200, 258)));
    let a = edge(&t, 16, false, false);
    t.gesture("trim head", a, px(10), "", |t| assert_eq!(t.at(16), ("V1".into(), 210, 248)));
    // it covers the neighbour; the linked sound too
    let a = edge(&t, 12, true, false);
    t.gesture("trim over", a, px(10), "", |t| assert_eq!((t.at(12).2, t.at(14).1, t.at(13).2, t.at(15).1), (106, 106, 106, 106)));
    let a = edge(&t, 12, true, false);
    t.gesture("trim in", a, px(-10), "", |t| assert_eq!((t.at(12).2, t.at(14).1), (86, 96)));
    // the strip ripples
    let a = edge(&t, 12, true, true);
    t.gesture("ripple tail", a, px(-10), "", |t| assert_eq!((t.at(12).2, t.at(14).1, t.at(16).1), (86, 86, 190)));
    let a = edge(&t, 12, false, true);
    t.gesture("ripple head", a, px(8), "", |t| assert_eq!((t.at(12), t.at(14).1), (("V1".into(), 48, 88), 88)));
    // T makes every edge ripple
    let a = edge(&t, 12, true, false);
    t.hold("t", true);
    t.drag(a, px(12), "");
    t.hold("t", false);
    assert_eq!((t.at(12).2, t.at(14).1), (108, 108));
    t.undo();
    // careful and stepped
    let a = edge(&t, 16, true, false);
    t.gesture("trim careful", a, px(50), "shift", |t| assert!((252..=254).contains(&t.at(16).2), "{:?}", t.at(16)));
    let a = edge(&t, 16, true, false);
    t.gesture("trim stepped", a, px(-6), "cmd", |t| assert_eq!(t.at(16).2, 240));
    // a handle belongs to its clip (G-07 c): that is the subject, the playhead stays
    let h = t.sh.s.f.t;
    t.drag(a, px(4), "");
    assert_eq!((t.sh.s.sel.to_vec(), t.sh.s.sub.len(), t.sh.s.f.t), (vec![Obj::Clip(16)], 0, h));
    t.go("key backspace");
    assert!(!t.has(16), "the clip goes, not its edge");
    t.undo();
    // a click on the edge makes the edge the subject
    let a = edge(&t, 16, true, false);
    t.drag(a, vec2(0.0, 0.0), "");
    assert_eq!(t.sh.s.sel.to_vec(), vec![Obj::Cut(16, pn_views::Edge::Tail)]);
}
#[test]
fn rolling_slipping_sliding() {
    let mut t = T::new(project());
    let r = t.rect(12);
    let cut = vec2(r.x + 1.0, r.y + r.h * 0.6);
    t.gesture("roll", cut, px(8), "", |t| assert_eq!((t.at(10).2, t.at(12).1, t.at(11).2, t.at(13).1, t.at(14).1), (56, 56, 56, 56, 96)));
    t.gesture("roll back", cut, px(-8), "", |t| assert_eq!((t.at(10).2, t.at(12).1), (40, 40)));
    let src = |t: &T, id: Id| rate().to_frame_round(t.seq().clip(id).unwrap().src_in);
    let (cx, slip, slide) = (r.x + r.w * 0.5, r.b() - 5.0, r.y + 15.0 + 5.0);
    t.gesture("slip grip", vec2(cx, slip), px(6), "", |t| assert_eq!((t.at(12), src(t, 12), src(t, 13)), (("V1".into(), 48, 96), 142, 142)));
    t.gesture("slide grip", vec2(cx, slide), px(6), "", |t| assert_eq!((t.at(10).2, t.at(12), t.at(14).1), (54, ("V1".into(), 54, 102), 102)));
    let a = t.body(12);
    t.hold("y", true);
    t.drag(a, px(-6), "");
    t.hold("y", false);
    assert_eq!((t.at(12).1, src(&t, 12)), (48, 154));
    t.undo();
    t.hold("u", true);
    t.drag(a, px(-6), "");
    t.hold("u", false);
    assert_eq!((t.at(10).2, t.at(12).1, t.at(14).1), (42, 42, 90));
    t.undo();
    // out of media: it stops and says so
    t.hold("y", true);
    t.drag(a, px(150), "");
    t.hold("y", false);
    assert_eq!((t.at(12).1, src(&t, 12)), (48, 0));
}
#[test]
fn fades_gain_and_keyframes() {
    let mut t = T::new(project());
    let r = t.rect(16);
    t.to(vec2(r.x + 30.0, r.cy()));
    let ear = vec2(r.x + 14.0, r.y + 15.0 + 3.0);
    let fade = |t: &T, id: Id| rate().to_frame_round(t.seq().clip(id).unwrap().fade_in);
    t.gesture("fade", ear, px(12), "", |t| assert_eq!(fade(t, 16), 12));
    // the gain line of a clip: 0 dB a quarter below the top
    let a = t.rect(30);
    let y0 = a.y + 15.0 + (a.h - 15.0) * 0.25;
    let vol = |t: &T| t.seq().clip(30).unwrap().audio.float(schemas::clip_audio(), "volume", Time::ZERO);
    t.gesture("gain", vec2(a.x + 500.0, y0), vec2(0.0, 10.0), "", |t| assert!(vol(t) < -3.0 && vol(t) > -30.0, "{}", vol(t)));
    t.gesture("gain careful", vec2(a.x + 500.0, y0), vec2(0.0, 10.0), "shift", |t| assert!(vol(t) < 0.0 && vol(t) > -3.0, "{}", vol(t)));
    t.gesture("gain stepped", vec2(a.x + 500.0, y0), vec2(0.0, 9.0), "cmd", |t| assert_eq!(vol(t) % 3.0, 0.0));
    // ⌥-click makes a point; it can be dragged
    let n = t.steps().len();
    for x in [200.0, 600.0] {
        let p = vec2(a.x + x, y0);
        t.go(&format!("mods alt\nmouse {} {}\ndown {} {}\nup {} {}\nmods", p.x, p.y, p.x, p.y, p.x, p.y));
    }
    t.frames(2);
    assert_eq!(t.steps().len(), n + 2, "{:?}", t.steps());
    let keys = |t: &T| -> Vec<(i64, f32)> { t.seq().clip(30).unwrap().audio.keys("volume").map(|k| k.iter().map(|k| (rate().to_frame_round(k.t), k.v[0])).collect()).unwrap_or_default() };
    assert_eq!(keys(&t).iter().map(|k| k.0).collect::<Vec<_>>(), [50, 150]);
    let p = vec2(a.x + 600.0, y0);
    t.gesture("key", p, px(10) + vec2(0.0, 8.0), "", |t| {
        let k = keys(t);
        assert_eq!((k[0], k[1].0), ((50, 0.0), 160));
        assert!(k[1].1 < -2.0);
    });
    t.gesture("key copy", p, px(20), "alt", |t| assert_eq!(keys(t).iter().map(|k| k.0).collect::<Vec<_>>(), [50, 150, 170]));
    // the stretch between two points gives a point (G-20); with both selected it moves as one
    t.gesture("stretch", vec2(a.x + 400.0, y0), vec2(0.0, 9.0), "", |t| {
        let k = keys(t);
        assert!(k.len() == 3 && k[1].0 > 50 && k[1].1 < -2.0 && (k[0], k[2]) == ((50, 0.0), (150, 0.0)), "{k:?}");
    });
}
#[test]
fn transitions() {
    let mut t = T::new(project());
    t.sh.s.app.call(&pn_commands::Ctx::none(), "transition", serde_json::json!({"op": "set", "clips": ["clip:12"], "edge": "head", "type": "cross_dissolve", "dur": "24f"})).unwrap();
    t.frames(2);
    let r = t.rect(12);
    let y = r.y + r.h * 0.7;
    let x = |t: &T| { let c = t.seq().clip(12).unwrap().clone(); let h = c.head.clone().unwrap(); (rate().to_frame_round(h.dur), h.align) };
    assert_eq!(x(&t), (24, 0.5));
    t.gesture("longer", vec2(r.x + 48.0 - 2.0, y), px(4), "", |t| assert_eq!(x(t).0, 32));
    t.gesture("shorter", vec2(r.x - 48.0 + 2.0, y), px(4), "", |t| assert_eq!(x(t).0, 16));
    t.gesture("align", vec2(r.x + 16.0, y), px(12), "", |t| assert_eq!(x(t), (24, 0.0)));
    t.gesture("align a little", vec2(r.x + 16.0, y), px(40), "shift", |t| assert!(x(t).1 < 0.5));
    t.drag(vec2(r.x + 16.0, y), vec2(0.0, 0.0), "");
    assert_eq!(t.sh.s.sel.to_vec(), [Obj::Transition(12, pn_views::Edge::Head)]);
    t.go("key backspace");
    assert!(t.seq().clip(12).unwrap().head.is_none());
}
#[test]
fn ruler_objects() {
    let mut t = T::new(project());
    let m = t.node("edit/timeline/ruler/marker.40");
    let mt = |t: &T| t.seq().markers.iter().map(|m| rate().to_frame_round(m.t)).collect::<Vec<_>>();
    t.gesture("marker", m.center(), px(7), "", |t| assert_eq!(mt(t), [27]));
    t.gesture("marker copy", m.center(), px(7), "alt", |t| {
        let mut v = mt(t);
        v.sort();
        assert_eq!(v, [20, 27]);
    });
    let marks = |t: &T| (t.seq().mark_in.map(|t| rate().to_frame_round(t)), t.seq().mark_out.map(|t| rate().to_frame_round(t)));
    let (i, o, b) = (t.node("edit/timeline/ruler/in"), t.node("edit/timeline/ruler/out"), t.node("edit/timeline/ruler/band"));
    t.gesture("in", i.center(), px(5), "", |t| assert_eq!(marks(t), (Some(165), Some(190))));
    t.gesture("out", o.center(), px(5), "", |t| assert_eq!(marks(t), (Some(160), Some(195))));
    t.gesture("band", vec2(b.cx(), b.b() - 1.0), px(-5), "", |t| assert_eq!(marks(t), (Some(155), Some(185))));
    // the ruler itself places the playhead
    let r = t.node("edit/timeline/ruler");
    t.press(vec2(r.x + 4.0 * 100.0 + 1.0, r.y + 6.0));
    assert_eq!(rate().to_frame_round(t.sh.s.f.t), 100);
    t.to(vec2(r.x + 4.0 * 110.0 + 1.0, r.y + 6.0));
    t.frames(1);
    assert_eq!(rate().to_frame_round(t.sh.s.f.t), 110);
    t.release();
    assert_eq!(rate().to_frame_round(t.sh.s.f.t), 110);
    t.frames(3);
    assert_eq!(t.sh.s.sel.to_vec(), [Obj::Clip(14)], "the clip under the playhead is current");
}
#[test]
fn blade_marquee_and_snapping() {
    let mut t = T::new(project());
    let r = t.rect(16);
    let n = t.steps().len();
    t.hold("b", true);
    t.frames(20);
    let p = vec2(r.x + 4.0 * 20.0 + 1.0, r.cy());
    t.go(&format!("mouse {} {}\ndown {} {}\nup {} {}", p.x, p.y, p.x, p.y, p.x, p.y));
    t.hold("b", false);
    assert_eq!(t.at(16), ("V1".into(), 200, 220));
    assert_eq!((t.steps().len(), t.seq().video[0].clips.len()), (n + 1, 6), "{:?}", t.steps());
    t.undo();
    // rubber band from the gap over V1 and A1
    let (g, e) = (t.rect(14), t.rect(16));
    let a = vec2(g.r() + 40.0, g.y + 30.0);
    t.drag(a, vec2(e.x + 20.0 - a.x, 0.0), "");
    assert_eq!(t.sh.s.sel.to_vec(), [Obj::Clip(16)]);
    assert!(t.sh.s.held);
    t.drag(a, vec2(g.x + 20.0 - a.x, 0.0), "shift");
    assert_eq!(t.sh.s.sel.len(), 2);
    t.carry(a, vec2(60.0, 10.0), "");
    t.go("key esc");
    t.release();
    // a gap is chosen (6.6), what was is not any more; the rest of the lane clears
    t.drag(a, vec2(0.0, 0.0), "");
    assert!(matches!(t.sh.s.sel.to_vec()[..], [Obj::Gap(_, x)] if x == f(144)), "{:?}", t.sh.s.sel.to_vec());
    // snapping: 3 pt beside the end of 14 it lands on it
    t.sh.s.toggles.snap = true;
    let b = t.body(16);
    t.drag(b, px(-56) + vec2(3.0, 0.0), "");
    assert_eq!(t.at(16).1, 144);
    t.undo();
    t.drag(b, px(-56) + vec2(3.0, 0.0), "shift");
    assert_ne!(t.at(16).1, 144);
}
#[test]
fn keys_and_verbs() {
    let mut t = T::new(project());
    let click = |t: &mut T, id: Id| {
        let p = t.body(id);
        t.drag(p, vec2(0.0, 0.0), "");
    };
    let before = t.json();
    click(&mut t, 14);
    assert_eq!(rate().to_frame_round(t.sh.s.f.t), 110, "the playhead goes into the clip");
    for (key, n) in [("]", 1), ("[", -1), ("shift+]", 1)] {
        t.go(&format!("key {key}"));
        assert_eq!(t.at(14).1, 96 + n, "{key}");
        t.undo();
    }
    // key repeats are one step
    let n = t.steps().len();
    t.go("key ]\nkey ]\nkey ]");
    assert_eq!((t.at(14).1, t.steps().len()), (99, n + 1));
    t.undo();
    assert_eq!(t.json(), before);
    t.go("key d");
    assert!(!t.seq().clip(14).unwrap().enabled);
    t.go("key d");
    assert!(t.seq().clip(14).unwrap().enabled);
    t.go("key cmd+d");
    assert_eq!(t.seq().video[0].clips.len(), 6);
    let Some(Obj::Clip(c)) = t.sh.s.sel.iter().last().cloned() else { panic!() };
    assert_eq!(t.at(c).1, 144, "right after it");
    t.undo();
    // copy and paste at the playhead on the target tracks
    click(&mut t, 16);
    t.go("key cmd+c");
    t.sh.s.place_playhead(f(300), false);
    t.frames(2);
    t.go("key cmd+v");
    assert_eq!(t.seq().video[0].clips.len(), 6);
    // the result is selected as after a drop and looked at; the next one goes behind it
    assert_eq!((rate().to_frame_round(t.sh.s.f.t), t.sh.s.sel.len(), t.sh.s.held), (347, 1, false));
    t.go("key cmd+v");
    assert_eq!(t.seq().video[0].clips.iter().map(|c| rate().to_frame_round(c.start)).filter(|s| (300..400).contains(s)).collect::<Vec<_>>(), [300, 348]);
    t.undo();
    t.undo();
    t.zoom(PPF, 0);
    // remove and close
    click(&mut t, 12);
    t.go("key backspace");
    assert!(!t.has(12) && !t.has(13) && t.at(14).1 == 96);
    t.undo();
    click(&mut t, 12);
    t.go("key shift+backspace");
    assert!(!t.has(12) && t.at(14).1 == 48);
    t.undo();
    // split, trims to the playhead
    click(&mut t, 12);
    t.sh.s.place_playhead(f(60), false);
    t.frames(2);
    t.go("key b");
    assert_eq!(t.at(12), ("V1".into(), 48, 60));
    t.undo();
    t.frames(2);
    click(&mut t, 12);
    t.sh.s.place_playhead(f(60), false);
    t.frames(2);
    t.go("key alt+w");
    assert_eq!((t.at(12).2, t.at(13).2, t.at(14).1), (60, 60, 96));
    t.undo();
    t.go("key q");
    assert_eq!((t.at(12), t.at(14).1), (("V1".into(), 48, 84), 84));
    t.undo();
    // edit points: both sides roll with the nudge keys
    let r = t.rect(12);
    t.drag(vec2(r.x + 1.0, r.y + r.h * 0.6), vec2(0.0, 0.0), "");
    assert_eq!(t.sh.s.sel.len(), 2);
    t.go("key ]");
    assert_eq!((t.at(10).2, t.at(12).1), (49, 49));
    t.undo();
    // a transition on the selected edit
    t.go("key cmd+t");
    assert!(t.seq().clip(12).unwrap().head.is_some() && t.seq().clip(13).unwrap().head.is_some());
    t.undo();
    // marker
    t.sh.s.place_playhead(f(33), false);
    t.frames(2);
    t.go("key m");
    assert!(t.seq().markers.iter().any(|m| m.t == f(33)));
    t.undo();
    // the range between in and out
    t.go("key alt+backspace");
    assert_eq!(t.at(30), ("A2".into(), 0, 160));
    t.undo();
    assert_eq!(t.json(), before);
    // everything, nothing
    t.go("key shift+cmd+a\nkey cmd+a");
    assert_eq!(t.sh.s.sel.len(), 10);
    t.go("key shift+cmd+a");
    assert!(t.sh.s.sel.is_empty());
}
#[test]
fn hits_at_the_ends_of_the_zoom() {
    let mut t = T::new(project());
    // single frames: every frame of a clip can be pressed, its edge still trims
    t.zoom(64.0, 196);
    let r = t.rect(16);
    let a = vec2(r.x + 6.0, r.y + r.h * 0.6);
    t.drag(a, vec2(64.0 * 2.0, 0.0), "");
    assert_eq!(t.at(16).1, 202);
    t.undo();
    // the whole timeline in a few points: clips are selected, not trimmed by accident
    t.zoom(0.45, 0);
    let r = t.rect(12);
    t.drag(vec2(r.cx(), r.y + r.h * 0.6), vec2(0.0, 0.0), "");
    assert_eq!(t.sh.s.sel.to_vec(), [Obj::Clip(12)]);
    let n = t.steps().len();
    t.drag(vec2(r.cx(), r.y + r.h * 0.6), vec2(0.0, 40.0), "");
    assert!(t.steps().len() <= n + 1);
}
#[test]
fn headers_lanes_and_speed() {
    let mut t = T::new(project());
    let tk = |t: &T, n: usize| t.seq().audio[n].clone();
    // states are commands; with several tracks selected all change
    t.go("click edit/timeline/A1/enabled\nclick edit/timeline/A1/solo\nclick edit/timeline/A1/lock\nclick edit/timeline/A1/sync\nclick edit/timeline/A1/target");
    let k = tk(&t, 0);
    assert_eq!((k.muted, k.solo, k.locked, k.sync_lock, k.target), (true, true, true, false, false));
    // a locked track: nothing moves
    let before = t.json();
    let a = t.body(11);
    t.drag(a, px(10), "");
    assert_eq!(t.json(), before);
    for _ in 0..5 {
        t.undo();
    }
    t.go("click edit/timeline/A1/header\nmods shift\nclick edit/timeline/A2/header\nmods\nclick edit/timeline/A2/enabled");
    assert!(tk(&t, 0).muted && tk(&t, 1).muted);
    t.undo();
    // order
    let (a, b) = (t.node("edit/timeline/V2/header"), t.node("edit/timeline/V1/header"));
    let n = t.steps().len();
    t.drag(vec2(a.x + 100.0, a.y + 12.0), vec2(0.0, b.y - a.y), "");
    assert_eq!((t.seq().video[0].id, t.steps().len()), (2, n + 1));
    t.undo();
    // copy with contents
    t.drag(vec2(a.x + 100.0, a.y + 12.0), vec2(0.0, 10.0), "alt");
    assert_eq!(t.seq().video.len(), 3);
    t.undo();
    // height is view state: no step
    let h = t.node("edit/timeline/A2/height");
    let (n, r) = (t.steps().len(), t.rect(30).h);
    t.drag(h.center(), vec2(0.0, 30.0), "");
    assert_eq!((t.rect(30).h, t.steps().len()), (r + 30.0, n));
    // name
    t.go("click edit/timeline/A2/header\nkey enter\ntype Music\nkey enter");
    assert_eq!(tk(&t, 1).name, "Music");
    t.undo();
    // its lanes: the volume over time
    let p = t.node("edit/timeline/A2/header");
    let p = vec2(p.x + 100.0, p.y + 12.0);
    t.go(&format!("mouse {0} {1}\ndown {0} {1}\nup {0} {1}\ncommand track.lanes\nwait 0.1", p.x, p.y));
    let r = t.rect(30);
    let y0 = r.b() + 1.0 + 2.0 + 44.0 * 0.25;
    let vol = |t: &T| t.seq().audio[1].audio.float(schemas::track_audio(), "volume", Time::ZERO);
    t.gesture("automation", vec2(r.x + 300.0, y0), vec2(0.0, 8.0), "", |t| assert!(vol(t) < -2.0, "{}", vol(t)));
    for x in [100.0, 400.0] {
        let p = vec2(r.x + x, y0);
        t.go(&format!("mods alt\nmouse {0} {1}\ndown {0} {1}\nup {0} {1}\nmods", p.x, p.y));
    }
    let keys = |t: &T| t.seq().audio[1].audio.keys("volume").map(|k| k.iter().map(|k| rate().to_frame_round(k.t)).collect::<Vec<_>>()).unwrap_or_default();
    assert_eq!(keys(&t), [25, 100]);
    t.gesture("automation key", vec2(r.x + 400.0, y0), px(10), "", |t| assert_eq!(keys(t), [25, 110]));
    // what else they are stays: the course, what they do outside of themselves, a disabled one
    for a in [json!({"op": "ease", "at": "25f", "preset": "bounce_in_out"}), json!({"op": "loop", "mode": "ping_pong"}), json!({"op": "add", "at": "200f", "value": -3}), json!({"op": "edit", "edits": [{"target": "track:A2", "param": "volume", "at": "200f", "enabled": false}]})] {
        let mut a = a;
        if a["op"] != "edit" {
            (a["target"], a["param"]) = (json!("track:A2"), json!("volume"));
        }
        t.sh.s.app.call(&Ctx::none(), "keyframe", a).unwrap();
    }
    t.frames(2);
    let is = |t: &T| {
        let a = &t.seq().audio[1].audio;
        (a.around("volume"), a.keys("volume").unwrap().iter().map(|k| (k.interp, k.ease[0], k.off)).collect::<Vec<_>>())
    };
    let was = is(&t);
    assert!(was.0.after == Again::PingPong && was.1[0].0 == Interp::Bounce && was.1[0].1 == 2.0 && was.1[2].2, "{was:?}");
    t.gesture("automation key", vec2(r.x + 400.0, y0), px(10), "", |t| assert_eq!((keys(t)[1], is(t)), (110, was.clone())));
    for _ in 0..4 {
        t.undo();
    }
    t.undo();
    t.undo();
    // speed: the boundary at the end of the speed lane
    let b = t.body(16);
    t.go(&format!("rclick edit/timeline/tracks/clip.16\nclick sub.menu.speed\nclick tl.speed_lane\nwait 0.1\nmouse {} {}", b.x, b.y));
    let r = t.rect(16);
    t.gesture("speed", vec2(r.r() - 2.0, r.y + 15.0 + 9.0), px(48), "", |t| {
        let c = t.seq().clip(16).unwrap().clone();
        assert!((c.speed - 0.5).abs() < 0.02, "{}", c.speed);
        assert_eq!(t.at(16).2, 296);
    });
}
#[test]
fn views_follow_and_scroll() {
    let mut t = T::new(project());
    let n = t.steps().len();
    // ⌘-scroll zooms at the pointer, scrolling pans, the project does not change
    let r = t.rect(16);
    let p = vec2(r.x + 20.0, r.cy());
    let frame = |t: &T, x: f32| (x - t.rect(10).x) as f64 / (t.sh.s.tl.scale / rate().fps());
    let f0 = frame(&t, p.x);
    t.go(&format!("mouse {} {}\nmods cmd\nscroll edit/timeline/tracks/clip.16 0 60\nmods", p.x, p.y));
    let s1 = t.sh.s.tl.scale;
    assert!(s1 > PPF * rate().fps() * 1.2, "{s1}");
    t.go("command view.zoomOut");
    assert!(t.sh.s.tl.scale < s1);
    assert!(f0 > 0.0);
    t.go("scroll edit/timeline/tracks/clip.16 -100 0");
    assert!(t.sh.s.tl.origin > Time::ZERO);
    t.go("key z");
    t.frames(2);
    assert_eq!(t.sh.s.tl.origin, Time::ZERO);
    // a command that puts the playhead elsewhere shows it
    t.zoom(PPF, 0);
    t.go("key end");
    t.frames(3);
    let x = t.sh.s.tl.x(t.sh.s.f.t);
    assert!(x >= 0.0 && x <= t.sh.s.tl.width, "{x}");
    assert_eq!(t.steps().len(), n);
    // a drag at the edge scrolls, what is dragged stays under the pointer
    t.zoom(PPF, 0);
    t.sh.s.place_playhead(Time::ZERO, false);
    t.frames(2);
    t.zoom(PPF, 0);
    let a = t.body(16);
    t.carry(a, vec2(t.sh.s.tl.width + t.node("edit/timeline/ruler").x - 8.0 - a.x, 0.0), "");
    t.frames(30);
    assert!(t.sh.s.tl.origin > f(40), "{:?}", t.sh.s.tl.origin.secs());
    t.release();
    assert!(t.at(16).1 > 440, "{:?}", t.at(16));
    t.undo();
}
/// Things from other panels: what a drop will do is worked out before, the drop does exactly that.
#[test]
fn drops() {
    let mut t = T::new(project());
    let src = vec2(700.0, 8.0);
    // the top left corner of the window plays the browser
    fn frame(t: &mut T, script: &str, o: &Obj) {
        let T { sh, hl, .. } = t;
        let o = o.clone();
        hl.run(script, &mut |ui: &mut Ui| {
            sh.ui(ui);
            let id = ui.make_id("test-source");
            let r = ui.interact(rect(680.0, 0.0, 40.0, 16.0), id, Sense::CLICK | Sense::DRAG);
            let o = o.clone();
            ui.drag_source(&r, move || ObjDrag(vec![o]), |_, _| {});
        })
        .unwrap();
    }
    let drop = |t: &mut T, o: Obj, to: Vec2, cancel: bool| {
        frame(t, &format!("wait 0.02\nmouse {} {}\ndown {} {}", src.x, src.y, src.x, src.y), &o);
        for i in 1..=6 {
            let p = src + (to - src) * (i as f32 / 6.0);
            frame(t, &format!("mouse {} {}", p.x, p.y), &o);
        }
        frame(t, &format!("mouse {} {}", to.x + 0.5, to.y), &o);
        if cancel {
            frame(t, "key esc", &o);
        }
        frame(t, &format!("up {} {}\nwait 0.05", to.x, to.y), &o);
        t.frames(2);
    };
    let before = t.json();
    let lane = t.rect(16);
    // the gap behind 14, lower part: overwrite, picture on V1, sound on the first target track
    let x0 = t.rect(10).x;
    let at = |fr: i64| x0 + (fr as f64 * PPF) as f32 + 1.0;
    let clips = |t: &T| t.seq().tracks().map(|k| k.clips.len()).collect::<Vec<_>>();
    let was = clips(&t);
    drop(&mut t, Obj::Media(7), vec2(at(260), lane.y + lane.h * 0.7), true);
    assert_eq!(t.json(), before, "Esc");
    drop(&mut t, Obj::Media(7), vec2(at(260), lane.y + lane.h * 0.7), false);
    let now = clips(&t);
    assert_eq!((now[0], now[2]), (was[0] + 1, was[2] + 1), "{:?}", t.steps());
    let n = t.sh.s.ids(pn_views::Kind::Clip);
    assert_eq!((n.len(), t.sh.s.held), (1, false), "what was dropped is selected, as after a press");
    assert_eq!((t.at(n[0]).0.as_str(), t.at(n[0]).1), ("V1", 260));
    t.undo();
    assert_eq!(t.json(), before);
    // upper third: insert
    drop(&mut t, Obj::Media(7), vec2(at(96), lane.y + lane.h * 0.15), false);
    assert_eq!((t.at(14).1, t.at(16).1), (96 + 480, 200 + 480));
    t.undo();
    // another lane decides where the picture goes
    let v2 = t.rect(20);
    drop(&mut t, Obj::Media(7), vec2(at(300), v2.y + v2.h * 0.7), false);
    let n = t.sh.s.ids(pn_views::Kind::Clip);
    assert_eq!(t.at(n[0]).0, "V2");
    t.undo();
    // sound only, on the lane under the pointer
    let a2 = t.rect(30);
    drop(&mut t, Obj::Media(8), vec2(at(300), a2.y + a2.h * 0.7), false);
    let n = t.sh.s.ids(pn_views::Kind::Clip);
    assert_eq!((t.at(n[0]).0.as_str(), n.len()), ("A2", 1));
    t.undo();
    // below everything: a new track
    drop(&mut t, Obj::Media(8), vec2(at(300), a2.b() + 20.0), false);
    assert_eq!((t.seq().audio.len(), t.steps().len()), (3, 2), "{:?}", t.steps());
    t.undo();
    // titles, effects, transitions
    drop(&mut t, Obj::Preset("title:basic".into()), vec2(at(300), v2.y + v2.h * 0.7), false);
    assert_eq!(t.seq().video[1].clips.len(), 2);
    t.undo();
    drop(&mut t, Obj::Preset("fx:gaussian_blur".into()), vec2(at(220), lane.y + lane.h * 0.6), false);
    assert_eq!(t.seq().clip(16).unwrap().fx.len(), 1);
    t.undo();
    drop(&mut t, Obj::Preset("transition:cross_dissolve".into()), vec2(at(55), lane.y + lane.h * 0.6), false);
    assert!(t.seq().clip(12).unwrap().head.is_some());
    t.undo();
    // a wrong place does nothing
    drop(&mut t, Obj::Preset("fx:gaussian_blur".into()), vec2(at(100), a2.y + a2.h * 0.6), false);
    assert_eq!(t.json(), before);
}
/// Ten thousand clips on a hundred tracks: what is visible is what costs.
#[test]
fn many_clips_are_cheap() {
    let mut p = project();
    let sid = p.active_sequence;
    let s = p.seq_mut(sid).unwrap();
    let mut id = 10_000;
    s.video = (0..50)
        .map(|k| {
            let clips = (0..60).map(|n| { id += 1; clip(id, 0, 7, n * 50, 48, 100) }).collect();
            track(100 + k, TrackKind::Video, clips)
        })
        .collect();
    s.audio = (0..50)
        .map(|k| {
            let clips = (0..60).map(|n| { id += 1; clip(id, 0, 8, n * 50, 48, 100) }).collect();
            track(200 + k, TrackKind::Audio, clips)
        })
        .collect();
    let mut t = T::new(p);
    t.hl.ui.set_recording(false);
    let mut worst: f64 = 0.0;
    let mut report = vec![];
    for ppf in [0.4, 1.0, 4.0, 20.0] {
        t.zoom(ppf, 0);
        t.frames(5);
        // scrolling: the whole window, every frame different
        let mut v = vec![];
        for i in 0..30 {
            t.sh.s.tl.origin = f(i * 3);
            t.frames(1);
            v.push(t.hl.cpu_ms);
        }
        v.sort_by(f64::total_cmp);
        report.push((ppf, v[v.len() / 2]));
        worst = worst.max(v[v.len() / 2]);
    }
    println!("whole window, median cpu ms by points per frame: {report:?}");
    // the timeline alone, without the other panels
    for ppf in [0.4, 4.0] {
        t.zoom(ppf, 0);
        let mut v = vec![];
        for i in 0..30 {
            t.sh.s.tl.origin = f(i * 3);
            let T { sh, hl, .. } = &mut t;
            hl.step(1.0 / 60.0, &mut |ui: &mut Ui| {
                sh.s.begin_frame();
                let r = ui.screen();
                sh.panels.timeline.ui(ui, &mut sh.s, rect(r.x, r.y + 500.0, r.w, r.h - 500.0));
                sh.s.end_frame();
            });
            v.push(hl.cpu_ms);
        }
        v.sort_by(f64::total_cmp);
        println!("timeline panel alone at {ppf}: median {:.2} ms", v[v.len() / 2]);
    }
    // everything selected must not be slow either
    let every: Vec<Obj> = t.seq().tracks().flat_map(|k| k.clips.iter()).map(|c| Obj::Clip(c.id)).collect();
    t.sh.s.sel.set(every);
    t.sh.s.hold();
    let mut v = vec![];
    for i in 0..10 {
        t.sh.s.tl.origin = f(i * 3);
        let T { sh, hl, .. } = &mut t;
        hl.step(1.0 / 60.0, &mut |ui: &mut Ui| {
            sh.s.begin_frame();
            let r = ui.screen();
            sh.panels.timeline.ui(ui, &mut sh.s, rect(r.x, r.y + 500.0, r.w, r.h - 500.0));
            sh.s.end_frame();
        });
        v.push(hl.cpu_ms);
    }
    v.sort_by(f64::total_cmp);
    println!("timeline panel with {} selected clips: median {:.2} ms", t.sh.s.sel.len(), v[5]);
    worst = worst.max(v[5]);
    let limit = if cfg!(debug_assertions) { 40.0 } else { 4.0 };
    assert!(worst < limit, "{report:?}");
}

// ---------------------------------------------------------------- findings of  and appearance-1.md
/// A cut-down project without the clip far behind: the whole timeline is in view.
fn short() -> Project {
    let mut p = project();
    let sid = p.active_sequence;
    let s = p.seq_mut(sid).unwrap();
    Arc::make_mut(&mut s.video[0]).clips.retain(|c| c.id != 18);
    Arc::make_mut(&mut s.audio[1]).clips.clear();
    p
}
/// Words of the plate at the pointer.
fn plate(t: &T) -> String {
    t.hl.tree().nodes.iter().find(|n| n.path.ends_with("drag.words")).map(|n| n.label.clone()).unwrap_or_default()
}
/// 3: the scale is frozen while something is dragged, whatever that does to the length of the timeline.
#[test]
fn fitted_scale_is_frozen_during_drags() {
    for events in [1, 2, 8, 20, 40] {
        let mut t = T::new(short());
        t.zoom(0.0001, 0);
        let fit = t.sh.s.tl.scale;
        let r = t.rect(16);
        let a = vec2(r.r() - 6.0, r.y + 6.0);
        let want = (40.0 / (fit / rate().fps())).round() as i64;
        t.press(a);
        for i in 1..=events {
            t.to(a - vec2(40.0 * i as f32 / events as f32, 0.0));
            assert_eq!(t.sh.s.tl.scale, fit, "{events} events");
        }
        // the edge is under the hand
        let edge = t.rect(16).r();
        assert!((edge - (r.r() - 40.0)).abs() <= 2.0, "{edge} {}", r.r() - 40.0);
        t.release();
        assert_eq!(t.at(16).2, 248 - want, "{events} events");
        t.frames(2);
        assert!(t.sh.s.tl.scale > fit * 1.01, "fitted again after the release");
        assert_eq!(t.sh.s.tl.origin, Time::ZERO);
    }
    // longer: the same, and it is all in view afterwards
    let mut t = T::new(short());
    t.zoom(0.0001, 0);
    let fit = t.sh.s.tl.scale;
    let r = t.rect(16);
    t.carry(vec2(r.r() - 6.0, r.y + r.h * 0.6), vec2(60.0, 0.0), "");
    assert_eq!(t.sh.s.tl.scale, fit);
    t.release();
    t.frames(2);
    assert!(t.sh.s.tl.scale < fit);
}
/// 19: held, `⇧N` takes the thing alone, also in the middle of a drag; tapped it is the toggle.
#[test]
fn without_links() {
    let mut t = T::new(project());
    let r = t.rect(12);
    let cut = vec2(r.x + 1.0, r.y + r.h * 0.6);
    let shift_n = |t: &mut T, down: bool| {
        use pn_ui::prelude::{Event, Key, Mods};
        let (k, m) = (Key::parse("n").unwrap(), Mods::SHIFT);
        if down {
            t.go("mods shift");
        }
        t.hl.event(if down { Event::Key { key: k, mods: m, repeat: false } } else { Event::KeyUp { key: k, mods: Mods::NONE } });
        t.frames(1);
        if down {
            // the shift may be let go
            t.go("mods");
        }
    };
    // from before the press
    shift_n(&mut t, true);
    t.carry(cut, px(-12), "");
    assert!(t.hl.tree().find("mode-chip").is_some(), "the state is seen");
    t.release();
    shift_n(&mut t, false);
    assert_eq!((t.at(10).2, t.at(12).1, t.at(11).2, t.at(13).1), (36, 36, 48, 48), "a J-cut");
    assert!(t.sh.s.toggles.linked, "a hold is no tap");
    t.undo();
    // in the middle of the drag; the partners go back and stay there
    t.carry(cut, px(-12), "");
    assert_eq!(t.at(11).2, 36);
    shift_n(&mut t, true);
    t.frames(1);
    assert_eq!((t.at(10).2, t.at(11).2), (36, 48));
    shift_n(&mut t, false);
    t.frames(1);
    assert_eq!((t.at(10).2, t.at(11).2), (36, 48));
    t.release();
    assert!(t.sh.s.toggles.linked);
    assert_eq!((t.at(10).2, t.at(11).2), (36, 48));
    t.undo();
    // moving, with a press that its shift does not make an extension
    let a = t.body(14);
    shift_n(&mut t, true);
    t.drag(a, px(9), "");
    shift_n(&mut t, false);
    assert_eq!((t.at(14).1, t.at(15).1), (105, 96));
    t.undo();
    // a tap
    t.go("key shift+n");
    t.frames(2);
    assert!(!t.sh.s.toggles.linked);
    t.go("key shift+n");
    t.frames(2);
    assert!(t.sh.s.toggles.linked);
    // unlinking one side frees the cut
    t.sh.s.app.call(&pn_commands::Ctx::none(), "edit", serde_json::json!({"op": "unlink", "clips": ["clip:12"]})).unwrap();
    t.frames(2);
    t.drag(cut, px(-12), "");
    assert_eq!((t.at(10).2, t.at(12).1, t.at(11).2, t.at(13).1), (36, 36, 48, 48));
    t.undo();
    let r = t.rect(13);
    t.drag(vec2(r.x + 1.0, r.y + r.h * 0.6), px(-12), "");
    assert_eq!((t.at(10).2, t.at(12).1, t.at(11).2, t.at(13).1), (48, 48, 36, 36));
}
/// 22: an empty timeline shows a minute; what comes first is shown whole, with the playhead.
#[test]
fn empty_timeline() {
    let mut p = project();
    let sid = p.active_sequence;
    let s = p.seq_mut(sid).unwrap();
    for k in s.video.iter_mut().chain(s.audio.iter_mut()) {
        Arc::make_mut(k).clips.clear();
    }
    (s.markers, s.mark_in, s.mark_out) = (vec![], None, None);
    let mut t = T::new(p);
    t.zoom(0.0001, 0);
    let secs = t.sh.s.tl.width as f64 / t.sh.s.tl.scale;
    assert!((55.0..65.0).contains(&secs), "{secs}");
    for k in 0..3 {
        t.sh.s.sel.replace(Obj::Media(7));
        t.frames(2);
        t.go("key ,");
        t.frames(3);
        let x = t.sh.s.tl.x(t.sh.s.f.t);
        assert!((0.0..t.sh.s.tl.width).contains(&x), "{k}: {x}");
        // the media item stays the source; the playhead is on the last picture of the new clip, the next one goes behind it
        assert_eq!(t.sh.s.sel.to_vec(), [Obj::Media(7)]);
        let c = t.seq().video[0].clips.last().unwrap().id;
        assert_eq!(t.at(c), ("V1".into(), k * 480, (k + 1) * 480));
        assert_eq!(rate().to_frame_round(t.sh.s.f.t), (k + 1) * 480 - 1);
        let shown = t.sh.s.tl.width as f64 / t.sh.s.tl.scale * 24.0;
        assert!(shown >= ((k + 1) * 480) as f64, "{k}: {shown}");
    }
}
/// 24: one transition per selected cut, and the clips stay selected.
#[test]
fn transitions_on_selected_cuts() {
    let mut t = T::new(project());
    for (i, id) in [10, 12, 14].into_iter().enumerate() {
        let p = t.body(id);
        if i > 0 {
            t.go("mods cmd");
        }
        t.go(&format!("mouse {0} {1}\ndown {0} {1}\nup {0} {1}\nmods", p.x, p.y));
    }
    let sel = t.sh.s.sel.to_vec();
    assert_eq!(sel.len(), 3);
    let n = t.steps().len();
    t.go("key cmd+t");
    let has = |t: &T, id: Id| t.seq().clip(id).unwrap().head.is_some();
    assert_eq!([10, 12, 14, 11, 13, 15].map(|i| has(&t, i)), [false, true, true, false, true, true], "each cut once, the linked sound too");
    assert_eq!((t.sh.s.sel.to_vec(), t.steps().len()), (sel, n + 1));
    t.undo();
}
/// 2: what a ripple moves and what stays is counted and named.
#[test]
fn ripples_are_announced() {
    let mut t = T::new(project());
    // A3 locked, with a clip behind the edit
    let call = |t: &mut T, tool: &str, a: serde_json::Value| {
        t.sh.s.app.call(&pn_commands::Ctx::none(), tool, a).unwrap();
        t.frames(2);
    };
    call(&mut t, "track", serde_json::json!({"op": "set", "track": "V2", "values": {"locked": true}}));
    call(&mut t, "edit", serde_json::json!({"op": "unlink", "clips": ["clip:10", "clip:12", "clip:14"]}));
    let p = t.body(10);
    t.drag(p, vec2(0.0, 0.0), "");
    t.sh.s.place_playhead(f(30), false);
    t.frames(2);
    t.go("key w");
    t.frames(2);
    let said: Vec<String> = t.sh.s.notices.iter().map(|n| n.text.clone()).collect();
    let last = said.last().cloned().unwrap_or_default();
    // V2 is locked; the sound of V1, no longer linked, has no room
    assert!(last.contains("moves 4 clips · 1 track") && last.contains("V2, A1 did not follow"), "{said:?}");
    t.undo();
    // a music bed under the cut: the same clip, byte for byte, whatever ripples
    let mut t = T::new(project());
    let music = |t: &T| serde_json::to_string(&*t.seq().clip(30).unwrap().clone()).unwrap();
    let was = music(&t);
    let p = t.body(12);
    t.drag(p, vec2(0.0, 0.0), "");
    t.sh.s.place_playhead(f(60), false);
    t.frames(2);
    for k in ["q", "w", "shift+backspace", "cmd+d"] {
        let n = t.steps().len();
        t.go(&format!("key {k}"));
        t.frames(1);
        assert_eq!((t.steps().len(), music(&t) == was), (n + 1, true), "{k}");
        t.undo();
        t.drag(p, vec2(0.0, 0.0), "");
        t.sh.s.place_playhead(f(60), false);
        t.frames(2);
    }
    let r = t.rect(12);
    t.carry(vec2(r.r() - 6.0, r.y + 6.0), px(-10), "");
    assert!(plate(&t).contains("moves 4 clips · 2 tracks") && !plate(&t).contains("covers"), "{}", plate(&t));
    t.release();
    assert_eq!(music(&t), was);
}
/// 32: a ripple stops where a linked clip is locked.
#[test]
fn locked_partner_stops_a_ripple() {
    let mut t = T::new(project());
    t.go("click edit/timeline/V1/lock");
    let p = t.body(13);
    t.drag(p, vec2(0.0, 0.0), "");
    let before = t.json();
    for k in ["q", "w"] {
        t.go(&format!("key {k}"));
        assert_eq!(t.json(), before, "{k}");
    }
    let r = t.rect(13);
    t.carry(vec2(r.r() - 6.0, r.y + 6.0), px(-10), "");
    assert!(plate(&t).contains("V1 is locked"), "{}", plate(&t));
    t.release();
    assert!(t.json() == before, "ripple trim");
}
/// 36: no snapping to where the linked partner was a moment ago.
#[test]
fn snapping_only_to_targets() {
    let mut t = T::new(project());
    t.sh.s.toggles.snap = true;
    t.zoom(1.86, 0);
    // 14 and its sound 15, the cut far from every other target
    let r = t.rect(14);
    let a = vec2(r.r() - 5.0, r.y + r.h * 0.6);
    t.press(a);
    let mut ends = vec![];
    for i in 1..=12 {
        t.to(a - vec2(5.0 * i as f32, 0.0));
        ends.push(t.at(14).2);
    }
    // every 5 pt is 2.7 frames; only its own end holds at first
    let moved: Vec<i64> = ends.iter().map(|e| 144 - e).collect();
    for w in moved.windows(2).skip(2) {
        assert!(w[1] > w[0], "{moved:?}");
    }
    t.go("key esc");
    t.release();
}
/// aud-beats: the beats of a song are drawn on its clip as a grid, through all of its height: every one where they are far enough apart, the bars where they
/// are not (and stronger), of these only one that stands alone where they are too near (16, since 12 is off); none that is off. A marker of one's own is drawn at every zoom. What is drawn is told by what
/// differs from the same picture without markers.
#[test]
fn beats_are_drawn() {
    let mut p = project();
    let s = p.active_sequence;
    let song = p.clip_mut(s, 30).unwrap();
    let beat = |i: i64| Time(f(137 * i).0 / 10);
    (song.start, song.key_origin) = (f(5), f(2));
    let q = |id: Id, t: Time| Marker { id, t: t - f(5) + f(2), ..Default::default() };
    song.markers = (1..17).map(|i| Marker { name: if i % 4 == 0 { "1".into() } else { String::new() }, note: "beat".into(), off: i == 13 || i == 12, ..q(500 + i as Id, beat(i)) }).collect();
    // beats that were trimmed away at both ends crowd nothing that is seen: a bar in front of the clip, and one behind it, near its last
    song.markers.push(Marker { name: "1".into(), note: "beat".into(), ..q(700, f(4)) });
    song.markers.push(Marker { name: "1".into(), note: "beat".into(), ..q(701, f(246)) });
    // two of one's own, side by side, in between (and not in the order of time)
    song.markers.insert(0, q(600, f(130)));
    song.markers.push(q(601, f(127)));
    // (so that the view can be zoomed out far enough)
    p.clip_mut(s, 18).unwrap().start = f(20_000);
    let mut t = T::new(p);
    t.sh.s.place_playhead(f(2000), false);
    t.frames(2);
    let shot = |t: &mut T| {
        t.frames(3);
        let (w, _) = t.hl.pixel_size();
        (t.hl.pixels().unwrap(), w as usize)
    };
    for (ppf, every) in [(PPF, 1i64), (1.0, 4), (0.25, 16)] {
        t.zoom(ppf, 0);
        let r = t.rect(30);
        let (with, w) = shot(&mut t);
        t.sh.s.app.engine.doc.edit("none", "", |p| { p.clip_mut(s, 30)?.markers.clear(); Ok(()) }).unwrap();
        let (without, _) = shot(&mut t);
        t.undo();
        // columns in which something is drawn, in a row of the clip: (first, width, how strong)
        let columns = |share: f32| -> Vec<(f32, usize, i32)> {
            let y = ((r.y + r.h * share) * 2.0) as usize;
            let mut out: Vec<(f32, usize, i32)> = vec![];
            let mut last = usize::MAX;
            for x in (r.x * 2.0) as usize..((r.r() * 2.0) as usize).min(w) {
                let i = (y * w + x) * 4;
                let d = (0..3).map(|c| (with[i + c] as i32 - without[i + c] as i32).abs()).sum::<i32>();
                if d > 6 {
                    match out.last_mut().filter(|_| last + 1 == x) {
                        Some(o) => (o.1, o.2) = (o.1 + 1, o.2.max(d)),
                        None => out.push((x as f32 * 0.5, 1, d)),
                    }
                    last = x
                }
            }
            out
        };
        let x = |time: Time| r.x + ((time - f(5)).secs() * rate().fps() * ppf) as f32;
        let seen = |x: f32| x < r.r() && x * 2.0 < w as f32;
        let beats: Vec<i64> = (1..17).filter(|i| i % every == 0 && ![12, 13].contains(i) && seen(x(beat(*i)))).collect();
        let lines = columns(0.8);
        assert_eq!(lines.len(), beats.len(), "{ppf}: {lines:?} for beats {beats:?}");
        for (l, i) in lines.iter().zip(&beats) {
            assert!((l.0 - x(beat(*i))).abs() <= 1.0 && l.1 <= 2, "{ppf}: beat {i} at {}: {l:?}", x(beat(*i)));
        }
        let (bars, others): (Vec<_>, Vec<_>) = lines.iter().zip(&beats).partition(|b| b.1 % 4 == 0);
        for b in &bars {
            assert!(others.iter().all(|o| b.0.2 > 3 * o.0.2 / 2), "{ppf}: the bars are stronger: {bars:?} {others:?}");
        }
        // houses: on every line, and where there is one of one's own
        let mut want: Vec<f32> = beats.iter().map(|i| x(beat(*i))).chain([127, 130].map(|n| x(f(n)))).filter(|x| seen(*x)).collect();
        want.sort_by(f32::total_cmp);
        let y = t.node("edit/timeline/tracks/clip.30").y;
        let top = (0..20).map(|k| columns((y + k as f32 * 2.0 - r.y) / r.h)).max_by_key(|v| v.iter().map(|o| o.1).sum::<usize>()).unwrap();
        for w in &want {
            assert!(top.iter().any(|o| o.0 - 1.0 <= *w && o.0 + o.1 as f32 * 0.5 + 1.0 >= *w && o.1 >= 8), "{ppf}: no house at {w}: {top:?}");
        }
        for o in &top {
            assert!(want.iter().any(|w| o.0 - 1.0 <= *w && o.0 + o.1 as f32 * 0.5 + 1.0 >= *w), "{ppf}: a house at {} for {want:?}", o.0);
        }
        // and that is what can be taken: under the pointer there is a marker where a house is, and the clip where one would be
        let row = (0..20).map(|k| y + k as f32 * 2.0).max_by_key(|y| columns((y - r.y) / r.h).iter().map(|o| o.1).sum::<usize>()).unwrap();
        for i in (1..17).filter(|i| seen(x(beat(*i)) + 8.0)) {
            let at = x(beat(i));
            let near = want.iter().map(|w| (w - at).abs()).fold(f32::MAX, f32::min);
            let drawn = near < 1.0;
            if !drawn && near < 12.0 {
                continue;
            }
            t.go(&format!("mouse {} {}", at, row + 1.0));
            t.frames(2);
            assert_eq!(t.hl.ui.hint().contains("double-click edits"), drawn, "{ppf}: beat {i}: {}", t.hl.ui.hint());
        }
    }
}
/// aud-beats: an edit lands on the beats of a song that lies under it: on every one where they are far enough apart, on the bars where they are not, on
/// none where these are too near; on none that is off, nor on those of the clip that moves; a clip edge comes first.
#[test]
fn edits_land_on_beats() {
    let mut p = project();
    let s = p.active_sequence;
    let song = p.clip_mut(s, 30).unwrap();
    // (a beat is not on a frame: 13.7, 27.4, ...; the fourth of every four begins a bar)
    let beat = |i: i64| Time(f(137 * i).0 / 10);
    // (its clip begins at 5, and 2 frames into its own time)
    (song.start, song.key_origin) = (f(5), f(2));
    song.markers = (0..17).map(|i| Marker { id: 500 + i as Id, t: beat(i) - f(5) + f(2), name: if i % 4 == 0 { "1".into() } else { String::new() }, note: "beat".into(), off: i == 13, ..Default::default() }).collect();
    let q = p.seq_mut(s).unwrap();
    (q.mark_in, q.mark_out) = (None, None);
    // (nothing else to land on nearby)
    Arc::make_mut(&mut q.video[0]).clips.retain(|c| c.id >= 16);
    Arc::make_mut(&mut q.audio[0]).clips.clear();
    let mut t = T::new(p);
    t.sh.s.toggles.snap = true;
    t.sh.s.place_playhead(f(2000), false);
    t.frames(2);
    let frame = |i: i64| rate().to_frame_round(beat(i));
    // a clip (16 [200, 248) or 20 [60, 84)), its head `off` points from a frame
    let move_to = |t: &mut T, id: Id, ppf: f64, to: i64, off: f32| -> i64 {
        t.zoom(ppf, 0);
        let (b, from) = (t.body(id), t.at(id).1);
        t.carry(b, vec2(((to - from) as f64 * ppf) as f32 + off, 0.0), "");
        let at = t.at(id).1;
        t.go("key esc");
        t.release();
        at
    };
    let land = |t: &mut T, ppf: f64, to: i64, off: f32| move_to(t, 16, ppf, to, off);
    for i in [9, 10] {
        assert_eq!(land(&mut t, PPF, frame(i), -3.0), frame(i), "beat {i}");
    }
    // a beat is named by its number in its clip, at the snap line
    t.zoom(PPF, 0);
    let b = t.body(16);
    t.carry(b, vec2(((frame(9) - 200) as f64 * PPF) as f32 - 3.0, 0.0), "");
    assert_eq!(t.hl.tree().nodes.iter().find(|n| n.path.ends_with("snap.name")).map(|n| n.label.clone()).as_deref(), Some("c30 Beat 10"));
    t.go("key esc");
    t.release();
    // the one that is off; without snapping
    assert_ne!(land(&mut t, PPF, frame(13), 6.0), frame(13));
    t.sh.s.toggles.snap = false;
    assert_ne!(land(&mut t, PPF, frame(9), 6.0), frame(9));
    t.sh.s.toggles.snap = true;
    // 1 pt to a frame: 13.7 pt between beats, 55 between bars
    assert_eq!(move_to(&mut t, 20, 1.0, frame(8), 2.0), frame(8), "a bar");
    assert_eq!(move_to(&mut t, 20, 1.0, frame(9), 1.0), frame(9) + 1, "a beat among beats");
    // 0.25 pt: 13.7 between bars
    assert_ne!(land(&mut t, 0.25, frame(12), 1.0), frame(12));
    // an edge comes before a beat that is nearer: 200 is the start of 16, and 205.5 a beat
    assert_eq!(move_to(&mut t, 20, 1.3, 203, 0.0), 200);
    // the song itself: its own beats are no targets
    t.zoom(PPF, 0);
    let b = t.body(30);
    t.carry(b, px(30), "");
    let at = t.at(30).1;
    t.go("key esc");
    t.release();
    assert_eq!(at, 35, "{at}");
}
/// 38, 33: plates write timecode, new tracks are named.
#[test]
fn plates_say_what_happens() {
    let mut t = T::new(project());
    let a = t.body(12);
    t.hold("y", true);
    t.carry(a, px(-6), "");
    let p = plate(&t);
    assert!(p.contains("+00:06") && p.contains("00:00:06:10") && !p.contains('.'), "{p}");
    t.go("key esc");
    t.release();
    t.hold("y", false);
    let a = t.body(16);
    let top = t.rect(20);
    t.carry(a, vec2(0.0, top.y - 20.0 - a.y), "");
    let p = plate(&t);
    assert!(p.contains("New track V3"), "{p}");
    // the headers stay beside their lanes
    t.frames(2);
    assert_eq!(t.node("edit/timeline/V1/header").y, t.rect(14).y);
    t.go("key esc");
    t.release();
    // what a ripple moves
    let r = t.rect(12);
    t.carry(vec2(r.r() - 6.0, r.y + 6.0), px(-10), "");
    let p = plate(&t);
    assert!(p.contains("moves ") && p.contains("track"), "{p}");
    t.go("key esc");
    t.release();
}
/// 40: a track without a name of its own is called by its place.
#[test]
fn track_names_follow_their_place() {
    let mut t = T::new(project());
    t.sh.s.app.call(&pn_commands::Ctx::none(), "track", serde_json::json!({"op": "add", "kind": "video"})).unwrap();
    t.frames(2);
    assert_eq!(t.seq().video[2].name, "");
    t.sh.s.app.call(&pn_commands::Ctx::none(), "track", serde_json::json!({"op": "remove", "track": "V2"})).unwrap();
    t.frames(2);
    let n = t.hl.tree().find("edit/timeline/V2/header").unwrap().clone();
    assert_eq!(n.label, "V2");
}
/// A9: where tracks are cut a thumb stands beside them, and the first track seen is whole.
#[test]
fn overflowing_tracks_have_scrollbars() {
    let mut p = project();
    let sid = p.active_sequence;
    let s = p.seq_mut(sid).unwrap();
    for i in 0..8 {
        s.video.push(track(500 + i, TrackKind::Video, vec![]));
        s.audio.push(track(600 + i, TrackKind::Audio, vec![]));
    }
    let mut t = T::new(p);
    let bar = t.node("edit/timeline/scroll.video");
    t.node("edit/timeline/scroll.audio");
    let heads: Vec<Rect> = (1..=10).filter_map(|i| t.hl.tree().find(&format!("edit/timeline/V{i}/header")).map(|n| n.rect)).collect();
    let top = t.node("edit/timeline/ruler").b();
    assert!(heads.iter().all(|r| r.b() <= top + 1.0 || r.y >= top - 0.5), "{top} {heads:?}");
    // pressing beside the thumb pages, dragging it scrolls
    assert_eq!(t.sh.s.tl.scroll_video, 0.0);
    t.drag(vec2(bar.r() - 4.0, bar.y + 4.0), vec2(0.0, 0.0), "");
    let one = t.sh.s.tl.scroll_video;
    assert!(one > 40.0, "{one}");
    t.go("command view.fit");
}
/// B5, B4: markers give way to ears and playhead.
#[test]
fn signs_in_the_ruler_do_not_cover_each_other() {
    let mut p = project();
    let sid = p.active_sequence;
    p.seq_mut(sid).unwrap().markers.push(Marker { id: 41, t: f(161), dur: Time::ZERO, name: "N".into(), note: String::new(), color: LabelColor::Blue, ..Default::default() });
    let t = T::new(p);
    let (near, far) = (t.node("edit/timeline/ruler/marker.41"), t.node("edit/timeline/ruler/marker.40"));
    assert!(near.y < far.y - 6.0, "{near:?} {far:?}");
}
/// 10: a clip has the same handles however it was chosen; nothing selected, none.
#[test]
fn a_clicked_clip_has_handles() {
    let mut p = project();
    let sid = p.active_sequence;
    // media that is not there has no picture: a colour has one
    let k = Arc::make_mut(&mut p.seq_mut(sid).unwrap().video[0]);
    let c = Arc::make_mut(k.clips.iter_mut().find(|c| c.id == 16).unwrap());
    (c.kind, c.media, c.generator) = (ClipKind::Generator, 0, "solid".into());
    let mut t = T::new(p);
    let has = |t: &T| t.hl.tree().nodes.iter().any(|n| n.path.contains("viewer") && n.path.contains("transform/"));
    assert!(!has(&t));
    let p = t.body(16);
    t.drag(p, vec2(0.0, 0.0), "");
    t.to(vec2(900.0, 1000.0));
    t.frames(3);
    assert!(has(&t), "{:?}", t.hl.tree().nodes.iter().filter(|n| n.path.contains("viewer/")).map(|n| n.path.clone()).collect::<Vec<_>>());
    t.go("key escape");
    t.frames(3);
    assert!(t.sh.s.sel.is_empty() && !has(&t));
}
/// 1: a press on the body is a press on the clip, whatever was worked on in it before.
#[test]
fn a_press_on_the_body_is_the_clip() {
    let mut t = T::new(project());
    let (a, b) = (t.body(16), t.body(14));
    t.drag(a, vec2(0.0, 0.0), "");
    t.sh.s.set_sub(Obj::Param("clip:16.opacity".into()));
    t.frames(2);
    t.drag(b, vec2(0.0, 0.0), "");
    t.drag(a, vec2(0.0, 0.0), "");
    assert!(t.sh.s.sub.is_empty(), "{:?}", t.sh.s.sub.to_vec());
    t.go("key backspace");
    assert!(!t.has(16));
}
/// Lengths are written like every other time of the timeline, with its frame separator.
#[test]
fn durations_have_one_form() {
    let mut p = project();
    let sid = p.active_sequence;
    let s = p.seq_mut(sid).unwrap();
    (s.rate, s.drop_frame) = (FrameRate::new(30000, 1001), true);
    let t = T::new(p);
    let d = t.hl.tree().find("edit/timeline/duration").unwrap().value.clone();
    assert!(d.len() == 11 && d.contains(';'), "{d}");
}
/// 25: placing keys leave the media item and its source selected; a drop and a paste select the new clip.
#[test]
fn placing_keys_keep_the_source() {
    let bare = || {
        let mut p = project();
        let sid = p.active_sequence;
        let s = p.seq_mut(sid).unwrap();
        for k in s.video.iter_mut().chain(s.audio.iter_mut()) {
            Arc::make_mut(k).clips.clear();
        }
        (s.markers, s.mark_in, s.mark_out) = (vec![], None, None);
        p
    };
    let v1 = |t: &T| t.seq().video[0].clips.iter().map(|c| (c.media, rate().to_frame_round(c.src_in), rate().to_frame_round(c.start), rate().to_frame_round(c.dur))).collect::<Vec<_>>();
    // , ↓ , : one media item after the other
    let mut p = bare();
    p.media.insert(9, media(9, 100, true));
    let mut t = T::new(p);
    let c = t.hl.tree().nodes.iter().find(|n| n.path.contains("browser/pool/grid") && n.path.ends_with("/A007")).unwrap().rect.center();
    t.go(&format!("mouse {0} {1}\ndown {0} {1}\nup {0} {1}\nwait 0.1", c.x, c.y));
    assert_eq!(t.sh.s.sel.to_vec(), [Obj::Media(7)]);
    t.go("key ,\nwait 0.1");
    assert_eq!(t.sh.s.sel.to_vec(), [Obj::Media(7)]);
    assert!(t.sh.s.notices.last().is_some_and(|n| n.text.contains("A007")), "the toast names it: {:?}", t.sh.s.notices.last().map(|n| n.text.clone()));
    let mut seen = vec![7];
    for _ in 0..4 {
        t.go("key down\nwait 0.1");
        // (behind the media comes the timeline itself)
        let Some(Obj::Media(m)) = t.sh.s.sel.iter().last().cloned() else { break };
        if seen.contains(&m) {
            break;
        }
        seen.push(m);
        t.go("key ,\nwait 0.1");
        assert_eq!(t.sh.s.sel.to_vec(), [Obj::Media(m)]);
    }
    assert!(seen.len() > 1, "↓ goes to the next item");
    let end: i64 = seen.iter().map(|m| if *m == 7 { 480 } else if *m == 9 { 100 } else { 4800 }).sum();
    assert_eq!(rate().to_frame_round(t.sh.s.f.t), end - 1, "{:?}", v1(&t));
    let starts: Vec<i64> = v1(&t).iter().map(|c| c.2).collect();
    assert!(starts.windows(2).all(|w| w[0] < w[1]), "behind one another: {:?}", v1(&t));
    // I O , I O , : two ranges of the same source
    let mut t = T::new(bare());
    t.sh.s.sel.replace(Obj::Media(7));
    t.frames(3);
    for (a, b) in [(10, 29), (100, 149)] {
        for (f0, key) in [(a, "i"), (b, "o")] {
            t.sh.s.player().seek(f(f0), false);
            t.frames(2);
            t.go(&format!("key {key}"));
            t.frames(2);
        }
        t.go("key ,");
        t.frames(3);
        assert_eq!((t.sh.s.sel.to_vec(), t.sh.s.axis()), (vec![Obj::Media(7)], pn_views::Axis::Source));
    }
    assert_eq!(v1(&t), [(7, 10, 0, 20), (7, 100, 20, 50)]);
    assert!(t.seq().mark_in.is_none() && t.seq().mark_out.is_none(), "the marks are the source's");
    // a paste selects what it made
    let p = t.body(t.seq().video[0].clips[0].id);
    t.drag(p, vec2(0.0, 0.0), "");
    t.go("key cmd+c\nkey cmd+v");
    let v = t.sh.s.sel.to_vec();
    assert!(matches!(v[..], [Obj::Clip(i)] if i > 1000) && !t.sh.s.held, "{v:?}");
}
/// G-28: what only follows the playhead is never removed; pressed, it is.
#[test]
fn what_follows_is_not_removed() {
    let mut t = T::new(project());
    let before = t.json();
    let p = t.body(14);
    t.drag(p, vec2(0.0, 0.0), "");
    let r = t.node("edit/timeline/ruler");
    let on_ruler = |t: &mut T, fr: i64| {
        t.press(vec2(r.x + (fr as f64 * PPF) as f32 + 1.0, r.y + 6.0));
        t.release();
    };
    // the playhead stays inside the pressed clip: it is still the chosen one
    on_ruler(&mut t, 120);
    assert_eq!(t.sh.s.sel.to_vec(), [Obj::Clip(14)]);
    t.go("key backspace");
    assert!(!t.has(14));
    t.undo();
    t.drag(p, vec2(0.0, 0.0), "");
    // outside: another clip is brought by the playhead
    on_ruler(&mut t, 60);
    assert_eq!(t.sh.s.sel.to_vec(), [Obj::Clip(12)]);
    for k in ["backspace", "shift+backspace", "cmd+x"] {
        t.go(&format!("key {k}"));
        assert_eq!(t.json(), before, "{k}");
        assert!(t.hl.ui.hint().contains("c12 only follows the playhead"), "{k}: {}", t.hl.ui.hint());
    }
    // everything else works on it
    t.go("key d");
    assert!(!t.seq().clip(12).unwrap().enabled);
    t.undo();
    // a split keeps it following, a drag chooses it
    t.go("key b");
    t.frames(2);
    t.go("key backspace");
    assert_eq!(t.seq().video[0].clips.len(), 6);
    t.undo();
    on_ruler(&mut t, 61);
    let p = t.body(12);
    t.drag(p, px(2), "");
    t.go("key backspace");
    assert!(!t.has(12));
}
/// D on a marker: an outline that nothing snaps to and that is skipped.
#[test]
fn disabled_markers() {
    let mut t = T::new(project());
    t.sh.s.toggles.snap = true;
    let m = t.node("edit/timeline/ruler/marker.40").center();
    t.drag(m, vec2(0.0, 0.0), "");
    assert_eq!(t.sh.s.sel.to_vec(), [Obj::Marker(40)]);
    let n = t.steps().len();
    t.go("key d");
    assert!(t.seq().markers[0].off && t.steps().len() == n + 1, "{:?}", t.steps());
    // 16 moved so that its head would lie 2 frames from it
    t.sh.s.place_playhead(f(2000), false);
    t.frames(2);
    t.zoom(PPF, 0);
    let a = t.body(16);
    t.carry(a, px(-178), "");
    assert_ne!(t.at(16).1, 20, "no snapping");
    t.go("key esc");
    t.release();
    t.drag(m, vec2(0.0, 0.0), "");
    t.go("key d");
    assert!(!t.seq().markers[0].off);
}
/// S on a clip: the other pictures and sounds leave the result of the view, the project does not change.
#[test]
fn soloed_clips() {
    let mut t = T::new(project());
    let before = t.json();
    let p = t.body(12);
    t.drag(p, vec2(0.0, 0.0), "");
    t.go("key s");
    t.frames(2);
    assert_eq!(t.sh.s.solo, [Obj::Clip(12)]);
    let shown = t.sh.s.playback().program().expect("the view shows something else").project;
    let q = shown.active().unwrap().clone();
    let on: Vec<Id> = q.tracks().flat_map(|k| k.clips.iter()).filter(|c| c.enabled).map(|c| c.id).collect();
    assert_eq!(on, [12, 13], "with its sound");
    assert_eq!(t.json(), before);
    // silenced ones say so
    let d = t.hl.tree().find("edit/timeline/tracks/clip.14").unwrap().value.clone();
    assert!(d.contains("silenced"), "{d}");
    t.go("key s");
    t.frames(2);
    assert!(t.sh.s.solo.is_empty() && t.sh.s.playback().program().is_none());
    // a sound alone leaves the picture
    let p = t.body(30);
    t.drag(p, vec2(0.0, 0.0), "");
    t.go("key s");
    t.frames(2);
    let q = t.sh.s.playback().program().unwrap().project.active().unwrap().clone();
    assert!(q.clip(12).unwrap().enabled && q.clip(20).unwrap().enabled && !q.clip(13).unwrap().enabled && q.clip(30).unwrap().enabled);
}
/// 6.6: a gap is a thing. It is chosen by a click, has a name, a length and verbs; behind the last clip there is none.
#[test]
fn a_gap_is_chosen_closed_and_made_longer() {
    let mut t = T::new(project());
    let before = t.json();
    let (a, b) = (t.rect(14), t.rect(16));
    let mid = vec2((a.r() + b.x) * 0.5, a.y + a.h * 0.5);
    let v1 = t.seq().video[0].id;
    t.drag(mid, vec2(0.0, 0.0), "");
    assert_eq!(t.sh.s.sel.to_vec(), [Obj::Gap(v1, f(144))]);
    let (o, seq) = (t.sh.s.sel.to_vec()[0].clone(), t.seq());
    assert_eq!((t.sh.s.name(&o), t.sh.s.addr(&o), t.sh.s.extent(&o)), ("Gap".to_string(), "gap:V1@144f".to_string(), Some((f(144), f(200)))));
    assert_eq!(pn_views::host::parse(&t.sh.s, "gap:V1@150f"), Some(o.clone()), "{}", seq.name);
    // a unit of the setting, careful one frame, stepped to the next target; one step for repeats
    t.sh.s.prefs.nudge = 5;
    t.go("key ]");
    assert_eq!(t.at(16).1, 205);
    t.go("key ]");
    assert_eq!(t.at(16).1, 210);
    t.undo();
    assert_eq!(t.at(16).1, 200, "repeats are one step");
    t.drag(mid, vec2(0.0, 0.0), "");
    t.go("key shift+[");
    assert_eq!(t.at(16).1, 199);
    t.undo();
    // as long again
    t.drag(mid, vec2(0.0, 0.0), "");
    t.go("key cmd+d");
    assert_eq!(t.at(16).1, 256);
    t.undo();
    // closed, and back
    t.drag(mid, vec2(0.0, 0.0), "");
    t.go("key backspace");
    assert_eq!((t.at(16).1, t.sh.s.sel.len()), (144, 0));
    assert!(t.steps().last().is_some_and(|x| x.contains("Gap")), "{:?}", t.steps());
    t.undo();
    assert_eq!(t.json(), before);
    // what a gap cannot do is said
    t.drag(mid, vec2(0.0, 0.0), "");
    t.go("key d");
    assert_eq!(t.json(), before);
    // behind the last clip there is nothing: the selection goes
    t.zoom(2.0, 3000);
    let r = t.rect(18);
    t.drag(vec2(r.r() + 60.0, r.y + r.h * 0.5), vec2(0.0, 0.0), "");
    assert!(t.sh.s.sel.is_empty(), "{:?}", t.sh.s.sel.to_vec());
}
/// 6.6: only where there is a gap is one chosen. Behind the last clip, on an empty track and below the tracks a click clears; so does Esc, and
/// nothing of the project changes.
#[test]
fn empty_space_clears_the_selection() {
    let mut p = project();
    let s = p.active_sequence;
    for k in [TrackKind::Video, TrackKind::Audio] {
        pn_model::edit::add_track(&mut p, s, k, None, "").unwrap();
    }
    let mut t = T::new(p);
    t.frames(2);
    let before = t.json();
    let chosen = |t: &T| t.sh.s.sel.to_vec();
    let lane = |t: &T, label: &str| {
        let q = t.seq();
        let id = q.tracks().find(|k| q.track_label(k.id) == label).unwrap().id;
        assert!(q.track(id).unwrap().clips.is_empty(), "{label} is no empty track");
        t.node(&format!("edit/timeline/{label}/header"))
    };
    let body = t.body(12);
    let gap = { let (a, b) = (t.rect(14), t.rect(16)); vec2((a.r() + b.x) * 0.5, a.y + a.h * 0.5) };
    // the places, and that each of them is what it says
    let (v3, a3) = (lane(&t, "V3"), lane(&t, "A3"));
    let x = gap.x;
    let below = vec2(x, a3.b() + 14.0);
    let mut places = vec![("an empty video track", vec2(x, v3.y + v3.h * 0.5)), ("an empty audio track", vec2(x, a3.y + a3.h * 0.5)), ("below the tracks", below)];
    let end = t.rect(30);
    places.push(("behind the last clip of A2", vec2(end.r() + 40.0, end.y + end.h * 0.5)));
    for (name, at) in places {
        for first in [body, gap] {
            t.drag(first, vec2(0.0, 0.0), "");
            assert_eq!(chosen(&t).len(), 1, "{name}: something is chosen first");
            t.drag(at, vec2(0.0, 0.0), "");
            assert!(chosen(&t).is_empty() && t.sh.s.sub.is_empty(), "{name}: {:?}", chosen(&t));
        }
    }
    // Esc, for a clip and for a gap
    for first in [body, gap] {
        t.drag(first, vec2(0.0, 0.0), "");
        assert_eq!(chosen(&t).len(), 1);
        t.go("key esc");
        assert!(chosen(&t).is_empty(), "{:?}", chosen(&t));
    }
    // a gap on the same track is still one
    t.drag(gap, vec2(0.0, 0.0), "");
    assert!(matches!(chosen(&t)[..], [Obj::Gap(..)]));
    assert_eq!(t.json(), before);
}
/// A chosen gap is told from a chosen clip by its outline: dashes against a whole line, whatever the colours.
#[test]
fn a_chosen_gap_does_not_look_like_a_chosen_clip() {
    let mut t = T::new(project());
    let (gap, clip) = { let (a, b) = (t.rect(14), t.rect(16)); (rect(a.r(), a.y, b.x - a.r(), a.h), b) };
    // the lightest pixel of each column along the lower edge
    let edge = |t: &mut T, r: Rect| -> Vec<u8> {
        t.frames(2);
        let px = t.hl.pixels().unwrap();
        let (w, _) = t.hl.pixel_size();
        let (x0, x1, y) = ((r.x * 2.0) as usize + 12, (r.r() * 2.0) as usize - 12, (r.b() * 2.0) as usize);
        (x0..x1).map(|x| (y - 4..y).map(|y| px[(y * w as usize + x) * 4 + 1]).max().unwrap()).collect()
    };
    let lit = |v: &[u8]| v.iter().filter(|c| **c > 200).count() as f32 / v.len() as f32;
    let turns = |v: &[u8]| v.windows(2).filter(|p| (p[0] > 200) != (p[1] > 200)).count();
    t.drag(vec2(clip.x + clip.w * 0.3, clip.y + clip.h * 0.62), vec2(0.0, 0.0), "");
    let whole = edge(&mut t, clip);
    t.drag(vec2(gap.x + gap.w * 0.5, gap.y + gap.h * 0.5), vec2(0.0, 0.0), "");
    assert!(matches!(t.sh.s.sel.to_vec()[..], [Obj::Gap(..)]));
    let dashes = edge(&mut t, gap);
    // something small may stand on the line of a clip; dashes are spaces all along
    assert!(lit(&whole) > 0.97, "the line of a clip is whole: {} of it", lit(&whole));
    let n = dashes.len() / 20;
    assert!((0.4..0.8).contains(&lit(&dashes)) && turns(&dashes) >= n && turns(&dashes) > 4 * turns(&whole), "the line of a gap is dashed: {} of it, {} turns of {n}", lit(&dashes), turns(&dashes));
}
/// The edges of a chosen gap are dragged: what is behind moves, as one step, with the plate and the limit of a closed gap; Esc takes it back.
/// Of a gap that is not chosen, or on a locked track, they are not there: the drag is a rubber band.
#[test]
fn the_edges_of_a_chosen_gap_are_dragged() {
    let mut t = T::new(project());
    let v1 = t.seq().video[0].id;
    let gap = |t: &T| { let (a, b) = (t.rect(14), t.rect(16)); rect(a.r(), a.y, b.x - a.r(), a.h) };
    let y = |r: Rect| r.y + r.h * 0.5;
    let choose = |t: &mut T| { let r = gap(t); t.drag(vec2(r.x + r.w * 0.5, y(r)), vec2(0.0, 0.0), ""); assert_eq!(t.sh.s.sel.to_vec(), [Obj::Gap(v1, f(144))]) };
    let before = t.json();
    let ppf = PPF as f32;
    // not chosen: nothing is dragged
    let r = gap(&t);
    t.drag(vec2(r.r() - 5.0, y(r)), vec2(10.0 * ppf, 0.0), "");
    assert_eq!(t.json(), before);
    // the end: longer, what is behind moves, 10 frames
    choose(&mut t);
    let n = t.steps().len();
    t.drag(vec2(r.r() - 5.0, y(r)), vec2(10.0 * ppf, 0.0), "");
    assert_eq!((t.at(16).1, t.at(14).2, t.at(18).1), (210, 144, 3010));
    assert_eq!((t.steps().len(), t.sh.s.sel.to_vec()), (n + 1, vec![Obj::Gap(v1, f(144))]));
    assert!(t.steps().last().is_some_and(|x| x.contains("Gap")), "{:?}", t.steps());
    t.undo();
    assert_eq!(t.json(), before);
    // the beginning later: shorter by as much, it begins where it began
    choose(&mut t);
    t.drag(vec2(r.x + 5.0, y(r)), vec2(6.0 * ppf, 0.0), "");
    assert_eq!((t.at(16).1, t.at(14).2), (194, 144));
    t.undo();
    // no further than closed; on the way back it is chosen again
    choose(&mut t);
    let at = vec2(r.r() - 5.0, y(r));
    t.press(at);
    t.to(vec2(at.x - 20.0, at.y));
    t.to(vec2(at.x - 90.0 * ppf, at.y));
    t.frames(2);
    assert_eq!(t.at(16).1, 144, "closed");
    t.to(vec2(at.x - 16.0 * ppf, at.y));
    t.frames(2);
    assert_eq!((t.at(16).1, t.sh.s.sel.to_vec()), (184, vec![Obj::Gap(v1, f(144))]));
    // Esc: as it was, no step
    t.go("key esc");
    t.release();
    assert_eq!((t.json(), t.steps().len()), (before.clone(), n));
    // the middle of it is no edge: a rubber band, which chooses clips and moves none
    choose(&mut t);
    t.drag(vec2(r.x + r.w * 0.5, y(r)), vec2(20.0 * ppf, 0.0), "");
    assert_eq!(t.json(), before);
    // a locked track
    t.sh.s.app.call(&pn_commands::Ctx::none(), "track", serde_json::json!({"op": "set", "track": "V1", "values": {"locked": true}})).unwrap();
    t.frames(2);
    let locked = t.json();
    choose(&mut t);
    t.drag(at, vec2(10.0 * ppf, 0.0), "");
    assert_eq!(t.json(), locked);
}
/// A clip that reaches behind the end of its media has a mark; the others have none.
#[test]
fn what_reaches_behind_its_media_is_marked() {
    let mut p = project();
    let there = std::env::temp_dir().join(format!("pn-behind-{}.mov", std::process::id()));
    std::fs::write(&there, b"there").unwrap();
    let m = Arc::make_mut(p.media.get_mut(&7).unwrap());
    (m.offline, m.info.container, m.path) = (false, "mov".into(), there.to_string_lossy().into_owned());
    let s = p.active_sequence;
    let c = p.seq_mut(s).unwrap().clip_mut(16).unwrap();
    c.src_in = f(460);
    let mut t = T::new(p);
    t.frames(4);
    let said: Vec<String> = t.hl.dump().lines().filter(|l| l.contains("behind its media")).map(str::to_string).collect();
    assert!(said.len() == 1 && said[0].contains("c16"), "{said:?}\n{}", t.hl.dump());
    let q = t.sh.s.app.engine.active().unwrap();
    let h = t.sh.s.app.engine.clip_health(&t.sh.s.app.engine.doc.snapshot(), q.clip(16).unwrap(), true).unwrap();
    assert_eq!((h.ranges.clone(), h.by), (vec![(f(220), f(248))], f(28)));
    // brought back it has none
    t.sh.s.app.engine.doc.edit("back", "", |p| {
        let s = p.active_sequence;
        p.seq_mut(s)?.clip_mut(16).context("16")?.src_in = f(432);
        Ok(())
    }).unwrap();
    t.frames(4);
    assert!(!t.hl.dump().contains("behind its media"));
    let _ = std::fs::remove_file(there);
}
/// All transitions are chosen as clips are (trans-batch): those of the tracks that are chosen, then those of the timeline; removed together in one
/// step, and nothing else is.
#[test]
fn all_transitions_are_chosen_and_removed() {
    let mut p = project();
    let s = p.active_sequence;
    let fade = |kind: &str| Some(Transition { kind: kind.into(), dur: f(12), ..Default::default() });
    let set = |p: &mut Project, c: Id, kind: &str| pn_model::edit::set_transition(p, s, c, true, fade(kind)).unwrap();
    for (c, k) in [(12, "cross_dissolve"), (14, "dip_to_color"), (13, "audio_fade"), (15, "audio_fade"), (20, "cross_dissolve")] {
        set(&mut p, c, k);
    }
    let mut t = T::new(p);
    let tr = |c: Id| Obj::Transition(c, pn_views::Edge::Head);
    let sorted = |v: Vec<Obj>| {
        let mut v: Vec<String> = v.iter().map(|o| format!("{o:?}")).collect();
        v.sort();
        v
    };
    let clips = |t: &T| t.seq().tracks().map(|k| k.clips.iter().map(|c| (c.id, c.start, c.dur)).collect::<Vec<_>>()).collect::<Vec<_>>();
    let was = clips(&t);
    t.sh.s.click(tr(12), None);
    t.frames(2);
    t.go("key cmd+a");
    t.frames(2);
    assert_eq!(sorted(t.sh.s.sel.to_vec()), sorted(vec![tr(12), tr(14)]), "those of its track");
    t.go("key cmd+a");
    t.frames(2);
    assert_eq!(sorted(t.sh.s.sel.to_vec()), sorted(vec![tr(12), tr(14), tr(13), tr(15), tr(20)]), "those of the timeline");
    let n = t.steps().len();
    t.go("key backspace");
    t.frames(2);
    assert!(t.seq().tracks().flat_map(|k| k.clips.iter()).all(|c| c.head.is_none() && c.tail.is_none()), "{:?}", t.steps());
    assert_eq!((clips(&t) == was, t.steps().len()), (true, n + 1), "{:?}", t.steps());
    t.undo();
    assert!([12, 14, 13, 15, 20].iter().all(|c| t.seq().clip(*c).unwrap().head.is_some()));
    // nothing on a locked track
    t.sh.s.app.call(&pn_commands::Ctx::none(), "track", serde_json::json!({"op": "set", "track": "A1", "values": {"locked": true}})).unwrap();
    t.sh.s.click(tr(12), None);
    t.frames(2);
    t.go("key cmd+a\nkey cmd+a");
    t.frames(2);
    assert_eq!(sorted(t.sh.s.sel.to_vec()), sorted(vec![tr(12), tr(14), tr(20)]), "a locked track keeps its own");
}
/// The default shortcut on an edit of sound puts a crossfade there, of the length and the place that were chosen as default, and nothing on the
/// picture when the sound is not linked to it (trans-audio-crossfade).
#[test]
fn the_shortcut_puts_a_crossfade_on_a_cut_of_sound() {
    let mut t = T::new(project());
    t.sh.s.toggles.linked = false;
    let cut = Obj::Cut(13, pn_views::Edge::Head);
    t.sh.s.click(cut.clone(), None);
    t.frames(2);
    let n = t.steps().len();
    t.go("key cmd+t");
    t.frames(2);
    let head = |t: &T, c: Id| t.seq().clip(c).unwrap().head.clone();
    let x = head(&t, 13).expect("a crossfade");
    assert_eq!((x.kind.as_str(), x.dur, x.align, t.steps().len()), ("audio_fade", f(24), 0.5, n + 1), "{:?}", t.steps());
    assert!([12, 14, 15].iter().all(|c| head(&t, *c).is_none()), "there and nowhere else");
    // the equal power curve of every crossfade, whatever the person did not say
    let curve = x.params.value(schemas::transition("audio_fade").unwrap(), "curve", Time::ZERO)[0] as usize;
    assert_eq!(schemas::transition("audio_fade").unwrap().find("curve").map(|i| schemas::transition("audio_fade").unwrap().defs[i].choices[curve]), Some("equal_power"));
    t.undo();
    // what was chosen as default is what the shortcut puts there
    t.sh.s.app.call(&pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() }, "transition", serde_json::json!({"op": "default", "type": "audio_fade", "dur": "10f", "align": "end", "sound": true})).unwrap();
    t.sh.s.click(cut, None);
    t.frames(2);
    t.go("key cmd+t");
    t.frames(2);
    let x = head(&t, 13).expect("a crossfade");
    assert_eq!((x.kind.as_str(), x.dur, x.align), ("audio_fade", f(10), 1.0));
    t.undo();
    // linked, the picture has its own kind
    t.sh.s.toggles.linked = true;
    t.sh.s.click(Obj::Cut(13, pn_views::Edge::Head), None);
    t.frames(2);
    t.go("key cmd+t");
    t.frames(2);
    assert_eq!((head(&t, 13).map(|x| x.kind), head(&t, 12).map(|x| x.kind)), (Some("audio_fade".into()), Some("cross_dissolve".into())));
}
/// edit-range-tool by hand: ⇧X held and pulled over tracks chooses a stretch of time on them; copy, cut, remove, remove and close, and enable act on what
/// lies in it as one step; verbs of clips cut it out first; what is on other tracks stays; Esc and a press on something else let it go; a tap takes in to out.
#[test]
fn a_range_of_time_is_chosen_and_edited() {
    let shift_x = |t: &mut T, down: bool| {
        use pn_ui::prelude::{Event, Key, Mods};
        let (k, m) = (Key::parse("x").unwrap(), Mods::SHIFT);
        t.hl.event(if down { Event::Key { key: k, mods: m, repeat: false } } else { Event::KeyUp { key: k, mods: m } });
        t.frames(1);
    };
    // from frame 30 to frame 130, over V1 alone: 10 [0,48), 12 [48,96), 14 [96,144)
    let pick = |t: &mut T, y0: f32, y1: f32| {
        let x = |t: &T, n: i64| t.rect(10).x + px(n).x;
        let (a, b) = (vec2(x(t, 30), y0), vec2(x(t, 130), y1));
        t.to(a);
        shift_x(t, true);
        t.press(a);
        for i in 1..=6 {
            t.to(a + (b - a) * (i as f32 / 6.0));
        }
        t.release();
        shift_x(t, false);
        t.frames(2);
    };
    let range = |t: &T| pn_views::verbs::range::current(&t.sh.s).map(|(q, r)| (rate().to_frame_round(r.from), rate().to_frame_round(r.to), r.tracks.iter().map(|k| q.track_label(*k)).collect::<Vec<_>>()));
    let mut t = T::new(project());
    let before = t.json();
    let (v1, a1) = (t.body(12).y, t.body(11).y);
    t.sh.s.click(Obj::Clip(16), None);
    t.frames(2);
    // a press without a pull chooses nothing, not the clip that lies there either
    let b = t.body(12);
    t.to(b);
    shift_x(&mut t, true);
    t.press(b);
    t.release();
    shift_x(&mut t, false);
    t.frames(2);
    assert!(range(&t).is_none() && t.sh.s.sel.contains(&Obj::Clip(16)) && !t.sh.s.sel.contains(&Obj::Clip(12)), "{:?}", t.sh.s.sel.to_vec());
    pick(&mut t, v1, v1);
    assert_eq!(range(&t), Some((30, 130, vec!["V1".to_string()])), "{:?}", t.sh.s.tl.range);
    assert!(t.json() == before && t.sh.s.sel.is_empty(), "choosing changes nothing");
    let n = t.hl.tree().find("edit/timeline/range").unwrap_or_else(|| panic!("{}", t.hl.dump()));
    assert!((n.rect.w - px(100).x).abs() < 2.0 && n.value.contains("V1") && !n.value.contains("A1"), "{n:?}");
    assert!(n.rect.y < v1 && v1 < n.rect.b() && n.rect.b() < a1, "on the track that it is of: {n:?}");
    // a copy does not cut
    t.go("key cmd+c");
    assert!(t.json() == before && range(&t).is_some());
    assert_eq!(t.sh.s.app.clipboard()["clips"].as_array().unwrap().iter().map(|c| c["clip"]["dur"].as_i64().unwrap()).collect::<Vec<_>>(), [18, 48, 34].map(|n| f(n).0));
    // enable, as one step; the range stays
    let steps = t.steps().len();
    t.go("key d");
    let on = |t: &T| t.seq().video[0].clips.iter().map(|c| c.enabled).collect::<Vec<_>>();
    assert_eq!((on(&t), t.steps().len()), (vec![true, false, false, false, true, true, true], steps + 1));
    assert!(range(&t).is_some() && t.seq().audio[0].clips.iter().all(|c| c.enabled), "the sound stays: its track was not crossed");
    t.go("key d");
    assert!(on(&t).iter().all(|e| *e));
    t.undo();
    t.undo();
    assert_eq!(t.json(), before);
    // removed
    t.go("key backspace");
    let v = |t: &T| t.seq().video[0].clips.iter().map(|c| (rate().to_frame_round(c.start), rate().to_frame_round(c.end()))).collect::<Vec<_>>();
    assert_eq!((v(&t), t.steps().len()), (vec![(0, 30), (130, 144), (200, 248), (3000, 3048)], steps + 1));
    assert!(range(&t).is_none() && t.at(13) == ("A1".into(), 48, 96));
    t.undo();
    assert_eq!(t.json(), before);
    // over picture and sound: removed and closed, with what is linked
    pick(&mut t, v1, a1);
    let r = range(&t).unwrap();
    assert!(r.2.contains(&"V1".to_string()) && r.2.contains(&"A1".to_string()), "{r:?}");
    t.go("key shift+backspace");
    assert_eq!((v(&t)[..2].to_vec(), t.steps().len()), (vec![(0, 30), (30, 44)], steps + 1));
    t.undo();
    assert_eq!(t.json(), before);
    // cut
    pick(&mut t, v1, v1);
    t.go("key cmd+x");
    assert_eq!((v(&t).len(), t.steps().len(), t.sh.s.app.clipboard()["clips"].as_array().unwrap().len()), (4, steps + 1, 3));
    t.undo();
    // verbs of clips: cut out, then they act on its clips
    pick(&mut t, v1, v1);
    t.go("command clip.flipH");
    let flipped: Vec<(i64, i64)> = t.seq().video[0].clips.iter().filter(|c| c.video.find("flip_h").is_some()).map(|c| (rate().to_frame_round(c.start), rate().to_frame_round(c.end()))).collect();
    assert_eq!(flipped, [(30, 48), (48, 96), (96, 130)]);
    assert!(range(&t).is_none() && t.sh.s.sel.len() == 3);
    t.undo();
    t.undo();
    assert_eq!(t.json(), before);
    // cut out by its command
    pick(&mut t, v1, v1);
    t.go("command range.split");
    assert_eq!((v(&t).len(), t.sh.s.sel.len(), t.steps().len()), (7, 3, steps + 1));
    t.undo();
    // Esc lets it go; so does a press on a clip, and it is the clip's verb then
    pick(&mut t, v1, v1);
    t.go("key esc");
    assert!(range(&t).is_none() && t.json() == before);
    pick(&mut t, v1, v1);
    let b = t.body(16);
    t.press(b);
    t.release();
    assert!(range(&t).is_none() && t.sh.s.sel.contains(&Obj::Clip(16)));
    t.go("key backspace");
    assert!(!t.has(16) && t.has(12));
    t.undo();
    // a press beside everything
    t.sh.s.sel.clear();
    pick(&mut t, v1, v1);
    // (below the tracks: no gap is chosen there)
    let hole = vec2(t.rect(16).x - px(20).x, t.rect(30).b() + 14.0);
    t.press(hole);
    t.release();
    assert!(t.sh.s.tl.range.is_none());
    // a part that is chosen comes before a range
    t.sh.s.sel.clear();
    pick(&mut t, v1, v1);
    t.sh.s.click(Obj::Clip(10), None);
    t.frames(2);
    assert!(range(&t).is_none() && t.sh.s.tl.range.is_none());
    // the range that is in to out (160 to 190) on the target tracks, by a tap
    t.go("command selection.clear");
    t.sh.s.sel.clear();
    t.sh.s.app.call(&Ctx::none(), "track", json!({"op": "set", "track": "A2", "values": {"target": true}})).map(|_| ()).unwrap();
    t.frames(2);
    shift_x(&mut t, true);
    shift_x(&mut t, false);
    t.frames(2);
    assert!(range(&t).is_some_and(|r| (r.0, r.1) == (160, 190)), "{:?}", t.sh.s.tl.range);
    // snapped: to the edges of clips
    let mut t = T::new(project());
    t.sh.s.toggles.snap = true;
    let x = t.rect(10).x;
    t.to(vec2(x + px(47).x, v1));
    shift_x(&mut t, true);
    t.press(vec2(x + px(47).x, v1));
    t.to(vec2(x + px(70).x, v1));
    t.to(vec2(x + px(97).x, v1));
    t.release();
    shift_x(&mut t, false);
    assert_eq!(range(&t).map(|r| (r.0, r.1)), Some((48, 96)));
    // a locked track is not taken
    t.sh.s.app.call(&Ctx::none(), "track", json!({"op": "set", "track": "V1", "values": {"locked": true}})).map(|_| ()).unwrap();
    t.frames(2);
    pick(&mut t, v1, v1);
    assert!(range(&t).is_none());
}
// ------------------------------------------------------------------------------------------------ what the hand does is what the command does
/// What the project is after a command on another copy of the same one: another opening, which names itself (`origins`), so it is compared with `T::is`.
fn by_command(p: Project, tool: &str, args: serde_json::Value) -> String {
    let _home = pn_base::Home::new();
    let app = App::new(Engine::with(Document::new(p)));
    app.call(&Ctx::none(), tool, args.clone()).unwrap_or_else(|e| panic!("{tool} {args}: {e:#}"));
    unsaved::what_it_is(serde_json::to_string(&*app.engine.doc.snapshot()).unwrap().as_bytes()).unwrap()
}
/// No marks, so that places are those of the hand.
fn unmarked() -> Project {
    let mut p = project();
    let sid = p.active_sequence;
    let s = p.seq_mut(sid).unwrap();
    (s.mark_in, s.mark_out) = (None, None);
    p.media.insert(9, media(9, 100, true));
    p
}
/// edit-insert: the key puts the source at the playhead, also in the middle of a clip: that one is cut there on the target tracks, with its sound, and what begins
/// later goes on by the length of the source; a track that is no target is not cut and stays. It is what the command does.
#[test]
fn the_key_inserts_in_the_middle_of_a_clip() {
    let base = || {
        let mut p = unmarked();
        Arc::make_mut(&mut p.seq_mut(p.active_sequence).unwrap().audio[1]).target = false;
        p
    };
    let mut t = T::new(base());
    t.sh.s.place_playhead(f(110), false);
    t.frames(2);
    t.sh.s.sel.replace(Obj::Media(9));
    t.frames(3);
    for (at, key) in [(10, "i"), (39, "o")] {
        t.sh.s.player().seek(f(at), false);
        t.frames(2);
        t.go(&format!("key {key}"));
        t.frames(2);
    }
    let (before, n) = (t.json(), t.steps().len());
    t.go("key ,");
    t.frames(3);
    assert_eq!(t.steps().len(), n + 1, "{:?}", t.steps());
    let spans = |t: &T, v: bool, k: usize| {
        let s = t.seq();
        let l = if v { &s.video[k] } else { &s.audio[k] };
        l.clips.iter().map(|c| (c.media, rate().to_frame_round(c.src_in), rate().to_frame_round(c.start), rate().to_frame_round(c.end()))).collect::<Vec<_>>()
    };
    let main = [(7, 100, 0, 48), (7, 148, 48, 96), (7, 196, 96, 110), (9, 10, 110, 140), (7, 210, 140, 174)];
    assert_eq!(spans(&t, true, 0), [&main[..], &[(7, 100, 230, 278), (7, 100, 3030, 3078)]].concat(), "the target track, and what begins later");
    assert_eq!(spans(&t, false, 0), main, "its sound");
    assert_eq!(spans(&t, true, 1), [(7, 200, 60, 84)], "it ends before the place");
    assert_eq!(spans(&t, false, 1), [(8, 100, 0, 240)], "no target, so not cut: it stays");
    // the part before and the part behind are the linked pairs they were
    let s = t.seq();
    for (v, a) in s.video[0].clips.iter().zip(&s.audio[0].clips) {
        assert!(v.link != 0 && v.link == a.link && (v.start, v.dur) == (a.start, a.dur), "{} {}", v.id, a.id);
    }
    assert_ne!(s.video[0].clips[2].link, s.video[0].clips[4].link);
    let mut p = base();
    let m = Arc::make_mut(p.media.get_mut(&9).unwrap());
    (m.mark_in, m.mark_out) = (Some(f(10)), Some(f(40)));
    assert_eq!(t.is(), by_command(p, "place", json!({"source": {"media": "media:9", "in": "10f", "out": "40f"}, "mode": "insert", "at": "110f"})), "the command does the same");
    t.undo();
    assert_eq!(t.json(), before);
}
/// edit-link: where picture and sound are apart each of them says by how many frames, on its clip; in sync nothing is said.
#[test]
fn clips_out_of_sync_say_by_how_much() {
    let mut t = T::new(project());
    let said = |t: &mut T, id: Id| -> Vec<String> {
        let r = t.rect(id);
        let T { sh, hl, .. } = t;
        let v = hl.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui));
        v.into_iter().filter(|d| d.visible.w > 1.0 && r.contains(d.rect.center()) && d.text.starts_with(['+', '−'])).map(|d| d.text).collect()
    };
    assert_eq!((said(&mut t, 14), said(&mut t, 15)), (vec![], vec![]), "in sync");
    for (by, picture, sound) in [(3, "+3", "−3"), (-5, "−5", "+5"), (12, "+12", "−12")] {
        t.sh.s.toggles.linked = false;
        // over the gap behind it, or over the clip before
        let a = t.body(14);
        t.drag(a, px(by), "");
        assert_eq!((t.at(14).1, t.at(15).1), (96 + by, 96));
        t.sh.s.sel.clear();
        t.go("mouse 900 1000");
        t.frames(2);
        assert_eq!((said(&mut t, 14), said(&mut t, 15)), (vec![picture.to_string()], vec![sound.to_string()]), "by {by}");
        assert_eq!((said(&mut t, 10), said(&mut t, 11)), (vec![], vec![]), "the others are in sync");
        // not linked any more: nobody says what would be out of sync
        t.sh.s.app.call(&Ctx::none(), "edit", json!({"op": "unlink", "clips": ["clip:14"]})).unwrap();
        t.frames(2);
        assert_eq!((said(&mut t, 14), said(&mut t, 15)), (vec![], vec![]), "unlinked");
        t.undo();
        t.undo();
    }
}
/// edit-trim: while an edge is dragged the viewer shows the frames at the edit as they are at that moment: the last one before it and the first one behind it,
/// with their times; nothing of it is left after the release or Esc.
#[test]
fn frames_are_shown_while_an_edge_is_dragged() {
    let mut t = T::new(project());
    // (clip, frame of its media, caption) of every picture
    let shown = |t: &T| t.sh.s.trim.as_ref().map(|v| (v.pictures.iter().map(|p| (p.clip, rate().to_frame_round(p.src), p.caption.clone())).collect::<Vec<_>>(), v.delta));
    let said = |t: &T| t.hl.tree().nodes.iter().filter(|n| n.path.contains("viewer/trim")).count() > 0;
    let r = t.rect(12);
    let edge = |tail: bool, strip: bool| vec2(if tail { r.r() - 6.0 } else { r.x + 6.0 }, if strip { r.y + 6.0 } else { r.y + r.h * 0.6 });
    assert_eq!((shown(&t), said(&t)), (None, false));
    // the tail, opening: what is before it, frame for frame (12 shows its media from 148)
    t.press(edge(true, false));
    for by in [-1, -2, -7, -20, -3] {
        t.to(edge(true, false) + px(by));
        t.frames(1);
        let (v, d) = shown(&t).expect("the pictures of the edit");
        assert_eq!((v[0].0, v[0].1, d), (12, 148 + 48 + by - 1, by), "{by}: {v:?}");
        assert_eq!(v.len(), 1, "nothing touches it any more: {v:?}");
        assert!(v[0].2.ends_with(&format!(":{:02}", (96 + by - 1) % 24)), "{v:?}");
        assert!(said(&t), "{}", t.hl.dump());
    }
    t.release();
    assert_eq!((t.at(12).2, shown(&t)), (93, None));
    t.undo();
    // rippled: the first picture of the next clip stands at the edit and is the same one at every moment
    t.press(edge(true, true));
    for by in [-1, -9, -4] {
        t.to(edge(true, true) + px(by));
        t.frames(1);
        let (v, d) = shown(&t).expect("both pictures");
        assert_eq!((v.iter().map(|p| (p.0, p.1)).collect::<Vec<_>>(), d), (vec![(12, 148 + 47 + by), (14, 196)], by));
        assert_eq!(v[1].2, rate().timecode(96 + by, false), "where it stands");
    }
    t.go("key esc");
    t.frames(1);
    assert_eq!(shown(&t), None, "Esc");
    t.release();
    // the head: its first picture is the one that changes
    t.press(edge(false, false));
    for by in [2, 11] {
        t.to(edge(false, false) + px(by));
        t.frames(1);
        let (v, _) = shown(&t).unwrap();
        assert_eq!(v.iter().map(|p| (p.0, p.1)).collect::<Vec<_>>(), [(12, 148 + by)], "{by}");
    }
    t.release();
    t.undo();
    assert_eq!(t.seq().clip(12).unwrap().src_in, f(148));
}
/// edit-move: ⇧ keeps a drag on one axis: the one it begins on, whatever the hand does afterwards; along time by a tenth, across tracks at the same time.
#[test]
fn one_axis_of_a_move() {
    let mut t = T::new(project());
    let lane = t.rect(10).y - t.rect(20).y;
    let before = t.json();
    let path = |t: &mut T, steps: &[Vec2]| {
        let a = t.body(16);
        t.press(a);
        t.go("mods shift");
        let mut at = a;
        for s in steps {
            for _ in 0..4 {
                at = at + *s * 0.25;
                t.to(at);
            }
        }
        t.release();
        t.go("mods");
    };
    // along time first, then up over the next track and beyond it
    path(&mut t, &[px(100), vec2(0.0, -lane), vec2(0.0, -lane)]);
    assert_eq!(t.at(16), ("V1".into(), 210, 258), "a tenth of it, on its track");
    t.undo();
    // up first, then along time
    path(&mut t, &[vec2(0.0, -lane), px(100)]);
    assert_eq!(t.at(16), ("V2".into(), 200, 248), "another track, at its time");
    t.undo();
    assert_eq!(t.json(), before);
    // without it both
    let a = t.body(16);
    t.drag(a, px(20) + vec2(0.0, -lane), "");
    assert_eq!(t.at(16), ("V2".into(), 220, 268));
}
/// edit-move: several clips keep their distances in time and across tracks, also where the first of them comes to the beginning and the lowest to the first track;
/// by hand it is what the command does.
#[test]
fn several_clips_keep_their_layout() {
    let hold = |t: &mut T, ids: [Id; 2]| {
        for (i, id) in ids.into_iter().enumerate() {
            let b = t.body(id);
            t.go(&format!("mods {}\nmouse {1} {2}\ndown {1} {2}\nup {1} {2}\nmods", if i == 0 { "" } else { "cmd" }, b.x, b.y));
        }
        assert_eq!(t.sh.s.sel.len(), 2);
    };
    let lane = |t: &T| t.rect(10).y - t.rect(20).y;
    // (frames, tracks) of the drag, where 20 (V2, 60) and 16 (V1, 200) are then, and the command
    for (by, up, a, b) in [
        (30, 0, ("V2", 90), ("V1", 230)),
        (-20, 1, ("V3", 40), ("V2", 180)),
        // not before the beginning: both stop where the first one does
        (-100, 0, ("V2", 0), ("V1", 140)),
        (-100, 1, ("V3", 0), ("V2", 140)),
        // the lowest is on the first track already: none goes down
        (10, -1, ("V2", 70), ("V1", 210)),
    ] {
        let mut t = T::new(unmarked());
        hold(&mut t, [20, 16]);
        let l = lane(&t);
        // the upper one is held where they go down
        let from = t.body(if up < 0 { 20 } else { 16 });
        t.drag(from, px(by) + vec2(0.0, -l * up as f32), "");
        let (now, want) = ((t.at(20), t.at(16)), ((a.0.to_string(), a.1, a.1 + 24), (b.0.to_string(), b.1, b.1 + 48)));
        assert_eq!(now, want, "{by} frames, {up} tracks");
        let (dt, dtrack) = (b.1 - 200, if up < 0 { 0 } else { up });
        let there = by_command(unmarked(), "edit", json!({"op": "move", "clips": ["clip:20", "clip:16"], "dt": format!("{by}f"), "dtrack": dtrack}));
        assert_eq!(t.is(), there, "{by} frames, {up} tracks ({dt}): as the command");
    }
}
/// edit-split: B cuts the clip under the playhead on the target tracks, with its sound; ⇧B what lies under it on all tracks. Both are what the command does.
#[test]
fn cutting_by_key() {
    let base = || {
        let mut p = unmarked();
        let s = p.seq_mut(p.active_sequence).unwrap();
        Arc::make_mut(&mut s.video[0]).target = false;
        Arc::make_mut(&mut s.audio[0]).target = false;
        p
    };
    let cut = |t: &T| -> Vec<(String, i64)> { t.seq().tracks().flat_map(|k| k.clips.iter().filter(|c| c.start == f(70)).map(|c| (t.seq().track_label(k.id), rate().to_frame_round(c.end()))).collect::<Vec<_>>()).collect() };
    for (key, linked, want, args) in [
        ("b", true, vec![("V2", 84), ("A2", 240)], json!({"op": "split", "at": "70f", "tracks": ["V2", "A2"]})),
        ("shift+b", true, vec![("V1", 96), ("V2", 84), ("A1", 96), ("A2", 240)], json!({"op": "split", "at": "70f"})),
    ] {
        let mut t = T::new(base());
        t.sh.s.toggles.linked = linked;
        t.sh.s.sel.clear();
        t.sh.s.place_playhead(f(70), false);
        t.frames(3);
        if t.sh.s.clip_follows() {
            t.sh.s.sel.clear();
        }
        let n = t.steps().len();
        t.go(&format!("key {key}"));
        t.frames(2);
        assert_eq!(cut(&t), want.iter().map(|w| (w.0.to_string(), w.1)).collect::<Vec<_>>(), "{key}");
        assert_eq!(t.steps().len(), n + 1);
        assert_eq!(t.is(), by_command(base(), "edit", args), "{key}: as the command");
    }
}
/// edit-snap: an edge that is dragged lands on the marks of the timeline, and on nothing of them where they are not set or snapping is off.
#[test]
fn edges_land_on_the_marks() {
    // the start of 16 (200), 3 pt beside a mark; the other edge is far from everything
    for (mark, at, name) in [(0, 160, "In"), (1, 172, "Out")] {
        for (on, set) in [(true, true), (false, true), (true, false)] {
            let mut p = project();
            let sid = p.active_sequence;
            let s = p.seq_mut(sid).unwrap();
            (s.mark_in, s.mark_out) = match (set, mark) {
                (false, _) => (None, None),
                (true, 0) => (Some(f(160)), None),
                (true, _) => (None, Some(f(172))),
            };
            let mut t = T::new(p);
            t.sh.s.toggles.snap = on;
            let b = t.body(16);
            t.carry(b, px(at - 200) + vec2(3.0, 0.0), "");
            let said = plate(&t);
            let line = t.hl.texts_drawn(&mut { let sh = &mut t.sh; move |ui: &mut Ui| sh.ui(ui) }).into_iter().any(|d| d.text == name);
            t.release();
            let lands = on && set;
            assert_eq!(t.at(16).1 == at, lands, "{name}, snapping {on}, set {set}: {:?} {said}", t.at(16));
            assert_eq!(line, lands, "{name} is named at the line");
        }
    }
}
/// edit-snap: within 8 points it lands, and lets go when it is pulled 12 away; points of the screen, so frames by the zoom.
#[test]
fn how_far_an_edge_is_drawn() {
    for ppf in [1.0, 2.0, 4.0] {
        let mut p = unmarked();
        let sid = p.active_sequence;
        p.seq_mut(sid).unwrap().markers[0].t = f(290);
        let mut t = T::new(p);
        t.sh.s.toggles.snap = true;
        t.zoom(ppf, 0);
        // from 200 to the marker, far from everything else for both ends, and some points beside it
        let pt = |x: f32| vec2((90.0 * ppf) as f32 + x, 0.0);
        let frames = |x: f32| 290 + (x as f64 / ppf).round() as i64;
        let b = t.body(16);
        for (x, lands) in [(7.0, true), (9.0, false), (-7.0, true), (-9.0, false)] {
            // from far away, in one step: it is not held by anything
            t.press(b);
            t.to(b + pt(x) + vec2(60.0, 0.0));
            t.to(b + pt(x));
            let at = t.at(16).1;
            assert!(if lands { at == 290 } else { at != 290 && (at - frames(x)).abs() <= 1 }, "{x} pt beside it at {ppf}: {at}");
            t.go("key esc");
            t.release();
        }
        // held by it
        for (x, stays) in [(11.0, true), (13.0, false), (-11.0, true), (-13.0, false)] {
            t.press(b);
            t.to(b + pt(x) + vec2(60.0, 0.0));
            t.to(b + pt(2.0));
            assert_eq!(t.at(16).1, 290);
            t.to(b + pt(x));
            let at = t.at(16).1;
            assert!(if stays { at == 290 } else { at != 290 && (at - frames(x)).abs() <= 1 }, "pulled {x} pt away at {ppf}: {at}");
            t.go("key esc");
            t.release();
        }
    }
}
/// What lies where on every track: (media, first frame of it, start, end).
fn layout(t: &T) -> Vec<(String, Vec<(Id, i64, i64, i64)>)> {
    let s = t.seq();
    let r = |x: Time| rate().to_frame_round(x);
    s.tracks().map(|k| (s.track_label(k.id), k.clips.iter().map(|c| (c.media, r(c.src_in), r(c.start), r(c.end()))).collect())).collect()
}
/// edit-drag-drop: a card of the pool, dragged by the hand onto a lane, a gap, a clip, above and below all tracks: what comes of it is what `place` with the same
/// arguments makes; while it is dragged the place is shown, and said in words, and nothing is in the project yet.
#[test]
fn cards_of_the_pool_are_dropped_on_the_timeline() {
    let card = |t: &T, name: &str| t.hl.tree().nodes.iter().find(|n| n.path.contains("browser/pool/grid") && n.path.ends_with(&format!("/{name}"))).unwrap_or_else(|| panic!("{name} is in the pool")).rect.center();
    struct Case {
        name: &'static str,
        /// Where: a clip of the lane (its upper or lower part), or above or below everything.
        lane: Id,
        part: f32,
        at: i64,
        words: &'static [&'static str],
        tool: &'static str,
        args: serde_json::Value,
        step: &'static str,
    }
    let place = |v: serde_json::Value| v;
    let cases = [
        Case { name: "A009", lane: 16, part: 0.7, at: 260, words: &["Overwrite", "00:00:10:20", "00:00:04:04"], tool: "place", args: place(json!({"sources": [{"media": "media:9"}], "mode": "overwrite", "at": "260f", "track": "V1", "audio_track": "A1"})), step: "a gap of V1" },
        Case { name: "A009", lane: 20, part: 0.7, at: 300, words: &["Overwrite", "00:00:12:12"], tool: "place", args: place(json!({"sources": [{"media": "media:9"}], "mode": "overwrite", "at": "300f", "track": "V2", "audio_track": "A1"})), step: "V2" },
        Case { name: "A008", lane: 30, part: 0.7, at: 300, words: &["Overwrite"], tool: "place", args: place(json!({"sources": [{"media": "media:8"}], "mode": "overwrite", "at": "300f", "audio_track": "A2"})), step: "sound on A2" },
        // over clips: what lies there is covered, nothing moves
        Case { name: "A009", lane: 16, part: 0.7, at: 120, words: &["Overwrite", "00:00:05:00"], tool: "place", args: place(json!({"sources": [{"media": "media:9"}], "mode": "overwrite", "at": "120f", "track": "V1", "audio_track": "A1"})), step: "over 14 and 16" },
        // in the upper part of the lane it opens the time
        Case { name: "A009", lane: 16, part: 0.15, at: 120, words: &["Insert", "00:00:05:00"], tool: "place", args: place(json!({"sources": [{"media": "media:9"}], "mode": "insert", "at": "120f", "track": "V1", "audio_track": "A1"})), step: "into 14" },
        // above all tracks: one more
        Case { name: "A009", lane: 0, part: -1.0, at: 60, words: &["V3"], tool: "place", args: place(json!({"sources": [{"media": "media:9"}], "mode": "on_top", "at": "60f", "track": "V2", "audio_track": "A1"})), step: "a picture above all" },
        Case { name: "A008", lane: 0, part: 1.0, at: 60, words: &["A3"], tool: "batch", args: json!({"ops": [{"tool": "track", "args": {"op": "add", "kind": "audio"}}, {"tool": "place", "args": {"sources": [{"media": "media:8"}], "mode": "overwrite", "at": "60f", "audio_track": "A3"}}]}), step: "sound below all" },
    ];
    for c in cases {
        let mut t = T::new(unmarked());
        let from = card(&t, c.name);
        let x = t.rect(10).x + (c.at as f64 * PPF) as f32 + 1.0;
        let y = match c.part {
            p if p < 0.0 => t.rect(20).y - 6.0,
            p if p >= 1.0 => t.rect(30).b() + 20.0,
            p => t.rect(c.lane).y + t.rect(c.lane).h * p,
        };
        let (before, was) = (t.json(), layout(&t));
        for esc in [true, false] {
            t.press(from);
            for i in 1..=6 {
                t.to(from + (vec2(x, y) - from) * (i as f32 / 6.0));
            }
            t.to(vec2(x + 0.5, y));
            t.frames(2);
            // the preview: the place in words at the pointer, the clip that would be there drawn where it would be
            let said = plate(&t);
            assert!(c.words.iter().all(|w| said.contains(w)), "{}: {said}", c.step);
            assert_eq!(t.json(), before, "{}: nothing is done before it is let go", c.step);
            let there = t.hl.pixels().unwrap();
            if esc {
                t.go("key esc");
                t.frames(2);
                assert!(plate(&t).is_empty(), "{}", c.step);
                let w = t.hl.pixel_size().0 as usize;
                let gone = t.hl.pixels().unwrap();
                let body = rect(x + 4.0, y.max(t.rect(10).y - 400.0) - 2.0, 60.0, 4.0);
                let differs = (body.y as usize * 2..body.b() as usize * 2).flat_map(|y| (body.x as usize * 2..body.r() as usize * 2).map(move |x| (y * w + x) * 4)).filter(|i| there[*i..][..3] != gone[*i..][..3]).count();
                assert!(differs > 200, "{}: the clip is drawn where it would lie: {differs}", c.step);
                t.release();
                assert_eq!(t.json(), before, "{}: Esc", c.step);
                continue;
            }
            t.release();
            t.frames(3);
            assert_eq!(t.steps().len(), 2, "{}: one step {:?}", c.step, t.steps());
            assert_eq!(t.is(), by_command(unmarked(), c.tool, c.args.clone()), "{}: as the command", c.step);
        }
        let now = layout(&t);
        let of = |l: &[(String, Vec<(Id, i64, i64, i64)>)], k: &str| l.iter().find(|x| x.0 == k).map(|x| x.1.clone()).unwrap_or_default();
        match c.step {
            "over 14 and 16" => {
                assert_eq!(of(&now, "V1"), [(7, 100, 0, 48), (7, 148, 48, 96), (7, 196, 96, 120), (9, 0, 120, 220), (7, 120, 220, 248), (7, 100, 3000, 3048)], "covered, nothing moves");
                assert_eq!(of(&now, "A1"), [(7, 100, 0, 48), (7, 148, 48, 96), (7, 196, 96, 120), (9, 0, 120, 220)]);
                assert_eq!((of(&now, "V2"), of(&now, "A2")), (of(&was, "V2"), of(&was, "A2")), "the other tracks");
            }
            "into 14" => assert_eq!(of(&now, "V1")[2..], [(7, 196, 96, 120), (9, 0, 120, 220), (7, 220, 220, 244), (7, 100, 300, 348), (7, 100, 3100, 3148)], "cut, and moved by its length"),
            "a picture above all" => assert_eq!((of(&now, "V3"), of(&now, "V1"), of(&now, "V2")), (vec![(9, 0, 60, 160)], of(&was, "V1"), of(&was, "V2")), "on a track of its own"),
            "sound below all" => assert_eq!((of(&now, "A3"), of(&now, "A2")), (vec![(8, 0, 60, 4860)], of(&was, "A2"))),
            "V2" => assert_eq!(of(&now, "V2"), [(7, 200, 60, 84), (9, 0, 300, 400)]),
            "sound on A2" => assert_eq!(of(&now, "A2"), [(8, 100, 0, 240), (8, 0, 300, 5100)]),
            _ => assert_eq!(of(&now, "V1")[4], (9, 0, 260, 360)),
        }
    }
}
/// edit-drag-drop: files of the Finder over the timeline: where they would lie is shown, and where they are let go they lie, in the pool and on the timeline, in one
/// step; above all tracks they get one.
#[test]
fn files_are_dropped_on_the_timeline() {
    use pn_ui::prelude::{DragPhase, Event};
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("drop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("plate.png");
    std::fs::write(&file, pn_ui::render::png::encode_rgba(64, 36, &[200u8; 64 * 36 * 4])).unwrap();
    for (place, at) in [("V1", 260), ("V2", 100), ("above", 60), ("insert", 96)] {
        let mut t = T::new(unmarked());
        let x = t.rect(10).x + (at as f64 * PPF) as f32 + 1.0;
        let y = match place {
            "above" => t.rect(20).y - 6.0,
            "V2" => t.rect(20).y + t.rect(20).h * 0.7,
            "insert" => t.rect(16).y + t.rect(16).h * 0.15,
            _ => t.rect(16).y + t.rect(16).h * 0.7,
        };
        let before = t.json();
        let paths = vec![file.to_string_lossy().to_string().into()];
        for k in 0..4 {
            t.hl.event(Event::Files { phase: DragPhase::Over, pos: vec2(x - 8.0 + 2.0 * k as f32, y), paths: paths.clone() });
            t.frames(1);
        }
        t.hl.event(Event::Files { phase: DragPhase::Over, pos: vec2(x, y), paths: paths.clone() });
        t.frames(1);
        let said = plate(&t);
        let verb = match place { "above" => "V3", "insert" => "Insert", _ => "Overwrite" };
        assert!(said.contains(verb), "{place}: {said}\n{}", t.hl.dump());
        assert_eq!(t.json(), before, "{place}: nothing before it is let go");
        t.hl.event(Event::Files { phase: DragPhase::Drop, pos: vec2(x, y), paths });
        let t0 = std::time::Instant::now();
        while t.sh.s.app.engine.doc.snapshot().media.len() == 3 || t.json() == before {
            t.frames(1);
            std::thread::sleep(std::time::Duration::from_millis(3));
            assert!(t0.elapsed().as_secs() < 60, "{place}: it never came: {:?}", t.steps());
        }
        let t0 = std::time::Instant::now();
        while t.sh.s.ids(pn_views::Kind::Clip).is_empty() && t0.elapsed().as_secs() < 20 {
            t.frames(1);
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        let p = t.sh.s.app.engine.doc.snapshot();
        let m = p.media.values().find(|m| m.path.ends_with("plate.png")).expect("it is in the pool").id;
        let track = match place { "above" => "V3", "insert" => "V1", k => k };
        let now = layout(&t);
        let l = &now.iter().find(|x| x.0 == track).unwrap_or_else(|| panic!("{place}: {now:?}")).1;
        assert!(l.contains(&(m, 0, at, at + 120)), "{place}: {l:?}");
        match place {
            // what was there is covered, or moved by its five seconds
            "insert" => assert_eq!((t.at(14).1, t.at(16).1), (96 + 120, 200 + 120)),
            _ => assert_eq!((t.at(14).1, t.at(18).1), (96, 3000), "{place}"),
        }
        let o = t.sh.s.sel.to_vec();
        assert!(matches!(o[..], [Obj::Clip(c)] if t.seq().clip(c).unwrap().media == m), "{place}: it is selected: {o:?}");
    }
}
/// edit-select: a band over several lanes takes what it touches on them, of any height and in any direction; with ⇧ it adds to what is selected, with ⌘ it turns it
/// over; what is selected are exactly these clips.
#[test]
fn a_band_takes_what_it_touches() {
    let mut t = T::new(unmarked());
    let sel = |t: &T| { let mut v = t.sh.s.ids(pn_views::Kind::Clip); v.sort(); v };
    // a point of the gap behind 14: time in frames, lane of a clip, part of its height
    let at = |t: &T, frame: i64, lane: Id, part: f32| {
        let (x0, r) = (t.rect(10).x, t.rect(lane));
        vec2(x0 + (frame as f64 * PPF) as f32, r.y + r.h * part)
    };
    let band = |t: &mut T, a: Vec2, b: Vec2, mods: &str| t.drag(a, b - a, mods);
    // (from, to): what it touches. 10 [0,48) 12 [48,96) 14 [96,144) 16 [200,248) on V1 with 11 13 15 on A1; 20 [60,84) on V2; 30 [0,240) on A2
    let cases: [((i64, Id, f32), (i64, Id, f32), &[Id]); 8] = [
        ((170, 16, 0.5), (100, 16, 0.6), &[14]),
        ((170, 16, 0.5), (210, 16, 0.6), &[16]),
        ((170, 16, 0.5), (90, 16, 0.6), &[12, 14]),
        // up over V2
        ((170, 16, 0.5), (70, 20, 0.5), &[12, 14, 20]),
        ((110, 20, 0.4), (70, 20, 0.6), &[20]),
        // from V2 down over V1 and A1
        ((110, 20, 0.4), (130, 15, 0.5), &[14, 15]),
        ((170, 16, 0.5), (130, 15, 0.5), &[14, 15]),
        // down over all of it
        ((250, 20, 0.4), (20, 30, 0.5), &[10, 11, 12, 13, 14, 15, 16, 20, 30]),
    ];
    for (a, b, want) in cases {
        t.sh.s.sel.clear();
        let (a, b) = (at(&t, a.0, a.1, a.2), at(&t, b.0, b.1, b.2));
        band(&mut t, a, b, "");
        assert_eq!(sel(&t), want, "{a:?} {b:?}");
        assert!(t.sh.s.held);
    }
    // ⇧ adds, ⌘ turns over
    t.sh.s.sel.clear();
    let (g, over14, over16) = (at(&t, 170, 16, 0.5), at(&t, 130, 16, 0.6), at(&t, 210, 16, 0.6));
    band(&mut t, g, over14, "");
    assert_eq!(sel(&t), [14]);
    band(&mut t, g, over16, "shift");
    assert_eq!(sel(&t), [14, 16], "added");
    band(&mut t, g, over16, "shift");
    assert_eq!(sel(&t), [14, 16], "again: they are in it");
    band(&mut t, g, over14, "cmd");
    assert_eq!(sel(&t), [16], "turned over");
    band(&mut t, g, over14, "cmd");
    assert_eq!(sel(&t), [14, 16]);
    // it only selects
    assert_eq!(t.steps().len(), 1, "{:?}", t.steps());
}
/// edit-select: forward and back from what is chosen, on its track or on all; from the playhead on the target tracks when nothing is. By key and as a command.
#[test]
fn selecting_forward_and_back() {
    let base = || {
        let mut p = unmarked();
        let s = p.seq_mut(p.active_sequence).unwrap();
        for k in s.video[1..].iter_mut().chain(&mut s.audio) {
            Arc::make_mut(k).target = false;
        }
        p
    };
    let sel = |t: &T| { let mut v = t.sh.s.ids(pn_views::Kind::Clip); v.sort(); v };
    let all: Vec<Id> = vec![10, 11, 12, 13, 14, 15, 16, 18, 20, 30];
    for (id, key) in [("selection.forward", "shift+cmd+down"), ("selection.back", "shift+cmd+up"), ("selection.forwardAll", "alt+cmd+down"), ("selection.backAll", "alt+cmd+up")] {
        for by_key in [true, false] {
            // (chosen, playhead, what is selected then)
            let cases: Vec<(&[Id], i64, Vec<Id>)> = match id {
                "selection.forward" => vec![(&[12], 0, vec![12, 14, 16, 18]), (&[20], 0, vec![20]), (&[12, 15], 0, vec![12, 13, 14, 15, 16, 18]), (&[], 100, vec![14, 16, 18]), (&[], 96, vec![14, 16, 18]), (&[], 95, vec![12, 14, 16, 18]), (&[18], 0, vec![18])],
                "selection.back" => vec![(&[14], 0, vec![10, 12, 14]), (&[11], 0, vec![11]), (&[13, 20], 0, vec![11, 13, 20]), (&[], 100, vec![10, 12, 14]), (&[], 95, vec![10, 12]), (&[], 47, vec![10])],
                "selection.forwardAll" => vec![(&[14], 0, vec![14, 15, 16, 18, 30]), (&[], 250, vec![18]), (&[], 0, all.clone())],
                _ => vec![(&[12], 0, vec![10, 11, 12, 13, 20, 30]), (&[], 47, vec![10, 11, 30]), (&[18], 0, all.clone())],
            };
            for (chosen, head, want) in cases {
                let mut t = T::new(base());
                t.sh.s.place_playhead(f(head), false);
                t.frames(2);
                t.sh.s.sel.clear();
                if !chosen.is_empty() {
                    t.sh.s.sel.set(chosen.iter().map(|c| Obj::Clip(*c)));
                    t.sh.s.held = true;
                }
                t.go(&if by_key { format!("key {key}") } else { format!("command {id}") });
                assert_eq!(sel(&t), want, "{id} from {chosen:?}, playhead {head}");
                assert!(t.sh.s.held && t.sh.s.sel.lead.is_some());
            }
        }
    }
    // nothing there
    let mut t = T::new(base());
    t.sh.s.place_playhead(f(3100), false);
    t.frames(2);
    t.sh.s.sel.clear();
    t.go("command selection.forward");
    assert!(sel(&t).is_empty());
    // a locked track has no part in it
    let mut p = base();
    Arc::make_mut(&mut p.seq_mut(p.active_sequence).unwrap().audio[1]).locked = true;
    let mut t = T::new(p);
    t.sh.s.sel.clear();
    t.go("command selection.forwardAll");
    assert!(!sel(&t).contains(&30) && sel(&t).len() == 9, "{:?}", sel(&t));
}

impl T {
    /// A click at the edge of a clip, as a person has it: within a point of the edge, with ⌘ beside what is chosen.
    fn click_cut(&mut self, id: Id, head: bool, add: bool) {
        let r = self.rect(id);
        if add {
            self.go("mods cmd");
        }
        self.drag(vec2(if head { r.x + 1.0 } else { r.r() - 1.0 }, r.y + r.h * 0.6), vec2(0.0, 0.0), "");
        self.go("mods");
    }
    fn choose(&mut self, v: &[(Id, pn_views::objects::Edge)]) {
        self.sh.s.sel.set(v.iter().map(|x| Obj::Cut(x.0, x.1)));
        self.frames(2);
    }
    /// Frames of these edges.
    fn edges(&self, v: &[(Id, pn_views::objects::Edge)]) -> Vec<i64> {
        v.iter().map(|x| if x.1 == pn_views::objects::Edge::Head { self.at(x.0).1 } else { self.at(x.0).2 }).collect()
    }
    /// Every clip of the timeline as it stands.
    fn all(&self) -> Vec<(Id, i64, i64)> {
        let s = self.seq();
        let mut v: Vec<_> = s.tracks().flat_map(|t| t.clips.iter()).map(|c| (c.id, rate().to_frame_round(c.start), rate().to_frame_round(c.end()))).collect();
        v.sort();
        v
    }
    /// A key with these cuts chosen: the clips that stand otherwise after it, each with what its ends moved by. It is one step, or none when
    /// nothing moved, and undo takes it back to the byte.
    fn nudged(&mut self, key: &str) -> Vec<(Id, i64, i64)> {
        let (json, was, n) = (self.json(), self.all(), self.steps().len());
        self.go(&format!("key {key}"));
        self.frames(2);
        let now = self.all();
        assert_eq!(was.len(), now.len(), "{now:?}");
        let moved: Vec<_> = was.iter().zip(&now).map(|(a, b)| (a.0, b.1 - a.1, b.2 - a.2)).filter(|x| (x.1, x.2) != (0, 0)).collect();
        assert_eq!(self.steps().len(), n + !moved.is_empty() as usize, "{moved:?}");
        if moved.is_empty() {
            assert_eq!(self.json(), json);
        } else {
            self.undo();
            assert_eq!(self.json(), json);
        }
        moved
    }
    fn says(&self) -> String {
        self.hl.ui.said().map(|s| s.0.to_string()).unwrap_or_default()
    }
}
/// A cut alone: both sides of it, with the linked sound; pressed twice it is one step.
#[test]
fn chosen_cuts_one() {
    use pn_views::objects::Edge::*;
    let mut t = T::new(project());
    t.click_cut(12, true, false);
    assert_eq!(t.sh.s.sel.len(), 2);
    assert_eq!(t.nudged("]"), [(10, 0, 1), (11, 0, 1), (12, 1, 0), (13, 1, 0)]);
    assert_eq!(t.nudged("["), [(10, 0, -1), (11, 0, -1), (12, -1, 0), (13, -1, 0)]);
    let (json, n) = (t.json(), t.steps().len());
    t.go("key ]\nkey ]");
    assert_eq!((t.at(12).1, t.steps().len()), (50, n + 1));
    t.undo();
    assert_eq!(t.json(), json);
    // one edge: what lies beside it stays, or is covered
    t.choose(&[(20, Head)]);
    assert_eq!(t.nudged("]"), [(20, 1, 0)]);
    t.choose(&[(14, Head)]);
    assert_eq!(t.nudged("]"), [(14, 1, 0), (15, 1, 0)]);
}
/// Cuts that are chosen together move as one, by as much each, once: all of them in one step.
#[test]
fn chosen_cuts_two_of_a_track() {
    use pn_views::objects::Edge::*;
    let mut t = T::new(project());
    // two cuts of one track: each rolls, and what is between them goes along
    t.click_cut(12, true, false);
    t.click_cut(14, true, true);
    assert_eq!(t.sh.s.sel.len(), 4);
    for (key, d) in [("]", 1), ("[", -1)] {
        assert_eq!(t.nudged(key), [(10, 0, d), (11, 0, d), (12, d, d), (13, d, d), (14, d, 0), (15, d, 0)], "{key}");
    }
}
#[test]
fn chosen_cuts_over_a_short_clip() {
    use pn_views::objects::Edge::*;
    // the same with a clip that is no longer than the way: what is in front has to go first
    let mut p = project();
    let s = p.active_sequence;
    for (a, b, l) in [(10, 12, 94), (11, 13, 94)] {
        let q = p.seq_mut(s).unwrap();
        q.clip_mut(a).unwrap().dur = f(l);
        let c = q.clip_mut(b).unwrap();
        (c.start, c.dur) = (f(l), f(2));
    }
    let mut short = T::new(p);
    short.choose(&[(10, Tail), (12, Head), (12, Tail), (14, Head)]);
    assert_eq!(short.nudged("cmd+]"), [(10, 0, 2), (11, 0, 2), (12, 2, 2), (13, 2, 2), (14, 2, 0), (15, 2, 0)]);
    // and to the other side
    let mut p = project();
    let s = p.active_sequence;
    for (c, start, len) in [(12, 48, 2), (13, 48, 2), (14, 50, 94), (15, 50, 94)] {
        let c = p.seq_mut(s).unwrap().clip_mut(c).unwrap();
        (c.start, c.dur) = (f(start), f(len));
    }
    let mut short = T::new(p);
    short.sh.s.place_playhead(f(46), false);
    short.choose(&[(12, Head), (10, Tail), (14, Head), (12, Tail)]);
    assert_eq!(short.nudged("cmd+["), [(10, 0, -2), (11, 0, -2), (12, -2, -2), (13, -2, -2), (14, -2, 0), (15, -2, 0)]);
}
#[test]
fn chosen_cuts_of_linked_tracks() {
    use pn_views::objects::Edge::*;
    let mut t = T::new(project());
    // two tracks, linked: what one takes along is not moved again by its own; with the links off each of them moves alone
    t.choose(&[(14, Tail), (15, Tail)]);
    assert_eq!(t.nudged("]"), [(14, 0, 1), (15, 0, 1)]);
}
#[test]
fn chosen_cuts_that_roll_on_linked_tracks() {
    use pn_views::objects::Edge::*;
    let mut t = T::new(project());
    t.choose(&[(10, Tail), (12, Head), (11, Tail), (13, Head)]);
    let four = [(10, 0, 1), (11, 0, 1), (12, 1, 0), (13, 1, 0)];
    assert_eq!(t.nudged("]"), four);
    // without the links each of them moves alone
    t.go("key shift+n");
    t.choose(&[(14, Tail)]);
    assert_eq!(t.nudged("]"), [(14, 0, 1)]);
    t.choose(&[(14, Tail), (15, Tail)]);
    assert_eq!(t.nudged("]"), [(14, 0, 1), (15, 0, 1)]);
    t.choose(&[(10, Tail), (12, Head), (11, Tail), (13, Head)]);
    assert_eq!(t.nudged("]"), four);
}
#[test]
fn chosen_cuts_of_tracks_that_are_not_linked() {
    use pn_views::objects::Edge::*;
    let mut t = T::new(project());
    // two tracks, not linked: the cut rolls, the edges of the other track go along
    t.choose(&[(12, Head), (10, Tail), (20, Tail), (30, Tail)]);
    assert_eq!(t.nudged("["), [(10, 0, -1), (11, 0, -1), (12, -1, 0), (13, -1, 0), (20, 0, -1), (30, 0, -1)]);
}
#[test]
fn chosen_cuts_and_an_edge() {
    let mut t = T::new(project());
    // a cut and an edge of one track; what the edge covers is covered as with one edge
    t.click_cut(12, true, false);
    t.click_cut(16, true, true);
    assert_eq!(t.sh.s.sel.len(), 3);
    assert_eq!(t.nudged("]"), [(10, 0, 1), (11, 0, 1), (12, 1, 0), (13, 1, 0), (16, 1, 0)]);
    assert!(t.says().is_empty(), "{}", t.says());
    t.click_cut(12, true, false);
    t.sh.s.sel.add(Obj::Cut(14, pn_views::objects::Edge::Head));
    assert_eq!(t.nudged("["), [(10, 0, -1), (11, 0, -1), (12, -1, -1), (13, -1, -1), (14, -1, 0), (15, -1, 0)]);
}
/// One that can go no further stops all of them, and it is said.
#[test]
fn chosen_cuts_at_a_limit() {
    use pn_views::objects::Edge::*;
    let mut p = project();
    let s = p.active_sequence;
    // three frames of media before it
    p.seq_mut(s).unwrap().clip_mut(16).unwrap().src_in = f(3);
    let mut t = T::new(p);
    t.sh.s.place_playhead(f(38), false);
    t.frames(2);
    let v = [(10, Tail), (12, Head), (16, Head)];
    t.choose(&v);
    assert_eq!(t.nudged("["), [(10, 0, -1), (11, 0, -1), (12, -1, 0), (13, -1, 0), (16, -1, 0)]);
    // to the playhead it is ten frames, and the edge has three
    assert_eq!(t.nudged("cmd+["), [(10, 0, -3), (11, 0, -3), (12, -3, 0), (13, -3, 0), (16, -3, 0)]);
    assert_eq!(t.says(), "It goes no further: 7 f missing");
    t.go("key [\nkey [\nkey [");
    assert_eq!(t.edges(&v), [45, 45, 197]);
    assert_eq!(t.nudged("["), []);
    assert_eq!(t.says(), "It goes no further: 1 f missing");
}
#[test]
fn chosen_cuts_one_at_its_limit() {
    use pn_views::objects::Edge::*;
    let mut p = project();
    let s = p.active_sequence;
    p.seq_mut(s).unwrap().clip_mut(16).unwrap().src_in = f(0);
    let mut t = T::new(p);
    t.choose(&[(16, Head)]);
    assert_eq!(t.nudged("["), []);
    assert_eq!(t.says(), "It goes no further: 1 f missing");
}
#[test]
fn chosen_cuts_on_a_locked_track() {
    use pn_views::objects::Edge::*;
    let mut t = T::new(project());
    t.go("click edit/timeline/V2/lock");
    t.choose(&[(10, Tail), (12, Head), (20, Head)]);
    assert_eq!(t.nudged("]"), []);
    assert!(t.says().is_empty() || !t.says().contains("no further"), "{}", t.says());
}
/// The sound is cut at another time, or only one side of the cut is linked: what goes along with another is not moved again, what stays is moved.
#[test]
fn chosen_cuts_of_split_edits() {
    use pn_views::objects::Edge::*;
    let four = [(10, 0, 1), (11, 0, 1), (12, 1, 0), (13, 1, 0)];
    let all = [(10, Tail), (12, Head), (11, Tail), (13, Head)];
    let mut p = project();
    let s = p.active_sequence;
    let c = p.seq_mut(s).unwrap().clip_mut(11).unwrap();
    c.dur = f(52);
    let c = p.seq_mut(s).unwrap().clip_mut(13).unwrap();
    (c.start, c.dur) = (f(52), f(44));
    let mut t = T::new(p);
    t.choose(&all);
    assert_eq!(t.nudged("]"), four);
    t.choose(&all[..3]);
    assert_eq!(t.nudged("]"), four);
    t.choose(&[(10, Tail), (11, Tail)]);
    assert_eq!(t.nudged("["), [(10, 0, -1), (11, 0, -1)]);
    // an edge covers what is beside it, also beside its sound
    assert_eq!(t.nudged("]"), four);
    let mut p = project();
    let s = p.active_sequence;
    for c in [12, 13] {
        p.seq_mut(s).unwrap().clip_mut(c).unwrap().link = 0;
    }
    let mut t = T::new(p);
    t.choose(&all[..2]);
    assert_eq!(t.nudged("]"), [(10, 0, 1), (12, 1, 0)]);
    t.choose(&all);
    assert_eq!(t.nudged("]"), four);
    // only the sound behind the cut is not linked: the cut of the sound rolls with that of the picture
    let mut p = project();
    let s = p.active_sequence;
    p.seq_mut(s).unwrap().clip_mut(13).unwrap().link = 0;
    let mut t = T::new(p);
    for v in [&all[..2], &all[..]] {
        t.choose(v);
        assert_eq!(t.nudged("]"), four);
    }
}
/// Two edges that each take a third one along, and are neither: it moves once.
#[test]
fn chosen_cuts_that_share_a_third() {
    use pn_views::objects::Edge::*;
    let mut p = project();
    let s = p.active_sequence;
    let q = p.seq_mut(s).unwrap();
    q.clip_mut(18).unwrap().link = 9;
    let put = |q: &mut Sequence, t: Id, c: ClipRef| q.track_mut(t).unwrap().clips.push(c);
    put(q, 2, clip(60, 9, 7, 3000, 20, 100));
    put(q, 2, clip(61, 9, 7, 3020, 28, 100));
    put(q, 4, clip(62, 9, 8, 3000, 50, 100));
    let mut t = T::new(p);
    t.choose(&[(61, Tail), (62, Tail)]);
    assert_eq!(t.nudged("["), [(18, 0, -1), (61, 0, -1), (62, 0, -1)]);
}
/// Several chosen cuts are dragged as they are chosen: all of them by what the dragged one goes, in one step; one that is not chosen goes alone.
#[test]
fn chosen_cuts_are_dragged_together() {
    use pn_views::objects::Edge::*;
    let mut p = project();
    let s = p.active_sequence;
    p.seq_mut(s).unwrap().clip_mut(16).unwrap().src_in = f(9);
    let mut t = T::new(p);
    let at = |t: &T, id: Id, head: bool| {
        let r = t.rect(id);
        vec2(if head { r.x + 1.0 } else { r.r() - 1.0 }, r.y + r.h * 0.6)
    };
    let all = [(10, 0, 5), (11, 0, 5), (12, 5, 5), (13, 5, 5), (14, 5, 0), (15, 5, 0), (16, 5, 0)];
    t.click_cut(12, true, false);
    t.click_cut(14, true, true);
    t.click_cut(16, true, true);
    assert_eq!(t.sh.s.sel.len(), 5);
    let (chosen, was) = (t.sh.s.sel.to_vec(), t.all());
    let moved = |t: &T, was: &[(Id, i64, i64)]| -> Vec<(Id, i64, i64)> { was.iter().zip(&t.all()).map(|(a, b)| (a.0, b.1 - a.1, b.2 - a.2)).filter(|x| (x.1, x.2) != (0, 0)).collect() };
    // from a cut, from an edge
    for (id, name) in [(14, "Roll · 3 Edit point"), (16, "Trim · 3 Edit point")] {
        let a = at(&t, id, true);
        let (json, n) = (t.json(), t.steps().len());
        t.gesture("several", a, px(5), "", |_| {});
        // (`gesture` takes it back)
        assert_eq!((t.json(), t.steps().len()), (json, n));
        t.drag(a, px(5), "");
        assert_eq!(moved(&t, &was), all, "{id}");
        assert_eq!((t.steps().len(), t.sh.s.sel.to_vec()), (n + 1, chosen.clone()));
        assert_eq!(t.steps().last().unwrap(), name);
        t.undo();
        // the one that has nine frames stops all
        t.drag(at(&t, id, true), px(-20), "");
        assert_eq!(moved(&t, &was), all.map(|(i, a, b)| (i, -9 * (a != 0) as i64, -9 * (b != 0) as i64)), "{id}");
        t.undo();
    }
    // with T they ripple: what follows moves by all that opened before it
    t.choose(&[(12, Tail), (16, Tail)]);
    t.go("keydown t");
    t.drag(at(&t, 16, false), px(6), "");
    t.go("keyup t");
    assert_eq!((t.at(12), t.at(14).1, t.at(13).2, t.at(16)), (("V1".into(), 48, 102), 102, 102, ("V1".into(), 206, 260)));
    t.undo();
    // a tail and a head at one time that are not linked: both open it, by a drag of either
    t.go("key shift+n");
    let opened = |t: &T| -> Vec<(Id, i64, i64)> { [10, 12, 14].into_iter().chain([11, 13, 15]).map(|i| { let x = t.at(i); (i, x.1, x.2) }).collect() };
    for (id, head, by) in [(10, false, 6), (13, true, -6)] {
        t.choose(&[(10, Tail), (13, Head)]);
        t.go("keydown t");
        t.drag(at(&t, id, head), px(by), "");
        t.go("keyup t");
        assert_eq!(opened(&t), [(10, 0, 54), (12, 54, 102), (14, 102, 150), (11, 0, 48), (13, 48, 102), (15, 102, 150)], "{id}");
        t.undo();
    }
    t.go("key shift+n");
    // one that is not chosen
    t.choose(&[(12, Tail), (16, Tail)]);
    t.drag(at(&t, 20, false), px(6), "");
    assert_eq!(moved(&t, &was), [(20, 0, 6)]);
    t.undo();
    // both sides of one cut are one cut, as before
    t.click_cut(12, true, false);
    t.drag(at(&t, 12, true), px(3), "");
    assert_eq!(moved(&t, &was), [(10, 0, 3), (11, 0, 3), (12, 3, 0), (13, 3, 0)]);
    assert!(t.steps().last().unwrap().ends_with("c12"), "{}", t.steps().last().unwrap());
    t.undo();
    // and beside it, where the edge alone is, that edge is dragged
    t.click_cut(12, true, false);
    let r = t.rect(12);
    t.drag(vec2(r.x + 5.0, r.y + r.h * 0.6), px(3), "");
    assert_eq!(moved(&t, &was), [(12, 3, 0), (13, 3, 0)]);
}
/// T with J or L trims the chosen edges while they play: all of them by what was played; a loop that was playing goes on around where the edge is.
#[test]
fn chosen_edges_are_trimmed_while_they_play() {
    use pn_views::objects::Edge::*;
    let mut t = T::new(project());
    let was = t.all();
    let play = |t: &mut T, key: &str, end: &str| {
        t.go(&format!("keydown t\nkey {key}"));
        let pb = t.sh.s.app.engine.playback.clone();
        let from = pb.position();
        let begun = std::time::Instant::now();
        while (pb.position() - from).abs() < f(5) && begun.elapsed().as_secs() < 20 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            t.frames(1);
        }
        // playing stops, or K stops it with T still held, or T is released while it plays
        match end {
            "stop" => pb.pause(),
            "k" => t.go("key k"),
            _ => {}
        }
        let at = rate().to_frame(rate().snap_down(pb.position()));
        if end == "k" {
            t.frames(2);
            assert!(t.steps().last().unwrap().starts_with("Dynamic"), "{:?}", t.steps());
        }
        t.go("keyup t");
        t.frames(2);
        at
    };
    // two edges: the first of them is played from, and the other goes by the same
    t.choose(&[(14, Tail), (16, Tail)]);
    let n = t.steps().len();
    let to = play(&mut t, "l", "stop");
    let d = to - 144;
    assert!(d >= 5, "{d}");
    assert_eq!((t.at(14).2, t.at(15).2, t.at(16), t.steps().len()), (144 + d, 144 + d, ("V1".into(), 200 + d, 248 + 2 * d), n + 1));
    assert!(t.steps().last().unwrap().ends_with("2 Edit point"), "{:?}", t.steps());
    t.undo();
    // one alone, backwards
    t.choose(&[(16, Tail)]);
    let d = play(&mut t, "j", "k") - 248;
    assert!(d <= -5, "{d}");
    assert_eq!(t.at(16), ("V1".into(), 200, 248 + d));
    t.undo();
    play(&mut t, "l", "release");
    assert!(t.at(16).2 >= 253 && !t.sh.s.app.engine.playback.state().playing, "{:?}", t.at(16));
    t.undo();
    assert_eq!(t.all(), was);
    // a loop
    t.go("command play.loop");
    t.sh.s.place_playhead(f(96), false);
    t.choose(&[(12, Tail)]);
    t.go("command play.around");
    let pb = t.sh.s.app.engine.playback.clone();
    assert_eq!(pb.range(), Some((f(48), f(144))));
    let d = play(&mut t, "l", "stop") - 96;
    let st = pb.state();
    assert_eq!((t.at(12).2, pb.range(), st.playing, st.looping), (96 + d, Some((f(48 + d), f(144 + d))), true, true));
    pb.pause();
    // what played and did not loop does not play on
    t.undo();
    t.go("command play.loop");
    t.sh.s.place_playhead(f(96), false);
    t.go("command play.around");
    assert!(pb.range().is_some() && pb.state().playing);
    let d = play(&mut t, "l", "stop") - 96;
    assert_eq!((t.at(12).2, pb.state().playing), (96 + d, false));
}
