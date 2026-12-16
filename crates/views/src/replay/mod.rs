//! Replay: what an agent did is played in the interface, on a copy of the project, the way somebody does it by hand. The window is the same window with another world in
//! it (`Ui::enter_world`) and another session around a copy (`App::copy_of`): nothing of it reaches the person's project, and leaving brings back page, choice, playhead, scrolling and
//! the keyboard as they were. Only the person opens it, goes through it and leaves it.
pub mod changes;
mod draw;
pub mod follow;
pub mod hands;
pub mod how;
pub mod lesson;
pub mod live;
pub mod photos;
pub mod plan;
mod ways;
pub mod why;

pub use how::{can_show, show_how};

use crate::layout;
use crate::session::{Page, Session};
use crate::shell::Shell;
use crate::timeline::hand::{self, How};
use crate::verbs;
use lesson::{Act, Move, Tried};
use plan::{Plan, Words};
use pn_base::{Rect, Result, Time, Vec2, sys, vec2};
use pn_commands::App;
use pn_commands::replay::{self, Fate, Run, Step, Which, Wish};
use pn_model::ProjectRef;
use pn_ui::i18n::{Entry, tr, trf};
use pn_ui::prelude::*;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

pub const STRINGS: &[Entry] = &[
    ("replay.open", "Replay", "回放"),
    ("replay.open_step", "Show how it is done", "演示做法"),
    ("replay.step", "Step {n} of {all}", "第 {n} 步，共 {all} 步"),
    ("replay.play", "Play", "播放"),
    ("replay.pause", "Pause", "暂停"),
    ("replay.back", "Step back", "上一步"),
    ("replay.next", "Step forward", "下一步"),
    ("replay.speed", "Speed of the replay", "回放速度"),
    ("replay.before", "Picture before, while held", "按住看之前的画面"),
    ("replay.list", "Steps", "步骤"),
    ("replay.try", "Try it yourself", "自己动手"),
    ("replay.watch", "Just watch", "只看演示"),
    ("replay.leave", "Leave", "离开"),
    ("replay.leave_tip", "Back to your project as you left it", "回到你的项目，一切如初"),
    ("replay.copy", "A copy of the project: nothing here is kept", "项目副本：这里的更改不会保留"),
    ("replay.same", "The same for {n} more", "另外 {n} 处同样处理"),
    ("replay.same_way", "The same way for {n} more", "另外 {n} 处用同样的方法"),
    ("replay.same_other", "{n} more in the same way, each with something else", "另外 {n} 处做法一样，内容各不相同"),
    ("replay.and_more", "{n} more changes", "还有 {n} 处更改"),
    ("replay.several", "Several things at once", "一次做几件事"),
    ("replay.failed", "Not done: {what}", "未完成：{what}"),
    ("replay.undone", "Undone later", "后来已撤销"),
    ("replay.outside", "Done outside of the project; it is not done again here", "在项目之外完成，这里不再执行"),
    ("replay.only_program", "Only by command: it is there for programs.", "只能通过命令完成：供程序使用。"),
    ("replay.only_outside", "Only by command: it works on files or this Mac.", "只能通过命令完成：作用于文件或本机。"),
    ("replay.only_none", "Only by command: there is no control for it.", "只能通过命令完成：界面中没有对应的控件。"),
    ("replay.only_result", "Only the result is shown: how to do this by hand is not taught yet", "这一步只看结果，暂时不教手动做法"),
    ("replay.refused", "The agent tried this, and it was refused", "智能体试过，没有成功"),
    ("replay.may_differ", "Yours can come out a little different", "结果可能略有不同"),
    ("replay.track", "Click the track {name}", "点轨道“{name}”"),
    ("replay.menu", "Menu {menu}", "菜单“{menu}”"),
    ("replay.palette", "Look for “{name}” in the command palette.", "可在命令面板中搜索“{name}”。"),
    ("replay.gone_old", "The history does not go back so far: this step cannot be shown", "历史记录没有保留这么早的状态，无法演示此步"),
    ("replay.gone_replaced", "It was undone and something else done: this step cannot be shown", "此步已撤销并被其他操作取代，无法演示"),
    ("replay.gone_other", "The history says otherwise now: this step cannot be shown", "历史记录已不同，无法演示此步"),
    ("replay.nothing", "Nothing of this can be shown any more", "这次操作已无法演示"),
    ("replay.getting", "Getting the replay ready", "正在准备回放"),
    ("replay.end", "That was all of it", "演示完毕"),
    ("replay.agent_asks", "An agent asks you something", "智能体有事请求"),
    ("replay.not_here", "Not in a replay: leave it first", "回放中不能这样做，请先离开"),
    ("replay.your_turn", "Your turn", "轮到你了"),
    ("replay.turn", "Your turn: {what}", "轮到你了：{what}"),
    ("replay.right", "That is it", "做对了"),
    ("replay.is_not", "{what} is {now}, not yet {want}", "{what}现在是 {now}，目标是 {want}"),
    ("replay.other", "Something else changed: {what}. Undo takes it back", "改到了别处：{what}。撤销即可复原"),
    ("replay.almost", "Not quite the same yet", "还差一点"),
    ("replay.show_me", "Show me", "演示一遍"),
    ("replay.skip", "Skip", "跳过"),
    ("replay.press", "Press {name}", "点“{name}”"),
    ("replay.by_key", "Press {key} ({name})", "按 {key}（{name}）"),
    ("replay.in_menu", "Choose {name} in the menu {menu}", "在菜单“{menu}”里选“{name}”"),
    ("replay.tab", "Open the tab {name}", "点“{name}”标签"),
    ("replay.tab_more", "Press ••• and choose {name}", "点“•••”，选“{name}”"),
    ("replay.item", "Choose {name}", "选“{name}”"),
    ("replay.clip", "Click the clip {name}", "点片段“{name}”"),
    ("replay.shape", "Click the mask {name}", "点蒙版“{name}”"),
    ("replay.node", "Click the node {name}", "点节点“{name}”"),
    ("replay.set", "Set {name} to {value}", "把“{name}”调到 {value}"),
    ("replay.change", "Change {name}", "调整“{name}”"),
    ("replay.switch_on", "Switch on {name}", "打开“{name}”"),
    ("replay.switch_off", "Switch off {name}", "关闭“{name}”"),
    ("replay.drag", "Drag the {name} here", "把{name}拖到这里"),
    ("replay.drag_right", "Drag the handle at the right to the dashed line", "拖右边的点，拖到虚线上"),
    ("replay.drag_low", "Drag the handle at the bottom to the dashed line", "拖下边的点，拖到虚线上"),
    ("replay.drag_left", "Drag the handle at the left to the dashed line", "拖左边的点，拖到虚线上"),
    ("replay.drag_top", "Drag the handle at the top to the dashed line", "拖上边的点，拖到虚线上"),
    ("replay.drag_corner", "Drag the handle at the corner to that of the dashed line", "拖右下角的点，拖到虚线的角上"),
    ("replay.how_draw", "Hold the button of the mouse down all the way", "按住鼠标不放，拖到箭头处再松手"),
    ("replay.how_crop", "Press Return when it fits", "裁好后按 Return"),
    ("replay.how_dial", "Drag the dial below the wheel sideways, or click the first number below it and type", "左右拖色轮下面的转盘，或点按下面第一个数字输入"),
    ("replay.how_wheel_numbers", "Click the numbers below the wheel and type; from the left: overall, red, green, blue", "点按色轮下面的数字逐个输入，从左到右是整体、红、绿、蓝"),
    ("replay.type_this", "Type this:", "输入下面的文字："),
    ("replay.effect", "Click the effect {name}", "点特效“{name}”"),
    ("replay.playhead", "Put the playhead at {time}", "把播放头放到 {time}"),
    ("replay.keyframe", "Press the diamond beside {name}", "点“{name}”旁边的菱形"),
    ("replay.look", "Double-click {name}", "双击“{name}”"),
    ("replay.type", "Type “{text}”", "输入“{text}”"),
    ("replay.carry", "Drag the clip here", "把片段拖到这里"),
    ("replay.edge", "Drag the edge of the clip here", "把片段的边拖到这里"),
    ("replay.spot", "Click here in the picture", "点画面上的这里"),
    ("replay.draw", "Drag from here to there", "从这里拖到那里"),
    ("replay.also", "Hold ⌘ and click {name} too", "按住 ⌘，再点“{name}”"),
    ("replay.also_n", "Hold ⌘ and click {n} more clips", "按住 ⌘，再点另外 {n} 个片段"),
    ("replay.also_photos", "Hold ⌘ and click {n} more photos", "按住 ⌘，再点另外 {n} 张照片"),
    ("replay.also_transitions", "Hold ⌘ and click {n} more transitions", "按住 ⌘，再点另外 {n} 个转场"),
    ("replay.transition", "Click the transition {name}", "点转场“{name}”"),
    ("replay.media", "Click {name} in the pool", "点素材“{name}”"),
    ("replay.source", "Put the playhead of the source at {time}", "把素材的播放头放到 {time}"),
    ("replay.range", "Hold {key} and drag from here to there", "按住 {key}，从这里拖到那里"),
    ("replay.roll", "Drag the cut here", "把剪辑点拖到这里"),
    ("replay.slip", "Hold {key} and drag the clip sideways", "按住 {key}，左右拖动片段"),
    ("replay.slide", "Hold {key} and drag the clip here", "按住 {key}，把片段拖到这里"),
    ("replay.insert", "Drag the clip here, between the others", "把片段拖到这里，插进去"),
    ("replay.drop", "Drag {name} here", "把“{name}”拖到这里"),
    ("replay.or_menu", "Or in the menu {menu}", "也可以用菜单“{menu}”"),
    ("replay.or_key", "Or put the playhead at {time} and press {key}", "也可以把播放头放到 {time}，再按 {key}"),
    ("replay.photo", "Click the photo {name}", "点照片“{name}”"),
    ("replay.stroke", "Paint along this line", "沿着这条线涂"),
    ("replay.outline", "Drag its points onto this line", "把它的点拖到这条线上"),
    ("replay.the_circle", "circle", "圆"),
    ("replay.the_box", "rectangle", "方框"),
    ("replay.key", "Shortcut", "快捷键"),
    ("replay.curve", "Pull {name} like this", "把“{name}”拉成这样"),
    ("replay.how_curve", "Click on the line to make a point, then drag it into the ring: {points}", "在线上点一下加个点，再拖进圆圈：{points}"),
    ("replay.how_number", "Hold the number and drag sideways, or click it and type", "按住数字左右拖，或点按后输入"),
    ("replay.how_edge", "Take hold of it just inside of its edge, below the name", "抓住片段边缘靠里一点、名字下面的地方"),
    ("replay.how_carry", "Take hold of it at its name, and let go in the lower part of the track", "抓住片段的名字拖，在轨道靠下的地方松手"),
    ("replay.how_new_track", "Let go above the top track: it gets a track of its own", "拖到最上面的轨道上方松手，会新建一条轨道"),
    ("replay.how_new_track_low", "Let go below the lowest track: it gets a track of its own", "拖到最下面的轨道下方松手，会新建一条轨道"),
    ("replay.how_roll", "Take hold of it exactly where the two clips meet, at the height of their names", "在写着名字的那一行，抓住两个片段相接的地方"),
    ("replay.how_insert", "Let go in the upper third of the track: what is there makes room", "在轨道靠上三分之一处松手，后面的会自动让开"),
    ("replay.how_type", "Press Esc when it is written", "写好后按 Esc"),
    ("replay.how_type_line", "Press Return when it is written", "写好后按 Return"),
    ("replay.how_find", "It is found by its name: type it into the field above the list", "在列表上方的搜索框里输入名称就能找到"),
    ("replay.how_onto", "A small window opens: press Paste in it", "在弹出的小窗里点“粘贴”"),
    ("replay.how_onto_only", "A small window opens: leave only {what} ticked, then press Paste", "在弹出的小窗里只勾选{what}，再点“粘贴”"),
    ("replay.how_drop", "Let go when its beginning is in its place", "对准开头的位置再松手"),
    ("replay.how_ripple", "Take hold of the strip with the name, just inside of the edge", "抓住写着名字的那一条，在边缘靠里一点的地方"),
    ("replay.how_wheel", "Hold the dot in the middle and drag, or click the numbers below and type", "按住中间的圆点拖动，或点按下面的数字输入"),
    ("replay.how_slider", "Hold the slider and drag", "按住滑块拖动"),
    ("replay.how_slider_number", "Hold the slider and drag, or click the number beside it and type", "按住滑块拖动，或点按旁边的数字输入"),
    ("replay.how_colour", "Press the colour, and type it into the small window", "点色块，在弹出的小窗里输入"),
    ("replay.how_list", "Open it and choose from the list", "点开，从列表里选"),
    ("replay.how_fader", "Hold the fader and drag", "按住推子上下拖动"),
    ("replay.how_fader_number", "Hold the fader and drag, or click the number beside it and type", "按住推子上下拖动，或点按旁边的数字输入"),
    ("replay.sum_mask", "A mask: {name}", "加了一个蒙版：{name}"),
    ("replay.sum_mask_of", "A mask for “{what}”: {name}", "给“{what}”加了一个蒙版：{name}"),
    ("replay.see_before", "Hold B to see it as it was before", "按住 B 键，看原来的画面"),
    ("replay.go_on", "Next", "下一步"),
    ("replay.go_back", "Back", "上一步"),
    ("replay.asked", "You asked: {what}", "你让它：{what}"),
    ("replay.done", "This is what was done", "一共做了这些"),
    ("replay.again", "Watch it again", "再看一遍"),
    ("replay.try_all", "Try it yourself", "自己试一遍"),
    ("replay.play_all", "Play by itself", "自动播放"),
    ("replay.red", "red", "红"),
    ("replay.green", "green", "绿"),
    ("replay.blue", "blue", "蓝"),
    ("replay.all", "overall", "整体"),
    ("replay.live", "Show where agents work", "显示智能体在何处操作"),
    ("replay.live_on", "What agents change is marked where you see it", "智能体更改之处会在界面上标出"),
];
/// Height of the strip below the window's own contents.
pub const STRIP: f32 = 64.0;
pub const SPEEDS: [f32; 4] = [0.5, 1.0, 1.5, 2.0];

/// The list of runs and the history ask for this. `call`: the number of a call in this session (`activity::Op::id`), None: the run from its beginning; `run`: its name
/// (`history op=runs`), empty: the run that the call is in, or the last one. Nothing happens when an agent's hand presses it.
pub fn show(s: &Session, run: &str, call: Option<u64>) {
    if !s.driven {
        s.app.replay.put(Wish::Open { run: run.into(), call: call.map(Which::Number), step: 0, asked: String::new() })
    }
}
/// **For the sidebar: show this step of this run.** By the command and what it was given, as the conversation has them: the last call like it, with the run around it.
pub fn show_step(s: &Session, tool: &str, args: &serde_json::Value) {
    show_asked(s, tool, args, "")
}
/// The same with what the person asked for in that turn, in their own words: it stands above the first step.
pub fn show_asked(s: &Session, tool: &str, args: &serde_json::Value, asked: &str) {
    if !s.driven {
        s.app.replay.put(Wish::Open { run: String::new(), call: Some(Which::Like(tool.into(), args.clone())), step: 0, asked: asked.into() })
    }
}
/// Of what the assistant did for one message (`asked`), its calls from one number to another: watched from this one on.
pub fn show_turn(s: &Session, call: u64, (from, to): (u64, u64), asked: &str) {
    if !s.driven {
        s.app.replay.put(Wish::Open { run: String::new(), call: Some(Which::Within { call, from, to }), step: 0, asked: asked.into() })
    }
}
/// The same of a step of the history, by its serial.
pub fn show_serial(s: &Session, serial: u64) {
    let call = s.app.activity.log().iter().rev().find(|o| o.changed() && o.after == serial).map(|o| o.id);
    show(s, "", call)
}
/// Whether that can be shown: an agent made it, in this session.
pub fn has_serial(s: &Session, serial: u64) -> bool {
    s.app.activity.log().iter().any(|o| o.changed() && o.after == serial)
}

/// Where a step stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The page, the panel and the choice are made ready; what the pointer goes to is looked for.
    Set,
    /// The pointer goes there.
    Go,
    /// It is said what is to be done: it waits until somebody goes on.
    Stand,
    Press,
    /// Values run to their new numbers, or what moved goes to its new place.
    Run,
    /// What came of it is looked at.
    Rest,
    /// The person does it.
    Wait,
    /// It is over: what was done is told once more.
    End,
}
/// Seconds of each, at speed 1.
const PRESS: f32 = 0.2;
const RUN: f32 = 0.9;
const MOVE: f32 = 0.5;
/// It is looked for at least and at most so long.
const LOOK: (f32, f32) = (0.3, 1.4);

struct Loaded {
    run: Run,
    steps: Vec<Step>,
    first: usize,
    app: Arc<App>,
    /// A lesson that no agent has given (`how`).
    how: Option<(String, String)>,
}
/// Something that moved: where it was, where it is.
pub(crate) struct Flight {
    from: HashMap<String, Rect>,
    /// Since when, 0..1.
    k: f32,
}
pub struct Replay {
    load: Option<Receiver<Result<Option<Loaded>>>>,
    pub run: Run,
    pub steps: Vec<Step>,
    plans: Vec<Plan>,
    /// What a hand does, one after the other; which it is at.
    pub moves: Vec<Move>,
    pub m: usize,
    /// What was asked for.
    pub asked: String,
    /// The window around the copy.
    pub inner: Option<Box<Shell>>,
    pub at: usize,
    pub phase: Phase,
    t: f32,
    pub playing: bool,
    /// This step of the run is played to its end, and there it stands.
    hold: Option<usize>,
    speed: usize,
    list: bool,
    /// The picture before is looked at.
    before: bool,
    pub follow: bool,
    pub(crate) says: follow::Says,
    leaving: bool,
    /// The page, panel and choice of this step were made ready; how many frames what is aimed at has stood still.
    set: bool,
    still: u32,
    aim: Option<Rect>,
    /// Where the picture is; what is pressed is where it was looked for.
    picture: Option<Rect>,
    placed: bool,
    other: Option<Vec<Step>>,
    /// The page and the panel that it is in.
    under: Vec<String>,
    /// What it is called, the command that it runs, what it is, and where a hand takes hold of it.
    name: String,
    runs: String,
    role: Option<Role>,
    /// Further numbers of the same value that are set now; what is lit is one of several in a row.
    more: Vec<Rect>,
    /// What the control of a move is, as it was seen last, and whether the number of the same value stands beside it: an exact value is typed there (a
    /// double-click on the control puts it back, G-31). The card says by it how it is done: a control that was out of sight when the card was made is said then.
    control: Option<(usize, Role, bool)>,
    single: bool,
    /// The address of what is lit.
    at_addr: String,
    /// How the curve of a photo is seen, and at which card.
    seen: Option<(usize, crate::desk::curves::Seen)>,
    grip: Option<Vec2>,
    pointer: Vec2,
    start: Vec2,
    down: bool,
    /// The values that run: from, to.
    run_of: Option<([f32; 4], [f32; 4])>,
    begun: bool,
    flight: Option<Flight>,
    /// The line of the step, and which it is of; what is said at the control, and what it was made of.
    words: Option<(usize, Words)>,
    pub card: Option<Card>,
    card_of: (usize, String),
    /// What the tree was recorded for before.
    recorded: bool,
    /// The last of it was gone past.
    over: bool,
    /// Which tab of the desk is tried next.
    tried: usize,
    /// The tracks were scrolled to what is pressed.
    scrolled: u8,
    /// Where the person has the divider of the timeline.
    split: Option<f32>,
}
impl Replay {
    fn new(load: Receiver<Result<Option<Loaded>>>) -> Replay {
        Replay {
            load: Some(load),
            run: Run { id: String::new(), actor: String::new(), calls: vec![] },
            steps: vec![],
            plans: vec![],
            moves: vec![],
            m: 0,
            asked: String::new(),
            inner: None,
            at: 0,
            phase: Phase::Set,
            t: 0.0,
            playing: false,
            control: None,
            speed: 1,
            list: false,
            before: false,
            follow: false,
            says: Default::default(),
            leaving: false,
            set: false,
            still: 0,
            aim: None,
            picture: None,
            placed: false,
            other: None,
            under: vec![],
            name: String::new(),
            runs: String::new(),
            role: None,
            more: vec![],
            hold: None,
            single: false,
            at_addr: String::new(),
            seen: None,
            grip: None,
            pointer: vec2(-1.0, -1.0),
            start: vec2(0.0, 0.0),
            down: false,
            run_of: None,
            begun: false,
            flight: None,
            words: None,
            card: None,
            card_of: (usize::MAX, String::new()),
            recorded: false,
            over: false,
            tried: 0,
            scrolled: 0,
            split: None,
        }
    }
    /// The program around the copy.
    pub fn copy(&self) -> Option<&Arc<App>> {
        self.inner.as_ref().map(|i| &i.s.app)
    }
    pub fn step(&self) -> Option<&Step> {
        self.steps.get(self.at)
    }
    pub fn plan(&self) -> Option<&Plan> {
        self.plans.get(self.at)
    }
    /// Seconds in the phase.
    pub fn time(&self) -> f32 {
        self.t
    }
    /// Where the drawn pointer is, and the place it goes to.
    pub fn pointer(&self) -> (Vec2, Option<Rect>) {
        (self.pointer, self.aim)
    }
    pub fn line(&self) -> Option<&Words> {
        self.words.as_ref().filter(|w| w.0 == self.at).map(|w| &w.1)
    }
    /// To the first thing of a step.
    pub fn go(&mut self, i: usize) {
        let m = self.moves.iter().position(|m| m.step >= i).unwrap_or(0);
        self.turn(m)
    }
    /// To the n-th thing that is done.
    pub fn turn(&mut self, m: usize) {
        self.end_values();
        self.m = m.min(self.moves.len().saturating_sub(1));
        self.at = self.moves.get(self.m).map_or(0, |m| m.step);
        (self.phase, self.t, self.set, self.still, self.aim, self.grip, self.down) = (Phase::Set, 0.0, false, 0, None, None, false);
        (self.run_of, self.begun, self.flight, self.tried, self.hold) = (None, false, None, 0, None);
        self.under.clear();
        self.name.clear();
        self.runs.clear();
        self.says = Default::default();
        if let Some(i) = &mut self.inner {
            i.panels.timeline.hand.show(None)
        }
    }
    pub fn now(&self) -> Option<&Move> {
        self.moves.get(self.m)
    }
    /// Plays one step of the run to its end, and stands there.
    pub fn jump(&mut self, i: usize) {
        self.go(i);
        self.hold = Some(self.at);
    }
    /// What stands there is done, and the next is said.
    pub fn next(&mut self) {
        match self.phase {
            Phase::End => {}
            Phase::Stand => self.press(),
            // (who is in a hurry does not watch)
            _ if self.m + 1 < self.moves.len() => self.turn(self.m + 1),
            _ => self.over = true,
        }
    }
    pub fn back(&mut self) {
        // (from the middle of something to its beginning)
        let m = if matches!(self.phase, Phase::Press | Phase::Run | Phase::Rest | Phase::End) { self.m } else { self.m.saturating_sub(1) };
        self.turn(m)
    }
    fn press(&mut self) {
        self.down = self.aim.is_some();
        self.to(Phase::Press)
    }
    fn toggle(&mut self) {
        if !self.playing && self.phase == Phase::End {
            self.turn(0)
        }
        self.playing = !self.playing;
    }
    fn do_(&mut self, w: Wish) {
        match w {
            Wish::Step(i) => self.go(i),
            Wish::Play(on) => {
                if self.playing != on {
                    self.toggle()
                }
            }
            Wish::Next => self.next(),
            Wish::Back => self.back(),
            Wish::Close => self.leaving = true,
            Wish::Open { .. } | Wish::How { .. } => {}
        }
    }
    /// A value that is under way is let go.
    fn end_values(&mut self) {
        if std::mem::take(&mut self.begun)
            && let Some(i) = &self.inner
        {
            i.s.app.engine.doc.gesture_commit();
        }
    }
    /// The copy shows this state.
    fn shows(&mut self, p: &ProjectRef) {
        self.end_values();
        let Some(i) = &mut self.inner else { return };
        i.s.forget_gesture();
        if !Arc::ptr_eq(&i.s.app.engine.doc.snapshot(), p) {
            i.s.app.engine.doc.show(p)
        }
    }
    /// Before and after what is done now.
    pub(crate) fn states(&self) -> Option<(ProjectRef, ProjectRef)> {
        self.now().and_then(|m| m.states.clone())
    }
    /// What the picture was like: before this step, at the end before all of them.
    pub(crate) fn was(&self) -> Option<ProjectRef> {
        let s = if self.phase == Phase::End { self.steps.iter().find(|s| s.states.is_ok()) } else { self.step() };
        s.and_then(|s| s.states.as_ref().ok()).map(|s| s.0.clone())
    }
}

// ------------------------------------------------------------------ opening and leaving
/// Reads the run and makes the copy, beside the window.
fn begin(sh: &mut Shell, ui: &Ui, run: String, call: Option<Which>, step: usize, asked: String) {
    if sh.replay.is_some() {
        return;
    }
    let (tx, rx) = channel();
    let (app, wake) = (sh.s.app.clone(), ui.waker());
    sys::spawn("pounce.replay", sys::Qos::UserInitiated, move || {
        let _ = tx.send(load(&app, &run, call, step));
        wake.wake();
    });
    sh.replay = Some(Box::new(Replay { asked, ..Replay::new(rx) }));
}
fn load(app: &Arc<App>, run: &str, call: Option<Which>, step: usize) -> Result<Option<Loaded>> {
    let since = replay::since(app);
    let (run, call) = match call {
        Some(w) => {
            let mut runs = replay::runs(app);
            match w.find(&runs, since) {
                Some((i, n)) => {
                    let mut run = runs.swap_remove(i);
                    w.only(&mut run, since);
                    (run, Some(n))
                }
                None => return Ok(None),
            }
        }
        _ => (replay::named(app, run)?, None),
    };
    let steps = replay::steps(app, &run);
    let at = call.and_then(|n| steps.iter().position(|s| s.calls.contains(&n))).unwrap_or(step).min(steps.len().saturating_sub(1));
    // the first state that there is
    let Some(state) = steps.iter().skip(at).chain(steps.iter()).find_map(|s| s.states.as_ref().ok()).map(|s| s.0.clone()) else { return Ok(None) };
    Ok(Some(Loaded { app: App::copy_of(&state), run, steps, first: at, how: None }))
}
/// A replay is drawn over the window: true. Once per pass, before anything else.
pub(crate) fn over(sh: &mut Shell, ui: &mut Ui) -> bool {
    if let Some(w) = sh.s.app.replay.take() {
        match (w, &mut sh.replay) {
            (Wish::Open { run, call, step, asked }, None) => begin(sh, ui, run, call, step, asked),
            (Wish::How { command, addr }, None) => how::begin(sh, ui, command, addr),
            (w, Some(r)) => r.do_(w),
            _ => {}
        }
    }
    if sh.replay.is_none() {
        // (nothing stands over it any more)
        if ui.in_world() {
            ui.leave_world()
        }
        return false;
    }
    if let Some(rx) = sh.replay.as_ref().and_then(|r| r.load.as_ref()) {
        match rx.try_recv() {
            Err(TryRecvError::Empty) => {
                ui.set_hint(tr("replay.getting").text);
                ui.repaint_after(0.1);
                return false;
            }
            Ok(Ok(Some(l))) => enter(sh, ui, l),
            other => {
                sh.replay = None;
                let why = match other {
                    Ok(Err(e)) => crate::said::why(&format!("{e:#}")),
                    _ => tr("replay.nothing").text.to_string(),
                };
                sh.s.toast(ui, Toast::new(ToastKind::Info, why));
                return false;
            }
        }
        return false;
    }
    let leaving = sh.replay.as_ref().is_some_and(|r| r.leaving);
    match (ui.in_world(), leaving) {
        (false, true) => {
            left(sh, ui);
            return false;
        }
        (false, false) => {
            ui.enter_world();
            return false;
        }
        (true, true) => ui.leave_world(),
        _ => {}
    }
    let Some(mut r) = sh.replay.take() else { return false };
    sh.behind(ui);
    frame(&mut r, sh, ui);
    *sh.s.app.replay.now.lock() = Some((r.run.id.clone(), r.at, r.steps.len()));
    sh.replay = Some(r);
    true
}
fn enter(sh: &mut Shell, ui: &mut Ui, mut l: Loaded) {
    // what plays would go on unseen
    sh.s.app.engine.playback.pause();
    sh.s.app.engine.source.pause();
    sh.host.set_replay(true);
    let mut inner = Box::new(Shell::stage(l.app));
    let (s, own) = (&mut inner.s, &sh.s);
    s.prefs = own.prefs.clone();
    (s.page, s.last_page, s.tl, s.toggles, s.overlays) = (own.page, own.last_page, own.tl.clone(), own.toggles.clone(), own.overlays.clone());
    s.toggles.bypass = false;
    s.app.engine.playback.seek(own.f.t, false);
    if let Some((command, addr)) = l.how.take() {
        let chosen = sh.s.sel.to_vec();
        match how::step(&mut inner, ui, &command, &addr, chosen) {
            Some(x) => l.steps.push(x),
            None => {
                sh.replay = None;
                sh.host.set_replay(false);
                return sh.s.toast(ui, Toast::new(ToastKind::Info, tr("replay.nothing").text));
            }
        }
    }
    let Some(r) = sh.replay.as_mut() else { return };
    r.load = None;
    r.plans = l.steps.iter().map(Plan::of).collect();
    // it begins where somebody begins who has cut something
    let from = begins(&l.steps);
    r.moves = teach(&mut inner, ui, &l.steps, &r.plans, from);
    by_hand(&mut r.plans, &r.moves);
    inner.s.page = from;
    (r.run, r.steps, r.inner) = (l.run, l.steps, Some(inner));
    r.split = ui.persist.f32("timeline/split");
    r.recorded = ui.recording();
    ui.set_recording(true);
    r.go(l.first);
    ui.enter_world();
}
/// So long ways are tried out, seconds.
const TRYING: f32 = 4.0;
/// The lesson of these steps. What its commands come to is tried out on the copy, before it is seen.
fn teach(i: &mut Shell, ui: &mut Ui, steps: &[Step], plans: &[Plan], from: Page) -> Vec<Move> {
    let (was, page) = (i.s.app.engine.doc.snapshot(), i.s.page);
    let unlocked = ui.persist.bool("param/ratio") == Some(false);
    let since = std::time::Instant::now();
    let mut doing = |m: &Move| -> Option<Tried> {
        // (nobody waits for a lesson: what was not tried out by then is shown, and not taught)
        if m.tries && since.elapsed().as_secs_f32() > TRYING {
            return None;
        }
        let s = &mut i.s;
        let (before, after) = m.states.as_ref()?;
        let app = s.app.clone();
        let run = |tool: &str, a: serde_json::Value| app.call(&pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() }, tool, a).ok();
        app.engine.doc.show(before);
        s.forget_gesture();
        s.page = m.scene.page;
        s.begin_frame();
        if let Some(t) = m.scene.at {
            app.engine.playback.seek(t, false);
            s.begin_frame();
        }
        crate::host::select(s, m.scene.select.clone());
        stands(s, &m.scene);
        match &m.act {
            // what it would run is written down, and that is run
            Act::Press(Some(id)) | Act::Item(id) if lesson::can_be_tried(id) || m.tries && ways::can_be_tried(id) => {
                let calls = s.dry(|s| {
                    verbs::run(s, ui, id, CmdPhase::Press);
                });
                let done = !calls.is_empty() && calls.iter().all(|(tool, a)| run(tool, a.clone()).is_some());
                Some(if done { Tried::Came(app.engine.doc.snapshot()) } else { Tried::Nothing })
            }
            // its control is set to that
            Act::Set(c) | Act::Drag(c) => {
                let changes::What::Value(id) = &c.what else { return None };
                // (a curve by its points, as its editor does)
                if let (Some(curve), crate::Obj::Node(owner, n)) = (id.strip_prefix("curves."), &c.obj) {
                    let node = lesson::grade_of(after, *owner)?.nodes.iter().find(|x| x.id == *n)?;
                    let points = serde_json::to_value(&node.curves).ok()?[curve].clone();
                    let a = serde_json::json!({"op": "set_curve", "targets": [changes::object(after.active().map(|q| &**q), &c.obj)], "curve": curve, "points": if points.is_null() { serde_json::json!([]) } else { points }});
                    return Some(if run("grade", a).is_some() { Tried::Came(app.engine.doc.snapshot()) } else { Tried::Nothing });
                }
                let (id, part) = changes::part_of(id);
                let whole = changes::Change { what: changes::What::Value(id.into()), ..c.clone() };
                let v = changes::value(after, &whole, s.f.t)?;
                // (one of several numbers, in a row of its own)
                let v = match part {
                    Some(k) => changes::value(before, &whole, s.f.t).map(|w| std::array::from_fn(|n| if n == k { v[n] } else { w[n] }))?,
                    None => v,
                };
                // (a slider of the Photo page is for all photos that are chosen)
                let mut p = if before.active().is_some_and(|q| q.album) && matches!(c.obj, crate::Obj::Node(..)) {
                    s.begin_frame();
                    let nodes = s.target_nodes();
                    crate::params::Params::of(s, &nodes, false, |d| d.id == id)?
                } else {
                    s.param(&c.addr(after.active().map(|q| &**q)))?.0
                };
                p.edit_stored(id, v, EditPhase::Once);
                p.apply(ui, s);
                Some(Tried::Came(app.engine.doc.snapshot()))
            }
            Act::Invert(c) => {
                let a = serde_json::json!({"targets": [c.obj.addr(None)], "values": {changes::INVERT: !lesson::window_of(before, &c.obj)?.invert}});
                Some(if run("param_set", a).is_some() { Tried::Came(app.engine.doc.snapshot()) } else { Tried::Nothing })
            }
            Act::Crop(_, r) => {
                let ids: Vec<String> = m.scene.select.iter().filter_map(|o| if let crate::Obj::Clip(i) = o { Some(format!("clip:{i}")) } else { None }).collect();
                let a = serde_json::json!({"op": "edit", "ids": ids, "alone": true, "values": {"crop": r}});
                Some(if run("photo", a).is_some() { Tried::Came(app.engine.doc.snapshot()) } else { Tried::Nothing })
            }
            Act::Develop(d) => {
                let ids: Vec<String> = m.scene.select.iter().filter_map(|o| if let crate::Obj::Clip(i) = o { Some(format!("clip:{i}")) } else { None }).collect();
                let a = serde_json::json!({"op": "edit", "ids": ids, "values": {d.key.as_str(): d.value}});
                Some(if run("photo", a).is_some() { Tried::Came(app.engine.doc.snapshot()) } else { Tried::Nothing })
            }
            Act::Type(_, text, Some(c)) if m.tries => {
                let changes::What::Value(id) = &c.what else { return None };
                let (mut p, _) = s.param(&c.addr(after.active().map(|q| &**q)))?;
                p.push(id, ParamAct::Text { s: text.clone(), phase: EditPhase::Once });
                p.apply(ui, s);
                Some(Tried::Came(app.engine.doc.snapshot()))
            }
            Act::Key(c) if m.tries => {
                let changes::What::Value(id) = &c.what else { return None };
                let (mut p, _) = s.param(&c.addr(after.active().map(|q| &**q)))?;
                p.push(id, ParamAct::Key);
                p.apply(ui, s);
                Some(Tried::Came(app.engine.doc.snapshot()))
            }
            // (a look is one wherever it is put: it is taught all the same where an agent put it elsewhere, and can come out a little different)
            Act::Look(key) => {
                let calls = double_click(s, ui, key);
                let done = !calls.is_empty() && calls.iter().all(|(tool, a)| run(tool, a.clone()).is_some());
                let p = app.engine.doc.snapshot();
                (done && lesson::alike(&p, after)).then_some(Tried::Came(p))
            }
            // a thing of the browser does what its double-click runs
            Act::Take(_, key) if m.tries => {
                let calls = double_click(s, ui, key);
                let done = !calls.is_empty() && calls.iter().all(|(tool, a)| run(tool, a.clone()).is_some());
                Some(if done { Tried::Came(app.engine.doc.snapshot()) } else { Tried::Nothing })
            }
            Act::Onto(what) => {
                let q = before.active()?;
                let ids: Vec<pn_base::Id> = m.scene.select.iter().filter_map(|o| if let crate::Obj::Clip(i) = o { Some(*i) } else { None }).collect();
                let all = pn_model::edit::expand_linked(q, &ids);
                let what: Vec<String> = if what.is_empty() { verbs::object::ticked() } else { what.clone() };
                let a = serde_json::json!({"op": "paste_attributes", "clips": all.iter().map(|i| format!("clip:{i}")).collect::<Vec<_>>(), "what": what});
                Some(if run("edit", a).is_some() { Tried::Came(app.engine.doc.snapshot()) } else { Tried::Nothing })
            }
            Act::Call(tool, a) | Act::Pick { tool, call: a, .. } => Some(if run(tool, a.clone()).is_some() { Tried::Came(app.engine.doc.snapshot()) } else { Tried::Nothing }),
            Act::Drop(o, k, insert) => {
                let w = after.active()?.clone();
                let (t, _, y) = w.find(*k)?;
                let of = crate::timeline::drop::arg_of(s, o)?;
                // (above all tracks a new one is made)
                let new = before.active()?.track(t.id).is_none();
                let mode = if new && t.kind == pn_model::TrackKind::Video { "on_top" } else if *insert { "insert" } else { "overwrite" };
                let mut a = serde_json::json!({"sources": [of], "mode": mode, "at": format!("{}f", w.rate.to_frame_round(y.start))});
                let label = if new { format!("V{}", before.active()?.video.len()) } else { w.track_label(t.id) };
                a[if t.kind == pn_model::TrackKind::Audio { "audio_track" } else { "track" }] = serde_json::json!(label);
                Some(if run("place", a).is_some() { Tried::Came(app.engine.doc.snapshot()) } else { Tried::Nothing })
            }
            // what is dragged on the tracks: the call that the drag makes (`timeline/drag.rs`); where a hand takes hold and lets go is tried again when the tracks are on the screen (`make_ready`)
            Act::Carry(k) | Act::Insert(k) | Act::Edge(k) | Act::Ripple(k) | Act::Roll(k) | Act::Slip(k) | Act::Slide(k) => {
                let (q, w) = (before.active()?.clone(), after.active()?.clone());
                let (x, y) = (q.clip(*k)?, w.clip(*k)?);
                let frames = |t: Time| format!("{}f", q.rate.to_frame_round(t.abs()) * t.0.signum());
                let (clip, linked) = (format!("clip:{k}"), s.toggles.linked);
                let trim = |op: &str, head: bool, by: Time| serde_json::json!({"op": op, "clip": clip, "edge": if head { "head" } else { "tail" }, "delta": frames(by), "linked": linked});
                let (tool, a) = match &m.act {
                    // (with what is linked to it, and with what else is chosen)
                    Act::Carry(_) | Act::Insert(_) => {
                        let row = |s: &pn_model::Sequence| s.find(*k).and_then(|f| s.list(f.0.kind).iter().position(|t| t.id == f.0.id)).map_or(0, |n| n as i64);
                        let all: Vec<String> = m.scene.select.iter().filter_map(|o| if let crate::Obj::Clip(i) = o { Some(format!("clip:{i}")) } else { None }).collect();
                        let clips = if all.contains(&clip) { all } else { vec![clip.clone()] };
                        let mode = if matches!(m.act, Act::Insert(_)) { "insert" } else { "overwrite" };
                        ("edit", serde_json::json!({"op": "move", "clips": clips, "dt": frames(y.start - x.start), "dtrack": row(&w) - row(&q), "mode": mode, "linked": linked}))
                    }
                    Act::Roll(_) if y.start != x.start => ("trim", trim("roll", true, y.start - x.start)),
                    Act::Roll(_) => ("trim", trim("roll", false, y.dur - x.dur)),
                    Act::Slip(_) => ("trim", serde_json::json!({"op": "slip", "clip": clip, "delta": frames((y.src_in - x.src_in).mul_f64(1.0 / x.speed.max(1e-6))), "linked": linked})),
                    Act::Slide(_) => ("trim", serde_json::json!({"op": "slide", "clip": clip, "delta": frames(y.start - x.start), "linked": linked})),
                    act => {
                        let (head, ripple) = (lesson::by_head(x, y), matches!(act, Act::Ripple(_)));
                        let mut a = trim(if ripple { "ripple" } else { "resize" }, head, if head { x.dur - y.dur } else { y.dur - x.dur });
                        a["overwrite"] = serde_json::json!(!ripple);
                        ("trim", crate::timeline::in_sync(s, a, ripple))
                    }
                };
                Some(if run(tool, a).is_some() { Tried::Came(app.engine.doc.snapshot()) } else { Tried::Nothing })
            }
            _ => None,
        }
    };
    let moves = lesson::of(steps, plans, from, unlocked, &mut |m| doing(m).unwrap_or(Tried::Cannot));
    i.s.app.engine.doc.show(&was);
    i.s.tl.range = None;
    // (what was copied while it was tried out)
    i.s.app.set_clipboard(serde_json::Value::Null);
    i.s.page = page;
    i.s.begin_frame();
    crate::host::select(&mut i.s, vec![]);
    moves
}
/// What a double-click on something of the library runs: its first click chooses it.
fn double_click(s: &mut Session, ui: &mut Ui, key: &str) -> Vec<(String, serde_json::Value)> {
    let o = crate::browser::apply::from_key(key);
    s.begin_frame();
    crate::host::select(s, vec![o.clone()]);
    s.begin_frame();
    s.dry(|s| crate::browser::apply::open(s, ui, &o))
}
/// What else the window is like: the source that is in the viewer and where it is, the stretch of time that is chosen.
fn stands(s: &mut Session, c: &lesson::Scene) {
    if let Some(crate::Obj::Media(m)) = c.select.last() {
        s.show_source(*m);
        s.app.engine.source.seek(c.source.unwrap_or(Time::ZERO), false)
    }
    s.tl.range = None;
    if c.range.is_some() {
        verbs::range::choose(s, c.range.clone())
    }
}
/// The tracks that have to be seen for this, the first before the others: their kind, and which of them.
fn tracks_at(m: &Move) -> Vec<(pn_model::TrackKind, usize)> {
    let Some((p, q)) = m.states.as_ref().and_then(|s| s.0.active().zip(s.1.active())) else { return vec![] };
    let row = |s: &pn_model::Sequence, t: pn_base::Id| s.tracks().find(|x| x.id == t).and_then(|x| Some((x.kind, s.list(x.kind).iter().position(|y| y.id == t)?)));
    let of = |s: &pn_model::Sequence, i: pn_base::Id| s.find(i).and_then(|f| row(s, f.0.id));
    let clip = |o: &crate::Obj| if let crate::Obj::Clip(i) | crate::Obj::Transition(i, _) = o { of(p, *i) } else { None };
    let mut v: Vec<_> = match &m.act {
        Act::Choose(crate::Obj::Track(t)) => row(p, *t).into_iter().collect(),
        Act::Choose(o) => clip(o).into_iter().collect(),
        Act::Also(v) => v.iter().chain(&m.scene.select).filter_map(clip).collect(),
        Act::Range(r) => r.tracks.iter().filter_map(|t| row(p, *t)).collect(),
        Act::Drop(_, k, _) => of(q, *k).into_iter().collect(),
        Act::Carry(k) | Act::Insert(k) | Act::Edge(k) | Act::Ripple(k) | Act::Roll(k) | Act::Slip(k) | Act::Slide(k) => of(p, *k).into_iter().chain(of(q, *k)).collect(),
        Act::At(_) | Act::Press(_) => m.to.iter().find_map(|t| match t {
            plan::To::OnTrack(_, t) => row(p, *t),
            // (a switch at the name of a track)
            plan::To::Path(x) => x.strip_prefix("timeline/").and_then(|x| x.split_once('/')).and_then(|x| p.tracks().find(|t| p.track_label(t.id) == x.0)).and_then(|t| row(p, t.id)),
            plan::To::Addr(a) => a.strip_prefix("clip:").and_then(|a| a.parse().ok()).and_then(|i| of(p, i)),
            _ => None,
        })
        .into_iter()
        .collect(),
        _ => vec![],
    };
    v.dedup();
    v
}
/// What of the timeline has to be seen for this: from where to where, and how long the smallest part of it is that the eye has to tell, in seconds.
fn seen_at(m: &Move) -> Option<(f64, f64, f64)> {
    let (p, q) = m.states.as_ref().map(|s| (s.0.active(), s.1.active()))?;
    let (p, q) = (p?, q?);
    let of = |s: &pn_model::Sequence, i: &pn_base::Id| s.clip(*i).map(|c| (c.start.secs(), c.end().secs()));
    let clips = |v: &[crate::Obj]| {
        let l: Vec<(f64, f64)> = v.iter().filter_map(|o| if let crate::Obj::Clip(i) = o { of(p, i) } else { None }).collect();
        let (a, b) = l.iter().fold((f64::MAX, 0f64), |x, c| (x.0.min(c.0), x.1.max(c.1)));
        (!l.is_empty()).then(|| (a, b, l.iter().map(|c| c.1 - c.0).fold(f64::MAX, f64::min)))
    };
    match &m.act {
        Act::Playhead(t) => Some((t.secs() - 1.5, t.secs() + 1.5, 1.0)),
        Act::Choose(crate::Obj::Transition(i, e)) => p.clip(*i).map(|c| if *e == crate::objects::Edge::Head { (c.start, c.head.as_ref()) } else { (c.end(), c.tail.as_ref()) }).map(|(t, x)| (t.secs() - 1.0, t.secs() + 1.0, x.map_or(1.0, |x| x.dur.secs()))),
        Act::Choose(o) => clips(std::slice::from_ref(o)),
        Act::Also(v) => clips(&[m.scene.select.clone(), v.clone()].concat()),
        Act::Range(r) => Some((r.from.secs(), r.to.secs(), (r.to - r.from).secs())),
        Act::Drop(_, k, _) => of(q, k).map(|(a, b)| (a, b, b - a)),
        Act::Carry(k) | Act::Insert(k) | Act::Edge(k) | Act::Ripple(k) | Act::Roll(k) | Act::Slip(k) | Act::Slide(k) => {
            let (x, y) = (p.clip(*k)?, q.clip(*k)?);
            let by = [(y.start - x.start).abs(), (y.end() - x.end()).abs(), (y.src_in - x.src_in).abs()].into_iter().max()?.secs();
            let (a, b) = (x.start.min(y.start).secs(), x.end().max(y.end()).secs());
            // (what only goes onto another track need not be near)
            Some((a, b, if by > 0.0 { by.max(0.04) } else { b - a }))
        }
        Act::Press(_) => m.to.iter().find_map(|t| if let plan::To::Span(a, b) = t { Some((a.secs(), b.secs(), (*b - *a).secs())) } else { None }).or_else(|| clips(&m.scene.select)),
        _ => None,
    }
}
/// The timeline goes there, and comes nearer where it is too far away; where it is seen already it stays.
fn in_sight(v: &mut crate::session::TimelineView, a: f64, b: f64, part: f64, end: f64) {
    // (points that a part has to have, and that are free at both sides)
    const PART: f64 = 36.0;
    const FREE: f64 = 24.0;
    let w = v.width as f64 - 2.0 * FREE;
    if w < 100.0 || v.scale <= 0.0 || !(b >= a) {
        return;
    }
    let a = a.max(0.0);
    let most = w / (b - a).max(1e-3);
    let least = (PART / part.max(1e-3)).min(most);
    // (behind the last clip there is the more room the nearer one is)
    let scale = if b > end { most } else { v.scale.clamp(least, most) };
    let from = v.origin.secs();
    if scale == v.scale && a >= from && b <= from + (v.width as f64 - FREE) / scale {
        return;
    }
    v.scale = scale;
    v.origin = Time::from_secs(((a + b) / 2.0 - v.width as f64 / scale / 2.0).max(0.0))
}
/// What was found to be done by hand is no command any more.
fn by_hand(plans: &mut [Plan], moves: &[Move]) {
    for (i, p) in plans.iter_mut().enumerate().filter(|p| p.1.only.is_some()) {
        let mut l = moves.iter().filter(|m| m.step == i).peekable();
        if l.peek().is_some() && l.all(|m| !m.told && m.act != Act::Whole) {
            p.only = None
        }
    }
}
/// The page that a lesson begins on.
fn begins(steps: &[Step]) -> Page {
    let album = steps.iter().filter_map(|s| s.states.as_ref().ok()).any(|s| s.0.active().is_some_and(|q| q.album));
    if album { Page::Photo } else { Page::Edit }
}
/// The person is where they were.
fn left(sh: &mut Shell, ui: &mut Ui) {
    let Some(r) = sh.replay.take() else { return };
    ui.set_recording(r.recorded);
    *sh.s.app.replay.now.lock() = None;
    sh.host.set_replay(false);
    // (looks, keys and language are those of the page again)
    sh.unapply();
    if let Some(i) = r.inner {
        let app = i.s.app.clone();
        drop(i);
        // (its pictures and threads go beside the window)
        sys::spawn("pounce.replay", sys::Qos::Utility, move || drop(app));
    }
    ui.relayout();
    ui.repaint();
}
/// The window is about to be needed for something else: it is left at once.
pub(crate) fn leave_now(sh: &mut Shell, ui: &mut Ui) {
    if let Some(r) = &mut sh.replay {
        r.leaving = true;
        ui.repaint()
    }
}

/// The handles of a shape or of a crop that make it wider, higher, and larger as a whole.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Right,
    Low,
    Left,
    Top,
    Corner,
}
impl Side {
    fn of(self, r: Rect) -> Vec2 {
        match self {
            Side::Right => vec2(r.r(), r.cy()),
            Side::Low => vec2(r.cx(), r.b()),
            Side::Left => vec2(r.x, r.cy()),
            Side::Top => vec2(r.cx(), r.y),
            Side::Corner => vec2(r.r(), r.b()),
        }
    }
    fn key(self) -> &'static str {
        ["right", "bottom", "left", "top", "bottomRight"][self as usize]
    }
    fn says(self) -> &'static str {
        tr(["replay.drag_right", "replay.drag_low", "replay.drag_left", "replay.drag_top", "replay.drag_corner"][self as usize]).text
    }
}
/// What will be there.
pub(crate) enum Ghost {
    Round(Rect),
    Box(Rect),
    /// A line, or one that is closed.
    Line(Vec<Vec2>, bool),
    /// A curve, and the points of it that are dragged.
    Curve(Vec<Vec2>, Vec<Vec2>),
}
pub(crate) struct Pull {
    pub lit: Rect,
    /// Where the hand goes.
    pub way: Vec<Vec2>,
    pub ghost: Ghost,
}
fn both(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    pn_base::rect(x, y, a.r().max(b.r()) - x, a.b().max(b.b()) - y)
}
/// What is said at the control: what to do, and what it is good for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub order: String,
    /// How a hand does it.
    pub how: String,
    /// The other way: by the keyboard.
    pub or: String,
    pub key: Option<Shortcut>,
    pub why: String,
    /// Before and after, at the control itself.
    pub numbers: String,
    /// It is no order: it cannot be shown, or went wrong.
    pub told: bool,
    /// It can come out a little different.
    pub rough: bool,
}
/// The numbers of a value that differ: what each is called (one that is alone has no name), what it is in the one and in the other.
pub(crate) fn differing(d: &ParamDesc, a: [f32; 4], b: [f32; 4]) -> Vec<(String, String, String)> {
    let l = differing_each(d, a, b);
    // (all of them, by the same)
    match l.first() {
        Some((_, x, y)) if d.kind.numeric() && l.len() == d.kind.comps() && l.iter().all(|k| (&k.1, &k.2) == (x, y)) => vec![(String::new(), x.clone(), y.clone())],
        _ => l,
    }
}
/// The same; each is told, also where all of them get the same.
fn differing_each(d: &ParamDesc, a: [f32; 4], b: [f32; 4]) -> Vec<(String, String, String)> {
    let comps = d.kind.comps();
    if !d.kind.numeric() {
        let (x, y) = (d.text_of(&ParamVal::new(a)), d.text_of(&ParamVal::new(b)));
        return if matches!(d.kind, ParamKind::Choice | ParamKind::Color) && x != y { vec![(String::new(), x, y)] } else { vec![] };
    }
    // (the wheels of photos have other numbers below them)
    if crate::params::look::in_photos() && crate::photo_colour::wheel(d.id).is_some() {
        return crate::photo_colour::tints(a, b);
    }
    // (with as many digits as tell them apart)
    let plain = d.fmt();
    let full = (0..4).map(|n| NumFmt { decimals: plain.decimals + n, ..plain }).find(|f| (0..comps).any(|k| f.number(a[k]) != f.number(b[k]))).unwrap_or(plain);
    let l: Vec<usize> = (0..comps).filter(|k| full.number(a[*k]) != full.number(b[*k])).collect();
    // (no more digits than say it: 10 → 50, 1.00 → 1.11)
    let says = |n: u8| {
        let round = |x: f32, n: u8| (x as f64 * 10f64.powi(n as i32)).round() / 10f64.powi(n as i32);
        let same = |x: f32| (round(x, n) - round(x, full.decimals)).abs() < 1e-7;
        l.iter().all(|k| same(a[*k]) && same(b[*k]))
    };
    let fmt = NumFmt { decimals: (0..=full.decimals).find(|n| says(*n)).unwrap_or(full.decimals), ..full };
    let unit = if fmt.unit.is_empty() { String::new() } else { format!(" {}", fmt.unit) };
    let one = |k: usize| (fmt.number(a[k]), fmt.number(b[k]) + &unit);
    if comps == 1 {
        return l.iter().map(|_| (String::new(), one(0).0, one(0).1)).collect();
    }
    let of = |keys: &[&str]| d.comp_names.len() >= keys.len() && d.comp_names[..keys.len()] == *keys;
    let words = match () {
        _ if of(&["R", "G", "B"]) => vec![tr("replay.red"), tr("replay.green"), tr("replay.blue"), tr("replay.all")],
        _ if of(&["L", "R", "T", "B"]) => vec![tr("desk.side_l"), tr("desk.side_r"), tr("desk.side_t"), tr("desk.side_b")],
        _ => vec![],
    };
    let name = |k: usize| words.get(k).map_or_else(|| d.comp_names.get(k).copied().unwrap_or(""), |w| w.text).to_string();
    l.into_iter().map(|k| (name(k), one(k).0, one(k).1)).collect()
}
/// A clip that is dragged onto a track which is not there yet: of what kind.
fn let_new(m: &Move, clip: pn_base::Id) -> Option<pn_model::TrackKind> {
    let (a, b) = m.states.as_ref()?;
    let t = b.active()?.find(clip)?.0;
    a.active()?.track(t.id).is_none().then_some(t.kind)
}
/// The points of a curve in a state; whether it is one of brightness, and whether it goes round (hues).
fn curve_in(p: &pn_model::Project, c: &changes::Change) -> Option<(Vec<[f32; 2]>, bool, bool)> {
    let (changes::What::Value(id), crate::Obj::Node(owner, n)) = (&c.what, &c.obj) else { return None };
    let v = serde_json::to_value(&lesson::grade_of(p, *owner)?.nodes.iter().find(|x| x.id == *n)?.curves).ok()?;
    let key = id.strip_prefix("curves.")?;
    let l = v[key].as_array().into_iter().flatten().filter_map(|p| Some([p[0].as_f64()? as f32, p[1].as_f64()? as f32])).collect();
    Some((l, matches!(key, "y" | "r" | "g" | "b"), key.starts_with("hue")))
}
/// The curve of a photo as somebody draws it: from black to white. That of an agent goes on beyond white, where no hand gets to: it is told by as many points as come near it.
fn from_black_to_white(pts: &[[f32; 2]], seen: &crate::desk::curves::Seen) -> Vec<[f32; 2]> {
    let line = |p: &[[f32; 2]], x: f32| seen.of(pn_color::curve::eval_curve(p, seen.code(x), false, seen.code(x)).clamp(0.0, 1.0)).min(1.0);
    let at = |x: &f32| [seen.code(*x), seen.code(line(pts, *x))];
    let mut xs: Vec<f32> = pts.iter().map(|p| seen.of(p[0])).filter(|x| (0.02..0.98).contains(x)).chain([0.0, 1.0]).collect();
    loop {
        xs.sort_by(f32::total_cmp);
        let l: Vec<[f32; 2]> = xs.iter().map(at).collect();
        // where it is furthest off
        let far = (1..40).map(|k| k as f32 / 40.0).filter(|x| xs.iter().all(|o| (o - x).abs() > 0.08)).map(|x| (x, (line(&l, x) - line(pts, x)).abs())).max_by(|a, b| a.1.total_cmp(&b.1));
        match far {
            Some((x, off)) if off > 0.012 && xs.len() < 7 => xs.push(x),
            _ => return l,
        }
    }
}
fn i_seq(r: &Replay) -> Option<pn_model::SequenceRef> {
    r.inner.as_ref().and_then(|i| i.s.seq().cloned())
}
/// A place on a way, 0..1 of it.
fn along(way: &[Vec2], k: f32) -> Vec2 {
    let all: f32 = way.windows(2).map(|w| (w[1] - w[0]).len()).sum();
    let mut left = all * k;
    for w in way.windows(2) {
        let d = (w[1] - w[0]).len();
        if left <= d && d > 0.0 {
            return w[0] + (w[1] - w[0]) * (left / d);
        }
        left -= d
    }
    way.last().copied().unwrap_or(vec2(0.0, 0.0))
}
pub(crate) const PAGE_NAMES: [&str; 8] = ["page.media", "page.edit", "page.color", "page.audio", "page.deliver", "page.photo", "page.cut", "page.compose"];
/// Between the parts of a list.
pub(crate) fn list_mark() -> &'static str {
    let plain = ", ";
    match pn_ui::i18n::lang() {
        Lang::Zh => "\u{ff0c}",
        Lang::Ja => "\u{3001}",
        _ => plain,
    }
}
// ------------------------------------------------------------------ where things are
/// A parameter is the subject: its panel brings it into view, whatever tab or search is open there.
fn row(sh: &mut Shell, ui: &mut Ui, page: Page, c: &changes::Change) {
    let q = sh.s.seq().cloned();
    // (of several the inspector has the rows of the one that was chosen last)
    let lead = sh.s.sel.lead.clone().filter(|l| sh.s.sel.len() > 1 && matches!(l, crate::Obj::Clip(_)) && sh.s.sel.contains(&c.obj));
    let what = match &c.what {
        changes::What::Value(id) => changes::What::Value(changes::part_of(id).0.into()),
        w => w.clone(),
    };
    let c = &changes::Change { obj: lead.unwrap_or(c.obj.clone()), what, ..c.clone() };
    let addr = c.addr(q.as_deref());
    ui.persist.set("inspector/tab", "all");
    ui.persist.set("inspector/tab.audio", "all");
    sh.panels.inspector.show_row();
    sh.s.choose(&addr);
    ui.set_subject(&addr);
    match (page, &c.obj, &c.what) {
        (Page::Photo, _, changes::What::Value(id)) if id.starts_with("curves.") => crate::photo_light::show_curve(ui, &id[7..]),
        (Page::Color, crate::Obj::Window(..), _) => sh.panels.inspector.open_for("windows"),
        (Page::Color, _, changes::What::Value(id)) => match id.strip_prefix("curves.") {
            Some(k) => {
                sh.panels.inspector.open_for(if matches!(k, "y" | "r" | "g" | "b") { "curves" } else { "hue" });
                sh.panels.inspector.show_curve(k)
            }
            None => sh.panels.inspector.open_for(id),
        },
        _ => {}
    }
}
/// The page, the panel and the row of what changed, in a window (the guard over places asks for it as a replay does).
pub fn bring(sh: &mut Shell, ui: &mut Ui, c: &changes::Change) {
    let q = sh.s.seq().cloned();
    let (page, panel) = plan::home(c, q.as_deref());
    if sh.s.page != page {
        verbs::view::go_page(&mut sh.s, ui, page);
    }
    layout::show(ui, page, panel);
    crate::host::select(&mut sh.s, plan::shown_by(&c.obj));
    row(sh, ui, page, c);
    ui.relayout()
}
/// The n-th tab of the colour desk.
pub fn bring_tab(sh: &mut Shell, n: usize) {
    sh.panels.inspector.try_tab(n.min(crate::desk::TRIES - 1))
}

// ------------------------------------------------------------------ a frame
/// Commands of the interface that go beyond the project: not in a replay, whoever does it themselves has the others.
const OUTSIDE: [&str; 27] = [
    "project.", "app.", "agent.", "window.fullscreen", "window.second", "capture.", "macro.", "plugin.", "settings.", "connections.", "surface.", "extensions.", "cache.", "model.", "job.", "media.import", "media.ingest", "media.photos", "media.eject", "media.watch", "photo.follow", "photo.export",
    "frame.", "recipe.", "unsaved.", "assistant.", "panel.assistant",
];
const INSIDE: [&str; 2] = ["app.palette", "app.shortcuts"];
fn outside(id: &str) -> bool {
    OUTSIDE.iter().any(|p| id.starts_with(p)) && !INSIDE.contains(&id)
}
fn frame(r: &mut Replay, sh: &mut Shell, ui: &mut Ui) {
    // (from the menu bar: nothing of it is meant for the copy while it is watched)
    if ui.peek_command().is_some_and(|c| !r.follow || outside(c.0)) {
        ui.any_command();
        ui.say(tr("replay.not_here").text);
    }
    follow::pressed(r, ui);
    // (an agent's look at the window, which ended meanwhile, has switched it off)
    ui.set_recording(true);
    if let (Some(steps), Some(i)) = (r.other.take(), r.inner.as_mut()) {
        r.plans = steps.iter().map(Plan::of).collect();
        r.moves = teach(i, ui, &steps, &r.plans, begins(&steps));
        by_hand(&mut r.plans, &r.moves);
        (r.steps, r.words, r.card) = (steps, None, None);
        r.turn(0)
    }
    keys(r, ui);
    r.advance(ui);
    if r.before
        && let (Some(before), Some(i)) = (r.was(), r.inner.as_mut())
    {
        i.s.preview_state(ui, tr("replay.before").text, before);
    }
    if let Some(i) = r.inner.as_mut() {
        ui.above_strip(STRIP, |ui| i.ui(ui));
    }
    r.say(ui);
    draw::all(r, sh, ui);
}
/// Keys of a replay that is watched; whoever does it themselves has the keys of the interface.
fn keys(r: &mut Replay, ui: &mut Ui) {
    r.before = (ui.key_down(Key::Char('b')) && !r.follow) || r.before && r.follow && ui.input.any_down();
    if r.follow {
        // one level up (G-26): what is open and chosen on the copy first, then back to watching
        let top = r.inner.as_ref().is_some_and(|i| i.s.sel.is_empty() && i.s.sub.is_empty()) && !ui.any_popup() && !ui.editing_text();
        if top && ui.key(Key::Escape) {
            (r.follow, r.playing) = (false, false);
            let m = r.m;
            r.turn(m)
        }
        return;
    }
    // (a button of the strip that has the keyboard is pressed by it)
    let free = ui.focus().is_none();
    if free && (ui.key(Key::Space) || ui.key(Key::Right) || ui.key(Key::Enter)) {
        r.next()
    } else if free && ui.key(Key::Left) {
        r.back()
    } else if ui.key(Key::Escape) || ui.key_down(Key::Escape) && r.now().is_some_and(|m| m.scene.menu.is_some()) {
        // (a menu that is shown open is not closed by it)
        if r.list {
            r.list = false
        } else {
            r.leaving = true;
            ui.leave_world()
        }
    }
    let _ = ui.key(Key::Char('b'));
}
impl Replay {
    /// How long something that is said stands while it plays: as long as it takes to read it.
    fn read(&self) -> f32 {
        let letters: usize = self.card.as_ref().map_or(0, |c| c.order.chars().chain(c.why.chars()).map(|c| if c.is_ascii() { 1 } else { 3 }).sum());
        (1.2 + letters as f32 * 0.03).min(6.0)
    }
    fn advance(&mut self, ui: &mut Ui) {
        if self.moves.is_empty() {
            return;
        }
        let dt = ui.dt() * SPEEDS[self.speed];
        self.t += dt;
        if let Some(f) = &mut self.flight {
            f.k = if ui.reduced_motion() { 1.0 } else { (f.k + dt / MOVE).min(1.0) };
        }
        let still = ui.reduced_motion();
        match self.phase {
            // (what is lit breathes)
            Phase::Stand | Phase::Wait if !still => ui.repaint_after(1.0 / 30.0),
            Phase::Stand | Phase::Wait | Phase::End => {}
            _ => ui.repaint(),
        }
        if std::mem::take(&mut self.over) {
            return self.end(ui);
        }
        match self.phase {
            Phase::Set => self.make_ready(ui),
            Phase::Go => {
                let d = ((self.target() - self.start).len() / 1100.0).clamp(0.3, 0.8);
                let k = if still { 1.0 } else { (self.t / d).min(1.0) };
                let e = k * k * (3.0 - 2.0 * k);
                self.pointer = self.start + (self.target() - self.start) * e;
                if k >= 1.0 {
                    self.to(Phase::Stand);
                }
            }
            Phase::Stand => {
                self.seek(ui);
                if self.hold.is_some() || self.playing && self.t >= self.read() {
                    self.press()
                } else if self.playing {
                    ui.repaint()
                }
            }
            Phase::Press => {
                if self.t >= PRESS || still {
                    if self.now().is_some_and(|m| m.leads) { self.to(Phase::Rest) } else { self.to(Phase::Run) }
                }
            }
            Phase::Run => self.run_values(ui, still),
            Phase::Wait => follow::look(self, ui),
            Phase::Rest => {
                self.down = false;
                let (leads, last) = self.now().map_or((true, true), |m| (m.leads, m.last));
                if last && self.hold == Some(self.at) {
                    return;
                }
                // (what came of it is seen before the next is said)
                if self.t >= if leads { 0.08 } else if still { 0.2 } else { 0.7 } {
                    let hold = self.hold;
                    if self.m + 1 < self.moves.len() {
                        self.turn(self.m + 1);
                        self.hold = hold
                    } else {
                        self.end(ui)
                    }
                }
            }
            Phase::End => {}
        }
    }
    /// All of it was shown.
    fn end(&mut self, ui: &mut Ui) {
        if let Some((_, after)) = self.states() {
            self.shows(&after)
        }
        ui.close_popups();
        (self.playing, self.down, self.hold) = (false, false, None);
        self.to(Phase::End);
        ui.relayout()
    }
    fn to(&mut self, p: Phase) {
        (self.phase, self.t) = (p, 0.0)
    }
    /// The middle of what is aimed at, or where the pointer is.
    fn target(&self) -> Vec2 {
        self.grip.or_else(|| self.aim.map(|r| vec2(r.cx(), r.cy()))).unwrap_or(self.pointer)
    }
    /// Where the hand is on a control that shows this value: the thumb of a slider, the puck of a wheel.
    fn held(&self, c: &changes::Change, v: [f32; 4]) -> Option<Vec2> {
        let (a, i) = (self.aim?, self.inner.as_ref()?);
        let changes::What::Value(id) = &c.what else { return None };
        if let Some(Act::Drag(_)) = self.now().map(|m| &m.act) {
            return Some(self.side().map_or(a.center(), |s| s.of(a)));
        }
        let q = i.s.seq().cloned();
        let (p, n) = i.s.param(&c.addr(q.as_deref()))?;
        let (d, f) = (p.desc_of(changes::part_of(id).0)?, p.factor(n));
        // (of its soft range, as far as it goes)
        let part = ((f.show(v[0]) - d.smin) / (d.smax - d.smin)).clamp(0.0, 1.0);
        match self.role? {
            Role::Wheel if self.by_wheel() == "replay.how_wheel" => {
                let k = if matches!(id.as_str(), "lift" | "offset") { 0.25 } else { 0.6 };
                let u = rgb_to_puck([v[0], v[1], v[2]], k);
                let far = u.len().max(1.0);
                Some(vec2(a.cx() + u.x / far * (a.w / 2.0 - 8.0), a.cy() - u.y / far * (a.h / 2.0 - 8.0)))
            }
            Role::Slider if a.w > a.h && part.is_finite() => Some(vec2(a.x + 4.0 + part * (a.w - 8.0), a.cy())),
            Role::Fader if part.is_finite() => Some(vec2(a.cx(), a.b() - 6.0 - part * (a.h - 12.0))),
            _ => None,
        }
    }
    /// From where to where the thumb of a slider of the Photo page goes.
    fn thumbs(&self) -> Option<[Vec2; 2]> {
        let Some(Act::Develop(d)) = self.now().map(|m| &m.act) else { return None };
        let (a, (lo, hi), (x, y)) = (self.aim?, d.reach()?, d.runs?);
        let at = |v: f32| vec2(a.x + 4.0 + ((v - lo) / (hi - lo)).clamp(0.0, 1.0) * (a.w - 8.0), a.cy());
        (self.role == Some(Role::Slider) && a.w > a.h).then(|| [at(x), at(y)])
    }
    /// Where the hand goes that drags something.
    pub fn way(&self, ui: &Ui) -> Vec<Vec2> {
        self.pulled(ui).map(|p| p.way).unwrap_or_default()
    }
    /// The curve of a photo is drawn over what is seen, and not over its codes.
    fn see(&self, v: f32) -> f32 {
        self.seen.as_ref().filter(|s| s.0 == self.m).map_or(v, |s| s.1.of(v))
    }
    fn code(&self, v: f32) -> f32 {
        self.seen.as_ref().filter(|s| s.0 == self.m).map_or(v, |s| s.1.code(v))
    }
    /// A point of a curve of brightness changes something that is seen.
    fn off_line(&self, p: [f32; 2]) -> bool {
        (self.see(p[0]) - self.see(p[1])).abs() > if self.seen.as_ref().is_some_and(|s| s.0 == self.m) { 4e-3 } else { 1e-4 }
    }
    /// The points of a curve that are dragged now: from where the line is to where it goes.
    pub fn rings(&self, ui: &Ui) -> Vec<(Vec2, Vec2)> {
        let of = || {
            let (Act::Set(c), a, i) = (&self.now()?.act, self.aim?, self.inner.as_ref()?) else { return None };
            let Ghost::Curve(_, to) = self.pulled(ui)?.ghost else { return None };
            // (a photo that was never developed has none)
            let (_, tone, round) = self.curve_of(c)?;
            let pts = curve_in(&i.s.app.engine.doc.snapshot(), c).map(|x| x.0).unwrap_or_default();
            let line = |x: f32| {
                let x = self.code(x);
                self.see(pn_color::curve::eval_curve(&pts, x, round, if tone { x } else { 0.5 }).clamp(0.0, 1.0))
            };
            Some(to.into_iter().map(|p| (vec2(p.x, a.b() - line((p.x - a.x) / a.w.max(1.0)) * a.h), p)).collect())
        };
        of().unwrap_or_default()
    }
    /// The size of a shape is dragged: by which of its handles.
    pub(crate) fn side(&self) -> Option<Side> {
        let m = self.now()?;
        let Act::Drag(c @ changes::Change { what: changes::What::Value(id), .. }) = &m.act else { return None };
        let (a, b) = m.states.as_ref().filter(|_| id == "size")?;
        let t = self.inner.as_ref()?.s.f.t;
        let (x, y) = (changes::value(a, c, t)?, changes::value(b, c, t)?);
        let same = |k: usize| (x[k] - y[k]).abs() < 1e-4;
        Some(if same(1) { Side::Right } else if same(0) { Side::Low } else { Side::Corner })
    }
    /// Where that handle is on the screen.
    fn handle_at(&self, ui: &Ui, o: &crate::Obj, side: Side) -> Option<Vec2> {
        let crate::Obj::Window(_, _, w) = o else { return None };
        let end = format!("/window.{w}/{}", side.key());
        ui.tree().nodes.iter().find(|n| n.path.ends_with(&end)).map(|n| n.rect.center())
    }
    /// What is dragged: what it is about, the way of the hand, and what it will be like.
    pub(crate) fn pulled(&self, ui: &Ui) -> Option<Pull> {
        let (m, i, a) = (self.now()?, self.inner.as_ref()?, self.aim?);
        let (_, after) = self.states()?;
        match &m.act {
            Act::Set(c) if self.role == Some(Role::Curve) => {
                let (pts, tone, round) = self.curve_of(c)?;
                let at = |p: [f32; 2]| vec2(a.x + self.see(p[0]) * a.w, a.b() - self.see(p[1]) * a.h);
                let line = (0..=64).map(|k| self.code(k as f32 / 64.0)).map(|x| at([x, pn_color::curve::eval_curve(&pts, x, round, if tone { x } else { 0.5 }).clamp(0.0, 1.0)])).collect();
                let own = pts.iter().filter(|p| !tone || self.off_line(**p)).map(|p| at(*p)).collect();
                Some(Pull { lit: a, way: vec![], ghost: Ghost::Curve(line, own) })
            }
            Act::Drag(c) => {
                let changes::What::Value(id) = &c.what else { return None };
                let p = i.s.app.engine.doc.snapshot();
                let of = |s: &pn_model::Project, id: &str| changes::value(s, &changes::Change { what: changes::What::Value(id.into()), ..c.clone() }, i.s.f.t);
                let (c0, s0) = (of(&p, "center")?, of(&p, "size")?);
                let (c1, s1) = if id == "size" { (c0, of(&after, "size")?) } else { (of(&after, "center")?, s0) };
                // (points of the screen for the whole of the picture)
                let k = vec2(a.w / (2.0 * s0[0]).max(1e-4), a.h / (2.0 * s0[1]).max(1e-4));
                let (x, y) = (a.cx() + (c1[0] - c0[0]) * k.x, a.cy() + (c1[1] - c0[1]) * k.y);
                let (w, h) = (2.0 * s1[0] * k.x, 2.0 * s1[1] * k.y);
                let to = pn_base::rect(x - w / 2.0, y - h / 2.0, w, h);
                let round = lesson::window_of(&after, &c.obj).is_some_and(|w| w.kind == pn_model::WindowType::Circle);
                let way = match self.side() {
                    Some(side) => {
                        // (from the handle, by as much as its edge goes; beside a small shape handles stand further out)
                        let from = self.handle_at(ui, &c.obj, side).unwrap_or(side.of(a));
                        vec![from, from + (side.of(to) - side.of(a))]
                    }
                    None => vec![a.center(), to.center()],
                };
                Some(Pull { lit: both(a, to), way, ghost: if round { Ghost::Round(to) } else { Ghost::Box(to) } })
            }
            Act::Crop(side, to) => {
                // (where the photo lies in the frame while all of it is seen)
                let (q, c) = (i.s.seq()?, i.s.target_clip()?);
                let m = i.s.f.p.media.get(&c.media)?;
                let [fx, fy, fw, fh] = pn_commands::tools::photo_part(q, &crate::photo_crop::whole(&c), m).map(|v| v as f32);
                let r = self.frame_of()?;
                let place = |b: [f64; 4]| pn_base::rect(r.x + (fx + b[0] as f32 * fw) * r.w, r.y + (fy + b[1] as f32 * fh) * r.h, b[2] as f32 * fw * r.w, b[3] as f32 * fh * r.h);
                let (now, to) = (place(pn_commands::tools::photo_room(q, &c, m).crop()), place(*to));
                let end = format!("/crop/{}", side.key());
                let from = ui.tree().nodes.iter().find(|n| n.path.ends_with(&end)).map_or(side.of(now), |n| n.rect.center());
                let by = side.of(to) - side.of(now);
                let by = if matches!(side, Side::Left | Side::Right) { vec2(by.x, 0.0) } else { vec2(0.0, by.y) };
                Some(Pull { lit: both(now, to), way: vec![from, from + by], ghost: Ghost::Box(to) })
            }
            Act::Range(x) => {
                let q = i.s.seq()?;
                let lanes: Vec<Rect> = x.tracks.iter().filter_map(|t| self.lane(ui, q, *t)).collect();
                let (l, r) = (self.time_x(ui, x.from)?, self.time_x(ui, x.to)?);
                let (top, low) = (lanes.iter().map(|r| r.y).fold(f32::MAX, f32::min), lanes.iter().map(|r| r.b()).fold(0.0, f32::max));
                if lanes.is_empty() {
                    return None;
                }
                let to = pn_base::rect(l, top, (r - l).max(4.0), low - top);
                Some(Pull { lit: to, way: vec![vec2(l + 1.0, top + 10.0), vec2(r - 1.0, low - 10.0)], ghost: Ghost::Box(to) })
            }
            Act::Drop(..) => {
                let h = i.panels.timeline.hand.shown.as_ref()?;
                Some(Pull { lit: h.ghost, way: vec![a.center(), h.way[1]], ghost: Ghost::Box(h.ghost) })
            }
            Act::Carry(_) | Act::Insert(_) | Act::Edge(_) | Act::Ripple(_) | Act::Roll(_) | Act::Slip(_) | Act::Slide(_) => {
                let h = i.panels.timeline.hand.shown.as_ref()?;
                Some(Pull { lit: both(h.clip, h.ghost), way: h.way.to_vec(), ghost: Ghost::Box(h.ghost) })
            }
            // (a circle from its middle: what it becomes is seen)
            Act::Draw(v) if v.len() == 2 && self.moves.get(self.m.wrapping_sub(1)).is_some_and(|x| x.act == Act::Item("radial")) => {
                let (mid, end) = (self.in_picture(v[0])?, self.in_picture(v[1])?);
                let (w, h) = ((end.x - mid.x).abs(), (end.y - mid.y).abs());
                let to = pn_base::rect(mid.x - w, mid.y - h, 2.0 * w, 2.0 * h);
                Some(Pull { lit: to, way: vec![mid, end], ghost: Ghost::Round(to) })
            }
            Act::Stroke(v) | Act::Draw(v) | Act::Outline(v) => {
                let l: Vec<Vec2> = v.iter().filter_map(|p| self.in_picture(*p)).collect();
                let first = *l.first()?;
                let lit = l.iter().fold(pn_base::rect(first.x, first.y, 1.0, 1.0), |r, p| both(r, pn_base::rect(p.x, p.y, 1.0, 1.0)));
                let closed = matches!(m.act, Act::Outline(_));
                Some(Pull { lit: if closed { both(lit, a) } else { pn_base::rect(lit.x - 14.0, lit.y - 14.0, lit.w + 28.0, lit.h + 28.0) }, way: if closed { vec![] } else { l.clone() }, ghost: Ghost::Line(l, closed) })
            }
            _ => None,
        }
    }
    /// What is pressed is looked for on the screen.
    fn seek(&mut self, ui: &mut Ui) -> bool {
        let Some(m) = self.now().cloned() else { return false };
        if let (Page::Photo, Act::Set(changes::Change { what: changes::What::Value(id), .. }), Some(i)) = (m.scene.page, &m.act, &self.inner)
            && id.starts_with("curves.")
            && self.seen.as_ref().is_none_or(|s| s.0 != self.m)
            && let Some(c) = i.s.target_clip()
        {
            self.seen = Some((self.m, crate::desk::curves::seen_of(&i.s, &c)))
        }
        let panels = self.inner.as_ref().map(|i| i.s.win.rects.clone()).unwrap_or_default();
        // (a menu that was closed meanwhile)
        if let Some(b) = m.scene.menu.filter(|_| !self.follow) {
            let n = plan::find(ui.tree(), &plan::To::Path(b.into()), m.scene.panel).map(|n| (n.id, n.rect));
            if let Some((id, r)) = n.filter(|n| !ui.menu_of_open(n.0)) {
                ui.open_menu_of(id, r);
                ui.repaint();
                return false;
            }
        } else if !self.follow && ui.any_popup() {
            ui.close_popups()
        }
        ui.show_item(match &m.act {
            Act::Item(id) if !self.follow => Some(*id),
            _ => None,
        });
        self.picture = plan::find(ui.tree(), &plan::To::Path("viewer/program".into()), Some(layout::PanelId::Viewer)).map(|n| n.rect);
        let a = plan::Aim { to: m.to.clone(), value: None };
        let found = match m.to.first() {
            Some(plan::To::Time(t)) => self.moment_at(ui, *t).map(|r| (r, None)),
            Some(plan::To::Source(t)) => self.source_at(ui, *t).map(|r| (r, None)),
            Some(plan::To::OnTrack(t, k)) => self.on_track(ui, *t, *k).map(|r| (r, None)),
            // (by a key, or in the menu: what it is about is lit)
            Some(t @ plan::To::Command(_)) if plan::find(ui.tree(), t, m.scene.panel).is_none() && m.to.iter().any(|t| matches!(t, plan::To::Span(..))) => m.to.iter().find_map(|t| if let plan::To::Span(a, b) = t { self.span(ui, *a, *b) } else { None }).map(|r| (r, None)),
            // (the card of what is only in the menu bar stands below that, and nothing is lit)
            Some(t @ plan::To::Command(id)) if plan::find(ui.tree(), t, m.scene.panel).is_none() && hands::key_of(ui, id).is_none() && !hands::menu_of(id).is_empty() => None,
            Some(t @ plan::To::Command(_)) if plan::find(ui.tree(), t, m.scene.panel).is_none() => m.to.iter().find_map(|t| match t {
                plan::To::Addr(a) => ui.tree().nodes.iter().find(|n| n.addr == *a && (n.path.contains("/timeline/tracks/") || n.path.contains("/shots/") || a.starts_with("fx:") && n.role == Role::Group) && n.visible.w >= 4.0 && n.visible.h >= 4.0).map(|n| (plan::spot(n), Some(n))),
                plan::To::Path(_) => plan::find(ui.tree(), t, m.scene.panel).map(|n| (plan::spot(n), Some(n))),
                plan::To::OnTrack(t, k) => self.on_track(ui, *t, *k).map(|r| (r, None)),
                _ => None,
            }),
            Some(plan::To::Spot(p)) => self.in_picture(*p).map(|p| (pn_base::rect(p.x - 14.0, p.y - 14.0, 28.0, 28.0), None)),
            _ => plan::aim(ui.tree(), &a, m.scene.panel, &panels),
        };
        (self.more, self.single) = (vec![], false);
        // (a wheel whose colour stays: how bright it is stands below it, as the first number and as a dial)
        let found = match found {
            Some((_, Some(n))) if n.role == Role::Wheel && matches!(m.act, Act::Set(_)) && self.by_wheel() == "replay.how_dial" && self.below_wheel(ui, n).is_some() => {
                let [number, dial] = self.below_wheel(ui, n).unwrap_or_default();
                self.more = vec![dial];
                Some((number, Some(n)))
            }
            f => f,
        };
        // (of several numbers those that are set, and no other)
        let wheel = found.and_then(|f| f.1).is_some_and(|n| n.role == Role::Wheel) && self.by_wheel() != "replay.how_wheel_numbers";
        let found = match self.very_numbers(ui).filter(|_| !wheel) {
            Some((v, row)) => {
                let v: Vec<&Node> = v.into_iter().map_while(|n| n.filter(|n| plan::seen(n))).collect();
                self.single = row;
                self.more = v.iter().skip(1).map(|n| n.visible).collect();
                v.first().map(|n| (n.visible, Some(*n)))
            }
            None => found,
        };
        // (a row that is clicked has buttons in it: the part that is none)
        let found = match (&m.act, found) {
            (Act::Choose(_), Some((r, Some(n)))) => Some((plan::clear(ui.tree(), n, r), Some(n))),
            (_, f) => f,
        };
        self.role = found.and_then(|f| f.1).map(|n| n.role);
        if let Some(n) = found.and_then(|f| f.1) {
            self.control = Some((self.m, n.role, plan::number_beside(ui.tree(), n).is_some()))
        }
        self.at_addr = found.and_then(|f| f.1).map(|n| n.addr.clone()).unwrap_or_default();
        self.under = found.map(|(r, n)| plan::under(ui.tree(), r, n)).unwrap_or_default();
        // (an item of a menu that is closed again is still called by its name)
        let item = matches!(m.act, Act::Item(_)) && !self.name.is_empty() && found.and_then(|f| f.1).is_some_and(|n| n.role != Role::MenuItem);
        if let Some(n) = found.and_then(|f| f.1).filter(|_| !item) {
            (self.name, self.runs) = (n.label.clone(), n.command.clone())
        }
        let found = found.map(|f| f.0);
        self.still = if found.is_some() && found == self.aim { self.still + 1 } else { 0 };
        self.aim = found;
        self.placed = match m.to.first() {
            Some(plan::To::Time(_) | plan::To::Source(_) | plan::To::OnTrack(..) | plan::To::Spot(_)) => found.is_some(),
            t => found.is_some() && t.is_some_and(|t| plan::find(ui.tree(), t, m.scene.panel).is_some()),
        };
        self.placed
    }
    /// Of a value of several numbers: those that are set now, where they stand (None: it is not there), and whether they stand in one row. None: it is one number, or has none.
    fn very_numbers<'a>(&self, ui: &'a Ui) -> Option<(Vec<Option<&'a Node>>, bool)> {
        let (m, i, c) = (self.now()?, self.inner.as_ref()?, self.change()?);
        let (Act::Set(_), changes::What::Value(id)) = (&m.act, &c.what) else { return None };
        let (before, after) = m.goal()?;
        let q = after.active().map(|q| &**q);
        let addr = c.addr(q);
        // (of several that are chosen the inspector has the numbers of one)
        let lead = i.s.sel.lead.clone().filter(|_| i.s.sel.len() > 1 && i.s.sel.contains(&c.obj));
        let shown = lead.map_or(addr.clone(), |obj| changes::Change { obj, ..c.clone() }.addr(q));
        let nodes = |all: usize| {
            let of = |a: &str| plan::numbers(ui.tree(), a.split('[').next().unwrap_or(a), all, m.scene.panel);
            let own = of(&addr);
            if shown != addr && own.iter().all(Option::is_none) { of(&shown) } else { own }
        };
        if let (_, Some(k)) = changes::part_of(id) {
            return Some((vec![nodes(4)[k]], false));
        }
        let (p, _) = i.s.param(&addr)?;
        let d = p.desc_of(id)?;
        let all = d.kind.comps();
        if all < 2 || !d.kind.numeric() {
            return None;
        }
        let l = nodes(all);
        if l.iter().all(Option::is_none) {
            return None;
        }
        let of = |p: &pn_model::Project| changes::value(p, &c, i.s.f.t);
        let (a, b) = (of(&before)?, of(&after)?);
        let now = if self.phase == Phase::Wait { of(&i.s.app.engine.doc.snapshot())? } else { a };
        let same = |x: f32, y: f32, by: f32| (x - y).abs() <= (by * 0.08).max(y.abs() * 1e-3).max(1e-5);
        let asked: Vec<usize> = (0..all).filter(|k| !same(a[*k], b[*k], 0.0)).collect();
        // one row for all of them: they are the same
        let one = |v: &[f32; 4]| v[..all].iter().all(|x| same(*x, v[0], 0.0));
        if l[1..].iter().all(Option::is_none) && one(&a) && one(&b) {
            return Some((vec![l[0]], false));
        }
        // (what is right already is not lit any more; then what was changed besides)
        let left: Vec<usize> = asked.iter().copied().filter(|k| !same(now[*k], b[*k], (b[*k] - a[*k]).abs())).collect();
        let wrong: Vec<usize> = (0..all).filter(|k| !same(now[*k], b[*k], 0.0)).collect();
        let mut set = [left, wrong, asked].into_iter().find(|v| !v.is_empty())?;
        // (two that keep their proportion are set by either)
        if d.ratio && !m.scene.unlocked {
            set.truncate(1)
        }
        Some((set.into_iter().map(|k| l[k]).collect(), l.iter().flatten().all(|n| !n.addr.ends_with(']'))))
    }
    /// What has to come into sight before it is pressed: it is out of sight in something that scrolls, or only its edge is seen.
    fn veiled(&self, ui: &Ui, m: &Move) -> Option<Id> {
        if !matches!(m.act, Act::Choose(_) | Act::Set(_) | Act::Develop(_) | Act::Key(_) | Act::Type(..) | Act::Invert(_) | Act::Pick { .. } | Act::At(_) | Act::Open(_) | Act::Tab(_) | Act::PhotoTab(_) | Act::Look(_) | Act::Take(..)) {
            return None;
        }
        if let Some((v, _)) = self.very_numbers(ui) {
            return v.into_iter().flatten().find(|n| plan::peeps(n)).map(|n| n.id);
        }
        m.to.first().and_then(|t| plan::veiled(ui.tree(), t, m.scene.panel)).map(|n| n.id).filter(|id| !id.is_none())
    }
    /// What is pressed now was found where it was looked for first.
    pub fn placed(&self) -> bool {
        self.placed
    }
    /// Other steps in the place of these (the guard of the lessons plays every line of their table).
    pub fn retell(&mut self, steps: Vec<Step>) {
        self.other = Some(steps)
    }
    /// They were told.
    pub fn retold(&self) -> bool {
        self.other.is_none()
    }
    /// A moment on the ruler of the timeline.
    fn moment_at(&self, ui: &Ui, t: Time) -> Option<Rect> {
        let r = plan::find(ui.tree(), &plan::To::Path("timeline/ruler".into()), Some(layout::PanelId::Timeline))?.visible;
        let v = &self.inner.as_ref()?.s.tl;
        let x = r.x + ((t - v.origin).secs() * v.scale) as f32;
        (r.x - 1.0..=r.r()).contains(&x).then(|| pn_base::rect(x - 9.0, r.y, 18.0, r.h))
    }
    /// Where a moment is on the timeline.
    fn time_x(&self, ui: &Ui, t: Time) -> Option<f32> {
        let r = plan::find(ui.tree(), &plan::To::Path("timeline/ruler".into()), Some(layout::PanelId::Timeline))?.visible;
        let v = &self.inner.as_ref()?.s.tl;
        Some((r.x + ((t - v.origin).secs() * v.scale) as f32).clamp(r.x, r.r()))
    }
    /// A stretch of time on the timeline, over all of its tracks.
    fn span(&self, ui: &Ui, a: Time, b: Time) -> Option<Rect> {
        let q = i_seq(self)?;
        let (l, r) = (self.time_x(ui, a)?, self.time_x(ui, b)?);
        let lanes: Vec<Rect> = q.tracks().filter(|t| !t.clips.is_empty()).filter_map(|t| self.lane(ui, &q, t.id)).collect();
        let (top, low) = (lanes.iter().map(|r| r.y).fold(f32::MAX, f32::min), lanes.iter().map(|r| r.b()).fold(0.0, f32::max));
        (!lanes.is_empty() && r > l).then(|| pn_base::rect(l, top, (r - l).max(6.0), low - top))
    }
    /// Where the clips of a track lie: as wide as the ruler, as high as its header.
    fn lane(&self, ui: &Ui, q: &pn_model::Sequence, t: pn_base::Id) -> Option<Rect> {
        let l = crate::objects::track_label(q, t)?;
        let at = |end: &str| ui.tree().nodes.iter().find(|n| n.path.ends_with(&format!("/timeline/{l}/{end}"))).map(|n| n.rect);
        let (h, e) = (at("header")?, at("height")?);
        let r = plan::find(ui.tree(), &plan::To::Path("timeline/ruler".into()), Some(layout::PanelId::Timeline))?.visible;
        // (the name stands a little below its upper edge)
        let (top, low) = ((h.y - 4.0).max(r.b()), e.b());
        (low - top >= 8.0).then(|| pn_base::rect(r.x, top, r.w, low - top))
    }
    /// A moment of the source, on the bar below the viewer.
    fn source_at(&self, ui: &Ui, t: Time) -> Option<Rect> {
        let r = plan::find(ui.tree(), &plan::To::Path("scrub.source".into()), Some(layout::PanelId::Viewer))?.visible;
        let all = self.inner.as_ref()?.s.app.engine.source.sequence()?.duration().secs().max(1e-6);
        let x = r.x + 10.0 + (r.w - 20.0) * (t.secs() / all) as f32;
        // (its upper part: below there are in and out)
        (r.x..=r.r()).contains(&x).then(|| pn_base::rect(x - 9.0, r.y, 18.0, (r.h * 0.5).min(6.0)))
    }
    /// A place on a track: below the names of its clips.
    fn on_track(&self, ui: &Ui, t: Time, track: pn_base::Id) -> Option<Rect> {
        let l = self.lane(ui, &*i_seq(self)?, track)?;
        let x = self.time_x(ui, t)?;
        Some(pn_base::rect(x - 12.0, l.y + 16.0, 24.0, (l.h - 18.0).max(8.0)))
    }
    /// The other things that are clicked as well, the other numbers that are set.
    pub fn others(&self, ui: &Ui) -> Vec<Rect> {
        let v = match self.now().map(|m| &m.act) {
            Some(Act::Also(v)) => v,
            Some(Act::Set(_)) => return self.more.clone(),
            _ => return vec![],
        };
        let q = i_seq(self);
        let one = |o: &crate::Obj| match o {
            crate::Obj::Transition(i, e) => {
                let (t, _, c) = q.as_ref()?.find(*i)?;
                self.on_track(ui, if *e == crate::objects::Edge::Head { c.start } else { c.end() }, t.id)
            }
            o => plan::find(ui.tree(), &plan::To::Addr(changes::object(q.as_deref(), o)), Some(layout::PanelId::Timeline)).map(|n| self.in_part(ui, plan::spot(n))).filter(|r| r.h >= 10.0 && r.w >= 4.0),
        };
        v.iter().filter_map(one).collect()
    }
    /// What is seen of a clip on the timeline: tracks end at the ruler, at the divider and at the lower edge of the panel.
    fn in_part(&self, ui: &Ui, r: Rect) -> Rect {
        let at = |end: &str| ui.tree().nodes.iter().find(|n| n.path.ends_with(end)).map(|n| n.rect);
        let (Some(top), Some(mid)) = (at("/timeline/ruler"), at("/timeline/divider")) else { return r };
        let low = self.inner.as_ref().and_then(|i| i.s.win.rect_of(layout::PanelId::Timeline)).map_or(f32::MAX, |p| p.b() - dim::OVERVIEW);
        let (a, b) = if r.y < mid.y { (top.b(), mid.y) } else { (mid.b(), low) };
        // (what is elsewhere, a cell among the shots, is as it is)
        if r.x < top.x - 1.0 || r.y < top.y { r } else { pn_base::rect(r.x, r.y.max(a), r.w, (r.b().min(b) - r.y.max(a)).max(0.0)) }
    }
    /// Where the frame is on the screen. (Of an album the viewer shows the photo, and not all of the frame that it lies in.)
    fn frame_of(&self) -> Option<Rect> {
        let (r, i) = (self.picture?, self.inner.as_ref()?);
        let q = i.s.seq()?;
        let Some(c) = i.s.target_clip().filter(|_| q.album) else { return Some(r) };
        let m = i.s.f.p.media.get(&c.media)?;
        let seen = if crate::photo_crop::cropping(&i.s).is_some() { crate::photo_crop::whole(&c) } else { (*c).clone() };
        let [x, y, w, h] = pn_commands::tools::photo_part(q, &seen, m).map(|v| v as f32);
        let (fw, fh) = (r.w / w.max(1e-3), r.h / h.max(1e-3));
        Some(pn_base::rect(r.x - x * fw, r.y - y * fh, fw, fh))
    }
    /// A place of the picture on the screen. (Of a photo its places are those of the photo, however it lies in the frame.)
    pub(crate) fn in_picture(&self, p: [f32; 2]) -> Option<Vec2> {
        let (r, i) = (self.frame_of()?, self.inner.as_ref()?);
        let q = i.s.seq()?;
        let p = match i.s.target_clip().filter(|_| q.album) {
            Some(c) => {
                let m = i.s.f.p.media.get(&c.media)?;
                let x = pn_commands::tools::photo_parts::to_photo(q, &c, m).inverse().0;
                let v: Vec<f64> = (0..3).map(|k| x[3 * k] * p[0] as f64 + x[3 * k + 1] * p[1] as f64 + x[3 * k + 2]).collect();
                [(v[0] / v[2]) as f32, (v[1] / v[2]) as f32]
            }
            None => p,
        };
        let at = vec2(r.x + p[0] * r.w, r.y + p[1] * r.h);
        (p.iter().all(|x| x.is_finite() && (-0.02..=1.02).contains(x))).then_some(at)
    }
    /// What is dragged on the tracks now: what of it, and where to.
    fn dragged(&self) -> Option<hand::Ask> {
        let m = self.now()?;
        if let Act::Drop(what, k, insert) = &m.act {
            let q = m.states.as_ref()?.1.active()?;
            let (t, _, y) = q.find(*k)?;
            return Some(hand::Ask { clip: *k, how: How::Drop { what: what.clone(), insert: *insert }, start: y.start, end: y.end(), src_in: y.src_in, kind: t.kind, row: q.list(t.kind).iter().position(|x| x.id == t.id)? });
        }
        let (Act::Carry(k) | Act::Insert(k) | Act::Edge(k) | Act::Ripple(k) | Act::Roll(k) | Act::Slip(k) | Act::Slide(k)) = &m.act else { return None };
        let (before, after) = m.states.as_ref()?;
        let q = after.active()?;
        let (x, (t, _, y)) = (before.active()?.clip(*k)?, q.find(*k)?);
        let how = match &m.act {
            Act::Carry(_) | Act::Insert(_) => How::Move { insert: matches!(m.act, Act::Insert(_)) },
            Act::Roll(_) => How::Roll { head: y.start != x.start },
            Act::Slip(_) => How::Slip,
            Act::Slide(_) => How::Slide,
            act => How::Edge { head: lesson::by_head(x, y), ripple: matches!(act, Act::Ripple(_)) },
        };
        Some(hand::Ask { clip: *k, how, start: y.start, end: y.end(), src_in: y.src_in, kind: t.kind, row: q.list(t.kind).iter().position(|x| x.id == t.id)? })
    }
    /// **Nobody is told to drag what would not come right**: it was done from where the arrow begins to where it ends, as a hand does it, on these tracks as they are on the screen now.
    /// None: not yet.
    fn comes_right(&mut self, ui: &mut Ui) -> Option<bool> {
        if self.dragged().is_none() {
            return Some(true);
        }
        let (before, want) = self.states()?;
        let i = self.inner.as_mut()?;
        let t = i.s.f.t;
        let hand = &mut i.panels.timeline.hand;
        if hand.came.is_none() {
            hand.attempt(Box::new(move |p| follow::judge(&before, &want, p, t) == follow::Verdict::Right || lesson::alike(p, &want)));
            ui.relayout()
        }
        // (tracks that are not there to be dragged on)
        hand.came.or((self.t > LOOK.1 + 0.5).then_some(false))
    }
    /// It is shown, and not taught: with it all that was to come of this step.
    fn only_shown(&mut self) {
        let Some(m) = self.moves.get(self.m) else { return };
        let end = self.moves[self.m..].iter().take_while(|x| x.step == m.step).count() + self.m;
        let after = self.moves[end - 1].states.as_ref().map(|s| s.1.clone());
        self.moves.drain(self.m + 1..end);
        let m = &mut self.moves[self.m];
        (m.act, m.told, m.or, m.leads, m.last) = (Act::Whole, true, None, false, true);
        if let (Some(s), Some(a)) = (&mut m.states, after) {
            s.1 = a
        }
        (self.card, self.aim, self.grip) = (None, None, None)
    }
    /// The page opens, the panel scrolls, what is meant is chosen; then what the pointer goes to is looked for on the screen.
    fn make_ready(&mut self, ui: &mut Ui) {
        let Some(m) = self.now().cloned() else { return };
        if !self.set {
            self.set = true;
            if let Some((before, _)) = &m.states {
                self.shows(before);
            }
            self.arrange(ui, &m);
            if self.pointer.x < 0.0 {
                self.pointer = vec2(ui.size().x * 0.5, ui.size().y * 0.6);
            }
            ui.relayout();
            return;
        }
        if m.to.is_empty() {
            if self.t >= 0.2 {
                self.to(Phase::Stand)
            }
            return;
        }
        let ask = self.dragged();
        let from = self.aim.map(|r| r.center());
        if let Some(i) = &mut self.inner {
            i.panels.timeline.hand.show(ask);
            i.panels.timeline.hand.from = from
        }
        // (what is dragged, and where it goes to)
        let way = self.dragged().is_none() || self.inner.as_ref().is_some_and(|i| i.panels.timeline.hand.shown.is_some());
        let best = self.seek(ui) && way;
        // (what is out of sight in its list, or only peeps out of it)
        let veiled = self.veiled(ui, &m);
        match (veiled, m.to.first()) {
            (Some(id), _) => ui.bring(id),
            // (a row that is not built while it is out of sight)
            (None, Some(plan::To::Path(p))) if !best => {
                if let Some((list, row)) = plan::row_in(p) {
                    ui.bring_row(list, row)
                }
            }
            _ => {}
        }
        let best = best && veiled.is_none();
        // (a shot or a photo that is out of sight among the others)
        if let (false, Act::Choose(crate::Obj::Clip(c)), Page::Color | Page::Photo, Some(i)) = (best, &m.act, m.scene.page, &mut self.inner) {
            i.panels.shots.sought = Some(*c);
            ui.relayout()
        }
        if !best && self.scrolled < 6 && self.t > 0.12 * (self.scrolled + 1) as f32 {
            self.scrolled += 1;
            if self.scroll_to(ui, &m) {
                return;
            }
        }
        // the first choice of it may lie in another tab
        if !best && m.scene.menu.is_none() && self.t > 0.12 * (self.tried + 1) as f32 && self.try_another(ui, &m) {
            return;
        }
        let ready = self.still >= 2 && self.t >= if m.leads { LOOK.0 * 0.5 } else { LOOK.0 } && (best || self.t >= LOOK.1);
        if ready || self.t >= LOOK.1 {
            // (a control that is not there)
            let there = !matches!(m.act, Act::Set(_) | Act::Develop(_) | Act::Key(_) | Act::Crop(..) | Act::Open(_) | Act::At(_) | Act::Invert(_) | Act::Pick { .. }) || self.placed && self.role != Some(Role::Link);
            // (others that are to be clicked as well, and are not all to be seen)
            let there = there && !matches!(&m.act, Act::Also(v) if self.others(ui).len() < v.len());
            match if there { self.comes_right(ui) } else { Some(false) } {
                Some(true) => {}
                Some(false) => {
                    self.only_shown();
                    return self.to(Phase::Stand);
                }
                None => return,
            }
            let step = self.step().cloned();
            let to_do = step.is_some_and(|s| s.more == 0 && s.states.is_ok() && matches!(s.fate, Fate::Done | Fate::Undone));
            if self.follow && to_do && !m.told && !matches!(m.act, Act::Others(_)) {
                follow::begin(self);
                return self.to(Phase::Wait);
            }
            match self.aim {
                Some(_) => {
                    self.start = self.pointer;
                    self.take_hold(ui);
                    self.to(Phase::Go)
                }
                None => self.to(Phase::Stand),
            }
        }
    }
    fn arrange(&mut self, ui: &mut Ui, m: &Move) {
        let Some(i) = self.inner.as_mut() else { return };
        // (what somebody has opened who does it themselves stays open)
        if !self.follow {
            ui.close_popups();
        }
        // a step that cannot be shown leaves everything as it is
        if m.states.is_none() {
            return;
        }
        let c = &m.scene;
        i.s.begin_frame();
        if i.s.page != c.page {
            verbs::view::go_page(&mut i.s, ui, c.page);
        }
        i.s.win.max = None;
        if let Some(p) = c.panel {
            layout::show(ui, c.page, p);
        }
        crate::host::select(&mut i.s, c.select.clone());
        stands(&mut i.s, c);
        if let Some(t) = c.browser {
            ui.post(crate::browser::ShowTab(t))
        }
        if let Act::Choose(crate::Obj::Media(x)) = &m.act {
            ui.post(crate::browser::pool::Show(*x))
        }
        if let Act::Take(tab, key) = &m.act {
            ui.post(crate::browser::Find(tab, crate::browser::apply::preset_title(key)))
        }
        if let (Act::Drop(crate::Obj::Preset(x), ..), Some(tab)) = (&m.act, c.browser) {
            ui.post(crate::browser::Find(tab, crate::browser::apply::preset_title(x)))
        }
        // (it would put the source away)
        let source = matches!(c.select.last(), Some(crate::Obj::Media(_)));
        if let Some(t) = c.at.filter(|_| !source) {
            let here = |t: Time, at: Time| c.select.iter().filter_map(|o| i.s.extent(o)).any(|(a, b)| a <= at && at < b && t != a);
            // (where it was said to be put it is)
            let said = self.moves[..self.m].iter().rev().take_while(|x| x.step == m.step).any(|x| x.act == Act::Playhead(t));
            if said || !here(t, i.s.f.t) {
                i.s.place_playhead(t, false);
            }
        }
        i.panels.inspector.set_tabs(c.tabs);
        i.panels.inspector.sides_apart(c.sides);
        if c.page == Page::Photo {
            crate::photo_desk::show_tab(ui, c.photo);
            crate::photo_colour::show_colour(ui, &mut i.s, c.colour);
            crate::photo_colour::show_wheel(ui, c.wheel);
            if let Some(k) = i.s.target_clip().filter(|_| c.crop) {
                crate::photo_crop::open(ui, &mut i.s, &k)
            }
        }
        ui.persist.set_bool("param/ratio", !c.unlocked);
        if matches!(c.page, Page::Edit | Page::Audio)
            && let Some((a, b, part)) = seen_at(m)
        {
            let end = i.s.seq().map_or(0.0, |q| q.duration().secs());
            in_sight(&mut i.s.tl, a, b, part, end)
        }
        // (a divider that made room for tracks is where it was)
        match self.split {
            Some(f) => ui.persist.set_f32("timeline/split", f),
            None => ui.persist.remove("timeline/split"),
        }
        if matches!(c.page, Page::Edit | Page::Audio) {
            i.panels.timeline.hand.bring(tracks_at(m))
        }
        self.scrolled = 0;
        match &m.act {
            Act::Set(x) => row(i, ui, c.page, x),
            Act::Key(x) | Act::Type(_, _, Some(x)) => row(i, ui, c.page, x),
            // (nothing hides an effect)
            Act::Choose(crate::Obj::Fx(..)) => {
                ui.persist.set("inspector/tab", "all");
                ui.persist.set("inspector/tab.audio", "all");
                i.panels.inspector.show_row()
            }
            // (what is dragged is in sight, with where it goes)
            Act::Range(_) | Act::Drop(..) | Act::Also(_) => {}
            _ => {}
        }
    }
    /// Something of the timeline that is out of sight: it goes there (it may have gone after its playhead meanwhile), and a track that is out of sight is scrolled to.
    fn scroll_to(&mut self, ui: &mut Ui, m: &Move) -> bool {
        if let (Some((a, b, part)), Some(i)) = (seen_at(m), self.inner.as_mut())
            && matches!(m.scene.page, Page::Edit | Page::Audio)
        {
            let was = (i.s.tl.origin, i.s.tl.scale);
            let end = i.s.seq().map_or(0.0, |q| q.duration().secs());
            in_sight(&mut i.s.tl, a, b, part, end);
            if was != (i.s.tl.origin, i.s.tl.scale) {
                ui.relayout();
                return true;
            }
        }
        // (and to its track, once more)
        let rows = tracks_at(m);
        if let Some(i) = self.inner.as_mut().filter(|_| self.scrolled == 1 && !rows.is_empty() && matches!(m.scene.page, Page::Edit | Page::Audio)) {
            i.panels.timeline.hand.bring(rows);
            ui.relayout();
            return true;
        }
        false
    }
    /// It is not where it was looked for: the next tab of the desk.
    fn try_another(&mut self, ui: &mut Ui, m: &Move) -> bool {
        let Some(i) = self.inner.as_mut().filter(|_| m.scene.page == Page::Color && matches!(m.act, Act::Set(_))) else { return false };
        if self.tried >= crate::desk::TRIES {
            return false;
        }
        i.panels.inspector.try_tab(self.tried);
        self.tried += 1;
        ui.relayout();
        true
    }
    /// Where on the control the hand begins.
    pub(crate) fn take_hold(&mut self, ui: &Ui) {
        if let Some(p) = self.pulled(ui).and_then(|p| p.way.first().copied()) {
            self.grip = Some(p);
            return;
        }
        if let Some([from, _]) = self.thumbs() {
            self.grip = Some(from);
            return;
        }
        let c = self.change();
        let now = c.as_ref().zip(self.inner.as_ref()).and_then(|(c, i)| changes::value(&i.s.app.engine.doc.snapshot(), c, i.s.f.t));
        self.grip = c.zip(now).and_then(|(c, v)| self.held(&c, v));
    }
    /// The value that is set now.
    pub(crate) fn change(&self) -> Option<changes::Change> {
        match &self.now()?.act {
            Act::Set(c) | Act::Drag(c) => Some(c.clone()),
            _ => None,
        }
    }
    /// The number runs, or what was moved goes to its place.
    fn run_values(&mut self, ui: &mut Ui, still: bool) {
        // the hand goes its way
        if matches!(self.now().map(|m| &m.act), Some(Act::Carry(_) | Act::Edge(_) | Act::Ripple(_) | Act::Roll(_) | Act::Slip(_) | Act::Slide(_) | Act::Insert(_) | Act::Drop(..) | Act::Stroke(_) | Act::Draw(_) | Act::Crop(..))) {
            let k = if still { 1.0 } else { (self.t / RUN).min(1.0) };
            if let Some(p) = self.pulled(ui).map(|p| along(&p.way, k * k * (3.0 - 2.0 * k))) {
                self.pointer = p
            }
            if k >= 1.0 {
                self.finish(ui)
            }
            return;
        }
        // (the hand goes to where the thumb will be)
        if let Some(way) = self.thumbs().filter(|_| !still && self.t < RUN) {
            let k = self.t / RUN;
            self.pointer = along(&way, k * k * (3.0 - 2.0 * k));
            return;
        }
        let (Some(c), Some((_, after))) = (self.change(), self.now().and_then(Move::goal)) else { return self.finish(ui) };
        let Some(i) = self.inner.as_mut() else { return };
        let q = i.s.seq().cloned();
        let t = i.s.f.t;
        let addr = c.addr(q.as_deref());
        if self.run_of.is_none() {
            let now = changes::value(&i.s.app.engine.doc.snapshot(), &c, t);
            match now.zip(changes::value(&after, &c, t)).filter(|(a, b)| a != b) {
                Some(x) => self.run_of = Some(x),
                None => return self.finish(ui),
            }
        }
        let Some((a, b)) = self.run_of else { return };
        // (from silence, which is no number, there is no way to one)
        let k = if still || a.iter().chain(&b).any(|x| !x.is_finite()) { 1.0 } else { (self.t / RUN).min(1.0) };
        let e = 1.0 - (1.0 - k).powi(3);
        let v = if k >= 1.0 { b } else { std::array::from_fn(|n| a[n] + (b[n] - a[n]) * e) };
        let phase = match (self.begun, k >= 1.0) {
            (false, true) => EditPhase::Once,
            (false, false) => EditPhase::Begin,
            (true, false) => EditPhase::Change,
            (true, true) => EditPhase::End,
        };
        self.begun = !phase.finishes();
        if let changes::What::Value(id) = &c.what
            && let Some((mut p, _)) = i.s.param(&addr)
        {
            let (id, part) = changes::part_of(id);
            let whole = changes::value(&i.s.app.engine.doc.snapshot(), &changes::Change { what: changes::What::Value(id.into()), ..c.clone() }, t);
            let v = match (part, whole) {
                (Some(k), Some(w)) => std::array::from_fn(|n| if n == k { v[0] } else { w[n] }),
                _ => v,
            };
            p.edit_stored(id, v, phase);
            p.apply(ui, &mut i.s);
        }
        if matches!(self.now().map(|m| &m.act), Some(Act::Drag(_))) {
            self.seek(ui);
        }
        // the hand goes with it
        let side = if b.iter().sum::<f32>() >= a.iter().sum::<f32>() { 1.0 } else { -1.0 };
        self.pointer = match (self.grip, self.held(&c, v)) {
            (Some(_), Some(p)) => p,
            // (a number is pulled sideways, a knob upwards)
            _ if self.role == Some(Role::Knob) => self.target() - vec2(0.0, side * 22.0 * e),
            _ => self.target() + vec2(side * 24.0 * e, 0.0),
        };
        if k >= 1.0 {
            (self.run_of, self.begun) = (None, false);
            self.finish(ui)
        }
    }
    /// The copy is what the agent left, to the last bit.
    pub(crate) fn finish(&mut self, ui: &mut Ui) {
        let from: HashMap<String, Rect> = ui.tree().nodes.iter().filter(|n| !n.addr.is_empty() && !n.addr.contains('.') && !n.visible.is_empty() && n.win == WindowId::MAIN).map(|n| (n.path.clone(), plan::spot(n))).collect();
        if let Some((_, after)) = self.states() {
            self.shows(&after);
        }
        if !self.follow {
            ui.close_popups()
        }
        let outside = self.step().is_none_or(|s| s.fate == Fate::Outside || s.states.is_err());
        self.flight = (!outside && self.plan().is_some_and(|p| !p.changes.is_empty())).then_some(Flight { from, k: 0.0 });
        self.to(Phase::Rest);
        ui.relayout();
    }
    /// What the line says now: made once for each step.
    fn say(&mut self, ui: &Ui) {
        if self.words.as_ref().is_none_or(|w| w.0 != self.at)
            && let (Some(s), Some(p)) = (self.steps.get(self.at), self.plans.get(self.at))
        {
            self.words = Some((self.at, plan::words(ui, s, p)))
        }
        // where it is said to be is where the pointer goes
        if let Some((_, w)) = self.words.as_mut().filter(|w| w.0 == self.at && !w.1.place.is_empty() && !self.under.is_empty()) {
            if w.place.first() != self.under.first() {
                w.page_key = None
            }
            w.place.clone_from(&self.under)
        }
        let of = (self.m, format!("{}/{}/{}/{:?}", self.name, self.runs, ui.item_in(), self.control.filter(|h| h.0 == self.m)));
        if self.card_of != of || self.card.is_none() {
            self.card = Some(self.order(ui));
            self.card_of = of
        }
    }
    /// The numbers of what is set now: which, before, after.
    fn from_to(&self) -> Vec<(String, String, String)> {
        self.change().zip(self.now().and_then(Move::goal)).map(|(c, (a, b))| self.numbers(&c, &a, &b, true)).unwrap_or_default()
    }
    /// `each`: numbers that get the same are told each by itself, where each is typed.
    fn numbers(&self, c: &changes::Change, before: &ProjectRef, after: &ProjectRef, each: bool) -> Vec<(String, String, String)> {
        let of = || {
            let i = self.inner.as_ref()?;
            let q = after.active()?;
            let changes::What::Value(id) = &c.what else { return None };
            let (p, n) = i.s.param(&c.addr(Some(q)))?;
            let (id, part) = changes::part_of(id);
            let d = p.desc_of(id)?;
            let d = if part.is_some() { ParamDesc { kind: ParamKind::Float, ..d } } else { d };
            let f = p.factor(n);
            let shown = |s: &pn_model::Project| changes::value(s, c, i.s.f.t).map(|v| v.map(|x| f.show(x)));
            let one = d.ratio && !self.now().is_some_and(|m| m.scene.unlocked) || id == "softness";
            Some(if each && !one { differing_each(&d, shown(before)?, shown(after)?) } else { differing(&d, shown(before)?, shown(after)?) })
        };
        of().unwrap_or_default()
    }
    /// What a step came to, in one line: everything that changed the picture or the sound.
    pub(crate) fn told(&self, ui: &Ui, i: usize) -> String {
        let (Some(s), Some(p)) = (self.steps.get(i), self.plans.get(i)) else { return String::new() };
        let w = plan::words(ui, s, p);
        let Some((before, after)) = s.states.as_ref().ok().filter(|_| s.more == 0 && s.fate != Fate::Failed) else { return w.what };
        let q = after.active().cloned();
        let title = |c: &changes::Change| crate::params::title_of(&c.addr(q.as_deref()), q.as_deref());
        let grade = |k: &pn_base::Id| q.as_ref().and_then(|q| q.clip(*k)).and_then(|c| c.grade.clone());
        let made = p.changes.iter().filter(|c| c.what == changes::What::Added).find_map(|c| match &c.obj {
            crate::Obj::Window(k, n, w) => grade(k).and_then(|g| g.node(*n).and_then(|n| n.windows.iter().find(|x| x.id == *w)).map(|w| (c.obj.clone(), w.clone()))),
            _ => None,
        });
        let mut parts: Vec<String> = vec![];
        if let Some((o, x)) = &made {
            let k = crate::desk::windows::kind_name(x.kind);
            parts.push(if x.name.is_empty() { trf("replay.sum_mask", &[("name", k)]) } else { trf("replay.sum_mask_of", &[("name", k), ("what", &x.name)]) });
            // (where it lies is seen)
            for id in x.params.iter().map(|v| v.id.to_string()).filter(|id| !x.params.is_default(id) && !matches!(id.as_str(), "center" | "size" | "rotation")) {
                let c = changes::Change { obj: o.clone(), table: crate::params::Table::Main, what: changes::What::Value(id), sound: false };
                if let Some(v) = self.value_of(&c, after) {
                    parts.push(format!("{} {v}", title(&c)))
                }
            }
        }
        let values: Vec<&changes::Change> = p.changes.iter().filter(|c| matches!(c.what, changes::What::Value(_))).collect();
        for c in values.iter().take(6) {
            let l: Vec<String> = self.numbers(c, before, after, false).iter().map(|(n, x, y)| format!("{n} {x} → {y}").trim_start().to_string()).collect();
            parts.push(format!("{} {}", title(c), l.join(" ")).trim_end().to_string())
        }
        if values.len() > 6 {
            parts.push(format!("+{}", values.len() - 6))
        }
        match (made.is_some(), values.is_empty()) {
            (false, true) => w.done.unwrap_or(w.what),
            (false, false) if !w.of.is_empty() => format!("{} · {}", parts.join(list_mark()), w.of),
            _ => parts.join(list_mark()),
        }
    }
    /// A wheel: its dot is for the colour, the dial below it for how bright that is; both at once are typed.
    fn by_wheel(&self) -> &'static str {
        let of = || {
            let (c, (a, b)) = (self.change()?, self.states()?);
            // (a zone of brightness has other numbers: how bright, how strong its colours are)
            if matches!(&c.what, changes::What::Value(id) if id.starts_with("hdr_")) {
                return Some("replay.how_wheel_numbers");
            }
            let t = self.inner.as_ref()?.s.f.t;
            let (x, y) = (changes::value(&a, &c, t)?, changes::value(&b, &c, t)?);
            let d: [f32; 4] = std::array::from_fn(|k| y[k] - x[k]);
            let (colour, light) = ((d[0] - d[1]).abs().max((d[1] - d[2]).abs()) > 1e-4, d[3].abs() > 1e-4);
            let all = d[..3].iter().all(|v| v.abs() < 1e-4);
            Some(match (colour, light) {
                (false, true) if all => "replay.how_dial",
                (true, false) if (d[0] + d[1] + d[2]).abs() < 0.1 * d[..3].iter().map(|v| v.abs()).sum::<f32>() => "replay.how_wheel",
                _ => "replay.how_wheel_numbers",
            })
        };
        of().unwrap_or("replay.how_wheel")
    }
    /// The number and the dial below a wheel.
    fn below_wheel(&self, ui: &Ui, n: &Node) -> Option<[Rect; 2]> {
        let own = n.path.strip_suffix("/puck")?;
        let at = |p: &str| ui.tree().nodes.iter().find(|x| x.path.strip_prefix(own).and_then(|e| e.strip_prefix('/')) == Some(p) && plan::seen(x)).map(|x| x.visible);
        Some([at("Y")?, at("dial")?])
    }
    /// Something that is on or off: which it becomes.
    fn switched(&self, c: &changes::Change) -> Option<bool> {
        let (i, after) = (self.inner.as_ref()?, self.states()?.1);
        let changes::What::Value(id) = &c.what else { return None };
        let (p, _) = i.s.param(&c.addr(after.active().map(|q| &**q)))?;
        let on = matches!(p.desc_of(id)?.kind, ParamKind::Bool);
        changes::value(&after, c, i.s.f.t).filter(|_| on).map(|v| v[0] > 0.5)
    }
    /// A colour is set now.
    fn is_colour(&self) -> bool {
        let of = || {
            let (c, i) = (self.change()?, self.inner.as_ref()?);
            let changes::What::Value(id) = &c.what else { return None };
            let (p, _) = i.s.param(&c.addr(i.s.seq().map(|q| &**q)))?;
            Some(p.desc_of(id)?.kind == ParamKind::Color)
        };
        of().unwrap_or(false)
    }
    /// The points of a curve that is drawn now; whether it is one of brightness, and whether it goes round (hues).
    fn curve_of(&self, c: &changes::Change) -> Option<(Vec<[f32; 2]>, bool, bool)> {
        let (pts, tone, round) = curve_in(&self.states()?.1, c)?;
        Some((self.seen.as_ref().filter(|s| tone && s.0 == self.m).map_or_else(|| pts.clone(), |s| from_black_to_white(&pts, &s.1)), tone, round))
    }
    /// The same in words: each point as where it is and where it goes, in hundredths.
    fn points_of(&self, c: &changes::Change) -> Vec<String> {
        let Some((mut l, tone, _)) = self.curve_of(c) else { return vec![] };
        // (first what leaves the line: a point that stays on it cannot be made before)
        l.sort_by_key(|p| (p[1] - if tone { p[0] } else { 0.5 }).abs() < 1e-4);
        l.into_iter().filter(|p| !tone || self.off_line(*p)).take(6).map(|p| format!("{:.0} → {:.0}", self.see(p[0]) * 100.0, self.see(p[1]) * 100.0)).collect()
    }
    /// A value as its control says it.
    fn value_of(&self, c: &changes::Change, p: &ProjectRef) -> Option<String> {
        let i = self.inner.as_ref()?;
        let changes::What::Value(id) = &c.what else { return None };
        let (x, n) = i.s.param(&c.addr(p.active().map(|q| &**q)))?;
        let (d, f) = (x.desc_of(id)?, x.factor(n));
        let v = changes::value(p, c, i.s.f.t)?.map(|x| f.show(x));
        let l = differing(&d, v.map(|x| x + 1.0), v);
        Some(l.iter().map(|(n, _, y)| format!("{n} {y}").trim_start().to_string()).collect::<Vec<_>>().join(" "))
    }
    /// What is to be done, as somebody says it who stands beside one.
    fn order(&self, ui: &Ui) -> Card {
        let mut c = Card::default();
        let (Some(m), Some(step)) = (self.now(), self.step()) else { return c };
        let p = m.states.as_ref().map(|s| s.1.clone());
        let q = p.as_ref().and_then(|p| p.active().cloned());
        let name = |o: &crate::Obj| p.as_ref().map(|p| o.name(p, q.as_deref())).unwrap_or_default();
        // (what is removed next is called as it is)
        let was = |o: &crate::Obj| m.states.as_ref().map(|s| o.name(&s.0, s.0.active().map(|q| &**q))).unwrap_or_default();
        let say = |key: &'static str, n: &str| trf(key, &[("name", n)]);
        let held = |key: &'static str, id: &str| trf(key, &[("key", &hands::key_of(ui, id).map_or(String::new(), |k| k.label()))]);
        c.order = match &m.act {
            Act::Page(p) => {
                c.key = ui.cmds.shortcut(&format!("page.{}", p.id()));
                say("replay.press", tr(PAGE_NAMES[*p as usize]).text)
            }
            Act::Choose(o @ crate::Obj::Clip(_)) if m.scene.page == Page::Photo => say("replay.photo", &name(o)),
            Act::Choose(o @ crate::Obj::Clip(_)) => say("replay.clip", &name(o)),
            Act::Choose(o @ crate::Obj::Track(_)) => say("replay.track", &name(o)),
            Act::Choose(o @ crate::Obj::Media(_)) => say("replay.media", &name(o)),
            Act::Choose(o @ crate::Obj::Transition(..)) => say("replay.transition", &was(o)),
            Act::Choose(o @ crate::Obj::Fx(..)) => say("replay.effect", &was(o)),
            Act::Also(v) => match v.as_slice() {
                [o] => say("replay.also", &was(o)),
                v if m.scene.page == Page::Photo => trf("replay.also_photos", &[("n", &v.len().to_string())]),
                [crate::Obj::Transition(..), ..] => trf("replay.also_transitions", &[("n", &v.len().to_string())]),
                v => trf("replay.also_n", &[("n", &v.len().to_string())]),
            },
            Act::Others(n) => trf("replay.same_way", &[("n", &n.to_string())]),
            Act::Browse(t) if self.placed => {
                let _ = t;
                say("replay.tab", &self.name)
            }
            Act::Browse(t) => say("replay.tab_more", crate::browser::tab_title(t)),
            Act::Take(_, key) => say("replay.look", &crate::browser::apply::preset_title(key)),
            Act::Source(t) => {
                let q = self.inner.as_ref().and_then(|i| i.s.app.engine.source.sequence());
                // (the frame that the viewer names there)
                trf("replay.source", &[("time", &q.map_or(String::new(), |q| q.rate.timecode(q.rate.to_frame(*t) + q.rate.to_frame_round(q.start_tc), q.drop_frame)))])
            }
            Act::Range(_) => held("replay.range", "range.pick"),
            Act::Roll(_) => tr("replay.roll").text.to_string(),
            Act::Slip(_) => held("replay.slip", "trim.slip"),
            Act::Slide(_) => held("replay.slide", "trim.slide"),
            Act::Insert(_) => tr("replay.insert").text.to_string(),
            Act::Drop(crate::Obj::Preset(x), ..) => say("replay.drop", &crate::browser::apply::preset_title(x)),
            Act::Drop(o, ..) => say("replay.drop", &name(o)),
            Act::Onto(_) => {
                let (name, k) = (ui.cmds.label("object.pasteOnto"), hands::key_of(ui, "object.pasteOnto"));
                k.map_or_else(|| say("replay.item", &name), |k| trf("replay.by_key", &[("name", &name), ("key", &k.label())]))
            }
            Act::Call(..) => String::new(),
            // (as the list of them calls it)
            Act::Choose(o @ crate::Obj::Window(..)) => say("replay.shape", &m.states.as_ref().and_then(|s| lesson::window_of(&s.0, o)).map_or_else(|| name(o), |w| if w.name.is_empty() { crate::desk::windows::kind_name(w.kind).to_string() } else { w.name.clone() })),
            Act::Choose(crate::Obj::Node(k, n)) if m.scene.page == Page::Photo && self.aim.is_some() && !self.placed => say("replay.tab_more", &self.inner.as_ref().and_then(|i| crate::photo_parts::chip_name(&i.s, *k, *n)).unwrap_or_default()),
            Act::Choose(_) if m.scene.page == Page::Photo => say("replay.press", &self.name),
            Act::Choose(o) => say("replay.node", &name(o)),
            Act::Tab(n) if self.aim.is_some() && !self.placed => say("replay.tab_more", crate::desk::tab_title(*n)),
            Act::Tab(_) | Act::PhotoTab(_) => say("replay.tab", &self.name),
            Act::Look(_) => say("replay.look", &self.name),
            Act::Key(x) => say("replay.keyframe", &crate::params::title_of(&x.addr(q.as_deref()), q.as_deref())),
            Act::Open(_) | Act::At(_) | Act::Invert(_) => say("replay.press", &self.name),
            Act::Item(id) => {
                c.key = hands::key_of(ui, id);
                let name = if crate::registry::CMDS.iter().any(|c| c.id == *id) { ui.cmds.label(id).to_string() } else { self.name.clone() };
                let way = ui.item_in();
                say("replay.item", &if way.is_empty() { name } else { format!("{way} › {name}") })
            }
            Act::Playhead(t) => {
                let q = i_seq(self);
                trf("replay.playhead", &[("time", &q.map_or(String::new(), |q| q.rate.timecode(q.rate.to_frame_round(*t + q.start_tc), q.drop_frame)))])
            }
            Act::Type(_, text, _) if text.chars().count() <= 40 && !text.contains('\n') => trf("replay.type", &[("text", text)]),
            // (longer ones, and lines, stand below it as they are)
            Act::Type(_, text, _) => {
                c.how = text.clone();
                tr("replay.type_this").text.to_string()
            }
            Act::Carry(_) => tr("replay.carry").text.to_string(),
            Act::Edge(_) | Act::Ripple(_) => tr("replay.edge").text.to_string(),
            Act::Spot(_) => tr("replay.spot").text.to_string(),
            Act::Stroke(_) => tr("replay.stroke").text.to_string(),
            Act::Draw(_) => tr("replay.draw").text.to_string(),
            Act::Outline(_) => tr("replay.outline").text.to_string(),
            // by its button; where there is none to be seen by its key, or in the menu
            Act::Press(Some(id)) => {
                let (name, key, menu) = (ui.cmds.label(id), hands::key_of(ui, id), hands::menu_of(id));
                match key {
                    _ if self.runs == *id => {
                        c.key = key;
                        say("replay.press", &name)
                    }
                    Some(k) => {
                        if !menu.is_empty() {
                            c.or = trf("replay.or_menu", &[("menu", &menu.join(" › "))])
                        }
                        trf("replay.by_key", &[("name", &name), ("key", &k.label())])
                    }
                    None if menu.is_empty() => say("replay.item", &name),
                    None => trf("replay.in_menu", &[("name", &name), ("menu", &menu.join(" › "))]),
                }
            }
            Act::Drag(x) => {
                let kind = match &x.obj {
                    crate::Obj::Window(k, n, w) => q.as_ref().and_then(|q| q.clip(*k)).and_then(|k| k.grade.as_ref()).and_then(|g| g.node(*n)).and_then(|n| n.windows.iter().find(|x| x.id == *w)).map(|w| w.kind),
                    _ => None,
                };
                let shape = tr(if kind == Some(pn_model::WindowType::Linear) { "replay.the_box" } else { "replay.the_circle" }).text;
                match self.side() {
                    Some(side) => side.says().to_string(),
                    None => say("replay.drag", shape),
                }
            }
            Act::Pick { name, item, .. } => trf("replay.set", &[("name", name), ("value", item)]),
            Act::Crop(side, _) => side.says().to_string(),
            Act::Develop(d) => {
                // (the photo has a saturation, and each of its colours has one)
                let of = crate::photo_colour::swatch(&d.key).map(|c| format!("{} · {}", tr(c), self.name));
                let title = of.as_deref().or(crate::photo_desk::title(&d.key)).unwrap_or(&self.name);
                let say_number = |x: f32| NumFmt { decimals: if (x - x.round()).abs() < 0.005 { 0 } else { 1 }, unit: "", signed: false }.number(x);
                match (d.switch(), d.runs) {
                    (Some(on), _) => say(if on { "replay.switch_on" } else { "replay.switch_off" }, title),
                    (None, Some((a, b))) => {
                        c.numbers = format!("{} → {}{}", say_number(a), say_number(b), d.unit());
                        trf("replay.set", &[("name", title), ("value", &format!("{}{}", say_number(b), d.unit()))])
                    }
                    _ => say("replay.press", &self.name),
                }
            }
            Act::Set(x) => {
                let l = self.from_to();
                let part = |n: &str, v: &str| format!("{n} {v}").trim_start().to_string();
                c.numbers = l.iter().map(|(n, a, b)| part(n, &format!("{a} → {b}"))).collect::<Vec<_>>().join(list_mark());
                // (a row of one side is called by that side)
                let side = matches!(&x.what, changes::What::Value(id) if changes::part_of(id).1.is_some()) && !self.name.is_empty();
                let title = if side { self.name.clone() } else { crate::params::title_of(&x.addr(q.as_deref()), q.as_deref()) };
                let curve = self.points_of(x);
                match l.is_empty() {
                    true if self.switched(x).is_some() => say(if self.switched(x) == Some(true) { "replay.switch_on" } else { "replay.switch_off" }, &title),
                    true if !curve.is_empty() => {
                        c.how = trf("replay.how_curve", &[("points", &curve.join(list_mark()))]);
                        say("replay.curve", &title)
                    }
                    true => say("replay.change", &title),
                    false => trf("replay.set", &[("name", &title), ("value", &l.iter().map(|(n, _, b)| part(n, b)).collect::<Vec<_>>().join(list_mark()))]),
                }
            }
            Act::Press(None) | Act::Whole => {
                let w = self.line().cloned().unwrap_or_default();
                c.told = m.to.is_empty() || w.note.is_some() || m.told;
                c.why = w.note.unwrap_or_default();
                if m.told && c.why.is_empty() {
                    c.why = tr("replay.only_result").text.into()
                }
                // (nobody is told a key that was not tried out)
                c.key = None;
                w.what
            }
        };
        let _ = step;
        c.rough = m.rough && !m.told;
        // (undone later, and the like)
        if let Some(n) = self.line().and_then(|w| w.note.clone()).filter(|_| m.last) {
            c.why = n
        }
        match m.act {
            Act::Edge(_) => c.how = tr("replay.how_edge").text.into(),
            Act::Ripple(_) => c.how = tr("replay.how_ripple").text.into(),
            Act::Roll(_) => c.how = tr("replay.how_roll").text.into(),
            Act::Draw(_) => c.how = tr("replay.how_draw").text.into(),
            Act::Crop(..) if m.last => c.how = tr("replay.how_crop").text.into(),
            // (onto a track that is made by it)
            Act::Carry(k) if let_new(m, k).is_some() => {
                let sound = let_new(m, k) == Some(pn_model::TrackKind::Audio);
                c.how = tr(if sound { "replay.how_new_track_low" } else { "replay.how_new_track" }).text.into()
            }
            Act::Carry(_) => c.how = tr("replay.how_carry").text.into(),
            Act::Insert(_) => c.how = tr("replay.how_insert").text.into(),
            Act::Drop(_, _, true) => c.how = tr("replay.how_insert").text.into(),
            Act::Drop(..) => c.how = tr("replay.how_drop").text.into(),
            // (a title is written in the picture, or in a field of several lines, in which Return makes a new one; a new subtitle in a field of one line)
            Act::Type(_, _, Some(changes::Change { table: crate::params::Table::Content, .. })) if !self.moves[..self.m].last().is_some_and(|x| x.act == Act::Press(Some("subtitle.add"))) => {
                let end = tr("replay.how_type").text.to_string();
                if c.how.is_empty() { c.how = end } else { c.or = end }
            }
            Act::Type(..) => c.or = tr("replay.how_type_line").text.into(),
            Act::Take(..) | Act::Choose(crate::Obj::Media(_)) => c.how = tr("replay.how_find").text.into(),
            Act::Onto(ref what) if what.is_empty() => c.how = tr("replay.how_onto").text.into(),
            Act::Onto(ref what) => c.how = trf("replay.how_onto_only", &[("what", &verbs::object::attribute_names(what).join(list_mark()))]),
            _ => {}
        }
        // by the keyboard
        if let Some((t, id)) = m.or
            && let (Some(q), Some(k)) = (i_seq(self), hands::key_of(ui, id))
        {
            c.or = trf("replay.or_key", &[("time", &q.rate.timecode(q.rate.to_frame_round(t + q.start_tc), q.drop_frame)), ("key", &k.label())])
        }
        // (what else the step changed)
        if let Some(p) = self.plan().filter(|_| m.last && matches!(m.act, Act::Set(_))) {
            let set = self.moves.iter().filter(|x| x.step == m.step && matches!(x.act, Act::Set(_) | Act::Drag(_))).count();
            // (of several that are chosen it is one value)
            let one = |x: &&changes::Change| m.scene.select.len() < 2 || Some(&x.obj) == m.scene.select.first();
            let more = p.changes.iter().filter(|x| matches!(x.what, changes::What::Value(_))).filter(one).count().saturating_sub(set);
            if more > 0 && c.why.is_empty() {
                c.why = trf("replay.and_more", &[("n", &more.to_string())])
            }
        }
        if matches!(m.act, Act::Set(_) | Act::Develop(_) | Act::Pick { .. }) && c.how.is_empty() {
            let (role, beside) = self.control.filter(|h| h.0 == self.m).map_or((None, false), |h| (Some(h.1), h.2));
            c.how = match role {
                Some(Role::Number) => tr("replay.how_number").text,
                Some(Role::Wheel) => tr(self.by_wheel()).text,
                Some(Role::Slider) => tr(if beside { "replay.how_slider_number" } else { "replay.how_slider" }).text,
                Some(Role::Fader) => tr(if beside { "replay.how_fader_number" } else { "replay.how_fader" }).text,
                Some(Role::Color) => tr("replay.how_colour").text,
                _ if self.is_colour() => tr("replay.how_colour").text,
                Some(Role::Dropdown) => tr("replay.how_list").text,
                _ => "",
            }
            .into()
        }
        if c.why.is_empty() {
            let masked = match &m.act {
                Act::Set(changes::Change { obj: crate::Obj::Node(k, n), .. }) => q.as_ref().and_then(|q| q.clip(*k)).and_then(|k| k.grade.as_ref()).and_then(|g| g.node(*n)).map_or(why::Mask::None, |n| match (n.windows.iter().any(|w| w.invert), n.windows.iter().any(|w| !w.invert)) {
                    (false, false) => why::Mask::None,
                    (false, true) => why::Mask::Inside,
                    (true, false) => why::Mask::Outside,
                    _ => why::Mask::Both,
                }),
                Act::Item(_) if m.scene.menu == Some("parts/subtract") => why::Mask::Less,
                // (a shape that is turned round then)
                Act::Item(_) if self.moves[self.m..].iter().take_while(|x| x.step == m.step).any(|x| matches!(x.act, Act::Invert(_))) => why::Mask::Outside,
                _ => why::Mask::None,
            };
            // (the size of a shape whose edge is made soft then)
            let next = self.moves[self.m + 1..].iter().find(|x| !matches!(x.act, Act::Drag(_))).filter(|x| x.step == m.step);
            let soft = self.side().is_some() && next.is_some_and(|x| matches!(&x.act, Act::Set(changes::Change { what: changes::What::Value(id), .. }) if changes::part_of(id).0 == "softness"));
            c.why = match () {
                _ if m.scene.page == Page::Photo && matches!(m.act, Act::Choose(crate::Obj::Clip(_))) => tr("lesson.photo").text.into(),
                _ if m.scene.page == Page::Photo && matches!(m.act, Act::Choose(crate::Obj::Node(..))) => tr("lesson.part").text.into(),
                _ if soft => tr("lesson.drag.soft").text.into(),
                _ if matches!(m.act, Act::Carry(k) if let_new(m, k).is_some()) => String::new(),
                _ => why::of(&m.act, masked).into(),
            }
        }
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// What every pass costs while nothing is replayed and nothing marked: a look at a counter and at one line of the saved layout.
    #[test]
    fn nothing_is_paid_while_it_is_not_used() {
        let _home = pn_base::Home::new();
        let mut sh = Shell::new(App::new(pn_engine::Engine::new()));
        let mut h = Headless::new(1280.0, 800.0, 1.0);
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        let mut live = live::Live::default();
        let (mut took, mut all) = (0.0, 0);
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
            let t = std::time::Instant::now();
            for _ in 0..20_000 {
                assert!(!over(&mut sh, ui));
                live::frame(&mut live, &sh.s, ui);
                all += 1;
            }
            took += t.elapsed().as_secs_f64();
            sh.ui(ui);
        });
        let each = took / all as f64 * 1e9;
        println!("{each:.0} ns a pass");
        // (a frame has 8,333,333 of them; the machine may be busy with other things)
        assert!(each < 20_000.0, "{each:.0} ns a pass");
        assert!(h.ui.recording(), "(headless: the tree is recorded anyway)");
    }
}
