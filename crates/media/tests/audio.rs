//! Audio assets: sample-accurate alignment for every codec and container, resampling, peaks, cache life cycle.
mod common;
use common::*;
use pn_media::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const SECS: usize = 6;
/// Clicks on a quiet bed of noise and sines: every sample of it is recognizable.
fn signal(rate: usize, ch: usize) -> Vec<f32> {
    let mut r = Rng(11);
    let noise: Vec<f32> = (0..rate * SECS).map(|_| (r.below(20001) as f32 / 10000. - 1.) * 0.05).collect();
    (0..rate * SECS * ch)
        .map(|i| {
            let (t, c) = (i / ch, i % ch);
            let x = t as f64;
            let s = ((x * 0.031 + (x * 0.0009).sin() * 14.) * (c as f64 + 1.)).sin() as f32 * 0.25 + noise[t];
            if (t + 500 * c) % (rate / 2) == 1500 { 0.8 } else { s }
        })
        .collect()
}
fn raw(name: &str, rate: usize, ch: usize) -> Option<PathBuf> {
    make(name, |o| std::fs::write(o, bytemuck::cast_slice(&signal(rate, ch))).unwrap())
}
fn encode(name: &str, rate: usize, ch: usize, args: &[&str]) -> Option<PathBuf> {
    let src = raw(&format!("sig-{rate}-{ch}.f32"), rate, ch)?;
    make(name, |o| {
        let (rate, ch) = (rate.to_string(), ch.to_string());
        let mut a = vec!["-v", "error", "-y", "-threads", "4", "-f", "f32le", "-ar", &rate, "-ac", &ch, "-i", src.to_str().unwrap()];
        a.extend_from_slice(args);
        a.push(o);
        run("ffmpeg", &a);
    })
}
fn ffmpeg_audio(p: &Path, extra: &[&str]) -> Vec<f32> {
    let mut a = vec!["-v", "error", "-i", p.to_str().unwrap(), "-map", "0:a:0"];
    a.extend_from_slice(extra);
    a.extend_from_slice(&["-f", "f32le", "-"]);
    run("ffmpeg", &a).as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect()
}
fn all(a: &Arc<dyn AudioAsset>) -> Vec<f32> {
    a.wait_ready(a.frames()).unwrap_or_else(|e| panic!("{e:#}"));
    let mut v = vec![0.; a.frames() as usize * a.channels() as usize];
    a.read(0, &mut v);
    v
}
/// Lag (in frames) at which b matches a best, and the match in dB there.
fn lag(a: &[f32], b: &[f32], ch: usize) -> (i64, f64) {
    let x: Vec<f64> = a.iter().step_by(ch).map(|v| *v as f64).collect();
    let y: Vec<f64> = b.iter().step_by(ch).map(|v| *v as f64).collect();
    let (from, n) = (x.len() / 4, 12000.min(x.len() / 2));
    let score = |d: i64| -> f64 {
        (from..from + n)
            .map(|i| {
                let j = i as i64 + d;
                let v = if j >= 0 && (j as usize) < y.len() { y[j as usize] } else { 0. };
                (x[i] - v).powi(2)
            })
            .sum::<f64>()
    };
    let best = (-3200..=3200).min_by(|p, q| score(*p).total_cmp(&score(*q))).unwrap();
    let p: f64 = x[from..from + n].iter().map(|v| v * v).sum();
    (best, 10. * (p / score(best).max(1e-30)).log10())
}
#[test]
fn lossless_formats_are_bit_exact() {
    if !have_ffmpeg() {
        return;
    }
    for (name, rate, ch, args, tol) in [
        ("l16.wav", 48000, 2, &["-c:a", "pcm_s16le"][..], 0.6 / 32768.),
        ("l24.wav", 48000, 2, &["-c:a", "pcm_s24le"], 1.01 / 8388608.),
        ("l32.wav", 96000, 2, &["-c:a", "pcm_s32le"], 1e-7),
        ("lf32.wav", 44100, 1, &["-c:a", "pcm_f32le"], 0.),
        ("lf64.wav", 48000, 2, &["-c:a", "pcm_f64le"], 0.),
        ("l8.wav", 48000, 2, &["-c:a", "pcm_u8"], 0.6 / 128.),
        ("lmu.wav", 8000, 1, &["-c:a", "pcm_mulaw"], 0.04),
        ("la.wav", 8000, 1, &["-c:a", "pcm_alaw"], 0.04),
        ("l6.wav", 48000, 6, &["-c:a", "pcm_s24le"], 1.01 / 8388608.),
        ("l192.wav", 192000, 2, &["-c:a", "pcm_f32le"], 0.),
        ("l11.wav", 11025, 1, &["-c:a", "pcm_s16le"], 0.6 / 32768.),
        ("l88.wav", 88200, 2, &["-c:a", "pcm_s24le"], 1.01 / 8388608.),
        ("l176.wav", 176400, 2, &["-c:a", "pcm_s24le"], 1.01 / 8388608.),
        ("l71.wav", 48000, 8, &["-c:a", "pcm_s24le"], 1.01 / 8388608.),
        ("l71.mov", 48000, 8, &["-c:a", "pcm_s24le"], 1.01 / 8388608.),
        ("lq.mov", 48000, 4, &["-c:a", "pcm_s16le"], 0.6 / 32768.),
        ("l16.aiff", 48000, 2, &["-c:a", "pcm_s16be"], 0.6 / 32768.),
        ("l24.aiff", 48000, 2, &["-c:a", "pcm_s24be"], 1.01 / 8388608.),
        ("l16.caf", 48000, 2, &["-c:a", "pcm_s16le"], 0.6 / 32768.),
        ("l16le.mov", 48000, 2, &["-c:a", "pcm_s16le"], 0.6 / 32768.),
        ("l16be.mov", 48000, 2, &["-c:a", "pcm_s16be"], 0.6 / 32768.),
        ("l24le.mov", 48000, 6, &["-c:a", "pcm_s24le"], 1.01 / 8388608.),
        ("l24be.mov", 48000, 2, &["-c:a", "pcm_s24be"], 1.01 / 8388608.),
        ("l32f.mov", 48000, 2, &["-c:a", "pcm_f32le"], 0.),
        ("l64f.mov", 48000, 2, &["-c:a", "pcm_f64be"], 0.),
        ("l16.mkv", 48000, 2, &["-c:a", "pcm_s16le"], 0.6 / 32768.),
        ("l24.mp4", 48000, 2, &["-c:a", "pcm_s24le"], 1.01 / 8388608.),
        ("lalac.m4a", 48000, 2, &["-c:a", "alac", "-sample_fmt", "s32p"], 1.01 / 8388608.),
        ("lalac16.mov", 44100, 2, &["-c:a", "alac", "-sample_fmt", "s16p"], 0.6 / 32768.),
        ("lalac6.m4a", 48000, 6, &["-c:a", "alac", "-sample_fmt", "s32p"], 1.01 / 8388608.),
        ("lalac.caf", 48000, 2, &["-c:a", "alac", "-sample_fmt", "s16p"], 0.6 / 32768.),
        ("lalac.mkv", 48000, 2, &["-c:a", "alac", "-sample_fmt", "s16p"], 0.6 / 32768.),
        ("lflac.flac", 48000, 2, &["-c:a", "flac", "-sample_fmt", "s32"], 1.01 / 8388608.),
        ("lflac16.flac", 44100, 1, &["-c:a", "flac", "-sample_fmt", "s16"], 0.6 / 32768.),
        ("lflac.mp4", 48000, 2, &["-c:a", "flac", "-sample_fmt", "s16"], 0.6 / 32768.),
        ("lflac.mkv", 48000, 2, &["-c:a", "flac", "-sample_fmt", "s16"], 0.6 / 32768.),
    ] {
        let Some(p) = encode(name, rate, ch, args) else { return };
        let a = open_audio(&p, 0, rate as u32).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert_eq!((a.sample_rate(), a.channels()), (rate as u32, ch as u32), "{name}");
        let want = signal(rate, ch);
        assert_eq!(a.frames() as usize, rate * SECS, "{name}");
        let got = all(&a);
        let worst =
            want.iter().zip(&got).enumerate().map(|(i, (a, b))| ((a - b).abs(), i)).fold((0f32, 0), |m, v| if v.0 > m.0 { v } else { m });
        assert!(worst.0 <= tol, "{name}: error {} at sample {}", worst.0, worst.1);
    }
}
#[test]
fn lossy_formats_are_aligned() {
    if !have_ffmpeg() {
        return;
    }
    for (name, rate, ch, args, min_db) in [
        ("y.m4a", 48000, 2, &["-c:a", "aac", "-b:a", "256k"][..], 12.),
        ("y441.m4a", 44100, 2, &["-c:a", "aac", "-b:a", "256k"], 12.),
        ("y_at.m4a", 48000, 2, &["-c:a", "aac_at", "-b:a", "256k"], 12.),
        ("y1.mov", 48000, 1, &["-c:a", "aac", "-b:a", "160k"], 12.),
        ("y6.mp4", 48000, 6, &["-c:a", "aac", "-b:a", "512k"], 8.),
        ("y_he.m4a", 48000, 2, &["-c:a", "aac_at", "-profile:a", "4", "-b:a", "64k"], 4.),
        ("y.mkv", 48000, 2, &["-c:a", "aac", "-b:a", "256k"], 12.),
        ("y.ts", 48000, 2, &["-c:a", "aac", "-b:a", "256k", "-f", "mpegts"], 12.),
        ("y.aac", 48000, 2, &["-c:a", "aac", "-b:a", "256k", "-f", "adts"], 12.),
        ("y_frag.mp4", 48000, 2, &["-c:a", "aac", "-b:a", "256k", "-movflags", "frag_keyframe+empty_moov"], 12.),
        ("y.mp3", 48000, 2, &["-c:a", "libmp3lame", "-b:a", "320k"], 12.),
        ("y_vbr.mp3", 44100, 2, &["-c:a", "libmp3lame", "-q:a", "2"], 10.),
        ("y_mp3.mkv", 48000, 2, &["-c:a", "libmp3lame", "-b:a", "320k"], 12.),
        ("y_ac3.mp4", 48000, 2, &["-c:a", "ac3", "-b:a", "448k"], 12.),
        ("y_ac36.mov", 48000, 6, &["-c:a", "ac3", "-b:a", "640k"], 8.),
        ("y_eac3.mp4", 48000, 2, &["-c:a", "eac3", "-b:a", "448k"], 12.),
        ("y_ac3.mkv", 48000, 2, &["-c:a", "ac3", "-b:a", "448k"], 12.),
        ("y_opus.mp4", 48000, 2, &["-c:a", "libopus", "-b:a", "256k"], 10.),
        ("y_opus.mkv", 48000, 2, &["-c:a", "libopus", "-b:a", "256k"], 10.),
        ("y_opus.webm", 48000, 1, &["-c:a", "libopus", "-b:a", "128k"], 8.),
    ] {
        let Some(p) = encode(name, rate, ch, args) else { return };
        let a = open_audio(&p, 0, rate as u32).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert_eq!((a.sample_rate(), a.channels()), (rate as u32, ch as u32), "{name}");
        let got = all(&a);
        let want = signal(rate, ch);
        let reference = ffmpeg_audio(&p, &[]);
        let (d, _) = lag(&want, &reference, ch);
        let (l, db) = lag(&want, &got, ch);
        eprintln!("{name}: {} frames, lag {l} (ffmpeg {d}), {db:.1} dB", a.frames());
        // MPEG-TS, ADTS and these fragments carry no priming information: there the reference decoder is the yardstick
        let bare = name.ends_with(".ts") || name.ends_with(".aac") || name == "y_frag.mp4";
        // ffmpeg writes the priming of HE-AAC in core samples: the file itself is 2112 frames late
        assert_eq!(
            l,
            if bare {
                d
            } else if name == "y_he.m4a" {
                2112
            } else {
                0
            },
            "{name}: lag (ffmpeg: {d})"
        );
        assert!(db > min_db, "{name}: {db:.1} dB");
        assert!(
            (a.frames() - (rate * SECS) as i64).abs()
                <= // (Matroska of ffmpeg says nothing of the end of AAC and MP3; of Opus it does)
                if bare || name.contains("_at") || name.ends_with(".mkv") && !name.contains("opus") {
                    4096
                } else if name.contains("_he") {
                    5000
                } else if name.contains("ac3") {
                    1536
                } else {
                    1
                },
            "{name}: {} frames",
            a.frames()
        );
    }
}
/// Files written by Apple's own encoders (priming in iTunSMPB / packet tables).
#[test]
fn apple_encoders() {
    if !have_ffmpeg() || std::process::Command::new("afconvert").arg("-h").output().is_err() {
        return;
    }
    let Some(wav) = encode("sig.wav", 48000, 2, &["-c:a", "pcm_s24le"]) else { return };
    let want = signal(48000, 2);
    for (name, args, min_db) in [
        ("ap_aac.m4a", &["-f", "m4af", "-d", "aac", "-b", "256000"][..], 12.),
        ("ap_aac.mp4", &["-f", "mp4f", "-d", "aac", "-b", "256000"], 12.),
        ("ap_aac.caf", &["-f", "caff", "-d", "aac", "-b", "256000"], 12.),
        ("ap_he.m4a", &["-f", "m4af", "-d", "aach", "-b", "64000"], 4.),
        ("ap_alac.m4a", &["-f", "m4af", "-d", "alac"], 60.),
        ("ap_opus.caf", &["-f", "caff", "-d", "opus", "-b", "256000"], 8.),
        ("ap_flac.flac", &["-f", "flac", "-d", "flac"], 60.),
        ("ap_ima4.aifc", &["-f", "AIFC", "-d", "ima4"], 4.),
    ] {
        let p = make(name, |o| {
            let mut a = args.to_vec();
            a.extend_from_slice(&[wav.to_str().unwrap(), o]);
            run("afconvert", &a);
        })
        .unwrap();
        let a = open_audio(&p, 0, 48000).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        let got = all(&a);
        // Apple's whole-file decoder is the yardstick
        let wav = make(&format!("{name}.wav"), |o| {
            run("afconvert", &["-f", "WAVE", "-d", "LEF32", p.to_str().unwrap(), o]);
        })
        .unwrap();
        let apple = ffmpeg_audio(&wav, &[]);
        let (l, db) = lag(&apple, &got, 2);
        let (l2, db2) = lag(&want, &got, 2);
        eprintln!("{name}: {} frames, lag {l} against Apple's decode ({db:.1} dB), {l2} against the original ({db2:.1} dB)", a.frames());
        assert!(l == 0 && db > 60., "{name}");
        let db = db2;
        assert!(db > min_db && (a.frames() - 288_000).abs() <= 64, "{name}: {db:.1} dB, {} frames", a.frames());
    }
}
/// Audio that starts late, early, or is trimmed by an edit list stays on the media clock.
#[test]
fn edit_lists_and_offsets() {
    if !have_ffmpeg() {
        return;
    }
    let src = raw("sig-48000-2.f32", 48000, 2).unwrap();
    let video = source(320, 180, "25", 150);
    for (name, args, shift) in [
        ("off_late.mov", &["-itsoffset", "0.5"][..], 24000i64),
        ("off_late.mp4", &["-itsoffset", "0.3217"], 15442),
        ("off_none.mp4", &[], 0),
    ] {
        let p = make(name, |o| {
            let mut a = vec!["-v", "error", "-y", "-f", "lavfi", "-i", &video];
            a.extend_from_slice(args);
            a.extend_from_slice(&[
                "-f",
                "f32le",
                "-ar",
                "48000",
                "-ac",
                "2",
                "-i",
                src.to_str().unwrap(),
                "-map",
                "0:v",
                "-map",
                "1:a",
                "-c:v",
                "libx264",
                "-threads",
                "4",
                "-preset",
                "veryfast",
                "-bf",
                "2",
                "-c:a",
                if name.ends_with("mov") { "pcm_s24le" } else { "aac" },
                "-b:a",
                "256k",
                o,
            ]);
            run("ffmpeg", &a);
        })
        .unwrap();
        let a = open_audio(&p, 0, 48000).unwrap();
        let got = all(&a);
        let mut want = vec![0f32; shift as usize * 2];
        want.extend(signal(48000, 2));
        let (l, db) = lag(&want, &got, 2);
        eprintln!("{name}: lag {l} {db:.1} dB, {} frames", a.frames());
        // container clocks may round a start time to a millisecond or a movie tick
        assert!(l.abs() <= if name == "off_late.mp4" { 48 } else { 0 }, "{name}: {l}");
        assert!(db > 12.);
        // silence before the start
        assert!(got[..(shift.max(2400) - 2400) as usize * 2].iter().all(|v| v.abs() < 0.02), "{name}");
    }
    // a stream copy trimmed in the middle: picture and sound must still belong together
    let full = encode_av();
    let p = make("cut_av.mp4", |o| {
        run(
            "ffmpeg",
            &[
                "-v",
                "error",
                "-y",
                "-ss",
                "1.48",
                "-i",
                full.to_str().unwrap(),
                "-t",
                "3",
                "-c",
                "copy",
                "-avoid_negative_ts",
                "disabled",
                o,
            ],
        );
    })
    .unwrap();
    let v = open_video(&p, 0, OpenOptions::default()).unwrap();
    let first = number(&v.get(0).unwrap()).unwrap();
    let a = open_audio(&p, 0, 48000).unwrap();
    let got = all(&a);
    // the sound at media time 0 is the one recorded with the first frame shown
    let at = first as usize * 48000 / 25;
    let want = &signal(48000, 2)[at * 2..];
    let (l, db) = lag(&want[..240000], &got, 2);
    eprintln!("cut: first frame {first}, lag {l}, {db:.1} dB");
    assert!(l.abs() <= 1, "lag {l}");
}
fn encode_av() -> PathBuf {
    let src = raw("sig-48000-2.f32", 48000, 2).unwrap();
    let video = source(320, 180, "25", 150);
    make("av.mp4", |o| {
        run(
            "ffmpeg",
            &[
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                &video,
                "-f",
                "f32le",
                "-ar",
                "48000",
                "-ac",
                "2",
                "-i",
                src.to_str().unwrap(),
                "-c:v",
                "libx264",
                "-threads",
                "4",
                "-preset",
                "veryfast",
                "-g",
                "25",
                "-bf",
                "2",
                "-c:a",
                "aac",
                "-b:a",
                "256k",
                o,
            ],
        );
    })
    .unwrap()
}
#[test]
fn resampling_keeps_time() {
    if !have_ffmpeg() {
        return;
    }
    let p = make("sweep.wav", |o| {
        let x: Vec<f32> = (0..44100 * 4).map(|i| ((i as f64 * 1000. * 2. * std::f64::consts::PI / 44100.).sin() * 0.5) as f32).collect();
        write_wav(Path::new(o), 44100, 1, 32, &x).unwrap()
    })
    .unwrap();
    for rate in [48000u32, 96000, 44100, 32000] {
        let a = open_audio(&p, 0, rate).unwrap();
        assert_eq!(a.frames(), rate as i64 * 4);
        let y = all(&a);
        let worst = (2000..y.len() - 2000)
            .map(|i| (y[i] as f64 - (i as f64 * 1000. * 2. * std::f64::consts::PI / rate as f64).sin() * 0.5).abs())
            .fold(0., f64::max);
        assert!(worst < 1e-5, "{rate}: {worst}");
    }
    assert!(open_audio(&p, 0, 10).is_err() && open_audio(&p, 1, 48000).is_err());
}
#[test]
fn progressive_peaks_and_cache() {
    home();
    let p = dir().join("out").join(format!("{}-cache.wav", std::process::id()));
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    let x = signal(48000, 2);
    write_wav(&p, 48000, 2, 32, &x).unwrap();
    let a = open_audio(&p, 0, 48000).unwrap();
    let b = open_audio(&p, 0, 48000).unwrap();
    assert!(Arc::ptr_eq(&a, &b));
    assert_eq!(all(&a), x);
    let n = a.frames();
    for level in 0..a.peak_levels() {
        let per = 256usize * 4usize.pow(level);
        let bins = (n as usize).div_ceil(per);
        for c in 0..2u32 {
            let mut v = vec![];
            a.peaks(level, c, 0, bins as i64, &mut v);
            assert_eq!(v.len(), bins);
            for (i, w) in v.iter().enumerate().step_by(7) {
                let part = &x[i * per * 2..((i + 1) * per * 2).min(x.len())];
                let (lo, hi) = part.iter().skip(c as usize).step_by(2).fold((f32::MAX, f32::MIN), |a, v| (a.0.min(*v), a.1.max(*v)));
                assert_eq!(*w, [lo, hi]);
            }
        }
    }
    // out of range is silence
    let mut o = [1.0; 8];
    a.read(-100, &mut o);
    assert_eq!(o, [0.0; 8]);
    a.read(n - 1, &mut o);
    assert_eq!((&o[..2], &o[2..]), (&x[x.len() - 2..], &[0.0; 6][..]));
    // the second time it is there at once (the files get their final names shortly after the last sample)
    std::thread::sleep(std::time::Duration::from_millis(700));
    drop((a, b));
    let a = open_audio(&p, 0, 48000).unwrap();
    assert_eq!(a.ready(), n);
    assert_eq!(all(&a), x);
    drop(a);
    // a changed file is conformed again
    std::thread::sleep(std::time::Duration::from_millis(20));
    let y: Vec<f32> = x.iter().map(|v| v * 0.5).collect();
    write_wav(&p, 48000, 2, 32, &y).unwrap();
    let a = open_audio(&p, 0, 48000).unwrap();
    assert_eq!(all(&a), y);
    // dropping an asset in the middle of its conform stops it and leaves nothing behind
    drop(a);
    let long = dir().join("out").join(format!("{}-long.wav", std::process::id()));
    write_wav(&long, 48000, 2, 16, &vec![0.1; 48000 * 2 * 120]).unwrap();
    let a = open_audio(&long, 0, 44100).unwrap();
    drop(a);
    std::thread::sleep(std::time::Duration::from_millis(300));
    let cache = pn_base::cache_dir().join("audio");
    let parts = std::fs::read_dir(&cache)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(&format!(".part{}-", std::process::id())))
        .count();
    assert!(parts <= 4, "{parts} partial files");
    std::fs::remove_file(&p).unwrap();
    std::fs::remove_file(&long).unwrap();
}
#[test]
fn damage_is_concealed() {
    if !have_ffmpeg() {
        return;
    }
    let Some(src) = encode("y.m4a", 48000, 2, &["-c:a", "aac", "-b:a", "256k"]) else { return };
    let p = dir().join("out").join(format!("{}-bad.m4a", std::process::id()));
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    let mut d = std::fs::read(&src).unwrap();
    let at = d.windows(4).position(|w| w == b"mdat").unwrap();
    let mut r = Rng(3);
    for k in 0..400 {
        let i = at + 60_000 + r.below(6000);
        d[i] = (k * 37) as u8
    }
    std::fs::write(&p, &d).unwrap();
    let a = open_audio(&p, 0, 48000).unwrap();
    let got = all(&a);
    let want = signal(48000, 2);
    // far from the damage everything is in place
    let tail = 4 * 48000 * 2;
    let e: f64 = want[tail..tail + 48000].iter().zip(&got[tail..tail + 48000]).map(|(a, b)| ((a - b) as f64).powi(2)).sum();
    let s: f64 = want[tail..tail + 48000].iter().map(|a| (*a as f64).powi(2)).sum();
    assert!(10. * (s / e).log10() > 12., "{:.1} dB", 10. * (s / e).log10());
    std::fs::remove_file(&p).unwrap();
}
