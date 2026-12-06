//! What the end-to-end suite found of colours (b-e2e).
//!
//! Levels of pictures in buffers of 16 bits (color.levels_override). A decoder of video range lays the codes of its stream at the top of 16 bits,
//! whatever their depth: read as video range that is exact at any depth. Read as full range because somebody said so, they are codes of the
//! stream's depth, 0 to 2^n - 1 (ITU-R BT.709-6 item 3.4 and BT.2100-3 table 9: full range spans 0 to 2^n - 1), not 0 to 65,535. A decoder that
//! knows its stream to be of full range lays the largest code at the largest of 16 bits (DNxUncompressed, `dnxuc`): that stays as it was.
//!
//! The white of a camera adapted to that of ACES (color.exposure): once, by its maker's way, with nodes in a working space between or without.
use pn_base::*;
use pn_gpu::*;
use pn_media::*;
use pn_model::schemas;
use pn_model::*;
use pn_render::*;
use std::sync::Arc;

/// Greys of these codes (16 bits each, as the buffer holds them), 8 × 8 pixels each in one row, Cb and Cr in the middle; 'sv44'.
fn frame(codes: &[u16], full: bool) -> FrameRef {
    let (w, h) = (128usize, 8usize);
    let mut pb = PixelBuffer::new(w as u32, h as u32, fourcc(b"sv44")).unwrap();
    let at = |x: usize| *codes.get(x / 8).unwrap_or(&0);
    for plane in 0..2 {
        pb.map_write(plane, |d, bpr| {
            for y in 0..h {
                for x in 0..w {
                    match plane {
                        0 => d[y * bpr + x * 2..][..2].copy_from_slice(&at(x).to_le_bytes()),
                        _ => {
                            d[y * bpr + x * 4..][..2].copy_from_slice(&32768u16.to_le_bytes());
                            d[y * bpr + x * 4 + 2..][..2].copy_from_slice(&32768u16.to_le_bytes())
                        }
                    }
                }
            }
        })
        .unwrap()
    }
    let pb = pb.freeze();
    let planes = (0..2).map(|i| pb.texture(i, PixelBuffer::plane_format(pb.format(), i).unwrap()).unwrap()).collect();
    Arc::new(VideoFrame {
        pb,
        index: 0,
        pts: Time::ZERO,
        dur: Time::SECOND,
        crop: [0.0, 0.0, w as f32, h as f32],
        layout: Layout::BiPlanar { chroma_w: 1, chroma_h: 1, bits: 16 },
        color: FrameColor { matrix: 1, full_range: full, ..Default::default() },
        planes,
        concealed: false,
    })
}
/// The greys as the renderer reads them (R' of each patch, 32-bit floats). `depth`: of the stream; `full`: what the decoder says; `said`: what
/// somebody said of the recording.
fn read(codes: &[u16], depth: u8, full: bool, said: Option<bool>) -> Vec<f64> {
    let mut p = Project::default();
    (p.color.working, p.color.output, p.color.drt) = ("rec709".into(), "rec709".into(), "none".into());
    let video = VideoStream {
        width: 128,
        height: 8,
        coded_w: 128,
        coded_h: 8,
        par: 1.0,
        rate: FrameRate::new(60, 1),
        frames: 600,
        duration: Time::SECOND * 10,
        bit_depth: depth,
        chroma: 444,
        ..Default::default()
    };
    let info =
        MediaInfo { video: vec![video], duration: Time::SECOND * 10, color_space: "rec709".into(), range_hint: -1, ..Default::default() };
    let media = p.add_media(MediaItem { name: "m".into(), path: "/synthetic".into(), info, range_override: said, ..Default::default() });
    let clip = Clip { id: p.new_id(), media, dur: Time::SECOND, ..Default::default() };
    let track = Track { id: p.new_id(), clips: vec![Arc::new(clip)], ..Default::default() };
    let sid =
        p.add_sequence(Sequence { width: 128, height: 8, rate: FrameRate::new(60, 1), video: vec![Arc::new(track)], ..Default::default() });
    let p = Arc::new(p);
    let opts = RenderOpts { quality: Quality::High, exact: true, ..RenderOpts::new(128, 8) };
    let plan = Plan::build(&p, p.seq(sid).unwrap(), Time::ZERO, &opts);
    let (f, q) = (frame(codes, full), &gpu().main);
    let target = q.texture(128, 8, fmt::RGBA32F);
    let mut cmd = q.cmd("levels");
    let info = Renderer::global().render(&mut cmd, &plan, &move |_: &Need| Some(f.clone()), &target, q).unwrap();
    cmd.commit().wait().unwrap();
    assert!(info.complete && info.warnings.is_empty(), "{:?}", info.warnings);
    let img = read_image(q, &target, "rec709").unwrap();
    (0..codes.len()).map(|k| img.px[4 * 128 + k * 8 + 4][0] as f64).collect()
}
#[test]
fn full_range_is_of_the_codes_of_the_stream() {
    for n in [10u32, 12] {
        let (top, s) = (((1u32 << n) - 1) as f64, (1u32 << (n - 8)) as f64);
        let codes: Vec<u32> = [0.0, 16.0, 64.0, 128.0, 200.0, 235.0, 255.0].iter().map(|v| (v * s) as u32).chain([(1 << n) - 1]).collect();
        let held: Vec<u16> = codes.iter().map(|c| (c << (16 - n)) as u16).collect();
        // somebody says full range of a recording whose decoder says video range: codes of n bits
        let got = read(&held, n as u8, false, Some(true));
        for (g, c) in got.iter().zip(&codes) {
            assert!((g - *c as f64 / top).abs() < 1e-5, "{n} bits, code {c} read as full range: {g}, want {}", *c as f64 / top);
        }
        // video range, as the decoder says and as somebody says
        for said in [None, Some(false)] {
            let got = read(&held, n as u8, false, said);
            for (g, c) in got.iter().zip(&codes) {
                let want = (*c as f64 - 16.0 * s) / (219.0 * s);
                assert!((g - want).abs() < 1e-5, "{n} bits, code {c} read as video range ({said:?}): {g}, want {want}");
            }
        }
    }
    // a decoder of full range lays the largest code of its stream at the largest of 16 bits (DNxUncompressed): the codes of 16 bits, as before
    let codes = [0u16, 4096, 32768, 60160, 65535];
    for said in [None, Some(true)] {
        let got = read(&codes, 10, true, said);
        for (g, c) in got.iter().zip(&codes) {
            assert!(
                (g - *c as f64 / 65535.0).abs() < 1e-5,
                "full range of the decoder, code {c} ({said:?}): {g}, want {}",
                *c as f64 / 65535.0
            );
        }
    }
}
/// Colours of a camera through one clip into an output of ACES (color.exposure of the end-to-end suite): `exposure` stops on its node, None: no grade.
fn camera_into_aces(exposure: Option<f32>) -> Vec<[f64; 3]> {
    // Y'CbCr of 10 bits, video range: grey, and colours that lie far out (the patches of the suite are made of such codes)
    let codes: [[u32; 3]; 5] = [[502, 512, 512], [620, 380, 700], [700, 300, 300], [400, 800, 450], [450, 560, 600]];
    let (w, h) = (128usize, 8usize);
    let mut pb = PixelBuffer::new(w as u32, h as u32, fourcc(b"x444")).unwrap();
    let at = |x: usize| codes.get(x / 8).copied().unwrap_or([64, 512, 512]).map(|v| (v << 6) as u16);
    for plane in 0..2 {
        pb.map_write(plane, |d, bpr| {
            for y in 0..h {
                for x in 0..w {
                    let c = at(x);
                    match plane {
                        0 => d[y * bpr + x * 2..][..2].copy_from_slice(&c[0].to_le_bytes()),
                        _ => {
                            d[y * bpr + x * 4..][..2].copy_from_slice(&c[1].to_le_bytes());
                            d[y * bpr + x * 4 + 2..][..2].copy_from_slice(&c[2].to_le_bytes())
                        }
                    }
                }
            }
        })
        .unwrap()
    }
    let pb = pb.freeze();
    let planes = (0..2).map(|i| pb.texture(i, PixelBuffer::plane_format(pb.format(), i).unwrap()).unwrap()).collect();
    let f: FrameRef = Arc::new(VideoFrame {
        pb,
        index: 0,
        pts: Time::ZERO,
        dur: Time::SECOND,
        crop: [0.0, 0.0, w as f32, h as f32],
        layout: Layout::BiPlanar { chroma_w: 1, chroma_h: 1, bits: 10 },
        color: FrameColor { matrix: 1, full_range: false, ..Default::default() },
        planes,
        concealed: false,
    });
    let mut p = Project::default();
    // the working space as it comes (DaVinci Wide Gamut, white of D65), the output of ACES (its white near D60)
    (p.color.output, p.color.drt) = ("acescg".into(), "none".into());
    let video = VideoStream {
        width: 128,
        height: 8,
        coded_w: 128,
        coded_h: 8,
        par: 1.0,
        rate: FrameRate::new(60, 1),
        frames: 600,
        duration: Time::SECOND * 10,
        bit_depth: 10,
        chroma: 444,
        ..Default::default()
    };
    let info = MediaInfo {
        video: vec![video],
        duration: Time::SECOND * 10,
        color_space: "slog3-sgamut3cine".into(),
        range_hint: 0,
        ..Default::default()
    };
    let media = p.add_media(MediaItem { name: "m".into(), path: "/synthetic".into(), info, ..Default::default() });
    let grade = exposure.map(|e| {
        let mut g = pn_model::edit::default_grade(&mut p);
        g.nodes[0].params.set_f(schemas::node(), "exposure", e).unwrap();
        Arc::new(g)
    });
    let clip = Clip { id: p.new_id(), media, dur: Time::SECOND, grade, ..Default::default() };
    let track = Track { id: p.new_id(), clips: vec![Arc::new(clip)], ..Default::default() };
    let sid =
        p.add_sequence(Sequence { width: 128, height: 8, rate: FrameRate::new(60, 1), video: vec![Arc::new(track)], ..Default::default() });
    let p = Arc::new(p);
    let opts = RenderOpts { quality: Quality::High, exact: true, ..RenderOpts::new(128, 8) };
    let plan = Plan::build(&p, p.seq(sid).unwrap(), Time::ZERO, &opts);
    let q = &gpu().main;
    let target = q.texture(128, 8, fmt::RGBA32F);
    let mut cmd = q.cmd("camera");
    let info = Renderer::global().render(&mut cmd, &plan, &move |_: &Need| Some(f.clone()), &target, q).unwrap();
    cmd.commit().wait().unwrap();
    assert!(info.complete && info.warnings.is_empty(), "{:?}", info.warnings);
    let img = read_image(q, &target, "acescg").unwrap();
    (0..codes.len()).map(|k| img.px[4 * 128 + k * 8 + 4]).map(|p| [0, 1, 2].map(|c| p[c] as f64)).collect()
}
/// A node that only changes the exposure changes the light by its stops and nothing else, also where the white of the recording is adapted to that of
/// the output (a camera to ACES: CAT02, its maker's way) and the nodes lie in a working space between whose own way is another (Bradford).
#[test]
fn a_node_of_exposure_is_light_and_nothing_else() {
    let plain = camera_into_aces(None);
    for e in [-1.0f32, 0.0, 1.0] {
        let graded = camera_into_aces(Some(e));
        for (k, (g, p)) in graded.iter().zip(&plain).enumerate() {
            let want = p.map(|v| v * 2f64.powf(e as f64));
            assert!(
                (0..3).all(|c| (g[c] - want[c]).abs() <= 2e-4 * want[c].abs().max(0.05)),
                "{e} stops, colour {k}: {g:.5?}, want {want:.5?}"
            );
        }
    }
}
