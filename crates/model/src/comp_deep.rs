//! Deep compositing (comp-deep): pictures with any number of samples at their depths in every pixel, read from OpenEXR files of deep scan lines, and what is
//! made of them; tools of depth and position for flat pictures (ambient occlusion, fog by depth, mattes of places). As `comp_kinds`: ids, parameters and
//! choices are part of the file format, append only.
use crate::comp_kinds::*;
use crate::params::ParamType::Vec3;
use crate::params::{ParamDef, ParamSchema};
use crate::schemas::{ch, col, f, int, on, p, txt, v2};

const fn deep(id: &'static str, en: &'static str, zh: &'static str, needed: bool) -> PortDef {
    PortDef { id, en, zh, ty: PortType::Deep, needed }
}
static NO_PORTS_D: [PortDef; 0] = [];
static ONE_D: [PortDef; 1] = [deep("deep", "Deep", "深度图像", true)];
static TWO_D: [PortDef; 2] = [deep("a", "A", "A", true), deep("b", "B", "B", false)];
static HOLD_P: [PortDef; 2] = [deep("deep", "Deep", "深度图像", true), deep("holdout", "Holdout", "遮挡物", true)];
static RECOLOR_P: [PortDef; 2] = [deep("deep", "Deep", "深度图像", true), need("color", "Colour", "颜色")];
static DEPTH_P: [PortDef; 3] = [need("image", "Image", "图像"), need("depth", "Depth", "深度"), MASK];
static POSITION_P: [PortDef; 2] = [need("position", "Position", "位置"), MASK];
static READ: [ParamDef; 2] = [txt("path", "File", "文件", "file"), int("first", "First Frame Number", "起始帧号", 1001., [0., 9_999_999.], "file")];
static NONE_D: [ParamDef; 0] = [];
static TRANSFORM_D: [ParamDef; 3] = [
    v2("offset", "Offset", "位移", [0., 0.], [-32768., 32768.], [-500., 500.], "px@1080", "transform"),
    f("z_offset", "Depth Offset", "深度偏移", 0., [-1e9, 1e9], [-100., 100.], "", "deep"),
    f("z_scale", "Depth Scale", "深度缩放", 1., [-1e6, 1e6], [0., 4.], "", "deep"),
];
static POINTS_D: [ParamDef; 6] = [
    f("fov", "Field of view", "视角", 40., [0.1, 175.], [10., 120.], "°", "camera"),
    f("unit", "Depth unit", "深度单位", 100., [0.001, 1e6], [1., 1000.], "px@1080", "deep"),
    f("dots", "Size of points", "点的大小", 4., [0.01, 1000.], [0.5, 20.], "px@1080", "look"),
    int("most", "Points at most", "最多点数", 20000., [1., 200000.], "look"),
    on("every", "Every sample", "每个采样", false, "look"),
    col("color", "Colour", "颜色", [0.2, 0.9, 0.5, 1.], "look"),
];
const FROM: ParamDef = ch("source", "Depth from", "深度来源", CHANNEL, 2, "depth");
static AO: [ParamDef; 5] = [
    f("radius", "Radius", "半径", 20., [0., 400.], [0., 100.], "px@1080", "occlusion"),
    f("range", "Depth that hides wholly", "完全遮蔽的深度差", 1., [1e-6, 1e9], [0.01, 10.], "", "occlusion"),
    f("strength", "Strength", "强度", 100., [0., 100.], [0., 100.], "%", "occlusion"),
    FROM,
    ch("output", "Output", "输出", &["shaded", "matte"], 0, "occlusion"),
];
static FOG: [ParamDef; 4] = [
    f("near", "Fog begins at", "雾起始深度", 0., [-1e9, 1e9], [0., 100.], "", "fog"),
    f("density", "Density", "浓度", 0.1, [0., 1e6], [0., 2.], "", "fog"),
    col("color", "Fog Colour", "雾颜色", [0.7, 0.75, 0.8, 1.], "fog"),
    FROM,
];
static POSITION_M: [ParamDef; 6] = [
    ch("shape", "Shape", "形状", &["sphere", "box"], 0, "position"),
    p("center", "Center", "中心", Vec3, [0., 0., 0., 0.], [-1e9, 1e9], [-10., 10.], "", "position"),
    p("size", "Size", "大小", Vec3, [1., 1., 1., 0.], [0., 1e9], [0., 10.], "", "position"),
    f("softness", "Softness", "柔化", 20., [0., 100.], [0., 100.], "%", "position"),
    on("invert", "Invert", "反转", false, "mask"),
    ch("combine", "Combine", "组合", COMBINE, 0, "mask"),
];
macro_rules! kinds { ($($id:literal, $en:literal, $zh:literal, $cat:literal, $out:ident, $ports:ident, $defs:ident, $flags:expr;)*) => {
    pub(crate) static KINDS: &[Kind] = &[$({
        static S: ParamSchema = ParamSchema { id: concat!("comp.", $id), en: $en, zh: $zh, category: $cat, defs: &$defs, flags: 0 };
        Kind { id: $id, en: $en, zh: $zh, category: $cat, out: PortType::$out, ports: &$ports, schema: &S, flags: $flags }
    }),*];
} }
kinds! {
    "deep.read", "Deep Read", "读取深度图像", "deep", Deep, NO_PORTS_D, READ, flags::SOURCE;
    "deep.merge", "Deep Merge", "深度合并", "deep", Deep, TWO_D, NONE_D, 0;
    "deep.holdout", "Deep Holdout", "深度遮挡", "deep", Deep, HOLD_P, NONE_D, 0;
    "deep.recolor", "Deep Recolor", "深度重新着色", "deep", Deep, RECOLOR_P, NONE_D, 0;
    "deep.transform", "Deep Transform", "深度变换", "deep", Deep, ONE_D, TRANSFORM_D, 0;
    "deep.to_image", "Deep to Image", "深度转图像", "deep", Image, ONE_D, NONE_D, 0;
    "deep.to_points", "Deep to Points", "深度转点云", "deep", Scene, ONE_D, POINTS_D, 0;
    "channel.ao", "Ambient Occlusion", "环境光遮蔽", "channel", Image, DEPTH_P, AO, 0;
    "channel.fog", "Depth Fog", "深度雾", "channel", Image, DEPTH_P, FOG, 0;
    "channel.position", "Position Matte", "位置遮罩", "channel", Mask, POSITION_P, POSITION_M, 0;
}
