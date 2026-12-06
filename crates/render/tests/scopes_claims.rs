//! What the definitions of the scopes say, each as an assertion that fails when it is not so: the scales of the waveform at the positions of the
//! trace, the colours of the RGB overlay and of the parades, the skin line, the vectorscope at 2x, the heights, colours and the luma outline of the
//! histogram, one scale for waveform, parade and histogram. The numbers that are expected are worked out here, not taken from the code.
mod scopes_support;
use pn_color::*;
use pn_gpu::*;
use pn_render::scopes::*;
use scopes_support::*;

fn run(src: &Source, want: &[Scope]) -> Analysis {
    let mut cmd = gpu().main.cmd("t");
    let a = analyze(&mut cmd, &gpu().main, src, want, &AnalyzeOpts { step: 1, ..Default::default() }).unwrap();
    cmd.commit().wait().unwrap();
    while !a.is_ready() {
        std::thread::yield_now();
    }
    a
}
fn picture(a: &Analysis, k: Scope, st: &ScopeStyle, w: u32, h: u32) -> pn_media::Image {
    let mut cmd = gpu().main.cmd("t");
    let t = a.draw(&mut cmd, &gpu().main, k, st, w, h).unwrap();
    cmd.commit().wait().unwrap();
    show(&t)
}
/// Where the light of a region lies (pixels), and how much there is, in linear light.
fn light(i: &pn_media::Image, x: std::ops::Range<u32>, y: std::ops::Range<u32>) -> ([f64; 2], [f64; 3]) {
    let (mut at, mut sum) = ([0f64; 2], [0f64; 3]);
    let mut n = 0.0;
    for yy in y {
        for xx in x.clone() {
            let p = i.px[(yy * i.w + xx) as usize];
            let l = [p[0], p[1], p[2]].map(|v| Transfer::Srgb.decode(v as f64));
            let s: f64 = l.iter().sum();
            at = [at[0] + s * (xx as f64 + 0.5), at[1] + s * (yy as f64 + 0.5)];
            n += s;
            (0..3).for_each(|c| sum[c] += l[c]);
        }
    }
    (at.map(|v| v / n.max(1e-12)), sum)
}
fn flat(c: [f32; 3], id: &str) -> Source {
    source(tex16(64, 32, move |_, _| c), id)
}
// ------------------------------------------------------------------ what a signal is, worked out here
fn pq(nits: f64) -> f64 {
    let (m1, m2, c1, c2, c3) = (2610.0 / 16384.0, 2523.0 / 4096.0 * 128.0, 3424.0 / 4096.0, 2413.0 / 4096.0 * 32.0, 2392.0 / 4096.0 * 32.0);
    let y: f64 = (nits / 10000.0f64).powf(m1);
    ((c1 + c2 * y) / (1.0 + c3 * y)).powf(m2)
}
/// HLG of BT.2100: a neutral of so many nits on a display of `peak`.
fn hlg(nits: f64, peak: f64) -> f64 {
    let gamma = 1.2 + 0.42 * (peak / 1000.0).log10();
    let e = (nits / peak).powf(1.0 / gamma);
    let (a, b, c) = (0.17883277, 0.28466892, 0.55991073);
    if e <= 1.0 / 12.0 { (3.0 * e).sqrt() } else { a * (12.0 * e - b as f64).ln() + c }
}
/// The label as a number.
fn number(t: &str) -> Option<f64> {
    if t == "10k" { Some(10000.0) } else { t.replace('\u{2212}', "-").parse().ok() }
}
/// Every label of a scale stands where the trace of that signal is drawn, and the line of it, too.
fn labels_stand_at_the_trace(id: &str, scale: Scale, signal: &dyn Fn(f64) -> f64, least: &[f64]) {
    let (w, h) = (64u32, 1000u32);
    let st = ScopeStyle { scale, colorize: false, ..Default::default() };
    let mut seen = vec![];
    let g = run(&flat([0.5; 3], id), &[Scope::Waveform]).graticule(Scope::Waveform, &st, w as f32, h as f32);
    for l in &g.labels {
        let Some(n) = number(&l.text) else { panic!("{id} {scale:?}: label '{}'", l.text) };
        let v = signal(n);
        let i = picture(&run(&flat([v as f32; 3], id), &[Scope::Waveform]), Scope::Waveform, &st, w, h);
        let (at, sum) = light(&i, 0..w, 0..h);
        assert!(sum[1] > 1e-3, "{id} {scale:?} {n}: no trace");
        let y = l.at[1] as f64 * h as f64;
        assert!((y - at[1]).abs() < 1.0, "{id} {scale:?}: '{}' stands at {y:.1}, the signal {v:.4} is drawn at {:.1}", l.text, at[1]);
        let line = g.paths.iter().any(|p| p.pts.len() == 2 && p.pts.iter().all(|q| (q[1] - l.at[1]).abs() < 1e-6) && (p.pts[0][0] - p.pts[1][0]).abs() > 0.99);
        assert!(line, "{id} {scale:?} {n} has a line of its own across the plot");
        seen.push(n);
    }
    for n in least {
        assert!(seen.contains(n), "{id} {scale:?}: {n} is not on the scale: {seen:?}");
    }
}
#[test]
fn percent_is_the_signal_for_sdr_and_hlg() {
    for id in ["rec709", "rec2020", "display-p3", "hlg"] {
        labels_stand_at_the_trace(id, Scale::Percent, &|n| n / 100.0, &[0.0, 20.0, 40.0, 60.0, 80.0, 100.0]);
        // it is what comes by itself, except for PQ
        labels_stand_at_the_trace(id, Scale::Auto, &|n| n / 100.0, &[0.0, 50.0 * 0.0, 100.0]);
    }
    // IRE: ten at a line, each with its number; black is 0 and white 100, of HDR signals too
    let tens: Vec<f64> = (0..=10).map(|n| n as f64 * 10.0).collect();
    for id in ["rec709", "hlg", "pq"] {
        labels_stand_at_the_trace(id, Scale::Ire, &|n| n / 100.0, &tens);
    }
    // codes of 10 bit video, for the same signals
    labels_stand_at_the_trace("rec709", Scale::Code10, &|n| (n - 64.0) / 876.0, &[64.0, 512.0, 940.0]);
    labels_stand_at_the_trace("hlg", Scale::Code10, &|n| (n - 64.0) / 876.0, &[64.0, 512.0, 940.0]);
}
#[test]
fn nits_are_the_light_of_the_display_for_sdr_hlg_and_pq() {
    // SDR: a display of 100 nits and gamma 2.4
    labels_stand_at_the_trace("rec709", Scale::Nits, &|n| (n / 100.0).powf(1.0 / 2.4), &[0.0, 10.0, 100.0]);
    // the scope tests' display has 1000 nits
    labels_stand_at_the_trace("hlg", Scale::Nits, &|n| hlg(n, 1000.0), &[0.0, 10.0, 100.0, 203.0, 1000.0]);
    labels_stand_at_the_trace("pq", Scale::Nits, &pq, &[0.0, 1.0, 100.0, 203.0, 1000.0, 10000.0]);
    labels_stand_at_the_trace("pq", Scale::Auto, &pq, &[203.0, 1000.0]);
    // another display: HLG moves with its peak, its own peak is marked
    for peak in [400.0f32, 2000.0] {
        let t = ticks(Scale::Nits, space("hlg"), &rendering(peak));
        for x in &t {
            let n = number(x.text.as_deref().unwrap()).unwrap();
            assert!((x.v - hlg(n, peak as f64)).abs() < 2e-3, "{peak}: {n} nits at {}", x.v);
        }
        let top = t.iter().find(|x| x.level == Level::Limit).unwrap();
        assert_eq!(number(top.text.as_deref().unwrap()), Some(peak as f64));
        assert!((top.v - 1.0).abs() < 1e-3, "its peak is the end of the signal: {}", top.v);
    }
}
/// Luma is that of the space: a colour stands at its luma, not at its green.
#[test]
fn the_luma_waveform_weighs_the_channels() {
    for (id, k) in [("rec709", [0.2126, 0.7152, 0.0722]), ("rec2020", [0.2627, 0.6780, 0.0593])] {
        for c in [[0.9f32, 0.1, 0.1], [0.1, 0.9, 0.1], [0.1, 0.1, 0.9]] {
            let st = ScopeStyle { range: [0.0, 1.0], colorize: false, ..Default::default() };
            let i = picture(&run(&flat(c, id), &[Scope::Waveform]), Scope::Waveform, &st, 64, 1000);
            let y: f64 = (0..3).map(|n| k[n] * c[n] as f64).sum();
            let (at, _) = light(&i, 0..64, 0..1000);
            assert!((at[1] - (1.0 - y) * 1000.0).abs() < 1.5, "{id} {c:?}: {} instead of {}", at[1], (1.0 - y) * 1000.0);
        }
    }
}
/// The overlay: each channel at its own height, in its own colour (ui-spec 2.10: linear 0.80 0.10 0.10 and so on).
#[test]
fn the_overlay_has_the_colours_of_its_channels() {
    let v = [0.8f64, 0.5, 0.2];
    let a = run(&flat(v.map(|x| x as f32), "rec709"), &[Scope::RgbOverlay, Scope::Waveform]);
    let st = ScopeStyle { range: [0.0, 1.0], ..Default::default() };
    let i = picture(&a, Scope::RgbOverlay, &st, 64, 600);
    for (c, name) in ["red", "green", "blue"].iter().enumerate() {
        let y = ((1.0 - v[c]) * 600.0) as u32;
        let (at, sum) = light(&i, 0..64, y - 30..y + 30);
        assert!((at[1] - (1.0 - v[c]) * 600.0).abs() < 1.5, "{name} at {}", at[1]);
        let all: f64 = sum.iter().sum();
        for (k, s) in sum.iter().enumerate() {
            let want = if k == c { 0.8 } else { 0.1 };
            assert!((s / all - want).abs() < 0.03, "{name}: {:?}", sum.map(|s| s / all));
        }
    }
    // neutral when colours are not wanted
    let i = picture(&a, Scope::RgbOverlay, &ScopeStyle { colorize: false, ..st }, 64, 600);
    for x in v {
        let y = ((1.0 - x) * 600.0) as u32;
        let (_, sum) = light(&i, 0..64, y - 30..y + 30);
        assert!(sum[1] > 1e-3 && (sum[0] / sum[1] - 1.0).abs() < 1e-3 && (sum[2] / sum[1] - 1.0).abs() < 1e-3, "neutral at {x}: {sum:?}");
    }
}
/// The parades: which pane holds what, at which height, in which colour, with its letter.
#[test]
fn parades_have_their_channels_in_order() {
    let c = [0.85f64, 0.55, 0.25];
    let yc = [0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]];
    let (cb, cr) = ((c[2] - yc[0]) / 1.8556, (c[0] - yc[0]) / 1.5748);
    let kinds = [Scope::RgbParade, Scope::YrgbParade, Scope::YcbcrParade];
    let a = run(&flat(c.map(|x| x as f32), "rec709"), &kinds);
    let (red, green, blue) = ([0.8, 0.1, 0.1], [0.1, 0.8, 0.1], [0.1, 0.1, 0.8]);
    let grey = [1.0 / 3.0; 3];
    for (k, panes) in [
        (Scope::RgbParade, vec![("R", c[0], Some(red)), ("G", c[1], Some(green)), ("B", c[2], Some(blue))]),
        (Scope::YrgbParade, vec![("Y", yc[0], Some(grey)), ("R", c[0], Some(red)), ("G", c[1], Some(green)), ("B", c[2], Some(blue))]),
        (Scope::YcbcrParade, vec![("Y", yc[0], Some(grey)), ("Cb", cb + 0.5, None), ("Cr", cr + 0.5, None)]),
    ] {
        let (w, h) = (400u32, 800u32);
        let st = ScopeStyle { range: [0.0, 1.0], ..Default::default() };
        let i = picture(&a, k, &st, w, h);
        let g = a.graticule(k, &st, w as f32, h as f32);
        let n = panes.len() as u32;
        for (p, (name, v, color)) in panes.iter().enumerate() {
            let x = (p as u32 * w / n + 6)..((p as u32 + 1) * w / n - 6);
            let (at, sum) = light(&i, x, 0..h);
            assert!((at[1] - (1.0 - v) * h as f64).abs() < 1.6, "{k:?} {name}: {} instead of {}", at[1], (1.0 - v) * h as f64);
            if let Some(color) = color {
                let all: f64 = sum.iter().sum();
                assert!((0..3).all(|q| (sum[q] / all - color[q]).abs() < 0.03), "{k:?} {name}: {:?}", sum.map(|s| s / all));
            }
            let l = g.labels.iter().find(|l| l.text == *name).unwrap_or_else(|| panic!("{k:?}: no letter {name}"));
            assert!((l.at[0] - p as f32 / n as f32).abs() < 0.02, "{k:?} {name} over pane {p}: {}", l.at[0]);
        }
        assert!(sum_of(&i) > 0.0);
    }
    // columns are those of the picture: a ramp is a straight line in every pane
    let a = run(&source(tex10(1024, 64, |x, _| [x as f32 / 1023.0; 3]), "rec709"), &[Scope::RgbParade]);
    let (w, h) = (1200u32, 500u32);
    let i = picture(&a, Scope::RgbParade, &ScopeStyle { range: [0.0, 1.0], ..Default::default() }, w, h);
    // three panes with 4 between them
    let pw = (w as f64 - 8.0) / 3.0;
    for p in 0..3 {
        for k in [0.1, 0.35, 0.6, 0.9] {
            let x = (p as f64 * (pw + 4.0) + k * pw) as u32;
            let (at, _) = light(&i, x..x + 1, 0..h);
            assert!((at[1] - (1.0 - k) * h as f64).abs() < 2.5, "pane {p} at {k}: {}", at[1]);
        }
    }
}
fn sum_of(i: &pn_media::Image) -> f32 {
    i.px.iter().map(|p| p[0] + p[1] + p[2]).sum()
}
// ------------------------------------------------------------------ vectorscope
/// The skin line: one, from the middle outwards, 123 degrees from +Cb towards +Cr, and a colour of that hue lies on it.
#[test]
fn the_skin_line_is_at_123_degrees() {
    let size = 800u32;
    for k in [Scope::Vectorscope, Scope::VectorscopeHls] {
        for zoom in [1.0f32, 2.0] {
            let st = ScopeStyle { zoom, ..Default::default() };
            for id in ["rec709", "rec2020"] {
                let g = graticule(k, &st, space(id), &rendering(1000.0), size as f32, size as f32);
                let lines: Vec<_> = g.paths.iter().filter(|p| p.level == Level::Skin).collect();
                assert_eq!(lines.len(), 1, "{k:?} {id}");
                let [a, b] = lines[0].pts[..] else { panic!("{:?}", lines[0].pts) };
                assert!((a[0] - 0.5).abs() < 1e-5 && (a[1] - 0.5).abs() < 1e-5, "it begins in the middle: {a:?}");
                let (dx, dy) = ((b[0] - 0.5) as f64, (0.5 - b[1]) as f64);
                assert!((dy.atan2(dx).to_degrees() - 123.0).abs() < 0.05, "{k:?} {id} {zoom}: {}", dy.atan2(dx).to_degrees());
                // to the circle of 100 % (0.5), or to the edge of what is shown
                let want = if zoom > 1.0 { 0.5 } else { 0.5 * 0.5 / 0.55 };
                assert!((dx.hypot(dy) - want).abs() < 1e-3, "{zoom}: {}", dx.hypot(dy));
            }
        }
    }
    // a colour of that hue: Cb and Cr in that direction, for both matrices
    for (id, kr, kb) in [("rec709", 0.2126, 0.0722), ("rec2020", 0.2627, 0.0593)] {
        let (y, m) = (0.6f64, 0.12f64);
        let (cb, cr) = (m * 123f64.to_radians().cos(), m * 123f64.to_radians().sin());
        let (r, b) = (y + 2.0 * (1.0 - kr) * cr, y + 2.0 * (1.0 - kb) * cb);
        let g = (y - kr * r - kb * b) / (1.0 - kr - kb);
        let i = picture(&run(&flat([r, g, b].map(|v| v as f32), id), &[Scope::Vectorscope]), Scope::Vectorscope, &ScopeStyle::default(), size, size);
        let (at, _) = light(&i, 0..size, 0..size);
        let (dx, dy) = (at[0] - 400.0, 400.0 - at[1]);
        assert!((dy.atan2(dx).to_degrees() - 123.0).abs() < 0.5, "{id}: {}", dy.atan2(dx).to_degrees());
        assert!((dx.hypot(dy) - 400.0 * m / 0.55).abs() < 1.0, "{id}: {}", dx.hypot(dy));
    }
    // and it is drawn: in the picture that agents get there is that colour along it, and nowhere at the other side
    let i = render_to_image(&gpu().main, &flat([0.5; 3], "rec709"), Scope::Vectorscope, &ScopeStyle::default(), &AnalyzeOpts::default(), 800, 800).unwrap();
    // a hairline: as much of the warm colour (#B08C76) as a thin line has
    let near = |p: [f32; 4]| p[0] > 0.15 && p[0] - p[2] > 0.04 && p[0] >= p[1] && p[1] >= p[2];
    let margins = margins(Scope::Vectorscope);
    assert!(margins.iter().all(|m| *m < 20.0));
    let along = |deg: f32| {
        let (mut hit, mut n) = (0, 0);
        for d in 60..280 {
            let (x, y) = (400.0 + d as f32 * deg.to_radians().cos(), 400.0 - d as f32 * deg.to_radians().sin());
            n += 1;
            hit += (-2..=2).any(|dy| (-2..=2).any(|dx| near(i.px[((y as i32 + dy) as u32 * i.w + (x as i32 + dx) as u32) as usize]))) as i32;
        }
        hit as f32 / n as f32
    };
    assert!(along(123.0) > 0.9 && along(57.0) < 0.1 && along(303.0) < 0.1, "{} {} {}", along(123.0), along(57.0), along(303.0));
}
/// 2x: every colour is drawn twice as far from the middle, and the boxes go with it.
#[test]
fn zoom_2x_doubles_the_distance_in_the_picture() {
    let size = 900u32;
    for k in [Scope::Vectorscope, Scope::VectorscopeHls] {
        for c in [[0.55f32, 0.45, 0.45], [0.45, 0.55, 0.48], [0.5, 0.47, 0.58]] {
            let a = run(&flat(c, "rec709"), &[k]);
            let d = |zoom: f32| {
                let (at, sum) = light(&picture(&a, k, &ScopeStyle { zoom, ..Default::default() }, size, size), 0..size, 0..size);
                assert!(sum[1] > 0.0, "{k:?} {c:?} is drawn");
                [at[0] - 450.0, at[1] - 450.0]
            };
            let (one, two, four) = (d(1.0), d(2.0), d(4.0));
            assert!(one[0].hypot(one[1]) > 10.0, "{k:?} {c:?}: {one:?}");
            for n in 0..2 {
                assert!((two[n] - 2.0 * one[n]).abs() < 1.5, "{k:?} {c:?}: {one:?} {two:?}");
                assert!((four[n] - 4.0 * one[n]).abs() < 3.0, "{k:?} {c:?}: {one:?} {four:?}");
            }
        }
    }
    // the boxes of the bars are where the bars are, at 1x and at 2x; those outside are not drawn
    let boxes = |zoom: f32| -> Vec<[f32; 2]> {
        let g = graticule(Scope::Vectorscope, &ScopeStyle { zoom, ..Default::default() }, space("rec709"), &rendering(100.0), 900.0, 900.0);
        g.marks.iter().filter(|m| m.kind == MarkKind::Box).map(|m| [m.at[0] - 0.5, m.at[1] - 0.5]).collect()
    };
    let (one, two) = (boxes(1.0), boxes(2.0));
    assert_eq!(one.len(), 12);
    let inside: Vec<_> = one.iter().map(|b| [2.0 * b[0], 2.0 * b[1]]).filter(|b| b[0].abs() <= 0.5 && b[1].abs() <= 0.5).collect();
    assert_eq!(two.len(), inside.len(), "{two:?} {inside:?}");
    assert!(inside.iter().all(|b| two.iter().any(|t| (t[0] - b[0]).hypot(t[1] - b[1]) < 1e-4)));
}
// ------------------------------------------------------------------ histogram
/// Columns whose counts are known: codes from `at` on, `n` of them, each `times` as often as another.
fn ramp(parts: &[(u32, u32, u32)], px: impl Fn(u32) -> [f32; 3]) -> Source {
    let row: Vec<u32> = parts.iter().flat_map(|(at, n, times)| (0..n * times).map(move |i| at + i / times)).collect();
    let w = row.len() as u32;
    source(tex10(w, 32, move |x, _| px(row[x as usize])), "rec709")
}
/// The highest lit pixel of a column, from the bottom, in pixels.
fn height(i: &pn_media::Image, x: u32) -> f64 {
    let top = (0..i.h).find(|y| {
        let p = i.px[(y * i.w + x) as usize];
        p[0].max(p[1]).max(p[2]) > 0.25
    });
    top.map_or(0.0, |y| (i.h - y) as f64)
}
#[test]
fn histogram_heights_are_the_counts() {
    let (w, h) = (1024u32, 600u32);
    // 200 codes once, 200 codes four times, 100 codes nine times
    let src = ramp(&[(100, 200, 1), (400, 200, 4), (700, 100, 9)], |c| [c as f32 / 1023.0; 3]);
    let a = run(&src, &[Scope::Histogram]);
    let st = ScopeStyle { range: [0.0, 1.0], ..Default::default() };
    let i = picture(&a, Scope::Histogram, &st, w, h);
    let at = |i: &pn_media::Image, code: u32| height(i, (code as f64 / 1023.0 * w as f64) as u32);
    let (one, four, nine) = (at(&i, 200), at(&i, 500), at(&i, 750));
    // "the square root of the count, normalised to the 99th percentile": the 99th percentile of 768 bins are the nines, drawn at 86 %
    assert!((nine - 0.86 * h as f64).abs() < 3.0, "{nine}");
    assert!((four / nine - 2.0 / 3.0).abs() < 0.012 && (one / nine - 1.0 / 3.0).abs() < 0.012, "{one} {four} {nine}");
    // straight, when roots are not wanted
    let j = picture(&a, Scope::Histogram, &ScopeStyle { sqrt_histogram: false, ..st }, w, h);
    let (one, four, nine) = (at(&j, 200), at(&j, 500), at(&j, 750));
    assert!((four / nine - 4.0 / 9.0).abs() < 0.012 && (one / nine - 1.0 / 9.0).abs() < 0.012, "{one} {four} {nine}");
    // nothing where there is nothing, and the edges are where the codes are
    for code in [50, 350, 650, 900] {
        assert!(at(&i, code) < 2.0, "{code}: {}", at(&i, code));
    }
    let first = (0..w).find(|x| height(&i, *x) > 10.0).unwrap() as f64 / w as f64 * 1023.0;
    assert!((first - 100.0).abs() < 6.0, "{first}");
}
#[test]
fn histogram_channels_have_their_place_and_colour() {
    let (w, h) = (1024u32, 400u32);
    // each channel runs over codes of its own
    let src = ramp(&[(0, 160, 4)], |c| [(100 + c) as f32 / 1023.0, (400 + c) as f32 / 1023.0, (700 + c) as f32 / 1023.0]);
    let a = run(&src, &[Scope::Histogram]);
    let i = picture(&a, Scope::Histogram, &ScopeStyle { range: [0.0, 1.0], ..Default::default() }, w, h);
    for (c, at) in [180u32, 480, 780].into_iter().enumerate() {
        let x = (at as f64 / 1023.0 * w as f64) as u32;
        // the fill, below the outlines
        let (_, sum) = light(&i, x - 20..x + 20, h - 60..h);
        let all: f64 = sum.iter().sum();
        assert!(all > 0.1 && sum[c] / all > 0.6 && (0..3).filter(|k| *k != c).all(|k| sum[k] / all < 0.25), "channel {c}: {:?}", sum.map(|s| s / all));
    }
    // luma: 0.2126 R + 0.7152 G + 0.0722 B of these, as a neutral outline of its own
    let luma = |c: f64| 0.2126 * (100.0 + c) + 0.7152 * (400.0 + c) + 0.0722 * (700.0 + c);
    let (from, to) = (luma(0.0), luma(159.0));
    let neutral = |x: u32| {
        (0..h).any(|y| {
            let p = i.px[(y * w + x) as usize];
            let (mx, mn) = (p[0].max(p[1]).max(p[2]), p[0].min(p[1]).min(p[2]));
            mx > 0.6 && mx - mn < 0.06
        })
    };
    let xs: Vec<f64> = (0..w).filter(|x| neutral(*x)).map(|x| x as f64 / w as f64 * 1023.0).collect();
    assert!(!xs.is_empty(), "no luma outline");
    assert!((xs[0] - from).abs() < 8.0 && (xs[xs.len() - 1] - to).abs() < 8.0, "luma from {} to {} instead of {from} to {to}", xs[0], xs[xs.len() - 1]);
    let inside = (from as u32 + 10..to as u32 - 10).map(|c| (c as f64 / 1023.0 * w as f64) as u32);
    // (between two rows of pixels it is drawn in halves)
    let there = inside.clone().filter(|x| neutral(*x)).count() as f64 / inside.clone().count() as f64;
    assert!(there > 0.9, "the outline has no gaps: {there}");
    // it follows the counts of luma, not those of a channel: luma of these is spread as each channel is, so it is as high
    let top = |x: u32| (0..h).find(|y| {
        let p = i.px[(y * w + x) as usize];
        p[0].min(p[1]).min(p[2]) > 0.6
    });
    let y = top(((from + to) / 2.0 / 1023.0 * w as f64) as u32).unwrap();
    assert!((h - y) as f64 > 0.75 * h as f64, "{y}");
}
/// The same scale for waveform, parades and histogram: the same numbers at the same signals; a line of the histogram is where its trace begins.
#[test]
fn waveform_parade_and_histogram_share_their_scale() {
    let (w, h) = (700.0f32, 700.0f32);
    for id in ["rec709", "hlg", "pq"] {
        for scale in [Scale::Auto, Scale::Percent, Scale::Ire, Scale::Code10, Scale::Code8, Scale::Full10, Scale::Nits, Scale::Stops] {
            let st = ScopeStyle { scale, ..Default::default() };
            let side = |k: Scope| -> Vec<(String, i32)> {
                let g = graticule(k, &st, space(id), &rendering(1000.0), w, h);
                let mut v: Vec<(String, i32)> = g.labels.iter().filter(|l| l.align == [1.0, 0.5]).map(|l| (l.text.clone(), (l.at[1] * 7000.0).round() as i32)).collect();
                v.sort();
                v
            };
            let wave = side(Scope::Waveform);
            assert!(wave.len() >= 4, "{id} {scale:?}: {wave:?}");
            for k in [Scope::RgbOverlay, Scope::RgbParade, Scope::YrgbParade, Scope::YcbcrParade] {
                assert_eq!(side(k), wave, "{id} {scale:?} {k:?}");
            }
            // across: the same signal, from left to right
            let g = graticule(Scope::Histogram, &st, space(id), &rendering(1000.0), w, h);
            let bottom: Vec<(String, i32)> = g.labels.iter().filter(|l| l.align[0] == 0.5).map(|l| (l.text.clone(), ((1.0 - l.at[0]) * 7000.0).round() as i32)).collect();
            assert!(bottom.len() >= 3, "{id} {scale:?}: {bottom:?}");
            let mut both = 0;
            for (text, y) in &bottom {
                // (numbers stand further apart across: some are left out on one side and not on the other)
                if let Some(x) = wave.iter().find(|x| x.0 == *text) {
                    assert!((x.1 - y).abs() <= 2, "{id} {scale:?}: {text} at {} and {y}", x.1);
                    both += 1;
                }
            }
            assert!(both >= 3, "{id} {scale:?}: the histogram has {bottom:?}, the waveform {wave:?}");
        }
    }
    // and the trace agrees: one code, in the waveform, in each parade pane, in the histogram
    let v = 0.4f32;
    let a = run(&flat([v; 3], "rec709"), &[Scope::Waveform, Scope::RgbParade, Scope::Histogram]);
    let st = ScopeStyle::default();
    let y = |k: Scope| light(&picture(&a, k, &st, 300, 700), 0..300, 0..700).0[1];
    let x = light(&picture(&a, Scope::Histogram, &st, 700, 300), 0..700, 0..300).0[0];
    assert!((y(Scope::Waveform) - y(Scope::RgbParade)).abs() < 1.0);
    assert!((700.0 - x - y(Scope::Waveform)).abs() < 3.0, "{x} {}", y(Scope::Waveform));
}
