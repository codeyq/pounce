//! hw-probe: a simulated probe before a display with a known error: the LUT that is made of its readings makes the display what it should be, to a CIEDE2000 of 1.
use pn_color::calibrate::*;
use pn_color::*;

fn readings(d: &mut Simulated, set: &str) -> Vec<Reading> {
    patches(set).iter().map(|p| Reading { code: p.code, light: d.read(p.code).unwrap() }).collect()
}
struct Fixed {
    model: Model,
    target: Target,
    lut: Lut,
}
fn fixed(d: &mut Simulated, space: &str, set: &str, n: usize) -> Fixed {
    let m = Model::fit(&readings(d, set)).unwrap();
    let sp = Target::space(space).unwrap();
    let target = Target::new(sp, m.most(sp.space.gamut.white()), m.black());
    let lut = m.lut(&target, n, "t");
    Fixed { model: m, lut, target }
}
/// How far the display is from what it should be, with the LUT and without: the mean and the most of many codes.
fn off(d: &Simulated, x: &Fixed, with: bool, codes: &[[f64; 3]]) -> (f64, f64, [f64; 3]) {
    let t = if with { x.target.clone() } else { Target::new(x.target.space, d.light([1.0; 3])[1], d.light([0.0; 3])) };
    let v: Vec<f64> = codes
        .iter()
        .map(|c| {
            let sent = if with { x.lut.sample(c.map(|v| v as f32)).map(f64::from) } else { *c };
            t.off(&Reading { code: *c, light: d.light(sent) })
        })
        .collect();
    let k = (0..v.len()).max_by(|a, b| v[*a].total_cmp(&v[*b])).unwrap();
    (v.iter().sum::<f64>() / v.len() as f64, v[k], codes[k])
}
/// The colours that a report is of, and a thousand others.
fn codes(space: &str) -> Vec<[f64; 3]> {
    let mut v: Vec<[f64; 3]> = checks(Target::space(space).unwrap().space).into_iter().map(|p| p.code).collect();
    let mut s = 11u64;
    let mut next = || {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (s >> 40) as f64 / (1u64 << 24) as f64
    };
    v.extend((0..1000).map(|_| [next(), next(), next()]));
    v
}
/// Displays, each wrong in its own way, all of them able to show Rec.709.
fn wrong() -> Vec<(&'static str, Simulated)> {
    let wide = [(0.680, 0.320), (0.265, 0.690), (0.150, 0.060)];
    let d = Simulated::default;
    vec![
        ("as it should be", d()),
        ("gamma", Simulated { gamma: [2.2; 3], ..d() }),
        ("gamma of each", Simulated { gamma: [2.1, 2.35, 2.6], ..d() }),
        ("white", Simulated { white: (0.2848, 0.2932), primaries: wide, ..d() }),
        ("warm white", Simulated { white: (0.3457, 0.3585), primaries: wide, ..d() }),
        ("primaries", Simulated { primaries: [(0.690, 0.308), (0.250, 0.700), (0.148, 0.052)], ..d() }),
        ("black", Simulated { black: [0.14, 0.15, 0.19], ..d() }),
        ("a curve", Simulated { bent: 0.25, ..d() }),
        ("channels that mix", Simulated { mixed: 0.08, primaries: wide, ..d() }),
        ("all of it", Simulated { gamma: [2.15, 2.25, 2.3], white: (0.297, 0.311), primaries: wide, black: [0.05, 0.05, 0.07], bent: -0.12, mixed: 0.04, peak: 143.0, ..d() }),
    ]
}
/// What the display can show of them.
fn shown(x: &Fixed, c: &[[f64; 3]]) -> Vec<[f64; 3]> {
    c.iter().filter(|c| x.model.corrected(&x.target, **c).1 < 0.3).copied().collect()
}
#[test]
fn a_known_error_is_corrected_to_one() {
    let all = codes("rec709");
    for set in SETS {
        for (what, mut d) in wrong() {
            let x = fixed(&mut d, "rec709", set, 33);
            let c = shown(&x, &all);
            // (where channels mix, the most saturated colours have less light than white has: no codes make more)
            assert!(c.len() == all.len() || d.mixed > 0.0 && c.len() * 10 > all.len() * 9, "{set}, {what}: {} of {}", c.len(), all.len());
            let (a, b) = (off(&d, &x, false, &c), off(&d, &x, true, &c));
            println!("{set}, {what}: {:.2} (up to {:.2}) before, {:.3} (up to {:.3}) after", a.0, a.1, b.0, b.1);
            assert!(b.1 <= 1.0, "{set}, {what}: {b:?}");
            assert!(what == "as it should be" || a.1 > 3.0, "{what} is no error: {a:?}");
            // white is the white that it should be, with nearly all the light that it has for it
            let w = d.light(x.lut.sample([1.0; 3]).map(f64::from));
            assert!((xy(w).0 - 0.3127).abs() < 5e-4 && (xy(w).1 - 0.3290).abs() < 5e-4, "{what}: {:?}", xy(w));
            // and black has no more light than it must
            assert!(x.lut.sample([0.0; 3]).into_iter().all(|v| v < 1e-3), "{what}: {:?}", x.lut.sample([0.0; 3]));
            let top = x.lut.sample([1.0; 3]).into_iter().fold(0.0, f32::max);
            assert!(top > 0.995, "{what}: {top}");
        }
    }
}
/// A probe says another number every time: two thousandths of the light are more than those that are sold say of themselves.
#[test]
fn readings_that_vary_are_corrected_too() {
    let all = codes("rec709");
    for set in SETS {
        for (what, d) in wrong() {
            let mut d = Simulated { noise: 0.002, ..d };
            let x = fixed(&mut d, "rec709", set, 33);
            let b = off(&d, &x, true, &shown(&x, &all));
            assert!(b.1 <= 1.0, "{set}, {what}: {b:?}");
        }
    }
}
#[test]
fn other_spaces_are_calibrated_to_as_well() {
    let wide = Simulated { primaries: [(0.695, 0.304), (0.243, 0.720), (0.147, 0.050)], white: (0.301, 0.318), gamma: [2.2, 2.25, 2.3], black: [0.02, 0.02, 0.03], peak: 180.0, ..Default::default() };
    for (space, n) in [("rec709", 17), ("rec709", 65), ("rec709-g22", 33), ("srgb", 33), ("display-p3", 33), ("p3d65-g24", 33), ("p3d65-g26", 33)] {
        let mut d = wide.clone();
        let x = fixed(&mut d, space, "standard", n);
        let all = codes(space);
        let c = shown(&x, &all);
        // (at the edge of what it has, some are beyond it)
        assert!(c.len() + 20 > all.len(), "{space}: {} of {}", c.len(), all.len());
        let b = off(&d, &x, true, &c);
        println!("{space}, {n} points: {b:.3?}");
        assert!(b.1 <= 1.0, "{space}, {n}: {b:?}");
    }
    // Rec.2020 is wider than this display: what it has is right, what it has not is as near as it can be
    let mut d = wide.clone();
    let x = fixed(&mut d, "rec2020", "standard", 33);
    let all = codes("rec2020");
    let c = shown(&x, &all);
    assert!(c.len() > all.len() / 3 && c.len() < all.len() * 95 / 100, "{} of {}", c.len(), all.len());
    let b = off(&d, &x, true, &c);
    assert!(b.0 < 0.3, "{b:?}");
    assert!(x.model.corrected(&x.target, [0.0, 1.0, 0.0]).1 > 2.0);
    for no in ["pq", "hlg", "dcdm", "rec709-scene", "linear-rec709", "slog3-sgamut3cine"] {
        assert!(Target::space(no).unwrap_err().to_string().contains("SDR"), "{no}");
    }
}
/// What a display should be, in numbers of the standards.
#[test]
fn targets_are_those_of_the_standards() {
    let sp = |id: &str| Target::space(id).unwrap();
    // BT.1886 annex 1, worked out by its own a and b
    for (lw, lb) in [(100.0f64, 0.1f64), (100.0, 0.01), (350.0, 0.35)] {
        let g = 2.4;
        let a = (lw.powf(1.0 / g) - lb.powf(1.0 / g)).powf(g);
        let b = lb.powf(1.0 / g) / (lw.powf(1.0 / g) - lb.powf(1.0 / g));
        let t = Target::new(sp("rec709"), lw, [lb * 0.95, lb, lb * 1.4]);
        assert!((0..3).all(|i| (t.light([0.0; 3])[i] - [lb * 0.95, lb, lb * 1.4][i]).abs() < 1e-9), "black has the colour that it has");
        for v in [0.0, 0.05, 0.2, 0.5, 0.75, 1.0] {
            let want = a * (v + b).max(0.0).powf(g);
            let y = t.light([v; 3])[1];
            assert!((y - want).abs() < 1e-6 * lw, "{lw} {lb} {v}: {y} {want}");
        }
    }
    // with no light in black it is a power of 2.4; the primaries and the white are those of BT.709 and of P3
    let t = Target::new(sp("rec709"), 100.0, [0.0; 3]);
    assert!((t.light([0.5; 3])[1] - 100.0 * 0.5f64.powf(2.4)).abs() < 1e-9);
    for (id, p) in [("rec709", [(0.64, 0.33), (0.30, 0.60), (0.15, 0.06)]), ("rec2020", [(0.708, 0.292), (0.170, 0.797), (0.131, 0.046)]), ("display-p3", [(0.68, 0.32), (0.265, 0.69), (0.15, 0.06)])] {
        let t = Target::new(sp(id), 100.0, [0.0; 3]);
        for k in 0..3 {
            let c = xy(t.light(std::array::from_fn(|i| if i == k { 1.0 } else { 0.0 })));
            assert!((c.0 - p[k].0).abs() < 1e-9 && (c.1 - p[k].1).abs() < 1e-9, "{id} {k}: {c:?}");
        }
        let w = xy(t.light([1.0; 3]));
        assert!((w.0 - 0.3127).abs() < 1e-9 && (w.1 - 0.3290).abs() < 1e-9);
    }
    // correlated colour temperatures of the CIE's illuminants (CIE 15): A 2856, D50 5003, D65 6504
    for (w, k) in [((0.44757, 0.40745), 2856.0), ((0.34567, 0.35850), 5003.0), ((0.31271, 0.32902), 6504.0)] {
        assert!((cct(w) - k).abs() < 6.0, "{w:?}: {}", cct(w));
    }
    assert_eq!(from_yxy([100.0, 0.3127, 0.329]).map(|x| (x * 10.0).round()), [950.0, 1000.0, 1089.0]);
}
/// The figures of a report: of a display whose error is known they are that error.
#[test]
fn figures_are_those_of_the_display() {
    let mut d = Simulated { gamma: [2.2; 3], white: (0.2990, 0.3149), peak: 120.0, black: [0.1, 0.11, 0.12], ..Default::default() };
    let r = readings(&mut d, "standard");
    let t = Target::new(Target::space("rec709").unwrap(), d.light([1.0; 3])[1], d.light([0.0; 3]));
    let s = summary(&t, &r).unwrap();
    assert!((s.gamma.unwrap() - 2.2).abs() < 0.01 && (s.white - 120.11).abs() < 1e-6 && (s.black - 0.11).abs() < 1e-9 && (s.white_xy.0 - 0.2990).abs() < 1e-3, "{s:?}");
    assert!((s.kelvin - 7500.0).abs() < 60.0, "{s:?}");
    let off: Vec<f64> = r.iter().map(|x| t.off(x)).collect();
    assert!((s.mean - off.iter().sum::<f64>() / off.len() as f64).abs() < 1e-12 && s.max == off.iter().copied().fold(0.0, f64::max) && s.colours == r.len());
    assert!(summary(&t, &r[1..]).is_none(), "no white");
}
#[test]
fn what_is_missing_is_said() {
    let mut d = Simulated::default();
    let all = readings(&mut d, "quick");
    for (what, keep) in [("white", Box::new(|c: [f64; 3]| c != [1.0; 3]) as Box<dyn Fn([f64; 3]) -> bool>), ("black", Box::new(|c| c != [0.0; 3])), ("blue", Box::new(|c| c != [0.0, 0.0, 1.0])), ("green", Box::new(|c| !(c[0] == 0.0 && c[2] == 0.0 && c[1] > 0.0 && c[1] < 1.0)))] {
        let r: Vec<Reading> = all.iter().filter(|x| keep(x.code)).copied().collect();
        let e = Model::fit(&r).unwrap_err().to_string();
        assert!(e.contains(&format!("{what} is missing")), "{e}");
    }
    // a probe that lies on the table
    let dark: Vec<Reading> = all.iter().map(|r| Reading { light: [0.01; 3], ..*r }).collect();
    assert!(Model::fit(&dark).unwrap_err().to_string().contains("is the probe on the patch?"));
    let grey: Vec<Reading> = all.iter().map(|r| Reading { light: [95.0, 100.0, 108.0].map(|x| x * (0.001 + r.code.into_iter().fold(0.0, f64::max).powf(2.4))), ..*r }).collect();
    assert!(Model::fit(&grey).unwrap_err().to_string().contains("the same colour"));
}
/// Every colour once, white and black first; the sets are as large as they are said to be.
#[test]
fn colours_are_there_once() {
    for (set, n) in [("quick", 53), ("standard", 165), ("fine", 777)] {
        let p = patches(set);
        println!("{set} {}", p.len());
        assert_eq!((p.len(), &*p[0].name, &*p[1].name), (n, "White", "Black"));
        for (i, a) in p.iter().enumerate() {
            assert!(a.code.iter().all(|v| (0.0..=1.0).contains(v)) && !p[..i].iter().any(|b| near(a.code, b.code, 1e-3)), "{a:?}");
        }
        let r: Vec<Reading> = p.iter().map(|p| Reading { code: p.code, light: [1.0; 3] }).collect();
        assert!(lacks(&r).is_empty());
    }
    let c = checks(Target::space("rec709").unwrap().space);
    assert_eq!((c.len(), &*c[46].name), (47, "Chart 24"));
    assert!(["Grey 50 %", "Magenta 75 %", "Red 100 %"].iter().all(|n| c.iter().any(|p| p.name == *n)));
}
