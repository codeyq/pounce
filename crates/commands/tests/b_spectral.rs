//! aud-spectral and aud-match by command: tones appear at their very lines and rows, phase and goniometer say how two sides go together; a recording made like another one.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const SR: u32 = 48000;
struct Rig {
    app: Arc<App>,
    dir: PathBuf,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// Every sound is a medium (from 7 on) and a clip (from 30 on) on a track of its own.
fn rig(name: &str, sounds: &[Vec<[f32; 2]>]) -> Rig {
    let dir = std::env::temp_dir().join(format!("pn-b-spectral-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    p.path = dir.join("s.pounce").to_string_lossy().into_owned();
    let mut audio = vec![];
    for (k, x) in sounds.iter().enumerate() {
        let k = k as u64;
        let f = dir.join(format!("{k}.wav"));
        pn_audio::offline::write_wav(&f, SR, 2, 32, x.as_flattened()).unwrap();
        let dur = Time::from_scale(x.len() as i64, SR as i64);
        let a = vec![AudioStream { codec: "pcm".into(), channels: 2, sample_rate: SR, layout: "stereo".into(), duration: dur, ..Default::default() }];
        p.add_media(MediaItem { id: 7 + k, name: format!("{k}.wav"), path: f.to_string_lossy().into(), info: MediaInfo { duration: dur, audio: a, ..Default::default() }, ..Default::default() });
        let c = Arc::new(Clip { id: 30 + k, media: 7 + k, name: format!("sound {k}"), dur, ..Default::default() });
        audio.push(Arc::new(Track { id: 20 + k, kind: TrackKind::Audio, clips: vec![c], ..Default::default() }));
    }
    let v = Arc::new(Track { id: 10, kind: TrackKind::Video, ..Default::default() });
    p.active_sequence = p.add_sequence(Sequence { name: "T".into(), rate: FrameRate::new(25, 1), width: 1920, height: 1080, video: vec![v], audio, ..Default::default() });
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    Rig { app: App::new(e), dir }
}
impl Rig {
    fn out(&self, tool: &str, v: Value) -> pn_commands::Out {
        self.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}"))
    }
    #[track_caller]
    fn run(&self, tool: &str, v: Value) -> Value {
        self.out(tool, v).json
    }
    fn refused(&self, tool: &str, v: Value) -> String {
        match self.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, v.clone()) {
            Ok(o) => panic!("{tool} {v} was taken: {}", o.json),
            Err(e) => format!("{e:#}"),
        }
    }
    /// The picture of an answer: width, height, RGB.
    fn picture(&self, tool: &str, v: Value) -> (Value, usize, usize, Vec<[f32; 3]>) {
        let o = self.out(tool, v);
        let f = self.dir.join("p.png");
        std::fs::write(&f, &o.images[0].bytes).unwrap();
        let i = pn_media::load_image(&f).unwrap();
        (o.json, i.w as usize, i.h as usize, i.px.iter().map(|p| [p[0], p[1], p[2]]).collect())
    }
}
fn tones(n: usize, of: &[(f64, f64)]) -> Vec<[f32; 2]> {
    (0..n)
        .map(|i| {
            let v = of.iter().map(|(hz, a)| (i as f64 * hz / SR as f64 * std::f64::consts::TAU).sin() * a).sum::<f64>() as f32;
            [v, v]
        })
        .collect()
}
/// "tones appear at exact bins": the line, the level, the frequency beside it, the row of the picture.
#[test]
fn tones_appear_at_their_lines() {
    let size = 4096usize;
    let bin = SR as f64 / size as f64;
    let lines = [(10usize, 0.1), (128, 0.5), (777, 0.05), (1700, 0.02)];
    let of: Vec<(f64, f64)> = lines.iter().map(|(k, a)| (*k as f64 * bin, *a)).collect();
    let r = rig("lines", &[tones(SR as usize * 4, &of)]);
    for target in ["media:7", "track:A1", "master"] {
        let o = r.run("audio_measure", json!({"op": "spectrum", "target": target, "size": size, "from": 0.5, "to": 3.5}));
        assert_eq!(o["line_hz"], json!(bin));
        let db: Vec<f64> = o["db"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap_or(-200.0)).collect();
        assert_eq!(db.len(), size / 2 + 1);
        for (k, a) in lines {
            let want = 20.0 * f64::log10(a);
            assert!((db[k] - want).abs() < 0.06, "{target} line {k}: {} of {want}", db[k]);
            assert!(db[k] > db[k - 1] + 5.9 && db[k] > db[k + 1] + 5.9, "{target} line {k}");
            // three lines away a Hann window has nothing left of it
            assert!(db[k + 3] < want - 60.0 && db[k - 3] < want - 60.0, "{target} line {k}: {} {}", db[k - 3], db[k + 3]);
        }
        let peaks = o["peaks"].as_array().unwrap();
        for (i, k) in [128, 10, 777, 1700].into_iter().enumerate() {
            assert!(peaks[i]["line"] == json!(k) && (peaks[i]["hz"].as_f64().unwrap() - k as f64 * bin).abs() < 0.02, "{target}: {}", peaks[i]);
        }
    }
    // between two lines the frequency is told to a tenth of one
    let r = rig("between", &[tones(SR as usize * 3, &[(1234.5, 0.3)])]);
    for size in [1024, 4096, 16384, 65536] {
        let o = r.run("audio_measure", json!({"op": "spectrum", "target": "media:7", "size": size}));
        let hz = o["peaks"][0]["hz"].as_f64().unwrap();
        assert!((hz - 1234.5).abs() < 0.1 * SR as f64 / size as f64, "{size}: {hz}");
    }
    let o = r.run("audio_measure", json!({"op": "spectrum", "target": "media:7"}));
    assert!(o["hz"].as_array().unwrap().len() == 60 && (o["peaks"][0]["hz"].as_f64().unwrap() - 1234.5).abs() < 0.6, "{}", o["peaks"]);
    assert!(r.refused("audio_measure", json!({"op": "spectrum", "target": "media:7", "size": 3000})).contains("power of two"));
    assert!(r.refused("audio_measure", json!({"op": "spectrum", "target": "media:7", "size": 65536, "from": 0, "to": 1})).contains("too short"));
}
/// The spectrogram has a tone in its row for as long as it sounds, and nothing beside it.
#[test]
fn a_spectrogram_shows_when_and_where() {
    let n = SR as usize;
    // each at a line of the spectrum: 8, 86 and 683 of 4096
    const LINE: f64 = SR as f64 / 4096.0;
    let mut x = tones(n, &[(8.0 * LINE, 0.5)]);
    x.extend(tones(n, &[(86.0 * LINE, 0.5)]));
    x.extend(tones(n, &[(683.0 * LINE, 0.5)]));
    x.extend(vec![[0.0; 2]; n]);
    let r = rig("gram", &[x]);
    let (o, w, h, px) = r.picture("audio_measure", json!({"op": "spectrogram", "target": "media:7", "width": 400, "height": 240}));
    assert_eq!((w, h), (400, 240));
    assert!((o["seconds_per_px"].as_f64().unwrap() - 0.01).abs() < 1e-6);
    let light = |x: usize, y: usize| px[y * w + x].iter().sum::<f32>();
    for (from, hz) in [(0, 8.0 * LINE), (100, 86.0 * LINE), (200, 683.0 * LINE)] {
        let want = (1.0 - (hz / 20.0).ln() / 1000f64.ln()) * h as f64 - 0.5;
        for col in from + 10..from + 90 {
            let row = (0..h).max_by(|a, b| light(col, *a).total_cmp(&light(col, *b))).unwrap();
            // (a row, and half a line where lines are wider than rows)
            let most = 1.0 + 0.5 * LINE / (hz * (1000f64.ln() / h as f64));
            assert!((row as f64 - want).abs() <= most, "{hz} Hz at column {col}: row {row} of {want:.1}");
            // a third of an octave away it is dark, at the level of nothing a decade away
            assert!(light(col, (row as i64 + 60).rem_euclid(h as i64) as usize) < 0.35 * light(col, row), "{hz} at {col}");
        }
    }
    for hz in [100.0, 1000.0, 10000.0] {
        assert!(o["rows"].as_array().unwrap().iter().any(|m| m["hz"] == json!(hz)), "{o}");
    }
    for col in 310..400 {
        assert!((0..h).all(|y| light(col, y) < 0.1), "silence at {col}");
    }
}
#[test]
fn phase_says_how_the_sides_go_together() {
    let n = SR as usize * 2;
    let mut s = 7u64;
    let mut noise = move || {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((s >> 33) as f64 / (1u64 << 31) as f64 - 0.5) as f32
    };
    let mono: Vec<[f32; 2]> = (0..n).map(|_| { let v = noise(); [v, v] }).collect();
    let anti: Vec<[f32; 2]> = mono.iter().map(|f| [f[0], -f[1]]).collect();
    let wide: Vec<[f32; 2]> = (0..n).map(|_| [noise(), noise()]).collect();
    let left: Vec<[f32; 2]> = mono.iter().map(|f| [f[0], 0.0]).collect();
    // half of the time together, half against each other
    let both: Vec<[f32; 2]> = mono.iter().enumerate().map(|(i, f)| if i < n / 2 { *f } else { [f[0], -f[1]] }).collect();
    let r = rig("phase", &[mono, anti, wide, left, both]);
    let of = |k: usize| r.picture("audio_measure", json!({"op": "phase", "target": format!("media:{}", 7 + k), "width": 200}));
    let near = |v: &Value, w: f64, d: f64| (v.as_f64().unwrap() - w).abs() <= d;
    for (k, want) in [(0, 1.0), (1, -1.0), (2, 0.0), (3, 0.0), (4, 0.0)] {
        let (o, w, h, px) = of(k);
        assert!(near(&o["correlation"], want, 0.02), "{k}: {}", o["correlation"]);
        assert_eq!((w, h), (200, 200));
        let lit: Vec<(i64, i64)> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).filter(|(x, y)| px[y * w + x].iter().sum::<f32>() > 0.9).map(|(x, y)| (x as i64 - 100, y as i64 - 100)).collect();
        assert!(lit.len() > 20, "{k}");
        match k {
            // straight up, flat, along the way of the left side
            0 => assert!(lit.iter().all(|p| p.0.abs() <= 1), "{lit:?}"),
            1 => assert!(lit.iter().all(|p| p.1.abs() <= 1)),
            3 => assert!(lit.iter().all(|p| (p.0 - p.1).abs() <= 1), "{:?}", &lit[..8]),
            _ => {}
        }
    }
    let o = of(4).0;
    let c: Vec<f64> = o["correlations"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    assert!(c.len() == 20 && c[..10].iter().all(|v| *v > 0.99) && c[10..].iter().all(|v| *v < -0.99) && near(&o["lowest"], -1.0, 0.01), "{c:?}");
    // a sound on both sides has nothing in its side, and one against itself nothing in its middle
    let o = of(0).0;
    assert!(o["rms_dbfs"]["side"].is_null() && near(&o["rms_dbfs"]["middle"], o["rms_dbfs"]["left"].as_f64().unwrap(), 0.06));
    assert!(of(1).0["rms_dbfs"]["middle"].is_null());
}

// ------------------------------------------------------------------ match
/// Speech of a kind: pulses through moving resonances, words with pauses, coloured by a filter, in a room with noise of its own.
fn speech(seed: u64, f0: f64, level: f64, tilt: [f64; 3], noise: f64, dark: f64) -> Vec<[f32; 2]> {
    let n = SR as usize * 8;
    let mut s = seed;
    let mut rnd = move || {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (s >> 33) as f64 / (1u64 << 30) as f64 - 1.0
    };
    let vowels = [[730.0, 1090.0, 2440.0], [270.0, 2290.0, 3010.0], [390.0, 1990.0, 2550.0], [570.0, 840.0, 2410.0]];
    let mut x = vec![0.0f64; n];
    let (mut phase, mut st) = (0.0f64, [[0.0f64; 2]; 3]);
    for (i, v) in x.iter_mut().enumerate() {
        let t = i as f64 / SR as f64;
        let word = (t / 0.9).floor();
        let into = t - word * 0.9;
        let env = (into / 0.03).min((0.6 - into) / 0.06).clamp(0.0, 1.0);
        phase += f0 * (1.0 + 0.1 * (t * 4.1).sin()) / SR as f64;
        let mut e = rnd() * 0.02;
        if phase >= 1.0 {
            phase -= 1.0;
            e += 1.0
        }
        let f = vowels[word as usize % 4];
        let mut y = 0.0;
        for (k, z) in st.iter_mut().enumerate() {
            let r = (-std::f64::consts::PI * 110.0 / SR as f64).exp();
            let o = e + 2.0 * r * (std::f64::consts::TAU * f[k] / SR as f64).cos() * z[0] - r * r * z[1];
            *z = [o, z[0]];
            y += [1.0, 0.7, 0.5][k] * o * (1.0 - r);
        }
        // (consonants: there is something up there as well)
        *v = (y + rnd() * 0.01) * env;
    }
    // a colour: low, middle, high shelves by one-pole filters
    let (mut a, mut b) = (0.0f64, 0.0f64);
    let (mut d, mut q) = (0.0f64, 0.0f64);
    x.iter()
        .map(|v| {
            a += 0.04 * (v - a);
            b += 0.35 * (v - b);
            let y = a * tilt[0] + (b - a) * tilt[1] + (v - b) * tilt[2];
            let w = rnd() * noise;
            d += dark * (w - d);
            q = d;
            let z = (y * level + q) as f32;
            [z, z]
        })
        .collect()
}
/// A file of six channels is measured as it is, channel by channel, not what is left of it in two.
#[test]
fn a_file_of_six_channels_is_measured_as_it_is() {
    let r = rig("six", &[tones(SR as usize, &[(300.0, 0.1)])]);
    // -20 dBFS at the left rear, more of it in the LFE, which does not count (BS.1770-4: 1.41 for a surround, 0 for the LFE)
    let x: Vec<f32> = (0..SR as usize * 4)
        .flat_map(|i| {
            let v = ((i as f64 * 997.0 / SR as f64 * std::f64::consts::TAU).sin() * 0.1) as f32;
            [0.0, 0.0, 0.0, 5.0 * v, v, 0.0]
        })
        .collect();
    let f = r.dir.join("six.wav");
    pn_audio::offline::write_wav(&f, SR, 6, 32, &x).unwrap();
    let m = r.run("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
    let o = r.run("audio_measure", json!({"op": "loudness", "target": m}));
    assert_eq!(o["format"], "5.1", "{o}");
    assert!((o["integrated_lufs"].as_f64().unwrap() + 21.52).abs() < 0.06, "{o}");
    let rms: Vec<f64> = o["channels"].as_array().unwrap().iter().map(|c| c["rms_dbfs"].as_f64().unwrap_or(-200.0)).collect();
    assert!(rms.len() == 6 && (rms[4] + 23.01).abs() < 0.02 && (rms[3] + 9.03).abs() < 0.02 && rms[0] < -100.0, "{rms:?}");
    // what of it is left in two is told beside it
    assert!((o["stereo"]["integrated_lufs"].as_f64().unwrap() + 26.02).abs() < 0.1, "{o}");
}
#[track_caller]
fn pair(v: &Value) -> (f64, f64) {
    (v[0].as_f64().unwrap(), v[1].as_f64().unwrap())
}
/// "1/3-octave distance reduced ≥70%; loudness within 0.5 LU", and the pauses of the one sound as those of the other.
#[test]
fn a_recording_is_made_like_another() {
    let a = speech(3, 120.0, 0.5, [1.6, 1.0, 0.35], 0.004, 0.3);
    let b = speech(9, 205.0, 0.12, [0.4, 1.0, 1.9], 0.0004, 0.8);
    let r = rig("match", &[a, b]);
    let before = r.app.engine.doc.snapshot();
    let o = r.run("audio_process", json!({"op": "match", "clips": ["clip:31"], "ref": "clip:30"}));
    let k = &o["clips"][0];
    println!("{k}");
    let (was, is) = pair(&k["spectrum_apart_db"]);
    assert!(was > 4.0 && is < 0.3 * was, "{k}");
    let (_, l) = pair(&k["lufs"]);
    assert!((l - o["ref_lufs"].as_f64().unwrap()).abs() < 0.5, "{k}");
    let (was, is) = pair(&k["pauses_apart_db"]);
    assert!(was > 5.0 && is < 0.3 * was, "{k}");
    assert_eq!(k["effects"], json!(["match_eq", "room_tone"]));
    // what it says is what is there: measured by itself
    let loud = |t: &str| r.run("audio_measure", json!({"op": "loudness", "target": t}))["integrated_lufs"].as_f64().unwrap();
    assert!((loud("track:A2") - loud("track:A1")).abs() < 0.5);
    // ordinary effects and the volume of the clip; once more takes their place
    let fx = |r: &Rig| r.app.project().active().unwrap().clip(31).unwrap().afx.iter().map(|e| e.kind.clone()).collect::<Vec<_>>();
    assert_eq!(fx(&r), ["match_eq", "room_tone"]);
    let again = r.run("audio_process", json!({"op": "match", "clips": ["clip:31"], "ref": "media:7"}));
    assert_eq!(fx(&r), ["match_eq", "room_tone"]);
    println!("{again}");
    let (was, is) = pair(&again["clips"][0]["spectrum_apart_db"]);
    assert!(is < 0.3 * was, "{again}");
    // one step each
    r.run("history", json!({"op": "undo"}));
    r.run("history", json!({"op": "undo"}));
    assert_eq!(r.app.engine.doc.snapshot().sequences, before.sequences);
}
/// Each component alone, and how much of it.
#[test]
fn every_part_has_its_amount() {
    let a = speech(3, 120.0, 0.5, [1.6, 1.0, 0.35], 0.004, 0.3);
    let b = speech(9, 205.0, 0.12, [0.4, 1.0, 1.9], 0.0004, 0.8);
    let r = rig("parts", &[a, b]);
    let go = |v: Value| {
        let mut args = json!({"op": "match", "clips": ["clip:31"], "ref": "clip:30"});
        for (k, x) in v.as_object().unwrap() {
            args[k] = x.clone()
        }
        let o = r.run("audio_process", args);
        r.run("history", json!({"op": "undo"}));
        o
    };
    let gap = |o: &Value| { let (a, b) = pair(&o["clips"][0]["lufs"]); let w = o["ref_lufs"].as_f64().unwrap(); (w - a, w - b) };
    let full = go(json!({}));
    // the level alone, half of it
    let o = go(json!({"kinds": ["level"]}));
    assert!(o["clips"][0]["effects"] == json!([]) && gap(&o).1.abs() < 0.1, "{o}");
    let o = go(json!({"kinds": ["level"], "amount": 50}));
    assert!((gap(&o).1 / gap(&o).0 - 0.5).abs() < 0.02, "{o}");
    // the spectrum alone: its level stays what it was, more or less; half of it is between
    let o = go(json!({"kinds": ["eq"]}));
    assert!(o["clips"][0]["effects"] == json!(["match_eq"]) && o["clips"][0]["volume_db"] == 0.0, "{o}");
    let (was, is) = pair(&o["clips"][0]["spectrum_apart_db"]);
    let half = pair(&go(json!({"kinds": ["eq"], "amount": 50}))["clips"][0]["spectrum_apart_db"]).1;
    assert!(is < half && half < was && (half / was - 0.5).abs() < 0.15, "{was} {half} {is}");
    // the room alone
    let o = go(json!({"kinds": ["room"]}));
    assert!(o["clips"][0]["effects"] == json!(["room_tone"]) && o["clips"][0]["volume_db"] == 0.0, "{o}");
    let (was, is) = pair(&o["clips"][0]["pauses_apart_db"]);
    assert!(is < 0.3 * was);
    // amounts for each
    let o = go(json!({"amounts": {"room": 0, "level": 100, "eq": 30}}));
    assert_eq!(o["clips"][0]["effects"], json!(["match_eq"]));
    assert!(gap(&o).1.abs() < 0.5);
    assert!(pair(&full["clips"][0]["spectrum_apart_db"]).1 < pair(&o["clips"][0]["spectrum_apart_db"]).1);
    // a noisier recording loses its noise first
    let c = speech(5, 150.0, 0.3, [1.0; 3], 0.006, 0.3);
    let d = speech(3, 120.0, 0.5, [1.0; 3], 0.0008, 0.3);
    let r2 = rig("noisy", &[d, c]);
    let o = r2.run("audio_process", json!({"op": "match", "clips": ["clip:31"], "ref": "clip:30", "kinds": ["room", "level"]}));
    let (was, is) = pair(&o["clips"][0]["pauses_apart_db"]);
    assert!(o["clips"][0]["noise_reduced_db"].as_f64().unwrap_or(0.0) > 6.0 && is < 0.5 * was, "{o}");
    // what cannot be is refused with words
    for (v, why) in [
        (json!({"ref": "clip:99"}), "no clip:99"),
        (json!({"ref": "media:99"}), "no media:99"),
        (json!({"ref": "clip:30", "kinds": ["tone"]}), "eq, level, room"),
        (json!({"ref": "clip:30", "amounts": {"tone": 1}}), "eq, level, room"),
        (json!({"ref": "clip:30", "amounts": {"eq": 101}}), "0 to 100"),
        (json!({}), "ref"),
    ] {
        let mut args = json!({"op": "match", "clips": ["clip:31"]});
        for (k, x) in v.as_object().unwrap() {
            args[k] = x.clone()
        }
        let e = r.refused("audio_process", args);
        assert!(e.contains(why), "{v}: {e}");
    }
    // keyframes of the volume are left alone, and it says so
    r.run("param_set", json!({"target": "clip:31", "values": {"volume": {"keys": [{"t": 0, "v": 0}, {"t": 1, "v": -3}]}}}));
    let o = go(json!({}));
    assert!(o["clips"][0]["level_left"].as_str().is_some_and(|w| w.contains("keyframes")), "{o}");
}
/// Warp markers by command, undone in one step each, refused with words.
#[test]
fn warp_markers_by_command() {
    let r = rig("warp", &[tones(SR as usize * 4, &[(300.0, 0.2)])]);
    let before = r.app.engine.doc.snapshot();
    r.run("keyframe", json!({"op": "add", "target": "clip:30", "param": "warp", "at": 1.0}));
    r.run("keyframe", json!({"op": "add", "target": "clip:30", "param": "warp", "at": 3.0}));
    r.run("keyframe", json!({"op": "move", "target": "clip:30", "param": "warp", "at": 1.0, "to": 1.5}));
    let l = r.run("keyframe", json!({"op": "list", "target": "clip:30", "param": "warp"}));
    assert_eq!(l["markers"].as_array().unwrap().iter().map(|m| (m["at_s"].as_f64().unwrap(), m["holds_s"].as_f64().unwrap())).collect::<Vec<_>>(), [(1.5, 1.0), (3.0, 3.0)]);
    assert_eq!(l["stretch"], json!("auto"));
    r.run("param_set", json!({"target": "clip:30", "values": {"stretch": "voice"}}));
    assert_eq!(r.run("keyframe", json!({"op": "list", "target": "clip:30", "param": "warp"}))["stretch"], json!("voice"));
    r.run("keyframe", json!({"op": "remove", "target": "clip:30", "param": "warp", "at": 3.0}));
    assert_eq!(r.run("keyframe", json!({"op": "clear", "target": "clip:30", "param": "warp"}))["removed"], json!(1));
    for (v, why) in [
        (json!({"op": "add", "at": 9}), "inside of the clip"),
        (json!({"op": "move", "at": 1, "to": 2}), "it has none"),
        (json!({"op": "add"}), "at is required"),
        (json!({"op": "ease", "at": 1, "interp": "bezier"}), "warp markers"),
        (json!({"op": "add", "at": 1, "value": 3}), "op=move"),
    ] {
        let mut a = json!({"target": "clip:30", "param": "warp"});
        for (k, x) in v.as_object().unwrap() {
            a[k] = x.clone()
        }
        let e = r.refused("keyframe", a);
        assert!(e.contains(why), "{v}: {e}");
    }
    while r.app.engine.doc.undo() {}
    assert_eq!(r.app.engine.doc.snapshot().sequences, before.sequences);
}
