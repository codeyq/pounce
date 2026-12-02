//! The six hue and saturation curves on rendered chart patches (ui-spec C-30): they move as the curve says, what the curve leaves neutral stays, and
//! the two ends of hue are one place. Input and output are the codes the node works in, so that nothing but the node is measured.
use pn_base::*;
use pn_color::*;
use pn_gpu::*;
use pn_media::*;
use pn_model::*;
use pn_render::fx::{COLOR_CHECKER, lab_to_rgb};
use pn_render::*;
use std::sync::Arc;

const N: usize = 16;
const PATCH: usize = 8;
const SIZE: u32 = (N * PATCH) as u32;
const LUMA: [f64; 3] = [0.2126, 0.7152, 0.0722];
fn di() -> ColorSpace {
    space("davinci-intermediate")
}
/// 16 x 16 patches of codes in a 10-bit 4:4:4 picture.
fn frame(codes: &[[f64; 3]]) -> FrameRef {
    let mut pb = PixelBuffer::new(SIZE, SIZE, fourcc(b"xf44")).unwrap();
    let m = uniforms::rgb_to_yuv(1);
    let at = |x: usize, y: usize| -> [u16; 3] {
        let v = m.apply(*codes.get(y / PATCH * N + x / PATCH).unwrap_or(&[0.0; 3]));
        [v[0] * 1023.0, v[1] * 1023.0 + 512.0, v[2] * 1023.0 + 512.0].map(|v| (v.round().clamp(0.0, 1023.0) as u16) << 6)
    };
    let n = SIZE as usize;
    pb.map_write(0, |d, bpr| {
        for y in 0..n {
            for x in 0..n {
                d[y * bpr + x * 2..][..2].copy_from_slice(&at(x, y)[0].to_le_bytes())
            }
        }
    })
    .unwrap();
    pb.map_write(1, |d, bpr| {
        for y in 0..n {
            for x in 0..n {
                let c = at(x, y);
                d[y * bpr + x * 4..][..2].copy_from_slice(&c[1].to_le_bytes());
                d[y * bpr + x * 4 + 2..][..2].copy_from_slice(&c[2].to_le_bytes())
            }
        }
    })
    .unwrap();
    let pb = pb.freeze();
    let planes = (0..2).map(|i| pb.texture(i, PixelBuffer::plane_format(pb.format(), i).unwrap()).unwrap()).collect();
    let crop = [0.0, 0.0, SIZE as f32, SIZE as f32];
    let color = FrameColor { matrix: 1, full_range: true, ..Default::default() };
    Arc::new(VideoFrame {
        pb,
        index: 0,
        pts: Time::ZERO,
        dur: Time::SECOND,
        crop,
        layout: Layout::BiPlanar { chroma_w: 1, chroma_h: 1, bits: 10 },
        color,
        planes,
        concealed: false,
    })
}
/// The codes as they arrive.
fn quantized(c: [f64; 3]) -> [f64; 3] {
    let y = uniforms::rgb_to_yuv(1).apply(c);
    let q = [y[0] * 1023.0, y[1] * 1023.0 + 512.0, y[2] * 1023.0 + 512.0].map(|v| v.round().clamp(0.0, 1023.0) / 1023.0);
    let (m, off, _) = uniforms::yuv_matrix(1, true, 10);
    m.apply([q[0] - off[0], q[1] - off[1], q[2] - off[2]])
}
/// One corrector with these curves, in and out in DaVinci Intermediate. Returns the mean of every patch.
fn graded(codes: &[[f64; 3]], curves: Curves) -> Vec<[f64; 3]> {
    graded_frame(frame(codes), codes.len(), curves)
}
/// The same patches in floats: what is nearer to black than a step of 10 bits.
fn float_frame(codes: &[[f64; 3]]) -> FrameRef {
    let mut pb = PixelBuffer::new(SIZE, SIZE, fourcc(b"RGfA")).unwrap();
    pb.map_write(0, |d, bpr| {
        for y in 0..SIZE as usize {
            for x in 0..SIZE as usize {
                let c = codes.get(y / PATCH * N + x / PATCH).copied().unwrap_or([0.0; 3]);
                for (i, v) in [c[0] as f32, c[1] as f32, c[2] as f32, 1.0].into_iter().enumerate() {
                    d[y * bpr + x * 16 + i * 4..][..4].copy_from_slice(&v.to_le_bytes())
                }
            }
        }
    })
    .unwrap();
    let pb = pb.freeze();
    let planes = vec![pb.texture(0, fmt::RGBA32F).unwrap()];
    let crop = [0.0, 0.0, SIZE as f32, SIZE as f32];
    Arc::new(VideoFrame { pb, index: 0, pts: Time::ZERO, dur: Time::SECOND, crop, layout: Layout::Rgba, color: Default::default(), planes, concealed: false })
}
fn graded_frame(f: FrameRef, n: usize, curves: Curves) -> Vec<[f64; 3]> {
    let mut p = Project::default();
    (p.color.working, p.color.output, p.color.drt) = ("davinci-intermediate".into(), "davinci-intermediate".into(), "none".into());
    let v = VideoStream {
        width: SIZE,
        height: SIZE,
        coded_w: SIZE,
        coded_h: SIZE,
        par: 1.0,
        rate: FrameRate::new(25, 1),
        frames: 250,
        duration: Time::SECOND * 10,
        bit_depth: 10,
        chroma: 444,
        ..Default::default()
    };
    let info = MediaInfo {
        video: vec![v],
        duration: Time::SECOND * 10,
        color_space: "davinci-intermediate".into(),
        range_hint: -1,
        ..Default::default()
    };
    let media = p.add_media(MediaItem { name: "m".into(), path: "/synthetic".into(), info, ..Default::default() });
    let mut g = pn_model::edit::default_grade(&mut p);
    g.nodes[0].curves = curves;
    let c = Clip { id: p.new_id(), media, dur: Time::SECOND, grade: Some(Arc::new(g)), ..Default::default() };
    let tid = p.new_id();
    let s = Sequence {
        width: SIZE,
        height: SIZE,
        rate: FrameRate::new(25, 1),
        video: vec![Arc::new(Track { id: tid, clips: vec![Arc::new(c)], ..Default::default() })],
        ..Default::default()
    };
    let sid = p.add_sequence(s);
    let p = Arc::new(p);
    let s = p.seq(sid).unwrap().clone();
    let plan = Plan::build(&p, &s, Time::ZERO, &RenderOpts { quality: Quality::High, exact: true, ..RenderOpts::new(SIZE, SIZE) });
    let (img, info) = render_image(&gpu().main, &plan, &move |_: &Need| Some(f.clone())).unwrap();
    assert!(info.complete);
    (0..n)
        .map(|k| {
            let mut sum = [0f64; 3];
            for (x, y) in (0..16).map(|i| (k % N * PATCH + 2 + i % 4, k / N * PATCH + 2 + i / 4)) {
                let q = img.px[y * SIZE as usize + x];
                sum = std::array::from_fn(|c| sum[c] + q[c] as f64 / 16.0);
            }
            sum
        })
        .collect()
}
/// The chart at three exposures, a ring of hues and greys, in codes.
fn chart() -> Vec<[f64; 3]> {
    let sp = di();
    let mut v = vec![];
    for ev in [-1.5f64, 0.0, 1.0] {
        v.extend(COLOR_CHECKER.iter().map(|l| lab_to_rgb(*l, sp.gamut).map(|x| sp.tf.encode(x * ev.exp2()))));
    }
    v.extend((0..120).map(|i| code_of([i as f64 / 120.0, 0.55, 0.6])));
    v.extend((0..16).map(|i| [0.05 + i as f64 * 0.04; 3]));
    v.iter().map(|c| quantized(*c)).collect()
}
// ------------------------------------------------------------------ what a patch is to the curves
/// What the viewer roughly shows, as hue, saturation and luma: the axes of the curves.
fn axes(c: [f64; 3]) -> [f64; 3] {
    let k = key(c);
    let (mx, mn) = (k.iter().copied().fold(f64::MIN, f64::max), k.iter().copied().fold(f64::MAX, f64::min));
    let d = mx - mn;
    let h = if d < 1e-9 {
        0.0
    } else if mx == k[0] {
        ((k[1] - k[2]) / d).rem_euclid(6.0) / 6.0
    } else if mx == k[1] {
        ((k[2] - k[0]) / d + 2.0) / 6.0
    } else {
        ((k[0] - k[1]) / d + 4.0) / 6.0
    };
    [h, if mx > 1e-9 { d / mx } else { 0.0 }, dot(k)]
}
fn key(c: [f64; 3]) -> [f64; 3] {
    let l = di().gamut.to(Gamut::Rec709).apply(c.map(|x| di().tf.decode(x)));
    l.map(|v| {
        let v = v.max(0.0) * 1.6;
        (v / (v + 0.8) * 1.35).clamp(0.0, 1.0).powf(0.4545)
    })
}
/// The code of a hue, saturation and value of that picture.
fn code_of(hsv: [f64; 3]) -> [f64; 3] {
    let [h, s, v] = hsv;
    let k: [f64; 3] = std::array::from_fn(|c| {
        let p = ((h + [0.0, 2.0 / 3.0, 1.0 / 3.0][c]).fract() * 6.0 - 3.0).abs();
        v * (1.0 + s * ((p - 1.0).clamp(0.0, 1.0) - 1.0))
    });
    let l = k.map(|x| {
        let y = x.powf(1.0 / 0.4545);
        0.8 * y / (1.35 - y) / 1.6
    });
    Gamut::Rec709.to(di().gamut).apply(l).map(|x| di().tf.encode(x))
}
fn dot(c: [f64; 3]) -> f64 {
    (0..3).map(|i| c[i] * LUMA[i]).sum()
}
/// Luma, size and angle of the colour of a code (the plane hue turns in).
fn colour(c: [f64; 3]) -> [f64; 3] {
    let y = dot(c);
    let (cb, cr) = ((c[2] - y) * 0.5389, (c[0] - y) * 0.6350);
    [y, cb.hypot(cr), cr.atan2(cb).to_degrees()]
}
fn turn(a: f64, b: f64) -> f64 {
    (b - a + 180.0).rem_euclid(360.0) - 180.0
}
/// How far a colour counts as one: grey has no hue that a curve could take.
fn is_colour(s: f64) -> f64 {
    let t = ((s - 0.02) / 0.18).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
const KINDS: [CurveKind; 6] =
    [CurveKind::HueHue, CurveKind::HueSat, CurveKind::HueLum, CurveKind::LumSat, CurveKind::SatSat, CurveKind::SatLum];
fn one(k: CurveKind, pts: &[[f32; 2]]) -> Curves {
    let mut c = Curves::default();
    *c.get_mut(k) = pts.to_vec();
    c
}
/// What C-30 says a patch becomes: hue-hue ±60°, saturation 0 to 2, luma ±0.25 of the code.
fn predicted(c: [f64; 3], k: CurveKind, pts: &[[f32; 2]]) -> [f64; 3] {
    use CurveKind::*;
    let [h, s, l] = axes(c);
    let w = is_colour(s);
    let hue = eval_curve(pts, h as f32, true, 0.5) as f64;
    let along = |x: f64| eval_curve(pts, x.clamp(0.0, 1.0) as f32, false, 0.5) as f64;
    let (mut angle, mut sat, mut lum) = (0.0f64, 1.0, 0.0);
    match k {
        HueHue => angle = (hue - 0.5) * 120.0 * w,
        HueSat => sat = 1.0 + (hue * 2.0 - 1.0) * w,
        HueLum => lum = (hue - 0.5) * 0.5 * w,
        LumSat => sat = along(l) * 2.0,
        SatSat => sat = along(s) * 2.0,
        _ => lum = (along(s) - 0.5) * 0.5,
    }
    let y = dot(c);
    let (cb, cr) = ((c[2] - y) * 0.5389, (c[0] - y) * 0.6350);
    let (sn, cs) = angle.to_radians().sin_cos();
    let (cb, cr) = ((cb * cs - cr * sn) * sat, (cb * sn + cr * cs) * sat);
    let y = y + lum;
    let (r, b) = (y + cr / 0.6350, y + cb / 0.5389);
    [r, (y - LUMA[0] * r - LUMA[2] * b) / LUMA[1], b]
}
fn far(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|c| (a[c] - b[c]).abs()).fold(0.0, f64::max)
}
#[test]
fn chart_patches_move_as_predicted_under_each_curve() {
    let codes = chart();
    let base = graded(&codes, Curves::default());
    for (c, b) in codes.iter().zip(&base) {
        assert!(far(*c, *b) < 0.0015, "a neutral node changes {c:?} to {b:?}");
    }
    let shapes: [&[[f32; 2]]; 3] = [
        &[[0.05, 0.62], [0.2, 0.38], [0.45, 0.7], [0.7, 0.45], [0.9, 0.56]],
        &[[0.0, 0.5], [0.25, 0.5], [0.33, 0.95], [0.42, 0.5], [1.0, 0.5]],
        &[[0.1, 0.1], [0.5, 0.6], [0.8, 0.95]],
    ];
    for k in KINDS {
        for pts in shapes {
            let img = graded(&codes, one(k, pts));
            let (mut moved, mut worst) = (0, (0.0f64, 0));
            for (i, c) in codes.iter().enumerate() {
                let want = predicted(*c, k, pts);
                let d = far(img[i], want);
                if d > worst.0 {
                    worst = (d, i);
                }
                moved += (far(img[i], base[i]) > 0.01) as u32;
            }
            assert!(
                worst.0 < 0.004,
                "{k:?} {pts:?}: patch {} {:?} is {:?}, {:?} was predicted ({:.4})",
                worst.1,
                codes[worst.1],
                img[worst.1],
                predicted(codes[worst.1], k, pts),
                worst.0
            );
            assert!(moved > 10, "{k:?} {pts:?} moves {moved} patches: nothing was tested");
        }
    }
}
/// Without the formula: what each curve means, on the patches of the chart.
#[test]
fn each_curve_does_what_its_name_says() {
    use CurveKind::*;
    let codes = chart();
    let full = |v: f32| vec![[0.0, v], [0.5, v], [1.0, v]];
    let base: Vec<[f64; 3]> = codes.iter().map(|c| colour(*c)).collect();
    let run = |k: CurveKind, pts: &[[f32; 2]]| -> Vec<[f64; 3]> { graded(&codes, one(k, pts)).into_iter().map(colour).collect() };
    let vivid: Vec<usize> = (0..codes.len()).filter(|i| axes(codes[*i])[1] > 0.25 && base[*i][1] > 0.02).collect();
    let grey: Vec<usize> = (0..codes.len()).filter(|i| axes(codes[*i])[1] < 0.015).collect();
    assert!(vivid.len() > 100 && grey.len() > 10, "{} {}", vivid.len(), grey.len());
    for (k, pts) in [(HueHue, full(1.0)), (HueSat, full(1.0)), (HueLum, full(1.0))] {
        let v = run(k, &pts);
        for i in &grey {
            assert!(
                (v[*i][0] - base[*i][0]).abs() < 0.004 && v[*i][1] < base[*i][1] + 0.006,
                "{k:?} moves a grey: {:?} to {:?}",
                base[*i],
                v[*i]
            );
        }
        for i in &vivid {
            let (a, b) = (base[*i], v[*i]);
            let (dy, size, da) = (b[0] - a[0], b[1] / a[1], turn(a[2], b[2]));
            let ok = match k {
                HueHue => (da - 60.0).abs() < 3.0 && (size - 1.0).abs() < 0.04 && dy.abs() < 0.004,
                HueSat => (size - 2.0).abs() < 0.06 && da.abs() < 2.0 && dy.abs() < 0.004,
                _ => (dy - 0.25).abs() < 0.004 && (size - 1.0).abs() < 0.04 && da.abs() < 2.0,
            };
            assert!(ok, "{k:?}: luma {dy:+.3}, colour x {size:.3}, turned {da:+.1} degrees ({a:?} to {b:?})");
        }
    }
    // up is towards the next hue: red goes to yellow, as the ramp under the curve runs
    let red = code_of([0.0, 0.55, 0.6]);
    let to = graded(&[quantized(red)], one(HueHue, &full(0.75)))[0];
    assert!((0.03..0.17).contains(&axes(to)[0]), "red became hue {:.3}", axes(to)[0]);
    // one hue: the others stay
    let v = run(HueSat, &[[0.0, 0.5], [0.58, 0.5], [0.66, 0.0], [0.74, 0.5], [1.0, 0.5]]);
    for i in &vivid {
        let h = axes(codes[*i])[0];
        if (0.65..0.67).contains(&h) {
            assert!(v[*i][1] < base[*i][1] * 0.25, "blue {h:.3} keeps {:.2} of its colour", v[*i][1] / base[*i][1]);
        }
        if !(0.57..0.75).contains(&h) {
            assert!((v[*i][1] / base[*i][1] - 1.0).abs() < 0.03, "hue {h:.3} changed to {:.2}", v[*i][1] / base[*i][1]);
        }
    }
    // dark colours to grey, light ones doubled; low saturation up, high saturation stays; saturated colours darker
    let v = run(LumSat, &[[0.0, 0.0], [0.3, 0.0], [0.6, 1.0], [1.0, 1.0]]);
    for i in &vivid {
        let (l, x) = (axes(codes[*i])[2], v[*i][1] / base[*i][1]);
        assert!(
            if l < 0.29 {
                x < 0.06
            } else if l > 0.61 {
                (x - 2.0).abs() < 0.06
            } else {
                true
            },
            "luma {l:.2}: colour x {x:.2}"
        );
    }
    let v = run(SatSat, &[[0.0, 1.0], [0.3, 1.0], [0.5, 0.5], [1.0, 0.5]]);
    for i in &vivid {
        let (s, x) = (axes(codes[*i])[1], v[*i][1] / base[*i][1]);
        assert!(
            if s < 0.29 {
                (x - 2.0).abs() < 0.08
            } else if s > 0.51 {
                (x - 1.0).abs() < 0.03
            } else {
                true
            },
            "saturation {s:.2}: colour x {x:.2}"
        );
    }
    let v = run(SatLum, &[[0.0, 0.5], [0.2, 0.5], [0.5, 0.2], [1.0, 0.2]]);
    for (i, a) in base.iter().enumerate() {
        let (s, dy) = (axes(codes[i])[1], v[i][0] - a[0]);
        assert!(
            if s < 0.19 {
                dy.abs() < 0.004
            } else if s > 0.51 {
                (dy + 0.15).abs() < 0.004
            } else {
                true
            },
            "saturation {s:.2}: luma {dy:+.3}"
        );
    }
}
/// Hue is a circle: a curve runs through 0 as through any other hue, and the points at both ends are one point.
#[test]
fn the_ends_of_hue_are_one_place() {
    // 256 hues, half of them within 12 degrees of red, the rest around the circle
    let hues: Vec<f64> = (0..128)
        .map(|i| (i as f64 - 63.5) / 128.0 * 24.0 / 360.0)
        .chain((0..128).map(|i| i as f64 / 128.0))
        .map(|h: f64| h.rem_euclid(1.0))
        .collect();
    let codes: Vec<[f64; 3]> = hues.iter().map(|h| quantized(code_of([*h, 0.6, 0.6]))).collect();
    let shapes: [&[[f32; 2]]; 4] = [
        &[[0.03, 0.9], [0.5, 0.2], [0.97, 0.6]],
        &[[0.0, 0.85], [0.3, 0.5], [0.8, 0.3]],
        &[[0.2, 0.3], [0.9, 0.8]],
        &[[0.0, 0.9], [0.5, 0.4], [1.0, 0.9]],
    ];
    for k in [CurveKind::HueHue, CurveKind::HueSat, CurveKind::HueLum] {
        for pts in shapes {
            let img = graded(&codes, one(k, pts));
            // it follows the curve on both sides of 0, and the curve is one there
            for (c, g) in codes.iter().zip(&img) {
                let d = far(*g, predicted(*c, k, pts));
                assert!(d < 0.004, "{k:?} {pts:?} at hue {:.4}: {d:.4}", axes(*c)[0]);
            }
            for e in [1e-4f32, 1e-3] {
                let (a, b) = (eval_curve(pts, e, true, 0.5), eval_curve(pts, 1.0 - e, true, 0.5));
                assert!((a - b).abs() < e * 40.0, "{k:?} {pts:?}: {a} and {b} on the two sides of 0");
            }
            // no step across 0: neighbours near red differ as neighbours do a little farther on
            let step = |i: usize| far([0, 1, 2].map(|c| img[i + 1][c] - img[i][c]), [0, 1, 2].map(|c| codes[i + 1][c] - codes[i][c]));
            let near: f64 = (60..67).map(step).fold(0.0, f64::max);
            let beside: f64 = (40..56).chain(72..88).map(step).fold(0.0, f64::max);
            assert!(near < beside * 2.0 + 0.004, "{k:?} {pts:?}: steps of {near:.4} at red, {beside:.4} beside it");
        }
        // the point at 1 is the point at 0
        let both = graded(&codes, one(k, &[[0.0, 0.8], [0.4, 0.4], [1.0, 0.8]]));
        let first = graded(&codes, one(k, &[[0.0, 0.8], [0.4, 0.4]]));
        for (a, b) in both.iter().zip(&first) {
            assert!(far(*a, *b) < 0.002, "{k:?}: {a:?} and {b:?}");
        }
    }
}

/// A black that is one by a step of 8 bits has no hue and no saturation, whatever its channels differ by: hue curves leave it as it is. From two such steps on
/// a colour is what it is by formula, as it was.
#[test]
fn a_black_is_no_colour() {
    let hues = (0..12).map(|i| i as f64 / 12.0);
    let at = |v: f64, s: f64| hues.clone().map(move |h| code_of([h, s, v / 255.0])).collect::<Vec<_>>();
    // noise of floats, the last bits of a small number, and colours that are black in 8 bits
    let mut blacks = vec![[0.0; 3], [6e-8, 0.0, 0.0], [0.0, 1e-7, -1e-7], [2e-8, 3e-8, 1e-7], [1e-6, 2e-7, 0.0], [0.0, 0.0, 1e-5]];
    blacks.extend(at(0.3, 1.0).into_iter().chain(at(0.98, 1.0)).chain(at(0.98, 0.4)));
    assert!(blacks.iter().skip(1).any(|c| axes(*c)[1] > 0.9), "by the formula alone they are saturated");
    let dark: Vec<[f64; 3]> = at(2.1, 0.9).into_iter().chain(at(4.0, 0.9)).chain(at(12.0, 0.5)).chain(at(80.0, 0.7)).collect();
    use CurveKind::*;
    for (k, pts) in [
        (HueLum, vec![[0.0, 1.0], [0.5, 1.0], [1.0, 1.0]]),
        (HueSat, vec![[0.0, 1.0], [0.5, 1.0], [1.0, 1.0]]),
        (HueHue, vec![[0.0, 1.0], [0.5, 1.0], [1.0, 1.0]]),
        // (nothing at no saturation)
        (SatLum, vec![[0.0, 0.5], [0.3, 1.0], [1.0, 1.0]]),
    ] {
        for (c, q) in blacks.iter().zip(graded_frame(float_frame(&blacks), blacks.len(), one(k, &pts))) {
            assert!((0..3).all(|i| (c[i] - q[i]).abs() < 3e-5), "{k:?}: the black {c:?} became {q:?}");
        }
        for (c, q) in dark.iter().zip(graded_frame(float_frame(&dark), dark.len(), one(k, &pts))) {
            let want = predicted(*c, k, &pts);
            assert!((0..3).all(|i| (want[i] - q[i]).abs() < 2e-3), "{k:?}: {c:?} became {q:?}, not {want:?}");
        }
    }
}
