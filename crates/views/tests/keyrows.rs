//! Keyframe rows of the timeline (ui-spec 6.14, : keyframes on the time axis, by pointer and keys, at 1x and at 2x.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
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
    Arc::new(MediaItem { id, name: format!("A{id:03}"), path: format!("/nowhere/{id}.mov"), info, offline: true, ..Default::default() })
}
fn clip(id: Id, link: Id, media: Id, at: i64, len: i64, src: i64) -> ClipRef {
    Arc::new(Clip { id, link, media, name: format!("c{id}"), start: f(at), dur: f(len), src_in: f(src), ..Default::default() })
}
fn track(id: Id, kind: TrackKind, clips: Vec<ClipRef>) -> TrackRef {
    Arc::new(Track { id, kind, clips, ..Default::default() })
}
/// V1: 10 [0,96) 12 [96,192) 14 [192,288), gap, 18 [2000,2048); V2: 20 [100,150); A1: 11 linked to 10; A2: 30 [0,300).
fn project() -> Project {
    let mut p = Project { next_id: 1000, uuid: "00000000-0000-0000-0000-00000keyrows".into(), name: "T".into(), ..Default::default() };
    p.media.insert(7, media(7, 2000, true));
    p.media.insert(8, media(8, 4800, false));
    let v1 = vec![clip(10, 5, 7, 0, 96, 100), clip(12, 0, 7, 96, 96, 300), clip(14, 0, 7, 192, 96, 500), clip(18, 0, 7, 2000, 48, 900)];
    let s = Sequence {
        name: "EP01".into(),
        width: 1920,
        height: 1080,
        rate: rate(),
        video: vec![track(1, TrackKind::Video, v1), track(2, TrackKind::Video, vec![clip(20, 0, 7, 100, 50, 700)])],
        audio: vec![track(3, TrackKind::Audio, vec![clip(11, 5, 7, 0, 96, 100)]), track(4, TrackKind::Audio, vec![clip(30, 0, 8, 0, 300, 100)])],
        markers: vec![Marker { id: 40, t: f(70), name: "M".into(), color: LabelColor::Blue, ..Default::default() }],
        ..Default::default()
    };
    p.active_sequence = p.add_sequence(s);
    p
}
impl T {
    fn new(scale: f32) -> T {
        T::with(project(), scale)
    }
    fn with(p: Project, scale: f32) -> T {
        T::sized(p, scale, 1117.0)
    }
    fn sized(p: Project, scale: f32, height: f32) -> T {
        T::told(p, scale, height, Lang::En)
    }
    /// The language is that of this thread: tests run side by side.
    fn told(p: Project, scale: f32, height: f32, lang: Lang) -> T {
        let _home = pn_base::Home::new();
        pn_ui::i18n::set_thread_lang(Some(lang));
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Edit;
        let mut hl = Headless::new(1728.0, height, scale);
        hl.platform().inset = 72.0;
        let mut t = T { sh, hl, _home };
        t.frames(4);
        t.sh.s.toggles.snap = false;
        t.zoom(PPF, 0);
        t
    }
    /// With keyframes: 10 opacity 24 48, position 24; 12 opacity 120 150 and a blur; 30 volume 40 200.
    fn keyed(scale: f32) -> T {
        let mut t = T::new(scale);
        t.key("clip:10", "opacity", 24, json!(80));
        t.key("clip:10", "opacity", 48, json!(20));
        t.key("clip:10", "position", 24, json!([10, 0]));
        t.key("clip:12", "opacity", 120, json!(50));
        t.key("clip:12", "opacity", 150, json!(100));
        let fx = t.call("fx", json!({"op": "add", "target": "clip:12", "type": "gaussian_blur"}));
        let fx = fx["fx"].as_str().map(str::to_string).or(fx["fxs"][0].as_str().map(str::to_string)).unwrap_or_else(|| format!("fx:{}", t.seq().clip(12).unwrap().fx[0].id));
        t.key(&fx, "radius", 130, json!(8));
        t.key("clip:30", "volume", 40, json!(-6));
        t.key("clip:30", "volume", 200, json!(0));
        t
    }
    fn call(&mut self, tool: &str, a: Value) -> Value {
        let o = self.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"));
        self.frames(2);
        o.json
    }
    fn key(&mut self, target: &str, param: &str, at: i64, v: Value) {
        self.call("keyframe", json!({"op": "add", "target": target, "param": param, "at": format!("{at}f"), "value": v}));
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
    fn steps(&self) -> usize {
        self.sh.s.app.engine.doc.position().0
    }
    fn undo(&mut self) {
        assert!(self.sh.s.app.engine.doc.undo(), "nothing to undo");
        self.frames(2);
    }
    fn press(&mut self, p: Vec2) {
        self.go(&format!("mouse {} {}\ndown {} {}", p.x, p.y, p.x, p.y));
    }
    fn to(&mut self, p: Vec2) {
        self.go(&format!("mouse {} {}", p.x, p.y));
    }
    fn release(&mut self) {
        let m = self.hl.ui.input.mouse;
        self.go(&format!("up {} {}", m.x, m.y));
        self.frames(2);
    }
    fn click(&mut self, p: Vec2) {
        self.press(p);
        self.release();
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
    fn drag(&mut self, a: Vec2, d: Vec2, mods: &str) {
        self.carry(a, d, mods);
        self.release();
        if !mods.is_empty() {
            self.go("mods");
        }
    }
    /// Cancelled it leaves no trace; completed it is one step that undo takes back to the byte.
    /// ⌥ is held from before the press to after the release.
    fn alt_drag(&mut self, a: Vec2, d: Vec2) {
        self.to(a);
        self.go("mods alt");
        self.frames(1);
        self.press(a);
        for i in 1..=8 {
            self.to(a + d * (i as f32 / 8.0));
        }
        self.release();
        self.go("mods");
        self.frames(1);
    }
    fn gesture(&mut self, name: &str, a: Vec2, d: Vec2, mods: &str, check: impl FnOnce(&T)) {
        let (before, n) = (self.json(), self.steps());
        self.carry(a, d, mods);
        self.go("key esc");
        assert_eq!(self.json(), before, "{name}: Esc");
        self.release();
        if !mods.is_empty() {
            self.go("mods");
        }
        assert_eq!((self.json() == before, self.steps()), (true, n), "{name}: nothing after Esc");
        self.drag(a, d, mods);
        assert_ne!(self.json(), before, "{name}: did nothing");
        assert_eq!(self.steps(), n + 1, "{name}: one step");
        check(self);
        self.undo();
        assert_eq!(self.json(), before, "{name}: undo");
    }
    /// Node of a keyframe: its address without time and its frame on the timeline.
    fn find(&self, addr: &str, frame: i64) -> Option<Rect> {
        let end = format!("keys/{addr}@{frame}");
        self.hl.tree().nodes.iter().find(|n| n.path.ends_with(&end)).map(|n| n.rect)
    }
    fn at(&self, addr: &str, frame: i64) -> Vec2 {
        let all: Vec<String> = self.hl.tree().nodes.iter().filter(|n| n.path.contains("/keys/")).map(|n| n.path.clone()).collect();
        self.find(addr, frame).unwrap_or_else(|| panic!("no {addr}@{frame} in {all:?}")).center()
    }
    /// Frames of the keyframes of a parameter on the timeline.
    fn keys(&self, c: Id, param: &str) -> Vec<i64> {
        let s = self.seq();
        let c = s.clip(c).unwrap().clone();
        let set = if c.audio.animated(param) { &c.audio } else { &c.video };
        set.keys(param).map(|k| k.iter().map(|k| rate().to_frame_round(c.start - c.key_origin + k.t)).collect()).unwrap_or_default()
    }
    fn rect(&self, id: Id) -> Rect {
        self.node(&format!("edit/timeline/tracks/clip.{id}"))
    }
    fn node(&self, path: &str) -> Rect {
        self.hl.tree().find(path).unwrap_or_else(|| panic!("{path} is not shown")).rect
    }
    fn rows(&self, t: &str) -> Option<Rect> {
        self.hl.tree().nodes.iter().find(|n| n.path.ends_with(&format!("timeline/keyrows.{t}"))).map(|n| n.rect)
    }
    /// Names in the header column of a drawer, from the top.
    fn names(&self, t: &str) -> Vec<String> {
        let part = format!("/{t}.rows/");
        let mut v: Vec<(f32, String)> = self.hl.tree().nodes.iter().filter(|n| n.path.contains(&part) && n.path.ends_with("/name")).map(|n| (n.rect.y, n.label.clone())).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v.into_iter().map(|x| x.1).collect()
    }
    fn open(&mut self, clips: &[Id]) {
        for (i, c) in clips.iter().enumerate() {
            let r = self.rect(*c);
            if i > 0 {
                self.go("mods cmd");
            }
            self.click(vec2(r.x + r.w * 0.3, r.y + r.h * 0.62));
            self.go("mods");
        }
        self.go("key alt+k");
        self.frames(3);
    }
    fn plate(&self) -> String {
        self.hl.tree().nodes.iter().find(|n| n.path.ends_with("drag.words")).map(|n| n.label.clone()).unwrap_or_default()
    }
    fn sub(&self) -> Vec<(String, i64)> {
        let s = self.seq();
        self.sh
            .s
            .sub
            .iter()
            .filter_map(|o| match o {
                Obj::Key(a, t) => {
                    let id: Id = a.split([':', '.', '/']).nth(1)?.parse().ok()?;
                    let c = s.clip(id).cloned().or_else(|| s.tracks().flat_map(|t| t.clips.iter()).find(|c| c.fx.iter().any(|e| e.id == id)).cloned())?;
                    Some((a.to_string(), rate().to_frame_round(c.start - c.key_origin + *t)))
                }
                _ => None,
            })
            .collect()
    }
}
fn px(frames: i64) -> Vec2 {
    vec2((frames as f64 * PPF) as f32, 0.0)
}
const SCALES: [f32; 2] = [1.0, 2.0];

/// 1, 2: badge, key, header button; heights.
#[test]
fn opening() {
    for k in SCALES {
        let mut t = T::keyed(k);
        assert!(t.rows("V1").is_none() && t.names("V1").is_empty());
        let (v1, v2, a1) = (t.rect(10), t.rect(20), t.rect(11));
        t.open(&[10]);
        let d = t.rows("V1").expect("the drawer is open");
        assert_eq!(t.names("V1"), ["Position", "Opacity"], "in the order of the Inspector");
        assert_eq!(t.rect(10).h, v1.h, "the strip keeps its height");
        assert!((d.h - 2.0 * 24.0).abs() <= 1.0 && (d.y - t.rect(10).b()).abs() <= 2.0, "{d:?}");
        // video stands on the divider: what is above moves up by the drawer
        assert!(t.rect(20).y < v2.y || t.rect(11).y > a1.y);
        t.go("key alt+k");
        t.frames(3);
        assert!(t.rows("V1").is_none());
        assert_eq!((t.rect(10), t.rect(20), t.rect(11)), (v1, v2, a1), "closed again nothing has changed");
        // a clip without keyframes says so
        let r = t.rect(14);
        t.click(vec2(r.x + 60.0, r.y + r.h * 0.62));
        t.go("key alt+k");
        t.frames(1);
        assert!(t.rows("V1").is_none() && t.hl.ui.hint().contains("c14 has no keyframes"), "{}", t.hl.ui.hint());
        // the button of the track: every clip
        t.go("click edit/timeline/V1/keyrows");
        t.frames(3);
        assert_eq!(t.names("V1"), ["Position", "Opacity", "Gaussian Blur · Radius"]);
        t.go("click edit/timeline/V1/keyrows");
        t.frames(3);
        assert!(t.rows("V1").is_none());
        // a selected track
        t.go("click edit/timeline/A2/header\nkey alt+k");
        t.frames(3);
        assert_eq!(t.names("A2"), ["Volume"]);
    }
}
/// The key is available exactly where the timeline is shown; elsewhere it gives the reason.
#[test]
fn only_where_the_timeline_is() {
    let mut t = T::keyed(2.0);
    let mut seen = (0, 0);
    for page in [Page::Media, Page::Color, Page::Audio, Page::Deliver, Page::Edit] {
        t.sh.s.page = page;
        t.frames(4);
        let shown = pn_views::layout::shown(&t.hl.ui, page, pn_views::layout::PanelId::Timeline);
        let why = t.hl.ui.cmds.reason("keyframe.rows").map(str::to_string);
        assert_eq!(why.is_none(), shown, "{page:?}: {why:?}");
        if shown { seen.0 += 1 } else { seen.1 += 1 }
        if let Some(w) = why {
            assert!(w.contains("timeline"), "{page:?}: {w}");
        }
    }
    assert!(seen.0 >= 2 && seen.1 >= 1, "pages with and without a timeline are looked at: {seen:?}");
}
/// 1: the badge is a button.
#[test]
fn badge() {
    for k in SCALES {
        let mut t = T::keyed(k);
        let r = t.rect(10);
        // the badge stands at the right end of the strip: find it by the press that opens
        let before = t.json();
        let mut opened = None;
        for i in 0..20 {
            let p = vec2(r.r() - 8.0 - i as f32 * 4.0, r.y + 7.0);
            t.click(p);
            if t.rows("V1").is_some() {
                opened = Some(p);
                break;
            }
        }
        let p = opened.expect("a badge");
        assert_eq!(t.json(), before);
        t.go("key escape\nkey escape");
        // with the drawer open the strip stands higher
        let p = vec2(p.x, t.rect(10).y + 7.0);
        t.click(p);
        assert!(t.rows("V1").is_none());
        assert!(t.sh.s.sel.is_empty() || !t.sh.s.held, "the button selects nothing");
    }
}
/// 5: one row for a parameter that several clips have.
#[test]
fn clips_share_rows() {
    for k in SCALES {
        let mut t = T::keyed(k);
        t.open(&[10, 12]);
        assert_eq!(t.names("V1"), ["Position", "Opacity", "Gaussian Blur · Radius"]);
        assert_eq!(t.at("clip:10.opacity", 24).y, t.at("clip:12.opacity", 120).y);
        assert_ne!(t.at("clip:10.opacity", 24).y, t.at("clip:10.position", 24).y);
        // the same effect on both: one row; another effect: one more
        t.call("fx", json!({"op": "add", "target": "clip:10", "type": "gaussian_blur"}));
        let id = t.seq().clip(10).unwrap().fx[0].id;
        t.key(&format!("fx:{id}"), "radius", 30, json!(4));
        t.frames(2);
        assert_eq!(t.names("V1").len(), 3);
        t.call("fx", json!({"op": "add", "target": "clip:10", "type": "sharpen"}));
        let id = t.seq().clip(10).unwrap().fx[1].id;
        let p = t.seq().clip(10).unwrap().fx[1].kind.clone();
        let param = schemas::video_fx(&p).unwrap().defs[0].id;
        t.key(&format!("fx:{id}"), param, 30, json!(0.5));
        t.frames(2);
        assert_eq!(t.names("V1").len(), 4);
    }
}
/// 6: keyframes are drawn and pressed where they act: any speed, ramps, trimmed heads, compounds.
#[test]
fn where_they_act() {
    for k in SCALES {
        let mut t = T::keyed(k);
        t.open(&[10, 12]);
        let x0 = t.rect(10).x;
        let expect = |t: &T, c: Id, a: &str, p: &str| {
            for fr in t.keys(c, p) {
                let at = t.at(a, fr);
                assert!((at.x - (x0 + (fr as f64 * PPF) as f32)).abs() <= 0.6, "{a} {fr}: {at:?}");
            }
        };
        expect(&t, 10, "clip:10.opacity", "opacity");
        for (speed, rev) in [(0.5, false), (2.0, false), (1.0, true)] {
            t.call("speed", json!({"op": "set", "clips": ["clip:10"], "speed": speed, "reverse": rev, "ripple": true}));
            t.frames(2);
            assert_eq!(t.keys(10, "opacity").len(), 2);
            expect(&t, 10, "clip:10.opacity", "opacity");
            expect(&t, 12, "clip:12.opacity", "opacity");
            t.undo();
        }
        // a ramp
        t.call("speed", json!({"op": "points", "clip": "clip:10", "points": [{"t": 0.0, "src": 4.0, "interp": "linear"}, {"t": 2.0, "src": 5.0, "interp": "linear"}, {"t": 4.0, "src": 8.0, "interp": "linear"}], "ripple": true, "linked": false}));
        t.frames(2);
        expect(&t, 10, "clip:10.opacity", "opacity");
        t.undo();
        // the head trimmed past the first keyframe: it is kept, not shown as a keyframe, and comes back
        t.call("trim", json!({"op": "resize", "clip": "clip:10", "edge": "head", "delta": "30f", "linked": false}));
        t.frames(2);
        assert!(t.find("clip:10.opacity", 24).is_none() && t.find("clip:10.opacity", 48).is_some());
        expect(&t, 12, "clip:12.opacity", "opacity");
        t.undo();
        assert!(t.find("clip:10.opacity", 24).is_some());
        // moved along by a ripple
        t.call("edit", json!({"op": "insert_gap", "at": "0f", "dur": "20f"}));
        t.frames(2);
        assert!(t.find("clip:10.opacity", 44).is_some() && t.find("clip:12.opacity", 140).is_some());
        t.undo();
        // in a compound: its own keyframes outside, the others inside
        let c = t.call("compound", json!({"op": "create", "clips": ["clip:14"], "name": "N"}));
        let id = pn_commands::id_of(&c["clip"]).unwrap();
        t.key(&format!("clip:{id}"), "opacity", 220, json!(40));
        t.open(&[id]);
        assert!(t.find(&format!("clip:{id}.opacity"), 220).is_some());
    }
}
/// 7, 9: drags with every modifier.
#[test]
fn dragging() {
    for k in SCALES {
        let mut t = T::keyed(k);
        t.open(&[10, 12]);
        let a = t.at("clip:10.opacity", 24);
        t.gesture("drag", a, px(10), "", |t| assert_eq!(t.keys(10, "opacity"), [34, 48]));
        t.gesture("a fraction of a frame", a, vec2((PPF * 10.4) as f32, 0.0), "", |t| assert_eq!(t.keys(10, "opacity"), [34, 48]));
        t.gesture("careful", a, px(60), "shift", |t| assert_eq!(t.keys(10, "opacity"), [30, 48]));
        t.gesture("copy", a, px(10), "alt", |t| assert_eq!(t.keys(10, "opacity"), [24, 34, 48]));
        t.gesture("stepped", a, px(20), "cmd", |t| {
            let k = t.keys(10, "opacity");
            assert!(k.len() <= 2 && [0, 48, 70, 95].contains(&k[0]), "{k:?}");
        });
        // not beyond the clip
        t.gesture("left end", a, px(-60), "", |t| assert_eq!(t.keys(10, "opacity"), [0, 48]));
        let b = t.at("clip:10.opacity", 48);
        t.gesture("right end", b, px(200), "", |t| assert_eq!(t.keys(10, "opacity"), [24, 95]));
        // several, of two rows and two clips: the same distance for all, one step
        t.click(a);
        t.go("mods cmd");
        for (addr, fr) in [("clip:10.position", 24), ("clip:12.opacity", 150)] {
            let p = t.at(addr, fr);
            t.click(p);
        }
        t.go("mods");
        assert_eq!(t.sub().len(), 3, "{:?}", t.sub());
        assert!(t.sh.s.held && t.sh.s.sel.len() == 2);
        let q = t.at("clip:12.opacity", 150);
        t.gesture("several", q, px(-12), "", |t| {
            assert_eq!((t.keys(10, "opacity"), t.keys(10, "position"), t.keys(12, "opacity")), (vec![12, 48], vec![12], vec![120, 138]));
            assert_eq!(t.sub().len(), 3, "what was dragged stays selected");
        });
        // all of them stop together
        for (n, (addr, fr)) in [("clip:10.opacity", 24), ("clip:10.position", 24), ("clip:12.opacity", 150)].into_iter().enumerate() {
            t.go(if n > 0 { "mods cmd" } else { "mods" });
            let p = t.at(addr, fr);
            t.click(p);
        }
        t.go("mods");
        t.carry(q, px(-40), "");
        assert!(t.plate().contains("3 keyframes"), "{}", t.plate());
        t.release();
        assert_eq!((t.keys(10, "opacity"), t.keys(12, "opacity")), (vec![0, 48], vec![120, 126]));
        t.undo();
        // an effect's
        let id = t.seq().clip(12).unwrap().fx[0].id;
        let p = t.at(&format!("fx:{id}.radius"), 130);
        t.gesture("effect", p, px(7), "", |t| {
            let c = t.seq().clip(12).unwrap().clone();
            assert_eq!(rate().to_frame_round(c.start - c.key_origin + c.fx[0].params.keys("radius").unwrap()[0].t), 137);
        });
    }
}
/// 7: on a clip at another speed the frames of the timeline count.
#[test]
fn dragging_at_speed() {
    for (speed, rev) in [(0.5, false), (2.0, false), (1.0, true)] {
        let mut t = T::keyed(2.0);
        t.call("speed", json!({"op": "set", "clips": ["clip:10"], "speed": speed, "reverse": rev, "ripple": true}));
        t.open(&[10]);
        let k = t.keys(10, "opacity");
        let a = t.at("clip:10.opacity", k[0]);
        t.gesture("at speed", a, px(5), "", |t| assert_eq!(t.keys(10, "opacity")[0], k[0] + 5));
    }
}
/// 8: what it lands on.
#[test]
fn snapping() {
    for k in SCALES {
        let mut t = T::keyed(k);
        // in another row: the row that is dragged has none there
        t.key("clip:10", "position", 34, json!([20, 0]));
        t.open(&[10, 12]);
        t.sh.s.toggles.snap = true;
        t.sh.s.place_playhead(f(60), false);
        t.frames(2);
        let b = t.at("clip:10.opacity", 48);
        // playhead 60, marker 70, the keyframe of the other row 34, the end of the clip (its last frame 95)
        for (d, want, name) in [(12.0, 60, "Playhead"), (22.0, 70, "M"), (-14.0, 34, "Keyframe")] {
            t.carry(b, vec2((d * PPF) as f32 + 3.0, 0.0), "");
            assert!(t.keys(10, "opacity").contains(&want), "{name}: {:?}", t.keys(10, "opacity"));
            t.go("key esc");
            t.release();
            t.carry(b, vec2((d * PPF) as f32 + 3.0, 0.0), "shift");
            t.go("key esc");
            t.release();
            t.go("mods");
        }
        t.sh.s.toggles.snap = false;
        t.drag(b, vec2((12.0 * PPF) as f32 + 3.0, 0.0), "");
        assert_eq!(t.keys(10, "opacity"), [24, 61], "off");
    }
}
/// aud-keyframes, key-interp: in rows of 40 points and more the curve between two keyframes has its handles in the timeline: a selected keyframe shows them,
/// for a picture and for the volume and the pan of a sound; a pull is one step, Escape takes it back, what is drawn and heard is the curve; lower rows, other
/// keyframes and locked tracks have none.
#[test]
fn curves_have_handles_in_the_timeline() {
    for scale in SCALES {
        let mut t = T::keyed(scale);
        t.key("clip:30", "pan", 60, json!(-50));
        t.key("clip:30", "pan", 120, json!(50));
        for (clip, track, param, a, b) in [(10u64, "V1", "opacity", 24i64, 48i64), (30, "A2", "volume", 40, 200), (30, "A2", "pan", 60, 120)] {
            let what = format!("{clip}.{param} at {scale}");
            if t.rows(track).is_none() {
                t.open(&[clip as Id]);
            }
            let addr = format!("clip:{clip}.{param}");
            let arm = |t: &T, name: &str| -> Option<Rect> { t.hl.tree().nodes.iter().find(|n| n.path.ends_with(&format!("{addr}@{a}.{name}"))).map(|n| n.rect) };
            let keys = |t: &T| -> Vec<Keyframe> {
                let q = t.seq();
                let c = q.clip(clip as Id).unwrap().clone();
                if param == "opacity" { c.video.keys(param).unwrap().to_vec() } else { c.audio.keys(param).unwrap().to_vec() }
            };
            let p = t.at(&addr, a);
            t.click(p);
            t.go("command keyframe.easeBoth");
            t.frames(3);
            assert_eq!(keys(&t)[0].interp, Interp::Bezier, "{what}");
            assert!(arm(&t, "ease0").is_none(), "{what}: the row is low\n{}", t.hl.dump());
            // the rows made high
            let s = t.node(&format!("edit/timeline/keyrows.split.{track}"));
            t.drag(vec2(s.x + 300.0, s.cy()), vec2(0.0, 260.0), "");
            t.frames(3);
            let p = t.at(&addr, a);
            t.click(p);
            let (x, y) = (arm(&t, "ease0").unwrap_or_else(|| panic!("{what}: no handle\n{}", t.hl.dump())), arm(&t, "ease1").unwrap());
            // where the curve says: 0.42 and 0.58 of the way in time, on the heights of their keyframes
            let (from, to) = (t.at(&addr, a), t.at(&addr, b));
            assert!((x.cx() - (from.x + (to.x - from.x) * 0.42)).abs() < 1.5 && (x.cy() - from.y).abs() < 1.5, "{what}: {x:?} from {from:?} to {to:?}");
            assert!((y.cx() - (from.x + (to.x - from.x) * 0.58)).abs() < 1.5 && (y.cy() - to.y).abs() < 1.5, "{what}");
            let (n, before) = (t.steps(), t.json());
            // Escape
            t.press(x.center());
            t.to(vec2(x.cx() + 8.0, x.cy()));
            t.to(vec2(x.cx() + 30.0, x.cy()));
            assert!(keys(&t)[0].ease[0] > 0.43, "{what}: it moves while it is pulled");
            t.go("key escape");
            t.release();
            assert!(t.json() == before && t.steps() == n, "{what}: {:?}", keys(&t)[0]);
            // later in time and half of the way up
            t.drag(arm(&t, "ease0").unwrap().center(), vec2((to.x - from.x) * 0.2, (to.y - from.y) * 0.25), "");
            let one = keys(&t)[0].ease;
            assert!((one[0] - 0.62).abs() < 0.03 && (one[1] - 0.25).abs() < 0.05 && one[2..] == [0.58, 1.0] && t.steps() == n + 1, "{what}: {one:?}");
            assert_eq!(keys(&t).iter().map(|k| (k.t, k.v[0])).collect::<Vec<_>>(), serde_json::from_str::<Project>(&before).map(|p| { let c = p.active().unwrap().clip(clip as Id).unwrap().clone(); if param == "opacity" { c.video.keys(param).unwrap().to_vec() } else { c.audio.keys(param).unwrap().to_vec() } }).unwrap().iter().map(|k| (k.t, k.v[0])).collect::<Vec<_>>(), "{what}: the keyframes stay");
            t.drag(arm(&t, "ease1").unwrap().center(), vec2(-(to.x - from.x) * 0.1, 0.0), "");
            let two = keys(&t)[0].ease;
            assert!(two[..2] == one[..2] && (two[2] - 0.48).abs() < 0.03 && t.steps() == n + 2, "{what}: {two:?}");
            // the handle stands where it was put
            let x = arm(&t, "ease0").unwrap();
            assert!((x.cx() - (from.x + (to.x - from.x) * two[0])).abs() < 1.5 && (x.cy() - (from.y + (to.y - from.y) * two[1])).abs() < 1.5, "{what}");
            t.undo();
            t.undo();
            assert_eq!(t.json(), before, "{what}");
            // free handles have values
            let p = t.at(&addr, a);
            t.click(p);
            t.go("command keyframe.spline");
            t.frames(3);
            let n = t.steps();
            let h = arm(&t, "handle0").unwrap_or_else(|| panic!("{what}: no free handle\n{}", t.hl.dump()));
            assert!(arm(&t, "ease0").is_none());
            let v = keys(&t)[0].h[0][0];
            t.drag(h.center(), vec2(0.0, -16.0), "");
            let k = keys(&t);
            let per = (from.y - to.y).abs() / (k[1].v[0] - k[0].v[0]).abs();
            assert!((k[0].h[0][0] - v - 16.0 / per).abs() < 0.15 / per * 16.0 && t.steps() == n + 1, "{what}: {} from {v}, {per} pt to one", k[0].h[0][0]);
            // another keyframe, and a locked track: none
            t.go("key escape");
            t.click(t.at(&addr, b));
            assert!(arm(&t, "handle0").is_none() && arm(&t, "handle1").is_none(), "{what}");
            let p = t.at(&addr, a);
            t.click(p);
            assert!(arm(&t, "handle0").is_some(), "{what}");
            t.call("track", json!({"op": "set", "track": track, "values": {"locked": true}}));
            t.frames(3);
            assert!(arm(&t, "handle0").is_none(), "{what}: locked");
            t.call("track", json!({"op": "set", "track": track, "values": {"locked": false}}));
            // as it was, for the next one
            let s = t.node(&format!("edit/timeline/keyrows.split.{track}"));
            t.drag(vec2(s.x + 300.0, s.cy()), vec2(0.0, -600.0), "");
        }
    }
}
/// aud-beats: a keyframe lands on a beat of a song that lies under its clip.
#[test]
fn keyframes_land_on_beats() {
    let mut t = T::keyed(SCALES[0]);
    t.open(&[10, 12]);
    let q = t.sh.s.app.engine.doc.snapshot().active_sequence;
    let song = t.sh.s.app.engine.doc.snapshot().active().unwrap().audio.iter().flat_map(|t| &t.clips).next().unwrap().clone();
    t.sh.s.app.engine.doc.edit("beats", "", |p| { p.clip_mut(q, song.id)?.markers = vec![Marker { id: 900, t: f(36) - song.start + song.key_origin, name: "1".into(), note: "beat".into(), ..Default::default() }]; Ok(()) }).unwrap();
    t.sh.s.toggles.snap = true;
    t.sh.s.place_playhead(f(90), false);
    t.frames(2);
    let b = t.at("clip:10.opacity", 48);
    t.carry(b, vec2((-12.0 * PPF) as f32 + 3.0, 0.0), "");
    assert!(t.keys(10, "opacity").contains(&36), "{:?}", t.keys(10, "opacity"));
    t.go("key esc");
    t.release();
    t.carry(b, vec2((-12.0 * PPF) as f32 + 3.0, 0.0), "shift");
    assert!(!t.keys(10, "opacity").contains(&36), "{:?}", t.keys(10, "opacity"));
    t.go("key esc");
    t.release();
}
/// 10: selecting, and the keys of everywhere.
#[test]
fn selection_and_keys() {
    for k in SCALES {
        let mut t = T::keyed(k);
        t.open(&[10, 12]);
        let a = t.at("clip:10.opacity", 24);
        t.click(a);
        assert_eq!(t.sub(), [("clip:10.opacity".to_string(), 24)]);
        assert_eq!((t.sh.s.sel.to_vec(), rate().to_frame_round(t.sh.s.f.t)), (vec![Obj::Clip(10)], 24), "its clip is the target, the playhead on it");
        // ⇧ the range of the row, across clips
        let b = t.at("clip:12.opacity", 120);
        t.go("mods shift");
        t.click(b);
        t.go("mods");
        assert_eq!(t.sub().len(), 3, "{:?}", t.sub());
        assert_eq!(rate().to_frame_round(t.sh.s.f.t), 24, "extending leaves the playhead");
        // ⌘ toggles
        t.go("mods cmd");
        t.click(b);
        t.go("mods");
        assert_eq!(t.sub().len(), 2);
        // rubber band over both rows
        let d = t.rows("V1").unwrap();
        let x0 = t.rect(10).x;
        t.drag(vec2(x0 + 2.0, d.y + 3.0), vec2((60.0 * PPF) as f32, d.h - 8.0), "");
        assert_eq!(t.sub().len(), 3, "{:?}", t.sub());
        let before = t.json();
        t.carry(vec2(x0 + 2.0, d.y + 3.0), vec2(300.0, 10.0), "");
        t.go("key esc");
        t.release();
        assert_eq!(t.json(), before);
        // verbs
        t.click(a);
        t.go("key ]");
        assert_eq!(t.keys(10, "opacity"), [25, 48]);
        t.undo();
        t.click(a);
        t.go("key d");
        assert!(t.seq().clip(10).unwrap().video.keys("opacity").unwrap()[0].off);
        t.undo();
        t.click(a);
        t.go("key backspace");
        assert_eq!(t.keys(10, "opacity"), [48]);
        t.undo();
        t.click(a);
        t.go("key cmd+c");
        t.sh.s.place_playhead(f(80), false);
        t.frames(2);
        t.go("key cmd+v");
        assert_eq!(t.keys(10, "opacity"), [24, 48, 80]);
        t.undo();
        // ⌘A over the drawer: all of it
        t.click(a);
        t.go("key cmd+a");
        assert_eq!(t.sub().len(), 6, "{:?}", t.sub());
        // an empty place of a row: the parameter is the subject
        t.click(vec2(x0 + (70.0 * PPF) as f32, a.y));
        assert_eq!(t.sh.s.sub.to_vec(), [Obj::Param("clip:10.opacity".into())]);
        // ⌥ makes one there
        t.go("mods alt");
        t.click(vec2(x0 + (70.0 * PPF) as f32 + 1.0, a.y));
        t.go("mods");
        assert_eq!(t.keys(10, "opacity"), [24, 48, 70]);
    }
}
/// Several keyframes, of several parameters and clips: a bracket at each end brings them closer together or further apart, as the command does; on frames,
/// on what snaps, in what their clips show. A keyframe beside a bracket is still a keyframe.
#[test]
fn a_selection_is_scaled_by_its_brackets() {
    for k in SCALES {
        let mut t = T::keyed(k);
        t.open(&[10, 12]);
        assert!(!t.hl.dump().contains("keyrows.stretch"), "nothing selected");
        let a = t.at("clip:10.opacity", 24);
        t.click(a);
        assert!(!t.hl.dump().contains("keyrows.stretch"), "one is not scaled");
        t.go("key cmd+a");
        t.frames(3);
        let end = |t: &T, right: bool| t.hl.tree().nodes.iter().find(|n| n.path.ends_with(&format!("keyrows.{}.V1", if right { "stretchRight" } else { "stretchLeft" }))).map(|n| n.rect).unwrap_or_else(|| panic!("{}", t.hl.dump()));
        let (l, r) = (end(&t, false), end(&t, true));
        assert!(l.cx() < a.x && l.cx() > a.x - 14.0 && r.cx() > t.at("clip:12.opacity", 150).x, "at the ends: {l:?} {r:?}");
        let all = |t: &T| {
            let blur = t.seq().clip(12).unwrap().fx[0].params.keys("radius").unwrap().iter().map(|k| rate().to_frame_round(t.seq().clip(12).unwrap().start + k.t)).collect::<Vec<_>>();
            (t.keys(10, "opacity"), t.keys(10, "position"), t.keys(12, "opacity"), blur)
        };
        assert_eq!(all(&t), (vec![24, 48], vec![24], vec![120, 150], vec![130]));
        let place = vec2(r.cx(), r.cy());
        // the end goes 21 frames on: (171 − 24) / (150 − 24) of every distance from 24
        t.gesture("right", place, px(21), "", |t| {
            assert_eq!(all(t), (vec![24, 52], vec![24], vec![136, 171], vec![148]));
            assert_eq!(t.sub().len(), 6, "they stay selected: {:?}", t.sub());
            let c = t.seq().clip(12).unwrap().clone();
            let mut at: Vec<i64> = t.sh.s.sub.iter().filter_map(|o| if let Obj::Key(a, k) = o { (&**a == "clip:12.opacity").then(|| rate().to_frame_round(c.start - c.key_origin + *k)) } else { None }).collect();
            at.sort();
            assert_eq!(at, t.keys(12, "opacity"), "where they came to lie");
        });
        // as the command does
        let keys: Vec<Value> = [("clip:10", "opacity", 24), ("clip:10", "opacity", 48), ("clip:10", "position", 24), ("clip:12", "opacity", 120), ("clip:12", "opacity", 150)].iter().map(|(t, p, at)| json!({"target": t, "param": p, "at": format!("{at}f")})).chain([json!({"target": format!("fx:{}", t.seq().clip(12).unwrap().fx[0].id), "param": "radius", "at": "130f"})]).collect();
        // (an undo leaves what is selected where it was before it)
        t.click(a);
        t.go("key cmd+a");
        t.frames(3);
        t.drag(place, px(21), "");
        let by_hand = t.json();
        t.undo();
        t.call("keyframe", json!({"op": "scale", "edits": keys, "factor": 147.0 / 126.0}));
        assert_eq!(t.json(), by_hand, "the drag is the command");
        t.undo();
        t.click(a);
        t.go("key cmd+a");
        t.frames(3);
        // the left end towards the right one: counted from 150
        let place = end(&t, false).center();
        t.gesture("left", place, px(24), "", |t| {
            let k = (150.0 - 48.0) / (150.0 - 24.0);
            let to = |x: i64| (150.0 + (x - 150) as f64 * k).round() as i64;
            assert_eq!(all(t), (vec![to(24), to(48)], vec![to(24)], vec![to(120), 150], vec![to(130)]));
        });
        // what its clip shows is the end of it: 191 is the last frame of the second clip
        let place = end(&t, true).center();
        t.carry(place, px(200), "");
        t.release();
        assert_eq!((t.keys(12, "opacity").last().copied(), t.keys(10, "opacity")[0]), (Some(191), 24), "{:?}", all(&t));
        t.undo();
        // so close together that two would be one: said, and nothing is changed
        t.click(a);
        t.go("key cmd+a");
        t.frames(3);
        let (before, place) = (t.json(), end(&t, true).center());
        t.carry(place, px(-124), "");
        assert!(t.plate().contains("would be in one place"), "{}", t.plate());
        t.release();
        assert_eq!(t.json(), before);
        // on the playhead where that snaps
        t.click(a);
        t.go("key cmd+a");
        t.sh.s.place_playhead(f(160), false);
        t.sh.s.toggles.snap = true;
        t.frames(3);
        let place = end(&t, true).center();
        t.drag(place, px(9) + vec2(0.5, 0.0), "");
        assert_eq!(t.keys(12, "opacity").last().copied(), Some(160));
        t.undo();
        t.sh.s.toggles.snap = false;
        // a keyframe where the bracket is goes before it
        t.key("clip:12", "opacity", 152, json!(70));
        t.click(a);
        t.go("mods shift");
        let b = t.at("clip:12.opacity", 150);
        t.click(b);
        t.go("mods");
        t.frames(3);
        let n = t.at("clip:12.opacity", 152);
        t.drag(n, px(4), "");
        assert!(t.keys(12, "opacity").contains(&156), "{:?}", t.keys(12, "opacity"));
        t.undo();
        // a locked track has none
        t.click(a);
        t.go("key cmd+a");
        t.call("track", json!({"op": "set", "track": "V1", "values": {"locked": true}}));
        t.frames(3);
        assert!(!t.hl.dump().contains("keyrows.stretch"), "{}", t.hl.dump());
    }
}
/// One parameter alone, in the rows and in the panel, as long as it is wanted; where nothing of it is, everything.
#[test]
fn one_parameter_alone() {
    let mut t = T::keyed(1.0);
    t.open(&[10, 12]);
    let names = t.names("V1");
    assert!(names.len() >= 3, "{names:?}");
    let a = t.at("clip:10.opacity", 24);
    t.click(a);
    t.go("command keyframe.only");
    t.frames(3);
    let shown = t.names("V1");
    assert!(shown.len() == 1 && shown[0].contains("Opacity"), "{shown:?}");
    assert!(t.hl.ui.cmds.is_on("keyframe.only") && t.find("clip:12.opacity", 120).is_some() && t.find("clip:10.position", 24).is_none());
    // its keyframes are what is selected with all
    let a = t.at("clip:10.opacity", 24);
    t.click(a);
    t.go("key cmd+a");
    assert_eq!(t.sub().len(), 4, "{:?}", t.sub());
    // a track that has nothing of it shows what it has
    t.open(&[30]);
    assert!(t.names("A2").iter().any(|n| n.contains("Volume")), "{:?}", t.names("A2"));
    t.go("command keyframe.only");
    t.frames(3);
    assert_eq!(t.names("V1"), names);
    assert!(!t.hl.ui.cmds.is_on("keyframe.only"));
}
/// 11: the header column.
#[test]
fn header_column() {
    for k in SCALES {
        let mut t = T::keyed(k);
        t.open(&[10, 12]);
        let node = |t: &T, what: &str, n: usize| {
            let mut v: Vec<Rect> = t.hl.tree().nodes.iter().filter(|x| x.path.contains("/V1.rows/") && x.path.ends_with(&format!("/{what}"))).map(|x| x.rect).collect();
            v.sort_by(|a, b| a.y.total_cmp(&b.y));
            v[n].center()
        };
        // rows: Position, Opacity, Blur
        t.sh.s.place_playhead(f(30), false);
        t.frames(2);
        let p = node(&t, "key", 1);
        t.click(p);
        assert_eq!(t.keys(10, "opacity"), [24, 30, 48]);
        t.click(p);
        assert_eq!(t.keys(10, "opacity"), [24, 48]);
        // steps, also to the next clip
        let (prev, next) = (node(&t, "prev", 1), node(&t, "next", 1));
        for want in [48, 120, 150] {
            t.click(next);
            assert_eq!(rate().to_frame_round(t.sh.s.f.t), want);
        }
        for want in [120, 48, 24] {
            t.click(prev);
            assert_eq!(rate().to_frame_round(t.sh.s.f.t), want);
        }
        // the name: subject, and the panel shows its curve
        let p = node(&t, "name", 1);
        t.click(p);
        t.frames(3);
        assert_eq!(t.sh.s.sub.to_vec(), [Obj::Param("clip:10.opacity".into())]);
        assert!(t.hl.tree().nodes.iter().any(|n| n.path.contains("keyframes") && n.path.contains("height.clip:10.opacity")), "the curve is open: {:?}", t.hl.tree().nodes.iter().filter(|n| n.path.contains("keyframes") || n.path.contains("height.")).map(|n| n.path.clone()).collect::<Vec<_>>());
        // the value at the playhead
        let v = t.hl.tree().nodes.iter().find(|n| n.path.contains("/V1.rows/") && n.path.ends_with("/name") && n.label == "Opacity").unwrap().value.clone();
        assert!(v.starts_with("80"), "{v}");
        // a keyframe is an object: a double-click opens it, its value for typing (GT-2, I-2), and changes nothing
        let steps = t.steps();
        t.go("dblclick edit/timeline/keys/clip:10.opacity@24");
        t.frames(4);
        assert!(t.hl.ui.editing_text(), "the number is open for typing");
        let v = t.hl.tree().nodes.iter().find(|n| n.path.contains("/V1.rows/") && n.path.ends_with("/name") && n.label == "Opacity").unwrap().value.clone();
        assert!(v.starts_with("80"), "{v}");
        assert_eq!(t.keys(10, "opacity"), [24, 48], "the keyframe stays where it is");
        assert_eq!(t.steps(), steps);
        t.go("key escape");
    }
}
/// 3, 4: what is open stays open, also in what is made from it.
#[test]
fn remembered() {
    let mut t = T::keyed(2.0);
    t.open(&[10]);
    // split: both halves
    t.call("edit", json!({"op": "split", "clips": ["clip:10"], "at": "40f", "linked": false}));
    t.frames(3);
    let right = t.seq().video[0].clips[1].id;
    assert!(t.find("clip:10.opacity", 24).is_some());
    assert!(t.find(&format!("clip:{right}.opacity"), 48).is_some(), "the right half is open too");
    t.undo();
    // a copy
    t.call("edit", json!({"op": "duplicate", "clips": ["clip:10"], "dt": "300f", "linked": false}));
    t.frames(3);
    let copy = t.seq().video[0].clips.iter().find(|c| c.start == f(300)).unwrap().id;
    assert!(t.find(&format!("clip:{copy}.opacity"), 324).is_some());
    t.undo();
    // another timeline and back
    let first = t.seq().id;
    t.call("timeline", json!({"op": "create", "name": "B"}));
    t.frames(4);
    assert!(t.rows("V1").is_none());
    t.call("timeline", json!({"op": "activate", "timeline": format!("timeline:{first}")}));
    t.frames(4);
    t.zoom(PPF, 0);
    assert!(t.rows("V1").is_some(), "open as it was");
    // the last keyframe gone, the row goes
    t.call("keyframe", json!({"op": "clear", "target": "clip:10", "param": "position", "at": "24f"}));
    t.frames(2);
    assert_eq!(t.names("V1"), ["Opacity"]);
}
/// 14: row height, folding.
#[test]
fn heights_and_groups() {
    for k in SCALES {
        let mut t = T::keyed(k);
        t.key("clip:10", "rotation", 30, json!(5));
        t.key("clip:10", "zoom", 30, json!([110, 110]));
        t.open(&[10]);
        let names = t.names("V1");
        assert!(names.len() == 4, "{names:?}");
        // a group of several has a heading
        let g = t.hl.tree().nodes.iter().find(|n| n.path.contains("/V1.rows/") && n.path.contains("/group.")).unwrap().clone();
        let h = t.rows("V1").unwrap().h;
        let c = g.rect.center();
        t.click(c);
        assert_eq!(t.names("V1"), ["Opacity"], "folded");
        assert!(t.rows("V1").unwrap().h < h);
        // the heading stands for the moment: frame 30 of rotation and zoom
        let g = t.hl.tree().nodes.iter().find(|n| n.path.contains("/V1.rows/") && n.path.contains("/group.")).unwrap().rect;
        let x0 = t.rect(10).x;
        t.click(vec2(x0 + (30.0 * PPF) as f32, g.cy()));
        assert_eq!(t.sub().len(), 2, "{:?}", t.sub());
        let n = t.steps();
        t.drag(vec2(x0 + (30.0 * PPF) as f32, g.cy()), px(6), "");
        assert_eq!((t.keys(10, "rotation"), t.keys(10, "zoom"), t.steps()), (vec![36], vec![36], n + 1));
        t.undo();
        t.click(g.center());
        assert_eq!(t.names("V1").len(), 4);
        // the splitter
        let s = t.node("edit/timeline/keyrows.split.V1");
        let d0 = t.rows("V1").unwrap().h;
        t.drag(vec2(s.x + 300.0, s.cy()), vec2(0.0, 40.0), "");
        let d1 = t.rows("V1").unwrap().h;
        assert!(d1 > d0 + 20.0 && d1 < d0 + 60.0, "{d0} {d1}");
        assert_eq!(t.rect(10).h, 56.0, "the strip keeps its height");
        t.drag(vec2(s.x + 300.0, t.node("edit/timeline/keyrows.split.V1").cy()), vec2(0.0, -400.0), "");
        assert!((t.rows("V1").unwrap().h - (4.0 * 22.0 + 18.0)).abs() <= 1.0, "the lowest: {:?}", t.rows("V1"));
    }
}
/// 13: during a drag of the clip they go along.
#[test]
fn rows_follow_their_clip() {
    let mut t = T::keyed(2.0);
    t.open(&[10, 12]);
    let r = t.rect(12);
    // ripple trim of the clip before: each frame of the drag
    let e = t.rect(10);
    let len = t.seq().clip(10).unwrap().dur;
    t.press(vec2(e.r() - 6.0, e.y + 6.0));
    for i in 1..=6 {
        t.to(vec2(e.r() - 6.0 - 4.0 * 4.0 * i as f32, e.y + 6.0));
        assert!(t.seq().clip(10).unwrap().dur < len, "step {i}: something is trimmed");
        for fr in t.keys(12, "opacity") {
            assert!(t.find("clip:12.opacity", fr).is_some(), "step {i}");
        }
        for fr in t.keys(10, "opacity").into_iter().filter(|k| *k < rate().to_frame_round(t.seq().clip(10).unwrap().end())) {
            assert!(t.find("clip:10.opacity", fr).is_some(), "step {i}: {fr}");
        }
    }
    t.go("key esc");
    t.release();
    // slip: they stay on their content
    t.call("trim", json!({"op": "slip", "clip": "clip:12", "delta": "10f"}));
    t.frames(2);
    for fr in t.keys(12, "opacity") {
        assert!(t.find("clip:12.opacity", fr).is_some() || !(96..192).contains(&fr));
    }
    t.undo();
    // moved by hand
    let was = t.keys(12, "opacity");
    t.drag(vec2(r.x + r.w * 0.3, r.y + r.h * 0.62), px(120), "");
    assert_ne!(t.keys(12, "opacity"), was, "it was moved");
    for fr in t.keys(12, "opacity") {
        assert!(t.find("clip:12.opacity", fr).is_some(), "{fr}");
    }
}
/// 15: a locked track is only read.
#[test]
fn locked_tracks() {
    let mut t = T::keyed(2.0);
    t.open(&[10]);
    t.call("track", json!({"op": "set", "track": "V1", "values": {"locked": true}}));
    t.frames(2);
    let before = t.json();
    let a = t.at("clip:10.opacity", 24);
    t.carry(a, px(10), "");
    assert!(t.plate().contains("locked"), "{}", t.plate());
    t.release();
    assert_eq!(t.json(), before);
}
/// A drop over a drawer lands on its track, not on a new one.
#[test]
fn audio_page_and_light() {
    let mut t = T::keyed(1.0);
    t.sh.s.page = Page::Audio;
    t.frames(4);
    t.zoom(PPF, 0);
    let path = t.hl.tree().nodes.iter().find(|n| n.path.ends_with("timeline/tracks/clip.30")).map(|n| n.rect).expect("the timeline is on Audio");
    t.click(vec2(path.x + 100.0, path.y + path.h * 0.8));
    t.go("key alt+k");
    t.frames(3);
    assert_eq!(t.names("A2"), ["Volume"]);
}

/// ↑ ↓ go from keyframe to keyframe of the parameter and bring the playhead.
#[test]
fn arrows() {
    let mut t = T::keyed(2.0);
    t.open(&[10]);
    let a = t.at("clip:10.opacity", 24);
    t.click(a);
    t.go("key down");
    assert_eq!((t.sub(), rate().to_frame_round(t.sh.s.f.t)), (vec![("clip:10.opacity".to_string(), 48)], 48));
    t.go("key up");
    assert_eq!((t.sub(), rate().to_frame_round(t.sh.s.f.t)), (vec![("clip:10.opacity".to_string(), 24)], 24));
}
/// Keyframes inside a compound are rows of its own timeline; there they move as anywhere.
#[test]
fn nested() {
    let mut t = T::keyed(2.0);
    let c = t.call("compound", json!({"op": "create", "clips": ["clip:12"], "name": "N"}));
    let id = pn_commands::id_of(&c["clip"]).unwrap();
    let inner = t.seq().clip(id).unwrap().sequence;
    t.key(&format!("clip:{id}"), "opacity", 110, json!(40));
    t.open(&[id]);
    assert_eq!(t.names("V1"), ["Opacity"]);
    let a = t.at(&format!("clip:{id}.opacity"), 110);
    t.gesture("outside", a, px(5), "", |t| assert_eq!(t.keys(id, "opacity"), [115]));
    t.call("timeline", json!({"op": "activate", "timeline": format!("timeline:{inner}")}));
    t.frames(4);
    t.zoom(PPF, 0);
    assert!(t.rows("V1").is_none(), "each timeline has its own");
    let q = t.seq();
    let i = q.video[0].clips[0].id;
    t.open(&[i]);
    assert_eq!(t.names("V1"), ["Opacity", "Gaussian Blur · Radius"]);
    let k = t.keys(i, "opacity");
    let a = t.at(&format!("clip:{i}.opacity"), k[0]);
    // (a short timeline cannot be zoomed out further than it is long)
    let five = vec2((5.0 * t.sh.s.tl.scale / rate().fps()) as f32, 0.0);
    t.gesture("inside", a, five, "", |t| assert_eq!(t.keys(i, "opacity")[0], k[0] + 5));
}
/// 5 000 clips on four tracks, five animated parameters with four keyframes each, all rows open.
fn large() -> Project {
    let mut p = project();
    p.next_id = 100_000;
    let sid = p.active_sequence;
    let d = schemas::clip_video();
    let s = p.seq_mut(sid).unwrap();
    let mut id = 10_000;
    s.video = (0..4)
        .map(|k| {
            let clips = (0..1250)
                .map(|n| {
                    id += 1;
                    let mut c = Clip::clone(&clip(id, 0, 7, n * 50, 48, 100));
                    for param in ["opacity", "position", "zoom", "rotation", "crop"] {
                        for t in [4, 16, 28, 40] {
                            c.video.add_key(d, param, Keyframe::vec(f(t), [t as f32, t as f32 * 0.5, 1.0, 1.0])).unwrap();
                        }
                    }
                    Arc::new(c)
                })
                .collect();
            track(100 + k, TrackKind::Video, clips)
        })
        .collect();
    s.audio.clear();
    s.markers.clear();
    p
}
impl T {
    /// The timeline panel alone: median of frames that all differ in ms (the cheapest would be one that repeats the last), and what it draws;
    /// unrecorded, as for a person.
    fn cost(&mut self, mut each: impl FnMut(&mut T, usize)) -> (f64, usize) {
        let mut v = vec![];
        for k in 0..44 {
            each(self, k);
            let T { sh, hl, .. } = self;
            hl.step(1.0 / 60.0, &mut |ui: &mut Ui| {
                ui.set_recording(false);
                sh.s.begin_frame();
                let r = ui.screen();
                sh.panels.timeline.ui(ui, &mut sh.s, rect(r.x, r.y + 500.0, r.w, r.h - 500.0));
                sh.s.end_frame();
            });
            // the first ones fill caches
            if k >= 4 {
                v.push(hl.cpu_ms);
            }
        }
        v.sort_by(f64::total_cmp);
        (v[v.len() / 2], self.hl.ui.draw.stats().0)
    }
}
struct Cost {
    name: String,
    closed: (f64, usize),
    open: (f64, usize),
}
fn measure(print: bool) -> Vec<Cost> {
    // so high that the strips of all tracks stay on screen when the drawers open: what is compared is the rows
    let mut t = T::sized(large(), 2.0, 3000.0);
    let strips = |t: &T| (0..4).filter(|k| t.hl.tree().nodes.iter().any(|n| n.path.ends_with(&format!("timeline/V{}/header", k + 1)))).count();
    assert_eq!(strips(&t), 4);
    let run = |t: &mut T| -> Vec<(String, (f64, usize))> {
        let mut v = vec![];
        for (zoom, ppf) in [("fit", 0.001), ("far", 0.3), ("near", 4.0)] {
            t.zoom(ppf, 1000);
            v.push((format!("{zoom} at rest"), t.cost(|_, _| ())));
            v.push((format!("{zoom} playhead moves"), t.cost(|t, k| t.sh.s.playback().seek(f(1101 + k as i64), false))));
            v.push((format!("{zoom} scrolls"), t.cost(|t, k| t.sh.s.tl.origin = f(1007 + 7 * k as i64))));
        }
        // what the prepared stretches do not help with
        t.zoom(0.001, 1000);
        let fit = t.sh.s.tl.scale;
        v.push(("fit zooms".into(), t.cost(|t, k| t.sh.s.tl.scale = fit * (1.0 + 0.12 * (k % 12) as f64))));
        t.zoom(0.001, 1000);
        // (not clip 30: the last case edits it)
        let one = t.seq().video[0].clips[60].clone();
        t.sh.s.sub.set(vec![Obj::Key(format!("clip:{}.opacity", one.id).into(), f(16))]);
        v.push(("fit one key selected".into(), t.cost(|t, k| t.sh.s.playback().seek(f(1101 + k as i64), false))));
        assert_eq!(t.sh.s.sub.iter().count(), 1, "the measurement is of one selected keyframe");
        let all: Vec<Obj> = t.seq().video[0].clips.iter().flat_map(|c| ["opacity", "position", "zoom", "rotation", "crop"].map(|p| (c.id, p))).flat_map(|(c, p)| [4, 16, 28, 40].map(|k| Obj::Key(format!("clip:{c}.{p}").into(), f(k)))).collect();
        t.sh.s.sub.set(all);
        v.push(("fit 25000 keys selected".into(), t.cost(|t, k| t.sh.s.playback().seek(f(1101 + k as i64), false))));
        assert_eq!(t.sh.s.sub.iter().count(), 25000, "the measurement is of 25000 selected keyframes");
        t.sh.s.sub.clear();
        t.zoom(4.0, 1000);
        let id = t.seq().video[0].clips[30].id;
        let sid = t.seq().id;
        v.push((
            "near project changes".into(),
            t.cost(|t, k| {
                t.sh.s.app.engine.doc.edit("x", "", |p| p.clip_mut(sid, id)?.video.set_keys(schemas::clip_video(), "opacity", vec![Keyframe::new(f(1 + k as i64), 50.0)])).unwrap();
            }),
        ));
        v
    };
    let closed = run(&mut t);
    t.hl.ui.set_recording(true);
    t.frames(2);
    t.sh.s.sel.set((0..4).map(|k| Obj::Track(100 + k)).collect::<Vec<_>>());
    t.sh.s.sel.lead = Some(Obj::Track(100));
    t.frames(2);
    t.go("key alt+k");
    // they are there
    t.zoom(4.0, 1000);
    let there = t.hl.tree().nodes.iter().filter(|n| n.path.contains("/keys/")).count();
    assert!(there > 400, "{there} keyframes on screen, rows {:?}", t.rows("V1"));
    assert_eq!(strips(&t), 4, "the strips are pushed out of the panel: nothing to compare");
    assert!((1..=4).all(|k| t.rows(&format!("V{k}")).is_some_and(|r| r.h > 120.0)), "all drawers are on screen");
    let open = run(&mut t);
    let out: Vec<Cost> = closed.into_iter().zip(open).map(|((name, closed), (_, open))| Cost { name, closed, open }).collect();
    for c in &out {
        if print {
            println!("{:<24} closed {:6.2} ms {:6} drawn, open {:6.2} ms {:6} drawn, rows {:+6.2} ms", c.name, c.closed.0, c.closed.1, c.open.0, c.open.1, c.open.0 - c.closed.0);
        }
    }
    // a selected keyframe is drawn while it is measured
    let drawn = |name: &str| out.iter().find(|c| c.name == name).unwrap().open.1;
    assert!(drawn("fit one key selected") > drawn("fit playhead moves"), "{} {}", drawn("fit one key selected"), drawn("fit playhead moves"));
    // what is measured is the rows: they are drawn
    for c in out.iter().filter(|c| c.name.starts_with("near")) {
        assert!(c.open.1 > c.closed.1 + 400, "{}: {} closed, {} open", c.name, c.closed.1, c.open.1);
    }
    out
}
/// 16: how many clips painting looks at per frame, counted (a busy machine does not matter). Number of clips on screen decides it, not the number in
/// the timeline: at fit 25 000 stretches of a clip are there, of which none is wide enough to be seen by itself.
#[cfg(debug_assertions)]
#[test]
fn painting_looks_at_what_is_seen() {
    use pn_views::timeline::keyrows::visited;
    let mut t = T::sized(large(), 2.0, 3000.0);
    t.sh.s.sel.set((0..4).map(|k| Obj::Track(100 + k)).collect::<Vec<_>>());
    t.sh.s.sel.lead = Some(Obj::Track(100));
    t.frames(2);
    t.go("key alt+k");
    let id = t.seq().video[0].clips[60].id;
    // (frames that settle: the stretches are made)
    let per_frame = |t: &mut T, sub: Vec<Obj>| {
        t.sh.s.sub.set(sub);
        t.frames(4);
        let n = visited();
        t.hl.ui.set_recording(false);
        for i in 0..4 {
            t.sh.s.playback().seek(f(1101 + i), false);
            let T { sh, hl, .. } = t;
            hl.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
        let n = (visited() - n) / 4;
        t.hl.ui.set_recording(true);
        n
    };
    // 25 000 parameters with keyframes: 20 rows of 1250, a clip every 50 frames. A clip that is seen is looked at for its extent, for its
    // keyframes and for the heading of its group; a thin one (fit) for none of them
    let width = t.rows("V1").expect("open").w as f64;
    for (zoom, ppf) in [("fit", 0.001), ("far", 0.3), ("near", 4.0)] {
        t.zoom(ppf, 1000);
        let px = t.sh.s.tl.scale / rate().fps();
        let seen = if 48.0 * px < 4.0 { 0.0 } else { width / px / 50.0 + 2.0 };
        let limit = (seen * 20.0 * 3.0) as usize + 20;
        let n = per_frame(&mut t, vec![]);
        println!("{zoom}: {n} clips looked at, at most {limit}");
        assert!(n <= limit, "{zoom}: {n} of {limit}");
    }
    // a selected keyframe is looked up, not searched for
    t.zoom(0.001, 1000);
    let n = per_frame(&mut t, vec![Obj::Key(format!("clip:{id}.opacity").into(), f(16))]);
    assert!(n < 250, "one selected: {n}");
}
#[test]
fn many_rows_are_drawn() {
    measure(false);
}
#[test]
#[ignore = "a measurement"]
fn cost_of_rows() {
    measure(true);
}

/// Prepared stretches leave nothing out: in thin clips selected keyframes are still drawn. The timeline alone is counted: other panels answer to a
/// selection as well.
#[test]
fn selected_keyframes_in_thin_clips_are_drawn() {
    let mut t = T::sized(large(), 2.0, 3000.0);
    t.sh.s.sel.set((0..4).map(|k| Obj::Track(100 + k)).collect::<Vec<_>>());
    t.sh.s.sel.lead = Some(Obj::Track(100));
    t.frames(2);
    t.go("key alt+k");
    t.zoom(0.001, 1000);
    let ids: Vec<Id> = t.seq().video[0].clips.iter().map(|c| c.id).collect();
    let drawn = |t: &mut T, keys: Vec<(usize, i64)>| {
        let n = keys.len();
        t.sh.s.sub.set(keys.into_iter().map(|(i, at)| Obj::Key(format!("clip:{}.opacity", ids[i]).into(), f(at))).collect::<Vec<_>>());
        for _ in 0..3 {
            let T { sh, hl, .. } = t;
            hl.step(1.0 / 60.0, &mut |ui: &mut Ui| {
                ui.set_recording(false);
                sh.s.begin_frame();
                let r = ui.screen();
                sh.panels.timeline.ui(ui, &mut sh.s, rect(r.x, r.y + 500.0, r.w, r.h - 500.0));
                sh.s.end_frame();
            });
        }
        assert_eq!(t.sh.s.sub.iter().count(), n, "the selection is kept");
        t.hl.ui.draw.stats().0
    };
    let none = drawn(&mut t, vec![]);
    for i in [0, 1, 29, 30, 31, 200, 700, 1249] {
        for at in [4, 16, 28, 40] {
            let n = drawn(&mut t, vec![(i, at)]);
            assert!(n > none, "clip {i} key {at}: {none} without it, {n} with it");
        }
    }
    // ten that are far apart
    let ten = drawn(&mut t, (0..10).map(|i| (i * 100, 16)).collect());
    assert!(ten >= none + 10, "{none} {ten}");
    assert_eq!(drawn(&mut t, vec![]), none);
}

/// A text that was drawn reads as the value that is there: all components, or one by its name, each rounded to the digits it shows. A number that was cut
/// (by dots, digits or a truncated decimal) does not.
fn reads(text: &str, truth: &[f64]) -> std::result::Result<(), String> {
    let mut tokens: Vec<&str> = text.split(' ').filter(|s| !s.is_empty()).collect();
    let mut of: Vec<f64> = truth.to_vec();
    if let Some(i) = tokens.first().and_then(|x| ["X", "Y", "Z", "W"].iter().position(|n| n == x).or(["L", "R", "T", "B"].iter().position(|n| n == x))) {
        tokens.remove(0);
        of = vec![*truth.get(i).ok_or("a component that is not there")?];
    }
    if tokens.len() != of.len() {
        return Err(format!("'{text}': {} numbers for {of:?}", tokens.len()));
    }
    for (s, v) in tokens.iter().zip(&of) {
        let n: f64 = s.replace('\u{2212}', "-").parse().map_err(|_| format!("'{s}' in '{text}' is no number"))?;
        let digits = s.split_once('.').map_or(0, |x| x.1.len());
        let half = 0.5 * 10f64.powi(-(digits as i32));
        if (n - v).abs() > half + 2e-3 {
            return Err(format!("'{s}' in '{text}' is not {v}"));
        }
    }
    Ok(())
}
#[test]
fn reading_numbers() {
    let t = [-1234.5, 987.65];
    for ok in ["\u{2212}1234.5 987.65", "\u{2212}1234.5 987.7", "\u{2212}1235 988", "\u{2212}1234 988", "X \u{2212}1235", "Y 988"] {
        assert_eq!(reads(ok, &t), Ok(()), "{ok}");
    }
    for cut in ["\u{2212}1234.5 9…", "\u{2212}12… 988", "\u{2212}123 988", "\u{2212}1234.5 98", "\u{2212}1234.5", "X \u{2212}12…", "\u{2212}1234.5 987", "1234.5 987.7", "X 988", "\u{2212}1234.4 988", ""] {
        assert!(reads(cut, &t).is_err(), "{cut}");
    }
}
/// Numbers of the rows are whole, names give way: what is drawn is read and compared with the values, in both languages, at the widths a header can
/// have, at 1x and 2x, with more contrast too.
#[test]
fn numbers_are_never_cut() {
    let names = [("Position", "位置"), ("Zoom", "缩放"), ("Rotation", "旋转"), ("Opacity", "不透明度"), ("Crop", "裁切")];
    // (none of them half way: cutting decimals off is not rounding)
    let truth: [&[f64]; 5] = [&[-1234.7, 987.65], &[100.7, 130.8], &[-123.7], &[33.8], &[1.7, 2.6, 3.7, 4.8]];
    for lang in [Lang::En, Lang::Zh] {
        for (w, h) in [(1280.0, 800.0), (1728.0, 1117.0), (2560.0, 1440.0)] {
            for headers in [120.0f32, 172.0, 224.0] {
                for (scale, contrast) in [(1.0, false), (2.0, true)] {
                    let at = format!("{lang:?} {w} headers {headers} {scale}x");
                    let mut t = T::told(project(), scale, h, lang);
                    t.hl.resize(w, h, scale);
                    t.hl.ui.persist.set("timeline/headers", format!("{headers}"));
                    t.sh.s.prefs.contrast = contrast as u8;
                    t.frames(4);
                    t.zoom(PPF, 0);
                    for (param, v) in [("position", json!([-1234.7, 987.65])), ("zoom", json!([1.007, 1.308])), ("rotation", json!(-123.7)), ("opacity", json!(33.8)), ("crop", json!([1.7, 2.6, 3.7, 4.8]))] {
                        t.key("clip:10", param, 24, v.clone());
                        t.key("clip:10", param, 60, v);
                    }
                    t.open(&[10]);
                    t.sh.s.place_playhead(f(40), false);
                    t.frames(4);
                    let rows: Vec<(String, Rect)> = t.hl.tree().nodes.iter().filter(|n| n.path.contains("/V1.rows/") && n.path.ends_with("/name")).map(|n| (n.label.clone(), n.rect)).collect();
                    let keys: Vec<Rect> = t.hl.tree().nodes.iter().filter(|n| n.path.contains("/V1.rows/") && ["/key", "/prev", "/next"].iter().any(|e| n.path.ends_with(e))).map(|n| n.rect).collect();
                    let T { sh, hl, .. } = &mut t;
                    let drawn = hl.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui));
                    let mut read = 0;
                    for (k, name) in names.iter().enumerate() {
                        let name = if lang == Lang::Zh { name.1 } else { name.0 };
                        let row = rows.iter().find(|r| r.0 == name).unwrap_or_else(|| panic!("{at}: no row {name} in {rows:?}")).1;
                        let here: Vec<_> = drawn.iter().filter(|d| d.rect.x < headers && d.rect.cy() >= row.y && d.rect.cy() < row.b()).collect();
                        // the name, whole or with dots but never gone, and one number
                        let is_name = |s: &str| !s.trim_end_matches('…').trim().is_empty() && name.starts_with(s.trim_end_matches('…').trim());
                        assert_eq!(here.iter().filter(|d| is_name(&d.text) && d.visible.w > 4.0).count(), 1, "{at} {name}: the name is gone: {here:?}");
                        let numbers: Vec<_> = here.iter().filter(|d| !is_name(&d.text)).collect();
                        assert_eq!(numbers.len(), 1, "{at} {name}: {here:?}");
                        let n = numbers[0];
                        reads(&n.text, truth[k]).unwrap_or_else(|e| panic!("{at} {name}: {e}"));
                        assert!(n.visible.w >= n.rect.w - 0.5 && n.visible.h >= n.rect.h - 1.0, "{at} {name}: cut off {n:?}");
                        for o in here.iter().filter(|o| o.text != n.text) {
                            assert!(o.rect.r() <= n.rect.x + 0.5, "{at} {name}: '{}' lies under the number {n:?}", o.text);
                        }
                        for b in keys.iter().filter(|b| b.cy() >= row.y && b.cy() < row.b()) {
                            assert!(n.rect.r() <= b.x + 0.5, "{at} {name}: the number lies under a button {n:?} {b:?}");
                        }
                        read += 1;
                    }
                    assert_eq!(read, 5, "{at}");
                    // and what the audit says of hit areas here (it looks at both languages itself)
                    if (w, scale, lang) != (1280.0, 2.0, Lang::En) {
                        continue;
                    }
                    let bad: Vec<String> = hl.consistency_audit(&mut |ui: &mut Ui| sh.ui(ui)).iter().filter(|v| v.path.contains("V1.rows")).map(|v| v.to_string()).collect();
                    assert!(bad.is_empty(), "{at}: {bad:#?}");
                }
            }
        }
    }
}
/// A drawer leaves at least two lanes in view in a short window, its rows are lower there, and what does not fit is scrolled; in a high one nothing of it.
#[test]
fn a_drawer_leaves_two_lanes() {
    // (below the smallest window of the specification the two rows and the heading of the drawer win over the last points of the strip)
    for (h, whole) in [(1117.0, 55.0), (800.0, 55.0), (720.0, 55.0), (640.0, 50.0)] {
        let mut t = T::sized(project(), 2.0, h);
        for (param, v) in [("opacity", json!(50)), ("position", json!([5, 5])), ("zoom", json!([1.1, 1.1])), ("rotation", json!(3)), ("anchor", json!([1, 1])), ("crop", json!([1, 0, 0, 0]))] {
            t.key("clip:10", param, 24, v);
        }
        t.open(&[10]);
        let d = t.rows("V1").expect("open");
        // strips of two tracks stand whole in view: that of the clip and the next one of the other half
        let strip = t.rect(10);
        let panel = t.node("edit/timeline/panel");
        assert!(strip.h >= whole && strip.y >= panel.y && strip.b() <= panel.b() + 1.0, "{h}: the strip is whole: {strip:?} in {panel:?}");
        assert!(d.y >= strip.b() - 1.0, "{h}: the drawer is under its strip");
        let a1 = t.rect(11);
        assert!(a1.h >= whole && a1.b() <= panel.b() + 1.0, "{h}: a lane of the other half is whole in view: {a1:?} in {panel:?}");
        println!("{h}: drawer {d:?} strip {strip:?} A1 {a1:?}");
        if d.h < 120.0 {
            // it scrolls over its rows
            let first = t.names("V1");
            let c = d.center();
            let _ = c;
            t.go("scroll edit/timeline/keyrows.V1 0 -60");
            t.frames(3);
            assert_ne!(t.names("V1"), first, "{h}: rows were scrolled");
            t.go("scroll edit/timeline/keyrows.V1 0 400");
            t.frames(3);
            assert_eq!(t.names("V1"), first, "{h}: and back");
        }
    }
}
/// Rows of clips that have no keyframes of a parameter: their extent is there, different from that of a clip that has them.
#[test]
fn rows_without_keyframes() {
    for k in SCALES {
        let mut t = T::keyed(k);
        t.open(&[10, 12]);
        t.sh.s.place_playhead(f(0), false);
        t.frames(3);
        let T { hl, .. } = &mut t;
        let (w, _) = hl.pixel_size();
        let px = hl.pixels().unwrap();
        let at = |p: Vec2| {
            let (x, y) = ((p.x * k) as usize, (p.y * k) as usize);
            let i = (y * w as usize + x) * 4;
            (px[i] as i32 + px[i + 1] as i32 + px[i + 2] as i32) / 3
        };
        let d = t.rows("V1").unwrap();
        // row 0 is Position: clip 10 has keyframes, clip 12 has none; row 1 is Opacity: both
        let r0 = vec2(0.0, d.y + 12.0);
        let x = |c: Id, f: f32| t.rect(c).x + t.rect(c).w * f;
        let (keyed, none, gap) = (at(vec2(x(10, 0.9), r0.y - 6.0)), at(vec2(x(12, 0.9), r0.y - 6.0)), at(vec2(x(14, 0.5), r0.y - 6.0)));
        println!("{k}: keyed {keyed}, without {none}, outside of open clips {gap}");
        assert!(keyed > none && none > gap, "{k}: {keyed} {none} {gap}");
    }
}

/// At the default width of the header an ordinary pair of values is shown whole: X and Y, not one of them.
#[test]
fn both_components_are_seen() {
    for (w, h) in [(1280.0, 800.0), (1728.0, 1117.0), (2560.0, 1440.0)] {
        for lang in [Lang::En, Lang::Zh] {
            let mut t = T::told(project(), 2.0, h, lang);
            t.hl.resize(w, h, 2.0);
            t.frames(4);
            t.zoom(PPF, 0);
            t.key("clip:10", "position", 24, json!([200, -80]));
            t.key("clip:10", "zoom", 24, json!([1.2, 1.5]));
            t.open(&[10]);
            t.sh.s.place_playhead(f(24), false);
            t.frames(3);
            let shown: Vec<String> = t.hl.tree().nodes.iter().filter(|n| n.path.contains("/V1.rows/") && n.path.ends_with("/name")).map(|n| n.value.clone()).collect();
            let named = t.names("V1");
            assert_eq!(named.iter().any(|n| n == "位置"), lang == Lang::Zh, "the language is the one that is tested: {named:?}");
            assert!(shown.iter().any(|v| v == "200 \u{2212}80"), "{w} {lang:?}: {shown:?}");
            // unlinked scale the same
            assert!(shown.iter().any(|v| matches!(v.as_str(), "120 150" | "120.0 150.0")), "{w} {lang:?}: {shown:?}");
        }
    }
}

// ---- a drawer that does not hold all its rows
impl T {
    /// A window so short that the drawer of clip 10 scrolls.
    fn short() -> T {
        // (one lane in each half: what does not fit are the rows of the drawer)
        let mut p = project();
        let id = p.active_sequence;
        let q = p.seq_mut(id).unwrap();
        q.video.truncate(1);
        q.audio.truncate(1);
        let mut t = T::sized(p, 2.0, 720.0);
        for (param, v) in [("opacity", json!(50)), ("position", json!([5, 5])), ("zoom", json!([1.1, 1.1])), ("rotation", json!(3)), ("anchor", json!([1, 1])), ("crop", json!([1, 0, 0, 0]))] {
            t.key("clip:10", param, 24, v);
        }
        t.open(&[10]);
        t
    }
    fn bar(&self, track: &str) -> Option<(Rect, String)> {
        let end = format!("timeline/keyrows.scroll.{track}/sy");
        self.hl.tree().nodes.iter().find(|n| n.path.ends_with(&end)).map(|n| (n.rect, n.value.clone()))
    }
    /// The row of a parameter, when it is whole in its drawer.
    fn whole(&self, track: &str, name: &str) -> bool {
        let d = self.rows(track).unwrap();
        let part = format!("/{track}.rows/");
        self.hl.tree().nodes.iter().any(|n| n.path.contains(&part) && n.path.ends_with("/name") && n.label == name && n.rect.y >= d.y - 0.6 && n.rect.b() <= d.b() + 0.6)
    }
}
/// C-18: a thumb wherever the content overflows, none where it does not.
#[test]
fn a_scrolled_drawer_has_a_scrollbar() {
    let mut t = T::short();
    let d = t.rows("V1").unwrap();
    let (bar, at) = t.bar("V1").expect("a scrollbar");
    assert_eq!(at, "0 %");
    assert!(bar.y >= d.y && bar.b() <= d.b() && bar.r() <= d.r(), "in its drawer: {bar:?} in {d:?}");
    assert!(t.half_bar(true).is_none(), "its half does not scroll");
    let first = t.names("V1");
    assert!(t.whole("V1", &first[0]));
    // the thumb
    t.drag(vec2(bar.cx(), bar.y + 10.0), vec2(0.0, 200.0), "");
    assert_eq!(t.bar("V1").unwrap().1, "100 %");
    assert_ne!(t.names("V1"), first);
    let last = t.names("V1").last().unwrap().clone();
    assert!(t.whole("V1", &last), "{last} is at the end");
    assert!(t.sub().is_empty() && t.sh.s.sel.to_vec().contains(&Obj::Clip(10)), "the bar is no row: nothing was chosen");
    // a press in the track pages
    t.click(vec2(bar.cx(), bar.y + 2.0));
    assert_ne!(t.bar("V1").unwrap().1, "100 %");
    // the wheel moves the thumb
    t.go("scroll edit/timeline/keyrows.V1 0 -900");
    t.frames(20);
    assert_eq!(t.bar("V1").unwrap().1, "100 %");
    let half = t.sh.s.tl.scroll_video;
    t.go("scroll edit/timeline/keyrows.V1 0 900");
    t.frames(20);
    assert_eq!((t.bar("V1").unwrap().1.as_str(), t.sh.s.tl.scroll_video), ("0 %", half), "the drawer takes it, the half stays");
    // all rows in view: no bar
    let mut t = T::keyed(2.0);
    t.open(&[10]);
    assert!(t.bar("V1").is_none());
}
/// As in other lists: what is chosen elsewhere comes into view once, with the least movement; scrolling by hand is not undone; a press moves nothing.
#[test]
fn a_scrolled_drawer_follows_what_is_chosen() {
    let mut t = T::short();
    let all: Vec<String> = {
        let mut v = t.names("V1");
        t.go("scroll edit/timeline/keyrows.V1 0 -900");
        t.frames(20);
        v.extend(t.names("V1").into_iter().filter(|n| !v.contains(n)).collect::<Vec<_>>());
        t.go("scroll edit/timeline/keyrows.V1 0 900");
        t.frames(20);
        v
    };
    assert_eq!(all.len(), 6, "{all:?}");
    let addr = |n: &str| format!("clip:10.{}", match n { "Position" => "position", "Zoom" => "zoom", "Rotation" => "rotation", "Opacity" => "opacity", "Crop" => "crop", _ => "anchor" });
    let (top, end) = (all[0].clone(), all[5].clone());
    assert!(!t.whole("V1", &end));
    // a parameter that is chosen in the Inspector or by keys
    t.sh.s.choose(&addr(&end));
    t.frames(40);
    assert!(t.whole("V1", &end), "{end} of {all:?}: {:?}", t.names("V1"));
    assert!(!t.whole("V1", &top));
    // the least movement: its lower edge at the lower edge of the drawer
    assert_eq!(t.bar("V1").unwrap().1, "100 %");
    // by hand: it stays where the hand put it, as long as the same is chosen
    t.go("scroll edit/timeline/keyrows.V1 0 900");
    t.frames(40);
    assert!(t.whole("V1", &top) && !t.whole("V1", &end), "scrolling by hand is not undone");
    // a keyframe of it: another choice, the same row
    let k = t.seq().clip(10).unwrap().video.keys(addr(&end).rsplit('.').next().unwrap()).unwrap()[0].t;
    t.sh.s.sub.set(vec![Obj::Key(addr(&end).into(), k)]);
    t.sh.s.sub.lead = Some(Obj::Key(addr(&end).into(), k));
    t.frames(40);
    assert!(t.whole("V1", &end), "a chosen keyframe brings its row");
    // what is in view already moves nothing
    let seen = t.names("V1");
    let before = t.bar("V1").unwrap().1;
    t.sh.s.choose(&addr(&all[4]));
    t.frames(40);
    if seen.contains(&all[4]) && t.whole("V1", &all[4]) {
        assert_eq!(t.bar("V1").unwrap().1, before);
    }
    // a press on a row that is half in view: the rows do not slip away under the pointer
    let mut pressed = 0;
    for by in [5, 9, 13, 17] {
        t.go("scroll edit/timeline/keyrows.V1 0 900");
        t.frames(20);
        t.go(&format!("scroll edit/timeline/keyrows.V1 0 -{by}"));
        t.frames(20);
        let d = t.rows("V1").unwrap();
        // (the last five points of a drawer are its splitter)
        let cut = t.hl.tree().nodes.iter().find(|n| n.path.contains("/V1.rows/") && n.path.ends_with("/name") && n.rect.y + 4.0 < d.b() - 6.0 && n.rect.b() > d.b() + 2.0).map(|n| (n.label.clone(), n.rect));
        let Some((name, row)) = cut else { continue };
        t.sh.s.sub.clear();
        t.frames(3);
        let y = t.bar("V1").unwrap().1;
        let x = t.rect(10).x + (70.0 * PPF) as f32;
        t.click(vec2(x, row.y + 4.0));
        assert_eq!(t.sh.s.sub.lead, Some(Obj::Param(addr(&name).into())), "{name} was chosen by the press");
        t.frames(40);
        assert_eq!(t.bar("V1").unwrap().1, y, "{name}: after a press");
        pressed += 1;
    }
    assert!(pressed > 0, "a row that is half in view was pressed");
}
/// The menu shows whether the rows of what the command acts on are open.
#[test]
fn the_menu_is_checked() {
    let mut t = T::keyed(2.0);
    let on = |t: &T| t.hl.ui.cmds.is_on("keyframe.rows");
    let pick = |t: &mut T, v: Vec<Obj>| {
        t.sh.s.sel.set(v.clone());
        t.sh.s.sel.lead = v.last().cloned();
        t.sh.s.hold();
        t.frames(3);
    };
    pick(&mut t, vec![Obj::Clip(10)]);
    assert!(!on(&t));
    t.go("key alt+k");
    t.frames(2);
    assert!(on(&t), "its rows are open");
    pick(&mut t, vec![Obj::Clip(12)]);
    assert!(!on(&t), "of another clip they are not");
    pick(&mut t, vec![Obj::Clip(10), Obj::Clip(12)]);
    assert!(!on(&t), "of two, one is open: the command opens the other");
    pick(&mut t, vec![Obj::Clip(10), Obj::Clip(14)]);
    assert!(on(&t), "a clip without keyframes does not count, as for the command");
    pick(&mut t, vec![Obj::Clip(14)]);
    assert!(!on(&t));
    pick(&mut t, vec![Obj::Track(1)]);
    assert!(!on(&t), "not all clips of the track");
    t.go("key alt+k");
    t.frames(2);
    assert!(on(&t));
    t.go("key alt+k");
    t.frames(2);
    assert!(!on(&t));
    // nothing selected: the clip under the playhead
    t.sh.s.sel.clear();
    t.sh.s.held = false;
    t.sh.s.place_playhead(f(160), false);
    t.frames(3);
    assert!(!on(&t));
    t.go("key alt+k");
    t.frames(2);
    assert!(on(&t) && t.rows("V1").is_some());
    t.sh.s.place_playhead(f(30), false);
    t.frames(3);
    assert!(!on(&t), "another clip under the playhead");
    // where there is no timeline
    t.sh.s.place_playhead(f(160), false);
    t.frames(2);
    t.sh.s.page = Page::Deliver;
    t.frames(4);
    if !pn_views::layout::shown(&t.hl.ui, Page::Deliver, pn_views::layout::PanelId::Timeline) {
        assert!(!on(&t));
    }
}
/// Its state is worked out when something changes, not per clip and frame.
#[cfg(debug_assertions)]
#[test]
fn the_check_mark_costs_no_searches() {
    let mut t = T::sized(large(), 2.0, 1117.0);
    let every: Vec<Obj> = t.seq().tracks().flat_map(|k| k.clips.iter()).map(|c| Obj::Clip(c.id)).collect();
    let n = every.len() as f64;
    t.sh.s.sel.set(every);
    t.sh.s.hold();
    t.frames(4);
    let (sid, id) = (t.seq().id, t.seq().video[0].clips[30].id);
    let mut k = 0;
    let mut passes = |t: &mut T, edit: bool| {
        (0..3)
            .map(|_| {
                if edit {
                    k += 1;
                    t.sh.s.app.engine.doc.edit("x", "", |p| p.clip_mut(sid, id)?.video.set_f(schemas::clip_video(), "rotation", k as f32)).unwrap();
                }
                let a = pn_model::model::searched();
                let T { sh, hl, .. } = t;
                hl.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
                (pn_model::model::searched() - a) as f64 / n
            })
            .fold(f64::MAX, f64::min)
    };
    for edit in [false, true] {
        let p = passes(&mut t, edit);
        println!("5000 selected, {}: {p:.1} passes", if edit { "after an edit" } else { "at rest" });
        assert!(p < 60.0, "{p}");
    }
}

// ---- the badge
impl T {
    /// Where the badge of a clip is, by clicking: it opens the rows of its track. They are closed again.
    fn find_badge(&mut self, clip: Id, track: &str) -> Option<Vec2> {
        let r = self.rect(clip);
        let open = self.rows(track).is_some();
        for i in 0..((r.w - 8.0) / 2.0) as i32 {
            let r = self.rect(clip);
            let p = vec2(r.r() - 3.0 - i as f32 * 2.0, r.y + 8.0);
            let sel = self.sh.s.sel.to_vec();
            self.click(p);
            if self.rows(track).is_some() != open {
                assert_eq!(self.sh.s.sel.to_vec(), sel, "the badge selects nothing");
                let r = self.rect(clip);
                let q = vec2(p.x, r.y + 8.0);
                self.click(q);
                assert_eq!(self.rows(track).is_some(), open, "and closes again");
                return Some(p);
            }
        }
        None
    }
}
/// On clips of about 90 points the badge is there, in the languages and on clips that also have effects; it is as wide as a target has to be (G-74).
#[test]
fn badge_on_short_clips() {
    for k in SCALES {
        for wide in [72.0, 80.0, 90.0, 100.0, 140.0] {
            let mut t = T::keyed(k);
            t.zoom(wide / 96.0, 0);
            let p = t.find_badge(10, "V1");
            if wide >= 80.0 {
                assert!(p.is_some(), "{wide} pt at {k}x: no badge");
            }
            // clip 12 has an effect too
            if wide >= 90.0 {
                assert!(t.find_badge(12, "V1").is_some(), "{wide} pt at {k}x, with an effect: no badge");
            }
            // 22 points answer, as far as the clip goes (in height it is the strip)
            let Some(p) = p else { continue };
            let r = t.rect(10);
            let mut n = 0;
            let mut x = r.x + 2.0;
            while x < r.r() - 1.0 {
                let open = t.rows("V1").is_some();
                let y = t.rect(10).y + 8.0;
                t.click(vec2(x, y));
                if t.rows("V1").is_some() != open {
                    n += 1;
                    let y = t.rect(10).y + 8.0;
                    t.click(vec2(x, y));
                }
                x += 1.0;
            }
            assert!(n >= 21, "{wide} pt at {k}x: {n} points wide around {p:?} in {r:?}");
        }
    }
}
/// The badge is a button for a click; a drag that begins on it does what it does on the clip: the edge under it trims, its body moves.
#[test]
fn the_badge_does_not_hold_the_edge() {
    for k in SCALES {
        let mut t = T::keyed(k);
        let r = t.rect(10);
        let len = t.seq().clip(10).unwrap().dur;
        assert!(t.find_badge(10, "V1").is_some());
        // the edge: the last points of the strip
        t.gesture("trim from the badge", vec2(r.r() - 6.0, r.y + 8.0), px(-12), "", |t| assert_eq!(t.seq().clip(10).unwrap().dur, len - f(12)));
        // left of the trim zone, on the badge: the clip moves
        let start = t.seq().clip(10).unwrap().start;
        let mid = vec2(r.r() - 13.0, r.y + 8.0);
        let n = t.rows("V1").is_some();
        t.drag(mid, px(400), "");
        assert_eq!(t.rows("V1").is_some(), n, "a drag is no click");
        assert_ne!(t.seq().clip(10).unwrap().start, start, "the clip was moved");
        t.undo();
        // the click after it is a click
        let other = |t: &mut T, what: &str| {
            t.sh.s.sel.clear();
            t.frames(2);
            // (an edit point is chosen by the release, a clip by the press already)
            let r = t.rect(14);
            t.click(vec2(r.r() - 5.0, r.y + r.h * 0.62));
            assert!(matches!(t.sh.s.sel.to_vec()[..], [Obj::Cut(14, _)]), "the click after {what}: {:?}", t.sh.s.sel.to_vec());
        };
        other(&mut t, "a drag from the badge");
        // an abandoned press (released elsewhere) does nothing
        let before = t.json();
        let n = t.rows("V1").is_some();
        t.press(vec2(r.r() - 9.0, r.y + 8.0));
        t.go("key esc");
        t.release();
        assert_eq!(t.json(), before);
        other(&mut t, "Esc on the badge");
        if t.rows("V1").is_some() != n {
            t.go("click edit/timeline/V1/keyrows");
            t.frames(2);
        }
        // pressed on the badge, and something else takes the pointer before it is released
        t.press(vec2(r.r() - 9.0, r.y + 8.0));
        t.hl.ui.release();
        t.frames(1);
        t.release();
        other(&mut t, "an interrupted press");
    }
}

// ---- what is drawn (appearance round 3)
/// The text that is drawn in the name column of a row: what it is called, from the left, and its value.
impl T {
    fn drawn(&mut self) -> Vec<pn_ui::core::audit::Drawn> {
        let T { sh, hl, .. } = self;
        hl.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui))
    }
    /// Label (as it is told) and what is drawn left of the value, joined.
    fn named_rows(&mut self, track: &str) -> Vec<(String, Rect, String)> {
        let part = format!("/{track}.rows/");
        let rows: Vec<(String, Rect, String)> = self.hl.tree().nodes.iter().filter(|n| n.path.contains(&part) && n.path.ends_with("/name")).map(|n| (n.label.clone(), n.rect, n.value.clone())).collect();
        let drawn = self.drawn();
        rows.into_iter()
            .map(|(label, r, value)| {
                let mut v: Vec<_> = drawn.iter().filter(|d| d.rect.x < r.x + 320.0 && d.rect.x >= r.x && d.rect.cy() >= r.y && d.rect.cy() < r.b() && d.text != value && d.visible.w > 2.0).collect();
                v.sort_by(|a, b| a.rect.x.total_cmp(&b.rect.x));
                // (clips to the right of the header have names too)
                let v: Vec<String> = v.into_iter().filter(|d| d.rect.r() <= r.r() + 2.0).map(|d| d.text.clone()).collect();
                (label, r, v.join(" "))
            })
            .collect()
    }
    /// A clip with an effect twice, two nodes with the same parameter, and a window.
    fn graded(scale: f32, height: f32, lang: Lang) -> T {
        let mut t = T::told(project(), scale, height, lang);
        for (k, v) in [(24, 8.0), (60, 2.0)] {
            t.key("clip:10", "opacity", k, json!(v));
        }
        for (i, name) in ["gaussian_blur", "gaussian_blur", "sharpen"].into_iter().enumerate() {
            t.call("fx", json!({"op": "add", "target": "clip:10", "type": name}));
            let e = t.seq().clip(10).unwrap().fx[i].clone();
            let p = schemas::video_fx(&e.kind).unwrap().defs.iter().find(|d| d.ty.comps() == 1 && !d.ty.discrete()).unwrap().id;
            t.key(&format!("fx:{}", e.id), p, 30, json!(1.0));
            t.key(&format!("fx:{}", e.id), p, 50, json!(2.0));
        }
        let mut nodes = vec![];
        for name in ["天空 Sky and clouds", "Skin tones of the face"] {
            let o = t.call("grade_node", json!({"op": "add", "clip": "clip:10"}));
            let n = o["node"].as_u64().unwrap();
            t.call("grade_node", json!({"op": "set", "node": format!("node:10/{n}"), "values": {"label": name}}));
            t.key(&format!("node:10/{n}"), "exposure", 30, json!(0.3));
            t.key(&format!("node:10/{n}"), "exposure", 60, json!(-0.468));
            nodes.push(n);
        }
        t.call("grade_node", json!({"op": "window_add", "node": format!("node:10/{}", nodes[1]), "shape": "circle"}));
        let w = t.seq().clip(10).unwrap().grade.clone().unwrap().nodes.iter().find(|n| n.id == nodes[1]).unwrap().windows[0].id;
        let p = schemas::window().defs.iter().find(|d| d.ty.comps() == 2).unwrap().id;
        t.key(&format!("window:{w}"), p, 30, json!([54.2, 35.0]));
        t.key(&format!("window:{w}"), p, 60, json!([10.0, 20.0]));
        t.open(&[10]);
        t.sh.s.place_playhead(f(40), false);
        t.frames(4);
        t
    }
}
/// Every row says which parameter it is; the node, window or effect gives way (the tooltip and the node of the tree have both); no two rows read alike.
#[test]
fn rows_say_their_parameter() {
    for lang in [Lang::En, Lang::Zh] {
        for (w, h, headers) in [(1280.0, 1000.0, 152.0f32), (1728.0, 1117.0, 173.0), (2560.0, 1440.0, 224.0), (1728.0, 1117.0, 320.0)] {
            let mut t = T::graded(2.0, h, lang);
            t.hl.resize(w, h, 2.0);
            t.hl.ui.persist.set("timeline/headers", format!("{headers}"));
            t.frames(4);
            let at = format!("{lang:?} {w} headers {headers}");
            let rows = t.named_rows("V1");
            assert!(rows.len() >= 7, "{at}: {rows:?}");
            let mut seen: Vec<String> = vec![];
            for (label, _, drawn) in &rows {
                // the parameter is what follows the last point of the label
                let param = label.rsplit(" · ").next().unwrap();
                assert!(drawn.contains(param), "{at}: '{drawn}' does not say '{param}' ({label}); {:?}", t.hl.tree().nodes.iter().filter(|n| n.path.contains("/V1.rows/") && n.path.ends_with("/name")).map(|n| (n.label.clone(), n.value.clone(), n.rect.w)).collect::<Vec<_>>());
                assert!(!seen.contains(drawn), "{at}: '{drawn}' twice: {rows:?}");
                seen.push(drawn.clone());
            }
            // what was left out is told under the pointer
            let (label, r, _) = rows.iter().find(|x| x.0.matches(" · ").count() >= 1).unwrap().clone();
            t.to(vec2(r.x + 30.0, r.cy()));
            t.frames(60);
            let tip = t.hl.tree().nodes.iter().any(|n| n.label.contains(&label)) && t.drawn().iter().any(|d| d.text.contains(label.split(" · ").next().unwrap().rsplit(' ').next().unwrap()));
            assert!(tip && t.hl.ui.hint().contains(&label), "{at}: {label}: {}", t.hl.ui.hint());
        }
    }
}
/// The number of keyframes that were trimmed away stands where nothing else is; where it does not fit it is told, not drawn.
#[test]
fn counts_stand_free() {
    let (mut shown, mut left_out) = (0, 0);
    for k in SCALES {
        for free in [2i64, 4, 5, 6, 7, 8, 10, 14, 20] {
            for tail in [false, true] {
                let mut t = T::told(project(), k, 1117.0, Lang::En);
                // one keyframe that is trimmed away by 20 frames and one `free` frames inside of the clip
                let (gone, next) = if tail { (80, 75 - free) } else { (10, 20 + free) };
                t.key("clip:10", "opacity", gone, json!(80));
                t.key("clip:10", "opacity", next, json!(20));
                t.call("trim", json!({"op": "resize", "clip": "clip:10", "edge": if tail { "tail" } else { "head" }, "delta": if tail { "-20f" } else { "20f" }, "linked": false}));
                t.open(&[10]);
                let at = format!("{k}x, {} frames, {}", free, if tail { "tail" } else { "head" });
                let mark = t.at("clip:10.opacity", next);
                let clip = t.rect(10);
                let row = t.rows("V1").unwrap();
                let count: Vec<_> = t.drawn().into_iter().filter(|d| d.text == "1" && d.rect.cy() >= row.y && d.rect.cy() < row.b() && d.rect.x > clip.x - 2.0 && d.rect.r() < clip.r() + 2.0).collect();
                let gap = if tail { clip.r() - mark.x } else { mark.x - clip.x };
                // (the sign is a chevron beside the number: 4 points to the edge, 7 to the number)
                for c in &count {
                    let sign = if tail { rect(c.rect.x, c.rect.y, c.rect.w + 12.0, c.rect.h) } else { rect(c.rect.x - 6.0, c.rect.y, c.rect.w + 6.0, c.rect.h) };
                    let m = rect(mark.x - 4.5, mark.y - 4.5, 9.0, 9.0);
                    assert!(!sign.overlaps(&m), "{at}: '1' at {:?} lies on the keyframe at {mark:?}", c.rect);
                }
                if gap >= 30.0 {
                    assert_eq!(count.len(), 1, "{at}: room for the count, gap {gap}");
                    shown += 1;
                }
                if gap < 20.0 {
                    assert!(count.is_empty(), "{at}: no room, gap {gap}");
                    left_out += 1;
                }
                // it is told in every case
                let p = vec2(clip.cx(), t.rows("V1").unwrap().cy());
                t.to(p);
                t.frames(3);
                let want = if tail { "1 after the end" } else { "1 before the start" };
                assert!(t.hl.ui.hint().contains(want), "{at}: {}", t.hl.ui.hint());
            }
        }
    }
    assert!(shown > 4 && left_out > 4, "{shown} {left_out}");
}
/// Flat parts of curves are whole device pixels, one point high, 3:1 on their ground, and do not leave their clip.
#[test]
fn curves_lie_on_the_grid() {
    let mut worst = f32::MAX;
    for k in [1.0f32, 1.5, 2.0] {
        for row_h in [22.0f32, 24.0, 25.0, 27.0, 31.0, 48.0] {
            for param in ["opacity", "position", "zoom", "crop"] {
                let mut t = T::told(project(), k, 1117.0, Lang::En);
                // clip 14 is followed by a gap
                let (a, b) = match param {
                    "opacity" => (json!(80), json!(20)),
                    "position" => (json!([0, 40]), json!([60, -50])),
                    "zoom" => (json!([1.0, 1.0]), json!([1.4, 1.4])),
                    _ => (json!([0, 1300, 2600, 4000]), json!([4000, 2600, 0, 1300])),
                };
                t.key("clip:14", param, 215, a);
                t.key("clip:14", param, 265, b);
                t.open(&[14]);
                let h0 = t.rows("V1").unwrap().h;
                let n = t.steps();
                t.drag(vec2(700.0, t.node("edit/timeline/keyrows.split.V1").cy()), vec2(0.0, row_h - h0), "");
                assert_eq!(t.steps(), n);
                t.to(vec2(4.0, 400.0));
                t.frames(2);
                let row = t.rows("V1").unwrap();
                let clip = t.rect(14);
                let (w, h) = t.hl.pixel_size();
                let px = t.hl.pixels().unwrap();
                let at = |x: f32, y: usize| {
                    let i = (y * w as usize + (x * k) as usize) * 4;
                    [px[i], px[i + 1], px[i + 2]]
                };
                let lum = |c: [u8; 3]| {
                    let f = |v: u8| { let v = v as f32 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } };
                    0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
                };
                let contrast = |a: [u8; 3], b: [u8; 3]| { let (x, y) = (lum(a).max(lum(b)), lum(a).min(lum(b))); (x + 0.05) / (y + 0.05) };
                let what = format!("{k}x row {row_h} {param}");
                let (y0, y1) = ((row.y * k).round() as usize + 1, ((row.b() * k).round() as usize).min(h as usize) - 2);
                // left of the first and right of the last keyframe the values hold
                for x in [clip.x + 20.0, clip.r() - 20.0] {
                    let ground = at(x, y0 + 1);
                    let rows: Vec<usize> = (y0..y1).filter(|y| at(x, *y).iter().zip(ground).any(|(a, b)| a.abs_diff(b) > 3)).collect();
                    assert!(!rows.is_empty(), "{what}: no curve at {x}");
                    // stretches of neighbouring rows, each of one colour and one point high
                    let mut i = 0;
                    while i < rows.len() {
                        let c = at(x, rows[i]);
                        let mut j = i + 1;
                        while j < rows.len() && rows[j] == rows[j - 1] + 1 && at(x, rows[j]) == c {
                            j += 1;
                        }
                        let thick = (j - i) as f32;
                        assert!(thick >= k.round().max(1.0), "{what}: a line of {thick} rows, {c:?} on {ground:?} at x {x}: {:?}", rows.iter().map(|y| at(x, *y)).collect::<Vec<_>>());
                        let r = contrast(c, ground);
                        worst = worst.min(r);
                        assert!(r >= 3.0, "{what}: {r:.2}:1, {c:?} on {ground:?}");
                        i = j;
                    }
                }
                // nothing of it stands outside of the clip
                let out = [clip.r() + 1.5 / k, clip.r() + 2.5 / k];
                for x in out {
                    let ground = at(x + 8.0, y0 + 1);
                    let bad: Vec<_> = (y0..y1).filter(|y| at(x, *y).iter().zip(ground).any(|(a, b)| a.abs_diff(b) > 6)).collect();
                    assert!(bad.is_empty(), "{what}: the curve leaves the clip at {x} (ends at {}): {bad:?}", clip.r());
                }
            }
        }
    }
    println!("lowest contrast of a flat curve: {worst:.2}");
}

// ---- values are pulled (G-12, G-20; interaction round 3, P1)
impl T {
    /// Keyframes of a parameter: frame on the timeline and the first component.
    fn vals(&self, c: Id, param: &str) -> Vec<(i64, [f32; 4])> {
        let s = self.seq();
        let c = s.clip(c).unwrap().clone();
        let set = if c.audio.animated(param) { &c.audio } else { &c.video };
        set.keys(param).map(|k| k.iter().map(|k| (rate().to_frame_round(c.start - c.key_origin + k.t), k.v)).collect()).unwrap_or_default()
    }
    /// The rows of a drawer with one row, `h` points high.
    fn high(&mut self, h: f32) {
        let d = self.rows("V1").unwrap().h;
        let y = self.node("edit/timeline/keyrows.split.V1").cy();
        self.drag(vec2(760.0, y), vec2(0.0, h - d), "");
        self.to(vec2(700.0, 200.0));
        self.frames(2);
    }
    /// The graph of opacity of clip 10 in the Keyframes panel, at its frame and value: opacity is 80 at 24 and 20 at 48 (range 11 to 89).
    fn graph(&mut self) -> Rect {
        self.open(&[10]);
        self.go("click edit/timeline/V1.rows/clip_video.composite.opacity/name");
        self.frames(6);
        self.hl.tree().nodes.iter().find(|n| n.path.ends_with("rows/line.clip:10.opacity")).map(|n| n.rect).unwrap_or_else(|| {
            // (no line is under the pointer yet: the graph is known by its lane)
            let l = self.hl.tree().nodes.iter().find(|n| n.path.contains("keyframes") && n.path.ends_with("clip:10.opacity@24")).expect("the lane").rect;
            let w = self.hl.tree().nodes.iter().find(|n| n.path.contains("keyframes/body/keys") && n.path.ends_with("/keys")).map(|n| n.rect).unwrap();
            rect(w.x + 136.0, l.y + 22.0, w.w - 136.0, 96.0)
        })
    }
    /// A point of the graph.
    fn gat(&self, g: Rect, frame: i64, v: f32) -> Vec2 {
        // two keys say where the frames lie
        let x = |fr: i64| self.hl.tree().nodes.iter().find(|n| n.path.contains("keyframes") && n.path.ends_with(&format!("clip:10.opacity@{fr}"))).map(|n| n.rect.cx());
        let (a, b) = (x(24).expect("24"), x(48).expect("48"));
        let px = a + (frame - 24) as f32 * (b - a) / 24.0;
        vec2(px, g.b() - 8.0 - (v - 11.0) / 78.0 * 80.0)
    }
}
/// kg/pull, kg/alt, kg/lane: the curve of the graph is pulled by its line; a click is no edit; ⌥-click sets a keyframe on it, beside it and in the lane.
#[test]
fn the_graph_is_pulled_by_its_line() {
    for k in SCALES {
        let mut t = T::told(project(), k, 1117.0, Lang::En);
        t.key("clip:10", "opacity", 24, json!(80));
        t.key("clip:10", "opacity", 48, json!(20));
        let g = t.graph();
        let mid = t.gat(g, 36, 50.0);
        // the line is under the pointer
        t.to(mid);
        t.frames(3);
        assert!(t.hl.tree().nodes.iter().any(|n| n.path.ends_with("line.clip:10.opacity")), "the line is there to be pulled");
        assert!(t.hl.ui.hint().contains("pull"), "{}", t.hl.ui.hint());
        // pulled up: a keyframe at 36 that is higher, the others stay
        t.gesture("pull", mid, vec2(0.0, -25.0), "", |t| {
            let v = t.vals(10, "opacity");
            assert_eq!(v.iter().map(|x| x.0).collect::<Vec<_>>(), [24, 36, 48]);
            assert!(v[1].1[0] > 65.0 && v[1].1[0] < 90.0, "{v:?}");
            assert_eq!((v[0].1[0], v[2].1[0]), (80.0, 20.0));
            assert_eq!(t.sub(), [("clip:10.opacity".to_string(), 36)], "it is selected");
        });
        // a click changes nothing and chooses the parameter
        let (before, n) = (t.json(), t.steps());
        t.click(mid);
        assert_eq!((t.json() == before, t.steps()), (true, n), "a click on the line is no edit");
        assert_eq!(t.sh.s.sub.lead, Some(Obj::Param("clip:10.opacity".into())));
        // ⌥-click: on the line, beside it and in the lane
        for (what, p) in [("on the line", mid), ("above it", mid - vec2(0.0, 30.0)), ("in the lane", vec2(mid.x, g.y - 11.0))] {
            t.to(p);
            t.frames(2);
            t.go("mods alt");
            t.click(p);
            t.go("mods");
            let v = t.vals(10, "opacity");
            assert_eq!(v.iter().map(|x| x.0).collect::<Vec<_>>(), [24, 36, 48], "⌥-click {what}");
            if what != "above it" {
                assert!((v[1].1[0] - 50.0).abs() < 3.0, "⌥-click {what}: the value of the line, {v:?}");
            } else {
                assert!(v[1].1[0] > 60.0, "⌥-click {what}: the value under the pointer, {v:?}");
            }
            assert_eq!(t.steps(), n + 1);
            t.undo();
            assert_eq!(t.json(), before);
        }
        // an ⌥-pull: from the line as without, from the canvas with the value where it was pressed
        for (what, p, d, want) in [("from the line", mid, vec2(0.0, -20.0), 50.0 + 20.0), ("from the canvas", t.gat(g, 36, 80.0), vec2(0.0, 10.0), 80.0 - 10.0)] {
            t.alt_drag(p, d);
            let v = t.vals(10, "opacity");
            assert_eq!((v.iter().map(|x| x.0).collect::<Vec<_>>(), t.steps()), (vec![24, 36, 48], n + 1), "⌥-pull {what}");
            assert!((v[1].1[0] - want).abs() < 4.0, "⌥-pull {what}: {v:?}, {want}");
            t.undo();
            assert_eq!(t.json(), before);
        }
        // a locked track says so and nothing changes
        t.call("track", json!({"op": "set", "track": "V1", "values": {"locked": true}}));
        t.frames(2);
        let before = t.json();
        t.carry(mid, vec2(0.0, -25.0), "");
        assert!(t.plate().to_lowercase().contains("lock"), "what is said at the hand: '{}' ({})", t.plate(), t.hl.ui.hint());
        t.release();
        assert_eq!(t.json(), before);
    }
}
/// How a hand goes from one place to another: in one event with the press, in one, in two, or in steps of so many points.
#[derive(Clone, Copy, Debug)]
enum Hand {
    AtOnce,
    Events(usize),
    Steps(f32),
}
const HANDS: [Hand; 7] = [Hand::AtOnce, Hand::Events(1), Hand::Events(2), Hand::Steps(2.0), Hand::Steps(8.0), Hand::Steps(30.0), Hand::Steps(100.0)];
impl T {
    /// Pressed at a place and carried, without the release; what `seen` says after every event.
    fn hand<V>(&mut self, a: Vec2, d: Vec2, hand: Hand, seen: impl Fn(&T) -> V) -> Vec<(Vec2, V)> {
        let n = match hand {
            Hand::AtOnce | Hand::Events(1) => 1,
            Hand::Events(n) => n,
            Hand::Steps(s) => (d.len() / s).ceil().max(1.0) as usize,
        };
        self.to(a);
        self.frames(2);
        let mut out = vec![];
        if let Hand::AtOnce = hand {
            let T { sh, hl, .. } = self;
            hl.event(pn_ui::core::Event::MouseDown { pos: a, button: pn_ui::core::MouseButton::Left, clicks: 1 });
            hl.event(pn_ui::core::Event::MouseMove { pos: a + d, delta: d });
            hl.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        } else {
            self.press(a);
        }
        for i in 1..=n {
            if !matches!(hand, Hand::AtOnce) {
                let to = match hand {
                    Hand::Steps(s) if i < n => a + d * (s * i as f32 / d.len()),
                    _ => a + d * (i as f32 / n as f32),
                };
                self.to(to);
            }
            out.push((self.hl.ui.input.mouse - a, seen(self)));
        }
        out
    }
}
/// R1: a quick pull does what a slow one does, on the line and on a keyframe, upright, level and diagonal: the scale of the graph stands still.
#[test]
fn the_graph_follows_a_quick_hand() {
    let mut t = T::told(project(), 2.0, 1117.0, Lang::En);
    t.key("clip:10", "opacity", 24, json!(60));
    t.key("clip:10", "opacity", 48, json!(40));
    let g = t.graph();
    // 60 to 40 with 15 % of it above and below over 80 points
    let per_pt = 26.0 / 80.0;
    let x = |t: &T, fr: i64| t.hl.tree().nodes.iter().find(|n| n.path.contains("keyframes") && n.path.ends_with(&format!("clip:10.opacity@{fr}"))).map(|n| n.rect.cx()).unwrap();
    let (xa, xb) = (x(&t, 24), x(&t, 48));
    let ppf = (xb - xa) / 24.0;
    let y = |v: f32| g.b() - 8.0 - (v - 37.0) / per_pt;
    let (before, n) = (t.json(), t.steps());
    let keys = |t: &T| t.vals(10, "opacity").iter().map(|x| (x.0, x.1[0])).collect::<Vec<_>>();
    for (what, at, from, frame, line) in [
        ("the line", vec2(xa + 12.0 * ppf, y(50.0)), 50.0f32, 36i64, true),
        ("the first keyframe", vec2(xa, y(60.0)), 60.0, 24, false),
        ("the last keyframe", vec2(xb, y(40.0)), 40.0, 48, false),
    ] {
        for d in [vec2(0.0, -9.0), vec2(0.0, -25.0), vec2(0.0, 25.0), vec2(0.0, -50.0), vec2(0.0, 100.0), vec2((4.0 * ppf).round(), -(4.0 * ppf).round()), vec2((5.0 * ppf).round(), 40.0)] {
            let mut first: Option<String> = None;
            for hand in HANDS {
                let name = format!("{what}, {d:?}, {hand:?}");
                let seen = t.hand(at, d, hand, keys);
                // all the way, not only at its end
                for (h, k) in &seen {
                    if h.y.abs() < 4.0 || h.x.abs() > 1.0 && h.x.abs() < 13.0 {
                        continue;
                    }
                    let want = (from - h.y * per_pt).clamp(0.0, 100.0);
                    let to = frame + (h.x / ppf).round() as i64;
                    let got = k.iter().find(|x| x.0 == to);
                    assert!(got.is_some_and(|x| (x.1 - want).abs() < 4.5 * per_pt), "{name}: at {h:?} {k:?}, not {to} {want}");
                    assert_eq!(k.len(), if line { 3 } else { 2 }, "{name}: {k:?}");
                }
                t.release();
                assert_eq!(t.steps(), n + 1, "{name}: one step");
                let (now, end) = (t.json(), keys(&t));
                assert_eq!(*first.get_or_insert(now.clone()), now, "{name}: {end:?}, another end than the first hand's");
                t.undo();
                assert_eq!(t.json(), before, "{name}");
                // nothing is left of it after Esc
                t.hand(at, d, hand, |_| ());
                t.go("key esc");
                t.release();
                assert_eq!((t.json() == before, t.steps()), (true, n), "{name}: Esc");
            }
        }
    }
}
/// The first movement decides between time and value, and is kept until the hand is 12 points off it (G-20); Esc leaves nothing, ⌥ copies.
#[test]
fn the_graph_keeps_an_axis() {
    let mut t = T::told(project(), 2.0, 1117.0, Lang::En);
    t.key("clip:10", "opacity", 24, json!(80));
    t.key("clip:10", "opacity", 48, json!(20));
    let g = t.graph();
    let a = t.gat(g, 24, 80.0);
    let ppf = (t.gat(g, 48, 20.0).x - a.x) as f64 / 24.0;
    let dx = |n: i64| (n as f64 * ppf) as f32;
    // level: time alone; a wobble of less than 12 points does not count (20 frames are some 34 points here)
    assert!(dx(20) > 24.0, "{}", dx(20));
    t.gesture("level", a, vec2(dx(20), 10.0), "", |t| {
        let v = t.vals(10, "opacity");
        assert_eq!(v.iter().map(|x| (x.0, x.1[0])).collect::<Vec<_>>(), [(44, 80.0), (48, 20.0)], "time alone");
    });
    t.gesture("upright", a, vec2(8.0, 22.0), "", |t| {
        let v = t.vals(10, "opacity");
        assert!(v.iter().any(|x| x.0 == 24 && x.1[0] < 79.0), "value alone: {v:?}");
        assert!(!v.iter().any(|x| x.0 != 24 && x.0 != 48), "{v:?}");
    });
    // the kept axis is drawn while it is kept
    t.press(a);
    t.to(a + vec2(6.0, 1.0));
    t.to(a + vec2(12.0, 3.0));
    t.frames(2);
    let kept = |t: &T| t.hl.tree().nodes.iter().find(|n| n.path.contains("kept.clip:10.opacity")).map(|n| (n.value.clone(), n.rect));
    let (what, line) = kept(&t).expect("the axis that is kept is shown");
    assert_eq!(what, "level");
    assert!(line.w > 100.0 && line.h < 2.0 && (line.y - a.y).abs() < 3.0, "a thin line through it: {line:?} {a:?}");
    t.to(a + vec2(14.0, 30.0));
    t.frames(2);
    assert_eq!(kept(&t), None, "free: nothing is kept");
    t.go("key esc");
    t.release();
    // a diagonal becomes free past 12 points: time and value both
    t.gesture("diagonal", a, vec2(dx(14), 34.0), "", |t| {
        let v = t.vals(10, "opacity");
        assert!(v.iter().any(|x| x.0 != 24 && x.0 != 48 && x.1[0] < 79.0), "{v:?}");
    });
    // ⌥ copies
    t.gesture("copy", a, vec2(dx(14), 2.0), "alt", |t| assert_eq!(t.vals(10, "opacity").len(), 3));
}
/// kr/tallkeyv, kr/tallline: rows of 40 points and more edit values; a low row moves in time only.
#[test]
fn tall_rows_edit_values() {
    for k in SCALES {
        let mut t = T::told(project(), k, 1117.0, Lang::En);
        t.key("clip:10", "opacity", 24, json!(80));
        t.key("clip:10", "opacity", 48, json!(20));
        t.open(&[10]);
        t.high(64.0);
        assert_eq!(t.rows("V1").unwrap().h, 64.0);
        let a = t.at("clip:10.opacity", 24);
        let b = t.at("clip:10.opacity", 48);
        assert!(b.y > a.y + 30.0, "keyframes stand at their values: {a:?} {b:?}");
        // a key: value alone, time alone, both
        t.gesture("upright", a, vec2(0.0, 20.0), "", |t| {
            let v = t.vals(10, "opacity");
            assert!(v[0].0 == 24 && v[0].1[0] < 70.0 && v[1].1[0] == 20.0, "{v:?}");
        });
        t.gesture("level", a, px(8), "", |t| assert_eq!(t.vals(10, "opacity").iter().map(|x| (x.0, x.1[0])).collect::<Vec<_>>(), [(32, 80.0), (48, 20.0)]));
        t.gesture("level with a wobble", a, px(8) + vec2(0.0, 9.0), "", |t| assert_eq!(t.vals(10, "opacity")[0].1[0], 80.0));
        t.gesture("diagonal", a, px(8) + vec2(0.0, 30.0), "", |t| {
            let v = t.vals(10, "opacity");
            assert!(v[0].0 != 24 && v[0].1[0] < 70.0, "{v:?}");
        });
        t.gesture("copy", a, px(6), "alt", |t| assert_eq!(t.vals(10, "opacity").iter().map(|x| x.0).collect::<Vec<_>>(), [24, 30, 48]));
        // ⇧: careful and on one axis (G-21), also here
        t.gesture("careful", a, vec2(2.0, 40.0), "shift", |t| {
            let v = t.vals(10, "opacity");
            assert!(v[0].0 == 24 && v[0].1[0] < 80.0 && v[0].1[0] > 71.0, "a tenth, the value alone: {v:?}");
        });
        // it is drawn while it is kept
        t.press(a);
        t.to(a + vec2(2.0, 6.0));
        t.to(a + vec2(3.0, 14.0));
        t.frames(2);
        let kept = t.hl.tree().nodes.iter().find(|n| n.path.ends_with("keyrows.kept")).map(|n| (n.value.clone(), n.rect));
        assert_eq!(kept.as_ref().map(|k| k.0.as_str()), Some("upright"), "the axis is drawn");
        assert!((kept.unwrap().1.x - a.x).abs() < 1.5);
        t.go("key esc");
        t.release();
        // the line: a keyframe comes out of it, at that time, and is carried
        let mid = vec2((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
        t.gesture("line", mid, vec2(0.0, -20.0), "", |t| {
            let v = t.vals(10, "opacity");
            assert_eq!(v.iter().map(|x| x.0).collect::<Vec<_>>(), [24, 36, 48]);
            assert!(v[1].1[0] > 60.0 && (v[0].1[0], v[2].1[0]) == (80.0, 20.0), "{v:?}");
        });
        t.gesture("line, along", mid, px(6), "", |t| assert_eq!(t.vals(10, "opacity").iter().map(|x| x.0).collect::<Vec<_>>(), [24, 42, 48]));
        let (before, n) = (t.json(), t.steps());
        t.click(mid);
        assert_eq!((t.json() == before, t.steps()), (true, n), "a click on the line is no edit");
        assert_eq!(t.sh.s.sub.lead, Some(Obj::Param("clip:10.opacity".into())));
        t.to(mid);
        t.frames(2);
        assert!(t.hl.ui.hint().contains("pull"), "{}", t.hl.ui.hint());
        // ⌥-click sets one
        t.go("mods alt");
        t.click(mid + vec2(1.0, 0.0));
        t.go("mods");
        assert_eq!(t.vals(10, "opacity").len(), 3);
        t.undo();
        // ⌥ beside the line: a keyframe with the value under the pointer; pulled it is carried
        let row = t.rows("V1").unwrap();
        let free = vec2(mid.x, row.y + 12.0);
        let want = 80.0 + (a.y - free.y) / (b.y - a.y) * 60.0;
        let n = t.steps();
        t.to(free);
        t.frames(2);
        assert!(t.hl.ui.hint().contains("⌥"), "{}", t.hl.ui.hint());
        t.go("mods alt");
        t.click(free);
        t.go("mods");
        let v = t.vals(10, "opacity");
        assert!(v.len() == 3 && v[1].0 == 36 && (v[1].1[0] - want).abs() < 1.5 && t.steps() == n + 1, "⌥-click beside the line: {v:?}, {want}");
        t.undo();
        for (what, p, d, at) in [("from the line", mid, vec2(0.0, -20.0), mid.y - 20.0), ("from beside it", free, vec2(0.0, 22.0), free.y + 22.0)] {
            t.alt_drag(p, d);
            let v = t.vals(10, "opacity");
            let want = 80.0 + (a.y - at) / (b.y - a.y) * 60.0;
            assert!(v.len() == 3 && v[1].0 == 36 && (v[1].1[0] - want).abs() < 2.0 && t.steps() == n + 1, "⌥-pull {what}: {v:?}, {want}");
            t.undo();
        }
        // beside the line it is a rubber band, not an edit
        let free = vec2(a.x + 8.0, t.rows("V1").unwrap().b() - 10.0);
        let before = t.json();
        t.drag(vec2(a.x - 60.0, free.y), vec2(60.0, -10.0), "");
        assert_eq!(t.json(), before);
        // a low row: in time only, and no line to pull
        t.high(30.0);
        let a = t.at("clip:10.opacity", 24);
        t.gesture("low, upright and level", a, px(5) + vec2(0.0, 14.0), "", |t| assert_eq!(t.vals(10, "opacity").iter().map(|x| (x.0, x.1[0])).collect::<Vec<_>>(), [(29, 80.0), (48, 20.0)]));
        // ⌥ on a low row: a keyframe with the value of the line; pulled it is carried along
        let p = vec2(a.x + px(8).x, a.y);
        let n = t.steps();
        t.alt_drag(p, px(6) + vec2(0.0, 5.0));
        let v = t.vals(10, "opacity");
        assert!(v.len() == 3 && v[1].0 == 38 && (v[1].1[0] - 60.0).abs() < 1.0 && t.steps() == n + 1, "⌥-pull on a low row: {v:?}");
        t.undo();
        // far off the level too
        t.alt_drag(p, px(6) + vec2(0.0, 40.0));
        let v = t.vals(10, "opacity");
        assert!(v.len() == 3 && v[1].0 == 38 && (v[1].1[0] - 60.0).abs() < 1.0, "in time only: {v:?}");
        t.undo();
        // locked: what is said
        t.high(64.0);
        t.call("track", json!({"op": "set", "track": "V1", "values": {"locked": true}}));
        t.frames(2);
        let before = t.json();
        let mid = { let (a, b) = (t.at("clip:10.opacity", 24), t.at("clip:10.opacity", 48)); vec2((a.x + b.x) * 0.5, (a.y + b.y) * 0.5) };
        t.to(mid);
        t.frames(2);
        assert!(t.hl.ui.hint().to_lowercase().contains("lock"), "{}", t.hl.ui.hint());
        t.carry(mid, vec2(0.0, -20.0), "");
        assert!(t.plate().to_lowercase().contains("lock"), "{}", t.plate());
        t.release();
        assert_eq!(t.json(), before);
        // also with ⌥ beside the line
        t.to(vec2(mid.x, t.rows("V1").unwrap().y + 12.0));
        t.go("mods alt");
        t.carry(vec2(mid.x, t.rows("V1").unwrap().y + 12.0), vec2(0.0, 20.0), "alt");
        assert!(t.plate().to_lowercase().contains("lock"), "{}", t.plate());
        t.release();
        t.go("mods");
        assert_eq!(t.json(), before);
    }
}
/// Several lines: each key has a mark on each, pulled for itself; components that go together are one line and one mark (zoom).
#[test]
fn tall_rows_of_vectors() {
    for k in SCALES {
        let mut t = T::told(project(), k, 1117.0, Lang::En);
        t.key("clip:10", "position", 24, json!([0, 100]));
        t.key("clip:10", "position", 60, json!([200, -80]));
        t.open(&[10]);
        t.high(80.0);
        let (x, y) = (t.at("clip:10.position", 24), t.at("clip:10.position[1]", 24));
        assert!((x.x - y.x).abs() < 0.6 && (x.y - y.y).abs() > 15.0, "{x:?} {y:?}");
        t.gesture("X of the first", x, vec2(0.0, -15.0), "", |t| {
            let v = t.vals(10, "position");
            assert!(v[0].1[0] > 10.0 && v[0].1[1] == 100.0 && v[1].1 == [200.0, -80.0, 0.0, 0.0], "{v:?}");
        });
        t.gesture("Y of the first", y, vec2(0.0, 15.0), "", |t| {
            let v = t.vals(10, "position");
            assert!(v[0].1[0] == 0.0 && v[0].1[1] < 90.0, "{v:?}");
        });
        // marks that lie on each other: the one on top is the one that is pulled
        let mut t = T::told(project(), k, 1117.0, Lang::En);
        t.key("clip:10", "position", 24, json!([50, 50]));
        t.key("clip:10", "position", 60, json!([200, -80]));
        t.open(&[10]);
        t.high(80.0);
        let p = t.at("clip:10.position[1]", 24);
        assert!((p - t.at("clip:10.position", 24)).len() < 0.6, "they are on the same place");
        t.gesture("on top", p, vec2(0.0, 20.0), "", |t| {
            let v = t.vals(10, "position");
            assert!(v[0].1[0] == 50.0 && v[0].1[1] < 45.0, "Y lies on X: {v:?}");
        });
        // near each other: the nearer one
        let mut t = T::told(project(), k, 1117.0, Lang::En);
        t.key("clip:10", "position", 24, json!([50, 60]));
        t.key("clip:10", "position", 60, json!([200, -80]));
        t.open(&[10]);
        t.high(80.0);
        let (x, y) = (t.at("clip:10.position", 24), t.at("clip:10.position[1]", 24));
        assert!((x.y - y.y).abs() < 9.0 && (x.y - y.y).abs() > 1.5, "{x:?} {y:?}");
        t.gesture("the nearer, X", x + vec2(0.0, 2.0), vec2(0.0, 20.0), "", |t| assert!(t.vals(10, "position")[0].1[1] == 60.0));
        t.gesture("the nearer, Y", y - vec2(0.0, 2.0), vec2(0.0, -20.0), "", |t| assert!(t.vals(10, "position")[0].1[0] == 50.0));
        // zoom: one line, one mark, both components
        let mut t = T::told(project(), k, 1117.0, Lang::En);
        t.key("clip:10", "zoom", 24, json!([1.0, 1.0]));
        t.key("clip:10", "zoom", 60, json!([1.5, 1.5]));
        t.open(&[10]);
        t.high(80.0);
        assert!(t.find("clip:10.zoom[1]", 24).is_none());
        let p = t.at("clip:10.zoom", 24);
        t.gesture("zoom", p, vec2(0.0, -20.0), "", |t| {
            let v = t.vals(10, "zoom");
            assert!(v[0].1[0] > 1.05 && (v[0].1[0] - v[0].1[1]).abs() < 1e-4, "{v:?}");
        });
    }
}
// ------------------------------------------------------------------ small things of the third review
impl T {
    /// Six parameters with keyframes on clip 10, its drawer open, in a window of this height.
    fn many(scale: f32, height: f32) -> T {
        let mut t = T::sized(project(), scale, height);
        for (param, v) in [("opacity", json!(50)), ("position", json!([5, 5])), ("zoom", json!([1.1, 1.1])), ("rotation", json!(3)), ("anchor", json!([1, 1])), ("crop", json!([1, 0, 0, 0]))] {
            t.key("clip:10", param, 24, v);
        }
        t.open(&[10]);
        t
    }
    fn name_rects(&self, track: &str) -> Vec<(String, Rect)> {
        let part = format!("/{track}.rows/");
        self.hl.tree().nodes.iter().filter(|n| n.path.contains(&part) && n.path.ends_with("/name")).map(|n| (n.label.clone(), n.rect)).collect()
    }
    fn half_bar(&self, video: bool) -> Option<Rect> {
        let end = if video { "timeline/scroll.video" } else { "timeline/scroll.audio" };
        self.hl.tree().nodes.iter().find(|n| n.path.ends_with(end)).map(|n| n.rect)
    }
    /// The items of an open menu, and what it says about each.
    fn menu(&self) -> Vec<(String, bool)> {
        self.hl.tree().nodes.iter().filter(|n| n.role == pn_ui::prelude::Role::MenuItem).map(|n| (n.label.clone(), n.flags.has(pn_ui::prelude::Flags::UNAVAILABLE))).collect()
    }
}
/// A drawer that does not hold its rows ends with a whole one: no sliver of the next.
#[test]
fn a_drawer_ends_with_a_whole_row() {
    for k in [1.0, 2.0] {
        let mut cut = 0;
        for h in [1117.0, 900.0, 860.0, 840.0, 820.0, 800.0, 780.0, 760.0, 740.0, 720.0, 700.0] {
            let t = T::many(k, h);
            let d = t.rows("V1").unwrap();
            let v = t.name_rects("V1");
            assert!(v.len() >= 2, "{h}: {v:?}");
            for (name, r) in &v {
                assert!(r.b() <= d.b() + 0.6 && r.y >= d.y - 0.6, "{k}x {h}: {name} {r:?} is cut by {d:?}");
            }
            cut += (t.bar("V1").is_some() || v.len() < 6) as usize;
        }
        assert!(cut >= 3, "the drawer was cut in {cut} windows: the test looks at something");
    }
}
/// One scrollbar in a half: that of a half that scrolls stands for the rows of its drawers too.
#[test]
fn one_scrollbar_in_a_half() {
    for k in [1.0, 2.0] {
        let mut t = T::many(k, 800.0);
        // the strip of V2 high: the half scrolls
        t.call("track", json!({"op": "set", "track": "V2", "values": {"height": 200}}));
        t.frames(3);
        let half = t.half_bar(true).expect("the half scrolls");
        assert!(t.bar("V1").is_none(), "no second bar beside {half:?}");
        let first = t.names("V1");
        let d = t.rows("V1").unwrap();
        // from the top of the half (the bar is at the bottom: V1 is at the divider) …
        t.sh.s.tl.scroll_video = 10_000.0;
        t.frames(3);
        let top = t.sh.s.tl.scroll_video;
        assert!(top > 30.0, "{top}");
        // … the thumb goes through the rows and to the end of the half
        t.drag(vec2(half.cx(), half.y + 8.0), vec2(0.0, 600.0), "");
        t.frames(3);
        assert_eq!(t.sh.s.tl.scroll_video, 0.0, "the half is at its end");
        let last = t.names("V1");
        assert_ne!(first, last, "so are the rows: {last:?}");
        assert!(t.whole("V1", last.last().unwrap()), "the last row is whole");
        // and back: both
        t.drag(vec2(half.cx(), half.b() - 8.0), vec2(0.0, -600.0), "");
        t.frames(3);
        assert_eq!(t.sh.s.tl.scroll_video, top, "the half is at its start");
        t.sh.s.tl.scroll_video = 0.0;
        t.frames(3);
        assert_eq!((t.names("V1"), t.rows("V1").unwrap()), (first.clone(), d), "so are the rows");
        // a press in the track pages through the rows first, as the wheel does
        t.click(vec2(half.cx(), half.b() - 2.0));
        t.frames(3);
        assert_ne!(t.names("V1"), first, "a page down goes through the rows");
        // a half that does not scroll: the drawer has its own
        t.call("track", json!({"op": "set", "track": "V2", "values": {"height": 30}}));
        t.frames(3);
        if t.half_bar(true).is_none() {
            assert!(t.bar("V1").is_some());
        }
    }
}
/// Between the last row of a drawer and the other half stands the line of the divider, no other.
#[test]
fn one_line_between_drawer_and_audio() {
    for (k, h) in [(1.0, 1117.0), (2.0, 1117.0), (1.0, 800.0), (2.0, 800.0)] {
        let mut t = T::many(k, h);
        t.to(vec2(900.0, 300.0));
        t.frames(3);
        let d = t.rows("V1").unwrap();
        let a = t.rect(11);
        let (w, _) = t.hl.pixel_size();
        let px = t.hl.pixels().unwrap();
        // away from every clip in the rows, and left of the names in the header
        for x in [t.rect(12).r() + 200.0, 4.0] {
            let lum = |y: usize| {
                let i = (y * w as usize + (x * k) as usize) * 4;
                px[i] as i32 + px[i + 1] as i32 + px[i + 2] as i32
            };
            let (y0, y1) = (((d.b() - 8.0) * k) as usize, ((a.y + 1.0) * k) as usize);
            let col: Vec<i32> = (y0..y1).map(lum).collect();
            // what is lighter than both its neighbours
            let lines = (1..col.len() - 1).filter(|i| col[*i] > col[i - 1] + 6 && col[*i] > col[i + 1] + 6).count();
            assert_eq!(lines, 1, "{k}x {h} at {x}: {col:?}");
        }
    }
}
/// A right press on the name, the value or the diamond of a row opens the menu of the parameter, the one of the Inspector.
#[test]
fn rows_have_the_menu_of_their_parameter() {
    for lang in [Lang::En, Lang::Zh] {
        let mut t = T::told(project(), 2.0, 1117.0, lang);
        t.key("clip:10", "opacity", 24, json!(80));
        t.key("clip:10", "opacity", 48, json!(20));
        t.open(&[10]);
        t.sh.s.place_playhead(f(30), false);
        t.frames(3);
        // the Inspector's
        let row = t.hl.tree().nodes.iter().find(|n| n.path.contains("inspector") && n.addr == "clip:10.opacity").map(|n| n.path.clone()).expect("a row of the Inspector");
        t.go(&format!("rclick {row}"));
        t.frames(4);
        let want = t.menu();
        assert!(want.len() >= 12, "{want:?}");
        t.go("key escape");
        t.frames(4);
        assert!(t.menu().is_empty());
        for part in ["name", "key", "prev", "next"] {
            t.sh.s.sub.clear();
            t.frames(2);
            let steps = t.steps();
            let rows: Vec<String> = t.hl.tree().nodes.iter().filter(|n| n.path.contains("/V1.rows/") && n.path.ends_with(&format!("opacity/{part}"))).map(|n| n.path.clone()).collect();
            t.go(&format!("rclick {}", rows[0]));
            t.frames(4);
            assert_eq!(t.menu(), want, "{part}");
            assert_eq!(t.sh.s.sub.to_vec(), [Obj::Param("clip:10.opacity".into())], "{part}: it is the subject");
            assert_eq!((t.steps(), t.keys(10, "opacity")), (steps, vec![24, 48]), "{part}: a right press is no edit");
            t.go("key escape");
            t.frames(4);
            assert!(t.menu().is_empty(), "{part}");
        }
        // it does what it says: a keyframe at the playhead, then no keyframes
        let name = t.hl.tree().nodes.iter().find(|n| n.path.contains("/V1.rows/") && n.path.ends_with("opacity/name")).unwrap().path.clone();
        for (verb, left) in [("keyframe.set", vec![24, 30, 48]), ("object.remove", vec![])] {
            t.go(&format!("rclick {name}"));
            t.frames(4);
            let text = t.hl.ui.cmds.label(verb);
            let item = t.hl.tree().nodes.iter().find(|n| n.role == pn_ui::prelude::Role::MenuItem && n.label == text).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{verb} '{text}': {:?}", t.menu()));
            t.go(&format!("click {item}"));
            t.frames(4);
            assert_eq!(t.keys(10, "opacity"), left, "{verb}");
        }
        t.undo();
        // a locked track: the menu is there, what would change something says why
        t.call("track", json!({"op": "set", "track": "V1", "values": {"locked": true}}));
        t.frames(3);
        t.go(&format!("rclick {name}"));
        t.frames(4);
        let m = t.menu();
        assert!(m.len() == want.len() && m.iter().filter(|x| x.1).count() > want.iter().filter(|x| x.1).count(), "{m:?}");
    }
}
/// On the ruler of the Keyframes panel labels stand above the head of the playhead, not under it: all of them, wherever it is.
#[test]
fn labels_stand_above_the_head_in_the_keyframes_panel() {
    for k in [1.0, 2.0] {
        let mut t = T::keyed(k);
        t.graph();
        let r = t.hl.tree().nodes.iter().find(|n| n.path.contains("keyframes") && n.path.ends_with("/ruler")).map(|n| n.rect).expect("the ruler");
        let mut seen: Option<Vec<String>> = None;
        let mut met = 0;
        for frame in 0..96 {
            t.sh.s.place_playhead(f(frame), false);
            t.frames(2);
            let x = |fr: i64| t.hl.tree().nodes.iter().find(|n| n.path.contains("keyframes") && n.path.ends_with(&format!("clip:10.opacity@{fr}"))).map(|n| n.rect.cx()).unwrap();
            let hx = x(24) + (frame - 24) as f32 * (x(48) - x(24)) / 24.0;
            let labels: Vec<_> = t.drawn().into_iter().filter(|d| r.contains(d.rect.center()) && d.text.contains(':')).collect();
            // where the head is drawn: the accent colour around the playhead
            let (w, _) = t.hl.pixel_size();
            let px = t.hl.pixels().unwrap();
            let accent = |y: usize| {
                let i = (y * w as usize + ((hx + 2.5) * k) as usize) * 4;
                px[i] as i32 - px[i + 2] as i32 > 100
            };
            let ys: Vec<usize> = ((r.y * k) as usize..(r.b() * k) as usize).filter(|y| accent(*y)).collect();
            let head = (*ys.first().expect("the head") as f32 / k, (*ys.last().unwrap() + 1) as f32 / k);
            assert!(head.1 - head.0 >= 3.0 && head.1 <= r.b() + 0.01, "{head:?}");
            for d in &labels {
                met += (d.rect.r() > hx - 4.0 && d.rect.x < hx + 5.0) as usize;
                assert!(d.rect.b() <= head.0 + 0.6, "{k}x frame {frame}: '{}' {:?} and the head at {head:?}", d.text, d.rect);
            }
            let text: Vec<String> = labels.into_iter().map(|d| d.text).collect();
            assert_eq!(*seen.get_or_insert(text.clone()), text, "{frame}: all labels, always");
        }
        assert!(met > 20, "the head passed under labels in {met} frames");
    }
}

/// Two keyframes are chosen and the line between them is pulled: both move by the same, as on the clip itself (6.7, G-12); the bar says so before.
#[test]
fn a_chosen_stretch_of_a_row_moves_as_one() {
    for k in SCALES {
        for slow in [false, true] {
            let mut t = T::told(project(), k, 1117.0, Lang::En);
            for (at, v) in [(24, 80), (48, 40), (72, 60)] {
                t.key("clip:10", "opacity", at, json!(v));
            }
            t.open(&[10]);
            t.high(64.0);
            let (a, b) = (t.at("clip:10.opacity", 24), t.at("clip:10.opacity", 48));
            let mid = vec2((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
            let vals = |t: &T| t.vals(10, "opacity").iter().map(|x| (x.0, x.1[0])).collect::<Vec<_>>();
            // one of them chosen: a keyframe comes out of the line
            t.click(a);
            t.gesture("one chosen", mid, vec2(0.0, 10.0), "", |t| assert_eq!(t.vals(10, "opacity").len(), 4));
            t.click(a);
            t.go("mods cmd");
            t.click(b);
            t.go("mods");
            t.to(mid);
            t.frames(2);
            assert!(t.hl.ui.hint().contains("two chosen"), "{}", t.hl.ui.hint());
            let d = vec2(if slow { 1.0 } else { 9.0 }, 12.0);
            t.gesture("the stretch", mid, d, "", |t| {
                let v = vals(t);
                assert_eq!(v.iter().map(|x| x.0).collect::<Vec<_>>(), [24, 48, 72], "in value alone: {v:?}");
                assert!(v[0].1 < 79.0 && ((80.0 - v[0].1) - (40.0 - v[1].1)).abs() < 0.2 && v[2].1 == 60.0, "both by the same, the third stays: {v:?}");
            });
            // level there is nothing to move
            let (before, n) = (t.json(), t.steps());
            t.drag(mid, vec2(20.0, 0.0), "");
            assert_eq!((t.json() == before, t.steps()), (true, n));
            // beside the stretch a keyframe comes out
            let c = t.at("clip:10.opacity", 72);
            t.gesture("the next one", vec2((b.x + c.x) * 0.5, (b.y + c.y) * 0.5), vec2(0.0, -10.0), "", |t| assert_eq!(t.vals(10, "opacity").len(), 4));
        }
    }
}
/// Axes that have keyframes of their own have rows of their own, under that of the whole: a mark of one is pulled, goes and comes alone, in one step, and nothing of
/// the other axis changes; a mark of the whole takes what all axes have there; the command in the menu of a key separates them and takes it back.
#[test]
fn axes_have_rows_of_their_own() {
    for scale in [1.0, 2.0] {
        let mut t = T::new(scale);
        t.key("clip:10", "position", 24, json!([0, 100]));
        t.key("clip:10", "position", 60, json!([200, -80]));
        t.open(&[10]);
        assert!(t.find("clip:10.position_x", 24).is_none());
        let p = t.at("clip:10.position", 24);
        t.click(p);
        let before = t.json();
        t.go("command keyframe.separate");
        t.frames(3);
        let names = t.names("V1");
        assert_eq!(names, ["Position", "Position X", "Position Y"], "{names:?}");
        let own = |t: &T, c: usize| {
            let s = t.seq();
            let k = s.clip(10).unwrap().clone();
            k.video.axes("position").map(|a| a[c].iter().map(|x| (rate().to_frame_round(k.start - k.key_origin + x.t), x.v[0])).collect::<Vec<_>>()).unwrap_or_default()
        };
        assert_eq!((own(&t, 0), own(&t, 1)), (vec![(24, 0.0), (60, 200.0)], vec![(24, 100.0), (60, -80.0)]));
        // one of y is pulled along: x stays
        let y = t.at("clip:10.position_y", 60);
        t.gesture("y of the second", y, vec2(8.0 * PPF as f32, 0.0), "", |t| {
            assert_eq!((own(t, 0), own(t, 1)), (vec![(24, 0.0), (60, 200.0)], vec![(24, 100.0), (68, -80.0)]));
            assert!(t.find("clip:10.position_y", 68).is_some() && t.find("clip:10.position_x", 60).is_some() && t.find("clip:10.position", 68).is_some(), "the whole has both");
        });
        // the whole is pulled: both go
        let w = t.at("clip:10.position", 60);
        t.gesture("both of the second", w, vec2(-6.0 * PPF as f32, 0.0), "", |t| assert_eq!((own(t, 0), own(t, 1)), (vec![(24, 0.0), (54, 200.0)], vec![(24, 100.0), (54, -80.0)])));
        // one is removed, and how one goes on is its own
        let x = t.at("clip:10.position_x", 24);
        t.click(x);
        assert_eq!(t.sub(), [("clip:10.position_x".to_string(), 24)]);
        t.go("command keyframe.hold");
        let s = t.seq();
        let a = s.clip(10).unwrap().video.axes("position").unwrap().clone();
        assert_eq!((a[0][0].interp, a[1][0].interp), (Interp::Hold, Interp::Linear));
        t.click(x);
        t.go("key backspace");
        assert_eq!((own(&t, 0), own(&t, 1)), (vec![(60, 200.0)], vec![(24, 100.0), (60, -80.0)]));
        t.undo();
        t.undo();
        // joined again by the same command, from a mark of an axis
        t.frames(3);
        let x = t.at("clip:10.position_x", 24);
        t.click(x);
        assert!(t.hl.ui.cmds.is_on("keyframe.separate"));
        t.go("command keyframe.separate");
        t.frames(3);
        assert_eq!(t.json(), before, "as it was");
        assert_eq!(t.names("V1"), ["Position"]);
        // a number has no axes, and that is said
        t.key("clip:10", "opacity", 24, json!(50));
        t.frames(3);
        let o = t.at("clip:10.opacity", 24);
        t.click(o);
        t.frames(2);
        assert!(t.hl.ui.cmds.reason("keyframe.separate").is_some_and(|w| w.contains("no axes")));
    }
}
