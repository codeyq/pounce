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
    ("away.edit", "It may edit", "允许编辑"),
    ("away.more", "It may also render, write files and delete", "允许渲染、写入文件和删除"),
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
    ("link.long", "A link asked for {name}, which is too long to be shown here: run it yourself", "链接请求运行 {name}，内容过长，无法在此显示：请自行运行"),
    ("link.title", "A link asks Pounce to do this", "一个链接要求 Pounce 执行此操作"),
    ("link.do", "Allow", "允许"),
    ("link.off", "Links are off", "链接已关闭"),
    ("link.more", "Another link asked for something and was not done: open it again when you want it", "另一个链接也提出了请求，未执行；需要时请重新打开它"),
    ("link.bad", "This link is not understood", "无法识别此链接"),
];
type Answer = (&'static str, Value, std::result::Result<Value, String>);
#[derive(Default)]
pub struct Outside {
    done: Arc<Mutex<Vec<Answer>>>,
    away: Value,
    away_seen: Option<Instant>,
    /// Something about what is open is another.
    stale: Arc<std::sync::atomic::AtomicBool>,
    code: String,
    edit: bool,
    more: bool,
    hooks: Value,
    hooks_seen: Option<Instant>,
    log_seen: u64,
    scripts: Value,
    scripts_seen: Option<Instant>,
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
    /// What the person had typed and chosen here before an agent operated the window.
    before: Option<Drafts>,
}
/// How long no link is asked about after two were refused.
const LINK_REST: std::time::Duration = std::time::Duration::from_secs(60);
/// What is typed and chosen here, and becomes something by the person's next press: a script in the console, the code and the rights of a device, what is recorded.
type Drafts = (String, bool, bool, usize, String, String, std::collections::BTreeSet<String>, bool);
impl Outside {
    fn drafts(&self) -> Drafts {
        (self.code.clone(), self.edit, self.more, self.lang, self.text.clone(), self.name.clone(), self.chosen.clone(), self.onto)
    }
    /// What an agent has put here is gone with the person's next key or press (`Ui::hand_ends`), also what it has taken over itself.
    pub fn by_hand(&mut self, hand: bool, ends: bool) {
        match self.before.take_if(|_| ends) {
            Some(d) => (self.code, self.edit, self.more, self.lang, self.text, self.name, self.chosen, self.onto) = d,
            None if hand && self.before.is_none() => self.before = Some(self.drafts()),
            None => {}
        }
    }
}
fn ask(s: &Session, ui: &Ui, tool: &'static str, args: Value) {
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
        let stale = s.win.outside.stale.clone();
        s.app.doors.listen(move || stale.store(true, std::sync::atomic::Ordering::Release));
        s.win.outside.stale.store(true, std::sync::atomic::Ordering::Release)
    }
    for (title, body) in s.app.hooks.notices() {
        let title = crate::said::error(&title).unwrap_or(title);
        ui.plat.notify(&title, &body)
    }
    let seen = s.win.outside.log_seen;
    if s.app.hooks.count() != seen {
        let log = s.app.hooks.log();
        for r in log.iter().filter(|r| r.n > seen && !r.ok) {
            let why = crate::said::error(&r.error).unwrap_or_else(|| r.error.clone());
            let text = trf("hooks.failed", &[("name", &r.hook), ("why", &why)]);
            s.toast(ui, Toast::new(ToastKind::Warn, text))
        }
        s.win.outside.log_seen = log.last().map_or(seen, |l| l.n)
    }
    ui.cmds.set_on("capture.record", recording(s));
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
                if waits(&o) > waits(&s.win.outside.away) {
                    for w in o["waiting"].as_array().into_iter().flatten().rev().take(1) {
                        let text = trf("away.waits", &[("name", w["name"].as_str().unwrap_or("")), ("from", w["from"].as_str().unwrap_or(""))]);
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
                        if let Some(e) = o["error"].as_str().filter(|e| !e.is_empty()) {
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
            ("capture", "stop", Ok(o)) => {
                recorded(s, ui, &o);
                s.win.outside.capture_seen = None;
                s.win.outside.capture = o;
                ui.relayout()
            }
            ("hook", "list", Ok(o)) => s.win.outside.hooks = o,
            ("script", "list", Ok(o)) => s.win.outside.scripts = o,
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
                    Err(e) => l.push(format!("! {}", crate::said::error(&e).unwrap_or(e))),
                }
                drop(l);
                ui.relayout()
            }
            (tool, _, Err(e)) if op == "state" || op == "list" => logw!("outside", "{tool}: {e}"),
            (tool, _, Err(e)) => s.refused(ui, tool, None, &e),
            (_, "approve", Ok(o)) => {
                s.win.outside.code.clear();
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
                (s.win.outside.hooks_seen, s.win.outside.scripts_seen) = (None, None);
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
fn line(ui: &mut Ui, key: &str, text: &str, c: Color) {
    let w = ui.avail().w - 20.0;
    let h = ui.draw.text.wrap(text, T11, w).height;
    let r = ui.alloc_fill(h + 6.0);
    let r = rect(r.x + 10.0, r.y + 3.0, w, h);
    Label::new(text).wrap(0).color(c).at(r).show(ui);
    ui.node(pn_ui::prelude::Id::NONE, key, r, Role::Text, text, |_| {});
}
fn due(t: &mut Option<Instant>) -> bool {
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
    // what somebody has switched on before is not gone without a word
    let set: Vec<Door> = s.prefs.doors().into_iter().filter(|d| HELD.contains(d) && held(*d)).collect();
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
    for l in o["lost"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        let why = crate::said::error(l).unwrap_or_else(|| l.to_string());
        s.toast(ui, Toast::new(ToastKind::Warn, trf("capture.lost", &[("why", &why)])))
    }
    s.win.outside.told = made
}
fn sources(o: &Outside) -> Vec<String> {
    o.chosen.iter().cloned().collect()
}
/// The command: begins with what is chosen, or ends. (The person's hand alone.)
pub fn run(s: &mut Session, ui: &mut Ui, id: &str) -> bool {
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
fn begin(s: &mut Session, ui: &mut Ui) {
    let o = &s.win.outside;
    let rate = s.seq().map(|q| q.rate).filter(|r| pn_engine::capture::RATES.iter().any(|x| pn_base::FrameRate::new(x.0, x.1) == *r)).map_or(30.0, |r| r.fps());
    let a = json!({"op": "record", "sources": sources(o), "to": if o.onto { "timeline" } else { "bin" }, "rate": rate});
    s.win.outside.capture_seen = None;
    ask(s, ui, "capture", a)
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
    if recording(s) {
        if due(&mut s.win.outside.capture_seen) {
            ask(s, ui, "capture", json!({"op": "state"}))
        }
        let secs = s.app.engine.capture.status().seconds;
        let text = format!("{:02}:{:02}", secs as u64 / 60, secs as u64 % 60);
        line(ui, "capture.time", &text, t.err);
        ui.row(28.0, |ui| {
            ui.space(10.0);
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
    ui.space(6.0);
}
fn away(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    if !Section::new(tr("away.title")).addr("app/away").persist("app/away").closed(true).show(ui).open {
        return;
    }
    if !s.app.doors.open(Door::Remote) {
        line(ui, "away.off", tr("away.off").text, t.text_3);
        return ui.space(6.0);
    }
    let o = s.win.outside.away.clone();
    for (key, k) in [("away.address", "url"), ("away.print", "fingerprint")] {
        if let Some(v) = o[k].as_str() {
            crate::bars::pair(ui, tr(key).text, v)
        }
    }
    let waiting: Vec<Value> = o["waiting"].as_array().cloned().unwrap_or_default();
    for w in &waiting {
        let (name, from) = (w["name"].as_str().unwrap_or(""), w["from"].as_str().unwrap_or(""));
        let r = ui.alloc_fill(26.0);
        let mut b = rect(r.x + 10.0, r.y, r.w - 16.0, r.h);
        let x = b.cut_r(22.0);
        let no = trf("away.refuse", &[("name", name)]);
        if IconButton::new("close", Caption::keyed(&format!("refuse.{}", w["request"].as_str().unwrap_or("")), &no)).at(x).show(ui).clicked && !s.driven {
            ask(s, ui, "remote", json!({"op": "refuse", "request": w["request"]}))
        }
        let text = trf("away.waits", &[("name", name), ("from", from)]);
        ui.draw.text_elided(b, &text, T11, t.warn, Align::Left, Elide::Middle);
        ui.node(pn_ui::prelude::Id::NONE, ("waits", name), r, Role::Row, &text, |_| {});
    }
    // (one that nobody paired in time is not there any more)
    if !waiting.is_empty() && due(&mut s.win.outside.away_seen) {
        ask(s, ui, "remote", json!({"op": "state"}))
    }
    if !waiting.is_empty() {
        let field = ui.alloc_fill(32.0);
        let enter = ui.input.peek_key().is_some_and(|k| k.key == Key::Enter);
        let mut code = std::mem::take(&mut s.win.outside.code);
        let f = TextField::new(Caption::keyed("pair-code", tr("away.code").text)).placeholder(tr("away.code").text).at(field.inset2(10.0, 5.0)).show(ui, &mut code);
        let go = f.ended && enter && !code.trim().is_empty();
        s.win.outside.code = code;
        for (key, more) in [("away.edit", false), ("away.more", true)] {
            ui.row(24.0, |ui| {
                ui.space(10.0);
                let o = &mut s.win.outside;
                Checkbox::new(tr(key)).show(ui, if more { &mut o.more } else { &mut o.edit });
            });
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
    for (i, h) in list.iter().enumerate() {
        let name = h["name"].as_str().unwrap_or("").to_string();
        let does = h["does"].as_str().unwrap_or("");
        let events = h["on"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
        ui.scope(("hook", i), |ui| {
            let r = ui.alloc_fill(26.0);
            let mut b = rect(r.x + 10.0, r.y, r.w - 16.0, r.h);
            let x = b.cut_r(22.0);
            let no = trf("hooks.remove", &[("name", &name)]);
            if IconButton::new("trash", Caption::keyed("remove", &no)).at(x).show(ui).clicked {
                ask(s, ui, "hook", json!({"op": "remove", "name": name}))
            }
            if on && h["runs"] == true {
                let x = b.cut_r(22.0);
                let go = trf("hooks.test", &[("name", &name)]);
                if IconButton::new("play", Caption::keyed("test", &go)).at(x).show(ui).clicked && !s.driven {
                    ask(s, ui, "hook", json!({"op": "test", "name": name}))
                }
            }
            ui.draw.text_elided(b, &name, T11, t.text_1, Align::Left, Elide::End);
            let id = ui.make_id("row");
            ui.node(id, "row", r, Role::Row, &name, |n| {
                n.value(does.to_string());
            });
            line(ui, "does", &format!("{events}: {does}"), t.text_2);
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
    ui.space(6.0);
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
    let running = s.win.outside.running;
    ui.row(28.0, |ui| {
        ui.space(10.0);
        if running {
            if Button::new(tr("script.stop")).show(ui).clicked {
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
    let lines = s.win.outside.lines.lock().clone();
    let from = lines.len().saturating_sub(60);
    for (i, l) in lines[from..].iter().enumerate() {
        let c = if l.starts_with("! ") { t.err } else if l.starts_with("= ") { t.text_1 } else { t.text_2 };
        line(ui, &format!("out.{i}"), l, c)
    }
    let field = ui.alloc_fill(32.0);
    let enter = ui.input.peek_key().is_some_and(|k| k.key == Key::Enter);
    let mut name = std::mem::take(&mut s.win.outside.name);
    let f = TextField::new(Caption::keyed("script-name", tr("script.name").text)).placeholder(tr("script.name").text).at(field.inset2(10.0, 5.0)).show(ui, &mut name);
    s.win.outside.name = name;
    if f.ended && enter && !s.driven && !s.win.outside.name.trim().is_empty() && !s.win.outside.text.trim().is_empty() {
        let o = &s.win.outside;
        let a = json!({"op": "save", "name": o.name.trim(), "lang": langs[o.lang].key, "code": o.text, "overwrite": true});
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
            ui.draw.text_elided(b, &format!("{name} · {note}"), T11, if seen { t.text_1 } else { t.warn }, Align::Left, Elide::End);
            ui.node(hit, "row", r, Role::Row, &name, |n| {
                n.value(note.clone());
            });
        });
    }
    ui.space(6.0);
}
