//! Dropdowns, fields with suggestions, and fuzzy matching (C-09).
use super::menu::{ITEM_H, MenuState};
use super::*;
use crate::color::Color;
use crate::core::{Key, Mods, PopupOpts, RectExt, Sense, Side};
use crate::i18n::tr;
use crate::render::Align;
use crate::text::Elide;
use crate::theme::*;
use pn_base::{Rect, Vec2, rect, vec2};

/// Text field with suggestions: free text, or one of the choices from its menu.
pub struct ComboField<'a> {
    cap: Caption<'a>,
    items: &'a [Choice<'a>],
    invalid: Option<&'a str>,
    a: Attr<'a>,
}
crate::attrs!(ComboField);
impl<'a> ComboField<'a> {
    pub fn new(cap: impl Into<Caption<'a>>, items: &'a [Choice<'a>]) -> Self {
        ComboField { cap: cap.into(), items, invalid: None, a: Attr::default() }
    }
    /// Why the text is not accepted.
    pub fn invalid(mut self, e: Option<&'a str>) -> Self {
        self.invalid = e;
        self
    }
    pub fn show(self, ui: &mut Ui, text: &mut String) -> Response {
        let r = ui.place(self.a.place, 160.0, dim::CTL);
        let r = ui.draw.snap_rect(r);
        let key = self.a.key.unwrap_or(self.cap.key);
        let mut o = TextField::new(Caption::keyed(key, self.cap.text))
            .invalid(self.invalid)
            .unavailable(self.a.reason)
            .tip(self.a.tip)
            .pad_right(22.0)
            .at(r)
            .show(ui, text);
        ui.scope((key, "menu"), |ui| {
            let mut b = IconButton::new("chevron_down", Caption::keyed("choices", tr("ui.choices").text))
                .small()
                .unavailable(self.a.reason)
                .at(rect(r.r() - 22.0, r.y + 1.0, 20.0, 20.0))
                .show(ui);
            b.rect = r; // the menu belongs to the whole field
            let at = self.items.iter().position(|c| c.text == text.as_str());
            if let Some(k) = ui.menu_button(&b, || Menu::choices(self.items, at)) {
                if let Some(c) = self.items.iter().find(|c| c.key == k) {
                    *text = c.text.into();
                    o.edit();
                    ui.relayout();
                }
            }
        });
        o
    }
}

impl Ui {
    /// The name of a dropdown that is no parameter's, drawn before it: a press gives it the keyboard (Return and arrows open it), a double-click
    /// opens it (G-27). `list` is the area in which it stands.
    pub fn name_of_list(&mut self, name: Rect, list: Rect) {
        let id = self.make_id(("list.name", list.x as i32));
        let o = self.interact(name, id, Sense::CLICK);
        if o.pressed || o.double_clicked {
            self.m.named_list = Some((list, o.double_clicked));
            self.relayout();
        }
    }
}
/// Dropdown (C-09). Optionally searchable; hovering previews.
pub struct Dropdown<'a> {
    cap: Caption<'a>,
    items: &'a [Choice<'a>],
    mixed: bool,
    search: bool,
    bare: bool,
    a: Attr<'a>,
}
crate::attrs!(Dropdown);
/// What an open menu began with. The caller may give another index while it previews; the place of the menu, the marked row, the name on
/// the control and what counts as a change come from here.
#[derive(Copy, Clone, Default)]
struct Opened {
    index: usize,
    mixed: bool,
    anchor: Rect,
    /// The control had the keyboard and gets it back.
    back: bool,
}
/// The list with a search field.
#[derive(Default)]
struct DropState {
    filter: String,
    hi: usize,
    scroll: f32,
    fresh: bool,
    /// The highlight was moved by keys or by typing, not by the pointer.
    keys: bool,
    /// The pointer has moved over the list (G-81), and has been away from where it opened.
    moved: bool,
    travelled: bool,
    from: Vec2,
}
impl<'a> Dropdown<'a> {
    pub fn new(cap: impl Into<Caption<'a>>, items: &'a [Choice<'a>]) -> Self {
        Dropdown { cap: cap.into(), items, mixed: false, search: false, bare: false, a: Attr::default() }
    }
    pub fn mixed(mut self, on: bool) -> Self {
        self.mixed = on;
        self
    }
    /// Adds a search field; use for more than about 15 entries.
    pub fn searchable(mut self) -> Self {
        self.search = true;
        self
    }
    /// Ghost look for headers and strips.
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }
    /// `changed` when an entry was chosen that is not the current one, or any entry of a mixed value; `index` is then the entry.
    pub fn show(self, ui: &mut Ui, index: &mut usize) -> Response {
        self.show_preview(ui, index, &mut None)
    }
    /// `preview` is the entry to show while the menu is open (apply it without committing, restore when None): the one the pointer moved
    /// to or keys highlighted. It may come back as `index`.
    pub fn show_preview(self, ui: &mut Ui, index: &mut usize, preview: &mut Option<usize>) -> Response {
        let t = ui.theme;
        *preview = None;
        let widest = self.items.iter().map(|c| ui.draw.text.width(c.text, T11)).fold(40f32, f32::max);
        let (r, id) = ui.begin_ctl(&self.a, self.cap.key, (widest + 8.0 + 6.0 + 12.0 + 8.0).ceil().min(260.0), dim::CTL);
        // However little room there is, it can be seen and pressed (C-09: at least 56 where the panel has it).
        let room = ui.draw.clip_rect().r() - r.x;
        let r = if r.w < 56.0 { rect(r.x, r.y, 56f32.min(room).max(22.0).max(r.w), r.h) } else { r };
        let mut o = ui.interact(r, id, Sense::BUTTON);
        let pid = id.child("menu");
        let open = ui.popup_open(pid);
        let own = Opened { index: *index, mixed: self.mixed, anchor: r, back: ui.has_focus(id) };
        if !open && ui.state_ref::<Opened>(pid).is_some_and(|o| o.back) {
            ui.state::<Opened>(pid).back = false;
            if ui.input.pressed.is_none() {
                ui.set_focus(id, true);
            }
        }
        let began = if open { ui.state_ref::<Opened>(pid).copied().unwrap_or(own) } else { own };
        let cur = self.items.get(began.index);
        let text = if began.mixed { tr("ui.mixed").text } else { cur.map_or("", |c| c.text) };
        let icon = cur.map_or("", |c| c.icon);
        let hv = if o.unavailable { 0.0 } else { ui.hover(id, o.hovered) };
        let sf = ui.surface();
        let fill = if o.unavailable {
            if self.bare { Color::CLEAR } else { sf.off }
        } else if open {
            t.bg_on
        } else if o.held && o.hovered {
            t.bg_pressed
        } else if self.bare {
            sf.hover.alpha(hv)
        } else {
            sf.control.mix(sf.hover, hv)
        };
        ui.draw.rrect(r, R3, fill);
        if !o.unavailable {
            ui.rest_outline(r, R3);
        }
        let mut c = r.inset2(8.0f32.min((r.w - 12.0) * 0.5), 0.0);
        let chev = c.cut_r(12.0);
        ui.draw.icon(chev, "updown", 12.0, if o.unavailable { t.text_4 } else { t.promote_if(t.text_3, hv > 0.5 || open) });
        c.cut_r(4.0);
        if !icon.is_empty() && !began.mixed && c.w >= 14.0 {
            let i = c.cut_l(14.0);
            ui.draw.icon(i, icon, 14.0, if o.unavailable { t.text_4 } else { t.text_2 });
            c.cut_l(6.0);
        }
        let ink = if o.unavailable {
            t.text_4
        } else if began.mixed {
            t.text_2
        } else {
            t.text_1
        };
        if c.w >= 8.0 {
            ui.draw.text_in(c, text, T11, ink, Align::Left);
        }
        // Arrow keys open it with the next entry highlighted: what they move is the choice with Return (C-09).
        let step = if !o.focused || open || o.unavailable {
            0
        } else if ui.input.take(Mods::NONE, Key::Up) {
            -1
        } else if ui.input.take(Mods::NONE, Key::Down) {
            1
        } else {
            0
        };
        let toggle = o.pressed || (o.clicked && !o.released);
        let mut asked = ui.list_asked(id).filter(|_| !open);
        if let Some((_, opens)) = ui.m.named_list.take_if(|n| n.0.contains(r.center())) {
            if !o.unavailable {
                ui.set_focus(id, true);
                asked = asked.or(opens.then_some(0));
            }
        }
        if (toggle || step != 0 || asked.is_some()) && !o.unavailable {
            if open { ui.close_popup(pid) } else { self.open(ui, pid, id, own, asked.unwrap_or(step)) }
        }
        let mut pick = None;
        if ui.popup_open(pid) {
            let began = *ui.state::<Opened>(pid);
            if self.search {
                pick = self.search_popup(ui, pid, o.released, began, preview);
            } else {
                let menu = Menu::choices(self.items, (!began.mixed).then_some(began.index));
                if ui.choice_popup(pid, began.anchor, began.anchor.w, &menu) {
                    pick = ui.state::<MenuState>(pid).picked;
                }
                *preview = ui.state_ref::<MenuState>(pid).filter(|s| s.touched).and_then(|s| s.hi).filter(|_| ui.popup_open(pid));
            }
            // A preview that is still applied counts as a change too: what was chosen is what is left.
            if let Some(p) = pick.filter(|p| began.mixed || *p != began.index || *p != *index) {
                *index = p;
                o.edit();
            }
        }
        let val = text.to_string();
        let a = Attr { tip: self.a.tip, ..self.a };
        ui.end_ctl(&a, &o, self.cap.key, self.cap.text, Role::Dropdown, false, |n| {
            n.value(val).flag(Flags::MIXED, began.mixed).flag(Flags::EXPANDED, open);
        });
        o
    }
    /// Opens the menu with the current entry highlighted, or the one a key goes to from there.
    fn open(&self, ui: &mut Ui, pid: Id, id: Id, own: Opened, step: i32) {
        let free = |i: &usize| self.items[*i].reason.is_none();
        let n = self.items.len();
        let next = match step {
            1 => (own.index + 1..n).find(free),
            -1 => (0..own.index.min(n)).rev().find(free),
            _ => None,
        };
        let hi = next.unwrap_or(own.index);
        if self.search {
            // a list like any other: a press beside it only closes it
            ui.open_popup_ex(pid, id, true);
            *ui.state::<Opened>(pid) = own;
            let from = ui.input.mouse;
            *ui.state::<DropState>(pid) = DropState { hi, fresh: true, keys: step != 0, from, ..Default::default() };
            return;
        }
        // The current entry covers the control.
        let r = own.anchor;
        let anchor = rect(r.x - 14.0, r.y - 4.0 - own.index as f32 * ITEM_H, r.w + 14.0, 0.0);
        ui.open_menu_at(pid, id, anchor);
        *ui.state::<Opened>(pid) = Opened { anchor, ..own };
        let st = ui.state::<MenuState>(pid);
        st.hi = (!own.mixed || step != 0).then_some(hi).filter(|i| *i < n && free(i));
        (st.keyboard, st.touched, st.over) = (true, step != 0, Some(own.index).filter(|i| *i < n));
    }
    fn search_popup(&self, ui: &mut Ui, pid: Id, released: bool, began: Opened, preview: &mut Option<usize>) -> Option<usize> {
        let t = ui.theme;
        let mut pick = None;
        let w = began.anchor.w.max(220.0);
        let o =
            PopupOpts::new(began.anchor, w).pad(4.0).height((self.items.len() as f32 * ITEM_H + 34.0).clamp(80.0, 320.0)).gap(2.0).still();
        ui.popup(pid, &o, |ui| {
            let mut a = ui.area();
            let head = a.cut_t(dim::CTL);
            a.cut_t(4.0);
            let mut st = ui.remove_state::<DropState>(pid).unwrap_or_default();
            let fid = ui.id_of("filter");
            if st.fresh {
                ui.set_focus(fid, false);
                st.fresh = false;
                st.scroll = began.index as f32 * ITEM_H - a.h * 0.5;
            }
            let p = ui.input.mouse;
            st.travelled |= (p - st.from).len() > 6.0;
            // Arrows and Return act on the list while the field has focus.
            let list: Vec<usize> = (0..self.items.len()).filter(|i| fuzzy(&st.filter, self.items[*i].text).is_some()).collect();
            let pos = list.iter().position(|i| *i == st.hi);
            let free = |i: usize| self.items[i].reason.is_none();
            let next = if ui.input.take(Mods::NONE, Key::Down) {
                Some(pos.map_or(0..list.len(), |p| p + 1..list.len()).find(|n| free(list[*n])))
            } else if ui.input.take(Mods::NONE, Key::Up) {
                Some((0..pos.unwrap_or(0)).rev().find(|n| free(list[*n])))
            } else {
                None
            };
            if let Some(n) = next {
                st.keys = true;
                if let Some(n) = n {
                    st.hi = list[n];
                    let y = n as f32 * ITEM_H;
                    st.scroll = st.scroll.clamp(y + ITEM_H - a.h, y);
                }
            }
            let enter = ui.input.take(Mods::NONE, Key::Enter);
            let f = SearchField::new("filter").at(head).show(ui, &mut st.filter);
            if f.changed {
                st.scroll = 0.0;
                st.keys = true;
                if let Some(b) = self.best(&st.filter) {
                    st.hi = b;
                }
            }
            let list: Vec<usize> = (0..self.items.len()).filter(|i| fuzzy(&st.filter, self.items[*i].text).is_some()).collect();
            if enter && list.contains(&st.hi) && free(st.hi) {
                pick = Some(st.hi);
            }
            let max = (list.len() as f32 * ITEM_H - a.h).max(0.0);
            let over_list = ui.over(a);
            let was = st.scroll;
            if over_list {
                if let Some(s) = ui.input.scroll {
                    st.scroll -= s.delta.y;
                }
            }
            st.scroll = st.scroll.clamp(0.0, max);
            if over_list && st.scroll != was {
                ui.moved();
            }
            let moved = over_list && (ui.input.delta != vec2(0.0, 0.0) || ui.input.scroll.is_some() && st.scroll != was);
            st.moved |= moved;
            // the release of a drag that began on the control
            let dropped = released && st.travelled;
            let mut under = false;
            ui.draw.push_clip(a);
            if list.is_empty() {
                ui.draw.text_in(a.top_strip(40.0), tr("ui.no_results").text, T11, t.text_3, Align::Center);
            }
            for (n, i) in list.iter().enumerate() {
                let rr = rect(a.x, a.y + n as f32 * ITEM_H - st.scroll, a.w, ITEM_H);
                if rr.b() < a.y || rr.y > a.b() {
                    continue;
                }
                let c = &self.items[*i];
                let (over, ok) = (ui.over(rr), c.reason.is_none());
                if over && moved && ok {
                    (st.hi, st.keys) = (*i, false);
                }
                under |= over && st.hi == *i;
                let hi = st.hi == *i;
                if hi && ok {
                    ui.draw.rrect(rr, R3, t.bg_hover);
                }
                let ic = rect(rr.x + 4.0, rr.y, 14.0, rr.h);
                let marked = *i == began.index && !began.mixed;
                if marked {
                    ui.draw.icon(ic, "check", 12.0, t.accent);
                } else if !c.icon.is_empty() {
                    ui.draw.icon(ic, c.icon, 14.0, t.text_2);
                }
                let mut x = rect(rr.x + 22.0, rr.y, rr.w - 30.0, rr.h);
                if !c.curve.is_empty() {
                    let g = x.cut_r(CURVE.0).centered(CURVE.0, CURVE.1);
                    ui.draw_curve(g, c.curve, t.promote_if(t.text_3, hi), hi && (st.moved || st.keys));
                    x.cut_r(8.0);
                }
                if !c.sub.is_empty() {
                    let sw = ui.draw.text.width(c.sub, T11).ceil().min(x.w * 0.5);
                    let s = x.cut_r(sw);
                    ui.draw.text_in(s, c.sub, T11, t.promote_if(t.text_3, hi), Align::Right);
                    x.cut_r(8.0);
                }
                ui.draw.text_elided(x, c.text, T11, if ok { t.text_1 } else { t.text_4 }, Align::Left, Elide::End);
                let iid = pid.child(("opt", *i));
                let ro = ui.interact(rr, iid, Sense::CLICK);
                ui.node(iid, c.key, rr, Role::MenuItem, c.text, |nd| {
                    nd.flag(Flags::SELECTED, hi).flag(Flags::CHECKED, marked).flag(Flags::UNAVAILABLE, !ok);
                    nd.reason = c.reason.unwrap_or_default().into();
                });
                // the second press of the double click that opened it is none
                if (ro.clicked && (ro.clicks < 2 || st.travelled) || dropped && over) && ok {
                    pick = Some(*i);
                }
            }
            ui.draw.pop_clip();
            let mut pos = st.scroll as f64;
            if ui.scroll_thumb(pid.child("sy"), a, true, list.len() as f64 * ITEM_H as f64, a.h as f64, &mut pos, true) {
                st.scroll = pos as f32;
                ui.relayout();
            }
            *preview = (if st.keys { list.contains(&st.hi) } else { st.moved && under }).then_some(st.hi).filter(|i| free(*i));
            *ui.state::<DropState>(pid) = st;
        });
        if pick.is_some() {
            *preview = None;
            ui.close_popup(pid);
            ui.set_focus(Id::NONE, false);
        }
        pick
    }
    fn best(&self, f: &str) -> Option<usize> {
        (0..self.items.len())
            .filter_map(|i| fuzzy(f, self.items[i].text).map(|s| (s, i)))
            .max_by_key(|x| (x.0, std::cmp::Reverse(x.1)))
            .map(|x| x.1)
    }
}
/// Fuzzy match: all characters of `q` in order (case-insensitive). Higher is better; None = no match.
pub fn fuzzy(q: &str, s: &str) -> Option<i32> {
    let q: Vec<char> = q.trim().to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    if q.is_empty() {
        return Some(0);
    }
    let t: Vec<char> = s.chars().collect();
    let l: Vec<char> = s.to_lowercase().chars().collect();
    if l.len() != t.len() {
        return s.to_lowercase().contains(&q.iter().collect::<String>()).then_some(10);
    }
    let (mut score, mut i, mut last) = (0, 0, usize::MAX);
    for (k, c) in l.iter().enumerate() {
        if i < q.len() && *c == q[i] {
            let start = k == 0 || !t[k - 1].is_alphanumeric() || (t[k].is_uppercase() && t[k - 1].is_lowercase());
            score += if last != usize::MAX && last + 1 == k { 8 } else { 1 } + if start { 6 } else { 0 };
            if k == i {
                score += 2;
            }
            last = k;
            i += 1;
        }
    }
    (i == q.len()).then_some(score * 4 - (l.len() as i32 - q.len() as i32).min(40) / 4)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fuzzy_matching() {
        assert!(fuzzy("mcc", "Make compound clip").is_some());
        assert!(fuzzy("xyz", "Make compound clip").is_none());
        assert!(fuzzy("blade", "Blade") > fuzzy("blade", "Best land available depot emergency"));
        assert!(fuzzy("分", "分割").is_some());
        assert_eq!(fuzzy("", "x"), Some(0));
    }
}
