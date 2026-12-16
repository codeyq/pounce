//! Own properties of objects (name, label, settings) as parameters: the same tables, addresses and commands as every other parameter
//! (E-1, G-49, G-59). `param_get` and `param_set` read and write them, the Inspector shows them, undo names them.
use super::params::Target;
use super::*;
use pn_color as pc;
use pn_model::edit as ed;
use pn_model::limits;
use pn_model::params::{num, parse_value, value_json};
use pn_model::schemas::{ch, f, int, on, txt, v2};
use std::sync::Arc;

pub const LABELS: &[&str] = &[
    "none", "orange", "apricot", "yellow", "lime", "olive", "green", "teal", "navy", "blue", "purple", "violet", "pink", "tan", "beige", "brown", "chocolate",
];
/// `Clip::channel_mode` by index.
pub const CHANNELS: &[&str] =
    &["stereo", "left", "right", "mono", "channel_1", "channel_2", "channel_3", "channel_4", "channel_5", "channel_6", "channel_7", "channel_8"];
/// `StabModel` by index.
const STABILIZE: &[&str] = &["translation", "similarity", "perspective", "gyro", "perforations"];
const RETIME: &[&str] = &["nearest", "blend", "optical_flow", "ml"];
/// What keyframes do when a clip is trimmed or gets another speed.
pub const KEYS_GO: &[&str] = &["content", "edges", "stretch"];
/// `FlowRange`, `FlowQuality` by index.
const FLOW_RANGE: &[&str] = &["small", "medium", "large"];
const FLOW_QUALITY: &[&str] = &["faster", "better", "best"];
const GENERATORS: &[&str] = &["solid", "gradient", "smpte_bars", "ramp", "color_checker", "checkerboard", "noise", "grid", "zone_plate", "countdown", "timecode", "ebu_bars", "timer", "bt2111_bars", "palette", "tone", "ltc"];
const TRANSITIONS: &[&str] = &[
    "cross_dissolve", "additive_dissolve", "film_dissolve", "dip_to_color", "wipe", "iris", "clock_wipe", "barn_door", "push", "slide", "cover", "zoom_blur", "whip_pan",
    "blur_dissolve", "glitch", "luma_fade", "spin", "light_leak", "film_burn", "morph_cut", "audio_fade",
    "non_additive_dissolve", "flash", "split", "bands", "x_wipe", "spiral_wipe", "gradient_wipe", "page_turn", "cube", "flip", "pixelate", "matte_wipe", "shake",
    "film_strip",
];
const RANGE: &[&str] = &["auto", "video", "full"];
const MODE: &[&str] = &["inherit", "managed", "lut", "bypass"];
const DRT: &[&str] = &["pounce2", "pounce", "filmic", "aces", "aces2", "hue", "none", "ocio"];
/// The first of each is stored as "" (`pn_model::colour_ids`).
const GAMUT_LIMIT: &[&str] = &["none", "p3", "rec709"];
/// Broadcast safe: off, or a range of `pn_color::legal::RANGES`.
const LEGAL: &[&str] = &["none", "nominal", "preferred"];
const WHITE: &[&str] = &["own", "d60", "dci"];
const SDR_TO_HDR: &[&str] = &["direct", "expand"];
const HDR_TO_SDR: &[&str] = &["render", "bt2408"];
const SAMPLE: &[&str] = &["44100", "48000", "88200", "96000"];
const OPERATION: &[&str] = &["add", "subtract", "intersect"];
const U: [f32; 2] = [0., 1.];
const SIDE: [f32; 2] = [limits::SIDE[0] as f32, limits::SIDE[1] as f32];
const SPEED: [f32; 2] = [limits::SPEED[0] as f32, limits::SPEED[1] as f32];
const RATING: [f32; 2] = [limits::RATING[0] as f32, limits::RATING[1] as f32];

static CLIP: [ParamDef; 39] = [
    txt("name", "Name", "名称", "general"),
    on("enabled", "Enabled", "启用", true, "general"),
    ch("label", "Label colour", "标签颜色", LABELS, 0, "general"),
    txt("role", "Role", "角色", "general"),
    txt("note", "Note", "备注", "notes"),
    // a factor, as in every command; the interface shows per cent
    f("speed", "Speed", "速度", 1., SPEED, [0.1, 4.], "", "retime"),
    on("reverse", "Reverse", "倒放", false, "retime"),
    on("preserve_pitch", "Keep pitch", "保持音高", true, "retime"),
    ch("retime", "Frame interpolation", "帧插值", RETIME, 0, "retime"),
    ch("flow_range", "Motion range", "运动范围", FLOW_RANGE, 1, "retime"),
    ch("flow_quality", "Flow quality", "光流质量", FLOW_QUALITY, 1, "retime"),
    on("freeze", "Freeze frame", "冻结帧", false, "retime"),
    ch("keys_go", "Keyframes go with", "关键帧跟随", KEYS_GO, 0, "retime"),
    f("fade_in", "Fade in", "淡入", 0., [0., 3600.], [0., 5.], "s", "fades"),
    f("fade_out", "Fade out", "淡出", 0., [0., 3600.], [0., 5.], "s", "fades"),
    ch("channel_mode", "Channels", "声道", CHANNELS, 0, "volume"),
    txt("channel_order", "Channel order", "声道顺序", "volume"),
    int("angle", "Angle", "机位", 0., [0., 63.], "general"),
    ch("generator", "Generator", "生成器", GENERATORS, 0, "generator"),
    ch("stab_mode", "Corrected motion", "校正的运动", STABILIZE, 1, "stabilization"),
    f("stab_smooth", "Smoothing", "平滑", 0., limits::STAB_SMOOTH, [0., 3.], "s", "stabilization"),
    on("stab_lock", "Hold still", "固定机位", false, "stabilization"),
    f("stab_max_zoom", "Largest zoom", "最大裁切", 1.2, limits::STAB_ZOOM, [1.01, 1.6], "×", "stabilization"),
    on("stab_adaptive", "Zoom as needed", "按需裁切", false, "stabilization"),
    txt("color_space", "Input colour space", "输入色彩空间", "input"),
    ch("range", "Range", "范围", RANGE, 0, "input"),
    ParamDef { group: "input", ..super::decode::ALPHA },
    decode::SPACE,
    decode::GAMUT,
    decode::EXPOSURE,
    decode::ISO,
    decode::KELVIN,
    decode::TINT,
    decode::HIGHLIGHTS,
    decode::NOISE,
    decode::SHARPNESS,
    decode::LENS_FIX,
    decode::SIZE,
    decode::DEMOSAIC,
];
/// What people write about a take (`MediaItem::field`), in the order of a camera report.
pub const TAKE: [&str; 5] = ["scene", "shot", "take", "camera", "reel"];
static MEDIA: [ParamDef; 51] = [
    txt("name", "Name", "名称", "general"),
    ch("label", "Label colour", "标签颜色", LABELS, 0, "general"),
    int("rating", "Rating", "评分", 0., RATING, "general"),
    txt("keywords", "Keywords", "关键词", "general"),
    txt("scene", "Scene", "场", "take"),
    txt("shot", "Shot", "镜号", "take"),
    txt("take", "Take", "次", "take"),
    txt("camera", "Camera", "机位", "take"),
    txt("reel", "Reel", "卷号", "take"),
    txt("note", "Note", "备注", "notes"),
    txt("color_space", "Input colour space", "输入色彩空间", "color"),
    ch("range", "Range", "范围", RANGE, 0, "color"),
    f("exposure", "Exposure", "曝光", 0., limits::EXPOSURE, [-4., 4.], "stops", "color"),
    ch("mode", "Pipeline", "管线", MODE, 0, "color"),
    txt("lut", "LUT", "LUT", "color"),
    txt("lut_input", "LUT input", "LUT 输入", "color"),
    txt("lut_output", "LUT output", "LUT 输出", "color"),
    f("lut_mix", "LUT mix", "LUT 混合", 1., limits::LOOKS, U, "", "color"),
    txt("look", "Look", "风格", "color"),
    f("look_mix", "Look mix", "风格混合", 1., limits::LOOKS, U, "", "color"),
    ch("channel_mode", "Channels", "声道", CHANNELS, 0, "audio"),
    txt("channel_order", "Channel order", "声道顺序", "audio"),
    txt("proxy", "Proxy", "代理", "files"),
    txt("path", "File", "文件", "files"),
    on("growing", "Still being written", "仍在写入", false, "files"),
    decode::ALPHA,
    decode::ASPECT,
    decode::TURN,
    decode::START,
    decode::RATE,
    decode::CONFORM,
    decode::METHOD,
    decode::ORDER,
    decode::PULL,
    decode::PART,
    decode::LONG_SIDE,
    decode::PROJECTION,
    decode::FIELD,
    decode::PROCESSOR,
    decode::SPACE,
    decode::GAMUT,
    decode::EXPOSURE,
    decode::ISO,
    decode::KELVIN,
    decode::TINT,
    decode::HIGHLIGHTS,
    decode::NOISE,
    decode::SHARPNESS,
    decode::LENS_FIX,
    decode::SIZE,
    decode::DEMOSAIC,
];
/// Width of a pixel over its height.
const ASPECT: ParamDef = f("pixel_aspect", "Pixel aspect", "像素宽高比", 1., [0.25, 4.], [0.5, 2.], "×", "defaults");
/// A choice whose first is stored as "".
fn stored(of: &[&str], id: &str) -> Value {
    json!(if id.is_empty() { of[0] } else { id })
}
fn to_store(of: &[&str], i: f32) -> String {
    of.get(i as usize).filter(|_| i as usize > 0).map_or(String::new(), |s| s.to_string())
}
/// The choices of the colour settings that are stored so; `color_manage` takes the same words.
/// "Still being written" (media-growing): what the file holds now is remembered, so that another one under its name is known.
pub(super) fn set_growing(m: &mut MediaItem, on: bool) {
    if on && !m.growing && m.replaced.is_none() {
        pn_media::mark_growing(std::path::Path::new(&m.path), &mut m.info);
    }
    m.growing = on;
}
pub(super) fn color_choice(key: &str) -> Option<&'static [&'static str]> {
    Some(match key {
        "sdr_to_hdr" => SDR_TO_HDR,
        "hdr_to_sdr" => HDR_TO_SDR,
        "gamut_limit" => GAMUT_LIMIT,
        "white" => WHITE,
        "broadcast_safe" => LEGAL,
        _ => return None,
    })
}
static PROJECT: [ParamDef; 44] = [
    txt("name", "Name", "名称", "general"),
    txt("note", "Notes", "备注", "general"),
    txt("rate", "Frame rate of new timelines", "新时间线帧率", "defaults"),
    v2("size", "Size of new timelines", "新时间线尺寸", [3840., 2160.], SIDE, [16., 8192.], "px", "defaults"),
    ASPECT,
    ch("sample_rate", "Audio rate of new timelines", "新时间线采样率", SAMPLE, 1, "defaults"),
    ch("scaling", "Scaling in new timelines", "新时间线异形画面缩放", pn_model::schemas::FIT, 0, "defaults"),
    txt("working", "Working space", "工作空间", "color"),
    txt("output", "Output", "输出", "color"),
    ch("drt", "Display transform", "显示变换", DRT, 0, "color"),
    f("peak_nits", "Display peak", "显示峰值", 100., limits::PEAK, [100., 4000.], "nits", "color"),
    f("drt_contrast", "Display contrast", "显示对比度", 1., limits::CONTRAST, [0.7, 1.4], "", "color"),
    f("paper_white", "Reference white", "参考白", 203., limits::WHITE, [80., 400.], "nits", "color"),
    ch("sdr_to_hdr", "SDR in HDR", "HDR 中的 SDR", SDR_TO_HDR, 0, "color"),
    ch("hdr_to_sdr", "HDR in SDR", "SDR 中的 HDR", HDR_TO_SDR, 0, "color"),
    ch("gamut_limit", "Gamut limit", "色域限制", GAMUT_LIMIT, 0, "color"),
    ch("white", "White of the picture", "画面白点", WHITE, 0, "color"),
    on("gamut_compress", "Compress camera colours", "压缩摄影机色域", false, "color"),
    ch("broadcast_safe", "Broadcast safe", "广播安全", LEGAL, 0, "color"),
    on("broadcast_show", "Show what is made safe", "标出被限制的部分", false, "color"),
    txt("viewer_lut", "Viewer LUT", "查看器 LUT", "color"),
    txt("feed_lut", "Clean feed LUT", "纯净画面 LUT", "color"),
    txt("scopes_lut", "Scopes LUT", "示波器 LUT", "color"),
    txt("output_lut", "Video output LUT", "视频输出 LUT", "color"),
    ch("mode", "Pipeline", "管线", MODE, 1, "pipeline"),
    txt("lut", "LUT", "LUT", "pipeline"),
    txt("lut_input", "LUT input", "LUT 输入", "pipeline"),
    txt("lut_output", "LUT output", "LUT 输出", "pipeline"),
    f("lut_mix", "LUT mix", "LUT 混合", 1., limits::LOOKS, U, "", "pipeline"),
    txt("look", "Look", "风格", "pipeline"),
    f("look_mix", "Look mix", "风格混合", 1., limits::LOOKS, U, "", "pipeline"),
    txt("lut_dirs", "LUT folders", "LUT 文件夹", "files"),
    decode::SPACE,
    decode::GAMUT,
    decode::EXPOSURE,
    decode::ISO,
    decode::KELVIN,
    decode::TINT,
    decode::HIGHLIGHTS,
    decode::NOISE,
    decode::SHARPNESS,
    decode::LENS_FIX,
    decode::SIZE,
    decode::DEMOSAIC,
];
static TIMELINE: [ParamDef; 23] = [
    txt("name", "Name", "名称", "general"),
    v2("size", "Size", "尺寸", [3840., 2160.], SIDE, [16., 8192.], "px", "format"),
    ParamDef { group: "format", ..ASPECT },
    txt("rate", "Frame rate", "帧率", "format"),
    txt("start_timecode", "Start timecode", "起始时间码", "format"),
    on("drop_frame", "Drop frame", "丢帧时间码", false, "format"),
    ch("scaling", "Scaling of other shapes", "异形画面缩放", pn_model::schemas::FIT, 0, "format"),
    txt("output", "Colour output", "色彩输出", "color"),
    f("peak_nits", "Display peak", "显示峰值", 100., limits::PEAK, [100., 4000.], "nits", "color"),
    txt("target", "Seen for", "查看版本", "color"),
    ch("sample_rate", "Sample rate", "采样率", SAMPLE, 1, "audio"),
    f("loudness_lufs", "Loudness target", "响度目标", -14., AIM, [-36., -5.], "LUFS", "audio"),
    f("true_peak", "True peak limit", "真峰值上限", -1., TRUE, [-6., 0.], "dBTP", "audio"),
    on("sphere", "360 video", "360 视频", false, "format"),
    on("stereo", "Both eyes", "双眼立体", false, "format"),
    on("vr180", "VR180: the half in front", "VR180：前方半球", false, "format"),
    on("album", "Album of photos", "照片相册", false, "general"),
    on("enabled", "Enabled", "启用", true, "general"),
    on("decompose", "Placed as its clips", "放入时拆成片段", false, "general"),
    on("position_lock", "Position lock", "位置锁定", false, "general"),
    on("ripple_markers", "Markers go with ripples", "标记随波纹移动", true, "general"),
    ch("mode", "Editing mode", "剪辑模式", MODES, 0, "general"),
    txt("note", "Notes", "备注", "notes"),
];
/// How a timeline is edited: tracks side by side, or a primary storyline without gaps with connected clips (`pn_model::edit::gapless`).
pub const MODES: &[&str] = &["tracks", "gapless"];
/// What a timeline can have of its own (`timeline op=settings`), in the order in which it is told.
pub const OF_TIMELINE: [&str; 16] = ["rate", "size", "pixel_aspect", "scaling", "vr180", "sphere", "stereo", "output", "peak_nits", "sample_rate", "loudness_lufs", "true_peak", "start_timecode", "drop_frame", "mode", "note"];
/// What the meters of a timeline can aim at.
const AIM: [f32; 2] = [-60., 0.];
const TRUE: [f32; 2] = [-24., 0.];
static TRACK: [ParamDef; 14] = [
    txt("name", "Name", "名称", "general"),
    on("enabled", "Enabled", "启用", true, "general"),
    ch("label", "Label colour", "标签颜色", LABELS, 0, "general"),
    on("locked", "Locked", "锁定", false, "general"),
    on("position_lock", "Position lock", "位置锁定", false, "general"),
    on("solo", "Solo", "独奏", false, "general"),
    on("sync_lock", "Sync lock", "同步锁", true, "general"),
    on("target", "Target track", "目标轨道", true, "general"),
    on("auto_select", "Auto-select", "自动选择", true, "general"),
    f("height", "Height", "高度", 0., limits::TRACK_HEIGHT, [0., 240.], "pt", "general"),
    super::mixer::TRACK_FORMAT,
    super::mixer::TRACK_OUT,
    super::mixer::TRACK_GROUP,
    super::mixer::TRACK_AUTO,
];
static MARKER: [ParamDef; 12] = [
    txt("name", "Name", "名称", "general"),
    ch("label", "Label colour", "标签颜色", LABELS, 9, "general"),
    txt("note", "Note", "备注", "general"),
    f("time", "Time", "时间", 0., [0., 1e6], [0., 3600.], "s", "general"),
    f("duration", "Duration", "时长", 0., [0., 1e6], [0., 60.], "s", "general"),
    txt("keywords", "Keywords", "关键词", "general"),
    on("enabled", "Enabled", "启用", true, "general"),
    on("chapter", "Chapter", "章节", false, "chapter"),
    txt("title", "Title", "标题", "chapter"),
    f("thumbnail", "Picture at", "画面位置", 0., [0., 1e6], [0., 3600.], "s", "chapter"),
    txt("draw_color", "Colour of the drawing", "批注颜色", "drawn"),
    f("draw_width", "Line of the drawing", "批注线宽", 6., [0.1, 200.], [1., 24.], "px", "drawn"),
];
static BIN: [ParamDef; 3] =
    [txt("name", "Name", "名称", "general"), ch("label", "Label colour", "标签颜色", LABELS, 0, "general"), on("enabled", "Enabled", "启用", true, "general")];
static STILL: [ParamDef; 1] = [txt("name", "Name", "名称", "general")];
static TRANSITION: [ParamDef; 4] = [
    ch("type", "Transition", "转场", TRANSITIONS, 0, "transition"),
    f("duration", "Duration", "时长", 1., [0.001, 600.], [0.04, 5.], "s", "transition"),
    f("align", "Alignment", "对齐", 0.5, limits::ALIGN, U, "", "transition"),
    on("enabled", "Enabled", "启用", true, "transition"),
];
static FX: [ParamDef; 1] = [on("enabled", "Enabled", "启用", true, "general")];
static NODE: [ParamDef; 5] =
    [txt("label", "Label", "标签", "general"), ch("label_color", "Label colour", "标签颜色", LABELS, 0, "general"), on("enabled", "Enabled", "启用", true, "general"), txt("lut", "LUT", "LUT", "lut"), f("lut_mix", "LUT mix", "LUT 混合", 1., limits::MIX, U, "", "lut")];
static WINDOW: [ParamDef; 4] = [
    txt("name", "Name", "名称", "window"),
    on("enabled", "Enabled", "启用", true, "window"),
    on("invert", "Invert", "反转", false, "window"),
    ch("operation", "Operation", "运算", OPERATION, 0, "window"),
];
macro_rules! tables { ($($n:ident = $id:literal, $en:literal, $zh:literal, $t:ident;)*) => { $(pub fn $n() -> &'static ParamSchema { static S: ParamSchema = ParamSchema { id: $id, en: $en, zh: $zh, category: "object", defs: &$t, flags: 0 }; &S })* } }
tables! {
    clip = "clip", "Clip", "片段", CLIP;
    media = "media", "Media item", "媒体", MEDIA;
    project = "project", "Project", "项目", PROJECT;
    timeline = "timeline", "Timeline", "时间线", TIMELINE;
    track = "track", "Track", "轨道", TRACK;
    marker = "marker", "Marker", "标记", MARKER;
    bin = "bin", "Bin", "素材箱", BIN;
    still = "still", "Still", "静帧", STILL;
    transition = "transition", "Transition", "转场", TRANSITION;
    fx = "fx", "Effect", "特效", FX;
    node = "node_object", "Node", "节点", NODE;
    window = "window_object", "Window", "窗口", WINDOW;
}
/// Own properties of a kind of object.
pub fn table(t: &Target) -> Option<&'static ParamSchema> {
    Some(match t {
        Target::Clip(_) => clip(),
        Target::Media(_) => media(),
        Target::Project => project(),
        Target::Timeline(_) => timeline(),
        Target::Track(_) => track(),
        Target::Marker(_) => marker(),
        Target::Bin(_) => bin(),
        Target::Still(_) => still(),
        Target::Transition(..) => transition(),
        Target::Fx(_) => fx(),
        Target::Node(..) => node(),
        Target::Window(_) => window(),
        Target::Comp(_) => super::comp_own::comp(),
        Target::CompNode(..) => super::comp_own::node(),
        Target::Bus(_) => super::mixer::bus_table(),
        Target::Vca(_) => super::mixer::vca_table(),
        Target::Title(_) | Target::Generator(_) | Target::Trim(..) | Target::Master | Target::Job(_) | Target::Send(_) | Target::Group(_) => return None,
    })
}
fn label(l: LabelColor) -> Value {
    serde_json::to_value(l).unwrap_or_default()
}
fn pipeline(c: &ColorPipeline, id: &str) -> Option<Value> {
    Some(match id {
        "mode" => serde_json::to_value(c.mode).unwrap_or_default(),
        "lut" => json!(c.lut),
        "lut_input" => json!(c.lut_input),
        "lut_output" => json!(c.lut_output),
        "lut_mix" => num(c.lut_mix),
        "look" => json!(c.look),
        "look_mix" => num(c.look_mix),
        _ => return None,
    })
}
/// Every graph of a timeline: clips, the timeline itself, groups.
fn graphs<'a>(p: &'a Project, s: &'a Sequence) -> impl Iterator<Item = (Id, &'a Arc<Grade>)> {
    let clips = s.tracks().flat_map(|t| t.clips.iter()).filter_map(|c| c.grade.as_ref().map(|g| (c.id, g)));
    clips.chain(s.grade.iter().map(move |g| (s.id, g))).chain(p.groups.iter().flat_map(|g| g.pre.iter().chain(&g.post).map(move |x| (g.id, x))))
}
fn find_window<'a>(p: &'a Project, s: &'a Sequence, w: Id) -> Option<&'a Window> {
    graphs(p, s).flat_map(|(_, g)| g.nodes.iter().flat_map(|n| n.windows.iter())).find(|x| x.id == w)
}
pub(super) fn find_fx<'a>(p: &'a Project, s: &'a Sequence, id: Id) -> Option<&'a Effect> {
    let of_tracks = s.tracks().flat_map(|t| t.afx.iter().chain(t.clips.iter().flat_map(|c| c.fx.iter().chain(&c.afx))));
    s.mix_fx().chain(s.picture_fx()).chain(of_tracks).chain(p.groups.iter().flat_map(|g| &g.fx)).find(|e| e.id == id)
}
/// Value of one own property of a clip; None when it does not exist or does not apply to this clip.
pub fn clip_value(p: &Project, c: &Clip, id: &str) -> Option<Value> {
    Some(match id {
        "name" => json!(c.name),
        "enabled" => json!(c.enabled),
        "label" => label(c.label),
        "note" => json!(c.note),
        "role" => json!(c.role),
        "keys_go" => serde_json::to_value(c.keys_go).ok()?,
        "speed" if c.has_source() => num(c.speed.abs() as f32),
        "reverse" if c.has_source() => json!(c.reverse),
        "preserve_pitch" if c.has_source() => json!(c.preserve_pitch),
        "retime" if c.has_source() => serde_json::to_value(c.retime).ok()?,
        "flow_range" if c.has_source() => serde_json::to_value(c.flow.range).ok()?,
        "flow_quality" if c.has_source() => serde_json::to_value(c.flow.quality).ok()?,
        "freeze" if c.has_source() => json!(c.freeze),
        k if k.starts_with("stab_") => {
            let s = c.stabilization.as_ref()?;
            match k {
                "stab_mode" => json!(STABILIZE[s.model as usize]),
                "stab_smooth" => json!(s.smooth),
                "stab_lock" => json!(s.lock),
                "stab_max_zoom" => json!(s.max_zoom),
                "stab_adaptive" => json!(s.adaptive),
                _ => return None,
            }
        }
        "fade_in" => num(c.fade_in.secs() as f32),
        "fade_out" => num(c.fade_out.secs() as f32),
        "channel_mode" => json!(CHANNELS.get(c.channel_mode as usize).unwrap_or(&"stereo")),
        "channel_order" => json!(channel_text(&c.channel_order)),
        "angle" if c.kind == ClipKind::Multicam => json!(c.angle),
        "generator" if c.kind == ClipKind::Generator => json!(c.generator),
        "color_space" if c.kind == ClipKind::Media => json!(c.input.space),
        "range" if c.kind == ClipKind::Media => json!(range_word(c.input.full)),
        "alpha" if c.kind == ClipKind::Media => json!(super::decode::ALPHA.choices.get(c.input.alpha as usize)?),
        // sound of it is not developed
        id if decode::is_raw(id) && c.kind == ClipKind::Media => return decode::get(&*p.read_by(c)?, id),
        _ => return None,
    })
}
fn range_word(full: Option<bool>) -> &'static str {
    match full {
        None => "auto",
        Some(false) => "video",
        Some(true) => "full",
    }
}
/// Value of one own property of a node; `n`: None when there is none yet.
pub fn node_value(n: Option<&Node>, id: &str) -> Option<Value> {
    Some(match id {
        "label" => json!(n.map_or("", |n| n.label.as_str())),
        "label_color" => label(n.map_or(LabelColor::None, |n| n.color)),
        "enabled" => json!(n.is_none_or(|n| n.enabled)),
        "lut" => json!(n.map_or("", |n| n.lut.as_str())),
        "lut_mix" => num(n.map_or(1.0, |n| n.lut_mix)),
        _ => return None,
    })
}
/// Two nodes have the same value of an own property for certain: `node_value` need not be asked. False means nothing.
pub fn node_same(a: Option<&Node>, b: Option<&Node>, id: &str) -> bool {
    let (Some(a), Some(b)) = (a, b) else { return a.is_none() && b.is_none() };
    match id {
        "label" => a.label == b.label,
        "label_color" => a.color == b.color,
        "enabled" => a.enabled == b.enabled,
        "lut" => a.lut == b.lut,
        "lut_mix" => a.lut_mix == b.lut_mix,
        _ => false,
    }
}
/// Value of one own property of a transition.
pub fn transition_value(t: &Transition, id: &str) -> Option<Value> {
    Some(match id {
        "type" => json!(t.kind),
        "duration" => num(t.dur.secs() as f32),
        "align" => num(t.align),
        "enabled" => json!(!t.off),
        _ => return None,
    })
}
/// Two clips have the same value of an own property for certain: `clip_value` need not be asked. False means nothing.
pub fn clip_same(a: &Clip, b: &Clip, id: &str) -> bool {
    let source = a.has_source() == b.has_source();
    match id {
        "name" => a.name == b.name,
        "enabled" => a.enabled == b.enabled,
        "label" => a.label == b.label,
        "note" => a.note == b.note,
        "role" => a.role == b.role,
        "keys_go" => a.keys_go == b.keys_go,
        "speed" => source && a.speed == b.speed,
        "reverse" => source && a.reverse == b.reverse,
        "preserve_pitch" => source && a.preserve_pitch == b.preserve_pitch,
        "retime" => source && a.retime == b.retime,
        "flow_range" => source && a.flow.range == b.flow.range,
        "flow_quality" => source && a.flow.quality == b.flow.quality,
        "freeze" => source && a.freeze == b.freeze,
        "fade_in" => a.fade_in == b.fade_in,
        "fade_out" => a.fade_out == b.fade_out,
        "channel_mode" => a.channel_mode == b.channel_mode,
        "channel_order" => a.channel_order == b.channel_order,
        "angle" => a.kind == b.kind && a.angle == b.angle,
        "generator" => a.kind == b.kind && a.generator == b.generator,
        "color_space" => a.kind == b.kind && a.input.space == b.input.space,
        "range" => a.kind == b.kind && a.input.full == b.input.full,
        "alpha" => a.kind == b.kind && a.input.alpha == b.input.alpha,
        id if decode::is_raw(id) => a.kind == b.kind && a.media == b.media && a.input.raw == b.input.raw,
        _ => false,
    }
}
/// Value of one own property; None when the object or the property does not exist (or does not apply to this object).
pub fn get(p: &Project, seq: Option<&Sequence>, t: &Target, id: &str) -> Option<Value> {
    Some(match t {
        Target::Clip(c) => return clip_value(p, seq?.clip(*c)?, id),
        Target::Media(m) => {
            let m = p.media.get(m)?;
            match id {
                "name" => json!(m.name),
                "label" => label(m.label),
                "rating" => json!(m.rating),
                "keywords" => json!(m.keywords.join(", ")),
                "note" => json!(m.notes),
                "color_space" => json!(m.color_space_override),
                "range" => json!(range_word(m.range_override)),
                "exposure" => num(m.exposure),
                "channel_mode" => json!(CHANNELS.get(m.channel_mode as usize).unwrap_or(&"stereo")),
                "channel_order" => json!(channel_text(&m.channel_order)),
                "proxy" => json!(m.proxy_path),
                "path" => json!(m.path),
                "growing" => json!(m.growing),
                id if TAKE.contains(&id) => json!(m.field(id)),
                _ => return decode::get(m, id).or_else(|| pipeline(&m.pipeline, id)),
            }
        }
        Target::Project => match id {
            "name" => json!(p.name),
            "rate" => json!(p.default_rate.to_string()),
            "size" => json!([p.default_pixels.map_or(p.default_w, |x| x.columns), p.default_h]),
            "pixel_aspect" => num(p.default_pixels.map_or(1.0, |x| x.ratio() as f32)),
            "sample_rate" => json!(p.default_sample_rate.to_string()),
            "scaling" => json!(pn_model::schemas::FIT.get(p.default_scaling as usize).unwrap_or(&"fit")),
            "note" => json!(p.notes),
            "working" => json!(p.color.working),
            "output" => json!(pc::find_space(&p.color.output).map_or(p.color.output.as_str(), |s| s.id)),
            "drt" => json!(p.color.drt),
            "peak_nits" => num(p.color.peak_nits),
            "drt_contrast" => num(p.color.contrast),
            "viewer_lut" => json!(p.color.viewer_lut),
            "feed_lut" => json!(p.color.feed_lut),
            "scopes_lut" => json!(p.color.scopes_lut),
            "output_lut" => json!(p.color.output_lut),
            "paper_white" => num(p.color.paper_white),
            "sdr_to_hdr" => stored(SDR_TO_HDR, &p.color.sdr_to_hdr),
            "hdr_to_sdr" => stored(HDR_TO_SDR, &p.color.hdr_to_sdr),
            "gamut_limit" => stored(GAMUT_LIMIT, &p.color.gamut_limit),
            "white" => stored(WHITE, &p.color.white),
            "gamut_compress" => json!(p.color.gamut_compress),
            "broadcast_safe" => stored(LEGAL, &p.color.broadcast_safe),
            "broadcast_show" => json!(p.color.broadcast_show),
            "lut_dirs" => json!(p.lut_dirs.join("\n")),
            id if decode::is_raw(id) => return decode::developed(&p.raw, id),
            _ => return pipeline(&p.color.defaults, id),
        },
        Target::Timeline(i) => {
            let s = p.seq(*i)?;
            match id {
                "name" => json!(s.name),
                "size" => json!([s.stored().0, s.height]),
                "pixel_aspect" => num(s.pixels.map_or(1.0, |x| x.ratio() as f32)),
                "rate" => json!(s.rate.to_string()),
                "start_timecode" => json!(s.rate.timecode(s.rate.to_frame(s.start_tc), s.drop_frame)),
                "drop_frame" => json!(s.drop_frame),
                "sample_rate" => json!(s.sample_rate.to_string()),
                "scaling" => json!(pn_model::schemas::FIT.get(s.scaling as usize).unwrap_or(&"fit")),
                "output" => { let o = p.color_own(s).output.clone(); json!(pc::find_space(&o).map_or(o.as_str(), |d| d.id)) }
                "peak_nits" => num(p.color_own(s).peak_nits),
                "target" => json!(s.target),
                "loudness_lufs" => num(super::audio::delivery_target(p, s).0 as f32),
                "true_peak" => num(super::audio::delivery_target(p, s).1 as f32),
                "enabled" => json!(!s.off),
                "decompose" => json!(s.decompose),
                "sphere" => json!(s.sphere),
                "vr180" => json!(s.vr180),
                "stereo" => json!(s.stereo),
                "album" => json!(s.album),
                "position_lock" => json!(s.position_lock),
                "ripple_markers" => json!(!s.markers_stay),
                "mode" => json!(MODES[usize::from(s.gapless)]),
                "note" => json!(s.notes),
                _ => return None,
            }
        }
        Target::Track(i) => {
            let t = seq?.track(*i)?;
            match id {
                "name" => json!(t.name),
                "enabled" => json!(!t.muted),
                "label" => label(t.label),
                "locked" => json!(t.locked),
                "position_lock" => json!(t.position_lock),
                "solo" => json!(t.solo),
                "sync_lock" => json!(t.sync_lock),
                "target" => json!(t.target),
                "auto_select" => json!(t.auto_select),
                "height" => num(t.height),
                k if t.kind == TrackKind::Audio => return super::mixer::feed_value(seq?, t.id, k),
                _ => return None,
            }
        }
        Target::Marker(i) => {
            let x = ed::marker(seq?, *i)?;
            let m = x.marker;
            match id {
                "name" => json!(m.name),
                "label" => label(m.color),
                "note" => json!(m.note),
                "time" => num(x.t.secs() as f32),
                "duration" => num(m.dur.secs() as f32),
                "keywords" => json!(m.keywords.join(", ")),
                "enabled" => json!(!m.off),
                "chapter" => json!(m.chapter.is_some()),
                "title" => json!(m.chapter.as_ref()?.title),
                "thumbnail" => num(m.chapter.as_ref().map(|_| m.thumb())?.secs() as f32),
                "draw_color" => json!(m.shapes.first()?.color),
                "draw_width" => num(m.shapes.first()?.width),
                _ => return None,
            }
        }
        Target::Bin(i) => {
            let b = p.bins.iter().find(|b| b.id == *i)?;
            match id {
                "name" => json!(b.name),
                "label" => label(b.label),
                "enabled" => json!(!b.off),
                _ => return None,
            }
        }
        Target::Still(i) => match id {
            "name" => json!(p.stills.iter().find(|s| s.id == *i)?.name),
            _ => return None,
        },
        Target::Transition(c, head) => {
            let c = seq?.clip(*c)?;
            return transition_value(if *head { c.head.as_ref() } else { c.tail.as_ref() }?, id);
        }
        Target::Fx(i) => match id {
            "enabled" => json!(find_fx(p, seq?, *i)?.enabled),
            _ => return None,
        },
        Target::Node(c, n) => {
            let mut of = graphs(p, seq?).filter(|(o, _)| o == c);
            return node_value(of.find_map(|(_, g)| if *n == 0 { g.nodes.first() } else { g.node(*n) }), id);
        }
        Target::Comp(c) => return super::comp_own::get(p, *c, None, id),
        Target::CompNode(c, n) => return super::comp_own::get(p, *c, Some(*n), id),
        Target::Window(w) => {
            let w = find_window(p, seq?, *w)?;
            match id {
                "name" => json!(w.name),
                "enabled" => json!(!w.disabled),
                "invert" => json!(w.invert),
                "operation" => serde_json::to_value(w.op).ok()?,
                _ => return None,
            }
        }
        Target::Bus(_) | Target::Vca(_) => return super::mixer::get(seq?, t, id),
        Target::Title(_) | Target::Generator(_) | Target::Trim(..) | Target::Master | Target::Job(_) | Target::Send(_) | Target::Group(_) => return None,
    })
}
/// What a property of this object is when nothing was set: the table's default, except where the object has a better one.
pub fn default_of(p: &Project, t: &Target, d: &ParamDef) -> Value {
    // a clip goes back to its medium, a medium to the project
    if decode::is_raw(d.id) && d.group == "raw" {
        let of = match t {
            Target::Clip(i) => p.sequences.having_id(*i).find_map(|s| p.media.get(&s.clip(*i)?.media)).map(|m| m.decode.raw),
            Target::Media(_) => Some(p.raw),
            _ => None,
        };
        return decode::developed(&of.unwrap_or_default(), d.id).unwrap_or(Value::Null);
    }
    // (a generator is what it is: its kind is no change)
    if let (Target::Clip(i), "generator") = (t, d.id) {
        if let Some(c) = p.sequences.having_id(*i).find_map(|s| s.clip(*i)) {
            return json!(c.generator);
        }
    }
    if let Target::Timeline(_) = t {
        match d.id {
            "rate" => return json!(p.default_rate.to_string()),
            "size" => return json!([p.default_pixels.map_or(p.default_w, |x| x.columns), p.default_h]),
            "pixel_aspect" => return num(p.default_pixels.map_or(1.0, |x| x.ratio() as f32)),
            "sample_rate" => return json!(p.default_sample_rate.to_string()),
            "start_timecode" => return json!("00:00:00:00"),
            "scaling" => return json!(pn_model::schemas::FIT.get(p.default_scaling as usize).unwrap_or(&"fit")),
            "note" => return json!(p.notes),
            // what the project says
            "output" => return json!(pc::find_space(&p.color.output).map_or(p.color.output.as_str(), |s| s.id)),
            "peak_nits" => return num(p.color.peak_nits),
            "loudness_lufs" => return num(super::audio::project_target(p).0 as f32),
            "true_peak" => return num(super::audio::project_target(p).1 as f32),
            _ => {}
        }
    }
    if let Some(m) = if let Target::Media(i) = t { p.media.get(i) } else { None } {
        if TAKE.contains(&d.id) {
            return json!(file_field(m, d.id));
        }
        if d.id == "start_timecode" {
            return json!(decode::file_timecode(m));
        }
    }
    if let Target::Project = t {
        let c = ColorSettings::for_new();
        match d.id {
            "rate" => return json!(FrameRate::default().to_string()),
            "working" => return json!(c.working),
            "output" => return json!(pc::find_space(&c.output).map_or("", |s| s.id)),
            _ => {}
        }
    }
    if d.ty == ParamType::Str { json!("") } else { value_json(d, &d.def) }
}
/// The most channels that a sound of an item has.
pub fn widest(m: &MediaItem) -> u32 {
    m.info.audio.iter().map(|a| a.channels).max().unwrap_or(0)
}
/// The order of the channels of a source (`Clip::channel_order`) as a text says it.
pub fn order(text: &str, channels: u32, name: &str) -> Result<Vec<u8>> {
    // every place that was written has to be one of the sound's
    let places = text.split([' ', ',', '，', '、', '/']).filter(|w| !w.is_empty()).count();
    let v = channel_order(text).with_context(|| format!("channel_order: '{text}' is no order of channels: write the number of the channel that stands at every place, \"2 1\", and \"-\" for none"))?;
    let most = channels.min(MOST_CHANNELS as u32) as usize;
    ensure!(channels == 0 || places <= most && v.iter().all(|n| *n as usize <= most), "channel_order: the sound of '{name}' has {channels} channel{}, and '{text}' names others", if channels == 1 { "" } else { "s" });
    Ok(v)
}
/// A field of the take as the slate or the file has it, whatever people wrote.
pub fn file_field(m: &MediaItem, id: &str) -> String {
    if m.fields.contains_key(id) { MediaItem { fields: Default::default(), ..m.clone() }.field(id).to_string() } else { m.field(id).to_string() }
}
/// Writes a field of the take; "", or what the file says anyway, takes it out again.
pub fn set_field(m: &mut MediaItem, id: &str, text: &str) {
    let text = text.trim();
    if text.is_empty() || text == file_field(m, id) { m.fields.remove(id) } else { m.fields.insert(id.into(), text.into()) };
}
/// Components that are null are what they were.
fn stays(cur: &Value, v: Value) -> Value {
    match v {
        Value::Array(a) if a.iter().any(Value::is_null) => {
            let c = cur.as_array().cloned().unwrap_or_default();
            Value::Array(a.into_iter().enumerate().map(|(i, x)| if x.is_null() { c.get(i).cloned().unwrap_or(json!(0)) } else { x }).collect())
        }
        v => v,
    }
}
/// Another kind of transition: what the new kind does not know is of no use.
fn becomes(t: &mut Transition, s: &ParamSchema) {
    (t.kind, t.comp) = (s.id.into(), 0);
    let gone: Vec<String> = t.params.iter().filter(|v| s.find(&v.id).is_none()).map(|v| v.id.to_string()).collect();
    gone.iter().for_each(|g| t.params.reset(g));
}
/// Sets one own property. Relative changes: {"add": x}, {"mul": x}; null = default.
pub fn set(app: &App, p: &mut Project, sid: Id, t: &Target, d: &'static ParamDef, v: &Value, at: Option<Time>) -> Result<()> {
    let seq = p.seq(sid).cloned();
    let why = || match d.group {
        "stabilization" => format!("'{}': the clip is not stabilised yet; stabilize(op=analyze) first", d.id),
        "chapter" => format!("'{}': the marker is no chapter; chapter=true makes it one", d.id),
        _ => format!("'{}' does not apply here", d.id),
    };
    let cur = get(p, seq.as_deref(), t, d.id).with_context(why)?;
    if d.id == "size" && matches!(t, Target::Project | Target::Timeline(_)) && !v.is_null() && !v.is_object() && !v.as_array().is_some_and(|a| a.len() == 2) {
        bail!("{}", super::project::no_size(v))
    }
    // a generator's kind is the object itself, no value of it: going back to the defaults leaves it what it is (G-31)
    if v.is_null() && d.id == "generator" && matches!(t, Target::Clip(_)) {
        return Ok(());
    }
    let v = match v {
        Value::Null => default_of(p, t, d),
        Value::Object(o) if o.contains_key("add") || o.contains_key("mul") => {
            ensure!(d.ty != ParamType::Str, "{} is a text", d.id);
            let mut x = parse_value(d, &cur)?;
            ensure!(!matches!(d.ty, ParamType::Choice | ParamType::Bool), "{}: {v}: it is a {}, not a number", d.id, if d.ty == ParamType::Bool { "switch" } else { "choice" });
            let many = |v: &Value, rest: f32| -> Result<Vec<f32>> {
                let one = |v: &Value| if v.is_null() { Ok(rest) } else { v.as_f64().map(|v| v as f32).with_context(|| format!("{}: expected a number, not {v}", d.id)) };
                match v {
                    Value::Array(a) if a.len() <= d.ty.comps() => a.iter().map(one).collect(),
                    Value::Array(a) => bail!("{}: expected up to {} numbers, not {}", d.id, d.ty.comps(), a.len()),
                    v => Ok(vec![one(v)?; d.ty.comps()]),
                }
            };
            if let Some(a) = o.get("add") {
                x.iter_mut().zip(many(a, 0.0)?).for_each(|(x, a)| *x += a)
            }
            if let Some(a) = o.get("mul") {
                x.iter_mut().zip(many(a, 1.0)?).for_each(|(x, a)| *x *= a)
            }
            crate::value::note(table(t).context("no table")?, d, &x);
            x.iter_mut().for_each(|x| *x = x.clamp(d.min, d.max));
            value_json(d, &x)
        }
        v => {
            // what was not named stays
            let v = crate::value::vector(table(t).context("no table")?, d, v)?;
            stays(&cur, v)
        }
    };
    let v = if let Target::Media(_) = t { decode::degrees(d.id, &v) } else { v };
    // a plug-in is no choice of the table, and chosen as those are
    let of_others = |k: &&str| k.starts_with(pn_model::plug::PLUG) || k.starts_with(pn_model::plugins::OFX);
    if let (Some(k), "type" | "generator", ParamType::Choice) = (v.as_str().filter(of_others), d.id, d.ty) {
        let key = if k.starts_with(pn_model::plug::PLUG) {
            super::plug::found(k)?
        } else {
            super::openfx::prepare(k, if d.id == "type" { pn_model::plug::Kind::Transition } else { pn_model::plug::Kind::Generator })?;
            k.to_string()
        };
        match t {
            Target::Clip(id) => {
                ensure!(schemas::generator(&key).is_some(), "plug-in {key} is no generator");
                p.clip_mut(sid, *id)?.generator = key
            }
            Target::Transition(c, head) => {
                let sc = schemas::transition(&key).with_context(|| format!("plug-in {key} is no transition"))?;
                let clip = seq.as_deref().and_then(|s| s.clip(*c)).with_context(|| format!("no clip:{c}"))?;
                let mut x = if *head { clip.head.clone() } else { clip.tail.clone() }.context("no transition on that edge")?;
                becomes(&mut x, sc);
                ed::set_transition(p, sid, *c, *head, Some(x))?;
            }
            _ => bail!("{}: {key} is nothing that can stand there", d.id),
        }
        return Ok(());
    }
    let text = || v.as_str().with_context(|| format!("{}: expected a text", d.id));
    // numbers, switches and choices are checked against the table
    crate::value::named(d, &v)?;
    crate::value::note_read(d, &v);
    let x = if d.ty == ParamType::Str { [0.0; 4] } else { parse_value(d, &v)? };
    if d.ty != ParamType::Str && d.ty != ParamType::Choice {
        for c in &x[..d.ty.comps()] {
            ensure!(c.is_finite() && *c >= d.min && *c <= d.max, "{} must be between {} and {}{}, not {c}", d.id, d.min, d.max, if d.unit.is_empty() { String::new() } else { format!(" {}", d.unit) });
        }
    }
    ensure!(d.ty != ParamType::Int || x[0].fract() == 0.0, "{} must be a whole number from {} to {}, not {}", d.id, d.min, d.max, x[0]);
    if d.ty == ParamType::Choice {
        let known = x[0] >= 0.0 && x[0].fract() == 0.0 && (x[0] as usize) < d.choices.len();
        ensure!(known, "{} must be one of {}, not {v}", d.id, d.choices.join(", "));
    }
    // the number that was written, not the nearest one of 32 bits: 0.01 is the slowest speed and 0.00999999978 is too slow
    let (b, n) = (x[0] > 0.5, x[0].to_string().parse::<f64>().unwrap_or(x[0] as f64));
    let label = || -> Result<LabelColor> { serde_json::from_value(json!(LABELS.get(x[0] as usize).unwrap_or(&"none"))).context("unknown label") };
    match t {
        Target::Clip(id) => {
            let id = *id;
            let seq = seq.context("no timeline")?;
            let c = seq.clip(id).with_context(|| format!("no clip:{id}"))?;
            let (heard, rate) = (seq.find(id).is_some_and(|x| x.0.kind == TrackKind::Audio), seq.sample_rate);
            match d.id {
                "enabled" => return ed::set_enabled(p, sid, &[id], b),
                "speed" | "reverse" => {
                    let (s, r) = if d.id == "speed" { (n, c.reverse) } else { (c.speed.abs(), b) };
                    return ed::set_speed(p, sid, id, s, r, true, false, true);
                }
                "freeze" if b => return ed::set_freeze(p, sid, id, at.filter(|t| c.contains(*t)).unwrap_or(c.start + c.dur / 2)),
                "freeze" => return ed::set_speed(p, sid, id, c.speed.abs(), c.reverse, false, true, false),
                "preserve_pitch" => {
                    let all: Vec<Id> = seq.tracks().flat_map(|t| t.clips.iter()).filter(|x| x.id == id || c.link != 0 && x.link == c.link).map(|x| x.id).collect();
                    for i in all {
                        p.clip_mut(sid, i)?.preserve_pitch = b
                    }
                    return Ok(());
                }
                "angle" => {
                    let n = p.seq(c.sequence).map_or(0, |s| s.video.len());
                    ensure!((x[0] as usize) < n, "the multicam clip has {n} angles");
                    p.clip_mut(sid, id)?.angle = x[0] as u32;
                    // (a part that shows another one is no part of the clips beside it: their transitions reach no further than it)
                    ed::settle_sequence(p, sid);
                    return Ok(());
                }
                _ => {}
            }
            let r = seq.rate;
            // the channels of the sound that it plays
            let channels = p.seq(sid).and_then(|s| s.clip(id)).and_then(|c| p.media.get(&c.media)?.info.audio.get(c.stream as usize).map(|a| a.channels)).unwrap_or(0);
            let read_as = if d.id == "color_space" { input(text()?, &["auto"])? } else { String::new() };
            if matches!(d.id, "color_space" | "range" | "alpha") {
                if let Some(m) = seq.clip(id).and_then(|c| p.media.get(&c.media)) {
                    crate::applies::check_media(m, d.id)?;
                    ensure!(d.id != "alpha" || x[0] == 0.0 || super::decode::get(m, "alpha").is_some(), "clip:{id} has no alpha: the pictures of media:{} {} have no alpha channel", m.id, m.name)
                }
            }
            // the medium as the clip reads it, and how it is developed itself
            let read = if decode::is_raw(d.id) { seq.clip(id).and_then(|c| Some((MediaItem::clone(&*p.read_by(c)?), p.media.get(&c.media)?.decode.raw))) } else { None };
            let c = p.clip_mut(sid, id)?;
            match d.id {
                "name" => {
                    // (one that has none can stay so)
                    ensure!(!text()?.trim().is_empty() || c.name.is_empty(), "a clip needs a name");
                    c.name = text()?.into()
                }
                "label" => c.label = label()?,
                "note" => c.note = text()?.into(),
                "role" => c.role = pn_model::roles::parse(text()?)?,
                "keys_go" => c.keys_go = serde_json::from_value(json!(KEYS_GO[x[0] as usize]))?,
                "retime" => c.retime = serde_json::from_value(json!(RETIME[x[0] as usize]))?,
                "flow_range" => c.flow.range = serde_json::from_value(json!(FLOW_RANGE[x[0] as usize]))?,
                "flow_quality" => c.flow.quality = serde_json::from_value(json!(FLOW_QUALITY[x[0] as usize]))?,
                k if k.starts_with("stab_") => {
                    let s = c.stabilization.as_mut().with_context(|| format!("clip:{id} is not stabilised yet; stabilize(op=analyze) first"))?;
                    let v = (x[0] as f64 * 1e4).round() / 1e4;
                    match k {
                        "stab_mode" => {
                            let i = (x[0] as usize).min(STABILIZE.len() - 1);
                            s.model = [StabModel::Translation, StabModel::Similarity, StabModel::Perspective, StabModel::Gyro, StabModel::Perforations][i];
                            // (recorded turns and holes of film are measurements of their own)
                            let own = |m: StabModel| matches!(m, StabModel::Gyro | StabModel::Perforations).then_some(m);
                            ensure!(
                                own(s.model) == own(s.measured),
                                "clip:{id} was measured {}; stabilize(op=analyze, mode={}) measures it",
                                match s.measured {
                                    StabModel::Gyro => "as its camera recorded it",
                                    StabModel::Perforations => "by the holes of its film",
                                    _ => "in its picture",
                                },
                                STABILIZE[i]
                            );
                            ensure!(
                                s.model != StabModel::Perspective || s.measured == StabModel::Perspective,
                                "clip:{id} was measured without perspective; stabilize(op=analyze, mode=perspective) measures it"
                            )
                        }
                        "stab_smooth" => s.smooth = if v > 0.0 { v.max(0.02) } else { 0.0 },
                        "stab_lock" => s.lock = b,
                        "stab_max_zoom" => s.max_zoom = v,
                        _ => s.adaptive = b,
                    }
                }
                "channel_mode" => c.channel_mode = x[0] as u8,
                "channel_order" => c.channel_order = order(text()?, channels, &c.name)?,
                id if decode::is_raw(id) => {
                    ensure!(!heard, "{} is of pictures: clip:{} is sound", d.id, c.id);
                    let (mut m, of) = read.clone().context("it has no medium")?;
                    decode::set(&mut m, id, x, "")?;
                    // what is the medium's anyway is not the clip's own
                    c.input.raw = (m.decode.raw != of).then_some(m.decode.raw);
                }
                "color_space" | "range" | "alpha" => {
                    ensure!(c.kind == ClipKind::Media && !heard, "{} says how a recorded picture is read: clip:{id} has none", d.id);
                    match d.id {
                        "range" => c.input.full = [None, Some(false), Some(true)][x[0] as usize],
                        "alpha" => c.input.alpha = super::decode::alpha(x[0]),
                        _ => c.input.space = read_as.clone(),
                    }
                }
                "generator" => c.generator = GENERATORS[x[0] as usize].into(),
                "fade_in" | "fade_out" => {
                    // sound fades to the sample, pictures by frames
                    let t = if heard { ed::on_sample(rate, Time::from_secs(n)) } else { r.snap(Time::from_secs(n)) };
                    ensure!(t.0 >= 0 && t <= c.dur, "{} must be between 0 and the clip length ({:.3}s)", d.id, c.dur.secs());
                    let (other, name) = if d.id == "fade_in" { (c.fade_out, "fade_out") } else { (c.fade_in, "fade_in") };
                    if t > c.dur - other {
                        let f = |t: Time| if r.snap(t) == t { format!("{} frames", r.to_frame_round(t)) } else { format!("{:.4} s", t.secs()) };
                        bail!("{} of {} and {name} of {} do not fit into clip:{id} '{}', which has {}: {} can have {} at most; set both in one call to change both", d.id, f(t), f(other), c.name, f(c.dur), d.id, f(c.dur - other))
                    }
                    if d.id == "fade_in" { c.set_fade_in(t) } else { c.set_fade_out(t) }
                }
                id => bail!("'{id}' cannot be set"),
            }
        }
        Target::Media(id) => {
            let m = p.media_mut(*id)?;
            match d.id {
                "name" => {
                    ensure!(!text()?.trim().is_empty() || m.name.is_empty(), "a media item needs a name");
                    m.name = text()?.into()
                }
                "label" => m.label = label()?,
                "rating" => m.rating = x[0].round() as i8,
                "keywords" => m.keywords = text()?.split([',', '，', '、']).map(str::trim).filter(|s| !s.is_empty()).map(Into::into).collect(),
                "note" => m.notes = text()?.into(),
                "color_space" => {
                    let was = m.color_space().to_string();
                    m.color_space_override = input(text()?, &["auto"])?;
                    super::closed::settle(p, &[(*id, was)], None);
                }
                "range" => m.range_override = [None, Some(false), Some(true)][x[0] as usize],
                "exposure" => m.exposure = x[0],
                "channel_mode" => m.channel_mode = x[0] as u8,
                "channel_order" => m.channel_order = order(text()?, widest(m), &m.name)?,
                "proxy" => m.proxy_path = if text()?.is_empty() { String::new() } else { abs_path(text()?).to_string_lossy().into_owned() },
                "path" => bail!("a file is replaced with media_relink"),
                "growing" => set_growing(m, x[0] > 0.5),
                id if TAKE.contains(&id) => set_field(m, id, text()?),
                id if decode::is(id) => {
                    let before = m.clone();
                    decode::set(m, id, x, if d.ty == ParamType::Str { text()? } else { "" })?;
                    if m.decode.turn != before.decode.turn {
                        super::photo::turned::went(p, &[std::sync::Arc::new(before)])?;
                    }
                }
                _ => set_pipeline(&mut m.pipeline, d.id, &v, x[0])?,
            }
        }
        Target::Project => match d.id {
            "name" => {
                ensure!(!text()?.trim().is_empty(), "a project needs a name");
                p.name = text()?.into()
            }
            "rate" => (p.default_rate, p.default_chosen) = (rate(text()?)?, true),
            "size" => super::project::set_default_frame(p, Some((crate::value::even("size.w", x[0] as u32), crate::value::even("size.h", x[1] as u32))), None)?,
            "pixel_aspect" => super::project::set_default_frame(p, None, Some(pn_model::pixels::fraction(x[0] as f64)?))?,
            "sample_rate" => p.default_sample_rate = SAMPLE[x[0] as usize].parse()?,
            "scaling" => p.default_scaling = x[0] as u8,
            "note" => p.notes = text()?.into(),
            "working" => p.color.working = space(text()?, &[])?,
            "output" => super::color::set_output(&mut p.color, space(text()?, &[])?, false),
            "drt" => {
                let to = DRT[x[0] as usize];
                ensure!(to != "ocio" || !p.color.ocio_view.is_empty(), "drt ocio needs a view of a configuration: color_manage(op=ocio, config, display, view)");
                p.color.drt = to.into()
            }
            "peak_nits" => p.color.peak_nits = x[0],
            "drt_contrast" => p.color.contrast = x[0],
            "viewer_lut" => p.color.viewer_lut = super::color::lut_id(text()?)?,
            "feed_lut" => p.color.feed_lut = super::color::lut_id(text()?)?,
            "scopes_lut" => p.color.scopes_lut = super::color::lut_id(text()?)?,
            "output_lut" => p.color.output_lut = super::color::lut_id(text()?)?,
            "paper_white" => p.color.paper_white = x[0],
            "sdr_to_hdr" => p.color.sdr_to_hdr = to_store(SDR_TO_HDR, x[0]),
            "hdr_to_sdr" => p.color.hdr_to_sdr = to_store(HDR_TO_SDR, x[0]),
            "gamut_limit" => p.color.gamut_limit = to_store(GAMUT_LIMIT, x[0]),
            "white" => p.color.white = to_store(WHITE, x[0]),
            "gamut_compress" => p.color.gamut_compress = x[0] > 0.5,
            "broadcast_safe" => p.color.broadcast_safe = to_store(LEGAL, x[0]),
            "broadcast_show" => p.color.broadcast_show = x[0] > 0.5,
            id if decode::is_raw(id) => decode::set_of_project(p, id, x[0])?,
            "lut_dirs" => p.lut_dirs = text()?.lines().map(str::trim).filter(|s| !s.is_empty()).map(|s| abs_path(s).to_string_lossy().into_owned()).collect(),
            "mode" if x[0] < 0.5 => bail!("the project has nothing to inherit from; use managed, lut or bypass"),
            _ => set_pipeline(&mut p.color.defaults, d.id, &v, x[0])?,
        },
        Target::Timeline(id) if matches!(d.id, "size" | "pixel_aspect") => {
            let s = p.seq(*id).context("no such timeline")?;
            let (size, aspect) = match d.id {
                "size" => ((crate::value::even("size.w", x[0] as u32), crate::value::even("size.h", x[1] as u32)), s.pixel_aspect()),
                _ => (s.stored(), pn_model::pixels::fraction(x[0] as f64)?),
            };
            pn_model::edit::set_frame(p, *id, size, aspect)?;
            p.seq_mut(*id)?.auto = false
        }
        Target::Timeline(id) if d.id == "target" => {
            let t = text()?.to_string();
            super::trims::known(p, &t)?;
            p.seq_mut(*id)?.target = t
        }
        // what is the project's anyway is not the timeline's own
        Target::Timeline(id) if matches!(d.id, "output" | "peak_nits" | "loudness_lufs" | "true_peak") => {
            let of = p.seq(*id).context("no such timeline")?.clone();
            let aim = super::audio::project_target(p);
            let (mut c, base) = (p.color_own(&of).into_owned(), (p.color.output.clone(), p.color.peak_nits));
            // (a space has several names)
            let same = |a: &str, b: &str| pc::find_space(a).map_or(a, |d| d.id) == pc::find_space(b).map_or(b, |d| d.id);
            let s = match d.id {
                "output" => {
                    let to = space(text()?, &[""])?;
                    if to.is_empty() || same(&to, &base.0) {
                        c = p.color.clone();
                    } else {
                        super::color::set_output(&mut c, to, false);
                    }
                    let s = p.seq_mut(of.id)?;
                    s.output = if same(&c.output, &base.0) { String::new() } else { c.output.clone() };
                    s.peak_nits = (c.peak_nits != base.1).then_some(c.peak_nits);
                    s
                }
                _ => p.seq_mut(*id)?,
            };
            match d.id {
                "peak_nits" => s.peak_nits = (x[0] != base.1).then_some(x[0]),
                "loudness_lufs" => s.loudness = (x[0] as f64 != aim.0).then_some(x[0]),
                "true_peak" => s.true_peak = (x[0] as f64 != aim.1).then_some(x[0]),
                _ => {}
            }
        }
        Target::Timeline(id) if d.id == "mode" => {
            let on = x[0] as usize == 1;
            pn_model::edit::gapless::set_gapless(p, *id, on)?;
            if let Some(s) = p.seq(*id).filter(|_| on) {
                let held: Vec<String> = s.video.iter().skip(1).chain(&s.audio).filter(|t| t.locked && !t.clips.is_empty()).map(|t| s.track_label(t.id)).collect();
                if !held.is_empty() {
                    crate::value::warn(format!("locked tracks are left as they are: {}; what lies there is connected when they are unlocked", held.join(", ")))
                }
            }
        }
        Target::Timeline(id) => {
            let s = p.seq_mut(*id)?;
            match d.id {
                "scaling" => s.scaling = x[0] as u8,
                "note" => s.notes = text()?.into(),
                "name" => {
                    ensure!(!text()?.trim().is_empty(), "a timeline needs a name");
                    s.name = text()?.into()
                }
                "rate" => {
                    let r = rate(text()?)?;
                    s.auto = false;
                    s.drop_frame &= r.is_ntsc() && r.nominal() % 30 == 0;
                    super::project::retime(s, r)
                }
                "start_timecode" => {
                    let (f, drop) = crate::reasons::start_timecode(text()?, s.rate)?;
                    s.start_tc = s.rate.from_frame(f);
                    s.drop_frame |= drop && s.rate.is_ntsc() && s.rate.nominal() % 30 == 0
                }
                "drop_frame" => {
                    ensure!(!b || s.rate.is_ntsc() && s.rate.nominal() % 30 == 0, "drop frame needs 29.97 or 59.94 frames per second, this timeline has {}", s.rate);
                    s.drop_frame = b
                }
                "enabled" => s.off = !b,
                "decompose" => s.decompose = b,
                "sphere" => {
                    ensure!(!b || s.vr180 || (s.width as f64 / s.height.max(1) as f64 - 2.0).abs() < 0.02, "a 360 picture is twice as wide as high: set the size of '{}' first ({}x{} is not)", s.name, s.width, s.height);
                    s.sphere = b;
                    s.vr180 &= b
                }
                "vr180" => {
                    ensure!(!b || s.width == s.height, "a picture of VR180 is as wide as high: set the size of '{}' first ({}x{} is not)", s.name, s.width, s.height);
                    (s.vr180, s.sphere) = (b, b || s.sphere && (s.width as f64 / s.height.max(1) as f64 - 2.0).abs() < 0.02)
                }
                "stereo" => s.stereo = b,
                "album" => s.album = b,
                "position_lock" => s.position_lock = b,
                "ripple_markers" => s.markers_stay = !b,
                _ => s.sample_rate = SAMPLE[x[0] as usize].parse()?,
            }
        }
        Target::Track(id) if matches!(d.id, "format" | "output" | "group" | "automation") => {
            let choice = d.choices.get(x[0] as usize).copied();
            super::mixer::set_feed(p, sid, *id, d.id, choice.map_or_else(text, Ok)?)?
        }
        Target::Bus(_) | Target::Vca(_) => {
            let choice = d.choices.get(x[0] as usize).copied().unwrap_or("");
            let words = if d.ty == ParamType::Str { text()? } else { choice };
            let color = if d.id == "label" { label()? } else { LabelColor::None };
            super::mixer::set(p, sid, t, d.id, words, b, color)?
        }
        Target::Track(id) => {
            if d.id == "locked" {
                return super::edit::lock_track(p, sid, *id, b);
            }
            let t = p.track_mut(sid, *id)?;
            match d.id {
                "name" => t.name = text()?.into(),
                "enabled" => t.muted = !b,
                "label" => t.label = label()?,
                "solo" => t.solo = b,
                "position_lock" => t.position_lock = b,
                "sync_lock" => t.sync_lock = b,
                "target" => t.target = b,
                "auto_select" => t.auto_select = b,
                _ => t.height = x[0],
            }
        }
        Target::Marker(id) => {
            let seq = seq.context("no timeline")?;
            let x = ed::marker(&seq, *id).with_context(|| format!("no marker:{id}"))?;
            let mut m = Marker { t: x.t, ..x.marker.clone() };
            match d.id {
                "name" => m.name = text()?.into(),
                "label" => m.color = label()?,
                "note" => m.note = text()?.into(),
                "time" => m.t = seq.rate.snap(Time::from_secs(n)),
                "keywords" => m.keywords = ed::keywords_of(text()?.split([',', '，'])),
                "enabled" => m.off = !b,
                "chapter" => m.chapter = b.then(|| m.chapter.take().unwrap_or_default()),
                "title" | "thumbnail" => {
                    let t = m.t;
                    let c = m.chapter.as_mut().with_context(why)?;
                    if d.id == "title" {
                        c.title = text()?.trim().into()
                    } else {
                        c.thumb = seq.rate.snap(Time::from_secs(n)).min(seq.duration().max(t)) - t
                    }
                }
                "draw_color" | "draw_width" => {
                    ensure!(!m.shapes.is_empty(), "nothing is drawn on this marker: marker(op=annotate)");
                    let c = text().map(|t| t.trim().to_lowercase());
                    for x in &mut m.shapes {
                        if d.id == "draw_width" { x.width = n as f32 } else { x.color = c.as_ref().map_err(|e| anyhow!("{e:#}"))?.clone() }
                    }
                    if let Some(e) = m.shapes.iter().find_map(Drawing::problem) {
                        bail!("{e}")
                    }
                }
                _ => m.dur = seq.rate.snap(Time::from_secs(n)),
            }
            ed::update_marker(p, sid, m)?
        }
        Target::Bin(id) => {
            let b = p.bins.iter_mut().find(|b| b.id == *id).with_context(|| format!("no bin:{id}"))?;
            match d.id {
                "name" => b.name = text()?.into(),
                "enabled" => {
                    ensure!(!b.trash, "the Trash is always left out of searches");
                    b.off = x[0] < 0.5
                }
                _ => b.label = label()?,
            }
        }
        Target::Still(id) => p.stills.iter_mut().find(|s| s.id == *id).with_context(|| format!("no still:{id}"))?.name = text()?.into(),
        Target::Transition(c, head) => {
            let seq = seq.context("no timeline")?;
            let clip = seq.clip(*c).with_context(|| format!("no clip:{c}"))?;
            let mut t = if *head { clip.head.clone() } else { clip.tail.clone() }.context("no transition on that edge")?;
            match d.id {
                "type" => {
                    becomes(&mut t, schemas::transition(TRANSITIONS[x[0] as usize]).context("transition")?)
                }
                "duration" => t.dur = seq.rate.snap(Time::from_secs(n)).max(seq.rate.frame_dur()),
                "enabled" => t.off = !b,
                _ => t.align = x[0],
            }
            // (the window shows how long it became)
            for note in ed::set_transition(p, sid, *c, *head, Some(t))? {
                if pn_model::actor() != "person" {
                    crate::value::warn(format!("transition:{c}.{}: {note}", if *head { "head" } else { "tail" }))
                }
            }
        }
        Target::Fx(id) => super::params::with_fx(p, sid, *id, |l, i| l[i].enabled = b)?,
        Target::Node(c, n) => {
            let lut = if d.id == "lut" { super::color::lut_id(text()?)? } else { String::new() };
            let mark = if d.id == "label_color" { label()? } else { LabelColor::None };
            ed::mutate_graph(p, sid, *c, *n, |g| {
                let id = if *n == 0 { g.nodes.first().context("no node")?.id } else { *n };
                if d.id == "enabled" {
                    ensure!(g.set_enabled(id, b), "{}", crate::there::no_node(g, id));
                    return Ok(());
                }
                let w = crate::there::node(g, id)?;
                match d.id {
                    "label" => w.label = text()?.into(),
                    "label_color" => w.color = mark,
                    "lut" => w.lut = lut.clone(),
                    _ => w.lut_mix = x[0],
                }
                Ok(())
            })?
        }
        Target::Comp(c) => super::comp_own::set(p, *c, None, d.id, &v)?,
        Target::CompNode(c, n) => super::comp_own::set(p, *c, Some(*n), d.id, &v)?,
        Target::Window(w) => {
            let seq = p.seq(sid).context("no timeline")?.clone();
            let (owner, node) = super::color::find_window(p, &seq, *w)?;
            ed::mutate_graph(p, sid, owner, node, |g| {
                let w = g.nodes.iter_mut().flat_map(|n| n.windows.iter_mut()).find(|x| x.id == *w).context("no such window")?;
                match d.id {
                    "name" => w.name = text()?.into(),
                    "enabled" => w.disabled = !b,
                    "invert" => w.invert = b,
                    _ => w.op = serde_json::from_value(json!(OPERATION[x[0] as usize]))?,
                }
                Ok(())
            })?
        }
        Target::Title(_) | Target::Generator(_) | Target::Trim(..) | Target::Master | Target::Job(_) | Target::Send(_) | Target::Group(_) => bail!("'{}' cannot be set here", d.id),
    }
    let _ = app;
    Ok(())
}
fn rate(s: &str) -> Result<FrameRate> {
    crate::reasons::frame_rate(s, "rate")
}
/// `output` of the project together with a peak in the same call.
pub(super) fn set_output_with_peak(p: &mut Project, v: &Value) -> Result<()> {
    let id = space(v.as_str().context("output: expected a text")?, &[])?;
    super::color::set_output(&mut p.color, id, true);
    Ok(())
}
fn space(s: &str, none: &[&str]) -> Result<String> {
    if s.is_empty() && !none.is_empty() || none.contains(&s) {
        return Ok(String::new());
    }
    Ok(crate::reasons::space(s)?.id.into())
}
/// What a picture is read as: also a curve without a published formula.
fn input(s: &str, none: &[&str]) -> Result<String> {
    if s.is_empty() && !none.is_empty() || none.contains(&s) {
        return Ok(String::new());
    }
    Ok(crate::reasons::input_space(s)?.id.into())
}
fn set_pipeline(c: &mut ColorPipeline, id: &str, v: &Value, x: f32) -> Result<()> {
    let text = || v.as_str().with_context(|| format!("{id}: expected a text"));
    match id {
        "mode" => {
            c.mode = serde_json::from_value(json!(MODE[x as usize]))?;
        }
        "lut" => {
            c.lut = super::color::lut_id(text()?)?;
            // choosing a LUT means using it, taking it away means not using one
            if !c.lut.is_empty() { c.mode = PipelineMode::Lut } else if c.mode == PipelineMode::Lut { c.mode = PipelineMode::Managed }
        }
        "lut_input" => c.lut_input = if text()? == "native" { "native".into() } else { space(text()?, &["auto"])? },
        "lut_output" => c.lut_output = space(text()?, &["auto"])?,
        "lut_mix" => c.lut_mix = x,
        "look" => c.look = super::color::lut_id(text()?)?,
        "look_mix" => c.look_mix = x,
        _ => bail!("unknown setting '{id}'"),
    }
    ensure!(c.mode != PipelineMode::Lut || !c.lut.is_empty(), "choose a LUT first");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tables_match_the_model() {
        assert!(schemas::GENERATORS.iter().map(|g| g.id).eq(GENERATORS.iter().copied()));
        assert!(schemas::TRANSITIONS.iter().map(|g| g.id).eq(TRANSITIONS.iter().copied()));
        for l in LABELS {
            assert_eq!(label(serde_json::from_value(json!(l)).unwrap()), json!(l));
        }
        for (m, r) in MODE.iter().zip([PipelineMode::Inherit, PipelineMode::Managed, PipelineMode::Lut, PipelineMode::Bypass]) {
            assert_eq!(serde_json::to_value(r).unwrap(), json!(m));
        }
    }
}
