//! Rehearsals of what works outside of a project's history (files, renders, the library, another project): it is not done, it is told (mcp-dry-run). The
//! call has been looked at as if it were meant: its arguments, the objects that it names, the files that it would write (`files::admit`), the scopes of who
//! calls. What changes the project is rehearsed on a draft and says its difference (`App::mutate`).
use crate::files::{self, Role};
use crate::*;
use std::path::PathBuf;

/// What a call would do, as far as it can be said without doing it.
pub(crate) fn told(app: &App, t: &ToolDef, a: &Args) -> Value {
    let (tool, op, raw) = (t.name, a.op(), a.raw());
    let what = if op.is_empty() { tool.to_string() } else { format!("{tool} op={op}") };
    let mut o = json!({"dry_run": true, "done": false, "undoable": false});
    let mut words = vec![];
    // files, by what is done with them
    let of = |want: &dyn Fn(Role) -> bool| -> Vec<PathBuf> { files::by_role(tool, op, raw, want) };
    let list = |v: Vec<PathBuf>| v.into_iter().map(|f| json!({"path": f, "there": std::fs::symlink_metadata(&f).is_ok()})).collect::<Vec<_>>();
    for (key, word, files) in [
        ("writes", "writes", of(&|r| matches!(r, Role::Write(_) | Role::Render))),
        ("into", "writes into", of(&|r| r == Role::Into)),
        ("moves", "moves, renames or removes", of(&|r| r == Role::Moved)),
        ("reads", "reads", of(&|r| r == Role::Read)),
        ("remembers", "remembers", of(&|r| r == Role::Refer)),
        ("own", "changes, in Pounce's library,", of(&|r| r == Role::Own)),
    ] {
        if !files.is_empty() {
            words.push(format!("{word} {}", files.iter().take(3).map(|f| f.display().to_string()).collect::<Vec<_>>().join(", ")));
            o[key] = json!(list(files));
        }
    }
    let replaced = files::replaces(app, tool, raw);
    if !replaced.is_empty() {
        words.push(format!("replaces {}", replaced.iter().take(3).map(|f| f.display().to_string()).collect::<Vec<_>>().join(", ")));
        o["replaces"] = json!(replaced);
    }
    // renders
    if scopes::renders(tool, op, raw) {
        let jobs: Vec<String> = raw["jobs"].as_array().into_iter().flatten().chain([&raw["job"]]).filter_map(|j| j.as_str().map(String::from)).collect();
        let n = if jobs.is_empty() { String::new() } else { format!(" ({})", jobs.join(", ")) };
        words.push(format!("starts work that takes the machine for a while{n}"));
        o["starts"] = json!(if jobs.is_empty() { json!(true) } else { json!(jobs) });
    }
    // what becomes of things that are there
    let touch = match rights::touch(tool, op) {
        Some(rights::Touch::Moves) => Some("files of the person change their place or name, or go"),
        Some(rights::Touch::Takes) => Some("the project is taken away from the process that has it"),
        Some(rights::Touch::Ejects) if raw["eject"] == true => Some("a disk is ejected"),
        Some(rights::Touch::Records) => Some("the microphone is opened, or macOS is asked for it"),
        Some(rights::Touch::Opens) => Some("another project takes the place of this one; unsaved work goes into an autosave first"),
        Some(rights::Touch::Own) => Some("things of Pounce's own change (its library, caches, what it has not finished); what is removed from the library is kept aside"),
        _ if (tool, op) == ("project", "open") || (tool, op) == ("project", "new") => Some("another project takes the place of this one; unsaved work goes into an autosave first"),
        _ => None,
    };
    if let Some(w) = touch {
        words.push(w.into())
    }
    if scopes::takes_away(tool, op) && touch.is_none() {
        words.push("takes something away".into())
    }
    let needs: Vec<&str> = rights::would_need(app, tool, raw).iter().map(|n| n.0.id()).collect();
    if !needs.is_empty() {
        o["needs"] = json!(needs)
    }
    o["would"] = json!(if words.is_empty() { format!("{what} works outside of the project's history ({})", t.title) } else { format!("{what}: {}", words.join("; ")) });
    o["note"] = json!("nothing was done: what works outside of the project's history (files, renders, the library, another project) is told, and cannot be undone once it is done. The arguments, the objects and the files that are named were looked at");
    o
}
