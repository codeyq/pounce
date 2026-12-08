//! A recording whose input colour space is a guess: the spaces that its camera may have recorded in stand where that is said (Inspector, pipeline, colour of the pool), the one
//! under the pointer is seen, one press sets it, and the recordings in the same doubt follow in the same step.
use pn_base::{FrameRate, Id, Time, rect};
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Flags, Headless, Ui};
use pn_views::browser::colour;
use pn_views::inspector::{self, Inspector, Width};
use pn_views::{Obj, Session};
use std::sync::Arc;

fn project() -> Project {
    let mut p = Project { next_id: 5000, ..Default::default() };
    for (id, model, space, sure) in [(7, "OsmoPocket4", "dlog-dgamut", 0.5), (8, "OsmoPocket4", "dlog-dgamut", 0.5), (9, "OsmoPocket4", "dlog-dgamut", 0.9), (10, "ILCE-7RM5", "slog3-sgamut3cine", 0.6)] {
        let mut m = MediaItem { id, name: format!("R{id}"), path: format!("/no/R{id}.mp4"), offline: true, ..Default::default() };
        m.info.video.push(VideoStream { codec: "hevc".into(), width: 3840, height: 2160, bit_depth: 10, chroma: 420, rate: FrameRate::new(25, 1), frames: 1000, duration: Time::SECOND * 40, ..Default::default() });
        (m.info.duration, m.info.color_space, m.info.color_confidence) = (Time::SECOND * 40, space.into(), sure);
        m.info.color_reason = "DJI dbcm=2 (D-Log)".into();
        m.info.meta.insert("camera.make".into(), if id == 10 { "SONY" } else { "DJI" }.into());
        m.info.meta.insert("camera.model".into(), model.into());
        p.media.insert(id, Arc::new(m));
    }
    let clip = |id: Id, media: Id, at: i64| Arc::new(Clip { id, media, name: format!("C{id}"), start: Time::SECOND * at, dur: Time::SECOND * 4, ..Default::default() });
    let t = Track { id: 1, kind: TrackKind::Video, clips: vec![clip(11, 7, 0), clip(12, 8, 4), clip(13, 9, 8)], ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { id: 900, width: 1920, height: 1080, rate: FrameRate::new(25, 1), video: vec![Arc::new(t)], ..Default::default() });
    p
}
#[derive(Copy, Clone, PartialEq, Debug)]
enum Place {
    Inspector,
    Pipeline,
    Pool,
}
struct Rig {
    s: Session,
    h: Headless,
    panel: Inspector,
    place: Place,
    _home: pn_base::Home,
}
fn frame(s: &mut Session, ui: &mut Ui, panel: &mut Inspector, place: Place) {
    if ui.cmds.get("clip.stabilize").is_none() {
        ui.cmds.register(pn_views::registry::CMDS);
    }
    s.begin_frame();
    s.sync_subject(ui);
    pn_views::verbs::update(s, ui);
    let r = ui.screen();
    match place {
        Place::Inspector => panel.ui(ui, s, r, Width::Narrow),
        Place::Pipeline => pn_views::pipeline::popover(s, ui),
        Place::Pool => colour::panel(ui, s, rect(0.0, 0.0, 340.0, 400.0), &colour::Subject::Items(vec![7])),
    }
    inspector::requests(ui, s);
    pn_views::verbs::dispatch(s, ui);
    s.end_frame();
}
impl Rig {
    fn new(place: Place, w: f32) -> Rig {
        pn_views::strings::register();
        set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let s = Session::new(App::new(Engine::with(Document::new(project()))));
        s.app.engine.looks.library_now(&s.app.engine.doc.snapshot());
        let mut r = Rig { s, h: Headless::new(w, 4000.0, 1.0), panel: Inspector::default(), place, _home };
        r.s.begin_frame();
        r.s.place_playhead(Time::SECOND, false);
        r.select(match place {
            Place::Inspector => Obj::Media(7),
            _ => Obj::Clip(11),
        });
        r
    }
    fn step(&mut self) {
        let Rig { s, h, panel, place, .. } = self;
        h.step(1.0 / 60.0, &mut |ui| frame(s, ui, panel, *place));
    }
    fn run(&mut self, script: &str) {
        let Rig { s, h, panel, place, .. } = self;
        if let Err(e) = h.run(script, &mut |ui| frame(s, ui, panel, *place)) {
            panic!("{script}: {e:#}\n{}", h.dump().lines().take(80).collect::<Vec<_>>().join("\n"));
        }
        self.step();
    }
    fn select(&mut self, o: Obj) {
        self.s.sel.set([o.clone()]);
        self.s.sel.lead = Some(o);
        self.s.sub.clear();
        self.s.hold();
        for _ in 0..4 {
            self.step();
            for k in inspector::grid::known(&mut self.h.ui) {
                self.h.ui.persist.set_bool(&format!("section/{k}"), true);
            }
        }
    }
    /// What is offered: key and name.
    fn offered(&self) -> Vec<(String, String)> {
        self.h.tree().nodes.iter().filter_map(|n| Some((n.path.split_once("doubt/")?.1.to_string(), n.label.clone()))).collect()
    }
    fn at(&self, key: &str) -> pn_base::Rect {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with(&format!("doubt/{key}"))).unwrap_or_else(|| panic!("no {key}: {:?}", self.offered())).rect
    }
    fn over(&mut self, key: &str) {
        let r = self.at(key);
        self.run(&format!("mouse {} {}", r.cx(), r.cy()));
        self.step();
    }
    fn press(&mut self, key: &str) {
        let r = self.at(key);
        let (x, y) = (r.cx(), r.cy());
        self.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}"));
        self.run("mouse 1 3990");
    }
    fn set(&self, id: Id) -> String {
        self.s.app.engine.doc.snapshot().media[&id].color_space_override.clone()
    }
    fn engaged(&self) -> Vec<String> {
        self.h.tree().nodes.iter().filter(|n| n.path.contains("doubt/") && (n.flags.has(Flags::SELECTED) || n.flags.has(Flags::CHECKED))).map(|n| n.path.split_once("doubt/").unwrap().1.to_string()).collect()
    }
}
const PLACES: [(Place, f32); 4] = [(Place::Inspector, 360.0), (Place::Inspector, 280.0), (Place::Pipeline, 360.0), (Place::Pool, 360.0)];
fn named(v: &[(&str, &str)]) -> Vec<(String, String)> {
    v.iter().map(|x| (x.0.into(), x.1.into())).collect()
}
#[test]
fn one_press_puts_an_input_right() {
    for (place, w) in PLACES {
        let mut r = Rig::new(place, w);
        let want = [("dlog-dgamut", "D-Log"), ("dlog2", "D-Log2"), ("dlogm", "D-Log M"), ("rec709", "Rec.709"), ("alike", "D-Log for 1 more from this camera")];
        assert_eq!(r.offered(), named(&want), "{place:?} {w}");
        let room = r.h.ui.screen();
        for (k, _) in want {
            let b = r.at(k);
            assert!(b.x >= 0.0 && b.r() <= room.r().min(if place == Place::Pool { 340.0 } else { room.r() }) && b.w >= 40.0, "{place:?} {w}: {k} {b:?}");
        }
        assert!(r.engaged().is_empty(), "{place:?}: nobody has chosen: {:?}", r.engaged());
        if let Some(d) = std::env::var_os("POUNCE_SHOTS") {
            r.h.save_png(std::path::PathBuf::from(d).join(format!("doubt-{place:?}-{w}.png"))).unwrap();
        }
        // looked at: the viewer has it, the project does not
        let before = r.s.app.engine.doc.position();
        r.over("dlog2");
        let p = r.s.app.engine.playback.program().unwrap_or_else(|| panic!("{place:?}: nothing is seen"));
        assert_eq!((r.s.preview.as_deref(), p.project.media[&7].color_space_override.as_str(), p.project.media[&8].color_space_override.as_str()), (Some("D-Log2"), "dlog2", ""), "{place:?}");
        assert_eq!((r.set(7), r.s.app.engine.doc.position()), (String::new(), before), "{place:?}");
        r.run("mouse 1 3990");
        r.step();
        assert!(r.s.preview.is_none() && r.s.app.engine.playback.program().is_none(), "{place:?}: it is over when the pointer leaves");
        // chosen: one recording, and nothing moves
        let places: Vec<_> = want[..4].iter().map(|k| r.at(k.0)).collect();
        r.press("dlog2");
        assert_eq!((r.set(7), r.set(8), r.set(9)), ("dlog2".into(), String::new(), String::new()), "{place:?}");
        assert_eq!(want[..4].iter().map(|k| r.at(k.0)).collect::<Vec<_>>(), places, "{place:?}");
        assert_eq!(r.engaged(), ["dlog2"], "{place:?}");
        assert_eq!(r.offered().last(), named(&[("alike", "D-Log2 for 1 more from this camera")]).last(), "{place:?}");
        // and the other one: the same step
        r.press("alike");
        assert_eq!((r.set(7), r.set(8), r.set(9)), ("dlog2".into(), "dlog2".into(), String::new()), "{place:?}");
        assert!(!r.offered().iter().any(|k| k.0 == "alike"), "{place:?}: there is none left");
        assert_eq!(r.s.app.engine.doc.position().0, before.0 + 1, "{place:?}");
        r.s.app.engine.doc.undo();
        r.step();
        assert_eq!((r.set(7), r.set(8)), (String::new(), String::new()), "{place:?}: one undo");
        assert_eq!(r.offered(), named(&want), "{place:?}");
        // what was recognised is confirmed the same way
        r.press("dlog-dgamut");
        assert_eq!((r.set(7), r.engaged()), ("dlog-dgamut".into(), vec!["dlog-dgamut".to_string()]), "{place:?}");
    }
}
/// What was recognised for sure has nothing of it; two spaces of a name are told apart; the words are those of the language.
#[test]
fn only_where_there_is_doubt() {
    let mut r = Rig::new(Place::Inspector, 360.0);
    r.select(Obj::Media(9));
    assert!(r.offered().is_empty(), "{:?}", r.offered());
    r.select(Obj::Media(10));
    let v = r.offered();
    assert_eq!(v.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["slog3-sgamut3cine", "slog3-sgamut3", "slog2-sgamut", "hlg", "rec709"], "{v:?}");
    assert!((0..v.len()).all(|i| (0..i).all(|k| v[i].1 != v[k].1)), "{v:?}");
    r.select(Obj::Media(7));
    set_thread_lang(Some(Lang::Zh));
    r.step();
    assert_eq!(r.offered().last().unwrap().1, "此摄影机的另外 1 条素材也用 D-Log");
    set_thread_lang(Some(Lang::En));
    // a clip that is read in a way of its own is in no doubt
    let mut r = Rig::new(Place::Pipeline, 360.0);
    r.s.app.engine.doc.edit("x", "", |p| { p.clip_mut(900, 11)?.input.space = "dlogm".into(); Ok(()) }).unwrap();
    r.step();
    r.step();
    assert!(r.offered().is_empty(), "{:?}", r.offered());
}
