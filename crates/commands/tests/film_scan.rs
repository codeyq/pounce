//! Film from a scanner (capture op=scan): held still by the holes along its edges, and its optical track heard under it.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}
const W: usize = 320;
const H: usize = 300;
/// Rows from one hole to the next; four to a frame, as on 35 mm.
const HOLE: f64 = 64.0;
const PITCH: f64 = HOLE * 4.0;
const FPS: f64 = 24.0;
/// Rows of the film above the frame that every picture shows too.
const OVER: f64 = 22.0;
const TONE: f64 = 440.0;
/// How the scanner let the film lie in each picture: pixels right and down.
const JITTER: [[f64; 2]; 6] = [[0.0, 0.0], [1.0, -2.0], [-1.0, 3.0], [2.0, 1.0], [-2.0, -3.0], [0.0, 2.0]];

/// Light of the film at x pixels, f rows from its start: holes along both edges in dark film, a picture, and a bilateral track of variable
/// area that says the tone.
fn light(x: f64, f: f64) -> f64 {
    let hw = 0.05 * W as f64;
    for e in [0.03 * W as f64, W as f64 - 0.03 * W as f64 - hw] {
        if x >= e && x < e + hw && f.rem_euclid(HOLE) < 0.55 * HOLE {
            return 1.0;
        }
        if x >= e - 3.0 && x < e + hw + 3.0 {
            return 0.1;
        }
    }
    if (44.0..56.0).contains(&x) {
        let half = 6.0 * (0.5 + 0.4 * (2.0 * std::f64::consts::PI * TONE * f / (PITCH * FPS)).sin());
        return if (x - 50.0).abs() < half { 0.85 } else { 0.08 };
    }
    0.3 + 0.25 * ((x * 0.031 + (f / PITCH).floor() * 0.7).sin() * (f * 0.017).cos())
}
/// `frames` pictures of a scan, as numbered PNG files.
fn scan(dir: &Path, frames: usize) {
    std::fs::create_dir_all(dir).unwrap();
    for n in 0..frames {
        let j = JITTER[n % JITTER.len()];
        let mut rgb = vec![0u8; W * H * 3];
        for y in 0..H {
            for x in 0..W {
                // (8 across, for the grey edges of the track)
                let v = (0..8).map(|i| light(x as f64 + (i as f64 + 0.5) / 8.0 - j[0], n as f64 * PITCH - OVER + j[1] + y as f64 + 0.5)).sum::<f64>() / 8.0;
                let b = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                rgb[(y * W + x) * 3..(y * W + x) * 3 + 3].copy_from_slice(&[b, b, b]);
            }
        }
        std::fs::write(dir.join(format!("scan.{n:04}.png")), pn_vision::synth::png(W, H, &rgb)).unwrap();
    }
}
/// The samples of a WAV file of 32-bit floats.
fn wav(p: &str) -> (u32, Vec<f32>) {
    let d = std::fs::read(p).unwrap();
    let u16_at = |i: usize| u16::from_le_bytes([d[i], d[i + 1]]);
    let u32_at = |i: usize| u32::from_le_bytes(d[i..i + 4].try_into().unwrap());
    let mut i = 12;
    let (mut rate, mut format, mut bits) = (0, 0, 0);
    while i + 8 <= d.len() {
        let (id, len) = (&d[i..i + 4], u32_at(i + 4) as usize);
        if id == b"fmt " {
            (format, rate, bits) = (u16_at(i + 8), u32_at(i + 12), u16_at(i + 22));
        }
        if id == b"data" {
            let body = &d[i + 8..(i + 8 + len).min(d.len())];
            assert!(bits == 32 && (format == 3 || format == 0xFFFE), "format {format}, {bits} bits");
            return (rate, body.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect());
        }
        i += 8 + len + (len & 1);
    }
    panic!("no data in {p}")
}

#[test]
fn a_scan_is_held_by_its_holes_and_its_track_is_heard_under_it() {
    let dir = root().join("target/scratch/film_scan/case");
    let _ = std::fs::remove_dir_all(&dir);
    set_cache_dir(Some(dir.join("cache")));
    let frames = 36;
    scan(&dir.join("scan"), frames);
    let app = App::new(Engine::new());
    let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
    // without pictures it says what to do instead
    let e = app.call(&Ctx::none(), "capture", json!({"op": "scan"})).err().expect("a scan without pictures is refused").to_string();
    assert!(e.contains("drives no film scanner") && e.contains("as_sequence=true"), "{e}");
    call("media_import", json!({"paths": [dir.join("scan").join("scan.0000.png").to_string_lossy()], "as_sequence": true, "rate": "24"}));
    let media = *app.engine.doc.snapshot().media.keys().next().unwrap();
    call("timeline", json!({"op": "from_media", "name": "Film", "media": [format!("media:{media}")]}));
    let seq = app.engine.doc.snapshot().active().unwrap().clone();
    let clip = seq.video[0].clips[0].id;
    assert_eq!(seq.video[0].clips[0].dur, seq.rate.from_frame(frames as i64), "one clip of all pictures");

    // pictures that are not there are not scanned, and nothing changes
    let undo = app.engine.doc.snapshot();
    let e = app.call(&Ctx::none(), "capture", json!({"op": "scan", "clips": ["clip:999999"]})).err().expect("a clip that is not there is refused").to_string();
    assert!(e.contains("999999"), "{e}");
    let now = app.engine.doc.snapshot();
    let tracks = |p: &pn_model::Project| p.active().map(|q| (q.video.len(), q.audio.len(), q.audio.iter().map(|t| t.clips.len()).sum::<usize>()));
    assert!(now.media.len() == undo.media.len() && tracks(&now) == tracks(&undo), "nothing changed");
    let o = call("capture", json!({"op": "scan", "clips": [format!("clip:{clip}")]}));
    // held still by its holes, as the scanner moved it and nothing else
    let p = app.engine.doc.snapshot();
    let s = p.active().unwrap().clip(clip).unwrap().stabilization.clone().expect("stabilised");
    assert!(s.measured == StabModel::Perforations && s.model == StabModel::Perforations && s.lock && s.smooth == 0.0, "{s:?}");
    let st = &o["steady"]["clips"][0];
    let (before, after) = (st["shake_px"]["before"].as_f64().unwrap(), st["shake_px"]["after"].as_f64().unwrap());
    assert!(before > 1.0 && after < 0.2 * before, "shake {before} px before, {after} after: {st}");
    // the sound: 35 mm, a frame of 256 rows, 21 frames later than it lies on the film
    let heard = &o["sound"][0];
    assert_eq!(heard["read"]["film"], "35 mm", "{heard}");
    assert_eq!(heard["read"]["advance_frames"], 21);
    assert!((heard["read"]["rows_per_frame"].as_f64().unwrap() - PITCH).abs() < 0.5, "{heard}");
    let t = &heard["read"]["track"];
    assert!((t[0].as_f64().unwrap() * W as f64 - 44.0).abs() < 2.0 && (t[1].as_f64().unwrap() * W as f64 - 56.0).abs() < 2.0, "track at {t}");
    // a clip of it under the pictures, as long as they are and linked to them
    let sid: Id = heard["sound"].as_str().unwrap().trim_start_matches("clip:").parse().unwrap();
    let p = app.engine.doc.snapshot();
    let seq = p.active().unwrap();
    let k = seq.clip(sid).expect("the sound is on the timeline");
    let pic = seq.clip(clip).unwrap();
    assert!(seq.audio.iter().any(|t| t.index_of(sid).is_some()), "on a track of sound");
    assert_eq!((k.start, k.dur), (pic.start, pic.dur), "under the pictures");
    assert!(k.link != 0 && k.link == pic.link, "linked to them");
    // the file: the tone, after 21 frames of silence
    let (rate, x) = wav(heard["path"].as_str().unwrap());
    assert_eq!(rate, 48_000);
    assert!(((x.len() as f64) - frames as f64 / FPS * 48_000.0).abs() <= 2.0, "{} samples", x.len());
    let rms = |a: f64, b: f64| {
        let v = &x[(a * 48_000.0) as usize..(b * 48_000.0) as usize];
        (v.iter().map(|s| (*s as f64).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
    };
    let silent = rms(0.0, 21.0 / FPS - 0.02);
    let loud = rms(21.0 / FPS + 0.1, frames as f64 / FPS - 0.02);
    assert!(silent < 0.01 && loud > 0.3, "rms {silent:.4} before the sound comes, {loud:.3} after");
    // its pitch: crossings of zero upwards over half a second
    let v = &x[(1.0 * 48_000.0) as usize..(1.45 * 48_000.0) as usize];
    let ups = v.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f64 / 0.45;
    assert!((ups - TONE).abs() < TONE * 0.02, "{ups:.1} Hz for {TONE} Hz");
    // undo takes the sound back in one step
    call("undo", json!({}));
    assert!(app.engine.doc.snapshot().active().unwrap().clip(sid).is_none(), "undo takes the sound away");
}
