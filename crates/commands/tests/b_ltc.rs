//! media-ltc: the time code that a channel of the sound carries becomes the start timecode of its recording, at the rate of its pictures (pairs above 30
//! frames), of sound alone at its own; what could not be read is said; a code of another rate is not taken, and says why. Undo is one step.
mod common;
use common::*;
use pn_audio::ltc::Writer;
use pn_base::FrameRate;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const SR: u32 = 48_000;

/// Sound of two channels: a tone on the first, time code from `first` on the second; `silent`: seconds without code.
fn sound(d: &Path, name: &str, rate: FrameRate, drop: bool, first: i64, secs: f64, silent: Option<(f64, f64)>) -> PathBuf {
    let n = (secs * SR as f64) as usize;
    let mut code = vec![0f32; n];
    Writer::new(rate, drop, SR, first).fill(&mut code);
    if let Some((a, b)) = silent {
        code[(a * SR as f64) as usize..(b * SR as f64) as usize].iter_mut().for_each(|v| *v = 0.0);
    }
    let mut x = Vec::with_capacity(2 * n);
    for (k, c) in code.iter().enumerate() {
        x.push(0.2 * (k as f32 * 440.0 * std::f32::consts::TAU / SR as f32).sin());
        x.push(*c);
    }
    let p = d.join(format!("{name}.wav"));
    pn_audio::offline::write_wav(&p, SR, 2, 24, &x).unwrap();
    p
}
/// The same sound beside pictures at `fps`.
fn movie(d: &Path, name: &str, fps: &str, wav: &Path, secs: f64) -> Option<PathBuf> {
    let p = d.join(format!("{name}.mov"));
    let ok = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("testsrc2=size=160x90:rate={fps}"), "-i"])
        .arg(wav)
        .args(["-t", &format!("{secs}"), "-c:v", "prores_ks", "-profile:v", "0", "-c:a", "pcm_s24le", "-threads", "4"])
        .arg(&p)
        .status()
        .is_ok_and(|s| s.success());
    if !ok {
        pn_base::skips::missing("ffmpeg");
    }
    ok.then_some(p)
}
fn import(k: &Kit, f: &Path) -> String {
    k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string()
}
fn start(k: &Kit, m: &str) -> Value {
    k.ok("media_get", json!({"ids": [m], "fields": ["meta"]}))["items"][0]["start_timecode"].clone()
}

#[test]
fn the_code_of_the_sound_is_the_start_of_the_pictures() {
    let k = empty("b-ltc-pictures");
    // 23.976 with code of 23.976, from 01:00:00:00 on, on the second channel
    let r = FrameRate::new(24000, 1001);
    let first = r.parse_timecode("01:00:00:00").unwrap().0;
    let w = sound(&k.dir, "a", r, false, first, 4.0, Some((1.5, 2.0)));
    let Some(f) = movie(&k.dir, "a", "24000/1001", &w, 4.0) else { return };
    let m = import(&k, &f);
    let before = start(&k, &m);
    let o = k.ok("media_analyze", json!({"op": "ltc", "ids": [m]}));
    let x = &o["results"][0];
    assert_eq!(
        (x["channel"].as_u64(), x["rate"].as_str(), x["rate_from"].as_str(), x["start_timecode"].as_str()),
        (Some(2), Some("23.976"), Some("the picture"), Some("01:00:00:00")),
        "{o}"
    );
    // half a second without code: 12 words
    let d = &x["dropouts"][0];
    assert!(
        x["dropouts"].as_array().unwrap().len() == 1
            && d["from"].as_f64().unwrap() <= 1.5
            && d["to"].as_f64().unwrap() >= 2.0
            && (11..=13).contains(&d["words"].as_i64().unwrap()),
        "{o}"
    );
    // read, not kept
    assert_eq!(start(&k, &m), before);
    let o = k.ok("media_analyze", json!({"op": "ltc", "ids": [m], "channel": 2, "write": true}));
    assert_eq!(o["results"][0]["applied"], true, "{o}");
    assert_eq!(start(&k, &m), "01:00:00:00");
    // one step back
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(start(&k, &m), before);
    k.ok("history", json!({"op": "redo"}));
    assert_eq!(start(&k, &m), "01:00:00:00");
    // the first channel has a tone and no code
    let e = k.no("media_analyze", json!({"op": "ltc", "ids": [m], "channel": 1}));
    assert!(e.contains("no time code was found on channel 1"), "{e}");
    let e = k.no("media_analyze", json!({"op": "ltc", "ids": [m], "channel": 3}));
    assert!(e.contains("channels 1 to 2"), "{e}");
}

#[test]
fn a_word_is_a_pair_of_frames_above_thirty() {
    let k = empty("b-ltc-pairs");
    // 59.94 with code of 29.97 drop frame: a word is two frames
    let r = FrameRate::new(30000, 1001);
    let first = r.parse_timecode("10:00:59;20").unwrap().0;
    let w = sound(&k.dir, "p", r, true, first, 2.0, None);
    let Some(f) = movie(&k.dir, "p", "60000/1001", &w, 2.0) else { return };
    let m = import(&k, &f);
    let o = k.ok("media_analyze", json!({"op": "ltc", "ids": [m], "write": true}));
    let x = &o["results"][0];
    assert_eq!((x["rate"].as_str(), x["drop_frame"].as_bool(), x["pairs"].as_bool()), (Some("29.97"), Some(true), Some(true)), "{o}");
    assert_eq!(start(&k, &m), "10:00:59;40");
    // 25 frames with code of 30: not the timecode of these pictures, and said so
    let w = sound(&k.dir, "q", FrameRate::new(30, 1), false, 1000, 2.0, None);
    let Some(f) = movie(&k.dir, "q", "25", &w, 2.0) else { return };
    let q = import(&k, &f);
    let before = start(&k, &q);
    let o = k.ok("media_analyze", json!({"op": "ltc", "ids": [q]}));
    assert!(o["results"][0]["not_applied"].as_str().unwrap().contains("the code counts 30 frames a second"), "{o}");
    let e = k.no("media_analyze", json!({"op": "ltc", "ids": [q], "write": true}));
    assert!(e.contains("nothing to keep"), "{e}");
    assert_eq!(start(&k, &q), before);
}

#[test]
fn sound_alone_counts_as_its_code() {
    let k = empty("b-ltc-sound");
    let r = FrameRate::new(25, 1);
    let w = sound(&k.dir, "s", r, false, r.parse_timecode("13:14:15:16").unwrap().0, 3.0, None);
    let m = import(&k, &w);
    let o = k.ok("media_analyze", json!({"op": "ltc", "ids": [m], "write": true}));
    assert_eq!(o["results"][0]["rate_from"], "counted", "{o}");
    assert_eq!(start(&k, &m), "13:14:15:16");
    // read from the file again (relinked, changed): the rate stays with the start
    let id: u64 = m.trim_start_matches("media:").parse().unwrap();
    let item = k.app.project().media.get(&id).unwrap().clone();
    let again = pn_engine::import::facts(&item, &w).unwrap();
    assert_eq!((again.start_tc, again.tc_rate), (item.info.start_tc, Some(r)));
    // what the file says, again
    k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"start_timecode": ""}}));
    assert_ne!(start(&k, &m), "13:14:15:16");
}

/// A recording begins where it begins: in the second frame of a pair, in the middle of a second, in noise. Its first picture has the frame that the code had then.
#[test]
fn the_first_picture_has_its_frame_at_every_rate() {
    let k = empty("b-ltc-first");
    let mut r = 99u64;
    let mut noise = || {
        r = r.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((r >> 40) as f32 / (1u64 << 23) as f32 - 1.0) * 0.08
    };
    let mut wrong = vec![];
    for (fps, num, den, drop, at) in [
        ("24000/1001", 24000, 1001, false, "01:02:03:11"),
        ("24", 24, 1, false, "01:02:03:23"),
        ("25", 25, 1, false, "23:59:59:07"),
        ("30000/1001", 30000, 1001, true, "01:00:59;29"),
        ("30", 30, 1, false, "05:00:00:01"),
        ("48", 48, 1, false, "01:02:03:13"),
        ("50", 50, 1, false, "01:02:03:49"),
        ("60000/1001", 60000, 1001, true, "01:01:00;05"),
        ("60", 60, 1, false, "01:02:03:31"),
    ] {
        let rate = FrameRate::new(num, den);
        let words = if rate.nominal() > 30 { FrameRate::new(num / 2, den) } else { rate };
        let first = rate.parse_timecode(at).unwrap().0;
        let (word, rest) = if rate.nominal() > 30 { (first / 2, first % 2) } else { (first, 0) };
        let mut code = vec![0f32; 2 * SR as usize];
        let mut w = Writer::new(words, drop, SR, word);
        w.seek(word, (rest as f64 * SR as f64 / rate.fps()).round() as i64);
        w.fill(&mut code);
        let x: Vec<f32> = code.iter().flat_map(|c| [noise(), *c * 0.6 + noise()]).collect();
        let p = k.dir.join(format!("w{num}{den}.wav"));
        pn_audio::offline::write_wav(&p, SR, 2, 24, &x).unwrap();
        let Some(f) = movie(&k.dir, &format!("m{num}{den}"), fps, &p, 2.0) else { return };
        let m = import(&k, &f);
        let o = k.app.call(&pn_commands::Ctx::none(), "media_analyze", json!({"op": "ltc", "ids": [m], "write": true})).map(|o| o.json).map_err(|e| format!("{e:#}"));
        let got = start(&k, &m);
        if got != *at {
            wrong.push(format!("{fps}: {got} and not {at}: {}", format!("{o:?}").chars().take(500).collect::<String>()))
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
