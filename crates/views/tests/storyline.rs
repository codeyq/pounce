//! edit-gapless in the timeline: in a gapless timeline the first video track is seen as the primary storyline (its header says so, its lane is a
//! band of its own) and every connected clip hangs on its anchor by a line with a point; the line stands out of the lanes it crosses in every
//! variant of the theme (as a control does: 3 to 1), it is as bright as a chosen clip's edge while the clip or its anchor is chosen; a timeline of
//! tracks shows none of it, though its clips keep their connections.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_ui::Color;
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;

fn rate() -> FrameRate {
    FrameRate::new(24, 1)
}
fn f(n: i64) -> Time {
    rate().from_frame(n)
}
/// V1: three clips one after the other; V2 empty; V3 one clip over the second; A2 a sound over the first.
fn project() -> Project {
    let mut p = Project { next_id: 10_000, uuid: "00000000-0000-0000-0000-0000storyln".into(), name: "T".into(), ..Default::default() };
    let info = MediaInfo { duration: f(4000), video: vec![VideoStream { rate: rate(), duration: f(4000), width: 1920, height: 1080, frames: 4000, ..Default::default() }], ..Default::default() };
    p.media.insert(7, Arc::new(MediaItem { id: 7, name: "A".into(), path: "/nowhere/7.mov".into(), info, offline: true, ..Default::default() }));
    let clip = |id: Id, at: i64, len: i64| Arc::new(Clip { id, media: 7, name: format!("C{id}"), start: f(at), dur: f(len), src_in: f(100), ..Default::default() });
    let track = |id: Id, kind: TrackKind, clips: Vec<ClipRef>| Arc::new(Track { id, kind, clips, ..Default::default() });
    let s = Sequence {
        name: "EP01".into(),
        width: 1920,
        height: 1080,
        rate: rate(),
        video: vec![track(100, TrackKind::Video, vec![clip(1000, 0, 96), clip(1001, 96, 96), clip(1002, 192, 96)]), track(101, TrackKind::Video, vec![]), track(102, TrackKind::Video, vec![clip(2000, 130, 30)])],
        audio: vec![track(200, TrackKind::Audio, vec![]), track(201, TrackKind::Audio, vec![clip(3000, 40, 30)])],
        ..Default::default()
    };
    p.active_sequence = p.add_sequence(s);
    p
}
struct T {
    sh: Shell,
    hl: Headless,
    _home: pn_base::Home,
}
impl T {
    fn new() -> T {
        let _home = pn_base::Home::new();
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let mut sh = Shell::new(App::new(Engine::with(Document::new(project()))));
        sh.s.page = Page::Edit;
        let hl = Headless::new(1728.0, 1117.0, 1.0);
        let mut t = T { sh, hl, _home };
        t.frames(4);
        t.sh.s.tl.scale = 2.0 * rate().fps();
        t.sh.s.tl.origin = f(0);
        t.frames(3);
        t
    }
    fn frames(&mut self, n: usize) {
        let T { sh, hl, .. } = self;
        for _ in 0..n {
            hl.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    fn call(&self, tool: &str, v: Value) -> Value {
        self.sh.s.app.call(&Ctx::none(), tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
    }
    fn mode(&mut self, m: &str) {
        self.call("timeline", json!({"op": "settings", "values": {"mode": m}}));
        self.frames(3);
    }
    fn theme(&mut self, neutral: bool, contrast: bool) {
        let p = pn_views::prefs::Prefs { neutral_accent: if neutral { 2 } else { 0 }, contrast: if contrast { 1 } else { 2 }, ..self.sh.s.prefs.clone() };
        self.sh.s.set_prefs(p);
        self.frames(3);
        assert_eq!((self.hl.ui.opts.theme.neutral, self.hl.ui.opts.contrast), (neutral, Some(contrast)));
    }
    fn node(&self, part: &str) -> Option<(String, Rect, String)> {
        self.hl.tree().nodes.iter().find(|n| n.path.contains(part)).map(|n| (n.label.clone(), n.rect, n.value.clone()))
    }
    fn connections(&self) -> Vec<(String, Rect, String)> {
        self.hl.tree().nodes.iter().filter(|n| n.path.contains("connection.")).map(|n| (n.label.clone(), n.rect, n.value.clone())).collect()
    }
    fn header(&self, track: &str) -> String {
        let shown: Vec<String> = self.hl.tree().nodes.iter().filter(|n| n.path.ends_with(&format!("{track}/header"))).map(|n| n.path.clone()).collect();
        assert_eq!(shown.len(), 1, "{shown:?}");
        shown[0].clone()
    }
    fn texts(&mut self) -> Vec<(String, Rect)> {
        let T { sh, hl, .. } = self;
        hl.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui)).into_iter().map(|d| (d.text, d.rect)).collect()
    }
    /// The height of a track (its header).
    fn lane(&self, track: &str) -> Rect {
        self.node(&self.header(track)).unwrap().1
    }
    /// Where a frame is drawn: from the heads of the first two clips of V1, 96 frames apart.
    fn x_of(&self, frame: i64) -> f32 {
        let x = |id: &str| self.node(&format!("clip.{id}")).expect("the clips of V1").1.x;
        let (a, b) = (x("1000"), x("1001"));
        a + frame as f32 * (b - a) / 96.0
    }
}
fn at(px: &[u8], w: u32, x: f32, y: f32) -> Color {
    let i = ((y as u32 * w + x as u32) * 4) as usize;
    Color::new(px[i] as f32 / 255.0, px[i + 1] as f32 / 255.0, px[i + 2] as f32 / 255.0, 1.0)
}
#[test]
fn connections_are_seen_and_the_storyline_says_what_it_is() {
    let mut t = T::new();
    // a timeline of tracks: no lines, V1 is V1
    assert!(t.connections().is_empty());
    let plain = t.texts();
    // (the name may be cut short where the header is narrow)
    let said_so = |x: &(String, Rect)| x.0.starts_with("Primary");
    assert!(!plain.iter().any(said_so));
    t.mode("gapless");
    let s = t.sh.s.app.project().seq(t.sh.s.app.project().active_sequence).cloned().unwrap();
    let anchor = |id: Id| s.clip(id).unwrap().connected.to;
    assert_eq!((anchor(2000), anchor(3000)), (1001, 1000));
    // the header of the storyline says what it is, and only it
    let said: Vec<(String, Rect)> = t.texts().into_iter().filter(said_so).collect();
    assert_eq!(said.len(), 1, "{said:?}");
    let v1 = t.lane("V1");
    assert!(said[0].1.cy() > v1.y && said[0].1.cy() < v1.b(), "{said:?} is not in the header of V1 {v1:?}");
    // one line for each connected clip, from it to its anchor, at its head
    let mut c = t.connections();
    c.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(c.iter().map(|x| (x.0.as_str(), x.2.as_str())).collect::<Vec<_>>(), [("Connected to C1000", "clip:1000"), ("Connected to C1001", "clip:1001")], "{c:?}");
    let (v3, a2) = (t.lane("V3"), t.lane("A2"));
    let up = c.iter().find(|x| x.2 == "clip:1001").unwrap().1;
    let down = c.iter().find(|x| x.2 == "clip:1000").unwrap().1;
    let (x130, x40, after) = (t.x_of(130), t.x_of(40), t.x_of(300));
    assert!((up.cx() - x130).abs() <= 2.5 && (down.cx() - x40).abs() <= 2.5, "{up:?} {down:?}");
    assert!(up.y <= v3.b() + 1.0 && up.b() >= v1.y - 1.0, "{up:?} from V3 {v3:?} to V1 {v1:?}");
    assert!(down.y <= v1.b() + 1.0 && down.b() >= a2.y - 1.0, "{down:?} from V1 {v1:?} to A2 {a2:?}");
    // drawn, in every variant of the theme: on the empty lane of V2 the line stands out as a control does; the band of the storyline is not the lane
    let v2 = t.lane("V2");
    for (neutral, contrast) in [(false, false), (false, true), (true, false), (true, true)] {
        t.theme(neutral, contrast);
        let theme = t.hl.ui.theme;
        let w = t.hl.pixel_size().0;
        let px = t.hl.pixels().unwrap();
        // to be looked at (POUNCE_SHOTS, as in b_edit.rs)
        if let Ok(d) = std::env::var("POUNCE_SHOTS") {
            t.hl.save_png(format!("{d}/storyline-{}{}.png", if neutral { "neutral" } else { "accent" }, if contrast { "-contrast" } else { "" })).unwrap();
        }
        let (line, lane) = (at(&px, w, up.cx(), v2.cy()), at(&px, w, up.cx() + 6.0, v2.cy()));
        assert!(line.contrast(lane) >= 3.0, "{neutral} {contrast}: the line {} on the lane {} is {:.2}", line.to_hex(), lane.to_hex(), line.contrast(lane));
        // past the end of the storyline its band is seen, and it is not a lane of another track
        let (band, other) = (at(&px, w, after, v1.cy()), at(&px, w, after, v2.cy()));
        assert!(band != other, "{neutral} {contrast}: the storyline {} is the lane {}", band.to_hex(), other.to_hex());
        // chosen: as bright as the edge of a chosen clip
        t.sh.s.sel.set(vec![Obj::Clip(2000)]);
        t.frames(2);
        let px = t.hl.pixels().unwrap();
        let lit = at(&px, w, up.cx(), v2.cy());
        assert!(lit.contrast(theme.sel_edge) < 1.1, "{neutral} {contrast}: {} is not {}", lit.to_hex(), theme.sel_edge.to_hex());
        t.sh.s.sel.clear();
        t.frames(2);
    }
    // a timeline of tracks again: nothing of it, the connections are kept
    t.mode("tracks");
    assert!(t.connections().is_empty());
    assert!(!t.texts().iter().any(said_so));
    let s = t.sh.s.app.project().seq(t.sh.s.app.project().active_sequence).cloned().unwrap();
    assert_eq!(s.clip(2000).unwrap().connected.to, 1001);
    let w = t.hl.pixel_size().0;
    let px = t.hl.pixels().unwrap();
    assert!(at(&px, w, up.cx(), v2.cy()).contrast(at(&px, w, up.cx() + 6.0, v2.cy())) < 1.05, "a line in a timeline of tracks");
}
/// A clip that is dragged along the storyline goes between two others, while it is dragged and when it is let go; a connected one that is dropped on another lies beside
/// it. One step takes each back.
#[test]
fn clips_dragged_by_hand() {
    let mut t = T::new();
    t.mode("gapless");
    let seq = |t: &T| t.sh.s.app.project().seq(t.sh.s.app.project().active_sequence).cloned().unwrap();
    let order = |t: &T| seq(t).video[0].clips.iter().map(|c| c.id).collect::<Vec<_>>();
    let before = seq(&t);
    let pull = |t: &mut T, clip: &str, frames: i64, lane: Option<&str>| {
        let r = t.node(&format!("clip.{clip}")).expect("the clip").1;
        let to = t.x_of(frames) - t.x_of(0);
        let y = lane.map_or(r.y + r.h * 0.7, |l| { let l = t.lane(l); l.y + l.h * 0.7 });
        let (x, y0) = (r.x + r.w * 0.3, r.y + r.h * 0.7);
        t.hl.mouse_move(x, y0);
        t.frames(2);
        t.hl.mouse_down(x, y0);
        t.frames(1);
        for k in 1..=6 {
            let f = k as f32 / 6.0;
            t.hl.mouse_move(x + to * f, y0 + (y - y0) * f);
            t.frames(1);
        }
        t.frames(2);
        let live = order(t);
        t.hl.mouse_up(x + to, y);
        t.frames(3);
        live
    };
    // by most of the length of the next one: behind it
    let live = pull(&mut t, "1001", 80, None);
    assert_eq!((live, order(&t)), (vec![1000, 1002, 1001], vec![1000, 1002, 1001]));
    let s = seq(&t);
    assert_eq!((s.duration(), s.clip(1002).unwrap().start, s.clip(2000).unwrap().start), (before.duration(), f(96), f(192 + 34)), "what hangs on it goes along");
    t.sh.s.app.engine.doc.undo();
    t.frames(2);
    assert!(*seq(&t) == *before, "one step");
    // a little: nothing changes
    pull(&mut t, "1001", 12, None);
    assert_eq!(order(&t), [1000, 1001, 1002]);
    assert_eq!(seq(&t).clip(1002).unwrap().start, f(192));
}
/// What stays because its track is locked is said in the window, in its language.
#[test]
fn a_locked_track_is_named_when_the_mode_is_switched() {
    for (lang, text) in [(Lang::En, "V3 is locked and stays as it is"), (Lang::Zh, "V3 已锁定，解锁前保持原样"), (Lang::De, "V3 ist gesperrt")] {
        let mut t = T::new();
        pn_ui::i18n::set_thread_lang(Some(lang));
        t.call("track", json!({"op": "set", "track": "V3", "values": {"locked": true}}));
        t.frames(2);
        t.hl.ui.run("timeline.gapless");
        t.frames(4);
        assert!(t.sh.s.seq().unwrap().gapless);
        let said: Vec<String> = t.hl.tree().nodes.iter().filter(|n| n.path.contains("toast")).map(|n| n.label.clone()).collect();
        assert!(said.iter().any(|s| s.contains(text)), "{text}: {said:?}");
        pn_ui::i18n::set_thread_lang(None);
    }
}
