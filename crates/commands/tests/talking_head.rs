//! The workflow "Talking head" (`talking_head`): what somebody said, as a film.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

/// Somebody who speaks: a picture, and a sound that is loud while a sentence is said. (from, to, words)
const SAID: &[(f64, f64, &str)] = &[
    (0.5, 2.8, "Today we look at light."),
    (3.0, 3.4, "um"),
    (3.6, 6.4, "It falls from above in the morning."),
    (9.2, 12.0, "And from the side in the evening."),
    (12.3, 15.4, "That is why photographers wait."),
    (19.0, 21.8, "They wait for a long time."),
    (22.0, 24.6, "And then it is over."),
];
fn talk(name: &str) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [640, 360]}));
    k.ok("project", json!({"op": "save_as", "path": k.dir.join("P.pounce")}));
    k.ok("timeline", json!({"op": "create", "name": "Talk", "rate": "25", "size": [640, 360]}));
    let (w, h) = (640u32, 360u32);
    let px = (0..w * h).map(|i| [(i % w) as f32 / w as f32, (i / w) as f32 / h as f32, 0.4, 1.0]).collect();
    let pic = k.dir.join("face.png");
    std::fs::write(&pic, pn_media::encode_image(&pn_media::Image { w, h, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    let wav = k.dir.join("voice.wav");
    let x: Vec<f32> = (0..48_000 * 26).map(|i| { let t = i as f64 / 48_000.0; let on = SAID.iter().any(|s| t >= s.0 && t < s.1); if on { (0.08 * (t * 190.0 * 6.283).sin() * (1.0 + (t * 4.0 * 6.283).sin())) as f32 } else { 0.0 } }).collect();
    pn_audio::offline::write_wav(&wav, 48_000, 1, 16, &x).unwrap();
    let o = k.ok("media_import", json!({"paths": [pic, wav]}));
    let id = |n: &str| o["imported"].as_array().unwrap().iter().find(|m| m["name"].as_str().unwrap().starts_with(n)).unwrap()["id"].clone();
    k.ok("place", json!({"source": id("face"), "mode": "overwrite", "at": 0, "duration": "26s"}));
    k.ok("place", json!({"source": id("voice"), "mode": "overwrite", "at": 0, "audio_track": "A1"}));
    // (as the picture and the sound of one recording are)
    let q = k.p().active().unwrap().clone();
    k.ok("edit", json!({"op": "link", "clips": [format!("clip:{}", q.video[0].clips[0].id), format!("clip:{}", q.audio[0].clips[0].id)]}));
    let items: Vec<Value> = SAID.iter().map(|s| json!({"text": s.2, "start": s.0, "end": s.1})).collect();
    k.ok("transcript", json!({"op": "import", "id": id("voice"), "language": "en", "items": items}));
    k
}
#[test]
fn what_somebody_said_becomes_a_film() {
    let k = talk("talking-head");
    let r: Value = serde_json::from_str(include_str!("../../story/recipes/talking_head.json")).unwrap();
    let o = k.ok("recipe", json!({"op": "check", "recipe": r}));
    assert!(o["problems"].as_array().is_none_or(Vec::is_empty), "{o}");
    let was = k.p();
    let o = k.ok("recipe", json!({"op": "run", "id": "talking_head", "params": {"listen": false}}));
    let p = k.p();
    let s = p.active().unwrap();
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    // two long pauses and a filler are gone
    assert!(s.duration().secs() < 21.5, "{} s: {o}", s.duration().secs());
    let subs: Vec<String> = s.subs.iter().flat_map(|t| &t.clips).map(|c| c.gen_params.text("text").to_string()).collect();
    assert!(subs.len() >= 5 && !subs.iter().any(|t| t.trim() == "um"), "{subs:?}");
    let sc = schemas::clip_video();
    let z: Vec<f32> = s.video[0].clips.iter().map(|c| (c.video.v2(sc, schemas::cv::ZOOM, c.key_origin).x * 100.0).round() / 100.0).collect();
    assert!(z.len() >= 3 && z.windows(2).all(|w| w[0] != w[1]) && z.contains(&1.15), "{z:?}");
    // picture and sound end together
    assert!((s.video[0].clips.last().unwrap().end() - s.audio[0].clips.last().unwrap().end()).abs().secs() < 1.5);
    let loud = k.ok("audio_measure", json!({"op": "loudness"}));
    let lufs = loud["integrated_lufs"].as_f64().or_else(|| loud["integrated"].as_f64()).unwrap_or_else(|| panic!("{loud}"));
    assert!((lufs + 14.0).abs() < 0.6, "{lufs}");
    // one step takes all of it back
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(k.p().active().unwrap().duration(), was.active().unwrap().duration());
}
