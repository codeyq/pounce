//! Nodes of particles (comp-particles): emitters, what is done to their particles, and what draws them. A wire of particles is a stream: whoever it goes through does
//! something to all of them, from the moment they are born.
use crate::comp_kinds::{Kind, MASK, PortDef, PortType, flags, img, need, px};
use crate::params::ParamType::Vec3;
use crate::params::{ParamDef, ParamSchema};
use crate::schemas::{ang, ch, col, f, int, on, p, v2};

const U: [f32; 2] = [0., 1.];
const P100: [f32; 2] = [0., 100.];
const FAR: [f32; 2] = [-32768., 32768.];
const fn pct(id: &'static str, en: &'static str, zh: &'static str, def: f32, group: &'static str) -> ParamDef { f(id, en, zh, def, P100, P100, "%", group) }
const fn pt(id: &'static str, en: &'static str, zh: &'static str, group: &'static str) -> ParamDef { v2(id, en, zh, [0.5, 0.5], [-4., 5.], U, "", group) }
const fn deep(id: &'static str, en: &'static str, zh: &'static str, group: &'static str) -> ParamDef { f(id, en, zh, 0., FAR, [-1000., 1000.], "px@1080", group) }
const fn stream(id: &'static str, en: &'static str, zh: &'static str, needed: bool) -> PortDef { PortDef { id, en, zh, ty: PortType::Particles, needed } }
const SEED: ParamDef = int("seed", "Seed", "随机种子", 1., [0., 99999.], "chance");

static NO_PORTS: [PortDef; 0] = [];
static STREAM: [PortDef; 1] = [stream("particles", "Particles", "粒子", true)];
static STREAMS: [PortDef; 1] = [stream("particles1", "Particles", "粒子", false)];
static OF_IMAGE: [PortDef; 1] = [need("image", "Image", "图像")];
static RENDER_P: [PortDef; 4] = [stream("particles", "Particles", "粒子", true), img("image", "Image of a particle", "粒子图像"), img("below", "Below", "下层"), MASK];

pub const REGIONS: &[&str] = &["point", "line", "rectangle", "ellipse", "box", "sphere"];
macro_rules! emitter { ($($first:expr),*) => { [$($first,)*
    f("rate", "Rate", "发射率", 60., [0., 20000.], [0., 500.], "/s", "emission"),
    f("burst", "At the beginning", "起始发射数", 0., [0., 20000.], [0., 1000.], "", "emission"),
    f("from", "Begins at", "开始于", 0., [-3600., 86400.], [0., 10.], "s", "emission"),
    f("long", "Lasts (0 = for ever)", "持续（0 为一直）", 0., [0., 86400.], [0., 10.], "s", "emission"),
    f("before", "Run before the beginning", "预先运行", 0., [0., 120.], [0., 10.], "s", "emission"),
    f("life", "Life", "寿命", 2., [0.02, 600.], [0.1, 10.], "s", "life"),
    pct("life_var", "Life varies", "寿命变化", 25., "life"),
    ang("angle", "Direction", "方向", -90., "motion"),
    f("pitch", "Out of the picture", "纵深方向", 0., [-90., 90.], [-90., 90.], "°", "motion"),
    f("spread", "Spread", "扩散角", 40., [0., 360.], [0., 360.], "°", "motion"),
    f("speed", "Speed", "速度", 300., [0., 20000.], [0., 1500.], "px@1080/s", "motion"),
    pct("speed_var", "Speed varies", "速度变化", 30., "motion"),
    f("size", "Size", "大小", 16., [0., 4000.], [0., 200.], "px@1080", "look"),
    pct("size_var", "Size varies", "大小变化", 30., "look"),
    f("size_end", "Size at the end", "结束大小", 100., [0., 2000.], [0., 200.], "%", "look"),
    ang("turn", "Rotation", "旋转", 0., "look"),
    pct("turn_var", "Rotation varies", "旋转变化", 0., "look"),
    f("spin", "Spin", "自转", 0., [-3600., 3600.], [-360., 360.], "°/s", "look"),
    pct("spin_var", "Spin varies", "自转变化", 0., "look"),
    col("color", "Colour", "颜色", [1., 1., 1., 1.], "look"),
    col("color_end", "Colour at the end", "结束颜色", [1., 1., 1., 1.], "look"),
    pct("fade_in", "Comes in over", "淡入", 5., "look"),
    pct("fade_out", "Goes out over", "淡出", 30., "look"),
    SEED,
] } }
static EMITTER: [ParamDef; 28] = emitter!(
    ch("region", "Region", "区域", REGIONS, 0, "region"),
    pt("center", "Center", "中心", "region"),
    deep("depth", "Depth", "纵深", "region"),
    p("area", "Size of the region", "区域大小", Vec3, [400., 200., 200., 0.], [0., 32768.], [0., 1920.], "px@1080", "region")
);
static IMAGE: [ParamDef; 25] = emitter!(deep("depth", "Depth", "纵深", "region"));
static GRAVITY: [ParamDef; 3] = [
    f("strength", "Strength", "强度", 400., [-20000., 20000.], [-1500., 1500.], "px@1080/s²", "force"),
    ang("angle", "Direction", "方向", 90., "force"),
    f("pitch", "Out of the picture", "纵深方向", 0., [-90., 90.], [-90., 90.], "°", "force"),
];
static ATTRACT: [ParamDef; 5] = [
    pt("center", "Center", "中心", "force"),
    deep("depth", "Depth", "纵深", "force"),
    f("strength", "Strength", "强度", 400., [-20000., 20000.], [-1500., 1500.], "px@1080/s²", "force"),
    f("falloff", "Falloff", "衰减", 1., [0., 4.], [0., 3.], "", "force"),
    px("radius", "Reach (0 = everywhere)", "范围（0 为全部）", 0., 32768., 1000., "force"),
];
static VORTEX: [ParamDef; 4] = [
    pt("center", "Center", "中心", "force"),
    deep("depth", "Depth", "纵深", "force"),
    f("strength", "Strength", "强度", 400., [-20000., 20000.], [-1500., 1500.], "px@1080/s²", "force"),
    px("radius", "Reach (0 = everywhere)", "范围（0 为全部）", 0., 32768., 1000., "force"),
];
static TURBULENCE: [ParamDef; 4] = [
    f("strength", "Strength", "强度", 300., [0., 20000.], [0., 1500.], "px@1080/s²", "force"),
    f("scale", "Scale", "缩放", 200., [1., 8000.], [20., 1000.], "px@1080", "force"),
    f("speed", "Speed", "速度", 0.5, [-20., 20.], [0., 4.], "/s", "force"),
    SEED,
];
static DRAG: [ParamDef; 1] = [f("amount", "Amount", "强度", 1., [0., 100.], [0., 5.], "/s", "force")];
static BOUNCE: [ParamDef; 7] = [
    ch("shape", "Shape", "形状", &["floor", "box", "ellipse"], 0, "bounce"),
    v2("center", "Center", "中心", [0.5, 0.9], [-4., 5.], U, "", "bounce"),
    deep("depth", "Depth", "纵深", "bounce"),
    p("area", "Size", "大小", Vec3, [1200., 700., 0., 0.], [0., 32768.], [0., 1920.], "px@1080", "bounce"),
    on("outside", "From outside", "从外侧反弹", false, "bounce"),
    f("elastic", "Elasticity", "弹性", 70., [0., 200.], P100, "%", "bounce"),
    pct("friction", "Friction", "摩擦", 10., "bounce"),
];
static FLOCK: [ParamDef; 5] = [
    f("range", "Reach", "范围", 120., [1., 4000.], [10., 400.], "px@1080", "flock"),
    f("separation", "Keep apart", "分离", 300., [0., 20000.], [0., 1000.], "", "flock"),
    f("alignment", "Go along", "对齐", 2., [0., 100.], [0., 10.], "", "flock"),
    f("cohesion", "Stay together", "聚合", 1., [0., 100.], [0., 10.], "", "flock"),
    f("limit", "Fastest (0 = any)", "最高速度（0 为不限）", 600., [0., 20000.], [0., 1500.], "px@1080/s", "flock"),
];
static SPAWN: [ParamDef; 9] = [
    ch("when", "When", "时机", &["end", "every"], 0, "spawn"),
    f("every", "Every", "间隔", 0.25, [0.02, 600.], [0.05, 2.], "s", "spawn"),
    int("count", "Count", "数量", 8., [1., 200.], "spawn"),
    f("speed", "Speed", "速度", 200., [0., 20000.], [0., 1000.], "px@1080/s", "spawn"),
    f("spread", "Spread", "扩散角", 360., [0., 360.], [0., 360.], "°", "spawn"),
    f("life", "Life", "寿命", 1., [0.02, 600.], [0.1, 5.], "s", "spawn"),
    f("size", "Size", "大小", 50., [0., 1000.], P100, "%", "spawn"),
    f("inherit", "Keeps its motion", "继承速度", 20., [-200., 200.], P100, "%", "spawn"),
    SEED,
];
static RENDER: [ParamDef; 12] = [
    ch("space", "Space", "空间", &["2d", "3d"], 0, "draw"),
    ch("style", "Style", "样式", &["soft", "dot", "square", "streak", "image"], 0, "draw"),
    ch("blend", "Blend", "混合", &["over", "add"], 0, "draw"),
    f("scale", "Size", "大小", 100., [0., 2000.], [0., 200.], "%", "draw"),
    pct("opacity", "Opacity", "不透明度", 100., "draw"),
    f("streak", "Length of streaks", "拖尾长度", 0.05, [0., 10.], [0., 0.5], "s", "draw"),
    on("orient", "Turn along the way", "沿运动方向旋转", false, "draw"),
    f("fov", "Field of view", "视角", 40., [1., 150.], [10., 120.], "°", "camera"),
    v2("move", "Camera position", "摄像机位置", [0., 0.], FAR, [-1000., 1000.], "px@1080", "camera"),
    f("closer", "Camera distance", "摄像机前移", 0., FAR, [-1000., 1000.], "px@1080", "camera"),
    ang("yaw", "Camera turn", "摄像机左右转", 0., "camera"),
    f("tilt", "Camera tilt", "摄像机俯仰", 0., [-89., 89.], [-89., 89.], "°", "camera"),
];
static NONE: [ParamDef; 0] = [];

macro_rules! kinds { ($($id:literal, $en:literal, $zh:literal, $out:ident, $ports:ident, $defs:ident, $flags:expr;)*) => {
    pub(crate) static KINDS: &[Kind] = &[$({
        static S: ParamSchema = ParamSchema { id: concat!("comp.", $id), en: $en, zh: $zh, category: "particle", defs: &$defs, flags: 0 };
        Kind { id: $id, en: $en, zh: $zh, category: "particle", out: PortType::$out, ports: &$ports, schema: &S, flags: $flags }
    }),*];
} }
kinds! {
    "particle.emitter", "Emitter", "粒子发射器", Particles, NO_PORTS, EMITTER, flags::SOURCE;
    "particle.image", "Image Emitter", "图像粒子", Particles, OF_IMAGE, IMAGE, 0;
    "particle.gravity", "Directional Force", "定向力", Particles, STREAM, GRAVITY, 0;
    "particle.attract", "Point Force", "点力", Particles, STREAM, ATTRACT, 0;
    "particle.vortex", "Vortex", "漩涡力", Particles, STREAM, VORTEX, 0;
    "particle.turbulence", "Turbulence", "湍流", Particles, STREAM, TURBULENCE, 0;
    "particle.drag", "Drag", "阻力", Particles, STREAM, DRAG, 0;
    "particle.bounce", "Bounce", "反弹", Particles, STREAM, BOUNCE, 0;
    "particle.flock", "Flock", "群集", Particles, STREAM, FLOCK, 0;
    "particle.spawn", "Spawn", "衍生粒子", Particles, STREAM, SPAWN, 0;
    "particle.merge", "Merge Particles", "合并粒子", Particles, STREAMS, NONE, flags::MANY;
    "particle.render", "Draw Particles", "绘制粒子", Image, RENDER_P, RENDER, 0;
}
