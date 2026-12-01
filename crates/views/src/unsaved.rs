//! Work on a project that is in no file, as a person is told of it: once when the project is opened, with a list of whose it is, and how to have it back.
use crate::bars::{note, title};
use crate::leave::{self, To};
use crate::session::Session;
use pn_base::{Rect, rect};
use pn_model::unsaved::Work;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;

pub const STRINGS: &[Entry] = &[
    ("unsaved.one", "Work on this project is in no file: {who}, {t}", "此项目有未存储的改动：{who}，{t}"),
    ("unsaved.many", "Work on this project is in no file: {n} times, last {who}, {t}", "此项目有 {n} 份未存储的改动，最近一份：{who}，{t}"),
    ("unsaved.person", "you", "你"),
    ("unsaved.somebody", "unknown", "未知"),
    ("unsaved.edits", "{n} edits", "{n} 处改动"),
    ("unsaved.edit", "one edit", "1 处改动"),
    ("unsaved.title", "Work that is in no file", "未存储的改动"),
    (
        "unsaved.about",
        "It stays until you have it back and save, or remove it. What is in the file goes into the backups then.",
        "在恢复并存储或移除之前会一直保留。恢复后存储时，文件原有内容进入备份。",
    ),
    ("unsaved.older", "The file was saved after this", "文件在此之后存储过"),
    ("unsaved.have", "Restore", "恢复"),
    ("unsaved.remove", "Remove", "移除"),
    ("unsaved.none", "Everything is in the file.", "全部改动都已在文件中。"),
];
const ROW: f32 = 34.0;
const SHOWN: f32 = 7.0;
#[derive(Default)]
pub struct Unsaved {
    list: Vec<Work>,
    ask: bool,
}
/// Whose it is, for people.
fn who(w: &Work) -> String {
    let name = |a: &String| match a.strip_prefix("agent:") {
        Some(n) => n.to_string(),
        None => tr("unsaved.person").text.to_string(),
    };
    if w.who.is_empty() { tr(if w.window { "unsaved.person" } else { "unsaved.somebody" }).text.into() } else { w.who.iter().map(name).collect::<Vec<_>>().join(", ") }
}
/// Whose it is and how much, for a line beside the name; None: nobody knows.
pub fn made(w: &Work) -> Option<String> {
    let n = w.edits.filter(|n| *n > 0)?;
    let edits = if n == 1 { tr("unsaved.edit").text.to_string() } else { trf("unsaved.edits", &[("n", &n.to_string())]) };
    Some(format!("{}, {edits}", who(w)))
}
/// The project was opened: said once.
pub fn told(s: &mut Session, ui: &mut Ui, v: Vec<Work>) {
    let Some(w) = v.first() else { return };
    let (a, t) = (made(w).unwrap_or_else(|| who(w)), crate::files::clock(w.at));
    let key = if v.len() == 1 { "unsaved.one" } else { "unsaved.many" };
    let text = trf(key, &[("who", &a), ("t", &t), ("n", &v.len().to_string())]);
    s.win.unsaved.list = v;
    s.toast(ui, Toast::new(ToastKind::Warn, text).action(tr("notes.show").text, "unsaved.show"));
}
/// `unsaved.show`.
pub fn open(s: &mut Session, ui: &mut Ui) {
    s.win.unsaved.ask = true;
    ui.repaint();
}
pub fn popups(s: &mut Session, ui: &mut Ui) {
    let id = Id::new("unsaved");
    if std::mem::take(&mut s.win.unsaved.ask) {
        ui.close_popups();
        ui.open_popup(id, Id::NONE);
    }
    let full = ui.screen();
    ui.popup(id, &PopupOpts::new(rect(full.cx(), dim::TOP - 8.0, 1.0, 1.0), 460.0).align(0.5), |ui| list(s, ui));
}
fn list(s: &mut Session, ui: &mut Ui) {
    title(ui, tr("unsaved.title").text);
    let v = s.win.unsaved.list.clone();
    if v.is_empty() {
        note(ui, tr("unsaved.none").text);
        return;
    }
    note(ui, tr("unsaved.about").text);
    let (mut take, mut drop) = (None, None);
    let area = ui.alloc_fill((v.len() as f32).min(SHOWN) * ROW);
    VirtualList::new("work", v.len(), ROW).show(ui, area, |ui, i, r| match row(ui, r, &v[i]) {
        Some(true) => take = Some(i),
        Some(false) => drop = Some(i),
        None => {}
    });
    if let Some(i) = drop && crate::files::remove(&v[i].file) {
        s.win.unsaved.list.remove(i);
        ui.repaint();
    }
    if let Some(i) = take {
        ui.close_popups();
        leave::go(s, ui, To::Journal(v[i].file.clone()));
    }
}
/// True: to be had back; false: to be removed.
fn row(ui: &mut Ui, r: Rect, w: &Work) -> Option<bool> {
    let t = ui.theme;
    let id = ui.make_id("row");
    let o = ui.interact(r, id, Sense::HOVER);
    let lit = ui.row_fill(r, false, o.hovered, false);
    let mut out = None;
    let mut c = r.inset2(4.0, 3.0);
    c.cut_r(8.0);
    for (key, label, yes) in [("have", tr("unsaved.have"), true), ("remove", tr("unsaved.remove"), false)] {
        let bw = ui.draw.text.width(label.text, T11.weight(500)).ceil() + 16.0;
        let b = c.cut_r(bw);
        if Button::new(Caption::keyed(key, label.text)).ghost().small().at(rect(b.x, r.cy() - 9.0, bw, 18.0)).show(ui).clicked {
            out = Some(yes)
        }
        c.cut_r(4.0);
    }
    ui.draw.icon(rect(c.x, c.y, 14.0, c.h), "history", 14.0, t.promote_if(t.text_3, lit));
    c.cut_l(22.0);
    let name = format!("{} · {}", crate::files::clock(w.at), made(w).unwrap_or_else(|| who(w)));
    let top = if w.file_is_newer { c.cut_t(16.0) } else { c };
    ui.draw.text_elided(top, &name, T11, t.promote_if(t.text_1, lit), Align::Left, Elide::End);
    if w.file_is_newer {
        ui.draw.text_elided(c, tr("unsaved.older").text, T10, t.warn, Align::Left, Elide::End);
    }
    ui.node(id, "row", r, Role::Row, &name, |n| {
        n.value(if w.file_is_newer { tr("unsaved.older").text.to_string() } else { String::new() });
    });
    out
}
