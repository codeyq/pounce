//! Panels, splitters and dock layout (C-19, C-20, 4.4).
use super::*;
use crate::color::Color;
use crate::core::layout::RectExt;
use crate::core::{Cursor, MouseButton, Sense, grammar};
use crate::i18n::tr;
use crate::render::Align;
use crate::theme::*;
use pn_base::{Rect, rect, vec2};

type Tools<'a> = Box<dyn FnOnce(&mut Ui) + 'a>;
/// Room at the right of a dock's bar, for the tools of the panel that is the dock's tab.
#[derive(Default)]
struct DockBar(Option<Rect>);
impl Ui {
    /// The next panel is a tab of a dock: its tools go into this part of the dock's bar, and it has no header of its own (C-04).
    /// `None` after the panel.
    pub fn dock_bar(&mut self, r: Option<Rect>) {
        self.state::<DockBar>(Id::new("dock.bar")).0 = r;
    }
    /// Room for the tools of the panel that comes next, if it is a tab of a dock.
    pub fn dock_room(&mut self) -> Option<f32> {
        self.state::<DockBar>(Id::new("dock.bar")).0.map(|r| r.w)
    }
}
/// Panel with header, title or tabs, and controls (C-20). The slit in the header marks the panel that shows the subject; there is no
/// panel focus.
pub struct Panel<'a> {
    key: &'a str,
    cap: Caption<'a>,
    tabs: Option<(&'a [Choice<'a>], &'a mut usize)>,
    tools: Option<Tools<'a>>,
    progress: Option<f32>,
    fill: Option<Color>,
    pad: bool,
}
/// What happened in a panel besides its contents.
#[derive(Copy, Clone, Debug)]
pub struct PanelOut<R> {
    pub inner: R,
    pub header: Rect,
    pub body: Rect,
    /// Header strip: right press opens the panel menu, dragging the title moves the panel to another dock.
    pub header_resp: Response,
    /// Click on the empty body: clears the selection (G-17).
    /// Something inside is the subject (the slit is shown).
    pub shows_subject: bool,
}
impl<'a> Panel<'a> {
    pub fn new(key: &'a str, cap: impl Into<Caption<'a>>) -> Self {
        Panel { key, cap: cap.into(), tabs: None, tools: None, progress: None, fill: None, pad: false }
    }
    /// Tabs instead of the title.
    pub fn tabs(mut self, items: &'a [Choice<'a>], index: &'a mut usize) -> Self {
        self.tabs = Some((items, index));
        self
    }
    /// Header tools, laid out from the right edge.
    pub fn tools(mut self, f: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.tools = Some(Box::new(f));
        self
    }
    /// Progress line at the bottom of the header.
    pub fn progress(mut self, p: Option<f32>) -> Self {
        self.progress = p;
        self
    }
    pub fn background(mut self, c: Color) -> Self {
        self.fill = Some(c);
        self
    }
    /// Standard content padding (10, 8).
    pub fn pad(mut self) -> Self {
        self.pad = true;
        self
    }
    pub fn show<R>(self, ui: &mut Ui, r: Rect, f: impl FnOnce(&mut Ui) -> R) -> PanelOut<R> {
        let t = ui.theme;
        let r = ui.draw.snap_rect(r);
        let id = ui.make_id(self.key);
        ui.push_scope(self.key);
        let bar = ui.state::<DockBar>(Id::new("dock.bar")).0.take();
        let fill = self.fill.unwrap_or(t.bg_panel);
        ui.draw.rect(r, fill);
        ui.draw.push_clip(bar.map_or(r, |b| Rect::from_points(vec2(r.x.min(b.x), r.y.min(b.y)), vec2(r.r().max(b.r()), r.b().max(b.b())))));
        let mut body = r;
        let header = bar.unwrap_or_else(|| body.cut_t(dim::HEADER));
        let out = ui.panel_scope(id, |ui| {
            let marked = ui.panel_marked();
            // a press beside everything stays here and does nothing (G-17)
            ui.interact(r, id, Sense::CLICK);
            let hair = ui.draw.hair();
            if bar.is_none() {
                ui.draw.rect(header, t.bg_header);
                ui.draw.rect(rect(header.x, header.b() - hair, header.w, hair), t.bg_app);
            }
            let hid = ui.id_of("header");
            let ho = ui.interact(header, hid, Sense::CLICK | Sense::DRAG);
            let mut row = header;
            if let Some(tools) = self.tools {
                let mut tr = header;
                tr.w -= 6.0;
                ui.push_scope("tools");
                let gid = ui.id_of("group");
                let left = ui.focus_group(gid, |ui| ui.on_surface(t.bg_header, |ui| ui.row_right_measure(tr, 2.0, tools)));
                ui.pop_scope();
                row.w = (left - row.x - 4.0).max(0.0);
            }
            match self.tabs {
                Some((items, index)) if bar.is_some() => {
                    let w = items.iter().map(|c| ui.draw.text.width(c.text, T11)).fold(40f32, f32::max) + 34.0 + 20.0;
                    let mut d = row;
                    let d = d.cut_r(w.min(d.w)).mid_strip(dim::CTL);
                    Dropdown::new(Caption::keyed("tabs", self.cap.text), items).bare().at(d).show(ui, index);
                }
                None if bar.is_some() => {}
                Some((items, index)) => {
                    ui.on_surface(t.bg_header, |ui| Tabs::new(Caption::keyed("tabs", self.cap.text), items).show(ui, row, index));
                }
                None => {
                    if marked {
                        ui.draw.slit(vec2(header.x + 7.0, header.cy()), 2.5, 12.0, t.accent, None);
                    }
                    let tr = rect(header.x + 14.0, header.y, (row.r() - header.x - 14.0).max(0.0), header.h);
                    ui.draw.text_in(tr, self.cap.text, T11.weight(600), if marked { t.text_1 } else { t.text_2 }, Align::Left);
                }
            }
            if let Some(p) = self.progress {
                ui.header_progress(header, p);
            }

            let area = if self.pad { body.inset2(dim::PAD, dim::PAD_V) } else { body };
            ui.draw.push_clip(body);
            let (inner, _) = ui.on_surface(fill, |ui| ui.column(area, f));
            ui.draw.pop_clip();
            ui.node(id, "", r, Role::Panel, self.cap.text, |n| {
                n.flag(Flags::SELECTED, marked);
            });
            PanelOut { inner, header, body, header_resp: ho, shows_subject: marked }
        });
        ui.draw.pop_clip();
        ui.pop_scope();
        out
    }
}
impl Ui {
    /// Row from the right; returns the left edge of what was used.
    pub(crate) fn row_right_measure(&mut self, r: Rect, gap: f32, f: impl FnOnce(&mut Ui)) -> f32 {
        self.row_right_in(r, |ui| {
            ui.gap(gap);
            f(ui);
            ui.avail().r()
        })
    }
    /// Collapsed panel: 28 pt rail with the panel's icon. True when pressed.
    pub fn rail(&mut self, r: Rect, icon: &str, name: &str) -> bool {
        let t = self.theme;
        self.draw.rect(r, t.bg_header);
        let b = if r.h >= r.w {
            rect(r.x + (r.w - 22.0) * 0.5, r.y + 6.0, 22.0, 22.0)
        } else {
            rect(r.x + 6.0, r.y + (r.h - 22.0) * 0.5, 22.0, 22.0)
        };
        IconButton::new(icon, Caption::keyed(icon, name)).at(b).show(self).clicked
    }
}

// ------------------------------------------------------------------ splits
#[derive(Copy, Clone, Debug, PartialEq)]
enum Size {
    Fixed(f32),
    Frac(f32),
    Flex,
}
/// One pane of a split.
#[derive(Copy, Clone, Debug)]
pub struct Pane<'a> {
    size: Size,
    min: f32,
    max: f32,
    rail: Option<(&'a str, &'a str)>,
    locked: bool,
}
impl<'a> Pane<'a> {
    /// Size in points; the user's size is remembered.
    pub const fn fixed(w: f32, min: f32, max: f32) -> Pane<'a> {
        Pane { size: Size::Fixed(w), min, max, rail: None, locked: false }
    }
    /// Fraction of the split.
    pub const fn frac(f: f32, min: f32, max: f32) -> Pane<'a> {
        Pane { size: Size::Frac(f), min, max, rail: None, locked: false }
    }
    /// Takes the difference. Exactly one per split.
    pub const fn flex(min: f32) -> Pane<'a> {
        Pane { size: Size::Flex, min, max: f32::MAX, rail: None, locked: false }
    }
    /// Not resizable (bars).
    pub const fn locked(w: f32) -> Pane<'a> {
        Pane { size: Size::Fixed(w), min: w, max: w, rail: None, locked: true }
    }
    /// Can collapse to a rail with this icon and name.
    pub const fn rail(self, icon: &'a str, name: &'a str) -> Pane<'a> {
        Pane { rail: Some((icon, name)), ..self }
    }
}
/// Horizontal or vertical split with remembered sizes (4.4). Panes are separated by the 1 pt gutter.
pub struct Split<'a> {
    key: &'a str,
    horizontal: bool,
    panes: Vec<Pane<'a>>,
}
const RAIL: f32 = 28.0;
impl<'a> Split<'a> {
    /// Panes side by side.
    pub fn x(key: &'a str) -> Self {
        Split { key, horizontal: true, panes: vec![] }
    }
    /// Panes stacked.
    pub fn y(key: &'a str) -> Self {
        Split { key, horizontal: false, panes: vec![] }
    }
    pub fn pane(mut self, p: Pane<'a>) -> Self {
        self.panes.push(p);
        self
    }
    fn pkey(ui: &Ui, key: &str, i: usize) -> String {
        let w = ui.size().x;
        let class = if w < 1440.0 {
            'S'
        } else if w < 2200.0 {
            'M'
        } else {
            'L'
        };
        format!("split/{key}/{class}/{i}")
    }
    fn ckey(key: &str, i: usize) -> String {
        format!("split/{key}/collapsed/{i}")
    }
    pub fn is_collapsed(ui: &Ui, key: &str, i: usize) -> bool {
        ui.persist.bool(&Self::ckey(key, i)).unwrap_or(false)
    }
    pub fn set_collapsed(ui: &mut Ui, key: &str, i: usize, on: bool) {
        ui.persist.set_bool(&Self::ckey(key, i), on);
        ui.relayout();
    }
    /// Forget the user's sizes (layout reset).
    pub fn reset(ui: &mut Ui, key: &str) {
        ui.persist.remove_prefix(&format!("split/{key}/"));
        ui.relayout();
    }
    /// Rect of every pane; collapsed panes are empty and show their rail.
    pub fn show(self, ui: &mut Ui, r: Rect) -> Vec<Rect> {
        let r = ui.draw.snap_rect(r);
        let n = self.panes.len();
        let total = if self.horizontal { r.w } else { r.h };
        let gaps = dim::GUTTER * n.saturating_sub(1) as f32;
        let room = total - gaps;
        let collapsed: Vec<bool> = (0..n).map(|i| self.panes[i].rail.is_some() && Self::is_collapsed(ui, self.key, i)).collect();
        let formula = |p: &Pane| match p.size {
            Size::Fixed(w) => w,
            Size::Frac(f) => (room * f).round(),
            Size::Flex => 0.0,
        };
        let mut size: Vec<f32> = (0..n)
            .map(|i| {
                let p = &self.panes[i];
                if collapsed[i] {
                    return RAIL;
                }
                let stored = if p.locked { None } else { ui.persist.f32(&Self::pkey(ui, self.key, i)) };
                let v = match (p.size, stored) {
                    (Size::Frac(_), Some(f)) => (room * f).round(),
                    (_, Some(w)) => w,
                    _ => formula(p),
                };
                v.clamp(p.min, p.max.max(p.min)).round()
            })
            .collect();
        let flex = self.panes.iter().position(|p| p.size == Size::Flex);
        if let Some(f) = flex {
            let others: f32 = (0..n).filter(|i| *i != f).map(|i| size[i]).sum();
            let mut left = room - others;
            // Too small: shrink the others to their minimum, last first.
            for i in (0..n).rev().filter(|i| *i != f && !collapsed[*i]) {
                if left >= self.panes[f].min {
                    break;
                }
                let give = (size[i] - self.panes[i].min).max(0.0).min(self.panes[f].min - left);
                size[i] -= give;
                left += give;
            }
            size[f] = left.max(0.0);
        } else {
            let sum: f32 = size.iter().sum();
            if sum > 0.0 {
                let k = room / sum;
                let mut at = 0.0;
                for s in &mut size {
                    let e = ((at + *s) * k).round();
                    let b = (at * k).round();
                    at += *s;
                    *s = e - b;
                }
            }
        }
        let mut out = Vec::with_capacity(n);
        let mut at = if self.horizontal { r.x } else { r.y };
        for s in &size {
            out.push(if self.horizontal { rect(at, r.y, *s, r.h) } else { rect(r.x, at, r.w, *s) });
            at += s + dim::GUTTER;
        }
        ui.push_scope(self.key);
        let t = ui.theme;
        for i in 0..n.saturating_sub(1) {
            let g = if self.horizontal { rect(out[i].r(), r.y, dim::GUTTER, r.h) } else { rect(r.x, out[i].b(), r.w, dim::GUTTER) };
            ui.draw.rect(g, t.line_gap);
            // Which pane does this splitter size?
            let side = |k: usize| !matches!(self.panes[k].size, Size::Flex) && !self.panes[k].locked;
            let before = match flex {
                Some(f) => i < f,
                None => true,
            };
            let target = if before && side(i) {
                Some((i, 1.0))
            } else if !before && side(i + 1) {
                Some((i + 1, -1.0))
            } else if side(i) {
                Some((i, 1.0))
            } else if side(i + 1) {
                Some((i + 1, -1.0))
            } else {
                None
            };
            let Some((k, sign)) = target else { continue };
            let id = ui.make_id(("split", i));
            let hit = if self.horizontal { g.inset2(-3.0, 0.0) } else { g.inset2(0.0, -3.0) };
            let (cursor, horizontal) = (if self.horizontal { Cursor::ResizeH } else { Cursor::ResizeV }, self.horizontal);
            let o = ui.grip(hit, |ui| {
                let o = ui.interact(hit, id, Sense::CLICK | Sense::DRAG).cursor(ui, cursor);
                let show = o.held || o.hovered;
                let key = id.child("since");
                let now = ui.time();
                if !show {
                    ui.remove_state::<f64>(key);
                } else {
                    if ui.state_ref::<f64>(key).is_none() {
                        *ui.state::<f64>(key) = now;
                    }
                    let since = now - *ui.state::<f64>(key);
                    if o.held || since >= 0.08 {
                        let c = if o.held { t.accent } else { t.line_strong };
                        ui.draw.rect(g, c);
                        ui.draw.slit_dir(g.center(), 3.0, 24.0, !horizontal, c, None);
                    } else {
                        ui.repaint_after(0.081 - since as f32);
                    }
                }
                o
            });
            let start = id.child("start");
            if o.drag_started {
                *ui.state::<f32>(start) = size[k];
            }
            let pulled = ui.edge(id, g) * sign;
            // (Esc in the middle: as wide as before, and folded or not as before)
            let back = ui.kept_back(&o, &[&Self::pkey(ui, self.key, k), &Self::ckey(self.key, k)]);
            if o.dragging && o.button == MouseButton::Left && !back || pulled != 0.0 {
                let d = if self.horizontal { o.total.x } else { o.total.y };
                let p = &self.panes[k];
                let mut want = if pulled != 0.0 { size[k] + pulled } else { *ui.state::<f32>(start) + d * sign };
                let f = formula(p);
                if grammar::stepped(ui.input.mods) && pulled == 0.0 {
                    // Formula size, halves, thirds.
                    let targets = [f, room * 0.5, room / 3.0, room * 2.0 / 3.0, p.min, p.max.min(room)];
                    want = targets.into_iter().min_by(|a, b| (a - want).abs().total_cmp(&(b - want).abs())).unwrap_or(want).round();
                }
                let collapse = match pulled {
                    0.0 => p.rail.is_some() && want < p.min * 0.5,
                    // by keys: from the smallest size on, and back with one step
                    d => p.rail.is_some() && d < 0.0 && (collapsed[k] || size[k] <= p.min + 0.5),
                };
                if p.rail.is_some() && collapse != collapsed[k] {
                    Self::set_collapsed(ui, self.key, k, collapse);
                }
                if !collapse {
                    // The flexible pane keeps its minimum.
                    let most = flex.map_or(f32::MAX, |fl| size[k] + (size[fl] - self.panes[fl].min).max(0.0));
                    let v = want.clamp(p.min, p.max.min(most.max(p.min)));
                    let pk = Self::pkey(ui, self.key, k);
                    match p.size {
                        Size::Frac(_) => ui.persist.set_f32(&pk, v / room),
                        _ => ui.persist.set_f32(&pk, v),
                    }
                }
                ui.relayout();
            }
            // (a size is nothing to type: a double click puts it back, G-31)
            if ui.context_menu(&o, || Menu::new().item("reset", tr("ui.reset_size").text).icon("reset")).is_some() || o.double_clicked {
                let pk = Self::pkey(ui, self.key, k);
                ui.persist.remove(&pk);
                ui.relayout();
            }
            let name = if horizontal { tr("ui.splitter_h") } else { tr("ui.splitter_v") };
            let v = size[k];
            ui.node(id, ("split", i), g, Role::Splitter, name.text, |nd| {
                nd.value(format!("{v:.0}")).hit(hit);
                nd.min_hit = 7.0;
            });
        }
        for i in 0..n {
            if collapsed[i] {
                let (icon, name) = self.panes[i].rail.unwrap();
                ui.push_scope(("rail", i));
                let rr = out[i];
                if ui.rail(rr, icon, name) {
                    Self::set_collapsed(ui, self.key, i, false);
                }
                ui.pop_scope();
                out[i] = rect(rr.x, rr.y, 0.0, 0.0);
            }
        }
        ui.pop_scope();
        out
    }
}
