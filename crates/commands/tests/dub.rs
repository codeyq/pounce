//! `subtitle op=dub`: subtitles said by a voice of this Mac, each when it is shown, on a track of their own; the others go down under it. (The voices of macOS
//! are stand-ins: a tone of 60 ms a letter.)
mod common;
use common::*;
use pn_speech::apple::voices::{self, Said, Voice};
use serde_json::json;

fn stand_in() {
    let v = |id: &str, l: &str| Voice { id: id.into(), name: id.into(), language: l.into(), quality: "default".into() };
    voices::pretend(Some(Box::new(move |q| {
        let all = vec![v("com.apple.voice.compact.zh-CN.Ting", "zh-CN"), v("com.apple.voice.compact.en-US.Sam", "en-US")];
        let said = q.map(|(text, _, way)| {
            let n = (text.chars().count() as f64 * 0.06 / way.speed as f64 * 22050.0) as usize;
            let tone = (0..n).map(|i| 0.3 * (i as f32 * 0.085).sin());
            Said { rate: 22050, samples: vec![0.0; 4000].into_iter().chain(tone).chain(vec![0.0; 4000]).collect() }
        });
        Ok((all, said))
    })))
}
/// Samples of a WAV file of 32-bit floats, one channel.
fn floats(b: &[u8]) -> Vec<f32> {
    let mut at = 12;
    while at + 8 <= b.len() {
        let n = u32::from_le_bytes(b[at + 4..at + 8].try_into().unwrap()) as usize;
        if &b[at..at + 4] == b"data" {
            return b[at + 8..(at + 8 + n).min(b.len())].chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
        }
        at += 8 + n + (n & 1)
    }
    panic!("no data")
}
#[test]
fn subtitles_are_said_each_when_it_is_shown() {
    stand_in();
    let k = empty("dub");
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [640, 360]}));
    k.ok("timeline", json!({"op": "create", "name": "T"}));
    let e = k.no("subtitle", json!({"op": "dub"}));
    assert!(e.contains("no subtitles"), "{e}");
    // something heard already, under which nothing was before
    k.ok("generator", json!({"op": "add", "type": "tone", "at": "0s", "dur": "10s"}));
    let short = "Hi there.";
    let long = "This one is far too long to be said in the little time that it has on the screen, even fast.";
    k.ok("subtitle", json!({"op": "add_many", "items": [
        {"text": short, "start": 1.0, "end": 2.5}, {"text": long, "start": 3.0, "end": 4.0}, {"text": "And the last one.", "start": 6.0, "end": 8.0}]}));
    let o = k.ok("subtitle", json!({"op": "dub", "fastest": 150}));
    println!("{o}");
    assert_eq!((o["subtitles"].as_u64(), o["at"].as_f64(), o["voice"].as_str()), (Some(3), Some(1.0), Some("com.apple.voice.compact.en-US.Sam")), "{o}");
    let second = o["said_faster"][0].as_str().unwrap().to_string();
    assert_eq!(o["cut_short"][0].as_str(), Some(second.as_str()), "too long even when faster: it ends where the next begins");
    assert!(!o["under"].as_array().unwrap().is_empty(), "the tone goes down under it: {o}");
    // where each one is: sound from its start, silence between
    let p = k.app.project();
    let m = p.media.values().find(|m| m.name.starts_with("Dub")).unwrap();
    let x = floats(&std::fs::read(&m.path).unwrap());
    let rate = 22050.0;
    let loud = |a: f64, b: f64| x[(a * rate) as usize..((b * rate) as usize).min(x.len())].iter().any(|v| v.abs() > 0.01);
    // (the timeline begins at 1 s: the first subtitle)
    assert!(loud(0.0, 0.6) && loud(2.05, 2.9) && loud(5.05, 5.9), "each one where it is shown");
    assert!(!loud(0.75, 1.95), "nothing between the first and the second");
    // nothing is said twice; the same again makes another track
    let again = k.ok("subtitle", json!({"op": "dub", "duck": 0}));
    assert!(again["under"].as_array().unwrap().is_empty() && again["track"] != o["track"]);
    assert!(k.no("subtitle", json!({"op": "dub", "fastest": 90})).contains("100 to 200"));
}
