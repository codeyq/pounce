//! What the definitions of the items of delivery claim (out-audio, out-progress, out-settings), each with an assertion that fails when the claim
//! is false . Sound as WAV and pictures as PNG: no hardware encoder.
use pn_base::*;
use pn_engine::Engine;
use pn_engine::export::{ExportSettings, JobStatus, Kind};
use pn_media::{AudioCodec, ImageFormat, VideoCodec};
use pn_model::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-proof-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// A WAV of 32 bit float: channel 0 says where it is, channel 1 is another one.
fn wav(path: &Path, rate: u32, frames: usize) {
    let mut b = vec![];
    b.extend(b"RIFF");
    b.extend((36 + frames as u32 * 8).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend([3u16, 2].iter().flat_map(|x| x.to_le_bytes()));
    b.extend([rate, rate * 8].iter().flat_map(|x| x.to_le_bytes()));
    b.extend([8u16, 32].iter().flat_map(|x| x.to_le_bytes()));
    b.extend(b"data");
    b.extend((frames as u32 * 8).to_le_bytes());
    for i in 0..frames {
        b.extend(((i % 4096) as f32 / 8192.0).to_le_bytes());
        b.extend(((i as f64 * 0.01).sin() as f32 * 0.3).to_le_bytes());
    }
    std::fs::write(path, b).unwrap();
}
fn project(d: &Path, secs: i64, rate: FrameRate) -> Arc<Engine> {
    let f = d.join("in.wav");
    wav(&f, 48000, 48000 * secs as usize);
    let mut p = Project::default();
    let len = Time::SECOND * secs;
    let info = MediaInfo { duration: len, audio: vec![AudioStream { codec: "pcm".into(), channels: 2, sample_rate: 48000, duration: len, ..Default::default() }], ..Default::default() };
    let m = p.new_id();
    p.add_media(MediaItem { id: m, name: "in.wav".into(), path: f.to_string_lossy().into(), info, ..Default::default() });
    let a = Clip { id: p.new_id(), media: m, dur: len, ..Default::default() };
    let v = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), dur: len, ..Default::default() };
    let (a, v) = (Track { id: p.new_id(), kind: TrackKind::Audio, clips: vec![Arc::new(a)], ..Default::default() }, Track { id: p.new_id(), clips: vec![Arc::new(v)], ..Default::default() });
    p.add_sequence(Sequence { rate, width: 64, height: 36, video: vec![Arc::new(v)], audio: vec![Arc::new(a)], ..Default::default() });
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    e
}
/// (format tag, channels, rate, bits, samples as float) of a WAV file.
fn parse(path: &Path) -> (u16, u16, u32, u16, Vec<f32>) {
    let b = std::fs::read(path).unwrap();
    let u16_ = |a: usize| u16::from_le_bytes(b[a..a + 2].try_into().unwrap());
    let u32_ = |a: usize| u32::from_le_bytes(b[a..a + 4].try_into().unwrap());
    let (mut at, mut fmt, mut data) = (12, 0, 0..0);
    while at + 8 <= b.len() {
        let n = u32_(at + 4) as usize;
        match &b[at..at + 4] {
            b"fmt " => fmt = at + 8,
            b"data" => data = at + 8..at + 8 + n,
            _ => {}
        }
        at += 8 + n + n % 2;
    }
    let bits = u16_(fmt + 14);
    let d = &b[data];
    let x = match bits {
        16 => d.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect(),
        24 => d.chunks_exact(3).map(|c| (i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8) as f32 / 8_388_608.0).collect(),
        _ => d.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect(),
    };
    (u16_(fmt), u16_(fmt + 2), u32_(fmt + 4), bits, x)
}
fn done(e: &Engine, path: &Path, s: ExportSettings, range: Option<(Time, Time)>) -> JobStatus {
    let id = e.exporter.add(0, path.to_str().unwrap(), s, range).unwrap();
    let st = e.exporter.wait(id, Duration::from_secs(120)).unwrap();
    assert_eq!(st.state, JobState::Done, "{}", st.error);
    st
}
/// PCM of 16, 24 and 32 bit float at 44.1, 48 and 96 kHz, mono and stereo: the header says it, the length is that of the range to the sample, and
/// it nulls with the offline mix at that rate.
#[test]
fn sound_files_are_the_mix() {
    let d = dir("sound");
    let rate = FrameRate::new(30000, 1001);
    let e = project(&d, 3, rate);
    let p = e.doc.snapshot();
    let seq = p.active().cloned().unwrap_or_else(|| p.sequences.values().next().unwrap().clone());
    // frames 7 to 61
    let range = (rate.from_frame(7), rate.from_frame(61));
    for sr in [44100u32, 48000, 96000] {
        for (codec, tag, bits, most) in [(AudioCodec::Pcm16, 1u16, 16u16, 2.0 / 32768.0), (AudioCodec::Pcm24, 1, 24, 1.0 / 8_388_608.0), (AudioCodec::Pcm32f, 3, 32, 0.0)] {
            for channels in [1u32, 2] {
                let name = format!("{codec:?} {sr} Hz {channels}");
                let f = d.join("out.wav");
                let s = ExportSettings { kind: Kind::AudioOnly, audio: codec, sample_rate: sr, audio_channels: channels, ..Default::default() };
                done(&e, &f, s, Some(range));
                let (t, c, r, b, x) = parse(&f);
                assert_eq!((t, c as u32, r, b), (tag, channels, sr, bits), "{name}: what the file says");
                let (a, z) = (range.0.to_scale(sr as i64), range.1.to_scale(sr as i64));
                assert_eq!(x.len() as i64, (z - a) * channels as i64, "{name}: length");
                let mut want = vec![0f32; (z - a) as usize * 2];
                pn_audio::OfflineMix::new(&p, &seq, sr, e.sound.assets.clone()).render(a, &mut want).unwrap();
                assert!(want.iter().any(|v| v.abs() > 0.2));
                let want: Vec<f32> = if channels == 1 { want.chunks_exact(2).map(|f| (f[0] + f[1]) * 0.5).collect() } else { want };
                let worst = x.iter().zip(&want).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
                assert!(worst <= most + 1e-9, "{name}: {worst}");
                std::fs::remove_file(&f).unwrap();
            }
        }
    }
    std::fs::remove_dir_all(&d).unwrap();
}
fn pictures(secs: i64) -> ExportSettings {
    let _ = secs;
    ExportSettings { kind: Kind::ImageSequence, image_format: ImageFormat::Png16, width: 640, height: 360, ..Default::default() }
}
/// Frames per second and time left are those of the frames that were made in the time that was worked; they come while it works, not at the end.
#[test]
fn speed_and_time_left_are_measured() {
    let d = dir("speed");
    let e = project(&d, 12, FrameRate::new(25, 1));
    let t0 = Instant::now();
    let id = e.exporter.add(0, d.join("f.png").to_str().unwrap(), pictures(12), None).unwrap();
    let (mut seen, mut last) = (0, -1);
    loop {
        let st = e.exporter.status(id).unwrap();
        let wall = t0.elapsed().as_secs_f64();
        if st.state == JobState::Running && st.frames_done > 0 && st.frames_done != last {
            last = st.frames_done;
            seen += 1;
            assert_eq!(st.frames_total, 300);
            assert!(st.elapsed > 0.0 && st.elapsed <= wall + 0.01, "{} s of {wall} s", st.elapsed);
            let fps = st.frames_done as f64 / st.elapsed.max(1e-3);
            assert!((st.fps / fps - 1.0).abs() < 0.01, "{} fps, {} frames in {} s", st.fps, st.frames_done, st.elapsed);
            let left = (300 - st.frames_done) as f64 / fps;
            assert!((st.eta - left).abs() <= 0.02 * left + 0.01, "{} s left, not {left}", st.eta);
            assert!((st.progress - st.frames_done as f32 / 300.0).abs() < 1e-3);
        }
        if st.state == JobState::Done {
            assert_eq!((st.frames_done, st.eta), (300, 0.0));
            break;
        }
        assert!(t0.elapsed() < Duration::from_secs(120) && st.state != JobState::Failed, "{:?} {}", st.state, st.error);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(seen >= 10, "it was told {seen} times");
    std::fs::remove_dir_all(&d).unwrap();
}
/// Pause stops the work: no frame is made, no file is written, the clock of the job stands still. It goes on from there and nothing is missing.
#[test]
fn pause_stops_and_goes_on() {
    let d = dir("pause");
    let e = project(&d, 12, FrameRate::new(25, 1));
    let files = || std::fs::read_dir(&d).unwrap().filter(|f| f.as_ref().unwrap().file_name().to_string_lossy().ends_with(".png")).count();
    let id = e.exporter.add(0, d.join("f.png").to_str().unwrap(), pictures(12), None).unwrap();
    let until = |what: &str, f: &dyn Fn(&JobStatus) -> bool| {
        // (what fails is standing still, not being slow on a busy Mac: a minute without a new frame)
        let (mut t, mut done) = (Instant::now(), None);
        loop {
            let st = e.exporter.status(id).unwrap();
            if f(&st) {
                return st;
            }
            if done != Some(st.frames_done) {
                (t, done) = (Instant::now(), Some(st.frames_done))
            }
            assert!(t.elapsed() < Duration::from_secs(60) && st.state != JobState::Failed, "{what}: {:?} {} of {} {}", st.state, st.frames_done, st.frames_total, st.error);
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    until("it begins", &|st| st.frames_done >= 5);
    assert!(e.exporter.pause(id, true));
    // what is on its way ends
    std::thread::sleep(Duration::from_millis(600));
    let (a, n) = (e.exporter.status(id).unwrap(), files());
    assert!(a.paused && a.frames_done < 300, "{} frames: it was over before it could be paused", a.frames_done);
    std::thread::sleep(Duration::from_millis(1200));
    let b = e.exporter.status(id).unwrap();
    assert_eq!((b.frames_done, files()), (a.frames_done, n), "it goes on while it is paused");
    assert!(b.state == JobState::Running && b.paused);
    assert!(e.exporter.pause(id, false));
    let c = until("it goes on", &|st| st.frames_done > a.frames_done);
    assert!(c.elapsed < a.elapsed + 1.2, "the pause counts as work: {} and {}", a.elapsed, c.elapsed);
    until("it ends", &|st| st.state == JobState::Done);
    assert_eq!(files(), 300, "nothing is missing");
    std::fs::remove_dir_all(&d).unwrap();
}
/// Cancelling takes the unfinished file away, also while it is paused, and a file that was there before stays.
#[test]
fn cancelling_leaves_no_part_of_a_file() {
    let d = dir("cancel");
    let e = project(&d, 2, FrameRate::new(25, 1));
    // a long timeline of nothing much
    e.doc.edit("long", "", |p| {
        let id = *p.sequences.keys().next().unwrap();
        let s = p.seq_mut(id)?;
        let t = Arc::make_mut(&mut s.video[0]);
        Arc::make_mut(&mut t.clips[0]).dur = Time::SECOND * 20_000;
        Ok(())
    })
    .unwrap();
    let keep = d.join("a.wav");
    std::fs::write(&keep, b"mine").unwrap();
    for pause in [false, true] {
        let id = e.exporter.add(0, keep.to_str().unwrap(), ExportSettings { kind: Kind::AudioOnly, audio: AudioCodec::Pcm24, ..Default::default() }, None).unwrap();
        let t = Instant::now();
        while e.exporter.status(id).is_none_or(|s| s.frames_done == 0) {
            assert!(t.elapsed() < Duration::from_secs(60), "{:?}", e.exporter.status(id));
            std::thread::sleep(Duration::from_millis(1));
        }
        // it is on the disk by now, under another name
        assert!(std::fs::read_dir(&d).unwrap().count() > 2, "nothing is being written");
        if pause {
            e.exporter.pause(id, true);
        }
        assert!(e.exporter.cancel(id));
        assert_eq!(e.exporter.wait(id, Duration::from_secs(20)).unwrap().state, JobState::Cancelled);
        let mut left: Vec<String> = std::fs::read_dir(&d).unwrap().map(|f| f.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["a.wav", "in.wav"], "paused {pause}");
        assert_eq!(std::fs::read(&keep).unwrap(), b"mine");
    }
    std::fs::remove_dir_all(&d).unwrap();
}
/// Bit rate, quality and the rest of the coding: every parameter of a job changes what the writer is told, and nothing else does; the estimate
/// follows the bit rates.
#[test]
fn settings_reach_the_writer() {
    let sc = schemas::job();
    let of = |set: &[(&str, serde_json::Value)]| {
        let mut p = ParamSet::default();
        for (k, v) in set {
            p.set_json(sc, k, v, None).unwrap();
        }
        ExportSettings::from_params(&p).unwrap()
    };
    let base = of(&[]).coding();
    let told = |set: &[(&str, serde_json::Value)]| of(set).coding();
    let j = |v: f64| serde_json::json!(v);
    for v in [2.0, 45.5, 320.0] {
        assert_eq!(told(&[("bitrate_mbps", j(v))]).bitrate, (v * 1e6) as u64, "{v} Mbit/s");
    }
    // (a percentage)
    for v in [10.0, 50.0, 93.0] {
        assert!((told(&[("quality", j(v))]).quality - v as f32 / 100.0).abs() < 1e-6, "quality {v}");
    }
    for v in [0.25, 2.0, 5.0] {
        assert!((told(&[("gop_secs", j(v))]).gop_secs - v as f32).abs() < 1e-6, "key frames every {v} s");
    }
    for v in [64.0, 256.0] {
        assert_eq!(told(&[("audio_bitrate_kbps", j(v))]).audio_bitrate, v as u32 * 1000);
    }
    assert_ne!(told(&[("all_intra", (!base.all_intra).into())]).all_intra, base.all_intra);
    assert_ne!(told(&[("b_frames", (!base.b_frames).into())]).b_frames, base.b_frames);
    assert!(!base.constant && told(&[("rate_control", "constant".into()), ("bitrate_mbps", j(20.0))]).constant);
    assert!(!base.multi_pass && told(&[("best_quality", true.into())]).multi_pass);
    // one encoder unless more are asked for; "auto" is what the Mac has
    assert_eq!((of(&[]).encoders(), base.split), (1, None));
    for (p, want) in [("off", 1), ("auto", pn_media::engines()), ("2", 2), ("4", 4)] {
        let s = of(&[("parallel", p.into())]);
        assert_eq!(s.encoders(), want, "{p}");
        assert_eq!(ExportSettings::from_params(&s.to_params("mp4").unwrap()).unwrap().parallel, p);
    }
    // two passes only where there is an average to share out, and then one encoder; off unless they are asked for
    assert!(!base.two_passes && !of(&[]).two_passes);
    let twice = |codec: &str, rate: f64, control: &str, parallel: &str| of(&[("two_passes", true.into()), ("codec", codec.into()), ("bitrate_mbps", j(rate)), ("rate_control", control.into()), ("parallel", parallel.into())]);
    for (codec, rate, control, want) in [("hevc10", 20.0, "variable", true), ("h264", 20.0, "variable", true), ("hevc10", 0.0, "variable", false), ("hevc10", 20.0, "constant", false), ("prores422", 20.0, "variable", false)] {
        let s = twice(codec, rate, control, "4");
        assert_eq!((s.passes_twice(), s.coding().two_passes, s.encoders()), (want, want, if want { 1 } else { 4 }), "{codec} {rate} {control}");
        assert!(ExportSettings::from_params(&s.to_params("mp4").unwrap()).unwrap().two_passes);
        assert_eq!(s.problems(&Sequence::default(), "mov").iter().any(|p| p.contains("two passes")), !want, "{codec} {rate} {control}");
    }
    for (p, want) in [("auto", pn_media::Profile::Auto), ("baseline", pn_media::Profile::Baseline), ("main", pn_media::Profile::Main), ("high", pn_media::Profile::High)] {
        assert_eq!(told(&[("profile", p.into())]).profile, want);
    }
    for (l, want) in [("auto", 0), ("3.1", 31), ("4.0", 40), ("4.1", 41), ("4.2", 42), ("5.0", 50), ("5.1", 51), ("5.2", 52)] {
        assert_eq!(told(&[("level", l.into())]).level, want);
    }
    for (x, want) in [(1.0, (1, 1)), (1.3333, (4, 3)), (4.0 / 3.0, (4, 3)), (2.0, (2, 1)), (0.9091, (10, 11)), (1.21212, (40, 33)), (1.0667, (16, 15)), (1.25, (5, 4)), (0.5, (1, 2))] {
        assert_eq!(told(&[("pixel_aspect", j(x))]).par, want, "{x}");
    }
    // there and back
    let own = of(&[("rate_control", "constant".into()), ("bitrate_mbps", j(20.0)), ("profile", "main".into()), ("level", "4.1".into()), ("pixel_aspect", j(1.25)), ("best_quality", true.into())]);
    let again = ExportSettings::from_params(&own.to_params("mp4").unwrap()).unwrap();
    assert_eq!((again.rate_control, again.profile, &*again.level, again.pixel_aspect, again.best_quality), (own.rate_control, own.profile, "4.1", 1.25, true));
    assert_ne!(told(&[("full_range", (!base.full_range).into())]).full_range, base.full_range);
    assert_ne!(told(&[("faststart", (!base.faststart).into())]).faststart, base.faststart);
    for (c, want) in [("h264", VideoCodec::H264), ("hevc10", VideoCodec::Hevc10), ("prores422_hq", VideoCodec::Prores422Hq)] {
        assert_eq!(told(&[("codec", c.into())]).codec, want);
    }
    for (c, want) in [("aac", AudioCodec::Aac), ("pcm24", AudioCodec::Pcm24), ("alac", AudioCodec::Alac)] {
        assert_eq!(told(&[("audio", c.into())]).audio, want);
    }
    assert_eq!(told(&[("sample_rate", "96000".into())]).audio_rate, 96000);
    // the estimate
    let q = Sequence { width: 1920, height: 1080, rate: FrameRate::new(25, 1), ..Default::default() };
    for (video, audio) in [(8.0, 128.0), (80.0, 320.0)] {
        let s = of(&[("bitrate_mbps", j(video)), ("audio", "aac".into()), ("audio_bitrate_kbps", j(audio)), ("codec", "hevc10".into())]);
        let want = (video * 1e6 + audio * 1e3) / 8.0 * 60.0;
        assert!((s.estimate(&q, 60.0) as f64 / want - 1.0).abs() < 0.01, "{} and {want}", s.estimate(&q, 60.0));
    }
    let size = |v: f64| of(&[("quality", j(v)), ("codec", "hevc10".into())]).estimate(&q, 60.0);
    assert!(size(30.0) < size(60.0) && size(60.0) < size(90.0));
}
