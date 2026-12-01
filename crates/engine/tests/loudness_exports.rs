//! out-loudness: what is rendered to a loudness has it, and stays below its true peak: -14, -16, -23, -24 LUFS and numbers of one's own, quiet and
//! loud programmes, every kind of sound file. The files are measured by another program (ffmpeg's ebur128). What cannot be reached is told.
use pn_base::*;
use pn_engine::Engine;
use pn_engine::export::{ExportSettings, Kind};
use pn_media::{AudioCodec, SoundFormat};
use pn_model::*;
use std::f64::consts::TAU;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

const SR: usize = 48000;
const SECS: usize = 24;
struct Kit {
    e: Arc<Engine>,
    d: PathBuf,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.d);
    }
}
fn kit(name: &str, x: &[f32]) -> Kit {
    let d = std::env::temp_dir().join(format!("pn-loud-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("in.wav");
    pn_audio::offline::write_wav(&f, SR as u32, 2, 32, x).unwrap();
    let dur = Time::from_scale((x.len() / 2) as i64, SR as i64);
    let audio = vec![AudioStream { codec: "pcm".into(), channels: 2, sample_rate: SR as u32, layout: "stereo".into(), duration: dur, ..Default::default() }];
    let mut p = Project { next_id: 1000, ..Default::default() };
    p.add_media(MediaItem { id: 7, name: "in.wav".into(), path: f.to_string_lossy().into(), info: MediaInfo { duration: dur, audio, ..Default::default() }, ..Default::default() });
    let t = Track { id: 20, kind: TrackKind::Audio, clips: vec![Arc::new(Clip { id: 120, media: 7, dur, ..Default::default() })], ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { name: "T".into(), rate: FrameRate::new(25, 1), audio: vec![Arc::new(t)], ..Default::default() });
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    Kit { e, d }
}
/// Sentences of noise and buzz with pauses, another tone on the other side, hits every second and a half (`hits` above the rest, as a factor).
fn programme(level: f64, hits: f64) -> Vec<f32> {
    let mut s = 7u32;
    let mut rnd = move || {
        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (s >> 8) as f64 / (1 << 23) as f64 - 1.0
    };
    (0..SR * SECS)
        .flat_map(|i| {
            let t = i as f64 / SR as f64;
            let talk = if (t * 0.4).fract() < 0.75 { 0.3 + 0.7 * (TAU * 3.1 * t).sin().abs() } else { 0.02 };
            let hit = (-(t / 1.5).fract() * 60.0).exp() * rnd() * hits;
            let l = talk * ((TAU * 180.0 * t).sin() * 0.5 + (TAU * 540.0 * t).sin() * 0.25 + rnd() * 0.12);
            let r = talk * ((TAU * 180.0 * t).sin() * 0.4 + (TAU * 1250.0 * t).sin() * 0.2 + rnd() * 0.12);
            [((l + hit) * level) as f32, ((r + hit * 0.7) * level) as f32]
        })
        .collect()
}
impl Kit {
    fn render(&self, f: SoundFormat, audio: AudioCodec, lufs: f64, peak: f64) -> (PathBuf, pn_engine::export::JobStatus) {
        let to = self.d.join(format!("out.{}", f.ext()));
        let _ = std::fs::remove_file(&to);
        let s = ExportSettings { kind: Kind::AudioOnly, audio_file: f, audio, sample_rate: SR as u32, audio_bitrate_kbps: 256, loudness_lufs: Some(lufs), true_peak: peak, ..Default::default() };
        let id = self.e.exporter.add(0, to.to_str().unwrap(), s, None).unwrap();
        let st = self.e.exporter.wait(id, Duration::from_secs(120)).unwrap();
        assert_eq!(st.state, JobState::Done, "{}", st.error);
        (to, st)
    }
}
/// Integrated loudness and true peak, by ffmpeg.
fn measured(f: &Path) -> (f64, f64) {
    let o = Command::new("ffmpeg").args(["-hide_banner", "-nostats", "-i"]).arg(f).args(["-map", "0:a:0", "-af", "ebur128=peak=true:framelog=quiet", "-f", "null", "-"]).output().expect("ffmpeg");
    let t = String::from_utf8_lossy(&o.stderr).to_string();
    let sum = &t[t.rfind("Summary:").unwrap_or_else(|| panic!("{t}"))..];
    let num = |k: &str| sum.lines().find_map(|l| l.trim().strip_prefix(k)).and_then(|l| l.split_whitespace().next()?.parse().ok()).unwrap_or_else(|| panic!("{k} in {sum}"));
    (num("I:"), num("Peak:"))
}
/// The numbers of the platforms and of broadcasting, and some of one's own: within 0.3 LU, and no peak above its limit.
#[test]
fn every_target_is_met_below_its_peak() {
    let mut most = 0f64;
    for (name, x) in [("quiet", programme(0.02, 0.6)), ("loud", programme(0.9, 0.2)), ("sharp", programme(0.1, 4.0))] {
        let k = kit(name, &x);
        for (lufs, peak) in [(-14.0, -1.0), (-16.0, -1.0), (-23.0, -1.0), (-24.0, -2.0), (-18.5, -1.5), (-31.0, -3.0), (-11.7, -0.5)] {
            let (f, st) = k.render(SoundFormat::Wav, AudioCodec::Pcm24, lufs, peak);
            let (i, tp) = measured(&f);
            assert!((i - lufs).abs() <= 0.3, "{name} {lufs}: {i} LUFS");
            // (it tells tenths)
            assert!(tp <= peak + 0.05, "{name} {lufs}: {tp} dBTP is above {peak}");
            let n = st.normalised.expect("it is told");
            assert!((n.lufs as f64 - i).abs() < 0.2 && n.target == lufs as f32 && !n.missed(), "{name} {lufs}: {n:?} and {i}");
            // what the limiter takes is put on top
            let taken = n.before as f64 + n.gain as f64 - lufs;
            assert!((-0.2..4.0).contains(&taken), "{n:?}");
            most = most.max(taken);
        }
    }    assert!(most > 0.6, "the limiter had something to do: {most:.2} dB");
}
/// Where nothing meets the limit the file is the mix and a gain, to the sample: not late, not early, of the same length.
#[test]
fn it_is_the_mix_and_a_gain() {
    let x = programme(0.5, 0.3);
    let k = kit("gain", &x);
    let (f, st) = k.render(SoundFormat::Wav, AudioCodec::Pcm32f, -31.0, -1.0);
    let g = 10f64.powf(st.normalised.unwrap().gain as f64 / 20.0);
    let o = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(&f).args(["-f", "f32le", "-"]).output().expect("ffmpeg");
    let y: Vec<f32> = o.stdout.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
    assert_eq!(y.len(), x.len());
    let (d, e) = x.iter().zip(&y).fold((0.0, 0.0), |m, (a, b)| (m.0 + (*a as f64 * g - *b as f64).powi(2), m.1 + (*b as f64).powi(2)));
    assert!(10.0 * (d / e).log10() < -80.0, "{:.1} dB beside it", 10.0 * (d / e).log10());
}
/// The same in the other kinds of files; what a lossy codec does to the peaks stays within half a decibel.
#[test]
fn in_every_kind_of_file() {
    let k = kit("kinds", &programme(0.3, 0.4));
    for (f, c) in [(SoundFormat::Aiff, AudioCodec::Pcm16), (SoundFormat::Flac, AudioCodec::Pcm24), (SoundFormat::M4a, AudioCodec::Alac), (SoundFormat::M4a, AudioCodec::Aac), (SoundFormat::Wav, AudioCodec::Pcm32f)] {
        for lufs in [-14.0, -23.0] {
            let (file, _) = k.render(f, c, lufs, -1.0);
            let (i, tp) = measured(&file);
            assert!((i - lufs).abs() <= 0.3, "{f:?} {c:?} {lufs}: {i}");
            assert!(tp <= -1.0 + if c == AudioCodec::Aac { 0.5 } else { 0.05 }, "{f:?} {c:?} {lufs}: {tp} dBTP");
        }
    }
}
/// A mix that would have to be crushed is not: the peak is kept, the loudness that was reached is told, and it is what is in the file.
#[test]
fn what_cannot_be_reached_is_told() {
    // nothing but clicks
    let mut x = vec![0f32; SR * SECS * 2];
    for k in 0..SECS {
        for i in 0..64 {
            let v = (0.9 * (i as f64 * TAU / 128.0).sin()) as f32;
            (x[(k * SR + i) * 2], x[(k * SR + i) * 2 + 1]) = (v, v);
        }
    }
    let k = kit("clicks", &x);
    let (f, st) = k.render(SoundFormat::Wav, AudioCodec::Pcm24, -9.0, -1.0);
    let (i, tp) = measured(&f);
    let n = st.normalised.unwrap();
    assert!(n.missed() && tp <= -0.95 && i < -10.0, "{n:?}, {i} LUFS, {tp} dBTP");
    assert!((n.lufs as f64 - i).abs() < 0.3, "{n:?} and {i}");
    // never more than 6 dB into the limiter
    assert!(n.before + n.gain <= -9.0 + 6.05, "{n:?}");
    assert!(st.warnings.iter().any(|w| w.contains("LUFS")), "{:?}", st.warnings);
    // silence stays silence, and is no number
    let k = kit("silence", &vec![0f32; SR * 4 * 2]);
    let (f, st) = k.render(SoundFormat::Wav, AudioCodec::Pcm24, -23.0, -1.0);
    assert!(st.normalised.is_none(), "{:?}", st.normalised);
    assert!(std::fs::read(&f).unwrap()[200..].iter().all(|b| *b == 0));
}
