//! The rendering of new projects (`pounce2`) beside the one before it (`pounce`): colourful light keeps its hue over the whole circle, at several saturations and exposures, in
//! SDR and HDR, by two measures of hue; greys and skin are the same to the bit; nothing folds over; what is bright goes to white.
use pn_color::*;

type C = [f64; 3];
const OUTS: [(&str, f64); 4] = [("rec709", 100.0), ("display-p3", 100.0), ("pq", 1000.0), ("hlg", 1000.0)];
fn drt(d: Drt, from: Gamut, out: &str, peak: f64) -> DrtParams {
    DrtParams::new(d, from, space(out), peak)
}
/// OKLab (B. Ottosson 2020) of linear RGB: lightness, chroma, hue in degrees.
fn ok(g: Gamut, v: C) -> C {
    let m1 = Mat3([0.8189330101, 0.3618667424, -0.1288597137, 0.0329845436, 0.9293118715, 0.0361456387, 0.0482003018, 0.2643662691, 0.6338517070]);
    let m2 = Mat3([0.2104542553, 0.7936177850, -0.0040720468, 1.9779984951, -2.4285922050, 0.4505937099, 0.0259040371, 0.7827717662, -0.8086757660]);
    let o = m2.apply(m1.apply(g.to_xyz().apply(v)).map(f64::cbrt));
    [o[0], o[1].hypot(o[2]), o[2].atan2(o[1]).to_degrees()]
}
/// ICtCp (BT.2100-2, table 6) of light whose 1 is so many nits: intensity, chroma, hue in degrees.
fn itp(g: Gamut, v: C, nits: f64) -> C {
    let l = g.to(Gamut::Rec2020).apply(v.map(|x| x * nits));
    let m = Mat3([1688.0, 2146.0, 262.0, 683.0, 2951.0, 462.0, 99.0, 309.0, 3688.0].map(|x| x / 4096.0));
    let p = m.apply(l).map(|x| nits_to_pq(x.max(0.0)));
    let o = Mat3([2048.0, 2048.0, 0.0, 6610.0, -13613.0, 7003.0, 17933.0, -17390.0, -543.0].map(|x| x / 4096.0)).apply(p);
    [o[0], o[1].hypot(o[2]), o[2].atan2(o[1]).to_degrees()]
}
fn turn(from: f64, to: f64) -> f64 {
    (to - from + 180.0).rem_euclid(360.0) - 180.0
}
/// A colour of the circle (Rec.709 light, its brightest channel 1) by the hue and the saturation of its sRGB code.
fn circle(h: f64, s: f64) -> C {
    let f = |n: f64| {
        let k = (n + h / 60.0) % 6.0;
        Transfer::Srgb.decode(1.0 - s * k.min(4.0 - k).clamp(0.0, 1.0))
    };
    [f(5.0), f(3.0), f(1.0)]
}
fn of(c: C, light: f64) -> C {
    c.map(|x| x * light)
}
/// Up to the light of a white wall no colour is turned by more than 4 degrees of OKLab (saturated ones by 2.5) (`pounce` turns oranges by 11), and the light of its hue is the one that it has by
/// ICtCp too, as far as that measure agrees with itself for what the display shows.
#[test]
fn colourful_light_keeps_its_hue() {
    for (out, peak) in OUTS {
        let (new, old) = (drt(Drt::Pounce2, Gamut::Rec709, out, peak), drt(Drt::Pounce, Gamut::Rec709, out, peak));
        let g = new.out.gamut;
        let (mut most, mut was, mut pure) = ((0.0f64, 0, 0.0, 0), 0.0f64, 0.0f64);
        let (mut sum, mut sum_was) = ([0.0; 2], [0.0; 2]);
        for h in (0..360).step_by(5) {
            for s in [1.0, 0.95, 0.85, 0.7] {
                let c = circle(h as f64, s);
                for ev in -4..=0 {
                    let l = of(c, (ev as f64).exp2());
                    let (a, b) = (new.render(l), old.render(l));
                    let hue = ok(Gamut::Rec709, l)[2];
                    let (x, y) = (turn(hue, ok(g, a)[2]), turn(hue, ok(g, b)[2]));
                    if x.abs() > most.0.abs() {
                        most = (x, h, s, ev)
                    }
                    was = was.max(y.abs());
                    pure = pure.max(if s > 0.8 { x.abs() } else { 0.0 });
                    // (the second measure: the hue of the light at the luminance of the picture)
                    let k = |v: C| (g.luma()[0] * v[0] + g.luma()[1] * v[1] + g.luma()[2] * v[2]) / (0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2]);
                    let far = |v: C| turn(itp(Gamut::Rec709, of(l, k(v)), peak)[2], itp(g, v, peak)[2]).abs();
                    for (t, v, ok) in [(&mut sum, a, x), (&mut sum_was, b, y)] {
                        t[0] += ok.abs();
                        t[1] += far(v);
                    }
                }
            }
        }
        println!("{out}: at most {:.2} degrees (hue {}, saturation {}, {} stops; saturated {pure:.2}), it was {was:.2}; all in all {:.0} of {:.0} in OKLab, {:.0} of {:.0} in ICtCp", most.0, most.1, most.2, most.3, sum[0], sum_was[0], sum[1], sum_was[1]);
        assert!(most.0.abs() < 4.0 && pure < 2.5, "{out}: {most:?} {pure}");
        assert!(was > if out == "rec709" { 10.0 } else { 5.0 }, "{out}: {was}");
        assert!(sum[0] < 0.4 * sum_was[0] && sum[1] < 0.8 * sum_was[1], "{out}: {sum:?} of {sum_was:?}");
    }
}
/// The jackets that came out pink: hue and saturation of the code, as a colour picker tells them, of light that is exposed right and a stop over and under.
#[test]
fn oranges_are_orange() {
    let hsv = |v: C| {
        let (a, b) = (v[0].max(v[1]).max(v[2]), v[0].min(v[1]).min(v[2]));
        assert!(a == v[0]);
        ((v[1] - v[2]) / (a - b) * 60.0, (a - b) / a)
    };
    let (new, old) = (drt(Drt::Pounce2, Gamut::Rec709, "rec709", 100.0), drt(Drt::Pounce, Gamut::Rec709, "rec709", 100.0));
    for (code, hue) in [([235.0, 95.0, 25.0], 20.0), ([255.0, 80.0, 0.0], 18.8), ([237.0, 120.0, 40.0], 24.4)] {
        for ev in [-1.0, 0.0, 1.0f64] {
            let l = code.map(|c: f64| Transfer::Srgb.decode(c / 255.0) * ev.exp2());
            let ((h, s), (h0, s0)) = (hsv(new.apply(l)), hsv(old.apply(l)));
            println!("{code:?} {ev:+}: hue {h:.1} saturation {s:.2}, it was {h0:.1} {s0:.2}");
            assert!((h - hue).abs() < if ev > 0.0 { 9.0 } else { 6.0 } && (h - hue).abs() < 0.65 * (h0 - hue).abs() && s > s0, "{code:?} {ev:+}: hue {h:.1} saturation {s:.2}, it was {h0:.1} {s0:.2}");
        }
    }
}
/// Nothing is bought elsewhere: at no hue, saturation and exposure is the difference of hue that is seen (of chroma, not of degrees) larger than it was by more than 0.006 of
/// OKLab, a fifth of what is gained at the most, and what there is of that is over white.
#[test]
fn no_hue_pays_for_another() {
    for (out, peak) in OUTS {
        let (new, old) = (drt(Drt::Pounce2, Gamut::Rec709, out, peak), drt(Drt::Pounce, Gamut::Rec709, out, peak));
        let seen = |p: &DrtParams, l: C| {
            let (a, b) = (ok(Gamut::Rec709, l), ok(p.out.gamut, p.render(l)));
            2.0 * b[1] * (0.5 * turn(a[2], b[2]).to_radians()).sin().abs()
        };
        let (mut gain, mut loss) = ((0.0f64, 0, 0.0, 0), (0.0f64, 0, 0.0, 0));
        for h in (0..360).step_by(5) {
            for s in [1.0, 0.9, 0.7, 0.5, 0.4, 0.2] {
                for ev in -5..=6 {
                    let l = of(circle(h as f64, s), (ev as f64).exp2());
                    let d = seen(&old, l) - seen(&new, l);
                    if d > gain.0 {
                        gain = (d, h, s, ev)
                    }
                    if -d > loss.0 {
                        loss = (-d, h, s, ev)
                    }
                }
            }
        }
        println!("{out}: the most that is gained {gain:.4?}, that is lost {loss:.4?}");
        assert!(loss.0 < 0.006 && loss.0 < 0.2 * gain.0 && (loss.0 < 1e-3 || loss.3 > 0), "{out}: {loss:?}, {gain:?}");
    }
}
/// Greys, skin of every kind and what is no more colourful than that are the picture of `pounce` to the bit, whatever the exposure.
#[test]
fn what_is_not_colourful_is_the_same() {
    let skin = [[0.60, 0.40, 0.30], [0.36, 0.22, 0.155], [0.11, 0.062, 0.042], [0.70, 0.36, 0.24], [0.5459, 0.3009, 0.2203], [0.1727, 0.0844, 0.0578], [0.80, 0.62, 0.52]];
    for (out, peak) in OUTS {
        for clip in [None, Some(9.0)] {
            let of_ = |d| drt(d, Gamut::Rec709, out, peak).clip(clip);
            let (new, old) = (of_(Drt::Pounce2), of_(Drt::Pounce));
            for ev in -12..=16 {
                let k = (ev as f64 / 2.0).exp2();
                for c in skin.iter().chain(&[[0.18; 3], [1.0; 3]]) {
                    assert_eq!(new.apply(of(*c, k)).map(f64::to_bits), old.apply(of(*c, k)).map(f64::to_bits), "{out} {c:?} {k}");
                }
            }
            assert_ne!(new.apply([0.8, 0.1, 0.01]), old.apply([0.8, 0.1, 0.01]));
        }
    }
}
/// No two colours of Rec.2020 change places: the way from light to the code of the display turns nothing inside out, from six stops under grey to six over.
#[test]
fn nothing_folds_over() {
    for (out, peak) in OUTS {
        let p = drt(Drt::Pounce2, Gamut::Rec2020, out, peak);
        let mut n = 0;
        for h in 0..72 {
            for s in 1..=20 {
                for ev in -6..=6 {
                    let a = 0.18 * (ev as f64).exp2();
                    let f = |n: f64| {
                        let k = (n + (h as f64 * 5.0 + 0.3) / 60.0) % 6.0;
                        (1.0 - (s as f64 / 20.0 - 1e-3) * k.min(4.0 - k).clamp(0.0, 1.0)) * a
                    };
                    let c = [f(5.0), f(3.0), f(1.0)];
                    if p.apply(c).iter().any(|x| *x < 1e-3 || *x > 0.998) {
                        continue;
                    }
                    let step = 2e-5 * a;
                    let d: [C; 3] = std::array::from_fn(|k| {
                        let (mut u, mut v) = (c, c);
                        u[k] += step;
                        v[k] -= step;
                        let (u, v) = (p.apply(u), p.apply(v));
                        std::array::from_fn(|i| (u[i] - v[i]) / (2.0 * step) * a)
                    });
                    let det = d[0][0] * (d[1][1] * d[2][2] - d[1][2] * d[2][1]) - d[0][1] * (d[1][0] * d[2][2] - d[1][2] * d[2][0]) + d[0][2] * (d[1][0] * d[2][1] - d[1][1] * d[2][0]);
                    let size: f64 = d.iter().map(|v| v.iter().map(|x| x * x).sum::<f64>().sqrt()).product();
                    assert!(det > -1e-6 * size.max(1e-9), "{out}: {c:?} (hue {}, saturation {}, {ev} stops) is turned inside out: {:.2e}", h * 5, s as f64 / 20.0, det / size);
                    n += 1;
                }
            }
        }
        assert!(n > 10_000, "{out}: {n}");
    }
}
/// A ramp of one colour rises in every channel and its chroma rises to one top and falls from there: nothing comes back on the way to white. What clipped in all channels is white.
#[test]
fn colours_go_to_white() {
    for (out, peak) in OUTS {
        let p = drt(Drt::Pounce2, Gamut::Rec709, out, peak);
        for h in (0..360).step_by(15) {
            for s in [1.0, 0.8, 0.6, 0.3] {
                let (mut last, mut top, mut down) = ([0.0; 3], 0.0f64, 0.0f64);
                for i in 0..=160 {
                    let v = p.render(of(circle(h as f64, s), 0.02 * (i as f64 / 10.0).exp2()));
                    assert!((0..3).all(|k| v[k] >= last[k] - 1e-4), "{out} hue {h} saturation {s}, step {i}: {v:?} after {last:?}");
                    let c = ok(p.out.gamut, v)[1];
                    if c > top {
                        assert!(top == 0.0 || down < 2e-3, "{out} hue {h} saturation {s}, step {i}: {c} after {top} and {down} less");
                        top = c
                    }
                    down = top - c;
                    last = v;
                }
                assert!(down > 0.8 * top, "{out} hue {h} saturation {s}: {down} of {top}");
            }
        }
    }
    let p = drt(Drt::Pounce2, Gamut::Rec709, "rec709", 100.0).clip(Some(9.0));
    for c in [[9.2, 9.0, 8.6], [9.1; 3]] {
        assert!(p.apply(c).iter().all(|v| *v > 0.998), "{:?}", p.apply(c));
    }
}
/// A photograph in HDR is the one of SDR up to half of its white.
#[test]
fn photographs_above_white() {
    let hdr = space("p3d65-pq");
    let sdr = DrtParams::new(Drt::Pounce2, Gamut::DavinciWide, ColorSpace { tf: Transfer::Gamma24, ..hdr }, 100.0);
    let all = sdr.clone().above(hdr, 203.0, 1.0);
    for i in 0..100 {
        let x = 0.002 * 1.09f64.powi(i);
        for v in [[x; 3], [x, 0.3 * x, 0.1 * x], [0.1 * x, 0.3 * x, x]] {
            let (a, h) = (sdr.render(v), all.apply(v).map(|c| pq_to_nits(c) / 203.0));
            assert!(a.iter().any(|c| *c > 0.5) || (0..3).all(|c| (a[c] - h[c]).abs() < 1e-4), "{v:?}: {a:?} {h:?}");
        }
    }
}
/// Saturated colours through a LUT of 65 points are a third of an 8-bit step off in the mean (it was a sixth), through one of 33 points a step.
#[test]
fn a_lut_holds_it() {
    let s = space("dlog-dgamut");
    let far = |d: Drt, n: usize| {
        let p = DrtParams::new(d, s.gamut, space("rec709"), 100.0).clip(s.tf.sensor_clip());
        let f = |v: [f32; 3]| p.apply(v.map(|x| s.tf.decode(x as f64))).map(|x| x as f32);
        let lut = Lut::from_fn(n, "t", f);
        let mut sum = 0.0;
        for h in (0..360).step_by(5) {
            for sat in [1.0, 0.8, 0.5] {
                for ev in -4..=2 {
                    let v = Gamut::Rec709.to(s.gamut).apply(of(circle(h as f64, sat), (ev as f64).exp2())).map(|x| s.tf.encode(x) as f32);
                    let (a, b) = (f(v), lut.sample(v));
                    sum += (0..3).map(|k| (a[k] - b[k]).abs() as f64).fold(0.0, f64::max);
                }
            }
        }
        sum / (72.0 * 3.0 * 7.0)
    };
    for n in [33, 65] {
        let (new, old) = (far(Drt::Pounce2, n), far(Drt::Pounce, n));
        println!("{n} points: {new:.5}, it was {old:.5}");
        assert!(new < if n == 65 { 0.0015 } else { 0.005 }, "{n}: {new} {old}");
    }
}
/// A photograph that was made to look as its camera showed it (`late_blue`): bright blue has more colour; whatever is not blue, and what is hardly coloured, is the same to the bit; light
/// that gets brighter goes evenly to white all the same.
#[test]
fn blue_goes_to_white_later() {
    for (out, peak) in OUTS {
        let was = drt(Drt::Pounce2, Gamut::Rec709, out, peak);
        let now = was.clone().late_blue(true);
        let at = |d: &DrtParams, c: C, stops: f64| d.apply(c.map(|x| x * stops.exp2()));
        for c in [[1.0; 3], [0.99, 1.0, 1.03], [1.0, 0.1, 0.05], [1.0, 0.65, 0.5], [0.5, 0.32, 0.25], [1.0, 0.8, 0.1], [0.3, 0.6, 0.15], [0.1, 1.0, 0.2], [0.1, 1.0, 0.95], [1.0, 0.1, 0.9]] {
            (-40..40).for_each(|s| assert_eq!(at(&was, c, s as f64 / 8.0), at(&now, c, s as f64 / 8.0), "{out}: {c:?}"));
        }
        for c in [[0.12, 0.35, 1.0], [0.05, 0.35, 1.0], [0.02, 0.12, 1.0], [0.0, 0.0, 1.0], [0.25, 0.45, 1.0]] {
            if peak == 100.0 {
                let (a, b) = (at(&was, c, 1.0), at(&now, c, 1.0));
                assert!(a[0] - b[0] > 0.03 && (a[2] - b[2]).abs() < 0.01, "{out}: {c:?} was {a:.3?}, is {b:.3?}");
            }
            // (no channel falls, and none rises in steps that are larger than they were)
            let most = |d: &DrtParams| (-40..96).map(|s| { let (p, q) = (at(d, c, s as f64 / 8.0), at(d, c, (s + 1) as f64 / 8.0)); (0..3).map(|k| { assert!(q[k] > p[k] - 2e-3, "{out}: {c:?} {s}: {p:?}, then {q:?}"); q[k] - p[k] }).fold(0.0, f64::max) }).fold(0.0, f64::max);
            assert!(most(&now) < 1.3 * most(&was), "{out}: {c:?} {} {}", most(&was), most(&now));
            let end = at(&now, c, 12.0);
            assert!(end.iter().all(|v| end[2] - v < 0.02), "{out}: {c:?} ends at {end:?}");
        }
    }
}
