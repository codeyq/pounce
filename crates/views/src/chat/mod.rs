//! 助手 / Assistant (C-58): a column at the right of every page in which the person talks with Claude, and Claude works in the open project. The conversation, the
//! program and what is kept are the command `chat` (`pn_commands::chat`); here is what is seen of it.
//!
//! Everything in the column is the person's hand: what an agent does in the window (`Session::driven`) types nothing here, presses nothing and answers nothing, and
//! neither does the assistant itself. What was said is laid out once and then only drawn, what is out of sight not at all, so that a text that is being written
//! costs a frame next to nothing.
mod text;
use crate::agent;
use crate::session::{Page, Session};
use parking_lot::Mutex;
use pn_base::{Rect, rect, vec2};
use pn_commands::chat::program::Pays;
use crate::deeds::{self, Deed, Why};
use pn_commands::chat::{self, Item, Look, Phase, Problem, Step, Went, What};
use pn_ui::i18n::{Entry, pick, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const STRINGS: &[Entry] = &[
    ("chat.name", "Assistant", "助手"),
    ("chat.message", "Message", "消息"),
    ("chat.hint", "Say what you want done", "说说想怎么做"),
    ("chat.send", "Send", "发送"),
    ("chat.stop", "Stop", "停止"),
    ("chat.keys", "Return sends, ⇧Return is a new line", "回车发送，⇧回车换行"),
    ("chat.earlier", "Earlier conversations", "之前的对话"),
    ("chat.none_earlier", "This project has no earlier conversations", "此项目没有之前的对话"),
    ("chat.more", "More", "更多"),
    ("chat.hide", "Hide", "隐藏"),
    ("chat.choose", "Choose the program…", "选择程序…"),
    ("chat.begin", "What shall we do?", "想做点什么？"),
    ("chat.try1", "Cut the pauses out of this interview", "剪掉这段采访里的停顿"),
    ("chat.try2", "Match these shots to the first one", "把这些镜头调得和第一个一致"),
    ("chat.try3", "Make a one-minute cut of the best moments", "用最好的片段剪一条一分钟的短片"),
    ("chat.try4", "Add subtitles to this video", "给这段视频加字幕"),
    ("chat.try5", "Pick the sharpest photo of each burst", "从每组连拍里挑出最清晰的一张"),
    ("chat.try6", "Give these photos the look of the first one", "把这些照片调成第一张的风格"),
    ("chat.try7", "Bring the voices to the same loudness", "把各段人声调到一样响"),
    // what is meant by "this"
    ("chat.about_sel", "{n} selected", "已选 {n} 项"),
    ("chat.about_frame", "This frame", "这一帧"),
    ("chat.add_frame", "Let Claude see this frame", "让 Claude 看这一帧"),
    ("chat.without", "Leave out: {what}", "不提供：{what}"),
    // the notice
    ("chat.notice", "Before you begin", "开始之前"),
    ("chat.notice1", "The assistant runs Claude Code, which you have installed on this Mac, and works in the open project.", "助手会运行你在本机安装的 Claude Code，并在打开的项目中操作。"),
    ("chat.notice2", "Sent to Claude: what you type and point at, names and other text of the project, transcripts, and single frames when Claude looks at them.", "会发送给 Claude：你输入和指出的内容、项目中的名称等文字、转写文本，以及 Claude 需要查看的单帧画面。"),
    ("chat.notice3", "Your footage itself is not uploaded.", "不会上传素材本身。"),
    ("chat.notice4", "Usage counts on your own Claude plan or account.", "用量计入你自己的 Claude 订阅或账户。"),
    ("chat.agree", "Agree and begin", "同意并开始"),
    // what it is paid with
    ("chat.on_plan", "On your Claude plan", "使用你的 Claude 订阅"),
    ("chat.on_key", "Billed to your API account", "按你的 API 账户计费"),
    ("chat.on_cloud", "Billed to your cloud account", "按你的云服务账户计费"),
    ("chat.on_credits", "On paid credits beyond your plan", "使用订阅之外的付费额度"),
    ("chat.on_gateway", "Through {host}", "经由 {host}"),
    ("chat.on_unknown", "Pounce cannot tell how this is billed", "Pounce 无法得知如何计费"),
    ("chat.ask_key", "This would be billed to an API key or a Console account, not to your Claude plan.", "这将计入 API 密钥或 Console 账户，而不是你的 Claude 订阅。"),
    ("chat.ask_cloud", "This would be billed to an account with a cloud provider, not to your Claude plan.", "这将计入云服务商的账户，而不是你的 Claude 订阅。"),
    ("chat.ask_credits", "Your plan is used up. Going on would use paid credits.", "订阅额度已用完，继续将使用付费额度。"),
    ("chat.ask_gateway", "This would go to {host}, which Claude Code is set to use, and may be billed there. It is not your Claude plan.", "内容会发送到 Claude Code 所设置的 {host}，并可能在那里计费，而不是你的 Claude 订阅。"),
    ("chat.ask_unknown", "Claude Code does not say that this counts on your Claude plan. It may go to another service that Claude Code is set to use, and be billed there.", "Claude Code 没有说明这会计入你的 Claude 订阅。内容可能会发送到 Claude Code 所设置的其他服务，并在那里计费。"),
    ("chat.unsent", "Nothing was sent.", "没有发送任何内容。"),
    ("chat.not_now", "Not now", "暂不"),
    ("chat.all_the_same", "Go on all the same", "仍然继续"),
    // what goes on
    ("chat.starting", "Starting…", "正在启动…"),
    ("chat.working", "Working…", "正在处理…"),
    ("chat.stopping", "Stopping…", "正在停止…"),
    ("chat.waiting", "No connection. Trying again…", "没有连接，正在重试…"),
    ("chat.elsewhere", "The assistant is working in another project", "助手正在另一个项目中工作"),
    ("chat.stopped", "Stopped", "已停止"),
    ("chat.goes_on", "The conversation goes on. What was said before is kept by Claude Code and not shown here.", "继续之前的对话。先前的内容由 Claude Code 保存，不在此显示。"),
    ("chat.undone", "Undone", "已撤销"),
    ("chat.undo", "Undo what the assistant did", "撤销助手的操作"),
    ("chat.show", "Show", "显示"),
    ("chat.replay", "Watch how it was done", "看看是怎么做的"),
    ("chat.copy", "Copy", "拷贝"),
    ("chat.looked", "Looked at the project", "查看项目"),
    ("chat.idle", "The assistant is not working", "助手没有在工作"),
    ("chat.no_turn", "The assistant has changed nothing", "助手没有做任何更改"),
    ("chat.link", "Open this address?", "打开此地址？"),
    ("chat.open", "Open", "打开"),
    // what is wrong
    ("chat.p_none", "Claude Code is not installed on this Mac.", "本机没有安装 Claude Code。"),
    ("chat.p_none2", "The assistant needs it. Install it, sign in, and come back.", "助手需要它。请安装并登录后再回来。"),
    ("chat.get", "Get Claude Code", "获取 Claude Code"),
    ("chat.p_another", "That program is not Claude Code.", "所选程序不是 Claude Code。"),
    ("chat.p_old", "This version of Claude Code cannot be used here. Update it and try again.", "此版本的 Claude Code 无法使用。请更新后重试。"),
    ("chat.p_out", "You are not signed in to Claude Code.", "你还没有登录 Claude Code。"),
    ("chat.p_out2", "Sign in in Terminal, then come back and try again.", "请在终端中登录，然后回来重试。"),
    ("chat.sign_in", "Sign in in Terminal", "在终端中登录"),
    ("chat.p_limit", "The limit of your plan is reached.", "已达到订阅的用量上限。"),
    ("chat.p_until", "It is free again at {time}.", "{time} 后恢复。"),
    ("chat.p_net", "Claude cannot be reached. Is this Mac online?", "无法连接 Claude。本机是否已联网？"),
    ("chat.p_busy", "Claude is overloaded at the moment.", "Claude 目前负载过高。"),
    ("chat.p_ended", "Claude Code ended unexpectedly.", "Claude Code 意外退出。"),
    ("chat.p_unread", "Pounce cannot read what Claude Code writes. An update of either may help.", "Pounce 无法读取 Claude Code 的输出。更新其中之一或许有用。"),
    ("chat.p_gone", "Claude Code no longer has this conversation.", "Claude Code 中已没有此对话。"),
    ("chat.p_reach", "Claude Code could not reach Pounce.", "Claude Code 无法连接 Pounce。"),
    ("chat.p_more", "Claude Code would have more here than the commands of Pounce ({tool}), so it was not used.", "Claude Code 在此会拥有 Pounce 命令之外的工具（{tool}），因此没有使用。"),
    ("chat.p_other", "Claude Code says: {said}", "Claude Code 提示：{said}"),
    ("chat.again", "Try again", "重试"),
    // what waits
    ("chat.hint_next", "Write the next message", "写下一条消息"),
    ("chat.queue", "Queue", "排队"),
    ("chat.waits", "Waiting messages", "排队的消息"),
    ("chat.now", "Send now", "立即发送"),
    ("chat.change", "Edit", "编辑"),
    ("chat.sooner", "Move up", "上移"),
    ("chat.unqueue", "Remove", "移除"),
    ("chat.held_stop", "Stopped. Waiting messages are not sent", "已停止，排队的消息暂不发送"),
    ("chat.held_wrong", "Waiting messages are sent when this is solved", "问题解决后再发送排队的消息"),
    ("chat.held_away", "Waiting messages were held while you were elsewhere", "你离开期间，排队的消息已暂停"),
    ("chat.go_on", "Go on", "继续"),
    // which model answers
    ("chat.model", "Model", "模型"),
    ("chat.effort", "Thinking", "思考强度"),
    ("chat.as_there", "As in Claude Code", "与 Claude Code 相同"),
    ("chat.e_low", "Low", "低"),
    ("chat.e_medium", "Medium", "中"),
    ("chat.e_high", "High", "高"),
    ("chat.e_xhigh", "Very high", "很高"),
    ("chat.e_max", "Highest", "最高"),
    ("chat.p_model", "{name} cannot be used with your account. It is as before again.", "你的账户无法使用 {name}，已换回之前的选择。"),
    ("chat.p_model_own", "{name}, which Claude Code is set to, cannot be used with your account. Choose another model below.", "Claude Code 设定的 {name} 无法用于你的账户。请在下方选择其他模型。"),
];
/// Where Claude Code is to be had, as its maker says it.
const GET: &str = "https://code.claude.com/docs/en/setup";
/// Messages that wait and are seen at once; the rest is scrolled to.
const ROWS: usize = 4;
const SHOWN: &str = "layout/assistant";
const HAND: &str = "the assistant is the person's alone: an agent's gestures write nothing to it and press nothing there";

/// The column is shown, on every page.
pub fn shown(ui: &Ui) -> bool {
    ui.persist.bool(SHOWN).unwrap_or(false)
}
pub fn show(ui: &mut Ui, on: bool) {
    if on { ui.persist.set_bool(SHOWN, true) } else { ui.persist.remove(SHOWN) }
    ui.relayout()
}
/// Cuts the column off the room for the page.
pub fn cut(ui: &mut Ui, r: &mut Rect) -> Option<Rect> {
    if !shown(ui) {
        return None;
    }
    let most = (0.45 * r.w).round().max(280.0);
    let v = Split::x("window.assistant").pane(Pane::flex(640.0)).pane(Pane::fixed(344.0, 280.0, most)).show(ui, *r);
    *r = v[0];
    Some(v[1])
}
/// What its commands can do now: once per frame.
pub fn update(s: &Session, ui: &mut Ui) {
    ui.cmds.set_on("panel.assistant", shown(ui));
    // (around a copy of a project there is nobody to talk with)
    let open = if s.app.is_copy() { Err(tr("replay.not_here").text) } else if s.open { Ok(()) } else { Err(tr("view.no_project").text) };
    ui.cmds.enable("panel.assistant", open);
    let idle = s.app.chat.phase() == Phase::Idle;
    ui.cmds.enable("assistant.new", if open.is_err() { open } else if idle { Ok(()) } else { Err(tr("chat.working").text) });
    ui.cmds.enable("assistant.stop", if idle { Err(tr("chat.idle").text) } else { Ok(()) });
    let some = s.win.chat.last.is_some_and(|t| t.1 > 0) && idle;
    ui.cmds.enable("assistant.undo", if some { Ok(()) } else { Err(tr("chat.no_turn").text) });
}
/// The commands of the column. False: it is another's.
pub fn run(s: &mut Session, ui: &mut Ui, id: &str) -> bool {
    match id {
        "panel.assistant" | "assistant.new" | "assistant.stop" | "assistant.undo" if s.app.is_copy() => ui.say(tr("replay.not_here").text),
        "panel.assistant" => {
            let on = !shown(ui);
            show(ui, on);
            s.win.chat.focus = on && !s.driven
        }
        "assistant.stop" if ui.done_for() == 0 => stop(s, ui),
        "assistant.new" | "assistant.stop" | "assistant.undo" => {
            if s.driven {
                ui.held_back(HAND);
                return true;
            }
            match (id, s.win.chat.last) {
                ("assistant.new", _) => {
                    s.run(ui, "chat", json!({"op": "new"}));
                    show(ui, true);
                    s.win.chat.focus = true
                }
                (_, Some((turn, _))) => undo(s, ui, turn),
                _ => {}
            }
        }
        _ => return false,
    }
    true
}
/// The person stops it: also while it, or another agent, operates the window.
fn stop(s: &mut Session, ui: &mut Ui) {
    if ui.done_for() != 0 {
        return ui.held_back(HAND);
    }
    let app = s.app.clone();
    app.activity.for_driver(String::new(), || s.run(ui, "chat", json!({"op": "stop"})));
}
fn undo(s: &mut Session, ui: &mut Ui, turn: u64) {
    s.run(ui, "chat", json!({"op": "undo", "turn": turn, "label": tr("chat.undo").text}));
}
/// What the session knows of the column.
#[derive(Default)]
pub struct Seat {
    /// The field gets the keyboard.
    focus: bool,
    /// The last turn of the conversation that is shown, and how many of its steps are part of the project.
    last: Option<(u64, usize)>,
}
/// What of the window goes with a message, so that "this" means something.
struct About {
    what: &'static str,
    shown: String,
    is: Value,
    /// The frame of something else than of the playhead: a timeline or a recording, and the second of it.
    of: Option<(String, Option<f64>)>,
}
impl About {
    fn new(what: &'static str, shown: String, is: Value) -> About {
        About { what, shown, is, of: None }
    }
    fn sent(self) -> Value {
        let mut v = json!({"what": self.what, "shown": self.shown, "is": self.is});
        if let Some((of, secs)) = self.of {
            (v["of"], v["seconds"]) = (json!(of), json!(secs))
        }
        v
    }
}
/// The column.
pub struct Column {
    look: Arc<Look>,
    of: String,
    at: Option<Instant>,
    text: String,
    /// What was taken out of the next message.
    without: BTreeSet<&'static str>,
    frame: bool,
    pages: HashMap<u64, text::Page>,
    /// Steps that are opened.
    open: HashSet<u64>,
    /// Steps that follow each other, as they are told (by the first of them; as long as they are the same).
    told: HashMap<u64, (u64, Arc<Vec<Row>>)>,
    /// The end of the conversation is kept in sight.
    stick: bool,
    last_y: f64,
    asked: usize,
    /// How many steps of each turn can be taken back, for this state of the history.
    left: (u64, usize, HashMap<u64, usize>),
    counted: Option<Instant>,
    choose: Option<Arc<Mutex<Option<Ticket<Vec<PathBuf>>>>>>,
    /// How high the field is.
    field: f32,
    /// The person has pressed Send a moment after an agent did something in the window.
    later: bool,
    /// The place that the message in the field had among those that wait.
    place: Option<usize>,
    /// The field, as it was drawn last.
    written: Id,
}
impl Default for Column {
    fn default() -> Self {
        Column { look: Arc::default(), of: String::new(), at: None, text: String::new(), without: Default::default(), frame: false, pages: Default::default(), open: Default::default(), told: Default::default(), stick: true, last_y: 0.0, asked: 0, left: (u64::MAX, 0, HashMap::new()), counted: None, choose: None, field: 0.0, later: false, place: None, written: Id::NONE }
    }
}
impl Column {
    /// What there is to see: looked at again when it is another, and now and then for what comes from outside.
    fn refresh(&mut self, s: &mut Session, ui: &mut Ui) {
        let of = s.app.engine.doc.uuid();
        let old = self.at.is_none_or(|a| a.elapsed() > Duration::from_secs(3));
        if self.at.is_none() {
            let w = ui.waker();
            s.app.chat.on_change(move || w.wake())
        }
        if old || of != self.of || s.app.chat.revision() != self.look.rev {
            if of != self.of {
                (self.stick, self.pages, self.place) = (true, HashMap::new(), None)
            }
            self.look = Arc::new(s.app.chat.look(&of));
            (self.of, self.at) = (of, Some(Instant::now()));
            let there: HashSet<u64> = self.look.items.iter().map(|i| i.n).collect();
            self.pages.retain(|n, _| there.contains(n));
            self.told.retain(|n, _| there.contains(n));
        }
        if self.look.agreed && self.look.program.is_some() && !s.driven {
            s.app.chat.ahead()
        }
        // a message that could not be sent is in the field again
        if let Some(m) = s.app.chat.take_back() {
            if self.text.trim().is_empty() {
                self.text = m.text.clone()
            } else {
                // (something else has been written meanwhile: neither is lost)
                s.app.chat.wait_first(&self.of, &m);
                self.at = None
            }
        }
        // (a drag makes a revision with every frame: that is looked at a few times a second)
        let (rev, pos) = (s.app.engine.doc.revision(), self.look.items.len());
        if (self.left.0, self.left.1) != (rev, pos) {
            if self.counted.is_none_or(|t| t.elapsed() > Duration::from_millis(200)) {
                let turns: BTreeSet<u64> = self.look.items.iter().rev().take(400).map(|i| i.turn).filter(|t| *t > 0).collect();
                self.left = (rev, pos, chat::left(&s.app, &turns));
                self.counted = Some(Instant::now())
            } else {
                ui.repaint_after(0.2)
            }
        }
        s.win.chat.last = self.look.turn.map(|t| (t, self.left.2.get(&t).copied().unwrap_or(0)));
        if let Some(t) = self.choose.clone() {
            let got = t.lock().as_ref().and_then(Ticket::poll);
            if let Some(v) = got {
                self.choose = None;
                if let Some(p) = v.first() {
                    self.tell(s, ui, json!({"op": "choose", "path": p}))
                }
            }
        }
    }
    /// A command of the person's; an agent's hand gives none.
    fn tell(&mut self, s: &mut Session, ui: &mut Ui, a: Value) {
        if s.driven {
            return ui.held_back(HAND);
        }
        s.run(ui, "chat", a);
        self.at = None;
        ui.repaint()
    }
    // ---------------------------------------------------------------- for the card of what is pointed at (C-59)
    /// Something can be said to it: the program is there and the person has agreed.
    pub(crate) fn able(&mut self, s: &Session) -> bool {
        if self.at.is_none_or(|a| a.elapsed() > Duration::from_secs(3)) {
            self.look = Arc::new(s.app.chat.look(&s.app.engine.doc.uuid()));
            self.at = Some(Instant::now())
        }
        self.look.program.is_some() && self.look.agreed
    }
    /// What was written elsewhere goes on in the field of the column.
    pub(crate) fn begin(&mut self, s: &mut Session, text: &str) {
        if self.text.trim().is_empty() {
            self.text = text.into()
        } else {
            self.text = format!("{}\n{text}", self.text.trim_end())
        }
        s.win.chat.focus = !s.driven
    }
    /// What the person has written in the field, which goes on elsewhere.
    pub(crate) fn take_text(&mut self) -> String {
        std::mem::take(&mut self.text)
    }
    /// A message about what is pointed at: its turn, or the number that it waits by.
    pub(crate) fn ask(&mut self, s: &mut Session, ui: &mut Ui, text: &str) -> Option<(Option<u64>, u64)> {
        if s.driven {
            ui.held_back(HAND);
            return None;
        }
        let about: Vec<Value> = self.about(s, ui, true).into_iter().map(About::sent).collect();
        let o = s.run(ui, "chat", json!({"op": "send", "text": text, "about": about}))?;
        self.at = None;
        self.without.clear();
        self.stick = true;
        Some((o.json["turn"].as_u64(), o.json["waits"].as_u64().unwrap_or(0)))
    }
    /// What goes with a question of the card besides what is pointed at, in words.
    pub(crate) fn along(&self, s: &Session, ui: &Ui) -> String {
        let mut v = self.about(s, ui, true);
        v.retain(|a| a.what != "pointed");
        // (a picture is the most that goes)
        v.sort_by_key(|a| a.what != "frame");
        let v: Vec<String> = v.into_iter().map(|a| a.shown).collect();
        if v.is_empty() { String::new() } else { trf("point.along", &[("what", &v.join(" · "))]) }
    }
    /// What came of a message, in a few lines: the turn that it is by now, and how high all of it is.
    pub(crate) fn brief(&mut self, s: &mut Session, ui: &mut Ui, r: Rect, sent: &crate::point::Sent) -> (Option<u64>, f32) {
        self.refresh(s, ui);
        let look = self.look.clone();
        let said = |i: &&Arc<Item>| matches!(&i.what, What::Said { text, .. } if *text == sent.text);
        let turn = sent.turn.or_else(|| if look.queue.iter().any(|m| m.n == sent.waits) { None } else { look.items.iter().rev().find(said).map(|i| i.turn) });
        let of: Vec<Arc<Item>> = look.items.iter().filter(|i| turn == Some(i.turn) && !matches!(i.what, What::Said { .. })).cloned().collect();
        let runs = look.phase != Phase::Idle && turn.is_some() && look.turn == turn;
        let requests: Vec<agent::Request> = s.agent.waiting().into_iter().filter(|q| q.client == chat::NAME).collect();
        let id = ui.id_of("answer");
        if runs {
            // (the end is kept in sight while it is written)
            ui.scroll_state(id).y = 1e9
        }
        ScrollArea::vertical("answer").pad(0.0).gap(0.0).show(ui, r, |ui| {
            if turn.is_none() {
                note(ui, "waits", tr("point.waits").text)
            }
            let mut next = 0;
            while next < of.len() {
                next += self.item(ui, s, &of[next..], &look.items)
            }
            for q in &requests {
                agent::request(s, ui, q)
            }
            if runs {
                self.busy(ui, &look)
            } else if look.phase == Phase::Idle {
                if let Some(p) = look.asks {
                    self.pays(ui, s, p)
                } else if let Some(p) = &look.problem {
                    self.problem(ui, s, p)
                }
            }
            let calls = turn.and_then(|t| calls(&look.items, t)).filter(|_| !runs);
            let mut acts = vec![];
            if turn.is_some_and(|t| self.left.2.get(&t).is_some_and(|n| *n > 0)) && !runs {
                acts.push(("undo", "undo", tr("chat.undo")))
            }
            if calls.is_some() {
                acts.push(("replay", "play", tr("chat.replay")))
            }
            acts.push(("open", "comment", tr("point.open")));
            match (row(ui, -6.0, &acts), turn) {
                (Some(_), _) if s.driven => ui.held_back(HAND),
                (Some("undo"), Some(t)) => undo(s, ui, t),
                (Some("open"), _) => {
                    s.win.point.close();
                    self.stick = true;
                    show(ui, true)
                }
                (Some(_), Some(t)) => {
                    if let Some(c) = calls {
                        crate::replay::show_turn(s, c.0, c, &asked(&look.items, t));
                        s.win.point.close()
                    }
                }
                _ => {}
            }
        });
        if look.phase != Phase::Idle {
            ui.repaint_after(0.1)
        }
        (turn, ui.scroll_state(id).ch as f32)
    }
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        self.refresh(s, ui);
        let look = self.look.clone();
        let pressed = std::cell::Cell::new(None::<String>);
        let panel = Panel::new("assistant", tr("chat.name")).tools(|ui| {
            let o = IconButton::new("more", Caption::keyed("more", tr("chat.more").text)).show(ui);
            let pick = ui.menu_button(&o, || {
                let mut m = Menu::new();
                for (k, l) in [("chat.model", models(&look)), ("chat.effort", efforts(&look))] {
                    if let Some(l) = l {
                        m = m.sub(format!("{}##{k}", tr(k).text), l)
                    }
                }
                let m = if look.models.is_empty() && look.efforts.is_empty() { m } else { m.sep() };
                m.item("choose", tr("chat.choose").text).item("hide", tr("chat.hide").text)
            });
            let h = IconButton::new("history", Caption::keyed("earlier", tr("chat.earlier").text)).unavailable(look.conversations.is_empty().then(|| tr("chat.none_earlier").text)).show(ui);
            let old = ui.menu_button(&h, || {
                let row = |m: Menu, c: &chat::kept::Conversation| m.item(&format!("open.{}", c.id), &format!("{}  {}", if c.title.is_empty() { tr("chat.name").text.to_string() } else { c.title.replace("##", "#") }, crate::files::clock(c.at))).checked(c.id == look.id);
                look.conversations.iter().take(20).fold(Menu::new(), row)
            });
            IconButton::cmd("assistant.new").show(ui);
            pressed.set(pick.or(old))
        });
        panel.show(ui, area, |ui| {
            let r = ui.area();
            self.body(ui, s, r)
        });
        match pressed.take().as_deref() {
            Some("hide") => show(ui, false),
            Some("choose") => self.pick_program(s, ui),
            Some(x) => {
                if let Some(id) = x.strip_prefix("open.") {
                    self.stick = true;
                    self.tell(s, ui, json!({"op": "open", "id": id}))
                } else {
                    self.chosen(s, ui, x)
                }
            }
            None => {}
        }
        if look.phase != Phase::Idle {
            // (the ring turns; a window that plays is drawn anyway)
            ui.repaint_after(0.1)
        }
    }
    /// Another model, or another effort.
    fn chosen(&mut self, s: &mut Session, ui: &mut Ui, x: &str) {
        match x.split_once('.') {
            Some(("model", v)) => self.tell(s, ui, json!({"op": "model", "model": v})),
            Some(("effort", v)) => self.tell(s, ui, json!({"op": "model", "effort": v})),
            _ => return,
        }
        // (and on with what is being written)
        s.win.chat.focus = !s.driven
    }
    fn pick_program(&mut self, s: &Session, ui: &mut Ui) {
        if s.driven {
            return ui.held_back(HAND);
        }
        let t = ui.plat.open_panel(OpenPanel::file().title(tr("chat.choose").text));
        self.choose = Some(Arc::new(Mutex::new(Some(t))))
    }
    fn body(&mut self, ui: &mut Ui, s: &mut Session, r: Rect) {
        let look = self.look.clone();
        let fresh = look.items.is_empty();
        if look.program.is_none() && fresh {
            return self.card(ui, s, r, &Problem::NotThere);
        }
        if !look.agreed {
            return self.notice(ui, s, r);
        }
        let mut r = r;
        let low = r.cut_b(self.low(ui, r));
        self.thread(ui, s, r);
        let hair = ui.draw.hair();
        let t = ui.theme;
        ui.draw.rect(rect(low.x, low.y, low.w, hair), t.bg_app);
        self.composer(ui, s, low)
    }
    // ---------------------------------------------------------------- before the first message
    fn notice(&mut self, ui: &mut Ui, s: &mut Session, r: Rect) {
        let t = ui.theme;
        let mut agreed = false;
        ScrollArea::vertical("notice").pad(16.0).gap(0.0).show(ui, r, |ui| {
            ui.space(8.0);
            line(ui, "title", tr("chat.notice").text, T13, t.text_1);
            ui.space(10.0);
            for (k, f) in [("chat.notice1", t.text_1), ("chat.notice2", t.text_2), ("chat.notice3", t.text_2), ("chat.notice4", t.text_2)] {
                line(ui, k, tr(k).text, T12, f);
                ui.space(8.0);
            }
            ui.space(6.0);
            let b = Button::new(tr("chat.agree")).primary();
            let w = b.wide(ui);
            let at = ui.alloc_fill(22.0);
            agreed = b.at(rect(at.x, at.y, w.min(at.w), 22.0)).show(ui).clicked
        });
        if agreed {
            self.tell(s, ui, json!({"op": "agree"}));
            s.win.chat.focus = !s.driven
        }
    }
    /// A problem that fills the column.
    fn card(&mut self, ui: &mut Ui, s: &mut Session, r: Rect, p: &Problem) {
        ScrollArea::vertical("card").pad(16.0).gap(0.0).show(ui, r, |ui| {
            ui.space(8.0);
            self.problem(ui, s, p)
        });
    }
    // ---------------------------------------------------------------- what was said
    fn thread(&mut self, ui: &mut Ui, s: &mut Session, r: Rect) {
        let look = self.look.clone();
        let requests: Vec<agent::Request> = s.agent.waiting().into_iter().filter(|q| q.client == chat::NAME).collect();
        if requests.len() > self.asked {
            // what is asked is seen
            self.stick = true
        }
        self.asked = requests.len();
        let quiet = look.items.is_empty() && look.phase == Phase::Idle && look.problem.is_none() && look.asks.is_none() && requests.is_empty();
        if quiet {
            return self.suggest(ui, s, r);
        }
        let id = ui.id_of("thread");
        if self.stick {
            ui.scroll_state(id).y = 1e9
        }
        ScrollArea::vertical("thread").pad(12.0).gap(0.0).show(ui, r, |ui| {
            ui.space(2.0);
            let mut next = 0;
            while next < look.items.len() {
                let i = next + self.item(ui, s, &look.items[next..], &look.items) - 1;
                next = i + 1;
                let it = &look.items[i];
                // the end of a turn: what it did is taken back here
                let ends = look.items.get(i + 1).is_none_or(|n| n.turn != it.turn);
                let runs = look.phase != Phase::Idle && look.turn == Some(it.turn);
                if ends && !runs {
                    let (left, calls) = (self.left.2.get(&it.turn).is_some_and(|n| *n > 0), calls(&look.items, it.turn));
                    let mut acts = vec![];
                    if left {
                        acts.push(("undo", "undo", tr("chat.undo")))
                    }
                    if calls.is_some() {
                        acts.push(("replay", "play", tr("chat.replay")))
                    }
                    if !acts.is_empty() {
                        ui.push_scope(("turn", it.turn as usize));
                        match (row(ui, 0.0, &acts), calls) {
                            (Some(_), _) if s.driven => ui.held_back(HAND),
                            (Some("undo"), _) => undo(s, ui, it.turn),
                            (Some(_), Some(c)) => crate::replay::show_turn(s, c.0, c, &asked(&look.items, it.turn)),
                            _ => {}
                        }
                        ui.pop_scope();
                        ui.space(6.0)
                    }
                }
            }
            for q in &requests {
                agent::request(s, ui, q)
            }
            if look.phase != Phase::Idle {
                self.busy(ui, &look)
            }
            if let Some(p) = look.asks {
                self.pays(ui, s, p)
            } else if let Some(p) = &look.problem {
                self.problem(ui, s, p)
            }
            ui.space(4.0)
        });
        // scrolled up by hand: it stays there; at the end it goes along again
        let st = ui.scroll_state(id).clone();
        let most = (st.ch - r.h as f64).max(0.0);
        if st.y < self.last_y - 1.0 && st.y < most - 4.0 {
            self.stick = false
        } else if st.y >= most - 4.0 {
            self.stick = true
        }
        self.last_y = st.y.min(most)
    }
    fn suggest(&mut self, ui: &mut Ui, s: &mut Session, r: Rect) {
        let t = ui.theme;
        let keys: &[&'static str] = match s.page {
            Page::Photo => &["chat.try5", "chat.try6"],
            Page::Color => &["chat.try2", "chat.try3", "chat.try4"],
            Page::Audio => &["chat.try7", "chat.try1", "chat.try4"],
            _ => &["chat.try1", "chat.try3", "chat.try2", "chat.try4"],
        };
        let mut chosen = None;
        ScrollArea::vertical("begin").pad(12.0).gap(0.0).show(ui, r, |ui| {
            ui.space(8.0);
            line(ui, "begin", tr("chat.begin").text, T13, t.text_1);
            ui.space(10.0);
            for k in keys {
                let text = tr(k).text;
                let w = ui.avail().w;
                let h = ui.draw.text.wrap(text, T12, w - 20.0).height + 14.0;
                let at = ui.alloc_fill(h);
                let id = ui.make_id(*k);
                let o = ui.press_row("assistant.begin", at, id);
                ui.draw.rrect(at, R4, if o.hovered { t.bg_hover } else { t.bg_sel_dim });
                ui.draw.text_wrapped(rect(at.x + 10.0, at.y + 7.0, at.w - 20.0, at.h), text, T12, if o.hovered { t.text_1 } else { t.text_2 }, Align::Left, 0);
                ui.node(id, *k, at, Role::Button, text, |_| {});
                if o.clicked {
                    chosen = Some(text)
                }
                ui.space(6.0)
            }
        });
        if let Some(x) = chosen {
            if s.driven {
                ui.held_back(HAND)
            } else {
                // into the field, to be changed or sent
                self.text = x.into();
                s.win.chat.focus = true
            }
        }
    }
    /// The next of the conversation; how many of it that were.
    fn item(&mut self, ui: &mut Ui, s: &mut Session, items: &[Arc<Item>], all: &[Arc<Item>]) -> usize {
        let t = ui.theme;
        let it = &items[0];
        if matches!(it.what, What::Step(_)) {
            return self.steps(ui, s, items, all);
        }
        ui.push_scope(("item", it.n as usize));
        match &it.what {
            What::Said { text, about } => {
                let w = ui.avail().w;
                let wide = (w - 40.0).max(120.0);
                let para = ui.draw.text.wrap(text, T12, wide - 20.0);
                let (tw, th) = (para.width.max(20.0), para.lines.len() as f32 * T12.lh);
                let tags = about.join(" · ");
                let h = th + 14.0;
                ui.space(8.0);
                let at = ui.alloc_fill(h);
                let b = rect((at.r() - tw - 20.0).max(at.x), at.y, (tw + 20.0).min(at.w), h);
                if ui.draw.visible(at) {
                    ui.draw.rrect(b, 8.0, t.bg_sel);
                    ui.draw.text_wrapped(rect(b.x + 10.0, b.y + 7.0, b.w - 18.0, th), text, T12, t.text_1, Align::Left, 0);
                    ui.node(Id::NONE, "said", b, Role::Text, text, |_| {});
                }
                if !tags.is_empty() {
                    let a = ui.alloc_fill(16.0);
                    ui.draw.text_elided(rect(a.x, a.y + 1.0, a.w - 2.0, 15.0), &tags, T10, t.text_3, Align::Right, Elide::End);
                }
                ui.space(10.0)
            }
            What::Answer { text, .. } => {
                let w = ui.avail().w;
                ui.space(6.0);
                let page = self.pages.entry(it.n).or_default();
                page.make(ui, text, w);
                let at = ui.alloc_fill(page.height);
                if ui.draw.visible(at) {
                    let id = ui.make_id("answer");
                    let o = ui.interact(at, id, Sense::CLICK);
                    let link = page.draw(ui, at, t.text_1);
                    ui.node(id, "answer", at, Role::Text, text, |_| {});
                    if ui.context_menu(&o, || Menu::new().item("copy", tr("chat.copy").text).icon("copy")).as_deref() == Some("copy") {
                        ui.plat.set_clipboard_text(text)
                    }
                    if let Some(to) = link {
                        open_link(s, ui, to)
                    }
                }
                ui.space(8.0)
            }
            What::Step(_) => {}
            What::Stopped => note(ui, "stopped", tr("chat.stopped").text),
            What::GoesOn => note(ui, "goes_on", tr("chat.goes_on").text),
            What::Undone(_) => note(ui, "undone", tr("chat.undone").text),
        }
        ui.pop_scope();
        1
    }
    /// What the assistant does between two answers: told as a person tells it, equal ones as one. How many steps they are.
    fn steps(&mut self, ui: &mut Ui, s: &mut Session, items: &[Arc<Item>], all: &[Arc<Item>]) -> usize {
        let l: Vec<(u64, &Step)> = items.iter().take_while(|i| i.turn == items[0].turn).map_while(|i| if let What::Step(x) = &i.what { Some((i.n, x)) } else { None }).collect();
        let mark = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            pn_ui::i18n::lang().code().hash(&mut h);
            l.iter().for_each(|(n, x)| (n, x.went as u8, x.states.is_some()).hash(&mut h));
            h.finish()
        };
        let rows = match self.told.get(&l[0].0) {
            Some((m, r)) if *m == mark => r.clone(),
            _ => {
                let r = Arc::new(rows(&l));
                self.told.insert(l[0].0, (mark, r.clone()));
                r
            }
        };
        for r in rows.iter() {
            let of: Vec<&Step> = r.of.iter().map(|i| l[*i].1).collect();
            let n = l[r.of[0]].0;
            ui.push_scope(("item", n as usize));
            self.step(ui, s, n, r, &of, (all, items[0].turn));
            ui.pop_scope()
        }
        l.len()
    }
    fn step(&mut self, ui: &mut Ui, s: &mut Session, n: u64, r: &Row, of: &[&Step], (all, turn): (&[Arc<Item>], u64)) {
        let t = ui.theme;
        let at = ui.alloc_fill(22.0);
        let open = self.open.contains(&n);
        let (x, name, reads) = (of[0], &r.name, r.reads);
        if ui.draw.visible(at) {
            let id = ui.make_id("step");
            let o = ui.press_row("assistant.steps", at, id);
            if o.hovered {
                ui.draw.rrect(at, R3, t.bg_hover)
            }
            let mut b = at.inset2(4.0, 0.0);
            let ic = b.cut_l(14.0);
            match x.went {
                Went::Runs => ring(ui, vec2(ic.cx(), ic.cy()), 4.5),
                Went::Done => ui.draw.icon(ic, "check", 12.0, if reads { t.text_4 } else { t.text_3 }),
                Went::Failed => ui.draw.icon(ic, "warning", 12.0, t.warn),
            }
            b.cut_l(6.0);
            let ch = b.cut_r(14.0);
            ui.draw.icon(ch, if open { "chevron_down" } else { "chevron_right" }, 10.0, if o.hovered { t.text_2 } else { t.text_4 });
            ui.draw.text_elided(b, name, T11, if reads { t.text_3 } else { t.text_2 }, Align::Left, Elide::End);
            ui.node(id, "step", at, Role::Row, name, |k| {
                k.value(match x.went {
                    Went::Runs => "runs",
                    Went::Done => "done",
                    Went::Failed => "failed",
                });
            });
            if o.clicked {
                if !self.open.remove(&n) {
                    self.open.insert(n);
                }
                ui.relayout()
            }
        }
        if open {
            let mut objs: Vec<crate::objects::Obj> = vec![];
            for o in of.iter().flat_map(|x| &x.objects).take(200).filter_map(|a| crate::host::parse(s, a)).filter(|o| !o.kind().is_part()) {
                if !objs.contains(&o) {
                    objs.push(o)
                }
            }
            // (of several: each of them)
            let mut words = if of.len() > 1 { r.each.join("\n") } else { crate::asked::call(&x.tool, &x.args) };
            if x.went == Went::Failed && !x.said.is_empty() {
                let said = crate::said::error(&x.said).unwrap_or_else(|| pn_base::plain::shown(&x.said));
                words = format!("{words}\n{said}")
            }
            let words: String = words.chars().take(2000).collect();
            let a = ui.avail();
            let h = ui.draw.text.wrap(&words, T11, a.w - 34.0).height;
            let at = ui.alloc_fill(h + 4.0);
            ui.draw.text_wrapped(rect(at.x + 24.0, at.y + 1.0, at.w - 34.0, h), &words, T11, t.text_3, Align::Left, 0);
            ui.node(Id::NONE, "details", at, Role::Text, &words, |_| {});
            let call = of.iter().find_map(|x| x.call).filter(|_| x.went == Went::Done);
            let mut acts = vec![];
            if !objs.is_empty() {
                acts.push(("show", "reveal", tr("chat.show")))
            }
            if call.is_some() {
                acts.push(("replay", "play", tr("replay.open_step")))
            }
            match (row(ui, 20.0, &acts), call) {
                (Some("show"), _) => lead(s, ui, objs),
                (Some(_), _) if s.driven => ui.held_back(HAND),
                (Some(_), Some(call)) => crate::replay::show_turn(s, call, calls(all, turn).unwrap_or((call, call)), &asked(all, turn)),
                _ => {}
            }
        }
        ui.space(1.0)
    }
    fn busy(&mut self, ui: &mut Ui, look: &Look) {
        let t = ui.theme;
        let key = match look.phase {
            _ if look.elsewhere => "chat.elsewhere",
            Phase::Starting => "chat.starting",
            Phase::Stopping => "chat.stopping",
            _ if look.waits => "chat.waiting",
            _ => "chat.working",
        };
        ui.space(4.0);
        let at = ui.alloc_fill(20.0);
        ring(ui, vec2(at.x + 9.0, at.cy()), 5.0);
        let text = tr(key).text;
        ui.draw.text_elided(rect(at.x + 22.0, at.y, at.w - 22.0, at.h), text, T11, if look.waits { t.warn } else { t.text_3 }, Align::Left, Elide::End);
        ui.node(Id::NONE, "busy", at, Role::Text, text, |_| {});
        ui.space(6.0)
    }
    /// It would be billed to something else than the plan: asked once, and the answer that costs nothing is the one that is lit.
    fn pays(&mut self, ui: &mut Ui, s: &mut Session, p: Pays) {
        let key = match p {
            Pays::Key => "chat.ask_key",
            Pays::Cloud => "chat.ask_cloud",
            Pays::Credits => "chat.ask_credits",
            Pays::Gateway if !self.look.goes_to.is_empty() => "chat.ask_gateway",
            _ => "chat.ask_unknown",
        };
        // (in the middle of something it may have gone out)
        let text = trf(key, &[("host", &self.look.goes_to)]);
        let gap = if text.ends_with('。') { "" } else { " " };
        let text = if self.look.unsent { format!("{text}{gap}{}", tr("chat.unsent").text) } else { text };
        match framed(ui, "pays", &text, None, &[("not_now", tr("chat.not_now").text, true), ("go_on", tr("chat.all_the_same").text, false)]) {
            Some("not_now") => self.tell(s, ui, json!({"op": "dismiss"})),
            Some("go_on") => {
                self.tell(s, ui, json!({"op": "pay"}));
                if !s.driven {
                    self.again(s, ui)
                }
            }
            _ => {}
        }
    }
    fn problem(&mut self, ui: &mut Ui, s: &mut Session, p: &Problem) {
        let again = ("again", tr("chat.again").text, true);
        let choose = ("choose", tr("chat.choose").text, false);
        let own = |k: &'static str| tr(k).text.to_string();
        let (text, more, acts): (String, Option<String>, Vec<(&str, &str, bool)>) = match p {
            Problem::NotThere => (own("chat.p_none"), Some(own("chat.p_none2")), vec![("get", tr("chat.get").text, true), choose]),
            Problem::Another => (own("chat.p_another"), None, vec![choose]),
            Problem::Old { version } => (own("chat.p_old"), Some(version.clone()), vec![again]),
            Problem::SignedOut => (own("chat.p_out"), Some(own("chat.p_out2")), vec![("sign_in", tr("chat.sign_in").text, true), ("again", tr("chat.again").text, false)]),
            Problem::Limit { at, words } => {
                let time = at.map(crate::files::clock).or_else(|| (!words.is_empty()).then(|| words.clone()));
                (own("chat.p_limit"), time.map(|x| trf("chat.p_until", &[("time", &x)])), vec![("again", tr("chat.again").text, false)])
            }
            Problem::Network => (own("chat.p_net"), None, vec![again]),
            Problem::Busy => (own("chat.p_busy"), None, vec![again]),
            Problem::Ended { said } => (own("chat.p_ended"), (!said.is_empty()).then(|| said.clone()), vec![again]),
            Problem::Unreadable => (own("chat.p_unread"), None, vec![again]),
            Problem::Gone => (own("chat.p_gone"), None, vec![("new", "", true)]),
            Problem::Unreachable => (own("chat.p_reach"), None, vec![again]),
            Problem::More { tool } => (trf("chat.p_more", &[("tool", tool)]), None, vec![]),
            Problem::Model { name, back } => (trf(if *back { "chat.p_model" } else { "chat.p_model_own" }, &[("name", name)]), None, if *back { vec![again] } else { vec![] }),
            Problem::Refused { .. } => (own("chat.p_busy"), None, vec![again]),
            Problem::Other { said } => (trf("chat.p_other", &[("said", said)]), None, vec![again]),
        };
        let label = ui.cmds.label("assistant.new").to_string();
        let acts: Vec<(&str, &str, bool)> = acts.into_iter().map(|a| if a.0 == "new" { ("new", label.as_str(), a.2) } else { a }).collect();
        match framed(ui, "problem", &text, more.as_deref().filter(|m| !m.is_empty()), &acts) {
            Some(_) if s.driven => ui.held_back(HAND),
            Some("again") => self.again(s, ui),
            Some("get") => ui.plat.open_url(GET),
            Some("choose") => self.pick_program(s, ui),
            Some("new") => self.tell(s, ui, json!({"op": "new"})),
            Some("sign_in") => self.sign_in(s, ui),
            _ => {}
        }
    }
    /// Claude Code's own sign-in, in Terminal: the person completes it there, and Pounce sees nothing of it.
    fn sign_in(&mut self, s: &mut Session, ui: &mut Ui) {
        let Some(p) = &self.look.program else { return };
        match chat::program::sign_in_file(p) {
            Ok(f) => ui.plat.open_url(&file_address(&f)),
            Err(e) => s.refused(ui, "chat", None, &format!("{e:#}")),
        }
    }
    /// What stands in the field, or what was said last, is sent once more.
    fn again(&mut self, s: &mut Session, ui: &mut Ui) {
        // (what could not be sent is the first of those that wait)
        if self.look.queue.first().is_some_and(|m| m.returned) && self.text.trim().is_empty() {
            return self.tell(s, ui, json!({"op": "go_on"}));
        }
        if self.text.trim().is_empty() {
            let last = self.look.items.iter().rev().find_map(|i| if let What::Said { text, .. } = &i.what { Some(text.clone()) } else { None });
            match last {
                Some(t) => self.text = t,
                None => return self.tell(s, ui, json!({"op": "dismiss"})),
            }
        }
        self.send(s, ui)
    }
    // ---------------------------------------------------------------- what is said next
    /// How high the place for it is.
    fn low(&mut self, ui: &mut Ui, r: Rect) -> f32 {
        let lines = ui.draw.text.wrap(&self.text, T12, (r.w - 20.0 - 12.0).max(40.0)).lines.len() as f32;
        self.field = lines.clamp(2.0, 8.0) * T12.lh + 8.0;
        8.0 + self.waiting_h() + 20.0 + 6.0 + self.field + 6.0 + 22.0 + 8.0
    }
    /// How high what waits is.
    fn waiting_h(&self) -> f32 {
        match self.look.queue.len() {
            0 => 0.0,
            n => n.min(ROWS) as f32 * 24.0 + if self.look.held.is_some() { 24.0 } else { 0.0 } + 6.0,
        }
    }
    /// What the person has written while it worked: each with what can be done with it, and why nothing of it is sent.
    fn waiting(&mut self, ui: &mut Ui, s: &mut Session, r: Rect) {
        let (t, look) = (ui.theme, self.look.clone());
        let mut r = r;
        let mut act = None;
        ui.push_scope("queue");
        if let Some(h) = look.held {
            let mut x = r.cut_t(24.0);
            let b = Button::new(tr("chat.go_on")).key("go_on").small();
            let w = b.wide(ui);
            if b.at(rect(x.r() - w, x.y + 2.0, w, 20.0)).show(ui).clicked {
                act = Some(("go_on", 0))
            }
            x.w -= w + 8.0;
            ui.draw.icon(x.cut_l(14.0), "pause", 10.0, t.warn);
            x.cut_l(4.0);
            let text = tr(match h {
                chat::Held::Stopped => "chat.held_stop",
                chat::Held::Problem => "chat.held_wrong",
                chat::Held::Elsewhere => "chat.held_away",
            })
            .text;
            ui.draw.text_elided(x, text, T11, t.warn, Align::Left, Elide::End);
            ui.node(Id::NONE, "held", x, Role::Text, text, |_| {});
        }
        let list = rect(r.x, r.y, r.w, look.queue.len().min(ROWS) as f32 * 24.0);
        ui.node(Id::NONE, "list", list, Role::Group, tr("chat.waits").text, |_| {});
        ScrollArea::vertical("rows").pad(0.0).gap(0.0).show(ui, list, |ui| {
            for (i, m) in look.queue.iter().enumerate() {
                let at = ui.alloc_fill(24.0);
                ui.push_scope(("message", m.n as usize));
                let id = ui.make_id("row");
                let o = ui.press_row("assistant.queue", at, id);
                ui.draw.rrect(rect(at.x, at.y + 1.0, at.w, 22.0), R3, if o.hovered { t.bg_hover } else { t.bg_sel_dim });
                let mut x = at.inset2(6.0, 0.0);
                for (key, icon, words, no) in [("remove", "close", "chat.unqueue", false), ("up", "chevron_up", "chat.sooner", i == 0), ("edit", "rename", "chat.change", false), ("now", "play", "chat.now", false)] {
                    let b = x.cut_r(20.0);
                    if !no && IconButton::new(icon, Caption::keyed(key, tr(words).text)).small().at(rect(b.x, b.cy() - 10.0, 20.0, 20.0)).show(ui).clicked {
                        act = Some((key, i))
                    }
                }
                x.cut_r(4.0);
                ui.draw.icon(x.cut_l(12.0), "clock", 10.0, t.text_3);
                x.cut_l(6.0);
                let text = pn_base::plain::name(&m.text, 200);
                ui.draw.text_elided(x, &text, T11, t.text_2, Align::Left, Elide::End);
                ui.node(id, "row", at, Role::Row, &text, |n| {
                    n.value(m.shown.join(" · "));
                });
                if o.clicked && act.is_none() {
                    act = Some(("edit", i))
                }
                ui.pop_scope()
            }
        });
        ui.pop_scope();
        let Some((act, i)) = act else { return };
        match (act, look.queue.get(i)) {
            _ if s.driven => ui.held_back(HAND),
            ("go_on", _) => self.tell(s, ui, json!({"op": "go_on"})),
            ("remove", Some(m)) => self.tell(s, ui, json!({"op": "unqueue", "message": m.n})),
            ("up", Some(m)) => self.tell(s, ui, json!({"op": "reorder", "message": m.n, "place": i.saturating_sub(1)})),
            ("now", Some(m)) => self.tell(s, ui, json!({"op": "now", "message": m.n})),
            ("edit", Some(_)) => self.change(s, ui, i),
            _ => {}
        }
    }
    /// One that waits is in the field again. What is written there waits instead of it.
    fn change(&mut self, s: &mut Session, ui: &mut Ui, i: usize) {
        let Some(m) = self.look.queue.get(i).cloned() else { return };
        if s.driven {
            return ui.held_back(HAND);
        }
        if s.run(ui, "chat", json!({"op": "unqueue", "message": m.n})).is_none() {
            return;
        }
        if !self.text.trim().is_empty() {
            self.place = Some(i);
            self.send(s, ui)
        }
        self.text = m.text.clone();
        (self.place, self.at, s.win.chat.focus) = (Some(i), None, true);
        ui.relayout()
    }
    /// What goes with the next message. `card`: one of the card of what is pointed at.
    fn about(&self, s: &Session, ui: &Ui, card: bool) -> Vec<About> {
        let mut v = vec![];
        let page = ui.cmds.label(&format!("page.{}", s.page.id())).to_string();
        v.push(About::new("page", short(&page, 24), json!(s.page.id())));
        let sel: Vec<(String, String)> = s.sel.iter().map(|o| (s.addr(o), s.name(o))).collect();
        if let Some(first) = sel.first() {
            let shown = if sel.len() == 1 { short(&first.1, 28) } else { trf("chat.about_sel", &[("n", &sel.len().to_string())]) };
            let list: Vec<Value> = sel.iter().take(30).map(|(a, n)| json!({"address": a, "name": short(n, 120)})).collect();
            v.push(About::new("selection", shown, json!({"count": sel.len(), "objects": list})));
        }
        if let Some(q) = s.seq().filter(|_| s.page != Page::Photo) {
            let at = timecode(q, s.f.t);
            v.push(About::new("playhead", at.clone(), json!({"at": at, "timeline": format!("timeline:{}", q.id), "name": short(&q.name, 120)})));
            if self.frame {
                v.push(About::new("frame", tr("chat.about_frame").text.into(), json!(at)))
            }
        }
        // (a place in the picture is seen in the frame that it was pointed at in)
        if let Some(w) = s.win.point.when().filter(|_| card || s.win.point.tags) {
            v.retain(|a| a.what != "frame");
            let mut a = About::new("frame", tr("chat.about_frame").text.into(), json!(w.said));
            a.of = Some((w.of.clone(), w.secs));
            v.push(a)
        }
        // what was left out stays out, wherever it is asked
        v.retain(|a| !self.without.contains(a.what));
        if card || s.win.point.tags {
            let shown: Vec<String> = s.win.point.picks.iter().enumerate().map(|(i, p)| format!("{}{}", s.win.point.number(i), short(&p.thing().name, 24))).collect();
            if !shown.is_empty() {
                v.insert(0, About::new("pointed", shown.join(" "), json!(s.win.point.data())))
            }
        }
        v
    }
    fn composer(&mut self, ui: &mut Ui, s: &mut Session, r: Rect) {
        let t = ui.theme;
        let look = self.look.clone();
        let mut b = rect(r.x + 10.0, r.y + 8.0, r.w - 20.0, r.h - 16.0);
        let w = b.cut_t(self.waiting_h());
        if !look.queue.is_empty() {
            self.waiting(ui, s, w)
        }
        // what is meant by "this"
        let chips = b.cut_t(20.0);
        let about = self.about(s, ui, false);
        let mut x = chips.x;
        let can = s.seq().is_some() && s.page != Page::Photo && !about.iter().any(|a| a.what == "frame");
        let room = chips.w - if can { 48.0 } else { 24.0 };
        ui.push_scope("about");
        for a in &about {
            let w = ui.draw.text.width(&a.shown, T10).ceil() + 32.0;
            let w = w.min(chips.x + room - x);
            if w < 44.0 {
                break;
            }
            let c = rect(x, chips.y, w, 20.0);
            ui.draw.rrect(c, 10.0, t.bg_sel_dim);
            let mut inner = c.inset2(8.0, 0.0);
            let cross = inner.cut_r(12.0);
            ui.draw.text_elided(inner, &a.shown, T10, t.text_2, Align::Left, Elide::Middle);
            let id = ui.make_id(a.what);
            let o = ui.press_row("assistant.about", c, id);
            ui.draw.icon(cross, "close", 8.0, if o.hovered { t.text_1 } else { t.text_3 });
            let name = trf("chat.without", &[("what", &a.shown)]);
            ui.node(id, a.what, c, Role::Button, &name, |n| {
                n.value(a.shown.clone());
            });
            ui.tooltip(&o, &name, None, None);
            if o.clicked {
                if s.driven {
                    ui.held_back(HAND)
                } else if a.what == "frame" && self.frame {
                    self.frame = false
                } else if a.what == "pointed" {
                    s.win.point.forget()
                } else {
                    self.without.insert(a.what);
                }
                ui.relayout()
            }
            x += w + 4.0
        }
        // (something of the window is pointed at)
        IconButton::cmd("assistant.point").small().at(rect(chips.r() - 22.0, chips.y - 1.0, 22.0, 22.0)).show(ui);
        if can && IconButton::new("image", Caption::keyed("add_frame", tr("chat.add_frame").text)).small().at(rect(chips.r() - 46.0, chips.y - 1.0, 22.0, 22.0)).show(ui).clicked {
            if s.driven { ui.held_back(HAND) } else { self.frame = true }
        }
        ui.pop_scope();
        b.cut_t(6.0);
        // the field
        let f = b.cut_t(self.field);
        if self.text.is_empty() {
            self.place = None
        }
        // Esc in an empty field: the last one that waits is in it again
        if self.text.is_empty() && !look.queue.is_empty() && ui.has_focus(self.written) && ui.done_for() == 0 && !s.driven && ui.key(Key::Escape) {
            self.change(s, ui, look.queue.len() - 1)
        }
        let (mut sent, before) = (false, self.text.clone());
        let hint = tr(if look.phase == Phase::Idle { "chat.hint" } else { "chat.hint_next" }).text;
        let o = TextField::new(Caption::keyed("message", tr("chat.message").text)).placeholder(hint).multiline(2.0, 8.0).font(T12).sends(&mut sent).at(f).show(ui, &mut self.text);
        // (whose hand types is known pass by pass: what the person types stays, whatever an agent does in the window meanwhile)
        let theirs = ui.done_for() != 0;
        if theirs && (sent || self.text != before) {
            self.text = before;
            sent = false;
            ui.held_back(HAND)
        }
        self.written = o.id;
        if std::mem::take(&mut s.win.chat.focus) && !s.driven {
            ui.set_focus(o.id, false);
        }
        b.cut_t(6.0);
        // what it is paid with, and the button
        let low = b.cut_t(22.0);
        let busy = look.phase != Phase::Idle;
        let empty = self.text.trim().is_empty();
        let mut waits = false;
        let press = if busy {
            let k = Button::new(tr("chat.stop")).icon("stop");
            let w = k.wide(ui);
            let mut p = k.unavailable((look.phase == Phase::Stopping).then(|| tr("chat.stopping").text)).at(rect(low.r() - w, low.y, w, 22.0)).show(ui);
            // what is written meanwhile waits for its turn
            if !empty {
                let k = Button::new(tr("chat.queue")).key("queue").icon("queue_add").tip(tr("chat.keys").text);
                let kw = k.wide(ui);
                waits = k.at(rect(low.r() - w - 6.0 - kw, low.y, kw, 22.0)).show(ui).clicked;
                p.rect.x -= kw + 6.0
            }
            p
        } else {
            let k = Button::new(tr("chat.send")).primary().tip(tr("chat.keys").text);
            let w = k.wide(ui);
            k.unavailable(empty.then(|| tr("chat.hint").text)).at(rect(low.r() - w, low.y, w, 22.0)).show(ui)
        };
        if let Some(p) = look.pays {
            let text = tr(match p {
                Pays::Plan => "chat.on_plan",
                Pays::Key => "chat.on_key",
                Pays::Cloud => "chat.on_cloud",
                Pays::Credits => "chat.on_credits",
                Pays::Gateway if !look.goes_to.is_empty() => "chat.on_gateway",
                Pays::Unknown | Pays::Gateway => "chat.on_unknown",
            })
            .text;
            let text = &*pn_ui::i18n::fill(text, |k| (k == "host").then_some(look.goes_to.as_str()));
            let mut at = rect(low.x + 2.0, low.y, (press.rect.x - low.x - 10.0).max(0.0), low.h);
            // the model that answers, and the list of them: that is not cut off
            let can = models(&look).is_some() || efforts(&look).is_some();
            let model = if look.model.is_empty() { tr("chat.as_there").text } else { &look.model };
            let mw = if can { (ui.draw.text.width(model, T10).ceil() + 30.0).min(at.w) } else { 0.0 };
            let pw = ui.draw.text.width(text, T10).ceil().min(at.w - mw);
            let a = at.cut_l(pw.max(0.0));
            ui.draw.text_elided(a, text, T10, if p == Pays::Plan { t.text_3 } else { t.warn }, Align::Left, Elide::End);
            ui.node(Id::NONE, "pays", a, Role::Text, text, |_| {});
            if can {
                ui.draw.text_in(rect(at.x, at.y, 10.0, at.h), "·", T10, t.text_3, Align::Center);
                let m = rect(at.x + 10.0, at.y + 2.0, mw - 10.0, at.h - 4.0);
                let id = ui.make_id("model");
                let o = ui.press_row("assistant.model", m, id);
                if o.hovered {
                    ui.draw.rrect(m, R3, t.bg_hover)
                }
                let ink = if o.hovered { t.text_1 } else { t.text_2 };
                let mut b = m.inset2(4.0, 0.0);
                ui.draw.icon(b.cut_r(10.0), "chevron_down", 8.0, ink);
                ui.draw.text_elided(b, model, T10, ink, Align::Left, Elide::End);
                ui.node(id, "model", m, Role::Dropdown, tr("chat.model").text, |n| {
                    n.value(model.to_string());
                });
                ui.tooltip(&o, tr("chat.model").text, None, None);
                let list = || match (models(&look), efforts(&look)) {
                    (Some(m), Some(e)) => {
                        let mut l = Menu::new().section(tr("chat.model").text);
                        l.items.extend(m.items);
                        l = l.sep().section(tr("chat.effort").text);
                        l.items.extend(e.items);
                        l
                    }
                    (a, b) => a.or(b).unwrap_or_default(),
                };
                if let Some(x) = ui.menu_button(&o, list) {
                    self.chosen(s, ui, &x)
                }
            }
        }
        if press.clicked && busy {
            stop(s, ui)
        } else if press.clicked || waits || sent && !empty {
            if s.driven && !theirs {
                // the person's own press, a moment after an agent's: it is done when that moment is over
                self.later = true
            } else {
                self.send(s, ui)
            }
        } else if self.later {
            if s.driven {
                ui.repaint_after(0.1)
            } else {
                self.later = false;
                self.send(s, ui)
            }
        }
    }
    fn send(&mut self, s: &mut Session, ui: &mut Ui) {
        if s.driven {
            return ui.held_back(HAND);
        }
        let about: Vec<Value> = self.about(s, ui, false).into_iter().map(About::sent).collect();
        let mut a = json!({"op": "send", "text": self.text.trim(), "about": about});
        if let Some(i) = self.place {
            a["place"] = json!(i)
        }
        if s.run(ui, "chat", a).is_some() {
            self.place = None;
            self.text.clear();
            self.without.clear();
            s.win.point.tags = false;
            s.win.point.close();
            (self.frame, self.stick, self.at) = (false, true, None);
            s.win.chat.focus = true
        }
    }
}
fn timecode(q: &pn_model::Sequence, t: pn_base::Time) -> String {
    q.rate.timecode(q.rate.to_frame(t) + q.rate.to_frame(q.start_tc), q.drop_frame)
}
fn short(s: &str, most: usize) -> String {
    let n = pn_base::plain::name(s, most);
    if n.chars().count() >= most { format!("{n}…") } else { n }
}
/// The address of a file: what its name has of signs that mean something in an address (`#`, `?`, `%`) is written as a code.
pub(crate) fn file_address(p: &std::path::Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut s = String::from("file://");
    for b in p.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(b) { s.push(*b as char) } else { s.push_str(&format!("%{b:02X}")) }
    }
    s
}
/// The calls that changed the project for one message: the numbers of the first and of the last.
fn calls(items: &[Arc<Item>], turn: u64) -> Option<(u64, u64)> {
    let of = || items.iter().rev().skip_while(|i| i.turn != turn).take_while(|i| i.turn == turn).filter_map(|i| if let What::Step(x) = &i.what { x.call } else { None });
    of().min().zip(of().max())
}
/// What the person wrote for what was done.
fn asked(items: &[Arc<Item>], turn: u64) -> String {
    items.iter().rev().find_map(|i| if let What::Said { text, .. } = &i.what && i.turn == turn { Some(pn_base::plain::name(text, 300)) } else { None }).unwrap_or_default()
}
/// Small buttons in a row, one below the other where they have no room: which was pressed. (key, icon, words)
fn row(ui: &mut Ui, inset: f32, acts: &[(&'static str, &'static str, pn_ui::i18n::Tr)]) -> Option<&'static str> {
    let (mut pressed, mut at, mut x) = (None, Rect::default(), f32::MAX);
    for (key, icon, words) in acts {
        let b = Button::new(*words).key(*key).ghost().small().icon(icon);
        let w = b.wide(ui);
        if x + w > at.r() {
            at = ui.alloc_fill(24.0);
            x = at.x + inset
        }
        if b.at(rect(x, at.y + 2.0, w.min(at.r() - x), 20.0)).show(ui).clicked {
            pressed = Some(*key)
        }
        x += w + 4.0
    }
    pressed
}
/// Steps that are told as one.
struct Row {
    /// Which of those that follow each other.
    of: Vec<usize>,
    name: String,
    /// It only looks.
    reads: bool,
    /// Each of them alone.
    each: Vec<String>,
    deeds: Vec<Deed>,
}
/// What was done by steps that follow each other: those that did alike are one, where the first of them stands.
fn rows(l: &[(u64, &Step)]) -> Vec<Row> {
    let mut v: Vec<Row> = vec![];
    for (i, (_, x)) in l.iter().enumerate() {
        let deeds = match &x.states {
            Some(st) if x.went == Went::Done => {
                let why = match x.args["op"].as_str() {
                    Some("pauses" | "remove_silence") => Why::Pauses(x.count),
                    Some("fillers") => Why::Fillers,
                    _ => Why::None,
                };
                deeds::between(&st.0, &st.1, why)
            }
            _ => vec![],
        };
        let (mut name, reads) = called(x);
        if !deeds.is_empty() {
            name = deeds::line(&deeds)
        }
        let joins = |r: &mut Row| {
            if l[r.of[0]].1.went != Went::Done || r.deeds.len() != deeds.len() {
                return false;
            }
            if deeds.is_empty() {
                return r.reads && reads && r.name == name;
            }
            let mut d = r.deeds.clone();
            let all = d.iter_mut().zip(&deeds).all(|(a, b)| a.join(b));
            if all {
                (r.name, r.deeds) = (deeds::line(&d), d)
            }
            all
        };
        match v.iter_mut().find_map(|r| (x.went == Went::Done && joins(r)).then_some(r)) {
            Some(r) => {
                r.of.push(i);
                if !r.each.contains(&name) || !reads {
                    r.each.push(name)
                }
            }
            None => v.push(Row { of: vec![i], name: name.clone(), reads, each: vec![name], deeds }),
        }
    }
    v
}
/// Operations whose names say nothing without what they are done to.
const BARE: &[&str] = &["add", "set", "get", "list", "info", "remove", "delete", "create", "update", "apply", "clear", "edit", "new", "save", "load", "open", "close", "start", "stop", "run", "move", "rename", "copy", "show", "hide", "make", "reset", "state", "status", "export", "import"];
/// What a step is called before it is known what it did, and whether it only looks.
fn called(x: &Step) -> (String, bool) {
    let Some(d) = pn_commands::find(&x.tool) else { return (tr("chat.looked").text.into(), true) };
    // several commands in one are called by what they are
    if let Some(l) = x.args["ops"].as_array().filter(|_| x.tool == "batch") {
        let mut names: Vec<&str> = vec![];
        for d in l.iter().filter_map(|o| pn_commands::find(o["tool"].as_str()?)) {
            let n = pick(d.title, d.title_zh);
            if !names.contains(&n) {
                names.push(n)
            }
        }
        if !names.is_empty() {
            let more = if names.len() > 3 { " …" } else { "" };
            return (format!("{}{more}", names[..names.len().min(3)].join(" · ")), false);
        }
    }
    let (op, title) = (x.args["op"].as_str().unwrap_or(""), pick(d.title, d.title_zh));
    let reads = d.read_only || matches!(op, "get" | "list" | "info");
    // (what it does with it: in the two languages that have words for that)
    let word = match pn_ui::i18n::lang() {
        pn_ui::i18n::Lang::Zh => pn_commands::help::operation(&x.tool, op).to_string(),
        pn_ui::i18n::Lang::En => op.replace('_', " "),
        _ => String::new(),
    };
    if !word.is_empty() && !BARE.contains(&op) {
        let mut c = word.chars();
        return (c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect()), reads);
    }
    let sign = if pn_ui::i18n::lang() == pn_ui::i18n::Lang::Zh { "：" } else { ": " };
    (if word.is_empty() || op.is_empty() { title.to_string() } else { format!("{title}{sign}{word}") }, reads)
}
/// Leads to what a step was about.
fn lead(s: &mut Session, ui: &mut Ui, objs: Vec<crate::objects::Obj>) {
    let Some(k) = objs.first().map(|o| o.kind()) else { return };
    let same: Vec<_> = objs.into_iter().filter(|o| o.kind() == k).collect();
    // one of them is gone to, as by a press; several are selected
    match same.as_slice() {
        [one] => s.click(one.clone(), None),
        _ => crate::host::select(s, same),
    }
    if matches!(s.page, Page::Edit | Page::Cut | Page::Audio | Page::Deliver) {
        crate::layout::show(ui, s.page, crate::layout::PanelId::Timeline)
    }
}
/// The models that there are to choose from. None: the program offers no choice.
fn models(look: &Look) -> Option<Menu> {
    let (w, own) = (&look.with.model, Menu::new().item(&format!("model.{}", chat::OWN), tr("chat.as_there").text).checked(look.with.model.is_empty()));
    let m = look.models.iter().fold(own, |m, x| m.item(&format!("model.{}", x.value), x.name.replace("##", "#")).checked(*w == x.value));
    // (one that was chosen and is not offered any more)
    let gone = !w.is_empty() && !look.models.iter().any(|x| x.value == *w);
    let m = if gone { m.item(&format!("model.{w}"), chat::program::plain(w)).checked(true) } else { m };
    (!look.models.is_empty()).then_some(m)
}
/// How much it can be told to think.
fn efforts(look: &Look) -> Option<Menu> {
    let name = |e: &str| match e {
        "low" => tr("chat.e_low").text.to_string(),
        "medium" => tr("chat.e_medium").text.to_string(),
        "high" => tr("chat.e_high").text.to_string(),
        "xhigh" => tr("chat.e_xhigh").text.to_string(),
        "max" => tr("chat.e_max").text.to_string(),
        e => e.to_string(),
    };
    let own = Menu::new().item(&format!("effort.{}", chat::OWN), tr("chat.as_there").text).checked(look.with.effort.is_empty());
    let m = look.efforts.iter().fold(own, |m, e| m.item(&format!("effort.{e}"), name(e)).checked(look.with.effort == *e));
    (!look.efforts.is_empty()).then_some(m)
}
/// A link is opened after its address was seen, whole.
fn open_link(s: &mut Session, ui: &mut Ui, to: String) {
    if s.driven {
        return ui.held_back(HAND);
    }
    if to.starts_with("pounce:") {
        return crate::point::lead::lead(s, ui, &to);
    }
    s.win.ask.push_back(crate::win::Ask {
        key: "link",
        secret: String::new(),
        title: tr("chat.link").text.into(),
        body: to.clone(),
        safe: tr("ui.cancel").text.into(),
        proceed: tr("chat.open").text.into(),
        then: Box::new(move |_, ui| ui.plat.open_url(&to)),
        otherwise: None,
        cancel: None,
    })
}
/// Text in as many lines as it needs.
fn line(ui: &mut Ui, key: &str, text: &str, f: pn_ui::text::Font, ink: pn_ui::color::Color) {
    let w = ui.avail().w;
    let h = ui.draw.text.wrap(text, f, w).height;
    let at = ui.alloc_fill(h);
    ui.draw.text_wrapped(at, text, f, ink, Align::Left, 0);
    ui.node(Id::NONE, key, at, Role::Text, text, |_| {});
}
fn note(ui: &mut Ui, key: &str, text: &str) {
    let ink = ui.theme.text_3;
    ui.space(2.0);
    line(ui, key, text, T11, ink);
    ui.space(8.0)
}
/// A ring that turns: something is going on.
fn ring(ui: &mut Ui, c: pn_base::Vec2, r: f32) {
    use std::f32::consts::TAU;
    let t = ui.theme;
    let a = if ui.reduced_motion() { 0.0 } else { (ui.time() as f32 * 1.1).fract() * TAU };
    ui.draw.ring(c, r, 1.5, t.bg_on);
    ui.draw.arc(c, r, 1.5, a, a + TAU * 0.3, t.accent, t.accent, true)
}
/// A message of the column with its buttons, one below the other where they have no room. The first that is lit is the one that is meant; what was pressed.
fn framed<'a>(ui: &mut Ui, key: &str, text: &str, more: Option<&str>, acts: &[(&'a str, &str, bool)]) -> Option<&'a str> {
    let t = ui.theme;
    ui.space(6.0);
    let w = ui.avail().w;
    let inner = w - 24.0;
    let h1 = ui.draw.text.wrap(text, T12, inner).height;
    let h2 = more.map_or(0.0, |m| ui.draw.text.wrap(m, T11, inner).height + 4.0);
    let wide: Vec<f32> = acts.iter().map(|a| Button::new(Caption::keyed(a.0, a.1)).wide(ui) + 6.0).collect();
    let total: f32 = wide.iter().sum::<f32>() + 6.0 * wide.len().saturating_sub(1) as f32;
    let below = total > inner;
    let h3 = if acts.is_empty() { 0.0 } else { 10.0 + if below { 28.0 * acts.len() as f32 - 6.0 } else { 22.0 } };
    let at = ui.alloc_fill(h1 + h2 + h3 + 20.0);
    ui.draw.rrect(at, R4, t.bg_sel_dim);
    ui.draw.rect(rect(at.x, at.y + 4.0, 2.0, at.h - 8.0), t.warn);
    let mut b = rect(at.x + 12.0, at.y + 10.0, inner, at.h - 20.0);
    ui.push_scope(key);
    let l = b.cut_t(h1);
    ui.draw.text_wrapped(l, text, T12, t.text_1, Align::Left, 0);
    ui.node(Id::NONE, "text", l, Role::Text, text, |_| {});
    if let Some(m) = more {
        b.cut_t(4.0);
        let l = b.cut_t(h2 - 4.0);
        ui.draw.text_wrapped(l, m, T11, t.text_2, Align::Left, 0);
        ui.node(Id::NONE, "more", l, Role::Text, m, |_| {});
    }
    b.cut_t(10.0);
    let (mut x, mut y, mut hit) = (b.x, b.y, None);
    for (a, w) in acts.iter().zip(wide) {
        let k = Button::new(Caption::keyed(a.0, a.1));
        let k = if a.2 { k.primary() } else { k };
        if k.at(rect(x, y, w.min(inner), 22.0)).show(ui).clicked {
            hit = Some(a.0)
        }
        if below { y += 28.0 } else { x += w + 6.0 }
    }
    ui.pop_scope();
    ui.space(8.0);
    hit
}
