//! Application settings: parameters of the application object (G-59), shown in the Inspector while Pounce is selected, effective at once and
//! kept in settings.json. Panels read them from `s.prefs`.
use crate::session::{Page, Session};
use pn_base::*;
use pn_ui::color::Color;
use pn_ui::i18n::{Entry, Lang, pick, tr};
use pn_ui::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;

pub const STRINGS: &[Entry] = &[
    ("prefs.offset_help", "The sound of {d} is heard this much later than it says, and the picture waits for it; below 0 the picture comes first. Playback only", "{d} 的声音比它报告的晚这么多，画面等它；小于 0 则画面先出。只影响播放"),
    ("prefs.offset_device", "the output device", "输出设备"),
    ("prefs.about", "About Pounce", "关于 Pounce"),
    ("prefs.privacy", "Privacy", "隐私"),
    ("prefs.no_network", "Pounce itself opens no connection to the network, but for what you switch on under Connections.", "除你在“连接”中开启的内容外，Pounce 自己不连接任何网络。"),
    ("prefs.units", "An Audio Unit is a program of another maker. Where an effect uses one, it runs in a process of its own and may open connections itself.", "音频单元是其他厂商的程序。有效果用到它时，它在独立的进程里运行，并可能自行联网。"),
    ("prefs.pages", "These hosts are opened in your browser, and only when you press a button that says so (official LUTs of camera makers):", "只有按下相应的按钮（相机厂商官方 LUT 的获取途径）时，才会在浏览器里打开下列网站："),
    ("prefs.releases", "Release page opens github.com in your browser. With Look for new versions switched on, the list of releases at api.github.com is read, once a week at most.", "“发布页面”会在浏览器中打开 github.com。开启“检查新版本”后，最多每周读取一次 api.github.com 上的发布列表。"),
    ("prefs.maps", "With Apple Maps on the photo map switched on, the Map of an album asks Apple for the part of the world that is seen, and so tells Apple roughly where those photos were taken.", "开启“照片地图使用 Apple 地图”后，相册的地图会向 Apple 获取看到的那片区域，Apple 因此会大致知道这些照片的拍摄地点。"),
    ("prefs.providers", "A provider that you have put on this Mac and allowed is a program of another maker; it may open connections itself, with your key, when you have it make something.", "你添加并允许的生成服务是他人编写的程序；在你让它生成内容时，它可能会使用你的密钥自行联网。"),
    ("prefs.assistant", "The assistant runs Claude Code, a program of another maker, once you have agreed to that; it connects to Claude. Get Claude Code opens code.claude.com in your browser.", "在你同意之后，助手会运行其他厂商的程序 Claude Code，由它连接 Claude。“获取 Claude Code”会在浏览器中打开 code.claude.com。"),
    ("prefs.version", "Version {v}", "版本 {v}"),
    ("prefs.licences", "Licences", "许可证"),
    ("prefs.licences_tip", "The licence of Pounce and those of the parts it is made of, in the text editor", "在文本编辑器中打开 Pounce 及其所含组件的许可证"),
    ("prefs.licences_none", "The files of the licences are not beside this program", "此程序旁没有许可证文件"),
    ("prefs.cache_now", "In use", "已使用"),
    ("prefs.default_place", "Default location", "默认位置"),
    ("prefs.choose", "Choose", "选择"),
    ("prefs.scale_small", "The window is too small for this size", "窗口太小，无法使用此大小"),
    ("prefs.no_own_keys", "There are none: change a shortcut", "没有自定义快捷键，请先更改一个"),
];
/// Interface sizes of 8.3.
pub const SCALES: [f32; 5] = [0.9, 1.0, 1.1, 1.25, 1.5];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// 0 system, 1 中文, 2 English.
    pub language: u8,
    pub ui_scale: f32,
    /// How much stands on the display: 0 usual, 1 compact.
    pub density: u8,
    /// 0 black, 1 dim, 2 10 %, 3 18 %.
    pub surround: u8,
    /// 0 dark, 1 light, 2 as the system.
    pub theme: u8,
    /// 0 off, 1 on the Color page, 2 always.
    pub neutral_accent: u8,
    /// 0 system, 1 on, 2 off.
    pub contrast: u8,
    pub reduce_motion: u8,
    pub button_names: bool,
    /// Clip heads take the colour of their label.
    pub clip_labels: bool,
    /// Clip heads take the colour of their role.
    pub clip_roles: bool,
    /// The playhead stays in the middle, the timeline goes under it.
    pub timeline_fixed_playhead: bool,
    /// Placing the playhead chooses the clip under it.
    pub timeline_selection: bool,
    /// Zooming goes about 0 the pointer, 1 the playhead.
    pub timeline_zoom: u8,
    /// Scrolling goes 0 along and across at once, 1 along or across.
    pub timeline_scroll: u8,
    /// Shots that are long, short, jump cuts or shown twice are marked on the timeline.
    pub timeline_pace: bool,
    /// Longer than this (seconds) is long, shorter than this (frames) is short.
    pub timeline_pace_long: f32,
    pub timeline_pace_short: f32,
    /// So many seconds before and behind the playhead are shaded on the timeline; 0 = none.
    pub timeline_shadow: f32,
    /// What render in place writes (`INPLACE_CODECS`), and how many frames before and after the clip.
    pub inplace_codec: u8,
    pub inplace_handles: u32,
    /// Playing stops where a frame was dropped.
    pub viewer_stop_on_drop: bool,
    /// What stands on clips: 0 their name, 1 that of their file, 2 nothing.
    pub clip_names: u8,
    /// How long they are, behind it.
    pub clip_durations: bool,
    /// Playback resolution: 0 automatic, 1 full, 2 half, 3 quarter.
    pub resolution: u8,
    /// Camera RAW and the picture that its camera wrote beside it are two photos.
    pub photo_apart: bool,
    /// On-screen controls stay during playback.
    pub osc_playing: bool,
    /// Levels of the picture on another display: 0 automatic (the whole range: what the link takes is the system's matter), 1 full, 2 video.
    pub monitor_levels: u8,
    /// The same of single displays, by name and size (`displays::key`); of what has none nothing is kept.
    pub monitor_levels_of: BTreeMap<String, u8>,
    /// The refresh rate of a display that shows the picture: as it is set, or a multiple of the timeline's. The same of single displays, where it is another one.
    pub monitor_rate: u8,
    pub monitor_rate_of: BTreeMap<String, u8>,
    /// Displays that are connected, as far as it is known: name and key.
    #[serde(skip)]
    pub displays: Vec<(String, String)>,
    /// Seconds before and after the playhead of "play around".
    pub around: f32,
    /// Frames that a nudge moves by.
    pub nudge: u32,
    /// "" = system default.
    pub audio_device: String,
    /// Channels of the output device that left and right go to, by its identifier; of a device's own pair nothing is kept.
    pub audio_pairs: BTreeMap<String, [u32; 2]>,
    /// Frames per callback of the output, 0: as many as the device has by itself.
    pub audio_buffer: u32,
    /// Input device of recordings, "" = system default.
    pub audio_input: String,
    /// Monitoring offsets by the identifier of the output device, ms; of what has none nothing is kept.
    pub audio_offsets: BTreeMap<String, f64>,
    /// Identifier of the device that sounds now, as far as it is known: the one whose offset is shown.
    #[serde(skip)]
    pub sounding: String,
    /// "" = default place.
    pub cache_dir: String,
    /// Limit of the cache on disk, GB.
    pub cache_gb: f32,
    /// Memory for decoded frames, GB; 0 = automatic.
    pub memory_gb: f32,
    pub autosave: bool,
    /// Seconds after the last change (7.10).
    pub autosave_secs: f32,
    /// Restore points: how often one is made, and how many of the newest, of the last hours, days and weeks stay.
    pub point_minutes: u32,
    pub points_newest: u32,
    pub points_hours: u32,
    pub points_days: u32,
    pub points_weeks: u32,
    /// The project of the last session is opened again (7.8).
    pub reopen_last: bool,
    pub agent: bool,
    pub agent_http: bool,
    pub agent_port: u32,
    /// 0 ask, 1 allow, 2 refuse: agents that operate the interface, open other projects or replace files.
    pub agent_rights: u8,
    /// Recording the microphone: 0 ask each agent once, 1 refuse.
    pub agent_record: u8,
    /// Changed shortcuts: command id → keys.
    pub keys: BTreeMap<String, Vec<String>>,
    /// "cursor: read, edit; *: read" and folders, one in a line; empty: no limit (`pn_commands::scopes`).
    pub agent_scopes: String,
    pub agent_folders: String,
    /// What is open to devices, ports and scripts (`pn_commands::doors`): the person's alone.
    pub control_surfaces: bool,
    pub osc: bool,
    pub osc_port: u32,
    /// Hosts of the network that may send: "192.168.1.20, 192.168.1.21:9000"; empty: this Mac alone. (What was held back from versions, this and those that say so
    /// below, is kept under a name that none of them has written: what somebody had open before opens nothing by itself, and stays in the file as it was, `unknown`.)
    #[serde(rename = "osc_devices")]
    pub osc_hosts: String,
    #[serde(rename = "scripts_on")]
    pub scripts: bool,
    pub links: bool,
    #[serde(rename = "hooks_on")]
    pub hooks: bool,
    pub capture: bool,
    pub streams: bool,
    /// Pages of others (`pn_commands::panels`).
    pub panels: bool,
    /// A look for new versions, once a week at most.
    pub updates: bool,
    /// The Map of photos draws Apple Maps, fetched for the part that is seen (it tells Apple where the photos are).
    pub maps: bool,
    #[serde(rename = "mcp_remote_on")]
    pub mcp_remote: bool,
    pub mcp_remote_port: u32,
    /// Renders for other Macs, of this folder.
    pub render_nodes: bool,
    pub render_folder: String,
    /// The first run is over.
    pub started: bool,
    /// What a newer version has written and this one does not know: it is written back as it was.
    #[serde(flatten)]
    pub unknown: BTreeMap<String, Value>,
}
impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            language: 0,
            ui_scale: 1.0,
            density: 0,
            surround: 1,
            theme: 0,
            neutral_accent: 0,
            contrast: 0,
            reduce_motion: 0,
            button_names: false,
            clip_labels: false,
            clip_roles: false,
            timeline_fixed_playhead: false,
            timeline_selection: true,
            timeline_zoom: 0,
            timeline_scroll: 0,
            timeline_pace: false,
            timeline_pace_long: 10.0,
            timeline_pace_short: 8.0,
            timeline_shadow: 0.0,
            inplace_codec: 2,
            inplace_handles: 24,
            viewer_stop_on_drop: false,
            clip_names: 0,
            clip_durations: false,
            resolution: 0,
            photo_apart: false,
            osc_playing: false,
            monitor_levels: 0,
            monitor_levels_of: BTreeMap::new(),
            monitor_rate: 0,
            monitor_rate_of: BTreeMap::new(),
            displays: vec![],
            around: 2.0,
            nudge: 1,
            audio_device: String::new(),
            audio_pairs: BTreeMap::new(),
            audio_buffer: 0,
            audio_input: String::new(),
            audio_offsets: BTreeMap::new(),
            sounding: String::new(),
            cache_dir: String::new(),
            cache_gb: 100.0,
            memory_gb: 0.0,
            autosave: true,
            autosave_secs: 2.0,
            point_minutes: 10,
            points_newest: 50,
            points_hours: 24,
            points_days: 7,
            points_weeks: 12,
            reopen_last: false,
            agent: true,
            agent_http: false,
            agent_port: 7821,
            agent_rights: 0,
            agent_record: 0,
            keys: BTreeMap::new(),
            agent_scopes: String::new(),
            agent_folders: String::new(),
            control_surfaces: false,
            osc: false,
            osc_port: 9000,
            osc_hosts: String::new(),
            scripts: false,
            links: false,
            hooks: false,
            capture: false,
            streams: false,
            panels: false,
            updates: false,
            maps: false,
            mcp_remote: false,
            mcp_remote_port: 7822,
            render_nodes: false,
            render_folder: String::new(),
            started: false,
            unknown: BTreeMap::new(),
        }
    }
}
/// Values of one setting, as the parameter component sees them.
#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    N(f32),
    S(String),
}
pub struct Def {
    pub id: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
    pub group: &'static str,
    pub kind: ParamKind,
    pub range: (f32, f32),
    pub unit: &'static str,
    /// (key, English, 中文)
    pub choices: &'static [Entry],
    /// Only the person decides about it: what agents may do, what the network reaches, where and whether files are kept.
    pub consent: bool,
    pub get: fn(&Prefs) -> Val,
    pub set: fn(&mut Prefs, Val),
}
macro_rules! num {
    ($f:ident, $t:ty) => {
        (
            |p| Val::N(p.$f as u32 as f32),
            |p, v| {
                if let Val::N(x) = v {
                    p.$f = x.round().max(0.0) as $t
                }
            },
        )
    };
}
macro_rules! flag {
    ($f:ident) => {
        (
            |p| Val::N(p.$f as u32 as f32),
            |p, v| {
                if let Val::N(x) = v {
                    p.$f = x > 0.5
                }
            },
        )
    };
}
macro_rules! float {
    ($f:ident) => {
        (
            |p| Val::N(p.$f),
            |p, v| {
                if let Val::N(x) = v {
                    p.$f = x
                }
            },
        )
    };
}
macro_rules! text {
    ($f:ident) => {
        (
            |p| Val::S(p.$f.clone()),
            |p, v| {
                if let Val::S(x) = v {
                    p.$f = x
                }
            },
        )
    };
}
type Acc = (fn(&Prefs) -> Val, fn(&mut Prefs, Val));
const fn def(id: &'static str, en: &'static str, zh: &'static str, group: &'static str, kind: ParamKind, a: Acc) -> Def {
    Def { id, en, zh, group, kind, range: (0.0, 1.0), unit: "", choices: &[], consent: false, get: a.0, set: a.1 }
}
/// What stands on clips.
/// What clips are rendered in place as: the words of the command (`render_in_place`, codec).
pub const INPLACE_CODECS: &[Entry] = &[
    ("prores422_lt", "ProRes 422 LT", "ProRes 422 LT"),
    ("prores422", "ProRes 422", "ProRes 422"),
    ("prores422_hq", "ProRes 422 HQ", "ProRes 422 HQ"),
    ("prores4444", "ProRes 4444", "ProRes 4444"),
    ("prores4444_xq", "ProRes 4444 XQ", "ProRes 4444 XQ"),
];
pub const CLIP_NAMES: &[Entry] = &[("clip", "Clip", "片段名"), ("file", "File", "文件名"), ("none", "None", "无")];
const fn choice(id: &'static str, en: &'static str, zh: &'static str, group: &'static str, choices: &'static [Entry], a: Acc) -> Def {
    Def { choices, ..def(id, en, zh, group, ParamKind::Choice, a) }
}
const fn theirs(d: Def) -> Def {
    Def { consent: true, ..d }
}
const fn number(
    id: &'static str,
    en: &'static str,
    zh: &'static str,
    group: &'static str,
    range: (f32, f32),
    unit: &'static str,
    a: Acc,
) -> Def {
    Def { range, unit, ..def(id, en, zh, group, ParamKind::Float, a) }
}
pub const MONITOR_LEVELS: &[Entry] = &[("auto", "Automatic", "自动"), ("full", "Full (0–255)", "全范围（0–255）"), ("video", "Video (16–235)", "视频范围（16–235）")];
pub const MONITOR_RATES: &[Entry] = &[("keep", "As the display is set", "保持显示器设置"), ("match", "Match the timeline", "匹配时间线帧率")];
const SYSTEM: &[Entry] = &[("system", "System", "跟随系统"), ("on", "On", "开"), ("off", "Off", "关")];
/// Every setting, once (E-1): Inspector, palette, agents and the file use this table.
pub const DEFS: &[Def] = &[
    choice(
        "language",
        "Language",
        "语言",
        "appearance",
        &[
            ("system", "System", "跟随系统"),
            ("zh", "简体中文", "简体中文"),
            ("en", "English", "English"),
            ("ja", "日本語", "日本語"),
            ("ko", "한국어", "한국어"),
            ("es", "Español", "Español"),
            ("fr", "Français", "Français"),
            ("de", "Deutsch", "Deutsch"),
        ],
        num!(language, u8),
    ),
    choice(
        "ui_scale",
        "Interface size",
        "界面大小",
        "appearance",
        &[
            ("90", "90 %", "90 %"),
            ("100", "100 %", "100 %"),
            ("110", "110 %", "110 %"),
            ("125", "125 %", "125 %"),
            ("150", "150 %", "150 %"),
        ],
        (
            |p| Val::N(scale_index(p.ui_scale) as f32),
            |p, v| {
                if let Val::N(x) = v {
                    p.ui_scale = SCALES[(x.round().max(0.0) as usize).min(4)]
                }
            },
        ),
    ),
    choice("density", "Density", "密度", "appearance", &[("usual", "Usual", "标准"), ("compact", "Compact", "紧凑")], num!(density, u8)),
    choice("theme", "Theme", "主题", "appearance", &[("dark", "Dark", "深色"), ("light", "Light", "浅色"), ("system", "System", "跟随系统")], num!(theme, u8)),
    choice(
        "surround",
        "Viewer surround",
        "查看器底色",
        "appearance",
        &[("black", "Black", "黑"), ("dim", "Dim", "微暗"), ("10", "10 %", "10 %"), ("18", "18 %", "18 %"), ("checker", "Checker", "棋盘格")],
        num!(surround, u8),
    ),
    choice(
        "neutral_accent",
        "Neutral accent",
        "中性强调色",
        "appearance",
        &[("off", "Off", "关"), ("color", "On the Colour page", "仅调色页"), ("always", "Always", "始终")],
        num!(neutral_accent, u8),
    ),
    choice(
        "shortcuts",
        "Shortcuts",
        "快捷键",
        "appearance",
        crate::keysets::CHOICES,
        (
            |p| Val::N(crate::keysets::of(&p.keys) as f32),
            |p, v| {
                // (one's own are those that are there)
                if let Val::N(x) = v
                    && (x.round() as usize) + 1 < crate::keysets::CHOICES.len()
                {
                    p.keys = crate::keysets::keys(x.round().max(0.0) as usize)
                }
            },
        ),
    ),
    choice("contrast", "Increase contrast", "增强对比度", "appearance", SYSTEM, num!(contrast, u8)),
    choice("reduce_motion", "Reduce motion", "减弱动态效果", "appearance", SYSTEM, num!(reduce_motion, u8)),
    choice("clip_names", "Names on clips", "片段上的名称", "appearance", CLIP_NAMES, num!(clip_names, u8)),
    def("clip_durations", "Durations on clips", "片段上的时长", "appearance", ParamKind::Bool, flag!(clip_durations)),
    def("clip_labels", "Colour clips by label", "按标签着色", "appearance", ParamKind::Bool, flag!(clip_labels)),
    def("clip_roles", "Colour clips by role", "按角色着色", "appearance", ParamKind::Bool, flag!(clip_roles)),
    def("photo_apart", "RAW and JPEG are two photos", "RAW 与 JPEG 各为一张照片", "appearance", ParamKind::Bool, flag!(photo_apart)),
    def("timeline_fixed_playhead", "Playhead stays in the middle", "播放头固定在中间", "timeline", ParamKind::Bool, flag!(timeline_fixed_playhead)),
    def("timeline_selection", "Selection follows the playhead", "选择跟随播放头", "timeline", ParamKind::Bool, flag!(timeline_selection)),
    choice("timeline_zoom", "Zoom about", "缩放中心", "timeline", &[("pointer", "Pointer", "指针"), ("playhead", "Playhead", "播放头")], num!(timeline_zoom, u8)),
    choice("timeline_scroll", "Scrolling", "滚动", "timeline", &[("both", "Along and across", "双向同时"), ("one", "One way at a time", "单向")], num!(timeline_scroll, u8)),
    def("timeline_pace", "Mark the pace", "标出节奏", "timeline", ParamKind::Bool, flag!(timeline_pace)),
    number("timeline_pace_long", "Long shots, from", "长镜头起点", "timeline", (0.5, 600.0), "s", float!(timeline_pace_long)),
    number("timeline_pace_short", "Short shots, below", "短镜头上限", "timeline", (1.0, 100.0), "f", float!(timeline_pace_short)),
    number("timeline_shadow", "Shadow of the playhead", "播放头阴影", "timeline", (0.0, 30.0), "s", float!(timeline_shadow)),
    choice("inplace_codec", "Render in place as", "原位渲染编码", "timeline", INPLACE_CODECS, num!(inplace_codec, u8)),
    Def { kind: ParamKind::Int, ..number("inplace_handles", "Handles of render in place", "原位渲染余量", "timeline", (0.0, 600.0), "f", num!(inplace_handles, u32)) },
    def("viewer_stop_on_drop", "Stop on a dropped frame", "丢帧时停止", "playback", ParamKind::Bool, flag!(viewer_stop_on_drop)),
    choice(
        "resolution",
        "Playback resolution",
        "播放分辨率",
        "playback",
        &[("auto", "Auto", "自动"), ("full", "1/1", "1/1"), ("half", "1/2", "1/2"), ("quarter", "1/4", "1/4")],
        num!(resolution, u8),
    ),
    def("osc_playing", "On-screen controls while playing", "播放时显示屏上控件", "playback", ParamKind::Bool, flag!(osc_playing)),
    choice("monitor_levels", "Levels on other displays", "其他显示器的信号范围", "playback", MONITOR_LEVELS, num!(monitor_levels, u8)),
    choice("monitor_rate", "Refresh rate of other displays", "其他显示器的刷新率", "playback", MONITOR_RATES, num!(monitor_rate, u8)),
    number("around", "Play around, before and after", "前后播放时长", "playback", (0.5, 10.0), "s", float!(around)),
    Def { kind: ParamKind::Int, ..number("nudge", "Nudge by", "微移步长", "playback", (1.0, 100.0), "f", num!(nudge, u32)) },
    def("audio_device", "Audio device", "音频设备", "playback", ParamKind::Choice, text!(audio_device)),
    // (the choices are those of the device that is in use)
    def(
        "audio_outputs",
        "Output channels",
        "输出声道",
        "playback",
        ParamKind::Choice,
        (
            |p| Val::S(pair_text(p.audio_pairs.get(p.output()).copied())),
            |p, v| {
                if let Val::S(x) = v {
                    let uid = p.output().to_string();
                    p.set_pair(&uid, &x)
                }
            },
        ),
    ),
    choice(
        "audio_buffer",
        "Audio buffer",
        "音频缓冲",
        "playback",
        &[("auto", "Automatic", "自动"), ("64", "64", "64"), ("128", "128", "128"), ("256", "256", "256"), ("512", "512", "512"), ("1024", "1024", "1024"), ("2048", "2048", "2048")],
        (
            |p| Val::N(BUFFERS.iter().position(|b| *b == p.audio_buffer).unwrap_or(0) as f32),
            |p, v| {
                if let Val::N(x) = v {
                    p.audio_buffer = BUFFERS[(x.round().max(0.0) as usize).min(BUFFERS.len() - 1)]
                }
            },
        ),
    ),
    def("audio_input", "Audio input", "音频输入", "playback", ParamKind::Choice, text!(audio_input)),
    number(
        "audio_offset",
        "Picture after sound",
        "画面延后",
        "playback",
        (-pn_audio::OFFSET_MAX as f32, pn_audio::OFFSET_MAX as f32),
        "ms",
        (
            |p| Val::N(p.offset(p.output()) as f32),
            |p, v| {
                if let Val::N(x) = v {
                    let uid = p.output().to_string();
                    p.set_offset(&uid, x as f64)
                }
            },
        ),
    ),
    theirs(def("cache_dir", "Cache location", "缓存位置", "storage", ParamKind::Text, text!(cache_dir))),
    number("cache_gb", "Cache size", "缓存大小", "storage", (5.0, 1000.0), "GB", float!(cache_gb)),
    number("memory_gb", "Memory for frames", "画面缓存内存", "storage", (0.0, 64.0), "GB", float!(memory_gb)),
    theirs(def("autosave", "Autosave", "自动存储", "storage", ParamKind::Bool, flag!(autosave))),
    number("autosave_secs", "Autosave after", "自动存储延迟", "storage", (1.0, 60.0), "s", float!(autosave_secs)),
    theirs(Def { kind: ParamKind::Int, ..number("point_minutes", "Restore point every", "还原点间隔", "storage", (1.0, 240.0), "min", num!(point_minutes, u32)) }),
    theirs(Def { kind: ParamKind::Int, ..number("points_newest", "Newest restore points", "保留的最新还原点", "storage", (1.0, 500.0), "", num!(points_newest, u32)) }),
    theirs(Def { kind: ParamKind::Int, ..number("points_hours", "One of each hour", "每小时保留一个", "storage", (0.0, 336.0), "", num!(points_hours, u32)) }),
    theirs(Def { kind: ParamKind::Int, ..number("points_days", "One of each day", "每天保留一个", "storage", (0.0, 366.0), "", num!(points_days, u32)) }),
    theirs(Def { kind: ParamKind::Int, ..number("points_weeks", "One of each week", "每周保留一个", "storage", (0.0, 520.0), "", num!(points_weeks, u32)) }),
    def("reopen_last", "Reopen the last project at launch", "启动时打开上次的项目", "storage", ParamKind::Bool, flag!(reopen_last)),
    theirs(def("agent", "Agent access", "智能体访问", "agent", ParamKind::Bool, flag!(agent))),
    theirs(choice(
        "agent_rights",
        "Operating the interface, other projects, replacing files",
        "操作界面、打开其他项目、覆盖文件",
        "agent",
        &[("ask", "Ask", "每次询问"), ("allow", "Allow", "允许"), ("refuse", "Refuse", "拒绝")],
        num!(agent_rights, u8),
    )),
    theirs(choice("agent_record", "Recording the microphone", "用麦克风录音", "agent", &[("ask", "Ask", "询问"), ("refuse", "Refuse", "拒绝")], num!(agent_record, u8))),
    theirs(def("agent_scopes", "What programs may do", "程序可以做什么", "agent", ParamKind::Text, text!(agent_scopes))),
    theirs(def("agent_folders", "Folders that programs may use", "程序可以使用的文件夹", "agent", ParamKind::Text, text!(agent_folders))),
    theirs(def("agent_http", "HTTP on this Mac", "本机 HTTP", "agent", ParamKind::Bool, flag!(agent_http))),
    theirs(Def { kind: ParamKind::Int, ..number("agent_port", "Port", "端口", "agent", (1024.0, 65535.0), "", num!(agent_port, u32)) }),
    theirs(def("control_surfaces", "Control surfaces", "控制设备", "connections", ParamKind::Bool, flag!(control_surfaces))),
    theirs(def("osc", "OSC", "OSC", "connections", ParamKind::Bool, flag!(osc))),
    theirs(Def { kind: ParamKind::Int, ..number("osc_port", "Port of OSC", "OSC 端口", "connections", (1024.0, 65535.0), "", num!(osc_port, u32)) }),
    theirs(def("osc_hosts", "Devices of the network that may send OSC", "可发送 OSC 的网络设备", "connections", ParamKind::Text, text!(osc_hosts))),
    theirs(def("scripts", "Scripts", "脚本", "connections", ParamKind::Bool, flag!(scripts))),
    theirs(def("panels", "Extensions", "扩展", "connections", ParamKind::Bool, flag!(panels))),
    theirs(def("links", "Links and AppleScript", "链接与 AppleScript", "connections", ParamKind::Bool, flag!(links))),
    theirs(def("hooks", "Hooks", "触发动作", "connections", ParamKind::Bool, flag!(hooks))),
    theirs(def("capture", "Screen and camera recording", "录屏与摄像头录制", "connections", ParamKind::Bool, flag!(capture))),
    theirs(def("streams", "Remote monitoring and SRT", "远程监看与 SRT", "connections", ParamKind::Bool, flag!(streams))),
    theirs(def("updates", "Look for new versions", "检查新版本", "connections", ParamKind::Bool, flag!(updates))),
    theirs(def("maps", "Apple Maps on the photo map", "照片地图使用 Apple 地图", "connections", ParamKind::Bool, flag!(maps))),
    theirs(def("mcp_remote", "Remote agents", "远程智能体", "connections", ParamKind::Bool, flag!(mcp_remote))),
    theirs(Def { kind: ParamKind::Int, ..number("mcp_remote_port", "Port for remote agents", "远程智能体端口", "connections", (1024.0, 65535.0), "", num!(mcp_remote_port, u32)) }),
    theirs(def("render_nodes", "Rendering for other Macs", "为其他 Mac 渲染", "connections", ParamKind::Bool, flag!(render_nodes))),
    theirs(def("render_folder", "Shared folder that it renders for", "渲染所用的共享文件夹", "connections", ParamKind::Text, text!(render_folder))),
];
const GROUPS: &[Entry] = &[
    ("appearance", "Appearance", "外观"),
    ("timeline", "Timeline", "时间线"),
    ("playback", "Playback", "播放"),
    ("storage", "Cache and saving", "缓存与存储"),
    ("agent", "Agent", "智能体"),
    ("connections", "Connections", "连接"),
];
/// Frames per callback that can be chosen; 0 is automatic.
pub const BUFFERS: [u32; 7] = [0, 64, 128, 256, 512, 1024, 2048];
/// "3-4"; "" is the pair that the device has by itself.
fn pair_text(p: Option<[u32; 2]>) -> String {
    p.map_or(String::new(), |p| format!("{}-{}", p[0], p[1]))
}
fn pair_of(s: &str) -> Option<[u32; 2]> {
    let (a, b) = s.split_once(['-', '–', '/', ','])?;
    let (a, b) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
    (a != b && a > 0 && b > 0).then_some([a, b])
}
fn scale_index(s: f32) -> usize {
    (0..SCALES.len()).min_by(|a, b| (SCALES[*a] - s).abs().total_cmp(&(SCALES[*b] - s).abs())).unwrap_or(1)
}
pub fn find(id: &str) -> Option<&'static Def> {
    // (a group may stand before the name: timeline.zoom)
    let grouped = |d: &Def| id.split_once('.').is_some_and(|(g, n)| d.id.strip_prefix(g).and_then(|r| r.strip_prefix('_')) == Some(n));
    DEFS.iter().find(|d| d.id == id).or_else(|| DEFS.iter().find(|d| grouped(d)))
}
impl Def {
    pub fn name(&self) -> &'static str {
        pick(self.en, self.zh)
    }
    /// Value as words.
    pub fn show(&self, p: &Prefs) -> String {
        match (self.get)(p) {
            Val::S(u) if self.kind == ParamKind::Choice => offered(self.id, p).iter().find(|x| x.0 == u).map_or(u, |x| x.1.to_string()),
            Val::S(s) => s,
            Val::N(v) if self.kind == ParamKind::Bool => pick(if v > 0.5 { "On" } else { "Off" }, if v > 0.5 { "开" } else { "关" }).into(),
            Val::N(v) => match self.choices.get(v as usize) {
                Some(c) => pick(c.1, c.2).into(),
                None if self.id == "memory_gb" && v <= 0.0 => tr("ui.auto").text.into(),
                None => format!("{} {}", (v * 100.0).round() / 100.0, self.unit).trim().to_string(),
            },
        }
    }
    /// Reads a value as agents and the palette write it: number, true/false, choice key or name, text. Out of range is refused (E-3).
    pub fn parse(&self, v: &Value) -> std::result::Result<Val, String> {
        let names = || self.choices.iter().map(|c| c.0).collect::<Vec<_>>().join(", ");
        Ok(match (self.kind, v) {
            (ParamKind::Text, Value::String(s)) => Val::S(s.clone()),
            (ParamKind::Bool, Value::Bool(b)) => Val::N(*b as u32 as f32),
            (ParamKind::Bool, Value::String(s)) => match s.trim().to_lowercase().as_str() {
                "on" | "true" | "1" | "开" => Val::N(1.0),
                "off" | "false" | "0" | "关" => Val::N(0.0),
                _ => return Err(format!("{}: on, off", self.id)),
            },
            (ParamKind::Choice, Value::String(s)) if self.id == "audio_outputs" => {
                let s = s.trim();
                let pair = pair_of(s);
                if pair.is_none() && !s.is_empty() && !s.eq_ignore_ascii_case("auto") {
                    return Err(format!("{}: \"\" (as the device has it), or two different channels of it (3-4), not '{s}'", self.id));
                }
                Val::S(pair_text(pair))
            }
            (ParamKind::Choice, Value::String(s)) if self.choices.is_empty() => {
                let all = offered(self.id, &Prefs::default());
                let s = s.trim();
                let d = all
                    .iter()
                    .find(|x| x.0 == s || x.1.eq_ignore_ascii_case(s))
                    .ok_or_else(|| format!("{}: {}", self.id, all.iter().map(|x| x.1).collect::<Vec<_>>().join(", ")))?;
                Val::S(d.0.into())
            }
            (ParamKind::Choice, Value::String(s)) => {
                let s = s.trim().to_lowercase();
                let i = self.choices.iter().position(|c| {
                    c.0 == s
                        || c.1.to_lowercase() == s
                        || c.2 == s
                        || (c.1.ends_with(" %") && c.1.trim_end_matches(" %") == s.trim_end_matches('%').trim())
                });
                Val::N(i.ok_or_else(|| format!("{}: {}", self.id, names()))? as f32)
            }
            (ParamKind::Choice, Value::Number(n)) if n.as_u64().is_some_and(|i| (i as usize) < self.choices.len()) => {
                Val::N(n.as_u64().unwrap_or(0) as f32)
            }
            (ParamKind::Choice, _) => return Err(format!("{}: {}", self.id, names())),
            (_, v) => {
                let n = match v {
                    Value::Number(n) => n.as_f64(),
                    // (as every number: a sum, its unit; not `+=`: what it is now is not known here)
                    Value::String(s) if !s.contains("+=") && !s.contains("-=") && !s.contains("*=") && !s.contains("/=") => pn_ui::core::value::parse_number(s, 0.0, self.unit),
                    Value::Bool(b) => Some(*b as u32 as f64),
                    _ => None,
                };
                let x = n.ok_or_else(|| format!("{}: number", self.id))? as f32;
                if self.kind == ParamKind::Int && x.fract() != 0.0 {
                    return Err(format!("{}: a whole number", self.id));
                }
                if x < self.range.0 || x > self.range.1 {
                    return Err(format!("{}: {} – {} {}", self.id, self.range.0, self.range.1, self.unit));
                }
                Val::N(x)
            }
        })
    }
}
impl Prefs {
    pub fn path() -> PathBuf {
        support_dir().join("settings.json")
    }
    /// From disk; damaged settings are put aside, not overwritten.
    pub fn load() -> Prefs {
        let p = Self::path();
        let Ok(s) = std::fs::read_to_string(&p) else { return Prefs::default() };
        match serde_json::from_str::<Prefs>(&s) {
            // (what programs may do, as it was kept up to 0.5.0: read once, one program in a line from then on)
            Ok(x) => Prefs { agent_scopes: pn_commands::scopes::in_lines(&x.agent_scopes).unwrap_or(x.agent_scopes.clone()), ..x },
            Err(e) => {
                logw!("settings", "cannot read {}: {e}", p.display());
                let _ = sys::rename_new(&p, &pn_engine::job::free_path(&p.with_extension("damaged.json")));
                Prefs::default()
            }
        }
    }
    pub fn bytes(&self) -> Vec<u8> {
        serde_json::to_vec_pretty(self).unwrap_or_default()
    }
    /// With the device that would sound, for who looks without a window.
    fn here(mut self) -> Prefs {
        self.sounding = if self.audio_device.is_empty() { pn_audio::Player::devices().first().map(|d| d.uid.clone()).unwrap_or_default() } else { self.audio_device.clone() };
        self
    }
    /// Identifier of the output device that the offset is shown for.
    pub fn output(&self) -> &str {
        if self.sounding.is_empty() { &self.audio_device } else { &self.sounding }
    }
    pub fn offset(&self, uid: &str) -> f64 {
        self.audio_offsets.get(uid).copied().unwrap_or(0.0)
    }
    pub fn set_offset(&mut self, uid: &str, ms: f64) {
        match ms {
            0.0 => self.audio_offsets.remove(uid),
            _ => self.audio_offsets.insert(uid.into(), ms),
        };
    }
    /// Levels of the picture on a display: its own, else those of all.
    pub fn levels(&self, display: &str) -> u8 {
        self.monitor_levels_of.get(display).copied().unwrap_or(self.monitor_levels)
    }
    /// 0: as the others.
    pub fn set_levels(&mut self, display: &str, levels: u8) {
        match levels {
            0 => self.monitor_levels_of.remove(display),
            x => self.monitor_levels_of.insert(display.into(), x.min(2)),
        };
    }
    /// The picture on a display has its rate changed for it.
    pub fn matches_rate(&self, display: &str) -> bool {
        self.monitor_rate_of.get(display).copied().unwrap_or(self.monitor_rate) == 1
    }
    pub fn set_rate(&mut self, display: &str, rate: u8) {
        match rate == self.monitor_rate {
            true => self.monitor_rate_of.remove(display),
            false => self.monitor_rate_of.insert(display.into(), rate.min(1)),
        };
    }
    /// "" is the device's own pair.
    pub fn set_pair(&mut self, uid: &str, s: &str) {
        match pair_of(s) {
            None => self.audio_pairs.remove(uid),
            Some(p) => self.audio_pairs.insert(uid.into(), p),
        };
    }
    /// A pair of channels that the device has; of one that is not there it is not known.
    fn fits(uid: &str, v: &Val) -> std::result::Result<(), String> {
        let Val::S(s) = v else { return Ok(()) };
        let Some(d) = pn_audio::Player::devices().into_iter().find(|d| d.uid == uid) else { return Ok(()) };
        match pair_of(s) {
            Some(p) if p.iter().any(|c| *c > d.channels) => Err(format!("audio_outputs: '{}' has {} channels, not {s}", d.name, d.channels)),
            _ => Ok(()),
        }
    }
    /// Set one value by id ("ui_scale" or "app.ui_scale").
    pub fn set(&mut self, id: &str, v: &Value) -> std::result::Result<(), String> {
        let id = id.strip_prefix("app.").unwrap_or(id);
        // the offset, and the channels, of other devices than the one in use, by name or identifier
        if let ("audio_offset" | "audio_outputs", Value::Object(m)) = (id, v) {
            let d = find(id).ok_or(id)?;
            for (name, x) in m {
                let x = d.parse(x)?;
                let uid = device(name).ok_or_else(|| format!("{id}: no output device '{name}'. Devices: {}", known_devices().iter().map(|x| x.1).collect::<Vec<_>>().join(", ")))?;
                match x {
                    Val::N(x) => self.set_offset(&uid, x as f64),
                    Val::S(s) => {
                        Self::fits(&uid, &Val::S(s.clone()))?;
                        self.set_pair(&uid, &s)
                    }
                }
            }
            return Ok(());
        }
        // of single displays, by name; "auto": as the others
        if let ("monitor_levels" | "monitor_rate", Value::Object(m)) = (id, v) {
            let rate = id == "monitor_rate";
            let d = find(id).ok_or(id)?;
            for (name, x) in m {
                let Val::N(x) = d.parse(x)? else { continue };
                let keys: Vec<String> = match self.displays.iter().filter(|d| d.1.eq_ignore_ascii_case(name) || d.0.eq_ignore_ascii_case(name)).map(|d| d.1.clone()).collect::<Vec<_>>() {
                    // (one that is not connected now can be forgotten)
                    v if v.is_empty() && if rate { self.monitor_rate_of.contains_key(name) } else { self.monitor_levels_of.contains_key(name) } => vec![name.clone()],
                    v => v,
                };
                if keys.is_empty() {
                    let all = self.displays.iter().map(|d| d.0.as_str()).collect::<Vec<_>>().join(", ");
                    return Err(format!("{id}: no display '{name}' is connected. Displays: {}", if all.is_empty() { "known only while the window is open" } else { &all }));
                }
                for k in keys {
                    if rate { self.set_rate(&k, x as u8) } else { self.set_levels(&k, x as u8) }
                }
            }
            return Ok(());
        }
        let d =
            find(id).ok_or_else(|| format!("no setting '{id}'. Settings: {}", DEFS.iter().map(|d| d.id).collect::<Vec<_>>().join(", ")))?;
        let x = d.parse(v)?;
        // what cannot be read would be no limit
        if let (Val::S(s), "agent_scopes" | "agent_folders") = (&x, d.id) {
            let (a, b) = if d.id == "agent_scopes" { (s.as_str(), "") } else { ("", s.as_str()) };
            pn_commands::scopes::Limits::parse(a, b).map_err(|e| format!("{}: {e:#}", d.id))?;
        }
        if let (Val::S(s), "osc_hosts") = (&x, d.id) {
            pn_commands::control::osc::Place::parse(0, s).map_err(|e| format!("osc_hosts: {e:#}"))?;
        }
        if d.id == "audio_outputs" {
            Self::fits(self.output(), &x)?
        }
        // (kept with one program in a line: no name is cut out of a text)
        let x = match x {
            Val::S(s) if d.id == "agent_scopes" => Val::S(pn_commands::scopes::in_lines(&s).unwrap_or(s)),
            x => x,
        };
        (d.set)(self, x);
        Ok(())
    }
    /// Language chosen; None = the system's.
    pub fn lang(&self) -> Option<Lang> {
        LANGUAGES.get(self.language as usize).copied().flatten()
    }
    pub fn surround(&self, t: &Theme) -> Color {
        [t.bg_black, t.bg_surround, t.surround_10, t.surround_18, t.checker_0][(self.surround as usize).min(4)]
    }
    /// Make the interface look as the settings say; true when something changed. `real`: the application, which follows the system's language
    /// when none is chosen.
    pub fn apply(&self, ui: &mut Ui, page: Page, real: bool) -> bool {
        let before = (ui.opts, pn_ui::i18n::lang());
        if let Some(l) = self.lang().or_else(|| real.then(system_language)) {
            pn_ui::i18n::set_lang(l);
        }
        ui.opts.theme.neutral = self.neutral_accent == 2 || (self.neutral_accent == 1 && page == Page::Color);
        // colour is judged beside what is dark and grey
        ui.opts.light = match self.theme {
            _ if matches!(page, Page::Color | Page::Photo) => Some(false),
            2 => None,
            x => Some(x == 1),
        };
        ui.opts.contrast = match self.contrast {
            0 => None,
            x => Some(x == 1),
        };
        ui.opts.reduced_motion = match self.reduce_motion {
            0 => None,
            x => Some(x == 1),
        };
        // compact: what is around the letters is smaller, the letters are as large as they were
        ui.opts.scale = self.ui_scale * self.around();
        ui.opts.letters = 1.0 / self.around();
        let changed = before != (ui.opts, pn_ui::i18n::lang());
        if changed {
            ui.relayout();
        }
        changed
    }
    /// How large rows, controls and what is between them are beside the interface size (density).
    pub fn around(&self) -> f32 {
        if self.density == 1 { 0.9 } else { 1.0 }
    }
    /// What sound is played and recorded with, but for the device itself (they know when nothing changes).
    /// Which restore points stay is the Mac's.
    fn keeping(&self) -> pn_commands::versions::Keeping {
        let n = |x: u32| x as usize;
        let sets = pn_model::backups::Sets { newest: n(self.points_newest), hours: n(self.points_hours), days: n(self.points_days), weeks: n(self.points_weeks) };
        pn_commands::versions::Keeping { every: self.point_minutes.max(1) as u64 * 60, sets }
    }
    pub fn apply_keeping(&self) {
        pn_commands::versions::set_keeping(self.keeping())
    }
    /// What programs may do at all. (A file that somebody wrote by hand and that cannot be read limits to nothing.)
    pub fn apply_limits(&self, app: &pn_commands::App) {
        self.apply_keeping();
        if app.set_limits(&self.agent_scopes, &self.agent_folders).is_err() {
            let _ = app.set_limits("none", "");
        }
        app.doors.set(&self.doors());
        app.updates.allow(self.updates);
    }
    /// What the person has switched on.
    pub fn doors(&self) -> Vec<pn_commands::doors::Door> {
        pn_commands::doors::ALL.into_iter().filter(|d| find(d.id()).is_some_and(|x| (x.get)(self) == Val::N(1.0))).collect()
    }
    pub fn apply_sound(&self, app: &pn_commands::App) {
        app.engine.sound.set_offsets(self.audio_offsets.clone());
        app.engine.sound.set_outputs(self.audio_buffer, self.audio_pairs.clone());
        app.engine.voice.set_input(&self.audio_input)
    }
    /// Without a window.
    fn store(&self) -> Result<()> {
        write_atomic(&Prefs::path(), &self.bytes())
    }
    /// Settings that live outside the interface.
    pub fn apply_engine(&self) {
        let auto = auto_memory();
        pn_media::cache::set_budget(if self.memory_gb > 0.0 { (self.memory_gb as f64 * (1u64 << 30) as f64) as u64 } else { auto });
        set_cache_dir((!self.cache_dir.is_empty()).then(|| abs_path(&self.cache_dir)));
    }
}
impl Def {
    /// This version has what it is for (`pn_commands::doors`).
    pub fn there(&self) -> bool {
        !pn_commands::doors::held_setting(self.id)
    }
    /// As a command reads and writes it.
    pub fn value(&self, p: &Prefs) -> Value {
        match (self.get)(p) {
            Val::S(s) => s.into(),
            Val::N(v) if self.kind == ParamKind::Bool => (v > 0.5).into(),
            Val::N(v) => match self.choices.get(v as usize) {
                Some(c) => c.0.into(),
                None => pn_model::params::num(v),
            },
        }
    }
    fn json(&self, p: &Prefs) -> Value {
        let mut o = serde_json::json!({"id": self.id, "name": self.en, "name_zh": self.zh, "group": self.group, "value": self.value(p), "default": self.value(&Prefs::default()), "consent": self.consent});
        if !self.choices.is_empty() {
            o["choices"] = self.choices.iter().map(|c| c.0).collect()
        } else if self.kind == ParamKind::Choice {
            // the devices that are connected: a name does as well
            let d = offered(self.id, p);
            o["choices"] = d.iter().map(|x| x.0).collect();
            o["names"] = d.iter().map(|x| x.1).collect();
            if self.id == "audio_device" {
                o["devices"] = there().0.iter().map(|d| serde_json::json!({"id": d.uid, "name": d.name, "channels": d.channels, "rate": d.rate, "latency_ms": (d.latency * 1e4).round() / 10.0, "default": d.is_default, "outputs": pair_text(p.audio_pairs.get(&d.uid).copied())})).collect()
            }
        } else if matches!(self.kind, ParamKind::Float | ParamKind::Int) {
            o["range"] = serde_json::json!([self.range.0, self.range.1])
        }
        if !self.unit.is_empty() {
            o["unit"] = self.unit.into()
        }
        if self.id == "monitor_levels" {
            // what each display gets, and whether it says so itself
            let of = |k: &str| self.choices[(p.levels(k) as usize).min(2)].0;
            o["displays"] = p.displays.iter().map(|d| serde_json::json!({"name": d.0, "levels": of(&d.1), "own": p.monitor_levels_of.contains_key(&d.1)})).collect();
            let gone: Vec<Value> = p.monitor_levels_of.keys().filter(|k| !p.displays.iter().any(|d| d.1 == **k)).map(|k| serde_json::json!({"name": k, "levels": of(k), "own": true, "connected": false})).collect();
            if let (Some(a), false) = (o["displays"].as_array_mut(), gone.is_empty()) {
                a.extend(gone)
            }
        }
        if self.id == "monitor_rate" {
            o["displays"] = p.displays.iter().map(|d| serde_json::json!({"name": d.0, "rate": MONITOR_RATES[p.matches_rate(&d.1) as usize].0})).collect();
        }
        if self.id == "audio_outputs" {
            o["device"] = p.output().into()
        }
        if self.id == "audio_offset" {
            // positive: the sound of the device comes late and the picture waits for it
            o["device"] = p.output().into();
            o["devices"] = p.audio_offsets.iter().map(|(k, v)| (k.clone(), Value::from(*v))).collect::<serde_json::Map<_, _>>().into()
        }
        o
    }
}
pub fn list(p: &Prefs) -> Vec<Value> {
    DEFS.iter().map(|d| d.json(p)).collect()
}
/// Several settings, all of them or none.
pub fn set_all(p: &Prefs, values: &serde_json::Map<String, Value>) -> Result<Prefs> {
    let mut p = p.clone();
    for (k, v) in values {
        p.set(k, v).map_err(|e| anyhow!("{e}"))?
    }
    Ok(p)
}
/// Takes what only the person decides about from `old`; true when that changed something.
pub fn keep_theirs(p: &mut Prefs, old: &Prefs) -> bool {
    let mut kept = false;
    for d in DEFS.iter().filter(|d| d.consent) {
        if (d.get)(p) != (d.get)(old) {
            (d.set)(p, (d.get)(old));
            kept = true
        }
    }
    kept
}
/// The settings as `prefs` reads and sets them: of the window while there is one, else of the file.
struct Keeper(std::sync::Weak<pn_commands::App>);
impl pn_commands::tools::prefs::PrefsHost for Keeper {
    fn list(&self) -> Result<Vec<Value>> {
        // here, not in the window: it takes a moment the first time
        list_devices();
        let app = self.0.upgrade().context("the application is closing")?;
        let window = app.ui.read().clone();
        match window {
            Some(u) => Ok(u.control("prefs", &serde_json::json!({}))?["settings"].as_array().cloned().unwrap_or_default()),
            None => Ok(list(&Prefs::load().here())),
        }
    }
    fn set(&self, values: &serde_json::Map<String, Value>) -> Result<()> {
        let app = self.0.upgrade().context("the application is closing")?;
        let window = app.ui.read().clone();
        match window {
            Some(u) => u.control("prefs", &serde_json::json!({"values": values})).map(drop),
            None => {
                // (the recent projects were in this file: they have one of their own)
                app.recent.list();
                let p = set_all(&Prefs::load().here(), values)?;
                p.store()?;
                p.apply_engine();
                p.apply_sound(&app);
                p.apply_limits(&app);
                if p.audio_device != app.engine.sound.device() {
                    app.engine.sound.set_device(&p.audio_device)
                }
                Ok(())
            }
        }
    }
    fn keymap(&self, a: &Value) -> Result<Value> {
        let app = self.0.upgrade().context("the application is closing")?;
        let window = app.ui.read().clone();
        match window {
            Some(u) => u.control("keymap", a),
            None => {
                let (p, o) = crate::keymap::call(&Prefs::load().here(), a)?;
                if let Some(p) = p {
                    app.recent.list();
                    p.store()?
                }
                Ok(o)
            }
        }
    }
    fn needs_consent(&self, id: &str) -> bool {
        find(id.strip_prefix("app.").unwrap_or(id)).is_some_and(|d| d.consent)
    }
}
/// The settings become a command.
pub fn install(app: &std::sync::Arc<pn_commands::App>) {
    Prefs::load().apply_limits(app);
    *app.prefs.write() = Some(std::sync::Arc::new(Keeper(std::sync::Arc::downgrade(app))));
}
/// The values of the setting `language`, as the file keeps them (append only).
pub const LANGUAGES: [Option<Lang>; 8] = [None, Some(Lang::Zh), Some(Lang::En), Some(Lang::Ja), Some(Lang::Ko), Some(Lang::Es), Some(Lang::Fr), Some(Lang::De)];
/// The value of the setting that chooses a language.
pub fn language_value(l: Lang) -> u8 {
    LANGUAGES.iter().position(|x| *x == Some(l)).unwrap_or(0) as u8
}
/// Language of the system, read once: the first of the languages that the person put in order in System Settings (for all applications, or for Pounce)
/// that Pounce speaks.
pub fn system_language() -> Lang {
    static L: std::sync::OnceLock<Lang> = std::sync::OnceLock::new();
    *L.get_or_init(|| {
        if let Some(l) = std::env::var("POUNCE_LANG").ok().and_then(|l| Lang::parse(&l)) {
            return l;
        }
        first_spoken(&pn_ui::shell::languages().join(","))
    })
}
/// The first language of a list (as `defaults read -g AppleLanguages` prints it, or with commas) that the interface has; English when none.
pub fn first_spoken(list: &str) -> Lang {
    list.split(|c: char| matches!(c, '(' | ')' | ',' | '"') || c.is_whitespace()).filter(|t| !t.is_empty()).find_map(Lang::parse).unwrap_or(Lang::En)
}

/// Names live as long as the program; there are a handful.
fn keep(s: &str) -> &'static str {
    use std::sync::Mutex;
    static K: Mutex<std::collections::BTreeSet<&'static str>> = Mutex::new(std::collections::BTreeSet::new());
    let mut k = K.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(x) = k.get(s) {
        return x;
    }
    let x: &'static str = Box::leak(s.to_string().into_boxed_str());
    k.insert(x);
    x
}
/// Devices that are there now, asked at once (commands).
fn known_devices() -> Vec<(String, &'static str)> {
    pn_audio::Player::devices().into_iter().map(|d| (d.uid, keep(&d.name))).collect()
}
/// Identifier of an output device by its identifier or name.
fn device(name: &str) -> Option<String> {
    known_devices().into_iter().find(|d| d.0 == name || d.1.eq_ignore_ascii_case(name)).map(|d| d.0)
}
/// Identifier of the output device that would sound, as far as it is listed: the chosen one, else the system's.
pub fn would_sound(p: &Prefs) -> String {
    if p.audio_device.is_empty() { devices().get(1).map(|d| d.0.to_string()).unwrap_or_default() } else { p.audio_device.clone() }
}
/// Output devices (identifier, name), the system's choice first.
fn devices() -> Vec<(&'static str, &'static str)> {
    offered("audio_device", &Prefs::default())
}
/// What a setting can be that is a matter of the devices that are connected: (value, name).
fn offered(id: &str, p: &Prefs) -> Vec<(&'static str, &'static str)> {
    let (out, inp) = &*there();
    let mut v = vec![("", if id == "audio_outputs" { pick("Automatic", "自动") } else { pick("System default", "系统默认") })];
    match id {
        "audio_input" => v.extend(inp.iter().map(|d| (keep(&d.uid), keep(&d.name)))),
        "audio_outputs" => {
            let n = out.iter().find(|d| d.uid == p.output()).map_or(2, |d| d.channels.clamp(2, 64));
            let mut pairs: Vec<[u32; 2]> = (1..n).step_by(2).map(|a| [a, a + 1]).collect();
            if n == 2 {
                pairs.push([2, 1])
            }
            // another one that was set by a command
            pairs.extend(p.audio_pairs.get(p.output()).filter(|x| !pairs.contains(x)).copied().into_iter().collect::<Vec<_>>());
            v.extend(pairs.into_iter().map(|x| (keep(&pair_text(Some(x))), keep(&format!("{}–{}", x[0], x[1])))))
        }
        _ => v.extend(out.iter().map(|d| (keep(&d.uid), keep(&d.name)))),
    }
    v
}
/// Output and input devices.
type There = (Vec<pn_audio::device::DeviceInfo>, Vec<pn_audio::device::input::InputInfo>);
/// The devices that are there, listed on another thread, at most every two seconds.
fn there() -> std::sync::Arc<There> {
    there_at(false)
}
/// The same for a command: the first time it waits for the list.
fn list_devices() {
    there_at(true);
}
fn there_at(now: bool) -> std::sync::Arc<There> {
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    static L: Mutex<Option<(Instant, Arc<There>)>> = Mutex::new(None);
    let ask = || Arc::new((pn_audio::Player::devices(), pn_audio::device::input::inputs()));
    let mut l = L.lock().unwrap_or_else(|e| e.into_inner());
    match &mut *l {
        None if now => *l = Some((Instant::now(), ask())),
        x if x.as_ref().is_none_or(|x| x.0.elapsed() > Duration::from_secs(2)) => {
            let old = x.take().map(|x| x.1).unwrap_or_default();
            *x = Some((Instant::now(), old));
            sys::spawn("pounce.devices", sys::Qos::Utility, move || {
                let v = ask();
                if let Some(x) = &mut *L.lock().unwrap_or_else(|e| e.into_inner()) {
                    x.1 = v
                }
            });
        }
        _ => {}
    }
    l.as_ref().map(|x| x.1.clone()).unwrap_or_default()
}
/// The settings as the parameter component sees them.
struct Rows {
    /// Those that are shown.
    at: Vec<usize>,
    vals: Vec<Val>,
    text: Vec<String>,
    addrs: Vec<String>,
    choices: Vec<Vec<Choice<'static>>>,
    /// What the offset means, with the name of the device.
    help: &'static str,
    acts: Vec<(usize, ParamAct)>,
}
impl Rows {
    fn new(p: &Prefs, max_scale: f32) -> Rows {
        let index = |d: &Def, v: Val| match v {
            Val::S(u) if d.kind == ParamKind::Choice => Val::N(offered(d.id, p).iter().position(|x| x.0 == u).unwrap_or(0) as f32),
            v => v,
        };
        let vals: Vec<Val> = DEFS.iter().map(|d| index(d, (d.get)(p))).collect();
        let text = vals.iter().map(|v| if let Val::S(s) = v { s.clone() } else { String::new() }).collect();
        let choices = DEFS
            .iter()
            .map(|d| {
                if d.kind == ParamKind::Choice && d.choices.is_empty() {
                    return offered(d.id, p).iter().map(|v| Choice::new(v.0, v.1)).collect();
                }
                let c = d.choices.iter().enumerate().map(|(i, c)| {
                    let small = d.id == "ui_scale" && SCALES[i] > max_scale;
                    // (keys of one's own come to be by changing one, not by choosing)
                    let none = d.id == "shortcuts" && i + 1 == d.choices.len() && crate::keysets::of(&p.keys) != i;
                    let why = if small { Some("prefs.scale_small") } else { none.then_some("prefs.no_own_keys") };
                    Choice::new(c.0, pick(c.1, c.2)).reason(why.map(|w| tr(w).text))
                });
                c.collect()
            })
            .collect();
        let name = devices().iter().find(|d| !d.0.is_empty() && d.0 == p.output()).map_or(tr("prefs.offset_device").text, |d| d.1);
        let help = keep(&pn_ui::i18n::trf("prefs.offset_help", &[("d", name)]));
        let at = (0..DEFS.len()).filter(|i| DEFS[*i].there()).collect();
        Rows { at, help, vals, text, addrs: DEFS.iter().map(|d| format!("app.{}", d.id)).collect(), choices, acts: vec![] }
    }
}
impl ParamSource for Rows {
    fn count(&self) -> usize {
        self.at.len()
    }
    fn desc(&self, i: usize) -> ParamDesc<'_> {
        let i = self.at[i];
        let d = &DEFS[i];
        let def = match (d.get)(&Prefs::default()) {
            Val::N(v) => v,
            Val::S(_) => 0.0,
        };
        let mut p = ParamDesc::new(d.id, d.name(), d.kind).def(def).range(d.range.0, d.range.1).unit(crate::params::look::unit(d.unit)).group(d.group);
        p.choices = &self.choices[i];
        p.preview = previews(d.id);
        if d.id == "audio_offset" {
            p.help = self.help;
        }
        p
    }
    fn value(&self, i: usize) -> ParamVal<'_> {
        let i = self.at[i];
        let v = if let Val::N(v) = self.vals[i] { [v, 0.0, 0.0, 0.0] } else { [0.0; 4] };
        if DEFS[i].id == "memory_gb" && v[0] <= 0.0 {
            // chosen by itself: the amount that is in use
            let now = auto_memory() as f32 / (1u64 << 30) as f32;
            return ParamVal { v: [now, 0.0, 0.0, 0.0], source: Source::Auto, text: &self.text[i], addr: &self.addrs[i], ..Default::default() };
        }
        ParamVal { v, text: &self.text[i], addr: &self.addrs[i], ..Default::default() }
    }
    fn act(&mut self, i: usize, act: ParamAct) {
        self.acts.push((self.at[i], act));
    }
    // what a switch lets in is said where it is thrown
    fn note(&self, i: usize) -> &'static str {
        lets(DEFS[self.at[i]].id)
    }
    fn group_name(&self, g: &str) -> String {
        GROUPS.iter().find(|e| e.0 == g).map_or(g, |e| pick(e.1, e.2)).into()
    }
    fn group_addr(&self, g: &str) -> String {
        format!("app/{g}")
    }
}
/// What a setting lets in, in a sentence of the language that is shown; empty: nothing.
pub fn lets(id: &str) -> &'static str {
    let (en, zh) = match pn_commands::doors::Door::of(id) {
        Some(d) => d.lets(),
        None if id == "osc_hosts" => pn_commands::doors::NETWORK_LETS,
        None => return "",
    };
    pick(en, zh)
}
/// Largest interface size for a window (8.3).
pub fn max_scale(ui: &Ui) -> f32 {
    let (s, k) = (ui.size(), ui.opts.scale);
    ((s.x * k) / 1180.0).min((s.y * k) / 720.0) * ui.opts.letters
}
/// Memory for frames when the person has not said how much.
fn auto_memory() -> u64 {
    (sys::physical_memory() / 4).clamp(1 << 30, 24 << 30)
}
/// Body of the Inspector while the application is selected: draws into the current flow (inside the Inspector's scroll area).
pub fn body(ui: &mut Ui, s: &mut Session) {
    let max = max_scale(ui);
    let mut rows = Rows::new(&s.prefs, max);
    let find = s.win.prefs_find.clone();
    ui.scope("app", |ui| {
        about(ui, s);
        crate::guide::section(ui, s);
        crate::settings_presets::section(ui, s);
        PropertyGrid::new("settings").filter(&find).show(ui, &mut rows);
        for (i, a) in std::mem::take(&mut rows.acts) {
            act(ui, s, &DEFS[i], a);
        }
        privacy(ui);
        crate::recipes::section(ui, s);
        crate::plugs::section(ui, s);
        crate::nets::section(ui, s);
        crate::voices::section(ui, s);
        crate::providers::section(ui, s);
        crate::keyboard::section(ui, s);
        crate::ingest_presets::section(ui, s);
        crate::workspaces::section(ui, s);
        crate::surfaces::section(ui, s);
        crate::calibrate::section(ui, s);
        crate::outside::sections(ui, s);
        crate::live::section(ui, s);
        crate::cards::section(ui, s);
        crate::video_out::section(ui, s);
        crate::macros::section(ui, s);
        crate::updates::section(ui, s);
        crate::manual::section(ui, s);
    });
}
/// What the network sees of Pounce: nothing. The hosts are those of the list that the buttons have their pages from.
fn privacy(ui: &mut Ui) {
    let t = ui.theme;
    if !Section::new(tr("prefs.privacy")).addr("app/privacy").persist("app/privacy").show(ui).open {
        return;
    }
    let pad = |ui: &mut Ui, key: &'static str, c: Color| {
        let text = tr(key).text;
        let w = ui.avail().w - 20.0;
        let h = ui.draw.text.wrap(text, T11, w).height;
        let r = ui.alloc_fill(h + 8.0);
        let r = rect(r.x + 10.0, r.y + 4.0, w, h);
        Label::new(text).wrap(0).color(c).at(r).show(ui);
        ui.node(pn_ui::prelude::Id::NONE, key, r, Role::Text, text, |_| {});
    };
    ui.scope("privacy", |ui| {
        pad(ui, "prefs.no_network", t.text_1);
        pad(ui, "prefs.units", t.text_1);
        pad(ui, "prefs.assistant", t.text_1);
        if !crate::providers::held() {
            pad(ui, "prefs.providers", t.text_1);
        }
        pad(ui, "prefs.pages", t.text_3);
        for h in pn_engine::looks::hosts() {
            let r = ui.alloc_fill(20.0);
            let mut l = rect(r.x + 10.0, r.y, r.w - 20.0, r.h);
            let vendor = l.cut_l(72.0);
            ui.draw.text_in(vendor, h.vendor, T11, t.text_3, Align::Left);
            ui.draw.text_elided(l, h.host, T11, t.text_2, Align::Left, Elide::Middle);
            ui.node(pn_ui::prelude::Id::NONE, h.host, r, Role::Text, h.host, |n| {
                n.value(h.vendor);
            });
        }
        pad(ui, "prefs.releases", t.text_3);
        pad(ui, "prefs.maps", t.text_3);
        ui.space(6.0);
    });
}
/// Settings that are seen at once are shown while the pointer is on an entry; everything else waits for the choice.
fn previews(id: &str) -> bool {
    matches!(id, "theme" | "surround" | "neutral_accent" | "contrast")
}
fn act(ui: &mut Ui, s: &mut Session, d: &Def, a: ParamAct) {
    let mut p = s.prefs.clone();
    match a {
        ParamAct::Set { v, .. } if d.kind == ParamKind::Choice && d.choices.is_empty() => {
            let key = offered(d.id, &p).get(v[0].max(0.0) as usize).map_or("", |x| x.0);
            (d.set)(&mut p, Val::S(key.into()))
        }
        ParamAct::Set { v, phase, .. } => {
            (d.set)(&mut p, Val::N(v[0].clamp(d.range.0.min(0.0), d.range.1.max(d.choices.len() as f32))));
            // an offset takes effect when the hand lets go: every step would start the sound again
            if (previews(d.id) || d.id == "audio_offset") && matches!(phase, EditPhase::Begin | EditPhase::Change | EditPhase::Cancel) {
                s.show_prefs(p);
                ui.relayout();
                return;
            }
        }
        ParamAct::Text { s: t, .. } => {
            if let Err(e) = p.set(d.id, &Value::from(t)) {
                s.toast(ui, Toast::new(ToastKind::Error, e));
                return;
            }
        }
        ParamAct::Reset => (d.set)(&mut p, (d.get)(&Prefs::default())),
        other => {
            ui.post(crate::params::ParamRequest { addr: format!("app.{}", d.id), act: other });
            return;
        }
    }
    s.set_prefs(p);
    ui.relayout();
}
/// Mark, wordmark and version (1.2: the third and last place of the mark).
fn about(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    if s.win.show_about {
        ui.bring_section("app/about");
    }
    let o = Section::new(tr("prefs.about")).addr("app/about").persist("app/about").closed(true).show(ui);
    if s.win.show_about {
        s.win.show_about = false;
        let r = o.resp.rect;
        ui.reveal(rect(r.x, r.y, r.w, 250.0));
    }
    if !o.open {
        return;
    }
    let r = ui.alloc_fill(188.0);
    ui.draw.icon(rect(r.cx() - 48.0, r.y + 24.0, 96.0, 96.0), "pounce", 96.0, t.accent);
    wordmark(ui, rect(r.cx() - 40.0, r.y + 128.0, 80.0, 24.0), t.text_1);
    let v = pn_ui::i18n::trf("prefs.version", &[("v", env!("CARGO_PKG_VERSION"))]);
    ui.draw.text_in(rect(r.x, r.y + 160.0, r.w, 16.0), &v, T11, t.text_3, Align::Center);
    let r = ui.alloc_fill(32.0);
    let name = tr("prefs.licences");
    let w = (ui.draw.text.width(name.text, T11.weight(500)) + 28.0).min(r.w - 20.0);
    let files = licences();
    let none = files.is_none().then(|| tr("prefs.licences_none").text);
    if Button::new(name).ghost().at(rect(r.cx() - w * 0.5, r.y + 2.0, w, 24.0)).tip(tr("prefs.licences_tip").text).unavailable(none).show(ui).clicked
        && let Some(f) = files
    {
        ui.plat.open_text(f)
    }
}
/// What a licence says of Pounce and of what it is made of (both of them lie in its bundle, and beside the sources that it is built from).
const LICENCES: [&str; 2] = ["LICENSE", "THIRD-PARTY-LICENSES.md"];
fn licences() -> Option<&'static [PathBuf]> {
    static AT: std::sync::OnceLock<Option<Vec<PathBuf>>> = std::sync::OnceLock::new();
    let find = || {
        let exe = std::env::current_exe().ok()?;
        let bundle = exe.parent()?.parent()?.join("Resources");
        let all = std::iter::once(bundle).chain(exe.ancestors().skip(1).map(std::path::Path::to_path_buf));
        all.map(|d| LICENCES.map(|n| d.join(n))).find(|f| f.iter().all(|f| f.is_file())).map(Vec::from)
    };
    AT.get_or_init(find).as_deref()
}
/// The wordmark of 1.2 in a box of the proportions 80 × 24.
pub fn wordmark(ui: &mut Ui, r: Rect, c: Color) {
    const STROKE: &str = "M 2.5 19 L 2.5 5 M 2.5 5 L 7.25 5 C 9.597 5 11.5 6.903 11.5 9.25 C 11.5 11.597 9.597 13.5 7.25 13.5 L 2.5 13.5 M 24 14 C 24 16.761 21.761 19 19 19 C 16.239 19 14 16.761 14 14 C 14 11.239 16.239 9 19 9 C 21.761 9 24 11.239 24 14 M 28.2 9 L 28.2 14.6 C 28.2 17.03 30.17 19 32.6 19 C 35.03 19 37 17.03 37 14.6 L 37 9 M 37 14.6 L 37 19 M 42 19 L 42 9 M 42 13.4 C 42 10.97 43.97 9 46.4 9 C 48.83 9 50.8 10.97 50.8 13.4 L 50.8 19 M 62.946 10.284 C 60.944 8.482 57.874 8.589 56.003 10.527 C 54.132 12.464 54.132 15.536 56.003 17.473 C 57.874 19.411 60.944 19.518 62.946 17.716 M 67.6 14 L 77.4 14 M 77.4 14 C 77.4 11.639 75.749 9.6 73.44 9.109 C 71.13 8.618 68.792 9.81 67.832 11.966 C 66.872 14.123 67.551 16.657 69.461 18.045 C 71.371 19.433 73.991 19.295 75.746 17.716";
    let k = r.h / 24.0;
    let w = 2.0 * k;
    let at = |x: f32, y: f32| vec2(r.x + x * k, r.y + y * k);
    let mut pos = at(0.0, 0.0);
    let mut it = STROKE.split(' ');
    while let Some(op) = it.next() {
        let mut p = || at(it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0), it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0));
        match op {
            "M" => pos = p(),
            "L" => {
                let q = p();
                ui.draw.line(pos, q, w, c);
                pos = q;
            }
            "C" => {
                let (a, b, q) = (p(), p(), p());
                ui.draw.bezier([pos, a, b, q], w, c, c);
                pos = q;
            }
            _ => {}
        }
    }
    ui.draw.slit(at(19.0, 14.0), 4.05 * k, 6.4 * k, c, None);
    ui.node(pn_ui::prelude::Id::NONE, "wordmark", r, Role::Image, "Pounce", |_| {});
}

#[cfg(test)]
mod tests {
    use super::*;
    /// (core-backups) How often a restore point is made and which stay are settings of this Mac, by the command as by the window, in both languages; the
    /// last word holds, also in what is read again.
    #[test]
    fn restore_points_are_kept_as_they_are_set() {
        use pn_commands::versions::{Keeping, keeping};
        let _home = pn_base::Home::new();
        let app = pn_commands::App::new(pn_engine::Engine::new());
        install(&app);
        assert_eq!(Prefs::load().keeping(), Keeping::default());
        let call = |a: serde_json::Value| app.call(&pn_commands::Ctx::none(), "prefs", a);
        // (it is the Mac's, so another test of this process may set it at the same moment)
        let applies = |f: &dyn Fn(), want: Keeping| assert!((0..100).any(|_| { f(); keeping() == want }), "{:?}, not {want:?}", keeping());
        let set = || {
            call(json!({"op": "reset", "keys": ["points_newest"]})).unwrap();
            call(json!({"op": "set", "values": {"point_minutes": 30, "points_newest": 3, "points_hours": 5, "points_days": 2, "points_weeks": 0}})).unwrap();
        };
        let want = Keeping { every: 1800, sets: pn_model::backups::Sets { newest: 3, hours: 5, days: 2, weeks: 0 } };
        applies(&set, want);
        // in the file, and from it
        applies(&|| Prefs::default().apply_keeping(), Keeping::default());
        applies(&|| { Prefs::load().apply_limits(&app); }, want);
        // what cannot be is refused whole, with its range, and nothing of it is kept
        for (k, v, why) in [
            ("point_minutes", json!(0), "1 – 240"),
            ("points_newest", json!(0), "1 – 500"),
            ("points_hours", json!(100_000), "0 – 336"),
            ("points_days", json!(-1), "0 – 366"),
            ("points_weeks", json!(1.5), "whole"),
        ] {
            let e = format!("{:#}", call(json!({"op": "set", "values": {"points_newest": 9, k: v}})).err().unwrap_or_else(|| panic!("{k}")));
            assert!(e.contains(why), "{k}: {e}");
            assert_eq!(Prefs::load().keeping(), want, "{k}");
            applies(&|| { Prefs::load().apply_limits(&app); }, want);
        }
        // an agent does not decide how much of the person's work is kept
        let e = format!("{:#}", app.call(&pn_commands::Ctx { actor: "agent:t", ..pn_commands::Ctx::none() }, "prefs", json!({"op": "set", "values": {"points_days": 0}})).err().unwrap());
        assert!(e.contains("person at this Mac") && Prefs::load().keeping() == want, "{e}");
        // in both languages, with their unit
        for id in ["point_minutes", "points_newest", "points_hours", "points_days", "points_weeks"] {
            let d = find(id).unwrap();
            assert!(d.zh.chars().any(|c| c as u32 > 0x2E80) && d.group == "storage" && d.consent, "{id}");
        }
        Prefs::default().apply_keeping();
    }
    use serde_json::json;
    /// Without a window (command line, MCP) the command keeps it for the device that would sound.
    #[test]
    fn the_offset_is_set_without_a_window() {
        let _home = pn_base::Home::new();
        let app = pn_commands::App::new(pn_engine::Engine::new());
        install(&app);
        let call = |v: Value| app.call(&pn_commands::Ctx { actor: "cli", ..pn_commands::Ctx::none() }, "prefs", v).map(|o| o.json);
        assert_eq!(call(json!({"op": "set", "values": {"audio_offset": 33}})).unwrap()["changed"]["audio_offset"], json!({"from": 0, "to": 33}));
        let v = call(json!({"op": "get", "keys": ["audio_offset"]})).unwrap()["settings"][0].clone();
        let uid = v["device"].as_str().unwrap();
        assert_eq!((&v["value"], &v["devices"][uid]), (&json!(33), &json!(33.0)), "{v}");
        assert_eq!(Prefs::load().audio_offsets.get(uid), Some(&33.0));
        assert!(call(json!({"op": "set", "values": {"audio_offset": 900}})).is_err());
        call(json!({"op": "reset", "keys": ["audio_offset"]})).unwrap();
        assert!(Prefs::load().audio_offsets.is_empty());
    }
    /// The offset belongs to the device: another device, another offset; the file keeps them by identifier.
    #[test]
    fn every_output_device_has_its_own_offset() {
        let mut p = Prefs { sounding: "AirPods-uid".into(), ..Default::default() };
        p.set("audio_offset", &json!(180)).unwrap();
        p.set("app.audio_offset", &json!("175.5 ms")).unwrap();
        assert_eq!((p.offset("AirPods-uid"), p.offset("Speakers-uid")), (175.5, 0.0));
        p.sounding = "Speakers-uid".into();
        let d = find("audio_offset").unwrap();
        assert_eq!(d.value(&p), json!(0));
        p.set("audio_offset", &json!(-40)).unwrap();
        assert_eq!(p.audio_offsets.len(), 2);
        let v = d.json(&p);
        assert_eq!((&v["value"], &v["device"], &v["unit"], &v["range"], &v["consent"]), (&json!(-40), &json!("Speakers-uid"), &json!("ms"), &json!([-500.0, 500.0]), &json!(false)));
        assert_eq!(v["devices"], json!({"AirPods-uid": 175.5, "Speakers-uid": -40.0}));
        // the chosen device until one sounds
        let q = Prefs { audio_device: "AirPods-uid".into(), sounding: String::new(), ..p.clone() };
        assert_eq!(q.offset(q.output()), 175.5);
        // kept, without what is only known now
        let back: Prefs = serde_json::from_slice(&p.bytes()).unwrap();
        assert_eq!((back.audio_offsets.clone(), back.sounding.as_str()), (p.audio_offsets.clone(), ""));
        assert!(!String::from_utf8(p.bytes()).unwrap().contains("sounding"));
        // out of range and unknown devices are refused, nothing is kept of it
        for bad in [json!(501), json!(-500.5), json!("soon"), json!({"No such device": 10})] {
            let was = p.clone();
            let m = json!({"audio_offset": bad});
            assert!(set_all(&p, m.as_object().unwrap()).is_err(), "{bad}");
            assert_eq!(p, was);
        }
        // 0 is none
        p.set("audio_offset", &json!(0)).unwrap();
        assert_eq!(p.audio_offsets.keys().collect::<Vec<_>>(), ["AirPods-uid"]);
    }
    #[test]
    fn what_is_the_persons_stays_with_the_person() {
        let old = Prefs::default();
        let mut p = set_all(&old, serde_json::json!({"language": "zh", "agent_rights": "allow", "agent_http": true, "autosave": false}).as_object().unwrap()).unwrap();
        assert!(keep_theirs(&mut p, &old));
        assert_eq!((p.language, p.agent_rights, p.agent_http, p.autosave), (1, 0, false, true));
        assert!(!keep_theirs(&mut p, &old));
        // a setting that does not fit leaves all of them
        assert!(set_all(&old, serde_json::json!({"language": "zh", "cache_gb": -4}).as_object().unwrap()).is_err());
        let v = list(&old);
        assert_eq!(v.len(), DEFS.len());
        let theirs: Vec<&str> = v.iter().filter(|x| x["consent"] == true).filter_map(|x| x["id"].as_str()).collect();
        assert_eq!(theirs, ["cache_dir", "autosave", "point_minutes", "points_newest", "points_hours", "points_days", "points_weeks", "agent", "agent_rights", "agent_record", "agent_scopes", "agent_folders", "agent_http", "agent_port", "control_surfaces", "osc", "osc_port", "osc_hosts", "scripts", "panels", "links", "hooks", "capture", "streams", "updates", "maps", "mcp_remote", "mcp_remote_port", "render_nodes", "render_folder"]);
        // what is read can be written back
        for x in &v {
            let m = serde_json::Map::from_iter([(x["id"].as_str().unwrap().to_string(), x["value"].clone())]);
            assert!(set_all(&old, &m).is_ok_and(|p| p == old), "{x}");
        }
        // files of the person and their shortcuts are not settings that are handed out
        assert!(!v.iter().any(|x| x["id"] == "recent" || x["id"] == "keys"));
    }
    #[test]
    fn every_setting_round_trips() {
        let mut p = Prefs::default();
        for d in DEFS {
            let v = (d.get)(&p);
            (d.set)(&mut p, v.clone());
            assert_eq!((d.get)(&p), v, "{}", d.id);
            assert!(GROUPS.iter().any(|g| g.0 == d.group), "{}", d.id);
        }
        assert_eq!(p, Prefs::default());
        assert_eq!(serde_json::from_slice::<Prefs>(&p.bytes()).unwrap(), p);
    }
    #[test]
    fn values_are_read_and_refused() {
        let mut p = Prefs::default();
        p.set("app.ui_scale", &json!("125 %")).unwrap();
        assert_eq!(p.ui_scale, 1.25);
        p.set("ui_scale", &json!("110")).unwrap();
        assert_eq!(p.ui_scale, 1.1);
        p.set("language", &json!("en")).unwrap();
        assert_eq!(p.language, 2);
        p.set("autosave", &json!(false)).unwrap();
        p.set("cache_gb", &json!("250 GB")).unwrap();
        assert!(!p.autosave && p.cache_gb == 250.0);
        assert!(p.set("cache_gb", &json!(5000)).unwrap_err().contains("5 – 1000 GB"));
        assert!(p.set("surround", &json!("pink")).unwrap_err().contains("dim"));
        assert!(p.set("nope", &json!(1)).unwrap_err().contains("ui_scale"));
    }
}
