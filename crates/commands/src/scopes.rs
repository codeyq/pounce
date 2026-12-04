//! What a connected program may do at all (mcp-permissions): scopes of each client (read, edit, render, files, delete), and the folders that its calls may
//! name. Both are the person's: settings of this Mac (`agent_scopes`, `agent_folders`), or given with the start of a session without a window. Nothing that
//! is set here gives a right that is asked about (`rights`): it only takes away. A person, in the window or at the terminal, is not limited.
use crate::*;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scope {
    /// Look: the project, media, pictures, numbers.
    Read,
    /// Change the project, what undo takes back.
    Edit,
    /// Make films, proxies and copies, which takes the machine for a while.
    Render,
    /// Write files, or move them.
    Files,
    /// Take something away: clips, media, files, things of the library.
    Delete,
}
use Scope::*;
pub const ALL: [Scope; 5] = [Read, Edit, Render, Files, Delete];
impl Scope {
    pub fn id(self) -> &'static str {
        ["read", "edit", "render", "files", "delete"][self as usize]
    }
}
/// What is set. Empty: no limit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Limits {
    by: Vec<(String, BTreeSet<Scope>)>,
    folders: Vec<PathBuf>,
}
impl Limits {
    /// `scopes`: "cursor: read, edit; *: read" (a program by its name, * every other one; without a name everybody; all, none). `folders`: one in a line.
    pub fn parse(scopes: &str, folders: &str) -> Result<Limits> {
        let mut by: Vec<(String, BTreeSet<Scope>)> = vec![];
        for part in scopes.split([';', '\n']).map(str::trim).filter(|p| !p.is_empty()) {
            let (who, what) = part.split_once(':').unwrap_or(("*", part));
            let mut set = BTreeSet::new();
            for w in what.split([',', ' ']).map(str::trim).filter(|w| !w.is_empty()) {
                match w {
                    "all" => set.extend(ALL),
                    "none" => {}
                    w => _ = set.insert(ALL.into_iter().find(|s| s.id() == w).with_context(|| format!("'{w}' is not a scope; there are {}, all and none", ALL.map(Scope::id).join(", ")))?),
                }
            }
            ensure!(!what.trim().is_empty(), "'{part}' names no scope; none says that a program may do nothing");
            by.push((who.trim().to_lowercase(), set));
        }
        let mut dirs = vec![];
        for f in folders.split(['\n', ';']).map(str::trim).filter(|f| !f.is_empty()) {
            ensure!(f.starts_with('/') || f.starts_with('~'), "'{f}' is not a folder from its root (/Volumes/Work)");
            dirs.push(pn_model::guard::plain(Path::new(f)));
        }
        Ok(Limits { by, folders: dirs })
    }
    pub fn is_empty(&self) -> bool {
        self.by.is_empty() && self.folders.is_empty()
    }
    /// The scopes of a client; None: every one.
    pub fn of(&self, client: &str) -> Option<&BTreeSet<Scope>> {
        let c = client.to_lowercase();
        let hit = |n: &str| self.by.iter().find(|b| b.0 == n).map(|b| &b.1);
        hit(&c).or_else(|| hit("*"))
    }
    pub fn folders(&self) -> &[PathBuf] {
        &self.folders
    }
    /// Both, as tight as the tighter one.
    fn with(&self, o: &Limits, client: &str) -> (Option<BTreeSet<Scope>>, Vec<PathBuf>) {
        let s = match (self.of(client), o.of(client)) {
            (Some(a), Some(b)) => Some(a.intersection(b).copied().collect()),
            (a, b) => a.or(b).cloned(),
        };
        // a folder counts when both know it
        let inside = |f: &PathBuf, l: &[PathBuf]| l.is_empty() || l.iter().any(|d| f.starts_with(d));
        let mut f: Vec<PathBuf> = self.folders.iter().filter(|f| inside(f, &o.folders)).chain(o.folders.iter().filter(|f| inside(f, &self.folders))).cloned().collect();
        f.sort();
        f.dedup();
        (s, f)
    }
}
/// Words of operations that take something away.
const AWAY: &[&str] = &["delete", "remove", "trash", "clear", "forget", "unregister", "empty", "lift", "extract", "cut"];
pub(crate) fn takes_away(tool: &str, op: &str) -> bool {
    // (to cut to another angle, and the cuts of a list, take nothing away)
    let word = |w: &str| AWAY.contains(&w) && (w != "cut" || matches!(tool, "edit" | "gap"));
    op.split('_').any(word) && !matches!((tool, op), ("media_manage", "extract_audio") | ("grade_node", "extract") | ("privacy", _))
}
/// Operations of tools that change something, and only look.
const LOOKS: &[&str] = &[
    "get", "list", "info", "status", "state", "presets", "preset", "spaces", "cameras", "rows", "columns", "events", "markers", "find", "contents", "verify", "plan", "report", "check", "compare", "log", "lists", "formats", "validate",
    "versions", "recent", "suggest", "search", "show", "unused", "duplicates", "fonts", "animations", "topics", "library_list", "library_check", "preset_list", "template_list", "saved", "volumes", "luts", "cdl", "styles", "unmatched",
    "help", "facts", "missing", "measure", "loudness", "expand", "source", "uses", "elsewhere", "takes", "prompt", "devices", "missing_fonts", "ingest_presets", "spectrum", "spectrogram", "phase", "layers", "silence", "state_of", "tasks", "score", "review", "changes", "judge", "scan", "visual",
];
fn reads(tool: &str, op: &str) -> bool {
    match (tool, op) {
        // they change what this session does, not the project
        ("playback" | "tasks" | "collab" | "audio_monitor" | "help", _) => op != "write",
        ("cache", _) => !matches!(op, "render" | "keep" | "clear"),
        _ => LOOKS.contains(&op),
    }
}
pub(crate) fn renders(tool: &str, op: &str, a: &Value) -> bool {
    match (tool, op) {
        ("render", "add" | "patch") => a["start"] != false,
        ("render", "start" | "resume")
        | ("render_in_place", "start")
        | ("media_proxy", "generate" | "optimize" | "watch" | "auto")
        | ("media_transcode", "start")
        | ("media_manage", "transcode" | "extract_audio")
        | ("variant", "render")
        | ("audio_process", "bounce")
        | ("cache", "render" | "keep") => true,
        _ => false,
    }
}
/// The scopes that a call needs, with what needs them; whatever it is wrapped in.
pub fn needed(app: &App, tool: &str, args: &Value) -> BTreeMap<Scope, String> {
    let mut out = BTreeMap::new();
    let Some(t) = find(tool) else { return out };
    let Some(a) = rights::as_read(tool, args) else { return out };
    let op = a["op"].as_str().unwrap_or("");
    let what = if op.is_empty() { tool.to_string() } else { format!("{tool} op={op}") };
    let mut put = |s: Scope| _ = out.entry(s).or_insert_with(|| what.clone());
    match (tool, op) {
        // a command of the interface can be any of them
        ("command_run", _) if a["id"].as_str().is_some_and(|i| find(i).is_none()) => ALL.into_iter().for_each(put),
        ("command_run", _) => return needed(app, a["id"].as_str().unwrap_or(""), &a["args"]),
        ("batch", _) => {
            for o in a["ops"].as_array().into_iter().flatten() {
                needed(app, o["tool"].as_str().unwrap_or(""), &o["args"]).into_iter().for_each(|(s, w)| _ = out.entry(s).or_insert(w))
            }
        }
        ("macro", "run") => {
            for (t, a) in tools::macro_steps(&a) {
                needed(app, &t, &a).into_iter().for_each(|(s, w)| _ = out.entry(s).or_insert(w))
            }
        }
        // what the steps of a workflow are is seen when they run: each is a call of its own
        ("ui_control", "state" | "menu") => put(Read),
        // the hand of an agent in the window can do whatever a person can
        ("ui_control", "command" | "act" | "script" | "gesture") => ALL.into_iter().for_each(put),
        ("ui_control", _) => put(Read),
        _ if t.read_only => put(Read),
        _ => {
            let dry = a["dry_run"] == true;
            let files = files::writes(app, tool, &a);
            let reads = !files && reads(tool, op);
            if reads || dry {
                put(Read)
            } else {
                if !files || !matches!(tool, "frame_save" | "report" | "interchange" | "diagnostics" | "light_report") {
                    put(Edit)
                }
                if files || rights::moves(tool, op) {
                    put(Files)
                }
                if renders(tool, op, &a) {
                    put(Render)
                }
                // (a difference can be any change)
                if takes_away(tool, op) || (tool, op) == ("diff", "apply") {
                    put(Delete)
                }
            }
        }
    }
    out
}
/// Who decides about limits.
const WHOSE: &str = "The person decides about that (Settings > Agent; without a window pounce mcp --scopes and --folders). Nothing was done";
/// The folders that whoever calls is held to (`pn_model::fence`): a call says nothing outside of them, and nothing outside of them comes into the project.
pub(crate) fn fence(app: &App, actor: &str) -> Option<Arc<pn_model::fence::Fence>> {
    let client = actor.strip_prefix("agent:")?;
    let (set, session) = (app.limits.read().clone(), app.session_limits.read().clone());
    if set.folders.is_empty() && session.folders.is_empty() {
        return None;
    }
    let p = app.project();
    // LUTs of the library; where stills and recordings of a project go that has no file yet
    let own = [support_dir().join("LUTs"), support_dir().join("Stills").join(&p.uuid), support_dir().join("Sound")];
    let own = if p.path.is_empty() { &own[..] } else { &own[..2] };
    Some(Arc::new(pn_model::fence::Fence::new(&set.with(&session, client).1, own, WHOSE)))
}
/// Before a call of an agent runs.
pub(crate) fn admit(app: &App, t: &ToolDef, a: &Args, actor: &str) -> Result<()> {
    let Some(client) = actor.strip_prefix("agent:") else { return Ok(()) };
    let (set, session) = (app.limits.read().clone(), app.session_limits.read().clone());
    if set.is_empty() && session.is_empty() {
        return Ok(());
    }
    let (scopes, folders) = set.with(&session, client);
    let whose = WHOSE;
    if let Some(have) = scopes {
        for (s, w) in needed(app, t.name, a.raw()) {
            let has = if have.is_empty() { "nothing".into() } else { have.iter().map(|s| s.id()).collect::<Vec<_>>().join(", ") };
            ensure!(have.contains(&s), "not allowed: {w} needs the scope {}, {client} has {has}. {whose}", s.id());
        }
    }
    if let Some(f) = fence(app, actor) {
        // whoever has the hand in the window goes wherever a person goes
        let hand = t.name == "ui_control" && !matches!(a.op(), "" | "state" | "menu") || t.name == "command_run" && a.str("id").is_some_and(|i| find(i).is_none());
        let list = || folders.iter().map(|d| d.display().to_string()).collect::<Vec<_>>().join(", ");
        ensure!(!hand, "not allowed: {} is the hand of a person in the window, which reaches every file; {client} is held to folders ({}). {whose}", t.name, list());
        let named = files::named(app, t.name, a.raw()).into_iter().map(|n| n.to_string_lossy().into_owned());
        if let Some(n) = files::mentioned(t.name, a.raw()).into_iter().chain(named).find(|n| !f.may_name(n)) {
            return Err(f.refused(&n));
        }
    }
    Ok(())
}
/// What a client has, as `app_info(topic=server)` says it.
pub(crate) fn of(app: &App, client: Option<&str>) -> Value {
    let Some(c) = client else { return json!({"scopes": ALL.map(Scope::id)}) };
    let (set, session) = (app.limits.read().clone(), app.session_limits.read().clone());
    let (scopes, folders) = set.with(&session, c);
    let mut o = json!({"scopes": scopes.map_or_else(|| ALL.map(Scope::id).to_vec(), |s| s.iter().map(|x| x.id()).collect())});
    if !set.folders.is_empty() || !session.folders.is_empty() {
        o["folders"] = json!(folders)
    }
    o
}
impl App {
    /// The limits of this Mac (its settings).
    pub fn set_limits(&self, scopes: &str, folders: &str) -> Result<()> {
        *self.limits.write() = Limits::parse(scopes, folders)?;
        Ok(())
    }
    /// Limits of this session, from its start (`--scopes`, `--folders`); they hold beside those of the Mac.
    pub fn limit_session(&self, scopes: &str, folders: &str) -> Result<()> {
        *self.session_limits.write() = Limits::parse(scopes, folders)?;
        Ok(())
    }
}
