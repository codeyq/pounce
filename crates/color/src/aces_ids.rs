//! Names that the ACES project gives transforms (transform ids), and what they are here: inputs of cameras, output transforms, the gamut compression, the ways into the
//! spaces that corrections work in. ACES Metadata Files are made of them (`pn_interchange::amf`). Source: the registry of github.com/aces-aswf/aces-amf
//! (packages/aces-transforms/…/data/aces_transforms.json, Apache License 2.0, Copyright Contributors to the ACES Project); tests/aces_ids.txt has its names.
use crate::aces_outputs::{self, Output};

/// What every transform id begins with, and what one of ACES 2.0 does.
const ROOT: &str = "urn:ampas:aces:transformId:";
pub const URN: &str = "urn:ampas:aces:transformId:v2.0:";
/// Space, name of its transform into ACES2065-1 (ACES 2.0), names of the same in ACES 1.x.
const INPUTS: &[(&str, &str, &[&str])] = &[
    ("slog3-sgamut3cine", "CSC.Sony.SLog3_SGamut3Cine_to_ACES", &["ACEScsc.Academy.SLog3_SGamut3Cine_to_ACES", "IDT.Sony.SLog3_SGamut3Cine"]),
    ("slog3-sgamut3", "CSC.Sony.SLog3_SGamut3_to_ACES", &["ACEScsc.Academy.SLog3_SGamut3_to_ACES", "IDT.Sony.SLog3_SGamut3"]),
    ("dlog-dgamut", "CSC.DJI.DLog_DGamut_to_ACES", &[]),
    ("applelog", "CSC.Apple.AppleLog_BT2020_to_ACES", &["IDT.Apple.AppleLog_BT2020"]),
    ("logc3-awg3", "CSC.Arri.LogC3_to_ACES", &["ACEScsc.Academy.LogC_EI800_AWG_to_ACES", "IDT.ARRI.Alexa-v3-logC-EI800"]),
    ("logc4-awg4", "CSC.Arri.LogC4_to_ACES", &["IDT.ARRI.ARRI-LogC4"]),
    ("bmdfilm5", "CSC.Blackmagic.BMDFilm_WideGamut_Gen5_to_ACES", &["ACEScsc.Academy.BMDFilm_WideGamut_Gen5_to_ACES", "IDT.BlackmagicDesign.BMDFilm_WideGamut_Gen5"]),
    ("clog2-cgamut", "CSC.Canon.CLog2_CGamut_to_ACES", &["ACEScsc.Academy.CLog2_CGamut_to_ACES"]),
    ("clog3-cgamut", "CSC.Canon.CLog3_CGamut_to_ACES", &["ACEScsc.Academy.CLog3_CGamut_to_ACES"]),
    ("clog3-rec2020", "CSC.Canon.CLog3_BT2020_to_ACES", &[]),
    ("vlog-vgamut", "CSC.Panasonic.VLog_VGamut_to_ACES", &["ACEScsc.Academy.VLog_VGamut_to_ACES"]),
    ("log3g10-rwg", "CSC.Red.Log3G10_RWG_to_ACES", &["ACEScsc.Academy.Log3G10_RWG_to_ACES"]),
    ("acescct", "CSC.Academy.ACEScct_to_ACES", &["ACEScsc.Academy.ACEScct_to_ACES"]),
    ("acescc", "CSC.Academy.ACEScc_to_ACES", &["ACEScsc.Academy.ACEScc_to_ACES"]),
    ("acescg", "CSC.Academy.ACEScg_to_ACES", &["ACEScsc.Academy.ACEScg_to_ACES"]),
    ("aces2065-1", "CSC.Academy.Unity", &[]),
];
/// Inputs that another one is nearly: the same curve, or the same camera at another light or sensitivity. (what a name begins with, the space)
const NEAR: &[(&str, &str)] = &[
    ("IDT.Sony.Venice_SLog3_SGamut3Cine", "slog3-sgamut3cine"),
    ("CSC.Sony.Venice_SLog3_SGamut3Cine_to_ACES", "slog3-sgamut3cine"),
    ("ACEScsc.Academy.SLog3_Venice_SGamut3Cine_to_ACES", "slog3-sgamut3cine"),
    ("IDT.Sony.Venice_SLog3_SGamut3", "slog3-sgamut3"),
    ("CSC.Sony.Venice_SLog3_SGamut3_to_ACES", "slog3-sgamut3"),
    ("ACEScsc.Academy.SLog3_Venice_SGamut3_to_ACES", "slog3-sgamut3"),
    ("IDT.ARRI.Alexa-v3-logC-EI", "logc3-awg3"),
    ("IDT.Canon.CanonLog2_CinemaGamut", "clog2-cgamut"),
    ("IDT.Canon.CanonLog3_CinemaGamut", "clog3-cgamut"),
    ("IDT.Canon.CanonLog3_BT2020", "clog3-rec2020"),
];
/// The reference gamut compression, in ACES 2.0 and in 1.3.
const COMPRESSION: [&str; 2] = ["Look.Academy.ReferenceGamutCompress", "LMT.Academy.ReferenceGamutCompress"];
/// Outputs of `aces_outputs` and the names of their transforms, without what is the same of all. One of them (HLG in all of Rec.2100) has none.
const OUTPUTS: &[(&str, &str)] = &[
    ("rec709", "Rec709-D65_100nit_in_Rec709-D65_BT1886"),
    ("rec709-g22", "Rec709-D65_100nit_in_Rec709-D65_Gamma2pt2"),
    ("srgb", "Rec709-D65_100nit_in_Rec709-D65_sRGB-Piecewise"),
    ("display-p3", "P3-D65_100nit_in_P3-D65_sRGB-Piecewise"),
    ("display-p3-rec709", "Rec709-D65_100nit_in_P3-D65_sRGB-Piecewise"),
    ("p3d65-g26", "P3-D65_48nit_in_P3-D65_Gamma2pt6"),
    ("p3d65-g26-rec709", "Rec709-D65_48nit_in_P3-D65_Gamma2pt6"),
    ("pq-500-p3", "P3-D65_500nit_in_Rec2100-D65_ST2084"),
    ("pq-1000-p3", "P3-D65_1000nit_in_Rec2100-D65_ST2084"),
    ("pq-2000-p3", "P3-D65_2000nit_in_Rec2100-D65_ST2084"),
    ("pq-4000-p3", "P3-D65_4000nit_in_Rec2100-D65_ST2084"),
    ("pq-500", "Rec2100-D65_500nit_in_Rec2100-D65_ST2084"),
    ("pq-1000", "Rec2100-D65_1000nit_in_Rec2100-D65_ST2084"),
    ("pq-2000", "Rec2100-D65_2000nit_in_Rec2100-D65_ST2084"),
    ("pq-4000", "Rec2100-D65_4000nit_in_Rec2100-D65_ST2084"),
    ("hlg-1000-p3", "P3-D65_1000nit_in_Rec2100-D65_HLG"),
    ("p3d65-pq-500", "P3-D65_500nit_in_P3-D65_ST2084"),
    ("p3d65-pq-1000", "P3-D65_1000nit_in_P3-D65_ST2084"),
    ("p3d65-pq-2000", "P3-D65_2000nit_in_P3-D65_ST2084"),
    ("p3d65-pq-4000", "P3-D65_4000nit_in_P3-D65_ST2084"),
];
/// Output transforms of ACES 1.x by the display that they are made for, and the output that stands in: that of ACES 2.0 for the same one.
const OLD: &[(&str, &str)] = &[
    ("ODT.Academy.Rec709_100nits_dim", "rec709"),
    ("ODT.Academy.Rec709_D60sim_100nits_dim", "rec709"),
    ("ODT.Academy.RGBmonitor_100nits_dim", "srgb"),
    ("ODT.Academy.RGBmonitor_D60sim_100nits_dim", "srgb"),
    ("ODT.Academy.DisplayP3_dim", "display-p3"),
    ("ODT.Academy.DisplayP3_D60sim_dim", "display-p3"),
    ("ODT.Academy.P3D65_48nits", "p3d65-g26"),
    ("ODT.Academy.P3D65_D60sim_48nits", "p3d65-g26"),
    ("ODT.Academy.P3D60_48nits", "p3d65-g26"),
    ("ODT.Academy.P3D65_Rec709limited_48nits", "p3d65-g26-rec709"),
    ("ODT.Academy.P3D65_709limit_48nits", "p3d65-g26-rec709"),
    ("RRTODT.Academy.Rec2020_1000nits_15nits_ST2084", "pq-1000"),
    ("RRTODT.Academy.Rec2020_2000nits_15nits_ST2084", "pq-2000"),
    ("RRTODT.Academy.Rec2020_4000nits_15nits_ST2084", "pq-4000"),
    ("RRTODT.Academy.Rec2020_1000nits_15nits_HLG", "hlg-1000-p3"),
    ("RRTODT.Academy.P3D65_1000nits_15nits_ST2084", "p3d65-pq-1000"),
    ("RRTODT.Academy.P3D65_2000nits_15nits_ST2084", "p3d65-pq-2000"),
    ("RRTODT.Academy.P3D65_4000nits_15nits_ST2084", "p3d65-pq-4000"),
];
/// A transform id without what it begins with, and without its version at the end (".a2.v1", ".a1.0.3").
fn plain(id: &str) -> &str {
    let id = id.trim();
    let id = id.strip_prefix(ROOT).map_or(id, |x| x.split_once(':').map_or(x, |y| y.1));
    ["1", "2"].iter().find_map(|n| id.find(&format!(".a{n}."))).map_or(id, |i| &id[..i])
}
/// What a transform is here, and whether it is another one that stands in for it.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Found<T> {
    pub is: T,
    pub stands_in: bool,
}
/// The space that an input transform is for: that of a camera, or the display whose pictures an inverse output transform takes back.
pub fn input(id: &str) -> Option<Found<&'static str>> {
    let id = plain(id);
    if let Some(x) = INPUTS.iter().find(|x| x.1 == id || x.2.contains(&id)) {
        return Some(Found { is: x.0, stands_in: false });
    }
    if let Some(o) = id.strip_prefix("Inv").and_then(output) {
        return Some(Found { is: o.is.space, stands_in: o.stands_in });
    }
    NEAR.iter().find(|x| id.starts_with(x.0)).map(|x| Found { is: x.1, stands_in: true })
}
/// The transform id of a space into ACES2065-1: of a camera, or of a display's pictures the output transform the other way. None: the ACES project has none for it.
pub fn input_id(space: &str) -> Option<String> {
    let camera = INPUTS.iter().find(|x| x.0 == space).map(|x| x.1.to_string());
    let shown = || OUTPUTS.iter().find(|x| aces_outputs::output(x.0).is_some_and(|o| o.space == space && matches!(o.peak, 100.0 | 1000.0))).map(|x| format!("InvOutput.Academy.{}", x.1));
    camera.or_else(shown).map(|x| format!("{URN}{x}.a2.v1"))
}
/// The transform ids of the way from ACES2065-1 into a space of work and back.
pub fn working_ids(space: &str) -> Option<[String; 2]> {
    let back = input_id(space).filter(|_| matches!(space, "acescct" | "acescc" | "acescg"))?;
    let name = plain(&back).strip_prefix("CSC.Academy.")?.strip_suffix("_to_ACES")?;
    Some([format!("{URN}CSC.Academy.ACES_to_{name}.a2.v1"), back])
}
/// The space that a transform leads into from ACES2065-1, or out of.
pub fn working(id: &str) -> Option<&'static str> {
    // ("…ACES_to_X" is the way into what "…X_to_ACES" comes out of)
    let name = plain(id);
    let turned = name.rsplit_once('.').and_then(|(vendor, n)| Some(format!("{vendor}.{}_to_ACES", n.strip_prefix("ACES_to_")?)));
    input(turned.as_deref().unwrap_or(name)).filter(|f| !f.stands_in && crate::find_space(f.is).is_some_and(|s| s.space.scene_referred())).map(|f| f.is)
}
/// The transform id of an output.
pub fn output_id(o: &Output) -> Option<String> {
    OUTPUTS.iter().find(|x| x.0 == o.id).map(|x| format!("{URN}Output.Academy.{}.a2.v1", x.1))
}
/// The output that a transform is. Transforms of ACES 1.x, and those with the white of D60, have the one of ACES 2.0 for the same display in their place.
pub fn output(id: &str) -> Option<Found<&'static Output>> {
    let id = plain(id);
    let of = |name: &str| aces_outputs::output(name);
    let named = |name: &str| OUTPUTS.iter().find(|x| x.1 == name).and_then(|x| of(x.0));
    if let Some(name) = id.strip_prefix("Output.Academy.") {
        return match named(name) {
            Some(is) => Some(Found { is, stands_in: false }),
            None => named(&name.replacen("-D60_", "-D65_", 1)).map(|is| Found { is, stands_in: true }),
        };
    }
    OLD.iter().find(|x| x.0 == id).and_then(|x| of(x.1)).map(|is| Found { is, stands_in: true })
}
/// The reference gamut compression, whatever version names it.
pub fn is_compression(id: &str) -> bool {
    COMPRESSION.contains(&plain(id))
}
pub fn compression_id() -> String {
    format!("{URN}{}.a2.v1", COMPRESSION[0])
}
#[cfg(test)]
mod tests {
    use super::*;
    fn all() -> Vec<&'static str> {
        include_str!("../tests/aces_ids.txt").lines().filter(|l| !l.starts_with('#')).collect()
    }
    fn known(id: &str) -> bool {
        all().contains(&id.strip_prefix(ROOT).unwrap())
    }
    /// Every name that is written is one of the registry, and every one that is read is what it is called.
    #[test]
    fn every_name_is_one_of_the_registry() {
        assert!(all().len() > 250);
        for (s, _, old) in INPUTS {
            let id = input_id(s).unwrap();
            assert!(crate::find_space(s).is_some_and(|d| d.id == *s) && known(&id), "{id}");
            assert_eq!(input(&id), Some(Found { is: *s, stands_in: false }));
            for o in *old {
                assert!(all().iter().any(|x| plain(x.split_once(':').unwrap().1) == *o), "{o}");
                assert_eq!(input(&format!("{ROOT}v1.5:{o}.a1.v1")).unwrap().is, *s);
            }
        }
        for (begins, space) in NEAR {
            let of: Vec<_> = all().into_iter().filter(|x| x.split_once(':').unwrap().1.starts_with(begins) && x.contains("Cine") == begins.contains("Cine")).collect();
            assert!(!of.is_empty(), "{begins}");
            assert!(of.iter().all(|x| input(&format!("{ROOT}{x}")).unwrap().is == *space), "{of:?}");
        }
        for (o, _) in OUTPUTS {
            let x = aces_outputs::output(o).unwrap();
            let id = output_id(x).unwrap();
            assert!(known(&id), "{id}");
            assert_eq!(output(&id), Some(Found { is: x, stands_in: false }));
            // pictures made by it are read as those of its display
            assert_eq!(input(&id.replace(":Output.", ":InvOutput.")).unwrap(), Found { is: x.space, stands_in: false });
            assert!(known(&id.replace(":Output.", ":InvOutput.")));
            let back = input_id(x.space).unwrap();
            assert!(known(&back) && input(&back) == Some(Found { is: x.space, stands_in: false }), "{back}");
        }
        assert!(input_id("rec709").unwrap().ends_with(":InvOutput.Academy.Rec709-D65_100nit_in_Rec709-D65_BT1886.a2.v1"));
        assert!(["nlog", "dlogm", "flog2"].iter().all(|s| input_id(s).is_none()));
        let none: Vec<_> = aces_outputs::OUTPUTS.iter().filter(|o| output_id(o).is_none()).map(|o| o.id).collect();
        assert_eq!(none, ["hlg-1000"]);
        for (old, new) in OLD {
            assert!(aces_outputs::output(new).is_some() && all().iter().any(|x| plain(x.split_once(':').unwrap().1) == *old), "{old}");
        }
        assert!(known(&compression_id()) && is_compression(&compression_id()) && is_compression(&format!("{ROOT}v1.5:LMT.Academy.ReferenceGamutCompress.a1.v1.0")));
    }
    /// Of the outputs that the registry has (ACES 2.0 and 1.3) those that a Rec.709, P3 or Rec.2100 display shows are found.
    #[test]
    fn most_outputs_of_the_registry_are_found() {
        let mut not = vec![];
        for x in all().into_iter().filter(|x| ["v2.0:Output.", "v1.5:ODT.", "v1.5:RRTODT."].iter().any(|b| x.starts_with(b))) {
            match output(&format!("{ROOT}{x}")) {
                None => not.push(x),
                Some(f) => {
                    let white = x.starts_with("v1.5") || x.contains("-D60_");
                    assert_eq!(f.stands_in, white, "{x}");
                    let peak = x.split("nit").next().unwrap().rsplit('_').next().unwrap().parse().unwrap_or(100.0f32);
                    assert!(f.is.peak == peak || peak < 109.0 && f.is.peak == 100.0, "{x}: {:?}", f.is);
                }
            }
        }
        println!("{not:#?}");
        assert!(not.iter().all(|x| ["XYZ", "DCDM", "DCI", "108", "Rec2020_", "100nit_in_P3-D65_ST2084", "100nit_in_Rec2100-D65_ST2084", "100nit_in_P3-D65_Gamma2pt2", "1000nit_in_P3-D65_sRGB"].iter().any(|w| x.contains(w))), "{not:?}");
    }
    #[test]
    fn ways_into_spaces_of_work() {
        for s in ["acescct", "acescc", "acescg"] {
            let [to, from] = working_ids(s).unwrap();
            assert!(known(&to) && known(&from) && working(&to) == Some(s) && working(&from) == Some(s), "{to} {from}");
        }
        assert_eq!(working(&format!("{ROOT}v1.5:ACEScsc.Academy.ACES_to_ACEScct.a1.0.3")), Some("acescct"));
        assert_eq!(working(&format!("{ROOT}v1.5:ACEScsc.Academy.ACES_to_LogC_EI800_AWG.a1.1.0")), Some("logc3-awg3"));
        assert!(working_ids("slog3-sgamut3cine").is_none() && working("x").is_none() && input("urn:ampas:aces:transformId:v1.5:IDT.Acme.Camera.a1.v1").is_none());
        assert!(output("urn:ampas:aces:transformId:v1.5:RRTODT.Acme.HDRODT.a1.v3").is_none());
    }
}
