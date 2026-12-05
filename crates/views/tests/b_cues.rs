//! media-ltc and aud-adr in the window: Media › Analyse › Timecode from LTC gives a recording the start timecode that its sound carries and says
//! what it read; the popover of a marker makes it a cue of ADR and names who speaks it; Audio › Record cue records the cue at the playhead on the
//! armed tracks; Subtitle › Cues from subtitles makes cues of the lines. Each is one step of undo. aud-ambisonics: the Inspector says what a file of
//! four channels is (Audio › Sound field), and Audio › Write sound fields as AmbiX… writes the field mix where the save panel says.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Role, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const SR: u32 = 48000;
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
    /// A timeline of 25 frames a second with a track of pictures, one of sound and none of subtitles.
    fn new(name: &str) -> Rig {
        pn_views::strings::register();
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let dir = std::env::temp_dir().join(format!("pn-b-cues-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Project { next_id: 1000, ..Default::default() };
        p.path = dir.join("c.pounce").to_string_lossy().into_owned();
        let v = Arc::new(Track { id: 10, kind: TrackKind::Video, ..Default::default() });
        let a = Arc::new(Track { id: 20, kind: TrackKind::Audio, ..Default::default() });
        let q = Sequence {
            name: "T".into(),
            width: 1920,
            height: 1080,
            rate: FrameRate::new(25, 1),
            video: vec![v],
            audio: vec![a],
            ..Default::default()
        };
        p.active_sequence = p.add_sequence(q);
        let e = Engine::with(Document::new(p));
        e.sound.set_silent();
        let mut h = Headless::new(1600.0, 1000.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(App::new(e)), h, dir, _home };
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
            assert!(t.elapsed().as_secs() < 90, "{what}\nsaid: {:?}\n{}", self.said(), self.h.dump());
            self.settle();
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    fn p(&self) -> ProjectRef {
        self.sh.s.app.engine.doc.snapshot()
    }
    fn seq(&self) -> SequenceRef {
        self.p().active().unwrap().clone()
    }
    fn said(&self) -> Vec<String> {
        self.sh.s.notices.iter().map(|n| n.text.clone()).collect()
    }
    fn choose(&mut self, v: &[Obj]) {
        self.sh.s.sel.set(v.to_vec());
        self.sh.s.sel.lead = v.last().cloned();
        self.sh.s.held = true;
        self.settle();
    }
    fn undo(&mut self) {
        self.call("history", json!({"op": "undo"}));
    }
}

/// An id as an answer gives it: a number, or "marker:12".
fn id_of(v: &Value) -> Id {
    v.as_u64()
        .map(|n| n as Id)
        .unwrap_or_else(|| v.as_str().and_then(|t| t.rsplit(':').next()?.parse().ok()).unwrap_or_else(|| panic!("no id: {v}")))
}
/// Two channels: a tone on the first, LTC of 25 frames from 10:00:00:00 on the second, half a second without code from 1.5 s on.
fn ltc_file(dir: &std::path::Path) -> PathBuf {
    let rate = FrameRate::new(25, 1);
    let first = rate.parse_timecode("10:00:00:00").unwrap().0;
    let n = 4 * SR as usize;
    let mut code = vec![0f32; n];
    pn_audio::ltc::Writer::new(rate, false, SR, first).fill(&mut code);
    code[(1.5 * SR as f64) as usize..2 * SR as usize].iter_mut().for_each(|v| *v = 0.0);
    let x: Vec<f32> =
        code.iter().enumerate().flat_map(|(k, c)| [0.2 * (k as f32 * 440.0 * std::f32::consts::TAU / SR as f32).sin(), *c]).collect();
    let p = dir.join("sound.wav");
    pn_audio::offline::write_wav(&p, SR, 2, 24, &x).unwrap();
    p
}

#[test]
fn timecode_from_ltc_is_read_in_the_window() {
    let mut r = Rig::new("ltc");
    let f = ltc_file(&r.dir);
    let m = r.call("media_import", json!({"paths": [f]}))["imported"][0]["id"]
        .as_str()
        .unwrap()
        .trim_start_matches("media:")
        .parse::<Id>()
        .unwrap();
    let start = |r: &Rig| r.p().media[&m].info.start_tc;
    let was = start(&r);
    // nothing chosen: it says why it cannot
    r.choose(&[]);
    assert_eq!(r.h.ui.cmds.reason("media.ltc"), Some("No media with sound is selected"));
    r.choose(&[Obj::Media(m)]);
    assert_eq!(r.h.ui.cmds.reason("media.ltc"), None);
    r.run("command media.ltc");
    r.until("the timecode is read", |r| start(r) != was);
    let tc = r.p().media[&m].tc_rate().unwrap().timecode(start(&r).unwrap(), false);
    assert_eq!(tc, "10:00:00:00");
    r.until("it is said", |r| r.said().iter().any(|t| t.contains("timecode 10:00:00:00 from LTC on channel 2")));
    let text = r.said().into_iter().find(|t| t.contains("from LTC")).unwrap();
    assert!(text.contains("places where it could not be read or jumps"), "the half second without code is told: {text}");
    // one step back
    r.undo();
    assert_eq!(start(&r), was);
}

#[test]
fn the_popover_of_a_marker_makes_it_a_cue_and_names_who_speaks() {
    let mut r = Rig::new("pop");
    let id = id_of(&r.call("marker", json!({"op": "add", "at": "2s", "dur": "1s", "name": "7", "note": "Not now."}))["id"]);
    let cue = |r: &Rig| r.seq().markers.iter().find(|m| m.id == id).unwrap().cue.clone();
    assert_eq!(cue(&r), None);
    // a double-click on it, as a person does it: two presses at one place (the first one puts the playhead on it)
    let m = r.h.tree().nodes.iter().find(|n| n.path.ends_with(&format!("ruler/marker.{id}"))).map(|n| n.path.clone()).expect("the marker is on the ruler");
    r.run(&format!("dblclick {m}"));
    let toggle =
        r.h.tree().nodes.iter().find(|n| n.path.ends_with("/cue")).unwrap_or_else(|| panic!("no toggle\n{}", r.h.dump())).path.clone();
    r.run(&format!("click {toggle}"));
    assert_eq!(cue(&r), Some(Cue::default()), "a cue, nobody speaks it yet");
    let field =
        r.h.tree()
            .nodes
            .iter()
            .find(|n| n.path.ends_with("/character"))
            .unwrap_or_else(|| panic!("no character\n{}", r.h.dump()))
            .path
            .clone();
    r.run(&format!("set {field} BEN"));
    assert_eq!(cue(&r).map(|c| c.character), Some("BEN".to_string()));
    // listed as a cue
    let l = r.call("audio_record", json!({"op": "cues"}));
    assert_eq!(
        (l["cues"][0]["number"].as_str(), l["cues"][0]["character"].as_str(), l["cues"][0]["line"].as_str()),
        (Some("7"), Some("BEN"), Some("Not now.")),
        "{l}"
    );
    // each a step
    r.undo();
    assert_eq!(cue(&r), Some(Cue::default()));
    r.undo();
    assert_eq!(cue(&r), None);
}

#[test]
fn record_cue_records_the_cue_at_the_playhead() {
    let mut r = Rig::new("rec");
    let id = id_of(
        &r.call(
            "marker",
            json!({"op": "add", "at": "4s", "dur": "1s", "name": "4", "note": "Not now.", "role": "cue", "character": "BEN"}),
        )["id"],
    );
    let fake = pn_audio::record::Fake::new(1, 48000.0);
    r.sh.s.app.engine.voice.set_fake(Some(fake.clone()));
    // nothing armed, then a playhead after the cue: each says why
    r.sh.s.playback().seek(Time::from_secs(6.0), false);
    r.settle();
    assert_eq!(r.h.ui.cmds.reason("audio.recordCue"), Some("No cue of ADR at the playhead or after it"));
    r.sh.s.playback().seek(Time::from_secs(1.0), false);
    r.call("audio_record", json!({"op": "arm", "track": "A1"}));
    assert_eq!(r.h.ui.cmds.reason("audio.recordCue"), None);
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let feeder = {
        let (f, st) = (fake.clone(), stop.clone());
        std::thread::spawn(move || {
            let (t0, mut sent) = (Instant::now(), 0usize);
            // (it ends by itself after a minute)
            while !st.load(std::sync::atomic::Ordering::Acquire) && t0.elapsed() < Duration::from_secs(60) {
                let due = (t0.elapsed().as_secs_f64() * 48000.0) as usize;
                while sent + 480 <= due {
                    f.push(&[0.05; 480], pn_audio::record::Recorder::now());
                    sent += 480;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        })
    };
    r.run("command audio.recordCue");
    let takes = |r: &mut Rig| r.call("audio_record", json!({"op": "cues"}))["cues"][0]["takes"].as_array().cloned().unwrap_or_default();
    let t0 = Instant::now();
    while takes(&mut r).is_empty() && t0.elapsed() < Duration::from_secs(60) {
        r.settle();
        std::thread::sleep(Duration::from_millis(20));
    }
    stop.store(true, std::sync::atomic::Ordering::Release);
    feeder.join().unwrap();
    let t = takes(&mut r);
    assert_eq!(t.len(), 1, "one take of the cue {id}: {t:?}\nsaid {:?}", r.said());
    let name = t[0]["name"].as_str().unwrap();
    assert!(name.contains("BEN") && name.contains('4'), "named after who speaks and the cue: {name}");
    // the take lies over the cue on the armed track
    let q = r.seq();
    let c = q.audio[0]
        .clips
        .iter()
        .find(|c| Some(format!("media:{}", c.media)) == t[0]["media"].as_str().map(str::to_string))
        .expect("the take is on A1");
    assert_eq!((c.start, c.end()), (Time::from_secs(4.0), Time::from_secs(5.0)), "over the range of the cue");
}

#[test]
fn cues_are_made_of_subtitles_in_the_window() {
    let mut r = Rig::new("subs");
    assert!(r.h.ui.cmds.reason("subtitle.cues").is_some(), "no subtitles: it says why");
    r.call("subtitle", json!({"op": "add_many", "items": [{"start": "1s", "end": "3s", "text": "ANNA: Where were you?"}, {"start": "5s", "end": "6s", "text": "Out."}]}));
    assert_eq!(r.h.ui.cmds.reason("subtitle.cues"), None);
    r.run("command subtitle.cues");
    let cues: Vec<(String, String, String)> =
        r.seq().markers.iter().filter_map(|m| m.cue.as_ref().map(|c| (m.name.clone(), c.character.clone(), m.note.clone()))).collect();
    assert_eq!(cues, [("1".into(), "ANNA".into(), "Where were you?".into()), ("2".into(), String::new(), "Out.".into())]);
    assert!(r.said().iter().any(|t| t == "2 cues of ADR made of subtitles"), "{:?}", r.said());
    // again: nothing twice
    r.run("command subtitle.cues");
    assert_eq!(r.seq().markers.iter().filter(|m| m.cue.is_some()).count(), 2);
    // one step
    r.undo();
    assert_eq!(r.seq().markers.iter().filter(|m| m.cue.is_some()).count(), 0);
}

#[test]
fn a_file_is_made_a_sound_field_and_the_fields_are_written_from_the_window() {
    let mut r = Rig::new("field");
    // first order, a source to the left, in a WAV that says nothing of its channels
    let mut n = pn_audio::dsp::math::Rng(5);
    let x: Vec<f32> = (0..SR as usize)
        .flat_map(|_| {
            let v = n.gauss() * 0.1;
            [v, v, 0.0, 0.0]
        })
        .collect();
    let f = r.dir.join("field.wav");
    pn_audio::offline::write_wav(&f, SR, 4, 32, &x).unwrap();
    let m = r.call("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
    let id: Id = m.trim_start_matches("media:").parse().unwrap();
    r.call("place", json!({"source": {"media": m}, "mode": "overwrite", "at": 0, "audio_track": "A1"}));
    assert_eq!(
        r.h.ui.cmds.reason("audio.fieldAmbix"),
        Some("No recording of a sound field is on the timeline; the Inspector of a medium says what it is (Audio › Sound field)")
    );
    // the inspector of the medium has the choice
    r.choose(&[Obj::Media(id)]);
    assert!(r.h.tree().nodes.iter().any(|n| n.label == "Sound field"), "no Sound field in the inspector\n{}", r.h.dump());
    r.call("media_set", json!({"op": "set", "ids": [m], "values": {"sound_field": "ambix"}}));
    assert_eq!(r.h.ui.cmds.reason("audio.fieldAmbix"), None);
    let out = r.dir.join("mix.caf");
    r.h.platform().save_answers.push_back(Some(out.clone()));
    r.run("command audio.fieldAmbix");
    r.until("the field is written", |r| out.exists() && pn_media::probe(&out).is_ok_and(|i| i.duration.0 > 0));
    let i = pn_media::probe(&out).unwrap();
    assert_eq!((i.audio[0].layout.as_str(), i.audio[0].channels), ("ambisonic 3", 16));
}

/// The Inspector of a clip of sound has the section Sound Field with a switch: closed and off until it is wanted; on, the clip is where Direction says, whose dial
/// stands where it is heard (to the left for 90 degrees). One step of undo each. The fields can be written then, and a bus can be one.
#[test]
fn a_clip_is_put_into_a_sound_field_in_the_inspector() {
    let mut r = Rig::new("placed");
    let f = r.dir.join("step.wav");
    pn_audio::offline::write_wav(&f, SR, 1, 32, &vec![0.1; SR as usize]).unwrap();
    let m = r.call("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
    r.call("place", json!({"source": {"media": m}, "mode": "overwrite", "at": 0, "audio_track": "A1"}));
    let c = r.seq().audio[0].clips[0].id;
    let on = |r: &Rig| r.seq().clip(c).unwrap().audio.b(schemas::clip_audio(), schemas::ca::FIELD_ON, Time::ZERO);
    let way = |r: &Rig| r.seq().clip(c).unwrap().audio.float(schemas::clip_audio(), "field_azimuth", Time::ZERO);
    r.choose(&[Obj::Clip(c)]);
    let head = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.role == Role::Group && n.addr == format!("clip:{c}.field")).map(|n| n.path.clone());
    let h = head(&r).unwrap_or_else(|| panic!("no section\n{}", r.h.dump()));
    let row = |r: &Rig, label: &str| r.h.tree().nodes.iter().any(|n| n.path.contains("clip∕field") && n.label == label);
    assert!(!on(&r) && !row(&r, "Direction"), "off and closed at first");
    let reveal = |r: &mut Rig, what: &dyn Fn(&Rig) -> bool| {
        for _ in 0..20 {
            if what(r) {
                return;
            }
            r.run("scroll edit/inspector/body/scroll 0 -60");
        }
        panic!("not to be seen\n{}", r.h.dump())
    };
    reveal(&mut r, &|r| r.h.tree().nodes.iter().any(|n| n.path == format!("{h}/enable") && !n.visible.is_empty()));
    r.run(&format!("click {h}/enable"));
    assert!(on(&r));
    for label in ["Direction", "Height", "Spread angle"] {
        assert!(row(&r, label), "{label}\n{}", r.h.dump());
    }
    assert!(!row(&r, "Turn") && !row(&r, "In the Sound Field"), "that is of recordings, and the switch is in the head");
    assert_eq!(r.h.ui.cmds.reason("audio.fieldAmbix"), None);
    let why = "In a sound field its direction says where it is";
    assert!(r.h.tree().nodes.iter().any(|n| n.path.contains("clip∕volume/pan") && n.reason == why), "its pan says nothing then\n{}", r.h.dump());
    reveal(&mut r, &|r| r.h.tree().nodes.iter().any(|n| n.path.contains("field_spread") && !n.visible.is_empty()));
    // the dial: from ahead a quarter round to the left
    let dial = r.h.tree().nodes.iter().find(|n| n.path.contains("field_azimuth") && n.role == Role::Knob).map(|n| n.rect).unwrap_or_else(|| panic!("{}", r.h.dump()));
    let (x, y) = (dial.x + dial.w * 0.5, dial.y + dial.h * 0.5);
    let round: String = (0..=9).map(|k| f32::to_radians(10.0 * k as f32).sin_cos()).map(|(s, c)| format!("mouse {} {}\n", x - 7.0 * s, y - 7.0 * c)).collect();
    r.run(&format!("mouse {x} {}\ndown {x} {}\n{round}up {} {y}\nwait 0.1", y - 7.0, y - 7.0, x - 7.0));
    assert!((50.0..95.0).contains(&way(&r)), "{}: a quarter less what a drag needs to begin", way(&r));
    r.undo();
    assert_eq!(way(&r), 0.0);
    r.undo();
    assert!(!on(&r));
    // a bus that is a field
    let b = r.call("audio_bus", json!({"op": "add", "format": "ambisonic"}))["bus"].as_str().unwrap().to_string();
    r.choose(&[Obj::Bus(b.trim_start_matches("bus:").parse().unwrap())]);
    assert!(r.h.tree().nodes.iter().any(|n| n.label.contains("Sound field") || n.value.contains("Sound field")), "{}", r.h.dump());
}
