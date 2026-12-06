//! What a person is told about a project file that was damaged (I-5, G-85, G-86): what was repaired when it was opened, what has no effect here,
//! why a file was refused and what else there is of it. One quiet message, a list with the objects, the state in the title bar.
pub mod read;
mod words;

use crate::bars::{note, title};
use crate::layout;
use crate::leave::{self, To};
use crate::objects::{Kind, Obj};
use crate::session::{Page, Session};
use crate::verbs::media::reveal;
use crate::verbs::view::go_page;
use pn_base::{Rect, file_name, rect};
use pn_commands::versions::Point;
use pn_model::Unsaved;
use pn_model::foreign::Foreign;
use pn_ui::i18n::{Entry, Tr, trf};
use pn_ui::prelude::*;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
pub use words::{Goal, Said};

pub const STRINGS: &[Entry] = &[
    ("notes.repaired", "{n} things were repaired on opening", "打开时修复了 {n} 处"),
    ("notes.repaired_one", "One thing was repaired on opening", "打开时修复了 1 处"),
    ("notes.remarks", "{n} remarks on this project", "此项目有 {n} 条说明"),
    ("notes.remarks_one", "One remark on this project", "此项目有 1 条说明"),
    ("notes.show", "Show", "查看"),
    ("notes.unsaved", "Repaired, not saved", "已修复，尚未存储"),
    ("notes.unsaved_older", "Older version, not saved", "更早的版本，尚未存储"),
    ("notes.from_older", "Opened from an older version", "从更早的版本打开"),
    (
        "notes.file_stays",
        "The file is unchanged. It is written when you change something or save, and then kept in the backups.",
        "文件没有更改。编辑或存储后才会写入，原文件留在备份中。",
    ),
    (
        "notes.kept",
        "The file itself is unchanged. Once the project is saved, the damaged file is in its backups.",
        "文件本身没有更改。存储后，损坏的文件留在备份中。",
    ),
    ("notes.pending", "The repairs are not in the file yet.", "修复还没有写入文件。"),
    ("notes.point_refused", "The version of {t} cannot be restored: {reason}", "{t} 的版本无法恢复：{reason}"),
    ("notes.another", ". Another one may be whole.", "。请换一个版本。"),
    ("notes.unreadable", "it cannot be read", "无法读取"),
    ("notes.written", "The repairs are saved.", "修复已存储。"),
    ("notes.opening", "On opening", "打开时"),
    ("notes.repairs", "Repaired", "修复"),
    ("notes.others", "Remarks", "说明"),
    ("notes.refused", "{name} cannot be opened", "无法打开 {name}"),
    ("notes.older", "Older states", "更早的版本"),
    ("notes.no_older", "There are no older states of this file.", "此文件没有更早的版本。"),
    ("notes.open_older", "Open", "打开"),
    ("notes.locked", "Its key is not in the keychain of this Mac. Type the recovery code that was shown when it was locked: it opens the project, and the key is kept in this keychain", "本机钥匙串中没有它的密钥。请输入加锁时显示的恢复码：它会打开项目，并把密钥存入本机钥匙串"),
    ("notes.code", "Recovery code", "恢复码"),
    (
        "notes.in_place",
        "Opens in the place of the file, which stays as it is until you change something or save.",
        "在原文件的位置打开，编辑或存储之前不更改文件。",
    ),
];
const ROW: f32 = 38.0;
const SHOWN: f32 = 7.0;
/// What was refused, and what else there is of it.
pub struct Refused {
    path: PathBuf,
    said: Said,
    older: Vec<Point>,
}
/// A locked project whose key is not in the keychain of this Mac (another Mac, a new keychain), and the recovery code that the person types for it.
pub struct Locked {
    path: PathBuf,
    /// The person's alone: masked wherever the window is read from outside (`TextField::secret`), what an agent's hand types is taken back.
    code: String,
    /// A code was tried for it: a refusal of its opening says why that code does not open it.
    tried: bool,
    wrong: Option<String>,
}
#[derive(Copy, Clone, PartialEq)]
enum Which {
    List,
    Refused,
    Read,
    Locked,
}
#[derive(Default)]
pub struct Notes {
    /// The project that was looked at, and what was told of it: undo may bring an older state back.
    opened: u64,
    told: Vec<Arc<Foreign>>,
    refused: Option<Refused>,
    locked: Option<Locked>,
    /// What the document that was read last brought otherwise.
    read: read::Read,
    ask: Option<Which>,
    /// Where the list opens: the state in the title bar.
    pub at: Option<Rect>,
    /// An object on a timeline that is being opened.
    go: Option<Goal>,
}

// ------------------------------------------------------------------ told
/// Once per pass: a project that was just opened says what was repaired.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    if !s.open {
        return;
    }
    let f = s.f.p.foreign.clone();
    if s.win.notes.opened != s.f.opened {
        s.win.notes.opened = s.f.opened;
        s.win.notes.told.clear();
    }
    if f.notes.is_empty() || s.win.notes.told.iter().any(|t| Arc::ptr_eq(t, &f)) {
        return;
    }
    let text = count(&f);
    s.win.notes.told.push(f);
    let t = Toast::new(ToastKind::Info, text).action(tr("notes.show").text, "notes.show");
    // a version that was brought back is a step, and with it what is said of it goes
    let (pos, serial) = s.app.engine.doc.position();
    s.toast(ui, if pos > 0 { t.step(serial) } else { t });
}
fn count(f: &Foreign) -> String {
    let (key, n) = if f.repaired() > 0 { ("notes.repaired", f.repaired()) } else { ("notes.remarks", f.notes.len()) };
    if n == 1 {
        tr(if f.repaired() > 0 { "notes.repaired_one" } else { "notes.remarks_one" }).text.into()
    } else {
        trf(key, &[("n", &n.to_string())])
    }
}
/// Why the project counts as changed although nobody changed anything: its name in the title bar, and the words.
pub fn unsaved(s: &Session) -> Option<(Tr, String)> {
    Some(match s.files.untouched()? {
        Unsaved::Repaired => (tr("notes.unsaved"), count(&s.f.p.foreign)),
        Unsaved::Older => (tr("notes.unsaved_older"), tr("notes.from_older").text.into()),
    })
}
/// The same in the popover of unsaved changes: alone, or beside what was changed since.
pub fn state(s: &mut Session, ui: &mut Ui) {
    match s.app.engine.doc.opened_unsaved() {
        Some(Unsaved::Repaired) => {
            title(ui, &count(&s.f.p.foreign));
            note(ui, tr("notes.kept").text);
        }
        Some(Unsaved::Older) => {
            title(ui, tr("notes.from_older").text);
            note(ui, tr("notes.file_stays").text);
        }
        None => {}
    }
}
/// The button that shows the list there.
pub fn button(s: &Session, ui: &mut Ui) {
    let any = s.app.engine.doc.opened_unsaved().is_some() && !s.f.p.foreign.notes.is_empty();
    if any && Button::new(tr("notes.show")).show(ui).clicked {
        ui.run("notes.show");
    }
}
/// Rows for the project's information.
pub fn facts(s: &Session) -> Vec<(String, String, String)> {
    let f = &s.f.p.foreign;
    let rows = [("repaired", "notes.repairs", f.repaired()), ("remarks", "notes.others", f.notes.len() - f.repairs().len())];
    rows.into_iter().filter(|r| r.2 > 0).map(|(k, name, n)| (k.into(), tr(name).text.into(), n.to_string())).collect()
}
/// A file could not be opened: what is wrong with it and what else there is. None: that is not why.
pub fn refused(s: &mut Session, path: &Path, reason: &str, older: Vec<Point>) -> Option<Toast> {
    let said = words::refusal(reason)?;
    let name = file_name(&path.to_string_lossy()).to_string();
    let text = trf("doc.cannot_open", &[("name", &name), ("reason", &said.line())]);
    let label = if older.is_empty() { tr("notes.show").text } else { tr("notes.older").text };
    s.win.notes.refused = Some(Refused { path: path.into(), said, older });
    Some(Toast::new(ToastKind::Error, text).action(label, "notes.refused"))
}
/// A project that cannot be opened because its key is not in the keychain of this Mac (`pn_model::sealed`), or a recovery code that was typed for it
/// and does not open it: the field for its recovery code opens, with why. False: that is not why.
pub fn locked(s: &mut Session, path: &Path, reason: &str) -> bool {
    let again = s.win.notes.locked.as_ref().is_some_and(|l| l.tried && l.path == path);
    if !again && !reason.contains("is not in the keychain of this Mac") {
        return false;
    }
    let wrong = again.then(|| crate::said::error(reason).unwrap_or_else(|| reason.to_string()));
    s.win.notes.locked = Some(Locked { path: path.into(), code: String::new(), tried: false, wrong });
    s.win.notes.ask = Some(Which::Locked);
    true
}
/// The project is open: nothing is asked for it any more.
pub fn opened(s: &mut Session, path: &Path) {
    if s.win.notes.locked.as_ref().is_some_and(|l| l.path == path) {
        s.win.notes.locked = None
    }
}
/// Brings a restore point back; one that cannot be read says why, and that there are others (G-85).
pub fn restore(s: &mut Session, ui: &mut Ui, p: &Point, others: bool) {
    let label = format!("{} · {}", tr("history.restore").text, s.f.p.name);
    let Err(e) = s.try_run(ui, "project", json!({"op": "restore", "path": p.path.to_string_lossy(), "label": label})) else { return };
    let e = format!("{e:#}");
    pn_base::logw!("notes", "{}: {e}", p.path.display());
    let en = pn_ui::i18n::lang() == pn_ui::i18n::Lang::En;
    let why = words::refusal(&e).map(|w| w.line()).or_else(|| crate::said::error(&e));
    let why = why.unwrap_or_else(|| if en { e } else { tr("notes.unreadable").text.into() });
    let mut text = trf("notes.point_refused", &[("t", &pn_ui::i18n::local_time(p.at as i64)), ("reason", &why)]);
    if others {
        text += tr("notes.another").text;
    }
    s.toast(ui, Toast::new(ToastKind::Error, text));
}
/// Show the list: `notes.show`, `notes.refused`, `notes.read`.
pub fn open(s: &mut Session, ui: &mut Ui, id: &str) {
    s.win.notes.ask = Some(match id {
        "notes.refused" => Which::Refused,
        "notes.read" => Which::Read,
        _ => Which::List,
    });
    ui.repaint();
}
/// A document of another application was read, or written: what came otherwise, or not at all. None: all of it is as it was.
pub fn document(s: &mut Session, name: &str, lines: &[&str], side: read::Against) -> Option<Toast> {
    s.win.notes.read = read::Read::new(name, lines, side);
    (!lines.is_empty()).then(|| Toast::new(ToastKind::Warn, s.win.notes.read.title()).action(tr("notes.show").text, "notes.read"))
}

// ------------------------------------------------------------------ where a name leads
/// To the object: its timeline, a page that shows it, the selection.
fn go(s: &mut Session, ui: &mut Ui, g: Goal) {
    let in_time = matches!(g.obj.kind(), Kind::Clip | Kind::Marker | Kind::Track);
    let page = match &g.obj {
        Obj::Clip(_) if g.node.is_some() => Page::Color,
        Obj::Job(_) => Page::Deliver,
        _ if in_time && !layout::shown(ui, s.page, layout::PanelId::Timeline) => Page::Edit,
        _ => s.page,
    };
    let away = g.timeline != 0 && s.seq().is_none_or(|q| q.id != g.timeline);
    if away && s.run(ui, "timeline", json!({"op": "activate", "timeline": format!("timeline:{}", g.timeline)})).is_none() {
        return;
    }
    if away || page != s.page {
        go_page(s, ui, page);
        // a timeline that is shown for the first time brings its own playhead
        s.win.notes.go = Some(g);
        ui.repaint();
    } else {
        select(s, ui, g);
    }
}
fn select(s: &mut Session, ui: &mut Ui, g: Goal) {
    match &g.obj {
        Obj::Media(_) | Obj::Bin(_) => reveal(s, ui, g.obj.clone()),
        Obj::Still(_) => layout::show(ui, s.page, layout::PanelId::Browser),
        Obj::Timeline(_) | Obj::Project => layout::show(ui, s.page, layout::PanelId::Inspector),
        _ => {}
    }
    s.click(g.obj.clone(), None);
    if let (Obj::Clip(c), Some(n)) = (&g.obj, g.node) {
        s.set_sub(Obj::Node(*c, n));
    }
}

// ------------------------------------------------------------------ lists
/// The lists, over everything, wherever the window is.
pub fn popups(s: &mut Session, ui: &mut Ui) {
    if let Some(g) = s.win.notes.go.take() {
        select(s, ui, g);
        ui.repaint();
    }
    let (list, refused, document, locked) = (Id::new("notes"), Id::new("notes.refused"), Id::new("notes.read"), Id::new("notes.locked"));
    if let Some(w) = s.win.notes.ask.take() {
        ui.close_popups();
        let which = match w {
            Which::List => list,
            Which::Refused => refused,
            Which::Read => document,
            Which::Locked => locked,
        };
        ui.open_popup(which, Id::NONE);
    }
    let full = ui.screen();
    let at = s.win.notes.at.take().unwrap_or(rect(full.cx(), dim::TOP - 8.0, 1.0, 1.0));
    ui.popup(list, &PopupOpts::new(at, 440.0), |ui| repairs(s, ui));
    ui.popup(refused, &PopupOpts::new(at, 440.0).align(0.5), |ui| refusal(s, ui));
    ui.popup(document, &PopupOpts::new(at, 440.0).align(0.5), |ui| otherwise(s, ui));
    ui.popup(locked, &PopupOpts::new(at, 440.0).align(0.5), |ui| recovery(s, ui));
}
/// The recovery code of a locked project, typed by the person, opens it (`project op=open recovery`); one that does not says why, and another can be
/// typed. Only the person's hand types or presses here: what an agent's hand does is taken back.
fn recovery(s: &mut Session, ui: &mut Ui) {
    let Some(mut l) = s.win.notes.locked.take() else {
        ui.close_popups();
        return;
    };
    let t = ui.theme;
    let name = file_name(&l.path.to_string_lossy()).to_string();
    title(ui, &trf("seal.title", &[("name", &name)]));
    note(ui, tr("notes.locked").text);
    if let Some(w) = &l.wrong {
        let h = ui.draw.text.wrap(w, T11, ui.avail().w - 20.0).height;
        let a = ui.alloc_fill(h + 6.0);
        Label::new(w).wrap(0).color(t.warn).at(rect(a.x + 10.0, a.y + 3.0, a.w - 20.0, h)).show(ui);
        let id = ui.make_id("wrong");
        ui.node(id, "wrong", a, Role::Text, w, |_| {});
    }
    let enter = ui.input.peek_key().is_some_and(|k| k.key == Key::Enter);
    let before = l.code.clone();
    let a = ui.alloc_fill(32.0);
    let mut b = rect(a.x + 10.0, a.y + 5.0, a.w - 20.0, 22.0);
    let press = b.cut_r(90.0);
    b.cut_r(6.0);
    let f = TextField::new(Caption::keyed("recovery-code", tr("notes.code").text)).placeholder(tr("notes.code").text).secret().at(b).show(ui, &mut l.code);
    let o = Button::new(Caption::keyed("open", tr("doc.open").text)).small().at(press).show(ui);
    let go = (f.ended && enter || o.clicked) && !l.code.trim().is_empty();
    // (the code opens the project anywhere: the person's alone)
    if s.driven && (go || l.code != before) {
        l.code = before;
        ui.held_back("the recovery code of a locked project is typed by the person at this Mac alone");
        s.win.notes.locked = Some(l);
        return;
    }
    if !go {
        s.win.notes.locked = Some(l);
        return;
    }
    let (path, code) = (l.path.clone(), std::mem::take(&mut l.code));
    (l.tried, l.wrong) = (true, None);
    s.win.notes.locked = Some(l);
    ui.close_popups();
    leave::go(s, ui, To::Locked { path, code });
}
fn otherwise(s: &mut Session, ui: &mut Ui) {
    let x = &s.win.notes.read;
    if x.said.is_empty() {
        note(ui, tr("notes.read_none").text);
        return;
    }
    title(ui, &x.title());
    note(ui, x.about());
    let area = ui.alloc_fill((x.said.len() as f32).min(SHOWN) * ROW);
    VirtualList::new("list", x.said.len(), ROW).show(ui, area, |ui, i, r| {
        row(ui, r, &x.said[i], x.said[i].icon);
    });
}
fn repairs(s: &mut Session, ui: &mut Ui) {
    let p = s.f.p.clone();
    let f = &p.foreign;
    title(ui, &count(f));
    if f.repaired() > 0 {
        note(ui, tr(told(s)).text);
    }
    let n = f.notes.len();
    let area = ui.alloc_fill((n as f32).min(SHOWN) * ROW);
    let mut goal = None;
    VirtualList::new("list", n, ROW).show(ui, area, |ui, i, r| {
        let said = words::note(&p, &f.notes[i]);
        let icon = if i < f.repairs().len() { said.icon } else { "info" };
        if row(ui, r, &said, icon) {
            goal = said.goal;
        }
    });
    if s.app.engine.doc.opened_unsaved().is_some() && !s.files.read_only {
        ui.space(8.0);
        ui.row(24.0, |ui| {
            Button::cmd("project.save").show(ui);
        });
    }
    if let Some(g) = goal {
        go(s, ui, g);
    }
}
/// Whether the file has the repairs: only a project that is on disk as it is says so.
fn told(s: &Session) -> &'static str {
    match s.app.engine.doc.opened_unsaved() {
        Some(_) => "notes.kept",
        None if s.app.engine.doc.dirty() || s.f.p.path.is_empty() => "notes.pending",
        None => "notes.written",
    }
}
/// The object, where it is, and what was done to it. True: it was pressed and leads somewhere.
fn row(ui: &mut Ui, r: Rect, said: &Said, icon: &str) -> bool {
    let t = ui.theme;
    let id = ui.make_id("row");
    let goes = said.goal.is_some();
    let o = ui.interact(r, id, if goes { Sense::PART } else { Sense::HOVER });
    if goes && o.hovered {
        ui.draw.rrect(r, R3, t.bg_hover);
    }
    let mut c = r.inset2(4.0, 3.0);
    // room for the scroll bar
    c.cut_r(8.0);
    ui.draw.icon(rect(c.x, c.y, 14.0, 16.0), icon, 14.0, if goes && o.hovered { t.text_1 } else { t.text_3 });
    c.cut_l(22.0);
    let top = c.cut_t(16.0);
    let what = if said.name.is_empty() { top } else { c };
    if !said.name.is_empty() {
        let w = ui.draw.text.width(&said.at, T10).ceil().min(top.w * 0.5);
        ui.draw.text_elided(rect(top.r() - w, top.y, w, top.h), &said.at, T10, t.text_3, Align::Right, Elide::Middle);
        let name = rect(top.x, top.y, (top.w - w - 8.0).max(0.0), top.h);
        ui.draw.text_elided(name, &said.name, T11.weight(600), t.text_1, Align::Left, Elide::Middle);
    }
    ui.draw.text_elided(what, &said.what, T11, t.text_2, Align::Left, Elide::End);
    if ui.draw.text.width(&said.what, T11) > what.w {
        ui.tooltip(&o, &said.what, None, None);
    }
    ui.node(id, "row", r, if goes { Role::Button } else { Role::Text }, &said.line(), |n| {
        n.value(said.at.clone());
    });
    goes && o.clicked
}
fn refusal(s: &mut Session, ui: &mut Ui) {
    let Some(x) = s.win.notes.refused.take() else {
        ui.close_popups();
        return;
    };
    let name = file_name(&x.path.to_string_lossy()).to_string();
    title(ui, &trf("notes.refused", &[("name", &name)]));
    let r = ui.alloc_fill(ROW);
    row(ui, r, &x.said, "error");
    ui.separator();
    let mut go = None;
    if x.older.is_empty() {
        note(ui, tr("notes.no_older").text);
    } else {
        title(ui, tr("notes.older").text);
        note(ui, tr("notes.in_place").text);
        go = older(ui, &x.older);
    }
    ui.row(24.0, |ui| {
        let show = ui.cmds.label("media.show");
        if Button::new(Caption::keyed("finder", &show)).icon("external").ghost().show(ui).clicked {
            ui.plat.reveal(&x.path);
        }
    });
    let path = x.path.clone();
    s.win.notes.refused = Some(x);
    if let Some(version) = go {
        ui.close_popups();
        leave::go(s, ui, To::Version { path, version });
    }
}
fn older(ui: &mut Ui, v: &[Point]) -> Option<PathBuf> {
    let t = ui.theme;
    let mut go = None;
    let area = ui.alloc_fill((v.len() as f32).min(SHOWN) * 28.0);
    VirtualList::new("older", v.len(), 28.0).show(ui, area, |ui, i, r| {
        let p = &v[i];
        let id = ui.make_id("point");
        let o = ui.interact(r, id, Sense::CLICK);
        let lit = ui.row_fill(r, false, o.hovered, false);
        ui.draw.icon(rect(r.x + 4.0, r.y, 14.0, r.h), "versions", 14.0, t.promote_if(t.text_3, lit));
        let label = tr("notes.open_older");
        let bw = ui.draw.text.width(label.text, T11.weight(500)).ceil() + 16.0;
        let b = rect(r.r() - bw - 2.0, r.cy() - 9.0, bw, 18.0);
        let when = pn_ui::i18n::local_time(p.at as i64);
        let size = crate::status::bytes(p.bytes);
        let w = ui.draw.text.width(&size, N10).ceil();
        ui.draw.text_in(rect(b.x - w - 8.0, r.y, w, r.h), &size, N10, t.promote_if(t.text_3, lit), Align::Right);
        ui.draw.text_elided(
            rect(r.x + 26.0, r.y, (b.x - w - 12.0 - r.x - 26.0).max(0.0), r.h),
            &when,
            N11,
            t.promote_if(t.text_2, lit),
            Align::Left,
            Elide::End,
        );
        if Button::new(label).ghost().small().at(b).show(ui).clicked || o.double_clicked {
            go = Some(p.path.clone());
        }
        ui.tooltip(&o, &when, None, Some(&p.path.to_string_lossy()));
        ui.node(id, "point", r, Role::Row, &when, |n| {
            n.value(size.clone());
        });
    });
    go
}
