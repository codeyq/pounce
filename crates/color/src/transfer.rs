//! Transfer functions. `decode`: normalized code value (range-expanded R'G'B', 0..1) -> linear; `encode`: linear -> code.
//! Scene linear: 0.18 = mid grey, 1.0 = diffuse white reflectance. Display linear (gamma/PQ types): 1.0 = SDR white.
//! Constants and their sources:  section 3.
use serde::{Deserialize, Serialize};
use std::f64::consts::{LN_2, LOG2_10};

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Transfer {
    Linear,
    Srgb,
    Gamma22,
    Gamma24,
    Gamma26,
    Rec709Oetf,
    Pq,
    Hlg,
    SLog2,
    SLog3,
    NLog,
    DLog,
    DLog2,
    /// Not published by DJI: our fit to averaged measurements of six current cameras (±0.1 stop in midtones).
    DLogM,
    VLog,
    CLog,
    CLog2,
    CLog3,
    LogC3,
    LogC4,
    FLog,
    FLog2,
    BmdFilm5,
    DavinciIntermediate,
    Log3G10,
    AppleLog,
    MiLog,
    SamsungLog,
    OLog,
    OLog2,
    KineLog3,
    Protune,
    GpLog,
    GpLog2,
    LLog,
    ILog,
    ACEScct,
    ACEScc,
    /// Printing density of film (Kodak): code 685 of 1023 is white, 95 black, 0.002 of density a code over a gamma of 0.6.
    Cineon,
    /// X'Y'Z' of digital cinema (SMPTE ST 428-1; ITU-T H.273 (07/2024) Table 3, value 17): V = (48 · L / 52.37)^(1/2.6), L = 1 the white of
    /// 48 cd/m² (DCDM_WHITE), the code 1 is 52.37 cd/m² (DCDM_PEAK).
    Dcdm,
    /// Of a space of one's own (`own`): its place.
    Own(u16),
}

/// GPU-side description: kind + constants. Kinds must match `color.metal`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct TfParams {
    pub kind: u32,
    pub k: [f32; 11],
}
pub const TF_LINEAR: u32 = 0;
/// x > cut: c*log2(a*x+b)+d, else e*x+f.   k = a,b,c,d,e,f,cut_lin,cut_code
pub const TF_LOGLIN: u32 = 1;
/// Cube-root toe + ln.   k = cut_lin, cut_code
pub const TF_NLOG: u32 = 2;
/// Parabolic toe.   k = r0, rt, c, beta, gamma, delta, code(rt)
pub const TF_APPLE: u32 = 3;
/// sign(x)*c*log2(1+a|x|)+d.   k = a,c,d
pub const TF_SYMLOG: u32 = 4;
/// Two logs joined by a line.   k = a,c,dneg,dpos,slope,dlin,cut_lin,cut_code_lo,cut_code_hi
pub const TF_CLOG3: u32 = 5;
/// Pure power with odd extension.   k = gamma
pub const TF_GAMMA: u32 = 6;
/// Piecewise power.   k = gamma, a, ofs, slope, cut_lin, cut_code
pub const TF_PIECEWISE: u32 = 7;
pub const TF_PQ: u32 = 8;
pub const TF_HLG: u32 = 9;
/// Two exponentials sharing one exponent: x <= cut: (2^((v-d)/c)-b1)/a1 else (…-b2)/a2.   k = c,d,a1,b1,a2,b2,cut_lin,cut_code
pub const TF_DUALLOG: u32 = 10;
/// k = a, (2^a-1)/H, k1, b1, k2, b2, r1, r2
pub const TF_DLOG2: u32 = 11;
/// k = c1, o1, d1, c2, o2, d2, cut_lin, cut_code   (logs base 2)
pub const TF_SAMSUNG: u32 = 12;
pub const TF_ACESCC: u32 = 13;

/// (a, b, c, d, e, f, cut_lin, cut_code) for curves of the log-plus-line family; c is per log2.
fn loglin(t: Transfer) -> Option<[f64; 8]> {
    use Transfer::*;
    let pack = |a: f64, b: f64, c: f64, d: f64, e: f64, f: f64, cut: f64| [a, b, c, d, e, f, cut, e * cut + f];
    let l10 = |a, b, c: f64, d, e, f, cut| pack(a, b, c / LOG2_10, d, e, f, cut);
    let ln = |a, b, c: f64, d, e, f, cut| pack(a, b, c * LN_2, d, e, f, cut);
    // log only: continued below `cut` by its tangent so that encode is total and invertible
    let tangent = |a: f64, b: f64, c: f64, d: f64, cut: f64| {
        let e = c * a / ((a * cut + b) * LN_2);
        pack(a, b, c, d, e, c * (a * cut + b).log2() + d - e * cut, cut)
    };
    Some(match t {
        SLog3 => {
            l10(1.0 / 0.19, 0.01 / 0.19, 261.5 / 1023.0, 420.0 / 1023.0, (171.2102946929 - 95.0) / 0.01125 / 1023.0, 95.0 / 1023.0, 0.01125)
        }
        SLog2 => {
            let s = 876.0 / 1023.0;
            let toe = 0.030001222851889303 * s + 64.0 / 1023.0;
            l10(155.0 / 219.0 / 0.9, 0.037584, 0.432699 * s, 0.646596 * s + 64.0 / 1023.0, 3.53881278538813 / 0.9 * s, toe, 0.0)
        }
        DLog => l10(0.9892, 0.0108, 0.256663, 0.584555, 6.025, 0.0929, 0.0078),
        VLog => l10(1.0, 0.00873, 0.241514, 0.598206, 5.6, 0.125, 0.01),
        LogC3 => l10(5.555556, 0.052272, 0.247190, 0.385537, 5.367655, 0.092809, 0.010591),
        LogC4 => {
            let a = (262144.0 - 16.0) / 117.45;
            let (b, c) = ((1023.0 - 95.0) / 1023.0, 95.0 / 1023.0);
            let s = 7.0 * LN_2 * 2f64.powf(7.0 - 14.0 * c / b) / (a * b);
            let t = (2f64.powf(14.0 * (-c / b) + 6.0) - 64.0) / a;
            [a, 64.0, b / 14.0, c - 6.0 * b / 14.0, 1.0 / s, -t / s, t, 0.0]
        }
        FLog => l10(0.555556, 0.009468, 0.344676, 0.790453, 8.735631, 0.092864, 0.00089),
        FLog2 => l10(5.555556, 0.064829, 0.245281, 0.384316, 8.799461, 0.092864, 0.000889),
        LLog => l10(1.3, 0.0115, 0.27, 0.60, 8.0, 0.09, 0.006),
        ILog => l10(1.0, 0.01, 0.280055, 0.623992, 5.77837328, 0.09055934, 0.01104854),
        // the linear part is published in decode form (cut, slope)
        KineLog3 => [66.64, 1.0, 0.296 * 0.907136 / LOG2_10, 0.092864, 1.0 / 0.017178, 0.008239 / 0.017178, -0.008239, 0.0],
        BmdFilm5 => ln(1.0, 0.005494072432257808, 0.08692876065491224, 0.5300133392291939, 8.283605932402494, 0.09246575342465753, 0.005),
        DavinciIntermediate => pack(1.0, 0.0075, 0.07329248, 7.0 * 0.07329248, 10.44426855, 0.0, 0.00262409),
        ACEScct => [1.0, 0.0, 1.0 / 17.52, 9.72 / 17.52, 10.5402377416545, 0.0729055341958355, 0.0078125, 0.155251141552511],
        Log3G10 => l10(155.975327, 1.0 + 0.01 * 155.975327, 0.224282, 0.0, 15.1927, 0.151927, -0.01),
        Protune => tangent(112.0, 1.0, 1.0 / 113f64.log2(), 0.0, 0.0),
        // GoPro: 1.0 is sensor clip; GoPro places 18 % grey at 0.0517 of clip for GP-Log2, applied to both logs here
        GpLog => tangent(399.0 / GOPRO_GAIN, 1.0, 1.0 / 400f64.log2(), 0.0, 0.0),
        GpLog2 => tangent(599.0 / GOPRO_GAIN, 1.0, 1.0 / 600f64.log2(), 0.0, 0.0),
        // OPPO: document scale is 0..16; its ACES transform multiplies by 7.37235/16
        // the logarithm holds down to code 0, where it meets its tangent
        OLog => tangent(16.0 / 7.37235, 0.019, 0.139 * LN_2, 0.614, ((-0.614f64 / 0.139).exp() - 0.019) * 7.37235 / 16.0),
        OLog2 => tangent(1.0, 0.0096, 0.0855, 0.693, 2f64.powf(-0.693 / 0.0855) - 0.0096),
        Cineon => {
            let black = 10f64.powf((95.0 - 685.0) / 300.0);
            tangent(1.0 - black, black, 300.0 / 1023.0 / LOG2_10, 685.0 / 1023.0, 0.0)
        }
        _ => return None,
    })
}
const GOPRO_GAIN: f64 = 3.482_202_253_184_496;
// BT.709/2020 OETF exact constants
const OA: f64 = 1.09929682680944;
const OB: f64 = 0.018053968510807;
// N-Log (decode threshold is the curve value at the published linear cut)
const NL_CUT_LIN: f64 = 0.328;
const NL_CUT_CODE: f64 = 451.788_749_410_300_97 / 1023.0;
/// r0, rt, c, beta, gamma, delta
const APPLE: [f64; 6] = [-0.05641088, 0.01, 47.28711236, 0.00964052, 0.08550479, 0.69336945];
const MILOG: [f64; 6] = [-0.09023729, 0.01974185, 18.10531998, 0.01384578, 0.09271529, 0.67291850];
/// c, d, cut_code, a1, b1, a2, b2
const DLOGM: [f64; 7] = [0.167171439593, 0.118751862123, 0.110750615796, 23.8213095033, 0.648941417966, 14.6073255562, 0.772107699446];
/// D-Log2: a, H, k1, b1, k2, b2, r1, r2
const DLOG2: [f64; 8] =
    [16.285770761945304, 475.0, 0.059439938321493, 0.304985337243402, 2.960935245492250, 0.148314799066323, 0.18, 0.028961695254132];
/// Samsung Log: c1, o1, d1 (R >= cut), c2, o2, d2, cut, code at cut
const SAMSUNG: [f64; 8] = [0.258984868, 0.0003645, 0.720504856, 0.20942, 0.016904, -0.24597, 0.01, 0.206561909];
// PQ
const M1: f64 = 2610.0 / 16384.0;
const M2: f64 = 2523.0 / 4096.0 * 128.0;
const C1: f64 = 3424.0 / 4096.0;
const C2: f64 = 2413.0 / 4096.0 * 32.0;
const C3: f64 = 2392.0 / 4096.0 * 32.0;
/// PQ code -> nits
pub fn pq_to_nits(e: f64) -> f64 {
    let p = e.max(0.0).powf(1.0 / M2);
    // (from code 1.985 on the curve has no light; it ends at the most that it has before)
    10000.0 * ((p - C1).max(0.0) / (C2 - C3 * p).max(1e-4)).powf(1.0 / M1)
}
pub fn nits_to_pq(n: f64) -> f64 {
    let y = (n.max(0.0) / 10000.0).powf(M1);
    ((C1 + C2 * y) / (1.0 + C3 * y)).powf(M2)
}
// HLG
const HA: f64 = 0.17883277;
const HB: f64 = 1.0 - 4.0 * HA;
fn hc() -> f64 {
    0.5 - HA * (4.0 * HA).ln()
}
/// Scene linear 0..1 (BT.2100 normalization) <-> HLG signal.
pub fn hlg_oetf(e: f64) -> f64 {
    if e <= 1.0 / 12.0 { (3.0 * e.max(0.0)).sqrt() } else { HA * (12.0 * e - HB).ln() + hc() }
}
pub fn hlg_inv_oetf(s: f64) -> f64 {
    if s <= 0.5 { s.max(0.0) * s / 3.0 } else { (((s - hc()) / HA).exp() + HB) / 12.0 }
}
/// BT.2100 scene light that HLG signal 0.75 (diffuse white, BT.2408) represents.
pub const HLG_WHITE: f64 = 0.26496256042100724;
/// PQ/HLG reference white.
pub const HDR_WHITE_NITS: f64 = 203.0;
/// X'Y'Z' of digital cinema (H.273 Table 3, value 17, after SMPTE ST 428-1): the light of the code 1, and the white, in cd/m².
pub const DCDM_PEAK: f64 = 52.37;
pub const DCDM_WHITE: f64 = 48.0;

impl Transfer {
    pub fn decode(self, v: f64) -> f64 {
        use Transfer::*;
        if let Some([a, b, c, d, e, f, _, cut]) = loglin(self) {
            return if v > cut { (((v - d) / c).exp2() - b) / a } else { (v - f) / e };
        }
        match self {
            Own(i) => crate::own::curve(i).decode(v),
            Srgb => odd(v, |v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }),
            Rec709Oetf => odd(v, |v| if v < 4.5 * OB { v / 4.5 } else { ((v + OA - 1.0) / OA).powf(1.0 / 0.45) }),
            Gamma22 => odd(v, |v| v.powf(2.2)),
            Gamma24 => odd(v, |v| v.powf(2.4)),
            Gamma26 => odd(v, |v| v.powf(2.6)),
            Dcdm => odd(v, |v| v.powf(2.6) * DCDM_PEAK / DCDM_WHITE),
            Pq => pq_to_nits(v) / HDR_WHITE_NITS,
            Hlg => hlg_inv_oetf(v) / HLG_WHITE,
            NLog if v < NL_CUT_CODE => (v * 1023.0 / 650.0).powi(3) - 0.0075,
            NLog => ((v * 1023.0 - 619.0) / 150.0).exp(),
            AppleLog => parabolic_decode(&APPLE, v),
            MiLog => parabolic_decode(&MILOG, v),
            CLog => 0.9 * sym_decode(v, 10.1596, 0.45310179, 0.12512248),
            CLog2 => 0.9 * sym_decode(v, 87.09937546, 0.24136077, 0.092864125),
            CLog3 if v < 0.097465473 => -0.9 * (10f64.powf((0.12783901 - v) / 0.36726845) - 1.0) / 14.98325,
            CLog3 if v <= 0.15277891 => 0.9 * (v - 0.12512219) / 1.9754798,
            CLog3 => 0.9 * (10f64.powf((v - 0.12240537) / 0.36726845) - 1.0) / 14.98325,
            DLogM => {
                let [c, d, cut, a1, b1, a2, b2] = DLOGM;
                let t = ((v - d) / c).exp2();
                if v <= cut { (t - b1) / a1 } else { (t - b2) / a2 }
            }
            DLog2 => {
                let [a, h, k1, b1, k2, b2, r1, r2] = DLOG2;
                if v >= b1 {
                    h / (a.exp2() - 1.0) * ((a * v).exp2() - 1.0)
                } else if v >= b2 {
                    ((v - b1) / k1).exp2() * r1
                } else {
                    (v - b2) / k2 + r2
                }
            }
            SamsungLog => {
                let [c1, o1, d1, c2, o2, d2, _, cut] = SAMSUNG;
                if v >= cut { 10f64.powf((v - d1) / c1) - o1 } else { o2 - 10f64.powf((v - d2) / -c2) }
            }
            ACEScc if v < (9.72 - 15.0) / 17.52 => ((v * 17.52 - 9.72).exp2() - 2f64.powi(-16)) * 2.0,
            ACEScc => (v * 17.52 - 9.72).exp2(),
            _ => v,
        }
    }
    pub fn encode(self, x: f64) -> f64 {
        use Transfer::*;
        if let Some([a, b, c, d, e, f, cut, _]) = loglin(self) {
            return if x > cut { c * (a * x + b).log2() + d } else { e * x + f };
        }
        match self {
            Own(i) => crate::own::curve(i).encode(x),
            Srgb => odd(x, |x| if x <= 0.0031308 { 12.92 * x } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 }),
            Rec709Oetf => odd(x, |x| if x < OB { 4.5 * x } else { OA * x.powf(0.45) - (OA - 1.0) }),
            Gamma22 => odd(x, |x| x.powf(1.0 / 2.2)),
            Gamma24 => odd(x, |x| x.powf(1.0 / 2.4)),
            Gamma26 => odd(x, |x| x.powf(1.0 / 2.6)),
            Dcdm => odd(x, |x| (x * DCDM_WHITE / DCDM_PEAK).powf(1.0 / 2.6)),
            Pq => nits_to_pq(x * HDR_WHITE_NITS),
            Hlg => hlg_oetf(x * HLG_WHITE),
            NLog if x < NL_CUT_LIN => 650.0 / 1023.0 * (x + 0.0075).cbrt(),
            NLog => (150.0 * x.ln() + 619.0) / 1023.0,
            AppleLog => parabolic_encode(&APPLE, x),
            MiLog => parabolic_encode(&MILOG, x),
            CLog => sym_encode(x / 0.9, 10.1596, 0.45310179, 0.12512248),
            CLog2 => sym_encode(x / 0.9, 87.09937546, 0.24136077, 0.092864125),
            CLog3 => {
                let x = x / 0.9;
                if x < -0.014 {
                    -0.36726845 * (1.0 - 14.98325 * x).log10() + 0.12783901
                } else if x <= 0.014 {
                    1.9754798 * x + 0.12512219
                } else {
                    0.36726845 * (14.98325 * x + 1.0).log10() + 0.12240537
                }
            }
            DLogM => {
                let [c, d, cut, a1, b1, a2, b2] = DLOGM;
                let r = if x <= DLogM.decode(cut) { a1 * x + b1 } else { a2 * x + b2 };
                c * r.max(1e-9).log2() + d
            }
            DLog2 => {
                let [a, h, k1, b1, k2, b2, r1, r2] = DLOG2;
                if x >= r1 {
                    (x * (a.exp2() - 1.0) / h + 1.0).log2() / a
                } else if x >= r2 {
                    k1 * (x / r1).log2() + b1
                } else {
                    k2 * (x - r2) + b2
                }
            }
            SamsungLog => {
                let [c1, o1, d1, c2, o2, d2, cut, _] = SAMSUNG;
                if x >= cut { c1 * (x + o1).log10() + d1 } else { -c2 * (o2 - x).max(1e-9).log10() + d2 }
            }
            ACEScc if x <= 0.0 => ((2f64.powi(-16)).log2() + 9.72) / 17.52,
            ACEScc if x < 2f64.powi(-15) => ((2f64.powi(-16) + x * 0.5).log2() + 9.72) / 17.52,
            ACEScc => (x.log2() + 9.72) / 17.52,
            _ => x,
        }
    }
    /// True for curves that describe scene light (need a display rendering transform); false for display-referred encodings.
    pub fn scene_referred(self) -> bool {
        use Transfer::*;
        if let Own(i) = self {
            return crate::own::scene(i);
        }
        !matches!(self, Srgb | Gamma22 | Gamma24 | Gamma26 | Pq | Dcdm)
    }
    /// Scene light of a neutral at which cameras that record this curve clip  7.5); None where the curve is used by
    /// cameras that differ, or says nothing about a sensor.
    pub fn sensor_clip(self) -> Option<f64> {
        use Transfer::*;
        if let Own(i) = self
            && let Some(c) = crate::own::clip(i)
        {
            return Some(c);
        }
        Some(match self {
            SLog2 | SLog3 => 12.0,
            NLog => 12.5,
            DLog => 9.0,
            DLogM => 3.8,
            AppleLog => 11.0,
            Hlg => 3.75,
            // (film has no sensor)
            Cineon => return None,
            // these end at the sensor's white
            _ if self.is_log() => Some(self.decode(1.0) * 0.95).filter(|x| *x <= 16.0)?,
            _ => return None,
        })
    }
    pub fn is_log(self) -> bool {
        use Transfer::*;
        if let Own(i) = self {
            return crate::own::log(i);
        }
        self.scene_referred() && !matches!(self, Linear | Rec709Oetf | Hlg)
    }
    /// Codes of a log that cameras record: a signal from 0 to 1, where a file of whole numbers and a monitor end. The logs of work (DaVinci
    /// Intermediate, ACEScct, ACEScc) are numbers that go on.
    pub fn signal(self) -> bool {
        self.is_log() && !matches!(self, Transfer::DavinciIntermediate | Transfer::ACEScct | Transfer::ACEScc)
    }
    /// What a signal (`signal`) holds of light (linear RGB of its gamut), as files of whole numbers and monitors have it: light above the top of its codes is bounded first, with the shares of
    /// its channels, at `LOG_MOST` times the top, smoothly; then each channel is cut at the ends of the codes. Codes.
    pub fn ended(self, light: [f64; 3]) -> [f64; 3] {
        let (top, m) = (self.decode(1.0), light[0].max(light[1]).max(light[2]));
        let k = if m > top { crate::drt::bounded(m, LOG_MOST * top) / m } else { 1.0 };
        light.map(|v| self.encode(v * k).clamp(0.0, 1.0))
    }
    /// Its published curve has no code for light below that of code 0 (`below`): codes under 0 are Pounce's own, and no file has them.
    pub fn ends_at_zero(self) -> bool {
        matches!(self, Transfer::AppleLog | Transfer::MiLog)
    }
    /// A log that is not the one tones are told in (`tone_code`).
    pub fn other_log(self) -> bool {
        self.is_log() && self != Transfer::DavinciIntermediate
    }
    /// The scale that limits of tone are given on (ranges of log wheels, soft clip, what midtone detail and sharpening leave alone): in every log the
    /// code of DaVinci Intermediate of the same light, otherwise the code itself.
    pub fn tone_code(self, v: f64) -> f64 {
        if self.other_log() { Transfer::DavinciIntermediate.encode(self.decode(v)) } else { v }
    }
    /// A number that means it in every process: its place in the list, as it always was.
    pub fn number(self) -> u64 {
        use Transfer::*;
        const ORDER: [Transfer; 40] = [
            Linear, Srgb, Gamma22, Gamma24, Gamma26, Rec709Oetf, Pq, Hlg, SLog2, SLog3, NLog, DLog, DLog2, DLogM, VLog, CLog, CLog2, CLog3, LogC3, LogC4, FLog, FLog2, BmdFilm5, DavinciIntermediate, Log3G10,
            AppleLog, MiLog, SamsungLog, OLog, OLog2, KineLog3, Protune, GpLog, GpLog2, LLog, ILog, ACEScct, ACEScc, Cineon, Dcdm,
        ];
        match self {
            Own(i) => crate::own::stamp_at(i) | 1 << 63,
            _ => ORDER.iter().position(|t| *t == self).unwrap_or(0) as u64,
        }
    }
    /// GPU constants.
    pub fn params(self) -> TfParams {
        use Transfer::*;
        let mk = |kind: u32, v: &[f64]| {
            let mut k = [0f32; 11];
            for (o, x) in k.iter_mut().zip(v) {
                *o = *x as f32;
            }
            TfParams { kind, k }
        };
        if let Some(p) = loglin(self) {
            return mk(TF_LOGLIN, &p);
        }
        match self {
            Own(i) => crate::own::curve(i).params(),
            Srgb => mk(TF_PIECEWISE, &[2.4, 1.055, 0.055, 12.92, 0.0031308, 0.04045]),
            Rec709Oetf => mk(TF_PIECEWISE, &[1.0 / 0.45, OA, OA - 1.0, 4.5, OB, 4.5 * OB]),
            Gamma22 => mk(TF_GAMMA, &[2.2]),
            Gamma24 => mk(TF_GAMMA, &[2.4]),
            Gamma26 => mk(TF_GAMMA, &[2.6]),
            // a power whose code 1 is above 1: ((|v| + 0) / a)^2.6 with a = (48 / 52.37)^(1/2.6), nothing linear below
            Dcdm => mk(TF_PIECEWISE, &[2.6, (DCDM_WHITE / DCDM_PEAK).powf(1.0 / 2.6), 0.0, 1.0, 0.0, 0.0]),
            Pq => mk(TF_PQ, &[HDR_WHITE_NITS]),
            Hlg => mk(TF_HLG, &[HLG_WHITE]),
            NLog => mk(TF_NLOG, &[NL_CUT_LIN, NL_CUT_CODE]),
            AppleLog | MiLog => {
                let p = if self == AppleLog { APPLE } else { MILOG };
                mk(TF_APPLE, &[p[0], p[1], p[2], p[3], p[4], p[5], p[2] * (p[1] - p[0]).powi(2), below(&p)])
            }
            CLog => mk(TF_SYMLOG, &[10.1596 / 0.9, 0.45310179 / LOG2_10, 0.12512248]),
            CLog2 => mk(TF_SYMLOG, &[87.09937546 / 0.9, 0.24136077 / LOG2_10, 0.092864125]),
            CLog3 => {
                let c = 0.36726845 / LOG2_10;
                mk(
                    TF_CLOG3,
                    &[14.98325 / 0.9, c, 0.12783901, 0.12240537, 1.9754798 / 0.9, 0.12512219, 0.014 * 0.9, 0.097465473, 0.15277891],
                )
            }
            DLogM => {
                let [c, d, cut, a1, b1, a2, b2] = DLOGM;
                mk(TF_DUALLOG, &[c, d, a1, b1, a2, b2, DLogM.decode(cut), cut])
            }
            DLog2 => {
                let [a, h, k1, b1, k2, b2, r1, r2] = DLOG2;
                mk(TF_DLOG2, &[a, (a.exp2() - 1.0) / h, k1, b1, k2, b2, r1, r2])
            }
            SamsungLog => {
                let [c1, o1, d1, c2, o2, d2, cut, code] = SAMSUNG;
                mk(TF_SAMSUNG, &[c1 / LOG2_10, o1, d1, c2 / LOG2_10, o2, d2, cut, code])
            }
            ACEScc => mk(TF_ACESCC, &[]),
            _ => mk(TF_LINEAR, &[]),
        }
    }
}
fn odd(v: f64, f: impl Fn(f64) -> f64) -> f64 {
    if v < 0.0 { -f(-v) } else { f(v) }
}
fn sym_decode(v: f64, a: f64, c: f64, d: f64) -> f64 {
    if v < d { -(10f64.powf((d - v) / c) - 1.0) / a } else { (10f64.powf((v - d) / c) - 1.0) / a }
}
fn sym_encode(x: f64, a: f64, c: f64, d: f64) -> f64 {
    if x < 0.0 { -c * (1.0 - a * x).log10() + d } else { c * (a * x + 1.0).log10() + d }
}
fn parabolic_decode(p: &[f64; 6], v: f64) -> f64 {
    let [r0, rt, c, beta, gamma, delta] = *p;
    if v >= c * (rt - r0) * (rt - r0) {
        ((v - delta) / gamma).exp2() - beta
    } else if v >= 0.0 {
        (v / c).sqrt() + r0
    } else {
        r0 + v / below(p)
    }
}
/// How far above the top of a log light is still told apart by its shares when the log ends (`Transfer::ended`). Four times: near grey light that is white on a display has no channel below a
/// quarter of its brightest and is white by way of the log (at three times an orange highlight of Apple Log stays tinted, up to 4 ΔE2000); farther up a channel goes from the top to nothing
/// across fewer codes, and tables for log monitoring are farther off.
pub const LOG_MOST: f64 = 4.0;
/// The published curve of Apple Log (and of Mi-Log, which has its form) has code 0 for all light from `r0` down. It goes on below code 0 here, as steep as it is where there is no light: a
/// channel that a grade or another gamut takes below `r0` comes back under what lies over it, and codes of a file or a monitor end at 0 as they do above 1.
fn below(p: &[f64; 6]) -> f64 {
    -2.0 * p[2] * p[0]
}
fn parabolic_encode(p: &[f64; 6], x: f64) -> f64 {
    let [r0, rt, c, beta, gamma, delta] = *p;
    if x >= rt {
        gamma * (x + beta).log2() + delta
    } else if x >= r0 {
        c * (x - r0) * (x - r0)
    } else {
        (x - r0) * below(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Transfer::*;
    const ALL: [Transfer; 39] = [
        Linear,
        Srgb,
        Gamma22,
        Gamma24,
        Gamma26,
        Rec709Oetf,
        Pq,
        Hlg,
        SLog2,
        SLog3,
        NLog,
        DLog,
        DLog2,
        DLogM,
        VLog,
        CLog,
        CLog2,
        CLog3,
        LogC3,
        LogC4,
        FLog,
        FLog2,
        BmdFilm5,
        DavinciIntermediate,
        Log3G10,
        AppleLog,
        MiLog,
        SamsungLog,
        OLog,
        OLog2,
        KineLog3,
        Protune,
        GpLog,
        GpLog2,
        LLog,
        ILog,
        ACEScct,
        Cineon,
        Dcdm,
    ];
    #[test]
    fn round_trips() {
        for t in ALL {
            for i in 1..=1000 {
                let v = i as f64 / 1000.0;
                let x = t.decode(v);
                let w = t.encode(x);
                // Leica publishes constants with a 0.0009 step at the cut
                let tol = if t == LLog { 1e-3 } else { 2e-5 };
                assert!((w - v).abs() < tol, "{t:?} v={v} -> {x} -> {w}");
            }
        }
    }
    #[test]
    fn published_anchors() {
        // (curve, linear, published 10-bit code or code/1023, tolerance in codes)
        for (t, x, code, tol) in [
            (SLog3, 0.18, 420.0, 0.01),
            (SLog3, 0.9, 598.0, 0.5),
            (SLog3, 0.0, 95.0, 0.01),
            (SLog2, 0.18, 347.0, 0.6),
            (SLog2, 0.9, 582.0, 0.6),
            (NLog, 0.18, 372.0, 0.5),
            (NLog, 0.9, 603.0, 0.5),
            (DLog, 0.18, 0.3988 * 1023.0, 0.6),
            (DLog2, 0.18, 0.304985337243402 * 1023.0, 0.01),
            (DLogM, 0.18, 0.414 * 1023.0, 0.1),
            (VLog, 0.18, 433.0, 0.5),
            (VLog, 0.0, 128.0, 0.2),
            (VLog, 0.9, 602.0, 0.5),
            (LogC3, 0.18, 400.0, 0.2),
            (LogC4, 0.18, 0.2783958365482653 * 1023.0, 0.05),
            (FLog, 0.18, 470.0, 0.5),
            (FLog, 0.9, 705.0, 0.5),
            (FLog2, 0.18, 400.0, 0.5),
            (BmdFilm5, 0.18, 0.38356164383561644 * 1023.0, 0.2),
            (DavinciIntermediate, 0.18, 0.336043 * 1023.0, 0.05),
            (ACEScct, 0.18, 0.4135884 * 1023.0, 0.05),
            (AppleLog, 0.18, 0.488272 * 1023.0, 0.5),
            (MiLog, 0.18, 0.45345968 * 1023.0, 0.05),
            (MiLog, 0.9, 0.66086763 * 1023.0, 0.05),
            (SamsungLog, 0.18, 540.0, 0.5),
            (SamsungLog, 0.9, 725.0, 0.5),
            (ILog, 0.18, 432.0, 0.5),
            (ILog, 0.0, 93.0, 0.5),
            (OLog, 0.18, 0.4901589 * 1023.0, 0.6),
            (KineLog3, 0.18, 0.392 * 1023.0, 0.6),
            // GoPro prints points of GP-Log2 for light where 1.0 is sensor clip (gopro.github.io/labs/log): 0, 0.0517, two and one stops under
            // Kodak's conversion: 95 is black, 685 is white, 0.002 of density a code over a gamma of 0.6 (a tenth of white is 300 codes below)
            (Cineon, 0.0, 95.0, 1e-6),
            (Cineon, 1.0, 685.0, 1e-6),
            (Cineon, (0.1 - 0.010_797_751_623_277_098) / (1.0 - 0.010_797_751_623_277_098), 385.0, 1e-6),
            (GpLog2, 0.18, 554.0, 0.6),
            (GpLog2, 0.0, 0.0, 1e-6),
            (GpLog2, 0.0517 * GOPRO_GAIN, 0.541626213442 * 1023.0, 1e-6),
            (GpLog2, 0.25 * GOPRO_GAIN, 0.784067217547 * 1023.0, 1e-6),
            (GpLog2, 0.5 * GOPRO_GAIN, 0.891904094853 * 1023.0, 1e-6),
            (GpLog2, GOPRO_GAIN, 1023.0, 1e-6),
            // GP-Log (base 400) and Protune Flat (base 113) are the same formula, all codes used (D. Newman, GoPro, gopro/labs 1217): the same
            // places of the sensor's range, worked out in 30 digits. Where 18 % lies is not published for them (color-spaces.md 13).
            (GpLog, 0.0, 0.0, 1e-6),
            (GpLog, 0.0517 * GOPRO_GAIN, 0.513063645485 * 1023.0, 1e-6),
            (GpLog, 0.25 * GOPRO_GAIN, 0.769868896755 * 1023.0, 1e-6),
            (GpLog, 0.5 * GOPRO_GAIN, 0.884727632963 * 1023.0, 1e-6),
            (GpLog, GOPRO_GAIN, 1023.0, 1e-6),
            (Protune, 0.0, 0.0, 1e-6),
            (Protune, 0.0517, 0.405194141766 * 1023.0, 1e-6),
            (Protune, 0.25, 0.712295237691 * 1023.0, 1e-6),
            (Protune, 0.5, 0.855240023218 * 1023.0, 1e-6),
            (Protune, 1.0, 1023.0, 1e-6),
            // Leica L-Log Reference Manual V2.0, as printed
            (LLog, 0.0, 92.0, 0.5),
            (LLog, 0.02, 220.0, 0.5),
            (LLog, 0.18, 445.0, 0.5),
            (LLog, 0.9, 634.0, 0.5),
            (LLog, 23.30, 1023.0, 0.5),
            (Log3G10, 0.18, 0.333333 * 1023.0, 0.4),
            (CLog2, 0.18, 0.398254694983167 * 1023.0, 0.6),
            (CLog3, 0.18, 0.343389651726069 * 1023.0, 0.6),
            (Hlg, 1.0, 0.75 * 1023.0, 0.01),
        ] {
            let c = t.encode(x) * 1023.0;
            assert!((c - code).abs() <= tol, "{t:?} {x}: {c:.3} vs {code}");
        }
    }
    #[test]
    fn continuity() {
        for t in ALL {
            if let Some(p) = loglin(t) {
                let (lo, hi) = (p[4] * p[6] + p[5], p[2] * (p[0] * p[6] + p[1]).log2() + p[3]);
                assert!((lo - hi).abs() < 1.2e-3, "{t:?} gap {}", lo - hi);
            }
        }
        let (e, cut) = (1e-9, DLOGM[2]);
        assert!((DLogM.decode(cut - e) - DLogM.decode(cut + e)).abs() < 1e-6);
    }
    /// X'Y'Z' of digital cinema as H.273 Table 3 (value 17) writes it, V = (48 · L / 52.37)^(1/2.6), and in codes of 12 bits as SMPTE ST 428-1
    /// rounds 4095 · V: the white of DCI (x 0.314, y 0.351, H.273 Table 2 value 11) at 48 cd/m² is X'Y'Z' 3794, 3960, 3890; L of 52.37/48 is
    /// the code 4095; black is 0.
    #[test]
    fn dcdm_of_its_clauses() {
        let v = |l: f64| (48.0 * l / 52.37).powf(1.0 / 2.6);
        for l in [0.0, 1e-4, 0.01, 0.18, 0.5, 1.0, 52.37 / 48.0] {
            assert!((Dcdm.encode(l) - v(l)).abs() < 1e-12, "{l}");
            assert!((Dcdm.decode(v(l)) - l).abs() < 1e-12, "{l}");
        }
        let (x, y) = (0.314, 0.351);
        let white = [x / y, 1.0, (1.0 - x - y) / y];
        let codes = white.map(|c| (Dcdm.encode(c) * 4095.0).round());
        assert_eq!(codes, [3794.0, 3960.0, 3890.0]);
        assert_eq!((Dcdm.encode(52.37 / 48.0) * 4095.0).round(), 4095.0);
        assert!(!Dcdm.scene_referred() && !Dcdm.is_log());
        // (the GPU's form of it: TF_PIECEWISE, decode ((|v| + k2) / k1)^k0 above k5, encode k1 |x|^(1/k0) − k2)
        let k = Dcdm.params().k.map(|k| k as f64);
        for c in [0.1, 0.5, 0.967, 1.0] {
            assert!(((c / k[1]).powf(k[0]) - Dcdm.decode(c)).abs() < 1e-6, "{c}");
        }
    }
    #[test]
    fn pq_known() {
        assert!((nits_to_pq(100.0) - 0.50807842).abs() < 1e-6);
        assert!((nits_to_pq(1000.0) - 0.75182702).abs() < 1e-6);
        assert!((pq_to_nits(nits_to_pq(203.0)) - 203.0).abs() < 1e-6);
    }
}
