//! Tier B of sound in the window: music cut to the marks in other ways, the main's format, speakers and templates of captions, automation of every control.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const SR: u32 = 48000;
fn rate() -> FrameRate {
    FrameRate::new(25, 1)
}
/// A song at 120: chords, kick, hat.
fn song(secs: usize) -> Vec<f32> {
    let chords = [[220.0, 277.2, 329.6], [196.0, 246.9, 293.7], [174.6, 220.0, 261.6], [164.8, 207.7, 246.9]];
    let mut r = pn_audio::dsp::math::Rng(3);
    (0..secs * SR as usize)
        .map(|i| {
            let t = i as f64 / SR as f64;
            let (bar, into) = ((t / 2.0) as usize, t % 0.5);
            let pad: f64 = chords[bar % 4].iter().map(|f| (2.0 * std::f64::consts::PI * f * t).sin()).sum::<f64>() * if (bar / 8) % 2 == 1 { 0.07 } else { 0.05 };
            let kick = (2.0 * std::f64::consts::PI * (50.0 + 80.0 * (-into * 30.0).exp()) * into).sin() * (-into * 14.0).exp() * if (t / 0.5) as usize % 4 == 0 { 0.6 } else { 0.4 };
            let hat = if t % 0.25 < 0.02 { r.gauss() as f64 * 0.06 } else { 0.0 };
            (pad + kick + hat) as f32
        })
        .collect()
}
struct Rig {
    sh: Shell,
    h: Headless,
    dir: PathBuf,
    _home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    /// `clips`: name of a file, start and length in seconds, one track each.
    fn new(name: &str, page: Page, w: f32, h: f32, files: &[(&str, Vec<f32>)]) -> Rig {
        pn_views::strings::register();
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let dir = std::env::temp_dir().join(format!("pn-b-sound-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Project { next_id: 1000, ..Default::default() };
        p.path = dir.join("b.pounce").to_string_lossy().into_owned();
        let mut a = vec![];
        for (i, (n, x)) in files.iter().enumerate() {
            let f = dir.join(format!("{n}.wav"));
            pn_audio::offline::write_wav(&f, SR, 1, 32, x).unwrap();
            let d = Time::from_scale(x.len() as i64, SR as i64);
            let info = MediaInfo { duration: d, audio: vec![AudioStream { codec: "pcm".into(), channels: 1, sample_rate: SR, duration: d, ..Default::default() }], ..Default::default() };
            p.add_media(MediaItem { id: 7 + i as Id, name: format!("{n}.wav"), path: f.to_string_lossy().into(), info, ..Default::default() });
            let c = Arc::new(Clip { id: 30 + i as Id, media: 7 + i as Id, name: n.to_string(), dur: d, ..Default::default() });
            a.push(Arc::new(Track { id: 20 + i as Id, kind: TrackKind::Audio, clips: vec![c], ..Default::default() }));
        }
        let q = Sequence { name: "T".into(), width: 1920, height: 1080, rate: rate(), audio: a, ..Default::default() };
        p.active_sequence = p.add_sequence(q);
        let e = Engine::with(Document::new(p));
        e.sound.set_silent();
        let mut h = Headless::new(w, h, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(App::new(e)), h, dir, _home };
        r.sh.s.page = page;
        r.settle();
        r
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..4 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        h.settle(1.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.dump()));
        self.settle();
    }
    fn call(&mut self, tool: &str, v: Value) -> Value {
        let x = self.sh.s.app.call(&Ctx::none(), tool, v).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
        self.settle();
        x
    }
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let t = std::time::Instant::now();
        while !f(self) {
            assert!(t.elapsed().as_secs() < 90, "{what}\n{}", self.h.dump());
            self.settle();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
    fn seq(&self) -> SequenceRef {
        self.sh.s.app.engine.doc.snapshot().active().unwrap().clone()
    }
    fn choose(&mut self, v: &[Obj]) {
        self.sh.s.sel.set(v.to_vec());
        self.sh.s.sel.lead = v.last().cloned();
        self.sh.s.held = true;
        self.settle();
    }
    #[track_caller]
    fn rect(&self, part: &str) -> Rect {
        self.h.tree().nodes.iter().find(|n| n.path.contains(part) && !n.visible.is_empty()).unwrap_or_else(|| panic!("no {part} in\n{}", self.h.dump())).rect
    }
}
/// Seams of a fitted song, in milliseconds of it.
fn seams(q: &Sequence) -> Vec<i64> {
    q.audio[0].clips.iter().map(|k| k.src_in.to_scale(1000)).collect()
}
/// aud-music-retime in the window: the best cut to the marks, another one and a third are the ones the command makes, as long as the marks, and one step each; without
/// the marks they say what is missing.
#[test]
fn music_is_cut_to_the_marks_in_three_ways() {
    let x = song(60);
    let ways: Vec<Vec<i64>> = (0..3)
        .map(|way| {
            let mut r = Rig::new(&format!("way{way}"), Page::Edit, 1800.0, 1200.0, &[("song", x.clone())]);
            r.call("audio_process", json!({"op": "fit_music", "clips": ["clip:30"], "dur": "41", "way": way}));
            seams(&r.seq())
        })
        .collect();
    assert!(ways[0] != ways[1] && ways[1] != ways[2] && ways[0] != ways[2]);
    let mut r = Rig::new("hand", Page::Edit, 1800.0, 1200.0, &[("song", x)]);
    r.choose(&[Obj::Clip(30)]);
    r.run("click process");
    // no marks yet: the items are there and say what is missing
    let label = |r: &Rig, id: &str| r.h.tree().find(&format!("popup/{id}")).map(|n| n.label.clone()).unwrap_or_else(|| panic!("no {id}\n{}", r.h.dump()));
    assert_eq!([label(&r, "fit"), label(&r, "fit1"), label(&r, "fit2")], ["Fit music to the in and out marks", "Fit music, another cut", "Fit music, a third cut"]);
    r.run("click popup/fit1");
    assert!(r.seq().audio[0].clips.len() == 1, "without the marks nothing happens");
    r.run("key escape");
    let (a, b) = (Time::ZERO, Time::SECOND * 41);
    let sid = r.seq().id;
    r.sh.s.app.engine.doc.edit("marks", "", |p| { let q = p.seq_mut(sid)?; (q.mark_in, q.mark_out) = (Some(a), Some(b)); Ok(()) }).unwrap();
    r.settle();
    for (way, id) in ["fit", "fit1", "fit2"].iter().enumerate() {
        let before = r.seq();
        r.run("click process");
        r.run(&format!("click popup/{id}"));
        r.until(id, |r| r.seq().audio[0].clips.len() > 1);
        let q = r.seq();
        assert_eq!(seams(&q), ways[way], "{id}");
        assert!((q.audio[0].end().secs() - 41.0).abs() < 0.021, "{id}");
        r.run("key cmd+z");
        assert_eq!(r.seq(), before, "{id}: taken back, one step");
    }
}
/// sub-animated in the window: what a subtitle track looks like is saved as a look under its name, listed with the others, shown as the look of the track that wears it, and
/// worn by a track that has another one; the place of the subtitles stays.
#[test]
fn a_look_of_captions_is_saved_and_worn_by_hand() {
    let mut r = Rig::new("look", Page::Edit, 1800.0, 1200.0, &[("song", song(8))]);
    for (a, t) in [(0.5, "one two"), (3.0, "three four")] {
        r.call("subtitle", json!({"op": "add", "text": t, "at": a, "dur": 1.5}));
    }
    r.call("subtitle", json!({"op": "style", "preset": "karaoke", "values": {"word_color": "#ff00ff", "size": 60, "position": [0.4, 0.8]}}));
    let t = r.seq().subs[0].id;
    r.choose(&[Obj::Track(t)]);
    let style = |r: &Rig, id: &str| r.seq().subs[0].style.value(schemas::title(), id, Time::ZERO)[0];
    let list = |r: &mut Rig| {
        let p = r.h.tree().nodes.iter().find(|n| n.path.ends_with("scroll/look")).unwrap_or_else(|| panic!("no look\n{}", r.h.dump())).path.clone();
        r.run(&format!("click {p}\nwait 0.2"));
    };
    let value = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.ends_with("scroll/look")).unwrap().value.clone();
    // not a look of Pounce: its own
    assert_eq!(value(&r), "Own");
    let steps = r.sh.s.app.engine.doc.position();
    let save = |r: &mut Rig| {
        let p = r.h.tree().nodes.iter().find(|n| n.path.ends_with("scroll/look_save")).unwrap_or_else(|| panic!("no look_save\n{}", r.h.dump())).path.clone();
        r.run(&format!("click {p}\nwait 0.2"));
    };
    save(&mut r);
    assert_eq!(value(&r), "My look");
    assert_eq!(r.sh.s.app.engine.doc.position(), steps, "the project is not touched by it");
    // another look, at another place
    r.call("subtitle", json!({"op": "style", "preset": "boxed", "values": {"position": [0.6, 0.2], "size": 30}}));
    assert_eq!(value(&r), "Boxed");
    list(&mut r);
    let labels: Vec<String> = r.h.tree().nodes.iter().filter(|n| n.path.contains("popup/") && !n.visible.is_empty()).map(|n| n.label.clone()).collect();
    assert!(labels.contains(&"My look".to_string()) && labels.contains(&"Karaoke".to_string()) && !labels.iter().any(|l| l.contains("Save")), "{labels:?}");
    r.run("click popup/own:1");
    assert_eq!((style(&r, "size"), style(&r, "box"), (style(&r, "position") - 0.6).abs() < 1e-3), (60.0, 0.0, true));
    assert_eq!(value(&r), "My look");
    r.run("key cmd+z");
    assert_eq!(value(&r), "Boxed", "one step");
    // another one like it: both are there
    save(&mut r);
    assert_eq!(pn_commands::tools::subtitle_own_looks().into_iter().map(|x| x.1).collect::<Vec<_>>(), ["My look", "My look 2"]);
}
fn value_of(q: &Sequence, t: f64) -> f32 {
    q.audio[0].audio.float(schemas::track_audio(), "pan", Time::from_secs(t))
}
/// aud-automation in the window: pan, a band of the equaliser (one and two values at once), sends and effects are written while it plays, in every writing mode, as one step;
/// what reads, what does not play and what is not a control of the mixer is set as before.
#[test]
fn every_control_of_a_strip_is_written_while_it_plays() {
    use pn_ui::prelude::EditPhase::{self, *};
    let mut r = Rig::new("ride", Page::Audio, 1600.0, 1000.0, &[("tone", vec![0.1; SR as usize * 20])]);
    r.call("audio_bus", json!({"op": "add", "name": "B", "sources": ["A1"], "how": "send", "level": -20}));
    r.call("fx", json!({"op": "add", "target": "track:A1", "type": "reverb"}));
    let send = format!("send:{}", r.seq().audio[0].feed.sends[0].id);
    let fx = format!("fx:{}", r.seq().audio[0].afx[0].id);
    let set_mode = |r: &mut Rig, m: &str| r.call("audio_automation", json!({"op": "mode", "targets": ["track:A1"], "mode": m}));
    // one gesture: its steps (time, values, phase), then playback stops
    let pass = |r: &mut Rig, target: &str, steps: &[(f64, Value, EditPhase)], stop: f64| {
        r.sh.s.begin_frame();
        let Rig { sh, h, .. } = r;
        for (t, v, phase) in steps {
            h.step(0.1, &mut |ui: &mut Ui| {
                let s = &mut sh.s;
                s.toggles.automation = true;
                s.f.playing = true;
                s.f.t = Time::from_secs(*t);
                pn_views::audio::lanes::frame(s, ui);
                // (as rows, knobs and graphs of the window send it)
                s.set(ui, *phase, "Control", "param_set", if v.as_object().unwrap().len() == 1 { json!({"targets": [target], "values": v, "at": "playhead"}) } else { json!({"target": target, "values": v, "at": "playhead"}) });
            });
        }
        h.step(0.1, &mut |ui: &mut Ui| {
            let s = &mut sh.s;
            s.f.t = Time::from_secs(stop);
            s.f.playing = false;
            pn_views::audio::lanes::frame(s, ui);
        });
        r.sh.s.begin_frame();
    };
    let value = |r: &Rig, target: &str, p: &str, t: f64| -> f32 {
        let (o, tb, id) = r.sh.s.param_at(&format!("{target}.{p}")).unwrap();
        let x = r.sh.s.table_ref(&o, tb).unwrap();
        x.set.float(x.schema, &id, Time::from_secs(t))
    };
    for (target, p, a, b) in [("track:A1", "pan", 0.0f32, 60.0f32), ("track:A1", "eq3_gain", 0.0, 9.0), (send.as_str(), "level", -20.0, -6.0), (fx.as_str(), "mix", 20.0, 80.0)] {
        for mode in ["touch", "latch", "write", "trim"] {
            set_mode(&mut r, mode);
            let before = r.seq();
            let v = |x: f32| json!({p: x});
            // trim: what was is moved by as much as the hand moves from where it was
            pass(&mut r, target, &[(1.0, v(a), Begin), (2.0, v(a + (b - a) * 0.5), Change), (3.0, v(b), Change), (3.5, v(b), End)], 6.0);
            let at = |t: f64| value(&r, target, p, t);
            let what = format!("{target} {p} {mode}");
            assert!((at(3.2) - b).abs() < 0.6 + 0.01 * (b - a).abs(), "{what}: {} and {b}", at(3.2));
            match mode {
                "touch" | "trim" => assert!((at(5.5) - a).abs() < 1.0, "{what}: goes back: {}", at(5.5)),
                _ => assert!((at(5.5) - b).abs() < 1.0, "{what}: stays until it stops: {}", at(5.5)),
            }
            assert!((at(0.5) - a).abs() < 1.0, "{what}: in front of it it is what it was: {}", at(0.5));
            r.sh.s.app.engine.doc.undo();
            // (in write mode the fader of the strip is written as well, a step of its own)
            if mode == "write" && r.seq() != before {
                r.sh.s.app.engine.doc.undo();
            }
            assert_eq!(r.seq(), before, "{what}: one step");
        }
    }
    // two values of one band at once are one step, two curves
    set_mode(&mut r, "touch");
    let before = r.seq();
    let two = |g: f32, f: f32| json!({"eq3_gain": g, "eq3_freq": f});
    pass(&mut r, "track:A1", &[(1.0, two(0.0, 400.0), Begin), (2.0, two(6.0, 1200.0), Change), (2.5, two(6.0, 1200.0), End)], 4.0);
    assert!((value(&r, "track:A1", "eq3_gain", 2.2) - 6.0).abs() < 0.5 && (value(&r, "track:A1", "eq3_freq", 2.2) - 1200.0).abs() < 60.0);
    r.sh.s.app.engine.doc.undo();
    assert_eq!(r.seq(), before, "one step");
    // the knob of the strip itself, as it reports what a hand does
    {
        r.sh.s.begin_frame();
        let Rig { sh, h, .. } = &mut r;
        let track = Obj::Track(sh.s.seq().unwrap().audio[0].id);
        for (t, v, phase) in [(1.0, 0.0f32, Some(Begin)), (2.0, 70.0, Some(Change)), (3.0, 70.0, Some(End)), (5.0, 0.0, None)] {
            h.step(0.1, &mut |ui: &mut Ui| {
                let s = &mut sh.s;
                s.toggles.automation = true;
                (s.f.playing, s.f.t) = (phase.is_some(), Time::from_secs(t));
                pn_views::audio::lanes::frame(s, ui);
                if let Some(phase) = phase {
                    let mut p = pn_views::params::Params::of(s, std::slice::from_ref(&track), true, |d| d.id == "pan").unwrap();
                    p.push("pan", pn_ui::prelude::ParamAct::Set { v: [v, 0.0, 0.0, 0.0], comps: 1, delta: None, phase });
                    p.apply(ui, s);
                }
            });
        }
        sh.s.begin_frame();
    }
    assert!((value(&r, "track:A1", "pan", 2.6) - 70.0).abs() < 1.0 && value(&r, "track:A1", "pan", 4.5).abs() < 1.0, "touched: {} and {}", value(&r, "track:A1", "pan", 2.6), value(&r, "track:A1", "pan", 4.5));
    r.sh.s.app.engine.doc.undo();
    assert_eq!(r.seq(), before, "one step");
    // in read mode, and when it does not play, a control is set and nothing is written
    set_mode(&mut r, "read");
    pass(&mut r, "track:A1", &[(1.0, json!({"pan": 10.0}), Begin), (2.0, json!({"pan": 30.0}), Change), (2.5, json!({"pan": 30.0}), End)], 4.0);
    assert!(!r.seq().audio[0].audio.animated("pan") && (value(&r, "track:A1", "pan", 0.1) - 30.0).abs() < 0.1, "read: {}", value(&r, "track:A1", "pan", 0.1));
    r.sh.s.app.engine.doc.undo();
    // it does not play: the same in touch mode, and nothing is written
    set_mode(&mut r, "touch");
    {
        r.sh.s.begin_frame();
        let Rig { sh, h, .. } = &mut r;
        for (v, phase) in [(0.0f32, Begin), (4.0, Change), (4.0, End)] {
            h.step(0.1, &mut |ui: &mut Ui| {
                let s = &mut sh.s;
                s.toggles.automation = true;
                s.f.playing = false;
                s.f.t = Time::from_secs(1.0);
                s.set(ui, phase, "EQ", "param_set", json!({"target": "track:A1", "values": {"eq2_gain": v}}));
            });
        }
        sh.s.begin_frame();
    }
    assert!(!r.seq().audio[0].audio.animated("eq2_gain") && (value(&r, "track:A1", "eq2_gain", 7.0) - 4.0).abs() < 0.01, "standing still: {}", value(&r, "track:A1", "eq2_gain", 7.0));
    r.sh.s.app.engine.doc.undo();
    // over automation that is there already: what latches holds its value until playback stops, in front of the old keys too; behind the stop the old curve goes on
    r.call("audio_automation", json!({"op": "write", "target": "track:A1", "param": "pan", "points": [[0, -40], [5, -40], [20, 40]]}));
    set_mode(&mut r, "latch");
    let old = r.seq();
    {
        r.sh.s.begin_frame();
        let Rig { sh, h, .. } = &mut r;
        let mut step = |t: f64, v: f32, phase: Option<EditPhase>, playing: bool| {
            h.step(0.1, &mut |ui: &mut Ui| {
                let s = &mut sh.s;
                s.toggles.automation = true;
                s.f.playing = playing;
                s.f.t = Time::from_secs(t);
                if let Some(p) = phase {
                    pn_views::audio::lanes::frame(s, ui);
                    s.set(ui, p, "Pan", "param_set", json!({"target": "track:A1", "values": {"pan": v}}));
                } else {
                    pn_views::audio::lanes::frame(s, ui);
                }
            });
        };
        for (t, v, p) in [(1.0, -40.0, Begin), (2.0, 50.0, Change), (3.0, 50.0, End)] {
            step(t, v, Some(p), true);
        }
        // while it plays on: held, over the old keys
        step(5.0, 0.0, None, true);
        sh.s.begin_frame();
    }
    assert!((value(&r, "track:A1", "pan", 8.0) - 50.0).abs() < 1.0, "held until it stops: {}", value(&r, "track:A1", "pan", 8.0));
    {
        let Rig { sh, h, .. } = &mut r;
        h.step(0.1, &mut |ui: &mut Ui| {
            let s = &mut sh.s;
            s.f.t = Time::from_secs(6.0);
            s.f.playing = false;
            pn_views::audio::lanes::frame(s, ui);
        });
        sh.s.begin_frame();
    }
    assert!((value(&r, "track:A1", "pan", 5.5) - 50.0).abs() < 1.0 && (value(&r, "track:A1", "pan", 9.0) - value_of(&old, 9.0)).abs() < 1.5, "behind the stop: {}", value(&r, "track:A1", "pan", 9.0));
    r.sh.s.app.engine.doc.undo();
    assert_eq!(r.seq(), old, "one step");
    // escape takes the pass away
    set_mode(&mut r, "touch");
    let before = r.seq();
    {
        r.sh.s.begin_frame();
        let Rig { sh, h, .. } = &mut r;
        for (t, v, phase) in [(1.0, 0.0f32, Begin), (2.0, 50.0, Change), (2.1, 50.0, Cancel)] {
            h.step(0.1, &mut |ui: &mut Ui| {
                let s = &mut sh.s;
                s.toggles.automation = true;
                s.f.playing = true;
                s.f.t = Time::from_secs(t);
                s.set(ui, phase, "Pan", "param_set", json!({"target": "track:A1", "values": {"pan": v}}));
            });
        }
        sh.s.f.playing = false;
        sh.s.begin_frame();
    }
    assert_eq!(r.seq(), before, "escape");
}
/// The button of a strip writes the mute while it plays in a writing mode, as steps that go on until it stops; otherwise it presses the button.
#[test]
fn the_mute_button_writes_automation() {
    let mut r = Rig::new("mute", Page::Audio, 1600.0, 1000.0, &[("tone", vec![0.1; SR as usize * 20])]);
    r.call("audio_automation", json!({"op": "mode", "targets": ["track:A1"], "mode": "touch"}));
    let on = |r: &Rig, t: f64| r.seq().audio[0].audio.float(schemas::track_audio(), "mute", Time::from_secs(t)) > 0.5;
    let press = |r: &mut Rig, t: f64, v: f32| {
        let Rig { sh, h, .. } = r;
        sh.s.begin_frame();
        h.step(0.1, &mut |ui: &mut Ui| {
            let s = &mut sh.s;
            s.toggles.automation = true;
            s.f.playing = true;
            s.f.t = Time::from_secs(t);
            let mut w = std::mem::take(&mut s.audio.writer);
            w.tap(s, ui, "track:A1", "mute", v, pn_views::audio::Mode::Touch, "Mute");
            s.audio.writer = w;
        });
    };
    press(&mut r, 2.0, 1.0);
    press(&mut r, 4.0, 0.0);
    press(&mut r, 6.0, 1.0);
    let Rig { sh, h, .. } = &mut r;
    h.step(0.1, &mut |ui: &mut Ui| {
        let s = &mut sh.s;
        s.f.t = Time::from_secs(8.0);
        s.f.playing = false;
        pn_views::audio::lanes::frame(s, ui);
    });
    for (t, want) in [(1.9, false), (2.1, true), (3.9, true), (4.1, false), (5.9, false), (6.1, true), (7.9, true)] {
        assert_eq!(on(&r, t), want, "at {t}");
    }
    assert!(!r.seq().audio[0].muted, "the button of the strip is not pressed");
}
/// sub-link-convert in the window: subtitles are linked to the clips under them, unlinked, made titles and back, one step each; what cannot be says why.
#[test]
fn captions_are_linked_and_converted_by_hand() {
    let mut r = Rig::new("convert", Page::Edit, 1800.0, 1200.0, &[("song", song(8))]);
    let run = |r: &mut Rig, id: &str| {
        r.h.ui.run(id);
        r.settle();
    };
    let why = |r: &mut Rig, id: &str| { r.settle(); r.h.ui.cmds.reason(id).map(|x| x.to_string()) };
    assert!(why(&mut r, "subtitle.link").is_some() && why(&mut r, "subtitle.toTitles").is_some() && why(&mut r, "subtitle.fromTitles").is_some());
    for (a, t) in [(0.5, "one two"), (3.0, "three four"), (9.0, "beyond")] {
        r.call("subtitle", json!({"op": "add", "text": t, "at": a, "dur": 1.0}));
    }
    let before = r.seq();
    run(&mut r, "subtitle.link");
    let q = r.seq();
    let links: Vec<Id> = q.subs[0].clips.iter().map(|c| c.link).collect();
    assert!(links[0] != 0 && links[0] == links[1] && links[0] == q.audio[0].clips[0].link && links[2] == 0, "{links:?}");
    assert!(r.sh.s.notices.iter().any(|n| n.text.contains("2 subtitles linked") && n.text.contains('1')), "{:?}", r.sh.s.notices.iter().map(|n| n.text.clone()).collect::<Vec<_>>());
    // only the chosen one
    let second = q.subs[0].clips[1].id;
    r.choose(&[Obj::Clip(second)]);
    run(&mut r, "subtitle.unlink");
    assert_eq!(r.seq().subs[0].clips.iter().map(|c| c.link != 0).collect::<Vec<_>>(), [true, false, false]);
    run(&mut r, "edit.undo");
    run(&mut r, "edit.undo");
    assert_eq!(r.seq(), before, "one step each");
    // a title of one of them, over everything, and back
    r.choose(&[Obj::Clip(second)]);
    run(&mut r, "subtitle.toTitles");
    let q = r.seq();
    assert_eq!((q.subs[0].clips.len(), q.video.len(), q.video.last().unwrap().clips[0].kind, q.video.last().unwrap().clips[0].gen_params.text("text").to_string()), (2, 1, ClipKind::Title, "three four".into()));
    r.choose(&[Obj::Clip(q.video[0].clips[0].id)]);
    assert!(why(&mut r, "subtitle.fromTitles").is_none());
    run(&mut r, "subtitle.fromTitles");
    let q = r.seq();
    assert_eq!((q.subs[0].clips.len(), q.video[0].clips.len()), (3, 0));
    assert_eq!(q.subs[0].clips[1].gen_params.text("text"), "three four");
}
/// aud-checkerboard in the window: by shot, as one step; what cannot be parted says why in the words of the window.
#[test]
fn dialogue_is_parted_by_hand() {
    let mut r = Rig::new("part", Page::Edit, 1800.0, 1200.0, &[("song", song(8))]);
    let said = |r: &Rig| r.sh.s.notices.iter().map(|n| n.text.clone()).collect::<Vec<_>>().join("|");
    r.choose(&[Obj::Clip(30)]);
    for (id, words) in [("by_speaker", "told apart"), ("by_shot", "no cut")] {
        r.run("click process");
        r.run(&format!("click popup/{id}"));
        r.until(id, |r| said(r).to_lowercase().contains(words));
        assert!(!said(&r).contains("op=") && r.seq().audio.len() == 1, "{}", said(&r));
        r.sh.s.notices.clear();
    }
    r.sh.s.app.engine.doc.edit("shots", "", |p| {
        let q = p.active_sequence;
        let of = |id: Id, a: f64, b: f64| Arc::new(Clip { id, media: 7, start: Time::from_secs(a), dur: Time::from_secs(b - a), ..Default::default() });
        p.seq_mut(q)?.video.push(Arc::new(Track { id: 900, kind: TrackKind::Video, clips: vec![of(901, 0.0, 2.0), of(902, 2.0, 5.0), of(903, 5.0, 8.0)], ..Default::default() }));
        Ok(())
    }).unwrap();
    r.settle();
    let before = r.seq();
    r.choose(&[Obj::Clip(30)]);
    r.run("click process");
    r.run("click popup/by_shot");
    r.until("parted", |r| r.seq().audio.len() == 2);
    let q = r.seq();
    assert_eq!(q.audio.iter().map(|t| t.clips.len()).collect::<Vec<_>>(), [2, 1]);
    let near = |t: Time, s: f64| (t.secs() - s).abs() < 0.011;
    assert!(near(q.audio[1].clips[0].start, 2.0) && near(q.audio[1].clips[0].end(), 5.0) && near(q.audio[0].clips[1].start, 5.0));
    r.run("key cmd+z");
    assert_eq!(r.seq(), before, "one step");
}
