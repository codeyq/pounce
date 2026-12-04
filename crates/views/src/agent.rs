//! Agents (C-56, G-77): what connected programs do and did, what they may do, requests that wait for an answer, and how to connect one.
use crate::bars::{note, title};
use crate::session::Session;
use crate::win::Pop;
use crate::{files, layout};
use parking_lot::{Condvar, Mutex};
use pn_base::{Rect, Result, anyhow, bail, rect};
use pn_commands::activity::{Gate, Op};
use pn_commands::{App, versions::unix_now};
use pn_ui::i18n::{Entry, pick, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

pub const STRINGS: &[Entry] = &[
    ("agent.name", "Agent", "智能体"),
    ("agent.ready", "Ready", "待命"),
    ("agent.busy", "Busy", "操作中"),
    ("agent.off", "Off", "关"),
    ("agent.approval", "Needs approval", "待批准"),
    ("agent.error", "Not run", "未执行"),
    ("agent.access", "Agent access", "智能体访问"),
    ("agent.connected", "Connected", "已连接"),
    ("agent.nobody", "Nobody is connected", "没有连接"),
    ("agent.runs", "Runs", "操作记录"),
    ("agent.no_runs", "No agent activity", "没有智能体活动"),
    ("agent.connect", "Connect", "连接"),
    ("agent.copy", "Copy", "拷贝"),
    ("agent.copied", "Copied", "已拷贝"),
    ("agent.allow_once", "Allow once", "允许一次"),
    ("agent.allow_session", "Allow for session", "允许本次会话"),
    ("agent.deny", "Deny", "拒绝"),
    ("agent.undo_run", "Undo this run", "撤销此次操作"),
    ("agent.show", "Show", "显示"),
    ("agent.asks", "{who} asks to", "{who} 请求"),
    ("agent.c_interface", "operate the interface", "操作界面"),
    ("agent.c_project", "open or close projects", "打开或关闭项目"),
    ("agent.c_files", "replace a file on disk", "覆盖磁盘上的文件"),
    ("agent.c_settings", "change settings that are yours to decide", "更改须由你决定的设置"),
    ("agent.c_recipe", "run a recipe that nobody has reviewed on this Mac", "运行本机尚未审核的工作流"),
    ("agent.c_plugin", "use a plug-in that nobody has reviewed on this Mac", "使用本机尚未审核的插件"),
    ("agent.plugin", "Plug-in {name} ({id}): {what}", "插件 {name}（{id}）：{what}"),
    ("agent.recipe", "Recipe {name} ({id}, {of}): {steps}", "配方 {name}（{id}，{of}）：{steps}"),
    ("agent.recipe_project", "of this project", "来自此项目"),
    ("agent.recipe_library", "of the library", "来自资料库"),
    ("agent.unlocks", "the lock of {name} is taken off: anybody can read it then", "解除 {name} 的加锁，之后任何人都能读取"),
    ("agent.clears", ": clear the cache in {folder}, {n}", "：清除 {folder} 中的缓存，{n}"),
    ("agent.reach", "An agent may not {what} by operating the interface; its own command asks you", "智能体不能通过操作界面来{what}，须用它自己的命令并征得你同意"),
    ("agent.denied", "Refused by the person at this Mac", "已被本机用户拒绝"),
    ("agent.later_changes", "Changed since then; use History", "之后又有更改，请使用历史"),
    ("agent.others", "Somebody else changed the project in between; use History", "其间有其他人的更改，请使用历史"),
    ("agent.undone", "Undone already", "已经撤销"),
    ("agent.other_project", "It began in another project", "操作始于另一个项目"),
    ("agent.nothing_changed", "It changed nothing", "没有产生更改"),
    ("agent.refused", "{command} not run: {reason}", "{command} 未执行：{reason}"),
    ("agent.n_ops", "{n} operations", "{n} 次操作"),
    ("agent.how_code", "In Terminal:", "在终端中运行："),
    ("agent.how_file", "Add to {file}:", "加入 {file}："),
    ("agent.how_http", "Programs that speak HTTP:", "使用 HTTP 的程序："),
];
/// The MCP server as the interface needs it; implemented by the application.
pub trait Service: Send + Sync {
    /// Name and version of connected programs.
    fn clients(&self) -> Vec<(String, String)>;
    /// Where the server listens, in words; None while it is off.
    fn address(&self) -> Option<String>;
    /// Bearer token of the HTTP endpoint when it runs: (url, token).
    fn http(&self) -> Option<(String, String)>;
    /// Make the server match the settings. Err: why it does not listen.
    fn set(&self, on: bool, http: Option<u16>) -> std::result::Result<(), String>;
}
/// What needs a person's permission (undoable edits do not).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Class {
    /// Playhead, selection, page, view, elements of the interface.
    Interface,
    /// Other projects take the place of this one.
    Project,
    /// A file on disk is replaced.
    Files,
    /// Settings that only the person decides about: asked for every time, whatever the rights say.
    Settings,
    /// A recipe that nobody has reviewed on this Mac: asked for by its name, whatever the rights say.
    Recipe,
    /// A plug-in that nobody has reviewed on this Mac: the same.
    Plugin,
}
impl Class {
    fn words(self) -> &'static str {
        tr(["agent.c_interface", "agent.c_project", "agent.c_files", "agent.c_settings", "agent.c_recipe", "agent.c_plugin"][self as usize]).text
    }
}
/// A call that waits for an answer.
#[derive(Clone, Debug)]
pub struct Request {
    pub id: u64,
    pub client: String,
    pub class: Class,
    /// Command and objects, in the words of the menu.
    pub what: String,
    pub objects: Vec<String>,
    /// It is answered for this call alone: a setting, files that are named.
    pub once: bool,
    /// Same call again is the same request.
    key: u64,
    answer: Option<bool>,
    waiting: bool,
    at: Instant,
}
#[derive(Default)]
struct Inner {
    /// 0 ask, 1 allow, 2 refuse.
    rights: u8,
    requests: Vec<Request>,
    session: HashSet<(String, Class)>,
    /// What was agreed to a moment ago for a call that operates the interface.
    lent: Vec<(String, Class, Instant)>,
    service: Option<Arc<dyn Service>>,
    next: u64,
    problem: Option<String>,
    set: Option<(bool, Option<u16>)>,
    /// Objects touched by the last run, until a person edits something.
    touched: HashSet<String>,
    touched_serial: u64,
    seen: Option<(Instant, bool)>,
}
/// Permissions and requests that wait for an answer; shared with the threads of the agents.
#[derive(Default)]
pub struct Desk {
    m: Mutex<Inner>,
    cv: Condvar,
    waker: Mutex<Waker>,
}
/// How long what was agreed to holds for the gestures and commands that follow from it.
const LENT: Duration = Duration::from_secs(10);
/// How long a call waits for a person before it tells the agent to come back.
const PATIENCE: Duration = Duration::from_secs(25);
impl Desk {
    pub fn set_waker(&self, w: Waker) {
        *self.waker.lock() = w
    }
    pub fn set_service(&self, s: Option<Arc<dyn Service>>) {
        self.m.lock().service = s
    }
    pub fn set_rights(&self, r: u8) {
        let mut m = self.m.lock();
        if m.rights != r {
            m.rights = r;
            drop(m);
            self.cv.notify_all();
        }
    }
    /// Requests that wait, oldest first.
    pub fn waiting(&self) -> Vec<Request> {
        let mut m = self.m.lock();
        m.requests.retain(|r| r.waiting || r.at.elapsed() < Duration::from_secs(300));
        m.requests.iter().filter(|r| r.answer.is_none()).cloned().collect()
    }
    pub fn answer(&self, id: u64, yes: bool, session: bool) {
        let mut m = self.m.lock();
        let Some(r) = m.requests.iter_mut().find(|r| r.id == id) else { return };
        r.answer = Some(yes);
        let grant = (r.client.clone(), r.class);
        // consent to a setting is for this change, consent to replace files for the files that were named
        if yes && session && !r.once {
            m.session.insert(grant);
        }
        drop(m);
        self.cv.notify_all();
    }
    /// Somebody is connected. Looked up once a second.
    pub fn lively(&self) -> bool {
        let mut m = self.m.lock();
        if m.seen.is_none_or(|s| s.0.elapsed() > Duration::from_secs(1)) {
            let v = m.service.clone();
            drop(m);
            let any = v.is_some_and(|v| !v.clients().is_empty());
            m = self.m.lock();
            m.seen = Some((Instant::now(), any));
        }
        m.seen.is_some_and(|s| s.1)
    }
    /// The object was touched by the last run of an agent (badge, C-56).
    pub fn marked(&self, addr: &str) -> bool {
        self.m.lock().touched.contains(addr)
    }
    /// The agent may do what needs this permission without another question.
    pub fn holds(&self, client: &str, class: Class) -> bool {
        self.granted(client, class) || self.lent(client, class)
    }
    fn lent(&self, client: &str, class: Class) -> bool {
        !self.refuses() && self.m.lock().lent.iter().any(|l| l.0 == client && l.1 == class && l.2.elapsed() < LENT)
    }
    /// Asked about every time, whatever the rights say.
    fn always(class: Class) -> bool {
        matches!(class, Class::Settings | Class::Recipe | Class::Plugin)
    }
    /// The settings allow agents everything but settings.
    fn allows(&self) -> bool {
        self.m.lock().rights == 1
    }
    /// The person's settings refuse agents everything that needs permission.
    pub fn refuses(&self) -> bool {
        self.m.lock().rights == 2
    }
    /// Allowed by the settings or for the session: no question will come.
    pub fn granted(&self, client: &str, class: Class) -> bool {
        let m = self.m.lock();
        (m.rights == 1 && !Desk::always(class)) || m.rights != 2 && m.session.contains(&(client.into(), class))
    }
    /// A call that operates the interface was agreed to: what it reaches there a moment later is what was agreed to.
    fn lend(&self, client: &str, class: Class) {
        let mut m = self.m.lock();
        m.lent.retain(|l| l.2.elapsed() < LENT);
        m.lent.push((client.into(), class, Instant::now()));
    }
    /// Blocks until a person answered. Ok = go on.
    fn ask(&self, op: &Op, class: Class, args: &Value, files: &[&str], cancelled: &(dyn Fn() -> bool + Sync)) -> Result<()> {
        let key =
            pn_base::hash64(args.to_string().as_bytes(), pn_base::hash64(format!("{}/{}", op.client, op.tool).as_bytes(), class as u64));
        // what is consented to
        let more = match class {
            Class::Settings => format!(": {}", settings_in(op.tool, args).join(", ")),
            Class::Files | Class::Recipe | Class::Plugin if !files.is_empty() => format!(": {}", files.join(", ")),
            Class::Files if clears(op.tool, args) => {
                let n = pn_base::cache::size();
                trf("agent.clears", &[("folder", &pn_base::cache_dir().to_string_lossy()), ("n", &crate::status::bytes(n.bytes))])
            }
            _ => String::new(),
        };
        let mut m = self.m.lock();
        match m.rights {
            1 if !Desk::always(class) => return Ok(()),
            2 => bail!("{}: this Mac does not allow agents to {}. The person can change it in Settings › Agent.", op.tool, en(class)),
            _ => {}
        }
        let once = Desk::always(class) || !files.is_empty();
        if !once && m.session.contains(&(op.client.clone(), class)) {
            return Ok(());
        }
        let id = match m.requests.iter_mut().find(|r| r.key == key) {
            Some(r) => {
                r.waiting = true;
                r.id
            }
            None => {
                m.next += 1;
                let id = m.next;
                let mut what = if op.op.is_empty() {
                    pick(op.title, op.title_zh).to_string()
                } else {
                    format!("{} · {}", pick(op.title, op.title_zh), op.op)
                };
                what += &more;
                m.requests.push(Request {
                    id,
                    client: op.client.clone(),
                    class,
                    what,
                    objects: op.objects.clone(),
                    once,
                    key,
                    answer: None,
                    waiting: true,
                    at: Instant::now(),
                });
                id
            }
        };
        self.waker.lock().clone().wake();
        let end = Instant::now() + PATIENCE;
        loop {
            let now = Instant::now();
            let rights = m.rights;
            let Some(r) = m.requests.iter_mut().find(|r| r.id == id) else { bail!("the request was withdrawn") };
            match r.answer {
                Some(yes) => {
                    m.requests.retain(|r| r.id != id);
                    pn_base::ensure!(yes, "refused by the person at this Mac; do not try again unless they ask for it");
                    return Ok(());
                }
                None if rights == 1 && !Desk::always(class) => {
                    m.requests.retain(|r| r.id != id);
                    return Ok(());
                }
                None if cancelled() => {
                    m.requests.retain(|r| r.id != id);
                    bail!("cancelled while waiting for approval")
                }
                None if now >= end => {
                    // it stays in the panel; the same call finds the answer later
                    r.waiting = false;
                    bail!(
                        "waiting for approval: the person at this Mac has not answered yet. Say what you want to do, then repeat the same call."
                    )
                }
                None => _ = self.cv.wait_for(&mut m, Duration::from_millis(200)),
            }
        }
    }
}
fn en(c: Class) -> &'static str {
    ["operate the interface", "open or close projects", "replace files on disk", "change settings that belong to the person", "run a recipe that nobody has reviewed on this Mac", "use a plug-in that nobody has reviewed on this Mac"][c as usize]
}
/// Settings of the person that a call would change, as "id = value", also inside of other calls.
fn settings_in(tool: &str, a: &Value) -> Vec<String> {
    let theirs = |k: &str| crate::prefs::find(k.strip_prefix("app.").unwrap_or(k)).is_some_and(|d| d.consent);
    use pn_commands::tools::prefs::change;
    match (tool, a["op"].as_str().unwrap_or("")) {
        ("prefs", "set") | ("ui_control", "set_view") => {
            let v = a["values"].as_object().into_iter().flatten();
            v.filter(|(k, _)| (tool == "prefs" || k.starts_with("app.")) && theirs(k)).map(|(k, v)| change(k.strip_prefix("app.").unwrap_or(k), v)).collect()
        }
        ("prefs", "reset") => a["keys"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|k| theirs(k)).map(|k| {
            let k = k.strip_prefix("app.").unwrap_or(k);
            change(k, &crate::prefs::find(k).map(|d| d.value(&crate::prefs::Prefs::default())).unwrap_or_default())
        }).collect(),
        ("command_run", _) => settings_in(a["id"].as_str().unwrap_or(""), &a["args"]),
        ("batch", _) => a["ops"].as_array().into_iter().flatten().flat_map(|o| settings_in(o["tool"].as_str().unwrap_or(""), &o["args"])).collect(),
        ("macro", "run") => pn_commands::tools::macro_steps(a).iter().flat_map(|(t, a)| settings_in(t, a)).collect(),
        _ => vec![],
    }
}
/// Commands of the interface that put another project in the place of this one, or none.
fn leaves(tool: &str, a: &Value) -> bool {
    let id = a["id"].as_str().unwrap_or("");
    (tool == "command_run" || tool == "ui_control" && a["op"] == "command") && matches!(id, "project.new" | "project.open" | "project.close")
}
/// What the person's interface does for an agent that operates it needs the same permission as the agent's own command.
pub fn reach(s: &mut Session, ui: &mut Ui, class: Class) -> bool {
    let Some(client) = s.app.activity.driver().filter(|_| s.driven) else { return true };
    let ok = s.agent.holds(&client, class);
    if !ok {
        let text = trf("agent.reach", &[("what", class.words())]);
        ui.held_back(text.as_str());
        s.toast(ui, Toast::new(ToastKind::Warn, text));
    }
    ok
}
/// Ejecting through the interface is ejecting: its command, its button, a script that presses it. Clearing the cache is removing files.
fn on_disks(tool: &str, a: &Value) -> bool {
    match tool {
        "command_run" => a["id"] == "media.eject" || a["id"] == "cache.clear",
        "ui_control" => {
            let t = a.to_string().to_ascii_lowercase();
            // (the word: not "rejected")
            t.split(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '_').any(|w| w == "eject" || w == "media.eject") || clears(tool, a)
        }
        _ => false,
    }
}
/// The call clears the cache, whatever it is wrapped in.
fn clears(tool: &str, a: &Value) -> bool {
    let within = |id: &Value, a: &Value| clears(id.as_str().unwrap_or(""), a);
    match tool {
        "batch" => a["ops"].as_array().into_iter().flatten().any(|o| within(&o["tool"], &o["args"])),
        "command_run" => a["id"] == "cache.clear" || within(&a["id"], &a["args"]),
        "ui_control" => {
            let t = a.to_string().to_ascii_lowercase();
            ["cache.clear", "clear cache", "清除缓存"].iter().any(|w| t.contains(w))
        }
        _ => false,
    }
}
/// Everything a call needs permission for; what it is wrapped in does not hide it.
pub fn classes_of(tool: &str, a: &Value) -> Vec<Class> {
    // as the command will read it: "Open" is open
    let read = pn_commands::rights::as_read(tool, a);
    let a = read.as_ref().unwrap_or(a);
    let mut v: Vec<Class> = match tool {
        "batch" => a["ops"].as_array().into_iter().flatten().flat_map(|o| classes_of(o["tool"].as_str().unwrap_or(""), &o["args"])).collect(),
        "command_run" if !a["id"].as_str().unwrap_or("").contains('.') => classes_of(a["id"].as_str().unwrap_or(""), &a["args"]),
        // what a macro does is asked for like the commands it consists of
        "macro" if a["op"] == "run" => pn_commands::tools::macro_steps(a).iter().flat_map(|(t, a)| classes_of(t, a)).collect(),
        _ => class_of(tool, a).into_iter().collect(),
    };
    if on_disks(tool, a) && !v.contains(&Class::Files) {
        v.push(Class::Files)
    }
    if leaves(tool, a) {
        v.push(Class::Project)
    }
    if !settings_in(tool, a).is_empty() && !v.contains(&Class::Settings) {
        v.push(Class::Settings)
    }
    let mut seen = HashSet::new();
    v.retain(|c| seen.insert(*c));
    v
}
/// What a call needs permission for. Files that it replaces and this session did not make: see `Guard`.
pub fn class_of(tool: &str, a: &Value) -> Option<Class> {
    let op = a["op"].as_str().unwrap_or("");
    match (tool, op) {
        ("prefs", "get" | "presets" | "keymap_get") => None,
        ("prefs", _) => Some(if settings_in(tool, a).is_empty() { Class::Interface } else { Class::Settings }),
        ("ui_control", "state" | "menu") => None,
        ("ui_control", _) => Some(Class::Interface),
        ("project", "new" | "open" | "close" | "recover" | "take_over") | ("project_template", "new") => Some(Class::Project),
        ("project_package", "restore") if a["open"] != false => Some(Class::Project),
        // files of the person go somewhere else; a rehearsal does nothing
        _ if pn_commands::rights::moves(tool, op) => (a["dry_run"] != true).then_some(Class::Files),
        ("macro", "run") => pn_commands::tools::macro_steps(a).iter().find_map(|(t, a)| class_of(t, pn_commands::rights::as_read(t, a).as_ref().unwrap_or(a))),
        ("command_run", _) => {
            let id = a["id"].as_str().unwrap_or("");
            if id.contains('.') { Some(Class::Interface) } else { class_of(id, &a["args"]) }
        }
        ("batch", _) => a["ops"].as_array()?.iter().find_map(|o| class_of(o["tool"].as_str().unwrap_or(""), &o["args"])),
        ("media_release", _) if a["eject"] == true => Some(Class::Files),
        _ => None,
    }
}
/// The gate in front of the agents' calls.
struct Guard {
    desk: Arc<Desk>,
    app: Weak<App>,
}
impl Gate for Guard {
    fn state(&self, client: &str, right: pn_commands::rights::Right) -> &'static str {
        let class = if right == pn_commands::rights::Right::TakeOver { Class::Project } else { Class::Files };
        // files are asked about by their names, every time
        let replace = matches!(right, pn_commands::rights::Right::Replace | pn_commands::rights::Right::Unlock);
        if self.desk.refuses() {
            "refused"
        } else if if replace { self.desk.allows() } else { self.desk.granted(client, class) } {
            "allowed"
        } else {
            "asked"
        }
    }
    fn through(&self, client: &str, needs: &[(pn_commands::rights::Right, String)]) -> Result<()> {
        use pn_commands::rights::Right;
        for (r, on) in needs {
            let class = if *r == Right::TakeOver { Class::Project } else { Class::Files };
            let may = if matches!(r, Right::Replace | Right::Unlock) { self.desk.allows() || self.desk.lent(client, class) } else { self.desk.holds(client, class) };
            pn_base::ensure!(may, "{on}: an agent may not {} by operating the interface; its own command asks the person", en(class));
        }
        Ok(())
    }
    fn admit(&self, op: &Op, args: &Value, cancelled: &(dyn Fn() -> bool + Sync)) -> Result<()> {
        for c in classes_of(op.tool, args) {
            self.desk.ask(op, c, args, &[], cancelled)?;
            if matches!(c, Class::Files | Class::Project) && matches!(op.tool, "ui_control" | "command_run" | "batch") {
                self.desk.lend(&op.client, c)
            }
            // the answer holds for exactly what was asked about
            if let (Class::Settings, Some(app)) = (c, self.app.upgrade()) {
                for x in settings_in(op.tool, args) {
                    app.activity.grant(&op.client, &x)
                }
            }
        }
        // a recipe that nobody has reviewed here: by its name, with what it does; the answer is the person's review of exactly this text
        if let Some(app) = self.app.upgrade() {
            for r in pn_commands::tools::unread_recipes(&app, op.tool, args) {
                let of = tr(if r.of_project { "agent.recipe_project" } else { "agent.recipe_library" }).text;
                let more = r.steps.len().saturating_sub(12);
                let mut steps = r.steps.iter().take(12).cloned().collect::<Vec<_>>().join("; ");
                if more > 0 {
                    steps += &format!("; +{more}");
                }
                let what = trf("agent.recipe", &[("name", &r.name), ("id", &r.id), ("of", of), ("steps", &steps)]);
                self.desk.ask(op, Class::Recipe, args, &[&what], cancelled)?;
                app.activity.grant(&op.client, &r.token)
            }
        }
        // the same of a plug-in of pictures
        for u in pn_commands::tools::plug::unread_plugins(op.tool, args) {
            let name = pick(&u.name[0], &u.name[1]).to_string();
            let what = trf("agent.plugin", &[("name", &name), ("id", u.key.trim_start_matches(pn_model::plug::PLUG)), ("what", &u.what.join("; "))]);
            self.desk.ask(op, Class::Plugin, args, &[&what], cancelled)?;
            if let Some(app) = self.app.upgrade() {
                app.activity.grant(&op.client, &u.token)
            }
        }
        // what needs somebody's word everywhere (replacing what this session did not make): by its name, every time; the others have classes of their own
        let needs = self.app.upgrade().map_or(vec![], |a| pn_commands::rights::needed(&a, op.tool, args));
        let named = |n: &(pn_commands::rights::Right, String)| match n.0 {
            pn_commands::rights::Right::Replace => Some(n.1.clone()),
            pn_commands::rights::Right::Unlock => Some(trf("agent.unlocks", &[("name", &n.1)])),
            _ => None,
        };
        let files: Vec<String> = needs.iter().filter_map(named).collect();
        if !files.is_empty() {
            self.desk.ask(op, Class::Files, args, &files.iter().map(String::as_str).collect::<Vec<_>>(), cancelled)?;
        }
        // a command on something that is being dragged waits for the drag
        if !op.read_only {
            let app = self.app.upgrade().ok_or_else(|| anyhow!("the application is closing"))?;
            let end = Instant::now() + Duration::from_secs(20);
            while app.engine.doc.gesture_base().is_some() {
                if cancelled() || Instant::now() > end {
                    bail!("the person is dragging something; try again in a moment");
                }
                std::thread::sleep(Duration::from_millis(15));
            }
        }
        Ok(())
    }
}
pub fn install(app: &Arc<App>, desk: &Arc<Desk>) {
    app.activity.set_gate(Some(Arc::new(Guard { desk: desk.clone(), app: Arc::downgrade(app) })));
}
/// Once per frame: the server follows the settings.
pub fn frame(s: &mut Session) {
    s.agent.set_rights(s.prefs.agent_rights);
    let want = (s.prefs.agent, (s.prefs.agent && s.prefs.agent_http).then_some(s.prefs.agent_port as u16));
    let mut m = s.agent.m.lock();
    if m.service.is_some() && m.set != Some(want) {
        m.set = Some(want);
        let v = m.service.clone();
        drop(m);
        // binding a port takes a moment
        let desk = s.agent.clone();
        pn_base::sys::spawn("pounce.agent", pn_base::sys::Qos::UserInitiated, move || {
            let r = v.map(|v| v.set(want.0, want.1)).unwrap_or(Ok(()));
            desk.m.lock().problem = r.err();
            desk.waker.lock().clone().wake();
        });
        return;
    }
    // badges on what the last run touched, until a person edits
    let (_, serial) = s.app.engine.doc.position();
    if m.touched_serial != serial {
        m.touched_serial = serial;
        let last = s.app.engine.doc.history();
        match last.iter().find(|e| e.current) {
            Some(e) if e.actor.starts_with("agent:") => {
                let t: Vec<String> =
                    s.app.activity.log().iter().rev().take(40).filter(|o| o.changed()).flat_map(|o| o.objects.clone()).collect();
                m.touched.extend(t);
            }
            _ => m.touched.clear(),
        }
    }
}
// ------------------------------------------------------------------ chip
pub struct Chip {
    pub text: String,
    pub ink: Color,
    pub tip: String,
}
pub fn chip(s: &Session, t: &Theme) -> Chip {
    let name = tr("agent.name").text.to_string();
    if !s.prefs.agent || (s.real && s.agent.m.lock().service.is_none()) {
        return Chip { text: String::new(), ink: t.text_4, tip: tr("agent.off").text.into() };
    }
    if let Some(p) = s.agent.m.lock().problem.clone() {
        return Chip { text: name, ink: t.err, tip: p };
    }
    let w = s.agent.waiting();
    if !w.is_empty() {
        return Chip { text: tr("agent.approval").text.into(), ink: t.warn, tip: w[0].what.clone() };
    }
    let n = s.app.activity.running();
    if n > 0 {
        return Chip { text: format!("{name} {n}"), ink: t.info, tip: tr("agent.busy").text.into() };
    }
    Chip { text: name, ink: t.text_3, tip: tr("agent.ready").text.into() }
}
// ------------------------------------------------------------------ runs
/// Calls of one program without a long pause.
pub struct Run {
    pub client: String,
    pub ops: Vec<Op>,
}
impl Run {
    /// "Edit 12 · Grade 3"
    pub fn summary(&self) -> String {
        let mut n: Vec<(&str, usize)> = vec![];
        for o in self.ops.iter().filter(|o| !o.read_only || o.error.is_some()) {
            let t = pick(o.title, o.title_zh);
            match n.iter_mut().find(|x| x.0 == t) {
                Some(x) => x.1 += 1,
                None => n.push((t, 1)),
            }
        }
        if n.is_empty() {
            return trf("agent.n_ops", &[("n", &self.ops.len().to_string())]);
        }
        n.iter().map(|(t, k)| if *k > 1 { format!("{t} {k}") } else { t.to_string() }).collect::<Vec<_>>().join(" · ")
    }
    pub fn before(&self) -> u64 {
        self.ops.iter().find(|o| o.changed()).map_or(0, |o| o.before)
    }
    pub fn after(&self) -> u64 {
        self.ops.iter().rev().find(|o| o.changed()).map_or(0, |o| o.after)
    }
    /// The place in the history where the project is as it was before the run; or why one press cannot go there: nothing but this run is
    /// taken back by it.
    pub fn undo(&self, hist: &[pn_model::HistoryItem]) -> std::result::Result<usize, &'static str> {
        let (from, to) = (self.before(), self.after());
        if from == to {
            return Err("agent.nothing_changed");
        }
        let at = |serial: u64| hist.iter().position(|e| e.serial == serial);
        let Some(i) = at(from) else { return Err("agent.other_project") };
        let now = hist.iter().position(|e| e.current);
        if now == Some(i) {
            return Err("agent.undone");
        }
        match at(to) {
            Some(j) if now == Some(j) => {
                let mine = |e: &pn_model::HistoryItem| e.actor.strip_prefix("agent:") == Some(self.client.as_str());
                if i < j && !hist[i + 1..=j].iter().all(mine) { Err("agent.others") } else { Ok(i) }
            }
            _ => Err("agent.later_changes"),
        }
    }
    pub fn error(&self) -> Option<&Op> {
        self.ops.last().filter(|o| o.error.is_some())
    }
    pub fn running(&self) -> bool {
        self.ops.iter().any(Op::running)
    }
}
/// Newest first.
pub fn runs(log: Vec<Op>) -> Vec<Run> {
    const PAUSE: u64 = 60;
    let mut v: Vec<Run> = vec![];
    for o in log {
        match v.iter_mut().rev().find(|r| r.client == o.client) {
            Some(r) if r.ops.last().is_some_and(|l| o.at.saturating_sub(l.at) < PAUSE) => r.ops.push(o),
            _ => v.push(Run { client: o.client.clone(), ops: vec![o] }),
        }
    }
    v.sort_by_key(|r| std::cmp::Reverse(r.ops.last().map_or(0, |o| o.at)));
    v
}
// ------------------------------------------------------------------ panel
#[derive(Default)]
struct View {
    how: usize,
    copied: Option<(usize, f64)>,
    assistants: crate::assistants::View,
}
pub fn popover(s: &mut Session, ui: &mut Ui) {
    let t = ui.theme;
    let id = ui.id_of("agent-view");
    let mut v = ui.remove_state::<View>(id).unwrap_or_default();
    // ---------------------------------------------------------------- header
    let (service, problem) = {
        let m = s.agent.m.lock();
        (m.service.clone(), m.problem.clone())
    };
    let mut on = s.prefs.agent;
    ui.row(22.0, |ui| {
        let r = ui.alloc(16.0, 22.0);
        ui.draw.icon(r, "mcp", 16.0, if on { t.text_2 } else { t.text_4 });
        if Toggle::new(tr("agent.access")).show(ui, &mut on).changed {
            let mut p = s.prefs.clone();
            p.agent = on;
            s.set_prefs(p);
        }
        ui.right(|ui| {
            if IconButton::new("settings", Caption::keyed("settings", &ui.cmds.label("app.settings"))).show(ui).clicked {
                crate::bars::show_setting(s, ui, "agent_rights");
            }
        });
    });
    let addr = service.as_ref().and_then(|x| x.address());
    let line = match (&problem, &addr) {
        (Some(p), _) => p.clone(),
        (None, Some(a)) => a.clone(),
        _ => tr("agent.off").text.into(),
    };
    let r = ui.alloc_fill(16.0);
    ui.draw.text_elided(r, &line, N11, if problem.is_some() { t.err } else { t.text_3 }, Align::Left, Elide::Middle);
    ui.node(Id::NONE, "address", r, Role::Text, &line, |_| {});
    let clients = service.as_ref().map(|x| x.clients()).unwrap_or_default();
    let who = if clients.is_empty() {
        tr("agent.nobody").text.to_string()
    } else {
        clients.iter().map(|c| format!("{} {}", c.0, c.1)).collect::<Vec<_>>().join(" · ")
    };
    let r = ui.alloc_fill(16.0);
    ui.status_dot(vec2(r.x + 4.0, r.cy()), if clients.is_empty() { t.text_4 } else { t.ok });
    ui.draw.text_elided(rect(r.x + 14.0, r.y, r.w - 14.0, r.h), &who, T11, t.text_2, Align::Left, Elide::End);
    ui.node(Id::NONE, "clients", r, Role::Text, &who, |_| {});
    ui.space(6.0);
    // ---------------------------------------------------------------- requests
    for q in s.agent.waiting() {
        request(s, ui, &q);
    }
    // ---------------------------------------------------------------- runs
    title(ui, tr("agent.runs").text);
    let all = runs(s.app.activity.log());
    if all.is_empty() {
        note(ui, tr("agent.no_runs").text);
    } else {
        let area = ui.alloc_fill((all.len() as f32 * 40.0).min(200.0));
        // the revision first: what is looked at afterwards is this or newer, and then a press is refused
        let rev = s.app.engine.doc.revision();
        let hist = s.app.engine.doc.history();
        VirtualList::new("runs", all.len(), 40.0).show(ui, area, |ui, i, r| run_row(s, ui, &all[i], (&hist, rev), r));
    }
    ui.space(4.0);
    // ---------------------------------------------------------------- how to connect
    let o = Section::new(tr("agent.connect")).show(ui);
    if o.open {
        v.assistants.ui(s, ui);
        connect(ui, &mut v, service.as_ref().and_then(|x| x.http()));
    }
    *ui.state::<View>(id) = v;
}
fn request(s: &mut Session, ui: &mut Ui, q: &Request) {
    let t = ui.theme;
    let h = if q.objects.is_empty() { 84.0 } else { 102.0 };
    let r = ui.alloc_fill(h);
    ui.draw.rrect(r, R4, t.bg_sel_dim);
    ui.draw.rect(rect(r.x, r.y + 4.0, 2.0, r.h - 8.0), t.warn);
    let mut b = r.inset2(10.0, 8.0);
    let who = trf("agent.asks", &[("who", &q.client)]);
    let l = b.cut_t(16.0);
    ui.draw.text_elided(l, &format!("{who} {}", q.class.words()), T11, t.text_2, Align::Left, Elide::End);
    let l = b.cut_t(16.0);
    ui.draw.text_elided(l, &q.what, T11.weight(600), t.text_1, Align::Left, Elide::End);
    if !q.objects.is_empty() {
        let l = b.cut_t(18.0);
        let mut x = l.x;
        for a in q.objects.iter().take(5) {
            let obj = crate::host::parse(s, a);
            let name = obj.as_ref().map_or(a.clone(), |o| s.name(o));
            let w = ui.draw.text.width(&name, T11).ceil().min(120.0);
            let c = rect(x, l.y, w, l.h);
            let id = ui.make_id(("object", a.as_str()));
            let o = ui.press_row("agent.objects", c, id);
            ui.draw.text_elided(c, &name, T11, if o.hovered { t.text_1 } else { t.info }, Align::Left, Elide::Middle);
            ui.node(id, ("object", a.as_str()), c, Role::Link, &name, |n| n.addr = a.clone());
            if let (true, Some(obj)) = (o.clicked, obj) {
                s.click(obj, None);
            }
            x += w + 10.0;
        }
    }
    ui.push_scope(("request", q.id));
    ui.row_in(b.bottom_strip(22.0), |ui| {
        // an agent that may press buttons does not answer its own questions
        let own = |ui: &mut Ui| ui.held_back("the person at this Mac answers requests of agents, not an agent's gestures");
        if Button::new(tr("agent.allow_once")).show(ui).clicked {
            if s.driven { own(ui) } else { s.agent.answer(q.id, true, false) }
        }
        // consent to a setting is for this change
        if !q.once && Button::new(tr("agent.allow_session")).show(ui).clicked {
            if s.driven { own(ui) } else { s.agent.answer(q.id, true, true) }
        }
        if Button::new(tr("agent.deny")).ghost().show(ui).clicked {
            s.agent.answer(q.id, false, false);
        }
    });
    ui.pop_scope();
    ui.space(6.0);
    ui.relayout();
}
fn run_row(s: &mut Session, ui: &mut Ui, run: &Run, (hist, rev): (&[pn_model::HistoryItem], u64), r: Rect) {
    let t = ui.theme;
    let id = ui.make_id("run");
    let o = ui.press_row("agent.runs", r, id);
    if o.hovered {
        ui.draw.rrect(r, R3, t.bg_sel);
    }
    let mut b = r.inset2(6.0, 4.0);
    let ic = b.cut_l(14.0);
    let ink = if run.error().is_some() {
        t.err
    } else if run.running() {
        t.info
    } else {
        t.text_3
    };
    ui.draw.icon(rect(ic.x, ic.y, 14.0, 16.0), "agent", 14.0, ink);
    b.cut_l(6.0);
    let mut tools = b.cut_r(52.0);
    let l1 = b.cut_t(16.0);
    let at = files::clock(run.ops.last().map_or(0, |o| o.at));
    let aw = ui.draw.text.width(&at, N10).ceil();
    ui.draw.text_in(l1, &at, N10, t.text_3, Align::Right);
    ui.draw.text_elided(rect(l1.x, l1.y, l1.w - aw - 8.0, l1.h), &run.client, T11.weight(600), t.text_1, Align::Left, Elide::Middle);
    let text = match run.error() {
        Some(e) => trf("agent.refused", &[("command", pick(e.title, e.title_zh)), ("reason", e.error.as_deref().unwrap_or(""))]),
        None => run.summary(),
    };
    ui.draw.text_elided(b, &text, T11, if run.error().is_some() { t.err } else { t.text_2 }, Align::Left, Elide::End);
    if o.hovered && run.error().is_some() {
        ui.tooltip(&o, &text, None, None);
    }
    ui.node(id, "run", r, Role::Row, &run.client, |n| {
        n.value(text.clone());
    });
    // undo the whole run when nothing came after it
    let back = run.undo(hist);
    let why = back.err().map(|k| tr(k).text);
    let u = tools.cut_l(24.0);
    if IconButton::new("undo", tr("agent.undo_run")).unavailable(why).at(rect(u.x, r.cy() - 11.0, 22.0, 22.0)).show(ui).clicked {
        if let Ok(i) = back {
            s.go_step(ui, i, rev);
        }
    }
    let objs: Vec<String> = run.ops.iter().rev().flat_map(|o| o.objects.clone()).take(50).collect();
    let none = objs.is_empty().then(|| tr("agent.nothing_changed").text);
    if IconButton::new("reveal", tr("agent.show")).unavailable(none).at(rect(tools.x, r.cy() - 11.0, 22.0, 22.0)).show(ui).clicked {
        let v: Vec<_> = objs.iter().filter_map(|a| crate::host::parse(s, a)).filter(|o| !o.kind().is_part()).collect();
        if let Some(k) = v.first().map(|o| o.kind()) {
            crate::host::select(s, v.into_iter().filter(|o| o.kind() == k).collect());
            layout::show(ui, s.page, layout::PanelId::Timeline);
        }
    }
}
/// Commands and settings that connect the usual programs.
fn connect(ui: &mut Ui, v: &mut View, http: Option<(String, String)>) {
    let t = ui.theme;
    let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| "pounce".into());
    let quoted = if exe.contains(' ') { format!("'{exe}'") } else { exe.clone() };
    let conf = serde_json::to_string_pretty(&json!({"mcpServers": {"pounce": {"command": exe, "args": ["mcp"]}}})).unwrap_or_default();
    let mut how = vec![
        ("code", "Claude Code", tr("agent.how_code").text.to_string(), format!("claude mcp add pounce -- {quoted} mcp")),
        ("desktop", "Claude Desktop", trf("agent.how_file", &[("file", "claude_desktop_config.json")]), conf.clone()),
        ("cursor", "Cursor", trf("agent.how_file", &[("file", "~/.cursor/mcp.json")]), conf),
        (
            "codex",
            "Codex",
            trf("agent.how_file", &[("file", "~/.codex/config.toml")]),
            format!("[mcp_servers.pounce]\ncommand = {}\nargs = [\"mcp\"]", Value::String(exe)),
        ),
    ];
    if let Some((url, token)) = http {
        how.push(("http", "HTTP", tr("agent.how_http").text.into(), format!("{url}\nAuthorization: Bearer {token}")));
    }
    let items: Vec<Choice> = how.iter().map(|h| Choice::new(h.0, h.1)).collect();
    v.how = v.how.min(how.len() - 1);
    ui.row(22.0, |ui| {
        Segmented::new(Caption::keyed("agent.how", tr("agent.connect").text), &items).fill().show(ui, &mut v.how);
    });
    let (_, _, words, text) = &how[v.how];
    ui.space(2.0);
    let r = ui.alloc_fill(16.0);
    ui.draw.text_in(r, words, T11, t.text_3, Align::Left);
    let lines = text.lines().count() as f32;
    let r = ui.alloc_fill(lines * 16.0 + 12.0);
    ui.draw.rrect(r, R3, t.bg_well);
    ui.clip(r, |ui| {
        for (i, l) in text.lines().enumerate() {
            ui.draw.text_elided(
                rect(r.x + 8.0, r.y + 6.0 + i as f32 * 16.0, r.w - 16.0, 16.0),
                l,
                MONO,
                t.text_1,
                Align::Left,
                Elide::Middle,
            );
        }
    });
    ui.node(Id::NONE, "how", r, Role::Text, words, |n| {
        n.value(text.clone());
    });
    ui.row(22.0, |ui| {
        let now = ui.time();
        let fresh = v.copied.is_some_and(|c| c.0 == v.how && now - c.1 < 2.0);
        if Button::new(tr(if fresh { "agent.copied" } else { "agent.copy" }))
            .key("copy")
            .icon(if fresh { "check" } else { "copy" })
            .show(ui)
            .clicked
        {
            ui.plat.set_clipboard_text(text);
            v.copied = Some((v.how, now));
        }
        if fresh {
            ui.repaint_after(2.0);
        }
    });
}
/// Open the panel when a request arrives? Never: it waits without blocking anything (G-83); the chip turns to its colour.
pub fn show(s: &mut Session) {
    s.win.pop = Some(Pop::Agent);
}
#[allow(unused)]
fn _keep(_: &Path) -> u64 {
    unix_now()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_engine::Engine;
    #[test]
    fn only_what_cannot_be_undone_needs_permission() {
        let c = |t: &str, a: Value| class_of(t, &a);
        assert_eq!(c("edit", json!({"op": "delete"})), None);
        assert_eq!(c("ui_control", json!({"op": "state"})), None);
        assert_eq!(c("ui_control", json!({"op": "seek"})), Some(Class::Interface));
        assert_eq!(c("command_run", json!({"id": "cut.split"})), Some(Class::Interface));
        assert_eq!(c("command_run", json!({"id": "edit", "args": {"op": "copy"}})), None);
        assert_eq!(
            c("batch", json!({"ops": [{"tool": "edit", "args": {}}, {"tool": "ui_control", "args": {"op": "page"}}]})),
            Some(Class::Interface)
        );
        assert_eq!(c("project", json!({"op": "open"})), Some(Class::Project));
        assert_eq!(c("project", json!({"op": "save"})), None);
        assert_eq!(c("project_package", json!({"op": "restore"})), Some(Class::Project));
        assert_eq!(c("project_package", json!({"op": "archive", "path": "/x"})), None);
        assert_eq!(c("media_manage", json!({"op": "move"})), Some(Class::Files));
        assert_eq!(c("project_manager", json!({"op": "trash"})), Some(Class::Files));
        assert_eq!(c("project", json!({"op": "restore"})), None);
        assert_eq!(c("project", json!({"op": "take_over"})), Some(Class::Project));
        assert_eq!(c("media_release", json!({"volume": "/Volumes/CARD", "eject": true})), Some(Class::Files));
        assert_eq!(c("media_release", json!({"ids": ["media:1"]})), None);
        // not through the interface either
        let press = json!({"op": "act", "gesture": "click", "path": "media/locations/places/rows/∕Volumes∕CARD/eject"});
        for (t, a) in [
            ("command_run", json!({"id": "media.eject"})),
            ("ui_control", json!({"op": "command", "id": "media.eject"})),
            ("ui_control", press.clone()),
            ("ui_control", json!({"op": "act", "gesture": "click", "path": "eject"})),
            ("ui_control", json!({"op": "script", "value": "wait 1\nclick rows/∕Volumes∕CARD/eject"})),
            ("command_run", json!({"id": "ui_control", "args": press})),
            ("batch", json!({"ops": [{"tool": "edit", "args": {}}, {"tool": "command_run", "args": {"id": "media.eject"}}]})),
            ("command_run", json!({"id": "cache.clear"})),
            ("ui_control", json!({"op": "command", "id": "cache.clear"})),
            ("ui_control", json!({"op": "act", "gesture": "click", "path": "status/cache/cache.clear"})),
            ("ui_control", json!({"op": "script", "value": "key cmd+k\ntype clear cache\nkey enter"})),
            ("command_run", json!({"id": "ui_control", "args": {"op": "command", "id": "cache.clear"}})),
            ("batch", json!({"ops": [{"tool": "command_run", "args": {"id": "cache.clear"}}]})),
        ] {
            let v = classes_of(t, &a);
            assert!(v.contains(&Class::Files) && v.contains(&Class::Interface), "{t} {a}: {v:?}");
        }
        for a in [json!({"op": "page", "page": "media"}), json!({"op": "act", "path": "rating/reject", "gesture": "click"}), json!({"op": "act", "path": "bins/Rejected"})] {
            assert!(!classes_of("ui_control", &a).contains(&Class::Files), "{a}");
        }
        for (t, a) in [("command_run", json!({"id": "project.new"})), ("ui_control", json!({"op": "command", "id": "project.close"}))] {
            assert_eq!(classes_of(t, &a), [Class::Interface, Class::Project], "{t} {a}");
        }
        // what the session is told of its rights is what the desk would say
        let (app, desk) = (App::new(Engine::new()), Arc::<Desk>::default());
        install(&app, &desk);
        let may = || {
            let ctx = pn_commands::Ctx { actor: "agent:t", ..pn_commands::Ctx::none() };
            app.call(&ctx, "app_info", json!({"topic": "server"})).unwrap().json["rights"].clone()
        };
        let of = |v: &Value, k: &str| v[k].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect::<Vec<_>>();
        let all: Vec<String> = pn_commands::rights::ALL.iter().map(|r| r.id().to_string()).collect();
        assert_eq!(of(&may(), "asked"), [all.clone(), vec!["settings".into()]].concat());
        desk.set_rights(1);
        assert!(of(&may(), "allowed") == all && of(&may(), "asked") == ["settings"]);
        desk.set_rights(2);
        assert_eq!(of(&may(), "refused").len(), all.len() + 1);
        desk.set_rights(0);
        desk.m.lock().session.insert(("t".into(), Class::Project));
        assert_eq!(of(&may(), "allowed"), ["take_over"]);
        // another spelling that the command takes is the same thing, however it is wrapped
        let all = |t: &str, a: Value| classes_of(t, &a);
        let wrap = |id: &str, a: Value| json!({"id": id, "args": a});
        assert_eq!(all("command_run", wrap("media_release", json!({"volume": "/Volumes/CARD", "eject": "true"}))), [Class::Files]);
        assert_eq!(all("command_run", wrap("project", json!({"op": "Open", "path": "/a.pounce"}))), [Class::Project]);
        assert_eq!(all("batch", json!({"ops": [{"tool": "command_run", "args": wrap("project", json!({"op": "take-over"}))}]})), [Class::Project]);
        // files: what the command layer says
        let app = App::new(Engine::new());
        let r = |t: &str, a: Value| pn_commands::rights::needed(&app, t, &a).len();
        let theirs = std::env::temp_dir().join(format!("pn-agent-theirs-{}", std::process::id()));
        std::fs::write(&theirs, "somebody's").unwrap();
        assert_eq!(r("command_run", wrap("render", json!({"op": "add", "overwrite": "true", "path": theirs}))), 1);
        assert_eq!(r("render", json!({"op": "add", "overwrite": true, "path": theirs})), 1);
        assert_eq!(r("render", json!({"op": "add", "overwrite": true, "path": "/nope.mov"})), 0);
        assert_eq!(r("subtitle", json!({"op": "export_srt", "path": theirs})), 0);
        assert_eq!(r("report", json!({"op": "write", "overwrite": true, "path": theirs})), 1);
        // nobody is asked about what is not replaced anyway
        assert_eq!(r("render", json!({"op": "add", "overwrite": true, "path": "/bin/ls"})), 0);
        assert_eq!(r("report", json!({"op": "write", "overwrite": true, "path": "/bin/ls"})), 0);
        std::fs::remove_file(theirs).unwrap();
    }
    fn call(app: &Arc<App>, op: &str) -> std::thread::JoinHandle<Result<()>> {
        let (app, op) = (app.clone(), op.to_string());
        std::thread::spawn(move || {
            app.call(&pn_commands::Ctx { actor: "agent:t", ..pn_commands::Ctx::none() }, "ui_control", json!({"op": op})).map(drop)
        })
    }
    #[test]
    fn requests_wait_for_an_answer() {
        let app = App::new(Engine::new());
        let desk: Arc<Desk> = Arc::default();
        install(&app, &desk);
        let wait = || {
            for _ in 0..500 {
                if let Some(q) = desk.waiting().first() {
                    return q.clone();
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            panic!("no request");
        };
        let h = call(&app, "pause");
        let q = wait();
        assert_eq!((q.client.as_str(), q.class), ("t", Class::Interface));
        desk.answer(q.id, false, false);
        assert!(h.join().unwrap().unwrap_err().to_string().contains("refused"));
        let h = call(&app, "pause");
        desk.answer(wait().id, true, true);
        h.join().unwrap().unwrap();
        // allowed for the session
        call(&app, "pause").join().unwrap().unwrap();
        desk.set_rights(2);
        assert!(call(&app, "pause").join().unwrap().unwrap_err().to_string().contains("does not allow"));
        assert!(desk.waiting().is_empty());
    }
    /// Files that the session did not make: the question names them, and one answer is for these alone.
    #[test]
    fn files_are_asked_about_by_name() {
        let dir = std::env::temp_dir().join(format!("pn-agent-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let app = App::new(Engine::new());
        let ctx = || pn_commands::Ctx { actor: "agent:t", ..pn_commands::Ctx::none() };
        app.call(&ctx(), "timeline", json!({"op": "create", "name": "t", "rate": "25"})).unwrap();
        app.call(&ctx(), "subtitle", json!({"op": "add", "text": "t", "at": 0, "dur": 1})).unwrap();
        let desk: Arc<Desk> = Arc::default();
        install(&app, &desk);
        let files = ["a.srt", "b.srt"].map(|n| dir.join(n));
        for (f, session) in files.iter().zip([true, false]) {
            std::fs::write(f, "a person's").unwrap();
            let (app, f) = (app.clone(), f.clone());
            let h = std::thread::spawn(move || app.call(&pn_commands::Ctx { actor: "agent:t", ..pn_commands::Ctx::none() }, "subtitle", json!({"op": "export_srt", "track": "S1", "path": f, "overwrite": true})).map(|o| o.json));
            let q = loop {
                assert!(!h.is_finished(), "nobody was asked");
                if let Some(q) = desk.waiting().first() {
                    break q.clone();
                }
                std::thread::sleep(Duration::from_millis(2));
            };
            assert!(q.once && q.class == Class::Files, "{q:?}");
            assert!(files.iter().any(|f| q.what.ends_with(&*f.to_string_lossy())), "{q:?}");
            desk.answer(q.id, true, session);
            assert!(h.join().unwrap().unwrap()["allowed"][0].as_str().unwrap().contains("the person"));
        }
        assert!(desk.m.lock().session.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
    /// Settings of the person: asked for whatever the rights say, every time, however they are wrapped.
    #[test]
    fn consent_is_asked_for_and_cannot_be_hidden() {
        let set = json!({"op": "set", "values": {"agent_rights": "allow"}});
        let view = json!({"op": "set_view", "values": {"app.agent_http": true, "toggle.snap": true}});
        for (tool, a) in [
            ("prefs", set.clone()),
            ("prefs", json!({"op": "reset", "keys": ["agent_rights", "language"]})),
            ("ui_control", view.clone()),
            ("command_run", json!({"id": "prefs", "args": set})),
            ("command_run", json!({"id": "ui_control", "args": view})),
            ("batch", json!({"ops": [{"tool": "ui_control", "args": {"op": "pause"}}, {"tool": "prefs", "args": set}]})),
            ("command_run", json!({"id": "batch", "args": {"ops": [{"tool": "command_run", "args": {"id": "prefs", "args": set}}]}})),
        ] {
            assert!(classes_of(tool, &a).contains(&Class::Settings), "{tool} {a}: {:?}", classes_of(tool, &a));
            assert!(!settings_in(tool, &a).is_empty());
        }
        // the rest is the interface's, reading is nobody's
        assert_eq!(classes_of("prefs", &json!({"op": "set", "values": {"language": "zh"}})), [Class::Interface]);
        assert!(classes_of("prefs", &json!({"op": "get"})).is_empty());
        let app = App::new(Engine::new());
        crate::prefs::install(&app);
        let desk: Arc<Desk> = Arc::default();
        install(&app, &desk);
        // "allow" is not consent to more rights
        desk.set_rights(1);
        let ask = |app: &Arc<App>| {
            let app = app.clone();
            std::thread::spawn(move || app.call(&pn_commands::Ctx { actor: "agent:t", ..pn_commands::Ctx::none() }, "prefs", json!({"op": "set", "values": {"agent_port": 1}})).map(drop))
        };
        let wait = || {
            for _ in 0..500 {
                if let Some(q) = desk.waiting().first() {
                    return q.clone();
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            panic!("no request");
        };
        let h = ask(&app);
        let q = wait();
        assert!(q.class == Class::Settings && q.what.contains("agent_port = 1"), "{q:?}");
        desk.answer(q.id, false, false);
        assert!(h.join().unwrap().unwrap_err().to_string().contains("refused"));
        // once is once: "for the session" does not hold for it
        let h = ask(&app);
        desk.answer(wait().id, true, true);
        // (1 is no port: it got as far as the setting itself)
        assert!(h.join().unwrap().unwrap_err().to_string().contains("agent_port"));
        let h = ask(&app);
        desk.answer(wait().id, false, false);
        assert!(h.join().unwrap().is_err());
    }
    /// (mcp-recipes) A recipe that nobody has reviewed here: the person is asked by its name and with what it does, whatever the rights say and however the
    /// call is wrapped; a no runs nothing, a yes is the person's review of exactly this text, and nobody asks again.
    #[test]
    fn a_recipe_is_asked_about_by_its_name() {
        let _home = pn_base::Home::new();
        crate::strings::register();
        let app = App::new(Engine::new());
        crate::prefs::install(&app);
        let as_ = |who: &'static str, tool: &str, a: Value| app.call(&pn_commands::Ctx { actor: who, ..pn_commands::Ctx::none() }, tool, a);
        as_("person", "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 64]})).unwrap();
        let make = |at: u32| {
            json!({"recipe": 1, "id": "marks", "version": "1", "name": {"en": "Put marks", "zh": ""}, "about": {"en": "", "zh": ""}, "params": [],
                "steps": [{"id": "m", "about": "a mark", "tool": "marker", "args": {"op": "add", "at": at, "name": "x"}}, {"id": "t", "about": "", "tool": "title", "args": {"op": "add", "text": "hello", "at": 0, "dur": 1}}]})
        };
        as_("agent:t", "recipe", json!({"op": "save", "recipe": make(0)})).unwrap();
        let desk: Arc<Desk> = Arc::default();
        install(&app, &desk);
        let marks = || app.project().active().unwrap().markers.len();
        let run = json!({"op": "run", "id": "marks"});
        // (a thread with this test's home: what is reviewed here is not reviewed elsewhere)
        struct Asked(std::thread::JoinHandle<()>, std::sync::mpsc::Receiver<Result<()>>);
        impl Asked {
            fn join(self) -> std::thread::Result<Result<()>> {
                self.0.join()?;
                Ok(self.1.recv().unwrap())
            }
        }
        let ask = |tool: &'static str, a: Value| {
            let (app, (tx, rx)) = (app.clone(), std::sync::mpsc::channel());
            let h = pn_base::sys::spawn("asks", pn_base::sys::Qos::UserInitiated, move || {
                let _ = tx.send(app.call(&pn_commands::Ctx { actor: "agent:t", ..pn_commands::Ctx::none() }, tool, a).map(drop));
            });
            Asked(h, rx)
        };
        let wait = || {
            for _ in 0..1000 {
                if let Some(q) = desk.waiting().first() {
                    return q.clone();
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            panic!("no request");
        };
        // allow is no review, and no wrapping is
        for (rights, tool, a) in [(0, "recipe", run.clone()), (1, "recipe", json!({"op": "start", "id": "marks"})), (1, "command_run", json!({"id": "recipe", "args": run})), (0, "command_run", json!({"id": "recipe", "args": {"op": "start", "id": "marks"}}))] {
            desk.set_rights(rights);
            let h = ask(tool, a);
            let q = wait();
            assert!(q.class == Class::Recipe && q.once, "{q:?}");
            for part in ["Put marks", "marks", "marker add (a mark)", "title add", "of this project"] {
                assert!(q.what.contains(part), "{part}: {}", q.what);
            }
            desk.answer(q.id, false, true);
            assert!(h.join().unwrap().unwrap_err().to_string().contains("refused"));
            assert_eq!(marks(), 0);
        }
        // a rehearsal asks nobody
        as_("agent:t", "recipe", json!({"op": "run", "id": "marks", "dry_run": true})).unwrap();
        assert!(desk.waiting().is_empty());
        // yes: it runs, and it is reviewed here from now on
        desk.set_rights(0);
        let h = ask("recipe", run.clone());
        desk.answer(wait().id, true, false);
        h.join().unwrap().unwrap();
        assert_eq!(marks(), 1);
        ask("recipe", run.clone()).join().unwrap().unwrap();
        assert!(marks() == 2 && desk.waiting().is_empty());
        // changed: asked again; what was changed after the answer does not run on it
        as_("agent:t", "recipe", json!({"op": "save", "recipe": make(1), "overwrite": true})).unwrap();
        let h = ask("recipe", run.clone());
        let q = wait();
        as_("agent:t", "recipe", json!({"op": "save", "recipe": make(2), "overwrite": true})).unwrap();
        desk.answer(q.id, true, false);
        assert!(h.join().unwrap().is_err());
        assert_eq!(marks(), 2);
        // the settings refuse agents everything
        desk.set_rights(2);
        assert!(ask("recipe", run).join().unwrap().unwrap_err().to_string().contains("does not allow"));
    }
    #[test]
    fn calls_form_runs() {
        let app = App::new(Engine::new());
        let c = |who: &str| {
            app.call(&pn_commands::Ctx { actor: who, ..pn_commands::Ctx::none() }, "timeline", json!({"op": "create"})).unwrap()
        };
        c("agent:a");
        c("agent:a");
        c("agent:b");
        let r = runs(app.activity.log());
        assert_eq!(r.len(), 2);
        let a = r.iter().find(|r| r.client == "a").unwrap();
        assert_eq!(a.ops.len(), 2);
        assert!(a.summary().ends_with('2'), "{}", a.summary());
        let h = app.engine.doc.history();
        assert_eq!((h[0].serial, h[2].serial), (a.before(), a.after()));
    }
}
