//! Sound as several files (out-multi-audio): tracks, buses and roles, each what it is in the mix, together the mix; their languages are looked at. Movies
//! with several streams need the encoder: `formats_movies::streams_of_a_movie`.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Dialogue 300 Hz and 400 Hz on two tracks, music 700 Hz, effects 1100 Hz, a track without a name 1500 Hz; buses "Voices" (both dialogues) and "Beds" (music).
fn film(name: &str) -> Kit {
    let k = empty(name);
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36], "audio_tracks": 5}));
    for (i, hz) in [300.0f64, 400.0, 700.0, 1100.0, 1500.0].into_iter().enumerate() {
        let f = k.dir.join(format!("tone{i}.wav"));
        let s: Vec<f32> = (0..96_000).flat_map(|n| [(n as f64 * hz * std::f64::consts::TAU / 48_000.0).sin() as f32 * 0.15; 2]).collect();
        pn_audio::offline::write_wav(&f, 48_000, 2, 32, &s).unwrap();
        let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
        k.ok("place", json!({"source": {"media": m}, "mode": "overwrite", "audio_track": format!("A{}", i + 1), "at": 0}));
    }
    for (t, name) in [("A1", "Dialogue"), ("A2", "VO 旁白"), ("A3", "BGM"), ("A4", "SFX")] {
        k.ok("track", json!({"op": "set", "track": t, "values": {"name": name}}));
    }
    // (nothing of the name that a timeline gives)
    k.app.engine.doc.edit("name", "", |p| { let s = p.active_sequence; std::sync::Arc::make_mut(&mut p.seq_mut(s)?.audio[4]).name.clear(); Ok(()) }).unwrap();
    k.ok("audio_bus", json!({"op": "add", "name": "Voices", "sources": ["A1", "A2"]}));
    k.ok("audio_bus", json!({"op": "add", "name": "Beds", "sources": ["A3"]}));
    // levels that only a strip has
    k.ok("param_set", json!({"target": "track:A1", "values": {"volume": -6}}));
    k.ok("param_set", json!({"target": "bus:Voices", "values": {"volume": 3}}));
    k
}
fn write(k: &Kit, set: Value) -> (PathBuf, Vec<String>) {
    let d = k.dir.join(format!("out{}", set.to_string().len()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let mut s = json!({"kind": "audio_only", "audio": "pcm32f"});
    s.as_object_mut().unwrap().extend(set.as_object().unwrap().clone());
    let j = k.ok("render", json!({"op": "add", "path": d.join("mix.wav"), "settings": s}));
    let r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
    assert_eq!(r["state"], "done", "{r}");
    let mut v: Vec<String> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".wav")).collect();
    v.sort();
    (d, v)
}
fn read(f: &Path) -> Vec<f32> {
    let x = pn_media::open_audio(f, 0, 48_000).unwrap_or_else(|e| panic!("{}: {e:#}", f.display()));
    x.wait_ready(x.frames()).unwrap();
    let mut v = vec![0f32; x.frames() as usize * 2];
    x.read(0, &mut v);
    v
}
/// How much of a tone is in it.
fn level(v: &[f32], hz: f64) -> f64 {
    let n = v.len() / 2;
    let (mut a, mut b) = (0.0f64, 0.0);
    for i in 0..n {
        let w = i as f64 * hz * std::f64::consts::TAU / 48_000.0;
        (a, b) = (a + v[i * 2] as f64 * w.cos(), b + v[i * 2] as f64 * w.sin());
    }
    a.hypot(b) * 2.0 / n as f64
}
fn has(v: &[f32], want: &[f64], what: &str) {
    for hz in [300.0, 400.0, 700.0, 1100.0, 1500.0] {
        let l = level(v, hz);
        assert!(if want.contains(&hz) { l > 0.05 } else { l < 1e-4 }, "{what}: {hz} Hz has {l}");
    }
}
fn null(mix: &[f32], parts: &[Vec<f32>], what: &str) {
    let off = (0..mix.len()).map(|i| (mix[i] - parts.iter().map(|p| p[i]).sum::<f32>()).abs()).fold(0.0, f32::max);
    assert!(off < 2e-6, "{what}: together they are off by {off}");
}
#[test]
fn tracks_buses_and_roles_are_files() {
    let k = film("b-streams");
    let (d, names) = write(&k, json!({}));
    assert_eq!(names, ["mix.wav"]);
    let mix = read(&d.join("mix.wav"));
    has(&mix, &[300.0, 400.0, 700.0, 1100.0, 1500.0], "the mix");
    // every track
    let (d, names) = write(&k, json!({"audio_tracks": "tracks"}));
    assert_eq!(names, ["mix - A5.wav", "mix - BGM.wav", "mix - Dialogue.wav", "mix - SFX.wav", "mix - VO 旁白.wav"]);
    null(&mix, &names.iter().map(|n| read(&d.join(n))).collect::<Vec<_>>(), "tracks");
    // what tracks are for, by their names; what has none is with the others
    let (d, names) = write(&k, json!({"audio_tracks": "main_and_roles"}));
    assert_eq!(names, ["mix - dialogue.wav", "mix - music.wav", "mix - other.wav", "mix - sfx.wav", "mix.wav"]);
    let part = |n: &str| read(&d.join(format!("mix - {n}.wav")));
    has(&part("dialogue"), &[300.0, 400.0], "dialogue");
    has(&part("music"), &[700.0], "music");
    has(&part("sfx"), &[1100.0], "sfx");
    has(&part("other"), &[1500.0], "other");
    null(&mix, &["dialogue", "music", "sfx", "other"].map(part), "roles");
    assert!(read(&d.join("mix.wav")) == mix, "the mix beside them is the mix");
    // a clip with a role of its own is in that stem, whatever its track is called; together they are the mix as before
    k.ok("edit", json!({"op": "set", "clips": ["track:A5"], "role": "ambience"}));
    k.ok("edit", json!({"op": "set", "clips": ["track:A4"], "role": "dialogue"}));
    let (d, names) = write(&k, json!({"audio_tracks": "roles"}));
    assert_eq!(names, ["mix - ambience.wav", "mix - dialogue.wav", "mix - music.wav"]);
    let part = |n: &str| read(&d.join(format!("mix - {n}.wav")));
    has(&part("dialogue"), &[300.0, 400.0, 1100.0], "dialogue and what became it");
    has(&part("ambience"), &[1500.0], "ambience");
    null(&mix, &["dialogue", "music", "ambience"].map(part), "roles of clips");
    k.ok("edit", json!({"op": "set", "clips": ["track:A4 or track:A5"], "role": "none"}));
    // as loud as in the mix: 6 dB down on the track, 3 up on the bus
    let l = level(&part("dialogue"), 300.0) / level(&part("dialogue"), 400.0);
    assert!((l - 10f64.powf(-6.0 / 20.0)).abs() < 0.003, "{l}");
    // buses
    let (d, names) = write(&k, json!({"audio_tracks": "buses"}));
    assert_eq!(names, ["mix - Beds.wav", "mix - Voices.wav"]);
    let (beds, voices) = (read(&d.join("mix - Beds.wav")), read(&d.join("mix - Voices.wav")));
    has(&beds, &[700.0], "Beds");
    has(&voices, &[300.0, 400.0], "Voices");
    assert!((level(&voices, 400.0) / 0.15 - 10f64.powf(3.0 / 20.0)).abs() < 0.003);
    // with what goes straight to the main output they are the mix
    let (t, _) = write(&k, json!({"audio_tracks": "tracks", "sample_rate": 48000}));
    null(&mix, &[beds, voices, read(&t.join("mix - SFX.wav")), read(&t.join("mix - A5.wav"))], "buses");
    // what is muted is in none of them
    k.ok("track", json!({"op": "set", "track": "A3", "values": {"muted": true}}));
    let (_, names) = write(&k, json!({"audio_tracks": "roles"}));
    assert_eq!(names, ["mix - dialogue.wav", "mix - other.wav", "mix - sfx.wav"]);
    k.app.engine.doc.edit("mute", "", |p| { let s = p.active_sequence; std::sync::Arc::make_mut(&mut p.seq_mut(s)?.buses[1]).muted = true; Ok(()) }).unwrap();
    let (_, names) = write(&k, json!({"audio_tracks": "main_and_buses"}));
    assert_eq!(names, ["mix - Voices.wav", "mix.wav"], "a bus that is muted");
    // two of a name are two files
    k.ok("track", json!({"op": "set", "track": "A4", "values": {"name": "dialogue"}}));
    let (_, names) = write(&k, json!({"audio_tracks": "tracks"}));
    assert_eq!(names, ["mix - A5.wav", "mix - Dialogue.wav", "mix - VO 旁白.wav", "mix - dialogue 2.wav"]);
}
/// Languages are those of streams that there are, and languages.
#[test]
fn languages_are_looked_at() {
    let k = film("b-streams-languages");
    for (v, words) in [("eng, Dialogue=zh-Hans, bgm=ja", ""), ("english", "names no language"), ("Dialogue=", "names no language"), ("Nobody=en", "no stream is called 'Nobody'; there are Dialogue, VO 旁白, BGM, SFX, A5")] {
        let f = k.run("render", json!({"op": "add", "start": false, "path": k.dir.join("x.mov"), "settings": {"codec": "prores422", "audio": "pcm24", "audio_tracks": "main_and_tracks", "audio_languages": v}}));
        match f {
            Ok(o) => assert!(words.is_empty(), "{v}: {o}"),
            Err(e) => assert!(!words.is_empty() && format!("{e:#}").contains(words), "{v}: {e:#}"),
        }
    }
    // without a bus there is none to write
    let e = empty("b-streams-none");
    e.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
    e.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1"}, "mode": "append"}));
    assert!(e.no("render", json!({"op": "add", "path": e.dir.join("x.wav"), "settings": {"kind": "audio_only", "audio": "pcm24", "audio_tracks": "buses"}})).contains("no bus"));
}
