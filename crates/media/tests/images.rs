//! Still images: precision, alpha, orientation, color space ids, every format.
mod common;
use common::*;
use pn_media::*;
use std::path::Path;

fn pattern(w: u32, h: u32, alpha: bool) -> Image {
    let mut r = Rng(99);
    let px = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let n = r.below(65536) as f32 / 65535.;
            [x as f32 / (w - 1) as f32, y as f32 / (h - 1) as f32, n, if alpha { ((x * 7 + y * 3) % 256) as f32 / 255. } else { 1. }]
        })
        .collect();
    Image { w, h, px, color_space: "srgb".into() }
}
fn max_diff(a: &Image, b: &Image, alpha_weighted: bool) -> f32 {
    assert_eq!((a.w, a.h), (b.w, b.h));
    a.px.iter()
        .zip(&b.px)
        .map(|(p, q)| (0..4).map(|c| (p[c] - q[c]).abs() * if alpha_weighted && c < 3 { p[3] } else { 1. }).fold(0., f32::max))
        .fold(0., f32::max)
}
fn psnr(a: &Image, b: &Image) -> f64 {
    let e: f64 = a.px.iter().zip(&b.px).map(|(p, q)| (0..3).map(|c| ((p[c] - q[c]) as f64).powi(2)).sum::<f64>()).sum::<f64>()
        / (a.px.len() * 3) as f64;
    -10. * e.max(1e-12).log10()
}
fn tmp(name: &str) -> std::path::PathBuf {
    home();
    let d = dir().join("out");
    std::fs::create_dir_all(&d).unwrap();
    d.join(format!("{}-{name}", std::process::id()))
}
#[test]
fn lossless_round_trips() {
    for (f, ext, tol) in [
        // dithered: within a code, right on average
        (ImageFormat::Png8, "png", 1.0 / 255.),
        (ImageFormat::Png16, "png", 0.51 / 65535.),
        (ImageFormat::Tiff8, "tif", 1.0 / 255.),
        (ImageFormat::Tiff16, "tif", 0.51 / 65535.),
        (ImageFormat::Exr, "exr", 1. / 2048.),
    ] {
        for alpha in [false, true] {
            let img = pattern(131, 77, alpha);
            let p = tmp(&format!("rt-{f:?}-{alpha}.{ext}"));
            save_image(&p, &img, f, 1.0).unwrap();
            let r = load_image(&p).unwrap();
            let d = max_diff(&img, &r, alpha);
            assert!(d <= tol + 1e-6, "{f:?} alpha {alpha}: max difference {d}");
            assert_eq!(r.color_space, "srgb", "{f:?}");
            // deterministic
            let (a, b) = (std::fs::read(&p).unwrap(), {
                save_image(&p, &img, f, 1.0).unwrap();
                std::fs::read(&p).unwrap()
            });
            assert!(a == b, "{f:?} is not deterministic");
            std::fs::remove_file(&p).unwrap();
        }
    }
    let img = pattern(131, 77, false);
    let p = tmp("rt.dpx");
    save_image(&p, &img, ImageFormat::Dpx10, 1.0).unwrap();
    let r = load_image(&p).unwrap();
    assert!(max_diff(&img, &r, false) <= 0.5 / 1023. + 1e-6);
    assert_eq!(r.color_space, img.color_space);
    std::fs::remove_file(&p).unwrap();
}
/// A gradient that 8 bits cannot hold is dithered (no bands, right means), and a picture of 8 bits stays what it is.
#[test]
fn eight_bits_are_dithered() {
    let (w, h) = (256u32, 64u32);
    let ramp = |x: u32| 0.30 + x as f32 / 255.0 * 0.04;
    let at = |v: f32| [v, v * 0.8, v * 0.5, 1.0];
    let img = Image { w, h, px: (0..w * h).map(|i| at(ramp(i % w))).collect(), color_space: "srgb".into() };
    let codes = Image { px: img.px.iter().map(|p| p.map(|v| (v * 255.0).round() / 255.0)).collect(), ..img.clone() };
    for (f, ext) in [(ImageFormat::Png8, "png"), (ImageFormat::Tiff8, "tif")] {
        let p = tmp(&format!("dither-{f:?}.{ext}"));
        save_image(&p, &img, f, 1.0).unwrap();
        let r = load_image(&p).unwrap();
        for c in 0..3 {
            let mut varied = 0;
            for x in 0..w {
                let col: Vec<f32> = (0..h).map(|y| r.px[(y * w + x) as usize][c] * 255.0).collect();
                let (mean, want) = (col.iter().sum::<f32>() / h as f32, at(ramp(x))[c] * 255.0);
                assert!((mean - want).abs() < 0.2, "{f:?} column {x}: {mean} for {want}");
                varied += col.iter().any(|v| (v - col[0]).abs() > 0.5) as u32;
            }
            assert!(varied > w / 2, "{f:?}: {varied} columns with more than one code");
            let (a, b) = (r.px.iter().map(|p| p[c] as f64).sum::<f64>(), img.px.iter().map(|p| p[c] as f64).sum::<f64>());
            assert!((a - b).abs() / (w * h) as f64 * 255.0 < 0.01, "{f:?}: the picture is {} codes off", (a - b) / (w * h) as f64 * 255.0);
        }
        save_image(&p, &codes, f, 1.0).unwrap();
        assert_eq!(max_diff(&codes, &load_image(&p).unwrap(), false), 0.0, "{f:?}");
        std::fs::remove_file(&p).unwrap();
    }
}
#[test]
fn lossy_formats() {
    let mut img = pattern(256, 144, false);
    // smooth content: lossy codecs are not meant for white noise
    for (i, p) in img.px.iter_mut().enumerate() {
        p[2] = 0.5 + 0.5 * ((i % 256) as f32 * 0.05).sin() * ((i / 256) as f32 * 0.07).cos()
    }
    for (f, min) in [(ImageFormat::Jpeg, 34.), (ImageFormat::Heic, 34.)] {
        let p = tmp(&format!("lossy-{f:?}.{}", if f == ImageFormat::Jpeg { "jpg" } else { "heic" }));
        save_image(&p, &img, f, 0.95).unwrap();
        let r = load_image(&p).unwrap();
        let q = psnr(&img, &r);
        assert!(q > min, "{f:?}: {q:.1} dB");
        std::fs::remove_file(&p).unwrap();
    }
    let j = encode_image(&img, ImageFormat::Jpeg, 0.8).unwrap();
    assert!(j.starts_with(&[0xff, 0xd8]));
    assert!(encode_image(&img, ImageFormat::Png8, 1.0).unwrap().starts_with(b"\x89PNG"));
    assert!(encode_image(&Image::default(), ImageFormat::Png8, 1.0).is_err());
}
#[test]
fn color_space_ids_survive() {
    let base = pattern(16, 16, false);
    for d in pn_color::SPACES {
        for (f, ext) in [
            (ImageFormat::Png16, "png"),
            (ImageFormat::Tiff16, "tif"),
            (ImageFormat::Exr, "exr"),
            (ImageFormat::Jpeg, "jpg"),
            (ImageFormat::Heic, "heic"),
        ] {
            let img = Image { color_space: d.id.into(), ..base.clone() };
            let p = tmp(&format!("cs-{}.{ext}", d.id));
            save_image(&p, &img, f, 1.0).unwrap();
            let r = load_image(&p).unwrap();
            assert_eq!(r.color_space, d.id, "{f:?}");
            if f == ImageFormat::Png16 {
                assert!(max_diff(&img, &r, false) < 1e-5, "{}: values must not be color managed", d.id)
            }
            std::fs::remove_file(&p).unwrap();
        }
    }
}
#[test]
fn exr_values_beyond_one() {
    let mut img = pattern(64, 40, false);
    for (i, p) in img.px.iter_mut().enumerate() {
        *p = [i as f32 * 0.25, -(i as f32) * 0.01, 1e-4 * i as f32, 1.0]
    }
    img.color_space = "aces2065-1".into();
    let p = tmp("hdr.exr");
    save_image(&p, &img, ImageFormat::Exr, 1.0).unwrap();
    let r = load_image(&p).unwrap();
    assert_eq!(r.color_space, "aces2065-1");
    for (a, b) in img.px.iter().zip(&r.px) {
        for c in 0..3 {
            assert_eq!(half::f16::from_f32(a[c]).to_f32(), b[c])
        }
    }
    // other readers agree
    if have_ffmpeg() {
        let raw = run("ffmpeg", &["-v", "error", "-i", p.to_str().unwrap(), "-pix_fmt", "gbrpf16le", "-f", "rawvideo", "-"]);
        let f: Vec<f32> = raw.as_chunks::<2>().0.iter().map(|c| half::f16::from_le_bytes(*c).to_f32()).collect();
        let n = 64 * 40;
        for i in (0..n).step_by(17) {
            assert_eq!((f[2 * n + i], f[i], f[n + i]), (r.px[i][0], r.px[i][1], r.px[i][2]), "pixel {i}")
        }
    }
    std::fs::remove_file(&p).unwrap();
}
/// ffmpeg writes the file and the raw reference from the same source.
fn against_ffmpeg(name: &str, args: &[&str], raw_fmt: &str, read: fn(&[u8], usize, usize) -> [f32; 3], tol: f32) {
    let (w, h) = (322usize, 182usize);
    let src = format!("testsrc2=s={w}x{h}:r=1:d=1,format=rgb48le,noise=alls=40:allf=t:all_seed=5");
    let Some(p) = make(name, |out| {
        let mut a = vec!["-v", "error", "-y", "-f", "lavfi", "-i", &src, "-frames:v", "1"];
        a.extend_from_slice(args);
        a.push(out);
        run("ffmpeg", &a);
    }) else {
        return;
    };
    let raw = run("ffmpeg", &["-v", "error", "-i", p.to_str().unwrap(), "-pix_fmt", raw_fmt, "-f", "rawvideo", "-"]);
    let img = load_image(&p).unwrap();
    assert_eq!((img.w as usize, img.h as usize), (w, h));
    for i in 0..w * h {
        let want = read(&raw, i, w * h);
        for c in 0..3 {
            assert!((img.px[i][c] - want[c]).abs() <= tol, "{name}: pixel {i} channel {c}: {} vs {}", img.px[i][c], want[c])
        }
    }
}
#[test]
fn reads_what_others_write() {
    fn rgb48(d: &[u8], i: usize, _: usize) -> [f32; 3] {
        std::array::from_fn(|c| u16::from_le_bytes([d[i * 6 + c * 2], d[i * 6 + c * 2 + 1]]) as f32 / 65535.)
    }
    fn rgb24(d: &[u8], i: usize, _: usize) -> [f32; 3] {
        std::array::from_fn(|c| d[i * 3 + c] as f32 / 255.)
    }
    fn gbr10(d: &[u8], i: usize, n: usize) -> [f32; 3] {
        let g = |p: usize| u16::from_le_bytes([d[(p * n + i) * 2], d[(p * n + i) * 2 + 1]]) as f32 / 1023.;
        [g(2), g(0), g(1)]
    }
    fn gbr12(d: &[u8], i: usize, n: usize) -> [f32; 3] {
        let g = |p: usize| u16::from_le_bytes([d[(p * n + i) * 2], d[(p * n + i) * 2 + 1]]) as f32 / 4095.;
        [g(2), g(0), g(1)]
    }
    fn gbrf(d: &[u8], i: usize, n: usize) -> [f32; 3] {
        let g = |p: usize| f32::from_le_bytes(d[(p * n + i) * 4..(p * n + i) * 4 + 4].try_into().unwrap());
        [g(2), g(0), g(1)]
    }
    fn gbrh(d: &[u8], i: usize, n: usize) -> [f32; 3] {
        let g = |p: usize| half::f16::from_le_bytes([d[(p * n + i) * 2], d[(p * n + i) * 2 + 1]]).to_f32();
        [g(2), g(0), g(1)]
    }
    against_ffmpeg("rd16.png", &["-pix_fmt", "rgb48be"], "rgb48le", rgb48, 1e-6);
    against_ffmpeg("rd8.png", &["-pix_fmt", "rgb24"], "rgb24", rgb24, 1e-6);
    against_ffmpeg("rd16.tif", &["-pix_fmt", "rgb48le"], "rgb48le", rgb48, 1e-6);
    against_ffmpeg("rd16lzw.tif", &["-pix_fmt", "rgb48le", "-compression_algo", "lzw"], "rgb48le", rgb48, 1e-6);
    against_ffmpeg("rd10be.dpx", &["-pix_fmt", "gbrp10be"], "gbrp10le", gbr10, 1e-6);
    against_ffmpeg("rd10le.dpx", &["-pix_fmt", "gbrp10le"], "gbrp10le", gbr10, 1e-6);
    against_ffmpeg("rd12.dpx", &["-pix_fmt", "gbrp12be"], "gbrp12le", gbr12, 1e-6);
    against_ffmpeg("rd8.dpx", &["-pix_fmt", "rgb24"], "rgb24", rgb24, 1e-6);
    against_ffmpeg("rd16.dpx", &["-pix_fmt", "rgb48be"], "rgb48le", rgb48, 1e-6);
    for c in ["none", "rle", "zip1", "zip16"] {
        against_ffmpeg(
            &format!("rdh_{c}.exr"),
            &["-vf", "format=gbrpf32le,exposure=exposure=2", "-format", "half", "-compression", c],
            "gbrpf16le",
            gbrh,
            1e-6,
        );
        against_ffmpeg(
            &format!("rdf_{c}.exr"),
            &["-vf", "format=gbrpf32le,exposure=exposure=2", "-format", "float", "-compression", c],
            "gbrpf32le",
            gbrf,
            1e-6,
        );
    }
}
/// Insert an EXIF orientation into a JPEG.
fn with_orientation(jpeg: &[u8], o: u8) -> Vec<u8> {
    let exif = [b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".as_slice(), &[o, 0, 0, 0, 0, 0, 0]].concat();
    let mut v = vec![0xff, 0xd8, 0xff, 0xe1];
    v.extend((exif.len() as u16 + 2).to_be_bytes());
    v.extend(exif);
    v.extend(&jpeg[2..]);
    v
}
#[test]
fn orientation_is_applied() {
    // a picture whose corners identify themselves: red top-left, green top-right, blue bottom-left
    let (w, h) = (48u32, 32u32);
    let px = (0..w * h)
        .map(|i| {
            let (l, t) = (i % w < w / 2, i / w < h / 2);
            match (l, t) {
                (true, true) => [1., 0., 0., 1.],
                (false, true) => [0., 1., 0., 1.],
                (true, false) => [0., 0., 1., 1.],
                _ => [1., 1., 1., 1.],
            }
        })
        .collect();
    let j = encode_image(&Image { w, h, px, color_space: "srgb".into() }, ImageFormat::Jpeg, 1.0).unwrap();
    let name = |p: [f32; 4]| match (p[0] > 0.5, p[1] > 0.5, p[2] > 0.5) {
        (true, false, false) => 'R',
        (false, true, false) => 'G',
        (false, false, true) => 'B',
        (true, true, true) => 'W',
        _ => '?',
    };
    // EXIF: what the stored top-left/top-right/bottom-left/bottom-right corners become on display
    for (o, want) in [(1, "RGBW"), (2, "GRWB"), (3, "WBGR"), (4, "BWRG"), (5, "RBGW"), (6, "BRWG"), (7, "WGBR"), (8, "GWRB")] {
        let p = tmp(&format!("o{o}.jpg"));
        std::fs::write(&p, with_orientation(&j, o)).unwrap();
        let i = load_image(&p).unwrap();
        assert_eq!((i.w, i.h), if o >= 5 { (h, w) } else { (w, h) });
        let at = |x: u32, y: u32| name(i.px[(y * i.w + x) as usize]);
        let got: String = [at(4, 4), at(i.w - 5, 4), at(4, i.h - 5), at(i.w - 5, i.h - 5)].iter().collect();
        assert_eq!(got, want, "orientation {o}");
        std::fs::remove_file(&p).unwrap();
    }
}
#[test]
fn damaged_files_are_errors() {
    home();
    let img = pattern(64, 64, false);
    for (f, ext) in [
        (ImageFormat::Png16, "png"),
        (ImageFormat::Jpeg, "jpg"),
        (ImageFormat::Tiff16, "tif"),
        (ImageFormat::Exr, "exr"),
        (ImageFormat::Dpx10, "dpx"),
    ] {
        let d = encode_image(&img, f, 0.9).unwrap();
        for cut in [0, 1, 7, 100] {
            let p = tmp(&format!("bad-{cut}.{ext}"));
            std::fs::write(&p, &d[..cut.min(d.len())]).unwrap();
            let e = load_image(&p).err().unwrap_or_else(|| panic!("{f:?} cut to {cut} loaded"));
            assert!(format!("{e:#}").contains("loading"), "{e:#}");
            std::fs::remove_file(&p).unwrap();
        }
    }
    assert!(load_image(Path::new("/nonexistent.png")).is_err());
    assert!(save_image(Path::new("/nonexistent/dir/x.png"), &img, ImageFormat::Png8, 1.0).is_err());
}

/// A channel of transparency where everything is opaque, on request: PNG, TIFF and EXR, and the colours are what they were.
#[test]
fn opaque_pictures_with_a_channel_of_transparency() {
    let img = Image { w: 8, h: 4, px: (0..32).map(|i| [i as f32 / 31.0, 0.5, 0.25, 1.0]).collect(), color_space: "srgb".into() };
    let d = std::env::temp_dir().join(format!("pn-opaque-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    for (f, n) in [(ImageFormat::Png16, "a.png"), (ImageFormat::Tiff16, "a.tif"), (ImageFormat::Exr, "a.exr")] {
        let (with, without) = (encode_image_with_alpha(&img, f, 1.0).unwrap(), encode_image(&img, f, 1.0).unwrap());
        for (x, alpha) in [(&with, true), (&without, false)] {
            let p = d.join(n);
            std::fs::write(&p, x).unwrap();
            assert_eq!(pn_media::probe(&p).unwrap().video[0].alpha, alpha, "{n}");
            let y = load_image(&p).unwrap();
            let off = y.px.iter().zip(&img.px).flat_map(|(a, b)| (0..4).map(move |c| (a[c] - b[c]).abs())).fold(0.0, f32::max);
            assert!(off < 3e-4, "{n}: {off}");
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}
