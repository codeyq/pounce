//! The monitoring offset of the output device is heard and seen while playing, and nowhere else. No device is opened and nothing is encoded by
//! hardware: the silent clock, uncompressed sound, PNG pictures.
use pn_base::*;
use pn_engine::Engine;
use pn_engine::export::{ExportSettings, Kind};
use pn_media::{AudioCodec, ImageFormat};
use pn_model::*;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn wav(path: &Path, secs: usize) {
    let n = 48000 * secs;
    let mut b = vec![];
    b.extend(b"RIFF");
    b.extend((36 + n as u32 * 4).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend([1u16, 2].iter().flat_map(|x| x.to_le_bytes()));
    b.extend([48000u32, 48000 * 4].iter().flat_map(|x| x.to_le_bytes()));
    b.extend([4u16, 16].iter().flat_map(|x| x.to_le_bytes()));
    b.extend(b"data");
    b.extend((n as u32 * 4).to_le_bytes());
    for i in 0..n {
        let x = ((i as f64 * 0.03).sin() * 9000.0) as i16;
        b.extend([x, (i % 4800) as i16].iter().flat_map(|x| x.to_le_bytes()));
    }
    std::fs::write(path, b).unwrap();
}
fn engine(dir: &Path) -> Arc<Engine> {
    let file = dir.join("in.wav");
    wav(&file, 4);
    let mut p = Project::default();
    let d = Time::SECOND * 4;
    let info = MediaInfo { duration: d, audio: vec![AudioStream { codec: "pcm".into(), channels: 2, sample_rate: 48000, duration: d, ..Default::default() }], ..Default::default() };
    let m = p.new_id();
    p.add_media(MediaItem { id: m, name: "in.wav".into(), path: file.to_string_lossy().into(), info, ..Default::default() });
    let a = Clip { id: p.new_id(), media: m, dur: d, ..Default::default() };
    let v = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "bars".into(), dur: d, ..Default::default() };
    let (a, v) = (Track { id: p.new_id(), kind: TrackKind::Audio, clips: vec![Arc::new(a)], ..Default::default() }, Track { id: p.new_id(), clips: vec![Arc::new(v)], ..Default::default() });
    p.add_sequence(Sequence { rate: FrameRate::new(25, 1), width: 64, height: 36, video: vec![Arc::new(v)], audio: vec![Arc::new(a)], ..Default::default() });
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    e
}
fn offset(ms: f64) -> BTreeMap<String, f64> {
    BTreeMap::from([(String::new(), ms)])
}
/// Every file of a render, by name.
fn render(e: &Engine, dir: &Path, name: &str, set: ExportSettings) -> Vec<(String, Vec<u8>)> {
    let out = dir.join("out");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).unwrap();
    let id = e.exporter.add(0, out.join(name).to_str().unwrap(), set, None).unwrap();
    let st = e.exporter.wait(id, Duration::from_secs(60)).unwrap();
    assert_eq!(st.state, JobState::Done, "{:?}", st.error);
    let mut v: Vec<(String, Vec<u8>)> = std::fs::read_dir(&out).unwrap().map(|f| f.unwrap()).map(|f| (f.file_name().to_string_lossy().into_owned(), std::fs::read(f.path()).unwrap())).collect();
    v.sort();
    assert!(!v.is_empty() && v.iter().all(|f| !f.1.is_empty()));
    v
}
#[test]
fn exports_know_nothing_of_it() {
    let dir = std::env::temp_dir().join(format!("pn-offset-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let e = engine(&dir);
    let sound = || ExportSettings { kind: Kind::AudioOnly, audio: AudioCodec::Pcm24, ..Default::default() };
    let loud = || ExportSettings { loudness_lufs: Some(-20.0), ..sound() };
    let pictures = || ExportSettings { kind: Kind::ImageSequence, image_format: ImageFormat::Png8, width: 64, height: 36, ..Default::default() };
    let all = |e: &Engine| (render(e, &dir, "a.wav", sound()), render(e, &dir, "b.wav", loud()), render(e, &dir, "c.png", pictures()));
    let plain = all(&e);
    assert!(plain.0[0].1.len() > 48000 * 4 * 6 && plain.2.len() == 100, "{} {}", plain.0[0].1.len(), plain.2.len());
    for ms in [500.0, -500.0, 37.0] {
        e.sound.set_offsets(offset(ms));
        // also while it is in use
        e.playback.seek(Time::ZERO, false);
        e.playback.play(1.0);
        let now = all(&e);
        assert_eq!(e.sound.sync()["monitoring_offset_ms"], ms);
        e.playback.pause();
        assert!(now.0 == plain.0, "{ms}: the sound is another one");
        assert!(now.1 == plain.1, "{ms}: the loudness-normalised sound is another one");
        assert!(now.2 == plain.2, "{ms}: the pictures are others");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
/// The position of the playhead, and with it the picture, waits for sound that comes late.
#[test]
fn the_playhead_waits_for_the_sound() {
    let dir = std::env::temp_dir().join(format!("pn-offset-play-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let e = engine(&dir);
    e.sound.set_offsets(offset(400.0));
    e.playback.seek(Time::SECOND, false);
    let t0 = Instant::now();
    e.playback.play(1.0);
    while t0.elapsed() < Duration::from_millis(380) {
        let t = e.playback.position();
        assert!(t0.elapsed() >= Duration::from_millis(400) || (t - Time::SECOND).abs() < Time::from_secs(0.005), "{} after {:?}", t.secs(), t0.elapsed());
        std::thread::sleep(Duration::from_millis(5));
    }
    while e.playback.position() < Time::from_secs(1.2) {
        assert!(t0.elapsed() < Duration::from_secs(10), "it does not move");
        std::thread::sleep(Duration::from_millis(5));
    }
    // another one while it plays: it goes on from where it is
    let t = e.playback.position();
    e.sound.set_offsets(offset(-200.0));
    let mut last = e.playback.position();
    assert!((last - t).abs() < Time::from_secs(0.3), "{} {}", t.secs(), last.secs());
    let t1 = Instant::now();
    while last < Time::from_secs(1.6) {
        let now = e.playback.position();
        assert!(now + Time::from_secs(0.002) >= last, "it never goes back: {} {}", last.secs(), now.secs());
        last = now;
        assert!(t1.elapsed() < Duration::from_secs(10), "it does not move");
        std::thread::sleep(Duration::from_millis(3));
    }
    // a pause that comes at the same time as a new offset stays a pause
    for k in 0..20 {
        e.playback.play(1.0);
        std::thread::sleep(Duration::from_millis(20));
        let s = e.sound.clone();
        let h = std::thread::spawn(move || s.set_offsets(offset(if k % 2 == 0 { 120.0 } else { 0.0 })));
        e.playback.pause();
        h.join().unwrap();
        std::thread::sleep(Duration::from_millis(10));
        assert!(!e.sound.player().unwrap().is_playing(), "{k}: it plays although it is paused");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
