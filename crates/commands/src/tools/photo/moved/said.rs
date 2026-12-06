//! What settings of Adobe's programs (`pn_interchange::crs`) are in settings of Pounce. Names and ranges are public (the sources stand there); what a number does to a
//! picture is described in words only (helpx.adobe.com, "Image tone and color"), so most scales are guesses: they are told in 
use super::*;
use pn_interchange::crs::{self, Settings};

/// What is not taken over, by the name that an answer has for it, in English and Chinese.
pub const NOT: [(&str, &str, &str); 15] = [
    ("profile", "camera profile or look", "相机配置文件或外观"),
    ("perspective", "perspective", "透视校正"),
    ("lens", "lens corrections by hand", "手动镜头校正"),
    ("spots", "healed and cloned places", "修复与仿制的位置"),
    ("red_eye", "red eyes", "红眼校正"),
    ("point_colour", "point colors", "点颜色"),
    ("calibration", "camera calibration", "相机校准"),
    ("blur", "lens blur", "镜头模糊"),
    ("fine", "fine settings of sharpening, noise, grain or grading", "锐化、降噪、颗粒或分级的细部设置"),
    ("less_sharp", "less sharpening than usual", "低于默认值的锐化"),
    ("masks", "masks of a kind that Pounce does not read", "无法读取的蒙版类型"),
    ("in_masks", "some settings within masks", "蒙版内的部分设置"),
    ("mirrored", "that it is mirrored", "镜像翻转"),
    ("hdr", "editing for HDR displays", "HDR 编辑模式"),
    ("of_one", "white balance and crop of a preset", "预设中的白平衡与裁剪"),
];
/// Values of a photo: theirs, ours (`photo op=edit`), and what one of theirs is of ours.
const ALIKE: [(&str, &str, f64); 11] = [
    ("Exposure2012", "exposure", 1.0),
    ("Contrast2012", "contrast", CONTRAST),
    ("Highlights2012", "highlights", 1.0),
    ("Shadows2012", "shadows", 1.0),
    ("Whites2012", "whites", 1.0),
    ("Blacks2012", "blacks", 1.0),
    ("Vibrance", "color_boost", 1.0),
    ("Saturation", "saturation", 1.0),
    ("Texture", "texture", 1.0),
    ("Clarity2012", "clarity", 1.0),
    ("Dehaze", "dehaze", 1.0),
];
/// Their most contrast bends a curve between black and white; ours is a straight factor of all tones.
const CONTRAST: f64 = 0.5;
/// Of the processes before 2012: theirs, what it is where nothing was done to camera RAW (to a picture: 0), ours, and what one is of it.
const BEFORE: [(&str, f64, &str, f64); 6] = [("Exposure", 0.0, "exposure", 1.0), ("Brightness", 50.0, "exposure", 0.01), ("Contrast", 25.0, "contrast", CONTRAST), ("HighlightRecovery", 0.0, "highlights", -1.0), ("FillLight", 0.0, "shadows", 1.0), ("Shadows", 5.0, "blacks", -1.0)];
/// Colours of the mixer, in the order of `values::COLOURS`.
const COLOURS: [&str; 8] = ["Red", "Orange", "Yellow", "Green", "Aqua", "Blue", "Purple", "Magenta"];

/// A crop as it is written: two corners of a rectangle that is turned, in shares of the picture as it is stored.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Crop {
    pub corners: [f64; 4],
    pub angle: f64,
}
#[derive(Clone, Debug, Default)]
pub(super) struct Said {
    /// Values of `photo op=edit`.
    pub values: Vec<(String, f64)>,
    /// Parameters of the node, and of effects: effect, parameter, value.
    pub node: Vec<(&'static str, [f32; 4])>,
    pub fx: Vec<(&'static str, &'static str, f64)>,
    /// Master, red, green, blue: points from black (0) to white (1) as they are seen.
    pub curves: [Vec<[f64; 2]>; 4],
    /// Kelvin and tint that camera RAW is developed for; None: as it was shot.
    pub white: Option<[f64; 2]>,
    pub crop: Option<Crop>,
    pub masks: Vec<masks::Mask>,
    pub not: std::collections::BTreeSet<&'static str>,
}
impl Said {
    /// Nothing was done to the photo.
    pub fn is_nothing(&self) -> bool {
        self.values.is_empty() && self.node.is_empty() && self.curves.iter().all(Vec::is_empty) && self.white.is_none() && self.crop.is_none() && self.masks.is_empty() && self.not.is_empty()
    }
}
/// The points of a curve; none where it changes nothing.
fn curve(s: &Settings, k: &str) -> Vec<[f64; 2]> {
    let v = s.get(k).map(crs::numbers).unwrap_or_default();
    let mut p: Vec<[f64; 2]> = v.chunks_exact(2).map(|p| [(p[0] / 255.0).clamp(0.0, 1.0), (p[1] / 255.0).clamp(0.0, 1.0)]).collect();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]));
    p.dedup_by(|a, b| a[0] == b[0]);
    if p.len() < 2 || p.iter().all(|p| (p[0] - p[1]).abs() < 1e-6) && p[0][0] == 0.0 && p[p.len() - 1][0] == 1.0 { vec![] } else { p }
}
/// The four sliders below a curve: each lifts the middle of its part of the tones.
fn regions(s: &Settings, n: &dyn Fn(&str) -> f64) -> Vec<[f64; 2]> {
    let v = ["ParametricShadows", "ParametricDarks", "ParametricLights", "ParametricHighlights"].map(|k| n(k).clamp(-100.0, 100.0) / 100.0);
    if v == [0.0; 4] {
        return vec![];
    }
    let split = |k: &str, usual: f64| s.get(k).and_then(crs::number).unwrap_or(usual).clamp(1.0, 99.0) / 100.0;
    let mut at = [0.0, split("ParametricShadowSplit", 25.0), split("ParametricMidtoneSplit", 50.0), split("ParametricHighlightSplit", 75.0), 1.0];
    (1..4).for_each(|i| at[i] = at[i].max(at[i - 1] + 0.01));
    let mut p = vec![[0.0, 0.0]];
    for i in 0..4 {
        let (m, half) = ((at[i] + at[i + 1]) * 0.5, (at[i + 1] - at[i]) * 0.5);
        p.push([m, (m + v[i] * half * 0.8).clamp(0.0, 1.0)])
    }
    p.push([1.0, 1.0]);
    // (tones keep their order)
    (1..p.len()).for_each(|i| p[i][1] = p[i][1].max(p[i - 1][1]));
    p
}
/// One curve after the other.
fn through(first: &[[f64; 2]], then: &[[f64; 2]]) -> Vec<[f64; 2]> {
    if first.is_empty() || then.is_empty() {
        return if first.is_empty() { then.to_vec() } else { first.to_vec() };
    }
    let read = |p: &[[f64; 2]], x: f64| -> f64 {
        let q: Vec<[f32; 2]> = p.iter().map(|p| p.map(|v| v as f32)).collect();
        (pn_color::curve::eval_curve(&q, x as f32, false, x as f32) as f64).clamp(0.0, 1.0)
    };
    (0..=8).map(|i| i as f64 / 8.0).map(|x| [x, read(then, read(first, x))]).collect()
}
/// The colour of a wheel: hue in degrees (0 red, 120 green, 240 blue), saturation and luminance up to 100, as codes that are added.
pub(super) fn wheel(hue: f64, saturation: f64, luminance: f64) -> [f32; 4] {
    // a hundred is a third of the way to the edge of the wheel, and two thirds of a stop
    let c = |k: f64| (saturation / 100.0 * 0.04 * (hue - k * 120.0).to_radians().cos()) as f32;
    [c(0.0), c(1.0), c(2.0), (luminance / 100.0 * 0.05) as f32]
}
/// `raw`: it is camera RAW, of which programs sharpen something and take some noise away where nobody said anything.
pub(super) fn read(s: &Settings, raw: bool) -> Said {
    let mut o = Said::default();
    let has = |k: &str| s.get(k).is_some_and(|v| !v.is_null());
    let get = |k: &str| s.get(k).and_then(crs::number);
    let n = |k: &str| get(k).unwrap_or(0.0);
    let yes = |k: &str| s.get(k).and_then(crs::truth) == Some(true);
    let mut add = |k: &str, v: f64| match o.values.iter_mut().find(|x| x.0 == k) {
        Some(x) => x.1 += v,
        None => o.values.push((k.into(), v)),
    };
    // ------------------------------------------------ light
    let old = match s.get("ProcessVersion").and_then(crs::number) {
        // (6.7 is what programs of 2012 write)
        Some(v) => v < 6.0,
        None => BEFORE.iter().any(|b| has(b.0)) && !s.keys().any(|k| k.ends_with("2012")),
    };
    if old {
        BEFORE.iter().filter(|b| has(b.0)).for_each(|(k, usual, to, f)| add(to, (n(k) - if raw { *usual } else { 0.0 }) * f));
        ["Vibrance", "Saturation"].iter().zip(["color_boost", "saturation"]).for_each(|(k, to)| add(to, n(k)));
        add("clarity", n("Clarity"))
    } else {
        ALIKE.iter().for_each(|(k, to, f)| add(to, n(k) * f))
    }
    // ------------------------------------------------ colour
    let grey = yes("ConvertToGrayscale");
    add("black_and_white", if grey { 100.0 } else { 0.0 });
    for (c, ours) in COLOURS.iter().zip(super::values::COLOURS) {
        if !grey {
            add(&format!("{}_hue", ours.0), n(&format!("HueAdjustment{c}")));
            add(&format!("{}_saturation", ours.0), n(&format!("SaturationAdjustment{c}")))
        }
        add(&format!("{}_luminance", ours.0), n(&format!("{}{c}", if grey { "GrayMixer" } else { "LuminanceAdjustment" })))
    }
    add("grading_balance", n("SplitToningBalance"));
    if raw {
        o.white = Some([get("Temperature"), get("Tint").or(Some(0.0))].map(|v| v.unwrap_or(0.0))).filter(|w| (2000.0..=50_000.0).contains(&w[0]) && s.get("WhiteBalance").and_then(Value::as_str) != Some("As Shot")).map(|w| [w[0], w[1].clamp(-150.0, 150.0)])
    } else {
        add("temp", n("IncrementalTemperature"));
        add("tint", n("IncrementalTint"))
    }
    for (to, h, sat, l) in [
        ("log_shadow", "SplitToningShadowHue", "SplitToningShadowSaturation", "ColorGradeShadowLum"),
        ("log_mid", "ColorGradeMidtoneHue", "ColorGradeMidtoneSat", "ColorGradeMidtoneLum"),
        ("log_high", "SplitToningHighlightHue", "SplitToningHighlightSaturation", "ColorGradeHighlightLum"),
        ("offset", "ColorGradeGlobalHue", "ColorGradeGlobalSat", "ColorGradeGlobalLum"),
    ] {
        if n(sat) != 0.0 || n(l) != 0.0 {
            o.node.push((to, wheel(n(h), n(sat), n(l))))
        }
    }
    // ------------------------------------------------ detail (of camera RAW 40 and 25 are there by themselves)
    let more = |v: f64, usual: f64, most: f64| if raw { ((v - usual).max(0.0)) * 100.0 / (most - usual) } else { v * 100.0 / most };
    let sharp = get("Sharpness").map_or(0.0, |v| more(v, 40.0, 150.0));
    add("sharpening", sharp);
    if sharp > 0.0 {
        add("sharpening_radius", n("SharpenRadius").clamp(0.5, 3.0));
        add("sharpening_masking", n("SharpenEdgeMasking"))
    }
    add("nr_luma", n("LuminanceSmoothing"));
    add("nr_chroma", get("ColorNoiseReduction").map_or(0.0, |v| more(v, 25.0, 100.0)));
    add("purple_fringe", n("DefringePurpleAmount") * 5.0);
    add("green_fringe", n("DefringeGreenAmount") * 5.0);
    // ------------------------------------------------ effects over the picture (theirs is darker below 0)
    add("vignette", -n("PostCropVignetteAmount"));
    add("grain", n("GrainAmount"));
    o.values.retain(|v| v.1 != 0.0);
    if n("PostCropVignetteAmount") != 0.0 {
        let f = get("PostCropVignetteFeather").unwrap_or(50.0);
        o.fx.push(("vignette", "size", get("PostCropVignetteMidpoint").unwrap_or(50.0)));
        o.fx.push(("vignette", "feather", if f < 50.0 { f * 1.2 } else { 20.0 + f * 0.8 }));
        o.fx.push(("vignette", "roundness", n("PostCropVignetteRoundness")));
        o.fx.push(("vignette", "highlights", n("PostCropVignetteHighlightContrast")))
    }
    if n("GrainAmount") > 0.0 {
        o.fx.push(("film_grain", "size", 1.2 * (0.5 + get("GrainSize").unwrap_or(25.0) / 50.0)));
        o.fx.push(("film_grain", "softness", (100.0 - get("GrainFrequency").unwrap_or(50.0)) * 0.6))
    }
    // ------------------------------------------------ curves
    // (of old processes camera RAW has one by itself)
    let own = |k: &str| if s.contains_key(&format!("{k}PV2012")) { curve(s, &format!("{k}PV2012")) } else if s.get("ToneCurveName").and_then(Value::as_str).is_some_and(|t| t != "Medium Contrast") && old { curve(s, k) } else { vec![] };
    o.curves = [through(&regions(s, &n), &own("ToneCurve")), curve(s, "ToneCurvePV2012Red"), curve(s, "ToneCurvePV2012Green"), curve(s, "ToneCurvePV2012Blue")];
    // ------------------------------------------------ frame
    let corners = [get("CropLeft").unwrap_or(0.0), get("CropTop").unwrap_or(0.0), get("CropRight").unwrap_or(1.0), get("CropBottom").unwrap_or(1.0)];
    let c = Crop { corners, angle: n("CropAngle") };
    let sound = corners[0] < corners[2] && corners[1] < corners[3] && corners.iter().all(|v| (-0.5..=1.5).contains(v)) && c.angle.abs() <= 45.0;
    let whole = corners == [0.0, 0.0, 1.0, 1.0] && c.angle == 0.0;
    o.crop = Some(c).filter(|_| sound && !whole && s.get("HasCrop").and_then(crs::truth) != Some(false));
    masks::read(s, &mut o);
    // ------------------------------------------------ what Pounce has not
    let mut not = |k: &str, is: bool| if let Some(x) = NOT.iter().find(|x| x.0 == k).filter(|_| is) { o.not.insert(x.0); };
    let any = |v: &[&str]| v.iter().any(|k| n(k) != 0.0);
    let list = |k: &str| s.get(k).is_some_and(|v| v.as_array().is_some_and(|a| !a.is_empty()) || v.as_object().is_some_and(|a| !a.is_empty()));
    let look = s.get("Look").and_then(|l| l.get("Name")).and_then(Value::as_str).unwrap_or("");
    let profile = s.get("CameraProfile").and_then(Value::as_str).unwrap_or("");
    let usual = |t: &str| t.is_empty() || ["Adobe Standard", "Adobe Color", "Adobe Monochrome", "Embedded"].contains(&t) || t.starts_with("ACR ");
    // (what its camera showed is what it begins by)
    not("profile", !usual(look) || !usual(profile) && !profile.starts_with("Camera "));
    not("perspective", any(&["PerspectiveVertical", "PerspectiveHorizontal", "PerspectiveRotate", "PerspectiveAspect", "PerspectiveX", "PerspectiveY", "PerspectiveUpright"]) || get("PerspectiveScale").is_some_and(|v| v != 100.0));
    not("lens", any(&["LensManualDistortionAmount", "VignetteAmount", "ChromaticAberrationR", "ChromaticAberrationB"]));
    not("spots", list("RetouchAreas") || list("RetouchInfo"));
    not("red_eye", list("RedEyeInfo"));
    not("point_colour", s.get("PointColors").map(crs::numbers).is_some_and(|v| v.iter().any(|v| *v != -1.0)) || list("PointColors") && s.get("PointColors").map(crs::numbers).is_some_and(|v| v.is_empty()));
    not("calibration", any(&["ShadowTint", "RedHue", "RedSaturation", "GreenHue", "GreenSaturation", "BlueHue", "BlueSaturation"]));
    not("blur", s.get("LensBlur").is_some_and(|b| b.get("Active").and_then(crs::truth) == Some(true)));
    not("hdr", n("HDREditMode") != 0.0);
    not("less_sharp", raw && get("Sharpness").is_some_and(|v| v < 40.0));
    let other = |k: &str, usual: f64| get(k).is_some_and(|v| v != usual);
    not("fine", sharp > 0.0 && other("SharpenDetail", 25.0) || n("LuminanceSmoothing") > 0.0 && (other("LuminanceNoiseReductionDetail", 50.0) || other("LuminanceNoiseReductionContrast", 0.0)) || n("ColorNoiseReduction") > 25.0 && (other("ColorNoiseReductionDetail", 50.0) || other("ColorNoiseReductionSmoothness", 50.0)) || !o.node.is_empty() && other("ColorGradeBlending", 50.0) && has("ColorGradeMidtoneHue"));
    o
}
