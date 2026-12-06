//! The angle grid, live switching with the number keys, the Inspector of multicam clips and takes, and trimming while playing, driven like a
//! person would.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::inspector::{Inspector, Width};
use pn_views::session::Page;
use pn_views::viewer::Viewer;
use pn_views::{Obj, Session};
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

const R: FrameRate = FrameRate::new(25, 1);
fn save(h: &mut Headless, name: &str) {
    if let Ok(d) = std::env::var("POUNCE_SHOTS") {
        h.save_png(format!("{d}/{name}.png")).unwrap();
    }
}
fn solid(p: &mut Project, start: i64, frames: i64, c: [f32; 4]) -> Clip {
    let mut k = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), name: "solid".into(), start: R.from_frame(start), dur: R.from_frame(frames), ..Default::default() };
    k.gen_params.set(schemas::generator("solid").unwrap(), "color", c, None).unwrap();
    k
}
/// Four angles of one colour each in a multicam clip of 400 frames.
fn project(angles: usize) -> (Project, Id, Id) {
    let mut p = Project::default();
    let colours = [[0.8, 0.1, 0.1, 1.0], [0.1, 0.8, 0.1, 1.0], [0.1, 0.1, 0.8, 1.0], [0.7, 0.7, 0.1, 1.0]];
    let (mut video, mut audio) = (vec![], vec![]);
    for i in 0..angles {
        let k = solid(&mut p, 0, 400, colours[i % 4]);
        let name = format!("Cam {}", i + 1);
        video.push(Arc::new(Track { id: p.new_id(), name: name.clone(), clips: vec![Arc::new(k)], ..Default::default() }));
        audio.push(Arc::new(Track { id: p.new_id(), kind: TrackKind::Audio, name, ..Default::default() }));
    }
    let mc = p.add_sequence(Sequence { name: "cams".into(), rate: R, width: 640, height: 360, multicam: true, video, audio, ..Default::default() });
    let c = Clip { id: p.new_id(), kind: ClipKind::Multicam, sequence: mc, name: "Talk".into(), dur: R.from_frame(400), ..Default::default() };
    let id = c.id;
    let t = Track { id: p.new_id(), target: true, clips: vec![Arc::new(c)], ..Default::default() };
    let q = p.add_sequence(Sequence { name: "EP01".into(), rate: R, width: 1280, height: 720, video: vec![Arc::new(t)], ..Default::default() });
    p.active_sequence = q;
    (p, mc, id)
}
struct Rig {
    s: Session,
    v: Viewer,
    i: Inspector,
    h: Headless,
}
fn frame(s: &mut Session, v: &mut Viewer, i: &mut Inspector, ui: &mut Ui) {
    if ui.cmds.get("play.toggle").is_none() {
        ui.cmds.register(pn_views::registry::CMDS);
    }
    s.begin_frame();
    pn_views::verbs::update(s, ui);
    let mut r = ui.screen();
    let side = r.cut_r(320.0);
    v.ui(ui, s, r);
    i.ui(ui, s, side, Width::Narrow);
    pn_views::verbs::dispatch(s, ui);
    s.end_frame();
}
impl Rig {
    fn new(p: Project) -> Rig {
        pn_views::strings::register();
        pn_ui::i18n::set_lang(pn_ui::i18n::Lang::En);
        let mut s = Session::new(App::new(Engine::with(Document::new(p))));
        s.page = Page::Edit;
        s.toggles.beside = true;
        let mut r = Rig { s, v: Viewer::default(), i: Inspector::default(), h: Headless::new(1500.0, 700.0, 1.0) };
        for _ in 0..30 {
            r.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        r
    }
    fn step(&mut self) {
        let Rig { s, v, i, h } = self;
        h.step(1.0 / 60.0, &mut |ui| frame(s, v, i, ui));
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { s, v, i, h } = self;
        h.run(script, &mut |ui| frame(s, v, i, ui)).unwrap();
        self.step();
    }
    /// Refreshes of 60 Hz for some time.
    fn watch(&mut self, secs: f64) {
        let t0 = Instant::now();
        while t0.elapsed().as_secs_f64() < secs {
            self.step();
            std::thread::sleep(Duration::from_millis(8));
        }
    }
    fn seq(&self) -> Arc<Sequence> {
        self.s.app.engine.doc.snapshot().active().cloned().unwrap()
    }
    fn node(&self, part: &str) -> String {
        self.h.tree().nodes.iter().find(|n| n.path.contains(part)).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no {part} in\n{}", self.h.dump()))
    }
    fn angles(&self) -> Vec<(i64, u32)> {
        self.seq().video[0].clips.iter().map(|c| (R.to_frame(c.start), c.angle)).collect()
    }
}

#[test]
fn number_keys_cut_live_and_a_pass_is_one_step() {
    let (p, _, _) = project(4);
    let mut r = Rig::new(p);
    let before = r.s.app.engine.doc.snapshot();
    let (pos, _) = r.s.app.engine.doc.position();
    r.s.app.engine.playback.play(1.0);
    // until it has played on, however busy the machine is
    let on = |r: &mut Rig, from: i64| {
        let t0 = Instant::now();
        while R.to_frame(r.s.app.engine.playback.position()) < from && t0.elapsed() < Duration::from_secs(20) {
            r.watch(0.02);
        }
    };
    let mut pressed = vec![];
    for k in ["2", "3", "1", "4"] {
        on(&mut r, pressed.last().unwrap_or(&0) + 10);
        pressed.push(R.to_frame(r.s.app.engine.playback.position()));
        r.run(&format!("key {k}"));
    }
    let a = r.angles();
    assert_eq!(a.iter().map(|x| x.1).collect::<Vec<_>>(), [0, 1, 2, 0, 3], "{a:?}");
    for (got, want) in a[1..].iter().zip(&pressed) {
        assert!((got.0 - want).abs() <= 4, "every press is a cut where it was: {a:?} {pressed:?}");
    }
    // the same angle again is no cut
    r.run("key 4");
    assert_eq!(r.angles().len(), 5);
    r.s.app.engine.playback.pause();
    r.watch(0.2);
    assert_eq!(r.s.app.engine.doc.position().0, pos + 1, "the whole pass is one step");
    // another pass is another step
    r.s.app.engine.playback.seek(R.from_frame(200), false);
    r.s.app.engine.playback.play(1.0);
    on(&mut r, 206);
    r.run("key 2");
    r.s.app.engine.playback.pause();
    r.watch(0.1);
    assert_eq!(r.s.app.engine.doc.position().0, pos + 2);
    r.s.app.engine.doc.undo();
    assert_eq!(r.angles().len(), 5);
    r.s.app.engine.doc.undo();
    assert_eq!(r.s.app.engine.doc.snapshot(), before, "byte for byte");
}
#[test]
fn the_grid_plays_with_the_programme() {
    let (p, _, _) = project(9);
    let mut r = Rig::new(p);
    save(&mut r.h, "grid-still");
    let pb = r.s.app.engine.playback.clone();
    pb.play(1.0);
    r.watch(1.0);
    pb.reset_stats();
    r.watch(2.0);
    let st = pb.stats();
    save(&mut r.h, "grid-live");
    println!("grid: programme shown {} dropped {}", st.shown, st.dropped);
    assert!(st.shown > 20, "{st:?}");
    for i in 0..9 {
        r.node(&format!("/angle.{i}"));
    }
    // playing, one click is a cut
    let path = r.node("/angle.5");
    r.run(&format!("click {path}"));
    pb.pause();
    r.watch(0.2);
    assert_eq!(r.angles().last().unwrap().1, 5);
}
#[test]
fn the_inspector_shows_angles_sound_and_grade() {
    let (p, mc, id) = project(4);
    let mut r = Rig::new(p);
    r.s.sel.replace(Obj::Clip(id));
    r.s.held = true;
    r.watch(0.2);
    save(&mut r.h, "inspector-multicam");
    let row = r.node("mc.angle.2");
    r.run(&format!("dblclick {row}"));
    assert_eq!(r.angles()[0].1, 2, "the playhead is at the head of the clip: all of it changes");
    let p = |r: &Rig| r.s.app.engine.doc.snapshot();
    // sound follows
    for (label, mode) in [("Every track", AngleSound::Tracks), ("All channels", AngleSound::Adaptive), ("Mix", AngleSound::Mix), ("Follow", AngleSound::Follow)] {
        let list = r.node("mc.sound");
        r.run(&format!("click {list}"));
        r.watch(0.1);
        r.run(&format!("click {label}"));
        r.watch(0.1);
        assert_eq!(p(&r).seq(mc).unwrap().angle_sound, mode, "{label}");
    }
    // its grade in place of the angle's, set aside, and back
    use pn_model::edit::Graded;
    assert_eq!(Graded::of(r.seq().clip(id).unwrap()), Graded::Over, "as it always was");
    for (key, how) in [("replace", Graded::Replace), ("angle", Graded::Angle)] {
        let n = r.node(&format!("mc.grade/{key}"));
        r.run(&format!("click {n}"));
        assert_eq!(Graded::of(r.seq().clip(id).unwrap()), how);
    }
    r.s.app.engine.doc.undo();
    r.s.app.engine.doc.undo();
    r.watch(0.1);
}
/// What follows and whose grade it is are verbs too (menu, palette, a key of one's own): they go there and back, and nothing is lost on the way.
#[test]
fn follow_and_own_grade_by_their_verbs() {
    use pn_model::edit::Graded;
    let (p, mc, id) = project(4);
    let mut r = Rig::new(p);
    r.s.sel.replace(Obj::Clip(id));
    r.s.held = true;
    r.watch(0.2);
    let doc = r.s.app.engine.doc.clone();
    r.s.app.call(&pn_commands::Ctx::none(), "grade", serde_json::json!({"op": "cdl_set", "clip": format!("clip:{id}"), "sat": 0})).unwrap();
    r.watch(0.1);
    let held = doc.snapshot();
    for on in ["multicam.follow", "multicam.ownGrade"] {
        let at = doc.position().0;
        r.run(&format!("command {on}"));
        let now = doc.snapshot();
        if on == "multicam.follow" {
            assert_eq!(now.seq(mc).unwrap().angle_sound, AngleSound::Follow);
        } else {
            assert_eq!(Graded::of(r.seq().clip(id).unwrap()), Graded::Replace);
        }
        assert_eq!(doc.position().0, at + 1, "{on}: one step");
        r.run(&format!("command {on}"));
        let back = doc.snapshot();
        assert_eq!(back.seq(mc).unwrap().angle_sound, AngleSound::Locked);
        assert_eq!(Graded::of(r.seq().clip(id).unwrap()), Graded::Over);
        let grade = |p: &Project| p.active().unwrap().clip(id).unwrap().grade.clone();
        assert!(grade(&back) == grade(&held), "{on}: the grade of the cut is what it was");
        assert!(doc.undo() && doc.undo());
        r.watch(0.1);
        assert_eq!(doc.snapshot(), held, "byte for byte");
    }
}
#[test]
fn takes_are_chosen_in_the_inspector() {
    let mut p = Project::default();
    let m = |p: &mut Project, name: &str| {
        let mut m = MediaItem { name: name.into(), path: format!("/no/{name}"), ..Default::default() };
        m.info.video.push(VideoStream { codec: "h264".into(), width: 640, height: 360, rate: R, frames: 500, duration: Time::SECOND * 20, ..Default::default() });
        m.info.duration = Time::SECOND * 20;
        p.add_media(m)
    };
    let (a, b) = (m(&mut p, "a.mov"), m(&mut p, "b.mov"));
    let s = pn_model::edit::sequence_from_media(&mut p, &[a], "T").unwrap();
    p.active_sequence = s;
    let id = p.seq(s).unwrap().video[0].clips[0].id;
    pn_model::edit::add_take(&mut p, s, id, &pn_model::edit::SourceSpec { media: b, ..Default::default() }, true).unwrap();
    let mut r = Rig::new(p);
    r.s.sel.replace(Obj::Clip(id));
    r.s.held = true;
    r.watch(0.2);
    let row = r.node("take.1");
    r.run(&format!("click {row}"));
    assert_eq!(r.seq().clip(id).unwrap().media, b);
    r.run("command take.prev");
    assert_eq!(r.seq().clip(id).unwrap().media, a);
    r.run("command take.finalise");
    assert!(r.seq().clip(id).unwrap().takes.is_empty());
}
#[test]
fn an_edit_moves_while_it_plays() {
    // two clips with handles
    let mut p = Project::default();
    let mut item = MediaItem { name: "a.mov".into(), path: "/no/a.mov".into(), ..Default::default() };
    item.info.video.push(VideoStream { codec: "h264".into(), width: 640, height: 360, rate: R, frames: 1000, duration: Time::SECOND * 40, ..Default::default() });
    item.info.duration = Time::SECOND * 40;
    let m = p.add_media(item);
    let s = pn_model::edit::new_sequence(&mut p, "T", R, 640, 360, 1, 1).unwrap();
    p.active_sequence = s;
    for (a, b) in [(100, 200), (500, 600)] {
        let src = pn_model::edit::SourceSpec { media: m, src_in: Some(R.from_frame(a)), src_out: Some(R.from_frame(b)), ..Default::default() };
        pn_model::edit::place(&mut p, s, &src, pn_model::edit::PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
    }
    let mut r = Rig::new(p);
    let before = r.s.app.engine.doc.snapshot();
    let (a, b) = (r.seq().video[0].clips[0].id, r.seq().video[0].clips[1].id);
    let pb = r.s.app.engine.playback.clone();
    let play = |r: &mut Rig, edge: Obj, key: &str| -> i64 {
        pb.seek(R.from_frame(100), false);
        r.s.sel.replace(edge);
        r.s.held = true;
        r.watch(0.1);
        r.run("keydown t");
        r.run(&format!("key {key}"));
        // however busy the machine is
        let t0 = Instant::now();
        while (R.to_frame(pb.position()) - 100).abs() < 14 && t0.elapsed() < Duration::from_secs(20) {
            r.watch(0.05);
        }
        let at = R.to_frame(pb.position());
        r.run("keyup t");
        r.watch(0.2);
        at
    };
    // the tail of the first gets longer while it plays on; what follows moves by exactly that
    let at = play(&mut r, Obj::Cut(a, pn_views::Edge::Tail), "l");
    let q = r.seq();
    let d = R.to_frame(q.clip(a).unwrap().end()) - 100;
    println!("dynamic trim: played to {at}, the tail moved by {d}");
    assert!(d > 8 && (d - (at - 100)).abs() <= 3, "{d} {at}");
    assert_eq!((R.to_frame(q.clip(b).unwrap().start), R.to_frame(q.video[0].end())), (100 + d, 200 + d));
    assert_eq!(R.to_frame(q.clip(b).unwrap().src_in), 500, "the second is what it was");
    r.s.app.engine.doc.undo();
    assert_eq!(r.s.app.engine.doc.snapshot(), before, "one step");
    // the head of the second, backwards: it begins earlier
    let at = play(&mut r, Obj::Cut(b, pn_views::Edge::Head), "j");
    let q = r.seq();
    let d = 500 - R.to_frame(q.clip(b).unwrap().src_in);
    println!("dynamic trim: played back to {at}, the head moved by {d}");
    assert!(d > 8 && (d - (100 - at)).abs() <= 3, "{d} {at}");
    assert_eq!((R.to_frame(q.clip(b).unwrap().start), R.to_frame(q.video[0].end())), (100, 200 + d));
    r.s.app.engine.doc.undo();
    // Esc leaves it as it was
    pb.seek(R.from_frame(100), false);
    r.s.sel.replace(Obj::Cut(b, pn_views::Edge::Head));
    r.s.held = true;
    r.run("keydown t");
    r.run("key l");
    r.watch(0.5);
    r.run("key escape");
    r.run("keyup t");
    r.watch(0.2);
    assert_eq!(r.s.app.engine.doc.snapshot(), before);
    let _ = json!({});
}
/// With the switch that keeps sync (`toggle.keepSync`) what moves while it plays keeps it: music across the cut is opened by as much as the tail gets longer, and the
/// music behind it is as far from the second clip as it was. Without the switch it is whole.
#[test]
fn an_edit_that_moves_while_it_plays_keeps_sync() {
    let mut p = Project::default();
    let item = |p: &mut Project, name: &str, video: bool| {
        let mut m = MediaItem { name: name.into(), path: format!("/no/{name}"), ..Default::default() };
        m.info.duration = Time::SECOND * 40;
        if video {
            m.info.video.push(VideoStream { codec: "h264".into(), width: 640, height: 360, rate: R, frames: 1000, duration: Time::SECOND * 40, ..Default::default() });
        } else {
            m.info.audio.push(AudioStream { sample_rate: 48000, channels: 2, duration: Time::SECOND * 40, ..Default::default() });
        }
        p.add_media(m)
    };
    let (m, music) = (item(&mut p, "a.mov", true), item(&mut p, "m.wav", false));
    let s = pn_model::edit::new_sequence(&mut p, "T", R, 640, 360, 1, 1).unwrap();
    p.active_sequence = s;
    for (a, b) in [(100, 200), (500, 600)] {
        let src = pn_model::edit::SourceSpec { media: m, src_in: Some(R.from_frame(a)), src_out: Some(R.from_frame(b)), ..Default::default() };
        pn_model::edit::place(&mut p, s, &src, pn_model::edit::PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
    }
    let src = pn_model::edit::SourceSpec { media: music, src_in: Some(Time::ZERO), src_out: Some(R.from_frame(200)), ..Default::default() };
    pn_model::edit::place(&mut p, s, &src, pn_model::edit::PlaceMode::Overwrite, Time::ZERO, None, None, None).unwrap();
    assert_eq!(p.seq(s).unwrap().audio[0].clips.len(), 1);
    for on in [false, true] {
        let mut r = Rig::new(p.clone());
        r.s.toggles.keep_sync = on;
        let a = r.seq().video[0].clips[0].id;
        let pb = r.s.app.engine.playback.clone();
        pb.seek(R.from_frame(100), false);
        r.s.sel.replace(Obj::Cut(a, pn_views::Edge::Tail));
        r.s.held = true;
        r.watch(0.1);
        r.run("keydown t");
        r.run("key l");
        let t0 = Instant::now();
        while R.to_frame(pb.position()) < 114 && t0.elapsed() < Duration::from_secs(20) {
            r.watch(0.05);
        }
        r.run("keyup t");
        r.watch(0.2);
        let q = r.seq();
        let d = R.to_frame_round(q.clip(a).unwrap().end()) - 100;
        let music: Vec<(i64, i64)> = q.audio[0].clips.iter().map(|c| (R.to_frame_round(c.start), R.to_frame_round(c.end()))).collect();
        println!("keep sync {on}: {d} longer, {music:?}");
        assert!(d > 8, "{d}");
        assert_eq!(music, if on { vec![(0, 100), (100 + d, 200 + d)] } else { vec![(0, 200)] }, "keep sync {on}");
    }
}
/// The conversation of `pn-commands/tests/stage` (made there), cut by voice in the Inspector; pictures for people.
#[test]
#[ignore = "needs the films of pn-commands tests; pictures with POUNCE_SHOTS"]
fn cuts_by_voice_are_shown_before_they_are_made() {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/media/fixtures/multicam-1");
    let files: Vec<String> = ["left.mov", "right.mov", "wide.mov", "recorder.wav"].iter().map(|f| d.join(f).to_string_lossy().into_owned()).collect();
    let app = App::new(Engine::new());
    let call = |tool: &str, a: serde_json::Value| app.call(&pn_commands::Ctx::none(), tool, a).unwrap().json;
    call("media_import", json!({"paths": files}));
    let p = app.engine.doc.snapshot();
    let ids: Vec<String> = p.media.keys().map(|i| format!("media:{i}")).collect();
    call("timeline", json!({"op": "create", "name": "Talk", "rate": "25", "size": [1280, 720]}));
    let o = call("multicam", json!({"op": "create", "media": ids, "names": "file", "name": "Talk", "place": true}));
    let id: Id = o["placed"]["video"][0].as_str().unwrap()[5..].parse().unwrap();
    for lang in [pn_ui::i18n::Lang::En, pn_ui::i18n::Lang::Zh] {
        let mut r = Rig::new((*app.engine.doc.snapshot()).clone());
        pn_ui::i18n::set_lang(lang);
        r.s.sel.replace(Obj::Clip(id));
        r.s.held = true;
        r.s.app.engine.playback.seek(R.from_frame(260), false);
        r.run("command multicam.voice");
        let t0 = Instant::now();
        while pn_views::verbs::multicam::voice(&mut r.h.ui).is_none() {
            assert!(t0.elapsed() < Duration::from_secs(60), "nothing was found");
            r.watch(0.1);
        }
        r.watch(0.6);
        let name = if lang == pn_ui::i18n::Lang::En { "en" } else { "zh" };
        save(&mut r.h, &format!("voice-{name}"));
        r.s.app.engine.playback.play(1.0);
        r.watch(2.0);
        save(&mut r.h, &format!("voice-live-{name}"));
        r.s.app.engine.playback.pause();
        r.watch(0.2);
        let make = r.node("mcs.apply");
        r.run(&format!("click {make}"));
        assert!(r.seq().video[0].clips.len() > 8);
        assert!(pn_views::verbs::multicam::voice(&mut r.h.ui).is_none());
        r.watch(0.5);
        save(&mut r.h, &format!("voice-done-{name}"));
    }
    pn_ui::i18n::set_lang(pn_ui::i18n::Lang::En);
}

// ------------------------------------------------------------------ the grid
fn cell(r: &Rig, i: usize) -> Option<Rect> {
    r.h.tree().nodes.iter().find(|n| n.path.ends_with(&format!("/angle.{i}")) && n.visible.w > 0.0).map(|n| n.rect)
}
fn shown(r: &Rig) -> Vec<usize> {
    (0..40).filter(|i| cell(r, *i).is_some()).collect()
}
fn looks(r: &mut Rig, b: Rect) -> [u8; 3] {
    let px = r.h.pixels().unwrap();
    let i = ((b.cy() as u32 * r.h.pixel_size().0 + b.cx() as u32) * 4) as usize;
    [px[i], px[i + 1], px[i + 2]]
}
/// 2, 4, 9, 16 or 25 angles at a time: as many cells, each with its name, its picture and its meter's place; the pages are flipped by commands, buttons and
/// agents; the page that shows the first one that was seen stays when the size changes.
#[test]
fn a_page_has_as_many_angles_as_were_chosen() {
    let (p, mc, _) = project(30);
    let mut r = Rig::new(p);
    for (id, n) in [("multicam.grid2", 2usize), ("multicam.grid4", 4), ("multicam.grid9", 9), ("multicam.grid16", 16), ("multicam.grid25", 25), ("multicam.gridAll", 25)] {
        r.run(&format!("command {id}"));
        r.watch(0.15);
        assert_eq!(shown(&r), (0..n).collect::<Vec<_>>(), "{id}");
        let cells: Vec<Rect> = (0..n).map(|i| cell(&r, i).unwrap()).collect();
        let side = (n as f32).sqrt();
        let (cols, rows) = if n == 2 { (2, 1) } else { (side as usize, side as usize) };
        for (i, b) in cells.iter().enumerate() {
            assert!(b.w > 8.0 && (b.w / b.h - 16.0 / 9.0).abs() < 0.12, "{id}: {b:?}");
            assert!((b.x - cells[i % cols].x).abs() < 0.6 && (b.y - cells[i / cols * cols].y).abs() < 0.6, "{id}: {i} is out of line");
            assert!(i + 1 >= n || (i + 1) % cols == 0 || (cells[i + 1].x - b.r() - 1.0).abs() < 0.6, "{id}: gaps are one point");
        }
        assert_eq!(n.div_ceil(cols), rows);
        let name = &r.h.tree().nodes.iter().find(|x| x.path.ends_with("/angle.1")).unwrap().label.clone();
        assert!(name.contains("Cam 2"), "{name}");
    }
    let pages = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.ends_with("angles.page")).map(|n| n.value.clone());
    r.run("command multicam.grid9");
    r.watch(0.1);
    assert_eq!(pages(&r).as_deref(), Some("Angles 1 to 9 of 30"));
    assert_eq!(r.h.ui.cmds.reason("multicam.previousPage"), Some("No more angles"));
    for (to, first, n) in [("command multicam.nextPage", 9usize, 9usize), ("command multicam.nextPage", 18, 9), ("command multicam.nextPage", 27, 3), ("command multicam.previousPage", 18, 9)] {
        r.run(to);
        r.watch(0.1);
        assert_eq!(shown(&r), (first..first + n).collect::<Vec<_>>(), "{to}");
    }
    // (of the third page the names are those of its angles)
    for i in [18usize, 20, 26] {
        let name = r.h.tree().nodes.iter().find(|x| x.path.ends_with(&format!("/angle.{i}"))).unwrap().label.clone();
        assert!(name.contains(&format!("Cam {}", i + 1)), "{i}: {name}");
    }
    let b = r.node("multicam.nextPage");
    r.run(&format!("click {b}"));
    r.watch(0.1);
    assert_eq!((shown(&r)[0], r.h.ui.cmds.reason("multicam.nextPage")), (27, Some("No more angles")));
    // smaller pages: the one that was seen first is still seen
    r.run("command multicam.grid4");
    r.watch(0.1);
    assert!(shown(&r).contains(&27), "{:?}", shown(&r));
    // one click in the list
    let list = r.node("angles.grid");
    r.run(&format!("click {list}"));
    r.watch(0.1);
    r.run("click 16");
    r.watch(0.1);
    assert_eq!(r.s.viewer.grid, 16);
    // a cell of a later page cuts to its angle
    r.run("command multicam.grid9");
    r.watch(0.15);
    let at = r.node("/angle.12");
    r.run(&format!("dblclick {at}"));
    assert_eq!(r.angles().last().unwrap().1, 12);
    assert!(r.s.app.engine.doc.snapshot().seq(mc).is_some());
}
/// The grid shows what every angle shows at the playhead: where that goes the pictures go, standing still and playing.
#[test]
fn the_grid_goes_with_the_playhead() {
    let (mut p, mc, _) = project(4);
    let q = p.seq_mut(mc).unwrap();
    for (i, t) in q.video.iter_mut().enumerate() {
        let c = Arc::make_mut(&mut Arc::make_mut(t).clips[0]);
        let key = |n: i64, v: f32| {
            let mut k = Keyframe::new(R.from_frame(n), v);
            k.v = [v, v, v, 1.0];
            k
        };
        // each begins at another light and they get brighter
        c.gen_params.set_keys(schemas::generator("solid").unwrap(), "color", vec![key(0, 0.05 + 0.02 * i as f32), key(399, 0.9)]).unwrap();
    }
    let mut r = Rig::new(p);
    let pb = r.s.app.engine.playback.clone();
    let mut last = [0u8; 4];
    for at in [0i64, 120, 300] {
        pb.seek(R.from_frame(at), false);
        let t0 = Instant::now();
        let mut now = [0u8; 4];
        while t0.elapsed() < Duration::from_secs(10) {
            r.watch(0.1);
            now = std::array::from_fn(|i| {
                let b = cell(&r, i).unwrap();
                looks(&mut r, b)[0]
            });
            if (0..4).all(|i| now[i] > last[i].saturating_add(8)) {
                break;
            }
        }
        assert!((0..4).all(|i| now[i] > last[i].saturating_add(8)), "at {at}: {now:?} after {last:?}");
        last = now;
    }
    // it plays along
    pb.seek(Time::ZERO, false);
    r.watch(0.4);
    let first = {
        let b = cell(&r, 2).unwrap();
        looks(&mut r, b)[0]
    };
    pb.play(1.0);
    r.watch(2.5);
    let b = cell(&r, 2).unwrap();
    let later = looks(&mut r, b)[0];
    pb.pause();
    assert!(later > first + 5, "{first} {later}");
}
/// The whole display shows the grid, number keys cut as ever, and Esc or the command brings the window back.
#[test]
fn the_angles_have_the_whole_display() {
    use pn_views::Shell;
    let (p, _, id) = project(4);
    pn_views::strings::register();
    pn_ui::i18n::set_lang(pn_ui::i18n::Lang::En);
    let _home = pn_base::Home::new();
    let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
    sh.s.page = Page::Edit;
    let mut h = Headless::new(1600.0, 900.0, 1.0);
    let steps = |sh: &mut Shell, h: &mut Headless, n: usize| (0..n).for_each(|_| h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui)));
    steps(&mut sh, &mut h, 6);
    sh.s.sel.replace(Obj::Clip(id));
    sh.s.held = true;
    steps(&mut sh, &mut h, 4);
    let run = |sh: &mut Shell, h: &mut Headless, c: &str| {
        h.run(c, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{c}: {e:#}"));
        (0..6).for_each(|_| h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui)));
    };
    run(&mut sh, &mut h, "command multicam.fullScreen");
    assert!(sh.s.win.cinema && sh.s.viewer.grid_full);
    let wide: Vec<Rect> = (0..4).filter_map(|i| h.tree().nodes.iter().find(|n| n.path.ends_with(&format!("/angle.{i}")) && n.visible.w > 0.0).map(|n| n.rect)).collect();
    assert!(wide.len() == 4 && wide[0].w * 2.0 > 1300.0, "{wide:?}\n{}", h.dump());
    assert!(h.tree().find("edit/timeline").is_none(), "nothing else is there");
    sh.s.app.engine.playback.seek(R.from_frame(50), false);
    steps(&mut sh, &mut h, 3);
    run(&mut sh, &mut h, "key 3");
    let q = sh.s.app.engine.doc.snapshot().active().cloned().unwrap();
    assert_eq!(q.video[0].clips.iter().map(|c| c.angle).collect::<Vec<_>>(), [0, 2]);
    run(&mut sh, &mut h, "key esc");
    assert!(!sh.s.win.cinema && !sh.s.viewer.grid_full);
    assert!(h.tree().find("edit/timeline").is_some() || h.tree().nodes.iter().any(|n| n.path.contains("timeline")), "{}", h.dump());
    run(&mut sh, &mut h, "command multicam.fullScreen");
    run(&mut sh, &mut h, "command multicam.fullScreen");
    assert!(!sh.s.win.cinema && !sh.s.viewer.grid_full);
}
/// The bar of a cell is as high as what its angle recorded is loud, while it plays: -6 dB fills nine tenths of it, -40 dB a third, silence nothing.
#[test]
fn bars_show_what_an_angle_hears() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("bars-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = |name: &str, amp: f64| -> String {
        let n = 48000 * 6;
        let data: Vec<u8> = (0..n).flat_map(|i| (((std::f64::consts::TAU * 440.0 * i as f64 / 48000.0).sin() * amp * 32767.0) as i16).to_le_bytes()).collect();
        let mut f = vec![];
        f.extend(b"RIFF");
        f.extend((36 + data.len() as u32).to_le_bytes());
        f.extend(b"WAVEfmt ");
        f.extend(16u32.to_le_bytes());
        for v in [1u16, 1] {
            f.extend(v.to_le_bytes());
        }
        f.extend(48000u32.to_le_bytes());
        f.extend(96000u32.to_le_bytes());
        for v in [2u16, 16] {
            f.extend(v.to_le_bytes());
        }
        f.extend(b"data");
        f.extend((data.len() as u32).to_le_bytes());
        f.extend(data);
        let path = dir.join(format!("{name}.wav"));
        std::fs::write(&path, f).unwrap();
        path.to_string_lossy().into_owned()
    };
    let files = [wav("loud", 0.5), wav("low", 0.01), wav("none", 0.0), wav("middle", 0.1)];
    let app = App::new(Engine::new());
    let call = |t: &str, a: serde_json::Value| app.call(&pn_commands::Ctx::none(), t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}")).json;
    let ids: Vec<serde_json::Value> = files.iter().map(|f| call("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone()).collect();
    call("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [1280, 720]}));
    let angles: Vec<serde_json::Value> = ids.iter().zip(["Loud", "Low", "None", "Middle"]).map(|(m, n)| json!({"name": n, "media": [m]})).collect();
    let o = call("multicam", json!({"op": "create", "angles": angles, "method": "start", "name": "bars", "place": true}));
    let clip = o["placed"]["audio"][0].as_str().or(o["placed"]["video"][0].as_str()).unwrap().to_string();
    // a picture of it, so that the viewer has it as its target
    let mut p = (*app.engine.doc.snapshot()).clone();
    let (seq, mc) = (p.active_sequence, o["timeline"].as_str().unwrap()[9..].parse::<Id>().unwrap());
    let id = p.new_id();
    let _ = clip;
    let q = p.seq_mut(seq).unwrap();
    let c = Clip { id, kind: ClipKind::Multicam, sequence: mc, name: "Talk".into(), dur: R.from_frame(140), ..Default::default() };
    Arc::make_mut(&mut q.video[0]).clips = vec![Arc::new(c)];
    app.engine.doc.reset(p);
    let mut s = Session::new(app);
    s.page = Page::Edit;
    s.toggles.beside = true;
    s.sel.replace(Obj::Clip(id));
    s.held = true;
    let mut r = Rig { s, v: Viewer::default(), i: Inspector::default(), h: Headless::new(1500.0, 700.0, 1.0) };
    r.watch(0.4);
    r.s.app.engine.playback.play(1.0);
    let t0 = Instant::now();
    let mut seen = [0.0f32; 3];
    while t0.elapsed() < Duration::from_secs(15) {
        r.watch(0.15);
        let px = r.h.pixels().unwrap();
        let w = r.h.pixel_size().0;
        for (i, seen) in seen.iter_mut().enumerate() {
            let Some(b) = cell(&r, i) else { continue };
            let x = (b.r() - 4.0) as u32;
            let (top, all) = ((b.y + 3.0) as u32, (b.h - 6.0) as u32);
            let lit = (top..top + all).filter(|y| {
                let k = ((y * w + x) * 4) as usize;
                px[k + 1] as i32 > px[k + 2] as i32 + 40 || px[k] as i32 > px[k + 2] as i32 + 60
            });
            *seen = lit.count() as f32 / all as f32;
        }
        if (seen[0] - 0.9).abs() < 0.05 && (seen[1] - 0.33).abs() < 0.05 && seen[2] == 0.0 {
            break;
        }
        if R.to_frame(r.s.app.engine.playback.position()) > 110 {
            r.s.app.engine.playback.seek(Time::ZERO, false);
        }
    }
    // the second page of two at a time: what its own angles hear
    r.run("command multicam.grid2");
    r.run("command multicam.nextPage");
    let t0 = Instant::now();
    let mut later = [0.0f32; 2];
    while t0.elapsed() < Duration::from_secs(15) {
        r.watch(0.15);
        let px = r.h.pixels().unwrap();
        let w = r.h.pixel_size().0;
        for (i, later) in later.iter_mut().enumerate() {
            let Some(b) = cell(&r, i + 2) else { continue };
            let x = (b.r() - 4.0) as u32;
            let (top, all) = ((b.y + 3.0) as u32, (b.h - 6.0) as u32);
            let lit = (top..top + all).filter(|y| {
                let k = ((y * w + x) * 4) as usize;
                px[k + 1] as i32 > px[k + 2] as i32 + 40 || px[k] as i32 > px[k + 2] as i32 + 60
            });
            *later = lit.count() as f32 / all as f32;
        }
        if later[0] == 0.0 && (later[1] - 0.667).abs() < 0.05 {
            break;
        }
        if R.to_frame(r.s.app.engine.playback.position()) > 110 {
            r.s.app.engine.playback.seek(Time::ZERO, false);
        }
    }
    r.s.app.engine.playback.pause();
    assert!(later[0] == 0.0 && (later[1] - 0.667).abs() < 0.05, "the second page: {later:?}");
    let _ = std::fs::remove_dir_all(&dir);
    assert!((seen[0] - 0.9).abs() < 0.05 && (seen[1] - 0.33).abs() < 0.05 && seen[2] == 0.0, "{seen:?}");
}
/// To be measured in the lead's window (a Mac with nothing else to do): nine angles of 1080p at 60 fps, every picture of every angle, none of the programme
/// dropped. `cargo test --release -p pn-views --test multicam -- --ignored nine_angles`, POUNCE_CLIP = a 1080p 60 fps recording of 12 s or more.
#[test]
#[ignore]
fn nine_angles_of_1080p60() {
    let Ok(file) = std::env::var("POUNCE_CLIP") else { panic!("POUNCE_CLIP = a 1080p 60 fps file") };
    let app = App::new(Engine::new());
    let call = |t: &str, a: serde_json::Value| app.call(&pn_commands::Ctx::none(), t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}")).json;
    // a file of its own for every angle: one that was brought in is not brought in again
    let dir = std::env::temp_dir().join(format!("pn-nine-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let copy = |k: i32| {
        let to = dir.join(format!("cam{}.mp4", k + 1));
        std::fs::copy(&file, &to).unwrap();
        to.to_string_lossy().into_owned()
    };
    let ids: Vec<serde_json::Value> = (0..9).map(|k| call("media_import", json!({"paths": [copy(k)]}))["imported"][0]["id"].clone()).collect();
    assert!(ids.iter().all(|m| !m.is_null()), "{ids:?}");
    let angles: Vec<serde_json::Value> = ids.iter().enumerate().map(|(i, m)| json!({"name": format!("Cam {}", i + 1), "media": [m]})).collect();
    call("timeline", json!({"op": "create", "name": "T", "rate": "60", "size": [1920, 1080]}));
    call("multicam", json!({"op": "create", "angles": angles, "method": "start", "name": "nine", "place": true}));
    let p = app.engine.doc.snapshot();
    let mut s = Session::new(app);
    s.page = Page::Edit;
    s.toggles.beside = true;
    s.viewer.grid = 9;
    let id = p.active().unwrap().video[0].clips[0].id;
    s.sel.replace(Obj::Clip(id));
    s.held = true;
    let mut r = Rig { s, v: Viewer::default(), i: Inspector::default(), h: Headless::new(1728.0, 1000.0, 2.0) };
    r.watch(1.0);
    let pb = r.s.app.engine.playback.clone();
    pb.play(1.0);
    r.watch(2.0);
    pb.reset_stats();
    r.watch(8.0);
    let (a, b) = (pb.stats(), r.v.angles.stats().expect("the grid plays"));
    pb.pause();
    let _ = std::fs::remove_dir_all(&dir);
    println!("programme: {} dropped; grid: {} angles, {:.1} of {:.0} fps, every {}. frame, {} shown, {} late", a.dropped, b.angles, b.fps, b.rate, b.step, b.shown, b.late);
    assert_eq!((a.dropped, b.angles, b.step), (0, 9, 1));
    assert!(b.fps >= 59.0, "{b:?}");
}
/// The same of synced angles (fast-synced-angles): nine recordings with one timecode beside each other are not slower than nine angles.
/// POUNCE_CLIP = the same file, with a timecode.
#[test]
#[ignore]
fn nine_synced_angles_of_1080p60() {
    let Ok(file) = std::env::var("POUNCE_CLIP") else { panic!("POUNCE_CLIP = a 1080p 60 fps file with a timecode") };
    let app = App::new(Engine::new());
    let call = |t: &str, a: serde_json::Value| app.call(&pn_commands::Ctx::none(), t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}")).json;
    let dir = std::env::temp_dir().join(format!("pn-nine-synced-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let copy = |k: i32| {
        let to = dir.join(format!("cam{}.mov", k + 1));
        std::fs::copy(&file, &to).unwrap();
        to.to_string_lossy().into_owned()
    };
    let ids: Vec<serde_json::Value> = (0..9).map(|k| call("media_import", json!({"paths": [copy(k)]}))["imported"][0]["id"].clone()).collect();
    call("timeline", json!({"op": "create", "name": "T", "rate": "60", "size": [1920, 1080]}));
    call("place", json!({"source": {"media": ids[0]}}));
    let mut s = Session::new(app);
    s.page = Page::Edit;
    s.viewer.synced = true;
    let mut r = Rig { s, v: Viewer::default(), i: Inspector::default(), h: Headless::new(1728.0, 1000.0, 2.0) };
    r.watch(1.0);
    let pb = r.s.app.engine.playback.clone();
    pb.play(1.0);
    r.watch(2.0);
    pb.reset_stats();
    r.watch(8.0);
    let (a, b) = (pb.stats(), r.v.synced.stats().expect("the grid plays"));
    pb.pause();
    let _ = std::fs::remove_dir_all(&dir);
    println!("programme: {} dropped; grid: {} angles, {:.1} of {:.0} fps, every {}. frame, {} shown, {} late", a.dropped, b.angles, b.fps, b.rate, b.step, b.shown, b.late);
    assert_eq!((a.dropped, b.angles, b.step), (0, 9, 1));
    assert!(b.fps >= 59.0, "{b:?}");
}
