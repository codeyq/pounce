//! Color-space registry: id -> gamut + transfer.
use crate::matrix::*;
use crate::transfer::Transfer;
use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Gamut {
    Rec709,
    Rec2020,
    P3D65,
    P3Dci,
    Ap0,
    Ap1,
    SGamut3,
    SGamut3Cine,
    DGamut,
    DGamut2,
    /// Mean of seven published D-Log M measurements (not published by DJI).
    DLogM,
    VGamut,
    CinemaGamut,
    Awg3,
    Awg4,
    FGamutC,
    BmdWide5,
    DavinciWide,
    RedWide,
    AppleWide,
    Protune,
    KineWide,
    AdobeRgb,
    /// Rec.709, P3 and Rec.2020 about the white of ACES: what outputs of ACES 2.0 stay in that show that white on another display.
    Rec709D60,
    P3D60,
    Rec2020D60,
    /// CIE 1931 XYZ itself (ITU-T H.273 (07/2024) Table 2, value 10: SMPTE ST 428-1): converted without adaptation of a white, its colours
    /// are absolute.
    Xyz,
    /// Of a space of one's own (`own`): its place.
    Own(u16),
}
impl Gamut {
    /// (r, g, b, white) xy
    pub fn primaries(self) -> (Xy, Xy, Xy, Xy) {
        use Gamut::*;
        match self {
            Rec709 => ((0.640, 0.330), (0.300, 0.600), (0.150, 0.060), D65),
            Rec2020 => ((0.708, 0.292), (0.170, 0.797), (0.131, 0.046), D65),
            P3D65 => ((0.680, 0.320), (0.265, 0.690), (0.150, 0.060), D65),
            P3Dci => ((0.680, 0.320), (0.265, 0.690), (0.150, 0.060), DCI),
            Rec709D60 => ((0.640, 0.330), (0.300, 0.600), (0.150, 0.060), D60),
            P3D60 => ((0.680, 0.320), (0.265, 0.690), (0.150, 0.060), D60),
            Rec2020D60 => ((0.708, 0.292), (0.170, 0.797), (0.131, 0.046), D60),
            Ap0 => ((0.7347, 0.2653), (0.0, 1.0), (0.0001, -0.0770), D60),
            Ap1 => ((0.713, 0.293), (0.165, 0.830), (0.128, 0.044), D60),
            SGamut3 => ((0.730, 0.280), (0.140, 0.855), (0.100, -0.050), D65),
            SGamut3Cine => ((0.766, 0.275), (0.225, 0.800), (0.089, -0.087), D65),
            DGamut => ((0.71, 0.31), (0.21, 0.88), (0.09, -0.08), D65),
            DGamut2 => ((0.7347, 0.2653), (0.16, 0.84), (0.09, -0.08), D65),
            // nearest primaries, for display only: the matrix in `to_xyz` is authoritative
            DLogM => ((0.7514, 0.2765), (0.2345, 0.6972), (0.1627, -0.0157), D65),
            KineWide => ((0.7571, 0.2282), (0.2139, 1.148), (0.0536, -0.2236), D65),
            VGamut => ((0.730, 0.280), (0.165, 0.840), (0.100, -0.030), D65),
            CinemaGamut => ((0.740, 0.270), (0.170, 1.140), (0.080, -0.100), D65),
            Awg3 => ((0.6840, 0.3130), (0.2210, 0.8480), (0.0861, -0.1020), D65),
            Awg4 => ((0.7347, 0.2653), (0.1424, 0.8576), (0.0991, -0.0308), D65),
            FGamutC => ((0.7347, 0.2653), (0.0263, 0.9737), (0.1173, -0.0224), D65),
            BmdWide5 => ((0.7177215, 0.3171181), (0.2280410, 0.8615690), (0.1005841, -0.0820452), (0.3127170, 0.3290312)),
            DavinciWide => ((0.8000, 0.3130), (0.1682, 0.9877), (0.0790, -0.1155), D65),
            RedWide => ((0.780308, 0.304253), (0.121595, 1.493994), (0.095612, -0.084589), D65),
            AppleWide => ((0.725, 0.301), (0.221, 0.814), (0.068, -0.076), D65),
            Protune => ((0.69848046, 0.19302645), (0.32955538, 1.02459662), (0.10844263, -0.03467857), D65),
            AdobeRgb => ((0.640, 0.330), (0.210, 0.710), (0.150, 0.060), D65),
            Xyz => ((1.0, 0.0), (0.0, 1.0), (0.0, 0.0), (1.0 / 3.0, 1.0 / 3.0)),
            Own(i) => crate::own::primaries(i),
        }
    }
    /// A number that means it in every process.
    pub fn number(self) -> u64 {
        match self {
            Gamut::Own(i) => crate::own::stamp_at(i) | 1 << 63,
            _ => Gamut::ORDER.iter().position(|g| *g == self).unwrap_or(0) as u64,
        }
    }
    /// Those that Pounce has, in the order in which they are numbered.
    const ORDER: [Gamut; 27] = [
        Gamut::Rec709, Gamut::Rec2020, Gamut::P3D65, Gamut::P3Dci, Gamut::Ap0, Gamut::Ap1, Gamut::SGamut3, Gamut::SGamut3Cine, Gamut::DGamut, Gamut::DGamut2, Gamut::DLogM, Gamut::VGamut,
        Gamut::CinemaGamut, Gamut::Awg3, Gamut::Awg4, Gamut::FGamutC, Gamut::BmdWide5, Gamut::DavinciWide, Gamut::RedWide, Gamut::AppleWide, Gamut::Protune, Gamut::KineWide, Gamut::AdobeRgb, Gamut::Rec709D60, Gamut::P3D60, Gamut::Rec2020D60,
        Gamut::Xyz,
    ];
    pub fn white(self) -> Xy {
        self.primaries().3
    }
    pub fn to_xyz(self) -> Mat3 {
        if self == Gamut::Xyz {
            return Mat3::ID;
        }
        if self == Gamut::DLogM {
            let to_709 = Mat3([
                1.216169727040,
                -0.251114156101,
                0.034944429061,
                -0.088703575518,
                1.178139405484,
                -0.089435828537,
                -0.041047408025,
                -0.118160689774,
                1.159208097798,
            ]);
            return Gamut::Rec709.to_xyz().mul(&to_709);
        }
        let (r, g, b, w) = self.primaries();
        rgb_to_xyz(r, g, b, w)
    }
    /// Linear RGB -> linear RGB with Bradford adaptation between whites; between ACES and the gamuts of cameras whose transforms for ACES are made with
    /// CAT02 with that.
    pub fn to(self, o: Gamut) -> Mat3 {
        if self == o {
            return Mat3::ID;
        }
        if self == Gamut::Xyz || o == Gamut::Xyz {
            // (XYZ says its colours as they are: what is white in it is no white of a gamut that is adapted)
            return o.to_xyz().inverse().mul(&self.to_xyz());
        }
        let aces = |g: Gamut| matches!(g, Gamut::Ap0 | Gamut::Ap1);
        let cat = if (aces(self) && o.cat02()) || (aces(o) && self.cat02()) { cat02 } else { bradford };
        o.to_xyz().inverse().mul(&cat(self.white(), o.white())).mul(&self.to_xyz())
    }
    /// Sony, ARRI, Canon, DJI and Blackmagic  5).
    fn cat02(self) -> bool {
        use Gamut::*;
        match self {
            // one of one's own that is the same
            Own(i) => [SGamut3, SGamut3Cine, Awg3, Awg4, CinemaGamut, DGamut, DGamut2, BmdWide5].iter().any(|g| g.primaries() == crate::own::primaries(i)),
            _ => matches!(self, SGamut3 | SGamut3Cine | Awg3 | Awg4 | CinemaGamut | DGamut | DGamut2 | BmdWide5),
        }
    }
    /// Relative luminance weights.
    pub fn luma(self) -> [f64; 3] {
        self.to_xyz().row(1)
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ColorSpace {
    pub gamut: Gamut,
    pub tf: Transfer,
}
impl ColorSpace {
    pub fn scene_referred(self) -> bool {
        self.tf.scene_referred()
    }
    /// Code value of scene mid grey (0.18) in this space.
    pub fn mid_grey(self) -> f64 {
        self.tf.encode(0.18)
    }
    /// f64 reference conversion of one code value triple (no tone mapping).
    pub fn convert(self, o: ColorSpace, v: [f64; 3]) -> [f64; 3] {
        let l = v.map(|x| self.tf.decode(x));
        self.gamut.to(o.gamut).apply(l).map(|x| o.tf.encode(x))
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
pub enum Category {
    Camera,
    Working,
    Display,
    Linear,
}
#[derive(Copy, Clone, Debug)]
pub struct SpaceDef {
    pub id: &'static str,
    pub name: &'static str,
    pub space: ColorSpace,
    pub cat: Category,
    pub vendor: &'static str,
}
impl SpaceDef {
    /// The name in Chinese, where it has words.
    pub fn zh(&self) -> &'static str {
        match self.id {
            "dlogm" => "DJI D-Log M（近似）",
            _ => self.name,
        }
    }
}
const fn d(id: &'static str, name: &'static str, gamut: Gamut, tf: Transfer, cat: Category, vendor: &'static str) -> SpaceDef {
    SpaceDef { id, name, space: ColorSpace { gamut, tf }, cat, vendor }
}
use Category::*;
pub const SPACES: &[SpaceDef] = &[
    d("slog3-sgamut3cine", "Sony S-Log3 / S-Gamut3.Cine", Gamut::SGamut3Cine, Transfer::SLog3, Camera, "Sony"),
    d("slog3-sgamut3", "Sony S-Log3 / S-Gamut3", Gamut::SGamut3, Transfer::SLog3, Camera, "Sony"),
    d("slog2-sgamut", "Sony S-Log2 / S-Gamut", Gamut::SGamut3, Transfer::SLog2, Camera, "Sony"),
    d("nlog", "Nikon N-Log / N-Gamut", Gamut::Rec2020, Transfer::NLog, Camera, "Nikon"),
    d("dlogm", "DJI D-Log M (approximation)", Gamut::DLogM, Transfer::DLogM, Camera, "DJI"),
    d("dlog-dgamut", "DJI D-Log / D-Gamut", Gamut::DGamut, Transfer::DLog, Camera, "DJI"),
    d("dlog2", "DJI D-Log2 / D-Gamut2", Gamut::DGamut2, Transfer::DLog2, Camera, "DJI"),
    d("applelog", "Apple Log / Rec.2020", Gamut::Rec2020, Transfer::AppleLog, Camera, "Apple"),
    d("applelog2", "Apple Log 2 / Apple Wide Gamut", Gamut::AppleWide, Transfer::AppleLog, Camera, "Apple"),
    d("clog2-cgamut", "Canon Log 2 / Cinema Gamut", Gamut::CinemaGamut, Transfer::CLog2, Camera, "Canon"),
    d("clog3-cgamut", "Canon Log 3 / Cinema Gamut", Gamut::CinemaGamut, Transfer::CLog3, Camera, "Canon"),
    d("clog3-rec2020", "Canon Log 3 / Rec.2020", Gamut::Rec2020, Transfer::CLog3, Camera, "Canon"),
    d("clog-cgamut", "Canon Log / Cinema Gamut", Gamut::CinemaGamut, Transfer::CLog, Camera, "Canon"),
    d("vlog-vgamut", "Panasonic V-Log / V-Gamut", Gamut::VGamut, Transfer::VLog, Camera, "Panasonic"),
    d("flog", "Fujifilm F-Log / F-Gamut", Gamut::Rec2020, Transfer::FLog, Camera, "Fujifilm"),
    d("flog2", "Fujifilm F-Log2 / F-Gamut", Gamut::Rec2020, Transfer::FLog2, Camera, "Fujifilm"),
    d("flog2c", "Fujifilm F-Log2 C / F-Gamut C", Gamut::FGamutC, Transfer::FLog2, Camera, "Fujifilm"),
    d("logc3-awg3", "ARRI LogC3 EI800 / AWG3", Gamut::Awg3, Transfer::LogC3, Camera, "ARRI"),
    d("logc4-awg4", "ARRI LogC4 / AWG4", Gamut::Awg4, Transfer::LogC4, Camera, "ARRI"),
    d("bmdfilm5", "Blackmagic Film Gen 5 / Wide Gamut", Gamut::BmdWide5, Transfer::BmdFilm5, Camera, "Blackmagic"),
    d("log3g10-rwg", "RED Log3G10 / RedWideGamutRGB", Gamut::RedWide, Transfer::Log3G10, Camera, "RED"),
    d("llog", "Leica L-Log / Rec.2020", Gamut::Rec2020, Transfer::LLog, Camera, "Leica"),
    d("protune", "GoPro Protune Flat", Gamut::Protune, Transfer::Protune, Camera, "GoPro"),
    d("gplog", "GoPro GP-Log", Gamut::Protune, Transfer::GpLog, Camera, "GoPro"),
    d("gplog2", "GoPro GP-Log2 / Rec.2020", Gamut::Rec2020, Transfer::GpLog2, Camera, "GoPro"),
    d("ilog", "Insta360 I-Log / Rec.2020", Gamut::Rec2020, Transfer::ILog, Camera, "Insta360"),
    d("samsunglog", "Samsung Log / Rec.2020", Gamut::Rec2020, Transfer::SamsungLog, Camera, "Samsung"),
    d("milog", "Xiaomi Mi-Log / Rec.2020", Gamut::Rec2020, Transfer::MiLog, Camera, "Xiaomi"),
    d("olog", "OPPO O-Log / Rec.2020", Gamut::Rec2020, Transfer::OLog, Camera, "OPPO"),
    d("olog2", "OPPO O-Log2 / Rec.2020", Gamut::Rec2020, Transfer::OLog2, Camera, "OPPO"),
    d("kinelog3", "Kinefinity KineLOG3 / Wide Gamut", Gamut::KineWide, Transfer::KineLog3, Camera, "Kinefinity"),
    d("hlg", "HLG / Rec.2020", Gamut::Rec2020, Transfer::Hlg, Camera, "BT.2100"),
    d("davinci-intermediate", "DaVinci Intermediate / DaVinci Wide Gamut", Gamut::DavinciWide, Transfer::DavinciIntermediate, Working, ""),
    d("acescct", "ACEScct / AP1", Gamut::Ap1, Transfer::ACEScct, Working, "ACES"),
    d("acescc", "ACEScc / AP1", Gamut::Ap1, Transfer::ACEScc, Working, "ACES"),
    d("cineon", "Cineon Film Log / Rec.709", Gamut::Rec709, Transfer::Cineon, Camera, "Kodak"),
    d("rec709", "Rec.709 Gamma 2.4 (BT.1886)", Gamut::Rec709, Transfer::Gamma24, Display, ""),
    d("rec709-g22", "Rec.709 Gamma 2.2", Gamut::Rec709, Transfer::Gamma22, Display, ""),
    d("srgb", "sRGB", Gamut::Rec709, Transfer::Srgb, Display, ""),
    d("rec709-scene", "Rec.709 Scene (camera OETF)", Gamut::Rec709, Transfer::Rec709Oetf, Display, ""),
    d("display-p3", "Display P3", Gamut::P3D65, Transfer::Srgb, Display, "Apple"),
    d("p3d65-g26", "P3-D65 Gamma 2.6", Gamut::P3D65, Transfer::Gamma26, Display, ""),
    d("p3d65-g24", "P3-D65 Gamma 2.4", Gamut::P3D65, Transfer::Gamma24, Display, ""),
    d("rec2020", "Rec.2020 Gamma 2.4", Gamut::Rec2020, Transfer::Gamma24, Display, ""),
    d("pq", "Rec.2100 PQ", Gamut::Rec2020, Transfer::Pq, Display, "BT.2100"),
    d("p3d65-pq", "P3-D65 PQ", Gamut::P3D65, Transfer::Pq, Display, ""),
    d("adobe-rgb", "Adobe RGB (1998)", Gamut::AdobeRgb, Transfer::Gamma22, Display, ""),
    d("dcdm", "DCDM X'Y'Z' (SMPTE ST 428-1)", Gamut::Xyz, Transfer::Dcdm, Display, "SMPTE"),
    d("linear-rec709", "Linear Rec.709", Gamut::Rec709, Transfer::Linear, Linear, ""),
    d("linear-rec2020", "Linear Rec.2020", Gamut::Rec2020, Transfer::Linear, Linear, ""),
    d("linear-p3d65", "Linear P3-D65", Gamut::P3D65, Transfer::Linear, Linear, ""),
    d("acescg", "ACEScg (linear AP1)", Gamut::Ap1, Transfer::Linear, Linear, "ACES"),
    d("aces2065-1", "ACES2065-1 (linear AP0)", Gamut::Ap0, Transfer::Linear, Linear, "ACES"),
];
/// Other names of spaces.
pub const ALIASES: &[(&str, &str)] = &[
    ("rec709-g24", "rec709"),
    ("bt709", "rec709"),
    ("slog3", "slog3-sgamut3cine"),
    ("s-log3", "slog3-sgamut3cine"),
    ("slog2", "slog2-sgamut"),
    ("n-log", "nlog"),
    ("dlog", "dlog-dgamut"),
    ("d-log", "dlog-dgamut"),
    ("d-log-m", "dlogm"),
    ("d-log m", "dlogm"),
    ("d-log2", "dlog2"),
    ("d-log 2", "dlog2"),
    ("vlog", "vlog-vgamut"),
    ("clog2", "clog2-cgamut"),
    ("clog3", "clog3-cgamut"),
    ("clog", "clog-cgamut"),
    ("logc3", "logc3-awg3"),
    ("logc4", "logc4-awg4"),
    ("apple-log", "applelog"),
    ("apple log", "applelog"),
    ("apple-log-2", "applelog2"),
    ("rec2020-hlg", "hlg"),
    ("rec2020-pq", "pq"),
    ("hdr10", "pq"),
    ("p3", "display-p3"),
    ("di", "davinci-intermediate"),
    ("linear-ap1", "acescg"),
    ("xyz", "dcdm"),
    ("dci-xyz", "dcdm"),
];
/// Every space that there is: those that Pounce has, and those of one's own.
pub fn spaces() -> Vec<&'static SpaceDef> {
    SPACES.iter().chain(crate::own::own_spaces()).collect()
}
/// A space by what it is.
pub fn space_def(s: ColorSpace) -> Option<&'static SpaceDef> {
    SPACES.iter().find(|d| d.space == s).or_else(|| crate::own::own_spaces().into_iter().find(|d| d.space == s))
}
pub fn find_space(id: &str) -> Option<&'static SpaceDef> {
    delivered(id).or_else(|| crate::own::find(&id.trim().to_ascii_lowercase()))
}
/// Gamuts that a curve can have in place of its own: "nlog+ap1" is the curve of N-Log on the primaries of ACES AP1 (camera RAW is developed so).
pub const GAMUTS: [(&str, Gamut, &str); 6] = [
    ("davinci-wide", Gamut::DavinciWide, "DaVinci Wide Gamut"),
    ("rec2020", Gamut::Rec2020, "Rec.2020"),
    ("p3-d65", Gamut::P3D65, "P3 D65"),
    ("sgamut3cine", Gamut::SGamut3Cine, "S-Gamut3.Cine"),
    ("ap1", Gamut::Ap1, "ACES AP1"),
    ("ap0", Gamut::Ap0, "ACES AP0"),
];
/// The space of a curve and a gamut apart; one that has that gamut by itself is itself.
fn apart(id: &str) -> Option<&'static SpaceDef> {
    let (curve, gamut) = id.split_once('+')?;
    let base = SPACES.iter().find(|s| s.id == curve)?;
    let g = GAMUTS.iter().find(|g| g.0 == gamut)?;
    if base.space.gamut == g.1 {
        return Some(base);
    }
    // (as many as there are curves and gamuts, each made once)
    static MADE: std::sync::Mutex<Vec<&'static SpaceDef>> = std::sync::Mutex::new(vec![]);
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = made.iter().find(|s| s.id == id) {
        return Some(s);
    }
    let s: &'static SpaceDef = Box::leak(Box::new(SpaceDef { id: Box::leak(id.to_string().into_boxed_str()), name: Box::leak(format!("{} · {}", base.name, g.2).into_boxed_str()), space: ColorSpace { gamut: g.1, tf: base.space.tf }, cat: base.cat, vendor: base.vendor }));
    made.push(s);
    Some(s)
}
/// One that Pounce has.
pub fn delivered(id: &str) -> Option<&'static SpaceDef> {
    let id = id.trim().to_ascii_lowercase();
    let known = |id: &str| {
        let id = ALIASES.iter().find(|a| a.0 == id).map_or(id, |a| a.1);
        SPACES.iter().find(|s| s.id == id)
    };
    // "rec709_g24", "slog3_sgamut3cine"
    known(&id).or_else(|| known(&id.replace('_', "-"))).or_else(|| apart(&id))
}
/// Registry lookup (of a curve without a formula: what stands in for it), falling back to Rec.709.
pub fn space(id: &str) -> ColorSpace {
    crate::input_space(id).map(|s| s.space).unwrap_or(ColorSpace { gamut: Gamut::Rec709, tf: Transfer::Gamma24 })
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A curve and a gamut apart: the light is the same, its primaries are the other ones; what is neutral stays so.
    #[test]
    fn a_curve_and_a_gamut_apart() {
        for curve in ["davinci-intermediate", "nlog", "slog3-sgamut3cine", "acescct", "linear-rec2020"] {
            let own = space(curve);
            for (g, gamut, _) in GAMUTS {
                let id = format!("{curve}+{g}");
                let d = find_space(&id).unwrap_or_else(|| panic!("{id}"));
                assert_eq!((d.space.gamut, d.space.tf), (gamut, own.tf), "{id}");
                assert_eq!(d.id == curve, own.gamut == gamut, "{id} is {}", d.id);
                assert!(std::ptr::eq(d, find_space(&id.to_uppercase()).unwrap()));
                for light in [[0.18; 3], [0.9, 0.2, 0.05], [0.02, 0.3, 0.6]] {
                    // a colour that every gamut holds
                    let x = Gamut::Rec709.to(own.gamut).apply(light).map(|v| own.tf.encode(v));
                    let y = own.convert(d.space, x);
                    // (a camera whose transform for ACES is made with CAT02 comes back by the way it went: the white of ACES is another one by Bradford)
                    let way = if own.gamut.cat02() != d.space.gamut.cat02() { Gamut::Rec709.to(own.gamut).inverse().mul(&d.space.gamut.to(own.gamut)) } else { d.space.gamut.to(Gamut::Rec709) };
                    let back = way.apply(y.map(|v| d.space.tf.decode(v)));
                    assert!((0..3).all(|i| (back[i] - light[i]).abs() < 1e-6), "{id}: {back:?}");
                }
                let n = d.space.convert(own, [d.space.tf.encode(0.18); 3]);
                assert!((n[0] - n[1]).abs() < 1e-6 && (n[1] - n[2]).abs() < 1e-6, "{id}: {n:?}");
            }
        }
        for none in ["nlog+", "+ap1", "nlog+xyz", "xyz+ap1", "nlog+ap1+ap0", "nlog ap1"] {
            assert!(find_space(none).is_none(), "{none}");
        }
        // they are no entries of the list that is chosen from
        assert!(spaces().iter().all(|s| !s.id.contains('+')));
    }
    /// XYZ (ITU-T H.273 Table 2, value 10) is converted as its colours are: the matrix is that of the primaries alone (RP 177), the white of D65 in
    /// it is the white of Rec.709 and of P3-D65, the white of DCI (x 0.314, y 0.351) that of P3-DCI, and no white is adapted on the way, also not to
    /// ACES; there and back is the same.
    #[test]
    fn xyz_is_absolute() {
        let near = |a: [f64; 3], b: [f64; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-9);
        assert!(near(Gamut::Xyz.to_xyz().apply([0.3, 0.5, 0.7]), [0.3, 0.5, 0.7]));
        for (g, w) in [(Gamut::Rec709, D65), (Gamut::P3D65, D65), (Gamut::Rec2020, D65), (Gamut::P3Dci, DCI), (Gamut::Ap0, D60), (Gamut::Ap1, D60)] {
            assert!(near(Gamut::Xyz.to(g).apply(white_xyz(w)), [1.0; 3]), "{g:?}");
            assert!(near(Gamut::Xyz.to(g).mul(&g.to(Gamut::Xyz)).apply([0.2, 0.9, 0.4]), [0.2, 0.9, 0.4]), "{g:?}");
            assert!(near(g.to(Gamut::Xyz).apply([0.25, 0.5, 0.75]), g.to_xyz().apply([0.25, 0.5, 0.75])), "{g:?}");
        }
        // the white of D65 is no white in ACES: it is not adapted
        let w = Gamut::Xyz.to(Gamut::Ap0).apply(white_xyz(D65));
        assert!((w[0] - w[2]).abs() > 0.02, "{w:?}");
        // the space of it: X'Y'Z' of ST 428-1, read as a display's encoding
        let d = find_space("dcdm").unwrap();
        assert_eq!((d.space.gamut, d.space.tf, d.cat), (Gamut::Xyz, Transfer::Dcdm, Category::Display));
        assert_eq!(find_space("XYZ").unwrap().id, "dcdm");
    }
    #[test]
    fn registry() {
        let mut ids: Vec<_> = SPACES.iter().map(|s| s.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), SPACES.len());
        assert_eq!(find_space("S-Log3").unwrap().id, "slog3-sgamut3cine");
        // nobody publishes it: its name says so, in both languages
        let m = find_space("dlogm").unwrap();
        assert_eq!((m.name, m.zh()), ("DJI D-Log M (approximation)", "DJI D-Log M（近似）"));
        for s in SPACES {
            // neutral stays neutral through any conversion
            let v = s.space.convert(space("davinci-intermediate"), [s.space.mid_grey(); 3]);
            if s.space.scene_referred() {
                assert!((v[0] - v[1]).abs() < 1e-4 && (v[1] - v[2]).abs() < 1e-4, "{} {v:?}", s.id);
                assert!((v[0] - 0.336043).abs() < 2e-3, "{} {v:?}", s.id)
            }
        }
    }
}
