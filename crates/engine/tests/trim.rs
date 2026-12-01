//! Parts of movies: every picture and every sample of sound is the one of the original. Read back with ffmpeg (an independent reader) and with
//! Pounce's own. Fixtures are made once with software encoders; without ffmpeg there is nothing to test.
use pn_base::*;
use pn_engine::carry::trim;
use std::path::{Path, PathBuf};
use std::process::Command;

fn dir() -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/trim");
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn ffmpeg(args: &[&str], out: &Path) -> Option<PathBuf> {
    static L: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _once = L.lock().unwrap_or_else(|e| e.into_inner());
    if out.exists() {
        return Some(out.into());
    }
    let tmp = out.with_file_name(format!("tmp-{}-{}", std::process::id(), out.file_name()?.to_string_lossy()));
    let ok = Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).args(["-threads", "4"]).arg(&tmp).status().ok()?.success();
    ok.then(|| std::fs::rename(&tmp, out).ok())??;
    Some(out.into())
}
/// Checksum of every picture, in order of time.
fn pictures(p: &Path) -> Vec<String> {
    let o = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(p).args(["-map", "0:v:0", "-fps_mode", "passthrough", "-f", "framemd5", "-"]).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).lines().filter(|l| !l.starts_with('#')).map(|l| l.rsplit(',').next().unwrap().trim().to_string()).collect()
}
fn sound(p: &Path) -> Vec<u8> {
    let o = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(p).args(["-map", "0:a:0", "-f", "s16le", "-"]).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    o.stdout
}
fn cut(src: &Path, name: &str, ranges: &[(Time, Time)]) -> (PathBuf, Time, Time) {
    let (from, to) = trim::plan(src, ranges).unwrap().expect("it can be cut");
    let out = dir().join(name);
    let _ = std::fs::remove_file(&out);
    let mut last = 0.0;
    trim::write(src, &out, (from, to), &mut |f| {
        last = f;
        Ok(())
    })
    .unwrap();
    assert!(last > 0.99);
    assert!(trim::write(src, &out, (from, to), &mut |_| Ok(())).is_err(), "never over something");
    (out, from, to)
}
const LAVFI: [&str; 4] = ["-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25,trim=end_frame=250"];
const TONE: [&str; 4] = ["-f", "lavfi", "-i", "aevalsrc='sin(2*PI*(200+40*t)*t)':s=48000:d=10"];

#[test]
fn long_groups_of_pictures() {
    let a = [&LAVFI[..], &TONE[..], &["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-g", "25", "-bf", "2", "-x264-params", "scenecut=0:open-gop=1", "-c:a", "aac", "-shortest"]].concat();
    let Some(src) = ffmpeg(&a, &dir().join("long.mp4")) else { return };
    let r = FrameRate::new(25, 1);
    let all = pictures(&src);
    assert_eq!(all.len(), 250);
    for (a, b) in [(60, 90), (0, 30), (100, 101), (77, 180), (130, 250)] {
        let (out, from, to) = cut(&src, &format!("long-{a}-{b}.mp4"), &[(r.from_frame(a), r.from_frame(b))]);
        let (f, t) = (r.to_frame_round(from), r.to_frame_round(to));
        assert_eq!((r.from_frame(f), r.from_frame(t)), (from, to), "whole frames");
        assert!(f <= a && f > a - 30 && t >= b && t < b + 30, "{a}..{b} became {f}..{t}");
        assert_eq!(pictures(&out), all[f as usize..t as usize], "{a}..{b} as {f}..{t}");
        // Pounce reads the same
        let i = pn_media::probe(&out).unwrap();
        assert_eq!(i.video[0].frames, t - f, "{:?}", i.video[0]);
        // sound at the same moments: a tone that rises tells where it is
        let (s, whole) = (sound(&out), sound(&src));
        let at = (from.to_scale(48000) * 2) as usize;
        // after a tenth of a second (the decoder's start), in the middle
        for k in [9600, 20000, 40000] {
            if k + 2000 < s.len() && at + k + 2000 < whole.len() {
                let v = |b: &[u8], i: usize| i16::from_le_bytes([b[i], b[i + 1]]) as f64;
                let err: f64 = (0..500).map(|n| (v(&s, k + n * 2) - v(&whole, at + k + n * 2)).abs()).sum::<f64>() / 500.0;
                assert!(err < 200.0, "{a}..{b}: sound is {err:.0} off at {k}");
            }
        }
        std::fs::remove_file(out).unwrap();
    }
}
#[test]
fn intra_pictures_pcm_and_timecode() {
    let a = [&LAVFI[..], &TONE[..], &["-c:v", "prores_ks", "-profile:v", "1", "-c:a", "pcm_s16le", "-timecode", "01:00:10:00", "-shortest"]].concat();
    let Some(src) = ffmpeg(&a, &dir().join("intra.mov")) else { return };
    let r = FrameRate::new(25, 1);
    let (all, whole) = (pictures(&src), sound(&src));
    let tc = pn_media::probe(&src).unwrap().start_tc.unwrap();
    assert_eq!(tc, (3600 + 10) * 25);
    let (out, from, to) = cut(&src, "intra-part.mov", &[(r.from_frame(100), r.from_frame(120)), (r.from_frame(140), r.from_frame(150))]);
    assert_eq!((from, to), (r.from_frame(100), r.from_frame(150)), "exactly what is used");
    assert_eq!(pictures(&out), all[100..150]);
    // the sound is that of the original, sample by sample
    let s = sound(&out);
    let at = 4 * 48000 * 2;
    assert_eq!(s.len(), 2 * 48000 * 2);
    assert!(s == whole[at..at + s.len()]);
    let i = pn_media::probe(&out).unwrap();
    assert_eq!((i.start_tc, i.video[0].frames, i.video[0].codec.clone()), (Some(tc + 100), 50, pn_media::probe(&src).unwrap().video[0].codec.clone()));
    assert_eq!(i.duration, r.from_frame(50));
    std::fs::remove_file(out).unwrap();
}
#[test]
fn ntsc_rates_and_sound_alone() {
    let a = ["-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30000/1001,trim=end_frame=200", "-c:v", "libx264", "-preset", "ultrafast", "-g", "10", "-pix_fmt", "yuv420p", "-timecode", "00:00:59;20"];
    if let Some(src) = ffmpeg(&a, &dir().join("ntsc.mov")) {
        let r = FrameRate::new(30000, 1001);
        let all = pictures(&src);
        let (out, from, to) = cut(&src, "ntsc-part.mov", &[(r.from_frame(95), r.from_frame(120))]);
        assert_eq!((r.to_frame_round(from), from), (90, r.from_frame(90)));
        assert_eq!(pictures(&out), all[90..r.to_frame_round(to) as usize]);
        let (x, y) = (pn_media::probe(&src).unwrap(), pn_media::probe(&out).unwrap());
        assert_eq!(y.start_tc, x.start_tc.map(|t| t + 90));
        assert_eq!((y.drop_frame, y.tc_rate), (x.drop_frame, x.tc_rate));
        std::fs::remove_file(out).unwrap();
    }
    let a = [&TONE[..], &["-c:a", "pcm_s16le"]].concat();
    if let Some(src) = ffmpeg(&a, &dir().join("sound.mov")) {
        let (out, from, to) = cut(&src, "sound-part.mov", &[(Time::SECOND * 3, Time::SECOND * 5)]);
        assert!(from <= Time::SECOND * 3 && to >= Time::SECOND * 5);
        let (s, whole) = (sound(&out), sound(&src));
        let at = (from.to_scale(48000) * 2) as usize;
        assert!(s.len() >= 2 * 48000 * 2 && s == whole[at..at + s.len()]);
        std::fs::remove_file(out).unwrap();
    }
}
/// What is hardly smaller, not a movie, in pieces or damaged is copied as a whole; stopping leaves nothing.
#[test]
fn whole_files_damage_and_stopping() {
    let a = [&LAVFI[..], &["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-g", "25"]].concat();
    let Some(src) = ffmpeg(&a, &dir().join("plain.mp4")) else { return };
    let r = FrameRate::new(25, 1);
    let want = [(r.from_frame(50), r.from_frame(60))];
    assert!(trim::plan(&src, &want).unwrap().is_some());
    assert_eq!(trim::plan(&src, &[(Time::ZERO, r.from_frame(249))]).unwrap(), None, "hardly smaller");
    assert_eq!(trim::plan(&src, &[]).unwrap(), None);
    assert_eq!(trim::plan(&dir().join("x.mkv"), &want).unwrap(), None);
    assert!(trim::plan(&dir().join("no such file.mp4"), &want).is_err());
    let b = [&LAVFI[..], &["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-movflags", "frag_keyframe+empty_moov"]].concat();
    if let Some(f) = ffmpeg(&b, &dir().join("fragments.mp4")) {
        assert_eq!(trim::plan(&f, &want).unwrap(), None, "in pieces");
    }
    let out = dir().join("stopped.mp4");
    let _ = std::fs::remove_file(&out);
    let part = trim::plan(&src, &want).unwrap().unwrap();
    assert!(trim::write(&src, &out, part, &mut |_| bail!("cancelled")).is_err());
    assert!(!out.exists());
    output::simulate_full(&dir().join("full"), Some(20_000));
    std::fs::create_dir_all(dir().join("full")).unwrap();
    assert!(trim::write(&src, &dir().join("full/x.mp4"), part, &mut |_| Ok(())).is_err());
    assert_eq!(std::fs::read_dir(dir().join("full")).unwrap().count(), 0);
    output::simulate_full(&dir().join("full"), None);
    // damaged tables: refused or copied whole, never a panic, never an endless loop
    let good = std::fs::read(&src).unwrap();
    let moov = good.windows(4).position(|w| w == b"moov").unwrap();
    let bad = dir().join("damaged.mp4");
    let mut x = 7u64;
    for _ in 0..400 {
        let mut b = good.clone();
        for _ in 0..3 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let at = moov + (x >> 20) as usize % (b.len() - moov).min(6000);
            b[at] = (x >> 50) as u8;
        }
        std::fs::write(&bad, &b).unwrap();
        if let Ok(Some(p)) = trim::plan(&bad, &want) {
            let o = dir().join("from-damaged.mp4");
            let _ = std::fs::remove_file(&o);
            let _ = trim::write(&bad, &o, p, &mut |_| Ok(()));
        }
    }
    for f in ["damaged.mp4", "from-damaged.mp4"] {
        let _ = std::fs::remove_file(dir().join(f));
    }
}
/// What an iPhone records beside the picture goes into the part: the disparity of a Cinematic take whole from a picture that stands alone, and
/// with it what is noted along the time.
#[test]
fn depth_and_what_is_noted_go_along() {
    let notes = dir().join("notes.srt");
    let line = |n: usize, a: f64| format!("{n}\n00:00:{:02},{:03} --> 00:00:{:02},{:03}\nnote {n}\n\n", a as u32, (a.fract() * 1000.0) as u32, (a + 0.5) as u32, ((a + 0.5).fract() * 1000.0) as u32);
    std::fs::write(&notes, (0..20).map(|n| line(n + 1, n as f64 * 0.5)).collect::<String>()).unwrap();
    let depth = ["-f", "lavfi", "-i", "testsrc=size=160x90:rate=25,trim=end_frame=250"];
    let a = [&LAVFI[..], &depth[..], &["-i", notes.to_str().unwrap(), "-map", "0:v", "-map", "1:v", "-map", "2:s", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-x264-params", "scenecut=0", "-g:v:0", "1", "-bf:v:0", "0", "-g:v:1", "25", "-bf:v:1", "2", "-c:s", "mov_text"]].concat();
    let Some(plain) = ffmpeg(&a, &dir().join("depth.mov")) else { return };
    // the second track of pictures becomes disparity, the words become metadata, and back for a reader that does not know them
    let swap = |from: &Path, name: &str, back: bool| -> PathBuf {
        let mut b = std::fs::read(from).unwrap();
        let at = |b: &[u8], what: &[u8], n: usize| b.windows(what.len()).enumerate().filter(|w| w.1 == what).nth(n).map(|w| w.0).unwrap_or_else(|| panic!("{}", String::from_utf8_lossy(what)));
        let mut put = |from: &[u8], to: &[u8], n: usize| {
            let i = at(&b, from, n);
            b[i..i + to.len()].copy_from_slice(to)
        };
        match back {
            false => {
                put(b"mhlrvide", b"mhlrauxv", 1);
                put(b"avc1", b"dish", 1);
                put(b"mhlrtext", b"mhlrmeta", 0);
            }
            true => {
                put(b"mhlrauxv", b"mhlrvide", 0);
                put(b"dish", b"avc1", 0);
                put(b"mhlrmeta", b"mhlrtext", 0);
            }
        }
        let p = dir().join(name);
        std::fs::write(&p, b).unwrap();
        p
    };
    let src = swap(&plain, "depth-of-phone.mov", false);
    let roles = |p: &Path| pn_media::probe(p).unwrap().tracks.iter().map(|t| format!("{} {}", t.track, t.role)).collect::<Vec<_>>();
    assert_eq!(roles(&src), ["1 picture", "2 disparity", "3 metadata"]);
    let of = |p: &Path, stream: &str| {
        let o = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(p).args(["-map", stream, "-fps_mode", "passthrough", "-f", "framemd5", "-"]).output().unwrap();
        assert!(o.status.success() && o.stderr.is_empty(), "{}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).lines().filter(|l| !l.starts_with('#')).map(|l| l.rsplit(',').next().unwrap().trim().to_string()).collect::<Vec<_>>()
    };
    let words = |p: &Path| pn_media::cues(p, 0).unwrap();
    let (all, depths) = (of(&plain, "0:v:0"), of(&plain, "0:v:1"));
    assert_eq!((all.len(), depths.len()), (250, 250));
    let r = FrameRate::new(25, 1);
    for (a, b) in [(60, 90), (63, 64), (0, 30), (110, 190), (73, 90), (99, 130)] {
        let (out, from, to) = cut(&src, &format!("depth-{a}-{b}.mov"), &[(r.from_frame(a), r.from_frame(b))]);
        assert_eq!((from, to), (r.from_frame(a), r.from_frame(b)), "the picture stands alone everywhere");
        assert_eq!(roles(&out), roles(&src), "{a}..{b}");
        let shown = swap(&out, &format!("depth-{a}-{b}-shown.mov"), true);
        let want = a as usize..b as usize;
        assert_eq!(of(&shown, "0:v:0"), all[want.clone()], "{a}..{b}: the picture");
        assert_eq!(of(&shown, "0:v:1"), depths[want], "{a}..{b}: disparity");
        // every note that begins in the part, at its moment
        let w = words(&shown);
        for n in (0..20).filter(|n| (from.secs()..to.secs()).contains(&(*n as f64 * 0.5))) {
            let t = Time::from_secs(n as f64 * 0.5) - from;
            assert!(w.iter().any(|c| c.2 == format!("note {}", n + 1) && (c.0 - t).secs().abs() < 0.002), "{a}..{b}, note {}: {w:?}", n + 1);
        }
        for p in [&out, &shown] {
            std::fs::remove_file(p).unwrap()
        }
    }
}
/// A scene of sound (Apple Positional Audio, made by macOS in software) is the same from a part as from the whole.
#[test]
fn a_scene_of_sound_is_cut() {
    let (wav, whole) = (dir().join("scene.wav"), dir().join("scene.mp4"));
    let tone = |i: usize, hz: f32| 0.2 * (i as f32 * hz * std::f32::consts::TAU / 48000.0).sin();
    let px: Vec<u8> = (0..240_000).flat_map(|i| [tone(i, 300.0 + i as f32 / 4000.0), tone(i, 500.0), 0.0, tone(i, 150.0)]).flat_map(|v| ((v * 32767.0).round() as i16).to_le_bytes()).collect();
    let head = [b"RIFF".as_slice(), &(36 + px.len() as u32).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &1u16.to_le_bytes(), &4u16.to_le_bytes(), &48000u32.to_le_bytes(), &384_000u32.to_le_bytes(), &8u16.to_le_bytes(), &16u16.to_le_bytes(), b"data", &(px.len() as u32).to_le_bytes()].concat();
    std::fs::write(&wav, [head, px].concat()).unwrap();
    let o = Command::new("afconvert").args(["-f", "mp4f", "-d", "apac", "-b", "512000", "-l", "HOA_ACN_SN3D"]).arg(&wav).arg(&whole).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let heard = |p: &Path| {
        let a = pn_media::open_audio(p, 0, 48000).unwrap();
        a.wait_ready(a.frames()).unwrap();
        let mut v = vec![0.0f32; a.frames() as usize * a.channels() as usize];
        a.read(0, &mut v);
        (v, a.channels() as usize)
    };
    let (all, n) = heard(&whole);
    assert_eq!(n, 4);
    for (a, b) in [(1.0, 2.0), (2.37, 3.11)] {
        let (out, from, to) = cut(&whole, &format!("scene-{a}.mp4"), &[(Time::from_secs(a), Time::from_secs(b))]);
        let (part, _) = heard(&out);
        let at = from.to_scale(48000) as usize * n;
        assert_eq!(part.len() / n, (to - from).to_scale(48000) as usize, "{a}");
        let worst = part.iter().zip(&all[at..]).map(|(x, y)| (x - y).abs()).fold(0.0f32, f32::max);
        assert!(worst < 2e-3, "{a}..{b}: {worst}");
        assert_eq!(pn_media::probe(&out).unwrap().tracks[0].role, "ambisonic sound");
        let bytes = std::fs::read(&out).unwrap();
        let i = bytes.windows(4).rposition(|w| w == b"stss").unwrap();
        assert_eq!(bytes[i + 12..i + 16], 1u32.to_be_bytes(), "it begins with a packet that stands alone");
    }
}
