//! Progress, badges, cards, empty states and banners (C-17, C-24, C-57).
use super::*;
use crate::color::Color;
use crate::core::RectExt;
use crate::render::{Align, BoxStyle};
use crate::text::{Elide, Font};
use crate::theme::*;
use pn_base::{Rect, rect, vec2};

/// Progress bar 4 pt high (C-17), optionally with text at the right.
pub struct Progress<'a> {
    cap: Caption<'a>,
    value: f32,
    color: Option<Color>,
    text: &'a str,
    place: Place,
}
impl<'a> Progress<'a> {
    pub fn new(cap: impl Into<Caption<'a>>, value: f32) -> Self {
        Progress { cap: cap.into(), value, color: None, text: "", place: Place::Fill }
    }
    pub fn color(mut self, c: Color) -> Self {
        self.color = Some(c);
        self
    }
    pub fn text(mut self, s: &'a str) -> Self {
        self.text = s;
        self
    }
    pub fn at(mut self, r: Rect) -> Self {
        self.place = Place::At(r);
        self
    }
    pub fn w(mut self, w: f32) -> Self {
        self.place = Place::W(w);
        self
    }
    pub fn show(self, ui: &mut Ui) -> Response {
        let t = ui.theme;
        let mut r = ui.place(self.place, 120.0, 16.0);
        let whole = r;
        if !self.text.is_empty() {
            let w = ui.draw.text.width(self.text, N11).ceil();
            let tr = r.cut_r(w);
            ui.draw.text_in(tr, self.text, N11, t.text_2, Align::Right);
            r.cut_r(8.0);
        }
        let b = ui.draw.snap_rect(r.mid_strip(4.0));
        ui.draw.rrect(b, 2.0, t.bg_well);
        let v = self.value.clamp(0.0, 1.0);
        if v > 0.0 {
            ui.draw.push_clip(rect(b.x, b.y, (b.w * v).max(2.0), b.h));
            ui.draw.rrect(b, 2.0, self.color.unwrap_or(t.accent));
            ui.draw.pop_clip();
        }
        ui.node(Id::NONE, self.cap.key, whole, Role::Progress, self.cap.text, |n| {
            n.value(format!("{:.0} %", v * 100.0));
        });
        Response::new(Id::NONE, whole)
    }
}
impl Ui {
    /// Determinate ring, 14 pt (C-17).
    pub fn ring_progress(&mut self, c: pn_base::Vec2, v: f32) {
        use std::f32::consts::{FRAC_PI_2, TAU};
        let t = self.theme;
        self.draw.ring(c, 6.0, 2.0, t.bg_on);
        if v > 0.0 {
            self.draw.arc(c, 6.0, 2.0, -FRAC_PI_2, -FRAC_PI_2 + TAU * v.min(1.0), t.accent, t.accent, true);
        }
    }
    /// 2 pt progress line at the bottom of a header.
    pub fn header_progress(&mut self, header: Rect, v: f32) {
        let c = self.theme.accent;
        self.draw.rect(rect(header.x, header.b() - 2.0, header.w * v.clamp(0.0, 1.0), 2.0), c);
    }
    /// Badge 14 pt high (C-24); returns its width. `semantic` picks wash and ink.
    pub fn badge(&mut self, x: f32, cy: f32, text: &str, semantic: Option<Color>) -> f32 {
        let t = self.theme;
        let f = T10.weight(500);
        let w = (self.draw.text.width(text, f) + 8.0).ceil();
        let r = rect(x, cy - 7.0, w, 14.0);
        let (bg, ink) = semantic.map_or((t.bg_on, t.text_1), |s| (t.wash(s), s));
        self.draw.rrect(r, R2, bg);
        self.draw.text_in(r, text, f, ink, Align::Center);
        self.node(Id::NONE, text, r, Role::Badge, text, |_| {});
        w
    }
    /// Count badge, 99+ maximum.
    pub fn count_badge(&mut self, x: f32, cy: f32, n: usize) -> f32 {
        let t = self.theme;
        let s = if n > 99 { "99+".into() } else { n.to_string() };
        let w = (self.draw.text.width(&s, N10) + 8.0).ceil().max(14.0);
        let r = rect(x, cy - 7.0, w, 14.0);
        self.draw.rrect(r, 7.0, t.bg_on);
        self.draw.text_in(r, &s, N10, t.text_1, Align::Center);
        w
    }
    /// 6 pt status disc.
    pub fn status_dot(&mut self, c: pn_base::Vec2, color: Color) {
        self.draw.circle(c, 3.0, color)
    }
    /// Dark plate behind text over pictures; returns the rect.
    pub fn plate(&mut self, x: f32, y: f32, text: &str, f: Font) -> Rect {
        let t = self.theme.picture();
        let w = (self.draw.text.width(text, f) + 12.0).ceil();
        let r = rect(x, y, w, 18.0);
        self.draw.rrect(r, R2, t.plate);
        self.draw.text_in(r, text, f, t.text_1, Align::Center);
        r
    }
    /// Feedback plate that follows the pointer during drags (6.8). While objects are dragged it is part of their plate.
    pub fn drag_plate(&mut self, text: &str, warn: bool) {
        if !self.m.drag_refused {
            self.plate_at_pointer(text, warn);
        }
    }
    /// Why the drag that is going on changes nothing (None: it does): instead of the plates of the editors, which would say a value that does
    /// not come. Call it before them in each pass.
    pub fn refuse_drag(&mut self, why: Option<&str>) {
        self.m.drag_refused = why.is_some();
        if let Some(why) = why {
            self.plate_at_pointer(why, true);
        }
    }
    fn plate_at_pointer(&mut self, text: &str, warn: bool) {
        if let Some(d) = &mut self.m.dnd {
            d.words = Some((text.to_string(), warn));
            return;
        }
        let p = self.input.mouse;
        let old = self.draw.push_layer(crate::core::Z_GHOST);
        self.words_plate(pn_base::vec2(p.x + 12.0, p.y + 16.0), text, warn);
        self.draw.pop_layer(old);
    }
    /// The words alone, inside the window.
    pub fn words_plate(&mut self, at: pn_base::Vec2, text: &str, warn: bool) {
        let t = self.theme.picture();
        let w = (self.draw.text.width(text, N11) + 12.0).ceil();
        let (p, s) = (self.input.mouse, self.screen());
        let x = if at.x + w > s.r() { (p.x - 12.0 - w).max(s.x) } else { at.x };
        let y = if at.y + 18.0 > s.b() { p.y - 34.0 } else { at.y };
        let r = self.beside_plates(rect(x, y, w, 18.0));
        self.draw.rrect(r, R2, t.plate_drag);
        self.draw.text_in(r, text, N11, if warn { t.warn } else { t.text_1 }, Align::Center);
        self.node(Id::new("drag-words"), "drag.words", r, Role::Text, text, |_| {});
    }
    /// Place at the pointer that covers no plate drawn there already in this pass.
    pub(crate) fn beside_plates(&mut self, r: Rect) -> Rect {
        let Some(p) = self.m.plate else {
            self.m.plate = Some(r);
            return r;
        };
        let mut r = r;
        if p.overlaps(&r) {
            r.y = if p.b() + 4.0 + r.h <= self.screen().b() { p.b() + 4.0 } else { p.y - 4.0 - r.h };
        }
        self.m.plate = Some(Rect::from_points(vec2(p.x.min(r.x), p.y.min(r.y)), vec2(p.r().max(r.r()), p.b().max(r.b()))));
        r
    }
    /// Standard ghost of dragged objects: icon, name, count, and what a drop here would do.
    pub fn drag_ghost(&mut self, p: pn_base::Vec2, icon: &str, name: &str, count: usize) {
        let t = self.theme;
        let words = self.take_drag_words();
        let ww = words.as_ref().map_or(0.0, |x| self.draw.text.width(&x.0, N11) + 16.0);
        let w = (self.draw.text.width(name, T11).min(220.0) + 40.0 + if count > 1 { 26.0 } else { 0.0 }).max(ww).ceil();
        let h = if words.is_some() { 42.0 } else { 24.0 };
        let s = self.screen();
        let x = if p.x + 12.0 + w > s.r() { (p.x - 12.0 - w).max(s.x) } else { p.x + 12.0 };
        let y = if p.y + 12.0 + h > s.b() { p.y - 12.0 - h } else { p.y + 12.0 };
        let r = self.beside_plates(rect(x, y, w, h));
        self.draw.shadow(r, R4, &E3, false);
        let h = self.draw.hair();
        self.draw.boxed(r, &BoxStyle::new(t.bg_raised).radius(R4).border(h, t.sel_edge));
        let mut c = r.inset2(8.0, 0.0);
        if let Some((x, warn)) = words {
            let l = c.cut_b(18.0);
            let l = rect(l.x, l.y - 3.0, l.w, l.h);
            self.draw.text_elided(l, &x, N11, if warn { t.warn } else { t.text_2 }, Align::Left, Elide::Middle);
            self.node(Id::new("drag-words"), "drag.words", l, Role::Text, &x, |_| {});
        }
        let i = c.cut_l(14.0);
        self.draw.icon(i, icon, 14.0, t.text_2);
        c.cut_l(6.0);
        if count > 1 {
            let b = c.cut_r(22.0);
            self.count_badge(b.x, b.cy(), count);
            c.cut_r(4.0);
        }
        self.draw.text_elided(c, name, T11, t.text_1, Align::Left, Elide::Middle);
    }
    /// Drop target highlight: accent wash and outline.
    pub fn drop_mark(&mut self, r: Rect) {
        let t = self.theme;
        // what it covers can still be read
        self.draw.boxed(r, &BoxStyle::new(t.accent_24.alpha(0.45)).radius(R3).border(1.0, t.accent));
    }
    /// Drop target that is read while it is marked: outline only.
    pub fn drop_outline(&mut self, r: Rect) {
        let c = self.theme.accent;
        self.draw.stroke(r.inset(0.5), R3, 1.0, c);
    }
    /// Insertion line between rows with the disc at its left end.
    pub fn drop_line(&mut self, x: f32, y: f32, w: f32) {
        let c = self.theme.accent;
        self.draw.rect(rect(x, y - 1.0, w, 2.0), c);
        self.draw.circle(vec2(x, y), 2.5, c);
    }
    /// Fill behind a row (2.6): selected, hovered, striped. True when text on it must be promoted.
    pub fn row_fill(&mut self, r: Rect, selected: bool, hovered: bool, stripe: bool) -> bool {
        let t = self.theme;
        let c = if selected {
            t.bg_sel
        } else if hovered {
            t.bg_hover
        } else if stripe {
            t.bg_stripe
        } else {
            return false;
        };
        self.draw.rect(r, c);
        selected || hovered
    }
    /// Outline of a selected card (2.6).
    pub fn card_outline(&mut self, r: Rect, radius: f32, selected: bool, hovered: bool) {
        let t = self.theme;
        let h = self.draw.hair();
        if selected {
            self.draw.stroke(r, radius, 1.5, t.sel_edge);
        } else if hovered {
            self.draw.stroke(r, radius, h, t.line_strong);
        }
    }
}
/// Centered icon, text and up to two buttons (C-57).
pub struct EmptyState<'a> {
    pub icon: &'a str,
    pub text: &'a str,
    pub hint: &'a str,
    /// Commands shown as secondary buttons.
    pub cmds: &'a [&'a str],
}
impl EmptyState<'_> {
    pub fn show(&self, ui: &mut Ui, r: Rect) {
        let t = ui.theme;
        let width = |id: &&str| {
            let ic = ui.cmds.get(id).is_some_and(|d| !d.icon.is_empty());
            (ui.draw.text.width(&ui.cmds.label(id), T11.weight(500)).ceil() + 20.0 + if ic { 20.0 } else { 0.0 }).max(56.0)
        };
        let w: Vec<f32> = self.cmds.iter().map(width).collect();
        let total: f32 = w.iter().sum::<f32>() + 8.0 * w.len().saturating_sub(1) as f32;
        // (buttons that have no room beside each other stand below each other)
        let below = w.len() > 1 && total > r.w - 16.0;
        let mut h = 32.0 + 12.0 + 16.0;
        if !self.hint.is_empty() {
            h += 16.0;
        }
        if !self.cmds.is_empty() {
            h += 12.0 + if below { 28.0 * w.len() as f32 - 6.0 } else { 22.0 };
        }
        let mut c = rect(r.x + 8.0, (r.cy() - h * 0.5 - 24.0).max(r.y + 8.0).round(), r.w - 16.0, h);
        let i = c.cut_t(32.0);
        ui.draw.icon_light(i, self.icon, 32.0, t.text_4);
        c.cut_t(12.0);
        let l = c.cut_t(16.0);
        ui.draw.text_in(l, self.text, T11, t.text_2, Align::Center);
        ui.node(Id::NONE, self.text, l, Role::Text, self.text, |_| {});
        if !self.hint.is_empty() {
            let l = c.cut_t(16.0);
            ui.draw.text_in(l, self.hint, T11, t.text_3, Align::Center);
        }
        if !self.cmds.is_empty() {
            c.cut_t(12.0);
            let row = c.cut_t(22.0);
            let (mut x, mut y) = ((row.cx() - total * 0.5).round(), row.y);
            for (id, w) in self.cmds.iter().zip(w) {
                let at = if below { rect((row.cx() - w * 0.5).round(), y, w, 22.0) } else { rect(x, y, w, 22.0) };
                Button::cmd(id).at(at).show(ui);
                if below { y += 28.0 } else { x += w + 8.0 }
            }
        }
    }
}
/// Condition banner across a panel (C-16). Returns the index of the pressed action, or `actions.len()` for dismiss.
pub struct Banner<'a> {
    pub kind: crate::core::ToastKind,
    pub text: &'a str,
    pub actions: &'a [&'a str],
    pub dismiss: bool,
}
impl Banner<'_> {
    pub fn show(&self, ui: &mut Ui, r: Rect) -> Option<usize> {
        let t = ui.theme;
        let c = self.kind.color(t);
        // the colour says that something has happened, then the strip is part of the panel
        const NEW: f64 = 2.0;
        let (now, pass) = (ui.time(), ui.frame_no());
        let id = ui.id_of("banner");
        let (since, seen) = ui.state::<(f64, u64)>(id);
        if *seen == 0 || pass > *seen + 1 {
            *since = now;
        }
        *seen = pass;
        let age = now - *since;
        ui.draw.rect(r, t.bg_header);
        if age < NEW {
            ui.draw.rect(r, t.wash(c));
            ui.repaint_after((NEW - age) as f32 + 0.02);
        }
        let mut b = r.inset2(10.0, 0.0);
        let i = b.cut_l(14.0);
        ui.draw.icon(i, self.kind.icon(), 14.0, c);
        b.cut_l(6.0);
        let mut out = None;
        ui.push_scope("banner");
        if self.dismiss {
            let x = b.cut_r(18.0).centered(18.0, 18.0);
            if ui.mini_button(x, "close", crate::i18n::tr("ui.dismiss").text, 12.0).clicked {
                out = Some(self.actions.len());
            }
            b.cut_r(4.0);
        }
        for (n, a) in self.actions.iter().enumerate().rev() {
            let w = (ui.draw.text.width(a, T11.weight(500)) + 16.0).ceil();
            let br = b.cut_r(w).centered(w, 18.0);
            if Button::new(*a).ghost().small().at(br).show(ui).clicked {
                out = Some(n);
            }
            b.cut_r(4.0);
        }
        ui.pop_scope();
        let n = self.text.find(|c: char| !c.is_ascii_digit()).unwrap_or(0);
        if n > 0 {
            let d = ui.draw.text_in(b, &self.text[..n], T11.weight(600), c, Align::Left);
            b.cut_l(d.w);
        }
        ui.draw.text_elided(b, &self.text[n..], T11, t.text_1, Align::Left, Elide::End);
        ui.node(Id::NONE, "banner", r, Role::Badge, self.text, |_| {});
        out
    }
}
