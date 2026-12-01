//! Recordings that cameras write as several files are one: exact frames, exact sound and exact seeks across the joins.
mod common;
use common::*;
use pn_base::*;
use pn_media::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn folder(name: &str) -> PathBuf {
    home();
    let d = dir().join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// Frames [from, from + n) of the numbered picture with a tone, closed GOPs, B-frames, as a file of its own.
fn piece(to: &Path, from: u32, n: u32, total: u32, audio: &[&str], more: &[&str]) {
    let v = format!("{},trim=start_frame={from}:end_frame={},setpts=PTS-STARTPTS", source(640, 360, "25", total), from + n);
    // a ramp of time in the sound: the sample says where it is
    let a = format!("aevalsrc='0.8*sin(2*PI*(200*(t+{from}/25)+40*(t+{from}/25)*(t+{from}/25)))':s=48000:d={}", n as f64 / 25.0);
    let mut args = vec!["-v", "error", "-y", "-f", "lavfi", "-i", &v, "-f", "lavfi", "-i", &a, "-c:v", "libx264", "-preset", "ultrafast", "-crf", "18", "-g", "12", "-bf", "2", "-pix_fmt", "yuv420p"];
    args.extend(audio);
    args.extend(more);
    args.push(to.to_str().unwrap());
    run("ffmpeg", &args);
}
fn numbers(s: &Arc<dyn VideoSource>, at: &[i64]) -> Vec<i64> {
    at.iter().map(|i| number(&*s.get(*i).unwrap()).unwrap_or(-1)).collect()
}
fn tone(i: i64) -> f64 {
    let t = i as f64 / 48000.0;
    0.8 * (2.0 * std::f64::consts::PI * (200.0 * t + 40.0 * t * t)).sin()
}
/// The whole recording, frame by frame, sample by sample, seeks over the joins.
fn whole(first: &Path, lens: &[u32], tolerance: f64) {
    let total: u32 = lens.iter().sum();
    let m = probe(first).unwrap();
    let v = &m.video[0];
    assert_eq!((v.frames, v.rate, v.vfr), (total as i64, FrameRate::new(25, 1), false), "{:?}", m.meta);
    assert_eq!(v.duration, FrameRate::new(25, 1).from_frame(total as i64));
    let s = open_video(first, 0, OpenOptions::default()).unwrap();
    assert_eq!(s.frame_count(), total as i64);
    let all: Vec<i64> = (0..total as i64).collect();
    assert_eq!(numbers(&s, &all), all);
    // backwards, and hopping over every join
    let back: Vec<i64> = all.iter().rev().copied().collect();
    let s = open_video(first, 0, OpenOptions::default()).unwrap();
    assert_eq!(numbers(&s, &back), back);
    let mut at = 0;
    for n in lens {
        at += *n as i64;
        for k in [at - 1, at, at - 2, at + 1].into_iter().filter(|k| (0..total as i64).contains(k)) {
            assert_eq!(numbers(&s, &[k]), [k]);
        }
    }
    let a = open_audio(first, 0, 48000).unwrap();
    let frames = total as i64 * 1920;
    assert!((a.frames() - frames).abs() <= 1200, "{} of {frames}", a.frames());
    a.wait_ready(frames.min(a.frames())).unwrap();
    let mut x = vec![0f32; (frames * a.channels() as i64) as usize];
    a.read(0, &mut x);
    let ch = a.channels() as usize;
    // everywhere but for the few milliseconds that a lossy coder smears at a join
    let mut joins = vec![0i64];
    lens.iter().for_each(|n| joins.push(joins[joins.len() - 1] + *n as i64 * 1920));
    let mut worst = (0f64, 0);
    let mut first = None;
    for i in 0..frames {
        if joins.iter().any(|j| (i - j).abs() < 2400) && tolerance > 0.01 {
            continue;
        }
        let d = (x[i as usize * ch] as f64 - tone(i)).abs();
        if d > tolerance && first.is_none() {
            first = Some(i)
        }
        if d > worst.0 {
            worst = (d, i)
        }
    }
    // at a join nothing is missing either: no hole, and from a few milliseconds on it is the sound that belongs there
    for j in &joins[1..joins.len() - 1] {
        let power = |a: i64, n: i64, f: &dyn Fn(i64) -> f64| ((a..a + n).map(|i| f(i).powi(2)).sum::<f64>() / n as f64).sqrt();
        let heard = |i: i64| x[i as usize * ch] as f64;
        for k in -8..8 {
            let (a, b) = (power(j + k * 240, 240, &heard), power(j + k * 240, 240, &tone));
            assert!(a > 0.5 * b, "a hole {} samples from the join at {j}: {a:.3} of {b:.3}", k * 240);
        }
        let far = (j - 2400..j + 2400).filter(|i| (i - j).abs() > 1100).map(|i| ((heard(i) - tone(i)).abs(), i - j)).fold((0.0, 0), |m, d| if d.0 > m.0 { d } else { m });
        println!("join at {j}: at most {:.3} off, {} samples from it", far.0, far.1);
        assert!(far.0 < 3.0 * tolerance.max(0.01), "{far:?} at the join at {j}");
    }
    if worst.0 >= tolerance {
        // by how much it is late
        let at = worst.1 - worst.1 % 4800;
        let lag = (-4000..4000i64)
            .min_by(|a, b| {
                let e = |l: i64| (0..2000).map(|k| ((x.get(((at + k + l) as usize) * ch).copied().unwrap_or(9.0) as f64) - tone(at + k)).abs()).sum::<f64>();
                e(*a).total_cmp(&e(*b))
            })
            .unwrap();
        panic!("sample {}: off by {}, first at {first:?}, {lag} samples late", worst.1, worst.0);
    }
}
#[test]
fn chapters_of_gopro() {
    if !have_ffmpeg() {
        return;
    }
    let d = folder("gopro");
    let lens = [50, 37, 61];
    let mut at = 0;
    for (k, n) in lens.iter().enumerate() {
        piece(&d.join(format!("GX{:02}0123.MP4", k + 1)), at, *n, 148, &["-c:a", "aac", "-b:a", "192k"], &["-video_track_timescale", "12800"]);
        at += n;
    }
    // another recording beside it, and one of other pictures that only has the name
    piece(&d.join("GX010124.MP4"), 0, 10, 10, &["-c:a", "aac"], &[]);
    let first = d.join("GX010123.MP4");
    whole(&first, &lens, 0.08);
    let m = probe(&first).unwrap();
    assert_eq!(m.meta["segments"], "GX010123.MP4, GX020123.MP4, GX030123.MP4");
    assert_eq!(probe(&d.join("GX010124.MP4")).unwrap().video[0].frames, 10);
    // what is known by its name is the file that is named: relinking compares it
    assert_eq!((m.file_size, m.fingerprint), (std::fs::metadata(&first).unwrap().len(), fingerprint(&first).unwrap()));
    // a chapter by itself
    assert_eq!(probe(&d.join("GX020123.MP4")).unwrap().video[0].frames, 37);
    assert_eq!(pn_demux::spans::begins_with(&d.join("GX030123.MP4")), Some(first.clone()));
    assert_eq!(pn_demux::spans::begins_with(&first), None);
    // a missing chapter ends the recording, a foreign one is not taken
    std::fs::remove_file(d.join("GX020123.MP4")).unwrap();
    assert_eq!(probe(&first).unwrap().video[0].frames, 50);
    run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x240:r=25:d=1", "-c:v", "libx264", "-preset", "ultrafast", d.join("GX020123.MP4").to_str().unwrap()]);
    assert_eq!(probe(&first).unwrap().video[0].frames, 50);
}
/// PCM sound: every sample.
#[test]
fn pieces_of_dji() {
    if !have_ffmpeg() {
        return;
    }
    let d = folder("dji");
    let lens = [75, 50, 30];
    let mut at = 0;
    // names carry when a piece was begun
    let stamp = |s: u32| format!("202609030645{:02}", 10 + s);
    let name = |k: u32, s: u32| format!("DJI_{}_{:04}_D.MOV", stamp(s), k);
    for (k, n) in lens.iter().enumerate() {
        piece(&d.join(name(k as u32 + 1, at / 25)), at, *n, 155, &["-c:a", "pcm_s24le"], &["-video_track_timescale", "25000"]);
        at += n;
    }
    let first = d.join(name(1, 0));
    // small files are whole recordings
    assert_eq!(probe(&first).unwrap().video[0].frames, 75);
    // of the size where DJI cuts: a box that nobody reads, without taking room on the disk
    for k in [1, 2] {
        use std::io::{Seek, SeekFrom, Write};
        let p = d.join(name(k, if k == 1 { 0 } else { 3 }));
        let mut f = std::fs::OpenOptions::new().write(true).open(&p).unwrap();
        let end = f.seek(SeekFrom::End(0)).unwrap();
        let room = 3_700_000_000u64;
        f.write_all(&[&1u32.to_be_bytes()[..], b"free", &room.to_be_bytes()].concat()).unwrap();
        f.set_len(end + room).unwrap();
    }
    whole(&first, &lens, 0.001);
    assert!(probe(&first).unwrap().meta["segments"].ends_with(&name(3, 5)));
    // begun at another time: another recording
    let third = d.join(name(3, 5));
    std::fs::rename(&third, d.join("DJI_20260903074500_0003_D.MOV")).unwrap();
    assert_eq!(probe(&first).unwrap().video[0].frames, 125);
}
/// A transport stream cut by bytes, as AVCHD cameras do.
#[test]
fn stream_of_avchd() {
    if !have_ffmpeg() {
        return;
    }
    let d = folder("avchd").join("PRIVATE/AVCHD/BDMV/STREAM");
    std::fs::create_dir_all(&d).unwrap();
    let all = d.join("all.m2ts");
    piece(&all, 0, 150, 150, &["-c:a", "ac3", "-b:a", "256k"], &["-f", "mpegts", "-mpegts_m2ts_mode", "1"]);
    let b = std::fs::read(&all).unwrap();
    std::fs::remove_file(&all).unwrap();
    // pieces of whole packets
    let cut = b.len() / 2 / 192 * 192;
    std::fs::write(d.join("00000.MTS"), &b[..cut]).unwrap();
    std::fs::write(d.join("00001.MTS"), &b[cut..]).unwrap();
    let first = d.join("00000.MTS");
    let alone = probe(&first).unwrap().video[0].frames;
    assert!(alone < 150, "small files are whole recordings: {alone}");
    pn_demux::spans::cut_at(b.len() as u64 / 4);
    // the folder has to look new: what is known about it is kept
    std::fs::write(d.join("note.txt"), "x").unwrap();
    let m = probe(&first).unwrap();
    assert_eq!((m.video[0].frames, m.meta["segments"].as_str()), (150, "00000.MTS, 00001.MTS"));
    let s = open_video(&first, 0, OpenOptions::default()).unwrap();
    let all: Vec<i64> = (0..150).collect();
    let got = numbers(&s, &all);
    pn_demux::spans::cut_at(0);
    assert_eq!(got, all);
}
/// P2: the sound lies beside the picture, a file for each channel.
#[test]
fn sound_of_p2() {
    if !have_ffmpeg() {
        return;
    }
    let d = folder("p2").join("CONTENTS");
    for x in ["VIDEO", "AUDIO", "CLIP"] {
        std::fs::create_dir_all(d.join(x)).unwrap();
    }
    let v = format!("{},scale=1920:1080", source(640, 360, "25", 25));
    run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", &v, "-c:v", "mpeg2video", "-b:v", "30M", "-g", "1", "-pix_fmt", "yuv422p", d.join("VIDEO/0001AB.MXF").to_str().unwrap()]);
    for k in 0..2 {
        let a = format!("sine=frequency={}:sample_rate=48000:duration=1", 400 * (k + 1));
        let out = d.join(format!("AUDIO/0001AB{k:02}.MXF"));
        // a picture is needed by the writer of ffmpeg; only the sound is taken
        run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", "color=s=720x576:r=25:d=1", "-f", "lavfi", "-i", &a, "-c:v", "mpeg2video", "-pix_fmt", "yuv420p", "-c:a", "pcm_s16le", out.to_str().unwrap()]);
    }
    let f = d.join("VIDEO/0001AB.MXF");
    let m = probe(&f).unwrap();
    assert_eq!((m.video.len(), m.audio.len(), m.meta["sound_files"].as_str()), (1, 2, "0001AB00.MXF, 0001AB01.MXF"));
    for k in 0..2u32 {
        let a = open_audio(&f, k, 48000).unwrap();
        a.wait_ready(a.frames()).unwrap();
        let mut x = vec![0f32; 48000];
        a.read(0, &mut x);
        let crossings = x.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        assert!((crossings as i64 - 400 * (k as i64 + 1)).abs() <= 2, "stream {k}: {crossings}");
    }
    let s = open_video(&f, 0, OpenOptions::default()).unwrap();
    assert_eq!(numbers(&s, &[0, 24, 7]), [0, 24, 7]);
}
