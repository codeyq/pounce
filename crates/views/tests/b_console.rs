//! aud-groups-vca, aud-monitor-control and aud-spectral by hand: links and fader groups of a strip, the control room of the main strip, spectrum and sound field of
//! the Loudness panel.
use pn_audio::listen::Signal;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Obj, Page, Session, Shell};
use serde_json::{Value, json};
use std::sync::Arc;

fn project() -> Project {
    let mut p = Project { next_id: 1000, ..Default::default() };
    let audio = (0..3).map(|i| Arc::new(Track { id: 10 + i as Id, kind: TrackKind::Audio, name: format!("T{}", i + 1), ..Default::default() })).collect();
    p.active_sequence = p.add_sequence(Sequence { name: "q".into(), rate: FrameRate::new(25, 1), audio, ..Default::default() });
    p
}
fn frame(s: &mut Session, ui: &mut Ui, f: &mut dyn FnMut(&mut Session, &mut Ui)) {
    if ui.cmds.get("job.add").is_none() {
        ui.cmds.register(pn_views::registry::CMDS);
    }
    s.begin_frame();
    pn_views::verbs::update(s, ui);
    f(s, ui);
    pn_views::verbs::dispatch(s, ui);
    s.end_frame();
}
/// The routing of one strip alone.
struct Rig {
    s: Session,
    h: Headless,
    id: Id,
}
impl Rig {
    fn new(id: Id) -> Rig {
        set_thread_lang(Some(Lang::En));
        pn_views::strings::register();
        let e = Engine::with(Document::new(project()));
        e.sound.set_silent();
        Rig { s: Session::new(App::new(e)), h: Headless::new(420.0, 900.0, 1.0), id }
    }
    fn run(&mut self, script: &str) {
        let id = self.id;
        let mut show = |s: &mut Session, ui: &mut Ui| {
            let r = ui.screen();
            pn_ui::prelude::ScrollArea::vertical("b").show(ui, r, |ui| pn_views::audio::routing::section(ui, s, id))
        };
        let s = &mut self.s;
        self.h.run(script, &mut |ui| frame(s, ui, &mut |s, ui| drop(show(s, ui)))).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", self.h.dump()));
        let s = &mut self.s;
        self.h.settle(0.4, &mut |ui| frame(s, ui, &mut |s, ui| drop(show(s, ui))));
    }
    fn call(&self, tool: &str, a: Value) -> Value {
        self.s.app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json
    }
    fn seq(&self) -> SequenceRef {
        self.s.app.project().active().unwrap().clone()
    }
}
#[test]
fn strips_are_linked_by_hand() {
    let mut r = Rig::new(10);
    r.call("param_set", json!({"target": "track:A2", "values": {"volume": -2}}));
    r.s.sel.set([Obj::Track(10), Obj::Track(11)]);
    r.run("wait 0.1");
    let press = r.h.tree().nodes.iter().find(|n| n.label == "None" && n.path.contains("button") || n.path.ends_with("None")).map(|n| n.path.clone());
    let press = press.unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("click {press}\nclick popup/new"));
    let q = r.seq();
    assert_eq!(q.linked.len(), 1);
    assert_eq!(q.linked[0].members, [10, 11]);
    // one moves with the other, by as much
    r.call("param_set", json!({"target": "track:A1", "values": {"volume": -6}}));
    let vol = |r: &Rig, id: Id| r.seq().track(id).unwrap().audio.float(schemas::track_audio(), "volume", Time::ZERO);
    assert_eq!((vol(&r, 10), vol(&r, 11)), (-6.0, -8.0));
}
/// The control room of the main strip.
#[test]
fn the_control_room_is_in_the_menu_of_the_main_strip() {
    set_thread_lang(Some(Lang::En));
    let _home = Home::new();
    let e = Engine::with(Document::new(project()));
    e.sound.set_silent();
    let mut sh = Shell::new(App::new(e));
    sh.s.page = Page::Audio;
    sh.s.app.call(&Ctx::none(), "audio_bus", json!({"op": "add", "name": "Speech", "sources": ["A1"]})).unwrap();
    let mut h = Headless::new(1728.0, 1000.0, 1.0);
    h.platform().inset = 84.0;
    for _ in 0..8 {
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    let main = h.tree().nodes.iter().find(|n| n.path.contains("strip.Main") || n.path.contains("strip.main") || n.path.contains("strip.master")).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", h.dump()));
    let root = main[..main.find("strip.").unwrap() + main[main.find("strip.").unwrap()..].find('/').unwrap_or(main.len() - main.find("strip.").unwrap())].to_string();
    let mut go = |script: String| {
        h.run(&script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.dump()));
        for _ in 0..4 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
        let l = sh.s.app.engine.sound.player().unwrap();
        (l.listen().generator().signal, l.listen().dim(), l.listen().at_reference(), l.listens_at())
    };
    let name = "audio/mixer/master".to_string();
    assert_eq!(go(format!("rclick {name}\nclick sub.room.signal\nclick signal:pink")).0, Signal::Pink);
    assert_eq!(go(format!("rclick {name}\nclick sub.room.signal\nclick signal:off")).0, Signal::Off);
    assert!(go(format!("rclick {name}\nclick reference")).2);
    assert!(!go(format!("rclick {name}\nclick reference")).2);
    // the button that dims has an effect, and back
    assert!((go(format!("click {root}/dim")).1 - 0.1).abs() < 1e-3);
    assert_eq!(go(format!("click {root}/dim")).1, 1.0);
}
/// Spectrum and sound field of what is heard.
#[test]
fn the_field_says_what_is_heard() {
    set_thread_lang(Some(Lang::En));
    pn_views::strings::register();
    let e = Engine::with(Document::new(project()));
    e.sound.set_silent();
    let mut s = Session::new(App::new(e));
    let mut h = Headless::new(420.0, 160.0, 1.0);
    let tone = |f: f64, right: f32| -> Vec<[f32; 2]> { (0..16384).map(|i| { let v = ((i as f64 * f / 48000.0 * std::f64::consts::TAU).sin() * 0.5) as f32; [v, v * right] }).collect() };
    let mut look = |x: Option<Vec<[f32; 2]>>| {
        s.audio.field.inject = x;
        // (what is shown falls by itself)
        for _ in 0..200 {
            let s = &mut s;
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| frame(s, ui, &mut |s, ui| { let r = ui.screen(); pn_views::audio::field::draw(ui, s, r) }));
        }
        let of = |k: &str| h.tree().nodes.iter().find(|n| n.path.ends_with(k)).map(|n| n.value.clone()).unwrap_or_else(|| panic!("{}", h.dump()));
        (of("goniometer"), of("spectrum"))
    };
    for (f, right, c) in [(1000.0, 1.0, "1.00"), (1000.0, -1.0, "-1.00"), (5000.0, 0.0, "0.00")] {
        let (g, sp) = look(Some(tone(f, right)));
        assert_eq!(g, c, "{f} {right}");
        if right >= 0.0 {
            // a band is a sixth of an octave wide
            let hz: f64 = sp.trim_end_matches(" Hz").parse().unwrap();
            assert!((hz / f).log2().abs() < 0.1, "{sp} for {f}");
        }
    }
    let (g, sp) = look(None);
    assert_eq!((g.as_str(), sp.as_str()), ("—", "—"));
}
