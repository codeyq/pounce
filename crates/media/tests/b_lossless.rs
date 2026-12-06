//! fmt-lossless-misc: FFV1 (RFC 9043, Pounce's decoder), TGA and Photo-JPEG, made by another program (ffmpeg, from outside) of known pictures: what
//! is lossless comes back sample for sample, Photo-JPEG as that program decodes it within a code. (QuickTime Animation: b_animation.rs.)
mod common;
use common::*;
use pn_media::*;
use std::path::{Path, PathBuf};

const SRC: &str = "testsrc2=s=160x90:r=25:d=0.4,noise=alls=12:allf=t";
fn made(name: &str, fmt: &str, enc: &str) -> Option<PathBuf> {
    make(name, |o| {
        let src = format!("{SRC},format={fmt}");
        let mut a = vec!["-v", "error", "-y", "-f", "lavfi", "-i", &src, "-pix_fmt", fmt];
        a.extend(enc.split(' '));
        a.push(o);
        drop(run("ffmpeg", &a));
    })
}
/// The source itself, as that program writes raw pictures of it.
fn source(fmt: &str) -> Vec<u8> {
    let src = format!("{SRC},format={fmt}");
    run("ffmpeg", &["-v", "error", "-f", "lavfi", "-i", &src, "-pix_fmt", fmt, "-f", "rawvideo", "-"])
}
/// A decoded picture as 8 or 16 bit planes in the order of `fmt`'s raw form: yuv*p as Y, Cb, Cr; rgb24 as R, G, B interleaved (of BGRA).
fn planes(f: &VideoFrame, fmt: &str) -> Vec<u8> {
    let (w, h) = (f.crop[2] as usize, f.crop[3] as usize);
    let mut o = vec![];
    match f.layout {
        Layout::BiPlanar { chroma_w, chroma_h, bits } => {
            let deep = bits > 8;
            let shift = 16 - if fmt.contains("10") { 10 } else if fmt.contains("12") { 12 } else if fmt.contains("16") { 16 } else { 8 };
            f.pb.map_read(0, |d, row| {
                for y in 0..h {
                    if deep {
                        o.extend(d[y * row..][..w * 2].as_chunks::<2>().0.iter().flat_map(|v| (u16::from_le_bytes(*v) >> shift).to_le_bytes()));
                    } else {
                        o.extend_from_slice(&d[y * row..][..w]);
                    }
                }
            })
            .unwrap();
            if fmt.starts_with("gray") {
                return o;
            }
            let (cw, ch) = (w.div_ceil(chroma_w as usize), h.div_ceil(chroma_h as usize));
            f.pb.map_read(1, |d, row| {
                for k in 0..2 {
                    for y in 0..ch {
                        if deep {
                            o.extend(d[y * row..][..cw * 4].as_chunks::<4>().0.iter().flat_map(|v| (u16::from_le_bytes([v[k * 2], v[k * 2 + 1]]) >> shift).to_le_bytes()));
                        } else {
                            o.extend(d[y * row..][..cw * 2].as_chunks::<2>().0.iter().map(|v| v[k]));
                        }
                    }
                }
            })
            .unwrap();
        }
        _ => {
            // BGRA of 8 bits a sample, as the system gives RGB
            f.pb.map_read(0, |d, row| {
                for y in 0..h {
                    for px in d[y * row..][..w * 4].as_chunks::<4>().0 {
                        o.extend_from_slice(&[px[2], px[1], px[0]]);
                    }
                }
            })
            .unwrap();
        }
    }
    o
}
fn every_picture(p: &Path, fmt: &str, want: &[u8], tolerance: i32) {
    let s = open_video(p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{}: {e:#}", p.display()));
    let n = s.frame_count();
    let one = want.len() / n as usize;
    assert_eq!(one * n as usize, want.len(), "{}: {n} pictures", p.display());
    for i in (0..n).chain((0..n).rev()) {
        let f = s.get(i).unwrap_or_else(|e| panic!("{} {i}: {e:#}", p.display()));
        let got = planes(&f, fmt);
        let w = &want[i as usize * one..][..one];
        assert_eq!(got.len(), one, "{} {i}", p.display());
        let worst = got.iter().zip(w).map(|(a, b)| (*a as i32 - *b as i32).abs()).max().unwrap_or(0);
        assert!(worst <= tolerance, "{}: picture {i} is off by {worst}", p.display());
    }
}

/// FFV1 of every version, coder, depth, colour space and container: sample for sample.
#[test]
fn ffv1_is_lossless() {
    let cases = [
        ("ffv1_v3.mkv", "yuv420p", "-c:v ffv1 -level 3 -coder 1 -slices 4 -slicecrc 1 -g 1"),
        ("ffv1_v3_422_10.mkv", "yuv422p10le", "-c:v ffv1 -level 3 -coder 2 -slices 6 -g 1"),
        ("ffv1_v1_golomb.avi", "yuv420p", "-c:v ffv1 -level 1 -coder 0 -g 1"),
        ("ffv1_v3.avi", "yuv420p", "-c:v ffv1 -level 3 -coder 1 -slices 4 -g 1"),
        ("ffv1_v3_rgb.mkv", "gbrp", "-c:v ffv1 -level 3 -coder 1 -slices 4 -g 1"),
        ("ffv1_v3_gop.mov", "yuv444p", "-c:v ffv1 -level 3 -coder 1 -slices 4 -g 5"),
    ];
    for (name, fmt, enc) in cases {
        let Some(p) = made(&format!("b_lossless_{name}"), fmt, enc) else { return pn_base::skips::missing("ffmpeg") };
        if fmt == "gbrp" {
            // (RGB comes as BGRA; the source in the planes it was coded from, G, B, R, made R, G, B: its way to rgb24 rounds otherwise)
            let g = source("gbrp");
            let n = 160 * 90;
            let want: Vec<u8> = g.chunks_exact(3 * n).flat_map(|f| (0..n).flat_map(move |i| [f[2 * n + i], f[i], f[n + i]])).collect();
            every_picture(&p, "rgb24", &want, 0);
        } else {
            every_picture(&p, fmt, &source(fmt), 0);
        }
    }
    // colours of a quarter of a line (4:1:1) or of a line and a column (4:1:0): every sample is there, standing for itself in the places of a half that it
    // covers (RFC 9043 4.2: ceil(size / subsampling) samples from where the picture begins)
    for (name, fmt, sx, sy) in [("ffv1_411.mkv", "yuv411p", 4usize, 1usize), ("ffv1_410_v1.avi", "yuv410p", 4, 4)] {
        let Some(p) = made(&format!("b_lossless_{name}"), fmt, if sy == 1 { "-c:v ffv1 -level 3 -slices 4 -g 1" } else { "-c:v ffv1 -level 1 -coder 1 -g 1" }) else { return };
        let s = open_video(&p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        // (the other program makes 4:1:0 of 88 lines)
        let (w, h) = (s.info().width as usize, s.info().height as usize);
        let (cw, ch, tw, th) = (w.div_ceil(sx), h.div_ceil(sy), w.div_ceil(2), h.div_ceil(sy.min(2)));
        let src = source(fmt);
        let one = w * h + 2 * cw * ch;
        let want: Vec<u8> = src
            .chunks_exact(one)
            .flat_map(|f| {
                let (luma, colours) = f.split_at(w * h);
                let wide = (0..2).flat_map(move |k| (0..th).flat_map(move |y| (0..tw).map(move |x| colours[k * cw * ch + (y * sy.min(2) / sy).min(ch - 1) * cw + x * 2 / sx])));
                luma.iter().copied().chain(wide).collect::<Vec<u8>>()
            })
            .collect();
        assert_eq!(s.info().chroma, if sy == 1 { 411 } else { 410 }, "{name}: what the file has is told");
        every_picture(&p, if sy == 1 { "yuv422p" } else { "yuv420p" }, &want, 0);
    }
}
/// Photo-JPEG in QuickTime: decoded by the system, close to what the other program decodes (the two convert to RGB in their own ways).
#[test]
fn photo_jpeg_is_read() {
    let Some(p) = made("b_lossless_photojpeg.mov", "yuvj422p", "-c:v mjpeg -q:v 2 -tag:v jpeg") else { return pn_base::skips::missing("ffmpeg") };
    let s = open_video(&p, 0, OpenOptions::default()).unwrap();
    assert_eq!(s.frame_count(), 10);
    // the samples of JPEG are of the full range; what the system gives is compared with the same form of the other program's decoding
    let f = s.get(3).unwrap();
    assert_eq!((f.crop[2] as u32, f.crop[3] as u32), (160, 90));
    let (fmt, range) = match f.layout {
        Layout::BiPlanar { chroma_w: 2, chroma_h: 1, .. } => ("yuv422p", if f.color.full_range { "pc" } else { "tv" }),
        Layout::BiPlanar { chroma_w: 2, chroma_h: 2, .. } => ("yuv420p", if f.color.full_range { "pc" } else { "tv" }),
        _ => ("rgb24", "pc"),
    };
    let all = run("ffmpeg", &["-v", "error", "-i", p.to_str().unwrap(), "-vf", &format!("scale=out_range={range}"), "-pix_fmt", fmt, "-f", "rawvideo", "-"]);
    let one = all.len() / 10;
    let want = &all[3 * one..4 * one];
    let got = planes(&f, fmt);
    assert_eq!(got.len(), want.len(), "{fmt}");
    let mse = got.iter().zip(want).map(|(a, b)| (*a as f64 - *b as f64).powi(2)).sum::<f64>() / got.len() as f64;
    let psnr = 10.0 * (255.0f64 * 255.0 / mse.max(1e-9)).log10();
    println!("Photo-JPEG as {fmt} ({range}): {psnr:.1} dB from the other program's decoding");
    assert!(psnr > 25.0, "Photo-JPEG as {fmt}: {psnr:.1} dB");
}
/// TGA, uncompressed and RLE, 24 and 32 bits: as stored.
#[test]
fn tga_is_lossless() {
    for (name, fmt, enc) in [("b_lossless_24.tga", "bgr24", "-frames:v 1 -c:v targa -rle 0"), ("b_lossless_rle.tga", "bgr24", "-frames:v 1 -c:v targa"), ("b_lossless_32.tga", "bgra", "-frames:v 1 -c:v targa")] {
        let Some(p) = made(name, fmt, enc) else { return pn_base::skips::missing("ffmpeg") };
        // (the source as that program converts it to the same form: its ways to RGB and to BGRA round differently)
        let want: Vec<u8> = if fmt == "bgra" { source("bgra").chunks_exact(4).flat_map(|c| [c[2], c[1], c[0]]).collect() } else { source("rgb24") };
        let img = load_image(&p).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert_eq!((img.w, img.h), (160, 90), "{name}");
        let got: Vec<u8> = img.px.iter().flat_map(|c| [c[0], c[1], c[2]].map(|v| (v * 255.0).round() as u8)).collect();
        let first = &want[..160 * 90 * 3];
        let worst = got.iter().zip(first).map(|(a, b)| (*a as i32 - *b as i32).abs()).max().unwrap_or(0);
        assert_eq!(worst, 0, "{name}");
    }
}
/// DNxUncompressed in MXF (SMPTE RDD 50, written here with Pounce's MXF writer by the labels and keys of RDD 50 Tables 3 to 5): 8 and 10 bits,
/// 4:2:2 and 4:4:4, every code as it was.
#[test]
fn dnx_uncompressed_is_lossless() {
    use pn_mxf::{Description, Pattern, Picture, Rate, Track, Writer};
    let bx = |kind: &[u8; 4], payload: &[u8]| -> Vec<u8> { [&(8 + payload.len() as u32).to_le_bytes()[..], kind, payload].concat() };
    let (w, h) = (64usize, 18usize);
    for (kind, bits, chroma) in [(b"y210", 10u32, 422u32), (b"y208", 8, 422), (b"y410", 10, 444), (b"y408", 8, 444)] {
        let n = w * if chroma == 422 { 2 } else { 3 };
        // codes that say where they are; the order of components is that of the packing
        let code = |f: usize, y: usize, k: usize| ((f * 7 + y * 13 + k * 5) % (1 << bits)) as u16;
        let frame = |f: usize| -> Vec<u8> {
            let mut data = vec![];
            for y in 0..h {
                let c: Vec<u16> = (0..n).map(|k| code(f, y, k)).collect();
                if bits == 8 {
                    data.extend(c.iter().map(|v| *v as u8));
                } else {
                    data.extend(c.iter().map(|v| (v >> 2) as u8));
                    data.extend(c.chunks(4).map(|q| q.iter().enumerate().fold(0u8, |a, (i, v)| a | ((v & 3) as u8) << (i * 2))));
                }
            }
            let info = bx(b"sinf", &[&(w as u32).to_le_bytes()[..], &(h as u32).to_le_bytes(), kind, &[0]].concat());
            bx(b"pack", &[info, bx(b"sdat", &data)].concat())
        };
        let l = |b: [u8; 4]| -> [u8; 16] { [0x06, 0x0e, 0x2b, 0x34, 0x04, 0x01, 0x01, 0x0d, b[0], b[1], b[2], b[3], 0, 0, 0, 0] };
        let mut coding = l([4, 1, 2, 2]);
        coding[12..16].copy_from_slice(&[3, 7, 1, 0]);
        let (mut cf, mut cc) = (l([0x0d, 1, 3, 1]), l([0x0d, 1, 3, 1]));
        cf[12..16].copy_from_slice(&[2, 0x1e, 1, 0]);
        cc[12..16].copy_from_slice(&[2, 0x1e, 2, 0]);
        let pic = Picture {
            coding,
            container: (cf, cc),
            element: (0x18, 0x19),
            width: w as u32,
            height: h as u32,
            stored: (w as u32, h as u32),
            aspect: (w as u32, h as u32),
            line_map: (0, 0),
            depth: bits,
            subsampling: (if chroma == 422 { 2 } else { 1 }, 1),
            levels: (16 << (bits - 8), 235 << (bits - 8), (224 << (bits - 8)) + 1),
            transfer: None,
            primaries: None,
            equations: None,
            signal_standard: 0,
            constant: None,
            rgba: None,
        };
        let p = common::dir().join(format!("b_lossless_dnxuc_{}.mxf", String::from_utf8_lossy(kind)));
        let d = Description { pattern: Pattern::Op1a, rate: Rate { num: 25, den: 1 }, tracks: vec![Track::Picture(pic)], timecode: None, name: "uc".into(), company: "Pounce".into(), product: "Pounce".into(), version: "0".into(), product_uid: [1; 16], when: (2026, 12, 3, 0, 0, 0), seed: [5; 16], as11: None, wrapping: pn_mxf::Wrapping::Frame, package_id: None, header_only: false, extra: vec![], subs: vec![], interop: false, layout: pn_mxf::Layout::Plain };
        let mut wr = Writer::create(&p, d).unwrap();
        for f in 0..4 {
            wr.frame(&[&frame(f)]).unwrap();
        }
        wr.finish().unwrap();
        let s = open_video(&p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{kind:?}: {e:#}"));
        assert_eq!(s.frame_count(), 4);
        for f in [3usize, 0, 2, 1] {
            let fr = s.get(f as i64).unwrap();
            let shift = 16 - bits;
            let get = |plane: usize, x: usize, y: usize| -> u16 {
                fr.pb.map_read(plane, |d, row| if bits == 8 { d[y * row + x] as u16 } else { u16::from_le_bytes([d[y * row + x * 2], d[y * row + x * 2 + 1]]) >> shift }).unwrap()
            };
            for y in 0..h {
                for x in 0..w {
                    let (yk, cb, cr) = if chroma == 422 { (x * 2 + 1, (x / 2) * 4, (x / 2) * 4 + 2) } else { (x * 3, x * 3 + 1, x * 3 + 2) };
                    assert_eq!(get(0, x, y), code(f, y, yk), "{kind:?} frame {f} luma {x},{y}");
                    let cx = if chroma == 422 { x / 2 } else { x };
                    assert_eq!((get(1, cx * 2, y), get(1, cx * 2 + 1, y)), (code(f, y, cb), code(f, y, cr)), "{kind:?} frame {f} colours {x},{y}");
                }
            }
        }
        std::fs::remove_file(&p).unwrap();
    }
}
