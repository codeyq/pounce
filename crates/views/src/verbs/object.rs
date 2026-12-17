//! Object verbs and selection (GT-3, GT-11): the same keys for every kind; each kind maps them to its commands. Parts of a grade are in `grade`,
//! keyframes and parameters in `keyframe`, media in `media`; everything that lives on the timeline is here.
use super::{acts, cut, grade};
use crate::objects::*;
use crate::session::Session;
use pn_base::*;
use pn_model::schemas::{ca, cv};
use pn_model::*;
use pn_ui::i18n::Entry;
use pn_ui::prelude::{
    Align, Button, Caption, Checkbox, Choice, CmdPhase, Elide, Flags, Id as WId, Key, LABELS, Menu, Mods, PopupOpts, R3, RectExt, Role, Segmented, Sense, Side, T11, TextField, Timecode, TimeBase, Toast, ToastKind, Toggle, Ui, dim, tr, trf,
};
use serde_json::{Value, json};
use std::collections::HashSet;

pub const STRINGS: &[Entry] = &[
    ("meta.changes", "Cells that change: {n}", "更改 {n} 个单元格"),
    ("meta.unmatched", "rows without a match: {n} (lines {lines})", "{n} 行没有对应素材（第 {lines} 行）"),
    ("meta.ambiguous", "rows with several matches: {n} (lines {lines})", "{n} 行对应多个素材（第 {lines} 行）"),
    ("meta.refused", "values that do not fit: {n} (lines {lines})", "{n} 个值不合规（第 {lines} 行）"),
    ("meta.none", "Nothing would change", "没有可更改的"),
    ("meta.import", "Import · {n}", "导入 · {n}"),
    ("obj.enable", "Enable", "启用"),
    ("obj.disable", "Disable", "停用"),
    ("obj.take_back", "Undo reject", "取消弃用"),
    ("obj.rename", "Rename", "重命名"),
    ("obj.edit_value", "Edit value", "编辑值"),
    ("obj.edit_open", "Edit", "编辑"),
    ("obj.put_fx", "Add effect", "添加特效"),
    ("obj.put_transition", "Add transition", "添加转场"),
    ("obj.put_title", "Add title", "添加标题"),
    ("obj.put_generator", "Add generator", "添加生成器"),
    ("obj.put_look", "Apply look", "应用风格"),
    ("obj.put_lut", "Apply LUT", "应用 LUT"),
    ("obj.put_grade", "Apply grade", "应用调色"),
    ("obj.put_still", "Apply still", "应用静帧"),
    ("obj.remove_through", "Nothing was added to this edit point", "这个剪辑点上没有可移除的内容"),
    ("obj.only_follows", "Only under the playhead; click it first", "只在播放头下，先点按选中"),
    ("obj.no_disable", "Cannot be disabled", "不能停用"),
    ("obj.no_copy", "Cannot be copied", "不能拷贝"),
    ("obj.empty_clipboard", "The clipboard is empty", "剪贴板是空的"),
    ("obj.other_clipboard", "What is on the clipboard does not fit here", "剪贴板上的内容不适用于这里"),
    ("obj.no_next_cut", "No further cut without a transition", "后面没有可加转场的剪辑点"),
    ("obj.cut_stops", "It goes no further: {n} f missing", "到头了：差 {n} 帧"),
    ("obj.paste_onto", "Paste onto", "粘贴到所选"),
    ("obj.grade", "Grade", "调色"),
    ("obj.pipeline", "Colour pipeline", "色彩管线"),
    ("obj.input", "Input", "输入"),
    ("obj.transform", "Transform", "变换"),
    ("obj.fx", "Effects", "特效"),
    ("obj.audio", "Volume, pan, pitch", "音量、声像、音高"),
    ("obj.afx", "Audio effects", "音频特效"),
    ("obj.speed", "Speed", "速度"),
    ("obj.title_style", "Title style", "标题样式"),
    ("obj.name", "Name", "名称"),
    ("obj.note", "Note", "备注"),
    ("obj.time", "Time", "时间"),
    ("obj.why_address", "Address", "地址"),
    ("obj.why_track", "Track", "轨道"),
    ("obj.why_media", "Media", "媒体"),
    ("obj.why_source", "Source range", "素材范围"),
    ("obj.why_speed", "Speed", "速度"),
    ("obj.why_handles", "Media left before and after", "前后剩余素材"),
    ("obj.why_link", "Linked with", "链接"),
    ("obj.why_hidden", "Not seen or heard, because", "不显示或不发声，因为"),
    ("obj.why_off", "the clip is disabled", "片段已停用"),
    ("obj.why_track_off", "the track is off", "轨道已关闭"),
    ("obj.why_solo", "another track is soloed", "其他轨道处于独奏"),
    ("obj.why_offline", "the media is offline", "媒体离线"),
    ("obj.why_under", "a clip above covers it", "上方片段遮住了它"),
    ("obj.why_transition", "Media missing", "缺少素材"),
    ("obj.why_frames", "{n} frames", "{n} 帧"),
    ("obj.nothing", "Nothing", "无"),
    ("obj.length", "Length", "时长"),
    ("obj.keywords", "Keywords", "关键词"),
    ("obj.no_marker_chosen", "No marker is selected", "没有选中标记"),
    ("obj.no_clip_chapter", "A chapter begins at a marker of the timeline, not at one of a clip", "章节从时间线标记开始，片段标记不能作章节"),
    ("obj.not_a_chapter", "The marker is no chapter", "该标记不是章节"),
    ("obj.no_chapters", "The timeline has no chapters and no markers with a name", "时间线上没有章节，也没有带名称的标记"),
    ("obj.chapters_copied", "{n} chapters copied", "已拷贝 {n} 个章节"),
    ("obj.chapters_close", "{n} shorter than 10 s", "{n} 个短于 10 秒"),
    ("obj.chapters_untitled", "{n} without a title left out", "{n} 个没有标题，未写入"),
    ("obj.chapters_start", "the first one begins behind 0:00", "第一个不从 0:00 开始"),
    ("obj.chapters_few", "video sites want three", "视频网站要求至少三个"),
    ("obj.keywords_hint", "Keywords, with commas between them", "关键词，以逗号分隔"),
    ("obj.cue", "Cue of ADR", "补录提示"),
    ("obj.character", "Character", "角色"),
    ("obj.crop", "Crop", "裁切"),
    ("obj.composite", "Composite", "合成"),
    ("obj.lens", "Lens", "镜头"),
    ("obj.stabilization", "Stabilization", "稳定"),
    ("obj.fades", "Fades", "淡入淡出"),
    ("obj.remove_attributes", "Remove attributes", "移除属性"),
    ("obj.keyframes", "Keyframes", "关键帧"),
    ("obj.keys_with", "With keyframes", "含关键帧"),
    ("obj.keys_only", "Keyframes only", "仅关键帧"),
    ("obj.keys_without", "Without", "不含"),
    ("obj.no_clip_here", "The clip is not under the playhead", "播放头下不是这个片段"),
];
/// What of a clip is pasted or removed: name of the command, words, pasted at first.
const ATTRS: [(&str, &str, bool); 14] = [
    ("transform", "obj.transform", true),
    ("crop", "obj.crop", true),
    ("composite", "obj.composite", true),
    ("lens", "obj.lens", true),
    ("stabilization", "obj.stabilization", true),
    ("grade", "obj.grade", true),
    ("pipeline", "obj.pipeline", true),
    ("fx", "obj.fx", true),
    ("title_style", "obj.title_style", true),
    ("audio", "obj.audio", true),
    ("afx", "obj.afx", true),
    ("fades", "obj.fades", false),
    ("input", "obj.input", false),
    ("speed", "obj.speed", false),
];
/// What is ticked when attributes are pasted.
pub(crate) fn ticked() -> Vec<String> {
    ATTRS.iter().filter(|a| a.2).map(|a| a.0.to_string()).collect()
}
/// What attributes are called.
pub(crate) fn attribute_names(v: &[String]) -> Vec<String> {
    ATTRS.iter().filter(|a| v.iter().any(|x| x == a.0)).map(|a| tr(a.1).text.to_string()).collect()
}
const KEYS: [(&str, &str); 3] = [("with", "obj.keys_with"), ("only", "obj.keys_only"), ("without", "obj.keys_without")];
/// The choice of attributes while its popover is open.
struct Chosen {
    clips: Vec<String>,
    on: [bool; 14],
    keys: usize,
    /// The step that the choice made, so that another choice takes its place.
    serial: Option<u64>,
    label: String,
    remove: bool,
    /// Photos: settings in the groups of their page.
    photo: bool,
}
/// Open the marker's popover from elsewhere (double click).
pub struct OpenMarker(pub Id);
/// Open the object of this address from where there is no session (the head of a section in the Inspector).
pub struct OpenAt(pub String);

// ------------------------------------------------------------------ popovers
enum Pop {
    /// A text of an object, committed with Return.
    Text { objs: Vec<Obj>, key: &'static str, text: String, title: &'static str },
    /// `to_note`: it was opened (a double-click, `⌘↩`): the keyboard is in its note (GT-1); else it is named (Return, G-27).
    Marker { id: Id, name: String, note: String, words: String, frames: i64, who: String, to_note: bool },
    Time { o: Obj, frame: i64 },
    Onto(Chosen),
    /// Four points that do not agree: `place` waits for what is left out.
    Four { cmd: String, args: Value, source: i64, range: i64 },
    /// A render preset: None, the settings become a new one.
    Preset { id: Option<String>, name: String, icon: String },
    Hand(crate::hand_over::Hand),
    Number(super::numbers::Number),
    Why { title: String, lines: Vec<(String, String)> },
    /// What a list of metadata would change.
    Metadata { path: String, rows: Vec<[String; 3]>, more: usize, note: String },
}
#[derive(Default)]
struct Pops {
    pop: Option<Pop>,
    anchor: pn_base::Rect,
    fresh: bool,
    label_of: Vec<Obj>,
}
fn pop_id() -> WId {
    WId::new("object.pop")
}
fn label_id() -> WId {
    WId::new("object.label")
}
fn open(ui: &mut Ui, p: Pop) {
    let m = ui.input.mouse;
    let st = ui.state::<Pops>(pop_id());
    (st.pop, st.anchor, st.fresh) = (Some(p), rect(m.x, m.y, 0.0, 0.0), true);
    ui.close_popups();
    ui.open_popup(pop_id(), WId::NONE);
}
/// The popover with name and icon of a render preset.
pub fn open_preset(ui: &mut Ui, id: Option<String>, name: String, icon: String) {
    open(ui, Pop::Preset { id, name, icon })
}
/// A film that leaves.
pub fn open_hand(ui: &mut Ui, h: crate::hand_over::Hand) {
    open(ui, Pop::Hand(h))
}
fn pops(s: &mut Session, ui: &mut Ui) {
    let id = pop_id();
    if ui.popup_open(label_id()) {
        let objs = ui.state::<Pops>(id).label_of.clone();
        if let Some(c) = ui.context_menu_at(label_id(), || Menu::new().labels()) {
            set_label(s, ui, &objs, c.strip_prefix("label.").unwrap_or("none"));
        }
    }
    if !ui.popup_open(id) {
        let gone = ui.state::<Pops>(id).pop.take();
        if let Some(Pop::Onto(c)) = gone.filter(|_| ui.escaped(id)) {
            take_back(s, &c)
        }
        return;
    }
    let mut st = ui.remove_state::<Pops>(id).unwrap_or_default();
    let fresh = std::mem::take(&mut st.fresh);
    let mut close = false;
    if let Some(p) = &mut st.pop {
        let w = match p {
            Pop::Why { .. } => 320.0,
            Pop::Metadata { .. } => 420.0,
            Pop::Four { .. } | Pop::Preset { .. } | Pop::Hand(_) => 300.0,
            Pop::Marker { .. } | Pop::Number(_) => 280.0,
            _ => 240.0,
        };
        let o = PopupOpts::new(st.anchor, w).side(Side::Below);
        ui.popup(id, &o, |ui| match p {
            Pop::Text { objs, key, text, title } => close = text_pop(s, ui, objs, key, text, title, fresh),
            Pop::Marker { id, name, note, words, frames, who, to_note } => marker_pop(s, ui, *id, (name, note, words, frames, who), fresh, *to_note),
            Pop::Time { o, frame } => close = time_pop(s, ui, o, frame, fresh),
            Pop::Onto(c) => close = onto_pop(s, ui, c),
            Pop::Four { cmd, args, source, range } => close = four_pop(s, ui, cmd, args, *source, *range),
            Pop::Number(n) => {
                let label = step(s, ui, "clip.byNumber", &n.objs);
                close = n.show(s, ui, label, fresh);
            }
            Pop::Why { title, lines } => why_pop(ui, title, lines),
            Pop::Metadata { path, rows, more, note } => close = metadata_pop(s, ui, path, rows, *more, note),
            Pop::Hand(h) => close = crate::hand_over::pop(s, ui, h, fresh),
            Pop::Preset { id, name, icon } => close = crate::render_presets::pop(s, ui, id, name, icon, fresh),
        });
    }
    *ui.state::<Pops>(id) = st;
    if close {
        ui.close_popup(id);
    }
}
/// What a list would change, before it does (media-metadata-csv).
pub fn open_metadata(s: &mut Session, ui: &mut Ui, path: &str) {
    let o = match s.app.call(&pn_commands::Ctx::none(), "media_table", json!({"op": "import", "path": path, "dry_run": true})) {
        Ok(o) => o.json,
        Err(e) => {
            s.toast(ui, Toast::new(ToastKind::Error, crate::said::why(&format!("{e:#}"))));
            return;
        }
    };
    let list = |k: &str| o[k].as_array().cloned().unwrap_or_default();
    let text = |v: &Value| v.as_str().map_or_else(|| v.to_string(), str::to_string);
    let all = list("changes");
    let rows: Vec<[String; 3]> = all.iter().take(14).map(|c| [text(&c["name"]), text(&c["column"]), format!("{} → {}", text(&c["from"]), text(&c["to"]))]).collect();
    let mut note = vec![trf("meta.changes", &[("n", &all.len().to_string())])];
    for (k, key) in [("unmatched", "meta.unmatched"), ("ambiguous", "meta.ambiguous"), ("refused", "meta.refused")] {
        let v = list(k);
        if !v.is_empty() {
            let lines: Vec<String> = v.iter().take(6).map(|x| x["line"].to_string()).collect();
            note.push(trf(key, &[("n", &v.len().to_string()), ("lines", &lines.join(", "))]));
        }
    }
    let more = all.len() - rows.len();
    open(ui, Pop::Metadata { path: path.into(), rows, more, note: note.join(" · ") });
}
fn metadata_pop(s: &mut Session, ui: &mut Ui, path: &str, rows: &[[String; 3]], more: usize, note: &str) -> bool {
    let t = ui.theme;
    head(ui, &format!("{} · {}", ui.cmds.label("media.importList"), pn_base::file_name(path)));
    let r = ui.alloc_fill(30.0);
    ui.draw.text_elided(r, note, T11, t.text_2, Align::Left, Elide::End);
    ui.node(pn_ui::prelude::Id::NONE, "note", r, Role::Text, note, |_| {});
    for (i, [name, column, what]) in rows.iter().enumerate() {
        let mut r = ui.alloc_fill(18.0);
        let a = r.cut_l(r.w * 0.34);
        let b = r.cut_l(r.w * 0.24);
        ui.draw.text_elided(a, name, T11, t.text_1, Align::Left, Elide::Middle);
        ui.draw.text_elided(b, column, T11, t.text_3, Align::Left, Elide::End);
        ui.draw.text_elided(r, what, T11, t.text_1, Align::Left, Elide::End);
        ui.node(pn_ui::prelude::Id::NONE, ("change", i), r, Role::Row, name, |n| {
            n.value(format!("{column} {what}"));
        });
    }
    if more > 0 {
        let r = ui.alloc_fill(18.0);
        ui.draw.text_elided(r, &trf("versus.more", &[("n", &more.to_string())]), T11, t.text_3, Align::Left, Elide::End);
    }
    ui.space(6.0);
    let r = ui.alloc_fill(26.0);
    let none = rows.is_empty().then(|| tr("meta.none").text);
    if Button::new(Caption::keyed("import", &trf("meta.import", &[("n", &(rows.len() + more).to_string())]))).primary().unavailable(none).at(r.right_strip(160.0)).show(ui).clicked {
        let label = format!("{} · {}", ui.cmds.label("media.importList"), pn_base::file_name(path));
        return s.run(ui, "media_table", json!({"op": "import", "path": path, "label": label})).is_some();
    }
    false
}
fn head(ui: &mut Ui, text: &str) {
    let t = ui.theme;
    let r = ui.alloc_fill(16.0);
    ui.draw.text_elided(r, text, T11.weight(600), t.text_2, Align::Left, Elide::Middle);
    ui.node(WId::NONE, "title", r, Role::Text, text, |_| {});
}
fn text_pop(s: &mut Session, ui: &mut Ui, objs: &[Obj], key: &'static str, text: &mut String, title: &str, fresh: bool) -> bool {
    head(ui, title);
    let fid = ui.id_of("text");
    if fresh {
        ui.set_focus(fid, false);
    }
    let f = TextField::new(Caption::keyed("text", title)).fill().held();
    let f = if key == "note" { f.multiline(2.0, 6.0) } else { f };
    let o = f.show(ui, text);
    if o.cancelled {
        return true;
    }
    if o.ended {
        let a = addrs(s, objs);
        let cmd = if key == "note" { "object.note" } else { "object.edit" };
        let label = step(s, ui, cmd, objs);
        // refused: the field has the text again and says why
        return s.run(ui, "param_set", json!({"targets": a, "values": {key: text.as_str()}, "label": label})).is_some();
    }
    false
}
#[allow(clippy::too_many_arguments)]
fn marker_pop(s: &mut Session, ui: &mut Ui, id: Id, (name, note, words, frames, who): (&mut String, &mut String, &mut String, &mut i64, &mut String), fresh: bool, to_note: bool) {
    let o = Obj::Marker(id);
    let Some(m) = s.seq().and_then(|q| crate::marks::find(q, id)) else { return };
    let nid = ui.id_of(if to_note { "note" } else { "name" });
    if fresh {
        ui.set_focus(nid, false);
    }
    let a = format!("marker:{id}");
    let label = step(s, ui, "object.edit", std::slice::from_ref(&o));
    if TextField::new(Caption::keyed("name", tr("obj.name").text)).placeholder(tr("obj.name").text).fill().held().show(ui, name).ended && *name != m.name {
        s.run(ui, "param_set", json!({"target": a, "values": {"name": name.as_str()}, "label": label}));
    }
    ui.space(6.0);
    if TextField::new(Caption::keyed("note", tr("obj.note").text)).placeholder(tr("obj.note").text).multiline(3.0, 6.0).fill().held().show(ui, note).ended && *note != m.note {
        s.run(ui, "param_set", json!({"target": a, "values": {"note": note.as_str()}, "label": label}));
    }
    ui.space(6.0);
    if TextField::new(Caption::keyed("keywords", tr("obj.keywords").text)).placeholder(tr("obj.keywords_hint").text).fill().show(ui, words).ended && *words != m.keywords.join(", ") {
        s.run(ui, "param_set", json!({"target": a, "values": {"keywords": words.as_str()}, "label": label}));
    }
    ui.space(6.0);
    if let Some(q) = s.seq().cloned() {
        let r = Timecode::new(Caption::keyed("length", tr("obj.length").text), TimeBase { rate: q.rate, drop: false, start: 0 }).fill().show(ui, frames);
        if r.changed && r.ended {
            s.run(ui, "marker", json!({"op": "set", "id": a, "dur": format!("{}f", (*frames).max(0)), "label": label}));
        }
    }
    // a cue of ADR: a marker of the timeline whose note is the line, with who speaks it
    if s.seq().is_some_and(|q| crate::marks::owner(q, id).is_none()) {
        ui.space(6.0);
        let mut on = m.cue.is_some();
        if Toggle::new(Caption::keyed("cue", tr("obj.cue").text)).show(ui, &mut on).changed {
            s.run(ui, "marker", json!({"op": "set", "id": a, "role": if on { "cue" } else { "none" }, "label": label}));
        }
        if on {
            ui.space(6.0);
            if TextField::new(Caption::keyed("character", tr("obj.character").text)).placeholder(tr("obj.character").text).fill().held().show(ui, who).ended && Some(who.as_str()) != m.cue.as_ref().map(|c| c.character.as_str()) {
                s.run(ui, "marker", json!({"op": "set", "id": a, "character": who.as_str(), "label": label}));
            }
        }
    }
    ui.space(6.0);
    let row = ui.alloc_fill(18.0);
    let t = ui.theme;
    let w = row.w / LABELS.len() as f32;
    for (i, l) in LABELS.iter().enumerate() {
        let r = rect(row.x + i as f32 * w, row.y, w, row.h);
        let wid = ui.make_id(l.id);
        let o2 = ui.press_row("labels", r, wid);
        let c = r.centered(w.min(12.0), 12.0);
        ui.draw.rrect(c, R3, l.chip(ui.theme));
        let on = m.color as usize == i + 1;
        if on || o2.hovered {
            let h = if on { 1.5 } else { ui.draw.hair() };
            ui.draw.stroke(c.inset(-2.0), R3 + 2.0, h, t.sel_edge);
        }
        let n = pn_ui::prelude::pick(l.en, l.zh);
        ui.tooltip(&o2, n, None, None);
        ui.node(wid, l.id, r, Role::Radio, n, |x| {
            x.flag(Flags::CHECKED, on);
            x.min_hit = 14.0;
        });
        if o2.clicked {
            set_label(s, ui, std::slice::from_ref(&o), l.id);
        }
    }
}
fn time_pop(s: &mut Session, ui: &mut Ui, o: &Obj, frame: &mut i64, fresh: bool) -> bool {
    let Some(q) = s.seq().cloned() else { return true };
    let len = matches!(o, Obj::Gap(..));
    head(ui, &format!("{} · {}", tr(if len { "gap.length" } else { "obj.time" }).text, s.name(o)));
    let base = TimeBase { rate: q.rate, drop: q.drop_frame && !len, start: if len { 0 } else { q.rate.to_frame_round(q.start_tc) } };
    if fresh {
        let tid = Timecode::id(ui, "time");
        Timecode::open(ui, tid, "");
    }
    let r = Timecode::new(Caption::keyed("time", tr("obj.time").text), base).fill().show(ui, frame);
    if r.changed && r.ended {
        let to = format!("{frame}f");
        let label = step(s, ui, "object.edit", std::slice::from_ref(o));
        // refused: the field has the text again and says why
        return match o {
            Obj::Cut(c, e) => {
                let joined = joined(&q, *c, *e);
                match joined {
                    // both sides of a cut: a roll
                    Some((_, right)) => s.run(ui, "trim", json!({"op": "roll", "clip": format!("clip:{right}"), "edge": "head", "to": to, "linked": s.toggles.linked, "label": label})).is_some(),
                    None => s.run(ui, "trim", json!({"op": "resize", "clip": format!("clip:{c}"), "edge": e.id(), "to": to, "overwrite": true, "linked": s.toggles.linked, "label": label})).is_some(),
                }
            }
            Obj::Marker(m) => s.run(ui, "marker", json!({"op": "set", "id": format!("marker:{m}"), "at": to, "label": label})).is_some(),
            Obj::Gap(..) => super::gap::of(&q, o).is_none_or(|g| super::gap::length(s, ui, &[g], (*frame).max(0), label)),
            _ => true,
        };
    }
    false
}
/// The step that the boxes made.
fn take_back(s: &mut Session, c: &Chosen) {
    let doc = s.app.engine.doc.clone();
    if c.serial.is_some_and(|x| x == doc.position().1) {
        doc.undo();
        s.renew();
    }
}
/// True: it is done.
fn onto_pop(s: &mut Session, ui: &mut Ui, c: &mut Chosen) -> bool {
    let title = match (c.photo, c.remove) {
        (true, true) => "shot.some",
        (true, false) => "shot.paste",
        (false, true) => "obj.remove_attributes",
        (false, false) => "obj.paste_onto",
    };
    head(ui, tr(title).text.trim_end_matches('…'));
    ui.space(4.0);
    let mut changed = c.serial.is_none() && !c.remove;
    let attrs: &[(&str, &'static str, bool)] = if c.photo { &crate::photo_copy::PARTS } else { &ATTRS };
    for (i, (_, key, _)) in attrs.iter().enumerate() {
        changed |= Checkbox::new(tr(key)).show(ui, &mut c.on[i]).changed;
    }
    ui.space(6.0);
    // removing goes by whole attributes, or by their keyframes alone
    let items: Vec<Choice> = KEYS.iter().filter(|k| !c.remove || k.0 != "without").map(|k| Choice::new(k.0, tr(k.1).text)).collect();
    if !c.photo {
        let r = ui.alloc_fill(22.0);
        changed |= Segmented::new(Caption::keyed("keyframes", tr("obj.keyframes").text), &items).at(r).show(ui, &mut c.keys).changed;
    }
    // (the boxes are followed at once: this says that it is good so)
    ui.space(6.0);
    let verb = match (c.remove, c.photo) {
        (false, _) => "object.paste",
        (true, true) => "object.reset",
        (true, false) => "object.remove",
    };
    let name = ui.cmds.get(verb).map_or("", |d| d.name());
    let r = ui.alloc_fill(dim::CTL);
    let done = Button::new(Caption::keyed("done", name)).primary().at(r).show(ui).clicked || ui.input.take(Mods::NONE, Key::Enter);
    if !changed {
        return done;
    }
    // the same step again with the other boxes
    take_back(s, c);
    let doc = s.app.engine.doc.clone();
    let what: Vec<&str> = attrs.iter().zip(c.on.iter()).filter(|x| *x.1).map(|x| x.0.0).collect();
    c.serial = Some(0);
    let op = if c.remove { "remove_attributes" } else { "paste_attributes" };
    let before = doc.position().1;
    let (tool, args) = match c.photo {
        true => ("photo", crate::photo_copy::call(&c.clips, &what, c.remove, crate::photo_desk::alone(s), &c.label)),
        false => ("edit", json!({"op": op, "clips": c.clips, "what": what, "keyframes": KEYS[c.keys].0, "label": c.label})),
    };
    if !what.is_empty() && s.run(ui, tool, args).is_some() {
        // where nothing had to be changed there is no step that another choice could take back
        c.serial = Some(doc.position().1).filter(|now| *now != before).or(Some(0));
    }
    done
}
/// Four points that do not agree were found: what is left out is chosen here, then it is placed.
pub fn four(ui: &mut Ui, cmd: &str, args: Value, source: i64, range: i64) {
    open(ui, Pop::Four { cmd: cmd.into(), args, source, range });
}
fn four_pop(s: &mut Session, ui: &mut Ui, cmd: &str, args: &Value, source: i64, range: i64) -> bool {
    let n = |x: i64| x.to_string();
    head(ui, &trf("four.title", &[("a", &n(source)), ("b", &n(range))]));
    ui.space(4.0);
    let mut chosen = None;
    for (k, _) in super::points::CHOICES {
        let text = super::points::words(k, source, range);
        let r = ui.alloc_fill(24.0);
        if Button::new(Caption::keyed(k, &text)).ghost().at(r).show(ui).clicked {
            chosen = Some(k);
        }
    }
    let Some(k) = chosen else { return false };
    let mut a = args.clone();
    a["four_point"] = json!(k);
    cut::put(s, ui, cmd, a, 1);
    true
}
fn why_pop(ui: &mut Ui, title: &str, lines: &[(String, String)]) {
    let t = ui.theme;
    head(ui, title);
    ui.space(4.0);
    for (k, v) in lines {
        let r = ui.alloc_fill(18.0);
        let kw = 96.0;
        ui.draw.text_elided(rect(r.x, r.y, kw, r.h), k, T11, t.text_3, Align::Left, Elide::End);
        ui.draw.text_elided(rect(r.x + kw + 8.0, r.y, r.w - kw - 8.0, r.h), v, T11, t.text_1, Align::Left, Elide::Middle);
        ui.node(WId::NONE, k.as_str(), r, Role::Text, k, |n| {
            n.value(v.clone());
        });
    }
}

// ------------------------------------------------------------------ helpers
fn addrs(s: &Session, v: &[Obj]) -> Vec<String> {
    v.iter().map(|o| s.addr(o)).collect()
}
/// "Remove · C003", "Remove · 3 clips".
fn step(s: &Session, ui: &Ui, id: &str, v: &[Obj]) -> String {
    let what = match v {
        [] => String::new(),
        [o] => s.name(o),
        _ if v[0].kind() == Kind::Clip => s.clips_said(v.len()),
        _ if v[0].kind() == Kind::Cut => {
            let edges: Vec<(Id, Edge)> = v.iter().filter_map(|o| if let Obj::Cut(c, e) = o { Some((*c, *e)) } else { None }).collect();
            match s.seq().map_or(0, |q| cut::cuts(q, &edges)) {
                0 | 1 => s.name(&v[0]),
                n => format!("{n} {}", Kind::Cut.name()),
            }
        }
        _ if v[0].kind() == Kind::Track => trf("tl.n_tracks", &[("n", &v.len().to_string())]),
        _ => format!("{} {}", v.len(), v[0].kind().name()),
    };
    let n = ui.cmds.label(id);
    if what.is_empty() { n } else { format!("{n} · {what}") }
}
fn fr(q: &Sequence, t: Time) -> String {
    format!("{}f", q.rate.to_frame_round(t))
}
pub fn many(s: &mut Session, ui: &mut Ui, label: String, mut calls: Vec<(&'static str, Value)>) -> Option<Value> {
    match calls.len() {
        0 => None,
        1 => {
            let (tool, mut a) = calls.remove(0);
            a["label"] = json!(label);
            s.run(ui, tool, a).map(|o| o.json)
        }
        _ => {
            let ops: Vec<Value> = calls.into_iter().map(|(t, a)| json!({"tool": t, "args": a})).collect();
            s.run(ui, "batch", json!({"ops": ops, "label": label})).map(|o| o.json)
        }
    }
}
fn clip(s: &Session, id: Id) -> Option<ClipRef> {
    s.seq()?.clip(id).cloned()
}
/// Clips of a cut with clips on both sides.
fn joined(q: &Sequence, c: Id, e: Edge) -> Option<(Id, Id)> {
    let (k, i, _) = q.find(c)?;
    match e {
        Edge::Head => k.adjacent_prev(i).map(|l| (l.id, c)),
        Edge::Tail => k.adjacent_next(i).map(|r| (c, r.id)),
    }
}
/// Edges as `trim` takes several.
pub fn edges_json(v: &[(Id, Edge)]) -> Value {
    v.iter().map(|(c, e)| json!({"clip": format!("clip:{c}"), "edge": e.id()})).collect()
}
fn transition(c: &Clip, e: Edge) -> Option<&Transition> {
    if e == Edge::Head { c.head.as_ref() } else { c.tail.as_ref() }
}
fn transition_args(p: &Project, c: &Clip, e: Edge) -> Option<Value> {
    let x = transition(c, e)?;
    let mut a = transition_again(p, x);
    a["dur"] = json!(x.dur.secs().to_string());
    Some(a)
}
/// Values back to their defaults, for the parameters that differ.
fn nulls(set: &ParamSet, schema: &ParamSchema) -> serde_json::Map<String, Value> {
    schema.defs.iter().filter(|d| !set.is_default(d.id)).map(|d| (d.id.to_string(), Value::Null)).collect()
}
/// Kinds whose verbs are in this file.
fn mine(k: Kind) -> bool {
    matches!(k, Kind::Clip | Kind::Cut | Kind::Transition | Kind::Marker | Kind::Gap | Kind::Track | Kind::Fx)
}
fn enabled(s: &Session, v: &[Obj]) -> bool {
    let q = s.seq();
    let on = |o: &Obj| match o {
        Obj::Clip(i) => q.and_then(|q| q.clip(*i)).is_some_and(|c| c.enabled),
        Obj::Track(i) => q.and_then(|q| q.track(*i)).is_some_and(|t| !t.muted),
        Obj::Fx(_, f) => q.and_then(|q| find_fx(q, *f)).is_some_and(|e| e.enabled),
        Obj::Transition(i, e) => q.and_then(|q| q.clip(*i)).and_then(|c| transition(c, *e)).is_some_and(|t| !t.off),
        Obj::Marker(i) => q.and_then(|q| crate::marks::find(q, *i)).is_some_and(|m| !m.off),
        Obj::Node(k, n) => s.node(*k, *n).is_none_or(|n| n.enabled),
        Obj::CompNode(c, n) => s.comp_node(*c, *n).is_none_or(|n| n.enabled),
        Obj::Window(k, n, w) => s.node(*k, *n).and_then(|n| n.windows.iter().find(|x| x.id == *w)).is_none_or(|w| !w.disabled),
        Obj::Bus(i) if *i != 0 => q.and_then(|q| q.bus(*i)).is_some_and(|b| !b.muted),
        Obj::Bus(_) => q.is_some_and(|q| !q.master_muted),
        Obj::Job(j) => s.job(*j).is_none_or(|j| !j.held),
        _ => true,
    };
    v.iter().take(64).any(on)
}
fn locked(s: &Session, v: &[Obj]) -> bool {
    let Some(q) = s.seq() else { return false };
    v.iter().take(16).any(|o| match o {
        Obj::Clip(i) | Obj::Cut(i, _) | Obj::Transition(i, _) => q.find(*i).is_some_and(|f| f.0.locked),
        Obj::Gap(k, _) => q.track(*k).is_some_and(|t| t.locked),
        _ => false,
    })
}
/// Clips that stay where they are.
fn held(s: &Session, v: &[Obj]) -> bool {
    let Some(q) = s.seq() else { return false };
    v.iter().take(16).any(|o| match o {
        Obj::Clip(i) | Obj::Cut(i, _) => q.find(*i).is_some_and(|f| q.holds(f.0)),
        Obj::Gap(k, _) => q.track(*k).is_some_and(|t| q.holds(t)),
        Obj::Track(k) => q.track(*k).is_some_and(|t| q.holds(t) && !t.clips.is_empty()),
        _ => false,
    })
}
const VERBS: [&str; 12] = [
    "object.remove", "object.removeClose", "object.enable", "object.solo", "object.reset", "object.cut", "object.copy", "object.duplicate", "object.address", "object.why", "object.label",
    "object.note",
];
/// Verbs that take something away: only from what was chosen by hand.
pub const TAKES: [&str; 3] = ["object.remove", "object.removeClose", "object.cut"];
const NUDGES: [&str; 6] = ["object.nudgeBack", "object.nudgeForward", "object.nudgeBackFine", "object.nudgeForwardFine", "object.nudgeBackStepped", "object.nudgeForwardStepped"];

/// Why a verb does not apply to the subject.
fn avail(s: &Session, v: &[Obj], id: &str) -> Result<(), &'static str> {
    let Some(o) = v.first() else { return Err(tr("reason.nothing_selected").text) };
    let k = o.kind();
    let no = |key: &'static str| Err(tr(key).text);
    if TAKES.contains(&id) && !s.chosen_by_hand() {
        return no("obj.only_follows");
    }
    match (id, k) {
        ("object.remove" | "object.removeClose", Kind::Cut) => {
            if let Obj::Cut(c, e) = o {
                let through = s.seq().and_then(|q| {
                    let (l, r) = joined(q, *c, *e)?;
                    Some(crate::timeline::continuous(q.clip(l)?, q.clip(r)?))
                });
                if through != Some(true) {
                    return no("obj.remove_through");
                }
            }
            Ok(())
        }
        ("object.enable", Kind::Cut) => no("obj.no_disable"),
        ("object.enable" | "object.reset", Kind::Gap) => no("reason.not_for"),
        ("object.solo", Kind::Cut | Kind::Transition | Kind::Marker | Kind::Gap | Kind::Fx) => no("reason.not_for"),
        ("object.copy" | "object.cut" | "object.duplicate", Kind::Cut) => no("obj.no_copy"),
        ("object.label", Kind::Cut | Kind::Transition | Kind::Gap | Kind::Fx) => no("reason.not_for"),
        ("object.note", Kind::Cut | Kind::Transition | Kind::Gap | Kind::Fx | Kind::Track) => no("reason.not_for"),
        ("object.address" | "object.why" | "object.copy" | "object.label" | "object.note", _) => Ok(()),
        _ if locked(s, v) => no("tl.locked"),
        _ if (TAKES.contains(&id) || NUDGES.contains(&id) || id == "object.duplicate") && held(s, v) => no("tl.held_here"),
        _ => Ok(()),
    }
}
pub fn update(s: &mut Session, ui: &mut Ui) {
    // a double-click opens it: its note (GT-1), never its name (G-18)
    for m in ui.drain::<OpenMarker>() {
        open_marker(s, ui, m.0, true);
    }
    for m in ui.drain::<OpenAt>() {
        if let Some(o) = s.object_at(&m.0).map(|o| s.settle(o)) {
            open_object(s, ui, &o)
        }
    }
    pops(s, ui);
    let v = s.subjects();
    let kind = v.first().map(Obj::kind);
    if kind.is_none_or(mine) {
        for id in VERBS.iter().chain(&NUDGES) {
            match avail(s, &v, id) {
                Err(e) if e == tr("reason.not_for").text => {
                    let e = format!("{e} {}", kind.map_or("", |k| k.name()));
                    ui.cmds.enable(id, Err(&e));
                }
                Err(e) if e == tr("obj.only_follows").text => {
                    let e = trf("grade.follows", &[("name", &s.name(&v[0]))]);
                    ui.cmds.enable(id, Err(&e));
                }
                r => ui.cmds.enable(id, r),
            }
        }
        for id in ["object.edit", "object.open"] {
            ui.cmds.enable(id, if v.is_empty() { Err(tr("reason.nothing_selected").text) } else { Ok(()) });
        }
    } else {
        for id in VERBS.iter().chain(&NUDGES).chain(&["object.edit", "object.open"]) {
            ui.cmds.enable(id, Ok(()));
        }
    }
    // what has the keyboard is changed by them, whatever is chosen
    if ui.value_has_keys() || ui.part_has_keys() {
        for id in NUDGES {
            ui.cmds.enable(id, Ok(()));
        }
    }
    if ui.part_has_keys() {
        for id in VERBS.iter().chain(&["object.edit", "object.open"]) {
            ui.cmds.enable(id, Ok(()));
        }
    }
    let on = enabled(s, &v);
    // one word for one thing: a track is hidden or silent, here and at its buttons
    let sound = match v.first() {
        Some(Obj::Track(i)) => s.seq().and_then(|q| q.track(*i)).map(|t| t.kind == TrackKind::Audio),
        Some(Obj::Bus(_)) => Some(true),
        _ => None,
    };
    // (a photo in an album is a clip: `D` is the same gesture, and what it leaves is called rejected)
    let photo = matches!(v.first(), Some(Obj::Clip(i)) if s.photo_of(*i).is_some());
    let l = tr(match (sound, on || v.is_empty()) {
        (None, true) if photo => "browser.reject",
        (None, false) if photo => "obj.take_back",
        (None, true) => "obj.disable",
        (None, false) => "obj.enable",
        (Some(true), true) => "tl.mute",
        (Some(true), false) => "tl.unmute",
        (Some(false), true) => "tl.hide_track",
        (Some(false), false) => "tl.show_track",
    });
    ui.cmds.set_label("object.enable", (!v.is_empty()).then_some(l.text));
    let l = kind.map(|k| match k {
        Kind::Param | Kind::Cut | Kind::Transition | Kind::Gap | Kind::Key | Kind::Point => "obj.edit_value",
        Kind::Marker | Kind::Fx | Kind::App | Kind::Job => "obj.edit_open",
        _ => "obj.rename",
    });
    ui.cmds.set_label("object.edit", l.map(|k| tr(k).text));
    let cb = s.app.clipboard_kind();
    let clips = s.seq().is_some();
    let paste = match cb.as_deref() {
        None => Err(tr("obj.empty_clipboard").text),
        Some("clips" | "markers") if !clips => Err(tr("reason.no_timeline").text),
        _ => Ok(()),
    };
    ui.cmds.enable("object.paste", paste);
    ui.cmds.enable("object.pasteInsert", paste);
    let onto = match (cb.as_deref(), kind) {
        (None, _) => Err(tr("obj.empty_clipboard").text),
        (Some("clips"), None | Some(Kind::Clip)) if s.target_clip().is_some() => Ok(()),
        (Some("clips"), None | Some(Kind::Clip)) => Err(s.no_target()),
        (Some("clips"), Some(k)) if mine(k) => Err(tr("obj.other_clipboard").text),
        _ => Ok(()),
    };
    ui.cmds.enable("object.pasteOnto", onto);
    for id in ["chapter.mark", "chapter.picture", "chapter.copy"] {
        ui.cmds.enable(id, no_chapter(s, id).map_or(Ok(()), Err));
    }
    let marked = chapter_marks(s);
    ui.cmds.set_on("chapter.mark", !marked.is_empty() && marked.iter().all(|m| m.chapter.is_some()));
    ui.cmds.enable("marker.add", if clips { Ok(()) } else { Err(tr("reason.no_timeline").text) });
    let numbered = if !clips { Err(tr("reason.no_timeline").text) } else if !super::numbers::mine(&v) { Err(tr("number.need").text) } else if locked(s, &v) { Err(tr("tl.locked").text) } else { Ok(()) };
    ui.cmds.enable("clip.byNumber", numbered);
    ui.cmds.enable("clip.removeAttributes", if !clips { Err(tr("reason.no_timeline").text) } else if s.target_clips().is_empty() { Err(s.no_target()) } else { Ok(()) });
    ui.cmds.enable("marker.addClip", if !clips { Err(tr("reason.no_timeline").text) } else if s.target_clips().is_empty() { Err(s.no_target()) } else { Ok(()) });
    let edges = s.sel.iter().any(|o| o.kind() == Kind::Cut);
    let of_time = edges || s.sel.iter().any(|o| o.kind() == Kind::Clip);
    for id in ["selection.side", "selection.av"] {
        ui.cmds.enable(id, if edges { Ok(()) } else { Err(tr("reason.no_edit_chosen").text) });
    }
    for id in ["selection.above", "selection.below"] {
        ui.cmds.enable(id, if of_time { Ok(()) } else { Err(tr("reason.nothing_selected").text) });
    }
    for id in ["selection.nearestEdit", "selection.nearestClip", "selection.forward", "selection.back", "selection.forwardAll", "selection.backAll"] {
        ui.cmds.enable(id, if clips { Ok(()) } else { Err(tr("reason.no_timeline").text) });
    }
    ui.cmds.enable("selection.restore", if s.sel_before.is_empty() { Err(tr("reason.nothing_selected").text) } else { Ok(()) });
    ui.cmds.enable("selection.none", if s.sel.is_empty() && s.sub.is_empty() { Err(tr("reason.nothing_selected").text) } else { Ok(()) });
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    ui.answers(|ui| run_verb(s, ui, id, phase))
}
fn run_verb(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    if !acts(phase) {
        return false;
    }
    if let Some(r) = selection(s, ui, id) {
        return r;
    }
    // a photo that is cropped by hand: Enter and R end it, and the crop stays (GT-3)
    if matches!(id, "object.edit" | "object.reset") && crate::photo_crop::cropping(s).is_some() {
        crate::photo_crop::end(ui, s);
        return true;
    }
    let v = crate::photo_keys::subjects(s, id);
    match id {
        "clip.byNumber" => {
            if super::numbers::mine(&v) {
                open(ui, Pop::Number(super::numbers::Number::of(v)));
            }
            return true;
        }
        "clip.removeAttributes" => {
            remove_attributes(s, ui);
            return true;
        }
        "marker.addClip" => {
            add_clip_marker(s, ui);
            return true;
        }
        "marker.add" => {
            add_marker(s, ui);
            return true;
        }
        "chapter.mark" | "chapter.picture" => {
            chapter(s, ui, id);
            return true;
        }
        "chapter.copy" => {
            copy_chapters(s, ui);
            return true;
        }
        "object.label" => {
            ui.state::<Pops>(pop_id()).label_of = v;
            ui.open_context_menu(label_id());
            return true;
        }
        _ => {}
    }
    if !id.starts_with("object.") {
        return false;
    }
    let kind = v.first().map(Obj::kind);
    if matches!(v.first(), Some(Obj::CompNode(..))) && crate::comp::verb(s, ui, id, &v) {
        return true;
    }
    if crate::photo_repair::verb(s, ui, id, &v) || id == "object.edit" && crate::photo_parts::name_it(s, ui, &v) {
        return true;
    }
    if grade::clipboard(s, ui, id, &v) {
        return true;
    }
    if matches!(kind, Some(Kind::Node | Kind::Window | Kind::Point | Kind::Version | Kind::Still)) {
        let done = grade::object(s, ui, id, &v);
        // (where no graph and no list is shown that opens it: from the Inspector)
        if !done && id == "object.open" && matches!(v[0], Obj::Node(_, 1..) | Obj::Window(..)) {
            open_object(s, ui, &v[0]);
            return true;
        }
        return done;
    }
    if let (Some(o @ Obj::CompNode(..)), "object.open") = (v.first(), id) {
        open_object(s, ui, o);
        return true;
    }
    if matches!(id, "object.paste" | "object.pasteInsert") && s.app.clipboard_kind().as_deref() == Some("gap") && kind.is_none_or(mine) {
        super::gap::paste(s, ui);
        return true;
    }
    if matches!(id, "object.paste" | "object.pasteInsert" | "object.pasteOnto") && kind.is_none_or(mine) {
        paste(s, ui, id, &v);
        return true;
    }
    let Some(kind) = kind else {
        ui.set_hint(tr("reason.nothing_selected").text);
        return true;
    };
    if kind == Kind::Bus {
        let ids = super::bus::selected(s);
        return !ids.is_empty() && super::bus::run(s, ui, id, &ids);
    }
    if !mine(kind) {
        return false;
    }
    if let Err(e) = avail(s, &v, id) {
        let h = if e == tr("reason.not_for").text {
            format!("{}: {e} {}", ui.cmds.label(id), kind.name())
        } else if e == tr("obj.only_follows").text {
            trf("grade.follows", &[("name", &s.name(&v[0]))])
        } else {
            format!("{}: {e}", ui.cmds.label(id))
        };
        ui.set_hint(&h);
        return true;
    }
    match id {
        "object.address" => {
            let a = addrs(s, &v).join(" ");
            ui.plat.set_clipboard_text(&a);
        }
        "object.why" => {
            let p = why(s, &v[0]);
            open(ui, p);
        }
        "object.note" => {
            let text = match &v[0] {
                Obj::Clip(i) => clip(s, *i).map(|c| c.note.clone()),
                Obj::Marker(i) => s.seq().and_then(|q| crate::marks::find(q, *i)).map(|m| m.note),
                _ => None,
            };
            let title = tr("obj.note").text;
            open(ui, Pop::Text { objs: v, key: "note", text: text.unwrap_or_default(), title });
        }
        "object.edit" => edit(s, ui, &v),
        // (tracks that are chosen together are opened together)
        "object.open" if kind == Kind::Track => open_lanes(s, ui, v.iter().filter_map(|o| if let Obj::Track(i) = o { Some(*i) } else { None }).collect()),
        "object.open" => open_object(s, ui, &v[0]),
        _ => {
            let label = step(s, ui, id, &v);
            match kind {
                Kind::Clip => clip_verb(s, ui, id, &v, label),
                Kind::Cut => cut_verb(s, ui, id, &v, label),
                Kind::Transition => transition_verb(s, ui, id, &v, label),
                Kind::Marker => marker_verb(s, ui, id, &v, label),
                Kind::Gap => super::gap::verb(s, ui, id, &v, label),
                Kind::Track => track_verb(s, ui, id, &v, label),
                _ => fx_verb(s, ui, id, &v, label),
            }
        }
    }
    ui.repaint();
    true
}
/// A track opens: its lanes (GT-1), as by a double-click on its header or its strip; its name is Enter's (G-27).
fn open_lanes(s: &mut Session, ui: &mut Ui, tracks: Vec<Id>) {
    // (lanes are in the timeline: where none is shown they would be opened unseen)
    let timeline = crate::layout::PanelId::Timeline;
    if !crate::layout::shown(ui, s.page, timeline) {
        match crate::layout::reason(s.page, timeline) {
            None => crate::layout::show(ui, s.page, timeline),
            Some(_) => super::view::go_page(s, ui, crate::session::Page::Edit),
        }
    }
    ui.post(crate::timeline::OpenLanes(tracks))
}
/// Opens an object, one level deeper (G-18, GT-1), wherever it is double-clicked and by `⌘↩` (I-2, G-40): a clip is opened as the same thing in the timeline,
/// in the Shots and in a list of them, an effect as a card, in a strip and in the Inspector. It opens here and now and runs no `object.open`: the list that
/// had the double-click takes that command itself, and would hand it to itself in every pass.
pub fn open_object(s: &mut Session, ui: &mut Ui, o: &Obj) {
    match o {
        Obj::Marker(i) => open_marker(s, ui, *i, true),
        Obj::Clip(i) => open_clip(s, ui, *i),
        Obj::Transition(i, e) => ui.choose_subject(&format!("transition:{i}.{}.duration", e.id())),
        Obj::Track(i) => open_lanes(s, ui, vec![*i]),
        // a node its first parameter, one that holds nodes these (the graph shows them)
        Obj::Node(k, n) => {
            if s.node(*k, *n).is_some_and(|x| x.kind == NodeType::Compound) && crate::layout::shown(ui, s.page, crate::layout::PanelId::Nodes) {
                return ui.post(crate::nodes::OpenNode(*k, *n));
            }
            let first = s.node(*k, *n).map(|n| n.schema()).unwrap_or(pn_model::schemas::node()).defs.first();
            if let Some(d) = first {
                s.set_sub(Obj::Param(format!("{}.{}", s.node_addr(*k, *n), d.id).into()));
            }
        }
        Obj::CompNode(c, n) => {
            if let Some(d) = s.comp_node(*c, *n).and_then(|x| x.schema()).and_then(|x| x.defs.first()) {
                s.set_sub(Obj::Param(format!("comp:{c}/{n}.{}", d.id).into()));
            }
        }
        // a window is worked on: its points stand in the picture
        Obj::Window(..) => s.set_sub(o.clone()),
        _ => edit(s, ui, std::slice::from_ref(o)),
    }
    ui.relayout();
}
/// What a clip contains (GT-1): its source, its timeline, its text; what has none of these, its first parameter.
fn open_clip(s: &mut Session, ui: &mut Ui, id: Id) {
    let Some(c) = clip(s, id) else { return };
    // a photo is looked at by itself
    if s.photo_of(id).is_some() {
        s.viewer.tiles = Default::default();
        return crate::photo_grid::come_to(s, id);
    }
    let opacity = |ui: &mut Ui| ui.choose_subject(&format!("clip:{id}.{}", schemas::clip_video().defs[cv::OPACITY].id));
    match c.kind {
        ClipKind::Compound | ClipKind::Multicam => drop(s.run(ui, "timeline", json!({"op": "activate", "timeline": format!("timeline:{}", c.sequence)}))),
        ClipKind::Title => crate::viewer::text::edit(ui, s, id, None),
        ClipKind::Generator => match schemas::generator(&c.generator).and_then(|x| x.defs.first()) {
            Some(d) => ui.choose_subject(&format!("generator:{id}.{}", d.id)),
            None => opacity(ui),
        },
        ClipKind::Adjustment => opacity(ui),
        ClipKind::Comp => {
            // its graph: the output node is the subject
            if let Some((g, n)) = s.f.p.comp(c.comp).map(|g| (g.id, g.output)) {
                s.set_sub(if n != 0 { Obj::CompNode(g, n) } else { Obj::Clip(id) });
            }
            // (the page of compositions shows it already)
            if s.page != crate::session::Page::Compose {
                ui.run("page.color");
            }
        }
        ClipKind::Media => ui.run("go.source"),
    }
}
/// The name of an object, in a field of its own.
pub fn rename(s: &mut Session, ui: &mut Ui, o: &Obj) {
    edit(s, ui, std::slice::from_ref(o))
}
fn edit(s: &mut Session, ui: &mut Ui, v: &[Obj]) {
    let Some(q) = s.seq().cloned() else { return };
    match &v[0] {
        Obj::Cut(c, e) => {
            if let Some(c) = q.clip(*c) {
                let t = if *e == Edge::Head { c.start } else { c.end() };
                open(ui, Pop::Time { o: v[0].clone(), frame: q.rate.to_frame_round(t) });
            }
        }
        Obj::Transition(i, e) => {
            ui.type_over(&format!("transition:{i}.{}.duration", e.id()));
        }
        Obj::Fx(_, f) => {
            let first = find_fx(&q, *f).and_then(|e| fx_schema(&e.kind)).and_then(|x| x.defs.first()).map(|d| d.id);
            if let Some(p) = first {
                ui.choose_subject(&format!("fx:{f}.{p}"));
            }
        }
        Obj::Marker(i) => open_marker(s, ui, *i, false),
        Obj::Gap(..) => {
            if let Some((a, b)) = s.extent(&v[0]) {
                open(ui, Pop::Time { o: v[0].clone(), frame: q.rate.to_frame_round(b - a) });
            }
        }
        o => {
            let text = match o {
                Obj::Track(i) => q.track(*i).map(|t| t.name.clone()).unwrap_or_default(),
                o => s.name(o),
            };
            let title = tr("obj.name").text;
            open(ui, Pop::Text { objs: v.to_vec(), key: "name", text, title });
        }
    }
}
fn open_marker(s: &Session, ui: &mut Ui, id: Id, to_note: bool) {
    if let Some(m) = s.seq().and_then(|q| crate::marks::find(q, id)) {
        let who = m.cue.as_ref().map_or(String::new(), |c| c.character.clone());
        open(ui, Pop::Marker { id, name: m.name.clone(), note: m.note.clone(), words: m.keywords.join(", "), frames: s.rate().to_frame_round(m.dur), who, to_note });
    }
}
/// Attributes of the target clips are taken away: which, is chosen; each choice is seen at once.
fn remove_attributes(s: &mut Session, ui: &mut Ui) {
    let Some(q) = s.seq().cloned() else { return };
    let clips: Vec<ClipRef> = s.target_clips();
    if clips.is_empty() {
        ui.set_hint(s.no_target());
        return;
    }
    let mut ids: Vec<Id> = clips.iter().map(|c| c.id).collect();
    if crate::timeline::linked(ui, s) {
        ids = pn_model::edit::expand_linked(&q, &ids);
    }
    let objs: Vec<Obj> = ids.iter().map(|i| Obj::Clip(*i)).collect();
    let mut label = step(s, ui, "clip.removeAttributes", &objs[..1]);
    if q.album {
        label = format!("{} · {}", tr("shot.some").text.trim_end_matches('…'), s.name(&objs[0]))
    }
    let clips = ids.iter().map(|i| format!("clip:{i}")).collect();
    open(ui, Pop::Onto(Chosen { clips, on: [false; 14], keys: 0, serial: None, label, remove: true, photo: s.seq().is_some_and(|q| q.album) }));
}
fn add_marker(s: &mut Session, ui: &mut Ui) {
    let Some(q) = s.seq().cloned() else {
        ui.set_hint(tr("reason.no_timeline").text);
        return;
    };
    // one that is there already opens instead of getting a twin
    let t = q.rate.snap_down(cut::place_time(s, &q));
    let at = q.rate.timecode(q.rate.to_frame(t + q.start_tc), q.drop_frame);
    let label = format!("{} · {at}", ui.cmds.label("marker.add"));
    if let Some(m) = q.markers.iter().find(|m| q.rate.snap_down(m.t) == t) {
        s.sel.replace(Obj::Marker(m.id));
        s.held = true;
        open_marker(s, ui, m.id, false);
        return;
    }
    if let Some(i) = s.run(ui, "marker", json!({"op": "add", "at": fr(&q, t), "label": label})).and_then(|o| o.json["id"].as_u64()) {
        s.sub.clear();
        s.sel.replace(Obj::Marker(i));
        s.held = true;
    }
}
/// The selected markers that chapters may begin at: those of the timeline.
fn chapter_marks(s: &Session) -> Vec<Marker> {
    let Some(q) = s.seq() else { return vec![] };
    let ids = s.ids(Kind::Marker);
    q.markers.iter().filter(|m| ids.contains(&m.id)).cloned().collect()
}
/// Why `chapter.mark` or `chapter.picture` does nothing now.
fn no_chapter(s: &Session, id: &str) -> Option<&'static str> {
    let list = chapter_marks(s);
    Some(match id {
        _ if s.seq().is_none() => tr("reason.no_timeline").text,
        "chapter.copy" if s.seq().is_some_and(|q| !pn_model::edit::has_chapters(q, Time::ZERO, Time(i64::MAX))) => tr("obj.no_chapters").text,
        "chapter.copy" => return None,
        _ if list.is_empty() && !s.ids(Kind::Marker).is_empty() => tr("obj.no_clip_chapter").text,
        _ if list.is_empty() => tr("obj.no_marker_chosen").text,
        "chapter.picture" if list.iter().all(|m| m.chapter.is_none()) => tr("obj.not_a_chapter").text,
        _ => return None,
    })
}
/// The picture of a copied chapter, `by` frames later, in the timeline.
fn picture(a: &mut Value, q: &Sequence, by: i64) {
    if let Some(n) = a["thumbnail"].as_str().and_then(|x| x.trim_end_matches('f').parse::<i64>().ok()) {
        a["thumbnail"] = json!(format!("{}f", (n + by).clamp(0, q.frame_count().max(0))));
    }
}
fn chapter(s: &mut Session, ui: &mut Ui, id: &str) {
    if let Some(why) = no_chapter(s, id) {
        ui.set_hint(why);
        return;
    }
    let Some(q) = s.seq().cloned() else { return };
    let list = chapter_marks(s);
    let on = list.iter().all(|m| m.chapter.is_some());
    let objs: Vec<Obj> = list.iter().map(|m| Obj::Marker(m.id)).collect();
    let label = step(s, ui, id, &objs);
    let calls = list.iter().filter(|m| id == "chapter.mark" || m.chapter.is_some()).map(|m| {
        let mut a = json!({"op": "set", "id": format!("marker:{}", m.id)});
        match id {
            "chapter.mark" => a["role"] = json!(if on { "none" } else { "chapter" }),
            _ => a["thumbnail"] = json!(fr(&q, s.f.t)),
        }
        ("marker", a)
    });
    let calls = calls.collect();
    many(s, ui, label, calls);
}
fn copy_chapters(s: &mut Session, ui: &mut Ui) {
    if let Some(why) = no_chapter(s, "chapter.copy") {
        ui.set_hint(why);
        return;
    }
    let Some(o) = s.run(ui, "marker", json!({"op": "chapters"})) else { return };
    ui.plat.set_clipboard_text(o.json["text"].as_str().unwrap_or(""));
    let kinds: Vec<&str> = o.json["faults"].as_array().into_iter().flatten().filter_map(|f| f["kind"].as_str()).collect();
    let n = |k: &str| kinds.iter().filter(|x| **x == k).count().to_string();
    let wrong = [("close", "obj.chapters_close"), ("untitled", "obj.chapters_untitled"), ("start", "obj.chapters_start"), ("few", "obj.chapters_few")];
    let all = o.json["chapters"].as_array().map_or(0, Vec::len).to_string();
    let mut text = trf("obj.chapters_copied", &[("n", &all)]);
    for (k, key) in wrong {
        if n(k) != "0" {
            text += &format!(" · {}", trf(key, &[("n", &n(k))]));
        }
    }
    let bad = wrong.iter().any(|w| kinds.contains(&w.0));
    s.toast(ui, pn_ui::prelude::Toast::new(if bad { pn_ui::prelude::ToastKind::Warn } else { pn_ui::prelude::ToastKind::Info }, text));
}
/// A marker on the clip that is worked on, at the playhead: it stays on that picture or sound.
fn add_clip_marker(s: &mut Session, ui: &mut Ui) {
    let Some(q) = s.seq().cloned() else {
        ui.set_hint(tr("reason.no_timeline").text);
        return;
    };
    let t = q.rate.snap_down(cut::place_time(s, &q));
    let Some(c) = s.target_clips().into_iter().find(|c| c.contains(t)) else {
        ui.set_hint(tr("obj.no_clip_here").text);
        return;
    };
    if let Some(m) = c.markers.iter().find(|m| q.rate.snap_down(pn_model::edit::at(&c, m)) == t) {
        s.sel.replace(Obj::Marker(m.id));
        s.held = true;
        open_marker(s, ui, m.id, false);
        return;
    }
    let label = format!("{} · {}", ui.cmds.label("marker.addClip"), crate::objects::clip_name(&c));
    if let Some(i) = s.run(ui, "marker", json!({"op": "add", "at": fr(&q, t), "clip": format!("clip:{}", c.id), "label": label})).and_then(|o| o.json["id"].as_u64()) {
        s.sub.clear();
        s.sel.replace(Obj::Marker(i));
        s.held = true;
    }
}
/// What putting an item of the library somewhere is called (G-69).
pub fn put(o: &Obj) -> &'static str {
    tr(match o {
        Obj::Lut(p) if p.starts_with("builtin:") => "obj.put_look",
        Obj::Lut(_) => "obj.put_lut",
        Obj::Still(_) => "obj.put_still",
        Obj::Preset(x) => match x.split_once(':').map(|x| x.0) {
            Some("fx" | "afx") => "obj.put_fx",
            Some("transition") => "obj.put_transition",
            Some("title") => "obj.put_title",
            Some("generator") => "obj.put_generator",
            _ => "obj.put_grade",
        },
        _ => "obj.put_grade",
    })
    .text
}
/// Label colour of an object of a menu, with the others that are selected beside it.
pub fn label(s: &mut Session, ui: &mut Ui, o: Option<&Obj>, l: &str) {
    let v = match o {
        Some(o) if !s.sel.contains(o) => vec![o.clone()],
        Some(_) => s.sel.to_vec(),
        None => s.subjects(),
    };
    set_label(s, ui, &v, l);
}
fn set_label(s: &mut Session, ui: &mut Ui, v: &[Obj], l: &str) {
    if v.is_empty() {
        return;
    }
    let a = addrs(s, v);
    let label = step(s, ui, "object.label", v);
    s.run(ui, "param_set", json!({"targets": a, "values": {"label": l}, "label": label}));
}

// ------------------------------------------------------------------ selection
/// Siblings of an object in their order (GT-1).
fn siblings(s: &Session, o: &Obj) -> Vec<Obj> {
    let Some(q) = s.seq() else { return vec![] };
    let track = |c: Id| q.find(c).map(|f| f.0.clone());
    match o {
        Obj::Clip(c) => track(*c).map(|k| k.clips.iter().map(|c| Obj::Clip(c.id)).collect()).unwrap_or_default(),
        Obj::Cut(c, _) => track(*c).map(|k| k.clips.iter().flat_map(|c| [Obj::Cut(c.id, Edge::Head), Obj::Cut(c.id, Edge::Tail)]).collect()).unwrap_or_default(),
        Obj::Transition(c, _) => track(*c)
            .map(|k| k.clips.iter().flat_map(|c| [c.head.as_ref().map(|_| Obj::Transition(c.id, Edge::Head)), c.tail.as_ref().map(|_| Obj::Transition(c.id, Edge::Tail))]).flatten().collect())
            .unwrap_or_default(),
        Obj::Marker(_) => {
            crate::marks::all(q).into_iter().map(|m| Obj::Marker(m.id)).collect()
        }
        Obj::Key(a, _) => {
            let keys = s.param_at(a).and_then(|(o, t, id)| s.table_ref(&o, t).and_then(|r| r.set.keys_of(r.schema, &id)));
            keys.iter().flat_map(|k| k.iter()).map(|k| Obj::Key(a.clone(), k.t)).collect()
        }
        Obj::Gap(k, _) => super::gap::siblings(q, *k),
        Obj::Track(_) => q.subs.iter().rev().chain(q.video.iter().rev()).chain(&q.audio).map(|t| Obj::Track(t.id)).collect(),
        Obj::Fx(_, f) => {
            let of = |l: &[Effect], c: Id| l.iter().map(|e| Obj::Fx(c, e.id)).collect::<Vec<_>>();
            q.tracks()
                .flat_map(|t| t.clips.iter().flat_map(|c| [(&c.fx, c.id), (&c.afx, c.id)]).chain([(&t.afx, 0)]))
                .chain([(&q.master_fx, 0)])
                .chain(q.buses.iter().map(|b| (&b.afx, 0)))
                .find(|(l, _)| l.iter().any(|e| e.id == *f))
                .map(|(l, c)| of(l, c))
                .unwrap_or_default()
        }
        _ => vec![],
    }
}
/// Where an object of time is.
fn time_of(s: &Session, o: &Obj) -> Option<Time> {
    s.extent(o).map(|x| x.0)
}
fn go_to(s: &mut Session, o: Obj) {
    if let Obj::Key(a, t) = &o {
        // a keyframe brings the playhead (G-03 a)
        let off = s.param_at(a).and_then(|(own, ..)| s.clip_of(&own).map(|c| c.start - c.key_origin)).unwrap_or_default();
        if !s.f.playing {
            s.push_back();
            s.place_playhead(*t + off, false);
        }
    }
    if o.kind().is_part() {
        s.set_sub(o);
        return;
    }
    let t = time_of(s, &o);
    let clip = o.kind() == Kind::Clip;
    s.revisit(o, t);
    if clip {
        s.held = false;
    }
}
/// The edges that are chosen, as the model has them.
fn chosen_edges(s: &Session) -> Vec<pn_model::edit::EdgeAt> {
    s.sel.iter().filter_map(|o| if let Obj::Cut(c, e) = o { Some((*c, *e == Edge::Tail)) } else { None }).collect()
}
/// Chooses edges; `go`: what is far away is brought into sight.
fn choose_edges(s: &mut Session, v: &[pn_model::edit::EdgeAt], go: bool) {
    let list: Vec<Obj> = v.iter().map(|(c, tail)| Obj::Cut(*c, if *tail { Edge::Tail } else { Edge::Head })).collect();
    let Some(lead) = list.last().cloned() else { return };
    if go {
        go_to(s, lead.clone());
    }
    s.sub.clear();
    s.sel.set(list);
    s.sel.lead = Some(lead);
    s.held = true;
}
/// It has not been removed meanwhile.
fn there(s: &Session, o: &Obj) -> bool {
    match o {
        Obj::Clip(i) | Obj::Cut(i, _) | Obj::Transition(i, _) => s.clip_ref(*i).is_some(),
        Obj::Media(i) => s.f.p.media.contains_key(i),
        Obj::Track(i) => s.seq().is_some_and(|q| q.track(*i).is_some()),
        Obj::Marker(i) => s.seq().is_some_and(|q| pn_model::edit::marker(q, *i).is_some()),
        _ => true,
    }
}
/// Edit points and clips by direction. False: there is none.
fn beside(s: &mut Session, id: &str) -> bool {
    use pn_model::edit as ed;
    let Some(q) = s.seq().cloned() else { return false };
    match id {
        "selection.nearestEdit" => {
            let Some(p) = super::cut::nearest_point(s) else { return false };
            let v: Vec<ed::EdgeAt> = p.left.map(|c| (c, true)).into_iter().chain(p.right.map(|c| (c, false))).collect();
            choose_edges(s, &v, false);
        }
        "selection.nearestClip" => {
            let any = q.tracks().any(|k| k.target && !k.locked);
            let Some(c) = ed::nearest_clip(&q, s.f.t, &|k| !any || k.target) else { return false };
            s.sub.clear();
            s.sel.replace(Obj::Clip(c));
            s.held = true;
        }
        "selection.forward" | "selection.back" | "selection.forwardAll" | "selection.backAll" => {
            let (later, all) = (id.starts_with("selection.forward"), id.ends_with("All"));
            // from what was chosen, on its tracks; nothing: from the playhead, on the target tracks
            let from: Vec<(Id, ClipRef)> = if s.clip_follows() { vec![] } else { s.ids(Kind::Clip).into_iter().filter_map(|i| q.find(i).map(|(k, _, c)| (k.id, c.clone()))).collect() };
            let at = if later { from.iter().map(|(_, c)| c.start).min() } else { from.iter().map(|(_, c)| c.end() - q.rate.frame_dur()).max() };
            let any = q.tracks().any(|k| k.target && !k.locked);
            let v = ed::clips_from(&q, at.unwrap_or(s.f.t), later, &|k| !k.locked && (all || if from.is_empty() { !any || k.target } else { from.iter().any(|f| f.0 == k.id) }));
            let Some(lead) = (if later { v.first() } else { v.last() }).copied() else { return false };
            s.sub.clear();
            s.sel.set(v.iter().map(|c| Obj::Clip(*c)));
            s.sel.lead = Some(Obj::Clip(lead));
            s.held = true;
        }
        "selection.above" | "selection.below" => {
            let to = if id == "selection.above" { ed::Toward::Up } else { ed::Toward::Down };
            let now = chosen_edges(s);
            if !now.is_empty() {
                let next = ed::edges_beside(&q, &now, to);
                choose_edges(s, &next, false);
                return next != now;
            }
            let now = s.ids(Kind::Clip);
            let next = ed::clips_beside(&q, &now, to);
            if next == now || next.is_empty() {
                return false;
            }
            s.sub.clear();
            s.sel.set(next.iter().map(|c| Obj::Clip(*c)));
            s.sel.lead = next.last().map(|c| Obj::Clip(*c));
            s.held = true;
        }
        "selection.side" => {
            let now = chosen_edges(s);
            choose_edges(s, &ed::edges_on(&q, &now, ed::next_side(&q, &now)), false);
        }
        "selection.av" => {
            let now = chosen_edges(s);
            let next = ed::edges_of(&q, &now, ed::next_medium(&q, &now));
            choose_edges(s, &next, false);
            return next != now;
        }
        _ => {
            let list: Vec<Obj> = s.sel_before.iter().map(|o| s.settle(o.clone())).filter(|o| there(s, o)).collect();
            let Some(lead) = list.last().cloned() else { return false };
            s.sub.clear();
            s.sel.set(list);
            s.sel.lead = Some(lead);
            s.held = true;
        }
    }
    true
}
/// Commands of the selection. None: not one of them.
fn selection(s: &mut Session, ui: &mut Ui, id: &str) -> Option<bool> {
    let lead = s.sub.lead.clone().or_else(|| s.sub.iter().last().cloned()).or_else(|| s.sel.lead.clone()).or_else(|| s.sel.iter().last().cloned());
    let part = lead.as_ref().is_some_and(|o| o.kind().is_part());
    match id {
        "selection.none" => {
            s.sel.clear();
            s.sub.clear();
            s.held = false;
        }
        "selection.up" => {
            // (a value that was changed last is no level of its own there)
            if crate::photo_survey::shown(s) && s.sub.iter().all(|o| o.kind() == Kind::Param) {
                crate::photo_survey::one(s);
                return Some(true);
            }
            if !s.up() {
                return Some(false);
            }
        }
        "selection.all" => return Some(all(s, ui, lead)),
        "selection.nearestEdit" | "selection.nearestClip" | "selection.above" | "selection.below" | "selection.side" | "selection.av" | "selection.restore" | "selection.forward" | "selection.back" | "selection.forwardAll" | "selection.backAll" => {
            if !beside(s, id) {
                ui.set_hint(tr("reason.nothing_there").text);
                return Some(true);
            }
        }
        "selection.prev" | "selection.next" | "selection.first" | "selection.last" | "selection.extendPrev" | "selection.extendNext" => {
            let o = match lead {
                Some(o) => s.settle(o),
                None if id.starts_with("selection.extend") => match s.clip_under_playhead() {
                    Some(c) => Obj::Clip(c.id),
                    None => return Some(false),
                },
                None => return Some(false),
            };
            // edit points with the sides that are chosen
            if let (Obj::Cut(..), "selection.prev" | "selection.next") = (&o, id) {
                let Some(q) = s.seq().cloned() else { return Some(false) };
                let to = if id == "selection.prev" { pn_model::edit::Toward::Left } else { pn_model::edit::Toward::Right };
                let (now, next) = (chosen_edges(s), pn_model::edit::edges_beside(&q, &chosen_edges(s), to));
                if next != now {
                    choose_edges(s, &next, true);
                }
                ui.relayout();
                return Some(true);
            }
            let v = siblings(s, &o);
            let Some(i) = v.iter().position(|x| *x == o) else { return Some(false) };
            let n = match id {
                "selection.prev" | "selection.extendPrev" => i.checked_sub(1),
                "selection.next" | "selection.extendNext" => (i + 1 < v.len()).then_some(i + 1),
                "selection.first" => Some(0),
                _ => Some(v.len() - 1),
            };
            let Some(n) = n else { return Some(true) };
            let next = v[n].clone();
            if id.starts_with("selection.extend") {
                let to = if part { &mut s.sub } else { &mut s.sel };
                if !to.contains(&o) {
                    to.add(o.clone());
                }
                let anchor = to.anchor.clone().filter(|a| v.contains(a)).unwrap_or_else(|| o.clone());
                let a = v.iter().position(|x| *x == anchor).unwrap_or(i);
                to.set(v[a.min(n)..=a.max(n)].iter().cloned());
                (to.anchor, to.lead) = (Some(anchor), Some(next));
                if !part {
                    s.hold();
                }
            } else {
                go_to(s, next);
            }
        }
        _ => return None,
    }
    ui.relayout();
    Some(true)
}
/// ⌘A: the siblings of the subject; a second time, or with nothing selected, every clip of the timeline.
fn all(s: &mut Session, ui: &mut Ui, lead: Option<Obj>) -> bool {
    let Some(q) = s.seq().cloned() else { return false };
    let every = || q.tracks().filter(|k| !k.locked).flat_map(|k| k.clips.iter()).map(|c| Obj::Clip(c.id)).collect::<Vec<_>>();
    let v: Vec<Obj> = match &lead {
        None => every(),
        Some(Obj::Clip(_)) => {
            // the tracks of the selection, then everything
            let on: HashSet<Id> = q.tracks().filter(|k| k.clips.iter().any(|c| s.sel.contains(&Obj::Clip(c.id)))).map(|k| k.id).collect();
            let v: Vec<Obj> = q.tracks().filter(|k| on.contains(&k.id)).flat_map(|k| k.clips.iter()).map(|c| Obj::Clip(c.id)).collect();
            if v.len() == s.sel.len() { every() } else { v }
        }
        Some(Obj::Transition(..)) => {
            // the same of transitions
            let of = |k: &TrackRef| {
                let at = |c: &ClipRef| [c.head.as_ref().map(|_| Obj::Transition(c.id, Edge::Head)), c.tail.as_ref().map(|_| Obj::Transition(c.id, Edge::Tail))];
                k.clips.iter().flat_map(at).flatten().collect::<Vec<_>>()
            };
            let on: Vec<Obj> = q.tracks().map(of).filter(|v| v.iter().any(|o| s.sel.contains(o))).flatten().collect();
            if on.len() == s.sel.len() { q.tracks().filter(|k| !k.locked).flat_map(of).collect() } else { on }
        }
        Some(o) if mine(o.kind()) => siblings(s, o),
        _ => return false,
    };
    if v.is_empty() {
        return true;
    }
    if v[0].kind().is_part() {
        s.sub.set(v);
    } else {
        let lead = lead.filter(|l| v.contains(l)).or_else(|| v.first().cloned());
        (s.sel.lead, s.sel.anchor) = (lead.clone(), lead);
        s.sel.set(v);
        s.hold();
    }
    ui.relayout();
    true
}

// ------------------------------------------------------------------ clips
fn clip_ids(v: &[Obj]) -> Vec<Id> {
    v.iter().filter_map(|o| if let Obj::Clip(i) = o { Some(*i) } else { None }).collect()
}
fn select_clips(s: &mut Session, ids: &[Id]) {
    crate::timeline::take_clips(s, ids);
}
/// Frames that a nudge moves by: those of the setting (careful: one), or to the next target of one of the edges.
pub(super) fn nudge(s: &Session, id: &str, edges: &[Time], own: &HashSet<Id>) -> i64 {
    let Some(q) = s.seq() else { return 0 };
    let back = id.starts_with("object.nudgeBack");
    if !id.ends_with("Stepped") {
        let n = if id.ends_with("Fine") { 1 } else { s.prefs.nudge.max(1) as i64 };
        return if back { -n } else { n };
    }
    let mut targets: Vec<Time> = vec![Time::ZERO, s.f.t];
    targets.extend(q.mark_in.iter().chain(&q.mark_out));
    targets.extend(q.markers.iter().filter(|m| !m.off).map(|m| m.t));
    targets.extend(q.tracks().flat_map(|k| k.clips.iter()).filter(|c| !own.contains(&c.id)).flat_map(|c| [c.start, c.end()]));
    let f = |t: Time| q.rate.to_frame_round(t);
    let d = edges.iter().flat_map(|e| targets.iter().map(move |t| f(*t) - f(*e))).filter(|d| if back { *d < 0 } else { *d > 0 }).min_by_key(|d| d.abs());
    d.unwrap_or(if back { -q.rate.nominal() } else { q.rate.nominal() })
}
fn clip_verb(s: &mut Session, ui: &mut Ui, id: &str, v: &[Obj], label: String) {
    let a = addrs(s, v);
    let ids = clip_ids(v);
    let linked = crate::timeline::linked(ui, s);
    let Some(q) = s.seq().cloned() else { return };
    match id {
        "object.remove" | "object.removeClose" => {
            // (what follows in an album has no place in time of its own)
            let close = id == "object.removeClose" || q.album;
            let set: HashSet<Id> = ids.iter().copied().collect();
            let first = q.tracks().flat_map(|k| k.clips.iter()).filter(|c| set.contains(&c.id)).map(|c| c.start).min();
            let args = json!({"op": if close { "ripple_delete" } else { "delete" }, "clips": a, "linked": linked, "label": label});
            let name = ui.cmds.label(id);
            let done = if close && !q.album { cut::rippling(s, ui, &name, &ids, |s, ui| s.run(ui, "edit", args).map(|o| o.json)) } else { s.run(ui, "edit", args).map(|o| o.json) };
            if done.is_some() {
                s.sel.clear();
                s.held = false;
                if let (true, Some(t)) = (close && s.f.t > first.unwrap_or_default(), first) {
                    s.playback().seek(t, false);
                    s.f.t = s.playback().position();
                }
            }
        }
        "object.enable" => {
            let on = enabled(s, v);
            s.run(ui, "edit", json!({"op": if on { "disable" } else { "enable" }, "clips": a, "linked": false, "label": label}));
            if q.album && on && ids.len() == 1 {
                crate::photo_survey::decided(s, ui, true)
            }
        }
        "object.solo" => {
            // of the view, not of the project: the other pictures (and the other sounds) leave the result until it is pressed again
            let all = v.iter().all(|o| s.solo.contains(o));
            s.solo.retain(|o| !v.contains(o));
            if !all {
                s.solo.extend(v.iter().cloned());
            }
        }
        // R of a photo is its crop tool, of the one in the viewer; what is changed of photos goes back with photo.camera (no single key takes an edit away)
        "object.reset" if q.album => {
            let c = s.clip_under_playhead().filter(|c| ids.contains(&c.id)).or_else(|| ids.first().and_then(|i| q.clip(*i).cloned()));
            if let Some(c) = c {
                crate::photo_crop::toggle(ui, s, &c)
            }
        }
        "object.reset" => {
            let mut calls = vec![];
            for i in &ids {
                let Some((k, _, c)) = q.find(*i) else { continue };
                let mut m = if k.kind == TrackKind::Audio { nulls(&c.audio, schemas::clip_audio()) } else { nulls(&c.video, schemas::clip_video()) };
                if c.fade_in.0 > 0 {
                    m.insert("fade_in".into(), Value::Null);
                }
                if c.fade_out.0 > 0 {
                    m.insert("fade_out".into(), Value::Null);
                }
                if !m.is_empty() {
                    calls.push(("param_set", json!({"target": format!("clip:{i}"), "values": m})));
                }
            }
            many(s, ui, label, calls);
        }
        "object.copy" | "object.cut" => {
            let mut all = ids.clone();
            if linked {
                all = pn_model::edit::expand_linked(&q, &all);
            }
            let c: Vec<String> = all.iter().map(|i| format!("clip:{i}")).collect();
            let op = if id == "object.cut" { "cut" } else { "copy" };
            if s.run(ui, "edit", json!({"op": op, "clips": c, "linked": linked, "label": label})).is_some() {
                // the clipboard is text that an agent can read (G-32)
                let t = s.app.clipboard().to_string();
                ui.plat.set_clipboard_text(&t);
                let what = if v.len() == 1 { s.name(&v[0]) } else { s.clips_said(v.len()) };
                if id == "object.copy" {
                    ui.set_hint(&trf("grade.copied", &[("name", &what)]));
                }
                if id == "object.cut" {
                    s.sel.clear();
                }
            }
        }
        "object.duplicate" if crate::photo_copy::double(s, ui, &q, &a, &label) => {}
        "object.duplicate" => {
            // right after the last one: into free space, else later clips make room
            let set: HashSet<Id> = pn_model::edit::expand_linked(&q, &ids).into_iter().collect();
            let mine: Vec<(&TrackRef, &ClipRef)> = q.tracks().flat_map(|k| k.clips.iter().map(move |c| (k, c))).filter(|(_, c)| set.contains(&c.id)).collect();
            let (a0, b0) = (mine.iter().map(|x| x.1.start).min().unwrap_or_default(), mine.iter().map(|x| x.1.end()).max().unwrap_or_default());
            let d = b0 - a0;
            let free = mine.iter().all(|(k, c)| {
                let (x, y) = (c.start + d, c.end() + d);
                k.clips.get(k.lower_bound(x)).is_none_or(|n| n.start >= y)
            });
            let name = ui.cmds.label(id);
            let args = json!({"op": "duplicate", "clips": a, "dt": fr(&q, d), "mode": if free { "overwrite" } else { "insert" }, "linked": linked, "label": label});
            let o = cut::rippling(s, ui, &name, &[], |s, ui| s.run(ui, "edit", args).map(|o| o.json));
            if let Some(o) = o {
                let made: Vec<Id> = o["clips"].as_array().into_iter().flatten().filter_map(pn_commands::id_of).collect();
                // the copies of what was selected, not of the partners
                let n = made.len();
                let keep: Vec<Id> = if n == ids.len() { made } else { made.into_iter().filter(|i| s.seq().and_then(|x| x.find(*i)).is_some_and(|f| ids.first().and_then(|k| q.find(*k)).is_some_and(|g| g.0.kind == f.0.kind))).collect() };
                select_clips(s, &keep);
            }
        }
        x if x.starts_with("object.nudge") => {
            let own: HashSet<Id> = pn_model::edit::expand_linked(&q, &ids).into_iter().collect();
            let e: Vec<Time> = q.tracks().flat_map(|k| k.clips.iter()).filter(|c| own.contains(&c.id)).flat_map(|c| [c.start, c.end()]).collect();
            let (a0, b0) = (e.iter().min().copied().unwrap_or_default(), e.iter().max().copied().unwrap_or_default());
            let n = nudge(s, x, &[a0, b0], &own);
            s.run(ui, "edit", json!({"op": "nudge", "clips": a, "dt": format!("{n}f"), "linked": linked, "merge": true, "label": label}));
        }
        _ => {}
    }
}
// ------------------------------------------------------------------ edit points
fn cut_verb(s: &mut Session, ui: &mut Ui, id: &str, v: &[Obj], label: String) {
    let Some(q) = s.seq().cloned() else { return };
    let linked = crate::timeline::linked(ui, s);
    let cuts: Vec<(Id, Edge)> = v.iter().filter_map(|o| if let Obj::Cut(c, e) = o { Some((*c, *e)) } else { None }).collect();
    match id {
        "object.remove" | "object.removeClose" => {
            ui.run("cut.join");
            let _ = label;
        }
        "object.reset" => {
            // as much media as there is and as the neighbours leave
            let calls = cuts
                .iter()
                .map(|(c, e)| ("trim", json!({"op": "resize", "clip": format!("clip:{c}"), "edge": e.id(), "delta": format!("{}f", if *e == Edge::Head { -10_000_000i64 } else { 10_000_000 }), "linked": linked})))
                .collect();
            many(s, ui, label, calls);
        }
        x if x.starts_with("object.nudge") => {
            let own: HashSet<Id> = cuts.iter().map(|c| c.0).collect();
            let at: Vec<Time> = cuts.iter().filter_map(|(c, e)| q.clip(*c).map(|c| if *e == Edge::Head { c.start } else { c.end() })).collect();
            let n = nudge(s, x, &at[..1.min(at.len())], &own);
            shift_edges(s, ui, &cuts, n, label);
        }
        _ => {}
    }
}
/// Edges by so many frames, all of them as one; a cut that is chosen on both sides rolls, an edge alone covers what is beside it, with T it ripples.
pub(super) fn shift_edges(s: &mut Session, ui: &mut Ui, cuts: &[(Id, Edge)], n: i64, label: String) {
    let linked = crate::timeline::linked(ui, s);
    let ripple = ui.quasimode("trim.ripple");
    let mut a = json!({"op": if ripple { "ripple" } else { "resize" }, "edits": edges_json(cuts), "delta": format!("{n}f"), "linked": linked, "merge": true, "label": label});
    if ripple {
        ui.use_quasimode();
        a = crate::timeline::in_sync(s, a, true);
    } else {
        a["overwrite"] = json!(true);
    }
    let own: Vec<Id> = cuts.iter().map(|c| c.0).collect();
    let name = ui.cmds.label("trim.ripple");
    let run = |s: &mut Session, ui: &mut Ui| s.run(ui, "trim", a).map(|o| o.json);
    let got = if ripple { cut::rippling(s, ui, &name, &own, run) } else { run(s, ui) };
    if let Some(short) = got.map(|o| (n - o["applied_f"].as_i64().unwrap_or(n)).abs()).filter(|x| *x != 0) {
        ui.set_hint(&trf("obj.cut_stops", &[("n", &short.to_string())]));
    }
}
// ------------------------------------------------------------------ transitions
fn transition_verb(s: &mut Session, ui: &mut Ui, id: &str, v: &[Obj], label: String) {
    let Some(q) = s.seq().cloned() else { return };
    let list: Vec<(ClipRef, Edge)> = v.iter().filter_map(|o| if let Obj::Transition(c, e) = o { q.clip(*c).map(|c| (c.clone(), *e)) } else { None }).collect();
    let addr = |c: &Clip, e: Edge| format!("transition:{}.{}", c.id, e.id());
    match id {
        "object.remove" | "object.removeClose" => {
            let calls = list.iter().map(|(c, e)| ("transition", json!({"op": "remove", "clips": [format!("clip:{}", c.id)], "edge": e.id()}))).collect();
            if many(s, ui, label, calls).is_some() {
                // the cut remains, and stays selected
                s.sel.set(list.iter().map(|(c, e)| Obj::Cut(c.id, *e)));
            }
        }
        "object.enable" => {
            // off: plays as a cut and keeps its place
            let on = list.iter().any(|(c, e)| transition(c, *e).is_some_and(|t| !t.off));
            let a: Vec<String> = list.iter().map(|(c, e)| addr(c, *e)).collect();
            s.run(ui, "param_set", json!({"targets": a, "values": {"enabled": !on}, "label": label}));
        }
        "object.reset" => {
            let calls = list
                .iter()
                .filter_map(|(c, e)| transition(c, *e).map(|x| ("transition", {
                    let mut a = transition_again(&s.f.p, x);
                    a.as_object_mut().map(|o| o.remove("values"));
                    (a["op"], a["clips"], a["edge"]) = (json!("set"), json!([format!("clip:{}", c.id)]), json!(e.id()));
                    a.as_object_mut().map(|o| o.remove("align"));
                    a
                })))
                .collect();
            many(s, ui, label, calls);
        }
        "object.copy" | "object.cut" => {
            if let Some(a) = list.first().and_then(|(c, e)| transition_args(&s.f.p, c, *e)) {
                let payload = json!({"pounce": "transition", "transition": a});
                ui.plat.set_clipboard_text(&payload.to_string());
                s.app.set_clipboard(payload);
                if id == "object.cut" {
                    transition_verb(s, ui, "object.remove", v, label);
                }
            }
        }
        "object.duplicate" => {
            // on the next cut that has none
            let Some((c, e)) = list.first() else { return };
            let Some((k, i, _)) = q.find(c.id) else { return };
            let next = (i + 1..k.clips.len()).find(|n| k.adjacent_prev(*n).is_some() && k.clips[*n].head.is_none());
            match (next, transition_args(&s.f.p, c, *e)) {
                (Some(n), Some(mut a)) => {
                    let id2 = k.clips[n].id;
                    a["op"] = json!("set");
                    a["clips"] = json!([format!("clip:{id2}")]);
                    a["edge"] = json!("head");
                    a["label"] = json!(label);
                    if s.run(ui, "transition", a).is_some() {
                        s.sel.replace(Obj::Transition(id2, Edge::Head));
                    }
                }
                _ => ui.set_hint(tr("obj.no_next_cut").text),
            }
        }
        x if x.starts_with("object.nudge") => {
            let n = if x.ends_with("Stepped") { 10 } else { 1 } * if x.starts_with("object.nudgeBack") { -1 } else { 1 };
            let a: Vec<String> = list.iter().map(|(c, e)| addr(c, *e)).collect();
            let Some(d) = list.first().and_then(|(c, e)| transition(c, *e)).map(|t| t.dur) else { return };
            let f = (q.rate.to_frame_round(d) + n).max(1);
            s.run(ui, "param_set", json!({"targets": a, "values": {"duration": q.rate.from_frame(f).secs()}, "label": label}));
        }
        _ => {}
    }
}
// ------------------------------------------------------------------ markers
fn marker_verb(s: &mut Session, ui: &mut Ui, id: &str, v: &[Obj], label: String) {
    let Some(q) = s.seq().cloned() else { return };
    let list: Vec<Marker> = v.iter().filter_map(|o| if let Obj::Marker(i) = o { crate::marks::find(&q, *i) } else { None }).collect();
    let add = |m: &Marker, t: Time| {
        let mut a = json!({"op": "add", "at": fr(&q, t), "name": m.name, "note": m.note});
        if m.dur.0 > 0 {
            a["dur"] = json!(fr(&q, m.dur));
        }
        if m.color != LabelColor::None {
            a["color"] = json!(m.color);
        }
        if m.off {
            a["enabled"] = json!(false);
        }
        if !m.keywords.is_empty() {
            a["keywords"] = json!(m.keywords);
        }
        if let Some(c) = &m.chapter {
            a["role"] = json!("chapter");
            if !c.title.is_empty() {
                a["title"] = json!(c.title);
            }
            if c.thumb != Time::ZERO {
                a["thumbnail"] = json!(format!("{}f", q.rate.to_frame_round(t + c.thumb)));
            }
        }
        // a copy of one of a clip belongs to the clip, as long as it lies in it
        if let Some(c) = crate::marks::owner(&q, m.id).and_then(|c| q.clip(c)).filter(|c| t >= c.start && t < c.end()) {
            a["clip"] = json!(format!("clip:{}", c.id));
        }
        a
    };
    match id {
        "object.remove" | "object.removeClose" => {
            let calls = list.iter().map(|m| ("marker", json!({"op": "remove", "id": format!("marker:{}", m.id)}))).collect();
            many(s, ui, label, calls);
        }
        "object.enable" => {
            // off: an outline, not snapped to, not exported
            let on = list.iter().any(|m| !m.off);
            let a: Vec<String> = list.iter().map(|m| format!("marker:{}", m.id)).collect();
            s.run(ui, "param_set", json!({"targets": a, "values": {"enabled": !on}, "label": label}));
        }
        "object.reset" => {
            let a: Vec<String> = list.iter().map(|m| format!("marker:{}", m.id)).collect();
            s.run(ui, "param_set", json!({"targets": a, "values": {"label": Value::Null, "duration": Value::Null}, "label": label}));
        }
        "object.copy" | "object.cut" => {
            let t0 = list.iter().map(|m| m.t).min().unwrap_or_default();
            let items: Vec<Value> = list
                .iter()
                .map(|m| {
                    let mut a = add(m, m.t - t0);
                    a["op"] = Value::Null;
                    // it is pasted on the timeline
                    a.as_object_mut().map(|o| o.remove("clip"));
                    a
                })
                .collect();
            let payload = json!({"pounce": "markers", "markers": items});
            ui.plat.set_clipboard_text(&payload.to_string());
            s.app.set_clipboard(payload);
            if id == "object.cut" {
                marker_verb(s, ui, "object.remove", v, label);
            }
        }
        "object.duplicate" => {
            let t0 = list.iter().map(|m| m.t).min().unwrap_or_default();
            let mut calls: Vec<(&'static str, Value)> = list.iter().map(|m| ("marker", add(m, s.f.t + (m.t - t0)))).collect();
            calls.iter_mut().for_each(|c| picture(&mut c.1, &q, 0));
            many(s, ui, label, calls);
        }
        x if x.starts_with("object.nudge") => {
            let n = nudge(s, x, &list.iter().map(|m| m.t).take(1).collect::<Vec<_>>(), &HashSet::new());
            let mut calls: Vec<(&'static str, Value)> =
                list.iter().map(|m| ("marker", json!({"op": "set", "id": format!("marker:{}", m.id), "at": format!("{}f", (q.rate.to_frame_round(m.t) + n).max(0))}))).collect();
            if let [(_, a)] = &mut calls[..] {
                a["merge"] = json!(true);
            }
            many(s, ui, label, calls);
        }
        _ => {}
    }
}
// ------------------------------------------------------------------ tracks
fn track_verb(s: &mut Session, ui: &mut Ui, id: &str, v: &[Obj], label: String) {
    let Some(q) = s.seq().cloned() else { return };
    let list: Vec<TrackRef> = v.iter().filter_map(|o| if let Obj::Track(i) = o { q.track(*i).cloned() } else { None }).collect();
    let addr = |t: &Track| format!("track:{}", q.track_label(t.id));
    let set = |key: &str, on: bool| list.iter().map(|t| ("track", json!({"op": "set", "track": addr(t), "values": {key: on}}))).collect::<Vec<_>>();
    match id {
        "object.remove" | "object.removeClose" => {
            // from the last to the first: labels of the others stay what they are
            let mut l = list.clone();
            l.sort_by_key(|t| std::cmp::Reverse(q.list(t.kind).iter().position(|x| x.id == t.id)));
            let calls = l.iter().map(|t| ("track", json!({"op": "remove", "track": addr(t)}))).collect();
            many(s, ui, label, calls);
        }
        "object.enable" => {
            let on = enabled(s, v);
            many(s, ui, label, set("muted", on));
        }
        "object.solo" => {
            let on = !list.iter().any(|t| t.solo);
            many(s, ui, label, set("solo", on));
        }
        "object.reset" => {
            let mut calls = vec![];
            for t in &list {
                let mut m = if t.kind == TrackKind::Subtitle { nulls(&t.style, schemas::title()) } else { nulls(&t.audio, schemas::track_audio()) };
                if t.height > 0.0 {
                    m.insert("height".into(), Value::Null);
                }
                if !m.is_empty() {
                    calls.push(("param_set", json!({"target": addr(t), "values": m})));
                }
            }
            many(s, ui, label, calls);
            ui.post(crate::timeline::ResetHeights(list.iter().map(|t| t.id).collect()));
        }
        "object.duplicate" => {
            // together: what ducks under one of them ducks under its copy
            let ids: Vec<String> = list.iter().map(|t| format!("track:{}", t.id)).collect();
            if let Some(o) = many(s, ui, label, vec![("track", json!({"op": "duplicate", "tracks": ids}))]) {
                if let Some(n) = o["id"].as_u64() {
                    s.sel.replace(Obj::Track(n));
                }
            }
        }
        "object.copy" | "object.cut" => {
            let payload = json!({"pounce": "tracks", "tracks": list.iter().map(|t| t.id).collect::<Vec<_>>(), "project": s.f.p.uuid, "timeline": q.id});
            ui.plat.set_clipboard_text(&payload.to_string());
            s.app.set_clipboard(payload);
        }
        x if x.starts_with("object.nudge") => {
            // ] moves it up on the screen's order of its kind
            let Some(t) = list.first() else { return };
            let n = q.list(t.kind).len();
            let i = q.list(t.kind).iter().position(|x| x.id == t.id).unwrap_or(0);
            let up = x.starts_with("object.nudgeForward");
            let to = if x.ends_with("Stepped") { if up { n - 1 } else { 0 } } else if up { (i + 1).min(n - 1) } else { i.saturating_sub(1) };
            if to != i {
                s.run(ui, "track", json!({"op": "move", "track": addr(t), "index": to, "label": label}));
            }
        }
        _ => {}
    }
}
// ------------------------------------------------------------------ effects
fn fx_verb(s: &mut Session, ui: &mut Ui, id: &str, v: &[Obj], label: String) {
    let Some(q) = s.seq().cloned() else { return };
    let a = addrs(s, v);
    match id {
        "object.remove" | "object.removeClose" => drop(s.run(ui, "fx", json!({"op": "remove", "fxs": a, "label": label}))),
        "object.enable" => {
            let on = enabled(s, v);
            s.run(ui, "fx", json!({"op": if on { "disable" } else { "enable" }, "fxs": a, "label": label}));
        }
        "object.reset" => {
            let calls = a.iter().map(|x| ("fx", json!({"op": "reset", "fx": x}))).collect();
            many(s, ui, label, calls);
        }
        "object.copy" | "object.cut" => {
            let items: Vec<Value> = v
                .iter()
                .filter_map(|o| if let Obj::Fx(_, f) = o { find_fx(&q, *f) } else { None })
                .filter_map(|e| Some(json!({"type": e.kind, "values": e.params.to_view(fx_schema(&e.kind)?, None)})))
                .collect();
            let payload = json!({"pounce": "fx", "fx": items});
            ui.plat.set_clipboard_text(&payload.to_string());
            s.app.set_clipboard(payload);
            if id == "object.cut" {
                s.run(ui, "fx", json!({"op": "remove", "fxs": a, "label": label}));
            }
        }
        "object.duplicate" => {
            let mut calls: Vec<(&'static str, Value)> = vec![];
            for o in v {
                let Obj::Fx(_, f) = o else { continue };
                let Some(home) = fx_home(&q, *f) else { continue };
                let i = siblings(s, o).iter().position(|x| x == o).unwrap_or(0);
                calls.push(("fx", json!({"op": "copy", "fx": format!("fx:{f}"), "target": home, "index": i + 1})));
            }
            many(s, ui, label, calls);
        }
        x if x.starts_with("object.nudge") => {
            let Some(o @ Obj::Fx(_, f)) = v.first() else { return };
            let l = siblings(s, o);
            let i = l.iter().position(|x| x == o).unwrap_or(0);
            let fwd = x.starts_with("object.nudgeForward");
            let to = if x.ends_with("Stepped") { if fwd { l.len() - 1 } else { 0 } } else if fwd { (i + 1).min(l.len() - 1) } else { i.saturating_sub(1) };
            if to != i {
                s.run(ui, "fx", json!({"op": "reorder", "fx": format!("fx:{f}"), "index": to, "label": label}));
            }
        }
        _ => {}
    }
}
/// Address of what an effect is on.
fn fx_home(q: &Sequence, f: Id) -> Option<String> {
    let has = |l: &[Effect]| l.iter().any(|e| e.id == f);
    if has(&q.master_fx) {
        return Some("master".into());
    }
    if let Some(b) = q.buses.iter().find(|b| has(&b.afx)) {
        return Some(format!("bus:{}", b.id));
    }
    for t in q.tracks() {
        if has(&t.afx) {
            return Some(format!("track:{}", q.track_label(t.id)));
        }
        if let Some(c) = t.clips.iter().find(|c| has(&c.fx) || has(&c.afx)) {
            return Some(format!("clip:{}", c.id));
        }
    }
    None
}
// ------------------------------------------------------------------ paste
fn paste(s: &mut Session, ui: &mut Ui, id: &str, v: &[Obj]) {
    // text that another Pounce, or an agent, put there
    if s.app.clipboard().is_null() {
        if let Some(j) = ui.plat.clipboard_text().and_then(|t| serde_json::from_str::<Value>(&t).ok()).filter(|j| j["pounce"].is_string()) {
            s.app.set_clipboard(j);
        }
    }
    let c = s.app.clipboard();
    // what lies in the pool needs no timeline
    if c["pounce"] == "pool" && matches!(id, "object.paste" | "object.pasteInsert") {
        return crate::verbs::media::paste(s, ui, &[]);
    }
    let Some(q) = s.seq().cloned() else {
        ui.set_hint(tr("reason.no_timeline").text);
        return;
    };
    let t = q.rate.snap_down(s.f.t);
    let name = ui.cmds.label(id);
    match (c["pounce"].as_str(), id) {
        (Some("clips"), "object.pasteOnto") => {
            let clips: Vec<ClipRef> = s.target_clips();
            if clips.is_empty() {
                ui.set_hint(s.no_target());
                return;
            }
            let mut ids: Vec<Id> = clips.iter().map(|c| c.id).collect();
            if crate::timeline::linked(ui, s) {
                ids = pn_model::edit::expand_linked(&q, &ids);
            }
            let clips: Vec<String> = ids.iter().map(|i| format!("clip:{i}")).collect();
            let objs: Vec<Obj> = ids.iter().map(|i| Obj::Clip(*i)).take(2.min(ids.len())).collect();
            let label = format!("{name} · {}", s.name(&objs[0]));
            let mut on = ATTRS.map(|a| a.2);
            if q.album {
                on.iter_mut().zip(&crate::photo_copy::PARTS).for_each(|(o, p)| *o = p.2)
            }
            open(ui, Pop::Onto(Chosen { clips, on, keys: 0, serial: None, label, remove: false, photo: q.album }));
        }
        // photos come into the album; which of them are there already is said
        (Some("clips"), _) if q.album => crate::photo_copy::put_in(s, ui, &q, &c, &name),
        (Some("clips"), _) => {
            // the lowest copied track of each kind lands on the first target track of the kind that has auto-select: one row decides where placing and
            // pasting land (A-21), auto-select takes tracks out of it
            let mut moved = c.clone();
            let first = |k: &str| c["clips"].as_array().into_iter().flatten().filter(|x| x["track"] == k).filter_map(|x| x["index"].as_u64()).min();
            for (k, kind) in [("video", TrackKind::Video), ("audio", TrackKind::Audio)] {
                let Some(from) = first(k) else { continue };
                let Some(to) = q.list(kind).iter().position(|t| t.target && t.auto_select && !t.locked) else { continue };
                for x in moved["clips"].as_array_mut().into_iter().flatten().filter(|x| x["track"] == k) {
                    let i = x["index"].as_u64().unwrap_or(0);
                    x["index"] = json!(i - from + to as u64);
                }
            }
            s.app.set_clipboard(moved);
            let n = c["clips"].as_array().map_or(0, Vec::len);
            let what = if n == 1 { c["clips"][0]["clip"]["name"].as_str().unwrap_or("").to_string() } else { s.clips_said(n) };
            let mode = if id == "object.pasteInsert" { "insert" } else { "overwrite" };
            let at = cut::place_time(s, &q);
            let mut args = json!({"op": "paste", "at": fr(&q, at), "mode": mode, "label": format!("{name} · {what}")});
            if mode == "insert" && !crate::timeline::linked(ui, s) {
                args["linked"] = json!(false);
            }
            let o = cut::rippling(s, ui, &name, &[], |s, ui| s.run(ui, "edit", args).map(|o| o.json));
            s.app.set_clipboard(c);
            if let Some(o) = o {
                // selected as after a drop, the playhead on it; the next one goes behind it
                let made: Vec<Id> = o["clips"].as_array().into_iter().flatten().filter_map(pn_commands::id_of).collect();
                cut::take_placed(s, &made);
            }
        }
        (Some("markers"), "object.pasteOnto") => {
            let a = addrs(s, &v.iter().filter(|o| o.kind() == Kind::Marker).cloned().collect::<Vec<_>>());
            let m = &c["markers"][0];
            if a.is_empty() {
                ui.set_hint(tr("obj.other_clipboard").text);
            } else {
                let col = if m["color"].is_string() { m["color"].clone() } else { json!("none") };
                s.run(ui, "param_set", json!({"targets": a, "values": {"label": col, "note": m["note"]}, "label": name}));
            }
        }
        (Some("markers"), _) => {
            let mut calls = vec![];
            for m in c["markers"].as_array().into_iter().flatten() {
                let mut a = m.clone();
                let d: i64 = m["at"].as_str().and_then(|x| x.trim_end_matches('f').parse().ok()).unwrap_or(0);
                a["op"] = json!("add");
                a["at"] = json!(format!("{}f", q.rate.to_frame_round(t) + d));
                picture(&mut a, &q, q.rate.to_frame_round(t));
                calls.push(("marker", a));
            }
            many(s, ui, format!("{name} · {}", Kind::Marker.name()), calls);
        }
        (Some("transition"), _) => {
            let points: Vec<(Id, Edge)> = v
                .iter()
                .filter_map(|o| match o {
                    Obj::Cut(c, e) => Some(joined(&q, *c, *e).map_or((*c, *e), |x| (x.1, Edge::Head))),
                    Obj::Transition(c, e) => Some((*c, *e)),
                    _ => None,
                })
                .collect();
            let points = if points.is_empty() { cut::nearest_cut(s).into_iter().collect() } else { points };
            let calls: Vec<(&'static str, Value)> = points
                .iter()
                .map(|(i, e)| {
                    let mut a = c["transition"].clone();
                    a["op"] = json!("set");
                    a["clips"] = json!([format!("clip:{i}")]);
                    a["edge"] = json!(e.id());
                    ("transition", a)
                })
                .collect();
            if many(s, ui, format!("{name} · {}", Kind::Transition.name()), calls).is_some() {
                if let Some((i, e)) = points.first() {
                    s.sel.replace(Obj::Transition(*i, *e));
                }
            }
        }
        (Some("fx"), _) => {
            let clips = Session::clip_args(&s.target_clips());
            let calls: Vec<(&'static str, Value)> = c["fx"].as_array().into_iter().flatten().map(|x| ("fx", json!({"op": "add", "clips": clips, "type": x["type"], "values": x["values"]}))).collect();
            many(s, ui, format!("{name} · {}", Kind::Fx.name()), calls);
        }
        (Some("tracks"), _) if c["timeline"] == json!(q.id) => {
            let ids: Vec<String> = c["tracks"].as_array().into_iter().flatten().filter_map(|x| x.as_u64()).filter(|i| q.track(*i).is_some()).map(|i| format!("track:{i}")).collect();
            let calls = if ids.is_empty() { vec![] } else { vec![("track", json!({"op": "duplicate", "tracks": ids}))] };
            many(s, ui, format!("{name} · {}", Kind::Track.name()), calls);
        }
        (None, _) => ui.set_hint(tr("obj.empty_clipboard").text),
        _ => ui.set_hint(tr("obj.other_clipboard").text),
    }
}
// ------------------------------------------------------------------ why
fn why(s: &Session, o: &Obj) -> Pop {
    let mut l: Vec<(String, String)> = vec![(tr("obj.why_address").text.into(), s.addr(o))];
    let Some(q) = s.seq() else { return Pop::Why { title: s.name(o), lines: l } };
    let mut add = |k: &'static str, v: String| l.push((tr(k).text.into(), v));
    match o {
        Obj::Clip(i) | Obj::Cut(i, _) => {
            if let Some((k, _, c)) = q.find(*i) {
                let name = if crate::timeline::automatic_name(&k.name) { "" } else { &k.name };
                add("obj.why_track", format!("{} {name}", q.track_label(k.id)).trim_end().to_string());
                if let Some(m) = s.f.p.media.get(&c.media) {
                    add("obj.why_media", m.name.clone());
                }
                if c.has_source() {
                    let (a, b) = c.source_range();
                    add("obj.why_source", format!("{} – {}", a.clock(), b.clock()));
                    let h = |t: Time| if t == Time::MAX { "∞".into() } else { trf("obj.why_frames", &[("n", &q.rate.to_frame(t).to_string())]) };
                    add("obj.why_handles", format!("{} · {}", h(pn_model::edit::handle_head(&s.f.p, c)), h(pn_model::edit::handle_tail(&s.f.p, c))));
                }
                if c.speed != 1.0 || c.reverse {
                    add("obj.why_speed", pn_ui::num!("{}{:.1} %", if c.reverse { "−" } else { "" }, c.speed * 100.0));
                }
                if c.link != 0 {
                    let p: Vec<String> = q.tracks().filter(|t| t.clips.iter().any(|x| x.link == c.link && x.id != c.id)).map(|t| q.track_label(t.id)).collect();
                    add("obj.why_link", p.join(", "));
                }
                let mut off: Vec<&str> = vec![];
                if !c.enabled {
                    off.push(tr("obj.why_off").text);
                }
                if k.muted {
                    off.push(tr("obj.why_track_off").text);
                }
                if !k.solo && q.list(k.kind).iter().any(|t| t.solo) {
                    off.push(tr("obj.why_solo").text);
                }
                if c.kind == ClipKind::Media && s.f.p.media.get(&c.media).is_none_or(|m| m.offline) {
                    off.push(tr("obj.why_offline").text);
                }
                if k.kind == TrackKind::Video && off.is_empty() && s.f.t >= c.start && s.f.t < c.end() {
                    let pos = q.video.iter().position(|t| t.id == k.id).unwrap_or(0);
                    let full = |x: &Clip| x.kind == ClipKind::Media && x.video.is_default(schemas::clip_video().defs[cv::OPACITY].id);
                    if q.video[pos + 1..].iter().filter(|t| !t.muted).any(|t| t.at(s.f.t).is_some_and(|x| x.1.enabled && full(x.1))) {
                        off.push(tr("obj.why_under").text);
                    }
                }
                if !off.is_empty() {
                    add("obj.why_hidden", off.join("; "));
                }
                if k.kind == TrackKind::Audio {
                    let d = &schemas::clip_audio().defs[ca::VOLUME];
                    let v = c.audio.f(schemas::clip_audio(), ca::VOLUME, c.local_time(s.f.t));
                    add("tl.value", format!("{} {}", crate::params::param_name(d), pn_ui::num!("{v:.1} dB")));
                }
            }
        }
        Obj::Transition(i, e) => {
            if let Some((k, n, _)) = q.find(*i) {
                if let Some(x) = crate::timeline::transition_at(&s.f.p, k, n, *e) {
                    add("obj.why_track", q.track_label(k.id));
                    let m = q.rate.to_frame(x.missing.0 + x.missing.1);
                    add("obj.why_transition", if m > 0 { trf("obj.why_frames", &[("n", &m.to_string())]) } else { tr("obj.nothing").text.into() });
                }
            }
        }
        Obj::Marker(i) => {
            if let Some(m) = crate::marks::find(q, *i) {
                add("obj.time", q.rate.timecode(q.rate.to_frame_round(m.t + q.start_tc), q.drop_frame));
                if !m.note.is_empty() {
                    add("obj.note", m.note.clone());
                }
            }
        }
        _ => {}
    }
    Pop::Why { title: format!("{} {}", o.kind().name(), s.name(o)), lines: l }
}
