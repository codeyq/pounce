//! Pointing at something and asking about it (C-59). Whatever is in the window can be pointed at: with ⌥⌘ held (a quasimode, GT-5), with the button in the assistant's column, or by the last
//! entry of every menu that a right press opens. Beside it stands one card (`card.rs`): above what Pounce itself knows of it (`what.rs`), at once and without anybody; below a place to ask
//! the assistant or to say what is wanted. Pointing changes nothing: not the film, not what is chosen, not the page. Only the person points: an agent's hand neither begins it nor writes
//! into the card; what is pointed at is told to agents that ask (`ui_control op=state`).
pub mod card;
pub mod lead;
pub mod what;
use crate::chat::Column;
use crate::session::Session;
use pn_ui::i18n::{Entry, tr};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use what::{Sort, Thing};

pub const STRINGS: &[Entry] = &[
    ("point.field", "Ask, or say what you want…", "问一句，或说你想要什么…"),
    ("point.hint", "Click what you mean · ⇧-click adds one · ↑ ↓ larger, smaller · Esc ends", "点你想问的地方 · 按住 ⇧ 再点可加选 · ↑ ↓ 选大一层、小一层 · Esc 结束"),
    ("point.open", "Open the conversation", "打开对话"),
    ("point.now", "Now {value}", "现在 {value}"),
    ("point.default", "default {value}", "默认 {value}"),
    ("point.range", "from {from} to {to}", "范围 {from} 到 {to}"),
    ("point.set_up", "The assistant is not set up yet. Return leads there.", "助手还没有设置好，按回车前往。"),
    ("point.no_project", "Open a project to ask the assistant.", "打开项目后就能问助手。"),
    ("point.insert", "Write {n} into the message", "把 {n} 写进消息"),
    ("point.along", "Claude is also told: {what}", "同时告诉 Claude：{what}"),
    ("point.waits", "It comes after what the assistant is doing now", "等助手做完手上的事"),
    // what things are called
    ("point.message", "Message", "消息"),
    ("point.text", "Text", "文字"),
    ("point.image", "Image", "图像"),
    ("point.progress", "Progress", "进度"),
    ("point.part", "Part of the window", "界面区域"),
    ("point.choice", "Choice", "选项"),
    ("point.column", "Column", "列"),
    ("point.entry", "Menu entry", "菜单项"),
    ("point.panel", "Panel", "面板"),
    ("point.page", "Page", "页面"),
    ("point.picture", "Picture", "画面"),
    ("point.spot", "This spot", "这个位置"),
    ("point.area", "This area", "这块区域"),
    ("point.on", "on", "开"),
    ("point.is_off", "off", "关"),
    ("point.value_of", "A setting of {what} {name}.", "{what}“{name}”的一项设置。"),
    ("point.lies_in", "In {panel}: {does}", "位于{panel}：{does}"),
    // what they are for
    ("point.s_browser", "Everything that goes into the film: footage, effects, titles, looks.", "影片要用的一切：素材、特效、标题、风格。"),
    ("point.s_viewer", "Shows the film at the playhead, or the footage that is chosen.", "显示播放头处的画面，或选中的素材。"),
    ("point.s_photo_browser", "Your albums, and looks for photos.", "你的相册，以及照片可用的风格。"),
    ("point.s_photo_viewer", "Shows the photo that is chosen.", "显示选中的照片。"),
    ("point.s_photo_shots", "The photos of the album in a row: click one to work on it.", "相册里的照片排成一排，点一张就能处理它。"),
    ("point.s_photo_nodes", "What was changed in the photo, in layers that follow each other.", "对照片做的调整，一层接着一层。"),
    ("point.s_inspector", "All settings of what is chosen.", "所选内容的全部设置。"),
    ("point.s_timeline", "The film from left to right. Clips lie on tracks, and the upper ones cover the lower ones.", "影片从左到右排开。片段放在轨道上，上面的盖住下面的。"),
    ("point.s_shots", "The shots of the film in a row: click one to work on it.", "影片的镜头排成一排，点一个就能处理它。"),
    ("point.s_nodes", "The grade of the shot, in layers that follow each other.", "这个镜头的调色，一层接着一层。"),
    ("point.s_scopes", "Measures the picture: how bright it is, and which colours it has.", "测量画面：有多亮，有哪些颜色。"),
    ("point.s_keyframes", "How values change over time.", "数值怎样随时间变化。"),
    ("point.s_mixer", "How loud every track is, and what its sound goes through.", "每条轨道的音量，和声音经过的处理。"),
    ("point.s_loudness", "How loud the film is on the whole, and how loud it may be.", "影片整体有多响，以及允许多响。"),
    ("point.s_meters", "How loud it is right now.", "此刻的音量。"),
    ("point.s_queue", "What is to be rendered, and how far it is.", "要渲染的任务和进度。"),
    ("point.s_history", "Every step that was done, and can be undone.", "做过的每一步，都可以撤销。"),
    ("point.s_assemble", "Makes a first cut out of the footage.", "用素材自动剪出初版。"),
    ("point.s_extensions", "Panels that others have made.", "他人制作的面板。"),
    ("point.s_clip", "A piece of footage, sound or text in the film.", "影片里的一段画面、声音或文字。"),
    ("point.s_a_photo", "A photo of the album. Whatever is changed, its file stays as it is.", "相册里的一张照片。怎么改，原文件都不变。"),
    ("point.s_track", "A row of the timeline, on which clips lie.", "时间线上的一行，片段放在上面。"),
    ("point.s_a_timeline", "One cut of the film.", "影片的一个剪辑版本。"),
    ("point.s_album", "An album of photos.", "一个照片相册。"),
    ("point.s_a_media", "A file of the project. It stays where it is; the film only uses it.", "项目里的一个文件。文件留在原处，影片只是使用它。"),
    ("point.s_title", "A ready-made title, in which you write your own words.", "现成的标题，放进影片后改成自己的文字。"),
    ("point.s_own", "Effects that you have kept as a preset.", "你存下来的一组特效。"),
    ("point.h_media", "Drag it onto the timeline to use it; a double-click shows it first", "拖到时间线上使用，双击先看看"),
    ("point.h_open", "A double-click opens it", "双击打开"),
    ("point.h_back", "{how}; a double-click resets it", "{how}，双击重置"),
    ("point.h_effect", "Drag it onto a clip; a double-click puts it on the one that is chosen", "拖到片段上，双击则用在所选片段上"),
    ("point.h_transition", "Drag it to where two clips meet", "拖到两个片段相接的地方"),
    ("point.h_place", "Drag it onto the timeline; a double-click puts it at the playhead", "拖到时间线上，双击则放在播放头处"),
    ("point.s_bin", "A folder for footage inside of the project.", "项目里放素材的文件夹。"),
    ("point.s_node", "One layer of changes to the picture. It can be switched off at any time.", "对画面的一层调整，随时可以关掉。"),
    ("point.s_window", "A mask: what its node does happens only where the mask is.", "蒙版：所在节点只调整蒙版覆盖的地方。"),
    ("point.s_fx", "An effect. It can be switched off or removed at any time.", "特效，随时可以关掉或移除。"),
    ("point.s_transition", "How one clip goes over into the next.", "一个片段怎样过渡到下一个。"),
    ("point.s_key", "A value is fixed here. Between two keyframes it goes from one to the other.", "在这里定下一个数值。两个关键帧之间，数值会逐渐变化。"),
    ("point.s_gap", "Time with nothing on this track.", "这条轨道上空着的一段。"),
    ("point.s_cut", "Where a clip begins or ends. Drag it, and the clip gets longer or shorter.", "片段的开头或结尾。拖动它，片段会变长或变短。"),
    ("point.s_still", "A frame that was kept, to compare with. Its grade can be used again.", "存下来的一帧，用来对照，它的调色也能再用。"),
    ("point.s_lut", "A look that is ready to use.", "现成的风格。"),
    ("point.s_job", "Something to be rendered, with its settings.", "一个渲染任务和它的设置。"),
    ("point.s_bus", "The sound of several tracks comes together here.", "几条轨道的声音在这里汇合。"),
    ("point.s_project", "All that belongs to your film, in one file.", "影片的全部内容，存在一个文件里。"),
    ("point.s_version", "One of several grades of this shot.", "这个镜头的几种调色之一。"),
    ("point.s_step", "Something that was done.", "做过的一步操作。"),
    ("point.s_divider", "Drag it to give one side more room.", "拖动它，给一边更多空间。"),
    ("point.s_field", "Something can be typed here.", "在这里输入。"),
    ("point.s_tab", "Shows another part of the panel.", "切换到面板的另一部分。"),
    ("point.s_column", "A column of the list. Click it to sort the list by it.", "列表的一列，点一下按它排序。"),
    ("point.s_toggle", "Switches this on or off.", "打开或关闭此项。"),
    ("point.s_spot", "A place in the picture. Say what should happen here.", "画面上的一个位置。说说想对这里做什么。"),
    ("point.s_area", "A part of the picture. Say what should happen here.", "画面上的一块。说说想对这里做什么。"),
    // what can be asked of them
    ("point.t_off", "Why can't I use this?", "为什么不能用？"),
    ("point.t_first", "What do I have to do first?", "要先做什么？"),
    ("point.t_failed", "Why did that not work?", "为什么不行？"),
    ("point.t_another", "Find another way", "换个办法做到"),
    ("point.t_does", "What does it do here?", "它在这里有什么作用？"),
    ("point.t_set", "Set it for me", "帮我调好"),
    ("point.t_would", "What would happen here?", "点了会怎样？"),
    ("point.t_do", "Do it for me", "帮我做"),
    ("point.t_match", "Match the shot before", "调得和前一个镜头一致"),
    ("point.t_better", "Make it look better", "让画面更好看"),
    ("point.t_steady", "Make it steadier", "让画面更稳"),
    ("point.t_clean", "Clean up the voice", "把人声处理干净"),
    ("point.t_level", "As loud as the others", "音量和其他片段一致"),
    ("point.t_pauses", "Cut out the pauses", "剪掉停顿"),
    ("point.t_read", "Make it easier to read", "让文字更清楚"),
    ("point.t_spell", "Check the spelling", "检查错别字"),
    ("point.t_similar", "The same for similar photos", "相似的照片也这样修"),
    ("point.t_inside", "What is in it?", "里面有什么？"),
    ("point.t_best", "Find the best moments", "找出最好的部分"),
    ("point.t_gaps", "Close the gaps", "去掉空隙"),
    ("point.t_duck", "Quieter music under speech", "说话时压低音乐"),
    ("point.t_changes", "What does it change here?", "它在这里改了什么？"),
    ("point.t_next", "The same for the next shots", "后面的镜头也这样调"),
    ("point.t_weaker", "Weaker", "弱一点"),
    ("point.t_minute", "Make it one minute long", "剪成一分钟"),
    ("point.t_improve", "What could be better?", "哪里可以改进？"),
    ("point.t_settings", "Which settings are right?", "该用什么设置？"),
    ("point.t_reads", "What does it say about this picture?", "它说明画面怎么样？"),
    ("point.t_right", "Put right what is wrong", "有问题就修正"),
    ("point.t_brighter", "Make this brighter", "把这里提亮"),
    ("point.t_out", "Cut this out", "把它抠出来"),
    ("point.t_away", "Take this away", "去掉它"),
    ("point.t_blur", "Make this unrecognisable", "给这里打码"),
    ("point.t_here", "What can I do here?", "这里能做什么？"),
];
/// Things that can be pointed at together.
const MOST: usize = 9;
const NUMBERS: [&str; MOST] = ["①", "②", "③", "④", "⑤", "⑥", "⑦", "⑧", "⑨"];
pub const HAND: &str = "pointing is the person's alone: an agent points at nothing in the window, and writes nothing into the card";

/// Up to three things that fit what is pointed at; pressed, one of them is asked.
pub fn suggestions(t: &Thing, off: bool) -> &'static [&'static str] {
    if off {
        return &["point.t_off", "point.t_first"];
    }
    match t.sort {
        Sort::Message => &["point.t_failed", "point.t_another"],
        Sort::Spot => &["point.t_brighter", "point.t_out", "point.t_away"],
        Sort::Area => &["point.t_brighter", "point.t_out", "point.t_blur"],
        Sort::Value => &["point.t_does", "point.t_set"],
        Sort::Press => &["point.t_would", "point.t_do"],
        Sort::Shot => &["point.t_match", "point.t_better", "point.t_steady"],
        Sort::Sound => &["point.t_clean", "point.t_level", "point.t_pauses"],
        Sort::Words => &["point.t_read", "point.t_spell"],
        Sort::Photo => &["point.t_better", "point.t_similar"],
        Sort::Media => &["point.t_inside", "point.t_best"],
        Sort::Track => &["point.t_gaps", "point.t_improve"],
        Sort::Voice => &["point.t_clean", "point.t_duck"],
        Sort::Node => &["point.t_changes", "point.t_next"],
        Sort::Effect => &["point.t_does", "point.t_weaker"],
        Sort::Timeline => &["point.t_minute", "point.t_improve"],
        Sort::Job => &["point.t_settings"],
        Sort::Scope => &["point.t_reads", "point.t_right"],
        Sort::Thing | Sort::Panel | Sort::Page => &["point.t_here"],
    }
}
/// What was pointed at, with all that is larger.
#[derive(Clone, Debug)]
pub struct Pick {
    pub levels: Vec<Thing>,
    pub level: usize,
    pub data: Value,
    /// Where it was pointed at.
    pub at: Vec2,
}
impl Pick {
    pub fn thing(&self) -> &Thing {
        &self.levels[self.level.min(self.levels.len() - 1)]
    }
}
/// What was asked in the card.
#[derive(Clone, Debug, PartialEq)]
pub struct Sent {
    pub text: String,
    /// The turn that it is; none while it waits.
    pub turn: Option<u64>,
    /// The number that it waits by.
    pub waits: u64,
}
/// What the window knows of it.
#[derive(Default)]
pub struct Point {
    /// ①②③
    pub picks: Vec<Pick>,
    /// The film they are of.
    film: String,
    /// The card is open.
    pub open: bool,
    pub text: String,
    /// It was begun in the column's field.
    moved: bool,
    pub sent: Option<Sent>,
    focus: bool,
    field: Id,
    /// Which card it is; the frame in which something was pointed at last; where the card is.
    no: usize,
    since: u64,
    pub card: Rect,
    /// What the last right press was on.
    right: Vec<Thing>,
    right_at: Vec2,
    /// The menu's entry was chosen.
    pub ask: bool,
    /// While pointing: what is under the pointer, and how much larger a thing is meant.
    over: String,
    level: usize,
    /// What was pointed at stands above the field of the column.
    pub tags: bool,
    /// What agents are told, and when it was pointed at (`Ui::time`).
    told: Vec<Value>,
    told_at: f64,
    /// The height of the answer.
    answer: f32,
    /// What an answer has led to.
    pub lit: Option<lead::Lit>,
    /// What the hint line answers to a command, and the button beside it: a press ends the answer, and may be one on that button.
    pub said: Option<(Rect, String)>,
}
impl Point {
    pub fn close(&mut self) {
        (self.open, self.sent, self.ask, self.moved) = (false, None, false, false);
        self.text.clear();
        if !self.tags {
            self.picks.clear()
        }
    }
    /// What agents read of it.
    pub fn state(&self, now: f64) -> Value {
        if self.told.is_empty() {
            return Value::Null;
        }
        json!({"things": self.told, "seconds_ago": (now - self.told_at).max(0.0).round(), "open": self.open})
    }
    /// The number of a pick, when there are several.
    pub fn number(&self, i: usize) -> &'static str {
        if self.picks.len() > 1 { NUMBERS[i.min(MOST - 1)] } else { "" }
    }
    /// What goes with a message.
    pub fn data(&self) -> Vec<Value> {
        self.picks.iter().map(|p| p.data.clone()).collect()
    }
    /// The frame of the first of them that is a place in a picture.
    pub fn when(&self) -> Option<&what::When> {
        self.picks.iter().find_map(|p| p.thing().when.as_ref().filter(|w| !w.of.is_empty()))
    }
    /// Nothing of it is left, neither for the person nor for agents.
    pub fn forget(&mut self) {
        self.tags = false;
        self.close();
        (self.picks, self.told, self.right, self.lit, self.said) = (vec![], vec![], vec![], None, None)
    }
    /// What is told of one is what it was when it was pointed at.
    fn renumber(&mut self, s: &Session, ui: &Ui) {
        for (i, p) in self.picks.iter_mut().enumerate() {
            if p.data.is_null() {
                p.data = what::data(s, ui, i + 1, &p.levels[p.level.min(p.levels.len() - 1)])
            } else {
                p.data["n"] = json!(i + 1)
            }
        }
        (self.told, self.told_at) = (self.data(), ui.time())
    }
}
fn again(s: &mut Session, ui: &Ui) {
    let mut p = std::mem::take(&mut s.win.point);
    p.renumber(s, ui);
    s.win.point = p
}
/// Something is pointed at: the card stands beside it. `more`: beside what is pointed at already.
pub fn pick(s: &mut Session, ui: &mut Ui, mut levels: Vec<Thing>, level: usize, at: Vec2, more: bool) {
    if levels.is_empty() {
        return;
    }
    levels.iter_mut().for_each(|t| (t.page, t.paged) = (s.page, s.open));
    let film = s.app.engine.doc.uuid();
    let p = &mut s.win.point;
    p.film = film;
    if !(more && p.open && p.sent.is_none()) {
        p.close();
        (p.picks, p.tags) = (vec![], false);
        p.no += 1
    }
    let it = Pick { level: level.min(levels.len() - 1), levels, data: Value::Null, at };
    // (the same twice is once)
    let same = |x: &Pick| x.thing().path == it.thing().path && x.thing().addr == it.thing().addr && x.thing().picture == it.thing().picture && x.thing().name == it.thing().name;
    if let Some(i) = p.picks.iter().position(same) {
        if p.picks.len() > 1 {
            p.picks.remove(i);
        }
    } else if p.picks.len() < MOST {
        p.picks.push(it)
    }
    (p.open, p.focus, p.since) = (true, true, ui.frame_no());
    ui.card_takes_keys();
    again(s, ui);
    ui.relayout();
    ui.repaint()
}
/// What was pointed at is of the film that was open then: in another one nothing is left of it. (Before anybody can ask what is pointed at.)
pub fn film(s: &mut Session, column: &mut Column) {
    let p = &s.win.point;
    if p.picks.is_empty() && p.told.is_empty() && p.right.is_empty() || p.film == s.app.engine.doc.uuid() {
        return;
    }
    card::leave(s, column);
    s.win.point.forget()
}
/// A larger or a smaller thing is meant.
fn step(s: &mut Session, ui: &mut Ui, up: bool) {
    let p = &mut s.win.point;
    let Some(x) = p.picks.last_mut() else { return };
    x.level = if up { (x.level + 1).min(x.levels.len() - 1) } else { x.level.saturating_sub(1) };
    x.data = Value::Null;
    again(s, ui);
    ui.relayout()
}
pub fn larger(s: &mut Session, ui: &mut Ui) {
    step(s, ui, true)
}
/// The commands of it. False: it is another's.
pub fn run(s: &mut Session, ui: &mut Ui, id: &str) -> bool {
    match id {
        "assistant.point" | "assistant.ask" if s.app.is_copy() => ui.say(tr("replay.not_here").text),
        "assistant.point" | "assistant.ask" if s.driven || ui.done_for() != 0 => ui.held_back(HAND),
        "assistant.point" => {
            let on = !ui.pointing();
            ui.point(on)
        }
        "assistant.ask" => s.win.point.ask = true,
        _ => return false,
    }
    true
}
pub fn update(s: &Session, ui: &mut Ui) {
    let copy = s.app.is_copy();
    for id in ["assistant.point", "assistant.ask"] {
        ui.cmds.enable(id, if copy { Err(tr("replay.not_here").text) } else { Ok(()) })
    }
    ui.cmds.set_on("assistant.point", ui.pointing() && !ui.pointing_by_keys());
}
/// Once per pass, when everything else is drawn.
pub fn frame(s: &mut Session, chat: &mut Column, ui: &mut Ui) {
    let copy = s.app.is_copy();
    ui.may_point(!copy);
    if copy {
        return;
    }
    let theirs = ui.done_for() != 0;
    // something was said, and the person wants to know more
    for m in ui.drain::<pn_ui::core::popup::AskToast>() {
        if !theirs && !s.driven {
            pick(s, ui, vec![Thing::message(&m.text, m.rect)], 0, vec2(m.rect.cx(), m.rect.y), false)
        }
    }
    if ui.input.pressed.is_some() {
        if let Some((r, text)) = s.win.point.said.take().filter(|x| !theirs && !s.driven && x.0.contains(ui.input.pointer_at())) {
            pick(s, ui, vec![Thing::message(&text, r)], 0, vec2(r.cx(), r.y), false)
        }
    }
    // a right press: what it was on is remembered for the last entry of its menu; where there is no menu, the card is
    if let Some(at) = ui.right_press().filter(|p| !theirs && !s.driven && !(s.win.point.open && s.win.point.card.contains(*p))) {
        let v = what::at(s, ui, at, None);
        if ui.just_opened() {
            let film = s.app.engine.doc.uuid();
            (s.win.point.right, s.win.point.right_at, s.win.point.film) = (v, at, film)
        } else {
            pick(s, ui, v, 0, at, false)
        }
    } else if std::mem::take(&mut s.win.point.ask) {
        let (v, at) = (std::mem::take(&mut s.win.point.right), s.win.point.right_at);
        // (by a key, or from the menu bar: what is worked on)
        let (v, at) = if v.is_empty() {
            let at = ui.subject_place().map_or(ui.screen().center(), |r| vec2(r.cx(), r.cy()));
            (what::at(s, ui, at, None), at)
        } else {
            (v, at)
        };
        pick(s, ui, v, 0, at, false)
    } else if !ui.any_popup() && ui.commands_pending() == 0 {
        s.win.point.right.clear()
    }
    let (button, no) = (ui.pointing() && !ui.pointing_by_keys(), s.win.point.no);
    pointing(s, ui);
    // what was begun in the column, before its button was pressed, goes on in the card
    if button && s.win.point.no != no && crate::chat::shown(ui) && !s.driven {
        let text = chat.take_text();
        (s.win.point.moved, s.win.point.text) = (!text.trim().is_empty(), text)
    }
    lead::frame(s, ui);
    ui.keep_places(s.win.point.open || s.win.point.lit.is_some());
    if s.win.point.open {
        marks(s, ui);
        card::show(s, chat, ui)
    }
}
/// Everything under the pointer is framed and named, and a press picks it.
fn pointing(s: &mut Session, ui: &mut Ui) {
    let keys = ui.take_point_keys();
    let pressed = ui.take_pointed();
    if !ui.pointing() && pressed.is_none() {
        (s.win.point.level, s.win.point.over) = (0, String::new());
        return;
    }
    let p = pressed.map_or(ui.point_down().unwrap_or(ui.input.pointer_at()), |x| x.from);
    let area = match pressed {
        Some(x) => x.area(),
        None => ui.point_down().and_then(|a| pn_ui::core::point::Pressed { from: a, to: ui.input.pointer_at(), more: false }.area()),
    };
    // (in the card nothing is pointed at)
    let own = s.win.point.open && s.win.point.card.contains(p);
    let mut v = if own { vec![] } else { what::at(s, ui, p, area) };
    let first = v.first().map_or(String::new(), |t| format!("{}{}{}", t.path, t.addr, t.name));
    if s.win.point.over != first {
        (s.win.point.over, s.win.point.level) = (first, 0)
    }
    for k in keys {
        match k {
            Key::Up => s.win.point.level = (s.win.point.level + 1).min(v.len().saturating_sub(1)),
            Key::Down => s.win.point.level = s.win.point.level.saturating_sub(1),
            _ => ui.point(false),
        }
    }
    let level = s.win.point.level.min(v.len().saturating_sub(1));
    if let Some(x) = pressed {
        // (the button that began it ends it)
        let ends = v.first().is_some_and(|t| t.command == "assistant.point");
        if !ends && !own {
            pick(s, ui, std::mem::take(&mut v), level, x.from, x.more);
        }
        if !x.more && !own {
            ui.point(false)
        }
        return;
    }
    ui.set_hint(tr("point.hint").text);
    ui.cursor(Cursor::Crosshair);
    ui.repaint_after(0.1);
    let Some(t) = v.get(level) else { return };
    let (r, words) = (t.rect, if t.name == t.kind { t.name.clone() } else { format!("{} · {}", t.kind, t.name) });
    ui.over_all(t.win, |ui| {
        ui.push_scope_id(Id::new("point"), "point");
        outline(ui, r);
        label(ui, r, &words);
        ui.pop_scope()
    })
}
/// The frame about something.
fn outline(ui: &mut Ui, r: Rect) {
    let t = ui.theme;
    let full = ui.screen().inset(1.5);
    let r = rect(r.x - 2.0, r.y - 2.0, r.w + 4.0, r.h + 4.0).intersect(&full);
    ui.draw.stroke(rect(r.x - 1.0, r.y - 1.0, r.w + 2.0, r.h + 2.0), R4, 1.0, t.casing);
    ui.draw.stroke(r, R4, 2.0, t.accent);
}
fn label(ui: &mut Ui, r: Rect, words: &str) {
    let (t, full) = (ui.theme, ui.screen());
    let w = (ui.draw.text.width(words, T11.weight(500)).ceil() + 16.0).min(360.0);
    // above it, else below, else inside
    let y = if r.y >= 28.0 {
        r.y - 26.0
    } else if r.b() + 28.0 <= full.b() {
        r.b() + 6.0
    } else {
        r.y + 6.0
    };
    let b = rect(r.x.min(full.r() - w - 6.0).max(6.0), y, w, 20.0);
    ui.draw_popover(b, R4);
    ui.draw.text_elided(b.inset2(8.0, 0.0), words, T11.weight(500), t.text_1, Align::Left, Elide::End);
    ui.node(Id::NONE, "here", b, Role::Badge, words, |_| {});
}
/// What is pointed at has a frame while the card is open; of several each has its number.
fn marks(s: &Session, ui: &mut Ui) {
    let p = &s.win.point;
    for (i, x) in p.picks.iter().enumerate() {
        let t = x.thing();
        let Some(r) = what::now(ui, t) else { continue };
        let n = p.number(i);
        let of = t.floats;
        ui.mark_layer(t.win, of, |ui| {
            ui.push_scope_id(Id::new("point"), "point");
            outline(ui, r);
            if !n.is_empty() {
                let th = ui.theme;
                let full = ui.screen();
                let c = rect((r.x - 11.0).clamp(2.0, full.r() - 22.0), (r.y - 11.0).clamp(2.0, full.b() - 22.0), 20.0, 20.0);
                            ui.draw.circle(vec2(c.cx(), c.cy()), 10.0, th.accent);
                ui.draw.text_in(c, &(i + 1).to_string(), N11.weight(600), pn_ui::theme::ON_LIT, Align::Center);
                            ui.node(Id::NONE, ("number", i), c, Role::Badge, n, |_| {});
            }
            ui.pop_scope()
        })
    }
}
