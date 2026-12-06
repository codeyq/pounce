//! Nodes of space (comp-3d-scene, comp-3d-materials, comp-3d-import): things, lights and cameras, materials, and what makes a picture of them. A wire of things
//! carries everything that stands in space together; a wire of a material says what surfaces are made of.
//!
//! Space: px of a 1080-line frame from its middle, x right, y down, z away. Turns are degrees: about z clockwise as it is seen, about x upwards, about y to the
//! right, first z, then x, then y. A thing that is turned up or to the right faces there (its top, its right side goes away, as with the pitch and yaw of a clip);
//! a camera looks there.
use crate::comp_kinds::{Kind, MASK, P100, PortDef, PortType, U, WHITE, flags, img, msk, need, pct};
use crate::params::ParamType::{Vec2, Vec3};
use crate::params::{ParamDef, ParamSchema};
use crate::schemas::{ch, col, f, int, on, p, txt, v2};

const FAR: [f32; 2] = [-1e6, 1e6];
const FIELD: [f32; 2] = [-1000., 1000.];
const LONG: [f32; 2] = [0., 1e6];
const fn v3(id: &'static str, en: &'static str, zh: &'static str, def: [f32; 3], lim: [f32; 2], ui: [f32; 2], unit: &'static str, group: &'static str) -> ParamDef {
    p(id, en, zh, Vec3, [def[0], def[1], def[2], 0.], lim, ui, unit, group)
}
const fn scene(id: &'static str, en: &'static str, zh: &'static str, needed: bool) -> PortDef {
    PortDef { id, en, zh, ty: PortType::Scene, needed }
}
const fn mat(id: &'static str, en: &'static str, zh: &'static str) -> PortDef {
    PortDef { id, en, zh, ty: PortType::Material, needed: false }
}
const POSITION: ParamDef = v3("position", "Position", "位置", [0.; 3], FAR, FIELD, "px@1080", "place");
const TURN: ParamDef = v3("turn", "Rotation", "旋转", [0.; 3], [-36000., 36000.], [-180., 180.], "°", "place");
const SCALE: ParamDef = v3("scale", "Scale", "缩放", [1.; 3], [-1000., 1000.], [0., 4.], "", "place");
const PIVOT: ParamDef = v3("pivot", "Pivot", "轴心", [0.; 3], FAR, FIELD, "px@1080", "place");
const CASTS: ParamDef = on("casts", "Casts shadows", "投射阴影", true, "look");
const SEEN: ParamDef = on("seen", "Seen by the camera", "摄像机可见", true, "look");
const OPACITY: ParamDef = pct("opacity", "Opacity", "不透明度", 100., "look");

static NO_PORTS: [PortDef; 0] = [];
static THING: [PortDef; 1] = [mat("material", "Material", "材质")];
static IMAGE_P: [PortDef; 2] = [need("image", "Image", "图像"), mat("material", "Material", "材质")];
static TEXT_P: [PortDef; 4] = [mat("front", "Front", "正面材质"), mat("side", "Sides", "侧面材质"), mat("bevel", "Bevel", "斜面材质"), mat("back", "Back", "背面材质")];
static SKY_P: [PortDef; 1] = [img("image", "Image", "图像")];
static THINGS: [PortDef; 1] = [scene("scene1", "Scene", "场景", false)];
static GIVEN: [PortDef; 2] = [scene("scene", "Scene", "场景", true), mat("material", "Material", "材质")];
static RENDER_P: [PortDef; 4] = [scene("scene", "Scene", "场景", true), scene("camera", "Camera", "摄像机", false), img("below", "Below", "下层"), MASK];
static PBR_P: [PortDef; 7] = [
    img("color", "Colour", "颜色"),
    msk("rough", "Roughness", "粗糙度"),
    msk("metal", "Metal", "金属度"),
    msk("bump", "Height", "高度"),
    img("normal", "Normals", "法线"),
    img("glow", "Glow", "自发光"),
    msk("opacity", "Opacity", "不透明度"),
];
static LOBE_P: [PortDef; 4] = [img("color", "Colour", "颜色"), msk("shine", "Highlight", "高光"), msk("bump", "Height", "高度"), msk("opacity", "Opacity", "不透明度")];
static COLOR_P: [PortDef; 1] = [img("color", "Colour", "颜色")];
static PROJECT_P: [PortDef; 3] = [need("image", "Image", "图像"), scene("camera", "Camera", "摄像机", true), mat("material", "Elsewhere", "其余材质")];
static MAP_P: [PortDef; 1] = [PortDef { id: "material", en: "Material", zh: "材质", ty: PortType::Material, needed: true }];

pub const SOLIDS: &[&str] = &["cube", "sphere", "cylinder", "cone", "torus", "capsule", "plane", "disc"];
pub const LIGHTS: &[&str] = &["sun", "point", "spot", "ambient"];
pub const MAPPINGS: &[&str] = &["uv", "front", "top", "side", "box", "cylinder", "sphere", "screen"];
pub const WRAPS: &[&str] = &["repeat", "mirror", "clamp", "transparent"];
pub const PASSES: &[&str] = &["image", "depth", "normal", "position", "uv", "object"];

static SHAPE: [ParamDef; 11] = [
    ch("shape", "Shape", "形状", SOLIDS, 0, "shape"),
    v3("size", "Size", "大小", [300.; 3], LONG, [0., 1000.], "px@1080", "shape"),
    pct("inner", "Thickness of the tube", "管粗", 40., "shape"),
    int("segments", "Pieces of a circle", "圆周分段", 64., [3., 512.], "shape"),
    col("color", "Colour", "颜色", [0.8, 0.8, 0.8, 1.], "look"),
    OPACITY,
    CASTS,
    POSITION,
    TURN,
    SCALE,
    PIVOT,
];
static IMAGE: [ParamDef; 9] = [
    f("width", "Width (0 = the frame)", "宽度（0 为画面宽）", 0., LONG, [0., 1920.], "px@1080", "shape"),
    on("lit", "Lit by the lights", "受灯光影响", false, "look"),
    OPACITY,
    CASTS,
    on("crop", "Only where it is something", "裁到有内容处", false, "look"),
    POSITION,
    TURN,
    SCALE,
    PIVOT,
];
/// `title()` of `schemas` and these behind it would be two tables: text in space has the title's, whose group `d3` says how it becomes a body.
static MODEL: [ParamDef; 17] = [
    txt("path", "File", "文件", "file"),
    txt("only", "Only these parts (names)", "仅这些部分（名称）", "file"),
    // (of USD files: /Prim{set=choice} apart by spaces; comp op=variants lists and chooses them)
    txt("variants", "Variants", "变体", "file"),
    f("fit", "Fit into (0 = as it is)", "适应大小（0 为原大小）", 600., LONG, [0., 1080.], "px@1080", "shape"),
    f("unit", "Size of a unit", "单位大小", 100., [1e-4, 1e6], [1., 1000.], "px@1080", "shape"),
    f("start", "Start", "起点", 0., [-86400., 86400.], [0., 60.], "s", "time"),
    f("speed", "Speed", "速度", 1., [-100., 100.], [0., 4.], "", "time"),
    ch("ends", "Beyond the ends", "两端以外", &["hold", "loop"], 0, "time"),
    f("dots", "Size of points", "点的大小", 4., [0.01, 1000.], [0.5, 20.], "px@1080", "look"),
    on("lights", "Its lights", "使用其灯光", false, "look"),
    on("camera", "Its camera", "使用其摄像机", false, "look"),
    OPACITY,
    CASTS,
    POSITION,
    TURN,
    SCALE,
    PIVOT,
];
/// Places of points, as `points_text` writes them.
static POINTS: [ParamDef; 8] = [
    // (kept, not typed: the group that lists leave out)
    txt("points", "Points", "点", "shapes"),
    f("dots", "Size of points", "点的大小", 6., [0.01, 1000.], [0.5, 20.], "px@1080", "look"),
    col("color", "Colour", "颜色", [0.2, 0.9, 0.5, 1.], "look"),
    on("casts", "Casts shadows", "投射阴影", false, "look"),
    POSITION,
    TURN,
    SCALE,
    PIVOT,
];
static CAMERA: [ParamDef; 13] = [
    ch("type", "Type", "类型", &["perspective", "orthographic"], 0, "lens"),
    f("fov", "Field of view", "视角", 40., [0.1, 175.], [10., 120.], "°", "lens"),
    f("height", "Height without perspective", "正交高度", 1080., [0.001, 1e6], [100., 4000.], "px@1080", "lens"),
    v2("shift", "Lens shift", "镜头平移", [0., 0.], [-10., 10.], [-0.5, 0.5], "", "lens"),
    f("near", "Nothing nearer than", "近裁切", 1., [0.001, 1e6], [1., 1000.], "px@1080", "lens"),
    f("far", "Nothing farther than (0 = all)", "远裁切（0 为无）", 0., LONG, [0., 10000.], "px@1080", "lens"),
    f("lens", "Diameter of the lens (0 = all sharp)", "光圈直径（0 为全清晰）", 0., [0., 1e5], [0., 200.], "px@1080", "focus"),
    f("focus", "Distance in focus", "对焦距离", 1483.64, [0.01, 1e6], [10., 5000.], "px@1080", "focus"),
    v3("position", "Position", "位置", [0., 0., -1483.64], FAR, FIELD, "px@1080", "place"),
    TURN,
    on("aim", "Looks at a point", "看向目标点", false, "place"),
    v3("target", "Point", "目标点", [0.; 3], FAR, FIELD, "px@1080", "place"),
    on("at_target", "In focus there", "在目标点对焦", false, "focus"),
];
static LIGHT: [ParamDef; 12] = [
    ch("type", "Type", "类型", LIGHTS, 0, "light"),
    col("color", "Colour", "颜色", WHITE, "light"),
    f("intensity", "Intensity", "强度", 1., [0., 1e6], [0., 8.], "", "light"),
    v3("position", "Position", "位置", [-400., -600., -800.], FAR, FIELD, "px@1080", "place"),
    v3("target", "Shines at", "照向", [0.; 3], FAR, FIELD, "px@1080", "place"),
    ch("falloff", "Falloff", "衰减", &["none", "linear", "square"], 0, "light"),
    f("reach", "Full intensity at", "满强度距离", 1000., [0.01, 1e6], [10., 4000.], "px@1080", "light"),
    f("cone", "Cone", "锥角", 60., [0.1, 179.], [1., 120.], "°", "light"),
    pct("soft", "Softness of the cone", "锥边柔化", 20., "light"),
    f("size", "Size of the light", "光源大小", 0., [0., 1e5], [0., 500.], "px@1080", "shadow"),
    on("shadows", "Shadows", "阴影", true, "shadow"),
    pct("density", "Density of shadows", "阴影浓度", 100., "shadow"),
];
static SKY: [ParamDef; 5] = [
    col("color", "Colour", "颜色", WHITE, "light"),
    f("intensity", "Intensity", "强度", 1., [0., 1e6], [0., 4.], "", "light"),
    v3("turn", "Rotation", "旋转", [0.; 3], [-36000., 36000.], [-180., 180.], "°", "place"),
    on("seen", "Seen behind things", "作为背景可见", true, "look"),
    on("light", "Lights things", "照亮物体", true, "look"),
];
static MERGE: [ParamDef; 5] = [POSITION, TURN, SCALE, PIVOT, on("show", "Shown", "显示", true, "look")];
static GIVE: [ParamDef; 3] = [txt("only", "Only these parts (names)", "仅这些部分（名称）", "look"), CASTS, SEEN];
static RENDER: [ParamDef; 15] = [
    int("samples", "Samples per pixel", "每像素采样", 32., [1., 1024.], "quality"),
    int("bounces", "Reflections of reflections", "反射次数", 2., [0., 8.], "quality"),
    on("shadows", "Shadows", "阴影", true, "look"),
    on("depth", "Depth of field", "景深", true, "look"),
    f("shutter", "Motion blur (share of a frame)", "运动模糊（一帧的份额）", 0., [0., 4.], U, "", "look"),
    int("moments", "Moments of motion blur", "运动模糊时刻数", 16., [2., 64.], "quality"),
    on("default_light", "A light when there is none", "无灯光时补光", true, "look"),
    col("ambient", "Light from everywhere", "环境光", [0., 0., 0., 1.], "look"),
    ch("pass", "Shows", "输出", PASSES, 0, "output"),
    f("from", "Depth that is white", "白色处距离", 0., LONG, [0., 4000.], "px@1080", "output"),
    f("to", "Depth that is black", "黑色处距离", 4000., LONG, [0., 8000.], "px@1080", "output"),
    on("two_sided", "Both sides of surfaces", "双面显示", true, "look"),
    f("clamp", "Brightest Light in Rough Reflections (0 = any)", "粗糙反射亮度上限（0 为不限）", 4., [0., 1e5], [0., 64.], "", "quality"),
    int("seed", "Random Seed", "随机种子", 1., [0., 99999.], "quality"),
    pct("opacity", "Opacity", "不透明度", 100., "look"),
];
const BASE: ParamDef = col("color", "Colour", "颜色", [0.8, 0.8, 0.8, 1.], "surface");
const BUMP: ParamDef = f("bump", "Height of bumps", "凹凸高度", 10., [-1000., 1000.], [-50., 50.], "px@1080", "bump");
const GLOW: ParamDef = col("glow", "Glow", "自发光", [0., 0., 0., 1.], "glow");
const GLOWS: ParamDef = f("glow_gain", "Strength of the glow", "自发光强度", 1., [0., 1e5], [0., 10.], "", "glow");
const M_OPACITY: ParamDef = pct("opacity", "Opacity", "不透明度", 100., "surface");
static PBR: [ParamDef; 9] = [
    BASE,
    pct("rough", "Roughness", "粗糙度", 50., "surface"),
    pct("metal", "Metal", "金属度", 0., "surface"),
    f("ior", "Index of refraction", "折射率", 1.5, [1., 4.], [1., 2.5], "", "surface"),
    BUMP,
    f("normals", "Strength of normals", "法线强度", 1., [-8., 8.], [0., 2.], "", "bump"),
    GLOW,
    GLOWS,
    M_OPACITY,
];
macro_rules! lobe { ($n:expr, $max:expr) => { [
    BASE,
    col("shine", "Highlight", "高光颜色", WHITE, "surface"),
    pct("amount", "Strength of the highlight", "高光强度", 20., "surface"),
    f("exponent", "Sharpness of the highlight", "高光锐度", $n, [1., 4096.], [1., $max], "", "surface"),
    pct("reflect", "Reflection", "反射", 0., "surface"),
    BUMP,
    GLOW,
    GLOWS,
    M_OPACITY,
] } }
static BLINN: [ParamDef; 9] = lobe!(60., 400.);
static PHONG: [ParamDef; 9] = lobe!(20., 200.);
static PLAIN: [ParamDef; 3] = [col("color", "Colour", "颜色", WHITE, "surface"), f("gain", "Strength", "强度", 1., [0., 1e5], [0., 10.], "", "surface"), M_OPACITY];
static CATCHER: [ParamDef; 4] = [
    pct("density", "Density of shadows", "阴影浓度", 100., "surface"),
    col("color", "Colour of shadows", "阴影颜色", [0., 0., 0., 1.], "surface"),
    pct("reflect", "Reflection", "反射", 0., "surface"),
    pct("rough", "Roughness", "粗糙度", 0., "surface"),
];
static PROJECT: [ParamDef; 5] = [
    on("lit", "Lit by the lights", "受灯光影响", false, "surface"),
    on("hidden", "Not on what is hidden from it", "被遮挡处不投射", true, "surface"),
    on("backs", "On what looks away too", "也投射背面", false, "surface"),
    M_OPACITY,
    ch("edge", "Edges", "边缘处理", &["transparent", "clamp", "mirror", "repeat"], 0, "surface"),
];
static MAP: [ParamDef; 7] = [
    ch("mapping", "Mapping", "映射方式", MAPPINGS, 0, "map"),
    p("size", "Size of one picture", "一幅图的大小", Vec2, [300., 300., 0., 0.], [0.01, 1e6], [1., 1920.], "px@1080", "map"),
    p("offset", "Offset", "位移", Vec2, [0.; 4], [-1000., 1000.], [-1., 1.], "", "map"),
    p("repeat", "Repeat", "重复", Vec2, [1., 1., 0., 0.], [-1000., 1000.], [0., 8.], "", "map"),
    crate::schemas::ang("rotation", "Rotation", "旋转", 0., "map"),
    ch("wrap", "Beyond the edges", "边缘以外", WRAPS, 0, "map"),
    on("smooth", "Smooth when it is enlarged", "放大时平滑", true, "map"),
];

macro_rules! kinds { ($($id:literal, $en:literal, $zh:literal, $cat:literal, $out:ident, $ports:ident, $defs:ident, $flags:expr;)*) => {
    pub(crate) static KINDS: &[Kind] = &[$({
        static S: ParamSchema = ParamSchema { id: concat!("comp.", $id), en: $en, zh: $zh, category: $cat, defs: &$defs, flags: 0 };
        Kind { id: $id, en: $en, zh: $zh, category: $cat, out: PortType::$out, ports: &$ports, schema: &S, flags: $flags }
    }),*];
} }
kinds! {
    "3d.image", "Image Plane", "图像平面", "three", Scene, IMAGE_P, IMAGE, 0;
    "3d.shape", "Solid", "三维形体", "three", Scene, THING, SHAPE, flags::SOURCE;
    "3d.model", "Model", "三维模型", "three", Scene, THING, MODEL, flags::SOURCE;
    "3d.points", "Point Cloud", "点云", "three", Scene, THING, POINTS, flags::SOURCE;
    "3d.camera", "Camera", "摄像机", "three", Scene, NO_PORTS, CAMERA, flags::SOURCE;
    "3d.light", "Light", "灯光", "three", Scene, NO_PORTS, LIGHT, flags::SOURCE;
    "3d.sky", "Surroundings", "环境", "three", Scene, SKY_P, SKY, flags::SOURCE;
    "3d.merge", "Merge 3D", "三维合并", "three", Scene, THINGS, MERGE, flags::MANY;
    "3d.material", "Give Material", "赋予材质", "three", Scene, GIVEN, GIVE, 0;
    "3d.render", "Draw Scene", "绘制场景", "three", Image, RENDER_P, RENDER, 0;
    "mat.pbr", "Physical Material", "物理材质", "material", Material, PBR_P, PBR, flags::SOURCE;
    "mat.blinn", "Blinn Material", "Blinn 材质", "material", Material, LOBE_P, BLINN, flags::SOURCE;
    "mat.phong", "Phong Material", "Phong 材质", "material", Material, LOBE_P, PHONG, flags::SOURCE;
    "mat.plain", "Unlit Material", "无光照材质", "material", Material, COLOR_P, PLAIN, flags::SOURCE;
    "mat.catcher", "Shadow Catcher", "阴影捕捉", "material", Material, NO_PORTS, CATCHER, flags::SOURCE;
    "mat.project", "Camera Projection", "摄像机投射", "material", Material, PROJECT_P, PROJECT, 0;
    "mat.map", "Texture Map", "贴图映射", "material", Material, MAP_P, MAP, 0;
}
const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
/// Points a project keeps at the most.
pub const MOST_POINTS: usize = 20_000;
/// Places (x, y, z as 32-bit floats, little-endian) as a text: base64 (RFC 4648).
pub fn points_text(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            s.push(if k > c.len() { '=' } else { LETTERS[(v >> (18 - 6 * k) & 63) as usize] as char })
        }
    }
    s
}
/// The places of such a text; what is none is nothing.
pub fn points_of(s: &str) -> Vec<[f32; 3]> {
    let mut b = vec![];
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes().take(MOST_POINTS * 16) {
        let Some(v) = LETTERS.iter().position(|l| *l == c) else { break };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            b.push((acc >> bits) as u8)
        }
    }
    b.chunks_exact(12)
        .map(|c| std::array::from_fn(|i| f32::from_le_bytes([c[i * 4], c[i * 4 + 1], c[i * 4 + 2], c[i * 4 + 3]])))
        .filter(|p: &[f32; 3]| p.iter().all(|v| v.is_finite()))
        .take(MOST_POINTS)
        .collect()
}
/// Text in space: its parameters are those of a title.
pub(crate) fn text() -> Kind {
    Kind { id: "3d.text", en: "Text 3D", zh: "三维文字", category: "three", out: PortType::Scene, ports: &TEXT_P, schema: crate::schemas::title(), flags: flags::SOURCE }
}
/// How a title that is a body is seen when nothing says otherwise: the field of view of the group `d3`.
pub const FOV: f32 = 40.;
const _: [f32; 2] = P100;
