//! Hit testing, pointer capture, focus and keyboard routing.
use super::input::{Key, Mods, MouseButton, Phase, Shortcut};
use super::{Id, Ui};
use crate::core::Cursor;
use pn_base::{Rect, Vec2, vec2};

/// What a widget reacts to.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Sense(pub u16);
impl Sense {
    pub const HOVER: Sense = Sense(0);
    pub const CLICK: Sense = Sense(1);
    pub const DRAG: Sense = Sense(2);
    /// Takes keyboard focus when pressed.
    pub const FOCUS: Sense = Sense(4);
    /// Consumes scroll gestures.
    pub const SCROLL: Sense = Sense(8);
    /// Consumes pinch gestures.
    pub const ZOOM: Sense = Sense(16);
    /// Reached by Tab even without full keyboard access.
    pub const FIELD: Sense = Sense(32);
    /// Reached by Tab with full keyboard access.
    pub const CONTROL: Sense = Sense(64);
    /// Does not take the pointer itself (scroll/zoom only).
    pub const THROUGH: Sense = Sense(128);
    /// Reached like a control; Space and Return are not a press: what changes it are the keys of its parameter.
    pub const VALUE: Sense = Sense(256);
    pub const BUTTON: Sense = Sense(1 | 64);
    /// A button that is drawn by hand: the ring is drawn for it.
    pub const PART: Sense = Sense(1 | 64 | 512);
    pub const fn with(self, o: Sense) -> Sense {
        Sense(self.0 | o.0)
    }
    pub fn has(self, o: Sense) -> bool {
        self.0 & o.0 == o.0 && o.0 != 0
    }
}
impl std::ops::BitOr for Sense {
    type Output = Sense;
    fn bitor(self, o: Sense) -> Sense {
        self.with(o)
    }
}
#[derive(Clone)]
pub(crate) struct Hit {
    pub id: Id,
    pub rect: Rect,
    pub layer: u16,
    pub sense: Sense,
    /// Scroll directions that would do something: left, right, up, down.
    pub can: [bool; 4],
    /// The grips of splitters leave it to the widget.
    pub edge: bool,
}
#[derive(Copy, Clone)]
pub(crate) struct Active {
    pub id: Id,
    pub button: MouseButton,
    pub origin: Vec2,
    pub total: Vec2,
    pub dragging: bool,
    pub just_started: bool,
    pub clicks: u32,
    /// Pressed in this pass.
    pub fresh: bool,
    pub time: f64,
    pub win: super::WindowId,
}
use super::grammar::DRAG_THRESHOLD;
/// What stood in the kept state when a gesture that changes it began (`Ui::kept_back`).
#[derive(Default)]
struct Kept(Vec<Option<String>>);

/// Result of a widget.
#[derive(Copy, Clone, Debug)]
pub struct Response {
    pub id: Id,
    pub rect: Rect,
    pub hovered: bool,
    /// Pressed and not yet released (any position).
    pub held: bool,
    /// Left button went down in this pass.
    pub pressed: bool,
    /// Click count of the press or click.
    pub clicks: u32,
    pub released: bool,
    /// Press and release inside (not a drag for draggable widgets), or activated by keyboard.
    pub clicked: bool,
    pub double_clicked: bool,
    /// Right press (or ⌃-press).
    pub right_clicked: bool,
    pub middle_clicked: bool,
    pub drag_started: bool,
    pub dragging: bool,
    pub drag_ended: bool,
    /// Button that drags.
    pub button: MouseButton,
    /// Pointer motion of this pass while dragging.
    pub delta: Vec2,
    /// Motion since the press.
    pub total: Vec2,
    /// Press position.
    pub origin: Vec2,
    pub focused: bool,
    pub focus_gained: bool,
    pub focus_lost: bool,
    /// Scroll gesture delivered to this widget (points).
    pub scroll: Vec2,
    pub scroll_precise: bool,
    /// Pinch amount delivered to this widget.
    pub zoom: f32,
    pub unavailable: bool,
    /// The value changed in this pass.
    pub changed: bool,
    /// First change of an edit gesture (open an undo step).
    pub began: bool,
    /// Last change of an edit gesture (close the undo step).
    pub ended: bool,
    /// The gesture was cancelled with Escape and the value restored. It was not let go then: `released` and `drag_ended` are never said beside it, so that nobody carries out what is taken back.
    pub cancelled: bool,
}
impl Response {
    pub fn new(id: Id, rect: Rect) -> Response {
        Response {
            id,
            rect,
            hovered: false,
            held: false,
            pressed: false,
            clicks: 0,
            released: false,
            clicked: false,
            double_clicked: false,
            right_clicked: false,
            middle_clicked: false,
            drag_started: false,
            dragging: false,
            drag_ended: false,
            button: MouseButton::Left,
            delta: vec2(0.0, 0.0),
            total: vec2(0.0, 0.0),
            origin: vec2(0.0, 0.0),
            focused: false,
            focus_gained: false,
            focus_lost: false,
            scroll: vec2(0.0, 0.0),
            scroll_precise: false,
            zoom: 0.0,
            unavailable: false,
            changed: false,
            began: false,
            ended: false,
            cancelled: false,
        }
    }
    /// Travel of this pass that counts for a value: of the first event what is past the threshold, whatever the hand did at once.
    pub fn travel(&self) -> Vec2 {
        if !self.drag_started {
            return self.delta;
        }
        let l = self.total.len();
        self.total * ((l - DRAG_THRESHOLD).max(0.0) / l.max(1e-3))
    }
    /// Report an instantaneous edit (one undo step).
    pub fn edit(&mut self) {
        self.changed = true;
        self.began = true;
        self.ended = true;
    }
    /// Combine the edit state of several parts of one widget.
    pub fn merge_edit(&mut self, o: &Response) {
        self.changed |= o.changed;
        self.began |= o.began;
        self.ended |= o.ended;
        self.cancelled |= o.cancelled;
    }
    /// Show a tooltip after the hover delay.
    pub fn tip(self, ui: &mut Ui, text: &str) -> Response {
        ui.tooltip(&self, text, None, None);
        self
    }
    /// Tooltip with a shortcut.
    pub fn tip_key(self, ui: &mut Ui, text: &str, key: Shortcut) -> Response {
        ui.tooltip(&self, text, Some(key), None);
        self
    }
    /// A handle at the edge of its panel: the grips of splitters leave its area to it.
    pub fn at_edge(self, ui: &mut Ui) -> Response {
        if let Some(h) = ui.m.hits.iter_mut().rev().find(|h| h.id == self.id) {
            h.edge = true;
        }
        self
    }
    /// Change the cursor while hovered or held.
    pub fn cursor(self, ui: &mut Ui, c: Cursor) -> Response {
        if (self.hovered || self.held) && !self.unavailable {
            ui.out.cursor = c;
        }
        self
    }
}

impl Ui {
    /// Topmost layer under a point and the widgets in it, from the previous pass.
    pub(crate) fn pick(&self, p: Vec2) -> (u16, Id) {
        self.pick_in(&self.m.layers_prev, &self.m.hits_prev, p)
    }
    pub(crate) fn pick_in(&self, layers: &[super::LayerRec], hits: &[Hit], p: Vec2) -> (u16, Id) {
        let mut order: Vec<usize> = (0..layers.len()).collect();
        order.sort_by_key(|i| std::cmp::Reverse((layers[*i].z, *i)));
        for l in order {
            let lay = &layers[l];
            if lay.win != self.input.win {
                // a question blocks every window
                if lay.modal {
                    return (l as u16, Id::NONE);
                }
                continue;
            }
            let inside = lay.block.contains(p);
            if !inside && !lay.modal {
                continue;
            }
            let left = |h: &Hit| h.edge && h.rect.contains(p) && layers.get(h.layer as usize).is_some_and(|x| x.win == lay.win && x.z < lay.z);
            if lay.grip && hits.iter().any(left) {
                continue;
            }
            let id = hits
                .iter()
                .rev()
                .find(|h| h.layer == l as u16 && !h.sense.has(Sense::THROUGH) && h.rect.contains(p))
                .map_or(Id::NONE, |h| h.id);
            return (l as u16, id);
        }
        (u16::MAX, Id::NONE)
    }
    pub(crate) fn begin_interact(&mut self) {
        self.m.cancelled = std::mem::replace(&mut self.m.cancelled_next, Id::NONE);
        let p = self.input.mouse;
        let (layer, hot) = if self.input.inside || self.input.any_down() { self.pick(p) } else { (u16::MAX, Id::NONE) };
        self.m.hot = hot;
        self.m.hot_layer = layer;
        if self.pointing() && self.m.doer.by == 0 {
            // nothing is hovered, and so nothing is previewed or explained (what an agent presses meanwhile is pressed)
            self.m.point.layer = layer;
            (self.m.hot, self.m.hot_layer) = (Id::NONE, u16::MAX)
        }
        if let Some(a) = &mut self.m.active {
            a.fresh = false;
            a.total = a.total + self.input.delta;
            a.just_started = !a.dragging && a.total.len() > DRAG_THRESHOLD;
            a.dragging |= a.just_started;
        }
        if !self.input.window_focused && self.m.active.is_some() && !self.input.any_down() {
            self.m.active = None;
        }
        // Scroll goes to the innermost target that can move in the dominant direction; gestures stay with their first target.
        if let Some(s) = self.input.scroll {
            let new_gesture = s.began;
            // what a key does while the content still rolls is meant for something else
            if matches!(s.phase, Phase::Began | Phase::Changed | Phase::None) || new_gesture {
                self.m.scroll_mods = self.input.mods;
            }
            if new_gesture || !self.m.scroll_locked {
                let d = s.delta;
                let dir = if d.x.abs() > d.y.abs() {
                    if d.x > 0.0 { 0 } else { 1 }
                } else if d.y > 0.0 {
                    2
                } else {
                    3
                };
                let hits = |m: &super::Mem| {
                    m.hits_prev
                        .iter()
                        .rev()
                        .filter(|h| h.layer == layer && h.sense.has(Sense::SCROLL) && h.rect.contains(p))
                        .map(|h| (h.id, h.can, h.sense.has(Sense::ZOOM)))
                        .collect::<Vec<_>>()
                };
                let zoomish = super::grammar::scroll_zooms(self.m.scroll_mods) || super::grammar::scroll_sizes(self.m.scroll_mods);
                let c = hits(&self.m);
                let t = if d == vec2(0.0, 0.0) {
                    c.first()
                } else if zoomish {
                    c.iter().find(|h| h.2).or(c.first())
                } else {
                    c.iter().find(|h| h.1[dir]).or(c.first())
                };
                self.m.scroll_target = t.map_or(Id::NONE, |h| h.0);
                self.m.scroll_locked = matches!(s.phase, Phase::Began | Phase::Changed) && d != vec2(0.0, 0.0);
            }
            if matches!(s.phase, Phase::MomentumEnded) {
                self.m.scroll_locked = false;
            }
        }
        if self.input.magnify != 0.0 || self.input.smart_zoom {
            self.m.zoom_target = self
                .m
                .hits_prev
                .iter()
                .rev()
                .find(|h| h.layer == layer && h.sense.has(Sense::ZOOM) && h.rect.contains(p))
                .map_or(Id::NONE, |h| h.id);
        }
        if self.input.pressed.is_some() || self.input.any && self.input.scroll.is_some() {
            self.m.tip.hide();
        }
        if self.input.pressed.is_some() || self.input.peek_key().is_some() {
            self.m.type_into = None;
            self.m.text_into = None;
            self.m.open_list = None;
            self.m.named_list = None;
        }
        if self.input.pressed.is_some() {
            self.m.tip.pressed = hot;
        } else if self.m.tip.pressed != hot && self.m.active.is_none() {
            self.m.tip.pressed = Id::NONE;
        }
    }
    pub(crate) fn end_interact(&mut self) {
        // Release of a widget that no longer exists.
        if let (Some(a), Some(b)) = (self.m.active, self.input.released) {
            if a.button == b {
                self.m.active = None;
            }
        }
        // (whoever presses somewhere begins there)
        if self.input.pressed.is_some() {
            self.m.went = None;
        }
        // Press outside of every focusable widget drops keyboard focus.
        if self.input.pressed.is_some() && !self.m.focus_claimed && !self.m.focus.is_none() {
            self.m.focus = Id::NONE;
            self.relayout = true;
        }
        if !self.m.focus.is_none() && !self.m.focus_seen && self.m.focus_pending.is_none() {
            // The focused widget disappeared: the next one is found from where it was.
            self.m.went = self.went(self.m.focus);
            self.m.focus = Id::NONE;
        }
        // Focus traversal.
        if let Some(back) = self.m.focus_pending.take() {
            // Elsewhere Tab ends the text and gives the keyboard back to the commands.
            let id = self.m.focus;
            let done = self.focus_walks() && self.move_focus(back) || self.param_tab_from(id, back);
            if !done {
                self.set_focus(Id::NONE, false);
            }
        }
        if let Some(k) = self.input.peek_key() {
            if k.key == Key::Tab && (k.mods.is_empty() || k.mods == Mods::SHIFT) && self.focus_walks() {
                let back = k.mods.shift();
                if self.move_focus(back) {
                    self.input.take(k.mods, Key::Tab);
                }
            }
            if k.key == Key::Escape && k.mods.is_empty() && !self.m.focus.is_none() && !self.m.text_focus && !self.m.doer.taking {
                self.input.take(Mods::NONE, Key::Escape);
                self.set_focus(Id::NONE, false);
            }
        }
        // Hover must match what is shown: settle when the widget under the pointer changed.
        if (self.input.inside || self.input.any_down()) && self.m.active.is_none() && !self.pointing() {
            std::mem::swap(&mut self.m.hits, &mut self.m.hits_prev);
            std::mem::swap(&mut self.m.layers, &mut self.m.layers_prev);
            let (l, hot) = self.pick(self.input.mouse);
            std::mem::swap(&mut self.m.hits, &mut self.m.hits_prev);
            std::mem::swap(&mut self.m.layers, &mut self.m.layers_prev);
            if hot != self.m.hot || l != self.m.hot_layer {
                self.relayout = true;
            }
        }
        self.m.focus_prev = self.m.focus;
    }
    /// Topmost layer that owns the keyboard: a question or a popover.
    pub(crate) fn focus_layer(&self) -> Option<&super::LayerRec> {
        let card = self.m.layers.iter().find(|l| l.card && self.m.point.card_keys);
        card.or_else(|| self.m.layers.iter().filter(|l| l.modal || !l.popup.is_none()).max_by_key(|l| l.z))
    }
    /// Tab walks through controls: in questions and popovers, and everywhere with full keyboard access (7.1).
    pub(crate) fn focus_walks(&self) -> bool {
        self.focus_layer().is_some() || self.opts.full_keyboard.unwrap_or_else(|| self.plat.full_keyboard())
    }
    /// Give keyboard focus to a widget (`Id::NONE` clears it). `visible` draws the focus ring.
    pub fn set_focus(&mut self, id: Id, visible: bool) {
        if self.m.focus != id && !id.is_none() {
            self.m.doer.keys = self.m.doer.whose(self.frame_no());
        }
        if self.m.focus != id || self.m.focus_visible != visible {
            self.m.focus = id;
            self.m.focus_visible = visible;
            self.relayout = true;
        }
        self.m.went = None;
        if !id.is_none() {
            self.m.focus_claimed = true;
            self.m.focus_seen = true;
        }
    }
    pub fn focus(&self) -> Id {
        self.m.focus
    }
    pub fn has_focus(&self, id: Id) -> bool {
        self.m.focus == id && !id.is_none()
    }
    /// Focus ring should be drawn for this widget.
    pub fn focus_ring(&self, id: Id) -> bool {
        (self.has_focus(id) && self.m.focus_visible && self.input.window_focused) || self.forced & 4 != 0
    }
    /// The focused widget edits text in this pass: plain keys are its own.
    pub(crate) fn claim_text(&mut self) {
        self.m.text_focus_next = true
    }
    /// A text editor has keyboard focus.
    pub fn editing_text(&self) -> bool {
        self.m.text_focus
    }
    /// Register a rect and evaluate the pointer against it.
    pub fn interact(&mut self, r: Rect, id: Id, sense: Sense) -> Response {
        let mut o = Response::new(id, r);
        let vis = r.intersect(&self.draw.clip_rect());
        o.unavailable = !self.is_enabled();
        if !vis.is_empty() {
            let layer = self.cur_layer();
            self.m.hits.push(Hit { id, rect: vis, layer, sense, can: [true; 4], edge: false });
        }
        if sense.has(Sense::FIELD) || sense.has(Sense::CONTROL) || sense.has(Sense::VALUE) {
            self.focusable(id, r, sense.has(Sense::FIELD), !sense.has(Sense::CLICK));
            self.come_to(id, r);
            if sense.has(Sense::VALUE) && self.has_focus(id) {
                self.m.value_keys = id;
            }
            if (sense.has(Sense::VALUE) || sense.has(Sense::PART)) && self.focus_ring(id) && self.has_focus(id) {
                self.ring(r, crate::theme::R3);
            }
        }
        let over = self.m.hot == id && vis.contains(self.input.mouse) && !sense.has(Sense::THROUGH);
        let mine = self.m.active.is_some_and(|a| a.id == id);
        o.hovered = over && (self.m.active.is_none() || mine) && self.m.dnd.is_none();
        if o.unavailable {
            if over && self.input.pressed.is_some() && self.m.active.is_none() && sense != Sense::HOVER {
                let why = self.unavailable_reason().unwrap_or("it cannot be used now").to_string();
                let path = self.m.tree.by_id(id).map_or(String::new(), |n| format!("{} ", n.path));
                self.held_back(format!("{path}is unavailable: {why}"));
            }
            return o;
        }
        if self.forced != 0 && sense != Sense::HOVER {
            o.hovered |= self.forced & 1 != 0;
            o.held |= self.forced & 2 != 0;
        }
        o.focused = self.has_focus(id);
        o.focus_gained = o.focused && self.m.focus_prev != id;
        o.focus_lost = !o.focused && self.m.focus_prev == id && !id.is_none();
        if over && self.m.active.is_none() && sense != Sense::HOVER {
            if let Some((b, n)) = self.input.pressed {
                let b = if b == MouseButton::Left && self.input.mods.ctrl() { MouseButton::Right } else { b };
                self.m.active = Some(Active {
                    id,
                    button: self.input.pressed.unwrap().0,
                    origin: self.input.mouse,
                    total: vec2(0.0, 0.0),
                    dragging: false,
                    just_started: false,
                    clicks: n,
                    fresh: true,
                    time: self.input.time,
                    win: self.win,
                });
                match b {
                    MouseButton::Left => {
                        o.pressed = true;
                        o.clicks = n;
                    }
                    MouseButton::Right => o.right_clicked = true,
                    MouseButton::Middle => o.middle_clicked = true,
                }
                if sense.has(Sense::FOCUS) && b == MouseButton::Left {
                    self.set_focus(id, false);
                    o.focused = true;
                }
            }
        }
        if let Some(a) = self.m.active.filter(|a| a.id == id) {
            o.held = a.button == MouseButton::Left && !(a.fresh && o.right_clicked);
            o.button = a.button;
            o.origin = a.origin;
            o.total = a.total;
            o.clicks = a.clicks;
            o.dragging = a.dragging;
            o.drag_started = a.just_started;
            if a.dragging {
                o.delta = if a.just_started { a.total } else { self.input.delta };
            }
            if self.input.released == Some(a.button) && !a.fresh {
                o.released = true;
                o.held = false;
                o.drag_ended = a.dragging;
                let click = over && !(a.dragging && sense.has(Sense::DRAG)) && a.button == MouseButton::Left;
                o.clicked = click && sense.has(Sense::CLICK);
                o.double_clicked = o.clicked && a.clicks == 2;
                self.m.active = None;
            }
        }
        // (Esc ended it, and nobody took that before: `end_commands`)
        if self.m.cancelled == id && !id.is_none() {
            (o.cancelled, o.released, o.drag_ended) = (true, false, false);
        }
        // from the menu of the control
        if self.m.ask.press.is_some_and(|p| p.0 == id) && sense.has(Sense::CLICK) {
            self.m.ask.press = None;
            (o.pressed, o.clicked, o.clicks) = (true, true, 1);
        }
        // Keyboard activation; the keys of an open menu are the menu's.
        if o.focused
            && (self.m.point.in_card || self.m.popups.last().is_none_or(|p| !p.menu))
            && sense.has(Sense::CONTROL)
            && !sense.has(Sense::FIELD)
            && (self.input.take(Mods::NONE, Key::Space) || self.input.take(Mods::NONE, Key::Enter))
        {
            o.clicked = true;
            self.m.pressed_by_key = id;
        }
        if sense.has(Sense::SCROLL) && self.m.scroll_target == id {
            if let Some(s) = self.input.scroll {
                o.scroll = s.delta;
                o.scroll_precise = s.precise;
            }
        }
        if sense.has(Sense::ZOOM) && self.m.zoom_target == id {
            o.zoom = self.input.magnify;
        }
        o
    }
    /// Modifiers of the scroll gesture: those it began with, also while it rolls out.
    pub fn scroll_mods(&self) -> super::Mods {
        self.m.scroll_mods
    }
    /// The pointer is pressed harder than a click, on something that is not being dragged.
    pub fn force_press(&self) -> bool {
        self.input.force && self.m.active.is_some_and(|a| a.button == MouseButton::Left && !a.dragging)
    }
    /// The press is over: the release that follows is no click.
    pub fn end_press(&mut self) {
        self.m.active = None;
    }
    /// A swipe that nobody has taken.
    pub fn take_swipe(&mut self) -> Option<Vec2> {
        self.input.swipe.take()
    }
    /// Pointer is over the rect in the topmost layer, whatever widget is there. For row highlights, drop zones and custom canvases.
    pub fn over(&self, r: Rect) -> bool {
        self.m.hot_layer == self.cur_layer()
            && r.intersect(&self.draw.clip_rect()).contains(self.input.mouse)
            && (self.input.inside || self.input.any_down())
    }
    /// `over` while no other widget has captured the pointer.
    pub fn over_free(&self, r: Rect) -> bool {
        self.over(r) && self.m.active.is_none() && self.m.dnd.is_none()
    }
    /// Widget holding the pointer.
    pub fn active(&self) -> Id {
        self.m.active.map_or(Id::NONE, |a| a.id)
    }
    /// Release the pointer capture (end of a cancelled gesture).
    pub fn release(&mut self) {
        self.m.active = None
    }
    /// Esc in the middle of a gesture on the view (an edge, a width, a scroll bar): the gesture ends, and whoever asks puts back what it had changed
    /// (G-26, G-61). Asked before anything is done with the drag of this pass.
    pub fn taken_back(&mut self, o: &Response) -> bool {
        let back = (o.held || o.dragging) && self.input.take(Mods::NONE, Key::Escape);
        if back {
            self.release();
            self.relayout();
        }
        back
    }
    /// Esc for what is on without being held (a tool, a range, something that is looked for): not while something is pulled, which comes first, whoever is asked before whom (G-26). One step per
    /// press: the next Esc is for it.
    pub fn esc_of_tool(&mut self) -> bool {
        !self.m.active.is_some_and(|a| a.dragging) && self.m.dnd.is_none() && self.input.take(Mods::NONE, Key::Escape)
    }
    /// The same for a gesture whose sizes are kept (`persist`): what stands under `keys` is as it was when the press began, also where nothing stood.
    pub fn kept_back(&mut self, o: &Response, keys: &[&str]) -> bool {
        let id = o.id.child("kept");
        let on = o.held || o.dragging;
        if on && (o.pressed || self.state_ref::<Kept>(id).is_none()) {
            let now = keys.iter().map(|k| self.persist.get(k).map(str::to_string)).collect();
            *self.state::<Kept>(id) = Kept(now);
        }
        let back = self.taken_back(o);
        if on && o.held && !back {
            return false;
        }
        for (k, v) in keys.iter().zip(self.remove_state::<Kept>(id).filter(|_| back).unwrap_or_default().0) {
            match v {
                Some(v) => self.persist.set(k, v),
                None => self.persist.remove(k),
            }
        }
        back
    }
    /// The same for a value of the view that its owner keeps: it is what it was when the press began. Asked before anything is done with the drag of this pass; true: it was
    /// put back.
    pub fn put_back<T: Clone + 'static>(&mut self, o: &Response, v: &mut T) -> bool {
        let id = o.id.child("was");
        if o.cancelled {
            let was = self.remove_state::<Option<T>>(id).flatten();
            let back = was.is_some();
            if let Some(w) = was {
                *v = w;
                self.relayout();
            }
            return back;
        }
        if o.pressed {
            *self.state::<Option<T>>(id) = Some(v.clone());
        } else if !o.held && !o.dragging && self.state_ref::<Option<T>>(id).is_some() {
            self.remove_state::<Option<T>>(id);
        }
        false
    }
    /// Capture the pointer for another widget (for example a curve point created by the press).
    pub fn grab(&mut self, id: Id) {
        if let Some(a) = &mut self.m.active {
            a.id = id;
        }
    }
    /// Any press is in progress.
    pub fn pointer_busy(&self) -> bool {
        self.m.active.is_some() || self.m.dnd.is_some()
    }
    /// Seconds the current press has been held.
    pub fn held_for(&self, id: Id) -> f32 {
        self.m.active.filter(|a| a.id == id).map_or(0.0, |a| (self.input.time - a.time) as f32)
    }
    /// Consume a key for the focused widget.
    pub fn key(&mut self, key: Key) -> bool {
        self.input.take(Mods::NONE, key)
    }
    /// Application shortcut: respects text focus, open menus and modal layers.
    pub fn shortcut(&mut self, s: Shortcut) -> bool {
        self.shortcut_ok(s) && self.input.take_shortcut(s)
    }
    /// Would this shortcut reach the current layer now?
    pub fn shortcut_ok(&self, s: Shortcut) -> bool {
        if self.m.text_focus {
            let cmd = s.mods.cmd() || s.mods.ctrl();
            let edit = s.mods.cmd()
                && matches!(
                    s.key,
                    Key::Char('a' | 'c' | 'v' | 'x' | 'z')
                        | Key::Enter
                        | Key::Left
                        | Key::Right
                        | Key::Up
                        | Key::Down
                        | Key::Backspace
                        | Key::Delete
                );
            let fkey = matches!(s.key, Key::F(_));
            if (!cmd && !fkey) || edit {
                return false;
            }
        }
        let z = self.layer_z();
        // Menus and modal layers own the keyboard; plain popovers do not.
        !self.m.layers_prev.iter().any(|l| l.modal && l.z > z) && !self.m.popups.iter().any(|p| p.menu)
    }
    /// Draw the keyboard focus ring around a control with corner radius `radius` (2.5).
    pub fn ring(&mut self, r: Rect, radius: f32) {
        let t = self.theme;
        let clip = self.draw.clip_rect();
        if !clip.overlaps(&r) {
            return;
        }
        let w = if self.increased_contrast() { 2.5 } else { 1.5 };
        let z = self.layer_z() + super::OVERLAY;
        let old = self.draw.push_layer(z);
        self.draw.push_clip(clip.inset(-5.0));
        let h = self.draw.hair();
        let o = r.inset(-(1.0 + w));
        self.draw.push_opaque();
        self.draw.stroke(o.inset(-h), radius + 1.0 + w + h, h, t.bg_app);
        self.draw.stroke(o, radius + 1.0 + w, w, t.accent);
        self.draw.stroke(o.inset(w), radius + 1.0, h, t.bg_app);
        self.draw.pop_alpha();
        self.draw.pop_clip();
        self.draw.pop_layer(old);
    }
}
