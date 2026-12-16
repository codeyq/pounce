//! The card beside what is pointed at (C-59). Above what Pounce knows of it, at once; below a field to ask the assistant, with up to three things that are often asked of such a thing. With the
//! assistant's column open the answer comes there; with it closed it comes here, because opening the column would move what is pointed at.
use super::what::{self, Told};
use super::{NUMBERS, Sent, suggestions};
use crate::chat::{self, Column};
use crate::session::Session;
use pn_commands::chat::Phase;
use pn_ui::i18n::{tr, trf};
use pn_ui::prelude::*;

const W: f32 = 320.0;
const PAD: f32 = 12.0;
const IN: f32 = W - 2.0 * PAD;
/// The most of an answer that is seen at once.
const ANSWER: f32 = 220.0;
/// While the card has the keyboard every key is its own, but for these: saving, every page, and how the window looks. They leave it as a press elsewhere does, but for those after which nothing else
/// is looked at (`STAYS`): one types on.
pub const LETS: &[&str] = &{
    const PAGES: &[&str] = &crate::session::COMMANDS;
    const MORE: &[&str] = &["project.save", "page.last", "panel.assistant", "window.fullscreen", "ui.larger", "ui.smaller"];
    let mut all = [""; PAGES.len() + MORE.len()];
    let mut i = 0;
    while i < all.len() {
        all[i] = if i < PAGES.len() { PAGES[i] } else { MORE[i - PAGES.len()] };
        i += 1
    }
    all
};

pub const STAYS: &[&str] = &["project.save", "window.fullscreen", "ui.larger", "ui.smaller"];

/// A line of the upper part: its text, how it is drawn, and the space before it.
struct Line {
    text: String,
    font: Font,
    ink: Color,
    icon: &'static str,
    gap: f32,
    key: &'static str,
}
fn upper(ui: &Ui, told: &Told) -> Vec<Line> {
    let t = ui.theme;
    let mut v = vec![];
    let mut add = |key: &'static str, text: String, font: Font, ink: Color, icon: &'static str, gap: f32| {
        if !text.trim().is_empty() {
            v.push(Line { text, font, ink, icon, gap, key })
        }
    };
    let mut now = vec![];
    if !told.place.is_empty() {
        now.push(told.place.clone())
    }
    if !told.value.is_empty() {
        now.push(trf("point.now", &[("value", &told.value)]))
    }
    if !told.default.is_empty() {
        now.push(trf("point.default", &[("value", &told.default)]))
    }
    if let Some((from, to)) = told.range.split_once(" – ") {
        now.push(trf("point.range", &[("from", from), ("to", to)]))
    }
    add("does", told.does.clone(), T12, t.text_1, "", 6.0);
    add("off", told.off.clone(), T12, t.warn, "warning", 6.0);
    add("value", now.join(" · "), T11, t.text_2, "", 6.0);
    add("how", told.how.clone(), T11, t.text_3, "", 4.0);
    if !told.menu.is_empty() {
        add("menu", trf("replay.menu", &[("menu", &told.menu)]), T11, t.text_3, "", 4.0)
    }
    v
}
/// Where a card of this size stands: beside what is pointed at, over none of it, inside of the window. `of`: all that is pointed at, the last one first, and where.
pub fn place(of: &[(Rect, Vec2)], w: f32, h: f32, full: Rect) -> Rect {
    const GAP: f32 = 12.0;
    let s = full.inset(8.0);
    // (beside something large the card stands beside the pointer)
    let of: Vec<Rect> = of.iter().map(|(r, at)| if r.w > 0.5 * full.w || r.h > 0.5 * full.h { rect(at.x - 8.0, at.y - 8.0, 16.0, 16.0) } else { *r }).collect();
    let into = |r: Rect| rect(r.x.clamp(s.x, (s.r() - w).max(s.x)), r.y.clamp(s.y, (s.b() - h).max(s.y)), w, h);
    let covers = |r: &Rect| of.iter().map(|a| r.intersect(a)).filter(|x| x.w > 0.0 && x.h > 0.0).map(|x| x.w * x.h).sum::<f32>();
    let beside = |a: &Rect| {
        let (x, y) = (a.cx() - w / 2.0, a.cy() - 40.0);
        [rect(a.r() + GAP, y, w, h), rect(a.x - GAP - w, y, w, h), rect(x, a.b() + GAP, w, h), rect(x, a.y - GAP - h, w, h)]
    };
    // the first place that covers nothing; else the one that covers least
    let all: Vec<Rect> = of.iter().flat_map(beside).map(into).collect();
    all.iter().find(|r| covers(r) == 0.0).or_else(|| all.iter().min_by(|a, b| covers(a).total_cmp(&covers(b)))).copied().unwrap_or(into(rect(s.cx() - w / 2.0, s.cy() - h / 2.0, w, h)))
}
pub fn show(s: &mut Session, column: &mut Column, ui: &mut Ui) {
    let theirs = ui.done_for() != 0;
    let Some(pick) = s.win.point.picks.last() else {
        s.win.point.close();
        return;
    };
    let thing = pick.thing().clone();
    let busy = s.app.chat.phase() != Phase::Idle;
    // a press elsewhere closes it, unless something is written in it or is being answered
    let elsewhere = ui.card_let_go() && ui.frame_no() > s.win.point.since;
    let answering = s.win.point.sent.is_some() && busy;
    if elsewhere && s.win.point.text.trim().is_empty() && !answering || ui.card_esc() && !theirs {
        leave(s, column);
        ui.relayout();
        return;
    }
    let told = what::tell(s, ui, &thing);
    let lines = upper(ui, &told);
    let asks = column.able(s);
    // ---------------------------------------------------------------- how large it is
    let name = ui.draw.text.wrap_limited(&thing.name, T13.weight(600), IN - 4.0, 2);
    let name_h = name.lines.len() as f32 * T13.lh;
    let wrap = |ui: &mut Ui, l: &Line| ui.draw.text.wrap(&l.text, l.font, IN - if l.icon.is_empty() { 0.0 } else { 18.0 }).height;
    let mut h = PAD + 16.0 + 2.0 + name_h;
    for l in &lines {
        h += l.gap + wrap(ui, l)
    }
    let demo = (!thing.command.is_empty()).then(|| ui.demos.and_then(|f| f(&thing.command))).flatten();
    if let Some(d) = demo {
        h += 8.0 + d.height()
    }
    let how = crate::replay::can_show(s, ui, &thing.command, &thing.addr, !told.off.is_empty());
    if how {
        h += 8.0 + 20.0
    }
    h += 11.0 + 1.0 + 11.0;
    let several = s.win.point.picks.len() > 1;
    // (what goes with a question besides: it is seen before it goes)
    let along = if asks && s.open { column.along(s, ui) } else { String::new() };
    let along_h = if along.is_empty() { 0.0 } else { T10.lh + 8.0 };
    let chips = if several { s.win.point.picks.len() as f32 * 22.0 + 4.0 } else { 0.0 };
    h += chips;
    let sent = s.win.point.sent.clone();
    let answer = if sent.is_some() { s.win.point.answer.clamp(24.0, ANSWER) + 8.0 } else { 0.0 };
    h += answer;
    let rows = ui.draw.text.wrap(&s.win.point.text, T12, IN - 12.0).lines.len().clamp(2, 6) as f32;
    let field = rows * T12.lh + 8.0;
    h += field + 8.0;
    let written = !s.win.point.text.trim().is_empty();
    let sugg: &[&'static str] = if written || sent.is_some() { &[] } else { suggestions(&thing, !told.off.is_empty()) };
    // (one below the other where they have no room side by side)
    let wide: Vec<f32> = sugg.iter().map(|k| (ui.draw.text.width(tr(k).text, T11).ceil() + 20.0).min(IN)).collect();
    let mut low_rows = 1.0;
    let mut x = 0.0;
    for w in &wide {
        if x > 0.0 && x + w > IN {
            (low_rows, x) = (low_rows + 1.0, 0.0)
        }
        x += w + 6.0
    }
    let low = if sugg.is_empty() && !written { 0.0 } else { low_rows * 28.0 - 6.0 };
    h += low + along_h + PAD;
    let note = if !s.open { "point.no_project" } else if !asks { "point.set_up" } else { "" };
    let note_h = if note.is_empty() { 0.0 } else { ui.draw.text.wrap(tr(note).text, T11, IN).height + 6.0 };
    h += note_h;
    // ---------------------------------------------------------------- where it is
    let full = ui.window_rect(thing.win);
    let of: Vec<(Rect, Vec2)> = s.win.point.picks.iter().rev().filter(|p| p.thing().win == thing.win).map(|p| (what::now(ui, p.thing()).unwrap_or(p.thing().rect), p.at)).collect();
    let r = place(&of, W, h, full);
    let r = rect(r.x.round(), r.y.round(), r.w, r.h.round());
    s.win.point.card = r;
    let of = thing.floats;
    ui.card_layer(thing.win, r, of, |ui| {
        // (another card is another one: nothing of what was typed before is in it)
        ui.push_scope_id(Id::new(("point.card", s.win.point.no)), "point");
        ui.draw_popover(r, R6);
        let bg = ui.make_id("card");
        ui.interact(r, bg, Sense::CLICK);
        ui.node(bg, "card", r, Role::Group, &thing.name, |_| {});
        let t = ui.theme;
        let mut b = rect(r.x + PAD, r.y + PAD, IN, r.h - 2.0 * PAD);
        // what it is
        let mut head = b.cut_t(16.0);
        let close = head.cut_r(18.0);
        if IconButton::new("close", Caption::keyed("close", tr("ui.dismiss").text)).small().at(rect(close.x + 2.0, close.y - 3.0, 22.0, 22.0)).show(ui).clicked && !theirs {
            leave(s, column);
            ui.relayout()
        }
        if let Some(k) = &told.key {
            head.cut_r(6.0);
            let w = ui.draw_shortcut(head, k);
            head.cut_r(w + 4.0);
        }
        ui.draw.text_elided(head, &thing.kind, T10, t.text_3, Align::Left, Elide::End);
        ui.node(Id::NONE, "kind", head, Role::Text, &thing.kind, |_| {});
        b.cut_t(2.0);
        let nr = b.cut_t(name_h);
        ui.draw.text_wrapped(nr, &thing.name, T13.weight(600), t.text_1, Align::Left, 2);
        ui.node(Id::NONE, "name", nr, Role::Text, &thing.name, |_| {});
        for l in &lines {
            b.cut_t(l.gap);
            let h = wrap(ui, l);
            let mut c = b.cut_t(h);
            if !l.icon.is_empty() {
                let i = c.cut_l(18.0);
                ui.draw.icon(rect(i.x, i.y + 2.0, 13.0, 13.0), l.icon, 13.0, l.ink)
            }
            ui.draw.text_wrapped(c, &l.text, l.font, l.ink, Align::Left, 0);
            ui.node(Id::NONE, l.key, c, Role::Text, &l.text, |_| {});
        }
        if let Some(d) = demo {
            b.cut_t(8.0);
            let a = b.cut_t(d.height());
            let k = if ui.reduced_motion() { 1.0 } else { Demo::phase(ui.time()) };
            d.paint(ui, a, k);
            ui.node(Id::NONE, "demo", a, Role::Image, &thing.name, |_| {});
            if !ui.reduced_motion() {
                ui.repaint()
            }
        }
        if how {
            b.cut_t(8.0);
            let a = b.cut_t(20.0);
            let k = Button::new(tr("replay.open_step")).key("lesson").ghost().small().icon("play");
            let w = k.wide(ui);
            if k.at(rect(a.x - 6.0, a.y, w, 20.0)).show(ui).clicked && !theirs {
                crate::replay::show_how(s, &thing.command, &thing.addr);
                s.win.point.close();
                ui.relayout()
            }
        }
        b.cut_t(11.0);
        let hair = ui.draw.hair();
        let l = b.cut_t(1.0);
        ui.draw.rect(rect(r.x, l.y, r.w, hair), t.line_firm);
        b.cut_t(11.0);
        lower(s, column, ui, b, &Lower { thing: &thing.name, sugg, wide: &wide, sent, answer, field, chips, note, note_h, along: &along, theirs, busy });
        ui.pop_scope()
    });
}
struct Lower<'a> {
    thing: &'a str,
    sugg: &'a [&'static str],
    wide: &'a [f32],
    sent: Option<Sent>,
    answer: f32,
    field: f32,
    chips: f32,
    note: &'static str,
    note_h: f32,
    along: &'a str,
    theirs: bool,
    busy: bool,
}
/// What is asked, and what came of it.
fn lower(s: &mut Session, column: &mut Column, ui: &mut Ui, mut b: Rect, l: &Lower) {
    let t = ui.theme;
    // ①②③
    if l.chips > 0.0 {
        let mut c = b.cut_t(l.chips);
        let names: Vec<String> = s.win.point.picks.iter().map(|p| p.thing().name.clone()).collect();
        let mut gone = None;
        for (i, name) in names.iter().enumerate() {
            let mut row = c.cut_t(22.0);
            ui.push_scope(("pick", i));
            let x = row.cut_r(22.0);
            let id = ui.make_id("row");
            let o = ui.press_row("point.picks", row, id);
            if o.hovered {
                ui.draw.rrect(row, R3, t.bg_hover)
            }
            let n = rect(row.x + 2.0, row.y, 18.0, row.h);
            ui.draw.circle(vec2(n.cx(), n.cy()), 8.0, t.accent);
            ui.draw.text_in(n, &(i + 1).to_string(), N11.weight(600), pn_ui::theme::ON_LIT, Align::Center);
            ui.draw.text_elided(rect(row.x + 26.0, row.y, row.w - 28.0, row.h), name, T11, t.text_2, Align::Left, Elide::Middle);
            let tip = trf("point.insert", &[("n", NUMBERS[i])]);
            ui.tooltip(&o, &tip, None, None);
            ui.node(id, "row", row, Role::Button, &tip, |n| {
                n.value(name.clone());
            });
            if o.clicked && !l.theirs {
                s.win.point.text.push_str(NUMBERS[i]);
                s.win.point.focus = true
            }
            if IconButton::new("close", Caption::keyed("remove", trf("chat.without", &[("what", name)]).as_str())).small().at(x).show(ui).clicked && !l.theirs {
                gone = Some(i)
            }
            ui.pop_scope()
        }
        if let Some(i) = gone {
            s.win.point.picks.remove(i);
            super::again(s, ui);
            ui.relayout()
        }
    }
    // the answer
    if let Some(sent) = &l.sent {
        let a = b.cut_t(l.answer - 8.0);
        b.cut_t(8.0);
        let (turn, h) = column.brief(s, ui, a, sent);
        if let Some(x) = &mut s.win.point.sent {
            x.turn = turn
        }
        if (h - s.win.point.answer).abs() > 0.5 {
            s.win.point.answer = h;
            ui.relayout()
        }
    }
    // the field
    let f = b.cut_t(l.field);
    let empty = s.win.point.text.is_empty();
    // with nothing written the arrows mean a larger or a smaller thing
    if empty && ui.has_focus(s.win.point.field) && l.sent.is_none() && !l.theirs {
        if ui.key(Key::Up) {
            super::step(s, ui, true)
        } else if ui.key(Key::Down) {
            super::step(s, ui, false)
        }
    }
    let mut text = s.win.point.text.clone();
    let mut go = false;
    let hint = tr(if l.sent.is_some() && l.busy { "chat.hint_next" } else { "point.field" }).text;
    let o = TextField::new(Caption::keyed("message", tr("chat.message").text)).placeholder(hint).multiline(2.0, 6.0).keep().font(T12).sends(&mut go).at(f).show(ui, &mut text);
    s.win.point.field = o.id;
    ui.card_home(o.id, LETS);
    ui.card_stays(STAYS);
    if l.theirs && (go || text != s.win.point.text) {
        ui.held_back(super::HAND);
        go = false
    } else {
        s.win.point.text = text
    }
    if std::mem::take(&mut s.win.point.focus) && !l.theirs {
        ui.set_focus(o.id, false)
    }
    b.cut_t(8.0);
    // what is often asked, or the button
    let mut ask = None;
    let mut row = rect(b.x, b.y, b.w, 22.0);
    if !s.win.point.text.trim().is_empty() {
        let k = Button::new(tr("chat.send")).primary().tip(tr("chat.keys").text);
        let w = k.wide(ui);
        go |= k.at(rect(row.r() - w, row.y, w, 22.0)).show(ui).clicked;
    }
    let mut x = row.x;
    for (k, w) in l.sugg.iter().zip(l.wide) {
        if x > row.x && x + w > row.r() + 0.5 {
            row.y += 28.0;
            x = row.x
        }
        let c = rect(x, row.y, *w, 22.0);
        let id = ui.make_id(*k);
        let o = ui.press_row("point.suggestions", c, id);
        let words = tr(k).text;
        ui.draw.rrect(c, 11.0, if o.hovered { t.bg_hover } else { t.bg_sel_dim });
        ui.draw.text_in(c, words, T11, if o.hovered { t.text_1 } else { t.text_2 }, Align::Center);
        ui.node(id, *k, c, Role::Button, words, |_| {});
        if o.clicked {
            ask = Some(words.to_string())
        }
        x += w + 6.0
    }
    if !l.along.is_empty() {
        let a = rect(b.x, b.b() - T10.lh, b.w, T10.lh);
        ui.draw.text_elided(a, l.along, T10, t.text_3, Align::Left, Elide::End);
        ui.node(Id::NONE, "along", a, Role::Text, l.along, |_| {});
    }
    if l.note_h > 0.0 {
        let n = rect(b.x, b.b() - l.note_h + 6.0, b.w, l.note_h - 6.0);
        ui.draw.text_wrapped(n, tr(l.note).text, T11, t.text_3, Align::Left, 0);
        ui.node(Id::NONE, "note", n, Role::Text, tr(l.note).text, |_| {});
    }
    let _ = l.thing;
    if go && !s.win.point.text.trim().is_empty() {
        ask = Some(s.win.point.text.trim().to_string())
    }
    // (with nothing written Return does what the line says: it leads to where the assistant is set up)
    if go && ask.is_none() && l.note == "point.set_up" {
        ask = Some(String::new())
    }
    if let Some(text) = ask {
        send(s, column, ui, text, l.theirs)
    }
}
/// It is closed. What was begun in the column goes on there.
pub(super) fn leave(s: &mut Session, column: &mut Column) {
    if std::mem::take(&mut s.win.point.moved) && !s.win.point.text.trim().is_empty() {
        let text = std::mem::take(&mut s.win.point.text);
        column.begin(s, &text)
    }
    s.win.point.close()
}
/// It is asked. Where the assistant is not set up yet, its column opens, where it is; what was written and what is pointed at wait there.
fn send(s: &mut Session, column: &mut Column, ui: &mut Ui, text: String, theirs: bool) {
    if theirs || s.driven {
        return ui.held_back(super::HAND);
    }
    if !s.open {
        return ui.say(tr("point.no_project").text);
    }
    if !column.able(s) {
        if !text.is_empty() {
            column.begin(s, &text)
        }
        s.win.point.tags = true;
        s.win.point.close();
        chat::show(ui, true);
        return;
    }
    let shown = chat::shown(ui);
    if let Some((turn, waits)) = column.ask(s, ui, &text) {
        let p = &mut s.win.point;
        p.text.clear();
        (p.sent, p.focus) = (Some(Sent { text, turn, waits }), true);
        if shown {
            // the answer comes in the column
            p.close()
        }
    }
    ui.relayout()
}
