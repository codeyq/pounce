//! Windows of Audio Units, as the window of Pounce hears of them: a gesture is one step, what comes alone is one too, automation is written where that is on,
//! what is no parameter is kept, and what ends is said. (What a helper says is put in its place: no window and no helper is opened here.)
use pn_audio::au::control::{Said, Say};
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;

const FX: Id = 900;
struct Rig {
    sh: Shell,
    h: Headless,
    _home: pn_base::Home,
}
impl Rig {
    fn new() -> Rig {
        pn_views::strings::register();
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        // a unit that was looked at before
        let param = |id: u32, name: &str, min: f32, max: f32, choices: &[&str]| json!({"id": id, "name": name, "unit": "", "min": min, "max": max, "def": min.max(0.0), "value": min.max(0.0), "choices": choices, "toggle": false, "writable": true});
        let known = json!([{"component": {"id": "aufx:knob:test", "name": "Knob", "maker": "test", "version": 1, "v3": false, "sandbox_safe": true},
            "params": [param(3, "Gain", -60.0, 12.0, &[]), param(5, "Shape", 2.0, 4.0, &["sine", "square", "saw"])]}]);
        std::fs::create_dir_all(support_dir()).unwrap();
        std::fs::write(support_dir().join("audio-units.json"), known.to_string()).unwrap();
        pn_audio::au::load_known();
        let mut p = Project { next_id: 1000, ..Default::default() };
        let e = Effect::new(FX, "au:aufx:knob:test");
        let t = Track { id: 20, kind: TrackKind::Audio, afx: vec![e], ..Default::default() };
        let q = Sequence { name: "T".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), audio: vec![Arc::new(t)], ..Default::default() };
        p.active_sequence = p.add_sequence(q);
        let e = Engine::with(Document::new(p));
        e.sound.set_silent();
        let mut r = Rig { sh: Shell::new(App::new(e)), h: Headless::new(1600.0, 1000.0, 1.0), _home };
        r.sh.s.page = Page::Audio;
        r.step();
        r
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        sh.s.begin_frame();
        h.step(0.05, &mut |ui: &mut Ui| pn_views::audio::units::frame(&mut sh.s, ui));
    }
    fn say(&mut self, v: &[Say]) {
        self.sh.s.audio.units.inject = v.iter().map(|s| Said { effect: FX, kind: "au:aufx:knob:test".into(), say: s.clone() }).collect();
        self.step();
    }
    fn seq(&self) -> SequenceRef {
        self.sh.s.app.engine.doc.snapshot().active().unwrap().clone()
    }
    fn p(&self, id: &str) -> f32 {
        self.seq().audio[0].afx[0].params.float(schemas::audio_fx("au:aufx:knob:test").unwrap(), id, Time::ZERO)
    }
    fn steps(&self) -> usize {
        self.sh.s.app.engine.doc.position().0
    }
    fn call(&self, tool: &str, a: Value) {
        self.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a).unwrap();
    }
}
#[test]
fn what_is_turned_in_a_window_is_one_step_a_gesture() {
    use Say::*;
    let mut r = Rig::new();
    r.say(&[Shown(true)]);
    let n = r.steps();
    r.say(&[Begin(3), Value(3, -1.0)]);
    r.say(&[Value(3, -2.0), Value(3, -4.0)]);
    assert_eq!((r.p("p3"), r.steps()), (-4.0, n + 1), "heard while the hand moves");
    r.say(&[Value(3, -6.0), End(3)]);
    r.say(&[Begin(3), Value(3, -7.0), Value(3, -12.0), End(3)]);
    assert_eq!((r.p("p3"), r.steps()), (-12.0, n + 2));
    assert_eq!(r.sh.s.audio.units.told, [], "it knows what was turned in it");
    r.call("history", json!({"op": "undo"}));
    assert_eq!(r.p("p3"), -6.0);
    // what another hand does is told to the window, once
    r.step();
    assert_eq!(r.sh.s.audio.units.told, [(FX, 3, -6.0)]);
    r.step();
    assert_eq!(r.sh.s.audio.units.told, []);
    r.call("history", json!({"op": "undo"}));
    assert_eq!(r.p("p3"), 0.0);
    // a hand that only touches changes nothing
    r.say(&[Begin(3), End(3)]);
    assert_eq!(r.steps(), n);
    // without a gesture: what follows closely is one step
    r.say(&[Value(3, -3.0)]);
    r.say(&[Value(3, -5.0)]);
    std::thread::sleep(std::time::Duration::from_millis(600));
    r.step();
    r.say(&[Value(3, -9.0)]);
    std::thread::sleep(std::time::Duration::from_millis(600));
    r.step();
    assert_eq!((r.p("p3"), r.steps()), (-9.0, n + 2));
    r.call("history", json!({"op": "undo"}));
    assert_eq!(r.p("p3"), -5.0);
    // a choice, whose numbers begin at another one
    r.say(&[Begin(5), Value(5, 4.0), End(5)]);
    assert_eq!(r.p("p5"), 2.0, "saw");
    // two knobs: the one that was held is let go
    let n = r.steps();
    r.say(&[Begin(3), Value(3, 1.0), Begin(5), Value(5, 2.0), End(5), End(3)]);
    assert_eq!((r.p("p3"), r.p("p5"), r.steps()), (1.0, 0.0, n + 2));
    // what the project does not know, and what is another effect, changes nothing
    let was = r.seq();
    r.say(&[Begin(99), Value(99, 1.0), End(99)]);
    r.sh.s.audio.units.inject = vec![Said { effect: 12345, kind: "au:x".into(), say: Value(3, 5.0) }];
    r.step();
    assert_eq!(r.seq(), was);
}
#[test]
fn turning_in_a_window_writes_automation() {
    use Say::*;
    let mut r = Rig::new();
    r.call("audio_automation", json!({"op": "mode", "targets": ["track:A1"], "mode": "touch"}));
    let n = r.steps();
    let at = |r: &mut Rig, t: f64, playing: bool, v: &[Say]| {
        r.sh.s.audio.units.inject = v.iter().map(|s| Said { effect: FX, kind: "au:aufx:knob:test".into(), say: s.clone() }).collect();
        let Rig { sh, h, .. } = r;
        h.step(0.05, &mut |ui: &mut Ui| {
            let s = &mut sh.s;
            s.toggles.automation = true;
            (s.f.playing, s.f.t) = (playing, Time::from_secs(t));
            pn_views::audio::frame(s, ui);
        });
    };
    r.sh.s.begin_frame();
    at(&mut r, 1.0, true, &[Begin(3), Value(3, 0.0)]);
    at(&mut r, 2.0, true, &[Value(3, -10.0)]);
    at(&mut r, 3.0, true, &[Value(3, -10.0), End(3)]);
    at(&mut r, 4.0, false, &[]);
    r.sh.s.begin_frame();
    let q = r.seq();
    let v = |t: f64| q.audio[0].afx[0].params.float(schemas::audio_fx("au:aufx:knob:test").unwrap(), "p3", Time::from_secs(t));
    assert!(q.audio[0].afx[0].params.keys("p3").is_some() && (v(1.5) + 5.0).abs() < 0.6 && (v(2.5) + 10.0).abs() < 0.2 && v(0.5).abs() < 0.2, "{} {} {}", v(0.5), v(1.5), v(2.5));
    assert_eq!(r.steps(), n + 1, "one step");
}
#[test]
fn what_is_no_parameter_is_kept_and_what_ends_is_said() {
    use Say::*;
    let mut r = Rig::new();
    r.say(&[Shown(true)]);
    let n = r.steps();
    r.say(&[Closed(Some(vec![1, 2, 3]))]);
    assert_eq!((r.seq().audio[0].afx[0].params.text("state").to_string(), r.steps()), (base64_encode(&[1, 2, 3]), n + 1));
    r.call("history", json!({"op": "undo"}));
    assert_eq!(r.seq().audio[0].afx[0].params.text("state"), "");
    r.say(&[Shown(true), Closed(None)]);
    assert_eq!(r.steps(), n, "nothing else was changed: no step");
    // a plug-in that ends says so, one that goes with its effect does not; a hand that was turning is let go
    let told = |r: &Rig| r.sh.s.notices.iter().filter(|x| x.text.contains("Knob")).count();
    r.say(&[Shown(true), Begin(3), Value(3, -2.0), Gone]);
    assert_eq!((told(&r), r.p("p3"), r.steps()), (1, -2.0, n + 1));
    r.say(&[Shown(true)]);
    r.call("fx", json!({"op": "remove", "fx": format!("fx:{FX}")}));
    r.say(&[Gone]);
    assert_eq!(told(&r), 1);
    // and the command for it is where an Audio Unit is selected
    r.call("history", json!({"op": "undo"}));
    r.sh.s.sub.clear();
    r.step();
    assert!(pn_views::audio::units::chosen(&r.sh.s).is_none());
    r.sh.s.sub.set(vec![Obj::Fx(0, FX)]);
    r.step();
    assert_eq!(pn_views::audio::units::chosen(&r.sh.s), Some(FX));
    // keep is a command of its own, and refuses what is none
    for (a, words) in [(json!({"op": "keep", "fx": format!("fx:{FX}"), "state": "%%%"}), "base64"), (json!({"op": "window", "fx": "fx:77777"}), "fx:77777")] {
        let e = r.sh.s.app.call(&Ctx::none(), "audio_units", a).err().unwrap().to_string();
        assert!(e.contains(words), "{e}");
    }
}
