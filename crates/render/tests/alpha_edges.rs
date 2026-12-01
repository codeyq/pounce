//! Edges of pictures with an alpha channel, straight and premultiplied: every pixel is the composite that arithmetic says, whatever the channel is
//! stored in, whatever was chosen about it, at any size, in SDR and HDR. Where the two are confused, the fringe is there.
mod common;
use common::*;
use pn_base::*;
use pn_gpu::*;
use pn_media::{FrameColor, FrameRef, Layout, VideoFrame};
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const R: FrameRate = FrameRate::new(24, 1);
const N: u32 = 96;
fn f(n: i64) -> Time {
    R.from_frame(n)
}
/// Alpha along x, in pixels of the picture: nothing, a ramp of 64, everything.
fn ramp(x: f32) -> f32 {
    ((x - 16.0) / 64.0).clamp(0.0, 1.0)
}
/// How the picture is kept.
#[derive(Copy, Clone, Debug, PartialEq)]
enum Kept {
    /// PNG, TIFF, EXR.
    Rgba,
    /// ProRes 4444, HEVC with alpha.
    Yuva,
}
/// A colour with the ramp as its alpha; where nothing is, straight pictures have something else that must never show.
fn picture(kept: Kept, pre: bool, c: [f32; 3]) -> FrameRef {
    let px = move |x: i32| {
        let a = ramp(x as f32 + 0.5);
        let k = match (pre, a > 0.0) {
            (true, _) => c.map(|v| v * a),
            (false, true) => c,
            (false, false) => [1.0, 0.0, 1.0],
        };
        [k[0], k[1], k[2], a]
    };
    let pic = Pic::from_fn(N as usize, N as usize, |_, _, x, _| px(x));
    match kept {
        Kept::Rgba => frame_rgba(&pic),
        Kept::Yuva => yuva(&pic, pre),
    }
}
/// 4:4:4 of 16 bits with an alpha plane, as ProRes 4444 is decoded.
fn yuva(p: &Pic, pre: bool) -> FrameRef {
    let (w, h) = (p.w, p.h);
    let mut pb = PixelBuffer::new(w as u32, h as u32, fourcc(b"s4as")).unwrap();
    let m = uniforms::rgb_to_yuv(1).0.map(|v| v as f32);
    let q = |v: f32| (v * 256.0).round().clamp(0.0, 65535.0) as u16;
    let at = |x: usize, y: usize| {
        let c = p.at(x, y);
        let dot = |k: usize| m[k] * c[0] + m[k + 1] * c[1] + m[k + 2] * c[2];
        [q(16.0 + 219.0 * dot(0)), q(128.0 + 224.0 * dot(3)), q(128.0 + 224.0 * dot(6)), (c[3] * 65535.0).round() as u16]
    };
    for (plane, parts) in [(0, &[0usize][..]), (1, &[1, 2]), (2, &[3])] {
        pb.map_write(plane, |d, bpr| {
            for y in 0..h {
                let n = w * parts.len();
                let row: &mut [u16] = bytemuck::cast_slice_mut(&mut d[y * bpr..y * bpr + n * 2]);
                for x in 0..w {
                    let v = at(x, y);
                    parts.iter().enumerate().for_each(|(k, c)| row[x * parts.len() + k] = v[*c]);
                }
            }
        })
        .unwrap();
    }
    let pb = pb.freeze();
    let planes = (0..3).map(|i| pb.texture(i, PixelBuffer::plane_format(pb.format(), i).unwrap()).unwrap()).collect();
    Arc::new(VideoFrame {
        pb,
        index: 0,
        pts: Time::ZERO,
        dur: R.frame_dur(),
        crop: [0.0, 0.0, w as f32, h as f32],
        layout: Layout::BiPlanarAlpha { chroma_w: 1, chroma_h: 1, bits: 16 },
        color: FrameColor { matrix: 1, full_range: false, premultiplied: pre, siting: 1, ..Default::default() },
        planes,
        concealed: false,
    })
}
/// A clip with this picture over a plain one.
fn over(space: &str, output: &str, mode: AlphaMode, place: &Value) -> (ProjectRef, SequenceRef) {
    let mut p = Project::default();
    p.color.output = output.into();
    if output == "pq" {
        p.color.peak_nits = 1000.0;
    }
    let mut media = |path: &str, space: &str, alpha: bool| {
        let v = VideoStream {
            width: N,
            height: N,
            coded_w: N,
            coded_h: N,
            par: 1.0,
            rate: R,
            frames: 2400,
            duration: f(2400),
            bit_depth: 16,
            chroma: 444,
            alpha,
            ..Default::default()
        };
        let info = MediaInfo { video: vec![v], duration: f(2400), color_space: space.into(), range_hint: -1, ..Default::default() };
        let decode = Decode { alpha: if alpha { mode } else { AlphaMode::Auto }, ..Default::default() };
        p.add_media(MediaItem { name: path.into(), path: path.into(), info, decode, ..Default::default() })
    };
    let (under, top) = (media("/under", "rec709", false), media("/top", space, true));
    let mut tracks = vec![];
    for (m, place) in [(under, &json!({})), (top, place)] {
        let mut c = Clip { id: p.new_id(), media: m, dur: f(96), src_in: f(100), ..Default::default() };
        for (k, x) in place.as_object().unwrap() {
            c.video.set_json(schemas::clip_video(), k, x, None).unwrap()
        }
        tracks.push(Arc::new(Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() }));
    }
    let s = p.add_sequence(Sequence { width: N, height: N, rate: R, video: tracks, ..Default::default() });
    let p = Arc::new(p);
    let s = p.seq(s).unwrap().clone();
    (p, s)
}
const UNDER: [f32; 3] = [0.15, 0.35, 0.2];
const OVER: [f32; 3] = [0.7, 0.45, 0.25];
fn shot(x: &(ProjectRef, SequenceRef), top: &FrameRef, q: Quality) -> Pic {
    let under = frame_rgba(&Pic::flat(N as usize, N as usize, [UNDER[0], UNDER[1], UNDER[2], 1.0]));
    let frames = |n: &Need| Some(if n.path == "/top" { top.clone() } else { under.clone() });
    render_at(&x.0, &x.1, f(5), &RenderOpts { quality: q, ..opts(N, N) }, &frames)
}
/// What the two colours are in the output, each alone.
fn alone(space: &str, output: &str, top: bool) -> [f32; 3] {
    let x = over(space, output, AlphaMode::Ignore, &json!({}));
    let c = if top { OVER } else { UNDER };
    let pic = match top {
        true => frame_rgba(&Pic::flat(N as usize, N as usize, [c[0], c[1], c[2], 1.0])),
        false => frame_rgba(&Pic::flat(N as usize, N as usize, [0.0; 4])),
    };
    let x = if top { x } else { over(space, output, AlphaMode::Auto, &json!({})) };
    let p = shot(&x, &pic, Quality::High).at(N as usize / 2, N as usize / 2);
    [p[0], p[1], p[2]]
}
/// The ways a picture can come, and what is said about it.
fn ways() -> Vec<(Kept, bool, AlphaMode)> {
    vec![
        (Kept::Rgba, false, AlphaMode::Auto),
        (Kept::Rgba, false, AlphaMode::Straight),
        (Kept::Rgba, true, AlphaMode::Premultiplied),
        (Kept::Yuva, false, AlphaMode::Auto),
        (Kept::Yuva, false, AlphaMode::Straight),
        (Kept::Yuva, true, AlphaMode::Auto),
        (Kept::Yuva, true, AlphaMode::Premultiplied),
    ]
}
#[test]
fn edges_are_the_composite_that_arithmetic_says() {
    let mut worst = 0.0f32;
    for (space, output) in [("rec709", "rec709"), ("rec709", "pq"), ("slog3-sgamut3cine", "rec709"), ("slog3-sgamut3cine", "pq")] {
        let (top, under) = (alone(space, output, true), alone(space, output, false));
        assert!((0..3).any(|k| (top[k] - under[k]).abs() > 0.1), "the two must differ for this test: {top:?} {under:?}");
        for (kept, pre, mode) in ways() {
            let pic = picture(kept, pre, OVER);
            for (place, what) in [
                (json!({}), "as it is"),
                (json!({"zoom": [2.0, 2.0]}), "twice as large"),
                (json!({"zoom": [0.5, 0.5]}), "half as large"),
                (json!({"zoom": [1.3, 1.3], "filter": "bilinear"}), "a little larger, bilinear"),
                (json!({"rotation": 90}), "turned"),
                (json!({"rotation": 30}), "turned by 30 degrees"),
            ] {
                for q in [Quality::Draft, Quality::High] {
                    let x = over(space, output, mode, &place);
                    let got = shot(&x, &pic, q);
                    let z = place["zoom"][0].as_f64().unwrap_or(1.0) as f32;
                    let t = place["rotation"].as_f64().unwrap_or(0.0).to_radians() as f32;
                    let mid = N as f32 / 2.0;
                    for y in 0..N as usize {
                        for i in 0..N as usize {
                            let (dx, dy) = ((i as f32 + 0.5 - mid) / z, (y as f32 + 0.5 - mid) / z);
                            // place in the picture
                            let (u, v) = (dx * t.cos() + dy * t.sin() + mid, -dx * t.sin() + dy * t.cos() + mid);
                            // where the ramp begins and ends, and at the border of the picture, a filter sees more than one slope
                            let near = |a: f32| (u - a).abs() < 4.0 / z.min(1.0);
                            let inside = |c: f32| c > 4.0 / z.min(1.0) && c < N as f32 - 4.0 / z.min(1.0);
                            if near(16.0) || near(80.0) || !inside(u) || !inside(v) {
                                continue;
                            }
                            let a = ramp(u);
                            let p = got.at(i, y);
                            for k in 0..3 {
                                let d = (p[k] - (top[k] * a + under[k] * (1.0 - a))).abs();
                                worst = worst.max(d);
                                assert!(
                                    d < 2.5 / 1023.0,
                                    "{space} to {output}, {kept:?} premultiplied {pre} as {mode:?}, {what}, {q:?}, {i},{y} (alpha {a}): {:.1} codes",
                                    d * 1023.0
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    println!("edges of pictures with alpha: {:.2} of 1023 off at most", worst * 1023.0);
}
/// At a hard edge, where filters overshoot and neighbours mix, straight and premultiplied are the same picture and nothing hidden shows: each lies
/// between what is below and the picture itself.
#[test]
fn both_kinds_are_the_same_picture_at_hard_edges() {
    let hard = |kept: Kept, pre: bool| {
        let px = move |x: i32, y: i32| {
            let a = ((x - 30).pow(2) + (y - 50).pow(2) < 24 * 24) as i32 as f32;
            let k = if pre {
                OVER.map(|v| v * a)
            } else if a > 0.0 {
                OVER
            } else {
                [1.0, 0.0, 1.0]
            };
            [k[0], k[1], k[2], a]
        };
        let pic = Pic::from_fn(N as usize, N as usize, |_, _, x, y| px(x, y));
        if kept == Kept::Rgba { frame_rgba(&pic) } else { yuva(&pic, pre) }
    };
    for (space, output) in [("rec709", "rec709"), ("slog3-sgamut3cine", "pq")] {
        let (top, under) = (alone(space, output, true), alone(space, output, false));
        for place in [
            json!({}),
            json!({"zoom": [1.7, 1.7]}),
            json!({"zoom": [0.4, 0.4]}),
            json!({"rotation": 25}),
            json!({"zoom": [1.7, 1.7], "filter": "bilinear"}),
        ] {
            let shots: Vec<_> = ways()
                .into_iter()
                .map(|(kept, pre, mode)| ((kept, pre, mode), shot(&over(space, output, mode, &place), &hard(kept, pre), Quality::High)))
                .collect();
            for (way, p) in &shots {
                let db = psnr(&shots[0].1, p);
                assert!(db > 50.0, "{space} to {output}, {place}: {way:?} is another picture, {db:.1} dB");
                for c in &p.px {
                    for k in 0..3 {
                        let (lo, hi) = (top[k].min(under[k]) - 4e-3, top[k].max(under[k]) + 4e-3);
                        assert!(
                            (lo..hi).contains(&c[k]),
                            "{space} to {output}, {place}, {way:?}: {c:?} is not between {under:?} and {top:?}"
                        );
                    }
                }
            }
        }
    }
}
/// The test can tell them apart: taken for the other kind, the edge is wrong by more than it allows.
#[test]
fn the_wrong_kind_has_a_fringe() {
    let (top, under) = (alone("rec709", "rec709", true), alone("rec709", "rec709", false));
    for kept in [Kept::Rgba, Kept::Yuva] {
        for (pre, mode) in [(true, AlphaMode::Straight), (false, AlphaMode::Premultiplied)] {
            let got = shot(&over("rec709", "rec709", mode, &json!({})), &picture(kept, pre, OVER), Quality::High);
            let d = (20..76).map(|x| {
                let a = ramp(x as f32 + 0.5);
                (0..3).map(|k| (got.at(x, 48)[k] - (top[k] * a + under[k] * (1.0 - a))).abs()).fold(0.0, f32::max)
            });
            let d = d.fold(0.0, f32::max);
            assert!(d > 0.05, "{kept:?} premultiplied {pre} as {mode:?}: {d}");
        }
    }
}
