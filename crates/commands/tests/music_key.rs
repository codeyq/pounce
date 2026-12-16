//! `audio_process op=key`: the key of composed music is the one it was written in, and it is set on the pitch correction and harmony of the timeline.
mod common;
use common::*;
use pn_base::Time;
use pn_model::*;
use serde_json::json;

/// "D♭ major" -> 1.
fn tonic(name: &str) -> usize {
    let n = name.split(' ').next().unwrap();
    ["C", "C♯ D♭", "D", "E♭ D♯", "E", "F", "F♯ G♭", "G", "A♭ G♯", "A", "B♭ A♯", "B"].iter().position(|x| x.split(' ').any(|y| y == n)).unwrap()
}
#[test]
fn the_key_of_music_is_the_one_it_was_written_in() {
    let k = empty("music-key");
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [320, 180]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    let mut right = 0;
    let mut last = (String::new(), String::new());
    for (style, seed) in [("piano", 1), ("upbeat", 2), ("tech", 3), ("travel", 4), ("lofi", 5)] {
        let o = k.ok("sound_library", json!({"op": "compose", "style": style, "seed": seed}));
        let clip = o["clip"].as_str().unwrap().to_string();
        let got = k.ok("audio_process", json!({"op": "key", "clips": [clip.clone()], "apply": false}));
        let (w, g) = (o["key"].as_str().unwrap(), got["key"].as_str().unwrap());
        println!("{style}: written in {w}, found {g} ({})", got["clips"][0]["confidence"]);
        right += (tonic(w) == tonic(g) && w.split(' ').nth(1) == g.split(' ').nth(1)) as usize;
        last = (clip, g.to_string());
    }
    assert!(right >= 4, "{right} of 5 found");
    // set on what tunes a voice, in one step
    k.ok("fx", json!({"op": "add", "target": "track:A1", "type": "pitch_correct"}));
    let o = k.ok("audio_process", json!({"op": "key", "clips": [last.0]}));
    assert_eq!((o["set"].as_i64(), o["key"].as_str()), (Some(1), Some(last.1.as_str())), "{o}");
    let p = k.p();
    let s = schemas::audio_fx("pitch_correct").unwrap();
    let e = p.active().unwrap().audio.iter().flat_map(|t| &t.afx).find(|e| e.kind == "pitch_correct").unwrap();
    let v = |id: &str| e.params.get(s, s.find(id).unwrap(), Time::ZERO)[0] as usize;
    assert_eq!(v("tonic"), tonic(&last.1));
    assert_eq!(s.defs[s.find("scale").unwrap()].choices[v("scale")], last.1.split(' ').nth(1).unwrap());
    // silence has no key: a clip of four seconds of it is refused, and says so
    let f = k.dir.join("silence.wav");
    pn_audio::offline::write_wav(&f, 48000, 2, 32, &vec![0.0f32; 2 * 48000 * 4]).unwrap();
    let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    k.ok("place", json!({"source": {"media": m}, "mode": "append"}));
    let media: u64 = m.as_str().and_then(|m| m.trim_start_matches("media:").parse().ok()).unwrap();
    let quiet = k.p().active().unwrap().audio.iter().flat_map(|t| t.clips.iter()).find(|c| c.media == media).map(|c| format!("clip:{}", c.id)).unwrap();
    let e = k.no("audio_process", json!({"op": "key", "clips": [quiet]}));
    println!("silence: {e}");
    assert!(e.contains("no key"), "{e}");
}
