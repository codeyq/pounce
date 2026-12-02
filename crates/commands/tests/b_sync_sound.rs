//! Recordings of one event are brought together by what they heard (media-sync-waveform): offsets up to ten minutes either way within a millisecond, the
//! drift of their clocks, how sure it is, and what does not belong to it.
mod common;
use common::*;
use serde_json::json;
use std::path::PathBuf;

const RATE: usize = 16_000;
struct Noise(u64);
impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 23) as f32 - 1.0
    }
}
/// What happens in a room: words of noise with pauses, no two alike.
fn event(seconds: usize, seed: u64) -> Vec<f32> {
    let mut n = Noise(seed);
    let mut out = vec![0f32; seconds * RATE];
    let mut at = 0;
    let mut low = 0f32;
    while at < out.len() {
        let len = ((0.06 + 0.3 * (n.next() + 1.0)) * RATE as f32) as usize;
        let (loud, dark) = (0.05 + 0.2 * (n.next() + 1.0), 0.15 + 0.35 * (n.next() + 1.0));
        for k in 0..len.min(out.len() - at) {
            let e = (k as f32 / len as f32 * std::f32::consts::PI).sin();
            low += dark * (n.next() - low);
            out[at + k] = low * e * loud
        }
        at += len + ((0.02 + 0.25 * (n.next() + 1.0)) * RATE as f32) as usize
    }
    out
}
fn put(k: &Kit, name: &str, s: &[f32]) -> String {
    let f: PathBuf = k.dir.join(format!("{name}.wav"));
    pn_audio::offline::write_wav(&f, RATE as u32, 1, 16, s).unwrap();
    let r = k.ok("media_import", json!({"paths": [f]}));
    r["imported"][0]["id"].as_str().unwrap().to_string()
}
/// With noise of another microphone, half as loud as what it hears.
fn heard(x: &[f32], seed: u64, gain: f32) -> Vec<f32> {
    let power = (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
    let mut n = Noise(seed);
    x.iter().map(|v| v * gain + n.next() * power * 0.5 * 1.73 * gain).collect()
}
/// Noisy copies ten minutes before and behind the reference, a tenth of them in common, lie where they were cut, within a millisecond, and are sure. What was
/// recorded elsewhere is not matched, and is not sure. One whose clock runs 80 millionths faster says so.
#[test]
fn ten_minutes_apart_within_a_millisecond() {
    let k = empty("b-sync-sound");
    let all = event(1_320, 11);
    let cut = |from: f64, secs: usize| { let a = (from * RATE as f64) as usize; &all[a..a + secs * RATE] };
    // the reference begins at 600 s of the event
    let reference = put(&k, "reference", &heard(cut(600.0, 700), 1, 1.0));
    let late = put(&k, "late", &heard(cut(1_200.0, 100), 2, 0.3));
    let early = put(&k, "early", &heard(cut(0.0, 670), 3, 2.0));
    let near = put(&k, "near", &heard(cut(612.125, 60), 4, 0.8));
    let alien = put(&k, "alien", &heard(&event(300, 99), 5, 1.0));
    // a clock that is 80 ppm fast: what it wrote in a second is a second and 80 millionths of the event
    let drifting: Vec<f32> = (0..400 * RATE).map(|i| {
        let x = 620.0 * RATE as f64 + i as f64 * (1.0 + 80e-6);
        let (a, f) = (x as usize, (x.fract()) as f32);
        all[a] * (1.0 - f) + all[a + 1] * f
    }).collect();
    let drifting = put(&k, "drifting", &heard(&drifting, 6, 1.0));
    let ids = [&reference, &late, &early, &near, &alien, &drifting];
    let r = k.ok("media_sync", json!({"op": "find", "ids": ids, "method": "waveform", "reference": reference}));
    let of = |m: &String| r["items"].as_array().unwrap().iter().find(|x| x["media"] == **m).cloned();
    let zero = of(&reference).unwrap_or_else(|| panic!("{r}"))["at_s"].as_f64().unwrap();
    // in the middle of what it recorded, where picture and sound meet (a clock that drifts has another offset at its ends)
    for (m, want, secs, true_ppm) in [(&late, 600.0, 100.0, 0.0), (&early, -600.0, 670.0, 0.0), (&near, 12.125, 60.0, 0.0), (&drifting, 20.0, 400.0, 80.0)] {
        let x = of(m).unwrap_or_else(|| panic!("{m}: {r}"));
        let ppm = x["drift_ppm"].as_f64().unwrap_or(0.0);
        let mid = secs * 0.5;
        let e = (x["at_s"].as_f64().unwrap() - zero + mid * (1.0 + ppm * 1e-6)) - (want + mid * (1.0 + true_ppm * 1e-6));
        println!("{m}: {:+.3} ms, {ppm:.1} ppm", e * 1e3);
        assert!(e.abs() < 1e-3, "{m}: {e}: {x}");
        assert!(x["confidence"].as_f64().unwrap() > 0.5, "{x}");
    }
    let ppm = of(&drifting).unwrap()["drift_ppm"].as_f64().unwrap();
    assert!((ppm.abs() - 80.0).abs() < 5.0, "{ppm}: {:?}", of(&drifting));
    assert!(of(&near).unwrap()["drift_ppm"].as_f64().unwrap_or(0.0).abs() < 20.0);
    let x = of(&alien);
    let sure = x.as_ref().and_then(|x| x["confidence"].as_f64()).unwrap_or(0.0);
    assert!(sure < 0.5, "{x:?}");
    assert_eq!((r["unmatched"].as_array().map(Vec::len), r["unmatched"][0]["media"].as_str()), (Some(1), Some(&*alien)), "{r}");
    // no further than it is to look: what lies ten minutes away is not matched by anything nearer
    let r = k.ok("media_sync", json!({"op": "find", "ids": [&reference, &late, &near], "method": "waveform", "reference": reference, "max_offset": 60}));
    let of = |m: &String| r["items"].as_array().unwrap().iter().find(|x| x["media"] == **m).cloned();
    assert!(of(&near).is_some() && of(&late).is_none_or(|x| x["confidence"].as_f64().unwrap_or(0.0) < 0.5) && r["unmatched"].to_string().contains(&*late), "{r}");
}
