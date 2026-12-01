//! Beats, bars and sections of the kit's music against what its generator wrote down (media/kit/manifest.json).
use pn_story::music;
use serde_json::Value;
use std::path::PathBuf;

fn kit() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../media/kit")
}
/// One channel of a PCM file.
fn wav(path: &std::path::Path) -> Option<(Vec<f32>, u32)> {
    let b = std::fs::read(path).ok()?;
    let u32_at = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let u16_at = |i: usize| u16::from_le_bytes(b[i..i + 2].try_into().unwrap());
    let (mut i, mut ch, mut rate, mut bits) = (12, 2, 48000, 16);
    while i + 8 <= b.len() {
        let n = u32_at(i + 4) as usize;
        if &b[i..i + 4] == b"fmt " {
            (ch, rate, bits) = (u16_at(i + 10) as usize, u32_at(i + 12), u16_at(i + 22) as usize);
        }
        if &b[i..i + 4] == b"data" {
            let w = bits / 8;
            let d = &b[i + 8..(i + 8 + n).min(b.len())];
            let one = |s: &[u8]| match w {
                2 => i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0,
                3 => i32::from_le_bytes([0, s[0], s[1], s[2]]) as f32 / 2147483648.0,
                _ => f32::from_le_bytes([s[0], s[1], s[2], s[3]]),
            };
            return Some((d.chunks_exact(w * ch).map(|f| f.chunks_exact(w).map(one).sum::<f32>() / ch as f32).collect(), rate));
        }
        i += 8 + n + n % 2;
    }
    None
}
#[test]
fn the_kits_music_is_heard_as_it_was_written() {
    let Ok(text) = std::fs::read_to_string(kit().join("manifest.json")) else {
        pn_base::skips::missing("media/kit");
        return;
    };
    let m: Value = serde_json::from_str(&text).unwrap();
    let (mut within, mut all, mut hit, mut want) = (0usize, 0usize, 0usize, 0usize);
    for a in m["audio"].as_array().unwrap().iter().filter(|a| a["kind"] == "music") {
        let (x, rate) = wav(&kit().join(a["file"].as_str().unwrap())).unwrap();
        let i = &a["info"];
        let (bpm, beat) = (i["bpm"].as_f64().unwrap(), i["beat_seconds"].as_f64().unwrap());
        let r = music::analyze(&x, rate).expect("a pulse");
        assert_eq!(r.bar(), 4, "{}", a["id"]);
        // every beat that was found lies on one that was written, within a frame of 30
        let end = i["beats"].as_f64().unwrap() * beat - 0.2;
        let off = |t: f64, p: f64| (t / p - (t / p).round()).abs() * p;
        let mine: Vec<f64> = r.beats.iter().copied().filter(|t| *t < end).collect();
        let good = mine.iter().filter(|t| off(**t, beat) < 1.0 / 30.0).count();
        let bars = mine.iter().enumerate().filter(|(k, _)| r.is_bar(*k)).filter(|(_, t)| off(**t, 4.0 * beat) < 0.06).count();
        let nbars = mine.iter().enumerate().filter(|(k, _)| r.is_bar(*k)).count();
        let written: Vec<f64> = i["sections"].as_array().unwrap().iter().map(|s| s[1].as_f64().unwrap()).filter(|t| *t > 0.0).collect();
        let found: Vec<f64> = r.sections.iter().map(|s| s.start).collect();
        let near = written.iter().filter(|w| found.iter().any(|f| (f - **w).abs() <= 4.0 * beat + 0.1)).count();
        println!("{}: {:.1} bpm (written {bpm}), beats {good}/{}, bars {bars}/{nbars}, sections found {:?} written {:?}", a["id"], r.bpm, mine.len(), r.sections.iter().map(|s| format!("{:.1} {} {:.2}", s.start, s.kind, s.energy)).collect::<Vec<_>>(), written.iter().map(|t| (t * 10.0).round() / 10.0).collect::<Vec<_>>());
        within += good;
        all += mine.len();
        hit += near;
        want += written.len();
    }
    assert!(within as f64 >= 0.98 * all as f64, "{within} of {all} beats");
    assert!(hit * 10 >= want * 6, "{hit} of {want} section starts within a bar");
}
#[test]
#[ignore]
fn evidence() {
    use pn_audio::analysis::rhythm;
    let m: Value = serde_json::from_str(&std::fs::read_to_string(kit().join("manifest.json")).unwrap()).unwrap();
    for a in m["audio"].as_array().unwrap().iter().filter(|a| a["kind"] == "music") {
        let (x, rate) = wav(&kit().join(a["file"].as_str().unwrap())).unwrap();
        let nv = rhythm::novelty(&x, rate);
        let beat = a["info"]["beat_seconds"].as_f64().unwrap();
        let at = |t: f64| (t * rate as f64 / nv.hop as f64).round() as usize;
        let rise = |t: f64| { let i = at(t); let n = nv.bass.len(); if i + 12 >= n { return 0.0 } let after = nv.bass[i..(i + 12).min(n)].iter().fold(0.0f32, |m, v| m.max(*v)); let before = nv.bass[i.saturating_sub(6)..i.saturating_sub(1).max(1)].iter().fold(f32::MAX, |m, v| m.min(*v)); (after - before).max(0.0) };
        let nov = |t: f64| { let i = at(t); let n = nv.value.len(); nv.value[i.saturating_sub(3).min(n)..(i + 4).min(n)].iter().fold(0.0f32, |m, v| m.max(*v)) };
        let mean = |f: &dyn Fn(f64) -> f32, off: f64, step: f64| { let v: Vec<f32> = (0..).map(|k| off + k as f64 * step).take_while(|t| *t < a["info"]["seconds"].as_f64().unwrap() - 2.0).map(f).collect(); v.iter().sum::<f32>() / v.len() as f32 };
        println!("{} bass on beat {:.4} half {:.4} | quarter {:.4} | novelty on {:.3} half {:.3} | by beat of bar bass {:?} nov {:?}", a["id"], mean(&rise, 0.0, beat), mean(&rise, beat / 2.0, beat), mean(&rise, beat / 4.0, beat), mean(&nov, 0.0, beat), mean(&nov, beat / 2.0, beat), (0..4).map(|k| (mean(&rise, k as f64 * beat, 4.0 * beat) * 1000.0) as i32).collect::<Vec<_>>(), (0..4).map(|k| (mean(&nov, k as f64 * beat, 4.0 * beat) * 1000.0) as i32).collect::<Vec<_>>());
    }
}
