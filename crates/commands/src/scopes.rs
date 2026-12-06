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
            // (as its calls have it: `doors::agent_name`)
            by.push((plain::name(&who.replace('+', " "), 200).to_lowercase(), set));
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
        ("playback" | "help", _) => op != "write",
        // (and not what others have: their work that goes on, the film that they share, what is kept for them)
        ("collab", "follow") | ("audio_monitor", "speakers") => true,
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
        | ("audio_process", "bounce" | "separate")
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
        // a script of Python can do whatever its person can; one of JavaScript has the commands alone, each a call of its own
        ("script", "run") if a["dry_run"] != true && !tools::script::commands_alone(&a) => ALL.into_iter().for_each(put),
        ("script", "run") => put(Read),
        ("script", "intent") => {
            if let Ok((t, a)) = scripts::intents::find(a["name"].as_str().unwrap_or("")).and_then(|i| i.call(&a["args"].as_object().cloned().unwrap_or_default())) {
                needed(app, t, &a).into_iter().for_each(|(s, w)| _ = out.entry(s).or_insert(w))
            }
        }
        // (a file of its own, also when it is only tried)
        ("script", "client") => [Edit, Files].into_iter().for_each(put),
        ("script", "examples" | "intents" | "stop") | ("device", "discover" | "learn") => put(Read),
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
                if !files || !matches!(tool, "frame_save" | "report" | "interchange" | "diagnostics" | "light_report") && (tool, op) != ("deliver", "upload") {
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
/// What came from elsewhere, and nobody knows from whom, may do: as little as the least of those who could have left it.
const LEAST: [Scope; 2] = [Read, Edit];
const NOBODY: &str = "Nobody knows who has made this (of before 0.4, or by somebody who was removed since), and such a thing looks at the project and edits it, no more. The person makes it theirs once they have read it: macro(op=set, name, steps), script(op=save), recipe(op=save) with what is in it. Nothing was done";
/// It was not done because nobody knows who has made what runs.
pub fn nobody_knows(e: &str) -> bool {
    e.contains("Nobody knows who has made this")
}
/// Who decides about limits.
const WHOSE: &str = "The person decides about that (Settings > Agent; without a window pounce mcp --scopes and --folders). Nothing was done";
const GUEST: &str = "A device of another machine sees what belongs to the project, unless it was paired to write files (Settings > Remote agents). Nothing was done";
/// Words of tools and operations that read what the person keeps for every project, not what belongs to one: saved looks (`grade op=saved`), presets
/// of nodes, renders, photo exports, ingests, sizes, projects, settings and plug-ins (`… op=presets`, `preset_list`, `export_presets`, `ingest_presets`,
/// `render_preset`), templates of titles and projects (`template_list`, `project_template`), macros of compositions (`macro_list`), the libraries of
/// projects. One word of the tool's or the operation's name is enough, so a library that is added under such a name is the person's from the beginning.
const LIBRARY: &[&str] = &["saved", "preset", "presets", "template", "templates", "library", "macro", "macros", "recipe", "recipes", "favourite", "favourites"];
/// What a call tells of this Mac and of the person rather than of the project: their other projects, settings, hooks, scripts, macros and recipes, devices and
/// pairings, other programs, what agents were told, the window. A device of another machine that may only look sees what belongs to the project (`GUEST`), and
/// none of this, whatever it is wrapped in (judged-eb44a8e0e-j 13). The name of what it reads, or None.
pub(crate) fn of_this_mac(tool: &str, args: &Value) -> Option<String> {
    let a = rights::as_read(tool, args)?;
    let op = a["op"].as_str().unwrap_or("");
    let mac = match (tool, op) {
        ("command_run", _) => return find(a["id"].as_str().unwrap_or("")).and_then(|_| of_this_mac(a["id"].as_str().unwrap_or(""), &a["args"])),
        ("batch", _) => return a["ops"].as_array().into_iter().flatten().find_map(|o| of_this_mac(o["tool"].as_str().unwrap_or(""), &o["args"])),
        ("project", "recent" | "opened") => true,
        ("script", "examples" | "intents") => false,
        ("hook" | "script" | "macro" | "recipe" | "prefs" | "remote" | "assistants" | "diagnostics" | "project_manager" | "ui_snapshot" | "ui_control" | "device" | "shared_bin" | "tasks", _) => true,
        // the person's own presets, LUTs and sounds, and the disks of this Mac (judged-095ae249f-t 9, 10)
        ("library" | "lut" | "sound_library", _) | ("media_browse", "luts" | "volumes") => true,
        // and their other libraries, whatever tool keeps them (judged-849e6994b-w 8): what a tool or an operation of saved looks, presets, templates,
        // macros, recipes or favourites reads, and the profiles of lenses
        ("lens", "list") => true,
        _ => [tool, op].iter().any(|n| n.split('_').any(|w| LIBRARY.contains(&w))),
    };
    mac.then(|| if op.is_empty() { tool.to_string() } else { format!("{tool} op={op}") })
}
/// Where the project lies, and its media.
fn of_project(p: &Project) -> Vec<PathBuf> {
    let dir = |f: &str| Path::new(f).parent().filter(|d| d.is_absolute() && d.parent().is_some()).map(pn_model::guard::plain);
    let all: BTreeSet<PathBuf> = p.media.values().filter_map(|m| dir(&m.path)).chain(dir(&p.path)).collect();
    all.into_iter().collect()
}
/// The folders that whoever calls is held to (`pn_model::fence`): a call says nothing outside of them, and nothing outside of them comes into the project.
pub(crate) fn fence(app: &App, actor: &str) -> Option<Arc<pn_model::fence::Fence>> {
    let client = actor.strip_prefix("agent:")?;
    let (set, session) = (app.limits.read().clone(), app.session_limits.read().clone());
    // a device of another machine that was not given files sees what belongs to the project, and nothing else of this Mac
    // (so does what nobody knows who has made it)
    let guest = crate::remote::limit(app, client).is_some_and(|s| !s.contains(&Files)) || crate::doors::is_unknown(client);
    if set.folders.is_empty() && session.folders.is_empty() && !guest {
        return None;
    }
    let p = app.project();
    // LUTs of the library; where stills and recordings of a project go that has no file yet
    let own = [support_dir().join("LUTs"), support_dir().join("Stills").join(&p.uuid), support_dir().join("Sound")];
    let own = if p.path.is_empty() { &own[..] } else { &own[..2] };
    let folders = set.with(&session, client).1;
    if !guest {
        return Some(Arc::new(pn_model::fence::Fence::new(&folders, own, WHOSE)));
    }
    // (both, where the person has limited agents to folders as well)
    let of = |folders| Limits { by: vec![], folders };
    let folders = of(folders).with(&of(of_project(&p)), client).1;
    Some(Arc::new(pn_model::fence::Fence::new(&folders, own, GUEST)))
}
/// Those of everybody who stands behind a call: what one of them may not reach is not reached.
pub(crate) fn fences<'a>(app: &App, who: impl Iterator<Item = &'a str>) -> Option<Arc<pn_model::fence::Fence>> {
    who.filter_map(|w| fence(app, w)).reduce(|a, b| Arc::new(pn_model::fence::Fence::clone(&a).and(Some(b))))
}
/// The same for what a server does itself, without the command (a job of its own that is stopped).
pub fn allowed(app: &App, actor: &str, tool: &str, args: &Value) -> Result<()> {
    let t = find(tool).with_context(|| format!("there is no tool '{tool}'"))?;
    admit(app, t, &Args::new(args.clone())?, actor)
}
/// Before a call of an agent runs.
pub(crate) fn admit(app: &App, t: &ToolDef, a: &Args, actor: &str) -> Result<()> {
    let Some(client) = actor.strip_prefix("agent:") else { return Ok(()) };
    let (set, session) = (app.limits.read().clone(), app.session_limits.read().clone());
    // (of another machine: what it was paired for)
    let unknown = crate::doors::is_unknown(client);
    let paired = if unknown { Some(LEAST.into_iter().collect()) } else { crate::remote::limit(app, client) };
    if set.is_empty() && session.is_empty() && paired.is_none() {
        return Ok(());
    }
    let (scopes, folders) = set.with(&session, client);
    // (what came in a file is no program that does something by itself: it reads where programs may, and what it does is done by whoever runs it)
    let scopes = scopes.filter(|_| !client.starts_with(crate::doors::IMPORTED) || unknown);
    let scopes = match (scopes, paired) {
        (Some(a), Some(b)) => Some(a.intersection(&b).copied().collect()),
        (a, b) => a.or(b),
    };
    let whose = if unknown { NOBODY } else { WHOSE };
    if let Some(have) = scopes {
        for (s, w) in needed(app, t.name, a.raw()) {
            let has = if have.is_empty() { "nothing".into() } else { have.iter().map(|s| s.id()).collect::<Vec<_>>().join(", ") };
            ensure!(have.contains(&s), "not allowed: {w} needs the scope {}, {} has {has}. {whose}", s.id(), if unknown { "it" } else { client });
        }
    }
    // (a device that may write files is no guest: `fence`. What it makes or changes is held to its scopes and rights, as that of every agent)
    if crate::remote::limit(app, client).is_some_and(|s| !s.contains(&Files))
        && let Some(w) = of_this_mac(t.name, a.raw())
        && needed(app, t.name, a.raw()).keys().all(|s| *s == Read)
    {
        bail!("not allowed: {w} tells of this Mac and the person, not of the project. {GUEST}")
    }
    if let Some(f) = fence(app, actor) {
        // whoever has the hand in the window goes wherever a person goes
        let hand = t.name == "ui_control" && !matches!(a.op(), "" | "state" | "menu") || t.name == "command_run" && a.str("id").is_some_and(|i| find(i).is_none());
        let list = || if folders.is_empty() { "those of the project".into() } else { folders.iter().map(|d| d.display().to_string()).collect::<Vec<_>>().join(", ") };
        let python = t.name == "script" && a.op() == "run" && !tools::script::commands_alone(a.raw());
        ensure!(!python, "not allowed: a script of Python reaches every file; {client} is held to folders ({}). {whose}", list());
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
    let scopes = match (scopes, crate::remote::limit(app, c)) {
        (Some(a), Some(b)) => Some(a.intersection(&b).copied().collect()),
        (a, b) => a.or(b),
    };
    let mut o = json!({"scopes": scopes.map_or_else(|| ALL.map(Scope::id).to_vec(), |s| s.iter().map(|x| x.id()).collect())});
    if !set.folders.is_empty() || !session.folders.is_empty() {
        o["folders"] = json!(folders)
    }
    o["writes_into"] = json!(files::told_of(app));
    o
}
/// The settings say nothing of an agent any more that was removed: another one of its name has nothing of it.
pub(crate) fn forgotten(app: &App, client: &str) -> Result<()> {
    let Some(h) = app.prefs.read().clone() else { return Ok(()) };
    let list = h.list()?;
    let Some(t) = list.iter().find(|x| x["id"] == "agent_scopes").and_then(|x| x["value"].as_str()) else { return Ok(()) };
    let its = |p: &&str| p.split_once(':').is_some_and(|(who, _)| who.trim().to_lowercase() == client.to_lowercase());
    let parts: Vec<&str> = t.split([';', '\n']).map(str::trim).filter(|p| !p.is_empty()).collect();
    if !parts.iter().any(|p| its(&p)) {
        return Ok(());
    }
    let left = parts.into_iter().filter(|p| !its(p)).collect::<Vec<_>>().join("; ");
    h.set(&[("agent_scopes".to_string(), json!(left))].into_iter().collect())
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
