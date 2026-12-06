//! More kinds of nodes: filters, generated pictures, outlines and arrays of them, time, warps, channels, custom code, routers. As `comp_kinds`: ids,
//! parameters and choices are part of the file format, append only.
use crate::comp_kinds::*;
use crate::params::{ParamDef, ParamSchema};
use crate::schemas::{ang, ch, col, f, int, on, txt, v2};

const EDGES: ParamDef = ch("edge", "Edges", "边缘处理", EDGE, 1, "sampling");
const SOURCE: ParamDef = ch("source", "Source", "来源", CHANNEL, 1, "source");
const SEED: ParamDef = int("seed", "Random Seed", "随机种子", 0., [0., 9999.], "random");
const DEG: [f32; 2] = [-180., 180.];
const fn shp(id: &'static str, en: &'static str, zh: &'static str, needed: bool) -> PortDef {
    PortDef { id, en, zh, ty: PortType::Shape, needed }
}

// ------------------------------------------------------------------ filters
static VARI_P: [PortDef; 3] = [need("image", "Image", "图像"), msk("amount", "Amount", "强度"), MASK];
static VECTOR_P: [PortDef; 3] = [need("image", "Image", "图像"), need("vectors", "Vectors", "矢量"), MASK];
const UNITS: &[&str] = &["px", "frame"];
static DEFOCUS: [ParamDef; 3] = [px("radius", "Radius", "半径", 12., 400., 100., "blur"), f("aspect", "Aspect", "宽高比", 1., [0.25, 4.], [0.5, 2.], "", "blur"), EDGES];
static VARI_BLUR: [ParamDef; 3] = [px("radius", "Largest Radius", "最大半径", 24., 400., 100., "blur"), f("aspect", "Aspect", "宽高比", 1., [0.25, 4.], [0.5, 2.], "", "blur"), EDGES];
static VECTOR_BLUR: [ParamDef; 8] = [
    f("shutter", "Shutter", "快门", 1., [0., 4.], [0., 2.], "", "blur"),
    f("center", "Center", "中心", 0., [-1., 1.], [-1., 1.], "", "blur"),
    int("samples", "Samples", "采样数", 16., [2., 64.], "blur"),
    px("limit", "Longest", "最长", 200., 2000., 400., "blur"),
    ch("unit", "Vectors in", "矢量单位", UNITS, 0, "vectors"),
    on("flip_y", "Vertical axis goes up", "纵轴向上", false, "vectors"),
    f("scale", "Scale", "缩放", 1., [-100., 100.], [0., 4.], "", "vectors"),
    EDGES,
];
static CONVOLVE: [ParamDef; 6] = [
    txt("matrix", "Matrix", "矩阵", "convolve"),
    f("divide", "Divide by (0: the sum)", "除以 (0 为总和)", 0., [-1e6, 1e6], [0., 64.], "", "convolve"),
    f("offset", "Offset", "偏移", 0., [-100., 100.], [-1., 1.], "", "convolve"),
    on("alpha", "Alpha too", "包括 Alpha", true, "convolve"),
    px("step", "Step", "步长", 1., 100., 10., "convolve"),
    EDGES,
];
static RANK: [ParamDef; 4] = [
    pct("rank", "Rank", "排名", 50., "rank"),
    px("radius", "Radius", "半径", 2., 24., 8., "rank"),
    ch("window", "Window", "窗口", &["square", "disc"], 0, "rank"),
    EDGES,
];
static GROW: [ParamDef; 1] = [f("radius", "Erode / Dilate", "腐蚀 / 膨胀", 4., [-200., 200.], [-40., 40.], "px@1080", "filter")];
static BUMP: [ParamDef; 8] = [
    SOURCE,
    f("height", "Height", "高度", 4., [-1000., 1000.], [-40., 40.], "px@1080", "relief"),
    px("step", "Step", "步长", 1., 100., 10., "relief"),
    ch("output", "Output", "输出", &["shaded", "normals"], 0, "relief"),
    ang("angle", "Light Angle", "光线角度", -45., "light"),
    f("elevation", "Elevation", "高度角", 45., [0., 90.], [0., 90.], "°", "light"),
    pct("ambient", "Ambient", "环境光", 20., "light"),
    EDGES,
];
static GRAIN: [ParamDef; 8] = [
    pct("amount", "Amount", "强度", 10., "grain"),
    px("size", "Size", "大小", 2., 20., 8., "grain"),
    f("red", "Red", "红", 1., [0., 4.], [0., 2.], "", "grain"),
    f("green", "Green", "绿", 1., [0., 4.], [0., 2.], "", "grain"),
    f("blue", "Blue", "蓝", 1., [0., 4.], [0., 2.], "", "grain"),
    on("mono", "One for all channels", "各通道相同", false, "grain"),
    on("moves", "Moves", "随时间变化", true, "grain"),
    SEED,
];
// ------------------------------------------------------------------ generated pictures
const MIXES: &[&str] = &["light", "seen"];
static BACKGROUND: [ParamDef; 6] = [
    ch("type", "Type", "类型", &["solid", "horizontal", "vertical", "corners"], 0, "gradient"),
    col("color_a", "Colour A", "颜色 A", BLACK, "gradient"),
    col("color_b", "Colour B", "颜色 B", WHITE, "gradient"),
    col("color_c", "Colour C", "颜色 C", BLACK, "gradient"),
    col("color_d", "Colour D", "颜色 D", WHITE, "gradient"),
    ch("mix_in", "Mix in", "混合空间", MIXES, 0, "gradient"),
];
static PLASMA: [ParamDef; 7] = [
    f("scale", "Scale", "缩放", 300., [1., 8000.], [20., 1000.], "px@1080", "noise"),
    f("speed", "Speed", "速度", 0.25, [0., 60.], [0., 4.], "Hz", "noise"),
    f("phase", "Phase", "相位", 0., [-1000., 1000.], [0., 1.], "", "noise"),
    col("color_a", "Colour A", "颜色 A", [0.08, 0.1, 0.5, 1.], "noise"),
    col("color_b", "Colour B", "颜色 B", [0.9, 0.2, 0.4, 1.], "noise"),
    col("color_c", "Colour C", "颜色 C", [1., 0.85, 0.3, 1.], "noise"),
    SEED,
];
static FRACTAL: [ParamDef; 10] = [
    ch("type", "Type", "类型", &["mandelbrot", "julia"], 0, "fractal"),
    v2("center", "Center", "中心", [-0.5, 0.], [-4., 4.], [-2., 2.], "", "fractal"),
    f("zoom", "Zoom", "缩放", 1., [0.05, 20000.], [0.2, 100.], "", "fractal"),
    ang("rotation", "Rotation", "旋转", 0., "fractal"),
    v2("constant", "Constant", "常数", [-0.8, 0.156], [-4., 4.], [-1., 1.], "", "fractal"),
    int("iterations", "Iterations", "迭代次数", 100., [4., 512.], "fractal"),
    f("cycle", "Colour Cycle", "颜色周期", 32., [1., 1024.], [4., 128.], "", "fractal"),
    col("color_a", "Colour A", "颜色 A", [0.02, 0.03, 0.2, 1.], "fractal"),
    col("color_b", "Colour B", "颜色 B", [1., 0.9, 0.6, 1.], "fractal"),
    col("inside", "Inside", "内部颜色", BLACK, "fractal"),
];
/// The types of CIE S 011/E:2003 (ISO 15469), in its order.
pub const SKIES: &[&str] = &[
    "overcast", "overcast_sun", "overcast_even", "overcast_even_sun", "uniform", "cloudy", "cloudy_bright", "cloudy_corona", "cloudy_hidden", "cloudy_sun", "white_blue", "clear", "clear_hazy", "cloudless_hazy", "white_blue_hazy",
];
static SKY: [ParamDef; 13] = [
    ch("sky", "Sky", "天空", SKIES, 11, "sky"),
    f("sun_azimuth", "Sun Direction", "太阳方位", 30., [-360., 360.], DEG, "°", "sky"),
    f("sun_elevation", "Sun Elevation", "太阳高度", 35., [0., 90.], [0., 90.], "°", "sky"),
    f("direction", "View Direction", "视线方位", 0., [-360., 360.], DEG, "°", "view"),
    un("horizon", "Horizon", "地平线", 0.75, "view"),
    f("fov", "Field of View", "视角", 70., [5., 150.], [20., 120.], "°", "view"),
    f("exposure", "Exposure", "曝光", -3., [-16., 16.], [-6., 2.], "stops", "sky"),
    col("zenith", "Sky Colour", "天空颜色", [0.25, 0.47, 0.9, 1.], "color"),
    col("haze", "Horizon Colour", "地平线颜色", [0.86, 0.9, 0.95, 1.], "color"),
    col("ground", "Ground Colour", "地面颜色", [0.25, 0.23, 0.2, 1.], "color"),
    on("sun", "Sun", "太阳", true, "sun"),
    f("sun_size", "Sun Size", "太阳大小", 1., [0.1, 30.], [0.5, 10.], "°", "sun"),
    col("sun_color", "Sun Colour", "太阳颜色", [1., 0.97, 0.9, 1.], "sun"),
];
static PATTERN: [ParamDef; 8] = [
    ch("type", "Type", "类型", &["checker", "stripes", "dots", "hexagons", "triangles", "waves"], 0, "pattern"),
    f("size", "Size", "大小", 80., [2., 4000.], [8., 400.], "px@1080", "pattern"),
    pct("share", "Share", "比例", 50., "pattern"),
    ang("rotation", "Rotation", "旋转", 0., "pattern"),
    v2("offset", "Offset", "偏移", [0., 0.], [-32768., 32768.], [-500., 500.], "px@1080", "pattern"),
    px("softness", "Softness", "柔化", 0., 400., 40., "pattern"),
    col("color_a", "Colour A", "颜色 A", WHITE, "pattern"),
    col("color_b", "Colour B", "颜色 B", BLACK, "pattern"),
];
static HALFTONE: [ParamDef; 8] = [
    ch("dot", "Dot", "网点", &["round", "square", "line"], 0, "halftone"),
    f("size", "Size", "大小", 16., [2., 400.], [4., 80.], "px@1080", "halftone"),
    ang("rotation", "Rotation", "旋转", 45., "halftone"),
    SOURCE,
    on("paper", "On paper", "纸面底色", true, "halftone"),
    on("own", "Colours of the picture", "用画面颜色", false, "halftone"),
    col("ink", "Ink", "油墨", BLACK, "halftone"),
    col("white", "Paper", "纸张", WHITE, "halftone"),
];
static REPLICATE: [ParamDef; 15] = [
    ch("layout", "Layout", "排列", &["grid", "circle", "line"], 0, "layout"),
    int("columns", "Columns", "列数", 3., [1., 64.], "layout"),
    int("rows", "Rows", "行数", 3., [1., 64.], "layout"),
    int("copies", "Copies", "数量", 8., [1., 256.], "layout"),
    v2("spacing", "Spacing", "间距", [320., 240.], [-32768., 32768.], [-960., 960.], "px@1080", "layout"),
    px("radius", "Radius", "半径", 300., 32768., 1000., "layout"),
    ang("start", "Start Angle", "起始角度", 0., "layout"),
    ang("sweep", "Sweep", "张角", 360., "layout"),
    on("orient", "Turn along", "沿排列转向", false, "layout"),
    pt("center", "Center", "中心", [0.5, 0.5], "layout"),
    f("scale", "Scale", "缩放", 0.25, [0., 100.], [0., 2.], "", "copies"),
    f("scale_step", "Scale of each", "逐个缩放", 1., [0.01, 10.], [0.5, 1.5], "", "copies"),
    ang("rotation_step", "Rotation of each", "逐个旋转", 0., "copies"),
    pct("last_opacity", "Last Opacity", "末尾不透明度", 100., "copies"),
    f("time_step", "Time of each", "逐个时间偏移", 0., [-240., 240.], [-24., 24.], "fr", "copies"),
];
// ------------------------------------------------------------------ outlines
static NO_SHAPE: [PortDef; 0] = [];
static SHAPE_IN: [PortDef; 1] = [shp("shape", "Shape", "形状", true)];
static SHAPES_IN: [PortDef; 2] = [shp("a", "A", "A", true), shp("b", "B", "B", true)];
static SHAPES_MANY: [PortDef; 1] = [shp("shape1", "Shape", "形状", false)];
static RENDER_P: [PortDef; 3] = [shp("shape", "Shape", "形状", true), img("below", "Below", "下层"), MASK];
const SIZE: ParamDef = v2("size", "Size", "大小", [300., 300.], [0., 32768.], [0., 1920.], "px@1080", "shape");
const CENTER: ParamDef = pt("center", "Center", "中心", [0.5, 0.5], "shape");
const TURN: ParamDef = ang("rotation", "Rotation", "旋转", 0., "shape");
static S_RECT: [ParamDef; 4] = [CENTER, SIZE, TURN, px("radius", "Corner Radius", "圆角", 0., 4000., 200., "shape")];
static S_ELLIPSE: [ParamDef; 3] = [CENTER, SIZE, TURN];
static S_POLYGON: [ParamDef; 5] = [CENTER, SIZE, TURN, int("sides", "Sides", "边数", 6., [3., 64.], "shape"), px("radius", "Corner Radius", "圆角", 0., 4000., 200., "shape")];
static S_STAR: [ParamDef; 6] = [CENTER, SIZE, TURN, int("sides", "Points", "角数", 5., [3., 64.], "shape"), pct("inner", "Inner Radius", "内半径", 45., "shape"), px("radius", "Corner Radius", "圆角", 0., 4000., 200., "shape")];
static S_TEXT: [ParamDef; 8] = [
    txt("text", "Text", "文字", "text"),
    txt("font", "Font", "字体", "text"),
    int("weight", "Weight", "字重", 600., [100., 900.], "text"),
    on("italic", "Italic", "斜体", false, "text"),
    f("size", "Size", "大小", 160., [1., 4000.], [8., 400.], "px@1080", "text"),
    f("tracking", "Tracking", "字距", 0., [-400., 4000.], [-100., 400.], "", "text"),
    CENTER,
    TURN,
];
static S_PATH: [ParamDef; 1] = [on("even_odd", "Even-odd Rule", "奇偶规则", false, "shape")];
static S_OUTLINE: [ParamDef; 10] = [
    px("width", "Width", "宽度", 12., 2000., 60., "stroke"),
    ch("join", "Join", "拐角", JOIN, 0, "stroke"),
    ch("cap", "Cap", "端点", CAP, 0, "stroke"),
    f("miter", "Miter Limit", "斜接限制", 4., [1., 100.], [1., 10.], "", "stroke"),
    px("dash", "Dash", "虚线长度", 0., 4000., 100., "stroke"),
    px("gap", "Gap", "间隔", 12., 4000., 100., "stroke"),
    f("dash_offset", "Dash Offset", "虚线偏移", 0., [-32768., 32768.], [-200., 200.], "px@1080", "stroke"),
    pct("trim_start", "Trim Start", "起点修剪", 0., "trim"),
    pct("trim_end", "Trim End", "终点修剪", 100., "trim"),
    f("trim_offset", "Trim Offset", "修剪偏移", 0., [-1000., 1000.], P100, "%", "trim"),
];
static S_BOOLEAN: [ParamDef; 1] = [ch("op", "Operation", "操作", &["union", "subtract", "intersect", "exclude"], 0, "shape")];
static S_TRANSFORM: [ParamDef; 4] = [
    v2("offset", "Offset", "位移", [0., 0.], [-32768., 32768.], [-960., 960.], "px@1080", "transform"),
    v2("scale", "Scale", "缩放", [1., 1.], [-100., 100.], [0., 4.], "", "transform"),
    ang("rotation", "Rotation", "旋转", 0., "transform"),
    pt("pivot", "Pivot", "轴心", [0.5, 0.5], "transform"),
];
static S_JITTER: [ParamDef; 5] = [
    v2("position", "Position", "位置", [40., 40.], [0., 32768.], [0., 400.], "px@1080", "jitter"),
    f("rotation", "Rotation", "旋转", 0., [0., 3600.], [0., 180.], "°", "jitter"),
    pct("scale", "Scale", "缩放", 0., "jitter"),
    px("points", "Points", "顶点", 0., 4000., 100., "jitter"),
    SEED,
];
static S_GRID: [ParamDef; 3] = [int("columns", "Columns", "列数", 4., [1., 64.], "layout"), int("rows", "Rows", "行数", 3., [1., 64.], "layout"), v2("spacing", "Spacing", "间距", [200., 200.], [-32768., 32768.], [-960., 960.], "px@1080", "layout")];
static S_DUPLICATE: [ParamDef; 5] = [
    int("copies", "Copies", "数量", 6., [1., 512.], "copies"),
    v2("offset", "Offset of each", "逐个位移", [80., 0.], [-32768., 32768.], [-500., 500.], "px@1080", "copies"),
    ang("rotation", "Rotation of each", "逐个旋转", 0., "copies"),
    f("scale", "Scale of each", "逐个缩放", 1., [0.01, 10.], [0.5, 1.5], "", "copies"),
    pt("center", "Center", "中心", [0.5, 0.5], "copies"),
];
static S_CONNECT: [ParamDef; 3] = [
    ch("mode", "Connect", "连接方式", &["order", "loop", "near", "all"], 0, "lines"),
    px("distance", "Distance", "距离", 300., 32768., 1000., "lines"),
    px("width", "Width", "宽度", 2., 400., 20., "lines"),
];
static S_RENDER: [ParamDef; 8] = [
    ch("fill_type", "Fill Type", "填充类型", FILL, 0, "fill"),
    col("fill_color", "Fill Colour", "填充颜色", WHITE, "fill"),
    col("fill_color_b", "Second Colour", "第二颜色", BLACK, "fill"),
    pt("fill_from", "From", "起点", [0.5, 0.], "fill"),
    pt("fill_to", "To", "终点", [0.5, 1.], "fill"),
    pct("opacity", "Opacity", "不透明度", 100., "fill"),
    px("softness", "Softness", "柔化", 0., 2000., 100., "fill"),
    on("invert", "Invert", "反转", false, "fill"),
];
// ------------------------------------------------------------------ time
static SWITCH_P: [PortDef; 1] = [img("in1", "Input", "输入")];
static FIELDS_P: [PortDef; 3] = [need("image", "Image", "图像"), img("second", "Second field", "第二场"), MASK];
static T_STRETCH: [ParamDef; 1] = [f("frame", "Frame", "帧", 0., [-1e6, 1e6], [0., 250.], "fr", "time")];
static T_AVERAGE: [ParamDef; 3] = [
    int("count", "Frames", "帧数", 3., [1., 16.], "time"),
    f("step", "Step", "间隔", 1., [0.01, 240.], [0.25, 12.], "fr", "time"),
    ch("from", "Around", "范围", &["around", "before", "behind"], 0, "time"),
];
static T_KEYS: [ParamDef; 3] = [
    f("length", "Length", "原长", 2., [0.04, 86400.], [0.5, 60.], "s", "time"),
    f("intro", "Beginning that stays", "开头保持", 0.5, [0., 86400.], [0., 10.], "s", "time"),
    f("outro", "End that stays", "结尾保持", 0.5, [0., 86400.], [0., 10.], "s", "time"),
];
static T_SWITCH: [ParamDef; 1] = [int("input", "Input", "输入", 1., [1., 10.], "time")];
static T_FIELDS: [ParamDef; 3] = [
    ch("mode", "Mode", "模式", &["weave", "upper", "lower", "swap"], 0, "fields"),
    ch("first", "First field", "先场", &["upper", "lower"], 0, "fields"),
    f("apart", "Fields apart", "两场间隔", 0.5, [-240., 240.], [-1., 1.], "fr", "fields"),
];
// ------------------------------------------------------------------ warps
static DISPLACE_P: [PortDef; 3] = [need("image", "Image", "图像"), need("map", "Map", "置换图"), MASK];
static W_GRID: [ParamDef; 4] = [int("columns", "Columns", "列数", 3., [1., 16.], "warp"), int("rows", "Rows", "行数", 3., [1., 16.], "warp"), ch("between", "Between points", "点之间", &["smooth", "linear"], 0, "warp"), EDGES];
static W_DISPLACE: [ParamDef; 8] = [
    ch("mode", "Mode", "模式", &["xy", "radial"], 0, "warp"),
    v2("amount", "Amount", "强度", [50., 50.], [-4000., 4000.], [-200., 200.], "px@1080", "warp"),
    ch("x", "Horizontal by", "水平来源", CHANNEL, 2, "warp"),
    ch("y", "Vertical by", "垂直来源", CHANNEL, 3, "warp"),
    f("zero", "Zero", "零点", 0.5, [-1e6, 1e6], U, "", "warp"),
    pt("center", "Center", "中心", [0.5, 0.5], "warp"),
    px("limit", "Longest", "最长", 400., 8000., 800., "warp"),
    EDGES,
];
static W_VECTOR: [ParamDef; 6] = [
    f("scale", "Scale", "缩放", 1., [-100., 100.], [-2., 2.], "", "vectors"),
    ch("unit", "Vectors in", "矢量单位", UNITS, 0, "vectors"),
    on("flip_y", "Vertical axis goes up", "纵轴向上", false, "vectors"),
    px("limit", "Longest", "最长", 400., 8000., 800., "vectors"),
    ang("rotation", "Rotation", "旋转", 0., "vectors"),
    EDGES,
];
const LENS: [f32; 2] = [-2., 2.];
static W_LENS: [ParamDef; 9] = [
    ch("mode", "Mode", "模式", &["undistort", "distort"], 0, "lens"),
    f("k1", "Radial 1", "径向 1", 0., LENS, [-0.5, 0.5], "", "lens"),
    f("k2", "Radial 2", "径向 2", 0., LENS, [-0.5, 0.5], "", "lens"),
    f("k3", "Radial 3", "径向 3", 0., LENS, [-0.5, 0.5], "", "lens"),
    f("p1", "Tangential 1", "切向 1", 0., [-0.5, 0.5], [-0.05, 0.05], "", "lens"),
    f("p2", "Tangential 2", "切向 2", 0., [-0.5, 0.5], [-0.05, 0.05], "", "lens"),
    pt("center", "Optical Center", "光学中心", [0.5, 0.5], "lens"),
    f("scale", "Scale", "缩放", 1., [0.1, 10.], [0.5, 2.], "", "lens"),
    EDGES,
];
static W_POLAR: [ParamDef; 5] = [
    ch("mode", "Mode", "模式", &["to_polar", "to_rectangular"], 0, "warp"),
    pt("center", "Center", "中心", [0.5, 0.5], "warp"),
    f("radius", "Radius", "半径", 540., [1., 32768.], [100., 1200.], "px@1080", "warp"),
    ang("rotation", "Rotation", "旋转", 0., "warp"),
    EDGES,
];
// ------------------------------------------------------------------ channels
static RELIGHT_P: [PortDef; 3] = [need("image", "Image", "图像"), need("normals", "Normals", "法线"), MASK];
static C_SWIZZLE: [ParamDef; 4] = [
    ch("red", "Red", "红", SOURCE_OF, 0, "channels"),
    ch("green", "Green", "绿", SOURCE_OF, 1, "channels"),
    ch("blue", "Blue", "蓝", SOURCE_OF, 2, "channels"),
    ch("alpha", "Alpha", "Alpha", SOURCE_OF, 3, "channels"),
];
static C_DEPTH: [ParamDef; 6] = [
    f("near", "Near", "近", 0., [-1e9, 1e9], [0., 100.], "", "depth"),
    f("far", "Far", "远", 10., [-1e9, 1e9], [0., 100.], "", "depth"),
    f("gamma", "Gamma", "伽马", 1., [0.05, 16.], [0.2, 3.], "", "depth"),
    ch("source", "Source", "来源", CHANNEL, 2, "depth"),
    on("invert", "Invert", "反转", false, "mask"),
    ch("combine", "Combine", "组合", COMBINE, 0, "mask"),
];
static C_RELIGHT: [ParamDef; 8] = [
    ang("angle", "Light Angle", "光线角度", -45., "light"),
    f("elevation", "Elevation", "高度角", 45., [0., 90.], [0., 90.], "°", "light"),
    col("color", "Light Colour", "光线颜色", WHITE, "light"),
    f("strength", "Strength", "强度", 1., [0., 100.], [0., 4.], "", "light"),
    f("ambient", "Ambient", "环境光", 0., [0., 100.], [0., 2.], "", "light"),
    ch("stored", "Normals", "法线存储", &["signed", "halved"], 0, "normals"),
    on("flip_y", "Vertical axis goes up", "纵轴向上", true, "normals"),
    on("normalize", "To length one", "归一化", true, "normals"),
];
static C_CRYPTO: [ParamDef; 4] = [txt("layer", "Layer", "图层", "matte"), txt("pick", "Picked", "已拾取", "matte"), on("invert", "Invert", "反转", false, "mask"), ch("combine", "Combine", "组合", COMBINE, 0, "mask")];
// ------------------------------------------------------------------ paint
static PAINT_P: [PortDef; 3] = [img("below", "Below", "下层"), img("source", "Source", "来源"), MASK];
static PAINT: [ParamDef; 15] = [
    ch("mode", "Mode", "模式", &["color", "clone", "reveal", "erase"], 0, "paint"),
    col("color", "Colour", "颜色", WHITE, "paint"),
    pct("opacity", "Opacity", "不透明度", 100., "paint"),
    v2("offset", "Clone Offset", "克隆偏移", [100., 0.], [-32768., 32768.], [-960., 960.], "px@1080", "paint"),
    px("width", "Brush Width", "笔刷宽度", 40., 4000., 300., "brush"),
    un("softness", "Brush Softness", "笔刷柔化", 0.3, "brush"),
    on("pressure_width", "Pressure sets the width", "压感控制宽度", true, "brush"),
    on("pressure_opacity", "Pressure sets the opacity", "压感控制不透明度", false, "brush"),
    pct("write_start", "Write-on Start", "书写起点", 0., "write"),
    pct("write_end", "Write-on End", "书写终点", 100., "write"),
    on("in_turn", "One stroke after the other", "逐笔书写", true, "write"),
    v2("track_pos", "Track offset", "跟踪位移", [0., 0.], [-16., 16.], [-1., 1.], "", "tracking"),
    f("track_scale", "Track scale", "跟踪缩放", 1., [0.01, 100.], [0.01, 4.], "", "tracking"),
    ang("track_rotation", "Track rotation", "跟踪旋转", 0., "tracking"),
    on("invert", "Invert", "反转", false, "paint"),
];
// ------------------------------------------------------------------ custom, routers
static CUSTOM_P: [PortDef; 4] = [img("a", "A", "A"), img("b", "B", "B"), img("c", "C", "C"), MASK];
static CUSTOM: [ParamDef; 1] = [txt(crate::pixel_code::CODE, "Code", "代码", "code")];
static NONE: [ParamDef; 0] = [];
static ROUTE: [PortDef; 1] = [img("image", "Image", "图像")];
static ROUTE_MASK: [PortDef; 1] = [MASK];

macro_rules! kinds { ($($id:literal, $en:literal, $zh:literal, $cat:literal, $out:ident, $ports:ident, $defs:ident, $flags:expr;)*) => {
    pub(crate) static KINDS: &[Kind] = &[$({
        static S: ParamSchema = ParamSchema { id: concat!("comp.", $id), en: $en, zh: $zh, category: $cat, defs: &$defs, flags: 0 };
        Kind { id: $id, en: $en, zh: $zh, category: $cat, out: PortType::$out, ports: &$ports, schema: &S, flags: $flags }
    }),*];
} }
kinds! {
    "filter.defocus", "Defocus", "散焦", "filter", Image, ONE, DEFOCUS, 0;
    "filter.vari_blur", "Variable Blur", "可变模糊", "filter", Image, VARI_P, VARI_BLUR, 0;
    "filter.vector_blur", "Vector Motion Blur", "矢量运动模糊", "filter", Image, VECTOR_P, VECTOR_BLUR, 0;
    "filter.convolve", "Custom Convolution", "自定义卷积", "filter", Image, ONE, CONVOLVE, 0;
    "filter.rank", "Rank Filter", "排序滤镜", "filter", Image, ONE, RANK, 0;
    "filter.grow", "Erode / Dilate", "腐蚀 / 膨胀", "filter", Image, ONE, GROW, 0;
    "filter.bump", "Bump Map", "凹凸贴图", "filter", Image, ONE, BUMP, 0;
    "filter.grain", "Grain", "颗粒", "filter", Image, ONE, GRAIN, 0;
    "gen.background", "Background", "背景", "source", Image, NO_PORTS, BACKGROUND, flags::SOURCE;
    "gen.plasma", "Plasma", "等离子", "source", Image, NO_PORTS, PLASMA, flags::SOURCE;
    "gen.fractal", "Fractal", "分形", "source", Image, NO_PORTS, FRACTAL, flags::SOURCE;
    "gen.sky", "Day Sky", "日间天空", "source", Image, NO_PORTS, SKY, flags::SOURCE;
    "shape.rect", "Rectangle Shape", "矩形形状", "shape", Shape, NO_SHAPE, S_RECT, flags::SOURCE;
    "shape.ellipse", "Ellipse Shape", "椭圆形状", "shape", Shape, NO_SHAPE, S_ELLIPSE, flags::SOURCE;
    "shape.polygon", "Polygon Shape", "多边形形状", "shape", Shape, NO_SHAPE, S_POLYGON, flags::SOURCE;
    "shape.star", "Star Shape", "星形形状", "shape", Shape, NO_SHAPE, S_STAR, flags::SOURCE;
    "shape.text", "Text Shape", "文字形状", "shape", Shape, NO_SHAPE, S_TEXT, flags::SOURCE;
    "shape.path", "Path Shape", "路径形状", "shape", Shape, NO_SHAPE, S_PATH, flags::SOURCE | flags::SHAPES;
    "shape.outline", "Outline Shape", "描边形状", "shape", Shape, SHAPE_IN, S_OUTLINE, 0;
    "shape.boolean", "Boolean", "布尔运算", "shape", Shape, SHAPES_IN, S_BOOLEAN, 0;
    "shape.merge", "Merge Shapes", "合并形状", "shape", Shape, SHAPES_MANY, NONE, flags::MANY;
    "shape.transform", "Transform Shape", "变换形状", "shape", Shape, SHAPE_IN, S_TRANSFORM, 0;
    "shape.jitter", "Jitter", "抖动", "shape", Shape, SHAPE_IN, S_JITTER, 0;
    "shape.grid", "Shape Grid", "形状网格", "shape", Shape, SHAPE_IN, S_GRID, 0;
    "shape.duplicate", "Duplicate", "重复", "shape", Shape, SHAPE_IN, S_DUPLICATE, 0;
    "shape.connect", "Connect Lines", "连线", "shape", Shape, SHAPE_IN, S_CONNECT, 0;
    "shape.render", "Draw Shape", "绘制形状", "shape", Image, RENDER_P, S_RENDER, 0;
    "shape.replicate", "Replicator", "复制阵列", "shape", Image, ONE, REPLICATE, flags::TIME;
    "shape.pattern", "Pattern", "图案", "shape", Image, NO_PORTS, PATTERN, flags::SOURCE;
    "shape.halftone", "Halftone", "半调网点", "shape", Image, ONE, HALFTONE, 0;
    "time.stretch", "Time Stretcher", "时间拉伸", "time", Image, ONE, T_STRETCH, flags::TIME;
    "time.average", "Frame Average", "帧平均", "time", Image, ONE, T_AVERAGE, flags::TIME;
    "time.keys", "Keyframe Stretcher", "关键帧拉伸", "time", Image, ONE, T_KEYS, flags::TIME;
    "time.switch", "Switch", "切换", "time", Image, SWITCH_P, T_SWITCH, flags::MANY | flags::TIME;
    "time.fields", "Fields", "场", "time", Image, FIELDS_P, T_FIELDS, flags::TIME;
    "warp.grid", "Grid Warp", "网格变形", "warp", Image, ONE, W_GRID, flags::SHAPES;
    "warp.displace", "Displace", "置换", "warp", Image, DISPLACE_P, W_DISPLACE, 0;
    "warp.vector", "Vector Distortion", "矢量变形", "warp", Image, VECTOR_P, W_VECTOR, 0;
    "warp.lens", "Lens Distort", "镜头畸变", "warp", Image, ONE, W_LENS, 0;
    "warp.polar", "Coordinate Space", "坐标空间", "warp", Image, ONE, W_POLAR, 0;
    "channel.swizzle", "Swizzle", "通道重排", "channel", Image, TWO, C_SWIZZLE, 0;
    "channel.depth", "Depth Mask", "深度遮罩", "channel", Mask, MASK_OF, C_DEPTH, 0;
    "channel.relight", "Relight", "重新打光", "channel", Image, RELIGHT_P, C_RELIGHT, 0;
    "channel.crypto", "Cryptomatte", "Cryptomatte", "channel", Mask, MASK_IN, C_CRYPTO, 0;
    "paint", "Paint", "绘制", "paint", Image, PAINT_P, PAINT, flags::SHAPES;
    "custom", "Custom", "自定义", "custom", Image, CUSTOM_P, CUSTOM, flags::CODE;
    "router", "Router", "路由点", "organize", Image, ROUTE, NONE, flags::ROUTER;
    "router.mask", "Mask Router", "遮罩路由点", "organize", Mask, ROUTE_MASK, NONE, flags::ROUTER;
}
