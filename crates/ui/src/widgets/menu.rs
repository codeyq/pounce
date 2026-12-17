//! Menus, context menus and dropdowns (C-09, C-13). The same model feeds the native menu bar.
use super::*;
use crate::color::Color;
use crate::core::{Key, Mods, PopupOpts, RectExt, Side};
use crate::i18n::{Tr, tr};
use crate::render::Align;
use crate::text::Elide;
use crate::theme::*;
use pn_base::{Rect, Vec2, rect, vec2};

#[derive(Clone, Debug, Default, PartialEq)]
pub enum MenuKind {
    #[default]
    Item,
    Separator,
    /// Small section title.
    Title,
    /// 4×4 grid of label swatches; item ids are "label.<id>" and "label.none".
    Labels,
    /// Title line of an object menu: kind, name, address.
    Object,
}
/// What the system does with a menu bar item by itself.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MenuRole {
    About,
    Services,
    Hide,
    HideOthers,
    ShowAll,
    Quit,
    Close,
    Minimize,
    Zoom,
    FullScreen,
    BringAllToFront,
    Help,
}
impl MenuRole {
    /// The key that the menu bar gives it, as the keymap writes it: the menu bar does what it says before the window hears it.
    pub fn key(self) -> Option<&'static str> {
        Some(match self {
            MenuRole::Hide => "cmd+h",
            MenuRole::HideOthers => "alt+cmd+h",
            MenuRole::Quit => "cmd+q",
            MenuRole::Close => "cmd+w",
            MenuRole::Minimize => "cmd+m",
            MenuRole::FullScreen => "ctrl+cmd+f",
            MenuRole::About | MenuRole::Services | MenuRole::ShowAll | MenuRole::Zoom | MenuRole::BringAllToFront | MenuRole::Help => return None,
        })
    }
}
#[derive(Clone, Debug, Default)]
pub struct MenuItem {
    pub id: String,
    pub text: String,
    pub icon: String,
    pub checked: Option<bool>,
    pub shortcut: Option<Shortcut>,
    pub reason: Option<String>,
    pub destructive: bool,
    /// Name, icon, shortcut and state come from the command registry; choosing it runs the command.
    pub cmd: bool,
    /// Like `cmd`, but the id is returned instead of run (parameter menus).
    pub local: bool,
    pub sub: Option<Box<Menu>>,
    pub kind: MenuKind,
    pub swatch: Option<&'static LabelColor>,
    pub role: Option<MenuRole>,
    /// Second text (address of an object title).
    pub note: String,
    /// What it does over time (`Choice::curve`).
    pub curve: Option<std::sync::Arc<[f32]>>,
}
#[derive(Clone, Debug, Default)]
pub struct Menu {
    pub key: String,
    pub title: String,
    pub items: Vec<MenuItem>,
}
impl Menu {
    pub fn new() -> Menu {
        Menu::default()
    }
    /// Menu bar entry or submenu with a title.
    pub fn titled(t: Tr) -> Menu {
        Menu { key: t.key.into(), title: t.text.into(), items: vec![] }
    }
    pub fn cmd(mut self, id: &str) -> Menu {
        self.items.push(MenuItem { id: id.into(), cmd: true, ..Default::default() });
        self
    }
    pub fn cmds(mut self, ids: &[&str]) -> Menu {
        for i in ids {
            self = self.cmd(i);
        }
        self
    }
    /// Registered name and shortcut, but handled by the caller.
    pub fn local(mut self, id: &str) -> Menu {
        self.items.push(MenuItem { id: id.into(), cmd: true, local: true, ..Default::default() });
        self
    }
    pub fn item(mut self, id: &str, text: impl Into<String>) -> Menu {
        self.items.push(MenuItem { id: id.into(), text: text.into(), ..Default::default() });
        self
    }
    pub fn sep(mut self) -> Menu {
        if self.items.last().is_some_and(|i| i.kind != MenuKind::Separator) {
            self.items.push(MenuItem { kind: MenuKind::Separator, ..Default::default() });
        }
        self
    }
    pub fn section(mut self, text: impl Into<String>) -> Menu {
        self.items.push(MenuItem { kind: MenuKind::Title, text: text.into(), ..Default::default() });
        self
    }
    pub fn labels(mut self) -> Menu {
        self.items.push(MenuItem { kind: MenuKind::Labels, ..Default::default() });
        self
    }
    pub fn sub(mut self, text: impl Into<String>, m: Menu) -> Menu {
        // "Text##key", the key of a titled menu, or its place: paths do not depend on the language.
        let text = text.into();
        let (text, key) = match text.split_once("##") {
            Some((t, k)) => (t.to_string(), k.to_string()),
            None if !m.key.is_empty() => (text, m.key.clone()),
            None => (text, self.items.len().to_string()),
        };
        self.items.push(MenuItem { id: format!("sub.{key}"), text, sub: Some(Box::new(m)), ..Default::default() });
        self
    }
    pub fn role(mut self, r: MenuRole, text: impl Into<String>) -> Menu {
        self.items.push(MenuItem { id: format!("role.{r:?}"), text: text.into(), role: Some(r), ..Default::default() });
        self
    }
    /// Context menu of an object (G-24): title line, the verbs of GT-3 in their order with the reason when one does not apply, the commands
    /// of the kind, then why, address and palette. All ids except the palette are returned to the caller. An empty reason: the kind never has it.
    pub fn object(kind: &str, name: &str, addr: &str, avail: &dyn Fn(&str) -> Result<(), String>, extra: Menu) -> Menu {
        let mut m = Menu::new();
        m.items.push(MenuItem { kind: MenuKind::Object, id: kind.into(), text: name.into(), note: addr.into(), ..Default::default() });
        for v in crate::core::grammar::VERBS {
            match avail(v) {
                Err(why) if why.is_empty() => {}
                r => m = m.local(v).unavailable(r.err().as_deref()),
            }
        }
        if !extra.items.is_empty() {
            // (with no verbs the commands stand under the title)
            if m.items.len() > 1 {
                m = m.sep();
            }
            m.items.extend(extra.items);
        }
        m.sep().local("object.why").local("object.address").cmd("app.palette")
    }
    fn last(mut self, f: impl FnOnce(&mut MenuItem)) -> Menu {
        if let Some(i) = self.items.last_mut() {
            f(i);
        }
        self
    }
    // ---- modifiers of the item added last
    /// The command under another name.
    pub fn named(self, text: impl Into<String>) -> Menu {
        let text = text.into();
        self.last(|i| i.text = text)
    }
    pub fn icon(self, icon: &str) -> Menu {
        self.last(|i| i.icon = icon.into())
    }
    pub fn checked(self, on: bool) -> Menu {
        self.last(|i| i.checked = Some(on))
    }
    pub fn key(self, s: Shortcut) -> Menu {
        self.last(|i| i.shortcut = Some(s))
    }
    pub fn unavailable(self, reason: Option<&str>) -> Menu {
        self.last(|i| i.reason = reason.map(str::to_string))
    }
    pub fn destructive(self) -> Menu {
        self.last(|i| i.destructive = true)
    }
    pub fn swatch(self, c: &'static LabelColor) -> Menu {
        self.last(|i| i.swatch = Some(c))
    }
    /// Choice list as a menu with the current entry checked; ids are the choice keys.
    pub fn choices(items: &[Choice], current: Option<usize>) -> Menu {
        let mut m = Menu::new();
        for (n, c) in items.iter().enumerate() {
            m = m.item(c.key, c.text).checked(current == Some(n)).unavailable(c.reason);
            if !c.icon.is_empty() {
                m = m.icon(c.icon);
            }
            if !c.curve.is_empty() {
                m = m.last(|i| i.curve = Some(c.curve.into()));
            }
        }
        m
    }
}
/// Item with everything filled in from the registry.
struct Row {
    item: MenuItem,
    h: f32,
}
fn resolve(ui: &Ui, i: &MenuItem) -> MenuItem {
    let mut o = i.clone();
    if i.cmd {
        let st = ui.cmds.state(&i.id);
        if o.text.is_empty() {
            o.text = ui.cmds.label(&i.id);
        }
        if let Some(d) = ui.cmds.get(&i.id) {
            if o.icon.is_empty() {
                o.icon = d.icon.into();
            }
        }
        // a name that says what it would do now needs no mark
        o.checked = o.checked.or(st.on.filter(|_| st.label.is_none()));
        o.shortcut = o.shortcut.or(ui.cmds.shortcut(&i.id)).filter(|s| ui.cmds.free(*s));
        o.reason = o.reason.or(st.reason);
        o.curve = o.curve.or(st.curve);
    }
    o
}
#[derive(Default)]
pub(super) struct MenuState {
    pub(super) hi: Option<usize>,
    /// Submenu that should open when the pointer stays.
    sub_at: f64,
    open_sub: Option<usize>,
    typed: String,
    typed_at: f64,
    armed: bool,
    scroll: f32,
    aim: Vec2,
    /// Where the pointer was when it opened, and whether it has been away from there since: without that a release chooses nothing.
    from: Vec2,
    travelled: bool,
    /// The pointer moved over it or a key moved the highlight; before that the highlight previews nothing (G-81).
    pub(super) touched: bool,
    scrolled: bool,
    pub(super) keyboard: bool,
    /// Where it was opened: it stays there, whatever happens to what it was opened from.
    pub(super) anchor: Rect,
    width: f32,
    /// Row that covers the control it was opened from (C-09).
    pub(super) over: Option<usize>,
    /// Row that was chosen.
    pub(super) picked: Option<usize>,
    /// What the control is called that it was opened on.
    of: String,
}
pub(super) const ITEM_H: f32 = 22.0;
/// Height of the arrows of a menu that is longer than the window (C-13).
const ARROW: f32 = 16.0;

/// A curve in a row.
pub const CURVE: (f32, f32) = (30.0, 12.0);
impl Ui {
    /// The item of an open menu under the pointer or under the keys in this pass: its id. Nothing before the pointer or a key has moved in it.
    pub fn menu_lit(&self) -> Option<&str> {
        let (f, id) = &self.m.lit;
        (*f == self.frame_no()).then_some(id.as_str())
    }
    /// Where the dot on the curve of the row that is looked at is, 0..1; None = there is none.
    pub fn set_run(&mut self, at: Option<f32>) {
        if self.m.run != at {
            self.m.run = at;
            self.repaint();
        }
    }
    /// What something does over time, in a row (`Choice::curve`); `lit`: with the dot that runs it.
    pub fn draw_curve(&mut self, r: Rect, c: &[f32], ink: Color, lit: bool) {
        let n = c.len().max(2) - 1;
        let (lo, hi) = c.iter().fold((0f32, 1f32), |m, v| (m.0.min(*v), m.1.max(*v)));
        let at = |x: f32, y: f32| vec2(r.x + r.w * x, r.b() - r.h * (y - lo) / (hi - lo));
        let pts: Vec<Vec2> = c.iter().enumerate().map(|(i, v)| at(i as f32 / n as f32, *v)).collect();
        self.draw.polyline(&pts, 1.0, ink, false);
        if let Some(x) = self.m.run.filter(|_| lit) {
            let i = ((x * n as f32) as usize).min(n - 1);
            let f = x * n as f32 - i as f32;
            let p = at(x, c[i] + (c[i + 1] - c[i]) * f);
            let ink = self.theme.accent;
            self.draw.circle(p, 2.5, ink);
        }
    }
    /// Context menu of a widget: opens on right press; returns the id of a chosen item that is not a command.
    pub fn context_menu(&mut self, r: &Response, menu: impl FnOnce() -> Menu) -> Option<String> {
        let id = r.id.child("ctx");
        if r.right_clicked && !r.unavailable {
            self.open_context_menu(id);
            self.state::<MenuState>(id).of = self.called(r.id)
        }
        self.context_menu_at(id, menu)
    }
    /// Open the context menu `id` at the pointer.
    pub fn open_context_menu(&mut self, id: Id) {
        self.close_popups();
        let p = self.input.mouse;
        self.open_menu_at(id, Id::NONE, rect(p.x + 2.0, p.y + 2.0, 0.0, 0.0));
    }
    /// The same over a popover that stays open.
    pub(crate) fn open_menu_above(&mut self, id: Id, of: Id, anchor: Rect) {
        self.open_popup_over(id, of);
        let from = self.input.mouse;
        *self.state::<MenuState>(id) = MenuState { from, anchor, ..Default::default() };
    }
    pub(super) fn open_menu_at(&mut self, id: Id, owner: Id, anchor: Rect) {
        self.open_popup_ex(id, owner, true);
        // (opened by a key it is of what had the keyboard)
        let by = if owner.is_none() { self.m.pressed_by_key } else { owner };
        let (from, of) = (self.input.mouse, self.called(by));
        *self.state::<MenuState>(id) = MenuState { from, anchor, of, ..Default::default() };
    }
    /// What lies at a place in the last pass is called: the smallest thing there that a hand acts on, else the panel.
    fn called_at(&self, p: Vec2) -> Option<String> {
        let here = |n: &&crate::core::Node| n.win == self.window_id() && n.visible.contains(p) && !n.label.is_empty() && n.role != Role::MenuItem;
        let smallest = |of: &dyn Fn(Role) -> bool| self.m.tree.nodes.iter().filter(here).filter(|n| of(n.role)).min_by(|a, b| (a.visible.w * a.visible.h).total_cmp(&(b.visible.w * b.visible.h)));
        smallest(&crate::core::control::is_control).or_else(|| smallest(&|r| r == Role::Panel)).map(|n| n.label.clone())
    }
    /// What a control of the last pass is called.
    fn called(&self, id: Id) -> String {
        self.m.tree.by_id(id).filter(|_| !id.is_none()).map_or(String::new(), |n| n.label.clone())
    }
    /// Draw a context menu opened with `open_context_menu`.
    pub fn context_menu_at(&mut self, id: Id, menu: impl FnOnce() -> Menu) -> Option<String> {
        if !self.popup_open(id) {
            return None;
        }
        let a = self.state::<MenuState>(id).anchor;
        self.menu_popup(id, a, Side::Over, 0.0, &menu())
    }
    /// Menu under a button: opens on press, press-drag-release selects.
    pub fn menu_button(&mut self, r: &Response, menu: impl FnOnce() -> Menu) -> Option<String> {
        let id = r.id.child("menu");
        if (r.pressed || (r.clicked && !r.held && r.focused)) && !r.unavailable {
            if self.popup_open(id) {
                self.close_popup(id);
            } else {
                self.open_menu_at(id, r.id, r.rect);
            }
        }
        if !self.popup_open(id) {
            return None;
        }
        let a = self.state::<MenuState>(id).anchor;
        self.menu_popup(id, a, Side::Below, a.w, &menu())
    }
    /// The menu of a button is open, as if it had been pressed (a lesson shows it).
    pub fn open_menu_of(&mut self, button: Id, at: Rect) {
        let id = button.child("menu");
        if !self.popup_open(id) {
            self.open_menu_at(id, button, at)
        }
    }
    /// An item of the menus that are open is lit, also one in a menu of an item, which opens (a lesson points at it). None: none any more.
    pub fn show_item(&mut self, id: Option<&str>) {
        if self.m.shown.as_deref() != id {
            self.m.shown = id.map(Into::into);
            self.m.shown_in.clear()
        }
    }
    /// The item whose menu it is in.
    pub fn item_in(&self) -> &str {
        &self.m.shown_in
    }
    pub fn menu_of_open(&self, button: Id) -> bool {
        self.popup_open(button.child("menu"))
    }
    /// Draw an open menu popup. Commands run by themselves, other ids are returned.
    pub fn menu_popup(&mut self, id: Id, anchor: Rect, side: Side, min_w: f32, menu: &Menu) -> Option<String> {
        if !self.popup_open(id) {
            return None;
        }
        // what a right press opens ends with the same entry everywhere (C-59)
        let asked = !self.menu_end.is_empty() && self.m.popups.iter().any(|p| p.id == id && p.asked);
        let whole = asked.then(|| menu.clone().sep().cmd(self.menu_end));
        let chosen = self.menu_level(id, anchor, side, min_w, whole.as_ref().unwrap_or(menu), "")?;
        self.close_popups();
        let (cid, run) = chosen;
        if run {
            self.run(&cid);
            return None;
        }
        Some(cid)
    }
    /// The same of a list of choices: the popover that its control lies in stays (C-09).
    pub(super) fn choice_popup(&mut self, id: Id, anchor: Rect, min_w: f32, menu: &Menu) -> bool {
        let chosen = self.popup_open(id) && self.menu_level(id, anchor, Side::Over, min_w, menu, "").is_some();
        if chosen {
            self.close_popup(id);
        }
        chosen
    }
    /// `under`: the item whose menu it is.
    #[allow(clippy::too_many_arguments)]
    fn menu_level(&mut self, id: Id, anchor: Rect, side: Side, min_w: f32, menu: &Menu, under: &str) -> Option<(String, bool)> {
        let t = self.theme;
        // whose it is, for who listens: what its first line says (kind and name), else the item or the control that it was opened from
        let says = menu.items.first().and_then(|i| match i.kind {
            MenuKind::Object => Some(format!("{} {}", i.id, i.text).trim().to_string()),
            MenuKind::Title => Some(i.text.clone()),
            _ => None,
        });
        let of = || {
            let st = self.state_ref::<MenuState>(id);
            st.map(|s| s.of.clone()).filter(|s| !s.is_empty()).or_else(|| self.called_at(st?.anchor.center())).unwrap_or_default()
        };
        let name = says.filter(|s| !s.is_empty()).unwrap_or_else(|| if under.is_empty() { of() } else { under.into() });
        self.m.menu_name = Some(if name.is_empty() { tr("ui.menu").text.into() } else { name });
        let rows: Vec<Row> = menu
            .items
            .iter()
            .map(|i| {
                let h = match i.kind {
                    MenuKind::Item => ITEM_H,
                    MenuKind::Separator => 9.0,
                    MenuKind::Title => 18.0,
                    MenuKind::Labels => 4.0 * 24.0 + 4.0 + ITEM_H,
                    MenuKind::Object => 26.0,
                };
                Row { item: resolve(self, i), h }
            })
            .collect();
        // Geometry.
        let mut w = 180f32.max(min_w);
        for r in &rows {
            let f = if r.item.kind == MenuKind::Title { T10 } else { T11 };
            let mut x = 22.0 + 8.0 + self.draw.text.width(&r.item.text, f);
            if r.item.kind == MenuKind::Object {
                x += 24.0 + self.draw.text.width(&r.item.id, T10) + self.draw.text.width(&r.item.note, T10);
            }
            if let Some(s) = &r.item.shortcut {
                x += 24.0 + self.draw.text.width(&s.label(), T11);
            }
            if r.item.sub.is_some() {
                x += 24.0;
            }
            if r.item.curve.is_some() {
                x += 12.0 + CURVE.0;
            }
            w = w.max(x.ceil() + 16.0);
        }
        // an open menu gets no narrower
        let st = self.state::<MenuState>(id);
        st.width = st.width.max(w.min(360.0f32.max(min_w)));
        let w = st.width;
        let content: f32 = rows.iter().map(|r| r.h).sum();
        let h = (content + 8.0).min(self.screen().h - 24.0);
        let gap = if side == Side::Right { -2.0 } else { 2.0 };
        // one that is longer than the window stays about the control, and scrolls to where the current row covers it
        let over = self.state::<MenuState>(id).over.filter(|_| content + 8.0 > h);
        let at = over.map_or(anchor, |i| rect(anchor.x, anchor.y + 4.0 + (i as f32 + 0.5) * ITEM_H - h * 0.5, anchor.w, 0.0));
        let o = PopupOpts {
            anchor: at,
            side,
            align: 0.0,
            gap: if side == Side::Over { 0.0 } else { gap },
            width: w,
            height: Some(h),
            pad: 0.0,
            radius: R6,
            still: side == Side::Over,
        };
        let mut result = None;
        self.popup(id, &o, |ui| {
            let area = ui.area();
            let inner = area.inset(4.0);
            let mut y0s = vec![];
            let mut y = 0.0;
            for r in &rows {
                y0s.push(y);
                y += r.h;
            }
            let max_scroll = (content - inner.h).max(0.0);
            let p = ui.input.mouse;
            let now = ui.time();
            let deepest = ui.m.popups.last().is_some_and(|x| x.id == id);
            let selectable = |i: usize| rows[i].item.kind == MenuKind::Item && rows[i].item.reason.is_none();
            let over_menu = ui.over(area);
            let mut st = ui.remove_state::<MenuState>(id).unwrap_or_default();
            let moved = ui.input.delta != vec2(0.0, 0.0);
            st.touched |= moved && over_menu;
            st.travelled |= (p - st.from).len() > 6.0;
            // Scroll; never in the pass of a press or release, which mean what was seen.
            let was = st.scroll;
            let arrows = |scroll: f32| (max_scroll > 0.0 && scroll > 0.5, scroll < max_scroll - 0.5);
            if over_menu && max_scroll > 0.0 && ui.input.pressed.is_none() && ui.input.released.is_none() {
                if let Some(s) = ui.input.scroll {
                    st.scroll -= s.delta.y;
                }
                let (up, down) = arrows(st.scroll);
                let dir = if up && p.y < area.y + ARROW {
                    -1.0
                } else if down && p.y > area.b() - ARROW {
                    1.0
                } else {
                    0.0
                };
                if dir != 0.0 && st.touched {
                    let dt = ui.dt();
                    st.scroll += dir * 400.0 * dt;
                    ui.repaint();
                }
            }
            let row_rect = |i: usize, scroll: f32| rect(inner.x, inner.y + y0s[i] - scroll, inner.w, rows[i].h);
            // scroll that shows a row between the arrows
            let show = |i: usize, scroll: f32| {
                let r = row_rect(i, scroll);
                let s = if r.y < area.y + ARROW { scroll - (area.y + ARROW - r.y) } else { scroll + (r.b() - (area.b() - ARROW)).max(0.0) };
                s.clamp(0.0, max_scroll)
            };
            let first = !std::mem::replace(&mut st.scrolled, true);
            if first && max_scroll > 0.0 {
                // Start with the checked item in view, or where it covers the control.
                if let Some(i) = st.over {
                    st.scroll = show(i, (area.y - anchor.y).clamp(0.0, max_scroll));
                } else if let Some(i) = rows.iter().position(|r| r.item.checked == Some(true)) {
                    st.scroll = y0s[i] - inner.h * 0.5;
                }
            }
            st.scroll = st.scroll.clamp(0.0, max_scroll);
            let scrolled = st.scroll != was && !first;
            if scrolled {
                ui.moved();
            }
            // What can be seen and pointed at: between the arrows.
            let window = |scroll: f32| {
                let (up, down) = arrows(scroll);
                let (y0, y1) = (if up { area.y + ARROW } else { inner.y }, if down { area.b() - ARROW } else { inner.b() });
                rect(inner.x, y0, inner.w, y1 - y0)
            };
            // Pointer highlight with a safe triangle towards an open submenu. A pointer that rests does not count.
            if over_menu && (moved || scrolled) {
                let hit = (0..rows.len()).find(|i| row_rect(*i, st.scroll).contains(p)).filter(|_| window(st.scroll).contains(p));
                let toward = st.open_sub.is_some_and(|s| {
                    Some(s) != hit && {
                        let sr = ui.m.layers_prev.iter().find(|l| l.popup == id.child(s)).map(|l| l.block);
                        sr.is_some_and(|sr| in_triangle(p, st.aim, sr) && now - st.sub_at < 0.4)
                    }
                });
                if !toward {
                    let hit = hit.filter(|i| selectable(*i));
                    if hit != st.hi {
                        st.hi = hit;
                        st.sub_at = now;
                    }
                    st.aim = p;
                    st.keyboard = false;
                }
            } else if !over_menu && !st.keyboard && moved && deepest {
                st.hi = None;
            }
            // What a lesson points at.
            if let Some(want) = ui.m.shown.clone() {
                let within = |m: &Menu| m.items.iter().any(|x| x.id == want);
                if let Some(i) = rows.iter().position(|r| r.item.id == want || r.item.sub.as_ref().is_some_and(|m| within(m))) {
                    (st.hi, st.keyboard) = (Some(i), true);
                    if max_scroll > 0.0 {
                        st.scroll = show(i, st.scroll);
                    }
                    if rows[i].item.id != want {
                        ui.m.shown_in = rows[i].item.text.clone();
                        if st.open_sub != Some(i) {
                            open_sub(ui, id, &mut st, i)
                        }
                    }
                }
            }
            // Keyboard.
            if deepest {
                if let Some(k) = ui.input.peek_key() {
                    let n = rows.len() as i32;
                    let step = |from: Option<usize>, d: i32| -> Option<usize> {
                        let mut i = from.map_or(if d > 0 { -1 } else { n }, |x| x as i32);
                        for _ in 0..n {
                            i = (i + d).rem_euclid(n);
                            if selectable(i as usize) {
                                return Some(i as usize);
                            }
                        }
                        None
                    };
                    let mut used = true;
                    match k.key {
                        Key::Down => st.hi = step(st.hi, 1),
                        Key::Up => st.hi = step(st.hi, -1),
                        Key::Home => st.hi = step(None, 1),
                        Key::End => st.hi = step(None, -1),
                        Key::Right => {
                            if let Some(i) = st.hi.filter(|i| rows[*i].item.sub.is_some()) {
                                open_sub(ui, id, &mut st, i);
                                ui.state::<MenuState>(id.child(i)).keyboard = true;
                                let first = rows[i].item.sub.as_ref().and_then(|m| m.items.iter().position(|x| x.kind == MenuKind::Item));
                                ui.state::<MenuState>(id.child(i)).hi = first;
                            }
                        }
                        Key::Left if side == Side::Right => ui.close_popup(id),
                        Key::Enter | Key::Space => {
                            if let Some(i) = st.hi {
                                if rows[i].item.sub.is_some() {
                                    open_sub(ui, id, &mut st, i)
                                } else {
                                    st.picked = Some(i);
                                    result = Some((rows[i].item.id.clone(), rows[i].item.cmd && !rows[i].item.local))
                                }
                            }
                        }
                        Key::Char(c) if k.mods.is_empty() || k.mods == Mods::SHIFT => {
                            if now - st.typed_at > 1.0 {
                                st.typed.clear();
                            }
                            st.typed_at = now;
                            st.typed.push(c);
                            let find =
                                |s: &str| (0..rows.len()).find(|i| selectable(*i) && rows[*i].item.text.to_lowercase().starts_with(s));
                            let one = st.typed.chars().last().map(String::from).unwrap_or_default();
                            if let Some(i) = find(&st.typed).or_else(|| find(&one)) {
                                st.hi = Some(i);
                            }
                        }
                        _ => used = false,
                    }
                    if used {
                        ui.input.take(k.mods, k.key);
                        (st.keyboard, st.touched) = (true, true);
                        if let Some(i) = st.hi {
                            st.scroll = show(i, st.scroll);
                        }
                    }
                }
                if let Some(s) = ui.input.take_text() {
                    // Non-Latin type-ahead.
                    if let Some(i) = (0..rows.len()).find(|i| selectable(*i) && rows[*i].item.text.starts_with(s.as_str())) {
                        st.hi = Some(i);
                        (st.keyboard, st.touched) = (true, true);
                        st.scroll = show(i, st.scroll);
                    }
                }
            }
            // Submenus open after a moment.
            if let Some(i) = st.hi {
                if rows[i].item.sub.is_some() && st.open_sub != Some(i) && !st.keyboard {
                    let left = 0.12 - (now - st.sub_at);
                    if left <= 0.0 { open_sub(ui, id, &mut st, i) } else { ui.repaint_after(left as f32 + 0.001) }
                } else if rows[i].item.sub.is_none() && st.open_sub.is_some() && !st.keyboard {
                    let s = st.open_sub.take().unwrap();
                    ui.close_popup(id.child(s));
                }
            }
            if st.open_sub.is_some_and(|s| !ui.popup_open(id.child(s))) {
                st.open_sub = None;
                // Esc or ← closed it: it stays closed under a pointer that rests, and the next Esc closes this one (C-13)
                st.keyboard = true;
            }
            if let Some(r) = st.hi.filter(|_| deepest && st.touched).map(|i| &rows[i].item).filter(|r| r.sub.is_none() && r.reason.is_none()) {
                ui.m.lit = (ui.frame_no(), r.id.clone());
            }
            // Press and release. The second press of the double click that opened it is none.
            if over_menu && ui.input.pressed.is_some_and(|x| x.1 < 2 || st.travelled) {
                st.armed = true;
            }
            let release = ui.input.released.is_some() && over_menu && (st.armed || st.travelled) && window(st.scroll).contains(p);
            // Paint.
            let seen = window(st.scroll);
            ui.draw.push_clip(seen);
            // (the keys are the menu's: what is lit in it has them)
            let keys = deepest;
            for (i, r) in rows.iter().enumerate() {
                let rr = row_rect(i, st.scroll);
                if rr.b() < seen.y || rr.y > seen.b() {
                    continue;
                }
                let it = &r.item;
                match it.kind {
                    MenuKind::Separator => {
                        let c = ui.surface().line;
                        ui.draw.hline(rr.x, rr.cy(), rr.w, c);
                        continue;
                    }
                    MenuKind::Title => {
                        ui.draw.text_in(rect(rr.x + 8.0, rr.y, rr.w - 16.0, rr.h), &it.text, T10, t.text_3, Align::Left);
                        ui.node(id.child(("title", i)), ("title", i), rr, Role::Text, &it.text, |_| {});
                        continue;
                    }
                    MenuKind::Labels => {
                        if let Some(s) = label_grid(ui, rr, release) {
                            result = Some((s, false));
                        }
                        continue;
                    }
                    MenuKind::Object => {
                        let mut x = rr.inset2(8.0, 0.0);
                        let kw = ui.draw.text.width(&it.id, T10).ceil();
                        let k = x.cut_l(kw);
                        ui.draw.text_in(k, &it.id, T10, t.text_3, Align::Left);
                        x.cut_l(6.0);
                        let aw = ui.draw.text.width(&it.note, T10).ceil().min(x.w * 0.5);
                        let a = x.cut_r(aw);
                        ui.draw.text_elided(a, &it.note, T10, t.text_3, Align::Right, Elide::Middle);
                        x.cut_r(8.0);
                        ui.draw.text_elided(x, &it.text, T11.weight(600), t.text_1, Align::Left, Elide::Middle);
                        let c = ui.surface().line;
                        ui.draw.hline(rr.x, rr.b() - ui.draw.hair(), rr.w, c);
                        let (kind, note) = (it.id.clone(), it.note.clone());
                        ui.node(id.child("whose"), "whose", rr, Role::Text, format!("{kind} {}", it.text).trim(), |n| {
                            n.value(note);
                        });
                        continue;
                    }
                    MenuKind::Item => {}
                }
                let hi = st.hi == Some(i) || st.open_sub == Some(i);
                let dis = it.reason.is_some();
                if hi && !dis {
                    ui.draw.rrect(rr, R3, t.bg_hover);
                }
                let pro = hi && !dis;
                let ink = if dis {
                    t.text_4
                } else if it.destructive {
                    t.err
                } else {
                    t.promote_if(t.text_1, pro)
                };
                let ic = rect(rr.x + 4.0, rr.y, 14.0, rr.h);
                if it.checked == Some(true) {
                    ui.draw.icon(ic, "check", 12.0, if dis { t.text_4 } else { t.promote_if(t.accent, pro) });
                } else if let Some(l) = it.swatch {
                    ui.draw.rrect(rect(ic.cx() - 5.0, ic.cy() - 5.0, 10.0, 10.0), R2, l.chip(t));
                } else if !it.icon.is_empty() {
                    ui.draw.icon(
                        ic,
                        &it.icon,
                        14.0,
                        if dis {
                            t.text_4
                        } else if it.destructive {
                            t.err
                        } else {
                            t.promote_if(t.text_2, pro)
                        },
                    );
                }
                let mut x = rect(rr.x + 22.0, rr.y, rr.w - 22.0 - 8.0, rr.h);
                if it.sub.is_some() {
                    let c = x.cut_r(10.0);
                    ui.draw.icon(c, "chevron_right", 10.0, if dis { t.text_4 } else { t.promote_if(t.text_3, pro) });
                }
                if let Some(s) = &it.shortcut {
                    let l = s.label();
                    let sw = ui.draw.text.width(&l, T11).ceil();
                    let c = x.cut_r(sw);
                    ui.draw.text_in(c, &l, T11, if dis { t.text_4 } else { t.promote_if(t.text_3, pro) }, Align::Right);
                    x.cut_r(12.0);
                }
                if let Some(c) = &it.curve {
                    let g = x.cut_r(CURVE.0).centered(CURVE.0, CURVE.1);
                    ui.draw_curve(g, c, if dis { t.text_4 } else { t.promote_if(t.text_3, pro) }, pro && st.touched);
                    x.cut_r(12.0);
                }
                ui.draw.text_in(x, &it.text, T11, ink, Align::Left);
                let iid = id.child(("item", i));
                if dis && ui.over(rr) {
                    let mut fake = Response::new(iid, rr);
                    fake.hovered = true;
                    let why = it.reason.clone();
                    ui.tooltip(&fake, &it.text, None, why.as_deref());
                }
                let (cmd, sc, why) = (it.cmd, it.shortcut, it.reason.clone());
                ui.node(iid, it.id.as_str(), rr, Role::MenuItem, &it.text, |n| {
                    n.flag(Flags::CHECKED, it.checked == Some(true)).flag(Flags::UNAVAILABLE, dis).flag(Flags::SELECTED, hi).flag(Flags::FOCUSED, keys && hi);
                    n.reason = why.unwrap_or_default();
                    n.shortcut = sc.map_or(String::new(), |s| s.label());
                    if cmd {
                        n.command = it.id.clone();
                    }
                });
                if release && rr.contains(p) && !dis {
                    if it.sub.is_some() {
                        open_sub(ui, id, &mut st, i);
                    } else {
                        st.picked = Some(i);
                        result = Some((it.id.clone(), it.cmd && !it.local));
                    }
                }
            }
            ui.draw.pop_clip();
            if max_scroll > 0.0 {
                let c = t.text_3;
                let (up, down) = arrows(st.scroll);
                if up {
                    ui.draw.icon(rect(inner.x, area.y, inner.w, ARROW), "chevron_up", 10.0, c);
                }
                if down {
                    ui.draw.icon(rect(inner.x, area.b() - ARROW, inner.w, ARROW), "chevron_down", 10.0, c);
                }
            }
            // Submenu.
            let open = st.open_sub;
            let scroll = st.scroll;
            *ui.state::<MenuState>(id) = st;
            if let Some(i) = open {
                if let Some(sub) = &rows[i].item.sub {
                    let rr = row_rect(i, scroll);
                    let a = rect(rr.x - 4.0, rr.y - 4.0, rr.w + 8.0, rr.h);
                    if let Some(x) = ui.menu_level(id.child(i), a, Side::Right, 0.0, sub, &rows[i].item.text) {
                        result = Some(x);
                    }
                }
            }
        });
        result
    }
}
fn open_sub(ui: &mut Ui, id: Id, st: &mut MenuState, i: usize) {
    st.open_sub = Some(i);
    let sid = id.child(i);
    if !ui.popup_open(sid) {
        ui.open_popup_ex(sid, Id::NONE, true);
        // the way here was a motion
        *ui.state::<MenuState>(sid) = MenuState { travelled: true, ..Default::default() };
    }
}
/// Is p inside the triangle from `a` to the near vertical edge of `r`?
fn in_triangle(p: Vec2, a: Vec2, r: Rect) -> bool {
    let x = if a.x < r.x { r.x } else { r.r() };
    let (b, c) = (vec2(x, r.y - 8.0), vec2(x, r.b() + 8.0));
    let s = |p: Vec2, q: Vec2, r: Vec2| (p.x - r.x) * (q.y - r.y) - (q.x - r.x) * (p.y - r.y);
    let (d1, d2, d3) = (s(p, a, b), s(p, b, c), s(p, c, a));
    !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
}
fn label_grid(ui: &mut Ui, r: Rect, release: bool) -> Option<String> {
    let t = ui.theme;
    let mut out = None;
    for (i, l) in LABELS.iter().enumerate() {
        let c = rect(r.x + 8.0 + (i % 4) as f32 * 24.0, r.y + 2.0 + (i / 4) as f32 * 24.0, 20.0, 20.0);
        let over = ui.over(c);
        ui.draw.rrect(c, R3, l.chip(t));
        if over {
            ui.draw.stroke(c.inset(-2.0), R3 + 2.0, 1.0, t.line_strong);
            let mut f = Response::new(Id::new(("lab", i)), c);
            f.hovered = true;
            ui.tooltip(&f, crate::i18n::pick(l.en, l.zh), None, None);
        }
        ui.node(Id::new(("lab", i)), ("label", l.id), c, Role::MenuItem, crate::i18n::pick(l.en, l.zh), |_| {});
        if over && release {
            out = Some(format!("label.{}", l.id));
        }
    }
    let n = rect(r.x, r.b() - ITEM_H, r.w, ITEM_H);
    let over = ui.over(n);
    if over {
        ui.draw.rrect(n, R3, t.bg_hover);
    }
    let s = tr("ui.none");
    ui.draw.text_in(rect(n.x + 22.0, n.y, n.w - 30.0, n.h), s.text, T11, t.text_1, Align::Left);
    ui.node(Id::new("lab-none"), "label.none", n, Role::MenuItem, s.text, |_| {});
    if over && release {
        out = Some("label.none".into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn safe_triangle() {
        let r = rect(100.0, 0.0, 80.0, 100.0);
        assert!(in_triangle(vec2(90.0, 50.0), vec2(50.0, 20.0), r));
        assert!(!in_triangle(vec2(50.0, 90.0), vec2(50.0, 20.0), r));
    }
}
