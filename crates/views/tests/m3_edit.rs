//! M3 by hand: markers of clips, marks and placing, four points, destinations and auto-select, attributes, and what a plate says when an edit is
//! refused.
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
        T::told(p, Lang::En)
    }
    fn told(p: Project, lang: Lang) -> T {
        pn_ui::i18n::set_thread_lang(Some(lang));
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
    fn clip(&mut self) -> String {
        self.hl.ui.plat.clipboard_text().unwrap_or_default()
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
impl T {
    fn call(&mut self, tool: &str, a: Value) -> Value {
        let o = self.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"));
        self.frames(2);
        o.json
    }
    fn click(&mut self, p: Vec2) {
        self.press(p);
        self.release();
    }
    fn select(&mut self, o: Obj) {
        self.sh.s.sel.replace(o);
        self.sh.s.held = true;
        self.sh.s.sub.clear();
        self.frames(2);
    }
    fn head(&mut self, n: i64) {
        self.sh.s.place_playhead(f(n), false);
        self.frames(3);
    }
    fn playhead(&self) -> i64 {
        rate().to_frame_round(self.sh.s.f.t)
    }
    fn cmd(&mut self, id: &str) {
        self.go(&format!("command {id}"));
        self.frames(4);
    }
    fn plate(&self) -> String {
        self.hl.tree().nodes.iter().find(|n| n.path.ends_with("drag.words")).map(|n| n.label.clone()).unwrap_or_default()
    }
    fn ends(&self, end: &str) -> Vec<(String, Rect)> {
        self.hl.tree().nodes.iter().filter(|n| n.path.ends_with(end)).map(|n| (n.path.clone(), n.rect)).collect()
    }
    fn press_on(&mut self, end: &str) {
        let v = self.ends(end);
        let Some((_, r)) = v.last().cloned() else { panic!("{end} is not shown") };
        self.click(r.center());
        self.frames(3);
    }
    /// Clips of a track: start, end and first source frame.
    fn show(&self, label: &str) -> Vec<(i64, i64, i64)> {
        let s = self.seq();
        let t = s.tracks().find(|t| s.track_label(t.id) == label).unwrap_or_else(|| panic!("no {label}"));
        t.clips.iter().map(|c| (rate().to_frame_round(c.start), rate().to_frame_round(c.end()), rate().to_frame(c.source_time(c.start)))).collect()
    }
    fn markers(&self, clip: Id) -> Vec<(i64, Marker)> {
        let c = self.seq().clip(clip).unwrap().clone();
        c.markers.iter().map(|m| (rate().to_frame_round(edit::at(&c, m)), m.clone())).collect()
    }
    fn marker_at(&self, id: Id) -> Vec2 {
        self.node(&format!("edit/timeline/tracks/marker.{id}")).center()
    }
}
/// A timeline with room: V1 10 [0,48) 12 [48,96), nothing else, no marks. Media 7 has 80 frames and two sounds.
fn plain() -> Project {
    let mut p = project();
    let id = p.active_sequence;
    let m = Arc::make_mut(p.media.get_mut(&7).unwrap());
    m.info.duration = f(80);
    m.info.video[0].duration = f(80);
    m.info.video[0].frames = 80;
    m.info.audio = vec![AudioStream { track: 1, sample_rate: 48000, channels: 1, duration: f(80), ..Default::default() }; 2];
    let q = p.seq_mut(id).unwrap();
    q.markers.clear();
    (q.mark_in, q.mark_out) = (None, None);
    q.video = vec![track(1, TrackKind::Video, vec![clip(18, 0, 7, 3000, 48, 10)]), track(2, TrackKind::Video, vec![])];
    q.audio = vec![track(3, TrackKind::Audio, vec![]), track(4, TrackKind::Audio, vec![])];
    p
}
// ------------------------------------------------------------------ markers
#[test]
fn a_clip_marker_by_hand() {
    let mut t = T::new(project());
    t.select(Obj::Clip(16));
    t.head(220);
    t.cmd("marker.addClip");
    let v = t.markers(16);
    assert_eq!(v.iter().map(|m| m.0).collect::<Vec<_>>(), [220]);
    let id = v[0].1.id;
    assert_eq!(t.sh.s.sel.to_vec(), [Obj::Marker(id)], "it is selected");
    assert_eq!(t.seq().markers.len(), 1, "none on the timeline");
    // again: it opens, no twin
    t.select(Obj::Clip(16));
    t.cmd("marker.addClip");
    assert_eq!(t.markers(16).len(), 1);
    t.go("key escape");
    // pulled: it follows, stays in its clip, one step, Esc
    let p = t.marker_at(id);
    t.gesture("pulled", p, vec2(10.0 * PPF as f32, 0.0), "", |t| assert_eq!(t.markers(16)[0].0, 230));
    t.gesture("to the end", p, vec2(100.0 * PPF as f32, 0.0), "", |t| assert_eq!(t.markers(16)[0].0, 247, "it stays in its clip"));
    assert_eq!(t.at(16).1, 200, "the clip stays");
    // a click selects it and brings the playhead
    t.head(0);
    t.select(Obj::Clip(10));
    let n = t.steps().len();
    t.click(p);
    assert_eq!((t.sh.s.sel.to_vec(), t.playhead(), t.steps().len()), (vec![Obj::Marker(id)], 220, n));
    // the popover: name, note, keywords, length, colour
    t.go("command object.open");
    t.frames(4);
    for (field, text) in [("name", "Anna"), ("note", "take"), ("keywords", "laugh, anna, laugh")] {
        let (_, r) = t.ends(&format!("popup/{field}")).last().cloned().unwrap_or_else(|| panic!("{field}: {:?}", t.hl.tree().nodes.iter().filter(|n| n.path.contains("popup/")).map(|n| n.path.clone()).collect::<Vec<_>>()));
        t.click(r.center());
        t.go(&format!("key cmd+a\ntype {text}"));
        t.frames(2);
        t.go(if field == "note" { "key tab" } else { "key enter" });
        t.frames(3);
    }
    let (path, _) = t.ends("popup/length").last().cloned().expect("length");
    t.go(&format!("dblclick {path}"));
    t.frames(2);
    t.go("key cmd+a\ntype 12\nkey enter");
    t.frames(3);
    t.press_on("popup/pink");
    t.go("key escape");
    t.frames(3);
    let m = t.markers(16)[0].1.clone();
    assert_eq!((m.name.as_str(), m.note.as_str(), &m.keywords), ("Anna", "take", &vec!["laugh".to_string(), "anna".into()]));
    assert_eq!((rate().to_frame_round(m.dur), m.color), (12, LabelColor::Pink));
    // it moves with its clip
    let b = t.body(16);
    t.drag(b, vec2(20.0 * PPF as f32, 0.0), "");
    assert_eq!((t.at(16).1, t.markers(16)[0].0), (220, 240));
    t.undo();
    // it is one of those that navigation goes to, as the timeline's
    t.head(0);
    t.select(Obj::Clip(16));
    for want in [20, 220] {
        t.cmd("marker.next");
        assert_eq!(t.playhead(), want);
    }
    t.cmd("marker.prev");
    assert_eq!(t.playhead(), 20);
    // a locked track says why and keeps it
    t.call("track", json!({"op": "set", "track": "V1", "values": {"locked": true}}));
    let before = t.json();
    let p = t.marker_at(id);
    t.carry(p, vec2(20.0, 0.0), "");
    assert!(t.plate().to_lowercase().contains("lock"), "'{}'", t.plate());
    t.release();
    assert_eq!(t.json(), before);
    t.call("track", json!({"op": "set", "track": "V1", "values": {"locked": false}}));
    // deleted
    t.select(Obj::Marker(id));
    t.go("key backspace");
    t.frames(3);
    assert!(t.markers(16).is_empty() && t.has(16), "the marker, not the clip");
}
/// Chapters by hand: a marker becomes one and is none again, the picture is that at the playhead, a copy has both, the lines for a description are copied
/// and what is wrong with them is said.
#[test]
fn chapters_by_hand() {
    for lang in [Lang::En, Lang::Zh] {
        let mut t = T::told(project(), lang);
        let say = |t: &T, en: &str, zh: &str| {
            let all = t.hl.tree().nodes.iter().map(|n| format!("{} {} {}", n.path, n.label, n.value)).collect::<Vec<_>>().join("\n");
            assert!(all.contains(if lang == Lang::En { en } else { zh }), "{en}\n{all}");
        };
        t.call("marker", json!({"op": "remove", "id": format!("marker:{}", t.seq().markers[0].id)}));
        t.call("timeline", json!({"op": "set_range", "in": "", "out": ""}));
        let mut ids = vec![];
        for (at, name) in [(0, "one"), (240, "two"), (300, "")] {
            ids.push(t.call("marker", json!({"op": "add", "at": format!("{at}f"), "name": name}))["id"].as_u64().unwrap());
        }
        let chapter = |t: &T, i: usize| t.seq().markers.iter().find(|m| m.id == ids[i]).unwrap().chapter.clone();
        // nothing selected, a marker that is none: refused with the reason
        let before = t.json();
        t.sh.s.sel.clear();
        t.cmd("chapter.mark");
        t.select(Obj::Marker(ids[1]));
        t.cmd("chapter.picture");
        assert_eq!(t.json(), before);
        t.cmd("chapter.mark");
        assert!(chapter(&t, 1).is_some() && chapter(&t, 0).is_none());
        t.head(250);
        t.cmd("chapter.picture");
        assert_eq!(chapter(&t, 1).unwrap().thumb, f(10));
        t.call("marker", json!({"op": "set", "id": format!("marker:{}", ids[1]), "title": "Arrival"}));
        // the inspector has its rows
        t.frames(4);
        let shown: Vec<String> = t.hl.tree().nodes.iter().filter(|n| n.path.contains("inspector")).map(|n| n.value.clone()).collect();
        assert!(shown.iter().any(|v| v == "Arrival"), "{shown:?}");
        // a copy is a chapter too, with the picture as far behind it
        t.head(400);
        t.cmd("object.duplicate");
        let copy = t.seq().markers.iter().find(|m| m.t == f(400)).cloned().unwrap();
        assert_eq!((copy.chapter.unwrap(), copy.name.as_str()), (Chapter { title: "Arrival".into(), thumb: f(10) }, "two"));
        t.go("key cmd+z");
        t.frames(2);
        t.select(Obj::Marker(ids[1]));
        t.cmd("object.copy");
        t.head(500);
        t.cmd("object.paste");
        let copy = t.seq().markers.iter().find(|m| m.t == f(500)).cloned().unwrap();
        assert_eq!(copy.chapter.unwrap(), Chapter { title: "Arrival".into(), thumb: f(10) });
        t.go("key cmd+z");
        t.frames(2);
        // several: all become chapters, again and none is
        t.sh.s.sel.replace(Obj::Marker(ids[0]));
        for i in &ids[1..] {
            t.sh.s.sel.toggle(Obj::Marker(*i));
        }
        t.sh.s.held = true;
        t.frames(2);
        let steps = t.steps().len();
        t.cmd("chapter.mark");
        assert!((0..3).all(|i| chapter(&t, i).is_some()) && chapter(&t, 1).unwrap().title == "Arrival");
        assert_eq!(t.steps().len(), steps + 1, "one step");
        t.cmd("chapter.copy");
        assert_eq!(t.clip(), "0:00 one\n0:10 Arrival");
        say(&t, "1 shorter than 10 s", "1 个短于 10 秒");
        say(&t, "1 without a title", "1 个没有标题");
        t.cmd("chapter.mark");
        assert!((0..3).all(|i| chapter(&t, i).is_none()));
        // of a clip: not
        let on = t.call("marker", json!({"op": "add", "at": "20f", "clip": "clip:10"}))["id"].as_u64().unwrap();
        t.select(Obj::Marker(on));
        let before = t.json();
        t.cmd("chapter.mark");
        assert_eq!(t.json(), before);
        t.sh.s.sel.clear();
        // none and no names: nothing to copy
        for i in ids.clone() {
            t.call("marker", json!({"op": "remove", "id": format!("marker:{i}")}));
        }
        t.cmd("chapter.copy");
        assert_eq!(t.clip(), "0:00 one\n0:10 Arrival", "what was copied is still there");
    }
}
// ------------------------------------------------------------------ marks and placing
/// Source 20 to 60, timeline 150 to 198: the four points do not agree. What is asked, and what each answer does.
#[test]
fn four_points_are_asked_about() {
    let table: [(&str, (i64, i64, i64)); 5] =
        [("fit", (150, 198, 20)), ("ignore_source_out", (150, 198, 20)), ("ignore_source_in", (150, 198, 12)), ("ignore_range_out", (150, 190, 20)), ("ignore_range_in", (158, 198, 20))];
    for lang in [Lang::En, Lang::Zh] {
        for (k, want) in table {
            let mut t = T::told(plain(), lang);
            t.call("media_set", json!({"op": "mark", "ids": ["media:7"], "in": "20f", "out": "60f"}));
            t.call("timeline", json!({"op": "set_range", "in": "150f", "out": "198f"}));
            t.select(Obj::Media(7));
            let before = t.json();
            t.cmd("place.overwrite");
            assert_eq!(t.json(), before, "{k}: nothing is placed before the answer");
            let shown: Vec<String> = t.hl.tree().nodes.iter().filter(|n| n.path.contains("popup/")).map(|n| format!("{} {}", n.path, n.label)).collect();
            assert_eq!(table.iter().filter(|x| !t.ends(&format!("popup/{}", x.0)).is_empty()).count(), 5, "{shown:?}");
            if k == "fit" {
                assert!(shown.iter().any(|s| s.contains("83")), "the speed is said: {shown:?}");
            }
            t.press_on(&format!("popup/{k}"));
            let c = t.seq().video[0].clips[0].clone();
            assert_eq!(t.show("V1")[0], want, "{k}");
            assert_eq!(c.speed != 1.0, k == "fit", "{k}");
            assert!(t.ends("popup/fit").is_empty(), "{k}: the choice is over");
        }
        // Esc: nothing
        let mut t = T::told(plain(), lang);
        t.call("media_set", json!({"op": "mark", "ids": ["media:7"], "in": "20f", "out": "60f"}));
        t.call("timeline", json!({"op": "set_range", "in": "150f", "out": "198f"}));
        t.select(Obj::Media(7));
        let before = t.json();
        t.cmd("place.insert");
        t.go("key escape");
        t.frames(4);
        assert_eq!((t.json(), t.ends("popup/fit").len()), (before, 0));
    }
}
/// Three points need no question, and an out point of the timeline alone is met (back-timing).
#[test]
fn three_points_are_not_asked_about() {
    // (source in, out, timeline in, out) → V1
    for (marks, want) in [([Some(20), Some(60), None, Some(198)], (158, 198, 20)), ([Some(20), Some(60), Some(150), None], (150, 190, 20)), ([None, Some(60), Some(150), Some(198)], (150, 198, 12)), ([Some(20), Some(68), Some(150), Some(198)], (150, 198, 20))] {
        let mut t = T::new(plain());
        let s = |x: Option<i64>| json!(x.map_or(String::new(), |n| format!("{n}f")));
        t.call("media_set", json!({"op": "mark", "ids": ["media:7"], "in": s(marks[0]), "out": s(marks[1])}));
        t.call("timeline", json!({"op": "set_range", "in": s(marks[2]), "out": s(marks[3])}));
        t.head(10);
        t.select(Obj::Media(7));
        t.cmd("place.overwrite");
        assert_eq!(t.show("V1")[0], want, "{marks:?}");
        assert!(t.ends("popup/fit").is_empty());
    }
}
/// The cut nearest to the playhead on the tracks that the source goes to is shown, and `place.nearest` (⌥,) inserts there; no clip is split.
#[test]
fn the_nearest_cut_is_shown_and_taken() {
    let tc = |f: i64| format!("{:02}:{:02}:{:02}:{:02}", f / 86_400, f / 1440 % 60, f / 24 % 60, f % 24);
    for lang in [Lang::En, Lang::Zh] {
        let mut t = T::told(project(), lang);
        let caps = |t: &T| t.hl.tree().nodes.iter().find(|n| n.path.ends_with("/target_cut")).map(|n| (n.value.clone(), n.rect));
        t.head(60);
        assert!(caps(&t).is_none(), "no source, nothing to insert");
        t.select(Obj::Media(7));
        t.frames(2);
        for (head, cut) in [(60, 48), (72, 48), (73, 96), (96, 96), (170, 144), (173, 200), (10, 0)] {
            t.head(head);
            let (value, r) = caps(&t).unwrap_or_else(|| panic!("at {head}"));
            assert_eq!(value, format!("{} V1 A1", tc(cut)), "at {head}");
            let x = |id: Id| t.rect(id).x;
            if let Some(c) = t.seq().video[0].clips.iter().find(|c| c.start == f(cut)).filter(|_| cut < 1000) {
                // the left half of the caps at the beginning lies under the heads of the tracks
                let mid = if cut == 0 { r.x } else { r.x + r.w * 0.5 };
                assert!((mid - x(c.id)).abs() < 1.5, "at {head}: {r:?} {}", x(c.id));
            }
        }
        // one that is not in sight: which way it lies
        t.head(2000);
        let (value, r) = caps(&t).expect("the cut lies far off");
        assert_eq!(value, format!("{} V1 A1", tc(3000)));
        assert!(r.x > 1600.0 && r.r() < 1728.0, "at the right edge: {r:?}");
        // what lies on the tracks that the source goes to counts, and only that
        t.head(62);
        t.call("track", json!({"op": "set", "track": "V1", "values": {"target": false}}));
        t.call("track", json!({"op": "set", "track": "V2", "values": {"target": true}}));
        for a in ["A1", "A2"] {
            t.call("track", json!({"op": "set", "track": a, "values": {"target": false}}));
        }
        assert_eq!(caps(&t).unwrap().0, format!("{} V2", tc(60)));
        t.call("track", json!({"op": "set", "track": "V2", "values": {"locked": true}}));
        assert!(caps(&t).is_none_or(|c| !c.0.contains("V2")), "{:?}", caps(&t));
        for _ in 0..6 {
            t.go("key cmd+z");
            t.frames(2);
        }
        // marks of the timeline do not count for it: the cut does
        t.call("timeline", json!({"op": "set_range", "in": "5f", "out": "9f"}));
        t.call("media_set", json!({"op": "mark", "ids": ["media:7"], "in": "20f", "out": "60f"}));
        t.head(101);
        t.select(Obj::Media(7));
        t.frames(2);
        assert_eq!(caps(&t).unwrap().0, format!("{} V1 A1", tc(96)));
        let before: Vec<(Id, Time, Time)> = t.seq().tracks().flat_map(|k| &k.clips).map(|c| (c.id, c.dur, c.src_in)).collect();
        t.go("key alt+,");
        t.frames(4);
        assert!(t.ends("popup/fit").is_empty(), "four points are not asked about");
        assert_eq!(t.show("V1")[2], (96, 136, 20));
        assert_eq!(t.show("V1")[3], (136, 184, 196));
        let after: Vec<(Id, Time, Time)> = t.seq().tracks().flat_map(|k| &k.clips).map(|c| (c.id, c.dur, c.src_in)).collect();
        assert!(before.iter().all(|c| after.contains(c)) && after.len() == before.len() + 2, "{before:?} {after:?}");
        // the next one goes behind it: its end is the cut that is nearest to its last picture
        assert_eq!(caps(&t).unwrap().0, format!("{} V1 A1", tc(136)));
    }
}
/// Marks of the sound by command on both axes: the edit splits, both are cleared together.
#[test]
fn sound_is_marked_by_itself() {
    let mut t = T::new(plain());
    t.head(100);
    t.cmd("mark.in");
    t.head(139);
    t.cmd("mark.out");
    t.head(90);
    t.cmd("mark.soundIn");
    t.head(149);
    t.cmd("mark.soundOut");
    let q = t.seq();
    assert_eq!((q.mark_in, q.mark_out, q.sound_in, q.sound_out), (Some(f(100)), Some(f(140)), Some(f(90)), Some(f(150))));
    // they are ears of the ruler, pulled like the others, and leave those of the picture alone
    let ear = t.node("edit/timeline/ruler/sound_in");
    t.gesture("sound in", ear.center(), vec2(-5.0 * PPF as f32, 0.0), "", |t| {
        let q = t.seq();
        assert_eq!((q.mark_in, q.mark_out, q.sound_in, q.sound_out), (Some(f(100)), Some(f(140)), Some(f(85)), Some(f(150))));
    });
    t.call("media_set", json!({"op": "mark", "ids": ["media:7"], "in": "20f", "out": "60f"}));
    t.select(Obj::Media(7));
    t.cmd("place.overwrite");
    assert_eq!((t.show("V1")[0], t.show("A1")[0]), ((100, 140, 20), (90, 150, 10)));
    t.undo();
    // of the source: those of the timeline are cleared, all four with one command
    t.sh.s.sel.clear();
    t.frames(2);
    t.cmd("mark.clear");
    let q = t.seq();
    assert_eq!((q.mark_in, q.mark_out, q.sound_in, q.sound_out), (None, None, None, None));
    t.call("media_set", json!({"op": "mark", "ids": ["media:7"], "sound_in": "5f", "sound_out": "75f"}));
    t.head(200);
    t.sh.s.show_source(7);
    t.select(Obj::Media(7));
    t.frames(4);
    assert!(!t.ends("/sound").is_empty(), "the scrub bar of the source shows them");
    t.cmd("place.overwrite");
    assert_eq!((t.show("V1")[0], t.show("A1")[0]), ((200, 240, 20), (185, 255, 5)));
    // those of the source are cleared together, too
    t.select(Obj::Media(7));
    t.frames(2);
    t.cmd("mark.clear");
    let m = t.sh.s.app.engine.doc.snapshot().media[&7].clone();
    assert_eq!((m.mark_in, m.mark_out, m.sound_in, m.sound_out), (None, None, None, None));
}
// ------------------------------------------------------------------ destinations, auto-select
#[test]
fn auto_select_by_hand() {
    let mut t = T::new(project());
    // the button in the header, and the menu
    let b = t.node("edit/timeline/V1/auto_select").center();
    t.click(b);
    assert!(!t.seq().video[0].auto_select && t.seq().video[1].auto_select);
    assert_eq!(t.steps().len(), 2, "one step");
    // navigation passes over the edits of V1 (only V2 and sound count)
    t.call("track", json!({"op": "set", "track": "A1", "values": {"auto_select": false}}));
    t.call("track", json!({"op": "set", "track": "A2", "values": {"auto_select": false}}));
    t.go("key escape");
    t.frames(3);
    t.head(0);
    let mut way = vec![];
    for _ in 0..3 {
        t.go("key down");
        t.frames(3);
        way.push(t.playhead());
    }
    assert_eq!(&way[..2], [60, 84], "the edits of V2: {way:?}");
    // marks go around the clip on V2, not the one on V1 under the playhead, and not above when V2 has none
    t.head(70);
    t.cmd("mark.extent");
    assert_eq!((t.seq().mark_in, t.seq().mark_out), (Some(f(60)), Some(f(84))));
    t.call("track", json!({"op": "set", "track": "V1", "values": {"auto_select": true}}));
    t.call("track", json!({"op": "set", "track": "V2", "values": {"auto_select": false}}));
    t.go("key escape");
    t.frames(2);
    t.head(70);
    t.cmd("mark.extent");
    assert_eq!((t.seq().mark_in, t.seq().mark_out), (Some(f(48)), Some(f(96))), "V2 lies above and has no auto-select");
    // paste: from V2 onto V1
    t.select(Obj::Clip(20));
    t.go("key cmd+c");
    t.frames(2);
    t.go("key escape");
    t.head(300);
    t.go("key cmd+v");
    t.frames(4);
    assert!(t.show("V1").contains(&(300, 324, 200)) && t.show("V2").len() == 1, "{:?} {:?}", t.show("V1"), t.show("V2"));
}
/// The chips of a source in the headers are its destinations: pulled to another header, they land there, and the others stay where they were.
#[test]
fn destinations_by_hand() {
    let mut t = T::new(plain());
    t.sh.s.show_source(7);
    t.select(Obj::Media(7));
    t.frames(4);
    let chip = |t: &T, l: &str| t.hl.tree().nodes.iter().find(|n| n.path == format!("edit/timeline/{l}/stream")).map(|n| (n.label.clone(), n.rect));
    assert_eq!([chip(&t, "V1"), chip(&t, "A1"), chip(&t, "A2")].map(|c| c.map(|c| c.0)), [Some("V".into()), Some("A1".into()), Some("A2".into())]);
    // the first sound to A2: the second one takes its place
    let (from, to) = (chip(&t, "A1").unwrap().1.center(), t.node("edit/timeline/A2/header").center());
    t.drag(from, vec2(0.0, to.y - from.y), "");
    t.frames(4);
    let src = |t: &T| t.seq().tracks().map(|k| k.source).collect::<Vec<_>>();
    assert_eq!(t.seq().audio.iter().map(|k| k.source).collect::<Vec<_>>(), [2, 1], "{:?}", src(&t));
    assert_eq!([chip(&t, "A1"), chip(&t, "A2")].map(|c| c.map(|c| c.0)), [Some("A2".into()), Some("A1".into())]);
    t.head(100);
    t.cmd("place.overwrite");
    let s = t.seq();
    assert_eq!(s.audio.iter().map(|k| k.clips[0].stream).collect::<Vec<_>>(), [1, 0]);
    t.undo();
    // the menu: no sound on A1
    t.go("rclick edit/timeline/A1/header");
    t.frames(4);
    t.go(&format!("click {}", t.hl.tree().nodes.iter().find(|n| n.label == "Source track" && n.role == pn_ui::prelude::Role::MenuItem).map(|n| n.path.clone()).expect("the submenu")));
    t.frames(4);
    t.press_on("tl.dest.0");
    assert_eq!(t.seq().audio.iter().map(|k| k.source).collect::<Vec<_>>(), [0, 1]);
    t.select(Obj::Media(7));
    t.head(100);
    t.cmd("place.overwrite");
    assert_eq!((t.show("A1").len(), t.show("A2").len(), t.show("V1")[0].0), (0, 1, 100), "the second sound goes nowhere");
}
// ------------------------------------------------------------------ attributes
#[test]
fn attributes_by_hand() {
    let mut t = T::new(project());
    t.call("param_set", json!({"target": "clip:10", "values": {"opacity": 50, "rotation": 12}}));
    t.call("keyframe", json!({"op": "add", "target": "clip:10", "param": "zoom", "at": "5f", "value": [2, 2]}));
    t.call("param_set", json!({"target": "clip:16", "values": {"distort": 0.2, "crop_soft": 5}}));
    t.select(Obj::Clip(10));
    t.go("key cmd+c");
    t.frames(2);
    let cv = schemas::clip_video();
    let said = |t: &T, id: Id| {
        let c = t.seq().clip(id).unwrap().clone();
        (c.video.is_default("opacity"), c.video.is_default("rotation"), c.video.any_animated())
    };
    // pasted onto another: everything at once, then without the transform, then the keyframes alone
    t.select(Obj::Clip(16));
    t.go("key alt+cmd+v");
    t.frames(4);
    assert_eq!(said(&t, 16), (false, false, true));
    let n = t.steps().len();
    t.press_on("popup/obj.transform");
    assert_eq!(said(&t, 16), (false, true, false), "without the transform; {:?}", t.ends("obj.transform"));
    t.press_on("popup/obj.transform");
    t.press_on("popup/keyframes/only");
    assert_eq!(said(&t, 16), (true, true, true), "the keyframes alone");
    t.press_on("popup/keyframes/without");
    assert_eq!(said(&t, 16), (false, false, false), "values without keyframes");
    assert_eq!(t.steps().len(), n, "all of it is one step");
    t.go("key enter");
    t.frames(3);
    // onto many at once
    t.sh.s.sel.set(vec![Obj::Clip(14), Obj::Clip(20)]);
    t.sh.s.held = true;
    t.frames(2);
    t.go("key alt+cmd+v");
    t.frames(4);
    t.go("key escape");
    t.frames(3);
    assert_eq!((said(&t, 14), said(&t, 20)), ((true, true, false), (true, true, false)), "Esc takes it back");
    t.go("key alt+cmd+v");
    t.frames(4);
    t.go("key enter");
    t.frames(3);
    assert_eq!((said(&t, 14), said(&t, 20)), ((false, false, true), (false, false, true)), "many clips");
    // removed: what is chosen, the rest stays
    t.call("keyframe", json!({"op": "add", "target": "clip:16", "param": "zoom", "at": "205f", "value": [3, 3]}));
    t.select(Obj::Clip(16));
    let before = t.json();
    t.cmd("clip.removeAttributes");
    assert_eq!(t.json(), before, "nothing before something is chosen");
    t.call("param_set", json!({"target": "clip:16", "values": {"distort": 0.2, "crop_soft": 5}}));
    let others = |t: &T| ["distort", "crop_soft"].map(|i| t.seq().clip(16).unwrap().video.float(cv, i, Time::ZERO));
    t.press_on("popup/obj.composite");
    assert_eq!((said(&t, 16), others(&t)), ((true, false, true), [0.2, 5.0]), "what was not chosen stays");
    t.press_on("popup/obj.composite");
    t.press_on("popup/obj.transform");
    assert_eq!(said(&t, 16), (false, true, false));
    t.press_on("popup/keyframes/only");
    assert_eq!(said(&t, 16), (false, false, false), "only the keyframes of the transform");
    assert!(t.seq().clip(16).unwrap().video.float(cv, "rotation", Time::ZERO) == 12.0);
    t.go("key escape");
}
// ------------------------------------------------------------------ refusals
/// A plate speaks the language of the interface, whatever refuses: no English sentence, no word for agents.
#[test]
fn refusals_on_the_plate_are_in_the_language() {
    let han = |s: &str| s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
    let english = |s: &str| s.split(|c: char| !c.is_ascii_alphabetic()).any(|w| w.len() >= 4);
    let mut seen = vec![];
    for lang in [Lang::Zh, Lang::En] {
        // the speed lane, towards a clip that touches
        let mut t = T::told(project(), lang);
        let name = if lang == Lang::Zh { "速度" } else { "Speed" };
        let _ = name;
        t.go("rclick edit/timeline/tracks/clip.12\nclick sub.menu.speed\nclick tl.speed_lane\nwait 0.1\nmouse 900 300");
        t.frames(3);
        let r = t.rect(12);
        t.carry(vec2(r.r() - 2.0, r.y + 15.0 + 9.0), vec2(20.0 * PPF as f32, 0.0), "");
        let words = t.plate();
        t.release();
        seen.push(words.clone());
        match lang {
            Lang::Zh => assert!(han(&words) && !english(&words), "speed: '{words}'"),
            _ => assert!(!words.is_empty() && !words.contains("keep the duration"), "speed: '{words}'"),
        }
        // a keyframe's value by a command that refuses, a trim of a locked track, a marker outside: by the same words
        for (tool, a) in [
            ("speed", json!({"op": "set", "clips": ["clip:12"], "speed": 0.1, "ripple": false})),
            ("speed", json!({"op": "points", "clip": "clip:12", "points": [{"t": 0, "src": 0}], "ripple": false})),
            ("speed", json!({"op": "points", "clip": "clip:12", "points": [{"t": 0, "src": 0}, {"t": 2, "src": 900}], "ripple": false})),
            ("speed", json!({"op": "set", "clips": ["clip:12"], "speed": 500.0})),
            ("edit", json!({"op": "move", "clips": ["clip:10"], "dtrack": -3})),
            ("marker", json!({"op": "add", "clip": "clip:16", "at": "5f"})),
            ("place", json!({"source": "media:7", "mode": "overwrite", "range": {"in": "0f", "out": "0f"}})),
        ] {
            let phase = pn_ui::prelude::EditPhase::Begin;
            let e = t.sh.s.drag(phase, "x", tool, a.clone()).expect_err(&format!("{tool} {a}"));
            let _ = t.sh.s.drag(pn_ui::prelude::EditPhase::Cancel, "x", tool, json!({}));
            seen.push(e.clone());
            match lang {
                Lang::Zh => assert!(han(&e) && !english(&e) && e != "这里不能这样做", "{tool} {a}: '{e}'"),
                _ => assert!(!e.contains("op=") && !e.contains("clip:"), "{tool} {a}: '{e}'"),
            }
        }
    }
    assert!(seen.len() >= 14);
}

// ------------------------------------------------------------------ order, ranges, split edits
#[test]
fn neighbours_are_swapped_to_both_sides() {
    let mut t = T::new(project());
    let before = t.json();
    let order = |t: &T| (t.at(10).1, t.at(12).1, t.at(14).1, t.at(11).1, t.at(13).1, t.at(15).1);
    assert_eq!(order(&t), (0, 48, 96, 0, 48, 96));
    for (cmd, want) in [("clip.swap", (0, 96, 48, 0, 96, 48)), ("clip.swapPrevious", (48, 0, 96, 48, 0, 96))] {
        t.sh.s.sel.set(vec![Obj::Clip(12)]);
        t.sh.s.held = true;
        t.frames(2);
        let n = t.steps().len();
        t.hl.ui.run(cmd);
        t.frames(3);
        assert_eq!(order(&t), want, "{cmd}: with its sound");
        assert_eq!(t.steps().len(), n + 1);
        t.undo();
        assert_eq!(t.json(), before, "{cmd}");
    }
    // where nothing touches it there is nothing to swap with, and it says so
    t.sh.s.sel.set(vec![Obj::Clip(16)]);
    t.sh.s.held = true;
    t.frames(2);
    for cmd in ["clip.swap", "clip.swapPrevious"] {
        assert!(t.hl.ui.cmds.reason(cmd).is_some(), "{cmd}");
    }
    assert_eq!(t.json(), before);
    // linked selection off: the pictures alone, where the sounds do not follow
    t.sh.s.sel.set(vec![Obj::Clip(12)]);
    t.sh.s.held = true;
    t.sh.s.toggles.linked = false;
    t.sh.s.app.call(&Ctx::none(), "track", json!({"op": "set", "track": "A1", "values": {"sync_lock": false}})).unwrap();
    t.frames(2);
    t.hl.ui.run("clip.swap");
    t.frames(3);
    assert_eq!(order(&t), (0, 96, 48, 0, 48, 96));
}
#[test]
fn a_clip_dragged_to_a_cut_changes_the_order_only() {
    let mut t = T::new(project());
    let s = t.sh.s.app.engine.doc.snapshot().active_sequence;
    t.sh.s.app.engine.doc.edit("x", "", |p| {
        p.clip_mut(s, 14)?.head = Some(Transition { dur: f(8), ..Default::default() });
        Ok(())
    }).unwrap();
    t.frames(3);
    let content = |t: &T| {
        let s = t.seq();
        let mut v: Vec<Clip> = s.tracks().flat_map(|k| &k.clips).map(|c| Clip { start: Time::ZERO, ..Clip::clone(c) }).collect();
        v.sort_by_key(|c| c.id);
        v
    };
    let (before, long) = (content(&t), t.seq().duration());
    // the third clip to the first cut, by the upper third of the lane: what is there makes room
    t.sh.s.toggles.snap = true;
    t.sh.s.sel.set(vec![Obj::Clip(14)]);
    t.frames(2);
    let lane = t.rect(12);
    let a = t.body(14);
    t.press(a);
    let d = vec2(t.rect(12).x - t.rect(14).x, lane.y + lane.h * 0.15 - a.y);
    for i in 1..=8 {
        t.to(a + d * (i as f32 / 8.0));
    }
    t.release();
    assert_eq!((t.at(10).1, t.at(14).1, t.at(12).1), (0, 48, 96), "{:?}", t.steps());
    assert_eq!((t.at(11).1, t.at(15).1, t.at(13).1), (0, 48, 96), "with their sounds");
    assert_eq!((content(&t), t.seq().duration()), (before, long), "the same clips with the same transitions, as long as before");
}
#[test]
fn a_removed_range_is_pasted_back() {
    let mut t = T::new(project());
    let k = t.sh.s.app.clone();
    for at in ["12f", "60f"] {
        k.call(&Ctx::none(), "edit", json!({"op": "split", "at": at})).unwrap();
    }
    k.call(&Ctx::none(), "timeline", json!({"op": "set_range", "in": "12f", "out": "60f"})).unwrap();
    for (key, paste, gap) in [("alt+backspace", "cmd+v", true), ("alt+shift+backspace", "cmd+shift+v", false)] {
        t.frames(3);
        let show = |t: &T| t.seq().tracks().map(|k| k.clips.iter().map(|c| (c.media, c.start, c.dur, c.src_in)).collect::<Vec<_>>()).collect::<Vec<_>>();
        let (was, end) = (show(&t), t.at(18).1);
        t.go(&format!("key {key}"));
        t.frames(4);
        assert_eq!(t.at(18).1, if gap { end } else { end - 48 }, "{key}: {:?}", t.steps());
        assert!(!t.sh.s.app.clipboard().is_null(), "{key}");
        t.sh.s.place_playhead(f(12), false);
        t.frames(2);
        t.go(&format!("key {paste}"));
        t.frames(4);
        assert_eq!(show(&t), was, "{key}, {paste}: as before");
    }
}
/// A J cut is seen: over the part of the sound that has no picture of its own lies a bracket, and at the place where the picture begins a line.
#[test]
fn split_edits_are_drawn() {
    let split = |linked: bool, by: i64| {
        let mut p = project();
        let s = p.active_sequence;
        if by != 0 {
            p.clip_mut(s, 11).unwrap().dur = f(48 - by);
            let c = p.clip_mut(s, 13).unwrap();
            (c.start, c.dur, c.src_in) = (c.start - f(by), c.dur + f(by), c.src_in - f(by));
        }
        if !linked {
            for id in [10, 11, 12, 13] {
                p.clip_mut(s, id).unwrap().link = 0;
            }
        }
        let mut t = T::new(p);
        t.sh.s.sel.set(vec![]);
        t.go("mouse 5 5");
        t.frames(4);
        let (r, v) = (t.rect(13), t.rect(10));
        let px = t.hl.pixels().unwrap();
        (px, t.hl.pixel_size().0 as usize, r, v)
    };
    // what differs in the lower part of a clip, in points from its left edge
    let differ = |a: &(Vec<u8>, usize, Rect, Rect), b: &(Vec<u8>, usize, Rect, Rect), r: Rect| -> Vec<(i32, i32)> {
        let w = a.1;
        let (x0, x1, y0, y1) = ((r.x * 2.0) as usize, (r.r() * 2.0) as usize, ((r.y + 18.0) * 2.0) as usize, ((r.b() - 1.0) * 2.0) as usize);
        (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .filter(|(x, y)| (0..3).any(|k| a.0[(y * w + x) * 4 + k].abs_diff(b.0[(y * w + x) * 4 + k]) > 12))
            .map(|(x, y)| (x as i32 - x0 as i32, y as i32 - y0 as i32))
            .collect()
    };
    // twelve frames are 48 pt, 96 device pixels
    let (on, off) = (split(true, 12), split(false, 12));
    let sound = differ(&on, &off, on.2);
    assert!(!sound.is_empty(), "a split edit is seen on the sound");
    assert!(sound.iter().all(|(x, _)| (-2..=98).contains(x)), "only where the sound goes alone: {:?}", sound.iter().map(|p| p.0).max());
    let cols = |v: &[(i32, i32)], a: i32, b: i32| v.iter().filter(|p| (a..=b).contains(&p.0)).map(|p| p.1).collect::<std::collections::BTreeSet<_>>().len();
    assert!(cols(&sound, 92, 97) > 3 * cols(&sound, 20, 60), "a line where the picture begins, a bracket from there");
    assert!(sound.iter().filter(|p| (4..90).contains(&p.0)).map(|p| p.0).collect::<std::collections::BTreeSet<_>>().len() > 80, "all along");
    // on the picture that goes on without its sound as well
    let picture = differ(&on, &off, on.3);
    assert!(!picture.is_empty() && picture.iter().all(|(x, _)| *x >= 36 * 8 - 4), "{:?}", picture.iter().map(|p| p.0).min());
    // a straight cut has none of it
    let (on, off) = (split(true, 0), split(false, 0));
    assert!(differ(&on, &off, on.2).is_empty() && differ(&on, &off, on.3).is_empty());
}
/// A line lies where a clip simply goes on, and there only: it is drawn on exactly the edits that can be joined.
#[test]
fn through_edits_are_drawn() {
    // the picture around the edit of 10 and 12 of a project that is changed so
    let edit = |how: &dyn Fn(&mut Project)| {
        let mut p = project();
        let s = p.active_sequence;
        // (thumbnails and names are the same whatever the clips show)
        for id in [10, 11, 12, 13] {
            p.clip_mut(s, id).unwrap().name = "c".into();
        }
        how(&mut p);
        let joins = pn_model::edit::join_through(&mut p.clone(), s, 10).is_ok();
        let mut t = T::new(p);
        t.sh.s.sel.set(vec![]);
        t.go("mouse 5 5");
        t.frames(4);
        let (r, px, w) = (t.rect(12), t.hl.pixels().unwrap(), t.hl.pixel_size().0 as usize);
        let (x, y0, y1) = ((r.x * 2.0) as usize, ((r.y + 22.0) * 2.0) as usize, ((r.b() - 4.0) * 2.0) as usize);
        let cut: Vec<u8> = (y0..y1).flat_map(|y| px[(y * w + x - 12) * 4..(y * w + x + 12) * 4].to_vec()).collect();
        (cut, joins)
    };
    let one = |how: &dyn Fn(&mut Clip, &mut Clip)| {
        edit(&|p: &mut Project| {
            let s = p.active_sequence;
            let (mut a, mut b) = (p.clip_mut(s, 10).unwrap().clone(), p.clip_mut(s, 12).unwrap().clone());
            how(&mut a, &mut b);
            *p.clip_mut(s, 10).unwrap() = a;
            *p.clip_mut(s, 12).unwrap() = b;
        })
    };
    let near = |a: &[u8], b: &[u8]| a.iter().zip(b).filter(|(x, y)| x.abs_diff(**y) > 12).count();
    let (with, joins) = one(&|_, _| {});
    let (without, not) = one(&|_, b| b.src_in = f(149));
    assert!(joins && !not);
    assert!(near(&with, &without) > 100, "the mark of a through edit is seen: {}", near(&with, &without));
    type How = &'static dyn Fn(&mut Clip, &mut Clip);
    let cases: [(&str, How); 11] = [
        ("a frame before", &|_, b| b.src_in = f(147)),
        ("another recording", &|_, b| b.media = 8),
        ("another stream of it", &|_, b| b.stream = 1),
        ("one is frozen", &|_, b| b.freeze = true),
        ("one is reversed", &|_, b| b.reverse = true),
        ("both are the same frame", &|a, b| (a.freeze, b.freeze, b.src_in) = (true, true, a.src_in)),
        ("both are frozen on other frames", &|a, b| (a.freeze, b.freeze) = (true, true)),
        ("reversed, the right one before the left", &|a, b| (a.reverse, b.reverse, a.src_in, b.src_in) = (true, true, f(148), f(100))),
        ("reversed, in the order of the media", &|a, b| (a.reverse, b.reverse) = (true, true)),
        ("faster", &|a, b| (a.speed, b.speed, b.src_in) = (2.0, 2.0, f(196))),
        ("faster, as if it were not", &|a, b| (a.speed, b.speed) = (2.0, 2.0)),
    ];
    let mut seen = [0, 0];
    for (name, how) in cases {
        let (px, joins) = one(how);
        // (frozen and reversed clips have other badges, all in the strip above)
        let drawn = near(&px, &with) < near(&px, &without);
        assert_eq!(drawn, joins, "{name}: {} from the mark, {} from none", near(&px, &with), near(&px, &without));
        seen[drawn as usize] += 1;
    }
    assert!(seen[0] >= 5 && seen[1] >= 3, "{seen:?}");
    // what lies on an edit hides nothing that goes on
    let lies: [(&str, How); 3] =
        [("a transition", &|_, b| b.head = Some(Transition { dur: f(2), ..Default::default() })), ("a fade out", &|a, _| a.fade_out = f(1)), ("a fade in", &|_, b| b.fade_in = f(1))];
    for (name, how) in lies {
        let (_, joins) = one(how);
        let (a, b) = {
            let mut p = project();
            let s = p.active_sequence;
            let (mut a, mut b) = (p.clip_mut(s, 10).unwrap().clone(), p.clip_mut(s, 12).unwrap().clone());
            how(&mut a, &mut b);
            (a, b)
        };
        assert!(!joins && !pn_views::timeline::continuous(&a, &b), "{name}");
    }
}
/// `E` brings every selected edit to the playhead in one step, `⇧E` takes along what follows, `⌥E` moves that edge alone; what stopped before is said.
#[test]
fn chosen_edits_are_extended_to_the_playhead() {
    let start = |at: i64, sel: &[Obj]| {
        let mut t = T::new(project());
        t.sh.s.playback().seek(f(at), false);
        t.go("mouse 5 5");
        t.sh.s.sel.set(sel.to_vec());
        t.frames(3);
        t
    };
    // two at once: the cut of 10 and 12 to the playhead, the end of 20 as well (its media ends far behind)
    let mut t = start(70, &[Obj::Cut(12, pn_views::objects::Edge::Head), Obj::Cut(20, pn_views::objects::Edge::Tail)]);
    let (was, n) = (t.json(), t.steps().len());
    t.go("key e");
    t.frames(2);
    assert_eq!((t.at(10).2, t.at(12).1, t.at(11).2, t.at(13).1, t.at(20).2), (70, 70, 70, 70, 70), "pictures and sounds");
    assert_eq!(t.steps().len(), n + 1);
    t.undo();
    assert_eq!(t.json(), was);
    // the kinds, on one
    let mut t = start(70, &[Obj::Cut(12, pn_views::objects::Edge::Head)]);
    t.go("key shift+e");
    t.frames(2);
    assert_eq!((t.at(10), t.at(12), t.at(14).1), (("V1".into(), 0, 48), ("V1".into(), 48, 74), 74), "a ripple of 22 frames");
    t.undo();
    t.go("key alt+e");
    t.frames(2);
    assert_eq!((t.at(10), t.at(12), t.at(14).1), (("V1".into(), 0, 48), ("V1".into(), 70, 96), 96), "a gap");
    t.undo();
    assert_eq!(t.json(), was);
    // the media of 18 ends 232 frames behind it (480 in all, shown from 100 to 148 of them)
    let mut t = start(3600, &[Obj::Cut(18, pn_views::objects::Edge::Tail)]);
    t.go("key e");
    t.frames(2);
    assert_eq!(t.at(18).2, 3000 + 380);
    let said = t.sh.s.notices.iter().map(|n| n.text.clone()).collect::<Vec<_>>().join("\n");
    assert!(said.contains("1 of 1 stopped before the playhead"), "{said}");
}
/// A subclip is made of a media item between its marks and of a clip by what it uses, between in and out where they lie on it; its limits can be lifted.
#[test]
fn subclips_are_made_by_hand() {
    let mut t = T::new(project());
    let limits = |t: &T| -> Vec<(Id, i64, i64)> {
        let p = t.sh.s.app.engine.doc.snapshot();
        p.media.values().filter_map(|m| m.limit.map(|l| (m.id, rate().to_frame(l[0]), rate().to_frame(l[1])))).collect()
    };
    t.select(Obj::Media(7));
    assert_eq!(t.hl.ui.cmds.reason("media.subclip"), Some("Mark in and out first"));
    t.call("media_set", json!({"op": "mark", "ids": ["media:7"], "in": "30f", "out": "90f"}));
    t.frames(2);
    t.cmd("media.subclip");
    t.frames(2);
    assert_eq!(limits(&t).iter().map(|x| (x.1, x.2)).collect::<Vec<_>>(), [(30, 90)]);
    let sub = limits(&t)[0].0;
    // in and out lie elsewhere: all that the clip uses; its sound is not another one
    let twelve = [Obj::Clip(12), Obj::Clip(13)];
    t.sh.s.sel.set(twelve.to_vec());
    t.frames(2);
    t.cmd("media.subclip");
    t.frames(2);
    assert_eq!(limits(&t).iter().map(|x| (x.1, x.2)).collect::<Vec<_>>(), [(30, 90), (148, 196)]);
    // on the clip: from in to out
    t.call("timeline", json!({"op": "set_range", "in": "60f", "out": "80f"}));
    t.sh.s.sel.set(twelve.to_vec());
    t.frames(2);
    let n = t.steps().len();
    t.cmd("media.subclip");
    t.frames(2);
    assert_eq!((limits(&t).iter().map(|x| (x.1, x.2)).collect::<Vec<_>>(), t.steps().len()), (vec![(30, 90), (148, 196), (160, 180)], n + 1));
    // lifted
    t.select(Obj::Media(8));
    assert!(t.hl.ui.cmds.reason("media.subclipLift").is_some());
    t.select(Obj::Media(sub));
    t.cmd("media.subclipLift");
    t.frames(2);
    assert_eq!(limits(&t).iter().map(|x| (x.1, x.2)).collect::<Vec<_>>(), [(148, 196), (160, 180)]);
}
/// The pool counts what is used as the commands do, and what is unused is the same list; an item says which parts of it are used.
#[test]
fn use_is_shown_as_it_is_counted() {
    let mut p = project();
    // one that nothing uses, a sound that was recorded beside the shots, and one beside a shot that nobody uses
    for (id, video) in [(9, true), (50, false), (51, false)] {
        p.media.insert(id, media(id, 480, video));
    }
    Arc::make_mut(p.media.get_mut(&7).unwrap()).synced = vec![SyncedSound { media: 50, ..Default::default() }];
    Arc::make_mut(p.media.get_mut(&9).unwrap()).synced = vec![SyncedSound { media: 51, ..Default::default() }];
    let mut t = T::new(p);
    t.sh.s.page = Page::Media;
    t.frames(4);
    let unused: Vec<String> = t.call("media_usage", json!({"op": "unused"}))["media"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(unused, ["A009", "A051"]);
    t.hl.ui.post(pn_views::browser::pool::OpenBin(pn_views::browser::catalog::smart::UNUSED));
    t.frames(6);
    let shown = |t: &T| -> Vec<String> {
        let mut v: Vec<String> = t.hl.tree().nodes.iter().filter(|n| n.path.contains("pool/grid/rows/") && n.label.starts_with('A')).map(|n| n.label.clone()).collect();
        v.sort();
        v.dedup();
        v
    };
    assert_eq!(shown(&t), ["A009", "A051"]);
    assert_eq!(t.sh.s.media.automatic.get(&pn_views::browser::catalog::smart::UNUSED), Some(&2));
    // (10 with 11, 12 with 13, 14 with 15, 16, 18 and 20 show it; the sound beside it as often)
    t.select(Obj::Media(7));
    t.frames(4);
    let fact = |t: &T, key: &str| t.hl.tree().nodes.iter().find(|n| n.path.ends_with(key)).map(|n| n.value.clone()).unwrap_or_else(|| panic!("{key}: {}", t.hl.dump()));
    let v = fact(&t, "usage/count");
    assert!(v.contains("×6"), "{v}");
    // 100 to 244 and, of 20, 200 to 224; 16 and 18 show 100 to 148 again
    let v = fact(&t, "usage/r0");
    assert!(v.contains("00:00:04:04 – 00:00:10:04"), "{v}");
    t.select(Obj::Media(50));
    t.frames(4);
    assert!(fact(&t, "usage/count").contains("×6"));
    t.select(Obj::Media(9));
    t.frames(4);
    assert!(fact(&t, "usage/count").contains("×0"));
    // what is no longer recorded beside a shot is used by nothing
    t.call("media_sync", json!({"op": "detach", "ids": ["media:7"]}));
    t.frames(6);
    assert_eq!(shown(&t), ["A009", "A050", "A051"]);
}
/// One press plays footage of another rate frame by frame, on the timeline and in the pool, and one takes it back.
#[test]
fn footage_is_conformed_by_one_press() {
    let mut p = project();
    let fast = FrameRate::new(120, 1);
    let m = Arc::make_mut(p.media.get_mut(&7).unwrap());
    (m.info.video[0].rate, m.info.video[0].frames, m.info.video[0].duration, m.info.duration) = (fast, 2400, fast.from_frame(2400), fast.from_frame(2400));
    m.info.audio[0].duration = fast.from_frame(2400);
    let mut t = T::new(p);
    t.select(Obj::Media(8));
    assert_eq!(t.hl.ui.cmds.reason("media.conform"), Some("Already the rate of the timeline"));
    t.select(Obj::Media(7));
    let was = t.json();
    t.cmd("media.conform");
    let conform = |t: &T| t.sh.s.app.engine.doc.snapshot().media[&7].decode.conform;
    assert_eq!(conform(&t), Some(rate()));
    t.cmd("media.conform");
    assert_eq!(conform(&t), None);
    t.undo();
    t.undo();
    assert_eq!(t.json(), was);
    // the last clip of V1: two seconds of it become ten, with its sound where it has one
    t.sh.s.sel.set(vec![Obj::Clip(18)]);
    t.frames(2);
    let n = t.steps().len();
    t.cmd("media.conform");
    let c = t.seq().clip(18).unwrap().clone();
    assert_eq!((c.speed, c.preserve_pitch, rate().to_frame_round(c.dur), t.steps().len()), (0.2, false, 240, n + 1));
    t.cmd("media.conform");
    let c = t.seq().clip(18).unwrap().clone();
    assert_eq!((c.speed, c.preserve_pitch, rate().to_frame_round(c.dur)), (1.0, true, 48));
}
/// The keyboard chooses edits and clips: the nearest, the ones beside them, their sides, picture and sound, and what was chosen before; what it does not
/// find it says, and nothing of it is an edit.
#[test]
fn edits_and_clips_are_chosen_by_keys() {
    use pn_views::objects::Edge::{Head, Tail};
    let cut = |t: &T| -> Vec<Obj> {
        let mut v = t.sh.s.sel.to_vec();
        v.sort_by_key(|o| format!("{o:?}"));
        v
    };
    let mut t = T::new(project());
    t.sh.s.playback().seek(f(45), false);
    t.go("mouse 5 5");
    t.frames(3);
    let n = t.steps().len();
    let both = |t: &T| {
        let mut v = vec![Obj::Cut(10, Tail), Obj::Cut(12, Head)];
        v.sort_by_key(|o| format!("{o:?}"));
        assert_eq!(cut(t), v);
    };
    assert_eq!(t.hl.ui.cmds.reason("selection.side"), Some("No edit point is selected"));
    t.go("key shift+p");
    t.frames(2);
    both(&t);
    // the sides in turn
    t.go("key shift+h");
    assert_eq!(cut(&t), [Obj::Cut(10, Tail)]);
    t.go("key shift+h");
    assert_eq!(cut(&t), [Obj::Cut(12, Head)]);
    t.go("key shift+h");
    both(&t);
    // picture and sound: 10 and 12 have sound of their own, 11 and 13
    let mut seen = vec![];
    for _ in 0..4 {
        t.go("key alt+h");
        seen.push(cut(&t));
    }
    assert!(seen[0] == [Obj::Cut(11, Tail), Obj::Cut(13, Head)] || seen[0].len() == 4, "{seen:?}");
    assert!(seen.iter().any(|v| v.len() == 4) && seen.iter().any(|v| *v == [Obj::Cut(11, Tail), Obj::Cut(13, Head)]) && seen.iter().any(|v| *v == [Obj::Cut(10, Tail), Obj::Cut(12, Head)]), "{seen:?}");
    // the next and the one before, with the same side
    t.sh.s.sel.set(vec![Obj::Cut(12, Head)]);
    t.frames(2);
    t.go("key up");
    assert_eq!(cut(&t), [Obj::Cut(10, Head)]);
    t.go("key down");
    t.go("key down");
    let far = cut(&t);
    assert!(far != [Obj::Cut(12, Head)] && far.len() <= 2, "{far:?}");
    // across tracks and back
    t.sh.s.sel.set(vec![Obj::Cut(10, Tail), Obj::Cut(12, Head)]);
    t.frames(2);
    t.go("key alt+down");
    let below = cut(&t);
    let sound = t.seq().find(match below[0] { Obj::Cut(c, _) => c, _ => 0 }).map(|x| x.0.kind);
    assert_eq!(sound, Some(TrackKind::Audio), "{below:?}");
    t.go("key alt+up");
    both(&t);
    // the clip at the playhead, the one above it
    t.sh.s.sel.clear();
    t.frames(2);
    t.go("key shift+d");
    let c = t.sh.s.sel.to_vec();
    assert!(matches!(c[..], [Obj::Clip(_)]), "{c:?}");
    // what was chosen before, and back
    t.go("key shift+p");
    t.frames(2);
    let e = cut(&t);
    t.go("key shift+r");
    t.frames(2);
    assert_eq!(t.sh.s.sel.to_vec(), c);
    t.go("key shift+r");
    t.frames(2);
    assert_eq!(cut(&t), e);
    // at the end there is none: it stays, and is said
    t.sh.s.sel.set(vec![Obj::Cut(18, Tail)]);
    t.frames(2);
    for _ in 0..8 {
        t.go("key alt+up");
    }
    let top = cut(&t);
    t.go("key alt+up");
    assert!(cut(&t) == top && t.hl.ui.said().is_some_and(|s| s.0.contains("nothing there")), "{:?}", t.hl.ui.said());
    assert_eq!(t.steps().len(), n, "nothing of it is an edit");
}

// ------------------------------------------------------------------ the reel
/// fast-source-reel by hand: a bin is one continuous clip on the source side, in its orders; every place of it is a clip and a time of it; in and out go over
/// clips, and what is placed is the part of each one between them.
#[test]
fn a_bin_is_seen_as_one_clip() {
    let r50 = FrameRate::new(50, 1);
    for lang in [Lang::En, Lang::Zh] {
        let mut p = plain();
        for (id, name, rate, n, tc, cam) in [(21u64, "B2", rate(), 100i64, 5000i64, "Zf"), (22, "B10", r50, 50, 100, "A7R"), (23, "a1", rate(), 30, 9000, "Zf")] {
            let mut m = MediaItem::clone(&media(id, n, true));
            m.name = name.into();
            m.info.duration = rate.from_frame(n);
            let v = &mut m.info.video[0];
            (v.rate, v.frames, v.duration) = (rate, n, rate.from_frame(n));
            m.info.audio[0].duration = rate.from_frame(n);
            (m.info.start_tc, m.info.tc_rate) = (Some(tc), Some(rate));
            m.info.meta.insert("camera.model".into(), cam.into());
            p.media.insert(id, Arc::new(m));
        }
        let mut t = T::told(p, lang);
        let bin = t.call("media_set", json!({"op": "bin_create", "name": "Reel"}))["bin"].as_u64().unwrap();
        t.call("media_set", json!({"op": "bin_move", "ids": ["media:21", "media:22", "media:23"], "bin": format!("bin:{bin}")}));
        t.select(Obj::Bin(bin));
        t.cmd("reel.name");
        assert_eq!(t.sh.s.axis(), pn_views::Axis::Source);
        let order = |t: &T| t.sh.s.source.reel.as_ref().unwrap().pieces.iter().map(|x| x.media).collect::<Vec<_>>();
        assert_eq!(order(&t), [23, 21, 22], "a1, B2, B10");
        let pb = t.sh.s.app.engine.source.clone();
        let total = f(30) + f(100) + r50.from_frame(50);
        assert_eq!(t.sh.s.source_item().unwrap().info.duration, total);
        assert_eq!(pb.sequence().unwrap().duration(), total);
        // every frame of every clip is one place, and that place is this frame again; the viewer names the clip
        let mut at = Time::ZERO;
        for (id, name, rate, n) in [(23u64, "a1", rate(), 30i64), (21, "B2", rate(), 100), (22, "B10", r50, 50)] {
            for k in [0, 1, n / 2, n - 1] {
                let (m, inside) = t.sh.s.reel_at(at + rate.from_frame(k)).unwrap();
                assert_eq!((m.id, inside), (id, rate.from_frame(k)));
            }
            pb.seek(at + rate.from_frame(2), false);
            t.frames(3);
            assert!(t.sh.s.source_name().ends_with(&format!(" · {name}")), "{}", t.sh.s.source_name());
            assert!(t.hl.tree().nodes.iter().any(|x| x.label.contains(&format!("Reel · {name}")) || x.value.contains(&format!("Reel · {name}"))), "the header names {name}");
            // and the picture that is asked for is that of the clip
            let q = pb.sequence().unwrap();
            let c = q.video[0].clips.iter().find(|c| c.contains(at + rate.from_frame(2))).unwrap();
            assert_eq!((c.media, c.source_time(at + rate.from_frame(2))), (id, rate.from_frame(2)));
            at += rate.from_frame(n);
        }
        // nothing of it is in the project
        assert!(!t.json().contains("9007199254740990"));
        // in and out over clips
        pb.seek(f(20), false);
        t.frames(2);
        t.cmd("mark.in");
        pb.seek(f(130) + r50.from_frame(4), false);
        t.frames(2);
        t.cmd("mark.out");
        let (i, o) = t.sh.s.source_marks();
        assert_eq!(i, Some(f(20)));
        let end = o.unwrap() - f(130);
        assert!(end > r50.from_frame(4) && end <= r50.from_frame(8), "{end:?}");
        assert_eq!(t.sh.s.reel_sources(), [(23, f(20), f(30)), (21, f(0), f(100)), (22, Time::ZERO, end)]);
        let had = t.seq().video[0].clips.len();
        t.cmd("place.append");
        let v = t.seq().video[0].clips.clone();
        let new: Vec<(Id, i64, i64)> = v[had..].iter().map(|c| (c.media, rate().to_frame_round(c.src_in), rate().to_frame_round(c.dur))).collect();
        assert_eq!(new[..2], [(23, 20, 10), (21, 0, 100)], "{new:?}");
        assert!(new.len() == 3 && new[2].0 == 22 && new[2].1 == 0 && (2..=4).contains(&new[2].2), "{new:?}");
        assert_eq!(v[had].start + v[had].dur, v[had + 1].start, "one behind the other");
        // no marks: the clip that is shown, as a whole
        t.select(Obj::Bin(bin));
        t.cmd("mark.clear");
        pb.seek(f(40), false);
        t.frames(2);
        assert_eq!(t.sh.s.reel_sources(), [(21, Time::ZERO, f(100))]);
        // other orders: the clip that was looked at stays in sight, at the same time of it
        for (cmd, want) in [("reel.timecode", [22u64, 21, 23]), ("reel.camera", [22, 21, 23]), ("reel.duration", [21, 23, 22]), ("reel.name", [23, 21, 22])] {
            t.cmd(cmd);
            let o = order(&t);
            assert!(cmd == "reel.camera" || o == want, "{cmd}: {o:?}");
            if cmd == "reel.camera" {
                let cams: Vec<bool> = o.iter().map(|i| *i == 22).collect();
                assert_eq!(cams.windows(2).filter(|w| w[0] != w[1]).count(), 1, "one camera after the other: {o:?}");
            }
            let (m, inside) = t.sh.s.reel_at(pb.position()).unwrap();
            assert_eq!((m.id, rate().to_frame_round(inside)), (21, 10), "{cmd}");
        }
        // the bin changes: the tape follows
        t.call("media_set", json!({"op": "bin_move", "ids": ["media:23"], "bin": "bin:0"}));
        t.frames(2);
        assert_eq!(order(&t), [21, 22]);
        assert_eq!(t.sh.s.reel_at(pb.position()).unwrap().0.id, 21);
        // an item is an item again
        t.select(Obj::Media(22));
        t.frames(3);
        assert!(t.sh.s.source.reel.is_none() && t.sh.s.source_item().unwrap().id == 22);
        // with nothing selected the open bin: here the main one
        t.sh.s.sel.clear();
        t.frames(2);
        t.cmd("reel.name");
        assert_eq!(order(&t), [23, 7], "what lies in no other bin");
        t.sh.s.sel.clear();
        t.select(Obj::Media(22));
        t.frames(3);
        // a bin without moving pictures says so and changes nothing
        let empty = t.call("media_set", json!({"op": "bin_create", "name": "Empty"}))["bin"].as_u64().unwrap();
        t.select(Obj::Bin(empty));
        t.cmd("reel.name");
        assert!(t.sh.s.source.reel.is_none() && t.sh.s.axis() == pn_views::Axis::Timeline);
    }
}
/// G-97 (a): `,` in the middle of a clip cuts its linked sound too, also where the source brings none; a bed that is not linked is the same clip.
/// With links off only the target track is cut, and the toast names what is out of sync. ⇧⌘V in the same way.
#[test]
fn an_insert_by_key_cuts_what_is_linked() {
    let begin = |linked: bool| {
        let mut t = T::new(project());
        t.call("timeline", json!({"op": "clear_range"}));
        t.call("media_set", json!({"op": "mark", "ids": ["media:7"], "in": "20f", "out": "30f"}));
        for a in ["A1", "A2"] {
            t.call("track", json!({"op": "set", "track": a, "values": {"target": false}}));
        }
        if !linked {
            t.cmd("toggle.linked");
        }
        t.head(60);
        t
    };
    let bed = |t: &T| t.show("A2");
    let said = |t: &T| t.sh.s.notices.iter().map(|n| n.text.clone()).collect::<Vec<_>>().join(" | ");
    let mut t = begin(true);
    let was = bed(&t);
    t.select(Obj::Media(7));
    t.go("key ,");
    t.frames(3);
    assert_eq!(t.show("V1")[..5], [(0, 48, 100), (48, 60, 148), (60, 70, 20), (70, 106, 160), (106, 154, 196)]);
    assert_eq!(t.show("A1"), [(0, 48, 100), (48, 60, 148), (70, 106, 160), (106, 154, 196)]);
    assert_eq!((bed(&t), t.show("V2")), (was.clone(), vec![(60 + 10, 84 + 10, 200)]));
    assert!(!said(&t).contains("A1 did not follow"), "{}", said(&t));
    // one step
    t.undo();
    assert_eq!(t.show("A1"), [(0, 48, 100), (48, 96, 148), (96, 144, 196)]);
    // links off: the target alone
    let mut t = begin(false);
    t.select(Obj::Media(7));
    t.go("key ,");
    t.frames(3);
    assert_eq!(t.show("V1")[..4], [(0, 48, 100), (48, 60, 148), (60, 70, 20), (70, 106, 160)]);
    assert_eq!(t.show("A1")[..2], [(0, 48, 100), (48, 96, 148)]);
    assert!(said(&t).contains("A1 did not follow"), "{}", said(&t));
    // what is pasted
    for linked in [true, false] {
        let mut t = begin(true);
        t.select(Obj::Clip(20));
        t.cmd("object.copy");
        if !linked {
            t.cmd("toggle.linked");
        }
        t.sh.s.sel.clear();
        t.head(60);
        t.cmd("object.pasteInsert");
        t.frames(3);
        assert_eq!(t.show("V1")[..4], [(0, 48, 100), (48, 60, 148), (60, 84, 200), (84, 120, 160)], "{linked}");
        assert_eq!(t.show("A1")[1..3], if linked { [(48, 60, 148), (84, 120, 160)] } else { [(48, 96, 148), (120, 168, 196)] }, "{linked}");
        assert_eq!(said(&t).contains("A1 did not follow"), !linked, "{}", said(&t));
    }
}
