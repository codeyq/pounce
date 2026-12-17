//! String table with run-time language switching. `tr("file.save")` returns the text for the current language; tables are registered
//! once at startup by the toolkit and every page crate. Every table has its English and its Chinese; the other languages are word lists of
//! their own (`words/*.tsv`), read by the English of a text, so that every table of English and Chinese gives them too.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{OnceLock, RwLock};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Lang {
    #[default]
    En,
    Zh,
    Ja,
    Ko,
    Es,
    Fr,
    De,
}
impl Lang {
    /// Every language of the interface, in the order that Settings lists them.
    pub const ALL: [Lang; 7] = [Lang::En, Lang::Zh, Lang::Ja, Lang::Ko, Lang::Es, Lang::Fr, Lang::De];
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Zh => "zh-CN",
            Lang::Ja => "ja",
            Lang::Ko => "ko",
            Lang::Es => "es",
            Lang::Fr => "fr",
            Lang::De => "de",
        }
    }
    /// Its name in itself, as Settings lists it.
    pub fn own_name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Zh => "简体中文",
            Lang::Ja => "日本語",
            Lang::Ko => "한국어",
            Lang::Es => "Español",
            Lang::Fr => "Français",
            Lang::De => "Deutsch",
        }
    }
    /// "en", "en-US", "zh", "zh-CN", "zh-Hans", "ja-JP", "fr_CA", ...
    pub fn parse(s: &str) -> Option<Lang> {
        let s = s.trim().to_lowercase();
        let first = s.split(['-', '_']).next().unwrap_or("");
        Some(match first {
            "zh" => Lang::Zh,
            "en" => Lang::En,
            "ja" => Lang::Ja,
            "ko" => Lang::Ko,
            "es" => Lang::Es,
            "fr" => Lang::Fr,
            "de" => Lang::De,
            _ => return None,
        })
    }
    fn of(n: u8) -> Lang {
        Lang::ALL.get(n as usize).copied().unwrap_or(Lang::En)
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
    OVERRIDE.get().unwrap_or_else(|| Lang::of(LANG.load(Ordering::Relaxed)))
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
    Tr { key, text: t.get(key).map_or(key, |(en, zh)| keyed(lang(), key, en, zh)) }
}
/// A text that has a key, in a given language: its list may have a word for this one place.
fn keyed<'a>(l: Lang, key: &str, en: &'a str, zh: &'a str) -> &'a str {
    match l {
        Lang::En | Lang::Zh => in_lang(l, en, zh),
        l => words(l).by_key.get(key).copied().unwrap_or_else(|| in_lang(l, en, zh)),
    }
}
/// The words of a key in every language, in the order of `Lang::ALL`: what somebody may call a thing that the window names. None for a key without words.
pub fn every(key: &str) -> Vec<&'static str> {
    let t = table().read().unwrap_or_else(|e| e.into_inner());
    t.get(key).map_or(vec![], |&(en, zh)| Lang::ALL.iter().map(|l| keyed(*l, key, en, zh)).collect())
}
/// The name of a command in the language that is shown, by its id: where one English is a thing here and a verb there ("Split").
pub fn command<'a>(id: &str, en: &'a str, zh: &'a str) -> &'a str {
    keyed(lang(), id, en, zh)
}
/// The same in another language: Chinese beside English, English beside every other.
pub fn other(key: &'static str) -> &'static str {
    let t = table().read().unwrap_or_else(|e| e.into_inner());
    t.get(key).map_or(key, |(en, zh)| if lang() == Lang::En { zh } else { en })
}
/// Of the words of a key in every language, the one that `width` finds widest: a place that is as wide as it is the same in every language
/// (which tabs stand in a row, whether a choice is a row or a menu), so that paths do not depend on the language. Found once per key.
pub fn widest(key: &'static str, mut width: impl FnMut(&str) -> f32) -> &'static str {
    thread_local! { static FOUND: std::cell::RefCell<HashMap<&'static str, &'static str>> = std::cell::RefCell::new(HashMap::new()); }
    if let Some(w) = FOUND.with_borrow(|f| f.get(key).copied()) {
        return w;
    }
    let t = table().read().unwrap_or_else(|e| e.into_inner());
    let Some((en, zh)) = t.get(key).copied() else { return key };
    drop(t);
    let (mut w, mut most) = (en, f32::MIN);
    for l in Lang::ALL {
        let x = keyed(l, key, en, zh);
        let n = width(x);
        if n > most {
            (w, most) = (x, n);
        }
    }
    FOUND.with_borrow_mut(|f| f.insert(key, w));
    w
}
/// Translation with `{name}` placeholders. What is filled in stays as it is, in every language: whoever makes a number a text writes it for the
/// language (`num!`, `NumFmt`), because a text does not say that it is one ("5.1" and "24.12 Christmas" are names).
pub fn trf(key: &'static str, args: &[(&str, &str)]) -> String {
    fill(tr(key).text, |k| args.iter().find(|a| a.0 == k).map(|a| a.1))
}
/// `text` with what `part` has for its `{…}`; what is filled in is not looked at again.
pub fn fill<'a>(text: &str, part: impl Fn(&str) -> Option<&'a str>) -> String {
    let (mut o, mut rest) = (String::with_capacity(text.len() + 16), text);
    while let Some(i) = rest.find('{') {
        o += &rest[..i];
        let hole = rest[i + 1..].find('}').and_then(|j| Some((part(&rest[i + 1..i + 1 + j])?, i + j + 2)));
        let (own, next) = hole.unwrap_or((&rest[i..i + 1], i + 1));
        o += own;
        rest = &rest[next..];
    }
    o + rest
}
/// A number in a message of the command layer, which says it in English ("1.5", "−0.25 dB", "0.5 to 2", "2.39:1"), as the language writes it.
/// What is not a number from its first to its last word is a name and stays ("1.5 kick.wav", "0.2.0", "Rec.709").
pub fn number(v: &str) -> std::borrow::Cow<'_, str> {
    const UNITS: [&str; 33] = [
        "%", "×", "x", "°", ":1", "dB", "dBFS", "dBTP", "LUFS", "LU", "Hz", "kHz", "s", "ms", "min", "h", "f", "fps", "px", "pt", "EV",
        "stops", "nits", "K", "KB", "MB", "GB", "TB", "Mbps", "Mbit/s", "seconds", "frames", "to",
    ];
    if !decimal_comma() || !v.contains('.') {
        return v.into();
    }
    let number = |w: &str| {
        let w = w.trim_start_matches(['+', '-', '−']);
        let whole = w.trim_start_matches(|c: char| c.is_ascii_digit());
        let part = whole.strip_prefix('.').map(|p| p.trim_start_matches(|c: char| c.is_ascii_digit()));
        // (no digits before the point or behind it: no number)
        let short = whole.len() == w.len() || part.is_some_and(|p| p.len() + 1 == whole.len());
        let unit = part.unwrap_or(whole);
        !short && (unit.is_empty() || UNITS.contains(&unit))
    };
    let words = || v.split(' ');
    if words().any(number) && words().all(|w| number(w) || UNITS.contains(&w)) { v.replace('.', ",").into() } else { v.into() }
}
/// A text of the interface in the language that is shown, from its English and its Chinese.
pub fn pick<'a>(en: &'a str, zh: &'a str) -> &'a str {
    in_lang(lang(), en, zh)
}
/// A text in a given language, from its English and its Chinese: the other languages find it by its English (and, where one English has
/// two meanings, by its Chinese too). What a list does not have is shown in English.
pub fn in_lang<'a>(l: Lang, en: &'a str, zh: &'a str) -> &'a str {
    match l {
        Lang::En => en,
        Lang::Zh => zh,
        // what Chinese writes as English does is a name that stays (a language by its own name, a codec, a product)
        _ if en == zh => en,
        l => words(l).find(en, zh).unwrap_or(en),
    }
}
/// What the list of a language says for an English text (None: it says nothing, or the language is English or Chinese).
pub fn listed(l: Lang, en: &str, zh: &str) -> Option<&'static str> {
    match l {
        Lang::En | Lang::Zh => None,
        l => words(l).find(en, zh),
    }
}

/// The words of one language: English → its own, some of them told apart by their Chinese.
pub struct Words {
    by_en: HashMap<&'static str, Vec<(Option<&'static str>, &'static str)>>,
    /// `§key<TAB>own`: what one place says where the word of its English is too long for it (a short name of 9.3).
    by_key: HashMap<&'static str, &'static str>,
}
impl Words {
    fn find(&self, en: &str, zh: &str) -> Option<&'static str> {
        let v = self.by_en.get(en)?;
        v.iter().find(|x| x.0 == Some(zh)).or_else(|| v.iter().find(|x| x.0.is_none())).or(v.first()).map(|x| x.1)
    }
    /// Every English text that the list has.
    pub fn english(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.by_en.keys().copied()
    }
    pub fn len(&self) -> usize {
        self.by_en.len()
    }
    pub fn is_empty(&self) -> bool {
        self.by_en.is_empty()
    }
    /// Lines `English<TAB>own` or `English<TAB>Chinese<TAB>own`; `\n`, `\t` and `\\` stand for themselves.
    pub fn parse(text: &'static str) -> Words {
        fn un(s: &'static str) -> &'static str {
            if !s.contains('\\') {
                return s;
            }
            let mut o = String::with_capacity(s.len());
            let mut c = s.chars();
            while let Some(x) = c.next() {
                if x != '\\' {
                    o.push(x);
                    continue;
                }
                match c.next() {
                    Some('n') => o.push('\n'),
                    Some('t') => o.push('\t'),
                    Some(y) => o.push(y),
                    None => o.push('\\'),
                }
            }
            // a handful of texts with breaks in them, made once for the life of the program
            Box::leak(o.into_boxed_str())
        }
        let mut by_en: HashMap<&'static str, Vec<(Option<&'static str>, &'static str)>> = HashMap::new();
        let mut by_key = HashMap::new();
        for line in text.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let f: Vec<&'static str> = line.split('\t').collect();
            let (en, zh, own) = match f[..] {
                [en, own] => (en, None, own),
                [en, zh, own] => (en, Some(un(zh)), own),
                _ => continue,
            };
            match en.strip_prefix('§') {
                Some(key) => _ = by_key.insert(key, un(own)),
                None => by_en.entry(un(en)).or_default().push((zh, un(own))),
            }
        }
        Words { by_en, by_key }
    }
}
/// The list of a language other than English and Chinese, read when it is first asked for.
pub fn words(l: Lang) -> &'static Words {
    static W: [OnceLock<Words>; 5] = [const { OnceLock::new() }; 5];
    let (i, text) = match l {
        Lang::Ja => (0, include_str!("words/ja.tsv")),
        Lang::Ko => (1, include_str!("words/ko.tsv")),
        Lang::Es => (2, include_str!("words/es.tsv")),
        Lang::Fr => (3, include_str!("words/fr.tsv")),
        _ => (4, include_str!("words/de.tsv")),
    };
    W[i].get_or_init(|| Words::parse(text))
}

/// Numbers of the languages that write a decimal comma: "0,5" in Spanish, French and German.
pub fn decimal_comma() -> bool {
    matches!(lang(), Lang::Es | Lang::Fr | Lang::De)
}
/// Digits as the language writes them: the decimal point of "0.5" becomes a comma where the language has one. Only for what a person reads;
/// files and agents keep the point.
pub fn digits(s: String) -> String {
    if !decimal_comma() || !s.contains('.') {
        return s;
    }
    let b = s.as_bytes();
    let point = |i: usize| i > 0 && b[i - 1].is_ascii_digit() && b.get(i + 1).is_some_and(u8::is_ascii_digit);
    s.char_indices().map(|(i, c)| if c == '.' && point(i) { ',' } else { c }).collect()
}
/// `format!` for numbers that a person reads, with their units: the decimal point is that of the language. Names are not put into it (they would be
/// read as numbers): `format!("{name}  {}", num!("{x:.1} dB"))`.
#[macro_export]
macro_rules! num {
    ($($t:tt)*) => { $crate::i18n::digits(format!($($t)*)) };
}
/// A moment of the local clock as the language writes it (English and Chinese: "2026-11-24 22:31:00").
pub fn local_time(unix: i64) -> String {
    written(&pn_base::sys::local_time(unix))
}
/// A moment written "2026-11-24 22:31:00", "2026-11-24 22:31", "2026-11-24" or "11-24 22:31", as the language writes it: Japanese
/// "2026/11/24 22:31:00", Korean "2026. 11. 24. 22:31:00", Spanish and French "24/11/2026 22:31:00", German "24.11.2026 22:31:00".
pub fn written(iso: &str) -> String {
    let l = lang();
    if matches!(l, Lang::En | Lang::Zh) {
        return iso.to_string();
    }
    let (date, clock) = iso.split_once(' ').map_or((iso, ""), |(d, c)| (d, c));
    let n: Vec<&str> = date.split('-').collect();
    let ok = n.iter().all(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit()));
    let (y, m, d) = match n[..] {
        [y, m, d] if ok => (Some(y), m, d),
        [m, d] if ok => (None, m, d),
        _ => return iso.to_string(),
    };
    let day = match (l, y) {
        (Lang::Ja, Some(y)) => format!("{y}/{m}/{d}"),
        (Lang::Ja, None) => format!("{m}/{d}"),
        (Lang::Ko, Some(y)) => format!("{y}. {m}. {d}."),
        (Lang::Ko, None) => format!("{m}. {d}."),
        (Lang::De, Some(y)) => format!("{d}.{m}.{y}"),
        (Lang::De, None) => format!("{d}.{m}."),
        (_, Some(y)) => format!("{d}/{m}/{y}"),
        (_, None) => format!("{d}/{m}"),
    };
    if clock.is_empty() { day } else { format!("{day} {clock}") }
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
    (
        "ui.curve_hint",
        "Drag the line to pull a point out of it · ⌥-click sets a point where the pointer is",
        "拖动线条拉出一个点 · ⌥ 点按在指针处设定一个点",
    ),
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
    ("ui.soft", "Soft", "柔和"),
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
    ("ui.key_pointer", "Pointer by keys · arrows move it · Space holds · Return clicks (⌘ ⌥ ⇧ as with a pointer) · {menu} menu · Esc ends · typing keeps its keys", "键盘指针 · 方向键移动 · 空格按住 · 回车点按（⌘ ⌥ ⇧ 与指针相同）· {menu} 菜单 · Esc 结束 · 输入时按键归输入框"),
    ("ui.no_pointer", "The pointer is not over the window", "指针不在窗口上"),
    ("ui.reject", "Rejected", "已弃用"),
    ("ui.value_stays", "It removes a photo or a mask: press that first", "移除的是照片或蒙版，请先点按它"),
    ("ui.no_drivers", "No keyframes, link or expression", "没有关键帧、链接或表达式"),
    ("ui.not_for_param", "Does not apply to a parameter", "不适用于参数"),
    ("ui.not_animatable", "Cannot be animated", "不能设置动画"),
    ("ui.kind_param", "Parameter", "参数"),
    (
        "ui.hint_value",
        "Drag · ⇧ careful · ⌘ stepped · ⌥ copy · click to type · double-click to reset",
        "拖动 · ⇧ 精细 · ⌘ 步进 · ⌥ 副本 · 点按输入 · 双击重置",
    ),
    ("ui.hint_label", "Click to choose · ⌥-drag to copy the value · double-click to reset", "点按选中 · ⌥ 拖动拷贝数值 · 双击重置"),
    ("ui.hint_part", "Drag · ⇧ careful · ⌘ stepped · ⌥ copy · double-click to reset", "拖动 · ⇧ 精细 · ⌘ 步进 · ⌥ 副本 · 双击重置"),
    ("ui.hint_row", "Click to choose · ⌥-drag to copy the value · double-click to type", "点按选中 · ⌥ 拖动拷贝数值 · 双击输入"),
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
    ("ui.menu", "Menu", "菜单"),
    ("ui.at_top", "Top", "上"),
    ("ui.at_right", "Right", "右"),
    ("ui.at_bottom", "Bottom", "下"),
    ("ui.at_left", "Left", "左"),
    ("ui.at_top_left", "Top left", "左上"),
    ("ui.at_top_right", "Top right", "右上"),
    ("ui.at_bottom_right", "Bottom right", "右下"),
    ("ui.at_bottom_left", "Bottom left", "左下"),
    ("ui.at_start", "Start", "起点"),
    ("ui.at_end", "End", "终点"),
    ("ui.brightness", "Brightness", "亮度"),
    ("ui.field_gone", "The field that you were typing into is gone: these letters were not taken", "你正在输入的位置已不在：这些字没有采用"),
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
    ("ui.eyedropper", "Pick colour from screen", "从屏幕取色"),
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
        assert_eq!(Lang::parse("fr_CA"), Some(Lang::Fr));
        assert_eq!(Lang::parse("it"), None);
        assert!(Lang::ALL.iter().all(|l| Lang::parse(l.code()) == Some(*l)));
    }
    #[test]
    fn numbers_and_dates_follow_the_language() {
        let want = [
            (Lang::En, "0.5", "2026-11-24 22:31:00", "11-24 22:31"),
            (Lang::Zh, "0.5", "2026-11-24 22:31:00", "11-24 22:31"),
            (Lang::Ja, "0.5", "2026/11/24 22:31:00", "11/24 22:31"),
            (Lang::Ko, "0.5", "2026. 11. 24. 22:31:00", "11. 24. 22:31"),
            (Lang::Es, "0,5", "24/11/2026 22:31:00", "24/11 22:31"),
            (Lang::Fr, "0,5", "24/11/2026 22:31:00", "24/11 22:31"),
            (Lang::De, "0,5", "24.11.2026 22:31:00", "24.11. 22:31"),
        ];
        set_thread_lang(Some(Lang::De));
        let n: Vec<String> =
            ["1.5", "−0.25 dB", "2.39:1", "0.5 to 2.5 s", "1.5×", "-8 to 8.5 stops"].iter().map(|v| number(v).into_owned()).collect();
        assert_eq!(n, ["1,5", "−0,25 dB", "2,39:1", "0,5 to 2,5 s", "1,5×", "-8 to 8,5 stops"]);
        // names, versions and sentences
        for v in [
            "0.2.0",
            "Rec.709",
            "12",
            "a 1.5",
            "1.5 kick.wav",
            "24.12 Weihnachten",
            "2.39 crop",
            "1.",
            ".5",
            "12.mov",
            "192.168.1.20",
            "s 1.5.",
            "to",
        ] {
            assert_eq!(number(v), v);
        }
        let name = "24.12 Christmas";
        assert_eq!(
            (crate::num!("{:.1} dB · {}", -1.5, 2.25), digits("Nr. 5.".into())),
            ("-1,5 dB · 2,25".to_string(), "Nr. 5.".to_string())
        );
        set_thread_lang(Some(Lang::Fr));
        register(&[("test.db", "{name}: {v} dB {none}", "{name}：{v} dB {none}")]);
        // a number is written by whoever makes it a text; what is filled in is not looked at again
        assert_eq!(trf("test.db", &[("v", &crate::num!("{:.1}", 3.5)), ("name", name)]), "24.12 Christmas: 3,5 dB {none}");
        assert_eq!(trf("test.db", &[("v", "5.1"), ("name", "{v} {")]), "{v} {: 5.1 dB {none}");
        for (l, num, full, short) in want {
            set_thread_lang(Some(l));
            assert_eq!(
                (digits("0.5".into()).as_str(), written("2026-11-24 22:31:00").as_str(), written("11-24 22:31").as_str()),
                (num, full, short),
                "{l:?}"
            );
        }
        set_thread_lang(None);
    }
    #[test]
    fn lists_are_read_by_english_and_chinese() {
        let w = Words::parse("Clip\tクリップ\nClip\t名称\t名前\nTwo\\nlines\t二\\n行\n§short.clip\tク\n@comp\tx\n");
        assert_eq!((w.by_key.get("short.clip"), w.find("§short.clip", ""), w.find("@comp", "")), (Some(&"ク"), None, Some("x")));
        assert_eq!(w.find("Clip", "片段"), Some("クリップ"));
        assert_eq!(w.find("Clip", "名称"), Some("名前"));
        assert_eq!(w.find("Two\nlines", ""), Some("二\n行"));
        assert_eq!(w.find("None", ""), None);
        set_thread_lang(Some(Lang::Ja));
        assert_eq!(pick("Nothing listed", "无"), "Nothing listed");
        set_thread_lang(None);
    }
}
