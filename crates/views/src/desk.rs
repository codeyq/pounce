//! The Inspector at its wide size: the desk of the Color page (4.7 CO5, CO6). Primary bay at the left, one or two secondary bays at the
//! right; every control is the parameter component, so what it does, shows and undoes is what it does everywhere.
use crate::objects::Obj;
use crate::params::Params;
use crate::session::Session;
use pick::{Mode, Taker};
use pn_base::perf;
use pn_gpu::Tex;
use pn_model::NodeType;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
pub use primary::component;
use primary::Tab;
use serde_json::json;
use std::cell::RefCell;

pub mod curves;
pub mod detail;
pub mod header;
pub mod pick;
pub mod primary;
pub mod qualifier;
pub mod sizing;
pub mod source;
pub mod target;
pub mod tracker;
pub mod warp;
pub mod windows;
pub mod zones;

pub const STRINGS: &[Entry] = &[
    ("desk.wheels", "Wheels", "色轮"),
    ("desk.log", "Log", "对数"),
    ("desk.hdr", "Zones", "分区"),
    ("desk.bars", "Bars", "色条"),
    ("desk.mixer", "RGB mixer", "RGB 混合器"),
    ("desk.curves", "Curves", "曲线"),
    ("desk.curve", "Curve", "曲线"),
    ("desk.hue", "Hue", "色相"),
    ("desk.qualifier", "Qualifier", "限定器"),
    ("desk.windows", "Windows", "窗口"),
    ("desk.tracker", "Tracker", "跟踪"),
    ("desk.detail", "Detail", "细节"),
    ("desk.slice", "Slice", "色彩切片"),
    ("desk.key", "Key", "键"),
    ("desk.sizing", "Sizing", "尺寸"),
    ("desk.warp", "Warper", "色彩扭曲"),
    ("warp.held", "Held back to {n} %: further it would fold", "已限制为 {n} %：再多会折叠"),
    ("warp.plane", "Colours", "颜色平面"),
    ("warp.hue_sat", "Hue and saturation", "色相与饱和度"),
    ("warp.chroma_luma", "Chroma and lightness", "色度与亮度"),
    ("warp.pin", "Pin", "固定"),
    ("warp.remove", "Remove point", "移除点"),
    ("warp.reset", "Reset warp", "重置扭曲"),
    ("warp.choose", "Choose a point on the plane", "请在平面上选一个点"),
    ("sizing.place", "Place", "位置"),
    ("sizing.input", "Input", "输入"),
    ("sizing.edit", "Edit", "剪辑"),
    ("sizing.node", "Node", "节点"),
    ("sizing.output", "Output", "输出"),
    ("sizing.reference", "Reference", "参考"),
    ("sizing.preset", "Preset", "预设"),
    ("sizing.choose", "Choose a preset", "选择预设"),
    ("sizing.reset", "Reset sizing", "重置尺寸"),
    ("sizing.keep", "Keep as preset", "存为预设"),
    ("sizing.nothing", "Nothing is sized here", "此处没有尺寸调整"),
    ("sizing.no_picture", "An adjustment clip has no picture of its own", "调整片段没有自己的画面"),
    ("sizing.no_reference", "Choose a still as the reference of the comparison", "请先选一张静帧作为对比参考"),
    ("desk.secondary", "Secondary", "二级"),
    ("desk.zones", "Zones", "分区"),
    ("desk.ranges", "Range", "范围"),
    ("desk.next_zones", "Other zones", "其余分区"),
    ("desk.zone_map", "Zone map", "分区图"),
    ("desk.falloff", "Falloff", "衰减"),
    ("desk.current", "Chosen", "选定"),
    ("desk.following", "Following", "跟随"),
    ("desk.n_clips", "{n} clips", "{n} 个片段"),
    ("desk.selected_n", "{n} selected", "已选 {n}"),
    ("desk.under_playhead", "Under the playhead", "播放头下"),
    ("desk.off_screen", "Not on screen", "不在画面中"),
    ("desk.go_to_it", "Go to it", "转到"),
    ("desk.disabled", "Disabled", "停用"),
    ("desk.no_grade", "The selection has no grade", "所选对象没有调色"),
    ("desk.no_video", "No video clip under the playhead", "播放头下没有视频片段"),
    ("desk.deselect", "Deselect", "取消选择"),
    ("desk.track_locked", "Track {track} is locked", "轨道 {track} 已锁定"),
    ("desk.no_wheels", "{kind} nodes have no wheels", "{kind}节点没有色轮"),
    ("desk.no_tool", "{kind} nodes have none of these tools", "{kind}节点没有这些工具"),
    ("desk.together", "Together", "联动"),
    ("desk.together_tip", "Edit red, green and blue as one curve", "红、绿、蓝作为一条曲线编辑"),
    ("desk.intensity", "Intensity", "强度"),
    ("desk.soft_clip", "Soft clip", "柔切"),
    ("desk.low", "Low", "低"),
    ("desk.high", "High", "高"),
    ("desk.reset_curve", "Reset curve", "重置曲线"),
    ("desk.hue_type", "Curve", "曲线"),
    ("desk.add_point", "Add a point", "添加点"),
    ("curve.hue_hue", "Hue-hue", "色相-色相"),
    ("curve.hue_sat", "Hue-sat", "色相-饱和"),
    ("curve.hue_lum", "Hue-lum", "色相-亮度"),
    ("curve.lum_sat", "Lum-sat", "亮度-饱和"),
    ("curve.sat_sat", "Sat-sat", "饱和-饱和"),
    ("curve.sat_lum", "Sat-lum", "饱和-亮度"),
    ("desk.pick", "Pick colour", "取色"),
    ("desk.pick_add", "Add colours", "添加颜色"),
    ("desk.pick_sub", "Remove colours", "移除颜色"),
    ("desk.q_hue", "Hue", "色相"),
    ("desk.q_sat", "Sat", "饱和"),
    ("desk.q_lum", "Luma", "亮度"),
    ("desk.q_r", "Red", "红"),
    ("desk.q_g", "Green", "绿"),
    ("desk.q_b", "Blue", "蓝"),
    ("desk.q_denoise", "Denoise", "降噪"),
    ("desk.q_black", "Clean black", "净黑"),
    ("desk.q_white", "Clean white", "净白"),
    ("desk.q_blur", "Blur", "模糊"),
    ("desk.q_clip_low", "Clip black", "黑裁切"),
    ("desk.q_clip_high", "Clip white", "白裁切"),
    ("desk.no_windows", "No windows", "没有窗口"),
    ("desk.outline", "Outline", "轮廓"),
    ("desk.unknown_window", "Window of a later version", "新版本的窗口"),
    ("desk.choose_window", "Choose a window", "选择一个窗口"),
    ("desk.remove", "Remove", "移除"),
    ("desk.invert", "Invert", "反转"),
    ("desk.operation", "Operation", "运算"),
    ("desk.op_add", "Add", "添加"),
    ("desk.op_subtract", "Subtract", "减去"),
    ("desk.op_intersect", "Intersect", "相交"),
    ("desk.name", "Name", "名称"),
    ("desk.softness", "Softness", "柔化"),
    ("desk.soft_in", "inside", "向内"),
    ("desk.soft_out", "outside", "向外"),
    ("desk.side_l", "left", "左"),
    ("desk.side_r", "right", "右"),
    ("desk.side_t", "top", "上"),
    ("desk.side_b", "bottom", "下"),
    ("desk.link_soft", "All sides together", "各侧一起"),
    ("desk.no_window_subject", "Choose a window to track", "选择要跟踪的窗口"),
    ("desk.track_found", "{n} frames · confidence {c} % · {e} px", "{n} 帧 · 可信度 {c} % · {e} px"),
    ("desk.not_tracked", "Not tracked yet", "尚未跟踪"),
    ("track.timeline", "A window of the timeline's grade has no footage of its own: track a window of a clip", "时间线调色的窗口没有自己的画面:请跟踪片段上的窗口"),
    ("track.group", "A window of a group's grade belongs to several clips: track a window of one clip", "分组调色的窗口属于多个片段:请跟踪单个片段上的窗口"),
    ("track.compound", "What moves in a compound clip is in its own timeline: open it and track there", "复合片段的运动在它自己的时间线里:打开它,在里面跟踪"),
    ("track.multicam", "What moves in a multicam clip is in its angles: open it and track there", "多机位片段的运动在各机位里:打开它,在里面跟踪"),
    ("track.adjustment", "An adjustment clip has no picture of its own: track a window of the clip below", "调整片段没有自己的画面:请跟踪下方片段上的窗口"),
    ("track.generated", "Titles and generators have no footage to follow", "标题和生成器没有可跟踪的画面"),
    ("track.offline", "The media is offline: relink it first", "媒体离线:请先重新链接"),
    ("track.still", "A still picture does not move", "静止图片没有运动"),
    ("desk.region", "Region", "区域"),
    ("desk.planar", "Planar", "平面"),
    ("desk.point", "Point", "点"),
    ("desk.track_mode", "Tracking", "跟踪方式"),
    ("desk.track_pos", "Position", "位移"),
    ("desk.track_scale", "Scale", "缩放"),
    ("desk.track_rot", "Rotation", "旋转"),
    ("desk.track_persp", "Perspective", "透视"),
    ("desk.scale", "Scale", "缩放"),
    ("desk.rotation", "Rotation", "旋转"),
    ("desk.whole_clip", "Whole clip", "整段"),
    ("desk.this_frame", "This frame", "当前帧"),
    ("desk.track_range", "Range", "范围"),
    ("desk.of_outlines", "Outlines have a mask to refine: a shape has its softness", "只有轮廓有可修整的遮罩，形状请用柔化"),
    ("desk.track_drag", "A drag in the viewer moves", "在监视器中拖动改变"),
    ("desk.drag_shape", "Window", "窗口本身"),
    ("desk.drag_frame", "Track, this frame", "当前帧的跟踪"),
    ("track.click_feature", "Click a feature to leave it out, or a place to add one · Esc ends", "点按特征点将其排除，点按其他位置添加 · Esc 结束"),
    ("track.features_n", "Features: {n}", "特征点：{n}"),
    ("track.features_left", "Features: {n} · left out: {m}", "特征点：{n} · 已排除：{m}"),
    ("track.point_mode", "Points are followed one by one: region and planar have features", "点跟踪逐点跟随：区域和平面方式才有特征点"),
    ("desk.sharpness", "Sharpness", "锐度"),
    ("desk.noise", "Noise reduction", "降噪"),
    ("desk.no_key", "No key", "没有键"),
    ("desk.picture_coming", "The picture is being prepared", "正在准备画面"),
    ("grade.one_version", "There is only one version", "只有一个版本"),
    ("grade.space_kept", "Colour space in the library: {name}", "色彩空间已存入资料库：{name}"),
    ("grade.no_other_space", "The library has no other definition of the project's colour spaces", "资料库中没有与项目色彩空间不同的定义"),
    ("grade.no_ocio", "The project has no OpenColorIO configuration", "项目没有 OpenColorIO 配置"),
    ("grade.spaces_kept", "The library has every colour space of the project", "项目的色彩空间都已在资料库中"),
    ("grade.space_refused", "{file} is no colour space: {why}", "{file} 不是可用的色彩空间：{why}"),
    ("grade.sheet_part", "{path}: {n} of {all} clips; a PDF has more pages", "{path}：{all} 个片段中的 {n} 个；PDF 可容纳更多页"),
    ("grade.is_shared", "The version in use is shared already", "所用版本已是共享版本"),
    ("grade.not_shared", "No shared version is in use", "未使用共享版本"),
    ("grade.no_recording", "It is of no recording that other clips could be of", "没有可供其他片段共用的素材"),
    ("grade.choose_nodes", "Choose a node", "请选择节点"),
    ("grade.node_shared", "The node is shared already: choose more clips to put it into", "节点已是共享节点：请再选择要放入的片段"),
    ("grade.node_own", "The node is not shared", "此节点不是共享节点"),
    ("grade.node_of_clip", "Nodes of clips are shared", "只有片段的节点可以共享"),
    ("grade.choose_two", "Choose two nodes of one graph", "请选择同一图中的两个节点"),
    ("grade.nothing_set", "Nothing is set in the node", "节点中没有任何设置"),
    ("grade.no_outline", "Choose a polygon or a curve", "请选择多边形或曲线窗口"),
    ("grade.no_shape", "Choose a circle, rectangle or polygon", "请选择圆形、矩形或多边形窗口"),
    ("grade.no_log", "The clip is not recorded in log", "片段不是以对数记录的"),
    ("grade.one_row", "Black and white, and nodes without wheels, have no rows to swap", "黑白状态以及没有色轮的节点没有可交换的行"),
    ("grade.no_grade", "The clip has no grade yet", "片段还没有调色"),
    ("grade.no_compound", "Choose a compound node", "请选择复合节点"),
    ("grade.graphs_full", "A grade has at most 8 graphs: the first one and 7 layers", "一个调色最多有 8 个节点图：第一个和 7 个节点层"),
    ("grade.no_prev", "There is no clip before it", "前面没有片段"),
    ("grade.no_reference", "Choose a still of this timeline as the reference", "先选本时间线的一张静帧作参考"),
    ("grade.no_group", "It is in no group", "不在任何分组中"),
    ("grade.no_followers", "Choose the clips that should follow as well, or put this clip into a group", "请同时选择要跟随的片段，或把此片段加入分组"),
    ("grade.rippled", "Clips that follow: {n}", "{n} 个片段已跟随"),
    ("grade.ripple_skipped", "Clips that follow: {n}. Without that node or window: {m}", "{n} 个片段已跟随，{m} 个没有对应的节点或窗口"),
    ("grade.ripple_limit", "Clips that follow: {n}. Of them up to a limit: {m}", "{n} 个片段已跟随，其中 {m} 个到达上下限"),
    ("grade.no_windows_here", "Only correctors and effects have windows", "只有校正节点和特效节点有窗口"),
    ("grade.takes_no_color", "Colours are picked on the Colour page", "在调色页取色"),
    ("grade.tracking", "A window is being tracked", "正在跟踪窗口"),
    ("grade.not_tracking", "Nothing is being tracked", "没有正在进行的跟踪"),
    ("grade.no_stills", "There are no stills", "没有静帧"),
    ("grade.no_favourite", "Nothing is kept under this number", "该数字下没有收藏"),
    ("grade.stored", "Grade of {clip} is favourite {n}", "{clip} 的调色已存为收藏 {n}"),
    ("grade.not_a_look", "It is not a look", "不是风格"),
    ("grade.saved_to", "Saved {path}", "已存储 {path}"),
    ("grade.chart_done", "Colour chart matched · ΔE {d}", "色卡已匹配 · ΔE {d}"),
    ("grade.look_saved", "Look saved: {name}", "已存为风格：{name}"),
    ("grade.grabbed", "Still · {name}", "静帧 · {name}"),
    ("grade.show_still", "Show", "显示"),
    ("grade.copied", "Copied: {name}", "已拷贝：{name}"),
    ("grade.copied_none", "The copied clip has no grade", "拷贝的片段没有调色"),
    ("grade.follows", "{name} only follows the playhead · press it first", "{name} 只跟随播放头 · 先点按它"),
    ("grade.apply", "Apply {look} · {name}", "套用 {look} · {name}"),
    ("grade.nothing", "Nothing to correct", "无需校正"),
    ("grade.click_white", "Click what is white · ⇧ only takes its colour out · Esc cancels", "点按应为白色的地方 · ⇧ 只去除颜色 · Esc 取消"),
    ("grade.click_grey", "Click what is grey · Esc cancels", "点按应为灰色的地方 · Esc 取消"),
    ("grade.click_black", "Click what is black · ⇧ only takes its colour out · Esc cancels", "点按应为黑色的地方 · ⇧ 只去除颜色 · Esc 取消"),
    ("grade.points", "Printer points: {n}", "配光点：{n}"),
    ("grade.pick_corrector", "Only a corrector has wheels and a balance", "只有校正节点有色轮和白平衡"),
    ("grade.pick_far", "as far as the controls reach", "已到控件的极限"),
    ("grade.neutral", "neutral surfaces {n} %", "中性面 {n} %"),
    ("grade.low_key", "dark on purpose", "保持暗调"),
    ("grade.no_place", "It is at the end of the chain", "已在链路尽头"),
    // short forms (9.3)
    ("strip.shadows", "Shadows", "阴影恢复"),
    ("strip.highlights", "Highlights", "高光恢复"),
    ("strip.temp", "Temperature", "色温"),
    ("strip.color_boost", "Colour boost", "色彩增强"),
    ("short.exposure", "Exp", "曝光"),
    ("short.contrast", "Contr", "对比"),
    ("short.mid_detail", "Detail", "细节"),
    ("short.temp", "Temp", "色温"),
    ("short.saturation", "Sat", "饱和"),
    ("short.color_boost", "Boost", "增强"),
    ("short.lum_mix", "Lum", "亮混"),
    ("short.shadows", "Shad", "恢复暗"),
    ("short.highlights", "High", "恢复亮"),
    ("short.hue", "Hue", "色相"),
    ("short.tint", "Tint", "色调"),
    ("short.pivot", "Pivot", "轴心"),
];
/// A caption whose text comes from the string table, for controls with local choices.
pub fn cap(key: &'static str) -> Caption<'static> {
    Caption::keyed(key, tr(key).text)
}
/// Name of a parameter in a strip: what it is, without what the strip says already.
pub fn middle(id: &str) -> Option<&'static str> {
    Some(
        match id {
            "shadows" => tr("strip.shadows"),
            "highlights" => tr("strip.highlights"),
            "temp" => tr("strip.temp"),
            "color_boost" => tr("strip.color_boost"),
            _ => return None,
        }
        .text,
    )
}
/// Short name of a parameter where its place is narrow.
pub fn short(id: &str) -> Option<&'static str> {
    Some(
        match id {
            "exposure" => tr("short.exposure"),
            "contrast" => tr("short.contrast"),
            "mid_detail" => tr("short.mid_detail"),
            "temp" => tr("short.temp"),
            "saturation" => tr("short.saturation"),
            "color_boost" => tr("short.color_boost"),
            "lum_mix" => tr("short.lum_mix"),
            "shadows" => tr("short.shadows"),
            "highlights" => tr("short.highlights"),
            "hue" => tr("short.hue"),
            "tint" => tr("short.tint"),
            "pivot" => tr("short.pivot"),
            _ => return None,
        }
        .text,
    )
}
/// One parameter of the node in a given look.
pub fn show(ui: &mut Ui, p: &mut Params, r: Rect, id: &str, look: ParamLook, name: Option<&str>) {
    show_acts(ui, p, id, name, |ui, d, v| ui.param_at(r, d, v, look));
}
/// One parameter of the node drawn by any editor.
pub fn show_acts(ui: &mut Ui, p: &mut Params, id: &str, name: Option<&str>, f: impl FnOnce(&mut Ui, &ParamDesc, &ParamVal) -> Vec<ParamAct>) {
    let Some(i) = p.index(id) else { return };
    let acts = {
        let mut d = p.desc(i);
        if let Some(n) = name {
            d.name = n;
        }
        f(ui, &d, &p.value(i))
    };
    for a in acts {
        p.act(i, a);
    }
}
/// Largest rectangle with the shape of a picture inside `r`.
pub fn fit_picture(r: Rect, t: &Tex) -> Rect {
    let (w, h) = (t.width().max(1) as f32, t.height().max(1) as f32);
    let k = (r.w / w).min(r.h / h);
    r.centered(w * k, h * k)
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Second {
    Curves,
    Hue,
    Qualifier,
    Windows,
    Tracker,
    Detail,
    Key,
    Looks,
    Sizing,
    Warp,
    Slice,
}
/// How many tabs there are (`Desk::try_tab`).
pub(crate) const TRIES: usize = 16;
/// So many tabs are in the left bay; those of the right one are counted on.
pub(crate) const LEFT: usize = primary::TABS.len();
pub(crate) fn tab_key(n: usize) -> &'static str {
    match n.checked_sub(LEFT) {
        None => ["wheels", "log", "hdr", "bars", "mixer"][n],
        Some(k) => SECOND[k.min(SECOND.len() - 1)].key(),
    }
}
/// What it is called.
pub(crate) fn tab_title(n: usize) -> &'static str {
    match tab_key(n) {
        "looks" => tr("browser.looks").text,
        k => STRINGS.iter().find(|e| e.0.strip_prefix("desk.") == Some(k)).map_or("", |e| tr(e.0).text),
    }
}
pub(crate) fn tab_named(key: &str) -> Option<usize> {
    (0..LEFT + SECOND.len()).find(|n| tab_key(*n) == key)
}
/// The tab that has the control of a parameter of a node. None: it stands beside all of them.
pub(crate) fn tab_for(id: &str) -> Option<usize> {
    let group = pn_model::schemas::node().def(id)?.group;
    primary::TABS.iter().position(|t| t.shows(group)).or_else(|| SECOND.iter().position(|s| s.shows(group) || s.key() == group).map(|k| LEFT + k))
}
pub const SECOND: [Second; 11] = [Second::Curves, Second::Hue, Second::Qualifier, Second::Windows, Second::Tracker, Second::Detail, Second::Key, Second::Looks, Second::Sizing, Second::Warp, Second::Slice];
impl Second {
    fn key(self) -> &'static str {
        ["curves", "hue", "qualifier", "windows", "tracker", "detail", "key", "looks", "sizing", "warp", "slice"][self as usize]
    }
    fn needs_input(self) -> bool {
        matches!(self, Second::Curves | Second::Hue | Second::Qualifier)
    }
    fn shows(self, group: &str) -> bool {
        match self {
            Second::Curves => matches!(group, "softclip" | "curves"),
            Second::Qualifier => group == "qualifier",
            Second::Detail => group == "detail" || group == "nr",
            Second::Key => group == "key",
            Second::Warp => group == "warp",
            Second::Slice => group == "slice",
            _ => false,
        }
    }
}
/// What the desk can do with the target.
enum State {
    Ready(Vec<Obj>),
    /// Another kind of node: its own parameters.
    Other(Vec<Obj>, NodeType),
    Empty(&'static str),
}
pub struct Desk {
    tab: usize,
    bays: [usize; 2],
    page: usize,
    /// Which sizing is shown.
    place: usize,
    warp: warp::State,
    loaded: bool,
    curves: curves::State,
    windows: windows::State,
    key: detail::KeyView,
    input: source::Input,
    hold: Hold,
    looks: crate::browser::looks::Looks,
    previews: crate::browser::previews::Previews,
    waits: Option<Waits>,
}
/// A colour that was picked before the picture that it is picked from was there (a short press right after the button, a key): it is taken when that comes.
struct Waits {
    nodes: Vec<Obj>,
    taker: Taker,
    swept: Vec<Vec2>,
    mode: Mode,
    /// The press is over.
    let_go: bool,
    since: std::time::Instant,
}
impl Default for Desk {
    fn default() -> Self {
        Desk {
            tab: 0,
            bays: [0, 2],
            page: 0,
            place: 3,
            warp: Default::default(),
            loaded: false,
            curves: Default::default(),
            windows: Default::default(),
            key: Default::default(),
            input: Default::default(),
            hold: Default::default(),
            looks: Default::default(),
            previews: Default::default(),
            waits: None,
        }
    }
}
/// What was shown, and what a gesture on the desk is about. A press acts on the node that was shown when it was pressed, and goes on with it until
/// it is let go; a number that is being typed belongs to the node it was opened in.
#[derive(Default)]
struct Hold {
    /// Nodes and chosen windows drawn in the last pass, and the frame it was in.
    drawn: (u64, Vec<Obj>, Vec<Obj>),
    /// Nodes and windows on screen: those of the last pass of the frame before.
    shown: (Vec<Obj>, Vec<Obj>),
    /// Pressed on the desk, and not let go before this pass.
    pressed: bool,
    /// A text was being typed in the last pass (what is typed is taken over in the pass after it ended).
    typing: bool,
    /// Pressed somewhere else: what is typed is taken over in this pass or the next, then the desk lets go.
    leaving: Option<u8>,
}
impl Hold {
    fn update(&mut self, ui: &Ui, s: &mut Session, area: Rect) {
        if self.drawn.0 != ui.frame_no() {
            self.shown = (std::mem::take(&mut self.drawn.1), std::mem::take(&mut self.drawn.2));
        }
        let text = ui.editing_text();
        let here = area.contains(ui.input.mouse) || ui.any_popup();
        let begins = match ui.input.pressed {
            Some(_) if here => {
                (self.pressed, self.leaving) = (true, None);
                true
            }
            Some(_) => {
                self.leaving = Some(2);
                false
            }
            None => s.pick.phase == Some(EditPhase::Begin) || text && !self.typing && ui.subject().starts_with("node:"),
        };
        if s.is_pinned() {
            let on = match &mut self.leaving {
                Some(0) => false,
                Some(n) => {
                    *n -= 1;
                    true
                }
                None => self.pressed || text || self.typing || s.pick.phase.is_some(),
            };
            if on {
                s.keep_pin()
            } else {
                s.unpin()
            }
        } else if begins {
            let there: Vec<Obj> = self.shown.0.iter().map(|o| s.settle(o.clone())).filter(|o| s.holds(o)).collect();
            let now = s.target_nodes();
            let of = if there.is_empty() { now.clone() } else { there };
            let windows: Vec<Obj> = self.shown.1.iter().filter(|o| s.has_window(o)).cloned().collect();
            let other = of.first() != now.first();
            if let (Some(w), true) = (windows.first().cloned(), other || windows != chosen_windows(s)) {
                // another one was chosen meanwhile, but not seen: this one is worked on
                s.set_sub(w);
            } else if let (Some(o), true) = (of.first().cloned(), other) {
                s.set_sub(o);
            }
            s.pin(of, windows);
        }
        if !s.is_pinned() {
            self.leaving = None;
        }
        // the pass in which it is let go ends the gesture, and still belongs to it
        self.pressed &= ui.input.down.iter().any(|d| *d);
        self.typing = text;
        self.drawn = (ui.frame_no(), s.target_nodes(), chosen_windows(s));
    }
}
fn chosen_windows(s: &Session) -> Vec<Obj> {
    s.target_node().map(|(k, n)| s.window_subjects(k, n)).unwrap_or_default()
}
impl Desk {
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        let _p = perf::scope("ui.desk");
        self.load(ui);
        let cell = (0.105 * ui.size().x).round().clamp(140.0, 212.0);
        let want = 4.0 * cell + 16.0;
        let co5 = want.min(area.w - 421.0).max(544.0f32.min(area.w * 0.58)).floor();
        let mut r = area;
        let left = r.cut_l(co5);
        let t = ui.theme;
        ui.draw.rect(r.cut_l(dim::GUTTER), t.line_gap);
        let bays: Vec<Rect> = if r.w >= 1000.0 {
            let a = r.cut_l(((r.w - 1.0) / 2.0).floor());
            ui.draw.rect(r.cut_l(dim::GUTTER), t.line_gap);
            vec![a, r]
        } else {
            vec![r]
        };
        if !ui.drain::<crate::gallery::ShowStills>().is_empty() {
            self.bays[0] = Second::Looks as usize;
            self.looks.show_stills(ui);
        }
        if s.pick.open_qualifier {
            s.pick.open_qualifier = false;
            self.bays[0] = Second::Qualifier as usize;
        }
        self.hold.update(ui, s, area);
        let state = state(s);
        let locked = locked(s);
        let tools: Vec<Second> = bays.iter().enumerate().map(|(i, _)| SECOND[self.bays[i].min(SECOND.len() - 1)]).collect();
        let tab = primary::TABS[self.tab.min(4)];
        self.choose_taker(ui, s, &tools);
        let nodes = match &state {
            State::Ready(n) | State::Other(n, _) => n.clone(),
            State::Empty(_) => vec![],
        };
        let mut params = match &state {
            State::Ready(n) => {
                let keep = |d: &pn_model::params::ParamDef| d.group == "primary" || tab.shows(d.group) || d.id == "offset" && tab == Tab::Log || tools.iter().any(|b| b.shows(d.group));
                Params::of(s, n, false, keep).map(|p| p.locked(locked.clone()))
            }
            State::Other(n, _) => Params::of(s, n, false, |_| true).map(|p| p.locked(locked.clone())),
            State::Empty(_) => None,
        };
        let aim = s.pick.aim;
        let picking = s.pick.active(ui) || s.pick.phase.is_some() || self.waits.is_some();
        let input = if matches!(state, State::Ready(_)) && (tools.iter().any(|b| b.needs_input()) || picking || tab == Tab::Hdr) { self.input.get(ui, s) } else { None };
        // ---------------------------------------------------------------- primary bay
        let names: Vec<Choice> = [("wheels", "desk.wheels", "wheels"), ("log", "desk.log", "wheels_log"), ("hdr", "desk.hdr", "wheels_hdr"), ("bars", "desk.bars", "primaries_bars"), ("mixer", "desk.mixer", "rgb_mixer")]
            .iter()
            .map(|(k, n, i)| Choice::new(k, tr(n).text).icon(i))
            .collect();
        let tabs_w: f32 = names.iter().map(|c| (ui.draw.text.width(c.text, T11.weight(500)) + 24.0).ceil().max(44.0)).sum();
        let info = header::Info::of(ui, s, locked.clone());
        let page_w = if tab == Tab::Hdr { 98.0 } else { 0.0 };
        let zones_id = ui.id_of("zones");
        let zones_at = std::cell::Cell::new(None);
        let room = (left.w - tabs_w - page_w - 14.0).max(140.0);
        let info_w = info.width(ui).min(room);
        let acts = RefCell::new(vec![]);
        let (mut tab_i, mut page) = (self.tab, self.page);
        let flip = std::cell::Cell::new(false);
        ui.place_begin(left);
        Panel::new("inspector", tr("panel.inspector"))
            .tabs(&names, &mut tab_i)
            .tools(|ui| {
                let r = ui.alloc(info_w, dim::HEADER);
                info.show(ui, r, &acts);
                if tab == Tab::Hdr {
                    let r = ui.alloc(page_w, dim::HEADER);
                    let mut b = r.inset2(0.0, 3.0);
                    let map = b.cut_l(22.0);
                    let open = ui.popup_open(zones_id);
                    let o = IconButton::new("curves", Caption::keyed("zones", tr("desk.zone_map").text)).on(open).at(map).show(ui);
                    zones_at.set(Some((o.rect, o.id, o.clicked)));
                    let next = b.cut_r(22.0);
                    let txt = b.cut_r(28.0);
                    let prev = b.cut_r(22.0);
                    let (one, two) = (page == 0, page == 1);
                    if IconButton::new("chevron_right", Caption::keyed("next", tr("desk.next_zones").text)).unavailable(two.then(|| tr("ui.no_more_keys").text).filter(|_| false)).at(next).show(ui).clicked && !two {
                        flip.set(true);
                    }
                    if IconButton::new("chevron_left", Caption::keyed("prev", tr("desk.next_zones").text)).at(prev).show(ui).clicked && !one {
                        flip.set(true);
                    }
                    ui.draw.text_in(txt, if one { "1/2" } else { "2/2" }, N10, ui.theme.text_3, Align::Center);
                }
            })
            .show(ui, left, |ui| {
                let body = ui.avail();
                match (&state, &mut params) {
                    (State::Ready(_), Some(p)) => primary::body(ui, p, tab, page, aim, body),
                    (State::Other(_, k), Some(_)) => {
                        let text = trf("desk.no_wheels", &[("kind", kind_name(*k))]);
                        note(ui, body, kind_icon(*k), &text);
                    }
                    (State::Empty(k), _) => empty(ui, body, k),
                    _ => {}
                }
            });
        ui.place_end();
        if flip.get() {
            page = 1 - page;
        }
        (self.tab, self.page) = (tab_i, page);
        if let Some((_, owner, true)) = zones_at.get() {
            ui.toggle_popup(zones_id, owner);
        }
        if let (Some((at, ..)), Some(p)) = (zones_at.get(), &mut params) {
            let o = PopupOpts::new(at, zones::SIZE.x).side(Side::Above).align(1.0).height(zones::SIZE.y);
            ui.popup(zones_id, &o, |ui| {
                let r = ui.avail();
                zones::map(ui, p, r, input.as_deref())
            });
        }
        // ---------------------------------------------------------------- secondary bays
        for (i, r) in bays.iter().enumerate() {
            let names: Vec<Choice> = [
                ("curves", "desk.curves", "curves"),
                ("hue", "desk.hue", "hue_curve"),
                ("qualifier", "desk.qualifier", "qualifier"),
                ("windows", "desk.windows", "window_circle"),
                ("tracker", "desk.tracker", "tracker"),
                ("detail", "desk.detail", "denoise"),
                ("key", "desk.key", "matte"),
                ("looks", "browser.looks", "lut"),
                ("sizing", "desk.sizing", "crop"),
                ("warp", "desk.warp", "hue_curve"),
                ("slice", "desk.slice", "wheel"),
            ]
            .iter()
            .map(|(k, n, i)| Choice { sub: pn_ui::i18n::widest(n, |w| ui.draw.text.width(w, T11.weight(500))), ..Choice::new(k, tr(n).text).icon(i) })
            .collect();
            let mut b = self.bays[i];
            let tool = tools[i];
            ui.place_begin(*r);
            Panel::new(if i == 0 { "secondary" } else { "secondary2" }, tr("desk.secondary")).tabs(&names, &mut b).show(ui, *r, |ui| {
                let body = ui.avail();
                match (&state, &mut params) {
                    // stills, saved grades and LUTs, whatever the target is
                    _ if tool == Second::Looks => ui.scope("looks", |ui| {
                        let area = ui.area();
                        self.looks.ui(ui, s, &mut self.previews, area)
                    }),
                    // clips, nodes, the timeline, stills: each says itself when there is none
                    _ if tool == Second::Sizing => ui.scope("sizing", |ui| sizing::body(ui, s, &mut self.place, &nodes, body)),
                    (State::Ready(_), Some(p)) => {
                        let reason = locked.clone();
                        ui.unavailable(reason.as_deref().filter(|_| matches!(tool, Second::Curves | Second::Hue | Second::Windows | Second::Tracker | Second::Warp)), |ui| {
                            ui.scope(tool.key(), |ui| match tool {
                                Second::Curves => curves::body(ui, s, &mut self.curves, p, input.as_deref(), &nodes, body),
                                Second::Hue => curves::hue_body(ui, s, &mut self.curves, input.as_deref(), &nodes, body),
                                Second::Qualifier => qualifier::body(ui, s, p, input.as_deref(), body),
                                Second::Windows => windows::body(ui, s, &mut self.windows, &nodes, body),
                                Second::Tracker => tracker::body(ui, s, body),
                                Second::Detail => detail::detail(ui, p, body),
                                Second::Key => detail::key(ui, s, &mut self.key, p, &nodes, body),
                                Second::Warp => warp::body(ui, s, &mut self.warp, p, &nodes, body),
                                Second::Slice => detail::slice(ui, p, body),
                                Second::Looks | Second::Sizing => {}
                            })
                        });
                    }
                    (State::Other(_, k), Some(p)) if i == 0 => {
                        let title = kind_name(*k);
                        ScrollArea::vertical("node").show(ui, body, |ui| {
                            let _ = title;
                            PropertyGrid::new("params").show(ui, p);
                        });
                    }
                    (State::Other(_, k), _) => {
                        let text = trf("desk.no_tool", &[("kind", kind_name(*k))]);
                        note(ui, body, kind_icon(*k), &text);
                    }
                    // (the primary bay says it)
                    _ => {}
                }
            });
            ui.place_end();
            self.bays[i] = b;
        }
        self.save(ui);
        // ---------------------------------------------------------------- what was done
        let phase = self.in_time(ui, s, params.is_some(), input.is_some(), &nodes);
        if let (Some(phase), true, Taker::Warp) = (phase, params.is_some(), s.pick.taker) {
            warp::take(ui, s, &mut self.warp, &nodes, phase)
        } else if let (Some(phase), true, Some(n)) = (phase, params.is_some(), &input) {
            match s.pick.taker {
                Taker::Qualifier => qualifier::take(ui, s, &nodes, phase),
                Taker::Curve => curves::take(ui, s, &mut self.curves, n, &nodes, phase),
                Taker::Hue => curves::take_hue(ui, s, &mut self.curves, n, &nodes, phase),
                Taker::Warp | Taker::Point | Taker::None => {}
            }
        } else if self.waits.is_some() || phase == Some(EditPhase::Begin) {
            ui.set_hint(tr("desk.picture_coming").text);
        }
        if let Some(p) = params {
            p.apply(ui, s);
        }
        for a in acts.into_inner() {
            match a {
                header::Act::Show(o) => match o {
                    Obj::Clip(_) | Obj::Timeline(_) => s.sub.clear(),
                    o if o.kind().is_part() => s.set_sub(o),
                    _ => {}
                },
                header::Act::Take(o) => crate::verbs::suggest::take(s, ui, o),
                header::Act::GoTo => {
                    if let Some(c) = s.target_clip() {
                        s.push_back();
                        s.place_playhead(c.start, false);
                    }
                }
                header::Act::EnableNode => {
                    let addrs: Vec<String> = nodes.iter().filter(|o| matches!(o, Obj::Node(..))).map(|o| s.addr(o)).collect();
                    let label = switch_word(false, &nodes.first().map(|o| s.name(o)).unwrap_or_default());
                    s.run(ui, "param_set", json!({"targets": addrs, "values": {"enabled": true}, "label": label}));
                }
            }
        }
    }
    /// The phase of a pick as the tools get it: one that began before the node's picture was there waits for it, and is handed on as if it had been made then.
    fn in_time(&mut self, ui: &mut Ui, s: &mut Session, ready: bool, there: bool, nodes: &[Obj]) -> Option<EditPhase> {
        let now = s.pick.phase;
        if now == Some(EditPhase::Begin) {
            let sees = matches!(s.pick.taker, Taker::Qualifier | Taker::Curve | Taker::Hue);
            self.waits = (ready && !there && sees).then(|| Waits { nodes: nodes.to_vec(), taker: s.pick.taker, swept: vec![], mode: s.pick.mode, let_go: false, since: std::time::Instant::now() });
        }
        let Some(w) = &mut self.waits else { return now };
        if !w.let_go {
            (w.swept, w.mode) = (s.pick.swept.clone(), s.pick.mode)
        }
        w.let_go |= now == Some(EditPhase::End);
        // (another node, a picture that does not come, or the person does not want it any more)
        let no = now == Some(EditPhase::Cancel) || !ready || w.nodes != nodes || w.since.elapsed().as_secs() >= 10 || w.let_go && ui.input.take(Mods::NONE, Key::Escape);
        if no {
            self.waits = None;
            return None;
        }
        if !there {
            return None;
        }
        (s.pick.swept, s.pick.mode, s.pick.taker) = (w.swept.clone(), w.mode, w.taker);
        // (a press that is over is one step at once; one that is still held goes on from here as every pick)
        let phase = if w.let_go { EditPhase::Once } else { EditPhase::Begin };
        self.waits = None;
        ui.repaint();
        Some(phase)
    }
    /// Who takes a colour picked in the viewer: the subject decides, else the bay that can.
    fn choose_taker(&mut self, ui: &Ui, s: &mut Session, tools: &[Second]) {
        if s.pick.phase.is_some_and(|p| p != EditPhase::Begin) {
            return;
        }
        let of = |t: Second| match t {
            Second::Qualifier => Taker::Qualifier,
            Second::Curves => Taker::Curve,
            Second::Hue => Taker::Hue,
            Second::Warp => Taker::Warp,
            _ => Taker::None,
        };
        let can: Vec<Taker> = tools.iter().map(|t| of(*t)).filter(|t| *t != Taker::None).collect();
        let sub = ui.subject();
        let tail = sub.rsplit('.').next().unwrap_or("").split('[').next().unwrap_or("");
        let wish = if tail.starts_with("qual_") {
            Taker::Qualifier
        } else if sub.contains(".curves.") {
            if curves::HUE.iter().any(|h| h.1 == tail) { Taker::Hue } else { Taker::Curve }
        } else if s.pick.armed.is_some() {
            s.pick.taker
        } else {
            Taker::None
        };
        s.pick.taker = if can.contains(&wish) { wish } else { can.first().copied().unwrap_or(Taker::None) };
    }
    /// Button that arms the eyedropper.
    pub(crate) fn pick_button(ui: &mut Ui, s: &mut Session, r: Rect) {
        let on = s.pick.active(ui);
        let reason = ui.cmds.reason("pick.color").map(str::to_string);
        if Button::new(tr("desk.pick")).icon("eyedropper").small().on(on).unavailable(reason.as_deref()).at(r).show(ui).clicked {
            s.pick.armed = if s.pick.armed.is_some() { None } else { Some(Mode::Replace) };
        }
    }
    fn load(&mut self, ui: &Ui) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        if let Some(v) = ui.persist.floats("desk/tabs") {
            let g = |i: usize, d: usize, n: usize| v.get(i).map_or(d, |x| *x as usize).min(n);
            (self.tab, self.bays) = (g(0, 0, 4), [g(1, 0, SECOND.len() - 1), g(2, 2, SECOND.len() - 1)]);
            self.place = g(3, 3, 4);
        }
    }
    fn save(&self, ui: &mut Ui) {
        let v = [self.tab as f32, self.bays[0] as f32, self.bays[1] as f32, self.place as f32];
        if ui.persist.floats("desk/tabs").as_deref() != Some(&v) {
            ui.persist.set_floats("desk/tabs", &v);
        }
    }
    /// Shows a tab; for commands and tests.
    pub fn open(&mut self, tab: Option<Tab>, second: Option<Second>) {
        self.loaded = true;
        if let Some(t) = tab {
            self.tab = t as usize;
        }
        if let Some(t) = second {
            self.bays[0] = t as usize;
        }
    }
    /// The tab in which a parameter of a node is, by the group of the parameter.
    pub(crate) fn open_for(&mut self, id: &str) {
        self.loaded = true;
        let group = pn_model::schemas::node().def(id).map_or(id, |d| d.group);
        if let Some(i) = primary::TABS.iter().position(|t| t.shows(group))
            && !primary::TABS[self.tab.min(4)].shows(group)
        {
            self.tab = i
        }
        let shows = |s: &Second| s.shows(group) || s.key() == group;
        let open = self.bays.iter().any(|b| SECOND.get(*b).is_some_and(shows));
        if let Some(i) = SECOND.iter().position(shows).filter(|_| !open) {
            self.bays[0] = i
        }
    }
    /// The curve that is edited ("r", "hue_sat").
    pub(crate) fn show_curve(&mut self, key: &str) {
        if let Some(i) = curves::TONE.iter().position(|t| t.1 == key) {
            self.curves.channel = i
        } else if let Some(i) = curves::HUE.iter().position(|h| h.1 == key) {
            self.curves.hue = i
        }
    }
    /// The tabs that are open in both bays.
    pub(crate) fn set_tabs(&mut self, (left, right): (usize, usize)) {
        self.loaded = true;
        self.try_tab(left);
        self.try_tab(right)
    }
    /// The sides of a soft mask are set each by itself.
    pub(crate) fn sides_apart(&mut self, on: bool) {
        self.windows.linked = !on
    }
    /// The n-th of all tabs of both bays.
    pub(crate) fn try_tab(&mut self, n: usize) {
        match n.checked_sub(primary::TABS.len()) {
            None => self.tab = n,
            Some(k) => self.bays[0] = k.min(SECOND.len() - 1),
        }
    }
    /// Nothing is being prepared in the background.
    pub fn idle(&self) -> bool {
        self.input.idle()
    }
}
fn state(s: &Session) -> State {
    let Some((owner, n)) = s.target_node() else {
        return State::Empty(if s.sel.is_empty() { "desk.no_video" } else { "desk.no_grade" });
    };
    if s.sel.iter().next().is_some_and(|o| !matches!(o.kind(), crate::Kind::Clip | crate::Kind::Transition | crate::Kind::Cut | crate::Kind::Lut | crate::Kind::Still | crate::Kind::Preset)) && s.sub.is_empty() {
        return State::Empty("desk.no_grade");
    }
    let clip = s.seq().is_some_and(|q| q.clip(owner).is_some());
    if clip && !s.is_video(owner) {
        return State::Empty("desk.no_grade");
    }
    let nodes = s.target_nodes();
    match s.node(owner, n).map(|n| n.kind) {
        None | Some(NodeType::Corrector) => State::Ready(nodes),
        Some(k) => State::Other(nodes, k),
    }
}
/// Why the target cannot be changed.
pub fn locked(s: &Session) -> Option<String> {
    let seq = s.seq()?;
    let (owner, _) = s.target_node()?;
    let (t, ..) = seq.find(owner)?;
    t.locked.then(|| trf("desk.track_locked", &[("track", &seq.track_label(t.id))]))
}
pub fn kind_name(k: NodeType) -> &'static str {
    match k {
        NodeType::Corrector => tr("nodes.corrector"),
        NodeType::Parallel => tr("nodes.parallel"),
        NodeType::Layer => tr("nodes.layer"),
        NodeType::Splitter => tr("nodes.splitter"),
        NodeType::Combiner => tr("nodes.combiner"),
        NodeType::Fx => tr("nodes.fx"),
        NodeType::Transform => tr("nodes.transform"),
        NodeType::Compound => tr("nodes.compound"),
    }
    .text
}
pub fn kind_icon(k: NodeType) -> &'static str {
    match k {
        NodeType::Corrector => "node",
        NodeType::Parallel => "node_parallel",
        NodeType::Layer => "node_layer",
        NodeType::Splitter | NodeType::Combiner => "node_splitter",
        NodeType::Fx => "fx",
        NodeType::Transform => "color_pipeline",
        NodeType::Compound => "compound",
    }
}
fn note(ui: &mut Ui, r: Rect, icon: &str, text: &str) {
    let t = ui.theme;
    let mut c = r.centered(r.w.min(320.0), 60.0);
    let i = c.cut_t(32.0);
    ui.draw.icon(i, icon, 32.0, t.text_4);
    c.cut_t(12.0);
    ui.draw.text_in(c.cut_t(16.0), text, T11, t.text_2, Align::Center);
}
fn empty(ui: &mut Ui, r: Rect, key: &'static str) {
    note(ui, r, "wheel", tr(key).text);
    if key == "desk.no_grade" {
        let none = Button::cmd("selection.none");
        let w = none.wide(ui).max(100.0).min(r.w);
        let b = rect(r.cx() - w * 0.5, r.cy() + 38.0, w, 22.0);
        if b.b() < r.b() {
            none.at(b).show(ui);
        }
    }
}
