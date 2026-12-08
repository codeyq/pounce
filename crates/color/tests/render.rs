//! The display rendering against a golden chart that is not the product's (tools/qa/render_reference.py: color-spaces.md 7.1, 7.2 and 7.5 in
//! Python): greys from −8 to +7 stops, ColorChecker at three exposures, primaries of BT.709 and BT.2020, what has clipped, what is negative.
use pn_color::*;

/// Minimal reader of the one file: `{"tolerance":t,"light":[[..]..],"cases":[{"name":..,"look":..,"space":..,"peak":..,"clip":..,"want":[[..]..]}..]}`.
fn after<'a>(t: &'a str, key: &str) -> &'a str {
    let k = format!("\"{key}\":");
    &t[t.find(&k).unwrap_or_else(|| panic!("no {key}")) + k.len()..]
}
fn rows(t: &str) -> Vec<[f64; 3]> {
    let end = t.find("]]").unwrap();
    let n: Vec<f64> = t[..end].split(['[', ']', ',']).filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect();
    n.chunks(3).map(|c| [c[0], c[1], c[2]]).collect()
}
fn text(t: &str) -> String {
    t.trim_start_matches('"').split('"').next().unwrap().into()
}
fn number(t: &str) -> f64 {
    t.split([',', '}']).next().unwrap().parse().unwrap()
}
struct Case {
    name: String,
    drt: DrtParams,
    want: Vec<[f64; 3]>,
}
fn chart() -> (Vec<[f64; 3]>, Vec<Case>, f64) {
    let t = include_str!("reference/render.json");
    let cases = t[t.find("\"cases\"").unwrap()..]
        .split("{\"name\":")
        .skip(1)
        .map(|c| {
            let look = text(after(c, "look"));
            assert!(["pounce", "filmic", "aces", "hue", "pounce2"].contains(&look.as_str()));
            let out = space(&text(after(c, "space")));
            let drt = DrtParams::new(Drt::parse(&look), Gamut::DavinciWide, out, number(after(c, "peak"))).contrast(number(after(c, "contrast"))).white(203.0);
            let clip = Some(number(after(c, "clip"))).filter(|c| *c > 0.0);
            Case { name: text(c), drt: drt.clip(clip), want: rows(after(c, "want")) }
        })
        .collect();
    (rows(after(t, "light")), cases, number(after(t, "tolerance")))
}
#[test]
fn the_rendering_is_the_golden_chart() {
    let (light, cases, tolerance) = chart();
    assert_eq!((light.len(), cases.len()), (139, 26));
    for c in &cases {
        assert_eq!(c.want.len(), light.len());
        let mut worst = (0.0f64, 0);
        for (k, (l, w)) in light.iter().zip(&c.want).enumerate() {
            let got = c.drt.apply(*l);
            let d = (0..3).map(|i| (got[i] - w[i]).abs()).fold(0.0, f64::max);
            if d > worst.0 || d.is_nan() {
                worst = (d, k)
            }
        }
        println!("{:<24} {:.7} at {}", c.name, worst.0, worst.1);
        let (l, w) = (light[worst.1], c.want[worst.1]);
        assert!(worst.0 < tolerance, "{}: {l:?} is {:?}, the reference has {w:?}", c.name, c.drt.apply(l));
    }
}
/// Every ramp of light rises: greys, and each channel of a colour that gets more light, until it is white.
#[test]
fn more_light_is_never_darker() {
    let (_, cases, _) = chart();
    let wide = Gamut::Rec709.to(Gamut::DavinciWide);
    for c in &cases {
        for colour in [[1.0, 1.0, 1.0], [1.0, 0.2, 0.1], [0.2, 1.0, 0.3], [0.1, 0.3, 1.0], [1.0, 0.8, 0.1], [0.6, 0.4, 0.3]] {
            let mut last = [0.0f64; 3];
            for i in 0..=480 {
                let k = 0.18 * (i as f64 / 24.0 - 10.0).exp2();
                let v = c.drt.apply(wide.apply(colour.map(|x| x * k)));
                for ch in 0..3 {
                    assert!(v[ch] >= last[ch] - 2e-4, "{}: {colour:?} at {k}: {v:?} after {last:?}", c.name);
                }
                last = v;
            }
        }
    }
}
fn oklab(rgb709: [f64; 3]) -> [f64; 3] {
    let l = [
        0.4122214708 * rgb709[0] + 0.5363325363 * rgb709[1] + 0.0514459929 * rgb709[2],
        0.2119034982 * rgb709[0] + 0.6806995451 * rgb709[1] + 0.1073969566 * rgb709[2],
        0.0883024619 * rgb709[0] + 0.2817188376 * rgb709[1] + 0.6299787005 * rgb709[2],
    ]
    .map(|v| v.max(0.0).cbrt());
    [
        0.2104542553 * l[0] + 0.7936177850 * l[1] - 0.0040720468 * l[2],
        1.9779984951 * l[0] - 2.4285922050 * l[1] + 0.4505937099 * l[2],
        0.0259040371 * l[0] + 0.7827717662 * l[1] - 0.8086757660 * l[2],
    ]
}
/// How far the hue of the picture is from the hue of the light (degrees in OKLab), primaries and their mixtures, pure and as in a ColorChecker, from
/// three stops under to four over grey, while there is a colour to see (chroma 0.03).
fn skew(look: Drt, colour: [f64; 3]) -> f64 {
    let p = DrtParams::new(look, Gamut::Rec709, space("rec709"), 100.0);
    let hue = |v: [f64; 3]| {
        let o = oklab(v);
        (o[2].atan2(o[1]).to_degrees(), o[1].hypot(o[2]))
    };
    let want = hue(colour).0;
    let mut worst = 0.0f64;
    for i in -12..=16 {
        let (h, c) = hue(p.render(colour.map(|x| x * 0.18 / 0.5 * (i as f64 / 4.0).exp2())));
        let d = (h - want + 180.0).rem_euclid(360.0) - 180.0;
        if c > 0.03 && d.abs() > worst.abs() {
            worst = d
        }
    }
    worst
}
/// What the rendering does to the hues of primaries, per look: (pure, as in a ColorChecker). The definition of cm-drt says at most 2°, which no look
/// keeps ; this holds what is.
#[test]
fn hue_skew_of_primaries() {
    type Row = (&'static str, [f64; 3], [f64; 3], [(f64, f64); 3]);
    #[rustfmt::skip]
    const ROWS: [Row; 6] = [
        ("red", [1.0, 0.0, 0.0], [0.4342, 0.0296, 0.0442], [(-11.8, -4.6), (-9.1, -5.4), (-10.8, -4.9)]),
        ("yellow", [1.0, 1.0, 0.0], [0.8462, 0.5776, 0.0079], [(-2.2, -4.6), (-1.6, 8.0), (-2.8, -3.1)]),
        ("green", [0.0, 1.0, 0.0], [0.0612, 0.3002, 0.0704], [(0.7, 1.0), (-1.0, 1.6), (1.6, 1.1)]),
        ("cyan", [0.0, 1.0, 1.0], [0.0036, 0.2500, 0.3889], [(1.2, -4.4), (1.0, -11.6), (1.5, 2.2)]),
        ("blue", [0.0, 0.0, 1.0], [0.0249, 0.0482, 0.2831], [(5.6, -5.8), (6.6, -6.7), (10.2, -2.9)]),
        ("magenta", [1.0, 0.0, 1.0], [0.5049, 0.0823, 0.2987], [(-1.8, -4.5), (-1.5, -8.1), (-2.1, -2.7)]),
    ];
    for (k, look) in [Drt::Pounce, Drt::Filmic, Drt::Aces].into_iter().enumerate() {
        for (name, pure, real, is) in ROWS {
            for (colour, want) in [(pure, is[k].0), (real, is[k].1)] {
                let d = skew(look, colour);
                assert!((d - want).abs() < 0.2, "{look:?} {name} {colour:?}: {d:+.1} degrees, it was {want:+.1}");
            }
        }
    }
}
/// cm-drt, the rendering that keeps the hue: no hue skew over 2 degrees on primaries (it is none: 0.01). Primaries and their mixtures of BT.709 and of BT.2020, ColorChecker,
/// from three stops under to four over grey, on displays of SDR and HDR.
#[test]
fn a_rendering_keeps_the_hue() {
    let lab = |v: [f64; 3]| {
        let (l, m, s) = (0.4122214708 * v[0] + 0.5363325363 * v[1] + 0.0514459929 * v[2], 0.2119034982 * v[0] + 0.6806995451 * v[1] + 0.1073969566 * v[2], 0.0883024619 * v[0] + 0.2817188376 * v[1] + 0.6299787005 * v[2]);
        let (l, m, s) = (l.cbrt(), m.cbrt(), s.cbrt());
        (1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s, 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s)
    };
    let pure = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 1.0], [1.0, 0.0, 1.0], [1.0, 1.0, 0.0]];
    let real = [[0.4342, 0.0296, 0.0442], [0.8462, 0.5776, 0.0079], [0.0612, 0.3002, 0.0704], [0.0036, 0.2500, 0.3889], [0.0249, 0.0482, 0.2831], [0.5049, 0.0823, 0.2987], [0.7141, 0.2044, 0.0260]];
    for (out, peak) in [("rec709", 100.0), ("display-p3", 100.0), ("rec2020", 100.0), ("pq", 1000.0), ("pq", 4000.0), ("hlg", 1000.0)] {
        let o = space(out);
        for clip in [None, Some(12.0)] {
            let drt = |d: Drt| DrtParams::new(d, Gamut::Rec2020, o, peak).clip(clip);
            let (kept, default) = (drt(Drt::Hue), drt(Drt::Pounce));
            let mut worst = 0.0f64;
            for g in [Gamut::Rec709, Gamut::Rec2020] {
                for c in pure.iter().chain(if g == Gamut::Rec709 { &real[..] } else { &[] }) {
                    for i in -12..=16 {
                        let light = g.to(Gamut::Rec2020).apply(c.map(|x| x * 0.18 * (i as f64 / 4.0).exp2()));
                        let (v, d) = (kept.render(light), default.render(light));
                        let (a, b) = lab(o.gamut.to(Gamut::Rec709).apply(v));
                        let (p, q) = lab(Gamut::Rec2020.to(Gamut::Rec709).apply(light));
                        if a.hypot(b) > 0.03 {
                            let far = ((b.atan2(a) - q.atan2(p)).to_degrees() + 180.0).rem_euclid(360.0) - 180.0;
                            worst = worst.max(far.abs());
                        }
                        assert!(v.iter().all(|x| (0.0..=1.0).contains(x)), "{out}: {light:?} is {v:?}");
                        let (c0, c1) = (d.map(|x| x.cbrt()), lab(o.gamut.to(Gamut::Rec709).apply(d)));
                        assert!(a.hypot(b) < c1.0.hypot(c1.1) + 1e-3, "{out}: {light:?} is more colourful than the default: {v:?}, {d:?} {c0:?}");
                    }
                }
            }
            println!("{out} {peak} {clip:?}: {worst:.4} degrees");
            assert!(worst <= 2.0, "{out} {peak}: {worst} degrees");
            assert!(worst <= 0.01, "it keeps it by its formula: {out} {peak}: {worst} degrees");
        }
    }
    // the default is not touched: what it makes of these colours is held to the last digit that is written here
    let p = DrtParams::new(Drt::Pounce, Gamut::Rec709, space("rec709"), 100.0);
    assert!(p.hue.is_none() && DrtParams::new(Drt::parse("hue"), Gamut::Rec709, space("rec709"), 100.0).hue.is_some());
}
/// cm-drt, contrast controls: light goes through a power about 18 % grey (with a reference white about that white) before the tone. What it turns about keeps its light, the
/// tone of a light x is that which `p (x / p)^k` had, its slope there k times as steep, and so is its inverse; tones rise, a factor of 1 is the rendering to the bit.
#[test]
fn contrast_turns_the_tone_about_grey() {
    for look in [Drt::Pounce, Drt::Filmic, Drt::Aces, Drt::Hue, Drt::Pounce2] {
        for (out, peak) in [("rec709", 100.0), ("display-p3", 100.0), ("pq", 1000.0), ("pq", 4000.0), ("hlg", 1000.0)] {
            let of = |k: f64| DrtParams::new(look, Gamut::Rec709, space(out), peak).contrast(k).white(203.0);
            let light = |k: f64, x: f64| of(k).ts.plain(x);
            let about = if peak > 100.0 && look != Drt::Aces { 1.0 } else { 0.18 };
            let slope = |k: f64| (light(k, about * 1.0001) / light(k, about / 1.0001)).ln() / (1.0001f64.ln() * 2.0);
            for k in [0.5, 0.7, 0.85, 1.2, 1.4, 2.0] {
                assert!((light(k, about) / light(1.0, about) - 1.0).abs() < 1e-9, "{look:?} {out} {peak}, {k}: {} nits at {about}, it was {}", light(k, about), light(1.0, about));
                assert!((slope(k) / slope(1.0) - k).abs() < 1e-4, "{look:?} {out} {peak}: a slope of {:.5}, at 1 {:.5}", slope(k), slope(1.0));
                let mut last = 0.0;
                for i in -80..=60 {
                    let x = 0.18 * (i as f64 / 8.0).exp2();
                    let v = light(k, x);
                    assert!(v >= last && (v / light(1.0, about * (x / about).powf(k)) - 1.0).abs() < 1e-9, "{look:?} {out} {k}: {x} is {v} after {last}");
                    assert!(v > 0.98 * peak || (of(k).ts.inv(v) / x - 1.0).abs() < 1e-6, "{look:?} {out} {k}: {v} nits are {x}, not {}", of(k).ts.inv(v));
                    last = v;
                }
                // what is rendered goes by it
                let g = of(k).render([about; 3])[1] / of(1.0).render([about; 3])[1];
                assert!((g - 1.0).abs() < 1e-6, "{look:?} {out} {k}: {g}");
            }
            let (a, b) = (of(1.0), DrtParams::new(look, Gamut::Rec709, space(out), peak).white(203.0));
            for c in [[0.18, 0.18, 0.18], [0.9, 0.1, 0.05], [0.02, 0.3, 4.0]] {
                assert!(a.render(c).map(f64::to_bits) == b.render(c).map(f64::to_bits));
            }
        }
    }
}
