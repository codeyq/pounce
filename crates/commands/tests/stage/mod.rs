//! A conversation of two people recorded by three cameras and a recorder: what each heard and when it began is known to the sample, so are the
//! clocks. Sound is made here; the films are encoded by ffmpeg in software (none: tests that need pictures are skipped).
#![allow(dead_code)]
use parking_lot::Mutex;
use pn_audio::dsp::biquad::{Biquad, rbj};
use pn_audio::dsp::math::Rng;
use std::path::{Path, PathBuf};

pub const RATE: usize = 48000;
pub const SECS: usize = 64;

pub fn dir() -> PathBuf {
    let d = std::env::var_os("PN_MEDIA_FIXTURES")
        .map_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/media/fixtures"), Into::into)
        .join("multicam-1");
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
/// Who speaks from which second to which.
pub struct Stage {
    pub voices: [Vec<f32>; 2],
    pub turns: Vec<(f64, f64, usize)>,
}
pub fn stage(seed: u64, secs: usize) -> Stage {
    let mut r = Rng(seed);
    let n = secs * RATE;
    let mut voices = [vec![0.0f32; n], vec![0.0f32; n]];
    let (mut at, mut who, mut turns) = (RATE / 2, 0usize, vec![]);
    while at < n {
        let len = (RATE as f64 * (2.5 + 4.0 * r.unit())) as usize;
        let end = (at + len).min(n);
        turns.push((at as f64 / RATE as f64, end as f64 / RATE as f64, who));
        let mut k = at;
        while k < end {
            let syl = (RATE as f64 * (0.10 + 0.16 * r.unit())) as usize;
            let f = 110.0 + 70.0 * who as f64 + 50.0 * r.unit();
            let mut b = [Biquad::new(rbj::bandpass(RATE as f64, 400.0 + 900.0 * r.unit(), 1.5)), Biquad::new(rbj::bandpass(RATE as f64, 1800.0 + 1800.0 * r.unit(), 2.0))];
            let g = 0.3 + 0.7 * r.unit();
            for i in 0..syl.min(end - k) {
                let w = (std::f64::consts::PI * i as f64 / syl as f64).sin();
                let x = (1..14).map(|h| (std::f64::consts::TAU * f * h as f64 * i as f64 / RATE as f64).sin()).sum::<f64>() * 0.1 + r.gauss() as f64 * 0.12;
                voices[who][k + i] = ((b[0].tick1(x) + b[1].tick1(x)) * w * g * 0.8) as f32;
            }
            k += syl + (RATE as f64 * (0.02 + 0.08 * r.unit())) as usize;
        }
        at = end + (RATE as f64 * (0.15 + 0.5 * r.unit())) as usize;
        who = 1 - who;
    }
    Stage { voices, turns }
}
pub struct Mic {
    /// Gains of the two voices.
    pub gain: [f32; 2],
    /// Second of the scene at which the recording begins; negative: before it.
    pub start: f64,
    pub secs: f64,
    /// Its clock runs fast by this.
    pub ppm: f64,
    pub noise: f32,
    /// Low frequency gusts over the voice, as strong as this.
    pub wind: f32,
    /// Reflections of a room.
    pub room: f32,
    /// High and low end of the microphone.
    pub band: (f64, f64),
    pub seed: u64,
}
impl Default for Mic {
    fn default() -> Mic {
        Mic { gain: [1.0, 1.0], start: 0.0, secs: 50.0, ppm: 0.0, noise: 0.001, wind: 0.0, room: 0.0, band: (80.0, 15000.0), seed: 1 }
    }
}
/// Windowed sinc between the samples.
pub fn between(x: &[f32], p: f64) -> f32 {
    let c = p.floor() as i64;
    if c < -32 || c > x.len() as i64 + 32 {
        return 0.0;
    }
    let mut s = 0.0f64;
    for k in c - 23..=c + 24 {
        let Some(v) = usize::try_from(k).ok().and_then(|k| x.get(k)) else { continue };
        let d = p - k as f64;
        let sinc = if d.abs() < 1e-12 { 1.0 } else { (std::f64::consts::PI * d).sin() / (std::f64::consts::PI * d) };
        s += *v as f64 * sinc * (0.5 + 0.5 * (std::f64::consts::PI * d / 25.0).cos());
    }
    s as f32
}
pub fn record(s: &Stage, m: &Mic) -> Vec<f32> {
    let mut r = Rng(m.seed * 7919 + 13);
    let mix: Vec<f32> = s.voices[0].iter().zip(&s.voices[1]).map(|(a, b)| a * m.gain[0] + b * m.gain[1]).collect();
    let mut eq = [Biquad::new(rbj::highpass(RATE as f64, m.band.0, 0.7)), Biquad::new(rbj::lowpass(RATE as f64, m.band.1, 0.7))];
    let (mut gust, mut low) = (0.0f64, [0.0f64; 2]);
    let n = (m.secs * RATE as f64) as usize;
    let mut out: Vec<f32> = Vec::with_capacity(n);
    for i in 0..n {
        let p = (m.start + i as f64 / RATE as f64 * (1.0 + m.ppm * 1e-6)) * RATE as f64;
        let mut y = between(&mix, p) as f64;
        for e in &mut eq {
            y = e.tick1(y);
        }
        if m.room > 0.0 {
            for (d, g) in [(1337, 0.5), (2711, 0.35), (4409, 0.3), (7019, 0.2)] {
                if i > d {
                    y += out[i - d] as f64 * g * m.room as f64 * 0.6;
                }
            }
        }
        if i % 9600 == 0 {
            gust = r.unit().powi(2);
        }
        low[0] += 0.02 * (r.gauss() as f64 - low[0]);
        low[1] += 0.02 * (low[0] - low[1]);
        y += low[1] * gust * 12.0 * m.wind as f64 + r.gauss() as f64 * m.noise as f64;
        // the recorder clips
        out.push((y.clamp(-1.0, 1.0)) as f32);
    }
    out
}
pub fn wav(p: &Path, x: &[f32]) {
    let mut b = vec![];
    let bytes = (x.len() * 2) as u32;
    b.extend(b"RIFF");
    b.extend((36 + bytes).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend((RATE as u32).to_le_bytes());
    b.extend((RATE as u32 * 2).to_le_bytes());
    b.extend(2u16.to_le_bytes());
    b.extend(16u16.to_le_bytes());
    b.extend(b"data");
    b.extend(bytes.to_le_bytes());
    x.iter().for_each(|v| b.extend(((v * 32767.0).round() as i16).to_le_bytes()));
    let tmp = p.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, b).unwrap();
    std::fs::rename(tmp, p).unwrap();
}
/// The four recorders of the scene: left, right, wide (a room, wind), and a recorder whose clock runs 43 ppm fast.
pub fn mics() -> [(&'static str, Mic); 4] {
    [
        ("left", Mic { gain: [0.9, 0.22], start: 0.0, secs: 60.0, seed: 1, ..Default::default() }),
        ("right", Mic { gain: [0.12, 0.5], start: 3.217_312_5, secs: 55.0, seed: 2, band: (150.0, 9000.0), noise: 0.002, ..Default::default() }),
        ("wide", Mic { gain: [0.2, 0.2], start: -1.503_4, secs: 60.0, seed: 3, room: 0.5, wind: 0.5, noise: 0.003, band: (100.0, 7000.0), ..Default::default() }),
        ("recorder", Mic { gain: [0.6, 0.6], start: -5.000_1, secs: 66.0, seed: 4, ppm: 43.0, noise: 0.0005, ..Default::default() }),
    ]
}
/// The sound files; made once.
pub fn sounds() -> Vec<PathBuf> {
    static L: Mutex<()> = Mutex::new(());
    let _once = L.lock();
    let d = dir();
    let s = std::cell::OnceCell::new();
    let mut v: Vec<PathBuf> = vec![];
    for (name, m) in mics() {
        let p = d.join(format!("{name}.wav"));
        if !p.exists() {
            wav(&p, &record(s.get_or_init(|| stage(5, SECS)), &m));
        }
        v.push(p);
    }
    // another place, another time
    let p = d.join("elsewhere.wav");
    if !p.exists() {
        wav(&p, &record(&stage(99, 40), &Mic { seed: 9, secs: 38.0, ..Default::default() }));
    }
    v.push(p);
    v
}
/// The three cameras as films of 25 fps in one colour each, with timecode of the moment they began; None without ffmpeg.
pub fn films() -> Option<Vec<PathBuf>> {
    let wavs = sounds();
    static L: Mutex<()> = Mutex::new(());
    let _once = L.lock();
    let d = dir();
    let mut v = vec![];
    for (i, colour) in ["0x8c3030", "0x30783c", "0x30468c"].into_iter().enumerate() {
        let m = &mics()[i];
        let p = d.join(format!("{}.mov", m.0));
        if !p.exists() {
            // timecode counts from 10:00:10 at the start of the scene, to the frame
            let frames = ((10.0 + m.1.start) * 25.0).round() as i64;
            let tc = format!("10:00:{:02}:{:02}", frames / 25, frames % 25);
            let tmp = d.join(format!("tmp{}-{}.mov", std::process::id(), m.0));
            let ok = std::process::Command::new("ffmpeg")
                .args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("color=c={colour}:s=320x180:r=25:d={0}[a];color=c=white:s=20x20:r=25:d={0}[b];[a][b]overlay=x=mod(n*4\\,300):y=20", m.1.secs)])
                .arg("-i")
                .arg(&wavs[i])
                .args(["-threads", "4", "-c:v", "libx264", "-preset", "ultrafast", "-g", "25", "-pix_fmt", "yuv420p", "-c:a", "pcm_s16le", "-timecode", &tc, "-shortest"])
                .arg(&tmp)
                .status();
            match ok {
                Ok(s) if s.success() => std::fs::rename(&tmp, &p).unwrap(),
                _ => {
                    pn_base::skips::missing("ffmpeg");
                    return None;
                }
            }
        }
        v.push(p);
    }
    Some(v)
}
/// Three films of one second grid: a colour and a tone of 500, 1000 and 2000 Hz each, 12 s; None without ffmpeg.
pub fn tones() -> Option<Vec<PathBuf>> {
    static L: Mutex<()> = Mutex::new(());
    let _once = L.lock();
    let d = dir();
    let mut v = vec![];
    for (f, colour) in [(500, "0x8c3030"), (1000, "0x30783c"), (2000, "0x30468c")] {
        let p = d.join(format!("tone{f}.mov"));
        if !p.exists() {
            let tmp = d.join(format!("tmp{}-tone{f}.mov", std::process::id()));
            let ok = std::process::Command::new("ffmpeg")
                .args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("color=c={colour}:s=160x90:r=25:d=12"), "-f", "lavfi", "-i", &format!("sine=f={f}:r=48000:d=12")])
                .args(["-threads", "4", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "pcm_s16le"])
                .arg(&tmp)
                .status();
            match ok {
                Ok(s) if s.success() => std::fs::rename(&tmp, &p).unwrap(),
                _ => {
                    pn_base::skips::missing("ffmpeg");
                    return None;
                }
            }
        }
        v.push(p);
    }
    Some(v)
}
