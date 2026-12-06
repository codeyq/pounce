//! b-mix by command: a plug-in that hears another track is told which one, and why not where that cannot be; the sound of a clip taken apart into dialogue
//! and the rest, in one step, which together are the sound that was there. With the helpers that pn-audio builds (`cargo build -p pn-audio --bins`) and the
//! VST3 plug-in of tools/qa/vst3_plugins.py in target/scratch/vst3/keyed; voices are spoken into a file, never to a loudspeaker.
use pn_audio::{Mixer, RenderOpts};
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Once};

const SQUEEZE: &str = "vst3:50A0C003111122223333444400000001";
const SR: usize = 48000;

fn setup() -> PathBuf {
    static S: Once = Once::new();
    let home = std::env::temp_dir().join(format!("pn-cmd-mix-{}", std::process::id()));
    S.call_once(|| {
        let plugins = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/vst3/keyed/plugins");
        assert!(plugins.join("Squeeze.vst3").is_dir(), "the test plug-ins are not built: python3 -I tools/qa/vst3_plugins.py");
        let exe = std::env::current_exe().unwrap();
        let helper = |name: &str| exe.ancestors().map(|d| d.join(name)).find(|f| f.is_file()).unwrap_or_else(|| panic!("{name} is not built: cargo build -p pn-audio --bins"));
        pn_audio::vst3::set_helper(helper("pounce-vst3-host"), &[]);
        pn_audio::au::set_helper(helper("pounce-au-host"), &[]);
        std::fs::create_dir_all(&home).unwrap();
        // SAFETY: set once, before this binary starts any helper
        unsafe {
            std::env::set_var("POUNCE_VST3_PATH", &plugins);
            std::env::set_var("POUNCE_AU_NO_WINDOWS", "1");
        }
    });
    home
}
struct Rig {
    app: Arc<App>,
    home: PathBuf,
}
impl Rig {
    fn new(tracks: usize) -> Rig {
        let home = setup();
        let mut p = Project { next_id: 100, ..Default::default() };
        let id = p.add_sequence(Sequence { rate: FrameRate::new(25, 1), ..Default::default() });
        p.active_sequence = id;
        let e = Engine::with(Document::new(p));
        e.sound.set_silent();
        let r = Rig { app: App::new(e), home };
        (0..tracks).for_each(|_| drop(r.run("track", json!({"op": "add", "kind": "audio"}))));
        r
    }
    fn call(&self, tool: &str, v: Value) -> Result<Value> {
        self.app.call(&Ctx::none(), tool, v).map(|o| o.json)
    }
    fn run(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}"))
    }
    fn no(&self, tool: &str, v: Value) -> String {
        format!("{:#}", self.call(tool, v.clone()).err().unwrap_or_else(|| panic!("{tool} {v} was done")))
    }
    fn project(&self) -> ProjectRef {
        self.app.engine.project()
    }
    fn seq(&self) -> SequenceRef {
        self.project().active().unwrap().clone()
    }
    /// The main output, as it is rendered: interleaved stereo.
    fn heard(&self, from: usize, n: usize) -> Vec<f32> {
        let mut out = vec![0.0; 2 * n];
        Mixer::new(SR as u32).render(&self.project(), &self.seq(), from as i64, &mut out, &*self.app.engine.sound.assets, &RenderOpts::offline());
        out
    }
    /// A recording of these samples (stereo, 24 bits), on the last track.
    fn clip(&self, name: &str, x: &[f32], at: f64) -> String {
        let f = self.home.join(format!("{name}-{}.wav", x.len()));
        wav24(&f, x);
        let m = self.run("media_import", json!({"paths": [f]}));
        let m = m["imported"][0]["id"].as_str().or(m["existing"][0]["id"].as_str()).unwrap_or_else(|| panic!("{m}")).to_string();
        let c = self.run("place", json!({"source": {"media": m}, "mode": "overwrite", "at": at, "audio_track": "A1"}));
        c["audio"][0].as_str().unwrap_or_else(|| panic!("{c}")).to_string()
    }
}
fn wav24(f: &Path, x: &[f32]) {
    let data: Vec<u8> = x.iter().flat_map(|v| ((v * 8388608.0).round().clamp(-8388608.0, 8388607.0) as i32).to_le_bytes()[..3].to_vec()).collect();
    let mut b = b"RIFF".to_vec();
    b.extend((36 + data.len() as u32).to_le_bytes());
    b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    b.extend((SR as u32).to_le_bytes());
    b.extend((SR as u32 * 6).to_le_bytes());
    b.extend(b"\x06\0\x18\0data");
    b.extend((data.len() as u32).to_le_bytes());
    b.extend(data);
    std::fs::write(f, b).unwrap();
}
fn say(voice: &str, words: &str) -> Option<Vec<f32>> {
    let f = std::env::temp_dir().join(format!("pn-mix-say-{voice}-{}.wav", std::process::id()));
    let run = |more: &[&str]| std::process::Command::new("/usr/bin/say").args(more).args(["--data-format=LEF32@48000", "-o"]).arg(&f).arg(words).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
    let ok = run(&["-v", voice]) || run(&[]);
    let b = std::fs::read(&f).ok().filter(|_| ok);
    let _ = std::fs::remove_file(&f);
    let b = b?;
    let d = b.windows(4).position(|w| w == b"data")? + 8;
    Some(b[d..].as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect())
}
fn most(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).fold(0.0, |m, (a, b)| m.max((a - b).abs()))
}

#[test]
fn a_plug_in_is_told_which_track_it_hears() {
    let r = Rig::new(3);
    r.run("audio_units", json!({"op": "scan"}));
    let s = r.seq();
    let (a1, a2) = (s.audio[0].id, s.audio[1].id);
    let key = |track: usize| r.seq().audio[track].afx.last().and_then(duck::fx_key);
    // with the effect, and afterwards; a track by its name
    let f = r.run("fx", json!({"op": "add", "target": "track:A1", "type": SQUEEZE, "values": {"sidechain": "A2"}}))["fx"][0].as_str().unwrap().to_string();
    assert_eq!(key(0), Some(a2));
    let v = r.run("param_get", json!({"target": f}));
    assert_eq!(v["values"]["sidechain"], "A2", "{v}");
    r.run("param_set", json!({"target": f, "values": {"sidechain": "own"}}));
    assert_eq!(key(0), None);
    r.run("param_set", json!({"target": f, "values": {"sidechain": "A2"}}));
    assert_eq!(key(0), Some(a2));
    r.run("history", json!({"op": "undo"}));
    assert_eq!(key(0), None);
    r.run("history", json!({"op": "redo"}));
    // not itself, nobody who listens to it already, nothing that is no track
    let e = r.no("param_set", json!({"target": f, "values": {"sidechain": "A1"}}));
    assert!(e.contains("its own key"), "{e}");
    let e = r.no("fx", json!({"op": "add", "target": "track:A2", "type": SQUEEZE, "values": {"sidechain": "A1"}}));
    assert!(e.contains("listens to"), "{e}");
    let e = r.no("param_set", json!({"target": f, "values": {"sidechain": "A9"}}));
    assert!(e.contains("not an audio track") && e.contains("own"), "{e}");
    assert_eq!((key(0), r.seq().audio[1].afx.len()), (Some(a2), 0), "nothing was done");
    // over a third one neither
    r.run("fx", json!({"op": "add", "target": "track:A2", "type": SQUEEZE, "values": {"sidechain": "A3"}}));
    let e = r.no("fx", json!({"op": "add", "target": "track:A3", "type": SQUEEZE, "values": {"sidechain": "A1"}}));
    assert!(e.contains("listens to"), "{e}");
    // a clip and the main output hear nobody, a bus does
    let c = r.clip("tone", &vec![0.1; 2 * SR], 0.0);
    for target in [c.as_str(), "master"] {
        let e = r.no("fx", json!({"op": "add", "target": target, "type": SQUEEZE, "domain": "audio", "values": {"sidechain": "A2"}}));
        assert!(e.contains("on a track or on a bus"), "{target}: {e}");
    }
    let b = r.run("audio_bus", json!({"op": "add", "name": "Music"}));
    let b = b["bus"].as_str().unwrap_or("bus:Music").to_string();
    r.run("fx", json!({"op": "add", "target": b, "type": SQUEEZE, "values": {"sidechain": "A2"}}));
    // a copy of the timeline listens to the copy of the track; a track that is listened to is no empty one to clean up
    r.run("timeline", json!({"op": "duplicate"}));
    let p = r.project();
    let other = p.sequences.values().find(|q| q.id != s.id).unwrap();
    assert_eq!(other.audio[0].afx.last().and_then(duck::fx_key), Some(other.audio[1].id));
    assert_eq!(other.buses[0].afx.last().and_then(duck::fx_key), Some(other.audio[1].id));
    assert_ne!(other.audio[1].id, a2);
    let _ = a1;
}
#[test]
fn dialogue_and_the_rest_are_the_sound_that_was_there() {
    let Some(voice) = say("Daniel", "A professional editor listens closely to every word that is spoken. She sells sea shells by the sea shore.") else { return };
    let r = Rig::new(1);
    let n = voice.len() / SR * SR;
    // a voice in the middle, a chord on the left and a pulse on the right
    let bed: Vec<f32> = (0..2 * n)
        .map(|i| {
            let t = (i / 2) as f64 / SR as f64;
            let w = |f: f64| (std::f64::consts::TAU * f * t).sin();
            (if i % 2 == 0 { 0.05 * (w(220.0) + w(277.2) + w(329.6)) } else { 0.12 * w(90.0) * (-(t % 0.5) * 12.0).exp() }) as f32
        })
        .collect();
    let x: Vec<f32> = (0..2 * n).map(|i| 0.4 * voice[i / 2] + bed[i]).collect();
    let c = r.clip("scene", &x, 1.0);
    // trimmed, turned down, faded, at another speed: all of it stays as it is set
    r.run("param_set", json!({"target": c, "values": {"volume": -3.0, "pan": 20.0}}));
    r.run("fade", json!({"op": "batch", "clips": [c], "in": "200ms", "out": "300ms"}));
    let range = (SR / 2, n + SR);
    let before = r.heard(range.0, range.1);
    let was = r.project();
    let a = r.run("audio_process", json!({"op": "separate", "clips": [c]}));
    let s = r.seq();
    assert_eq!((s.audio.len(), s.audio[1].clips.len()), (2, 1), "{a}");
    let after = r.heard(range.0, range.1);
    assert!(most(&before, &after) < 2e-7, "{}", most(&before, &after));
    // one step, and all of it back
    r.run("history", json!({"op": "undo"}));
    assert!(*r.seq() == **was.active().unwrap(), "undo");
    r.run("history", json!({"op": "redo"}));
    // each alone: the dialogue is the voice, the rest is what was around it
    let alone = |mute: &str| {
        r.run("track", json!({"op": "set", "track": mute, "values": {"muted": true}}));
        let y = r.heard(range.0, range.1);
        r.run("track", json!({"op": "set", "track": mute, "values": {"muted": false}}));
        y
    };
    let (talk, rest) = (alone("A2"), alone("A1"));
    let level = |v: &[f32]| v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>().sqrt();
    assert!(level(&talk) > 0.1 * level(&before) && level(&rest) > 0.1 * level(&before));
    let sum: Vec<f32> = talk.iter().zip(&rest).map(|(a, b)| a + b).collect();
    assert!(most(&sum, &before) < 2e-7);
    // the middle of a long recording, and one that is stretched, which is taken apart as it is heard; they lie on the same track
    let long: Vec<f32> = x.iter().chain(&x).chain(&x).copied().collect();
    let m = {
        r.clip("long", &long, 100.0);
        r.project().media.values().find(|m| m.name.starts_with("long")).unwrap().id
    };
    for (at, speed) in [(40.0, None), (50.0, Some(0.8))] {
        let d = r.run("place", json!({"source": {"media": format!("media:{m}"), "in": 9, "out": 12}, "mode": "overwrite", "at": at, "audio_track": "A1"}))["audio"][0].as_str().unwrap().to_string();
        if let Some(v) = speed {
            r.run("speed", json!({"op": "set", "clips": [d], "speed": v}));
        }
        let range = (at as usize * SR - SR / 2, 5 * SR);
        let before = r.heard(range.0, range.1);
        r.run("audio_process", json!({"op": "separate", "clips": [d]}));
        let after = r.heard(range.0, range.1);
        assert!(most(&before, &after) < 3e-7 && level(&after) > 1.0, "{speed:?}: {}", most(&before, &after));
    }
    let d = r.clip("second", &x[..4 * SR], 60.0);
    r.run("audio_process", json!({"op": "separate", "clips": [d]}));
    let s = r.seq();
    assert_eq!((s.audio.len(), s.audio[1].clips.len()), (2, 4));
    // what cannot be taken apart says so, and nothing is written
    let written = || std::fs::read_dir(s_dir(&r)).map_or(0, |d| d.count());
    let n = written();
    r.run("track", json!({"op": "set", "track": "A1", "values": {"locked": true}}));
    let e = r.no("audio_process", json!({"op": "separate", "clips": [d]}));
    assert!(e.contains("locked") && e.contains("nothing was written"), "{e}");
    assert_eq!(written(), n);
}
/// Where the parts are written.
fn s_dir(r: &Rig) -> PathBuf {
    let p = r.project();
    let m = p.media.values().find(|m| m.name.contains("dialogue")).expect("a part");
    Path::new(&*m.path).parent().unwrap().to_path_buf()
}
#[test]
fn a_timeline_is_written_as_a_bed_and_objects_and_opened_again() {
    let r = Rig::new(2);
    let x: Vec<f32> = (0..4 * SR).map(|i| ((i / 2) as f32 * 0.03).sin() * 0.1).collect();
    let c = r.clip("bed", &x, 0.0);
    let m = r.project().media.keys().next().copied().unwrap();
    let o = r.run("place", json!({"source": {"media": format!("media:{m}")}, "mode": "overwrite", "at": 0.5, "audio_track": "A2"}));
    let o = o["audio"][0].as_str().unwrap().to_string();
    r.run("param_set", json!({"target": o, "values": {"field_on": true, "field_azimuth": 45.0, "field_elevation": 20.0}}));
    // what would be in it, and nothing is written
    let l = r.run("audio_bus", json!({"op": "objects"}));
    assert_eq!((l["items"].as_array().unwrap().len(), l["channels"].as_u64()), (3, Some(4)), "{l}");
    assert!(l["items"][0]["bed"].is_array() && l["items"][1]["object"]["elevation"].as_f64() == Some(20.0), "{l}");
    let part = r.run("audio_bus", json!({"op": "objects", "from": 1, "to": 2}));
    assert!(part["items"][0]["to_s"].as_f64() == Some(1.0) && part["items"][1]["from_s"].as_f64() == Some(0.0), "{part}");
    let e = r.no("audio_bus", json!({"op": "objects", "from": 2, "to": 1}));
    assert!(!e.is_empty() && !e.contains("panicked"), "{e}");
    let f = r.home.join("programme.wav");
    let _ = std::fs::remove_file(&f);
    let w = r.run("audio_bus", json!({"op": "objects", "path": f}));
    assert!(w["loudness"].as_f64().is_some_and(|l| (-40.0..-5.0).contains(&l)), "{w}");
    let e = r.no("audio_bus", json!({"op": "objects", "path": f}));
    assert!(e.contains("overwrite"), "{e}");
    let e = r.no("audio_bus", json!({"op": "objects", "path": r.home.join("programme.mp3")}));
    assert!(e.contains(".wav"), "{e}");
    // a file of it is a recording like any other, and a timeline when somebody asks for that: one step
    let m = r.run("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
    let before = r.project().sequences.len();
    let n = r.run("audio_bus", json!({"op": "objects", "media": m}));
    assert_eq!(r.project().sequences.len(), before + 1);
    let s = r.seq();
    assert_eq!(s.audio.len(), 3, "{n}");
    let of = |k: &str| s.audio[1].clips[0].audio.float(schemas::clip_audio(), k, Time::ZERO);
    assert!(of("field_on") == 1.0 && of("field_elevation") == 20.0, "{n}");
    assert!((n["loudness"].as_f64().unwrap() - w["loudness"].as_f64().unwrap()).abs() < 0.11, "{n} {w}");
    r.run("history", json!({"op": "undo"}));
    assert_eq!(r.project().sequences.len(), before);
    let e = r.no("audio_bus", json!({"op": "objects", "media": "media:99999"}));
    assert!(e.contains("no media:99999"), "{e}");
    // a recording that says nothing of objects says so
    let e = r.no("audio_bus", json!({"op": "objects", "media": format!("media:{}", r.project().media.keys().next().unwrap())}));
    assert!(e.contains("nothing of beds and objects"), "{e}");
    let _ = c;
}
