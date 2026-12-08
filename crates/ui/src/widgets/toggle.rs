//! Switches, checkboxes and radio buttons (C-05, C-06).
use super::*;
use crate::core::{Key, Mods, Sense};
use crate::render::{Align, BoxStyle};
use crate::theme::*;
use pn_base::{Rect, rect, vec2};

/// On/off switch (C-05): the whole row is clickable.
pub struct Toggle<'a> {
    cap: Caption<'a>,
    mixed: bool,
    bare: bool,
    a: Attr<'a>,
}
crate::attrs!(Toggle);
impl<'a> Toggle<'a> {
    pub fn new(cap: impl Into<Caption<'a>>) -> Self {
        Toggle { cap: cap.into(), mixed: false, bare: false, a: Attr::default() }
    }
    pub fn mixed(mut self, on: bool) -> Self {
        self.mixed = on;
        self
    }
    /// Without the visible label (it stays the name).
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }
    pub fn show(self, ui: &mut Ui, on: &mut bool) -> Response {
        let t = ui.theme;
        let tw = if self.bare { 0.0 } else { ui.draw.text.width(self.cap.text, T11).ceil() + 8.0 };
        let (r, id) = ui.begin_ctl(&self.a, self.cap.key, 26.0 + tw, dim::CTL);
        let mut o = ui.interact(r, id, Sense::BUTTON);
        if o.clicked {
            *on = self.mixed || !*on;
            o.edit();
        }
        let tr = rect(r.x, (r.cy() - 7.0).round(), 26.0, 14.0);
        let h1 = ui.draw.hair();
        let (lit, hot) = (*on && !self.mixed, o.hovered);
        if o.unavailable {
            let off = ui.surface().off;
            ui.draw.rrect(tr, 7.0, off);
        } else if lit || self.mixed {
            ui.draw.rrect(tr, 7.0, if o.held && hot { t.bg_pressed } else { t.bg_on });
        } else {
            ui.draw.boxed(tr, &BoxStyle::new(if o.held && hot { t.bg_pressed } else { t.bg_well }).radius(7.0).border(h1, t.line_strong));
        }
        let kx = if self.mixed {
            tr.cx()
        } else if lit {
            tr.r() - 7.0
        } else {
            tr.x + 7.0
        };
        let kc = if o.unavailable {
            t.text_4
        } else if self.mixed {
            t.text_2
        } else if lit {
            if hot { t.accent_hi } else { t.accent }
        } else if hot {
            t.text_1
        } else {
            t.text_3
        };
        ui.draw.circle(vec2(kx, tr.cy()), 5.0, kc);
        if !self.bare {
            ui.draw.text_in(
                rect(tr.r() + 8.0, r.y, r.r() - tr.r() - 8.0, r.h),
                self.cap.text,
                T11,
                if o.unavailable { t.text_4 } else { t.text_1 },
                Align::Left,
            );
        }
        let mixed = self.mixed;
        ui.end_ctl(&self.a, &o, self.cap.key, self.cap.text, Role::Switch, false, |n| {
            n.flag(Flags::CHECKED, lit).flag(Flags::MIXED, mixed);
        });
        o
    }
}
/// Checkbox (C-06).
pub struct Checkbox<'a> {
    cap: Caption<'a>,
    mixed: bool,
    wide: Option<f32>,
    a: Attr<'a>,
}
crate::attrs!(Checkbox);
impl<'a> Checkbox<'a> {
    pub fn new(cap: impl Into<Caption<'a>>) -> Self {
        Checkbox { cap: cap.into(), mixed: false, wide: None, a: Attr::default() }
    }
    /// No wider than this: its words go over as many lines as they need.
    pub fn wrap(mut self, width: f32) -> Self {
        self.wide = Some(width);
        self
    }
    /// How high it is then.
    pub fn height(ui: &mut Ui, text: &str, width: f32) -> f32 {
        (ui.draw.text.wrap(text, T11, width - 20.0).height + 6.0).max(dim::CTL)
    }
    pub fn mixed(mut self, on: bool) -> Self {
        self.mixed = on;
        self
    }
    pub fn show(self, ui: &mut Ui, on: &mut bool) -> Response {
        let t = ui.theme;
        let tw = self.wide.map_or_else(|| ui.draw.text.width(self.cap.text, T11).ceil(), |w| w - 20.0);
        let h = self.wide.map_or(dim::CTL, |w| Checkbox::height(ui, self.cap.text, w));
        let (r, id) = ui.begin_ctl(&self.a, self.cap.key, 20.0 + tw, h);
        let mut o = ui.interact(r, id, Sense::BUTTON);
        if o.clicked {
            *on = self.mixed || !*on;
            o.edit();
        }
        // (beside its first line)
        let b = rect(r.x, (if h > dim::CTL { r.y + dim::CTL / 2.0 } else { r.cy() } - 7.0).round(), 14.0, 14.0);
        let lit = *on && !self.mixed;
        mark_box(ui, b, R2, &o, lit || self.mixed);
        let ink = if o.unavailable {
            t.text_4
        } else if o.hovered {
            t.accent_hi
        } else {
            t.accent
        };
        if lit {
            ui.draw.icon(b, "check", 10.0, ink);
        } else if self.mixed {
            ui.draw.rect(rect(b.x + 3.0, b.y + 6.0, 8.0, 2.0), if o.unavailable { t.text_4 } else { t.text_1 });
        }
        let (at, words) = (rect(b.r() + 6.0, r.y, r.r() - b.r() - 6.0, r.h), if o.unavailable { t.text_4 } else { t.text_1 });
        if h > dim::CTL {
            ui.draw.text_wrapped(rect(at.x, at.y + 3.0, at.w, at.h - 6.0), self.cap.text, T11, words, Align::Left, usize::MAX);
        } else {
            ui.draw.text_in(at, self.cap.text, T11, words, Align::Left);
        }
        let mixed = self.mixed;
        ui.end_ctl(&self.a, &o, self.cap.key, self.cap.text, Role::Checkbox, false, |n| {
            n.flag(Flags::CHECKED, lit).flag(Flags::MIXED, mixed);
        });
        o
    }
}
fn mark_box(ui: &mut Ui, b: Rect, radius: f32, o: &Response, on: bool) {
    let t = ui.theme;
    let h1 = ui.draw.hair();
    if o.unavailable {
        let off = ui.surface().off;
        ui.draw.rrect(b, radius, off);
    } else if on {
        ui.draw.rrect(b, radius, if o.held && o.hovered { t.bg_pressed } else { t.bg_on });
    } else {
        ui.draw.boxed(
            b,
            &BoxStyle::new(if o.held && o.hovered { t.bg_pressed } else { t.bg_well })
                .radius(radius)
                .border(h1, if o.hovered { t.text_2 } else { t.line_strong }),
        );
    }
}
/// Radio group, one row per choice (C-06).
pub struct Radio<'a> {
    cap: Caption<'a>,
    items: &'a [Choice<'a>],
    a: Attr<'a>,
}
crate::attrs!(Radio);
impl<'a> Radio<'a> {
    pub fn new(cap: impl Into<Caption<'a>>, items: &'a [Choice<'a>]) -> Self {
        Radio { cap: cap.into(), items, a: Attr { place: Place::Fill, ..Default::default() } }
    }
    pub fn show(self, ui: &mut Ui, index: &mut usize) -> Response {
        let t = ui.theme;
        let (r, id) = ui.begin_ctl(&self.a, self.cap.key, 200.0, dim::CTL * self.items.len() as f32);
        let mut o = ui.interact(r, id, Sense::HOVER | Sense::CONTROL);
        ui.push_scope(self.a.key.unwrap_or(self.cap.key));
        for (i, c) in self.items.iter().enumerate() {
            let w = ui.draw.text.width(c.text, T11).ceil() + 20.0;
            let s = rect(r.x, r.y + i as f32 * dim::CTL, w.min(r.w), dim::CTL);
            let sid = ui.make_id(c.key);
            if let Some(why) = c.reason {
                ui.push_reason(why);
            }
            let so = ui.interact(s, sid, Sense::CLICK);
            if so.clicked && *index != i {
                *index = i;
                o.edit();
            }
            let on = *index == i;
            let b = rect(s.x, (s.cy() - 7.0).round(), 14.0, 14.0);
            mark_box(ui, b, 7.0, &so, on);
            if on {
                ui.draw.circle(
                    b.center(),
                    3.0,
                    if so.unavailable {
                        t.text_4
                    } else if so.hovered {
                        t.accent_hi
                    } else {
                        t.accent
                    },
                );
            }
            ui.draw.text_in(
                rect(b.r() + 6.0, s.y, s.w - 20.0, s.h),
                c.text,
                T11,
                if so.unavailable { t.text_4 } else { t.text_1 },
                Align::Left,
            );
            if let Some(why) = c.reason {
                ui.tooltip(&so, c.text, None, Some(why));
            }
            ui.node(sid, c.key, s, Role::Radio, c.text, |n| {
                n.flag(Flags::CHECKED, on);
            });
            if c.reason.is_some() {
                ui.pop_reason();
            }
        }
        ui.pop_scope();
        if o.focused {
            let step = if ui.input.take(Mods::NONE, Key::Up) {
                -1
            } else if ui.input.take(Mods::NONE, Key::Down) {
                1
            } else {
                0
            };
            let m = *index as i32 + step;
            if step != 0 && m >= 0 && (m as usize) < self.items.len() {
                *index = m as usize;
                o.edit();
            }
        }
        ui.end_ctl(&self.a, &o, self.cap.key, self.cap.text, Role::Group, false, |_| {});
        o
    }
}
