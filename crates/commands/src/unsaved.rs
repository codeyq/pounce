//! Work that is in no file, as it is told (`pn_model::unsaved`): when its file is opened, in the list of `recover`, and when it is taken up.
use pn_base::*;
use pn_model::unsaved::{self, Work};
use serde_json::{Value, json};
use std::path::Path;

/// Of one state: whose it is, when, how many edits, and the call that brings it back.
pub(crate) fn one(w: &Work) -> Value {
    let mut o = json!({"autosave": w.file, "who": w.who, "unix": w.at, "at": sys::local_time(w.at as i64), "edits": w.edits, "bytes": w.bytes});
    if w.file_is_newer {
        o["file_is_newer"] = json!(true)
    }
    if !w.sure {
        o["perhaps"] = json!("it may be work on another copy of the same template or film: nobody can tell")
    }
    match w.open {
        Some(pid) => o["open_in"] = json!(format!("process {pid}")),
        None => o["recover"] = json!(format!("project(op=recover, path={})", w.file.display())),
    }
    o
}
/// So many are named.
const SHOW: usize = 10;
/// Every door that gives up what is open here and not saved (revert, open, new or recover in its place, close, restore; refresh and merge ask of each thing that
/// loses, `sharing` and `together_files`) goes through here: of an agent, what others have made here and not saved is given up with their word only
/// (`discard=true`, as with forget and refresh), and is kept as a state of the film first. A person decides on their own. The state that was kept.
pub(crate) fn given_up(app: &crate::App, a: &crate::Args, door: &str) -> Result<Option<Value>> {
    let doc = &app.engine.doc;
    let me = pn_model::actor();
    let who = if me.starts_with("agent:") { doc.unsaved_of_others(&me) } else { vec![] };
    if who.is_empty() {
        return Ok(None);
    }
    let who = who.iter().map(|w| if w == "person" { "the person".to_string() } else { w.clone() }).collect::<Vec<_>>().join(", ");
    ensure!(a.bool("discard") == Some(true), "{door} gives up what {who} made here and did not save: with their word only; nothing was changed. discard=true says that they have given it (it is kept as a state of the film first), project(op=save) puts it into the file");
    if a.bool("dry_run") == Some(true) || doc.path().is_none() {
        // (without a file it is kept as unsaved work, as anywhere)
        return Ok(None);
    }
    let f = doc.keep_state(&doc.snapshot()).with_context(|| format!("what {who} made here and did not save could not be kept as a state of the film: nothing was changed"))?;
    Ok(Some(crate::sharing::kept(app, &f, &who)))
}
/// What belongs to the file that was opened and is not in it.
pub(crate) fn told(o: &mut Value, file: &Path) {
    unread(o);
    let v = unsaved::of_file(file);
    if v.is_empty() {
        return;
    }
    o["unsaved_work"] = json!(v.iter().take(SHOW).map(one).collect::<Vec<_>>());
    if v.len() > SHOW {
        o["unsaved_work_in_all"] = json!(v.len())
    }
    let lost: Vec<&Work> = v.iter().filter(|w| w.open.is_none()).collect();
    if let Some(w) = lost.first() {
        let who = if w.who.is_empty() { "somebody".into() } else { w.who.join(", ") };
        let edits = w.edits.map_or(String::new(), |n| if n == 1 { "1 edit, ".into() } else { format!("{n} edits, ") });
        let more = if lost.len() > 1 { format!(" and {} more", lost.len() - 1) } else { String::new() };
        let is = if w.sure { "there is work on this project" } else { "there may be work on this project (or on another copy of the same template or film: nobody can tell)" };
        crate::value::warn(format!("{is} that is in no file ({who}, {edits}{}){more}: see unsaved_work; project(op=recover, path) opens it, project(op=forget, path) throws it away, else it stays", sys::local_time(w.at as i64)))
    }
}
/// What is kept and cannot be read is said, whosever it is.
fn unread(o: &mut Value) {
    let v = unsaved::unread();
    if !v.is_empty() {
        o["unreadable_work"] = json!({"count": v.len(), "places": v.iter().take(5).collect::<Vec<_>>(), "note": "what is kept there cannot be read: it may be unsaved work, of any project. nothing of it is removed"})
    }
}
/// When there are many of them it is said without being asked.
pub(crate) fn many(o: &mut Value) {
    let v = unsaved::all();
    if v.len() > unsaved::AUTOSAVES {
        let (n, bytes) = unsaved::total(&v);
        o["autosaves"] = json!({"count": n, "bytes": bytes, "note": "unsaved work that is kept until it is saved or thrown away: project(op=recover) lists it, project(op=forget, path) throws one away"})
    }
}
/// So many are listed.
const LIST: usize = 100;
/// All there is.
pub(crate) fn list() -> Value {
    let v = unsaved::all();
    let (n, bytes) = unsaved::total(&v);
    let all: Vec<Value> = v
        .iter()
        .take(LIST)
        .map(|w| {
            let mut o = one(w);
            if let Some(m) = o.as_object_mut() {
                m.remove("autosave");
                m.insert("path".into(), json!(w.file));
                m.insert("name".into(), json!(w.name));
                m.insert("belongs_to".into(), json!(w.of));
                m.insert("modified_unix".into(), json!(crate::versions::modified(&w.file)));
                if w.window {
                    m.insert("window".into(), json!(true));
                }
            }
            o
        })
        .collect();
    let mut o = json!({"autosaves": all, "count": n, "bytes": bytes});
    unread(&mut o);
    if n > LIST {
        o["note"] = json!(format!("the first {LIST} of {n}, the newest first; what belongs to a file is named when it is opened"))
    }
    o
}
/// What was opened: where it belongs, and what its file is to it. `film`: where that is now; `maybe`: nobody can tell, which was said.
pub(crate) fn opened(o: &mut Value, w: &Work, film: Option<&Path>, maybe: bool) {
    (o["who"], o["edits"]) = (json!(w.who), json!(w.edits));
    let Some(f) = &w.of else {
        o["note"] = json!("unsaved work without a file: choose one with save_as");
        return;
    };
    if maybe {
        return;
    }
    let was = f.as_path();
    let f = film.unwrap_or(f);
    o["belongs_to"] = json!(f);
    if f != was {
        o["belonged_to"] = json!(was)
    }
    let time = |f: &Path| std::fs::metadata(f).and_then(|m| m.modified()).ok();
    let newer = time(f) > time(&w.file);
    let d = f.display();
    let puts = format!("project(op=save_as, path={d}, overwrite=true) puts it there (the file as it is goes into the backups), another path keeps both");
    // its own file is this project's to write
    if pn_model::identity::identity(f).is_none_or(|i| i.0 != w.uuid) {
        let what = match pn_model::identity::identity(f) {
            Some(_) => "another project is there now",
            None if pn_model::saves::gone(f) => "the file is not there",
            None => "the file cannot be read now",
        };
        o["note"] = json!(format!("unsaved work that belonged to {d}: {what}. choose a file with save_as"))
    } else if newer {
        o["file_is_newer"] = json!(true);
        o["note"] = json!(format!("work that was not saved into {d}; the file is newer, it was saved after this ({}) and may hold other work that is not here. {puts}", crate::versions::modified(f).map_or(String::new(), |t| sys::local_time(t as i64))))
    } else {
        o["note"] = json!(format!("unsaved work of {d}: {puts}"))
    }
}
/// What became of the unsaved work of the project before, and what belongs to the file that was opened: for calls that open a project by another one.
pub fn passed_on(from: &Value, to: &mut Value) {
    for k in ["previous_autosaved_to", "discarded_to", "unsaved_work", "unsaved_work_in_all", "autosaves"] {
        if from.get(k).is_some() {
            to[k] = from[k].clone()
        }
    }
}
