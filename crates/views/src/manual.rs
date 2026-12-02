//! The manual in the window (ui-help): offline, made from what the commands, effects, transitions and generators are, searched as it is typed, in the language
//! of the interface. (`help` gives the same pages to agents and the command line.)
use crate::session::Session;
use pn_commands::help::{Lang as Language, Page, page, search, topics};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;

pub const STRINGS: &[Entry] = &[
    ("manual.title", "Manual", "手册"),
    ("manual.search", "Search the manual", "搜索手册"),
    ("manual.pages", "{n} pages", "{n} 页"),
    ("manual.none", "No page has these words", "没有包含这些词的页面"),
];
const MOST: usize = 12;
#[derive(Default)]
pub struct Manual {
    pub text: String,
    focus: bool,
    /// What was found for which words, in which language.
    found: Option<(String, bool, Vec<Page>)>,
    pub open: Option<String>,
    all: usize,
}
fn language() -> (Language, bool) {
    let zh = pn_ui::i18n::lang() == Lang::Zh;
    (if zh { Language::Zh } else { Language::En }, zh)
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str) -> bool {
    if id != "app.manual" {
        return false;
    }
    s.click(crate::Obj::App, None);
    crate::layout::show(ui, s.page, crate::layout::PanelId::Inspector);
    ui.persist.set_bool("section/app/manual", true);
    s.win.manual.focus = true;
    true
}
/// The section of the application's Inspector.
pub fn section(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    if !Section::new(tr("manual.title")).addr("app/manual").persist("app/manual").closed(true).show(ui).open {
        return;
    }
    let field = ui.alloc_fill(32.0);
    let mut text = std::mem::take(&mut s.win.manual.text);
    let f = TextField::new(Caption::keyed("manual-search", tr("manual.search").text)).placeholder(tr("manual.search").text).at(field.inset2(10.0, 5.0)).show(ui, &mut text);
    if std::mem::take(&mut s.win.manual.focus) {
        ui.set_focus(f.id, true);
        ui.reveal(field)
    }
    let (l, zh) = language();
    let words = text.trim().to_string();
    let m = &mut s.win.manual;
    m.text = text;
    if m.all == 0 {
        m.all = topics().len()
    }
    if words.is_empty() {
        m.found = None
    } else if m.found.as_ref().is_none_or(|f| f.0 != words || f.1 != zh) {
        m.found = Some((words.clone(), zh, search(&words, l, MOST).into_iter().map(|p| p.0).collect()));
        m.open = None
    }
    let Some((_, _, pages)) = m.found.clone() else {
        let r = ui.alloc_fill(22.0);
        let all = trf("manual.pages", &[("n", &s.win.manual.all.to_string())]);
        ui.draw.text_in(r.inset2(10.0, 0.0), &all, T11, t.text_3, Align::Left);
        return;
    };
    if pages.is_empty() {
        let r = ui.alloc_fill(22.0);
        ui.draw.text_in(r.inset2(10.0, 0.0), tr("manual.none").text, T11, t.text_3, Align::Left);
        ui.node(pn_ui::prelude::Id::NONE, "manual-none", r, Role::Text, tr("manual.none").text, |_| {});
        return;
    }
    for p in &pages {
        let r = ui.alloc_fill(24.0);
        let id = ui.make_id(("manual", &*p.id));
        let o = ui.press_row("manual", r, id);
        let open = s.win.manual.open.as_ref() == Some(&p.id);
        let lit = ui.row_fill(r, open, o.hovered, false);
        ui.draw.icon(rect(r.x + 10.0, r.y, 14.0, r.h), "help", 14.0, t.promote_if(t.text_3, lit));
        ui.draw.text_elided(rect(r.x + 30.0, r.y, r.w - 40.0, r.h), &p.title, T11, t.promote_if(t.text_1, lit), Align::Left, Elide::End);
        ui.node(id, ("manual", &*p.id), r, Role::Row, &p.title, |n| {
            n.flag(Flags::EXPANDED, open);
        });
        if o.clicked {
            s.win.manual.open = if open { None } else { Some(p.id.clone()) }
        }
        if open {
            let body = page(&p.id, l).map(|p| p.text).unwrap_or_default();
            let w = (ui.area().w - 40.0).max(80.0);
            let lines: f32 = body.lines().map(|l| (ui.draw.text.width(l, T11) / w).ceil().max(1.0)).sum();
            let r = ui.alloc_fill(lines * 16.0 + 8.0);
            ui.draw.text_wrapped(rect(r.x + 30.0, r.y + 4.0, w, r.h), &body, T11, t.text_2, Align::Left, lines as usize + 2);
            ui.node(pn_ui::prelude::Id::NONE, ("manual-text", &*p.id), r, Role::Text, &body, |_| {});
        }
    }
    ui.space(6.0);
}
