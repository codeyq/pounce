//! One timeline, many files (out-variants): shapes, resolutions, lengths and languages at once, each in its own file, each what it is to be. Pictures and
//! sound; movies that are verified need the encoder: `formats_movies::variants_are_verified`.
mod common;
use common::*;
use pn_base::*;
use serde_json::{Value, json};
use std::path::Path;

fn read(f: &Path, lang: &str) -> String {
    let i = pn_media::load_image(f).unwrap();
    let rgb: Vec<u8> = i.px.iter().flat_map(|p| [p[0], p[1], p[2]].map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)).collect();
    pn_vision::apple::text(&pn_vision::frames::Picture::from_rgb(i.w, i.h, &rgb), &[lang], true, None).unwrap().iter().map(|l| l.text.clone()).collect::<Vec<_>>().join(" | ")
}
fn all(k: &Kit, o: &Value) -> Vec<(String, std::path::PathBuf, String)> {
    o["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|j| {
            let r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
            assert_eq!(r["state"], "done", "{r}");
            (j["name"].as_str().unwrap().to_string(), j["path"].as_str().unwrap().into(), j["job"].as_str().unwrap().to_string())
        })
        .collect()
}
#[test]
fn every_variant_is_a_file_of_its_own() {
    let k = empty("b-variants");
    k.ok("timeline", json!({"op": "create", "name": "Master", "rate": "25", "size": [1280, 720], "video_tracks": 2, "audio_tracks": 1}));
    for (i, g) in ["solid", "gradient", "grid", "ramp"].iter().enumerate() {
        k.ok("place", json!({"source": {"kind": "generator", "generator": g, "duration": format!("{}f", 75 + 10 * i), "name": format!("S{i}")}, "mode": "append"}));
    }
    let wav = k.dir.join("tone.wav");
    let s: Vec<f32> = (0..15 * 48_000).flat_map(|n| [((n as f64 / 48_000.0 * (300.0 + n as f64 / 2400.0)) * std::f64::consts::TAU).sin() as f32 * 0.2; 2]).collect();
    pn_audio::offline::write_wav(&wav, 48_000, 2, 24, &s).unwrap();
    let m = k.ok("media_import", json!({"paths": [wav]}))["imported"][0]["id"].as_str().unwrap().to_string();
    k.ok("place", json!({"source": {"media": m, "in": 0, "out": 14.4}, "mode": "overwrite", "audio_track": "A1", "at": 0}));
    for (n, (name, text)) in [("Subtitles zh", "你好世界"), ("Subtitles en", "Hello world")].into_iter().enumerate() {
        k.ok("track", json!({"op": "add", "kind": "subtitle", "name": name}));
        k.ok("subtitle", json!({"op": "add", "track": format!("S{}", n + 1), "at": "0", "dur": "3", "text": text}));
    }
    let length = k.app.project().active().unwrap().duration().secs();
    // a shape, a resolution, a length, languages
    let mut want = vec![];
    for (args, size, secs, says, not) in [
        (json!({"shape": "9:16", "language": "en", "name": "Vertical EN"}), (720u32, 1280u32), length, "Hello", "你好"),
        (json!({"shape": "1:1", "language": "zh", "name": "Square ZH"}), (720, 720), length, "你好", "Hello"),
        (json!({"secs": 6, "language": "en", "name": "Short EN"}), (1280, 720), 6.0, "Hello", "你好"),
        (json!({"size": [640, 360], "language": "zh", "name": "Small ZH"}), (640, 360), length, "你好", "Hello"),
    ] {
        let mut a = args.clone();
        a["op"] = json!("create");
        a["reframe"] = json!(true);
        k.ok("variant", a);
        want.push((args["name"].as_str().unwrap().to_string(), size, secs, says, not));
    }
    // the size of a variant is what it says, the folder has a file for each and nothing else
    let out = k.dir.join("out");
    let o = k.ok("variant", json!({"op": "render", "folder": out, "settings": {"kind": "still", "image_format": "png16"}}));
    let made = all(&k, &o);
    assert_eq!(made.len(), 4, "{o}");
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 4);
    for (name, size, _, says, not) in &want {
        let f = &made.iter().find(|x| x.0 == *name).unwrap_or_else(|| panic!("no {name}: {made:?}")).1;
        assert_eq!(f.extension().unwrap(), "png");
        let i = pn_media::probe(f).unwrap();
        assert_eq!((i.video[0].width, i.video[0].height), *size, "{name}");
        // its captions, in its language alone
        let t = read(f, if *says == "你好" { "zh-Hans" } else { "en-US" });
        assert!(t.contains(says) && !t.contains(not), "{name}: {t}");
    }
    // as long as it was made to be, verified against its job
    let sound = k.dir.join("sound");
    let o = k.ok("variant", json!({"op": "render", "folder": sound, "settings": {"kind": "audio_only", "audio": "pcm24"}}));
    for (name, f, job) in all(&k, &o) {
        assert_eq!(f.extension().unwrap(), "wav");
        let w = want.iter().find(|w| w.0 == name).unwrap();
        let d = pn_media::probe(&f).unwrap().duration.secs();
        assert!((d - w.2).abs() <= 0.5 && (w.2 == length) == ((d - length).abs() < 0.05), "{name}: {d} s for {}", w.2);
        let v = k.ok("qc", json!({"op": "verify", "path": f, "job": job}));
        assert_eq!(v["pass"], true, "{name}: {v}");
    }
    // pictures that move
    let o = k.ok("variant", json!({"op": "render", "folder": k.dir.join("gif"), "settings": {"kind": "animation", "animation": "gif", "rate": "5"}}));
    for (name, f, _) in all(&k, &o) {
        let w = want.iter().find(|w| w.0 == name).unwrap();
        let i = pn_media::probe(&f).unwrap();
        assert_eq!((f.extension().unwrap().to_str(), i.video[0].width, i.video[0].height), (Some("gif"), w.1.0, w.1.1), "{name}");
        assert!((i.duration.secs() - w.2).abs() < 0.7, "{name}: {}", i.duration.secs());
    }
    // a variant that is behind its master is not delivered as if it were not
    k.ok("marker", json!({"op": "add", "at": "1", "name": "m"}));
    k.ok("param_set", json!({"target": format!("clip:{}", k.app.project().active().unwrap().video[0].clips[0].id), "values": {"opacity": 50}}));
    assert!(k.no("variant", json!({"op": "render", "folder": k.dir.join("late"), "settings": {"kind": "still", "image_format": "png16"}})).contains("behind"));
    let _ = Time::ZERO;
}
