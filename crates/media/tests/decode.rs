//! get(i) returns exactly frame i: every codec, GOP structure and access pattern.
mod common;
use common::*;
use pn_media::*;
use std::path::Path;
use std::sync::Arc;

struct Case {
    name: &'static str,
    w: u32,
    h: u32,
    rate: &'static str,
    frames: u32,
    args: &'static [&'static str],
    format: &'static str,
}
fn fixture(c: &Case) -> Option<std::path::PathBuf> {
    make(c.name, |out| {
        let src = source(c.w, c.h, c.rate, c.frames);
        let mut a = vec!["-v", "error", "-y", "-f", "lavfi", "-i", &src];
        a.extend_from_slice(c.args);
        a.push(out);
        run("ffmpeg", &a);
    })
}
/// What frame i must look like: its burned-in number and, for bit-exact codecs, the hash of its luma plane.
#[derive(Clone)]
struct Want {
    number: Vec<i64>,
    luma: Vec<u64>,
}
impl Want {
    fn new(p: &Path, exact_bits: Option<u32>) -> Want {
        let number = reference(p);
        let luma = exact_bits
            .map(|b| {
                let s = open_video(p, 0, OpenOptions::default()).unwrap();
                reference_luma(p, s.info().coded_w as usize, s.info().coded_h as usize, b)
            })
            .unwrap_or_default();
        assert!(luma.is_empty() || luma.len() == number.len());
        Want { number, luma }
    }
    fn verify(&self, f: &VideoFrame, what: &str) {
        assert_eq!(number(f), Some(self.number[f.index as usize]), "{what}: frame {}", f.index);
        if !self.luma.is_empty() {
            assert_eq!(luma_hash(f), self.luma[f.index as usize], "{what}: frame {} differs from the reference decoder", f.index)
        }
    }
}
fn check(s: &Arc<dyn VideoSource>, want: &Want, i: i64, what: &str) {
    let f = s.get(i).unwrap_or_else(|e| panic!("{what}: frame {i}: {e:#}"));
    assert_eq!(f.index, i, "{what}");
    assert_eq!(f.pts, s.frame_pts(i), "{what}");
    want.verify(&f, what);
}
/// All access patterns against the reference.
fn exercise(p: &Path, want: &Want) {
    let name = p.file_name().unwrap().to_string_lossy().into_owned();
    let s = open_video(p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{name}: {e:#}"));
    let n = s.frame_count();
    assert_eq!(n as usize, want.number.len(), "{name}: frame count");
    for i in 0..n {
        check(&s, want, i, &format!("{name} sequential"))
    }
    let mut r = Rng(7 + n as u64);
    for k in 0..60 {
        if k % 3 == 0 {
            cache::clear()
        }
        check(&s, want, r.below(n as usize) as i64, &format!("{name} random"))
    }
    cache::clear();
    for i in (0..n).rev() {
        s.hint(1, i, -1, 8, 1);
        check(&s, want, i, &format!("{name} reverse hinted"))
    }
    s.hint(1, 0, 0, 0, 1);
    cache::clear();
    for i in (n / 2..n).rev() {
        check(&s, want, i, &format!("{name} reverse"))
    }
    cache::clear();
    for i in 0..n {
        s.hint(2, i, 1, 12, 1);
        check(&s, want, i, &format!("{name} hinted"))
    }
    s.hint(2, 0, 0, 0, 1);
    cache::clear();
    let want = Arc::new(want.clone());
    let th: Vec<_> = (0..8)
        .map(|t| {
            let (s, want, name) = (s.clone(), want.clone(), name.clone());
            std::thread::spawn(move || {
                let mut r = Rng(0x1234_5678 + t * 77);
                for k in 0..25 {
                    if t == 0 && k % 8 == 0 {
                        cache::clear()
                    }
                    check(&s, &want, r.below(n as usize) as i64, &format!("{name} thread {t}"))
                }
            })
        })
        .collect();
    for t in th {
        t.join().unwrap()
    }
    // asynchronous requests: every callback fires exactly once, with the right frame or a cancellation
    cache::clear();
    let (tx, rx) = crossbeam_channel::unbounded();
    let total = 60;
    for k in 0..total {
        let i = r.below(n as usize) as i64;
        let tx = tx.clone();
        let prio = [Priority::Interactive, Priority::Prefetch, Priority::Background][k % 3];
        s.request(
            i,
            prio,
            Box::new(move |f| {
                let _ = tx.send((i, f));
            }),
        );
    }
    let mut done = 0;
    for _ in 0..total {
        let (i, f) = rx.recv_timeout(std::time::Duration::from_secs(20)).expect("callback lost");
        match f {
            Ok(f) => {
                done += 1;
                assert_eq!(f.index, i);
                want.verify(&f, &format!("{name} async"))
            }
            Err(e) => assert!(format!("{e:#}").contains("cancelled"), "{name}: {e:#}"),
        }
    }
    assert!(done >= 16, "{name}: only {done} async requests completed");
    assert!(rx.try_recv().is_err());
}
fn case(c: Case) {
    let Some(p) = fixture(&c) else { return };
    let s = open_video(&p, 0, OpenOptions::default()).unwrap();
    let exact = matches!(s.info().codec.as_str(), "h264" | "hevc" | "av1" | "vp9")
        .then_some(s.info().bit_depth as u32)
        .filter(|b| *b <= 10 && !c.name.contains("mbaff"));
    let want = Want::new(&p, exact);
    assert!(want.number.iter().all(|n| *n >= 0), "{}: unreadable reference", c.name);
    let f = s.get(0).unwrap();
    if !c.format.is_empty() {
        assert_eq!(pn_gpu::fourcc_str(f.pb.format()), c.format, "{}", c.name)
    }
    assert_eq!((f.crop[2] as u32, f.crop[3] as u32), (c.w, c.h), "{}", c.name);
    assert!(!f.planes.is_empty());
    drop((f, s));
    exercise(&p, &want);
}
const X264: &[&str] = &["-c:v", "libx264", "-preset", "veryfast"];
macro_rules! cases { ($($id:ident: $name:literal, $w:literal x $h:literal, $rate:literal, $n:literal, $fmt:literal, [$($a:expr),* $(,)?];)*) => { $(#[test] fn $id() { case(Case { name: $name, w: $w, h: $h, rate: $rate, frames: $n, args: &[$($a),*], format: $fmt }) })* } }
cases! {
    h264_closed_bframes: "h264_closed.mp4", 640 x 360, "30", 150, "420v", ["-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "veryfast", "-g", "30", "-bf", "3", "-x264-params", "b-pyramid=normal:scenecut=0"];
    h264_open_gop: "h264_open.mp4", 640 x 360, "24000/1001", 150, "420v", ["-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "veryfast", "-g", "24", "-bf", "3", "-x264-params", "open-gop=1:scenecut=0"];
    h264_long_gop: "h264_long.mp4", 640 x 360, "30", 300, "420v", ["-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "veryfast", "-g", "250", "-bf", "2", "-x264-params", "scenecut=0"];
    h264_full_range: "h264_full.mp4", 640 x 360, "25", 60, "420f", ["-vf", "scale=out_range=full,format=yuvj420p", "-c:v", "libx264", "-preset", "veryfast", "-g", "25", "-color_range", "pc"];
    h264_10bit: "h264_10.mp4", 640 x 360, "50", 100, "x420", ["-pix_fmt", "yuv420p10le", "-c:v", "libx264", "-preset", "veryfast", "-profile:v", "high10", "-g", "50", "-bf", "2"];
    h264_422_10: "h264_42210.mov", 640 x 360, "25", 100, "x422", ["-pix_fmt", "yuv422p10le", "-c:v", "libx264", "-preset", "veryfast", "-profile:v", "high422", "-g", "12", "-bf", "2"];
    h264_422_10_intra: "h264_42210i.mov", 1920 x 1080, "25", 50, "x422", ["-pix_fmt", "yuv422p10le", "-c:v", "libx264", "-preset", "veryfast", "-profile:v", "high422", "-x264-params", "keyint=1:slices=8"];
    h264_mbaff: "h264_mbaff.mp4", 720 x 576, "25", 75, "420v", ["-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "veryfast", "-g", "25", "-bf", "2", "-flags", "+ildct+ilme"];
    hevc_main: "hevc_main.mp4", 640 x 360, "30", 150, "420v", ["-pix_fmt", "yuv420p", "-c:v", "libx265", "-preset", "ultrafast", "-tag:v", "hvc1", "-x265-params", "log-level=error:keyint=30:min-keyint=30:scenecut=0:bframes=3:open-gop=0"];
    hevc_main10_open_gop: "hevc_open.mp4", 640 x 360, "24", 150, "x420", ["-pix_fmt", "yuv420p10le", "-c:v", "libx265", "-preset", "medium", "-tag:v", "hvc1", "-x265-params", "log-level=error:keyint=24:min-keyint=24:scenecut=0:bframes=4:open-gop=1"];
    hevc_radl: "hevc_radl.mp4", 640 x 360, "24", 120, "x420", ["-pix_fmt", "yuv420p10le", "-c:v", "libx265", "-preset", "medium", "-tag:v", "hvc1", "-x265-params", "log-level=error:keyint=24:min-keyint=24:scenecut=0:bframes=4:open-gop=0:radl=2"];
    hevc_temporal_layers: "hevc_tl.mp4", 640 x 360, "60", 120, "420v", ["-pix_fmt", "yuv420p", "-c:v", "libx265", "-preset", "medium", "-tag:v", "hvc1", "-x265-params", "log-level=error:keyint=60:bframes=3:temporal-layers=3:open-gop=0"];
    hevc_422_10: "hevc_42210.mp4", 640 x 360, "50", 100, "x422", ["-pix_fmt", "yuv422p10le", "-c:v", "libx265", "-preset", "ultrafast", "-tag:v", "hvc1", "-x265-params", "log-level=error:keyint=50:bframes=3"];
    hevc_422_10_intra: "hevc_42210i.mov", 1280 x 720, "25", 50, "x422", ["-pix_fmt", "yuv422p10le", "-c:v", "libx265", "-preset", "ultrafast", "-tag:v", "hvc1", "-x265-params", "log-level=error:keyint=1"];
    hevc_444_10: "hevc_44410.mp4", 640 x 360, "25", 60, "x444", ["-pix_fmt", "yuv444p10le", "-c:v", "libx265", "-preset", "ultrafast", "-tag:v", "hvc1", "-x265-params", "log-level=error:keyint=25:bframes=2"];
    hevc_422_12: "hevc_42212.mp4", 640 x 360, "25", 60, "sv22", ["-pix_fmt", "yuv422p12le", "-c:v", "libx265", "-preset", "ultrafast", "-tag:v", "hvc1", "-x265-params", "log-level=error:keyint=25:bframes=2"];
    hevc_hev1_inband: "hevc_hev1.mp4", 640 x 360, "30", 90, "x420", ["-pix_fmt", "yuv420p10le", "-c:v", "libx265", "-preset", "ultrafast", "-tag:v", "hev1", "-x265-params", "log-level=error:keyint=30:repeat-headers=1"];
    hevc_full_range: "hevc_full.mp4", 640 x 360, "25", 60, "xf20", ["-vf", "scale=out_range=full,format=yuv420p10le", "-c:v", "libx265", "-preset", "ultrafast", "-tag:v", "hvc1", "-color_range", "pc", "-x265-params", "log-level=error:keyint=25:range=full"];
    prores_422: "prores_422.mov", 640 x 360, "24000/1001", 48, "sv22", ["-pix_fmt", "yuv422p10le", "-c:v", "prores_ks", "-profile:v", "2"];
    prores_hq: "prores_hq.mov", 1920 x 1080, "25", 50, "sv22", ["-pix_fmt", "yuv422p10le", "-c:v", "prores_ks", "-profile:v", "3"];
    prores_4444: "prores_4444.mov", 640 x 360, "24", 48, "sv44", ["-pix_fmt", "yuv444p10le", "-c:v", "prores_ks", "-profile:v", "4"];
    prores_4444_alpha: "prores_4444a.mov", 640 x 360, "24", 48, "s4as", ["-pix_fmt", "yuva444p10le", "-c:v", "prores_ks", "-profile:v", "4", "-alpha_bits", "16"];
    av1_10: "av1_10.mp4", 1280 x 720, "30", 90, "x420", ["-pix_fmt", "yuv420p10le", "-c:v", "libsvtav1", "-preset", "8", "-crf", "22", "-g", "30", "-svtav1-params", "enable-tf=0"];
    av1_8: "av1_8.mp4", 640 x 360, "30", 90, "420v", ["-pix_fmt", "yuv420p", "-c:v", "libsvtav1", "-preset", "10", "-g", "60"];
    vp9_8: "vp9_8.mp4", 640 x 360, "30", 90, "420v", ["-pix_fmt", "yuv420p", "-c:v", "libvpx-vp9", "-deadline", "realtime", "-cpu-used", "8", "-g", "30", "-b:v", "2M"];
    vp9_10_altref: "vp9_10.mp4", 640 x 360, "30", 90, "x420", ["-pix_fmt", "yuv420p10le", "-c:v", "libvpx-vp9", "-profile:v", "2", "-deadline", "good", "-cpu-used", "5", "-g", "45", "-auto-alt-ref", "1", "-lag-in-frames", "16", "-b:v", "2M"];
    mjpeg: "mjpeg.mov", 640 x 360, "25", 50, "420f", ["-pix_fmt", "yuvj420p", "-c:v", "mjpeg", "-q:v", "3"];
    mpeg2: "mpeg2.mov", 1280 x 720, "25", 75, "422v", ["-pix_fmt", "yuv422p", "-c:v", "mpeg2video", "-b:v", "20M", "-g", "15", "-bf", "2"];
    mpeg4: "mpeg4.mp4", 640 x 360, "25", 75, "", ["-pix_fmt", "yuv420p", "-c:v", "mpeg4", "-b:v", "4M", "-g", "25", "-bf", "0"];
    odd_size: "odd.mp4", 854 x 478, "30", 60, "420v", ["-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "veryfast", "-g", "30"];
    fragmented: "frag.mp4", 640 x 360, "30", 120, "420v", ["-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "veryfast", "-g", "30", "-bf", "3", "-movflags", "frag_keyframe+empty_moov+default_base_moof"];
    negative_ctts: "negctts.mp4", 640 x 360, "30", 120, "420v", ["-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "veryfast", "-g", "30", "-bf", "3", "-movflags", "negative_cts_offsets"];
}
/// The same streams in other containers.
#[test]
fn containers() {
    for (src, args, name) in [
        (
            "h264_closed.mp4",
            &[
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-g",
                "30",
                "-bf",
                "3",
                "-x264-params",
                "b-pyramid=normal:scenecut=0",
            ][..],
            &["c_h264.mkv", "c_h264.ts", "c_h264.mov", "c_h264.m2ts"][..],
        ),
        (
            "hevc_open.mp4",
            &[
                "-pix_fmt",
                "yuv420p10le",
                "-c:v",
                "libx265",
                "-preset",
                "medium",
                "-tag:v",
                "hvc1",
                "-x265-params",
                "log-level=error:keyint=24:min-keyint=24:scenecut=0:bframes=4:open-gop=1",
            ],
            &["c_hevc.mkv", "c_hevc.ts"],
        ),
        (
            "h264_42210i.mov",
            &[
                "-pix_fmt",
                "yuv422p10le",
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-profile:v",
                "high422",
                "-x264-params",
                "keyint=1:slices=8",
            ],
            &["c_422i.mxf", "c_422i.mkv"],
        ),
        (
            "mpeg2.mov",
            &["-pix_fmt", "yuv422p", "-c:v", "mpeg2video", "-b:v", "20M", "-g", "15", "-bf", "2"],
            &["c_mpeg2.mxf", "c_mpeg2.ts", "c_mpeg2.mkv"],
        ),
        ("prores_422.mov", &["-pix_fmt", "yuv422p10le", "-c:v", "prores_ks", "-profile:v", "2"], &["c_prores.mkv", "c_prores.mxf"]),
        (
            "vp9_8.mp4",
            &["-pix_fmt", "yuv420p", "-c:v", "libvpx-vp9", "-deadline", "realtime", "-cpu-used", "8", "-g", "30", "-b:v", "2M"],
            &["c_vp9.webm"],
        ),
        ("av1_8.mp4", &["-pix_fmt", "yuv420p", "-c:v", "libsvtav1", "-preset", "10", "-g", "60"], &["c_av1.mkv"]),
    ] {
        let (w, h, rate, n) = match src {
            "h264_42210i.mov" => (1920, 1080, "25", 50),
            "mpeg2.mov" => (1280, 720, "25", 75),
            "hevc_open.mp4" => (640, 360, "24", 150),
            "prores_422.mov" => (640, 360, "24000/1001", 48),
            "h264_closed.mp4" => (640, 360, "30", 150),
            _ => (640, 360, "30", 90),
        };
        let Some(base) = make(src, |out| {
            let s = source(w, h, rate, n);
            let mut a = vec!["-v", "error", "-y", "-f", "lavfi", "-i", &s];
            a.extend_from_slice(args);
            a.push(out);
            run("ffmpeg", &a);
        }) else {
            return;
        };
        for name in name {
            let p = make(name, |out| {
                run("ffmpeg", &["-v", "error", "-y", "-i", base.to_str().unwrap(), "-c", "copy", out]);
            })
            .unwrap();
            let s = open_video(&p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{name}: {e:#}"));
            let exact = matches!(s.info().codec.as_str(), "h264" | "hevc" | "av1" | "vp9").then_some(s.info().bit_depth as u32);
            eprintln!("{name}: {} {} frames", s.info().codec, s.frame_count());
            let want = Want::new(&p, exact);
            exercise(&p, &want);
        }
    }
}
#[test]
fn vfr() {
    let _ = X264;
    let Some(p) = make("vfr.mp4", |out| {
        let src = format!("{},select='not(eq(mod(n\\,7)\\,3))*not(between(n\\,40\\,52))'", source(640, 360, "60", 200));
        run(
            "ffmpeg",
            &[
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                &src,
                "-fps_mode",
                "vfr",
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-g",
                "48",
                "-bf",
                "3",
                "-video_track_timescale",
                "90000",
                out,
            ],
        );
    }) else {
        return;
    };
    let want = Want::new(&p, Some(8));
    let s = open_video(&p, 0, OpenOptions::default()).unwrap();
    assert!(s.info().vfr);
    // the frame shown at any time is the last one whose pts is not later
    for i in 0..s.frame_count() {
        let t = s.frame_pts(i);
        assert_eq!(s.frame_at(t), i);
        assert_eq!(s.frame_at(pn_base::Time(t.0 - 1)), (i - 1).max(0));
        // burned-in numbers are 60 fps positions
        let k = want.number[i as usize];
        assert!((t - pn_base::FrameRate::new(60, 1).from_frame(k - want.number[0])).abs().secs() < 1e-4, "frame {i}");
    }
    exercise(&p, &want);
}
#[test]
fn edit_list_preroll() {
    let Some(full) = fixture(&Case {
        name: "h264_closed.mp4",
        w: 640,
        h: 360,
        rate: "30",
        frames: 150,
        args: &[
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-g",
            "30",
            "-bf",
            "3",
            "-x264-params",
            "b-pyramid=normal:scenecut=0",
        ],
        format: "",
    }) else {
        return;
    };
    let Some(p) = make("trimmed.mp4", |out| {
        run(
            "ffmpeg",
            &[
                "-v",
                "error",
                "-y",
                "-ss",
                "1.4",
                "-i",
                full.to_str().unwrap(),
                "-c",
                "copy",
                "-avoid_negative_ts",
                "disabled",
                "-t",
                "2.2",
                out,
            ],
        );
    }) else {
        return;
    };
    let want = Want::new(&p, Some(8));
    assert_eq!(want.number[0], 42);
    exercise(&p, &want);
}
/// Sony XAVC and AVCHD store pictures after the first IDR that are shown before it and can be decoded: nothing may be skipped or repeated.
#[test]
fn leading_pictures_of_the_first_idr() {
    let Some(full) = fixture(&Case {
        name: "hevc_radl.mp4",
        w: 640,
        h: 360,
        rate: "24",
        frames: 120,
        args: &[
            "-pix_fmt",
            "yuv420p10le",
            "-c:v",
            "libx265",
            "-preset",
            "medium",
            "-tag:v",
            "hvc1",
            "-x265-params",
            "log-level=error:keyint=24:min-keyint=24:scenecut=0:bframes=4:open-gop=0:radl=2",
        ],
        format: "",
    }) else {
        return;
    };
    let Some(p) = make("radl_cut.mp4", |out| {
        run(
            "ffmpeg",
            &[
                "-v",
                "error",
                "-y",
                "-ss",
                "1.05",
                "-i",
                full.to_str().unwrap(),
                "-c",
                "copy",
                "-avoid_negative_ts",
                "make_zero",
                "-use_editlist",
                "0",
                out,
            ],
        );
    }) else {
        return;
    };
    let want = Want::new(&p, Some(10));
    // two RADL pictures precede the key frame 24
    assert_eq!(want.number[..3], [22, 23, 24]);
    exercise(&p, &want);
}
#[test]
fn rotation_is_left_to_the_renderer() {
    let Some(src) = fixture(&Case {
        name: "h264_closed.mp4",
        w: 640,
        h: 360,
        rate: "30",
        frames: 150,
        args: &[
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-g",
            "30",
            "-bf",
            "3",
            "-x264-params",
            "b-pyramid=normal:scenecut=0",
        ],
        format: "",
    }) else {
        return;
    };
    let Some(p) = make("rot90.mp4", |out| {
        run("ffmpeg", &["-v", "error", "-y", "-display_rotation", "90", "-i", src.to_str().unwrap(), "-c", "copy", out]);
    }) else {
        return;
    };
    let s = open_video(&p, 0, OpenOptions::default()).unwrap();
    assert_eq!((s.info().width, s.info().height, s.info().rotation), (360, 640, 270));
    let f = s.get(17).unwrap();
    assert_eq!((f.pb.width(), f.pb.height(), number(&f)), (640, 360, Some(17)));
}
#[test]
fn same_object_while_alive_and_frames_survive_reopen() {
    let Some(p) = fixture(&Case {
        name: "h264_closed.mp4",
        w: 640,
        h: 360,
        rate: "30",
        frames: 150,
        args: &[
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-g",
            "30",
            "-bf",
            "3",
            "-x264-params",
            "b-pyramid=normal:scenecut=0",
        ],
        format: "",
    }) else {
        return;
    };
    let a = open_video(&p, 0, OpenOptions::default()).unwrap();
    let b = open_video(&p, 0, OpenOptions::default()).unwrap();
    assert!(Arc::ptr_eq(&a, &b));
    assert!(a.get(150).is_err() && a.get(-1).is_err());
    assert_eq!(a.frame_at(pn_base::Time(-5)), 0);
    assert_eq!(a.frame_at(pn_base::Time::from_secs(99.)), 149);
    assert!(open_video(&p, 3, OpenOptions::default()).is_err());
    assert!(open_video(Path::new("/nonexistent.mp4"), 0, OpenOptions::default()).is_err());
}

/// Upright BGRA8 pictures: size, orientation, colors, frame choice.
#[test]
fn thumbnails() {
    let closed = Case {
        name: "h264_closed.mp4",
        w: 640,
        h: 360,
        rate: "30",
        frames: 150,
        args: &[
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-g",
            "30",
            "-bf",
            "3",
            "-x264-params",
            "b-pyramid=normal:scenecut=0",
        ],
        format: "",
    };
    let Some(p) = fixture(&closed) else { return };
    let num = |w: u32, h: u32, d: &[u8]| {
        decode_number(w as f64, h as f64, |x, y| d[(y as usize * w as usize + x as usize) * 4 + 1] as f64 / 255.)
    };
    let at = |s: f64| pn_base::Time::from_secs(s);
    let (w, h, d) = thumbnail(&p, 0, at(1.55), 360, 360, true).unwrap();
    assert_eq!((w, h, num(w, h, &d)), (360, 203, Some(46)));
    assert!(d.as_chunks::<4>().0.iter().all(|c| c[3] == 255));
    // nearest key frame: 1.55 s is frame 46, key frames are 30 and 60; 1.4 s is nearer to 30
    for (t, k) in [(1.55, 60), (1.4, 30), (0.0, 0), (4.9, 120)] {
        let (w, h, d) = thumbnail(&p, 0, at(t), 360, 360, false).unwrap();
        assert_eq!(num(w, h, &d), Some(k), "{t}")
    }
    // testsrc2 bars below the number strip: red, green, yellow, blue, magenta, cyan (BGRA order)
    let (w, h, d) = thumbnail(&p, 0, at(0.), 640, 360, true).unwrap();
    for (k, want) in [[0, 0, 255], [0, 255, 0], [0, 255, 255], [255, 0, 0], [255, 0, 255], [255, 255, 0]].iter().enumerate() {
        let o = ((h as usize * 97 / 100) * w as usize + w as usize * (2 * k + 1) / 12) * 4;
        for c in 0..3 {
            assert!((d[o + c] as i32 - want[c]).abs() <= 24, "bar {k}: {:?}", &d[o..o + 3])
        }
    }
    // a 90 degree clockwise display rotation swaps the size; the number strip (top of the picture) moves to the right edge
    if let Some(r) = make("rot90.mp4", |out| {
        run("ffmpeg", &["-v", "error", "-y", "-display_rotation", "90", "-i", p.to_str().unwrap(), "-c", "copy", out]);
    }) {
        let s = open_video(&r, 0, OpenOptions::default()).unwrap();
        let (w, h, d) = thumbnail(&r, 0, at(0.5), 1000, 1000, true).unwrap();
        assert_eq!((w, h), (360, 640));
        let px = |x: usize, y: usize| d[(y * 360 + x) * 4 + 1] as f64 / 255.;
        // upright (x, y) of the stored picture's (sx, sy)
        let n = decode_number(640., 360., |sx, sy| match s.info().rotation {
            90 => px(359 - sy as usize, sx as usize),
            _ => px(sy as usize, 639 - sx as usize),
        });
        assert_eq!(n, Some(15));
    }
}
/// Streams of the hardware encoder, as cameras and editors write them.
#[test]
fn kit_clips() {
    for name in ["counter-23.976.mp4", "counter-59.94.mp4", "counter-24-prores.mov", "gradient-25-h264.mp4"] {
        let Some(p) = kit(&format!("Patterns/{name}")) else { continue };
        let s = open_video(&p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        let i = s.info();
        if !matches!(i.codec.as_str(), "h264" | "hevc") || i.frames > 900 {
            // not bit-exact between decoders: order and timing only
            for k in 0..s.frame_count().min(60) {
                assert_eq!(s.get(k).unwrap().pts, s.frame_pts(k), "{name}");
            }
            continue;
        }
        let want = reference_luma(&p, i.coded_w as usize, i.coded_h as usize, i.bit_depth as u32);
        assert_eq!(want.len() as i64, s.frame_count(), "{name}");
        let mut r = Rng(5);
        let n = want.len();
        let order = (0..n.min(80)).chain((0..n.min(80)).rev()).chain((0..40).map(|_| r.below(n)));
        for (k, j) in order.enumerate() {
            if k == n.min(80) * 2 {
                cache::clear()
            }
            assert_eq!(luma_hash(&s.get(j as i64).unwrap()), want[j], "{name}: frame {j}");
        }
    }
}
/// Streams of different sizes one after the other in one file: every frame is the right one, in order, backwards and at random.
#[test]
fn the_size_changes_inside_a_file() {
    let p = make("sizes.ts", |o| {
        let part = |w: u32, h: u32| {
            let src = source(w, h, "25", 60);
            run(
                "ffmpeg",
                &[
                    "-v", "error", "-f", "lavfi", "-i", &src, "-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "veryfast", "-g", "12",
                    "-bf", "2", "-f", "mpegts", "-",
                ],
            )
        };
        std::fs::write(o, [part(640, 360), part(960, 540), part(640, 360), part(480, 270)].concat()).unwrap();
    });
    let Some(p) = p else { return };
    let s = open_video(&p, 0, OpenOptions::default()).unwrap();
    assert_eq!(s.frame_count(), 240);
    let width = [640, 960, 640, 480];
    let check = |i: i64| {
        let f = s.get(i).unwrap_or_else(|e| panic!("frame {i}: {e:#}"));
        assert_eq!((f.index, f.concealed, f.pb.width() as i64), (i, false, width[i as usize / 60]), "frame {i}");
        assert_eq!(number(&f), Some(i % 60), "frame {i}");
    };
    (0..240).for_each(check);
    cache::clear();
    (0..240).rev().for_each(check);
    cache::clear();
    // a window that runs over all changes
    s.hint(7, 0, 1, 240, 1);
    (0..240).for_each(check);
    s.hint(7, 0, 0, 0, 1);
    cache::clear();
    (0..240).for_each(|k| check(k * 97 % 240));
    assert!(s.damage().is_empty());
}

/// Q-057: MPEG-4 that the system cannot decode is refused when it is opened, with the tool it needs, whatever its label says; what it can
/// decode is not refused. (It answered "not available" after ten seconds of tries.)
#[test]
fn mpeg4_beyond_simple_is_refused() {
    let base = ["-c:v", "mpeg4", "-q:v", "2", "-g", "12"];
    let rows: [(&str, &[&str], Option<&str>); 6] = [
        ("m4_sp.mp4", &["-bf", "0"], None),
        ("m4_label.mp4", &["-bf", "0", "-profile:v", "15"], None),
        ("m4_b.mp4", &["-bf", "2"], Some("B-frames")),
        ("m4_b.mkv", &["-bf", "2"], Some("B-frames")),
        ("m4_qpel.mov", &["-bf", "0", "-flags", "+qpel"], Some("quarter-pel")),
        ("m4_mq.mp4", &["-bf", "0", "-mpeg_quant", "1"], Some("MPEG quantisation")),
    ];
    for (name, more, refused) in rows {
        let Some(p) = make(name, |o| {
            let src = source(320, 180, "24", 24);
            run("ffmpeg", &[&["-v", "error", "-y", "-f", "lavfi", "-i", &src, "-threads", "4"][..], &base, more, &[o]].concat());
        }) else {
            return;
        };
        match (open_video(&p, 0, OpenOptions::default()), refused) {
            (Ok(s), None) => assert_eq!(s.get(5).unwrap_or_else(|e| panic!("{name}: {e:#}")).index, 5),
            (Err(e), Some(tool)) => {
                let text = format!("{e:#}");
                assert_eq!(MediaError::of(&e), Some(Fault::Decoder), "{name}: {text}");
                assert!(text.contains(tool) && text.contains("cannot be decoded on this system"), "{name}: {text}");
            }
            (r, _) => panic!("{name}: {:?}, want {refused:?}", r.err().map(|e| format!("{e:#}"))),
        }
    }
}
