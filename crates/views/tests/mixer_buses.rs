//! Buses in the mixer and the Inspector: strips, outputs, sends, groups, arming; every change is the command that agents use.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Obj, Session};
use std::sync::Arc;

fn session() -> Session {
    pn_views::strings::register();
    let mut p = Project { next_id: 1000, ..Default::default() };
    let audio = (0..3).map(|i| Arc::new(Track { id: 10 + i as Id, kind: TrackKind::Audio, name: format!("T{}", i + 1), ..Default::default() })).collect();
    let id = p.add_sequence(Sequence { name: "q".into(), rate: FrameRate::new(25, 1), audio, ..Default::default() });
    p.active_sequence = id;
    Session::new(App::new(Engine::with(Document::new(p))))
}
fn frame(s: &mut Session, ui: &mut Ui, f: &mut dyn FnMut(&mut Session, &mut Ui)) {
    if !ui.cmds.get("job.add").is_some() {
        ui.cmds.register(pn_views::registry::CMDS);
    }
    s.begin_frame();
    pn_views::verbs::update(s, ui);
    f(s, ui);
    for c in ui.drain::<pn_ui::prelude::Subject>() {
        s.set_sub(Obj::Param(c.0.as_str().into()));
    }
    // (the window keeps both subjects the same)
    let sub = s.sub.lead.clone().or_else(|| s.sub.iter().last().cloned()).map(|o| s.addr(&o)).unwrap_or_default();
    ui.set_subject(&sub);
    pn_views::verbs::dispatch(s, ui);
    s.end_frame();
}
struct Rig {
    s: Session,
    h: Headless,
}
impl Rig {
    fn run(&mut self, script: &str, f: &mut dyn FnMut(&mut Session, &mut Ui)) {
        let s = &mut self.s;
        self.h.run(script, &mut |ui| frame(s, ui, f)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
        let s = &mut self.s;
        self.h.settle(0.4, &mut |ui| frame(s, ui, f));
    }
    fn seq(&self) -> SequenceRef {
        self.s.app.engine.doc.snapshot().active().unwrap().clone()
    }
}
fn mixer() -> impl FnMut(&mut Session, &mut Ui) {
    let mut m = pn_views::mixer::Mixer::default();
    move |s, ui| {
        let r = ui.screen();
        m.ui(ui, s, r)
    }
}
#[test]
fn a_bus_is_a_strip_like_any_other() {
    let mut r = Rig { s: session(), h: Headless::new(1100.0, 480.0, 1.0) };
    let mut m = mixer();
    r.run("wait 0.1", &mut m);
    // the selected tracks go through the new bus
    r.s.sel.set([Obj::Track(10), Obj::Track(11)]);
    r.run("command bus.add", &mut m);
    let q = r.seq();
    let b = q.buses[0].id;
    assert!(q.buses.len() == 1 && q.audio[0].feed.out == b && q.audio[1].feed.out == b && q.audio[2].feed.out == 0);
    assert!(r.s.sel.contains(&Obj::Bus(b)));
    // mute, solo, fader
    r.run("click strip.B1/mute\nclick strip.B1/solo", &mut m);
    assert!(r.seq().buses[0].muted && r.seq().buses[0].solo);
    r.run("click tools/mixer.unsolo", &mut m);
    assert!(!r.seq().buses[0].solo);
    r.run("drag strip.B1/volume/slider 0 30", &mut m);
    assert!(r.seq().buses[0].audio.float(schemas::track_audio(), "volume", Time::ZERO) < -0.5);
    // it is listed with its state, and removed as every object is
    assert!(r.h.ui.cmds.reason("audio.arm").is_none());
    // (the fader was the subject: the strip is chosen again)
    r.run(&format!("click scroll/{b}\ncommand object.remove"), &mut m);
    let q = r.seq();
    assert!(q.buses.is_empty() && q.audio.iter().all(|t| t.feed.out == 0));
    r.s.app.engine.doc.undo();
    assert_eq!(r.seq().audio[0].feed.out, b);
}
/// With nothing selected a bus is added that nothing goes to yet.
#[test]
fn a_bus_without_sources_is_added() {
    let mut r = Rig { s: session(), h: Headless::new(1100.0, 480.0, 1.0) };
    let mut m = mixer();
    r.run("wait 0.1", &mut m);
    r.s.sel.set([]);
    r.run("command bus.add", &mut m);
    let q = r.seq();
    assert!(q.buses.len() == 1 && q.audio.iter().all(|t| t.feed.out == 0), "{:?}", r.s.notices.iter().map(|n| n.text.clone()).collect::<Vec<_>>());
    assert!(r.s.sel.contains(&Obj::Bus(q.buses[0].id)));
    r.s.app.engine.doc.undo();
    assert!(r.seq().buses.is_empty(), "one step");
}
#[test]
fn routing_of_a_strip_in_the_inspector() {
    let mut r = Rig { s: session(), h: Headless::new(360.0, 900.0, 1.0) };
    r.s.app.call(&pn_commands::Ctx::none(), "audio_bus", serde_json::json!({"op": "add", "name": "Reverb", "sources": ["A1"], "how": "send", "level": -12})).unwrap();
    r.s.app.call(&pn_commands::Ctx::none(), "audio_bus", serde_json::json!({"op": "group", "sources": ["A1", "A2"], "name": "Band"})).unwrap();
    let id = r.seq().audio[0].id;
    let mut show = move |s: &mut Session, ui: &mut Ui| {
        s.sel.replace(Obj::Track(id));
        let area = ui.screen();
        pn_ui::prelude::ScrollArea::vertical("i").show(ui, area, |ui| pn_views::audio::routing::section(ui, s, id));
    };
    r.run("wait 0.2", &mut show);
    let tree = r.h.dump();
    for what in ["Reverb", "Band"] {
        assert!(tree.contains(what), "{what} in\n{tree}");
    }
    let id = r.seq().audio[0].feed.sends[0].id;
    r.run(&format!("click send.{id}/remove"), &mut show);
    assert!(r.seq().audio[0].feed.sends.is_empty());
}
#[test]
fn arming_and_recording_say_what_is_missing() {
    let mut r = Rig { s: session(), h: Headless::new(700.0, 480.0, 1.0) };
    let mut m = mixer();
    r.run("wait 0.1\nclick strip.A2/arm", &mut m);
    assert_eq!(r.s.audio.voice.armed.iter().map(|x| x.track).collect::<Vec<_>>(), [11]);
    // (whether this program may use the microphone depends on the Mac: that a track is armed is no longer what is missing)
    r.run("wait 0.2", &mut m);
    assert_ne!(r.h.ui.cmds.reason("audio.record"), Some(pn_ui::prelude::tr("voice.arm_first").text));
    r.run("click strip.A2/arm", &mut m);
    assert!(r.s.audio.voice.armed.is_empty());
    assert_eq!(r.h.ui.cmds.reason("audio.record"), Some(pn_ui::prelude::tr("voice.arm_first").text));
}
