//! Pointing at something (GT-5, C-59): while ⌥⌘ is held, or after a button has asked for it, a press of the person presses nothing: it says what is meant. What lies at a place,
//! from the smallest thing to the largest, is what widgets say of themselves (`Node`). Only the person points: the gestures of agents go on as ever.
//!
//! **The card has the keyboard.** From when it opens until something else is pressed, whatever the person types is taken out of the input before anything is built (`begin_card`) and is
//! given back while the card itself is built (`card_layer`): what lies below, a menu, a list, the palette, a question, a pen, has no key that it could take. What is pressed in the card is
//! kept from all others in the same way. Of what the card leaves, only a few commands are let through (`card_lets`).
use super::input::{Event, ImeEvent, Key, KeyEvent, Mods, MouseButton, Shortcut};
use crate::text::edit::EditCmd;
use super::{Id, Node, Role, Ui, WindowId, grammar};
use pn_base::{Rect, Vec2, vec2};

/// The keys that are held, and how long a pointer that stands still waits: whoever only looks for the last key of a shortcut sees nothing of it.
const KEYS: Mods = Mods(Mods::ALT.0 | Mods::CMD.0);
const STILL: f32 = 2.0 * grammar::HOLD;

#[derive(Default)]
pub(crate) struct Point {
    /// The application does something with it.
    pub able: bool,
    /// A button asked for it.
    pub on: bool,
    /// The keys are held.
    pub held: bool,
    /// Since when they are, and where the pointer was then.
    since: Option<(f64, Vec2)>,
    moved: bool,
    /// Something else came of them: a shortcut, a drag. Nothing until they are let go.
    spent: bool,
    shift: bool,
    /// The layer under the pointer.
    pub layer: u16,
    down: Option<Vec2>,
    up: Option<Pressed>,
    keys: Vec<Key>,
    /// Where things are is known, for the marks on them.
    pub places: bool,
    /// A card is drawn, in this pass and in the last one; how high it lies, and how many popovers there were when it opened.
    pub card: (bool, bool),
    pub card_z: i32,
    card_over: usize,
    /// The keyboard is the card's, and where in it the cursor is at home.
    pub card_keys: bool,
    card_home: Id,
    /// It is being built.
    pub in_card: bool,
    /// The button that is down was pressed in it.
    card_held: bool,
    /// What is its alone in this pass; then the key that it did not take.
    kept: Kept,
    left: Option<KeyEvent>,
    /// The commands whose keys it lets through; one of them came, or something else was pressed.
    lets: &'static [&'static str],
    /// Those of them after which one types on.
    stays: &'static [&'static str],
    let_go: bool,
}
/// What only the card sees.
#[derive(Default)]
struct Kept {
    key: Option<KeyEvent>,
    text: Option<String>,
    ime: Option<ImeEvent>,
    edit: Option<EditCmd>,
    pressed: Option<(MouseButton, u32)>,
    released: Option<MouseButton>,
}
/// The person pressed while pointing, and let go.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Pressed {
    pub from: Vec2,
    pub to: Vec2,
    /// ⇧: one more.
    pub more: bool,
}
impl Pressed {
    /// The rectangle that was drawn, if one was.
    pub fn area(&self) -> Option<Rect> {
        ((self.to - self.from).len() > grammar::DRAG_THRESHOLD).then(|| between(self.from, self.to))
    }
}
fn between(a: Vec2, b: Vec2) -> Rect {
    pn_base::rect(a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs())
}
impl Ui {
    /// Pointing may begin in this window. To be said in every pass.
    pub fn may_point(&mut self, yes: bool) {
        self.m.point.able = yes;
        if !yes {
            (self.m.point.on, self.m.point.held, self.m.point.down) = (false, false, None)
        }
    }
    /// A press says what is meant.
    pub fn pointing(&self) -> bool {
        self.m.point.able && (self.m.point.on || self.m.point.held)
    }
    /// … because the keys are held.
    pub fn pointing_by_keys(&self) -> bool {
        self.m.point.able && self.m.point.held
    }
    /// From now on, until something was pointed at or it is called off.
    pub fn point(&mut self, on: bool) {
        if self.m.point.on != on {
            (self.m.point.on, self.m.point.down) = (on, None);
            self.m.tip.hide();
            self.relayout = true;
            self.repaint()
        }
    }
    /// What was pointed at in this pass.
    pub fn take_pointed(&mut self) -> Option<Pressed> {
        self.m.point.up.take()
    }
    /// ↑, ↓ and Esc while pointing.
    pub fn take_point_keys(&mut self) -> Vec<Key> {
        std::mem::take(&mut self.m.point.keys)
    }
    /// The button is down, since here.
    pub fn point_down(&self) -> Option<Vec2> {
        self.m.point.down
    }
    /// Where things are stays known (there are marks on them).
    pub fn keep_places(&mut self, on: bool) {
        self.m.point.places = on
    }
    /// What lies here in the window under the pointer, the smallest first. To be asked when everything is drawn.
    pub fn things_at(&self, p: Vec2) -> Vec<Node> {
        let layer = if self.pointing() {
            self.m.point.layer
        } else if self.m.asked && self.input.pressed.is_some() {
            self.m.hot_layer
        } else {
            self.pick_in(&self.m.layers, &self.m.hits, p).0
        };
        let here = |n: &&Node| n.win == self.input.win && n.layer == layer && n.visible.w > 0.0 && n.visible.h > 0.0 && (n.visible.contains(p) || n.hit.contains(p));
        // (what explains something else, and what holds everything, is not a thing)
        let thing = |n: &&Node| !matches!(n.role, Role::Window | Role::Tooltip | Role::Scroll);
        let mut v: Vec<(usize, &Node)> = self.m.nodes.iter().enumerate().filter(|(_, n)| here(n) && thing(n)).collect();
        // what was drawn later lies above what is as large
        v.sort_by(|a, b| (a.1.visible.w * a.1.visible.h).total_cmp(&(b.1.visible.w * b.1.visible.h)).then(b.0.cmp(&a.0)));
        v.into_iter().map(|(_, n)| n.clone()).collect()
    }
    /// The things that were drawn in this pass.
    pub fn things(&self) -> &[Node] {
        &self.m.nodes
    }
    /// A right press of this pass that has opened nothing yet, and where. To be asked when everything is drawn.
    pub fn right_press(&self) -> Option<Vec2> {
        (self.m.asked && self.input.pressed.is_some()).then_some(self.input.pointer.0)
    }
    /// Something was opened in this pass.
    pub fn just_opened(&self) -> bool {
        self.m.opened_in == self.pass_no()
    }
    /// The popover that a thing lies in, and how high it lies.
    pub fn floats_in(&self, n: &Node) -> Option<(Id, i32)> {
        self.m.layers.get(n.layer as usize).filter(|l| !l.popup.is_none() || l.z >= super::Z_POPUP).map(|l| (l.popup, l.z))
    }
    /// Over everything in a window, reached by neither pointer nor keys: the frame about what is pointed at.
    pub fn over_all<R>(&mut self, win: WindowId, f: impl FnOnce(&mut Ui) -> R) -> R {
        self.in_window(win, |ui| ui.layer(super::Z_TOAST + 150, pn_base::rect(0.0, 0.0, 0.0, 0.0), false, Id::NONE, f))
    }
    /// A card beside something: it stays when something else is pressed, Esc is its own. While it has the keyboard it lies over everything that could ask for a key; afterwards menus open
    /// over it. `of`: the popover that it belongs to, and how high that lies.
    pub fn card_layer<R>(&mut self, win: WindowId, r: Rect, of: Option<(Id, i32)>, f: impl FnOnce(&mut Ui) -> R) -> R {
        let (popup, z) = of.map_or((Id::NONE, super::Z_POPUP - 10), |(id, z)| (id, z + 5));
        let z = if self.m.point.card_keys { super::Z_CARD } else { z };
        if !self.m.point.card.1 {
            self.m.point.card_over = self.m.popups.len()
        }
        (self.m.point.card.0, self.m.point.card_z) = (true, z);
        self.give_kept();
        self.m.point.in_card = true;
        let o = self.in_window(win, |ui| {
            let i = ui.m.layers.len();
            let o = ui.layer(z, r, false, popup, f);
            ui.m.layers[i].card = true;
            o
        });
        self.m.point.in_card = false;
        if self.m.point.card_keys && self.m.doer.by == 0 {
            self.m.point.left = self.input.key.take();
            (self.input.text, self.input.ime, self.input.edit) = (None, None, None)
        }
        o
    }
    /// The card takes the keyboard: it was opened, or something else is pointed at. It keeps it until something else is pressed.
    pub fn card_takes_keys(&mut self) {
        (self.m.point.card_keys, self.m.point.let_go) = (true, false)
    }
    /// Is the keyboard the card's?
    pub fn card_has_keys(&self) -> bool {
        self.m.point.card_keys
    }
    /// Where the cursor of the card is at home, and the commands whose keys it lets through. To be said while it is built.
    pub fn card_home(&mut self, id: Id, lets: &'static [&'static str]) {
        (self.m.point.card_home, self.m.point.lets) = (id, lets)
    }
    /// Commands among those that it lets through which lead nowhere else (saving, how large everything is): the keyboard stays the card's. To be said with `card_home`.
    pub fn card_stays(&mut self, these: &'static [&'static str]) {
        self.m.point.stays = these
    }
    /// This is where the card is written into: that has nothing to settle, and keeps its cursor.
    pub(crate) fn writes_card(&self, id: Id) -> bool {
        self.m.point.card_keys && id == self.m.point.card_home
    }
    /// The person has pressed something else, or a key that it lets through.
    pub fn card_let_go(&mut self) -> bool {
        std::mem::take(&mut self.m.point.let_go)
    }
    /// Marks on things, below the card that belongs to them.
    pub fn mark_layer<R>(&mut self, win: WindowId, of: Option<(Id, i32)>, f: impl FnOnce(&mut Ui) -> R) -> R {
        let z = of.map_or(super::Z_POPUP - 12, |(_, z)| z + 3);
        self.in_window(win, |ui| ui.layer(z, pn_base::rect(0.0, 0.0, 0.0, 0.0), false, Id::NONE, f))
    }
    /// Esc was pressed, and means the card that is open. (While something is composed it is the input method's.)
    pub fn card_esc(&mut self) -> bool {
        if self.m.point.card_keys {
            let esc = |k: &KeyEvent| k.key == Key::Escape && k.mods.is_empty();
            return !self.m.composing && self.m.point.kept.key.take_if(|k| esc(k)).is_some();
        }
        self.m.active.is_none() && self.m.dnd.is_none() && self.m.popups.len() <= self.m.point.card_over && self.input.take(Mods::NONE, Key::Escape)
    }
    /// Where what is worked on is drawn.
    pub fn subject_place(&self) -> Option<Rect> {
        self.m.subject_at
    }
    /// A card was there in the last pass, and no popover was opened since it is.
    pub(crate) fn card_takes_esc(&self) -> bool {
        self.m.point.card.1 && self.m.popups.len() <= self.m.point.card_over
    }

    // ---------------------------------------------------------------- events
    /// What the person does while pointing presses and runs nothing.
    pub(crate) fn point_events(&mut self, events: &mut [Event]) {
        if !self.m.point.able {
            return;
        }
        for e in events {
            match e {
                Event::Mods(m) | Event::KeyUp { mods: m, .. } => {
                    let m = *m;
                    self.point_mods(m)
                }
                Event::Key { key, mods, .. } => {
                    let (key, mods) = (*key, *mods);
                    self.point_mods(mods);
                    if self.pointing() && matches!(key, Key::Up | Key::Down | Key::Escape) {
                        self.m.point.keys.push(key);
                        *e = Event::Tick;
                        continue;
                    }
                    // (a shortcut)
                    let p = &mut self.m.point;
                    (p.spent, p.held) = (p.spent || p.since.is_some(), false)
                }
                Event::MouseMove { pos, .. } => {
                    let p = &mut self.m.point;
                    p.moved |= p.since.is_some_and(|s| (*pos - s.1).len() > grammar::DRAG_THRESHOLD)
                }
                Event::MouseDown { pos, button, .. } => {
                    let pos = *pos;
                    if self.pointing() {
                        if *button == MouseButton::Left {
                            self.m.point.down = Some(pos)
                        }
                        *e = Event::MouseMove { pos, delta: vec2(0.0, 0.0) }
                    } else {
                        // (something is pressed with the keys held)
                        self.m.point.spent |= self.m.point.since.is_some()
                    }
                }
                Event::MouseUp { pos, button } => {
                    let pos = *pos;
                    let p = &mut self.m.point;
                    if *button == MouseButton::Left && let Some(from) = p.down.take() {
                        p.up = Some(Pressed { from, to: pos, more: p.shift });
                        *e = Event::MouseMove { pos, delta: vec2(0.0, 0.0) }
                    }
                }
                Event::WindowFocus(false) => {
                    let p = &mut self.m.point;
                    (p.since, p.held, p.spent, p.down) = (None, false, false, None)
                }
                _ => {}
            }
        }
    }
    /// Something is pointed at while a field is open: it settles first, as by a press elsewhere (G-43): what it takes is taken over, and what it does not is said and offered again.
    pub(crate) fn point_settles(&mut self, f: &mut dyn FnMut(&mut Ui)) {
        let id = self.m.typing;
        if id.is_none() || self.m.point.up.is_none() {
            return;
        }
        let up = self.m.point.up.take();
        self.set_focus(Id::NONE, false);
        self.settle_pass(f);
        if self.m.typing == id && self.has_focus(id) {
            self.leave_refused()
        }
        self.m.point.up = up
    }
    fn point_mods(&mut self, m: Mods) {
        let (now, at, busy) = (self.input.time, self.input.mouse, self.input.any_down() || self.m.dnd.is_some());
        let p = &mut self.m.point;
        p.shift = m.shift();
        if !m.has(KEYS) {
            (p.since, p.held, p.spent) = (None, false, false);
            return;
        }
        if m.ctrl() || busy {
            (p.held, p.spent) = (false, true)
        } else if p.since.is_none() {
            (p.since, p.moved) = (Some((now, at)), false)
        }
    }
    /// Before a pass is built: held keys mean nothing else meanwhile.
    pub(crate) fn begin_point(&mut self) {
        let p = &mut self.m.point;
        p.card = (false, p.card.0);
        p.card_keys &= p.card.1;
        (p.kept, p.left) = (Kept::default(), None);
        if self.pointing() {
            self.input.mods = Mods::NONE
        }
    }
    /// … once it is known what is under the pointer, and before anything is asked for a key or a press: what is the card's alone is put aside.
    pub(crate) fn begin_card(&mut self) {
        if !self.m.point.card.1 || self.m.doer.by != 0 {
            return;
        }
        if self.input.pressed.is_some() && self.m.active.is_none() {
            let here = self.m.layers_prev.get(self.m.hot_layer as usize).is_some_and(|l| l.card);
            (self.m.point.card_keys, self.m.point.card_held) = (here, here);
            self.m.point.let_go |= !here;
            if here {
                self.m.asked = false;
                self.m.point.kept.pressed = self.input.pressed.take()
            }
        }
        if self.input.released.is_some() && std::mem::take(&mut self.m.point.card_held) {
            self.m.point.kept.released = self.input.released.take()
        }
        // (an entry of the menu bar is something else that is pressed)
        if self.input.command.is_some() {
            (self.m.point.card_keys, self.m.point.let_go) = (false, true)
        }
        if !self.m.point.card_keys {
            return;
        }
        let i = &mut self.input;
        let k = &mut self.m.point.kept;
        (k.key, k.text, k.ime, k.edit) = (i.key.take(), i.text.take(), i.ime.take(), i.edit.take());
        i.keys_down.clear();
        self.card_cursor()
    }
    /// Whoever else took the cursor meanwhile: it is the card's.
    fn card_cursor(&mut self) {
        let (f, home) = (self.m.focus, self.m.point.card_home);
        let here = |x: &super::focus::Focusable| x.id == f && self.m.layers_prev.get(x.layer as usize).is_some_and(|l| l.card);
        if !home.is_none() && !self.m.focusables_prev.iter().any(here) {
            (self.m.focus, self.m.focus_visible, self.m.doer.keys) = (home, false, 0)
        }
    }
    fn give_kept(&mut self) {
        let k = std::mem::take(&mut self.m.point.kept);
        let i = &mut self.input;
        (i.pressed, i.released) = (i.pressed.or(k.pressed), i.released.or(k.released));
        if self.m.point.card_keys && self.m.doer.by == 0 {
            (i.key, i.text, i.ime, i.edit) = (k.key, k.text, k.ime, k.edit);
            if self.m.point.card.1 {
                self.card_cursor()
            }
        }
    }
    /// When everything is built: of the key that the card has not taken, only what it lets through is left, and what goes about in it.
    pub(crate) fn end_card(&mut self) {
        // (where it is not drawn any more a press ends all the same)
        let k = std::mem::take(&mut self.m.point.kept);
        (self.input.pressed, self.input.released) = (self.input.pressed.or(k.pressed), self.input.released.or(k.released));
        let Some(k) = self.m.point.left.take() else { return };
        let id = self.cmds.lookup(Shortcut { mods: k.mods, key: k.key }).map(|d| d.id);
        let lets = id.is_some_and(|id| self.m.point.lets.contains(&id));
        // (whoever saves in the middle of a sentence, or makes it larger to read it, types on)
        if lets && !id.is_some_and(|id| self.m.point.stays.contains(&id)) {
            (self.m.point.card_keys, self.m.point.let_go) = (false, true)
        }
        self.input.key = Some(k).filter(|k| lets || matches!(k.key, Key::Tab | Key::Left | Key::Right | Key::Up | Key::Down));
        if !lets {
            self.rove();
            // (Tab: `end_interact`)
            self.input.key = self.input.key.filter(|k| k.key == Key::Tab)
        }
    }
    /// At the end of a frame: the keys are held long enough, or this is looked at again when they are.
    pub(crate) fn point_waits(&mut self) {
        let p = &self.m.point;
        let Some((since, _)) = p.since.filter(|_| p.able && !p.held && !p.spent) else { return };
        let need = if p.moved { grammar::HOLD } else { STILL };
        let left = need - (self.input.time - since) as f32;
        if left > 0.0 {
            self.repaint_after(left + 0.001)
        } else if self.input.inside && self.m.active.is_none() && self.m.dnd.is_none() {
            self.m.point.held = true;
            self.m.tip.hide();
            self.repaint()
        }
    }
}
