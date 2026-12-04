//! The trim editor (edit-trim-editor) by hand: its film and its pictures are dragged like the edge on the timeline, its buttons move the edit by one and
//! by five frames, it plays around the edit again and again, and shows the transition that lies on it. Where the switch is on, what ripples keeps sync.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::objects::Edge;
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A frame in the film.
const FRAME: f32 = 8.0;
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
/// V1: 10 [0,48) 12 [48,96) 14 [96,144); A1: 11 13 15 linked to them; A2: music 30 [0,240).
fn project() -> Project {
    let mut p = Project { next_id: 1000, uuid: "00000000-0000-0000-0000-00000000trim".into(), name: "T".into(), ..Default::default() };
    p.media.insert(7, media(7, 480, true));
    p.media.insert(8, media(8, 4800, false));
    let v = |d: Id| -> Vec<ClipRef> { [(10, 5, 0), (12, 6, 48), (14, 7, 96)].iter().map(|(i, l, at)| clip(i + d, *l, 7, *at, 48, 100 + at)).collect() };
    let s = Sequence {
        name: "EP01".into(),
        width: 1920,
        height: 1080,
        rate: rate(),
        video: vec![track(1, TrackKind::Video, v(0))],
        audio: vec![track(3, TrackKind::Audio, v(1)), track(4, TrackKind::Audio, vec![clip(30, 0, 8, 0, 240, 100)])],
        ..Default::default()
    };
    p.active_sequence = p.add_sequence(s);
    p
}
fn solid(id: Id, at: i64, len: i64, c: [f32; 4]) -> ClipRef {
    let mut k = Clip { id, kind: ClipKind::Generator, generator: "solid".into(), name: format!("s{id}"), start: f(at), dur: f(len), ..Default::default() };
    k.gen_params.set(schemas::generator("solid").unwrap(), "color", c, None).unwrap();
    Arc::new(k)
}
/// Two colours beside each other.
fn colours() -> Project {
    let mut p = Project { next_id: 1000, name: "T".into(), ..Default::default() };
    let s = Sequence { name: "EP01".into(), width: 1920, height: 1080, rate: rate(), video: vec![track(1, TrackKind::Video, vec![solid(10, 0, 96, [0.6, 0.1, 0.1, 1.0]), solid(12, 96, 96, [0.1, 0.2, 0.7, 1.0])])], ..Default::default() };
    p.active_sequence = p.add_sequence(s);
    p
}
impl T {
    fn new(p: Project) -> T {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Edit;
        let mut hl = Headless::new(1728.0, 1117.0, 1.0);
        hl.platform().inset = 72.0;
        let mut t = T { sh, hl, _home };
        t.frames(4);
        t.sh.s.toggles.snap = false;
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
        hl.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
    }
    fn cmd(&mut self, id: &str) {
        self.hl.ui.run(id);
        self.frames(2);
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
    fn at(&self, id: Id) -> (i64, i64) {
        let s = self.seq();
        let c = s.clip(id).unwrap_or_else(|| panic!("clip {id} is gone"));
        (s.rate.to_frame_round(c.start), s.rate.to_frame_round(c.end()))
    }
    #[track_caller]
    fn node(&self, path: &str) -> Rect {
        self.hl.tree().find(path).unwrap_or_else(|| panic!("{path} is not shown in\n{}", self.hl.dump())).rect
    }
    fn has(&self, path: &str) -> bool {
        self.hl.tree().find(path).is_some()
    }
    fn value(&self, path: &str) -> String {
        self.hl.tree().find(path).map(|n| n.value.clone()).unwrap_or_default()
    }
    fn to(&mut self, p: Vec2) {
        self.go(&format!("mouse {} {}", p.x, p.y));
    }
    fn carry(&mut self, a: Vec2, dx: f32) {
        self.go(&format!("mouse {} {}\ndown {} {}", a.x, a.y, a.x, a.y));
        for i in 1..=8 {
            self.to(vec2(a.x + dx * (i as f32 / 8.0), a.y));
        }
    }
    fn release(&mut self) {
        let m = self.hl.ui.input.mouse;
        self.go(&format!("up {} {}", m.x, m.y));
        self.frames(2);
    }
    fn tap(&mut self, p: Vec2) {
        self.go(&format!("mouse {} {}\ndown {} {}\nup {} {}", p.x, p.y, p.x, p.y, p.x, p.y));
        self.frames(2);
    }
    fn hold(&mut self, key: &str, down: bool) {
        use pn_ui::prelude::{Event, Key, Mods};
        let k = Key::parse(key).unwrap();
        self.hl.event(if down { Event::Key { key: k, mods: Mods::NONE, repeat: false } } else { Event::KeyUp { key: k, mods: Mods::NONE } });
        self.frames(1);
    }
    fn select(&mut self, v: &[Obj]) {
        self.sh.s.sel.set(v.to_vec());
        self.sh.s.sel.lead = v.first().cloned();
        self.sh.s.held = true;
        self.sh.s.sub.clear();
        self.frames(3);
    }
    /// Both sides of the cut at 48.
    fn cut(&mut self) {
        self.select(&[Obj::Cut(12, Edge::Head), Obj::Cut(10, Edge::Tail)]);
        assert!(self.has("film.out") && self.has("film.in"), "{}", self.hl.dump());
    }
    fn call(&mut self, tool: &str, a: Value) -> Value {
        let o = self.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"));
        self.frames(2);
        o.json
    }
}
fn middle(r: Rect) -> Vec2 {
    vec2(r.cx().round(), r.cy().round())
}
/// What is dragged by so many frames is the command of that edge with as many frames, to the byte, as one step; Esc leaves no trace, and what was dragged
/// is chosen.
#[test]
fn drags_are_the_commands() {
    let mut t = T::new(project());
    let cases = [
        ("film.out", 10, "tail", vec![Obj::Cut(10, Edge::Tail)]),
        ("film.in", 12, "head", vec![Obj::Cut(12, Edge::Head)]),
        ("trim.0", 10, "tail", vec![Obj::Cut(10, Edge::Tail)]),
        ("trim.1", 12, "head", vec![Obj::Cut(12, Edge::Head)]),
        ("both", 12, "head", vec![Obj::Cut(10, Edge::Tail), Obj::Cut(12, Edge::Head)]),
    ];
    for (path, id, edge, then) in cases {
        for n in [-9i64, 6] {
            for ripple in [false, true] {
                if ripple && path == "both" {
                    continue;
                }
                let what = format!("{path} by {n}{}", if ripple { ", rippling" } else { "" });
                t.cut();
                let (was, steps) = (t.json(), t.steps());
                let a = middle(t.node(path));
                let dx = n as f32 * FRAME;
                // taken back in the middle
                t.carry(a, dx);
                assert_ne!(t.json(), was, "{what}: nothing happens while it is dragged");
                t.go("key esc");
                t.release();
                assert_eq!((t.json() == was, t.steps()), (true, steps), "{what}: Esc");
                t.cut();
                if ripple {
                    t.hold("t", true);
                }
                t.carry(a, dx);
                t.release();
                if ripple {
                    t.hold("t", false);
                }
                let by_hand = t.json();
                assert_eq!(t.steps(), steps + 1, "{what}: one step");
                let mut chosen = t.sh.s.sel.to_vec();
                let mut then = then.clone();
                for v in [&mut chosen, &mut then] {
                    v.sort_by_key(|o| format!("{o:?}"));
                }
                assert_eq!(chosen, then, "{what}: what is chosen then");
                t.undo();
                assert_eq!(t.json(), was, "{what}: undone");
                let mut args = json!({"op": if path == "both" { "roll" } else if ripple { "ripple" } else { "resize" }, "clip": format!("clip:{id}"), "edge": edge, "delta": format!("{n}f")});
                if !ripple && path != "both" {
                    args["overwrite"] = json!(true);
                }
                t.call("trim", args);
                assert_eq!(by_hand, t.json(), "{what}: not the command");
                t.undo();
            }
        }
    }
}
/// A drag that the media stops goes as far as they go and says how much is missing.
#[test]
fn a_drag_stops_where_the_media_end() {
    let mut t = T::new(project());
    // 10 begins at 100 of 480 frames: 332 are behind its end; made 8 here
    t.call("media_set", json!({"op": "set", "ids": ["media:7"], "values": {}}));
    t.call("trim", json!({"op": "set_source", "clip": "clip:10", "in": "424f", "out": "472f"}));
    t.cut();
    let a = middle(t.node("film.out"));
    t.hold("t", true);
    t.carry(a, 20.0 * FRAME);
    let dump = t.hl.dump();
    t.release();
    t.hold("t", false);
    assert_eq!(t.at(10), (0, 56), "8 frames and no more");
    assert!(dump.contains("No more media: 12 frames") || t.hl.ui.hint().contains("12"), "{dump}");
}
/// −5 −1 +1 +5 on what is chosen: one side covers, both roll; with T what follows moves along.
#[test]
fn buttons_move_the_edit() {
    let mut t = T::new(project());
    for (path, n) in [("trim.backFive", -5), ("object.nudgeBackFine", -1), ("object.nudgeForwardFine", 1), ("trim.forwardFive", 5)] {
        for (sel, edits) in [
            (vec![Obj::Cut(10, Edge::Tail)], json!([{"clip": "clip:10", "edge": "tail"}])),
            (vec![Obj::Cut(12, Edge::Head), Obj::Cut(10, Edge::Tail)], json!([{"clip": "clip:12", "edge": "head"}, {"clip": "clip:10", "edge": "tail"}])),
        ] {
            for ripple in [false, true] {
                t.select(&sel);
                let was = t.json();
                let p = middle(t.node(path));
                if ripple {
                    t.hold("t", true);
                }
                t.tap(p);
                t.frames(2);
                if ripple {
                    t.hold("t", false);
                }
                let by_hand = t.json();
                assert_ne!(by_hand, was, "{path} does nothing ({ripple}): {}", t.hl.ui.hint());
                t.undo();
                assert_eq!(t.json(), was, "{path}: one step");
                let mut a = json!({"op": if ripple { "ripple" } else { "resize" }, "edits": edits, "delta": format!("{n}f")});
                if !ripple {
                    a["overwrite"] = json!(true);
                }
                t.call("trim", a);
                assert_eq!(by_hand, t.json(), "{path} with {sel:?}, rippling {ripple}");
                t.undo();
            }
        }
    }
    // nothing chosen: they say why not
    t.select(&[]);
    assert_eq!(t.hl.ui.cmds.reason("trim.backFive"), Some("No edit point is selected"), "{:?}", t.hl.ui.cmds.reason("trim.backFive"));
}
/// It plays around the edit, over and over; an edit that moves meanwhile takes the loop along; the film stays; a second press ends it and looping is as
/// it was.
#[test]
fn it_loops_around_the_edit() {
    let mut t = T::new(project());
    t.sh.s.prefs.around = 1.0;
    t.cut();
    let p = middle(t.node("play.loopEdit"));
    t.tap(p);
    t.frames(3);
    let pb = t.sh.s.app.engine.playback.clone();
    let range = |pb: &pn_engine::playback::Playback| pb.range().map(|(a, b)| (rate().to_frame_round(a), rate().to_frame_round(b)));
    assert!(pb.is_playing() && pb.state().looping && t.sh.s.toggles.looping);
    assert_eq!(range(&pb), Some((24, 72)));
    assert!(t.has("film.out") && t.has("film.in") && !t.has("trim.0"), "the film stays, the programme takes the place of the pictures");
    assert!(t.has("viewer/program"), "{}", t.hl.dump());
    let (seen, film) = (t.node("viewer/program"), t.node("film.out"));
    assert!(seen.h > 50.0 && seen.y + seen.h <= film.y + 0.5, "it is above the film: {seen:?} {film:?}");
    // trimmed while it plays
    t.cmd("trim.forwardFive");
    t.frames(3);
    assert_eq!((t.at(10).1, t.at(12).0), (53, 53));
    assert!(pb.is_playing() && pb.state().looping);
    assert_eq!(range(&pb), Some((29, 77)), "the loop went with the edit");
    // it goes round
    let t0 = Instant::now();
    let (mut far, mut again) = (0, false);
    while t0.elapsed() < Duration::from_secs(8) && !again {
        t.frames(1);
        std::thread::sleep(Duration::from_millis(5));
        let at = rate().to_frame(pb.position());
        again = at + 8 < far;
        far = far.max(at);
    }
    assert!(again && pb.is_playing(), "it stopped at {far}");
    t.cmd("play.loopEdit");
    t.frames(3);
    assert!(!pb.is_playing() && !pb.state().looping && !t.sh.s.toggles.looping, "over, and looping as it was");
    assert!(t.has("trim.0"), "the pictures are back");
    // looping that was on stays on
    t.sh.s.toggles.looping = true;
    t.cmd("play.loopEdit");
    t.frames(2);
    t.cmd("play.loopEdit");
    t.frames(2);
    assert!(t.sh.s.toggles.looping && pb.state().looping);
}
/// The transition of the edit lies over the film where it plays, and the pictures say how far through it they are.
#[test]
fn the_transition_is_shown() {
    let mut t = T::new(project());
    t.cut();
    assert!(!t.has("trim_film_transition.out") && !t.has("trim_transition.0"));
    t.call("transition", json!({"op": "set", "clips": ["clip:12"], "edge": "head", "type": "cross_dissolve", "dur": "12f", "align": 0.5}));
    t.cut();
    let name = schemas::transition("cross_dissolve").unwrap().en;
    for (side, film) in [("out", "film.out"), ("in", "film.in")] {
        let (b, r) = (t.node(&format!("trim_film_transition.{side}")), t.node(film));
        assert!((b.w - 12.0 * FRAME).abs() < 0.6 && (b.cx() - r.cx()).abs() < 1.1, "{side}: {b:?} in {r:?}");
    }
    // the last picture in front of the cut is five of twelve frames into it, the first behind it six
    assert_eq!((t.value("trim_transition.0"), t.value("trim_transition.1")), (format!("{name}  42 %"), format!("{name}  50 %")));
    t.call("transition", json!({"op": "set", "clips": ["clip:12"], "edge": "head", "type": "cross_dissolve", "dur": "12f", "align": 0.0}));
    t.cut();
    let (b, r) = (t.node("trim_film_transition.out"), t.node("film.out"));
    assert!((b.x - r.cx()).abs() < 1.1, "{b:?} in {r:?}");
    assert!(!t.has("trim_transition.0") && t.value("trim_transition.1") == format!("{name}  0 %"), "in front of the cut nothing of it is seen");
}
/// The film shows the frame of every place, what the clip uses bright and the rest of its media dark: here a colour that gets brighter over time.
#[test]
fn the_film_shows_the_frames_of_their_places() {
    let mut p = colours();
    {
        let q = p.seq_mut(p.active_sequence).unwrap();
        let c = q.clip_mut(10).unwrap();
        let s = schemas::generator("solid").unwrap();
        let key = |n: i64, v: f32| {
            let mut k = Keyframe::new(f(n), v);
            k.v = [v, v, v, 1.0];
            k
        };
        c.gen_params.set_keys(s, "color", vec![key(0, 0.0), key(95, 1.0)]).unwrap();
    }
    let mut t = T::new(p);
    t.select(&[Obj::Cut(12, Edge::Head), Obj::Cut(10, Edge::Tail)]);
    let r = t.node("film.out");
    let light = |t: &mut T, frames: f32| -> i32 {
        let px = t.hl.pixels().unwrap();
        let w = t.hl.pixel_size().0;
        let (x, y) = ((r.cx() + frames * FRAME) as u32, r.cy() as u32);
        px[((y * w + x) * 4) as usize] as i32
    };
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(30) {
        t.frames(2);
        std::thread::sleep(Duration::from_millis(20));
        if light(&mut t, -4.0) > 100 && light(&mut t, -24.0) > 30 {
            break;
        }
    }
    t.frames(20);
    let v: Vec<i32> = [-24.0, -14.0, -4.0].into_iter().map(|x| light(&mut t, x)).collect();
    assert!(v[0] + 6 < v[1] && v[1] + 6 < v[2], "{v:?}");
    // behind its end a generator has nothing that is in the timeline
    assert!(light(&mut t, 14.0) < 40);
    // a click on the film chooses its side
    let a = vec2(r.x + 40.0, r.cy());
    t.tap(a);
    t.frames(2);
    assert_eq!(t.sh.s.sel.to_vec(), vec![Obj::Cut(10, Edge::Tail)]);
}
/// Both sides show the very frame of each place: one frame of each clip is light, and it is seen in the tile that begins with it and in no other.
#[test]
fn the_film_shows_the_very_frames() {
    // a tile is as wide as it is high, in whole frames of eight points
    let step = (44.0f32 * 1920.0 / 1080.0 / FRAME).floor() as i64;
    let mut p = colours();
    {
        let q = p.seq_mut(p.active_sequence).unwrap();
        let s = schemas::generator("solid").unwrap();
        // two tiles before the cut, and two behind it
        for (id, light) in [(10, 96 - 2 * step), (12, 2 * step)] {
            let key = |n: i64, v: f32| Keyframe { v: [v, v, v, 1.0], interp: Interp::Hold, ..Keyframe::new(f(n), v) };
            q.clip_mut(id).unwrap().gen_params.set_keys(s, "color", vec![key(0, 0.02), key(light, 0.9), key(light + 1, 0.02)]).unwrap();
        }
    }
    let mut t = T::new(p);
    t.select(&[Obj::Cut(12, Edge::Head), Obj::Cut(10, Edge::Tail)]);
    for (part, tile) in [("film.out", -2i64), ("film.in", 2)] {
        let r = t.node(part);
        let light = |t: &mut T, tile: i64| -> i32 {
            let px = t.hl.pixels().unwrap();
            let w = t.hl.pixel_size().0;
            let x = r.cx() + (tile as f32 + 0.5) * step as f32 * FRAME;
            px[((r.cy() as u32 * w + x as u32) * 4) as usize] as i32
        };
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(30) && light(&mut t, tile) < 120 {
            t.frames(2);
            std::thread::sleep(Duration::from_millis(20));
        }
        t.frames(20);
        let v: Vec<i32> = [tile - 1, tile, tile + 1].map(|k| light(&mut t, k)).into();
        assert!(v[1] > 120 && v[0] < 60 && v[2] < 60, "{part}: {v:?}");
    }
}
/// What is used of the media is bright and the rest dark, to the frame: on both sides it begins and ends at the cut.
#[test]
fn what_is_used_ends_at_the_cut() {
    let mut t = T::new(project());
    t.select(&[Obj::Cut(12, Edge::Head), Obj::Cut(10, Edge::Tail)]);
    t.frames(6);
    for (part, used) in [("film.out", -1.0f32), ("film.in", 1.0)] {
        let r = t.node(part);
        let light = |t: &mut T, frames: f32| -> i32 {
            let px = t.hl.pixels().unwrap();
            let w = t.hl.pixel_size().0;
            px[(((r.cy() + 5.0) as u32 * w + (r.cx() + frames * FRAME) as u32) * 4) as usize] as i32
        };
        // half a frame, and a frame and a half on both sides of the cut
        let v: Vec<i32> = [0.5f32, 1.5, 2.5, -0.5, -1.5, -2.5].map(|x| light(&mut t, x * used)).into();
        println!("{part}: {v:?}");
        assert!(v[0] == v[1] && v[1] == v[2] && v[3] == v[4] && v[4] == v[5] && v[0] > v[3], "{part}: {v:?}");
    }
}
/// The whole of it as it was looked at: `POUNCE_BLESS=1` makes the picture again.
#[test]
fn it_looks_as_it_did() {
    let mut t = T::new(colours());
    t.call("transition", json!({"op": "set", "clips": ["clip:12"], "edge": "head", "type": "cross_dissolve", "dur": "16f", "align": 0.5}));
    t.select(&[Obj::Cut(12, Edge::Head), Obj::Cut(10, Edge::Tail)]);
    t.hl.event(pn_ui::prelude::Event::MouseLeave);
    let (a, b) = (t.node("trim.0"), t.node("film.in"));
    let last = t.node("trim.forwardFive");
    let area = rect(a.x.floor(), a.y.floor(), (b.r() - a.x).ceil(), (last.b() - a.y).ceil());
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/trim-editor.png");
    let crop = |t: &mut T| -> (u32, u32, Vec<u8>) {
        let px = t.hl.pixels().unwrap();
        let w = t.hl.pixel_size().0;
        let (cw, ch) = (area.w as u32, area.h as u32);
        let row = |y: u32| (((area.y as u32 + y) * w + area.x as u32) * 4) as usize;
        (cw, ch, (0..ch).flat_map(|y| px[row(y)..row(y) + cw as usize * 4].to_vec()).collect())
    };
    let settle = |t: &mut T| {
        for _ in 0..60 {
            t.frames(1);
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    settle(&mut t);
    let (w, h, mut px) = crop(&mut t);
    if std::env::var("POUNCE_BLESS").is_ok_and(|v| v == "1") {
        settle(&mut t);
        px = crop(&mut t).2;
        let i = pn_media::Image { w, h, px: px.chunks_exact(4).map(|c| [c[0], c[1], c[2], 255].map(|v| v as f32 / 255.0)).collect(), color_space: "srgb".into() };
        pn_media::save_image(&file, &i, pn_media::ImageFormat::Png8, 1.0).unwrap();
    }
    let want = pn_media::load_image(&file).unwrap_or_else(|e| panic!("{}: {e:#}", file.display()));
    assert_eq!((want.w, want.h), (w, h));
    let off = |px: &[u8]| -> (f64, usize) {
        let (mut sum, mut far) = (0.0, 0);
        for (p, q) in px.chunks_exact(4).zip(&want.px) {
            let d = (0..3).map(|i| (p[i] as f64 - q[i] as f64 * 255.0).abs()).fold(0.0, f64::max);
            sum += d;
            far += (d > 24.0) as usize;
        }
        (sum / (w * h) as f64, far)
    };
    let same = |d: (f64, usize)| d.0 < 0.35 && d.1 < (w * h) as usize / 800;
    let t0 = Instant::now();
    while !same(off(&px)) && t0.elapsed() < Duration::from_secs(8) {
        settle(&mut t);
        px = crop(&mut t).2;
    }
    if let Ok(d) = std::env::var("POUNCE_SHOTS") {
        t.hl.save_png(format!("{d}/trim-editor.png")).unwrap();
    }
    let d = off(&px);
    assert!(same(d), "{} pixels differ, {:.3} on average", d.1, d.0);
    // it notices the film of the other side, and the buttons
    let mut moved = px.clone();
    let shift = (w * 4 * 40) as usize;
    moved.rotate_left(shift);
    assert!(!same(off(&moved)));
}
/// The switch: T, Q and W, E and the trim editor's buttons ripple so that the music behind the edit is in sync (as `keep_sync` of the command); off, as ever.
#[test]
fn a_ripple_keeps_sync_where_the_switch_is_on() {
    let mut t = T::new(project());
    assert!(!t.sh.s.toggles.keep_sync, "off by default");
    // the command, in another opening of the same project that is undone where the window is: after an undo an opening gives numbers behind all
    // that it has given (PROJECT_FORMAT `origins`), so the two give the same ones only with the same steps behind them
    let other = App::new(Engine::with(Document::new(project())));
    let is = |json: &str| unsaved::what_it_is(json.as_bytes()).unwrap();
    let music = |t: &T| -> Vec<(i64, i64)> {
        let q = t.seq();
        q.audio[1].clips.iter().map(|c| (rate().to_frame_round(c.start), rate().to_frame_round(c.end()))).collect()
    };
    for on in [false, true] {
        // by its button of the bar
        if t.sh.s.toggles.keep_sync != on {
            let p = middle(t.node("toggle.keepSync"));
            t.tap(p);
            t.frames(2);
        }
        assert_eq!((t.sh.s.toggles.keep_sync, t.hl.ui.cmds.is_on("toggle.keepSync")), (on, on));
        let was = t.json();
        let check = |t: &mut T, what: &str, n: i64, args: Value| {
            let by_hand = t.json();
            assert_ne!(by_hand, was, "{what}: nothing happened");
            // closed: the music lost a piece; opened: it is padded; off: it is whole
            let m = music(t);
            assert_eq!(m.len(), if on { 2 } else { 1 }, "{what}, {on}: {m:?}");
            if on {
                assert_eq!(m[1].1, 240 + n, "{what}: {m:?}");
            }
            t.undo();
            assert_eq!(t.json(), was, "{what}: undone");
            assert_eq!(is(&was), is(&serde_json::to_string(&*other.engine.doc.snapshot()).unwrap()), "{what}: the same before");
            let mut a = args;
            if on {
                a["keep_sync"] = json!(true);
            }
            other.call(&Ctx::none(), "trim", a.clone()).unwrap_or_else(|e| panic!("trim {a}: {e:#}"));
            assert_eq!(is(&by_hand), is(&serde_json::to_string(&*other.engine.doc.snapshot()).unwrap()), "{what}, {on}: not the command");
            assert!(other.engine.doc.undo());
        };
        // dragged in the editor and on the timeline
        t.cut();
        let a = middle(t.node("film.out"));
        t.hold("t", true);
        t.carry(a, -10.0 * FRAME);
        t.release();
        t.hold("t", false);
        check(&mut t, "dragged", -10, json!({"op": "ripple", "clip": "clip:10", "edge": "tail", "delta": "-10f"}));
        // the buttons
        t.select(&[Obj::Cut(10, Edge::Tail)]);
        let p = middle(t.node("trim.forwardFive"));
        t.hold("t", true);
        t.tap(p);
        t.frames(2);
        t.hold("t", false);
        check(&mut t, "+5", 5, json!({"op": "ripple", "edits": [{"clip": "clip:10", "edge": "tail"}], "delta": "5f"}));
        // to the playhead
        t.select(&[Obj::Clip(12)]);
        t.sh.s.place_playhead(f(70), false);
        t.frames(3);
        t.go("key q");
        t.frames(2);
        check(&mut t, "Q", -22, json!({"op": "to_playhead", "clips": ["clip:12"], "edge": "head", "at": "70f", "ripple": true}));
        t.sh.s.place_playhead(f(70), false);
        t.select(&[Obj::Clip(12)]);
        t.go("key w");
        t.frames(2);
        check(&mut t, "W", -26, json!({"op": "to_playhead", "clips": ["clip:12"], "edge": "tail", "at": "70f", "ripple": true}));
        // an edit that is extended
        t.select(&[Obj::Cut(10, Edge::Tail)]);
        t.sh.s.place_playhead(f(60), false);
        t.frames(3);
        t.go("key shift+e");
        t.frames(2);
        check(&mut t, "⇧E", 12, json!({"op": "extend", "edits": [{"clip": "clip:10", "edge": "tail"}], "to": "60f", "mode": "ripple"}));
        // by a number
        t.select(&[Obj::Cut(10, Edge::Tail)]);
        t.go("command clip.byNumber");
        t.frames(3);
        t.go("click popup/how/ripple");
        t.frames(2);
        t.go("click popup/value");
        t.frames(1);
        t.go("type -7\nkey enter");
        t.frames(4);
        check(&mut t, "typed", -7, json!({"op": "ripple", "edits": [{"clip": "clip:10", "edge": "tail"}], "delta": "-7f"}));
        // while it plays (by hand: multicam.rs `an_edit_that_moves_while_it_plays_keeps_sync`)
        t.select(&[Obj::Cut(10, Edge::Tail)]);
        t.call("trim", json!({"op": "dynamic", "clip": "clip:10", "edge": "tail", "mode": "ripple", "to": "40f", "keep_sync": on}));
        check(&mut t, "dynamic", -8, json!({"op": "dynamic", "clip": "clip:10", "edge": "tail", "mode": "ripple", "to": "40f"}));
    }
}
/// multi-nest by hand: a timeline whose setting says so (a row of its Inspector) comes into another one as its clips, by the key as by the command.
#[test]
fn a_timeline_comes_as_its_clips() {
    let mut p = project();
    let inner = Sequence { name: "Scene".into(), width: 1920, height: 1080, rate: rate(), video: vec![track(501, TrackKind::Video, vec![solid(510, 0, 24, [0.5, 0.1, 0.1, 1.0]), solid(512, 24, 24, [0.1, 0.1, 0.5, 1.0])])], ..Default::default() };
    let scene = p.add_sequence(inner);
    let mut t = T::new(p);
    for apart in [false, true] {
        t.select(&[Obj::Timeline(scene)]);
        for _ in 0..4 {
            for k in pn_views::inspector::grid::known(&mut t.hl.ui) {
                t.hl.ui.persist.set_bool(&format!("section/{k}"), true);
            }
            t.frames(2);
        }
        if apart {
            let addr = format!("timeline:{scene}.decompose");
            let row = t.hl.tree().nodes.iter().find(|n| n.addr == addr).unwrap_or_else(|| panic!("no row {addr}\n{}", t.hl.dump())).path.clone();
            use pn_ui::prelude::Role;
            let switch = t.hl.tree().nodes.iter().find(|n| n.path.starts_with(&row) && matches!(n.role, Role::Switch | Role::Toggle | Role::Checkbox)).map(|n| n.path.clone()).unwrap_or(row);
            t.go(&format!("click {switch}"));
            t.frames(3);
            assert!(t.sh.s.app.engine.doc.snapshot().seq(scene).unwrap().decompose, "the row of its Inspector");
        }
        t.select(&[Obj::Timeline(scene)]);
        let n = t.seq().video.iter().map(|k| k.clips.len()).sum::<usize>();
        t.sh.s.place_playhead(f(300), false);
        t.frames(3);
        t.cmd("place.overwrite");
        t.frames(3);
        let q = t.seq();
        let made: Vec<(i64, i64, ClipKind)> = q.video.iter().flat_map(|k| &k.clips).filter(|c| c.start >= f(300)).map(|c| (rate().to_frame_round(c.start), rate().to_frame_round(c.end()), c.kind)).collect();
        let want: &[(i64, i64, ClipKind)] = if apart { &[(300, 324, ClipKind::Generator), (324, 348, ClipKind::Generator)] } else { &[(300, 348, ClipKind::Compound)] };
        assert_eq!(made, want, "{n} clips before; {}", t.hl.ui.hint());
        t.undo();
    }
}
