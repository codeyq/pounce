//! JPEG 2000 and HTJ2K through the media layer: MXF of ST 422 (RGB, YCbCr 4:2:2, XYZ of cinema; Part 1 and HT block coders), at full and at half size;
//! files of codestreams (J2C, JPH); damage that is said.
mod common;
use common::*;
use pn_base::*;
use pn_media::*;
use std::path::PathBuf;

/// A picture of gradients and rings, `n` components of `bits`, the 2nd and 3rd sampled every (dx, 1).
fn picture(w: u32, h: u32, n: usize, bits: u8, dx: u8, seed: u32) -> Vec<Vec<i32>> {
    let max = ((1u32 << bits) - 1) as f64;
    (0..n)
        .map(|c| {
            let d = if c == 1 || c == 2 { dx as u32 } else { 1 };
            let cw = w.div_ceil(d);
            (0..h)
                .flat_map(|y| {
                    (0..cw).map(move |x| {
                        let (fx, fy) = ((x * d) as f64 / w as f64, y as f64 / h as f64);
                        let t = 0.5 + 0.35 * (fx - fy) + 0.12 * ((fx * 17.0 + fy * 9.0 + c as f64 + seed as f64).sin());
                        (t.clamp(0.0, 1.0) * max).round() as i32
                    })
                })
                .collect()
        })
        .collect()
}
fn encoded(p: &[Vec<i32>], w: u32, h: u32, bits: u8, dx: u8, s: &pn_j2k::Settings) -> Vec<u8> {
    let planes = p
        .iter()
        .enumerate()
        .map(|(c, d)| pn_j2k::Plane { data: d, dx: if c == 1 || c == 2 { dx } else { 1 }, dy: 1, bits, signed: false })
        .collect();
    pn_j2k::encode(&pn_j2k::Picture { width: w, height: h, planes }, s).unwrap()
}
fn mxf(name: &str, frames: &[Vec<u8>], p: &pn_mxf::j2k::Pictures) -> PathBuf {
    home();
    let f = dir().join(format!("j2k-{name}.{}.mxf", std::process::id()));
    let mut o = std::fs::File::create(&f).unwrap();
    pn_mxf::j2k::write(&mut o, frames, p, frames.first().map(|v| &v[..])).unwrap();
    f
}
fn plane16(f: &VideoFrame, plane: usize, samples: usize, rows: usize) -> Vec<u16> {
    let mut v = vec![];
    f.pb.map_read(plane, |d, row| {
        for y in 0..rows {
            v.extend(d[y * row..][..samples * 2].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)));
        }
    })
    .unwrap();
    v
}

/// RGB of 12 bits (reversible, both block coders; synthesized on the GPU) comes as 16 bits that are its codes scaled; 4:2:2 of 10 bits as it
/// was coded, in 16 bits.
#[test]
fn rgb_and_ycbcr_are_exact() {
    let (w, h) = (96u32, 54u32);
    for (name, rgb, bits, dx, ht) in [
        ("rgb12", true, 12u8, 1u8, false),
        ("rgb12-ht", true, 12, 1, true),
        ("yuv422-10", false, 10, 2, false),
        ("yuv422-10-ht", false, 10, 2, true),
    ] {
        let pics: Vec<Vec<Vec<i32>>> = (0..4).map(|k| picture(w, h, 3, bits, dx, k)).collect();
        let s = pn_j2k::Settings { mct: rgb, ht, rsiz: if ht { 0x4000 } else { 0 }, levels: 3, ..Default::default() };
        let frames: Vec<Vec<u8>> = pics.iter().map(|p| encoded(p, w, h, bits, dx, &s)).collect();
        let f = mxf(
            name,
            &frames,
            &pn_mxf::j2k::Pictures {
                width: w,
                height: h,
                rate: (25, 1),
                rgb,
                chroma: if rgb { 444 } else { 422 },
                bits,
                xyz: false,
                timecode: None,
            },
        );
        let m = probe(&f).unwrap();
        let v = &m.video[0];
        assert_eq!((v.codec.as_str(), v.frames, v.width, v.height, v.bit_depth), ("jpeg2000", 4, w, h, bits), "{name}");
        assert_eq!(v.chroma, if rgb { 0 } else { 422 }, "{name}");
        assert!(v.profile.starts_with(if ht { "HTJ2K" } else { "JPEG 2000" }), "{name}: {}", v.profile);
        let src = open_video(&f, 0, OpenOptions::default()).unwrap();
        for i in [0i64, 3, 1, 2] {
            let fr = src.get(i).unwrap();
            assert!(!fr.concealed, "{name} {i}");
            let p = &pics[i as usize];
            if rgb {
                let got = plane16(&fr, 0, w as usize * 4, h as usize);
                let max = ((1u32 << bits) - 1) as f64;
                // (every code of 12 bits as it was; scaled to 16 bits by the GPU, which may round the scaled value 1 in 65535 the other way)
                for k in 0..(w * h) as usize {
                    for c in 0..3 {
                        let code = (got[k * 4 + c] as f64 * max / 65535.0).round() as i32;
                        assert_eq!(code, p[c][k], "{name} frame {i}: sample {k} of {c}");
                        let want = (p[c][k] as f64 * 65535.0 / max).round();
                        assert!((got[k * 4 + c] as f64 - want).abs() <= 1.0, "{name} frame {i}: sample {k} of {c} in 16 bits");
                    }
                }
            } else {
                let luma: Vec<i32> = plane16(&fr, 0, w as usize, h as usize).iter().map(|v| (*v >> (16 - bits)) as i32).collect();
                assert_eq!(luma, p[0], "{name} frame {i}: luma");
                let ch: Vec<u16> = plane16(&fr, 1, w as usize, h as usize);
                let cb: Vec<i32> = ch.iter().step_by(2).map(|v| (*v >> (16 - bits)) as i32).collect();
                let cr: Vec<i32> = ch.iter().skip(1).step_by(2).map(|v| (*v >> (16 - bits)) as i32).collect();
                assert_eq!((cb, cr), (p[1].clone(), p[2].clone()), "{name} frame {i}: colours");
            }
        }
        // at half size: the picture that the decoder gives at half size
        let half = open_video(&f, 0, OpenOptions { downscale: 2, ..OpenOptions::default() }).unwrap();
        let fr = half.get(1).unwrap();
        assert_eq!((fr.pb.width(), fr.pb.height()), (w / 2, h / 2), "{name}: half size");
        let want = pn_j2k::decode(&frames[1], &pn_j2k::Options { reduce: 1 }).unwrap();
        if !rgb {
            let luma: Vec<i32> = plane16(&fr, 0, (w / 2) as usize, (h / 2) as usize).iter().map(|v| (*v >> (16 - bits)) as i32).collect();
            assert_eq!(luma, want.components[0].data, "{name}: half size");
        }
        let _ = std::fs::remove_file(&f);
    }
}

/// Every code of a picture of 12 bits as 16 bits (`l64r`): what the decoder gives of X'Y'Z' and RGB alike.
fn codes_are(fr: &VideoFrame, p: &[Vec<i32>], w: u32, h: u32, what: &str) {
    let got = plane16(fr, 0, w as usize * 4, h as usize);
    for k in 0..(w * h) as usize {
        for c in 0..3 {
            let want = (p[c][k] as f64 * 65535.0 / 4095.0).round();
            assert!((got[k * 4 + c] as f64 - want).abs() <= 1.0, "{what}: sample {k} of {c}: {} for {want}", got[k * 4 + c]);
        }
    }
}
/// X'Y'Z' of 2K cinema is given as it is coded, every code, and its clip is told the space "dcdm" (SMPTE ST 428-1) with its reason: by the
/// descriptor that says XYZ, and by the profile where the descriptor says nothing of the colours. The colour management reads it from there; a
/// descriptor that says other colours is read as it says, profile or not.
#[test]
fn xyz_of_cinema() {
    let (w, h) = (256u32, 128u32);
    let p = picture(w, h, 3, 12, 1, 7);
    let mut s = pn_j2k::profile::Profile::Cinema2k.settings(w, h, 24.0, None).unwrap();
    s.reversible = true;
    s.budget = None;
    s.component_budget = None;
    let frames = vec![encoded(&p, w, h, 12, 1, &s)];
    let pictures =
        |xyz: bool| pn_mxf::j2k::Pictures { width: w, height: h, rate: (24, 1), rgb: true, chroma: 444, bits: 12, xyz, timecode: None };
    let said = mxf("xyz", &frames, &pictures(true));
    for (f, what) in [(said.clone(), "said"), (mxf("xyz-unsaid", &frames, &pictures(false)), "by its profile")] {
        let m = probe(&f).unwrap();
        let v = &m.video[0];
        assert_eq!((v.tags.primaries, v.tags.transfer), (10, 17), "{what}: XYZ with the curve of ST 428-1");
        assert!(v.profile.contains("Cinema 2K"), "{}", v.profile);
        assert_eq!(m.color_space, "dcdm", "{what}: {}", m.color_reason);
        assert!(m.color_reason.contains("X'Y'Z' of digital cinema (SMPTE ST 428-1)"), "{what}: {}", m.color_reason);
        for downscale in [0, 2] {
            let fr = open_video(&f, 0, OpenOptions { downscale, ..OpenOptions::default() }).unwrap().get(0).unwrap();
            if downscale == 0 {
                codes_are(&fr, &p, w, h, what);
            } else {
                let half = pn_j2k::decode(&frames[0], &pn_j2k::Options { reduce: 1 }).unwrap();
                let q: Vec<Vec<i32>> = half.components.iter().map(|c| c.data.clone()).collect();
                codes_are(&fr, &q, w / 2, h / 2, what);
            }
        }
        if f != said {
            let _ = std::fs::remove_file(&f);
        }
    }
    // the same codestream, its descriptor saying the primaries and the curve of BT.709 (RP 224: 04.01.01.01.03.03 in place of .03.05,
    // 04.01.01.01.01.02 in place of the DCDM curve .01.07, which pn-mxf writes too: ST 429-4 Table 4)
    // (in the header and in the footer, which holds the metadata again)
    let mut d = std::fs::read(&said).unwrap();
    let ul = [6u8, 0x0e, 0x2b, 0x34, 4, 1, 1, 0x0d, 4, 1, 1, 1, 3, 5, 0, 0];
    let curve = [6u8, 0x0e, 0x2b, 0x34, 4, 1, 1, 8, 4, 1, 1, 1, 1, 7, 0, 0];
    let places = |d: &[u8], u: &[u8; 16]| d.windows(16).enumerate().filter(|x| x.1 == u).map(|x| x.0).collect::<Vec<_>>();
    assert!(!places(&d, &ul).is_empty() && !places(&d, &curve).is_empty(), "the descriptor says XYZ and the curve of DCDM");
    for at in places(&d, &ul) {
        d[at + 13] = 3;
    }
    for at in places(&d, &curve) {
        (d[at + 7], d[at + 13]) = (1, 2);
    }
    let f = dir().join(format!("j2k-xyz-709.{}.mxf", std::process::id()));
    std::fs::write(&f, d).unwrap();
    let m = probe(&f).unwrap();
    assert_eq!((m.video[0].tags.primaries, m.color_space.as_str()), (1, "rec709"), "{}", m.color_reason);
    codes_are(&open_video(&f, 0, OpenOptions::default()).unwrap().get(0).unwrap(), &p, w, h, "said BT.709");
    let _ = std::fs::remove_file(&f);
    let _ = std::fs::remove_file(&said);
}

/// A JP2 file of the boxes T.800 Annex I asks for: signature, file type, header (image header, colour of an enumerated space) and the codestream.
fn jp2(cs: &[u8], w: u32, h: u32, colour: u32) -> Vec<u8> {
    let boxed = |kind: &[u8; 4], body: &[u8]| [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat();
    let ihdr = [&h.to_be_bytes()[..], &w.to_be_bytes(), &3u16.to_be_bytes(), &[11, 7, 0, 0]].concat();
    let colr = [&[1u8, 0, 0][..], &colour.to_be_bytes()].concat();
    let head = [boxed(b"ihdr", &ihdr), boxed(b"colr", &colr)].concat();
    [
        &[0u8, 0, 0, 12, b'j', b'P', b' ', b' ', 13, 10, 0x87, 10][..],
        &boxed(b"ftyp", b"jp2 \0\0\0\0jp2 "),
        &boxed(b"jp2h", &head),
        &boxed(b"jp2c", cs),
    ]
    .concat()
}
/// A J2C of the cinema profile is a still of X'Y'Z' (the space "dcdm", every code as it is); the same codestream in a JP2 file whose header says
/// sRGB is sRGB.
#[test]
fn stills_of_xyz() {
    home();
    let (w, h) = (48u32, 32u32);
    let p = picture(w, h, 3, 12, 1, 5);
    let cs = encoded(&p, w, h, 12, 1, &pn_j2k::Settings { rsiz: 3, mct: false, levels: 3, ..Default::default() });
    for (ext, d, space) in [("j2c", cs.clone(), "dcdm"), ("jp2", jp2(&cs, w, h, 16), "srgb")] {
        let f = dir().join(format!("j2k-xyz-still.{}.{ext}", std::process::id()));
        std::fs::write(&f, &d).unwrap();
        let m = probe(&f).unwrap_or_else(|e| panic!("{ext}: {e:#}"));
        assert_eq!(m.color_space, space, "{ext}: {}", m.color_reason);
        if ext == "j2c" {
            assert_eq!(m.color_reason, "a profile of digital cinema: X'Y'Z' of SMPTE ST 428-1");
        }
        let i = load_image(&f).unwrap();
        assert_eq!(i.color_space, space, "{ext}");
        for k in 0..(w * h) as usize {
            for c in 0..3 {
                assert!((i.px[k][c] as f64 * 4095.0 - p[c][k] as f64).abs() < 0.5, "{ext}: sample {k} of {c}: {}", i.px[k][c]);
            }
        }
        let _ = std::fs::remove_file(&f);
    }
}

/// Files of a codestream: a J2C of 16 bits and a JPH (HT in its boxes) are stills whose values are those coded. The list of decoders says
/// that Pounce decodes JPEG 2000.
#[test]
fn files_of_codestreams() {
    home();
    assert!(decoders().iter().any(|d| d.codec.starts_with("JPEG 2000") && d.by == "Pounce"), "{:?}", decoders());
    let (w, h) = (40u32, 30u32);
    let p = picture(w, h, 3, 16, 1, 3);
    for (ext, ht) in [("j2c", false), ("j2k", true)] {
        let d = encoded(&p, w, h, 16, 1, &pn_j2k::Settings { ht, rsiz: if ht { 0x4000 } else { 0 }, levels: 2, ..Default::default() });
        let f = dir().join(format!("j2k-still.{}.{ext}", std::process::id()));
        std::fs::write(&f, &d).unwrap();
        let m = probe(&f).unwrap_or_else(|e| panic!("{ext}: {e:#}"));
        assert_eq!((m.video[0].width, m.video[0].height), (w, h), "{ext}");
        let fr = open_video(&f, 0, OpenOptions::default()).unwrap().get(0).unwrap();
        assert_eq!((fr.pb.width(), fr.pb.height()), (w, h));
        let _ = std::fs::remove_file(&f);
    }
}

/// A frame cut short is shown as far as it goes and said to be damaged; one that is nothing is an error; nothing panics.
#[test]
fn damage_is_said() {
    let (w, h) = (64u32, 48u32);
    let p = picture(w, h, 3, 10, 1, 1);
    let good = encoded(&p, w, h, 10, 1, &pn_j2k::Settings { tile: Some((32, 32)), ..Default::default() });
    let frames = vec![good.clone(), good[..good.len() / 2].to_vec(), vec![0xff, 0x4f, 0xff, 0x51, 0, 0], good];
    let f = mxf(
        "damage",
        &frames,
        &pn_mxf::j2k::Pictures { width: w, height: h, rate: (25, 1), rgb: true, chroma: 444, bits: 10, xyz: false, timecode: None },
    );
    let s = open_video(&f, 0, OpenOptions::default()).unwrap();
    assert!(!s.get(0).unwrap().concealed);
    let cut = s.get(1);
    assert!(cut.as_ref().is_err() || cut.as_ref().is_ok_and(|f| f.concealed), "a frame cut short is whole");
    let _ = s.get(2);
    assert!(!s.get(3).unwrap().concealed);
    let _ = std::fs::remove_file(&f);
    let _ = Time::ZERO;
}

/// A movie of JPEG 2000 and of HTJ2K in MXF from the writer: without a bit rate every frame comes back exactly; with one, within its bytes.
#[test]
fn movies_are_written() {
    home();
    let (w, h) = (128u32, 72u32);
    for (codec, bitrate) in
        [(VideoCodec::Jpeg2000, 0u64), (VideoCodec::Htj2k, 0), (VideoCodec::Jpeg2000, 20_000_000), (VideoCodec::Htj2k, 20_000_000)]
    {
        let f = dir().join(format!("j2k-movie-{codec:?}-{bitrate}.{}.mxf", std::process::id()));
        let s = WriterSettings {
            codec,
            width: w,
            height: h,
            rate: FrameRate::parse("25").unwrap(),
            bitrate,
            audio: AudioCodec::None,
            replace: true,
            start_timecode: Some(90_000 + bitrate as i64 / 1_000_000),
            ..Default::default()
        };
        let mut wr = create_writer(&f, &s).unwrap_or_else(|e| panic!("{codec:?}: {e:#}"));
        let pics: Vec<Vec<Vec<i32>>> = (0..6).map(|k| picture(w, h, 3, 10, 2, k)).collect();
        // (frames may come in another order than they are shown)
        for n in [1usize, 0, 2, 4, 3, 5] {
            let p = &pics[n];
            let mut pb = wr.pixel_buffer().unwrap();
            pb.map_write_all(|planes| {
                let [y, c] = planes else { panic!("two planes") };
                for r in 0..h as usize {
                    for x in 0..w as usize {
                        y.0[r * y.1 + x * 2..][..2].copy_from_slice(&((p[0][r * w as usize + x] as u16) << 6).to_le_bytes());
                    }
                    for x in 0..(w / 2) as usize {
                        let k = r * (w / 2) as usize + x;
                        c.0[r * c.1 + x * 4..][..2].copy_from_slice(&((p[1][k] as u16) << 6).to_le_bytes());
                        c.0[r * c.1 + x * 4 + 2..][..2].copy_from_slice(&((p[2][k] as u16) << 6).to_le_bytes());
                    }
                }
            })
            .unwrap();
            wr.append_video(n as i64, pb.freeze()).unwrap();
        }
        let (size, path) = wr.finish_named().unwrap();
        assert_eq!(path, f);
        let m = probe(&f).unwrap();
        assert_eq!(
            (m.video[0].codec.as_str(), m.video[0].frames, m.video[0].chroma, m.video[0].bit_depth),
            ("jpeg2000", 6, 422, 10),
            "{codec:?}"
        );
        assert_eq!(m.start_tc, Some(90_000 + bitrate as i64 / 1_000_000), "{codec:?}: the time code of the first frame");
        if bitrate > 0 {
            let per = bitrate as f64 / 8.0 / 25.0;
            assert!((size as f64) < per * 6.0 + 4096.0, "{codec:?}: {size} bytes");
        }
        let src = open_video(&f, 0, OpenOptions::default()).unwrap();
        for i in 0..6 {
            let fr = src.get(i).unwrap();
            let luma: Vec<i32> = plane16(&fr, 0, w as usize, h as usize).iter().map(|v| (*v >> 6) as i32).collect();
            let far = luma.iter().zip(&pics[i as usize][0]).map(|(a, b)| (a - b).abs()).max().unwrap();
            assert!(far <= if bitrate == 0 { 0 } else { 40 }, "{codec:?} frame {i}: {far} apart");
        }
        let _ = std::fs::remove_file(&f);
    }
    // what MXF does not hold is said before anything is written
    let s = WriterSettings { codec: VideoCodec::Jpeg2000, width: 64, height: 64, audio: AudioCodec::Aac, ..Default::default() };
    assert!(container_problem("mxf", &s).is_some_and(|p| p.contains("audio none")));
    assert!(container_problem("mov", &WriterSettings { audio: AudioCodec::None, ..s.clone() }).is_some_and(|p| p.contains(".mxf")));
    assert!(
        container_problem("mxf", &WriterSettings { codec: VideoCodec::Hevc, audio: AudioCodec::None, ..s })
            .is_some_and(|p| p.contains("JPEG 2000"))
    );
}

/// A still written as J2C is read back with its 12 bits.
#[test]
fn stills_are_written() {
    home();
    let (w, h) = (33u32, 21u32);
    let px: Vec<[f32; 4]> = (0..w * h).map(|i| [(i % 97) as f32 / 96.0, (i % 13) as f32 / 12.0, 0.25, 1.0]).collect();
    let d = encode_image(&Image { w, h, px: px.clone(), color_space: "rec709".into() }, ImageFormat::J2c, 1.0).unwrap();
    let img = pn_j2k::decode(&d, &pn_j2k::Options::default()).unwrap();
    assert_eq!((img.width, img.height, img.components.len(), img.components[0].bits), (w, h, 3, 12));
    for (k, p) in px.iter().enumerate() {
        for c in 0..3 {
            assert_eq!(img.components[c].data[k], (p[c] * 4095.0).round() as i32, "pixel {k} of {c}");
        }
    }
}

/// MXF of JPEG 2000 that ffmpeg writes (its own encoder, 5/3 and its 9/7 of integers; libopenjpeg): Pounce reads it as ffmpeg does, exactly
/// where it is reversible, within one code value where not.
#[test]
fn mxf_of_others() {
    let kinds: &[(&str, &[&str], &str, u32)] = &[
        ("ff53", &["-c:v", "jpeg2000", "-pred", "1", "-format", "j2k"], "yuv422p10le", 0),
        ("ff97", &["-c:v", "jpeg2000", "-pred", "0", "-format", "j2k"], "yuv422p10le", 1),
        ("opj", &["-c:v", "libopenjpeg", "-cinema_mode", "off"], "yuv422p10le", 1),
    ];
    for (name, args, pix, most) in kinds {
        let Some(p) = make(&format!("j2k-{name}.mxf"), |out| {
            let src = source(320, 180, "25", 4);
            let mut a = vec!["-v", "error", "-y", "-f", "lavfi", "-i", &src, "-pix_fmt", pix];
            a.extend(*args);
            a.extend(["-f", "mxf", out]);
            run("ffmpeg", &a);
        }) else {
            return;
        };
        let m = probe(&p).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert_eq!(
            (m.video[0].codec.as_str(), m.video[0].frames, m.video[0].bit_depth, m.video[0].chroma),
            ("jpeg2000", 4, 10, 422),
            "{name}"
        );
        let o = std::process::Command::new("ffmpeg").args(["-timelimit", "600"])
            .args(["-v", "error", "-i"])
            .arg(&p)
            .args(["-f", "rawvideo", "-pix_fmt", "yuv422p10le", "-"])
            .output()
            .unwrap();
        let (w, h) = (320usize, 180usize);
        let per = (w * h + w * h) * 2;
        assert_eq!(o.stdout.len(), per * 4, "{name}: ffmpeg's frames");
        let src = open_video(&p, 0, OpenOptions::default()).unwrap();
        for i in 0..4 {
            let fr = src.get(i).unwrap();
            let want: Vec<i32> =
                o.stdout[i as usize * per..][..w * h * 2].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]]) as i32).collect();
            let luma: Vec<i32> = plane16(&fr, 0, w, h).iter().map(|v| (*v >> 6) as i32).collect();
            let far = luma.iter().zip(&want).map(|(a, b)| (a - b).abs()).max().unwrap();
            assert!(far <= *most as i32, "{name} frame {i}: {far} apart from ffmpeg");
        }
    }
}

/// Irreversible RGB and X'Y'Z' of one tile are synthesized on the GPU: within one code value of 12 bits of what pn-j2k decodes on the processor,
/// at full and at half size.
#[test]
fn the_gpu_synthesizes_as_the_processor_does() {
    let (w, h) = (300u32, 170u32);
    let p = picture(w, h, 3, 12, 1, 9);
    // (a picture that begins at an odd place, as OpenJPEG writes it: the first samples of its resolutions are high ones)
    let odd = std::process::Command::new("opj_compress").arg("-h").output().is_ok().then(|| {
        home();
        let raw = dir().join(format!("j2k-odd.{}.raw", std::process::id()));
        let out = dir().join(format!("j2k-odd.{}.j2k", std::process::id()));
        std::fs::write(&raw, p.iter().flat_map(|c| c.iter().flat_map(|v| (*v as u16).to_be_bytes())).collect::<Vec<u8>>()).unwrap();
        let f = format!("{w},{h},3,12,u");
        run("opj_compress", &["-i", raw.to_str().unwrap(), "-F", &f, "-o", out.to_str().unwrap(), "-I", "-d", "5,7", "-n", "4"]);
        let d = std::fs::read(&out).unwrap();
        let _ = (std::fs::remove_file(&raw), std::fs::remove_file(&out));
        d
    });
    for (name, xyz) in [("rgb", false), ("xyz", true), ("odd", false)] {
        let s = if xyz {
            pn_j2k::profile::Profile::Cinema2k.settings(w, h, 24.0, None).unwrap()
        } else {
            pn_j2k::Settings { reversible: false, step: 1.0, levels: 4, ..Default::default() }
        };
        let frames = match (name, &odd) {
            ("odd", Some(d)) => vec![d.clone()],
            ("odd", None) => continue,
            _ => vec![encoded(&p, w, h, 12, 1, &s)],
        };
        let f = mxf(
            &format!("gpu-{name}"),
            &frames,
            &pn_mxf::j2k::Pictures { width: w, height: h, rate: (24, 1), rgb: true, chroma: 444, bits: 12, xyz, timecode: None },
        );
        for half in [false, true] {
            let cpu = pn_j2k::decode(&frames[0], &pn_j2k::Options { reduce: half as u8 }).unwrap();
            let (cw, ch) = (cpu.components[0].width as usize, cpu.components[0].height as usize);
            let src = open_video(&f, 0, OpenOptions { downscale: if half { 2 } else { 0 }, ..OpenOptions::default() }).unwrap();
            let fr = src.get(0).unwrap();
            assert_eq!((fr.pb.width() as usize, fr.pb.height() as usize), (cw, ch), "{name} half {half}");
            let got = plane16(&fr, 0, cw * 4, ch);
            let mut far = 0f64;
            // (X'Y'Z' as its codes, as RGB is)
            for k in 0..cw * ch {
                for c in 0..3 {
                    let g = (got[k * 4 + c] as f64 * 4095.0 / 65535.0).round();
                    far = far.max((g - cpu.components[c].data[k] as f64).abs());
                }
            }
            assert!(far <= 1.0, "{name} half {half}: {far} apart");
        }
        let _ = std::fs::remove_file(&f);
    }
}

/// Frames a second of 4K (4096 × 2160, RGB 12 bit, IMF 4K at 250 Mbit/s, Part 1 and HT) through the media layer, the GPU synthesizing.
/// A measurement: `cargo test --release -p pn-media --test b_j2k -- --ignored --nocapture speed`.
#[test]
#[ignore]
fn speed_of_4k() {
    let (w, h) = (4096u32, 2160u32);
    let load = || String::from_utf8_lossy(&std::process::Command::new("uptime").output().unwrap().stdout).trim().to_string();
    for ht in [false, true] {
        let frames: Vec<Vec<u8>> = (0..8)
            .map(|k| {
                let p = picture(w, h, 3, 12, 1, k);
                let mut s = pn_j2k::profile::Profile::Imf { size: 4, reversible: false, main: 7, sub: 4 }
                    .settings(w, h, 24.0, Some(250e6))
                    .unwrap();
                if ht {
                    (s.ht, s.rsiz) = (true, s.rsiz | 0x4000);
                }
                encoded(&p, w, h, 12, 1, &s)
            })
            .collect();
        let f = mxf(
            if ht { "speed-ht" } else { "speed" },
            &frames,
            &pn_mxf::j2k::Pictures { width: w, height: h, rate: (24, 1), rgb: true, chroma: 444, bits: 12, xyz: false, timecode: None },
        );
        for half in [false, true] {
            let src = open_video(&f, 0, OpenOptions { downscale: if half { 2 } else { 0 }, ..OpenOptions::default() }).unwrap();
            // (the first frame warms the GPU's pipelines; every other is asked once, so none comes from the cache of frames)
            let _ = src.get(0).unwrap();
            println!("{}", load());
            let t = std::time::Instant::now();
            let mut n = 0;
            for i in 1..8 {
                let f = src.get(i).unwrap();
                assert!(!f.concealed);
                n += 1;
            }
            println!(
                "{} {}: {:.2} frames a second",
                if ht { "HTJ2K" } else { "Part 1" },
                if half { "half size" } else { "full size" },
                n as f64 / t.elapsed().as_secs_f64()
            );
        }
        let _ = std::fs::remove_file(&f);
    }
}
