//! Codecs of tape and discs, and pictures that are not compressed (fmt-mpeg2-dv): the pictures of reference vectors, sample by sample against ffmpeg. What
//! is uncompressed is exact; of the others it is said how far a sample may be off (their decoders are the system's, with transforms of their own).
#[path = "../../demux/tests/common/bmff.rs"]
mod bmff;
mod common;
use common::*;
use pn_media::*;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Case {
    name: &'static str,
    size: (u32, u32),
    rate: &'static str,
    /// The encoder and its settings, the container among them.
    args: &'static [&'static str],
    pix: &'static str,
    codec: &'static str,
    fields: Option<bool>,
    /// How far luma may be off and how far colours, in codes of 8 bits; the means of both.
    off: (u32, u32, f64),
}
const N: u32 = 10;
fn cases() -> Vec<Case> {
    let c = |name, size, rate, args, pix, codec, fields, off| Case { name, size, rate, args, pix, codec, fields, off };
    let exact = (0, 0, 0.0);
    let mpeg2 = (5, 5, 0.4);
    let dv = (3, 3, 0.4);
    vec![
        // MPEG-2: program and transport streams, MOV, MXF
        c("m2.mpg", (720, 576), "25", &["-c:v", "mpeg2video", "-b:v", "8M", "-g", "12", "-bf", "2", "-f", "vob"], "yuv420p", "mpeg2", None, mpeg2),
        c("m2i.mpg", (720, 576), "25", &["-c:v", "mpeg2video", "-b:v", "8M", "-g", "12", "-bf", "2", "-flags", "+ildct+ilme", "-field_order", "tt", "-top", "1", "-f", "vob"], "yuv420p", "mpeg2", Some(true), mpeg2),
        c("m2.ts", (1280, 720), "50", &["-c:v", "mpeg2video", "-b:v", "20M", "-g", "12", "-bf", "2"], "yuv420p", "mpeg2", None, mpeg2),
        c("m2v1.mov", (1920, 1080), "25", &["-c:v", "mpeg2video", "-b:v", "40M", "-g", "1"], "yuv422p", "mpeg2", None, mpeg2),
        c("m2.mxf", (1920, 1080), "25", &["-c:v", "mpeg2video", "-b:v", "50M", "-g", "12", "-bf", "2"], "yuv422p", "mpeg2", None, mpeg2),
        // HDV: 1440 samples a line, in transport streams and MOV
        c("hdv.m2t", (1440, 1080), "25", &["-c:v", "mpeg2video", "-b:v", "25M", "-g", "12", "-bf", "2", "-flags", "+ildct+ilme", "-field_order", "tt", "-top", "1", "-aspect", "16:9", "-f", "mpegts"], "yuv420p", "mpeg2", Some(true), mpeg2),
        c("hdv3.mov", (1440, 1080), "25", &["-c:v", "mpeg2video", "-b:v", "25M", "-g", "12", "-bf", "2", "-flags", "+ildct+ilme", "-field_order", "tt", "-top", "1", "-aspect", "16:9", "-tag:v", "hdv3"], "yuv420p", "mpeg2", Some(true), mpeg2),
        c("hdv1.mov", (1280, 720), "30000/1001", &["-c:v", "mpeg2video", "-b:v", "19M", "-g", "6", "-bf", "0", "-tag:v", "hdv1"], "yuv420p", "mpeg2", None, mpeg2),
        // DV of 25 Mb/s, DVCPRO, DVCPRO 50
        c("dv-pal.dv", (720, 576), "25", &["-c:v", "dvvideo", "-f", "dv"], "yuv420p", "dv", Some(false), dv),
        c("dv-pal.avi", (720, 576), "25", &["-c:v", "dvvideo"], "yuv420p", "dv", Some(false), dv),
        c("dv-pal.mov", (720, 576), "25", &["-c:v", "dvvideo"], "yuv420p", "dv", Some(false), dv),
        c("dv-ntsc.mov", (720, 480), "30000/1001", &["-c:v", "dvvideo"], "yuv411p", "dv", Some(false), dv),
        c("dv-ntsc.avi", (720, 480), "30000/1001", &["-c:v", "dvvideo"], "yuv411p", "dv", Some(false), dv),
        c("dvcpro-pal.mov", (720, 576), "25", &["-c:v", "dvvideo"], "yuv411p", "dv", Some(false), dv),
        c("dvcpro-pal.mxf", (720, 576), "25", &["-c:v", "dvvideo"], "yuv411p", "dv", Some(false), dv),
        c("dvcpro50-pal.mov", (720, 576), "25", &["-c:v", "dvvideo"], "yuv422p", "dv", Some(false), dv),
        c("dvcpro50-ntsc.mov", (720, 480), "30000/1001", &["-c:v", "dvvideo"], "yuv422p", "dv", Some(false), dv),
        c("dvcpro50-pal.mxf", (720, 576), "25", &["-c:v", "dvvideo"], "yuv422p", "dv", Some(false), dv),
        // Motion JPEG
        c("mj422.mov", (640, 360), "25", &["-c:v", "mjpeg", "-q:v", "2"], "yuvj422p", "mjpeg", None, (3, 3, 0.4)),
        c("mj420.mov", (640, 360), "25", &["-c:v", "mjpeg", "-q:v", "2"], "yuvj420p", "mjpeg", None, (3, 3, 0.4)),
        c("mj422.avi", (640, 360), "25", &["-c:v", "mjpeg", "-q:v", "2"], "yuvj422p", "mjpeg", None, (3, 3, 0.4)),
        c("mj420.avi", (640, 360), "30000/1001", &["-c:v", "mjpeg", "-q:v", "2"], "yuvj420p", "mjpeg", None, (3, 3, 0.4)),
        // not compressed
        c("v210.mov", (1280, 720), "25", &["-c:v", "v210"], "yuv422p10le", "v210", None, exact),
        c("v210-odd.mov", (1998, 1080), "24", &["-c:v", "v210"], "yuv422p10le", "v210", None, exact),
        c("v210-sd.mov", (720, 486), "30000/1001", &["-c:v", "v210"], "yuv422p10le", "v210", None, exact),
        c("2vuy.mov", (1280, 720), "25", &["-c:v", "rawvideo", "-tag:v", "2vuy"], "uyvy422", "uyvy", None, exact),
        c("yuvs.mov", (1280, 720), "25", &["-c:v", "rawvideo", "-tag:v", "yuvs"], "yuyv422", "yuyv", None, exact),
        c("v210.avi", (1280, 720), "25", &["-c:v", "v210"], "yuv422p10le", "v210", None, exact),
        c("uyvy.avi", (720, 576), "25", &["-c:v", "rawvideo"], "uyvy422", "uyvy", None, exact),
        c("yuy2.avi", (720, 576), "25", &["-c:v", "rawvideo"], "yuyv422", "yuyv", None, exact),
        c("i420.avi", (640, 360), "25", &["-c:v", "rawvideo"], "yuv420p", "raw_video", None, exact),
        c("rgb24.avi", (642, 360), "25", &["-c:v", "rawvideo"], "bgr24", "raw_video", None, exact),
        c("rgb32.avi", (640, 360), "25", &["-c:v", "rawvideo"], "bgra", "raw_video", None, exact),
    ]
}
fn fixture(c: &Case) -> Option<PathBuf> {
    make(&format!("legacy-{}", c.name), |o| {
        // coarse enough for codecs of 25 Mb/s, with its numbers, and lines of two moments where it has fields
        let (w, h) = c.size;
        let rate: Vec<&str> = c.rate.split('/').collect();
        let (a, b): (u32, u32) = (rate[0].parse().unwrap(), rate.get(1).map_or(1, |x| x.parse().unwrap()));
        let full = |r: String, n: u32| format!("{},noise=alls=6:allf=t", source(w, h, &r, n));
        let src = match c.fields {
            None => full(c.rate.into(), N),
            Some(top) => format!("{},tinterlace=mode={},setfield={}", full(format!("{}/{b}", a * 2), N * 2), if top { "interleave_top" } else { "interleave_bottom" }, if top { "tff" } else { "bff" }),
        };
        let mut v = vec!["-v", "error", "-y", "-f", "lavfi", "-i", &src, "-pix_fmt", c.pix];
        v.extend(c.args);
        v.push(o);
        run("ffmpeg", &v);
    })
}
/// Planes as ffmpeg decodes them, of 8 bits or as codes of 10, one after the other.
fn theirs(p: &Path, pix: &str) -> Vec<u8> {
    let o = Command::new("ffmpeg").args(["-timelimit", "600"]).args(["-v", "error", "-idct", "simple", "-i"]).arg(p).args(["-map", "0:v:0", "-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", pix, "-"]).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    o.stdout
}
/// Luma and colours of a picture, as (width, height, samples) each, Y then Cb then Cr (or R, G, B); codes of 8 or of 10 bits.
fn ours(f: &VideoFrame, w: usize, h: usize) -> (String, Vec<(usize, usize, Vec<u16>)>) {
    let fmt = f.pb.format().to_be_bytes();
    let name = String::from_utf8_lossy(&fmt).into_owned();
    let plane = |k: usize, columns: usize, lines: usize, step: usize, first: usize| -> (usize, usize, Vec<u16>) {
        let wide = matches!(&fmt, b"x420" | b"x422" | b"xf20" | b"xf22");
        let v = f
            .pb
            .map_read(k, |d, row| {
                let at = |x: usize, y: usize| {
                    let i = x * step + first;
                    if wide { u16::from_le_bytes([d[y * row + i * 2], d[y * row + i * 2 + 1]]) >> 6 } else { d[y * row + i] as u16 }
                };
                (0..lines).flat_map(|y| (0..columns).map(move |x| (x, y))).map(|(x, y)| at(x, y)).collect()
            })
            .unwrap();
        (columns, lines, v)
    };
    let planes = match &fmt {
        b"BGRA" => vec![plane(0, w, h, 4, 2), plane(0, w, h, 4, 1), plane(0, w, h, 4, 0)],
        b"420v" | b"420f" | b"x420" | b"xf20" => vec![plane(0, w, h, 1, 0), plane(1, w / 2, h / 2, 2, 0), plane(1, w / 2, h / 2, 2, 1)],
        b"444v" | b"444f" => vec![plane(0, w, h, 1, 0), plane(1, w, h, 2, 0), plane(1, w, h, 2, 1)],
        _ => vec![plane(0, w, h, 1, 0), plane(1, w / 2, h, 2, 0), plane(1, w / 2, h, 2, 1)],
    };
    (name, planes)
}
fn check(c: &Case, p: &Path) {
    let (w, h) = (c.size.0 as usize, c.size.1 as usize);
    let m = probe(p).unwrap_or_else(|e| panic!("{e:#}"));
    let v = &m.video[0];
    assert_eq!((v.codec.as_str(), v.coded_w, v.coded_h.min(c.size.1), v.frames), (c.codec, c.size.0, c.size.1, N as i64), "{v:?}");
    assert_eq!((v.interlaced, v.interlaced && v.top_field_first), (c.fields.is_some(), c.fields == Some(true)), "{v:?}");
    let s = open_video(p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{e:#}"));
    // planes of ffmpeg: the layout that the stream has
    let pix = match c.pix {
        "uyvy422" | "yuyv422" => "yuv422p",
        "bgr24" | "bgra" => "gbrp",
        x => x,
    };
    let all = theirs(p, pix);
    let (cw, ch) = match pix {
        "yuv420p" | "yuvj420p" => (w / 2, h / 2),
        "yuv411p" => (w / 4, h),
        "gbrp" => (w, h),
        _ => (w / 2, h),
    };
    let deep = pix.ends_with("10le");
    let b = if deep { 2 } else { 1 };
    let size = (w * h + 2 * cw * ch) * b;
    assert_eq!(all.len(), size * N as usize, "ffmpeg decodes another number of pictures");
    let (mut worst, mut worst_c, mut sum, mut sum_c, mut said) = (0u32, 0u32, 0f64, 0f64, String::new());
    for k in (0..N as usize).chain([7, 2, 9]) {
        let f = s.get(k as i64).unwrap_or_else(|e| panic!("picture {k}: {e:#}"));
        assert!(!f.concealed);
        let (name, mine) = ours(&f, w, h);
        said = name;
        let d = &all[k * size..][..size];
        let at = |i: usize| if deep { u16::from_le_bytes([d[i * 2], d[i * 2 + 1]]) } else { d[i] as u16 };
        let y: Vec<u16> = (0..w * h).map(at).collect();
        let (u, r): (Vec<u16>, Vec<u16>) = ((0..cw * ch).map(|i| at(w * h + i)).collect(), (0..cw * ch).map(|i| at(w * h + cw * ch + i)).collect());
        // (gbrp is green, blue, red)
        let want = if pix == "gbrp" { vec![(w, h, r), (w, h, y), (w, h, u)] } else { vec![(w, h, y), (cw, ch, u), (cw, ch, r)] };
        if said == "BGRA" && pix != "gbrp" {
            // the system's JPEG decoder takes not every kind: the system's reader of photographs does, and gives RGB
            let o = theirs(p, "gbrp");
            let d = &o[k * w * h * 3..][..w * h * 3];
            for (c, plane) in [(0, 2), (1, 0), (2, 1)] {
                sum_c += mine[c].2.iter().zip(&d[plane * w * h..]).map(|(x, y)| x.abs_diff(*y as u16) as f64).sum::<f64>() / (w * h) as f64 / 3.0;
            }
            continue;
        }
        for (n, (a, b)) in mine.iter().zip(&want).enumerate() {
            let scale = if deep { 4 } else { 1 };
            let colour = n > 0 && pix != "gbrp";
            if (a.0, a.1) != (b.0, b.1) {
                // another grid of colours than that of the stream: as the stream has them, the mean of what lies under each
                let mut off = 0f64;
                for (y, x) in (0..b.1).flat_map(|y| (0..b.0).map(move |x| (y, x))) {
                    let lines: &[usize] = match (a.1 / b.1, c.fields.is_some()) {
                        (1, _) => &[y],
                        (_, false) => &[2 * y, 2 * y + 1],
                        // lines of the same field
                        (_, true) => &[y / 2 * 4 + y % 2, y / 2 * 4 + y % 2 + 2],
                    };
                    let got: f64 = lines.iter().filter(|l| **l < a.1).map(|l| a.2[l * a.0 + x * (a.0 / b.0)] as f64).sum::<f64>() / lines.iter().filter(|l| **l < a.1).count().max(1) as f64;
                    off += (got - b.2[y * b.0 + x] as f64).abs();
                }
                sum_c += off / b.2.len() as f64 / 2.0;
                continue;
            }
            let off = a.2.iter().zip(&b.2).map(|(x, y)| x.abs_diff(*y) as u32).max().unwrap_or(0).div_ceil(scale);
            let mean = a.2.iter().zip(&b.2).map(|(x, y)| x.abs_diff(*y) as f64).sum::<f64>() / a.2.len() as f64;
            if colour {
                worst_c = worst_c.max(off);
                sum_c += mean / 2.0;
            } else {
                worst = worst.max(off);
                sum += mean;
            }
        }
    }
    let (mean, mean_c) = (sum / (N + 3) as f64, sum_c / (N + 3) as f64);
    let what = format!("{said}, luma within {worst} (mean {mean:.3}), colours within {worst_c} (mean {mean_c:.3})");
    println!("{}: {what}", c.name);
    assert!(worst <= c.off.0 && worst_c <= c.off.1 && mean <= c.off.2 && mean_c <= c.off.2 * 4.0, "{what}");
    // a picture of it, small; and a line of time that fits
    let (tw, th, px) = thumbnail(p, 0, s.frame_pts(4), 160, 160, true).unwrap();
    assert!(tw <= 160 && th <= 160 && px.iter().any(|v| *v > 64));
}
#[test]
fn reference_vectors() {
    home();
    let only = std::env::var("ONLY").ok();
    let mut bad = vec![];
    for c in cases().iter().filter(|c| only.as_deref().is_none_or(|o| c.name.starts_with(o))) {
        let Some(p) = fixture(c) else { return };
        if std::panic::catch_unwind(|| check(c, &p)).is_err() {
            bad.push(c.name);
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
/// DVCPRO HD: what it is is known of every kind and every container; its pictures are the system's, where it has a decoder for them, else an error of the
/// kind that a decoder would take away.
#[test]
fn dvcpro_hd_is_told() {
    home();
    let mut asked = 0;
    for (name, size, rate, fields) in [
        ("hd1080i50.mov", (1440, 1080), "25", Some(true)),
        ("hd1080i50.mxf", (1440, 1080), "25", Some(true)),
        ("hd1080i60.mov", (1280, 1080), "30000/1001", Some(true)),
        ("hd1080i60.mxf", (1280, 1080), "30000/1001", Some(true)),
        ("hd720p60.mov", (960, 720), "60000/1001", None),
        ("hd720p50.mxf", (960, 720), "50", None),
        ("hd720p50.avi", (960, 720), "50", None),
    ] {
        let c = Case { name, size, rate, args: &["-c:v", "dvvideo"], pix: "yuv422p", codec: "dv", fields, off: (0, 0, 0.0) };
        let Some(p) = fixture(&c) else { return };
        let m = probe(&p).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        let v = &m.video[0];
        assert_eq!((v.codec.as_str(), v.coded_w, v.coded_h, v.frames), ("dv", size.0, size.1, N as i64), "{name}: {v:?}");
        assert_eq!((v.interlaced, v.interlaced && v.top_field_first), (fields.is_some(), fields == Some(true)), "{name}: {v:?}");
        let e = match open_video(&p, 0, OpenOptions::default()).and_then(|s| s.get(0)) {
            Ok(f) => {
                println!("{name}: {} x {} by the system", f.pb.width(), f.pb.height());
                continue;
            }
            Err(e) => e,
        };
        assert_eq!(MediaError::of(&e), Some(Fault::Decoder), "{name}: {e:#}");
        assert!(format!("{e:#}").contains("media extension"), "{name}: {e:#}");
        asked += 1;
    }
    println!("{asked} without a decoder");
}
/// Files that are cut or that lie about their size: an error that says so, before anything is made of that size; never a panic.
#[test]
fn damage_is_said() {
    home();
    let all = cases();
    let file = |n: &str| all.iter().find(|c| c.name == n).and_then(fixture);
    let out = dir().join("out");
    std::fs::create_dir_all(&out).unwrap();
    let to = |n: &str| out.join(format!("{}-legacy-{n}", std::process::id()));
    // pictures larger than what there is of them
    let Some(rgb) = file("rgb24.avi") else { return };
    let whole = std::fs::read(&rgb).unwrap();
    let at = whole.windows(4).position(|w| w == b"strf").unwrap() + 8;
    for (w, h) in [(16_000i32, 16_000i32), (16_000, -16_000), (644, 360), (642, 400)] {
        let mut d = whole.clone();
        d[at + 4..at + 8].copy_from_slice(&w.to_le_bytes());
        d[at + 8..at + 12].copy_from_slice(&h.to_le_bytes());
        let p = to("large.avi");
        std::fs::write(&p, d).unwrap();
        let t = std::time::Instant::now();
        let s = open_video(&p, 0, OpenOptions::default()).unwrap();
        let e = s.get(0).err().unwrap_or_else(|| panic!("{w} x {h} is a picture"));
        assert_eq!(MediaError::of(&e), Some(Fault::Damaged), "{e:#}");
        assert!(t.elapsed().as_secs() < 5);
    }
    // (ffmpeg writes lines from above, with a height below zero) the same lines from below, as Windows has them
    let mut d = whole.clone();
    d[at + 8..at + 12].copy_from_slice(&360i32.to_le_bytes());
    let p = to("below.avi");
    std::fs::write(&p, d).unwrap();
    let px = |p: &Path, y: usize| open_video(p, 0, OpenOptions::default()).unwrap().get(0).unwrap().pb.map_read(0, |d, row| d[y * row..][..642 * 4].to_vec()).unwrap();
    assert!((0..360).step_by(37).all(|y| px(&p, y) == px(&rgb, 359 - y)));
    // planes the other way round
    let i420 = file("i420.avi").unwrap();
    let d: Vec<u8> = std::fs::read(&i420).unwrap();
    let mut y = d.clone();
    for i in 0..d.len() - 4 {
        if &d[i..i + 4] == b"I420" {
            y[i..i + 4].copy_from_slice(b"YV12");
        }
    }
    let p = to("yv12.avi");
    std::fs::write(&p, y).unwrap();
    let uv = |p: &Path| open_video(p, 0, OpenOptions::default()).unwrap().get(3).unwrap().pb.map_read(1, |d, _| [d[0], d[1], d[200], d[201]]).unwrap();
    let (a, b) = (uv(&i420), uv(&p));
    assert_eq!(a, [b[1], b[0], b[3], b[2]]);
    // cut short: the pictures before the cut are whole, the rest is an error
    for n in ["v210.mov", "2vuy.mov", "dvcpro50-pal.mov", "uyvy.avi", "m2.mpg"] {
        let f = file(n).unwrap();
        let d = std::fs::read(&f).unwrap();
        let p = to(n);
        std::fs::write(&p, &d[..d.len() * 6 / 10]).unwrap();
        if let Ok(s) = open_video(&p, 0, OpenOptions::default()) {
            let got: Vec<bool> = (0..s.frame_count()).map(|k| s.get(k).is_ok_and(|f| !f.concealed)).collect();
            assert!(got.iter().take(3).all(|x| *x) || s.frame_count() < 3, "{n}: {got:?}");
            println!("{n}: {got:?}");
        }
        std::fs::remove_file(p).unwrap();
    }
    // wrong bytes in the headers
    let mut r = Rng(5);
    for (n, f) in [("a.avi", &rgb), ("b.avi", &file("v210.avi").unwrap()), ("c.avi", &file("dv-ntsc.avi").unwrap()), ("d.mov", &file("v210-sd.mov").unwrap())] {
        let d = std::fs::read(f).unwrap();
        let from = if n.ends_with("mov") { d.windows(4).position(|w| w == b"moov").unwrap() } else { 0 };
        for _ in 0..60 {
            let mut x = d.clone();
            for _ in 0..4 {
                let i = from + r.below(1000.min(d.len() - from));
                x[i] = r.below(256) as u8;
            }
            let p = to(n);
            std::fs::write(&p, x).unwrap();
            let _ = probe(&p);
            if let Ok(s) = open_video(&p, 0, OpenOptions::default()) {
                let _ = s.get(0);
            }
        }
        std::fs::remove_file(to(n)).unwrap();
    }
    for n in ["large.avi", "below.avi", "yv12.avi"] {
        std::fs::remove_file(to(n)).unwrap();
    }
}

/// A file of AVI with the pictures of one stream.
fn avi(w: u32, h: u32, chunks: &[Vec<u8>]) -> Vec<u8> {
    let le = |v: &[u32]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    let chunk = |id: &[u8; 4], d: &[u8]| [&id[..], &(d.len() as u32).to_le_bytes(), d, &[0][..d.len() % 2]].concat();
    let list = |id: &[u8; 4], d: &[u8]| chunk(b"LIST", &[&id[..], d].concat());
    let n = chunks.len() as u32;
    let big = chunks.iter().map(Vec::len).max().unwrap() as u32;
    let head = chunk(b"avih", &le(&[40_000, big * 25, 0, 0x10, n, 0, 1, big, w, h, 0, 0, 0, 0]));
    let stream = chunk(b"strh", &[&b"vidsMJPG"[..], &le(&[0, 0, 0, 1, 25, 0, n, big, 10_000, 0, 0, w | h << 16])].concat());
    let format = chunk(b"strf", &[&le(&[40, w, h, 1 | 24 << 16])[..], b"MJPG", &le(&[w * h * 3, 0, 0, 0, 0])].concat());
    let (mut movi, mut index) = (vec![], vec![]);
    for c in chunks {
        index.extend([&b"00dc"[..], &le(&[0x10, movi.len() as u32 + 4, c.len() as u32])].concat());
        movi.extend(chunk(b"00dc", c));
    }
    let all = [&b"AVI "[..], &list(b"hdrl", &[&head[..], &list(b"strl", &[stream, format].concat())].concat()), &list(b"movi", &movi), &chunk(b"idx1", &index)].concat();
    chunk(b"RIFF", &all)
}
/// The segments of a JPEG picture before its first scan, and the rest.
fn segments(d: &[u8]) -> (Vec<Vec<u8>>, Vec<u8>) {
    let (mut p, mut v) = (2, vec![]);
    while d[p + 1] != 0xda {
        let n = 2 + u16::from_be_bytes([d[p + 2], d[p + 3]]) as usize;
        v.push(d[p..p + n].to_vec());
        p += n;
    }
    (v, d[p..].to_vec())
}
/// The picture with `first` instead of its first segments of applications, with or without its tables.
fn made(d: &[u8], first: &[u8], tables: bool) -> Vec<u8> {
    let (v, rest) = segments(d);
    let kept: Vec<u8> = v.into_iter().filter(|s| !matches!(s[1], 0xe0..=0xef | 0xfe) && (tables || s[1] != 0xc4)).flatten().collect();
    [&[0xff, 0xd8], first, &kept[..], &rest[..]].concat()
}
/// Motion JPEG of two fields in a sample (AVI with and without its marks, MOV), with the tables that all have and without: every line is of the picture and of
/// the field that it belongs to; what is first in the sample is first in time.
#[test]
fn motion_jpeg_of_fields() {
    home();
    if !have_ffmpeg() {
        return;
    }
    let out = dir().join("out").join(format!("{}-fields", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let (w, h) = (640usize, 352usize);
    let at = |n: &str| out.join(n).to_string_lossy().into_owned();
    // fields that move a lot: two pictures of the pattern
    let src = format!("testsrc2=s={w}x{h}:r=50:d=0.4,scroll=h=0.03:v=0.02,format=yuvj422p");
    for (which, name) in [("eq(mod(n,2),0)", "a"), ("eq(mod(n,2),1)", "b")] {
        // (lines 0, 2, 4 of the pictures at even moments, 1, 3, 5 of the others)
        let lines = if name == "a" { "top" } else { "bottom" };
        let f = format!("select='{which}',field={lines}");
        run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", &src, "-vf", &f, "-fps_mode", "passthrough", "-pix_fmt", "yuvj422p", "-c:v", "mjpeg", "-q:v", "2", "-huffman", "default", &at(&format!("{name}%02d.jpg"))]);
    }
    let n = 10usize;
    let read = |name: &str| -> Vec<Vec<u8>> { (1..=n).map(|k| std::fs::read(at(&format!("{name}{k:02}.jpg"))).unwrap()).collect() };
    // (upper, lower)
    let fields = [read("a"), read("b")];
    let rgb = |name: &str| -> Vec<u8> {
        let o = Command::new("ffmpeg").args(["-timelimit", "600"]).args(["-v", "error", "-i", &at(&format!("{name}%02d.jpg")), "-f", "rawvideo", "-pix_fmt", "bgra", "-"]).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        o.stdout
    };
    let decoded = [rgb("a"), rgb("b")];
    let mark = |v: u8| [&[0xff, 0xe0, 0, 16][..], b"AVI1", &[v, 0, 0, 0, 0, 0, 0, 0, 0, 0]].concat();
    // the mean difference to the picture whose even lines are of field `even` of `decoded`
    let off = |f: &VideoFrame, k: usize, even: usize| -> f64 {
        let size = w * h / 2 * 4;
        f.pb.map_read(0, |d, row| {
            (0..h)
                .map(|y| {
                    let want = &decoded[(y + even) % 2][k * size + y / 2 * w * 4..][..w * 4];
                    d[y * row..][..w * 4].iter().zip(want).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / (w * 4) as f64
                })
                .sum::<f64>()
                / h as f64
        })
        .unwrap()
    };
    let entry = |fiel: u8| bmff::visual(b"mjpa", w as u16, h as u16, &[&bmff::bx(b"fiel", &[&[2, fiel]])]);
    for tables in [true, false] {
        for upper_first in [true, false] {
            let (first, second) = if upper_first { (0, 1) } else { (1, 0) };
            let of = |marks: [Vec<u8>; 2], gap: usize| -> Vec<Vec<u8>> {
                (0..n).map(|k| [made(&fields[first][k], &marks[0], tables), vec![0; gap], made(&fields[second][k], &marks[1], tables)].concat()).collect()
            };
            let name = format!("{tables}-{upper_first}");
            let avi_marks = [mark(1 + first as u8), mark(1 + second as u8)];
            std::fs::write(at(&format!("{name}.avi")), avi(w as u32, h as u32, &of(avi_marks, 0))).unwrap();
            let pictures = of([vec![], vec![]], 6);
            let sizes: Vec<u32> = pictures.iter().map(|p| p.len() as u32).collect();
            let t = bmff::T { uniform: 0, sizes, ..bmff::video(entry(if upper_first { 1 } else { 6 }), 25, 1, n as u32, 64, w as u32, h as u32) };
            let head = bmff::ftyp(b"qt  ");
            let data = [vec![0; 64 - 8 - head.len()], pictures.concat()].concat();
            std::fs::write(at(&format!("{name}.mov")), [head, bmff::bx(b"mdat", &[&data]), bmff::moov(25, n as u32, &[t], &[])].concat()).unwrap();
            for ext in ["avi", "mov"] {
                let p = out.join(format!("{name}.{ext}"));
                let i = probe(&p).unwrap_or_else(|e| panic!("{name}.{ext}: {e:#}"));
                let v = &i.video[0];
                assert_eq!((v.codec.as_str(), v.width, v.height, v.frames), ("mjpeg", w as u32, h as u32, n as i64), "{name}.{ext}");
                let s = open_video(&p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{name}.{ext}: {e:#}"));
                let v = s.info();
                assert_eq!((v.interlaced, v.top_field_first), (true, upper_first), "{name}.{ext}");
                for k in (0..n).chain([9, 2, 7]) {
                    let f = s.get(k as i64).unwrap_or_else(|e| panic!("{name}.{ext}: {e:#}"));
                    let (right, other) = (off(&f, k, 0), off(&f, k, 1));
                    assert!(right < 2.0 && other > 3.0 * right && !f.concealed, "{name}.{ext}: picture {k} is off by {right:.2}, with the fields the other way round by {other:.2}");
                }
                let (tw, th, px) = thumbnail(&p, 0, s.frame_pts(4), 160, 160, true).unwrap();
                assert!(tw <= 160 && th <= 160 && px.iter().any(|v| *v > 64));
            }
        }
    }
    // the same order as another reader has it
    let p = out.join("true-false.avi");
    let o = theirs(&p, "bgra");
    assert_eq!(o.len(), n * w * h * 4);
    let f = open_video(&p, 0, OpenOptions::default()).unwrap().get(3).unwrap();
    let d = &o[3 * w * h * 4..];
    let mean = f.pb.map_read(0, |px, row| (0..h).map(|y| px[y * row..][..w * 4].iter().zip(&d[y * w * 4..]).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>()).sum::<f64>() / (w * h * 4) as f64).unwrap();
    assert!(mean < 2.0, "off by {mean:.2} from ffmpeg");
    // whole pictures without their tables
    let chunks: Vec<Vec<u8>> = fields[0].iter().map(|d| made(d, &mark(0), false)).collect();
    let p = out.join("whole.avi");
    std::fs::write(&p, avi(w as u32, h as u32 / 2, &chunks)).unwrap();
    let s = open_video(&p, 0, OpenOptions::default()).unwrap();
    assert!(!s.info().interlaced && (0..n as i64).all(|k| s.get(k).is_ok_and(|f| (f.pb.width(), f.pb.height()) == (w as u32, h as u32 / 2))));
    // ... and in a movie as Motion JPEG A, one a sample: the decoder of JPEG takes them
    let pictures: Vec<Vec<u8>> = fields[0].iter().map(|d| made(d, &[0xff, 0xe1, 0, 6, b'm', b'j', b'p', b'g'], true)).collect();
    let sizes: Vec<u32> = pictures.iter().map(|p| p.len() as u32).collect();
    let t = bmff::T { uniform: 0, sizes, ..bmff::video(bmff::visual(b"mjpa", w as u16, h as u16 / 2, &[]), 25, 1, n as u32, 64, w as u32, h as u32 / 2) };
    let head = bmff::ftyp(b"qt  ");
    let data = [vec![0; 64 - 8 - head.len()], pictures.concat()].concat();
    let p = out.join("whole.mov");
    std::fs::write(&p, [head, bmff::bx(b"mdat", &[&data]), bmff::moov(25, n as u32, &[t], &[])].concat()).unwrap();
    let s = open_video(&p, 0, OpenOptions::default()).unwrap();
    assert!((0..n as i64).all(|k| s.get(k).is_ok_and(|f| !f.concealed && (f.pb.width(), f.pb.height()) == (w as u32, h as u32 / 2))), "Motion JPEG A");
    // one field in a chunk: said when it is opened
    let p = out.join("single.avi");
    std::fs::write(&p, avi(w as u32, h as u32, &fields[0])).unwrap();
    let e = open_video(&p, 0, OpenOptions::default()).err().map(|e| format!("{e:#}")).unwrap();
    assert!(e.contains("one field in a chunk"), "{e}");
    // a second field that is not there any more, or is of another size: that picture alone is an error
    let mut chunks: Vec<Vec<u8>> = (0..n).map(|k| [made(&fields[0][k], &mark(1), true), made(&fields[1][k], &mark(2), true)].concat()).collect();
    let half = made(&fields[0][3], &mark(1), true).len();
    chunks[3].truncate(half);
    let at_size = chunks[5].windows(2).rposition(|w| w == [0xff, 0xc0]).unwrap() + 5;
    chunks[5][at_size..at_size + 2].copy_from_slice(&60_000u16.to_be_bytes());
    let p = out.join("damaged.avi");
    std::fs::write(&p, avi(w as u32, h as u32, &chunks)).unwrap();
    let s = open_video(&p, 0, OpenOptions::default()).unwrap();
    let wrong: Vec<usize> = (0..n).filter(|k| s.get(*k as i64).is_err()).collect();
    assert_eq!(wrong, [3, 5]);
    assert_eq!(s.get(3).err().and_then(|e| MediaError::of(&e)), Some(Fault::Damaged));
    std::fs::remove_dir_all(&out).unwrap();
}
