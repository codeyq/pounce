//! Property grid: an inspector generated from parameter descriptions (C-25).
use super::super::*;
use super::desc::*;
use crate::core::{EditPhase, RectExt, Sense};
use crate::i18n::tr;
use crate::render::Align;
use crate::text::Elide;
use crate::theme::*;
use pn_base::{rect, vec2};

const COME: &str = "section.come";
impl Ui {
    /// A section that is kept under this name opens and comes into view.
    pub fn bring_section(&mut self, persist: &str) {
        let key = format!("section/{persist}");
        self.persist.set_bool(&key, true);
        *self.state::<String>(Id::new(COME)) = key;
        self.relayout()
    }
}
/// Adapter from a model to the property grid.
pub trait ParamSource {
    fn count(&self) -> usize;
    /// Description of parameter i. Parameters of one group must be consecutive.
    fn desc(&self, i: usize) -> ParamDesc<'_>;
    fn value(&self, i: usize) -> ParamVal<'_>;
    fn act(&mut self, i: usize, act: ParamAct);
    /// A sentence under the row of parameter i, always seen: what it comes to. Empty: none.
    fn note(&self, _i: usize) -> &str {
        ""
    }
    /// Title of a group.
    fn group_name(&self, group: &str) -> String {
        group.into()
    }
    /// Address of a group (a section is an object).
    fn group_addr(&self, group: &str) -> String {
        format!("group:{group}")
    }
    /// Index of the bool parameter that enables a whole group.
    fn group_enable(&self, _group: &str) -> Option<usize> {
        None
    }
}
pub struct PropertyGrid<'a> {
    key: &'a str,
    filter: &'a str,
    modified_only: bool,
}
impl<'a> PropertyGrid<'a> {
    pub fn new(key: &'a str) -> Self {
        PropertyGrid { key, filter: "", modified_only: false }
    }
    /// Show only parameters whose name matches.
    pub fn filter(mut self, s: &'a str) -> Self {
        self.filter = s;
        self
    }
    pub fn modified_only(mut self, on: bool) -> Self {
        self.modified_only = on;
        self
    }
    pub fn show(self, ui: &mut Ui, src: &mut dyn ParamSource) {
        ui.push_scope(self.key);
        ui.gap(0.0);
        let n = src.count();
        let mut i = 0;
        while i < n {
            let group = src.desc(i).group.to_string();
            let mut end = i;
            while end < n && src.desc(end).group == group {
                end += 1;
            }
            let keep = |k: &usize| {
                let d = src.desc(*k);
                (self.filter.is_empty() || fuzzy(self.filter, d.name).is_some()) && (!self.modified_only || d.is_modified(&src.value(*k)))
            };
            let show: Vec<usize> = (i..end).filter(keep).collect();
            if !show.is_empty() {
                self.group(ui, src, &group, &show, i..end);
            }
            i = end;
        }
        ui.pop_scope();
    }
    fn group(&self, ui: &mut Ui, src: &mut dyn ParamSource, group: &str, show: &[usize], all: std::ops::Range<usize>) {
        let enable = src.group_enable(group);
        let mut open = true;
        let mut off = false;
        if !group.is_empty() {
            let (name, addr) = (src.group_name(group), src.group_addr(group));
            let modified = all.clone().filter(|k| Some(*k) != enable).any(|k| src.desc(k).is_modified(&src.value(k)));
            let on = enable.map(|k| src.value(k).v[0] > 0.5);
            off = on == Some(false);
            let o = Section::new(Caption::keyed(group, &name)).addr(&addr).enable(on).modified(modified).show(ui);
            open = o.open || !self.filter.is_empty();
            if let (Some(k), true) = (enable, o.toggled) {
                let v = !on.unwrap_or(true);
                src.act(k, ParamAct::Set { v: [v as u32 as f32, 0.0, 0.0, 0.0], comps: 1, delta: None, phase: EditPhase::Once });
            }
            if o.reset {
                for k in all.clone().filter(|k| Some(*k) != enable) {
                    src.act(k, ParamAct::Reset);
                }
            }
        }
        if !open {
            return;
        }
        ui.push_scope(("group", if group.is_empty() { "general" } else { group }));
        for k in show.iter().copied().filter(|k| Some(*k) != enable) {
            let acts = {
                let d = src.desc(k);
                let v = src.value(k);
                // what is off is dim and works; an edit switches it on
                ui.draw.push_alpha(if off { 0.6 } else { 1.0 });
                let a = ui.param_row(&d, &v);
                ui.draw.pop_alpha();
                a
            };
            let (id, text) = (src.desc(k).id, src.note(k));
            if !text.is_empty() {
                note(ui, id, text)
            }
            for a in acts {
                src.act(k, a);
            }
        }
        ui.space(6.0);
        ui.pop_scope();
    }
}
/// A sentence under the row of a parameter.
fn note(ui: &mut Ui, id: &str, text: &str) {
    // (under its name, as far as the row goes)
    let w = (ui.avail().w - 2.0 * dim::PAD).max(40.0);
    let h = ui.draw.text.wrap(text, T11, w).height;
    let r = ui.alloc_fill(h + 6.0);
    let r = rect(r.x + dim::PAD, r.y, w, h);
    let c = ui.theme.text_3;
    Label::new(text).wrap(0).color(c).at(r).show(ui);
    ui.node(Id::NONE, ("note", id), r, crate::core::Role::Text, text, |_| {});
}
/// What a power button does: "Disable · Compressor", one text for its name, its tooltip and the step it makes.
pub fn switch_word(on: bool, name: &str) -> String {
    format!("{} · {name}", tr(if on { "ui.disable" } else { "ui.enable" }).text)
}
/// Result of a section header.
#[derive(Copy, Clone, Debug)]
pub struct SectionOut {
    pub open: bool,
    /// Enable control or `D`.
    pub toggled: bool,
    /// Modified dot or `R`.
    pub reset: bool,
    pub more: bool,
    /// Its tool was pressed.
    pub tool: bool,
    /// It is the head of an object (`Section::object`), and a double-click opens that.
    pub opened: bool,
    pub resp: Response,
}
/// Section header of an inspector (C-25). A section is an object: click selects it as the subject, `D` and `R` act on it, dragging
/// reorders (use `resp`). Collapse state is remembered per key.
pub struct Section<'a> {
    cap: Caption<'a>,
    addr: &'a str,
    enable: Option<bool>,
    modified: bool,
    more: bool,
    persist: Option<&'a str>,
    closed: bool,
    depth: u8,
    icon: &'a str,
    note: &'a str,
    tool: Option<(&'a str, Caption<'a>, bool)>,
    object: bool,
}
impl<'a> Section<'a> {
    pub fn new(cap: impl Into<Caption<'a>>) -> Self {
        Section {
            cap: cap.into(),
            addr: "",
            enable: None,
            modified: false,
            more: false,
            persist: None,
            closed: false,
            depth: 0,
            icon: "",
            note: "",
            tool: None,
            object: false,
        }
    }
    /// It is the head of an object (an effect, a node): a double-click opens that object (`SectionOut::opened`) in an open section, as wherever it stands
    /// (G-18, G-40); the arrow alone folds it. Else a double-click folds and unfolds it.
    pub fn object(mut self, on: bool) -> Self {
        self.object = on;
        self
    }
    /// Key under which the open state is kept; default is the place of the section (which differs between pages).
    pub fn persist(mut self, key: &'a str) -> Self {
        self.persist = Some(key);
        self
    }
    /// Closed until the user opens it.
    pub fn closed(mut self, on: bool) -> Self {
        self.closed = on;
        self
    }
    /// Section inside a section.
    pub fn depth(mut self, n: u8) -> Self {
        self.depth = n;
        self
    }
    pub fn icon(mut self, i: &'a str) -> Self {
        self.icon = i;
        self
    }
    /// What the section has to work with in the picture, as a button beside its title: icon, name, whether it is in the hand.
    pub fn tool(mut self, icon: &'a str, name: impl Into<Caption<'a>>, on: bool) -> Self {
        self.tool = Some((icon, name.into(), on));
        self
    }
    /// Secondary text at the right.
    pub fn note(mut self, s: &'a str) -> Self {
        self.note = s;
        self
    }
    pub fn addr(mut self, a: &'a str) -> Self {
        self.addr = a;
        self
    }
    /// For sections that can be disabled.
    pub fn enable(mut self, on: Option<bool>) -> Self {
        self.enable = on;
        self
    }
    /// Shows the dot that resets the section.
    pub fn modified(mut self, on: bool) -> Self {
        self.modified = on;
        self
    }
    /// Shows the menu button; `more` is set when pressed.
    pub fn more(mut self) -> Self {
        self.more = true;
        self
    }
    pub fn show(self, ui: &mut Ui) -> SectionOut {
        let t = ui.theme;
        let r = ui.alloc_fill(26.0);
        let id = ui.make_id(self.cap.key);
        let pkey = match self.persist {
            Some(k) => format!("section/{k}"),
            None => format!("section/{}/{}", ui.path(), self.cap.key),
        };
        let mut open = ui.persist.bool(&pkey).unwrap_or(!self.closed);
        // one that was asked for comes into view, with some of what is in it
        let come = ui.state::<String>(Id::new(COME));
        if *come == pkey {
            come.clear();
            // at the top of what is seen: as much of it as there is room for
            let room = ui.draw.clip_rect().h - 8.0;
            ui.reveal(rect(r.x, r.y, r.w, room.max(r.h + 240.0)))
        }
        let subject = !self.addr.is_empty() && ui.subject() == self.addr;
        let o = ui.interact(r, id, Sense::CLICK | Sense::DRAG);
        let rest = if self.depth > 0 { t.bg_stripe } else { t.bg_header };
        ui.draw.rect(r, if subject { t.bg_sel } else { rest });
        ui.draw.hline(r.x, r.y, r.w, if self.depth > 0 { t.line_soft } else { t.bg_app });
        if subject {
            ui.mark_subject();
            ui.subject_at(r);
            ui.draw.slit(vec2(r.x + 4.2, r.cy()), 2.5, 12.0, t.accent, None);
        }
        let mut out = SectionOut { open, toggled: false, reset: false, more: false, tool: false, opened: self.object && o.double_clicked, resp: o };
        if (o.pressed || o.right_clicked) && !self.addr.is_empty() {
            ui.choose_subject(self.addr);
        }
        ui.push_scope_id(id, self.cap.key);
        // Disclosure: opening is also the double-click of the section; that of an object opens it and what is in it.
        let indent = 12.0 * self.depth as f32;
        let dr = rect(r.x + 8.0 + indent, r.y, 10.0, r.h);
        let did = ui.id_of("open");
        let dh = dr.centered(20.0, 20.0);
        ui.group_begin(id);
        let d = ui.interact(dh, did, Sense::PART);
        ui.draw.icon(dr, if open { "chevron_down" } else { "chevron_right" }, 10.0, if d.hovered { t.text_1 } else { t.text_3 });
        if d.clicked || o.double_clicked && !(out.opened && open) {
            open = !open;
            ui.persist.set_bool(&pkey, open);
            ui.relayout();
        }
        out.open = open;
        let note = self.note.to_string();
        ui.node(did, "open", dh, Role::Button, self.cap.text, |n| {
            n.value(note).flag(Flags::EXPANDED, open);
        });
        let mut x = r.x + 24.0 + indent;
        let off = self.enable == Some(false);
        if let Some(on) = self.enable {
            // Never accent: on is normal.
            let b = rect(x - 4.0, r.cy() - 10.0, 20.0, 20.0);
            let pid = ui.id_of("enable");
            let po = ui.interact(b, pid, Sense::PART);
            let c = if po.hovered {
                t.text_1
            } else if on {
                t.promote_if(t.text_3, subject)
            } else {
                t.promote_if(t.text_4, subject)
            };
            ui.draw.icon(b, "power", 12.0, c);
            out.toggled = po.clicked;
            // what it switches, whatever is selected; the key is for the subject
            let name = switch_word(on, self.cap.text);
            if po.hovered {
                let key = ui.cmds.shortcut("object.enable").filter(|_| subject);
                let why = ui.unavailable_reason().map(str::to_string);
                ui.tooltip(&po, &name, key, why.as_deref());
                ui.set_hint(&name);
            }
            ui.node(pid, "enable", b, Role::Toggle, &name, |n| {
                n.flag(Flags::CHECKED, on).command = "object.enable".into();
            });
            x += 18.0;
        }
        let mut rr = rect(x, r.y, r.r() - 6.0 - x, r.h);
        if self.more {
            let b = rr.cut_r(20.0).centered(20.0, 20.0);
            out.more = IconButton::new("more", Caption::keyed("more", tr("ui.more").text)).small().at(b).show(ui).clicked;
        }
        if let Some((icon, name, on)) = self.tool {
            let b = rr.cut_r(22.0).centered(22.0, 22.0);
            out.tool = IconButton::new(icon, name).small().on(on).at(b).show(ui).clicked;
            rr.cut_r(2.0);
        }
        if self.modified {
            let b = rr.cut_r(20.0);
            let mid = ui.id_of("modified");
            let mo = ui.interact(b, mid, Sense::PART);
            ui.draw.circle(b.center(), if mo.hovered { 2.5 } else { 2.0 }, if mo.hovered { t.text_1 } else { t.text_2 });
            out.reset = mo.clicked;
            ui.cmd_tip(&mo, "object.reset");
            let name = ui.cmds.label("object.reset");
            ui.node(mid, "modified", b, Role::Button, &name, |n| {
                n.command = "object.reset".into();
            });
        }
        ui.group_end();
        // the counters of Han characters close at 600 on whole points
        let han = self.cap.text.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c));
        let f = T11.weight(if self.depth > 0 || han && ui.draw.hair() >= 1.0 { 500 } else { 600 });
        if !self.icon.is_empty() {
            let i = rr.cut_l(14.0);
            ui.draw.icon(i, self.icon, 12.0, t.promote_if(if off { t.text_4 } else { t.text_3 }, subject));
            rr.cut_l(4.0);
        }
        if !self.note.is_empty() {
            let w = ui.draw.text.width(self.note, T10).ceil().min(rr.w * 0.5);
            let n = rr.cut_r(w + 4.0);
            ui.draw.text_elided(n, self.note, T10, t.promote_if(t.text_3, subject), Align::Right, Elide::End);
            rr.cut_r(6.0);
        }
        let quiet = t.promote_if(t.text_4, subject);
        ui.draw.text_elided(rr, self.cap.text, f, if off { quiet } else { t.text_1 }, Align::Left, Elide::End);
        if off {
            let w = ui.draw.text.width(self.cap.text, f).min(rr.w);
            let y = ui.draw.snap(rr.cy());
            ui.draw.hline(rr.x, y, w, quiet);
        }
        ui.pop_scope();
        if subject {
            out.toggled |= self.enable.is_some() && ui.command("object.enable");
            out.reset |= ui.command("object.reset");
        }
        let addr = self.addr.to_string();
        ui.node(id, self.cap.key, r, Role::Group, self.cap.text, |n| {
            n.flag(Flags::EXPANDED, open).flag(Flags::SELECTED, subject).flag(Flags::OFF, off).flag(Flags::HEAD, true).flag(Flags::INNER, self.depth > 0);
            n.addr = addr;
        });
        out
    }
}
