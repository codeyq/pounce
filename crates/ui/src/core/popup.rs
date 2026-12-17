//! Popups, tooltips and toasts.
use super::layout::RectExt;
use super::{Id, Key, Mods, MouseButton, Response, Role, Sense, Shortcut, Ui, Z_POPUP, Z_TIP, Z_TOAST};
use crate::color::Color;
use crate::i18n::tr;
use crate::render::{Align, BoxStyle, ImageOpts};
use crate::theme::*;
use pn_base::{Rect, rect, vec2};
use pn_gpu::Tex;

#[derive(Clone)]
pub(crate) struct PopupRec {
    pub id: Id,
    /// Which opening it is: what is typed in it is for what it was opened for.
    pub no: u64,
    /// Widget that opened it: pressing the owner does not close the popup first.
    pub owner: Id,
    /// Menus swallow the press that closes them and own the keyboard.
    pub menu: bool,
    pub seen: u64,
    /// The request of an agent that has opened it; 0: none.
    pub by: u32,
    /// A right press opened it.
    pub asked: bool,
}
#[derive(Default)]
struct PopState {
    size: Option<pn_base::Vec2>,
}
/// Preferred side of the anchor; flips when there is no room.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    Below,
    Above,
    Right,
    Left,
    /// Top left corner at the anchor's top left.
    Over,
}
/// Geometry and look of a popover.
#[derive(Copy, Clone, Debug)]
pub struct PopupOpts {
    pub anchor: Rect,
    pub side: Side,
    /// 0 = left/top edges aligned with the anchor, 0.5 = centered, 1 = right/bottom edges.
    pub align: f32,
    pub gap: f32,
    pub width: f32,
    /// None = as high as the content.
    pub height: Option<f32>,
    pub pad: f32,
    pub radius: f32,
    /// Opens without travel, because the pointer may be on its rows at once.
    pub still: bool,
}
impl PopupOpts {
    pub fn new(anchor: Rect, width: f32) -> Self {
        PopupOpts { anchor, side: Side::Below, align: 0.0, gap: 4.0, width, height: None, pad: 10.0, radius: R6, still: false }
    }
    pub fn still(mut self) -> Self {
        self.still = true;
        self
    }
    pub fn side(mut self, s: Side) -> Self {
        self.side = s;
        self
    }
    pub fn align(mut self, a: f32) -> Self {
        self.align = a;
        self
    }
    pub fn pad(mut self, p: f32) -> Self {
        self.pad = p;
        self
    }
    pub fn height(mut self, h: f32) -> Self {
        self.height = Some(h);
        self
    }
    pub fn gap(mut self, g: f32) -> Self {
        self.gap = g;
        self
    }
    /// Final rect for a content size inside the window.
    pub fn place(&self, w: f32, h: f32, screen: Rect) -> Rect {
        let s = screen.inset(4.0);
        let a = self.anchor;
        let cross_x = a.x + (a.w - w) * self.align;
        let cross_y = a.y + (a.h - h) * self.align;
        let below = rect(cross_x, a.b() + self.gap, w, h);
        let above = rect(cross_x, a.y - self.gap - h, w, h);
        let right = rect(a.r() + self.gap, cross_y, w, h);
        let left = rect(a.x - self.gap - w, cross_y, w, h);
        let fits_v = |r: &Rect| r.y >= s.y && r.b() <= s.b();
        let fits_h = |r: &Rect| r.x >= s.x && r.r() <= s.r();
        let pick = |a: Rect, b: Rect, ok: &dyn Fn(&Rect) -> bool| if ok(&a) || !ok(&b) { a } else { b };
        let r = match self.side {
            Side::Below => pick(below, above, &fits_v),
            Side::Above => pick(above, below, &fits_v),
            Side::Right => pick(right, left, &fits_h),
            Side::Left => pick(left, right, &fits_h),
            Side::Over => rect(a.x, a.y, w, h),
        };
        r.clamp_into(&s)
    }
}
impl Ui {
    pub fn popup_open(&self, id: Id) -> bool {
        self.m.popups.iter().any(|p| p.id == id)
    }
    /// Esc closed it in this pass: what it did is taken back.
    pub fn escaped(&self, id: Id) -> bool {
        self.m.escaped == id
    }
    pub fn any_popup(&self) -> bool {
        !self.m.popups.is_empty()
    }
    /// Open a popover owned by a widget (a second press on the owner is expected to close it again).
    pub fn open_popup(&mut self, id: Id, owner: Id) {
        self.open_popup_ex(id, owner, false)
    }
    pub fn open_popup_ex(&mut self, id: Id, owner: Id, menu: bool) {
        if self.popup_open(id) {
            return;
        }
        let parent = self.m.layers[self.cur_layer() as usize].popup;
        let keep = self.m.popups.iter().position(|p| p.id == parent).map_or(0, |i| i + 1);
        self.m.popups.truncate(keep);
        self.m.popup_no += 1;
        let no = self.m.popup_no;
        self.m.popups.push(PopupRec { id, no, owner, menu, seen: self.pass_no, by: self.m.doer.whose(self.frame_no()), asked: self.m.asked });
        self.m.opened_in = self.pass_no;
        self.m.tip.hide();
        self.remove_state::<PopState>(id);
        self.m.anims.remove(&id.child("pop").0);
        self.relayout = true;
    }
    pub fn toggle_popup(&mut self, id: Id, owner: Id) {
        if self.popup_open(id) { self.close_popup(id) } else { self.open_popup(id, owner) }
    }
    /// Close a popup and everything opened from it.
    /// A menu over the popover `of`, whatever is being drawn now.
    pub(crate) fn open_popup_over(&mut self, id: Id, of: Id) {
        let keep = self.m.popups.iter().position(|p| p.id == of).map_or(0, |i| i + 1);
        self.m.popups.truncate(keep);
        self.m.popup_no += 1;
        let no = self.m.popup_no;
        self.m.popups.push(PopupRec { id, no, owner: Id::NONE, menu: true, seen: self.pass_no, by: self.m.doer.whose(self.frame_no()), asked: self.m.asked });
        self.m.opened_in = self.pass_no;
        self.m.tip.hide();
        self.remove_state::<PopState>(id);
        self.m.anims.remove(&id.child("pop").0);
        self.relayout = true;
    }
    pub fn close_popup(&mut self, id: Id) {
        if let Some(i) = self.m.popups.iter().position(|p| p.id == id) {
            self.m.popups.truncate(i);
            self.relayout = true;
        }
    }
    /// Closes an open menu, and what was opened from it: what it was opened for is not looked at any more.
    pub fn close_menus(&mut self) {
        if let Some(i) = self.m.popups.iter().position(|p| p.menu) {
            self.m.popups.truncate(i);
            self.relayout = true;
        }
    }
    pub fn close_popups(&mut self) {
        if !self.m.popups.is_empty() {
            self.m.popups.clear();
            self.relayout = true;
        }
    }
    /// Popup the current layer belongs to.
    pub fn current_popup(&self) -> Id {
        self.m.layers[self.cur_layer() as usize].popup
    }
    /// The opening of the popover that the current layer belongs to; 0: it lies in none.
    pub(crate) fn opening(&self) -> u64 {
        let id = self.current_popup();
        self.m.popups.iter().find(|p| !id.is_none() && p.id == id).map_or(0, |p| p.no)
    }
    pub(crate) fn begin_popups(&mut self) {
        self.m.escaped = std::mem::replace(&mut self.m.escaped_next, Id::NONE);
        self.m.esc_field = Id::NONE;
        if self.m.popups.is_empty() {
            return;
        }
        if self.input.pressed.is_some() && self.m.active.is_none() {
            let under = self.m.layers_prev.get(self.m.hot_layer as usize).map_or(Id::NONE, |l| l.popup);
            let keep = self.m.popups.iter().position(|p| p.id == under).map_or(0, |i| i + 1);
            let closing = &self.m.popups[keep..];
            let on_owner = closing.iter().any(|p| p.owner == self.m.hot && !p.owner.is_none());
            if !closing.is_empty() && !on_owner {
                let swallow = closing.iter().any(|p| p.menu) && keep == 0;
                // a press beside a menu in a popover closes the menu
                let keep = if swallow { closing.iter().position(|p| p.menu).unwrap_or(0) } else { keep };
                self.m.popups.truncate(keep);
                self.relayout = true;
                if swallow {
                    // The press only dismisses the menu.
                    self.held_back("a menu was open, and the press only closed it");
                    self.m.hot = Id::NONE;
                    self.input.pressed = None;
                }
            }
        }
        // G-26: a gesture comes first, then the topmost popover, then text editing. A composition is the input method's.
        // What a press opened is taken back with it: while the button is held over a menu, Escape (with whatever is held) closes all that the press opened,
        // and letting go does nothing.
        let held = self.m.popups.iter().position(|p| p.menu).filter(|_| self.input.any_down() && self.m.dnd.is_none() && !self.m.doer.taking);
        if let (Some(i), Some(k)) = (held, self.input.peek_key().filter(|k| k.key == Key::Escape)) {
            self.input.take(k.mods, Key::Escape);
            self.m.popups.truncate(i);
            self.m.active = None;
            self.relayout = true;
            return;
        }
        let busy = self.m.active.is_some_and(|a| a.dragging) || self.m.dnd.is_some() || self.m.composing || self.m.doer.taking;
        if !busy && !self.card_takes_esc() && self.input.take(Mods::NONE, Key::Escape) {
            // A field in it that is typed into ends first, as it does with Esc elsewhere (G-27), and the popover closes when the pass is over: a field that
            // is not asked would keep what was typed for whatever is opened there next.
            let field = self.m.typing_was;
            let top = self.m.popups.last().map_or(0, |p| p.no);
            if self.has_focus(field) && self.m.typing_for.2.last().is_some_and(|p| p.no == top) {
                (self.m.esc_field, self.m.esc_closes) = (field, top);
                return;
            }
            self.m.escaped = self.m.popups.pop().map_or(Id::NONE, |p| p.id);
            self.relayout = true;
        }
    }
    /// Run a popup's content while it is open.
    pub fn popup<R>(&mut self, id: Id, o: &PopupOpts, f: impl FnOnce(&mut Ui) -> R) -> Option<R> {
        let pass = self.pass_no;
        let rec = self.m.popups.iter_mut().find(|p| p.id == id)?;
        rec.seen = pass;
        let known = self.state::<PopState>(id).size;
        let h = o.height.or(known.map(|s| s.y)).unwrap_or(0.0);
        let screen = self.screen();
        let t = self.animate_from(id.child("pop"), 0.0, 1.0, M_POP);
        let final_r = o.place(o.width, h, screen);
        // What opens under the pointer does not travel: its rows lie where they are seen from the first frame (C-09).
        let travel = match o.side {
            _ if o.still => 0.0,
            Side::Above => 4.0,
            _ => -4.0,
        };
        let r = final_r.offset(0.0, travel * (1.0 - t));
        let z = self.layer_z();
        let z = if z < Z_POPUP { Z_POPUP } else { z + 10 };
        // First pass: measure invisibly.
        let hidden = known.is_none() && o.height.is_none();
        let was = self.draw.enabled;
        if hidden {
            self.draw.enabled = false;
        }
        // (a menu is told with its name, and what it holds lies in it; it has the keyboard until something in it is lit)
        let name = self.m.menu_name.take();
        let (res, used) = self.layer(z, r, false, id, |ui| {
            if let Some(name) = name {
                let keys = ui.m.popups.last().is_some_and(|p| p.id == id);
                ui.node(id.child("menu"), "popup", r, Role::Menu, &name, |n| {
                    n.flag(super::Flags::FOCUSED, keys);
                });
            }
            ui.push_scope_id(id, "popup");
            ui.draw.push_alpha(t);
            ui.draw_popover(r, o.radius);
            ui.draw.push_clip_rounded(r, o.radius);
            let (res, used) = ui.column(r.inset(o.pad), f);
            ui.draw.pop_clip();
            ui.draw.pop_alpha();
            ui.pop_scope();
            (res, used)
        });
        self.draw.enabled = was;
        let hh = (used.y - r.y + o.pad).max(2.0 * o.pad);
        if o.height.is_none() && known.is_none_or(|s| (s.y - hh).abs() > 0.5) {
            self.state::<PopState>(id).size = Some(vec2(o.width, hh));
            self.relayout = true;
        }
        Some(res)
    }
    /// Background, shadow and outline of a floating surface.
    pub fn draw_popover(&mut self, r: Rect, radius: f32) {
        let t = self.theme;
        self.draw.shadow(r, radius, &E1, true);
        let h = self.draw.hair();
        self.draw.boxed(r, &BoxStyle::new(t.bg_popover).radius(radius).border(h, t.line_firm));
    }
    /// Overlays drawn after the application's own content.
    pub(crate) fn end_overlays(&mut self) {
        // Esc has ended the field in a popover, and closes it. (What a command refused stands in the field again, with why.)
        let no = std::mem::take(&mut self.m.esc_closes);
        let refused = self.m.reopen.as_ref().is_some_and(|x| x.is_for(self.m.esc_field));
        if let Some(i) = self.m.popups.iter().position(|p| p.no == no).filter(|_| no != 0 && !refused) {
            self.m.escaped_next = self.m.popups[i].id;
            self.m.popups.truncate(i);
            self.relayout = true;
        }
        // Popups nobody drew are gone.
        let pass = self.pass_no;
        let n = self.m.popups.len();
        if let Some(i) = self.m.popups.iter().position(|p| p.seen != pass && p.seen + 1 < pass) {
            self.m.popups.truncate(i);
        }
        if n != self.m.popups.len() {
            self.relayout = true;
        }
        self.end_dnd();
        self.end_typed();
        self.draw_notes();
        self.draw_toasts();
        self.draw_tip();
    }
}

// ------------------------------------------------------------------ tooltips
/// What a command does to a few clips, shown in its tooltip (ui-help): a strip of them before it and after it, in frames of a small timeline. Or to a picture.
#[derive(Debug)]
pub struct Demo {
    /// What a picture goes through; there are no tracks then.
    pub picture: Option<[DemoPicture; 2]>,
    /// Tracks, from the top, and how many frames stand beside each other.
    pub rows: u8,
    pub len: f32,
    /// Where the playhead stands.
    pub head: Option<f32>,
    /// From in to out, where it needs them.
    pub range: Option<[f32; 2]>,
    pub boxes: &'static [DemoBox],
}
#[derive(Debug)]
pub struct DemoBox {
    pub name: &'static str,
    /// From the top.
    pub row: u8,
    /// Where it begins and ends before and after; empty: it is not there.
    pub before: [f32; 2],
    pub after: [f32; 2],
    /// It comes from elsewhere, or lies over others (a transition).
    pub kind: DemoKind,
    /// Places of its content, before and after: what it shows is seen to move under its edges.
    pub shows: Option<[f32; 2]>,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DemoKind {
    Clip,
    Source,
    Transition,
    /// A fade: it grows from an edge of its clip.
    Fade,
}
/// How a picture lies in its frame.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DemoPicture {
    /// How large, and turned to the other side below 0.
    pub size: [f32; 2],
    /// Degrees, clockwise.
    pub turn: f32,
    /// Where its middle is: shares of the frame.
    pub at: [f32; 2],
    /// Shares that are cut off at the left and right, and at the top and bottom.
    pub crop: [f32; 2],
    /// How light it is: 1 as it should be.
    pub light: f32,
}
impl DemoPicture {
    pub const WHOLE: DemoPicture = DemoPicture { size: [1.0, 1.0], turn: 0.0, at: [0.5, 0.5], crop: [0.0, 0.0], light: 1.0 };
    fn mix(&self, o: &DemoPicture, k: f32) -> DemoPicture {
        let m = |a: f32, b: f32| a + (b - a) * k;
        let p = |a: [f32; 2], b: [f32; 2]| [m(a[0], b[0]), m(a[1], b[1])];
        DemoPicture { size: p(self.size, o.size), turn: m(self.turn, o.turn), at: p(self.at, o.at), crop: p(self.crop, o.crop), light: m(self.light, o.light) }
    }
}
/// Seconds: before, on the way, after.
const DEMO: [f64; 3] = [0.7, 0.8, 1.3];
const DEMO_ROW: f32 = 18.0;
impl Demo {
    pub fn height(&self) -> f32 {
        if self.picture.is_some() { 80.0 } else { self.rows as f32 * DEMO_ROW + 12.0 }
    }
    /// How far it is, `since` seconds after it began: it stands, goes, stands, and begins again.
    pub fn phase(since: f64) -> f32 {
        let at = since.max(0.0).rem_euclid(DEMO.iter().sum());
        let k = (((at - DEMO[0]) / DEMO[1]).clamp(0.0, 1.0)) as f32;
        k * k * (3.0 - 2.0 * k)
    }
    /// A hill, a tree and the sun: one sees which side is which.
    fn paint_picture(ui: &mut Ui, r: Rect, p: &DemoPicture) {
        let t = ui.theme.picture();
        let frame = r.centered(((r.h - 8.0) * 16.0 / 9.0).round(), r.h - 8.0);
        ui.draw.rect(frame, t.bg_black);
        let (s, c) = p.turn.to_radians().sin_cos();
        // places of the picture, from -1 to 1 in height
        let to = |x: f32, y: f32| {
            let (x, y) = (x * p.size[0] * frame.h * 0.5, y * p.size[1] * frame.h * 0.5);
            vec2(frame.x + frame.w * p.at[0] + x * c - y * s, frame.y + frame.h * p.at[1] + x * s + y * c)
        };
        let w = 16.0 / 9.0 * (1.0 - 2.0 * p.crop[0]);
        let h = 1.0 - 2.0 * p.crop[1];
        let inner = rect(frame.x + frame.w * p.crop[0], frame.y + frame.h * p.crop[1], frame.w * (1.0 - 2.0 * p.crop[0]), frame.h * (1.0 - 2.0 * p.crop[1]));
        ui.draw.push_clip(if p.crop == [0.0, 0.0] { frame } else { inner });
        let ink = t.text_2.fade(p.light);
        let line = |ui: &mut Ui, v: &[(f32, f32)], wide: f32, c: crate::Color, close: bool| {
            let v: Vec<_> = v.iter().map(|q| to(q.0, q.1)).collect();
            ui.draw.polyline(&v, wide, c, close)
        };
        line(ui, &[(-w, -h), (w, -h), (w, h), (-w, h)], 1.5, t.text_3, true);
        line(ui, &[(-w, 0.55), (-1.1, 0.35), (-0.5, 0.5), (0.1, 0.1), (0.7, 0.45), (w, 0.3)], 1.5, ink, false);
        line(ui, &[(-0.95, 0.4), (-0.95, -0.25)], 2.0, ink, false);
        line(ui, &[(-1.25, 0.05), (-0.95, -0.65), (-0.65, 0.05)], 1.5, ink, true);
        let sun = to(1.1, -0.5);
        ui.draw.circle(sun, 0.16 * frame.h * p.size[1].abs() * 0.5 + 2.0, t.accent.fade(p.light));
        ui.draw.pop_clip();
    }
    pub fn paint(&self, ui: &mut Ui, r: Rect, k: f32) {
        let t = ui.theme;
        ui.draw.rrect(r, R3, t.bg_well);
        if let Some([a, b]) = &self.picture {
            return Demo::paint_picture(ui, r, &a.mix(b, k));
        }
        let x = |f: f32| r.x + 4.0 + f / self.len * (r.w - 8.0);
        let hair = ui.draw.hair();
        // (as high as there is room: a tooltip has `height`)
        let high = (r.h - 12.0) / self.rows.max(1) as f32;
        for row in 0..self.rows {
            let lane = rect(r.x + 4.0, r.y + 6.0 + row as f32 * high, r.w - 8.0, high - 2.0);
            ui.draw.rect(lane, t.bg_lane);
        }
        if let Some(m) = self.range {
            ui.draw.rect(rect(x(m[0]), r.y + 2.0, x(m[1]) - x(m[0]), 2.0), t.text_2)
        }
        ui.draw.push_clip(r.inset(2.0));
        for b in self.boxes {
            let at = [0, 1].map(|i| b.before[i] + (b.after[i] - b.before[i]) * k);
            if at[1] - at[0] < 0.05 {
                continue;
            }
            let c = rect(x(at[0]), r.y + 6.0 + b.row as f32 * high, x(at[1]) - x(at[0]), high - 2.0).inset2(0.5, 0.0);
            let (fill, ink) = match b.kind {
                DemoKind::Clip => (t.bg_on, t.text_1),
                DemoKind::Source => (t.info, t.bg_app),
                DemoKind::Transition => (t.text_3.fade(0.6), t.bg_app),
                DemoKind::Fade => {
                    // what is faded is cut away from the corner
                    let (full, none) = if b.before[0] == b.before[1] && b.after[0] < b.before[0] { (c.x, c.r()) } else { (c.r(), c.x) };
                    ui.draw.polyline(&[vec2(none, c.b()), vec2(full, c.y)], 1.5, t.accent, false);
                    continue;
                }
            };
            ui.draw.rrect(c, R2, fill);
            if let Some(s) = b.shows {
                let m = x(s[0] + (s[1] - s[0]) * k);
                if m > c.x && m < c.r() {
                    ui.draw.rect(rect(m - hair, c.y + 2.0, hair * 2.0, c.h - 4.0), t.text_2);
                }
            }
            if c.w > 12.0 && !b.name.is_empty() {
                ui.draw.text_in(c, b.name, T10, ink, Align::Center);
            }
        }
        if let Some(h) = self.head {
            ui.draw.rect(rect(x(h) - hair, r.y + 2.0, hair * 2.0, r.h - 4.0), t.accent);
        }
        ui.draw.pop_clip();
    }
}
#[derive(Default)]
pub(crate) struct TipState {
    id: Id,
    since: f64,
    shown: bool,
    last: f64,
    blocked: Id,
    /// Pressed widget: no tooltip until the pointer has left it.
    pub pressed: Id,
    req: Option<TipReq>,
}
struct TipReq {
    z: i32,
    win: super::WindowId,
    id: Id,
    rect: Rect,
    text: String,
    sub: Option<String>,
    key: Option<Shortcut>,
    demo: Option<&'static Demo>,
}
impl TipState {
    /// Keep the current tooltip away until the pointer leaves its widget.
    pub fn hide(&mut self) {
        self.blocked = self.id;
        self.shown = false;
    }
}
const TIP_DELAY: f64 = super::grammar::TOOLTIP;
const TIP_KEEP: f64 = 0.3;
impl Ui {
    /// Request a tooltip for a hovered widget: text, optional shortcut, optional secondary line.
    pub fn tooltip(&mut self, r: &Response, text: &str, key: Option<Shortcut>, sub: Option<&str>) {
        self.tooltip_of(r, text, key, sub, "")
    }
    /// The same of a command, which may have something to show (`Ui::demos`).
    pub fn tooltip_of(&mut self, r: &Response, text: &str, key: Option<Shortcut>, sub: Option<&str>, command: &str) {
        if r.hovered && !r.held && !text.is_empty() && !self.opts.quiet && self.m.dnd.is_none() && self.forced == 0 {
            self.m.tip.req = Some(TipReq { z: self.layer_z(), win: self.win, id: r.id, rect: r.rect, text: text.into(), sub: sub.map(str::to_string), key, demo: self.demos.and_then(|f| f(command)) });
        }
    }
    fn draw_tip(&mut self) {
        let now = self.time();
        let Some(q) = self.m.tip.req.take() else {
            if self.m.tip.shown {
                self.m.tip.last = now;
            }
            self.m.tip.shown = false;
            self.m.tip.id = Id::NONE;
            self.m.tip.blocked = Id::NONE;
            return;
        };
        let tip = &mut self.m.tip;
        if tip.id != q.id {
            if tip.shown {
                tip.last = now;
            }
            tip.id = q.id;
            tip.since = now;
            tip.blocked = Id::NONE;
            tip.shown = false;
        }
        if tip.blocked == q.id || self.input.peek_key().is_some() {
            self.m.tip.blocked = q.id;
            return;
        }
        // Never over a card (C-59), and never over what the widget opened.
        if self.m.point.card.0 && q.z < self.m.point.card_z {
            self.m.tip.shown = false;
            return;
        }
        let under = |l: &super::LayerRec| !l.popup.is_none() && l.win == q.win && l.z > q.z && l.block.overlaps(&q.rect);
        if tip.pressed == q.id || self.m.popups.iter().any(|p| p.owner == q.id) || self.m.layers.iter().any(under) {
            self.m.tip.shown = false;
            return;
        }
        let warm = now - tip.last < TIP_KEEP && tip.last > 0.0;
        if !tip.shown && !warm && now - tip.since < TIP_DELAY {
            let left = (TIP_DELAY - (now - tip.since)) as f32;
            self.repaint_after(left + 0.001);
            return;
        }
        tip.shown = true;
        self.in_window(q.win, |ui| ui.paint_tip(q));
    }
    fn paint_tip(&mut self, q: TipReq) {
        let t = self.theme;
        let keys: Vec<String> = q.key.map_or(vec![], |k| keycaps(&k));
        let kw: f32 = keys.iter().map(|k| self.keycap_width(k) + 2.0).sum::<f32>() + if keys.is_empty() { 0.0 } else { 10.0 };
        let max = 280.0 - 16.0;
        let p = self.draw.text.wrap(&q.text, T11, max - kw);
        let sub = q.sub.as_ref().map(|s| self.draw.text.wrap(s, T11, max));
        let w = (p.width.ceil() + kw).max(sub.as_ref().map_or(0.0, |s| s.width.ceil())) + 16.0;
        let w = if q.demo.is_some() { w.max(216.0) } else { w };
        let h = (p.height + sub.as_ref().map_or(0.0, |s| s.height) + 6.0).max(dim::TIP);
        let text_h = h;
        // what it does, and it again after a while; without motion the two of them above each other
        let still = self.reduced_motion();
        let h = h + q.demo.map_or(0.0, |d| if still { d.height() * 2.0 + 12.0 } else { d.height() + 8.0 });
        let o = PopupOpts { anchor: q.rect, side: Side::Below, align: 0.5, gap: 6.0, width: w, height: Some(h), pad: 0.0, radius: R6, still: false };
        let r = self.draw.snap_rect(o.place(w, h, self.screen()));
        self.layer(Z_TIP, rect(0.0, 0.0, 0.0, 0.0), false, Id::NONE, |ui| {
            ui.draw_popover(r, R6);
            let mut y = r.y + 3.0;
            for l in &p.lines {
                ui.draw.shaped(&l.line, r.x + 8.0, ui.draw.snap(y + T11.bl), t.text_1);
                y += p.line_height;
            }
            if let Some(s) = &sub {
                for l in &s.lines {
                    ui.draw.shaped(&l.line, r.x + 8.0, ui.draw.snap(y + T11.bl), t.text_3);
                    y += s.line_height;
                }
            }
            let mut x = r.r() - 8.0;
            for k in keys.iter().rev() {
                let kw = ui.keycap_width(k);
                x -= kw;
                ui.draw_keycap(rect(x, r.y + 3.0, kw, 16.0), k);
                x -= 2.0;
            }
            if let Some(d) = q.demo {
                let area = rect(r.x + 8.0, r.y + text_h, r.w - 16.0, d.height());
                let k = if still { 0.0 } else { Demo::phase(ui.time() - ui.m.tip.since) };
                d.paint(ui, area, k);
                if still {
                    d.paint(ui, rect(area.x, area.b() + 4.0, area.w, area.h), 1.0);
                } else {
                    ui.repaint();
                }
                ui.node(q.id.child("demo"), "demo", area, Role::Image, &q.text, |n| {
                    n.value(crate::num!("{k:.2}"));
                });
            }
            ui.node(q.id.child("tip"), "tooltip", r, Role::Tooltip, &q.text, |_| {});
        });
    }
    pub fn keycap_width(&mut self, k: &str) -> f32 {
        (self.draw.text.width(k, T10) + 8.0).ceil().max(16.0)
    }
    /// Keycap of C-24.
    pub fn draw_keycap(&mut self, r: Rect, k: &str) {
        let t = self.theme;
        let sf = self.surface();
        let h = self.draw.hair();
        self.draw.boxed(r, &BoxStyle::new(sf.control).radius(R3).border(h, sf.line));
        self.draw.text_in(r, k, T10, t.text_2, Align::Center);
    }
    /// Keycaps of a shortcut, right-aligned in a rect. Returns the width used.
    pub fn draw_shortcut(&mut self, r: Rect, s: &Shortcut) -> f32 {
        let keys = keycaps(s);
        let mut x = r.r();
        for k in keys.iter().rev() {
            let w = self.keycap_width(k);
            x -= w;
            self.draw_keycap(rect(x, r.cy() - 8.0, w, 16.0), k);
            x -= 2.0;
        }
        r.r() - x
    }
}
/// One string per key of a shortcut, in macOS order.
pub fn keycaps(s: &Shortcut) -> Vec<String> {
    let mut o = vec![];
    for (m, g) in [(Mods::CTRL, "⌃"), (Mods::ALT, "⌥"), (Mods::SHIFT, "⇧"), (Mods::CMD, "⌘")] {
        if s.mods.has(m) {
            o.push(g.to_string());
        }
    }
    o.push(s.key.symbol());
    o
}

// ------------------------------------------------------------------ toasts
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Ok,
    Info,
    Warn,
    Error,
}
/// Short-lived message (C-16).
#[derive(Clone, Debug)]
pub struct Toast {
    pub kind: ToastKind,
    pub text: String,
    /// Button label and the command it posts.
    pub action: Option<(String, String)>,
    /// A picture at the left instead of the icon (a grabbed still); asked for until it is there.
    pub picture: Option<ToastPicture>,
    /// The step of the history that it speaks of, 0: none (`retain_toasts`).
    pub step: u64,
    /// It stays until the next one comes.
    pub until_next: bool,
}
/// Asked for the picture until it is there.
#[derive(Clone)]
pub struct ToastPicture(std::sync::Arc<dyn Fn() -> Option<Tex> + Send + Sync>);
impl std::fmt::Debug for ToastPicture {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("ToastPicture")
    }
}
impl Toast {
    pub fn new(kind: ToastKind, text: impl Into<String>) -> Toast {
        Toast { kind, text: text.into(), action: None, picture: None, step: 0, until_next: false }
    }
    pub fn step(mut self, serial: u64) -> Toast {
        self.step = serial;
        self
    }
    pub fn picture(mut self, f: impl Fn() -> Option<Tex> + Send + Sync + 'static) -> Toast {
        self.picture = Some(ToastPicture(std::sync::Arc::new(f)));
        self
    }
    pub fn until_next(mut self) -> Toast {
        self.until_next = true;
        self
    }
    pub fn action(mut self, label: impl Into<String>, command: impl Into<String>) -> Toast {
        self.action = Some((label.into(), command.into()));
        self
    }
}
/// The person wants to know more of what a toast says (C-59): posted to the application.
#[derive(Clone, Debug)]
pub struct AskToast {
    pub text: String,
    pub rect: Rect,
}
pub(crate) struct ToastRec {
    t: Toast,
    left: f32,
    id: u64,
}
impl ToastRec {
    pub fn until_next(&self) -> bool {
        self.t.until_next
    }
}
impl ToastKind {
    pub fn icon(self) -> &'static str {
        match self {
            ToastKind::Ok => "check",
            ToastKind::Info => "info",
            ToastKind::Warn => "warning",
            ToastKind::Error => "error",
        }
    }
    pub fn color(self, t: &Theme) -> Color {
        match self {
            ToastKind::Ok => t.ok,
            ToastKind::Info => t.info,
            ToastKind::Warn => t.warn,
            ToastKind::Error => t.err,
        }
    }
}
impl Ui {
    pub fn toast(&mut self, t: Toast) {
        self.m.toasts.retain(|r| !r.t.until_next);
        self.m.given = None;
        let left = if t.action.is_some() || t.kind == ToastKind::Error { 10.0 } else { 5.0 };
        let id = self.pass_no << 8 | self.m.toasts.len() as u64;
        self.m.toasts.push(ToastRec { t, left, id });
        if self.m.toasts.len() > 3 {
            self.m.toasts.remove(0);
        }
        self.out.repaint = true;
    }
    /// Does any toast speak of a step of the history?
    pub fn toasts_of_steps(&self) -> bool {
        self.m.toasts.iter().any(|r| r.t.step != 0)
    }
    /// A toast about a step that was undone says what is not true any more.
    pub fn retain_toasts(&mut self, done: impl Fn(u64) -> bool) {
        let n = self.m.toasts.len();
        self.m.toasts.retain(|r| r.t.step == 0 || done(r.t.step));
        if self.m.toasts.len() != n {
            self.out.repaint = true;
        }
    }
    /// Takes away the toasts whose button runs this command: what they ask for is over.
    pub fn drop_toasts_of(&mut self, command: &str) {
        let n = self.m.toasts.len();
        self.m.toasts.retain(|r| r.t.action.as_ref().is_none_or(|a| a.1 != command));
        if self.m.toasts.len() != n {
            self.out.repaint = true;
        }
    }
    /// Gives the toast that was shown last an action, unless it has one.
    pub fn act_on_toast(&mut self, label: impl Into<String>, command: impl Into<String>) {
        if let Some(r) = self.m.toasts.last_mut().filter(|r| r.t.action.is_none()) {
            r.t.action = Some((label.into(), command.into()));
            r.left = 10.0;
        }
    }
    /// Where toasts are: in the middle of it, at its bottom edge; default is the window above the bottom bar.
    pub fn set_toast_anchor(&mut self, r: Option<Rect>) {
        self.m.toast_anchor = r
    }
    fn draw_toasts(&mut self) {
        if self.m.toasts.is_empty() {
            return;
        }
        let th = self.theme;
        let screen = self.screen();
        let col = self.m.toast_anchor.unwrap_or(rect(screen.x, screen.y, screen.w, screen.h - dim::BOTTOM));
        let mut bottom = col.b() - 12.0;
        let dt = self.input.dt;
        let mut toasts = std::mem::take(&mut self.m.toasts);
        let mut remove = vec![];
        for (i, rec) in toasts.iter_mut().enumerate().rev() {
            let id = Id::new(("toast", rec.id));
            let act_w = rec.t.action.as_ref().map_or(0.0, |a| self.draw.text.width(&a.0, T11.weight(600)) + 20.0 + 8.0);
            let tw = self.draw.text.width(&rec.t.text, T11);
            let (h, lead) = if rec.t.picture.is_some() { (48.0, 64.0) } else { (36.0, 16.0) };
            // what went wrong can be asked about
            let asks = !self.menu_end.is_empty() && matches!(rec.t.kind, ToastKind::Warn | ToastKind::Error);
            let beside = 10.0 + lead + 6.0 + 8.0 + act_w + 22.0 + 7.0 + if asks { 24.0 } else { 0.0 };
            let w = (beside + tw.ceil()).min(560.0).min(screen.w - 24.0);
            // (what is too long for one line has several: it is read to its end)
            let lines = self.draw.text.wrap(&rec.t.text, T11, (w - beside + 1.0).max(40.0));
            let h = h + (lines.height - T11.lh).max(0.0).round();
            let t = self.animate_from(id.child("in"), 0.0, 1.0, M_SHEET);
            let x = (col.cx() - w * 0.5).round().clamp(12.0, (screen.w - w - 12.0).max(12.0));
            let mut r = rect(x, bottom - h, w, h);
            // never over a menu or a popover: above it, and afterwards where there is no room
            while let Some(y) = self.m.layers.iter().find(|l| !l.popup.is_none() && l.win == self.win && l.block.overlaps(&r)).map(|l| l.block.y) {
                r.y = y - h - 6.0
            }
            if r.y < screen.y {
                continue;
            }
            bottom = r.y - 6.0;
            r.y += 8.0 * (1.0 - t);
            let mut paused = false;
            // one that comes while a button is down does not take the release of what was pressed
            let mine = |a: Id| self.m.hits_prev.iter().any(|h| h.id == a && self.m.layers_prev.get(h.layer as usize).is_some_and(|l| l.z == Z_TOAST));
            let block = if self.m.active.is_some_and(|a| !mine(a.id)) { rect(0.0, 0.0, 0.0, 0.0) } else { r };
            self.layer(Z_TOAST, block, false, Id::NONE, |ui| {
                ui.draw.push_alpha(t);
                ui.draw_popover(r, R6);
                let mut c = r.pad(10.0, 0.0, 7.0, 0.0);
                let ic = c.cut_l(lead);
                if let Some(p) = &rec.t.picture {
                    let b = ic.centered(64.0, 36.0);
                    ui.draw.rect(b, th.bg_black);
                    if let Some(x) = (p.0)() {
                        let (pw, ph) = (x.width() as f32, (x.height() as f32).max(1.0));
                        let k = (b.w / pw).min(b.h / ph);
                        ui.draw.image(b.centered((pw * k).round(), (ph * k).round()), &x, &ImageOpts { opaque: true, ..Default::default() });
                    }
                } else {
                    ui.draw.icon(ic, rec.t.kind.icon(), 16.0, rec.t.kind.color(th));
                }
                c.cut_l(6.0);
                let bg = ui.interact(r, id, Sense::CLICK);
                paused = ui.over(r) || bg.held;
                ui.push_scope(("toast", rec.id));
                let close = c.cut_r(22.0).centered(22.0, 22.0);
                if ui.mini_button(close, "close", tr("ui.dismiss").text, 12.0).clicked {
                    remove.push(i);
                    if rec.t.until_next {
                        ui.m.given = None;
                    }
                }
                if asks {
                    c.cut_r(2.0);
                    let b = c.cut_r(22.0).centered(22.0, 22.0);
                    let name = ui.cmds.label(ui.menu_end);
                    let o = ui.mini_button(b, "comment", &name, 14.0);
                    ui.tooltip(&o, &name, None, None);
                    if o.clicked {
                        ui.post(AskToast { text: rec.t.text.clone(), rect: r });
                        ui.relayout()
                    }
                }
                if let Some((label, cmd)) = &rec.t.action {
                    c.cut_r(4.0);
                    let b = c.cut_r(act_w - 8.0).mid_strip(dim::CTL);
                    let bid = ui.make_id("action");
                    let resp = ui.interact(b, bid, Sense::PART);
                    let hv = ui.hover(bid, resp.hovered);
                    if resp.held && resp.hovered {
                        ui.draw.rrect(b, R3, th.bg_pressed);
                    } else {
                        ui.draw.rrect(b, R3, th.bg_hover.fade(hv));
                    }
                    ui.draw.text_in(b, label, T11.weight(600), th.text_1, Align::Center);
                    ui.node(bid, label.as_str(), b, Role::Button, label, |_| {});
                    if resp.clicked {
                        ui.run(cmd);
                        remove.push(i);
                    }
                }
                c.cut_r(4.0);
                if lines.lines.len() > 1 {
                    ui.draw.text_wrapped(c.mid_strip(lines.height), &rec.t.text, T11, th.text_1, Align::Left, 0);
                } else {
                    ui.draw.text_in(c, &rec.t.text, T11, th.text_1, Align::Left);
                }
                ui.pop_scope();
                ui.node(id, ("toast", rec.id), r, Role::Toast, &rec.t.text, |_| {});
                ui.draw.pop_alpha();
            });
            if !paused && !rec.t.until_next {
                rec.left -= dt;
            }
            if rec.t.until_next {
                continue;
            }
            if rec.left <= 0.0 {
                remove.push(i);
            } else {
                self.repaint_after(rec.left.max(0.02));
            }
        }
        remove.sort();
        remove.dedup();
        for i in remove.into_iter().rev() {
            toasts.remove(i);
            self.relayout = true;
        }
        toasts.append(&mut self.m.toasts);
        self.m.toasts = toasts;
    }
    /// 18/22 pt ghost icon button used by toolkit chrome.
    pub(crate) fn mini_button(&mut self, r: Rect, icon: &str, name: &str, size: f32) -> Response {
        let t = self.theme;
        let id = self.make_id(icon);
        // Drawn 18, reacts to 22 (G-74).
        let hit = r.centered(r.w.max(22.0), r.h.max(22.0));
        let mut o = self.interact(hit, id, Sense::CLICK);
        o.rect = r;
        let hv = self.hover(id, o.hovered);
        if o.held && o.hovered {
            self.draw.rrect(r, R3, t.bg_pressed);
        } else if hv > 0.0 {
            self.draw.rrect(r, R3, t.bg_hover.fade(hv));
        }
        let c = if o.unavailable {
            t.text_4
        } else if o.hovered {
            t.text_1
        } else {
            t.text_2
        };
        self.draw.icon(r, icon, size, c);
        self.node(id, icon, r, Role::Button, name, |n| {
            n.hit(hit);
        });
        o
    }
    /// Press of any button that is not over a given rect (click-away detection for inline editors).
    pub fn pressed_outside(&self, r: Rect) -> bool {
        self.input.pressed.is_some_and(|p| p.0 == MouseButton::Left) && !r.contains(self.input.mouse)
    }
}
