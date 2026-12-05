use pn_audio::field::*;
use std::f64::consts::PI;

/// xorshift64: the same "random" directions on every run.
struct Rng(u64);

impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    /// Uniform on the sphere.
    fn direction(&mut self) -> (f64, f64) {
        (2.0 * PI * self.unit() - PI, (2.0 * self.unit() - 1.0).asin())
    }
}

fn vector(az: f64, el: f64) -> [f64; 3] {
    [el.cos() * az.cos(), el.cos() * az.sin(), el.sin()]
}

fn angles(v: [f64; 3]) -> (f64, f64) {
    (v[1].atan2(v[0]), v[2].clamp(-1.0, 1.0).asin())
}

fn encode(order: usize, az: f64, el: f64) -> Vec<f64> {
    let mut y = vec![0.0; channels(order)];
    sh(order, az, el, &mut y);
    y
}

fn degree(j: usize) -> usize {
    (0..).find(|l| (l + 1) * (l + 1) > j).unwrap()
}

/// The SN3D harmonics written out as in the AmbiX paper's table (Nachbar et
/// al. 2011), ACN 0..15; A azimuth, E elevation.
fn ambix_table(a: f64, e: f64) -> [f64; 16] {
    let (s, c) = (e.sin(), e.cos());
    let r = f64::sqrt;
    [
        1.0,
        a.sin() * c,
        s,
        a.cos() * c,
        r(3.0) / 2.0 * (2.0 * a).sin() * c * c,
        r(3.0) / 2.0 * a.sin() * (2.0 * e).sin(),
        0.5 * (3.0 * s * s - 1.0),
        r(3.0) / 2.0 * a.cos() * (2.0 * e).sin(),
        r(3.0) / 2.0 * (2.0 * a).cos() * c * c,
        r(5.0 / 8.0) * (3.0 * a).sin() * c * c * c,
        r(15.0) / 2.0 * (2.0 * a).sin() * s * c * c,
        r(3.0 / 8.0) * a.sin() * c * (5.0 * s * s - 1.0),
        0.5 * s * (5.0 * s * s - 3.0),
        r(3.0 / 8.0) * a.cos() * c * (5.0 * s * s - 1.0),
        r(15.0) / 2.0 * (2.0 * a).cos() * s * c * c,
        r(5.0 / 8.0) * (3.0 * a).cos() * c * c * c,
    ]
}

#[test]
fn harmonics_match_the_ambix_table() {
    let mut rng = Rng(7);
    for _ in 0..500 {
        let (a, e) = rng.direction();
        let (y, want) = (encode(3, a, e), ambix_table(a, e));
        for j in 0..16 {
            assert!((y[j] - want[j]).abs() < 1e-12, "ACN {j} at ({a}, {e}): {} vs {}", y[j], want[j]);
        }
        // Lower orders are the first channels of the higher ones.
        assert_eq!(encode(1, a, e)[..], y[..4]);
    }
    // At the poles only the zonal (m = 0) harmonics remain.
    let up = encode(3, 0.7, PI / 2.0);
    for (j, v) in up.iter().enumerate() {
        let m = j as i64 - (degree(j) * degree(j) + degree(j)) as i64;
        assert!(m == 0 || v.abs() < 1e-12, "ACN {j} at the pole: {v}");
    }
}

#[test]
fn gauss_legendre_is_exact_to_degree_2n_minus_1() {
    for n in 1..=8 {
        let rule = gauss_legendre(n);
        let w: f64 = rule.iter().map(|p| p.1).sum();
        assert!((w - 2.0).abs() < 1e-13);
        for k in 0..=2 * n {
            let got: f64 = rule.iter().map(|&(x, w)| w * x.powi(k as i32)).sum();
            let exact = if k % 2 == 1 { 0.0 } else { 2.0 / (k as f64 + 1.0) };
            if k < 2 * n {
                assert!((got - exact).abs() < 1e-13, "n {n} x^{k}: {got} vs {exact}");
            } else {
                // Degree 2n is the first a rule of n points misses.
                assert!((got - exact).abs() > 1e-6, "n {n} x^{k} should not be exact");
            }
        }
    }
}

/// Gauss-Legendre in sin(elevation) times equal azimuth steps, built here
/// from `gauss_legendre`: exact for degree 2N.
fn sphere_rule(order: usize) -> Vec<((f64, f64), f64)> {
    let m = 2 * order + 2;
    let mut out = Vec::new();
    for (z, w) in gauss_legendre(order + 1) {
        for k in 0..m {
            out.push(((2.0 * PI * k as f64 / m as f64, z.asin()), w * 2.0 * PI / m as f64));
        }
    }
    out
}

#[test]
fn harmonics_are_orthogonal_with_sn3d_norms() {
    for order in 0..=3 {
        let c = channels(order);
        let mut gram = vec![0.0; c * c];
        for ((a, e), w) in sphere_rule(order) {
            let y = encode(order, a, e);
            for i in 0..c {
                for j in 0..c {
                    gram[i * c + j] += w * y[i] * y[j];
                }
            }
        }
        for i in 0..c {
            for j in 0..c {
                // SN3D: 4 pi/(2l + 1); N3D = SN3D sqrt(2l + 1) has 4 pi.
                let sn3d = if i == j { 4.0 * PI / (2 * degree(i) + 1) as f64 } else { 0.0 };
                assert!((gram[i * c + j] - sn3d).abs() < 1e-12, "order {order} ({i}, {j}): {}", gram[i * c + j]);
                let n3d = gram[i * c + j] * (((2 * degree(i) + 1) * (2 * degree(j) + 1)) as f64).sqrt();
                assert!((n3d - if i == j { 4.0 * PI } else { 0.0 }).abs() < 1e-12);
            }
        }
    }
}

/// A plane wave in Furse-Malham B-format, from the FuMa definitions (Malham,
/// "Higher order Ambisonic systems", University of York 2003), channels
/// W X Y Z R S T U V K L M N O P Q.
fn fuma_encode(a: f64, e: f64) -> [f64; 16] {
    let (s, c) = (e.sin(), e.cos());
    let r = f64::sqrt;
    [
        1.0 / r(2.0),
        a.cos() * c,
        a.sin() * c,
        s,
        (3.0 * s * s - 1.0) / 2.0,
        a.cos() * (2.0 * e).sin(),
        a.sin() * (2.0 * e).sin(),
        (2.0 * a).cos() * c * c,
        (2.0 * a).sin() * c * c,
        s * (5.0 * s * s - 3.0) / 2.0,
        r(135.0 / 256.0) * a.cos() * c * (5.0 * s * s - 1.0),
        r(135.0 / 256.0) * a.sin() * c * (5.0 * s * s - 1.0),
        r(27.0 / 4.0) * (2.0 * a).cos() * s * c * c,
        r(27.0 / 4.0) * (2.0 * a).sin() * s * c * c,
        (3.0 * a).cos() * c * c * c,
        (3.0 * a).sin() * c * c * c,
    ]
}

#[test]
fn fuma_and_n3d_convert_into_ambix() {
    let mut rng = Rng(11);
    for _ in 0..300 {
        let (a, e) = rng.direction();
        for order in 1..=3 {
            let c = channels(order);
            let want = encode(order, a, e);
            let fuma: Vec<f32> = fuma_encode(a, e)[..c].iter().map(|&v| v as f32).collect();
            let mut out = vec![0.0f32; c];
            to_ambix(Format::FuMa, order, &fuma, &mut out);
            for j in 0..c {
                assert!((out[j] as f64 - want[j]).abs() < 2e-6, "FuMa order {order} ACN {j}: {} vs {}", out[j], want[j]);
            }
            let n3d: Vec<f32> = (0..c).map(|j| (want[j] * ((2 * degree(j) + 1) as f64).sqrt()) as f32).collect();
            to_ambix(Format::N3D, order, &n3d, &mut out);
            for j in 0..c {
                assert!((out[j] as f64 - want[j]).abs() < 2e-6, "N3D order {order} ACN {j}");
            }
            let ambix: Vec<f32> = want.iter().map(|&v| v as f32).collect();
            to_ambix(Format::AmbiX, order, &ambix, &mut out);
            assert_eq!(out, ambix);
        }
    }
}

/// The documented convention, written independently: roll (right side down)
/// then pitch (front up) then yaw (to the left), about the fixed axes.
fn turn_vector(v: [f64; 3], yaw: f64, pitch: f64, roll: f64) -> [f64; 3] {
    let (s, c) = roll.sin_cos();
    let v = [v[0], c * v[1] - s * v[2], s * v[1] + c * v[2]];
    let (s, c) = pitch.sin_cos();
    let v = [c * v[0] - s * v[2], v[1], s * v[0] + c * v[2]];
    let (s, c) = yaw.sin_cos();
    [c * v[0] - s * v[1], s * v[0] + c * v[1], v[2]]
}

fn apply(m: &[f64], x: &[f64]) -> Vec<f64> {
    let c = x.len();
    (0..c).map(|i| (0..c).map(|j| m[i * c + j] * x[j]).sum()).collect()
}

fn close(a: &[f64], b: &[f64], tol: f64) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < tol)
}

#[test]
fn rotation_moves_an_encoded_source_with_the_field() {
    let mut rng = Rng(5);
    for order in 1..=3 {
        for _ in 0..60 {
            let (yaw, pitch, roll) = (rng.unit() * 2.0 * PI - PI, rng.unit() * PI - PI / 2.0, rng.unit() * 2.0 * PI - PI);
            let m = rotation(order, yaw, pitch, roll);
            for _ in 0..5 {
                let (a, e) = rng.direction();
                let (ta, te) = angles(turn_vector(vector(a, e), yaw, pitch, roll));
                let got = apply(&m, &encode(order, a, e));
                assert!(close(&got, &encode(order, ta, te), 1e-12), "order {order} yaw {yaw} pitch {pitch} roll {roll}");
            }
        }
        // The signs of the convention, one axis at a time.
        let q = PI / 2.0;
        let cases = [((q, 0.0, 0.0), (0.0, 0.0), (q, 0.0)), ((0.0, q, 0.0), (0.0, 0.0), (0.0, q)), ((0.0, 0.0, q), (-q, 0.0), (0.0, -q))];
        for ((y, p, r), from, to) in cases {
            let got = apply(&rotation(order, y, p, r), &encode(order, from.0, from.1));
            assert!(close(&got, &encode(order, to.0, to.1), 1e-12), "turn ({y}, {p}, {r})");
        }
    }
}

#[test]
fn rotation_matrices_are_orthogonal_in_n3d() {
    let mut rng = Rng(9);
    for order in 1..=3 {
        let c = channels(order);
        for _ in 0..20 {
            let m = rotation(order, rng.unit() * 6.0, rng.unit() * 3.0 - 1.5, rng.unit() * 6.0);
            let scale = |j: usize| ((2 * degree(j) + 1) as f64).sqrt();
            let n3d: Vec<f64> = (0..c * c).map(|k| m[k] * scale(k / c) / scale(k % c)).collect();
            for i in 0..c {
                for j in 0..c {
                    let dot: f64 = (0..c).map(|k| n3d[i * c + k] * n3d[j * c + k]).sum();
                    assert!((dot - if i == j { 1.0 } else { 0.0 }).abs() < 1e-12, "order {order} ({i}, {j}): {dot}");
                }
            }
        }
    }
}

#[test]
fn max_re_weights_follow_the_largest_legendre_root() {
    // Order 1: the root of P2 is 1/sqrt(3).
    let a = max_re(1);
    assert!((a[1] - 1.0 / 3f64.sqrt()).abs() < 1e-14);
    for order in 1..=3 {
        let a = max_re(order);
        // Zotter & Frank's fit, cos(137.9 deg / (N + 1.51)), to the same root.
        let fit = (137.9f64.to_radians() / (order as f64 + 1.51)).cos();
        assert!((a[1].acos() - fit.acos()).abs() < 0.3f64.to_radians(), "order {order}: {} vs {fit}", a[1]);
        assert!(a.windows(2).all(|w| w[1] < w[0]) && a[order] > 0.0);
    }
}

fn error_degrees(v: [f64; 3], az: f64, el: f64) -> f64 {
    let u = vector(az, el);
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    ((v[0] * u[0] + v[1] * u[1] + v[2] * u[2]) / n).clamp(-1.0, 1.0).acos().to_degrees()
}

/// Worst direction error of rE (deg, with its azimuth) and spread of energy
/// (dB) over the given source directions.
fn measure(order: usize, d: &[f64], layout: &Layout, dirs: &[(f64, f64)]) -> (f64, f64, f64) {
    let (mut worst, mut at, mut lo, mut hi) = (0.0f64, 0.0, f64::MAX, 0.0f64);
    for &(az, el) in dirs {
        let (v, e) = energy_vector(order, d, layout, az, el);
        let err = error_degrees(v, az, el);
        if err > worst {
            (worst, at) = (err, az.to_degrees());
        }
        (lo, hi) = (lo.min(e), hi.max(e));
    }
    (worst, at, 10.0 * (hi / lo).log10())
}

/// The mean length of rE over the given source directions: how focused a
/// decoder is (1 for a single loudspeaker).
fn mean_re(order: usize, d: &[f64], layout: &Layout, dirs: &[(f64, f64)]) -> f64 {
    dirs.iter().map(|&(az, el)| energy_vector(order, d, layout, az, el).0.iter().map(|x| x * x).sum::<f64>().sqrt()).sum::<f64>()
        / dirs.len() as f64
}

fn horizontal(from: f64, to: f64) -> Vec<(f64, f64)> {
    let n = ((to - from) * 2.0).round() as usize;
    (0..=n).map(|k| ((from + (to - from) * k as f64 / n as f64).to_radians(), 0.0)).collect()
}

#[test]
fn energy_vector_points_at_the_source_and_loudness_stays_level() {
    let sphere: Vec<(f64, f64)> =
        (0..=60).flat_map(|i| (0..120).map(move |j| ((j as f64 * 3.0).to_radians(), (i as f64 * 3.0 - 90.0).to_radians()))).collect();
    let layouts = [
        ("headphones (all of the sphere)", Layout::headphones(), sphere),
        ("stereo (-30..30)", Layout::stereo(), horizontal(-30.0, 30.0)),
        ("5.1 (all of the horizon)", Layout::surround_5_1(), horizontal(-180.0, 180.0)),
        ("7.1 (all of the horizon)", Layout::surround_7_1(), horizontal(-180.0, 180.0)),
    ];
    for (name, layout, dirs) in &layouts {
        for order in 1..=3 {
            let d = decoder(order, layout);
            assert_eq!(d.len(), layout.len() * channels(order));
            if let Some(lfe) = layout.lfe() {
                assert!(d[lfe * channels(order)..(lfe + 1) * channels(order)].iter().all(|&g| g == 0.0));
            }
            let (worst, at, spread) = measure(order, &d, layout, dirs);
            let plain = if name.starts_with("head") {
                String::new()
            } else {
                let (w, a, s) = measure(order, &allrad(order, layout), layout, dirs);
                // What AllRAD with intensity panning reaches before the
                // refinement (amplitude panning: 5.1 up to 27 deg, 7.1 12 deg).
                let bound = if name.starts_with("stereo") {
                    11.0
                } else if name.starts_with("5.1") {
                    18.0
                } else {
                    7.0
                };
                assert!(w < bound, "{name} order {order}: plain AllRAD {w} deg");
                format!("  (plain AllRAD: {w:.2} deg at {a:.0}, {s:.2} dB)")
            };
            println!(
                "{name} order {order}: worst rE error {worst:.2} deg at az {at:.0}, loudness spread {spread:.2} dB, mean |rE| {:.3}{plain}",
                mean_re(order, &d, layout, dirs)
            );
            assert!(worst < 5.0, "{name} order {order}: {worst} deg at {at}");
            // and it stays focused: the refinement keeps |rE| (measured 5.1 0.529, 0.657, 0.670; 7.1 0.698, 0.833, 0.857; a nearly
            // omnidirectional decoder points as well, with 0.43 to 0.76)
            let floor = match (&name[..3], order) {
                ("5.1", 1) => 0.51,
                ("5.1", 2) => 0.64,
                ("5.1", 3) => 0.66,
                ("7.1", 1) => 0.69,
                ("7.1", 2) => 0.82,
                ("7.1", 3) => 0.85,
                _ => 0.0,
            };
            assert!(mean_re(order, &d, layout, dirs) > floor, "{name} order {order}: |rE| {}", mean_re(order, &d, layout, dirs));
            // Measured: headphones <= 0.06, stereo <= 0.64 (keeping what lies outside of it on its side), 5.1 2.42 at
            // order 1 and <= 0.77 above, 7.1 <= 0.69.
            let limit = if name.starts_with("head") {
                0.2
            } else if name.starts_with("5.1") && order == 1 {
                2.6
            } else {
                1.0
            };
            assert!(spread < limit, "{name} order {order}: spread {spread} dB");
            // Unit energy straight ahead.
            assert!((energy_vector(order, &d, layout, 0.0, 0.0).1 - 1.0).abs() < 1e-12);
        }
    }
}

/// A source that stereo cannot place between its loudspeakers (to the side, behind) is heard on its own side: the louder loudspeaker is the one
/// on its side, all the way round.
#[test]
fn stereo_keeps_a_source_outside_of_it_on_its_side() {
    let layout = Layout::stereo();
    for order in 1..=3 {
        let (c, d) = (channels(order), decoder(order, &layout));
        let mut worst = (f64::MAX, 0.0);
        for k in 31..180 {
            let az = (k as f64).to_radians();
            let mut y = vec![0.0; c];
            sh(order, az, 0.0, &mut y);
            let g = |s: usize| (0..c).map(|j| d[s * c + j] * y[j]).sum::<f64>().powi(2);
            // left over right, in dB
            let side = 10.0 * (g(0) / g(1).max(1e-12)).log10();
            if side < worst.0 {
                worst = (side, k as f64);
            }
        }
        println!("stereo order {order}: a source to the left is at least {:.1} dB louder on the left (at {} deg)", worst.0, worst.1);
        assert!(worst.0 > 0.0, "stereo order {order}: a source at {} deg is {:.1} dB louder on the right", worst.1, -worst.0);
    }
}

/// Layouts with height (5.1.4 and 7.1.4 of ITU-R BS.2051-3): the same checks
/// over everything from the horizon up, every 3 degrees, where they place a
/// source; what is above comes from the loudspeakers above.
#[test]
fn layouts_with_height_point_at_the_source_from_the_horizon_up() {
    let dirs: Vec<(f64, f64)> = (0..=30)
        .flat_map(|i| {
            let el = (i as f64 * 3.0).to_radians();
            let n = ((120.0 * el.cos()).round() as usize).max(1);
            (0..n).map(move |k| (2.0 * std::f64::consts::PI * (k as f64 + 0.5) / n as f64, el))
        })
        .collect();
    for (name, layout, low) in [("5.1.4", Layout::surround_5_1_4(), 6), ("7.1.4", Layout::surround_7_1_4(), 8)] {
        assert_eq!(layout.len(), low + 4);
        for order in 1..=3 {
            let c = channels(order);
            let d = decoder(order, &layout);
            assert_eq!(d.len(), layout.len() * c);
            let lfe = layout.lfe().unwrap();
            assert!(d[lfe * c..(lfe + 1) * c].iter().all(|&g| g == 0.0));
            let (worst, at, spread) = measure(order, &d, &layout, &dirs);
            let (w, a, s) = measure(order, &allrad(order, &layout), &layout, &dirs);
            println!(
                "{name} order {order}: worst rE error {worst:.2} deg at az {at:.0}, loudness spread {spread:.2} dB, mean |rE| {:.3}  (plain AllRAD: {w:.2} deg at {a:.0}, {s:.2} dB)",
                mean_re(order, &d, &layout, &dirs)
            );
            assert!(worst < 5.0, "{name} order {order}: {worst} deg at {at}");
            assert!(spread < 3.0, "{name} order {order}: spread {spread} dB");
            // focused as measured (5.1.4 0.387, 0.557, 0.611; 7.1.4 0.427, 0.647, 0.722), and AllRAD with intensity panning before the
            // refinement within 22.5 deg (measured 13 to 21.7; with amplitude panning 5.1.4 reaches 24 to 29)
            let floor = [[0.37, 0.54, 0.59], [0.41, 0.63, 0.70]][(low == 8) as usize][order - 1];
            assert!(mean_re(order, &d, &layout, &dirs) > floor, "{name} order {order}: |rE| {}", mean_re(order, &d, &layout, &dirs));
            assert!(w < 22.5, "{name} order {order}: plain AllRAD {w} deg");
            assert!((energy_vector(order, &d, &layout, 0.0, 0.0).1 - 1.0).abs() < 1e-12);
            // straight above: from the four above; ahead on the horizon: from those below
            let share = |az: f64, el: f64| {
                let mut y = vec![0.0; c];
                sh(order, az, el, &mut y);
                let g2: Vec<f64> = (0..layout.len()).map(|s| (0..c).map(|j| d[s * c + j] * y[j]).sum::<f64>().powi(2)).collect();
                g2[low..].iter().sum::<f64>() / g2.iter().sum::<f64>()
            };
            let (up, ahead) = (share(0.0, std::f64::consts::FRAC_PI_2), share(0.0, 0.0));
            println!("{name} order {order}: above {:.0} % from above, ahead {:.0} % from above", up * 100.0, ahead * 100.0);
            assert!(up > 0.7 && ahead < 0.25, "{name} order {order}: {up} {ahead}");
        }
    }
}

const FS: f64 = 48000.0;

/// Ear responses to an impulse encoded at (az, el), head turned by `head`.
fn ears(order: usize, az: f64, el: f64, head: (f64, f64, f64), n: usize) -> (Vec<f64>, Vec<f64>) {
    let y = encode(order, az, el);
    let input: Vec<Vec<f32>> = y.iter().map(|&g| (0..n).map(|k| if k == 0 { g as f32 } else { 0.0 }).collect()).collect();
    let refs: Vec<&[f32]> = input.iter().map(|v| v.as_slice()).collect();
    let mut b = Binaural::new(order, FS);
    b.set_head(head.0, head.1, head.2);
    let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
    b.process(&refs, &mut l, &mut r);
    (l.iter().map(|&v| v as f64).collect(), r.iter().map(|&v| v as f64).collect())
}

fn spectrum(x: &[f64], f: f64) -> (f64, f64) {
    spectrum_at(x, f, FS)
}

fn spectrum_at(x: &[f64], f: f64, fs: f64) -> (f64, f64) {
    x.iter().enumerate().fold((0.0, 0.0), |(re, im), (n, &v)| {
        let w = -2.0 * PI * f * n as f64 / fs;
        (re + v * w.cos(), im + v * w.sin())
    })
}

fn level_db(x: &[f64], f: f64) -> f64 {
    let (re, im) = spectrum(x, f);
    10.0 * (re * re + im * im).log10()
}

/// Interaural phase delay at f: how much later the right ear hears it.
fn phase_delay(l: &[f64], r: &[f64], f: f64) -> f64 {
    let ((a, b), (c, d)) = (spectrum(l, f), spectrum(r, f));
    let mut p = b.atan2(a) - d.atan2(c);
    p = (p + PI).rem_euclid(2.0 * PI) - PI;
    p / (2.0 * PI * f)
}

#[test]
fn woodworth_delay_between_the_ears() {
    let k = 0.0875 / 343.0;
    for deg in [0.0f64, 10.0, 30.0, 60.0, 90.0] {
        let t = deg.to_radians();
        let itd = ear_delay(PI / 2.0 + t) - ear_delay(PI / 2.0 - t);
        assert!((itd - k * (t + t.sin())).abs() < 1e-15, "{deg} deg");
    }
}

#[test]
fn binaural_source_at_the_left() {
    let woodworth = 0.0875 / 343.0 * (PI / 2.0 + 1.0);
    for order in 1..=3 {
        let (l, r) = ears(order, PI / 2.0, 0.0, (0.0, 0.0, 0.0), 4096);
        let (itd300, itd500) = (phase_delay(&l, &r, 300.0), phase_delay(&l, &r, 500.0));
        let (ild200, ild4k) = (level_db(&l, 200.0) - level_db(&r, 200.0), level_db(&l, 4000.0) - level_db(&r, 4000.0));
        println!(
            "order {order}: ITD {:.3} ms at 300 Hz, {:.3} ms at 500 Hz (Woodworth {:.3} ms: {:+.1} %, {:+.1} %); ILD {ild200:.2} dB at 200 Hz, {ild4k:.2} dB at 4 kHz",
            itd300 * 1e3,
            itd500 * 1e3,
            woodworth * 1e3,
            (itd300 / woodworth - 1.0) * 100.0,
            (itd500 / woodworth - 1.0) * 100.0
        );
        // Earlier and louder at the left, at every order.
        assert!(itd300 > 0.0 && itd500 > 0.0 && ild4k > 6.0 && ild200 > 0.0 && ild200 < 1.5, "order {order}");
        if order == 3 {
            assert!((itd300 / woodworth - 1.0).abs() < 0.1 && (itd500 / woodworth - 1.0).abs() < 0.1);
        }
    }
}

/// Complex numbers, just enough for the reference below.
#[derive(Clone, Copy)]
struct Z(f64, f64);

impl Z {
    fn add(self, o: Z) -> Z {
        Z(self.0 + o.0, self.1 + o.1)
    }
    fn mul(self, o: Z) -> Z {
        Z(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
    fn div(self, o: Z) -> Z {
        let n = o.0 * o.0 + o.1 * o.1;
        Z((self.0 * o.0 + self.1 * o.1) / n, (self.1 * o.0 - self.0 * o.1) / n)
    }
    fn phase(w: f64) -> Z {
        Z(w.cos(), w.sin())
    }
    fn abs(self) -> f64 {
        self.0.hypot(self.1)
    }
    fn arg(self) -> f64 {
        self.1.atan2(self.0)
    }
}

/// The renderer's sum written out in frequency, from the analog filters:
/// every virtual loudspeaker of `Layout::headphones` with its decoder gain
/// (unit sum), Brown & Duda's shadow filter and Woodworth's delay at each
/// ear below the 1 kHz Linkwitz-Riley crossover, and without the delay above
/// it. Ears left, right; times relative to the head centre.
fn reference(order: usize, az: f64, el: f64, f: f64) -> [Z; 2] {
    let (layout, c) = (Layout::headphones(), channels(order));
    let (d, y) = (decoder(order, &layout), encode(order, az, el));
    let sum: f64 = (0..layout.len()).map(|s| d[s * c]).sum();
    let (w, wc) = (2.0 * PI * f, 2.0 * 343.0 / 0.0875);
    let x = Z(0.0, f / 1000.0);
    let butter = Z(1.0, 0.0).div(x.mul(x).add(Z(2f64.sqrt(), 0.0).mul(x)).add(Z(1.0, 0.0)));
    let (lp, hp) = (butter.mul(butter), butter.mul(butter).mul(x.mul(x)).mul(x.mul(x)));
    let mut out = [Z(0.0, 0.0); 2];
    for (s, &(saz, sel)) in layout.directions().iter().enumerate() {
        let g = (0..c).map(|j| d[s * c + j] * y[j]).sum::<f64>() / sum;
        let u = vector(saz, sel);
        for (ear, o) in out.iter_mut().enumerate() {
            let theta = (if ear == 0 { u[1] } else { -u[1] }).clamp(-1.0, 1.0).acos();
            let alpha = 1.05 + 0.95 * (theta / 150f64.to_radians() * PI).cos();
            let h = Z(1.0, alpha * w / wc).div(Z(1.0, w / wc)).mul(Z(g, 0.0));
            *o = o.add(lp.mul(h).mul(Z::phase(-w * ear_delay(theta)))).add(hp.mul(h));
        }
    }
    out
}

#[test]
fn binaural_is_the_head_model_summed_over_the_virtual_loudspeakers() {
    // Long after the start, so the delay lines have wrapped many times.
    let (n0, n) = (3001, 2048);
    let (mut worst_db, mut worst_turn) = (0.0f64, 0.0f64);
    let cases = [(1, FS), (2, FS), (3, FS), (3, 44100.0), (3, 96000.0)];
    for (order, fs) in cases {
        for (az, el) in [(PI / 2.0, 0.0), (0.9, 0.35), (-2.5, -0.6)] {
            let y = encode(order, az, el);
            let input: Vec<Vec<f32>> = y.iter().map(|&g| (0..n0 + n).map(|k| if k == n0 { g as f32 } else { 0.0 }).collect()).collect();
            let refs: Vec<&[f32]> = input.iter().map(|v| v.as_slice()).collect();
            let (mut l, mut r) = (vec![0.0f32; n0 + n], vec![0.0f32; n0 + n]);
            Binaural::new(order, fs).process(&refs, &mut l, &mut r);
            assert!(l[..n0].iter().chain(&r[..n0]).all(|&v| v == 0.0));
            let ears = [&l[n0..], &r[n0..]].map(|x| x.iter().map(|&v| v as f64).collect::<Vec<f64>>());
            for f in [100.0, 300.0, 600.0, 1000.0, 1500.0, 2000.0, 3000.0] {
                let want = reference(order, az, el, f);
                let got = ears.clone().map(|x| {
                    let (re, im) = spectrum_at(&x, f, fs);
                    Z(re, im)
                });
                for e in 0..2 {
                    let db = 20.0 * (got[e].abs() / want[e].abs()).log10();
                    assert!(db.abs() < 0.15, "order {order} at {fs} Hz ({az}, {el}) {f} Hz ear {e}: {db} dB");
                    worst_db = worst_db.max(db.abs());
                }
                let turn = got[0].div(got[1]).arg() - want[0].div(want[1]).arg();
                let turn = (turn + PI).rem_euclid(2.0 * PI) - PI;
                assert!(turn.abs() < 0.01, "order {order} at {fs} Hz ({az}, {el}) {f} Hz: interaural phase off by {turn} rad");
                worst_turn = worst_turn.max(turn.abs());
            }
        }
    }
    println!("against the analog sum, 100 Hz to 3 kHz: level within {worst_db:.4} dB, interaural phase within {worst_turn:.5} rad");
}

#[test]
fn binaural_source_in_front_reaches_both_ears_equally() {
    for order in 1..=3 {
        for (az, el) in [(0.0, 0.0), (PI, 0.0), (0.0, 0.6), (0.0, -PI / 2.0)] {
            let (l, r) = ears(order, az, el, (0.0, 0.0, 0.0), 1024);
            let peak = l.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            assert!(peak > 0.1 && l.iter().zip(&r).all(|(a, b)| (a - b).abs() < 1e-9 * peak), "order {order} ({az}, {el})");
        }
    }
}

#[test]
fn turning_the_head_left_moves_a_front_source_to_the_right() {
    for order in 1..=3 {
        let (l, r) = ears(order, 0.0, 0.0, (PI / 2.0, 0.0, 0.0), 2048);
        let (l0, r0) = ears(order, -PI / 2.0, 0.0, (0.0, 0.0, 0.0), 2048);
        assert!(close(&l, &l0, 1e-6) && close(&r, &r0, 1e-6), "order {order}");
        assert!(level_db(&r, 4000.0) - level_db(&l, 4000.0) > 6.0 && phase_delay(&l, &r, 500.0) < 0.0);
        // Pitching the head down lifts a front source; it stays centred.
        let (l, r) = ears(order, 0.0, 0.0, (0.0, -0.5, 0.0), 1024);
        let (l0, r0) = ears(order, 0.0, 0.5, (0.0, 0.0, 0.0), 1024);
        assert!(close(&l, &l0, 1e-6) && close(&r, &r0, 1e-6), "order {order}");
    }
}

fn noise(c: usize, n: usize) -> Vec<Vec<f32>> {
    let mut rng = Rng(3);
    (0..c).map(|_| (0..n).map(|_| (rng.unit() * 2.0 - 1.0) as f32).collect()).collect()
}

#[test]
fn binaural_blocks_of_any_size_give_the_same_sound() {
    for order in 1..=3 {
        let n = 3000;
        let input = noise(channels(order), n);
        let run = |sizes: &mut dyn FnMut() -> usize| {
            let mut b = Binaural::new(order, FS);
            b.set_head(0.4, -0.2, 0.1);
            let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
            let mut at = 0;
            while at < n {
                let len = sizes().min(n - at);
                let refs: Vec<&[f32]> = input.iter().map(|v| &v[at..at + len]).collect();
                b.process(&refs, &mut l[at..at + len], &mut r[at..at + len]);
                at += len;
            }
            (l, r)
        };
        let whole = run(&mut || n);
        let mut rng = Rng(17);
        let pieces = run(&mut || 1 + (rng.unit() * 300.0) as usize);
        let ones = run(&mut || 1);
        assert!(whole == pieces && whole == ones, "order {order}");
        assert!(whole.0.iter().any(|&v| v.abs() > 0.01));
    }
}

#[test]
fn binaural_is_time_invariant() {
    // Impulses at every phase of the delay lines answer alike.
    let (order, len) = (2, 300);
    let y = encode(order, 1.0, 0.3);
    let response = |n0: usize| {
        let input: Vec<Vec<f32>> = y.iter().map(|&g| (0..n0 + len).map(|k| if k == n0 { g as f32 } else { 0.0 }).collect()).collect();
        let refs: Vec<&[f32]> = input.iter().map(|v| v.as_slice()).collect();
        let (mut l, mut r) = (vec![0.0f32; n0 + len], vec![0.0f32; n0 + len]);
        Binaural::new(order, FS).process(&refs, &mut l, &mut r);
        (l[n0..].to_vec(), r[n0..].to_vec())
    };
    let first = response(0);
    for n0 in 1..200 {
        assert!(response(n0) == first, "impulse at {n0}");
    }
}

#[test]
fn a_head_turn_is_spread_over_the_block() {
    let (order, n) = (3, 512);
    // A steady 500 Hz tone from the front.
    let y = encode(order, 0.0, 0.0);
    let input: Vec<Vec<f32>> =
        y.iter().map(|&g| (0..2 * n).map(|k| (g * (2.0 * PI * 500.0 * k as f64 / FS).sin()) as f32).collect()).collect();
    let (mut a, mut b) = (Binaural::new(order, FS), Binaural::new(order, FS));
    let mut outs = Vec::new();
    for (k, r) in [&mut a, &mut b].into_iter().enumerate() {
        let (mut l, mut rr) = (vec![0.0f32; 2 * n], vec![0.0f32; 2 * n]);
        for blk in 0..2 {
            if blk == 1 && k == 1 {
                r.set_head(PI / 2.0, 0.0, 0.0);
            }
            let refs: Vec<&[f32]> = input.iter().map(|v| &v[blk * n..(blk + 1) * n]).collect();
            let (lo, hi) = (blk * n, (blk + 1) * n);
            r.process(&refs, &mut l[lo..hi], &mut rr[lo..hi]);
        }
        outs.push(l);
    }
    let diff: Vec<f64> = outs[0].iter().zip(&outs[1]).map(|(p, q)| (p - q).abs() as f64).collect();
    let early = diff[n..n + 16].iter().fold(0.0f64, |m, &v| m.max(v));
    let late = diff[2 * n - 64..].iter().fold(0.0f64, |m, &v| m.max(v));
    assert!(diff[..n].iter().all(|&v| v == 0.0));
    assert!(late > 0.1 && early < 0.1 * late, "early {early}, late {late}");
}

/// A source whose place is known: where it goes is spread over the block, as a turn of the head is.
#[test]
fn a_near_source_moves_over_the_block() {
    let n = 512;
    let x: Vec<f32> = (0..2 * n).map(|k| (2.0 * PI * 500.0 * k as f64 / FS).sin() as f32).collect();
    let place = |az: f64| {
        let mut e = [[0.0; 16]; 2];
        e.iter_mut().for_each(|e| sh(3, az, 0.0, e));
        e
    };
    let run = |to: f64| {
        let mut b = Near::new(Binaural::new(3, FS));
        let (mut l, mut r) = (vec![0.0f32; 2 * n], vec![0.0f32; 2 * n]);
        for (k, az) in [0.0, to].into_iter().enumerate() {
            let at = k * n..(k + 1) * n;
            b.process(&place(az), [&x[at.clone()], &x[at.clone()]], &mut l[at.clone()], &mut r[at]);
        }
        l
    };
    let diff: Vec<f32> = run(0.0).iter().zip(&run(-PI / 2.0)).map(|(a, b)| (a - b).abs()).collect();
    let most = |x: &[f32]| x.iter().fold(0.0f32, |m, v| m.max(*v));
    // (the filters of the head need some samples to say anything)
    let (early, late) = (most(&diff[n..n + 80]), most(&diff[2 * n - 64..]));
    assert!(most(&diff[..n]) == 0.0 && late > 0.1 && early < 0.3 * late, "early {early}, late {late}");
}
/// A bed has no loudspeakers above: what lies there is heard at its side, as loud as on the horizon (order 1 has no harmonic of its own for that).
#[test]
fn a_bed_is_even_up_to_the_pole() {
    for (name, l, span) in
        [("5.1", Layout::surround_5_1(), 180.0), ("7.1", Layout::surround_7_1(), 180.0), ("stereo", Layout::stereo(), 30.0)]
    {
        for order in 2..=3 {
            let d = decoder(order, &l);
            let mut worst = (0.0f64, 0.0);
            for el in (0..=85).step_by(5) {
                for az in (0..=36).map(|k| -span + span * k as f64 / 18.0) {
                    let e = 10.0 * energy_vector(order, &d, &l, az.to_radians(), (el as f64).to_radians()).1.log10();
                    if e.abs() > worst.0 {
                        worst = (e.abs(), el as f64);
                    }
                }
            }
            println!("{name}, order {order}: {:.2} dB at {} deg", worst.0, worst.1);
            assert!(
                worst.0 < if name == "stereo" && order == 2 { 2.0 } else { 1.1 },
                "{name}, order {order}: {:.2} dB at {} deg",
                worst.0,
                worst.1
            );
        }
    }
}
