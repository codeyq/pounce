//! Segmented controls and tab bars (C-03, C-04).
use super::*;
use crate::core::{Key, Mods, Sense};
use crate::render::Align;
use crate::theme::*;
use pn_base::{Rect, rect, vec2};

/// Segmented control (C-03).
pub struct Segmented<'a> {
    cap: Caption<'a>,
    items: &'a [Choice<'a>],
    mixed: bool,
    a: Attr<'a>,
}
crate::attrs!(Segmented);
impl<'a> Segmented<'a> {
    pub fn new(cap: impl Into<Caption<'a>>, items: &'a [Choice<'a>]) -> Self {
        Segmented { cap: cap.into(), items, mixed: false, a: Attr::default() }
    }
    pub fn mixed(mut self, on: bool) -> Self {
        self.mixed = on;
        self
    }
    /// Natural width.
    pub fn width(ui: &mut Ui, items: &[Choice]) -> f32 {
        let w: Vec<f32> = items.iter().map(|c| Self::seg_w(ui, c)).collect();
        let max = w.iter().fold(28f32, |a, b| a.max(*b));
        let sum: f32 = w.iter().sum();
        (max * items.len() as f32).min(sum + 24.0 * items.len() as f32).max(sum) + 2.0
    }
    fn seg_w(ui: &mut Ui, c: &Choice) -> f32 {
        if c.icon.is_empty() || !c.text.is_empty() && c.icon.is_empty() {
            (ui.draw.text.width(c.text, T11.weight(500)) + 16.0).ceil().max(28.0)
        } else {
            28.0
        }
    }
    pub fn show(self, ui: &mut Ui, index: &mut usize) -> Response {
        let t = ui.theme;
        let n = self.items.len().max(1);
        let nat = Self::width(ui, self.items);
        let (r, id) = ui.begin_ctl(&self.a, self.cap.key, nat, dim::CTL);
        let mut o = ui.interact(r, id, Sense::HOVER | Sense::CONTROL);
        let dis = o.unavailable;
        ui.draw.rrect(r, R3, if dis { ui.surface().off } else { ui.surface().well });
        if !dis {
            ui.rest_outline(r, R3);
        }
        let inner = r.inset(1.0);
        let need: Vec<f32> = self.items.iter().map(|c| Self::seg_w(ui, c)).collect();
        let eq = inner.w / n as f32;
        let widths: Vec<f32> = if need.iter().all(|w| *w <= eq) {
            vec![eq; n]
        } else {
            let s: f32 = need.iter().sum();
            need.iter().map(|w| w / s * inner.w).collect()
        };
        ui.push_scope(self.a.key.unwrap_or(self.cap.key));
        let mut x = inner.x;
        for (i, c) in self.items.iter().enumerate() {
            let s = ui.draw.snap_rect(rect(x, inner.y, widths[i], inner.h));
            x += widths[i];
            let sid = ui.make_id(c.key);
            if let Some(why) = c.reason {
                ui.push_reason(why);
            }
            let so = ui.interact(s, sid, Sense::CLICK);
            let on = *index == i && !self.mixed;
            let hv = if so.unavailable { 0.0 } else { ui.hover(sid, so.hovered) };
            if on && dis {
                // what is chosen can be read although it cannot be changed
                ui.draw.rrect(s, R2, t.bg_sel_dim);
            } else if on {
                ui.draw.rrect(s, R2, if so.held && so.hovered { t.bg_pressed } else { t.bg_on });
            } else if so.held && so.hovered {
                ui.draw.rrect(s, R2, t.bg_pressed);
            }
            if i > 0 && !on && (*index != i - 1 || self.mixed) {
                let c = ui.surface().line;
                let x = ui.draw.snap(s.x - 0.5);
                ui.draw.rect(rect(x, s.cy() - 6.0, 1.0, 12.0), c);
            }
            let ink = if so.unavailable {
                if on { t.text_3 } else { t.text_4 }
            } else if on || hv > 0.5 {
                t.text_1
            } else {
                t.text_3
            };
            if !c.icon.is_empty() {
                ui.draw.icon(s, c.icon, 14.0, if on && !dis { if hv > 0.5 { t.accent_hi } else { t.accent } } else { ink });
                ui.tooltip(&so, c.text, None, c.reason);
            } else {
                ui.draw.text_in(s.inset2(4.0, 0.0), c.text, T11.weight(500), ink, Align::Center);
                if let Some(why) = c.reason {
                    ui.tooltip(&so, c.text, None, Some(why));
                }
            }
            if so.clicked && (*index != i || self.mixed) {
                *index = i;
                o.edit();
            }
            ui.node(sid, c.key, s, Role::Radio, c.text, |nd| {
                nd.flag(Flags::CHECKED, on);
            });
            if c.reason.is_some() {
                ui.pop_reason();
            }
        }
        ui.pop_scope();
        if self.mixed {
            ui.draw.rect(rect(r.x + 4.0, r.b() - 3.0, r.w - 8.0, 2.0), t.text_3);
        }
        if o.focused {
            let step = if ui.input.take(Mods::NONE, Key::Left) || ui.input.take(Mods::NONE, Key::Up) {
                -1
            } else if ui.input.take(Mods::NONE, Key::Right) || ui.input.take(Mods::NONE, Key::Down) {
                1
            } else {
                0
            };
            let m = *index as i32 + step;
            if step != 0 && m >= 0 && m < n as i32 && self.items[m as usize].reason.is_none() {
                *index = m as usize;
                o.edit();
            }
        }
        let val = self.items.get(*index).map_or("", |c| c.text).to_string();
        let mixed = self.mixed;
        ui.end_ctl(&self.a, &o, self.cap.key, self.cap.text, Role::Group, false, |nd| {
            nd.value(if mixed { "—".into() } else { val }).flag(Flags::MIXED, mixed);
        });
        o
    }
}

/// Result of a tab bar.
#[derive(Copy, Clone, Debug)]
pub struct TabsOut {
    pub changed: bool,
    pub closed: Option<usize>,
    /// Tab moved by dragging: (from, to).
    pub moved: Option<(usize, usize)>,
    /// Right press on a tab.
    pub context: Option<usize>,
    /// Width used.
    pub width: f32,
}
/// Tab bar (C-04). Draws into the left part of `rect`; with little room the labels move closer, then the last tabs stand in a menu, then it
/// switches to icons.
pub struct Tabs<'a> {
    cap: Caption<'a>,
    items: &'a [Choice<'a>],
    closable: bool,
    movable: bool,
    changed: u32,
}
impl<'a> Tabs<'a> {
    pub fn new(cap: impl Into<Caption<'a>>, items: &'a [Choice<'a>]) -> Self {
        Tabs { cap: cap.into(), items, closable: false, movable: false, changed: 0 }
    }
    pub fn closable(mut self) -> Self {
        self.closable = true;
        self
    }
    pub fn movable(mut self) -> Self {
        self.movable = true;
        self
    }
    /// Something behind these was changed (bit i: tab i): a dot beside their names.
    pub fn modified(mut self, tabs: u32) -> Self {
        self.changed = tabs;
        self
    }
    /// `r` is the whole header strip; tabs may use its width.
    pub fn show(self, ui: &mut Ui, r: Rect, index: &mut usize) -> TabsOut {
        let t = ui.theme;
        let mut out = TabsOut { changed: false, closed: None, moved: None, context: None, width: 0.0 };
        let f = T11.weight(500);
        let extra = if self.closable { 16.0 } else { 0.0 };
        // (a tab whose name in the other language is known is as wide as the wider of both: the same ones stand behind "…")
        let mut w: Vec<f32> = self.items.iter().map(|c| (ui.draw.text.width(c.text, f).max(ui.draw.text.width(c.sub, f)) + 24.0 + extra).ceil().max(44.0)).collect();
        // words closer together before they give way to icons
        let mut slit = 9.0;
        if w.iter().sum::<f32>() > r.w {
            let close: Vec<f32> = w.iter().map(|x| x - 8.0).collect();
            if close.iter().sum::<f32>() <= r.w {
                (w, slit) = (close, 5.0);
            }
        }
        // then the last ones stand behind "…", but never the one that is shown; icons when too few words are left
        const MORE: f32 = 28.0;
        let mut vis: Vec<usize> = (0..w.len()).collect();
        // (none is cut or out of sight, whatever the language: what has no icons goes behind "…" down to the one that is shown, and icons go there as well)
        let wide = w.iter().sum::<f32>() > r.w;
        let (iconic, fixed) = (self.items.iter().all(|c| !c.icon.is_empty()), self.closable || self.movable);
        let mut icons = wide && iconic;
        let shown = *index;
        let fold = |vis: &mut Vec<usize>, w: &[f32], least: usize| {
            while vis.len() > least && vis.iter().map(|i| w[*i]).sum::<f32>() > r.w - MORE {
                let k = vis.iter().rposition(|i| *i != shown).unwrap_or(vis.len() - 1);
                vis.remove(k);
            }
        };
        if wide && !fixed {
            let close: Vec<f32> = w.iter().map(|x| x - 8.0).collect();
            fold(&mut vis, &close, if iconic { 2 } else { 1 });
            if vis.len() > 2 || !iconic {
                (w, slit, icons) = (close, 5.0, false);
            }
        }
        if icons {
            vis = (0..w.len()).collect();
            w = vec![36.0; self.items.len()];
            if !fixed && w.iter().sum::<f32>() > r.w {
                fold(&mut vis, &w, 1)
            }
        }
        let hair = ui.draw.hair();
        ui.push_scope(self.cap.key);
        let mut x = r.x;
        let focused = ui.panel_marked();
        // one stop, the arrows go from tab to tab
        let gid = ui.id_of("group");
        ui.group_begin(gid);
        for (i, c) in self.items.iter().enumerate().filter(|x| vis.contains(&x.0)) {
            let s = rect(x, r.y, w[i], r.h);
            x += w[i];
            let id = ui.make_id(c.key);
            if let Some(why) = c.reason {
                ui.push_reason(why);
            }
            let mut o = ui.interact(s, id, if self.movable { Sense::BUTTON | Sense::DRAG } else { Sense::BUTTON });
            let on = *index == i;
            if on {
                ui.draw.rect(rect(s.x, s.y, s.w, s.h), t.bg_panel);
                ui.draw.slit(vec2(s.x + slit, s.cy()), 2.5, 12.0, if focused { t.accent } else { t.text_3 }, None);
            } else {
                ui.draw.rect(rect(s.x, s.b() - hair, s.w, hair), t.bg_app);
            }
            let ink = if o.unavailable {
                t.text_4
            } else if on || o.hovered {
                t.text_1
            } else {
                t.text_3
            };
            if icons {
                ui.draw.icon(rect(s.x + 6.0, s.y, s.w - 6.0, s.h), c.icon, 16.0, ink);
                ui.tooltip(&o, c.text, None, c.reason);
            } else {
                ui.draw.text_in(rect(s.x + slit + 5.0, s.y, s.w - slit - 5.0 - extra, s.h), c.text, f, ink, Align::Left);
                if let Some(why) = c.reason {
                    ui.tooltip(&o, c.text, None, Some(why));
                }
            }
            let changed = i < 32 && self.changed & 1 << i != 0;
            if changed {
                ui.draw.circle(vec2(s.r() - if slit < 9.0 { 3.5 } else { 5.0 }, s.cy()), 1.5, t.text_2)
            }
            if self.closable && !icons && (ui.over(s) || on) {
                let b = rect(s.r() - 20.0, s.cy() - 7.0, 14.0, 14.0);
                let bid = id.child("close");
                let bo = ui.interact(b.inset(-2.0), bid, Sense::PART);
                ui.draw.icon(b, "close", 12.0, if bo.hovered { t.text_1 } else { t.text_3 });
                let name = crate::i18n::tr("ui.close_tab");
                ui.node(bid, (c.key, "close"), b, Role::Button, name.text, |n| {
                    n.min_hit = 18.0;
                    n.hit = b.inset(-2.0);
                });
                if bo.clicked {
                    out.closed = Some(i);
                }
                o.middle_clicked |= bo.middle_clicked;
            }
            if o.pressed && !on {
                *index = i;
                out.changed = true;
            }
            if o.clicked && !on {
                *index = i;
                out.changed = true;
            }
            if o.middle_clicked && self.closable {
                out.closed = Some(i);
            }
            if o.right_clicked {
                out.context = Some(i);
            }
            if self.movable && o.dragging {
                let mx = ui.input.mouse.x;
                let mut lo = r.x;
                for (j, wj) in w.iter().enumerate() {
                    if mx >= lo && mx < lo + wj && j != i {
                        // Swap only once the pointer is past the middle of what would move.
                        let past = if j > i { mx > lo + wj - w[i].min(*wj) } else { mx < lo + w[i].min(*wj) };
                        if past {
                            out.moved = Some((i, j));
                        }
                    }
                    lo += wj;
                }
            }
            ui.node(id, c.key, s, Role::Tab, c.text, |n| {
                n.flag(Flags::SELECTED, on);
                if changed {
                    n.value("modified");
                }
            });
            if (o.focused || ui.forced & 4 != 0) && ui.focus_ring(id) {
                ui.ring(s.inset(3.0), R3);
            }
            if c.reason.is_some() {
                ui.pop_reason();
            }
        }
        if vis.len() < self.items.len() {
            let s = rect(x, r.y, MORE, r.h);
            x += MORE;
            let id = ui.make_id("more");
            let o = ui.interact(s, id, Sense::PART);
            ui.draw.rect(rect(s.x, s.b() - hair, s.w, hair), t.bg_app);
            ui.draw.icon(s, "more", 14.0, if o.hovered { t.text_1 } else { t.text_3 });
            let rest: Vec<usize> = (0..self.items.len()).filter(|i| !vis.contains(i)).collect();
            let names = rest.iter().map(|i| self.items[*i].text).collect::<Vec<_>>().join(", ");
            ui.tooltip(&o, &names, None, None);
            ui.node(id, "more", s, Role::Button, &names, |_| {});
            let items = self.items;
            let picked = ui.menu_button(&o, || rest.iter().fold(Menu::new(), |m, i| m.item(items[*i].key, items[*i].text).icon(items[*i].icon)));
            if let Some(k) = picked.and_then(|k| items.iter().position(|c| c.key == k)) {
                *index = k;
                out.changed = true;
            }
        }
        ui.group_end();
        ui.pop_scope();
        out.width = x - r.x;
        out
    }
}
