//! Video effects, transitions and generators. Ids, parameter order and choice order are part of the file format: append only.
//!
//! Units: "px@1080" = pixels of a 1080-line frame (multiply by frame height / 1080), centers and corners are 0..1 of the frame with
//! (0,0) top left, angles are degrees clockwise, "%" is 0-100, Hz is per second of clip time. Colors are sRGB-encoded (see `ParamDef`).
//! Every VIDEO_FX ends with `mix`: the result is blended over the untouched input by mix %. Transitions take progress 0..1 from the engine.
use crate::params::ParamType::{Vec3, Vec4};
use crate::params::{ParamDef, ParamSchema};
use crate::schemas::fx_flags::{ALPHA, ANIMATES, ANYWHERE, GENERATIVE, PIXELWISE, TEMPORAL, THROUGH_COLOR};
use crate::schemas::{BLEND_MODES, NRM, NRR, TONEMAP, ang, ch, col, f, int, on, p, txt, v2};

const P100: [f32; 2] = [0., 100.];
const N100: [f32; 2] = [-100., 100.];
const U: [f32; 2] = [0., 1.];
const POS: [f32; 2] = [-4., 5.];
const WHITE: [f32; 4] = [1.; 4];
const BLACK: [f32; 4] = [0., 0., 0., 1.];
const fn pct(id: &'static str, en: &'static str, zh: &'static str, def: f32, group: &'static str) -> ParamDef { f(id, en, zh, def, P100, P100, "%", group) }
const fn bi(id: &'static str, en: &'static str, zh: &'static str, def: f32, group: &'static str) -> ParamDef { f(id, en, zh, def, N100, N100, "%", group) }
const fn px(id: &'static str, en: &'static str, zh: &'static str, def: f32, max: f32, ui: f32, group: &'static str) -> ParamDef { f(id, en, zh, def, [0., max], [0., ui], "px@1080", group) }
const fn pt(id: &'static str, en: &'static str, zh: &'static str, def: [f32; 2], group: &'static str) -> ParamDef { v2(id, en, zh, def, POS, U, "", group) }
const fn unit(id: &'static str, en: &'static str, zh: &'static str, def: f32, group: &'static str) -> ParamDef { f(id, en, zh, def, U, U, "", group) }
const fn hz(id: &'static str, en: &'static str, zh: &'static str, def: f32, group: &'static str) -> ParamDef { f(id, en, zh, def, [0., 60.], [0., 15.], "Hz", group) }
/// The levels of an effect of light count from what is bright in the clip (`pn_render::automatic`): light of a threshold is light of the scene, and what is
/// far above it counts no more than the white of a display. Off: as in files of minor version 1, where a threshold was a number of a picture for a display.
const SCENE_LIGHT_LIGHT: ParamDef = on("scene_light", "Scene Light Levels", "按场景光计算", true, "light");
const SCENE_LIGHT_BOKEH: ParamDef = on("scene_light", "Scene Light Levels", "按场景光计算", true, "bokeh");
const SCENE_LIGHT_TEXTURE: ParamDef = on("scene_light", "Scene Light Levels", "按场景光计算", true, "texture");
/// Where in the depth of a picture: 0 what is nearest, 1 what is farthest (`pn_vision::depth`).
const DISTANCE: ParamDef = unit("distance", "Focus Distance", "对焦距离", 0.25, "focus");
const MIX: ParamDef = pct("mix", "Mix", "混合", 100., "output");
const CENTER: ParamDef = pt("center", "Center", "中心", [0.5, 0.5], "shape");
const EDGES: ParamDef = ch("edge", "Edges", "边缘处理", EDGE, 0, "output");
const SEED: ParamDef = int("seed", "Random Seed", "随机种子", 0., [0., 9999.], "random");

const EDGE: &[&str] = &["clamp", "mirror", "wrap"];
const EDGE_A: &[&str] = &["clamp", "mirror", "wrap", "transparent"];
const DIR: &[&str] = &["left", "right", "up", "down"];
const AXIS: &[&str] = &["both", "horizontal", "vertical"];
const IRIS: &[&str] = &["circle", "rectangle", "diamond", "triangle", "star", "heart", "oval", "square", "pentagon", "hexagon", "cross", "arrow", "eye"];
const LIGHT: &[&str] = &["display", "linear"];
const SPLIT: &[&str] = &["horizontal", "vertical", "both"];
const BANDS: &[&str] = &["blinds", "bands", "checkers"];
const GRADIENTS: &[&str] = &["clouds", "ink", "diagonal", "radial", "stripes", "grain"];
const FILL: &[&str] = &["blurred", "scaled", "mirrored", "solid"];
const MATTE_FIT: &[&str] = &["fill", "stretch"];
const XFADE: &[&str] = &["linear", "equal_power", "s_curve", "exponential", "logarithmic"];
pub(crate) const EASES: &[&str] = &["auto", "linear", "smooth", "s_curve", "ease_in", "ease_out", "custom"];
pub(crate) const MISSING: &[&str] = &["freeze", "bounce", "repeat"];
const TILT: &[&str] = &["linear", "ellipse"];
const FOCUS: &[&str] = &["off", "linear", "ellipse", "depth"];
const DEPTH_VIEW: &[&str] = &["map", "matte"];
/// `classic` is how it was before `precise` came: an effect that does not say it (a film of then) looks as it did. New ones are `precise` (`schemas::begin`; haze and
/// clarity: those of photographs).
const FRINGES: &[&str] = &["classic", "precise"];
const FOCUS_BY: &[&str] = &["point", "distance", "subject"];
const RAYS_FROM: &[&str] = &["point", "direction"];
const RAYS_OF: &[&str] = &["highlights", "coverage", "outlines"];
const RELIEF: &[&str] = &["grey", "color"];
const HALFTONE: &[&str] = &["ink", "cmyk", "rgb"];
const DITHER: &[&str] = &["ordered", "noise"];
const ECHO: &[&str] = &["average", "lighten", "darken", "behind"];
const TIME_MAP: &[&str] = &["rows", "columns", "radial", "brightness", "noise"];
const RECOVER: &[&str] = &["soft_focus", "upscaled", "texture"];
/// How detail comes back: by the terms of a series, or by a network of Pounce's own (`pn_vision::detail`).
const RECOVER_BY: &[&str] = &["series", "network"];
const MOSAIC: &[&str] = &["square", "hexagon", "triangle", "dot"];
const REGION: &[&str] = &["full", "rectangle", "ellipse"];
const GLOW_BLEND: &[&str] = &["add", "screen", "soft_light"];
const CA: &[&str] = &["radial", "linear"];
const EDGE_STYLE: &[&str] = &["edges", "outline", "neon", "sketch"];
const LEVELS: &[&str] = &["rgb", "luma"];
const MIRROR: &[&str] = &["left_to_right", "right_to_left", "top_to_bottom", "bottom_to_top", "quad"];
const CHANNELS: &[&str] = &["rgb", "luma", "red", "green", "blue"];
const VIEW: &[&str] = &["result", "matte", "source"];
const SHAPE: &[&str] = &["ellipse", "rectangle", "polygon", "star", "heart"];
const STROKE: &[&str] = &["inside", "center", "outside"];
const FILM: &[&str] = &["neutral_print", "warm_print", "cool_print", "negative", "reversal", "bleach_bypass", "faded", "monochrome"];
const INTERP: &[&str] = &["tetrahedral", "trilinear"];
const OCIO_MODE: &[&str] = &["space", "display", "look", "file", "cdl"];
/// What the configuration says of a cube (linear where it says nothing).
const OCIO_INTERP: &[&str] = &["default", "tetrahedral", "linear"];
const FLICKER: &[&str] = &["auto", "lights_50hz", "lights_60hz", "time_lapse"];
const FLARE: &[&str] = &["spherical", "anamorphic", "starburst", "warm"];
const WARP: &[&str] = &["ripple", "wave", "pinch", "twirl", "fisheye", "dent", "vortex", "spherize"];

// ------------------------------------------------------------------ transitions
// Every picture transition ends with `ease ease_from ease_to missing` (see `transition.rs`): how its progress runs and what stands in for media
// that does not exist.
const T: &str = "transition";
const STYLE: &str = "style";
const EDGE_WIDTH: ParamDef = px("border", "Border", "边框宽度", 0., 400., 60., STYLE);
const EDGE_COLOR: ParamDef = col("border_color", "Border Colour", "边框颜色", WHITE, STYLE);
const SOFTNESS: ParamDef = pct("softness", "Softness", "柔化", 0., T);
const REVERSE: ParamDef = on("reverse", "Reverse", "反向", false, T);
const MIDDLE: ParamDef = pt("center", "Center", "中心", [0.5, 0.5], T);
const DIRECTION: ParamDef = ch("direction", "Direction", "方向", DIR, 0, T);
const AMOUNT: ParamDef = pct("amount", "Amount", "强度", 50., T);
const SHUTTER: ParamDef = f("motion_blur", "Motion Blur", "运动模糊", 50., P100, P100, "%", STYLE);
macro_rules! trans { ($id:literal, $en:literal, $zh:literal, $cat:literal, $flags:expr, [$($d:expr),*]) => { ParamSchema { id: $id, en: $en, zh: $zh, category: $cat, flags: $flags, defs: &[$($d,)*
    ch("ease", "Easing", "缓动", EASES, 0, "ease"),
    v2("ease_from", "Curve Start", "曲线起点手柄", [0.42, 0.], U, U, "", "ease"),
    v2("ease_to", "Curve End", "曲线终点手柄", [0.58, 1.], U, U, "", "ease"),
    ch("missing", "Missing Media", "缺少的素材", MISSING, 0, "handles"),
] } } }
pub static TRANSITIONS: &[ParamSchema] = &[
    trans!("cross_dissolve", "Cross Dissolve", "交叉叠化", "dissolve", PIXELWISE, [ch("light", "Mix in", "混合于", LIGHT, 0, T)]),
    trans!("additive_dissolve", "Additive Dissolve", "叠加溶解", "dissolve", PIXELWISE, []),
    trans!("film_dissolve", "Film Dissolve", "胶片溶解", "dissolve", PIXELWISE, []),
    trans!("dip_to_color", "Dip to Colour", "闪色", "dissolve", PIXELWISE | THROUGH_COLOR, [col("color", "Colour", "颜色", BLACK, T), pct("out", "Share of the Way Out", "淡出所占比例", 50., T), int("hold", "Hold Frames", "停留帧数", 0., [0., 600.], T)]),
    trans!("wipe", "Wipe", "划像", "wipe", PIXELWISE, [ang("angle", "Angle", "角度", 0., T), SOFTNESS, EDGE_WIDTH, EDGE_COLOR]),
    trans!("iris", "Iris", "光圈划像", "wipe", PIXELWISE, [ch("shape", "Shape", "形状", IRIS, 0, T), MIDDLE, SOFTNESS, ang("rotation", "Rotation", "旋转", 0., T), REVERSE, EDGE_WIDTH, EDGE_COLOR]),
    trans!("clock_wipe", "Clock Wipe", "时钟划像", "wipe", PIXELWISE, [SOFTNESS, on("clockwise", "Clockwise", "顺时针", true, T), ang("angle", "Start Angle", "起始角度", 0., T), int("blades", "Hands", "指针数", 1., [1., 12.], T), MIDDLE, EDGE_WIDTH, EDGE_COLOR]),
    trans!("barn_door", "Barn Door", "对开门", "wipe", PIXELWISE, [ang("angle", "Angle", "角度", 0., T), SOFTNESS, REVERSE, EDGE_WIDTH, EDGE_COLOR, f("motion_blur", "Motion Blur", "运动模糊", 0., P100, P100, "%", STYLE)]),
    trans!("push", "Push", "推移", "motion", 0, [DIRECTION, SHUTTER]),
    trans!("slide", "Slide", "滑出", "motion", 0, [DIRECTION, SHUTTER]),
    trans!("cover", "Cover", "覆盖", "motion", 0, [DIRECTION, SHUTTER]),
    trans!("zoom_blur", "Zoom Blur", "缩放模糊", "motion", 0, [AMOUNT, MIDDLE]),
    trans!("whip_pan", "Whip Pan", "甩镜", "motion", 0, [DIRECTION, AMOUNT]),
    trans!("blur_dissolve", "Blur Dissolve", "模糊叠化", "dissolve", 0, [AMOUNT]),
    trans!("glitch", "Glitch", "故障", "stylize", ANIMATES, [AMOUNT]),
    trans!("luma_fade", "Luma Fade", "亮度淡变", "dissolve", PIXELWISE, [pct("softness", "Softness", "柔化", 25., T), on("invert", "Invert", "反转", false, T)]),
    trans!("spin", "Spin", "旋转", "motion", 0, [AMOUNT]),
    trans!("light_leak", "Light Leak", "漏光", "light", PIXELWISE | GENERATIVE, [col("color", "Colour", "颜色", [1., 0.55, 0.2, 1.], T), pct("amount", "Amount", "强度", 60., T)]),
    trans!("film_burn", "Film Burn", "胶片灼烧", "light", PIXELWISE | GENERATIVE | ANIMATES, [AMOUNT]),
    // middle and half size of the face on either side of the cut, shares of the frame; found when the cut is made smooth, nothing without one
    trans!("morph_cut", "Smooth Cut", "平滑剪切", "dissolve", TEMPORAL, [p("face_a", "Face Before", "切前人脸", Vec4, [0.; 4], [0., 1.], [0., 1.], "", T), p("face_b", "Face After", "切后人脸", Vec4, [0.; 4], [0., 1.], [0., 1.], "", T)]),
    ParamSchema { id: "audio_fade", en: "Audio Crossfade", zh: "音频交叉淡化", category: "audio", flags: 0, defs: &[ch("curve", "Curve", "曲线", XFADE, 1, T)] },
    trans!("non_additive_dissolve", "Non-Additive Dissolve", "非叠加溶解", "dissolve", PIXELWISE, []),
    trans!("flash", "Flash", "闪光", "light", THROUGH_COLOR, [col("color", "Colour", "颜色", WHITE, T), pct("amount", "Amount", "强度", 60., T)]),
    trans!("split", "Split", "分割", "motion", 0, [ch("axis", "Axis", "轴向", SPLIT, 0, T), SHUTTER]),
    trans!("bands", "Bands and Blinds", "条带与百叶窗", "wipe", PIXELWISE, [ch("pattern", "Pattern", "图案", BANDS, 0, T), int("count", "Count", "数量", 8., [2., 64.], T), ang("angle", "Angle", "角度", 0., T), SOFTNESS, EDGE_WIDTH, EDGE_COLOR]),
    trans!("x_wipe", "X Wipe", "X 形划像", "wipe", PIXELWISE, [SOFTNESS, REVERSE, EDGE_WIDTH, EDGE_COLOR, ang("angle", "Angle", "角度", 0., T)]),
    trans!("spiral_wipe", "Spiral Wipe", "螺旋划像", "wipe", PIXELWISE, [f("turns", "Turns", "圈数", 4., [1., 16.], [1., 10.], "", T), on("clockwise", "Clockwise", "顺时针", true, T), SOFTNESS, MIDDLE, EDGE_WIDTH, EDGE_COLOR, ang("angle", "Start Angle", "起始角度", 0., T)]),
    trans!("gradient_wipe", "Gradient Wipe", "渐变划像", "wipe", PIXELWISE | GENERATIVE, [ch("pattern", "Pattern", "图案", GRADIENTS, 0, T), pct("softness", "Softness", "柔化", 30., T), f("scale", "Scale", "缩放", 100., [10., 1000.], [25., 400.], "%", T), on("invert", "Invert", "反转", false, T), EDGE_WIDTH, EDGE_COLOR]),
    trans!("page_turn", "Page Turn", "翻页", "motion", 0, [ang("angle", "Angle", "角度", 20., T), f("radius", "Curl Radius", "卷曲半径", 120., [20., 1000.], [40., 400.], "px@1080", T), pct("shadow", "Shadow", "阴影", 60., STYLE)]),
    trans!("cube", "Cube", "立方体", "motion", 0, [DIRECTION, pct("shading", "Shading", "明暗", 50., STYLE)]),
    trans!("flip", "Flip", "翻转", "motion", 0, [DIRECTION, pct("shading", "Shading", "明暗", 50., STYLE)]),
    trans!("pixelate", "Pixelate", "像素化", "stylize", 0, [f("size", "Largest Block", "最大方块", 120., [4., 540.], [16., 270.], "px@1080", T)]),
    trans!("matte_wipe", "Image Wipe", "图像划像", "wipe", PIXELWISE, [txt("media", "Picture", "画面", T), f("low", "First", "最先", 0., P100, P100, "%", T), f("high", "Last", "最后", 100., P100, P100, "%", T), pct("softness", "Softness", "柔化", 10., T), on("invert", "Invert", "反转", false, T), ch("fit", "Scaling", "缩放方式", MATTE_FIT, 0, T), on("stretch", "As Long as the Transition", "与转场等长", false, T), EDGE_WIDTH, EDGE_COLOR]),
    trans!("shake", "Shake", "震动", "motion", ANIMATES, [AMOUNT, f("frequency", "Frequency", "频率", 12., [1., 30.], [2., 24.], "Hz", T), SHUTTER]),
    trans!("film_strip", "Film Strip", "胶片条", "motion", 0, [DIRECTION, int("frames", "Frames", "经过帧数", 2., [1., 8.], T), SHUTTER]),
];

// ------------------------------------------------------------------ generators
macro_rules! table { ($($id:literal, $en:literal, $zh:literal, $cat:literal, $flags:expr, $defs:ident;)*) => { &[$(ParamSchema { id: $id, en: $en, zh: $zh, category: $cat, flags: $flags, defs: &$defs }),*] } }
static NONE: [ParamDef; 0] = [];
static SOLID: [ParamDef; 1] = [col("color", "Colour", "颜色", [0.5, 0.5, 0.5, 1.], "generator")];
static GRADIENT: [ParamDef; 4] = [col("color_a", "Colour A", "颜色 A", BLACK, "generator"), col("color_b", "Colour B", "颜色 B", WHITE, "generator"), ang("angle", "Angle", "角度", 0., "generator"), on("radial", "Radial", "径向", false, "generator")];
static RAMP: [ParamDef; 1] = [int("steps", "Steps (0 = smooth)", "阶数 (0 = 平滑)", 0., [0., 256.], "generator")];
static CHECKER: [ParamDef; 3] = [f("size", "Size", "大小", 60., [1., 1080.], [4., 400.], "px@1080", "generator"), col("a", "Colour A", "颜色 A", [0.25, 0.25, 0.25, 1.], "generator"), col("b", "Colour B", "颜色 B", [0.75, 0.75, 0.75, 1.], "generator")];
static NOISE: [ParamDef; 3] = [f("scale", "Scale", "缩放", 120., [1., 4000.], [4., 800.], "px@1080", "generator"), hz("speed", "Speed", "速度", 1., "generator"), pct("contrast", "Contrast", "对比度", 50., "generator")];
static GRID: [ParamDef; 3] = [f("spacing", "Spacing", "间距", 120., [2., 2000.], [8., 540.], "px@1080", "generator"), f("width", "Line Width", "线宽", 2., [0.1, 200.], [0.5, 20.], "px@1080", "generator"), col("color", "Colour", "颜色", WHITE, "generator")];
static ZONE: [ParamDef; 1] = [f("freq", "Edge Frequency (1 = Nyquist)", "边缘频率 (1 = 奈奎斯特)", 1., [0.01, 8.], [0.05, 2.], "", "generator")];
static EBU: [ParamDef; 1] = [ch("level", "Level", "电平", &["75", "100"], 0, "generator")];
static TIMER: [ParamDef; 8] = [
    ch("mode", "Counts", "计时方式", &["up", "down"], 0, "timer"),
    f("start", "From", "起始", 0., [0., 360000.], [0., 600.], "s", "timer"),
    ch("format", "Format", "格式", &["minutes", "hours", "tenths", "seconds", "hundredths", "frames"], 0, "timer"),
    px("size", "Font Size", "字号", 120., 2000., 400., "timer"),
    v2("position", "Position", "位置", [0.5, 0.5], [-4., 5.], [0., 1.], "", "timer"),
    col("color", "Colour", "颜色", [1.; 4], "timer"),
    int("weight", "Weight", "字重", 600., [100., 900.], "timer"),
    on("plate", "Plate", "底板", false, "timer"),
];
static BT2111: [ParamDef; 1] = [ch("signal", "Signal", "信号", &["hlg", "pq", "pq_full"], 0, "generator")];
/// LTC of SMPTE ST 12-1 that says the timecode of the timeline where it plays; -18 dBFS as a tone.
static LTC: [ParamDef; 1] = [f("level", "Level", "电平", -18., [-60., 0.], [-40., 0.], "dBFS", "generator")];
static TONE: [ParamDef; 2] = [f("hz", "Frequency", "频率", 1000., [10., 20000.], [20., 10000.], "Hz", "generator"), f("level", "Level", "电平", -18., [-120., 0.], [-40., 0.], "dBFS", "generator")];
static PALETTE: [ParamDef; 11] = [
    int("count", "Colours", "颜色数", 5., [1., 8.], "palette"),
    ch("layout", "Layout", "排列", &["columns", "rows", "strip"], 0, "palette"),
    on("labels", "Colour Codes", "色值", true, "palette"),
    col("color1", "Colour 1", "颜色 1", [0.16, 0.22, 0.29, 1.], "palette"),
    col("color2", "Colour 2", "颜色 2", [0.35, 0.47, 0.55, 1.], "palette"),
    col("color3", "Colour 3", "颜色 3", [0.64, 0.69, 0.66, 1.], "palette"),
    col("color4", "Colour 4", "颜色 4", [0.87, 0.78, 0.62, 1.], "palette"),
    col("color5", "Colour 5", "颜色 5", [0.79, 0.49, 0.29, 1.], "palette"),
    col("color6", "Colour 6", "颜色 6", [0.53, 0.27, 0.2, 1.], "palette"),
    col("color7", "Colour 7", "颜色 7", [0.28, 0.17, 0.17, 1.], "palette"),
    col("color8", "Colour 8", "颜色 8", [0.93, 0.92, 0.88, 1.], "palette"),
];
/// Made of a sound by a command (`crate::spectrum`), and not in the list of those that anybody can place.
pub static SPECTRUM: ParamSchema = ParamSchema {
    id: "spectrum",
    en: "Audio Spectrum",
    zh: "音频频谱",
    category: "utility",
    flags: GENERATIVE | ANIMATES | ALPHA,
    defs: &[
        ch("style", "Style", "样式", &["bars", "mirrored", "wave", "ring"], 0, "spectrum"),
        col("color", "Colour", "颜色", WHITE, "spectrum"),
        col("color_b", "Colour at the End", "末端颜色", WHITE, "spectrum"),
        int("count", "Bars", "条数", 48., [4., 128.], "spectrum"),
        pct("thickness", "Thickness", "粗细", 60., "spectrum"),
        on("round", "Rounded", "圆角", true, "spectrum"),
        pct("width", "Width", "宽度", 70., "spectrum"),
        pct("height", "Height", "高度", 25., "spectrum"),
        v2("position", "Position", "位置", [0.5, 0.88], [-4., 5.], [0., 1.], "", "spectrum"),
    ],
};
static TIMECODE: [ParamDef; 2] = [f("size", "Font Size", "字号", 64., [1., 1000.], [8., 300.], "px@1080", "generator"), pt("position", "Position", "位置", [0.5, 0.92], "generator")];
pub static GENERATORS: &[ParamSchema] = table! {
    "solid", "Solid Colour", "纯色", "color", GENERATIVE | PIXELWISE | ALPHA, SOLID;
    "gradient", "Gradient", "渐变", "color", GENERATIVE | PIXELWISE | ALPHA, GRADIENT;
    "smpte_bars", "SMPTE Bars", "SMPTE 彩条", "test", GENERATIVE | PIXELWISE, NONE;
    "ramp", "Grey Ramp", "灰阶", "test", GENERATIVE | PIXELWISE, RAMP;
    "color_checker", "Colour Checker", "色卡", "test", GENERATIVE | PIXELWISE, NONE;
    "checkerboard", "Checkerboard", "棋盘格", "test", GENERATIVE | PIXELWISE | ALPHA, CHECKER;
    "noise", "Noise", "噪波", "texture", GENERATIVE | PIXELWISE | ANIMATES, NOISE;
    "grid", "Grid", "网格", "test", GENERATIVE | PIXELWISE | ALPHA, GRID;
    "zone_plate", "Zone Plate", "同心圆测试图", "test", GENERATIVE | PIXELWISE, ZONE;
    "countdown", "Countdown Leader", "倒计时片头", "utility", GENERATIVE | ANIMATES, NONE;
    "timecode", "Timecode", "时间码", "utility", GENERATIVE | ANIMATES | ALPHA, TIMECODE;
    "ebu_bars", "EBU Bars", "EBU 彩条", "test", GENERATIVE | PIXELWISE, EBU;
    "timer", "Timer", "计时器", "utility", GENERATIVE | ANIMATES | ALPHA, TIMER;
    "bt2111_bars", "BT.2111 HDR Bars", "BT.2111 HDR 彩条", "test", GENERATIVE | PIXELWISE, BT2111;
    "palette", "Colour Palette", "配色", "color", GENERATIVE | PIXELWISE | ALPHA, PALETTE;
    "tone", "Test Tone", "测试音", "test", GENERATIVE | ALPHA, TONE;
    "ltc", "LTC Timecode", "LTC 时间码", "utility", GENERATIVE | ALPHA, LTC;
};

// ------------------------------------------------------------------ video effects: blur & sharpen
const ACROSS: ParamDef = pct("horizontal", "Horizontal", "水平强度", 100., "blur");
const DOWN: ParamDef = pct("vertical", "Vertical", "垂直强度", 100., "blur");
static VECTOR_BLUR: [ParamDef; 3] = [f("shutter", "Shutter", "快门", 50., [0., 400.], [0., 100.], "%", "blur"), f("longest", "Longest Blur", "最长模糊", 160., [4., 480.], [4., 480.], "px@1080", "blur"), MIX];
static GAUSSIAN_BLUR: [ParamDef; 6] = [px("radius", "Radius", "半径", 12., 500., 100., "blur"), ch("axis", "Direction", "方向", AXIS, 0, "blur"), ACROSS, DOWN, EDGES, MIX];
static BOX_BLUR: [ParamDef; 6] = [px("radius", "Radius", "半径", 12., 500., 100., "blur"), ACROSS, DOWN, int("passes", "Passes", "次数", 1., [1., 5.], "blur"), EDGES, MIX];
static DIRECTIONAL_BLUR: [ParamDef; 4] = [ang("angle", "Angle", "角度", 0., "blur"), px("length", "Length", "长度", 40., 2000., 300., "blur"), EDGES, MIX];
static RADIAL_BLUR: [ParamDef; 6] = [f("amount", "Arc", "弧度", 10., [0., 360.], [0., 60.], "°", "blur"), ACROSS, DOWN, CENTER, EDGES, MIX];
static ZOOM_BLUR: [ParamDef; 6] = [pct("amount", "Amount", "强度", 20., "blur"), ACROSS, DOWN, CENTER, EDGES, MIX];
static LENS_BLUR: [ParamDef; 17] = [
    px("radius", "Radius", "半径", 20., 300., 80., "blur"),
    int("blades", "Blades (0 = round)", "光圈叶片 (0 = 圆形)", 0., [0., 12.], "bokeh"),
    ang("rotation", "Rotation", "旋转", 0., "bokeh"),
    pct("curvature", "Blade Curvature", "叶片弧度", 30., "bokeh"),
    f("anamorphic", "Anamorphic Ratio", "变形宽高比", 1., [0.25, 4.], [0.5, 2.], "", "bokeh"),
    pct("boost", "Highlight Boost", "高光增强", 20., "bokeh"),
    f("threshold", "Highlight Threshold", "高光阈值", 0.8, [0., 64.], [0., 8.], "", "bokeh").auto(),
    pct("cat_eye", "Cat's Eye", "猫眼", 0., "bokeh"), EDGES, SCENE_LIGHT_BOKEH,
    ch("focus", "Focus Gradient", "焦点渐变", FOCUS, 0, "focus"), pt("center", "Center", "中心", [0.5, 0.5], "focus"), ang("angle", "Angle", "角度", 0., "focus"),
    f("width", "Focus Width", "清晰范围", 0.15, [0., 2.], [0., 1.], "", "focus"), f("feather", "Feather", "羽化", 0.25, [0., 2.], [0., 1.], "", "focus"),
    DISTANCE, MIX,
];
static TILT_SHIFT: [ParamDef; 8] = [
    ch("shape", "Shape", "形状", TILT, 0, "shape"), CENTER, ang("angle", "Angle", "角度", 0., "shape"),
    f("width", "Focus Width", "清晰范围", 0.15, [0., 2.], [0., 1.], "", "shape"), f("feather", "Feather", "羽化", 0.25, [0., 2.], [0., 1.], "", "shape"),
    px("radius", "Blur Radius", "模糊半径", 24., 300., 80., "blur"), bi("saturation", "Saturation", "饱和度", 0., "look"), MIX,
];
static SHARPEN: [ParamDef; 3] = [f("amount", "Amount", "强度", 50., [0., 400.], P100, "%", "sharpen"), pct("noise_protect", "Noise Protection", "噪点保护", 20., "sharpen"), MIX];
static UNSHARP_MASK: [ParamDef; 6] = [
    f("amount", "Amount", "强度", 100., [0., 500.], [0., 300.], "%", "sharpen"), f("radius", "Radius", "半径", 2., [0.1, 100.], [0.2, 20.], "px@1080", "sharpen"),
    pct("threshold", "Threshold", "阈值", 0., "sharpen"), pct("edges", "Edges Only", "仅边缘", 0., "sharpen"), on("luma", "Luma Only", "仅亮度", true, "sharpen"), MIX,
];
static SOFT_FOCUS: [ParamDef; 5] = [px("radius", "Radius", "半径", 30., 300., 100., "blur"), pct("amount", "Amount", "强度", 40., "blur"), pct("highlights", "Favor Highlights", "偏向高光", 50., "look"), bi("contrast", "Contrast", "对比度", 0., "look"), MIX];

// ------------------------------------------------------------------ light
static GLOW: [ParamDef; 9] = [
    f("threshold", "Threshold", "阈值", 0.7, [0., 64.], [0., 8.], "", "light").auto(), pct("knee", "Knee", "拐点", 25., "light"), px("radius", "Radius", "半径", 40., 1000., 200., "light"),
    f("intensity", "Intensity", "强度", 80., [0., 1000.], [0., 300.], "%", "light"), col("color", "Tint Colour", "着色", WHITE, "light"), bi("saturation", "Saturation", "饱和度", 0., "light"),
    ch("blend", "Blend", "混合模式", GLOW_BLEND, 0, "light"), SCENE_LIGHT_LIGHT, MIX,
];
static HALATION: [ParamDef; 8] = [
    f("threshold", "Threshold", "阈值", 0.65, [0., 64.], [0., 8.], "", "light").auto(), px("radius", "Radius", "半径", 24., 400., 100., "light"), f("intensity", "Intensity", "强度", 35., [0., 400.], P100, "%", "light"),
    col("color", "Colour", "颜色", [1., 0.32, 0.12, 1.], "light"), pct("spread", "Colour Spread", "色彩扩散", 50., "light"),
    f("background", "Background Gain", "背景增益", 100., [0., 200.], [0., 200.], "%", "light"), SCENE_LIGHT_LIGHT, MIX,
];
static LIGHT_RAYS: [ParamDef; 15] = [
    pt("center", "Light Position", "光源位置", [0.5, 0.2], "shape"), pct("length", "Length", "长度", 50., "light"), f("intensity", "Intensity", "强度", 100., [0., 1000.], [0., 300.], "%", "light"),
    f("threshold", "Threshold", "阈值", 0.6, [0., 64.], [0., 8.], "", "light").auto(), pct("decay", "Decay", "衰减", 40., "light"), col("color", "Tint Colour", "着色", WHITE, "light"), SCENE_LIGHT_LIGHT,
    ch("from", "Come From", "来自", RAYS_FROM, 0, "shape"), ang("angle", "Direction", "方向", 60., "shape"), ch("source", "Light Source", "光源", RAYS_OF, 0, "light"), ch("blend", "Blend", "混合模式", GLOW_BLEND, 0, "light"),
    pct("shimmer", "Shimmer", "闪动", 0., "shimmer"), hz("shimmer_speed", "Shimmer Speed", "闪动速度", 1., "shimmer"), ParamDef { group: "shimmer", ..SEED }, MIX,
];
static SKY_GRADIENT: [ParamDef; 8] = [
    col("color", "Colour", "颜色", [0.25, 0.5, 0.95, 1.], "gradient"), pt("position", "Position", "位置", [0.5, 0.35], "gradient"), ang("angle", "Angle", "角度", 0., "gradient"),
    f("softness", "Transition Width", "过渡宽度", 0.4, [0., 4.], U, "", "gradient"), pct("opacity", "Opacity", "不透明度", 50., "gradient"), ch("blend", "Blend", "混合模式", BLEND_MODES, 3, "gradient"),
    f("exposure", "Exposure", "曝光", 0., [-8., 8.], [-3., 3.], "stops", "gradient"), MIX,
];

// ------------------------------------------------------------------ film & stylize
static FILM_GRAIN: [ParamDef; 9] = [
    pct("amount", "Amount", "强度", 25., "grain"), f("size", "Grain Size", "颗粒大小", 1.2, [0.3, 16.], [0.5, 6.], "px@1080", "grain"), pct("softness", "Softness", "柔化", 30., "grain"), pct("saturation", "Colour Amount", "彩色程度", 30., "grain"),
    pct("shadows", "Shadows", "阴影", 80., "response"), pct("midtones", "Midtones", "中间调", 100., "response"), pct("highlights", "Highlights", "高光", 40., "response"), SEED, MIX,
];
static VIGNETTE: [ParamDef; 8] = [
    bi("amount", "Amount", "强度", 50., "vignette"), pct("size", "Size", "大小", 50., "vignette"), pct("feather", "Feather", "羽化", 60., "vignette"), bi("roundness", "Roundness", "圆度", 0., "vignette"), CENTER,
    pct("highlights", "Protect Highlights", "保护高光", 0., "vignette"), col("color", "Colour", "颜色", BLACK, "vignette"), MIX,
];
static FILM_LOOK: [ParamDef; 18] = [
    ch("stock", "Stock", "胶片类型", FILM, 0, "film"), pct("strength", "Strength", "强度", 100., "film"), bi("contrast", "Contrast", "对比度", 0., "film"), bi("saturation", "Saturation", "饱和度", 0., "film"),
    pct("fade", "Faded Blacks", "褪色黑位", 0., "film"), pct("halation", "Halation", "光晕", 15., "texture"), pct("grain", "Grain", "颗粒", 15., "texture"),
    f("halation_threshold", "Halation Threshold", "光晕阈值", 0.6, [0., 64.], [0., 8.], "", "texture").auto(),
    bi("density", "Colour Density", "色彩密度", 0., "film"), pct("split", "Split Tone", "分离色调", 0., "film"), col("split_shadows", "Shadow Tone", "阴影色调", [0.2, 0.42, 0.5, 1.], "film"), col("split_highlights", "Highlight Tone", "高光色调", [0.95, 0.75, 0.5, 1.], "film"),
    pct("bloom", "Bloom", "泛光", 0., "texture"), pct("flicker", "Flicker", "闪烁", 0., "texture"), pct("weave", "Gate Weave", "画面抖动", 0., "texture"), pct("vignette", "Vignette", "暗角", 0., "texture"), SCENE_LIGHT_TEXTURE, MIX,
];
static OLD_FILM: [ParamDef; 10] = [
    pct("dust", "Dust", "灰尘", 40., "damage"), pct("scratches", "Scratches", "划痕", 40., "damage"), pct("flicker", "Flicker", "闪烁", 30., "damage"), pct("jitter", "Gate Weave", "画面抖动", 30., "damage"), pct("burns", "Burns", "灼痕", 0., "damage"),
    pct("sepia", "Sepia", "棕褐色", 50., "look"), pct("grain", "Grain", "颗粒", 40., "look"), pct("vignette", "Vignette", "暗角", 40., "look"), SEED, MIX,
];
static EDGE_DETECT: [ParamDef; 6] = [
    ch("style", "Style", "样式", EDGE_STYLE, 0, "edges"), pct("threshold", "Threshold", "阈值", 10., "edges"), px("thickness", "Thickness", "粗细", 1.5, 20., 8., "edges"),
    col("color", "Line Colour", "线条颜色", WHITE, "edges"), col("background", "Background Colour", "背景颜色", BLACK, "edges"), MIX,
];
static POSTERIZE: [ParamDef; 4] = [int("levels", "Levels", "色阶数", 6., [2., 64.], "posterize"), ch("mode", "Mode", "模式", LEVELS, 0, "posterize"), pct("softness", "Softness", "柔化", 0., "posterize"), MIX];
static MOSAIC_FX: [ParamDef; 7] = [
    f("size", "Block Size", "块大小", 24., [1., 1000.], [2., 200.], "px@1080", "mosaic"), ch("shape", "Shape", "形状", MOSAIC, 0, "mosaic"),
    ch("region", "Region", "作用区域", REGION, 0, "region"), pt("center", "Region Center", "区域中心", [0.5, 0.5], "region"), v2("region_size", "Region Half Size", "区域半径", [0.15, 0.2], [0., 4.], U, "", "region"), pct("feather", "Region Feather", "区域羽化", 5., "region"), MIX,
];
static MIRROR_FX: [ParamDef; 4] = [ch("mode", "Mode", "模式", MIRROR, 0, "mirror"), CENTER, ang("angle", "Angle", "角度", 0., "mirror"), MIX];
static INVERT: [ParamDef; 2] = [ch("channel", "Channel", "通道", CHANNELS, 0, "invert"), MIX];
static GLITCH: [ParamDef; 9] = [
    pct("amount", "Amount", "强度", 50., "glitch"), f("block", "Block Size", "块大小", 40., [2., 1000.], [4., 300.], "px@1080", "glitch"), px("shift", "Colour Shift", "色彩偏移", 12., 500., 100., "glitch"), pct("noise", "Noise", "噪点", 15., "glitch"),
    hz("speed", "Speed", "速度", 8., "glitch"), pct("chance", "Probability", "概率", 100., "glitch"), pct("mosh", "Data Mosh", "数据残影", 0., "glitch"), SEED, MIX,
];
static SCANLINES: [ParamDef; 5] = [f("spacing", "Spacing", "间距", 4., [1., 200.], [2., 40.], "px@1080", "lines"), pct("thickness", "Thickness", "粗细", 50., "lines"), pct("opacity", "Opacity", "不透明度", 40., "lines"), f("speed", "Scroll Speed", "滚动速度", 0., [-2000., 2000.], [-200., 200.], "px@1080/s", "lines"), MIX];
static KALEIDOSCOPE: [ParamDef; 6] = [int("segments", "Segments", "分段数", 6., [2., 64.], "kaleidoscope"), CENTER, ang("angle", "Angle", "角度", 0., "kaleidoscope"), ang("spin", "Source Rotation", "取样旋转", 0., "kaleidoscope"), f("zoom", "Zoom", "缩放", 1., [0.05, 20.], [0.2, 4.], "", "kaleidoscope"), MIX];
static TINT: [ParamDef; 5] = [col("shadows", "Map Black To", "黑色映射到", BLACK, "tint"), col("highlights", "Map White To", "白色映射到", [1., 0.85, 0.6, 1.], "tint"), pct("amount", "Amount", "强度", 100., "tint"), on("preserve", "Preserve Luminance", "保留亮度", false, "tint"), MIX];
static CHROMATIC_ABERRATION: [ParamDef; 6] = [ch("mode", "Mode", "模式", CA, 0, "fringe"), f("amount", "Amount", "强度", 4., [-200., 200.], [-30., 30.], "px@1080", "fringe"), ang("angle", "Angle", "角度", 0., "fringe"), CENTER, pct("falloff", "Center Falloff", "中心衰减", 50., "fringe"), MIX];

// ------------------------------------------------------------------ matte
static CHROMA_KEY: [ParamDef; 13] = [
    col("color", "Key Colour", "抠像颜色", [0.1, 0.75, 0.25, 1.], "key"), pct("tolerance", "Tolerance", "容差", 30., "key"), pct("softness", "Softness", "柔化", 20., "key"), pct("shadows", "Keep Shadows", "保留阴影", 0., "key"),
    unit("clip_black", "Clip Black", "黑位裁剪", 0., "matte"), unit("clip_white", "Clip White", "白位裁剪", 1., "matte"), f("shrink", "Shrink / Grow", "收缩/扩展", 0., [-50., 50.], [-10., 10.], "px@1080", "matte"), px("blur", "Matte Blur", "蒙版模糊", 0., 100., 20., "matte"),
    pct("despill", "Despill", "去溢色", 60., "spill"), col("spill_color", "Spill Replacement", "溢色替换", [0.5, 0.5, 0.5, 1.], "spill"), pct("light_wrap", "Light Wrap", "光线包裹", 0., "spill"), ch("view", "View", "查看", VIEW, 0, "output"), MIX,
];
static LUMA_KEY: [ParamDef; 8] = [
    unit("low", "Low", "低", 0.1, "key"), unit("high", "High", "高", 1., "key"), unit("low_soft", "Low Softness", "低端柔化", 0.1, "key"), unit("high_soft", "High Softness", "高端柔化", 0., "key"),
    on("invert", "Invert", "反转", false, "key"), px("blur", "Matte Blur", "蒙版模糊", 0., 100., 20., "matte"), ch("view", "View", "查看", VIEW, 0, "output"), MIX,
];
// what lies outside of its outlines is not there
static OUTLINES: [ParamDef; 1] = [MIX];
static SHAPE_MASK: [ParamDef; 9] = [
    ch("shape", "Shape", "形状", SHAPE, 0, "shape"), CENTER, v2("size", "Half Size", "半径", [0.35, 0.35], [0., 8.], U, "", "shape"), ang("rotation", "Rotation", "旋转", 0., "shape"), pct("roundness", "Corner Roundness", "圆角", 0., "shape"),
    int("sides", "Sides / Points", "边数 / 角数", 5., [3., 32.], "shape"), px("feather", "Feather", "羽化", 10., 1000., 200., "shape"), on("invert", "Invert", "反转", false, "shape"), MIX,
];
static DROP_SHADOW: [ParamDef; 8] = [
    col("color", "Colour", "颜色", BLACK, "shadow"), pct("opacity", "Opacity", "不透明度", 50., "shadow"), ang("angle", "Angle", "角度", 135., "shadow"), px("distance", "Distance", "距离", 16., 2000., 200., "shadow"),
    px("blur", "Blur", "模糊", 16., 500., 100., "shadow"), pct("spread", "Spread", "扩展", 0., "shadow"), on("only", "Shadow Only", "仅阴影", false, "shadow"), MIX,
];
static BORDER: [ParamDef; 7] = [
    px("width", "Width", "宽度", 8., 1000., 100., "border"), col("color", "Colour", "颜色", WHITE, "border"), ch("position", "Position", "位置", STROKE, 0, "border"), px("radius", "Corner Radius", "圆角半径", 0., 1000., 200., "border"),
    px("softness", "Softness", "柔化", 0., 200., 40., "border"), pct("opacity", "Opacity", "不透明度", 100., "border"), MIX,
];
/// What is behind a picture that does not fill the frame.
static BACKGROUND_FILL: [ParamDef; 6] = [
    ch("mode", "Mode", "模式", FILL, 0, "fill"), px("blur", "Blur", "模糊", 80., 500., 200., "fill"), f("zoom", "Zoom", "缩放", 1., [1., 8.], [1., 3.], "", "fill"),
    f("brightness", "Brightness", "亮度", 100., [0., 400.], [0., 200.], "%", "fill"), col("color", "Colour", "颜色", BLACK, "fill"), MIX,
];

// ------------------------------------------------------------------ distort
static LENS_DISTORTION: [ParamDef; 6] = [bi("amount", "Distortion", "畸变", 0., "lens"), bi("edge_amount", "Edge Distortion", "边缘畸变", 0., "lens"), CENTER, f("scale", "Scale", "缩放", 1., [0.1, 4.], [0.5, 2.], "", "lens"), ch("edge", "Edges", "边缘处理", EDGE_A, 3, "output"), MIX];
static CORNER_PIN: [ParamDef; 7] = [pt("top_left", "Top Left", "左上", [0., 0.], "corners"), pt("top_right", "Top Right", "右上", [1., 0.], "corners"), pt("bottom_left", "Bottom Left", "左下", [0., 1.], "corners"), pt("bottom_right", "Bottom Right", "右下", [1., 1.], "corners"), px("softness", "Edge Softness", "边缘柔化", 0., 400., 60., "output"), pct("motion_blur", "Motion Blur", "运动模糊", 0., "output"), MIX];
static CAMERA_SHAKE: [ParamDef; 9] = [
    px("amount", "Position Amount", "位移幅度", 12., 500., 80., "shake"), f("rotation", "Rotation Amount", "旋转幅度", 0.5, [0., 45.], [0., 5.], "°", "shake"), f("zoom", "Zoom Amount", "缩放幅度", 0., P100, [0., 10.], "%", "shake"), hz("frequency", "Frequency", "频率", 3., "shake"),
    pct("roughness", "Roughness", "粗糙度", 40., "shake"), pct("motion_blur", "Motion Blur", "运动模糊", 0., "shake"), ch("edge", "Edges", "边缘处理", EDGE_A, 1, "output"), SEED, MIX,
];
static WARP_FX: [ParamDef; 8] = [
    ch("type", "Type", "类型", WARP, 0, "warp"), bi("amount", "Amount", "强度", 30., "warp"), f("frequency", "Frequency", "频率", 6., [0.1, 200.], [0.5, 40.], "", "warp"), ang("angle", "Angle / Phase", "角度 / 相位", 0., "warp"),
    f("speed", "Speed", "速度", 0., [-20., 20.], [-4., 4.], "Hz", "warp"), CENTER, f("radius", "Radius", "半径", 0.5, [0.01, 4.], [0.05, 1.], "", "shape"), MIX,
];

// ------------------------------------------------------------------ restore
static DEBAND: [ParamDef; 5] = [
    pct("strength", "Strength", "强度", 50., "deband"), px("radius", "Radius", "半径", 16., 100., 64., "deband"), pct("grain", "Dither Grain", "抖动颗粒", 20., "deband"),
    pct("match_grain", "Matched Grain", "匹配颗粒", 0., "deband"), MIX,
];
static DEHAZE: [ParamDef; 5] = [bi("amount", "Amount", "强度", 40., "dehaze"), pct("shadows", "Protect Shadows", "保护阴影", 40., "dehaze"), bi("saturation", "Saturation", "饱和度", 0., "dehaze"), ch("method", "Method", "方法", FRINGES, 0, "dehaze"), MIX];
static NOISE_REDUCTION: [ParamDef; 9] = [
    pct("luma", "Spatial Luma", "空域亮度", 30., "spatial"), pct("chroma", "Spatial Chroma", "空域色度", 50., "spatial"), ch("radius", "Radius", "半径", NRR, 1, "spatial"), ch("mode", "Mode", "模式", NRM, 1, "spatial"),
    int("frames", "Temporal Frames", "时域帧数", 1., [0., 3.], "temporal"), pct("t_luma", "Temporal Luma", "时域亮度", 30., "temporal"), pct("t_chroma", "Temporal Chroma", "时域色度", 50., "temporal"), pct("motion", "Motion Threshold", "运动阈值", 50., "temporal"), MIX,
];
static FLICKER_REMOVAL: [ParamDef; 7] = [ch("mode", "Mode", "模式", FLICKER, 0, "flicker"), pct("strength", "Strength", "强度", 100., "flicker"), int("frames", "Frames Each Side", "前后帧数", 3., [1., 8.], "flicker"), on("color", "Colour Too", "同时稳定颜色", false, "flicker"), on("lock", "Lock to Reference", "锁定到参考帧", false, "reference"), f("reference", "Reference Frame", "参考帧", 0., [0., 86400.], [0., 60.], "s", "reference"), MIX];
static BEAUTY: [ParamDef; 9] = [
    pct("amount", "Skin Smoothing", "磨皮", 50., "skin"), px("radius", "Radius", "半径", 10., 60., 30., "skin"), pct("detail", "Keep Texture", "保留纹理", 40., "skin"), pct("blemishes", "Remove Blemishes", "淡化瑕疵", 0., "skin"), bi("brighten", "Brighten", "提亮", 10., "skin"), bi("warmth", "Rosiness", "红润", 0., "skin"),
    p("hue", "Skin Hue center/width/soft", "肤色 中心/宽度/柔化", Vec3, [0.06, 0.12, 0.05, 0.], U, U, "", "mask"), on("show_mask", "Show Mask", "显示蒙版", false, "mask"), MIX,
];

// ------------------------------------------------------------------ appended: tones, texture, light, tape, mattes
const NEGATIVE_FILM: &[&str] = &["colour", "bw"];
/// What a negative let through where nothing was exposed, and the densities of the darkest and the brightest of the scene, in stops, as the scan has them.
static NEGATIVE: [ParamDef; 6] = [
    ch("film", "Film", "胶片", NEGATIVE_FILM, 0, "film"), p("base", "Film Base", "片基", Vec3, [1., 1., 1., 0.], [0., 64.], [0., 4.], "", "film"),
    p("thin", "Thinnest", "最薄处", Vec3, [0., 0., 0., 0.], [0., 24.], [0., 8.], "", "film"), p("dense", "Densest", "最密处", Vec3, [6., 6., 6., 0.], [0., 24.], [0., 12.], "", "film"),
    f("range", "Scene Range", "场景范围", 9., [3., 16.], [4., 14.], "stops", "film"), MIX,
];
static SPLIT_TONE: [ParamDef; 6] = [
    col("shadows", "Shadows", "阴影", [0.2, 0.42, 0.5, 1.], "tint"), col("highlights", "Highlights", "高光", [0.95, 0.75, 0.5, 1.], "tint"), pct("strength", "Strength", "强度", 50., "tint"),
    bi("balance", "Balance", "平衡", 0., "tint"), on("preserve", "Preserve Luminance", "保留亮度", true, "tint"), MIX,
];
static MONOCHROME: [ParamDef; 6] = [
    f("red", "Red", "红", 21.26, [-200., 300.], [0., 100.], "%", "mix"), f("green", "Green", "绿", 71.52, [-200., 300.], [0., 100.], "%", "mix"), f("blue", "Blue", "蓝", 7.22, [-200., 300.], [0., 100.], "%", "mix"),
    on("normalize", "Keep Brightness", "保持亮度", true, "mix"), pct("amount", "Amount", "强度", 100., "mix"), MIX,
];
static COLOR_COMPRESS: [ParamDef; 7] = [
    col("target", "Target Colour", "目标颜色", [0.8, 0.58, 0.45, 1.], "target"), f("range", "Range", "范围", 40., [1., 180.], [1., 180.], "°", "target"), pct("softness", "Softness", "柔化", 50., "target"),
    pct("hue", "Hue", "色相", 50., "compress"), pct("saturation", "Saturation", "饱和度", 0., "compress"), pct("luminance", "Luminance", "亮度", 0., "compress"), MIX,
];
static THRESHOLD: [ParamDef; 5] = [
    unit("level", "Threshold", "阈值", 0.5, "threshold"), pct("softness", "Softness", "柔化", 0., "threshold"), col("dark", "Dark Colour", "暗部颜色", BLACK, "threshold"), col("light", "Bright Colour", "亮部颜色", WHITE, "threshold"), MIX,
];
static CLARITY: [ParamDef; 6] = [bi("structure", "Structure", "结构", 0., "bands"), bi("clarity", "Clarity", "清晰度", 30., "bands"), bi("texture", "Texture", "纹理", 0., "bands"), pct("midtones", "Midtones Only", "仅中间调", 0., "bands"), ch("method", "Method", "方法", FRINGES, 0, "bands"), MIX];
static DIFFUSION: [ParamDef; 5] = [pct("strength", "Strength", "强度", 30., "light"), px("size", "Size", "大小", 60., 500., 200., "light"), pct("highlights", "Favor Highlights", "偏向高光", 0., "light"), pct("black", "Black Lift", "黑位提升", 0., "light"), MIX];
static VHS: [ParamDef; 8] = [
    pct("noise", "Noise", "噪点", 40., "tape"), pct("tracking", "Tracking Error", "磁迹偏移", 25., "tape"), pct("bleed", "Colour Bleed", "色彩渗溢", 50., "tape"), pct("softness", "Softness", "柔化", 40., "tape"), pct("lines", "Scan Lines", "扫描线", 25., "tape"), pct("jitter", "Line Jitter", "行抖动", 25., "tape"), SEED, MIX,
];
static JPEG_DAMAGE: [ParamDef; 4] = [pct("quality", "Quality", "质量", 20., "blocks"), f("block", "Block Size", "块大小", 16., [2., 128.], [4., 64.], "px@1080", "blocks"), on("chroma", "Coarse Colour", "粗糙色度", true, "blocks"), MIX];
static LENS_FLARE: [ParamDef; 11] = [
    ch("style", "Style", "样式", FLARE, 0, "flare"), pt("position", "Light Position", "光源位置", [0.3, 0.3], "flare"), f("intensity", "Intensity", "强度", 100., [0., 1000.], [0., 300.], "%", "flare"), f("size", "Size", "大小", 100., [5., 1000.], [25., 300.], "%", "flare"),
    col("color", "Tint Colour", "着色", WHITE, "flare"), pct("ghosts", "Ghosts", "鬼影", 60., "elements"), pct("streak", "Streak", "光条", 60., "elements"), pct("glare", "Glare", "眩光", 60., "elements"),
    on("occlusion", "Hidden by What Is Dark", "被暗部遮挡", false, "occlusion"), unit("threshold", "Light From", "光源亮度", 0.6, "occlusion"), MIX,
];
/// Diffraction of an aperture of blades (fx-optics): its size is the radius of the first dark ring of green light about a point, as a round opening as wide
/// as between the blades makes it.
static DIFFRACTION: [ParamDef; 9] = [
    int("blades", "Blades", "叶片数", 6., [3., 16.], "aperture"), pct("roundness", "Roundness", "圆度", 0., "aperture"), ang("rotation", "Rotation", "旋转", 0., "aperture"),
    f("size", "Size", "大小", 2., [0.5, 40.], [1., 12.], "px@1080", "diffraction"), f("reach", "Reach", "范围", 300., [20., 2000.], [50., 800.], "px@1080", "diffraction"),
    f("amount", "Amount", "强度", 100., [0., 1000.], [0., 300.], "%", "diffraction"), f("threshold", "Light From", "光源亮度", 0.8, [0., 64.], [0., 8.], "", "diffraction"),
    pct("dispersion", "Dispersion", "色散", 100., "diffraction"), MIX,
];
/// Reflections between the surfaces of a lens, of what is bright in the picture (fx-optics).
static REFLECTIONS: [ParamDef; 9] = [
    ch("lens", "Lens", "镜头", REFLECTING, 0, "reflections"), f("amount", "Amount", "强度", 100., [0., 1000.], [0., 300.], "%", "reflections"),
    f("threshold", "Light From", "光源亮度", 0.8, [0., 64.], [0., 8.], "", "reflections"), f("spread", "Spacing", "间距", 100., [0., 400.], [25., 200.], "%", "reflections"),
    f("size", "Size", "大小", 100., [5., 1000.], [25., 300.], "%", "reflections"), pct("dispersion", "Dispersion", "色散", 50., "reflections"),
    col("color", "Tint Colour", "着色", WHITE, "reflections"), pt("center", "Optical Center", "光学中心", [0.5, 0.5], "reflections"), MIX,
];
pub const REFLECTING: &[&str] = &["spherical", "anamorphic", "vintage"];
static INNER_SHADOW: [ParamDef; 7] = [
    col("color", "Colour", "颜色", BLACK, "shadow"), pct("opacity", "Opacity", "不透明度", 60., "shadow"), ang("angle", "Angle", "角度", 135., "shadow"), px("distance", "Distance", "距离", 12., 2000., 200., "shadow"), px("blur", "Blur", "模糊", 16., 500., 100., "shadow"), pct("spread", "Spread", "扩展", 0., "shadow"), MIX,
];
static BEVEL: [ParamDef; 8] = [
    ch("mode", "Mode", "模式", &["bevel", "emboss"], 0, "bevel"), px("size", "Size", "大小", 12., 300., 60., "bevel"), px("softness", "Softness", "柔化", 2., 100., 30., "bevel"), ang("angle", "Light Angle", "光线角度", -45., "bevel"), pct("strength", "Strength", "强度", 70., "bevel"),
    col("light", "Highlight Colour", "高光颜色", WHITE, "bevel"), col("dark", "Shadow Colour", "阴影颜色", BLACK, "bevel"), MIX,
];
static MATTE_TOOLS: [ParamDef; 11] = [
    f("grow", "Shrink / Grow", "收缩/扩展", 0., [-100., 100.], [-30., 30.], "px@1080", "matte"), unit("low", "Choke Black", "黑位收紧", 0., "matte"), unit("high", "Choke White", "白位收紧", 1., "matte"), px("blur", "Blur", "模糊", 0., 400., 60., "matte"), f("gamma", "Matte Gamma", "遮罩伽马", 1., [0.05, 16.], [0.2, 3.], "", "matte"),
    on("invert", "Invert", "反转", false, "matte"), col("screen", "Screen", "幕布颜色", [0.1, 0.75, 0.25, 1.], "spill"), pct("despill", "Despill", "去溢色", 0., "spill"), ch("despill_by", "Limit by", "溢色限制", &["max", "average"], 0, "spill"), ch("view", "View", "查看", VIEW, 0, "output"), MIX,
];
static CHROMATIC_CORRECTION: [ParamDef; 8] = [
    f("red", "Red", "红", 0., [-100., 100.], [-10., 10.], "px@1080", "fringe"), f("blue", "Blue", "蓝", 0., [-100., 100.], [-10., 10.], "px@1080", "fringe"), CENTER,
    pct("purple", "Remove Purple Fringes", "去紫边", 0., "defringe"), pct("green", "Remove Green Fringes", "去绿边", 0., "defringe"), px("radius", "Fringe Width", "色边宽度", 6., 60., 30., "defringe"),
    ch("method", "Method", "方法", FRINGES, 0, "fringe"), MIX,
];

// ------------------------------------------------------------------ appended: depth, artistic looks, time, warps by hand, recovered detail
static DEPTH_FX: [ParamDef; 7] = [
    ch("view", "Show As", "显示为", DEPTH_VIEW, 0, "depth"), unit("near", "Near Limit", "近端", 0., "depth"), unit("far", "To", "终点", 1., "depth"), unit("soft", "Softness", "柔化", 0., "depth"),
    on("invert", "Invert", "反转", false, "depth"), pct("edges", "Follow Edges", "贴合边缘", 60., "depth"), MIX,
];
static FOCUS_FX: [ParamDef; 15] = [
    ch("by", "Focus On", "对焦于", FOCUS_BY, 0, "focus"), pt("point", "Focus Point", "对焦点", [0.5, 0.5], "focus"), DISTANCE, f("aperture", "Aperture (f-number)", "光圈 (f 值)", 2.8, [0.7, 32.], [1., 22.], "", "focus"),
    pct("deep", "Sharp Range", "清晰范围", 4., "focus"), pct("front", "Blur in Front", "前景虚化", 100., "focus"), pct("edges", "Follow Edges", "贴合边缘", 60., "focus"),
    int("blades", "Blades (0 = round)", "光圈叶片 (0 = 圆形)", 0., [0., 12.], "bokeh"), ang("rotation", "Rotation", "旋转", 0., "bokeh"), pct("curvature", "Blade Curvature", "叶片弧度", 30., "bokeh"),
    f("anamorphic", "Anamorphic Ratio", "变形宽高比", 1., [0.25, 4.], [0.5, 2.], "", "bokeh"), pct("boost", "Highlight Boost", "高光增强", 20., "bokeh"), f("threshold", "Highlight Threshold", "高光阈值", 0.8, [0., 64.], [0., 8.], "", "bokeh").auto(), SCENE_LIGHT_BOKEH, MIX,
];
static HAZE: [ParamDef; 14] = [
    f("density", "Density", "浓度", 60., [0., 400.], [0., 200.], "%", "haze"), unit("start", "Begins At", "起始距离", 0., "haze"), unit("height", "Height", "高度", 1., "haze"), pct("falloff", "Height Falloff", "高度衰减", 40., "haze"), col("color", "Colour", "颜色", [0.78, 0.83, 0.88, 1.], "haze"),
    pt("light", "Light Position", "光源位置", [0.5, 0.2], "light"), pct("scatter", "Towards the Light", "向光散射", 30., "light"), pct("halo", "Light Halos", "光晕", 30., "light"), pct("rays", "Rays", "光线", 0., "light"),
    pct("turbulence", "Turbulence", "湍流", 0., "turbulence"), f("scale", "Scale", "缩放", 400., [10., 4000.], [50., 1500.], "px@1080", "turbulence"), hz("speed", "Speed", "速度", 0.1, "turbulence"), ParamDef { group: "turbulence", ..SEED }, MIX,
];
static EMBOSS: [ParamDef; 5] = [ch("mode", "Mode", "模式", RELIEF, 0, "relief"), ang("angle", "Light Angle", "光线角度", -45., "relief"), px("size", "Size", "大小", 3., 60., 12., "relief"), f("strength", "Strength", "强度", 100., [0., 1000.], [0., 300.], "%", "relief"), MIX];
static PRISM: [ParamDef; 7] = [int("faces", "Faces", "棱面数", 3., [2., 12.], "prism"), px("distance", "Distance", "距离", 120., 1000., 400., "prism"), ang("angle", "Angle", "角度", 0., "prism"), pct("spread", "Dispersion", "色散", 30., "prism"), pct("center_share", "Middle Picture", "中央画面", 40., "prism"), EDGES, MIX];
static PENCIL: [ParamDef; 8] = [
    px("width", "Line Width", "线宽", 1.6, 12., 6., "lines"), pct("lines", "Lines", "线条", 70., "lines"), pct("shade", "Hatching", "排线", 60., "lines"), f("spacing", "Hatch Spacing", "排线间距", 7., [2., 60.], [3., 24.], "px@1080", "lines"), ang("angle", "Hatch Angle", "排线角度", 45., "lines"),
    col("color", "Pencil Colour", "铅笔颜色", [0.16, 0.16, 0.18, 1.], "look"), col("paper", "Paper Colour", "纸张颜色", [0.97, 0.96, 0.93, 1.], "look"), MIX,
];
static WATERCOLOR: [ParamDef; 7] = [px("radius", "Brush Size", "笔触大小", 10., 60., 30., "paint"), pct("edges", "Dark Edges", "边缘积色", 40., "paint"), pct("wet", "Bleeding", "晕染", 30., "paint"), pct("paper", "Paper", "纸纹", 40., "paint"), bi("saturation", "Saturation", "饱和度", 10., "look"), SEED, MIX];
static ABSTRACTION: [ParamDef; 6] = [px("radius", "Smoothing", "平滑", 8., 60., 24., "paint"), int("levels", "Levels", "色阶数", 8., [2., 32.], "paint"), pct("softness", "Softness", "柔化", 50., "paint"), pct("lines", "Lines", "线条", 60., "lines"), px("width", "Line Width", "线宽", 1.6, 12., 6., "lines"), MIX];
static HALFTONE_FX: [ParamDef; 7] = [ch("mode", "Mode", "模式", HALFTONE, 0, "dots"), f("size", "Dot Distance", "网点间距", 10., [2., 200.], [4., 40.], "px@1080", "dots"), ang("angle", "Angle", "角度", 45., "dots"), pct("softness", "Softness", "柔化", 10., "dots"), col("ink", "Ink Colour", "油墨颜色", BLACK, "look"), col("paper", "Paper Colour", "纸张颜色", WHITE, "look"), MIX];
static DITHER_FX: [ParamDef; 6] = [int("levels", "Levels", "色阶数", 2., [2., 64.], "dots"), ch("pattern", "Pattern", "图案", DITHER, 0, "dots"), f("size", "Dot Size", "点大小", 3., [0.5, 60.], [1., 16.], "px@1080", "dots"), pct("strength", "Strength", "强度", 100., "dots"), on("mono", "Black and White", "黑白", false, "look"), MIX];
static ECHO_FX: [ParamDef; 6] = [ch("mode", "Mode", "模式", ECHO, 0, "time"), int("frames", "Echoes", "回声数", 4., [1., 16.], "time"), int("spacing", "Frames Between", "间隔帧数", 2., [1., 30.], "time"), pct("decay", "Decay", "衰减", 70., "time"), on("ahead", "Ahead Instead", "改为向前", false, "time"), MIX];
static STOP_MOTION: [ParamDef; 4] = [int("hold", "Frames Held", "保持帧数", 4., [1., 120.], "time"), int("offset", "Offset", "偏移", 0., [0., 119.], "time"), pct("dark", "Strobe", "频闪", 0., "time"), MIX];
static SMEAR: [ParamDef; 3] = [int("frames", "Frame Count", "帧数", 8., [1., 24.], "time"), on("centered", "Around the Frame", "前后各半", false, "time"), MIX];
static TIME_DISPLACE: [ParamDef; 8] = [
    ch("map", "Map", "贴图", TIME_MAP, 0, "time"), int("frames", "Frame Count", "帧数", 12., [1., 24.], "time"), on("invert", "Invert", "反转", false, "time"), on("smooth", "Between Frames", "帧间混合", true, "time"),
    pt("center", "Center", "中心", [0.5, 0.5], "map"), f("scale", "Scale", "缩放", 300., [10., 4000.], [50., 1500.], "px@1080", "map"), ParamDef { group: "map", ..SEED }, MIX,
];
static PIN_WARP: [ParamDef; 14] = [
    int("pins", "Pins", "图钉数", 4., [1., 6.], "pins"),
    pt("from1", "Pin 1", "图钉 1", [0.25, 0.25], "pins"), pt("to1", "Pin 1 To", "图钉 1 移至", [0.25, 0.25], "pins"), pt("from2", "Pin 2", "图钉 2", [0.75, 0.25], "pins"), pt("to2", "Pin 2 To", "图钉 2 移至", [0.75, 0.25], "pins"),
    pt("from3", "Pin 3", "图钉 3", [0.25, 0.75], "pins"), pt("to3", "Pin 3 To", "图钉 3 移至", [0.25, 0.75], "pins"), pt("from4", "Pin 4", "图钉 4", [0.75, 0.75], "pins"), pt("to4", "Pin 4 To", "图钉 4 移至", [0.75, 0.75], "pins"),
    pt("from5", "Pin 5", "图钉 5", [0.5, 0.5], "pins"), pt("to5", "Pin 5 To", "图钉 5 移至", [0.5, 0.5], "pins"), pt("from6", "Pin 6", "图钉 6", [0.5, 0.15], "pins"), pt("to6", "Pin 6 To", "图钉 6 移至", [0.5, 0.15], "pins"), MIX,
];
static CURVE_WARP: [ParamDef; 14] = [
    pt("top_left", "Top Left", "左上", [0., 0.], "corners"), pt("top_right", "Top Right", "右上", [1., 0.], "corners"), pt("bottom_left", "Bottom Left", "左下", [0., 1.], "corners"), pt("bottom_right", "Bottom Right", "右下", [1., 1.], "corners"),
    pt("top_a", "Top 1", "上边 1", [1. / 3., 0.], "curves"), pt("top_b", "Top 2", "上边 2", [2. / 3., 0.], "curves"), pt("bottom_a", "Bottom 1", "下边 1", [1. / 3., 1.], "curves"), pt("bottom_b", "Bottom 2", "下边 2", [2. / 3., 1.], "curves"),
    pt("left_a", "Left 1", "左边 1", [0., 1. / 3.], "curves"), pt("left_b", "Left 2", "左边 2", [0., 2. / 3.], "curves"), pt("right_a", "Right 1", "右边 1", [1., 1. / 3.], "curves"), pt("right_b", "Right 2", "右边 2", [1., 2. / 3.], "curves"),
    ch("edge", "Edges", "边缘处理", EDGE_A, 3, "output"), MIX,
];
static DETAIL_RECOVERY: [ParamDef; 7] = [ch("mode", "Mode", "模式", RECOVER, 0, "sharpen"), f("radius", "Softness of the Picture", "画面柔化程度", 2.4, [0.3, 12.], [0.5, 8.], "px@1080", "sharpen"), pct("amount", "Amount", "强度", 70., "sharpen"), pct("noise_protect", "Noise Protection", "噪点保护", 30., "sharpen"), pct("overshoot", "Allowed Overshoot", "允许过冲", 10., "sharpen"), ch("method", "Method", "方法", RECOVER_BY, 0, "sharpen"), MIX];
static MOTION_DEBLUR: [ParamDef; 5] = [f("shutter", "Shutter of the Recording", "拍摄快门", 50., [5., 100.], [5., 100.], "%", "sharpen"), int("steps", "Steps", "步数", 8., [1., 24.], "sharpen"), pct("amount", "Amount", "强度", 100., "sharpen"), pct("noise_protect", "Noise Protection", "噪点保护", 30., "sharpen"), MIX];

// ------------------------------------------------------------------ appended: repairs, removal, surfaces, skies, faces, light
const DUST: &[&str] = &["any", "dark", "bright"];
const REPAIR_BY: &[&str] = &["between", "before", "after", "blend"];
const REMOVED: &[&str] = &["outlines", "people", "objects"];
const FILLED: &[&str] = &["other_frames", "around"];
const SURFACE_BLEND: &[&str] = &["normal", "multiply", "screen", "overlay", "soft_light"];
const SKY_FROM: &[&str] = &["made", "composition"];
const LIT: &[&str] = &["picture", "matte", "normals"];
const LIT_BY: &[&str] = &["off", "directional", "point", "spot"];
const LIT_OF: &[&str] = &["everything", "people", "objects"];
const SHOW_MASK: ParamDef = on("show_mask", "Show Mask", "显示蒙版", false, "output");
static DUST_FX: [ParamDef; 8] = [
    on("find", "Find Dust", "查找脏点", true, "dust"), ch("kind", "Dust Is", "脏点为", DUST, 0, "dust"), pct("sensitivity", "Sensitivity", "灵敏度", 50., "dust"), px("size", "Largest Size", "最大尺寸", 24., 120., 60., "dust"), px("grow", "Grow", "扩展", 1.5, 12., 6., "dust"),
    txt("stamps", "Stamps", "点修", "stamps"), SHOW_MASK, MIX,
];
static DEAD_PIXELS: [ParamDef; 5] = [txt("map", "Dead Pixels", "坏点表", "pixels"), f("size", "Size", "大小", 1., [0.5, 8.], [0.5, 4.], "px", "pixels"), pct("strength", "Strength", "强度", 100., "pixels"), SHOW_MASK, MIX];
static PATCH: [ParamDef; 8] = [
    pt("from", "Taken From", "取自", [0.5, 0.5], "patch"), on("follow", "Follow the Outline", "跟随轮廓", true, "patch"), pct("match", "Match Surroundings", "匹配周围", 100., "patch"), px("feather", "Feather", "羽化", 8., 200., 60., "patch"),
    f("scale", "Scale", "缩放", 1., [0.1, 8.], [0.25, 4.], "", "patch"), ang("rotation", "Rotation", "旋转", 0., "patch"), bi("exposure", "Brightness", "亮度", 0., "patch"), MIX,
];
static RETOUCH: [ParamDef; 2] = [txt("spots", "Spots", "修饰点", "retouch"), MIX];
static REPAIR_FRAME: [ParamDef; 3] = [on("active", "Replace", "替换", false, "frame"), ch("by", "By", "方式", REPAIR_BY, 0, "frame"), MIX];
static REMOVE: [ParamDef; 8] = [
    ch("what", "Remove", "移除", REMOVED, 0, "remove"), ch("fill", "Fill From", "填充自", FILLED, 0, "remove"), int("frames", "Frames Away", "最远帧数", 24., [1., 120.], "remove"), int("looks", "Frames Looked At", "查看帧数", 5., [1., 8.], "remove"),
    px("grow", "Grow", "扩展", 6., 100., 40., "remove"), px("feather", "Feather", "羽化", 4., 100., 30., "remove"), SHOW_MASK, MIX,
];
static SURFACE: [ParamDef; 9] = [
    txt("track", "Track", "跟踪", "graphic"), pct("opacity", "Opacity", "不透明度", 100., "graphic"), ch("blend", "Blend", "混合模式", SURFACE_BLEND, 0, "graphic"), pct("shade", "Light of the Surface", "表面光影", 0., "graphic"),
    pct("occlude", "Hidden by What Covers It", "被遮挡", 100., "occlusion"), px("feather", "Feather", "羽化", 4., 100., 30., "occlusion"), pct("edges", "Follow Edges", "贴合边缘", 60., "occlusion"), on("show_mesh", "Show Mesh", "显示网格", false, "output"), MIX,
];
static SKY: [ParamDef; 17] = [
    ch("from", "Sky", "天空", SKY_FROM, 0, "sky"), col("top", "Top Colour", "顶部颜色", [0.16, 0.36, 0.72, 1.], "sky"), col("horizon", "Horizon Colour", "地平线颜色", [0.78, 0.86, 0.93, 1.], "sky"),
    f("height", "Horizon", "地平线", 0.7, [-1., 2.], [0., 1.], "", "sky"), pct("clouds", "Clouds", "云", 40., "sky"), f("scale", "Scale", "缩放", 1., [0.05, 10.], [0.25, 3.], "", "sky"), v2("position", "Position", "位置", [0., 0.], [-8., 8.], [-1., 1.], "", "sky"), hz("speed", "Cloud Speed", "云速", 0.02, "sky"), ParamDef { group: "sky", ..SEED },
    px("shrink", "Shrink / Grow", "收缩/扩展", 0., 60., 20., "edge_of_sky"), pct("edges", "Follow Edges", "贴合边缘", 80., "edge_of_sky"), px("feather", "Feather", "羽化", 1., 100., 20., "edge_of_sky"), pct("haze", "Haze at the Horizon", "地平线雾气", 20., "edge_of_sky"),
    pct("relight", "Light the Foreground", "为前景打光", 50., "light"), pct("brightness", "Keep Its Brightness", "保留前景亮度", 40., "light"), SHOW_MASK, MIX,
];
static FACE: [ParamDef; 20] = [
    int("which", "Face (0 = all)", "人脸 (0 = 全部)", 0., [0., 8.], "face"), pct("smooth", "Smooth Skin", "磨皮", 0., "skin"), pct("shine", "Remove Shine", "去油光", 0., "skin"), bi("forehead", "Forehead", "额头", 0., "skin"), bi("cheeks", "Cheeks", "脸颊", 0., "skin"), col("blush", "Cheek Colour", "腮红颜色", [0.9, 0.35, 0.35, 1.], "skin"), pct("blush_amount", "Cheek Colour Amount", "腮红强度", 0., "skin"),
    bi("eyes_bright", "Brighten Eyes", "眼睛提亮", 0., "face_eyes"), pct("eyes_clear", "Clear Eyes", "眼睛清晰", 0., "face_eyes"), bi("eyes_size", "Eye Size", "眼睛大小", 0., "face_eyes"), pct("eyes_circles", "Under the Eyes", "淡化眼袋", 0., "face_eyes"),
    col("lips", "Lip Colour", "唇色", [0.75, 0.2, 0.25, 1.], "mouth"), pct("lips_amount", "Lip Colour Amount", "唇色强度", 0., "mouth"), bi("lips_size", "Fullness", "丰唇", 0., "mouth"), pct("teeth", "Whiten Teeth", "美白牙齿", 0., "mouth"),
    bi("slim", "Slim", "瘦脸", 0., "face_shape"), bi("jaw", "Jaw", "下颌", 0., "face_shape"), bi("nose", "Nose Width", "鼻翼", 0., "face_shape"), SHOW_MASK, MIX,
];
/// fx-face-age: how much older (above 0) or younger each face that is found looks, by its place in the list of faces (`pn_vision::landmarks`: 1 is the largest
/// over the clip). The network is a package that a person gave (`pn_vision::nets::For::FaceAge`); Pounce has none of its own.
static STYLE_TRANSFER: [ParamDef; 3] = [pct("stability", "Temporal Stability", "时间稳定性", 60., "style"), on("keep_colors", "Keep Colours", "保留原色", false, "style"), MIX];
static FACE_AGE: [ParamDef; 6] = [
    bi("face_1", "Face 1", "人脸 1", 0., "face"), bi("face_2", "Face 2", "人脸 2", 0., "face"), bi("face_3", "Face 3", "人脸 3", 0., "face"), bi("face_4", "Face 4", "人脸 4", 0., "face"), SHOW_MASK, MIX,
];
const fn lit(id: &'static str, en: &'static str, zh: &'static str, def: usize, group: &'static str) -> ParamDef { ch(id, en, zh, LIT_BY, def, group) }
static RELIGHT: [ParamDef; 32] = [
    ch("view", "Show As", "显示为", LIT, 0, "relight"), ch("what", "What Is Lit", "打光对象", LIT_OF, 0, "relight"), pct("ambient", "Light That Was There", "原有光线", 100., "relight"), f("relief", "Relief", "立体感", 100., [0., 400.], [0., 200.], "%", "relight"), pct("detail", "Surface Detail", "表面细节", 20., "relight"), pct("shine", "Shine", "高光", 0., "relight"), f("smooth", "Smoothness", "平滑", 6., [0., 60.], [0., 30.], "px@1080", "relight"),
    lit("type1", "Light 1", "灯 1", 1, "light_1"), pt("at1", "Position", "位置", [0.25, 0.25], "light_1"), f("height1", "Height", "高度", 0.6, [-2., 4.], [0., 2.], "", "light_1"), pt("to1", "Aims At", "照向", [0.5, 0.5], "light_1"), col("color1", "Colour", "颜色", WHITE, "light_1"), f("power1", "Intensity", "强度", 60., [0., 1000.], [0., 200.], "%", "light_1"), f("reach1", "Reach", "范围", 0.6, [0.02, 8.], [0.05, 2.], "", "light_1"), ang("cone1", "Cone", "光锥", 40., "light_1"), pct("soft1", "Softness", "柔化", 50., "light_1"),
    lit("type2", "Light 2", "灯 2", 0, "light_2"), pt("at2", "Position", "位置", [0.75, 0.25], "light_2"), f("height2", "Height", "高度", 0.6, [-2., 4.], [0., 2.], "", "light_2"), pt("to2", "Aims At", "照向", [0.6, 0.5], "light_2"), col("color2", "Colour", "颜色", WHITE, "light_2"), f("power2", "Intensity", "强度", 60., [0., 1000.], [0., 200.], "%", "light_2"), f("reach2", "Reach", "范围", 0.6, [0.02, 8.], [0.05, 2.], "", "light_2"), ang("cone2", "Cone", "光锥", 40., "light_2"), pct("soft2", "Softness", "柔化", 50., "light_2"),
    lit("type3", "Light 3", "灯 3", 0, "light_3"), pt("at3", "Position", "位置", [0.5, 0.75], "light_3"), f("height3", "Height", "高度", 0.6, [-2., 4.], [0., 2.], "", "light_3"), col("color3", "Colour", "颜色", WHITE, "light_3"), f("power3", "Intensity", "强度", 60., [0., 1000.], [0., 200.], "%", "light_3"), f("reach3", "Reach", "范围", 0.6, [0.02, 8.], [0.05, 2.], "", "light_3"), MIX,
];

// ------------------------------------------------------------------ color
static COLOR_SPACE_TRANSFORM: [ParamDef; 5] = [txt("in_space", "Input Space", "输入空间", "transform"), txt("out_space", "Output Space", "输出空间", "transform"), ch("tone_map", "Tone Mapping", "色调映射", TONEMAP, 0, "transform"), on("gamut_map", "Gamut Compression", "色域压缩", false, "transform"), MIX];
static LUT: [ParamDef; 3] = [txt("path", "LUT", "LUT 文件", "lut"), ch("interpolation", "Interpolation", "插值", INTERP, 0, "lut"), MIX];
static OCIO: [ParamDef; 16] = [
    ch("mode", "Transform", "变换", OCIO_MODE, 0, "ocio"),
    txt("from", "Source Space", "源色彩空间", "ocio"),
    txt("to", "Target Space", "目标色彩空间", "ocio"),
    txt("display", "Display", "显示设备", "ocio"),
    txt("view", "Display View", "显示视图", "ocio"),
    txt("looks", "Looks", "风格", "ocio"),
    txt("file", "File", "文件", "ocio"),
    txt("correction", "Correction", "校正编号", "ocio"),
    ch("interpolation", "Interpolation", "插值", OCIO_INTERP, 0, "ocio"),
    p("slope", "Slope", "斜率", Vec3, [1., 1., 1., 0.], [0., 10.], [0., 2.], "", "ocio"),
    p("offset", "Offset", "偏移", Vec3, [0.; 4], [-10., 10.], [-0.5, 0.5], "", "ocio"),
    p("power", "CDL Power", "CDL 幂", Vec3, [1., 1., 1., 0.], [0.01, 10.], [0.2, 3.], "", "ocio"),
    f("saturation", "Saturation", "饱和度", 1.0, [0., 10.], [0., 2.], "", "ocio"),
    on("clamp", "Clamp to 0 to 1", "限制在 0 到 1", false, "ocio"),
    on("inverse", "Inverse", "反向", false, "ocio"),
    MIX,
];
static GAMUT_COMPRESS: [ParamDef; 4] = [
    p("threshold", "Threshold (c,m,y)", "阈值 (青,品,黄)", Vec3, [0.815, 0.803, 0.88, 0.], [0., 0.999], [0.5, 0.999], "", "gamut"), p("limit", "Limit (c,m,y)", "上限 (青,品,黄)", Vec3, [1.147, 1.264, 1.312, 0.], [1.001, 4.], [1.001, 2.], "", "gamut"),
    f("power", "Power", "曲线", 1.2, [1., 8.], [1., 3.], "", "gamut"), MIX,
];

pub static VIDEO_FX: &[ParamSchema] = table! {
    "gaussian_blur", "Gaussian Blur", "高斯模糊", "blur", ANYWHERE, GAUSSIAN_BLUR;
    "box_blur", "Box Blur", "方框模糊", "blur", ANYWHERE, BOX_BLUR;
    "directional_blur", "Directional Blur", "方向模糊", "blur", ANYWHERE, DIRECTIONAL_BLUR;
    "radial_blur", "Radial Blur", "径向模糊", "blur", 0, RADIAL_BLUR;
    "zoom_blur", "Zoom Blur", "缩放模糊", "blur", 0, ZOOM_BLUR;
    "vector_blur", "Motion Vector Blur", "运动矢量模糊", "blur", TEMPORAL, VECTOR_BLUR;
    "lens_blur", "Lens Blur", "镜头模糊", "blur", ANYWHERE, LENS_BLUR;
    "tilt_shift", "Tilt Shift", "移轴", "blur", 0, TILT_SHIFT;
    "soft_focus", "Soft Focus", "柔焦", "blur", ANYWHERE, SOFT_FOCUS;
    "sharpen", "Sharpen", "锐化", "sharpen", ANYWHERE, SHARPEN;
    "unsharp_mask", "Unsharp Mask", "USM 锐化", "sharpen", ANYWHERE, UNSHARP_MASK;
    "mosaic", "Mosaic", "马赛克", "stylize", 0, MOSAIC_FX;
    "glow", "Glow", "辉光", "light", ANYWHERE, GLOW;
    "halation", "Halation", "光晕", "film", ANYWHERE, HALATION;
    "film_grain", "Film Grain", "胶片颗粒", "film", PIXELWISE | ANIMATES, FILM_GRAIN;
    "vignette", "Vignette", "暗角", "film", PIXELWISE, VIGNETTE;
    "film_look", "Film Look", "胶片质感", "film", ANIMATES, FILM_LOOK;
    "old_film", "Old Film", "老电影", "film", ANIMATES, OLD_FILM;
    "chromatic_aberration", "Chromatic Aberration", "色差", "stylize", 0, CHROMATIC_ABERRATION;
    "lens_distortion", "Lens Distortion", "镜头畸变", "distort", ALPHA, LENS_DISTORTION;
    "light_rays", "Light Rays", "光线", "light", ANIMATES, LIGHT_RAYS;
    "sky_gradient", "Sky Gradient", "天空渐变", "light", PIXELWISE, SKY_GRADIENT;
    "edge_detect", "Edge Detect", "边缘检测", "stylize", ANYWHERE, EDGE_DETECT;
    "posterize", "Posterize", "色调分离", "stylize", PIXELWISE | ANYWHERE, POSTERIZE;
    "mirror", "Mirror", "镜像", "stylize", 0, MIRROR_FX;
    "invert", "Invert", "反相", "stylize", PIXELWISE | ANYWHERE, INVERT;
    "glitch", "Glitch", "故障", "stylize", ANIMATES, GLITCH;
    "scanlines", "Scanlines", "扫描线", "stylize", PIXELWISE | ANIMATES, SCANLINES;
    "kaleidoscope", "Kaleidoscope", "万花筒", "stylize", 0, KALEIDOSCOPE;
    "tint", "Tint", "着色", "color", PIXELWISE | ANYWHERE, TINT;
    "chroma_key", "Chroma Key", "色度抠像", "matte", ALPHA | ANYWHERE, CHROMA_KEY;
    "luma_key", "Luma Key", "亮度抠像", "matte", ALPHA | ANYWHERE, LUMA_KEY;
    "shape_mask", "Shape Mask", "形状蒙版", "matte", PIXELWISE | ALPHA, SHAPE_MASK;
    "mask", "Mask", "遮罩", "matte", ALPHA | ANYWHERE, OUTLINES;
    "drop_shadow", "Drop Shadow", "投影", "matte", ALPHA | ANYWHERE, DROP_SHADOW;
    "border", "Border", "边框", "matte", ALPHA | ANYWHERE, BORDER;
    "corner_pin", "Corner Pin", "边角定位", "distort", ALPHA, CORNER_PIN;
    "camera_shake", "Camera Shake", "镜头抖动", "distort", ALPHA | ANIMATES, CAMERA_SHAKE;
    "warp", "Warp", "扭曲", "distort", ANIMATES, WARP_FX;
    "deband", "Deband", "去色带", "restore", ANYWHERE | ANIMATES, DEBAND;
    "dehaze", "Dehaze", "去雾", "restore", 0, DEHAZE;
    "noise_reduction", "Noise Reduction", "降噪", "restore", TEMPORAL, NOISE_REDUCTION;
    "flicker_removal", "Flicker Removal", "去频闪", "restore", TEMPORAL, FLICKER_REMOVAL;
    "beauty", "Beauty", "美颜磨皮", "restore", ANYWHERE, BEAUTY;
    "color_space_transform", "Colour Space Transform", "色彩空间转换", "color", PIXELWISE | ANYWHERE, COLOR_SPACE_TRANSFORM;
    "lut", "LUT", "LUT", "color", PIXELWISE | ANYWHERE, LUT;
    "ocio", "OpenColorIO", "OpenColorIO 变换", "color", PIXELWISE | ANYWHERE, OCIO;
    "gamut_compress", "Gamut Compress", "色域压缩", "color", PIXELWISE | ANYWHERE, GAMUT_COMPRESS;
    "background_fill", "Background Fill", "背景填充", "matte", ALPHA, BACKGROUND_FILL;
    "split_tone", "Split Tone", "分离色调", "color", PIXELWISE | ANYWHERE, SPLIT_TONE;
    "negative", "Film Negative", "负片转正", "color", PIXELWISE | ANYWHERE, NEGATIVE;
    "monochrome", "Monochrome", "黑白", "color", PIXELWISE | ANYWHERE, MONOCHROME;
    "color_compress", "Colour Compression", "颜色归拢", "color", PIXELWISE | ANYWHERE, COLOR_COMPRESS;
    "threshold", "Threshold", "阈值", "stylize", PIXELWISE | ANYWHERE, THRESHOLD;
    "clarity", "Clarity", "清晰度", "restore", ANYWHERE, CLARITY;
    "diffusion", "Diffusion Filter", "柔光镜", "light", ANYWHERE, DIFFUSION;
    "vhs", "VHS Tape", "录像带", "film", ANIMATES, VHS;
    "jpeg_damage", "JPEG Damage", "JPEG 损伤", "stylize", 0, JPEG_DAMAGE;
    "lens_flare", "Lens Flare", "镜头眩光", "light", 0, LENS_FLARE;
    "inner_shadow", "Inner Shadow", "内阴影", "matte", ANYWHERE, INNER_SHADOW;
    "bevel", "Bevel and Emboss", "斜面与浮雕", "matte", ANYWHERE, BEVEL;
    "matte_tools", "Matte Tools", "蒙版处理", "matte", ALPHA | ANYWHERE, MATTE_TOOLS;
    "chromatic_correction", "Chromatic Correction", "色差校正", "restore", 0, CHROMATIC_CORRECTION;
    "depth", "Depth Map", "深度图", "matte", ALPHA, DEPTH_FX;
    "focus", "Synthetic Focus", "合成焦点", "blur", 0, FOCUS_FX;
    "haze", "Atmospheric Haze", "景深雾气", "light", ANIMATES, HAZE;
    "emboss", "Emboss", "浮雕", "stylize", ANYWHERE, EMBOSS;
    "prism", "Prism", "棱镜", "stylize", ANYWHERE, PRISM;
    "pencil", "Pencil", "铅笔", "art", 0, PENCIL;
    "watercolor", "Watercolor", "水彩", "art", 0, WATERCOLOR;
    "abstraction", "Abstraction", "抽象画", "art", 0, ABSTRACTION;
    "halftone", "Halftone", "半色调", "art", 0, HALFTONE_FX;
    "dither", "Dither", "抖动点", "art", 0, DITHER_FX;
    "echo", "Echo", "回声", "time", TEMPORAL, ECHO_FX;
    "stop_motion", "Stop Motion", "定格", "time", TEMPORAL, STOP_MOTION;
    "smear", "Smear", "拖影", "time", TEMPORAL, SMEAR;
    "time_displace", "Time Displacement", "时间位移", "time", TEMPORAL, TIME_DISPLACE;
    "pin_warp", "Pin Warp", "图钉变形", "distort", 0, PIN_WARP;
    "curve_warp", "Curve Warp", "曲线变形", "distort", ALPHA, CURVE_WARP;
    "detail_recovery", "Detail Recovery", "细节恢复", "sharpen", ANYWHERE, DETAIL_RECOVERY;
    "motion_deblur", "Motion Deblur", "运动去模糊", "sharpen", TEMPORAL, MOTION_DEBLUR;
    "dust", "Dust Removal", "除尘", "restore", TEMPORAL, DUST_FX;
    "dead_pixels", "Dead Pixels", "坏点修复", "restore", 0, DEAD_PIXELS;
    "patch", "Patch", "补丁", "restore", 0, PATCH;
    "repair_frame", "Frame Repair", "坏帧修复", "restore", TEMPORAL, REPAIR_FRAME;
    "remove", "Object Removal", "物体移除", "restore", TEMPORAL, REMOVE;
    "surface", "Surface Graphic", "表面贴图", "stylize", 0, SURFACE;
    "sky", "Sky Replacement", "天空替换", "light", ANIMATES, SKY;
    "face", "Face Retouch", "人脸精修", "restore", 0, FACE;
    "relight", "Relight", "重新打光", "light", ALPHA, RELIGHT;
    "optics_diffraction", "Aperture Diffraction", "光圈衍射", "light", 0, DIFFRACTION;
    "optics_reflections", "Lens Reflections", "镜头反射", "light", 0, REFLECTIONS;
    "retouch", "Retouch", "修饰", "restore", 0, RETOUCH;
    "face_age", "Face Age", "面部年龄", "restore", 0, FACE_AGE;
    "style_transfer", "Style Transfer", "风格迁移", "art", TEMPORAL, STYLE_TRANSFER;
};
