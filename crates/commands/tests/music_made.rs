//! `sound_library op=compose`: music that is made here lies under the film and ends with it.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::path::Path;

fn film(name: &str, secs: u32) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180]}));
    k.ok("project", json!({"op": "save_as", "path": k.dir.join("Film.pounce")}));
    k.ok("timeline", json!({"op": "create", "name": "Film", "rate": "25", "size": [320, 180]}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "gradient", "duration": secs.to_string()}, "mode": "append"}));
    k
}
fn music(k: &Kit) -> Vec<(String, f64, f64)> {
    let p = k.p();
    p.active().unwrap().audio.iter().filter(|t| t.name == "Music").flat_map(|t| &t.clips).map(|c| (p.media[&c.media].name.clone(), c.start.secs(), c.end().secs())).collect()
}
#[test]
fn music_lies_under_the_film_and_ends_with_it() {
    let _home = Home::new();
    let k = film("music-made", 24);
    // a rehearsal leaves nothing beside the project
    let o = k.ok("sound_library", json!({"op": "compose", "style": "lofi", "dry_run": true}));
    assert!(o["clip"].is_string() && music(&k).is_empty() && !k.dir.join("Music").exists() && !k.dir.join("Audio").exists(), "{o}");
    let o = k.ok("sound_library", json!({"op": "compose", "style": "lofi"}));
    let f = o["path"].as_str().unwrap().to_string();
    assert!(Path::new(&f).is_file() && f.starts_with(&*k.dir.canonicalize().unwrap().to_string_lossy()) || Path::new(&f).starts_with(&k.dir), "{f}");
    assert_eq!((music(&k).len(), o["seconds"].as_f64(), o["volume"].as_f64(), o["seed"].as_i64()), (1, Some(24.0), Some(0.0), Some(1)), "{o}");
    assert_eq!((music(&k)[0].1, music(&k)[0].2), (0.0, 24.0));
    assert_eq!(validate::validate(&k.p()), Vec::<String>::new());
    // another style, and another piece: the one before goes, and one step brings it back
    let first = music(&k);
    k.ok("sound_library", json!({"op": "compose", "style": "piano"}));
    assert!(music(&k).len() == 1 && music(&k) != first, "{:?}", music(&k));
    let o = k.ok("sound_library", json!({"op": "compose", "style": "piano"}));
    assert_eq!((o["seed"].as_i64(), music(&k).len()), (Some(2), 1));
    k.ok("history", json!({"op": "undo", "count": 2}));
    assert_eq!(music(&k), first);
    // somebody speaks: it is quieter; from a place, of a length
    let wav = k.dir.join("voice.wav");
    pn_audio::offline::write_wav(&wav, 48_000, 1, 16, &(0..48_000 * 10).map(|i| 0.1 * (i as f32 * 0.03).sin()).collect::<Vec<_>>()).unwrap();
    let m = k.ok("media_import", json!({"paths": [wav]}))["imported"][0]["id"].clone();
    k.ok("place", json!({"source": m, "mode": "overwrite", "at": 0, "audio_track": "A1"}));
    let o = k.ok("sound_library", json!({"op": "compose", "style": "ambient", "at": "4s", "secs": 8}));
    assert_eq!(o["volume"].as_f64(), Some(-12.0), "{o}");
    assert!(music(&k).iter().any(|x| (x.1, x.2) == (4.0, 12.0)), "{:?}", music(&k));
    // into the pool alone
    let n = music(&k).len();
    let o = k.ok("sound_library", json!({"op": "compose", "style": "upbeat", "secs": 10, "place": false}));
    assert!(o["media"].is_string() && o["clip"].is_null() && music(&k).len() == n, "{o}");
    for (v, words) in [(json!({"style": "polka"}), "cinematic"), (json!({"style": "lofi", "secs": 2}), "6")] {
        let mut a = json!({"op": "compose"});
        v.as_object().unwrap().iter().for_each(|(k, v)| a[k] = v.clone());
        let e = k.no("sound_library", a);
        assert!(e.contains(words), "{e}");
    }
}
/// Its beats are found where they are: a montage is cut to it.
#[test]
fn its_beats_are_found() {
    let _home = Home::new();
    let k = film("music-beats", 30);
    for style in ["upbeat", "travel", "tech"] {
        let o = k.ok("sound_library", json!({"op": "compose", "style": style, "secs": 30, "place": false}));
        let b: Value = k.ok("assemble", json!({"op": "music", "music": o["media"]}));
        let (want, found) = (o["bpm"].as_f64().unwrap(), b["bpm"].as_f64().unwrap_or_else(|| panic!("{b}")));
        let r = found / want;
        assert!([0.5, 1.0, 2.0].iter().any(|k| (r / k - 1.0).abs() < 0.03), "{style}: {found} bpm of {want}");
    }
}
