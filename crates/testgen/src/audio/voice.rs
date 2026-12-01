//! Narration: macOS speech synthesis when available, a small formant synthesiser otherwise. Utterances are separated by measured silences.
use super::dsp::*;
use crate::math::*;
use pn_base::*;
use serde::Serialize;
use std::path::Path;
use std::process::Command;

#[derive(Clone, Debug, Serialize)]
pub struct Line { pub start: f64, pub end: f64, pub text: String }
pub const EN: [&str; 5] = [
    "Before sunrise, the valley is completely silent.",
    "The first light touches the summit, and for a few minutes everything turns to gold.",
    "We had driven all night to see this.",
    "Out on the open sea, the wind never really stops.",
    "And somewhere between the desert and the city, we forgot what day it was.",
];
pub const ZH: [&str; 5] = [
    "日出之前，山谷里一片寂静。",
    "第一缕光落在山顶，短短几分钟，一切都变成了金色。",
    "为了这一刻，我们开了一整夜的车。",
    "在开阔的海面上，风从来不会真正停下来。",
    "在沙漠与城市之间，我们渐渐忘记了日期。",
];
fn read_wav(p: &Path) -> Result<(u32, u32, Vec<f32>)> {
    let d = std::fs::read(p)?;
    ensure!(d.len() > 44 && &d[..4] == b"RIFF", "not a WAV file");
    let (mut i, mut fmt, mut data) = (12usize, None, None);
    while i + 8 <= d.len() {
        let n = u32::from_le_bytes(d[i + 4..i + 8].try_into().unwrap()) as usize;
        let body = &d[i + 8..(i + 8 + n).min(d.len())];
        match &d[i..i + 4] { b"fmt " => fmt = Some((u16::from_le_bytes([body[2], body[3]]) as u32, u32::from_le_bytes(body[4..8].try_into().unwrap()), u16::from_le_bytes([body[14], body[15]]))), b"data" => data = Some(body.to_vec()), _ => {} }
        i += 8 + n + (n & 1);
    }
    let (ch, rate, bits) = fmt.context("no fmt chunk")?;
    let data = data.context("no data chunk")?;
    let v = match bits { 16 => data.as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c) as f32 / 32768.0).collect(), 32 => data.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect(), b => bail!("{b}-bit WAV") };
    Ok((rate, ch, v))
}
fn say(voice: &str, text: &str) -> Result<Vec<f32>> {
    let p = std::env::temp_dir().join(format!("pn-testgen-say-{}-{:x}.wav", std::process::id(), hash64(text.as_bytes(), 1)));
    let st = Command::new("say").args(["-v", voice, "--file-format=WAVE", "--data-format=LEI16@48000", "-o"]).arg(&p).arg(text).status().context("say")?;
    ensure!(st.success(), "say failed");
    let r = read_wav(&p);
    let _ = std::fs::remove_file(&p);
    let (rate, ch, v) = r?;
    ensure!(rate == 48000 && v.len() > 4800, "unexpected speech format");
    Ok(v.chunks_exact(ch as usize).map(|c| c.iter().sum::<f32>() / ch as f32).collect())
}
/// Vowel/consonant babble with natural-ish prosody (no words).
fn babble(secs: f32, seed: u64) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let n = (secs * SR) as usize;
    let mut o = vec![0f32; n];
    const V: [[f32; 3]; 6] = [[730.0, 1090.0, 2440.0], [270.0, 2290.0, 3010.0], [300.0, 870.0, 2240.0], [530.0, 1840.0, 2480.0], [570.0, 840.0, 2410.0], [660.0, 1720.0, 2410.0]];
    let mut f = [Svf::default(); 4];
    let (mut ph, mut i) = (0f32, 0usize);
    let (mut cur, mut nz) = (V[0], Svf::default());
    while i < n {
        let d = (rng.range(0.11, 0.24) * SR) as usize;
        let tgt = V[rng.below(6) as usize];
        let cons = rng.f() < 0.7;
        let st = rng.range(0.9, 1.25);
        for k in 0..d {
            if i >= n { break }
            let u = k as f32 / d as f32;
            for q in 0..3 { cur[q] += (tgt[q] - cur[q]) * 0.0012 }
            let f0 = 118.0 * st * (1.06 - 0.14 * i as f32 / n as f32) * (1.0 + 0.015 * (TAU * 5.0 * i as f32 / SR).sin());
            ph = (ph + f0 / SR).fract();
            let g = saw(ph, f0 / SR);
            let v = f[0].bp(g, cur[0], 9.0) * 3.0 + f[1].bp(g, cur[1], 11.0) * 1.6 + f[2].bp(g, cur[2], 13.0) * 0.8;
            let env = (u * 7.0).min(1.0) * ((1.0 - u) * 6.0).min(1.0);
            let c = if cons && u < 0.22 { nz.bp(rng.f() * 2.0 - 1.0, 4200.0, 1.2) * (1.0 - u / 0.22) * 0.35 } else { 0.0 };
            o[i] = f[3].lp(v * env * if cons && u < 0.2 { 0.2 } else { 1.0 } + c, 6500.0, 0.7) * 0.5;
            i += 1;
        }
    }
    o
}
fn voices(lang: &str) -> &'static [&'static str] { if lang == "zh" { &["Tingting", "Meijia", "Lilian"] } else { &["Samantha", "Daniel", "Karen"] } }
/// Speech for the given lines; returns the buffer and exact line timings. `lang`: "en", "zh" or "babble".
pub fn narration(lang: &str, lines: &[&str], gap: f32) -> (Buf, Vec<Line>) {
    let mut out: Vec<f32> = vec![0.0; (0.5 * SR) as usize];
    let mut info = vec![];
    for (k, t) in lines.iter().enumerate() {
        let sp = if lang == "babble" { None } else { voices(lang).iter().find_map(|v| say(v, t).ok()) }.unwrap_or_else(|| babble(t.chars().count() as f32 * if lang == "zh" { 0.22 } else { 0.062 }, k as u64 + 3));
        // trim leading/trailing silence so that the timings are the audible ones
        let th = sp.iter().fold(0f32, |m, v| m.max(v.abs())) * 0.012;
        let a = sp.iter().position(|v| v.abs() > th).unwrap_or(0).saturating_sub(240);
        let b = sp.iter().rposition(|v| v.abs() > th).unwrap_or(sp.len() - 1).min(sp.len() - 1);
        let start = out.len() as f64 / SR as f64;
        out.extend_from_slice(&sp[a..=b]);
        info.push(Line { start, end: out.len() as f64 / SR as f64, text: t.to_string() });
        out.extend(std::iter::repeat_n(0.0, (gap * SR) as usize));
    }
    // voice chain: low cut, presence, compression; mono
    let mut b = Buf { l: out.clone(), r: out };
    let (mut hp, mut pr, mut env) = (Svf::default(), Svf::default(), 0f32);
    b.map(|_, l, _| { let x = hp.hp(l, 85.0, 0.7); let x = x + 0.25 * pr.bp(x, 3600.0, 0.8); let a = x.abs(); env += (a - env) * if a > env { 0.004 } else { 0.0002 }; let g = if env > 0.06 { (0.06 / env).powf(0.45) } else { 1.0 }; let y = x * g; (y, y) });
    master(&mut b, -18.0, -2.0);
    (b, info)
}
