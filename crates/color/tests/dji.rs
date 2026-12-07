//! D-Log, D-Log2 and D-Log M  2, 3.4, 3.5, 4, 5): D-Log against DJI's white paper, D-Log2 against its transform for ACES, D-Log M, for which DJI publishes neither curve nor
//! primaries, against the published measurements. Nothing here reads a constant of the product.
use pn_color::*;

/// D-Log as the white paper prints its decoding; the thresholds it prints do not meet, which is 3.4e-5 in light there.
#[test]
fn dlog_is_the_white_paper() {
    let s = space("dlog-dgamut");
    let decode = |x: f64| if x <= 0.14 { (x - 0.0929) / 6.025 } else { (10f64.powf(3.89616 * x - 2.27752) - 0.0108) / 0.9892 };
    let encode = |r: f64| if r <= 0.0078 { 6.025 * r + 0.0929 } else { (r * 0.9892 + 0.0108).log10() * 0.256663 + 0.584555 };
    for i in 0..4096 {
        let x = i as f64 / 4095.0;
        let (got, want) = (s.tf.decode(x), decode(x));
        assert!(
            (got - want).abs() <= 3e-6 * want.abs() + if (0.139..0.1405).contains(&x) { 4e-5 } else { 2e-7 },
            "decode({x}) = {got}, want {want}"
        );
        let r = 42.0 * x * x * x - 0.005;
        assert!((s.tf.encode(r) - encode(r)).abs() < 1e-6, "encode({r}) = {}, want {}", s.tf.encode(r), encode(r));
    }
    // the printed anchors, 10 bit full scale
    for (r, code) in [(0.0, 95.0), (0.18, 408.0), (0.9, 586.0)] {
        assert_eq!((s.tf.encode(r) * 1023.0).round(), code, "{r}");
    }
    assert!((s.tf.decode(1.0) - 42.0).abs() < 2e-3);
    // D-Gamut: primaries and white by chromaticity
    for (c, xy) in
        [([1.0, 0.0, 0.0], (0.71, 0.31)), ([0.0, 1.0, 0.0], (0.21, 0.88)), ([0.0, 0.0, 1.0], (0.09, -0.08)), ([1.0; 3], (0.3127, 0.329))]
    {
        let v = s.gamut.to_xyz().apply(c);
        let t = v[0] + v[1] + v[2];
        assert!((v[0] / t - xy.0).abs() < 1e-9 && (v[1] / t - xy.1).abs() < 1e-9, "{c:?}: {v:?}");
    }
    assert!((s.gamut.to_xyz().apply([1.0; 3])[1] - 1.0).abs() < 1e-12);
}
/// D-Log2 as DJI's transform for ACES (2026-05) has it, written here from  3.5: the logarithm of `1 + R (2^a - 1) / 475` from grey
/// up, a logarithm of its own below, a straight line in the dark; and the matrix of D-Gamut2 to XYZ that it prints with four decimals.
#[test]
fn dlog2_is_what_dji_publishes() {
    let s = space("dlog2");
    let a = 16.285770761945304f64;
    let k = (a.exp2() - 1.0) / 475.0;
    for i in 0..=4000 {
        let r = 0.18 * (i as f64 * 0.0025).exp2();
        let x = (r * k + 1.0).log2() / a;
        assert!((s.tf.encode(r) - x).abs() < 1e-9 && (s.tf.decode(x) / r - 1.0).abs() < 1e-9, "{r}: {} for {x}", s.tf.encode(r));
    }
    // it goes on without a step, in value and in slope, where it changes; black is 0.0626 (119 of 10 bits), grey 0.3050 (331), white of 475 is 1
    for seam in [0.18, 0.028961695254132] {
        let slope = |r: f64| (s.tf.encode(r + 1e-7) - s.tf.encode(r)) / 1e-7;
        assert!((s.tf.encode(seam + 1e-9) - s.tf.encode(seam - 1e-9)).abs() < 1e-7 && (slope(seam + 1e-6) / slope(seam - 2e-6) - 1.0).abs() < 2e-3, "{seam}");
    }
    for (r, code) in [(0.0, 119.0), (0.18, 331.0), (0.9, 454.0), (475.0, 940.0)] {
        assert_eq!((64.0 + 876.0 * s.tf.encode(r)).round(), code, "{r}");
    }
    let printed = [[0.6917, 0.1596, 0.0990], [0.2498, 0.8381, -0.0880], [0.0, 0.0, 1.0891]];
    for (i, row) in printed.iter().enumerate() {
        for (j, want) in row.iter().enumerate() {
            let got = s.gamut.to_xyz().row(i)[j];
            assert!((got - want).abs() < 1.1e-4, "[{i}][{j}] is {got}, DJI prints {want}");
        }
    }
}
/// Stops over code 0.414: mean of six published measurements of current cameras, and how far the six spread (2.3).
const MEASURED: [(f64, f64, f64, f64); 12] = [
    (0.05, -5.41, -0.88, 0.40),
    (0.10, -3.94, -0.24, 0.14),
    (0.15, -2.86, -0.12, 0.07),
    (0.20, -2.06, -0.05, 0.05),
    (0.30, -0.93, -0.04, 0.05),
    (0.40, -0.10, -0.01, 0.01),
    (0.50, 0.60, -0.05, 0.04),
    (0.60, 1.26, -0.07, 0.08),
    (0.70, 1.92, -0.07, 0.09),
    (0.80, 2.59, -0.15, 0.25),
    (0.90, 3.25, -0.24, 0.43),
    (1.00, 3.90, -0.33, 0.44),
];
#[test]
fn dlogm_curve_lies_within_the_measurements() {
    let tf = space("dlogm").tf;
    // grey stands at 0.414 (414 of 0..1000 narrow codes), as in the published measurements that state it
    assert!((tf.decode(0.414) - 0.18).abs() < 1e-4, "{}", tf.decode(0.414));
    for (x, mean, lo, hi) in MEASURED {
        let st = (tf.decode(x) / tf.decode(0.414)).log2() - mean;
        // the table is rounded to 0.01
        assert!((lo - 0.01..=hi + 0.01).contains(&st), "code {x}: {st:+.3} stops from the mean, the measurements spread {lo} to {hi}");
    }
    // one curve: black is black, it rises, its two branches meet, and what is written is read back
    assert!(tf.decode(0.0).abs() < 0.002, "{}", tf.decode(0.0));
    let mut last = tf.decode(-1.0 / 4000.0);
    for i in 0..=4400 {
        let x = i as f64 / 4000.0;
        let l = tf.decode(x);
        assert!(l > last && l - last < 0.02, "{x}: {last} to {l}");
        assert!((tf.encode(l) - x).abs() < 1e-9, "{x}: encode(decode) is {}", tf.encode(l));
        last = l;
    }
}
/// Camera light to BT.709 light as seven measurements have it (2.5; primaries, or a matrix where that is what is published).
#[test]
fn dlogm_matrix_is_the_mean_of_the_measurements() {
    let prim = |r: (f64, f64), g: (f64, f64), b: (f64, f64)| -> [[f64; 3]; 3] {
        // primaries scaled to the white of BT.709, then XYZ to BT.709
        let col = |p: (f64, f64)| [p.0 / p.1, 1.0, (1.0 - p.0 - p.1) / p.1];
        let (r, g, b, w) = (col(r), col(g), col(b), col((0.3127, 0.329)));
        let det = |a: [f64; 3], b: [f64; 3], c: [f64; 3]| {
            a[0] * (b[1] * c[2] - b[2] * c[1]) - b[0] * (a[1] * c[2] - a[2] * c[1]) + c[0] * (a[1] * b[2] - a[2] * b[1])
        };
        let d = det(r, g, b);
        let s = [det(w, g, b) / d, det(r, w, b) / d, det(r, g, w) / d];
        // IEC 61966-2-1, from the chromaticities
        let x: [[f64; 3]; 3] = [
            [3.240969941904523, -1.537383177570094, -0.498610760293003],
            [-0.969243636280880, 1.875967501507721, 0.041555057407176],
            [0.055630079696994, -0.203976958888977, 1.056971514242879],
        ];
        let xyz: [[f64; 3]; 3] = std::array::from_fn(|i| [r[i] * s[0], g[i] * s[1], b[i] * s[2]]);
        std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| x[i][k] * xyz[k][j]).sum()))
    };
    let seven = [
        prim((0.75140627, 0.2764833), (0.23449975, 0.69717594), (0.16272975, -0.01574311)),
        prim((0.74975796, 0.27494141), (0.23212818, 0.67973281), (0.14171257, -0.08093975)),
        prim((0.75822323, 0.30436264), (0.32016181, 0.67953703), (0.12655525, 0.01051107)),
        prim((0.69644137, 0.30997671), (0.25352098, 0.6715864), (0.18932426, 0.05379236)),
        prim((0.69213704, 0.31774162), (0.23805139, 1.01477295), (0.14148621, 0.04603204)),
        [[1.29666111, -0.20658848, -0.09007263], [-0.09630218, 1.14054073, -0.04423855], [-0.07450450, -0.15300436, 1.22750886]],
        [[1.03567707, 0.03339193, -0.06906900], [-0.04769197, 1.00229733, 0.04539465], [-0.06440200, -0.06475193, 1.12915393]],
    ];
    let m = space("dlogm").gamut.to(Gamut::Rec709);
    for i in 0..3 {
        for j in 0..3 {
            let want = seven.iter().map(|s| s[i][j]).sum::<f64>() / 7.0;
            let got = m.row(i)[j];
            assert!((got - want).abs() < 1e-6, "[{i}][{j}] is {got}, the mean of the seven {want}");
        }
        assert!((m.row(i).iter().sum::<f64>() - 1.0).abs() < 1e-6, "row {i}: a grey keeps its colour");
    }
}
