//! out-audio-only: the mix, one track or one bus as WAV, AIFF, M4A (AAC, Apple Lossless), FLAC, MP3: what is in
//! the file, read by another program, is what the mixer makes, to the sample in length and to the bit depth in level; its tags are there. Only
//! encoders in software.
use pn_base::*;
use pn_engine::Engine;
use pn_engine::export::{ExportSettings, Kind, Streams, alone};
use pn_media::{AudioCodec, SoundFormat};
use pn_model::*;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

const SR: u32 = 48000;
fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-sound-exports-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn noise(seed: u32, n: usize, level: f32) -> Vec<f32> {
    let mut s = seed;
    // (band limited, so that a lossy codec keeps it)
    let (mut a, mut b) = (0f32, 0f32);
    (0..n * 2)
        .map(|i| {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let x = ((s >> 8) as f32 / (1 << 24) as f32 - 0.5) * level;
            let v = if i % 2 == 0 { &mut a } else { &mut b };
            *v += 0.2 * (x - *v);
            *v
        })
        .collect()
}
/// Voice (A1, three seconds in the middle), music (A2, ducks under the voice) and a pad (A3) that goes to a bus with a compressor that listens to
/// the voice. The main output is turned down, so that it is seen when it takes part.
struct Kit {
    e: Arc<Engine>,
    d: PathBuf,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.d);
    }
}
const VOICE: Id = 20;
const MUSIC: Id = 21;
const PAD: Id = 22;
const BUS: Id = 60;
fn kit(name: &str) -> Kit {
    let d = dir(name);
    let mut p = Project { next_id: 1000, ..Default::default() };
    let t = |id: Id, media: Id, at: i64, dur: i64| {
        let c = Clip { id: id + 100, media, start: Time::SECOND * at, dur: Time::SECOND * dur, ..Default::default() };
        Track { id, kind: TrackKind::Audio, clips: vec![Arc::new(c)], ..Default::default() }
    };
    for (id, seed, level) in [(7, 11, 0.8), (8, 12, 0.6), (9, 13, 0.5)] {
        let f = d.join(format!("in{id}.wav"));
        pn_audio::offline::write_wav(&f, SR, 2, 32, &noise(seed, SR as usize * 6, level)).unwrap();
        let audio = vec![AudioStream { codec: "pcm".into(), channels: 2, sample_rate: SR, layout: "stereo".into(), duration: Time::SECOND * 6, ..Default::default() }];
        p.add_media(MediaItem { id, name: format!("in{id}.wav"), path: f.to_string_lossy().into(), info: MediaInfo { duration: Time::SECOND * 6, audio, ..Default::default() }, ..Default::default() });
    }
    let sc = schemas::track_audio();
    let (voice, mut music, mut pad) = (t(VOICE, 7, 2, 2), t(MUSIC, 8, 0, 6), t(PAD, 9, 0, 6));
    for (k, v) in [("duck_on", 1.0), ("duck_amount", 12.0), ("duck_threshold", -60.0), ("duck_attack", 10.0), ("duck_release", 50.0), ("pan", -30.0)] {
        music.audio.set_f(sc, k, v).unwrap();
    }
    duck::set_source(&mut music.audio, Some(VOICE));
    pad.feed.out = BUS;
    let mut bus = Bus { id: BUS, name: "Band".into(), ..Default::default() };
    for (k, v) in [("comp_on", 1.0), ("comp_threshold", -50.0), ("comp_ratio", 8.0), ("comp_attack", 5.0), ("volume", -3.0)] {
        bus.audio.set_f(sc, k, v).unwrap();
    }
    duck::set_named(&mut bus.audio, duck::COMP_KEY, Some(VOICE));
    let mut q = Sequence { name: "T".into(), rate: FrameRate::new(25, 1), width: 64, height: 36, audio: vec![Arc::new(voice), Arc::new(music), Arc::new(pad)], buses: vec![Arc::new(bus)], ..Default::default() };
    q.master.set_f(sc, "volume", -6.0).unwrap();
    p.active_sequence = p.add_sequence(q);
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    Kit { e, d }
}
impl Kit {
    fn set(&self, f: SoundFormat, audio: AudioCodec) -> ExportSettings {
        ExportSettings { kind: Kind::AudioOnly, audio_file: f, audio, sample_rate: SR, audio_bitrate_kbps: 256, ..Default::default() }
    }
    fn render(&self, name: &str, s: ExportSettings, frames: Option<(i64, i64)>) -> PathBuf {
        let f = self.d.join(format!("{name}.{}", s.audio_file.ext()));
        let r = FrameRate::new(25, 1);
        let id = self.e.exporter.add(0, f.to_str().unwrap(), s, frames.map(|x| (r.from_frame(x.0), r.from_frame(x.1)))).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        let st = self.e.exporter.wait(id, Duration::from_secs(120)).unwrap();
        assert_eq!(st.state, JobState::Done, "{name}: {}", st.error);
        f
    }
    /// A job like this does not end well, and leaves nothing.
    fn fails(&self, f: &Path, s: ExportSettings) -> bool {
        let bad = match self.e.exporter.add(0, f.to_str().unwrap(), s, None) {
            Ok(id) => self.e.exporter.wait(id, Duration::from_secs(60)).unwrap().state == JobState::Failed,
            Err(_) => true,
        };
        bad && !f.exists()
    }
    /// What the mixer makes of a timeline that was changed by hand.
    fn mix(&self, frames: (i64, i64), rate: u32, f: impl FnOnce(&mut Sequence)) -> Vec<f32> {
        let mut p = Project::clone(&self.e.doc.snapshot());
        let mut q = Sequence::clone(p.active().unwrap());
        f(&mut q);
        let q = Arc::new(q);
        p.sequences.insert(q.id, q.clone());
        let r = FrameRate::new(25, 1);
        let (a, b) = (r.from_frame(frames.0).to_scale(rate as i64), r.from_frame(frames.1).to_scale(rate as i64));
        let mut x = vec![0f32; (b - a) as usize * 2];
        pn_audio::OfflineMix::new(&Arc::new(p), &q, rate, self.e.sound.assets.clone()).render(a, &mut x).unwrap();
        x
    }
}
fn plain(q: &mut Sequence) {
    q.master = Default::default();
}
/// The sound of a file as another program reads it: (rate, channels, samples).
fn read(f: &Path) -> (u32, usize, Vec<f32>) {
    let o = Command::new("ffprobe").args(["-v", "error", "-select_streams", "a:0", "-show_entries", "stream=sample_rate,channels", "-of", "csv=p=0"]).arg(f).output().expect("ffprobe");
    let t = String::from_utf8_lossy(&o.stdout).trim().to_string();
    let (r, c) = t.split_once(',').unwrap_or_else(|| panic!("{}: {t} {}", f.display(), String::from_utf8_lossy(&o.stderr)));
    let o = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(f).args(["-map", "0:a:0", "-f", "f32le", "-"]).output().expect("ffmpeg");
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    (r.parse().unwrap(), c.trim_end_matches(',').parse().unwrap(), o.stdout.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect())
}
/// Frames that are sound, without what the codec needs before and behind it, as the system reads the file.
fn valid(f: &Path) -> i64 {
    let o = Command::new("afinfo").arg(f).output().expect("afinfo");
    let t = String::from_utf8_lossy(&o.stdout).to_string();
    let n = |l: &str, before: &str| l.split(before).next().and_then(|x| x.split_whitespace().last()).and_then(|x| x.parse().ok());
    let l = t.lines().find(|l| l.contains("valid frames"));
    l.and_then(|l| n(l, " valid frames")).or_else(|| t.lines().find(|l| l.contains("audio packets")).and(None)).unwrap_or_else(|| panic!("{}: {t}", f.display()))
}
fn db(x: f64) -> f64 {
    20.0 * x.max(1e-12).log10()
}
fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| *v as f64 * *v as f64).sum::<f64>() / x.len().max(1) as f64).sqrt()
}
/// Level of the difference against that of the sound, dB.
fn null(x: &[f32], y: &[f32]) -> f64 {
    let d: Vec<f32> = x.iter().zip(y).map(|(a, b)| a - b).collect();
    db(rms(&d) / rms(y))
}
fn tags(f: &Path) -> std::collections::BTreeMap<String, String> {
    let o = Command::new("ffprobe").args(["-v", "error", "-show_entries", "format_tags:stream_tags", "-of", "json"]).arg(f).output().expect("ffprobe");
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    let sets = [&v["format"]["tags"], &v["streams"][0]["tags"]];
    sets.iter().filter_map(|t| t.as_object()).flatten().map(|(k, v)| (k.to_lowercase(), v.as_str().unwrap_or("").to_string())).collect()
}
/// A time lapse among clips of sound: a clip with the pitch kept that is faster than can be followed is silent in the file, for exactly its length; the
/// job ends well, and everything else is in the file as it is without that clip.
#[test]
fn the_fastest_clips_leave_a_whole_file() {
    let k = kit("fast");
    // struck four times a second, 200 s: what took the mixer with it
    let n = SR as usize * 200;
    let x: Vec<f32> = noise(21, n, 0.8).iter().enumerate().map(|(i, v)| if i / 2 % 12000 < 1200 { *v } else { v * 0.1 }).collect();
    let f = k.d.join("long.wav");
    pn_audio::offline::write_wav(&f, SR, 2, 32, &x).unwrap();
    let audio = vec![AudioStream { codec: "pcm".into(), channels: 2, sample_rate: SR, layout: "stereo".into(), duration: Time::SECOND * 200, ..Default::default() }];
    let m = MediaItem { id: 10, name: "long.wav".into(), path: f.to_string_lossy().into(), info: MediaInfo { duration: Time::SECOND * 200, audio, ..Default::default() }, ..Default::default() };
    let fast = |speed: f64, from: i64, secs: i64, id: Id| Arc::new(Clip { id, media: 10, start: Time::SECOND * from, dur: Time::SECOND * secs, speed, preserve_pitch: true, ..Default::default() });
    // without it first (the tracks of the kit stay: they would cover it up, so they are muted but for one second)
    let only = |v: Vec<ClipRef>| {
        k.e.doc
            .edit("clips", "", |p| {
                if !p.media.contains_key(&10) {
                    p.add_media(m.clone());
                }
                let id = p.active_sequence;
                let q = p.seq_mut(id)?;
                q.audio = vec![Arc::new(Track { id: 40, kind: TrackKind::Audio, clips: v, ..Default::default() })];
                q.buses.clear();
                q.master = Default::default();
                Ok(())
            })
            .unwrap()
    };
    let plain = |at: i64, id: Id| Arc::new(Clip { id, media: 7, start: Time::SECOND * at, dur: Time::SECOND, src_in: Time::SECOND, ..Default::default() });
    only(vec![plain(0, 141), plain(3, 142)]);
    let (_, _, want) = read(&k.render("without", k.set(SoundFormat::Wav, AudioCodec::Pcm32f), Some((0, 100))));
    for speed in [20.0, 40.0, 100.0] {
        only(vec![plain(0, 141), fast(speed, 1, 2, 143), plain(3, 142)]);
        let (r, c, y) = read(&k.render(&format!("fast{speed}"), k.set(SoundFormat::Wav, AudioCodec::Pcm32f), Some((0, 100))));
        assert_eq!((r, c, y.len(), want.len()), (SR, 2, SR as usize * 8, SR as usize * 8), "{speed}");
        // (at its two ends its neighbours are faded out and in over the edge and not in front of it, in 3 ms)
        let edge = |i: usize| [1, 3].iter().any(|s| (i / 2).abs_diff(SR as usize * s) < 144);
        let d = want.iter().zip(&y).enumerate().filter(|x| !edge(x.0)).map(|(_, (a, b))| (a - b).abs()).fold(0f32, f32::max);
        assert!(d <= 1e-6, "{speed}: {d}");
        let step = |v: &[f32]| v.windows(3).map(|w| (w[2] - w[0]).abs()).fold(0f32, f32::max);
        assert!(step(&y) <= 1.5 * step(&want), "{speed}: a click of {} among {}", step(&y), step(&want));
        assert!(rms(&y[..SR as usize * 2]) > 0.01 && rms(&y[SR as usize * 6..SR as usize * 8]) > 0.01);
    }
    // the same clip slower than that is heard
    only(vec![plain(0, 141), fast(8.0, 1, 2, 143), plain(3, 142)]);
    let (_, _, y) = read(&k.render("slower", k.set(SoundFormat::Wav, AudioCodec::Pcm32f), Some((0, 100))));
    assert!(rms(&y[SR as usize * 2 + 9600..SR as usize * 6 - 9600]) > 0.005);
}
/// aud-au-host: a project that came from a Mac with a plug-in that is not here: the render is refused with its name and leaves no file, whatever the plug-in
/// is on; switched off it is not in the way, and the file is the mix without it. The project keeps the effect as it came.
#[test]
fn a_plug_in_that_is_not_here_stops_a_render() {
    let k = kit("missing");
    let plain_mix = k.mix((0, 50), SR, |_| ());
    for place in ["clip", "track", "bus", "main"] {
        let before = k.e.doc.snapshot();
        let put = |off: bool| {
            let mut e = Effect::new(900, "au:aufx:zzzz:none");
            e.enabled = !off;
            e.params.set_text("state", "AAAA");
            k.e.doc
                .edit("fx", "", |p| {
                    let id = p.active_sequence;
                    let q = p.seq_mut(id)?;
                    match place {
                        "clip" => Arc::make_mut(&mut Arc::make_mut(&mut q.audio[0]).clips[0]).afx = vec![e.clone()],
                        "track" => Arc::make_mut(&mut q.audio[1]).afx = vec![e.clone()],
                        "bus" => q.bus_mut(BUS).unwrap().afx = vec![e.clone()],
                        _ => q.master_fx = vec![e.clone()],
                    }
                    Ok(())
                })
                .unwrap()
        };
        put(false);
        let f = k.d.join(format!("missing-{place}.wav"));
        let id = k.e.exporter.add(0, f.to_str().unwrap(), k.set(SoundFormat::Wav, AudioCodec::Pcm32f), None);
        let said = match id {
            Ok(id) => {
                let st = k.e.exporter.wait(id, Duration::from_secs(60)).unwrap();
                assert_eq!(st.state, JobState::Failed, "{place}");
                st.error
            }
            Err(e) => format!("{e:#}"),
        };
        assert!(said.contains("zzzz") && said.contains("not installed") && !f.exists(), "{place}: {said}");
        put(true);
        let (_, _, y) = read(&k.render(&format!("off-{place}"), k.set(SoundFormat::Wav, AudioCodec::Pcm32f), Some((0, 50))));
        let d = plain_mix.iter().zip(&y).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
        assert!(y.len() == plain_mix.len() && d == 0.0, "{place}: {d}");
        // out of the file and into it again
        let p: Project = serde_json::from_slice(&serde_json::to_vec(&*k.e.doc.snapshot()).unwrap()).unwrap();
        let all: Vec<String> = serde_json::to_string(&p).unwrap().match_indices("au:aufx:zzzz:none").map(|m| m.1.to_string()).collect();
        assert_eq!(all.len(), 1, "{place}");
        k.e.doc.reset(Project::clone(&before));
    }
}
/// Every format holds the mix: its length to the sample, its samples to its depth (or as near as the codec comes).
#[test]
fn every_format_holds_the_mix() {
    use AudioCodec::*;
    use SoundFormat::*;
    let k = kit("formats");
    // frames 7 to 131: not a round number of anything
    let frames = (7, 131);
    for (f, c, most) in [
        (Wav, Pcm16, 2.0 / 32768.0),
        (Wav, Pcm24, 1.0 / 8_388_608.0),
        (Wav, Pcm32f, 0.0),
        (Aiff, Pcm16, 2.0 / 32768.0),
        (Aiff, Pcm24, 1.0 / 8_388_608.0),
        (Aiff, Pcm32f, 0.0),
        (M4a, Alac, 1.0 / 8_388_608.0),
        (Flac, Pcm16, 2.0 / 32768.0),
        (Flac, Pcm24, 1.0 / 8_388_608.0),
        (M4a, Aac, f32::MAX),
        (Mp3, Aac, f32::MAX),
    ] {
        for (rate, ch) in [(48000u32, 2u32), (44100, 1), (96000, 2)] {
            if c == Aac && rate > 48000 {
                continue;
            }
            let name = format!("{f:?} {c:?} {rate} {ch}");
            let s = ExportSettings { sample_rate: rate, audio_channels: ch, ..k.set(f, c) };
            let out = k.render("mix", s, Some(frames));
            let (r, n, mut x) = read(&out);
            assert_eq!((r, n), (rate, ch as usize), "{name}");
            let mut want = k.mix(frames, rate, |_| {});
            if ch == 1 {
                want = want.chunks_exact(2).map(|f| (f[0] + f[1]) * 0.5).collect();
            }
            if f == M4a && c == Aac {
                // (the last packet is whole: what is sound in it is written beside it)
                assert!(x.len() >= want.len() && x.len() < want.len() + 1024 * n, "{name}: {} {}", x.len(), want.len());
                assert_eq!(valid(&out) as usize * n, want.len(), "{name}: length");
                x.truncate(want.len());
            }
            assert_eq!(x.len(), want.len(), "{name}: length");
            assert!(rms(&want) > 0.01);
            if c == Aac {
                // noise is the hardest there is for it; it stands where it belongs to the sample
                let at = null(&x, &want);
                assert!(at < -12.0, "{name}: {at}");
                if f == Mp3 {
                    // (the system reads the same length)
                    assert_eq!(valid(&out) as usize * n, want.len(), "{name}: length");
                }
                for k in [1usize, 2] {
                    assert!(null(&x[k * n..], &want) > at + 1.0 && null(&x, &want[k * n..]) > at + 1.0, "{name}: {at} at its place");
                }
                assert!((db(rms(&x)) - db(rms(&want))).abs() < if f == Mp3 { 0.35 } else { 0.2 }, "{name}: {} and {}", db(rms(&x)), db(rms(&want)));
            } else {
                let worst = x.iter().zip(&want).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
                assert!(worst <= most + 1e-9, "{name}: {worst}");
            }
            // the bit rate of AAC, the estimate, and no file beside it
            let bytes = std::fs::metadata(&out).unwrap().len() as f64;
            let seq = k.e.doc.snapshot().active().unwrap().clone();
            let est = ExportSettings { sample_rate: rate, audio_channels: ch, ..k.set(f, c) }.estimate(&seq, 124.0 / 25.0) as f64;
            let (lo, hi) = if matches!(f, Flac) || c == Alac { (0.3, 2.0) } else { (0.85, 1.15) };
            assert!((lo..hi).contains(&(bytes / est)) || c == Aac && ch == 1, "{name}: {bytes} bytes, estimated {est}");
            std::fs::remove_file(&out).unwrap();
        }
    }
    // what MP3 has no room for is said before anything is written
    let seq = k.e.doc.snapshot().active().unwrap().clone();
    for (set, why) in [(ExportSettings { sample_rate: 96000, ..k.set(Mp3, Aac) }, "44100, 48000, 32000"), (ExportSettings { audio_bitrate_kbps: 300, ..k.set(Mp3, Aac) }, "224, 256, 320")] {
        let bad = set.problems(&seq, "mp3");
        assert!(bad.iter().any(|m| m.contains(why)), "{bad:?}");
        assert!(k.fails(&k.d.join("no.mp3"), set));
    }
}
/// One track or one bus alone is what it is in the mix, without the main output: with what it ducks under, its sidechain, its pan, its bus.
#[test]
fn one_track_or_bus_alone() {
    let k = kit("alone");
    let all = (0, 150);
    let get = |of: &str| {
        let s = ExportSettings { audio_of: of.into(), ..k.set(SoundFormat::Wav, AudioCodec::Pcm32f) };
        let f = k.render("one", s, None);
        let x = read(&f).2;
        std::fs::remove_file(f).unwrap();
        x
    };
    let (voice, music, pad, bus) = (get("track:20"), get("track:21"), get("track:22"), get("bus:60"));
    assert!([&voice, &music, &pad, &bus].iter().all(|x| x.len() == 6 * SR as usize * 2 && rms(x) > 1e-3));
    // together they are the mix of a neutral main output
    let mix = k.mix(all, SR, plain);
    let sum: Vec<f32> = (0..mix.len()).map(|i| voice[i] + music[i] + pad[i]).collect();
    assert!(null(&sum, &mix) < -100.0, "{}", null(&sum, &mix));
    // the bus is what goes to it, and only that
    assert!(null(&bus, &pad) < -120.0, "{}", null(&bus, &pad));
    // nothing of the others is heard
    let alone = k.mix(all, SR, |q| {
        plain(q);
        q.audio.retain(|t| t.id == VOICE);
    });
    assert!(null(&voice, &alone) < -110.0, "{}", null(&voice, &alone));
    // while the voice speaks the music is 12 dB lower, and the pad is pressed by its sidechain
    let part = |x: &[f32], a: f64, b: f64| rms(&x[(a * SR as f64) as usize * 2..(b * SR as f64) as usize * 2]);
    assert!((db(part(&music, 2.5, 3.5) / part(&music, 0.5, 1.5)) + 12.0).abs() < 0.6, "{}", db(part(&music, 2.5, 3.5) / part(&music, 0.5, 1.5)));
    assert!(db(part(&bus, 2.5, 3.5) / part(&bus, 0.5, 1.5)) < -6.0, "{}", db(part(&bus, 2.5, 3.5) / part(&bus, 0.5, 1.5)));
    // a muted track that is asked for is heard, and one that is soloed elsewhere too
    k.e.doc.edit("mute", "", |p| { let s = p.active_sequence; p.track_mut(s, MUSIC)?.muted = true; p.track_mut(s, VOICE)?.solo = true; Ok(()) }).unwrap();
    assert!(null(&get("track:21"), &music) < -110.0);
    // normalised by itself when a loudness is asked for
    let s = ExportSettings { audio_of: "track:20".into(), loudness_lufs: Some(-23.0), ..k.set(SoundFormat::Flac, AudioCodec::Pcm24) };
    let f = k.render("loud", s, Some((55, 95)));
    let m = pn_audio::analysis::measure::measure(&read(&f).2, SR);
    assert!((m.loudness.integrated + 23.0).abs() < 0.3, "{}", m.loudness.integrated);
    // what is not there is refused with what it is
    let seq = k.e.doc.snapshot().active().unwrap().clone();
    for of in ["track:99", "bus:99", "track:60", "bus:20", "A1", "track:", "x"] {
        let s = ExportSettings { audio_of: of.into(), ..k.set(SoundFormat::Wav, AudioCodec::Pcm24) };
        assert!(s.problems(&seq, "wav").iter().any(|m| m.contains(of) && m.contains("is not an audio track or a bus")), "{of}: {:?}", s.problems(&seq, "wav"));
        let f = k.d.join("no.wav");
        assert!(k.fails(&f, s), "{of}");
    }
    let s = ExportSettings { audio_of: "track:20".into(), audio_tracks: Streams::Tracks, ..k.set(SoundFormat::Wav, AudioCodec::Pcm24) };
    assert!(s.problems(&seq, "wav").iter().any(|m| m.contains("audio_tracks")), "{:?}", s.problems(&seq, "wav"));
    let s = ExportSettings { audio_of: "track:20".into(), ..Default::default() };
    assert!(s.problems(&seq, "mov").iter().any(|m| m.contains("audio only")), "{:?}", s.problems(&seq, "mov"));
    assert_eq!(alone::label(&seq, "bus:60").unwrap(), "B1");
}
/// Stems duck and listen as they do in the mix; they are in every format.
#[test]
fn stems_listen_to_each_other() {
    let k = kit("stems");
    let s = ExportSettings { audio_tracks: Streams::MainAndTracks, ..k.set(SoundFormat::Flac, AudioCodec::Pcm24) };
    let f = k.render("stems", s, None);
    let stems: Vec<Vec<f32>> = ["A1", "A2", "A3"].iter().map(|n| read(&f.with_file_name(format!("stems - {n}.flac"))).2).collect();
    let mix = k.mix((0, 150), SR, plain);
    let sum: Vec<f32> = (0..mix.len()).map(|i| stems.iter().map(|x| x[i]).sum()).collect();
    assert!(null(&sum, &mix) < -100.0, "{}", null(&sum, &mix));
    let whole = k.mix((0, 150), SR, |_| {});
    assert!(null(&read(&f).2, &whole) < -110.0);
}
/// Title, artist and the rest, and a cover, are read back from every kind of file.
#[test]
fn tags_are_read_back() {
    use AudioCodec::*;
    use SoundFormat::*;
    let k = kit("tags");
    let cover = k.d.join("cover.png");
    let img = pn_media::Image { w: 32, h: 32, px: vec![[0.2, 0.5, 0.8, 1.0]; 1024], ..Default::default() };
    pn_media::save_image(&cover, &img, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let all = [("title", "Ein Lied 夜"), ("artist", "Somebody"), ("album", "Nothing"), ("genre", "Test"), ("date", "2026-11-27"), ("comment", "two\nlines"), ("copyright", "nobody")];
    for (f, c) in [(Wav, Pcm24), (Aiff, Pcm16), (M4a, Aac), (M4a, Alac), (Flac, Pcm16)] {
        let metadata = all.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let s = ExportSettings { metadata, cover: cover.to_string_lossy().into(), ..k.set(f, c) };
        let out = k.render("tags", s, Some((0, 25)));
        let t = tags(&out);
        for (key, v) in all {
            let got = t.get(key).or_else(|| t.get(if key == "date" { "year" } else { key }));
            assert_eq!(got.map(|s| s.as_str()), Some(v), "{f:?} {c:?} {key}: {t:?}");
        }
        // in the chunks of its own kind too (readers that know no ID3), in a file whose sizes are right
        let b = std::fs::read(&out).unwrap();
        let four = |at: usize| -> [u8; 4] { b[at..at + 4].try_into().unwrap() };
        if matches!(f, Wav | Aiff) {
            let n = if f == Wav { u32::from_le_bytes(four(4)) } else { u32::from_be_bytes(four(4)) };
            assert_eq!(n as usize + 8, b.len(), "{f:?}: the size that it says");
            for (id, v) in if f == Wav { [(b"INAM", "Ein Lied 夜"), (b"IART", "Somebody")] } else { [(b"NAME", "Ein Lied 夜"), (b"AUTH", "Somebody")] } {
                let at = b.windows(4).position(|w| w == id).unwrap_or_else(|| panic!("{f:?}: no {}", String::from_utf8_lossy(id)));
                assert_eq!(&b[at + 8..at + 8 + v.len()], v.as_bytes(), "{f:?}");
            }
        }
        // the cover is a picture of the file
        let o = Command::new("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=codec_name,width", "-of", "csv=p=0"]).arg(&out).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "png,32", "{f:?} {c:?}");
        // with them the sound is the same as without
        let x = read(&out).2;
        assert_eq!(if c == Aac { valid(&out) as usize * 2 } else { x.len() }, SR as usize * 2, "{f:?}");
        std::fs::remove_file(&out).unwrap();
    }
}
/// What a format does not hold is refused with what it does, before anything is written.
#[test]
fn what_a_file_does_not_hold_is_refused() {
    use AudioCodec::*;
    use SoundFormat::*;
    let k = kit("refuse");
    let seq = k.e.doc.snapshot().active().unwrap().clone();
    for (f, c, rate, ext, why) in [
        (Wav, Alac, SR, "wav", "WAV files hold PCM"),
        (Aiff, Alac, SR, "aiff", "AIFF files hold PCM"),
        (M4a, Pcm24, SR, "m4a", "M4A files hold AAC or Apple Lossless"),
        (Flac, Pcm32f, SR, "flac", "FLAC files hold 16 or 24 bit"),
        (Flac, None, SR, "flac", "FLAC files hold 16 or 24 bit"),
        (M4a, Aac, 96000, "m4a", "96000"),
        (Flac, Pcm24, SR, "wav", "FLAC files need a .flac file, not .wav"),
        (Wav, Pcm24, SR, "flac", "WAV files need a .wav file, not .flac"),
        (M4a, Aac, SR, "mp4", "M4A files need a .m4a file"),
        (Wav, Pcm24, SR, "ogg", "WAV files need a .wav file"),
    ] {
        let s = ExportSettings { sample_rate: rate, ..k.set(f, c) };
        let bad = s.problems(&seq, ext);
        assert!(bad.iter().any(|m| m.contains(why)), "{f:?} {c:?} {rate} .{ext}: {bad:?}");
        let out = k.d.join(format!("no.{ext}"));
        assert!(k.fails(&out, s), "{f:?} {c:?}");
    }
    // cancelled, nothing is left
    let long = k.d.join("long.flac");
    k.e.doc.edit("long", "", |p| { let s = p.active_sequence; for t in &mut p.seq_mut(s)?.audio { let t = Arc::make_mut(t); Arc::make_mut(&mut t.clips[0]).dur = Time::SECOND * 4000 } Ok(()) }).unwrap();
    let id = k.e.exporter.add(0, long.to_str().unwrap(), k.set(Flac, Pcm24), Option::None).unwrap();
    while k.e.exporter.status(id).is_none_or(|s| s.frames_done == 0) {
        std::thread::sleep(Duration::from_millis(2));
    }
    k.e.exporter.cancel(id);
    assert_eq!(k.e.exporter.wait(id, Duration::from_secs(20)).unwrap().state, JobState::Cancelled);
    let left: Vec<String> = std::fs::read_dir(&k.d).unwrap().map(|f| f.unwrap().file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with("in")).collect();
    assert!(left.is_empty(), "{left:?}");
}
/// Jobs and presets from before there were other kinds of sound files keep the codec of movies, and their WAV file was PCM of 24 bit: it is one still,
/// and is told as one. Another codec, and another kind of file, is taken at its word.
#[test]
fn a_wav_job_of_before_is_what_it_was() {
    let s = schemas::job();
    let mut p = ParamSet::default();
    p.set_json(s, "kind", &serde_json::json!("audio_only"), None).unwrap();
    let set = ExportSettings::from_params(&p).unwrap();
    assert_eq!((set.audio, set.audio_file, alone::codec(&set)), (AudioCodec::Aac, SoundFormat::Wav, AudioCodec::Pcm24));
    assert_eq!(alone::wrong(&set, "wav"), Vec::<String>::new());
    let k = kit("before");
    let seq = k.e.doc.snapshot().active().unwrap().clone();
    let told = set.summary(&seq, "rec709");
    assert!(told.contains("24") && !told.contains("AAC"), "{told}");
    let b = std::fs::read(k.render("a", set.clone(), None)).unwrap();
    let fmt = b.windows(4).position(|w| w == b"fmt ").unwrap() + 8;
    assert_eq!(u16::from_le_bytes([b[fmt + 14], b[fmt + 15]]), 24, "bits of a sample");
    let guess = set.estimate(&seq, seq.duration().secs());
    assert!((guess as f64 / b.len() as f64 - 1.0).abs() < 0.02, "{guess} of {}", b.len());
    for (file, codec, word) in [(SoundFormat::Wav, AudioCodec::Alac, "WAV files hold PCM"), (SoundFormat::Aiff, AudioCodec::Aac, "AIFF files hold PCM"), (SoundFormat::Wav, AudioCodec::None, "WAV files hold PCM")] {
        let x = ExportSettings { audio_file: file, audio: codec, ..set.clone() };
        assert!(alone::wrong(&x, file.ext()).iter().any(|e| e.contains(word)), "{file:?} {codec:?}");
    }
}
/// aud-surround: a main output of 5.1 and 7.1 is written as a WAV that says which loudspeaker each channel is for, to the bit what the mixer makes of it, as
/// another program reads it; what cannot be written says what can.
#[test]
fn more_than_two_channels_are_written_as_a_wav() {
    use AudioCodec::*;
    use SoundFormat::*;
    let k = kit("beds");
    let frames = (7, 131);
    let seq = || k.e.doc.snapshot().active().unwrap().clone();
    let set = |k: &Kit, f: ChannelFormat| {
        k.e.doc.edit("format", "", |p| {
            let id = p.active_sequence;
            let q = p.seq_mut(id)?;
            q.main_format = f;
            let s = schemas::track_audio();
            for (t, (pan, depth, div, lfe)) in [(0.0, -100.0, 0.0, -100.0), (60.0, 100.0, 100.0, -6.0), (-20.0, 20.0, 60.0, -100.0)].into_iter().enumerate() {
                let a = &mut Arc::make_mut(&mut q.audio[t]).audio;
                for (k, v) in [("pan", pan), ("pan_depth", depth), ("divergence", div), ("lfe", lfe)] {
                    a.set_f(s, k, v)?
                }
            }
            q.bus_mut(BUS).unwrap().audio.set_f(s, "pan_depth", 60.0)
        }).unwrap()
    };
    for (f, ch, layout) in [(ChannelFormat::Surround51, 6u32, "5.1(side)"), (ChannelFormat::Surround71, 8, "7.1")] {
        set(&k, f);
        let q = seq();
        let r = FrameRate::new(25, 1);
        let (a, b) = (r.from_frame(frames.0).to_scale(SR as i64), r.from_frame(frames.1).to_scale(SR as i64));
        let mut want = vec![0f32; (b - a) as usize * ch as usize];
        pn_audio::OfflineMix::new(&k.e.doc.snapshot(), &q, SR, k.e.sound.assets.clone()).render_bed(a, &mut want).unwrap();
        for c in 0..ch as usize {
            assert!(rms(&want.iter().skip(c).step_by(ch as usize).copied().collect::<Vec<_>>()) > 1e-3, "{f:?}: channel {c} is heard");
        }
        for (c, most) in [(Pcm24, 1.0 / 8_388_608.0), (Pcm32f, 0.0)] {
            let s = ExportSettings { audio_channels: ch, ..k.set(Wav, c) };
            assert_eq!(s.problems(&q, "wav"), Vec::<String>::new());
            let out = k.render("bed", s.clone(), Some(frames));
            let o = Command::new("ffprobe").args(["-v", "error", "-show_entries", "stream=channel_layout", "-of", "csv=p=0"]).arg(&out).output().unwrap();
            assert_eq!(String::from_utf8_lossy(&o.stdout).trim().trim_end_matches(','), layout);
            let (_, n, x) = read(&out);
            assert_eq!((n, x.len()), (ch as usize, want.len()));
            // (a WAV of 7.1 has the rear ones before those at the sides)
            let place = if ch == 8 { vec![0, 1, 2, 3, 6, 7, 4, 5] } else { (0..6).collect::<Vec<_>>() };
            for (fr, w) in x.chunks_exact(n).zip(want.chunks_exact(n)) {
                for (i, c) in place.iter().enumerate() {
                    assert!((fr[i] - w[*c]).abs() <= most + 1e-9);
                }
            }
            let est = s.estimate(&q, 124.0 / 25.0) as f64;
            let bytes = std::fs::metadata(&out).unwrap().len() as f64;
            assert!((0.95..1.05).contains(&(bytes / est)), "{bytes} and {est}");
            // settings survive the way through the queue
            let back = ExportSettings::from_params(&s.to_params("wav").unwrap()).unwrap();
            assert_eq!(back.audio_channels, ch);
            std::fs::remove_file(&out).unwrap();
        }
        // stereo of it is the stereo that is heard
        let out = k.render("stereo", k.set(Wav, Pcm32f), Some(frames));
        let (_, n, x) = read(&out);
        assert_eq!((n, &x), (2, &k.mix(frames, SR, |_| {})));
        std::fs::remove_file(&out).unwrap();
        // refused, with what would do
        for (s, ext, words) in [
            (ExportSettings { audio_channels: ch, ..k.set(Flac, Pcm24) }, "flac", "WAV"),
            (ExportSettings { audio_channels: ch, kind: Kind::Movie, ..k.set(Wav, Aac) }, "mov", "WAV"),
            (ExportSettings { audio_channels: if ch == 6 { 8 } else { 6 }, ..k.set(Wav, Pcm24) }, "wav", "track op=set"),
            (ExportSettings { audio_channels: ch, loudness_lufs: Some(-23.0), ..k.set(Wav, Pcm24) }, "wav", "loudness"),
        ] {
            let v = s.problems(&q, ext).join("\n");
            assert!(v.contains(words), "{v}");
            assert!(k.fails(&k.d.join(format!("no.{ext}")), s));
        }
    }
}
