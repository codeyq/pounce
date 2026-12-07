//! Replay (b-replay): what an agent did is played in the interface, on a copy of the project, the way somebody does it by hand. The window is the same window with another world in
//! it (`Ui::enter_world`) and another session around a copy (`App::copy_of`): nothing of it reaches the person's project, and leaving brings back page, choice, playhead, scrolling and
//! the keyboard as they were. Only the person opens it, goes through it and leaves it.
pub mod changes;
mod draw;
pub mod follow;
pub mod hands;
pub mod lesson;
pub mod live;
pub mod plan;
pub mod why;

use crate::layout;
use crate::session::{Page, Session};
use crate::shell::Shell;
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
    ("replay.and_more", "{n} more changes", "还有 {n} 处更改"),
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
    ("replay.item", "Choose {name}", "选“{name}”"),
    ("replay.clip", "Click the clip {name}", "点片段“{name}”"),
    ("replay.shape", "Click the mask {name}", "点蒙版“{name}”"),
    ("replay.node", "Click the node {name}", "点节点“{name}”"),
    ("replay.set", "Set {name} to {value}", "把“{name}”调到 {value}"),
    ("replay.change", "Change {name}", "调整“{name}”"),
    ("replay.drag", "Drag the {name} here", "把{name}拖到这里"),
    ("replay.drag_size", "Drag its edge until it fits", "拖它的边，调到合适的大小"),
    ("replay.playhead", "Put the playhead at {time}", "把播放头放到 {time}"),
    ("replay.keyframe", "Press the diamond beside {name}", "点“{name}”旁边的菱形"),
    ("replay.look", "Double-click {name}", "双击“{name}”"),
    ("replay.type", "Type “{text}”", "输入“{text}”"),
    ("replay.carry", "Drag the clip here", "把片段拖到这里"),
    ("replay.edge", "Drag the edge of the clip here", "把片段的边拖到这里"),
    ("replay.spot", "Click here in the picture", "点画面上的这里"),
    ("replay.draw", "Drag from here to there", "从这里拖到那里"),
    ("replay.photo", "Click the photo {name}", "点照片“{name}”"),
    ("replay.stroke", "Paint along this line", "沿着这条线涂"),
    ("replay.outline", "Drag its points onto this line", "把它的点拖到这条线上"),
    ("replay.the_circle", "circle", "圆"),
    ("replay.the_box", "rectangle", "方框"),
    ("replay.key", "Shortcut", "快捷键"),
    ("replay.how_number", "Hold the number and drag sideways, or double-click it and type", "按住数字左右拖，或双击后输入"),
    ("replay.how_edge", "Take hold of it just inside of its edge, below the name", "抓住片段边缘靠里一点、名字下面的地方"),
    ("replay.how_ripple", "Take hold of the strip with the name, just inside of the edge", "抓住写着名字的那一条，在边缘靠里一点的地方"),
    ("replay.how_wheel", "Hold the dot in the middle and drag", "按住中间的圆点拖动"),
    ("replay.how_slider", "Hold the slider and drag", "按住滑块拖动"),
    ("replay.how_fader", "Hold the fader and drag", "按住推子上下拖动"),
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
            hold: None,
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
            Wish::Open { .. } => {}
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
    Ok(Some(Loaded { app: App::copy_of(&state), run, steps, first: at }))
}
/// A replay is drawn over the window: true. Once per pass, before anything else.
pub(crate) fn over(sh: &mut Shell, ui: &mut Ui) -> bool {
    if let Some(w) = sh.s.app.replay.take() {
        match (w, &mut sh.replay) {
            (Wish::Open { run, call, step, asked }, None) => begin(sh, ui, run, call, step, asked),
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
fn enter(sh: &mut Shell, ui: &mut Ui, l: Loaded) {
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
    let Some(r) = sh.replay.as_mut() else { return };
    r.load = None;
    r.plans = l.steps.iter().map(Plan::of).collect();
    // it begins where somebody begins who has cut something
    let from = begins(&l.steps);
    r.moves = teach(&mut inner, ui, &l.steps, &r.plans, from);
    inner.s.page = from;
    (r.run, r.steps, r.inner) = (l.run, l.steps, Some(inner));
    r.recorded = ui.recording();
    ui.set_recording(true);
    r.go(l.first);
    ui.enter_world();
}
/// The lesson of these steps. What its commands come to is tried out on the copy, before it is seen.
fn teach(i: &mut Shell, ui: &mut Ui, steps: &[Step], plans: &[Plan], from: Page) -> Vec<Move> {
    let (was, page) = (i.s.app.engine.doc.snapshot(), i.s.page);
    let mut doing = |m: &Move| -> Option<Tried> {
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
        match &m.act {
            // what it would run is written down, and that is run
            Act::Press(Some(id)) | Act::Item(id) if lesson::can_be_tried(id) => {
                let calls = s.dry(|s| {
                    verbs::run(s, ui, id, CmdPhase::Press);
                });
                let done = !calls.is_empty() && calls.iter().all(|(tool, a)| run(tool, a.clone()).is_some());
                Some(if done { Tried::Came(app.engine.doc.snapshot()) } else { Tried::Nothing })
            }
            // its control is set to that
            Act::Set(c) | Act::Drag(c) => {
                let changes::What::Value(id) = &c.what else { return None };
                let v = changes::value(after, c, s.f.t)?;
                let (mut p, _) = s.param(&c.addr(after.active().map(|q| &**q)))?;
                p.edit_stored(id, v, EditPhase::Once);
                p.apply(ui, s);
                Some(Tried::Came(app.engine.doc.snapshot()))
            }
            // a clip is dragged as the timeline does it, with what is linked to it
            Act::Carry(k) | Act::Edge(k) | Act::Ripple(k) => {
                let (q, w) = (before.active()?.clone(), after.active()?.clone());
                let (x, y) = (q.clip(*k)?, w.clip(*k)?);
                let frames = |t: Time| format!("{}f", q.rate.to_frame_round(t.max(Time(-t.0))) * t.0.signum());
                let clip = format!("clip:{k}");
                let done;
                if matches!(m.act, Act::Carry(_)) {
                    done = run("edit", serde_json::json!({"op": "move", "clips": [clip], "dt": frames(y.start - x.start)})).is_some();
                } else {
                    let op = if matches!(m.act, Act::Ripple(_)) { "ripple" } else { "resize" };
                    let head = y.src_in != x.src_in;
                    let by = if head { x.dur - y.dur } else { y.dur - x.dur };
                    done = run("trim", serde_json::json!({"op": op, "clip": clip, "edge": if head { "head" } else { "tail" }, "delta": frames(by)})).is_some();
                }
                Some(if done { Tried::Came(app.engine.doc.snapshot()) } else { Tried::Nothing })
            }
            _ => None,
        }
    };
    let moves = lesson::of(steps, plans, from, &mut |m| doing(m).unwrap_or(Tried::Cannot));
    i.s.app.engine.doc.show(&was);
    i.s.page = page;
    i.s.begin_frame();
    crate::host::select(&mut i.s, vec![]);
    moves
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

/// What will be there.
pub(crate) enum Ghost {
    Round(Rect),
    Box(Rect),
    /// A line, or one that is closed.
    Line(Vec<Vec2>, bool),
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
    let comps = d.kind.comps();
    if !d.kind.numeric() {
        let (x, y) = (d.text_of(&ParamVal::new(a)), d.text_of(&ParamVal::new(b)));
        return if matches!(d.kind, ParamKind::Choice | ParamKind::Color) && x != y { vec![(String::new(), x, y)] } else { vec![] };
    }
    let full = d.fmt();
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
    // (all of them, by the same)
    if l.len() == comps && l.iter().all(|k| one(*k) == one(0)) {
        let (x, y) = one(0);
        return vec![(String::new(), x, y)];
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
pub(crate) const PAGE_NAMES: [&str; 6] = ["page.media", "page.edit", "page.color", "page.audio", "page.deliver", "page.photo"];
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
    let addr = c.addr(q.as_deref());
    ui.persist.set("inspector/tab", "all");
    ui.persist.set("inspector/tab.audio", "all");
    sh.panels.inspector.show_row();
    sh.s.choose(&addr);
    ui.set_subject(&addr);
    match (page, &c.obj, &c.what) {
        (Page::Color, crate::Obj::Window(..), _) => sh.panels.inspector.open_for("windows"),
        (Page::Color, _, changes::What::Value(id)) => sh.panels.inspector.open_for(match id.strip_prefix("curves.") {
            Some("y" | "r" | "g" | "b") => "curves",
            Some(_) => "hue",
            None => id,
        }),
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
    // (an agent's look at the window, which ended meanwhile, has switched it off)
    ui.set_recording(true);
    if let (Some(steps), Some(i)) = (r.other.take(), r.inner.as_mut()) {
        r.plans = steps.iter().map(Plan::of).collect();
        r.moves = teach(i, ui, &steps, &r.plans, begins(&steps));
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
            return Some(self.grip_of(a, id));
        }
        let q = i.s.seq().cloned();
        let (p, n) = i.s.param(&c.addr(q.as_deref()))?;
        let (d, f) = (p.desc_of(id)?, p.factor(n));
        // (of its soft range, as far as it goes)
        let part = ((f.show(v[0]) - d.smin) / (d.smax - d.smin)).clamp(0.0, 1.0);
        match self.role? {
            Role::Wheel => {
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
    /// Where the hand goes that drags something.
    pub fn way(&self, ui: &Ui) -> Vec<Vec2> {
        self.pulled(ui).map(|p| p.way).unwrap_or_default()
    }
    /// Where a shape in the viewer is taken hold of.
    fn grip_of(&self, a: Rect, id: &str) -> Vec2 {
        if id == "size" { vec2(a.r(), a.cy()) } else { vec2(a.cx(), a.cy()) }
    }
    /// What is dragged: what it is about, the way of the hand, and what it will be like.
    pub(crate) fn pulled(&self, ui: &Ui) -> Option<Pull> {
        let (m, i, a) = (self.now()?, self.inner.as_ref()?, self.aim?);
        let (_, after) = self.states()?;
        match &m.act {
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
                Some(Pull { lit: both(a, to), way: vec![self.grip_of(a, id), self.grip_of(to, id)], ghost: if round { Ghost::Round(to) } else { Ghost::Box(to) } })
            }
            Act::Carry(id) | Act::Edge(id) | Act::Ripple(id) => {
                let before = self.states()?.0;
                let (bq, aq) = (before.active()?, after.active()?);
                let (x, y) = (bq.clip(*id)?, aq.clip(*id)?);
                let k = a.w as f64 / x.dur.secs().max(1e-6);
                let px = |t: Time| (t.secs() * k) as f32;
                if matches!(m.act, Act::Carry(_)) {
                    // (onto another track: by how far their heads are apart)
                    let head = |q: &pn_model::Sequence| {
                        let t = q.tracks().find(|t| t.clips.iter().any(|c| c.id == *id))?;
                        let l = crate::objects::track_label(q, t.id)?;
                        plan::find(ui.tree(), &plan::To::Path(format!("timeline/{l}/header")), None).map(|n| n.rect.y)
                    };
                    let dy = head(bq).zip(head(aq)).map_or(0.0, |(p, q)| q - p);
                    let to = pn_base::rect(a.x + px(y.start - x.start), a.y + dy, px(y.dur), a.h);
                    // (at its name: elsewhere there are handles)
                    let at = |r: Rect| vec2(r.x + a.w * 0.3, r.y + 7.0);
                    return Some(Pull { lit: both(a, to), way: vec![at(a), at(to)], ghost: Ghost::Box(to) });
                }
                let head = y.src_in != x.src_in && y.end() != x.start;
                let (from, to) = if head {
                    let e = a.x + if y.start == x.start { px(x.dur - y.dur) } else { px(y.start - x.start) };
                    (a.x, pn_base::rect(e, a.y, a.r() - e, a.h))
                } else {
                    (a.r(), pn_base::rect(a.x, a.y, px(y.dur), a.h))
                };
                let e = if head { to.x } else { to.r() };
                // (just inside of the edge: at a cut both clips would change; at the name what comes later follows)
                let inside = if head { 6.0 } else { -6.0 };
                let y = if matches!(m.act, Act::Ripple(_)) { a.y + 7.0 } else { a.y + a.h * 0.6 };
                Some(Pull { lit: both(a, to), way: vec![vec2(from + inside, y), vec2(e + inside, y)], ghost: Ghost::Box(to) })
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
            Some(plan::To::Spot(p)) => self.in_picture(*p).map(|p| (pn_base::rect(p.x - 14.0, p.y - 14.0, 28.0, 28.0), None)),
            _ => plan::aim(ui.tree(), &a, m.scene.panel, &panels),
        };
        self.role = found.and_then(|f| f.1).map(|n| n.role);
        self.under = found.map(|(r, n)| plan::under(ui.tree(), r, n)).unwrap_or_default();
        if let Some(n) = found.and_then(|f| f.1) {
            (self.name, self.runs) = (n.label.clone(), n.command.clone())
        }
        let found = found.map(|f| f.0);
        self.still = if found.is_some() && found == self.aim { self.still + 1 } else { 0 };
        self.aim = found;
        self.placed = match m.to.first() {
            Some(plan::To::Time(_) | plan::To::Spot(_)) => found.is_some(),
            t => found.is_some() && t.is_some_and(|t| plan::find(ui.tree(), t, m.scene.panel).is_some()),
        };
        self.placed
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
    /// A place of the picture on the screen. (Of a photo its places are those of the photo, however it lies in the frame.)
    pub(crate) fn in_picture(&self, p: [f32; 2]) -> Option<Vec2> {
        let (r, i) = (self.picture?, self.inner.as_ref()?);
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
        let best = self.seek(ui);
        // the first choice of it may lie in another tab
        if !best && m.scene.menu.is_none() && self.t > 0.12 * (self.tried + 1) as f32 && self.try_another(ui, &m) {
            return;
        }
        let ready = self.still >= 2 && self.t >= if m.leads { LOOK.0 * 0.5 } else { LOOK.0 } && (best || self.t >= LOOK.1);
        if ready || self.t >= LOOK.1 {
            let step = self.step().cloned();
            let to_do = step.is_some_and(|s| s.more == 0 && s.states.is_ok() && matches!(s.fate, Fate::Done | Fate::Undone));
            if self.follow && to_do && !m.told {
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
        if let Some(t) = c.at {
            let here = |t: Time, at: Time| c.select.iter().filter_map(|o| i.s.extent(o)).any(|(a, b)| a <= at && at < b && t != a);
            if !here(t, i.s.f.t) {
                i.s.place_playhead(t, false);
            }
        }
        i.panels.inspector.set_tabs(c.tabs);
        if c.page == Page::Photo {
            crate::photo_desk::show_tab(ui, c.photo)
        }
        match &m.act {
            Act::Set(x) => row(i, ui, c.page, x),
            Act::Key(x) | Act::Type(_, _, Some(x)) => row(i, ui, c.page, x),
            _ => {}
        }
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
        if matches!(self.now().map(|m| &m.act), Some(Act::Carry(_) | Act::Edge(_) | Act::Ripple(_) | Act::Stroke(_) | Act::Draw(_))) {
            let k = if still { 1.0 } else { (self.t / RUN).min(1.0) };
            if let Some(p) = self.pulled(ui).map(|p| along(&p.way, k * k * (3.0 - 2.0 * k))) {
                self.pointer = p
            }
            if k >= 1.0 {
                self.finish(ui)
            }
            return;
        }
        let (Some(c), Some((_, after))) = (self.change(), self.states()) else { return self.finish(ui) };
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
        let of = (self.m, format!("{}/{}/{}", self.name, self.runs, ui.item_in()));
        if self.card_of != of || self.card.is_none() {
            self.card = Some(self.order(ui));
            self.card_of = of
        }
    }
    /// The numbers of what is set now: which, before, after.
    fn from_to(&self) -> Vec<(String, String, String)> {
        self.change().zip(self.states()).map(|(c, (a, b))| self.numbers(&c, &a, &b)).unwrap_or_default()
    }
    fn numbers(&self, c: &changes::Change, before: &ProjectRef, after: &ProjectRef) -> Vec<(String, String, String)> {
        let of = || {
            let i = self.inner.as_ref()?;
            let q = after.active()?;
            let changes::What::Value(id) = &c.what else { return None };
            let (p, n) = i.s.param(&c.addr(Some(q)))?;
            let d = p.desc_of(id)?;
            let f = p.factor(n);
            let shown = |s: &pn_model::Project| changes::value(s, c, i.s.f.t).map(|v| v.map(|x| f.show(x)));
            Some(differing(&d, shown(before)?, shown(after)?))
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
            let l: Vec<String> = self.numbers(c, before, after).iter().map(|(n, x, y)| format!("{n} {x} → {y}").trim_start().to_string()).collect();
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
        let say = |key: &'static str, n: &str| trf(key, &[("name", n)]);
        c.order = match &m.act {
            Act::Page(p) => {
                c.key = ui.cmds.shortcut(&format!("page.{}", p.id()));
                say("replay.press", tr(PAGE_NAMES[*p as usize]).text)
            }
            Act::Choose(o @ crate::Obj::Clip(_)) if m.scene.page == Page::Photo => say("replay.photo", &name(o)),
            Act::Choose(o @ crate::Obj::Clip(_)) => say("replay.clip", &name(o)),
            Act::Choose(o @ crate::Obj::Track(_)) => say("replay.track", &name(o)),
            Act::Choose(o @ crate::Obj::Window(..)) => say("replay.shape", &name(o)),
            Act::Choose(o) if m.scene.page == Page::Photo => say("replay.press", &{
                let _ = o;
                self.name.clone()
            }),
            Act::Choose(o) => say("replay.node", &name(o)),
            Act::Tab(_) | Act::PhotoTab(_) => say("replay.tab", &self.name),
            Act::Look(_) => say("replay.look", &self.name),
            Act::Key(x) => say("replay.keyframe", &crate::params::title_of(&x.addr(q.as_deref()), q.as_deref())),
            Act::Open(_) | Act::At(_) => say("replay.press", &self.name),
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
            Act::Type(_, text, _) => trf("replay.type", &[("text", &draw::short(text, 60))]),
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
                    Some(k) => trf("replay.by_key", &[("name", &name), ("key", &k.label())]),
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
                match &x.what {
                    changes::What::Value(id) if id == "size" => tr("replay.drag_size").text.to_string(),
                    _ => say("replay.drag", shape),
                }
            }
            Act::Set(x) => {
                let l = self.from_to();
                let part = |n: &str, v: &str| format!("{n} {v}").trim_start().to_string();
                c.numbers = l.iter().map(|(n, a, b)| part(n, &format!("{a} → {b}"))).collect::<Vec<_>>().join(list_mark());
                let title = crate::params::title_of(&x.addr(q.as_deref()), q.as_deref());
                match l.is_empty() {
                    true => say("replay.change", &title),
                    false => trf("replay.set", &[("name", &title), ("value", &l.iter().map(|(n, _, b)| part(n, b)).collect::<Vec<_>>().join(list_mark()))]),
                }
            }
            Act::Press(None) | Act::Whole => {
                let w = self.line().cloned().unwrap_or_default();
                c.told = m.to.is_empty() || w.note.is_some() || m.told;
                c.why = w.note.unwrap_or_default();
                if m.told {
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
            _ => {}
        }
        // (what else the step changed)
        if let Some(p) = self.plan().filter(|_| m.last && matches!(m.act, Act::Set(_))) {
            let set = self.moves.iter().filter(|x| x.step == m.step && matches!(x.act, Act::Set(_) | Act::Drag(_))).count();
            let more = p.changes.iter().filter(|x| matches!(x.what, changes::What::Value(_))).count().saturating_sub(set);
            if more > 0 && c.why.is_empty() {
                c.why = trf("replay.and_more", &[("n", &more.to_string())])
            }
        }
        if matches!(m.act, Act::Set(_)) {
            c.how = match self.role {
                Some(Role::Number) => tr("replay.how_number").text,
                Some(Role::Wheel) => tr("replay.how_wheel").text,
                Some(Role::Slider) => tr("replay.how_slider").text,
                Some(Role::Fader) => tr("replay.how_fader").text,
                _ => "",
            }
            .into()
        }
        if c.why.is_empty() {
            let masked = match &m.act {
                Act::Set(changes::Change { obj: crate::Obj::Node(k, n), .. }) => q.as_ref().and_then(|q| q.clip(*k)).and_then(|k| k.grade.as_ref()).and_then(|g| g.node(*n)).is_some_and(|n| !n.windows.is_empty()),
                _ => false,
            };
            c.why = if m.scene.page == Page::Photo && matches!(m.act, Act::Choose(crate::Obj::Clip(_))) { tr("lesson.photo").text.into() } else { why::of(&m.act, masked).into() }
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
