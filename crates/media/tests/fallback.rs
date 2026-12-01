//! Containers pn-demux does not read: AVI, MPEG program streams, DV.
mod common;
use common::*;
use pn_base::*;
use pn_media::*;
use pn_media::cache;
use std::path::Path;

fn opens(p: &Path) -> std::sync::Arc<dyn VideoSource> {
    open_video(p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{}: {e:#}", p.display()))
}
/// Every frame, forwards and backwards, against ffmpeg.
fn frames(p: &Path) {
    let want = reference(p);
    let s = opens(p);
    assert_eq!(s.frame_count() as usize, want.len(), "{}", p.display());
    let n = s.frame_count();
    for i in (0..n).chain((0..n).rev()) {
        let f = s.get(i).unwrap_or_else(|e| panic!("{} frame {i}: {e:#}", p.display()));
        assert_eq!(number(&f), Some(want[i as usize]), "{} frame {i}", p.display());
    }
    cache::clear();
    let mut r = Rng(3);
    for _ in 0..30 {
        let i = r.below(n as usize) as i64;
        assert_eq!(number(&s.get(i).unwrap()), Some(want[i as usize]), "{} frame {i}", p.display());
    }
}
fn ff(name: &str, w: u32, h: u32, rate: &str, n: u32, args: &[&str]) -> Option<std::path::PathBuf> {
    make(name, |out| {
        let src = source(w, h, rate, n);
        let mut a = vec!["-v", "error", "-y", "-f", "lavfi", "-i", &src];
        a.extend_from_slice(args);
        a.push(out);
        run("ffmpeg", &a);
    })
}
#[test]
fn avi_video() {
    for (name, rate, args) in [
        ("fb_mjpeg.avi", "30000/1001", &["-c:v", "mjpeg", "-pix_fmt", "yuvj422p", "-q:v", "3"][..]),
        ("fb_mjpeg420.avi", "24000/1001", &["-c:v", "mjpeg", "-pix_fmt", "yuvj420p", "-q:v", "3"]),
        ("fb_h264.avi", "25", &["-c:v", "libx264", "-pix_fmt", "yuv420p", "-bf", "0", "-g", "12"]),
        ("fb_mpeg4.avi", "25", &["-c:v", "mpeg4", "-tag:v", "FMP4", "-bf", "0", "-g", "12", "-b:v", "4M"]),
        ("fb_60.avi", "60000/1001", &["-c:v", "mjpeg", "-pix_fmt", "yuvj420p", "-q:v", "3"]),
    ] {
        let Some(p) = ff(name, 640, 360, rate, 40, args) else { return };
        let (a, b) = rate.split_once('/').unwrap_or((rate, "1"));
        let m = probe(&p).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert_eq!(
            (m.container.as_str(), m.video[0].rate, m.video[0].frames, m.video[0].width),
            ("avi", FrameRate::new(a.parse().unwrap(), b.parse().unwrap()), 40, 640),
            "{name}"
        );
        assert_eq!(m.video[0].duration, m.video[0].rate.from_frame(40));
        frames(&p);
        thumbnail(&p, 0, Time::from_secs(0.5), 200, 200, false).unwrap();
    }
}
#[test]
fn avi_damage() {
    let Some(p) = ff("fb_mjpeg.avi", 640, 360, "30000/1001", 40, &["-c:v", "mjpeg", "-pix_fmt", "yuvj422p", "-q:v", "3"]) else { return };
    let d = std::fs::read(&p).unwrap();
    let out = dir().join("out");
    std::fs::create_dir_all(&out).unwrap();
    // unfinished recording: no index, sizes unknown, last frame cut
    let mut cut = d[..d.len() * 2 / 3].to_vec();
    cut[4..8].fill(0);
    let q = out.join(format!("{}-cut.avi", std::process::id()));
    std::fs::write(&q, &cut).unwrap();
    let s = opens(&q);
    assert!(s.frame_count() > 20 && s.frame_count() < 40, "{}", s.frame_count());
    for i in 0..s.frame_count() {
        assert_eq!(number(&s.get(i).unwrap()), Some(i));
    }
    // random bytes must never panic or hang
    let mut r = Rng(99);
    for _ in 0..300 {
        let mut x = d[..4096.min(d.len())].to_vec();
        for _ in 0..8 {
            let i = r.below(x.len());
            x[i] = r.below(256) as u8
        }
        std::fs::write(&q, &x).unwrap();
        let _ = probe(&q);
    }
    for n in [0usize, 4, 12, 40, 200, 1000] {
        std::fs::write(&q, &d[..n]).unwrap();
        let _ = probe(&q);
        assert!(open_video(&q, 0, OpenOptions::default()).is_err());
    }
    std::fs::remove_file(&q).unwrap();
}
#[test]
fn refused_with_a_reason() {
    let Some(p) = ff("fb_asp.avi", 640, 360, "25", 20, &["-c:v", "mpeg4", "-tag:v", "XVID", "-bf", "2", "-g", "12"]) else { return };
    let e = format!("{:#}", open_video(&p, 0, OpenOptions::default()).err().unwrap());
    assert!(e.contains("Advanced Simple Profile"), "{e}");
    let p = ff("fb_hfyu.avi", 640, 360, "25", 5, &["-c:v", "huffyuv"]).unwrap();
    for e in [format!("{:#}", open_video(&p, 0, OpenOptions::default()).err().unwrap()), format!("{:#}", probe(&p).unwrap_err())] {
        assert!(e.contains("HFYU"), "{e}");
    }
}
#[test]
fn program_streams() {
    for (name, w, h, rate, args) in [
        ("fb_b.mpg", 720, 576, "25", &["-c:v", "mpeg2video", "-pix_fmt", "yuv420p", "-b:v", "6M", "-g", "12", "-bf", "2", "-f", "vob"][..]),
        ("fb_i.vob", 1280, 720, "50", &["-c:v", "mpeg2video", "-pix_fmt", "yuv420p", "-b:v", "20M", "-g", "1", "-f", "vob"]),
    ] {
        let Some(p) = ff(name, w, h, rate, 60, args) else { return };
        let m = probe(&p).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        eprintln!("{name}: {} {}x{} {:?} {} frames", m.container, m.video[0].width, m.video[0].height, m.video[0].rate, m.video[0].frames);
        frames(&p);
    }
}
#[test]
fn dv_streams() {
    let Some(p) = make("fb.dv", |out| {
        let s = source(720, 576, "25", 10);
        run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", &s, "-c:v", "dvvideo", "-pix_fmt", "yuv420p", "-f", "dv", out]);
    }) else {
        return;
    };
    frames(&p);
    let p = make("fb_dv.avi", |out| {
        let s = source(720, 576, "25", 10);
        run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", &s, "-c:v", "dvvideo", "-pix_fmt", "yuv420p", out]);
    })
    .unwrap();
    frames(&p);
}
/// Sound in all of them lines up with media time 0.
#[test]
fn sound() {
    for (name, args) in [
        ("fb_pcm.avi", &["-c:v", "mjpeg", "-pix_fmt", "yuvj420p", "-c:a", "pcm_s16le"][..]),
        ("fb_mp3.avi", &["-c:v", "mjpeg", "-pix_fmt", "yuvj420p", "-c:a", "libmp3lame", "-b:a", "192k"]),
        ("fb_ac3.avi", &["-c:v", "mjpeg", "-pix_fmt", "yuvj420p", "-c:a", "ac3", "-b:a", "192k"]),
        ("fb_mp2.mpg", &["-c:v", "mpeg2video", "-b:v", "4M", "-pix_fmt", "yuv420p", "-c:a", "mp2", "-b:a", "192k", "-f", "vob"]),
    ] {
        let Some(p) = make(name, |out| {
            let s = source(320, 180, "25", 75);
            // a tone that starts at exactly one second
            let mut a = vec![
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                &s,
                "-f",
                "lavfi",
                "-i",
                "aevalsrc='0.5*sin(2*PI*1000*t)*gte(t,1)':s=48000:d=3",
                "-ac",
                "2",
            ];
            a.extend_from_slice(args);
            a.push(out);
            run("ffmpeg", &a);
        }) else {
            return;
        };
        let m = probe(&p).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert_eq!((m.audio.len(), m.audio[0].sample_rate, m.audio[0].channels), (1, 48000, 2), "{name}");
        let a = open_audio(&p, 0, 48000).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        a.wait_ready(a.frames()).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        let mut x = vec![0f32; a.frames() as usize * 2];
        a.read(0, &mut x);
        let onset = x.as_chunks::<2>().0.iter().position(|s| s[0].abs() > 0.1).unwrap();
        eprintln!("{name}: {} frames, tone starts at {onset}", a.frames());
        assert!((onset as i64 - 48000).abs() < 1600, "{name}: tone starts at {onset}");
        assert!((a.frames() - 144_000).abs() < 3000, "{name}: {}", a.frames());
    }
}
