// SPDX-License-Identifier: LGPL-2.1-or-later. After files of FFmpeg, see NOTICE.md.
//! The decoded picture equals ffmpeg's, sample by sample.
mod common;
use common::*;
use pn_dnx::*;

/// The reference is ffmpeg's C transform ("-idct simple"), the same on every machine. For 8 bits its default on a Mac is a NEON version that differs by
/// one in a few samples; above 8 bits the C one is the only one, so there the default must agree too.
fn check(name: &str, packets: &[Vec<u8>]) {
    check_report(name, packets, &Report::default())
}
fn check_report(name: &str, packets: &[Vec<u8>], report: &Report) {
    let i = info(&packets[0]).unwrap_or_else(|e| panic!("{name}: {e}"));
    let ours: Vec<u8> = packets
        .iter()
        .enumerate()
        .flat_map(|(n, p)| {
            let (d, r) = decode_planar(p, 1 + n * 5).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(r, *report, "{name} frame {n}");
            d
        })
        .collect();
    let picture = ours.len() / packets.len();
    for args in [&["-idct", "simple"][..], &[]].iter().take(if i.bits == 8 { 1 } else { 2 }) {
        let theirs = reference(name, packets, args).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(ours.len(), theirs.len(), "{name}");
        for (n, (a, b)) in ours.chunks(picture).zip(theirs.chunks(picture)).enumerate() {
            if let Some(d) = first_difference(&i, a, b) {
                panic!("{name} frame {n} {args:?}: {d}");
            }
        }
    }
    println!(
        "exact: {name} {}x{} {} bit {:?}{} cid {} {}",
        i.width,
        i.height,
        i.bits,
        i.chroma,
        if i.interlaced { " interlaced" } else { "" },
        i.cid,
        i.profile
    );
}
fn run(specs: &[Spec]) {
    if !have_ffmpeg() {
        return;
    }
    for s in specs {
        let p = encode(s, 2);
        let i = info(&p[0]).unwrap_or_else(|e| panic!("{}: {e}", s.name));
        assert_eq!((i.width, i.height, i.cid), (s.size.0, s.size.1, s.cid), "{}", s.name);
        assert_eq!(i.interlaced, s.args.contains("ildct"), "{}", s.name);
        assert_eq!(native_format(&i), s.pix_fmt, "{}", s.name);
        check(s.name, &p);
    }
}
const NOISE: &str = "testsrc2|noise=alls=60:allf=t";
const HEAVY: &str = "testsrc2|noise=alls=100:allf=t+u";
const PLAIN: &str = "testsrc2";
const FRACTAL: &str = "mandelbrot";
const fn spec(name: &'static str, source: &'static str, w: u32, h: u32, pix_fmt: &'static str, args: &'static str, cid: u32) -> Spec {
    Spec { name, source, size: (w, h), pix_fmt, args, cid }
}
#[test]
fn dnxhd_1080p() {
    run(&[
        spec("1235", NOISE, 1920, 1080, "yuv422p10le", "-b:v 185M", 1235),
        spec("1235b", FRACTAL, 1920, 1080, "yuv422p10le", "-b:v 440M", 1235),
        spec("1237", NOISE, 1920, 1080, "yuv422p", "-b:v 145M", 1237),
        spec("1238", FRACTAL, 1920, 1080, "yuv422p", "-b:v 220M", 1238),
        spec("1238b", HEAVY, 1920, 1080, "yuv422p", "-b:v 220M", 1238),
        spec("1253", PLAIN, 1920, 1080, "yuv422p", "-b:v 36M", 1253),
        spec("1259", NOISE, 1440, 1080, "yuv422p", "-b:v 63M", 1259),
    ]);
}
#[test]
fn dnxhd_720p() {
    run(&[
        spec("1250", NOISE, 1280, 720, "yuv422p10le", "-b:v 90M", 1250),
        spec("1251", FRACTAL, 1280, 720, "yuv422p", "-b:v 220M", 1251),
        spec("1251b", HEAVY, 1280, 720, "yuv422p", "-b:v 90M", 1251),
        spec("1252", NOISE, 1280, 720, "yuv422p", "-b:v 60M", 1252),
        spec("1258", PLAIN, 960, 720, "yuv422p", "-b:v 42M", 1258),
        spec("1258b", NOISE, 960, 720, "yuv422p", "-b:v 115M", 1258),
    ]);
}
#[test]
fn dnxhd_interlaced() {
    run(&[
        spec("1241", NOISE, 1920, 1080, "yuv422p10le", "-b:v 220M -flags +ildct", 1241),
        spec("1242", NOISE, 1920, 1080, "yuv422p", "-b:v 145M -flags +ildct", 1242),
        spec("1243", FRACTAL, 1920, 1080, "yuv422p", "-b:v 220M -flags +ildct", 1243),
        spec("1244", NOISE, 1440, 1080, "yuv422p", "-b:v 145M -flags +ildct", 1244),
        spec("1260", NOISE, 1440, 1080, "yuv422p", "-b:v 80M -flags +ildct -strict experimental", 1260),
    ]);
}
#[test]
fn field_order() {
    if !have_ffmpeg() {
        return;
    }
    let mut seen = Vec::new();
    for (name, source) in [("tff", "testsrc2|setfield=tff"), ("bff", "testsrc2|setfield=bff")] {
        let p = encode(&spec(name, source, 1920, 1080, "yuv422p", "-b:v 145M -flags +ildct", 1242), 1);
        let i = info(&p[0]).expect("header");
        seen.push(i.top_field_first);
        check(name, &p);
    }
    assert_eq!(seen, [true, false]);
}
#[test]
fn dnxhr_8_bit() {
    run(&[
        spec("lb", NOISE, 1920, 1080, "yuv422p", "-profile:v dnxhr_lb", 1274),
        spec("lb_dci", FRACTAL, 1998, 1080, "yuv422p", "-profile:v dnxhr_lb", 1274),
        spec("sq", NOISE, 720, 576, "yuv422p", "-profile:v dnxhr_sq", 1273),
        spec("sq_min", NOISE, 256, 120, "yuv422p", "-profile:v dnxhr_sq", 1273),
        spec("hq", FRACTAL, 2048, 858, "yuv422p", "-profile:v dnxhr_hq", 1272),
        spec("hq_small", HEAVY, 638, 362, "yuv422p", "-profile:v dnxhr_hq", 1272),
        spec("hq_odd", FRACTAL, 639, 361, "yuv422p", "-profile:v dnxhr_hq", 1272),
        spec("hq_tall", NOISE, 264, 1536, "yuv422p", "-profile:v dnxhr_hq", 1272),
        spec("hq_uhd", NOISE, 3840, 2160, "yuv422p", "-profile:v dnxhr_hq", 1272),
    ]);
}
#[test]
fn dnxhr_10_bit() {
    run(&[
        spec("hqx", NOISE, 1920, 1080, "yuv422p10le", "-profile:v dnxhr_hqx", 1271),
        spec("hqx_dci", FRACTAL, 1998, 1080, "yuv422p10le", "-profile:v dnxhr_hqx", 1271),
        spec("hqx_small", HEAVY, 258, 130, "yuv422p10le", "-profile:v dnxhr_hqx", 1271),
        spec("hqx_uhd", NOISE, 3840, 2160, "yuv422p10le", "-profile:v dnxhr_hqx", 1271),
    ]);
}
#[test]
fn dnxhr_444() {
    run(&[
        spec("444", NOISE, 1920, 1080, "yuv444p10le", "-profile:v dnxhr_444", 1270),
        spec("444_odd", FRACTAL, 723, 481, "yuv444p10le", "-profile:v dnxhr_444", 1270),
        spec("rgb", FRACTAL, 1280, 720, "gbrp10le", "-profile:v dnxhr_444", 1270),
        spec("rgb_odd", FRACTAL, 1001, 301, "gbrp10le", "-profile:v dnxhr_444", 1270),
    ]);
}

/// What the encoder cannot make: the same data under another header, which both decoders must read alike.
fn mutated(name: &str, s: &Spec, change: impl Fn(&mut Vec<u8>)) {
    if !have_ffmpeg() {
        return;
    }
    let mut p = encode(s, 1);
    p.iter_mut().for_each(change);
    check(name, &p);
}
fn set_cid(f: &mut [u8], cid: u32) {
    f[0x28..0x2c].copy_from_slice(&cid.to_be_bytes());
}
/// Switches a frame to macroblock adaptive field coding and makes the first macroblock of every row a field one.
fn set_mbaff(f: &mut [u8]) {
    f[6] |= 0x20;
    f[0x22] |= 4;
    let rows = u16::from_be_bytes([f[0x16c], f[0x16d]]) as usize;
    let start = if rows > 68 { 0x170 + rows * 4 } else { 0x280 };
    for r in 0..rows {
        let at = 0x170 + r * 4;
        let o = u32::from_be_bytes(f[at..at + 4].try_into().expect("4 bytes")) as usize;
        assert_eq!(f[start + o] & 0x80, 0, "quantiser below 1024");
        f[start + o] |= 0x80;
    }
}
#[test]
fn twelve_bit() {
    let s = spec("12a", NOISE, 1280, 722, "yuv422p10le", "-profile:v dnxhr_hqx", 1271);
    mutated("hqx 12 bit", &s, |f| f[0x21] = 0x78);
    let s = spec("12b", FRACTAL, 1280, 720, "yuv444p10le", "-profile:v dnxhr_444", 1270);
    mutated("444 12 bit", &s, |f| f[0x21] = 0x78);
    let s = spec("12c", FRACTAL, 1281, 719, "gbrp10le", "-profile:v dnxhr_444", 1270);
    mutated("rgb 12 bit", &s, |f| f[0x21] = 0x78);
}
#[test]
fn dnxhd_444() {
    let s = spec("1256", NOISE, 1920, 1080, "gbrp10le", "-profile:v dnxhr_444", 1270);
    mutated("1256 rgb", &s, |f| {
        set_cid(f, 1256);
        f[4] = 2;
    });
    let s = spec("1256y", FRACTAL, 1920, 1080, "yuv444p10le", "-profile:v dnxhr_444", 1270);
    mutated("1256 yuv", &s, |f| {
        set_cid(f, 1256);
        f[4] = 1;
    });
}
#[test]
fn field_macroblocks() {
    let s = spec("1260", NOISE, 1440, 1080, "yuv422p", "-b:v 63M", 1259);
    mutated("1260 mbaff", &s, |f| {
        set_cid(f, 1260);
        set_mbaff(f);
        // ffmpeg's splitter takes two units for a frame
        f.resize(f.len() * 2, 0);
    });
    let s = spec("hqx_mbaff", NOISE, 1920, 1080, "yuv422p10le", "-profile:v dnxhr_hqx", 1271);
    mutated("hqx mbaff", &s, |f| set_mbaff(f));
    let s = spec("444_mbaff", NOISE, 722, 483, "yuv444p10le", "-profile:v dnxhr_444", 1270);
    mutated("444 mbaff", &s, |f| set_mbaff(f));
}
/// Macroblocks in another colour model than the header's are stored as they are coded, like ffmpeg does, and reported.
#[test]
fn color_switch() {
    if !have_ffmpeg() {
        return;
    }
    for pix_fmt in ["yuv444p10le", "gbrp10le"] {
        let mut p = encode(&spec("act", NOISE, 640, 360, pix_fmt, "-profile:v dnxhr_444", 1270), 1);
        let f = &mut p[0];
        for r in 3..20 {
            let o = u32::from_be_bytes(f[0x170 + r * 4..][..4].try_into().expect("4 bytes")) as usize;
            f[0x280 + o + 1] ^= 0x10;
        }
        check_report("color switch", &p, &Report { color_switch: true, ..Report::default() });
    }
}
/// Extreme coefficients: every quantiser at its largest value drives the transform into overflow and clipping.
#[test]
fn overflow() {
    for (name, w, h, fmt, args, cid) in [
        ("hq overflow", 1280, 720, "yuv422p", "-profile:v dnxhr_hq", 1272),
        ("hqx overflow", 1280, 720, "yuv422p10le", "-profile:v dnxhr_hqx", 1271),
        ("hqx 12 overflow", 1280, 720, "yuv422p10le", "-profile:v dnxhr_hqx", 1271),
        ("444 overflow", 1280, 720, "gbrp10le", "-profile:v dnxhr_444", 1270),
        ("444 12 overflow", 1280, 720, "gbrp10le", "-profile:v dnxhr_444", 1270),
        ("lb overflow", 1280, 720, "yuv422p", "-profile:v dnxhr_lb", 1274),
    ] {
        let s = spec("ov", HEAVY, w, h, fmt, args, cid);
        mutated(name, &s, |f| {
            if name.contains("12") {
                f[0x21] = 0x78;
            }
            let rows = u16::from_be_bytes([f[0x16c], f[0x16d]]) as usize;
            for r in 0..rows {
                let at = 0x170 + r * 4;
                let o = 0x280 + u32::from_be_bytes(f[at..at + 4].try_into().expect("4 bytes")) as usize;
                f[o] = 0xff;
                f[o + 1] |= 0xe0;
            }
        });
    }
}
/// Real files of other encoders, when somebody put some into target/scratch/dnx/samples.
#[test]
fn samples() {
    let Ok(dir) = std::fs::read_dir(scratch().join("samples")) else {
        println!("skipped: no samples");
        return;
    };
    if !have_ffmpeg() {
        return;
    }
    for e in dir.flatten() {
        let path = e.path().to_string_lossy().into_owned();
        let name = e.file_name().to_string_lossy().into_owned();
        let raw = scratch().join(format!("sample.{}.dnxhd", std::process::id()));
        let r = raw.to_string_lossy().into_owned();
        ffmpeg(&["-i", &path, "-frames:v", "1", "-c", "copy", "-f", "dnxhd", &r]).expect("a frame");
        let data = std::fs::read(&raw).expect("frame");
        let _ = std::fs::remove_file(&raw);
        println!("{name}: {:?}", info(&data));
        check(&name, &[data]);
    }
}
