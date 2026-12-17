//! `mcp-registry`: what the window changes in a project it changes with commands, the same ones that agents and the command line call. Read from the
//! source of the window and of the program: every call that changes a `Document`, whatever the document is called there, is a command, the frame of a
//! drag around commands (`App::gesture_call`), or in the list below with its reason. And every command that the window names is one, with the
//! operation it names.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Methods of `Document` that change nothing.
const READS: &[&str] = &[
    "begun", "beside_at", "came", "opened_ahead", "for_joining", "is_open", "can_redo", "can_undo", "changed_on_disk", "changes", "dirty", "draft_of", "is_kept", "kept_at", "on_kept", "open_at", "open_projects", "project_open", "reading", "sealed", "several", "shared", "undo_stops", "unsaved_beside", "gesture_base", "here", "history", "holder", "kept_apart", "kept_rev", "listen", "lock_lost", "new", "now", "opened", "opened_unsaved", "opening", "other_in_place", "path", "position", "redo_label", "copy", "is_copy",
    "revision", "saved_state", "snapshot", "snapshot_in", "state", "state_at", "peek_at", "any_unnamed", "undo_room", "undo_trouble", "undo_files", "undo_news", "undone_news", "taken_up", "undo_label", "unkept", "proxy_news", "replaced_news", "unkept_news", "unlisten", "line", "unsaved_by_others", "unsaved_of_others", "unsaved_state", "untouched", "uuid", "whereabouts",
];
/// Methods of `Document` that change the project, its history, its file or who has it.
const CHANGES: &[&str] = &[
    "show", "activate", "fold_into", "close_beside", "guard_shared", "keep_state", "keep_undone", "open_beside", "refresh", "come_in", "go_out", "revert_to_saved", "set_sealed", "share", "stop_sharing", "watch_shared", "adopt", "amend", "autosave", "autosave_at_end", "beat", "brought_back", "edit", "edit_if", "edit_in", "end_gesture", "gesture", "gesture_begin", "gesture_cancel", "gesture_commit", "give_up", "jump_if", "jump_to", "keep", "keep_behind", "keep_now", "keep_safe", "kept_to", "open", "prepare", "prepare_autosave", "recover",
    "look", "look_soon", "redo", "refresh_media", "refresh_offline", "refresh_beside", "refresh_soon", "reset", "save", "save_by_itself", "save_over", "set_looker", "set_undo_limits", "end_undo", "step_if", "superseded", "switch", "switch_from", "take_over", "undo", "unlock",
    "watch_media", "joined", "queue_in", "rename_step",
];
/// Ways of `App` that are the inside of a command.
const INSIDE: &[&str] = &["mutate", "mutate_key", "mutate_grade", "edit_clip", "on_draft"];
/// (file, method, how often, why it is no command)
const ALLOWED: &[(&str, &str, usize, &str)] = &[
    ("views/src/verbs/sync.rs", "undo", 1, "its own last step, in whose place the next choice of the same popover is done by a command; only while nothing has happened since"),
    ("views/src/photo_desk.rs", "rename_step", 1, "the name of the step that a command has just made, when it is known what it came to; nothing of the project"),
    ("pounce/src/main.rs", "keep_safe", 1, "unsaved work is kept on disk; no change"),
    ("pounce/src/mcp.rs", "keep_safe", 1, "unsaved work is kept on disk; no change"),
    ("pounce/src/mcp.rs", "watch_media", 1, "looks whether media are there; no step"),
    ("views/src/app.rs", "watch_media", 1, "looks whether media are there; no step"),
    ("views/src/audio/lanes.rs", "undo", 1, "its own last step, which the next command makes again with the end of the pass"),
    ("views/src/desk/tracker.rs", "undo", 1, "the step of the very command that the person took back while it ran"),
    ("views/src/session.rs", "look", 1, "another timeline is looked at (photos, film); no step, nothing to save"),
    ("views/src/files.rs", "beat", 3, "says that the project is still open here; no change"),
    ("views/src/files.rs", "keep_behind", 1, "what somebody edited while something else was opened is kept on disk; no change"),
    ("views/src/files.rs", "kept_to", 1, "says what a person does not want, so that it is not kept; no change"),
    ("views/src/files.rs", "open", 1, "recovery at the start of the program"),
    ("views/src/files.rs", "recover", 1, "unsaved work opened from the start panel: project(op=recover) does the same"),
    ("views/src/files.rs", "save", 1, "project(op=save, save_as) do the same; here with the words of the window and in its order of jobs"),
    ("views/src/files.rs", "save_by_itself", 3, "a while after an edit, when it is left, after a crash: nobody asked for it"),
    ("views/src/files.rs", "save_over", 1, "project(op=save) over a file that somebody changed: the person was asked"),
    ("views/src/files.rs", "switch", 1, "recovery at the start of the program"),
    ("views/src/files.rs", "switch_from", 1, "unsaved work that a person takes up in its file, and a file of a newer version that the person opens all the same, read only: project(op=recover, open) do the same"),
    ("views/src/files.rs", "take_over", 1, "project(op=take_over) does the same: the person was asked"),
    ("views/src/files.rs", "unlock", 2, "the project is closed here"),
    ("views/src/files/journal.rs", "kept_to", 1, "says what is in the journal; no change"),
    ("views/src/files/journal.rs", "superseded", 1, "what was taken up is all in the journal of who goes on with it, and is not offered a second time; no change"),
    ("views/src/files/journal.rs", "keep", 1, "the writer of the journal: unsaved work is kept on disk; no change"),
    ("views/src/session.rs", "gesture_begin", 1, "a drag begins: what happens in it are commands (gesture_call)"),
    ("views/src/session.rs", "gesture_cancel", 1, "a drag is taken back: the state before it"),
    ("views/src/session.rs", "gesture_commit", 2, "a drag ends, and becomes one step"),
    ("views/src/replay/mod.rs", "gesture_commit", 1, "of the copy that a replay plays on: a value that was running is let go"),
    ("views/src/replay/how.rs", "show", 1, "of the copy that a replay plays on, and of nothing else: a step that nobody has done is done there once, and then shown from its beginning"),
    ("views/src/replay/mod.rs", "show", 3, "of the copy that a replay plays on, and of nothing else: the state that an agent left, and those that a lesson is tried out on (Document::show)"),
    ("views/src/timeline/hand.rs", "show", 2, "of the copy that a replay plays on, and of nothing else: what a drag that a lesson teaches would come to, taken back at once (Document::show)"),
    ("pounce/src/tests/judge47b_lessons.rs", "reset", 1, "a test: the film of somebody who has seen a lesson is put back between two cards"),
    ("views/src/start.rs", "reset", 1, "the demo is made with commands; its history begins when it is there"),
    ("views/src/timeline/drag.rs", "gesture", 2, "the state before the drag, while its place is none: the closure changes nothing"),
    ("views/src/timeline/keyrows_input.rs", "gesture", 1, "the state before the drag, while its place is none: the closure changes nothing"),
    ("views/src/viewer/trim.rs", "gesture", 1, "the state before the drag, while nothing is asked: the closure changes nothing"),
    ("views/src/verbs/object.rs", "undo", 1, "its own last step, which the next command makes again with other boxes"),
];

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Word(String),
    Text(String),
    Sign(char),
}
use Tok::*;
/// Words, texts and signs of a source, without comments and without its tests.
fn tokens(s: &str) -> Vec<Tok> {
    let c: Vec<char> = s.chars().collect();
    let (mut v, mut i) = (vec![], 0);
    while i < c.len() {
        let at = |k: usize| c.get(i + k).copied().unwrap_or(' ');
        if c[i] == '/' && at(1) == '/' {
            while i < c.len() && c[i] != '\n' {
                i += 1
            }
        } else if c[i] == '/' && at(1) == '*' {
            while i < c.len() && !(c[i] == '*' && c.get(i + 1) == Some(&'/')) {
                i += 1
            }
            i += 2
        } else if c[i] == 'r' && (at(1) == '"' || at(1) == '#' && matches!(at(2), '"' | '#')) && !v.last().is_some_and(|t| matches!(t, Sign('\''))) {
            let mut n = 0;
            while at(1 + n) == '#' {
                n += 1
            }
            i += 2 + n;
            let end: String = std::iter::once('"').chain(std::iter::repeat_n('#', n)).collect();
            let from = i;
            while i < c.len() && !c[i..].iter().take(n + 1).eq(end.chars().collect::<Vec<_>>().iter()) {
                i += 1
            }
            v.push(Text(c[from..i.min(c.len())].iter().collect()));
            i += n + 1
        } else if c[i] == '"' {
            let mut t = String::new();
            i += 1;
            while i < c.len() && c[i] != '"' {
                if c[i] == '\\' {
                    i += 1
                }
                t.push(*c.get(i).unwrap_or(&' '));
                i += 1
            }
            i += 1;
            v.push(Text(t))
        } else if c[i] == '\'' && (at(1) == '\\' || at(2) == '\'') {
            // a character, not a lifetime
            i += if at(1) == '\\' { 2 } else { 1 };
            while i < c.len() && c[i] != '\'' {
                i += 1
            }
            i += 1
        } else if c[i].is_alphanumeric() || c[i] == '_' {
            let from = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1
            }
            v.push(Word(c[from..i].iter().collect()))
        } else {
            if !c[i].is_whitespace() {
                v.push(Sign(c[i]))
            }
            i += 1
        }
    }
    program(v)
}
fn is(t: Option<&Tok>, w: &str) -> bool {
    matches!(t, Some(Word(x)) if x == w)
}
fn sign(t: Option<&Tok>, c: char) -> bool {
    matches!(t, Some(Sign(x)) if *x == c)
}
/// Without what stands behind `#[cfg(test)]`: an item with braces, or up to its semicolon.
fn program(v: Vec<Tok>) -> Vec<Tok> {
    let (mut out, mut i) = (vec![], 0);
    while i < v.len() {
        if sign(v.get(i), '#') && sign(v.get(i + 1), '[') && is(v.get(i + 2), "cfg") && v[i..v.len().min(i + 12)].iter().any(|t| is(Some(t), "test")) && sign(v.get(i + 3), '(') {
            while i < v.len() && !sign(v.get(i), ']') {
                i += 1
            }
            let mut depth = 0;
            loop {
                i += 1;
                match v.get(i) {
                    None => break,
                    Some(Sign('{')) => depth += 1,
                    Some(Sign('}')) if depth == 1 => break,
                    Some(Sign('}')) => depth -= 1,
                    Some(Sign(';')) if depth == 0 => break,
                    _ => {}
                }
            }
        } else {
            out.push(v[i].clone())
        }
        i += 1
    }
    out
}
/// What a source calls the document: `doc`, and every name that is bound to one.
fn names(v: &[Tok]) -> Vec<String> {
    let mut out = vec!["doc".to_string(), "document".to_string()];
    for i in 0..v.len() {
        // let d = s.app.engine.doc.clone();   let (a, b) = (x.doc.clone(), y);
        if is(v.get(i), "let") {
            let Some(eq) = (i..v.len().min(i + 24)).find(|k| sign(v.get(*k), '=') && !sign(v.get(k + 1), '=')) else { continue };
            let end = (eq..v.len()).find(|k| sign(v.get(*k), ';') || sign(v.get(*k), '{')).unwrap_or(v.len());
            let kept = (eq..end).any(|k| is(v.get(k), "doc") && sign(v.get(k.wrapping_sub(1)), '.') && (!sign(v.get(k + 1), '.') || is(v.get(k + 2), "clone")));
            if kept {
                out.extend(v[i + 1..eq].iter().filter_map(|t| if let Word(w) = t { Some(w.clone()) } else { None }).filter(|w| w != "mut" && w != "ref" && w.chars().next().is_some_and(char::is_lowercase)))
            }
        }
        // fn f(d: &Document), d: Arc<pn_model::Document>
        if is(v.get(i), "Document") && !sign(v.get(i + 1), ':') {
            let from = i.saturating_sub(8);
            let colon = (from..i).rev().find(|k| sign(v.get(*k), ':') && !sign(v.get(k + 1), ':') && !sign(v.get(k.wrapping_sub(1)), ':'));
            if let Some(Word(w)) = colon.and_then(|k| v.get(k.wrapping_sub(1))) {
                out.push(w.clone())
            }
        }
    }
    out
}
/// Calls that change a document, by the name of the method.
fn changes(source: &str) -> BTreeMap<&'static str, usize> {
    let v = tokens(source);
    let docs = names(&v);
    let mut out = BTreeMap::new();
    for i in 1..v.len() {
        let Word(w) = &v[i] else { continue };
        if !sign(v.get(i + 1), '(') && !(sign(v.get(i + 1), ':') && sign(v.get(i + 2), ':')) {
            continue;
        }
        let inside = INSIDE.iter().find(|m| *m == w);
        if let Some(m) = inside.filter(|_| sign(v.get(i - 1), '.')) {
            *out.entry(*m).or_default() += 1;
        }
        let Some(m) = CHANGES.iter().find(|m| *m == w) else { continue };
        let of_doc = match (&v[i - 1], v.get(i.wrapping_sub(2))) {
            (Sign('.'), Some(Word(d))) => docs.contains(d),
            // x.doc().edit(…), (*doc).edit(…)
            (Sign('.'), Some(Sign(')'))) => v[i.saturating_sub(6)..i].iter().any(|t| matches!(t, Word(d) if docs.contains(d))),
            // Document::edit(&d, …)
            (Sign(':'), _) => is(v.get(i.wrapping_sub(3)), "Document"),
            _ => false,
        };
        if of_doc {
            *out.entry(*m).or_default() += 1;
        }
    }
    out
}
fn sources(of: &[&str]) -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").canonicalize().unwrap();
    let mut dirs: Vec<PathBuf> = of.iter().map(|c| root.join(c).join("src")).collect();
    let mut out = vec![];
    while let Some(d) = dirs.pop() {
        for p in std::fs::read_dir(&d).unwrap().flatten().map(|e| e.path()) {
            let name = p.strip_prefix(&root).unwrap().to_string_lossy().into_owned();
            if p.is_dir() {
                dirs.push(p)
            } else if name.ends_with(".rs") && !name.ends_with("/tests.rs") {
                out.push((name, std::fs::read_to_string(&p).unwrap()))
            }
        }
    }
    assert!(out.len() > 10, "{of:?}");
    out
}

#[test]
fn every_method_of_a_document_is_known() {
    // wherever they are written: a method in another file is one as well
    let all = sources(&["model"]);
    let mut have: Vec<&str> = all
        .iter()
        .flat_map(|(_, s)| s.split("\nimpl Document {").skip(1))
        .flat_map(|b| b.split("\n}").next().unwrap().lines())
        .filter_map(|l| l.strip_prefix("    pub fn "))
        .map(|l| l.split(['(', '<']).next().unwrap())
        .collect();
    have.sort();
    let mut known: Vec<&str> = [READS, CHANGES].concat();
    known.sort();
    assert_eq!(have, known, "does it change the project, its history, its file or who has it? Then it belongs to CHANGES");
}
#[test]
fn the_window_changes_projects_by_commands_only() {
    let mut seen = vec![];
    for (name, s) in sources(&["views", "ui", "pounce"]) {
        seen.extend(changes(&s).into_iter().map(|(m, n)| (name.clone(), m, n)));
    }
    let known = |s: &(String, &str, usize)| ALLOWED.iter().any(|a| (a.0, a.1, a.2) == (s.0.as_str(), s.1, s.2));
    let new: Vec<_> = seen.iter().filter(|s| !known(s)).collect();
    let gone: Vec<_> = ALLOWED.iter().filter(|a| !seen.iter().any(|s| (s.0.as_str(), s.1, s.2) == (a.0, a.1, a.2))).collect();
    assert!(new.is_empty() && gone.is_empty(), "these change a project without a command: {new:#?}\nin the list, and not so in the program: {gone:#?}");
    assert!(ALLOWED.iter().all(|a| a.3.len() > 20), "every exception has a reason");
}
/// The check sees the ways in which a document is called something else.
#[test]
fn the_check_can_fail() {
    for (s, n) in [
        ("fn f(s: &mut S) { s.app.engine.doc.edit(\"x\", \"\", |p| Ok(())); }", 1),
        ("fn f(s: &mut S) { s.app.engine\n  .doc\n  .undo(); }", 1),
        ("fn f(s: &mut S) { let d = s.app.engine.doc.clone(); d.redo(); }", 1),
        ("fn f(s: &mut S) { let (a, d) = (1, &s.app.engine.doc); d.jump_to(3); }", 1),
        ("fn f(d: &Document) { d.reset(p) }", 1),
        ("fn f(d: &Arc<pn_model::Document>) { d.edit_if(None, \"\", \"\", g) }", 1),
        ("fn f(a: &App) { a.engine.doc.edit_in(None, None, \"\", \"\", g) }", 1),
        ("fn f(a: &App) { a.engine.doc.edit::<()>(\"x\", \"\", g) }", 1),
        ("fn f(a: &App) { Document::undo(&a.engine.doc) }", 1),
        ("fn f(a: &App) { a.mutate(&args, \"x\", |p| Ok(())) }", 1),
        // no changes
        ("fn f(s: &mut S) { let p = s.app.engine.doc.snapshot(); s.undo(ui, false); p.edit(); field.edit(3); s.call(ui, \"edit\", a) }", 0),
        ("// doc.edit()\nfn f() { let s = \"doc.edit()\"; let r = r#\"doc.undo()\"#; }", 0),
        ("#[cfg(test)]\nmod tests { fn f() { if a { doc.edit() } doc.undo() } }\nfn g() {}", 0),
    ] {
        assert_eq!(changes(s).values().sum::<usize>(), n, "{s}");
    }
    assert_eq!(changes("#[cfg(test)]\nmod tests { fn f() { { doc.undo() } } }\nfn g() { doc.undo(); }").get("undo"), Some(&1), "what comes behind the tests is the program");
}
/// Every command that the window calls by its name is one, and has the operation.
#[test]
fn what_the_window_calls_is_a_command() {
    let mut n = 0;
    let mut bad = vec![];
    for (name, s) in sources(&["views"]) {
        let v = tokens(&s);
        for i in 0..v.len() {
            // "tool", json!({"op": "x"
            let Text(tool) = &v[i] else { continue };
            let rest = |k: usize| v.get(i + k);
            if !(sign(rest(1), ',') && is(rest(2), "json") && sign(rest(3), '!') && sign(rest(4), '(') && sign(rest(5), '{') && matches!(rest(6), Some(Text(k)) if k == "op")) {
                continue;
            }
            let Some(Text(op)) = rest(8) else { continue };
            // (words of the interface itself are not commands)
            let Some(t) = pn_commands::find(tool) else {
                bad.push(format!("{name}: no command '{tool}'"));
                continue;
            };
            n += 1;
            if !t.ops.contains(&op.as_str()) {
                bad.push(format!("{name}: {tool} has no op={op}"));
            }
        }
    }
    assert!(n > 200, "only {n} were found: the check reads the source wrongly");
    assert!(bad.is_empty(), "{bad:#?}");
}
