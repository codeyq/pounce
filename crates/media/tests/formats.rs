//! docs/FORMATS.md: every size family and rate written and read back frame-exactly; interlace, pixel aspect, alpha.
mod common;
use common::*;
use pn_base::*;
use pn_media::*;
use std::path::PathBuf;

const SIZES: [(u32, u32); 26] = [
    (1280, 720),
    (1920, 1080),
    (2048, 1080),
    (2048, 1152),
    (2560, 1440),
    (2688, 1512),
    (2720, 1530),
    (3840, 2160),
    (4096, 2160),
    (3840, 1600),
    (4096, 1716),
    (3840, 2880),
    (5120, 2880),
    (5120, 2700),
    (5312, 2988),
    (5760, 3240),
    (6144, 3456),
    (7680, 4320),
    (8192, 4320),
    (1080, 1920),
    (2160, 3840),
    (1512, 2688),
    (1080, 1350),
    (1080, 1080),
    (2160, 2160),
    (1920, 1920),
];
fn out(name: &str) -> PathBuf {
    home();
    let d = dir().join("out");
    std::fs::create_dir_all(&d).unwrap();
    d.join(format!("{}-{name}", std::process::id()))
}
/// Number strip over a gradient, written straight into the planes.
fn fill(pb: &mut NewPixelBuffer, n: i64) {
    let wide = !matches!(&pb.format().to_be_bytes(), b"420v" | b"420f");
    for p in 0..pb.planes() {
        let (w, h) = (pb.plane_size(p).0 as usize, pb.plane_size(p).1 as usize);
        let (bw, bh) = (w / (BITS + 2), h / 8);
        pb.map_write(p, |d, bpr| {
            for (y, row) in d.chunks_mut(bpr).take(h).enumerate() {
                for x in 0..if p == 0 { w } else { w * 2 } {
                    let v = if p > 0 {
                        128
                    } else if y < bh * 2 && x >= bw && x < bw * (BITS + 1) {
                        if (n >> (x / bw - 1) & 1 == 1) == (y < bh) { 235 } else { 16 }
                    } else {
                        40 + ((x + y + n as usize * 8) / 16 % 128)
                    };
                    if wide { row[x * 2..x * 2 + 2].copy_from_slice(&((v as u16) << 8).to_le_bytes()) } else { row[x] = v as u8 }
                }
            }
        })
        .unwrap();
    }
}
fn round_trip(codec: VideoCodec, ext: &str, w: u32, h: u32, rate: FrameRate, frames: i64) -> Result<()> {
    let p = out(&format!("{codec:?}-{w}x{h}-{}-{}.{ext}", rate.num, rate.den));
    let s = WriterSettings {
        codec,
        width: w,
        height: h,
        rate,
        bitrate: if codec.is_prores() { 0 } else { (w as u64 * h as u64 * 8).clamp(4_000_000, 200_000_000) },
        audio: AudioCodec::None,
        start_timecode: Some(0),
        ..Default::default()
    };
    let mut wr = create_writer(&p, &s)?;
    for n in 0..frames {
        let mut pb = wr.pixel_buffer()?;
        fill(&mut pb, n);
        wr.append_video(n, pb.freeze())?
    }
    wr.finish()?;
    let m = probe(&p)?;
    let v = &m.video[0];
    assert_eq!((v.width, v.height, v.rate, v.frames), (w, h, rate, frames), "{codec:?}");
    let src = open_video(&p, 0, OpenOptions::default())?;
    for i in (0..frames).chain((0..frames).rev()) {
        let f = src.get(i)?;
        assert_eq!((number(&f), f.pts), (Some(i), rate.from_frame(i)), "{codec:?} {w}x{h}");
        assert_eq!((f.crop[2] as u32, f.crop[3] as u32), (w, h));
    }
    let (tw, th, _) = thumbnail(&p, 0, Time::ZERO, 320, 320, false)?;
    assert!(tw.max(th) == 320 && ((tw as f64 / th as f64) / (w as f64 / h as f64) - 1.).abs() < 0.02, "{tw}x{th}");
    std::fs::remove_file(&p)?;
    Ok(())
}
#[test]
#[ignore = "version gate only: many hardware encoder sessions"]
fn every_size() {
    let _turn = encoder();
    for (w, h) in SIZES {
        let n = if w * h > 9_000_000 { 4 } else { 8 };
        for (codec, ext) in [(VideoCodec::Hevc10, "mp4"), (VideoCodec::Prores422, "mov"), (VideoCodec::H264, "mp4")] {
            match round_trip(codec, ext, w, h, FrameRate::new(24, 1), n) {
                Ok(()) => {}
                // H.264 ends at level 5.2; the writer must say so instead of writing something broken
                Err(e) if codec == VideoCodec::H264 && w.max(h) > 4096 => eprintln!("H.264 {w}x{h}: {e:#}"),
                Err(e) => panic!("{codec:?} {w}x{h}: {e:#}"),
            }
        }
    }
}
#[test]
#[ignore = "version gate only: many hardware encoder sessions"]
fn every_rate() {
    let _turn = encoder();
    for (n, d) in [
        (24000, 1001),
        (24, 1),
        (25, 1),
        (30000, 1001),
        (30, 1),
        (48000, 1001),
        (48, 1),
        (50, 1),
        (60000, 1001),
        (60, 1),
        (100, 1),
        (120000, 1001),
        (120, 1),
        (200, 1),
        (240000, 1001),
        (240, 1),
        (12, 1),
        (15, 1),
        (18, 1),
    ] {
        for codec in [VideoCodec::Hevc10, VideoCodec::Prores422, VideoCodec::H264] {
            round_trip(codec, "mov", 1280, 720, FrameRate::new(n, d), 24).unwrap_or_else(|e| panic!("{codec:?} {n}/{d}: {e:#}"))
        }
    }
}
#[test]
#[ignore = "version gate only: many hardware encoder sessions"]
fn every_writer_codec_at_uhd_120() {
    let _turn = encoder();
    for codec in [VideoCodec::Hevc, VideoCodec::Hevc10, VideoCodec::Hevc42210, VideoCodec::Prores422Hq, VideoCodec::Prores4444] {
        round_trip(codec, "mov", 3840, 2160, FrameRate::new(120, 1), 10).unwrap_or_else(|e| panic!("{codec:?}: {e:#}"))
    }
}
/// Luma row as 0..1 values.
fn row(f: &VideoFrame, y: usize) -> Vec<f64> {
    let wide = !matches!(&f.pb.format().to_be_bytes(), b"420v" | b"420f" | b"422v" | b"422f");
    f.pb.map_read(0, |d, bpr| {
        (0..f.pb.width() as usize)
            .map(|x| {
                if wide {
                    u16::from_le_bytes([d[y * bpr + x * 2], d[y * bpr + x * 2 + 1]]) as f64 / 65535.
                } else {
                    d[y * bpr + x] as f64 / 255.
                }
            })
            .collect()
    })
    .unwrap()
}
/// Interlaced material comes as woven frames: even lines show one instant, odd lines the next, with the right field order.
#[test]
fn interlaced() {
    if !have_ffmpeg() {
        return;
    }
    let (w, h) = (1920usize, 1080usize);
    for (name, tff, args) in [
        (
            "i_mpeg2_tff.mov",
            true,
            &["-c:v", "mpeg2video", "-pix_fmt", "yuv422p", "-b:v", "50M", "-g", "12", "-bf", "2", "-flags", "+ildct+ilme", "-top", "1"][..],
        ),
        (
            "i_mpeg2_bff.mov",
            false,
            &["-c:v", "mpeg2video", "-pix_fmt", "yuv422p", "-b:v", "50M", "-g", "12", "-bf", "2", "-flags", "+ildct+ilme", "-top", "0"],
        ),
        (
            "i_h264_tff.mp4",
            true,
            &[
                "-c:v",
                "libx264",
                "-threads",
                "4",
                "-preset",
                "veryfast",
                "-pix_fmt",
                "yuv420p",
                "-g",
                "25",
                "-bf",
                "2",
                "-flags",
                "+ildct+ilme",
                "-x264opts",
                "tff=1",
            ],
        ),
        (
            "i_h264_bff.mp4",
            false,
            &[
                "-c:v",
                "libx264",
                "-threads",
                "4",
                "-preset",
                "veryfast",
                "-pix_fmt",
                "yuv420p",
                "-g",
                "25",
                "-bf",
                "2",
                "-flags",
                "+ildct+ilme",
                "-x264opts",
                "bff=1",
            ],
        ),
        ("i_prores_tff.mov", true, &["-c:v", "prores_ks", "-profile:v", "2", "-pix_fmt", "yuv422p10le", "-flags", "+ildct"]),
    ] {
        let field = if tff { "interleave_top" } else { "interleave_bottom" };
        let src = format!("{},tinterlace=mode={field},setfield={}", source(w as u32, h as u32, "50", 60), if tff { "tff" } else { "bff" });
        let p = make(name, |o| {
            let mut a = vec!["-v", "error", "-y", "-f", "lavfi", "-i", &src];
            a.extend_from_slice(args);
            a.push(o);
            run("ffmpeg", &a);
        })
        .unwrap();
        let s = open_video(&p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        let i = s.info();
        assert_eq!((i.interlaced, i.top_field_first, i.frames, i.rate), (true, tff, 30, FrameRate::new(25, 1)), "{name}");
        for k in [0i64, 7, 29, 11] {
            let f = s.get(k).unwrap();
            assert_eq!((f.pb.width() as usize, f.crop[3] as usize), (w, h), "{name}");
            let rows: Vec<Vec<f64>> = (0..h).map(|y| row(&f, y)).collect();
            // a number per field, read from that field's lines only
            let num = |parity: usize| decode_number(w as f64, h as f64, |x, y| rows[(y as usize / 2 * 2 + parity).min(h - 1)][x as usize]);
            let (even, odd) = (num(0).unwrap_or(-1), num(1).unwrap_or(-1));
            let want = if tff { (2 * k, 2 * k + 1) } else { (2 * k + 1, 2 * k) };
            assert_eq!((even, odd), want, "{name}: frame {k}");
        }
    }
}
#[test]
fn anamorphic_and_clean_aperture() {
    if !have_ffmpeg() {
        return;
    }
    for (name, sar, w, h, dw) in [
        ("par_hdv.mov", "4/3", 1440, 1080, 1920),
        ("par_2x.mov", "2/1", 1920, 1080, 3840),
        ("par_133x.mov", "4/3", 3840, 2160, 5120),
        ("par_15.mov", "3/2", 1920, 1080, 2880),
        ("par_16.mov", "8/5", 2880, 1800, 4608),
        ("par_18.mov", "9/5", 1920, 1080, 3456),
    ] {
        let src = format!("{},setsar={sar}", source(w, h, "25", 6));
        let p = make(name, |o| {
            run(
                "ffmpeg",
                &["-v", "error", "-y", "-f", "lavfi", "-i", &src, "-c:v", "prores_ks", "-profile:v", "1", "-pix_fmt", "yuv422p10le", o],
            );
        })
        .unwrap();
        let s = open_video(&p, 0, OpenOptions::default()).unwrap();
        let i = s.info();
        assert!((i.width as i64 - dw).abs() <= 1 && i.height == h && i.coded_w == w, "{name}: {}x{} par {}", i.width, i.height, i.par);
        assert_eq!(number(&s.get(3).unwrap()), Some(3));
        let (tw, th, _) = thumbnail(&p, 0, Time::ZERO, 400, 400, true).unwrap();
        assert!((tw as f64 / th as f64 - dw as f64 / h as f64).abs() < 0.02, "{tw}x{th}");
    }
}
#[test]
fn alpha() {
    if !have_ffmpeg() {
        return;
    }
    // HEVC with an alpha layer: only VideoToolbox writes it, so the fixture is made once by hand (software encoder, through the guard):
    // tools/perf/guard run -- ffmpeg -f lavfi -i "testsrc2=size=640x360:rate=25,trim=end_frame=12,format=bgra,
    //   geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='255*X/W'" -c:v hevc_videotoolbox -require_sw 1 -alpha_quality 0.9 -b:v 8M -tag:v hvc1 alpha_hevc.mov
    let p = dir().join("alpha_hevc.mov");
    if p.exists() {
        let s = open_video(&p, 0, OpenOptions::default()).unwrap();
        assert!(s.info().alpha, "alpha not reported");
        for i in 0..s.frame_count() {
            let f = s.get(i).unwrap();
            assert_eq!((pn_gpu::fourcc_str(f.pb.format()).as_str(), f.planes.len()), ("v0a8", 3));
            f.pb.map_read(2, |d, bpr| {
                for x in [40usize, 320, 600] {
                    let a = d[200 * bpr + x] as f64 / 255.;
                    assert!((a - x as f64 / 640.).abs() < 0.05, "{a} at {x}")
                }
            })
            .unwrap();
        }
    } else {
        pn_base::skips::missing(&format!("{}", p.display()))
    }
    // ProRes 4444 keeps 16-bit alpha
    let src = format!("{},format=yuva444p10le,geq=lum='lum(X,Y)':cb='cb(X,Y)':cr='cr(X,Y)':a='1023*X/W'", source(640, 360, "25", 6));
    let p = make("alpha_4444.mov", |o| {
        run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", &src, "-c:v", "prores_ks", "-profile:v", "4", "-alpha_bits", "16", o]);
    })
    .unwrap();
    let s = open_video(&p, 0, OpenOptions::default()).unwrap();
    let f = s.get(4).unwrap();
    assert!(s.info().alpha && matches!(f.layout, Layout::BiPlanarAlpha { bits: 16, .. }) && !f.color.premultiplied);
    f.pb.map_read(2, |d, bpr| {
        for x in [40usize, 320, 600] {
            let a = u16::from_le_bytes([d[200 * bpr + x * 2], d[200 * bpr + x * 2 + 1]]) as f64 / 65535.;
            assert!((a - x as f64 / 640.).abs() < 0.01, "{a} at {x}")
        }
    })
    .unwrap();
}
/// Reduced-size decoding is a hint: whatever the codec makes of it, frames are complete, correctly numbered and their crop fits their planes.
#[test]
fn reduced_resolution() {
    if !have_ffmpeg() {
        return;
    }
    for (name, args) in [
        ("prores_hq.mov", &["-pix_fmt", "yuv422p10le", "-c:v", "prores_ks", "-profile:v", "3"][..]),
        ("h264_1080.mp4", &["-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "veryfast", "-g", "25", "-bf", "2"]),
        (
            "hevc_1080.mp4",
            &[
                "-pix_fmt",
                "yuv420p10le",
                "-c:v",
                "libx265",
                "-preset",
                "ultrafast",
                "-tag:v",
                "hvc1",
                "-x265-params",
                "log-level=error:keyint=25",
            ],
        ),
    ] {
        let src = source(1920, 1080, "25", 50);
        let p = make(name, |o| {
            let mut a = vec!["-v", "error", "-y", "-f", "lavfi", "-i", &src];
            a.extend_from_slice(args);
            a.push(o);
            run("ffmpeg", &a);
        })
        .unwrap();
        for d in [1u8, 2, 4] {
            let s = open_video(&p, 0, OpenOptions { downscale: d, ..Default::default() }).unwrap();
            for i in [0i64, 49, 20, 21, 22] {
                let f = s.get(i).unwrap_or_else(|e| panic!("{name} /{d}: {e:#}"));
                assert_eq!((f.index, number(&f)), (i, Some(i)), "{name} /{d}");
                assert!(
                    f.crop[0] + f.crop[2] <= f.pb.width() as f32 && f.crop[1] + f.crop[3] <= f.pb.height() as f32,
                    "{name} /{d}: {:?}",
                    f.crop
                );
                assert!(f.planes[0].width() as u32 == f.pb.width());
                if i == 0 {
                    eprintln!("{name} /{d}: {}x{} {}", f.pb.width(), f.pb.height(), pn_gpu::fourcc_str(f.pb.format()));
                }
            }
        }
    }
}
/// One frame, and frames at the edges of time.
#[test]
fn shortest_movie() {
    let _turn = encoder();
    for (codec, ext) in [(VideoCodec::Hevc10, "mp4"), (VideoCodec::Prores422, "mov"), (VideoCodec::H264, "mp4")] {
        round_trip(codec, ext, 640, 360, FrameRate::new(24000, 1001), 1).unwrap_or_else(|e| panic!("{codec:?}: {e:#}"));
        round_trip(codec, ext, 640, 360, FrameRate::new(24000, 1001), 2).unwrap_or_else(|e| panic!("{codec:?}: {e:#}"));
    }
}
