//! Beside what judge 24 found: the transparency of FFV1 in every form, frames of VC-3 that say another size than their track, stills that say more pixels than
//! they have bytes, JPEG 2000 in MXF of full range.
mod common;
use common::*;
use pn_media::*;
use std::time::{Duration, Instant};

/// The planes of a picture as another program has them: luma, Cb, Cr, alpha of 4:4:4 and 16 bits ('s4as'), or RGBA.
fn plane(f: &VideoFrame, k: usize, each: usize, at: usize, w: usize, h: usize) -> Vec<u32> {
    f.pb.map_read(k, |d, row| (0..h).flat_map(|y| (0..w).map(move |x| (y, x))).map(|(y, x)| u16::from_le_bytes([d[y * row + x * each * 2 + at * 2], d[y * row + x * each * 2 + at * 2 + 1]]) as u32).collect())
        .unwrap()
}
/// Every form of FFV1 that has transparency: each sample of it, and of the colours where they lie, is what went in.
#[test]
fn transparency_of_ffv1_is_what_it_was() {
    let (w, h) = (64usize, 48usize);
    let src = "testsrc2=size=64x48:rate=25:duration=0.12";
    for (fmt, bits, cut) in [("yuva420p", 8u32, (2usize, 2usize)), ("yuva422p10le", 10, (2, 1)), ("yuva444p16le", 16, (1, 1)), ("bgra", 8, (1, 1)), ("gbrap12le", 12, (1, 1))] {
        let lavfi = format!("{src},format={fmt},geq={}", if fmt.starts_with('y') { "lum='lum(X,Y)':cb='cb(X,Y)':cr='cr(X,Y)':a='mod(X*3+Y*5,200)'" } else { "r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='mod(X*3+Y*5,200)'" });
        let Some(p) = make(&format!("mend29-{fmt}.mkv"), |o| drop(run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", &lavfi, "-pix_fmt", fmt, "-c:v", "ffv1", o]))) else {
            return pn_base::skips::missing("ffmpeg");
        };
        let v = probe(&p).unwrap().video.remove(0);
        assert!(v.alpha, "{fmt}: its information");
        // (as planes: Y, Cb, Cr, A, or G, B, R, A)
        let planar = if fmt == "bgra" { "gbrap" } else { fmt };
        let raw = run("ffmpeg", &["-v", "error", "-i", p.to_str().unwrap(), "-frames:v", "1", "-pix_fmt", planar, "-f", "rawvideo", "-"]);
        let raw: Vec<u32> = if bits == 8 { raw.iter().map(|b| *b as u32).collect() } else { raw.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b) as u32).collect() };
        let f = open_video(&p, 0, OpenOptions::default()).unwrap().get(0).unwrap();
        assert!(!f.color.premultiplied, "{fmt}");
        let max = (1u32 << bits) - 1;
        let whole = |v: u32| (v * 65535 + max / 2) / max;
        let (n, cw, ch) = (w * h, w / cut.0, h / cut.1);
        let (first, a) = (&raw[..n], &raw[n + 2 * cw * ch..][..n]);
        if fmt.starts_with('y') {
            assert!(matches!(f.layout, Layout::BiPlanarAlpha { .. }), "{fmt}: {:?}", f.layout);
            assert!(plane(&f, 2, 1, 0, w, h).iter().zip(a).all(|(x, v)| *x == whole(*v)), "{fmt}: transparency");
            assert!(plane(&f, 0, 1, 0, w, h).iter().zip(first).all(|(x, v)| *x == *v << (16 - bits)), "{fmt}: luma");
            // (colours that are cut lie over every second sample; with whole lines each is itself there)
            if cut.1 == 1 {
                let cb = plane(&f, 1, 2, 0, w, h);
                assert!((0..ch * cw).all(|i| cb[i / cw * w + i % cw * cut.0] == raw[n + i] << (16 - bits)), "{fmt}: colours");
            }
        } else if bits == 8 {
            let got: Vec<u8> = f.pb.map_read(0, |d, row| (0..h).flat_map(|y| d[y * row..][..w * 4].to_vec()).collect()).unwrap();
            assert!((0..n).all(|i| got[i * 4..][..4] == [raw[n + i] as u8, raw[i] as u8, raw[2 * n + i] as u8, a[i] as u8]), "{fmt}");
        } else {
            for (at, k) in [(0usize, 2usize), (1, 0), (2, 1), (3, 3)] {
                assert!(plane(&f, 0, 4, at, w, h).iter().zip(&raw[k * n..]).all(|(x, v)| *x == whole(*v)), "{fmt}: {at}");
            }
        }
    }
}
/// A frame of VC-3 whose header says 8192 × 8192 in a track of 256 × 144 is damage; the others are shown.
#[test]
fn a_frame_of_vc3_of_another_size_is_damage() {
    home();
    let p = dir().join(format!("mend29-size.{}.mxf", std::process::id()));
    let s = WriterSettings { codec: VideoCodec::DnxhrSq, width: 256, height: 144, rate: pn_base::FrameRate::new(25, 1), audio: AudioCodec::None, replace: true, ..Default::default() };
    let mut w = create_writer(&p, &s).unwrap();
    for n in 0..3 {
        let pb = w.pixel_buffer().unwrap().freeze();
        w.append_video(n, pb).unwrap();
    }
    w.finish().unwrap();
    let at = pn_demux::open(&p).unwrap().nth(pn_demux::Kind::Video, 0).unwrap().samples[1].offset as usize;
    let mut b = std::fs::read(&p).unwrap();
    // (lines and samples of a line: SMPTE ST 2019-1 7.2.3, bytes 18h to 1Bh)
    assert_eq!(b[at + 0x18..][..4], [0, 144, 1, 0]);
    b[at + 0x18..][..4].copy_from_slice(&[0x20, 0, 0x20, 0]);
    std::fs::write(&p, &b).unwrap();
    let v = open_video(&p, 0, OpenOptions::default()).unwrap();
    let got: Vec<_> = (0..3).map(|i| v.get(i).map(|f| (f.pb.width(), f.pb.height(), f.concealed)).map_err(|e| format!("{e:#}"))).collect();
    std::fs::remove_file(&p).unwrap();
    assert_eq!((&got[0], &got[2]), (&Ok((256, 144, false)), &Ok((256, 144, false))), "{got:?}");
    assert!(got[1].as_ref().is_err_and(|e| e.contains("8192")) || got[1].as_ref().is_ok_and(|f| *f == (256, 144, true)), "{got:?}");
}
/// A codestream of a hundred bytes that says 120,000 × 120,000 is no still, and is said at once.
#[test]
fn a_still_is_not_larger_than_there_are() {
    home();
    let d = vec![500i32; 64 * 64];
    let pic = pn_j2k::Picture { width: 64, height: 64, planes: (0..3).map(|_| pn_j2k::Plane { data: &d, dx: 1, dy: 1, bits: 10, signed: false }).collect() };
    let mut b = pn_j2k::encode(&pic, &pn_j2k::Settings { levels: 2, ..Default::default() }).unwrap();
    for (w, h) in [(120_000u32, 120_000u32), (30_000, 30_000)] {
        for (i, v) in [w, h, 0, 0, w, h].iter().enumerate() {
            b[8 + 4 * i..][..4].copy_from_slice(&v.to_be_bytes());
        }
        let p = dir().join(format!("mend29-{w}.{}.j2c", std::process::id()));
        std::fs::write(&p, &b).unwrap();
        let t = Instant::now();
        let r = load_image(&p);
        std::fs::remove_file(&p).unwrap();
        assert!(r.is_err() && t.elapsed() < Duration::from_secs(5), "{w}: {:?}", t.elapsed());
    }
}
/// JPEG 2000 in MXF of full range says it, and its pixels keep their shape.
#[test]
fn full_range_and_the_shape_of_pixels_come_back() {
    home();
    for bits in [8u8, 10, 16] {
        let p = dir().join(format!("mend29-full{bits}.{}.mxf", std::process::id()));
        let s = WriterSettings { codec: VideoCodec::Jpeg2000, j2k_bits: bits, width: 144, height: 90, rate: pn_base::FrameRate::new(25, 1), audio: AudioCodec::None, full_range: true, par: (4, 3), replace: true, ..Default::default() };
        let mut w = create_writer(&p, &s).unwrap();
        let pb = w.pixel_buffer().unwrap().freeze();
        w.append_video(0, pb).unwrap();
        w.finish().unwrap();
        let v = probe(&p).unwrap().video.remove(0);
        std::fs::remove_file(&p).unwrap();
        assert!(v.tags.full_range && (v.par - 4.0 / 3.0).abs() < 1e-3 && v.bit_depth == bits, "{bits}: {:?} {} {}", v.tags, v.par, v.bit_depth);
    }
}
/// A codestream has no place for its colour space: Pounce writes it into a comment, and knows it again; every depth that is written is what comes back.
#[test]
fn a_codestream_is_known_again() {
    home();
    let px: Vec<[f32; 4]> = (0..64 * 48).map(|i| [(i % 256) as f32 / 255.0, (i / 64) as f32 / 47.0, 0.25, 1.0]).collect();
    for (bits, space) in [(8u8, "srgb"), (10, "display-p3"), (12, "pq"), (16, "rec2020")] {
        let img = Image { w: 64, h: 48, px: px.clone(), color_space: space.into() };
        let p = dir().join(format!("mend29-{bits}.{}.j2c", std::process::id()));
        std::fs::write(&p, encode_j2c(&img, false, bits).unwrap()).unwrap();
        let (i, back) = (probe(&p).unwrap(), load_image(&p).unwrap());
        std::fs::remove_file(&p).unwrap();
        assert_eq!((i.color_space.as_str(), back.color_space.as_str(), i.video[0].bit_depth), (space, space, bits));
        let max = ((1u32 << bits) - 1) as f32;
        assert!(px.iter().zip(&back.px).all(|(a, b)| (0..3).all(|c| ((a[c] * max).round() - b[c] * max).abs() < 0.1)), "{bits} bits");
    }
    assert!(encode_j2c(&Image { w: 64, h: 48, px, color_space: "srgb".into() }, false, 9).is_err());
}
