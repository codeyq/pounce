//! What is laid over the picture, and what is read of it (tier B of scope, cm-hdr-hlg): the bands of false colour by the table of the interface (C-46a, written out
//! here), focus peaking by its threshold and colour, the gamut warning pixel for pixel against the counter, the light of patches, HLG on a screen of SDR.
mod scopes_support;
use pn_color::*;
use pn_gpu::*;
use pn_media::Image;
use pn_render::scopes::{AnalyzeOpts, Source, measure};
use pn_render::viewer::*;
use pn_render::*;
use scopes_support::*;

fn full(w: u32, h: u32) -> ViewerParams {
    let mut p = ViewerParams::new([0.0, 0.0, w as f32, h as f32], [0.0, 0.0, w as f32, h as f32]);
    p.hdr = HdrPreview::Clip;
    p
}
fn draw(src: &Source, p: &ViewerParams, w: u32, h: u32, f: Fmt) -> Image {
    let q = &gpu().main;
    let t = q.texture(w, h, f);
    let mut cmd = q.cmd("viewer");
    cmd.render("clear", &[Target::clear(&t, [0.0; 4])], |_| {});
    Viewer::new().draw(&mut cmd, q, src, None, p, &t).unwrap();
    cmd.commit().wait().unwrap();
    read_image(q, &t, "display-p3").unwrap()
}
/// A colour of sRGB in codes of the target.
fn of_srgb(hex: u32) -> [f32; 3] {
    let c = [hex >> 16 & 255, hex >> 8 & 255, hex & 255].map(|v| Transfer::Srgb.decode(v as f64 / 255.0));
    Gamut::Rec709.to(Gamut::P3D65).apply(c).map(|v| Transfer::Srgb.encode(v) as f32)
}
/// C-46a: where a band begins in percent of the signal and in stops from mid grey, and its colour (none: the picture).
const BANDS: [(f64, f64, Option<u32>); 11] = [
    (f64::MIN, f64::MIN, Some(0x4B2A6B)),
    (0.0, -6.0, Some(0x3D55B8)),
    (2.5, -4.0, Some(0x3F86A8)),
    (10.0, -2.0, None),
    (38.0, -0.5, Some(0x58B368)),
    (42.0, 0.5, None),
    (52.0, 1.0, Some(0xE7A0B4)),
    (58.0, 1.5, None),
    (78.0, 3.0, Some(0xE6D15A)),
    (90.0, 4.5, Some(0xEB8B3E)),
    (99.0, 6.0, Some(0xE2463C)),
];
/// scope-exposure-aids, criterion: the colour of every code value is that of the table, by percent and by stops.
#[test]
fn bands_are_those_of_the_table() {
    let n = 1024u32;
    // by percent: every code of ten bits (0 is clipped black, "0 and below")
    let src = source(tex16(n, 4, |x, _| [x as f32 / 1023.0; 3]), "rec709");
    let plain = draw(&src, &full(n, 4), n, 4, fmt::RGBA16F);
    let mut seen = [0usize; 11];
    let mut p = full(n, 4);
    p.false_color = Some(FalseColor::Display);
    let got = draw(&src, &p, n, 4, fmt::RGBA16F);
    for x in 0..n as usize {
        let percent = half::f16::from_f32(x as f32 / 1023.0).to_f64() * 100.0;
        let b = if x == 0 { 0 } else { BANDS.iter().rposition(|b| percent >= b.0 - 1e-9).unwrap() };
        // (a code may lie on a limit)
        if x > 0 && BANDS.iter().any(|b| (percent - b.0).abs() < 1e-3) {
            continue;
        }
        seen[b] += 1;
        let want = BANDS[b].2.map_or([plain.px[x][0]; 3], of_srgb);
        assert!((0..3).all(|k| (got.px[x][k] - want[k]).abs() < 3e-3), "code {x} ({percent:.2} %): {:?}, the table has {want:?}", got.px[x]);
    }
    assert!(seen.iter().all(|n| *n > 0), "{seen:?}");
    // by stops, of a picture that is not rendered: light of 18 % is the middle
    let stops = |x: u32| -9.0 + 14.0 * x as f64 / 1023.0;
    let sp = space("rec709");
    let src = Source { rendering: Rendering { drt: Drt::None, peak: 100.0, ..Default::default() }, ..source(tex16(n, 4, move |x, _| [sp.tf.encode(0.18 * stops(x).exp2()) as f32; 3]), "rec709") };
    let plain = draw(&src, &full(n, 4), n, 4, fmt::RGBA16F);
    p.false_color = Some(FalseColor::Stops);
    let got = draw(&src, &p, n, 4, fmt::RGBA16F);
    let mut seen = [0usize; 11];
    for x in 0..n as usize {
        let code = half::f16::from_f64(sp.tf.encode(0.18 * stops(x as u32).exp2())).to_f64();
        let s = (sp.tf.decode(code) / 0.18).log2();
        if BANDS.iter().any(|b| (s - b.1).abs() < 0.01) {
            continue;
        }
        let b = BANDS.iter().rposition(|b| s >= b.1).unwrap();
        seen[b] += 1;
        let want = BANDS[b].2.map_or([plain.px[x][0]; 3], of_srgb);
        assert!((0..3).all(|k| (got.px[x][k] - want[k]).abs() < 4e-3), "{s:.3} stops: {:?}, the table has {want:?}", got.px[x]);
    }
    assert!(seen[..10].iter().all(|n| *n > 0), "{seen:?}");
}
/// The bands of a camera: clipped where its curve ends, near it a stop below, its highlights from three stops at the latest; every code of the recording, shown without a
/// rendering, is painted as its stop says, and the legend gives the codes of the camera. What is no log has the bands of stops.
#[test]
fn bands_of_a_camera_are_by_its_codes() {
    let n = 1024u32;
    // published: where 18 % grey is recorded, and the code that the sensor clips at
    for (id, grey, clip) in [("slog3-sgamut3cine", 0.4106, 12.0), ("nlog", 0.3638, 12.5), ("dlog-dgamut", 0.3988, 9.0), ("applelog", 0.4883, 11.0)] {
        let tf = space(id).tf;
        let top = (clip / 0.18f64).log2();
        let st: Vec<f64> = BANDS.iter().enumerate().map(|(i, b)| match i { 8 => (top - 2.0).min(3.0), 9 => top - 1.0, 10 => top, _ => b.1 }).collect();
        assert!((tf.encode(0.18) - grey).abs() < 2e-3, "{id}: {}", tf.encode(0.18));
        // the light of every code, as a screen without a rendering has it
        let sp = space("rec709");
        let light = move |x: u32| tf.decode(x as f64 / 1023.0);
        let src = Source { rendering: Rendering { drt: Drt::None, peak: 100.0, ..Default::default() }, ..source(tex16(n, 4, move |x, _| [sp.tf.encode(light(x).max(0.0)) as f32; 3]), "rec709") };
        let mut p = full(n, 4);
        let plain = draw(&src, &p, n, 4, fmt::RGBA16F);
        (p.false_color, p.camera) = (Some(FalseColor::Camera), Some(tf));
        let got = draw(&src, &p, n, 4, fmt::RGBA16F);
        let mut seen = [0usize; 11];
        for x in 0..n as usize {
            let l = sp.tf.decode(half::f16::from_f64(sp.tf.encode(light(x as u32).max(0.0))).to_f64());
            let s = (l / 0.18).log2();
            if l <= 0.0 || st.iter().any(|b| (s - b).abs() < 0.012) {
                continue;
            }
            let b = st.iter().rposition(|b| s >= *b).unwrap();
            seen[b] += 1;
            let want = BANDS[b].2.map_or([plain.px[x][0]; 3], of_srgb);
            assert!((0..3).all(|k| (got.px[x][k] - want[k]).abs() < 6e-3), "{id}, code {x} ({s:.2} stops): {:?}, the table has {want:?}", got.px[x]);
        }
        assert!(seen[3..].iter().all(|n| *n > 0), "{id}: {seen:?}");
        // the legend: stops and codes of the camera
        let (z, _) = FalseColor::Camera.zones_of(sp, &src.rendering, Some(tf));
        let code = |s: f64| (tf.encode(0.18 * s.exp2()) * 100.0).round();
        assert!(z[10].range.ends_with(&format!("· ≥ {} %", code(top))) && z[4].range.ends_with(&format!("· {}–{} %", code(-0.5), code(0.5))), "{id}: {} {}", z[10].range, z[4].range);
    }
    let r = Rendering { drt: Drt::None, peak: 100.0, ..Default::default() };
    for camera in [None, Some(space("rec709").tf)] {
        assert_eq!(FalseColor::Camera.zones_of(space("rec709"), &r, camera), FalseColor::Stops.zones(space("rec709"), &r));
    }
}
/// Peaking paints its colour where the edge is as steep as the threshold says, and nowhere else.
#[test]
fn peaking_has_its_threshold_and_colour() {
    for s in [0.0f32, 0.25, 0.5, 0.8, 1.0] {
        // an edge of `h` has half of it as its Sobel magnitude (an eighth of four times)
        let threshold = 0.16 * (1.0 - s).powf(1.6) + 0.01;
        for (colour, hex) in [([1.0f32, 0.0, 0.0], 0xFF0000u32), ([0.0, 1.0, 0.0], 0x00FF00), ([1.0, 1.0, 1.0], 0xFFFFFF)] {
            for (k, on) in [(0.93f32, false), (1.07, true)] {
                let h = 2.0 * threshold * k;
                let src = source(tex16(64, 16, move |x, _| [if x < 32 { 0.4 } else { 0.4 + h }; 3]), "display-p3");
                let mut p = full(64, 16);
                let plain = draw(&src, &p, 64, 16, fmt::RGBA16F);
                p.peaking = Some(Peaking { color: colour, sensitivity: s, desaturate: false });
                let got = draw(&src, &p, 64, 16, fmt::RGBA16F);
                let want = of_srgb(hex);
                for x in 0..64usize {
                    let (a, b) = (plain.px[8 * 64 + x], got.px[8 * 64 + x]);
                    let painted = (x == 31 || x == 32) && on;
                    assert!(if painted { (0..3).all(|c| (b[c] - want[c]).abs() < 4e-3) } else { a == b }, "sensitivity {s}, an edge of {h}: at {x} {b:?}");
                }
            }
        }
    }
}
/// scope-gamut, criterion: as many pixels are flagged as the counter says, to the pixel, of random colours in a wide container.
#[test]
fn flagged_pixels_are_the_count() {
    let (w, h) = (256u32, 256u32);
    let mut r = 5u32;
    let mut next = || {
        r = r.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (r >> 16) as f32 / 65535.0
    };
    let v: Vec<[f32; 3]> = (0..w * h).map(|_| { let g = 0.2 + 0.6 * next(); let s = next() * 0.35; [g + (next() - 0.5) * s, g + (next() - 0.5) * s, g + (next() - 0.5) * s] }).collect();
    let src = source(tex16(w, h, |x, y| v[(y * w + x) as usize]), "rec2020");
    let m = measure(&gpu().main, &src, &AnalyzeOpts::default()).unwrap();
    for (limit, pct) in [(Gamut::Rec709, m.gamut.outside_709_pct), (Gamut::P3D65, m.gamut.outside_p3_pct)] {
        let mut p = full(w, h);
        let plain = draw(&src, &p, w, h, fmt::RGBA16F);
        p.warnings = Warnings { gamut: Some(limit), ..Default::default() };
        let got = draw(&src, &p, w, h, fmt::RGBA16F);
        let flagged = plain.px.iter().zip(&got.px).filter(|(a, b)| a != b).count();
        let counted = (pct as f64 / 100.0 * (w * h) as f64).round() as usize;
        assert!(flagged == counted && flagged > 300 && flagged < (w * h) as usize * 9 / 10, "{limit:?}: {flagged} flagged, {counted} counted");
    }
}
/// The same of what is illegal, crushed and clipped, of SDR and of HDR made for a peak: what is flagged is what is counted, each alone.
#[test]
fn limits_that_are_flagged_are_the_count() {
    let (w, h) = (256u32, 256u32);
    let mut r = 9u32;
    let mut next = || {
        r = r.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (r >> 16) as f32 / 65535.0
    };
    // many near the limits, on both sides of them
    let v: Vec<[f32; 3]> = (0..w * h)
        .map(|_| {
            let near = [0.0, 0.0015, 1.0, 0.9985, 0.4, 0.7518 * 0.9985][(next() * 5.999) as usize];
            [0; 3].map(|_| near + (next() - 0.5) * 0.004)
        })
        .collect();
    for (id, peak) in [("rec709", 100.0f32), ("pq", 1000.0), ("hlg", 1000.0)] {
        let src = Source { rendering: Rendering { peak, ..Default::default() }, ..source(tex16(w, h, |x, y| v[(y * w + x) as usize]), id) };
        let m = measure(&gpu().main, &src, &AnalyzeOpts::default()).unwrap().gamut;
        let plain = draw(&src, &full(w, h), w, h, fmt::RGBA16F);
        let flagged = |k: Warnings| {
            let mut p = full(w, h);
            p.warnings = k;
            let got = draw(&src, &p, w, h, fmt::RGBA16F);
            plain.px.iter().zip(&got.px).filter(|(a, b)| a != b).count()
        };
        let count = |pct: f32| (pct as f64 / 100.0 * (w * h) as f64).round() as usize;
        let [crushed, clipped] = pn_render::scopes::limits(space(id), peak);
        // the top of the signal, in HDR the code of the peak of the display (HLG has it at its end)
        let top = if id == "pq" { pn_color::nits_to_pq(peak as f64) } else { 1.0 };
        assert!((crushed - 0.0015).abs() < 1e-6 && (clipped as f64 - 0.9985 * top).abs() < 2e-5, "{id}: {crushed} {clipped}, the top is {top}");
        let own = |f: &dyn Fn(&[f32; 3]) -> bool| v.iter().filter(|c| f(&c.map(|x| half::f16::from_f32(x).to_f32()))).count();
        let most = |c: &[f32; 3]| c[0].max(c[1]).max(c[2]);
        let cases = [
            ("crushed", Warnings { shadows: true, ..Default::default() }, count(m.crushed_pct), own(&|c| most(c) <= crushed)),
            ("clipped", Warnings { highlights: true, ..Default::default() }, count(m.clipped_pct), own(&|c| most(c) >= clipped)),
            ("illegal", Warnings { illegal: true, ..Default::default() }, usize::MAX, own(&|c| c.iter().any(|x| *x < -pn_render::scopes::ILLEGAL || *x > 1.0 + pn_render::scopes::ILLEGAL))),
        ];
        for (what, k, counted, own) in cases {
            let n = flagged(k);
            assert!(n == own && n > 1000 && (counted == usize::MAX || counted == own), "{id}, {what}: {n} flagged, {counted} counted, {own} are");
        }
        let (below, above) = (own(&|c| c.iter().any(|x| *x < -pn_render::scopes::ILLEGAL)), own(&|c| c.iter().any(|x| *x > 1.0 + pn_render::scopes::ILLEGAL)));
        assert_eq!((count(m.below_pct), count(m.above_pct)), (below, above), "{id}");
    }
}
/// scope-hdr, criterion: patches of 100, 203, 1000 and 4000 nits read within half a percent, the brightest pixel and the average.
#[test]
fn patches_read_their_nits() {
    for nits in [100.0, 203.0, 1000.0, 4000.0] {
        let code = half::f16::from_f64(nits_to_pq(nits)).to_f64();
        let src = Source { rendering: Rendering { peak: 10_000.0, ..Default::default() }, ..source(tex16(64, 64, move |_, _| [code as f32; 3]), "pq") };
        let m = measure(&gpu().main, &src, &AnalyzeOpts::default()).unwrap();
        let want = pq_to_nits(code);
        for (what, got) in [("brightest", m.light.as_ref().unwrap().max_nits), ("average", m.light.as_ref().unwrap().average_nits)] {
            assert!((got as f64 / nits - 1.0).abs() < 0.005 && (got as f64 / want - 1.0).abs() < 0.005, "{what} of {nits}: {got}");
        }
    }
}
/// cm-hdr-hlg: a screen of SDR shows HLG with its highlights rolled off: greys of SDR keep their light, what is brighter stays apart and below white.
#[test]
fn hlg_is_rolled_off_on_a_screen_of_sdr() {
    let n = 256u32;
    for id in ["hlg", "pq"] {
        let peak = 1000.0f32;
        let sp = space(id);
        let nits = |x: u32| 10f64.powf(-1.0 + 4.0 * x as f64 / (n - 1) as f64);
        let src = Source { rendering: Rendering { peak, ..Default::default() }, ..source(tex16(n, 4, move |x, _| [pn_render::scopes::signal_of_nits(sp, peak, nits(x)) as f32; 3]), id) };
        let mut p = full(n, 4);
        p.hdr = HdrPreview::RollOff;
        let got = draw(&src, &p, n, 4, fmt::RGBA16F);
        let light: Vec<f64> = (0..n as usize).map(|x| Transfer::Srgb.decode(got.px[x][1] as f64) * 203.0).collect();
        for x in 0..n as usize {
            let want = nits(x as u32);
            assert!(light[x] <= 203.5, "{id}: {want:.0} nits are {:.1}", light[x]);
            if want < 60.0 {
                assert!((light[x] - want).abs() < 0.03 * want + 0.02, "{id}: {want:.1} nits are {:.2}", light[x]);
            }
        }
        assert!(light.windows(2).all(|w| w[1] >= w[0] - 0.05), "{id}: rises");
        let at = |nits: f64| light[((nits.log10() + 1.0) / 4.0 * (n - 1) as f64).round() as usize];
        assert!(at(400.0) - at(203.0) > 8.0 && at(1000.0) - at(400.0) > 3.0, "{id}: {:.0} {:.0} {:.0}", at(203.0), at(400.0), at(1000.0));
    }
}
