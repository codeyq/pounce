//! SDR in HDR and HDR in SDR (cm-sdr-hdr), and what a finished picture ends with: its white and the gamut that it stays in (cm-gamut-tools). Light and
//! curves are written out here.
mod common;
use common::*;
use pn_base::*;
use pn_gpu::{fmt, gpu};
use pn_model::*;
use pn_render::*;

type C = [f64; 3];
type M = [C; 3];
/// What the GPU shows of codes in `source`; one colour per patch of 8 x 8.
fn shown(source: &str, px: &[C], set: impl FnOnce(&mut ColorSettings)) -> Vec<C> {
    shown_of(source, (0.0, 0.0), px, set)
}
/// The same of a recording whose file says its MaxCLL and the peak of the display it was mastered on (0: nothing).
fn shown_of(source: &str, (cll, master): (f32, f32), px: &[C], set: impl FnOnce(&mut ColorSettings)) -> Vec<C> {
    let (w, h) = (128usize, px.len().div_ceil(16) * 8);
    let mut s = Setup::space(w as u32, h as u32, source);
    let m = s.clip.media;
    let tags = &mut s.p.media_mut(m).unwrap().info.video[0].tags;
    (tags.max_cll, tags.master_max) = (cll, master);
    set(&mut s.p.color);
    let (p, q) = s.build();
    let mut pic = Pic::new(w, h);
    for y in 0..h {
        for x in 0..w {
            if let Some(l) = px.get(y / 8 * 16 + x / 8) {
                let c = l.map(|v| v as f32);
                pic.px[y * w + x] = [c[0], c[1], c[2], 1.0]
            }
        }
    }
    let f = frame_rgba(&pic);
    let plan = Plan::build(&p, &q, Time::ZERO, &RenderOpts { quality: Quality::High, exact: true, ..opts(w as u32, h as u32) });
    let i = render_image_in(&gpu().main, &plan, &move |_: &Need| Some(f.clone()), fmt::RGBA32F).unwrap().0;
    (0..px.len()).map(|k| i.px[(k / 16 * 8 + 4) * w + k % 16 * 8 + 4]).map(|c| [c[0] as f64, c[1] as f64, c[2] as f64]).collect()
}
fn pq(v: f64) -> f64 {
    let (m1, m2, c1, c2, c3) = (2610.0 / 16384.0, 2523.0 / 4096.0 * 128.0, 3424.0 / 4096.0, 2413.0 / 4096.0 * 32.0, 2392.0 / 4096.0 * 32.0);
    let p = v.max(0.0).powf(1.0 / m2);
    10_000.0 * ((p - c1).max(0.0) / (c2 - c3 * p)).powf(1.0 / m1)
}
fn pq_inv(n: f64) -> f64 {
    let (m1, m2, c1, c2, c3) = (2610.0 / 16384.0, 2523.0 / 4096.0 * 128.0, 3424.0 / 4096.0, 2413.0 / 4096.0 * 32.0, 2392.0 / 4096.0 * 32.0);
    let y = (n.max(0.0) / 10_000.0f64).powf(m1);
    ((c1 + c2 * y) / (1.0 + c3 * y)).powf(m2)
}
/// Nits of HLG on a display of `peak` nits (gamma 1.2 at 1000).
fn hlg(c: C, peak: f64) -> C {
    let (a, b) = (0.178_832_77f64, 1.0 - 4.0 * 0.178_832_77);
    let k = 0.5 - a * (4.0 * a).ln();
    let e = c.map(|v| if v <= 0.5 { v * v / 3.0 } else { (((v - k) / a).exp() + b) / 12.0 });
    let y = 0.2627 * e[0] + 0.6780 * e[1] + 0.0593 * e[2];
    e.map(|x| x * peak * y.powf(1.2 + 0.42 * (peak / 1000.0).log10() - 1.0))
}
/// BT.2446-1 method A the other way: light of SDR (1 = 100 nits) -> share of `white` nits. The curve of the method goes from HDR to SDR, and is turned by halving.
fn method_a(light: f64, white: f64) -> f64 {
    let rho = |l: f64| 1.0 + 32.0 * (l / 10_000.0f64).powf(1.0 / 2.4);
    let forward = |x: f64| {
        let p = (1.0 + (rho(white) - 1.0) * x.powf(1.0 / 2.4)).ln() / rho(white).ln();
        let c = if p <= 0.7399 { 1.0770 * p } else if p < 0.9909 { -1.1510 * p * p + 2.7811 * p - 0.6302 } else { 0.5 * p + 0.5 };
        (((rho(100.0).ln() * c).exp() - 1.0) / (rho(100.0) - 1.0)).powf(2.4)
    };
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..60 {
        let m = 0.5 * (lo + hi);
        if forward(m) < light { lo = m } else { hi = m }
    }
    hi
}
fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * b.abs().max(1.0)
}
/// The criterion: 100 % SDR white lands at the nits that are set, however SDR comes into HDR, in PQ and HLG, for clips and for colours of graphics.
#[test]
fn sdr_white_is_at_the_nits_that_are_set() {
    for how in ["", "expand"] {
        for (out, peak) in [("pq", 1000.0), ("pq", 4000.0), ("hlg", 1000.0)] {
            for white in [120.0f64, 203.0, 400.0, 800.0] {
                let set = |c: &mut ColorSettings| (c.output, c.peak_nits, c.paper_white, c.sdr_to_hdr) = (out.into(), peak as f32, white as f32, how.into());
                let v = shown("rec709", &[[1.0; 3]], set)[0];
                let nits = if out == "pq" { v.map(pq) } else { hlg(v, peak) };
                assert!(nits.iter().all(|n| near(*n, white, 0.01)), "{how} {out} {peak} {white}: {nits:?}");
                // a colour of a title, a generator, a dip
                let (p, q) = {
                    let mut s = Setup::space(64, 64, "rec709");
                    set(&mut s.p.color);
                    s.build()
                };
                let plan = Plan::build(&p, &q, Time::ZERO, &opts(64, 64));
                let enc = titles::Encoding::of(&plan);
                let w = enc.swatch([1.0; 4]);
                let n = if out == "pq" { pq(w[0] as f64) } else { hlg([w[0] as f64, w[1] as f64, w[2] as f64], peak)[1] };
                assert!(near(n, white, 0.01), "a swatch: {how} {out} {white}: {n}");
                // and a grey of it is as bright as that of a clip
                let g = enc.swatch([0.5, 0.5, 0.5, 1.0]);
                let clip = shown("srgb", &[[0.5; 3]], set)[0];
                assert!((g[1] as f64 - clip[1]).abs() < 2e-3, "{how} {out} {white}: {} {}", g[1], clip[1]);
            }
        }
    }
}
/// The inverse tone mapping is method A of BT.2446-1; hue stays, and without it SDR is as bright against white as it was.
#[test]
fn sdr_is_expanded_by_the_published_curve() {
    let codes: Vec<f64> = (1..=24).map(|i| i as f64 / 24.0).collect();
    let px: Vec<C> = codes.iter().map(|c| [*c; 3]).chain([[0.8, 0.4, 0.2], [0.2, 0.5, 0.9]]).collect();
    for white in [203.0f64, 500.0, 1000.0] {
        let on = shown("rec709", &px, |c| (c.output, c.peak_nits, c.paper_white, c.sdr_to_hdr) = ("pq".into(), 1000.0, white as f32, "expand".into()));
        let off = shown("rec709", &px, |c| (c.output, c.peak_nits, c.paper_white) = ("pq".into(), 1000.0, white as f32));
        for (k, c) in codes.iter().enumerate() {
            let light = c.powf(2.4);
            let want = white * method_a(light, white);
            assert!(near(pq(on[k][1]), want, 0.02), "{white} {c}: {} want {want}", pq(on[k][1]));
            assert!(near(pq(off[k][1]), white * light, 0.02), "{white} {c}: {}", pq(off[k][1]));
        }
        // mid tones are darker than at once scaled to that white, and not under what a display of SDR shows
        let (g, d) = (pq(on[9][1]), pq(off[9][1]));
        assert!(g < d && g > 100.0 * codes[9].powf(2.4) * 0.95, "{white}: {g} {d}");
        for k in codes.len()..px.len() {
            let (a, b) = (on[k].map(pq), off[k].map(pq));
            let ratio = |v: C| [v[0] / v[1], v[2] / v[1]];
            assert!((0..2).all(|i| near(ratio(a)[i], ratio(b)[i], 0.02)), "{white}: {a:?} {b:?}");
            // the curve is read at the largest component of what is shown, whichever it is
            let top = b[0].max(b[1]).max(b[2]);
            let want = white * method_a(top / white, white) / top;
            assert!((0..3).all(|i| near(a[i], b[i] * want, 0.03)), "{white}: {a:?}, not {want} times {b:?}");
        }
    }
}
/// The EETF of BT.2408 annex 5, black at 0: nits made for `from` on a display of `to`.
fn eetf(n: f64, from: f64, to: f64) -> f64 {
    let top = pq_inv(from);
    let (e, max) = (pq_inv(n) / top, pq_inv(to) / top);
    let ks = 1.5 * max - 0.5;
    if e <= ks {
        return n;
    }
    let t = ((e - ks) / (1.0 - ks)).min(1.0);
    let (t2, t3) = (t * t, t * t * t);
    pq(((2.0 * t3 - 3.0 * t2 + 1.0) * ks + (t3 - 2.0 * t2 + t) * (1.0 - ks) + (3.0 * t2 - 2.0 * t3) * max) * top)
}
/// HDR in SDR by BT.2408: its reference white where that of SDR is, what is above rolled off into white; PQ and HLG. Otherwise HDR is rendered as light.
#[test]
fn hdr_goes_into_sdr_by_the_published_mapping() {
    let nits = [0.5, 2.0, 10.0, 26.0, 50.0, 100.0, 203.0, 400.0, 700.0, 1000.0, 4000.0];
    for white in [203.0, 100.0] {
        let px: Vec<C> = nits.iter().map(|n| [pq_inv(*n); 3]).chain([[pq_inv(150.0), pq_inv(60.0), pq_inv(30.0)]]).collect();
        let got = shown("pq", &px, |c| (c.output, c.paper_white, c.hdr_to_sdr) = ("rec2020".into(), white as f32, "bt2408".into()));
        let k = 100.0 / white;
        for (i, n) in nits.iter().enumerate() {
            let want = (eetf(n * k, 1000.0 * k, 100.0) / 100.0).powf(1.0 / 2.4);
            assert!((got[i][1] - want).abs() < 2e-3, "{white} {n}: {} want {want}", got[i][1]);
        }
        assert!(got[10][0] > 0.9985 && got[9][0] > 0.9985, "{:?}", got[9]);
        // a colour: on the largest component, so that its hue stays
        let l = got[11].map(|v| v.powf(2.4));
        assert!(near(l[1] / l[0], 60.0 / 150.0, 0.03) && near(l[2] / l[0], 30.0 / 150.0, 0.03), "{l:?}");
    }
    // HLG on its nominal display: 75 % is 203 nits
    let got = shown("hlg", &[[0.75; 3], [0.5; 3], [1.0; 3]], |c| (c.output, c.hdr_to_sdr) = ("rec709-g24".into(), "bt2408".into()));
    for (v, n) in got.iter().zip([hlg([0.75; 3], 1000.0)[0], hlg([0.5; 3], 1000.0)[0], 1000.0]) {
        let want = (eetf(n * 100.0 / 203.0, 100_000.0 / 203.0, 100.0) / 100.0).powf(1.0 / 2.4);
        assert!((v[1] - want).abs() < 3e-3, "{n}: {v:?} want {want}");
    }
    // what there was before there was a choice
    let was = shown("pq", &[[pq_inv(203.0); 3]], |c| c.output = "rec709-g24".into())[0];
    assert!((was[1] - got[0][1]).abs() > 5e-3, "{was:?}");
}
/// PQ is rolled off from what its file says it was made for: the brightest of it, no more than its mastering display had; 1000 nits where it says neither. HLG has no such.
#[test]
fn pq_is_mapped_by_what_its_file_says() {
    let nits = [5.0, 50.0, 150.0, 203.0, 300.0, 550.0, 900.0, 1500.0, 3900.0];
    let px: Vec<C> = nits.iter().map(|n| [pq_inv(*n); 3]).collect();
    let set = |c: &mut ColorSettings| (c.output, c.paper_white, c.hdr_to_sdr) = ("rec2020".into(), 203.0, "bt2408".into());
    let k = 100.0 / 203.0;
    let mut all = vec![];
    for (said, made) in [((0.0, 0.0), 1000.0), ((0.0, 4000.0), 4000.0), ((600.0, 0.0), 600.0), ((600.0, 4000.0), 600.0), ((4000.0, 1000.0), 1000.0), ((2500.0, 4000.0), 2500.0), ((180.0, 1000.0), 180.0)] {
        let got = shown_of("pq", said, &px, set);
        for (i, n) in nits.iter().enumerate() {
            let want = if made * k <= 100.0 { (n * k / 100.0).min(1.0) } else { eetf(n * k, made * k, 100.0) / 100.0 }.powf(1.0 / 2.4);
            assert!((got[i][1] - want).abs() < 2e-3, "{said:?} {n}: {} want {want}", got[i][1]);
        }
        all.push(got[5][1])
    }
    // (they differ where it counts)
    assert!(all[2] - all[0] > 0.004 && all[0] - all[1] > 0.02, "{all:?}");
    let hlg = |said| shown_of("hlg", said, &[[0.9; 3]], set)[0][1];
    assert_eq!(hlg((0.0, 0.0)), hlg((600.0, 4000.0)));
}
/// Emoji and pictures in a title are SDR as its other colours are: where SDR is expanded they are too, by the same curve.
#[test]
fn emoji_are_expanded_as_graphics_white_is() {
    let mut set = ParamSet::default();
    for (k, v) in [("text", serde_json::json!("\u{1F600}\u{1F34E}\u{1F535}")), ("size", serde_json::json!(160)), ("color", serde_json::json!([1, 1, 1, 1]))] {
        set.set_json(schemas::title(), k, &v, None).unwrap();
    }
    for (out, peak) in [("pq", 1000.0f64), ("hlg", 1000.0)] {
        for white in [203.0f64, 600.0] {
            let of = |expands: Option<pn_color::Expansion>| {
                let enc = titles::Encoding { expands, ..titles::Encoding::new(pn_color::space(out), white as f32, peak as f32) };
                let r = titles::Request { params: &set, t: Time::SECOND, tau: 1.0, dur: 4.0, w: 640, h: 360, enc };
                pn_render::read_image(&gpu().main, &titles::render_title(&gpu().main, &r).unwrap(), out).unwrap()
            };
            let (plain, wide) = (of(None), of(Some(pn_color::Expansion::new(white))));
            let nits = |p: &[f32; 4]| {
                let c = [p[0], p[1], p[2]].map(|v| v as f64);
                if out == "pq" { c.map(pq) } else { hlg(c, peak) }
            };
            let (mut n, mut moved) = (0, 0.0f64);
            for (a, b) in plain.px.iter().zip(&wide.px).filter(|(a, _)| a[3] > 0.999) {
                let (a, b) = (nits(a), nits(b));
                let top = a[0].max(a[1]).max(a[2]);
                if top < 2.0 {
                    continue;
                }
                let want = white * method_a((top / white).min(1.0), white) / top;
                assert!((0..3).all(|i| (b[i] - a[i] * want).abs() < 0.03 * top * want + 0.3), "{out} {white}: {a:?} {b:?}, not {want}");
                (n, moved) = (n + 1, moved.max((1.0 - want).abs()));
            }
            assert!(n > 5000 && moved > if white > 300.0 { 0.4 } else { 0.1 }, "{out} {white}: {n} {moved}");
        }
    }
}

// ------------------------------------------------------------------ the ends of a picture
fn mul(m: &M, v: C) -> C {
    std::array::from_fn(|i| (0..3).map(|k| m[i][k] * v[k]).sum())
}
fn mm(a: &M, b: &M) -> M {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}
fn inverse(m: &M) -> M {
    let c = |i: usize, j: usize| {
        let (a, b, p, q) = ((i + 1) % 3, (i + 2) % 3, (j + 1) % 3, (j + 2) % 3);
        m[a][p] * m[b][q] - m[a][q] * m[b][p]
    };
    let d: f64 = (0..3).map(|j| m[0][j] * c(0, j)).sum();
    std::array::from_fn(|i| std::array::from_fn(|j| c(j, i) / d))
}
fn xyz(p: [[f64; 2]; 3]) -> M {
    let of = |q: [f64; 2]| [q[0] / q[1], 1.0, (1.0 - q[0] - q[1]) / q[1]];
    let m: M = std::array::from_fn(|i| std::array::from_fn(|k| of(p[k])[i]));
    let s = mul(&inverse(&m), of([0.3127, 0.3290]));
    std::array::from_fn(|i| std::array::from_fn(|k| m[i][k] * s[k]))
}
const BT709: [[f64; 2]; 3] = [[0.64, 0.33], [0.30, 0.60], [0.15, 0.06]];
const BT2020: [[f64; 2]; 3] = [[0.708, 0.292], [0.170, 0.797], [0.131, 0.046]];
const P3: [[f64; 2]; 3] = [[0.680, 0.320], [0.265, 0.690], [0.150, 0.060]];
/// Light of the display, 1 = its peak.
fn lit(out: &str, c: C, peak: f64) -> C {
    match out {
        "pq" => c.map(|v| pq(v) / peak),
        "hlg" => hlg(c, peak).map(|n| n / peak),
        "p3d65-g26" => c.map(|v| v.max(0.0).powf(2.6)),
        "display-p3" => c.map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }),
        _ => c.map(|v| v.max(0.0).powf(2.4)),
    }
}
/// Saturated colours of a source, bright and dark.
fn colours() -> Vec<C> {
    let mut v: Vec<C> = vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 1.0, 0.0], [0.0, 1.0, 1.0], [1.0, 0.0, 1.0], [0.0; 3], [1.0; 3]];
    let mut s = 7u64;
    while v.len() < 64 {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        v.push([s >> 40 & 255, s >> 48 & 255, s >> 56 & 255].map(|x| x as f64 / 255.0));
    }
    v
}
/// The criterion: no pixel is outside of the gamut that was chosen; whatever the pictures are, in every output that holds more.
#[test]
fn no_pixel_is_outside_of_the_limit() {
    for (out, peak, prim) in [("pq", 1000.0, BT2020), ("pq", 400.0, BT2020), ("hlg", 1000.0, BT2020), ("rec2020", 100.0, BT2020), ("display-p3", 100.0, P3), ("p3d65-g26", 100.0, P3)] {
        for (limit, to) in [("p3", P3), ("rec709", BT709)] {
            if limit == "p3" && prim == P3 {
                continue;
            }
            let m = mm(&inverse(&xyz(to)), &xyz(prim));
            for source in ["slog3-sgamut3cine", "rec2020", "pq", "display-p3"] {
                for drt in ["pounce", "aces2", "none"] {
                    let set = |limit: &'static str| move |c: &mut ColorSettings| (c.output, c.peak_nits, c.drt, c.gamut_limit) = (out.into(), peak as f32, drt.into(), limit.into());
                    let mut outside = 0;
                    for (v, free) in shown(source, &colours(), set(limit)).iter().zip(shown(source, &colours(), set(""))) {
                        let l = mul(&m, lit(out, *v, peak));
                        assert!(l.iter().all(|x| *x > -1.5e-3 && *x < 1.003), "{out} {limit} {source} {drt}: {v:?} is {l:?}");
                        outside += mul(&m, lit(out, free, peak)).iter().any(|x| *x < -0.01) as usize;
                    }
                    // (without it some are)
                    assert!(outside > 1 || source == "display-p3" && limit == "p3", "{out} {limit} {source} {drt}: {outside}");
                }
            }
        }
    }
}
/// What lies well inside stays; what lies beyond is brought in softly: colours that were different stay different.
#[test]
fn colours_inside_stay_and_those_beyond_are_told_apart() {
    let grey: Vec<C> = (0..8).map(|i| [i as f64 / 8.0; 3]).chain([[0.5, 0.4, 0.35], [0.3, 0.45, 0.4], [0.35, 0.35, 0.5]]).collect();
    let set = |limit: &'static str| move |c: &mut ColorSettings| (c.output, c.peak_nits, c.gamut_limit) = ("pq".into(), 1000.0, limit.into());
    for (a, b) in shown("rec709", &grey, set("rec709")).iter().zip(shown("rec709", &grey, set(""))) {
        assert!((0..3).all(|c| (a[c] - b[c]).abs() < 1e-3), "{a:?} {b:?}");
    }
    // a row towards green of BT.2020: monotone, and no two ends alike
    let row: Vec<C> = (0..13).map(|i| [0.6 - 0.04 * i as f64, 0.6, 0.6 - 0.04 * i as f64]).collect();
    let m = mm(&inverse(&xyz(BT709)), &xyz(BT2020));
    let red: Vec<f64> = shown("rec2020", &row, set("rec709")).iter().map(|v| mul(&m, lit("pq", *v, 1000.0))).map(|l| l[0] / l[1]).collect();
    assert!(red.windows(2).all(|w| w[1] < w[0] - 1e-4), "{red:?}");
}
/// The white of the picture is that of D60 or of DCI where it was chosen, as bright as the display can show it; grey is grey of that white.
#[test]
fn the_white_of_the_picture_is_the_chosen_one() {
    for (out, peak, prim) in [("rec709", 100.0, BT709), ("p3d65-g26", 100.0, P3), ("pq", 1000.0, BT2020)] {
        for (white, xy) in [("d60", [0.32168, 0.33767]), ("dci", [0.314, 0.351]), ("", [0.3127, 0.3290])] {
            let px: Vec<C> = [1.0, 0.7, 0.4].map(|v| [v; 3]).to_vec();
            let got = shown("rec709", &px, |c| (c.output, c.peak_nits, c.paper_white, c.white) = (out.into(), peak as f32, 203.0, white.into()));
            for v in &got {
                let z = mul(&xyz(prim), lit(out, *v, peak));
                let s: f64 = z.iter().sum();
                assert!((z[0] / s - xy[0]).abs() < 6e-4 && (z[1] / s - xy[1]).abs() < 6e-4, "{out} {white}: {} {}", z[0] / s, z[1] / s);
            }
            let top = lit(out, got[0], peak).iter().fold(0.0, |a: f64, b| a.max(*b));
            let full = if out == "pq" { 0.203 } else { 1.0 };
            assert!(near(top, full, 0.01) || (top / full - 1.0).abs() < 0.01, "{out} {white}: {top}");
        }
    }
    // a picture that is a part of another is whitened once: a timeline in a timeline
    let set = |c: &mut ColorSettings| (c.output, c.white) = ("rec709".into(), "d60".into());
    let once = shown("rec709", &[[0.6; 3]], set)[0];
    let mut s = Setup::space(32, 32, "rec709");
    set(&mut s.p.color);
    let (p, q) = s.build();
    let mut p = (*p).clone();
    let outer = Sequence { width: 32, height: 32, rate: q.rate, video: vec![std::sync::Arc::new(Track { id: 7000, clips: vec![std::sync::Arc::new(Clip { id: 7001, kind: ClipKind::Compound, sequence: q.id, dur: Time::SECOND, ..Default::default() })], ..Default::default() })], ..Default::default() };
    let outer = p.add_sequence(outer);
    let p = std::sync::Arc::new(p);
    let mut pic = Pic::new(32, 32);
    pic.px.iter_mut().for_each(|c| *c = [0.6, 0.6, 0.6, 1.0]);
    let f = frame_rgba(&pic);
    let plan = Plan::build(&p, p.seq(outer).unwrap(), Time::ZERO, &RenderOpts { quality: Quality::High, exact: true, ..opts(32, 32) });
    let i = render_image_in(&gpu().main, &plan, &move |_: &Need| Some(f.clone()), fmt::RGBA32F).unwrap().0;
    let v = i.px[16 * 32 + 16];
    assert!((0..3).all(|c| (v[c] as f64 - once[c]).abs() < 2e-3), "{v:?} {once:?}");
}
/// Where neither was chosen there is no draw more than before.
#[test]
fn nothing_is_drawn_where_nothing_was_chosen() {
    let passes = |set: fn(&mut ColorSettings)| {
        let mut s = Setup::space(32, 32, "rec709");
        set(&mut s.p.color);
        let (p, q) = s.build();
        let plan = Plan::build(&p, &q, Time::ZERO, &opts(32, 32));
        let f = frame_rgba(&Pic::new(32, 32));
        let i = render_image_in(&gpu().main, &plan, &move |_: &Need| Some(f.clone()), fmt::RGBA16F).unwrap().1;
        (i.passes, plan.ends.is_some())
    };
    let plain = passes(|_| {});
    assert!(!plain.1);
    // a gamut that the output does not hold more than is no limit
    assert_eq!(passes(|c| c.gamut_limit = "rec709".into()), plain);
    assert_eq!(passes(|c| c.gamut_limit = "p3".into()), plain);
    let on = passes(|c| (c.output, c.gamut_limit) = ("pq".into(), "p3".into()));
    assert!(on.1 && on.0 == plain.0 + 1, "{on:?} {plain:?}");
}
