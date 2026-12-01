//! aud-normalize: sample peak, true peak or integrated loudness, each clip by itself or all by the same gain. What is measured afterwards is measured
//! here, on the mix that is heard: tones and bursts whose level is known in closed form.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::f64::consts::{PI, TAU};
use std::path::PathBuf;
use std::sync::Arc;

const SR: usize = 48000;
const SECS: usize = 4;
struct Kit {
    app: Arc<App>,
    d: PathBuf,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.d);
    }
}
/// One clip on a track of its own for every sound (mono).
fn kit(name: &str, sounds: &[Vec<f32>]) -> Kit {
    let d = std::env::temp_dir().join(format!("pn-normalise-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    let mut q = Sequence { name: "T".into(), rate: FrameRate::new(25, 1), ..Default::default() };
    for (i, x) in sounds.iter().enumerate() {
        let f = d.join(format!("in{i}.wav"));
        pn_audio::offline::write_wav(&f, SR as u32, 1, 32, x).unwrap();
        let dur = Time::from_scale(x.len() as i64, SR as i64);
        let audio = vec![AudioStream { codec: "pcm".into(), channels: 1, sample_rate: SR as u32, layout: "mono".into(), duration: dur, ..Default::default() }];
        let id = 7 + i as Id;
        p.add_media(MediaItem { id, name: format!("in{i}.wav"), path: f.to_string_lossy().into(), info: MediaInfo { duration: dur, audio, ..Default::default() }, ..Default::default() });
        let c = Clip { id: 100 + i as Id, media: id, dur, ..Default::default() };
        q.audio.push(Arc::new(Track { id: 20 + i as Id, kind: TrackKind::Audio, clips: vec![Arc::new(c)], ..Default::default() }));
    }
    p.active_sequence = p.add_sequence(q);
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    Kit { app: App::new(e), d }
}
impl Kit {
    fn call(&self, v: Value) -> std::result::Result<Value, String> {
        self.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, "audio_process", v).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn run(&self, v: Value) -> Value {
        self.call(v.clone()).unwrap_or_else(|e| panic!("{v}: {e}"))
    }
    /// What is heard of one track alone, the left side (of a mono clip both are the same).
    fn heard(&self, track: usize) -> Vec<f32> {
        let mut p = Project::clone(&self.app.project());
        let mut q = Sequence::clone(p.active().unwrap());
        for (i, t) in q.audio.iter_mut().enumerate() {
            Arc::make_mut(t).muted = i != track;
        }
        let q = Arc::new(q);
        p.sequences.insert(q.id, q.clone());
        let mut x = vec![0f32; SR * SECS * 2];
        pn_audio::OfflineMix::new(&Arc::new(p), &q, SR as u32, self.app.engine.sound.assets.clone()).render(0, &mut x).unwrap();
        x.iter().step_by(2).copied().collect()
    }
    fn volume(&self, i: usize) -> f32 {
        self.app.project().active().unwrap().audio[i].clips[0].audio.float(schemas::clip_audio(), "volume", Time::ZERO)
    }
    fn steps(&self) -> usize {
        self.app.engine.doc.position().0
    }
}
fn db(x: f64) -> f64 {
    20.0 * x.abs().max(1e-12).log10()
}
fn tone(hz: f64, amp: f64) -> Vec<f32> {
    (0..SR * SECS).map(|i| ((i as f64 * hz * TAU / SR as f64).sin() * amp) as f32).collect()
}
/// A quarter of the sample rate, an eighth of a turn late: no sample is at the top of the wave, which lies 3.01 dB above them.
fn between(peak: f64) -> Vec<f32> {
    (0..SR * SECS).map(|i| ((i as f64 * PI / 2.0 + PI / 4.0).sin() * peak) as f32).collect()
}
fn peak(x: &[f32]) -> f64 {
    x.iter().fold(0f64, |m, v| m.max(v.abs() as f64))
}
/// Loudness of a steady tone of 997 Hz on both sides: its level as a sine of full scale has 0 LUFS (EBU 3341: -23 dBFS are -23 LUFS).
fn lufs(x: &[f32]) -> f64 {
    let s: f64 = x[SR..SR * 3].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / (SR * 2) as f64;
    db((2.0 * s).sqrt())
}
const ALL: [&str; 3] = ["clip:100", "clip:101", "clip:102"];
/// Each by itself: whatever it was, it has the level that was asked for.
#[test]
fn each_by_itself_meets_the_level() {
    for (mode, level) in [("lufs", -23.0), ("lufs", -16.0), ("peak", -1.0), ("peak", -9.5), ("true_peak", -1.0), ("true_peak", -6.0)] {
        let amps = [0.5, 0.05, 0.035];
        let k = kit("each", &amps.map(|a| tone(997.0, a)));
        // a volume that was set before does not count
        k.app.call(&Ctx::none(), "param_set", json!({"target": "clip:101", "values": {"volume": -7}})).unwrap();
        let n = k.steps();
        let o = k.run(json!({"op": "normalize", "clips": ALL, "mode": mode, "level": level}));
        assert_eq!(k.steps(), n + 1, "one step");
        for (i, a) in amps.iter().enumerate() {
            let x = k.heard(i);
            let got = if mode == "lufs" { lufs(&x) } else { db(peak(&x[SR..SR * 3])) };
            assert!((got - level).abs() < 0.1, "{mode} {level}: clip {i} has {got:.2}: {o}");
            assert!((k.volume(i) as f64 - (level - db(*a))).abs() < 0.1, "{mode} {level}: clip {i} {o}");
        }
        k.app.engine.doc.undo();
        assert_eq!((k.volume(0), k.volume(1)), (0.0, -7.0));
    }
    // between the samples
    let k = kit("between", &[between(0.2), tone(997.0, 0.2)]);
    k.run(json!({"op": "normalize", "clips": ["clip:100", "clip:101"], "mode": "true_peak", "level": -2.0}));
    assert!((db(peak(&k.heard(0)[SR..SR * 3])) - (-2.0 - 3.0103)).abs() < 0.1, "the top of the wave is 3 dB above its samples");
    assert!((db(peak(&k.heard(1)[SR..SR * 3])) + 2.0).abs() < 0.1);
    k.run(json!({"op": "normalize", "clips": ["clip:100"], "mode": "peak", "level": -2.0}));
    assert!((db(peak(&k.heard(0)[SR..SR * 3])) + 2.0).abs() < 0.1);
}
/// Relative: the same gain for all of them, so that they keep their distances; the loudest one has the level, none has more.
#[test]
fn relative_keeps_the_distances() {
    for (mode, level) in [("lufs", -20.0), ("peak", -3.0), ("true_peak", -3.0)] {
        let amps = [0.05, 0.4, 0.011];
        let k = kit("relative", &amps.map(|a| tone(997.0, a)));
        let o = k.run(json!({"op": "normalize", "clips": ALL, "mode": mode, "level": level, "relative": true}));
        let got: Vec<f64> = (0..3).map(|i| { let x = k.heard(i); if mode == "lufs" { lufs(&x) } else { db(peak(&x[SR..SR * 3])) } }).collect();
        assert!((got[1] - level).abs() < 0.1, "{mode}: the loudest has the level: {got:?}");
        for (i, a) in amps.iter().enumerate() {
            let apart = db(*a) - db(amps[1]);
            assert!((got[i] - got[1] - apart).abs() < 0.02, "{mode}: clip {i} is {:.2} from the loudest, not {apart:.2}: {o}", got[i] - got[1]);
        }
        assert!((0..3).all(|i| k.volume(i) == k.volume(0)), "{o}");
        // not relative, all of them have it: the two do not mean the same
        k.run(json!({"op": "normalize", "clips": ALL, "mode": mode, "level": level}));
        assert!((0..3).any(|i| (k.volume(i) - k.volume(0)).abs() > 5.0));
    }
    // the one that its peaks hold back decides for all: a click in the quiet one
    let mut clicked = tone(997.0, 0.02);
    for (i, v) in clicked.iter_mut().skip(SR * 3 + 200).take(48).enumerate() {
        *v += (0.9 * (i as f64 * PI / 48.0).sin()) as f32;
    }
    let k = kit("click", &[tone(997.0, 0.1), clicked]);
    let two = json!(["clip:100", "clip:101"]);
    let o = k.run(json!({"op": "normalize", "clips": two, "level": -14.0, "max_true_peak": -1.0, "relative": true}));
    assert!((0..2).all(|i| k.volume(i) == k.volume(0)), "{o}");
    assert!(o["clips"][1]["limited_by_peak"] == true && o["clips"][0]["limited_by_peak"] == false, "{o}");
    assert!((db(peak(&k.heard(1))) + 1.0).abs() < 0.15, "its click is at the limit: {}", db(peak(&k.heard(1))));
    assert!((lufs(&k.heard(0)) - (-20.0 + k.volume(0) as f64)).abs() < 0.05 && lufs(&k.heard(0)) < -15.0);
}
/// What has no level of its own, and what is keyframed, stays out of it and is named; nothing is done in a rehearsal, or when nothing can be.
#[test]
fn what_is_left_out_is_named() {
    let k = kit("out", &[tone(997.0, 0.1), vec![0.0; SR * SECS], tone(997.0, 0.3)]);
    k.app.call(&Ctx::none(), "keyframe", json!({"op": "add", "target": "clip:102", "param": "volume", "at": 1, "value": -3})).unwrap();
    let before = k.app.project();
    let o = k.run(json!({"op": "normalize", "clips": ALL, "level": -20, "relative": true, "dry_run": true}));
    assert_eq!(o["clips"].as_array().unwrap().len(), 1, "{o}");
    assert!(k.app.project() == before, "a rehearsal");
    let o = k.run(json!({"op": "normalize", "clips": ALL, "level": -20, "relative": true}));
    let names: Vec<(&str, &str)> = o["skipped"].as_array().unwrap().iter().map(|s| (s["clip"].as_str().unwrap(), s["reason"].as_str().unwrap())).collect();
    assert!(names.len() == 2 && names[0].0 == "clip:101" && names[0].1.contains("silent") && names[1].0 == "clip:102" && names[1].1.contains("keyframes"), "{o}");
    // they do not decide for the others either
    assert!((lufs(&k.heard(0)) + 20.0).abs() < 0.1, "{o}");
    let (e, p) = (k.call(json!({"op": "normalize", "clips": ["clip:101", "clip:102"], "level": -20})).unwrap_err(), k.app.project());
    assert!(e.contains("none of the 2 clips can be normalised"), "{e}");
    // what a fader cannot reach is said
    let k = kit("far", &[tone(997.0, 0.0005)]);
    let o = k.run(json!({"op": "normalize", "clips": ["clip:100"], "mode": "peak", "level": -1.0}));
    let top = schemas::clip_audio().def("volume").unwrap().max;
    assert!(k.volume(0) == top && (o["clips"][0]["missed_db"].as_f64().unwrap() - (-1.0 - db(0.0005) - top as f64)).abs() < 0.1, "{o}");
    let e = k.call(json!({"op": "normalize", "clips": ["clip:100"], "level": 3})).unwrap_err();
    assert!(e.contains("from -70 to 0"), "{e}");
    drop(p);
}
