//! The blocking question (C-15) and the command palette (C-14).
use super::*;
use crate::core::{Key, Mods, RectExt, Sense, Z_MODAL, Z_PALETTE};
use crate::i18n::tr;
use crate::render::{Align, BoxStyle};
use crate::text::Elide;
use crate::theme::*;
use pn_base::{Rect, rect, vec2};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    None,
    /// The safe choice: Return, Escape.
    Safe,
    /// What the user asked for, with the loss named in the body.
    Proceed,
}
/// Answer to a question with a third button.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    /// The primary choice: Return.
    Safe,
    Proceed,
    /// Nothing happens: Escape.
    Cancel,
}
/// Blocking question (C-15). Only for the cases of G-58: overwriting or deleting a file on disk, opening a project made by a newer
/// version, quitting while a render writes a file, leaving a changed project that has no file yet (`ask`), giving what macOS keeps (`gives`).
pub struct Question<'a> {
    key: &'a str,
    title: &'a str,
    body: &'a str,
    safe: Caption<'a>,
    proceed: Caption<'a>,
    cancel: Option<Caption<'a>>,
    secret: &'a str,
    gives: bool,
}
impl<'a> Question<'a> {
    /// `title` is the question as a sentence with the object's name, `body` says what will be lost.
    pub fn new(key: &'a str, title: &'a str, body: &'a str, safe: impl Into<Caption<'a>>, proceed: impl Into<Caption<'a>>) -> Self {
        Question { key, title, body, safe: safe.into(), proceed: proceed.into(), cancel: None, secret: "", gives: false }
    }
    /// The part of the body that is for the eyes of the person alone (`Node::secret`): masked wherever the window is read from outside, and the question
    /// is answered by the person's hand alone (an agent that closed it would take the only sight of it away).
    pub fn secret(mut self, s: &'a str) -> Self {
        self.secret = s;
        self
    }
    /// Going on loses nothing: it gives something (a permission). Return is the safe one all the same.
    pub fn gives(mut self) -> Self {
        self.gives = true;
        self
    }
    pub fn show(self, ui: &mut Ui) -> Answer {
        match self.put(ui) {
            None => Answer::None,
            Some(Reply::Proceed) => Answer::Proceed,
            Some(_) => Answer::Safe,
        }
    }
    /// With a third button, which changes nothing. None while it is open.
    pub fn ask(mut self, ui: &mut Ui, cancel: impl Into<Caption<'a>>) -> Option<Reply> {
        self.cancel = Some(cancel.into());
        self.put(ui)
    }
    fn put(self, ui: &mut Ui) -> Option<Reply> {
        let t = ui.theme;
        let id = ui.make_id(self.key);
        let w = 420.0;
        let tp = ui.draw.text.wrap(self.title, T15, w - 40.0);
        let bp = ui.draw.text.wrap(self.body, T12, w - 40.0);
        let s = ui.screen();
        // what is said is seen whole: by scrolling where it is longer than the window
        let around = 20.0 + tp.height + 10.0 + 20.0 + dim::CTL + 20.0;
        let body = bp.height.min((s.h - dim::TOP - dim::BOTTOM - around - 40.0).max(60.0));
        let h = around + body;
        let y = dim::TOP + ((s.h - dim::TOP - dim::BOTTOM - h) * 0.35).round().max(0.0);
        let r = rect(((s.w - w) * 0.5).round(), y, w, h);
        let mut out = None;
        let theirs = !self.secret.trim().is_empty() && ui.done_for() != 0;
        ui.layer(Z_MODAL, s, true, Id::NONE, |ui| {
            ui.push_scope_id(id, self.key);
            ui.draw.rect(s, t.scrim);
            let bg = ui.id_of("scrim");
            if ui.interact(s, bg, Sense::CLICK).pressed {
                ui.held_back(format!("a question is open (\"{}\"); it is answered first", self.title));
            }
            ui.draw.shadow(r, R10, &E2, false);
            let hair = ui.draw.hair();
            ui.draw.boxed(r, &BoxStyle::new(t.bg_popover).radius(R10).border(hair, t.line_firm));
            let mut c = r.inset(20.0);
            let row = c.cut_b(dim::CTL);
            let tr = c.cut_t(tp.height);
            ui.draw.text_wrapped(tr, self.title, T15, t.text_1, Align::Left, 0);
            c.cut_t(10.0);
            if body < bp.height {
                c.cut_b(20.0);
                ScrollArea::vertical("body").show(ui, c, |ui| {
                    let r = ui.alloc_fill(bp.height);
                    ui.draw.text_wrapped(r, self.body, T12, t.text_2, Align::Left, 0)
                });
            } else {
                ui.draw.text_wrapped(c, self.body, T12, t.text_2, Align::Left, 0);
            }
            ui.row_right_in(row, |ui| {
                if Button::new(self.safe).primary().show(ui).clicked {
                    out = Some(Reply::Safe);
                }
                if let Some(c) = self.cancel {
                    if Button::new(c).show(ui).clicked {
                        out = Some(Reply::Cancel);
                    }
                }
            });
            ui.row_in(row, |ui| {
                let b = Button::new(self.proceed);
                if if self.gives { b } else { b.destructive() }.show(ui).clicked {
                    out = Some(Reply::Proceed);
                }
            });
            ui.node(id, "", r, Role::Dialog, self.title, |n| {
                n.value(self.body).secret(self.secret).flag(Flags::MODAL, true);
            });
            ui.pop_scope();
            if ui.input.take(Mods::NONE, Key::Enter) {
                out = Some(Reply::Safe);
            }
            if ui.input.take(Mods::NONE, Key::Escape) || ui.input.take(Mods::CMD, Key::Char('.')) {
                out = Some(if self.cancel.is_some() { Reply::Cancel } else { Reply::Safe });
            }
            if theirs && out.take().is_some() {
                ui.held_back(format!("\"{}\" shows what is for the eyes of the person alone: they answer it", self.title));
            }
        });
        out
    }
}

/// What the window shows while the application is about to close: nothing can be pressed any more.
pub struct Finishing<'a> {
    pub title: &'a str,
    pub line: &'a str,
}
impl Finishing<'_> {
    pub fn show(&self, ui: &mut Ui) {
        let t = ui.theme;
        let id = ui.make_id("finishing");
        let s = ui.screen();
        let (w, h) = (320.0, 84.0);
        let y = dim::TOP + ((s.h - dim::TOP - dim::BOTTOM - h) * 0.35).round().max(0.0);
        let r = rect(((s.w - w) * 0.5).round(), y, w, h);
        ui.layer(Z_MODAL, s, true, Id::NONE, |ui| {
            ui.push_scope_id(id, "finishing");
            ui.draw.rect(s, t.scrim);
            let bg = ui.id_of("scrim");
            if ui.interact(s, bg, Sense::CLICK).pressed {
                ui.held_back(format!("the application is closing: {}", self.title));
            }
            ui.draw.shadow(r, R10, &E2, false);
            let hair = ui.draw.hair();
            ui.draw.boxed(r, &BoxStyle::new(t.bg_popover).radius(R10).border(hair, t.line_firm));
            let c = r.inset(20.0);
            ui.draw.text_in(rect(c.x, c.y, c.w, 20.0), self.title, T15, t.text_1, Align::Left);
            ui.draw.text_in(rect(c.x, c.y + 28.0, c.w, 16.0), self.line, T12, t.text_2, Align::Left);
            ui.node(id, "", r, Role::Dialog, self.title, |n| {
                n.value(self.line).flag(Flags::MODAL, true);
            });
            ui.pop_scope();
        });
    }
}

/// Entry of the command palette besides commands.
#[derive(Clone, Debug, Default)]
pub struct PaletteItem {
    pub id: String,
    pub text: String,
    /// Group or path shown after the text.
    pub path: String,
    pub icon: String,
    pub section: String,
    /// Extra words to match.
    pub words: String,
    pub reason: Option<String>,
    /// Shown while the query starts with this prefix only (">" commands, "@" markers, "#" media, "/" settings).
    pub prefix: Option<char>,
}
/// Result of the palette.
#[derive(Clone, Debug, PartialEq)]
pub enum PaletteOut {
    None,
    /// A command was run (already dispatched).
    Command(String),
    /// Another item was chosen; the rest of the query after its name is the argument.
    Item(String, String),
    /// "=" calculator result was accepted (copied to the clipboard).
    Calc(f64),
}
#[derive(Default)]
struct PalState {
    query: String,
    hi: usize,
    scroll: f32,
    fresh: bool,
    recent: Vec<String>,
}
struct Row {
    score: i32,
    item: PaletteItem,
    cmd: bool,
    shortcut: Option<Shortcut>,
    order: usize,
}
/// Command palette (C-14). Lists every registered command plus the given items.
pub struct Palette;
impl Palette {
    pub fn show(ui: &mut Ui, open: &mut bool, extra: &[PaletteItem]) -> PaletteOut {
        let id = Id::new("command-palette");
        if !*open {
            if let Some(st) = ui.state_ref::<PalState>(id) {
                if st.fresh {
                    ui.state::<PalState>(id).fresh = false;
                }
            }
            return PaletteOut::None;
        }
        let t = ui.theme;
        let mut st = ui.remove_state::<PalState>(id).unwrap_or_default();
        let fid = Id::new("palette-input");
        if !st.fresh {
            st.fresh = true;
            st.query.clear();
            st.hi = 0;
            st.scroll = 0.0;
            ui.close_popups();
            ui.set_focus(fid, false);
        }
        let screen = ui.screen();
        let mut out = PaletteOut::None;
        // Keys that act on the list while the input has focus.
        let keep = ui.input.peek_key().is_some_and(|k| k.key == Key::Enter && k.mods == Mods::CMD);
        let enter = ui.input.take(Mods::NONE, Key::Enter) || (keep && ui.input.take(Mods::CMD, Key::Enter));
        let step = if ui.input.take(Mods::NONE, Key::Down) {
            1
        } else if ui.input.take(Mods::NONE, Key::Up) {
            -1
        } else {
            0
        };
        let esc = ui.input.take(Mods::NONE, Key::Escape) || ui.keys_end(fid);
        let rows = Self::rows(ui, &st, extra);
        let calc = st.query.strip_prefix('=').and_then(|q| crate::core::value::parse_number(q, 0.0, ""));
        let n = rows.len();
        if step != 0 && n > 0 {
            st.hi = (st.hi as i32 + step).rem_euclid(n as i32) as usize;
        }
        st.hi = st.hi.min(n.saturating_sub(1));
        let vis = n.min(10);
        let list_h = if calc.is_some() || n == 0 { 32.0 } else { vis as f32 * 32.0 };
        let w = 640f32.min(screen.w - 24.0);
        let r = rect(((screen.w - w) * 0.5).round(), (screen.h * 0.18).round(), w, 44.0 + list_h + 8.0);
        let a = ui.animate_from(id.child("in"), 0.0, 1.0, M_POP);
        let r = r.offset(0.0, -4.0 * (1.0 - a));
        let mut chosen: Option<usize> = None;
        ui.layer(Z_PALETTE, r, true, Id::NONE, |ui| {
            ui.push_scope("palette");
            ui.draw.push_alpha(a);
            ui.draw.shadow(r, R10, &E2, false);
            let hair = ui.draw.hair();
            ui.draw.boxed(r, &BoxStyle::new(t.bg_popover).radius(R10).border(hair, t.line_firm));
            let mut b = r;
            let head = b.cut_t(44.0);
            ui.draw.icon(rect(head.x + 16.0, head.y, 16.0, head.h), "search", 16.0, t.text_3);
            let ir = rect(head.x + 44.0, head.y, head.w - 60.0, head.h);
            let o = EditOpts {
                font: T15.weight(400),
                color: t.text_1,
                placeholder: tr("ui.commands").text,
                select_all: false,
                ..Default::default()
            };
            let before = st.query.clone();
            let (_, e) = ui.edit_box(fid, ir, ir, &mut st.query, &o);
            ui.node(fid, "query", ir, Role::Field, tr("ui.commands").text, |nd| {
                nd.value(st.query.clone());
            });
            if e.changed && before != st.query {
                st.hi = 0;
                st.scroll = 0.0;
                ui.relayout();
            }
            let c = ui.surface().line;
            ui.draw.hline(head.x, head.b(), head.w, c);
            let list = b.pad(4.0, 4.0, 4.0, 4.0);
            if let Some(v) = calc {
                let s = format!("= {}", trim_num(v));
                ui.draw.text_in(list.top_strip(32.0).inset2(12.0, 0.0), &s, N13, t.text_1, Align::Left);
            } else if n == 0 {
                ui.draw.text_in(list.top_strip(32.0), tr("ui.no_results").text, T11, t.text_3, Align::Center);
            } else {
                let max = (n as f32 * 32.0 - list.h).max(0.0);
                let was = st.scroll;
                if ui.over(list) {
                    if let Some(s) = ui.input.scroll {
                        st.scroll -= s.delta.y;
                    }
                }
                if step != 0 {
                    let y = st.hi as f32 * 32.0;
                    st.scroll = st.scroll.clamp(y + 32.0 - list.h, y);
                }
                st.scroll = st.scroll.clamp(0.0, max);
                if st.scroll != was {
                    ui.moved();
                }
                ui.draw.push_scroll_clip(list);
                let first = (st.scroll / 32.0) as usize;
                for (i, row) in rows.iter().enumerate().skip(first).take(12) {
                    let rr = rect(list.x, list.y + i as f32 * 32.0 - st.scroll, list.w, 32.0);
                    let rid = id.child(i);
                    let ro = ui.interact(rr, rid, Sense::CLICK);
                    if ui.over(rr) && ui.input.delta != vec2(0.0, 0.0) {
                        st.hi = i;
                    }
                    let hi = st.hi == i;
                    if hi {
                        ui.draw.rrect(rr, R3, t.bg_sel);
                    }
                    let dis = row.item.reason.is_some();
                    let ink = |c| if dis { t.promote_if(t.text_4, hi) } else { t.promote_if(c, hi) };
                    // ⌘ for commands without an icon would read as a shortcut
                    if !row.item.icon.is_empty() {
                        ui.draw.icon(rect(rr.x + 12.0, rr.y, 16.0, rr.h), &row.item.icon, 16.0, ink(t.text_2));
                    }
                    let mut x = rect(rr.x + 40.0, rr.y, rr.w - 52.0, rr.h);
                    if let Some(s) = &row.shortcut {
                        let w = ui.draw_shortcut(x, s);
                        x.cut_r(w + 8.0);
                    }
                    let tw = Self::highlight(ui, x, &row.item.text, &st.query, ink(t.text_1));
                    let note = row.item.reason.as_deref().unwrap_or(&row.item.path);
                    if !note.is_empty() {
                        let mut p = x;
                        p.cut_l(tw + 8.0);
                        ui.draw.text_elided(p, note, T11, ink(t.text_3), Align::Left, Elide::End);
                    }
                    let (why, sc, cmd) = (row.item.reason.clone(), row.shortcut, row.cmd);
                    ui.node(rid, row.item.id.as_str(), rr, Role::MenuItem, &row.item.text, |nd| {
                        nd.flag(Flags::SELECTED, hi).flag(Flags::UNAVAILABLE, why.is_some());
                        nd.reason = why.unwrap_or_default();
                        nd.shortcut = sc.map_or(String::new(), |s| s.label());
                        if cmd {
                            nd.command = row.item.id.clone();
                        }
                    });
                    if ro.clicked {
                        chosen = Some(i);
                    }
                }
                ui.draw.pop_clip();
                let mut pos = st.scroll as f64;
                if ui.scroll_thumb(id.child("sy"), list, true, n as f64 * 32.0, list.h as f64, &mut pos, true) {
                    st.scroll = pos as f32;
                    ui.relayout();
                }
            }
            ui.node(id, "", r, Role::Dialog, "Command palette", |nd| {
                nd.flag(Flags::MODAL, true);
            });
            ui.draw.pop_alpha();
            ui.pop_scope();
        });
        if enter && calc.is_none() && n > 0 {
            chosen = Some(st.hi);
        }
        let mut close = esc || (ui.input.pressed.is_some() && !r.contains(ui.input.mouse));
        if let (Some(v), true) = (calc, enter) {
            ui.plat.set_clipboard_text(&trim_num(v));
            out = PaletteOut::Calc(v);
            close = true;
        }
        if let Some(i) = chosen {
            let row = &rows[i];
            if row.item.reason.is_some() {
                ui.plat.beep();
            } else {
                st.recent.retain(|x| *x != row.item.id);
                st.recent.insert(0, row.item.id.clone());
                st.recent.truncate(8);
                if row.cmd {
                    ui.run(&row.item.id);
                    out = PaletteOut::Command(row.item.id.clone());
                } else {
                    let arg = st.query.split_once(' ').map_or("", |x| x.1).to_string();
                    out = PaletteOut::Item(row.item.id.clone(), arg);
                }
                close |= !keep;
            }
        }
        if close {
            *open = false;
            st.fresh = false;
            ui.set_focus(Id::NONE, false);
            ui.relayout();
        }
        *ui.state::<PalState>(id) = st;
        out
    }
    fn rows(ui: &mut Ui, st: &PalState, extra: &[PaletteItem]) -> Vec<Row> {
        let mut q = st.query.trim();
        let prefix = q.chars().next().filter(|c| ">@#/".contains(*c));
        if prefix.is_some() {
            q = q[1..].trim_start();
        }
        let key = q.to_lowercase();
        let mut rows = vec![];
        let mut order = 0;
        let mut push = |item: PaletteItem, cmd: bool, shortcut: Option<Shortcut>, hay: &str, rows: &mut Vec<Row>| {
            order += 1;
            let best = [item.text.as_str(), hay]
                .iter()
                .filter_map(|s| fuzzy(&key, s))
                .max()
                .or_else(|| latin_initials(&item.text).contains(&key).then_some(12));
            let Some(mut score) = best else { return };
            if let Some(i) = st.recent.iter().position(|x| *x == item.id) {
                score += 30 - 3 * i as i32;
            }
            if item.reason.is_some() {
                score -= 1000;
            }
            rows.push(Row { score, item, cmd, shortcut, order });
        };
        if prefix.is_none_or(|c| c == '>') {
            let defs: Vec<_> = ui.cmds.iter().filter(|d| !d.hidden).copied().collect();
            for d in defs {
                let item = PaletteItem {
                    id: d.id.into(),
                    text: ui.cmds.label(d.id),
                    path: String::new(),
                    icon: d.icon.into(),
                    reason: ui.cmds.reason(d.id).map(str::to_string),
                    ..Default::default()
                };
                let hay = format!("{} {} {} {}", d.en, d.zh, d.id, d.words);
                let sc = ui.cmds.shortcut(d.id);
                push(item, true, sc, &hay, &mut rows);
            }
        }
        for e in extra.iter().filter(|e| match (prefix, e.prefix) {
            (None, None) => true,
            (None, Some(_)) => !q.is_empty(),
            (p, e) => p == e,
        }) {
            let hay = format!("{} {}", e.words, e.path);
            push(e.clone(), false, None, &hay, &mut rows);
        }
        rows.sort_by(|a, b| b.score.cmp(&a.score).then(a.order.cmp(&b.order)));
        rows.truncate(200);
        rows
    }
    /// Text with the matching characters in semibold; returns its width.
    fn highlight(ui: &mut Ui, r: Rect, s: &str, q: &str, c: crate::Color) -> f32 {
        let q: Vec<char> = q.trim_start_matches(['>', '@', '#', '/']).to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
        if q.is_empty() || fuzzy(&q.iter().collect::<String>(), s).is_none() {
            return ui.draw.text_in(r, s, T11, c, Align::Left).w;
        }
        let mut runs: Vec<(String, bool)> = vec![];
        let mut i = 0;
        for ch in s.chars() {
            let hit = i < q.len() && ch.to_lowercase().next() == Some(q[i]);
            i += hit as usize;
            match runs.last_mut() {
                Some((t, h)) if *h == hit => t.push(ch),
                _ => runs.push((ch.to_string(), hit)),
            }
        }
        let y = ui.draw.baseline(r.cy(), T11);
        let mut x = r.x;
        for (t, hit) in &runs {
            x += ui.draw.text(x, y, t, if *hit { T11.weight(600) } else { T11 }, c);
        }
        x - r.x
    }
}
fn trim_num(v: f64) -> String {
    let s = format!("{v:.6}");
    crate::i18n::digits(s.trim_end_matches('0').trim_end_matches('.').replace('-', "−"))
}
/// First letters of the pinyin of Han text ("分割片段" → "fgpd").
pub fn latin_initials(s: &str) -> String {
    let l = crate::text::latin::to_latin(s);
    l.split_whitespace().filter_map(|w| w.chars().next()).flat_map(char::to_lowercase).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn initials() {
        assert_eq!(latin_initials("分割片段"), "fgpd");
        assert_eq!(latin_initials("Make compound clip"), "mcc");
        assert_eq!(trim_num(960.0), "960");
        assert_eq!(trim_num(-1.5), "−1.5");
    }
}
