//! aud-chase and aud-adr in the window: Play › Timecode sync… sets chasing and sending of time code in a popover of the bottom bar, whose light says what
//! holds; the strip of an armed track has the sampler of foley (which key plays which sound, the device, on and off). Devices are virtual ones of
//! CoreMIDI whose names begin with "Pounce MIDI test"; no other device, MIDI or HID, is opened (the bottom bar names those that are), nothing is heard.
use pn_audio::device::host_time_ns;
use pn_audio::device::midi::Virtual;
use pn_audio::mtc;
use pn_base::*;
use pn_commands::control::osc;
use pn_commands::doors::Door;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const PREFIX: &str = "Pounce MIDI test";
fn ours(n: &str) -> bool {
    n.starts_with(PREFIX)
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
    /// A minute of 25 frames a second from 01:00:00:00, a track of pictures and one of sound; MIDI devices of the tests switched on as the person does.
    fn new(name: &str) -> Rig {
        Rig::sized(name, 1600.0, 1000.0)
    }
    /// The same in a window of this size (the strip of a track is long).
    fn sized(name: &str, wide: f32, high: f32) -> Rig {
        pn_views::strings::register();
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let dir = std::env::temp_dir().join(format!("pn-b-midi-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Project { next_id: 1000, ..Default::default() };
        let c = Arc::new(Clip { id: 30, kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND * 60, ..Default::default() });
        let v = Arc::new(Track { id: 10, kind: TrackKind::Video, clips: vec![c], ..Default::default() });
        let a = Arc::new(Track { id: 20, kind: TrackKind::Audio, ..Default::default() });
        let q = Sequence { name: "T".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), start_tc: Time::SECOND * 3600, video: vec![v], audio: vec![a], ..Default::default() };
        p.active_sequence = p.add_sequence(q);
        let e = Engine::with(Document::new(p));
        e.sound.set_silent();
        let app = App::new(e);
        app.doors.set(&[Door::Surfaces]);
        pn_audio::device::midi::name_virtual(PREFIX);
        app.control.follow(&app, &osc::Place::parse(0, "").unwrap(), ours);
        let mut h = Headless::new(wide, high, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app), h, dir, _home };
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..4 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(Duration::from_millis(2));
        }
        h.settle(1.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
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
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let t = Instant::now();
        while !f(self) {
            assert!(t.elapsed().as_secs() < 20, "{what}\n{}", self.h.dump());
            self.settle();
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    /// The path of a widget whose path ends so.
    #[track_caller]
    fn path(&self, end: &str) -> String {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with(end) && !n.visible.is_empty()).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no {end}\n{}", self.h.dump()))
    }
    #[track_caller]
    fn labelled(&self, label: &str) -> String {
        self.h.tree().nodes.iter().find(|n| n.label == label && !n.visible.is_empty()).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no {label}\n{}", self.h.dump()))
    }
    fn value(&self, end: &str) -> Option<String> {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with(end)).map(|n| format!("{} {}", n.label, n.value))
    }
    fn device(&mut self, name: &str) -> Virtual {
        let v = Virtual::new(name, |_| {}).expect("a virtual MIDI device");
        let app = self.sh.s.app.clone();
        self.until("the device is there", move |_| app.control.midi_port().and_then(|w| w.upgrade()).is_some_and(|m| m.devices().iter().any(|d| d.name == name)));
        v
    }
}
fn midi_there() -> bool {
    let ok = Virtual::new(&format!("{PREFIX} probe {}", std::process::id()), |_| {}).is_some();
    if !ok {
        eprintln!("this Mac has no MIDI server: not run");
    }
    ok
}

/// Play › Timecode sync… opens the popover; choosing to send MIDI time code sends it to the device that is there, choosing to chase it from a device
/// follows its code, and the light of the bottom bar says the time that holds; off ends both and the light goes.
#[test]
fn timecode_sync_in_the_window() {
    if !midi_there() {
        return;
    }
    let mut r = Rig::new("tc");
    let name = format!("{PREFIX} window {}", std::process::id());
    let v = r.device(&name);
    assert!(r.h.tree().find("bottom/timecode").is_none(), "no light while nothing runs");
    let said = format!("Control surfaces · {name}");
    r.until("the bottom bar says that this device is open, and no other", |r| r.value("bottom/open").unwrap_or_default().ends_with(&said));
    r.run("command timecode.show");
    let mode = r.path("/mode");
    r.run(&format!("click {mode}"));
    r.run("click popup/generate");
    let app = r.sh.s.app.clone();
    r.until("it sends", |_| app.engine.chase.sent().is_some_and(|s| s.device == name && s.full_frames > 0));
    assert!(r.value("bottom/timecode").is_some(), "the light is there");
    // chase MIDI time code of the device
    let mode = r.path("/mode");
    r.run(&format!("click {mode}"));
    r.run("click popup/chase");
    let source = r.path("/source");
    r.run(&format!("click {source}"));
    r.run("click popup/mtc");
    let seen = app.engine.chase.seen().unwrap_or_else(|| panic!("no chase\n{}", r.h.dump()));
    assert_eq!((seen.source, seen.device.as_str()), (pn_engine::chase::Source::Mtc, name.as_str()));
    // a second and a half of code from 01:00:10:00
    let rate = FrameRate::new(25, 1);
    let first = rate.parse_timecode("01:00:10:00").unwrap().0;
    let start = host_time_ns();
    let mut q = 0i64;
    let mut seen = None;
    while q < 150 {
        let secs = (host_time_ns() - start) as f64 * 1e-9;
        while (q as f64) / 100.0 <= secs && q < 150 {
            let f = first + q / 4;
            v.send(&mtc::quarter_frame(f - f.rem_euclid(2), (f.rem_euclid(2) * 4 + q % 4) as u8, rate, false));
            q += 1;
        }
        r.step();
        // while the code comes
        if q >= 120 && seen.is_none() {
            r.step();
            seen = Some((r.value("bottom/timecode").unwrap_or_default(), r.value("/tc-state").unwrap_or_default(), app.engine.playback.is_playing()));
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let (light, state, playing) = seen.unwrap();
    assert!(light.contains("01:00:11"), "the light says where the code holds: {light}");
    assert!(state.contains("Held at 01:00:11"), "{state}");
    assert!(playing, "the transport follows");
    // off: nothing runs, the light goes with the popover
    let mode = r.path("/mode");
    r.run(&format!("click {mode}"));
    r.run("click popup/off");
    assert!(app.engine.chase.seen().is_none() && app.engine.chase.sent().is_none());
    r.run("key escape");
    r.settle();
    assert!(r.h.tree().find("bottom/timecode").is_none(), "{}", r.h.dump());
    // what an agent starts is seen there as well, without the popover
    r.call("device", json!({"op": "timecode", "mode": "generate", "device": name}));
    assert!(r.value("bottom/timecode").is_some_and(|v| v.contains("MTC")), "{:?}", r.value("bottom/timecode"));
    r.call("device", json!({"op": "timecode", "mode": "off"}));
    assert!(r.h.tree().find("bottom/timecode").is_none());
}

/// The strip of an armed track has the sampler: the chosen sound of the pool gets a key and a group, the keys play while it is on, and what was played
/// while the timeline played is laid on the track; a key is taken away again. Each change of a key is one step.
#[test]
fn the_sampler_in_the_window() {
    let mut r = Rig::sized("sampler", 3000.0, 2800.0);
    let n = 48_000 / 5;
    let x: Vec<f32> = vec![0.3; 2 * n];
    let f = r.dir.join("step.wav");
    pn_audio::offline::write_wav(&f, 48_000, 2, 24, &x).unwrap();
    let m = r.call("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().trim_start_matches("media:").parse::<Id>().unwrap();
    r.call("audio_record", json!({"op": "arm", "tracks": ["A1"]}));
    r.sh.s.click(Obj::Track(20), None);
    r.settle();
    let key = r.path("sampler/key");
    r.run(&format!("set {key} 36"));
    let group = r.path("sampler/group");
    r.run(&format!("click {group}"));
    r.run("click popup/2");
    // the one sound of the pool is chosen
    assert!(r.value("sampler/sound").is_some_and(|v| v.contains("step")), "{:?}", r.value("sampler/sound"));
    let give = r.labelled("Give the sound this key");
    r.run(&format!("click {give}"));
    let p = pn_engine::foley::pads(&r.sh.s.app.engine.doc.snapshot());
    assert_eq!(p.iter().map(|x| (x.media, x.note, x.group)).collect::<Vec<_>>(), [(m, 36, 2)], "{}", r.h.dump());
    assert!(r.value("sampler/pad.36").is_some_and(|v| v.contains("36 · step") && v.contains("group 2")), "{:?}", r.value("sampler/pad.36"));
    // on, a key while it plays, off: laid
    let on = r.path("sampler/on");
    r.run(&format!("click {on}"));
    let app = r.sh.s.app.clone();
    assert!(app.engine.foley.is_on() && app.engine.foley.status().track == 20);
    app.engine.playback.seek(Time::SECOND, false);
    app.engine.playback.play(1.0);
    std::thread::sleep(Duration::from_millis(200));
    app.engine.foley.strike(36, 127, host_time_ns());
    app.engine.playback.pause();
    r.until("laid", |r| r.sh.s.app.engine.doc.snapshot().active().unwrap().audio[0].clips.len() == 1);
    // (a key does not wake the window: the strip asks to be drawn again by itself)
    r.settle();
    r.step();
    assert!(r.h.ui.out.repaint_after.is_some_and(|s| s <= 0.1), "nothing would draw what the next key does: {:?}", r.h.ui.out.repaint_after);
    r.until("it is said", |r| r.value("sampler/played").is_some_and(|v| v.contains("1 played · 1 laid")));
    r.run(&format!("click {on}"));
    assert!(!app.engine.foley.is_on());
    // the key is taken away
    let trash = r.path("sampler/remove.36");
    r.run(&format!("click {trash}"));
    assert!(pn_engine::foley::pads(&r.sh.s.app.engine.doc.snapshot()).is_empty());
    let labels: Vec<String> = app.engine.doc.history().iter().map(|e| e.label.clone()).collect();
    assert_eq!(labels.iter().filter(|l| ["Pad", "Remove pad", "Foley"].contains(&l.as_str())).count(), 3, "{labels:?}");
}
