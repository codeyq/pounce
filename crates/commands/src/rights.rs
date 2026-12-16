//! What an agent does only when a person said that it may, one rule with and without a window: replacing files that this session did not make,
//! wherever they lie (what the agent opens does not decide what it may replace; other projects, their media and what a camera wrote it never replaces), moving, renaming or removing files of the person, taking a project away from another process, ejecting disks, taking off the lock of a project (then its file is written so that anybody reads it), writing into folders that it was not given, recording the microphone.
//! What each command does with files that are there is in `TOUCHES`. In the window the person is asked
//! (Settings › Agent: ask, allow, refuse). Without a window nobody can be asked: it is refused, unless the settings of this Mac allow it or the
//! session was started with the right (`pounce mcp --allow replace,move,take_over,eject,unlock,place,record`). What was done with a right is said in the reply and in the
//! history of the project. An agent that operates the interface has no more rights there than elsewhere. A person, in the window or at the terminal, decides on their own.
//! A provider is paid by the person: they are asked in the window for each run, with what it costs, and no session, setting or amount of a day says yes in their place.
use crate::*;
use std::path::{Path, PathBuf};

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Right {
    Replace,
    TakeOver,
    Eject,
    Move,
    /// The lock that a person has put on a project, with its key.
    Unlock,
    /// New files in a folder that agents have not been given (`files::given`).
    Place,
    /// The microphone. Given by its own name only: neither `--allow all` nor the setting that allows the others opens it.
    Record,
    /// A program of a provider (`providers`), at the person's cost, with what leaves this Mac by it. Only the person in the window gives it, for one run at a time, with
    /// what it costs before them: no session has it (`paid`), and without a window it is refused.
    Provider,
}
use Right::*;
pub const ALL: [Right; 8] = [Replace, TakeOver, Eject, Move, Unlock, Place, Record, Provider];
/// Those of this version: a right to what it holds back is none.
pub fn there() -> impl Iterator<Item = Right> {
    ALL.into_iter().filter(|r| *r != Provider || !crate::doors::held(crate::doors::Door::Providers))
}
impl Right {
    pub fn id(self) -> &'static str {
        ["replace", "take_over", "eject", "move", "unlock", "place", "record", "provider"][self as usize]
    }
    fn words(self, on: &str) -> String {
        match self {
            Replace => format!("replace {on}"),
            TakeOver => format!("take {on}"),
            Eject => format!("eject {on}"),
            Move => format!("move, rename or remove {on}"),
            Unlock => format!("take the lock off {on}"),
            Record => format!("record {on}"),
            Place => format!("write into {on}"),
            Provider => format!("run {on}"),
        }
    }
}
/// What a right is used on: as it is said (in English, where no window says it), and what it was when somebody was asked about it. Two are the same only when all of it is:
/// another file under the same name, or the same one after it was written, is another thing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct On {
    text: String,
    pub what: What,
    /// The file as it was.
    pub seen: Option<Seen>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// It is replaced.
    File(PathBuf),
    /// Pictures with numbers: each of them is.
    Pictures(String, Vec<(PathBuf, Option<Seen>)>),
    /// It changes its place or name, or goes.
    Goes(PathBuf, Fate),
    /// What the person has made and named: a macro, its name.
    Theirs(&'static str, String),
    /// A project that another process has open: which, and who.
    Held(PathBuf, String),
    Lock(PathBuf),
    /// New files go into this folder: as it was named, and where it really is.
    Folder(PathBuf, PathBuf),
    Disk(String),
    Microphone,
    /// A provider runs.
    Provider(Box<providers::Asked>),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fate {
    To(PathBuf),
    Named(String),
    Trash,
    Back,
}
impl std::ops::Deref for On {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}
impl std::fmt::Display for On {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}
impl On {
    /// This file is replaced.
    pub fn file(f: &Path) -> On {
        On { text: f.display().to_string(), what: What::File(f.into()), seen: Seen::of(f) }
    }
    /// These files are replaced: each by its name, pictures with numbers as what they are together.
    fn files(v: Vec<PathBuf>) -> Vec<On> {
        // (folder, what stands before the number, what stands after it)
        let of = |f: &Path| -> Option<(PathBuf, String, String)> {
            let name = f.file_name()?.to_str()?;
            let (a, ext) = name.rsplit_once('.')?;
            let n = a.len() - a.bytes().rev().take_while(u8::is_ascii_digit).count();
            (a.len() - n >= 4).then(|| (f.parent().unwrap_or(Path::new("/")).into(), a[..n].into(), ext.into()))
        };
        let mut all: std::collections::BTreeMap<_, Vec<PathBuf>> = Default::default();
        let mut out = vec![];
        for f in v {
            match of(&f) {
                Some(k) => all.entry(k).or_default().push(f),
                None => out.push(On::file(&f)),
            }
        }
        for ((dir, a, ext), mut l) in all {
            if l.len() < 4 {
                out.extend(l.iter().map(|f| On::file(f)));
                continue;
            }
            l.sort();
            let digits = |f: &Path| f.file_stem().map(|s| s.to_string_lossy()[a.len()..].to_string()).unwrap_or_default();
            let named = dir.join(format!("{a}[{}-{}].{ext}", digits(&l[0]), digits(&l[l.len() - 1]))).display().to_string();
            out.push(On::of(format!("{named} ({} pictures)", l.len()), What::Pictures(named, l.into_iter().map(|f| (Seen::of(&f), f)).map(|(s, f)| (f, s)).collect())))
        }
        out
    }
    /// New files go into this folder, which need not be there yet. It is known by where it really is (a link that leads elsewhere by then is another folder) and by its disk.
    pub fn folder(d: &Path) -> On {
        let disk = d.ancestors().find_map(Seen::of).map(|s| s.disk());
        // (what a link hides is said)
        let rest = |real: PathBuf, r: &Path| if r.as_os_str().is_empty() { real } else { real.join(r) };
        let there = d.ancestors().find_map(|a| Some(rest(real_path(a)?, d.strip_prefix(a).ok()?))).unwrap_or_else(|| d.into());
        let letters = |p: &Path| sys::nfc(&p.to_string_lossy()).to_lowercase().trim_start_matches("/private").to_string();
        let text = if letters(&there) == letters(d) { d.display().to_string() } else { format!("{} ({})", d.display(), there.display()) };
        On { text, what: What::Folder(d.into(), pn_base::ground::plain(d)), seen: disk }
    }
    /// The same, for an answer that holds for this folder and no other one.
    pub fn place(&self) -> String {
        plain::mark(self.mark().to_string().as_bytes())
    }
    fn goes(f: &Path, how: Fate) -> On {
        On { text: f.display().to_string(), what: What::Goes(f.into(), how), seen: Seen::of(f) }
    }
    fn theirs(kind: &'static str, name: String) -> On {
        On { text: format!("the person's {kind} '{name}'"), what: What::Theirs(kind, name), seen: None }
    }
    fn of(text: String, what: What) -> On {
        On { text, what, seen: None }
    }
    /// A name that the person wrote.
    pub fn is_name(&self) -> bool {
        matches!(self.what, What::Theirs(..))
    }
    /// All of it, for the mark of a question.
    pub(crate) fn mark(&self) -> Value {
        json!([self.text, format!("{:?}", self.what), format!("{:?}", self.seen)])
    }
}
/// A right that is needed, and on what.
pub type Need = (Right, On);
/// Files as a person reads them: each by its name, pictures with numbers as one, with how many they are.
pub fn listed(files: &[PathBuf]) -> Vec<(String, usize)> {
    let one = |o: On| match &o.what {
        What::Pictures(p, l) => (p.clone(), l.len()),
        _ => (o.text.clone(), 1),
    };
    On::files(files.to_vec()).into_iter().map(one).collect()
}
/// What an operation does to files that were there before it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Touch {
    /// None. What it removes, moves or renames is a part of the project; undo or the history brings it back.
    Project,
    /// Files of Pounce's own: its library (what is removed there is kept aside), its caches (made again), what a session of its own left unfinished.
    Own,
    /// Files of the person change their place or name, or go: `Move`.
    Moves,
    /// `TakeOver`.
    Takes,
    /// `Eject`, when it is asked to.
    Ejects,
    /// None, but an input of this Mac is opened, or macOS is asked for it: `Record`.
    Records,
    /// None: new files only.
    New,
    /// Another project takes the place of this one; unsaved work goes into an autosave first.
    Opens,
}
/// Every operation whose name says that something is moved, renamed, removed, restored or let go of, and what that is. A test fails when one is missing,
/// and when  6.15 says something else; places where files are moved or removed: tests/places.rs. Files that a command writes are
/// in `files::PATHS`: they are replaced only with overwrite=true, and that is `Replace`.
pub const TOUCHES: &[(&str, &[&str], Touch)] = &[
    ("media_manage", &["move"], Touch::Moves),
    ("project_manager", &["rename", "move", "trash", "restore"], Touch::Moves),
    ("project", &["take_over"], Touch::Takes),
    ("media_release", &[""], Touch::Ejects),
    // (what else this command does opens no input: arming a track neither)
    ("audio_record", &["start", "allow"], Touch::Records),
    ("project", &["close"], Touch::Opens),
    // the one that is open goes back to its file; what was not saved stays in the history, or is kept as anywhere
    ("project", &["revert"], Touch::Opens),
    ("project_package", &["restore"], Touch::Opens),
    // a practice project
    ("recipe", &["setup"], Touch::Opens),
    ("project_manager", &["library_restore"], Touch::New),
    // the picture of the wipe, beside the project, under a name that is free
    ("mask", &["wipe"], Touch::New),
    // the list of libraries; the files stay
    ("project_manager", &["library_remove"], Touch::Own),
    ("lut", &["remove", "restore"], Touch::Own),
    // a package of a network, kept aside
    ("model", &["remove", "provider_remove"], Touch::Own),
    ("grade", &["saved_remove"], Touch::Own),
    ("grade_node", &["preset_remove"], Touch::Own),
    ("sizing", &["preset_remove"], Touch::Own),
    ("sizing", &["reset"], Touch::Project),
    ("photo", &["reset"], Touch::Project),
    // how photos were developed elsewhere, in place of what was done to them here; the files that say it stay
    ("photo", &["take_over"], Touch::Project),
    // a preset of exports, kept aside
    ("photo", &["export_remove"], Touch::Own),
    ("library", &["reset", "remove", "restore"], Touch::Own),
    ("color_manage", &["unregister", "keep"], Touch::Own),
    ("render_preset", &["remove", "restore"], Touch::Own),
    ("project_template", &["remove", "preset_remove"], Touch::Own),
    ("macro", &["cancel", "rename", "remove"], Touch::Own),
    ("media_manage", &["ingest_remove", "ingest_restore"], Touch::Own),
    ("recipe", &["remove"], Touch::Own),
    ("device", &["remove"], Touch::Own),
    ("hook", &["remove"], Touch::Own),
    // (a script of the library; an installed panel, which only the person removes)
    ("script", &["remove", "panel_remove"], Touch::Own),
    ("remote", &["forget"], Touch::Own),
    // (a conversation goes out of the list; only the person does that)
    ("chat", &["forget"], Touch::Own),
    ("chat", &["undo"], Touch::Project),
    // what is not finished yet
    ("capture", &["cancel"], Touch::Own),
    ("shared_bin", &["remove", "delete"], Touch::Own),
    ("keywords", &["remove"], Touch::Own),
    ("sound_library", &["forget"], Touch::Own),
    ("prefs", &["reset", "preset_remove"], Touch::Own),
    // an entry of the list of recent projects; the project stays. Unsaved work that Pounce keeps, for a month more (whose it is, is asked by the command)
    ("project", &["recent_remove", "forget"], Touch::Own),
    // caches
    ("cache", &["unmark", "let_go", "clear"], Touch::Own),
    ("media_proxy", &["clear"], Touch::Own),
    ("mask", &["remove"], Touch::Own),
    // what is not finished yet
    ("audio_record", &["cancel"], Touch::Own),
    ("audio_monitor", &["speakers_remove"], Touch::Own),
    ("render", &["cancel"], Touch::Own),
    ("tasks", &["cancel"], Touch::Own),
    ("collab", &["release"], Touch::Own),
    ("project", &["restore"], Touch::Project),
    ("history", &["undo", "revert"], Touch::Project),
    ("snapshot", &["restore", "remove"], Touch::Project),
    ("timeline_backup", &["restore"], Touch::Project),
    ("media_set", &["trash", "restore", "trash_empty", "remove", "bin_rename", "bin_remove", "bin_move"], Touch::Project),
    ("media_proxy", &["remove", "relink"], Touch::Project),
    ("media_usage", &["remove"], Touch::Project),
    ("media_sync", &["detach"], Touch::Project),
    ("keywords", &["rename"], Touch::Project),
    ("variables", &["rename"], Touch::Project),
    ("timeline", &["rename", "delete", "clear_range"], Touch::Project),
    ("edit", &["delete", "ripple_delete", "move", "unlink", "rename", "close_gap", "close_all_gaps", "remove_attributes"], Touch::Project),
    ("track", &["remove", "move"], Touch::Project),
    ("marker", &["remove"], Touch::Project),
    ("gap", &["close"], Touch::Project),
    ("flag", &["remove", "clear"], Touch::Project),
    ("speed", &["reset"], Touch::Project),
    ("crop", &["reset"], Touch::Project),
    ("fade", &["clear"], Touch::Project),
    ("pan_zoom", &["clear"], Touch::Project),
    ("transition", &["replace", "remove"], Touch::Project),
    ("title", &["replace", "data_release"], Touch::Project),
    ("subtitle", &["clear", "unpair", "unlink", "replace"], Touch::Project),
    ("transcript", &["remove", "delete", "move"], Touch::Project),
    ("keyframe", &["remove", "clear", "move"], Touch::Project),
    ("fx", &["uninstall"], Touch::Own),
    ("fx", &["remove", "move", "reset", "clear"], Touch::Project),
    ("motion_track", &["clear"], Touch::Project),
    ("stabilize", &["remove"], Touch::Project),
    ("mask", &["delete", "paint_clear"], Touch::Project),
    ("privacy", &["remove"], Touch::Project),
    // (a record of consent is a part of the project: undo brings it back)
    ("audio_process", &["remove_silence", "consent_remove"], Touch::Project),
    ("audio_bus", &["remove", "move", "send_remove", "group_remove", "unlink"], Touch::Project),
    ("audio_automation", &["clear"], Touch::Project),
    ("color_manage", &["rule_remove"], Touch::Project),
    ("lut", &["clear", "relink"], Touch::Project),
    ("grade", &["reset"], Touch::Project),
    ("grade_node", &["remove", "move", "window_remove", "rename", "unlink"], Touch::Project),
    ("grade_version", &["remove", "rename", "move"], Touch::Project),
    ("grade_group", &["remove", "rename"], Touch::Project),
    ("still", &["remove"], Touch::Project),
    ("render", &["remove", "move", "clear"], Touch::Project),
    ("render_in_place", &["revert"], Touch::Project),
    ("review", &["remove"], Touch::Project),
    ("variant", &["detach"], Touch::Project),
    ("multicam", &["remove_angle"], Touch::Project),
    ("take", &["remove"], Touch::Project),
    ("comp", &["delete", "remove", "move", "shape_remove", "reset", "version_remove"], Touch::Project),
    ("link", &["remove"], Touch::Project),
];
/// An input of this Mac is opened by it, or macOS is asked for one: `Record`, whatever the input is for.
pub fn listens(tool: &str, a: &Value) -> bool {
    let op = a["op"].as_str().unwrap_or("");
    touch(tool, op) == Some(Touch::Records) || (tool, op) == ("device", "timecode") && a["mode"] == "chase" && a["source"] != "mtc"
}
pub fn touch(tool: &str, op: &str) -> Option<Touch> {
    TOUCHES.iter().find(|t| t.0 == tool && t.1.contains(&op)).map(|t| t.2)
}
/// Files of the person change their place or name, or go.
pub fn moves(tool: &str, op: &str) -> bool {
    touch(tool, op) == Some(Touch::Moves)
}
pub(crate) fn words(needs: &[Need]) -> String {
    needs.iter().map(|(r, on)| r.words(on)).collect::<Vec<_>>().join(", ")
}
/// Why no session runs a provider, and nothing runs one where nobody can be asked.
fn paid(what: &str) -> AnyError {
    anyhow!("{what}: a person decides about each run of a provider, in the window of Pounce, where they see what it costs: it runs at their cost. Without a window nobody can be asked, and no session, setting or other program says yes in their place. Nothing was done")
}
/// "replace,eject", or "all", which is those about files, disks and projects.
pub fn parse(s: &str) -> Result<Vec<Right>> {
    if s.trim() == "all" {
        return Ok(ALL.into_iter().filter(|r| !matches!(r, Record | Provider)).collect());
    }
    // (a session has the others; this one no session has)
    let there: Vec<Right> = ALL.into_iter().filter(|r| *r != Provider).collect();
    let one = |w: &str| {
        if w == Provider.id() && !doors::held(doors::Door::Providers) {
            return Err(paid("no session may run providers"));
        }
        there.iter().copied().find(|r| r.id() == w).with_context(|| format!("no right '{w}'. Rights: {}, or all", there.iter().map(|r| r.id()).collect::<Vec<_>>().join(", ")))
    };
    s.split(',').map(str::trim).filter(|w| !w.is_empty()).map(one).collect()
}
/// A call inside of another one, as it will be read.
pub fn as_read(tool: &str, args: &Value) -> Option<Value> {
    let args = if args.is_null() { json!({}) } else { args.clone() };
    // what a gesture says besides is of no interest here
    validate(find(tool)?, args, "person").ok()
}
/// What a call does that needs somebody's word: (right, on what), whatever it is wrapped in. A call that is wrong does nothing, and a rehearsal neither
/// (what works outside of the history is told).
pub fn needed(app: &App, tool: &str, args: &Value) -> Vec<Need> {
    of(app, tool, args, false)
}
/// What the call would need if it were not rehearsed.
pub fn would_need(app: &App, tool: &str, args: &Value) -> Vec<Need> {
    of(app, tool, args, true)
}
fn of(app: &App, tool: &str, args: &Value, dry: bool) -> Vec<Need> {
    let Some(a) = as_read(tool, args) else { return vec![] };
    if a["dry_run"] == true && !dry {
        return vec![];
    }
    let doc = &app.engine.doc;
    if let Some(n) = of_the_person(app, tool, &a) {
        return vec![n];
    }
    match (tool, a["op"].as_str().unwrap_or("")) {
        ("command_run", _) => of(app, a["id"].as_str().unwrap_or(""), &a["args"], dry),
        ("batch", _) => a["ops"].as_array().into_iter().flatten().flat_map(|o| of(app, o["tool"].as_str().unwrap_or(""), &o["args"], dry)).collect(),
        ("macro", "run") => tools::macro_steps(&a).iter().flat_map(|(t, a)| of(app, t, a, dry)).collect(),
        (_, op) if moves(tool, op) => moved(app, tool, &a).into_iter().map(|on| (Move, on)).chain(places_of(app, tool, &a)).collect(),
        _ if listens(tool, &a) => vec![(Record, On::of("the microphone".into(), What::Microphone))],
        ("project", "take_over") => {
            let at = doc.path().unwrap_or_default();
            doc.holder().map(|h| (TakeOver, On::of(format!("{} from {h}", at.display()), What::Held(at, h.to_string())))).into_iter().collect()
        }
        ("project", "seal") if a["on"] == false && doc.sealed().is_some() => {
            let at = doc.path().unwrap_or_default();
            vec![(Unlock, On::of(at.display().to_string(), What::Lock(at)))]
        }
        // (keys of a film for whoever holds a certificate)
        ("deliver", "kdm") => vec![(Unlock, On::of(tools::deliver::kdm_for(&a), What::Lock(abs_path(a["path"].as_str().unwrap_or("")))))].into_iter().chain(On::files(files::replaces(app, tool, &a)).into_iter().map(|on| (Replace, on))).chain(places_of(app, tool, &a)).collect(),
        ("model", "generate") => asked(app, tool, &a),
        ("review", "sync") if a["service"].is_string() => asked(app, tool, &a).into_iter().chain(On::files(files::replaces(app, tool, &a)).into_iter().map(|on| (Replace, on))).chain(places_of(app, tool, &a)).collect(),
        ("media_release", _) if a["eject"] == true => {
            let v = a["volume"].as_str().unwrap_or("the disk");
            // (the disk that has this name at the moment)
            vec![(Eject, On { seen: volume(v), ..On::of(v.into(), What::Disk(v.into())) })]
        }
        _ => On::files(files::replaces(app, tool, &a)).into_iter().map(|on| (Replace, on)).chain(places_of(app, tool, &a)).collect(),
    }
}
/// A provider that the call runs.
fn asked(app: &App, tool: &str, a: &Value) -> Vec<Need> {
    tools::asks_provider(app, tool, a).map(|x| (Provider, On::of(x.to_string(), What::Provider(Box::new(x))))).into_iter().collect()
}
/// The folders of a call that agents have not been given.
fn places_of(app: &App, tool: &str, a: &Value) -> Vec<Need> {
    files::elsewhere(app, tool, a).iter().map(|d| (Place, On::folder(d))).collect()
}
/// Which disk is under a name: its root, without what is written there meanwhile.
fn volume(name: &str) -> Option<Seen> {
    Seen::of(&abs_path(name)).map(|s| s.alone())
}
/// Commands that keep what is run later under a name.
pub(crate) fn named(tool: &str) -> bool {
    matches!(tool, "macro" | "script" | "recipe" | "hook" | "device")
}
/// A name that the person wrote belongs to them: what they have put on a control, a key or into a link means what they meant. Whoever is an agent changes, takes or
/// removes it with their word, as a file of theirs (the same of what they have put on a control).
fn of_the_person(app: &App, tool: &str, a: &Value) -> Option<Need> {
    let (op, s) = (a["op"].as_str().unwrap_or(""), |k: &str| a[k].as_str().unwrap_or("").trim().to_string());
    let own = |by: &str| matches!(by, "person" | "cli" | "");
    let say = |r: Right, what: &'static str, name: String| Some((r, On::theirs(what, name)));
    match (tool, op) {
        // (a package of the library, which is kept aside)
        ("model", "install") if a["overwrite"] == true => tools::network_of_the_person(app, a).and_then(|n| say(Replace, "network", n)),
        _ if !named(tool) => None,
        ("macro", "set" | "rename" | "remove") => tools::macros::kept_by(&s("name")).filter(|b| own(b)).and_then(|_| say(if op == "set" { Replace } else { Move }, "macro", s("name"))),
        ("script", "save" | "remove") if op == "remove" || a["overwrite"] == true => scripts::load(&s("name")).ok().filter(|k| own(&k.by)).and_then(|_| say(if op == "save" { Replace } else { Move }, "script", s("name"))),
        ("recipe", "save" | "import" | "remove") => {
            let id = if op == "save" { a["recipe"]["id"].as_str().unwrap_or("").to_string() } else { s("id") };
            let replaces = op == "remove" || a["overwrite"] == true && a["to"] == "library";
            (replaces && tools::recipe_of_the_person(&id, a["path"].as_str())).then(|| (if op == "remove" { Move } else { Replace }, On::theirs("workflow", id)))
        }
        ("hook", "set" | "remove") => hooks::all().ok()?.into_iter().find(|h| h.name == s("name")).filter(|h| own(&h.by)).and_then(|_| say(if op == "set" { Replace } else { Move }, "hook", s("name"))),
        ("device", "midi_map" | "hid_map" | "osc_map" | "unmap" | "remove" | "page" | "protocol") => tools::device::theirs(app, a).and_then(|n| say(if op.ends_with("_map") { Replace } else { Move }, "control", n)),
        _ => None,
    }
}
/// What stands under the names that a call runs things by, or takes in to be run later: each with the mark of its text. What somebody is asked about is that and no other
/// (`Activity::as_read`, `Question`).
pub(crate) fn texts(app: &App, tool: &str, a: &Value) -> Vec<(String, String)> {
    let within = |t: &str, a: &Value| as_read(t, a).map_or(vec![], |a| texts(app, t, &a));
    let s = |k: &str| a[k].as_str().unwrap_or("").trim();
    match (tool, a["op"].as_str().unwrap_or("")) {
        ("command_run", _) => within(a["id"].as_str().unwrap_or(""), &a["args"]),
        ("batch", _) => a["ops"].as_array().into_iter().flatten().flat_map(|o| within(o["tool"].as_str().unwrap_or(""), &o["args"])).collect(),
        ("macro", "run") => {
            let own = tools::macros::read_now(s("name")).map(|h| (format!("macro '{}'", s("name")), h));
            own.into_iter().chain(tools::macro_steps(a).iter().flat_map(|(t, a)| within(t, a))).collect()
        }
        ("script", "run") if a["code"].is_null() => scripts::read_now(s("name")).map(|h| (format!("script '{}'", s("name")), h)).into_iter().collect(),
        ("recipe", "run" | "start") => tools::recipe_hash(app, s("id")).map(|h| (format!("recipe '{}'", s("id")), h)).into_iter().collect(),
        // (a file that holds what is run later)
        ("macro" | "recipe" | "device" | "prefs", "import" | "keymap_import") => {
            let f = abs_path(s("path"));
            pn_base::bounded::read(&f, pn_base::bounded::DOCUMENT).ok().map(|b| (format!("file '{}'", f.display()), plain::mark(&b))).into_iter().collect()
        }
        ("script", "intent") => {
            let m = a["args"].as_object().cloned().unwrap_or_default();
            scripts::intents::find(a["name"].as_str().unwrap_or("")).and_then(|i| i.call(&m)).map(|(t, a)| within(t, &a)).unwrap_or_default()
        }
        _ => vec![],
    }
}
/// What a call would move: every file, with where it goes.
fn moved(app: &App, tool: &str, a: &Value) -> Vec<On> {
    if tool == "media_manage" {
        let to = tools::manage_to(app, a);
        return tools::manage_goes(app, a).iter().map(|f| On::goes(f, Fate::To(to.clone()))).collect();
    }
    let s = |k: &str| a[k].as_str().unwrap_or("").to_string();
    let how = match a["op"].as_str() {
        Some("rename") => Fate::Named(s("name")),
        Some("trash") => Fate::Trash,
        Some("restore") => Fate::Back,
        _ => Fate::To(abs_path(&s("to"))),
    };
    vec![On::goes(&abs_path(&s("path")), how)]
}
thread_local! {
    /// What the running call of an agent may do with which files, each as it was when that was said.
    static GRANTED: std::cell::RefCell<Vec<Granted>> = const { std::cell::RefCell::new(vec![]) };
    /// The folders that it may write into besides, where they really are.
    static PLACES: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(vec![]) };
    /// The runs of providers that it may have.
    static PROVIDERS: std::cell::RefCell<Vec<providers::Asked>> = const { std::cell::RefCell::new(vec![]) };
}
/// Somebody agreed to this run of a provider, or the session may have them.
pub(crate) fn provider_agreed(x: &providers::Asked) -> bool {
    PROVIDERS.with_borrow(|p| p.contains(x))
}
pub(crate) fn places() -> Vec<PathBuf> {
    PLACES.with_borrow(Clone::clone)
}
type Granted = (Right, PathBuf, Option<Seen>);
/// Runs a call with what was agreed to; the files that it writes, moves or removes are compared with these.
pub(crate) fn granting<R>(needs: &[Need], f: impl FnOnce() -> R) -> R {
    struct Back(Vec<Granted>, Vec<PathBuf>, Vec<providers::Asked>);
    impl Drop for Back {
        fn drop(&mut self) {
            GRANTED.set(std::mem::take(&mut self.0));
            PLACES.set(std::mem::take(&mut self.1));
            PROVIDERS.set(std::mem::take(&mut self.2))
        }
    }
    let file = |n: &Need| match &n.1.what {
        What::File(f) | What::Goes(f, _) => vec![(n.0, pn_model::guard::plain(f), n.1.seen)],
        What::Pictures(_, l) => l.iter().map(|(f, s)| (n.0, pn_model::guard::plain(f), *s)).collect(),
        _ => vec![],
    };
    // (what was agreed to for the whole holds for its parts)
    let all = GRANTED.with_borrow(Clone::clone).into_iter().chain(needs.iter().flat_map(file)).collect();
    let dir = |n: &Need| if let What::Folder(_, real) = &n.1.what { Some(real.clone()) } else { None };
    let dirs = places().into_iter().chain(needs.iter().filter_map(dir)).collect();
    let runs = needs.iter().filter_map(|n| if let What::Provider(x) = &n.1.what { Some((**x).clone()) } else { None });
    let runs = PROVIDERS.with_borrow(Clone::clone).into_iter().chain(runs).collect();
    let _back = Back(GRANTED.replace(all), PLACES.replace(dirs), PROVIDERS.replace(runs));
    f()
}
fn granted(r: Right, f: &Path) -> Option<Option<Seen>> {
    let (me, now) = (pn_model::guard::plain(f), Seen::of(f));
    GRANTED.with_borrow(|g| g.iter().find(|g| g.0 == r && g.1 == me && g.2 == now).map(|g| g.2))
}
/// Somebody was asked whether this very file may be replaced, or the session may.
pub(crate) fn was_granted(f: &Path) -> bool {
    granted(Replace, f).is_some()
}
/// The same of moving, renaming or removing it. Asked right before: what is moved is what was shown.
pub(crate) fn may_go(app: &App, f: &Path) -> Result<()> {
    ensure!(!files::by_agent(app) || granted(Move, f).is_some(), "cannot move, rename or remove {}: it is another file than the one that somebody was asked about. Nothing was done with it", f.display());
    Ok(())
}
thread_local! {
    /// What the person agreed to for the running call, through the program that calls.
    static AGREED: std::cell::RefCell<Vec<Need>> = const { std::cell::RefCell::new(vec![]) };
}
/// Runs a call with what the person agreed to.
pub fn agreed<R>(needs: Vec<Need>, f: impl FnOnce() -> R) -> R {
    struct Back(Vec<Need>);
    impl Drop for Back {
        fn drop(&mut self) {
            AGREED.set(std::mem::take(&mut self.0))
        }
    }
    let _back = Back(AGREED.replace(needs));
    f()
}
/// What the person has to be asked about through the program that calls (`--allow ask`): a question, when nobody at this Mac can be asked and the call
/// needs a right that the session does not have. None: there is nothing to ask, or asking is not wanted.
pub fn question(app: &App, actor: &str, tool: &str, args: &Value) -> Option<(Vec<Need>, String)> {
    let client = actor.strip_prefix("agent:")?;
    if !app.asks.load(std::sync::atomic::Ordering::Relaxed) || app.activity.gated() {
        return None;
    }
    let needs = needed(app, tool, args);
    // (what the program that calls answers is no yes of the person to what they pay)
    if needs.is_empty() || unasked(app, &needs).is_ok() || needs.iter().any(|n| n.0 == Provider) {
        return None;
    }
    let set = settings(app);
    if needs.iter().any(|n| set(n.0) == "refuse") {
        return None;
    }
    let q = format!("{client} asks Pounce to {}. Allow it this once?", words(&needs));
    Some((needs, q))
}
/// What the settings of this Mac say of a right: "ask", "allow" or "refuse".
fn settings(app: &App) -> impl Fn(Right) -> &'static str {
    let all = app.prefs.read().clone().and_then(|h| h.list().ok()).unwrap_or_default();
    let is = move |id: &str, v: &str| all.iter().any(|x| x["id"] == id && x["value"] == v);
    let (refuse, allow, deaf) = (is("agent_rights", "refuse"), is("agent_rights", "allow"), is("agent_record", "refuse"));
    move |r| match r {
        _ if refuse => "refuse",
        Record if deaf => "refuse",
        Record | Provider => "ask",
        _ if allow => "allow",
        _ => "ask",
    }
}
/// Nobody can be asked: by what the call may run all the same, in words.
pub(crate) fn unasked(app: &App, needs: &[Need]) -> Result<String> {
    if needs.is_empty() {
        return Ok(String::new());
    }
    if let Some((_, on)) = needs.iter().find(|n| n.0 == Provider) {
        return Err(paid(&format!("cannot {}", Provider.words(on))));
    }
    if AGREED.with_borrow(|a| needs.iter().all(|n| a.contains(n))) {
        return Ok("the person allowed it, asked by the program that called".into());
    }
    let what = words(needs);
    let mut of: Vec<Right> = needs.iter().map(|n| n.0).collect();
    of.dedup();
    let said: Vec<&str> = of.iter().copied().map(settings(app)).collect();
    if said.contains(&"refuse") {
        bail!("cannot {what}: this Mac does not allow agents to (Settings > Agent, which is the person's to change). Nothing was done")
    }
    if said.iter().all(|s| *s == "allow") {
        return Ok("allowed by the settings of this Mac".into());
    }
    let have = app.rights.lock().clone();
    let mut lack: Vec<&str> = of.iter().zip(&said).filter(|(r, s)| **s != "allow" && !have.contains(r)).map(|(r, _)| r.id()).collect();
    lack.dedup();
    let mut ids: Vec<&str> = needs.iter().map(|n| n.0.id()).collect();
    ids.dedup();
    if lack.is_empty() {
        return Ok(format!("this session was started with --allow {}", ids.join(",")));
    }
    let why = match needs.iter().find(|n| !have.contains(&n.0)).map(|n| n.0) {
        Some(_) if needs.iter().any(|n| n.1.is_name()) => "a name that the person wrote is theirs; use another one",
        Some(Replace) => "this session did not make it, or it was changed since; write to another name",
        Some(Place) => "agents write into the folder of the project, the temporary folder and folders that the person has given them: Settings > Agent, or pounce mcp --folders",
        Some(TakeOver) => "project(op=save_as) keeps what is here under another name",
        Some(Move) => "copies can be made without it: media_manage op=copy, project_manager op=copy or duplicate; dry_run=true shows what would be done",
        _ => "the person can do it",
    };
    bail!("cannot {what}: a person decides about that, and nobody can be asked without a window ({why}). A session that may is started with pounce mcp --allow {}. Nothing was done", lack.join(","))
}
/// A job replaces files when it runs, not when it is queued or started.
fn later(tool: &str, a: &Value) -> bool {
    match tool {
        "render" => true,
        "command_run" => later(a["id"].as_str().unwrap_or(""), &a["args"]),
        "batch" => a["ops"].as_array().into_iter().flatten().any(|o| later(o["tool"].as_str().unwrap_or(""), &o["args"])),
        _ => false,
    }
}
/// What an agent gets when it does something that needs a right: "allowed", "asked" (the person) or "refused". The same order as `unasked`.
pub fn state(app: &App, client: &str, r: Right) -> &'static str {
    if let Some(s) = app.activity.state(client, r) {
        return s;
    }
    match settings(app)(r) {
        "refuse" => "refused",
        "allow" => "allowed",
        _ if app.rights.lock().contains(&r) => "allowed",
        _ => "refused",
    }
}
/// What went where, as the commands say it.
fn went(out: &Value) -> Vec<String> {
    let text = |v: &Value| v.as_str().map(str::to_string);
    let one = |old: &str, how: &str, new: &str| text(&out[new]).map(|n| format!("{} was {how} {n}", text(&out[old]).unwrap_or_else(|| "a project".into())));
    let list = match out {
        o if o["removed"].is_array() => return o["removed"].as_array().into_iter().flatten().filter_map(text).map(|f| format!("{f} was moved")).collect(),
        o if o["kept"].is_string() => one("removed", "put into", "kept"),
        o if o["renamed"].is_string() => one("from", "renamed to", "renamed"),
        o if o["moved"].is_string() => one("from", "moved to", "moved"),
        o if o["restored"].is_string() => one("from", "put back as", "restored"),
        _ => None,
    };
    list.into_iter().collect()
}
/// By whom a call of the command line was allowed.
pub(crate) const TYPED: &str = "by the command line, which counts as the person at this Mac";
/// What was done with a right: said in the reply, kept with the project. What the command did not do after all is not said.
pub(crate) fn tell(app: &App, actor: &str, (tool, args): (&str, &Value), needs: &[Need], by: &str, out: &mut Value) -> Vec<String> {
    let queued = later(tool, args);
    let mut moved = went(out);
    // photos are given their names when they are written: every picture of their kind that was there may have been one (`files::replaces`). What the
    // job writes is in its answer, and only those of them were replaced
    let needs: Vec<Need> = match written(tool, args, out) {
        Some(w) => needs.iter().flat_map(|n| replaced_of(n, &w)).collect(),
        None => needs.to_vec(),
    };
    let needs = &needs[..];
    let mut done = |(r, on): &Need| match r {
        Replace if queued => vec![format!("{on} is replaced when the job has rendered it: {by}")],
        Replace => vec![format!("{on} was replaced: {by}")],
        TakeOver => vec![format!("{} was taken over: {by}", on.replacen(" from ", ", open in ", 1))],
        Unlock if tool == "deliver" => out["keys"].is_number().then(|| format!("keys were given: {on}: {by}")).into_iter().collect(),
        Unlock => (out["sealed"] == false).then(|| format!("the lock of {on} was taken off: {by}")).into_iter().collect(),
        // a disk that is in use stays
        Eject => out["ejected"].is_string().then(|| format!("{on} was ejected: {by}")).into_iter().collect(),
        Record if tool == "device" => vec![format!("{on} is listened to: {by}")],
        // (the answer says where it is, and what it cost)
        Place => vec![],
        Provider => vec![format!("{on}: {by}")],
        Record => out["phase"].is_string().then(|| format!("{on} is recorded: {by}")).into_iter().collect(),
        // all of it with the first
        Move => std::mem::take(&mut moved).into_iter().map(|w| format!("{w}: {by}")).collect(),
    };
    let said: Vec<String> = needs.iter().flat_map(&mut done).collect();
    if !said.is_empty() {
        versions::notice(&app.project(), actor, &said);
        say(out, &said)
    }
    said
}
/// The files that a call of photos writes, as its answer says: `photo op=export` (written), a job of photos (`render op=add photos`: the names that it
/// writes), a still. None: another call, whose needs are what it does.
fn written(tool: &str, args: &Value, out: &Value) -> Option<std::collections::HashSet<PathBuf>> {
    let op = args["op"].as_str().unwrap_or("");
    let photos = (tool, op) == ("photo", "export") || (tool, op) == ("render", "add") && !args["photos"].is_null() || tool == "still_export" && op != "plan";
    if !photos {
        return None;
    }
    let rows = out["photos"].as_array().into_iter().flatten().filter_map(|r| r["path"].as_str());
    let files = out["files"].as_array().into_iter().flatten().filter_map(Value::as_str);
    Some(rows.chain(files).chain(out["path"].as_str()).map(PathBuf::from).collect())
}
/// What of a need was written by the call: a file that it wrote, those pictures of a sequence that it wrote; nothing else.
fn replaced_of(n: &Need, written: &std::collections::HashSet<PathBuf>) -> Vec<Need> {
    match (&n.0, &n.1.what) {
        (Replace, What::File(f)) => written.iter().any(|w| w == f).then(|| n.clone()).into_iter().collect(),
        (Replace, What::Pictures(_, l)) if l.iter().all(|x| written.contains(&x.0)) => vec![n.clone()],
        (Replace, What::Pictures(_, l)) => On::files(l.iter().map(|x| x.0.clone()).filter(|f| written.contains(f)).collect()).into_iter().map(|on| (Replace, on)).collect(),
        _ => vec![n.clone()],
    }
}
pub(crate) fn say(out: &mut Value, said: &[String]) {
    let Some(o) = out.as_object_mut().filter(|_| !said.is_empty()) else { return };
    let mut all = o.get("allowed").and_then(Value::as_array).cloned().unwrap_or_default();
    for s in said.iter().map(|s| json!(s)) {
        if !all.contains(&s) {
            all.push(s)
        }
    }
    o.insert("allowed".into(), all.into());
}
impl App {
    /// Rights of this session, from its start (`--allow`).
    pub fn allow(&self, rights: &str) -> Result<()> {
        let words: Vec<&str> = rights.split(',').map(str::trim).filter(|w| !w.is_empty()).collect();
        // ask: the person is asked through the program, where that can show a question
        if words.contains(&"ask") {
            self.asks.store(true, std::sync::atomic::Ordering::Relaxed)
        }
        // the command line reviews recipes (not a right of agents, and no part of "all")
        if words.contains(&"review") {
            self.may_review.store(true, std::sync::atomic::Ordering::Relaxed)
        }
        // and lets assistants in
        if words.contains(&"assistants") {
            self.may_connect.store(true, std::sync::atomic::Ordering::Relaxed)
        }
        // and switches connections on
        if words.contains(&"connections") {
            self.may_open.store(true, std::sync::atomic::Ordering::Relaxed)
        }
        self.rights.lock().extend(parse(&words.into_iter().filter(|w| !matches!(*w, "ask" | "review" | "assistants" | "connections")).collect::<Vec<_>>().join(","))?);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    const WORDS: &[&str] = &[
        "move", "rename", "trash", "remove", "delete", "restore", "clear", "empty", "forget", "unmark", "cancel", "discard", "eject", "detach", "revert", "reset", "release",
        "replace", "close", "take", "undo", "unlink", "unpair", "purge", "relink", "erase", "wipe", "drop",
    ];
    /// A new operation says what it does with files before it is there.
    #[test]
    fn every_command_says_what_it_does_with_files() {
        let mut bad = vec![];
        let says = |w: &str| w.split('_').any(|w| WORDS.contains(&w));
        for t in tools::all().iter().filter(|t| !t.read_only) {
            let ops: Vec<&str> = if t.ops.is_empty() && says(t.name) { vec![""] } else { t.ops.iter().copied().filter(|o| says(o)).collect() };
            bad.extend(ops.into_iter().filter(|o| touch(t.name, o).is_none()).map(|o| format!("{} op={o} is not in TOUCHES", t.name)));
        }
        // and nothing else is in there, nothing twice
        let mut seen = std::collections::HashSet::new();
        for (tool, ops, _) in TOUCHES {
            let t = find(tool).unwrap_or_else(|| panic!("no tool {tool}"));
            for op in *ops {
                if !seen.insert((*tool, *op)) || !(op.is_empty() && t.ops.is_empty() || t.ops.contains(op)) {
                    bad.push(format!("{tool} op={op} is in TOUCHES twice, or is none"));
                }
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
    /// The note of an export of photos ("allowed: … was replaced") names what this job replaced: before it ran, every picture of its kind in the folder
    /// might have been one of its names (`files::replaces`), also those that another export wrote there a moment before.
    #[test]
    fn a_note_of_photos_names_only_what_the_job_replaced() {
        let _home = pn_base::Home::new();
        let dir = std::env::temp_dir().join(format!("pn-rights-notes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let names = ["a.jpg", "b.jpg", "DSC_0001.jpg", "DSC_0002.jpg", "DSC_0003.jpg", "DSC_0004.jpg", "DSC_0005.jpg"];
        let at: Vec<PathBuf> = names.iter().map(|n| dir.join(n)).collect();
        at.iter().for_each(|f| std::fs::write(f, b"x").unwrap());
        let needs: Vec<Need> = On::files(at.clone()).into_iter().map(|on| (Replace, on)).collect();
        assert_eq!(needs.len(), 3, "two files and the pictures together");
        let app = crate::App::new(pn_engine::Engine::new());
        let said = |tool: &str, args: Value, mut out: Value| tell(&app, "agent:t", (tool, &args), &needs, "by the test", &mut out);
        let path = |i: usize| json!(at[i]);
        let export = said("photo", json!({"op": "export", "folder": dir, "overwrite": true}), json!({"photos": [{"path": path(0)}, {"path": path(3)}]}));
        assert_eq!(export, [format!("{} was replaced: by the test", at[0].display()), format!("{} was replaced: by the test", at[3].display())]);
        let queued = said("render", json!({"op": "add", "photos": "A", "path": dir, "overwrite": true}), json!({"files": [path(1)]}));
        assert_eq!(queued, [format!("{} is replaced when the job has rendered it: by the test", at[1].display())]);
        let all = said("photo", json!({"op": "export", "folder": dir, "overwrite": true}), json!({"photos": (2..7).map(path).map(|p| json!({"path": p})).collect::<Vec<_>>()}));
        assert!(all.len() == 1 && all[0].contains("DSC_[0001-0005].jpg (5 pictures)"), "{all:?}");
        drop(app);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn the_documents_say_the_same() {
        let doc = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/research/mcp-spec.md")).unwrap();
        let mut n = 0;
        for (tool, ops, t) in TOUCHES {
            let (what, asks, right) = match t {
                Touch::Moves => ("files of the person change their place or name, or go", "files", "move"),
                Touch::Takes => ("the project is taken from another process", "project", "take_over"),
                Touch::Ejects => ("a disk is ejected, with eject=true", "files", "eject"),
                Touch::Records => ("none, but the microphone is opened, or macOS is asked for it", "the microphone", "record"),
                Touch::Opens => ("another project takes the place of this one", "project", "none"),
                Touch::New => ("none: new files only", "nothing", "none"),
                Touch::Own => ("files of Pounce's own", "nothing", "none"),
                Touch::Project => ("none: a part of the project", "nothing", "none"),
            };
            // (a public document: it does not tell of what is held back)
            let held = |o: &&str| *tool == "model" && tools::generate::OPS.contains(o) && crate::doors::HELD.contains(&crate::doors::Door::Providers);
            let ops: Vec<&str> = ops.iter().copied().filter(|o| !held(o)).collect();
            let line = format!("| `{tool}` | {} | {what} | {asks} | {right} |", ops.join(", "));
            assert!(doc.contains(&line), "docs/research/mcp-spec.md 6.15 lacks\n{line}");
            n += 1;
        }
        let sect = |at: &str| {
            let s = &doc[doc.find(at).unwrap()..];
            let end = [s[8..].find("\n## "), s[8..].find("\n### ")].into_iter().flatten().min();
            &s[..end.map_or(s.len(), |i| i + 8)]
        };
        assert_eq!(sect("### 6.15").lines().filter(|l| l.starts_with("| `")).count(), n, "a line there that is not in TOUCHES");
    }
}
