//! A panic of the renderer in what the viewer draws itself (E-10): the application goes on, the next frame is right again.
use parking_lot::Mutex;
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::session::Page;
use pn_views::viewer::{Reference, Viewer};
use pn_views::{Obj, Session};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Faults are armed for the whole process.
static TURN: Mutex<()> = Mutex::new(());
const R: FrameRate = FrameRate::new(25, 1);
struct Rig {
    s: Session,
    v: Viewer,
    h: Headless,
    title: Id,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
fn frame(s: &mut Session, v: &mut Viewer, ui: &mut Ui) {
    if ui.cmds.get("play.toggle").is_none() {
        ui.cmds.register(pn_views::registry::CMDS);
    }
    s.begin_frame();
    pn_views::verbs::update(s, ui);
    let r = ui.screen();
    v.ui(ui, s, r);
    pn_views::verbs::dispatch(s, ui);
    s.end_frame();
}
impl Rig {
    fn new() -> Rig {
        pn_views::strings::register();
        pn_ui::i18n::set_thread_lang(Some(pn_ui::i18n::Lang::En));
        let _home = pn_base::Home::new();
        let mut p = Project::default();
        let mut c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), dur: R.from_frame(100), ..Default::default() };
        c.gen_params.set(schemas::generator("solid").unwrap(), "color", [0.5, 0.5, 0.5, 1.0], None).unwrap();
        let mut t = Clip { id: p.new_id(), kind: ClipKind::Title, start: Time::ZERO, dur: R.from_frame(100), ..Default::default() };
        t.gen_params.set_text("text", "Night");
        let title = t.id;
        let video = [c, t].map(|c| Arc::new(Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() })).to_vec();
        p.add_sequence(Sequence { name: "EP01".into(), rate: R, width: 1920, height: 1080, video, ..Default::default() });
        let mut s = Session::new(App::new(Engine::with(Document::new(p))));
        s.page = Page::Edit;
        let mut r = Rig { s, v: Viewer::default(), h: Headless::new(900.0, 600.0, 1.0), title, _home };
        r.until("the picture", |r| r.grey());
        r
    }
    fn step(&mut self) {
        let Rig { s, v, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui| frame(s, v, ui));
    }
    #[track_caller]
    fn until(&mut self, what: &str, mut f: impl FnMut(&mut Rig) -> bool) {
        let t = Instant::now();
        loop {
            self.step();
            if f(self) {
                return;
            }
            assert!(t.elapsed() < Duration::from_secs(60), "never happened: {what}");
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    /// The grey plane is on the screen.
    fn grey(&mut self) -> bool {
        let Some(n) = self.h.tree().find("viewer/program").map(|n| n.rect) else { return false };
        let px = self.h.pixels().unwrap();
        let i = (((n.y + 30.0) as u32 * self.h.pixel_size().0 + (n.x + 30.0) as u32) * 4) as usize;
        px[i] > 90 && px[i] == px[i + 2]
    }
}
#[test]
fn the_picture_on_the_screen() {
    let _turn = TURN.lock();
    let mut r = Rig::new();
    for place in ["viewer.display", "viewer.encode"] {
        for _ in 0..3 {
            fault::arm(place, 1);
            r.step();
            assert!(!r.grey(), "{place}: nothing is drawn");
            assert_eq!(fault::left(place), 0, "{place} was reached");
            r.step();
            assert!(r.grey(), "{place}: the next frame is right");
        }
    }
}
#[test]
fn the_readout_under_the_pointer() {
    let _turn = TURN.lock();
    let mut r = Rig::new();
    r.s.viewer.probe = true;
    fault::arm("viewer.probe", 1);
    r.h.mouse_move(300.0, 300.0);
    r.until("the probe", |r| {
        r.grey();
        fault::left("viewer.probe") == 0
    });
    assert!(r.grey());
    r.h.mouse_move(310.0, 305.0);
    r.until("values", |r| {
        r.grey();
        r.h.dump().contains("readout")
    });
}
#[test]
fn the_handles_of_a_title() {
    let _turn = TURN.lock();
    let mut r = Rig::new();
    r.s.click(Obj::Clip(r.title), None);
    r.until("handles", |r| r.h.tree().find("viewer/title/topLeft").is_some());
    fault::arm("viewer.title", 100);
    r.step();
    r.step();
    fault::arm("viewer.title", 0);
    assert!(r.grey());
    r.until("handles again", |r| r.h.tree().find("viewer/title/topLeft").is_some());
}
#[test]
fn the_other_side_of_a_comparison() {
    let _turn = TURN.lock();
    let mut r = Rig::new();
    fault::arm("viewer.render", 1);
    r.s.viewer.reference = Reference::Ungraded;
    r.s.toggles.compare = true;
    r.until("the render", |_| fault::left("viewer.render") == 0);
    assert!(r.grey());
    assert!(r.h.tree().find("viewer/sides").is_none_or(|n| !n.label.contains("Ungraded")), "nothing to compare with yet");
    // the next frame has its other side
    let pb = r.s.app.engine.playback.clone();
    pb.seek(R.from_frame(20), false);
    r.until("the frame", |r| pb.current().is_some_and(|c| c.frame == 20) && r.grey());
    r.until("both sides", |r| r.grey() && r.h.tree().find("viewer/sides").is_some_and(|n| n.label.contains("Ungraded")));
    r.s.toggles.compare = false;
    r.step();
    assert!(r.grey());
}
