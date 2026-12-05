//! Ambisonic sound fields of order 1 to 3: spherical harmonics, conversion into
//! AmbiX, rotation, loudspeaker decoders, and binaural rendering with a
//! spherical head model.
//!
//! Conventions are AmbiX's (Nachbar, Zotter, Deleflie & Sontacchi, "AmbiX - A
//! Suggested Ambisonics Format", Ambisonics Symposium 2011): ACN channel order
//! (l*l + l + m), SN3D, no Condon-Shortley phase. Azimuth runs counter-clockwise
//! from the front (left is +pi/2), elevation upwards, in radians; as vectors x
//! is front, y left, z up.
//!
//! Rotations take yaw (about the vertical, positive to the left), pitch
//! (positive raises the front) and roll (positive lowers the right side) as
//! R = Rz(yaw) Ry(-pitch) Rx(roll): roll, pitch, yaw about the fixed axes, the
//! same as yaw, pitch, roll about the body's own.

use std::f64::consts::PI;

/// Highest order handled: the Furse-Malham set defines no channels above it.
pub const MAX_ORDER: usize = 3;

/// Channels of a full-sphere field of this order, (N+1)^2.
pub fn channels(order: usize) -> usize {
    (order + 1) * (order + 1)
}

fn degree(acn: usize) -> usize {
    (acn as f64).sqrt() as usize
}

pub(crate) fn unit(az: f64, el: f64) -> [f64; 3] {
    [el.cos() * az.cos(), el.cos() * az.sin(), el.sin()]
}

fn apply(r: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    let row = |i: usize| r[i][0] * v[0] + r[i][1] * v[1] + r[i][2] * v[2];
    [row(0), row(1), row(2)]
}

/// Real spherical harmonics of a direction, AmbiX convention, written into
/// `out[..(order+1)^2]`.
pub fn sh(order: usize, azimuth: f64, elevation: f64, out: &mut [f64]) {
    sh_vec(order, unit(azimuth, elevation), out);
}

/// P_l^m(z) = cos^m(el) Q_l^m(z), and cos^m(el) e^{i m az} is (x + iy)^m: no
/// trigonometry, nothing special at the poles. Q follows the recurrence in
/// degree (l - m) P_l^m = (2l - 1) z P_{l-1}^m - (l + m - 1) P_{l-2}^m
/// (Abramowitz & Stegun 8.5.3) from P_m^m = (2m - 1)!! cos^m(el), without the
/// Condon-Shortley (-1)^m. SN3D: sqrt((2 - d_m0) (l-m)!/(l+m)!) (AmbiX paper).
pub(crate) fn sh_vec(order: usize, v: [f64; 3], out: &mut [f64]) {
    let [x, y, z] = v;
    let (mut re, mut im) = (1.0, 0.0);
    let mut start = 1.0;
    for m in 0..=order {
        if m > 0 {
            (re, im) = (re * x - im * y, re * y + im * x);
            start *= (2 * m - 1) as f64;
        }
        let (mut before, mut q) = (0.0, start);
        for l in m..=order {
            if l > m {
                let next = ((2 * l - 1) as f64 * z * q - (l + m - 1) as f64 * before) / (l - m) as f64;
                (before, q) = (q, next);
            }
            let ratio: f64 = ((l - m + 1)..=(l + m)).map(|k| 1.0 / k as f64).product();
            let norm = (if m == 0 { 1.0 } else { 2.0 } * ratio).sqrt();
            out[l * l + l + m] = norm * q * re;
            if m > 0 {
                out[l * l + l - m] = norm * q * im;
            }
        }
    }
}

/// Legendre P_n(x) and its derivative: three-term recurrence (Abramowitz &
/// Stegun 22.7.10) and (1 - x^2) P_n' = n (P_{n-1} - x P_n) (A&S 22.8.5).
fn legendre(n: usize, x: f64) -> (f64, f64) {
    let (mut p0, mut p1) = (1.0, x);
    if n == 0 {
        return (1.0, 0.0);
    }
    for k in 1..n {
        (p0, p1) = (p1, ((2 * k + 1) as f64 * x * p1 - k as f64 * p0) / (k + 1) as f64);
    }
    (p1, n as f64 * (x * p1 - p0) / (x * x - 1.0))
}

/// Gauss-Legendre nodes and weights on [-1, 1], largest node first; exact for
/// polynomials up to degree 2n - 1. Weights w = 2 / ((1 - x^2) P_n'(x)^2)
/// (Abramowitz & Stegun 25.4.29); each node is found by Newton iteration
/// started from Tricomi's estimate cos(pi (i - 1/4) / (n + 1/2)).
pub fn gauss_legendre(n: usize) -> Vec<(f64, f64)> {
    (1..=n)
        .map(|i| {
            let mut x = (PI * (i as f64 - 0.25) / (n as f64 + 0.5)).cos();
            for _ in 0..100 {
                let (p, dp) = legendre(n, x);
                x -= p / dp;
                if (p / dp).abs() < 1e-15 {
                    break;
                }
            }
            let dp = legendre(n, x).1;
            (x, 2.0 / ((1.0 - x * x) * dp * dp))
        })
        .collect()
}

/// Formats a field can arrive in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// ACN order, SN3D: passes unchanged.
    AmbiX,
    /// ACN order, N3D: each degree l is sqrt(2l + 1) louder than SN3D.
    N3D,
    /// Furse-Malham B-format, channels W X Y Z R S T U V K L M N O P Q.
    FuMa,
}

/// FuMa channel k (W X Y Z R S T U V K L M N O P Q) as (ACN index, square of
/// its gain into SN3D). FuMa scales each harmonic to a maximum of 1 and W by
/// 1/sqrt(2); these undo that: the FuMa-to-SN3D factors of the AmbiX paper
/// (Nachbar et al. 2011, table of the Furse-Malham conversion), which follow
/// from the FuMa definitions (Malham, "Higher order Ambisonic systems",
/// University of York, 2003).
#[rustfmt::skip]
const FUMA: [(usize, f64); 16] = [
    (0, 2.0), (3, 1.0), (1, 1.0), (2, 1.0),
    (6, 1.0), (7, 0.75), (5, 0.75), (8, 0.75), (4, 0.75),
    (12, 1.0), (13, 32.0 / 45.0), (11, 32.0 / 45.0), (14, 5.0 / 9.0), (10, 5.0 / 9.0), (15, 5.0 / 8.0), (9, 5.0 / 8.0),
];

/// Converts one frame of `(order+1)^2` channels into AmbiX.
pub fn to_ambix(format: Format, order: usize, input: &[f32], out: &mut [f32]) {
    assert!(order <= MAX_ORDER);
    for k in 0..channels(order) {
        match format {
            Format::AmbiX => out[k] = input[k],
            Format::N3D => out[k] = input[k] / ((2 * degree(k) + 1) as f32).sqrt(),
            Format::FuMa => out[FUMA[k].0] = (input[k] as f64 * FUMA[k].1.sqrt()) as f32,
        }
    }
}

/// The 3x3 rotation of the module's convention (see the top of the file).
pub(crate) fn turn(yaw: f64, pitch: f64, roll: f64) -> [[f64; 3]; 3] {
    let ((sy, cy), (sp, cp), (sr, cr)) = (yaw.sin_cos(), pitch.sin_cos(), roll.sin_cos());
    let z = [[cy, -sy, 0.0], [sy, cy, 0.0], [0.0, 0.0, 1.0]];
    let y = [[cp, 0.0, -sp], [0.0, 1.0, 0.0], [sp, 0.0, cp]];
    let x = [[1.0, 0.0, 0.0], [0.0, cr, -sr], [0.0, sr, cr]];
    let mul = |a: [[f64; 3]; 3], b: [[f64; 3]; 3]| [0, 1, 2].map(|i| [0, 1, 2].map(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()));
    mul(mul(z, y), x)
}

/// Builds rotation matrices, allocating only when made. Entry (i, j) is
/// (2l + 1)/(4 pi) times the integral of Y_i(R u) Y_j(u): turning keeps the
/// degree l, and SN3D harmonics have norm 4 pi/(2l + 1) (AmbiX paper), so these
/// are the coefficients of Y_i(R u) in the Y_j(u). The integrand has degree 2N;
/// Gauss-Legendre in sin(elevation) on N + 1 rings times 2N + 2 equal azimuth
/// steps integrates it exactly (after the azimuth sum a polynomial of degree
/// 2N in sin(elevation) is left).
#[derive(Clone)]
struct Rotator {
    order: usize,
    pts: Vec<[f64; 3]>,
    w: Vec<f64>,
    y: Vec<f64>,
    turned: Vec<f64>,
}

impl Rotator {
    fn new(order: usize) -> Rotator {
        let (c, m) = (channels(order), 2 * order + 2);
        let (mut pts, mut w) = (Vec::new(), Vec::new());
        for (z, wz) in gauss_legendre(order + 1) {
            for az in (0..m).map(|k| 2.0 * PI * k as f64 / m as f64) {
                pts.push(unit(az, z.asin()));
                w.push(wz * 2.0 * PI / m as f64);
            }
        }
        let mut y = vec![0.0; pts.len() * c];
        for (p, row) in pts.iter().zip(y.chunks_mut(c)) {
            sh_vec(order, *p, row);
        }
        Rotator { order, pts, w, y, turned: vec![0.0; c] }
    }

    fn matrix(&mut self, r: &[[f64; 3]; 3], out: &mut [f64]) {
        let c = channels(self.order);
        out.fill(0.0);
        for (q, p) in self.pts.iter().enumerate() {
            sh_vec(self.order, apply(r, *p), &mut self.turned);
            for i in 0..c {
                let l = degree(i);
                for j in l * l..(l + 1) * (l + 1) {
                    out[i * c + j] += self.w[q] * self.turned[i] * self.y[q * c + j];
                }
            }
        }
        for (k, v) in out.iter_mut().enumerate() {
            *v *= (2 * degree(k % c) + 1) as f64 / (4.0 * PI);
        }
    }
}

/// Turns fields of one order again and again without allocating (`rotation` makes its quadrature each time).
#[derive(Clone)]
pub struct Turner(Rotator);
impl Turner {
    pub fn new(order: usize) -> Turner {
        Turner(Rotator::new(order))
    }
    /// The matrix of `rotation` into `out`.
    pub fn matrix(&mut self, yaw: f64, pitch: f64, roll: f64, out: &mut [f64]) {
        self.0.matrix(&turn(yaw, pitch, roll), out)
    }
}

/// Matrix ((N+1)^2 square, row-major) that turns a field: a source encoded at
/// direction d comes out encoded at R d, R = Rz(yaw) Ry(-pitch) Rx(roll).
pub fn rotation(order: usize, yaw: f64, pitch: f64, roll: f64) -> Vec<f64> {
    let mut out = vec![0.0; channels(order) * channels(order)];
    Rotator::new(order).matrix(&turn(yaw, pitch, roll), &mut out);
    out
}

/// max-rE weight per degree, a_l = P_l(r) with r the largest zero of P_{N+1}
/// (the largest Gauss-Legendre node of N + 1 points): the weights that maximise
/// |rE| of a 3D sampling decoder. Zotter & Frank 2012 (AllRAD paper, max-rE
/// weighting) fit this root as cos(137.9 deg / (N + 1.51)).
pub fn max_re(order: usize) -> Vec<f64> {
    let r = gauss_legendre(order + 1)[0].0;
    let mut a = vec![1.0];
    let (mut p0, mut p1) = (1.0, r);
    for l in 1..=order {
        a.push(p1);
        (p0, p1) = (p1, ((2 * l + 1) as f64 * r * p1 - l as f64 * p0) / (l + 1) as f64);
    }
    a
}

/// An icosahedron with every edge cut into `f` parts, pushed onto the sphere:
/// 10 f^2 + 2 nearly even points. Vertices: the cyclic permutations of
/// (0, +-1, +-phi), phi the golden ratio (Coxeter, "Regular Polytopes", ch. 3).
/// The set is invariant under the full icosahedral group, so equal weights
/// integrate every spherical polynomial up to degree 5 exactly (Sobolev 1962,
/// Soviet Math. Dokl. 3: only invariant harmonics need checking, and the lowest
/// icosahedral one has degree 6). Even f puts points on the six axis
/// directions; the set is mirror symmetric left to right.
fn geodesic(f: usize) -> Vec<[f64; 3]> {
    let g = (1.0 + 5f64.sqrt()) / 2.0;
    let mut v = Vec::new();
    for a in [-1.0, 1.0] {
        for b in [-g, g] {
            v.extend([[0.0, a, b], [a, b, 0.0], [b, 0.0, a]]);
        }
    }
    let edge = |a: [f64; 3], b: [f64; 3]| ((0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>() - 4.0).abs() < 1e-9;
    let faces = (0..12).flat_map(|i| (i + 1..12).flat_map(move |j| (j + 1..12).map(move |k| [i, j, k])));
    let mut pts: Vec<[f64; 3]> = Vec::new();
    for [i, j, k] in faces.filter(|&[i, j, k]| edge(v[i], v[j]) && edge(v[j], v[k]) && edge(v[i], v[k])) {
        for (p, q) in (0..=f).flat_map(|p| (0..=f - p).map(move |q| (p as f64 / f as f64, q as f64 / f as f64))) {
            let u: [f64; 3] = [0, 1, 2].map(|d| v[i][d] + p * (v[j][d] - v[i][d]) + q * (v[k][d] - v[i][d]));
            let n = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt();
            let u = u.map(|x| x / n);
            if !pts.iter().any(|w| (0..3).all(|d| (w[d] - u[d]).abs() < 1e-9)) {
                pts.push(u);
            }
        }
    }
    pts
}

/// Loudspeakers as (azimuth, elevation) in radians, in the order of the
/// channels they play.
#[derive(Clone, Debug)]
pub struct Layout {
    directions: Vec<(f64, f64)>,
    lfe: Option<usize>,
    /// Even enough to decode by sampling, without panning.
    dense: bool,
}

impl Layout {
    fn ring(degrees: &[f64], lfe: Option<usize>) -> Layout {
        let directions = degrees.iter().map(|d| (d.to_radians(), 0.0)).collect();
        Layout { directions, lfe, dense: false }
    }

    /// L R at +-30 deg.
    pub fn stereo() -> Layout {
        Layout::ring(&[30.0, -30.0], None)
    }

    /// L R C LFE Ls Rs at 30, -30, 0, -, 110, -110 deg (ITU-R BS.775-3, the
    /// 3/2 reference layout with surrounds at their nominal 110 deg).
    pub fn surround_5_1() -> Layout {
        Layout::ring(&[30.0, -30.0, 0.0, 0.0, 110.0, -110.0], Some(3))
    }

    /// L R C LFE Lss Rss Lrs Rrs at 30, -30, 0, -, 90, -90, 135, -135 deg
    /// (ITU-R BS.2051-3 system I, 0+7+0, channels in SMPTE order).
    pub fn surround_7_1() -> Layout {
        Layout::ring(&[30.0, -30.0, 0.0, 0.0, 90.0, -90.0, 135.0, -135.0], Some(3))
    }

    /// L R C LFE Ls Rs Ltf Rtf Ltr Rtr: 5.1 as above, and above it at 30 deg of
    /// elevation 30, -30, 110, -110 deg (ITU-R BS.2051-3 system D, 4+5+0, its
    /// nominal positions).
    pub fn surround_5_1_4() -> Layout {
        let mut l = Layout::surround_5_1();
        l.directions.extend([30.0, -30.0, 110.0, -110.0].map(|a: f64| (a.to_radians(), 30f64.to_radians())));
        l
    }

    /// L R C LFE Lss Rss Lrs Rrs Ltf Rtf Ltr Rtr: 7.1 as above, and above it
    /// at 30 deg of elevation 45, -45, 135, -135 deg (ITU-R BS.2051-3 system J,
    /// 4+7+0, its nominal positions).
    pub fn surround_7_1_4() -> Layout {
        let mut l = Layout::surround_7_1();
        l.directions.extend([45.0, -45.0, 135.0, -135.0].map(|a: f64| (a.to_radians(), 30f64.to_radians())));
        l
    }

    /// 362 virtual loudspeakers spread evenly over the sphere: the layout the
    /// binaural renderer decodes to.
    pub fn headphones() -> Layout {
        let directions = geodesic(6).iter().map(|u| (u[1].atan2(u[0]), u[2].asin())).collect();
        Layout { directions, lfe: None, dense: true }
    }

    pub fn directions(&self) -> &[(f64, f64)] {
        &self.directions
    }

    pub fn len(&self) -> usize {
        self.directions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.directions.is_empty()
    }

    /// The low-frequency channel, which the decoders leave silent.
    pub fn lfe(&self) -> Option<usize> {
        self.lfe
    }
}

/// Sampling decoder with max-rE weights on equally weighted points: point v
/// gets (1/V) sum_l (2l + 1) a_l P_l(cos gamma), gamma its angle to the
/// source, written per channel with the SN3D addition theorem
/// sum_m Y_lm(u) Y_lm(d) = P_l(u . d).
fn sampling(order: usize, pts: &[[f64; 3]]) -> Vec<f64> {
    let (c, a) = (channels(order), max_re(order));
    let mut d = vec![0.0; pts.len() * c];
    for (p, row) in pts.iter().zip(d.chunks_mut(c)) {
        sh_vec(order, *p, row);
        for (j, v) in row.iter_mut().enumerate() {
            let l = degree(j);
            *v *= (2 * l + 1) as f64 * a[l] / pts.len() as f64;
        }
    }
    d
}

/// Loudspeakers of a horizontal layout by azimuth, with imaginary ones (None)
/// splitting gaps wider than 162 deg so every neighbouring pair can pan; their
/// signal is dropped, as AllRAD does with imaginary loudspeakers.
fn ring(layout: &Layout) -> Vec<(f64, Option<usize>)> {
    let mut real: Vec<(f64, Option<usize>)> =
        (0..layout.len()).filter(|&i| Some(i) != layout.lfe).map(|i| (layout.directions[i].0.rem_euclid(2.0 * PI), Some(i))).collect();
    real.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = Vec::new();
    for k in 0..real.len() {
        let (a, b) = (real[k].0, real[(k + 1) % real.len()].0);
        let gap = if real.len() == 1 { 2.0 * PI } else { (b - a).rem_euclid(2.0 * PI) };
        out.push(real[k]);
        let parts = (gap / (0.9 * PI)).ceil() as usize;
        out.extend((1..parts).map(|p| (a + gap * p as f64 / parts as f64, None)));
    }
    out
}

/// A direction of a source that the refinement looks at.
#[derive(Clone, Copy)]
struct Target {
    /// Where the source is.
    source: f64,
    /// Where it is to be heard: there, or (outside of what the layout spans) at the nearer loudspeaker of the gap.
    heard: f64,
    /// The largest |rE| there.
    best: f64,
    /// Between neighbouring loudspeakers: its loudness and |rE| count too.
    inside: bool,
}

/// Weight of the direction of a source outside of what a layout spans (the
/// back of stereo): enough to keep it on its own side, which an order-limited
/// decoder refined only between the loudspeakers does not (measured before:
/// a source at 112 deg 56 dB louder on the far side of stereo, order 1).
/// Measured with it: 0.4 dB louder on its side at 179 deg and more elsewhere;
/// between the loudspeakers rE within 4.21, 1.85, 1.78 deg (3.16, 1.64, 1.43
/// without it).
const OUTSIDE: f64 = 0.03;

/// Azimuths (1 deg apart or closer) between neighbouring real loudspeakers,
/// where a horizontal layout can place a source, each with the largest |rE|
/// there: that of intensity panning on the pair, whose energies
/// sin(b - phi) and sin(phi - a) sum to the vector sin(b - a) u(phi). Across a
/// gap that only imaginary loudspeakers fill, sources are to be heard at the
/// nearer real one, but in its very middle, where no side is the nearer.
fn span(layout: &Layout) -> Vec<Target> {
    let ring = ring(layout);
    let real: Vec<f64> = ring.iter().filter(|x| x.1.is_some()).map(|x| x.0).collect();
    let mut out = Vec::new();
    for k in 0..real.len() {
        let (a, b) = (real[k], real[(k + 1) % real.len()]);
        let gap = if real.len() == 1 { 2.0 * PI } else { (b - a).rem_euclid(2.0 * PI) };
        let steps = (gap.to_degrees().ceil() as usize).max(1);
        let filled = ring.iter().any(|x| x.1.is_none() && (x.0 - a).rem_euclid(2.0 * PI) < gap);
        for s in 0..steps {
            let phi = a + gap * s as f64 / steps as f64;
            if !filled {
                out.push(Target { source: phi, heard: phi, best: gap.sin() / ((a + gap - phi).sin() + (phi - a).sin()), inside: true });
            } else if ((phi - a) - gap / 2.0).abs() > 0.5f64.to_radians() && s > 0 {
                let heard = if phi - a < gap / 2.0 { a } else { b };
                out.push(Target { source: phi, heard, best: 1.0, inside: false });
            }
        }
    }
    out
}

/// All-round ambisonic decoding (Zotter & Frank 2012, "All-Round Ambisonic
/// Panning and Decoding", JAES 60(10)) of a horizontal ring: a max-rE sampling
/// decoder onto 1002 even virtual points, each panned onto the ring by vector
/// base intensity panning on triangles of a neighbouring pair and an imaginary
/// loudspeaker at a pole (the AllRAD paper's remedy for horizontal layouts),
/// whose gain is dropped. VBIP (Pernaux, Boussard & Jot, DAFx 1998) takes the
/// gains of vector base panning (Pulkki 1997, JAES 45(6), g = L^-1 p) as
/// energies, so each pair's energy vector points at the virtual source.
/// Speakers x channels, LFE row zero, not normalised.
pub fn allrad(order: usize, layout: &Layout) -> Vec<f64> {
    assert!(!layout.dense, "AllRAD takes loudspeakers, not the sphere");
    if layout.directions.iter().any(|d| d.1 != 0.0) {
        return allrad_3d(order, layout);
    }
    let (c, virt) = (channels(order), geodesic(10));
    let samp = sampling(order, &virt);
    let ring = ring(layout);
    let mut d = vec![0.0; layout.len() * c];
    for (v, p) in virt.iter().enumerate() {
        'found: for k in 0..ring.len() {
            let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
            for pole in [[0.0, 0.0, 1.0], [0.0, 0.0, -1.0]] {
                let (ua, ub) = (unit(a.0, 0.0), unit(b.0, 0.0));
                let whole = det(ua, ub, pole);
                let h = [det(*p, ub, pole) / whole, det(ua, *p, pole) / whole, det(ua, ub, *p) / whole];
                if h.iter().any(|&x| x < -1e-9) {
                    continue;
                }
                let sum: f64 = h.iter().map(|x| x.max(0.0)).sum();
                for (spk, e) in [(a.1, h[0]), (b.1, h[1])] {
                    if let Some(s) = spk {
                        let g = (e.max(0.0) / sum).sqrt();
                        for j in 0..c {
                            d[s * c + j] += g * samp[v * c + j];
                        }
                    }
                }
                break 'found;
            }
        }
    }
    d
}

fn det(a: [f64; 3], b: [f64; 3], e: [f64; 3]) -> f64 {
    a[0] * (b[1] * e[2] - b[2] * e[1]) - a[1] * (b[0] * e[2] - b[2] * e[0]) + a[2] * (b[0] * e[1] - b[1] * e[0])
}

/// Loudspeakers with height, as unit vectors, and an imaginary one straight
/// below (None) where the AllRAD paper puts one under a layout that has no
/// loudspeakers there; its signal is dropped.
fn points(layout: &Layout) -> Vec<(Option<usize>, [f64; 3])> {
    let mut v: Vec<(Option<usize>, [f64; 3])> = (0..layout.len())
        .filter(|&i| Some(i) != layout.lfe)
        .map(|i| (Some(i), unit(layout.directions[i].0, layout.directions[i].1)))
        .collect();
    v.push((None, [0.0, 0.0, -1.0]));
    v
}

/// Faces of the convex hull of `points`: every triple whose plane leaves all
/// the others on one side. Loudspeakers in one plane (a ring above) give
/// triangles that overlap; each pans what lies inside of it.
fn hull(p: &[(Option<usize>, [f64; 3])]) -> Vec<[usize; 3]> {
    let n = p.len();
    let mut out = Vec::new();
    for i in 0..n {
        for j in i + 1..n {
            for k in j + 1..n {
                let (a, b, c) = (p[i].1, p[j].1, p[k].1);
                let (u, v) = ([0, 1, 2].map(|d| b[d] - a[d]), [0, 1, 2].map(|d| c[d] - a[d]));
                let nrm = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
                let len = (nrm[0] * nrm[0] + nrm[1] * nrm[1] + nrm[2] * nrm[2]).sqrt();
                if len < 1e-6 {
                    continue;
                }
                let side = |m: usize| (0..3).map(|d| nrm[d] * (p[m].1[d] - a[d])).sum::<f64>() / len;
                let others = (0..n).filter(|&m| m != i && m != j && m != k);
                if others.clone().all(|m| side(m) <= 1e-9) || others.clone().all(|m| side(m) >= -1e-9) {
                    out.push([i, j, k]);
                }
            }
        }
    }
    out
}

/// Energies of vector base intensity panning of `q` on the first face that
/// holds it: (loudspeaker, energy), energies summing to 1.
fn vbip(p: &[(Option<usize>, [f64; 3])], faces: &[[usize; 3]], q: [f64; 3]) -> [(Option<usize>, f64); 3] {
    for f in faces {
        let (a, b, c) = (p[f[0]].1, p[f[1]].1, p[f[2]].1);
        let whole = det(a, b, c);
        let h = [det(q, b, c) / whole, det(a, q, c) / whole, det(a, b, q) / whole];
        if h.iter().any(|&x| x < -1e-9) {
            continue;
        }
        let sum: f64 = h.iter().map(|x| x.max(0.0)).sum();
        return [0, 1, 2].map(|k| (p[f[k]].0, h[k].max(0.0) / sum));
    }
    [(None, 1.0), (None, 0.0), (None, 0.0)]
}

/// AllRAD of loudspeakers with height: the max-rE sampling decoder onto 1002
/// even virtual points, each panned by intensity (VBIP, as `allrad`) on the
/// triangle of the hull of the loudspeakers and an imaginary one below that
/// holds it (Zotter & Frank 2012).
fn allrad_3d(order: usize, layout: &Layout) -> Vec<f64> {
    let (c, virt) = (channels(order), geodesic(10));
    let samp = sampling(order, &virt);
    let p = points(layout);
    let faces = hull(&p);
    let mut d = vec![0.0; layout.len() * c];
    for (v, q) in virt.iter().enumerate() {
        for (spk, e) in vbip(&p, &faces, *q) {
            if let Some(s) = spk {
                for j in 0..c {
                    d[s * c + j] += e.sqrt() * samp[v * c + j];
                }
            }
        }
    }
    d
}

/// Directions above the horizon, 6 deg apart or closer, where a layout with
/// height places a source, each with the largest |rE| there: that of
/// intensity panning on its triangle.
fn above(layout: &Layout) -> Vec<((f64, f64), f64)> {
    let p = points(layout);
    let faces = hull(&p);
    let mut out = Vec::new();
    for ring in 0..=15 {
        let el = (ring as f64 * 6.0).to_radians();
        let n = ((60.0 * el.cos()).round() as usize).max(1);
        for k in 0..n {
            let az = 2.0 * PI * k as f64 / n as f64 - PI;
            let e = vbip(&p, &faces, unit(az, el));
            let v = e.iter().fold([0.0; 3], |v, &(s, w)| match s {
                Some(s) => {
                    let u = unit(layout.directions[s].0, layout.directions[s].1);
                    [0, 1, 2].map(|d| v[d] + w * u[d])
                }
                None => v,
            });
            out.push(((az, el), (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()));
        }
    }
    out
}

/// `refine` for loudspeakers with height: every coefficient of every row is
/// refined by Levenberg-Marquardt over the directions above the horizon
/// (`above`), for the direction of rE (two angles across it), an even
/// energy and |rE| kept high, tied to AllRAD by PULL. A residual of target t
/// depends on coefficient (k, j) as a_k(t) Y_j(t), so the normal equations
/// are summed as K x K blocks times the outer products of the harmonics.
fn refine_3d(order: usize, layout: &Layout, d: &mut [f64]) {
    let c = channels(order);
    // Measured on 5.1.4 and 7.1.4: with the weights of `refine` the energy vector of order 1 stays 10 and 7.5 deg off on the horizon behind (above
    // it, nothing below holds it down); the direction 4 times as heavy and the loudness twice reach 4.7 and 4.1 deg, with 2.3 and 2.1 dB of
    // loudness spread (orders 2 and 3: within 2.1 deg and 0.8 dB).
    let (wd, wl, ws, pull, iters) = (4.0, 2.0 * LEVEL, SPREAD, PULL, 200);
    let targets = above(layout);
    let spk: Vec<usize> = (0..layout.len()).filter(|&i| Some(i) != layout.lfe).collect();
    let dirs: Vec<[f64; 3]> = spk.iter().map(|&s| unit(layout.directions[s].0, layout.directions[s].1)).collect();
    let nk = spk.len();
    let ys: Vec<Vec<f64>> = targets
        .iter()
        .map(|&((az, el), _)| {
            let mut y = vec![0.0; c];
            sh(order, az, el, &mut y);
            y
        })
        .collect();
    // tangent directions across each target
    let frames: Vec<[[f64; 3]; 3]> = targets
        .iter()
        .map(|&((az, el), _)| [unit(az, el), unit(az + PI / 2.0, 0.0), [-el.sin() * az.cos(), -el.sin() * az.sin(), el.cos()]])
        .collect();
    let start: Vec<f64> = spk.iter().flat_map(|&s| d[s * c..(s + 1) * c].to_vec()).collect();
    let np = nk * c;
    // residuals of every target, and when asked a_k(t) of each (4 x K)
    let eval = |p: &[f64], e0: f64, r: &mut [f64], mut a: Option<&mut [f64]>| {
        let mut g = vec![0.0; nk];
        for (t, ((_, best), y)) in targets.iter().zip(&ys).enumerate() {
            for (k, gk) in g.iter_mut().enumerate() {
                *gk = (0..c).map(|j| p[k * c + j] * y[j]).sum();
            }
            let e: f64 = g.iter().map(|x| x * x).sum();
            let mut v = [0.0; 3];
            for k in 0..nk {
                (0..3).for_each(|q| v[q] += g[k] * g[k] * dirs[k][q]);
            }
            let [u, t1, t2] = frames[t];
            let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
            let (x, y1, y2) = (dot(v, u), dot(v, t1), dot(v, t2));
            let len = dot(v, v).sqrt();
            r[4 * t] = wd * y1.atan2(x);
            r[4 * t + 1] = wd * y2.atan2(x);
            r[4 * t + 2] = wl * 0.5 * (e / e0).ln();
            r[4 * t + 3] = ws * (1.0 - len / (e * best));
            if let Some(a) = a.as_deref_mut() {
                for k in 0..nk {
                    let s = dirs[k];
                    let de = 2.0 * g[k];
                    let (dx, d1, d2) = (de * dot(s, u), de * dot(s, t1), de * dot(s, t2));
                    let dl = de * dot(v, s) / len;
                    let at = &mut a[(4 * t) * nk..];
                    at[k] = wd * (x * d1 - y1 * dx) / (x * x + y1 * y1);
                    at[nk + k] = wd * (x * d2 - y2 * dx) / (x * x + y2 * y2);
                    at[2 * nk + k] = wl * 0.5 * de / e;
                    at[3 * nk + k] = -ws * (dl / e - len * de / (e * e)) / best;
                }
            }
        }
    };
    let nr = 4 * targets.len();
    let mut r = vec![0.0; nr];
    eval(&start, 1.0, &mut r, None);
    let e0 = (0..targets.len()).map(|t| (r[4 * t + 2] / (wl * 0.5)).exp()).sum::<f64>() / targets.len() as f64;
    let cost = |p: &[f64], r: &mut [f64]| {
        eval(p, e0, r, None);
        r.iter().map(|x| x * x).sum::<f64>() + pull * pull * p.iter().zip(&start).map(|(a, b)| (a - b).powi(2)).sum::<f64>()
    };
    let (mut p, mut a, mut mu) = (start.clone(), vec![0.0; nr * nk], 1e-3);
    let mut now = cost(&p, &mut r);
    for _ in 0..iters {
        eval(&p, e0, &mut r, Some(&mut a));
        let mut normal = vec![0.0; np * np];
        let mut grad: Vec<f64> = p.iter().zip(&start).map(|(x, s)| pull * pull * (x - s)).collect();
        let mut m = vec![0.0; nk * nk];
        for (t, y) in ys.iter().enumerate() {
            m.fill(0.0);
            for q in 0..4 {
                let row = &a[(4 * t + q) * nk..(4 * t + q + 1) * nk];
                for k in 0..nk {
                    grad[k * c..(k + 1) * c].iter_mut().zip(y).for_each(|(gr, yj)| *gr += row[k] * yj * r[4 * t + q]);
                    for l in 0..=k {
                        m[k * nk + l] += row[k] * row[l];
                    }
                }
            }
            for k in 0..nk {
                for l in 0..=k {
                    let w = m[k * nk + l];
                    if w == 0.0 {
                        continue;
                    }
                    for i in 0..c {
                        let wi = w * y[i];
                        let base = (k * c + i) * np + l * c;
                        normal[base..base + c].iter_mut().zip(y).for_each(|(n, yj)| *n += wi * yj);
                    }
                }
            }
        }
        // the blocks below the diagonal of K are mirrored
        for i in 0..np {
            for j in 0..i {
                let v = normal[i * np + j];
                normal[j * np + i] = v;
            }
            normal[i * np + i] += pull * pull;
        }
        let mut better = false;
        while mu < 1e8 {
            let mut lm = normal.clone();
            (0..np).for_each(|i| lm[i * np + i] *= 1.0 + mu);
            let mut step: Vec<f64> = grad.iter().map(|g| -g).collect();
            if solve(&mut lm, &mut step, np) {
                let trial: Vec<f64> = p.iter().zip(&step).map(|(a, b)| a + b).collect();
                let new = cost(&trial, &mut r);
                if new < now {
                    better = now - new > 1e-6 * now;
                    (p, now, mu) = (trial, new, (mu / 3.0).max(1e-9));
                    break;
                }
            }
            mu *= 4.0;
        }
        if !better {
            break;
        }
    }
    for (k, &s) in spk.iter().enumerate() {
        d[s * c..(s + 1) * c].copy_from_slice(&p[k * c..(k + 1) * c]);
    }
}

/// Energy vector rE = sum g^2 u / sum g^2 (Gerzon 1992, "General metatheory
/// of auditory localisation", AES 92nd Convention, preprint 3306) and the
/// energy sum g^2 of a decoder for a source encoded at (azimuth, elevation).
pub fn energy_vector(order: usize, decoder: &[f64], layout: &Layout, azimuth: f64, elevation: f64) -> ([f64; 3], f64) {
    let c = channels(order);
    let mut y = vec![0.0; c];
    sh(order, azimuth, elevation, &mut y);
    let (mut v, mut e) = ([0.0; 3], 0.0);
    for (s, &(az, el)) in layout.directions.iter().enumerate() {
        let g2 = (0..c).map(|j| decoder[s * c + j] * y[j]).sum::<f64>().powi(2);
        let u = unit(az, el);
        e += g2;
        (0..3).for_each(|k| v[k] += g2 * u[k]);
    }
    (v.map(|x| x / e), e)
}

/// Weights of the refinement: residuals are the direction error of rE in
/// radians, LEVEL times half the log energy (1 dB is 0.058 before the
/// weight) and SPREAD times 1 - |rE| / (largest |rE| there); PULL ties the
/// coefficients to AllRAD.
const LEVEL: f64 = 0.5;
const SPREAD: f64 = 0.3;
const PULL: f64 = 0.02;

/// On the horizon an order-N gain is a circular harmonic series
/// h = (1, cos phi, sin phi, ..., cos N phi, sin N phi). Channel j becomes
/// s_j h_i: this gives (i, s_j) per channel.
fn horizon(order: usize) -> Vec<(usize, f64)> {
    let mut y = vec![0.0; channels(order)];
    (0..channels(order))
        .map(|j| {
            let m = j as i64 - (degree(j) * degree(j) + degree(j)) as i64;
            let a = m.unsigned_abs() as usize;
            sh(order, if m < 0 { PI / (2 * a) as f64 } else { 0.0 }, 0.0, &mut y);
            (2 * a - (m > 0) as usize, y[j])
        })
        .collect()
}

/// Three residuals per target azimuth for the circular coefficients `p`
/// (loudspeaker k, term i at k * (2N+1) + i), and their Jacobian when asked,
/// stored a parameter at a time.
fn residuals(order: usize, p: &[f64], az: &[f64], targets: &[Target], e0: f64, r: &mut [f64], mut jac: Option<&mut [f64]>) {
    let (w, nr) = (2 * order + 1, r.len());
    let (mut h, mut g) = (vec![1.0; w], vec![0.0; az.len()]);
    for (t, x) in targets.iter().enumerate() {
        let (phi, best) = (x.source, x.best);
        // outside: its direction alone, lightly
        let (wd, wl, ws) = if x.inside { (1.0, LEVEL, SPREAD) } else { (OUTSIDE, 0.0, 0.0) };
        for m in 1..=order {
            (h[2 * m], h[2 * m - 1]) = (m as f64 * phi).sin_cos();
        }
        for (k, gk) in g.iter_mut().enumerate() {
            *gk = (0..w).map(|i| p[k * w + i] * h[i]).sum();
        }
        let e: f64 = g.iter().map(|x| x * x).sum();
        let a: f64 = g.iter().zip(az).map(|(y, &f)| y * y * (f - x.heard).sin()).sum();
        let b: f64 = g.iter().zip(az).map(|(y, &f)| y * y * (f - x.heard).cos()).sum();
        let v = (a * a + b * b).sqrt();
        r[3 * t] = wd * a.atan2(b);
        r[3 * t + 1] = wl * 0.5 * (e / e0).ln();
        r[3 * t + 2] = ws * (1.0 - v / (e * best));
        if let Some(jac) = jac.as_deref_mut() {
            for k in 0..az.len() {
                let (s, co) = (az[k] - x.heard).sin_cos();
                let de = 2.0 * g[k];
                let (da, db) = (de * s, de * co);
                let rows =
                    [wd * (b * da - a * db) / (v * v), wl * 0.5 * de / e, -ws * ((a * da + b * db) / (v * e) - v * de / (e * e)) / best];
                for (q, dq) in rows.iter().enumerate() {
                    for i in 0..w {
                        jac[(k * w + i) * nr + 3 * t + q] = dq * h[i];
                    }
                }
            }
        }
    }
}

/// Cholesky solve of the symmetric positive definite system a x = b, in place.
fn solve(a: &mut [f64], b: &mut [f64], n: usize) -> bool {
    for j in 0..n {
        let s = a[j * n + j] - (0..j).map(|k| a[j * n + k].powi(2)).sum::<f64>();
        if s <= 0.0 {
            return false;
        }
        a[j * n + j] = s.sqrt();
        for i in j + 1..n {
            let t = a[i * n + j] - (0..j).map(|k| a[i * n + k] * a[j * n + k]).sum::<f64>();
            a[i * n + j] = t / a[j * n + j];
        }
    }
    for i in 0..n {
        b[i] = (b[i] - (0..i).map(|k| a[i * n + k] * b[k]).sum::<f64>()) / a[i * n + i];
    }
    for i in (0..n).rev() {
        b[i] = (b[i] - (i + 1..n).map(|k| a[k * n + i] * b[k]).sum::<f64>()) / a[i * n + i];
    }
    true
}

/// Plain AllRAD leaves the energy vector of an order-limited decoder off
/// target between widely spaced loudspeakers (behind the listener on 5.1,
/// at the edges of stereo) and the level uneven. This refines each row's
/// horizontal part by Levenberg-Marquardt (Marquardt 1963, SIAM J. Appl.
/// Math. 11(2)) over the azimuths the layout spans, 1 deg apart: direction
/// error of rE, flat energy, and |rE| kept high (direction alone is met by a
/// nearly omnidirectional decoder). Each row then takes the smallest change
/// that gives its new horizontal coefficients, so what the horizon does not
/// see (elevated sources) stays as AllRAD made it.
fn refine(order: usize, layout: &Layout, d: &mut [f64]) {
    let (c, w) = (channels(order), 2 * order + 1);
    let map = horizon(order);
    let mut norm = vec![0.0; w];
    map.iter().for_each(|&(i, s)| norm[i] += s * s);
    let targets = span(layout);
    let spk: Vec<usize> = (0..layout.len()).filter(|&i| Some(i) != layout.lfe).collect();
    let az: Vec<f64> = spk.iter().map(|&s| layout.directions[s].0).collect();
    let mut start = vec![0.0; spk.len() * w];
    for (k, &s) in spk.iter().enumerate() {
        map.iter().enumerate().for_each(|(j, &(i, sj))| start[k * w + i] += d[s * c + j] * sj);
    }
    let (np, nr) = (start.len(), 3 * targets.len());
    let mut r = vec![0.0; nr];
    residuals(order, &start, &az, &targets, 1.0, &mut r, None);
    let inside: Vec<usize> = (0..targets.len()).filter(|&t| targets[t].inside).collect();
    let e0 = inside.iter().map(|&t| (r[3 * t + 1] / (LEVEL * 0.5)).exp()).sum::<f64>() / inside.len() as f64;
    let cost = |p: &[f64], r: &mut [f64]| {
        residuals(order, p, &az, &targets, e0, r, None);
        r.iter().map(|x| x * x).sum::<f64>() + PULL * PULL * p.iter().zip(&start).map(|(a, b)| (a - b).powi(2)).sum::<f64>()
    };
    let (mut p, mut jac, mut mu) = (start.clone(), vec![0.0; nr * np], 1e-3);
    let mut now = cost(&p, &mut r);
    for _ in 0..300 {
        residuals(order, &p, &az, &targets, e0, &mut r, Some(&mut jac));
        let mut normal = vec![0.0; np * np];
        let mut grad = vec![0.0; np];
        for i in 0..np {
            let ci = &jac[i * nr..(i + 1) * nr];
            grad[i] = ci.iter().zip(&r).map(|(a, b)| a * b).sum::<f64>() + PULL * PULL * (p[i] - start[i]);
            for j in 0..=i {
                let v = ci.iter().zip(&jac[j * nr..(j + 1) * nr]).map(|(a, b)| a * b).sum::<f64>();
                normal[i * np + j] = v;
                normal[j * np + i] = v;
            }
            normal[i * np + i] += PULL * PULL;
        }
        let mut better = false;
        while mu < 1e8 {
            let mut a = normal.clone();
            (0..np).for_each(|i| a[i * np + i] *= 1.0 + mu);
            let mut step: Vec<f64> = grad.iter().map(|g| -g).collect();
            if solve(&mut a, &mut step, np) {
                let trial: Vec<f64> = p.iter().zip(&step).map(|(a, b)| a + b).collect();
                let new = cost(&trial, &mut r);
                if new < now {
                    better = now - new > 1e-6 * now;
                    (p, now, mu) = (trial, new, (mu / 3.0).max(1e-9));
                    break;
                }
            }
            mu *= 4.0;
        }
        if !better {
            break;
        }
    }
    for (k, &s) in spk.iter().enumerate() {
        for (j, &(i, sj)) in map.iter().enumerate() {
            d[s * c + j] += (p[k * w + i] - start[k * w + i]) * sj / norm[i];
        }
    }
}

/// What is above or below a horizontal layout is heard at its side. Plain AllRAD loses the energy that it gives to the imaginary loudspeakers at the
/// poles (measured: up to 8.7 dB at 85 deg, 7.1, order 3). Each row keeps what it is on the horizon, where its part of order m is a harmonic of the
/// azimuth, and gets one profile of height for each m, the same for every loudspeaker: cos^m(el) (1 + k z^2), where the order has a second harmonic for
/// that (m = 0 from order 2, m = 1 from order 3). The two k are those that keep the loudness even and the direction true from the horizon to the pole.
/// Measured with them: from -0.8 to 1.0 dB up to 85 deg on 5.1 and 7.1 at order 3.
fn raise(order: usize, layout: &Layout, d: &mut [f64]) {
    let c = channels(order);
    let map = horizon(order);
    let at = |l: usize, i: usize| {
        // the term i of the horizon is cos or sin of m: its channel of degree l
        let m = i.div_ceil(2);
        if i % 2 == 1 { l * l + l + m } else { l * l + l - m }
    };
    // what every loudspeaker has of each harmonic on the horizon
    let flat: Vec<f64> = (0..layout.len())
        .flat_map(|s| {
            let row = &d[s * c..(s + 1) * c];
            let mut h = vec![0.0; 2 * order + 1];
            map.iter().zip(row).for_each(|(&(i, y), g)| h[i] += g * y);
            h
        })
        .collect();
    let with = |k: [f64; 2]| {
        let mut out = vec![0.0; d.len()];
        for (s, row) in out.chunks_mut(c).enumerate() {
            for i in 0..2 * order + 1 {
                let (m, h) = (i.div_ceil(2), flat[s * (2 * order + 1) + i]);
                let y = |l: usize| map[at(l, i)].1;
                match m {
                    // z^2 = (Y00 + 2 Y20) / 3; cos z^2 = (Y11 + cos (5 z^2 - 1)) / 5, and Y31 is -y cos (5 z^2 - 1) with y what it is on the horizon
                    0 if order >= 2 => (row[0], row[at(2, 0)]) = (h * (1.0 + k[0] / 3.0), h * k[0] * 2.0 / 3.0),
                    1 if order >= 3 => (row[at(1, i)], row[at(3, i)]) = (h * (1.0 + k[1] / 5.0), -h * k[1] / 5.0 / y(3)),
                    _ => row[at(m, i)] = h / y(m),
                }
            }
        }
        out
    };
    let places: Vec<(f64, f64)> =
        span(layout).iter().filter(|t| t.inside).step_by(10).flat_map(|t| (1..=17).map(|e| (t.source, e as f64 * PI / 36.0))).collect();
    let ahead = energy_vector(order, d, layout, 0.0, 0.0).1;
    let cost = |k: [f64; 2]| -> f64 {
        let d = with(k);
        let one = |&(az, el): &(f64, f64)| {
            let (v, e) = energy_vector(order, &d, layout, az, el);
            let off = (v[1] * az.cos() - v[0] * az.sin()).atan2(v[0] * az.cos() + v[1] * az.sin());
            (off * el.cos()).powi(2) + (0.25 * (e / ahead).ln()).powi(2)
        };
        places.iter().map(one).sum()
    };
    let (mut k, mut step) = ([0.0; 2], 0.8);
    let mut now = cost(k);
    while step > 0.01 {
        let tries = [[step, 0.0], [-step, 0.0], [0.0, step], [0.0, -step]].map(|s| [k[0] + s[0], k[1] + s[1]]);
        match tries.map(|t| (cost(t), t)).into_iter().min_by(|a, b| a.0.total_cmp(&b.0)) {
            Some((c, t)) if c < now => (now, k) = (c, t),
            _ => step *= 0.5,
        }
    }
    d.copy_from_slice(&with(k));
}

/// Decoder matrix (loudspeakers x channels, row-major) for AmbiX input of
/// this order, scaled so a source straight ahead plays at unit energy. Dense
/// layouts get the max-rE sampling decoder; horizontal rings get AllRAD
/// refined for the energy vector (see `refine`).
pub fn decoder(order: usize, layout: &Layout) -> Vec<f64> {
    assert!(order <= MAX_ORDER);
    let mut d = if layout.dense {
        let pts: Vec<[f64; 3]> = layout.directions.iter().map(|&(a, e)| unit(a, e)).collect();
        sampling(order, &pts)
    } else {
        let mut d = allrad(order, layout);
        if layout.directions.iter().any(|d| d.1 != 0.0) {
            refine_3d(order, layout, &mut d);
        } else {
            refine(order, layout, &mut d);
            raise(order, layout, &mut d);
        }
        d
    };
    let front = energy_vector(order, &d, layout, 0.0, 0.0).1;
    d.iter_mut().for_each(|v| *v /= front.sqrt());
    d
}

/// Spherical head of Brown & Duda 1998 ("A structural model for binaural
/// sound synthesis", IEEE Trans. Speech Audio Proc. 6(5), section on the head
/// model): radius a = 8.75 cm, c = 343 m/s, shadow minimum alpha_min = 0.1 at
/// theta_min = 150 deg. Ears on the interaural axis at +-90 deg.
const HEAD_RADIUS: f64 = 0.0875;
const SPEED_OF_SOUND: f64 = 343.0;
const ALPHA_MIN: f64 = 0.1;
const THETA_MIN: f64 = 150.0 * PI / 180.0;

/// Where the binaural renderer hands over from delayed to time-aligned
/// loudspeakers. Across the max-rE lobe of order 3 (about +-30 deg) the ear
/// delays spread by about +-0.13 ms, which stays coherent only up to about
/// 1 kHz; interaural time differences of the fine structure matter below
/// about 1.5 kHz.
const CROSSOVER: f64 = 1000.0;

/// Arrival time at an ear, relative to the head centre, of a plane wave at
/// angle theta from that ear's axis: Woodworth's ray model as Brown & Duda
/// 1998 write it, -(a/c) cos(theta) on the lit side and (a/c)(theta - pi/2)
/// round the head. The difference between the ears is Woodworth's
/// (a/c)(theta + sin theta).
pub fn ear_delay(theta: f64) -> f64 {
    let k = HEAD_RADIUS / SPEED_OF_SOUND;
    if theta < PI / 2.0 { -k * theta.cos() } else { k * (theta - PI / 2.0) }
}

/// Zero position alpha(theta) of the head-shadow filter H(w, theta) =
/// (1 + j alpha w / (2 w0)) / (1 + j w / (2 w0)), w0 = c / a: alpha =
/// (1 + alpha_min/2) + (1 - alpha_min/2) cos(pi theta / theta_min) (Brown &
/// Duda 1998, head-shadow model). DC gain 1, high-frequency gain alpha.
fn shadow(theta: f64) -> f64 {
    (1.0 + ALPHA_MIN / 2.0) + (1.0 - ALPHA_MIN / 2.0) * (PI * theta / THETA_MIN).cos()
}

/// Cubic Lagrange fractional delay (Laakso, Valimaki, Karjalainen & Laine
/// 1996, "Splitting the unit delay", IEEE Signal Processing Magazine 13(1),
/// Lagrange interpolation h(k) = prod_{m != k} (d - m)/(k - m)), used with
/// the delay between its middle taps where its response is flattest.
/// Returns the first tap and the four taps; `delay` must be 1 or more.
fn lagrange(delay: f64) -> (usize, [f64; 4]) {
    let base = delay.floor() as usize - 1;
    let d = delay - base as f64;
    let mut h = [1.0; 4];
    for (k, hk) in h.iter_mut().enumerate() {
        for m in (0..4).filter(|&m| m != k) {
            *hk *= (d - m as f64) / (k as f64 - m as f64);
        }
    }
    (base, h)
}

/// Second-order Butterworth low and high pass, [b0, b1, b2, a1, a2], from
/// H(s) = 1/(s^2 + sqrt(2) s + 1) and s^2/(...) by the bilinear transform with
/// the cutoff prewarped, k = tan(pi fc / fs). Each one twice makes the
/// Linkwitz-Riley pair (Linkwitz 1976, "Active crossover networks for
/// noncoincident drivers", JAES 24(1)), whose bands stay in phase.
fn butterworth(fc: f64, fs: f64) -> ([f64; 5], [f64; 5]) {
    let k = (PI * fc / fs).tan();
    let n = 1.0 + 2f64.sqrt() * k + k * k;
    let (a1, a2) = (2.0 * (k * k - 1.0) / n, (1.0 - 2f64.sqrt() * k + k * k) / n);
    ([k * k / n, 2.0 * k * k / n, k * k / n, a1, a2], [1.0 / n, -2.0 / n, 1.0 / n, a1, a2])
}

fn biquad(c: &[f64; 5], s: &mut [f64; 2], x: f64) -> f64 {
    let y = c[0] * x + s[0];
    s[0] = c[1] * x - c[3] * y + s[1];
    s[1] = c[2] * x - c[4] * y;
    y
}

/// Headphone rendering of an AmbiX field. The field is turned against the
/// head and decoded onto the 362 virtual loudspeakers of
/// `Layout::headphones`; each loudspeaker reaches each ear through
/// Woodworth's delay and the head-shadow filter, made digital by the bilinear
/// transform prewarped at its pole (Oppenheim & Schafer, "Discrete-Time
/// Signal Processing", section on the bilinear transformation).
///
/// Summed over the many loudspeakers of an order-limited lobe, the delays
/// cancel each other above about 1 kHz (a source ahead loses 25 dB at 4 kHz
/// at order 3). As in the time alignment of Zaunschirm, Schoerkhuber &
/// Hoeldrich 2018 ("Binaural rendering of Ambisonic signals by head-related
/// impulse response time alignment and a diffuseness constraint", JASA
/// 143(6)), the loudspeakers therefore reach the ears through their own
/// delays below `CROSSOVER` and all at the head-centre time above it, keeping
/// the shadow filters (the level differences) in both bands.
///
/// All shadow filters share the pole s = -2c/a, so delays and filter zeros
/// fold, per channel and ear, into one short FIR per band and one shared
/// pole: the same sum as rendering each loudspeaker, done once.
#[derive(Clone)]
pub struct Binaural {
    order: usize,
    taps: usize,
    /// Low band: [ear][channel][tap], each loudspeaker at its own delay.
    fir: Vec<f64>,
    /// High band: [ear][channel][4 + 1], all at the head-centre time.
    aligned: Vec<f64>,
    at: usize,
    low: [f64; 5],
    high: [f64; 5],
    /// Biquad states per ear: low, low, high, high.
    bands: [[[f64; 2]; 4]; 2],
    pole: f64,
    last: [f64; 2],
    /// Turned channels, newest first, written twice so a window never wraps.
    hist: Vec<f64>,
    pos: usize,
    rot: Rotator,
    now: Vec<f64>,
    next: Vec<f64>,
    moving: bool,
    started: bool,
    frame: Vec<f64>,
}

impl Binaural {
    pub fn new(order: usize, sample_rate: f64) -> Binaural {
        assert!((1..=MAX_ORDER).contains(&order));
        let c = channels(order);
        let layout = Layout::headphones();
        let mut dec = decoder(order, &layout);
        // Unit sum over the loudspeakers, so every direction keeps DC gain 1
        // at both ears, like a single source through the head model.
        let sum: f64 = (0..layout.len()).map(|s| dec[s * c]).sum();
        dec.iter_mut().for_each(|v| *v /= sum);
        let q = 1.0 / (SPEED_OF_SOUND / HEAD_RADIUS / sample_rate).tan();
        // a/c makes every delay positive, and one more sample keeps the
        // Lagrange kernel centred.
        let lead = HEAD_RADIUS / SPEED_OF_SOUND * sample_rate + 1.0;
        let taps = (ear_delay(PI) * sample_rate + lead).floor() as usize + 5;
        let (at, centre) = lagrange(lead);
        let (mut fir, mut aligned) = (vec![0.0; 2 * c * taps], vec![0.0; 2 * c * 5]);
        for (s, &(az, el)) in layout.directions.iter().enumerate() {
            let u = unit(az, el);
            for ear in 0..2 {
                let theta = (if ear == 0 { u[1] } else { -u[1] }).clamp(-1.0, 1.0).acos();
                let alpha = shadow(theta);
                let (b0, b1) = ((1.0 + alpha * q) / (1.0 + q), (1.0 - alpha * q) / (1.0 + q));
                let (base, h) = lagrange(ear_delay(theta) * sample_rate + lead);
                for j in 0..c {
                    let g = dec[s * c + j];
                    let f = &mut fir[(ear * c + j) * taps..(ear * c + j + 1) * taps];
                    let a = &mut aligned[(ear * c + j) * 5..(ear * c + j + 1) * 5];
                    for k in 0..4 {
                        f[base + k] += g * b0 * h[k];
                        f[base + k + 1] += g * b1 * h[k];
                        a[k] += g * b0 * centre[k];
                        a[k + 1] += g * b1 * centre[k];
                    }
                }
            }
        }
        let (low, high) = butterworth(CROSSOVER, sample_rate);
        let mut now = vec![0.0; c * c];
        (0..c).for_each(|i| now[i * c + i] = 1.0);
        Binaural {
            order,
            taps,
            fir,
            aligned,
            at,
            low,
            high,
            bands: [[[0.0; 2]; 4]; 2],
            pole: (1.0 - q) / (1.0 + q),
            last: [0.0; 2],
            hist: vec![0.0; c * 2 * taps],
            pos: 0,
            rot: Rotator::new(order),
            next: now.clone(),
            now,
            moving: false,
            started: false,
            frame: vec![0.0; 2 * c],
        }
    }

    pub fn order(&self) -> usize {
        self.order
    }

    /// Where the listener's head points. A source fixed in the room is heard
    /// from R^-1 d, so the field is turned the other way. The change is spread
    /// over the next block; before the first block it applies at once.
    pub fn set_head(&mut self, yaw: f64, pitch: f64, roll: f64) {
        let r = turn(yaw, pitch, roll);
        let back = [0, 1, 2].map(|i| [r[0][i], r[1][i], r[2][i]]);
        self.rot.matrix(&back, &mut self.next);
        if self.started {
            self.moving = true;
        } else {
            self.now.copy_from_slice(&self.next);
        }
    }

    /// What reaches an ear in the two bands, put together.
    fn ear(&mut self, ear: usize, lo: f64, hi: f64) -> f32 {
        let b = &mut self.bands[ear];
        let lo = biquad(&self.low, &mut b[0], lo);
        let lo = biquad(&self.low, &mut b[1], lo);
        let hi = biquad(&self.high, &mut b[2], hi);
        let hi = biquad(&self.high, &mut b[3], hi);
        let y = lo + hi - self.pole * self.last[ear];
        self.last[ear] = y;
        y as f32
    }

    /// Clears the sound held in the delays and filters.
    pub fn reset(&mut self) {
        self.hist.fill(0.0);
        self.bands = [[[0.0; 2]; 4]; 2];
        self.last = [0.0; 2];
    }

    /// Renders `(order+1)^2` AmbiX channels to the two ears. All slices have
    /// the block's length.
    pub fn process(&mut self, input: &[&[f32]], left: &mut [f32], right: &mut [f32]) {
        let (c, taps, len) = (channels(self.order), self.taps, left.len());
        assert!(input.len() == c && right.len() == len && input.iter().all(|x| x.len() == len));
        self.started = true;
        for n in 0..len {
            let t = (n + 1) as f64 / len as f64;
            let (x, turned) = self.frame.split_at_mut(c);
            for (i, xi) in x.iter_mut().enumerate() {
                *xi = input[i][n] as f64;
            }
            // Rotations keep the degree, so only the diagonal blocks count.
            for i in 0..c {
                let l = degree(i);
                let (a, b) = (l * l, (l + 1) * (l + 1));
                let row = |m: &[f64]| m[i * c + a..i * c + b].iter().zip(&x[a..b]).map(|(p, q)| p * q).sum::<f64>();
                let v = row(&self.now);
                turned[i] = if self.moving { v + t * (row(&self.next) - v) } else { v };
            }
            self.pos = if self.pos == 0 { taps - 1 } else { self.pos - 1 };
            for (j, v) in turned.iter().enumerate() {
                self.hist[j * 2 * taps + self.pos] = *v;
                self.hist[j * 2 * taps + self.pos + taps] = *v;
            }
            for ear in 0..2 {
                let (mut lo, mut hi) = (0.0, 0.0);
                for j in 0..c {
                    let h = &self.hist[j * 2 * taps + self.pos..][..taps];
                    let f = &self.fir[(ear * c + j) * taps..][..taps];
                    lo += h.iter().zip(f).map(|(p, q)| p * q).sum::<f64>();
                    let a = &self.aligned[(ear * c + j) * 5..][..5];
                    hi += h[self.at..self.at + 5].iter().zip(a).map(|(p, q)| p * q).sum::<f64>();
                }
                let y = self.ear(ear, lo, hi);
                if ear == 0 { left[n] = y } else { right[n] = y }
            }
        }
        if self.moving {
            self.now.copy_from_slice(&self.next);
            self.moving = false;
        }
    }
}

/// Harmonics of one source for each channel of a sound that has two.
pub type Encoded = [[f64; 16]; 2];

/// Headphone rendering of a sound of two channels whose places are known: what `Binaural` makes of the field that they are, for what a source costs
/// (every channel of the field has the same sound here, so that its FIRs are one). Its places are already turned against the head.
#[derive(Clone)]
pub struct Near {
    b: Binaural,
    /// Of `now` and `next`: [channel][ear][taps], and the same of the high band.
    fir: [Vec<f64>; 2],
    high: [Vec<f64>; 2],
    places: Encoded,
}
impl Near {
    /// `b`: a renderer of the order of the harmonics that it will get.
    pub fn new(b: Binaural) -> Near {
        let (f, h) = (vec![0.0; 4 * b.taps], vec![0.0; 4 * 5]);
        Near { b, fir: [f.clone(), f], high: [h.clone(), h], places: [[f64::NAN; 16]; 2] }
    }
    /// Clears the sound held in the delays and filters, and forgets where it was.
    pub fn reset(&mut self) {
        self.b.reset();
        self.places = [[f64::NAN; 16]; 2];
    }
    /// The two ears of one block, from where it was to these places (the first block is there at once).
    pub fn process(&mut self, at: &Encoded, x: [&[f32]; 2], left: &mut [f32], right: &mut [f32]) {
        let (taps, len) = (self.b.taps, left.len());
        let b = &mut self.b;
        let first = self.places[0][0].is_nan();
        let moving = *at != self.places;
        if moving {
            let c = channels(b.order);
            for (ch, y) in at.iter().enumerate() {
                for ear in 0..2 {
                    let k = 2 * ch + ear;
                    let sum = |from: &[f64], n: usize, t: usize| (0..c).map(|j| y[j] * from[(ear * c + j) * n + t]).sum::<f64>();
                    (0..taps).for_each(|t| self.fir[1][k * taps + t] = sum(&b.fir, taps, t));
                    (0..5).for_each(|t| self.high[1][k * 5 + t] = sum(&b.aligned, 5, t));
                }
            }
            self.places = *at;
            if first {
                let [a, z] = &mut self.fir;
                a.copy_from_slice(z);
                let [a, z] = &mut self.high;
                a.copy_from_slice(z);
            }
        }
        for n in 0..len {
            let t = n as f64 / len as f64;
            b.pos = if b.pos == 0 { taps - 1 } else { b.pos - 1 };
            for (j, x) in x.iter().enumerate() {
                b.hist[j * 2 * taps + b.pos] = x[n] as f64;
                b.hist[j * 2 * taps + b.pos + taps] = x[n] as f64;
            }
            for ear in 0..2 {
                let of = |fir: &[f64], high: &[f64]| {
                    let (mut lo, mut hi) = (0.0, 0.0);
                    for j in 0..2 {
                        let (h, k) = (&b.hist[j * 2 * taps + b.pos..][..taps], 2 * j + ear);
                        lo += h.iter().zip(&fir[k * taps..][..taps]).map(|(p, q)| p * q).sum::<f64>();
                        hi += h[b.at..b.at + 5].iter().zip(&high[k * 5..][..5]).map(|(p, q)| p * q).sum::<f64>();
                    }
                    (lo, hi)
                };
                let (mut lo, mut hi) = of(&self.fir[0], &self.high[0]);
                if moving && !first {
                    let (l, h) = of(&self.fir[1], &self.high[1]);
                    (lo, hi) = (lo + t * (l - lo), hi + t * (h - hi));
                }
                let y = b.ear(ear, lo, hi);
                if ear == 0 { left[n] = y } else { right[n] = y }
            }
        }
        if moving {
            let [a, z] = &mut self.fir;
            a.copy_from_slice(z);
            let [a, z] = &mut self.high;
            a.copy_from_slice(z);
        }
    }
}
