//! What reaches into Pounce from outside of it, or out of it: devices, ports, scripts, recordings. Each is off until the person at this Mac has switched it on in
//! the settings of this Mac. No project, preset or file of settings switches one on, and no agent, whatever its rights; an agent that operates the interface
//! neither. Without a window a switch is a person's who says so at the terminal (`pounce call --allow connections`). The window says what is on.
use crate::*;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Door {
    Surfaces,
    Osc,
    Scripts,
    Links,
    Hooks,
    Capture,
    Remote,
    /// Renders for other Macs, over a shared folder.
    Nodes,
    /// The picture and the sound of the viewer for people elsewhere.
    Streams,
    /// Pages of others that the person has installed, shown as panels of the window (`panels`).
    Panels,
    /// Programs of others that make pictures, films and sound, or hand a film to a service (`providers`). It has no switch: each of them is allowed by itself.
    Providers,
}
use Door::*;
/// Those that have a switch.
pub const ALL: [Door; 10] = [Surfaces, Osc, Scripts, Links, Hooks, Capture, Remote, Nodes, Streams, Panels];
impl Door {
    /// The setting (Settings › Connections).
    pub fn id(self) -> &'static str {
        ["control_surfaces", "osc", "scripts", "links", "hooks", "capture", "mcp_remote", "render_nodes", "streams", "panels", "providers"][self as usize]
    }
    pub fn of(setting: &str) -> Option<Door> {
        // (every name that a setting answers to: mcp.remote, control.surfaces)
        let s = setting.trim().to_lowercase();
        let s = s.strip_prefix("app.").unwrap_or(&s).replace('.', "_");
        ALL.into_iter().find(|d| d.id() == s)
    }
    pub fn name(self) -> &'static str {
        ["Control surfaces", "OSC", "Scripts", "Links and AppleScript", "Hooks", "Screen and camera recording", "Remote agents", "Rendering for other Macs", "Remote monitoring and SRT", "Extensions", "Providers"][self as usize]
    }
    pub fn name_zh(self) -> &'static str {
        ["控制设备", "OSC", "脚本", "链接与 AppleScript", "触发动作", "录屏与摄像头录制", "远程智能体", "为其他 Mac 渲染", "远程监看与 SRT", "扩展", "生成服务"][self as usize]
    }
    /// What it lets in, in a sentence: said where it is switched on. (English, Chinese)
    pub fn lets(self) -> (&'static str, &'static str) {
        match self {
            Surfaces => ("Buttons, faders and wheels of devices at this Mac operate Pounce.", "连接到这台 Mac 的设备可以用按键、推子和转轮操作 Pounce。"),
            Osc => ("Programs on this Mac can operate the controls of Pounce.", "这台 Mac 上的程序可以操作 Pounce 的控件。"),
            Scripts => ("Scripts that you run can use every command; those in Python can do anything that you can on this Mac.", "你运行的脚本可以使用所有命令；Python 脚本可以做你在这台 Mac 上能做的任何事。"),
            Links => ("Other programs can ask Pounce to do something; of a link you are asked first.", "其他程序可以要求 Pounce 执行操作；由链接提出的会先询问你。"),
            Hooks => ("Runs programs and calls addresses that you have reviewed, around renders and projects.", "在渲染前后以及打开、存储项目时，运行你审核过的程序、访问你审核过的网址。"),
            Capture => ("Pounce can record the screen, cameras and microphones of this Mac.", "Pounce 可以录制这台 Mac 的屏幕、摄像头和麦克风。"),
            Remote => ("This Mac listens on the network; only devices whose code you type get in.", "这台 Mac 会在网络上监听；只有由你输入代码的设备才能接入。"),
            Nodes => ("This Mac renders what other Macs put into the shared folder.", "这台 Mac 会渲染其他 Mac 放入共享文件夹的任务。"),
            Streams => ("People elsewhere can be shown the picture and the sound of the viewer.", "可以让其他地方的人看到、听到查看器的画面和声音。"),
            Panels => ("Pages that others have made run in Pounce, with the commands that you agree to.", "他人制作的页面会在 Pounce 中运行，并使用你同意的命令。"),
            Providers => ("Programs of others that you allow make pictures, films and sound.", "你允许的他人程序可以生成图片、影片和声音。"),
        }
    }
    fn bit(self) -> u32 {
        1 << self as u32
    }
}
/// **What this version does not have.** Shut for everybody and whatever the settings say: nothing goes through them, the commands that need them refuse, and the
/// interface has no switch for them. What somebody has from before (scripts, hooks, pairings, names of devices) stays in its file, is not run and is not deleted.
/// A door that is to be had again is taken out of here, and there is no other place.
///
/// Every door that ever stood here opens by the person's hand of after that, and not by what their settings say from before (`prefs.rs` of the window keeps those
/// switches under names that no earlier version has written): one that is put here anew gets another such name when it is taken out again.
pub const HELD: &[Door] = &[Panels, Providers];
/// The same of OSC that comes from other devices of the network. That of this Mac is there.
const HELD_NETWORK: bool = false;
/// What devices of the network that may send OSC come to, in a sentence. (English, Chinese)
pub const NETWORK_LETS: (&str, &str) = ("Anyone on the same network can pretend to be one of these devices.", "同一网络中的任何人都可能冒充这些设备。");
static ALL_THERE: AtomicBool = AtomicBool::new(false);
/// **For tests of what is held back:** from here on this process has all of it, as a version would that does not hold it back. Tests that start the program say
/// `POUNCE_HELD=there` to it, which only a build with debug assertions listens to. Nothing else calls this (tests/b_mend38.rs looks).
#[doc(hidden)]
pub fn with_all() {
    ALL_THERE.store(true, Ordering::Release)
}
fn all_there() -> bool {
    #[cfg(debug_assertions)]
    {
        static SAID: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *SAID.get_or_init(|| std::env::var("POUNCE_HELD").is_ok_and(|v| v == "there")) {
            return true;
        }
    }
    ALL_THERE.load(Ordering::Acquire)
}
/// This version does not have it.
pub fn held(d: Door) -> bool {
    HELD.contains(&d) && !all_there()
}
/// Devices of the network may send OSC, where the person has named them.
pub fn network() -> bool {
    !HELD_NETWORK || all_there()
}
/// A setting that says something about what this version does not have.
pub fn held_setting(id: &str) -> bool {
    let s = id.trim().to_lowercase();
    let s = s.strip_prefix("app.").unwrap_or(&s).replace('.', "_");
    match &*s {
        "osc_hosts" => !network(),
        "mcp_remote_port" => held(Remote),
        s => Door::of(s).is_some_and(held),
    }
}
/// What a command needs that this version does not have. (What links and Shortcuts ask for is under `script` as well, and there.)
pub fn held_call(tool: &str, op: &str) -> Option<Door> {
    let d = match (tool, op) {
        ("script", "intents" | "intent") => return None,
        ("script", "panel_install" | "panels" | "panel_remove") => Panels,
        ("script", _) => Scripts,
        ("hook", _) => Hooks,
        ("remote", _) => Remote,
        // (the networks of this Mac are there)
        ("model", op) if tools::generate::OPS.contains(&op) => Providers,
        _ => return None,
    };
    held(d).then_some(d)
}
/// A command that this version has nothing of, or too little to tell of it.
pub fn held_tool(tool: &str) -> bool {
    held_call(tool, "").is_some()
}
/// Refused, whoever calls and whatever is said in the call.
pub(crate) fn in_this_version(tool: &str, a: &Value) -> Result<()> {
    if let Some(d) = held_call(tool, a["op"].as_str().unwrap_or("")) {
        bail!("{} are not in this version of Pounce. Nothing was done", d.name())
    }
    let values = || a["values"].as_object().into_iter().flatten().chain(a["settings"].as_object().into_iter().flatten()).map(|x| x.0.as_str());
    let its = match (tool, a["op"].as_str().unwrap_or("")) {
        ("prefs", "set") => values().find(|k| held_setting(k)),
        ("ui_control", "set_view") => values().find(|k| k.starts_with("app.") && held_setting(k)),
        ("render", _) => values().find(|k| *k == "hooks" && held(Hooks)),
        ("param_set", _) if a["target"].as_str().is_some_and(|t| t.starts_with("job:")) => values().find(|k| *k == "hooks" && held(Hooks)),
        _ => None,
    };
    ensure!(its.is_none(), "the setting {} is for something that is not in this version of Pounce. Nothing was changed", its.unwrap_or_default());
    Ok(())
}
type Told = Box<dyn Fn() + Send + Sync>;
/// Which are open, what goes through each at this moment, and who is told when that changes.
#[derive(Default)]
pub struct Doors {
    on: AtomicU32,
    said: AtomicBool,
    live: Mutex<std::collections::BTreeMap<Door, String>>,
    told: RwLock<Vec<Told>>,
}
impl Doors {
    pub fn open(&self, d: Door) -> bool {
        self.on.load(Ordering::Acquire) & d.bit() != 0 && !held(d)
    }
    pub fn any(&self) -> bool {
        ALL.into_iter().any(|d| self.open(d))
    }
    /// What the settings of this Mac say.
    pub fn set(&self, open: &[Door]) {
        let bits = open.iter().fold(0, |b, d| b | d.bit());
        let first = !self.said.swap(true, Ordering::AcqRel);
        if self.on.swap(bits, Ordering::AcqRel) != bits || first {
            self.live.lock().retain(|d, _| bits & d.bit() != 0);
            self.changed()
        }
    }
    /// `f` is called when one is opened or closed, or what goes through one is another.
    pub fn listen(&self, f: impl Fn() + Send + Sync + 'static) {
        self.told.write().push(Box::new(f))
    }
    /// Something about one of them is another, though its words are the same.
    pub fn told(&self) {
        self.changed()
    }
    fn changed(&self) {
        self.told.read().iter().for_each(|f| f())
    }
    /// What goes through it now, in words ("port 9000, 1 device"); empty: nothing.
    pub fn tell(&self, d: Door, words: &str) {
        let mut l = self.live.lock();
        let was = l.get(&d).cloned().unwrap_or_default();
        if was != words {
            if words.is_empty() { l.remove(&d) } else { l.insert(d, words.into()) };
            drop(l);
            self.changed()
        }
    }
    /// Those that are open, with what goes through them.
    pub fn now(&self) -> Vec<(Door, String)> {
        let l = self.live.lock();
        ALL.into_iter().filter(|d| self.open(*d)).map(|d| (d, l.get(&d).cloned().unwrap_or_default())).collect()
    }
}
/// What nobody but the person says: switching a door on, giving a right, a review, pairing a device, the answer to a question. Every command that needs it asks
/// one of these two, and there is no other way to it.
///
/// The person at this Mac with their own hand: in the window, where no agent operates it and nothing that was set up earlier runs (a control, a macro, a script,
/// a link; whoever set it up, the person did not say this now).
pub fn person(app: &App, c: &Ctx) -> bool {
    c.actor == "person" && app.activity.operated_by().is_empty()
}
/// The person at the terminal: what the session was started with (`began`), or the answer to a question there (`token`). Not what a script or a macro does in
/// their name.
pub fn typed(app: &App, c: &Ctx, began: &AtomicBool, token: &str) -> bool {
    c.actor == "cli" && app.activity.way().is_none() && (began.load(Ordering::Relaxed) || !token.is_empty() && app.activity.granted("cli", token))
}
/// Names of what came in a file begin so: no program has such a name (`agent_name`).
pub const IMPORTED: &str = "imported ";
/// After that, of what nobody knows any more who has made it (`makers::unknown`).
pub const UNKNOWN: &str = "unknown maker of ";
/// What nobody knows who has made it.
pub fn is_unknown(client: &str) -> bool {
    client.strip_prefix(IMPORTED).is_some_and(|c| c.starts_with(UNKNOWN))
}
/// In whose name something runs that was set up earlier by `by`: the person's own in theirs. A program of the command line is told apart from the person where
/// the window can ask them, and what came in a file belongs to nobody here: it has the name of that file and of what is in it (`makers::of_file`).
pub(crate) fn in_name(app: &App, by: &str, file: &str) -> String {
    let by = &*remote::as_paired(app, by);
    match by {
        "" => format!("agent:{IMPORTED}{UNKNOWN}{file}"),
        "person" => "person".into(),
        "cli" if !app.activity.gated() => "cli".into(),
        "cli" => "agent:command line".into(),
        x if x.starts_with("agent:") => x.into(),
        x => format!("agent:{IMPORTED}{}", x.strip_prefix("import:").unwrap_or(file)),
    }
}
/// Names of panels begin so (`panels::agent`): Pounce gives them to panels alone.
pub const PANEL: &str = "panel ";
/// Names that Pounce gives, and no program that connects takes: what came in a file, the command line, AppleScript, a panel, the assistant in the window (known by
/// the key that Pounce gave it, not by what it calls itself).
fn given_by_pounce(name: &str) -> bool {
    let low = name.to_lowercase();
    if chat::NAMES.contains(&read_as(&low).as_str()) {
        return true;
    }
    [IMPORTED.trim(), "command line", "applescript"].iter().any(|x| low.starts_with(x)) || low.starts_with(PANEL) || low == PANEL.trim()
}
/// What a person reads small letters as: those of other alphabets, wide ones and ones with marks for those of the Latin alphabet that they look like.
fn read_as(low: &str) -> String {
    const LIKE: &[(char, &str)] = &[('a', "аαàáâãäåāăąǎạɑ"), ('c', "сϲçćč"), ('d', "ԁď"), ('e', "еèéêëēėęě"), ('i', "іιıìíîïīįǐị1|"), ('n', "ոñńňņ"), ('o', "оοòóôõöōő"), ('p', "рρ"), ('s', "ѕśšşșʂ$5"), ('t', "тτţťțṭ"), ('x', "хχ"), ('y', "уγýÿ")];
    let one = |c: char| match c as u32 {
        n @ 0xff01..=0xff5e => char::from_u32(n - 0xfee0).unwrap_or(c).to_ascii_lowercase(),
        // (letters of formulas: bold, slanted, of script)
        n @ 0x1d400..=0x1d6a3 => char::from(b'a' + ((n - 0x1d400) % 26) as u8),
        _ => LIKE.iter().find(|l| l.1.contains(c)).map_or(c, |l| l.0),
    };
    low.chars().filter(|c| !c.is_whitespace() && !('\u{300}'..='\u{36f}').contains(c)).map(one).collect()
}
/// What a program may call itself: names that Pounce gives to what has none are not among them (that of a device of another machine only takes away). A
/// program that says such a name is "program …" (`renamed` says why).
pub fn agent_name(says: &str) -> String {
    let n = name_of(says, 200);
    if given_by_pounce(&n) { format!("program {n}") } else { n }
}
/// A name that is made of what something says of itself (a program, a file, the program that sends AppleScript), at most `most` letters. It has no +, which people
/// read as two names (only a panel's has, which Pounce gives).
pub(crate) fn name_of(says: &str, most: usize) -> String {
    plain::name(&says.replace('+', " "), most)
}
/// Why a program does not have the name it said, in words; None: it has it.
pub fn renamed(client: &str) -> Option<String> {
    let said = client.strip_prefix("program ").filter(|s| given_by_pounce(s))?;
    Some(format!("this program calls itself '{said}', a name that Pounce gives to panels, to what came in a file, to the command line, to AppleScript or to the assistant in the window: it is '{client}' here, and what it does is noted so"))
}
/// The name of an agent in what a person writes (the scopes of agents, `scopes::Limits`; the settings of an agent that is removed): the name as Pounce names
/// it, exactly, whatever its capitals and spaces. A panel's name is as it is, with its + (`panels::agent`); a program's has none (`agent_name` says a + as a
/// space), and is read so.
pub fn written_name(text: &str) -> String {
    let n = plain::name(text, 200);
    if n.to_lowercase().starts_with(PANEL) { n.to_lowercase() } else { name_of(text, 200).to_lowercase() }
}
/// It came in a file, whoever runs it.
pub(crate) fn from_file(app: &App, actor: &str) -> bool {
    actor.strip_prefix("agent:").is_some_and(|a| a.starts_with(IMPORTED)) || app.activity.behind(actor).iter().any(|a| a.starts_with(IMPORTED))
}
/// Something that goes on at this moment (a recording, a run) is ended by whoever has begun it (`by`: as `maker` says it, or the name of an agent; empty: the person), and by
/// the person: no agent takes away what others are making, and no page whose link was opened.
pub(crate) fn ends(app: &App, c: &Ctx, what: &str, by: &str) -> Result<()> {
    let who = maker(app, c);
    let names = |w: &str| activity::each(w.strip_prefix("agent:").unwrap_or(w)).map(str::to_string).collect::<Vec<_>>();
    let theirs = by.is_empty() || makers::own(by);
    let own = makers::own(&who) && app.activity.way().as_deref() != Some("link");
    ensure!(own || !theirs && names(&who).iter().any(|n| names(by).contains(n)), "{what} was begun by {}: it is theirs to end. Nothing was done", if theirs { "the person at this Mac".into() } else { names(by).join(" and ") });
    Ok(())
}
/// The same of a recording of a voice, a screen or a camera, which is kept: it ends also by the person's hand, whoever has said what that does (a key of a desk).
pub(crate) fn ends_recording(app: &App, c: &Ctx, by: &str) -> Result<()> {
    if activity::Activity::hand() { Ok(()) } else { ends(app, c, "this recording", by) }
}
/// Who sets something up by this call, for `in_name`.
pub(crate) fn maker(app: &App, c: &Ctx) -> String {
    maker_of(app, c.actor)
}
pub(crate) fn maker_of(app: &App, actor: &str) -> String {
    let by = made_by(app, actor);
    remote::makes(app, &by);
    by
}
fn made_by(app: &App, actor: &str) -> String {
    let others = app.activity.behind(actor);
    // (a script that the person has written and runs: what it makes is theirs)
    if actor == "cli" && others.is_empty() && app.activity.own_script() {
        return "person".into();
    }
    if let Some(who) = actor.strip_prefix("agent:") {
        // (an agent that runs what others have set up has made it with them)
        return others.iter().fold(format!("agent:{who}"), |by, o| both(&by, &format!("agent:{o}")));
    }
    match actor {
        _ if !others.is_empty() => format!("agent:{}", activity::join(&others)),
        // (in the name of the person, but not by their hand)
        "person" if !app.activity.operated_by().is_empty() => "cli".into(),
        who => who.into(),
    }
}
/// Who calls, as `maker` would say it: for what is only told, and made by nobody.
pub(crate) fn who(app: &App, c: &Ctx) -> String {
    made_by(app, c.actor)
}
/// What somebody (`old`) has made, and another one (`new`) has changed: the person's hand in it takes nothing from what an agent or a file has brought, and an
/// agent's makes it theirs as well.
pub(crate) fn both(old: &str, new: &str) -> String {
    let own = |w: &str| makers::own(w) || w.is_empty();
    let names = |w: &str| w.strip_prefix("import:").map(|f| format!("{IMPORTED}{f}")).or(w.strip_prefix("agent:").map(str::to_string)).unwrap_or(format!("{IMPORTED}{w}"));
    match (own(old), own(new)) {
        (true, true) if old.is_empty() => new.into(),
        (_, true) => old.into(),
        (true, false) => new.into(),
        _ if old == new => old.into(),
        _ => {
            let mut l: Vec<String> = vec![];
            for n in activity::each(&names(old)).chain(activity::each(&names(new))) {
                if !l.iter().any(|x| x == n) {
                    l.push(n.into())
                }
            }
            format!("agent:{}", activity::join(&l))
        }
    }
}
/// A value that switches something on.
fn turns_on(v: &Value) -> bool {
    !matches!(v, Value::Bool(false) | Value::Null) && !v.as_str().is_some_and(|s| matches!(s.trim().to_lowercase().as_str(), "off" | "false" | "0" | "关")) && v.as_f64() != Some(0.0)
}
/// Settings that a call would switch on: nobody but the person does.
pub(crate) fn only_the_person<'a>(app: &App, c: &Ctx, changes: impl Iterator<Item = (&'a String, &'a Value)>) -> Result<()> {
    for (k, v) in changes {
        let Some(d) = Door::of(k) else { continue };
        // (what is recorded ends with it)
        if d == Capture && !turns_on(v) && app.engine.capture.busy() {
            ends(app, c, "this recording", "")?
        }
        if !turns_on(v) || app.doors.open(d) || person(app, c) {
            continue;
        }
        ensure!(
            typed(app, c, &app.may_open, &consent(d)),
            "{} is off, and only the person at this Mac switches it on: Settings > Connections in the window{}. Nothing was changed",
            d.id(),
            if c.actor == "cli" { ", or pounce call at a terminal (without one: --allow connections)" } else { "; an agent cannot, and cannot ask for it" }
        );
    }
    Ok(())
}
/// What a person at the terminal says yes to.
pub fn consent(d: Door) -> String {
    format!("open {}", d.id())
}
/// Settings that say who may come in, or what agents may do: from the command line with the person's word, as the switches themselves (a question at the terminal,
/// or --allow connections).
pub const LETS_IN: [&str; 8] = ["render_folder", "osc_hosts", "agent", "agent_rights", "agent_record", "agent_scopes", "agent_folders", "agent_http"];
/// What a change of such a setting is called where a person says yes to it. None: it is another setting, or lets nobody in.
pub fn lets_in(setting: &str, v: &Value) -> Option<String> {
    let s = setting.strip_prefix("app.").unwrap_or(setting).replace('.', "_");
    let no = matches!(v, Value::Bool(false)) || v.as_str().is_some_and(|x| matches!(x.trim(), "refuse" | "off") || s == "osc_hosts" && x.trim().is_empty());
    (LETS_IN.contains(&&*s) && !no).then(|| format!("{s} = {}", v.as_str().map_or(v.to_string(), str::to_string)))
}
impl App {
    /// Refused while it is off, with where it is switched on.
    pub fn through(&self, d: Door) -> Result<()> {
        ensure!(!held(d), "{} are not in this version of Pounce. Nothing was done", d.name());
        ensure!(self.doors.open(d), "{} {} off on this Mac (Settings > Connections, setting {}). Only the person at this Mac switches it on. Nothing was done", d.name(), if matches!(d, Scripts | Hooks | Surfaces | Remote | Links | Panels) { "are" } else { "is" }, d.id());
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_has_its_names_and_its_bit() {
        with_all(); // what this version holds back is tested as if it were there
        let mut seen = std::collections::HashSet::new();
        for d in ALL {
            assert!(seen.insert(d.id()) && seen.insert(d.name()) && !d.name_zh().is_empty());
            assert_eq!(Door::of(d.id()), Some(d));
            assert_eq!(Door::of(&format!("app.{}", d.id())), Some(d));
        }
        for (n, d) in [("mcp.remote", Remote), ("control.surfaces", Surfaces), ("app.Control.Surfaces", Surfaces), ("osc_hosts", Osc)] {
            assert_eq!(Door::of(n), Some(d).filter(|_| n != "osc_hosts"), "{n}");
        }
        let x = Doors::default();
        assert!(!x.any() && ALL.iter().all(|d| !x.open(*d)), "nothing is open by itself");
        let n = Arc::new(AtomicU32::new(0));
        let n2 = n.clone();
        x.listen(move || _ = n2.fetch_add(1, Ordering::Relaxed));
        x.set(&[Osc, Remote]);
        assert!(x.open(Osc) && x.open(Remote) && !x.open(Scripts));
        x.tell(Osc, "port 9000");
        x.tell(Osc, "port 9000");
        assert_eq!(x.now(), [(Osc, "port 9000".to_string()), (Remote, String::new())]);
        x.set(&[Remote]);
        assert_eq!(x.now(), [(Remote, String::new())], "what went through it is over");
        assert_eq!(n.load(Ordering::Relaxed), 3);
    }
}
