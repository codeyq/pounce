//! Movies of a sensor (ProRes RAW): the mosaic becomes the light that fell on it, in whatever space the recording is read in, and as the settings say.
//! The sensor is made here from known light, with the numbers of a recording of an Inspire 3  2.7).
mod common;
use common::*;
use pn_base::*;
use pn_color::{Gamut, Mat3, bradford, cct_xy};
use pn_gpu::{fmt, fourcc, gpu};
use pn_render::fx::{COLOR_CHECKER, lab_to_rgb};
use pn_media::{FrameColor, FrameRef, Layout, PixelBuffer, VideoFrame};
use pn_model::decode::{Demosaic, Develop};
use pn_model::*;
use pn_render::*;
use std::sync::Arc;

const TO_XYZ: [f64; 9] = [0.646203, 0.233213, 0.070985, 0.177671, 1.009100, -0.186771, 0.125015, -0.438672, 1.402357];
const WB: [f64; 3] = [2.671142578125, 1.0, 1.74169921875];
const GAIN: f64 = 8.451185;
const BLACK: f64 = 256.0;
const SHOT: f64 = 5400.0;

fn to_2020() -> Mat3 {
    Gamut::Rec2020.to_xyz().inverse().mul(&Mat3(TO_XYZ))
}
/// Which colour a sensel has.
fn colour(pattern: u8, x: usize, y: usize) -> usize {
    [[0, 1, 1, 2], [1, 0, 2, 1], [1, 2, 0, 1], [2, 1, 1, 0]][pattern as usize][(y & 1) * 2 + (x & 1)]
}
/// What the sensor says of light (linear Rec.2020, 1 = white); what is beyond its range is as full as it gets.
fn sensel(light: [f64; 3], c: usize) -> f64 {
    let cam = to_2020().inverse().apply(light.map(|v| v / GAIN));
    cam[c] / WB[c]
}
fn sensor(w: usize, h: usize, pattern: u8, index: i64, light: impl Fn(usize, usize) -> [f64; 3]) -> FrameRef {
    raw(w, h, pattern, index, |x, y, c| sensel(light(x, y), c))
}
fn raw(w: usize, h: usize, pattern: u8, index: i64, value: impl Fn(usize, usize, usize) -> f64) -> FrameRef {
    let px: Vec<u16> = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            (BLACK + value(x, y, colour(pattern, x, y)) * (65535.0 - BLACK)).round().clamp(0.0, 65535.0) as u16
        })
        .collect();
    let tex = gpu().background.texture_from(w as u32, h as u32, fmt::R16, bytemuck::cast_slice(&px));
    let color = FrameColor {
        matrix: 0,
        full_range: true,
        raw_gain: [WB[0] as f32, 1.0, WB[2] as f32, GAIN as f32],
        raw_matrix: to_2020().0.map(|v| v as f32),
        raw_levels: [(BLACK / 65535.0) as f32, 1.0],
        raw_kelvin: SHOT as f32,
        ..Default::default()
    };
    Arc::new(VideoFrame {
        pb: PixelBuffer::new(2, 2, fourcc(b"BGRA")).unwrap().freeze(),
        index,
        pts: FrameRate::new(24, 1).from_frame(index),
        dur: FrameRate::new(24, 1).frame_dur(),
        crop: [0.0, 0.0, w as f32, h as f32],
        layout: Layout::Bayer { pattern },
        color,
        planes: vec![tex],
        concealed: false,
    })
}
/// A timeline of a movie of a sensor that is developed as settings say.
fn movie(w: usize, h: usize, space: &str, d: Develop, more: impl FnOnce(&mut Setup)) -> (ProjectRef, SequenceRef) {
    let mut s = Setup::space(w as u32, h as u32, space);
    let m = Arc::make_mut(s.p.media.values_mut().next().unwrap());
    (m.info.video[0].codec, m.info.video[0].raw, m.info.video[0].chroma) = ("prores_raw".into(), true, 0);
    m.info.meta.insert("iso".into(), "400".into());
    m.decode.raw = d;
    assert!(m.is_raw_movie() && m.is_raw());
    more(&mut s);
    s.build()
}
/// The picture in the space of the recording.
fn codes(f: &FrameRef, space: &str, d: Develop, quality: Quality) -> Pic {
    let [_, _, w, h] = f.crop.map(|v| v as usize);
    let (p, s) = movie(w, h, space, d, |_| ());
    render_at(&p, &s, Time::ZERO, &RenderOpts { raw: true, quality, ..opts(w as u32, h as u32) }, &|_: &Need| Some(f.clone()))
}
/// Its light, in linear Rec.2020.
fn light(p: &Pic, space: &str, x: usize, y: usize) -> [f64; 3] {
    let s = pn_color::space(space);
    let v = p.at(x, y);
    s.gamut.to(Gamut::Rec2020).apply([0, 1, 2].map(|c| s.tf.decode(v[c] as f64)))
}
fn lab(l: [f64; 3]) -> [f64; 3] {
    let w = pn_color::white_xyz(pn_color::D65);
    let v = Gamut::Rec2020.to_xyz().apply(l);
    let f = [0, 1, 2].map(|c| {
        let t: f64 = v[c] / w[c];
        if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 }
    });
    [116.0 * f[1] - 16.0, 500.0 * (f[0] - f[1]), 200.0 * (f[1] - f[2])]
}
/// CIE 1976: never less than what the newer formulas say of colours this close.
fn delta(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (a, b) = (lab(a), lab(b));
    (0..3).map(|c| (a[c] - b[c]).powi(2)).sum::<f64>().sqrt()
}
fn patch(k: usize) -> [f64; 3] {
    lab_to_rgb(COLOR_CHECKER[k], Gamut::Rec2020)
}
const CW: usize = 240;
const CH: usize = 160;
fn chart(x: usize, y: usize) -> [f64; 3] {
    patch((x * 6 / CW).min(5) + (y * 4 / CH).min(3) * 6)
}

/// fmt-prores-raw: "synthetic Bayer chart within ΔE 2": every mosaic, both ways, every space it can be developed into.
#[test]
fn a_chart_of_known_light() {
    let mut worst = (0.0f64, String::new());
    for pattern in 0..4u8 {
        let f = sensor(CW, CH, pattern, 0, chart);
        for demosaic in [Demosaic::Fast, Demosaic::Fine] {
            for space in ["davinci-intermediate", "nlog", "slog3-sgamut3cine", "acescct", "linear-rec2020", "linear-rec709", "nlog+ap1", "davinci-intermediate+p3-d65", "linear-rec2020+sgamut3cine"] {
                for quality in [Quality::Draft, Quality::High] {
                    let p = codes(&f, space, Develop { demosaic, ..Default::default() }, quality);
                    for k in 0..24 {
                        let (x, y) = ((k % 6) * 40 + 20, (k / 6) * 40 + 20);
                        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                            let e = delta(light(&p, space, x + dx, y + dy), patch(k));
                            if e > worst.0 {
                                worst = (e, format!("pattern {pattern} {demosaic:?} {space} {quality:?} patch {k} at {dx} {dy}"))
                            }
                        }
                    }
                }
            }
        }
    }
    println!("worst ΔE {worst:?}");
    assert!(worst.0 < 0.5, "{worst:?}");
}
/// What of the sensor is no picture is left out, and nothing moves by it.
#[test]
fn the_part_that_counts() {
    let whole = sensor(CW, CH, 0, 0, |x, y| [0.02 + x as f64 / CW as f64 * 0.6, 0.3, 0.02 + y as f64 / CH as f64 * 0.6]);
    let part = VideoFrame {
        pb: whole.pb.clone(),
        index: 0,
        pts: whole.pts,
        dur: whole.dur,
        crop: [16.0, 8.0, (CW - 32) as f32, (CH - 16) as f32],
        layout: whole.layout,
        color: whole.color,
        planes: whole.planes.clone(),
        concealed: false,
    };
    let (a, b) = (codes(&whole, "linear-rec2020", Develop::default(), Quality::High), codes(&Arc::new(part), "linear-rec2020", Develop::default(), Quality::High));
    assert_eq!((b.w, b.h), (CW - 32, CH - 16));
    assert!(max_diff(&a.crop(16, 8, CW - 32, CH - 16), &b) < 1e-3, "{}", max_diff(&a.crop(16, 8, CW - 32, CH - 16), &b));
}
/// Detail: the fine way is closer to what was there, both are where it was, and a grey surface has no colour.
#[test]
fn detail_is_kept_where_it_was() {
    let (w, h) = (480usize, 270usize);
    let dec = |v: f32| (v.max(0.0) as f64).powf(2.2) * 0.8 + 0.01;
    let truth = Pic::from_fn(w, h, |x, y, _, _| {
        let c = vista(x, y, 1.0 / h as f32);
        [c[0], c[1], c[2], 1.0]
    });
    // (an optical low pass, as sensors have: no detail finer than the mosaic can say)
    let soft = Pic { w, h, px: (0..w * h).map(|i| {
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        let at = |dx: i32, dy: i32| truth.at((x + dx).clamp(0, w as i32 - 1) as usize, (y + dy).clamp(0, h as i32 - 1) as usize);
        std::array::from_fn(|c| [(-1, 1.0), (0, 6.0), (1, 1.0)].iter().flat_map(|(dy, wy)| [(-1, 1.0), (0, 6.0), (1, 1.0)].map(|(dx, wx)| at(dx, *dy)[c] * wx * wy / 64.0)).sum())
    }).collect() };
    let want = Pic { w, h, px: soft.px.iter().map(|c| [dec(c[0]) as f32, dec(c[1]) as f32, dec(c[2]) as f32, 1.0]).collect() };
    let f = sensor(w, h, 0, 0, |x, y| [0, 1, 2].map(|c| want.at(x, y)[c] as f64));
    let gamma = |p: &Pic| Pic { w, h, px: p.px.iter().map(|c| [0, 1, 2, 3].map(|k| c[k].max(0.0).powf(1.0 / 2.2))).collect() };
    let of = |demosaic| gamma(&codes(&f, "linear-rec2020", Develop { demosaic, ..Default::default() }, Quality::High));
    let (fast, fine, want) = (of(Demosaic::Fast), of(Demosaic::Fine), gamma(&want));
    let (a, b) = (psnr(&fast, &want), psnr(&fine, &want));
    println!("fast {a:.2} dB, fine {b:.2} dB; moved {:?} {:?}", displacement(&fast, &want), displacement(&fine, &want));
    assert!(b > a && b > 38.0, "fast {a:.2} dB, fine {b:.2} dB");
    // detail without a colour, up to half of what the mosaic could say: where the channels agree the fine way sees more
    let ring = |x: usize, y: usize| {
        let (dx, dy) = (x as f64 - w as f64 / 2.0, y as f64 - h as f64 / 2.0);
        0.3 + 0.2 * ((dx * dx + dy * dy) * 0.0029).cos()
    };
    let rings = Pic { w, h, px: (0..w * h).map(|i| ring(i % w, i / w) as f32).map(|v| [v, v, v, 1.0]).collect() };
    let seen = sensor(w, h, 0, 0, |x, y| [ring(x, y); 3]);
    let [a, b] = [Demosaic::Fast, Demosaic::Fine].map(|demosaic| psnr(&codes(&seen, "linear-rec2020", Develop { demosaic, ..Default::default() }, Quality::High), &rings));
    println!("rings: fast {a:.2} dB, fine {b:.2} dB");
    assert!(b > a + 3.0, "rings: fast {a:.2} dB, fine {b:.2} dB");
    for p in [&fast, &fine] {
        let d = displacement(p, &want);
        assert!(d.0.abs() < 0.02 && d.1.abs() < 0.02, "{d:?}");
    }
    // the automatic choice: the fine way, and the fast one for drafts
    let auto = |q| codes(&f, "linear-rec2020", Develop::default(), q);
    assert_eq!(max_diff(&gamma(&auto(Quality::High)), &fine), 0.0);
    assert_eq!(max_diff(&gamma(&auto(Quality::Normal)), &fine), 0.0);
    let draft = auto(Quality::Draft);
    assert!(psnr(&gamma(&draft), &fast) > psnr(&gamma(&draft), &fine) + 1.0);
    // the edges of the sensor: of a flat surface they are like the middle of it
    let flat = codes(&sensor(64, 48, 1, 0, |_, _| [0.18; 3]), "linear-rec2020", Develop::default(), Quality::High);
    assert!(flat.px.iter().all(|c| (0..3).all(|k| (c[k] - 0.18).abs() < 1e-3)), "{:?}", flat.px[0]);
}
/// Exposure, sensitivity, temperature and tint, in linear light.
#[test]
fn settings_of_the_development() {
    let f = sensor(64, 64, 0, 0, |_, _| [0.12, 0.15, 0.09]);
    let of = |d: Develop| light(&codes(&f, "davinci-intermediate", d, Quality::High), "davinci-intermediate", 31, 31);
    let was = of(Develop::default());
    let times = |d: Develop, k: f64| {
        let l = of(d);
        (0..3).for_each(|c| assert!((l[c] / was[c] / k - 1.0).abs() < 4e-3, "{d:?}: {l:?} of {was:?}"));
    };
    times(Develop { exposure: 100, ..Default::default() }, 2.0);
    times(Develop { exposure: -250, ..Default::default() }, 2f64.powf(-2.5));
    times(Develop { iso: 1600, ..Default::default() }, 4.0);
    times(Develop { iso: 100, exposure: 100, ..Default::default() }, 0.5);
    // the light that it was balanced for changes nothing
    times(Develop { kelvin: SHOT as u16, ..Default::default() }, 1.0);
    // a grey card in other light, seen by a camera that was balanced for its own: told which light it was, it is grey
    let x = Gamut::Rec2020.to_xyz();
    for k in [2800.0, 3200.0, 4300.0, 6500.0, 9000.0] {
        let cast = x.inverse().mul(&bradford(cct_xy(SHOT), cct_xy(k))).mul(&x).apply([0.18; 3]);
        assert!(k < SHOT && cast[0] > cast[2] * 1.1 || k > SHOT && cast[2] > cast[0] * 1.05, "{k}: {cast:?}");
        let f = sensor(64, 64, 0, 0, |_, _| cast);
        let p = codes(&f, "linear-rec2020", Develop { kelvin: k as u16, ..Default::default() }, Quality::High);
        let l = light(&p, "linear-rec2020", 31, 31);
        assert!(delta(l, [0.18; 3]) < 0.5, "{k}: {l:?}");
    }
    // tint: green below zero, magenta above it, and as much of both
    let grey = sensor(64, 64, 0, 0, |_, _| [0.18; 3]);
    let tint = |t: i16| light(&codes(&grey, "linear-rec2020", Develop { kelvin: SHOT as u16, tint: t, ..Default::default() }, Quality::High), "linear-rec2020", 31, 31);
    let (green, magenta) = (tint(-400), tint(400));
    let ratio = |l: [f64; 3]| l[1] / ((l[0] + l[2]) * 0.5);
    assert!(ratio(green) > 1.1 && ratio(magenta) < 0.9 && (ratio(green) * ratio(magenta) - 1.0).abs() < 0.03, "{green:?} {magenta:?}");
}
/// The temperature moves the picture evenly: where the line of black bodies goes over into that of daylight (4000 K) as everywhere, no colour jumps.
#[test]
fn a_temperature_moves_the_picture_evenly() {
    let f = sensor(64, 64, 0, 0, |_, _| [0.12, 0.15, 0.09]);
    let at = |k: u16| light(&codes(&f, "linear-rec2020", Develop { kelvin: k, ..Default::default() }, Quality::High), "linear-rec2020", 31, 31);
    // (green to magenta, warm to cool: logarithms)
    let of = |l: [f64; 3]| ((l[1] / (l[0] * l[2]).sqrt()).log2(), (l[0] / l[2]).log2());
    let steps: Vec<(f64, f64)> = (0..).map(|i| 1e6 / (210.0 + 2.0 * i as f64)).take_while(|k| *k > 3300.0).map(|k| of(at(k.round() as u16))).collect();
    for (i, w) in steps.windows(2).enumerate() {
        let (tint, warm) = ((w[1].0 - w[0].0).abs(), w[1].1 - w[0].1);
        let k = 1e6 / (212.0 + 2.0 * i as f64);
        println!("{k:.0} K: {tint:.4} {warm:.4}");
        assert!(tint < 0.008, "at {k:.0} K the picture jumps by {tint:.4} stops of green");
        assert!((0.005..0.05).contains(&warm.abs()), "at {k:.0} K by {warm:.4} of warmth");
    }
}
/// Highlights: rebuilt from the channels that are not full, or white from where the first one is.
#[test]
fn highlights_are_rebuilt_or_cut() {
    // neutral light that grows until all of the sensor is full
    let level = |x: usize| 0.2 * 2f64.powf(x as f64 / 32.0);
    let f = raw(256, 32, 0, 0, |x, _, c| (level(x / 8 * 8) / WB[c]).min(1.0));
    let of = |clip: bool| {
        let p = codes(&f, "linear-rec2020", Develop { clip_highlights: clip, ..Default::default() }, Quality::High);
        (0..32).map(|k| light(&p, "linear-rec2020", k * 8 + 4, 16)).collect::<Vec<_>>()
    };
    let grey = {
        let g = to_2020().apply([GAIN; 3]);
        [g[0], g[1], g[2]]
    };
    let (rebuilt, cut) = (of(false), of(true));
    for k in 0..32 {
        let want = level(k * 8);
        let rel = |l: [f64; 3]| [0, 1, 2].map(|c| l[c] / grey[c]);
        // neutral is neutral all the way up
        for l in [rel(rebuilt[k]), rel(cut[k])] {
            assert!((0..3).all(|c| (l[c] / l[1] - 1.0).abs() < 0.04), "{k}: {l:?}");
        }
        if want < 0.95 {
            assert!((rel(rebuilt[k])[1] / want - 1.0).abs() < 0.01 && (rel(cut[k])[1] / want - 1.0).abs() < 0.01, "{k}");
        }
        assert!(rel(cut[k])[1] < 1.01, "{k}: {:?}", rel(cut[k]));
        // two channels say how bright it is until they are full too
        if (1.05..1.6).contains(&want) {
            assert!((rel(rebuilt[k])[1] / want - 1.0).abs() < 0.05, "{k}: {:?} of {want}", rel(rebuilt[k]));
        }
        assert!(k == 0 || rel(rebuilt[k])[1] >= rel(rebuilt[k - 1])[1] * 0.995, "{k}: darker than before");
    }
    assert!(rebuilt[31][1] / grey[1] > 2.4, "what the red channel still says");
    // a colour keeps its colour where one channel is full
    let f = raw(64, 64, 0, 0, |_, _, c| [0.05, 1.0, 0.06][c]);
    let l = light(&codes(&f, "linear-rec2020", Develop::default(), Quality::High), "linear-rec2020", 31, 31);
    assert!(l[1] > l[0] * 1.5 && l[1] > l[2] * 1.5, "{l:?}");
}
/// What uses more than one frame, or the frame as a texture of its own: blends, optical flow, a grade and an effect.
#[test]
fn a_mosaic_is_a_picture_everywhere() {
    let (w, h) = (128usize, 96usize);
    let pics: Vec<FrameRef> = (0..3).map(|k| sensor(w, h, 0, k, move |_, _| [0.1 + 0.1 * k as f64; 3])).collect();
    let pick = |n: &Need| Some(pics[(n.about().secs() * 24.0 + 1e-6).floor().clamp(0.0, 2.0) as usize].clone());
    for retime in [RetimeMode::Blend, RetimeMode::OpticalFlow, RetimeMode::Nearest] {
        let (p, s) = movie(w, h, "linear-rec2020", Develop::default(), |s| (s.clip.speed, s.clip.retime) = (0.5, retime));
        let o = RenderOpts { raw: true, ..opts(w as u32, h as u32) };
        let at = |t: f64| render_at(&p, &s, Time::from_secs(t / 24.0), &o, &pick).mean();
        let (a, mid) = (at(0.0), at(1.0));
        let want = if retime == RetimeMode::Nearest { 0.1 } else { 0.15 };
        assert!((0..3).all(|c| (a[c] - 0.1).abs() < 2e-3 && (mid[c] - want).abs() < 4e-3), "{retime:?}: {a:?} {mid:?}");
    }
    // shown in a timeline's own space, through a blur: grey stays grey and as light as it was
    let (p, s) = movie(w, h, "davinci-intermediate", Develop::default(), |s| s.clip.fx = vec![effect("gaussian_blur", serde_json::json!({"radius": 8}))]);
    let f = sensor(w, h, 2, 0, |_, _| [0.18; 3]);
    let shown = render_at(&p, &s, Time::ZERO, &opts(w as u32, h as u32), &|_: &Need| Some(f.clone()));
    let m = shown.mean();
    assert!((m[0] - m[1]).abs() < 4e-3 && (m[2] - m[1]).abs() < 4e-3 && (0.25..0.6).contains(&m[1]), "{m:?}");
    assert!(shown.px.iter().all(|c| (0..3).all(|k| (c[k] - m[k]).abs() < 6e-3)));
}
/// Every setting is part of what a picture is, and none of what the decoder reads.
#[test]
fn settings_are_in_the_identity() {
    let of = |d: Develop| {
        let (p, s) = movie(64, 64, "davinci-intermediate", d, |_| ());
        let plan = Plan::build(&p, &s, Time::ZERO, &opts(64, 64));
        (plan.identity().expect("has an identity"), plan.needs[0].decode)
    };
    let (is, decode) = of(Develop::default());
    let others = [
        Develop { exposure: 10, ..Default::default() },
        Develop { iso: 800, ..Default::default() },
        Develop { kelvin: 4000, ..Default::default() },
        Develop { kelvin: 4000, tint: 10, ..Default::default() },
        Develop { clip_highlights: true, ..Default::default() },
        Develop { demosaic: Demosaic::Fast, ..Default::default() },
        Develop { demosaic: Demosaic::Fine, ..Default::default() },
    ];
    let mut seen = vec![is];
    for d in others {
        let (id, same) = of(d);
        assert!(!seen.contains(&id), "{d:?}");
        assert_eq!(same, decode, "{d:?}: another decoder");
        seen.push(id);
    }
}
/// play-decode-quality: playback that may give up detail makes half of the size of the mosaic of a sensor, in the colours and in the places that they are; a
/// picture that is looked at or rendered, and one whose way of development was chosen, is the same to the bit whatever playback is set to, and the two are
/// never taken for each other.
#[test]
fn playback_may_give_up_detail_and_a_render_never() {
    let space = "linear-rec2020";
    let at = |f: &FrameRef, d: Develop, quality: Quality, decode: u8| {
        let (p, s) = movie(CW, CH, space, d, |_| ());
        let o = RenderOpts { raw: true, quality, decode, ..opts(CW as u32, CH as u32) };
        let key = pn_render::Plan::build(&p, &s, Time::ZERO, &o).identity().map(|i| i.key).ok();
        (render_at(&p, &s, Time::ZERO, &o, &|_: &Need| Some(f.clone())), key)
    };
    for pattern in 0..4u8 {
        let f = sensor(CW, CH, pattern, 0, chart);
        let (full, _) = at(&f, Default::default(), Quality::Draft, 1);
        for decode in [2, 4] {
            let (half, _) = at(&f, Default::default(), Quality::Draft, decode);
            for k in 0..24 {
                let (x, y) = ((k % 6) * 40 + 20, (k / 6) * 40 + 20);
                let e = delta(light(&half, space, x, y), patch(k));
                assert!(e < 0.5, "pattern {pattern} patch {k}: {e}");
            }
            assert_ne!(half.px, full.px, "detail is given up");
            for (d, q) in [(Develop::default(), Quality::High), (Develop { demosaic: Demosaic::Fine, ..Default::default() }, Quality::Draft), (Develop { demosaic: Demosaic::Fast, ..Default::default() }, Quality::Draft)] {
                assert_eq!(at(&f, d, q, 1).0.px, at(&f, d, q, decode).0.px, "{q:?} {:?}", d.demosaic);
            }
        }
        // an edge stays where it was: within two sensels
        let edge = sensor(CW, CH, pattern, 0, |x, _| if x < 101 { [0.1; 3] } else { [0.6; 3] });
        let (half, _) = at(&edge, Default::default(), Quality::Draft, 2);
        let row: Vec<f64> = (0..CW).map(|x| light(&half, space, x, 80)[1]).collect();
        let x = row.iter().position(|v| *v > 0.35).unwrap();
        assert!(x.abs_diff(101) <= 2, "{x}");
    }
    let f = sensor(CW, CH, 0, 0, chart);
    let (a, b) = (at(&f, Default::default(), Quality::Draft, 1).1, at(&f, Default::default(), Quality::Draft, 2).1);
    assert!(a.is_none() || a != b, "{a:?}");
}
