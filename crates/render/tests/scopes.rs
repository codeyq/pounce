//! Scopes against synthetic pictures with known answers; contact sheets with POUNCE_SHEETS=<dir>.
mod scopes_support;
use pn_color::*;
use pn_gpu::*;
use pn_render::scopes::*;
use pn_render::*;
use scopes_support::*;

#[test]
fn contact_sheets() {
    let Some(dir) = std::env::var_os("POUNCE_SHEETS").map(std::path::PathBuf::from) else { return };
    let q = &gpu().main;
    let (w, h) = (1280u32, 720u32);
    let uv = |x: u32, y: u32| ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
    for (name, t) in [
        (
            "picture",
            tex16(w, h, |x, y| {
                let (u, v) = uv(x, y);
                picture(u, v)
            }),
        ),
        (
            "bars",
            tex10(w, h, |x, y| {
                let (u, v) = uv(x, y);
                bars(u, v)
            }),
        ),
    ] {
        let small = tex16(480, 270, |x, y| {
            let (u, v) = ((x as f32 + 0.5) / 480.0, (y as f32 + 0.5) / 270.0);
            if name == "bars" { bars(u, v) } else { picture(u, v) }
        });
        let src = source(t, "rec709");
        let mut cells = vec![(name.to_string(), show(&small))];
        for k in SCOPES {
            cells.push((format!("{k:?}"), render_to_image(q, &src, k, &ScopeStyle::default(), &AnalyzeOpts::default(), 480, 320).unwrap()));
        }
        cells.push((
            "Vectorscope 2x".into(),
            render_to_image(
                q,
                &src,
                Scope::Vectorscope,
                &ScopeStyle { zoom: 2.0, ..Default::default() },
                &AnalyzeOpts::default(),
                480,
                320,
            )
            .unwrap(),
        ));
        for (label, k, st) in [
            ("10-bit, neutral", Scope::RgbParade, ScopeStyle { scale: Scale::Code10, colorize: false, ..Default::default() }),
            ("stops", Scope::Waveform, ScopeStyle { scale: Scale::Stops, ..Default::default() }),
            ("intensity 4", Scope::Waveform, ScopeStyle { intensity: 4.0, ..Default::default() }),
        ] {
            cells.push((label.into(), render_to_image(q, &src, k, &st, &AnalyzeOpts::default(), 480, 320).unwrap()));
        }
        sheet(&dir.join(format!("scopes_{name}.png")), &cells, 4);
        let big: Vec<_> = [Scope::Waveform, Scope::RgbOverlay, Scope::RgbParade, Scope::Vectorscope]
            .into_iter()
            .map(|k| (format!("{k:?}"), render_to_image(q, &src, k, &ScopeStyle::default(), &AnalyzeOpts::default(), 800, 520).unwrap()))
            .collect();
        sheet(&dir.join(format!("scopes_{name}_big.png")), &big, 2);
    }
    // PQ and HLG scales
    let hdr = |id: &'static str| {
        tex16(w, h, move |x, y| {
            let (u, v) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            let nits = picture(u, v)
                .map(|c| Transfer::Gamma24.decode(c as f64) * 203.0 * if ((u - 0.76) * 1.78).hypot(v - 0.2) < 0.12 { 4.4 } else { 1.0 });
            let l = Gamut::Rec709.to(Gamut::Rec2020).apply(nits);
            if id == "pq" {
                l.map(|n| nits_to_pq(n) as f32)
            } else {
                hlg_scene(l, 1000.0, Gamut::Rec2020.luma()).map(|e| hlg_oetf(e) as f32)
            }
        })
    };
    let mut cells = vec![];
    for id in ["pq", "hlg"] {
        let src = source(hdr(id), id);
        for k in [Scope::Waveform, Scope::RgbParade, Scope::Vectorscope, Scope::Histogram, Scope::Cie1931] {
            cells.push((
                format!("{id} {k:?}"),
                render_to_image(q, &src, k, &ScopeStyle::default(), &AnalyzeOpts::default(), 480, 320).unwrap(),
            ));
        }
    }
    sheet(&dir.join("scopes_hdr.png"), &cells, 5);
}

// ------------------------------------------------------------------ correctness
fn run(src: &Source, want: &[Scope], o: &AnalyzeOpts) -> Analysis {
    let mut cmd = gpu().main.cmd("t");
    let a = analyze(&mut cmd, &gpu().main, src, want, o).unwrap();
    cmd.commit().wait().unwrap();
    while !a.is_ready() {
        std::thread::yield_now();
    }
    a
}
fn picture_of(a: &Analysis, k: Scope, st: &ScopeStyle, w: u32, h: u32) -> pn_media::Image {
    let mut cmd = gpu().main.cmd("t");
    let t = a.draw(&mut cmd, &gpu().main, k, st, w, h).unwrap();
    cmd.commit().wait().unwrap();
    show(&t)
}
/// Intensity centroid of a region (x, y in pixels) and its total.
fn centroid(i: &pn_media::Image, x0: u32, y0: u32, x1: u32, y1: u32) -> (f32, f32, f32) {
    let (mut s, mut sx, mut sy) = (0.0, 0.0, 0.0);
    for y in y0..y1.min(i.h) {
        for x in x0..x1.min(i.w) {
            let v = i.px[(y * i.w + x) as usize][3];
            s += v;
            sx += v * (x as f32 + 0.5);
            sy += v * (y as f32 + 0.5);
        }
    }
    (sx / s.max(1e-9), sy / s.max(1e-9), s)
}
fn plain() -> ScopeStyle {
    ScopeStyle { range: [0.0, 1.0], colorize: false, ..Default::default() }
}
#[test]
fn waveform_positions_are_exact() {
    // one 10-bit code per image row of the scope
    for code in [0u32, 1, 64, 255, 512, 700, 940, 1022, 1023] {
        let v = code as f32 / 1023.0;
        let st = ScopeStyle { range: [-0.1, 1.1], ..plain() };
        for t in [tex10(64, 32, |_, _| [v; 3]), tex16(64, 32, |_, _| [v; 3])] {
            let a = run(&source(t, "rec709"), &[Scope::Waveform, Scope::RgbParade], &AnalyzeOpts::default());
            let h = 1228;
            for k in [Scope::Waveform, Scope::RgbOverlay, Scope::RgbParade] {
                let i = picture_of(&a, k, &st, 64, h);
                let (_, y, s) = centroid(&i, 0, 0, 64, h);
                let want = (1.1 - v) / 1.2 * h as f32;
                assert!(s > 1.0 && (y - want).abs() < 0.6, "{k:?} code {code}: {y} vs {want}");
                // nothing anywhere else
                let off: f32 = (0..h).filter(|r| (*r as f32 + 0.5 - want).abs() > 3.0).map(|r| i.px[(r * 64 + 32) as usize][3]).sum();
                assert_eq!(off, 0.0);
            }
        }
    }
    // a ramp draws a straight diagonal
    let (w, h) = (1024u32, 600u32);
    let a = run(&source(tex10(w, 64, |x, _| [x as f32 / 1023.0; 3]), "rec709"), &[Scope::Waveform], &AnalyzeOpts::default());
    let i = picture_of(&a, Scope::Waveform, &plain(), w, h);
    for x in (0..w).step_by(37) {
        let (_, y, _) = centroid(&i, x, 0, x + 1, h);
        let want = (1.0 - x as f32 / 1023.0) * h as f32;
        assert!((y - want).abs() < 1.2, "{x}: {y} {want}");
    }
    // parade panes: each channel in its own third, Cb/Cr around the middle
    let a = run(&source(tex10(90, 32, |_, _| [0.2, 0.5, 0.9]), "rec709"), &[Scope::RgbParade, Scope::YcbcrParade], &AnalyzeOpts::default());
    let i = picture_of(&a, Scope::RgbParade, &plain(), 300, 1000);
    for (n, v) in [0.2f32, 0.5, 0.9].into_iter().enumerate() {
        let (_, y, _) = centroid(&i, n as u32 * 100 + 8, 0, n as u32 * 100 + 90, 1000);
        assert!((y - (1.0 - v) * 1000.0).abs() < 1.5, "pane {n}: {y}");
    }
    let yc = ycbcr(space("rec709"), [0.2, 0.5, 0.9]);
    let i = picture_of(&a, Scope::YcbcrParade, &plain(), 300, 1000);
    for (n, v) in [yc[0], yc[1] + 0.5, yc[2] + 0.5].into_iter().enumerate() {
        let (_, y, _) = centroid(&i, n as u32 * 100 + 8, 0, n as u32 * 100 + 90, 1000);
        assert!((y - (1.0 - v as f32) * 1000.0).abs() < 1.5, "YCbCr pane {n}: {y}");
    }
}
#[test]
fn vectorscope_targets_land_on_bars() {
    let size = 900u32;
    for id in ["rec709", "rec2020", "pq"] {
        for amp in [0.75f32, 1.0] {
            for (n, c) in [[1., 0., 0.], [1., 1., 0.], [0., 1., 0.], [0., 1., 1.], [0., 0., 1.], [1., 0., 1.]].into_iter().enumerate() {
                let a = run(&source(tex16(32, 32, |_, _| c.map(|v: f32| v * amp)), id), &[Scope::Vectorscope], &AnalyzeOpts::default());
                let i = picture_of(&a, Scope::Vectorscope, &ScopeStyle::default(), size, size);
                let (x, y, s) = centroid(&i, 0, 0, size, size);
                let yc = ycbcr(space(id), c.map(|v| (v * amp) as f64));
                let want = vector_at(1.0, yc[1] as f32, yc[2] as f32).map(|v| v * size as f32);
                assert!(s > 0.5 && (x - want[0]).abs() < 1.0 && (y - want[1]).abs() < 1.0, "{id} {amp} {n}: {x} {y} vs {want:?}");
                // in the middle of the matching graticule box
                let g = a.graticule(Scope::Vectorscope, &ScopeStyle::default(), size as f32, size as f32);
                let boxes: Vec<&Mark> =
                    g.marks.iter().filter(|m| m.kind == MarkKind::Box && m.size == if amp < 1.0 { 7.0 } else { 9.0 }).collect();
                assert_eq!(boxes.len(), 6);
                assert!(
                    boxes.iter().any(|m| (m.at[0] * size as f32 - x).hypot(m.at[1] * size as f32 - y) < 1.2),
                    "{id} {amp} {n}: spot outside its target box"
                );
            }
        }
    }
    // HLS: saturation is 100 % whatever the amplitude, hues land on their targets
    for c in [[0.75f32, 0., 0.], [1., 1., 0.], [0., 0.4, 0.], [0., 1., 1.], [0., 0., 0.2], [1., 0., 1.]] {
        let k = Scope::VectorscopeHls;
        let a = run(&source(tex16(32, 32, |_, _| c), "rec709"), &[k], &AnalyzeOpts::default());
        let (x, y, _) = centroid(&picture_of(&a, k, &ScopeStyle::default(), size, size), 0, 0, size, size);
        let g = a.graticule(k, &ScopeStyle::default(), size as f32, size as f32);
        assert_eq!(g.marks.len(), 6);
        assert!(g.marks.iter().any(|m| (m.at[0] * size as f32 - x).hypot(m.at[1] * size as f32 - y) < 1.2), "{c:?}: {x} {y}");
    }
    // dark pixels can be left out
    let t = tex16(32, 32, |x, _| if x < 16 { [0.05, 0.0, 0.0] } else { [0.0, 0.0, 0.9] });
    let a = run(&source(t, "rec709"), &[Scope::Vectorscope], &AnalyzeOpts { min_luma: Some(0.04), ..Default::default() });
    let (x, _, _) = centroid(&picture_of(&a, Scope::Vectorscope, &plain(), 400, 400), 0, 0, 400, 400);
    assert!((x - vector_at(1.0, ycbcr(space("rec709"), [0.0, 0.0, 0.9])[1] as f32, 0.0)[0] * 400.0).abs() < 1.0);
    // neutral sits in the centre, 2x zoom doubles distances
    let a = run(&source(tex16(32, 32, |x, _| [x as f32 / 31.0; 3]), "rec709"), &[Scope::Vectorscope], &AnalyzeOpts::default());
    let (x, y, _) = centroid(&picture_of(&a, Scope::Vectorscope, &plain(), 400, 400), 0, 0, 400, 400);
    assert!((x - 200.0).abs() < 1.0 && (y - 200.0).abs() < 1.0);
    let z = |k| vector_at(k, 0.1, 0.05).map(|v| v - 0.5);
    assert!((z(2.0)[0] - 2.0 * z(1.0)[0]).abs() < 1e-6 && (z(2.0)[1] - 2.0 * z(1.0)[1]).abs() < 1e-6);
}
#[test]
fn cie_primaries_land_exactly() {
    let size = 800u32;
    for id in ["rec709", "display-p3", "rec2020"] {
        let (r, g, b, w) = space(id).gamut.primaries();
        for (c, p) in [([0.7, 0.0, 0.0], r), ([0.0, 0.7, 0.0], g), ([0.0, 0.0, 0.7], b), ([0.5, 0.5, 0.5], w)] {
            for (k, uv) in [(Scope::Cie1931, false), (Scope::Cie1976, true)] {
                let a = run(&source(tex16(32, 32, |_, _| c), id), &[k], &AnalyzeOpts::default());
                let i = picture_of(&a, k, &ScopeStyle::default(), size, size);
                let (x, y, _) = centroid(&i, 0, 0, size, size);
                let xy = [p.0 as f32, p.1 as f32];
                let want = CieView::new(uv, size as f32, size as f32).at(if uv { xy_to_uv(xy) } else { xy }).map(|v| v * size as f32);
                assert!((x - want[0]).abs() < 1.1 && (y - want[1]).abs() < 1.1, "{id} {c:?} {k:?}: {x} {y} vs {want:?}");
            }
        }
    }
    // the spectral locus of the table: well-known points
    let l = locus(false);
    let p = |nm: usize| l[(nm - 380) / 5];
    for (nm, x, y) in [(460, 0.1440, 0.0297), (520, 0.0743, 0.8338), (580, 0.5125, 0.4866), (700, 0.7347, 0.2653)] {
        assert!((p(nm)[0] - x).abs() < 2e-4 && (p(nm)[1] - y).abs() < 2e-4, "{nm} {:?}", p(nm));
    }
}
#[test]
fn numbers_match_a_cpu_reference() {
    let (w, h) = (320u32, 200u32);
    let px = |x: u32, y: u32| picture((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
    for t in [tex10(w, h, px), tex16(w, h, px)] {
        let img = read_image(&gpu().main, &t, "rec709").unwrap();
        let s = measure(&gpu().main, &source(t, "rec709"), &AnalyzeOpts { step: 1, ..Default::default() }).unwrap();
        assert_eq!(s.samples, (w * h) as u64);
        let k = luma_weights(space("rec709"));
        for (c, got) in [&s.luma, &s.r, &s.g, &s.b].into_iter().enumerate() {
            let mut v: Vec<f32> = img.px.iter().map(|p| if c == 0 { (0..3).map(|i| p[i] * k[i] as f32).sum() } else { p[c - 1] }).collect();
            v.sort_by(f32::total_cmp);
            let at = |q: f64| v[(q * (v.len() - 1) as f64).round() as usize];
            let mean = v.iter().map(|x| *x as f64).sum::<f64>() / v.len() as f64;
            for (n, a, b) in [
                ("min", got.min, v[0]),
                ("max", got.max, v[v.len() - 1]),
                ("p01", got.p01, at(0.01)),
                ("p05", got.p05, at(0.05)),
                ("median", got.median, at(0.5)),
                ("p95", got.p95, at(0.95)),
                ("p99", got.p99, at(0.99)),
                ("mean", got.mean, mean as f32),
            ] {
                assert!((a - b).abs() < 1e-3, "channel {c} {n}: {a} vs {b}");
            }
            // the histogram is the exact count of rounded codes
            let mut hist = vec![0u32; 1024];
            for x in &v {
                hist[((x * 1023.0 + 0.5).floor().clamp(0.0, 1023.0)) as usize] += 1;
            }
            let diff: u32 = s.histogram.iter().zip(&hist).map(|(a, b)| a[c].abs_diff(*b)).sum();
            assert!(diff <= 8, "channel {c}: {diff} counts differ");
        }
    }
    // saturation, cast and skin, for both matrices
    let t = tex16(w, h, px);
    for id in ["rec709", "rec2020"] {
        let img = read_image(&gpu().main, &t, id).unwrap();
        let c = measure(&gpu().main, &source(t.clone(), id), &AnalyzeOpts { step: 1, ..Default::default() }).unwrap().color.unwrap();
        let (mut sat, mut cast, mut skin) = (vec![], [0f64; 2], vec![]);
        for p in &img.px {
            let (mx, mn) = (p[0].max(p[1]).max(p[2]), p[0].min(p[1]).min(p[2]));
            sat.push(if mx > 1e-4 { (mx - mn) / mx } else { 0.0 });
            let t = ycbcr(space(id), [p[0], p[1], p[2]].map(f64::from));
            cast = [cast[0] + t[1], cast[1] + t[2]];
            let e = t[2].atan2(t[1]).to_degrees() - SKIN_ANGLE as f64;
            if t[1].hypot(t[2]) > 0.03 && t[0] > 0.15 && t[0] < 0.9 && e.abs() < 25.0 {
                skin.push(e)
            }
        }
        sat.sort_by(f32::total_cmp);
        let n = img.px.len();
        let near = |a: f32, b: f64, tol: f64, what: &str| assert!((a as f64 - b).abs() < tol, "{id} {what}: {a} vs {b}");
        near(c.saturation_mean, sat.iter().sum::<f32>() as f64 / n as f64, 1e-3, "mean saturation");
        near(c.saturation_p95, sat[((n - 1) as f64 * 0.95).round() as usize] as f64, 3e-3, "saturation p95");
        near(c.cast_cb, cast[0] / n as f64, 3e-4, "Cb");
        near(c.cast_cr, cast[1] / n as f64, 3e-4, "Cr");
        near(c.skin_pct, skin.len() as f64 / n as f64 * 100.0, 0.02, "skin share");
        near(c.skin_hue_error.unwrap(), skin.iter().sum::<f64>() / skin.len() as f64, 0.05, "skin hue");
        // the same from a picture on the CPU
        let m = measure_image(&gpu().main, &img, 100.0).unwrap();
        assert!((m.luma.median - measure(&gpu().main, &source(t.clone(), id), &AnalyzeOpts::default()).unwrap().luma.median).abs() < 2e-3);
        near(m.color.unwrap().saturation_mean, c.saturation_mean as f64, 1e-3, "CPU picture");
    }
    let odd = pn_media::Image { w: 1, h: 1, px: vec![[0.0; 4]], color_space: "no such space".into() };
    assert!(measure_image(&gpu().main, &odd, 100.0).is_err());
    let grey = measure(&gpu().main, &source(tex16(8, 8, |_, _| [0.5; 3]), "rec709"), &AnalyzeOpts::default()).unwrap().color.unwrap();
    assert!(grey.saturation_mean < 2e-3 && grey.skin_pct == 0.0 && grey.skin_hue_error.is_none() && grey.cast_cb.abs() < 1e-6);
    // subsampling keeps the statistics
    let big = tex16(1600, 900, |x, y| picture((x as f32 + 0.5) / 1600.0, (y as f32 + 0.5) / 900.0));
    let (a, b) = (
        measure(&gpu().main, &source(big.clone(), "rec709"), &AnalyzeOpts { step: 1, ..Default::default() }).unwrap(),
        measure(&gpu().main, &source(big, "rec709"), &AnalyzeOpts { step: 3, ..Default::default() }).unwrap(),
    );
    assert!((a.luma.mean - b.luma.mean).abs() < 2e-3 && (a.luma.median - b.luma.median).abs() < 4e-3 && (a.r.p95 - b.r.p95).abs() < 4e-3);
}
#[test]
fn clipping_gamut_and_light_are_counted() {
    // 10 % above, 20 % below, 70 % legal
    let t = tex16(100, 10, |x, _| {
        if x < 10 {
            [1.2, 0.5, 0.5]
        } else if x < 30 {
            [-0.1, 0.4, 0.4]
        } else {
            [0.5, 0.5, 0.5]
        }
    });
    let s = measure(&gpu().main, &source(t, "rec709"), &AnalyzeOpts::default()).unwrap();
    assert!((s.gamut.above_pct - 10.0).abs() < 1e-3 && (s.gamut.below_pct - 20.0).abs() < 1e-3, "{:?}", s.gamut);
    assert!((s.r.clipped_high_pct - 10.0).abs() < 1e-3 && (s.r.clipped_low_pct - 20.0).abs() < 1e-3 && s.g.clipped_low_pct == 0.0);
    assert!((s.r.max - 1.2).abs() < 1e-3 && (s.r.min + 0.1).abs() < 1e-3);
    // a P3 red and a 2020 green inside a Rec.2020 container
    let to = |g: Gamut, c: [f64; 3]| g.to(Gamut::Rec2020).apply(c).map(|v| Transfer::Gamma24.encode(v) as f32);
    let (p3, r2020, grey) = (to(Gamut::P3D65, [0.5, 0.0, 0.0]), to(Gamut::Rec2020, [0.0, 0.5, 0.0]), to(Gamut::Rec709, [0.4, 0.3, 0.2]));
    let t = tex16(100, 10, move |x, _| {
        if x < 25 {
            p3
        } else if x < 40 {
            r2020
        } else {
            grey
        }
    });
    let s = measure(&gpu().main, &source(t, "rec2020"), &AnalyzeOpts::default()).unwrap();
    assert!((s.gamut.outside_709_pct - 40.0).abs() < 0.01 && (s.gamut.outside_p3_pct - 15.0).abs() < 0.01, "{:?}", s.gamut);
    // light levels of PQ and HLG patches
    for id in ["pq", "hlg"] {
        let sp = space(id);
        let code = |n: f64| signal_of_nits(sp, 1000.0, n) as f32;
        let t = tex16(100, 10, move |x, _| {
            [code(if x < 5 {
                800.0
            } else if x < 50 {
                100.0
            } else {
                10.0
            }); 3]
        });
        let l = measure(&gpu().main, &source(t, id), &AnalyzeOpts::default()).unwrap().light.unwrap();
        assert!((l.max_nits / 800.0 - 1.0).abs() < 0.01 && (l.above_reference_pct - 5.0).abs() < 0.01, "{id} {l:?}");
        assert_eq!(l.white_nits, 203.0);
        assert!((l.average_nits / (0.05 * 800.0 + 0.45 * 100.0 + 0.5 * 10.0) - 1.0).abs() < 0.01, "{id} {l:?}");
    }
}
#[test]
fn region_of_interest_and_errors() {
    let t = tex16(200, 100, |x, _| if x < 100 { [0.2; 3] } else { [0.8; 3] });
    let q = &gpu().main;
    let m = |roi| measure(q, &source(t.clone(), "rec709"), &AnalyzeOpts { roi, ..Default::default() });
    assert!((m(Some([0.0, 0.0, 0.5, 1.0])).unwrap().luma.max - 0.2).abs() < 1e-3);
    assert!((m(Some([0.5, 0.2, 0.5, 0.5])).unwrap().luma.min - 0.8).abs() < 1e-3);
    assert_eq!(m(Some([0.25, 0.0, 0.5, 1.0])).unwrap().samples, 100 * 100);
    assert!(m(Some([0.0, 0.0, 0.0, 1.0])).is_err());
    // drawing something that was not analyzed is an error, not an empty picture
    let a = run(&source(t.clone(), "rec709"), &[Scope::Vectorscope], &AnalyzeOpts::default());
    let mut cmd = q.cmd("t");
    assert!(a.draw(&mut cmd, q, Scope::Waveform, &plain(), 64, 64).is_err());
    assert!(a.stats().is_none());
    // scopes that share counters cannot be analyzed together
    for pair in [[Scope::Cie1931, Scope::Cie1976], [Scope::Vectorscope, Scope::VectorscopeHls]] {
        assert!(analyze(&mut cmd, q, &source(t.clone(), "rec709"), &pair, &AnalyzeOpts::default()).is_err());
    }
}
#[test]
fn pixels_are_located_where_their_trace_is() {
    let c = [0.35f32, 0.6, 0.2];
    for id in ["rec709", "pq"] {
        for k in SCOPES {
            let a = run(&source(tex16(64, 32, |_, _| c), id), &[k], &AnalyzeOpts::default());
            let (w, h) = (360u32, 300u32);
            let i = picture_of(&a, k, &ScopeStyle::default(), w, h);
            for p in locate(k, &ScopeStyle::default(), space(id), 1000.0, c.map(|v| v as f64), 0.5, w as f32, h as f32) {
                let (x, y) = ((p[0] * w as f32) as i32, (p[1] * h as f32) as i32);
                let lit = (-2..=2).flat_map(|dy| (-2..=2).map(move |dx| (x + dx, y + dy))).any(|(x, y)| {
                    (0..w as i32).contains(&x) && (0..h as i32).contains(&y) && i.px[(y as u32 * w + x as u32) as usize][3] > 0.3
                });
                assert!(lit, "{id} {k:?}: nothing at {x} {y}");
            }
        }
    }
    let st = ScopeStyle::default();
    for v in [-0.05, 0.0, 0.3, 1.0] {
        assert!((waveform_value(&st, waveform_y(&st, v)) - v).abs() < 1e-6);
    }
}
#[test]
fn graticules_are_complete_and_readable() {
    for id in ["rec709", "rec2020", "pq", "hlg", "display-p3"] {
        for k in SCOPES {
            for scale in [Scale::Auto, Scale::Percent, Scale::Ire, Scale::Code10, Scale::Code8, Scale::Full10, Scale::Nits, Scale::Stops] {
                let g = graticule(k, &ScopeStyle { scale, ..Default::default() }, space(id), &rendering(1000.0), 400.0, 300.0);
                assert!(g.paths.len() >= 3 && g.labels.len() >= 3, "{id} {k:?} {scale:?}");
                assert!(g.paths.iter().flat_map(|p| &p.pts).all(|p| p[0].is_finite() && p[1].is_finite()));
                // labels of the vertical scale keep their distance
                if matches!(k, Scope::Waveform | Scope::RgbParade) {
                    let mut y: Vec<f32> = g.labels.iter().filter(|l| l.align[0] == 1.0).map(|l| l.at[1] * 300.0).collect();
                    y.sort_by(f32::total_cmp);
                    assert!(y.windows(2).all(|w| w[1] - w[0] >= 10.9), "{id} {scale:?} {y:?}");
                }
            }
        }
    }
    let find = |scale, id: &str, text: &str| {
        ticks(scale, space(id), &rendering(1000.0)).into_iter().find(|t| t.text.as_deref() == Some(text)).unwrap()
    };
    // signal positions of docs/design/ui-spec.md C-41 and C-43
    for (n, v) in [
        ("0.1", 0.0623),
        ("1", 0.1499),
        ("10", 0.2997),
        ("48", 0.4364),
        ("100", 0.5081),
        ("203", 0.5807),
        ("400", 0.6526),
        ("1000", 0.7518),
        ("4000", 0.9026),
    ] {
        assert!((find(Scale::Nits, "pq", n).v - v).abs() < 1e-4, "{n}");
    }
    assert_eq!((find(Scale::Nits, "pq", "203").level, find(Scale::Nits, "pq", "1000").level), (Level::Reference, Level::Limit));
    assert!((find(Scale::Code10, "rec709", "64").v, find(Scale::Code10, "rec709", "940").v) == (0.0, 1.0));
    assert!((find(Scale::Code8, "rec709", "235").v - 1.0).abs() < 1e-12);
    let d = DrtParams::new(Drt::Pounce, Gamut::Rec709, space("rec709"), 100.0);
    assert!((find(Scale::Stops, "rec709", "0").v - Transfer::Gamma24.encode(d.ts.fwd(0.18) / 100.0)).abs() < 1e-9);
    for (id, c, want) in [
        ("rec709", [1.0, 0.0, 1.0], [0.3854, 0.4542]),
        ("rec709", [0.0, 0.0, 0.75], [0.3750, -0.0344]),
        ("rec2020", [1.0, 0.0, 0.0], [-0.1396, 0.5000]),
        ("pq", [0.0, 1.0, 1.0], [0.1396, -0.5000]),
    ] {
        let t = ycbcr(space(id), c);
        assert!((t[1] - want[0]).abs() < 6e-5 && (t[2] - want[1]).abs() < 6e-5, "{id} {t:?}");
    }
}
#[test]
fn traces_are_additive_light() {
    // red, green and blue at the same place add up to white; intensity scales a thin trace
    let a = run(&source(tex16(64, 32, |_, _| [0.5; 3]), "rec709"), &[Scope::RgbOverlay, Scope::ColorWaveform], &AnalyzeOpts::default());
    let i = picture_of(&a, Scope::RgbOverlay, &ScopeStyle::default(), 64, 400);
    let peak = i.px.iter().fold([0f32; 3], |a, p| [a[0].max(p[0]), a[1].max(p[1]), a[2].max(p[2])]);
    assert!(peak.iter().all(|v| *v > 0.97), "{peak:?}");
    let noise = tex16(256, 256, |x, y| {
        let v = ((x * 7919 + y * 104729) % 997) as f32 / 996.0;
        [v, v * 0.5, 0.1]
    });
    let a = run(&source(noise, "rec709"), &[Scope::Waveform, Scope::ColorWaveform], &AnalyzeOpts::default());
    let mean = |k: f32| {
        let i = picture_of(&a, Scope::Waveform, &ScopeStyle { intensity: k, ..Default::default() }, 256, 300);
        i.px.iter().map(|p| Transfer::Srgb.decode(p[0] as f64)).sum::<f64>()
    };
    let (x, y) = (mean(0.5), mean(1.0));
    assert!(y / x > 1.5 && y / x < 2.0, "{x} {y}");
    // a warm picture tints its luma trace warm
    let i = picture_of(&a, Scope::ColorWaveform, &ScopeStyle::default(), 256, 300);
    let s = i.px.iter().fold([0f64; 3], |a, p| [a[0] + p[0] as f64, a[1] + p[1] as f64, a[2] + p[2] as f64]);
    assert!(s[0] > s[1] * 1.05 && s[1] > s[2] * 1.02, "{s:?}");
}
#[test]
fn a_histogram_does_not_outshine_the_picture() {
    // a grey ramp fills the whole cell: the fills stay dim, the outlines say where they end (C-44)
    let a = run(&source(tex10(1024, 64, |x, _| [x as f32 / 1023.0; 3]), "rec709"), &[Scope::Histogram], &AnalyzeOpts::default());
    let (w, h) = (470u32, 340u32);
    let i = picture_of(&a, Scope::Histogram, &ScopeStyle::default(), w, h);
    let bright = i.px.iter().filter(|p| p[0].max(p[1]).max(p[2]) > 0xB0 as f32 / 255.0).count();
    let lit = i.px.iter().filter(|p| p[0].max(p[1]).max(p[2]) > 0.2).count();
    assert!((bright as f32) < (w * h) as f32 * 0.02, "{bright} of {}", w * h);
    assert!(lit as f32 > (w * h) as f32 * 0.5, "the fill is there: {lit}");
}
/// Full resolution: one line of a single pixel in a picture of UHD, upright or across, and one single pixel, have their trace; without it a share of the
/// pixels stands for all of them, and the upright line is not seen. Every pixel is counted, in 8K too.
#[test]
fn in_full_resolution_one_line_of_a_pixel_is_seen() {
    const AT: u32 = 2001;
    let (w, h) = (3840u32, 2160u32);
    let full = AnalyzeOpts { step: 1, ..Default::default() };
    // light of the trace at the level of the line, above what the rest of the picture has
    let seen = |o: &AnalyzeOpts, line: &dyn Fn(u32, u32) -> bool| {
        let src = source(tex16(w, h, |x, y| if line(x, y) { [0.9; 3] } else { [0.3; 3] }), "rec709");
        let a = run(&src, &[Scope::Waveform], o);
        let i = picture_of(&a, Scope::Waveform, &ScopeStyle { intensity: 8.0, ..plain() }, 1024, 1000);
        let lit = (0..1024u32).filter(|x| (95..105u32).any(|y| i.px[(y * 1024 + x) as usize][3] > 0.1)).count();
        (lit, a.stats().unwrap_or_else(|| panic!("no numbers")))
    };
    let upright = |x: u32, _: u32| x == AT;
    let (with, n) = seen(&full, &upright);
    assert!(n.samples == (w * h) as u64 && n.luma.max > 0.89, "every pixel: {n:?}");
    let (without, m) = seen(&AnalyzeOpts::default(), &upright);
    assert!((1..=3).contains(&with) && without == 0 && m.luma.max < 0.31 && m.samples < n.samples / 4, "{with} columns show it with it, {without} without; {m:?}");
    // across: in every column
    let (with, _) = seen(&full, &|_, y| y == AT);
    assert!(with > 900, "{with}");
    let (_, n) = seen(&full, &|x, y| (x, y) == (AT, 77));
    assert!(n.luma.max > 0.89, "{n:?}");
    // 8K: the counters hold a column of one value
    let t = gpu().main.texture(7680, 4320, fmt::RGBA16F);
    let mut c = gpu().main.cmd("clear");
    c.render("clear", &[Target::clear(&t, [0.5; 4])], |_| ());
    c.commit().wait().unwrap();
    assert_eq!(measure(&gpu().main, &source(t, "rec709"), &full).unwrap().samples, 7680 * 4320);
}
/// Low-pass: traces, extremes and spreads of the picture averaged over 5 x 5 places, each read from the picture as it is; what is flat and what
/// the mean says do not move. Region and edges: only what is inside counts.
#[test]
fn a_low_pass_takes_the_noise_out_of_the_traces() {
    let (w, h) = (640u32, 200u32);
    let noise = |x: u32, y: u32| ((x as f32 * 12.9898 + y as f32 * 78.233).sin() * 43758.547).fract().abs() - 0.5;
    // two plateaus with noise: what is measured is where they are, not how noisy they are
    let at = move |x: u32, y: u32| [if x < 320 { 0.3 } else { 0.7 } + 0.1 * noise(x, y), 0.5 + 0.1 * noise(x + 7, y), 0.4];
    let px: Vec<[f32; 3]> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| at(x, y).map(|v| half::f16::from_f32(v).to_f32())).collect();
    let src = source(tex16(w, h, at), "rec709");
    for (roi, step) in [([0, 0, w, h], 1), ([100, 20, 400, 150], 1), ([0, 0, w, h], 3)] {
        let [rx, ry, rw, rh] = roi;
        let o = AnalyzeOpts { step, roi: Some([rx as f32 / w as f32, ry as f32 / h as f32, rw as f32 / w as f32, rh as f32 / h as f32]), ..Default::default() };
        let low = measure(&gpu().main, &src, &AnalyzeOpts { low_pass: true, ..o.clone() }).unwrap();
        let raw = measure(&gpu().main, &src, &o).unwrap();
        if step == 1 {
            let mean = |x: u32, y: u32, c: usize| {
                let k = |v: u32, d: i32, o: u32, n: u32| (v as i32 + d).clamp(o as i32, (o + n) as i32 - 1) as u32;
                let sum: f32 = (-2..=2).flat_map(|b| (-2..=2).map(move |a| (a, b))).map(|(a, b)| px[(k(y, b, ry, rh) * w + k(x, a, rx, rw)) as usize][c]).sum();
                sum / 25.0
            };
            for (c, s) in [(0, &low.r), (1, &low.g), (2, &low.b)] {
                let v: Vec<f64> = (ry..ry + rh).flat_map(|y| (rx..rx + rw).map(move |x| (x, y))).map(|(x, y)| mean(x, y, c) as f64).collect();
                let m = v.iter().sum::<f64>() / v.len() as f64;
                let sd = (v.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / v.len() as f64).sqrt();
                let (lo, hi) = v.iter().fold((f64::MAX, f64::MIN), |a, x| (a.0.min(*x), a.1.max(*x)));
                let off = [s.mean as f64 - m, s.std as f64 - sd, s.min as f64 - lo, s.max as f64 - hi].map(f64::abs);
                assert!(off.iter().all(|x| *x < 1e-3), "channel {c}: {s:?} instead of {m} {sd} {lo} {hi}");
            }
        }
        // the noise of one channel: a fifth; means and flat channels stay
        assert!(low.g.std < raw.g.std * 0.3 && raw.g.std > 0.02, "{} {}", low.g.std, raw.g.std);
        assert!((low.g.mean - raw.g.mean).abs() < 2e-3 && (low.b.mean - raw.b.mean).abs() < 2e-3 && low.b.std < 1e-3);
    }
    // the trace itself: a thin line where there was a band
    let spread = |o: &AnalyzeOpts| {
        let a = run(&src, &[Scope::RgbParade], o);
        let i = picture_of(&a, Scope::RgbParade, &plain(), 300, 600);
        (0..600u32).filter(|y| (110..190u32).any(|x| i.px[(y * 300 + x) as usize][3] > 0.05)).count()
    };
    let (wide, thin) = (spread(&AnalyzeOpts::default()), spread(&AnalyzeOpts { low_pass: true, ..Default::default() }));
    assert!(wide > 50 && thin * 3 < wide * 2, "{wide} {thin}");
    // a large picture is averaged over as much of it
    let big = source(tex16(3840, 64, |x, y| [0.5 + 0.1 * noise(x / 2, y / 2); 3]), "rec709");
    let s = measure(&gpu().main, &big, &AnalyzeOpts { low_pass: true, ..Default::default() }).unwrap();
    let r = measure(&gpu().main, &big, &AnalyzeOpts::default()).unwrap();
    assert!(s.luma.std < r.luma.std * 0.35, "{} {}", s.luma.std, r.luma.std);
}
/// scope-cie: the triangles of the diagrams and their white lie where the gamuts have them (0.002), the one of the picture is drawn heavier.
#[test]
fn cie_triangles_and_white_are_those_of_the_gamuts() {
    const XY: [(&str, [[f32; 2]; 3]); 3] = [("rec709", [[0.64, 0.33], [0.30, 0.60], [0.15, 0.06]]), ("display-p3", [[0.68, 0.32], [0.265, 0.69], [0.15, 0.06]]), ("rec2020", [[0.708, 0.292], [0.170, 0.797], [0.131, 0.046]])];
    for (id, _) in XY {
        for (k, uv) in [(Scope::Cie1931, false), (Scope::Cie1976, true)] {
            let (w, h) = (700.0, 600.0);
            let g = graticule(k, &ScopeStyle::default(), space(id), &rendering(100.0), w, h);
            let v = CieView::new(uv, w, h);
            let of = |p: [f32; 2]| if uv { let d = -2.0 * p[0] + 12.0 * p[1] + 3.0; [4.0 * p[0] / d, 9.0 * p[1] / d] } else { p };
            // plot places -> units of the diagram
            let unit = |p: [f32; 2]| [v.x0 + p[0] * w * v.per_px, v.y0 + (1.0 - p[1]) * h * v.per_px];
            let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.002;
            for (other, corners) in XY {
                let path = g.paths.iter().find(|p| p.closed && p.pts.len() == 3 && corners.iter().all(|c| p.pts.iter().any(|q| near(unit(*q), of(*c)))));
                let path = path.unwrap_or_else(|| panic!("{id} {k:?}: no triangle of {other}"));
                assert_eq!(path.level == Level::Strong, other == id, "{id} {other}");
            }
            let cross: Vec<_> = g.marks.iter().filter(|m| m.kind == MarkKind::Cross).collect();
            assert!(cross.len() == 1 && near(unit(cross[0].at), of([0.3127, 0.3290])), "{id}: {cross:?}");
        }
    }
}
/// Colours outside of the gamut that was chosen are red, those inside are not; without one none is.
#[test]
fn colours_outside_of_a_gamut_are_red_on_the_cie_diagram() {
    let size = 500u32;
    let red = |c: [f32; 3], id: &str, gamut: Option<Gamut>, k: Scope| {
        let a = run(&source(tex16(32, 32, |_, _| c), id), &[k], &AnalyzeOpts::default());
        let i = picture_of(&a, k, &ScopeStyle { gamut, ..Default::default() }, size, size);
        let p = i.px.iter().fold([0.0f32; 4], |m, p| if p[0] + p[1] + p[2] > m[0] + m[1] + m[2] { *p } else { m });
        assert!(p[0] + p[1] + p[2] > 0.2, "there is a trace: {p:?}");
        p[0] > 3.0 * p[1].max(p[2])
    };
    for k in [Scope::Cie1931, Scope::Cie1976] {
        for (c, id, gamut, want) in [
            ([0.0, 0.7, 0.0], "rec2020", Some(Gamut::Rec709), true),
            ([0.0, 0.7, 0.0], "rec2020", Some(Gamut::P3D65), true),
            ([0.0, 0.7, 0.0], "rec2020", None, false),
            ([0.0, 0.7, 0.0], "display-p3", Some(Gamut::P3D65), false),
            ([0.0, 0.7, 0.0], "display-p3", Some(Gamut::Rec709), true),
            ([0.0, 0.0, 0.7], "rec2020", Some(Gamut::P3D65), true),
            ([0.5, 0.5, 0.5], "rec2020", Some(Gamut::Rec709), false),
            ([0.45, 0.6, 0.4], "rec2020", Some(Gamut::Rec709), false),
        ] {
            assert_eq!(red(c, id, gamut, k), want, "{c:?} {id} {gamut:?} {k:?}");
        }
    }
}
