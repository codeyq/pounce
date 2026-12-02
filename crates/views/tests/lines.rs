//! Lines of values on the timeline by a naive hand (G-20): what is drawn as a line is pulled by the line, a click on it is no edit, ⌥-click adds, and
//! what cannot be pulled says why. Volume and opacity on clips, automation lanes, fades, the speed lane.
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
fn clip(id: Id, media: Id, at: i64, len: i64) -> ClipRef {
    Arc::new(Clip { id, media, name: format!("c{id}"), start: f(at), dur: f(len), src_in: f(100), ..Default::default() })
}
/// V1: 10 [0,120) 12 [200,320); A1: 30 [0,300).
fn project() -> Project {
    let mut p = Project { next_id: 1000, uuid: "00000000-0000-0000-0000-000000lines0".into(), name: "T".into(), ..Default::default() };
    p.media.insert(7, media(7, 2000, true));
    p.media.insert(8, media(8, 4800, false));
    let t = |id: Id, kind: TrackKind, clips: Vec<ClipRef>| Arc::new(Track { id, kind, clips, ..Default::default() });
    let s = Sequence {
        name: "EP01".into(),
        width: 1920,
        height: 1080,
        rate: rate(),
        video: vec![t(1, TrackKind::Video, vec![clip(10, 7, 0, 120), clip(12, 7, 200, 120)])],
        audio: vec![t(4, TrackKind::Audio, vec![clip(30, 8, 0, 300)])],
        ..Default::default()
    };
    p.active_sequence = p.add_sequence(s);
    p
}
impl T {
    fn new(scale: f32) -> T {
        T::told(scale, Lang::En)
    }
    fn told(scale: f32, lang: Lang) -> T {
        T::with(scale, lang, project())
    }
    /// A clip that touches the end of clip 12: 14 [320,400).
    fn touching(scale: f32, lang: Lang) -> T {
        let mut p = project();
        let id = p.active_sequence;
        Arc::make_mut(&mut p.seq_mut(id).unwrap().video[0]).clips.push(clip(14, 7, 320, 80));
        T::with(scale, lang, p)
    }
    /// The speed lane of clip 12.
    fn speed_lane(&mut self) -> Rect {
        self.go("rclick edit/timeline/tracks/clip.12\nclick sub.menu.speed\nclick tl.speed_lane\nwait 0.1\nmouse 900 300");
        self.frames(2);
        let r = self.rect(12);
        rect(r.x, r.y + 15.0, r.w, 18.0)
    }
    /// A ramp on clip 12: 100 % for 40 frames, 50 % for 80 frames.
    fn ramp(&mut self) {
        let s = |n: i64| f(n).secs();
        let pts = json!([{"t": 0.0, "src": s(100), "interp": "linear"}, {"t": s(40), "src": s(140), "interp": "linear"}, {"t": s(120), "src": s(180), "interp": "linear"}]);
        self.call("speed", json!({"op": "points", "clip": "clip:12", "points": pts, "ripple": false}));
        self.frames(2);
    }
    /// Start and end of a clip, in frames.
    fn span(&self, id: Id) -> (i64, i64) {
        let c = self.clip(id);
        (rate().to_frame_round(c.start), rate().to_frame_round(c.end()))
    }
    fn with(scale: f32, lang: Lang, project: Project) -> T {
        let _home = pn_base::Home::new();
        pn_ui::i18n::set_thread_lang(Some(lang));
        let mut sh = Shell::new(App::new(Engine::with(Document::new(project))));
        sh.s.page = Page::Edit;
        let mut hl = Headless::new(1728.0, 1117.0, scale);
        hl.platform().inset = 72.0;
        let mut t = T { sh, hl, _home };
        t.frames(4);
        t.sh.s.toggles.snap = false;
        t.zoom(PPF, 0);
        t
    }
    fn call(&mut self, tool: &str, a: Value) -> Value {
        let o = self.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"));
        self.frames(2);
        o.json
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
    fn clip(&self, id: Id) -> ClipRef {
        self.seq().tracks().flat_map(|t| t.clips.iter()).find(|c| c.id == id).cloned().unwrap()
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
    fn node(&self, path: &str) -> Rect {
        self.hl.tree().find(path).unwrap_or_else(|| panic!("{path} is not shown")).rect
    }
    fn rect(&self, id: Id) -> Rect {
        self.node(&format!("edit/timeline/tracks/clip.{id}"))
    }
    fn plate(&self) -> String {
        self.hl.tree().nodes.iter().find(|n| n.path.ends_with("drag.words")).map(|n| n.label.clone()).unwrap_or_default()
    }
    /// Keyframes of a parameter of a clip: frame on the timeline and value.
    fn keys(&self, id: Id, audio: bool, param: &str) -> Vec<(i64, f32)> {
        let c = self.clip(id);
        let set = if audio { &c.audio } else { &c.video };
        set.keys(param).map(|k| k.iter().map(|k| (rate().to_frame_round(c.start - c.key_origin + k.t), k.v[0])).collect()).unwrap_or_default()
    }
    fn locked(&mut self, track: &str) {
        self.call("track", json!({"op": "set", "track": track, "values": {"locked": true}}));
        self.frames(2);
    }
    /// Points a frame: the timeline does not zoom out further than it shows.
    fn ppf(&self) -> f64 {
        self.rect(30).w as f64 / 300.0
    }
    fn x(&self, frame: i64) -> f32 {
        self.rect(30).x + (frame as f64 * self.ppf()) as f32
    }
    fn px(&self, frames: i64) -> Vec2 {
        vec2((frames as f64 * self.ppf()) as f32, 0.0)
    }
    fn key(&mut self, target: &str, param: &str, at: i64, v: Value) {
        self.call("keyframe", json!({"op": "add", "target": target, "param": param, "at": format!("{at}f"), "value": v}));
    }
    /// The lane of a track's volume under it.
    fn lane(&mut self) -> Rect {
        let h = self.node("edit/timeline/A1/header");
        let p = vec2(h.x + 100.0, h.y + 12.0);
        self.go(&format!("mouse {0} {1}\ndown {0} {1}\nup {0} {1}\ncommand track.lanes\nwait 0.1", p.x, p.y));
        self.frames(2);
        let c = self.rect(30);
        rect(c.x, c.b() + 1.0, c.w, 48.0)
    }
    fn lane_vals(&self) -> (f32, Vec<(i64, f32)>) {
        let t = self.seq().audio[0].clone();
        let keys = t.audio.keys("volume").map(|k| k.iter().map(|k| (rate().to_frame_round(k.t), k.v[0])).collect()).unwrap_or_default();
        (t.audio.float(schemas::track_audio(), "volume", Time::ZERO), keys)
    }
}
impl T {
    /// Where the line of a clip lies at a frame of the timeline.
    fn on_line(&self, id: Id, audio: bool, frame: i64) -> Vec2 {
        let r = self.rect(id);
        let body = rect(r.x, r.y + 15.0, r.w, r.h - 15.0);
        let c = self.clip(id);
        let t = f(frame) - (c.start - c.key_origin);
        let y = if audio {
            let v = c.audio.float(schemas::clip_audio(), "volume", t);
            body.y + (1.0 - pn_ui::core::value::fader_pos(v)) * body.h
        } else {
            let v = c.video.float(schemas::clip_video(), "opacity", t);
            body.b() - 2.0 - (v / 100.0).clamp(0.0, 1.0) * (body.h - 4.0)
        };
        vec2(r.x + ((frame - rate().to_frame_round(c.start)) as f64 * self.ppf()) as f32, y)
    }
    /// The opacity line of video clips is shown with the lanes of their track.
    fn video_lanes(&mut self) {
        let h = self.node("edit/timeline/V1/header");
        let p = vec2(h.x + 100.0, h.y + 12.0);
        self.go(&format!("mouse {0} {1}\ndown {0} {1}\nup {0} {1}\ncommand track.lanes\nwait 0.1", p.x, p.y));
        self.frames(2);
        // nothing is selected, the pointer is elsewhere
        self.go("key escape\nmouse 900 300");
        self.frames(2);
    }
    /// Two keyframes.
    fn keyed(&mut self, id: Id, audio: bool) {
        for (k, v) in [(30, if audio { -6.0 } else { 80.0 }), (90, if audio { 0.0 } else { 40.0 })] {
            self.key(&format!("clip:{id}"), if audio { "volume" } else { "opacity" }, k, json!(v));
        }
        self.frames(2);
        self.go("mouse 900 300");
        self.frames(2);
    }
}
/// 2: without keyframes a line is the value itself: it moves as a whole and stays without keyframes; a click is no edit; ⌥-click adds one.
#[test]
fn lines_without_keyframes_change_the_value() {
    for k in [1.0, 2.0] {
        for (audio, id) in [(true, 30u64), (false, 10)] {
            let mut t = T::new(k);
            if !audio {
                t.video_lanes();
            }
            // not at the centre of the clip: there the slide grip lies over a line at 100 %
            let p = t.on_line(id, audio, 24);
            let what = format!("{} at {k}x", if audio { "volume" } else { "opacity" });
            t.gesture(&format!("{what}, pulled down"), p, vec2(0.0, 14.0), "", |t| {
                assert!(t.keys(id, audio, if audio { "volume" } else { "opacity" }).is_empty(), "no keyframe");
                let v = if audio { t.clip(id).audio.float(schemas::clip_audio(), "volume", Time::ZERO) } else { t.clip(id).video.float(schemas::clip_video(), "opacity", Time::ZERO) };
                assert!(if audio { v < -3.0 } else { v < 90.0 }, "{what}: {v}");
            });
            let (b, n) = (t.json(), t.steps());
            t.click(p);
            assert_eq!((t.json() == b, t.steps()), (true, n), "{what}: a click is no edit");
            assert_eq!(t.sh.s.sub.lead, Some(Obj::Param(format!("clip:{id}.{}", if audio { "volume" } else { "opacity" }).into())));
            t.go("mods alt");
            t.click(p);
            t.go("mods");
            let keys = t.keys(id, audio, if audio { "volume" } else { "opacity" });
            assert!(keys.len() == 1 && (keys[0].0 - 24).abs() <= 1, "{what}: ⌥-click: {keys:?}");
            assert_eq!(t.steps(), n + 1);
            t.undo();
            // ⌥ makes a new one: pulled, a keyframe comes out of it
            t.alt_drag(p, vec2(0.0, 14.0));
            let keys = t.keys(id, audio, if audio { "volume" } else { "opacity" });
            assert!(keys.len() == 1 && keys[0].0 == 24 && keys[0].1 < if audio { -3.0 } else { 90.0 }, "{what}: ⌥-pull: {keys:?}");
            assert_eq!(t.steps(), n + 1);
        }
    }
}
/// V-6, run 10, U2: the line of one clip of several that are selected moves all of them by the same; a selected clip with keyframes keeps them, each is moved
/// by it. At the end of the range they stop, and come back as they were when the hand does.
#[test]
fn a_line_of_several_clips_keeps_their_keyframes() {
    for (audio, id, other) in [(true, 30u64, 32u64), (false, 10, 12)] {
        let mut p = project();
        let q = p.active_sequence;
        Arc::make_mut(&mut p.seq_mut(q).unwrap().audio[0]).clips.push(clip(32, 8, 310, 90));
        let mut t = T::with(1.0, Lang::En, p);
        if !audio {
            t.video_lanes();
        }
        let param = if audio { "volume" } else { "opacity" };
        let start = rate().to_frame_round(t.clip(other).start);
        for (k, v) in [(10, 60.0), (40, 30.0), (70, 45.0)] {
            t.key(&format!("clip:{other}"), param, start + k, json!(if audio { v / 10.0 - 12.0 } else { v }));
        }
        t.call("param_set", json!({"target": format!("clip:{id}"), "values": {param: if audio { -6.0 } else { 70.0 }}}));
        let was = t.keys(other, audio, param);
        assert_eq!(was.len(), 3);
        t.sh.s.sel.set([Obj::Clip(other), Obj::Clip(id)]);
        t.frames(2);
        let at = t.on_line(id, audio, if audio { 130 } else { 100 });
        let value = |t: &T| if audio { t.clip(id).audio.float(schemas::clip_audio(), param, Time::ZERO) } else { t.clip(id).video.float(schemas::clip_video(), param, Time::ZERO) };
        let v0 = value(&t);
        for (far, d) in [(false, 8.0), (false, -4.0), (true, 8.0)] {
            let what = format!("{param}, {d} px, far {far}");
            let (before, n) = (t.json(), t.steps());
            t.carry(at, vec2(0.0, d), "");
            if far {
                // to the end of the range and back again
                for y in [400.0, -400.0, d] {
                    t.to(at + vec2(0.0, y));
                    let k = t.keys(other, audio, param);
                    assert!(k.len() == 3 && k.iter().zip(&was).all(|(x, y)| x.0 == y.0), "{what}: at {y}: {k:?}");
                }
            }
            t.release();
            let by = value(&t) - v0;
            assert!(by.abs() > 0.1 && (by < 0.0) == (d > 0.0), "{what}: {by}");
            let k = t.keys(other, audio, param);
            assert!(k.len() == 3 && k.iter().zip(&was).all(|(x, y)| x.0 == y.0 && (x.1 - y.1 - by).abs() < 0.02), "{what}: {k:?}, it was {was:?}, by {by}");
            assert_eq!(t.steps(), n + 1, "{what}: one step");
            t.undo();
            assert_eq!(t.json(), before, "{what}: undo");
        }
    }
}
/// 1: with keyframes the line is pulled: a keyframe comes out of it at that time and is carried in time and value; the others stay (G-20).
#[test]
fn keyed_lines_are_pulled() {
    for k in [1.0, 2.0] {
        for (audio, id) in [(true, 30u64), (false, 10)] {
            let param = if audio { "volume" } else { "opacity" };
            let mut t = T::new(k);
            if !audio {
                t.video_lanes();
            }
            t.keyed(id, audio);
            let p = t.on_line(id, audio, 60);
            let what = format!("{param} at {k}x");
            let start = t.keys(id, audio, param);
            t.gesture(&format!("{what}, up"), p, vec2(0.0, -12.0), "", |t| {
                let v = t.keys(id, audio, param);
                assert_eq!(v.iter().map(|x| x.0).collect::<Vec<_>>(), [30, 60, 90], "{what}: {v:?}");
                assert_eq!((v[0].1, v[2].1), (start[0].1, start[1].1), "{what}: the others stay: {v:?}");
                assert!(v[1].1 > t.keys(id, audio, param)[0].1.min(start[0].1) + 0.0 && v[1].1 > (start[0].1 + start[1].1) / 2.0 + if audio { 1.0 } else { 8.0 }, "{what}: higher: {v:?}");
            });
            t.gesture(&format!("{what}, along"), p, t.px(10) + vec2(0.0, 4.0), "", |t| {
                let v = t.keys(id, audio, param);
                assert_eq!(v.iter().map(|x| x.0).collect::<Vec<_>>(), [30, 70, 90], "{what}: time alone: {v:?}");
                let mid = (start[0].1 + start[1].1) / 2.0;
                assert!((v[1].1 - mid).abs() < if audio { 0.6 } else { 2.0 }, "{what}: the value of the line there: {v:?}, {mid}");
            });
            // beyond the last keyframe and before the first: also
            for (at, n) in [(110, 3), (15, 3)] {
                let q = t.on_line(id, audio, at);
                t.gesture(&format!("{what}, at {at}"), q, vec2(0.0, 12.0), "", |t| {
                    let v = t.keys(id, audio, param);
                    assert_eq!(v.len(), n, "{what}: {v:?}");
                    assert!(v.iter().any(|x| x.0 == at) && v.iter().filter(|x| x.0 == 30).map(|x| x.1).next() == Some(start[0].1), "{what}: {v:?}");
                });
            }
            let (b, n) = (t.json(), t.steps());
            t.click(p);
            assert_eq!((t.json() == b, t.steps()), (true, n), "{what}: a click is no edit");
            assert_eq!(t.sh.s.sub.lead, Some(Obj::Param(format!("clip:{id}.{param}").into())));
            t.go("mods alt");
            t.click(p);
            t.go("mods");
            assert_eq!(t.keys(id, audio, param).len(), 3, "{what}: ⌥-click");
            t.undo();
            // ⌥: the same
            t.alt_drag(p, vec2(0.0, -12.0));
            let v = t.keys(id, audio, param);
            assert!(v.len() == 3 && v[1].0 == 60 && v[1].1 > (start[0].1 + start[1].1) / 2.0 && t.steps() == n + 1, "{what}: ⌥-pull: {v:?}");
            t.undo();
            // the axis that is kept is drawn
            t.press(p);
            t.to(p + vec2(1.0, -6.0));
            t.to(p + vec2(2.0, -10.0));
            t.frames(2);
            let kept = t.hl.tree().nodes.iter().find(|n| n.path.ends_with("line.kept")).map(|n| n.value.clone());
            assert_eq!(kept.as_deref(), Some("upright"), "{what}: the kept axis is shown");
            t.go("key esc");
            t.release();
            assert_eq!(t.json(), b, "{what}: Esc");
            // both keyframes of a stretch are selected: the stretch moves as one
            for (frame, mods) in [(30, ""), (90, "cmd")] {
                let q = t.on_line(id, audio, frame);
                t.go(&format!("mods {mods}"));
                t.click(q);
                t.go("mods");
            }
            t.gesture(&format!("{what}, selected stretch"), p, vec2(0.0, 12.0), "", |t| {
                let v = t.keys(id, audio, param);
                assert_eq!(v.len(), 2, "{what}: {v:?}");
                let (a, b) = (v[0].1 - start[0].1, v[1].1 - start[1].1);
                assert!((a - b).abs() < 0.6 && a < 0.0, "{what}: both by the same: {v:?}");
            });
        }
    }
}
/// The automation lane: the same.
#[test]
fn the_automation_lane_is_pulled() {
    for k in [1.0, 2.0] {
        let mut t = T::new(k);
        let l = t.lane();
        let body = rect(l.x, l.y + 2.0, l.w, l.h - 4.0);
        let at = |t: &T, frame: i64, v: f32| vec2(t.x(frame), body.y + (1.0 - pn_ui::core::value::fader_pos(v)) * body.h);
        let p = at(&t, 60, 0.0);
        t.gesture("without keyframes", p, vec2(0.0, 10.0), "", |t| {
            assert!(t.lane_vals().1.is_empty() && t.lane_vals().0 < -2.0, "{:?}", t.lane_vals());
        });
        t.call("keyframe", json!({"op": "add", "target": "track:A1", "param": "volume", "at": "30f", "value": -6}));
        t.call("keyframe", json!({"op": "add", "target": "track:A1", "param": "volume", "at": "90f", "value": 0}));
        t.frames(2);
        t.to(vec2(900.0, 300.0));
        let p = at(&t, 60, -3.0);
        t.gesture("up", p, vec2(0.0, -10.0), "", |t| {
            let v = t.lane_vals().1;
            assert_eq!(v.iter().map(|x| x.0).collect::<Vec<_>>(), [30, 60, 90], "{v:?}");
            assert!(v[1].1 > -2.0 && (v[0].1, v[2].1) == (-6.0, 0.0), "{v:?}");
        });
        t.gesture("along", p, t.px(8) + vec2(0.0, 3.0), "", |t| assert_eq!(t.lane_vals().1.iter().map(|x| x.0).collect::<Vec<_>>(), [30, 68, 90]));
        let (b, n) = (t.json(), t.steps());
        t.click(p);
        assert_eq!((t.json() == b, t.steps()), (true, n), "a click is no edit");
        t.go("mods alt");
        t.click(p);
        t.go("mods");
        assert_eq!(t.lane_vals().1.len(), 3, "⌥-click");
        t.undo();
        // the words over the line, over a keyframe and over the empty lane
        for (q, word) in [(p, "pull a keyframe"), (at(&t, 30, -6.0), "⌥"), (vec2(t.x(60), l.b() - 8.0), "⌥-click sets")] {
            t.to(q);
            t.frames(2);
            assert!(t.hl.ui.hint().contains(word) && t.hl.ui.hint().contains("A1"), "{word}: '{}'", t.hl.ui.hint());
        }
        // ⌥-click away from the line: the value under the pointer
        let q = at(&t, 60, -24.0);
        t.go("mods alt");
        t.click(q);
        t.go("mods");
        let v = t.lane_vals().1;
        assert!(v.len() == 3 && v[1].0 == 60 && (v[1].1 + 24.0).abs() < 1.5, "{v:?}");
        t.undo();
        // a click there is no edit
        let (b, n) = (t.json(), t.steps());
        t.click(q);
        assert_eq!((t.json() == b, t.steps()), (true, n));
        // an ⌥-pull from there carries a new one from where it was pressed, and one of the line as without
        t.alt_drag(q, t.px(6) + vec2(0.0, 2.0));
        let v = t.lane_vals().1;
        assert!(v.len() == 3 && v[1].0 == 66 && (v[1].1 + 24.0).abs() < 1.5 && t.steps() == n + 1, "{v:?}");
        t.undo();
        t.alt_drag(q, vec2(0.0, -20.0));
        let v = t.lane_vals().1;
        assert!(v.len() == 3 && v[1].0 == 60 && v[1].1 > -12.0 && t.steps() == n + 1, "{v:?}");
        t.undo();
        t.alt_drag(p, vec2(0.0, -10.0));
        let v = t.lane_vals().1;
        assert!(v.len() == 3 && v[1].0 == 60 && v[1].1 > -2.0 && t.steps() == n + 1, "{v:?}");
        t.undo();
        // without ⌥ it is a rubber band
        t.drag(q, vec2(20.0, -8.0), "");
        assert_eq!((t.json() == b, t.steps()), (true, n));
        // locked: what is said
        t.locked("A1");
        let b = t.json();
        t.carry(p, vec2(0.0, -10.0), "");
        assert!(t.plate().to_lowercase().contains("lock"), "'{}'", t.plate());
        t.release();
        assert_eq!(t.json(), b);
        t.to(p);
        t.frames(2);
        assert!(t.hl.ui.hint().contains("locked"), "'{}'", t.hl.ui.hint());
        t.go("mods alt");
        t.click(p);
        t.go("mods");
        assert_eq!(t.json(), b, "⌥-click on a locked track");
    }
}
/// Fades by pulling their curve: along, the end of the fade follows; the clip does not move; a click is no edit.
#[test]
fn fades_are_pulled_by_their_curve() {
    for k in [1.0, 2.0] {
        for (audio, id) in [(true, 30u64), (false, 10)] {
            for out in [false, true] {
                let name = if out { "fade_out" } else { "fade_in" };
                let mut t = T::new(k);
                t.call("param_set", json!({"targets": [format!("clip:{id}")], "values": {name: "30f"}}));
                t.frames(2);
                let r = t.rect(id);
                let body = rect(r.x, r.y + 15.0, r.w, r.h - 15.0);
                // the middle of the curve of a linear fade; of a sound fade it is the curve of equal power
                let gain = |u: f32| if audio { (u as f64 * std::f64::consts::FRAC_PI_2).sin() as f32 } else { u };
                let w = 30.0 * t.ppf() as f32;
                for u in [0.35f32, 0.5, 0.7] {
                    let x = if out { r.r() - u * w } else { r.x + u * w };
                    let p = vec2(x, body.b() - gain(u) * body.h);
                    // in the middle there is the line of the sound: both are near; the nearer is meant
                    let frames = |t: &T| rate().to_frame_round(if out { t.clip(id).fade_out } else { t.clip(id).fade_in });
                    let d = t.px(if out { -6 } else { 6 });
                    let what = format!("{name} {} at {u} {k}x", if audio { "sound" } else { "picture" });
                    t.gesture(&what, p, d, "", |t| {
                        assert_eq!(frames(t), 36, "{what}: longer by what it was pulled");
                        assert_eq!(rate().to_frame_round(t.clip(id).start), 0, "{what}: the clip stays");
                    });
                    let (b, n) = (t.json(), t.steps());
                    t.click(p);
                    assert_eq!((t.json() == b, t.steps()), (true, n), "{what}: a click is no edit");
                    assert_eq!(t.sh.s.sub.lead, Some(Obj::Param(format!("clip:{id}.{name}").into())), "{what}");
                }
                // a hint that says what the line is
                let u = 0.5;
                let x = if out { r.r() - u * w } else { r.x + u * w };
                t.to(vec2(x, body.b() - gain(u) * body.h));
                t.frames(2);
                assert!(t.hl.ui.hint().contains("length"), "{}", t.hl.ui.hint());
                // locked says so and does not move anything
                t.locked(if audio { "A1" } else { "V1" });
                let b = t.json();
                t.carry(vec2(x, body.b() - gain(u) * body.h), t.px(6), "");
                assert!(t.plate().to_lowercase().contains("lock"), "'{}'", t.plate());
                t.release();
                assert_eq!(t.json(), b);
            }
        }
    }
}
/// The speed lane: a boundary is pulled; the segments are not, and say so; ⌥-click on the lane adds a boundary that leaves the picture as it is.
#[test]
fn the_speed_lane_answers() {
    for k in [1.0, 2.0] {
        let mut t = T::new(k);
        t.go("rclick edit/timeline/tracks/clip.12\nclick sub.menu.speed\nclick tl.speed_lane\nwait 0.1\nmouse 900 300");
        t.frames(2);
        let r = t.rect(12);
        let y = r.y + 15.0 + 9.0;
        // a segment
        let p = vec2(r.x + 140.0, y);
        let (b, n) = (t.json(), t.steps());
        for d in [vec2(0.0, -14.0), vec2(0.0, 14.0), t.px(12)] {
            t.carry(p, d, "");
            assert!(t.plate().to_lowercase().contains("boundar"), "what is said: '{}' for {d:?}", t.plate());
            t.release();
            assert_eq!((t.json() == b, t.steps()), (true, n), "a segment is not pulled, and the clip stays: {d:?}");
        }
        t.to(p);
        t.frames(2);
        assert!(t.hl.ui.hint().to_lowercase().contains("boundar"), "{}", t.hl.ui.hint());
        // ⌥-click adds a boundary; the picture stays what it was
        let before = t.clip(12);
        let pic = |c: &Clip| (0..12).map(|i| rate().to_frame_round(c.source_time(c.start + f(i * 10)))).collect::<Vec<_>>();
        t.go("mods alt");
        t.click(p);
        t.go("mods");
        let after = t.clip(12);
        assert!(after.remap.len() >= 3, "a boundary: {:?}", after.remap);
        assert_eq!((after.dur, pic(&after)), (before.dur, pic(&before)), "the picture stays what it was");
        assert_eq!(t.steps(), n + 1);
        // it is a boundary: it is pulled
        let at = after.remap[1].t - after.key_origin;
        let x = t.rect(12).x + (rate().to_frame_round(at) as f64 * t.ppf()) as f32;
        let s = t.steps();
        t.drag(vec2(x - 1.0, y), t.px(6), "");
        assert_eq!(t.steps(), s + 1, "pulled");
        t.undo();
        t.undo();
        // a click is no edit
        let (b, n) = (t.json(), t.steps());
        t.click(p);
        assert_eq!((t.json() == b, t.steps()), (true, n));
        // locked
        t.locked("V1");
        let b = t.json();
        t.carry(p, vec2(0.0, -14.0), "");
        assert!(t.plate().to_lowercase().contains("lock"), "'{}'", t.plate());
        t.release();
        assert_eq!(t.json(), b);
    }
}
/// Upright, the curve of a fade takes the bend that passes under the hand: fades of pictures have four of them, of sound five. Its length stays, and the clip.
#[test]
fn the_curve_of_a_fade_bends() {
    for k in [1.0, 2.0] {
        for (audio, id) in [(true, 30u64), (false, 10)] {
            for out in [false, true] {
                let name = if out { "fade_out" } else { "fade_in" };
                let mut t = T::new(k);
                t.call("param_set", json!({"targets": [format!("clip:{id}")], "values": {name: "30f"}}));
                t.frames(2);
                let r = t.rect(id);
                let body = rect(r.x, r.y + 15.0, r.w, r.h - 15.0);
                let w = 30.0 * t.ppf() as f32;
                let u = 0.35f32;
                let g = if audio { (u as f64 * std::f64::consts::FRAC_PI_2).sin() as f32 } else { u };
                let p = vec2(if out { r.r() - u * w } else { r.x + u * w }, body.b() - g * body.h);
                let bend = |t: &T| {
                    let c = t.clip(id);
                    if audio { c.audio.i(schemas::clip_audio(), if out { cae(1) } else { cae(0) }, Time::ZERO) } else { c.video.i(schemas::clip_video(), video_curve(), Time::ZERO) }
                };
                let frames = |t: &T| rate().to_frame_round(if out { t.clip(id).fade_out } else { t.clip(id).fade_in });
                let what = format!("{name} {} {k}x", if audio { "sound" } else { "picture" });
                // what passes there: the gain of every bend at 35 %
                let all: Vec<(i32, f32)> = if audio {
                    vec![(0, u), (2, 0.5 - 0.5 * (u * std::f32::consts::PI).cos()), (3, (1000f32.powf(u) - 1.0) / 999.0), (4, (1.0 + 9.0 * u).log10())]
                } else {
                    vec![(1, u * u * (3.0 - 2.0 * u)), (2, u * u), (3, u.sqrt())]
                };
                for (n, gain) in all {
                    let d = vec2(0.0, (g - gain) * body.h);
                    // less than the 4 pt that begin a drag can be reached by going further and coming back: not asked here
                    if d.y.abs() < 5.0 {
                        continue;
                    }
                    t.gesture(&format!("{what} to {n}"), p, d, "", |t| {
                        assert_eq!((bend(t), frames(t)), (n, 30), "{what}");
                        assert_eq!(t.span(id), if audio { (0, 300) } else { (0, 120) }, "{what}: the clip stays");
                    });
                }
                // a wobble beside the kept axis changes nothing of the other
                let up = (g - if audio { 0.0 } else { u.sqrt() }) * body.h;
                t.gesture(&format!("{what}, upright with a wobble"), p, vec2(9.0, up), "", |t| assert_eq!((bend(t), frames(t)), (3, 30), "{what}: upright"));
                let was = bend(&t);
                t.gesture(&format!("{what}, level with a wobble"), p, t.px(if out { -6 } else { 6 }) + vec2(0.0, -9.0), "", |t| assert_eq!((bend(t), frames(t)), (was, 36), "{what}: level"));
                // held: the bend is said, and the axis that is kept is drawn
                let d = vec2(1.0, (g - if audio { 0.0 } else { u.sqrt() }) * body.h);
                t.carry(p, d, "");
                t.frames(2);
                let plate = t.plate();
                assert!(plate.to_lowercase().contains(if audio { "exponential" } else { "logarithmic" }), "{what}: '{plate}'");
                assert!(t.hl.tree().nodes.iter().any(|n| n.path.ends_with("line.kept") && n.value == "upright"), "{what}: the kept axis");
                t.go("key esc");
                t.release();
                // ⌥ copies nothing: a fade is not a thing of points
                let clips = |t: &T| t.seq().tracks().map(|t| t.clips.len()).sum::<usize>();
                let (n, b) = (clips(&t), t.json());
                t.drag(p, t.px(if out { -6 } else { 6 }), "alt");
                assert_eq!((clips(&t), frames(&t), t.span(id).0), (n, 36, 0), "{what}: ⌥");
                t.undo();
                let s = t.steps();
                t.go("mods alt");
                t.click(p);
                t.go("mods");
                assert_eq!((t.json() == b, t.steps()), (true, s), "{what}: ⌥-click");
                // far off both axes both follow
                let d = vec2(t.px(if out { -8 } else { 8 }).x, (g - if audio { 0.0 } else { u.sqrt() }) * body.h);
                if d.x.abs() > 14.0 && d.y.abs() > 14.0 || d.x.abs() > 20.0 && d.y.abs() > 12.5 {
                    t.drag(p, d, "");
                    assert_eq!(bend(&t), 3, "{what}: both");
                    assert_eq!(frames(&t), 38, "{what}: both");
                }
            }
        }
    }
}
/// A curve that is too small to be pulled has no line, only its shade.
#[test]
fn a_fade_that_is_not_pulled_has_no_line() {
    let mut p = project();
    let id = p.active_sequence;
    Arc::make_mut(&mut p.seq_mut(id).unwrap().video[0]).clips.push(clip(14, 7, 330, 10));
    let mut t = T::with(2.0, Lang::En, p);
    t.call("param_set", json!({"targets": ["clip:12", "clip:14"], "values": {"fade_in": "9f"}}));
    t.to(vec2(900.0, 300.0));
    t.frames(2);
    for (id, line) in [(12u64, true), (14, false)] {
        let r = t.rect(id);
        assert_eq!(r.w >= 48.0, line, "{r:?}");
        let body = rect(r.x, r.y + 15.0, r.w, r.h - 15.0);
        let p = vec2(body.x + t.px(9).x * 0.6, body.b() - body.h * 0.6);
        // the brightest place around a place of the curve
        let (w, _) = t.hl.pixel_size();
        let px = t.hl.pixels().unwrap();
        let top = (-6i32..=6).flat_map(|dy| (-6i32..=6).map(move |dx| (dx, dy))).map(|(dx, dy)| px[(((p.y * 2.0) as i32 + dy) as usize * w as usize + ((p.x * 2.0) as i32 + dx) as usize) * 4 + 1]).max().unwrap();
        assert_eq!(top > 180, line, "clip {id}: {top}");
        t.to(p);
        t.frames(2);
        assert_eq!(t.hl.ui.hint().contains("curve"), line, "clip {id}: {}", t.hl.ui.hint());
        t.to(vec2(900.0, 300.0));
        t.frames(2);
    }
}
fn cae(out: usize) -> usize {
    let s = schemas::clip_audio();
    s.defs.iter().position(|d| d.id == ["fade_in_curve", "fade_out_curve"][out]).unwrap()
}
fn video_curve() -> usize {
    schemas::clip_video().defs.iter().position(|d| d.id == "fade_curve").unwrap()
}
/// A boundary of the speed lane changes the speed of the stretch before it. What follows stays, with T it moves; with and without a ramp.
#[test]
fn speed_boundaries_leave_what_follows() {
    for k in [1.0, 2.0] {
        for lang in [Lang::En, Lang::Zh] {
            for ramp in [false, true] {
                let mut t = T::touching(k, lang);
                let l = t.speed_lane();
                if ramp {
                    t.ramp();
                }
                let y = l.cy();
                let x = if ramp { t.x(240) } else { t.x(320) } - 1.0;
                let what = format!("{}, {k}x", if ramp { "ramp" } else { "one speed" });
                // shorter: the next clip stays where it is
                t.gesture(&what, vec2(x, y), t.px(-6), "", |t| {
                    assert_eq!((t.span(12), t.span(14)), ((200, 314), (320, 400)), "{what}: what follows stays");
                });
                // T: it moves
                t.go("keydown t");
                t.frames(20);
                t.drag(vec2(x, y), t.px(-6), "");
                t.go("keyup t");
                assert_eq!((t.span(12), t.span(14)), ((200, 314), (314, 394)), "{what}: T");
                t.undo();
                t.go("keydown t");
                t.frames(20);
                t.drag(vec2(x, y), t.px(6), "");
                t.go("keyup t");
                assert_eq!((t.span(12), t.span(14)), ((200, 326), (326, 406)), "{what}: T, longer");
                t.undo();
                // longer without T: there is no room, and that is said
                let (b, n) = (t.json(), t.steps());
                t.carry(vec2(x, y), t.px(6), "");
                let plate = t.plate();
                assert!(plate.contains(if lang == Lang::En { "No room" } else { "空间不足" }) && plate.contains('6'), "{what}: '{plate}'");
                t.release();
                assert_eq!((t.json() == b, t.steps()), (true, n), "{what}: nothing");
                assert_eq!((t.span(12), t.span(14)), ((200, 320), (320, 400)));
                // with room for a part, the part
                t.call("trim", json!({"op": "resize", "clip": "clip:12", "edge": "tail", "delta": "-4f", "linked": false}));
                assert_eq!(t.span(12).1, 316);
                let x = if ramp { x } else { t.x(316) - 1.0 };
                t.carry(vec2(x, y), t.px(10), "");
                assert!(t.plate().contains('6'), "{what}: '{}'", t.plate());
                t.release();
                if !ramp {
                    assert_eq!((t.span(12), t.span(14)), ((200, 320), (320, 400)), "{what}: up to what follows");
                } else {
                    assert_eq!((t.span(12).1 <= 320, t.span(14)), (true, (320, 400)), "{what}: up to what follows");
                }
            }
        }
    }
}
/// The first boundary of a ramp whose head was trimmed: what is seen of its stretch becomes longer and stays what is seen; one of a stretch that was trimmed
/// away is not there.
#[test]
fn boundaries_of_a_trimmed_ramp() {
    for k in [1.0, 2.0] {
        for (trimmed, seg) in [(10i64, 0usize), (55, 1)] {
            let mut t = T::new(k);
            t.ramp();
            t.call("trim", json!({"op": "resize", "clip": "clip:12", "edge": "head", "delta": format!("{trimmed}f"), "linked": false}));
            t.frames(2);
            let l = t.speed_lane();
            let was = t.clip(12);
            let src = |c: &Clip, n: i64| c.source_time(c.start + f(n)).secs();
            let first = src(&was, 0);
            let (from, boundary) = (200 + trimmed, if seg == 0 { 240 } else { 320 });
            assert_eq!(t.span(12), (from, 320));
            let seen = boundary - from;
            let p = vec2(t.x(boundary) - 1.0, l.cy());
            for d in [8i64, -8] {
                t.gesture(&format!("trimmed by {trimmed}, {d}"), p, t.px(d), "", |t| {
                    let now = t.clip(12);
                    assert_eq!(t.span(12), (from, 320 + d), "{trimmed} {d}");
                    assert!((src(&now, 0) - first).abs() < 1e-4, "{trimmed} {d}: its first frame stays: {} for {first}", src(&now, 0));
                    assert!((src(&now, seen + d) - src(&was, seen)).abs() < 1e-4, "{trimmed} {d}: what was at the boundary is there");
                    let want = was.speed_at(was.start + f(2)) * seen as f64 / (seen + d) as f64;
                    assert!((now.speed_at(now.start + f(2)) - want).abs() < 1e-3, "{trimmed} {d}: {} for {want}", now.speed_at(now.start + f(2)));
                    if seg == 0 {
                        assert!((now.speed_at(now.start + f(seen + d + 5)) - 0.5).abs() < 1e-3, "{trimmed} {d}: the next one keeps its speed");
                    }
                });
            }
            // at the head of the second stretch there is nothing to take: the first one was trimmed away
            if seg == 1 {
                t.to(vec2(t.x(from) + 1.0, l.cy()));
                t.frames(2);
                assert!(!t.hl.ui.hint().contains("changes the speed"), "{}", t.hl.ui.hint());
            }
        }
    }
}
/// Linked sound becomes longer with its picture: its neighbour counts for the room too.
#[test]
fn speed_boundaries_respect_the_sound() {
    for ramp in [false, true] {
        let mut p = project();
        let id = p.active_sequence;
        let q = p.seq_mut(id).unwrap();
        let k = Arc::make_mut(&mut q.video[0]);
        Arc::make_mut(&mut k.clips[1]).link = 5;
        let mut sound = clip(32, 7, 200, 120);
        Arc::make_mut(&mut sound).link = 5;
        q.audio.push(Arc::new(Track { id: 5, kind: TrackKind::Audio, clips: vec![sound, clip(34, 8, 324, 60)], ..Default::default() }));
        let mut t = T::with(2.0, Lang::En, p);
        let l = t.speed_lane();
        if ramp {
            t.ramp();
        }
        let y = l.cy();
        let x = if ramp { t.x(240) } else { t.x(320) } - 1.0;
        t.carry(vec2(x, y), t.px(10), "");
        let plate = t.plate();
        assert!(plate.contains("No room: 6"), "{ramp}: '{plate}'");
        t.release();
        assert_eq!((t.span(12), t.span(32), t.span(34)), ((200, 324), (200, 324), (324, 384)), "{ramp}");
    }
}
/// A boundary that is added leaves the picture as it is: in a stretch that holds, in one that runs backwards, on a reversed clip, near the ends.
#[test]
fn an_added_boundary_changes_no_picture() {
    let shown = |t: &T| {
        let c = t.clip(12);
        (0..120).map(|i| rate().to_frame(c.source_time(c.start + f(i)))).collect::<Vec<_>>()
    };
    let s = |n: i64| f(n).secs();
    for what in ["hold", "backwards", "reversed", "one speed"] {
        for at in [4i64, 30, 70, 115] {
            let mut t = T::new(2.0);
            let pts = match what {
                "hold" => Some(json!([{"t": 0.0, "src": s(100), "interp": "hold"}, {"t": s(60), "src": s(160), "interp": "linear"}, {"t": s(120), "src": s(220), "interp": "linear"}])),
                "backwards" => Some(json!([{"t": 0.0, "src": s(200), "interp": "linear"}, {"t": s(60), "src": s(140), "interp": "linear"}, {"t": s(120), "src": s(260), "interp": "linear"}])),
                _ => None,
            };
            match pts {
                Some(p) => drop(t.call("speed", json!({"op": "points", "clip": "clip:12", "points": p, "ripple": false}))),
                None if what == "reversed" => drop(t.call("speed", json!({"op": "set", "clips": ["clip:12"], "speed": 1.5, "reverse": true, "ripple": false, "keep_duration": true}))),
                None => {}
            }
            let l = t.speed_lane();
            let (before, n) = (shown(&t), t.clip(12).remap.len().max(2));
            t.go("mods alt");
            t.click(vec2(l.x + t.px(at).x + 2.0, l.cy()));
            t.go("mods");
            assert_eq!(t.clip(12).remap.len(), n + 1, "{what} at {at}: a boundary");
            assert_eq!(shown(&t), before, "{what} at {at}");
        }
    }
}
/// The last boundary is taken on both sides of the edge, in the speed lane only; above and below it are the trim and the roll.
#[test]
fn the_last_boundary_is_taken_on_both_sides() {
    for k in [1.0, 2.0] {
        for touching in [false, true] {
            let mut t = if touching { T::touching(k, Lang::En) } else { T::new(k) };
            let l = t.speed_lane();
            for dx in [-3.5f32, -1.0, 0.5, 1.5, 3.0] {
                let p = vec2(l.r() + dx, l.cy());
                t.to(p);
                t.frames(2);
                assert!(t.hl.ui.hint().contains("changes the speed"), "{touching} {dx}: {}", t.hl.ui.hint());
                let before = t.clip(12).speed;
                t.gesture(&format!("boundary at {dx}"), p, t.px(-10), "", |t| {
                    assert!(t.clip(12).speed > before * 1.05, "{touching} {dx}");
                });
            }
            // outside of the reach, and below the lane, it is the edge
            for p in [vec2(l.r() + 6.0, l.cy()), vec2(l.r() - 2.0, l.b() + 6.0), vec2(l.r() + 1.0, l.b() + 6.0)] {
                t.to(p);
                t.frames(2);
                assert!(!t.hl.ui.hint().contains("changes the speed"), "{touching} {p:?}: {}", t.hl.ui.hint());
            }
        }
    }
}
/// A boundary lights up where it is taken, nowhere else.
#[test]
fn a_boundary_lights_up_where_it_is_taken() {
    for k in [1.0, 2.0] {
        let mut t = T::new(k);
        let l = t.speed_lane();
        // nothing chosen: the outline of a chosen clip lies over its last boundary
        t.go("key escape\nkey escape");
        t.frames(2);
        let lum = |t: &mut T| {
            let T { hl, .. } = t;
            let (w, _) = hl.pixel_size();
            let px = hl.pixels().unwrap();
            let (x, y) = (((l.r() - 0.9) * k) as usize, ((l.y + 5.0) * k) as usize);
            let i = (y * w as usize + x) * 4;
            px[i] as i32 + px[i + 1] as i32 + px[i + 2] as i32
        };
        let mut at = |p: Vec2| {
            t.to(p);
            t.frames(3);
            lum(&mut t)
        };
        let away = at(vec2(l.x + 60.0, l.b() + 10.0));
        let taken = at(vec2(l.r() - 2.0, l.cy()));
        assert!(taken > away + 60, "taken: {taken}, at rest {away}");
        assert_eq!(at(vec2(l.r() + 2.0, l.cy())), taken, "from the other side");
        for (what, p) in [("body", vec2(l.r() - 2.0, l.b() + 8.0)), ("name", vec2(l.r() - 2.0, l.y - 6.0)), ("lane, away", vec2(l.x + 60.0, l.cy()))] {
            assert_eq!(at(p), away, "{what}");
        }
    }
}
/// With the speed lane open the line lies lower, and follows the hand as before.
#[test]
fn a_line_under_a_speed_lane_follows_the_hand() {
    let mut t = T::new(2.0);
    t.video_lanes();
    t.call("track", json!({"op": "set", "track": "V1", "values": {"height": 120}}));
    t.frames(2);
    let l = t.speed_lane();
    let r = t.rect(12);
    let body = rect(r.x, l.b(), r.w, r.b() - l.b());
    t.call("param_set", json!({"targets": ["clip:12"], "values": {"opacity": 80}}));
    t.frames(2);
    let y = |v: f32| body.b() - 2.0 - v / 100.0 * (body.h - 4.0);
    let p = vec2(r.x + 50.0, y(80.0));
    for d in [10.0f32, 20.0] {
        t.gesture("under the lane", p, vec2(0.0, d), "", |t| {
            let v = t.clip(12).video.float(schemas::clip_video(), "opacity", Time::ZERO);
            assert!((y(v) - (p.y + d)).abs() < 1.2, "{v}: the line is at {}, the hand at {}", y(v), p.y + d);
        });
    }
}
/// Locked tracks say so at the hand, on every line.
#[test]
fn locked_lines_say_so() {
    for (audio, id) in [(true, 30u64), (false, 10)] {
        for keyed in [false, true] {
            let mut t = T::new(2.0);
            if !audio {
                t.video_lanes();
            }
            if keyed {
                t.keyed(id, audio);
            }
            t.locked(if audio { "A1" } else { "V1" });
            let p = t.on_line(id, audio, 24);
            t.to(p);
            t.frames(2);
            assert!(t.hl.ui.hint().to_lowercase().contains("lock"), "{}", t.hl.ui.hint());
            let b = t.json();
            t.carry(p, vec2(0.0, 12.0), "");
            assert!(t.plate().to_lowercase().contains("lock"), "'{}'", t.plate());
            t.release();
            assert_eq!(t.json(), b);
            t.go("mods alt");
            t.click(p);
            t.go("mods");
            assert_eq!(t.json(), b, "⌥-click on a locked track");
        }
    }
}

/// With T a boundary of the speed lane moves what follows: the plate says how much, and which tracks stay (G-97 f).
#[test]
fn a_speed_that_ripples_says_what_moves() {
    for lang in [Lang::En, Lang::Zh] {
        let mut t = T::touching(1.0, lang);
        // sound behind the edit on a track that does not follow
        t.call("track", json!({"op": "add", "kind": "audio"}));
        t.call("place", json!({"source": {"media": "media:8", "in": "0s", "out": "2s"}, "mode": "overwrite", "at": "350f", "audio_track": "A2"}));
        t.call("track", json!({"op": "set", "track": "A2", "values": {"sync_lock": false}}));
        let l = t.speed_lane();
        let p = vec2(t.x(320) - 1.0, l.cy());
        t.go("keydown t");
        t.frames(20);
        t.carry(p, t.px(-6), "");
        let plate = t.plate();
        t.go("key esc\nkeyup t");
        t.release();
        let words = if lang == Lang::En { ["1 clip", "1 track", "A2"] } else { ["1 个片段", "1 条轨道", "A2"] };
        assert!(words[..2].iter().all(|w| plate.contains(w)), "{plate}");
        let _ = words[2];
    }
}
/// One act has one name, wherever it is done: a keyframe pulled out of a line, one that is set by ⌥, keyframes that are moved, a value that is changed.
#[test]
fn one_act_has_one_name() {
    let last = |t: &T| {
        let doc = &t.sh.s.app.engine.doc;
        doc.history()[doc.position().0].label.clone()
    };
    for (lang, pull, set, moved, volume, opacity) in [
        (Lang::En, "Pull out a keyframe", "Set keyframe", "Move keyframes", "Volume", "Opacity"),
        (Lang::Zh, "拉出关键帧", "设定关键帧", "移动关键帧", "音量", "不透明度"),
    ] {
        for (audio, id, param) in [(true, 30u64, volume), (false, 10, opacity)] {
            let mut t = T::told(1.0, lang);
            if !audio {
                t.video_lanes();
            }
            // a value without keyframes
            let p = t.on_line(id, audio, 24);
            t.drag(p, vec2(0.0, 14.0), "");
            assert_eq!(last(&t), format!("{param} · c{id}"));
            t.undo();
            // ⌥: a click, a pull
            t.go("mods alt");
            t.click(p);
            t.go("mods");
            assert!(last(&t).starts_with(&format!("{set} · ")) && last(&t).contains(param), "{}", last(&t));
            t.undo();
            t.alt_drag(p, vec2(0.0, 14.0));
            assert!(last(&t).starts_with(&format!("{pull} · ")) && last(&t).contains(param), "{}", last(&t));
            t.undo();
            // with keyframes: out of the line, one of them, the stretch between two
            t.keyed(id, audio);
            let p = t.on_line(id, audio, 60);
            t.drag(p, vec2(0.0, 12.0), "");
            assert!(last(&t).starts_with(&format!("{pull} · ")) && last(&t).contains(param), "{}", last(&t));
            t.undo();
            let q = t.on_line(id, audio, 30);
            t.drag(q, vec2(0.0, 12.0), "");
            assert!(last(&t).starts_with(&format!("{moved} · ")) && last(&t).contains(param), "{}", last(&t));
            t.undo();
            for (frame, mods) in [(30, ""), (90, "cmd")] {
                let q = t.on_line(id, audio, frame);
                t.go(&format!("mods {mods}"));
                t.click(q);
                t.go("mods");
            }
            // the bar says that it is the stretch
            t.to(p);
            t.frames(2);
            assert!(t.hl.ui.hint().contains(if lang == Lang::En { "two chosen" } else { "两个关键帧" }), "{}", t.hl.ui.hint());
            t.drag(p, vec2(0.0, 12.0), "");
            assert!(last(&t).starts_with(&format!("{moved} · ")) && last(&t).contains(param), "{}", last(&t));
        }
        // the automation of a track
        let mut t = T::told(1.0, lang);
        let l = t.lane();
        for (at, v) in [(30, -6.0), (90, 0.0)] {
            t.key("track:A1", "volume", at, json!(v));
        }
        t.frames(2);
        let y = |v: f32| l.y + 2.0 + (1.0 - pn_ui::core::value::fader_pos(v)) * (l.h - 4.0);
        t.drag(vec2(t.x(60), y(-3.0)), vec2(0.0, 8.0), "");
        assert!(last(&t).starts_with(&format!("{pull} · ")) && last(&t).contains("A1"), "{}", last(&t));
        t.undo();
        t.drag(vec2(t.x(30), y(-6.0)), vec2(0.0, 8.0), "");
        assert!(last(&t).starts_with(&format!("{moved} · ")) && last(&t).contains("A1"), "{}", last(&t));
    }
}

/// The keyframes of a vector lie on a line in the clip: where its axes have keyframes of their own one that is pulled along takes what every axis has there, with the way on
/// of each, and so does a copy; what the axes have elsewhere stays.
#[test]
fn keyframes_of_axes_are_pulled_along_in_the_clip() {
    let mut t = T::new(1.0);
    t.video_lanes();
    for (n, v) in [(30, [0, 100]), (60, [200, -80]), (90, [40, 10])] {
        t.key("clip:10", "position", n, json!(v));
    }
    t.call("keyframe", json!({"op": "separate", "target": "clip:10", "param": "position"}));
    t.call("keyframe", json!({"op": "edit", "edits": [{"target": "clip:10", "param": "position_x", "at": f(60).secs(), "ease": [0.9, 0, 0.1, 1]}, {"target": "clip:10", "param": "position_y", "at": f(60).secs(), "interp": "hold"}, {"target": "clip:10", "param": "position_y", "at": f(40).secs(), "add": true, "v": 7}]}));
    t.sh.s.sel.set([Obj::Clip(10)]);
    t.sh.s.set_sub(Obj::Param("clip:10.position".into()));
    t.frames(3);
    let own = |t: &T| {
        let c = t.clip(10);
        let l = |x: &Vec<Keyframe>| x.iter().map(|k| (rate().to_frame_round(c.start - c.key_origin + k.t), k.v[0], k.interp)).collect::<Vec<_>>();
        c.video.axes("position").map(|a| (l(&a[0]), l(&a[1]))).expect("the axes have keyframes of their own no more")
    };
    use Interp::*;
    let was = own(&t);
    assert_eq!(was.1, [(30, 100.0, Linear), (40, 7.0, Linear), (60, -80.0, Hold), (90, 10.0, Linear)]);
    let r = t.rect(10);
    let body = rect(r.x, r.y + 15.0, r.w, r.h - 15.0);
    let p = vec2(t.on_line(10, false, 60).x, body.cy());
    t.click(p);
    let (before, n) = (t.json(), t.steps());
    t.carry(p, t.px(6), "");
    t.release();
    let now = own(&t);
    assert_eq!(now.0, [(30, 0.0, Linear), (66, 200.0, Bezier), (90, 40.0, Linear)]);
    assert_eq!(now.1, [(30, 100.0, Linear), (40, 7.0, Linear), (66, -80.0, Hold), (90, 10.0, Linear)]);
    assert_eq!(t.steps(), n + 1, "one step");
    t.undo();
    assert_eq!(t.json(), before);
    // a copy
    t.carry(p, t.px(6), "alt");
    t.release();
    let now = own(&t);
    assert_eq!(now.0.iter().map(|k| (k.0, k.2)).collect::<Vec<_>>(), [(30, Linear), (60, Bezier), (66, Bezier), (90, Linear)]);
    assert_eq!(now.1.iter().map(|k| (k.0, k.2)).collect::<Vec<_>>(), [(30, Linear), (40, Linear), (60, Hold), (66, Hold), (90, Linear)]);
}
