//! The parameter row: one component, one set of gestures, for every kind of value (G-41).
use super::super::*;
use super::desc::*;
use super::number::*;
use crate::color::Color;
use crate::core::{CmdPhase, EditPhase, MouseButton, RectExt, Sense, Side, grammar};
use crate::i18n::tr;
use crate::render::Align;
use crate::theme::*;
use pn_base::{Rect, rect, vec2};

/// Presentation of a parameter.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ParamLook {
    /// Inspector row: dot, label, editor, number, unit, link glyph, keyframe cluster.
    #[default]
    Row,
    /// One line in a toolbar or header: label, slider, number.
    Inline,
    /// One cell of a strip of parameters: label, then its number right beside it.
    Strip,
    /// Label, knob, number, stacked.
    Knob,
    /// Fader with its number below.
    Fader,
}
pub(crate) const LINK: f32 = 14.0;
pub(crate) const CLUSTER: f32 = 34.0;
pub(crate) const DIAMOND: f32 = 14.0;
/// Label and value of a row (C-25), the value up to the right padding.
pub fn label_columns(r: Rect) -> (Rect, Rect) {
    let iw = (r.w - 2.0 * dim::PAD).max(0.0);
    let mut b = r.inset2(dim::PAD, 0.0);
    let l = b.cut_l((0.38 * iw).round().clamp(88.0, 128.0));
    b.cut_l(6.0);
    (l, b)
}
/// Free space at both ends of a strip cell.
const STRIP_PAD: f32 = 8.0;
/// Cells of a strip up to this width are narrow.
const NARROW: f32 = 110.0;

/// Parameter being registered in this pass, for Tab.
pub(crate) struct ParamReg {
    pub addr: String,
    /// Its numbers (or its text) in reading order.
    pub nums: [Id; 4],
    pub count: usize,
    pub layer: u16,
    pub panel: Id,
}

impl Ui {
    /// Inspector row of a parameter in the flow.
    pub fn param_row(&mut self, d: &ParamDesc, v: &ParamVal) -> Vec<ParamAct> {
        let h = row_height(self, d, v);
        let r = self.alloc_fill(h);
        self.param_at(r, d, v, ParamLook::Row)
    }
    /// A row that is scrolled out of view and not built: it keeps its place in the order of Tab (G-35).
    pub fn param_skip(&mut self, addr: &str) {
        let layer = self.cur_layer();
        self.m.params.push(ParamReg { addr: addr.to_string(), nums: [Id::NONE; 4], count: 0, layer, panel: self.panels_last() });
    }
    /// Height of an inspector row.
    pub fn param_height(&mut self, d: &ParamDesc, v: &ParamVal) -> f32 {
        row_height(self, d, v)
    }
    /// Values of this pass come from a key that repeats (`[`, `]`, arrows while typing): they may join into one step (G-10).
    pub fn nudging(&self) -> bool {
        self.m.nudged == self.pass_no()
    }
    /// Addresses of the parameters built so far in this pass, in their order.
    pub fn param_order(&self) -> Vec<String> {
        self.m.params.iter().map(|p| p.addr.clone()).collect()
    }
    pub fn param_count(&self) -> usize {
        self.m.params.len()
    }
    /// The parameter is the subject and its value opens for typing, as soon as its row is built.
    pub fn open_param(&mut self, addr: &str) {
        self.open_param_at(addr, 0)
    }
    /// The same with an arrow: a choice opens its list at the entry before or after the current one.
    pub fn open_param_at(&mut self, addr: &str, step: i32) {
        self.choose_subject(addr);
        self.type_into(addr, step);
    }
    /// The value of a parameter opens for typing over whatever is the subject (G-07): when it is left, the verbs are those of the subject.
    pub fn type_over(&mut self, addr: &str) {
        self.type_into(addr, 0);
    }
    fn type_into(&mut self, addr: &str, step: i32) {
        self.m.type_into = Some((addr.to_string(), false));
        self.m.type_opens = true;
        self.m.open_list = Some((Id::NONE, step));
        self.relayout();
    }
    /// All of the text of a parameter is chosen, as soon as its row is built: typing replaces it. The subject stays what it is.
    pub fn choose_text(&mut self, addr: &str) {
        self.m.text_into = Some(addr.to_string());
        self.relayout();
    }
    /// The parameter whose field was asked for and has not been built yet: its panel brings it into view.
    pub fn asked_param(&self) -> Option<&str> {
        self.m.type_into.as_ref().map(|t| t.0.as_str()).or(self.m.text_into.as_deref())
    }
    /// What an object verb does to a parameter whose row is not on screen.
    pub fn verb_of_param(&mut self, id: &str, d: &ParamDesc, v: &ParamVal, addr: &str) -> Vec<ParamAct> {
        let mut acts = vec![];
        match id {
            "object.edit" | "object.open" => self.open_param(addr),
            _ => self.param_do(id, d, v, addr, Id::NONE, 0, &mut acts),
        }
        acts
    }
    /// Any presentation of a parameter in an explicit rect.
    pub fn param_at(&mut self, r: Rect, d: &ParamDesc, v: &ParamVal, look: ParamLook) -> Vec<ParamAct> {
        self.param_frame(r, d, v, |ui, c| {
            let mut base = ui.surface().base;
            if c.subject && matches!(look, ParamLook::Row | ParamLook::Inline | ParamLook::Strip) {
                base = ui.theme.bg_sel;
                ui.draw.rrect(r, if look == ParamLook::Row { 0.0 } else { R3 }, base);
            }
            // tracks and wells stay visible on the fill of the subject
            ui.on_surface(base, |ui| match look {
                ParamLook::Row => ui.param_columns(r, d, v, c),
                ParamLook::Inline => ui.param_inline(r, d, v, c),
                ParamLook::Strip => ui.param_strip(r, d, v, c),
                ParamLook::Knob | ParamLook::Fader => ui.param_stacked(r, d, v, look, c),
            })
        })
    }
    /// A parameter that is there only while the pointer is near it (a line of a graph): its menu is opened for it by what stays (`control_asked`).
    pub fn param_fleeting(&mut self, r: Rect, d: &ParamDesc, v: &ParamVal, body: impl FnOnce(&mut Ui, &mut ParamCtx)) -> Vec<ParamAct> {
        let was = std::mem::replace(&mut self.m.fleeting, true);
        let acts = self.param_frame(r, d, v, body);
        self.m.fleeting = was;
        acts
    }
    /// The behaviour every parameter editor shares, whatever it looks like: subject, ⌥-drag of the value, drops, menu, object verbs,
    /// automation. `body` draws the editor and reports through the context.
    pub fn param_frame(&mut self, r: Rect, d: &ParamDesc, v: &ParamVal, body: impl FnOnce(&mut Ui, &mut ParamCtx)) -> Vec<ParamAct> {
        if let Some(s) = v.reason {
            self.push_reason(s);
        }
        let id = self.make_id(d.id);
        self.push_scope_id(id, d.id);
        // Interface parameters without an address are identified by their path.
        let addr = if v.addr.is_empty() { format!("ui:{}", self.path()) } else { v.addr.to_string() };
        let subject = self.subject() == addr;
        if subject {
            self.mark_subject();
            self.subject_at(r);
            self.m.subject_kind = Some((self.pass_no(), d.kind));
        }
        let row = self.interact(r, id, Sense::CLICK | Sense::DRAG);
        let num = self.id_of(if d.kind.comps() > 1 && d.kind.numeric() { d.comp_names[0] } else { "value" });
        let count = match d.kind {
            ParamKind::Text => 1,
            k if k.numeric() => k.comps().min(4),
            _ => 0,
        };
        let mut nums = [Id::NONE; 4];
        for (i, n) in nums.iter_mut().enumerate().take(count) {
            *n = if count > 1 { self.comp_id(d, i) } else { num };
        }
        let layer = self.cur_layer();
        self.m.params.push(ParamReg { addr: addr.clone(), nums, count, layer, panel: self.panels_last() });
        // a list that is asked for out of view comes into view first; typing begins at once
        let seen = r.intersect(&self.draw.clip_rect());
        if count == 0 && self.m.type_into.as_ref().is_some_and(|t| t.0 == addr) && seen.h < r.h * 0.9 && self.m.type_waits < 60 {
            self.m.type_waits += 1;
            self.reveal(r);
            self.repaint();
        } else if let Some((_, last)) = self.m.type_into.take_if(|t| t.0 == addr) {
            self.m.type_waits = 0;
            let (opens, step) = (std::mem::take(&mut self.m.type_opens), self.m.open_list.take_if(|x| x.0.is_none()).map_or(0, |x| x.1));
            if count > 0 && self.is_enabled() {
                self.open_number(nums[if last { count - 1 } else { 0 }]);
            } else if opens && self.is_enabled() && d.kind != ParamKind::Text {
                self.param_open_at(d, num, step);
            }
        }
        if d.kind == ParamKind::Text && self.is_enabled() && self.m.text_into.take_if(|t| *t == addr).is_some() {
            let f = self.id_of("value");
            self.set_focus(f, false);
            self.m.text_of = f;
        }
        let mut c =
            ParamCtx { row, subject, acts: vec![], num, pressed: row.pressed || row.right_clicked, open: row.double_clicked, carry: None, on_name: false, on_part: false, named: d.kind.numeric() || d.kind == ParamKind::Color, back: false, back_of: 0, clicked: false, keys: None, comp: None };
        c.drag(self, &row);
        let outer = std::mem::replace(&mut self.m.param, pn_base::hash64(addr.as_bytes(), 0));
        // what stands in the row is one group; its numbers and what uses the arrows are stops of their own
        let n = self.m.focusables.len();
        self.focus_group(row.id, |ui| body(ui, &mut c));
        self.m.param = outer;
        if self.m.focusables[n..].iter().any(|f| !f.field && f.id == self.m.focus) {
            self.m.part = Some(addr.clone());
        }
        if c.pressed && !subject {
            self.choose_subject(&addr);
        }
        if (c.pressed || subject) && (c.pressed || self.m.subject_num.as_ref().is_none_or(|n| n.0 != addr)) {
            self.m.subject_num = Some((addr.clone(), c.comp.or(c.keys).unwrap_or(0)));
        }
        let mut acts = std::mem::take(&mut c.acts);
        if c.back && self.is_enabled() {
            self.param_reset_of(d, v, c.back_of, &mut acts);
        } else if c.open && c.clicked && self.is_enabled() && d.kind.numeric() {
            self.open_number_clicked(c.num);
        } else if c.open && self.is_enabled() {
            self.param_open(d, c.num);
        }
        if let Some(o) = c.carry {
            let (kind, vals, def, text, a) = (d.kind, v.v, d.def, d.text_of(v), addr.clone());
            let label = format!("{} {}", d.name, text);
            self.drag_source(&o, || ParamDrag { addr: a, kind, v: vals, def, text }, move |ui, p| ui.drag_ghost(p, "copy", &label, 1));
        }
        self.param_drops(r, d, v, &addr, &mut acts);
        self.param_menu(&row, d, v, &addr, &mut acts);
        if subject {
            self.param_verbs(d, v, c.num, c.keys.unwrap_or(0), &mut acts);
        }
        self.param_hint(&row, d, if c.on_name { "ui.hint_label" } else if c.on_part { "ui.hint_part" } else if row.hovered { "ui.hint_row" } else { "ui.hint_value" });
        let val = d.text_of(v);
        let (help, key, off) = (d.help, v.key, v.off);
        self.pop_scope();
        self.node(id, d.id, r, Role::Group, d.name, |n| {
            n.value(val).desc(help);
            n.addr = addr;
            n.reset = true;
            n.flag(Flags::MIXED, v.mixed).flag(Flags::CHECKED, key == KeyState::On).flag(Flags::SELECTED, subject).flag(Flags::OFF, off);
        });
        if v.reason.is_some() {
            self.pop_reason();
        }
        acts
    }
    /// Start typing the value of the row that is drawn next in this place.
    pub fn param_type(&mut self, d: &ParamDesc) {
        let id = self.id_of(d.id);
        self.push_scope_id(id, d.id);
        let num = self.id_of(if d.kind.comps() > 1 && d.kind.numeric() { d.comp_names[0] } else { "value" });
        self.param_open(d, num);
        self.pop_scope();
    }
    fn param_open(&mut self, d: &ParamDesc, num: Id) {
        self.param_open_at(d, num, 0)
    }
    /// Its value for typing (G-27); a choice opens its list, a switch is switched.
    fn param_open_at(&mut self, d: &ParamDesc, num: Id, step: i32) {
        match d.kind {
            ParamKind::Choice | ParamKind::Bool => {
                self.m.open_list = Some((num, step));
                self.relayout();
            }
            ParamKind::Color => {
                let sw = self.id_of("swatch");
                let pid = sw.child("picker");
                self.toggle_popup(pid, sw);
            }
            ParamKind::Text => {
                let f = self.id_of("value");
                self.set_focus(f, false);
            }
            k if k.numeric() => self.open_number(num),
            _ => {}
        }
    }
    /// Back to its default (G-31); one that is there says so.
    fn param_reset(&mut self, d: &ParamDesc, v: &ParamVal, acts: &mut Vec<ParamAct>) {
        self.param_reset_of(d, v, 0, acts)
    }
    /// Some of its components back to their defaults, those of a part (0: all).
    fn param_reset_of(&mut self, d: &ParamDesc, v: &ParamVal, comps: u8, acts: &mut Vec<ParamAct>) {
        let n = d.kind.comps().clamp(1, 4);
        let all = ((1u16 << n) - 1) as u8;
        // (two that keep their ratio go back together)
        let comps = if v.ratio && d.ratio && n >= 2 && comps & 3 != 0 { comps | 3 } else { comps } & all;
        if comps != 0 && comps != all {
            let mut x = v.v;
            (0..n).filter(|i| comps & (1 << i) != 0).for_each(|i| x[i] = d.def[i]);
            if x != v.v || v.mixed {
                return acts.push(ParamAct::Set { v: x, comps, delta: None, phase: EditPhase::Once });
            }
        } else if d.is_modified(v) || v.mixed {
            return acts.push(ParamAct::Reset);
        }
        self.say_at_default();
    }
    /// What is double-clicked is at its default already: the hint line says so (G-31).
    pub(crate) fn say_at_default(&mut self) {
        let t = format!("{} · {}", self.cmds.label("object.reset"), tr("ui.is_default").text);
        self.say(&t);
    }
    /// Id of the number of a component. Two of them can have the same short name in one of the languages.
    fn comp_id(&self, d: &ParamDesc, i: usize) -> Id {
        let name = d.comp_names[i];
        if d.comp_names[..i].contains(&name) { self.id_of((name, i)) } else { self.id_of(name) }
    }
    /// Full row with columns (C-25).
    fn param_columns(&mut self, r: Rect, d: &ParamDesc, v: &ParamVal, c: &mut ParamCtx) {
        let t = self.theme;
        let subject = c.subject;
        let line = r.top_strip(dim::ROW);
        if subject {
            self.draw.slit(vec2(r.x + 2.0, line.cy()), 2.5, 12.0, t.accent, None);
        }
        self.modified_dot(rect(if subject { r.x + 1.0 } else { r.x }, line.cy() - 10.0, 14.0, 20.0), d, v, &mut c.acts);
        let (lr, mut body) = self.row_columns(r);
        self.param_label(lr.top_strip(dim::ROW), d, v, c);
        // The right side is shared by the rows of the panel.
        let k = self.row_cols(r, body.w, d, v);
        let (link, cluster) = (k.link, k.cluster);
        let wants_editor = matches!(d.kind, ParamKind::Float | ParamKind::Int | ParamKind::Angle);
        // an automatic value is no place on a slider (C-25)
        let show_editor = wants_editor && !d.stars && !d.shows_auto(v) && body.w - k.num() - 6.0 - link - cluster >= 48.0;
        let over = self.over(r) && !self.dragging_any();
        let keys = body.cut_r(cluster).top_strip(dim::ROW);
        if d.animatable {
            self.key_cluster(keys, v, cluster < CLUSTER, &mut c.acts);
        }
        let lk = body.cut_r(link).top_strip(dim::ROW);
        if link >= LINK {
            self.link_glyph(lk, d, v, over || subject, &mut c.acts);
        }
        self.param_body(body, d, v, show_editor, k.num(), k.unit, c);
    }
    pub(crate) fn param_label(&mut self, lr: Rect, d: &ParamDesc, v: &ParamVal, c: &mut ParamCtx) {
        let ink = self.theme.text_2;
        self.param_label_ink(lr, d, v, c, ink)
    }
    /// `rest`: the ink of an unmodified parameter.
    fn param_label_ink(&mut self, lr: Rect, d: &ParamDesc, v: &ParamVal, c: &mut ParamCtx, rest: Color) {
        let t = self.theme;
        let id = self.id_of("label");
        let o = self.interact(lr, id, Sense::CLICK | Sense::DRAG);
        c.take_name(self, &o);
        let ink = if !self.is_enabled() {
            t.text_4
        } else if v.key != KeyState::None {
            t.accent
        } else if d.is_modified(v) {
            t.text_1
        } else {
            rest
        };
        let drawn = self.draw.text_in(lr, d.name, T11, ink, Align::Left);
        if v.key != KeyState::None && self.opts.theme.neutral {
            self.draw.rect(rect(drawn.x, drawn.b() - 1.0, drawn.w, 1.0), ink);
        }
        if v.off {
            let y = self.draw.snap(lr.cy());
            self.draw.hline(drawn.x, y, drawn.w, ink);
        }
        self.param_tip(&o, d, v);
    }
    /// Modified dot: shows that the value differs from its default; clicking it resets (G-31).
    pub(crate) fn modified_dot(&mut self, r: Rect, d: &ParamDesc, v: &ParamVal, acts: &mut Vec<ParamAct>) {
        if !d.is_modified(v) && !v.mixed {
            return;
        }
        let t = self.theme;
        let id = self.id_of("modified");
        let o = self.interact(r, id, Sense::PART);
        let c = if o.unavailable {
            t.text_4
        } else if o.hovered {
            t.text_1
        } else {
            t.text_2
        };
        if !v.mixed || o.hovered {
            self.draw.circle(vec2(r.x + r.w * 0.5 - 1.0, r.cy()), if o.hovered { 2.5 } else { 2.0 }, c);
        }
        if o.clicked {
            acts.push(ParamAct::Reset);
        }
        let name = self.cmds.label("object.reset");
        let def = d.text_of(&ParamVal { v: d.def, ..Default::default() });
        let key = self.cmds.shortcut("object.reset");
        let mut sub = v.why.to_string();
        if let (true, Some(r)) = (sub.is_empty(), d.range_text()) {
            sub = r;
        }
        self.tooltip(&o, &format!("{name} · {def}"), key, (!sub.is_empty()).then_some(sub.as_str()));
        self.node(id, "modified", r, Role::Button, &name, |n| {
            n.command = "object.reset".into();
            n.min_hit = 10.0;
        });
    }
    fn link_glyph(&mut self, r: Rect, d: &ParamDesc, v: &ParamVal, show: bool, acts: &mut Vec<ParamAct>) {
        let t = self.theme;
        let linked = matches!(v.source, Source::Link(_));
        if let Source::Expr(e) = v.source {
            let id = self.id_of("link");
            let hit = r.centered(20.0f32.min(r.w + 6.0), 20.0);
            let o = self.interact(hit, id, Sense::PART);
            self.draw.text_in(r, "fx", T10, if o.hovered { t.text_1 } else { t.info }, Align::Center);
            if o.clicked {
                acts.push(ParamAct::GoToSource)
            }
            let tip = tr("ui.go_to_expression");
            self.tooltip(&o, tip.text, None, Some(e));
            self.node(id, "link", r, Role::Button, tip.text, |n| {
                n.min_hit = 14.0;
                n.hit = hit;
            });
            return;
        }
        let id = self.id_of("link");
        // (a drag that begins fast has left the row before it is seen)
        if !(show || linked || self.active() == id) || !self.is_enabled() || d.kind == ParamKind::Text {
            return;
        }
        // (what is not linked is a thing to drag, not to press)
        let sense = if linked { Sense::PART } else { Sense::CLICK };
        let o = self.interact(r.centered(20.0f32.min(r.w + 6.0), 20.0), id, sense | Sense::DRAG);
        let c = if linked {
            t.info
        } else if o.hovered {
            t.text_1
        } else {
            t.text_4
        };
        self.draw.icon(r, "link", 10.0, c);
        if o.clicked && linked {
            acts.push(ParamAct::GoToSource);
        }
        let addr = if v.addr.is_empty() { String::new() } else { v.addr.to_string() };
        let name = d.name.to_string();
        self.drag_source(&o, || LinkDrag { addr }, move |ui, p| ui.drag_ghost(p, "link", &name, 1));
        let tip = if linked { tr("ui.go_to_source") } else { tr("ui.drag_to_link") };
        let sub = match v.source {
            Source::Link(a) => Some(a),
            _ => None,
        };
        self.tooltip(&o, tip.text, None, sub);
        self.node(id, "link", r, Role::Button, tip.text, |n| {
            n.min_hit = 14.0;
            n.hit = r.centered(20.0, 20.0);
        });
    }
    /// Keyframe cluster: previous, diamond, next.
    pub(crate) fn key_cluster(&mut self, r: Rect, v: &ParamVal, only_diamond: bool, acts: &mut Vec<ParamAct>) {
        let t = self.theme;
        let mid = r.centered(14.0, r.h);
        let id = self.id_of("key");
        // Alone it has the full target; between the chevrons its own width.
        let alone = v.key == KeyState::None || only_diamond;
        let hit = match alone {
            false => mid.centered(14.0, 22.0),
            true if r.w >= 22.0 => mid.centered(22.0, 22.0),
            // into the free edge of the row
            true => rect(mid.x, mid.cy() - 11.0, 22.0, 22.0),
        };
        let o = self.interact(hit, id, Sense::PART);
        let hot = o.hovered && !o.unavailable;
        let accent = if hot { t.accent_hi } else { t.accent };
        match v.key {
            _ if o.unavailable => self.draw.icon(mid, "keyframe", 14.0, t.text_4),
            KeyState::None => self.draw.icon(mid, "keyframe", 14.0, if hot { t.text_1 } else { t.text_4 }),
            KeyState::Between => self.draw.icon(mid, "keyframe", 14.0, accent),
            KeyState::On => self.draw.icon(mid, "keyframe_filled", 14.0, accent),
            KeyState::Mixed => {
                self.draw.icon(mid, "keyframe", 14.0, accent);
                self.draw.push_clip(rect(mid.x, mid.y, mid.w * 0.5, mid.h));
                self.draw.icon(mid, "keyframe_filled", 14.0, accent);
                self.draw.pop_clip();
            }
        }
        if o.clicked {
            acts.push(ParamAct::Key);
        }
        self.cmd_tip(&o, "keyframe.set");
        let name = self.cmds.label("keyframe.set");
        self.node(id, "key", hit, Role::Button, &name, |n| {
            n.flag(Flags::CHECKED, v.key == KeyState::On).command = "keyframe.set".into();
            n.min_hit = if alone { 22.0 } else { 14.0 };
        });
        if alone {
            return;
        }
        for (left, on, icon, c, act) in [
            (true, v.prev, "chevron_left", "keyframe.prev", ParamAct::KeyPrev),
            (false, v.next, "chevron_right", "keyframe.next", ParamAct::KeyNext),
        ] {
            let b = if left { rect(r.x, r.y, 10.0, r.h) } else { rect(r.r() - 10.0, r.y, 10.0, r.h) };
            let bid = self.id_of(icon);
            if !on {
                self.push_reason(tr("ui.no_more_keys").text);
            }
            let hit = rect(b.x, b.cy() - 11.0, 10.0, 22.0);
            let o = self.interact(hit, bid, Sense::PART);
            let ink = if !on {
                t.text_4
            } else if o.hovered {
                t.text_1
            } else {
                t.text_3
            };
            self.draw.icon(b, icon, 10.0, ink);
            if o.clicked && on {
                acts.push(act);
            }
            self.cmd_tip(&o, c);
            let name = self.cmds.label(c);
            self.node(bid, icon, b, Role::Button, &name, |n| {
                n.min_hit = 10.0;
                n.hit = hit;
                n.command = c.into();
            });
            if !on {
                self.pop_reason();
            }
        }
    }
    /// Label, editor and number in one line.
    fn param_inline(&mut self, r: Rect, d: &ParamDesc, v: &ParamVal, c: &mut ParamCtx) {
        let mut b = r;
        self.modified_dot(rect(b.x, b.cy() - 10.0, 10.0, 20.0), d, v, &mut c.acts);
        b.cut_l(10.0);
        let lw = if d.beside { 0.0 } else { self.draw.text.width(d.name, T11).ceil() };
        let scalar = matches!(d.kind, ParamKind::Float | ParamKind::Int | ParamKind::Angle);
        // In the narrowest lines the name keeps its place and the number gives.
        let num = if scalar { number_width(self, d).min(if r.w < 110.0 && d.unit.is_empty() { 46.0 } else { b.w }) } else { 0.0 };
        // Without room for an editor the label takes what the number leaves.
        let slider = matches!(d.kind, ParamKind::Float | ParamKind::Int) && b.w - lw.min(b.w * 0.45) - 6.0 - num - 6.0 >= 48.0;
        let most = match d.kind {
            _ if scalar && !slider => b.w - num - 6.0,
            // a switch needs little room
            ParamKind::Bool => b.w - 32.0 - DIAMOND - 6.0,
            _ => b.w * 0.45,
        };
        let lr = b.cut_l(lw.min(most).max(0.0));
        if !d.beside {
            self.param_label(lr, d, v, c);
            b.cut_l(6.0);
        }
        // The diamond leaves after the editor, before the number (G-41). In a line of parameters only the one that is meant shows it.
        let meant = v.key != KeyState::None || c.subject || self.over(r);
        if d.animatable && meant && b.w - num >= DIAMOND + 4.0 && v.source == Source::Own {
            let k = b.cut_r(DIAMOND);
            self.key_cluster(k, v, true, &mut c.acts);
        }
        let editor = matches!(d.kind, ParamKind::Float | ParamKind::Int) && b.w - num - 6.0 >= 48.0;
        // (a number alone in its place is that place: it is pressed anywhere in it)
        let num = if d.beside && scalar && !editor { b.w } else { num };
        self.param_body(b, d, v, editor, num, 0.0, c);
    }
    /// Label and number side by side, so that a number is read with its own name.
    fn param_strip(&mut self, r: Rect, d: &ParamDesc, v: &ParamVal, c: &mut ParamCtx) {
        let mut b = r.inset2(STRIP_PAD, 0.0);
        self.modified_dot(rect(r.x - 1.0, r.cy() - 10.0, 10.0, 20.0), d, v, &mut c.acts);
        let lw = self.draw.text.width(d.name, T11).ceil();
        let scalar = matches!(d.kind, ParamKind::Float | ParamKind::Int | ParamKind::Angle);
        let least = if scalar { if r.w <= NARROW { 36.0 } else { 38.0 } } else { 30.0 };
        let lr = b.cut_l(lw.min((b.w - 6.0 - least).max(0.0)));
        let ink = self.theme.text_3;
        // without room for a readable part of it the number stands alone
        if lr.w >= lw || lr.w > 20.0 {
            self.param_label_ink(lr, d, v, c, ink);
        }
        b.cut_l(6.0);
        // in a narrow cell the numbers of a strip stand at its right edge
        let narrow = r.w <= NARROW;
        let meant = v.key != KeyState::None || c.subject || self.over(r);
        if d.animatable && meant && b.w >= least + DIAMOND && v.source == Source::Own && (!narrow || v.key != KeyState::None) {
            let k = b.cut_r(DIAMOND);
            self.key_cluster(k, v, true, &mut c.acts);
        }
        if !scalar {
            return self.param_body(b, d, v, false, 0.0, 0.0, c);
        }
        let align = if narrow { Align::Right } else { Align::Left };
        // in a strip "0" and "0.0" side by side read as two kinds of numbers
        let least = d.fmt().decimals.min(1);
        let cfg = NumCfg { lit: c.subject, align, pad: 2.0, least, names: !v.addr.is_empty(), ..NumCfg::of(d, v) };
        let nid = self.id_of("value");
        // (digits at the left may use the free space at the right end)
        let nw = if narrow { b.w } else { (b.w + STRIP_PAD - 2.0).min(62.0) };
        let nr = rect(b.x, b.y, nw, b.h).mid_strip(20.0);
        let n = self.number(nid, nr, v.v[0], &cfg);
        c.take_number(self, &n, nid, 0);
        self.number_node(nid, d, v, &n, 0);
        self.emit_number(&mut c.acts, d, v, &n, nid, 0);
    }
    fn param_stacked(&mut self, r: Rect, d: &ParamDesc, v: &ParamVal, look: ParamLook, c: &mut ParamCtx) {
        let subject = c.subject;
        let t = self.theme;
        let mut b = r;
        let head = b.cut_t(14.0);
        let w = self.draw.text.width(d.name, T10).ceil().min(head.w - 20.0);
        let lr = head.centered(w, head.h);
        let ink = if !self.is_enabled() {
            t.text_4
        } else if v.key != KeyState::None {
            t.accent
        } else if subject {
            t.text_1
        } else {
            t.text_3
        };
        let id = self.id_of("label");
        let o = self.interact(head, id, Sense::CLICK | Sense::DRAG);
        c.take_name(self, &o);
        self.draw.text_in(lr, d.name, T10, ink, Align::Center);
        self.param_tip(&o, d, v);
        self.modified_dot(rect(head.x, head.y - 3.0, 10.0, 20.0), d, v, &mut c.acts);
        if subject {
            self.draw.slit(vec2(lr.x - 5.0, head.cy()), 2.5, 10.0, t.accent, None);
        }
        let nr = b.cut_b(18.0);
        let cfg = NumCfg { align: Align::Center, font: if look == ParamLook::Knob { N10 } else { N11 }, names: !v.addr.is_empty(), ..NumCfg::of(d, v) };
        let eid = self.id_of("slider");
        let er = if look == ParamLook::Knob { b.centered(26.0f32.min(b.w), 26.0f32.min(b.h)) } else { b };
        let e = if look == ParamLook::Knob { self.knob(eid, er, v.v[0], &cfg) } else { self.fader(eid, er, v.v[0], &cfg) };
        c.take(self, &e.resp);
        self.editor_node(eid, d, v, &e, if look == ParamLook::Knob { Role::Knob } else { Role::Fader });
        emit(&mut c.acts, d, v, &e, 0);
        let nid = self.id_of("value");
        let n = self.number(nid, nr, v.v[0], &cfg);
        c.take_number(self, &n, nid, 0);
        self.number_node(nid, d, v, &n, 0);
        self.emit_number(&mut c.acts, d, v, &n, nid, 0);
    }
    /// Five stars; a press on the last one that is lit takes the rating away.
    fn stars(&mut self, r: Rect, d: &ParamDesc, v: &ParamVal, c: &mut ParamCtx) {
        let t = self.theme;
        let n = d.max.max(1.0) as usize;
        let cur = if v.mixed { -2 } else { v.v[0].round() as i32 };
        let mut x = r.x;
        for i in 1..=n as i32 {
            let b = rect(x, r.y, 22.0, r.h);
            x += 22.0;
            let id = self.id_of(("star", i));
            let o = self.interact(b.mid_strip(22.0), id, Sense::PART);
            let on = i <= cur;
            let ink = match (o.unavailable, o.hovered, on) {
                (true, ..) => t.text_4,
                (_, true, _) => t.text_1,
                (_, _, true) => t.text_1,
                _ => t.text_4,
            };
            self.draw.icon(b, if on || o.hovered { "star_filled" } else { "star" }, 14.0, ink);
            if o.clicked {
                let to = if cur == i { 0 } else { i };
                c.acts.push(ParamAct::Set { v: [to as f32, 0.0, 0.0, 0.0], comps: 1, delta: None, phase: EditPhase::Once });
            }
            let name = format!("{} {i}", d.name);
            self.tooltip(&o, &name, None, None);
            self.node(id, i.to_string(), b, Role::Toggle, &name, |n| {
                n.flag(Flags::CHECKED, cur == i).flag(Flags::MIXED, v.mixed);
                n.min_hit = 22.0;
            });
        }
        if v.mixed {
            let end = x + if d.min < 0.0 { 34.0 } else { 6.0 };
            self.draw.text_in(rect(end, r.y, (r.r() - end).max(0.0), r.h), "—", N11, t.text_3, Align::Left);
        }
        if d.min < 0.0 {
            let b = rect(x + 6.0, r.y, 22.0, r.h);
            let id = self.id_of("reject");
            let o = self.interact(b.mid_strip(22.0), id, Sense::PART);
            let on = cur == -1;
            self.draw.icon(b, "reject", 14.0, if o.unavailable { t.text_4 } else if on { t.err } else if o.hovered { t.text_1 } else { t.text_4 });
            if o.clicked {
                c.acts.push(ParamAct::Set { v: [if on { 0.0 } else { -1.0 }, 0.0, 0.0, 0.0], comps: 1, delta: None, phase: EditPhase::Once });
            }
            self.tooltip(&o, tr("ui.reject").text, None, None);
            self.node(id, "reject", b, Role::Toggle, tr("ui.reject").text, |n| {
                n.flag(Flags::CHECKED, on);
                n.min_hit = 22.0;
            });
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn param_body(&mut self, body: Rect, d: &ParamDesc, v: &ParamVal, editor: bool, num: f32, unit: f32, c: &mut ParamCtx) {
        let row = body.top_strip(dim::ROW.min(body.h));
        let cfg = NumCfg { lit: c.subject, unit_col: unit, names: !v.addr.is_empty(), ..NumCfg::of(d, v) };
        match d.kind {
            ParamKind::Int if d.stars => self.stars(row, d, v, c),
            ParamKind::Float | ParamKind::Int | ParamKind::Angle => {
                let mut b = row;
                let nr = b.cut_r(num).mid_strip(20.0);
                b.cut_r(6.0);
                // the word stands where the slider would: the number keeps its unit
                let word = !editor && b.w >= 24.0 && d.shows_auto(v) && (v.result.is_some() || !d.is_auto(v));
                if word {
                    let ink = if self.is_enabled() { self.theme.text_3 } else { self.theme.text_4 };
                    self.draw.text_in(b, tr("ui.auto").text, T11, ink, Align::Right);
                }
                let cfg = NumCfg { word, ..cfg };
                if editor {
                    let eid = self.id_of("slider");
                    let e = if d.kind == ParamKind::Angle {
                        let dr = b.cut_r(18.0).centered(18.0, 18.0);
                        self.dial(eid, dr, v.v[0], &cfg)
                    } else {
                        self.slider(eid, b.mid_strip(22.0), v.v[0], &cfg)
                    };
                    c.take(self, &e.resp);
                    self.editor_node(eid, d, v, &e, if d.kind == ParamKind::Angle { Role::Knob } else { Role::Slider });
                    emit(&mut c.acts, d, v, &e, 0);
                }
                let nid = self.id_of("value");
                let n = self.number(nid, nr, v.v[0], &cfg);
                c.take_number(self, &n, nid, 0);
                self.number_node(nid, d, v, &n, 0);
                self.emit_number(&mut c.acts, d, v, &n, nid, 0);
            }
            ParamKind::Vec2 | ParamKind::Vec3 | ParamKind::Vec4 => {
                let n = d.kind.comps();
                let cols = if n == 4 { 2 } else { n };
                let auto = d.is_auto(v);
                // Every component shows its unit or none does.
                // the link of two components stands between them
                let (gap, pad) = if d.ratio { (18.0, 2.0) } else { (4.0, 4.0) };
                let cell_w = (body.w - gap * (cols - 1) as f32) / cols as f32;
                let f = d.fmt();
                let uw = if d.unit.is_empty() { 0.0 } else { self.draw.text.width(d.unit, T10) + 3.0 };
                let bare = (0..n).any(|i| {
                    let name = d.comp_names.get(i).copied().unwrap_or("");
                    let pw = if name.is_empty() { 0.0 } else { self.draw.text.width(name, T10).ceil() + 4.0 };
                    self.draw.text.width(&f.number(v.v[i]), N11) + uw > cell_w - 2.0 * pad - pw + 6.0
                });
                for i in 0..n {
                    let line = rect(body.x, body.y + (i / cols) as f32 * dim::ROW, body.w, dim::ROW);
                    let cell = line.cols_n(cols, gap)[i % cols].mid_strip(20.0);
                    let name = d.comp_names.get(i).copied().unwrap_or("");
                    let nid = self.comp_id(d, i);
                    let o = self.number(nid, cell, v.v[i], &NumCfg { prefix: name, def: d.def[i], bare: bare && !d.unit.is_empty(), unit_col: 0.0, pad, auto: auto.then_some(v.result.map(|r| r[i])), ..cfg });
                    c.take_number(self, &o, nid, i);
                    self.number_node(nid, d, v, &o, i);
                    self.emit_number(&mut c.acts, d, v, &o, nid, i);
                }
                if d.ratio && n == 2 {
                    let at = rect(body.x + cell_w, body.y, gap, dim::ROW).centered(18.0, 18.0);
                    let cap = Caption::keyed("ratio", tr("ui.keep_ratio").text);
                    if IconButton::new(if v.ratio { "link" } else { "unlink" }, cap).small().on(v.ratio).at(at).show(self).clicked {
                        c.acts.push(ParamAct::Ratio(!v.ratio));
                    }
                }
            }
            ParamKind::Bool => {
                let mut on = v.v[0] > 0.5;
                let tr = row.align(26.0, dim::CTL, 1.0, 0.5);
                let id = self.id_of("value");
                let key = self.list_asked(id).is_some() && self.is_enabled();
                if key {
                    on = v.mixed || !on;
                }
                if Toggle::new(Caption::keyed("value", d.name)).bare().mixed(v.mixed).at(tr).tip(d.help).show(self, &mut on).changed || key {
                    c.acts.push(ParamAct::Set { v: [on as u32 as f32, 0.0, 0.0, 0.0], comps: 1, delta: None, phase: EditPhase::Once });
                }
            }
            ParamKind::Choice => self.choice_body(row, d, v, &mut c.acts),
            ParamKind::Color => {
                let mut b = row;
                // Too narrow for the number: the swatch alone.
                let wide = b.w >= 18.0 + 6.0 + 64.0;
                let hex = b.cut_r(if wide { 72.0f32.min(b.w - 24.0) } else { 0.0 }).mid_strip(20.0);
                if wide {
                    b.cut_r(6.0);
                }
                let sw = b.cut_r(18.0).centered(18.0, 18.0);
                let cur = Color::from_array(v.v);
                let (so, n) = self.swatch_edit("swatch", d.name, sw, cur, Color::from_array(d.def), v.mixed);
                c.take_field(self, &so);
                if let Some((n, phase)) = n {
                    c.acts.push(ParamAct::Set { v: n.to_array(), comps: 0xf, delta: None, phase });
                }
                if let Some(n) = wide.then(|| self.hex_edit("hex", d.name, hex, cur, v.mixed)).flatten() {
                    c.acts.push(ParamAct::Set { v: n.to_array(), comps: 0xf, delta: None, phase: EditPhase::Once });
                }
            }
            ParamKind::Text => self.text_body(body, row, d, v, &mut c.acts),
        }
    }
    fn choice_body(&mut self, row: Rect, d: &ParamDesc, v: &ParamVal, acts: &mut Vec<ParamAct>) {
        let mut i = v.v[0].round().max(0.0) as usize;
        let given = (i, v.mixed);
        let widths: Vec<f32> =
            d.choices.iter().map(|c| if c.icon.is_empty() { self.draw.text.width(c.text, T11.weight(500)).max(self.draw.text.width(c.key, T11.weight(500))) + 16.0 } else { 28.0 }).collect();
        // (with its key: what is too long in English is a list in every language)
        let widest = widths.iter().fold(0f32, |a, b| a.max(*b));
        // (one alone is no choice between segments: its list says what there is)
        let fits = (2..=3).contains(&d.choices.len()) && widest <= 72.0 && widest * d.choices.len() as f32 <= row.w;
        let cr = row.mid_strip(dim::CTL);
        let cap = Caption::keyed("value", d.name);
        let mut preview = None;
        let changed = if fits {
            let o = Segmented::new(cap, d.choices).mixed(v.mixed).at(cr).show(self, &mut i);
            let id = self.id_of("value");
            o.changed || self.segment_list(id, cr, d, v.mixed, &mut i, &mut preview)
        } else {
            let dd = Dropdown::new(cap, d.choices).mixed(v.mixed).at(cr).tip(d.help);
            let dd = if d.choices.len() > 15 { dd.searchable() } else { dd };
            dd.show_preview(self, &mut i, &mut preview).changed
        };
        // Hovering a choice previews it without a history step (G-81).
        let preview = preview.filter(|_| d.preview);
        let st = self.id_of("preview");
        let had = *self.state::<Option<usize>>(st);
        // what there was before the first preview, and whether it was several values
        let was = if had.is_some() { *self.state::<(usize, bool)>(st.child("was")) } else { given };
        if changed {
            *self.state::<Option<usize>>(st) = None;
            let phase = match had {
                None => EditPhase::Once,
                Some(_) if (i, false) == was => EditPhase::Cancel,
                Some(_) => EditPhase::End,
            };
            acts.push(ParamAct::Set { v: [i as f32, 0.0, 0.0, 0.0], comps: 1, delta: None, phase });
        } else if preview != had {
            *self.state::<Option<usize>>(st) = preview;
            let (x, phase) = match (had, preview) {
                (None, Some(p)) => (p, EditPhase::Begin),
                (Some(_), Some(p)) => (p, EditPhase::Change),
                _ => (was.0, EditPhase::Cancel),
            };
            *self.state::<(usize, bool)>(st.child("was")) = was;
            acts.push(ParamAct::Set { v: [x as f32, 0.0, 0.0, 0.0], comps: 1, delta: None, phase });
        }
    }
    /// Segments have no list; asked for by a key or by the name of the parameter they open one like any choice.
    fn segment_list(&mut self, id: Id, r: Rect, d: &ParamDesc, mixed: bool, i: &mut usize, preview: &mut Option<usize>) -> bool {
        let pid = id.child("list");
        if let Some(step) = self.list_asked(id) {
            self.open_menu_at(pid, id, rect(r.x, r.b(), r.w, 0.0));
            *self.state::<usize>(pid) = *i;
            let free = |k: &usize| d.choices[*k].reason.is_none();
            let hi = match step {
                1 => (*i + 1..d.choices.len()).find(free),
                -1 => (0..*i).rev().find(free),
                _ => None,
            };
            let st = self.state::<MenuState>(pid);
            st.hi = hi.or((!mixed).then_some(*i));
            (st.keyboard, st.touched) = (true, step != 0);
        }
        if !self.popup_open(pid) {
            return false;
        }
        // (what is previewed may be the value meanwhile)
        let began = *self.state::<usize>(pid);
        let menu = Menu::choices(d.choices, (!mixed).then_some(began));
        let picked = self.menu_popup(pid, rect(r.x, r.b(), r.w, 0.0), Side::Below, r.w, &menu).is_some();
        let st = self.state_ref::<MenuState>(pid);
        let (pick, hi) = (st.and_then(|s| s.picked), st.filter(|s| s.touched).and_then(|s| s.hi));
        *preview = hi.filter(|_| self.popup_open(pid));
        let Some(p) = pick.filter(|_| picked).filter(|p| mixed || *p != began || *p != *i) else { return false };
        *i = p;
        true
    }
    /// A list that was asked for without the pointer (Return, an arrow, a double-click on its name), as soon as its control is drawn.
    pub(crate) fn list_asked(&mut self, id: Id) -> Option<i32> {
        self.m.open_list.take_if(|x| x.0 == id).map(|x| x.1)
    }
    fn text_body(&mut self, body: Rect, row: Rect, d: &ParamDesc, v: &ParamVal, acts: &mut Vec<ParamAct>) {
        // several texts are no text: what is typed replaces all of them
        let mut s = if v.mixed { String::new() } else { v.text.to_string() };
        // one line is said when it is done, not letter by letter (a name that is empty for a moment is no name); several lines are seen as they are typed
        let (fid, hid) = (self.id_of("value"), self.id_of("value").child("held"));
        if !d.multiline {
            let editing = self.is_editing(fid);
            let held = self.state::<Option<(String, String)>>(hid);
            match held {
                Some((t, was)) if editing && *was == v.text => s = t.clone(),
                _ => *held = None,
            }
        }
        // what an empty text means stands in the empty field
        let f = TextField::new(Caption::keyed("value", d.name)).mixed(v.mixed).tip(d.help).placeholder(if v.mixed { "—" } else { d.help });
        let o = if d.multiline {
            f.multiline(3.0, 8.0).at(body.pad(0.0, 1.0, 0.0, 1.0)).show(self, &mut s)
        } else {
            f.at(row.mid_strip(dim::CTL)).show(self, &mut s)
        };
        if !(o.changed || o.ended || o.cancelled) {
            return;
        }
        if !d.multiline {
            let held = self.state::<Option<(String, String)>>(hid);
            if o.cancelled {
                *held = None;
            } else if o.ended {
                *held = None;
                if s != v.text && !(v.mixed && s.is_empty()) {
                    acts.push(ParamAct::Text { s, phase: EditPhase::Once });
                }
            } else {
                *held = Some((s, v.text.to_string()));
            }
            return;
        }
        let st = self.state::<bool>(o.id.child("typing"));
        let first = !*st;
        *st = !(o.ended || o.cancelled);
        let phase = match (o.cancelled, o.ended, first) {
            (true, _, _) => EditPhase::Cancel,
            (_, true, true) => EditPhase::Once,
            (_, true, false) => EditPhase::End,
            (_, _, true) => EditPhase::Begin,
            _ => EditPhase::Change,
        };
        if v.mixed && s.is_empty() {
            return;
        }
        if s != v.text || phase.finishes() && !first {
            acts.push(ParamAct::Text { s, phase });
        }
    }
    /// Values and links dropped on the row.
    fn param_drops(&mut self, r: Rect, d: &ParamDesc, v: &ParamVal, addr: &str, acts: &mut Vec<ParamAct>) {
        if !self.dragging_any() || !self.is_enabled() {
            return;
        }
        if let Some(p) = self.dragged::<ParamDrag>().filter(|p| p.addr != addr) {
            let text = if p.kind == ParamKind::Color || p.kind == ParamKind::Text || p.kind == ParamKind::Choice {
                p.text.clone()
            } else if p.def != d.def && d.kind.numeric() && p.kind.comps() == d.kind.comps() {
                // parameters with different neutral values take the deviation from it, not the number: gain 1.1 is lift 0.1
                nums(&std::array::from_fn(|i| d.def[i] + p.v[i] - p.def[i]), p.kind.comps())
            } else {
                nums(&p.v, p.kind.comps())
            };
            let res = convert_value(d, v, &text);
            let ok = res.is_ok();
            if let Some(x) = self.drop_target::<ParamDrag>(r, |_| ok) {
                if x.over {
                    self.drop_mark(r.inset(1.0));
                    self.set_hint(&format!("{} → {}", p.text, d.name));
                }
                if let (true, Ok(n)) = (x.dropped, res) {
                    acts.push(ParamAct::Set { v: n, comps: 0xf, delta: None, phase: EditPhase::Once });
                }
            } else if self.over(r) {
                if let Err(e) = res {
                    self.drag_plate(&e, true);
                    self.set_hint(&e);
                }
            }
        }
        if let Some(l) = self.dragged::<LinkDrag>().filter(|l| l.addr != addr) {
            if let Some(x) = self.drop_target::<LinkDrag>(r, |_| true) {
                if x.over {
                    self.drop_mark(r.inset(1.0));
                    self.set_hint(&format!("{} → {}", l.addr, d.name));
                }
                if x.dropped {
                    // The dragged parameter follows this one: told to the application with both addresses.
                    self.post(LinkRequest { follower: l.addr.clone(), source: addr.to_string() });
                }
            }
        }
    }
    fn param_menu(&mut self, row: &Response, d: &ParamDesc, v: &ParamVal, addr: &str, acts: &mut Vec<ParamAct>) {
        let pid = row.id.child("ctx");
        // A right press on any part of the row opens the menu of the parameter.
        if self.input.pressed.is_some_and(|p| p.0 == MouseButton::Right || (p.0 == MouseButton::Left && self.input.mods.ctrl()))
            && self.over(row.rect)
            && !self.any_popup()
            && !self.m.fleeting
        {
            self.choose_subject(addr);
            self.open_context_menu(pid);
        }
        if let Some(p) = self.param_menu_at(pid, d, v, addr) {
            let num = self.id_of(if d.kind.comps() > 1 && d.kind.numeric() { d.comp_names[0] } else { "value" });
            self.param_do(&p, d, v, addr, num, 0, acts);
        }
    }
    /// The menu of a parameter while it is open, and what was chosen in it. A place that is not its row (a row of keyframes) opens it with
    /// `open_context_menu(pid)` and gives what was chosen to `verb_of_param`.
    pub fn param_menu_at(&mut self, pid: Id, d: &ParamDesc, v: &ParamVal, addr: &str) -> Option<String> {
        if !self.popup_open(pid) {
            return None;
        }
        let animated = v.key != KeyState::None;
        let locked = v.reason.map(str::to_string);
        let avail = |id: &str| -> Result<(), String> {
            match id {
                "object.open" | "object.edit" if d.kind.numeric() || matches!(d.kind, ParamKind::Color | ParamKind::Text | ParamKind::Choice | ParamKind::Bool) => {
                    locked.clone().map_or(Ok(()), Err)
                }
                "object.copy" | "object.duplicate" => Ok(()),
                "object.paste" | "object.enable" => locked.clone().map_or(Ok(()), Err),
                "object.reset" if d.is_modified(v) || v.mixed => locked.clone().map_or(Ok(()), Err),
                "object.reset" => Err(tr("ui.is_default").text.into()),
                "object.remove" if animated || v.source != Source::Own => locked.clone().map_or(Ok(()), Err),
                "object.remove" if self.m.verbs_go_up => Err(String::new()),
                "object.remove" => Err(tr("ui.no_drivers").text.into()),
                // a parameter has neither: they are left out (G-24)
                _ => Err(String::new()),
            }
        };
        let no_anim = (!d.animatable).then(|| tr("ui.not_animatable").text);
        let none = tr("ui.no_more_keys").text;
        let extra = Menu::new()
            .local("keyframe.set")
            .unavailable(no_anim)
            .local("keyframe.prev")
            .unavailable(no_anim.or((!v.prev).then_some(none)))
            .local("keyframe.next")
            .unavailable(no_anim.or((!v.next).then_some(none)))
            .local("param.expression")
            .unavailable(no_anim.filter(|_| d.kind != ParamKind::Text))
            .cmd("surface.learn");
        let menu = Menu::object(tr("ui.kind_param").text, d.name, addr, &avail, extra);
        self.context_menu_at(pid, || menu)
    }
    /// Object verbs reach the subject (GT-3).
    fn param_verbs(&mut self, d: &ParamDesc, v: &ParamVal, num: Id, comp: usize, acts: &mut Vec<ParamAct>) {
        let Some((c, CmdPhase::Press | CmdPhase::Tap)) = self.peek_command() else { return };
        let c = c.to_string();
        const MINE: &[&str] = &["keyframe.set", "keyframe.prev", "keyframe.next", "param.expression"];
        if !(c.starts_with("object.") || MINE.contains(&c.as_str())) {
            return;
        }
        // (an edge, or a slider that is no parameter, has the keyboard: it is stepped, whoever is drawn before it)
        if c.starts_with("object.nudge") && self.value_has_keys() && self.m.part.as_ref().or(self.m.part_was.as_ref()).is_none() {
            return;
        }
        if let (Some(why), false) = (v.reason, matches!(c.as_str(), "object.copy" | "object.address" | "object.why")) {
            self.command(&c);
            let s = format!("{} · {why}", self.cmds.label(&c));
            self.say(&s);
            return;
        }
        let pastes = matches!(c.as_str(), "object.paste" | "object.pasteOnto");
        if self.m.verbs_go_up && (matches!(c.as_str(), "object.reset" | "object.enable" | "object.copy" | "object.duplicate") || pastes && self.plat.clipboard_data(PARAM_TYPE).is_none()) {
            return;
        }
        // (whoever walks through the values by keys types into them)
        if self.m.part_is_lit && (matches!(c.as_str(), "object.remove" | "object.removeClose") || c == "object.edit" && !self.value_has_keys()) {
            return;
        }
        // (all of its panel waits)
        if let (Some(why), false) = (self.unavailable_reason().map(str::to_string), matches!(c.as_str(), "object.copy" | "object.address" | "object.why")) {
            self.command(&c);
            let s = format!("{} · {why}", self.cmds.label(&c));
            self.say(&s);
            return;
        }
        if matches!(c.as_str(), "object.solo" | "object.cut") || self.follows() && matches!(c.as_str(), "object.copy" | "object.remove" | "object.removeClose") {
            return;
        }
        // objects on the clipboard are for what the parameter belongs to
        if matches!(c.as_str(), "object.paste" | "object.pasteOnto") && self.plat.clipboard_data(PARAM_TYPE).is_none() {
            if self.plat.clipboard_text().is_some_and(|t| t.trim_start().starts_with("{\"")) {
                return;
            }
        }
        self.command(&c);
        let addr = self.subject().to_string();
        self.param_do(&c, d, v, &addr, num, comp, acts);
    }
    #[allow(clippy::too_many_arguments)]
    fn param_do(&mut self, id: &str, d: &ParamDesc, v: &ParamVal, addr: &str, num: Id, comp: usize, acts: &mut Vec<ParamAct>) {
        self.answers(|ui| ui.param_verb(id, d, v, addr, num, comp, acts))
    }
    /// `comp`: the component that a nudge is for.
    #[allow(clippy::too_many_arguments)]
    fn param_verb(&mut self, id: &str, d: &ParamDesc, v: &ParamVal, addr: &str, num: Id, comp: usize, acts: &mut Vec<ParamAct>) {
        if id.starts_with("object.nudge") {
            self.m.nudged = self.pass_no();
        }
        let from = v.result.filter(|_| d.is_auto(v)).unwrap_or(v.v);
        let nudge = |k: f32| -> ParamAct {
            let x = from[comp] + k;
            let x = if d.kind == ParamKind::Int { x.round() } else { crate::core::value::quantize(x, d.fmt().decimals.max(3)) };
            let refused = x < d.min || x > d.max;
            let mut acts = vec![];
            // the same as a drag: linked components keep their ratio
            let base = ParamVal { v: from, ..*v };
            let to = if refused && !v.mixed { from[comp] } else { x };
            let o = NumOut { phase: Some(EditPhase::Once), relative: true, ..NumOut::new(to, Response::new(Id::NONE, Rect::default())) };
            emit(&mut acts, d, &base, &o, comp);
            acts.pop().unwrap_or(ParamAct::Why)
        };
        let refuse = |ui: &mut Ui, why: &str| {
            let t = format!("{} · {why}", ui.cmds.label(id));
            ui.say(&t);
        };
        if id.starts_with("object.nudge") && d.kind.numeric() && !v.mixed {
            let at = if id.contains("Back") { v.v[comp] <= d.min } else { v.v[comp] >= d.max };
            if at {
                return refuse(self, &allowed(&d.range_text().unwrap_or_default()));
            }
        }
        match id {
            "object.reset" => self.param_reset(d, v, acts),
            "object.enable" => acts.push(ParamAct::Enable(v.off)),
            "object.edit" | "object.open" => self.param_open(d, num),
            "object.copy" => {
                let raw = nums(&v.v, d.kind.comps().max(1));
                let text = d.text_of(v);
                self.plat.set_clipboard(&[(PARAM_TYPE, raw.into_bytes())], Some(&text));
                self.set_hint(&format!("{} {text}", d.name));
                acts.push(ParamAct::Copied);
            }
            "object.paste" | "object.pasteOnto" => {
                if d.kind == ParamKind::Text {
                    if let Some(s) = self.plat.clipboard_text() {
                        acts.push(ParamAct::Text { s, phase: EditPhase::Once });
                    }
                    return;
                }
                // `⌥⌘V` is the value alone
                let keys = self.plat.clipboard_data(PARAM_KEYS_TYPE).and_then(|b| String::from_utf8(b).ok()).filter(|_| id == "object.paste");
                if let (Some(k), true) = (keys, d.animatable) {
                    acts.push(ParamAct::PasteKeys(k));
                    return;
                }
                let raw = if d.kind == ParamKind::Color {
                    None
                } else {
                    self.plat.clipboard_data(PARAM_TYPE).and_then(|b| String::from_utf8(b).ok())
                };
                let s = raw.or_else(|| self.plat.clipboard_text()).unwrap_or_default();
                match convert_value(d, v, &s) {
                    Ok(n) => acts.push(ParamAct::Set { v: n, comps: 0xf, delta: None, phase: EditPhase::Once }),
                    Err(e) => refuse(self, &e),
                }
            }
            "object.duplicate" => acts.push(ParamAct::Pin),
            "object.remove" | "object.removeClose" if v.key == KeyState::None && v.source == Source::Own => {
                // (of photos: no value has anything that could be removed)
                let why = format!("{} · {}", self.cmds.label(id), tr(if self.m.verbs_go_up { "ui.value_stays" } else { "ui.no_drivers" }));
                self.set_hint(&why);
            }
            "object.remove" | "object.removeClose" if v.key == KeyState::None && v.source == Source::Own => {
                refuse(self, tr("ui.no_drivers").text)
            }
            "param.expression" => acts.push(ParamAct::Formula),
            "object.remove" | "object.removeClose" => acts.push(ParamAct::ClearDrivers),
            "object.why" => acts.push(ParamAct::Why),
            "object.address" => self.plat.set_clipboard_text(addr),
            "object.nudgeBack" if d.kind.numeric() => acts.push(nudge(-d.nudge())),
            "object.nudgeForward" if d.kind.numeric() => acts.push(nudge(d.nudge())),
            "object.nudgeBackFine" if d.kind.numeric() => acts.push(nudge(-d.nudge() * grammar::FINE)),
            "object.nudgeForwardFine" if d.kind.numeric() => acts.push(nudge(d.nudge() * grammar::FINE)),
            "object.nudgeBackStepped" | "object.nudgeForwardStepped" if d.kind.numeric() => {
                let s = d.targets();
                let k = s.size() * if id.contains("Back") { -1.0 } else { 1.0 };
                acts.push(nudge(s.land(v.v[comp] + k) - v.v[comp]));
            }
            "keyframe.set" if d.animatable => acts.push(ParamAct::Key),
            "keyframe.prev" if v.prev => acts.push(ParamAct::KeyPrev),
            "keyframe.next" if v.next => acts.push(ParamAct::KeyNext),
            "keyframe.set" => refuse(self, tr("ui.not_animatable").text),
            "keyframe.prev" | "keyframe.next" => refuse(self, tr("ui.no_more_keys").text),
            _ => refuse(self, tr("ui.not_for_param").text),
        }
    }
    pub(crate) fn param_tip(&mut self, o: &Response, d: &ParamDesc, v: &ParamVal) {
        if !o.hovered {
            return;
        }
        let mut sub = String::new();
        let mut add = |s: &str| {
            if !s.is_empty() {
                if !sub.is_empty() {
                    sub.push('\n');
                }
                sub.push_str(s);
            }
        };
        add(v.reason.unwrap_or(""));
        add(d.help);
        add(&d.range_text().unwrap_or_default());
        if !self.m.no_addresses {
            add(v.addr)
        }
        self.tooltip(o, d.name, None, (!sub.is_empty()).then_some(sub.as_str()));
    }
    /// `what`: the words for where the pointer is: on the name, between the parts, where nothing is dragged, or on the value.
    fn param_hint(&mut self, row: &Response, d: &ParamDesc, what: &'static str) {
        if !self.over_free(row.rect) || self.refused_in(row.rect) {
            return;
        }
        if let Some(why) = self.unavailable_reason().map(str::to_string) {
            self.set_hint(&format!("{} · {why}", d.name));
        } else if d.kind.numeric() {
            let s = format!("{} · {}", d.name, tr(what).text);
            self.set_hint(&s);
        } else {
            self.set_hint(d.name);
        }
    }
    /// Tooltip of a control that runs a command.
    pub(crate) fn cmd_tip(&mut self, o: &Response, id: &str) {
        if !o.hovered {
            return;
        }
        let name = self.cmds.label(id);
        let key = self.cmds.shortcut(id);
        let why = self.unavailable_reason().map(str::to_string);
        self.tooltip(o, &name, key, why.as_deref());
        self.set_hint(&name);
    }
    pub(crate) fn number_node(&mut self, id: Id, d: &ParamDesc, v: &ParamVal, o: &NumOut, c: usize) {
        let val = match () {
            _ if v.mixed => "—".into(),
            _ if d.is_auto(v) => v.result.map_or(tr("ui.auto").text.into(), |r| format!("{} {}", tr("ui.auto").text, d.fmt().full(r[c]))),
            _ if v.source == Source::Auto => format!("{} {}", tr("ui.auto").text, d.fmt().full(o.v)),
            _ if v.exact.is_some() && o.v == v.v[c] => v.exact.map(super::number::digits).unwrap_or_default(),
            _ => d.fmt().full(o.v),
        };
        let key = if d.kind.comps() > 1 { d.comp_names.get(c).copied().unwrap_or("value") } else { "value" };
        let name = if d.kind.comps() > 1 { format!("{} {key}", d.name) } else { d.name.into() };
        self.node(id, key, o.resp.rect, Role::Number, &name, |n| {
            n.value(val).desc(d.help).hit(number_hit(o.resp.rect));
            n.addr = v.addr.into();
            n.reset = true;
        });
    }
    pub(crate) fn editor_node(&mut self, id: Id, d: &ParamDesc, v: &ParamVal, o: &NumOut, role: Role) {
        let val = match () {
            _ if v.mixed || d.is_auto(v) => d.text_of(v),
            _ if v.source == Source::Auto => format!("{} {}", tr("ui.auto").text, d.fmt().full(o.v)),
            _ => d.fmt().full(o.v),
        };
        self.node(id, "slider", o.resp.rect, role, d.name, |n| {
            n.value(val).desc(d.help);
            n.addr = v.addr.into();
            n.reset = true;
            n.min_hit = 18.0;
        });
    }
    pub(crate) fn emit_number(&mut self, acts: &mut Vec<ParamAct>, d: &ParamDesc, v: &ParamVal, o: &NumOut, id: Id, c: usize) {
        if o.expr {
            let s = self.number_text(id);
            acts.push(ParamAct::Expr(s));
            return;
        }
        if let Some(x) = o.exact {
            acts.push(ParamAct::Exact(x));
            return;
        }
        emit(acts, d, v, o, c);
    }
    /// Parameter bound to a variable of the interface itself (settings, zoom, card size). `changed`/`began`/`ended` follow the gesture.
    pub fn param<T: ParamValue>(&mut self, d: &ParamDesc, value: &mut T) -> Response {
        self.param_look(Place::Auto, ParamLook::Row, d, value)
    }
    /// Same with a presentation and placement.
    pub fn param_look<T: ParamValue>(&mut self, place: Place, look: ParamLook, d: &ParamDesc, value: &mut T) -> Response {
        self.param_look_of(place, look, d, value, "")
    }
    /// The same of a value that has an address: pressed, that is the subject (and what it belongs to), not the path of the row.
    pub fn param_look_of<T: ParamValue>(&mut self, place: Place, look: ParamLook, d: &ParamDesc, value: &mut T, addr: &str) -> Response {
        let text = value.text();
        let val = ParamVal { text: &text, addr, ..ParamVal::new(value.get()) };
        let (w, h) = match look {
            ParamLook::Row => (0.0, row_height(self, d, &val)),
            ParamLook::Inline => (220.0, dim::CTL),
            ParamLook::Strip => (120.0, dim::CTL),
            ParamLook::Knob => (44.0, 60.0),
            ParamLook::Fader => (44.0, 180.0),
        };
        let r = match (place, look) {
            (Place::At(r), _) => r,
            (Place::W(w), _) => self.alloc(w, h),
            (Place::Auto, ParamLook::Row) | (Place::Fill, _) => self.alloc_fill(h),
            (Place::Auto, _) => self.alloc(w, h),
        };
        let mut o = Response::new(Id::NONE, r);
        for a in self.param_at(r, d, &val, look) {
            let phase = match a {
                ParamAct::Set { v, phase, .. } => {
                    value.set(v);
                    phase
                }
                ParamAct::Text { s, phase } => {
                    value.set_text(&s);
                    phase
                }
                ParamAct::Reset => {
                    if d.kind == ParamKind::Text {
                        value.set_text("")
                    } else {
                        value.set(d.def)
                    }
                    EditPhase::Once
                }
                ParamAct::Expr(s) => match crate::core::value::parse_number(&s, value.get()[0] as f64, d.unit) {
                    Some(x) => {
                        value.set([x as f32, 0.0, 0.0, 0.0]);
                        EditPhase::Once
                    }
                    None => continue,
                },
                _ => continue,
            };
            o.changed = true;
            o.began |= phase.starts();
            o.ended |= phase.finishes();
            o.cancelled |= phase == EditPhase::Cancel;
            self.relayout();
        }
        o
    }
    /// `Tab` goes to the next parameter (G-35).
    pub(crate) fn param_tab(&mut self) {
        let back = match self.peek_command() {
            Some(("param.next", CmdPhase::Press)) => false,
            Some(("param.prev", CmdPhase::Press)) => true,
            _ => return,
        };
        self.any_command();
        if let Some(a) = self.param_beside(None, back) {
            self.choose_subject(&a);
        }
    }
    /// Address of the parameter after (before) one, by default the subject. Parameters of objects and settings of the interface (zoom,
    /// card size) are two rounds: from a clip Tab goes to the clip's parameters.
    fn param_beside(&self, from: Option<&str>, back: bool) -> Option<String> {
        let from = from.unwrap_or(self.subject());
        let own = from.starts_with("ui:");
        let base = |p: &&ParamReg| self.m.layers[p.layer as usize].popup.is_none();
        let list: Vec<&str> = self.m.params.iter().filter(base).map(|p| p.addr.as_str()).filter(|a| a.starts_with("ui:") == own).collect();
        let n = list.len();
        if n == 0 {
            return None;
        }
        let i = list.iter().position(|a| *a == from);
        Some(match (i, back) {
            (Some(i), false) => list[(i + 1) % n],
            (Some(i), true) => list[(i + n - 1) % n],
            (None, false) => list[0],
            (None, true) => list[n - 1],
        }
        .to_string())
    }
    /// Tab while typing: the next number of the same parameter, then the next parameter. Focus and subject are one cursor. False when the
    /// editor is no parameter's.
    pub(crate) fn param_tab_from(&mut self, id: Id, back: bool) -> bool {
        let Some((p, k)) = self.m.params.iter().enumerate().find_map(|(p, r)| Some((p, r.nums[..r.count].iter().position(|n| *n == id)?))) else {
            return false;
        };
        let r = &self.m.params[p];
        let beside = if back { k.checked_sub(1) } else { Some(k + 1).filter(|k| *k < r.count) };
        match beside.map(|b| r.nums[b]) {
            Some(n) => self.open_number(n),
            None => {
                let addr = r.addr.clone();
                self.set_focus(Id::NONE, false);
                if let Some(a) = self.param_beside(Some(&addr), back) {
                    self.choose_subject(&a);
                    self.m.type_into = Some((a, back));
                    self.m.type_opens = false;
                    self.relayout();
                }
            }
        }
        true
    }
}
/// The user dropped the link glyph of `follower` on `source` (collect with `ui.drain::<LinkRequest>()`).
#[derive(Clone, Debug, PartialEq)]
pub struct LinkRequest {
    pub follower: String,
    pub source: String,
}
/// Context of one parameter while its editor is drawn. Presses, double clicks and ⌥-drags on any part of it mean the parameter: pass the
/// response of every part through `take`.
pub struct ParamCtx {
    pub row: Response,
    /// This parameter is the subject.
    pub subject: bool,
    pub acts: Vec<ParamAct>,
    /// Id of the number that Enter opens.
    pub(crate) num: Id,
    pressed: bool,
    open: bool,
    carry: Option<Response>,
    /// The pointer is on the name, which is chosen but not dragged.
    on_name: bool,
    /// The pointer is on a part that has no name beside it (`take_part`).
    on_part: bool,
    /// It has a number to type or a colour to choose, which a click opens: a double-click on its name or on what shows it puts it back (G-31). What has
    /// none (a list, a switch, a text) opens by its name too.
    named: bool,
    back: bool,
    /// The components that are put back: those of the part that was double-clicked (0: all of them).
    back_of: u8,
    /// What opens was opened by a click on its number (`take_number`).
    clicked: bool,
    /// The component that `[` and `]` change: the one of the part that has the keyboard, else the first.
    pub(crate) keys: Option<usize>,
    /// The component whose number, dial or bar was pressed in this pass.
    comp: Option<usize>,
}
impl ParamCtx {
    /// This part shows that component.
    pub(crate) fn part(&mut self, ui: &Ui, o: &Response, comp: usize) {
        if ui.has_focus(o.id) {
            self.keys = Some(comp);
        }
    }
    /// A handle that is drawn elsewhere shows that component: the keys of the parameter are for it.
    pub fn part_keys(&mut self, ui: &Ui, o: &Response, comp: usize) {
        self.part(ui, o, comp)
    }
    /// The name of the parameter: chooses it, puts it back (opens it, where there is no number), carries its value with ⌥.
    pub fn take_name(&mut self, ui: &mut Ui, o: &Response) {
        let was = self.open;
        self.take_plain(ui, o);
        if self.named && o.double_clicked {
            (self.open, self.back, self.back_of) = (was, true, 0);
        }
        self.on_name |= o.hovered;
    }
    /// A part that shows the value by its place or its shape: a slider, a knob, a fader, a wheel, a bar, a handle. It is dragged as the value is, and a
    /// double-click on it puts the value back (G-31); its number is typed (`take_number`).
    pub fn take(&mut self, ui: &mut Ui, o: &Response) {
        self.take_of(ui, o, 0)
    }
    /// (as `take`, of a part that shows some of the components: the dial of a wheel, a bar; `comps` as in `ParamAct::Set`, 0 for all)
    pub fn take_of(&mut self, ui: &mut Ui, o: &Response, comps: u8) {
        let was = self.open;
        self.take_plain(ui, o);
        if self.named && o.double_clicked {
            (self.open, self.back, self.back_of) = (was, true, comps);
        }
        self.on_part |= o.hovered;
        if (o.pressed || o.right_clicked) && comps.count_ones() == 1 {
            self.comp = Some(comps.trailing_zeros() as usize)
        }
    }
    /// (as `take`: the fader and the knob of a strip, which have no name beside them)
    pub(crate) fn take_part(&mut self, ui: &mut Ui, o: &Response) {
        self.take(ui, o)
    }
    /// A number, that of the component `comp`: a single click opens it for typing, the one that was meant and not the first of several (G-43); a drag
    /// scrubs it; a double-click puts that component back, as the control beside it does (G-31). (A double-click in a number that was open before
    /// selects all of it.)
    pub(crate) fn take_number(&mut self, ui: &mut Ui, n: &NumOut, id: Id, comp: usize) {
        let o = &n.resp;
        self.take_field(ui, o);
        if o.pressed || o.right_clicked {
            self.comp = Some(comp)
        }
        if n.back {
            (self.open, self.back, self.back_of) = (false, true, 1 << comp.min(3));
        } else if o.clicked && o.button == MouseButton::Left && !ui.is_editing(id) {
            self.num = id;
            self.open = true;
            self.clicked = true;
        }
    }
    /// A field that opens by itself with a single click (the swatch of a colour): it chooses the parameter and carries its value with ⌥.
    pub fn take_field(&mut self, ui: &mut Ui, o: &Response) {
        self.pressed |= o.pressed || o.right_clicked;
        self.drag(ui, o);
    }
    /// Chooses the parameter and carries its value with ⌥; a double-click opens it.
    pub fn take_plain(&mut self, ui: &mut Ui, o: &Response) {
        self.pressed |= o.pressed || o.right_clicked;
        self.open |= o.double_clicked;
        self.drag(ui, o);
    }
    fn drag(&mut self, ui: &mut Ui, o: &Response) {
        let live = ui.drag_source_id() == o.id;
        if (o.drag_started && o.button == MouseButton::Left && grammar::makes_copy(ui.input.mods)) || live {
            self.carry = Some(*o);
        }
    }
}
fn nums(v: &[f32; 4], n: usize) -> String {
    v[..n.clamp(1, 4)].iter().map(f32::to_string).collect::<Vec<_>>().join(" ")
}
/// Turn the result of an editor into an act; linked components keep their ratio.
pub(crate) fn emit(acts: &mut Vec<ParamAct>, d: &ParamDesc, v: &ParamVal, o: &NumOut, c: usize) {
    let Some(phase) = o.phase else { return };
    let mut n = v.v;
    n[c] = o.v;
    let mut comps = 1u8 << c;
    if v.ratio && d.ratio && c < 2 && d.kind.comps() >= 2 {
        let other = 1 - c;
        n[other] = if v.v[c].abs() > 1e-6 { v.v[other] * o.v / v.v[c] } else { o.v };
        n[other] = n[other].clamp(d.min, d.max);
        comps = 3;
    }
    let delta = ((v.mixed || o.spread) && o.relative).then(|| std::array::from_fn(|i| n[i] - v.v[i]));
    acts.push(ParamAct::Set { v: n, comps, delta, phase });
}
/// Width of the number of a parameter: the same for every value.
fn number_width(ui: &mut Ui, d: &ParamDesc) -> f32 {
    let base = match d.kind {
        ParamKind::Int => 44.0,
        _ if matches!(d.unit, "Hz" | "px" | "K") || d.unit.len() > 2 && d.unit.is_ascii() => 72.0,
        _ => 56.0,
    };
    if d.unit.len() <= 3 {
        return base;
    }
    let f = d.fmt();
    let w = ui.draw.text.width(&f.number(d.smin), N11).max(ui.draw.text.width(&f.number(d.smax), N11));
    (w + 3.0 + ui.draw.text.width(d.unit, T10) + 12.0).ceil().max(base)
}
pub(crate) fn row_height(ui: &mut Ui, d: &ParamDesc, v: &ParamVal) -> f32 {
    match d.kind {
        ParamKind::Vec4 => 2.0 * dim::ROW,
        ParamKind::Text if d.multiline => {
            let w = (ui.avail().w - 2.0 * dim::PAD - 134.0).max(60.0);
            let n = ui.draw.text.wrap(v.text, T11, w).lines.len() as f32;
            n.clamp(3.0, 8.0) * T11.lh + 10.0
        }
        _ => dim::ROW,
    }
}
