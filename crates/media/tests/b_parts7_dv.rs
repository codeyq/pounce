//! b-parts7, fmt-mpeg2-dv: the shape of DV in a movie that says none, the time code that raw DV carries beside its pictures, and the sound that AVI of type 1 has inside of them.
//! (Recordings of others: judge40_real; `PN_REAL`, or target/scratch/real/files of this tree.)
mod common;
use common::*;
use pn_media::*;
use std::path::PathBuf;

fn out(name: &str) -> PathBuf {
    home();
    let d = dir().join("out");
    std::fs::create_dir_all(&d).unwrap();
    d.join(format!("{}-bp7-{name}", std::process::id()))
}
/// DV of 525 and 625 lines, of 4:3 and 16:9, in a movie whose sample description has no 'pasp' (its name is made another one): shown in its shape.
#[test]
fn dv_in_a_movie_has_its_shape() {
    if !have_ffmpeg() {
        return pn_base::skips::missing("ffmpeg");
    }
    for (size, rate, pix) in [("720x480", "30000/1001", "yuv411p"), ("720x576", "25", "yuv420p")] {
        for (aspect, want) in [("4:3", 4. / 3.), ("16:9", 16. / 9.)] {
            let p = out("shape.mov");
            run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", &format!("testsrc2=s={size}:r={rate}:d=0.2"), "-c:v", "dvvideo", "-pix_fmt", pix, "-aspect", aspect, p.to_str().unwrap()]);
            let mut b = std::fs::read(&p).unwrap();
            let shape = |p: &PathBuf| {
                let v = probe(p).unwrap().video.remove(0);
                assert_eq!(v.codec, "dv");
                (v.width as f64 / v.height as f64, format!("{}x{} par {}", v.width, v.height, v.par))
            };
            let (said, words) = shape(&p);
            assert!((said - want).abs() < 0.03, "{size} {aspect}, with pasp: {words}");
            let at: Vec<usize> = b.windows(4).enumerate().filter(|w| w.1 == b"pasp").map(|w| w.0).collect();
            assert_eq!(at.len(), 1);
            b[at[0]..at[0] + 4].copy_from_slice(b"free");
            // (and the size of the track is that of its pixels)
            let tkhd = b.windows(4).position(|w| w == b"tkhd").unwrap() + 4;
            let (w, h) = (720u32, if size.ends_with("480") { 480u32 } else { 576 });
            b[tkhd + 76..tkhd + 80].copy_from_slice(&(w << 16).to_be_bytes());
            b[tkhd + 80..tkhd + 84].copy_from_slice(&(h << 16).to_be_bytes());
            std::fs::write(&p, b).unwrap();
            let (said, words) = shape(&p);
            std::fs::remove_file(&p).unwrap();
            assert!((said - want).abs() < 0.03, "{size} {aspect}, without pasp: {words}");
        }
    }
}
/// The time code of raw DV is that of its first picture: 25 a second, 29.97 without and with frames that are dropped.
#[test]
fn raw_dv_has_its_time_code() {
    if !have_ffmpeg() {
        return pn_base::skips::missing("ffmpeg");
    }
    let all = |h: i64, m: i64, s: i64, f: i64, fps: i64| (h * 3600 + m * 60 + s) * fps + f;
    for (size, rate, pix, code, want, drop) in [
        ("720x576", "25", "yuv420p", "10:11:12:13", all(10, 11, 12, 13, 25), false),
        ("720x480", "30000/1001", "yuv411p", "01:02:03:04", all(1, 2, 3, 4, 30), false),
        ("720x480", "30000/1001", "yuv411p", "01:10:00;00", all(1, 10, 0, 0, 30) - 2 * (70 - 7), true),
    ] {
        let p = out("code.dv");
        run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", &format!("testsrc2=s={size}:r={rate}:d=0.4"), "-c:v", "dvvideo", "-pix_fmt", pix, "-timecode", code, p.to_str().unwrap()]);
        let i = probe(&p).unwrap();
        std::fs::remove_file(&p).unwrap();
        assert_eq!((i.start_tc, i.drop_frame), (Some(want), drop), "{code} at {rate}: {:?}", i.tc_rate);
        assert!(i.tc_rate.is_some_and(|r| (r.fps() - i.video[0].rate.fps()).abs() < 1e-6));
    }
}
/// An AVI of one stream, "iavs": pictures of DV with their sound; some of them are not there.
fn type_one(dv: &[u8], (scale, rate): (u32, u32), bytes: usize, empty: std::ops::Range<usize>) -> Vec<u8> {
    let le = |v: &[u32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let chunk = |id: &[u8; 4], d: &[u8]| [id, &(d.len() as u32).to_le_bytes()[..], d].concat();
    let n = (dv.len() / bytes) as u32;
    let h = if bytes == 144_000 { 576 } else { 480 };
    let main = chunk(b"avih", &le(&[1_000_000 * scale / rate, 0, 0, 0x10, n, 0, 1, bytes as u32, 720, h, 0, 0, 0, 0]));
    let head = chunk(b"strh", &[&b"iavsdvsd"[..], &le(&[0, 0, 0, scale, rate, 0, n, bytes as u32, 10_000, 0]), &[0; 8]].concat());
    let kind = chunk(b"strf", &le(&[0; 8]));
    let lists = chunk(b"LIST", &[&b"hdrl"[..], &main, &chunk(b"LIST", &[&b"strl"[..], &head, &kind].concat())].concat());
    let movi = chunk(b"LIST", &[&b"movi"[..], &dv.chunks_exact(bytes).enumerate().flat_map(|(k, p)| chunk(b"00__", if empty.contains(&k) { &[] } else { p })).collect::<Vec<u8>>()].concat());
    let mut at = 4;
    let mut entry = |k: u32| {
        let size = if empty.contains(&(k as usize)) { 0 } else { bytes as u32 };
        at += size + 8;
        [b"00__".to_vec(), le(&[0x10, at - size - 8, size])].concat()
    };
    let index = chunk(b"idx1", &(0..n).flat_map(&mut entry).collect::<Vec<u8>>());
    chunk(b"RIFF", &[&b"AVI "[..], &lists, &movi, &index].concat())
}
fn heard(p: &std::path::Path, stream: u32, rate: u32) -> Vec<f32> {
    let a = open_audio(p, stream, rate).unwrap();
    assert_eq!(a.channels(), 2);
    let n = a.frames();
    a.wait_ready(n).unwrap();
    let mut x = vec![0f32; n as usize * 2];
    a.read(0, &mut x);
    x
}
/// Every sample of the sound is where it was: of both systems, at every rate that is written here, each sample a number of its own.
#[test]
fn avi_of_type_one_has_its_sound() {
    if !have_ffmpeg() {
        return pn_base::skips::missing("ffmpeg");
    }
    for (size, speed, pix, bytes, hz) in [("720x480", (1001u32, 30000u32), "yuv411p", 120_000usize, 48000u32), ("720x576", (1, 25), "yuv420p", 144_000, 48000), ("720x576", (1, 25), "yuv420p", 144_000, 44100), ("720x576", (1, 25), "yuv420p", 144_000, 32000)] {
        let what = format!("{size} at {hz} Hz");
        let (wav, dv, avi) = (out("numbers.wav"), out("numbers.dv"), out("numbers.avi"));
        let number = |k: usize| [(k % 30_000) as i16 + 1, -((k % 29_000) as i16) - 1];
        let data: Vec<u8> = (0..hz as usize * 2).flat_map(|k| number(k).into_iter().flat_map(i16::to_le_bytes).collect::<Vec<_>>()).collect();
        let mut w = [&b"RIFF"[..], &(data.len() as u32 + 36).to_le_bytes(), b"WAVEfmt ", &[16, 0, 0, 0, 1, 0, 2, 0], &hz.to_le_bytes(), &(hz * 4).to_le_bytes(), &[4, 0, 16, 0], b"data", &(data.len() as u32).to_le_bytes()].concat();
        w.extend(&data);
        std::fs::write(&wav, w).unwrap();
        // (it says that there is more sound than pictures)
        let _ = std::process::Command::new("ffmpeg").args(["-timelimit", "600"]).args(["-v", "quiet", "-y", "-f", "lavfi", "-i", &format!("testsrc2=s={size}:r={}/{}:d=1", speed.1, speed.0), "-i"]).arg(&wav).args(["-c:v", "dvvideo", "-pix_fmt", pix, "-c:a", "pcm_s16le"]).arg(&dv).status();
        let pictures = std::fs::read(&dv).unwrap();
        assert!(pictures.len() >= 20 * bytes, "{what}: {}", pictures.len());
        std::fs::write(&avi, type_one(&pictures, speed, bytes, 0..0)).unwrap();
        let i = probe(&avi).unwrap();
        assert_eq!((i.video.len(), i.audio.len()), (1, 1), "{what}: {i:?}");
        assert_eq!((i.audio[0].sample_rate, i.audio[0].channels, i.audio[0].bit_depth), (hz, 2, 16), "{what}");
        assert!((i.audio[0].duration.secs() - i.video[0].duration.secs()).abs() < 0.04, "{what}: {} and {}", i.audio[0].duration.secs(), i.video[0].duration.secs());
        let x = heard(&avi, 0, hz);
        // (the last pictures may have been written without)
        let n = (x.len() / 2).min(hz as usize * 3 / 4);
        assert!(n > hz as usize / 2);
        let wrong = (0..n).filter(|k| number(*k).into_iter().enumerate().any(|(c, v)| x[k * 2 + c] != v as f32 / 32768.0)).count();
        assert_eq!(wrong, 0, "{what}: samples of {n}");
        // the sixth picture is damaged: silent as long as it lasts
        let mut some = std::fs::read(&avi).unwrap();
        let sixth = some.windows(4).position(|w| w == b"movi").unwrap() + 4 + 5 * (bytes + 8);
        assert_eq!(&some[sixth..sixth + 4], b"00__");
        some[sixth + 8..sixth + 8 + bytes].fill(0xff);
        let hurt = out("hurt.avi");
        std::fs::write(&hurt, &some).unwrap();
        let y = heard(&hurt, 0, hz);
        let per = hz as f64 * speed.0 as f64 / speed.1 as f64;
        let (a, b) = ((5.0 * per).round() as usize, (6.0 * per).round() as usize);
        assert_eq!(x[..(a - 4) * 2], y[..(a - 4) * 2], "{what}: before it");
        assert!(y[(a + 4) * 2..(b - 4) * 2].iter().all(|v| *v == 0.0), "{what}: through it");
        // (how many samples it had is not known: two more or fewer)
        let same = |shift: i64| x[(b + 8) * 2..(n - 8) * 2] == y[((b as i64 + 8 + shift) * 2) as usize..((n as i64 - 8 + shift) * 2) as usize];
        assert!((-2..=2).any(same), "{what}: behind it");
        // ten pictures that are not there (chunks of nothing): silent, and in time again behind them
        let gone = out("gone.avi");
        std::fs::write(&gone, type_one(&pictures, speed, bytes, 5..15)).unwrap();
        let z = heard(&gone, 0, hz);
        let (a, b) = ((5.0 * per).round() as usize, (15.0 * per).round() as usize);
        assert_eq!(x[..(a - 8) * 2], z[..(a - 8) * 2], "{what}: before those that are missing");
        assert!(z[(a + 8) * 2..(b - 8) * 2].iter().all(|v| *v == 0.0), "{what}: where some are missing");
        let same = |shift: i64| x[(b + 16) * 2..(n - 8) * 2] == z[((b as i64 + 16 + shift) * 2) as usize..((n as i64 - 8 + shift) * 2) as usize];
        assert!((-4..=4).any(same), "{what}: behind those that are missing");
        for p in [&wav, &dv, &avi, &hurt, &gone] {
            std::fs::remove_file(p).unwrap()
        }
    }
}
/// Recordings of type 1, as FFmpeg hears them: 44.1 kHz, and 32 kHz of twelve bits.
#[test]
fn recordings_of_type_one_are_heard() {
    let folder = std::env::var_os("PN_REAL").map(PathBuf::from).unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/real/files"));
    home();
    // (the first is of silence: how much of it there is)
    for (name, hz, loud) in [("avi_DV-type2_dv-avi-test.avi", 44100u32, false), ("V-codecs_DVSD_sample2001.avi", 32000, true)] {
        let p = folder.join(name);
        if !have_ffmpeg() || !p.is_file() {
            pn_base::skips::missing(name);
            continue;
        }
        // (a copy: sound that was heard before is kept)
        let own = out(&format!("own-{name}"));
        std::fs::copy(&p, &own).unwrap();
        let p = own;
        let i = probe(&p).unwrap();
        assert_eq!((i.audio.len(), i.audio[0].sample_rate), (1, hz), "{name}: {:?}", i.audio);
        let x = heard(&p, 0, hz);
        let o = std::process::Command::new("ffmpeg").args(["-timelimit", "600"]).args(["-v", "quiet", "-i", p.to_str().unwrap(), "-map", "0:a:0", "-f", "f32le", "-"]).output().unwrap().stdout;
        std::fs::remove_file(&p).unwrap();
        let theirs: Vec<f32> = o.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        let n = x.len().min(theirs.len());
        println!("{name}: {} and {} samples", x.len() / 2, theirs.len() / 2);
        assert!(n as f64 > hz as f64 * 1.5 && x.len().abs_diff(theirs.len()) < 2 * hz as usize / 20);
        let far = x[..n].iter().zip(&theirs[..n]).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
        assert!(far < 1e-6 && (!loud || x.iter().any(|v| v.abs() > 0.01)), "{name}: {far} apart")
    }
}
/// Raw DV is copied for the system's reader when it is first opened: several who open it in the same moment all get it.
#[test]
fn several_open_a_tape_at_once() {
    if !have_ffmpeg() {
        return pn_base::skips::missing("ffmpeg");
    }
    for turn in 0..6 {
        let p = out(&format!("once{turn}.dv"));
        run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=720x576:r=25:d=0.4", "-c:v", "dvvideo", "-pix_fmt", "yuv420p", p.to_str().unwrap()]);
        let all = std::sync::Barrier::new(8);
        let said: Vec<String> = std::thread::scope(|s| {
            let each: Vec<_> = (0..8)
                .map(|_| {
                    s.spawn(|| {
                        all.wait();
                        probe(&p).map_or_else(|e| format!("{e:#}"), |i| format!("{} frames", i.video[0].frames))
                    })
                })
                .collect();
            each.into_iter().map(|t| t.join().unwrap()).collect()
        });
        std::fs::remove_file(&p).unwrap();
        assert!(said.iter().all(|x| x == "10 frames"), "{said:?}")
    }
}
