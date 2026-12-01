//! What was taken out of the person's library comes back with `⌘Z`, as the last thing done (I-4). The library is no part of the project and its
//! removals are no steps of the history, but a hand does not know that: a removal stands after the step at which it was made, `⌘Z` there takes it
//! back, and `⇧⌘Z` makes it again as long as nothing else happened.
use super::media;
use crate::browser::apply;
use crate::objects::Obj;
use crate::session::Session;
use pn_ui::i18n::trf;
use pn_ui::prelude::*;
use serde_json::json;

/// One removal: which keys, and after which step of which project.
#[derive(Clone, Debug, PartialEq)]
pub struct Removal {
    at: (u64, u64),
    keys: Vec<String>,
}
#[derive(Default)]
pub struct Taken {
    done: Vec<Removal>,
    /// Taken back, with the revision of the project then.
    back: Vec<(Removal, u64)>,
}
const KEEP: usize = 50;

/// The step that the project is at.
fn here(s: &Session) -> (u64, u64) {
    let doc = &s.app.engine.doc;
    (doc.opened(), doc.position().1)
}
/// Something was taken out of the library.
pub fn push(s: &mut Session, keys: Vec<String>) {
    let at = here(s);
    let t = &mut s.media.taken;
    t.back.clear();
    t.done.retain(|r| r.keys != keys);
    t.done.push(Removal { at, keys });
    if t.done.len() > KEEP {
        t.done.remove(0);
    }
}
fn names(s: &Session, keys: &[String]) -> String {
    let n: Vec<Obj> = keys.iter().map(|k| apply::from_key(k)).collect();
    match &n[..] {
        [o] => crate::favourites::name(s, o),
        v => format!("{} {}", v.len(), v.first().map_or("", |o| o.kind().name())),
    }
}
fn label(s: &Session, ui: &Ui, r: &Removal) -> String {
    format!("{} · {}", ui.cmds.label("object.remove"), names(s, &r.keys))
}
/// Is a removal the last thing that was done? Its name for the menu.
pub fn last(s: &Session, ui: &Ui) -> Option<String> {
    s.media.taken.done.last().filter(|r| r.at == here(s)).map(|r| label(s, ui, r))
}
/// Is a removal the last thing that was taken back?
pub fn next(s: &Session, ui: &Ui) -> Option<String> {
    let rev = s.app.engine.doc.revision();
    s.media.taken.back.last().filter(|r| r.0.at == here(s) && r.1 == rev).map(|r| label(s, ui, &r.0))
}
/// `⌘Z`: true when a removal was taken back.
pub fn undo(s: &mut Session, ui: &mut Ui) -> bool {
    last(s, ui).is_some() && restore(s, ui)
}
/// What was taken out last is back, whatever happened since (the action of the toast).
pub fn restore(s: &mut Session, ui: &mut Ui) -> bool {
    let Some(r) = s.media.taken.done.pop() else { return false };
    if media::library(s, ui, json!({"op": "restore", "keys": r.keys})).is_none() {
        return true;
    }
    s.app.engine.looks.refresh(&s.f.p);
    let text = trf("browser.library_back", &[("name", &names(s, &r.keys))]);
    s.toast(ui, Toast::new(ToastKind::Ok, text));
    let rev = s.app.engine.doc.revision();
    s.media.taken.back.push((r, rev));
    true
}
/// `⇧⌘Z`: true when a removal was made again.
pub fn redo(s: &mut Session, ui: &mut Ui) -> bool {
    if next(s, ui).is_none() {
        return false;
    }
    let Some((r, _)) = s.media.taken.back.pop() else { return false };
    if media::library(s, ui, json!({"op": "remove", "keys": r.keys})).is_some() {
        s.app.engine.looks.refresh(&s.f.p);
        s.media.taken.done.push(r);
    }
    true
}
