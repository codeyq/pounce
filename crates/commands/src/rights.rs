//! What an agent does only when a person said that it may, one rule with and without a window: replacing files that this session did not make,
//! wherever they lie (what the agent opens does not decide what it may replace; other projects, their media and what a camera wrote it never replaces), moving, renaming or removing files of the person, taking a project away from another process, ejecting disks, taking off the lock of a project (then its file is written so that anybody reads it).
//! What each command does with files that are there is in `TOUCHES`. In the window the person is asked
//! (Settings › Agent: ask, allow, refuse). Without a window nobody can be asked: it is refused, unless the settings of this Mac allow it or the
//! session was started with the right (`pounce mcp --allow replace,move,take_over,eject,unlock`). What was done with a right is said in the reply and in the
//! history of the project. An agent that operates the interface has no more rights there than elsewhere. A person, in the window or at the terminal, decides on their own.
use crate::*;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Right {
    Replace,
    TakeOver,
    Eject,
    Move,
    /// The lock that a person has put on a project, with its key.
    Unlock,
}
use Right::*;
pub const ALL: [Right; 5] = [Replace, TakeOver, Eject, Move, Unlock];
impl Right {
    pub fn id(self) -> &'static str {
        ["replace", "take_over", "eject", "move", "unlock"][self as usize]
    }
    fn words(self, on: &str) -> String {
        match self {
            Replace => format!("replace {on}"),
            TakeOver => format!("take {on}"),
            Eject => format!("eject {on}"),
            Move => format!("move, rename or remove {on}"),
            Unlock => format!("take the lock off {on}"),
        }
    }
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
    ("project", &["close"], Touch::Opens),
    // the one that is open goes back to its file; what was not saved stays in the history, or is kept as anywhere
    ("project", &["revert"], Touch::Opens),
    ("project_package", &["restore"], Touch::Opens),
    ("project_manager", &["library_restore"], Touch::New),
    // the picture of the wipe, beside the project, under a name that is free
    ("mask", &["wipe"], Touch::New),
    // the list of libraries; the files stay
    ("project_manager", &["library_remove"], Touch::Own),
    ("lut", &["remove", "restore"], Touch::Own),
    ("grade", &["saved_remove"], Touch::Own),
    ("grade_node", &["preset_remove"], Touch::Own),
    ("sizing", &["preset_remove"], Touch::Own),
    ("sizing", &["reset"], Touch::Project),
    ("library", &["reset", "remove", "restore"], Touch::Own),
    ("color_manage", &["unregister", "keep"], Touch::Own),
    ("render_preset", &["remove", "restore"], Touch::Own),
    ("project_template", &["remove", "preset_remove"], Touch::Own),
    ("macro", &["cancel", "rename", "remove"], Touch::Own),
    ("media_manage", &["ingest_remove", "ingest_restore"], Touch::Own),
    ("recipe", &["remove"], Touch::Own),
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
    ("audio_process", &["remove_silence"], Touch::Project),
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
pub fn touch(tool: &str, op: &str) -> Option<Touch> {
    TOUCHES.iter().find(|t| t.0 == tool && t.1.contains(&op)).map(|t| t.2)
}
/// Files of the person change their place or name, or go.
pub fn moves(tool: &str, op: &str) -> bool {
    touch(tool, op) == Some(Touch::Moves)
}
pub(crate) fn words(needs: &[(Right, String)]) -> String {
    needs.iter().map(|(r, on)| r.words(on)).collect::<Vec<_>>().join(", ")
}
/// "replace,eject", or "all".
pub fn parse(s: &str) -> Result<Vec<Right>> {
    if s.trim() == "all" {
        return Ok(ALL.into());
    }
    let one = |w: &str| ALL.into_iter().find(|r| r.id() == w).with_context(|| format!("no right '{w}'. Rights: {}, or all", ALL.map(Right::id).join(", ")));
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
pub fn needed(app: &App, tool: &str, args: &Value) -> Vec<(Right, String)> {
    of(app, tool, args, false)
}
/// What the call would need if it were not rehearsed.
pub fn would_need(app: &App, tool: &str, args: &Value) -> Vec<(Right, String)> {
    of(app, tool, args, true)
}
fn of(app: &App, tool: &str, args: &Value, dry: bool) -> Vec<(Right, String)> {
    let Some(a) = as_read(tool, args) else { return vec![] };
    if a["dry_run"] == true && !dry {
        return vec![];
    }
    let doc = &app.engine.doc;
    match (tool, a["op"].as_str().unwrap_or("")) {
        ("command_run", _) => of(app, a["id"].as_str().unwrap_or(""), &a["args"], dry),
        ("batch", _) => a["ops"].as_array().into_iter().flatten().flat_map(|o| of(app, o["tool"].as_str().unwrap_or(""), &o["args"], dry)).collect(),
        ("macro", "run") => tools::macro_steps(&a).iter().flat_map(|(t, a)| of(app, t, a, dry)).collect(),
        (_, op) if moves(tool, op) => vec![(Move, moved(app, tool, &a))],
        ("project", "take_over") => {
            let what = |h| format!("{} from {h}", doc.path().unwrap_or_default().display());
            doc.holder().map(|h| (TakeOver, what(h))).into_iter().collect()
        }
        ("project", "seal") if a["on"] == false && doc.sealed().is_some() => vec![(Unlock, doc.path().unwrap_or_default().display().to_string())],
        ("media_release", _) if a["eject"] == true => vec![(Eject, a["volume"].as_str().unwrap_or("the disk").into())],
        _ => files::replaces(app, tool, &a).into_iter().map(|f| (Replace, f.display().to_string())).collect(),
    }
}
/// What a call would move, in words.
fn moved(app: &App, tool: &str, a: &Value) -> String {
    if tool != "media_manage" {
        return a["path"].as_str().map_or_else(|| "a file".into(), |p| abs_path(p).display().to_string());
    }
    let p = app.project();
    let ids: Vec<Id> = a["ids"].as_array().into_iter().flatten().filter_map(id_of).collect();
    let names: Vec<&str> = ids.iter().filter_map(|i| p.media.get(i)).map(|m| m.name.as_str()).collect();
    match names.as_slice() {
        [] => "media of this project".into(),
        [one] => one.to_string(),
        [first, rest @ ..] => format!("{first} and {} more", rest.len()),
    }
}
thread_local! {
    /// What the running call of an agent may replace.
    static GRANTED: std::cell::RefCell<Vec<std::path::PathBuf>> = const { std::cell::RefCell::new(vec![]) };
}
/// Runs a call with what was agreed to; the names that it writes are compared with these.
pub(crate) fn granting<R>(needs: &[(Right, String)], f: impl FnOnce() -> R) -> R {
    struct Back(Vec<std::path::PathBuf>);
    impl Drop for Back {
        fn drop(&mut self) {
            GRANTED.set(std::mem::take(&mut self.0))
        }
    }
    let files = needs.iter().filter(|n| n.0 == Replace).map(|n| pn_model::guard::plain(std::path::Path::new(&n.1))).collect();
    let _back = Back(GRANTED.replace(files));
    f()
}
pub(crate) fn was_granted(f: &std::path::Path) -> bool {
    GRANTED.with_borrow(|g| g.contains(&pn_model::guard::plain(f)))
}
thread_local! {
    /// What the person agreed to for the running call, through the program that calls.
    static AGREED: std::cell::RefCell<Vec<(Right, String)>> = const { std::cell::RefCell::new(vec![]) };
}
/// Runs a call with what the person agreed to.
pub fn agreed<R>(needs: Vec<(Right, String)>, f: impl FnOnce() -> R) -> R {
    struct Back(Vec<(Right, String)>);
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
pub fn question(app: &App, actor: &str, tool: &str, args: &Value) -> Option<(Vec<(Right, String)>, String)> {
    let client = actor.strip_prefix("agent:")?;
    if !app.asks.load(std::sync::atomic::Ordering::Relaxed) || app.activity.gated() {
        return None;
    }
    let needs = needed(app, tool, args);
    if needs.is_empty() || unasked(app, &needs).is_ok() {
        return None;
    }
    let set = app.prefs.read().clone().and_then(|h| h.list().ok()).unwrap_or_default();
    if set.iter().any(|v| v["id"] == "agent_rights" && v["value"] == "refuse") {
        return None;
    }
    let q = format!("{client} asks Pounce to {}. Allow it this once?", words(&needs));
    Some((needs, q))
}
/// Nobody can be asked: by what the call may run all the same, in words.
pub(crate) fn unasked(app: &App, needs: &[(Right, String)]) -> Result<String> {
    if needs.is_empty() {
        return Ok(String::new());
    }
    if AGREED.with_borrow(|a| needs.iter().all(|n| a.contains(n))) {
        return Ok("the person allowed it, asked by the program that called".into());
    }
    let what = words(needs);
    let set = app.prefs.read().clone().and_then(|h| h.list().ok()).unwrap_or_default();
    match set.iter().find(|v| v["id"] == "agent_rights").and_then(|v| v["value"].as_str()) {
        Some("refuse") => bail!("cannot {what}: this Mac does not allow agents to (Settings > Agent, which is the person's to change). Nothing was done"),
        Some("allow") => return Ok("allowed by the settings of this Mac".into()),
        _ => {}
    }
    let have = app.rights.lock().clone();
    let mut lack: Vec<&str> = needs.iter().map(|n| n.0).filter(|r| !have.contains(r)).map(Right::id).collect();
    lack.dedup();
    let mut ids: Vec<&str> = needs.iter().map(|n| n.0.id()).collect();
    ids.dedup();
    if lack.is_empty() {
        return Ok(format!("this session was started with --allow {}", ids.join(",")));
    }
    let why = match needs.iter().find(|n| !have.contains(&n.0)).map(|n| n.0) {
        Some(Replace) => "this session did not make it, or it was changed since; write to another name",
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
    let set = app.prefs.read().clone().and_then(|h| h.list().ok()).unwrap_or_default();
    match set.iter().find(|v| v["id"] == "agent_rights").and_then(|v| v["value"].as_str()) {
        Some("refuse") => "refused",
        Some("allow") => "allowed",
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
pub(crate) fn tell(app: &App, actor: &str, (tool, args): (&str, &Value), needs: &[(Right, String)], by: &str, out: &mut Value) -> Vec<String> {
    let queued = later(tool, args);
    let mut moved = went(out);
    let mut done = |(r, on): &(Right, String)| match r {
        Replace if queued => vec![format!("{on} is replaced when the job has rendered it: {by}")],
        Replace => vec![format!("{on} was replaced: {by}")],
        TakeOver => vec![format!("{} was taken over: {by}", on.replacen(" from ", ", open in ", 1))],
        Unlock => (out["sealed"] == false).then(|| format!("the lock of {on} was taken off: {by}")).into_iter().collect(),
        // a disk that is in use stays
        Eject => out["ejected"].is_string().then(|| format!("{on} was ejected: {by}")).into_iter().collect(),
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
        self.rights.lock().extend(parse(&words.into_iter().filter(|w| !matches!(*w, "ask" | "review" | "assistants")).collect::<Vec<_>>().join(","))?);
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
    #[test]
    fn the_documents_say_the_same() {
        let doc = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/research/mcp-spec.md")).unwrap();
        let mut n = 0;
        for (tool, ops, t) in TOUCHES {
            let (what, asks, right) = match t {
                Touch::Moves => ("files of the person change their place or name, or go", "files", "move"),
                Touch::Takes => ("the project is taken from another process", "project", "take_over"),
                Touch::Ejects => ("a disk is ejected, with eject=true", "files", "eject"),
                Touch::Opens => ("another project takes the place of this one", "project", "none"),
                Touch::New => ("none: new files only", "nothing", "none"),
                Touch::Own => ("files of Pounce's own", "nothing", "none"),
                Touch::Project => ("none: a part of the project", "nothing", "none"),
            };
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
