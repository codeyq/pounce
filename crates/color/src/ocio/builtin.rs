//! The built-in transforms of OpenColorIO, by their names.
//!
//! Source of the names, of what each is made of and of every constant: OpenColorIO 2.5.0 (BSD-3-Clause, Copyright Contributors to the OpenColorIO Project),
//! src/OpenColorIO/transforms/builtins; the numbers they are held to: tests/ocio.rs. Curves that are tables there are the formulas of those tables here, in
//! the range of the tables.
use super::ops::*;
use crate::aces2::Aces2;
use crate::clf::Curve;
use crate::matrix::*;
use crate::space::Gamut;
use pn_base::*;

type Prim = [Xy; 4];
const AP0: Prim = [(0.7347, 0.2653), (0.0, 1.0), (0.0001, -0.0770), D60];
const AP1: Prim = [(0.713, 0.293), (0.165, 0.830), (0.128, 0.044), D60];
const REC709: Prim = [(0.64, 0.33), (0.30, 0.60), (0.15, 0.06), D65];
const REC709_D60: Prim = [REC709[0], REC709[1], REC709[2], D60];
const REC2020: Prim = [(0.708, 0.292), (0.170, 0.797), (0.131, 0.046), D65];
const REC2020_D60: Prim = [REC2020[0], REC2020[1], REC2020[2], D60];
const P3_D65: Prim = [(0.680, 0.320), (0.265, 0.690), (0.150, 0.060), D65];
const P3_D60: Prim = [P3_D65[0], P3_D65[1], P3_D65[2], D60];
const P3_DCI: Prim = [P3_D65[0], P3_D65[1], P3_D65[2], DCI];
const XYZ_D65: V = [0.95045592705167, 1.0, 1.08905775075988];
const XYZ_D60: V = [0.95264607456985, 1.0, 1.00882518435159];
const XYZ_DCI: V = [0.89458689458689, 1.0, 0.95441595441595];
const BRADFORD: Mat3 = Mat3([0.8951, 0.2664, -0.1614, -0.7502, 1.7135, 0.0367, 0.0389, -0.0685, 1.0296]);
const CAT02: Mat3 = Mat3([0.7328, 0.4296, -0.1624, -0.7036, 1.6975, 0.0061, 0.0030, 0.0136, 0.9834]);
fn xyz(p: &Prim) -> Mat3 {
    rgb_to_xyz(p[0], p[1], p[2], p[3])
}
fn adapt(from: V, to: V, cones: &Mat3) -> Mat3 {
    let (a, b) = (cones.apply(from), cones.apply(to));
    cones.inverse().mul(&Mat3::diag(b[0] / a[0], b[1] / a[1], b[2] / a[2])).mul(cones)
}
pub(super) fn matrix(m: Mat3) -> Op {
    Op::Matrix(std::array::from_fn(|r| [m.0[r * 3], m.0[r * 3 + 1], m.0[r * 3 + 2], 0.0]))
}
/// `cones` None: the white is not adapted.
fn between(a: &Prim, b: &Prim, cones: Option<&Mat3>) -> Op {
    let m = match cones.filter(|_| a[3] != b[3]) {
        Some(c) => xyz(b).inverse().mul(&adapt(white_xyz(a[3]), white_xyz(b[3]), c)).mul(&xyz(a)),
        None => xyz(b).inverse().mul(&xyz(a)),
    };
    matrix(m)
}
fn to_xyz(p: &Prim, adapted: bool) -> Op {
    matrix(if adapted { adapt(white_xyz(p[3]), XYZ_D65, &BRADFORD).mul(&xyz(p)) } else { xyz(p) })
}
fn from_xyz(p: &Prim, adapted: bool) -> Op {
    matrix(if adapted { xyz(p).inverse().mul(&adapt(XYZ_D65, white_xyz(p[3]), &BRADFORD)) } else { xyz(p).inverse() })
}
fn rows(m: [f64; 9]) -> Op {
    matrix(Mat3(m))
}
fn scale(k: f64, o: f64) -> Op {
    Op::Matrix([[k, 0.0, 0.0, o], [0.0, k, 0.0, o], [0.0, 0.0, k, o]])
}
fn range(min: Option<f64>, max: Option<f64>) -> Op {
    Op::Range { scale: 1.0, offset: 0.0, min, max }
}
fn curve(c: Curve) -> Op {
    Op::Curve([c; 3])
}
fn fixed(what: Fixed) -> Op {
    Op::Fixed { what, back: false }
}
/// A logarithm of a camera, from its code to light: base, log slope and offset, lin slope and offset, the break and the slope below it (None: that of the
/// curve there).
fn camera(base: f64, log: [f64; 2], lin: [f64; 2], at: Option<f64>, slope: Option<f64>) -> Op {
    let brk = at.map(|b| (b, slope.unwrap_or(log[0] * lin[0] / ((lin[0] * b + lin[1]) * base.ln()))));
    curve(Curve::Log { lin, log, base, brk, forward: false })
}
fn gamma(g: f64, mirror: bool) -> Op {
    curve(Curve::Pow(1.0 / g, mirror as u8, true))
}
fn srgb(mirror: bool) -> Op {
    curve(Curve::Mon(2.4, 0.055, false, mirror))
}
fn pq(back: bool) -> Op {
    Op::Fixed { what: Fixed::Pq, back }
}
/// HLG scaled so that middle grey has 0.42 (E_MAX 3).
fn hlg(back: bool) -> Op {
    const A: f64 = 0.17883277;
    let b = (1.0 - 4.0 * A) * 0.25;
    let c = (12.0f64 / 3.0).ln() * A + 0.5 - A * (4.0 * A).ln();
    Op::Fixed { what: Fixed::GammaLog([0.0, 0.25, 0.5, 1.0, 0.0, std::f64::consts::E, A, c, 1.0, -b]), back }
}
fn spline(points: &[[f64; 2]], slopes: &[f64]) -> Result<Op> {
    Ok(Op::Spline { curves: [Spline::default(), Spline::default(), Spline::default(), Spline::new(points, slopes)?], back: false })
}
fn log10(forward: bool) -> Op {
    curve(Curve::Plain(10.0, forward))
}
/// Sweeteners of the RRT of ACES 1.
fn preamble() -> Vec<Op> {
    vec![
        fixed(Fixed::Glow { gain: 0.05, mid: 0.08 }),
        fixed(Fixed::RedMod { width: 1.6976527263135504, less: 0.18, hue: false }),
        range(Some(0.0), None),
        between(&AP0, &AP1, None),
        range(Some(0.0), None),
        rows([0.970889148671, 0.026963270632, 0.002147580696, 0.010889148671, 0.986963270632, 0.002147580696, 0.010889148671, 0.026963270632, 0.962147580696]),
    ]
}
fn sdr_curve() -> Result<Vec<Op>> {
    const BLACK: f64 = 0.02;
    let k = 1.0 / (48.0 - BLACK);
    Ok(vec![
        log10(true),
        spline(
            &[[-5.26017743, -4.0], [-3.75502745, -3.57868829], [-2.24987747, -1.82131329], [-0.74472749, 0.68124124], [1.06145248, 2.87457742], [2.86763245, 3.83406206], [4.67381243, 4.0]],
            &[0.0, 0.55982688, 1.77532247, 1.55, 0.8787017, 0.18374463, 0.0],
        )?,
        spline(
            &[
                [-2.54062362, -1.69897],
                [-2.08035721, -1.588435],
                [-1.6200908, -1.3535],
                [-1.15982439, -1.04695],
                [-0.69955799, -0.6564],
                [-0.23929158, -0.22141],
                [0.22097483, 0.22814402],
                [0.68124124, 0.68124124],
                [1.01284632, 0.99142189],
                [1.3444514, 1.258],
                [1.67605648, 1.44995],
                [2.00766156, 1.5591],
                [2.33926665, 1.6226],
                [2.67087173, 1.66065457],
                [3.00247681, 1.68124124],
            ],
            &[0.0, 0.4803088, 0.5405565, 0.79149813, 0.9055625, 0.98460368, 0.96884766, 1.0, 0.87078346, 0.73702127, 0.42068113, 0.23763206, 0.14535362, 0.08416378, 0.04],
        )?,
        log10(false),
        scale(k, -BLACK * k),
    ])
}
fn hdr_curve(peak: f64) -> Result<Vec<Op>> {
    let (p, s): (&[[f64; 2]], &[f64]) = match peak as u32 {
        1000 => (&[[-5.60050155, -4.0], [-4.09535157, -3.57868829], [-2.59020159, -1.82131329], [-1.08505161, 0.68124124], [0.22347059, 2.22673503], [1.53199279, 2.87906206], [2.840515, 3.0]], &[0.0, 0.55982688, 1.77532247, 1.55, 0.81219728, 0.1848466, 0.0]),
        2000 => (&[[-5.59738488, -4.0], [-4.0922349, -3.57868829], [-2.58708492, -1.82131329], [-1.08193494, 0.68124124], [0.37639718, 2.42130131], [1.8347293, 3.16609199], [3.29306142, 3.30103]], &[0.0, 0.55982688, 1.77532247, 1.55, 0.83637009, 0.18505799, 0.0]),
        4000 => (&[[-5.59503319, -4.0], [-4.08988322, -3.57868829], [-2.58473324, -1.82131329], [-1.07958326, 0.68124124], [0.52855878, 2.61625839], [2.13670081, 3.45351273], [3.74484285, 3.60205999]], &[0.0, 0.55982688, 1.77532247, 1.55, 0.85652519, 0.18474395, 0.0]),
        _ => (&[[-5.37852506, -4.0], [-3.87337508, -3.57868829], [-2.3682251, -1.82131329], [-0.86307513, 0.68124124], [-0.0355771, 1.60464482], [0.79192092, 1.96008059], [1.61941895, 2.03342376]], &[0.0, 0.55982688, 1.77532247, 1.55, 0.68179646, 0.17726487, 0.0]),
    };
    let k = 1.0 / (peak - 0.0001);
    Ok(vec![log10(true), spline(p, s)?, log10(false), scale(k, -0.0001 * k)])
}
fn dim() -> Vec<Op> {
    let luma = [0.27222871678091454, 0.67408176581114831, 0.053689517407937051];
    vec![
        fixed(Fixed::Surround { gamma: 0.9811, luma, least: 1e-10 }),
        rows([0.949056010175, 0.047185723607, 0.003758266219, 0.019056010175, 0.977185723607, 0.003758266219, 0.019056010175, 0.047185723607, 0.933758266219]),
    ]
}
fn clamped(p: &Prim, hdr: bool) -> Vec<Op> {
    let mut v = vec![between(&AP1, p, (!hdr).then_some(&BRADFORD)), range(Some(0.0), Some(1.0)), matrix(xyz(p))];
    if hdr {
        v.push(matrix(adapt(XYZ_D60, XYZ_D65, &BRADFORD)))
    }
    v
}
fn gamut_of(p: &Prim) -> Result<Gamut> {
    Ok(match p {
        _ if *p == REC709 => Gamut::Rec709,
        _ if *p == P3_D65 => Gamut::P3D65,
        _ if *p == REC2020 => Gamut::Rec2020,
        _ if *p == REC709_D60 => Gamut::Rec709D60,
        _ if *p == P3_D60 => Gamut::P3D60,
        _ if *p == REC2020_D60 => Gamut::Rec2020D60,
        _ => bail!("ACES 2.0 is made for Rec.709, P3 and Rec.2020, not for these primaries"),
    })
}
/// The output transform of ACES 2.0 as a fixed function: from AP0 to the limiting primaries.
pub(super) fn aces2(peak: f64, p: &[f64]) -> Result<Vec<Op>> {
    let near = |q: &Prim| q.iter().flat_map(|x| [x.0, x.1]).zip(p).all(|(a, b)| (a - b).abs() < 1e-6);
    let q = [REC709, P3_D65, REC2020, REC709_D60, P3_D60, REC2020_D60].into_iter().find(|q| p.len() == 8 && near(q)).context("ACES 2.0 is made for Rec.709, P3 and Rec.2020, not for these primaries")?;
    ensure!((50.0..=20000.0).contains(&peak), "a peak of {peak} nits is not possible");
    Ok(vec![between(&AP0, &AP1, None), Op::Aces2 { model: Aces2::of(peak, gamut_of(&q)?), back: false }])
}
/// `limit`: what the colours stay in, `code`: of which white the display is.
fn aces2_output(peak: f64, limit: &Prim, code: &Prim, linear: f64, white: bool) -> Result<Vec<Op>> {
    let mut v = vec![between(&AP0, &AP1, None), Op::Aces2 { model: Aces2::of(peak, gamut_of(limit)?), back: false }, range(Some(0.0), Some(peak / 100.0))];
    if white {
        // (XYZ itself is no triangle of chromaticities)
        let of = if code[0].1 == 0.0 { Mat3::ID } else { xyz(code).inverse() };
        let w = of.mul(&xyz(limit)).apply([1.0; 3]);
        v.push(scale(1.0 / w[0].max(w[1]).max(w[2]), 0.0))
    }
    if linear != 1.0 {
        v.push(scale(linear, 0.0))
    }
    v.push(matrix(xyz(limit)));
    Ok(v)
}
fn adx() -> Vec<Op> {
    // Density to relative log exposure is a table in the CTL of ACES (Academy S-2008-002): what lies between its points is a line
    const P: [[f64; 2]; 11] = [
        [-0.19, -6.0],
        [0.01, -2.721718645],
        [0.028, -2.521718645],
        [0.054, -2.321718645],
        [0.095, -2.121718645],
        [0.145, -1.921718645],
        [0.22, -1.721718645],
        [0.3, -1.521718645],
        [0.4, -1.321718645],
        [0.5, -1.121718645],
        [0.6, -0.926545676714876],
    ];
    let at = |x: f64| -> f64 {
        if x < P[0][0] {
            return (P[0][1] - (P[1][1] - P[0][1]) / (P[1][0] - P[0][0]) * (P[0][0] - x)).max(-10.0);
        }
        if x > P[10][0] {
            let reference = (7120.0 - 1520.0) / 8000.0 * (100.0 / 55.0) - 0.18f64.log10();
            return ((100.0 / 55.0) * x - reference).min(4.8162678);
        }
        let i = P.partition_point(|p| p[0] <= x).clamp(1, 10);
        let ([a, ya], [b, yb]) = (P[i - 1], P[i]);
        ya + (yb - ya) * (x - a) / (b - a)
    };
    let table: Vec<[f32; 3]> = (0..=u16::MAX).map(|h| {
        let x = crate::clf::unhalf(h);
        [if h & 0x7c00 == 0x7c00 { 0.0 } else { at(x) as f32 }; 3]
    }).collect();
    vec![
        rows([0.75573, 0.22197, 0.0223, 0.05901, 0.96928, -0.02829, 0.16134, 0.07406, 0.7646]),
        Op::Lut1 { rows: std::sync::Arc::new(table), from: [0.0; 3], to: [1.0; 3], half: true, back: false },
        log10(false),
        rows([0.72286, 0.1263, 0.15084, 0.11923, 0.76418, 0.11659, 0.01427, 0.08213, 0.90359]),
    ]
}
fn clog2() -> Vec<Op> {
    let k = 87.099375 / 0.9;
    vec![range(Some(0.0), Some(1.0)), Op::Fixed { what: Fixed::DoubleLog([10.0, 0.0, 0.0, -0.24136077, 0.092864125, -k, 1.0, 0.24136077, 0.092864125, k, 1.0, 1.0, 0.0]), back: true }]
}
fn clog3() -> Vec<Op> {
    let k = 14.98325 / 0.9;
    vec![range(Some(0.0), Some(1.0)), Op::Fixed { what: Fixed::DoubleLog([10.0, -0.014 * 0.9, 0.014 * 0.9, -0.36726845, 0.12783901, -k, 1.0, 0.36726845, 0.12240537, k, 1.0, 1.9754798 / 0.9, 0.12512219]), back: true }]
}
fn apple() -> Vec<Op> {
    const R0: f64 = -0.05641088;
    vec![range(Some(0.0), None), Op::Fixed { what: Fixed::GammaLog([R0, 0.01, 2.0, 47.28711236, -R0, 2.0, 0.08550479, 0.69336945, 1.0, 0.00964052]), back: true }]
}
fn slog3() -> Op {
    camera(10.0, [261.5 / 1023.0, 420.0 / 1023.0], [1.0 / 0.19, 0.01 / 0.19], Some(0.01125), Some(((171.2102946929 - 95.0) / 0.01125) / 1023.0))
}
fn acescct() -> Op {
    camera(2.0, [1.0 / 17.52, 9.72 / 17.52], [1.0, 0.0], Some(0.0078125), None)
}
/// A built-in transform by its name.
pub(super) fn builtin(style: &str) -> Result<Vec<Op>> {
    const CGAMUT: Prim = [(0.74, 0.27), (0.17, 1.14), (0.08, -0.1), D65];
    const AWG3: Prim = [(0.684, 0.313), (0.221, 0.848), (0.0861, -0.102), D65];
    const AWG4: Prim = [(0.7347, 0.2653), (0.1424, 0.8576), (0.0991, -0.0308), D65];
    const VGAMUT: Prim = [(0.73, 0.28), (0.165, 0.84), (0.1, -0.03), D65];
    const RWG: Prim = [(0.780308, 0.304253), (0.121595, 1.493994), (0.095612, -0.084589), D65];
    const SG3: Prim = [(0.73, 0.28), (0.14, 0.855), (0.1, -0.05), D65];
    const SG3C: Prim = [(0.766, 0.275), (0.225, 0.8), (0.089, -0.087), D65];
    let join = |v: &[Vec<Op>]| -> Vec<Op> { v.concat() };
    let after = |mut v: Vec<Op>, o: Op| -> Vec<Op> {
        v.push(o);
        v
    };
    let logc4 = || camera(2.0, [0.0647954196341293, -0.295908392682586], [2231.82630906769, 64.0], Some(-0.0180569961199113), None);
    let logc3 = || {
        let lin = [1.0 / (0.18 * 0.005 * (800.0 / 400.0) / 0.01), 0.0522722750];
        camera(10.0, [0.2471896383, 0.3855369987], lin, Some((1.0 / 9.0 - lin[1]) / lin[0]), None)
    };
    let xyz1 = || to_xyz(&AP1, true);
    Ok(match style.to_ascii_uppercase().as_str() {
        "IDENTITY" => vec![],
        "UTILITY - ACES-AP0_TO_CIE-XYZ-D65_BFD" => vec![to_xyz(&AP0, true)],
        "UTILITY - ACES-AP1_TO_CIE-XYZ-D65_BFD" => vec![xyz1()],
        "UTILITY - ACES-AP1_TO_LINEAR-REC709_BFD" => vec![between(&AP1, &REC709, Some(&BRADFORD))],
        "CURVE - ACESCCT-LOG_TO_LINEAR" => vec![acescct()],
        "ACESCCT_TO_ACES2065-1" => vec![acescct(), between(&AP1, &AP0, None)],
        "ACESCC_TO_ACES2065-1" => vec![
            range(Some(-0.36), Some(1.5)),
            // (2^-16 + x / 2 below 2^-15)
            Op::Fixed { what: Fixed::DoubleLog([2.0, 2f64.powi(-15), 2f64.powi(-15), 1.0 / 17.52, 9.72 / 17.52, 0.5, 2f64.powi(-16), 1.0 / 17.52, 9.72 / 17.52, 1.0, 0.0, 1.0, 0.0]), back: true },
            between(&AP1, &AP0, None),
            range(Some(0.0), None),
        ],
        "ACESCG_TO_ACES2065-1" => vec![between(&AP1, &AP0, None)],
        "ACESPROXY10I_TO_ACES2065-1" => {
            let (a, b) = ((64.0 - 425.0) / 50.0 - 2.5, (940.0 - 425.0) / 50.0 - 2.5);
            let k = (b - a) / ((940.0 - 64.0) / 1023.0);
            vec![Op::Range { scale: k, offset: a - 64.0 / 1023.0 * k, min: Some(a), max: Some(b) }, curve(Curve::Plain(2.0, false)), between(&AP1, &AP0, None)]
        }
        "ADX10_TO_ACES2065-1" => join(&[vec![scale(1023.0 / 500.0, -95.0 / 500.0)], adx()]),
        "ADX16_TO_ACES2065-1" => join(&[vec![scale(65535.0 / 8000.0, -1520.0 / 8000.0)], adx()]),
        "ACES-LMT - BLUE_LIGHT_ARTIFACT_FIX" => vec![rows([0.9404372683, -0.0183068787, 0.0778696104, 0.0083786969, 0.8286599939, 0.1629613092, 0.0005471261, -0.0008833746, 1.0003362486])],
        "ACES-LMT - ACES 1.3 REFERENCE GAMUT COMPRESSION" => vec![
            between(&AP0, &AP1, None),
            fixed(Fixed::GamutComp { limit: [1.147, 1.264, 1.312], threshold: [0.815, 0.803, 0.880], power: 1.2 }),
            between(&AP1, &AP0, None),
        ],
        // cameras
        "ARRI_ALEXA-LOGC-EI800-AWG_TO_ACES2065-1" => vec![logc3(), between(&AWG3, &AP0, Some(&CAT02))],
        "ARRI_LOGC4_TO_ACES2065-1" => vec![logc4(), between(&AWG4, &AP0, Some(&CAT02))],
        "CANON_CLOG2-CGAMUT_TO_ACES2065-1" => after(clog2(), between(&CGAMUT, &AP0, Some(&CAT02))),
        "CURVE - CANON_CLOG2_TO_LINEAR" => clog2(),
        "CANON_CLOG3-CGAMUT_TO_ACES2065-1" => after(clog3(), between(&CGAMUT, &AP0, Some(&CAT02))),
        "CURVE - CANON_CLOG3_TO_LINEAR" => clog3(),
        "APPLE_LOG_TO_ACES2065-1" => after(apple(), between(&REC2020, &AP0, Some(&BRADFORD))),
        "CURVE - APPLE_LOG_TO_LINEAR" => apple(),
        "PANASONIC_VLOG-VGAMUT_TO_ACES2065-1" => vec![camera(10.0, [0.241514, 0.598206], [1.0, 0.00873], Some(0.01), None), between(&VGAMUT, &AP0, Some(&BRADFORD))],
        "RED_REDLOGFILM-RWG_TO_ACES2065-1" => {
            let (white, black, k) = (685.0 / 1023.0, 95.0 / 1023.0, 0.002 * 1023.0 / 0.6);
            let gain = 1.0 / (1.0 - 10f64.powf(k * (black - white)));
            vec![camera(10.0, [1.0 / k, white], [1.0 / gain, (gain - 1.0) / gain], None, None), between(&RWG, &AP0, Some(&BRADFORD))]
        }
        "RED_LOG3G10-RWG_TO_ACES2065-1" => vec![camera(10.0, [0.224282, 0.0], [155.975327, 0.01 * 155.975327 + 1.0], Some(-0.01), None), between(&RWG, &AP0, Some(&BRADFORD))],
        "SONY_SLOG3-SGAMUT3_TO_ACES2065-1" => vec![slog3(), between(&SG3, &AP0, Some(&CAT02))],
        "SONY_SLOG3-SGAMUT3.CINE_TO_ACES2065-1" => vec![slog3(), between(&SG3C, &AP0, Some(&CAT02))],
        "SONY_SLOG3-SGAMUT3-VENICE_TO_ACES2065-1" => vec![slog3(), rows([0.7933297411, 0.0890786256, 0.1175916333, 0.0155810585, 1.0327123069, -0.0482933654, -0.0188647478, 0.0127694121, 1.0060953358])],
        "SONY_SLOG3-SGAMUT3.CINE-VENICE_TO_ACES2065-1" => vec![slog3(), rows([0.6742570921, 0.2205717359, 0.1051711720, -0.0093136061, 1.1059588614, -0.0966452553, -0.0382090673, -0.0179383766, 1.0561474439])],
        // displays
        "DISPLAY - CIE-XYZ-D65_TO_REC.1886-REC.709" => vec![from_xyz(&REC709, false), gamma(2.4, false)],
        "DISPLAY - CIE-XYZ-D65_TO_REC.1886-REC.709 - MIRROR NEGS" => vec![from_xyz(&REC709, false), gamma(2.4, true)],
        "DISPLAY - CIE-XYZ-D65_TO_REC.1886-REC.2020" => vec![from_xyz(&REC2020, false), gamma(2.4, false)],
        "DISPLAY - CIE-XYZ-D65_TO_REC.1886-REC.2020 - MIRROR NEGS" => vec![from_xyz(&REC2020, false), gamma(2.4, true)],
        "DISPLAY - CIE-XYZ-D65_TO_G2.2-REC.709" => vec![from_xyz(&REC709, false), gamma(2.2, false)],
        "DISPLAY - CIE-XYZ-D65_TO_G2.2-REC.709 - MIRROR NEGS" => vec![from_xyz(&REC709, false), gamma(2.2, true)],
        "DISPLAY - CIE-XYZ-D65_TO_SRGB" => vec![from_xyz(&REC709, false), srgb(false)],
        "DISPLAY - CIE-XYZ-D65_TO_SRGB - MIRROR NEGS" => vec![from_xyz(&REC709, false), srgb(true)],
        "DISPLAY - CIE-XYZ-D65_TO_G2.6-P3-DCI-BFD" => vec![from_xyz(&P3_DCI, true), gamma(2.6, false)],
        "DISPLAY - CIE-XYZ-D65_TO_G2.6-P3-D65" => vec![from_xyz(&P3_D65, false), gamma(2.6, false)],
        "DISPLAY - CIE-XYZ-D65_TO_G2.6-P3-D65 - MIRROR NEGS" => vec![from_xyz(&P3_D65, false), gamma(2.6, true)],
        "DISPLAY - CIE-XYZ-D65_TO_G2.6-P3-D60-BFD" => vec![from_xyz(&P3_D60, true), gamma(2.6, false)],
        "DISPLAY - CIE-XYZ-D65_TO_DCDM-D65" => vec![scale(48.0 / 52.37, 0.0), gamma(2.6, false)],
        "DISPLAY - CIE-XYZ-D65_TO_DISPLAYP3" | "DISPLAY - CIE-XYZ-D65_TO_DISPLAYP3-HDR" => vec![from_xyz(&P3_D65, false), srgb(true)],
        "CURVE - ST-2084_TO_LINEAR" => vec![pq(true)],
        "CURVE - LINEAR_TO_ST-2084" => vec![pq(false)],
        "DISPLAY - CIE-XYZ-D65_TO_REC.2100-PQ" => vec![from_xyz(&REC2020, false), pq(false)],
        "DISPLAY - CIE-XYZ-D65_TO_ST2084-P3-D65" => vec![from_xyz(&P3_D65, false), pq(false)],
        "DISPLAY - CIE-XYZ-D65_TO_ST2084-DCDM-D65" => vec![pq(false)],
        "CURVE - HLG-OETF-INVERSE" => vec![hlg(true)],
        "CURVE - HLG-OETF" => vec![hlg(false)],
        "DISPLAY - CIE-XYZ-D65_TO_REC.2100-HLG-1000NIT" => {
            let g = 1.2f64;
            vec![
                from_xyz(&REC2020, false),
                scale(100.0, 0.0),
                scale(3f64.powf(g) / 1000.0, 0.0),
                fixed(Fixed::Surround { gamma: 1.0 / g, luma: [0.2627, 0.678, 0.0593], least: 1e-4 }),
                hlg(false),
            ]
        }
        x => return output(x, style),
    })
}
/// The output transforms.
fn output(x: &str, style: &str) -> Result<Vec<Op>> {
    let unknown = || format!("the built-in transform '{style}' is not known here");
    let of = x.strip_prefix("ACES-OUTPUT - ACES2065-1_TO_CIE-XYZ-D65 - ").with_context(unknown)?;
    if let Some(name) = of.strip_suffix("_2.0") {
        // "HDR-1000NIT-REC2020", "SDR-100NIT-REC709-D60-IN-P3-D65"
        let (range_, rest) = name.split_once('-').with_context(unknown)?;
        let (nits, rest) = rest.split_once("NIT-").with_context(unknown)?;
        let nits: f64 = nits.parse().ok().filter(|n| (50.0..=20000.0).contains(n)).with_context(unknown)?;
        ensure!(matches!(range_, "SDR" | "HDR"), unknown());
        let (limit, code) = rest.split_once("-IN-").unwrap_or((rest, rest));
        let p = |s: &str| match s {
            "REC709" | "REC709-D65" => Some(REC709),
            "REC709-D60" => Some(REC709_D60),
            "REC2020" | "REC2020-D65" => Some(REC2020),
            "REC2020-D60" => Some(REC2020_D60),
            "P3-D65" => Some(P3_D65),
            "P3-D60" => Some(P3_D60),
            "P3-DCI" => Some(P3_DCI),
            "XYZ-E" => Some([(1.0, 0.0), (0.0, 1.0), (0.0, 0.0), (1.0 / 3.0, 1.0 / 3.0)]),
            _ => None,
        };
        let (limit, code) = (p(limit).with_context(unknown)?, p(code).with_context(unknown)?);
        // in cinema 100 of the transform are 48 nits
        let cinema = matches!(nits as u32, 108 | 300);
        let (peak, linear) = if cinema { (nits * 100.0 / 48.0, 0.48) } else { (nits, 1.0) };
        // (for SDR in XYZ the white is left as it is)
        let white = limit[3] != code[3] && !(range_ == "SDR" && code[0].1 == 0.0);
        return aces2_output(peak, &limit, &code, linear, white);
    }
    let sdr = |more: Vec<Op>| -> Result<Vec<Op>> { Ok([preamble(), sdr_curve()?, more].concat()) };
    let hdr = |peak: f64, p: &Prim| -> Result<Vec<Op>> { Ok([preamble(), hdr_curve(peak)?, clamped(p, true), vec![scale(peak * 0.01, 0.0)]].concat()) };
    let sim = |cap: f64, k: f64, roll: Option<f64>| -> Vec<Op> {
        let mut v: Vec<Op> = roll.map(|w| fixed(Fixed::Roll(w))).into_iter().collect();
        v.extend([range(None, Some(cap)), scale(k, 0.0)]);
        v
    };
    let dci = || matrix(adapt(XYZ_DCI, XYZ_D65, &BRADFORD));
    match of {
        "SDR-CINEMA_1.0" => sdr(vec![to_xyz(&AP1, true)]),
        "SDR-VIDEO_1.0" => sdr([dim(), vec![to_xyz(&AP1, true)]].concat()),
        "SDR-CINEMA-REC709LIM_1.1" => sdr(clamped(&REC709, false)),
        "SDR-VIDEO-REC709LIM_1.1" => sdr([dim(), clamped(&REC709, false)].concat()),
        "SDR-VIDEO-P3LIM_1.1" => sdr([dim(), clamped(&P3_D65, false)].concat()),
        "SDR-CINEMA-D60SIM-D65_1.1" => sdr([sim(1.0, 0.964, None), vec![matrix(xyz(&AP1))]].concat()),
        "SDR-VIDEO-D60SIM-D65_1.0" => sdr([sim(1.0, 0.955, None), dim(), vec![matrix(xyz(&AP1))]].concat()),
        "SDR-CINEMA-D60SIM-DCI_1.0" => sdr([sim(0.918, 0.96, Some(0.918)), vec![matrix(xyz(&AP1)), dci()]].concat()),
        "SDR-CINEMA-D65SIM-DCI_1.1" => sdr([sim(0.908, 0.9575, Some(0.908)), vec![to_xyz(&AP1, true), dci()]].concat()),
        "HDR-VIDEO-1000NIT-15NIT-REC2020LIM_1.1" => hdr(1000.0, &REC2020),
        "HDR-VIDEO-1000NIT-15NIT-P3LIM_1.1" => hdr(1000.0, &P3_D65),
        "HDR-VIDEO-2000NIT-15NIT-REC2020LIM_1.1" => hdr(2000.0, &REC2020),
        "HDR-VIDEO-2000NIT-15NIT-P3LIM_1.1" => hdr(2000.0, &P3_D65),
        "HDR-VIDEO-4000NIT-15NIT-REC2020LIM_1.1" => hdr(4000.0, &REC2020),
        "HDR-VIDEO-4000NIT-15NIT-P3LIM_1.1" => hdr(4000.0, &P3_D65),
        "HDR-CINEMA-108NIT-7.2NIT-P3LIM_1.1" => hdr(108.0, &P3_D65),
        _ => bail!(unknown()),
    }
}
