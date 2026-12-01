//! Every place of the lines of the timeline (G-20): what is drawn as a line answers as the line wherever a hand can see it, and the handles of the clip
//! (slide, slip, edges, ears, transitions) have places of their own. The bar at the bottom says which one a press will take.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;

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
/// V1: 10 [0,100) 12 [100,200) 14 [200,205) 16 [205,305); A1: 11 13 15 17, linked to them. Media on both sides of every clip. 18 and 19 are far
/// away, so that one can go far out.
fn project() -> Project {
    let mut p = Project { next_id: 1000, uuid: "00000000-0000-0000-0000-00000places".into(), name: "T".into(), ..Default::default() };
    let info = MediaInfo {
        duration: f(4000),
        video: vec![VideoStream { rate: rate(), duration: f(4000), width: 1920, height: 1080, frames: 4000, ..Default::default() }],
        audio: vec![AudioStream { sample_rate: 48000, channels: 2, duration: f(4000), ..Default::default() }],
        ..Default::default()
    };
    p.media.insert(7, Arc::new(MediaItem { id: 7, name: "A007".into(), path: "/nowhere/7.mov".into(), info, offline: true, ..Default::default() }));
    let at = [(10, 0, 100), (12, 100, 100), (14, 200, 5), (16, 205, 100), (18, 9000, 48)];
    let clips = |d: Id| -> Vec<ClipRef> {
        at.iter().map(|(id, a, n)| Arc::new(Clip { id: id + d, link: *id + 500, media: 7, name: format!("c{}", id + d), start: f(*a), dur: f(*n), src_in: f(1000 + a * 3), ..Default::default() })).collect()
    };
    let t = |id: Id, kind: TrackKind, clips: Vec<ClipRef>| Arc::new(Track { id, kind, clips, ..Default::default() });
    let s = Sequence {
        name: "EP01".into(),
        width: 1920,
        height: 1080,
        rate: rate(),
        video: vec![t(1, TrackKind::Video, clips(0))],
        audio: vec![t(4, TrackKind::Audio, clips(1))],
        ..Default::default()
    };
    p.active_sequence = p.add_sequence(s);
    p
}
/// How a hand goes: in one event, in events of 8 pt, in events of 1 pt.
const HANDS: [f32; 3] = [f32::MAX, 8.0, 1.0];
impl T {
    fn new(scale: f32, ppf: f64, origin: i64) -> T {
        let _home = pn_base::Home::new();
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let mut sh = Shell::new(App::new(Engine::with(Document::new(project()))));
        sh.s.page = Page::Edit;
        let mut hl = Headless::new(1728.0, 1117.0, scale);
        hl.platform().inset = 72.0;
        let mut t = T { sh, hl, _home };
        t.frames(4);
        t.sh.s.toggles.snap = false;
        t.zoom(ppf, origin);
        t
    }
    fn zoom(&mut self, ppf: f64, origin: i64) {
        self.sh.s.tl.scale = ppf * rate().fps();
        self.sh.s.tl.origin = f(origin);
        self.frames(3);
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
    fn call(&mut self, tool: &str, a: Value) -> Value {
        let o = self.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"));
        self.frames(2);
        o.json
    }
    fn seq(&self) -> SequenceRef {
        self.sh.s.app.engine.doc.snapshot().active().cloned().unwrap()
    }
    fn clip(&self, id: Id) -> ClipRef {
        self.seq().clip(id).cloned().unwrap()
    }
    fn steps(&self) -> usize {
        self.sh.s.app.engine.doc.position().0
    }
    fn undo(&mut self) {
        assert!(self.sh.s.app.engine.doc.undo(), "nothing to undo");
        self.frames(2);
    }
    fn rect(&self, id: Id) -> Rect {
        self.hl.tree().find(&format!("edit/timeline/tracks/clip.{id}")).unwrap_or_else(|| panic!("clip {id} is not shown")).rect
    }
    fn body(&self, id: Id) -> Rect {
        let r = self.rect(id);
        assert!(r.h >= 44.0, "{r:?}");
        rect(r.x, r.y + 15.0, r.w, r.h - 15.0)
    }
    /// The part of the timeline that shows tracks.
    fn view(&self) -> Rect {
        self.hl.tree().find("edit/timeline/ruler").expect("the ruler").rect
    }
    /// The visible part of a clip.
    fn seen(&self, id: Id) -> (f32, f32) {
        let (v, c) = (self.view(), self.clip(id));
        let ppf = self.sh.s.tl.scale / rate().fps();
        let x = |t: Time| v.x + ((rate().to_frame_round(t) - rate().to_frame_round(self.sh.s.tl.origin)) as f64 * ppf) as f32;
        (x(c.start).max(v.x), x(c.end()).min(v.r()))
    }
    /// Height of the line of a clip without keyframes.
    fn y(&self, id: Id) -> f32 {
        let (b, c) = (self.body(id), self.clip(id));
        if id % 2 == 1 {
            let v = c.audio.float(schemas::clip_audio(), "volume", Time::ZERO);
            b.y + (1.0 - pn_ui::core::value::fader_pos(v)) * b.h
        } else {
            let v = c.video.float(schemas::clip_video(), "opacity", Time::ZERO);
            b.b() - 2.0 - (v / 100.0).clamp(0.0, 1.0) * (b.h - 4.0)
        }
    }
    fn lanes(&mut self) {
        let h = self.hl.tree().find("edit/timeline/V1/header").unwrap().rect;
        let p = vec2(h.x + 100.0, h.y + 12.0);
        self.go(&format!("mouse {0} {1}\ndown {0} {1}\nup {0} {1}\ncommand track.lanes\nwait 0.1\nkey escape\nmouse 900 300", p.x, p.y));
        self.frames(2);
    }
    /// What the bar says of a place.
    fn says(&mut self, p: Vec2) -> &'static str {
        self.go(&format!("mouse {} {}", p.x, p.y));
        self.frames(1);
        let l = self.hl.tree().find("bottom/hint").map(|n| n.value.clone()).unwrap_or_default();
        let of = [
            ("changes the value", "line"),
            ("pull a keyframe", "line"),
            ("double-click types", "key"),
            ("between its neighbours", "slide"),
            ("other media", "slip"),
            ("drag trims, T", "trim"),
            ("what follows", "ripple"),
            ("drag moves the cut", "roll"),
            ("drag moves, ⌥ copies, double-click opens", "body"),
            ("double-click types, R resets", "ear"),
            ("picks the curve", "fade"),
            ("drag aligns", "transition"),
            ("drag sets the length", "end of transition"),
            ("double-click edits", "marker"),
        ];
        let ear = l.contains("sets the length, double-click");
        if ear { "ear" } else { of.iter().find(|x| l.contains(x.0)).map_or("", |x| x.1) }
    }
    /// A pull in events of `step` points.
    fn pull(&mut self, p: Vec2, d: Vec2, step: f32) {
        self.go("mouse 900 300");
        self.frames(1);
        self.go(&format!("mouse {0} {1}\ndown {0} {1}", p.x, p.y));
        let n = (d.len() / step).ceil().max(1.0) as i32;
        for i in 1..=n {
            let q = p + d * (i as f32 / n as f32);
            self.go(&format!("mouse {} {}", q.x, q.y));
        }
        let q = p + d;
        self.go(&format!("up {} {}", q.x, q.y));
        self.frames(2);
    }
    /// What has changed since: "volume 13" and the like, one word per clip and kind.
    fn changed(&self, was: &SequenceRef) -> Vec<String> {
        let now = self.seq();
        let mut v = vec![];
        for t in was.tracks() {
            for c in &t.clips {
                let Some(n) = now.clip(c.id) else {
                    v.push(format!("gone {}", c.id));
                    continue;
                };
                if n.audio != c.audio {
                    v.push(format!("volume {}", c.id))
                }
                if n.video != c.video {
                    v.push(format!("opacity {}", c.id))
                }
                let bare = |c: &Clip| Clip { audio: Default::default(), video: Default::default(), ..c.clone() };
                if bare(n) != bare(c) {
                    v.push(format!("clip {}", c.id))
                }
            }
        }
        v
    }
}
fn pulls() -> [Vec2; 3] {
    [vec2(0.0, -11.0), vec2(26.0, 0.0), vec2(30.0, -12.0)]
}
/// Volume and opacity, alone and chosen, 1x and 2x, from far away to near: every point of the line says that it is the line.
#[test]
fn the_line_answers_everywhere() {
    let mut not = vec![];
    for scale in [1.0, 2.0] {
        for (ppf, origin) in [(4.0, 0), (1.0, 0), (0.4, 0), (14.0, 130)] {
            for (id, lanes) in [(13u64, false), (12, true)] {
                for chosen in [false, true] {
                    let mut t = T::new(scale, ppf, origin);
                    if lanes {
                        t.lanes();
                    }
                    if chosen {
                        t.sh.s.sel.set(vec![pn_views::Obj::Clip(id)]);
                        t.frames(2);
                    }
                    let (a, b) = t.seen(id);
                    let y = t.y(id);
                    let mut x = a + 0.5;
                    while x < b - 0.5 {
                        let w = t.says(vec2(x, y));
                        if w != "line" {
                            not.push(format!("clip {id} of {:.0} pt at {scale}x, chosen {chosen}: {w} at {:.1} of {:.1}", b - a, x - a, b - a));
                        }
                        x += 1.0;
                    }
                }
            }
        }
    }
    assert!(not.is_empty(), "{} places, {:#?}", not.len(), not.iter().step_by(1 + not.len() / 40).collect::<Vec<_>>());
}
/// Pulled at every place, by every hand and in every direction it is the value of this clip that changes, as much as the hand goes, and nothing else.
#[test]
fn a_pull_of_the_line_changes_its_value_and_nothing_else() {
    for scale in [1.0, 2.0] {
        for (ppf, origin) in [(4.0, 0), (1.0, 0), (14.0, 130)] {
            let mut t = T::new(scale, ppf, origin);
            let (a, b) = t.seen(13);
            let y = t.y(13);
            let mid = (a + b) * 0.5;
            let places = [a + 0.5, a + 4.0, a + 12.0, a + (b - a) * 0.25, mid - 16.0, mid - 13.0, mid - 6.0, mid, mid + 7.0, mid + 13.0, a + (b - a) * 0.8, b - 12.0, b - 4.0, b - 1.5];
            let mut want = None;
            for x in places {
                for d in pulls() {
                    for step in HANDS {
                        // a pull at the edge of the view has scrolled it
                        t.zoom(ppf, origin);
                        let (was, n) = (t.seq(), t.steps());
                        t.pull(vec2(x, y), d, step);
                        let what = format!("{scale}x, {ppf} pt a frame, {:.1} of {:.0}, pull {d:?} in {step}", x - a, b - a);
                        if d.y == 0.0 {
                            // along it there is nothing to change
                            assert_eq!((t.changed(&was), t.steps()), (vec![], n), "{what}");
                            continue;
                        }
                        assert_eq!((t.changed(&was), t.steps()), (vec!["volume 13".to_string()], n + 1), "{what}");
                        let v = t.clip(13).audio.float(schemas::clip_audio(), "volume", Time::ZERO);
                        let w = *want.get_or_insert((v, d.y));
                        if w.1 == d.y {
                            assert!((v - w.0).abs() < 0.11, "{what}: {v}, elsewhere {}", w.0);
                        }
                        t.undo();
                    }
                }
            }
        }
    }
}
/// A clip of 20 pt has no line: upright it is no edit of the clips beside it, whatever is under the pointer.
#[test]
fn a_clip_too_small_for_a_line() {
    for scale in [1.0, 2.0] {
        let mut t = T::new(scale, 4.0, 0);
        let ((a, b), r) = (t.seen(15), t.rect(15));
        assert!((b - a - 20.0).abs() < 0.5, "{a} {b}");
        let mut x = a + 0.5;
        while x < b {
            for y in [t.y(15), r.cy(), r.b() - 6.0] {
                let w = t.says(vec2(x, y));
                assert!(["body", "trim", "roll"].contains(&w), "{w} at {:.1}", x - a);
                for d in pulls() {
                    let was = t.seq();
                    let n = t.steps();
                    t.pull(vec2(x, y), d, 8.0);
                    // what the bar said
                    let c = t.changed(&was);
                    match w {
                        _ if d.x == 0.0 && w != "body" => assert!(c.is_empty(), "{w}, upright: {c:?}"),
                        "roll" => assert!(c.iter().all(|x| x.starts_with("clip ")) , "{w}: {c:?}"),
                        "trim" => assert!(c.contains(&"clip 15".to_string()), "{w}: {c:?}"),
                        _ => {}
                    }
                    assert!(!c.iter().any(|x| x.starts_with("volume") || x.starts_with("opacity")), "{w}: {c:?}");
                    if t.steps() > n {
                        t.undo();
                    }
                }
            }
            x += 2.0;
        }
    }
}
/// Slide and slip have a place on every clip that had one, where no line is drawn, 12 pt high and 24 wide at least; a press there does what the bar says.
#[test]
fn slide_and_slip_have_a_place_of_their_own() {
    for scale in [1.0, 2.0] {
        for (id, lanes) in [(13u64, false), (12, true), (12, false)] {
            for (ppf, origin) in [(4.0, 0), (1.0, 0), (0.75, 0), (14.0, 130)] {
                for value in [0.0, 6.0, -6.0, -8.0, -10.0, -12.0, -15.0, -60.0] {
                    // all of the heights at one zoom, the ends at the others
                    if (ppf != 4.0 || lanes) && (scale > 1.0 || value != 0.0 && value != -60.0) {
                        continue;
                    }
                    let mut t = T::new(scale, ppf, origin);
                    if lanes {
                        t.lanes();
                    }
                    if id == 13 {
                        t.call("param_set", json!({"target": "clip:13", "values": {"volume": value}}));
                    } else if lanes {
                        t.call("param_set", json!({"target": "clip:12", "values": {"opacity": 100.0 + value * 1.6}}));
                    }
                    t.go("mouse 900 300");
                    t.frames(2);
                    let (b, (x0, x1)) = (t.body(id), t.seen(id));
                    let line = (id == 13 || lanes).then(|| t.y(id));
                    let mut found: std::collections::BTreeMap<&str, Vec<Vec2>> = Default::default();
                    let mut y = b.y + 1.5;
                    while y < b.b() {
                        let mut x = (x0 + x1) * 0.5 - 60.0;
                        while x < (x0 + x1) * 0.5 + 60.0 {
                            if x > x0 && x < x1 {
                                found.entry(t.says(vec2(x, y))).or_default().push(vec2(x, y));
                            }
                            x += 8.0;
                        }
                        y += 3.0;
                    }
                    // how far they reach from a place in them
                    for k in ["slide", "slip"] {
                        let Some(p) = found.get(k).map(|v| v[v.len() / 2]) else { continue };
                        for d in [vec2(1.0, 0.0), vec2(-1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, -1.0)] {
                            let mut q = p + d;
                            while t.says(q) == k {
                                found.get_mut(k).unwrap().push(q);
                                q = q + d;
                            }
                        }
                    }
                    let what = format!("clip {id} at {scale}x, {:.0} pt, value {value}, lanes {lanes}", x1 - x0);
                    let mut middle = vec![];
                    for k in ["slide", "slip"] {
                        let v = found.get(k).unwrap_or_else(|| panic!("no place for {k}: {what}: {:?}", found.iter().map(|x| (x.0, x.1.len())).collect::<Vec<_>>()));
                        let (l, r) = (v.iter().map(|p| p.x).fold(f32::MAX, f32::min), v.iter().map(|p| p.x).fold(0.0, f32::max));
                        let (u, d) = (v.iter().map(|p| p.y).fold(f32::MAX, f32::min), v.iter().map(|p| p.y).fold(0.0, f32::max));
                        assert!(r - l >= 21.0 && d - u >= 10.0, "{k}: {:.0} x {:.0}: {what}", r - l, d - u);
                        if let Some(line) = line {
                            assert!(v.iter().all(|p| (p.y - line).abs() > 3.9), "{k} lies on the line: {what}");
                        }
                        middle.push((k, vec2((l + r) * 0.5, (u + d) * 0.5)));
                    }
                    // between the line and a handle there is no strip of something else, or one that is an aim of its own
                    if let Some(line) = line {
                        for (k, m) in &middle {
                            let (mut run, mut gap) = (vec![], 0);
                            let far = (m.y - line).abs();
                            let n = (far * 8.0) as i32;
                            for i in 0..=n {
                                let w = t.says(vec2(m.x, line + (m.y - line) * i as f32 / n as f32));
                                gap = if w == "body" { gap + 1 } else { 0 };
                                run.push((w, gap));
                            }
                            // (to a quarter of a point)
                            let most = run.iter().map(|x| x.1).max().unwrap_or(0) as f32 * far / n as f32;
                            assert!(most == 0.0 || most > 5.75, "{most:.2} points of body between the line and {k}: {what}: {run:?}");
                            assert!(run.iter().all(|x| ["line", "body", "slide", "slip"].contains(&x.0)), "between the line and {k}: {what}: {run:?}");
                        }
                    }
                    // and there a pull does it
                    if value == 0.0 {
                        for (k, m) in middle {
                            let (was, c) = (t.seq(), t.clip(id));
                            t.pull(m, vec2(if ppf < 2.0 { 12.0 } else { 30.0 }, 2.0), 8.0);
                            let now = t.clip(id);
                            let done = t.changed(&was);
                            assert!(done.iter().all(|x| x.starts_with("clip ")), "{k}: {done:?}");
                            match k {
                                "slide" => assert!(now.start > c.start && now.src_in == c.src_in && now.dur == c.dur, "{k}: {what}"),
                                _ => assert!(now.start == c.start && now.src_in != c.src_in && now.dur == c.dur, "{k}: {what}"),
                            }
                            t.undo();
                        }
                    }
                }
            }
        }
    }
}
/// The line under other handles: ears of fades, a transition, a marker of the clip. Where the line is drawn it answers.
#[test]
fn nothing_lies_over_the_line() {
    let mut not = vec![];
    for scale in [1.0, 2.0] {
        for lanes in [false, true] {
            let mut t = T::new(scale, 4.0, 0);
            if lanes {
                t.lanes();
            }
            let id: u64 = if lanes { 12 } else { 13 };
            t.call("transition", json!({"op": "set", "clip": format!("clip:{id}"), "edge": "head", "type": if lanes { "cross_dissolve" } else { "audio_fade" }, "dur": "24f"}));
            t.call("param_set", json!({"target": format!("clip:{id}"), "values": {"fade_out": "20f"}}));
            t.go("mouse 900 300");
            t.frames(2);
            let (a, b) = t.seen(id);
            let y = t.y(id);
            let fade = 20.0 * 4.0;
            let mut x = a + 0.5;
            while x < b - 0.5 {
                let w = t.says(vec2(x, y));
                // where the curve of the fade crosses it, or runs as near, it is that line or the other
                if w != "line" && !(w == "fade" && b - x <= fade) {
                    not.push(format!("{}, {scale}x: {w} at {:.1} of {:.0}", if lanes { "opacity" } else { "volume" }, x - a, b - a));
                }
                x += 1.0;
            }
        }
    }
    assert!(not.is_empty(), "{} places, {:#?}", not.len(), not.iter().step_by(1 + not.len() / 40).collect::<Vec<_>>());
}
/// Where the curve of a fade crosses the middle, slide and slip keep off it as well.
#[test]
fn slide_and_slip_keep_off_a_fade() {
    // the curve passes between the two, and where slide would be
    for (scale, frames) in [(1.0, 90), (1.0, 59), (2.0, 59)] {
        let mut t = T::new(scale, 4.0, 0);
        t.call("param_set", json!({"target": "clip:12", "values": {"fade_in": format!("{frames}f")}}));
        t.go("mouse 900 300");
        t.frames(2);
        let (b, (a, e)) = (t.body(12), t.seen(12));
        let mut found: std::collections::BTreeMap<&str, usize> = Default::default();
        let mut y = b.y + 0.5;
        while y < b.b() {
            let mut x = a + 20.0;
            while x < e - 20.0 {
                let w = t.says(vec2(x, y));
                if ["slide", "slip"].contains(&w) {
                    *found.entry(w).or_default() += 1;
                    // straight, from the lower left corner to the top
                    let curve = b.b() - ((x - a) / (frames as f32 * 4.0)).clamp(0.0, 1.0) * b.h;
                    assert!((curve - y).abs() > 3.4, "{w} lies on the curve at {:.0}, {:.0}", x - a, y - b.y);
                }
                x += 4.0;
            }
            y += 2.0;
        }
        // 28 x 12 pt each, nothing of them is taken by the curve
        assert!(["slide", "slip"].iter().all(|k| found.get(k).is_some_and(|n| *n >= 36)), "{frames}: {found:?}");
    }
}
/// A keyed line, steep and level: every place of it is the line or one of its keyframes; pulled, a keyframe comes out of it and nothing else changes.
#[test]
fn keyed_lines_answer_everywhere() {
    for scale in [1.0, 2.0] {
        let mut t = T::new(scale, 4.0, 0);
        for (at, v) in [(110, 0.0), (148, -40.0), (152, 4.0), (190, -3.0)] {
            t.call("keyframe", json!({"op": "add", "target": "clip:13", "param": "volume", "at": format!("{at}f"), "value": v}));
        }
        t.go("mouse 900 300");
        t.frames(2);
        let ((a, b), body, c) = (t.seen(13), t.body(13), t.clip(13));
        let value = |x: f32| {
            let frame = (x - a) / 4.0 + 100.0;
            let tl = Time((frame as f64 * rate().frame_dur().0 as f64) as i64);
            body.y + (1.0 - pn_ui::core::value::fader_pos(c.audio.float(schemas::clip_audio(), "volume", tl - (c.start - c.key_origin)))) * body.h
        };
        let mut x = a + 0.5;
        while x < b - 1.5 {
            let w = t.says(vec2(x, value(x)));
            assert!(["line", "key"].contains(&w), "{scale}x: {w} at {:.1}", x - a);
            x += 1.0;
        }
        // beside a steep stretch as well as over it
        for x in [a + 199.0, a + 200.0, a + 201.0] {
            assert_eq!((t.says(vec2(x + 2.0, value(x))), t.says(vec2(x - 2.0, value(x)))), ("line", "line"), "{scale}x at {:.0}", x - a);
        }
        for x in [a + 3.0, a + 60.0, a + 196.0, a + 199.0, a + 202.0, a + 300.0, b - 4.0] {
            for d in [vec2(0.0, -9.0), vec2(22.0, -12.0)] {
                for step in HANDS {
                    let (was, n) = (t.seq(), t.steps());
                    let p = vec2(x, value(x));
                    if t.says(p) == "key" {
                        continue;
                    }
                    t.pull(p, d, step);
                    assert_eq!((t.changed(&was), t.steps()), (vec!["volume 13".to_string()], n + 1), "{scale}x at {:.1}, {d:?} in {step}", x - a);
                    t.undo();
                }
            }
        }
    }
}
/// The curve of a fade is a line like that of the value: every place of it answers, also near the edge of the clip and under the grips.
#[test]
fn the_curve_of_a_fade_answers_everywhere() {
    for scale in [1.0, 2.0] {
        for (id, lanes) in [(13u64, false), (12, false), (12, true)] {
            for frames in [20i64, 70] {
                let mut t = T::new(scale, 4.0, 0);
                if lanes {
                    t.lanes();
                }
                t.call("param_set", json!({"target": format!("clip:{id}"), "values": {"fade_in": format!("{frames}f")}}));
                t.go("mouse 900 300");
                t.frames(2);
                let ((a, _), body, w) = (t.seen(id), t.body(id), frames as f32 * 4.0);
                let line = t.y(id);
                for i in 1..200 {
                    let u = i as f32 / 200.0;
                    let g = if id == 13 { pn_audio_gain(&t.clip(id), u) } else { u };
                    let p = vec2(a + u * w, body.b() - g * body.h);
                    if p.y >= body.b() - 0.5 || p.y <= body.y + 0.5 || p.x < a + 0.5 {
                        continue;
                    }
                    let s = t.says(p);
                    let near = (id == 13 || lanes) && (p.y - line).abs() <= 4.0;
                    // the ear at its end is the same fade
                    assert!(s == "fade" || s == "ear" || s == "line" && near, "clip {id}, {frames} frames, {scale}x: {s} at {u}");
                }
            }
        }
    }
}
fn pn_audio_gain(c: &Clip, u: f32) -> f32 {
    let s = schemas::clip_audio();
    let i = c.audio.i(s, s.find("fade_in_curve").unwrap(), Time::ZERO);
    pn_audio::FadeCurve::from_index(i).gain(u as f64)
}
/// Brackets of a small clip that is chosen lie outside of it, over its neighbours: their line goes on there.
#[test]
fn brackets_of_a_small_clip_leave_the_line() {
    for scale in [1.0, 2.0] {
        let mut t = T::new(scale, 4.0, 0);
        t.sh.s.sel.set(vec![pn_views::Obj::Clip(15)]);
        t.frames(2);
        let ((a, b), y) = (t.seen(15), t.y(17));
        for d in 0..11 {
            assert_eq!(t.says(vec2(b + 0.5 + d as f32, y)), "line", "{scale}x, {d} pt behind");
            assert_eq!(t.says(vec2(a - 1.5 - d as f32, y)), "line", "{scale}x, {d} pt before");
        }
        // below it they are there
        let low = t.body(15).b() - 6.0;
        assert_eq!((t.says(vec2(b + 4.5, low)), t.says(vec2(a - 4.5, low))), ("trim", "trim"));
        let was = t.seq();
        t.pull(vec2(b + 4.5, y), vec2(0.0, -10.0), 8.0);
        assert_eq!(t.changed(&was), ["volume 17"]);
    }
}
/// The splitters round the tracks take nothing of the clips: what the bar says at their edge is what a press does.
#[test]
fn splitters_lie_beside_the_clips() {
    for scale in [1.0, 2.0] {
        let mut t = T::new(scale, 4.0, 0);
        let (v, r) = (t.view(), t.rect(11));
        let widths = |t: &T| (t.view().x, t.hl.tree().find("edit/timeline/divider").unwrap().rect);
        let was = widths(&t);
        for x in [v.x + 0.5, v.x + 1.5, v.x + 2.5] {
            let s = t.says(vec2(x, r.cy() + 10.0));
            assert_eq!(s, "trim", "{x}");
            let (q, n) = (t.seq(), t.steps());
            t.pull(vec2(x, r.cy() + 10.0), vec2(26.0, 0.0), 8.0);
            assert_eq!((t.changed(&q).contains(&"clip 11".to_string()), widths(&t)), (true, was), "{x}");
            assert_eq!(t.steps(), n + 1);
            t.undo();
        }
        // the first point of a clip under the divider is its own
        let p = vec2(r.x + 60.0, t.rect(13).y + 0.5);
        let q = t.seq();
        t.pull(p, vec2(30.0, 0.0), 8.0);
        assert_eq!((t.changed(&q).is_empty(), widths(&t)), (false, was));
    }
}
/// What the bar says of a place is what a pull does there: a grid over two clips with everything on them.
#[test]
fn what_the_bar_says_is_done() {
    let mut t = T::new(1.0, 4.0, 0);
    t.lanes();
    t.call("param_set", json!({"target": "clip:13", "values": {"fade_out": "30f", "fade_in": "20f"}}));
    t.call("transition", json!({"op": "set", "clip": "clip:12", "edge": "head", "type": "cross_dissolve", "dur": "24f"}));
    for (at, v) in [(130, -6.0), (160, 0.0)] {
        t.call("keyframe", json!({"op": "add", "target": "clip:13", "param": "volume", "at": format!("{at}f"), "value": v}));
    }
    t.go("mouse 900 300");
    t.frames(2);
    let (a, b) = t.seen(12);
    let (top, low) = (t.rect(12), t.rect(13));
    let mut seen: std::collections::BTreeMap<&str, usize> = Default::default();
    let mut wrong = vec![];
    let mut y = top.y + 2.0;
    while y < low.b() {
        let mut x = a - 14.0;
        while x < b + 14.0 {
            t.zoom(4.0, 0);
            let w = t.says(vec2(x, y));
            let n = t.steps();
            t.pull(vec2(x, y), vec2(23.0, 9.0), 8.0);
            let label = if t.steps() > n { let d = &t.sh.s.app.engine.doc; d.history()[d.position().0].label.clone() } else { String::new() };
            let want: &[&str] = match w {
                "line" => &["Volume", "Opacity", "Pull out"],
                "slide" => &["Slide"],
                "slip" => &["Slip"],
                "trim" => &["Trim"],
                "ripple" => &["Ripple"],
                "roll" => &["Roll"],
                "body" => &["Move"],
                "ear" | "fade" => &["Fade", ""],
                "transition" | "end of transition" => &["Transition"],
                "key" => &["Move keyframes"],
                // between the tracks: the divider
                _ => &[""],
            };
            if !want.iter().any(|s| if s.is_empty() { label.is_empty() } else { label.starts_with(s) }) {
                wrong.push(format!("{w} at {:.0}, {:.0}: '{label}'", x - a, y - top.y));
            }
            *seen.entry(w).or_default() += 1;
            while t.steps() > n {
                t.undo();
            }
            x += 13.0;
        }
        y += 5.0;
    }
    assert!(wrong.is_empty(), "{seen:?} {wrong:#?}");
    for w in ["line", "slide", "slip", "trim", "ripple", "roll", "body", "ear", "transition", "end of transition"] {
        assert!(seen.contains_key(w), "{w}: {seen:?}");
    }
}
/// The band between in and out leaves the end of a marker's span, which is drawn above it.
#[test]
fn the_band_leaves_the_end_of_a_marker() {
    for scale in [1.0, 2.0] {
        let mut t = T::new(scale, 4.0, 0);
        t.call("timeline", json!({"op": "set_range", "in": "60f", "out": "160f"}));
        t.call("marker", json!({"op": "add", "at": "80f", "dur": "30f", "name": "span"}));
        let r = t.view();
        let x = r.x + 110.0 * 4.0;
        for y in [20.0, 22.5, 24.5] {
            for dx in [-3.0, 0.0, 3.0] {
                let n = t.steps();
                t.pull(vec2(x + dx, r.y + y), vec2(24.0, 2.0), 8.0);
                let q = t.seq();
                assert_eq!((q.mark_in, q.mark_out, t.steps()), (Some(f(60)), Some(f(160)), n + 1), "{scale}x {dx} {y}");
                assert_eq!(rate().to_frame_round(q.markers[0].dur), 36, "{scale}x {dx} {y}");
                t.undo();
            }
        }
        // below it and beside it the band
        for (dx, y) in [(0.0, 26.5), (40.0, 24.0)] {
            t.pull(vec2(x + dx, r.y + y), vec2(24.0, 2.0), 8.0);
            assert_eq!(t.seq().mark_in, Some(f(66)), "{scale}x {dx} {y}");
            t.undo();
        }
    }
}
/// The naive hand over everything that is drawn on clips, lanes and the ruler: what the bar says there and what a pull did. Printed, for a person.
#[test]
#[ignore = "prints a table"]
fn what_answers_where() {
    let mut p = project();
    let sid = p.active_sequence;
    {
        let s = p.seq_mut(sid).unwrap();
        s.mark_in = Some(f(60));
        s.mark_out = Some(f(160));
        s.markers = vec![
            Marker { id: 702, t: f(20), name: "point".into(), ..Default::default() },
            Marker { id: 701, t: f(62), dur: f(98), name: "to out".into(), ..Default::default() },
            Marker { id: 700, t: f(80), dur: f(30), name: "span".into(), ..Default::default() },
        ];
    }
    let mut t = T::new(1.0, 4.0, 0);
    t.sh.s.app.engine.doc.edit("x", "", move |q| {
        *q = p.clone();
        Ok(())
    }).unwrap();
    t.zoom(4.0, 0);
    t.lanes();
    t.call("param_set", json!({"target": "clip:13", "values": {"fade_out": "30f", "fade_in": "20f"}}));
    t.call("transition", json!({"op": "set", "clip": "clip:12", "edge": "head", "type": "cross_dissolve", "dur": "24f"}));
    t.sh.s.app.engine.doc.edit("m", "", |q| {
        let c = q.clip_mut(sid, 16)?;
        c.markers = vec![Marker { id: 710, t: c.key_origin + f(50), name: "on clip".into(), ..Default::default() }];
        Ok(())
    }).unwrap();
    for (at, v) in [(230, -6.0), (260, 0.0)] {
        t.call("keyframe", json!({"op": "add", "target": "clip:17", "param": "volume", "at": format!("{at}f"), "value": v}));
    }
    t.go("mouse 900 300");
    t.frames(3);
    let x = |t: &T, n: i64| t.view().x + (n as f64 * t.sh.s.tl.scale / rate().fps()) as f32;
    let (b12, b13, b16, b17) = (t.body(12), t.body(13), t.body(16), t.body(17));
    let ruler = t.view();
    let e = |x: f32, y: f32| vec2(x, y);
    let mut things: Vec<(&str, Vec<Vec2>)> = vec![
        ("volume line", (0..20).map(|i| e(x(&t, 100) + 2.0 + i as f32 * 20.5, t.y(13))).collect()),
        ("opacity line", (0..20).map(|i| e(x(&t, 205) + 2.0 + i as f32 * 20.5, t.y(16))).collect()),
        ("opacity line in a transition", (0..10).map(|i| e(x(&t, 100) + 2.0 + i as f32 * 4.5, t.y(12))).collect()),
        ("ear of a fade in", (0..6).map(|i| e(x(&t, 120) + 1.0 + i as f32, b13.y + 6.0 - i as f32)).collect()),
        ("ear of a fade that is not there", (0..6).map(|i| e(x(&t, 205) + 11.0 + i as f32, b16.y + 6.0 - i as f32)).collect()),
        ("end of a transition", (0..6).map(|i| e(x(&t, 112), b12.y + 8.0 + i as f32 * 5.0)).collect()),
        ("body of a transition", (0..6).map(|i| e(x(&t, 92) + i as f32 * 12.0, b12.cy() + 8.0)).collect()),
        ("cut", (0..8).map(|i| e(x(&t, 205) + 0.5, b16.y + 5.0 + i as f32 * 4.0)).collect()),
        ("marker of a clip", (0..5).map(|i| e(x(&t, 255) - 3.0 + i as f32 * 1.5, b16.y + 3.0 + i as f32)).collect()),
        ("keyframe on a clip", vec![e(x(&t, 230), b17.y + (1.0 - pn_ui::core::value::fader_pos(-6.0)) * b17.h), e(x(&t, 260), b17.y + (1.0 - pn_ui::core::value::fader_pos(0.0)) * b17.h)]),
        ("in ear", vec![e(x(&t, 60) + 2.0, ruler.y + 23.0)]),
        ("out ear", vec![e(x(&t, 160) - 2.0, ruler.y + 23.0)]),
        ("band", vec![e(x(&t, 130), ruler.y + 26.5)]),
        ("sign of a marker", vec![e(x(&t, 80), ruler.y + 17.0), e(x(&t, 20), ruler.y + 17.0)]),
        ("span of a marker, its end", (0..6).map(|i| e(x(&t, 110) - 0.5, ruler.y + 20.0 + i as f32)).collect()),
        ("span of a marker that ends at the out point", (0..6).map(|i| e(x(&t, 160) - 0.5, ruler.y + 20.0 + i as f32)).collect()),
    ];
    for (name, list) in things.drain(..) {
        let mut out: Vec<String> = vec![];
        for p in list {
            t.zoom(4.0, 0);
            let s = t.says(p);
            let n = t.steps();
            t.pull(p, vec2(17.0, if name.starts_with("opacity") { 7.0 } else { -7.0 }), 8.0);
            let label = if t.steps() > n { let d = &t.sh.s.app.engine.doc; d.history()[d.position().0].label.clone() } else { "nothing".into() };
            out.push(format!("{s}: {label}"));
            while t.steps() > n {
                t.undo();
            }
        }
        out.dedup();
        println!("SWEEP {name}: {out:?}");
    }
}
