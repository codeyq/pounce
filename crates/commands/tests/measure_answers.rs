//! V-6 for sound: an answer is a number of the sound that was asked for, or it says that it is none and why. What measures sound is asked while
//! the sound is slow to come (it waits), cannot come (it says what and why), is damaged (it says so), and is silent (that is no fault).
use parking_lot::{Condvar, Mutex};
use pn_audio::MemAsset;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_media::{AudioAsset, Damage, Fault, MediaError};
use pn_model::*;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

const SR: i64 = 48000;
/// A sine of -6 dBFS.
fn tone(secs: i64) -> Vec<f32> {
    (0..SR * secs).flat_map(|i| [(i as f64 * 997.0 * std::f64::consts::TAU / SR as f64).sin() as f32 * 0.501_187; 2]).collect()
}
/// Sound that is not there before the test says so. Reading it before it is there is what must not happen.
struct Slow {
    whole: MemAsset,
    /// Conforming fails instead of ending.
    fails: bool,
}
static GATE: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());
static ASKED: AtomicBool = AtomicBool::new(false);
static EARLY: AtomicBool = AtomicBool::new(false);
/// What says whether the sound was asked for and read is one for the process: one test at a time.
static ALONE: Mutex<()> = Mutex::new(());
impl AudioAsset for Slow {
    fn sample_rate(&self) -> u32 {
        SR as u32
    }
    fn channels(&self) -> u32 {
        2
    }
    fn frames(&self) -> i64 {
        self.whole.frames()
    }
    fn ready(&self) -> i64 {
        if !self.fails && *GATE.0.lock() { self.whole.frames() } else { 0 }
    }
    fn read(&self, start: i64, out: &mut [f32]) {
        if self.ready() == 0 {
            EARLY.store(true, SeqCst);
            return out.fill(0.0);
        }
        self.whole.read(start, out)
    }
    fn wait_ready(&self, up_to: i64) -> Result<()> {
        self.wait_until(up_to, &|| false)
    }
    fn wait_until(&self, up_to: i64, stop: &dyn Fn() -> bool) -> Result<()> {
        if up_to <= 0 {
            return Ok(());
        }
        ASKED.store(true, SeqCst);
        if self.fails {
            bail!(MediaError::new(Fault::Unreadable, "the disk stopped answering"))
        }
        let mut g = GATE.0.lock();
        while !*g {
            if stop() {
                bail!(MediaError::new(Fault::Cancelled, "cancelled"))
            }
            GATE.1.wait_for(&mut g, std::time::Duration::from_millis(5));
        }
        Ok(())
    }
    fn peaks(&self, _: u32, _: u32, _: i64, _: i64, _: &mut Vec<[f32; 2]>) {}
    fn peak_levels(&self) -> u32 {
        1
    }
}
/// Silent from 1 s to 2 s because its data cannot be decoded.
struct Hurt(MemAsset);
impl AudioAsset for Hurt {
    fn sample_rate(&self) -> u32 {
        SR as u32
    }
    fn channels(&self) -> u32 {
        2
    }
    fn frames(&self) -> i64 {
        self.0.frames()
    }
    fn ready(&self) -> i64 {
        self.0.frames()
    }
    fn read(&self, start: i64, out: &mut [f32]) {
        self.0.read(start, out)
    }
    fn wait_ready(&self, _: i64) -> Result<()> {
        Ok(())
    }
    fn peaks(&self, _: u32, _: u32, _: i64, _: i64, _: &mut Vec<[f32; 2]>) {}
    fn peak_levels(&self) -> u32 {
        1
    }
    fn damage(&self) -> Vec<Damage> {
        vec![Damage { from: SR, to: SR * 2, fault: Fault::Damaged }]
    }
}
fn how(p: &Path, _: u32, _: u32) -> Result<Arc<dyn AudioAsset>> {
    let whole = |x| MemAsset::new(SR as u32, 2, x);
    Ok(match p.file_name().and_then(|n| n.to_str()).unwrap_or("") {
        "good.wav" => Arc::new(whole(tone(4))),
        "silent.wav" => Arc::new(whole(vec![0.0; SR as usize * 8])),
        "slow.wav" => Arc::new(Slow { whole: whole(tone(4)), fails: false }),
        "dying.wav" => Arc::new(Slow { whole: whole(tone(4)), fails: true }),
        "hurt.wav" => Arc::new(Hurt(whole({
            let mut x = tone(4);
            x[SR as usize * 2..SR as usize * 4].fill(0.0);
            x
        }))),
        n => bail!("{n} has a header that makes no sense"),
    })
}
/// A1: the good sound for four seconds. A2: what the test is about, from the first second to the third, over it.
fn app(name: &str) -> Arc<App> {
    let mut p = Project { next_id: 1000, ..Default::default() };
    let item = |id: Id, name: &str| {
        let audio = vec![AudioStream { codec: "pcm".into(), channels: 2, sample_rate: SR as u32, layout: "stereo".into(), duration: Time::SECOND * 4, ..Default::default() }];
        MediaItem { id, name: name.into(), path: format!("/nowhere/{name}"), offline: name == "away.wav", info: MediaInfo { duration: Time::SECOND * 4, audio, ..Default::default() }, ..Default::default() }
    };
    p.add_media(item(7, "good.wav"));
    p.add_media(item(8, name));
    let clip = |id: Id, media: Id, name: &str, at: i64, dur: i64| Arc::new(Clip { id, media, name: name.into(), start: Time::SECOND * at, dur: Time::SECOND * dur, src_in: Time::SECOND * at, ..Default::default() });
    let t = |id: Id, c: ClipRef| Arc::new(Track { id, kind: TrackKind::Audio, clips: vec![c], ..Default::default() });
    let s = Sequence { name: "T".into(), rate: FrameRate::new(25, 1), audio: vec![t(20, clip(30, 7, "good", 0, 4)), t(21, clip(31, 8, name, 1, 2))], ..Default::default() };
    p.active_sequence = p.add_sequence(s);
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    e.sound.assets.open_with(how);
    App::new(e)
}
fn call(a: &App, tool: &str, v: Value) -> std::result::Result<Value, String> {
    a.call(&Ctx { actor: "cli", ..Ctx::none() }, tool, v).map(|o| o.json).map_err(|e| format!("{e:#}"))
}
/// Every question about levels, as an agent asks it, and the command.
fn questions() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        ("the mix", "audio_measure", json!({"op": "loudness"})),
        ("the mix with its curves", "audio_measure", json!({"op": "loudness", "history": true})),
        ("a part of the mix", "audio_measure", json!({"op": "loudness", "from": "1.5s", "to": "2.5s"})),
        ("a track", "audio_measure", json!({"op": "loudness", "target": "track:A2"})),
        ("media", "audio_measure", json!({"op": "loudness", "target": "media:8"})),
        ("media with its curves", "audio_measure", json!({"op": "loudness", "target": "media:8", "history": true})),
        ("a spectrum", "audio_measure", json!({"op": "spectrum"})),
        ("a spectrum of media", "audio_measure", json!({"op": "spectrum", "target": "media:8"})),
        ("silence", "audio_measure", json!({"op": "silence"})),
        ("silence of media", "audio_measure", json!({"op": "silence", "target": "media:8"})),
        ("normalising the main output", "audio_process", json!({"op": "normalize", "target": "master", "level": -20})),
        ("normalising a clip", "audio_process", json!({"op": "normalize", "clips": ["clip:31"]})),
    ]
}
/// What cannot be read gives no number, whoever is asked, and however often: the answer names it and says why.
#[test]
fn sound_that_cannot_come_gives_no_number() {
    let _alone = ALONE.lock();
    for (name, why) in [("broken.wav", "header that makes no sense"), ("away.wav", "offline"), ("dying.wav", "the disk stopped answering")] {
        let a = app(name);
        let before = a.project();
        for round in 0..2 {
            for (what, tool, v) in questions() {
                let e = call(&a, tool, v).err().unwrap_or_default();
                assert!(e.contains(name) && e.contains(why), "{name}, {what}, round {round}: {e:?}");
            }
            let o = call(&a, "audio_measure", json!({"op": "clips", "clips": ["clip:30", "clip:31"]})).unwrap();
            let (good, bad) = (&o["clips"][0], &o["clips"][1]);
            assert!((good["peak_dbfs"].as_f64().unwrap() + 6.0).abs() < 0.01, "{o}");
            assert!(bad["skipped"].as_str().is_some_and(|s| s.contains(name) && s.contains(why)) && bad.get("peak_dbfs").is_none(), "{o}");
        }
        assert!(Arc::ptr_eq(&before, &a.project()), "nothing was changed");
        // where it is not heard it is not missed
        let o = call(&a, "audio_measure", json!({"op": "loudness", "from": "0s", "to": "0.9s"})).unwrap();
        assert!((o["peak_dbfs"].as_f64().unwrap() + 6.0).abs() < 0.05, "{o}");
        let o = call(&a, "audio_measure", json!({"op": "loudness", "target": "track:A1"})).unwrap();
        assert!((o["peak_dbfs"].as_f64().unwrap() + 6.0).abs() < 0.05, "{o}");
    }
}
/// What is slow is waited for: it is never read before it is there, there is no answer before that, and then the answer is that of the sound.
#[test]
fn slow_sound_is_waited_for() {
    let _alone = ALONE.lock();
    EARLY.store(false, SeqCst);
    let a = app("slow.wav");
    for (what, tool, v) in questions() {
        *GATE.0.lock() = false;
        ASKED.store(false, SeqCst);
        let b = a.clone();
        let t = std::thread::spawn(move || call(&b, tool, v));
        while !ASKED.load(SeqCst) {
            assert!(!t.is_finished(), "{what}: an answer before anything was read: {:?}", t.join());
            std::thread::yield_now();
        }
        assert!(!t.is_finished(), "{what}: an answer before the sound is there");
        *GATE.0.lock() = true;
        GATE.1.notify_all();
        let o = t.join().unwrap().unwrap_or_else(|e| panic!("{what}: {e}"));
        assert!(!EARLY.load(SeqCst), "{what}: it was read before it was there");
        match what {
            "a track" | "media" | "media with its curves" => assert!((o["peak_dbfs"].as_f64().unwrap() + 6.0).abs() < 0.05, "{what}: {o}"),
            // two of the same
            "the mix" | "the mix with its curves" | "a part of the mix" => assert!(o["peak_dbfs"].as_f64().unwrap().abs() < 0.05, "{what}: {o}"),
            "silence" | "silence of media" => assert_eq!(o["silence_s"], json!([]), "{what}: {o}"),
            "normalising the main output" => assert!((o["reached"].as_f64().unwrap() + 20.0).abs() < 0.2, "{what}: {o}"),
            "normalising a clip" => assert_eq!(o["clips"][0]["clip"], "clip:31", "{what}: {o}"),
            _ => {
                let k = o["hz"].as_array().unwrap().iter().position(|h| h.as_f64().unwrap() > 900.0).unwrap();
                assert!(o["db"][k].as_f64().unwrap().max(o["db"][k + 1].as_f64().unwrap()) > -30.0, "{what}: {o}");
            }
        }
        while a.engine.doc.undo() {}
    }
}
/// Parts that are silent because they are damaged are told with the number; silence is a fact and no fault.
#[test]
fn damage_is_told_and_silence_is_no_fault() {
    let a = app("hurt.wav");
    for (what, tool, v) in questions() {
        let o = call(&a, tool, v).unwrap_or_else(|e| panic!("{what}: {e}"));
        if what == "normalising the main output" {
            continue;
        }
        assert!(o["damaged"].as_array().is_some_and(|d| d.len() == 1) && o["note"].as_str().is_some_and(|n| n.contains("damaged")), "{what}: {o}");
        if what == "media" {
            assert_eq!(o["damaged"], json!([[1.0, 2.0]]));
        }
        if what == "the mix" {
            assert_eq!(o["damaged"], json!([{"media": "media:8", "from_s": 1.0, "to_s": 2.0}]), "{o}");
        }
        while a.engine.doc.undo() {}
    }
    let o = call(&a, "audio_measure", json!({"op": "clips", "clips": ["clip:30", "clip:31"]})).unwrap();
    assert!(o["clips"][0].get("damaged").is_none() && o["clips"][1]["damaged"] == json!([[1.0, 2.0]]), "{o}");
    // what is damaged is not in the range
    let o = call(&a, "audio_measure", json!({"op": "loudness", "from": "2.2s", "to": "2.8s"})).unwrap();
    assert!(o.get("damaged").is_none() && o["peak_dbfs"].as_f64().unwrap().abs() < 0.1, "{o}");
    let o = call(&a, "audio_measure", json!({"op": "loudness", "target": "media:8", "from": 2.2, "to": 2.8})).unwrap();
    assert!(o.get("damaged").is_none() && (o["peak_dbfs"].as_f64().unwrap() + 6.0).abs() < 0.1, "{o}");
    let a = app("silent.wav");
    let o = call(&a, "audio_measure", json!({"op": "loudness", "target": "track:A2"})).unwrap();
    assert!(o["peak_dbfs"].is_null() && o["integrated_lufs"].is_null() && o.get("damaged").is_none(), "{o}");
    // at rest the meters show nothing, and the answer says that this is no measure
    let o = call(&a, "audio_measure", json!({"op": "state"})).unwrap();
    assert!(o["playing"] == json!(false) && o["note"].as_str().is_some_and(|n| n.contains("nothing plays")), "{o}");
}
