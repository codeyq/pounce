//! aud-type-presets: dialogue, music, effects and ambience get a chain that does what it is for, and the loudness of their kind; the two controls, level
//! and how much is cleaned, do what they say. Levels and spectra are measured here.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::f64::consts::TAU;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

const SR: usize = 48000;
const SECS: usize = 12;
struct Kit {
    app: Arc<App>,
    d: PathBuf,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.d);
    }
}
fn kit(name: &str, sounds: &[Vec<f32>]) -> Kit {
    let d = std::env::temp_dir().join(format!("pn-types-{name}-{}", std::process::id()));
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
    fn call(&self, tool: &str, v: Value) -> std::result::Result<Value, String> {
        self.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, v).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn preset(&self, mut v: Value) -> Value {
        v["op"] = json!("type_preset");
        self.call("audio_process", v.clone()).unwrap_or_else(|e| panic!("{v}: {e}"))
    }
    /// One track alone, both sides.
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
        x
    }
    /// Integrated loudness of one track alone, by ffmpeg.
    fn lufs(&self, track: usize) -> f64 {
        let f = self.d.join("heard.wav");
        pn_audio::offline::write_wav(&f, SR as u32, 2, 32, &self.heard(track)).unwrap();
        let o = Command::new("ffmpeg").args(["-hide_banner", "-nostats", "-i"]).arg(&f).args(["-af", "ebur128=framelog=quiet", "-f", "null", "-"]).output().expect("ffmpeg");
        let t = String::from_utf8_lossy(&o.stderr).to_string();
        let sum = &t[t.rfind("Summary:").unwrap()..];
        sum.lines().find_map(|l| l.trim().strip_prefix("I:")).and_then(|l| l.split_whitespace().next()?.parse().ok()).unwrap()
    }
    fn clip(&self, i: usize) -> ClipRef {
        self.app.project().active().unwrap().audio[i].clips[0].clone()
    }
}
fn noise(seed: u32) -> impl FnMut() -> f64 {
    let mut s = seed;
    move || {
        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (s >> 8) as f64 / (1 << 23) as f64 - 1.0
    }
}
/// Sentences with pauses (1.2 of every 2 s), a steady hiss, a rumble of 30 Hz.
fn talk(level: f64, hiss: f64, rumble: f64) -> Vec<f32> {
    let mut r = noise(3);
    (0..SR * SECS)
        .map(|i| {
            let t = i as f64 / SR as f64;
            let on = (t * 0.5).fract() < 0.6;
            let buzz: f64 = (1..12).map(|k| (TAU * 140.0 * k as f64 * t).sin() / k as f64).sum();
            let voice = if on { buzz * 0.4 * (0.35 + 0.65 * (TAU * 2.6 * t).sin().abs()) } else { 0.0 };
            ((voice + r() * hiss + (TAU * 30.0 * t).sin() * rumble) * level) as f32
        })
        .collect()
}
fn amp(x: &[f32], hz: f64) -> f64 {
    let (mut c, mut s) = (0.0, 0.0);
    let n = x.len() / 2;
    for i in 0..n {
        let (w, h) = (TAU * hz * i as f64 / SR as f64, 1.0 - (TAU * i as f64 / n as f64).cos());
        c += x[i * 2] as f64 * w.cos() * h;
        s += x[i * 2] as f64 * w.sin() * h;
    }
    2.0 * (c * c + s * s).sqrt() / n as f64
}
fn db(x: f64) -> f64 {
    20.0 * x.max(1e-12).log10()
}
/// Level in the pauses (1.45 to 1.95 s of every two, the first two left out).
fn floor(x: &[f32]) -> f64 {
    let v: Vec<f64> = (1..SECS / 2).flat_map(|k| { let a = SR * 2 * k + SR * 29 / 20; x[a * 2..(a + SR / 2) * 2].iter().map(|v| (*v as f64).powi(2)).collect::<Vec<_>>() }).collect();
    10.0 * (v.iter().sum::<f64>() / v.len() as f64).max(1e-20).log10()
}
const KINDS: [(&str, f64); 4] = [("dialogue", 0.0), ("music", -4.0), ("sfx", -5.0), ("ambience", -14.0)];
/// Every kind has the loudness of the delivery and its place in it, whatever the clip was; a level of one's own goes over it; another target of the
/// delivery moves all of them.
#[test]
fn every_kind_has_its_loudness() {
    for delivery in [-14.0, -23.0] {
        for (kind, place) in KINDS {
            let k = kit("loud", &[talk(0.8, 0.01, 0.0), talk(0.04, 0.02, 0.0)]);
            k.call("project_settings", json!({"op": "set", "values": {"monitoring": {"loudness_lufs": delivery}}})).unwrap();
            let o = k.preset(json!({"clips": ["clip:100", "clip:101"], "type": kind}));
            let want = delivery + place;
            assert_eq!(o["target_lufs"].as_f64(), Some(want), "{o}");
            for i in 0..2 {
                let got = k.lufs(i);
                assert!((got - want).abs() <= 0.3, "{kind} for {delivery}: clip {i} has {got} LUFS, not {want}: {o}");
            }
            let before = k.app.engine.doc.position().0;
            k.preset(json!({"clips": ["clip:101"], "type": kind, "level": -19.5}));
            assert!((k.lufs(1) + 19.5).abs() <= 0.3, "{kind}: {}", k.lufs(1));
            assert_eq!(k.app.engine.doc.position().0, before + 1);
        }
    }
}
/// How much is cleaned: nothing at 0, more and more up to 100; speech stays.
#[test]
fn clean_takes_noise_away() {
    let mut last = f64::MAX;
    let mut first = 0.0;
    for clean in [0, 30, 60, 100] {
        let k = kit("clean", &[talk(0.3, 0.05, 0.0)]);
        let o = k.preset(json!({"clips": ["clip:100"], "type": "dialogue", "clean": clean, "level": -20}));
        assert_eq!(o["chain"].as_array().unwrap().iter().any(|c| c == "noise_reduction"), clean > 0, "{o}");
        // (both have the same loudness)
        let f = floor(&k.heard(0));
        assert!(f < last - if clean == 0 { 0.0 } else { 1.0 }, "{clean}: the floor is at {f:.1} dB, before it was at {last:.1}");
        if clean == 0 {
            first = f
        }
        last = f;
    }
    assert!(last < first - 9.0, "all of it: {first:.1} to {last:.1} dB");
}
/// What each chain is for: dialogue loses its rumble and not its voice, and is evened out; effects stay below their ceiling; nothing is put on what it does
/// not name.
#[test]
fn every_chain_does_what_it_is_for() {
    let k = kit("chains", &[talk(0.3, 0.0, 0.5), talk(0.3, 0.0, 0.5)]);
    k.preset(json!({"clips": ["clip:100"], "type": "dialogue", "clean": 0, "level": -20}));
    let (y, x) = (k.heard(0), k.heard(1));
    let rumble = db(amp(&y, 30.0) / amp(&x, 30.0)) - db(amp(&y, 280.0) / amp(&x, 280.0));
    assert!(rumble < -18.0, "the rumble: {rumble:.1} dB beside the voice");
    for hz in [560.0, 840.0] {
        let d = db(amp(&y, hz) / amp(&x, hz)) - db(amp(&y, 280.0) / amp(&x, 280.0));
        assert!(d.abs() < 2.5, "{hz} Hz: {d:.1} dB beside 280 Hz");
    }
    // loud and quiet halves come nearer
    let mut uneven = talk(0.3, 0.0, 0.0);
    for v in &mut uneven[SR * SECS / 2..] {
        *v *= 0.25;
    }
    let spread = |x: &[f32]| {
        let e = |a: usize| x[a * SR * 2..(a + 1) * SR * 2].iter().map(|v| (*v as f64).powi(2)).sum::<f64>();
        10.0 * (e(2) / e(8)).log10()
    };
    let k = kit("even", &[uneven]);
    let before = spread(&k.heard(0));
    k.preset(json!({"clips": ["clip:100"], "type": "dialogue", "clean": 0}));
    let after = spread(&k.heard(0));
    assert!((before - 12.0).abs() < 0.5 && after < before - 2.0, "{before:.1} to {after:.1} dB");
    // a hit: its ceiling (a low tone, whose peaks lie on its samples)
    let hit: Vec<f32> = (0..SR * SECS).map(|i| ((-((i % SR) as f64) / 9000.0).exp() * (i as f64 * 0.02).sin() * 0.95) as f32).collect();
    let k = kit("hit", &[hit]);
    k.preset(json!({"clips": ["clip:100"], "type": "sfx", "level": -12}));
    let c = k.clip(0);
    let v = c.audio.float(schemas::clip_audio(), "volume", Time::ZERO) as f64;
    let top = db(k.heard(0).iter().fold(0f32, |m, v| m.max(v.abs())) as f64);
    assert!((top - v + 3.0).abs() < 0.2, "{top:.1} dB at a volume of {v}");
}
/// The chain is the whole of it: what stood there goes and is named; another kind takes its place; what has no loudness is left out and named; one step.
#[test]
fn the_chain_is_the_whole_of_it() {
    let k = kit("whole", &[talk(0.3, 0.01, 0.0), vec![0.0; SR * SECS], talk(0.3, 0.01, 0.0)]);
    k.call("fx", json!({"op": "add", "target": "clip:100", "type": "reverb"})).unwrap();
    k.call("keyframe", json!({"op": "add", "target": "clip:102", "param": "volume", "at": 1, "value": -3})).unwrap();
    let steps = k.app.engine.doc.position().0;
    let before = k.app.project();
    let o = k.preset(json!({"clips": ["clip:100", "clip:101", "clip:102"], "type": "dialogue"}));
    assert_eq!(k.app.engine.doc.position().0, steps + 1);
    assert_eq!(o["clips"][0]["replaced"], json!(["reverb"]), "{o}");
    let kinds = |i: usize| k.clip(i).afx.iter().map(|e| e.kind.clone()).collect::<Vec<_>>();
    assert_eq!(json!(kinds(0)), o["chain"]);
    let named: Vec<(&str, &str)> = o["skipped"].as_array().unwrap().iter().map(|s| (s["clip"].as_str().unwrap(), s["reason"].as_str().unwrap())).collect();
    assert!(named.len() == 2 && named[0].0 == "clip:101" && named[0].1.contains("silent") && named[1].0 == "clip:102" && named[1].1.contains("keyframes"), "{o}");
    assert!(kinds(1).is_empty() && kinds(2).is_empty());
    let o = k.preset(json!({"clips": ["clip:100"], "type": "sfx"}));
    assert!(kinds(0) == ["limiter"] && o["clips"][0]["replaced"].as_array().unwrap().len() >= 3, "{o}");
    k.app.engine.doc.undo();
    k.app.engine.doc.undo();
    assert!(k.app.project().sequences == before.sequences);
    for (v, why) in [(json!({"clips": ["clip:100"]}), "type"), (json!({"clips": ["clip:100"], "type": "speech"}), "dialogue"), (json!({"clips": ["clip:101"], "type": "music"}), "silent"), (json!({"clips": ["clip:100"], "type": "dialogue", "clean": 120}), "100"), (json!({"clips": ["clip:100"], "type": "music", "clean": 20}), "dialogue only")] {
        let mut v = v;
        v["op"] = json!("type_preset");
        let e = k.call("audio_process", v.clone()).err().unwrap_or_else(|| panic!("{v} went through"));
        assert!(e.contains(why), "{v}: {e}");
    }
    let o = k.preset(json!({"clips": ["clip:100"], "type": "music", "dry_run": true}));
    assert!(kinds(0) == ["reverb"] && o["clips"][0]["replaced"] == json!(["reverb"]), "{o}");
}
