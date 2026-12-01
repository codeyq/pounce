//! Sections and rows of the Inspector (C-25): parameters in their groups, facts, buttons. Only what is in view is built; search, the filter
//! "modified" and the tabs decide what is listed.
use crate::params::{Params, is_group_switch, pins};
use crate::session::Session;
use pn_ui::prelude::*;

/// Filter tabs (C-25).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    All,
    Video,
    Audio,
    Nodes,
    Metadata,
}
pub const TABS: [Tab; 5] = [Tab::All, Tab::Video, Tab::Audio, Tab::Nodes, Tab::Metadata];

/// What a section is.
#[derive(Default, Clone, Copy)]
pub struct Head<'a> {
    /// Stable key: scope of the rows and memory of the open state.
    pub key: &'a str,
    pub title: &'a str,
    pub icon: &'a str,
    pub note: &'a str,
    /// Address of the object or group it stands for.
    pub addr: &'a str,
    /// Kind of the object when the section is one.
    pub kind: &'a str,
    pub closed: bool,
    pub depth: u8,
    pub enable: Option<bool>,
    pub modified: bool,
}
impl<'a> Head<'a> {
    pub fn new(key: &'a str) -> Head<'a> {
        Head { key, ..Default::default() }
    }
    pub fn closed(self) -> Head<'a> {
        Head { closed: true, ..self }
    }
}
/// What happened on a section header.
pub struct HeadOut {
    pub open: bool,
    pub toggled: bool,
    pub reset: bool,
    pub resp: Response,
}
/// One pass over the contents of the Inspector.
pub struct Grid {
    pub tab: Tab,
    pub find: String,
    pub modified: bool,
    /// Rows listed so far, for "No matches".
    pub shown: usize,
    /// Address to bring into view.
    pub reveal: Option<String>,
    /// Where the pinned rows are.
    pub pins_rect: Rect,
    /// Nothing can be changed, and why.
    pub reason: Option<String>,
    /// A dragged effect is over a place of its own.
    pub over_fx: bool,
    keys: Vec<String>,
}
/// Sections that were on screen last, for "open all".
pub fn known(ui: &mut Ui) -> Vec<String> {
    ui.state::<Vec<String>>(Id::new("inspector.keys")).clone()
}
pub fn remember(ui: &mut Ui, g: &Grid) {
    let k = ui.state::<Vec<String>>(Id::new("inspector.keys"));
    if *k != g.keys {
        k.clone_from(&g.keys);
    }
}
impl Grid {
    pub fn new(tab: Tab, find: &str, modified: bool, reveal: Option<String>) -> Grid {
        Grid { tab, find: find.into(), modified, shown: 0, reveal, pins_rect: Rect::default(), reason: None, over_fx: false, keys: vec![] }
    }
    /// Does this tab list things of that kind? Searching looks everywhere.
    pub fn on(&self, t: Tab) -> bool {
        self.tab == Tab::All || self.tab == t || !self.find.is_empty()
    }
    /// A text is what is being searched for.
    pub fn hit(&self, name: &str) -> bool {
        self.find.is_empty() || fuzzy(&self.find, name).is_some()
    }
    /// Rows without a value of their own (facts, buttons) are listed unless only modified parameters are wanted.
    pub fn plain(&self, name: &str) -> bool {
        !self.modified && self.hit(name)
    }
    fn lists(&self, p: &Params, i: usize) -> bool {
        (self.find.is_empty() || fuzzy(&self.find, p.desc(i).name).is_some() || p.def(i).id.contains(self.find.as_str())) && (!self.modified || p.is_modified(i))
    }
    /// Rows of a group that are listed now.
    pub fn rows(&self, p: &Params, group: &str, skip: &[&str]) -> Vec<usize> {
        p.of_group(group).into_iter().filter(|i| !is_group_switch(p.def(*i)) && !skip.contains(&p.def(*i).id) && self.lists(p, *i)).collect()
    }
    /// Is a section open? Everything is while searching.
    pub fn is_open(&self, ui: &Ui, key: &str, closed: bool) -> bool {
        !self.find.is_empty() || self.modified || ui.persist.bool(&format!("section/{key}")).unwrap_or(!closed)
    }
    /// The subject is inside this address: its section opens.
    fn holds(&self, addr: &str) -> bool {
        !addr.is_empty() && self.reveal.as_ref().is_some_and(|a| a.len() > addr.len() && a.starts_with(addr) && matches!(a.as_bytes()[addr.len()], b'.' | b'[' | b'@'))
    }
    /// Section header. Its menu is the menu of the object it stands for (G-24). `inside`: something in it is to be brought into view.
    pub fn head(&mut self, ui: &mut Ui, h: &Head, inside: bool) -> HeadOut {
        self.keys.push(h.key.to_string());
        if (inside || self.holds(h.addr)) && !self.is_open(ui, h.key, h.closed) {
            ui.persist.set_bool(&format!("section/{}", h.key), true);
        }
        let o = Section::new(Caption::keyed(h.key, h.title))
            .addr(h.addr)
            .enable(h.enable)
            .modified(h.modified)
            .persist(h.key)
            .closed(h.closed)
            .depth(h.depth)
            .icon(h.icon)
            .note(h.note)
            .show(ui);
        if !h.addr.is_empty() && self.reveal.as_deref() == Some(h.addr) {
            ui.reveal(o.resp.rect);
            self.reveal = None;
        }
        if !h.addr.is_empty() {
            let id = o.resp.id.child("ctx");
            if o.resp.right_clicked {
                ui.open_context_menu(id);
            }
            let kind = if h.kind.is_empty() { tr("inspector.section").text } else { h.kind };
            let part = !h.kind.is_empty();
            let reset = if h.modified || part { Ok(()) } else { Err(tr("ui.is_default").text.to_string()) };
            let enable = h.enable.map(|_| ()).ok_or_else(|| tr("inspector.no_enable").text.to_string());
            let avail = |v: &str| -> Result<(), String> {
                match v {
                    "object.reset" => reset.clone(),
                    "object.enable" => enable.clone(),
                    _ if part => Ok(()),
                    _ => Err(tr("ui.not_for_param").text.into()),
                }
            };
            if let Some(v) = ui.context_menu_at(id, || Menu::object(kind, h.title, h.addr, &avail, Menu::new())) {
                ui.run(&v);
            }
        }
        HeadOut { open: o.open || !self.find.is_empty() || self.modified, toggled: o.toggled, reset: o.reset, resp: o.resp }
    }
    /// A group of parameters as a section; `extra` adds rows of its own below them.
    pub fn group(&mut self, ui: &mut Ui, s: &mut Session, p: &mut Params, group: &str, h: Head, skip: &[&str], extra: impl FnOnce(&mut Grid, &mut Ui, &mut Session, &mut Params)) {
        let rows = self.rows(p, group, skip);
        self.listed(ui, s, p, &[group], rows, h, extra);
    }
    /// A group with nothing but its parameters.
    pub fn plain_group(&mut self, ui: &mut Ui, s: &mut Session, p: &mut Params, group: &str, h: Head) {
        self.group(ui, s, p, group, h, &[], |_, _, _, _| {});
    }
    /// Several groups as one section, and a given list of rows.
    #[allow(clippy::too_many_arguments)]
    pub fn listed(&mut self, ui: &mut Ui, s: &mut Session, p: &mut Params, groups: &[&str], rows: Vec<usize>, h: Head, extra: impl FnOnce(&mut Grid, &mut Ui, &mut Session, &mut Params)) {
        let Some(group) = groups.first().copied().filter(|_| !rows.is_empty()) else { return };
        let addr = p.group_addr(group);
        let switch = p.group_enable(group);
        let on = match switch {
            Some(i) => p.value(i).v[0] > 0.5,
            None => !groups.iter().any(|g| p.group_off(g)),
        };
        // own properties (name, speed) are not taken out of the result
        let enable = (p.can_disable() || switch.is_some()).then_some(on);
        let title = if h.title.is_empty() { crate::params::group_name(group) } else { h.title };
        let inside = self.reveal.as_deref().is_some_and(|a| rows.iter().any(|i| on_row(p, *i, a)));
        let head = Head { title, addr: &addr, enable, modified: groups.iter().any(|g| p.modified(Some(g))), ..h };
        let o = self.head(ui, &head, inside);
        if o.toggled {
            match switch {
                Some(i) => p.act(i, ParamAct::Set { v: [!on as u8 as f32, 0.0, 0.0, 0.0], comps: 1, delta: None, phase: EditPhase::Once }),
                None => {
                    groups.iter().for_each(|g| p.enable_group(g, !on));
                    // (a group at its defaults has nothing that could be taken out of the result)
                    if !p.acting() {
                        s.say(ui, trf("inspector.nothing_off", &[("n", title)]));
                    }
                }
            }
        }
        if o.reset {
            groups.iter().for_each(|g| p.reset_group(g));
        }
        self.shown += rows.len();
        if !o.open {
            return;
        }
        // what is off is dim and works: an edit switches it on (`awake`)
        let off = switch.is_some() && !on;
        ui.push_scope(head.key);
        crate::audio::section::dimmed(ui, off, |ui| {
            for i in rows {
                self.row(ui, s, p, i, None);
            }
        });
        extra(self, ui, s, p);
        ui.space(6.0);
        ui.pop_scope();
    }
    /// One parameter row; rows out of view only take their place.
    pub fn row(&mut self, ui: &mut Ui, s: &mut Session, p: &mut Params, i: usize, off: Option<&'static str>) {
        let h = ui.param_height(&p.desc(i), &p.value(i));
        let r = ui.alloc_fill(h);
        self.row_at(ui, s, p, i, off, r);
        if let Some(n) = p.note(i) {
            // why an automatic value is what it is (G-89)
            let r = ui.alloc_fill(16.0);
            if ui.builds(r) {
                let t = ui.theme;
                let mut v = label_columns(r).1;
                v.h -= 2.0;
                let id = ui.make_id(("note", p.def(i).id));
                let o = ui.interact(v, id, Sense::HOVER);
                ui.draw.text_elided(v, n, T10, t.text_3, Align::Left, Elide::End);
                if ui.draw.text.width(n, T10) > v.w {
                    ui.tooltip(&o, n, None, None);
                }
                ui.node(id, ("note", p.def(i).id), v, Role::Text, n, |_| {});
            }
        }
    }
    pub fn row_at(&mut self, ui: &mut Ui, s: &mut Session, p: &mut Params, i: usize, off: Option<&'static str>, r: Rect) {
        if self.reveal.as_deref().is_some_and(|a| on_row(p, i, a)) {
            ui.reveal(r);
            self.reveal = None;
        }
        let subject = ui.subject() == p.addr(i);
        if !subject && !ui.builds(r) {
            ui.param_skip(p.addr(i));
            return;
        }
        if subject {
            super::why::remember_row(ui, r);
        }
        let hover = ui.over_free(r);
        let acts = {
            let d = p.desc(i);
            let mut v = p.value(i);
            if hover {
                v.why = p.why_text(i, s);
            }
            v.reason = v.reason.or(self.reason.as_deref()).or(off);
            ui.param_at(r, &d, &v, ParamLook::Row)
        };
        for a in acts {
            p.act(i, a);
        }
    }
    /// A fact: label and text that cannot be changed here.
    pub fn fact(&mut self, ui: &mut Ui, key: &str, name: &str, value: &str) {
        if value.is_empty() || !self.plain(name) && !self.plain(value) {
            return;
        }
        self.shown += 1;
        let t = ui.theme;
        let r = ui.alloc_fill(dim::ROW);
        if !ui.builds(r) {
            return;
        }
        let (lr, vr) = columns(r);
        let id = ui.make_id(key);
        let o = ui.interact(r, id, Sense::CLICK);
        ui.draw.text_elided(lr, name, T11, t.text_3, Align::Left, Elide::End);
        ui.draw.text_elided(vr, value, T11, t.text_2, Align::Left, Elide::Middle);
        if ui.draw.text.width(value, T11) > vr.w {
            ui.tooltip(&o, value, None, None);
        }
        if let Some(v) = ui.context_menu(&o, || Menu::new().item("copy", ui_copy())) {
            if v == "copy" {
                ui.plat.set_clipboard_text(value);
            }
        }
        ui.node(id, key, r, Role::Text, name, |n| {
            n.value(value);
        });
    }
    /// Buttons that run commands, in the column of the values.
    pub fn buttons(&mut self, ui: &mut Ui, ids: &[&str]) {
        if self.modified || !self.find.is_empty() && !ids.iter().any(|i| self.hit(&ui.cmds.label(i))) {
            return;
        }
        self.shown += 1;
        let mut r = ui.alloc_fill(28.0).inset2(dim::PAD, 3.0);
        for id in ids {
            let label = ui.cmds.label(id);
            let icon = ui.cmds.get(id).is_some_and(|d| !d.icon.is_empty());
            let w = (ui.draw.text.width(&label, T11.weight(500)).ceil() + 20.0 + if icon { 20.0 } else { 0.0 }).max(56.0);
            if r.w < 40.0 {
                break;
            }
            let b = r.cut_l(w.min(r.w));
            Button::cmd(id).at(b).show(ui);
            r.cut_l(8.0);
        }
    }
    /// A line of text under rows.
    pub fn hint(&mut self, ui: &mut Ui, text: &str, color: Color) {
        if self.modified || !self.find.is_empty() {
            return;
        }
        let r = ui.alloc_fill(20.0).inset2(dim::PAD, 0.0);
        ui.draw.text_elided(r, text, T10, color, Align::Left, Elide::End);
    }
}
/// The address is this row or a part of it (component, keyframe).
fn on_row(p: &Params, i: usize, addr: &str) -> bool {
    addr.split(['[', '@']).next() == Some(p.addr(i))
}
fn ui_copy() -> String {
    tr("ui.copy").text.to_string()
}
/// Label and value columns of a row (the same as the parameter component).
pub fn columns(r: Rect) -> (Rect, Rect) {
    label_columns(r)
}
/// A labelled place for a control that is not a parameter row.
pub fn labelled(ui: &mut Ui, r: Rect, name: &str) -> Rect {
    let v = named(ui, r, name);
    ui.name_of_list(columns(r).0, v);
    v
}
/// The same inside of the frame of a parameter, which has its own presses.
pub fn named(ui: &mut Ui, r: Rect, name: &str) -> Rect {
    let t = ui.theme;
    ui.draw.text_elided(columns(r).0, name, T11, t.text_2, Align::Left, Elide::End);
    // it ends where the numbers of the panel end
    ui.value_column(r)
}
/// The first section: second controls of pinned parameters (G-51).
pub fn pinned(g: &mut Grid, ui: &mut Ui, s: &mut Session, sets: &mut [&mut Params]) {
    let pins = pins::all(ui);
    let mut rows: Vec<(usize, usize)> = vec![];
    for (schema, id) in &pins {
        for (n, p) in sets.iter().enumerate() {
            if let Some(i) = (p.schema().id == schema).then(|| p.index(id)).flatten() {
                if g.lists(p, i) && !rows.contains(&(n, i)) {
                    rows.push((n, i));
                    break;
                }
            }
        }
    }
    if rows.is_empty() {
        return;
    }
    let o = g.head(ui, &Head { key: "pinned", title: tr("inspector.pinned").text, icon: "pin", ..Default::default() }, false);
    if o.open {
        ui.push_scope("pinned");
        // a pinned row is not the place the subject is brought to
        let reveal = g.reveal.take();
        for (n, i) in rows {
            ui.push_scope(n);
            let r = ui.avail().top_strip(dim::ROW);
            g.row(ui, s, sets[n], i, None);
            g.pins_rect = if g.pins_rect.w > 0.0 { g.pins_rect.union(&r) } else { r };
            ui.pop_scope();
        }
        g.reveal = reveal;
        ui.space(6.0);
        ui.pop_scope();
    }
}
