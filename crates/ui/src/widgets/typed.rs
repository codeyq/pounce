//! Fields that take only some values: numbers, percentages, timecodes, colours in hex (G-43). One behaviour for all of them.
//!
//! Return, Tab, a press elsewhere and a command settle what is typed. A value that does is taken over, and only then does the press or the
//! command mean anything: it finds the object the value was typed for (`Ui::settle`). A value that does not do stays with Return: as it was
//! typed, the field keeps the focus and says below itself what does and that Esc gives the old value back, wherever the pointer is. It holds
//! nothing: who leaves the field leaves it, the press, the key or the command acts, the old value stands, and a toast says what was not taken
//! and offers it again (`Ui::type_again`). Commands that protect the person's work (`Ui::protect`: saving, undo, stopping playback) run
//! beside the open field. Texts that are somebody's own until they end (names, notes) settle in the same way; what they hold is not refused,
//! only full. The gestures of an agent do not make a person leave a field (V-6): there a refused value is told to the agent.
use super::*;
use crate::core::{Event, Key, MouseButton, PopupOpts, Shortcut, Toast, ToastKind, input};
use crate::theme::*;
use pn_base::{Rect, rect};

/// The command that opens the field again that was left with a refused text.
pub const TYPE_AGAIN: &str = "field.again";

#[derive(Default)]
pub(crate) struct Typed {
    pub text: String,
    /// The text stands in place of the value.
    pub live: bool,
    /// Refused and not changed since.
    bad: bool,
    /// What does, from the first refusal until the field closes.
    why: String,
    /// Pass in which it was open last, and the parameter it is for.
    pass: u64,
    param: u64,
}
/// A text that was taken over, until the pass is over: a command can still refuse it.
pub(crate) struct Taken {
    id: Id,
    param: u64,
    text: String,
    why: String,
    pass: u64,
    /// The field can have it again.
    again: bool,
}
/// A refused text that was left: what it takes to type it again.
#[derive(Clone)]
pub(crate) struct Given {
    no: u64,
    id: Id,
    param: u64,
    addr: String,
    text: String,
    why: String,
    /// What the toast says.
    says: String,
    /// Where the field was.
    at: Rect,
    /// The popovers it was in.
    popups: Vec<crate::core::popup::PopupRec>,
    /// The request of an agent that has typed it; 0: none.
    by: u32,
}
/// What a field says below itself.
pub(crate) struct Note {
    z: i32,
    win: crate::core::WindowId,
    id: Id,
    rect: Rect,
    text: String,
    bad: bool,
    esc: bool,
}
impl Taken {
    pub fn is_for(&self, id: Id) -> bool {
        self.id == id
    }
}
impl Typed {
    /// Opens with this text.
    pub fn begin(&mut self, text: String) {
        *self = Typed { text, live: true, ..Default::default() };
    }
}
impl Ui {
    /// A text comes back into this field.
    pub(crate) fn typed_wanted(&self, id: Id) -> bool {
        self.m.reopen.as_ref().is_some_and(|x| x.id == id && x.param == self.m.param)
    }
    /// Whether the field is open: it has the focus, or it lost it in this pass and has to settle.
    pub(crate) fn typed_open(&mut self, id: Id, st: &mut Typed) -> bool {
        if self.left(id) {
            *st = Typed::default();
            return false;
        }
        let (pass, param) = (self.pass_no(), self.m.param);
        if let Some(x) = self.m.reopen.take_if(|x| x.id == id && x.param == param) {
            *st = Typed { text: x.text, live: true, bad: true, why: x.why, pass, param };
            self.focus_back(id);
            // (it may have to come into view)
            self.m.show_field = (id, pass + 40);
        }
        let focused = self.is_editing(id);
        let typed = std::mem::replace(&mut st.live, false);
        let (mine, last) = (st.param == param, st.pass + 1 >= pass);
        st.live = typed && mine && (last || focused);
        if typed && !mine && focused {
            // another object stands here now (nobody pressed anything: an agent chose it); what was typed is not for it
            self.set_focus(Id::NONE, false);
        }
        self.is_enabled() && (self.is_editing(id) || st.live)
    }
    /// Commands that run although what is typed is refused: they protect the person's work.
    pub fn protect(&mut self, cmds: &[&'static str]) {
        self.m.safe.clear();
        self.m.safe.extend_from_slice(cmds);
    }
    pub(crate) fn is_safe(&self, cmd: &str) -> bool {
        self.m.safe.contains(&cmd)
    }
    /// This control runs a command when it is pressed.
    pub fn runs(&mut self, id: Id, cmd: &str) {
        if self.is_safe(cmd) {
            self.m.safe_hits.push(id);
        }
    }
    /// The field that is being typed into.
    pub fn typing_id(&self) -> Id {
        if self.m.typing.is_none() { self.m.typing_was } else { self.m.typing }
    }
    /// What that field is called.
    pub fn typing_name(&self) -> &str {
        &self.m.typing_name
    }
    /// For whom a value that is refused keeps from doing something: the field, what is typed in it, and what it says.
    pub fn refused_text(&self) -> Option<String> {
        let id = self.typing_id();
        let text = self.edited_text().filter(|_| !id.is_none())?;
        let path = self.m.tree.by_id(id).map_or(String::new(), |n| format!(" ({})", n.path));
        let (name, why) = (&self.m.typing_name, &self.m.why);
        Some(format!(
            "the field \"{name}\"{path} holds \"{text}\", which is refused: {why}. It stays there until it is corrected or Esc gives the old value back"
        ))
    }
    /// The question that keeps a press from what lies under it.
    pub(crate) fn question(&self, layer: u16) -> String {
        let name = self.m.tree.nodes.iter().find(|n| n.layer == layer && !n.label.is_empty()).map(|n| n.label.as_str());
        format!("a question is open (\"{}\"); it is answered first", name.unwrap_or("…"))
    }
    /// A question is open that keeps everything else waiting (`Question`), in what was drawn last. `within`: it is asked while something is drawn.
    pub fn asking(&self, within: bool) -> bool {
        let l = if within { &self.m.layers_prev } else { &self.m.layers };
        l.iter().any(|l| l.modal && (crate::core::Z_MODAL..crate::core::Z_PALETTE).contains(&l.z))
    }
    /// Why a press on a widget of the last pass would not be one on it: something lies over it, or a menu would take the press.
    pub fn covered(&self, id: Id) -> Option<String> {
        let n = self.m.tree.by_id(id).filter(|n| !id.is_none() && n.win == self.input.win)?;
        let p = n.center();
        let (layer, hot) = self.pick_in(&self.m.layers, &self.m.hits, p);
        let l = self.m.layers.get(layer as usize)?;
        // (a splitter lies in a layer of its own)
        if layer != n.layer && hot != id {
            if l.modal {
                return Some(self.question(layer));
            }
            let over = self.m.tree.nodes.iter().rev().find(|x| x.layer == layer && x.visible.contains(p));
            let over = self.m.tree.by_id(hot).filter(|_| !hot.is_none()).or(over);
            return Some(format!("{} is covered{}", n.path, over.map_or(String::new(), |x| format!(" by {} \"{}\"", x.path, x.label))));
        }
        let keep = self.m.popups.iter().position(|x| x.id == l.popup).map_or(0, |i| i + 1);
        let menu = keep == 0 && self.m.popups.iter().any(|x| x.menu);
        menu.then(|| "a menu is open: the press would only close it. Choose from it or press Escape first".into())
    }
    /// A field is being typed into (in the last pass, or in this one so far).
    pub fn typing(&self) -> bool {
        !self.m.typing_was.is_none() || !self.m.typing.is_none()
    }
    /// … and lies in this area.
    pub fn typing_in(&self, r: Rect) -> bool {
        self.typing() && r.contains(self.m.typing_rect.center())
    }
    /// For what comes without an event (an agent's request): an open field settles first. None: ask again in the next pass. Some(false): what
    /// is typed is refused, the field stays open.
    pub fn settle_first(&mut self) -> Option<bool> {
        if self.m.typing_was.is_none() || self.writes_card(self.m.typing_was) {
            return Some(true);
        }
        match self.m.settling {
            3 => return Some(false),
            0 => self.m.settling = 1,
            _ => {}
        }
        self.relayout();
        self.repaint();
        None
    }
    /// Let an open field settle in the next pass.
    pub fn settle_soon(&mut self) {
        if self.typing() && self.m.settling == 0 && !self.writes_card(self.typing_id()) {
            self.m.settling = 1;
            self.relayout();
            self.repaint();
        }
    }
    fn typing_into(&mut self, id: Id, r: Rect, name: &str) {
        (self.m.typing, self.m.typing_rect, self.m.typing_message) = (id, r, false);
        self.m.typing_name = name.into();
        let param = self.m.param;
        let addr = self.m.params.iter().rev().find(|p| pn_base::hash64(p.addr.as_bytes(), 0) == param).map_or(String::new(), |p| p.addr.clone());
        let popup = self.current_popup();
        let popups = self.m.popups.iter().position(|p| p.id == popup).map_or(vec![], |i| self.m.popups[..=i].to_vec());
        self.m.typing_for = (param, addr, popups);
    }
    /// The field was left with a refused text: it is closed with its old value in this pass.
    pub(crate) fn left(&mut self, id: Id) -> bool {
        let left = self.m.leave == Some(id);
        if left {
            self.m.leave = None;
        }
        left
    }
    /// The refused text of the open field is given up: the old value stands, and what was typed is offered again (G-43).
    pub fn leave_refused(&mut self) {
        let id = self.typing_id();
        if id.is_none() {
            return;
        }
        let (text, why, again) = match self.m.reopen.take_if(|x| x.id == id) {
            Some(x) => (x.text, x.why, x.again),
            None => (self.edited_text().unwrap_or_default().trim().to_string(), self.m.why.clone(), true),
        };
        self.m.leave = Some(id);
        self.m.focus_pending = None;
        self.set_focus(Id::NONE, false);
        (self.m.typing, self.m.typing_was, self.m.settling) = (Id::NONE, Id::NONE, 0);
        match again {
            true => self.offer_again(id, text, why),
            // a text that its owner does not keep cannot be typed again
            false => self.toast(Toast::new(ToastKind::Error, why)),
        }
    }
    fn offer_again(&mut self, id: Id, text: String, why: String) {
        if text.is_empty() {
            return;
        }
        let name = self.m.typing_name.clone();
        let says = crate::i18n::trf("ui.not_taken", &[("name", &name), ("text", &text), ("why", &why)]);
        let t = Toast::new(ToastKind::Warn, says.as_str()).action(crate::i18n::tr("ui.type_again").text, TYPE_AGAIN).until_next();
        self.toast(t);
        let (param, addr, popups) = self.m.typing_for.clone();
        self.m.given_no += 1;
        let by = self.m.doer.keys;
        self.m.given = Some(Given { no: self.m.given_no, id, param, addr, text, why, says, at: self.m.typing_rect, popups, by });
        self.relayout();
    }
    /// The refused text that was left last, as long as its toast is there: its number, the parameter it was for, what the toast says.
    pub fn refused_left(&self) -> Option<(u64, &str, &str)> {
        self.m.given.as_ref().map(|g| (g.no, g.addr.as_str(), g.says.as_str()))
    }
    /// Where that field was.
    pub fn refused_at(&self) -> Option<Rect> {
        self.m.given.as_ref().map(|g| g.at)
    }
    /// What an agent has typed is not offered to the person.
    pub(crate) fn forget_typed_by_others(&mut self) {
        if self.m.given.as_ref().is_some_and(|g| g.by != 0) {
            self.forget_left()
        }
    }
    /// It cannot be typed again (another project is open).
    pub fn forget_left(&mut self) {
        if self.m.given.take().is_some() {
            self.m.toasts.retain(|r| !r.until_next());
        }
    }
    /// Opens the field that was left with a refused text, with that text and the caret at its end. False when there is none.
    pub fn type_again(&mut self) -> bool {
        let Some(g) = self.m.given.take() else { return false };
        let pass = self.pass_no();
        if !g.popups.is_empty() {
            self.m.popups = g.popups;
            self.m.popups.iter_mut().for_each(|p| p.seen = pass);
        }
        // (its place may have to be gone to first)
        self.m.reopen = Some(Taken { id: g.id, param: g.param, text: g.text, why: g.why, pass: pass + 40, again: true });
        self.m.caret_end = g.id;
        self.m.toasts.retain(|r| !r.until_next());
        self.relayout();
        self.repaint();
        true
    }
    /// What the field holds is for the caller to keep until it ends; `taken` when it ended in this pass. The text that a command refused, and
    /// why, when it came back.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn typed_text(&mut self, id: Id, r: Rect, name: &str, text: &str, editing: bool, ended: bool, again: bool) {
        if editing {
            self.typing_into(id, r, name);
        }
        if ended {
            self.m.taken = Some(Taken { id, param: self.m.param, text: text.into(), why: String::new(), pass: self.pass_no(), again });
        }
    }
    pub(crate) fn text_back(&mut self, id: Id) -> Option<(String, String)> {
        let param = self.m.param;
        self.m.reopen.take_if(|x| x.id == id && x.param == param).map(|x| (x.text, x.why))
    }
    /// The open field: box, text, ring and what it has to say.
    pub(crate) fn typed_box(&mut self, id: Id, r: Rect, inner: Rect, st: &mut Typed, o: &EditOpts) -> (Response, EditOut) {
        let t = self.theme;
        let hair = self.draw.hair();
        let edge = if st.bad { (1.0, t.err) } else { (hair, t.line_firm) };
        self.draw.boxed(r, &crate::render::BoxStyle::new(t.bg_well).radius(R3).border(edge.0, edge.1));
        if self.m.show_field.0 == id {
            // (what lies above it may still take its size; the person's own scroll or press ends it)
            if self.input.scroll.is_some() || self.input.pressed.is_some() || self.pass_no() > self.m.show_field.1 {
                self.m.show_field = (Id::NONE, 0);
            } else if r.intersect(&self.draw.clip_rect()).h < r.h * 0.9 {
                self.reveal(r);
            }
        }
        self.m.refused = !st.why.is_empty();
        let (resp, e) = self.edit_box(id, inner, r, &mut st.text, o);
        self.m.refused = false;
        st.bad &= !e.changed;
        if e.editing && !st.bad {
            self.ring(r, R3);
        }
        if e.commit && !e.cancel {
            let text = st.text.trim().to_string();
            self.m.taken = Some(Taken { id, param: self.m.param, text, why: String::new(), pass: self.pass_no(), again: true });
        }
        if e.commit || e.cancel {
            st.live = false;
        }
        (resp, e)
    }
    /// The text does not do: it stays, and so does the field.
    pub(crate) fn typed_refuse(&mut self, id: Id, st: &mut Typed, e: &EditOut, why: String) {
        let name = self.m.typing_name.clone();
        self.held_back(format!("the field \"{name}\" refuses \"{}\": {why}", st.text.trim()));
        self.plat.beep();
        self.relayout();
        if e.tab != 0 && self.m.settling == 0 {
            // Tab goes on
            let text = st.text.trim().to_string();
            *st = Typed::default();
            return self.offer_again(id, text, why);
        }
        (st.live, st.bad, st.why) = (true, true, why);
        if self.focus().is_none() {
            self.m.focus_pending = None;
            self.focus_back(id);
        }
    }
    /// A command refused what was typed in this pass: the field has the text again and says why. False when nothing was typed.
    pub fn typed_refused(&mut self, why: &str) -> bool {
        let pass = self.pass_no();
        let Some(x) = self.m.taken.take_if(|x| x.pass == pass) else { return false };
        self.m.typing = x.id;
        self.m.focus_pending = None;
        self.focus_back(x.id);
        let name = self.m.typing_name.clone();
        self.held_back(format!("the field \"{name}\" refuses \"{}\": {why}", x.text));
        self.m.why = why.into();
        self.m.reopen = Some(Taken { why: why.into(), ..x });
        self.plat.beep();
        self.relayout();
        true
    }
    /// The field is not there any more (its popover closed): then it is said like any refusal.
    pub(crate) fn end_typed(&mut self) {
        let pass = self.pass_no();
        self.m.leave = None;
        if let Some(x) = self.m.reopen.take_if(|x| x.pass + 1 < pass) {
            self.toast(Toast::new(ToastKind::Error, x.why));
        }
    }
    /// A field in this area says that what is typed in it is refused: that is the hint there.
    pub(crate) fn refused_in(&self, r: Rect) -> bool {
        self.m.notes.iter().any(|n| n.esc && r.contains(n.rect.center()))
    }
    /// End of the pass of an open field.
    pub(crate) fn typed_end(&mut self, id: Id, r: Rect, name: &str, st: &mut Typed) {
        if !st.live {
            (st.bad, st.why) = (false, String::new());
            return;
        }
        (st.pass, st.param) = (self.pass_no(), self.m.param);
        if self.has_focus(id) {
            self.typing_into(id, r, name);
        }
        if !st.why.is_empty() {
            let (why, bad) = (st.why.clone(), st.bad);
            self.field_note(id, r, &why, bad, true);
        }
    }
    /// A line below a field, as long as it is asked for in every pass. It takes no presses and does not depend on the pointer.
    /// `esc`: what is typed is refused, and the way out stands beside the reason.
    pub(crate) fn field_note(&mut self, id: Id, r: Rect, text: &str, bad: bool, esc: bool) {
        if bad {
            self.m.why = text.into();
        }
        let says = if esc { format!("{text} · {}", crate::i18n::tr("ui.esc_restores")) } else { text.to_string() };
        if esc {
            self.set_hint(&says);
        }
        // (a field that is scrolled away says nothing over something else)
        let seen = r.intersect(&self.draw.clip_rect());
        if seen.h < r.h * 0.5 || seen.w < 8.0 {
            return;
        }
        let n = Note { z: self.layer_z(), win: self.window_id(), id, rect: r, text: says, bad, esc };
        self.m.notes.push(n);
    }
    pub(crate) fn draw_notes(&mut self) {
        for n in std::mem::take(&mut self.m.notes) {
            // under the pointer it is the hint, whatever the control says of itself
            if n.esc && n.win == self.input.win && n.rect.contains(self.input.mouse) {
                self.set_hint(&n.text);
            }
            self.in_window(n.win, |ui| ui.paint_note(&n));
        }
    }
    fn paint_note(&mut self, n: &Note) {
        let t = self.theme;
        let p = self.draw.text.wrap(&n.text, T11, 280.0);
        let icon = if n.bad { 18.0 } else { 0.0 };
        let (w, h) = (p.width.ceil() + icon + 16.0, (p.height + 6.0).max(dim::TIP));
        let o = PopupOpts::new(n.rect, w).gap(3.0);
        let r = self.draw.snap_rect(o.place(w, h, self.screen()));
        self.layer(n.z + crate::core::OVERLAY, rect(0.0, 0.0, 0.0, 0.0), false, Id::NONE, |ui| {
            ui.draw_popover(r, R3);
            let mut x = r.x + 8.0;
            if n.bad {
                ui.draw.icon(rect(x - 2.0, r.y + (h - 14.0) * 0.5, 14.0, 14.0), "warning", 12.0, t.err);
                x += icon;
            }
            let mut y = r.y + (h - p.height) * 0.5;
            for l in &p.lines {
                ui.draw.shaped(&l.line, x, ui.draw.snap(y + T11.bl), t.text_1);
                y += p.line_height;
            }
            ui.node(n.id.child("note"), "refused", r, Role::Text, &n.text, |x| {
                x.flag(Flags::SELECTED, n.bad);
            });
        });
    }
    /// Events that mean something else than the field that is being typed into: it settles first, in a pass of its own.
    pub(crate) fn settle(&mut self, events: &mut Vec<Event>, f: &mut dyn FnMut(&mut Ui)) {
        let id = self.m.typing;
        // the release of a press that was not carried out
        for e in events.iter_mut() {
            if let Event::MouseUp { pos, button } = *e {
                if std::mem::take(&mut self.m.unpressed[button as usize]) {
                    *e = Event::MouseMove { pos, delta: pn_base::vec2(0.0, 0.0) };
                }
            }
        }
        if id.is_none() || self.writes_card(id) || !events.iter().any(|e| self.ends_typing(id, e)) {
            return;
        }
        let press = events.iter().find_map(|e| if let Event::MouseDown { pos, .. } = e { Some(*pos) } else { None });
        let under = press.map_or(Id::NONE, |p| self.drawn_at(p).2);
        self.set_focus(Id::NONE, false);
        self.settle_pass(f);
        let refused = self.m.typing == id && self.has_focus(id);
        // a press in a popover that closed with what was typed in it meant nothing else
        let gone = !under.is_none() && !self.popup_open(under);
        if !refused && !gone {
            return;
        }
        let safe = |ui: &mut Ui, e: &Event| match e {
            Event::Command(c) => ui.is_safe(c),
            Event::Key { key, mods, .. } => {
                ui.cmds.lookup(Shortcut { mods: *mods, key: *key }).map(|d| d.id).is_some_and(|c| ui.is_safe(c))
            }
            _ => true,
        };
        if refused {
            // what protects the work runs beside the field; a person who does anything else leaves it; an agent is told
            let ends: Vec<Event> = events.iter().filter(|e| self.ends_typing(id, e)).cloned().collect();
            let beside = ends.iter().all(|e| match e {
                Event::MouseDown { pos, .. } => {
                    let hot = self.drawn_at(*pos).1;
                    self.m.safe_hits.contains(&hot)
                }
                e => safe(self, e),
            });
            if !beside && self.m.doer.by == 0 {
                return self.leave_refused();
            }
            let n = events.len();
            events.retain(|e| safe(self, e));
            let hot = press.map(|p| self.drawn_at(p).1);
            let pressed = hot.is_some_and(|h| !self.m.safe_hits.contains(&h));
            if events.len() < n || pressed {
                // (what was said when the field refused is less)
                self.held_back_by_field();
            }
        } else {
            self.held_back("the press only ended what was being typed, and the popover it was in closed");
        }
        for e in events.iter_mut() {
            if let Event::MouseDown { pos, button, .. } = *e {
                let hot = self.drawn_at(pos).1;
                if gone || !self.m.safe_hits.contains(&hot) {
                    self.m.unpressed[button as usize] = true;
                    *e = Event::MouseMove { pos, delta: pn_base::vec2(0.0, 0.0) };
                }
            }
        }
    }
    /// What the last pass drew at a point: whether it is a question, the widget, the popover it lies in.
    pub(crate) fn drawn_at(&mut self, p: pn_base::Vec2) -> (bool, Id, Id) {
        std::mem::swap(&mut self.m.hits, &mut self.m.hits_prev);
        std::mem::swap(&mut self.m.layers, &mut self.m.layers_prev);
        let (layer, hot) = self.pick(p);
        let (modal, popup) = self.m.layers_prev.get(layer as usize).map_or((false, Id::NONE), |l| (l.modal, l.popup));
        std::mem::swap(&mut self.m.hits, &mut self.m.hits_prev);
        std::mem::swap(&mut self.m.layers, &mut self.m.layers_prev);
        (modal, hot, popup)
    }
    fn ends_typing(&mut self, id: Id, e: &Event) -> bool {
        match e {
            Event::MouseDown { pos, button, .. } => {
                let (modal, hot, _) = self.drawn_at(*pos);
                !modal && (hot != id || *button != MouseButton::Left)
            }
            Event::Command(_) => true,
            Event::Key { key, mods, repeat } => {
                let k = input::KeyEvent { key: *key, mods: *mods, repeat: *repeat };
                let own = mods.is_empty() && !matches!(key, Key::F(_)) || input::edit_cmd(&k).is_some();
                let s = Shortcut { mods: *mods, key: *key };
                // (a key that a profile of controls has is no shortcut, and the field keeps it)
                !own && self.shortcut_ok(s) && self.cmds.lookup(s).is_some() && (self.m.doer.by != 0 || self.device_key(s).is_none())
            }
            _ => false,
        }
    }
}
