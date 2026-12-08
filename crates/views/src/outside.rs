//! What reaches in from outside, in the Inspector of the application: agents of other machines and their pairing, hooks and their review, scripts with a console;
//! and links that other programs open. The sections call the commands `remote`, `hook` and `script`, on another thread.
use crate::session::Session;
use crate::win::Ask;
use parking_lot::Mutex;
use pn_base::{logw, rect, sys};
use pn_commands::doors::Door;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Instant;

pub const STRINGS: &[Entry] = &[
    ("held.title", "Not in this version", "此版本没有"),
    ("held.kept", "{name}: what you have is kept, and not run", "{name}：你已有的内容会保留，但不会运行"),
    ("away.title", "Remote agents", "远程智能体"),
    ("away.off", "Switch on remote agents to pair one", "开启远程智能体后即可配对"),
    ("away.address", "Address", "地址"),
    ("away.print", "Certificate", "证书"),
    ("away.code", "Code that the device shows", "设备上显示的代码"),
    ("away.waits", "{name} ({from}) waits: type its code", "{name}（{from}）等待配对：请输入其代码"),
    ("away.waits_to", "{name} ({from}) waits: type its code only if {to} may work on this Mac. The key is sent there", "{name}（{from}）等待配对：密钥将发送到 {to}，仅当允许它在这台 Mac 上工作时才输入代码"),
    ("away.refuse_all", "Refuse all", "全部拒绝"),
    ("away.edit", "It may edit", "允许编辑"),
    ("away.more", "It may also render, write files and delete, and read every file and setting of this Mac", "还允许渲染、写入文件和删除，以及读取这台 Mac 上的所有文件和设置"),
    ("away.refuse", "Refuse {name}", "拒绝 {name}"),
    ("away.forget", "Remove {name}", "移除 {name}"),
    ("away.paired", "{name} is paired", "{name} 已配对"),
    ("hooks.title", "Hooks", "触发动作"),
    ("hooks.none", "None", "无"),
    ("hooks.off", "Hooks are off", "触发动作已关闭"),
    ("hooks.good", "It is good", "审核通过"),
    ("hooks.why", "It runs from now on, until it changes", "此后自动执行，直到内容更改"),
    ("hooks.not", "Not reviewed here", "本机未审核"),
    ("hooks.remove", "Remove {name}", "移除 {name}"),
    ("hooks.test", "Try {name}", "试运行 {name}"),
    ("hooks.failed", "Hook {name}: {why}", "触发动作 {name}：{why}"),
    ("hooks.ran", "{name} ran", "{name} 已运行"),
    ("hooks.stop", "Stop {name}", "停止 {name}"),
    ("hooks.new", "New hook", "新建触发动作"),
    ("hooks.name", "Name", "名称"),
    ("hooks.kind", "What it does", "执行的操作"),
    ("hooks.notify", "Shows a notification", "显示通知"),
    ("hooks.sound", "Plays a sound", "播放声音"),
    ("hooks.script", "Runs a program", "运行程序"),
    ("hooks.web", "Calls a web address", "访问网址"),
    ("hooks.when", "When", "时机"),
    ("hooks.before", "Before a render", "渲染前"),
    ("hooks.after", "After a render", "渲染后"),
    ("hooks.fails", "When a render fails", "渲染失败时"),
    ("hooks.cancelled", "When a render is cancelled", "渲染取消时"),
    ("hooks.opened", "When a project is opened", "打开项目时"),
    ("hooks.saved", "When a project is saved", "存储项目时"),
    ("hooks.tone", "Sound", "声音"),
    ("hooks.file", "Program", "程序"),
    ("hooks.choose", "Choose a program", "选择程序"),
    ("hooks.url", "Web address", "网址"),
    ("hooks.all", "For every render, also of agents", "用于所有渲染，包括智能体的渲染"),
    ("hooks.named", "For renders that you name it for", "用于你指定的渲染"),
    ("hooks.projects", "And for every project", "并用于所有项目"),
    ("hooks.add", "Add hook", "添加触发动作"),
    ("hooks.need_name", "Type a name", "请输入名称"),
    ("hooks.taken", "There is a hook of this name", "已有同名的触发动作"),
    ("hooks.need_file", "Choose the program that it runs", "请选择要运行的程序"),
    ("hooks.need_url", "Type the address that it calls", "请输入要访问的网址"),
    ("script.title", "Scripts", "脚本"),
    ("script.off", "Switch on scripts to run one", "开启脚本后即可运行"),
    ("script.lang", "Language", "语言"),
    ("script.code", "Script", "脚本"),
    ("script.run", "Run", "运行"),
    ("script.stop", "Stop", "停止"),
    ("script.name", "Keep it as", "保留为"),
    ("script.open", "Show {name}", "显示 {name}"),
    ("script.play", "Run {name}", "运行 {name}"),
    ("script.remove", "Remove {name}", "移除 {name}"),
    ("script.running", "Running", "正在运行"),
    ("script.not", "Not reviewed here", "本机未审核"),
    ("script.hides", "Some letters of this script cannot be seen, or turn the text around:", "此脚本含有看不见或会改变文字方向的字符："),
    ("script.runs", "{name} is running", "{name} 正在运行"),
    ("script.examples", "Examples", "示例"),
    ("script.goes_on", "{name} was asked to end and goes on: Stop ends it for good", "{name} 未响应停止请求，仍在运行：再次停止将强制结束"),
    ("script.replace", "Replace the script {name}?", "替换脚本 {name}？"),
    ("script.replace_body", "The script that is kept under this name is replaced by the one in the console. This cannot be undone.", "以此名称保留的脚本将被控制台中的脚本替换。此操作无法撤销。"),
    ("script.replace_do", "Replace", "替换"),
    ("capture.title", "Screen and camera recording", "录屏与摄像头录制"),
    ("capture.off", "Switch on screen and camera recording to record", "开启录屏与摄像头录制后即可录制"),
    ("capture.mic", "Microphone", "麦克风"),
    ("capture.system", "Sound of the system", "系统声音"),
    ("capture.to", "Onto the timeline at the playhead", "放到时间线播放头处"),
    ("capture.go", "Record", "录制"),
    ("capture.stop", "Stop", "停止"),
    ("capture.cancel", "Discard", "丢弃"),
    ("capture.ask_screen", "Ask macOS for the screen", "向 macOS 请求录屏权限"),
    ("capture.ask_camera", "Ask macOS for cameras", "向 macOS 请求摄像头权限"),
    ("capture.none", "Choose what is recorded", "请选择录制内容"),
    ("capture.done", "Recorded: {n} files in Recordings", "已录制：Recordings 中有 {n} 个文件"),
    ("capture.lost", "Not recorded: {why}", "未录制：{why}"),
    ("capture.timecode", "Timecode", "时间码"),
    ("capture.clock", "Clock", "实际时间"),
    ("livegrade.one", "Tick one camera or capture stick above", "请在上方勾选一个摄像头或采集卡"),
    ("livegrade.heard", "Heard input", "监听输入"),
    ("livegrade.none", "None", "无"),
    ("livegrade.on", "Live grade: {name} · {time}", "实时调色：{name} · {time}"),
    ("livegrade.freeze", "Freeze", "定格"),
    ("livegrade.snapshot", "Snapshot", "快照"),
    ("livegrade.end", "End", "结束"),
    ("livegrade.lut", "Save LUT…", "存储 LUT…"),
    ("farm.title", "Rendering for other Macs", "为其他 Mac 渲染"),
    ("farm.off", "Switch on Rendering for other Macs and choose its shared folder to see its jobs", "开启“为其他 Mac 渲染”并选择共享文件夹后即可查看其任务"),
    ("farm.none", "No jobs in the shared folder", "共享文件夹中没有任务"),
    ("farm.waiting", "Waiting", "等待中"),
    ("farm.rendering", "{by}: {n} %", "{by}：{n}%"),
    ("farm.done", "Done", "已完成"),
    ("farm.failed", "Failed", "失败"),
    ("farm.cancelled", "Cancelled", "已取消"),
    ("farm.many", "A file of it has more than one name (a hard link): its other name may be a file of this Mac", "其中有文件具有多个名称（硬链接）：另一个名称可能指向这台 Mac 上的文件"),
    ("farm.allow", "Allow", "允许"),
    ("farm.allow_why", "This Mac reads its files of more than one name for this job, and tries it again", "这台 Mac 将为此任务读取具有多个名称的文件，并重试该任务"),
    ("farm.files", "Allow lets this Mac read: {files}", "允许后，这台 Mac 将读取：{files}"),
    ("link.long", "A link asked for {name}, which is too long to be shown here: run it yourself", "链接请求运行 {name}，内容过长，无法在此显示：请自行运行"),
    ("link.title", "A link asks Pounce to do this", "一个链接要求 Pounce 执行此操作"),
    ("link.do", "Allow", "允许"),
    ("link.off", "Links are off", "链接已关闭"),
    ("link.more", "Another link asked for something and was not done: open it again when you want it", "另一个链接也提出了请求，未执行；需要时请重新打开它"),
    ("link.bad", "This link is not understood", "无法识别此链接"),
];
/// A hook that the person is about to make here.
#[derive(Clone, Default, PartialEq)]
struct NewHook {
    /// Places in `KINDS` and `EVENTS` of `pn_commands::hooks`, and in the list of sounds.
    kind: usize,
    when: usize,
    sound: usize,
    name: String,
    path: String,
    url: String,
    all: bool,
}
type Answer = (&'static str, Value, std::result::Result<Value, String>);
#[derive(Default)]
pub struct Outside {
    done: Arc<Mutex<Vec<Answer>>>,
    away: Value,
    away_seen: Option<Instant>,
    /// When the person was last told that a device waits.
    away_told: Option<Instant>,
    /// Something about what is open is another.
    stale: Arc<std::sync::atomic::AtomicBool>,
    code: String,
    edit: bool,
    more: bool,
    hooks: Value,
    hooks_seen: Option<Instant>,
    new_hook: NewHook,
    /// The program of a new hook is chosen.
    hook_file: Option<Ticket<Vec<std::path::PathBuf>>>,
    log_seen: u64,
    scripts: Value,
    scripts_seen: Option<Instant>,
    /// Panels of others that are installed.
    pub(crate) panels: Value,
    pub(crate) panels_seen: Option<Instant>,
    /// 0 JavaScript, 1 Python.
    lang: usize,
    text: String,
    name: String,
    lines: Arc<Mutex<Vec<String>>>,
    running: bool,
    ready: bool,
    /// What can be recorded, and what is chosen.
    devices: Value,
    devices_seen: Option<Instant>,
    chosen: std::collections::BTreeSet<String>,
    onto: bool,
    capture: Value,
    capture_seen: Option<Instant>,
    /// Files that were said.
    told: Vec<String>,
    /// When links were refused.
    link_no: Vec<Instant>,
    /// The time code of the first frame of a recording as it is typed, and as the command took it; empty: the clock.
    timecode: String,
    timecode_ok: String,
    /// The input that a live grade hears (an identifier of `capture op=devices` microphones); empty: none.
    heard: String,
    /// What the person had typed and chosen here before an agent operated the window.
    before: Option<Drafts>,
    /// Jobs of the shared folder that this Mac renders for (`deliver op=nodes`), and when they were asked for.
    farm: Value,
    farm_seen: Option<Instant>,
    /// Capture cards and their decks.
    pub cards: crate::cards::Cards,
    /// Where the LUT of a live grade goes.
    lut: Option<Ticket<Option<std::path::PathBuf>>>,
}
/// How long nobody is told again that a device waits.
const AWAY_REST: std::time::Duration = std::time::Duration::from_secs(60);
/// A device that waits to be paired: what it calls itself, where it is, and where the key goes.
fn waits_words(w: &Value) -> String {
    let of = |k: &str| pn_base::plain::line(w[k].as_str().unwrap_or(""));
    let (name, from, to) = (of("name"), of("from"), of("key_goes_to"));
    if to.is_empty() || to == from { trf("away.waits", &[("name", &name), ("from", &from)]) } else { trf("away.waits_to", &[("name", &name), ("from", &from), ("to", &to)]) }
}
/// How long no link is asked about after two were refused.
const LINK_REST: std::time::Duration = std::time::Duration::from_secs(60);
/// What is typed and chosen here, and becomes something by the person's next press: a script in the console, the code and the rights of a device, what is recorded, a new hook.
type Drafts = ((String, bool, bool, usize, String, String, std::collections::BTreeSet<String>, bool), (String, String, NewHook));
impl Outside {
    /// What there is to record is asked for again.
    pub fn look_again(&mut self) {
        self.devices_seen = None
    }
    fn drafts(&self) -> Drafts {
        ((self.code.clone(), self.edit, self.more, self.lang, self.text.clone(), self.name.clone(), self.chosen.clone(), self.onto), (self.timecode.clone(), self.heard.clone(), self.new_hook.clone()))
    }
    /// What a device may is said for one device: the next one is asked about anew.
    fn next_device(&mut self) {
        (self.edit, self.more) = (true, false);
        if let Some(d) = &mut self.before {
            (d.0.1, d.0.2) = (true, false)
        }
    }
    /// What an agent has put here is gone with the person's next key or press (`Ui::hand_ends`), also what it has taken over itself.
    pub fn by_hand(&mut self, hand: bool, ends: bool) {
        match self.before.take_if(|_| ends) {
            Some(d) => ((self.code, self.edit, self.more, self.lang, self.text, self.name, self.chosen, self.onto), (self.timecode, self.heard, self.new_hook)) = d,
            None if hand && self.before.is_none() => self.before = Some(self.drafts()),
            None => {}
        }
    }
}
pub(crate) fn ask(s: &Session, ui: &Ui, tool: &'static str, args: Value) {
    let (app, here, wake, done) = (s.app.clone(), s.app.here(), ui.waker(), s.win.outside.done.clone());
    let lines = s.win.outside.lines.clone();
    sys::spawn("pounce.outside", sys::Qos::UserInitiated, move || {
        let (w2, l2) = (wake.clone(), lines.clone());
        // (what a script prints is seen as it comes)
        let progress = move |_: f64, l: &str| {
            if !l.is_empty() {
                l2.lock().push(l.to_string());
                w2.wake()
            }
        };
        let running = tool == "script" && args["op"] == "run";
        let c = if running { pn_commands::Ctx { actor: "person", progress: &progress, cancelled: &|| false } } else { pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() } };
        let r = app.for_project(&here, || app.call(&c, tool, args.clone())).map(|o| o.json).map_err(|e| format!("{e:#}"));
        done.lock().push((tool, args, r));
        wake.wake()
    });
}
/// Once per pass: answers, notifications of hooks, what went wrong with one.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    if !std::mem::replace(&mut s.win.outside.ready, true) {
        let w = ui.waker();
        s.app.hooks.set_waker(move || w.wake());
        s.win.outside.edit = true;
        s.win.outside.new_hook.when = 1;
        let stale = s.win.outside.stale.clone();
        s.app.doors.listen(move || stale.store(true, std::sync::atomic::Ordering::Release));
        s.win.outside.stale.store(true, std::sync::atomic::Ordering::Release)
    }
    for (title, body) in s.app.hooks.notices() {
        let title = crate::said::told(&title);
        ui.plat.notify(&title, &body)
    }
    let seen = s.win.outside.log_seen;
    if s.app.hooks.count() != seen {
        let log = s.app.hooks.log();
        for r in log.iter().filter(|r| r.n > seen && !r.ok) {
            let why = crate::said::told(&r.error);
            let text = trf("hooks.failed", &[("name", &r.hook), ("why", &why)]);
            s.toast(ui, Toast::new(ToastKind::Warn, text))
        }
        s.win.outside.log_seen = log.last().map_or(seen, |l| l.n)
    }
    ui.cmds.set_on("capture.record", recording(s));
    ui.cmds.set_on(LIVE, live_grading(s));
    // a device that waits to be paired is not overlooked
    if s.win.outside.stale.swap(false, std::sync::atomic::Ordering::AcqRel) {
        if s.app.doors.open(Door::Remote) {
            ask(s, ui, "remote", json!({"op": "state"}))
        }
        // (one that ended by itself)
        if s.app.doors.open(Door::Capture) || recording(s) || s.win.outside.capture["phase"].as_str().is_some_and(|p| p != "idle") {
            ask(s, ui, "capture", json!({"op": "state"}))
        }
    }
    let done = std::mem::take(&mut *s.win.outside.done.lock());
    for (tool, a, r) in done {
        let op = a["op"].as_str().unwrap_or("").to_string();
        match (tool, &*op, r) {
            ("remote", "state", Ok(o)) => {
                let waits = |v: &Value| v["waiting"].as_array().map_or(0, Vec::len);
                // (those for whom something was ticked are gone)
                let asks = |v: &Value| v["waiting"].as_array().into_iter().flatten().map(|w| w["request"].clone()).collect::<Vec<_>>();
                let before = asks(&s.win.outside.away);
                if !asks(&o).iter().any(|r| before.contains(r)) {
                    s.win.outside.next_device()
                }
                // (whoever is in the network says what stands here: once a minute, however many ask)
                if waits(&o) > waits(&s.win.outside.away) && s.win.outside.away_told.is_none_or(|t| t.elapsed() > AWAY_REST) {
                    s.win.outside.away_told = Some(Instant::now());
                    for w in o["waiting"].as_array().into_iter().flatten().rev().take(1) {
                        let text = waits_words(w);
                        let act = ui.cmds.label("connections.show");
                        s.toast(ui, Toast::new(ToastKind::Info, text).action(&act, "connections.show"))
                    }
                    ui.persist.set_bool("section/app/away", true)
                }
                if s.win.outside.away != o {
                    s.win.outside.away = o;
                    ui.relayout()
                }
            }
            ("capture", "devices", Ok(o)) => s.win.outside.devices = o,
            ("capture", "state", Ok(o)) => {
                if s.win.outside.capture != o {
                    let was = s.win.outside.capture["phase"].as_str().unwrap_or("idle").to_string();
                    if was != "idle" && o["phase"] == "idle" {
                        // (what is kept is said with what there is of it)
                        let none = o["made"].as_array().is_none_or(Vec::is_empty);
                        if let Some(e) = o["error"].as_str().filter(|e| !e.is_empty() && none) {
                            s.refused(ui, "capture", None, e)
                        }
                    }
                    if o["phase"] == "idle" {
                        recorded(s, ui, &o)
                    }
                    s.win.outside.capture = o;
                    ui.relayout()
                }
            }
            // the input that the person named is heard as soon as the camera is
            ("capture", "live_grade", Ok(_)) if a["action"] == "start" && !s.win.outside.heard.is_empty() => {
                ask(s, ui, "capture", json!({"op": "live_grade", "action": "hear", "device": s.win.outside.heard}));
                ui.relayout()
            }
            ("capture", "live_grade", Ok(_)) => ui.relayout(),
            ("capture", op @ ("cards" | "deck" | "batch"), Ok(o)) => {
                s.win.outside.devices_seen = s.win.outside.devices_seen.filter(|_| op != "cards");
                crate::cards::answered(s, ui, op, &a, &o)
            }
            ("capture", "stop", Ok(o)) => {
                recorded(s, ui, &o);
                s.win.outside.capture_seen = None;
                s.win.outside.capture = o;
                ui.relayout()
            }
            ("hook", "list", Ok(o)) => s.win.outside.hooks = o,
            ("hook", "set", Ok(_)) => {
                s.win.outside.new_hook = NewHook { when: 1, ..Default::default() };
                s.win.outside.hooks_seen = None;
                ui.relayout()
            }
            ("script", "list", Ok(o)) => s.win.outside.scripts = o,
            ("script", "panels", Ok(o)) => {
                if s.win.outside.panels != o {
                    s.win.outside.panels = o;
                    ui.relayout()
                }
            }
            ("script", "get", Ok(o)) => {
                s.win.outside.lang = (o["lang"] == "python") as usize;
                s.win.outside.text = o["code"].as_str().unwrap_or("").into();
                s.win.outside.name = o["name"].as_str().unwrap_or("").into();
                ui.relayout()
            }
            ("script", "run", r) => {
                s.win.outside.running = false;
                let mut l = s.win.outside.lines.lock();
                match r {
                    Ok(o) if !o["result"].is_null() => l.push(format!("= {}", o["result"])),
                    Ok(_) => {}
                    Err(e) => l.push(format!("! {}", crate::said::told(&e))),
                }
                drop(l);
                ui.relayout()
            }
            ("device", "video_out", Ok(o)) => {
                // (what is on is not asked which devices there are besides it)
                let mut o = o;
                if o.get("devices").is_none() {
                    o["devices"] = s.win.cards.said["devices"].take()
                }
                s.win.cards.said = o;
                ui.relayout()
            }
            ("deliver", "nodes" | "retry", Ok(o)) => {
                if s.win.outside.farm != o {
                    s.win.outside.farm = o;
                    ui.relayout()
                }
            }
            // (allowed: it is tried again at once)
            ("deliver", "node_add", Ok(_)) => {
                if let Some(id) = a["allow"][0].as_str() {
                    let id = pn_engine::farm::job_and_mark(id).0;
                    ask(s, ui, "deliver", json!({"op": "retry", "id": id, "folder": s.prefs.render_folder}))
                }
            }
            // one of this name is kept already: replacing it is asked, it cannot be undone (I-4)
            ("script", "save", Err(e)) if a["overwrite"] != true && e.contains("(overwrite=true replaces it)") => {
                let name = a["name"].as_str().unwrap_or("").to_string();
                let mut a = a;
                a["overwrite"] = json!(true);
                s.win.ask.push_back(Ask {
                    key: "script",
                    secret: String::new(),
                    title: trf("script.replace", &[("name", &name)]),
                    body: tr("script.replace_body").text.into(),
                    safe: tr("ui.cancel").text.into(),
                    proceed: tr("script.replace_do").text.into(),
                    then: Box::new(move |s, ui| {
                        // (not by the hand of an agent: the question was the person's)
                        if s.app.activity.operated_by().is_empty() {
                            ask(s, ui, "script", a)
                        }
                    }),
                    otherwise: None,
                    cancel: None,
                });
                ui.relayout()
            }
            (tool, _, Err(e)) if op == "state" || op == "list" || op == "nodes" || op == "panels" => logw!("outside", "{tool}: {e}"),
            (tool, _, Err(e)) => s.refused(ui, tool, None, &e),
            (_, "approve", Ok(o)) => {
                s.win.outside.code.clear();
                s.win.outside.next_device();
                s.win.outside.stale.store(true, std::sync::atomic::Ordering::Release);
                let text = trf("away.paired", &[("name", o["paired"].as_str().unwrap_or(""))]);
                s.toast(ui, Toast::new(ToastKind::Ok, text))
            }
            ("hook", "test", Ok(o)) => {
                if o["ok"] == true {
                    let text = trf("hooks.ran", &[("name", o["hook"].as_str().unwrap_or(""))]);
                    s.toast(ui, Toast::new(ToastKind::Ok, text))
                }
            }
            _ => {
                (s.win.outside.hooks_seen, s.win.outside.scripts_seen, s.win.outside.away_seen, s.win.outside.panels_seen) = (None, None, None, None);
                s.win.outside.stale.store(true, std::sync::atomic::Ordering::Release);
                ui.relayout()
            }
        }
    }
}
/// A link that another program opened. What changes something is asked about every time, with what it is.
pub fn link(s: &mut Session, ui: &mut Ui, url: &str) {
    use pn_commands::scripts::intents::Does;
    let (i, m) = match s.app.link(url) {
        Ok(x) => x,
        Err(e) => {
            logw!("link", "{e:#}");
            let key = if s.app.doors.open(Door::Links) { "link.bad" } else { "link.off" };
            let act = ui.cmds.label("connections.show");
            return s.toast(ui, Toast::new(ToastKind::Warn, tr(key).text).action(&act, "connections.show"));
        }
    };
    let args = json!({"op": "intent", "name": i.name, "args": m});
    if i.reach == Does::Looks {
        s.run(ui, "script", args);
        return;
    }
    // (a page of the web opens as many as it likes: one is asked about at a time, and after two noes there is a rest)
    s.win.outside.link_no.retain(|t| t.elapsed() < LINK_REST);
    let rests = s.win.outside.link_no.len() > 1;
    if rests || s.win.ask.iter().any(|a| a.key == "link") {
        let text = tr("link.more").text;
        if s.notices.iter().next_back().is_none_or(|n| n.text != text) {
            s.toast(ui, Toast::new(ToastKind::Warn, text))
        }
        return;
    }
    let more: Vec<&str> = m.values().filter_map(Value::as_str).collect();
    let title = pick(i.title, i.title_zh);
    let mut body = if more.is_empty() { title.to_string() } else { format!("{title}: {}", pn_base::plain::shown(&more.join(", "))) };
    // a name says nothing of what stands under it by now: what is run is what was read here
    let (mut tool, mut args) = ("script", args);
    match s.app.whole(i, &m) {
        Err(e) => return s.refused(ui, "script", None, &format!("{e:#}")),
        Ok(None) => {}
        Ok(Some((text, t, a))) => {
            let text = if t == "script" { pn_base::plain::shown(&text) } else { crate::asked::lines(&text) };
            body += &format!("\n\n{text}");
            (tool, args) = (t, a);
            if ui.draw.text.wrap(&body, T12, 380.0).height > ui.size().y - 300.0 {
                let text = trf("link.long", &[("name", &more.join(", "))]);
                return s.toast(ui, Toast::new(ToastKind::Warn, text));
            }
        }
    }
    s.win.ask.push_back(Ask {
        key: "link",
        secret: String::new(),
        title: tr("link.title").text.into(),
        body,
        safe: tr("ui.cancel").text.into(),
        proceed: tr("link.do").text.into(),
        then: Box::new(move |s, ui| {
            // (not by the hand of an agent: the question was the person's)
            if s.app.activity.operated_by().is_empty() {
                ask(s, ui, tool, args)
            }
        }),
        otherwise: Some(Box::new(|s, _| s.win.outside.link_no.push(Instant::now()))),
        cancel: None,
    });
    ui.relayout()
}
pub(crate) fn line(ui: &mut Ui, key: &str, text: &str, c: Color) {
    let w = ui.avail().w - 20.0;
    let h = ui.draw.text.wrap(text, T11, w).height;
    let r = ui.alloc_fill(h + 6.0);
    let r = rect(r.x + 10.0, r.y + 3.0, w, h);
    Label::new(text).wrap(0).color(c).at(r).show(ui);
    ui.node(pn_ui::prelude::Id::NONE, key, r, Role::Text, text, |_| {});
}
/// The same of something of which a part is for the eyes of the person alone.
fn secret_line(ui: &mut Ui, key: &str, name: &str, text: &str, secret: &str, c: Color) {
    let w = ui.avail().w - 20.0;
    let h = ui.draw.text.wrap(text, T11, w).height;
    let r = ui.alloc_fill(h + 6.0);
    let r = rect(r.x + 10.0, r.y + 3.0, w, h);
    ui.draw.text_wrapped(r, text, T11, c, Align::Left, 0);
    ui.node(pn_ui::prelude::Id::NONE, key, r, Role::Text, name, |n| {
        n.value(text).secret(secret);
    });
}
/// What of the address that a hook calls is a key: whoever has it writes there in the person's name (`hooks::place` is the rest). A few letters are none.
fn key_of(url: &str) -> String {
    let at = url.find("://").and_then(|i| url[i + 3..].find(['/', '?', '#']).map(|k| i + 3 + k));
    at.map(|i| pn_base::plain::line(&url[i..])).filter(|k| k.len() > 8).unwrap_or_default()
}
/// Jobs of the shared folder that this Mac renders for, with their state; one that a file of more than one name stopped has Allow beside it, which only
/// the person's hand presses (as `deliver op=node_add allow` is the person's alone).
fn farm(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    if !Section::new(tr("farm.title")).addr("app/farm").persist("app/farm").closed(true).show(ui).open {
        s.win.outside.farm_seen = None;
        return;
    }
    let dir = s.prefs.render_folder.clone();
    if !s.prefs.render_nodes || dir.is_empty() {
        line(ui, "farm.off", tr("farm.off").text, t.text_3);
        return ui.space(6.0);
    }
    if due(&mut s.win.outside.farm_seen) {
        ask(s, ui, "deliver", json!({"op": "nodes", "folder": dir}))
    }
    let jobs: Vec<Value> = s.win.outside.farm["jobs"].as_array().cloned().unwrap_or_default();
    if jobs.is_empty() {
        line(ui, "farm.none", tr("farm.none").text, t.text_3)
    }
    for j in &jobs {
        let (id, name) = (j["id"].as_str().unwrap_or("").to_string(), j["name"].as_str().unwrap_or("").to_string());
        let state = match j["state"].as_str().unwrap_or("") {
            "waiting" => tr("farm.waiting").text.to_string(),
            "rendering" => trf("farm.rendering", &[("by", j["by"].as_str().unwrap_or("")), ("n", &format!("{:.0}", j["progress"].as_f64().unwrap_or(0.0) * 100.0))]),
            "done" => tr("farm.done").text.to_string(),
            "failed" => tr("farm.failed").text.to_string(),
            _ => tr("farm.cancelled").text.to_string(),
        };
        ui.scope(("farm", &*id), |ui| {
            let r = ui.alloc_fill(26.0);
            let mut b = rect(r.x + 10.0, r.y, r.w - 16.0, r.h);
            if j["allow"] == true {
                let x = b.cut_r(80.0);
                let o = Button::new(Caption::keyed("allow", tr("farm.allow").text)).small().at(rect(x.x, x.y + 3.0, x.w, 20.0)).show(ui);
                ui.tooltip(&o, tr("farm.allow").text, None, Some(tr("farm.allow_why").text));
                if o.clicked && !s.driven {
                    // (what is seen here, and nothing that came since)
                    let what = j["seen"].as_str().map_or(id.clone(), |m| format!("{id}@{m}"));
                    ask(s, ui, "deliver", json!({"op": "node_add", "allow": [what]}))
                }
            }
            let ink = if j["state"] == "failed" { t.warn } else { t.text_1 };
            ui.draw.text_elided(b, &format!("{name} · {state}"), T11, ink, Align::Left, Elide::Middle);
            ui.node(pn_ui::prelude::Id::NONE, "row", r, Role::Row, &name, |n| {
                n.value(state.clone());
            });
            if j["allow"] == true {
                line(ui, "why", tr("farm.many").text, t.text_2);
                // (what Allow lets this Mac read, and nothing else: `farm::allow`), by their places in the folder
                let files: Vec<String> = j["files"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|f| in_folder(f, &dir)).collect();
                if !files.is_empty() {
                    line(ui, "files", &trf("farm.files", &[("files", &files.join(", "))]), t.text_2)
                }
            }
        });
    }
    ui.space(6.0);
}
/// A file by its place in the shared folder, where it lies in it.
fn in_folder(f: &str, dir: &str) -> String {
    let real = std::fs::canonicalize(dir).map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    [dir.trim_end_matches('/'), real.trim_end_matches('/')].iter().filter(|d| !d.is_empty()).find_map(|d| f.strip_prefix(*d).and_then(|r| r.strip_prefix('/'))).unwrap_or(f).to_string()
}
pub(crate) fn due(t: &mut Option<Instant>) -> bool {
    let go = t.is_none_or(|t| t.elapsed().as_secs_f32() > 2.0);
    if go {
        *t = Some(Instant::now())
    }
    go
}
/// The sections of the application's Inspector.
pub fn sections(ui: &mut Ui, s: &mut Session) {
    use pn_commands::doors::{HELD, held};
    if !held(Door::Remote) {
        away(ui, s)
    }
    capture(ui, s);
    if !held(Door::Hooks) {
        hooks(ui, s)
    }
    if !held(Door::Scripts) {
        scripts(ui, s)
    }
    if !held(Door::Panels) {
        crate::extensions::section(ui, s)
    }
    farm(ui, s);
    // what somebody has switched on before is not gone without a word
    let (now, before) = (s.prefs.doors(), &s.prefs.unknown);
    let set: Vec<Door> = HELD.iter().copied().filter(|d| held(*d) && (now.contains(d) || before.get(d.id()) == Some(&json!(true)))).collect();
    if !set.is_empty() && Section::new(tr("held.title")).addr("app/held").persist("app/held").show(ui).open {
        let t = ui.theme;
        for d in set {
            line(ui, d.id(), &trf("held.kept", &[("name", crate::surfaces::name(d))]), t.text_2)
        }
        ui.space(6.0)
    }
}
/// Something is recorded at this moment.
pub fn recording(s: &Session) -> bool {
    s.app.engine.capture.busy()
}
/// What was recorded is said once, however it ended; and what of it was not kept.
fn recorded(s: &mut Session, ui: &mut Ui, o: &Value) {
    let made: Vec<String> = o["made"].as_array().into_iter().flatten().filter_map(|m| m["path"].as_str()).map(str::to_string).collect();
    if made.is_empty() || made == s.win.outside.told {
        return;
    }
    s.toast(ui, Toast::new(ToastKind::Ok, trf("capture.done", &[("n", &made.len().to_string())])));
    if let Some(e) = o["error"].as_str().filter(|e| !e.is_empty()) {
        s.refused(ui, "capture", None, e)
    }
    for l in o["lost"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        let why = crate::said::told(l);
        s.toast(ui, Toast::new(ToastKind::Warn, trf("capture.lost", &[("why", &why)])))
    }
    s.win.outside.told = made
}
fn sources(o: &Outside) -> Vec<String> {
    o.chosen.iter().cloned().collect()
}
/// The command of a live grade: a camera or a capture stick is graded as a clip while it goes on (`capture op=live_grade`).
pub const LIVE: &str = "capture.liveGrade";
/// A camera is graded live at this moment.
pub fn live_grading(s: &Session) -> bool {
    s.app.engine.live_in.status().is_some()
}
/// The camera or the capture stick that is ticked, when it is one.
fn one_camera(o: &Outside) -> Option<String> {
    let mut v = o.chosen.iter().filter(|x| x.starts_with("camera:"));
    match (v.next(), v.next()) {
        (Some(c), None) => Some(c.clone()),
        _ => None,
    }
}
/// Begins a live grade of the camera that is ticked, or ends the one that goes on. (The person's hand alone.)
fn live_grade(s: &mut Session, ui: &mut Ui) {
    if s.driven {
        return ui.held_back("only the person at this Mac grades a camera live, in the window");
    }
    if live_grading(s) {
        return ask(s, ui, "capture", json!({"op": "live_grade", "action": "stop"}));
    }
    match one_camera(&s.win.outside).filter(|_| s.app.doors.open(Door::Capture)) {
        Some(c) => ask(s, ui, "capture", json!({"op": "live_grade", "action": "start", "source": c})),
        None => {
            ui.persist.set_bool("section/app/capture", true);
            crate::bars::show_setting(s, ui, "capture");
            let key = if s.app.doors.open(Door::Capture) { "livegrade.one" } else { "capture.off" };
            s.toast(ui, Toast::new(ToastKind::Info, tr(key).text));
        }
    }
}
/// The command: begins with what is chosen, or ends. (The person's hand alone.)
pub fn run(s: &mut Session, ui: &mut Ui, id: &str) -> bool {
    if id == LIVE {
        live_grade(s, ui);
        return true;
    }
    if id != "capture.record" {
        return false;
    }
    if s.driven {
        ui.set_hint(tr("capture.off").text);
        return true;
    }
    if recording(s) {
        ask(s, ui, "capture", json!({"op": "stop"}));
        return true;
    }
    if !s.app.doors.open(Door::Capture) || s.win.outside.chosen.is_empty() {
        ui.persist.set_bool("section/app/capture", true);
        crate::bars::show_setting(s, ui, "capture");
        let key = if s.app.doors.open(Door::Capture) { "capture.none" } else { "capture.off" };
        s.toast(ui, Toast::new(ToastKind::Info, tr(key).text));
        return true;
    }
    begin(s, ui);
    true
}
/// The rate of a recording: that of the timeline where a camera has it.
fn rate(s: &Session) -> f64 {
    s.seq().map(|q| q.rate).filter(|r| pn_engine::capture::RATES.iter().any(|x| pn_base::FrameRate::new(x.0, x.1) == *r)).map_or(30.0, |r| r.fps())
}
fn begin(s: &mut Session, ui: &mut Ui) {
    let a = record_args(&s.win.outside, rate(s));
    s.win.outside.capture_seen = None;
    ask(s, ui, "capture", a)
}
/// What a recording is begun with: what is ticked, where it goes, the rate, and the time code of its first frame that the command took when it was typed.
fn record_args(o: &Outside, rate: f64) -> Value {
    let mut a = json!({"op": "record", "sources": sources(o), "to": if o.onto { "timeline" } else { "bin" }, "rate": rate});
    if !o.timecode_ok.is_empty() {
        a["timecode"] = json!(o.timecode_ok)
    }
    a
}
fn capture(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    if !Section::new(tr("capture.title")).addr("app/capture").persist("app/capture").closed(true).show(ui).open {
        s.win.outside.devices_seen = None;
        return;
    }
    if !s.app.doors.open(Door::Capture) {
        line(ui, "capture.off", tr("capture.off").text, t.text_3);
        return ui.space(6.0);
    }
    if live_grading(s) {
        live_on(ui, s)
    }
    let batch = crate::cards::batch(ui, s);
    if recording(s) {
        if due(&mut s.win.outside.capture_seen) {
            ask(s, ui, "capture", json!({"op": "state"}))
        }
        let secs = s.app.engine.capture.status().seconds;
        let text = format!("{:02}:{:02}", secs as u64 / 60, secs as u64 % 60);
        line(ui, "capture.time", &text, t.err);
        ui.row(28.0, |ui| {
            ui.space(10.0);
            // (of a batch one place would end, and the next begin: the batch is ended above)
            if batch {
                return;
            }
            if Button::new(tr("capture.stop")).show(ui).clicked {
                ask(s, ui, "capture", json!({"op": "stop"}))
            }
            if Button::new(tr("capture.cancel")).ghost().show(ui).clicked {
                ask(s, ui, "capture", json!({"op": "cancel"}))
            }
        });
        for x in s.app.engine.capture.status().sources {
            let lost = if x.lost > 0 { format!(" · −{}", x.lost) } else { String::new() };
            line(ui, &format!("capture.{}", x.source), &format!("{} · {}{lost}", x.source, x.frames), if x.lost > 0 { t.warn } else { t.text_2 })
        }
        ui.repaint_after(0.5);
        return ui.space(6.0);
    }
    if batch {
        return ui.space(6.0);
    }
    if due(&mut s.win.outside.devices_seen) {
        ask(s, ui, "capture", json!({"op": "devices"}))
    }
    let d = s.win.outside.devices.clone();
    let mut all: Vec<(String, String)> = vec![];
    for k in ["screens", "windows", "cameras"] {
        for x in d[k].as_array().into_iter().flatten() {
            all.push((x["id"].as_str().unwrap_or("").into(), x["name"].as_str().unwrap_or("").into()))
        }
    }
    all.push(("microphone".into(), tr("capture.mic").text.into()));
    all.push(("system".into(), tr("capture.system").text.into()));
    for (id, name) in &all {
        ui.row(24.0, |ui| {
            ui.space(10.0);
            let mut on = s.win.outside.chosen.contains(id);
            if Checkbox::new(Caption::keyed(&format!("source.{id}"), name)).show(ui, &mut on).clicked {
                if on { s.win.outside.chosen.insert(id.clone()); } else { s.win.outside.chosen.remove(id); }
            }
        });
    }
    ui.row(24.0, |ui| {
        ui.space(10.0);
        Checkbox::new(tr("capture.to")).show(ui, &mut s.win.outside.onto);
    });
    timecode(ui, s);
    let one = one_camera(&s.win.outside);
    crate::cards::ui(ui, s, one.as_deref());
    for (what, state, key) in [("screen", d["allowed"]["screen"] == true, "capture.ask_screen"), ("camera", d["allowed"]["camera"] == "granted", "capture.ask_camera")] {
        if !state {
            ui.row(26.0, |ui| {
                ui.space(10.0);
                if Button::new(tr(key)).ghost().show(ui).clicked && !s.driven {
                    ask(s, ui, "capture", json!({"op": "allow", "what": what}));
                    s.win.outside.devices_seen = None
                }
            });
        }
    }
    let why = s.win.outside.chosen.is_empty().then(|| tr("capture.none").text);
    ui.row(28.0, |ui| {
        ui.space(10.0);
        if Button::new(tr("capture.go")).unavailable(why).show(ui).clicked && !s.driven {
            begin(s, ui)
        }
    });
    if !live_grading(s) {
        live_off(ui, s)
    }
    ui.space(6.0);
}
/// A name and what goes beside it, in a row of the section.
pub(crate) fn beside(ui: &mut Ui, name: &str) -> pn_base::Rect {
    let t = ui.theme;
    let r = ui.alloc_fill(28.0);
    ui.draw.text_elided(rect(r.x + 10.0, r.y, 104.0, r.h), name, T11, t.text_2, Align::Left, Elide::End);
    rect(r.x + 118.0, r.y + 3.0, (r.w - 128.0).max(60.0), 22.0)
}
/// The time code of the first frame of what is recorded; empty is the clock. The command says what it takes, when it is typed (a time code that this rate
/// does not have is refused there, with why), and the field keeps what it took.
fn timecode(ui: &mut Ui, s: &mut Session) {
    let at = beside(ui, tr("capture.timecode").text);
    let mut tc = std::mem::take(&mut s.win.outside.timecode);
    let f = TextField::new(Caption::keyed("timecode", tr("capture.timecode").text)).placeholder(tr("capture.clock").text).held().at(at).show(ui, &mut tc);
    s.win.outside.timecode = tc;
    let typed = s.win.outside.timecode.trim().to_string();
    if f.cancelled {
        s.win.outside.timecode = s.win.outside.timecode_ok.clone()
    } else if f.ended && typed.is_empty() {
        s.win.outside.timecode_ok.clear()
    } else if f.ended && typed != s.win.outside.timecode_ok {
        let a = json!({"op": "record", "dry_run": true, "rate": rate(s), "timecode": typed});
        if s.run(ui, "capture", a).is_some() {
            s.win.outside.timecode_ok = typed
        }
    }
}
/// The heard input and the button that begins a live grade of the camera that is ticked.
fn live_off(ui: &mut Ui, s: &mut Session) {
    heard(ui, s, None);
    let why = one_camera(&s.win.outside).is_none().then(|| tr("livegrade.one").text);
    let name = ui.cmds.label(LIVE);
    ui.row(28.0, |ui| {
        ui.space(10.0);
        if Button::new(Caption::keyed("live_grade", &name)).icon("wheel").unavailable(why).show(ui).clicked && !s.driven {
            live_grade(s, ui)
        }
    });
}
/// Which input a live grade hears: one that the person names, or none. While it goes on (`on`: whether an input is heard), a choice is heard at once, and
/// what is shown is what is heard.
fn heard(ui: &mut Ui, s: &mut Session, on: Option<bool>) {
    let d = &s.win.outside.devices;
    let mut items = vec![Choice::new("", tr("livegrade.none").text)];
    let mics: Vec<(String, String)> = d["microphones"].as_array().into_iter().flatten().map(|m| (m["uid"].as_str().unwrap_or("").to_string(), m["name"].as_str().unwrap_or("").to_string())).filter(|m| !m.0.is_empty()).collect();
    items.extend(mics.iter().map(|m| Choice::new(&m.0, &m.1)));
    let mut i = items.iter().position(|c| c.key == s.win.outside.heard).filter(|_| on != Some(false)).unwrap_or(0);
    let at = beside(ui, tr("livegrade.heard").text);
    if Dropdown::new(Caption::keyed("live_grade.heard", tr("livegrade.heard").text), &items).at(at).show(ui, &mut i).changed {
        s.win.outside.heard = items[i].key.to_string();
        if on.is_some() && !s.driven {
            let a = if s.win.outside.heard.is_empty() { json!({"op": "live_grade", "action": "hear", "on": false}) } else { json!({"op": "live_grade", "action": "hear", "device": s.win.outside.heard}) };
            ask(s, ui, "capture", a)
        }
    }
}
/// A live grade that goes on: what it shows, freeze, a snapshot, what it hears, and its end. Its clip is graded on the timeline Live grade like any.
fn live_on(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    let Some(st) = s.app.engine.live_in.status() else { return };
    let cams = s.win.outside.devices["cameras"].clone();
    let name = cams.as_array().into_iter().flatten().find(|c| c["id"] == st.source.as_str()).and_then(|c| c["name"].as_str()).unwrap_or(&st.source).to_string();
    let time = format!("{:02}:{:02}", st.seconds / 60, st.seconds % 60);
    line(ui, "livegrade.on", &trf("livegrade.on", &[("name", &name), ("time", &time)]), t.accent);
    ui.row(28.0, |ui| {
        ui.space(10.0);
        let mut frozen = st.frozen;
        if Checkbox::new(Caption::keyed("live_grade.freeze", tr("livegrade.freeze").text)).show(ui, &mut frozen).clicked {
            ask(s, ui, "capture", json!({"op": "live_grade", "action": "freeze", "on": frozen}))
        }
        if Button::new(Caption::keyed("live_grade.snapshot", tr("livegrade.snapshot").text)).ghost().show(ui).clicked {
            ask(s, ui, "capture", json!({"op": "live_grade", "action": "snapshot"}))
        }
        if Button::new(Caption::keyed("live_grade.lut", tr("livegrade.lut").text)).ghost().show(ui).clicked {
            let p = SavePanel { title: tr("livegrade.lut").text.trim_end_matches('…').into(), name: "Live.cube".into(), extensions: vec!["cube".into()], ..Default::default() };
            s.win.outside.lut = Some(ui.plat.save_panel(p));
            ui.repaint_after(0.1)
        }
        if Button::new(Caption::keyed("live_grade.end", tr("livegrade.end").text)).show(ui).clicked && !s.driven {
            ask(s, ui, "capture", json!({"op": "live_grade", "action": "stop"}))
        }
    });
    if let Some(p) = s.win.outside.lut.take() {
        match p.poll() {
            Some(Some(f)) => ask(s, ui, "capture", json!({"op": "live_grade", "action": "lut", "path": f, "overwrite": true})),
            Some(None) => {}
            None => {
                s.win.outside.lut = Some(p);
                ui.repaint_after(0.1)
            }
        }
    }
    if !st.ended.is_empty() {
        line(ui, "livegrade.ended", &crate::said::told(&st.ended), t.err)
    }
    heard(ui, s, Some(st.heard));
    ui.repaint_after(1.0);
}
fn away(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    if !Section::new(tr("away.title")).addr("app/away").persist("app/away").closed(true).show(ui).open {
        return;
    }
    let on = s.app.doors.open(Door::Remote);
    if !on {
        line(ui, "away.off", tr("away.off").text, t.text_3);
        // (what is paired is seen, and taken off, while nothing is open to it)
        if due(&mut s.win.outside.away_seen) {
            ask(s, ui, "remote", json!({"op": "state"}))
        }
    }
    let o = s.win.outside.away.clone();
    for (key, k) in [("away.address", "url"), ("away.print", "fingerprint")] {
        if let Some(v) = o[k].as_str() {
            crate::bars::pair(ui, tr(key).text, v)
        }
    }
    let waiting: Vec<Value> = o["waiting"].as_array().cloned().unwrap_or_default();
    let waiting = if on { waiting } else { vec![] };
    for w in &waiting {
        let name = w["name"].as_str().unwrap_or("");
        // (all of it is read: where the key goes stands in it)
        let text = waits_words(w);
        let h = ui.draw.text.wrap(&text, T11, ui.avail().w - 38.0).height;
        let r = ui.alloc_fill((h + 10.0).max(26.0));
        let mut b = rect(r.x + 10.0, r.y, r.w - 16.0, r.h);
        let x = b.cut_r(22.0);
        let no = trf("away.refuse", &[("name", name)]);
        if IconButton::new("close", Caption::keyed(&format!("refuse.{}", w["request"].as_str().unwrap_or("")), &no)).at(rect(x.x, x.y + 2.0, 22.0, 22.0)).show(ui).clicked && !s.driven {
            ask(s, ui, "remote", json!({"op": "refuse", "request": w["request"]}))
        }
        Label::new(&text).wrap(0).color(t.warn).at(rect(b.x, b.y + 5.0, b.w, h)).show(ui);
        ui.node(pn_ui::prelude::Id::NONE, ("waits", name), r, Role::Row, &text, |_| {});
    }
    if waiting.len() > 1 {
        ui.row(28.0, |ui| {
            ui.space(10.0);
            if Button::new(tr("away.refuse_all")).ghost().show(ui).clicked && !s.driven {
                waiting.iter().for_each(|w| ask(s, ui, "remote", json!({"op": "refuse", "request": w["request"]})))
            }
        });
    }
    // (one that nobody paired in time is not there any more)
    if !waiting.is_empty() && due(&mut s.win.outside.away_seen) {
        ask(s, ui, "remote", json!({"op": "state"}))
    }
    if !waiting.is_empty() {
        let field = ui.alloc_fill(32.0);
        let enter = ui.input.peek_key().is_some_and(|k| k.key == Key::Enter);
        let mut code = std::mem::take(&mut s.win.outside.code);
        // (the code that a device shows pairs it with the person's rights: typed by them, read by nobody else)
        let f = TextField::new(Caption::keyed("pair-code", tr("away.code").text)).placeholder(tr("away.code").text).secret().at(field.inset2(10.0, 5.0)).show(ui, &mut code);
        let go = f.ended && enter && !code.trim().is_empty();
        s.win.outside.code = code;
        for (key, more) in [("away.edit", false), ("away.more", true)] {
            // (all of it is read)
            let w = ui.avail().w - 20.0;
            let h = Checkbox::height(ui, tr(key).text, w);
            let r = ui.alloc_fill(h + 2.0);
            let o = &mut s.win.outside;
            Checkbox::new(tr(key)).wrap(w).at(rect(r.x + 10.0, r.y + 1.0, w, h)).show(ui, if more { &mut o.more } else { &mut o.edit });
        }
        if go && !s.driven {
            let mut scopes = vec!["read"];
            if s.win.outside.edit {
                scopes.push("edit")
            }
            if s.win.outside.more {
                scopes.extend(["render", "files", "delete"])
            }
            ask(s, ui, "remote", json!({"op": "approve", "code": s.win.outside.code, "scopes": scopes}))
        }
    }
    for d in o["devices"].as_array().into_iter().flatten() {
        let name = d["name"].as_str().unwrap_or("").trim_start_matches("remote ").to_string();
        let scopes = d["scopes"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
        let r = ui.alloc_fill(26.0);
        let mut b = rect(r.x + 10.0, r.y, r.w - 16.0, r.h);
        let x = b.cut_r(22.0);
        let no = trf("away.forget", &[("name", &name)]);
        if IconButton::new("trash", Caption::keyed(&format!("forget.{}", d["device"].as_str().unwrap_or("")), &no)).at(x).show(ui).clicked && !s.driven {
            ask(s, ui, "remote", json!({"op": "forget", "device": d["device"]}))
        }
        ui.draw.text_elided(b, &format!("{name} · {scopes}"), T11, t.text_1, Align::Left, Elide::End);
        ui.node(pn_ui::prelude::Id::NONE, ("device", &*name), r, Role::Row, &name, |n| {
            n.value(scopes.clone());
        });
    }
    ui.space(6.0);
}
fn hooks(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    if !Section::new(tr("hooks.title")).addr("app/hooks").persist("app/hooks").closed(true).show(ui).open {
        s.win.outside.hooks_seen = None;
        return;
    }
    if due(&mut s.win.outside.hooks_seen) {
        ask(s, ui, "hook", json!({"op": "list"}))
    }
    let on = s.app.doors.open(Door::Hooks);
    if !on {
        line(ui, "hooks.off", tr("hooks.off").text, t.text_3)
    }
    let list: Vec<Value> = s.win.outside.hooks["hooks"].as_array().cloned().unwrap_or_default();
    if list.is_empty() {
        line(ui, "hooks.none", tr("hooks.none").text, t.text_3)
    }
    let running = s.app.hooks.running();
    for (i, h) in list.iter().enumerate() {
        let name = h["name"].as_str().unwrap_or("").to_string();
        let does = h["does"].as_str().unwrap_or("");
        let key = key_of(h["url"].as_str().unwrap_or(""));
        let events = h["on"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
        ui.scope(("hook", i), |ui| {
            let r = ui.alloc_fill(26.0);
            let mut b = rect(r.x + 10.0, r.y, r.w - 16.0, r.h);
            let x = b.cut_r(22.0);
            let no = trf("hooks.remove", &[("name", &name)]);
            if IconButton::new("trash", Caption::keyed("remove", &no)).at(x).show(ui).clicked {
                ask(s, ui, "hook", json!({"op": "remove", "name": name}))
            }
            if running.contains(&name) {
                let x = b.cut_r(22.0);
                let stop = trf("hooks.stop", &[("name", &name)]);
                if IconButton::new("stop", Caption::keyed("stop", &stop)).at(x).show(ui).clicked && !s.driven {
                    ask(s, ui, "hook", json!({"op": "stop", "name": name}))
                }
            } else if on && h["runs"] == true {
                let x = b.cut_r(22.0);
                let go = trf("hooks.test", &[("name", &name)]);
                if IconButton::new("play", Caption::keyed("test", &go)).at(x).show(ui).clicked && !s.driven {
                    ask(s, ui, "hook", json!({"op": "test", "name": name}))
                }
            }
            ui.draw.text_elided(b, &pn_base::plain::line(&name), T11, t.text_1, Align::Left, Elide::End);
            let id = ui.make_id("row");
            ui.node(id, "row", r, Role::Row, &name, |n| {
                n.value(if key.is_empty() { does.to_string() } else { does.replace(&key, "/…") });
            });
            match key.is_empty() {
                true => line(ui, "does", &format!("{events}: {does}"), t.text_2),
                false => secret_line(ui, "does", &name, &format!("{events}: {does}"), &key, t.text_2),
            }
            // (for which renders is part of what is found good)
            if events.contains("render.") {
                let all = h["all_jobs"] == true;
                line(ui, "for", tr(if all { "hooks.all" } else { "hooks.named" }).text, if all && h["runs"] != true { t.warn } else { t.text_2 });
                if events.contains("project.") {
                    line(ui, "projects", tr("hooks.projects").text, t.text_2)
                }
            }
            if h["runs"] != true {
                line(ui, "not", tr("hooks.not").text, t.warn);
                // what the person finds good is what they have read here (its hash goes with the answer)
                if let Some(text) = h["text"].as_str() {
                    line(ui, "text", &pn_base::plain::shown(text), t.text_1)
                }
                let a = ui.alloc_fill(28.0);
                let o = Button::new(Caption::keyed("good", tr("hooks.good").text)).small().at(rect(a.x + 10.0, a.y + 3.0, 110.0, 22.0)).show(ui);
                ui.tooltip(&o, tr("hooks.good").text, None, Some(tr("hooks.why").text));
                if o.clicked && !s.driven {
                    ask(s, ui, "hook", json!({"op": "review", "name": name, "hash": h["hash"]}))
                }
            }
        });
    }
    let taken: Vec<&str> = list.iter().filter_map(|h| h["name"].as_str()).collect();
    ui.scope("new_hook", |ui| new_hook(ui, s, &taken));
    ui.space(6.0);
}
/// The person makes a hook: what they choose here is theirs, and needs no review.
fn new_hook(ui: &mut Ui, s: &mut Session, taken: &[&str]) {
    use pn_commands::hooks::{EVENTS, KINDS, sounds};
    let t = ui.theme;
    line(ui, "title", tr("hooks.new").text, t.text_2);
    let mut n = s.win.outside.new_hook.clone();
    let words = |keys: &[&'static str]| keys.iter().map(|k| Choice::new(k, tr(k).text)).collect::<Vec<_>>();
    let at = beside(ui, tr("hooks.name").text);
    TextField::new(Caption::keyed("name", tr("hooks.name").text)).at(at).show(ui, &mut n.name);
    let at = beside(ui, tr("hooks.when").text);
    let when = words(&["hooks.before", "hooks.after", "hooks.fails", "hooks.cancelled", "hooks.opened", "hooks.saved"]);
    Dropdown::new(Caption::keyed("when", tr("hooks.when").text), &when).at(at).show(ui, &mut n.when);
    let at = beside(ui, tr("hooks.kind").text);
    let kinds = words(&["hooks.notify", "hooks.sound", "hooks.script", "hooks.web"]);
    Dropdown::new(Caption::keyed("kind", tr("hooks.kind").text), &kinds).at(at).show(ui, &mut n.kind);
    let (kind, event) = (KINDS[n.kind.min(KINDS.len() - 1)], EVENTS[n.when.min(EVENTS.len() - 1)]);
    let tones = if kind == "sound" { sounds() } else { vec![] };
    match kind {
        "sound" => {
            let at = beside(ui, tr("hooks.tone").text);
            let all: Vec<Choice> = tones.iter().map(|x| Choice::new(x, x)).collect();
            Dropdown::new(Caption::keyed("sound", tr("hooks.tone").text), &all).at(at).show(ui, &mut n.sound);
        }
        "script" => {
            let at = beside(ui, tr("hooks.file").text);
            let name = if n.path.is_empty() { format!("{}…", tr("hooks.choose").text) } else { pn_base::plain::line(pn_base::file_name(&n.path)) };
            let o = Button::new(Caption::keyed("choose", &name)).ghost().at(at).show(ui);
            if !n.path.is_empty() {
                ui.tooltip(&o, &pn_base::plain::line(&n.path), None, None)
            }
            // (not by the hand of an agent: which program runs is the person's to say)
            if o.clicked && !s.driven {
                s.win.outside.hook_file = Some(ui.plat.open_panel(OpenPanel::file().title(tr("hooks.choose").text)))
            }
        }
        "webhook" => {
            let at = beside(ui, tr("hooks.url").text);
            TextField::new(Caption::keyed("url", tr("hooks.url").text)).placeholder("https://").secret().at(at).show(ui, &mut n.url);
        }
        _ => {}
    }
    if let Some(p) = s.win.outside.hook_file.take() {
        match p.poll() {
            Some(f) => {
                if let Some(f) = f.first() {
                    n.path = f.to_string_lossy().into_owned()
                }
            }
            None => {
                s.win.outside.hook_file = Some(p);
                ui.repaint_after(0.1)
            }
        }
    }
    let render = event.starts_with("render.");
    if render {
        ui.row(24.0, |ui| {
            ui.space(10.0);
            Checkbox::new(tr("hooks.all")).show(ui, &mut n.all);
        });
    }
    let name = n.name.trim().to_string();
    let why = match kind {
        _ if name.is_empty() => Some("hooks.need_name"),
        _ if taken.contains(&&*name) => Some("hooks.taken"),
        "script" if n.path.is_empty() => Some("hooks.need_file"),
        "webhook" if n.url.trim().is_empty() => Some("hooks.need_url"),
        _ => None,
    };
    let mut go = false;
    ui.row(28.0, |ui| {
        ui.space(10.0);
        go = Button::new(tr("hooks.add")).unavailable(why.map(|w| tr(w).text)).show(ui).clicked && why.is_none() && !s.driven
    });
    // (the list above is a moment old: one that somebody has made meanwhile is not changed from here)
    if go && pn_commands::hooks::all().is_ok_and(|l| l.iter().any(|h| h.name == name)) {
        go = false;
        s.win.outside.hooks_seen = None;
        s.toast(ui, Toast::new(ToastKind::Warn, tr("hooks.taken").text))
    }
    if go {
        // (all of it: nothing is left to what stands there under this name)
        let new = pn_commands::hooks::Hook::default();
        let mut a = json!({"op": "set", "name": name, "kind": kind, "on": [event], "all_jobs": n.all && render, "args": [], "timeout": new.timeout, "retries": new.retries});
        match kind {
            "script" => a["path"] = json!(n.path),
            "webhook" => a["url"] = json!(n.url.trim()),
            "sound" => a["sound"] = json!(tones.get(n.sound)),
            _ => {}
        }
        ask(s, ui, "hook", a)
    }
    if n != s.win.outside.new_hook {
        s.win.outside.new_hook = n;
        ui.relayout()
    }
}
/// The lines of a script in which something is not seen, or changes how the rest is read: their numbers, with it written out. (The end of a line as Windows writes it is none.)
fn hides(text: &str) -> Vec<(usize, String)> {
    if !text.chars().any(pn_base::plain::hidden) {
        return vec![];
    }
    const LINES: usize = 20;
    let hidden = |l: &str| l.chars().position(pn_base::plain::hidden);
    let mut v: Vec<(usize, String)> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .enumerate()
        .filter_map(|(i, l)| hidden(l).map(|at| (i + 1, pn_base::plain::shown(&l.chars().skip(at.saturating_sub(80)).take(400).collect::<String>()))))
        .take(LINES + 1)
        .collect();
    if v.len() > LINES {
        v[LINES].1 = "…".into()
    }
    v
}
fn scripts(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    if !Section::new(tr("script.title")).addr("app/scripts").persist("app/scripts").closed(true).show(ui).open {
        s.win.outside.scripts_seen = None;
        return;
    }
    if due(&mut s.win.outside.scripts_seen) {
        ask(s, ui, "script", json!({"op": "list"}))
    }
    if !s.app.doors.open(Door::Scripts) {
        line(ui, "script.off", tr("script.off").text, t.text_3);
    }
    let why = if s.app.doors.open(Door::Scripts) { None } else { Some(tr("script.off").text) };
    // the console
    let langs = [Choice::new("javascript", "JavaScript"), Choice::new("python", "Python")];
    let r = ui.alloc_fill(28.0).inset2(10.0, 3.0);
    let mut lang = s.win.outside.lang;
    Dropdown::new(Caption::keyed("lang", tr("script.lang").text), &langs).at(r).show(ui, &mut lang);
    s.win.outside.lang = lang;
    let mut text = std::mem::take(&mut s.win.outside.text);
    TextField::new(Caption::keyed("code", tr("script.code").text)).multiline(4.0, 16.0).placeholder("pounce.project_get()").show(ui, &mut text);
    s.win.outside.text = text;
    // what is read here is what runs: what cannot be seen in it is said, before it is run
    let hides = hides(&s.win.outside.text);
    if !hides.is_empty() {
        line(ui, "hides", tr("script.hides").text, t.warn);
        for (n, l) in &hides {
            line(ui, &format!("hides.{n}"), &format!("{n}: {l}"), t.text_1)
        }
    }
    let running = s.win.outside.running;
    ui.row(28.0, |ui| {
        ui.space(10.0);
        if running {
            if Button::new(tr("script.stop")).show(ui).clicked && !s.driven {
                s.app.scripts.stop(None, &|_| true);
            }
            let (r, text) = (ui.alloc_fill(22.0), tr("script.running").text);
            ui.draw.text_in(r, text, T11, t.text_3, Align::Left);
        } else if Button::new(tr("script.run")).unavailable(why).show(ui).clicked && !s.driven && !s.win.outside.text.trim().is_empty() {
            s.win.outside.lines.lock().clear();
            s.win.outside.running = true;
            let a = json!({"op": "run", "lang": langs[s.win.outside.lang].key, "code": s.win.outside.text});
            ask(s, ui, "script", a)
        }
    });
    // whatever runs, whoever has begun it, is seen here until it is over, and is stopped here (what runs in the console alone is by its own Stop)
    let (all, deaf) = (s.app.scripts.list(), s.app.scripts.go_on());
    for (n, name) in all.iter().filter(|r| deaf.contains(r) || !(running && all.len() == 1)) {
        let goes_on = deaf.iter().any(|d| d.0 == *n);
        line(ui, &format!("goes_on.{n}"), &trf(if goes_on { "script.goes_on" } else { "script.runs" }, &[("name", &pn_base::plain::line(name))]), if goes_on { t.warn } else { t.text_2 });
        ui.row(28.0, |ui| {
            ui.space(10.0);
            if Button::new(Caption::keyed(&format!("end.{n}"), tr("script.stop").text)).small().show(ui).clicked && !s.driven {
                ask(s, ui, "script", json!({"op": "stop", "run": n}))
            }
        });
    }
    let lines = s.win.outside.lines.lock().clone();
    let from = lines.len().saturating_sub(60);
    for (i, l) in lines[from..].iter().enumerate() {
        let c = if l.starts_with("! ") { t.err } else if l.starts_with("= ") { t.text_1 } else { t.text_2 };
        line(ui, &format!("out.{i}"), &pn_base::plain::shown(l), c)
    }
    let field = ui.alloc_fill(32.0);
    let enter = ui.input.peek_key().is_some_and(|k| k.key == Key::Enter);
    let mut name = std::mem::take(&mut s.win.outside.name);
    let f = TextField::new(Caption::keyed("script-name", tr("script.name").text)).placeholder(tr("script.name").text).at(field.inset2(10.0, 5.0)).show(ui, &mut name);
    s.win.outside.name = name;
    if f.ended && enter && !s.driven && !s.win.outside.name.trim().is_empty() && !s.win.outside.text.trim().is_empty() {
        let o = &s.win.outside;
        let a = json!({"op": "save", "name": o.name.trim(), "lang": langs[o.lang].key, "code": o.text});
        ask(s, ui, "script", a)
    }
    let list: Vec<Value> = s.win.outside.scripts["scripts"].as_array().cloned().unwrap_or_default();
    for (i, k) in list.iter().enumerate() {
        let Some(name) = k["name"].as_str().map(str::to_string) else { continue };
        ui.scope(("script", i), |ui| {
            let r = ui.alloc_fill(26.0);
            let mut b = rect(r.x + 10.0, r.y, r.w - 16.0, r.h);
            let x = b.cut_r(22.0);
            let no = trf("script.remove", &[("name", &name)]);
            if IconButton::new("trash", Caption::keyed("remove", &no)).at(x).show(ui).clicked {
                ask(s, ui, "script", json!({"op": "remove", "name": name}))
            }
            let x = b.cut_r(22.0);
            let go = trf("script.play", &[("name", &name)]);
            // one that nobody reviewed is shown first: what is run from the console is the person's word for it
            let seen = k["reviewed"] == true;
            let key = if seen { "play" } else { "external" };
            let show = trf("script.open", &[("name", &name)]);
            if IconButton::new(key, Caption::keyed("play", if seen { &go } else { &show })).at(x).show(ui).clicked && !s.driven {
                if seen && why.is_none() && !s.win.outside.running {
                    s.win.outside.lines.lock().clear();
                    s.win.outside.running = true;
                    ask(s, ui, "script", json!({"op": "run", "name": name}))
                } else {
                    ask(s, ui, "script", json!({"op": "get", "name": name}))
                }
            }
            let hit = ui.make_id("row");
            let o = ui.interact(b, hit, Sense::CLICK);
            if o.clicked {
                ask(s, ui, "script", json!({"op": "get", "name": name}))
            }
            let note = if seen { k["lang"].as_str().unwrap_or("").to_string() } else { format!("{} · {}", k["lang"].as_str().unwrap_or(""), tr("script.not").text) };
            ui.draw.text_elided(b, &format!("{} · {note}", pn_base::plain::line(&name)), T11, if seen { t.text_1 } else { t.warn }, Align::Left, Elide::End);
            ui.node(hit, "row", r, Role::Row, &name, |n| {
                n.value(note.clone());
            });
        });
    }
    // those that come with Pounce: a click puts one into the console
    line(ui, "script.examples", tr("script.examples").text, t.text_2);
    for (name, lang, _) in pn_commands::scripts::EXAMPLES {
        let r = ui.alloc_fill(24.0);
        let b = rect(r.x + 10.0, r.y, r.w - 16.0, r.h);
        let hit = ui.make_id(("example", name));
        let o = ui.interact(b, hit, Sense::CLICK);
        if o.clicked {
            ask(s, ui, "script", json!({"op": "get", "name": name}))
        }
        let note = langs.iter().find(|l| l.key == lang.id()).map_or("", |l| l.text);
        ui.draw.text_elided(b, &format!("{name} · {note}"), T11, t.promote_if(t.text_2, o.hovered), Align::Left, Elide::End);
        ui.node(hit, ("example", name), r, Role::Row, name, |n| {
            n.value(note);
        });
    }
    ui.space(6.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_hides_in_a_script() {
        assert!(hides("x = 1\r\nprint('调色 é')\t\r\n").is_empty());
        assert_eq!(hides("a\nb = 1 # \u{202e}x\r\n"), [(2, "b = 1 # [U+202E]x".to_string())]);
        // (a line of its own for Python, and for JavaScript)
        assert_eq!(hides("# fine\rimport os"), [(1, "# fine[U+000D]import os".to_string())]);
        assert_eq!(hides("// fine\u{2028}x()")[0].1, "// fine[U+2028]x()");
        let long = format!("{}\u{200b}{}", "x".repeat(9000), "y".repeat(9000));
        assert!(hides(&long)[0].1.contains("[U+200B]") && hides(&long)[0].1.len() < 600);
        let many = hides(&"\u{200b}\n".repeat(90));
        assert_eq!((many.len(), &*many[20].1), (21, "…"));
    }
    /// The time code that the field took goes to the recording; what is still typed and was refused does not, nor anything while the field is empty.
    #[test]
    fn the_time_code_that_was_taken_goes_to_the_recording() {
        let mut o = Outside::default();
        o.chosen.insert("camera:stick".into());
        assert!(record_args(&o, 25.0).get("timecode").is_none(), "empty: the clock, as the command has it");
        (o.timecode, o.timecode_ok) = ("01:00:00;00".into(), "01:00:00:00".into());
        let a = record_args(&o, 25.0);
        assert_eq!((a["timecode"].as_str(), a["rate"].as_f64(), a["sources"][0].as_str()), (Some("01:00:00:00"), Some(25.0), Some("camera:stick")), "{a}");
    }
}
