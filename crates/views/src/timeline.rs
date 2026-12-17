//! Timeline panel (ui-spec 6): one surface on which everything is found by arithmetic, so that thousands of clips on a hundred tracks cost what is
//! visible. State of the view lives here and in `s.tl`; everything shown is read from the project, everything changed is a command.
mod badge;
mod bar;
mod clip;
mod drag;
pub(crate) mod drop;
pub mod film;
pub mod flag;
mod geom;
mod gfx;
pub(crate) use gfx::warm;
mod ghost;
pub mod hand;
mod head;
mod health;
mod hit;
mod input;
mod jobs;
mod kept;
pub mod keyrows;
mod keyrows_arms;
mod keyrows_input;
mod keyrows_paint;
mod keyrows_value;
mod keyrows_view;
mod lines;
mod links;
mod menu;
mod nav;
pub mod pace;
mod near;
mod pull;
mod ripple;
mod ruler;
mod snap;
mod solo;
mod tabs;
mod text;
mod tracks;
mod trans;
mod spectra;
mod storyline;
mod wave;

mod prelude {
    pub use crate::objects::*;
    pub use crate::session::*;
    pub use pn_base::*;
    pub use pn_model::{LabelColor, *};
    pub use pn_ui::i18n::Tr;
    pub use pn_ui::prelude::*;
    // names that several of them have
    pub use crate::objects::{Edge, schema_name};
    pub use pn_base::{Id, Rect, Vec2, rect, vec2};
    pub use pn_model::{Track, schemas};
    pub use std::collections::{HashMap, HashSet};
    pub use std::sync::Arc;
}
pub use clip::continuous;
pub use storyline::STRINGS as STORYLINE;
pub use drag::{delta_text, in_sync, linked, mods};
pub use ripple::{count, covers, kept, moves};
pub use solo::Soloed;
pub use drop::take_clips;
pub use head::automatic_name;
pub use trans::{Trans, bow};
use clip::{Cx, Vis};
use input::{blade_at, make_cx};
use drag::{Drag, What};
use geom::Geom;
use hit::Place;
use pn_ui::i18n::Entry;
use prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("tl.playhead", "Playhead", "播放头"),
    ("tl.in", "In", "入点"),
    ("tl.range", "Range", "范围"),
    ("tl.target_cut", "Next insert at the nearest cut", "最近切点的插入位置"),
    ("tl.out", "Out", "出点"),
    ("tl.in_to_out", "In to out", "入出点范围"),
    ("tl.own_start", "Own start", "原头"),
    ("tl.own_end", "Own end", "原尾"),
    ("tl.edge_head", "start", "头"),
    ("tl.beat", "Beat", "拍"),
    ("tl.edge_tail", "end", "尾"),
    ("tl.transition_edge", "Transition end", "转场端点"),
    ("tl.start", "Timeline start", "时间线开头"),
    ("tl.move", "Move", "移动"),
    ("tl.copy", "Duplicate", "复制一份"),
    ("tl.trim", "Trim", "修剪"),
    ("tl.ripple", "Ripple trim", "波纹修剪"),
    ("tl.roll", "Roll", "滚动修剪"),
    ("tl.slip", "Slip", "滑移"),
    ("tl.slide", "Slide", "滑动"),
    ("tl.fade_in", "Fade in", "淡入"),
    ("tl.fade_out", "Fade out", "淡出"),
    ("tl.value", "Value", "数值"),
    ("tl.speed", "Speed", "速度"),
    ("tl.n_clips", "{n} clips", "{n} 个片段"),
    ("tl.one_clip", "1 clip", "1 个片段"),
    ("tl.n_tracks", "{n} tracks", "{n} 条轨道"),
    ("tl.one_track", "1 track", "1 条轨道"),
    ("tl.frames", "{n} frames", "{n} 帧"),
    ("tl.no_room", "No room: {n} frames, T moves what follows", "空间不足：差 {n} 帧，按住 T 移动后面的片段"),
    ("tl.no_media", "No more media: {n} frames", "素材不足：差 {n} 帧"),
    ("tl.no_alignment", "No clip on the other side of the cut", "剪辑点另一侧没有片段"),
    ("tl.at_start", "Starts at the cut", "自剪辑点开始"),
    ("tl.at_end", "Ends at the cut", "在剪辑点结束"),
    ("tl.centred", "Centred on the cut", "居中于剪辑点"),
    ("tl.new_track", "New track", "新轨道"),
    ("tl.insert", "Insert", "插入"),
    ("tl.overwrite", "Overwrite", "覆盖"),
    ("tl.moves", "moves {n} · {t}", "移动 {n} · {t}"),
    ("tl.stayed", "{t} did not follow", "{t} 未跟随"),
    ("tl.padded", "{t} padded by {n} frames", "{t} 补入 {n} 帧"),
    ("tl.trimmed_by", "{t} trimmed by {n} frames", "{t} 剪去 {n} 帧"),
    ("tl.on_new_track", "New track {t}", "新轨道 {t}"),
    ("tl.out_of_view", "{n} outside the view", "{n} 个在画面外"),
    ("tl.covers", "covers {n} · {t}", "覆盖 {n} · {t}"),
    ("tl.target", "Target track", "目标轨道"),
    ("tl.sound_in", "Sound in", "声音入点"),
    ("tl.sound_out", "Sound out", "声音出点"),
    ("tl.auto_select", "Auto-select: paste, marks and navigation look at this track", "自动选择：粘贴、标记与跳转考虑此轨道"),
    ("tl.destination", "Source track", "来源轨道"),
    ("tl.dest_none", "None", "无"),
    ("tl.lock", "Lock", "锁定"),
    ("tl.unlock", "Unlock", "解锁"),
    ("tl.open_places", "Position lock: press to open", "位置锁定：按下解除"),
    ("tl.open_all", "Position lock of the timeline: press to open", "时间线位置锁定：按下解除"),
    ("tl.held_here", "Clips here are locked in place", "这里的片段位置已锁定"),
    ("tl.sync", "Sync lock", "同步锁"),
    ("tl.pace_long", "long shot", "长镜头"),
    ("tl.pace_short", "short shot", "短镜头"),
    ("tl.pace_jump_cut", "jump cut", "跳切"),
    ("tl.pace_repeated", "shown twice", "重复画面"),
    ("tl.hide_track", "Hide track", "隐藏轨道"),
    ("tl.show_track", "Show track", "显示轨道"),
    ("tl.mute", "Mute", "静音"),
    ("tl.unmute", "Unmute", "取消静音"),
    ("tl.solo", "Solo", "独奏"),
    ("tl.arm", "Arm", "录音准备"),
    ("tl.stream", "Stream of the source that lands here", "素材的这一路落在这里"),
    ("tl.display", "Display", "显示方式"),
    ("tl.height", "Track height", "轨道高度"),
    ("tl.rename", "Rename", "重命名"),
    ("tl.locked", "Track locked", "轨道已锁定"),
    ("tl.offline", "Media offline", "媒体离线"),
    ("tl.editbar", "Tools of the timeline", "时间线工具"),
    ("tl.is_disabled", "disabled", "已停用"),
    ("tl.is_offline", "offline", "离线"),
    ("tl.is_replaced", "replaced", "已被替换"),
    ("tl.is_damaged", "damaged", "已损坏"),
    ("tl.is_behind", "behind its media", "落后于媒体"),
    ("tl.is_locked", "locked", "已锁定"),
    ("tl.is_silenced", "silenced", "已静音"),
    ("tl.is_soloed", "soloed", "独奏中"),
    ("tl.is_held", "held", "已选定"),
    ("tl.is_following", "following", "跟随播放头"),
    ("tl.unreadable", "Media cannot be read", "媒体无法读取"),
    ("tl.behind", "Reaches {s} s behind the end of its media", "超出素材结尾 {s} 秒"),
    ("tl.damaged", "Damaged in {n} places", "{n} 处数据损坏"),
    ("edit.of_04", "Copied in Pounce 0.4: it has nothing of what 0.4 does not know; what was copied there keeps it", "复制自 Pounce 0.4：其中不含 0.4 不认识的内容；被复制的原件仍保留这些内容"),
    ("edit.parted", "{n} clips have grades of their own now: this step gave each another one. The shared version “{name}” is as it was", "{n} 个片段现在各有自己的调色：此步骤给它们的调色各不相同。共享版本“{name}”保持不变"),
    ("edit.parted_node", "“{name}” is now a node of each of these {n} clips by itself: this step made it another one in each", "“{name}”现在是这 {n} 个片段各自的节点：此步骤使它们各不相同"),
    ("edit.left_black", "“{name}” shows this timeline: {n} of {all} frames are black there now", "“{name}”用到了这个时间线：现在那里有 {n} / {all} 帧是黑场"),
    ("edit.left_silent", "“{name}” uses this timeline: it is silent there now", "“{name}”用到了这个时间线：现在那里没有声音"),
    ("tl.split_before", "Begins {n} frames before its {what}", "比{what}早 {n} 帧开始"),
    ("tl.split_behind", "Ends {n} frames after its {what}", "比{what}晚 {n} 帧结束"),
    ("tl.split_sound", "sound", "声音"),
    ("tl.split_picture", "picture", "画面"),
    ("tl.out_of_sync", "Out of sync by {n} frames", "与链接的片段相差 {n} 帧"),
    ("tl.name", "Name", "名称"),
    ("tl.hint_track", "click selects, Enter renames, double-click shows its lanes, drag reorders", "点按选择，Return 重命名，连按显示轨道内容，拖动改变顺序"),
    ("tl.hint_clip", "drag moves, ⌥ copies, double-click opens", "拖动移动，⌥ 复制，连按打开"),
    ("tl.hint_trim", "drag trims, T ripples", "拖动修剪，按住 T 波纹修剪"),
    ("tl.hint_ripple", "drag trims and moves what follows", "拖动修剪并移动后面的片段"),
    ("tl.hint_roll", "drag moves the cut", "拖动移动剪辑点"),
    ("tl.hint_slip", "drag shows other media at the same place", "拖动改变所用素材，位置不变"),
    ("tl.hint_slide", "drag moves the clip between its neighbours", "拖动片段，前后片段随之修剪"),
    ("tl.hint_fade", "drag sets the length, double-click or R puts it back", "拖动设定长度，连按或 R 恢复原样"),
    ("tl.hint_line", "drag changes the value, ⌥ sets a keyframe", "拖动改变数值，⌥ 设定关键帧"),
    ("tl.hint_stretch", "drag moves the two chosen keyframes up and down, ⌥-click sets one", "上下拖动移动选中的两个关键帧，⌥ 点按设定关键帧"),
    ("tl.hint_key", "drag moves, ⌥ copies, double-click types", "拖动移动，⌥ 复制，连按输入"),
    ("tl.hint_speed", "drag changes the speed, T moves what follows", "拖动改变速度，按住 T 移动后面的片段"),
    ("tl.hint_lane", "⌥-click sets a keyframe here, ⌥-drag carries it, drag selects", "⌥ 点按在此设定关键帧，⌥ 拖动带着它走，拖动框选"),
    ("tl.hint_speed_lane", "a boundary is dragged to change the speed, ⌥-click adds one", "拖动边界改变速度，⌥ 点按添加一个边界"),
    ("tl.why_no_boundary", "No boundary fits here: too close to another, or the clip is frozen", "此处放不下边界：离另一个太近，或片段已冻结"),
    ("tl.hint_fade_line", "drag along sets the length, up and down picks the curve", "左右拖动设置时长，上下拖动选择曲线"),
    ("tl.why_speed_lane", "Speed is dragged at the boundary that ends a stretch", "在一段末尾的边界上拖动速度"),
    ("tl.hint_trans", "drag aligns it on the cut", "拖动改变与剪辑点的对齐"),
    ("tl.hint_trans_dur", "drag sets the length", "拖动设定长度"),
    ("tl.hint_warp", "drag: what it holds is heard there", "拖动：它所固定的声音移到该处"),
    ("tl.hint_marker", "drag moves, double-click edits, ⌥ copies", "拖动移动，连按编辑，⌥ 复制"),
    ("tl.hint_blade", "click splits at the pointer", "点按在指针处分割"),
    ("tl.hint_gap", "press chooses the gap, drag selects", "点按选中空隙，拖动框选"),
    ("tl.hint_gap_edge", "drag makes the gap longer or shorter and moves what follows", "拖动改变空隙长度并移动后面的片段"),
    ("tl.skim", "Skim", "扫视"),
    ("tl.empty", "Nothing on this timeline", "时间线上还没有片段"),
    ("tl.empty_hint", "Drag clips here, or press ,", "把片段拖到这里，或按 ,"),
    ("tl.none", "No timeline", "没有时间线"),
    ("tl.follow", "Follow", "跟随"),
    ("tl.close_gap", "Close gap", "关闭空隙"),
    ("tl.gap", "Gap", "空隙"),
    ("tl.scroll_video", "Scroll video tracks", "滚动视频轨道"),
    ("tl.scroll_audio", "Scroll audio tracks", "滚动音频轨道"),
    ("keyrows.hint", "click chooses the parameter, ⌥ sets a keyframe, drag selects", "点按选择参数，⌥ 设定关键帧，拖动框选"),
    ("keyrows.name_hint", "click makes it the subject and shows its curve", "点按设为主体并显示曲线"),
    ("keyrows.height", "Row height", "行高"),
    ("keyrows.next", "Next keyframe", "下一个关键帧"),
    ("keyrows.prev", "Previous keyframe", "上一个关键帧"),
    ("keyrows.none", "{name} has no keyframes · A sets one for the subject", "{name} 没有关键帧 · 按 A 为主体参数设定"),
    ("keyrows.n", "{n} keyframes", "{n} 个关键帧"),
    ("keyrows.before", "{n} before the start", "开头之前 {n} 个"),
    ("keyrows.after", "{n} after the end", "结尾之后 {n} 个"),
    ("keyrows.on", "On", "开"),
    ("keyrows.off", "Off", "关"),
    ("tl.divider", "Video and audio", "视频与音频"),
    ("tl.headers", "Track headers", "轨道头"),
    ("tl.duration", "Duration", "时长"),
    ("tl.up", "Up", "上一级"),
    ("tl.angle", "Angle", "机位"),
    ("tl.speed_lane", "Speed lane", "速度条"),
    ("tl.insertion", "The next clip goes here", "下一个片段放在这里"),
    ("tl.no_gap", "Nothing follows this gap", "空隙后面没有片段"),
    ("tl.reset_height", "Default height", "默认高度"),
    ("tl.reset_heights", "Default heights", "默认高度"),
    ("tl.wave_full", "Full waveform", "完整波形"),
    ("tl.wave_small", "Small waveform", "小波形"),
    ("tl.wave_spectrum", "Spectrogram", "声谱图"),
    ("tl.wave_off", "No waveform", "不显示波形"),
    ("tl.layers", "Layers", "叠层"),
    ("tl.layers_show", "Show at full height", "展开显示"),
    ("tl.layer_new", "New layer", "新建叠层"),
    ("tl.layer_of", "Layer of", "设为叠层，属于"),
    ("tl.layer_free", "Make it a track of its own", "改为独立轨道"),
    ("tl.layer_hear", "Audition", "试听此叠层"),
    ("tl.layer_promote", "Promote the marked range", "提升标记范围"),
    ("tl.layer_mark", "Mark a range first (in and out)", "先标记范围（入点和出点）"),
    ("tl.folder", "Folder", "轨道文件夹"),
    ("tl.folder_new", "New folder", "新建文件夹"),
    ("tl.folder_none", "None", "无"),
    ("tl.folder_closed", "Closed: thin lanes", "收起（细轨）"),
    ("tl.wave_mirrored", "Mirrored", "对称"),
    ("tl.pic_strip", "Filmstrip", "胶片条"),
    ("tl.pic_ends", "Head and tail", "头和尾"),
    ("tl.pic_head", "Head", "仅头"),
    ("tl.pic_off", "Name only", "仅名称"),
    ("tl.written", "On all clips", "所有片段上"),
    ("tl.written_durations", "Durations", "时长"),
    ("tl.written_labels", "Colour by label", "按标签着色"),
    ("tl.written_roles", "Colour by role", "按角色着色"),
    ("tl.follow_page", "By page", "按页"),
    ("tl.follow_continuous", "Continuous", "连续"),
    ("tl.follow_off", "Off", "关"),
    ("tl.wrong_kind", "Cannot go here", "不能放在这里"),
    ("tl.video_out", "No target track: the picture stays out", "没有目标轨道：画面不放入"),
    ("tl.audio_out", "No target track: the sound stays out", "没有目标轨道：声音不放入"),
    ("tl.apply", "Apply", "应用"),
    ("tl.points", "{n} pt", "{n} 点"),
    ("tl.zoom", "Zoom", "缩放"),
    ("tl.timecode", "Playhead", "播放头"),
];

#[derive(Default)]
pub struct Timeline {
    views: tracks::TrackViews,
    film: film::Film,
    waves: wave::Waves,
    links: links::Links,
    batch: gfx::Batch,
    heads: head::Heads,
    ruler: ruler::RulerState,
    tabs: tabs::Tabs,
    nav: nav::Nav,
    bar: bar::Bar,
    drop: drop::Drops,
    hover: Place,
    press: Option<input::Press>,
    drag: Option<Drag>,
    band: Option<input::Band>,
    /// Where a range of time is pulled from (⇧X).
    range_from: Option<input::Band>,
    /// Clips whose speed lane is shown.
    speed: HashSet<Id>,
    /// Soloed clips, and what they were made from.
    soloed: Soloed,
    solo_key: (usize, Vec<Obj>),
    health: health::Health,
    keyrows: keyrows::KeyRows,
    checked: keyrows_view::Checked,
    menu: Option<menu::For>,
    /// Text being typed in place: of a subtitle, or the name of a clip.
    typing: Option<Typing>,
    /// Marks of the pace, for the timeline and the limits they were made of.
    pace: pace::Marks,
    /// The skimmer is this panel's.
    skimming: bool,
    vis: Vec<Vis>,
    blocks: Vec<(Rect, Color)>,
    strip: Strip,
    aimed: Aimed,
    /// A drag that is taught.
    pub hand: hand::Hand,
}
/// Tracks whose height goes back to the default.
pub struct ResetHeights(pub Vec<Id>);
/// Tracks that are opened (GT-1: their lanes), wherever they are double-clicked or opened by a key: shown, or hidden again, as the first of them is.
pub struct OpenLanes(pub Vec<Id>);
/// How a label is seen; none of `None`.
pub fn label_color(l: LabelColor) -> Option<&'static pn_ui::theme::LabelColor> {
    clip::label(l)
}
/// Where the next clip, title or marker goes, when that is not the playhead (G-18): behind the clip whose last picture is shown.
fn insertion(ui: &mut Ui, g: &geom::Geom, seq: &Sequence, at: Time) {
    let t = ui.theme;
    let x = ui.draw.snap(g.ax.x(at));
    if x < g.ruler.x || x > g.ruler.r() {
        return;
    }
    // beside the head of the playhead, however little one frame is
    let r = rect(x + 8.0, g.ruler.y + 13.0, 12.0, 12.0);
    let body = g.tracks();
    ui.overlay(|ui| {
        ui.draw.push_clip(g.ruler);
        ui.draw.rrect(r, R2, t.bg_app);
        ui.draw.icon(r, "insert", 12.0, t.text_1);
        ui.draw.pop_clip();
        ui.draw.push_clip(body);
        ui.draw.dashed(vec2(x, body.y), vec2(x, body.b()), 1.0, t.text_1.alpha(0.7), 3.0, 3.0, 0.0);
        ui.draw.pop_clip();
    });
    ui.node(pn_ui::prelude::Id::NONE, "insertion", r, Role::Text, tr("tl.insertion").text, |n| {
        n.value(drag::timecode(seq, at));
    });
}
/// The cut at which the source would be inserted next (`place.nearest`): caps at the upper and the lower edge of the tracks that it goes to.
fn target_cut(ui: &mut Ui, g: &geom::Geom, seq: &Sequence, at: Time, tracks: &[Id]) {
    let (ink, body) = (ui.theme.accent, g.tracks());
    let far = ui.draw.snap(g.ax.x(at));
    // one that is not in sight: which way it lies
    let x = far.clamp(body.x, body.r());
    let away = (x != far).then_some(if far < x { ("chevron_left", body.x + 8.0) } else { ("chevron_right", body.r() - 8.0) });
    let mut all: Option<Rect> = None;
    ui.draw.push_clip(body);
    for l in g.lanes.iter().filter(|l| tracks.contains(&l.id)) {
        if let Some((icon, mid)) = away {
            let r = rect(mid - 6.0, l.r.y + (l.r.h - 12.0) * 0.5, 12.0, 12.0);
            ui.draw.rrect(r, R2, ui.theme.bg_app);
            ui.draw.icon(r, icon, 12.0, ink);
            all = Some(all.map_or(r, |a| a.union(&r)));
            continue;
        }
        for (y, d) in [(l.r.y, 1.0), (l.r.b(), -1.0)] {
            let stem = rect(x - 1.0, y.min(y + d * 6.0), 2.0, 6.0);
            ui.draw.rect(stem, ink);
            ui.draw.rect(rect(x - 4.0, if d > 0.0 { y } else { y - 2.0 }, 8.0, 2.0), ink);
        }
        let r = rect(x - 4.0, l.r.y, 8.0, l.r.h);
        all = Some(all.map_or(r, |a| a.union(&r)));
    }
    ui.draw.pop_clip();
    if let Some(r) = all.map(|r| r.intersect(&body)).filter(|r| !r.is_empty()) {
        let on = seq.tracks().filter(|t| tracks.contains(&t.id)).map(|t| seq.track_label(t.id)).collect::<Vec<_>>().join(" ");
        ui.node(pn_ui::prelude::Id::NONE, "target_cut", r, Role::Text, tr("tl.target_cut").text, |n| {
            n.value(format!("{} {on}", drag::timecode(seq, at)));
            n.min_hit = 1.0;
        });
    }
}
/// Show or hide the speed lane of a clip, or of all that are selected with it.
pub struct SpeedLane(pub Id);
/// The transition of a clip's edge where it plays.
pub fn transition_at(p: &Project, t: &Track, i: usize, e: Edge) -> Option<Trans> {
    Trans::of(p, t, i, e)
}
/// Rows of the overview, made once per state and width.
#[derive(Default)]
struct Strip {
    key: (usize, i32),
    rows: Vec<OverviewRow>,
    markers: Vec<(i64, Color)>,
}
/// The tracks that the source goes to, made once per state and source.
#[derive(Default)]
struct Aimed {
    key: (u64, Id, Vec<serde_json::Value>),
    on: Vec<Id>,
}
impl Aimed {
    fn tracks(&mut self, s: &Session) -> Option<&[Id]> {
        let key = (s.f.rev, s.seq()?.id, crate::verbs::cut::aimed(s)?);
        if self.key != key {
            self.on = crate::verbs::cut::nearest_on(s, key.2.clone());
            self.key = key;
        }
        Some(&self.on).filter(|v| !v.is_empty()).map(Vec::as_slice)
    }
}
impl Timeline {
    /// Edit bar above the timeline: commands only, no tools (4.6 ED5).
    pub fn bar(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        let mut b = std::mem::take(&mut self.bar);
        ui.focus_place(area, |ui| b.show(self, ui, s, area));
        ui.node(pn_ui::prelude::Id::new("editbar"), "editbar", area, Role::Group, tr("tl.editbar").text, |_| {});
        self.bar = b;
    }
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        let id = ui.make_id("timeline");
        let area = ui.draw.snap_rect(area);
        ui.push_scope_id(id, "timeline");
        ui.draw.push_clip(area);
        ui.panel_scope(id, |ui| {
            let marked = ui.panel_marked();
            self.panel(ui, s, area);
            ui.node(id, "", area, Role::Panel, tr("panel.timeline").text, |n| {
                n.flag(Flags::SELECTED, marked);
            });
        });
        ui.draw.pop_clip();
        ui.pop_scope();
    }
    fn panel(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        let t = ui.theme;
        ui.draw.rect(area, t.bg_void);
        if std::mem::take(&mut self.skimming) {
            s.skim = None;
        }
        if s.seq().is_none() {
            EmptyState { icon: "timeline", text: tr("tl.none").text, hint: "", cmds: &["timeline.new"] }.show(ui, area);
            return;
        }
        let mut area = self.tabs.show(ui, s, area);
        let Some(seq) = s.seq().cloned() else { return };
        if crate::quick_strip::shown(ui) && area.h > 200.0 {
            let r = area.cut_t(crate::quick_strip::H);
            crate::quick_strip::show(ui, s, r);
        }
        if crate::stack::shown(s).is_some() && area.h > 260.0 {
            let h = crate::stack::height(ui, area.h);
            let r = area.cut_t(h);
            crate::stack::show(ui, s, r);
        }
        self.views.sync(ui, &s.f.p);
        self.views.fold(&seq);
        self.views.asked(&s.audio.shown);
        // Deliver shows what is rendered: all tracks, as high as they fit
        let n = seq.tracks().count().max(1) as f32;
        let room = area.h - dim::RULER - dim::OVERVIEW - geom::DIVIDER;
        self.views.cap = if s.page == crate::session::Page::Deliver { (room / n - geom::GAP).clamp(geom::H_MIN, geom::H_MAX).floor() } else { 0.0 };
        self.links.sync(&seq);
        let clips: Vec<Id> = s.solo.iter().filter_map(|o| if let Obj::Clip(i) = o { Some(*i) } else { None }).collect();
        if (self.solo_key.0, &self.solo_key.1) != (crate::number::number(&seq), &s.solo) {
            self.soloed = if clips.is_empty() { Soloed::default() } else { Soloed::new(&seq, &clips) };
            self.solo_key = (crate::number::number(&seq), s.solo.clone());
        }
        self.film.begin(ui, &s.f.p);
        let assets = s.app.engine.sound.assets.clone();
        self.waves.begin(ui, &assets, &s.f.p);
        // where everything is
        let base = self.drag.as_ref().filter(|d| d.is_move()).map(|d| d.base.clone());
        let laid = base.as_ref().unwrap_or(&seq);
        // an opened drawer leaves two lanes in view: one of its own half, and in a half that a person has sized no more than that has
        let lane = tracks::default_height(TrackKind::Video) + geom::GAP;
        let low = 2.0 * keyrows::ROW_MIN + keyrows::GROUP;
        let half = ui.persist.f32("timeline/split");
        self.keyrows.limit = [0, 1].map(|k| {
            let free = match half {
                Some(f) => room * if k == 0 { f } else { 1.0 - f } - lane,
                None => room - 2.0 * lane,
            };
            free.min(room - 2.0 * lane).max(low).floor()
        });
        self.keyrows.show_only(&s.keys_only);
        self.keyrows.sync(ui, &s.f.p, laid, &mut self.views);
        self.keyrows.follow(ui, s, laid, &mut self.views);
        let mut g = Geom::frame(ui, area, laid, &s.tl, &self.views);
        s.tl.width = g.video.w;
        if self.tabs.sync(s, &g) {
            // the place of the other timeline is no place of this one
            g = Geom::frame(ui, area, laid, &s.tl, &self.views);
            ui.relayout();
        }
        if self.hand.brings() {
            self.bring_rows(ui, s, laid, &mut g)
        }
        self.navigate(ui, s, &seq, &mut g);
        g.place(laid, &s.tl, &self.views);
        // what the pointer does
        self.edge_pictures(s);
        self.surface(ui, s, &g);
        self.keyrows(ui, s, &g);
        self.drops(ui, s, &g);
        self.ruler_ui(ui, s, &g);
        let asks = self.heads.show(ui, s, &g, &mut self.views);
        for a in asks {
            match a {
                head::Ask::Menu(id) => {
                    self.menu = Some(menu::For { obj: Some(Obj::Track(id)), gap: None });
                    ui.open_context_menu(Timeline::menu_id(ui));
                }
                head::Ask::Display(id, r) => self.display_menu(ui, id, r),
            }
        }
        if let Some(q) = s.seq().cloned() {
            lines::lane_heads(ui, s, &g, &q);
            let mut k = std::mem::take(&mut self.keyrows);
            keyrows_paint::heads(ui, s, &g, &q, &mut k);
            self.keyrows = k;
        }
        self.splitters(ui, &g);
        self.commands(ui, s, &g);
        self.typed(ui, s, &g);
        // the state after this pass' edits is what is shown
        let Some(seq) = s.seq().cloned() else { return };
        self.links.sync(&seq);
        let shown = match self.drag.as_ref().filter(|d| d.is_move() && !d.insert) {
            Some(d) => d.base.clone(),
            None => self.drop.shown(&seq),
        };
        self.keyrows.sync(ui, &s.f.p, &shown, &mut self.views);
        let mut g = Geom::frame(ui, area, &shown, &s.tl, &self.views);
        g.place(&shown, &s.tl, &self.views);
        self.show_hand(ui, s, &g);
        self.paint(ui, s, &shown, &g);
        self.scrollbars(ui, s, &shown, &g);
        self.drawer_bars(ui, &g);
        self.rows_checked(ui, s);
        self.overview(ui, s, &seq, &g);
        self.menus(ui, s);
        self.film.end(ui);
        self.waves.end(ui);
        if (self.waves.pending() || self.waves.stuck()) && !self.waves.working() {
            ui.repaint_after(if self.waves.pending() { 0.3 } else { 2.0 });
        }
    }
    /// The two frames of an edge that is the subject (6.8); a drag shows its own.
    fn edge_pictures(&mut self, s: &mut Session) {
        if self.drag.is_some() {
            return;
        }
        s.trim = match (s.sel.lead.clone().or_else(|| s.sel.iter().last().cloned()), s.seq()) {
            (Some(Obj::Cut(c, e)), Some(q)) => drag::edge_view(q, c, e, 0),
            _ => None,
        };
    }
    fn ruler_ui(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom) {
        let live = self.drag.as_ref().and_then(|d| if let What::Marker { id, .. } = d.what { Some(id) } else { None });
        let asks = self.ruler.show(ui, s, g, live);
        self.follow_chip(ui, s, g);
        for a in asks {
            match a {
                ruler::Ask::Menu => {
                    self.menu = Some(menu::For { obj: s.seq().map(|q| Obj::Timeline(q.id)), gap: None });
                    ui.open_context_menu(Timeline::menu_id(ui));
                }
                ruler::Ask::MarkerMenu(id) => {
                    self.menu = Some(menu::For { obj: Some(Obj::Marker(id)), gap: None });
                    ui.open_context_menu(Timeline::menu_id(ui));
                }
                ruler::Ask::MarkerOpen(id) => ui.post(crate::verbs::object::OpenMarker(id)),
                ruler::Ask::Drag(d) => self.drag = Some(*d),
                ruler::Ask::Placed => self.nav.placed = true,
            }
        }
        if let Some(d) = self.drag.as_mut().filter(|d| matches!(d.what, What::Marker { .. })) {
            let cancel = ui.input.take(Mods::NONE, Key::Escape);
            if cancel || !ui.input.any_down() {
                if let Some(mut d) = self.drag.take() {
                    let out = d.finish(s, cancel);
                    if let Some(why) = d.nothing(out.as_ref()).filter(|_| !cancel) {
                        ui.held_back(why);
                    }
                    self.after(ui, s, &d, out);
                    if cancel {
                        ui.release();
                    }
                }
            } else {
                d.update(ui, s, g, &self.views);
            }
        }
    }
    /// Divider between video and audio, width of the headers.
    fn splitters(&mut self, ui: &mut Ui, g: &Geom) {
        let t = ui.theme;
        ui.draw.rect(g.divider, t.bg_app);
        let hair = ui.draw.hair();
        ui.draw.rect(rect(g.divider.x, ui.draw.snap(g.divider.cy()), g.divider.w, hair), t.line_firm);
        let id = ui.make_id("divider");
        let o = ui.interact(g.divider, id, Sense::CLICK | Sense::DRAG).cursor(ui, Cursor::ResizeV);
        ui.node(id, "divider", g.divider, Role::Splitter, tr("tl.divider").text, |n| n.min_hit = 5.0);
        let room = g.video.h + g.audio.h;
        let pulled = ui.edge(id, g.divider);
        // (Esc in the middle, here and at the headers: where it was before)
        if !ui.kept_back(&o, &["timeline/split"]) && o.dragging || pulled != 0.0 {
            let h = if pulled != 0.0 { g.video.h + pulled } else { ui.input.mouse.y - g.video.y };
            ui.persist.set_f32("timeline/split", (h / room.max(1.0)).clamp(0.0, 1.0));
            ui.relayout();
        }
        if o.double_clicked {
            ui.persist.remove("timeline/split");
            ui.relayout();
        }
        if o.hovered || o.held {
            ui.draw.rect(g.divider, if o.held { t.accent } else { t.line_firm });
        }
        // on the side of the headers alone: on the other one clips, lines and the ruler begin
        let r = rect(g.video.x - 5.0, g.ruler.y, 5.0, g.panel.b() - g.ruler.y);
        let id = ui.make_id("headers");
        let o = ui.interact(r, id, Sense::CLICK | Sense::DRAG).cursor(ui, Cursor::ResizeH);
        ui.node(id, "headers", r, Role::Splitter, tr("tl.headers").text, |n| n.min_hit = 5.0);
        let pulled = ui.edge(id, r);
        if !ui.kept_back(&o, &["timeline/headers"]) && o.dragging || pulled != 0.0 {
            let w = if pulled != 0.0 { g.video.x - g.panel.x + pulled } else { ui.input.mouse.x - g.panel.x };
            ui.persist.set_f32("timeline/headers", w.clamp(120.0, 320.0).round());
            ui.relayout();
        }
        if o.double_clicked {
            ui.persist.remove("timeline/headers");
            ui.relayout();
        }
        if o.hovered || o.held {
            let x = ui.draw.snap(g.video.x - 1.0);
            ui.draw.rect(rect(x, r.y, 1.0, r.h), if o.held { t.accent } else { t.line_firm });
        }
    }
    /// Commands that act on this panel.
    fn commands(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom) {
        for (id, up) in [("track.taller", true), ("track.shorter", false)] {
            if ui.command(id) {
                let Some(seq) = s.seq().cloned() else { return };
                let mut ids = s.ids(Kind::Track);
                if ids.is_empty() {
                    ids = seq.tracks().map(|t| t.id).collect();
                }
                for t in ids.into_iter().filter_map(|i| seq.track(i)) {
                    let h = tracks::TrackViews::step(self.views.height(t), up);
                    self.views.set_height(ui, t, h);
                }
            }
        }
        for m in ui.drain::<SpeedLane>() {
            let on = !self.speed.contains(&m.0);
            let sel = s.ids(Kind::Clip);
            for i in if sel.contains(&m.0) { sel } else { vec![m.0] } {
                if on {
                    self.speed.insert(i);
                } else {
                    self.speed.remove(&i);
                }
            }
        }
        for m in ui.drain::<ResetHeights>() {
            for i in m.0 {
                if let Some(t) = s.seq().and_then(|q| q.track(i)).cloned() {
                    self.views.reset(ui, &t);
                }
            }
        }
        for m in ui.drain::<OpenLanes>() {
            let Some(seq) = s.seq().cloned() else { continue };
            let tracks: Vec<&TrackRef> = m.0.iter().filter_map(|i| seq.track(*i)).collect();
            let on = tracks.first().is_some_and(|t| !self.views.display(t).lanes);
            for t in tracks {
                self.views.set_display(ui, t, |d| d.lanes = on);
            }
        }
        if ui.over(g.panel) && ui.command("view.subject") {
            self.zoom_to_subject(ui, s, g);
        }
        self.rows_command(ui, s);
        if ui.command("track.display")
            && let Some(id) = s.ids(Kind::Track).last().copied()
        {
            self.display_menu(ui, id, rect(0.0, 0.0, 0.0, 0.0));
        }
        if ui.command("track.lanes") {
            if let Some(seq) = s.seq().cloned() {
                for t in s.ids(Kind::Track).into_iter().filter_map(|i| seq.track(i)) {
                    self.views.set_display(ui, t, |d| d.lanes = !d.lanes);
                }
            }
        }
        // opening and renaming happen here for what is here
        if let (Some(Obj::Clip(id)), true, 1) = (s.sel.iter().last().cloned(), s.sub.is_empty(), s.sel.len()) {
            if ui.command("object.open") {
                self.open(ui, s, id);
            }
            if self.vis.iter().any(|v| v.c.id == id && v.r.w >= 24.0) && ui.command("object.edit") {
                if let Some((k, _, c)) = s.seq().and_then(|q| q.find(id)) {
                    self.typing = Some(if k.kind == TrackKind::Subtitle { Typing::subtitle(c) } else { Typing::name(c) });
                    ui.relayout();
                }
            }
        }
        if let (Some(Obj::Track(id)), true) = (s.sel.lead.clone().or_else(|| s.sel.iter().last().cloned()), s.sub.is_empty()) {
            if ui.command("object.edit") {
                if let Some(t) = s.seq().and_then(|q| q.track(id)) {
                    self.heads.rename = Some((id, t.name.clone()));
                    ui.relayout();
                }
            }
        }
        if self.tabs.depth() > 1 && s.sel.is_empty() && s.sub.is_empty() && self.drag.is_none() && ui.command("selection.up") {
            self.tabs.up(ui, s);
        }
    }
    // ---------------------------------------------------------------- painting
    fn paint(&mut self, ui: &mut Ui, s: &Session, seq: &SequenceRef, g: &Geom) {
        let t = ui.theme;
        self.pace.refresh(s, seq);
        let Timeline { links, speed, hover, vis, blocks, batch, film, waves, drag, drop, menu, tabs, soloed, health, keyrows, aimed, pace, .. } = self;
        keyrows.badges.borrow_mut().clear();
        health.begin(&s.app.engine, &s.f.p, ui.time());
        let cx = Cx { opened: tabs.open(), ..make_cx(links, speed, soloed, keyrows, hover.clip().map(|h| h.clip), s, seq, g) };
        let hair = ui.draw.hair();
        // lanes
        for part in [g.video, g.audio] {
            ui.draw.push_clip(part);
            for l in g.lanes.iter().filter(|l| g.part(l.kind) == part) {
                // the primary storyline is a band of its own
                ui.draw.rect(l.r, if storyline::is(seq, l.id) { t.bg_stripe } else { t.bg_lane });
                ui.draw.rect(rect(l.r.x, l.r.b(), l.r.w, geom::GAP), t.bg_app);
                if l.track.locked {
                    batch.hatch(&ui.draw, l.r.intersect(&part), l.r.x, t.bg_stripe, 8.0, 1.0);
                }
                if seq.holds(&l.track) {
                    ui.draw.rect(rect(l.r.x, l.r.b() - 1.0, l.r.w, 1.0), t.text_4);
                }
                if !l.track.sync_lock {
                    ui.draw.dashed(vec2(l.r.x, l.r.y + 0.5), vec2(l.r.r(), l.r.y + 0.5), 1.0, t.text_4, 4.0, 4.0, 0.0);
                }
            }
            batch.flush(&mut ui.draw, part, None);
            ui.draw.pop_clip();
        }
        // clips
        vis.clear();
        blocks.clear();
        let moving: HashSet<Id> = match drag.as_ref() {
            Some(d) if d.is_move() && !d.copy => d.clips().into_iter().collect(),
            Some(d) if d.is_move() && d.insert => d.made().into_iter().collect(),
            _ => HashSet::new(),
        };
        let hidden: HashSet<Id> = drop.made();
        let skip = |id: Id| moving.contains(&id) || hidden.contains(&id);
        let base = drag.as_ref().filter(|d| d.is_move() && d.insert).map(|d| d.base.clone()).or_else(|| drop.base());
        let faded = |c: &Clip| base.as_ref().is_some_and(|b| b.clip(c.id).is_none_or(|o| o.start != c.start));
        clip::collect(&cx, &skip, &faded, health, vis, blocks);
        for (part, audio) in [(g.video, false), (g.audio, true)] {
            ui.draw.push_clip(part);
            let mid = vis.partition_point(|v| g.lanes[v.lane].kind != TrackKind::Audio);
            let (a, b) = vis.split_at(mid);
            let list = if audio { b } else { a };
            let bl: Vec<(Rect, Color)> = blocks.iter().filter(|x| part.overlaps(&x.0)).copied().collect();
            // (clips look the same in every theme: their pictures and colours are judged)
            ui.beside_pictures(|ui| {
                clip::bodies(ui, &cx, list, &bl, batch);
                clip::pictures(ui, &cx, list, film);
                clip::waves(ui, &cx, list, waves, batch);
            });
            batch.flush(&mut ui.draw, part, waves.buffer());
            // outside of in and out: over lanes and bodies, under every text
            if let Some((a, b)) = marks_of(seq) {
                let (xa, xb) = (g.ax.x(a), g.ax.x(b));
                if xa > part.x {
                    ui.draw.rect(rect(part.x, part.y, xa - part.x, part.h), t.shade(0.25));
                }
                if xb < part.r() {
                    ui.draw.rect(rect(xb, part.y, part.r() - xb, part.h), t.shade(0.25));
                }
            }
            let window = ui.picture_look();
            clip::strips(ui, &cx, list);
            // transitions
            for (li, l) in g.lanes.iter().enumerate().filter(|(_, l)| (l.kind == TrackKind::Audio) == audio) {
                let mut v = vec![];
                trans::visible(cx.p, g, l, &mut v);
                for x in v.iter().filter(|x| !skip(x.clip)) {
                    let over = hover.clip().is_some_and(|h| h.lane == li && h.trans.as_ref().is_some_and(|y| y.clip == x.clip && y.edge == x.edge));
                    let live = drag.as_ref().is_some_and(|d| matches!(&d.what, What::TransDur { x: y, .. } | What::TransAlign { x: y } if y.clip == x.clip && y.edge == x.edge));
                    trans::paint(ui, &cx, l, x, over, live, batch);
                }
            }
            clip::through_edits(ui, &cx, list);
            clip::split_edits(ui, &cx, list);
            batch.flush(&mut ui.draw, part, None);
            // fades, lines
            let fade = drag.as_ref().and_then(|d| if let What::Fade { clip, out, .. } = d.what { Some((clip, out)) } else { None });
            let over = hover.clip().and_then(|h| if let hit::Part::FadeLine { out } = h.part { Some((h.clip, out)) } else { None });
            lines::fades(ui, &cx, list, fade, over.filter(|_| drag.is_none()));
            if ui.draw.enabled {
                for v in list.iter().filter(|v| v.r.w >= 24.0 && v.parts.body.h >= 20.0) {
                    let l = &g.lanes[v.lane];
                    let Some(k) = lines::of(s, seq, l, &v.c, v.parts.body) else { continue };
                    let over = hover.clip().is_some_and(|h| h.clip == v.c.id && matches!(h.part, hit::Part::Line));
                    let mut look = lines::LineLook { hover: over, selected: v.selected, ..Default::default() };
                    match drag.as_ref().map(|d| &d.what) {
                        Some(What::Line { clip, .. }) if *clip == v.c.id => look.live = true,
                        Some(What::Key { clip, grabbed, .. }) if *clip == v.c.id => look.live_key = Some(*grabbed),
                        _ => {}
                    }
                    ui.draw.push_clip(v.parts.body.intersect(&part));
                    lines::paint_line(ui, &cx, &k, part, look);
                    ui.draw.pop_clip();
                }
                let lit = match (drag.as_ref().map(|d| &d.what), hover.clip()) {
                    (Some(What::Speed { clip, seg }), _) => Some((*clip, *seg)),
                    (None, Some(h)) => if let hit::Part::Speed(n) = h.part { Some((h.clip, n)) } else { None },
                    _ => None,
                };
                clip::speed_lanes(ui, &cx, list, batch, lit);
                clip::warps(ui, &cx, list);
                clip::markers(ui, &cx, list);
            }
            ui.put_look(window);
            // automation lanes
            for l in g.lanes.iter().filter(|l| (l.kind == TrackKind::Audio) == audio) {
                for (param, r) in &l.auto {
                    lines::paint_lane(ui, &cx, l, *param, *r, hover, drag.as_ref());
                }
            }
            keyrows_paint::paint(ui, &cx, keyrows, part, audio, drag.as_ref(), marks_of(seq));
            ui.beside_pictures(|ui| {
                health::paint(ui, g, list);
                if !pace.is_empty() && !audio {
                    pace.paint(ui, list);
                }
                clip::outlines(ui, &cx, list, batch);
                ghost::handles(ui, &cx, list, drag.is_some());
            });
            batch.flush(&mut ui.draw, part, None);
            ui.draw.pop_clip();
        }
        storyline::connections(ui, &cx, vis);
        self::gaps(ui, &cx, hover, menu.as_ref());
        // drags
        if let Some(d) = drag.as_ref() {
            if d.is_move() {
                ghost::moving(ui, &cx, d, film, waves, batch);
            } else {
                ghost::trimming(ui, &cx, d, vis, batch);
                batch.flush(&mut ui.draw, g.tracks(), None);
            }
            let text = d.plate_text();
            if !text.is_empty() {
                ui.drag_plate(&text, d.warn);
            }
            if let Some(k) = &d.snap {
                snap::paint(ui, g, k, Some(d.snap_track));
            }
        }
        if let Some(k) = keyrows.input.drag.as_ref().and_then(|d| d.snap.as_ref()) {
            snap::paint(ui, g, k, None);
        }
        drop.paint(ui, &cx, film, waves, batch);
        if let Some(on) = aimed.tracks(s).filter(|_| drag.is_none() && !ui.dragging_any()) {
            target_cut(ui, g, seq, pn_commands::nearest::cut(seq, seq.rate.snap_down(s.f.t), on), on);
        }
        if let Some((q, r)) = crate::verbs::range::current(s) {
            let (x0, x1) = (g.ax.x(r.from), g.ax.x(r.to));
            let area = g.tracks();
            ui.draw.push_clip(area);
            let mut whole: Option<Rect> = None;
            for l in g.lanes.iter().filter(|l| r.tracks.contains(&l.id)) {
                let b = rect(x0, l.r.y, x1 - x0, l.r.h);
                ui.draw.rect(b, ui.theme.accent.fade(0.16));
                ui.draw.stroke(b, 0.0, 1.0, ui.theme.accent);
                whole = Some(whole.map_or(b, |w| w.union(&b)));
            }
            ui.draw.pop_clip();
            if let Some(w) = whole.map(|w| w.intersect(&area)).filter(|w| !w.is_empty()) {
                let text = format!("{} – {}", drag::timecode(&q, r.from), drag::timecode(&q, r.to));
                ui.node(pn_ui::prelude::Id::NONE, "range", w, Role::Custom, tr("tl.range").text, |n| {
                    n.value(format!("{text} {}", r.tracks.iter().map(|t| q.track_label(*t)).collect::<Vec<_>>().join(" ")));
                    n.min_hit = 1.0;
                });
            }
        }
        if ui.quasimode("cut.split") && drag.is_none() {
            blade_line(ui, &cx, hover);
        }
        // the time
        let state = if self.ruler.scrubbing {
            HeadState::Dragged
        } else if s.f.playing {
            HeadState::Rolling
        } else if s.axis() != Axis::Timeline {
            HeadState::Idle
        } else {
            HeadState::Parked
        };
        if let Some(p) = s.painting.as_ref().filter(|p| !p.shown.is_empty()) {
            for (i, (track, a, b)) in p.shown.iter().enumerate() {
                let lane = track.and_then(|t| g.lane_of(t)).map_or(rect(g.tracks().x, g.tracks().y, g.tracks().w, 18.0), |l| l.r);
                let r = rect(g.ax.x(*a), lane.y, g.ax.x(*b) - g.ax.x(*a), lane.h).intersect(&g.tracks());
                let c = ui.theme.accent;
                ui.draw.rect(r, c.alpha(0.35));
                ui.draw.stroke(r, 0.0, 1.0, c);
                ui.node(pn_ui::prelude::Id::NONE, ("painted", i), r, Role::Custom, tr("cutting.painting").text, |_| {});
            }
        }
        if s.prefs.timeline_shadow > 0.0 {
            let (a, b) = (g.ax.x(s.f.t - Time::from_secs(s.prefs.timeline_shadow as f64)), g.ax.x(s.f.t + Time::from_secs(s.prefs.timeline_shadow as f64)));
            let r = rect(a, g.tracks().y, b - a, g.tracks().h).intersect(&g.tracks());
            ui.draw.rect(r, ui.theme.accent.alpha(0.10));
            ui.node(pn_ui::prelude::Id::NONE, "shadow", r, Role::Custom, tr("tl.playhead").text, |_| {});
        }
        ui.playhead("playhead", g.ruler, g.tracks(), g.ax.x(seq.rate.snap_down(s.f.t)), state);
        let next = crate::verbs::cut::place_time(s, seq);
        if !s.f.playing && next != seq.rate.snap_down(s.f.t) {
            insertion(ui, g, seq, next);
        }
        if let Some(k) = s.skim.filter(|_| self.skimming) {
            ui.skimmer(g.ruler, g.tracks(), g.ax.x(k), &drag::timecode(seq, k));
        }
        if seq.tracks().all(|t| t.clips.is_empty()) && !ui.dragging_any() && drag.is_none() {
            EmptyState { icon: "timeline", text: tr("tl.empty").text, hint: tr("tl.empty_hint").text, cmds: &[] }.show(ui, g.tracks());
        }
        let id = ui.id_of("tracks");
        ui.push_scope("tracks");
        clip::nodes(ui, &cx, vis, id);
        ui.pop_scope();
        ui.list_stop(id, g.tracks());
        // the clip that is chosen, where its name is
        let lead = s.sel.lead.as_ref().and_then(|o| if let Obj::Clip(c) = o { Some(*c) } else { None });
        if let Some(v) = vis.iter().find(|v| Some(v.c.id) == lead).filter(|_| s.sub.is_empty()) {
            ui.subject_at(v.r.intersect(&cx.g.part(cx.g.lanes[v.lane].kind)));
        }
        ui.push_scope("keys");
        keyrows_paint::nodes(ui, &cx, keyrows);
        ui.pop_scope();
        if s.sel.iter().any(|o| matches!(o.kind(), Kind::Clip | Kind::Cut | Kind::Transition | Kind::Marker | Kind::Track)) || cx.owner.is_some() {
            ui.mark_subject();
        }
        let _ = hair;
        self.type_here(ui, g);
    }
    /// Text in place: a subtitle over its clip, a name over the name strip.
    fn type_here(&mut self, ui: &mut Ui, g: &Geom) {
        let Some(k) = &mut self.typing else { return };
        let Some(v) = self.vis.iter().find(|v| v.c.id == k.clip) else {
            if k.opened {
                self.typing = None;
            }
            return;
        };
        let t = ui.theme;
        let part = g.part(g.lanes[v.lane].kind);
        let at = if k.name && v.parts.strip.h > 0.0 { v.parts.strip } else { v.r };
        let h = at.h.clamp(20.0, 44.0);
        let x = at.x.max(part.x).min(part.r() - 160.0);
        let r = rect(x, at.y.clamp(part.y, (part.b() - h).max(part.y)), at.intersect(&part).w.clamp(160.0, 480.0), h);
        let fid = ui.id_of("typing");
        if !std::mem::replace(&mut k.opened, true) {
            ui.set_focus(fid, false);
        }
        let mut done = None;
        ui.overlay(|ui| {
            let h = ui.draw.hair();
            ui.draw.boxed(r, &BoxStyle::new(t.bg_well).radius(R2).border(h, t.line_firm));
            let o = EditOpts { font: T11, color: t.text_1, select_all: true, ..Default::default() };
            let (_, e) = ui.edit_box(fid, r.inset2(4.0, 0.0), r, &mut k.text, &o);
            if e.cancel {
                done = Some(false);
            } else if e.commit {
                done = Some(true);
            }
        });
        ui.ring(r, R2);
        if let (Some(keep), Some(k)) = (done, self.typing.take_if(|_| done.is_some())) {
            if keep && k.text != k.was {
                ui.post(k);
            }
            ui.relayout();
        }
    }
    /// What was typed, as a command.
    fn typed(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom) {
        for m in ui.drain::<crate::verbs::cut::EditSubtitle>() {
            if let Some(c) = s.seq().and_then(|q| q.clip(m.0)) {
                self.typing = Some(Typing::subtitle(c));
            }
        }
        for k in ui.drain::<Typing>() {
            let what: String = k.text.chars().take(16).collect();
            if k.name && crate::said::needs_name(s, ui, &k.text, &k.was) {
            } else if k.name {
                let label = format!("{} · {what}", ui.cmds.label("object.edit"));
                s.run(ui, "param_set", json!({"target": format!("clip:{}", k.clip), "values": {"name": k.text}, "label": label}));
            } else {
                let label = format!("{} · {what}", schemas::title().def("text").map(crate::params::param_name).unwrap_or_default());
                s.run(ui, "subtitle", json!({"op": "set", "clips": [format!("clip:{}", k.clip)], "text": k.text, "label": label}));
            }
        }
        // what is typed into is in view
        if let Some(k) = self.typing.as_ref().filter(|k| !k.opened) {
            let Some(i) = s.seq().and_then(|q| q.find(k.clip).map(|f| (f.0.kind, f.0.id))) else { return };
            let Some(row) = s.seq().and_then(|q| q.list(i.0).iter().position(|t| t.id == i.1)).and_then(|n| g.rows.iter().find(|r| r.0 == i.0 && r.1 == n)) else { return };
            if i.0 != TrackKind::Audio && row.2 < g.video.y {
                s.tl.scroll_video += g.video.y - row.2;
            } else if i.0 == TrackKind::Audio && row.2 + row.3 > g.audio.b() {
                s.tl.scroll_audio += row.2 + row.3 - g.audio.b();
            }
            ui.relayout();
        }
    }
    fn overview(&mut self, ui: &mut Ui, s: &mut Session, seq: &SequenceRef, g: &Geom) {
        let t = ui.theme;
        let key = (crate::number::number(seq), (g.overview.w * ui.draw.scale) as i32);
        let rate = seq.rate;
        let f = |x: Time| rate.to_frame_round(x);
        let len = f(seq.duration()).max(1);
        if self.strip.key != key {
            let per = (len as f64 / key.1.max(1) as f64).max(1.0);
            let n_audio = seq.audio.len().min(6);
            let n_video = seq.video.len().min(6 - n_audio.min(3));
            let n_audio = n_audio.min(6 - n_video);
            let row = |k: TrackKind, t: &TrackRef| {
                let mut blocks: Vec<(i64, i64, Color)> = vec![];
                for c in &t.clips {
                    let col = clip::label(c.label).map_or(clip::colors(c, k).head, |l| l.head);
                    let (a, b) = (f(c.start), f(c.end()));
                    match blocks.last_mut() {
                        Some(p) if p.2 == col && (a as f64) <= p.1 as f64 + per * 0.5 => p.1 = b,
                        _ => blocks.push((a, b, col)),
                    }
                }
                OverviewRow { blocks }
            };
            self.strip.rows = seq.video[..n_video].iter().rev().map(|t| row(TrackKind::Video, t)).chain(seq.audio[..n_audio].iter().map(|t| row(TrackKind::Audio, t))).collect();
            self.strip.markers = seq.markers.iter().filter(|m| !m.off).map(|m| (f(m.t), clip::label(m.color).map_or(t.text_3, |l| l.chip(t)))).collect();
            self.strip.key = key;
        }
        let base = g.ax.base(seq);
        let view = View { x: g.ax.origin, y: 0.0, zx: g.ax.ppf, zy: 1.0 };
        let marks = marks_of(seq).map(|(a, b)| (f(a), f(b)));
        let o = Overview { base, len, rows: &self.strip.rows, markers: &self.strip.markers, marks, head: f(s.f.t), view, width: g.video.w };
        let out = o.show(ui, "overview", g.overview);
        crate::overview::drops(ui, s, seq, g.overview, len);
        if let Some(k) = out.seek {
            s.scrub(rate.from_frame(k.frame.floor().max(0.0) as i64), k.phase);
        }
        if let Some((x, ppf)) = out.view {
            s.tl.origin = Time((x * g.ax.fd) as i64);
            s.tl.scale = ppf.min(geom::PPF_MAX) * rate.fps();
            self.nav.by_hand(s);
        }
        let r = g.overview_corner;
        ui.draw.rect(r, t.bg_panel);
        let hair = ui.draw.hair();
        ui.draw.rect(rect(r.x, r.y, r.w, hair), t.bg_app);
        let d = drag::dur_text(seq, seq.duration());
        ui.draw.text_in(rect(r.x + 6.0, r.y, r.w - 12.0, r.h), &d, N10, t.text_3, Align::Left);
        ui.node(pn_ui::prelude::Id::NONE, "duration", r, Role::Text, tr("tl.duration").text, |n| {
            n.value(d.clone());
        });
        let c = g.corner;
        ui.draw.rect(c, t.bg_panel);
        ui.draw.rect(rect(c.x, c.b() - hair, c.w, hair), t.bg_app);
        ui.draw.rect(rect(c.r() - hair, c.y, hair, c.h), t.bg_app);
    }
}
/// In and out; an end that is missing is the end of the timeline.
fn marks_of(seq: &Sequence) -> Option<(Time, Time)> {
    if seq.mark_in.is_none() && seq.mark_out.is_none() {
        return None;
    }
    let a = seq.mark_in.unwrap_or_default();
    Some((a, seq.mark_out.unwrap_or(Time::MAX / 4).max(a)))
}
/// Text being typed on the timeline.
pub struct Typing {
    clip: Id,
    /// The name of the clip, else the text of a subtitle.
    name: bool,
    text: String,
    was: String,
    opened: bool,
}
impl Typing {
    fn subtitle(c: &Clip) -> Typing {
        let t = c.gen_params.text("text").to_string();
        Typing { clip: c.id, name: false, text: t.clone(), was: t, opened: false }
    }
    fn name(c: &Clip) -> Typing {
        Typing { clip: c.id, name: true, text: crate::objects::clip_name(c).to_string(), was: crate::objects::clip_name(c).to_string(), opened: false }
    }
}
/// The gap under the pointer says how long it is; chosen ones are outlined, the lane whose menu is open marks its own (6.6).
fn gaps(ui: &mut Ui, cx: &Cx, hover: &Place, open: Option<&menu::For>) {
    if !ui.draw.enabled {
        return;
    }
    let t = ui.theme;
    let g = cx.g;
    if let Place::Gap { lane, from, to: Some(to), .. } = hover {
        if let Some(l) = g.lanes.get(*lane) {
            let r = g.span(l.r, *from, *to);
            let v = r.intersect(&g.part(l.kind));
            if v.w >= 48.0 && !ui.pointer_busy() {
                ui.draw.push_clip(g.part(l.kind));
                ui.draw.text_in(v, &drag::dur_text(cx.seq, *to - *from), N10, t.text_3, Align::Center);
                ui.draw.pop_clip();
            }
        }
    }
    for x in crate::verbs::gap::chosen(cx.s) {
        if let Some(l) = g.lane_of(x.track) {
            let r = g.span(l.r, x.from, x.to);
            let v = r.intersect(&g.part(l.kind));
            ui.draw.push_clip(g.part(l.kind));
            ui.draw.rect(v, t.bg_sel_dim);
            // dashes: what is chosen is the time, not a clip
            ui.draw.dashed_rect(r, 1.5, t.sel_edge, 6.0, 4.0, 0.0);
            if let Some((_, head)) = hit::gap_edge(cx, hover, ui.input.mouse).filter(|e| e.0 == x && !ui.pointer_busy()) {
                ghost::bracket(ui, r, if head { Edge::Head } else { Edge::Tail }, t.sel_edge);
            }
            if v.w >= 48.0 {
                ui.draw.text_in(v, &drag::dur_text(cx.seq, x.dur()), N10, t.text_1, Align::Center);
            }
            ui.draw.pop_clip();
        }
    }
    if let Some(k) = open.and_then(|m| m.gap.as_ref()).filter(|_| ui.popup_open(Timeline::menu_id(ui))) {
        if let (Some(l), Some(to)) = (g.lane_of(k.track), k.to) {
            let r = g.span(l.r, k.from, to);
            let h = ui.draw.hair();
            ui.draw.push_clip(g.part(l.kind));
            ui.draw.dashed_rect(r, h, t.sel_edge, 4.0, 3.0, 0.0);
            ui.draw.pop_clip();
        }
    }
}
/// Where the blade would cut: a line through the clip and its linked partners, the time on a plate.
fn blade_line(ui: &mut Ui, cx: &Cx, hover: &Place) {
    let Some(h) = hover.clip() else { return };
    let g = cx.g;
    let (at, k) = blade_at(ui, cx.s, g, cx.seq, h);
    let Some(c) = cx.seq.clip(h.clip) else { return };
    let t = ui.theme;
    let hair = ui.draw.hair();
    let x = g.ax.x(at);
    let mut ids = vec![h.clip];
    if drag::linked(ui, cx.s) && c.link != 0 {
        ids.extend(cx.links.members(c.link).filter(|i| *i != h.clip));
    }
    for l in &g.lanes {
        if l.track.clips.iter().skip(l.track.lower_bound(at)).take(2).any(|c| ids.contains(&c.id) && c.start < at && at < c.end()) {
            ui.draw.push_clip(g.part(l.kind));
            ui.draw.rect(rect(x, l.r.y, hair, l.r.h), t.accent);
            ui.draw.pop_clip();
        }
    }
    ui.drag_plate(&drag::timecode(cx.seq, at), at <= c.start || at >= c.end());
    if let Some(k) = &k {
        snap::paint(ui, g, k, Some(h.track));
    }
}
