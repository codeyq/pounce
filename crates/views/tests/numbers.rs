//! What is typed moves, slips, sizes and trims the selection: frames, seconds and timecodes, further or to a place, at whole, pulled-down and
//! drop-frame rates; what cannot be is said, and leaves the field open and the project as it was.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Edge, Obj, Page, Shell};
use std::sync::Arc;

struct T {
    sh: Shell,
    hl: Headless,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
const P25: (i32, i32, bool) = (25, 1, false);
const N24: (i32, i32, bool) = (24000, 1001, false);
const DF: (i32, i32, bool) = (30000, 1001, true);
const DF60: (i32, i32, bool) = (60000, 1001, true);
/// V1: clip 11 [100, 200) from source frame 50, 12 [200, 300) from 400, a hole, 13 [400, 500) from 20. A1: 21 is linked to 11. The timeline begins at
/// 01:00:00:00, the media at 10:00:00:00 and has 2000 frames.
fn project(r: (i32, i32, bool)) -> Project {
    let rate = FrameRate::new(r.0, r.1);
    let f = |n: i64| rate.from_frame(n);
    let mut p = Project { next_id: 1000, name: "T".into(), ..Default::default() };
    let hours = |h: i64| rate.parse_timecode(&format!("{h:02}{s}00{s}00{s}00", s = if r.2 { ";" } else { ":" })).unwrap().0;
    let info = MediaInfo {
        duration: f(2000),
        video: vec![VideoStream { rate, duration: f(2000), width: 1920, height: 1080, frames: 2000, ..Default::default() }],
        audio: vec![AudioStream { sample_rate: 48000, channels: 2, duration: f(2000), ..Default::default() }],
        start_tc: Some(hours(10)),
        drop_frame: r.2,
        tc_rate: Some(rate),
        ..Default::default()
    };
    p.media.insert(7, Arc::new(MediaItem { id: 7, name: "A.mov".into(), path: "/nowhere/A.mov".into(), info, offline: true, ..Default::default() }));
    let clip = |id: Id, at: i64, src: i64, link: Id| Arc::new(Clip { id, media: 7, name: format!("c{id}"), start: f(at), dur: f(100), src_in: f(src), link, ..Default::default() });
    let track = |id: Id, kind: TrackKind, clips: Vec<ClipRef>| Arc::new(Track { id, kind, clips, ..Default::default() });
    let s = Sequence {
        name: "EP01".into(),
        width: 1920,
        height: 1080,
        rate,
        drop_frame: r.2,
        start_tc: f(hours(1)),
        video: vec![track(1, TrackKind::Video, vec![clip(11, 100, 50, 9), clip(12, 200, 400, 0), clip(13, 400, 20, 0)])],
        audio: vec![track(2, TrackKind::Audio, vec![clip(21, 100, 50, 9)])],
        ..Default::default()
    };
    p.active_sequence = p.add_sequence(s);
    p
}
impl T {
    fn new(r: (i32, i32, bool)) -> T {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let mut sh = Shell::new(App::new(Engine::with(Document::new(project(r)))));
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
        hl.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", hl.dump().lines().filter(|l| l.contains("popup")).collect::<Vec<_>>().join("\n")));
    }
    fn p(&self) -> ProjectRef {
        self.sh.s.app.engine.doc.snapshot()
    }
    /// Start, length, source of a clip, in frames.
    fn at(&self, id: Id) -> (i64, i64, i64) {
        let p = self.p();
        let q = p.active().unwrap();
        let c = q.clip(id).unwrap();
        (q.rate.to_frame_round(c.start), q.rate.to_frame_round(c.dur), q.rate.to_frame_round(c.src_in))
    }
    fn line(&self) -> Option<String> {
        self.hl.tree().nodes.iter().find(|n| n.path.ends_with("/now")).map(|n| n.value.clone())
    }
    /// Types it and presses Return; what the popover says if it is still there.
    fn typed(&mut self, objs: &[Obj], way: &str, text: &str) -> Option<String> {
        self.sh.s.sel.set(objs.to_vec());
        self.sh.s.sel.lead = objs.first().cloned();
        self.frames(2);
        self.go("command clip.byNumber");
        self.frames(3);
        assert!(self.line().is_some_and(|l| l.starts_with("Now ")), "{way} {text}: {:?}", self.line());
        self.go(&format!("click popup/how/{way}"));
        self.frames(2);
        self.go("click popup/value");
        self.frames(1);
        self.go(&format!("type {text}\nkey enter"));
        self.frames(4);
        self.line()
    }
}
const CLIP: &[Obj] = &[Obj::Clip(11)];
const LAST: &[Obj] = &[Obj::Clip(13)];
const TWO: &[Obj] = &[Obj::Clip(11), Obj::Clip(13)];
const CUT: &[Obj] = &[Obj::Cut(12, Edge::Head)];
const HEAD: &[Obj] = &[Obj::Cut(13, Edge::Head)];
const TAIL: &[Obj] = &[Obj::Cut(13, Edge::Tail)];
/// Every way, every form of a number: what is selected, what it is done with, what is typed, and where the clips are then (or what is said).
#[test]
fn a_number_moves_slips_sizes_and_trims() {
    type Row<'a> = ((i32, i32, bool), &'a [Obj], &'a str, &'a str, Result<&'a [(Id, (i64, i64, i64))], &'a str>);
    let rows: &[Row] = &[
        // further and back: frames, seconds, timecodes
        (P25, LAST, "move", "+10", Ok(&[(13, (410, 100, 20))])),
        (P25, LAST, "move", "-10", Ok(&[(13, (390, 100, 20))])),
        (P25, LAST, "move", "\u{2212}10", Ok(&[(13, (390, 100, 20))])),
        (P25, LAST, "move", "+1:05", Ok(&[(13, (430, 100, 20))])),
        (P25, LAST, "move", "+105", Ok(&[(13, (430, 100, 20))])),
        (P25, LAST, "move", "+2s", Ok(&[(13, (450, 100, 20))])),
        (P25, LAST, "move", "-1.2s", Ok(&[(13, (370, 100, 20))])),
        (P25, LAST, "move", "+12f", Ok(&[(13, (412, 100, 20))])),
        // a place
        (P25, LAST, "move", "01:00:20:00", Ok(&[(13, (500, 100, 20))])),
        (P25, LAST, "move", "01002000", Ok(&[(13, (500, 100, 20))])),
        (P25, LAST, "move", "01:00:16:00", Err("It is there already")),
        (P25, LAST, "move", "00:59:00:00", Err("The timeline begins at 01:00:00:00")),
        (P25, LAST, "move", "soon", Err("Frames (+12), seconds (2s) or a timecode (1:00)")),
        (P25, LAST, "move", "+0", Err("It is there already")),
        // several: by the same, the first of them to the place; linked sound goes with its picture
        (P25, TWO, "move", "+50", Ok(&[(11, (150, 100, 50)), (21, (150, 100, 50)), (13, (450, 100, 20))])),
        (P25, TWO, "move", "01:00:00:00", Ok(&[(11, (0, 100, 50)), (21, (0, 100, 50)), (13, (300, 100, 20))])),
        // what there is no room for
        (P25, CLIP, "move", "-200", Ok(&[(11, (50, 100, 50)), (21, (50, 100, 50))])),
        (P25, CLIP, "move", "-200f", Err("The timeline begins at 01:00:00:00")),
        // the content
        (P25, CLIP, "slip", "+25", Ok(&[(11, (100, 100, 75)), (21, (100, 100, 75)), (12, (200, 100, 400))])),
        (P25, CLIP, "slip", "-1:00", Ok(&[(11, (100, 100, 25)), (21, (100, 100, 25))])),
        (P25, CLIP, "slip", "-3:00", Ok(&[(11, (100, 100, 0)), (21, (100, 100, 0))])),
        (P25, CLIP, "slip", "10:00:10:00", Ok(&[(11, (100, 100, 250)), (21, (100, 100, 250))])),
        (P25, TWO, "slip", "10:00:04:00", Ok(&[(11, (100, 100, 100)), (13, (400, 100, 70))])),
        // the length
        (P25, LAST, "length", "2s", Ok(&[(13, (400, 50, 20))])),
        (P25, LAST, "length", "+15", Ok(&[(13, (400, 115, 20))])),
        (P25, LAST, "length", "-1:00", Ok(&[(13, (400, 75, 20))])),
        (P25, LAST, "length", "00:00:06:00", Ok(&[(13, (400, 150, 20))])),
        (P25, TWO, "length", "-10", Ok(&[(11, (100, 90, 50)), (13, (400, 90, 20))])),
        (P25, LAST, "length", "0", Err("*")),
        (P25, CLIP, "length", "+15", Err("*")),
        (P25, CLIP, "length", "１：００", Ok(&[(11, (100, 25, 50)), (21, (100, 25, 50)), (12, (200, 100, 400))])),
        // cuts
        (P25, CUT, "roll", "+10", Ok(&[(11, (100, 110, 50)), (12, (210, 90, 410))])),
        (P25, CUT, "roll", "01:00:07:00", Ok(&[(11, (100, 75, 50)), (12, (175, 125, 375))])),
        (P25, HEAD, "trim", "+1:00", Ok(&[(13, (425, 75, 45))])),
        (P25, HEAD, "trim", "-15", Ok(&[(13, (385, 115, 5))])),
        (P25, HEAD, "trim", "-1:00", Ok(&[(13, (380, 120, 0))])),
        (P25, TAIL, "trim", "01:00:21:00", Ok(&[(13, (400, 125, 20))])),
        (P25, CUT, "ripple", "+10", Ok(&[(11, (100, 100, 50)), (12, (200, 90, 410)), (13, (390, 100, 20))])),
        (P25, TAIL, "ripple", "-2s", Ok(&[(13, (400, 50, 20))])),
        // pulled down: 24 frames are a second of timecode
        (N24, LAST, "move", "+1:00", Ok(&[(13, (424, 100, 20))])),
        (N24, LAST, "move", "01:00:20:00", Ok(&[(13, (480, 100, 20))])),
        (N24, LAST, "length", "2s", Ok(&[(13, (400, 48, 20))])),
        // drop frame: the first minute ends at ;02
        (DF, LAST, "move", "01:01:00;02", Ok(&[(13, (1800, 100, 20))])),
        (DF, LAST, "move", "01:00:59;29", Ok(&[(13, (1799, 100, 20))])),
        (DF, LAST, "move", "+1:00", Ok(&[(13, (430, 100, 20))])),
        (DF, CLIP, "slip", "10:01:00;02", Ok(&[(11, (100, 100, 1800)), (21, (100, 100, 1800))])),
        (DF, TAIL, "trim", "01:00:18;10", Ok(&[(13, (400, 150, 20))])),
        (DF60, LAST, "move", "01:01:00;04", Ok(&[(13, (3600, 100, 20))])),
        (DF, LAST, "length", "00:00:10;00", Ok(&[(13, (400, 300, 20))])),
        (DF, LAST, "move", "-2s", Ok(&[(13, (340, 100, 20))])),
        (DF60, LAST, "move", "-1:00", Ok(&[(13, (340, 100, 20))])),
    ];
    assert!(rows.len() >= 40);
    for (rate, objs, way, text, want) in rows {
        let mut t = T::new(*rate);
        let held = t.p();
        let n = t.sh.s.app.engine.doc.position().0;
        let said = t.typed(objs, way, text);
        match want {
            Ok(list) => {
                assert_eq!(said, None, "{rate:?} {way} {text}: it is done, the popover is closed");
                for (id, x) in list.iter() {
                    assert_eq!(t.at(*id), *x, "{rate:?} {way} {text}: clip {id}");
                }
                assert_eq!(t.sh.s.app.engine.doc.position().0, n + 1, "{way} {text}: one step");
                assert!(validate::validate(&t.p()).is_empty());
                t.sh.s.app.engine.doc.undo();
                assert_eq!(*t.p(), *held, "{way} {text}");
            }
            Err(why) => {
                assert_eq!(*t.p(), *held, "{way} {text}");
                assert!(said.is_some(), "{way} {text}: the field is open");
                if *why != "*" {
                    assert_eq!(said.as_deref(), Some(*why), "{way} {text}");
                }
                // and can be mended there
                t.go("key escape");
                t.frames(3);
                assert_eq!(t.line(), None);
            }
        }
    }
}
/// Stopped before the number: that much is done, and it is said. Without clips or cuts there is nothing to type for.
#[test]
fn what_has_no_room_is_said() {
    let mut t = T::new(P25);
    t.typed(CLIP, "slip", "-3:00");
    let said: Vec<String> = t.hl.tree().nodes.iter().filter(|n| n.path.contains("toast")).map(|n| format!("{} {}", n.label, n.value)).collect();
    assert!(said.iter().any(|x| x.contains("-50 of -75")), "{said:?}");
    // what it lands on is told, as after a drag
    let mut t = T::new(P25);
    t.typed(LAST, "move", "01:00:10:00");
    assert_eq!((t.at(13).0, t.at(12).1), (250, 50));
    let said: Vec<String> = t.hl.tree().nodes.iter().filter(|n| n.path.contains("toast")).map(|n| format!("{} {}", n.label, n.value)).collect();
    assert!(said.iter().any(|x| x.contains("1 clip")), "{said:?}");
    // a key, in both languages
    for (lang, word, now) in [(Lang::En, "Slip", "Now "), (Lang::Zh, "滑移", "当前 ")] {
        let mut t = T::new(P25);
        pn_ui::i18n::set_thread_lang(Some(lang));
        t.frames(2);
        t.sh.s.sel.set(CLIP.to_vec());
        t.sh.s.sel.lead = Some(Obj::Clip(11));
        t.frames(2);
        t.go("key alt+enter");
        t.frames(3);
        assert!(t.line().is_some_and(|l| l.starts_with(now)), "{:?}", t.line());
        assert!(t.hl.tree().nodes.iter().any(|n| n.path.ends_with("how/slip") && n.label == word));
    }
    t.sh.s.sel.set(vec![Obj::Track(1)]);
    t.frames(2);
    t.go("command clip.byNumber");
    t.frames(3);
    assert_eq!(t.line(), None);
}
