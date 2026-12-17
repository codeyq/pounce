//! What the person at the window is in the middle of. What comes by itself (a photo from a camera, a job that is done, an edit from elsewhere) asks here first and waits: it takes neither the
//! keyboard nor the field, the menu, the popover or the pull away from them, and puts nothing else under their hand (G-05).
use super::input::{Event, Key, Mods};
use super::Ui;

/// What a person is in the middle of.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AtHand {
    /// A field has the keyboard: what is typed is for what it was opened for.
    Typing,
    /// A menu, a popover or a question stands open.
    Open,
    /// A button or a key is held, or something is pulled.
    Held,
    /// A command that they gave is still to be carried out.
    Runs,
    /// They did something a moment ago: it, and what they do next, is meant for what they saw then.
    Acted,
}
/// So long what a person does is for what they saw before: nobody sees, decides and presses in less.
pub const MOMENT: f64 = 0.6;
/// So long after the last letter those that come are still of that text.
const LETTERS: f64 = 3.0;

/// Letters whose field went away by itself.
#[derive(Default)]
pub(crate) struct Letters {
    /// The last thing that the person did was to type into a field, and when.
    typed: Option<f64>,
    /// The field that they typed into went, with nothing done by them: until when what they go on typing is for it.
    gone: Option<f64>,
    said: bool,
}
impl Ui {
    /// What the person is in the middle of; None: their hands are free. (What an agent or a device does is not theirs.)
    pub fn at_hand(&self) -> Option<AtHand> {
        let d = &self.m.doer;
        if self.typing() && d.keys == 0 && !self.m.typing_message {
            return Some(AtHand::Typing);
        }
        if self.m.popups.iter().any(|p| p.by == 0) || self.asking(true) {
            return Some(AtHand::Open);
        }
        if self.input.any_down() || self.pointer_busy() || self.m.cmd.held_by() == Some(0) {
            return Some(AtHand::Held);
        }
        if self.m.cmd.waits_for_person() {
            return Some(AtHand::Runs);
        }
        (self.input.time - d.person_at < MOMENT).then_some(AtHand::Acted)
    }
    /// Before the events of the person: what they type on into a field that went away by itself is no command for whatever stands there now. It ends with the first thing that is no text, and after
    /// a while without a letter.
    pub(crate) fn letters_left(&mut self, events: &mut Vec<Event>) {
        let now = self.input.time;
        let text = |e: &Event| match e {
            Event::Text(_) | Event::Ime(_) => true,
            Event::Key { key, mods, .. } => !mods.cmd() && !mods.ctrl() && matches!(key, Key::Char(_) | Key::Space | Key::Backspace | Key::Delete),
            _ => false,
        };
        let ends = |e: &Event| matches!(e, Event::MouseDown { .. } | Event::Key { .. } | Event::Command(_) | Event::Scroll { .. } | Event::Edit(_));
        let over = self.m.letters.gone.is_some_and(|t| now > t) || events.iter().any(|e| !text(e) && ends(e)) || !self.m.typing.is_none();
        if over {
            // (Return, with which whoever types ends it, is the end of that text too)
            let gone = self.m.letters.gone.take().is_some_and(|t| now <= t) && self.m.typing.is_none();
            if gone {
                events.retain(|e| !matches!(e, Event::Key { key: Key::Enter, mods, .. } if *mods == Mods::NONE))
            }
        }
        if self.m.letters.gone.is_some() && events.iter().any(text) {
            events.retain(|e| !text(e));
            self.m.letters.gone = Some(now + LETTERS);
            if !std::mem::replace(&mut self.m.letters.said, true) {
                self.say(crate::i18n::tr("ui.field_gone").text)
            }
        }
        // (a key that only opened the field is none of its letters)
        if events.iter().any(text) && !self.m.typing.is_none() {
            self.m.letters.typed = Some(now)
        } else if events.iter().any(ends) {
            self.m.letters.typed = None
        }
    }
    /// At the end of a pass: the field that the person types into is not there any more, and they did nothing that ends it.
    pub(crate) fn letters_end(&mut self) {
        let was = !self.m.typing_was.is_none() && self.m.typing.is_none();
        if was && self.m.doer.keys == 0 && self.m.letters.typed.is_some_and(|t| self.input.time - t < LETTERS) {
            self.m.letters.gone = Some(self.input.time + LETTERS);
            self.m.letters.said = false
        }
    }
    /// A menu that the person has opened stands open.
    pub fn person_menu(&self) -> bool {
        self.m.popups.iter().any(|p| p.menu && p.by == 0)
    }
    /// The person is writing: the last thing that they did was a letter, a moment ago.
    pub fn person_writes(&self) -> bool {
        self.typing() && self.m.letters.typed.is_some_and(|t| self.input.time - t < LETTERS * 0.5)
    }
    /// The person did something in this batch of events.
    pub(crate) fn person_did(&mut self) {
        self.m.doer.person_at = self.input.time
    }
}
