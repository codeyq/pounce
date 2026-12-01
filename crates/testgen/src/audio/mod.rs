//! Original sound: ambiences, effects, narration and music.
pub mod ambience;
pub mod dsp;
pub mod music;
pub mod sfx;
pub mod voice;
use pn_base::*;
use serde_json::{Value, json};
use std::path::Path;
pub fn write_ambience(path: &Path, kind: &str, secs: f64, seed: u32) -> Result<()> { write_wav(path, 48000, 2, &ambience::ambience(kind, secs, seed).interleaved()) }
/// Music, narration and effects of the demo kit under `dir`; returns manifest entries.
pub fn write_kit(dir: &Path) -> Result<Value> {
    use rayon::prelude::*;
    std::fs::create_dir_all(dir)?;
    type Task<'a> = Box<dyn Fn() -> Result<Value> + Send + Sync + 'a>;
    let mut tasks: Vec<Task> = vec![];
    for (mood, bpm, secs, seed) in [("cinematic", 84.0f32, 92.0f32, 11u64), ("travel", 104.0, 74.0, 23), ("electronic", 120.0, 64.0, 5), ("calm", 72.0, 60.0, 8)] {
        tasks.push(Box::new(move || {
            let (b, i) = music::render(&music::Spec { mood: mood.into(), bpm, secs, seed });
            let f = format!("music-{mood}-{bpm:.0}bpm.wav");
            write_wav(&dir.join(&f), 48000, 2, &b.interleaved())?;
            Ok(json!({ "id": format!("music-{mood}"), "kind": "music", "file": format!("Audio/{f}"), "info": i }))
        }));
    }
    for (lang, lines) in [("en", &voice::EN), ("zh", &voice::ZH)] {
        tasks.push(Box::new(move || {
            let (b, i) = voice::narration(lang, lines, 1.4);
            let f = format!("narration-{lang}.wav");
            write_wav(&dir.join(&f), 48000, 2, &b.interleaved())?;
            Ok(json!({ "id": format!("narration-{lang}"), "kind": "narration", "language": lang, "file": format!("Audio/{f}"), "lines": i, "lufs": dsp::lufs(&b), "true_peak_db": dsp::true_peak_db(&b) }))
        }));
    }
    for n in sfx::NAMES {
        tasks.push(Box::new(move || {
            let b = sfx::make(n, 1);
            let f = format!("sfx-{n}.wav");
            write_wav(&dir.join(&f), 48000, 2, &b.interleaved())?;
            Ok(json!({ "id": format!("sfx-{n}"), "kind": "sfx", "file": format!("Audio/{f}"), "seconds": b.len() as f64 / 48000.0, "true_peak_db": dsp::true_peak_db(&b) }))
        }));
    }
    for k in ["wind", "ocean", "birds", "forest", "city", "car", "night", "water", "village", "room"] {
        tasks.push(Box::new(move || {
            let b = ambience::ambience(k, 20.0, 3);
            let f = format!("ambience-{k}.wav");
            write_wav(&dir.join(&f), 48000, 2, &b.interleaved())?;
            Ok(json!({ "id": format!("ambience-{k}"), "kind": "ambience", "file": format!("Audio/{f}"), "seconds": 20.0, "lufs": dsp::lufs(&b), "true_peak_db": dsp::true_peak_db(&b) }))
        }));
    }
    Ok(Value::Array(tasks.par_iter().map(|t| t()).collect::<Result<Vec<_>>>()?))
}
/// 24-bit PCM WAV, interleaved.
pub fn write_wav(path: &Path, rate: u32, ch: u32, s: &[f32]) -> Result<()> {
    let data = s.len() as u32 * 3;
    let mut o = Vec::with_capacity(data as usize + 44);
    o.extend(b"RIFF");
    o.extend((36 + data).to_le_bytes());
    o.extend(b"WAVEfmt ");
    o.extend(16u32.to_le_bytes());
    o.extend(1u16.to_le_bytes());
    o.extend((ch as u16).to_le_bytes());
    o.extend(rate.to_le_bytes());
    o.extend((rate * ch * 3).to_le_bytes());
    o.extend((ch as u16 * 3).to_le_bytes());
    o.extend(24u16.to_le_bytes());
    o.extend(b"data");
    o.extend(data.to_le_bytes());
    for v in s { let i = (v.clamp(-1.0, 0.999_999_9) * 8_388_608.0).round() as i32; o.extend(&i.to_le_bytes()[..3]) }
    if let Some(d) = path.parent() { std::fs::create_dir_all(d)? }
    std::fs::write(path, o).with_context(|| format!("cannot write {}", path.display()))
}
