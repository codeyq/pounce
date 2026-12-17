//! Who does what (the person at the window, or the requests of agents, `Event::By`), and why a gesture of an agent did nothing (V-6). What a
//! person does at the same moment is never told to an agent: only what the events and commands of its own request came to.
use super::input::{Event, Key, Mods, MouseButton, Shortcut};
use super::{Id, Sense, Ui, grammar};

/// What a control of a device does (a fader, a pedal): not the person's hand at the window, nor the request of an agent.
pub const CONTROL: u32 = u32::MAX;
/// What is told to a request whose gesture cannot be carried out now.
pub const HOLDING: &str = "the person holds a mouse button, a modifier or a key down";

#[derive(Default)]
pub(crate) struct Doer {
    /// Whose this pass is: 0 = the person's, else the number of a request; and the frame of its last event.
    pub by: u32,
    pub at: u64,
    /// Who pressed the buttons that are down.
    down: u32,
    /// Modifiers that the person holds.
    mods: Mods,
    /// The gesture of a request is taken back in this pass: its Escape is for nothing else.
    pub taking: bool,
    /// Who gave the keyboard to what has it, or typed last.
    pub keys: u32,
    /// Last frame in which the person did something, and when it was.
    person: u64,
    pub person_at: f64,
    /// The last request that did something.
    last: u32,
    /// The same, since the person last pressed a key or a button: what it has left at the keyboard is not theirs.
    left: u32,
    /// The frame in which they did.
    pressed: u64,
    /// The pass in which that ends.
    ends: bool,
    /// Why gestures and commands of requests did nothing.
    why: Vec<(u32, String)>,
    /// A scroll or a pinch moved something in this pass.
    moved: bool,
    /// What the last press of a request took hold of, and whether that can be dragged.
    hold: Option<(Id, bool)>,
}
impl Doer {
    fn leaves(&mut self, by: u32) {
        if by != 0 && by != CONTROL {
            self.left = by
        }
    }
    /// Who gives the keyboard to something now. What comes of a request a few passes later is that request's, as long as the person has pressed nothing since.
    pub fn whose(&self, frame: u64) -> u32 {
        match self.by {
            0 if self.pressed != frame => self.left,
            CONTROL => 0,
            n => n,
        }
    }
}
impl Ui {
    /// **What somebody else puts into the window, focuses or types ends with the person's hand.** At their next key or press the keyboard is on nothing that a request has
    /// put it onto, what was typed by it and not taken over is what was there before, and a menu that it has opened is closed: then their key or press means what it
    /// means without all that. (Where something else lies under the pointer by then, the press only ends it: nobody presses what they have not seen.)
    pub(crate) fn hand_ends(&mut self, events: &mut [Event], f: &mut dyn FnMut(&mut Ui)) {
        let presses = |e: &Event| matches!(e, Event::MouseDown { .. } | Event::Key { .. } | Event::Text(_) | Event::Ime(_) | Event::Edit(_) | Event::Command(_));
        if !events.iter().any(presses) {
            return;
        }
        self.m.doer.pressed = self.frame_no();
        let left = std::mem::take(&mut self.m.doer.left);
        if left == 0 {
            return;
        }
        let press = events.iter().find_map(|e| if let Event::MouseDown { pos, .. } = e { Some(*pos) } else { None });
        let under = press.map(|p| self.drawn_at(p).1);
        if let Some(i) = self.m.popups.iter().position(|p| p.menu && p.by != 0) {
            self.m.popups.truncate(i);
        }
        self.m.ask = Default::default();
        self.forget_typed_by_others();
        let by = std::mem::replace(&mut self.m.doer.by, left);
        self.plat.by = left;
        self.m.doer.ends = true;
        self.settle_pass(f);
        self.m.doer.ends = false;
        self.m.doer.by = by;
        self.plat.by = by;
        // (what the pass has asked for is not asked for by the person)
        if self.m.doer.keys != 0 && !self.m.focus.is_none() {
            self.m.focus_pending = None;
            self.set_focus(Id::NONE, false);
        }
        self.m.doer.left = 0;
        if under.is_some() && under != press.map(|p| self.drawn_at(p).1) {
            for e in events.iter_mut() {
                if let Event::MouseDown { pos, button, .. } = *e {
                    self.m.unpressed[button as usize] = true;
                    *e = Event::MouseMove { pos, delta: pn_base::vec2(0.0, 0.0) };
                }
            }
        }
    }
    /// In this pass it ends, for the widget that has the keyboard.
    pub fn keys_end(&self, id: Id) -> bool {
        self.m.doer.ends && self.m.doer.keys != 0 && self.has_focus(id)
    }
    /// What a request has left in the window ends in this pass: whoever keeps something of it takes it back.
    pub fn hand_gone(&self) -> bool {
        self.m.doer.ends
    }
    /// There is one pointer: while somebody holds a button down it is theirs. What others do with it then does not happen; a press of the
    /// person takes it: the gesture of the request is taken back, and then the press means what it means.
    pub(crate) fn one_pointer(&mut self, events: Vec<Event>) -> Vec<Event> {
        if self.m.doer.last == 0 && !events.iter().any(|e| matches!(e, Event::By(n) if *n != 0)) {
            return events;
        }
        let mut down = self.input.down;
        let (mut holds, mut by) = (self.m.doer.down, 0);
        let mut keys = !self.m.doer.mods.is_empty() || self.m.cmd.held_by() == Some(0);
        let mut out = Vec::with_capacity(events.len());
        for e in events {
            let held = down != [false; 3];
            match &e {
                Event::By(n) => by = *n,
                Event::MouseDown { .. } if held && holds != by && by == 0 => {
                    self.hold_back_for(holds, "the person pressed a mouse button at that moment: what was dragged was taken back", true);
                    let pos = self.input.mouse;
                    out.extend([Event::By(holds), Event::TakeBack]);
                    for b in [MouseButton::Left, MouseButton::Right, MouseButton::Middle].into_iter().filter(|b| down[*b as usize]) {
                        out.push(Event::MouseUp { pos, button: b });
                    }
                    out.push(Event::By(0));
                    down = [false; 3];
                }
                Event::Mods(m) if by == 0 => keys = !m.is_empty(),
                Event::MouseDown { .. } | Event::Scroll { .. } | Event::Magnify { .. } if by != 0 && keys && !held => {
                    self.hold_back_for(by, HOLDING, false);
                    continue;
                }
                Event::MouseDown { .. } | Event::Scroll { .. } | Event::Magnify { .. } if held && holds != by => {
                    if by != 0 {
                        self.hold_back_for(by, HOLDING, false);
                    }
                    continue;
                }
                Event::MouseMove { .. } | Event::MouseUp { .. } | Event::MouseLeave | Event::SmartZoom { .. } | Event::Pressure { .. }
                    if held && holds != by =>
                {
                    continue;
                }
                _ => {}
            }
            match &e {
                Event::MouseDown { button, .. } => (holds, down[*button as usize]) = (by, true),
                Event::MouseUp { button, .. } => down[*button as usize] = false,
                _ => {}
            }
            out.push(e);
        }
        out
    }
    /// Why gestures of requests wait: the person holds a button, a modifier or a key that changes what a press means.
    pub fn person_holds(&self) -> bool {
        self.input.any_down() && self.m.doer.down == 0 || !self.m.doer.mods.is_empty() || self.m.cmd.held_by() == Some(0)
    }
    /// Before the events of a batch.
    pub(crate) fn done_by(&mut self, by: u32, events: &[Event], f: &mut dyn FnMut(&mut Ui)) {
        let acts = |e: &Event| match e {
            Event::MouseMove { .. } => self.input.any_down(),
            Event::MouseLeave | Event::Window(_) | Event::WindowFocus(_) | Event::Tick | Event::By(_) => false,
            _ => true,
        };
        let frame = self.frame_no();
        if by == 0 && !events.iter().any(acts) {
            // nobody does anything: it belongs to what was done last, if that was a moment ago
            let d = &mut self.m.doer;
            d.by = match () {
                _ if self.input.any_down() => d.down,
                _ if d.at + 1 < frame => 0,
                _ => d.by,
            };
            self.plat.by = d.by;
            return;
        }
        // commands that somebody else ran are carried out first: a pass has one doer
        let mut k = 0;
        while k < 4 && self.m.cmd.next_by().is_some_and(|n| n != by) {
            self.settle_pass(f);
            k += 1;
        }
        let typed = events.iter().any(|e| match e {
            Event::Key { mods, .. } => !mods.cmd(),
            e => matches!(e, Event::Text(_) | Event::Ime(_) | Event::Edit(_)),
        });
        if by == 0 && self.m.doer.by != 0 {
            self.input.mods = self.m.doer.mods;
        }
        if by == 0 {
            self.person_did()
        }
        let d = &mut self.m.doer;
        (d.by, d.at) = (by, frame);
        self.plat.by = by;
        d.taking = events.contains(&Event::TakeBack);
        if by == 0 {
            d.person = frame;
            if typed {
                d.keys = 0;
            }
            for e in events {
                match e {
                    Event::Mods(m) | Event::Key { mods: m, .. } | Event::KeyUp { mods: m, .. } => d.mods = *m,
                    Event::WindowFocus(false) => d.mods = Mods::NONE,
                    _ => {}
                }
            }
        } else {
            d.last = by;
            d.leaves(by);
        }
        if events.iter().any(|e| matches!(e, Event::MouseDown { .. })) {
            (d.down, d.hold) = (by, None);
        }
    }
    /// Whose this pass is: 0 = the person's, else the number of a request.
    pub fn done_for(&self) -> u32 {
        self.m.doer.by
    }
    /// What `f` does is done for a request of an agent.
    pub fn doing<R>(&mut self, by: u32, f: impl FnOnce(&mut Ui) -> R) -> R {
        self.m.doer.leaves(by);
        let old = std::mem::replace(&mut self.m.doer.by, by);
        self.plat.by = by;
        let r = f(self);
        self.m.doer.by = old;
        self.plat.by = old;
        r
    }
    /// A gesture or a command that did nothing, and why.
    pub fn held_back(&mut self, why: impl Into<String>) {
        self.hold_back(why, false)
    }
    /// The same; it is the better answer than one before it.
    pub(crate) fn held_back_by_field(&mut self) {
        if let Some(why) = self.refused_text() {
            self.hold_back(why, true)
        }
    }
    fn hold_back(&mut self, why: impl Into<String>, better: bool) {
        self.hold_back_for(self.m.doer.by, why, better)
    }
    fn hold_back_for(&mut self, by: u32, why: impl Into<String>, better: bool) {
        let list = &mut self.m.doer.why;
        match list.iter_mut().find(|x| x.0 == by) {
            // the person sees it
            _ if by == 0 => {}
            Some(x) if better => x.1 = why.into(),
            Some(_) => {}
            None => {
                if list.len() >= 32 {
                    list.remove(0);
                }
                list.push((by, why.into()));
            }
        }
    }
    /// Why the last gesture or command of this request did nothing.
    pub fn take_held_back(&mut self, by: u32) -> Option<String> {
        let list = &mut self.m.doer.why;
        list.iter().position(|x| x.0 == by).map(|i| list.remove(i).1)
    }
    /// A person is typing: the field that has the keyboard is theirs.
    pub fn person_types(&self) -> bool {
        self.m.doer.keys == 0 && self.edited_text().is_some()
    }
    /// The field has the keyboard again: it is still whose it was.
    pub(crate) fn focus_back(&mut self, id: Id) {
        let keys = self.m.doer.keys;
        self.set_focus(id, true);
        self.m.doer.keys = keys;
    }
    /// Last frame in which the person did something.
    pub fn person_acted(&self) -> u64 {
        self.m.doer.person
    }
    /// A scroll, a wheel or a pinch moved something: whoever takes one says so.
    pub fn moved(&mut self) {
        self.m.doer.moved = true
    }
    /// What the last press of a request took hold of: None = nothing, else whether that can be dragged.
    pub fn took_hold(&self) -> Option<(Id, bool)> {
        self.m.doer.hold
    }
    /// End of a pass: what nobody took.
    pub(crate) fn end_doing(&mut self) {
        // (a secret of the window that a request would have put onto the pasteboard: it is told why nothing was copied)
        if let Some(by) = self.plat.kept.take() {
            self.hold_back_for(by, super::pasteboard::KEPT, true)
        }
        let moved = std::mem::take(&mut self.m.doer.moved);
        if std::mem::take(&mut self.m.doer.taking) {
            // a press that had not become a drag, or a drag that Escape does not take back, ends where it is
            (self.m.active, self.m.dnd) = (None, None);
            self.input.take(Mods::NONE, Key::Escape);
            self.relayout();
            return;
        }
        if self.m.doer.by == 0 {
            return;
        }
        if self.input.pressed.is_some() {
            let hit = |id: Id| self.m.hits.iter().any(|h| h.id == id && h.sense.has(Sense::DRAG));
            self.m.doer.hold = self.m.active.map(|a| (a.id, a.dragging || hit(a.id)));
        }
        if let Some(k) = self.input.peek_key() {
            let key = Shortcut { mods: k.mods, key: k.key };
            self.held_back(format!("{} means nothing here", key.label_in(crate::i18n::Lang::En)));
        }
        let scrolls = self.input.scroll.is_some_and(|s| s.delta.len() > 0.0);
        if (scrolls || self.input.magnify != 0.0) && !moved {
            let to = if scrolls { self.m.scroll_target } else { self.m.zoom_target };
            let what = self.m.tree.by_id(to).map_or("what is there", |n| n.path.as_str());
            let m = self.input.mods;
            let sizes = !scrolls || grammar::scroll_zooms(m) || grammar::scroll_sizes(m);
            self.held_back(match (to.is_none(), sizes) {
                (true, true) => "nothing at that place gets larger or smaller".to_string(),
                (true, false) => "nothing at that place scrolls, or not any further".to_string(),
                (false, true) => format!("{what} does not get any larger or smaller"),
                (false, false) => format!("{what} does not move any further that way"),
            });
        }
    }
    /// A drag of objects ends here: was it taken?
    pub(crate) fn end_drop(&mut self) {
        let Some(d) = &self.m.dnd else { return };
        let why = match &d.words {
            // the place says why not
            Some((w, true)) => w.clone(),
            _ if d.dropped => return,
            _ => "nothing at that place takes what is dragged".to_string(),
        };
        if self.input.released == Some(MouseButton::Left) {
            self.held_back(why);
        }
    }
}
