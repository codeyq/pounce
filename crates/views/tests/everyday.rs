//! The everyday edits in the interface: every command does what it says as one step with a name, says why when it cannot, and is seen where it
//! takes effect. Cells of the pool's table are written in place.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::json;
use std::sync::Arc;

type Id = pn_base::Id;
const R: FrameRate = FrameRate::new(25, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
fn footage(p: &mut Project, name: &str) -> Id {
    let d = f(1000);
    let info = MediaInfo {
        duration: d,
        video: vec![VideoStream { codec: "h264".into(), rate: R, duration: d, width: 1920, height: 1080, frames: 1000, par: 1.0, ..Default::default() }],
        audio: vec![AudioStream { codec: "aac".into(), sample_rate: 48000, channels: 2, duration: d, ..Default::default() }],
        ..Default::default()
    };
    p.add_media(MediaItem { name: name.into(), path: format!("/nowhere/{name}"), info, offline: true, ..Default::default() })
}
/// V1 and A1: a [0, 50) b [50, 100) gap c [125, 175), linked pairs; a second timeline uses the media too.
struct Rig {
    sh: Shell,
    h: Headless,
    m: [Id; 2],
    v: [Id; 3],
    a: [Id; 3],
    s: [Id; 2],
}
impl Rig {
    fn new() -> Rig {
        pn_ui::i18n::set_lang(pn_ui::prelude::Lang::En);
        let mut p = Project { name: "T".into(), ..Default::default() };
        let m = [footage(&mut p, "one.mov"), footage(&mut p, "two.mov")];
        let (mut v, mut a) = ([0; 3], [0; 3]);
        let (mut cv, mut ca) = (vec![], vec![]);
        for (i, (at, src)) in [(0, 100), (50, 300), (125, 500)].into_iter().enumerate() {
            let link = p.new_id();
            let one = |p: &mut Project| Clip { id: p.new_id(), link, media: m[0], name: format!("c{i}"), start: f(at), dur: f(50), src_in: f(src), ..Default::default() };
            let (x, y) = (one(&mut p), one(&mut p));
            (v[i], a[i]) = (x.id, y.id);
            cv.push(Arc::new(x));
            ca.push(Arc::new(y));
        }
        let track = |p: &mut Project, kind, clips| Arc::new(Track { id: p.new_id(), kind, clips, ..Default::default() });
        let (t1, t2) = (track(&mut p, TrackKind::Video, cv), track(&mut p, TrackKind::Audio, ca));
        let seq = |p: &mut Project, name: &str, video, audio| p.add_sequence(Sequence { name: name.into(), rate: R, width: 1920, height: 1080, video: vec![video], audio: vec![audio], ..Default::default() });
        let s1 = seq(&mut p, "EP01", t1, t2);
        let other = Clip { id: p.new_id(), media: m[0], name: "again".into(), start: f(10), dur: f(50), src_in: f(110), ..Default::default() };
        let (t3, t4) = (track(&mut p, TrackKind::Video, vec![Arc::new(other)]), track(&mut p, TrackKind::Audio, vec![]));
        let s2 = seq(&mut p, "EP02", t3, t4);
        p.active_sequence = s1;
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Edit;
        let mut h = Headless::new(3200.0, 2200.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, m, v, a, s: [s1, s2] };
        r.settle();
        r
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..4 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
        h.settle(0.5, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn cmd(&mut self, id: &str) {
        self.h.ui.run(id);
        self.settle();
    }
    fn select(&mut self, ids: &[Id]) {
        self.sh.s.sel.clear();
        ids.iter().for_each(|i| self.sh.s.sel.add(Obj::Clip(*i)));
        self.sh.s.hold();
        self.settle();
    }
    fn at(&mut self, n: i64) {
        self.sh.s.playback().seek(f(n), false);
        self.settle();
    }
    fn p(&self) -> ProjectRef {
        self.sh.s.app.engine.doc.snapshot()
    }
    fn clip(&self, id: Id) -> Clip {
        let p = self.p();
        let c = p.sequences.values().find_map(|s| s.clip(id).cloned()).unwrap_or_else(|| panic!("clip {id} is gone"));
        (*c).clone()
    }
    fn span(&self, id: Id) -> (i64, i64) {
        let c = self.clip(id);
        (R.to_frame_round(c.start), R.to_frame_round(c.end()))
    }
    fn last(&self) -> String {
        pn_views::history::step_name(self.sh.s.app.engine.doc.history().last().unwrap())
    }
    fn undo(&mut self) {
        self.sh.s.app.engine.doc.undo();
        self.settle();
    }
    /// One step with the command's name, and back.
    fn once(&mut self, id: &str) {
        let before = self.p();
        self.cmd(id);
        let after = self.p();
        assert!(*after != *before, "{id} did nothing: {:?}", self.said());
        self.sh.s.app.engine.doc.undo();
        assert!(*self.p() == *before, "{id} is more than one step");
        self.sh.s.app.engine.doc.redo();
        self.settle();
        let name = pn_views::registry::CMDS.iter().find(|d| d.id == id).unwrap().en;
        assert!(self.last().starts_with(name), "{id} is called '{}'", self.last());
    }
    fn said(&self) -> String {
        self.h.ui.said().map(|s| s.0.to_string()).unwrap_or_default()
    }
    fn why(&self, id: &str) -> String {
        self.h.ui.cmds.reason(id).unwrap_or_default().to_string()
    }
}

#[test]
fn every_command_answers() {
    let mut r = Rig::new();
    // nothing is under the playhead: each says why
    r.sh.s.sel.clear();
    r.at(110);
    for id in pn_views::registry::CMDS.iter().map(|d| d.id).filter(|i| ["ramp.", "pan.", "crop.", "sound."].iter().any(|p| i.starts_with(p)) || *i == "clip.fitFill") {
        assert!(!r.why(id).is_empty(), "{id} has no reason");
    }
    let before = r.p();
    r.cmd("crop.r239");
    r.cmd("sound.forward");
    assert!(*r.p() == *before);
}
#[test]
fn filling_ramps_and_moves() {
    let mut r = Rig::new();
    r.select(&[r.v[1]]);
    r.once("clip.fitFill");
    assert_eq!((r.span(r.v[1]), r.span(r.a[1])), ((50, 125), (50, 125)));
    r.undo();
    for (id, n) in [("ramp.bullet", 80), ("ramp.flash_in", 35)] {
        r.once(id);
        assert!((r.span(r.v[1]).1 - 50 - n).abs() <= 1 && r.clip(r.v[1]).remap.len() > 2 && r.span(r.a[1]) == r.span(r.v[1]), "{id} {:?}", r.span(r.v[1]));
        r.undo();
    }
    for id in ["pan.in", "pan.out", "pan.left", "pan.right", "pan.up", "pan.down"] {
        r.once(id);
        assert!(r.clip(r.v[1]).video.animated("zoom"), "{id}");
        let before = r.clip(r.v[1]).video;
        r.once("pan.swap");
        assert!(r.clip(r.v[1]).video != before);
        r.once("pan.clear");
        assert!(r.clip(r.v[1]).video.is_empty());
    }
    r.once("crop.r239");
    r.once("crop.stays");
    assert!(r.h.ui.cmds.is_on("crop.stays"));
    r.once("crop.reset");
    assert!(r.clip(r.v[1]).video.is_empty() && !r.h.ui.cmds.is_on("crop.stays"));
}
#[test]
fn flags_go_on_and_off() {
    let mut r = Rig::new();
    r.select(&[r.v[0], r.v[1]]);
    r.once("flag.pink");
    r.once("flag.green");
    assert_eq!((r.clip(r.v[0]).flags, r.clip(r.v[1]).flags, r.clip(r.v[2]).flags), (vec![LabelColor::Green, LabelColor::Pink], vec![LabelColor::Green, LabelColor::Pink], vec![]));
    assert!(r.h.ui.cmds.is_on("flag.pink") && !r.h.ui.cmds.is_on("flag.blue"));
    r.once("flag.pink");
    assert_eq!(r.clip(r.v[0]).flags, [LabelColor::Green]);
    r.once("flag.clear");
    // media
    r.sh.s.sel.replace(Obj::Media(r.m[1]));
    r.settle();
    r.once("flag.teal");
    assert_eq!(r.p().media[&r.m[1]].flags, [LabelColor::Teal]);
}
#[test]
fn frames_are_found_in_timelines() {
    let mut r = Rig::new();
    r.select(&[r.v[0]]);
    r.at(20);
    // round the uses: the two other clips here, then the other timeline
    for (i, v) in [r.v[1], r.v[2]].into_iter().enumerate() {
        r.cmd("go.uses");
        assert_eq!((r.sh.s.sel.contains(&Obj::Clip(v)), r.said()), (true, format!("Use {} of 4 · EP01", i + 2)));
    }
    r.cmd("go.uses");
    assert_eq!((r.p().active_sequence, r.said().as_str()), (r.s[1], "Use 4 of 4 · EP02"));
    let other = r.p().sequences[&r.s[1]].video[0].clips[0].id;
    assert!(r.sh.s.sel.contains(&Obj::Clip(other)));
    // from the source to the place nearest by
    r.sh.s.app.engine.doc.undo();
    r.settle();
    r.sh.s.show_source(r.m[0]);
    r.sh.s.sel.replace(Obj::Media(r.m[0]));
    r.sh.s.held = true;
    r.sh.s.app.engine.source.seek(f(310), false);
    r.settle();
    r.cmd("go.timeline");
    assert_eq!((R.to_frame(r.sh.s.playback().position()), r.sh.s.sel.contains(&Obj::Clip(r.v[1]))), (60, true), "{}", r.said());
    // unused
    r.sh.s.show_source(r.m[1]);
    r.sh.s.sel.replace(Obj::Media(r.m[1]));
    r.settle();
    r.cmd("go.timeline");
    assert_eq!(r.said(), "Not used in a timeline");
}
#[test]
fn the_gap_is_marked_and_sound_moves() {
    let mut r = Rig::new();
    r.sh.s.sel.clear();
    r.at(110);
    r.once("gap.mark");
    let p = r.p();
    let s = p.active().unwrap();
    assert_eq!((s.mark_in, s.mark_out), (Some(f(100)), Some(f(125))));
    r.select(&[r.a[2]]);
    r.cmd("sound.forward");
    assert_eq!(r.clip(r.a[2]).start, f(125) + f(1) / 10);
    assert!(r.said().contains("4.0 ms later"), "{}", r.said());
    r.cmd("sound.slipBack");
    assert_eq!((r.clip(r.a[2]).start, r.clip(r.a[2]).src_in), (f(125) + f(1) / 10, f(500) + f(1) / 10));
    r.select(&[r.v[2]]);
    assert!(!r.why("sound.forward").is_empty());
}
#[test]
fn a_chosen_gap_is_filled_from_the_source() {
    let mut r = Rig::new();
    let p = r.p();
    let (v1, a1) = (p.active().unwrap().video[0].id, p.active().unwrap().audio[0].id);
    r.sh.s.source.media = 0;
    r.sh.s.sel.replace(Obj::Gap(v1, f(100)));
    r.settle();
    assert!(r.why("gap.fill").contains("source viewer"), "{}", r.why("gap.fill"));
    r.sh.s.show_source(r.m[1]);
    r.sh.s.sel.replace(Obj::Gap(v1, f(100)));
    r.settle();
    r.once("gap.fill");
    let on = |r: &Rig, k: usize| -> Vec<(i64, i64, Id)> { let p = r.p(); let s = p.active().unwrap(); [&s.video[0], &s.audio[0]][k].clips.iter().map(|c| (R.to_frame(c.start), R.to_frame(c.end()), c.media)).collect() };
    assert_eq!(on(&r, 0)[2], (100, 125, r.m[1]));
    assert_eq!(on(&r, 1).len(), 3, "the sound of the other track stays as it was");
    assert!(r.last().contains("Fill gap"), "{}", r.last());
    assert_eq!(r.sh.s.sel.len(), 1);
    r.undo();
    // picture and sound, at a speed
    r.sh.s.sel.clear();
    r.sh.s.sel.add(Obj::Gap(v1, f(100)));
    r.sh.s.sel.add(Obj::Gap(a1, f(100)));
    r.settle();
    r.once("gap.fillSpeed");
    let p = r.p();
    let s = p.active().unwrap();
    let (v, a) = (s.video[0].clips[2].clone(), s.audio[0].clips[2].clone());
    assert_eq!((v.start, v.end(), a.start, a.end(), v.link, v.speed), (f(100), f(125), f(100), f(125), a.link, 40.0));
}
#[test]
fn replaced_where_the_playheads_are() {
    let mut r = Rig::new();
    r.sh.s.show_source(r.m[1]);
    r.settle();
    r.sh.s.app.engine.source.seek(f(400), false);
    r.select(&[r.v[1]]);
    r.at(60);
    r.once("place.replaceSync");
    let c = r.clip(r.v[1]);
    assert_eq!((c.media, R.to_frame(c.source_time(f(60))), r.span(r.v[1])), (r.m[1], 400, (50, 100)));
}
#[test]
fn timelines_of_media_and_with_handles() {
    let mut r = Rig::new();
    r.sh.s.sel.clear();
    for m in r.m {
        r.sh.s.sel.add(Obj::Media(m));
    }
    r.settle();
    r.once("timeline.byName");
    let p = r.p();
    let s = p.active().unwrap();
    assert_eq!(s.video[0].clips.iter().map(|c| c.media).collect::<Vec<_>>(), r.m);
    r.undo();
    r.sh.s.sel.clear();
    r.settle();
    r.once("timeline.handles");
    let p = r.p();
    let s = p.active().unwrap();
    assert_eq!(s.video[0].clips.iter().map(|c| (R.to_frame(c.start), R.to_frame(c.dur))).collect::<Vec<_>>(), [(0, 98), (98, 98), (196, 98)]);
}
/// The number of the Inspector: typed for all that are selected, the rest moves; with the source range kept the speed changes.
#[test]
fn lengths_are_typed_in_the_inspector() {
    let mut r = Rig::new();
    r.select(&[r.v[0], r.v[1]]);
    let path = |r: &mut Rig| {
        let d = r.h.dump();
        d.lines().filter_map(|l| l.split_whitespace().next()).find(|p| p.ends_with("/length")).unwrap_or_else(|| panic!("no length\n{d}")).to_string()
    };
    let typed = |r: &mut Rig, t: &str| {
        let p = path(r);
        let Rig { sh, h, .. } = r;
        h.run(&format!("dblclick {p}\nkey cmd+a\ntype {t}\nkey enter"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        r.settle();
    };
    typed(&mut r, "40f");
    assert_eq!((r.span(r.v[0]), r.span(r.v[1]), r.span(r.a[1]), r.span(r.v[2])), ((0, 40), (40, 80), (40, 80), (105, 155)));
    assert!(r.last().starts_with("Duration · 2"), "{}", r.last());
    r.select(&[r.v[2]]);
    typed(&mut r, "+10f");
    assert_eq!(r.span(r.v[2]), (105, 165));
    // what cannot be is said, and nothing changes
    let before = r.p();
    typed(&mut r, "900f");
    assert!(*r.p() == *before);
    // below the field, which keeps what was typed
    let note = r.h.tree().nodes.iter().find(|n| n.path.ends_with("refused")).map(|n| n.label.clone());
    assert!(note.as_deref().is_some_and(|n| n.contains("500")), "{note:?}");
}
/// What is bypassed is seen in the viewer, and pressing it there takes it back (I-5).
#[test]
fn bypass_is_seen_and_taken_back() {
    let mut r = Rig::new();
    for (id, key) in [("viewer.bypassGrades", "noGrades"), ("viewer.bypassEffects", "noEffects"), ("viewer.bypassComps", "noComps")] {
        r.cmd(id);
        assert!(r.h.ui.cmds.is_on(id));
        let tree = r.h.dump();
        assert!(tree.contains(key), "{key} is not shown\n{tree}");
        r.cmd(id);
        assert!(!r.h.ui.cmds.is_on(id) && !r.h.dump().contains(key));
    }
    r.cmd("play.scrub");
    assert!(!r.sh.s.playback().scrubs() && !r.h.ui.cmds.is_on("play.scrub"));
    r.cmd("play.scrub");
    assert!(r.sh.s.playback().scrubs());
    assert!(!r.why("still.markers").is_empty());
    r.sh.s.app.call(&pn_commands::Ctx::none(), "marker", json!({"op": "add", "at": "10f", "name": "x"})).unwrap();
    r.settle();
    assert!(r.why("still.markers").is_empty());
}

// ------------------------------------------------------------------ the table
mod table {
    use super::*;
    use pn_views::Session;
    use pn_views::browser::{Browser, View};
    struct Pool {
        s: Session,
        b: Browser,
        h: Headless,
    }
    fn step(s: &mut Session, b: &mut Browser, ui: &mut Ui) {
        if ui.cmds.get("media.import").is_none() {
            ui.cmds.register(pn_views::registry::CMDS);
        }
        s.begin_frame();
        pn_views::verbs::update(s, ui);
        let r = ui.screen();
        b.ui(ui, s, r, View::Pool);
        pn_views::verbs::dispatch(s, ui);
        s.end_frame();
    }
    impl Pool {
        fn run(&mut self, script: &str) {
            let Pool { s, b, h } = self;
            if let Err(e) = h.run(script, &mut |ui| step(s, b, ui)) {
                panic!("{script}: {e:#}\n{}", h.dump());
            }
            h.settle(0.3, &mut |ui| step(s, b, ui));
        }
        fn item(&self) -> MediaItem {
            let p = self.s.app.engine.doc.snapshot();
            (**p.media.values().next().unwrap()).clone()
        }
        /// The pointer over the cell of a column in the only row.
        fn over(&mut self, col: &str) {
            let d = self.h.dump();
            let l = d.lines().find(|l| l.starts_with(&format!("pool/table/{col} "))).unwrap_or_else(|| panic!("no column {col}\n{d}"));
            let at: Vec<f32> = l.split_whitespace().rev().nth(1).unwrap().split(',').map(|x| x.parse().unwrap()).collect();
            self.run(&format!("mouse {} {}\nwait 0.1", at[0] + 20.0, at[1] + 36.0));
        }
    }
    #[test]
    fn cells_are_written_in_place() {
        pn_ui::i18n::set_lang(pn_ui::prelude::Lang::En);
        pn_views::strings::register();
        let mut p = Project::default();
        footage(&mut p, "one.mov");
        let mut r = Pool { s: Session::new(App::new(Engine::with(Document::new(p)))), b: Browser::default(), h: Headless::new(2200.0, 700.0, 1.0) };
        r.run("wait 0.2\nclick browser.table");
        // words: the pencil, typing, Return; Esc takes it back
        r.over("notes");
        r.run("click pool/table/rows/0/notes\nkey cmd+a\ntype golden hour\nkey enter");
        assert_eq!(r.item().notes, "golden hour", "{}", r.h.dump());
        r.over("notes");
        r.run("click pool/table/rows/0/notes\nkey cmd+a\ntype nothing\nkey escape");
        assert_eq!(r.item().notes, "golden hour");
        // stars are pressed, the same one again takes the rating away
        r.over("rating");
        r.run("click pool/table/rows/0/star.4");
        assert_eq!(r.item().rating, 4);
        r.run("click pool/table/rows/0/star.4");
        assert_eq!(r.item().rating, 0);
        // one step each, with the name of the column
        let h = r.s.app.engine.doc.history();
        assert_eq!(h.iter().map(|x| pn_views::history::step_name(x)).skip(1).collect::<Vec<_>>(), ["Note · one.mov", "Rating · one.mov", "Rating · one.mov"]);
        r.s.app.engine.doc.undo();
        assert_eq!(r.item().rating, 4);
    }
}
/// Index, Compare: the other timeline is chosen, every difference is a row with where it was and is, a press goes there.
#[test]
fn two_timelines_are_compared_in_the_index() {
    let mut r = Rig::new();
    let mut list = pn_views::browser::versus::Versus::default();
    let area = pn_base::rect(0.0, 0.0, 500.0, 600.0);
    let mut go = |r: &mut Rig, script: &str| {
        let Rig { sh, h, .. } = r;
        h.run(script, &mut |ui: &mut Ui| {
            sh.s.begin_frame();
            let q = sh.s.seq().cloned().unwrap();
            list.ui(ui, &mut sh.s, area, &q, "");
            sh.s.end_frame();
        })
        .unwrap();
        h.dump()
    };
    let rows = |d: &str| d.matches("/row.").count();
    let d = go(&mut r, "wait 0.05");
    // EP02 has one picture of the same file, elsewhere; two more and all sounds are only here
    assert!(d.contains("added") && rows(&d) == 6, "{d}");
    r.sh.s.sel.clear();
    go(&mut r, "click row.5");
    assert_eq!(r.sh.s.sel.len(), 1);
    // a copy is the same until something changes
    r.sh.s.app.call(&pn_commands::Ctx::none(), "timeline", json!({"op": "duplicate", "timeline": format!("timeline:{}", r.s[0]), "name": "EP01 v2"})).unwrap();
    r.sh.s.app.call(&pn_commands::Ctx::none(), "timeline", json!({"op": "activate", "timeline": format!("timeline:{}", r.s[0])})).unwrap();
    let copy = r.p().sequences.values().find(|s| s.name == "EP01 v2").map(|s| s.id).unwrap();
    r.sh.s.app.call(&pn_commands::Ctx::none(), "timeline", json!({"op": "delete", "timeline": format!("timeline:{}", r.s[1])})).unwrap();
    let d = go(&mut r, "wait 0.05");
    assert!(d.contains("No differences"), "{d}");
    r.sh.s.app.call(&pn_commands::Ctx::none(), "edit", json!({"op": "nudge", "clips": [format!("clip:{}", r.v[2])], "dt": "5f", "linked": false})).unwrap();
    let d = go(&mut r, "wait 0.05");
    assert!(d.contains("moved") && rows(&d) == 1 && copy != 0, "{d}");
}
/// edit-subframe-audio, aud-keyframes: the edges of sound go by a tenth of a frame, the header says by how many samples they lie between frames, one
/// command puts them back; careful nudging moves keys of sound by a tenth of a frame, and those of pictures by a whole one.
#[test]
fn sound_and_its_keys_go_between_frames() {
    let mut r = Rig::new();
    let (a, tenth) = (r.a[2], f(1) / 10);
    r.select(&[a]);
    let was = r.clip(a);
    r.cmd("sound.headForward");
    assert_eq!((r.clip(a).start, r.clip(a).end(), r.clip(a).src_in), (was.start + tenth, was.end(), was.src_in + tenth));
    r.cmd("sound.headBack");
    r.cmd("sound.headBack");
    assert_eq!((r.clip(a).start, r.clip(a).end()), (was.start - tenth, was.end()));
    r.cmd("sound.tailBack");
    assert_eq!(r.clip(a).end(), was.end() - tenth);
    // 4 ms of 48 kHz: 192 samples
    let text = |r: &mut Rig| -> String { r.settle(); let Rig { sh, h, .. } = r; h.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui)).into_iter().map(|d| d.text.to_string()).collect::<Vec<_>>().join("|") };
    let t = text(&mut r);
    assert!(t.contains("−192") && t.matches("−192").count() >= 2, "both edges say it: {t}");
    r.cmd("sound.frames");
    assert_eq!((r.clip(a).start, r.clip(a).end(), r.clip(a).src_in), (was.start, was.end(), was.src_in));
    assert!(!text(&mut r).contains("−192"));
    r.cmd("sound.frames");
    assert_eq!(r.said(), "It is on frames already");
    r.cmd("sound.tailForward");
    assert_eq!(r.clip(a).end(), was.end() + tenth);
    // keys
    let s = r.p().active_sequence;
    r.sh.s.app.engine.doc.edit("keys", "", |p| {
        p.clip_mut(s, a)?.audio.set_f(schemas::clip_audio(), "volume", 0.0)?;
        for (id, set, t) in [(a, true, f(10)), (a, true, f(30))] {
            let _ = set;
            p.clip_mut(s, id)?.audio.add_key(schemas::clip_audio(), "volume", Keyframe::new(t, -6.0))?;
        }
        Ok(())
    }).unwrap();
    r.settle();
    let key = |t: Time| Obj::Key(format!("clip:{a}.volume").as_str().into(), t);
    let keys = |r: &Rig| r.clip(a).audio.keys("volume").unwrap().iter().map(|k| k.t).collect::<Vec<_>>();
    r.sh.s.sub.replace(key(f(10)));
    r.settle();
    r.cmd("object.nudgeForwardFine");
    assert_eq!(keys(&r), [f(10) + tenth, f(30)], "a tenth of a frame");
    r.cmd("object.nudgeBack");
    assert_eq!(keys(&r), [f(9) + tenth, f(30)], "a frame");
    let v = r.v[2];
    r.sh.s.app.engine.doc.edit("keys", "", |p| p.clip_mut(s, v)?.video.add_key(schemas::clip_video(), "opacity", Keyframe::new(f(10), 50.0))).unwrap();
    r.settle();
    r.sh.s.sub.replace(Obj::Key(format!("clip:{v}.opacity").as_str().into(), f(10)));
    r.settle();
    r.cmd("object.nudgeForwardFine");
    assert_eq!(r.clip(v).video.keys("opacity").unwrap()[0].t, f(11), "pictures are on frames");
}
/// Jump cuts and rewinds from the menu: one step, the sound goes along.
#[test]
fn a_jump_cut_and_a_rewind() {
    let mut r = Rig::new();
    r.select(&[r.v[1]]);
    r.once("ramp.jump_cut");
    assert_eq!((r.span(r.v[1]), r.span(r.a[1])), ((50, 95), (50, 95)));
    r.undo();
    r.once("ramp.rewind");
    let (a, b) = r.span(r.v[1]);
    assert!((b - a - 112).abs() <= 1 && r.span(r.a[1]) == (a, b) && r.clip(r.v[1]).remap.len() == 8, "{:?} {:?}", (a, b), r.clip(r.v[1]).remap);
    r.undo();
    r.once("ramp.boomerang");
    let (a, b) = r.span(r.v[1]);
    assert!((b - a - 150).abs() <= 1 && r.span(r.a[1]) == (a, b), "{:?}", (a, b));
    r.undo();
    // with markers it jumps there
    r.sh.s.app.call(&pn_commands::Ctx::none(), "marker", json!({"op": "add", "clip": format!("clip:{}", r.v[1]), "at": "70f", "name": "here"})).unwrap();
    r.settle();
    r.once("ramp.jump_cut");
    assert_eq!(r.span(r.v[1]), (50, 90), "ten frames at the marker");
}
/// An outline from the menu of a clip: it is in the picture as an effect of the clip (its handles: viewer.rs), and an effect that is chosen gets one of its
/// own.
#[test]
fn an_outline_of_a_clip_and_of_an_effect() {
    let mut r = Rig::new();
    r.select(&[r.v[1]]);
    r.at(60);
    r.once("mask.ellipse");
    let fx = r.clip(r.v[1]).fx;
    assert_eq!((fx.len(), fx[0].kind.as_str(), fx[0].masks.len()), (1, "mask", 1));
    // an effect that is chosen: an outline of that one
    r.sh.s.app.call(&pn_commands::Ctx::none(), "fx", json!({"op": "add", "target": format!("clip:{}", r.v[1]), "type": "gaussian_blur"})).unwrap();
    r.settle();
    let blur = r.clip(r.v[1]).fx.iter().find(|e| e.kind == "gaussian_blur").unwrap().id;
    let o = Obj::Fx(r.v[1], blur);
    r.sh.s.set_sub(o);
    r.settle();
    r.once("mask.rectangle");
    let c = r.clip(r.v[1]);
    assert_eq!(c.fx.iter().map(|e| (e.kind.as_str(), e.masks.len())).collect::<Vec<_>>(), [("mask", 1), ("gaussian_blur", 1)]);
    // sound has none, and what cannot be says why
    r.sh.s.sel.clear();
    r.at(110);
    for id in ["mask.ellipse", "mask.rectangle", "lens.straighten", "lens.profile", "lens.save", "clip.reframe"] {
        assert!(!r.why(id).is_empty(), "{id} has no reason");
    }
}
/// A picture between letters by hand: the one that is chosen in the pool stands behind the last letter of the title under the playhead; without a picture or a
/// title the command says why.
#[test]
fn a_chosen_picture_is_a_letter_of_the_title() {
    let mut r = Rig::new();
    let dir = std::env::temp_dir().join(format!("pn-title-picture-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("logo.png");
    pn_media::save_image(&file, &pn_media::Image { w: 40, h: 20, px: vec![[0.8, 0.2, 0.1, 1.0]; 800], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let ctx = pn_commands::Ctx::none();
    let m = r.sh.s.app.call(&ctx, "media_import", json!({"paths": [file]})).unwrap().json["imported"][0]["id"].as_str().unwrap().to_string();
    let m: Id = m.trim_start_matches("media:").parse().unwrap();
    r.sh.s.sel.clear();
    r.sh.s.sel.add(Obj::Media(m));
    r.at(110);
    assert!(r.why("title.picture").contains("No title"), "{}", r.why("title.picture"));
    let t = r.sh.s.app.call(&ctx, "title", json!({"op": "add", "text": "By ", "at": "4", "dur": "1"})).unwrap().json["clip"].as_str().unwrap().to_string();
    let t: Id = t[5..].parse().unwrap();
    r.sh.s.sel.clear();
    r.settle();
    assert!(r.why("title.picture").contains("picture"), "{}", r.why("title.picture"));
    r.sh.s.sel.add(Obj::Media(m));
    r.settle();
    r.once("title.picture");
    let c = r.clip(t);
    assert_eq!((c.gen_params.text("text"), c.runs.len(), c.runs[0].from, c.runs[0].to), ("By \u{25a0}", 1, 3, 4));
    assert!(c.runs[0].image.ends_with("logo.png"), "{:?}", c.runs);
    let _ = std::fs::remove_dir_all(dir);
}
