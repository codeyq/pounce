//! The overlay of an OpenFX plug-in in the viewer (fx-openfx): what it draws lies on the picture where the plug-in put it, the pen moves its
//! cross by what the hand does, in one step of undo. The plug-ins are those of crates/media/tests/ofx/plugins.m; the helper is this program.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::session::Page;
use pn_views::viewer::Viewer;
use pn_views::{Obj, Session};
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[path = "../../media/tests/ofx/bundle.rs"]
mod built;

/// Hosts the plug-ins when this program is started as the helper.
#[test]
fn helper() {
    if std::env::var_os("POUNCE_OFX_BE_HELPER").is_some() {
        let _ = pn_media::ofx::host::run();
        std::process::exit(0)
    }
}
const R: FrameRate = FrameRate::new(25, 1);
struct Rig {
    s: Session,
    v: Viewer,
    h: Headless,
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
    fn step(&mut self) {
        let Rig { s, v, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui| frame(s, v, ui));
    }
    fn ready(&mut self) {
        let t0 = Instant::now();
        loop {
            self.step();
            std::thread::sleep(Duration::from_millis(3));
            let pb = self.s.app.engine.playback.clone();
            let at = pb.sequence().map(|q| q.rate.to_frame(pb.position()));
            let v = pb.view();
            if self.h.ui.frame_no() > 12 && pb.current().is_some_and(|c| Some(c.frame) == at && (c.tex.width(), c.tex.height()) == (v.w, v.h) && c.rev == self.s.f.rev) {
                break;
            }
            assert!(t0.elapsed() < Duration::from_secs(60), "the picture never came");
        }
        for _ in 0..3 {
            self.step();
        }
    }
    /// The window goes on until something is so: the plug-in answers in its own time.
    #[track_caller]
    fn until(&mut self, what: &str, is: impl Fn(&Rig) -> bool) {
        let t = Instant::now();
        while !is(self) {
            assert!(t.elapsed() < Duration::from_secs(60), "never: {what}\n{}", self.h.dump());
            self.step();
            std::thread::sleep(Duration::from_millis(5))
        }
    }
    fn run(&mut self, script: &str) {
        let Rig { s, v, h, .. } = self;
        h.run(script, &mut |ui| frame(s, v, ui)).unwrap();
        self.step();
    }
}
#[test]
fn the_overlay_lies_on_the_picture_and_the_pen_moves_it() {
    pn_media::ofx::set_helper(std::env::current_exe().unwrap(), &["--exact", "helper", "--test-threads=1", "-q"], &[("POUNCE_OFX_BE_HELPER", "1")]);
    pn_views::strings::register();
    pn_ui::i18n::set_thread_lang(Some(pn_ui::i18n::Lang::En));
    let _home = pn_base::Home::new();
    let mut p = Project::default();
    let mut c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), name: "grey".into(), start: Time::ZERO, dur: R.from_frame(50), ..Default::default() };
    c.gen_params.set(schemas::generator("solid").unwrap(), "color", [0.5, 0.5, 0.5, 1.0], None).unwrap();
    let id = c.id;
    let t = Track { id: p.new_id(), target: true, clips: vec![Arc::new(c)], ..Default::default() };
    p.add_sequence(Sequence { name: "T".into(), rate: R, width: 1920, height: 1080, video: vec![Arc::new(t)], ..Default::default() });
    let s = Session::new(App::new(Engine::with(Document::new(p))));
    let mut r = Rig { s, v: Viewer::default(), h: Headless::new(1000.0, 660.0, 1.0), _home };
    r.s.page = Page::Edit;
    let call = |r: &Rig, t: &str, a: serde_json::Value| r.s.app.call(&Ctx::none(), t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}")).json;
    r.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, "openfx", json!({"op": "folders", "folders": [built::bundle().parent().unwrap()]})).unwrap();
    let o = call(&r, "fx", json!({"op": "add", "target": format!("clip:{id}"), "type": "ofx:app.pounce.test.overlay", "values": {"size": 40}}));
    let fx: Id = o["fx"][0].as_str().unwrap()[3..].parse().unwrap();
    r.ready();
    r.s.click(Obj::Clip(id), None);
    r.s.set_sub(Obj::Fx(id, fx));
    r.ready();
    r.until("the overlay", |r| r.h.tree().nodes.iter().any(|n| n.path.contains("ofx.")));
    let pic = r.h.tree().find("viewer/program").unwrap().rect;
    // OpenFX counts from the bottom of the picture
    let at = |x: f32, y: f32| pn_ui::prelude::vec2(pic.x + x / 1920.0 * pic.w, pic.y + (1080.0 - y) / 1080.0 * pic.h);
    let nodes: Vec<(String, Rect)> = r.h.tree().nodes.iter().filter(|n| n.path.contains("ofx.")).map(|n| (n.label.clone(), n.rect)).collect();
    // the cross: 40 to each side of (16, 16); the dashed box: 80; the word above
    let cross = nodes.iter().find(|n| n.0 == "lines").unwrap_or_else(|| panic!("{nodes:?}\n{}", r.h.dump())).1;
    let (lo, hi) = (at(-24.0, 56.0), at(56.0, -24.0));
    assert!((cross.x - lo.x).abs() < 1.0 && (cross.y - lo.y).abs() < 1.0 && (cross.x + cross.w - hi.x).abs() < 1.0 && (cross.y + cross.h - hi.y).abs() < 1.0, "{cross:?} {lo:?} {hi:?}");
    assert!(nodes.iter().any(|n| n.0 == "rectangle") && nodes.iter().any(|n| n.0 == "centre"), "{nodes:?}");
    // the pen pulls the cross: one step, by what the hand did
    let doc = r.s.app.engine.doc.clone();
    let steps = doc.position().0;
    let (a, d) = (at(20.0, 20.0), pn_ui::prelude::vec2(30.0, -20.0));
    r.run(&format!("mouse {0} {1}\ndown {0} {1}", a.x, a.y));
    for i in 1..=6 {
        let p = a + d * (i as f32 / 6.0);
        r.run(&format!("mouse {} {}", p.x, p.y));
    }
    r.run(&format!("up {} {}\nmouse 4 4", a.x + d.x, a.y + d.y));
    let want = (20.0 + 30.0 * 1920.0 / pic.w, 20.0 + 20.0 * 1080.0 / pic.h);
    r.until("the cross goes where the pen was let go", |r| {
        let e = r.s.app.engine.doc.snapshot().active().unwrap().clip(id).unwrap().fx[0].clone();
        let s = schemas::video_fx(&e.kind).unwrap();
        let v = e.params.get(s, s.find("centre").unwrap(), Time::ZERO);
        (v[0] - want.0).abs() < 2.0 && (v[1] - want.1).abs() < 2.0
    });
    assert_eq!(doc.position().0, steps + 1);
    // a press that the plug-in does not want is one in the picture: it finds the clip that is there
    let away = at(900.0, 700.0);
    r.run(&format!("mouse {0} {1}\ndown {0} {1}\nup {0} {1}", away.x, away.y));
    r.until("the press finds the clip", |r| r.s.pressed_in_picture(id));
    assert_eq!(doc.position().0, steps + 1);
}

/// The parameters of a plug-in are rows of the Inspector as any other's, and an effect that is not drawn says why there, in both languages.
#[test]
fn the_inspector_has_its_parameters_and_says_why_it_is_not_drawn() {
    use pn_ui::i18n::{Lang, set_thread_lang};
    use pn_views::inspector::{self, Inspector};
    pn_media::ofx::set_helper(std::env::current_exe().unwrap(), &["--exact", "helper", "--test-threads=1", "-q"], &[("POUNCE_OFX_BE_HELPER", "1")]);
    pn_views::strings::register();
    set_thread_lang(Some(Lang::En));
    let _home = pn_base::Home::new();
    let mut p = Project::default();
    let c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), name: "grey".into(), dur: R.from_frame(50), ..Default::default() };
    let id = c.id;
    let t = Track { id: p.new_id(), target: true, clips: vec![Arc::new(c)], ..Default::default() };
    p.add_sequence(Sequence { name: "T".into(), rate: R, width: 1920, height: 1080, video: vec![Arc::new(t)], ..Default::default() });
    let mut s = Session::new(App::new(Engine::with(Document::new(p))));
    s.page = Page::Edit;
    let call = |s: &Session, t: &str, a: serde_json::Value| s.app.call(&Ctx::none(), t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}")).json;
    s.app.call(&Ctx { actor: "person", ..Ctx::none() }, "openfx", json!({"op": "folders", "folders": [built::bundle().parent().unwrap()]})).unwrap();
    call(&s, "fx", json!({"op": "add", "target": format!("clip:{id}"), "type": "ofx:app.pounce.test.copy"}));
    call(&s, "fx", json!({"op": "add", "target": format!("clip:{id}"), "type": "ofx:app.pounce.test.invert"}));
    s.sel.set(vec![Obj::Clip(id)]);
    s.sel.lead = Some(Obj::Clip(id));
    let (mut h, mut panel) = (Headless::new(420.0, 2400.0, 1.0), Inspector::default());
    let mut look = |s: &mut Session| -> Vec<(String, String)> {
        for _ in 0..8 {
            h.step(1.0 / 60.0, &mut |ui| {
                if ui.cmds.get("clip.stabilize").is_none() {
                    ui.cmds.register(pn_views::registry::CMDS);
                }
                s.begin_frame();
                s.sync_subject(ui);
                pn_views::verbs::update(s, ui);
                let r = ui.screen();
                panel.ui(ui, s, r, inspector::Width::Narrow);
                inspector::requests(ui, s);
                pn_views::verbs::dispatch(s, ui);
                s.end_frame();
            });
            for k in inspector::grid::known(&mut h.ui) {
                h.ui.persist.set_bool(&format!("section/{k}"), true);
            }
        }
        h.tree().nodes.iter().map(|n| (n.path.clone(), n.label.clone())).collect()
    };
    let rows = look(&mut s);
    assert!(rows.iter().any(|r| r.1.contains("Amount")), "{rows:#?}");
    assert!(!rows.iter().any(|r| r.0.contains("undrawn")), "{rows:#?}");
    pn_media::ofx::block("app.pounce.test.invert", "the plug-in crashed (signal 11: a fault of memory (SIGSEGV))");
    for (lang, says) in [(Lang::En, "Blocked, not drawn: The plug-in crashed"), (Lang::Zh, "已阻止，未绘制：插件崩溃了")] {
        set_thread_lang(Some(lang));
        let why: Vec<String> = look(&mut s).into_iter().filter(|r| r.0.contains("undrawn")).map(|r| r.1).collect();
        assert_eq!(why, [says]);
    }
    set_thread_lang(None);
    assert!(pn_media::ofx::allow("app.pounce.test.invert"));
}

/// The buttons of a plug-in stand under its parameters: pressed, it sets what it sets on every clip that is chosen, in one step. What a person drags there the
/// plug-in hears of, and its answer is in the step of the drag. A second picture is chosen from the pool.
#[test]
fn its_buttons_are_in_the_inspector_and_it_hears_what_is_dragged_there() {
    use pn_ui::i18n::{Lang, set_thread_lang};
    use pn_views::inspector::{self, Inspector};
    pn_media::ofx::set_helper(std::env::current_exe().unwrap(), &["--exact", "helper", "--test-threads=1", "-q"], &[("POUNCE_OFX_BE_HELPER", "1")]);
    pn_views::strings::register();
    set_thread_lang(Some(Lang::En));
    let _home = pn_base::Home::new();
    let mut p = Project::default();
    let clips: Vec<_> = (0..2).map(|i| Arc::new(Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), name: format!("grey {i}"), start: R.from_frame(50 * i), dur: R.from_frame(50), ..Default::default() })).collect();
    let ids: Vec<Id> = clips.iter().map(|c| c.id).collect();
    let t = Track { id: p.new_id(), target: true, clips, ..Default::default() };
    p.add_sequence(Sequence { name: "T".into(), rate: R, width: 1920, height: 1080, video: vec![Arc::new(t)], ..Default::default() });
    let mut s = Session::new(App::new(Engine::with(Document::new(p))));
    s.page = Page::Edit;
    let call = |s: &Session, t: &str, a: serde_json::Value| s.app.call(&Ctx::none(), t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}")).json;
    s.app.call(&Ctx { actor: "person", ..Ctx::none() }, "openfx", json!({"op": "folders", "folders": [built::bundle().parent().unwrap()]})).unwrap();
    for id in &ids {
        call(&s, "fx", json!({"op": "add", "target": format!("clip:{id}"), "type": "ofx:app.pounce.test.hears", "values": {"a": 3, "b": 1}}));
    }
    s.sel.set(ids.iter().map(|i| Obj::Clip(*i)).collect::<Vec<_>>());
    s.sel.lead = Some(Obj::Clip(ids[0]));
    let (mut h, mut panel) = (Headless::new(420.0, 2400.0, 1.0), Inspector::default());
    fn one(ui: &mut Ui, s: &mut Session, panel: &mut pn_views::inspector::Inspector) {
        if ui.cmds.get("clip.stabilize").is_none() {
            ui.cmds.register(pn_views::registry::CMDS);
        }
        s.begin_frame();
        s.sync_subject(ui);
        pn_views::verbs::update(s, ui);
        let r = ui.screen();
        panel.ui(ui, s, r, inspector::Width::Narrow);
        inspector::requests(ui, s);
        pn_views::verbs::dispatch(s, ui);
        s.end_frame();
    }
    for _ in 0..8 {
        h.step(1.0 / 60.0, &mut |ui| one(ui, &mut s, &mut panel));
        for k in inspector::grid::known(&mut h.ui) {
            h.ui.persist.set_bool(&format!("section/{k}"), true);
        }
    }
    let values = |s: &Session| -> Vec<(f32, f32)> {
        let p = s.app.engine.doc.snapshot();
        let of = |id: &Id| {
            let e = &p.active().unwrap().clip(*id).unwrap().fx[0];
            let t = schemas::video_fx(&e.kind).unwrap();
            (e.params.float(t, "a", Time::ZERO), e.params.float(t, "b", Time::ZERO))
        };
        ids.iter().map(of).collect()
    };
    assert_eq!(values(&s), [(3.0, 1.0); 2]);
    let doc = s.app.engine.doc.clone();
    let steps = doc.position().0;
    let place = |h: &Headless, is: &dyn Fn(&str, &str) -> bool| {
        let n = h.tree().nodes.iter().find(|n| is(&n.path, &n.label)).unwrap_or_else(|| panic!("{}", h.dump()));
        (n.rect.x + n.rect.w / 2.0, n.rect.y + n.rect.h / 2.0)
    };
    // the button: both clips, one step
    let (x, y) = place(&h, &|_, l| l == "Back to Zero");
    h.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}\nmouse 2 2"), &mut |ui| one(ui, &mut s, &mut panel)).unwrap();
    let t = Instant::now();
    while values(&s) != [(0.0, 0.0); 2] {
        assert!(t.elapsed() < Duration::from_secs(20), "{:?}", values(&s));
        h.step(1.0 / 60.0, &mut |ui| one(ui, &mut s, &mut panel));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(doc.position().0, steps + 1);
    // a drag over the number of `a`: `b` is twice of it when it ends, and undone with it
    let addr = format!("fx:{}", doc.snapshot().active().unwrap().clip(ids[0]).unwrap().fx[0].id);
    let _ = addr;
    let (x, y) = place(&h, &|p, l| l == "a" && p.contains("params"));
    let drag: String = (1..=8).map(|i| format!("mouse {} {y}\n", x + 4.0 * i as f32)).collect();
    h.run(&format!("mouse {x} {y}\ndown {x} {y}\n{drag}up {} {y}\nmouse 2 2", x + 32.0), &mut |ui| one(ui, &mut s, &mut panel)).unwrap();
    let t = Instant::now();
    while values(&s).iter().any(|v| v.0 == 0.0 || v.1 != 2.0 * v.0) {
        assert!(t.elapsed() < Duration::from_secs(20), "{:?}\n{}", values(&s), h.dump());
        h.step(1.0 / 60.0, &mut |ui| one(ui, &mut s, &mut panel));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(doc.position().0, steps + 2);
    doc.undo();
    assert_eq!(values(&s), [(0.0, 0.0); 2]);
    set_thread_lang(None);
}
