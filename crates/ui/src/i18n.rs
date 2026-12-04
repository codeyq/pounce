//! String table with run-time language switching. `tr("file.save")` returns the text for the current language; tables are registered
//! once at startup by the toolkit and every page crate.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{OnceLock, RwLock};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Zh,
}
impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Zh => "zh-CN",
        }
    }
    /// "en", "en-US", "zh", "zh-CN", "zh-Hans", ...
    pub fn parse(s: &str) -> Option<Lang> {
        let s = s.to_lowercase();
        if s.starts_with("zh") {
            Some(Lang::Zh)
        } else if s.starts_with("en") {
            Some(Lang::En)
        } else {
            None
        }
    }
}
static LANG: AtomicU8 = AtomicU8::new(0);
thread_local! { static OVERRIDE: std::cell::Cell<Option<Lang>> = const { std::cell::Cell::new(None) }; }
/// Process-wide language. Returns true when it changed.
pub fn set_lang(l: Lang) -> bool {
    LANG.swap(l as u8, Ordering::Relaxed) != l as u8
}
/// Language for the calling thread only (headless tests running in parallel). None = follow the process.
pub fn set_thread_lang(l: Option<Lang>) {
    OVERRIDE.set(l)
}
pub fn lang() -> Lang {
    OVERRIDE.get().unwrap_or(if LANG.load(Ordering::Relaxed) == 1 { Lang::Zh } else { Lang::En })
}

/// (key, English, Chinese)
pub type Entry = (&'static str, &'static str, &'static str);
fn table() -> &'static RwLock<HashMap<&'static str, (&'static str, &'static str)>> {
    static T: OnceLock<RwLock<HashMap<&'static str, (&'static str, &'static str)>>> = OnceLock::new();
    T.get_or_init(|| RwLock::new(TOOLKIT.iter().map(|e| (e.0, (e.1, e.2))).collect()))
}
/// Add strings (later registrations win).
pub fn register(entries: &[Entry]) {
    let mut t = table().write().unwrap_or_else(|e| e.into_inner());
    for e in entries {
        t.insert(e.0, (e.1, e.2));
    }
}
/// A translated string that remembers its key (the key identifies widgets, so ids and automation paths never depend on the language).
#[derive(Copy, Clone, Debug)]
pub struct Tr {
    pub key: &'static str,
    pub text: &'static str,
}
impl std::ops::Deref for Tr {
    type Target = str;
    fn deref(&self) -> &str {
        self.text
    }
}
impl std::fmt::Display for Tr {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(self.text)
    }
}
impl AsRef<str> for Tr {
    fn as_ref(&self) -> &str {
        self.text
    }
}
/// Look up a key; unknown keys are shown as they are.
pub fn tr(key: &'static str) -> Tr {
    let t = table().read().unwrap_or_else(|e| e.into_inner());
    let text = match t.get(key) {
        Some((en, zh)) => {
            if lang() == Lang::Zh {
                zh
            } else {
                en
            }
        }
        None => key,
    };
    Tr { key, text }
}
/// The same in the language that is not shown.
pub fn other(key: &'static str) -> &'static str {
    let t = table().read().unwrap_or_else(|e| e.into_inner());
    t.get(key).map_or(key, |(en, zh)| if lang() == Lang::Zh { en } else { zh })
}
/// Translation with `{name}` placeholders.
pub fn trf(key: &'static str, args: &[(&str, &str)]) -> String {
    let mut s = tr(key).text.to_string();
    for (k, v) in args {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}
/// Choose between two inline strings.
pub fn pick<'a>(en: &'a str, zh: &'a str) -> &'a str {
    if lang() == Lang::Zh { zh } else { en }
}

/// Strings of the toolkit itself.
const TOOLKIT: &[Entry] = &[
    ("ui.ok", "OK", "好"),
    ("ui.cancel", "Cancel", "取消"),
    ("ui.close", "Close", "关闭"),
    ("ui.search", "Search", "搜索"),
    ("ui.no_results", "No results", "没有结果"),
    ("ui.reset", "Reset", "重置"),
    ("ui.mixed", "Mixed", "多个值"),
    ("ui.none", "None", "无"),
    ("ui.ruler", "Time ruler", "时间标尺"),
    ("ui.point", "Point", "点"),
    ("ui.add_point", "Add a point", "添加点"),
    ("ui.edge", "Edge", "边"),
    ("ui.ax_on", "on", "开"),
    ("ui.ax_selected", "selected", "已选择"),
    ("ui.ax_expanded", "expanded", "已展开"),
    ("ui.choices", "Choices", "选项"),
    ("ui.scroller", "Scroll position", "滚动位置"),
    ("ui.text_field", "Text", "文本"),
    ("ui.row_n", "Row {n}", "第 {n} 行"),
    ("ui.minimap", "Map", "缩略图"),
    ("ui.layer_mixer", "Layer mixer", "图层混合器"),
    ("ui.parallel_mixer", "Parallel mixer", "并行混合器"),
    ("ui.splitter", "Splitter", "通道拆分"),
    ("ui.corrector", "Corrector", "校正"),
    ("ui.combiner", "Combiner", "通道合并"),
    ("ui.reset_widths", "Default widths", "默认列宽"),
    ("ui.keyframes", "Keyframes", "关键帧"),
    ("ui.graph", "Graph", "曲线图"),
    ("ui.graph_height", "Graph height", "曲线图高度"),
    ("ui.stretch", "Stretch", "拉伸"),
    ("ui.position", "Position", "位置"),
    ("ui.size", "Size", "大小"),
    ("ui.rotation", "Rotation", "旋转"),
    ("ui.anchor", "Anchor", "锚点"),
    ("ui.arm", "Handle", "手柄"),
    ("ui.keep_time", "Only time", "只改时间"),
    ("ui.keep_value", "Only the value", "只改数值"),
    ("ui.curve_hint", "Drag the line to pull a point out of it · ⌥-click sets a point where the pointer is", "拖动线条拉出一个点 · ⌥ 点按在指针处设定一个点"),
    ("ui.curve_other", "press to work on this curve", "按下即编辑这条曲线"),
    ("ui.line_hint", "drag the line to pull a keyframe out of it, ⌥-click sets one", "拖动线条拉出关键帧，⌥ 点按设定关键帧"),
    ("ui.corner", "Corner", "角点"),
    ("ui.soft_in", "Softness inside", "内柔化"),
    ("ui.soft_out", "Softness outside", "外柔化"),
    ("ui.width_px", "Width", "宽度"),
    ("ui.height_px", "Height", "高度"),
    ("ui.pattern", "Pattern", "图案"),
    ("ui.search_area", "Search area", "搜索区域"),
    ("ui.node_graph", "Nodes", "节点"),
    ("ui.n_nodes", "{n} nodes", "{n} 个节点"),
    ("ui.n_points", "{n} points", "{n} 个点"),
    ("ui.ascending", "ascending", "升序"),
    ("ui.descending", "descending", "降序"),
    ("ui.wire", "Wire", "连线"),
    ("ui.wire_from", "Go to the other end and press it: both are connected", "移到另一端并按下：两端相连"),
    ("ui.source", "Source", "源"),
    ("ui.graph_output", "Output", "输出"),
    ("ui.rgb_in", "RGB input", "RGB 输入"),
    ("ui.rgb_out", "RGB output", "RGB 输出"),
    ("ui.key_in", "Key input", "键输入"),
    ("ui.key_out", "Key output", "键输出"),
    ("ui.low", "Low", "低"),
    ("ui.high", "High", "高"),
    ("ui.low_soft", "Low soft", "低柔"),
    ("ui.high_soft", "High soft", "高柔"),
    ("ui.center", "Center", "中心"),
    ("ui.width", "Width", "宽度"),
    ("ui.softness", "Softness", "柔化"),
    ("ui.radius", "Corner radius", "圆角"),
    ("ui.input", "in", "输入"),
    ("ui.output", "out", "输出"),
    ("ui.not_for_point", "Not for a point", "点没有此项"),
    ("ui.overview", "Overview", "总览"),
    ("ui.visible_range", "Visible range", "可见范围"),
    ("ui.in", "In point", "入点"),
    ("ui.out", "Out point", "出点"),
    ("ui.in_to_out", "In to out", "入出点范围"),
    ("ui.tc", "Timecode", "时间码"),
    ("ui.tc_frames", "Frames", "帧"),
    ("ui.tc_feet", "Feet+frames", "英尺+帧"),
    ("ui.tc_seconds", "Seconds", "秒"),
    ("ui.tc_clock", "Clock", "实际时间"),
    ("ui.off", "Disabled", "停用"),
    ("ui.auto", "Auto", "自动"),
    ("ui.allowed", "Allowed:", "允许范围："),
    ("ui.wrong_type", "The value does not fit this parameter", "数值类型不符"),
    ("ui.go_to_source", "Go to the source", "前往来源"),
    ("ui.go_to_expression", "Edit the expression", "编辑表达式"),
    ("ui.drag_to_link", "Drag to a parameter to follow it", "拖到另一参数以跟随"),
    ("ui.keep_ratio", "Keep ratio", "保持比例"),
    ("ui.is_default", "Already at its default", "已是默认值"),
    ("ui.reject", "Rejected", "拒绝"),
    ("ui.no_drivers", "No keyframes, link or expression", "没有关键帧、链接或表达式"),
    ("ui.not_for_param", "Does not apply to a parameter", "不适用于参数"),
    ("ui.not_animatable", "Cannot be animated", "不能设置动画"),
    ("ui.kind_param", "Parameter", "参数"),
    (
        "ui.hint_value",
        "Drag to change · ⇧ careful · ⌘ stepped · ⌥ copy · double-click to type",
        "拖动修改 · ⇧ 精细 · ⌘ 步进 · ⌥ 副本 · 双击输入",
    ),
    ("ui.hint_label", "Click to choose · ⌥-drag to copy the value · double-click to type", "点按选中 · ⌥ 拖动拷贝数值 · 双击输入"),
    ("ui.reset_size", "Reset size", "重置大小"),
    ("ui.back", "Back", "返回"),
    ("ui.splitter_h", "Resize panels", "调整面板宽度"),
    ("ui.splitter_v", "Resize panels vertically", "调整面板高度"),
    ("ui.columns", "Columns", "列"),
    ("ui.first_column", "The first column is always shown", "第一列始终显示"),
    ("ui.not_a_number", "Not a number", "不是数字"),
    ("ui.hex_form", "A colour is #RGB, #RRGGBB or #RRGGBBAA", "颜色写作 #RGB、#RRGGBB 或 #RRGGBBAA"),
    ("ui.not_taken", "{name}: “{text}” was not taken. {why}", "{name}：“{text}” 没有采用。{why}"),
    ("ui.type_again", "Type again", "重新输入"),
    ("ui.esc_restores", "Esc gives the old value back", "Esc 恢复原值"),
    ("ui.typing_first", "A value that is being typed is refused: correct it or press Esc", "正在输入的值被拒绝：请改正，或按 Esc"),
    ("ui.text_full", "The text is full: what did not fit was left out", "文本已满，放不下的部分没有输入"),
    ("ui.no_more_keys", "No keyframe in this direction", "该方向没有关键帧"),
    ("ui.not_animated", "Not animated", "没有动画"),
    ("ui.link_comps", "Link components", "关联分量"),
    ("ui.group_off", "This section is bypassed", "此分组已旁路"),
    ("ui.text_keeps", "Esc or ⌘Return keeps the text", "Esc 或 ⌘Return 保留文字"),
    ("ui.enable", "Enable", "启用"),
    ("ui.disable", "Disable", "停用"),
    ("ui.copy", "Copy", "拷贝"),
    ("ui.cut", "Cut", "剪切"),
    ("ui.paste", "Paste", "粘贴"),
    ("ui.select_all", "Select All", "全选"),
    ("ui.commands", "Type a command", "输入命令"),
    ("ui.hue", "Hue", "色相"),
    ("ui.sat", "Saturation", "饱和度"),
    ("ui.val", "Value", "明度"),
    ("ui.alpha", "Alpha", "不透明度"),
    ("ui.hex", "Hex", "十六进制"),
    ("ui.eyedropper", "Pick color from screen", "从屏幕取色"),
    ("ui.keyframe_add", "Set keyframe", "设定关键帧"),
    ("ui.keyframe_prev", "Previous keyframe", "上一个关键帧"),
    ("ui.keyframe_next", "Next keyframe", "下一个关键帧"),
    ("ui.more", "More", "更多"),
    ("ui.clear", "Clear", "清除"),
    ("ui.dismiss", "Dismiss", "关闭"),
    ("ui.split_h", "Split right", "向右拆分"),
    ("ui.split_v", "Split down", "向下拆分"),
    ("ui.close_tab", "Close tab", "关闭标签页"),
    ("ui.maximize", "Maximize panel", "最大化面板"),
    ("ui.source_short", "In", "源"),
    ("ui.output_short", "Out", "出"),
    ("ui.zone_exposure", "Exp", "曝光"),
    ("ui.zone_saturation", "Sat", "饱和"),
    ("ui.restore", "Restore panel", "还原面板"),
    ("ui.workspaces", "Workspaces", "工作区"),
    ("ui.workspace_save", "Save workspace", "存储工作区"),
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn switching() {
        register(&[("test.hello", "Hello {name}", "你好 {name}")]);
        set_thread_lang(Some(Lang::En));
        assert_eq!(&*tr("ui.cancel"), "Cancel");
        assert_eq!(trf("test.hello", &[("name", "Ann")]), "Hello Ann");
        set_thread_lang(Some(Lang::Zh));
        assert_eq!(tr("ui.cancel").text, "取消");
        assert_eq!(trf("test.hello", &[("name", "Ann")]), "你好 Ann");
        assert_eq!(tr("nope").text, "nope");
        set_thread_lang(None);
        assert_eq!(Lang::parse("zh-Hans-US"), Some(Lang::Zh));
    }
}
