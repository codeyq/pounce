//! Colour management of OpenFX 1.5 (ofxColour.h): the names of colourspaces of the native config `ofx-native-v1.5_aces-v1.3_ocio-v2.3` (its header
//! `ofx-native-v1.5_aces-v1.3_ocio-v2.3.h`, BSD-3-Clause, OpenFX) as the spaces of Pounce that they describe, by the gamut and the encoding that the
//! header names for each. Pounce offers the core style: every core space that Pounce has, and the camera spaces of the full one that it has as well.
use pn_color::{ColorSpace, Gamut, Transfer};

/// What a name of the config is in Pounce. None: Pounce has no such space (gamma 1.8, CIE XYZ, Canon's spaces adapted to D55).
pub fn space(name: &str) -> Option<ColorSpace> {
    use Gamut as G;
    use Transfer as T;
    let s = |gamut, tf| Some(ColorSpace { gamut, tf });
    match name {
        "srgb_display" | "srgb_tx" | "color_picking" | "matte_paint" | "texture_paint" => s(G::Rec709, T::Srgb),
        "displayp3_display" | "srgb_encoded_p3d65_tx" => s(G::P3D65, T::Srgb),
        "rec1886_rec709_display" | "g24_rec709_tx" => s(G::Rec709, T::Gamma24),
        "rec1886_rec2020_display" => s(G::Rec2020, T::Gamma24),
        "g22_rec709_tx" => s(G::Rec709, T::Gamma22),
        "g22_ap1_tx" => s(G::Ap1, T::Gamma22),
        "srgb_encoded_ap1_tx" => s(G::Ap1, T::Srgb),
        "p3d65_display" => s(G::P3D65, T::Gamma26),
        "rec2100_pq_display" | "ofx_display_hdr" => s(G::Rec2020, T::Pq),
        "st2084_p3d65_display" => s(G::P3D65, T::Pq),
        "rec2100_hlg_display" => s(G::Rec2020, T::Hlg),
        "ofx_display_sdr" => s(G::Rec709, T::Gamma24),
        "ACES2065-1" | "aces_interchange" => s(G::Ap0, T::Linear),
        "ACEScg" | "scene_linear" => s(G::Ap1, T::Linear),
        "ACEScct" | "compositing_log" | "color_timing" | "ofx_scene_log" => s(G::Ap1, T::ACEScct),
        "ACEScc" => s(G::Ap1, T::ACEScc),
        "lin_rec709_srgb" => s(G::Rec709, T::Linear),
        "lin_rec2020" => s(G::Rec2020, T::Linear),
        "lin_p3d65" => s(G::P3D65, T::Linear),
        "arri_logc3_ei800" => s(G::Awg3, T::LogC3),
        "lin_arri_wide_gamut_3" => s(G::Awg3, T::Linear),
        "arri_logc4" => s(G::Awg4, T::LogC4),
        "lin_arri_wide_gamut_4" => s(G::Awg4, T::Linear),
        "slog3_sgamut3" => s(G::SGamut3, T::SLog3),
        "slog3_sgamut3cine" => s(G::SGamut3Cine, T::SLog3),
        "lin_sgamut3" => s(G::SGamut3, T::Linear),
        "lin_sgamut3cine" => s(G::SGamut3Cine, T::Linear),
        "vlog_vgamut" => s(G::VGamut, T::VLog),
        "lin_vgamut" => s(G::VGamut, T::Linear),
        "log3g10_redwidegamutrgb" => s(G::RedWide, T::Log3G10),
        "lin_redwidegamutrgb" => s(G::RedWide, T::Linear),
        "bmdfilm_widegamut_gen5" => s(G::BmdWide5, T::BmdFilm5),
        "lin_bmd_widegamut_gen5" => s(G::BmdWide5, T::Linear),
        "davinci_intermediate_widegamut" => s(G::DavinciWide, T::DavinciIntermediate),
        "lin_davinci_widegamut" => s(G::DavinciWide, T::Linear),
        _ => None,
    }
}
/// The space of a picture that a plug-in gives while Pounce works in `working`; a generic one is what `choose` makes of it. None: Pounce has no such space.
pub fn given(name: &str, working: ColorSpace) -> Option<ColorSpace> {
    generic(name, working).or_else(|| space(name))
}
/// A space that is said without a gamut: that of `working`.
fn generic(name: &str, working: ColorSpace) -> Option<ColorSpace> {
    (name == "ofx_scene_linear").then_some(ColorSpace { gamut: working.gamut, tf: Transfer::Linear })
}
/// Data that is no colour: given as it is.
pub fn raw(name: &str) -> bool {
    matches!(name, "ofx_raw" | "Raw" | "data")
}
/// The name of a space of Pounce, where the config has one (the first of `space` that makes it).
pub fn name(s: ColorSpace) -> Option<&'static str> {
    NAMES.iter().copied().find(|n| space(n) == Some(s))
}
/// Every name that `space` knows, in the order in which one is chosen for a space.
pub const NAMES: &[&str] = &[
    "ACEScg", "ACES2065-1", "ACEScct", "ACEScc", "lin_rec709_srgb", "lin_rec2020", "lin_p3d65", "srgb_tx", "srgb_display", "displayp3_display", "rec1886_rec709_display",
    "rec1886_rec2020_display", "g22_rec709_tx", "g22_ap1_tx", "srgb_encoded_ap1_tx", "p3d65_display", "rec2100_pq_display", "st2084_p3d65_display", "rec2100_hlg_display",
    "arri_logc3_ei800", "lin_arri_wide_gamut_3", "arri_logc4", "lin_arri_wide_gamut_4", "slog3_sgamut3", "slog3_sgamut3cine", "lin_sgamut3", "lin_sgamut3cine", "vlog_vgamut",
    "lin_vgamut", "log3g10_redwidegamutrgb", "lin_redwidegamutrgb", "bmdfilm_widegamut_gen5", "lin_bmd_widegamut_gen5", "davinci_intermediate_widegamut", "lin_davinci_widegamut",
];
/// What the host gives a clip that asks for `preferred` (in order) while Pounce works in `working`: the first that Pounce can make, a generic
/// one ("ofx_scene_linear") as such a space in the gamut that Pounce works in. None: the plug-in asked for nothing that Pounce has, or for raw
/// data: it gets the pictures as they are, in the working space.
pub fn choose(preferred: &[String], working: ColorSpace) -> Option<(String, ColorSpace)> {
    for p in preferred {
        if raw(p) {
            return None;
        }
        if let Some(g) = generic(p, working) {
            return Some((name(g).map_or_else(|| p.clone(), str::to_string), g));
        }
        if let Some(s) = space(p) {
            return Some((p.clone(), s));
        }
    }
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_are_the_spaces_they_say() {
        // every name of the list is a space, and the name of that space comes back for the first of them
        for n in NAMES {
            let s = space(n).unwrap_or_else(|| panic!("{n}"));
            assert!(name(s).is_some_and(|m| space(m) == Some(s)), "{n}");
        }
        assert_eq!(space("ACEScct"), Some(ColorSpace { gamut: Gamut::Ap1, tf: Transfer::ACEScct }));
        assert_eq!(space("g18_rec709_tx"), None);
        let w = ColorSpace { gamut: Gamut::Rec2020, tf: Transfer::Linear };
        assert_eq!(choose(&["g18_rec709_tx".into(), "ACEScct".into()], w).map(|x| x.0), Some("ACEScct".to_string()));
        assert_eq!(choose(&["ofx_scene_linear".into()], w).map(|x| x.0), Some("lin_rec2020".to_string()));
        assert_eq!(choose(&["ofx_raw".into(), "ACEScg".into()], w), None);
    }
}
