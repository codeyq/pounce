//! Audio and Deliver: faders ↔ dB ↔ project, mute and solo, inserts, equaliser points, loudness, queue, cost of a frame.
use pn_audio::{BusMeter, MeterFrame, TrackMeter};
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::core::value::{fader_db, fader_pos};
use pn_ui::prelude::{Headless, Ui};
use pn_views::audio::{self, Mode};
use pn_views::{Kind, Obj, Session};
use serde_json::json;
use std::sync::Arc;

/// A timeline with `n` audio tracks, every second one with a clip and an effect.
fn session(n: usize) -> Session {
    pn_views::strings::register();
    let mut p = Project { next_id: 1000, ..Default::default() };
    let audio = (0..n)
        .map(|i| {
            let mut t = Track { id: 10 + i as Id, kind: TrackKind::Audio, name: format!("Track {}", i + 1), ..Default::default() };
            t.clips = vec![Arc::new(Clip { id: 100 + i as Id, kind: ClipKind::Compound, sequence: 0, dur: Time::SECOND * 10, ..Default::default() })];
            if i % 2 == 0 {
                t.afx = vec![Effect::new(500 + i as Id, "compressor"), Effect::new(600 + i as Id, "reverb")];
            }
            Arc::new(t)
        })
        .collect();
    let v = Track { id: 5, clips: vec![Arc::new(Clip { id: 51, kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND * 10, ..Default::default() })], ..Default::default() };
    let inner = p.add_sequence(Sequence { id: 900, name: "In".into(), width: 320, height: 180, rate: FrameRate::new(25, 1), ..Default::default() });
    let mut q = Sequence { name: "EP01".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), video: vec![Arc::new(v)], audio, ..Default::default() };
    for t in &mut q.audio {
        let t = Arc::make_mut(t);
        for c in &mut t.clips {
            Arc::make_mut(c).sequence = inner;
        }
    }
    let id = p.add_sequence(q);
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
    pn_views::verbs::dispatch(s, ui);
    s.end_frame();
}
struct Rig {
    s: Session,
    h: Headless,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Rig {
    fn new(n: usize, w: f32, ht: f32) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(pn_ui::prelude::Lang::En));
        let _home = pn_base::Home::new();
        Rig { s: session(n), h: Headless::new(w, ht, 1.0), _home }
    }
    fn run(&mut self, script: &str, f: &mut dyn FnMut(&mut Session, &mut Ui)) {
        let s = &mut self.s;
        self.h.run(script, &mut |ui| frame(s, ui, f)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", "see the tree above"));
        let s = &mut self.s;
        self.h.settle(0.5, &mut |ui| frame(s, ui, f));
    }
    fn vol(&self, i: usize) -> f32 {
        self.s.app.engine.doc.snapshot().active().unwrap().audio[i].audio.float(schemas::track_audio(), "volume", Time::ZERO)
    }
    fn track(&self, i: usize) -> TrackRef {
        self.s.app.engine.doc.snapshot().active().unwrap().audio[i].clone()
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
fn fader_moves_decibels_into_the_project() {
    for db in [12.0f32, 6.0, 0.0, -5.0, -20.0, -60.0] {
        assert!((fader_db(fader_pos(db)) - db).abs() < 0.01, "{db}");
    }
    let mut r = Rig::new(4, 900.0, 398.0);
    let mut m = mixer();
    r.run("wait 0.1", &mut m);
    // a drag: 174 pt of fader row, 34 of them the cap
    r.run("drag strip.A1/volume/slider 0 -30", &mut m);
    let up = r.vol(0);
    assert!(up > 0.0 && up <= 12.0, "{up}");
    // one step of the history
    assert_eq!(r.s.app.engine.doc.history().len(), 2);
    r.s.app.engine.doc.undo();
    assert_eq!(r.vol(0), 0.0);
    // typed
    r.run("set strip.A2/volume/value -6", &mut m);
    assert_eq!(r.vol(1), -6.0);
    // silence at the bottom
    r.run("drag strip.A3/volume/slider 0 400", &mut m);
    assert!(r.vol(2) <= -70.0, "{}", r.vol(2));
    // strips of a selection move together by the same decibels
    let a = r.s.app.engine.doc.snapshot().active().unwrap().audio.iter().map(|t| t.id).collect::<Vec<_>>();
    r.s.sel.set([Obj::Track(a[0]), Obj::Track(a[1])]);
    r.run("drag strip.A1/volume/slider 0 -20", &mut m);
    let (x, y) = (r.vol(0), r.vol(1));
    assert!(x > 0.5 && ((x - 0.0) - (y + 6.0)).abs() < 0.05, "{x} {y}");
}
#[test]
fn mute_and_solo() {
    let mut r = Rig::new(3, 700.0, 398.0);
    let mut m = mixer();
    r.run("wait 0.1\nclick strip.A1/mute\nclick strip.A2/solo", &mut m);
    assert!(r.track(0).muted && r.track(1).solo);
    let q = r.s.app.engine.doc.snapshot().active().unwrap().clone();
    assert_eq!((audio::silenced(&q, &q.audio[0]), audio::silenced(&q, &q.audio[1]), audio::silenced(&q, &q.audio[2])), (Some(true), None, Some(false)));
    // one button clears every solo
    r.run("click tools/mixer.unsolo", &mut m);
    assert!(!r.track(1).solo);
    // D on a selected strip mutes, S solos
    r.s.sel.replace(Obj::Track(r.track(2).id));
    r.run("command object.solo\ncommand object.enable", &mut m);
    assert!(r.track(2).solo && r.track(2).muted);
    // recording says why not; a bus can always be added
    assert!(r.h.ui.cmds.reason("audio.record").is_some() && r.h.ui.cmds.reason("bus.add").is_none());
}
#[test]
fn inserts_are_objects() {
    let mut r = Rig::new(3, 700.0, 480.0);
    let mut m = mixer();
    r.run("wait 0.1\nclick fx.500", &mut m);
    assert!(r.s.sub.contains(&Obj::Fx(0, 500)), "{:?}", r.s.sub.to_vec());
    r.run("command object.enable", &mut m);
    assert!(!r.track(0).afx[0].enabled);
    r.run("command object.remove", &mut m);
    assert_eq!(r.track(0).afx.len(), 1);
    // the same through the command agents use: move to another strip, copy to main
    let a = &r.s.app;
    a.call(&Ctx::none(), "fx", json!({"op": "move", "fx": "fx:600", "target": "track:A2"})).unwrap();
    a.call(&Ctx::none(), "fx", json!({"op": "copy", "fx": "fx:600", "target": "master"})).unwrap();
    assert_eq!((r.track(0).afx.len(), r.track(1).afx.len()), (0, 1));
    assert_eq!(r.s.app.engine.doc.snapshot().active().unwrap().master_fx.len(), 1);
}
#[test]
fn equaliser_points_are_parameters() {
    let mut r = Rig::new(2, 360.0, 900.0);
    let id = r.track(0).id;
    r.s.sel.replace(Obj::Track(id));
    r.s.app.call(&Ctx::none(), "param_set", json!({"target": "A1", "values": {"eq_on": true, "eq3_gain": 3}})).unwrap();
    let mut f = move |s: &mut Session, ui: &mut Ui| {
        let r = ui.screen();
        pn_ui::prelude::ScrollArea::vertical("i").show(ui, r, |ui| audio::section::strip(ui, s, id));
    };
    r.run("wait 0.1\nclick band.3", &mut f);
    assert!(r.s.sub.iter().any(|o| *o == Obj::Point("track:A1.eq".into(), 2)), "{:?}", r.s.sub.to_vec());
    r.run("drag band.3 20 -30", &mut f);
    let t = r.track(0);
    let v = |k: &str| t.audio.float(schemas::track_audio(), k, Time::ZERO);
    assert!(v("eq3_freq") > 420.0 && v("eq3_gain") > 5.0, "{} {}", v("eq3_freq"), v("eq3_gain"));
    let steps = r.s.app.engine.doc.history().len();
    r.run("command object.enable", &mut f);
    assert_eq!(r.track(0).audio.float(schemas::track_audio(), "eq3_type", Time::ZERO), 0.0, "D takes the band out");
    r.run("command object.reset", &mut f);
    assert!(r.track(0).audio.is_default("eq3_freq"));
    assert_eq!(r.s.app.engine.doc.history().len(), steps + 2);
}
#[test]
fn automation_lanes() {
    let mut s = session(2);
    s.begin_frame();
    let id = s.seq().unwrap().audio[0].id;
    assert!(audio::lanes::lanes(&s, id).is_empty());
    audio::lanes::show(&mut s, id, "volume", true);
    let l = &audio::lanes::lanes(&s, id)[0];
    assert_eq!((l.addr.as_str(), l.param, l.keys.len()), ("track:A1.volume", "volume", 0));
    assert!((l.pos(0.0) - 0.75).abs() < 1e-3 && (l.value(0.75)).abs() < 0.05);
    s.app.call(&Ctx::none(), "keyframe", json!({"op": "add", "target": "A1", "param": "volume", "at": 1.0, "v": -12})).unwrap();
    s.begin_frame();
    audio::lanes::show(&mut s, id, "volume", false);
    let l = &audio::lanes::lanes(&s, id)[0];
    assert_eq!(l.keys.len(), 1);
    assert_eq!(l.at(Time::SECOND), -12.0);
    s.app.call(&Ctx::none(), "audio_automation", json!({"op": "mode", "target": "track:A1", "mode": "touch"})).unwrap();
    s.begin_frame();
    assert_eq!((s.seq().unwrap().audio[0].feed.auto, Mode::Touch.id()), (AutoMode::Touch, "touch"));
}
#[test]
fn queue_states_and_verbs() {
    let dir = std::env::temp_dir().join(format!("pn-queue-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut r = Rig::new(1, 420.0, 800.0);
    let mut q = pn_views::queue::Queue::default();
    let mut f = move |s: &mut Session, ui: &mut Ui| {
        let r = ui.screen();
        q.ui(ui, s, r)
    };
    r.s.app.call(&Ctx::none(), "render", json!({"op": "set", "job": "job:0", "preset": "h264_1080", "values": {"location": dir.to_string_lossy()}})).unwrap();
    r.run("wait 0.2\nclick job.add", &mut f);
    r.run("click job.add", &mut f);
    let p = r.s.app.engine.doc.snapshot();
    assert_eq!(p.queue.len(), 2);
    assert_eq!(r.s.ids(Kind::Job), [p.queue[1].id], "what was added is selected");
    let tree = r.h.dump();
    assert!(tree.contains(&format!("job:{}", p.queue[0].id)), "{tree}");
    // hold, duplicate, remove, undo
    r.run("command object.enable", &mut f);
    assert!(r.s.app.engine.doc.snapshot().queue[1].held);
    r.run("command object.duplicate", &mut f);
    assert_eq!(r.s.app.engine.doc.snapshot().queue.len(), 3);
    r.run("command object.remove", &mut f);
    assert_eq!(r.s.app.engine.doc.snapshot().queue.len(), 2);
    r.s.app.engine.doc.undo();
    assert_eq!(r.s.app.engine.doc.snapshot().queue.len(), 3);
    // the inspector shows the job's parameters; a value is the preset's again after R
    let id = r.s.app.engine.doc.snapshot().queue[0].id;
    let mut g = move |s: &mut Session, ui: &mut Ui| {
        let r = ui.screen();
        pn_ui::prelude::ScrollArea::vertical("i").show(ui, r, |ui| pn_views::queue::sections(ui, s, id));
    };
    r.run("wait 0.1\nset bitrate_mbps/value 12", &mut g);
    let rate = |r: &Rig| r.s.app.engine.doc.snapshot().queue[0].params.float(schemas::job(), "bitrate_mbps", Time::ZERO);
    assert_eq!(rate(&r), 12.0);
    r.s.app.call(&Ctx::none(), "param_set", json!({"target": format!("job:{id}"), "values": {"bitrate_mbps": null}})).unwrap();
    assert_eq!(rate(&r), 20.0);
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn loudness_panel_measures() {
    let mut r = Rig::new(2, 346.0, 424.0);
    let mut l = pn_views::loudness::Loudness::default();
    let mut f = move |s: &mut Session, ui: &mut Ui| {
        let r = ui.screen();
        l.ui(ui, s, r)
    };
    r.run("wait 0.1", &mut f);
    // the target is the next job's
    r.run("click target\nwait 0.1\ntype EBU\nkey enter\nwait 0.2", &mut f);
    let t = audio::loud::target(&r.s);
    assert_eq!(t, (-23.0, -1.0));
    // what is heard fills the history
    r.s.audio.inject = Some(MeterFrame {
        loudness: pn_audio::loudness::LoudnessStats { momentary: -20.0, short_term: -21.0, integrated: -22.0, ..Default::default() },
        ..Default::default()
    });
    r.run("wait 0.1", &mut f);
    assert!(r.h.dump().contains("−22.0 LUFS"), "{}", r.h.dump());
    assert!(!r.s.audio.loud.heard.is_empty());
    r.run("command audio.loudnessReset", &mut f);
}
#[test]
fn twenty_four_strips_animate_within_a_millisecond() {
    let mut r = Rig::new(24, 2560.0, 480.0);
    let mut m = mixer();
    r.run("wait 0.2", &mut m);
    let ids: Vec<Id> = r.s.app.engine.doc.snapshot().active().unwrap().audio.iter().map(|t| t.id).collect();
    let mut best = f64::MAX;
    let mut all = vec![];
    for k in 0..240 {
        let x = 0.2 + 0.2 * (k as f32 * 0.3).sin();
        let b = BusMeter { peak: [x, x * 0.9], rms: [x * 0.5; 2], comp: 3.0 + x, ..Default::default() };
        r.s.audio.inject = Some(MeterFrame { master: b, tracks: ids.iter().map(|i| TrackMeter { track: *i, bus: b }).collect(), ..Default::default() });
        let s = &mut r.s;
        r.h.step(1.0 / 60.0, &mut |ui| frame(s, ui, &mut m));
        if k > 20 {
            best = best.min(r.h.cpu_ms);
            all.push(r.h.cpu_ms);
        }
    }
    all.sort_by(f64::total_cmp);
    println!("24 strips: best {best:.2} ms, median {:.2} ms, p95 {:.2} ms", all[all.len() / 2], all[all.len() * 95 / 100]);
    // the machine may be busy: the best frame is what the code costs
    if !cfg!(debug_assertions) {
        assert!(best <= 1.0, "best {best:.2} ms");
    }
}
#[test]
fn touch_and_latch_write_keyframes_as_one_step() {
    use pn_ui::prelude::EditPhase::*;
    let mut r = Rig::new(1, 300.0, 300.0);
    let id = r.track(0).id;
    r.s.begin_frame();
    let pass = |r: &mut Rig, latch: bool, steps: &[(f64, f32, pn_ui::prelude::EditPhase)], stop: f64| {
        // playback at chosen times
        for (t, v, phase) in steps {
            let s = &mut r.s;
            r.h.step(0.1, &mut |ui| {
                s.toggles.automation = true;
                s.f.playing = true;
                s.f.t = Time::from_secs(*t);
                audio::lanes::frame(s, ui);
                let mut w = std::mem::take(&mut s.audio.writer);
                w.move_to(s, ui, id, "volume", *v, *phase, latch);
                s.audio.writer = w;
            });
        }
        let s = &mut r.s;
        r.h.step(0.1, &mut |ui| {
            s.f.t = Time::from_secs(stop);
            s.f.playing = false;
            audio::lanes::frame(s, ui);
        });
    };
    let at = |r: &Rig, t: f64| r.track(0).audio.float(schemas::track_audio(), "volume", Time::from_secs(t));
    pass(&mut r, false, &[(1.0, 0.0, Begin), (1.5, -9.0, Change), (2.0, -9.0, End)], 4.0);
    assert!((at(&r, 1.8) + 9.0).abs() < 0.2 && at(&r, 0.5).abs() < 0.2 && at(&r, 3.0).abs() < 0.2, "{} {} {}", at(&r, 1.8), at(&r, 0.5), at(&r, 3.0));
    assert_eq!(r.s.app.engine.doc.history().len(), 2, "one pass is one step");
    // over what repeats nothing is written, and it is said
    r.s.app.call(&Ctx::none(), "keyframe", json!({"op": "loop", "target": "track:A1", "param": "volume", "mode": "loop"})).unwrap();
    r.s.begin_frame();
    let before = r.s.f.p.clone();
    pass(&mut r, false, &[(1.0, 0.0, Begin), (1.5, -20.0, Change), (2.0, -20.0, End)], 4.0);
    assert!(*r.s.app.engine.doc.snapshot() == *before && !r.s.audio.writer.writing(id));
    assert!(r.h.ui.hint().contains("repeat"), "{}", r.h.ui.hint());
    r.s.app.engine.doc.undo();
    r.s.begin_frame();
    // Latch goes on with the last value until playback stops
    pass(&mut r, true, &[(5.0, 0.0, Begin), (5.5, -6.0, Change), (6.0, -6.0, End)], 8.0);
    assert!((at(&r, 7.5) + 6.0).abs() < 0.2 && at(&r, 9.0).abs() < 0.2, "{} {}", at(&r, 7.5), at(&r, 9.0));
    assert_eq!(r.s.app.engine.doc.history().len(), 3);
}
