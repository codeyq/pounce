//! Sound files: what is decoded has the length and the level of what was written, and the tags are read back. Software encoders of the system only.
use pn_media::{AudioCodec, SoundFormat, SoundSettings, create_sound, open_audio, sound_problem};
use std::path::{Path, PathBuf};

const RATE: u32 = 48000;
fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-sound-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// Two tones of different level and pitch, with silence at the beginning and an odd length.
fn signal(rate: u32, channels: u32) -> Vec<f32> {
    let n = rate as usize * 3 + 1234;
    (0..n)
        .flat_map(|i| {
            let t = i as f64 / rate as f64;
            let on = if t < 0.25 { 0.0 } else { 1.0 };
            let l = (t * 440.0 * std::f64::consts::TAU).sin() * 0.5 * on;
            let r = (t * 1000.0 * std::f64::consts::TAU).sin() * 0.1 * on;
            (0..channels).map(move |c| if c == 0 { l as f32 } else { r as f32 })
        })
        .collect()
}
fn tags() -> Vec<(String, String)> {
    [("title", "Über 沙漠 Road"), ("artist", "Somebody"), ("album", "Trip"), ("date", "2026"), ("genre", "Score"), ("comment", "first mix"), ("copyright", "free")]
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .to_vec()
}
fn write(path: &Path, s: &SoundSettings, x: &[f32]) -> PathBuf {
    let mut w = create_sound(path, s).unwrap();
    // pieces that end anywhere
    for part in x.chunks(s.channels as usize * 7777) {
        w.write(part).unwrap();
    }
    let (n, at) = w.finish().unwrap();
    assert_eq!(std::fs::metadata(&at).unwrap().len(), n);
    at
}
fn read(path: &Path, rate: u32) -> (i64, Vec<f32>) {
    let a = open_audio(path, 0, rate).unwrap_or_else(|e| panic!("{}: {e:#}", path.display()));
    a.wait_ready(a.frames()).unwrap();
    let mut x = vec![0f32; a.frames() as usize * a.channels() as usize];
    a.read(0, &mut x);
    (a.frames(), x)
}
fn rms(x: &[f32], c: usize, channels: usize) -> f64 {
    let v: Vec<f64> = x.iter().skip(c).step_by(channels).map(|x| *x as f64).collect();
    (v.iter().map(|x| x * x).sum::<f64>() / v.len() as f64).sqrt()
}
fn ffprobe(p: &Path) -> Option<serde_json::Value> {
    let o = std::process::Command::new("ffprobe").args(["-v", "error", "-show_format", "-show_streams", "-of", "json"]).arg(p).output().ok()?;
    serde_json::from_slice(&o.stdout).ok()
}
fn all() -> Vec<(SoundFormat, AudioCodec, f64)> {
    use AudioCodec::*;
    use SoundFormat::*;
    // the largest difference of a sample that is right for it
    vec![
        (Aiff, Pcm16, 1.6 / 32768.0),
        (Aiff, Pcm24, 1.0 / 8_388_608.0),
        (Aiff, Pcm32f, 0.0),
        (M4a, Alac, 1.0 / 8_388_608.0),
        (M4a, Aac, f64::MAX),
        (Flac, Pcm16, 1.0 / 32768.0),
        (Flac, Pcm24, 1.0 / 8_388_608.0),
        (Mp3, Aac, f64::MAX),
    ]
}
#[test]
fn what_is_read_is_what_was_written() {
    let d = dir("same");
    for (format, codec, most) in all() {
        for (rate, channels) in [(RATE, 2u32), (RATE, 1), (44100, 2), (96000, 2)] {
            if codec == AudioCodec::Aac && rate == 96000 {
                continue;
            }
            let name = format!("{format:?} {codec:?} {rate} {channels}");
            let s = SoundSettings { format, codec, rate, channels, bitrate: if codec == AudioCodec::Aac { 192_000 } else { 0 }, ..Default::default() };
            let x = signal(rate, channels);
            let at = write(&d.join(format!("a.{}", format.ext())), &s, &x);
            let (n, y) = read(&at, rate);
            assert_eq!(n, (x.len() / channels as usize) as i64, "{name}: length");
            let k = y.len() / n as usize;
            // (a mono file may be read as two equal channels)
            for c in 0..channels as usize {
                let (a, b) = (rms(&x, c, channels as usize), rms(&y, c.min(k - 1), k));
                assert!((20.0 * (a / b).log10()).abs() < 0.05, "{name}: level {a} {b}");
                let worst = x.iter().skip(c).step_by(channels as usize).zip(y.iter().skip(c.min(k - 1)).step_by(k)).map(|(a, b)| (*a as f64 - *b as f64).abs()).fold(0.0, f64::max);
                assert!(worst <= most + 1e-9, "{name}: {worst}");
            }
            std::fs::remove_file(at).unwrap();
        }
    }
    std::fs::remove_dir_all(&d).unwrap();
}
/// Other programs see the same: format, depth, length and tags.
#[test]
fn tags_are_read_back() {
    let d = dir("tags");
    if ffprobe(&d).is_none() {
        eprintln!("no ffprobe here");
        return;
    }
    // a small PNG
    let png = {
        let mut p = b"\x89PNG\r\n\x1a\n".to_vec();
        p.extend([0, 0, 0, 13, b'I', b'H', b'D', b'R', 0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0, 0x90, 0x77, 0x53, 0xde, 0, 0, 0, 12, b'I', b'D', b'A', b'T', 8, 0xd7, 0x63, 0xf8, 0xcf, 0xc0, 0, 0, 3, 1, 1, 0, 0x18, 0xdd, 0x8d, 0xb0, 0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82]);
        p
    };
    let x = signal(RATE, 2);
    for (format, codec, _) in all() {
        let name = format!("{format:?} {codec:?}");
        for cover in [vec![], png.clone()] {
            let s = SoundSettings { format, codec, rate: RATE, channels: 2, bitrate: if codec == AudioCodec::Aac { 256_000 } else { 0 }, tags: tags(), cover: cover.clone(), ..Default::default() };
            let at = write(&d.join(format!("t.{}", format.ext())), &s, &x);
            let v = ffprobe(&at).unwrap();
            let st = v["streams"].as_array().unwrap().iter().find(|s| s["codec_type"] == "audio").unwrap_or_else(|| panic!("{name}: {v}")).clone();
            let want = match (format, codec) {
                (SoundFormat::Aiff, AudioCodec::Pcm16) => "pcm_s16be",
                (SoundFormat::Aiff, AudioCodec::Pcm24) => "pcm_s24be",
                (SoundFormat::Aiff, _) => "pcm_f32be",
                (SoundFormat::M4a, AudioCodec::Aac) => "aac",
                (SoundFormat::M4a, _) => "alac",
                (SoundFormat::Mp3, _) => "mp3",
                _ => "flac",
            };
            assert_eq!((st["codec_name"].as_str(), st["sample_rate"].as_str(), st["channels"].as_u64()), (Some(want), Some("48000"), Some(2)), "{name}");
            let secs: f64 = v["format"]["duration"].as_str().unwrap().parse().unwrap();
            assert!((secs - x.len() as f64 / 2.0 / RATE as f64).abs() < 0.03, "{name}: {secs}");
            let tags_of = |v: &serde_json::Value| -> std::collections::BTreeMap<String, String> {
                let m = |x: &serde_json::Value| x.as_object().into_iter().flatten().map(|(k, v)| (k.to_lowercase(), v.as_str().unwrap_or("").to_string())).collect::<Vec<_>>();
                m(&v["format"]["tags"]).into_iter().chain(m(&st["tags"])).collect()
            };
            let got = tags_of(&v);
            for (k, t) in tags() {
                assert_eq!(got.get(&k).map(String::as_str), Some(t.as_str()), "{name}: {k} in {got:?}");
            }
            let pictures = v["streams"].as_array().unwrap().iter().filter(|s| s["codec_type"] == "video").count();
            assert_eq!(pictures, (!cover.is_empty()) as usize, "{name}: cover");
            // decoded without a word of complaint
            let o = std::process::Command::new("ffmpeg").args(["-timelimit", "600"]).args(["-v", "warning", "-xerror", "-i"]).arg(&at).args(["-map", "0:a", "-f", "null", "-"]).output().unwrap();
            // (AIFF has no layout of channels, the picture of a cover no clock)
            let said: Vec<String> = String::from_utf8_lossy(&o.stderr).lines().filter(|l| !l.contains("Guessed Channel Layout") && (cover.is_empty() || !l.contains("timescale not set"))).map(str::to_string).collect();
            assert!(o.status.success() && said.is_empty(), "{name}: {said:?}");
            std::fs::remove_file(at).unwrap();
        }
    }
    std::fs::remove_dir_all(&d).unwrap();
}
#[test]
fn what_cannot_be_written_is_refused_and_leaves_nothing() {
    use AudioCodec::*;
    let d = dir("no");
    let s = |format, codec| SoundSettings { format, codec, rate: RATE, channels: 2, ..Default::default() };
    for (f, c, why) in [(SoundFormat::Flac, Pcm32f, "16 or 24 bit"), (SoundFormat::M4a, Pcm24, "AAC or Apple Lossless"), (SoundFormat::Aiff, Aac, "PCM")] {
        let e = format!("{:#}", create_sound(&d.join(format!("x.{}", f.ext())), &s(f, c)).err().unwrap());
        assert!(e.contains(why), "{e}");
        assert!(!f.takes(c));
    }
    // MP3 has rates of its own, of samples and of bits; they are named
    for (rate, bitrate, why) in [(96000, 320_000, "44100, 48000, 32000"), (RATE, 200_000, "192, 224, 256"), (22050, 320_000, "144, 160")] {
        let x = SoundSettings { rate, bitrate, ..s(SoundFormat::Mp3, Aac) };
        let e = format!("{:#}", create_sound(&d.join("x.mp3"), &x).err().unwrap());
        assert!(e.contains(why) && sound_problem(&x).is_some_and(|p| p.contains(why)), "{e}");
    }
    // one that is given up leaves nothing either
    for (f, c) in [(SoundFormat::Aiff, Pcm24), (SoundFormat::M4a, Alac), (SoundFormat::Flac, Pcm24), (SoundFormat::Mp3, Aac)] {
        let mut w = create_sound(&d.join(format!("y.{}", f.ext())), &SoundSettings { bitrate: 320_000, ..s(f, c) }).unwrap();
        w.write(&signal(RATE, 2)).unwrap();
        drop(w);
    }
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
    std::fs::remove_dir_all(&d).unwrap();
}
/// The system reads an MP3 as Pounce and ffmpeg do: its length to the sample, its bit rate, and what is heard (afconvert, of the system itself).
#[test]
fn the_system_reads_an_mp3() {
    let d = dir("system");
    for (rate, channels, kbps) in [(48000u32, 2u32, 320u32), (44100, 2, 192), (44100, 1, 128), (32000, 2, 96), (22050, 1, 64)] {
        let x = signal(rate, channels);
        let s = SoundSettings { format: SoundFormat::Mp3, codec: AudioCodec::Aac, rate, channels, bitrate: kbps * 1000, tags: tags(), ..Default::default() };
        let at = write(&d.join("a.mp3"), &s, &x);
        let wav = d.join("a.wav");
        let o = std::process::Command::new("/usr/bin/afconvert").args(["-f", "WAVE", "-d", "LEF32"]).arg(&at).arg(&wav).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let (n, y) = read(&wav, rate);
        let name = format!("{rate} {channels} {kbps}");
        assert_eq!(n, x.len() as i64 / channels as i64, "{name}: length");
        let k = y.len() / n as usize;
        for c in 0..channels as usize {
            let (a, b) = (rms(&x, c, channels as usize), rms(&y, c.min(k - 1), k));
            assert!((20.0 * (a / b).log10()).abs() < 0.05, "{name}: level {a} {b}");
            let off = x.iter().skip(c).step_by(channels as usize).zip(y.iter().skip(c.min(k - 1)).step_by(k)).map(|(a, b)| (*a as f64 - *b as f64).powi(2)).sum::<f64>() / n as f64;
            assert!(off.sqrt() < a * 0.02, "{name}: not in its place, {} of {a}", off.sqrt());
        }
        let o = std::process::Command::new("/usr/bin/afinfo").arg(&at).output().unwrap();
        let said = String::from_utf8_lossy(&o.stdout).into_owned();
        let rate: f64 = said.split("bit rate: ").nth(1).and_then(|x| x.split(' ').next()).and_then(|x| x.parse().ok()).unwrap_or(0.0);
        assert!((rate / kbps as f64 / 1000.0 - 1.0).abs() < 0.01, "{said}");
    }
    std::fs::remove_dir_all(&d).unwrap();
}
