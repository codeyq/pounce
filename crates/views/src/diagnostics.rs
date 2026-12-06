//! Diagnostics (ui-diagnostics): reports of faults and crashes to read, and the bundle that somebody may save for whoever helps. Everything that
//! would be in the file stands here before it is saved, part by part; what is saved is what was read. Nothing is sent anywhere.
use crate::session::Session;
use pn_base::{Rect, file_name, rect};
use pn_commands::diagnostics::{self, Bundle, Report, SECTIONS};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("diag.title", "Diagnostics", "诊断"),
    (
        "diag.note",
        "Nothing is sent anywhere. The file holds what is listed here and nothing else: no names, no media, no paths.",
        "不会发送到任何地方。文件只含这里列出的内容，没有姓名、素材和路径。",
    ),
    ("diag.reading", "Reading", "正在读取"),
    ("diag.save", "Save file…", "存储文件…"),
    ("diag.nothing", "No part is chosen", "没有选择任何部分"),
    ("diag.saved", "Diagnostics saved: {name}", "诊断文件已存储：{name}"),
    ("diag.not_saved", "The file could not be saved: {reason}", "文件没有存储：{reason}"),
    ("diag.show", "Show in Finder", "在访达中显示"),
    ("diag.include", "In the file", "存入文件"),
    ("diag.crashed", "Pounce ended unexpectedly the last time", "上次 Pounce 意外退出"),
    ("diag.look", "Show", "查看"),
    ("diag.none", "Nothing here", "没有内容"),
    ("diag.app", "Application", "应用"),
    ("diag.system", "System", "系统"),
    ("diag.settings", "Settings", "设置"),
    ("diag.project", "Project in numbers", "项目的数量"),
    ("diag.performance", "Performance", "性能"),
    ("diag.reports", "Faults and crashes", "故障与崩溃"),
    ("diag.log", "Log without values", "不含内容的日志"),
];
const NAMES: [&str; 7] = ["diag.app", "diag.system", "diag.settings", "diag.project", "diag.performance", "diag.reports", "diag.log"];
const ROW: f32 = 24.0;
const LINE: f32 = 15.0;
const WIDTH: f32 = 780.0;
const SEEN: &str = "diagnostics/seen";
struct Read {
    bundle: Arc<Bundle>,
    reports: Vec<Report>,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Shown {
    Section(usize),
    Report(usize),
}
#[derive(Default)]
pub struct Diagnostics {
    ask: bool,
    looked: bool,
    reading: bool,
    read: Option<Read>,
    /// What comes from the thread that reads.
    slot: Arc<parking_lot::Mutex<Option<Read>>>,
    shown: Option<Shown>,
    /// Sections that are not wanted in the file.
    off: HashSet<&'static str>,
    /// The text that is shown, wrapped for this many characters.
    lines: Option<(Shown, usize, Vec<String>)>,
    save: Option<Ticket<Option<PathBuf>>>,
}
fn popup() -> Id {
    Id::new("diagnostics")
}
fn read(s: &mut Session, ui: &Ui) {
    let d = &mut s.win.diagnostics;
    if d.reading {
        return;
    }
    d.reading = true;
    let (app, slot, wake) = (s.app.clone(), d.slot.clone(), ui.waker());
    pn_base::sys::spawn("pounce.diagnostics", pn_base::sys::Qos::UserInitiated, move || {
        let r = Read { bundle: diagnostics::bundle(&app), reports: diagnostics::reports() };
        *slot.lock() = Some(r);
        wake.wake();
    });
}
pub fn open(s: &mut Session, ui: &mut Ui) {
    s.win.diagnostics.ask = true;
    ui.repaint();
}
/// Once per pass: a crash of the session before this one is said once; the file that was asked for is written.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    if !std::mem::replace(&mut s.win.diagnostics.looked, true) && s.real {
        read(s, ui);
    }
    let came = s.win.diagnostics.slot.lock().take();
    if let Some(r) = came {
        let d = &mut s.win.diagnostics;
        (d.reading, d.lines) = (false, None);
        let newest = r.reports.iter().find(|r| r.crash).map(|r| r.when.clone()).unwrap_or_default();
        d.read = Some(r);
        let seen = ui.persist.get(SEEN).unwrap_or("").to_string();
        if newest > seen {
            ui.persist.set(SEEN, newest);
            // the first session has nothing to compare with
            if s.real && !ui.popup_open(popup()) {
                s.toast(ui, Toast::new(ToastKind::Info, tr("diag.crashed").text).action(tr("diag.look").text, "app.diagnostics"));
            }
        }
        ui.relayout();
    }
    if let Some(t) = s.win.diagnostics.save.take() {
        match t.poll() {
            Some(Some(p)) => save(s, ui, p),
            Some(None) => {}
            None => s.win.diagnostics.save = Some(t),
        }
    }
}
fn save(s: &mut Session, ui: &mut Ui, path: PathBuf) {
    let d = &s.win.diagnostics;
    let Some(b) = d.read.as_ref().map(|r| r.bundle.id.clone()) else { return };
    let path = if path.extension().is_some_and(|e| e == "json") { path } else { path.with_extension("json") };
    let only: Vec<&str> = SECTIONS.into_iter().filter(|x| !d.off.contains(x)).collect();
    // the panel of the system asked before it replaces a file
    let args = json!({"op": "save", "path": path.to_string_lossy(), "bundle": b, "sections": only, "overwrite": true});
    let t = match s.try_run(ui, "diagnostics", args) {
        Ok(_) => Toast::new(ToastKind::Ok, trf("diag.saved", &[("name", file_name(&path.to_string_lossy()))])),
        Err(e) => {
            let e = format!("{e:#}");
            Toast::new(ToastKind::Error, trf("diag.not_saved", &[("reason", &crate::said::why(&e))]))
        }
    };
    s.toast(ui, t);
}
/// Over everything, wherever the window is.
pub fn popups(s: &mut Session, ui: &mut Ui) {
    if std::mem::take(&mut s.win.diagnostics.ask) {
        ui.close_popups();
        ui.open_popup(popup(), Id::NONE);
        s.win.diagnostics.shown = None;
        read(s, ui);
    }
    if !ui.popup_open(popup()) {
        return;
    }
    let full = ui.screen();
    let w = WIDTH.min(full.w - 32.0);
    let h = (full.h - dim::TOP - dim::BOTTOM - 32.0).min(560.0);
    let at = rect(full.cx(), dim::TOP, 1.0, 1.0);
    let mut o = PopupOpts::new(at, w).align(0.5);
    o.height = Some(h);
    ui.popup(popup(), &o, |ui| content(s, ui, w - 20.0, h - 20.0));
}
fn content(s: &mut Session, ui: &mut Ui, w: f32, h: f32) {
    crate::bars::title(ui, tr("diag.title").text);
    crate::bars::note(ui, tr("diag.note").text);
    let body = ui.alloc_fill((h - 88.0).max(120.0));
    let Some(r) = s.win.diagnostics.read.take() else {
        ui.draw.text_in(body, tr("diag.reading").text, T11, ui.theme.text_3, Align::Center);
        return;
    };
    let mut d = std::mem::take(&mut s.win.diagnostics.off);
    // everything that can be read, and what of it goes into the file
    let items: Vec<Shown> = SECTIONS
        .iter()
        .enumerate()
        .flat_map(|(i, id)| std::iter::once(Shown::Section(i)).chain((0..r.reports.len()).filter(|_| *id == "reports").map(Shown::Report)))
        .collect();
    let shown = s.win.diagnostics.shown.filter(|x| items.contains(x)).unwrap_or(match r.reports.is_empty() {
        true => Shown::Section(0),
        false => Shown::Report(0),
    });
    let left = rect(body.x, body.y, 248.0, body.h);
    let mut go = None;
    VirtualList::new("parts", items.len(), ROW).show(ui, left, |ui, i, row| {
        if part(ui, row, items[i], &r, &mut d, shown) {
            go = Some(items[i]);
        }
    });
    let right = rect(left.r() + 10.0, body.y, w - left.w - 10.0, body.h);
    text(s, ui, right, shown, &r);
    let mut save = false;
    ui.space(6.0);
    ui.row(24.0, |ui| {
        // (a file of no part at all)
        let nothing = SECTIONS.iter().all(|x| d.contains(x)).then(|| tr("diag.nothing").text);
        save = Button::new(tr("diag.save")).icon("save").unavailable(nothing).show(ui).clicked;
        if Button::new(Caption::keyed("finder", tr("diag.show").text)).icon("external").ghost().show(ui).clicked {
            match shown {
                Shown::Report(i) => ui.plat.reveal(&r.reports[i].file),
                _ => ui.run("app.log"),
            }
        }
    });
    let made = r.bundle.made.clone();
    s.win.diagnostics.read = Some(r);
    s.win.diagnostics.off = d;
    s.win.diagnostics.shown = Some(go.unwrap_or(shown));
    if go.is_some() {
        ui.relayout();
    }
    if save && s.win.diagnostics.save.is_none() {
        let name = format!("Pounce {} {}.json", tr("diag.title").text, part_of(&made, 0, 16).replace(':', "."));
        s.win.diagnostics.save = Some(ui.plat.save_panel(SavePanel { name, extensions: vec!["json".into()], ..Default::default() }));
    }
}
/// A part of the file, or a report in it. True: it was pressed.
fn part(ui: &mut Ui, r: Rect, what: Shown, read: &Read, off: &mut HashSet<&'static str>, shown: Shown) -> bool {
    let t = ui.theme;
    let id = ui.make_id(match what {
        Shown::Section(i) => SECTIONS[i].to_string(),
        Shown::Report(i) => format!("report.{i}"),
    });
    let on = what == shown;
    match what {
        Shown::Section(i) => {
            let x = &read.bundle.sections[i];
            let mut c = r;
            let check = c.cut_l(26.0);
            let o = ui.press_row("diagnostics", c, id);
            let lit = ui.row_fill(c, on, o.hovered, false);
            let mut wanted = !off.contains(x.id);
            let name = tr(NAMES[i]).text;
            if Toggle::new(Caption::keyed(&format!("in.{}", x.id), name))
                .bare()
                .at(check.left_strip(22.0).mid_strip(14.0))
                .show(ui, &mut wanted)
                .changed
            {
                if wanted {
                    off.remove(x.id)
                } else {
                    off.insert(x.id)
                };
            }
            let n = x.items.to_string();
            let w = ui.draw.text.width(&n, N10).ceil();
            ui.draw.text_in(rect(c.r() - w - 6.0, c.y, w, c.h), &n, N10, t.promote_if(t.text_3, lit), Align::Right);
            let ink = t.promote_if(if wanted { t.text_1 } else { t.text_3 }, lit);
            ui.draw.text_elided(rect(c.x + 6.0, c.y, c.w - w - 18.0, c.h), name, T11.weight(600), ink, Align::Left, Elide::End);
            ui.node(id, x.id, c, Role::Row, name, |nd| {
                nd.value(n.clone()).flag(Flags::SELECTED, on);
            });
            o.clicked
        }
        Shown::Report(i) => {
            let x = &read.reports[i];
            let mut c = r;
            c.cut_l(26.0);
            let o = ui.press_row("diagnostics", c, id);
            ui.row_fill(c, on, o.hovered, false);
            let icon = if x.crash { "error" } else { "warning" };
            ui.draw.icon(rect(c.x + 6.0, c.y, 12.0, c.h), icon, 12.0, if x.crash { t.err } else { t.warn });
            let line = format!("{}  {}", part_of(&x.when, 5, 16), x.what);
            ui.draw.text_elided(rect(c.x + 24.0, c.y, c.w - 28.0, c.h), &line, T11, t.text_2, Align::Left, Elide::End);
            ui.tooltip(&o, &x.what, None, Some(&x.when));
            ui.node(id, ("report", i), c, Role::Row, &line, |nd| {
                nd.flag(Flags::SELECTED, on);
            });
            o.clicked
        }
    }
}
/// Characters of a time ("2026-11-26 08:30:00").
fn part_of(when: &str, from: usize, to: usize) -> String {
    when.chars().take(to).skip(from).collect()
}
/// Lines of a text that are no longer than a row: everything can be read.
fn wrap(text: &str, chars: usize) -> Vec<String> {
    let mut out = vec![];
    for l in text.lines() {
        let c: Vec<char> = l.chars().collect();
        if c.is_empty() {
            out.push(String::new());
        }
        out.extend(c.chunks(chars.max(8)).map(|x| x.iter().collect::<String>()));
    }
    out
}
fn text(s: &mut Session, ui: &mut Ui, r: Rect, shown: Shown, read: &Read) {
    let t = ui.theme;
    ui.draw.rrect(r, R3, t.bg_well);
    let a = r.inset2(8.0, 6.0);
    let one = ui.draw.text.width("0000000000", MONO).max(10.0) / 10.0;
    let chars = ((a.w - 12.0) / one).floor().max(8.0) as usize;
    let d = &mut s.win.diagnostics;
    if d.lines.as_ref().is_none_or(|l| (l.0, l.1) != (shown, chars)) {
        let text = match shown {
            Shown::Section(i) => read.bundle.sections[i].text(),
            Shown::Report(i) => serde_json::to_string_pretty(&read.reports[i].value).unwrap_or_default(),
        };
        d.lines = Some((shown, chars, wrap(&text, chars)));
    }
    let Some((_, _, lines)) = &d.lines else { return };
    if lines.is_empty() {
        ui.draw.text_in(r, tr("diag.none").text, T11, t.text_3, Align::Center);
    }
    let key = match shown {
        Shown::Section(i) => i,
        Shown::Report(i) => 100 + i,
    };
    VirtualList::new(&format!("text.{key}"), lines.len(), LINE).show(ui, a, |ui, i, row| {
        ui.draw.text_in(row, &lines[i], MONO, t.text_2, Align::Left);
        ui.node(Id::NONE, ("line", i), row, Role::Text, &lines[i], |_| {});
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_character_is_shown() {
        assert_eq!(wrap("abc\n\nabcdefghij", 8), ["abc", "", "abcdefgh", "ij"]);
        assert_eq!(NAMES.len(), SECTIONS.len());
        for (n, s) in NAMES.iter().zip(SECTIONS) {
            assert_eq!(n.trim_start_matches("diag."), s);
        }
    }
}
