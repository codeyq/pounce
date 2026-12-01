//! What the roadmap says of decoding, as assertions that fail when it is not so : hardware where it is said, depths and
//! chromas to the code value, the families of ProRes, matrices, sound at high rates and from anywhere, what a probe tells and does not do.
#![cfg(debug_assertions)]
mod common;
use common::*;
use pn_media::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[link(name = "VideoToolbox", kind = "framework")]
unsafe extern "C" {
    fn VTIsHardwareDecodeSupported(codec: u32) -> u8;
}
/// The machine has hardware for a codec; what it does with it is what is tested.
fn machine(codec: &[u8; 4]) -> bool {
    // SAFETY: a pure query.
    unsafe { VTIsHardwareDecodeSupported(u32::from_be_bytes(*codec)) != 0 }
}
fn clip(name: &str, args: &[&str]) -> Option<PathBuf> {
    clip_of(name, (640, 360), 24, args)
}
fn clip_of(name: &str, (w, h): (u32, u32), frames: u32, args: &[&str]) -> Option<PathBuf> {
    make(&format!("proof_{name}"), |o| {
        let src = source(w, h, "24", frames);
        run("ffmpeg", &[&["-v", "error", "-y", "-f", "lavfi", "-i", &src][..], args, &[o]].concat());
    })
}
const X265: &str = "log-level=error:keyint=12:bframes=2";
/// Planes as the product decoded them, as code values of `bits`, planar (Y, Cb, Cr).
fn planes(f: &VideoFrame, bits: u32) -> [Vec<u16>; 3] {
    let wide =
        f.pb.format().to_be_bytes() != *b"420v" && f.pb.format().to_be_bytes() != *b"422v" && f.pb.format().to_be_bytes() != *b"444v";
    let (w, h) = (f.crop[2] as usize, f.crop[3] as usize);
    let (cw, ch) = match &f.pb.format().to_be_bytes() {
        b"420v" | b"x420" | b"sv20" => (w / 2, h / 2),
        b"422v" | b"x422" | b"sv22" => (w / 2, h),
        b"444v" | b"x444" | b"sv44" => (w, h),
        o => panic!("{}", String::from_utf8_lossy(o)),
    };
    let one = |d: &[u8], bpr: usize, y: usize, x: usize| -> u16 {
        if wide { u16::from_le_bytes([d[y * bpr + x * 2], d[y * bpr + x * 2 + 1]]) >> (16 - bits) } else { d[y * bpr + x] as u16 }
    };
    let y = f.pb.map_read(0, |d, bpr| (0..h).flat_map(|r| (0..w).map(move |c| (r, c))).map(|(r, c)| one(d, bpr, r, c)).collect()).unwrap();
    let c = |k: usize| {
        f.pb.map_read(1, |d, bpr| (0..ch).flat_map(|r| (0..cw).map(move |c| (r, c))).map(|(r, c)| one(d, bpr, r, c * 2 + k)).collect())
            .unwrap()
    };
    [y, c(0), c(1)]
}
/// The same of the first frames as ffmpeg decodes them.
fn ffmpeg_planes(p: &Path, fmt: &str, (w, h): (usize, usize), n: usize) -> Vec<[Vec<u16>; 3]> {
    let wide = fmt.ends_with("le");
    let (cw, ch) = if fmt.contains("420") {
        (w / 2, h / 2)
    } else if fmt.contains("422") {
        (w / 2, h)
    } else {
        (w, h)
    };
    let frames = n.to_string();
    let out = run(
        "ffmpeg",
        &["-v", "error", "-i", p.to_str().unwrap(), "-map", "0:v:0", "-frames:v", &frames, "-pix_fmt", fmt, "-f", "rawvideo", "-"],
    );
    let code: Vec<u16> = if wide {
        out.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect()
    } else {
        out.iter().map(|b| *b as u16).collect()
    };
    code.chunks_exact(w * h + 2 * cw * ch)
        .map(|f| [f[..w * h].to_vec(), f[w * h..w * h + cw * ch].to_vec(), f[w * h + cw * ch..].to_vec()])
        .collect()
}
fn worst(a: &[u16], b: &[u16]) -> u16 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0)
}

// ------------------------------------------------------------------ hardware
/// `fmt-h264`, `fmt-hevc`, `fmt-prores`: hardware decodes what it can. Not a time: what the decoder that made the picture says of itself.
#[test]
fn hardware_decodes_what_it_can() {
    let rows: &[(&str, &[u8; 4], bool, &[&str])] = &[
        ("hw_h264_8.mp4", b"avc1", true, &["-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "veryfast"]),
        ("hw_h264_10.mp4", b"avc1", true, &["-pix_fmt", "yuv420p10le", "-c:v", "libx264", "-preset", "veryfast"]),
        ("hw_h264_422_8.mp4", b"avc1", true, &["-pix_fmt", "yuv422p", "-c:v", "libx264", "-preset", "veryfast"]),
        ("hw_h264_422_10.mp4", b"avc1", true, &["-pix_fmt", "yuv422p10le", "-c:v", "libx264", "-preset", "veryfast"]),
        (
            "hw_hevc_8.mp4",
            b"hvc1",
            true,
            &["-pix_fmt", "yuv420p", "-c:v", "libx265", "-preset", "ultrafast", "-tag:v", "hvc1", "-x265-params", X265],
        ),
        (
            "hw_hevc_10.mp4",
            b"hvc1",
            true,
            &["-pix_fmt", "yuv420p10le", "-c:v", "libx265", "-preset", "ultrafast", "-tag:v", "hvc1", "-x265-params", X265],
        ),
        (
            "hw_hevc_422_8.mp4",
            b"hvc1",
            true,
            &["-pix_fmt", "yuv422p", "-c:v", "libx265", "-preset", "ultrafast", "-tag:v", "hvc1", "-x265-params", X265],
        ),
        (
            "hw_hevc_422_10.mp4",
            b"hvc1",
            true,
            &["-pix_fmt", "yuv422p10le", "-c:v", "libx265", "-preset", "ultrafast", "-tag:v", "hvc1", "-x265-params", X265],
        ),
        (
            "hw_hevc_444_8.mp4",
            b"hvc1",
            true,
            &["-pix_fmt", "yuv444p", "-c:v", "libx265", "-preset", "ultrafast", "-tag:v", "hvc1", "-x265-params", X265],
        ),
        (
            "hw_hevc_444_10.mp4",
            b"hvc1",
            true,
            &["-pix_fmt", "yuv444p10le", "-c:v", "libx265", "-preset", "ultrafast", "-tag:v", "hvc1", "-x265-params", X265],
        ),
        (
            "hw_hevc_420_12.mp4",
            b"hvc1",
            false,
            &["-pix_fmt", "yuv420p12le", "-c:v", "libx265", "-preset", "ultrafast", "-tag:v", "hvc1", "-x265-params", X265],
        ),
        (
            "hw_hevc_422_12.mp4",
            b"hvc1",
            false,
            &["-pix_fmt", "yuv422p12le", "-c:v", "libx265", "-preset", "ultrafast", "-tag:v", "hvc1", "-x265-params", X265],
        ),
        (
            "hw_hevc_444_12.mp4",
            b"hvc1",
            false,
            &["-pix_fmt", "yuv444p12le", "-c:v", "libx265", "-preset", "ultrafast", "-tag:v", "hvc1", "-x265-params", X265],
        ),
        ("hw_prores_422.mov", b"apcn", true, &["-pix_fmt", "yuv422p10le", "-c:v", "prores_ks", "-profile:v", "2"]),
        ("hw_prores_4444.mov", b"ap4h", true, &["-pix_fmt", "yuv444p10le", "-c:v", "prores_ks", "-profile:v", "4"]),
        ("hw_av1.mp4", b"av01", true, &["-pix_fmt", "yuv420p10le", "-c:v", "libsvtav1", "-preset", "10"]),
        ("hw_vp9.mp4", b"vp09", true, &["-pix_fmt", "yuv420p", "-c:v", "libvpx-vp9", "-deadline", "realtime", "-cpu-used", "8"]),
    ];
    for (name, codec, said, args) in rows {
        let Some(p) = clip(name, args) else { return };
        let s = open_video(&p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        let f = s.get(3).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert_eq!((f.index, f.concealed), (3, false), "{name}");
        // a Mac without hardware for a codec (AV1 before M3) has nothing to use; HEVC in 12 bit has none on any so far
        let want = *said && machine(codec);
        assert_eq!(s.is_hardware(), want, "{name}: the machine has hardware for this codec: {}", machine(codec));
        if *said && !want {
            eprintln!("{name}: no hardware on this machine, not proven here")
        }
    }
}

// ------------------------------------------------------------------ values
/// Depths and chromas that had no file: every plane to the code value of the reference decoder, in order and after a seek.
#[test]
fn depths_and_chromas_are_exact() {
    let hevc = ["-c:v", "libx265", "-preset", "ultrafast", "-tag:v", "hvc1", "-x265-params", X265];
    let avc = ["-c:v", "libx264", "-preset", "veryfast", "-g", "12", "-bf", "2"];
    // 12 bit in 4:2:0 comes as 4:2:2: its brightness is exact, its colour interpolated
    let rows: &[(&str, &str, &str, u32, bool, &[&str])] = &[
        ("x_h264_422_8.mp4", "yuv422p", "422v", 8, true, &avc),
        ("x_hevc_422_8.mp4", "yuv422p", "422v", 8, true, &hevc),
        ("x_hevc_444_8.mp4", "yuv444p", "444v", 8, true, &hevc),
        ("x_hevc_420_12.mp4", "yuv420p12le", "sv22", 12, false, &hevc),
        ("x_hevc_422_12.mp4", "yuv422p12le", "sv22", 12, true, &hevc),
        ("x_hevc_444_12.mp4", "yuv444p12le", "sv44", 12, true, &hevc),
    ];
    for (name, fmt, format, bits, colour, args) in rows {
        let a: Vec<&str> = [&["-pix_fmt", fmt][..], args].concat();
        let Some(p) = clip(name, &a) else { return };
        let want = ffmpeg_planes(&p, fmt, (640, 360), 24);
        assert_eq!(want.len(), 24, "{name}");
        let s = open_video(&p, 0, OpenOptions::default()).unwrap();
        for i in (0..24).chain([20, 3, 11, 23, 0]) {
            let f = s.get(i).unwrap_or_else(|e| panic!("{name} frame {i}: {e:#}"));
            assert_eq!(pn_gpu::fourcc_str(f.pb.format()), *format, "{name}");
            let got = planes(&f, *bits);
            for k in 0..if *colour { 3 } else { 1 } {
                assert_eq!(worst(&got[k], &want[i as usize][k]), 0, "{name} frame {i} plane {k}");
            }
        }
    }
}
/// Long GOPs of 8K in 10 bit 4:2:0, as the Sony A7R V records it: exact, also after a seek into the middle of a group.
#[test]
fn eight_k_long_gop_is_exact() {
    let args = [
        "-pix_fmt",
        "yuv420p10le",
        "-c:v",
        "libx265",
        "-preset",
        "ultrafast",
        "-tag:v",
        "hvc1",
        "-x265-params",
        "log-level=error:keyint=8:min-keyint=8:scenecut=0:bframes=2:pools=4",
    ];
    let Some(p) = clip_of("x_hevc_8k.mp4", (7680, 4320), 12, &args) else { return };
    let want = ffmpeg_planes(&p, "yuv420p10le", (7680, 4320), 12);
    let s = open_video(&p, 0, OpenOptions::default()).unwrap();
    for i in [0i64, 6, 11, 2, 8] {
        let f = s.get(i).unwrap();
        let got = planes(&f, 10);
        for k in 0..3 {
            assert_eq!(worst(&got[k], &want[i as usize][k]), 0, "frame {i} plane {k}");
        }
    }
    assert!(s.is_hardware(), "8K in software does not play");
}

// ------------------------------------------------------------------ ProRes
/// Every family is what it is called, and its picture is within one code value of 10 bits of the reference decoder (the format itself allows
/// decoders to differ by rounding); a matrix other than that of BT.709 and the alpha are kept.
#[test]
fn prores_families() {
    let rows: &[(&str, &str, &str, u32)] = &[
        ("0", "prores_422_proxy", "apco", 422),
        ("1", "prores_422_lt", "apcs", 422),
        ("2", "prores_422", "apcn", 422),
        ("3", "prores_422_hq", "apch", 422),
        ("4", "prores_4444", "ap4h", 444),
        ("5", "prores_4444_xq", "ap4x", 444),
    ];
    for (profile, codec, tag, chroma) in rows {
        let fmt = if *chroma == 422 { "yuv422p10le" } else { "yuv444p10le" };
        let Some(p) =
            clip(&format!("prores_{profile}.mov"), &["-pix_fmt", fmt, "-c:v", "prores_ks", "-profile:v", profile, "-vendor", "apl0"])
        else {
            return;
        };
        let s = open_video(&p, 0, OpenOptions::default()).unwrap();
        let i = s.info();
        assert_eq!((i.codec.as_str(), i.fourcc.as_str(), i.chroma as u32), (*codec, *tag, *chroma));
        // the reference decodes 4444 in 12 bits
        let (want, bits) = if *chroma == 422 {
            (ffmpeg_planes(&p, "yuv422p10le", (640, 360), 24), 10)
        } else {
            (ffmpeg_planes(&p, "yuv444p12le", (640, 360), 24), 12)
        };
        for n in [0i64, 7, 23] {
            let f = s.get(n).unwrap();
            let got = planes(&f, 16);
            for k in 0..3 {
                // 16 bits here, the reference in its own: both as 10-bit codes
                let off = got[k]
                    .iter()
                    .zip(&want[n as usize][k])
                    // the reference does not give the codes that SDI reserves
                    .map(|(a, b)| {
                        ((*a as f64 / 64.0).clamp(4.0, 1019.0) - (*b as f64 / (1 << (bits - 10)) as f64).clamp(4.0, 1019.0)).abs()
                    })
                    .fold(0.0, f64::max);
                assert!(off <= 1.0, "{codec} frame {n} plane {k}: {off} codes of 10 bits");
            }
        }
    }
    for (name, tags, matrix) in [
        ("601", ["smpte170m", "bt709", "smpte170m"], 6),
        ("2020", ["bt2020", "arib-std-b67", "bt2020nc"], 9),
        ("709", ["bt709", "bt709", "bt709"], 1),
    ] {
        let a = [
            "-pix_fmt",
            "yuv422p10le",
            "-c:v",
            "prores_ks",
            "-profile:v",
            "2",
            "-color_primaries",
            tags[0],
            "-color_trc",
            tags[1],
            "-colorspace",
            tags[2],
        ];
        let Some(p) = clip(&format!("prores_m{name}.mov"), &a) else { return };
        assert_eq!(open_video(&p, 0, OpenOptions::default()).unwrap().get(2).unwrap().color.matrix, matrix, "{name}");
    }
    // a ramp of alpha from left to right
    let Some(p) = make("proof_prores_alpha.mov", |o| {
        let src =
            "color=c=gray:size=640x360:rate=24,format=yuva444p10le,geq=lum='lum(X,Y)':cb=512:cr=512:a='1023*X/(W-1)',trim=end_frame=3";
        run(
            "ffmpeg",
            &[
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                src,
                "-c:v",
                "prores_ks",
                "-profile:v",
                "4",
                "-alpha_bits",
                "16",
                "-pix_fmt",
                "yuva444p10le",
                o,
            ],
        );
    }) else {
        return;
    };
    let s = open_video(&p, 0, OpenOptions::default()).unwrap();
    assert!(s.info().alpha);
    let f = s.get(1).unwrap();
    let n = f.planes.len();
    let a: Vec<f64> =
        f.pb.map_read(n - 1, |d, bpr| {
            (0..640).map(|x| u16::from_le_bytes([d[180 * bpr + x * 2], d[180 * bpr + x * 2 + 1]]) as f64 / 65535.0).collect()
        })
        .unwrap();
    let off = a.iter().enumerate().map(|(x, v)| (v - x as f64 / 639.0).abs()).fold(0.0, f64::max);
    assert!(off < 1.5 / 1023.0, "alpha off by {off}");
}

// ------------------------------------------------------------------ sound
fn noise(rate: usize, ch: usize, secs: usize) -> Vec<f32> {
    let mut r = Rng(23);
    (0..rate * ch * secs).map(|_| (r.below(1 << 24) as f32 / (1 << 23) as f32 - 1.0) * 0.5).collect()
}
fn sound(name: &str, rate: usize, ch: usize, args: &[&str]) -> Option<PathBuf> {
    let raw = make(&format!("proof_noise_{rate}_{ch}.f32"), |o| std::fs::write(o, bytemuck::cast_slice(&noise(rate, ch, 4))).unwrap())?;
    make(&format!("proof_{name}"), |o| {
        let (r, c) = (rate.to_string(), ch.to_string());
        run("ffmpeg", &[&["-v", "error", "-y", "-f", "f32le", "-ar", &r, "-ac", &c, "-i", raw.to_str().unwrap()][..], args, &[o]].concat());
    })
}
fn whole(a: &Arc<dyn AudioAsset>) -> Vec<f32> {
    a.wait_ready(a.frames()).unwrap();
    let mut v = vec![0.0; a.frames() as usize * a.channels() as usize];
    a.read(0, &mut v);
    v
}
/// 352.8 and 384 kHz in 24 bit: every sample, none of its bits cut.
#[test]
fn high_rates_keep_24_bits() {
    for (name, rate, args) in [
        ("384.wav", 384_000, &["-c:a", "pcm_s24le"][..]),
        ("352.wav", 352_800, &["-c:a", "pcm_s24le"]),
        ("384.flac", 384_000, &["-c:a", "flac", "-sample_fmt", "s32"]),
        ("384.aiff", 384_000, &["-c:a", "pcm_s24be"]),
    ] {
        let Some(p) = sound(name, rate, 2, args) else { return };
        let a = open_audio(&p, 0, rate as u32).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert_eq!((a.sample_rate(), a.channels(), a.frames()), (rate as u32, 2, rate as i64 * 4), "{name}");
        let (want, got) = (noise(rate, 2, 4), whole(&a));
        let off = want.iter().zip(&got).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(off <= 1.01 / 8388608.0, "{name}: {off}");
        // not a file whose low bits happen to be empty
        assert!(got.iter().filter(|v| (**v * 32768.0).fract() != 0.0).count() > got.len() / 2, "{name}");
    }
}
/// Read from anywhere, in any order, while it is still being prepared and afterwards: the same samples as in one piece.
#[test]
fn sound_is_the_same_from_anywhere() {
    for (name, args) in [
        ("any.wav", &["-c:a", "pcm_s24le"][..]),
        ("any_alac.m4a", &["-c:a", "alac", "-sample_fmt", "s32p"]),
        ("any.flac", &["-c:a", "flac", "-sample_fmt", "s32"]),
        ("any_aac.m4a", &["-c:a", "aac", "-b:a", "256k"]),
        ("any.mp3", &["-c:a", "libmp3lame", "-b:a", "320k"]),
        ("any_opus.mkv", &["-c:a", "libopus", "-b:a", "256k"]),
    ] {
        let Some(p) = sound(name, 48_000, 2, args) else { return };
        // a copy of its own: nothing of it has been prepared before
        let q = dir().join("out").join(format!("{}-{name}", std::process::id()));
        std::fs::create_dir_all(q.parent().unwrap()).unwrap();
        std::fs::copy(&p, &q).unwrap();
        let a = open_audio(&q, 0, 48_000).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        let mut r = Rng(7);
        let mut early = vec![];
        while a.ready() < a.frames() {
            let n = 1 + r.below(3000);
            let upto = a.ready();
            if upto > n as i64 {
                let at = r.below((upto - n as i64) as usize) as i64;
                let mut v = vec![0.0; n * 2];
                a.read(at, &mut v);
                early.push((at, v));
            }
        }
        let all = whole(&a);
        let same = |at: i64, v: &[f32]| v == &all[at as usize * 2..at as usize * 2 + v.len()];
        assert!(early.iter().all(|(at, v)| same(*at, v)), "{name}: while it is prepared");
        for _ in 0..300 {
            let n = 1 + r.below(5000);
            let at = r.below(a.frames() as usize - n) as i64;
            let mut v = vec![0.0; n * 2];
            a.read(at, &mut v);
            assert!(same(at, &v), "{name} at {at}");
        }
        // and where the sound is: noise is like nothing but itself, to the sample
        let src = noise(48_000, 2, 4);
        let at = 60_000usize;
        let score = |lag: i64| -> f64 {
            (0..20_000)
                .map(|i| src[(at + i) * 2] as f64 * all.get(((at + i) as i64 + lag) as usize * 2).copied().unwrap_or(0.0) as f64)
                .sum()
        };
        let best = (-3000..=3000).max_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap();
        assert_eq!(best, 0, "{name}: the sound is {best} samples late");
        drop(a);
        std::fs::remove_file(&q).unwrap();
    }
}

// ------------------------------------------------------------------ probe
/// `media-probe`: the name of the container and the channel layout, and nothing is decoded for it.
#[test]
fn a_probe_names_things_and_decodes_nothing() {
    let v = ["-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "veryfast"];
    let mut asked = vec![];
    for (name, container) in [("c.mp4", "mp4"), ("c.mov", "mov"), ("c.mkv", "mkv"), ("c.mxf", "mxf"), ("c.ts", "ts"), ("c.webm", "webm")] {
        let vp9 = ["-pix_fmt", "yuv420p", "-c:v", "libvpx-vp9", "-deadline", "realtime", "-cpu-used", "8"];
        let mpeg2 = ["-pix_fmt", "yuv422p", "-c:v", "mpeg2video", "-b:v", "20M"];
        let args: &[&str] = match name {
            "c.webm" => &vp9,
            "c.mxf" => &mpeg2,
            _ => &v,
        };
        let Some(p) = clip(name, args) else { return };
        asked.push((p, container));
    }
    for (name, container, args) in [
        ("c.wav", "wav", &["-c:a", "pcm_s24le"][..]),
        ("c.aiff", "aiff", &["-c:a", "pcm_s16be"]),
        ("c.flac", "flac", &["-c:a", "flac"]),
        ("c.m4a", "m4a", &["-c:a", "aac"]),
        ("c.caf", "caf", &["-c:a", "pcm_s16le"]),
        ("c.mp3", "mp3", &["-c:a", "libmp3lame"]),
    ] {
        let Some(p) = sound(name, 48_000, 2, args) else { return };
        asked.push((p, container));
    }
    // every decoder that is made and every sample that is given to one is heard of; other tests decode other files meanwhile
    let seen = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let n = seen.clone();
    let mine: Vec<PathBuf> = asked.iter().flat_map(|a| [a.0.clone(), a.0.canonicalize().unwrap()]).collect();
    let _r = inject::rule(move |q, _| {
        if mine.iter().any(|m| m == q) {
            n.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        None
    });
    for (p, container) in &asked {
        let i = probe(p).unwrap_or_else(|e| panic!("{}: {e:#}", p.display()));
        assert_eq!(i.container, *container, "{}", p.display());
        // what is known without decoding is all there
        assert!(i.duration > pn_base::Time::ZERO && (!i.video.is_empty() || !i.audio.is_empty()), "{}", p.display());
        assert!(i.video.iter().all(|v| v.width == 640 && v.height == 360 && v.frames == 24 && !v.codec.is_empty()), "{}", p.display());
    }
    assert_eq!(seen.load(std::sync::atomic::Ordering::Relaxed), 0, "a probe decoded something");
    // (and it would have been heard of)
    open_video(&asked[0].0, 0, OpenOptions::default()).unwrap().get(5).unwrap();
    assert!(seen.load(std::sync::atomic::Ordering::Relaxed) > 0);
    for (layout, n) in [("mono", 1), ("stereo", 2), ("5.1", 6), ("7.1", 8)] {
        for ext in ["mov", "wav"] {
            let Some(p) = make(&format!("proof_layout_{layout}.{ext}"), |o| {
                let src = format!("anoisesrc=r=48000:d=1,aformat=channel_layouts={layout}");
                run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", &src, "-c:a", "pcm_s24le", o]);
            }) else {
                return;
            };
            let a = probe(&p).unwrap().audio[0].clone();
            assert_eq!((a.channels, a.layout.as_str()), (n, layout), "{ext}");
        }
    }
}
