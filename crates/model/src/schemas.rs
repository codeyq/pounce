//! Parameter schema tables. Index modules (cv, ca, ta, np, wp, lp, tn, tt) are the engine contract (the renderer reads by index);
//! ids are part of the file format and MCP surface. Append only — never reorder choices.
use crate::params::ParamType::*;
use crate::params::*;
pub use crate::schemas_audio::AUDIO_FX;
use crate::schemas_job::JOB;
pub use crate::schemas_mix::{send, sp, vca};
pub use crate::fx_presets::{FX_PRESETS, FxPreset, fx_preset};
pub use crate::schemas_fx::{GENERATORS, TRANSITIONS, VIDEO_FX};
use crate::schemas_title::TITLE;
pub use crate::schemas_title::{TITLE_ANIMS, TITLE_HOLDS, TITLE_PRESETS, TitleAnim};

pub const fn p(id: &'static str, en: &'static str, zh: &'static str, ty: ParamType, def: [f32; 4], lim: [f32; 2], ui: [f32; 2], unit: &'static str, group: &'static str) -> ParamDef {
    ParamDef { id, en, zh, ty, def, min: lim[0], max: lim[1], smin: ui[0], smax: ui[1], unit, choices: &[], group, auto: false }
}
pub const fn f(id: &'static str, en: &'static str, zh: &'static str, def: f32, lim: [f32; 2], ui: [f32; 2], unit: &'static str, group: &'static str) -> ParamDef { p(id, en, zh, Float, [def, 0., 0., 0.], lim, ui, unit, group) }
pub const fn ang(id: &'static str, en: &'static str, zh: &'static str, def: f32, group: &'static str) -> ParamDef { p(id, en, zh, Angle, [def, 0., 0., 0.], [-36000., 36000.], [-180., 180.], "°", group) }
pub const fn on(id: &'static str, en: &'static str, zh: &'static str, def: bool, group: &'static str) -> ParamDef { p(id, en, zh, Bool, [def as u8 as f32, 0., 0., 0.], [0., 1.], [0., 1.], "", group) }
pub const fn int(id: &'static str, en: &'static str, zh: &'static str, def: f32, lim: [f32; 2], group: &'static str) -> ParamDef { p(id, en, zh, Int, [def, 0., 0., 0.], lim, lim, "", group) }
pub const fn v2(id: &'static str, en: &'static str, zh: &'static str, def: [f32; 2], lim: [f32; 2], ui: [f32; 2], unit: &'static str, group: &'static str) -> ParamDef { p(id, en, zh, Vec2, [def[0], def[1], 0., 0.], lim, ui, unit, group) }
pub const fn v4(id: &'static str, en: &'static str, zh: &'static str, def: [f32; 4], lim: [f32; 2], ui: [f32; 2], group: &'static str) -> ParamDef { p(id, en, zh, Vec4, def, lim, ui, "", group) }
pub const fn col(id: &'static str, en: &'static str, zh: &'static str, def: [f32; 4], group: &'static str) -> ParamDef { p(id, en, zh, Color, def, [0., 1.], [0., 1.], "", group) }
pub const fn txt(id: &'static str, en: &'static str, zh: &'static str, group: &'static str) -> ParamDef { p(id, en, zh, Str, [0.; 4], [0., 0.], [0., 0.], "", group) }
pub const fn ch(id: &'static str, en: &'static str, zh: &'static str, choices: &'static [&'static str], def: usize, group: &'static str) -> ParamDef {
    let m = (choices.len() - 1) as f32;
    ParamDef { id, en, zh, ty: Choice, def: [def as f32, 0., 0., 0.], min: 0., max: m, smin: 0., smax: m, unit: "", choices, group, auto: false }
}
macro_rules! indices { ($($m:ident { $($n:ident),* $(,)? })*) => { $(pub mod $m {
    #[allow(non_camel_case_types, clippy::upper_case_acronyms, clippy::enum_variant_names)] #[repr(usize)] enum E { $($n),*, COUNT_ }
    $(pub const $n: usize = E::$n as usize;)*
    pub const COUNT: usize = E::COUNT_ as usize;
})* } }
indices! {
    cv { POSITION, ZOOM, ROTATION, ANCHOR, PITCH, YAW, FLIP_H, FLIP_V, CROP, CROP_SOFT, OPACITY, BLEND, FIT, FILTER, DISTORT, MOTION_BLUR, STAB_STRENGTH, STAB_ZOOM, FADE_CURVE, CROP_STAYS, ORIENT, IN_POSITION, IN_ZOOM, IN_ROTATION, IN_PITCH, IN_YAW, IN_FLIP_H, IN_FLIP_V,
        SPHERE, LOOK_YAW, LOOK_PITCH, LOOK_ROLL, LOOK_FOV, CONVERGENCE, SWAP_EYES, APERTURE, FOCUS_POINT,
        UPSCALE, UPSCALE_BY, UPSCALE_SHARP, UPSCALE_NOISE, ALIGN_VERTICAL, ALIGN_ROLL, ALIGN_ZOOM, WINDOW_LEFT, WINDOW_RIGHT, DISTORT_EDGE }
    ca { VOLUME, PAN, PITCH, FADE_IN_CURVE, FADE_OUT_CURVE, STRETCH, FIELD_YAW, FIELD_PITCH, FIELD_ROLL, FIELD_ON, FIELD_AZIMUTH, FIELD_ELEVATION, FIELD_SPREAD }
    ta { VOLUME, PAN, WIDTH, PHASE, EQ_ON,
        EQ1_TYPE, EQ1_FREQ, EQ1_GAIN, EQ1_Q, EQ2_TYPE, EQ2_FREQ, EQ2_GAIN, EQ2_Q, EQ3_TYPE, EQ3_FREQ, EQ3_GAIN, EQ3_Q, EQ4_TYPE, EQ4_FREQ, EQ4_GAIN, EQ4_Q, EQ5_TYPE, EQ5_FREQ, EQ5_GAIN, EQ5_Q, EQ6_TYPE, EQ6_FREQ, EQ6_GAIN, EQ6_Q,
        GATE_ON, GATE_THRESHOLD, GATE_RANGE, GATE_ATTACK, GATE_HOLD, GATE_RELEASE,
        COMP_ON, COMP_THRESHOLD, COMP_RATIO, COMP_KNEE, COMP_ATTACK, COMP_RELEASE, COMP_MAKEUP, COMP_MIX,
        LIM_ON, LIM_CEILING, LIM_RELEASE, DUCK_ON, DUCK_SOURCE, DUCK_AMOUNT, DUCK_THRESHOLD, DUCK_ATTACK, DUCK_RELEASE, DELAY, GATE_KEY, COMP_KEY, MUTE, PAN_DEPTH, DIVERGENCE, LFE }
    np { EXPOSURE, TEMP, TINT, CONTRAST, PIVOT, SAT, HUE, COLOR_BOOST, LUM_MIX, LIFT, GAMMA, GAIN, OFFSET, LOG_SHADOW, LOG_MID, LOG_HIGH, LOG_LOW_RANGE, LOG_HIGH_RANGE,
        HDR_BLACK, HDR_DARK, HDR_SHADOW, HDR_LIGHT, HDR_HIGH, HDR_SPEC, HDR_GLOBAL, HDR_RANGES, HDR_RANGES2, HDR_SPACE, SHADOWS, HIGHLIGHTS, MID_DETAIL, MIX_R, MIX_G, MIX_B, MIX_MONO, MIX_PRESERVE,
        BLUR, BLUR_RGB, SHARPEN, SHARPEN_RADIUS, SHARPEN_CORING, SHARPEN_RGB, MIST, MIST_RGB, NR_LUMA, NR_CHROMA, NR_RADIUS, NR_MODE, NR_BLEND, NR_FRAMES, NR_T_LUMA, NR_T_CHROMA, NR_MOTION,
        QUAL_ON, QUAL_MODE, QUAL_HUE, QUAL_SAT, QUAL_LUM, QUAL_R, QUAL_G, QUAL_B, QUAL_INVERT, QUAL_CLEAN, QUAL_GROW, QUAL_INOUT, QUAL_CLIP, QUAL_SPACE, QUAL_SIZE, QUAL_SOFT, QUAL_DESPILL, KEY_GAIN, KEY_OFFSET, KEY_INVERT, KEY_BLUR, KEY_COMBINE, MIX, SOFT_LOW, SOFT_HIGH, CURVE_MIX,
        POSITION, ZOOM, ROTATION, PITCH, YAW, FLIP_H, FLIP_V, KEY_MOVES,
        MATTE, MATTE_CHANNEL, MATTE_OFFSET, LUT_INTENSITY, CURVE_SHAPE, WARP_MIX, WARP_SMOOTH, WARP_AXIS,
        NODE_SPACE, CHANNEL_1, CHANNEL_2, CHANNEL_3, ALPHA_OUT,
        SLICE_RED, SLICE_SKIN, SLICE_YELLOW, SLICE_GREEN, SLICE_CYAN, SLICE_BLUE, SLICE_MAGENTA,
        SLICE_RED_SOFT, SLICE_SKIN_SOFT, SLICE_YELLOW_SOFT, SLICE_GREEN_SOFT, SLICE_CYAN_SOFT, SLICE_BLUE_SOFT, SLICE_MAGENTA_SOFT, NR_ML, WHITES, BLACKS, SLICE_PURPLE, SLICE_PURPLE_SOFT, KEEP_ENDS, SLICE_EVEN, NR_RANGE, NR_NET, TEXTURE, CLARITY, DEHAZE, GRAIN, KEEP_HUE, SPARE_SKIN, QUAL_SEEN, HUE_BRIGHT, TONE_SEEN }
    sz { POSITION, ZOOM, ROTATION, PITCH, YAW, FLIP_H, FLIP_V, BLANKING }
    wp { CENTER, SIZE, ROTATION, SOFTNESS, OPACITY, TRACK_POS, TRACK_SCALE, TRACK_ROTATION, TRACK_SHEAR, TRACK_PERSP, SHAPE, MATTE_CLEAN, MATTE_GROW, MATTE_INOUT, MATTE_CLIP }
    lp { BLEND, OPACITY, JOIN }
    tn { IN_SPACE, OUT_SPACE, TONE_MAP, GAMUT_MAP }
    tt { TEXT, FONT, WEIGHT, ITALIC, SIZE, COLOR, ALIGN, VALIGN, POSITION, MAX_WIDTH, TRACKING, LINE_SPACING, STROKE_WIDTH, STROKE_COLOR, SHADOW, SHADOW_OFFSET, SHADOW_BLUR, SHADOW_COLOR,
        BOX, BOX_COLOR, BOX_PAD, BOX_RADIUS, LINE, LINE_COLOR, LINE_WIDTH, ANIM_IN, ANIM_IN_DUR, ANIM_OUT, ANIM_OUT_DUR, ROLL, UPPERCASE, WORD_ANIM, WORD_COLOR,
        FEATURES, AXES, DIRECTION, LINE_BREAKING, CJK_SPACING, PARA_SPACING, FILL, COLOR2, FILL_ANGLE, FILL_SCOPE, FILL_RANGE, FILL_STOPS,
        STROKE_FILL, STROKE_COLOR_B, STROKE2_WIDTH, STROKE2_COLOR, STROKE3_WIDTH, STROKE3_COLOR, INNER, INNER_OFFSET, INNER_BLUR, INNER_COLOR,
        GLOW, GLOW_COLOR, GLOW_RADIUS, GLOW_STRENGTH, BEVEL, BEVEL_SIZE, BEVEL_ANGLE, BEVEL_STRENGTH, BOX_SCOPE, BOX_STROKE, BOX_STROKE_COLOR,
        ANIM_UNIT, ANIM_ORDER, ANIM_SPREAD, ANIM_EASE, ANIM_AMOUNT, ANIM_HOLD, HOLD_PERIOD, HOLD_AMOUNT,
        WRITE_ON, UNIT_OFFSET, UNIT_SCALE, UNIT_ROTATION, UNIT_OPACITY, UNIT_BLUR, UNIT_DELAY, ROLL_HOLD, ROLL_SNAP, LINE_BALANCE, SHADOW_STRENGTH, SECOND_WEIGHT, SECOND_SIZE, SECOND_OPACITY, PATH, PATH_RADIUS, PATH_OFFSET, PATH_POINTS, FRAME_HEIGHT, FRAME_FIT,
        D3, D3_DEPTH, D3_BEVEL, D3_EDGE, D3_BOTH, D3_SIDE, D3_BEVEL_COLOR, D3_BACK, D3_ROUGH, D3_METAL, D3_TURN, D3_AWAY, D3_FOV, D3_LENS, D3_LIGHT, D3_LIGHT_COLOR, D3_LIGHT_GAIN, D3_LIGHT_SIZE, D3_AMBIENT, D3_SHADOW, D3_WALL, D3_WALL_AWAY, D3_WALL_DARK, D3_MIRROR, UNIT_TURN, UNIT_AWAY, D3_SAMPLES, D3_BLUR }
}

pub const BLEND_MODES: &[&str] = &["normal", "add", "subtract", "multiply", "screen", "overlay", "soft_light", "hard_light", "darken", "lighten", "difference", "exclusion", "color_dodge", "color_burn", "linear_burn", "linear_light", "vivid_light", "pin_light", "hue", "saturation", "color", "luminosity", "divide", "stencil_alpha", "stencil_luma"];
pub const FIT: &[&str] = &["fit", "fill", "stretch", "none"];
const UPSCALE: &[&str] = &["off", "2x", "3x", "4x"];
const UPSCALE_BY: &[&str] = &["own", "system"];
const FILTER: &[&str] = &["auto", "bilinear", "bicubic", "lanczos", "nearest"];
const FADE: &[&str] = &["linear", "s_curve", "exponential", "logarithmic"];
pub(crate) const AFADE: &[&str] = &["linear", "equal_power", "s_curve", "exponential", "logarithmic"];
const EQ_TYPE: &[&str] = &["off", "low_cut", "low_shelf", "bell", "high_shelf", "high_cut", "notch"];
const QMODE: &[&str] = &["hsl", "rgb", "luma", "volume"];
pub(crate) const TONEMAP: &[&str] = &["none", "drt", "inverse_drt"];
pub(crate) const NRR: &[&str] = &["small", "medium", "large"];
/// How the key that is connected and the node's own one become one.
pub const KEY_COMBINE: &[&str] = &["multiply", "add", "subtract", "max", "min"];
pub(crate) const NRM: &[&str] = &["faster", "better", "enhanced"];
const PX: [f32; 2] = [-32768., 32768.];

// What the numbers of the transform mean (order, directions, camera): ui-spec C-32, "The transform in numbers".
static CLIP_VIDEO: [ParamDef; cv::COUNT] = [
    v2("position", "Position", "位置", [0., 0.], PX, [-3840., 3840.], "px", "transform"),
    v2("zoom", "Zoom", "缩放", [1., 1.], [-100., 100.], [0., 4.], "", "transform"),
    ang("rotation", "Rotation", "旋转", 0., "transform"),
    v2("anchor", "Anchor", "锚点", [0., 0.], PX, [-1920., 1920.], "px", "transform"),
    f("pitch", "Pitch", "俯仰", 0., [-89., 89.], [-45., 45.], "°", "transform"),
    f("yaw", "Yaw", "偏航", 0., [-89., 89.], [-45., 45.], "°", "transform"),
    on("flip_h", "Flip H", "水平翻转", false, "transform"),
    on("flip_v", "Flip V", "垂直翻转", false, "transform"),
    p("crop", "Crop L/R/T/B", "裁切 左/右/上/下", Vec4, [0.; 4], [0., 32768.], [0., 1920.], "px", "crop"),
    f("crop_soft", "Softness", "柔化", 0., [0., 1000.], [0., 200.], "px", "crop"),
    f("opacity", "Opacity", "不透明度", 100., [0., 100.], [0., 100.], "%", "composite"),
    ch("blend", "Blend Mode", "混合模式", BLEND_MODES, 0, "composite"),
    ch("fit", "Scaling", "缩放方式", FIT, 0, "transform").auto(),
    ch("filter", "Resize Filter", "缩放滤镜", FILTER, 0, "transform"),
    f("distort", "Lens Distortion", "镜头畸变", 0., [-1., 1.], [-1., 1.], "", "lens"),
    f("motion_blur", "Motion Blur", "运动模糊", 0., [0., 1.], [0., 1.], "", "lens"),
    f("stab_strength", "Stabilization", "稳定强度", 100., [0., 100.], [0., 100.], "%", "stabilization"),
    f("stab_zoom", "Stabilization Zoom", "稳定裁切", 0., [0., 4.], [0., 1.5], "", "stabilization"),
    ch("fade_curve", "Fade Curve", "淡入淡出曲线", FADE, 0, "composite"),
    on("crop_stays", "Crop Stays in Frame", "裁切固定于画面", false, "crop"),
    on("orient", "Orient along the path", "沿路径转向", false, "transform"),
    // the recording inside of its own frame, before everything above (ui-spec C-31b)
    v2("input_position", "Position", "位置", [0., 0.], PX, [-3840., 3840.], "px", "input_sizing"),
    v2("input_zoom", "Zoom", "缩放", [1., 1.], [0., 100.], [0., 4.], "", "input_sizing"),
    ang("input_rotation", "Rotation", "旋转", 0., "input_sizing"),
    f("input_pitch", "Pitch", "俯仰", 0., [-89., 89.], [-45., 45.], "°", "input_sizing"),
    f("input_yaw", "Yaw", "偏航", 0., [-89., 89.], [-45., 45.], "°", "input_sizing"),
    on("input_flip_h", "Flip H", "水平翻转", false, "input_sizing"),
    on("input_flip_v", "Flip V", "垂直翻转", false, "input_sizing"),
    // pictures of everything around (equirectangular): a flat view of one, one that is turned, a flat picture inside of one
    ch("sphere", "360 Video", "360 视频", SPHERE, 0, "sphere"),
    ang("look_yaw", "Look Right", "水平方向", 0., "sphere"),
    f("look_pitch", "Look Up", "俯仰方向", 0., [-90., 90.], [-90., 90.], "°", "sphere"),
    ang("look_roll", "Roll", "滚转", 0., "sphere"),
    f("look_fov", "Field of View", "视角", 90., [5., 170.], [20., 150.], "°", "sphere"),
    // both eyes of a spatial recording
    f("convergence", "Convergence", "会聚", 0., [-10., 10.], [-3., 3.], "%", "eyes"),
    on("swap_eyes", "Swap Eyes", "交换左右眼", false, "eyes"),
    // recordings with depth: 0 = sharp everywhere, as it was recorded; what is sharp is what lies under a point of the picture
    f("aperture", "Aperture (f-number, 0 = off)", "光圈 (f 值，0 = 关闭)", 0., [0., 22.], [0., 16.], "", "cinematic"),
    v2("point", "Focus Point", "对焦点", [0.5, 0.5], [0., 1.], [0., 1.], "", "cinematic"),
    // more pixels than were recorded, before everything else that is done to the picture
    ch("upscale", "Upscale", "超分辨率", UPSCALE, 0, "upscale"),
    ch("upscale_by", "Upscale By", "放大方式", UPSCALE_BY, 1, "upscale"),
    f("upscale_sharp", "Sharpness", "锐度", 50., [0., 100.], [0., 100.], "%", "upscale"),
    f("upscale_noise", "Noise Reduction", "降噪量", 0., [0., 100.], [0., 100.], "%", "upscale"),
    // both eyes: the right one brought to the left one, after everything else of the clip, about the middle of the frame (`immersive op=align` measures it)
    f("align_vertical", "Right Eye Up", "右眼上移", 0., [-10., 10.], [-2., 2.], "%", "eyes"),
    f("align_roll", "Right Eye Roll", "右眼旋转", 0., [-10., 10.], [-2., 2.], "°", "eyes"),
    f("align_zoom", "Right Eye Size", "右眼缩放", 0., [-10., 10.], [-2., 2.], "%", "eyes"),
    // floating windows: black at the left border of the left eye and at the right border of the right one, at the top and at the bottom of the frame
    v2("window_left", "Floating Window Left", "浮动窗口左边", [0., 0.], [0., 20.], [0., 5.], "%", "eyes"),
    v2("window_right", "Floating Window Right", "浮动窗口右边", [0., 0.], [0., 20.], [0., 5.], "%", "eyes"),
    // the second term of a lens, beside `distort` (`pn_vision::lens::Model`): what bends the corners more than the middle; of the other sign, a wave
    f("distort_edge", "Edge Distortion", "边缘畸变", 0., [-1., 1.], [-1., 1.], "", "lens"),
];
/// What a clip does with everything around: nothing (its picture is a picture), a flat view of it, the whole of it turned, or a flat picture placed inside.
pub const SPHERE: &[&str] = &["off", "view", "turn", "place"];
/// Sizing of something that fills the frame, in one group: the timeline (with blanking), a still that is compared with, the picture that goes into a node.
const fn sizing(i: usize, group: &'static str) -> ParamDef {
    match i {
        sz::POSITION => v2("position", "Position", "位置", [0., 0.], PX, [-3840., 3840.], "px", group),
        sz::ZOOM => v2("zoom", "Zoom", "缩放", [1., 1.], [0., 100.], [0., 4.], "", group),
        sz::ROTATION => ang("rotation", "Rotation", "旋转", 0., group),
        sz::PITCH => f("pitch", "Pitch", "俯仰", 0., [-89., 89.], [-45., 45.], "°", group),
        sz::YAW => f("yaw", "Yaw", "偏航", 0., [-89., 89.], [-45., 45.], "°", group),
        sz::FLIP_H => on("flip_h", "Flip H", "水平翻转", false, group),
        sz::FLIP_V => on("flip_v", "Flip V", "垂直翻转", false, group),
        _ => p("blanking", "Blanking L/R/T/B", "遮幅 左/右/上/下", Vec4, [0.; 4], [0., 32768.], [0., 1920.], "px", group),
    }
}
const OUT: &str = "output_sizing";
const REF: &str = "reference_sizing";
const NOD: &str = "sizing";
static OUTPUT_SIZING: [ParamDef; sz::COUNT] = [sizing(0, OUT), sizing(1, OUT), sizing(2, OUT), sizing(3, OUT), sizing(4, OUT), sizing(5, OUT), sizing(6, OUT), sizing(7, OUT)];
static REFERENCE_SIZING: [ParamDef; sz::BLANKING] = [sizing(0, REF), sizing(1, REF), sizing(2, REF), sizing(3, REF), sizing(4, REF), sizing(5, REF), sizing(6, REF)];
static CLIP_AUDIO: [ParamDef; ca::COUNT] = [
    f("volume", "Volume", "音量", 0., [-100., 30.], [-60., 12.], "dB", "volume"),
    f("pan", "Pan", "声像", 0., [-100., 100.], [-100., 100.], "", "volume"),
    f("pitch", "Pitch", "音高", 0., [-24., 24.], [-12., 12.], "st", "pitch"),
    ch("fade_in_curve", "Fade In Curve", "淡入曲线", AFADE, 1, "fades"),
    ch("fade_out_curve", "Fade Out Curve", "淡出曲线", AFADE, 1, "fades"),
    // how its sound is stretched, where its speed or its warp markers ask for it
    ch("stretch", "Stretch", "拉伸方式", STRETCH, 0, "pitch"),
    // how a recording of a sound field is turned before it is decoded (yaw to the left, pitch up, roll to the right side down; aud-ambisonics)
    ang("field_yaw", "Turn", "水平转向", 0., "field"),
    f("field_pitch", "Tilt", "俯仰", 0., [-90., 90.], [-90., 90.], "°", "field"),
    f("field_roll", "Roll", "滚转", 0., [-180., 180.], [-180., 180.], "°", "field"),
    // a sound that is no field is put into one: whether it is, where it is heard (to the left, up) and how much of it is
    on("field_on", "In the Sound Field", "放入声场", false, "field"),
    ang("field_azimuth", "Direction", "方向", 0., "field"),
    f("field_elevation", "Height", "高度", 0., [-90., 90.], [-90., 90.], "°", "field"),
    f("field_spread", "Spread Angle", "扩散角", 0., [0., 180.], [0., 180.], "°", "field"),
];
/// By what it is; as a voice (its waveform is spliced, nothing of it is smeared), as anything (its spectrum is stretched).
pub const STRETCH: &[&str] = &["auto", "voice", "general"];
macro_rules! eq { ($t:literal,$f:literal,$g:literal,$q:literal,$n:literal,$ty:literal,$fr:literal,$qv:literal) => { [
    ch($t, concat!("Band ", $n, " Type"), concat!("频段 ", $n, " 类型"), EQ_TYPE, $ty, "eq"),
    f($f, concat!("Band ", $n, " Frequency"), concat!("频段 ", $n, " 频率"), $fr, [20., 20000.], [20., 20000.], "Hz", "eq"),
    f($g, concat!("Band ", $n, " Gain"), concat!("频段 ", $n, " 增益"), 0., [-24., 24.], [-18., 18.], "dB", "eq"),
    f($q, concat!("Band ", $n, " Q"), concat!("频段 ", $n, " Q"), $qv, [0.1, 20.], [0.3, 10.], "", "eq")] } }
pub(crate) const E1: [ParamDef; 4] = eq!("eq1_type", "eq1_freq", "eq1_gain", "eq1_q", "1", 1, 40., 0.71);
pub(crate) const E2: [ParamDef; 4] = eq!("eq2_type", "eq2_freq", "eq2_gain", "eq2_q", "2", 2, 120., 0.71);
pub(crate) const E3: [ParamDef; 4] = eq!("eq3_type", "eq3_freq", "eq3_gain", "eq3_q", "3", 3, 400., 1.);
pub(crate) const E4: [ParamDef; 4] = eq!("eq4_type", "eq4_freq", "eq4_gain", "eq4_q", "4", 3, 2500., 1.);
pub(crate) const E5: [ParamDef; 4] = eq!("eq5_type", "eq5_freq", "eq5_gain", "eq5_q", "5", 4, 8000., 0.71);
pub(crate) const E6: [ParamDef; 4] = eq!("eq6_type", "eq6_freq", "eq6_gain", "eq6_q", "6", 5, 18000., 0.71);
pub(crate) const fn c(d: &ParamDef) -> ParamDef { ParamDef { id: d.id, en: d.en, zh: d.zh, ty: d.ty, def: d.def, min: d.min, max: d.max, smin: d.smin, smax: d.smax, unit: d.unit, choices: d.choices, group: d.group, auto: d.auto } }
static TRACK_AUDIO: [ParamDef; ta::COUNT] = [
    f("volume", "Volume", "音量", 0., [-100., 12.], [-60., 12.], "dB", "fader"),
    f("pan", "Pan", "声像", 0., [-100., 100.], [-100., 100.], "", "fader"),
    f("width", "Stereo Width", "立体声宽度", 100., [0., 200.], [0., 200.], "%", "fader"),
    on("phase", "Invert Phase", "反相", false, "fader"),
    on("eq_on", "Equaliser", "均衡器", false, "eq"),
    c(&E1[0]), c(&E1[1]), c(&E1[2]), c(&E1[3]), c(&E2[0]), c(&E2[1]), c(&E2[2]), c(&E2[3]), c(&E3[0]), c(&E3[1]), c(&E3[2]), c(&E3[3]),
    c(&E4[0]), c(&E4[1]), c(&E4[2]), c(&E4[3]), c(&E5[0]), c(&E5[1]), c(&E5[2]), c(&E5[3]), c(&E6[0]), c(&E6[1]), c(&E6[2]), c(&E6[3]),
    on("gate_on", "Gate", "噪声门", false, "gate"),
    f("gate_threshold", "Threshold", "阈值", -45., [-90., 0.], [-80., 0.], "dB", "gate"),
    f("gate_range", "Range", "范围", 24., [0., 90.], [0., 60.], "dB", "gate"),
    f("gate_attack", "Attack", "起始", 2., [0.05, 200.], [0.1, 50.], "ms", "gate"),
    f("gate_hold", "Hold", "保持", 40., [0., 2000.], [0., 500.], "ms", "gate"),
    f("gate_release", "Release", "释放", 150., [5., 5000.], [10., 1000.], "ms", "gate"),
    on("comp_on", "Compressor", "压缩器", false, "compressor"),
    f("comp_threshold", "Threshold", "阈值", -18., [-60., 0.], [-60., 0.], "dB", "compressor"),
    f("comp_ratio", "Ratio", "压缩比", 3., [1., 50.], [1., 20.], ":1", "compressor"),
    f("comp_knee", "Knee", "拐点", 6., [0., 24.], [0., 24.], "dB", "compressor"),
    f("comp_attack", "Attack", "起始", 8., [0.05, 500.], [0.1, 100.], "ms", "compressor"),
    f("comp_release", "Release", "释放", 120., [5., 5000.], [10., 1000.], "ms", "compressor"),
    f("comp_makeup", "Makeup", "补偿增益", 0., [-24., 24.], [0., 24.], "dB", "compressor"),
    f("comp_mix", "Mix", "混合", 100., [0., 100.], [0., 100.], "%", "compressor"),
    on("lim_on", "Limiter", "限幅器", false, "limiter"),
    f("lim_ceiling", "Ceiling", "上限", -1., [-24., 0.], [-12., 0.], "dBTP", "limiter"),
    f("lim_release", "Release", "释放", 60., [1., 1000.], [5., 500.], "ms", "limiter"),
    on("duck_on", "Ducking", "闪避", false, "duck"),
    txt("duck_source", "Source Track", "来源轨道", "duck"),
    f("duck_amount", "Duck Amount", "闪避量", 12., [0., 60.], [0., 36.], "dB", "duck"),
    f("duck_threshold", "Threshold", "阈值", -35., [-80., 0.], [-60., 0.], "dB", "duck"),
    f("duck_attack", "Attack", "起始", 80., [1., 2000.], [10., 500.], "ms", "duck"),
    f("duck_release", "Release", "释放", 600., [10., 5000.], [50., 2000.], "ms", "duck"),
    f("delay", "Track Delay", "轨道延迟", 0., [-2000., 2000.], [-100., 100.], "ms", "fader"),
    // "track:12"; "" = its own sound
    txt("gate_key", "Sidechain", "侧链", "gate"),
    txt("comp_key", "Sidechain", "侧链", "compressor"),
    // beside the button of the strip, which is for the whole of it: this one is automated
    on("mute", "Mute", "静音", false, "fader"),
    // where it is in a main output of more than two channels: pan is left to right there as everywhere
    f("pan_depth", "Front to Rear", "前后", -100., [-100., 100.], [-100., 100.], "", "surround"),
    f("divergence", "Divergence", "发散度", 100., [0., 100.], [0., 100.], "%", "surround"),
    f("lfe", "LFE Level", "低频声道电平", -100., [-100., 12.], [-60., 12.], "dB", "surround"),
];
const W: [f32; 2] = [-2., 2.];
const WU: [f32; 2] = [-0.5, 0.5];
const ZONE: [f32; 4] = [0., 0., 0., 1.];
const RNG: [f32; 4] = [0., 1., 0.05, 0.05];
const U: [f32; 2] = [0., 1.];
const HUN: [f32; 2] = [-100., 100.];
/// "Node space" = the space values flow in: working log when Managed, camera / LUT-input code values in Lut mode, display when Bypass.
static NODE: [ParamDef; np::COUNT] = [
    f("exposure", "Exposure", "曝光", 0., [-12., 12.], [-4., 4.], "stops", "primary"),
    f("temp", "Temperature", "色温", 0., [-200., 200.], HUN, "", "primary"),
    f("tint", "Tint", "色调", 0., [-200., 200.], HUN, "", "primary"),
    f("contrast", "Contrast", "对比度", 1., [0., 8.], [0., 2.], "", "primary"),
    f("pivot", "Pivot", "轴心", 0., U, U, "", "primary"),
    f("saturation", "Saturation", "饱和度", 1., [0., 8.], [0., 2.], "", "primary"),
    ang("hue", "Hue", "色相", 0., "primary"),
    f("color_boost", "Colour boost", "色彩增强", 0., HUN, HUN, "", "primary"),
    f("lum_mix", "Lum mix", "亮度混合", 0., [0., 100.], [0., 100.], "%", "primary"),
    v4("lift", "Lift", "暗部", [0.; 4], W, WU, "wheels"),
    v4("gamma", "Gamma", "中灰", [1.; 4], [0.05, 8.], [0.2, 2.], "wheels"),
    v4("gain", "Gain", "亮部", [1.; 4], [0., 16.], [0., 2.], "wheels"),
    v4("offset", "Offset", "偏移", [0.; 4], W, WU, "wheels"),
    v4("log_shadow", "Shadow", "阴影", [0.; 4], W, WU, "log"),
    v4("log_mid", "Midtone", "中间调", [0.; 4], W, WU, "log"),
    v4("log_high", "Highlight", "高光", [0.; 4], W, WU, "log"),
    f("log_low_range", "Low range", "低区范围", 0.333, [0.01, 0.99], [0.01, 0.99], "", "log"),
    f("log_high_range", "High range", "高区范围", 0.55, [0.01, 0.99], [0.01, 0.99], "", "log"),
    v4("hdr_black", "Black", "黑", ZONE, [-8., 8.], W, "hdr"),
    v4("hdr_dark", "Dark", "暗", ZONE, [-8., 8.], W, "hdr"),
    v4("hdr_shadow", "Shadow", "阴影", ZONE, [-8., 8.], W, "hdr"),
    v4("hdr_light", "Light", "亮", ZONE, [-8., 8.], W, "hdr"),
    v4("hdr_high", "Highlight", "高光", ZONE, [-8., 8.], W, "hdr"),
    v4("hdr_spec", "Specular", "镜面高光", ZONE, [-8., 8.], W, "hdr"),
    v4("hdr_global", "Global", "全局", ZONE, [-8., 8.], W, "hdr"),
    v4("hdr_ranges", "Upper limits of dark zones", "暗区上限", [-4., -1.5, 1., 0.75], [-12., 12.], [-8., 8.], "hdr"),
    v4("hdr_ranges2", "Lower limits of light zones", "亮区下限", [-1., 1.5, 4., 0.], [-12., 12.], [-8., 8.], "hdr"),
    // light: stops of each channel, zones that begin at their limit and go on to the end; perceptual: the hue plane of Oklab, zones that share every tone between them
    ch("hdr_space", "Wheel space", "色轮空间", &["light", "perceptual"], 0, "hdr"),
    f("shadows", "Shadow Recovery", "阴影恢复", 0., HUN, HUN, "", "primary"),
    f("highlights", "Highlight Recovery", "高光恢复", 0., HUN, HUN, "", "primary"),
    f("mid_detail", "Midtone detail", "中间调细节", 0., HUN, HUN, "", "primary"),
    p("mix_r", "Red output", "红输出", Vec3, [1., 0., 0., 0.], [-4., 4.], W, "", "mixer"),
    p("mix_g", "Green output", "绿输出", Vec3, [0., 1., 0., 0.], [-4., 4.], W, "", "mixer"),
    p("mix_b", "Blue output", "蓝输出", Vec3, [0., 0., 1., 0.], [-4., 4.], W, "", "mixer"),
    on("mix_mono", "Monochrome", "黑白", false, "mixer"),
    on("mix_preserve", "Preserve luminance", "保留亮度", false, "mixer"),
    f("blur", "Blur", "模糊", 0., [0., 200.], [0., 50.], "px", "detail"),
    p("blur_rgb", "Blur R G B", "模糊 红绿蓝", Vec3, [1., 1., 1., 0.], [0., 4.], [0., 2.], "", "detail"),
    f("sharpen", "Sharpen", "锐化", 0., [0., 400.], [0., 100.], "%", "detail"),
    f("sharpen_radius", "Sharpen radius", "锐化半径", 1., [0.2, 20.], [0.2, 5.], "px", "detail"),
    f("sharpen_coring", "Sharpen coring", "锐化阈值", 0.35, [0., 20.], [0., 5.], "%", "detail"),
    p("sharpen_rgb", "Sharpen R G B", "锐化 红绿蓝", Vec3, [1., 1., 1., 0.], [0., 4.], [0., 2.], "", "detail"),
    f("mist", "Mist", "柔光", 0., [0., 100.], [0., 100.], "%", "detail"),
    p("mist_rgb", "Mist R G B", "柔光 红绿蓝", Vec3, [1., 1., 1., 0.], [0., 2.], [0., 2.], "", "detail"),
    f("nr_luma", "Spatial NR luma", "空域降噪 亮度", 0., [0., 100.], [0., 100.], "", "nr"),
    f("nr_chroma", "Spatial NR chroma", "空域降噪 色度", 0., [0., 100.], [0., 100.], "", "nr"),
    ch("nr_radius", "Spatial NR radius", "空域降噪半径", NRR, 1, "nr"),
    ch("nr_mode", "Spatial NR mode", "空域降噪模式", NRM, 1, "nr"),
    f("nr_blend", "Spatial NR blend", "空域降噪混合", 100., [0., 100.], [0., 100.], "%", "nr"),
    int("nr_frames", "Temporal NR frames", "时域降噪帧数", 0., [0., 3.], "nr"),
    f("nr_t_luma", "Temporal NR luma", "时域降噪 亮度", 0., [0., 100.], [0., 100.], "", "nr"),
    f("nr_t_chroma", "Temporal NR chroma", "时域降噪 色度", 0., [0., 100.], [0., 100.], "", "nr"),
    f("nr_motion", "Temporal NR motion", "时域降噪 运动阈值", 50., [0., 100.], [0., 100.], "", "nr"),
    on("qual_on", "Qualifier", "限定器", false, "qualifier"),
    ch("qual_mode", "Mode", "模式", QMODE, 0, "qualifier"),
    p("qual_hue", "Hue", "色相", Vec3, [0.5, 1., 0.05, 0.], U, U, "", "qualifier"),
    v4("qual_sat", "Saturation", "饱和度", RNG, U, U, "qualifier"),
    v4("qual_lum", "Luma", "亮度", RNG, U, U, "qualifier"),
    v4("qual_r", "Red", "红", RNG, U, U, "qualifier"),
    v4("qual_g", "Green", "绿", RNG, U, U, "qualifier"),
    v4("qual_b", "Blue", "蓝", RNG, U, U, "qualifier"),
    on("qual_invert", "Invert", "反转", false, "qualifier"),
    v4("qual_clean", "Clean", "净化", [0., 0., 1., 0.], [0., 100.], U, "qualifier"),
    f("qual_grow", "Shrink / grow", "收缩/扩展", 0., [-100., 100.], [-20., 20.], "px", "qualifier"),
    f("qual_inout", "In/out ratio", "内外比", 0., [-1., 1.], [-1., 1.], "", "qualifier"),
    v2("qual_clip", "Clip", "裁切", [0., 1.], U, U, "", "qualifier"),
    // of the volume: where distances of colours are measured, how far around the strokes it reaches, its soft edge, and what is taken out of the picture of its colour
    ch("qual_space", "Key space", "键空间", &["rgb", "yuv", "lab", "hsl"], 0, "qualifier"),
    f("qual_size", "Reach", "范围", 0.06, [0., 1.], [0., 0.4], "", "qualifier"),
    f("qual_soft", "Key softness", "键柔化", 0.04, [0., 1.], [0., 0.4], "", "qualifier"),
    f("qual_despill", "Despill", "去溢色", 0., [0., 100.], [0., 100.], "%", "qualifier"),
    f("key_gain", "Key gain", "键增益", 1., [0., 4.], U, "", "key"),
    f("key_offset", "Key offset", "键偏移", 0., [-1., 1.], [-1., 1.], "", "key"),
    on("key_invert", "Key invert", "键反转", false, "key"),
    f("key_blur", "Key blur", "键模糊", 0., [0., 200.], [0., 50.], "px", "key"),
    ch("key_combine", "Key combine", "键合并", KEY_COMBINE, 0, "key"),
    // (more than 1: what the node changes goes on in the same way)
    f("mix", "Node mix", "节点混合", 1., [0., 2.], U, "", "key"),
    f("soft_low", "Soft clip low", "柔切 低", 0., [0., 100.], [0., 100.], "", "softclip"),
    f("soft_high", "Soft clip high", "柔切 高", 0., [0., 100.], [0., 100.], "", "softclip"),
    p("curve_mix", "Curve intensity", "曲线强度", Vec4, [100.; 4], [0., 100.], [0., 100.], "%", "curves"),
    // the picture that goes into the node, in the frame; `key_moves`: what the node keys goes with it (else it lies where it was drawn)
    sizing(0, NOD), sizing(1, NOD), sizing(2, NOD), sizing(3, NOD), sizing(4, NOD), sizing(5, NOD), sizing(6, NOD),
    on("key_moves", "Key moves too", "键随画面移动", false, NOD),
    // the picture of another medium as a key, frame by frame beside the clip's own (`pn_model::mattes`)
    txt("matte", "External matte", "外部遮罩", "key"),
    ch("matte_channel", "Matte channel", "遮罩通道", crate::mattes::CHANNELS, 0, "key"),
    int("matte_offset", "Matte offset", "遮罩偏移", 0., [-100000., 100000.], "key"),
    // of the node's LUT, on top of the mix that it was given
    f("lut_intensity", "LUT intensity", "LUT 强度", 100., [0., 100.], [0., 100.], "%", "lut"),
    // which of the node's kept curves (`pn_model::shapes`): its keys are those of the curves
    f("curve_shape", "Curves", "曲线", 0., [0., 4096.], [0., 4096.], "", "shapes"),
    // of the colours that the node takes to others (`Node::warp`)
    f("warp_mix", "Warp strength", "扭曲强度", 100., [0., 100.], [0., 100.], "%", "warp"),
    f("warp_smooth", "Warp smoothing", "扭曲平滑", 0., [0., 100.], [0., 100.], "%", "warp"),
    ang("warp_axis", "Chroma axis", "色度轴", 30., "warp"),
    // what the node works on: the numbers of a space ("" = the working space, "lab" = CIE L*a*b*), and which of its channels it changes
    txt("node_space", "Node space", "节点空间", NOD),
    on("channel_1", "Channel 1", "通道 1", true, NOD),
    on("channel_2", "Channel 2", "通道 2", true, NOD),
    on("channel_3", "Channel 3", "通道 3", true, NOD),
    // its key is what there is of the clip
    on("alpha_out", "Key is transparency", "键作为透明度", false, "key"),
    // seven vectors of hue: density, saturation, hue, centre; how far each reaches towards the next
    v4("slice_red", "Red slice", "红切片", [0.; 4], [-100., 100.], [-100., 100.], "slice"),
    v4("slice_skin", "Skin slice", "肤色切片", [0.; 4], [-100., 100.], [-100., 100.], "slice"),
    v4("slice_yellow", "Yellow slice", "黄切片", [0.; 4], [-100., 100.], [-100., 100.], "slice"),
    v4("slice_green", "Green slice", "绿切片", [0.; 4], [-100., 100.], [-100., 100.], "slice"),
    v4("slice_cyan", "Cyan slice", "青切片", [0.; 4], [-100., 100.], [-100., 100.], "slice"),
    v4("slice_blue", "Blue slice", "蓝切片", [0.; 4], [-100., 100.], [-100., 100.], "slice"),
    v4("slice_magenta", "Magenta slice", "品红切片", [0.; 4], [-100., 100.], [-100., 100.], "slice"),
    f("slice_red_soft", "Red softness", "红柔化", 100., [0., 100.], [0., 100.], "%", "slice"),
    f("slice_skin_soft", "Skin softness", "肤色柔化", 100., [0., 100.], [0., 100.], "%", "slice"),
    f("slice_yellow_soft", "Yellow softness", "黄柔化", 100., [0., 100.], [0., 100.], "%", "slice"),
    f("slice_green_soft", "Green softness", "绿柔化", 100., [0., 100.], [0., 100.], "%", "slice"),
    f("slice_cyan_soft", "Cyan softness", "青柔化", 100., [0., 100.], [0., 100.], "%", "slice"),
    f("slice_blue_soft", "Blue softness", "蓝柔化", 100., [0., 100.], [0., 100.], "%", "slice"),
    f("slice_magenta_soft", "Magenta softness", "品红柔化", 100., [0., 100.], [0., 100.], "%", "slice"),
    // both kinds by one strength, where the node sets neither itself (Pounce's own; the id is that of before)
    f("nr_ml", "Spatial + temporal NR", "空域+时域降噪", 0., [0., 100.], [0., 100.], "%", "nr"),
    // the ends of the tones: what is as light as white, and what is nearly black
    f("whites", "Whites", "白色", 0., HUN, HUN, "", "primary"),
    f("blacks", "Blacks", "黑色", 0., HUN, HUN, "", "primary"),
    // an eighth vector between blue and magenta: it lies over those two and changes none of their reach
    v4("slice_purple", "Purple slice", "紫切片", [0.; 4], [-100., 100.], [-100., 100.], "slice"),
    f("slice_purple_soft", "Purple softness", "紫柔化", 100., [0., 100.], [0., 100.], "%", "slice"),
    // highlights and shadows move the tones between white and black, not those two (photographs: `edit::mutate_graph`)
    on("keep_ends", "Keep white and black", "保留黑与白", false, "primary"),
    // what the slices do at a place goes by the colour around it: no hem beside branches and edges (photographs)
    on("slice_even", "Even slices", "均匀切片", false, "slice"),
    // how far a thing may go from frame to frame and still be found (`FlowRange`); nr_motion is how much it may differ
    ch("nr_range", "Temporal NR range", "时域降噪 运动范围", NRR, 1, "nr"),
    // what a network of Pounce's own finds (`pn_vision::film_noise`), in the frame and over time
    f("nr_net", "Neural NR", "AI 降噪", 0., [0., 100.], [0., 100.], "%", "nr"),
    // what a photograph has as a whole too (`Node::over`), where the node works
    f("texture", "Texture", "纹理", 0., HUN, HUN, "", "detail"),
    f("clarity", "Clarity", "清晰度", 0., HUN, HUN, "", "detail"),
    f("dehaze", "Dehaze", "去雾", 0., HUN, HUN, "", "detail"),
    f("grain", "Grain", "颗粒", 0., [0., 100.], [0., 100.], "", "detail"),
    // exposure and contrast turn no hue of a picture that was made for a display, and burn nothing out of it (photographs)
    on("keep_hue", "Keep hue", "保持色相", false, "primary"),
    // vibrance is of every colour, less of what is strong already and least of skin (photographs)
    on("spare_skin", "Spare skin", "保护肤色", false, "primary"),
    // the qualifier goes by the picture as it is seen: its luma is how light a colour looks, black 0 and white 1 in every kind of file, and grain makes no edge (photographs)
    on("qual_seen", "Key as it is seen", "按所见取键", false, "qualifier"),
    // the curves of hue know the hue of what is brighter than white, and of what is stronger than a display has it (photographs)
    on("hue_bright", "Hue of highlights", "高光色相", false, "curves"),
    // highlights, shadows, whites and blacks by the tones that are seen, up to white and down to black, and to where camera RAW ends (photographs; with it keep_ends says nothing)
    on("tone_seen", "Tones as they are seen", "按所见调影调", false, "primary"),
];
/// What tracking writes into a window.
pub const TRACKED: [&str; 5] = ["track_pos", "track_scale", "track_rotation", "track_shear", "track_persp"];
/// center/size in 0..1 of frame width/height (size = half extents).
static WINDOW: [ParamDef; wp::COUNT] = [
    v2("center", "Center", "中心", [0.5, 0.5], [-4., 5.], U, "", "window"),
    v2("size", "Size", "大小", [0.2, 0.3], [0., 8.], U, "", "window"),
    ang("rotation", "Rotation", "旋转", 0., "window"),
    v4("softness", "Softness", "柔化", [0.1; 4], [0., 4.], U, "window"),
    f("opacity", "Opacity", "不透明度", 1., U, U, "", "window"),
    v2("track_pos", "Track offset", "跟踪位移", [0., 0.], [-4., 4.], [-1., 1.], "", "tracking"),
    f("track_scale", "Track scale", "跟踪缩放", 1., [0.01, 100.], [0.01, 4.], "", "tracking"),
    ang("track_rotation", "Track rotation", "跟踪旋转", 0., "tracking"),
    // stretch along x against y and shear, logarithmic; tilt away from the picture, per picture height
    v2("track_shear", "Track shear", "跟踪切变", [0., 0.], [-4., 4.], [-1., 1.], "", "tracking"),
    v2("track_persp", "Track perspective", "跟踪透视", [0., 0.], [-16., 16.], [-1., 1.], "", "tracking"),
    // which of its kept outlines (`pn_model::shapes`): its keys are those of the points
    f("shape", "Shape", "形状", 0., [0., 4096.], [0., 4096.], "", "shapes"),
    // of an outline: what is done to its mask before its softness, as with the key of a qualifier (denoise, clean black, clean white, blur)
    v4("matte_clean", "Clean", "净化", [0., 0., 1., 0.], [0., 100.], U, "matte"),
    f("matte_grow", "Shrink / grow", "收缩/扩展", 0., [-100., 100.], [-20., 20.], "px", "matte"),
    f("matte_inout", "In/out ratio", "内外比", 0., [-1., 1.], [-1., 1.], "", "matte"),
    v2("matte_clip", "Clip", "裁切", [0., 1.], U, U, "", "matte"),
];
/// Those of a mixer of nodes: its pictures are opaque, a stencil has nothing to hold.
pub const MIX_MODES: &[&str] = BLEND_MODES.split_at(23).0;
static LAYER: [ParamDef; lp::COUNT] = [ch("blend", "Composite", "合成模式", MIX_MODES, 0, "mixer"), f("opacity", "Opacity", "不透明度", 1., U, U, "", "mixer"),
    // of a parallel mixer
    ch("join", "Branches", "分支合成", &["average", "sum"], 0, "mixer")];
static TRANSFORM_NODE: [ParamDef; tn::COUNT] = [txt("in_space", "Input Space", "输入空间", "transform"), txt("out_space", "Output Space", "输出空间", "transform"), ch("tone_map", "Tone Mapping", "色调映射", TONEMAP, 0, "transform"), on("gamut_map", "Gamut Compression", "色域压缩", false, "transform")];

macro_rules! schema_fn { ($($n:ident = $id:literal, $en:literal, $zh:literal, $cat:literal, $t:ident;)*) => { $(pub fn $n() -> &'static ParamSchema { static S: ParamSchema = ParamSchema { id: $id, en: $en, zh: $zh, category: $cat, defs: &$t, flags: 0 }; &S })* } }
schema_fn! {
    clip_video = "clip_video", "Video", "视频", "clip", CLIP_VIDEO;
    clip_audio = "clip_audio", "Audio", "音频", "clip", CLIP_AUDIO;
    track_audio = "track_audio", "Channel Strip", "通道条", "audio", TRACK_AUDIO;
    node = "node", "Corrector", "校正器", "grade", NODE;
    window = "window", "Window", "窗口", "grade", WINDOW;
    layer = "mixer", "Mixer", "混合器", "grade", LAYER;
    transform_node = "transform_node", "Colour Space Transform", "色彩空间转换", "grade", TRANSFORM_NODE;
    title = "title", "Title", "标题", "title", TITLE;
    output_sizing = "output_sizing", "Output sizing", "输出尺寸", "grade", OUTPUT_SIZING;
    reference_sizing = "reference_sizing", "Reference sizing", "参考尺寸", "grade", REFERENCE_SIZING;
    job = "job", "Render job", "渲染任务", "render", JOB;
}

pub mod fx_flags {
    /// No neighbourhood access: can be fused into the grade shader.
    pub const PIXELWISE: u32 = 1;
    pub const TEMPORAL: u32 = 2;
    /// Changes alpha/coverage.
    pub const ALPHA: u32 = 4;
    pub const GENERATIVE: u32 = 8;
    /// Depends on time even with static params.
    pub const ANIMATES: u32 = 16;
    /// A transition whose middle is one colour: its pictures are taken at a quarter.
    pub const THROUGH_COLOR: u32 = 32;
    /// An effect that does the same wherever a picture lies: in a composition it keeps what lies outside of the frame. The others have a middle, edges or a
    /// size that is the frame's, or measure all of it.
    pub const ANYWHERE: u32 = 64;
}
/// What an effect begins with that is added now, where one that says nothing is as it was in earlier versions: (effect, parameter, value).
const FROM_NOW_ON: &[(&str, &str, f32)] = &[("chromatic_correction", "method", 1.0)];
/// For an effect that is added or reset; what it says already stays.
pub fn begin(kind: &str, p: &mut crate::ParamSet) {
    for (_, id, v) in FROM_NOW_ON.iter().filter(|x| x.0 == kind && p.is_default(x.1)).collect::<Vec<_>>() {
        if let Some(s) = video_fx(kind) {
            let _ = p.set_f(s, id, *v);
        }
    }
}
fn find(l: &'static [ParamSchema], id: &str) -> Option<&'static ParamSchema> { l.iter().find(|s| s.id == id) }
// (those of plug-ins behind the ones that are built in: who uses none asks nothing more)
pub fn video_fx(id: &str) -> Option<&'static ParamSchema> {
    if id.starts_with(crate::plugins::OFX) {
        return crate::plugins::find(id);
    }
    find(VIDEO_FX, id).or_else(|| crate::plug::schema(id, crate::plug::Kind::Effect))
}
pub fn transition(id: &str) -> Option<&'static ParamSchema> { find(TRANSITIONS, id).or_else(|| of_others(id, crate::plug::Kind::Transition)) }
pub fn generator(id: &str) -> Option<&'static ParamSchema> { if id == crate::spectrum::ID { Some(&crate::schemas_fx::SPECTRUM) } else { find(GENERATORS, id).or_else(|| of_others(id, crate::plug::Kind::Generator)) } }
fn of_others(id: &str, kind: crate::plug::Kind) -> Option<&'static ParamSchema> { if id.starts_with(crate::plugins::OFX) || id.starts_with(crate::plugins::OGRAF) { crate::plugins::find_as(id, kind) } else { crate::plug::schema(id, kind) } }
/// Those that are built in, and those of plug-ins.
pub fn all_video_fx() -> impl Iterator<Item = &'static ParamSchema> {
    with_others(VIDEO_FX, crate::plug::Kind::Effect)
}
fn with_others(own: &'static [ParamSchema], kind: crate::plug::Kind) -> impl Iterator<Item = &'static ParamSchema> { own.iter().chain(crate::plug::schemas(kind)).chain(crate::plugins::openfx(kind)) }
pub fn all_transitions() -> impl Iterator<Item = &'static ParamSchema> { with_others(TRANSITIONS, crate::plug::Kind::Transition) }
pub fn all_generators() -> impl Iterator<Item = &'static ParamSchema> { with_others(GENERATORS, crate::plug::Kind::Generator) }
pub fn audio_fx(id: &str) -> Option<&'static ParamSchema> { if crate::plugins::hosted(id) { crate::plugins::find(id) } else { find(AUDIO_FX, id) } }

/// Sound of a generator: frequency and level (dBFS) of the tone that goes with it. Bars of SMPTE have theirs at -20, those of EBU and ITU at -18.
pub fn tone_of(generator: &str, params: &crate::ParamSet) -> Option<(f64, f64)> {
    match generator {
        "smpte_bars" => Some((1000.0, -20.0)),
        "ebu_bars" | "bt2111_bars" => Some((1000.0, -18.0)),
        "tone" => {
            let v = |id: &str| params.value(self::generator("tone").expect("a generator"), id, pn_base::Time::ZERO)[0] as f64;
            Some((v("hz"), v("level")))
        }
        _ => None,
    }
}
/// Generators that are heard and not seen.
pub fn sound_alone(generator: &str) -> bool {
    matches!(generator, "tone" | "ltc")
}
/// Sound of a generator of time code (LTC): its level, dBFS.
pub fn ltc_of(generator: &str, params: &crate::ParamSet) -> Option<f64> {
    (generator == "ltc").then(|| params.value(self::generator("ltc").expect("a generator"), "level", pn_base::Time::ZERO)[0] as f64)
}
/// A look of titles. `json`: its parameters; `tall` and `square`: what is different in frames of these shapes.
pub struct TitlePreset { pub id: &'static str, pub en: &'static str, pub zh: &'static str, pub cat: &'static str, pub json: &'static str, pub tall: &'static str, pub square: &'static str }
impl TitlePreset {
    pub(crate) const fn tall(mut self, json: &'static str) -> TitlePreset {
        self.tall = json;
        self
    }
    pub(crate) const fn square(mut self, json: &'static str) -> TitlePreset {
        self.square = json;
        self
    }
    /// Its parameters in frames of this shape.
    pub fn params(&self, w: u32, h: u32) -> serde_json::Result<crate::ParamSet> {
        let mut p: crate::ParamSet = serde_json::from_str(self.json)?;
        p.merge(&self.shaped(w, h)?);
        Ok(p)
    }
    /// What is different in frames of this shape.
    fn shaped(&self, w: u32, h: u32) -> serde_json::Result<crate::ParamSet> {
        let shape = w as f32 / h.max(1) as f32;
        let over = if shape < 0.7 { self.tall } else if shape < 1.3 { self.square } else { "" };
        if over.is_empty() { Ok(Default::default()) } else { serde_json::from_str(over) }
    }
}
/// What a new track of subtitles begins with in frames of this shape. It is said on the track: one that was stored keeps what it looked like.
pub fn subtitle_style(w: u32, h: u32) -> crate::ParamSet {
    TITLE_PRESETS.iter().find(|p| p.id == "subtitle").and_then(|p| p.shaped(w, h).ok()).unwrap_or_default()
}
