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
    let follow = r.node("mc.sound/follow");
    r.run(&format!("click {follow}"));
    assert_eq!(p(&r).seq(mc).unwrap().angle_sound, AngleSound::Follow);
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
