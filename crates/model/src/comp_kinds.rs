//! The kinds of nodes of a composition: names, ports, parameters. Ids, parameter order and choice order are part of the file format: append
//! only. Units as in `schemas_fx`: px@1080, 0..1 of the frame with (0, 0) top left, degrees clockwise, sRGB-encoded swatches.
use crate::params::ParamType::{Vec3, Vec4};
use crate::params::{ParamDef, ParamSchema};
use crate::schemas::fx_flags::{ANYWHERE, TEMPORAL};
use crate::schemas::{self, BLEND_MODES, ang, ch, col, f, int, on, p, txt, v2, v4};

/// What flows through a wire.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum PortType {
    Image,
    Mask,
    /// Outlines (shape nodes): drawn by `shape.render`; on a mask port what they cover.
    Shape,
    /// A stream of particles: `particle.render` draws it.
    Particles,
    /// Things that stand in space, with lights and cameras: `3d.render` makes a picture of them.
    Scene,
    /// What surfaces are made of.
    Material,
    /// A value: a number, a point, a colour, a switch. Controls give it, parameters take it (`data_outs`, `data_ins`).
    Data,
    /// Samples at their depths in every pixel: `deep.to_image` makes a picture of them.
    Deep,
}
impl PortType {
    pub fn word(self) -> &'static str {
        match self {
            PortType::Image => "image",
            PortType::Mask => "mask",
            PortType::Shape => "shape",
            PortType::Particles => "particles",
            PortType::Scene => "scene",
            PortType::Material => "material",
            PortType::Data => "data",
            PortType::Deep => "deep",
        }
    }
    /// What comes out of a node goes into this port: a picture or a shape is also a mask.
    pub fn takes(self, from: PortType) -> bool {
        self == from || self == PortType::Mask && matches!(from, PortType::Image | PortType::Shape)
    }
}
/// What a data wire carries.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Data {
    Number,
    Point,
    Color,
    Switch,
}
impl Data {
    pub fn word(self) -> &'static str {
        match self {
            Data::Number => "number",
            Data::Point => "point",
            Data::Color => "colour",
            Data::Switch => "switch",
        }
    }
    /// What a parameter takes; None: choices and texts, which nothing gives.
    pub fn of(d: &ParamDef) -> Option<Data> {
        use crate::params::ParamType as T;
        Some(match d.ty {
            T::Float | T::Int | T::Angle => Data::Number,
            T::Bool => Data::Switch,
            T::Vec2 => Data::Point,
            T::Color => Data::Color,
            _ => return None,
        })
    }
    /// A number for both directions of a size, a switch as 0 or 1; nothing else becomes something else.
    pub fn fits(self, into: Data) -> bool {
        self == into || matches!((self, into), (Data::Number, Data::Point) | (Data::Switch, Data::Number))
    }
}
#[derive(Debug)]
pub struct PortDef {
    pub id: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
    pub ty: PortType,
    /// Nothing comes out without it.
    pub needed: bool,
}
pub mod flags {
    /// Makes its picture itself.
    pub const SOURCE: u32 = 1;
    /// Asks for its input at other times.
    pub const TIME: u32 = 2;
    /// The last image port repeats (up to `MAX_PORTS`).
    pub const MANY: u32 = 4;
    /// Has outlines (`CompNode::shapes`).
    pub const SHAPES: u32 = 8;
    /// Holds a graph of its own.
    pub const GROUP: u32 = 16;
    /// Is of the frame (its middle, its edges, its size, or all that is in it): what lies outside of the frame is not kept behind it.
    pub const FRAME: u32 = 32;
    /// Shows what another node does not need to be evaluated for: a wire goes through it.
    pub const ROUTER: u32 = 64;
    /// Its ports repeat with any kind of wire.
    pub const CODE: u32 = 128;
}
/// Ports of one node.
pub const MAX_PORTS: usize = 10;
#[derive(Copy, Clone, Debug)]
pub struct Kind {
    /// The kind without what follows the dot of `fx.` and `gen.`.
    pub id: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
    pub category: &'static str,
    pub out: PortType,
    pub ports: &'static [PortDef],
    pub schema: &'static ParamSchema,
    pub flags: u32,
}
impl Kind {
    pub fn is(&self, flag: u32) -> bool {
        self.flags & flag != 0
    }
    /// The port an input number means.
    pub fn port(&self, i: usize) -> Option<&'static PortDef> {
        match self.ports.get(i) {
            None if self.is(flags::MANY) && i < MAX_PORTS => self.ports.last(),
            x => x,
        }
    }
    pub fn port_named(&self, id: &str) -> Option<usize> {
        if let Some(i) = self.ports.iter().position(|p| p.id == id) {
            return Some(i);
        }
        // layer2, layer3, ...
        let last = self.ports.last().filter(|_| self.is(flags::MANY))?;
        let n: usize = id.strip_prefix(last.id.trim_end_matches(char::is_numeric))?.parse().ok()?;
        (n >= 2 && self.ports.len() + n - 2 < MAX_PORTS).then(|| self.ports.len() + n - 2)
    }
    /// The values this node gives over a data wire: those of a control.
    pub fn data_outs(&self) -> impl Iterator<Item = (&'static ParamDef, Data)> {
        let on = self.id == "control";
        self.schema.defs.iter().filter(move |_| on).filter_map(|d| Some((d, Data::of(d)?))).filter(|x| !matches!(x.0.id, "from" | "to" | "decimals" | "group"))
    }
    /// The parameters of this node that a data wire can end at.
    pub fn data_ins(&self) -> impl Iterator<Item = (&'static ParamDef, Data)> {
        self.schema.defs.iter().filter_map(|d| Some((d, Data::of(d)?)))
    }
    /// The port where the effect of the node can be limited.
    pub fn mask_port(&self) -> Option<usize> {
        self.ports.iter().position(|p| p.id == "mask")
    }
}
pub(crate) const fn img(id: &'static str, en: &'static str, zh: &'static str) -> PortDef {
    PortDef { id, en, zh, ty: PortType::Image, needed: false }
}
pub(crate) const fn need(id: &'static str, en: &'static str, zh: &'static str) -> PortDef {
    PortDef { id, en, zh, ty: PortType::Image, needed: true }
}
pub(crate) const fn msk(id: &'static str, en: &'static str, zh: &'static str) -> PortDef {
    PortDef { id, en, zh, ty: PortType::Mask, needed: false }
}
pub(crate) const MASK: PortDef = msk("mask", "Mask", "遮罩");
pub(crate) static NO_PORTS: [PortDef; 0] = [];
pub(crate) static ONE: [PortDef; 2] = [need("image", "Image", "图像"), MASK];
static MERGE_P: [PortDef; 3] = [img("bg", "Background", "背景"), img("fg", "Foreground", "前景"), MASK];
static MULTI_P: [PortDef; 3] = [img("bg", "Background", "背景"), MASK, img("layer1", "Layer", "图层")];
pub(crate) static TWO: [PortDef; 3] = [img("a", "A", "A"), img("b", "B", "B"), MASK];
static MATTE_IN: [PortDef; 3] = [need("image", "Image", "图像"), msk("matte", "Matte", "蒙版"), MASK];
pub(crate) static MASK_IN: [PortDef; 1] = [MASK];
pub(crate) static MASK_OF: [PortDef; 2] = [need("image", "Image", "图像"), MASK];
static MASKS_P: [PortDef; 4] = [msk("a", "A", "A"), msk("b", "B", "B"), msk("c", "C", "C"), msk("d", "D", "D")];
static KEY_P: [PortDef; 6] = [
    need("image", "Image", "图像"),
    img("plate", "Clean plate", "干净背景"),
    msk("core", "Core", "实体遮罩"),
    msk("garbage", "Garbage", "垃圾遮罩"),
    img("background", "Background", "背景"),
    MASK,
];
static DIFF_P: [PortDef; 3] = [need("image", "Image", "图像"), need("plate", "Clean plate", "干净背景"), MASK];
static PLATE_P: [PortDef; 2] = [need("image", "Image", "图像"), msk("garbage", "Garbage", "垃圾遮罩")];
static MATTE_P: [PortDef; 4] = [need("image", "Image", "图像"), msk("matte", "Matte", "蒙版"), msk("core", "Core", "实体遮罩"), MASK];
static WRAP_P: [PortDef; 3] = [need("image", "Image", "图像"), img("background", "Background", "背景"), MASK];
pub(crate) static BELOW: [PortDef; 2] = [img("below", "Below", "下层"), MASK];

pub const OPERATORS: &[&str] = &["over", "in", "held_out", "atop", "xor", "under", "plus", "mask", "stencil", "conjoint", "disjoint"];
const MIX_IN: &[&str] = &["auto", "light", "log", "codes"];
pub(crate) const EDGE: &[&str] = &["transparent", "clamp", "mirror", "wrap"];
const FILTER: &[&str] = &["auto", "bilinear", "bicubic", "nearest"];
pub(crate) const COMBINE: &[&str] = &["add", "subtract", "intersect", "exclude", "replace"];
const ALPHA_OP: &[&str] = &["replace", "multiply", "add", "subtract"];
pub(crate) const CHANNEL: &[&str] = &["alpha", "luma", "red", "green", "blue", "saturation"];
pub(crate) const SOURCE_OF: &[&str] =
    &["a_red", "a_green", "a_blue", "a_alpha", "a_luma", "b_red", "b_green", "b_blue", "b_alpha", "b_luma", "zero", "one"];
const CHANNEL_OP: &[&str] = &["replace", "add", "subtract", "multiply", "divide", "min", "max", "difference"];
const ENDS: &[&str] = &["hold", "transparent", "loop", "ping_pong"];
const PIN: &[&str] = &["pin", "unpin"];
const PLANE: &[&str] = &["follow", "steady"];
const KEY_VIEW: &[&str] = &["result", "matte", "soft", "core", "plate"];
const DESPILL: &[&str] = &["max", "average", "red_limit", "blue_limit"];
const SHAPE: &[&str] = &["rectangle", "ellipse", "polygon", "star", "line", "arrow", "path"];
const HEADS: &[&str] = &["end", "start", "both"];
pub(crate) const FILL: &[&str] = &["solid", "linear", "radial"];
pub(crate) const SIDE: &[&str] = &["center", "inside", "outside"];
pub(crate) const JOIN: &[&str] = &["miter", "round", "bevel"];
pub(crate) const CAP: &[&str] = &["butt", "round", "square"];
const ECHO: &[&str] = &["average", "over", "under", "max", "plus"];
const LOG: &[&str] = &["to_log", "to_light"];
const GRADIENT: &[&str] = &["linear", "radial", "angle", "diamond"];
const FIT: &[&str] = &["stretch", "fit", "fill"];
/// Gamuts a node converts between, by name (`comp.rs` of the renderer has the same order).
pub const GAMUTS: &[&str] = &["working", "rec709", "rec2020", "p3_d65", "p3_dci", "aces_ap0", "aces_ap1", "adobe_rgb", "s_gamut3", "s_gamut3_cine", "v_gamut", "d_gamut", "arri_wg3", "arri_wg4", "canon_cinema", "davinci_wide", "red_wide"];
const SPLINE: &[&str] = &["bezier", "b_spline"];

pub(crate) const U: [f32; 2] = [0., 1.];
pub(crate) const P100: [f32; 2] = [0., 100.];
pub(crate) const POS: [f32; 2] = [-16., 17.];
pub(crate) const WHITE: [f32; 4] = [1.; 4];
pub(crate) const BLACK: [f32; 4] = [0., 0., 0., 1.];
const GREEN: [f32; 4] = [0.1, 0.75, 0.25, 1.];
pub(crate) const fn pct(id: &'static str, en: &'static str, zh: &'static str, def: f32, group: &'static str) -> ParamDef {
    f(id, en, zh, def, P100, P100, "%", group)
}
pub(crate) const fn px(id: &'static str, en: &'static str, zh: &'static str, def: f32, max: f32, ui: f32, group: &'static str) -> ParamDef {
    f(id, en, zh, def, [0., max], [0., ui], "px@1080", group)
}
pub(crate) const fn pt(id: &'static str, en: &'static str, zh: &'static str, def: [f32; 2], group: &'static str) -> ParamDef {
    v2(id, en, zh, def, POS, U, "", group)
}
pub(crate) const fn un(id: &'static str, en: &'static str, zh: &'static str, def: f32, group: &'static str) -> ParamDef {
    f(id, en, zh, def, U, U, "", group)
}
const fn num_(id: &'static str, en: &'static str, zh: &'static str, def: f32) -> ParamDef {
    f(id, en, zh, def, [-1e9, 1e9], P100, "", "control")
}
static NONE: [ParamDef; 0] = [];
/// Values without a picture: what templates offer and expressions read.
static CONTROL: [ParamDef; 14] = [
    num_("value", "Value", "数值", 0.),
    num_("from", "From", "起始值", 0.),
    num_("to", "To", "结束值", 100.),
    int("decimals", "Decimals", "小数位", 0., [0., 6.], "control"),
    on("group", "Group thousands", "千位分隔", true, "control"),
    txt("prefix", "Before", "前缀", "control"),
    txt("suffix", "After", "后缀", "control"),
    num_("a", "A", "A", 0.),
    num_("b", "B", "B", 0.),
    num_("c", "C", "C", 0.),
    pt("point", "Point", "点", [0.5, 0.5], "control"),
    col("color", "Colour", "颜色", WHITE, "control"),
    col("color_b", "Second Colour", "第二颜色", BLACK, "control"),
    on("switch", "Switch", "开关", false, "control"),
];
// ---- sources
static MEDIA: [ParamDef; 5] = [
    f("start", "Start", "起点", 0., [-86400., 86400.], [0., 60.], "s", "time"),
    f("speed", "Speed", "速度", 1., [-100., 100.], [0., 4.], "", "time"),
    ch("ends", "Beyond the ends", "两端以外", ENDS, 0, "time"),
    on("opaque", "Ignore alpha", "忽略 Alpha", false, "image"),
    on("data", "Numbers as they are stored", "按存储的数值", false, "image"),
];
static TIMELINE: [ParamDef; 4] = [
    f("start", "Start", "起点", 0., [-86400., 86400.], [0., 60.], "s", "time"),
    f("speed", "Speed", "速度", 1., [-100., 100.], [0., 4.], "", "time"),
    ch("ends", "Beyond the ends", "两端以外", ENDS, 0, "time"),
    on("opaque", "Ignore alpha", "忽略 Alpha", false, "image"),
];
static COLOR: [ParamDef; 1] = [col("color", "Colour", "颜色", [0.5, 0.5, 0.5, 1.], "color")];
static GRADIENT_S: [ParamDef; 5] = [
    ch("type", "Type", "类型", GRADIENT, 0, "gradient"),
    col("color_a", "Colour A", "颜色 A", BLACK, "gradient"),
    col("color_b", "Colour B", "颜色 B", WHITE, "gradient"),
    pt("from", "From", "起点", [0.5, 0.], "gradient"),
    pt("to", "To", "终点", [0.5, 1.], "gradient"),
];
static NOISE: [ParamDef; 7] = [
    f("scale", "Scale", "缩放", 200., [1., 8000.], [8., 1000.], "px@1080", "noise"),
    int("octaves", "Detail", "细节", 4., [1., 8.], "noise"),
    f("speed", "Speed", "速度", 1., [0., 60.], [0., 10.], "Hz", "noise"),
    pct("contrast", "Contrast", "对比度", 50., "noise"),
    col("color_a", "Colour A", "颜色 A", BLACK, "noise"),
    col("color_b", "Colour B", "颜色 B", WHITE, "noise"),
    int("seed", "Random Seed", "随机种子", 0., [0., 9999.], "noise"),
];
pub mod sh {
    //! Positions in the shape schema.
    pub const REPEAT: usize = 36;
}
static SHAPE_S: [ParamDef; 43] = [
    ch("type", "Type", "类型", SHAPE, 0, "shape"),
    pt("center", "Center", "中心", [0.5, 0.5], "shape"),
    v2("size", "Size", "大小", [400., 300.], [0., 32768.], [0., 1920.], "px@1080", "shape"),
    ang("rotation", "Rotation", "旋转", 0., "shape"),
    f("scale", "Scale", "缩放", 1., [0., 100.], [0., 4.], "", "shape"),
    px("radius", "Corner Radius", "圆角", 0., 4000., 200., "shape"),
    int("sides", "Sides / Points", "边数 / 角数", 5., [3., 64.], "shape"),
    pct("inner", "Inner Radius", "内半径", 45., "shape"),
    px("head", "Arrow Head", "箭头大小", 36., 2000., 200., "shape"),
    ch("heads", "Heads", "箭头位置", HEADS, 0, "shape"),
    on("fill", "Fill", "填充", true, "fill"),
    ch("fill_type", "Fill Type", "填充类型", FILL, 0, "fill"),
    col("fill_color", "Fill Colour", "填充颜色", WHITE, "fill"),
    col("fill_color_b", "Second Colour", "第二颜色", BLACK, "fill"),
    pt("fill_from", "From", "起点", [0.5, 0.], "fill"),
    pt("fill_to", "To", "终点", [0.5, 1.], "fill"),
    pct("fill_opacity", "Opacity", "不透明度", 100., "fill"),
    on("stroke", "Stroke", "描边", false, "stroke"),
    col("stroke_color", "Stroke Colour", "描边颜色", WHITE, "stroke"),
    px("stroke_width", "Width", "宽度", 6., 2000., 60., "stroke"),
    ch("stroke_side", "Side", "位置", SIDE, 0, "stroke"),
    ch("join", "Join", "拐角", JOIN, 0, "stroke"),
    ch("cap", "Cap", "端点", CAP, 0, "stroke"),
    f("miter", "Miter Limit", "斜接限制", 4., [1., 100.], [1., 10.], "", "stroke"),
    px("dash", "Dash", "虚线长度", 0., 4000., 100., "stroke"),
    px("gap", "Gap", "间隔", 12., 4000., 100., "stroke"),
    f("dash_offset", "Dash Offset", "虚线偏移", 0., [-32768., 32768.], [-200., 200.], "px@1080", "stroke"),
    pct("stroke_opacity", "Opacity", "不透明度", 100., "stroke"),
    pct("trim_start", "Trim Start", "起点修剪", 0., "trim"),
    pct("trim_end", "Trim End", "终点修剪", 100., "trim"),
    f("trim_offset", "Trim Offset", "修剪偏移", 0., [-1000., 1000.], P100, "%", "trim"),
    px("softness", "Softness", "柔化", 0., 2000., 100., "look"),
    pct("opacity", "Opacity", "不透明度", 100., "look"),
    on("even_odd", "Even-odd Rule", "奇偶规则", false, "look"),
    v2("track_pos", "Track offset", "跟踪位移", [0., 0.], [-16., 16.], [-1., 1.], "", "tracking"),
    f("track_scale", "Track scale", "跟踪缩放", 1., [0.01, 100.], [0.01, 4.], "", "tracking"),
    int("repeat", "Copies", "重复次数", 1., [1., 256.], "repeat"),
    v2("repeat_offset", "Copy Offset", "重复位移", [60., 0.], [-32768., 32768.], [-500., 500.], "px@1080", "repeat"),
    ang("repeat_rotation", "Copy Rotation", "重复旋转", 0., "repeat"),
    f("repeat_scale", "Copy Scale", "重复缩放", 1., [0.01, 10.], [0.5, 1.5], "", "repeat"),
    pct("repeat_opacity", "Last Opacity", "末尾不透明度", 100., "repeat"),
    pt("repeat_center", "Center of Copies", "重复中心", [0.5, 0.5], "repeat"),
    ang("track_rotation", "Track rotation", "跟踪旋转", 0., "tracking"),
];
// ---- merge
static MERGE: [ParamDef; 11] = [
    ch("operator", "Operator", "运算", OPERATORS, 0, "merge"),
    ch("blend", "Blend Mode", "混合模式", BLEND_MODES, 0, "merge"),
    pct("opacity", "Opacity", "不透明度", 100., "merge"),
    un("additive", "Additive", "叠加方式", 1., "merge"),
    un("burn_in", "Burn In", "加亮", 0., "merge"),
    f("gain", "Foreground Gain", "前景增益", 1., [0., 100.], [0., 4.], "", "merge"),
    ch("mix_in", "Mix in", "混合空间", MIX_IN, 0, "merge"),
    pt("center", "Center", "中心", [0.5, 0.5], "foreground"),
    v2("scale", "Scale", "缩放", [1., 1.], [-100., 100.], [0., 4.], "", "foreground"),
    ang("rotation", "Rotation", "旋转", 0., "foreground"),
    ch("edge", "Edges", "边缘处理", EDGE, 0, "foreground"),
];
macro_rules! layer_defs { ($($o:literal, $b:literal, $n:literal;)*) => { [
    ch("operator", "Operator", "运算", OPERATORS, 0, "merge"),
    ch("mix_in", "Mix in", "混合空间", MIX_IN, 0, "merge"),
    $(pct($o, concat!("Opacity ", $n), concat!("不透明度 ", $n), 100., "layers"), ch($b, concat!("Blend ", $n), concat!("混合模式 ", $n), BLEND_MODES, 0, "layers")),*
] } }
static MULTI: [ParamDef; 18] = layer_defs! { "opacity1", "blend1", "1"; "opacity2", "blend2", "2"; "opacity3", "blend3", "3"; "opacity4", "blend4", "4"; "opacity5", "blend5", "5"; "opacity6", "blend6", "6"; "opacity7", "blend7", "7"; "opacity8", "blend8", "8"; };
static DISSOLVE: [ParamDef; 1] = [pct("amount", "Amount", "比例", 50., "merge")];
static ALPHA_SET: [ParamDef; 3] =
    [ch("op", "Operation", "操作", ALPHA_OP, 0, "alpha"), on("invert", "Invert", "反转", false, "alpha"), on("multiply", "Multiply colour too", "同时乘到颜色", true, "alpha")];
static CHANNELS: [ParamDef; 5] = [
    ch("op", "Operation", "操作", CHANNEL_OP, 0, "channels"),
    ch("red", "Red", "红", SOURCE_OF, 0, "channels"),
    ch("green", "Green", "绿", SOURCE_OF, 1, "channels"),
    ch("blue", "Blue", "蓝", SOURCE_OF, 2, "channels"),
    ch("alpha", "Alpha", "Alpha", SOURCE_OF, 3, "channels"),
];
// ---- transform
static TRANSFORM: [ParamDef; 10] = [
    pt("center", "Center", "中心", [0.5, 0.5], "transform"),
    v2("scale", "Scale", "缩放", [1., 1.], [-100., 100.], [0., 4.], "", "transform"),
    ang("rotation", "Rotation", "旋转", 0., "transform"),
    pt("pivot", "Pivot", "轴心", [0.5, 0.5], "transform"),
    on("flip_h", "Flip H", "水平翻转", false, "transform"),
    on("flip_v", "Flip V", "垂直翻转", false, "transform"),
    ch("edge", "Edges", "边缘处理", EDGE, 0, "sampling"),
    ch("filter", "Filter", "滤镜", FILTER, 0, "sampling"),
    un("motion_blur", "Motion Blur", "运动模糊", 0., "sampling"),
    on("orient", "Orient along the path", "沿路径转向", false, "transform"),
];
static CROP: [ParamDef; 5] = [
    un("left", "Left", "左", 0., "crop"),
    un("right", "Right", "右", 0., "crop"),
    un("top", "Top", "上", 0., "crop"),
    un("bottom", "Bottom", "下", 0., "crop"),
    px("softness", "Softness", "柔化", 0., 1000., 200., "crop"),
];
static CORNERS: [ParamDef; 7] = [
    pt("top_left", "Top Left", "左上", [0., 0.], "corners"),
    pt("top_right", "Top Right", "右上", [1., 0.], "corners"),
    pt("bottom_left", "Bottom Left", "左下", [0., 1.], "corners"),
    pt("bottom_right", "Bottom Right", "右下", [1., 1.], "corners"),
    ch("mode", "Mode", "模式", PIN, 0, "corners"),
    ch("edge", "Edges", "边缘处理", EDGE, 0, "sampling"),
    ch("filter", "Filter", "滤镜", FILTER, 0, "sampling"),
];
static PLANE_S: [ParamDef; 8] = [
    pt("top_left", "Top Left", "左上", [0., 0.], "plane"),
    pt("top_right", "Top Right", "右上", [1., 0.], "plane"),
    pt("bottom_left", "Bottom Left", "左下", [0., 1.], "plane"),
    pt("bottom_right", "Bottom Right", "右下", [1., 1.], "plane"),
    ch("mode", "Mode", "模式", PLANE, 0, "plane"),
    ch("edge", "Edges", "边缘处理", EDGE, 0, "sampling"),
    ch("filter", "Filter", "滤镜", FILTER, 0, "sampling"),
    un("motion_blur", "Motion Blur", "运动模糊", 0., "sampling"),
];
static RESIZE: [ParamDef; 4] = [
    v2("size", "Size", "大小", [0., 0.], [0., 32768.], [0., 3840.], "px@1080", "resize"),
    ch("how", "Into the size", "适应方式", FIT, 0, "resize"),
    ch("edge", "Edges", "边缘处理", EDGE, 0, "sampling"),
    ch("filter", "Filter", "滤镜", FILTER, 0, "sampling"),
];
static LETTERBOX: [ParamDef; 2] =
    [f("aspect", "Aspect", "宽高比", 2.39, [0.1, 10.], [0.5, 3.], "", "letterbox"), col("color", "Colour", "颜色", BLACK, "letterbox")];
// ---- color
static GAIN: [ParamDef; 10] = [
    f("exposure", "Exposure", "曝光", 0., [-16., 16.], [-4., 4.], "stops", "color"),
    v4("gain", "Gain", "增益", [1.; 4], [0., 100.], [0., 2.], "color"),
    v4("lift", "Lift", "提升", [0.; 4], [-4., 4.], [-0.5, 0.5], "color"),
    v4("gamma", "Gamma", "伽马", [1.; 4], [0.05, 16.], [0.2, 2.], "color"),
    v4("offset", "Offset", "偏移", [0.; 4], [-16., 16.], [-0.5, 0.5], "color"),
    f("contrast", "Contrast", "对比度", 1., [0., 8.], [0., 2.], "", "color"),
    f("pivot", "Pivot", "轴心", 0.18, [0.001, 16.], U, "", "color"),
    f("saturation", "Saturation", "饱和度", 1., [0., 8.], [0., 2.], "", "color"),
    on("divide", "On straight colour", "按未预乘颜色", true, "color"),
    on("alpha", "Alpha too", "包括 Alpha", false, "color"),
];
static MATRIX: [ParamDef; 4] = [
    p("red", "Red output", "红输出", Vec4, [1., 0., 0., 0.], [-16., 16.], [-2., 2.], "", "matrix"),
    p("green", "Green output", "绿输出", Vec4, [0., 1., 0., 0.], [-16., 16.], [-2., 2.], "", "matrix"),
    p("blue", "Blue output", "蓝输出", Vec4, [0., 0., 1., 0.], [-16., 16.], [-2., 2.], "", "matrix"),
    on("divide", "On straight colour", "按未预乘颜色", true, "matrix"),
];
static LOG_S: [ParamDef; 1] = [ch("to", "Direction", "方向", LOG, 0, "color")];
static GAMUT_S: [ParamDef; 2] = [ch("from", "From", "从", GAMUTS, 0, "color"), ch("to", "To", "到", GAMUTS, 0, "color")];
// ---- masks
static MASK_SHAPE: [ParamDef; 11] = [
    pt("center", "Center", "中心", [0.5, 0.5], "mask"),
    v2("size", "Half Size", "半径", [0.25, 0.25], [0., 16.], U, "", "mask"),
    ang("rotation", "Rotation", "旋转", 0., "mask"),
    px("softness", "Softness", "柔化", 0., 4000., 300., "mask"),
    px("radius", "Corner Radius", "圆角", 0., 4000., 300., "mask"),
    on("invert", "Invert", "反转", false, "mask"),
    pct("opacity", "Opacity", "不透明度", 100., "mask"),
    ch("combine", "Combine", "组合", COMBINE, 0, "mask"),
    v2("track_pos", "Track offset", "跟踪位移", [0., 0.], [-16., 16.], [-1., 1.], "", "tracking"),
    f("track_scale", "Track scale", "跟踪缩放", 1., [0.01, 100.], [0.01, 4.], "", "tracking"),
    ang("track_rotation", "Track rotation", "跟踪旋转", 0., "tracking"),
];
static MASK_PATH: [ParamDef; 9] = [
    px("softness", "Softness", "柔化", 0., 4000., 300., "mask"),
    f("expand", "Expand", "扩展", 0., [-1000., 1000.], [-100., 100.], "px@1080", "mask"),
    on("invert", "Invert", "反转", false, "mask"),
    pct("opacity", "Opacity", "不透明度", 100., "mask"),
    ch("combine", "Combine", "组合", COMBINE, 0, "mask"),
    v2("track_pos", "Track offset", "跟踪位移", [0., 0.], [-16., 16.], [-1., 1.], "", "tracking"),
    f("track_scale", "Track scale", "跟踪缩放", 1., [0.01, 100.], [0.01, 4.], "", "tracking"),
    ang("track_rotation", "Track rotation", "跟踪旋转", 0., "tracking"),
    ch("curve", "Curve", "曲线", SPLINE, 0, "mask"),
];
static MASK_PAINT: [ParamDef; 8] = [
    px("width", "Brush Width", "笔刷宽度", 60., 4000., 300., "brush"),
    un("softness", "Brush Softness", "笔刷柔化", 0.3, "brush"),
    on("invert", "Invert", "反转", false, "mask"),
    pct("opacity", "Opacity", "不透明度", 100., "mask"),
    ch("combine", "Combine", "组合", COMBINE, 0, "mask"),
    v2("track_pos", "Track offset", "跟踪位移", [0., 0.], [-16., 16.], [-1., 1.], "", "tracking"),
    f("track_scale", "Track scale", "跟踪缩放", 1., [0.01, 100.], [0.01, 4.], "", "tracking"),
    ang("track_rotation", "Track rotation", "跟踪旋转", 0., "tracking"),
];
static MASK_WAND: [ParamDef; 9] = [
    pt("point", "Point", "取样点", [0.5, 0.5], "wand"),
    un("tolerance", "Tolerance", "容差", 0.1, "wand"),
    un("softness", "Softness", "柔化", 0.05, "wand"),
    on("contiguous", "What hangs together", "仅相连区域", true, "wand"),
    f("expand", "Expand", "扩展", 0., [-200., 200.], [-30., 30.], "px@1080", "wand"),
    px("blur", "Blur", "模糊", 0., 400., 60., "wand"),
    on("invert", "Invert", "反转", false, "mask"),
    pct("opacity", "Opacity", "不透明度", 100., "mask"),
    ch("combine", "Combine", "组合", COMBINE, 0, "mask"),
];
static MASK_GRADIENT: [ParamDef; 4] =
    [pt("from", "From", "起点", [0.5, 0.], "mask"), pt("to", "To", "终点", [0.5, 1.], "mask"), on("invert", "Invert", "反转", false, "mask"), ch("combine", "Combine", "组合", COMBINE, 0, "mask")];
static MASK_RANGE: [ParamDef; 7] = [
    ch("channel", "Channel", "通道", CHANNEL, 1, "range"),
    un("low", "Low", "低", 0.5, "range"),
    un("high", "High", "高", 1., "range"),
    un("low_soft", "Low Softness", "低端柔化", 0.1, "range"),
    un("high_soft", "High Softness", "高端柔化", 0., "range"),
    on("invert", "Invert", "反转", false, "range"),
    ch("combine", "Combine", "组合", COMBINE, 0, "range"),
];
static MASK_CHANNEL: [ParamDef; 3] =
    [ch("channel", "Channel", "通道", CHANNEL, 0, "mask"), on("invert", "Invert", "反转", false, "mask"), ch("combine", "Combine", "组合", COMBINE, 0, "mask")];
static MASK_COMBINE: [ParamDef; 2] = [ch("combine", "Combine", "组合", COMBINE, 0, "mask"), on("invert", "Invert", "反转", false, "mask")];
// ---- keys
static KEY_SCREEN: [ParamDef; 20] = [
    col("screen", "Screen", "幕布颜色", GREEN, "key"),
    pct("noise", "Noise Tolerance", "噪点容差", 25., "key"),
    f("density", "Density", "密度", 1., [0.1, 4.], [0.5, 2.], "", "key"),
    pct("shadows", "Keep Shadows", "保留阴影", 0., "key"),
    un("clip_black", "Clip Black", "黑位裁剪", 0., "matte"),
    un("clip_white", "Clip White", "白位裁剪", 1., "matte"),
    on("core", "Core Matte", "实体蒙版", false, "core"),
    un("core_low", "Core Low", "实体低端", 0.4, "core"),
    un("core_high", "Core High", "实体高端", 0.8, "core"),
    px("core_shrink", "Core Shrink", "实体收缩", 3., 200., 30., "core"),
    px("core_soft", "Core Softness", "实体柔化", 4., 200., 30., "core"),
    pct("despill", "Despill", "去溢色", 100., "spill"),
    ch("despill_by", "Limit by", "溢色限制", DESPILL, 0, "spill"),
    col("spill_color", "Spill Replacement", "溢色替换", [0.5, 0.5, 0.5, 1.], "spill"),
    pct("spill_light", "Keep Brightness", "保持亮度", 0., "spill"),
    pct("wrap", "Light Wrap", "光线包裹", 0., "wrap"),
    px("wrap_radius", "Wrap Radius", "包裹半径", 24., 400., 100., "wrap"),
    on("invert", "Invert", "反转", false, "matte"),
    ch("view", "View", "查看", KEY_VIEW, 0, "output"),
    PRE,
];
/// Before the matte is made; the colour stays as it is.
const PRE: ParamDef = px("pre_blur", "Blur before the key", "抠像前模糊", 0., 100., 20., "key");
static KEY_DIFF: [ParamDef; 6] = [
    un("low", "Low", "低", 0.02, "key"),
    un("high", "High", "高", 0.1, "key"),
    on("shadows", "Ignore Shadows", "忽略阴影", true, "key"),
    on("invert", "Invert", "反转", false, "key"),
    ch("view", "View", "查看", &["result", "matte"], 0, "output"),
    PRE,
];
static KEY_CHROMA: [ParamDef; 7] = [
    col("color", "Key Colour", "抠像颜色", GREEN, "key"),
    pct("tolerance", "Tolerance", "容差", 30., "key"),
    pct("softness", "Softness", "柔化", 20., "key"),
    pct("despill", "Despill", "去溢色", 50., "spill"),
    on("invert", "Invert", "反转", false, "key"),
    ch("view", "View", "查看", &["result", "matte"], 0, "output"),
    PRE,
];
static KEY_LUMA: [ParamDef; 7] = [
    un("low", "Low", "低", 0.1, "key"),
    un("high", "High", "高", 1., "key"),
    un("low_soft", "Low Softness", "低端柔化", 0.1, "key"),
    un("high_soft", "High Softness", "高端柔化", 0., "key"),
    on("invert", "Invert", "反转", false, "key"),
    ch("view", "View", "查看", &["result", "matte"], 0, "output"),
    PRE,
];
static KEY_ULTRA: [ParamDef; 15] = [
    col("color", "Key Colour", "抠像颜色", GREEN, "key"),
    un("low", "Background from", "背景阈值", 0.02, "key"),
    un("high", "Foreground to", "前景阈值", 0.95, "key"),
    pct("tolerance", "Tolerance", "容差", 100., "key"),
    pct("shadows", "Shadows", "阴影", 60., "key"),
    pct("highlights", "Highlights", "高光", 0., "key"),
    f("choke", "Choke", "收缩", 0., [-100., 100.], [-20., 20.], "px@1080", "matte"),
    px("soften", "Soften", "柔化", 0., 200., 30., "matte"),
    f("contrast", "Contrast", "对比度", 1., [1., 16.], [1., 4.], "", "matte"),
    un("middle", "Middle", "中点", 0.5, "matte"),
    pct("despill", "Despill", "去溢色", 50., "spill"),
    pct("spill_light", "Keep Brightness", "保持亮度", 0., "spill"),
    on("invert", "Invert", "反转", false, "key"),
    ch("view", "View", "查看", &["result", "matte"], 0, "output"),
    PRE,
];
static KEY_VOLUME: [ParamDef; 7] = [
    col("color", "Key Colour", "抠像颜色", GREEN, "key"),
    p("radius", "Radius (light, colour)", "半径 (亮度, 颜色)", Vec3, [0.2, 0.1, 0., 0.], [0., 4.], U, "", "key"),
    pct("softness", "Softness", "柔化", 30., "key"),
    pct("despill", "Despill", "去溢色", 0., "spill"),
    on("invert", "Invert", "反转", false, "key"),
    ch("view", "View", "查看", &["result", "matte"], 0, "output"),
    PRE,
];
static PLATE: [ParamDef; 3] = [
    col("screen", "Screen", "幕布颜色", GREEN, "plate"),
    px("grow", "Grow Holes", "扩大空洞", 6., 200., 40., "plate"),
    px("smooth", "Smooth", "平滑", 12., 400., 100., "plate"),
];
// ---- mattes
static MATTE: [ParamDef; 11] = [
    ch("source", "Source", "来源", CHANNEL, 0, "matte"),
    ch("combine", "Combine", "组合", COMBINE, 4, "matte"),
    f("grow", "Shrink / Grow", "收缩/扩展", 0., [-200., 200.], [-30., 30.], "px@1080", "matte"),
    px("blur", "Blur", "模糊", 0., 400., 60., "matte"),
    f("gamma", "Gamma", "伽马", 1., [0.05, 16.], [0.2, 3.], "", "matte"),
    un("low", "Low", "低", 0., "matte"),
    un("high", "High", "高", 1., "matte"),
    on("invert", "Invert", "反转", false, "matte"),
    on("core", "Add core", "加上实体", true, "matte"),
    on("multiply", "Multiply colour too", "同时乘到颜色", true, "output"),
    ch("view", "View", "查看", &["result", "matte"], 0, "output"),
];
static DESPILL_S: [ParamDef; 5] = [
    col("screen", "Screen", "幕布颜色", GREEN, "spill"),
    pct("amount", "Amount", "强度", 100., "spill"),
    ch("by", "Limit by", "溢色限制", DESPILL, 0, "spill"),
    col("replace", "Replacement", "替换", [0.5, 0.5, 0.5, 1.], "spill"),
    pct("light", "Keep Brightness", "保持亮度", 0., "spill"),
];
static WRAP: [ParamDef; 4] = [
    px("radius", "Radius", "半径", 24., 400., 100., "wrap"),
    pct("amount", "Amount", "强度", 50., "wrap"),
    px("blur", "Background Blur", "背景模糊", 24., 400., 100., "wrap"),
    on("plus", "Add light", "叠加光线", false, "wrap"),
];
static EDGE_S: [ParamDef; 3] =
    [px("radius", "Radius", "半径", 8., 200., 40., "edge"), pct("amount", "Amount", "强度", 100., "edge"), un("solid", "Solid from", "实体阈值", 0.95, "edge")];
// ---- time
static T_OFFSET: [ParamDef; 1] = [f("frames", "Offset", "偏移", 0., [-100000., 100000.], [-48., 48.], "fr", "time")];
static T_SPEED: [ParamDef; 2] =
    [f("speed", "Speed", "速度", 1., [-100., 100.], [-2., 4.], "", "time"), f("around", "Around", "基准时间", 0., [-86400., 86400.], [0., 60.], "s", "time")];
static T_FREEZE: [ParamDef; 1] = [f("at", "Time", "时间", 0., [-86400., 86400.], [0., 60.], "s", "time")];
static T_ECHO: [ParamDef; 4] = [
    int("count", "Copies", "重复次数", 4., [1., 16.], "echo"),
    f("step", "Step", "间隔", -1., [-240., 240.], [-12., 12.], "fr", "echo"),
    pct("decay", "Decay", "衰减", 30., "echo"),
    ch("mode", "Mode", "模式", ECHO, 0, "echo"),
];

macro_rules! kinds { ($($id:literal, $en:literal, $zh:literal, $cat:literal, $out:ident, $ports:ident, $defs:ident, $flags:expr;)*) => {
    /// All kinds but effects and generators (`fx.`, `gen.`) and those that borrow another table (`text`, `grade`).
    pub static KINDS: &[Kind] = &[$({
        static S: ParamSchema = ParamSchema { id: concat!("comp.", $id), en: $en, zh: $zh, category: $cat, defs: &$defs, flags: 0 };
        Kind { id: $id, en: $en, zh: $zh, category: $cat, out: PortType::$out, ports: &$ports, schema: &S, flags: $flags }
    }),*];
} }
kinds! {
    "input", "Input", "输入", "source", Image, NO_PORTS, NONE, flags::SOURCE;
    "media", "Media", "素材", "source", Image, NO_PORTS, MEDIA, flags::SOURCE;
    "timeline", "Timeline", "时间线", "source", Image, NO_PORTS, TIMELINE, flags::SOURCE;
    "color", "Colour", "纯色", "source", Image, NO_PORTS, COLOR, flags::SOURCE;
    "gradient", "Gradient", "渐变", "source", Image, NO_PORTS, GRADIENT_S, flags::SOURCE;
    "noise", "Noise", "噪波", "source", Image, NO_PORTS, NOISE, flags::SOURCE;
    "shape", "Shape", "形状", "source", Image, BELOW, SHAPE_S, flags::SOURCE | flags::SHAPES;
    "merge", "Merge", "合并", "merge", Image, MERGE_P, MERGE, 0;
    "multi_merge", "Multi Merge", "多层合并", "merge", Image, MULTI_P, MULTI, flags::MANY;
    "dissolve", "Dissolve", "叠化", "merge", Image, TWO, DISSOLVE, 0;
    "alpha.set", "Set Alpha", "设置 Alpha", "merge", Image, MATTE_IN, ALPHA_SET, 0;
    "alpha.multiply", "Alpha Multiply", "Alpha 预乘", "merge", Image, ONE, NONE, 0;
    "alpha.divide", "Alpha Divide", "Alpha 反预乘", "merge", Image, ONE, NONE, 0;
    "channels", "Channels", "通道运算", "merge", Image, TWO, CHANNELS, 0;
    "transform", "Transform", "变换", "transform", Image, ONE, TRANSFORM, 0;
    "crop", "Crop", "裁切", "transform", Image, ONE, CROP, 0;
    "corner_pin", "Corner Pin", "边角定位", "transform", Image, ONE, CORNERS, 0;
    "plane", "Plane", "平面", "transform", Image, ONE, PLANE_S, 0;
    "resize", "Resize", "缩放到尺寸", "transform", Image, ONE, RESIZE, 0;
    "letterbox", "Letterbox", "遮幅", "transform", Image, ONE, LETTERBOX, 0;
    "gain", "Colour", "颜色", "color", Image, ONE, GAIN, 0;
    "matrix", "Matrix", "矩阵", "color", Image, ONE, MATRIX, 0;
    "log", "Log", "对数", "color", Image, ONE, LOG_S, 0;
    "gamut", "Gamut", "色域转换", "color", Image, ONE, GAMUT_S, 0;
    "mask.ellipse", "Ellipse", "椭圆遮罩", "mask", Mask, MASK_IN, MASK_SHAPE, 0;
    "mask.rect", "Rectangle", "矩形遮罩", "mask", Mask, MASK_IN, MASK_SHAPE, 0;
    "mask.path", "Outline", "轮廓遮罩", "mask", Mask, MASK_IN, MASK_PATH, flags::SHAPES;
    "mask.paint", "Paint", "绘制遮罩", "mask", Mask, MASK_IN, MASK_PAINT, flags::SHAPES;
    "mask.wand", "Wand", "魔棒遮罩", "mask", Mask, MASK_OF, MASK_WAND, flags::FRAME;
    "mask.gradient", "Gradient", "渐变遮罩", "mask", Mask, MASK_IN, MASK_GRADIENT, 0;
    "mask.range", "Range", "范围遮罩", "mask", Mask, MASK_OF, MASK_RANGE, 0;
    "mask.channel", "Channel", "通道遮罩", "mask", Mask, MASK_OF, MASK_CHANNEL, 0;
    "mask.combine", "Combine", "组合遮罩", "mask", Mask, MASKS_P, MASK_COMBINE, 0;
    "key.screen", "Screen Key", "幕布抠像", "key", Image, KEY_P, KEY_SCREEN, 0;
    "key.difference", "Difference Key", "差值抠像", "key", Image, DIFF_P, KEY_DIFF, 0;
    "key.chroma", "Chroma Key", "色度抠像", "key", Image, ONE, KEY_CHROMA, 0;
    "key.luma", "Luma Key", "亮度抠像", "key", Image, ONE, KEY_LUMA, 0;
    "key.ultra", "Ultra Key", "超级抠像", "key", Image, ONE, KEY_ULTRA, 0;
    "key.volume", "Volume Key", "色域体抠像", "key", Image, ONE, KEY_VOLUME, 0;
    "plate", "Clean Plate", "干净背景", "key", Image, PLATE_P, PLATE, flags::FRAME;
    "matte", "Matte", "蒙版控制", "matte", Image, MATTE_P, MATTE, 0;
    "despill", "Despill", "去溢色", "matte", Image, ONE, DESPILL_S, 0;
    "light_wrap", "Light Wrap", "光线包裹", "matte", Image, WRAP_P, WRAP, 0;
    "edge", "Edge Colour", "边缘颜色", "matte", Image, ONE, EDGE_S, 0;
    "time.offset", "Time Offset", "时间偏移", "time", Image, ONE, T_OFFSET, flags::TIME;
    "time.speed", "Time Speed", "时间速度", "time", Image, ONE, T_SPEED, flags::TIME;
    "time.freeze", "Freeze", "定格", "time", Image, ONE, T_FREEZE, flags::TIME;
    "time.echo", "Echo", "拖影", "time", Image, ONE, T_ECHO, flags::TIME;
    "control", "Control", "控制", "group", Image, PASS, CONTROL, 0;
    "group", "Group", "组", "group", Image, GROUP_P, NONE, flags::GROUP | flags::MANY;
}
static PASS: [PortDef; 1] = [img("image", "Image", "图像")];
static GROUP_P: [PortDef; 1] = [img("in1", "Input", "输入")];

/// The kind of a node by its type; None: not known to this version.
pub fn kind(id: &str) -> Option<Kind> {
    if let Some(k) = KINDS.iter().chain(crate::comp_more::KINDS).chain(crate::comp_particles::KINDS).chain(crate::comp_space::KINDS).chain(crate::comp_flow::KINDS).chain(crate::comp_io::KINDS).chain(crate::comp_deep::KINDS).find(|k| k.id == id) {
        return Some(*k);
    }
    Some(match id {
        "text" => Kind { id: "text", en: "Text", zh: "文字", category: "source", out: PortType::Image, ports: &BELOW, schema: schemas::title(), flags: flags::SOURCE },
        "3d.text" => crate::comp_space::text(),
        "grade" => Kind { id: "grade", en: "Grade", zh: "调色", category: "color", out: PortType::Image, ports: &ONE, schema: schemas::node(), flags: 0 },
        _ => {
            if let Some(s) = id.strip_prefix("gen.").and_then(schemas::generator) {
                return Some(Kind { id: "gen", en: s.en, zh: s.zh, category: "source", out: PortType::Image, ports: &NO_PORTS, schema: s, flags: flags::SOURCE });
            }
            let s = id.strip_prefix("fx.").and_then(schemas::video_fx).filter(|s| s.flags & TEMPORAL == 0 && !by_depth(s.id))?;
            Kind { id: "fx", en: s.en, zh: s.zh, category: "filter", out: PortType::Image, ports: &ONE, schema: s, flags: if s.flags & ANYWHERE == 0 { flags::FRAME } else { 0 } }
        }
    })
}
/// Effects that go by what is found in a recording (how near things are, the sky, faces, a surface, its dead pixels) and by nothing else: a composition has none of its own (`channel.depth` makes a matte of one that is loaded).
pub fn by_depth(fx: &str) -> bool {
    matches!(fx, "depth" | "focus" | "haze" | "sky" | "face" | "relight" | "surface" | "dead_pixels" | "patch" | "retouch")
}
/// Every type a node can have, in the order of menus.
pub fn all() -> Vec<String> {
    let mut v: Vec<String> = KINDS.iter().chain(crate::comp_more::KINDS).chain(crate::comp_particles::KINDS).chain(crate::comp_space::KINDS).chain(crate::comp_flow::KINDS).chain(crate::comp_io::KINDS).chain(crate::comp_deep::KINDS).map(|k| k.id.to_string()).collect();
    v.push("text".into());
    v.push("grade".into());
    v.push("3d.text".into());
    v.extend(schemas::all_generators().map(|s| format!("gen.{}", s.id)));
    v.extend(schemas::all_video_fx().filter(|s| s.flags & TEMPORAL == 0 && !by_depth(s.id)).map(|s| format!("fx.{}", s.id)));
    v
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tables_are_consistent() {
        for id in all() {
            let k = kind(&id).unwrap_or_else(|| panic!("{id}"));
            assert!(!k.en.is_empty() && !k.zh.is_empty() && !k.category.is_empty(), "{id}");
            let mut seen = std::collections::HashSet::new();
            assert!(k.ports.iter().all(|p| seen.insert(p.id)), "{id}: two ports of one name");
            let mut seen = std::collections::HashSet::new();
            for d in k.schema.defs {
                assert!(seen.insert(d.id), "{id}: two parameters '{}'", d.id);
                assert!(d.min <= d.max && d.smin <= d.smax, "{id}.{}", d.id);
                for c in &d.def[..d.ty.comps()] {
                    assert!((d.min..=d.max).contains(c), "{id}.{}: default {c} outside of {} to {}", d.id, d.min, d.max)
                }
            }
            for (i, p) in k.ports.iter().enumerate() {
                assert_eq!(k.port_named(p.id), Some(i), "{id}.{}", p.id);
            }
        }
        assert_eq!(kind("shape").unwrap().schema.defs[sh::REPEAT].id, "repeat");
        assert!(kind("fx.noise_reduction").is_none() && kind("fx.gaussian_blur").is_some() && kind("gen.solid").is_some() && kind("x").is_none());
        let m = kind("multi_merge").unwrap();
        assert_eq!((m.port_named("layer1"), m.port_named("layer2"), m.port_named("layer8"), m.port_named("layer9")), (Some(2), Some(3), Some(9), None));
        assert!(m.port(9).is_some() && m.port(10).is_none() && kind("merge").unwrap().port(3).is_none());
        assert_eq!(kind("group").unwrap().port_named("in3"), Some(2));
    }
}
