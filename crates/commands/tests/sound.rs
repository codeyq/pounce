//! Sound commands on real files: bouncing, presets, automatic mix, music to length, beats, noise, plug-ins, the library.
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_base::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const SR: u32 = 48000;
fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-cmd-sound-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn wav(p: &Path, x: &[f32], channels: u32) {
    pn_audio::offline::write_wav(p, SR, channels, 32, x).unwrap();
}
struct Rig {
    app: Arc<App>,
    dir: PathBuf,
}
impl Rig {
    fn new(name: &str) -> Rig {
        let dir = dir(name);
        let mut p = Project { next_id: 100, ..Default::default() };
        let id = p.add_sequence(Sequence { rate: FrameRate::new(25, 1), ..Default::default() });
        p.active_sequence = id;
        p.path = dir.join("test.pounce").to_string_lossy().into_owned();
        let e = Engine::with(Document::new(p));
        e.sound.set_silent();
        Rig { app: App::new(e), dir }
    }
    fn call(&self, tool: &str, v: Value) -> Result<Value> {
        self.app.call(&Ctx::none(), tool, v).map(|o| o.json)
    }
    fn run(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}"))
    }
    /// A file on a track of its own (or at the end of a track), as a clip.
    fn lay(&self, track: &str, name: &str, x: &[f32], channels: u32) -> String {
        let f = self.dir.join(format!("{name}.wav"));
        wav(&f, x, channels);
        let m = self.run("media_import", json!({"paths": [f.to_string_lossy()]}));
        let id = m["media"][0]["media"].as_str().or(m["imported"][0].as_str()).or(m["ids"][0].as_str()).map(String::from).unwrap_or_else(|| {
            let p = self.app.engine.project();
            let m = p.media.values().find(|m| m.name.starts_with(name)).unwrap();
            format!("media:{}", m.id)
        });
        let s = self.seq();
        let n: usize = track[1..].parse().unwrap();
        for _ in s.audio.len()..n {
            self.run("track", json!({"op": "add", "kind": "audio"}));
        }
        let media = self.app.engine.project().media.values().find(|m| format!("media:{}", m.id) == id).unwrap().id;
        let t = self.seq().audio[n - 1].clone();
        let start = t.end();
        let clip = self
            .app
            .engine
            .doc
            .edit("lay", "", |p| {
                let id = p.new_id();
                let dur = Time::from_scale((x.len() / channels as usize) as i64, SR as i64);
                let sid = p.active_sequence;
                p.track_mut(sid, t.id)?.clips.push(Arc::new(Clip { id, media, name: name.into(), start, dur, ..Default::default() }));
                Ok(id)
            })
            .unwrap();
        format!("clip:{clip}")
    }
    fn seq(&self) -> SequenceRef {
        self.app.engine.project().active().unwrap().clone()
    }
    fn mix(&self, secs: f64) -> Vec<f32> {
        let p = self.app.engine.project();
        let s = p.active().unwrap().clone();
        pn_audio::offline::render_range(&p, &s, SR, (0, (secs * SR as f64) as i64), &*self.app.engine.sound.assets, &pn_audio::RenderOpts::offline(), &mut |_| true).unwrap()
    }
    fn lufs(&self, target: &str) -> f64 {
        self.run("audio_measure", json!({"op": "loudness", "target": target}))["integrated_lufs"].as_f64().unwrap_or(-99.0)
    }
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| *v as f64 * *v as f64).sum::<f64>() / x.len().max(1) as f64).sqrt()
}
fn null_db(a: &[f32], b: &[f32]) -> f64 {
    let d: Vec<f32> = a.iter().zip(b).map(|(x, y)| x - y).collect();
    20.0 * (rms(&d) / rms(a).max(1e-12)).max(1e-12).log10()
}
fn noise(seed: u64, amp: f32, n: usize) -> Vec<f32> {
    let mut r = pn_audio::dsp::math::Rng(seed);
    (0..n).map(|_| r.gauss() * amp).collect()
}
/// Syllables: bursts of a buzzing voice with pauses.
fn voice(secs: f64, amp: f64) -> Vec<f32> {
    (0..(secs * SR as f64) as usize)
        .map(|i| {
            let t = i as f64 / SR as f64;
            let word = (t % 3.0) < 2.2;
            let syl = (2.0 * std::f64::consts::PI * 4.0 * t).sin().max(0.0);
            let f0 = 120.0 + 15.0 * (t * 2.1).sin();
            let buzz: f64 = (1..24).map(|h| (2.0 * std::f64::consts::PI * f0 * h as f64 * t).sin() / h as f64 * if (3..10).contains(&h) { 1.6 } else { 1.0 }).sum();
            (if word { buzz * syl * amp } else { 0.0 }) as f32
        })
        .collect()
}
/// A song at 120: chords, kick, hat.
fn song(secs: f64) -> Vec<f32> {
    let chords = [[220.0, 277.2, 329.6], [196.0, 246.9, 293.7], [174.6, 220.0, 261.6], [164.8, 207.7, 246.9]];
    let mut r = pn_audio::dsp::math::Rng(3);
    let n = (secs * SR as f64) as usize;
    (0..n)
        .map(|i| {
            let t = i as f64 / SR as f64;
            let bar = (t / 2.0) as usize;
            let into = t % 0.5;
            let pad: f64 = chords[bar % 4].iter().map(|f| (2.0 * std::f64::consts::PI * f * t).sin()).sum::<f64>() * 0.05;
            let kick = (2.0 * std::f64::consts::PI * (50.0 + 80.0 * (-into * 30.0).exp()) * into).sin() * (-into * 14.0).exp() * if (t / 0.5) as usize % 4 == 0 { 0.6 } else { 0.4 };
            let hat = if t % 0.25 < 0.02 { r.gauss() as f64 * 0.06 } else { 0.0 };
            (pad + kick + hat) as f32
        })
        .collect()
}
fn stereo(x: &[f32]) -> Vec<f32> {
    x.iter().flat_map(|v| [*v, *v * 0.8]).collect()
}

#[test]
fn a_bounce_nulls_against_what_was_heard() {
    let r = Rig::new("bounce");
    let c = r.lay("A1", "one", &stereo(&song(4.0)), 2);
    let d = r.lay("A2", "two", &voice(4.0, 0.1), 1);
    r.run("fx", json!({"op": "add", "target": c, "type": "compressor", "values": {"threshold": -30}}));
    r.run("fx", json!({"op": "add", "target": c, "type": "reverb", "values": {"mix": 30}}));
    r.run("param_set", json!({"target": c, "values": {"volume": -4, "pan": 20, "fade_in": "12f"}}));
    r.run("param_set", json!({"target": "track:A1", "values": {"eq_on": true, "eq2_gain": 4, "volume": -2}}));
    let before = r.mix(4.0);
    let rev = r.app.engine.doc.revision();
    let o = r.run("audio_process", json!({"op": "bounce", "clips": [c]}));
    assert!(o["bounced"][0]["path"].as_str().unwrap().contains("Bounces"), "{o}");
    let k = r.seq().clip(c[5..].parse().unwrap()).unwrap().clone();
    assert!(k.afx.is_empty() && k.audio.is_empty() && k.fade_in == Time::ZERO);
    let after = r.mix(4.0);
    assert!(null_db(&before, &after) < -100.0, "{}", null_db(&before, &after));
    // one step, and back
    r.app.engine.doc.undo();
    assert!(null_db(&before, &r.mix(4.0)) < -200.0 && r.app.engine.doc.revision() > rev);
    // a track with its strip to a new track
    let o = r.run("audio_process", json!({"op": "bounce", "target": "track:A1", "from": "0", "to": "4"}));
    assert_eq!((o["track"].as_str(), o["muted"].as_str()), (Some("A3"), Some("track:A1")), "{o}");
    assert!(null_db(&before, &r.mix(4.0)) < -100.0, "{}", null_db(&before, &r.mix(4.0)));
    r.app.engine.doc.undo();
    // a bus with an effect that is late
    r.run("audio_bus", json!({"op": "add", "name": "Sub", "sources": ["A1", "A2"]}));
    r.run("fx", json!({"op": "add", "target": "bus:Sub", "type": "limiter", "values": {"lookahead": 5, "ceiling": -12}}));
    let with_bus = r.mix(4.0);
    let o = r.run("audio_process", json!({"op": "bounce", "target": "bus:Sub", "from": "0", "to": "4"}));
    assert_eq!(o["muted"], "bus:B1", "{o}");
    assert!(null_db(&with_bus, &r.mix(4.0)) < -100.0, "{}", null_db(&with_bus, &r.mix(4.0)));
    r.app.engine.doc.undo();
    let o = r.run("audio_process", json!({"op": "bounce", "target": "master", "from": "0", "to": "4"}));
    assert!(null_db(&with_bus, &r.mix(4.0)) < -200.0, "the mix is not heard twice: {o}");
    // rehearsed it is told and not done
    let n = r.app.project().media.len();
    let o = r.run("audio_process", json!({"op": "bounce", "clips": [d], "dry_run": true}));
    assert!(o["done"] == false && r.app.project().media.len() == n, "{o}");
}
#[test]
fn presets_bring_every_kind_to_its_loudness() {
    let r = Rig::new("preset");
    for (i, (kind, x, place)) in [("dialogue", voice(12.0, 0.02), 0.0), ("music", song(12.0), -4.0), ("sfx", noise(4, 0.3, SR as usize * 6), -5.0), ("ambience", noise(5, 0.01, SR as usize * 10), -14.0)].into_iter().enumerate() {
        let c = r.lay(&format!("A{}", i + 1), kind, &x, 1);
        let o = r.run("audio_process", json!({"op": "type_preset", "clips": [c], "type": kind}));
        let t = format!("track:A{}", i + 1);
        let (want, got) = (-14.0 + place, r.lufs(&t));
        let target = o["target_lufs"].as_f64().unwrap();
        assert!((got - target).abs() < 0.3, "{kind}: {got} instead of {target} ({want})");
        assert!(!r.seq().audio[i].clips[0].afx.is_empty());
    }
}
#[test]
fn an_automatic_mix_meets_its_target_and_ducks_the_music() {
    let r = Rig::new("automix");
    r.lay("A1", "talk", &voice(24.0, 0.04), 1);
    r.lay("A2", "tune", &song(24.0), 1);
    r.run("track", json!({"op": "set", "track": "A2", "values": {"name": "Music"}}));
    r.run("track", json!({"op": "set", "track": "A1", "values": {"name": "VO"}}));
    let o = r.run("audio_process", json!({"op": "auto_mix", "level": -16}));
    assert!((r.lufs("master") + 16.0).abs() < 0.5, "{} {o}", r.lufs("master"));
    let kinds: Vec<&str> = o["tracks"].as_array().unwrap().iter().map(|t| t["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["dialogue", "music"], "{o}");
    let m = schemas::track_audio();
    let s = r.seq();
    assert!(s.audio[1].audio.float(m, "duck_on", Time::ZERO) > 0.5 && pn_model::duck::source(&s.audio[1].audio) == Some(s.audio[0].id));
    // speech lies above the music where somebody speaks
    let solo = |i: usize, from: f64, to: f64, duck: bool| {
        let p = r.app.engine.project();
        let mut q = (*p).clone();
        let sid = q.active_sequence;
        let keep = q.seq(sid).unwrap().audio[i].id;
        let s = q.seq_mut(sid).unwrap();
        // ducking hears the voice although it is not in the sum
        for t in &mut s.audio {
            let t = Arc::make_mut(t);
            t.feed.sends_only = t.id != keep;
            if !duck {
                t.audio.set_f(m, "duck_on", 0.0).unwrap();
            }
        }
        let q = Arc::new(q);
        let s = q.seq(sid).unwrap().clone();
        let a = &*r.app.engine.sound.assets;
        let x = pn_audio::offline::render_range(&q, &s, SR, ((from * 48000.0) as i64, (to * 48000.0) as i64), a, &pn_audio::RenderOpts::offline(), &mut |_| true).unwrap();
        pn_audio::analysis::measure::measure(&x, SR).loudness.integrated
    };
    // 6 LU below the voice, and 10 dB more while somebody speaks
    let place = solo(0, 0.0, 24.0, true) - solo(1, 0.0, 24.0, false);
    assert!((place - 6.0).abs() < 1.0, "{place} {o}");
    let ducked = solo(1, 3.2, 5.0, false) - solo(1, 3.2, 5.0, true);
    assert!((ducked - 10.0).abs() < 1.5, "{ducked} {o}");
    r.app.engine.doc.undo();
    assert_eq!(r.seq().master.float(m, "volume", Time::ZERO), 0.0);
}
/// Loudness of one strip alone, through its own processing, as the automatic mix left it (ducking off).
fn alone(r: &Rig, i: usize, secs: f64) -> f64 {
    let m = schemas::track_audio();
    let p = r.app.engine.project();
    let mut q = (*p).clone();
    let sid = q.active_sequence;
    let keep = q.seq(sid).unwrap().audio[i].id;
    let s = q.seq_mut(sid).unwrap();
    s.master_muted = false;
    for t in &mut s.audio {
        let t = Arc::make_mut(t);
        t.feed.sends_only = t.id != keep;
        t.audio.set_f(m, "duck_on", 0.0).unwrap();
    }
    let q = Arc::new(q);
    let s = q.seq(sid).unwrap().clone();
    let x = pn_audio::offline::render_range(&q, &s, SR, (0, (secs * SR as f64) as i64), &*r.app.engine.sound.assets, &pn_audio::RenderOpts::offline(), &mut |_| true).unwrap();
    pn_audio::analysis::measure::measure(&x, SR).loudness.integrated as f64
}
/// aud-auto-mix: what a track is, is told by what is heard of it (no name says it): a voice that is silent most of the time, music, hits, a place; a track that
/// is silent, a track that is muted are left out. What is put on them is what belongs to their kind, and each is where its kind is in the mix.
#[test]
fn tracks_are_told_by_what_is_heard_of_them() {
    let r = Rig::new("kinds");
    // a voice for ten of thirty seconds
    let b = pn_testgen::audio::voice::narration("en", &pn_testgen::audio::voice::EN, 0.25).0;
    let mut talk: Vec<f32> = b.interleaved().as_chunks::<2>().0.iter().map(|x| (x[0] + x[1]) * 0.5).take(SR as usize * 10).collect();
    talk.resize(SR as usize * 30, 0.0);
    // hits at no beat
    let mut hits = vec![0.0f32; SR as usize * 30];
    for (k, (t, n)) in [(1.3, "whoosh"), (4.9, "impact"), (9.7, "shutter"), (14.2, "whoosh_fast"), (20.4, "impact"), (25.1, "click")].into_iter().enumerate() {
        let x = pn_testgen::audio::sfx::make(n, k as u64).interleaved();
        for (i, f) in x.as_chunks::<2>().0.iter().enumerate() {
            if let Some(v) = hits.get_mut((t * SR as f64) as usize + i) {
                *v += (f[0] + f[1]) * 0.5
            }
        }
    }
    let place: Vec<f32> = pn_testgen::audio::ambience::ambience("wind", 30.0, 3).interleaved().as_chunks::<2>().0.iter().map(|x| (x[0] + x[1]) * 0.5).take(SR as usize * 30).collect();
    r.lay("A1", "one", &talk, 1);
    r.lay("A2", "two", &song(30.0), 1);
    r.lay("A3", "three", &hits, 1);
    r.lay("A4", "four", &place, 1);
    r.lay("A5", "five", &vec![0.0; SR as usize * 30], 1);
    r.lay("A6", "six", &song(30.0), 1);
    r.run("track", json!({"op": "set", "track": "A6", "values": {"muted": true}}));
    let before = r.seq();
    let o = r.run("audio_process", json!({"op": "auto_mix", "level": -16}));
    let told: Vec<(String, String)> = o["tracks"].as_array().unwrap().iter().map(|t| (t["track"].as_str().unwrap().to_string(), t["kind"].as_str().unwrap().to_string())).collect();
    let want = [("A1", "dialogue"), ("A2", "music"), ("A3", "sfx"), ("A4", "ambience")].map(|(a, b)| (a.to_string(), b.to_string()));
    assert_eq!(told, want, "{o}");
    assert!((r.lufs("master") + 16.0).abs() < 0.5, "{o}");
    // processing of their kind: the voice has an equaliser and a compressor, nothing else has
    let m = schemas::track_audio();
    let s = r.seq();
    let is = |i: usize, p: &str| s.audio[i].audio.float(m, p, Time::ZERO);
    for p in ["eq_on", "comp_on"] {
        assert!(is(0, p) > 0.5 && (1..6).all(|i| is(i, p) < 0.5), "{p}");
    }
    assert!(is(1, "duck_on") > 0.5 && [0, 2, 3, 4, 5].iter().all(|i| is(*i, "duck_on") < 0.5));
    // the balance: hits 5, a place 14 below the voice
    let v = alone(&r, 0, 30.0);
    for (i, below) in [(2, 5.0), (3, 14.0)] {
        let d = v - alone(&r, i, 30.0);
        assert!((d - below).abs() < 1.0, "A{}: {d} below the voice, not {below} {o}", i + 1);
    }
    // what was silent, and what was muted, is as it was
    for i in [4, 5] {
        assert!(s.audio[i].audio == before.audio[i].audio && is(i, "volume") == 0.0, "A{}", i + 1);
    }
}
/// aud-auto-mix: the equaliser and the compressor of a voice do what they are for, and what the automatic mix set is ordinary: turned by hand it stays turned and is
/// heard, run once more it is where it was, one step takes it all back.
#[test]
fn an_automatic_mix_is_the_work_of_a_hand() {
    let r = Rig::new("hand");
    // words twelve decibels apart, over a rumble
    let mut talk = voice(24.0, 0.05);
    for (i, v) in talk.iter_mut().enumerate() {
        let t = i as f64 / SR as f64;
        let loud = if (t / 6.0) as usize % 2 == 0 { 1.0 } else { 0.25 };
        *v = *v * loud as f32 + 0.05 * (2.0 * std::f64::consts::PI * 40.0 * t).sin() as f32;
    }
    r.lay("A1", "talk", &talk, 1);
    r.lay("A2", "tune", &song(24.0), 1);
    r.run("track", json!({"op": "set", "track": "A1", "values": {"name": "VO"}}));
    r.run("track", json!({"op": "set", "track": "A2", "values": {"name": "Music"}}));
    let before = r.seq();
    // what is heard of the voice alone: the rumble, and the loud words over the quiet ones
    let strip = |r: &Rig, set: &[(&str, f32)]| -> Vec<f32> {
        let p = r.app.engine.project();
        let mut q = (*p).clone();
        let sid = q.active_sequence;
        let s = q.seq_mut(sid).unwrap();
        let keep = s.audio[0].id;
        for t in &mut s.audio {
            let t = Arc::make_mut(t);
            t.feed.sends_only = t.id != keep;
        }
        for (k, v) in set {
            Arc::make_mut(&mut s.audio[0]).audio.set_f(schemas::track_audio(), k, *v).unwrap();
        }
        s.master = Default::default();
        let q = Arc::new(q);
        let s = q.seq(sid).unwrap().clone();
        pn_audio::offline::render_range(&q, &s, SR, (0, SR as i64 * 24), &*r.app.engine.sound.assets, &pn_audio::RenderOpts::offline(), &mut |_| true).unwrap().iter().step_by(2).copied().collect()
    };
    let tone = |x: &[f32], f: f64| {
        let (mut a, mut b) = (0.0f64, 0.0f64);
        for (i, v) in x.iter().enumerate() {
            let w = 2.0 * std::f64::consts::PI * f * i as f64 / SR as f64;
            a += *v as f64 * w.cos();
            b += *v as f64 * w.sin();
        }
        20.0 * ((a * a + b * b).sqrt() / x.len() as f64).log10()
    };
    let words = |x: &[f32]| rms(&x[SR as usize * 7..SR as usize * 10]) / rms(&x[SR as usize..SR as usize * 4]);
    let o = r.run("audio_process", json!({"op": "auto_mix", "level": -16}));
    // each of them against the same strip without it (the other as it is)
    let cut = tone(&strip(&r, &[("comp_on", 0.0)]), 40.0) - tone(&strip(&r, &[("comp_on", 0.0), ("eq_on", 0.0)]), 40.0);
    assert!(cut < -9.0 && cut > -15.0, "the rumble goes down by {cut} {o}");
    let (a, b) = (20.0 * words(&strip(&r, &[("comp_on", 0.0)])).log10(), 20.0 * words(&strip(&r, &[])).log10());
    assert!(a < -5.0 && b > a + 2.0, "loud words over quiet ones: {a} dB without it, and {b} with it");
    // ordinary: the fader turned by hand is heard
    let vol = |r: &Rig, i: usize| r.seq().audio[i].audio.float(schemas::track_audio(), "volume", Time::ZERO);
    let m1 = vol(&r, 1);
    let heard = alone(&r, 1, 24.0);
    r.run("param_set", json!({"target": "track:A2", "values": {"volume": m1 - 4.0}}));
    assert!((alone(&r, 1, 24.0) - heard + 4.0).abs() < 0.2);
    // run once more: back to where it was
    let o2 = r.run("audio_process", json!({"op": "auto_mix", "level": -16}));
    assert!((vol(&r, 1) - m1).abs() < 0.6, "{o} {o2}");
    assert!((r.lufs("master") + 16.0).abs() < 0.5);
    r.app.engine.doc.undo();
    r.app.engine.doc.undo();
    r.app.engine.doc.undo();
    assert_eq!(r.seq(), before, "taken back");
}
#[test]
fn music_is_cut_to_a_length_on_its_beats() {
    let r = Rig::new("music");
    let c = r.lay("A1", "song", &stereo(&song(80.0)), 2);
    let o = r.run("audio_process", json!({"op": "fit_music", "clips": [c], "dur": "41"}));
    let s = r.seq();
    let clips = &s.audio[0].clips;
    assert!(clips.len() >= 2, "{o}");
    assert_eq!(clips.last().unwrap().end(), Time::SECOND * 41);
    assert!(clips.windows(2).all(|w| w[0].end() == w[1].start));
    // seams lie on beats of the song and are without clicks
    for k in &clips[1..] {
        let beat = k.src_in.secs() / 0.5;
        assert!((beat - beat.round()).abs() * 0.5 < 0.012, "{}", k.src_in.secs());
    }
    let x = r.mix(41.0);
    let l: Vec<f32> = x.iter().step_by(2).copied().collect();
    let rough = |a: &[f32]| a.windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).abs()).fold(0.0f32, f32::max);
    let whole = rough(&l);
    for k in &clips[1..] {
        let at = (k.start.secs() * 48000.0) as usize;
        assert!(rough(&l[at - 2000..at + 2000]) <= whole * 1.001);
    }
    r.app.engine.doc.undo();
    assert_eq!(r.seq().audio[0].clips.len(), 1);
    let e = format!("{:#}", r.call("audio_process", json!({"op": "fit_music", "clips": [c], "dur": "0.5"})).unwrap_err());
    assert!(e.contains("cannot be cut"), "{e}");
    // beats as markers
    let o = r.run("audio_process", json!({"op": "beats", "clips": [c], "every": "bar"}));
    assert!((o["clips"][0]["bpm"].as_f64().unwrap() - 120.0).abs() < 0.5, "{o}");
    let n = r.seq().audio[0].clips[0].markers.len();
    assert!((38..=41).contains(&n), "{n}");
    r.run("audio_process", json!({"op": "beats", "clips": [c]}));
    let s = r.seq();
    let m = &s.audio[0].clips[0].markers;
    assert!((155..=161).contains(&m.len()), "{}", m.len());
    assert!(m.iter().all(|m| { let b = m.t.secs() / 0.5; (b - b.round()).abs() * 0.5 < 0.02 }));
}
/// aud-music-retime: the last sound of a song is the last sound of every way to cut it, at its full length, whatever the length; other ways are other cuts and exactly
/// as long; what is marked and what is keyed on the song stays where it is heard.
#[test]
fn a_song_is_re_cut_with_its_end_and_in_other_ways() {
    let r = Rig::new("recut");
    // a song that ends in a hit that nothing else has (a burst of noise of half a second, high), and begins with another
    let mut x = song(80.0);
    let mut noise_of = pn_audio::dsp::math::Rng(21);
    let mut hit = |x: &mut Vec<f32>, at: f64| {
        let mut was = 0.0f32;
        for i in 0..SR as usize / 2 {
            let t = i as f64 / SR as f64;
            let n = noise_of.gauss();
            // (high: the difference of neighbours)
            x[(at * SR as f64) as usize + i] += (n - was) * 0.2 * (-t * 6.0).exp() as f32;
            was = n;
        }
    };
    hit(&mut x, 79.5);
    hit(&mut x, 0.02);
    let c = r.lay("A1", "song", &stereo(&x), 2);
    let old = r.seq();
    // how much of it is high: the level of the differences of neighbours
    let high = |y: &[f32]| rms(&y.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>());
    let plain = stereo(&x);
    let left: Vec<f32> = plain.iter().step_by(2).copied().collect();
    let end_before = high(&left[left.len() - SR as usize / 2..]);
    let body = high(&left[left.len() / 2..left.len() / 2 + SR as usize * 3]);
    assert!(end_before > 4.0 * body, "{end_before} {body}");
    for dur in [30.0f64, 41.0, 47.4, 60.8, 100.0] {
        r.run("audio_process", json!({"op": "fit_music", "clips": [c], "dur": dur.to_string()}));
        let l: Vec<f32> = r.mix(dur).iter().step_by(2).copied().collect();
        let s = r.seq();
        let last = s.audio[0].clips.last().unwrap().clone();
        assert!((s.audio[0].end().secs() - dur).abs() < 0.021 && last.fade_out <= Time::SECOND, "{dur}");
        // the last media sample that is heard is the last of the song (its speed is close to its own)
        let end = last.src_in + last.source_span();
        assert!((end.secs() - 80.0).abs() < 0.03, "{dur}: the last piece ends at {} s of it", end.secs());
        let e = high(&l[l.len() - SR as usize / 2 - 200..l.len() - 200]);
        assert!((0.6..1.4).contains(&(e / end_before)), "{dur}: the last hit is {e}, it was {end_before}");
        assert!(high(&l[l.len() - SR as usize * 4..l.len() - SR as usize]) < end_before * 0.5, "{dur}: it is where it was");
        r.app.engine.doc.undo();
    }
    // a hit in the first second is the first sound too, with no seam before it
    r.run("audio_process", json!({"op": "fit_music", "clips": [c], "dur": "41"}));
    let l: Vec<f32> = r.mix(41.0).iter().step_by(2).copied().collect();
    assert!(high(&l[0..SR as usize / 2]) > 2.0 * high(&l[SR as usize * 2..SR as usize * 5 / 2]));
    r.app.engine.doc.undo();
    // other ways: another cut, as long, and only as many as there are
    let mut seams: Vec<Vec<i64>> = vec![];
    for way in 0..3 {
        let o = r.run("audio_process", json!({"op": "fit_music", "clips": [c], "dur": "41", "way": way}));
        let s = r.seq();
        assert!((s.audio[0].end().secs() - 41.0).abs() < 0.021 && o["cut_at_end_s"].as_f64().unwrap() == 0.0, "way {way}: {o}");
        seams.push(s.audio[0].clips[1..].iter().map(|k| k.src_in.to_scale(1000)).collect());
        r.app.engine.doc.undo();
    }
    // (other cuts, not the same one a beat later: two seconds apart somewhere, or of another number)
    for (i, j) in [(0, 1), (0, 2), (1, 2)] {
        let (a, b) = (&seams[i], &seams[j]);
        assert!(a.len() != b.len() || a.iter().zip(b).any(|(x, y)| (x - y).abs() > 2000), "{i} and {j}: {seams:?}");
    }
    let e = format!("{:#}", r.call("audio_process", json!({"op": "fit_music", "clips": [c], "dur": "41", "way": 5000})).unwrap_err());
    assert!(e.contains("way") || e.contains("cannot be cut"), "{e}");
    // marks and keys: a marker of the song is where its sound is, the keys stay on the timeline
    let id: Id = c.trim_start_matches("clip:").parse().unwrap();
    let sa = schemas::clip_audio();
    r.app
        .engine
        .doc
        .edit("dress", "", |p| {
            let sid = p.active_sequence;
            let ids: Vec<Id> = (0..4).map(|_| p.new_id()).collect();
            let k = p.clip_mut(sid, id)?;
            for (i, t) in [2.0, 30.0, 61.0, 78.0].iter().enumerate() {
                k.markers.push(Marker { id: ids[i], t: Time::from_secs(*t), name: format!("m{i}"), ..Default::default() });
            }
            k.audio.set_keys(sa, "volume", vec![Keyframe::new(Time::ZERO, 0.0), Keyframe::new(Time::from_secs(40.0), -40.0)])?;
            Ok(())
        })
        .unwrap();
    let was = r.seq();
    r.run("audio_process", json!({"op": "fit_music", "clips": [c], "dur": "41"}));
    let s = r.seq();
    let at = |k: &Clip, t: Time| k.audio.float(sa, "volume", k.local_time(t));
    let old = was.audio[0].clips[0].clone();
    for t in [1.0, 9.0, 20.0, 33.0, 40.0] {
        let k = s.audio[0].clips.iter().find(|k| Time::from_secs(t) >= k.start && Time::from_secs(t) < k.end()).unwrap();
        let (a, b) = (at(k, Time::from_secs(t)), at(&old, Time::from_secs(t)));
        assert!((a - b).abs() < 0.05, "at {t} s: {a} dB, {b} on the song as it was");
    }
    for k in &s.audio[0].clips {
        for m in &k.markers {
            let heard = k.src_in + Time(((m.t - k.key_origin).0 as f64 * k.speed) as i64);
            let want: f64 = [2.0, 30.0, 61.0, 78.0][m.name[1..].parse::<usize>().unwrap()];
            assert!((heard.secs() - want).abs() < 0.05, "{}: at {} of the song", m.name, heard.secs());
            // (and on the piece that plays it)
            assert!(m.t >= k.key_origin && m.t < k.key_origin + k.dur, "{}: at {:?} of a piece of {:?}", m.name, m.t, k.dur);
        }
    }
    let ids: Vec<Id> = s.audio[0].clips.iter().flat_map(|k| k.markers.iter().map(|m| m.id)).collect();
    assert!(ids.len() >= 2 && ids.len() == ids.iter().collect::<std::collections::HashSet<_>>().len(), "{ids:?}");
    r.app.engine.doc.undo();
    assert_eq!(r.seq(), was, "one step");
    let _ = old;
}
/// aud-music-retime: where there is no room, on what is locked, on a clip that was retimed, with no beat, with a picture: refused, and what stands there stays.
#[test]
fn a_song_is_not_re_cut_where_it_cannot_be() {
    let r = Rig::new("norecut");
    let c = r.lay("A1", "song", &stereo(&song(60.0)), 2);
    let t = r.lay("A1", "tail", &stereo(&song(6.0)), 2);
    let was = r.seq();
    for (v, word) in [
        (json!({"op": "fit_music", "clips": [c], "dur": "90"}), "room"),
        (json!({"op": "fit_music", "clips": [c], "dur": "0.3"}), "cannot be cut"),
        (json!({"op": "fit_music", "clips": [c, t], "dur": "30"}), "one clip"),
        (json!({"op": "fit_music", "clips": [t], "dur": "30"}), ""),
    ] {
        let o = r.call("audio_process", v.clone());
        if word.is_empty() && o.is_ok() {
            r.app.engine.doc.undo();
        } else {
            let e = format!("{:#}", o.unwrap_err());
            assert!(e.contains(word), "{v}: {e}");
        }
        assert_eq!(r.seq(), was, "{v}");
    }
    // retimed: it says so
    let id: Id = c.trim_start_matches("clip:").parse().unwrap();
    r.run("speed", json!({"op": "set", "clips": [c], "speed": 1.2}));
    let e = format!("{:#}", r.call("audio_process", json!({"op": "fit_music", "clips": [c], "dur": "30"})).unwrap_err());
    assert!(e.contains("retimed"), "{e}");
    r.app.engine.doc.undo();
    // locked
    r.run("track", json!({"op": "set", "track": "A1", "values": {"locked": true}}));
    let was = r.seq();
    let e = format!("{:#}", r.call("audio_process", json!({"op": "fit_music", "clips": [c], "dur": "30"})).unwrap_err());
    assert!(e.to_lowercase().contains("lock"), "{e}");
    assert_eq!(r.seq(), was);
    let _ = id;
}
/// aud-beats: the grid of a song whose tempo changes, of a clip that begins in the middle of it and of the timeline: on its beats, the bars on the kicks
/// that are loudest, and the tempi are told with where they begin.
#[test]
fn beats_follow_a_song_that_changes_its_tempo() {
    let r = Rig::new("tempi");
    // 20 s at 100, 20 s at 132: a kick on every beat, louder on the first of four
    let (mut x, mut at) = (vec![0.0f32; SR as usize * 40], vec![]);
    let mut n = noise(4, 0.2, SR as usize);
    for (from, bpm) in [(0.0, 100.0), (20.0, 132.0)] {
        let mut k = 0;
        while k as f64 * 60.0 / bpm < 19.99 {
            let t: f64 = from + k as f64 * 60.0 / bpm;
            at.push((t, k % 4 == 0));
            let i = (t * SR as f64) as usize;
            for j in 0..9000.min(x.len() - i) {
                let u = j as f64 / SR as f64;
                x[i + j] += ((std::f64::consts::TAU * (50.0 * u + 1.5 * (1.0 - (-u * 60.0).exp()))).sin() * (-u * 16.0).exp()) as f32 * if k % 4 == 0 { 0.8 } else { 0.45 };
            }
            let h = i + (30.0 / bpm * SR as f64) as usize;
            for j in 0..1200.min(x.len().saturating_sub(h)) {
                x[h + j] += n[j] * 0.4 * (-(j as f32) / 300.0).exp();
            }
            n.rotate_left(777);
            k += 1
        }
    }
    let c = r.lay("A1", "changes", &stereo(&x), 2);
    // 3 s into the song, 2 s into the timeline
    r.run("audio_process", json!({"op": "beats", "clips": [c]}));
    let id = r.seq().audio[0].clips[0].id;
    let sid = r.app.engine.project().active_sequence;
    r.app.engine.doc.edit("cut", "", |p| { let k = p.clip_mut(sid, id)?; (k.start, k.key_origin, k.src_in, k.dur) = (Time::SECOND * 2, Time::ZERO, Time::SECOND * 3, Time::SECOND * 34); Ok(()) }).unwrap();
    let o = r.run("audio_process", json!({"op": "beats", "clips": [c]}));
    let k = r.seq().audio[0].clips[0].clone();
    let found: Vec<(f64, bool)> = k.markers.iter().map(|m| ((k.start + m.t - k.key_origin).secs(), !m.name.is_empty())).collect();
    let want: Vec<(f64, bool)> = at.iter().filter(|b| b.0 >= 3.0 && b.0 < 37.0).map(|b| (b.0 - 1.0, b.1)).collect();
    let near = |v: &[(f64, bool)], t: f64| v.iter().any(|x| (x.0 - t).abs() <= 0.02);
    let (hit, right) = (want.iter().filter(|w| near(&found, w.0)).count(), found.iter().filter(|w| near(&want, w.0)).count());
    println!("{:?}\n{:?}", &found[..6], &want[..6]);
    let f = 2.0 * hit as f64 / (want.len() + found.len()) as f64;
    assert!(f >= 0.95 && right == hit, "F {f}: {hit} of {}, {right} of {}", want.len(), found.len());
    // nothing of it lies outside of the clip
    assert!(found.iter().all(|x| x.0 >= 2.0 && x.0 <= 36.0));
    let bars: Vec<f64> = found.iter().filter(|x| x.1).map(|x| x.0).collect();
    let first: Vec<f64> = want.iter().filter(|x| x.1).map(|x| x.0).collect();
    let on = bars.iter().filter(|b| first.iter().any(|w| (w - **b).abs() <= 0.02)).count();
    assert!(on * 10 >= bars.len() * 9, "{on} of {} bars begin on a loud one", bars.len());
    let t = o["clips"][0]["tempo_changes"].as_array().unwrap_or_else(|| panic!("{o}"));
    let of = |i: usize| (t[i]["from_s"].as_f64().unwrap(), t[i]["bpm"].as_f64().unwrap());
    assert!(of(0).0 == 0.0 && (of(0).1 - 100.0).abs() < 1.0, "{o}");
    let (s, b) = of(t.len() - 1);
    assert!((s - 20.0).abs() < 1.5 && (b - 132.0).abs() < 1.5, "{o}");
    // one that does not change says nothing of changes
    assert_eq!(o["clips"][0]["beats_per_bar"], 4);
    let c = r.lay("A2", "steady", &stereo(&song(30.0)), 2);
    assert!(r.run("audio_process", json!({"op": "beats", "clips": [c], "mark": false}))["clips"][0].get("tempo_changes").is_none());
}
/// A song in three: told, its bars marked on every third beat, and alone when only bars are asked for.
#[test]
fn beats_of_a_song_in_three() {
    let r = Rig::new("three");
    let mut x = vec![0.0f32; SR as usize * 24];
    let beat = 60.0 / 108.0;
    let n = noise(4, 0.2, SR as usize);
    for k in 0..(23.5 / beat) as usize {
        let i = (k as f64 * beat * SR as f64) as usize;
        for j in 0..9000.min(x.len() - i) {
            let u = j as f64 / SR as f64;
            x[i + j] += ((std::f64::consts::TAU * (50.0 * u + 1.5 * (1.0 - (-u * 60.0).exp()))).sin() * (-u * 16.0).exp()) as f32 * if k % 3 == 0 { 0.8 } else { 0.4 };
        }
        let h = i + (beat * 0.5 * SR as f64) as usize;
        for j in 0..1200.min(x.len().saturating_sub(h)) {
            x[h + j] += n[(j + 777 * k) % n.len()] * 0.3 * (-(j as f32) / 300.0).exp();
        }
    }
    let c = r.lay("A1", "three", &stereo(&x), 2);
    let o = r.run("audio_process", json!({"op": "beats", "clips": [c]}));
    assert_eq!(o["clips"][0]["beats_per_bar"], 3, "{o}");
    let marks = |r: &Rig| -> Vec<(f64, bool)> { r.seq().audio[0].clips[0].markers.iter().map(|m| (m.t.secs(), !m.name.is_empty())).collect() };
    let all = marks(&r);
    assert!(all.len() >= 38, "{}", all.len());
    for (t, bar) in &all {
        let k = (t / beat).round();
        assert!((t - k * beat).abs() < 0.03 && *bar == (k as i64 % 3 == 0), "{t} is {}", if *bar { "a bar" } else { "a beat" });
    }
    r.run("audio_process", json!({"op": "beats", "clips": [c], "every": "bar"}));
    let bars = marks(&r);
    assert!(bars.iter().all(|b| b.1) && bars.len() == all.iter().filter(|m| m.1).count(), "{bars:?}");
}
#[test]
fn noise_is_learnt_from_a_place_without_signal() {
    let r = Rig::new("learn");
    let mut x = noise(9, 0.004, SR as usize * 3);
    x.extend(voice(6.0, 0.1).iter().zip(noise(10, 0.004, SR as usize * 6)).map(|(a, b)| a + b));
    let c = r.lay("A1", "noisy", &x, 1);
    let f = r.run("fx", json!({"op": "add", "target": c, "type": "noise_reduction", "values": {"reduction": 20}}))["fx"][0].as_str().unwrap().to_string();
    let before = rms(&r.mix(9.0)[2 * 48000..2 * 48000 * 2]);
    let o = r.run("audio_process", json!({"op": "learn_noise", "fx": f, "from": "0.2", "to": "2.8"}));
    assert!((o["noise_rms_dbfs"].as_f64().unwrap() + 48.0).abs() < 1.5, "{o}");
    let e = &r.seq().audio[0].clips[0].afx[0];
    assert!(!e.params.text("profile").is_empty() && e.params.float(schemas::audio_fx("noise_reduction").unwrap(), "adaptive", Time::ZERO) < 0.5);
    let after = rms(&r.mix(9.0)[2 * 48000..2 * 48000 * 2]);
    assert!(after < before * 1.05 && 20.0 * (after / 0.004).log10() < -15.0, "{before} {after}");
    let e = format!("{:#}", r.call("audio_process", json!({"op": "learn_noise", "fx": "fx:99999", "from": "0", "to": "1"})).unwrap_err());
    assert!(e.contains("no noise_reduction"), "{e}");
}
#[test]
fn the_sound_library_indexes_searches_and_lays_sounds_on_time() {
    // (other programs of tests have the shared one open)
    let _home = Home::new();
    let r = Rig::new("library");
    let lib = r.dir.join("SFX");
    std::fs::create_dir_all(lib.join("Impacts")).unwrap();
    // a hit whose loudest moment is 0.3 s in
    let mut hit = noise(2, 0.01, 24000);
    for (i, v) in hit[14400..15000].iter_mut().enumerate() {
        *v = 0.8 * (1.0 - i as f32 / 600.0);
    }
    wav(&lib.join("Impacts/Metal Hit 03.wav"), &hit, 1);
    wav(&lib.join("Rain_Light.wav"), &noise(3, 0.05, 96000), 1);
    let o = r.run("sound_library", json!({"op": "index", "paths": [lib.to_string_lossy()]}));
    assert!(o["added"] == 2, "{o}");
    let o = r.run("sound_library", json!({"op": "search", "text": "金属 hit", "folder": "Impacts"}));
    assert!(o["sounds"][0]["name"] == "Metal Hit 03", "{o}");
    let path = o["sounds"][0]["path"].as_str().unwrap().to_string();
    r.run("sound_library", json!({"op": "tag", "paths": [path], "add": ["big"], "favourite": true}));
    assert_eq!(r.run("sound_library", json!({"op": "search", "text": "big", "favourite": true}))["of"], 1);
    r.run("track", json!({"op": "add", "kind": "audio"}));
    let o = r.run("sound_library", json!({"op": "add", "path": path, "at": "2", "sync": "peak", "volume": -6}));
    assert!((o["peak_s"].as_f64().unwrap() - 0.3).abs() < 0.001, "{o}");
    let x = r.mix(3.0);
    let peak = x.iter().step_by(2).enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap().0;
    assert!((peak as f64 / 48000.0 - 2.0).abs() < 0.0005, "{}", peak as f64 / 48000.0);
    let root = r.run("sound_library", json!({"op": "state"}))["folders"].as_array().unwrap().iter().find(|f| f.as_str().unwrap().contains("pn-cmd-sound-library")).unwrap().clone();
    r.run("sound_library", json!({"op": "forget", "path": root}));
}
/// A WAV file with what recorders and libraries write into one: a broadcast description, an INFO list, the words of iXML.
fn described(path: &std::path::Path, x: &[f32], channels: u16, rate: u32, bext: &str, info: &str, ixml: &str) {
    let chunk = |id: &[u8; 4], b: &[u8]| -> Vec<u8> {
        let mut v = id.to_vec();
        v.extend((b.len() as u32).to_le_bytes());
        v.extend(b);
        if b.len() % 2 == 1 {
            v.push(0)
        }
        v
    };
    let mut b = vec![];
    let mut fmt = 1u16.to_le_bytes().to_vec();
    fmt.extend(channels.to_le_bytes());
    fmt.extend(rate.to_le_bytes());
    fmt.extend((rate * channels as u32 * 2).to_le_bytes());
    fmt.extend((channels * 2).to_le_bytes());
    fmt.extend(16u16.to_le_bytes());
    b.extend(chunk(b"fmt ", &fmt));
    if !bext.is_empty() {
        let mut d = bext.as_bytes().to_vec();
        d.resize(602, 0);
        b.extend(chunk(b"bext", &d));
    }
    if !info.is_empty() {
        let mut l = b"INFO".to_vec();
        l.extend(chunk(b"ICMT", info.as_bytes()));
        b.extend(chunk(b"LIST", &l));
    }
    if !ixml.is_empty() {
        b.extend(chunk(b"iXML", format!("<?xml version=\"1.0\"?><BWFXML><USER><KEYWORDS>{ixml}</KEYWORDS></USER></BWFXML>").as_bytes()));
    }
    b.extend(chunk(b"data", &x.iter().flat_map(|v| ((v * 32767.0) as i16).to_le_bytes()).collect::<Vec<_>>()));
    let mut f = b"RIFF".to_vec();
    f.extend((b.len() as u32 + 4).to_le_bytes());
    f.extend(b"WAVE");
    f.extend(b);
    std::fs::write(path, f).unwrap();
}
/// aud-sound-library: the table that a search gives is the index: of sixty sounds in folders, whatever is asked for, exactly those are told that lie there
/// and are so (by a list of their own), each with what it is; better places come first; and after files came, went and changed it is so again.
#[test]
fn the_table_of_a_search_is_the_index() {
    #[derive(Clone)]
    struct File {
        path: String,
        name: String,
        folder: String,
        secs: f64,
        ch: u64,
        rate: u64,
        text: String,
        tags: Vec<String>,
        fav: bool,
    }
    // (other programs of tests have the shared one open)
    let _home = Home::new();
    let r = Rig::new("table");
    let lib = r.dir.join("Table");
    let mut all: Vec<File> = vec![];
    let folders = ["", "Doors", "Doors/Wood", "Weather", "界面"];
    let names = ["Heavy Slam", "RainLight", "click_soft", "Thunder", "铃声", "Creak"];
    let words = ["", "recorded at the old mill", "kitchen, close", "tin roof"];
    for k in 0..60usize {
        let folder = folders[k % 5];
        std::fs::create_dir_all(lib.join(folder)).unwrap();
        let name = format!("{} {:02}", names[k % 6], k);
        let (ch, rate) = ([1u16, 2][k % 2], [44100u32, 48000, 96000][k % 3]);
        let secs = 0.1 + (k % 7) as f64 * 0.25;
        let text = words[k % 4];
        let path = lib.join(folder).join(format!("{name}.wav"));
        let x = noise(k as u64, 0.05, (secs * rate as f64).round() as usize * ch as usize);
        let (b, i, m) = match k % 3 { 0 => (text, "", ""), 1 => ("", text, ""), _ => ("", "", text) };
        described(&path, &x, ch, rate, b, i, m);
        all.push(File { path: path.to_string_lossy().into(), name, folder: folder.into(), secs, ch: ch as u64, rate: rate as u64, text: text.into(), tags: vec![], fav: false });
    }
    // (one whose name has what others only say of themselves)
    let path = lib.join("Weather/Kitchen Tap.wav");
    described(&path, &noise(71, 0.05, 14400), 1, 48000, "", "", "");
    all.push(File { path: path.to_string_lossy().into(), name: "Kitchen Tap".into(), folder: "Weather".into(), secs: 0.3, ch: 1, rate: 48000, text: String::new(), tags: vec![], fav: false });
    // what is no sound is none
    std::fs::write(lib.join("notes.txt"), "Heavy").unwrap();
    std::fs::write(lib.join(".hidden.wav"), "x").unwrap();
    std::fs::write(lib.join("Doors/broken.wav"), b"RIFFxxxxWAVE").unwrap();
    let root = lib.canonicalize().unwrap().to_string_lossy().into_owned();
    let here = lib.to_string_lossy().into_owned();
    let o = r.run("sound_library", json!({"op": "index", "paths": [here]}));
    assert_eq!((o["added"].as_u64(), o["failures"].as_u64()), (Some(61), Some(1)), "{o}");
    let search = |q: Value| -> Vec<Value> {
        let mut a = json!({"op": "search", "limit": 1000});
        a.as_object_mut().unwrap().extend(q.as_object().unwrap().clone().into_iter().filter(|x| x.1 != ""));
        let o = r.run("sound_library", a);
        let v: Vec<Value> = o["sounds"].as_array().unwrap().iter().filter(|s| s["path"].as_str().is_some_and(|p| p.starts_with(&here) || p.starts_with(&root))).cloned().collect();
        assert!(o["of"].as_u64().unwrap() as usize >= v.len());
        v
    };
    let compare = |all: &[File], q: Value, want: &dyn Fn(&File) -> bool| {
        let v = search(q.clone());
        let mut got: Vec<String> = v.iter().map(|s| s["name"].as_str().unwrap().to_string()).collect();
        got.sort();
        let mut exp: Vec<String> = all.iter().filter(|f| want(f)).map(|f| f.name.clone()).collect();
        exp.sort();
        assert_eq!(got, exp, "{q}");
        for s in &v {
            let f = all.iter().find(|f| f.name == s["name"]).unwrap();
            assert!(s["path"].as_str().unwrap().ends_with(&f.path[here.len()..]), "{s}");
            assert_eq!((s["folder"].as_str().unwrap(), s["channels"].as_u64().unwrap(), s["rate"].as_u64().unwrap()), (f.folder.as_str(), f.ch, f.rate), "{s}");
            assert!((s["seconds"].as_f64().unwrap() - f.secs).abs() <= 0.011, "{s}");
            assert!(s["text"].as_str().unwrap_or("").contains(&f.text), "{s}");
            assert_eq!(s["tags"].as_array().map_or(vec![], |t| t.iter().map(|x| x.as_str().unwrap().to_string()).collect::<Vec<_>>()), f.tags, "{s}");
            assert_eq!(s["favourite"] == json!(true), f.fav, "{s}");
        }
        v
    };
    // what a person marks
    for (k, tags, fav) in [(3usize, vec!["opener"], true), (10, vec!["soft", "opener"], false), (23, vec![], true)] {
        let mut a = json!({"op": "tag", "paths": [search(json!({"text": format!("{:02}", k)}))[0]["path"]], "favourite": fav});
        // (none is none: an empty list would be refused)
        if !tags.is_empty() {
            a["add"] = json!(tags)
        }
        r.run("sound_library", a);
        let f = all.iter_mut().find(|f| f.name.ends_with(&format!(" {k:02}"))).unwrap();
        f.tags = tags.iter().map(|t| t.to_string()).collect();
        f.fav = fav;
    }
    let low = |f: &File| format!("{} {} {} {}", f.name, f.folder, f.text, f.tags.join(" ")).to_lowercase();
    let has = |f: &File, w: &str| low(f).contains(w);
    let ask = |all: &[File]| {
        compare(all, json!({"text": ""}), &|_| true);
        for w in ["slam", "click", "roof", "kitchen", "mill", "opener", "soft", "weather", "wood", "nothing like it"] {
            compare(all, json!({"text": w}), &|f| has(f, w));
        }
        // every word, in any place
        compare(all, json!({"text": "heavy roof"}), &|f| has(f, "heavy") && has(f, "roof"));
        compare(all, json!({"text": "Doors CREAK kitchen"}), &|f| has(f, "doors") && has(f, "creak") && has(f, "kitchen"));
        // one language finds the other
        compare(all, json!({"text": "雨"}), &|f| has(f, "rain"));
        compare(all, json!({"text": "bell"}), &|f| has(f, "铃"));
        compare(all, json!({"text": "门 slam"}), &|f| (has(f, "door") || has(f, "门")) && has(f, "slam"));
        // what they are
        for (a, b) in [(0.1, 0.1), (0.35, 0.85), (1.0, 9.0), (0.0, 0.2)] {
            compare(all, json!({"longer": a, "shorter": b}), &|f| f.secs >= a - 1e-9 && f.secs <= b + 1e-9);
        }
        compare(all, json!({"channels": 1}), &|f| f.ch == 1);
        compare(all, json!({"channels": 2, "shorter": 0.5, "text": "thunder"}), &|f| f.ch == 2 && f.secs <= 0.5 && has(f, "thunder"));
        compare(all, json!({"favourite": true}), &|f| f.fav);
        for d in ["Doors", "Doors/Wood", "界面"] {
            compare(all, json!({"folder": d}), &|f| f.folder == d || f.folder.starts_with(&format!("{d}/")));
        }
    };
    ask(&all);
    // better places first: the name, then the folder, then the description
    let v = compare(&all, json!({"text": "wood"}), &|f| has(f, "wood"));
    assert!(v.iter().all(|s| s["folder"] == "Doors/Wood"));
    let v = search(json!({"text": "kitchen"}));
    assert!(v[0]["name"] == "Kitchen Tap" && v.len() > 10, "{v:?}");
    // a tag is as good as the name, and what is liked comes first of those
    let path = v.last().unwrap()["path"].clone();
    // (but for the one of the name that is liked too)
    r.run("sound_library", json!({"op": "tag", "paths": [path], "add": ["creak"], "favourite": true}));
    let liked: Vec<Value> = search(json!({"text": "creak", "favourite": true})).iter().map(|s| s["path"].clone()).filter(|p| *p != path).collect();
    r.run("sound_library", json!({"op": "tag", "paths": liked, "favourite": false}));
    let v = search(json!({"text": "creak"}));
    r.run("sound_library", json!({"op": "tag", "paths": liked, "favourite": true}));
    assert!(v[0]["path"] == path && v.len() == 11, "{v:?}");
    r.run("sound_library", json!({"op": "tag", "paths": [path], "remove": ["creak"], "favourite": false}));
    // a limit tells how many there are
    let o = r.run("sound_library", json!({"op": "search", "text": "thunder", "limit": 3}));
    assert!(o["sounds"].as_array().unwrap().len() == 3 && o["of"].as_u64().unwrap() >= 10, "{o}");
    // files come, go, change and move: looked at again, it is the index again, and what a person marked stays with its file
    std::fs::remove_file(&all[7].path).unwrap();
    all.remove(7);
    let at = all.iter().position(|f| f.name.ends_with(" 10")).unwrap();
    let f = all[at].clone();
    assert_eq!(f.tags.len(), 2);
    described(std::path::Path::new(&f.path), &noise(99, 0.05, 48000 * 2), 2, 48000, "new words of the well", "", "");
    all[at] = File { secs: 1.0, ch: 2, rate: 48000, text: "new words of the well".into(), ..f };
    let path = lib.join("Weather/Added 77.wav");
    described(&path, &noise(5, 0.1, 22050), 1, 44100, "", "roof again", "");
    all.push(File { path: path.to_string_lossy().into(), name: "Added 77".into(), folder: "Weather".into(), secs: 0.5, ch: 1, rate: 44100, text: "roof again".into(), tags: vec![], fav: false });
    let o = r.run("sound_library", json!({"op": "index", "paths": [here]}));
    assert_eq!((o["added"].as_u64(), o["updated"].as_u64(), o["gone"].as_u64()), (Some(1), Some(1), Some(1)), "{o}");
    ask(&all);
    compare(&all, json!({"text": "well"}), &|f| has(f, "well"));
    for x in r.run("sound_library", json!({"op": "state"}))["folders"].as_array().unwrap().iter().filter(|x| x.as_str().unwrap().ends_with("/Table")) {
        r.run("sound_library", json!({"op": "forget", "path": x}));
    }
    assert!(search(json!({"text": ""})).is_empty());
}
/// Onto the timeline: its start, its loudest moment or a place of it on the mark, over what is there, between it or behind everything.
#[test]
fn sounds_are_laid_on_marks_and_behind_the_last() {
    let r = Rig::new("lay");
    r.run("track", json!({"op": "add", "kind": "audio"}));
    let mut x = noise(4, 0.004, 48000 * 2);
    // a tick at 0.75 s, the loudest moment at 1.25 s
    x[36000] = 0.4;
    x[60000] = 0.9;
    let path = r.dir.join("marks.wav");
    wav(&path, &x, 1);
    r.run("marker", json!({"op": "add", "at": "4.04s", "name": "hit"}));
    let at = |r: &Rig, level: f32| -> Vec<f64> {
        let y = r.mix(14.0);
        let mut v = vec![];
        for (i, f) in y.as_chunks::<2>().0.iter().enumerate() {
            if f[0].abs() > level && v.last().is_none_or(|l: &f64| i as f64 / 48000.0 - l > 0.01) {
                v.push(i as f64 / 48000.0)
            }
        }
        v
    };
    let mark = r.seq().markers[0].t.secs();
    let near = |v: &[f64], t: f64| v.iter().any(|x| (x - t).abs() < 0.0006);
    r.run("sound_library", json!({"op": "add", "path": path, "at": "marker:hit", "track": "A1", "sync": "mark", "from": 0.75}));
    let v = at(&r, 0.2);
    assert!(near(&v, mark) && near(&v, mark + 0.5), "{mark} {v:?}");
    r.run("sound_library", json!({"op": "add", "path": path, "at": "marker:hit", "track": "A1", "sync": "peak"}));
    let v = at(&r, 0.2);
    assert!(near(&v, mark) && near(&v, mark - 0.5) && !near(&v, mark + 0.5), "over what was there: {v:?}");
    // behind the last clip of its track, at the next frame
    let end = r.seq().audio[0].end();
    let o = r.run("sound_library", json!({"op": "add", "path": path, "track": "A1", "mode": "append"}));
    let k = r.seq().audio[0].clips.last().unwrap().clone();
    assert!(k.start >= end && k.start - end <= r.seq().rate.frame_dur() && o["track"] == "A1", "{o}");
    let v = at(&r, 0.2);
    assert!(near(&v, k.start.secs() + 0.75), "{v:?}");
    // between: what is behind goes back by its length
    let before = r.seq().audio[0].clips.last().unwrap().start;
    r.run("sound_library", json!({"op": "add", "path": path, "track": "A1", "at": 0, "mode": "insert"}));
    assert!((r.seq().audio[0].clips.last().unwrap().start - before - Time::SECOND * 2).abs() <= r.seq().rate.frame_dur(), "{:?}", r.seq().audio[0].clips);
    // on top: the first free track
    let o = r.run("sound_library", json!({"op": "add", "path": path, "at": 0}));
    assert_ne!(o["track"], "A1", "{o}");
    for (a, why) in [
        (json!({"mode": "append", "at": 1}), "at"),
        (json!({"mode": "append", "sync": "peak"}), "sync"),
        (json!({"sync": "mark"}), "from"),
        (json!({"from": 0.5}), "sync=mark"),
        (json!({"sync": "mark", "from": 9}), "not in the sound"),
    ] {
        let mut q = json!({"op": "add", "path": path, "track": "A1"});
        q.as_object_mut().unwrap().extend(a.as_object().unwrap().clone());
        let e = format!("{:#}", r.call("sound_library", q.clone()).unwrap_err());
        assert!(e.contains(why), "{q}: {e}");
    }
}
#[test]
fn formats_delays_and_phase_of_tracks_do_what_they_say() {
    let r = Rig::new("format");
    // six channels, a different tone in each: after the fold each is where the matrix puts it
    let n = 48000usize;
    let mut x = vec![0.0f32; n * 6];
    for i in 0..n {
        for c in 0..6 {
            x[6 * i + c] = ((2.0 * std::f64::consts::PI * (300.0 + 200.0 * c as f64) * i as f64 / 48000.0).sin() * 0.1) as f32;
        }
    }
    r.lay("A1", "six", &x, 6);
    let amp = |y: &[f32], f: f64| {
        let (mut a, mut b) = (0.0f64, 0.0f64);
        for (i, v) in y.iter().enumerate() {
            let w = 2.0 * std::f64::consts::PI * f * i as f64 / 48000.0;
            a += *v as f64 * w.cos();
            b += *v as f64 * w.sin();
        }
        2.0 * (a * a + b * b).sqrt() / y.len() as f64 / 0.1
    };
    let h = std::f64::consts::FRAC_1_SQRT_2;
    for (format, want) in [("5.1", [[1.0, 0.0], [0.0, 1.0], [h, h], [0.0, 0.0], [h, 0.0], [0.0, h]]), ("adaptive", [[1.0, 0.0], [0.0, 1.0], [1.0, 0.0], [0.0, 1.0], [1.0, 0.0], [0.0, 1.0]])] {
        r.run("track", json!({"op": "set", "track": "A1", "values": {"format": format}}));
        let y = r.mix(1.0);
        let (l, rr): (Vec<f32>, Vec<f32>) = (y.iter().step_by(2).copied().collect(), y.iter().skip(1).step_by(2).copied().collect());
        for c in 0..6 {
            let f = 300.0 + 200.0 * c as f64;
            let got = [amp(&l[9600..38400], f), amp(&rr[9600..38400], f)];
            assert!((got[0] - want[c][0]).abs() < 2e-3 && (got[1] - want[c][1]).abs() < 2e-3, "{format} {c}: {got:?}");
        }
    }
    r.run("param_set", json!({"target": "track:A1", "values": {"format": "mono", "delay": 10}}));
    let y = r.mix(1.0);
    assert!(y[..2 * 470].iter().all(|v| *v == 0.0) && y.chunks(2).all(|f| f[0] == f[1]));
}
#[test]
fn recording_is_a_command_and_never_opens_the_microphone_here() {
    let r = Rig::new("record");
    r.run("track", json!({"op": "add", "kind": "audio"}));
    let fake = pn_audio::record::Fake::new(1, 48000.0);
    r.app.engine.voice.set_fake(Some(fake.clone()));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (f, s) = (fake.clone(), stop.clone());
    let feed = std::thread::spawn(move || {
        while !s.load(std::sync::atomic::Ordering::Acquire) {
            f.push(&[0.1; 480], pn_audio::record::Recorder::now());
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    });
    r.run("audio_record", json!({"op": "script", "text": "[00:00:00:00] one\n[00:00:01:00] two"}));
    assert_eq!(r.run("audio_record", json!({"op": "prompt", "at": "1.5"}))["lines"][0]["text"], "two");
    r.run("audio_record", json!({"op": "start", "track": "A1", "at": "0", "preroll": 0, "count": 0, "name": "VO"}));
    assert!(r.call("audio_record", json!({"op": "start", "track": "A1"})).is_err());
    std::thread::sleep(std::time::Duration::from_millis(1200));
    let st = r.run("audio_record", json!({"op": "state"}));
    assert_eq!(st["phase"], "recording", "{st}");
    let o = r.run("audio_record", json!({"op": "stop"}));
    let clip = o["take"]["clip"].as_str().unwrap().to_string();
    assert!(o["take"]["duration_s"].as_f64().unwrap() > 0.5 && o["take"]["path"].as_str().unwrap().contains("Voice"), "{o}");
    r.run("audio_record", json!({"op": "start", "track": "A1", "at": "0", "until": "0.8", "preroll": 0, "count": 0, "name": "VO"}));
    std::thread::sleep(std::time::Duration::from_millis(1800));
    let l = r.run("audio_record", json!({"op": "takes", "track": "A1"}));
    assert_eq!(l["takes"].as_array().unwrap().len(), 2, "{l}");
    let first = l["takes"][0]["media"].clone();
    let now = r.seq().audio[0].clips[0].id;
    r.run("audio_record", json!({"op": "use", "clip": format!("clip:{now}"), "media": first}));
    assert_eq!(json!(format!("media:{}", r.seq().audio[0].clips[0].media)), first);
    let _ = clip;
    // a rehearsal says that nothing was done and records nothing, and errors say what to do
    let told = r.call("audio_record", json!({"op": "start", "track": "A1", "at": "0", "until": "0.3", "preroll": 0, "count": 0, "dry_run": true})).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(900));
    let l = r.run("audio_record", json!({"op": "takes", "track": "A1"}));
    assert!(told["done"] == false && l["takes"].as_array().unwrap().len() == 2, "{told} {l}");
    let e = format!("{:#}", r.call("audio_record", json!({"op": "start", "track": "A9"})).unwrap_err());
    assert!(e.contains("A1"), "{e}");
    stop.store(true, std::sync::atomic::Ordering::Release);
    feed.join().unwrap();
}
#[test]
fn audio_units_are_listed_looked_at_and_used() {
    let r = Rig::new("units");
    let l = r.run("audio_units", json!({"op": "list", "text": "lowpass"}));
    assert!(l["units"].as_array().unwrap().iter().any(|u| u["id"] == "aufx:lpas:appl"), "{l}");
    // without a helper nothing is opened, and it says so (this test binary cannot host)
    if l["hosting"] == false {
        // (one that was looked at before on this Mac is known without one)
        if let Err(e) = r.call("audio_units", json!({"op": "look", "id": "aufx:lpas:appl"})) {
            assert!(format!("{e:#}").contains("helper"), "{e:#}")
        }
        let c = r.lay("A1", "x", &noise(1, 0.1, 48000), 1);
        assert!(r.call("fx", json!({"op": "add", "target": c, "type": "au:aufx:none:none"})).is_err());
    }
    let c = r.lay("A1", "v", &voice(2.0, 0.1), 1);
    let f = r.run("fx", json!({"op": "add", "target": c, "type": "voice_isolation"}))["fx"][0].clone();
    let st = r.run("audio_units", json!({"op": "state", "fx": f}));
    assert!(["apple", "spectral"].contains(&st["method"].as_str().unwrap()), "{st}");
}
/// A new effect of a plug-in stands where the plug-in itself does when it is opened, not where its declared defaults are; a preset of one's own and values
/// that are given come before that. (With the helper that the tests of pn-audio build; without it there is nothing to ask.)
#[test]
fn a_new_plug_in_is_as_it_opens() {
    let exe = std::env::current_exe().unwrap();
    let Some(helper) = exe.ancestors().map(|d| d.join("pounce-au-host")).find(|f| f.is_file()) else { return eprintln!("no helper here: not asked") };
    pn_audio::au::set_helper(helper, &[]);
    let r = Rig::new("fresh");
    let c = r.lay("A1", "x", &noise(1, 0.1, 48000), 1);
    let look = r.run("audio_units", json!({"op": "look", "id": "aufx:dcmp:appl"}));
    let def = look["params"].as_array().unwrap().iter().find(|p| p["name"] == "Compression Threshold").unwrap().clone();
    let pid = def["id"].as_str().unwrap().to_string();
    let threshold = |f: &Value| -> f64 {
        let o = r.run("param_get", json!({"target": f, "params": [pid]}));
        o["values"][&pid].as_f64().or_else(|| o["params"][0]["value"].as_f64()).unwrap_or_else(|| panic!("{o}"))
    };
    let f = r.run("fx", json!({"op": "add", "target": c, "type": "au:aufx:dcmp:appl"}))["fx"][0].clone();
    assert!((threshold(&f) + 35.0).abs() < 0.1 && (def["default"].as_f64().unwrap() + 15.0).abs() < 0.1, "{def}");
    let f = r.run("fx", json!({"op": "add", "target": c, "type": "au:aufx:dcmp:appl", "values": {&pid: -20}}))["fx"][0].clone();
    assert!((threshold(&f) + 20.0).abs() < 0.1);
}
/// aud-au-host: the window of a plug-in is opened and closed by command, of the instance in the player, also while nothing plays; what cannot be opened says
/// why. (Units whose windows are hands; no window of the system is opened.)
#[test]
fn the_window_of_a_plug_in_is_opened_by_command() {
    use pn_audio::au::control;
    let exe = std::env::current_exe().unwrap();
    let Some(helper) = exe.ancestors().map(|d| d.join("pounce-au-host")).find(|f| f.is_file()) else { return eprintln!("no helper here: not asked") };
    pn_audio::au::set_helper(helper, &[]);
    // SAFETY: read by the helpers that are started from here on; the other test that has one opens no window and no test unit
    unsafe {
        std::env::set_var("POUNCE_AU_NO_WINDOWS", "1");
        std::env::set_var("POUNCE_AU_TEST", "1");
    }
    let r = Rig::new("window");
    r.lay("A1", "x", &noise(1, 0.1, 48000), 1);
    let add = |kind: &str| r.run("fx", json!({"op": "add", "target": "track:A1", "type": kind}))["fx"][0].clone();
    let num = |f: &Value| f.as_str().unwrap().trim_start_matches("fx:").parse::<Id>().unwrap();
    let gain = add("au:test:gain");
    let o = r.run("audio_units", json!({"op": "window", "fx": gain}));
    assert!(o["shown"] == true && control::shown(num(&gain)), "{o}");
    // asked again it is there; closed it is not
    assert_eq!(r.run("audio_units", json!({"op": "window", "fx": gain}))["shown"], true);
    assert_eq!(r.run("audio_units", json!({"op": "window", "fx": gain, "show": false}))["shown"], false);
    for _ in 0..200 {
        if !control::shown(num(&gain)) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!control::shown(num(&gain)));
    r.run("audio_units", json!({"op": "window", "fx": gain, "show": false}));
    // one that takes its time to open is waited for, and is not told to have no window
    let slow = add("au:test:slow");
    let o = r.run("audio_units", json!({"op": "window", "fx": slow}));
    assert!(o["shown"] == true && control::shown(num(&slow)), "{o}");
    r.run("audio_units", json!({"op": "window", "fx": slow, "show": false}));
    // one that does not come is told to be on its way, or not to be
    let slower = add("au:test:slower");
    let id = num(&slower);
    let hurried = move || control::opening(id);
    let e = format!("{:#}", r.app.call(&Ctx { cancelled: &hurried, ..Ctx::none() }, "audio_units", json!({"op": "window", "fx": slower})).map(|o| o.json).unwrap_err());
    assert!(e.contains("still being opened") && control::opening(id) && !control::ready(id), "{e}");
    let e = format!("{:#}", r.call("audio_units", json!({"op": "window", "fx": add("au:test:refuses")})).unwrap_err());
    assert!(e.contains("could not be opened"), "{e}");
    for (kind, words) in [("au:test:late", "no window of its own"), ("au:aufx:lpas:appl", "no window of its own"), ("reverb", "no Audio Unit")] {
        let f = add(kind);
        let e = format!("{:#}", r.call("audio_units", json!({"op": "window", "fx": f})).unwrap_err());
        assert!(e.contains(words), "{kind}: {e}");
    }
    r.run("fx", json!({"op": "disable", "fx": gain}));
    assert!(format!("{:#}", r.call("audio_units", json!({"op": "window", "fx": gain})).unwrap_err()).contains("off"));
    // what it remembers is kept as one step, and refused when it is none
    r.run("audio_units", json!({"op": "keep", "fx": gain, "state": pn_base::base64_encode(&(-12.0f32).to_le_bytes())}));
    let s = r.seq();
    assert_eq!(s.audio[0].afx[0].params.text("state"), pn_base::base64_encode(&(-12.0f32).to_le_bytes()));
    assert!(r.call("audio_units", json!({"op": "keep", "fx": gain, "state": "%"})).is_err());
}
/// aud-loudness, aud-surround: in 7.1 the pair at the sides counts 1.41 and the one behind 1.00 (BS.1770-4, annex 3, table 5: M+090, M+135), wherever its loudness is
/// told: measured, brought to a target, checked for a delivery.
#[test]
fn the_pair_behind_of_7_1_counts_as_much_as_the_front() {
    let r = Rig::new("behind");
    let x: Vec<f32> = (0..SR as usize * 8).map(|i| (std::f32::consts::TAU * 997.0 * i as f32 / SR as f32).sin() * 0.1).collect();
    r.lay("A1", "one", &x, 1);
    r.run("track", json!({"op": "set", "track": "master", "values": {"format": "7.1"}}));
    // (a tone of -20 dBFS that one loudspeaker plays 3 dB up)
    for (depth, name, want) in [(0, "Lss", -20.0 + 10.0 * 1.41f64.log10()), (100, "Lrs", -20.0)] {
        r.run("param_set", json!({"target": "track:A1", "values": {"pan": -100, "pan_depth": depth}}));
        let measured = || r.run("audio_measure", json!({"op": "loudness", "from": 1, "to": 7}));
        let o = measured();
        assert_eq!(o["format"], "7.1", "{o}");
        let playing: Vec<&str> = o["channels"].as_array().unwrap().iter().filter(|c| c["rms_dbfs"].as_f64().is_some_and(|v| v > -60.0)).map(|c| c["channel"].as_str().unwrap()).collect();
        assert_eq!(playing, [name], "{o}");
        assert!((o["integrated_lufs"].as_f64().unwrap() - want).abs() < 0.06, "{name}: {} and {want:.2}", o["integrated_lufs"]);
        let job = r.run("render", json!({"op": "add", "start": false, "path": r.dir.join(format!("{name}.wav")), "settings": {"kind": "audio_only", "audio": "pcm24", "audio_channels": 8}}))["job"].clone();
        let c = r.run("render", json!({"op": "check", "job": job, "deep": true}));
        let f = c["findings"].as_array().unwrap().iter().find(|f| f["kind"] == "loudness").unwrap_or_else(|| panic!("{c}"));
        assert!((f["value"].as_f64().unwrap() - want).abs() < 0.2, "{name}: {f} and {want:.2}");
        r.run("audio_process", json!({"op": "normalize", "target": "master", "mode": "lufs", "level": -23}));
        let o = measured();
        assert!((o["integrated_lufs"].as_f64().unwrap() + 23.0).abs() < 0.1, "{name}: {}", o["integrated_lufs"]);
        let back = o["stereo"]["integrated_lufs"].as_f64().unwrap();
        assert!((back - (-23.0 - (want + 20.0) - 10.0 * 2f64.log10())).abs() < 0.1, "{name}: {back}, the stereo of it has the gain of the whole");
        r.run("history", json!({"op": "undo"}));
    }
}
#[test]
fn nothing_records_from_a_device_without_devices() {
    let r = Rig::new("nodevice");
    r.run("track", json!({"op": "add", "kind": "audio"}));
    let e = format!("{:#}", r.call("audio_record", json!({"op": "start", "track": "A1"})).unwrap_err());
    assert!(e.contains("recording is off here"), "{e}");
}
/// aud-music-retime, criterion: songs of other tempi, cut to lengths by chance: as long as was asked for to the frame, every seam on a beat and in the beat of
/// what went before it, no click at any of them.
#[test]
fn a_song_of_any_tempo_is_as_long_as_asked() {
    let mut said = vec![];
    for (k, bpm) in [97.3f64, 128.5, 74.0, 140.0].into_iter().enumerate() {
        let r = Rig::new(&format!("tempo-{k}"));
        let beat = 60.0 / bpm;
        let chords = [[220.0, 277.2, 329.6], [196.0, 246.9, 293.7], [174.6, 220.0, 261.6], [164.8, 207.7, 246.9]];
        let mut noise = pn_audio::dsp::math::Rng(5);
        let secs = (beat * 4.0 * 32.0).ceil();
        let x: Vec<f32> = (0..(secs * SR as f64) as usize)
            .map(|i| {
                let t = i as f64 / SR as f64;
                let (n, into) = ((t / beat) as usize, t % beat);
                let pad: f64 = chords[n / 4 % 4].iter().map(|f| (2.0 * std::f64::consts::PI * f * t).sin()).sum::<f64>() * 0.05;
                let kick = (2.0 * std::f64::consts::PI * (50.0 + 80.0 * (-into * 30.0).exp()) * into).sin() * (-into * 14.0).exp() * if n % 4 == 0 { 0.5 } else { 0.3 };
                let hat = if t % (beat / 2.0) < 0.02 { noise.gauss() as f64 * 0.06 } else { 0.0 };
                (pad + kick + hat) as f32
            })
            .collect();
        let c = r.lay("A1", "song", &stereo(&x), 2);
        let whole = { let l: Vec<f32> = r.mix(secs).iter().step_by(2).copied().collect(); l.windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).abs()).fold(0.0f32, f32::max) };
        let rate = r.seq().rate;
        let mut z = 17u64 + k as u64;
        for _ in 0..8 {
            z = z.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let dur = rate.from_frame(rate.to_frame(Time::from_secs(secs * (0.3 + 0.6 * ((z >> 33) % 1000) as f64 / 1000.0))));
            let what = format!("{bpm} to {} s", dur.secs());
            let o = match r.call("audio_process", json!({"op": "fit_music", "clips": [c], "dur": dur.secs().to_string()})) {
                Ok(o) => o,
                Err(e) => {
                    said.push(format!("{what}: {e:#}"));
                    continue;
                }
            };
            let s = r.seq();
            let v = &s.audio[0].clips;
            if v.last().unwrap().end() != dur {
                said.push(format!("{what}: it is {} s long {o}", v.last().unwrap().end().secs()));
            }
            let l: Vec<f32> = r.mix(dur.secs()).iter().step_by(2).copied().collect();
            for w in v.windows(2) {
                if w[0].end() != w[1].start {
                    said.push(format!("{what}: a gap"));
                }
                let (out, into) = ((w[0].src_in + w[0].source_span()).secs(), w[1].src_in.secs());
                let off = |t: f64| { let b = t / beat; (b - b.round()).abs() * beat };
                if off(into) > 0.02 || ((out - into) / beat - ((out - into) / beat).round()).abs() * beat > 0.02 {
                    said.push(format!("{what}: a seam from {out:.3} to {into:.3} s of it is {:.3} off the beat", off(into)));
                }
                let at = (w[1].start.secs() * SR as f64) as usize;
                let (a, b) = (at.saturating_sub(2400), (at + 2400).min(l.len()));
                let here = l[a..b].windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).abs()).fold(0.0f32, f32::max);
                if here > whole * 1.05 {
                    said.push(format!("{what}: a click of {here} at {} s, the song has {whole}", w[1].start.secs()));
                }
            }
            r.app.engine.doc.undo();
        }
    }
    assert!(said.is_empty(), "{}", said.join("\n"));
}
/// mcp-audio-probe, "synthetic signals exact": silences of a file that is not of 48 kHz lie where they lie in it, to one of its samples.
#[test]
fn silences_of_a_file_of_another_rate_are_to_its_sample() {
    let r = Rig::new("silences of other rates");
    let mut bad = vec![];
    for (sr, ch) in [(44100u32, 2usize), (96000, 2), (22050, 1), (8000, 1), (192000, 2)] {
        let (mut x, mut want, mut n) = (vec![], vec![], 0usize);
        for j in 0..9 {
            let len = sr as usize * (5 + j) / 10 + 137 * j;
            for i in 0..len {
                let v = 0.2 * (std::f32::consts::TAU * 440.0 * i.min(len - 1 - i) as f32 / sr as f32).cos();
                x.extend(std::iter::repeat_n(v, ch));
            }
            n += len;
            if j < 8 {
                let len = sr as usize * (4 + j) / 10 + 61 * j + 7;
                want.push((n as f64 / sr as f64, (n + len) as f64 / sr as f64));
                x.extend(std::iter::repeat_n(0.0, len * ch));
                n += len;
            }
        }
        let f = r.dir.join(format!("silences-{sr}-{ch}.wav"));
        pn_audio::offline::write_wav(&f, sr, ch as u32, 24, &x).unwrap();
        let m = r.run("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
        let o = r.run("audio_measure", json!({"op": "silence", "target": m}));
        let got: Vec<(f64, f64)> = o["silence_s"].as_array().unwrap().iter().map(|s| (s[0].as_f64().unwrap(), s[1].as_f64().unwrap())).collect();
        assert_eq!(got.len(), want.len(), "{sr}: {o}");
        let worst = got.iter().zip(&want).map(|(a, b)| (a.0 - b.0).abs().max((a.1 - b.1).abs())).fold(0.0, f64::max);
        if worst * sr as f64 > 1.0 {
            bad.push(format!("{sr} Hz: {:.1} samples ({:.2} ms)", worst * sr as f64, worst * 1e3));
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
/// mcp-audio-probe: forty silences are told to the sample by command, of a file, of a track and of the mix, with the gate and its rule, without a pad; a noise of
/// -39 dBFS RMS is none. The cutting says its pad and its gate and leaves that much at both ends.
#[test]
fn silences_are_told_to_the_sample_with_their_gate() {
    let r = Rig::new("forty silences");
    let mut z = pn_audio::dsp::math::Rng(41);
    let (mut x, mut want) = (vec![0f32; 0], vec![]);
    for k in 0..41 {
        let f = 90.0 + 70.0 * k as f32;
        let n = 9000 + (z.unit() * 9000.0) as usize;
        // (begins and ends at its full height: where it ends is one sample)
        x.extend((0..n).map(|i| 0.1 * (std::f32::consts::TAU * f * i.min(n - 1 - i) as f32 / SR as f32).cos()));
        if k < 40 {
            let n = 17000 + (z.unit() * 20000.0) as usize;
            want.push((x.len() as f64 / SR as f64, (x.len() + n) as f64 / SR as f64));
            x.extend((0..n).map(|_| if k % 2 == 0 { 0.0 } else { 0.0003 * (z.unit() as f32 - 0.5) }));
        }
    }
    let c = r.lay("A1", "gaps", &x, 1);
    let media = format!("media:{}", r.app.engine.project().media.values().next().unwrap().id);
    let near = |o: &Value, off: f64| {
        let v: Vec<(f64, f64)> = o["silence_s"].as_array().unwrap().iter().map(|s| (s[0].as_f64().unwrap() - off, s[1].as_f64().unwrap() - off)).collect();
        v.len() == want.len() && v.iter().zip(&want).all(|(a, b)| (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6)
    };
    for target in [media.as_str(), "track:A1", "master"] {
        let o = r.run("audio_measure", json!({"op": "silence", "target": target}));
        assert!(near(&o, 0.0), "{target}: {o}");
        let g = o["gate"]["dbfs_rms"].as_f64().unwrap();
        assert!((-65.0..=-50.0).contains(&g) && o["gate"]["is"] == "found" && o["gate"]["rule"].as_str().unwrap().contains("-65 to -50"), "{target}: {o}");
        // the rule that is said is the one that was used
        let (quiet, loud) = (o["gate"]["quietest_tenth_dbfs"].as_f64().unwrap(), o["gate"]["loudest_tenth_dbfs"].as_f64().unwrap());
        assert!(o["gate"]["rule"].as_str().unwrap().contains("35 % of the way from the quietest tenth"), "{o}");
        assert!(((quiet + (0.35 * (loud - quiet)).max(6.0)).clamp(-65.0, -50.0) - g).abs() < 0.06, "{target}: {o}");
        assert_eq!((&o["pad_s"], &o["min_silence_s"]), (&json!(0), &json!(0.35)), "{target}");
    }
    let o = r.run("audio_measure", json!({"op": "silence", "target": media, "threshold": -62}));
    assert!(near(&o, 0.0) && o["gate"]["dbfs_rms"] == -62.0 && o["gate"]["is"] == "chosen" && o["gate"]["rule"].as_str().unwrap().contains("threshold"), "{o}");
    // what is cut leaves its pad at both ends, and says it
    let o = r.run("audio_process", json!({"op": "remove_silence", "clips": [c], "min_silence": 0.3, "pad": 0.12}));
    assert_eq!(o["pad_s"], 0.12, "{o}");
    let cuts = o["found"].as_array().unwrap();
    assert_eq!(cuts.len(), 40, "{o}");
    for (cut, w) in cuts.iter().zip(&want) {
        let (a, b) = (cut["start"].as_f64().unwrap(), cut["end"].as_f64().unwrap());
        assert!((a - w.0 - 0.12).abs() < 0.015 && (w.1 - b - 0.12).abs() < 0.015 && cut["gate"]["is"] == "found", "{cut} {w:?}");
    }
    // a noise all through that is heard is none of it, one that is not is
    for (k, (level, n)) in [(-39.0f32, 0), (-70.0, 1)].into_iter().enumerate() {
        let a = 10f32.powf(level / 20.0);
        let y: Vec<f32> = (0..SR as usize * 6).map(|_| z.gauss() * a).collect();
        r.lay(&format!("A{}", k + 2), &format!("noise{k}"), &y, 1);
        let o = r.run("audio_measure", json!({"op": "silence", "target": format!("track:A{}", k + 2), "from": 0, "to": 6}));
        assert_eq!(o["silence_s"].as_array().unwrap().len(), n, "{level}: {o}");
        assert!((o["gate"]["quietest_tenth_dbfs"].as_f64().unwrap() - level as f64).abs() < 1.5, "{o}");
    }
}
/// aud-fades: the logarithmic curve of a clip's sound by command, at both ends: set, read, refused by name, kept in the file of the project, heard by its formula,
/// the same samples in a delivery, and said where a document of another program has no name for it.
#[test]
fn a_fade_of_sound_is_logarithmic_by_command() {
    use pn_engine::export::{ExportSettings, Kind};
    use pn_media::AudioCodec;
    let r = Rig::new("logarithmic");
    let c = r.lay("A1", "one", &vec![0.5f32; SR as usize * 2], 1);
    r.run("fade", json!({"op": "set", "clips": [c], "in": "0.4s", "out": "9600smp", "curve": "logarithmic"}));
    let o = r.run("fade", json!({"op": "get", "clips": [c]}));
    assert_eq!(o["clips"][0]["curve"], json!({"in": "logarithmic", "out": "logarithmic"}), "{o}");
    let e = r.call("fade", json!({"op": "set", "clips": [c], "curve": "log"})).unwrap_err().to_string();
    assert!(e.contains("use linear, equal_power, s_curve, exponential, logarithmic"), "{e}");
    let law = |x: f64| (1.0 + 9.0 * x.clamp(0.0, 1.0)).log10();
    let heard = |r: &Rig| -> Vec<f32> { r.mix(2.0).iter().step_by(2).copied().collect() };
    let y = heard(&r);
    for i in (0..19_200).step_by(480) {
        let (a, b) = (law(i as f64 / 19_200.0), law(i as f64 / 9600.0));
        assert!((y[i] as f64 - 0.5 * a).abs() < 1e-4 && (i > 9600 || (y[96_000 - 9600 + i.min(9599)] as f64 - 0.5 * law(1.0 - i.min(9599) as f64 / 9600.0)).abs() < 1e-4), "{i}: {} and {a} {b}", y[i]);
    }
    // the file of the project
    let p = r.app.engine.project();
    let back: Project = serde_json::from_value(serde_json::to_value(&*p).unwrap()).unwrap();
    assert_eq!(back.active().unwrap().audio[0].clips[0].audio, p.active().unwrap().audio[0].clips[0].audio);
    // a delivery
    let out = r.dir.join("out.wav");
    let set = ExportSettings { kind: Kind::AudioOnly, audio: AudioCodec::Pcm32f, sample_rate: SR, audio_channels: 2, ..Default::default() };
    let id = r.app.engine.exporter.add(r.seq().id, &out.to_string_lossy(), set, None).unwrap();
    let st = r.app.engine.exporter.wait(id, std::time::Duration::from_secs(300)).unwrap();
    assert_eq!(st.state, JobState::Done, "{}", st.error);
    let a = pn_media::open_audio(&out, 0, SR).unwrap();
    a.wait_ready(a.frames()).unwrap();
    let mut got = vec![0f32; a.frames() as usize * 2];
    a.read(0, &mut got);
    assert_eq!(got, r.mix(2.0), "the samples that are heard");
    // a document that has no name for it says so
    let o = r.run("interchange", json!({"op": "export", "format": "fcpxml", "path": r.dir.join("x.fcpxml")}));
    assert!(o["warnings"].to_string().contains("logarithmic fade"), "{o}");
}
/// aud-fades, "batch applied": one call sets the fades of many clips, each with its own curve at each end, as one step; every clip sounds by the formula, and what does
/// not fit into one of them changes none.
#[test]
fn fades_of_many_clips_are_one_step() {
    let r = Rig::new("many fades");
    let clips: Vec<String> = (0..5).map(|i| r.lay(&format!("A{}", i + 1), &format!("c{i}"), &vec![0.5f32; SR as usize * 2], 1)).collect();
    let steps = |r: &Rig| r.app.engine.doc.position().0;
    let before = steps(&r);
    let fades = |r: &Rig| r.seq().audio.iter().map(|t| t.clips.iter().map(|c| (c.fade_in, c.fade_out)).collect::<Vec<_>>()).collect::<Vec<_>>();
    let bare = fades(&r);
    r.run("fade", json!({"op": "set", "clips": clips, "in": "0.25s", "out": "0.5s", "curve_in": "logarithmic", "curve_out": "exponential"}));
    assert_eq!(steps(&r), before + 1, "one step");
    let (a, b) = (|x: f64| (1.0 + 9.0 * x).log10(), |x: f64| (1000f64.powf(x) - 1.0) / 999.0);
    for k in 1..=5 {
        for j in 1..=5 {
            r.run("track", json!({"op": "set", "track": format!("A{j}"), "values": {"muted": j != k}}));
        }
        let y: Vec<f32> = r.mix(2.0).iter().step_by(2).copied().collect();
        for x in [0.1, 0.4, 0.75, 1.0] {
            for (at, want) in [((x * 12_000.0) as usize, a(x)), (96_000 - (x * 24_000.0) as usize, b(x))] {
                assert!((y[at] as f64 - 0.5 * want).abs() < 2e-3, "A{k} at {at}: {} instead of {}", y[at], 0.5 * want);
            }
        }
    }
    // one of them is too short for it: none is changed
    let short = r.lay("A6", "short", &vec![0.5f32; SR as usize / 10], 1);
    let many: Vec<String> = clips.iter().cloned().chain([short]).collect();
    let was = fades(&r);
    assert!(r.call("fade", json!({"op": "set", "clips": many, "in": "0.3s", "out": "0.6s"})).is_err());
    assert_eq!(fades(&r), was);
    // the step of all of them is taken back as one
    for _ in 0..40 {
        if fades(&r)[..5] == bare[..5] {
            break;
        }
        assert!(fades(&r)[..5].iter().all(|t| t[0].0 > Time::ZERO), "all or none");
        r.run("history", json!({"op": "undo"}));
    }
    assert_eq!(fades(&r)[..5], bare[..5]);
}
/// mcp-audio-probe: a medium is measured where there is no timeline yet.
#[test]
fn a_medium_is_measured_without_a_timeline() {
    let d = dir("no timeline");
    let f = d.join("tone.wav");
    let x: Vec<f32> = (0..44_100 * 2).map(|i| if i < 44_100 { 0.2 * (i as f32 * 0.06).cos() } else { 0.0 }).collect();
    pn_audio::offline::write_wav(&f, 44_100, 1, 24, &x).unwrap();
    let app = App::new(Engine::with(Document::new(Project::default())));
    app.engine.sound.set_silent();
    let call = |a: Value| app.call(&Ctx::none(), "audio_measure", a).map(|o| o.json);
    app.call(&Ctx::none(), "media_import", json!({"paths": [f]})).unwrap();
    let m = format!("media:{}", app.engine.project().media.keys().next().unwrap());
    assert!(app.engine.project().active().is_none());
    let o = call(json!({"op": "silence", "target": m})).unwrap();
    assert_eq!(o["silence_s"], json!([[1.0, 2.0]]), "{o}");
    // a part of it, from a place between the samples of 48 kHz
    let o = call(json!({"op": "silence", "target": m, "from": 0.50001, "to": 1.7})).unwrap();
    assert!(o["silence_s"][0][0] == 1.0 && (o["silence_s"][0][1].as_f64().unwrap() - 1.7).abs() < 3e-5 && (o["from"]["s"].as_f64().unwrap() - 0.50001).abs() < 3e-5, "{o}");
    for op in ["loudness", "spectrum", "picture"] {
        assert!(call(json!({"op": op, "target": m})).is_ok(), "{op}");
    }
    assert!(call(json!({"op": "excerpt", "target": m, "from": 0, "to": 1})).is_ok());
    // what is of a timeline says that there is none
    for a in [json!({"op": "silence"}), json!({"op": "loudness", "target": "track:A1"}), json!({"op": "silence", "target": m, "timeline": "timeline:9"})] {
        let e = call(a.clone()).unwrap_err().to_string();
        assert!(e.contains("timeline"), "{a}: {e}");
    }
    let _ = std::fs::remove_dir_all(&d);
}
/// aud-busses, aud-surround: the format of the main output is set by command, one step each, and listed; what it cannot be is refused; where a track is in it
/// is its pan, its pan_depth, its divergence and its LFE, by hand and by automation.
#[test]
fn the_main_output_has_a_format() {
    let r = Rig::new("main format");
    let x: Vec<f32> = (0..SR as usize * 2).map(|i| (i as f32 * 0.05).sin() * 0.2).collect();
    r.lay("A1", "tone", &x, 1);
    let stereo = r.mix(1.0);
    let of = |r: &Rig| r.run("audio_bus", json!({"op": "list"}))["main"]["format"].clone();
    assert_eq!(of(&r), "stereo");
    assert!(stereo.iter().any(|v| v.abs() > 0.1));
    for f in ["5.1", "7.1", "mono"] {
        r.run("track", json!({"op": "set", "track": "master", "values": {"format": f}}));
        assert_eq!((of(&r), r.seq().main_format.id()), (json!(f), f));
        // whatever it is, what nobody has placed is heard as it was
        let y = r.mix(1.0);
        assert!(stereo.iter().zip(&y).all(|(a, b)| (a - b).abs() < 1e-6), "{f}");
        r.run("history", json!({"op": "undo"}));
        assert_eq!(of(&r), "stereo", "one step");
    }
    for bad in [json!("adaptive"), json!("22.2"), json!(5)] {
        let e = r.call("track", json!({"op": "set", "track": "master", "values": {"format": bad}})).unwrap_err().to_string();
        assert!(e.contains("5.1"), "{e}");
    }
    r.run("track", json!({"op": "set", "track": "master", "values": {"format": "5.1"}}));
    r.run("param_set", json!({"target": "track:A1", "values": {"pan_depth": 100, "divergence": 20, "lfe": -12}}));
    r.run("audio_automation", json!({"op": "write", "target": "track:A1", "param": "pan_depth", "points": [[0, -100], [1, 100]]}));
    let s = r.seq();
    let v = |id: &str, t: f64| s.audio[0].audio.float(schemas::track_audio(), id, Time::from_secs(t));
    assert!(v("pan_depth", 0.5).abs() < 1.0 && v("divergence", 0.0) == 20.0 && v("lfe", 0.0) == -12.0);
    let bed = |t: f64| -> Vec<f32> {
        let mut y = vec![0f32; 4800 * 6];
        pn_audio::OfflineMix::new(&r.app.engine.project(), &s, SR, r.app.engine.sound.assets.clone()).render_bed((t * SR as f64) as i64, &mut y).unwrap();
        (0..6).map(|c| (y.iter().skip(c).step_by(6).map(|v| v * v).sum::<f32>() / 4800.0).sqrt()).collect()
    };
    let (a, b) = (bed(0.0), bed(1.5));
    assert!(a[2] > 0.1 && a[4] < 0.03 && b[4] > 0.1 && b[2] < 1e-4 && b[3] > 0.02, "{a:?} {b:?}");
}
/// aud-surround, aud-busses: a main output of 5.1 is measured with all its channels, by the weights of BS.1770, with what is left of it in stereo and in mono; it
/// is brought to its loudness with all of them. Strips go to the channels that are named, buses have a format, and what is in no place says why.
#[test]
fn a_bed_is_measured_and_routed() {
    let r = Rig::new("bed measured");
    let x: Vec<f32> = (0..SR as usize * 8).map(|i| (std::f32::consts::TAU * 997.0 * i as f32 / SR as f32).sin() * 0.1).collect();
    r.lay("A1", "one", &x, 1);
    r.lay("A2", "two", &x, 1);
    r.run("track", json!({"op": "set", "track": "master", "values": {"format": "5.1"}}));
    // the same sound behind on the left, and turned over in front on the left: neither is left in stereo
    r.run("param_set", json!({"target": "track:A1", "values": {"pan": -100, "pan_depth": 100}}));
    r.run("param_set", json!({"target": "track:A2", "values": {"pan": -100, "phase": true, "volume": -3.0103}}));
    let o = r.run("audio_measure", json!({"op": "loudness", "from": 1, "to": 7}));
    assert_eq!(o["format"], "5.1", "{o}");
    let ch = |o: &Value, n: &str| o["channels"].as_array().unwrap().iter().find(|c| c["channel"] == n).unwrap_or_else(|| panic!("{o}")).clone();
    assert_eq!(o["channels"].as_array().unwrap().iter().map(|c| c["channel"].as_str().unwrap()).collect::<Vec<_>>(), ["L", "R", "C", "LFE", "Ls", "Rs"]);
    let near = |v: &Value, w: f64| assert!((v.as_f64().unwrap() - w).abs() < 0.06, "{v} and {w} in {o}");
    let db = |a: f64| 20.0 * a.log10();
    near(&ch(&o, "L")["peak_dbfs"], db(0.1));
    near(&ch(&o, "Ls")["peak_dbfs"], db(0.1) + 3.01);
    near(&o["integrated_lufs"], 10.0 * (0.005 + 1.41 * 0.01f64).log10());
    assert_eq!((&o["stereo"]["lost"], &o["mono"]["lost"]), (&json!(["L", "Ls"]), &json!(["L", "Ls"])), "{o}");
    // in front on the left and on the right against each other: stereo keeps them, mono does not
    r.run("param_set", json!({"target": "track:A1", "values": {"pan": 100, "pan_depth": -100, "volume": -3.0103}}));
    let o = r.run("audio_measure", json!({"op": "loudness", "from": 1, "to": 7}));
    assert_eq!((&o["stereo"]["lost"], &o["mono"]["lost"]), (&json!([]), &json!(["L", "R"])), "{o}");
    assert!(o["mono"]["integrated_lufs"].as_f64().is_none_or(|v| v < -50.0) && (o["stereo"]["integrated_lufs"].as_f64().unwrap() - o["integrated_lufs"].as_f64().unwrap()).abs() < 0.02, "{o}");
    let e = r.call("audio_measure", json!({"op": "loudness", "history": true})).unwrap_err().to_string();
    assert!(e.contains("channel by channel"), "{e}");
    // to its loudness with all its channels: behind it counts for more than the stereo says
    r.run("param_set", json!({"target": "track:A1", "values": {"pan": -100, "pan_depth": 100, "volume": 0}}));
    r.run("param_set", json!({"target": "track:A2", "values": {"mute": true}}));
    r.run("audio_process", json!({"op": "normalize", "target": "master", "mode": "lufs", "level": -23}));
    let o = r.run("audio_measure", json!({"op": "loudness", "from": 1, "to": 7}));
    assert!((o["integrated_lufs"].as_f64().unwrap() + 23.0).abs() < 0.1 && (o["stereo"]["integrated_lufs"].as_f64().unwrap() + 23.0 + 10.0 * (1.41f64 * 2.0).log10()).abs() < 0.1, "{o}");
    r.run("history", json!({"op": "undo"}));
    // to the LFE alone, as one step, and listed
    let was = r.seq();
    r.run("audio_bus", json!({"op": "route", "source": "track:A1", "channels": "lfe"}));
    let o = r.run("audio_measure", json!({"op": "loudness", "from": 1, "to": 7}));
    assert!(ch(&o, "LFE")["rms_dbfs"].as_f64().unwrap() > -30.0 && ch(&o, "Ls")["rms_dbfs"].as_f64().is_none_or(|v| v < -90.0) && o["stereo"]["lost"] == json!(["LFE"]), "{o}");
    let l = r.run("audio_bus", json!({"op": "list"}));
    assert!(l["tracks"][0]["channels"] == "lfe" && l["tracks"][1]["channels"] == "panned", "{l}");
    let why = |r: &Rig, t: &str| match r.call("param_set", json!({"target": t, "values": {"pan_depth": 50}})) {
        Ok(o) => o["warnings"].to_string(),
        Err(e) => format!("{e:#}"),
    };
    assert!(why(&r, "track:A1").contains("certain channels"), "{}", why(&r, "track:A1"));
    let e = r.call("audio_bus", json!({"op": "route", "source": "track:A1", "channels": "roof"})).unwrap_err().to_string();
    assert!(e.contains("panned, front, center, lfe, surround, rear"), "{e}");
    r.run("history", json!({"op": "undo"}));
    assert_eq!(r.seq().audio[0].feed, was.audio[0].feed, "one step");
    // a bus of 7.1: its strip is of all channels, what goes into it is placed there, it goes on channel by channel
    r.run("audio_bus", json!({"op": "add", "name": "Bed", "sources": ["A1"], "how": "route"}));
    r.run("audio_bus", json!({"op": "set", "bus": "B1", "values": {"format": "7.1"}}));
    assert_eq!(r.run("audio_bus", json!({"op": "list"}))["buses"][0]["format"], "7.1");
    assert!(why(&r, "bus:B1").contains("channel by channel"), "{}", why(&r, "bus:B1"));
    r.run("param_set", json!({"target": "track:A1", "values": {"pan_depth": 0}}));
    let o = r.run("audio_measure", json!({"op": "loudness", "from": 1, "to": 7}));
    assert!((ch(&o, "Ls")["peak_dbfs"].as_f64().unwrap() - db(0.1)).abs() < 0.05, "Lss of the bus is Ls of 5.1, 3 dB down: {o}");
    for bad in ["adaptive", "22.2"] {
        let e = r.call("audio_bus", json!({"op": "set", "bus": "B1", "values": {"format": bad}})).unwrap_err().to_string();
        assert!(e.contains("stereo") && e.contains("7.1"), "{e}");
    }
    // a 5.1 track keeps its channels and is in no place; with a stereo bus there is none either
    r.run("audio_bus", json!({"op": "set", "bus": "B1", "values": {"format": "stereo"}}));
    assert!(why(&r, "track:A1").contains("a bus that is stereo"), "{}", why(&r, "track:A1"));
    r.run("audio_bus", json!({"op": "route", "source": "track:A1", "to": "main"}));
    r.run("param_set", json!({"target": "track:A1", "values": {"format": "5.1"}}));
    assert!(why(&r, "track:A1").contains("a track of 5.1"), "{}", why(&r, "track:A1"));
}
