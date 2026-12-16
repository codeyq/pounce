//! The pointer by keys (ui-accessibility, full keyboard operation): a cross over what has the keyboard, which the arrows move; Space holds the button down
//! and lets it go, Return clicks (twice quickly: a double click), Esc ends it (while Space holds the button it takes back what is carried, as by hand).
//! What a pointer does is done by the same events, wherever it is: an outline drawn with the pen, a stroke of paint, a colour picked in the picture, the
//! handle of an ease pulled, a point set on a curve anywhere (`⌥` Return), one more chosen (`⌘` Return). While a field is typed into, typing keeps its
//! keys: Return settles it, Esc gives the old text back, the arrows go in the text. What a right press shows at a place is shown there by `POINTER_MENU`, or
//! by `⌃` Return, the click with `⌃`; the keys are the menu's until it is closed, and the cross waits where it is.
use super::{Event, Id, Key, Mods, MouseButton, Role, Ui};
use pn_base::{Vec2, rect, vec2};

/// The command that begins and ends it.
pub const KEY_POINTER: &str = "pointer.keys";
/// The command that is a right press where the pointer is: the one by keys while it is on, else the one in the hand.
pub const POINTER_MENU: &str = "pointer.menu";
/// Points that an arrow goes; with ⇧ one, with ⌘ eight times as far.
pub const STEP: f32 = 8.0;
/// Two Returns within this time, at one place, are a double click.
const TWICE: f64 = 0.4;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct KeyPointer {
    pub at: Vec2,
    /// Space holds the button.
    down: bool,
    /// When and where Return clicked last.
    last: f64,
    last_at: Vec2,
    /// A right press is to come (`POINTER_MENU`).
    asks: bool,
    /// What it opened is a menu that has the keys, as long as it is open.
    menu: bool,
}
impl Ui {
    /// Where the pointer by keys is, while it is on.
    pub fn key_pointer(&self) -> Option<Vec2> {
        self.m.keypoint.map(|k| k.at)
    }
    /// It begins in the middle of what has the keyboard (else of the window), or it ends.
    pub(crate) fn toggle_key_pointer(&mut self) {
        if let Some(k) = self.m.keypoint.take() {
            self.m.keypoint_up = k.down;
            return self.repaint();
        }
        let f = self.m.focus;
        let had = self.m.focusables.iter().chain(self.m.focusables_prev.iter()).find(|x| x.id == f && !f.is_none()).map(|x| x.rect.center());
        let at = had.unwrap_or_else(|| self.screen().center());
        self.m.keypoint = Some(KeyPointer { at, down: false, last: f64::MIN, last_at: at, asks: false, menu: false });
        self.repaint();
    }
    /// A right press where the pointer is. False: no pointer is over the window, by keys or by hand.
    pub(crate) fn menu_at_pointer(&mut self) -> bool {
        let there = match &mut self.m.keypoint {
            Some(k) => {
                k.asks = true;
                true
            }
            None => {
                self.m.ask.at = self.input.inside.then_some((self.input.mouse, self.m.doer.by));
                self.input.inside
            }
        };
        if there {
            self.repaint()
        }
        there
    }
    /// Keys become what a pointer does while it is on; a hand on the real pointer ends it.
    pub(super) fn keyed_pointer(&mut self, events: Vec<Event>, scale: f32) -> Vec<Event> {
        if std::mem::take(&mut self.m.keypoint_up) {
            let pos = self.input.mouse * scale;
            let mut v = vec![Event::MouseUp { pos, button: MouseButton::Left }];
            v.extend(events);
            return v;
        }
        let Some(mut k) = self.m.keypoint else { return events };
        let s = self.screen();
        let mut out = Vec::with_capacity(events.len() + 2);
        let mut end = false;
        // (a menu that it opened has the keys until it is closed: its arrows, Return and Esc)
        k.menu &= self.m.popups.last().is_some_and(|p| p.menu);
        let right = |out: &mut Vec<Event>, at: Vec2| {
            let pos = at * scale;
            out.push(Event::Mods(Mods::NONE));
            out.push(Event::MouseMove { pos, delta: vec2(0.0, 0.0) });
            out.push(Event::MouseDown { pos, button: MouseButton::Right, clicks: 1 });
            out.push(Event::MouseUp { pos, button: MouseButton::Right });
        };
        if std::mem::take(&mut k.asks) && !k.down {
            right(&mut out, k.at);
            k.menu = true;
        }
        for e in events {
            // (a field that is typed into keeps its keys; Tab still goes on to another stop, and ends it)
            let key = matches!(e, Event::Key { .. } | Event::KeyUp { .. });
            let typing = self.m.text_focus && key && !matches!(e, Event::Key { key: Key::Tab, .. });
            if end || typing || k.menu && key {
                out.push(e);
                continue;
            }
            let pos = k.at * scale;
            match e {
                Event::Key { key: key @ (Key::Left | Key::Right | Key::Up | Key::Down), mods, .. } if !mods.ctrl() => {
                    let d = if mods.shift() {
                        1.0
                    } else if mods.cmd() {
                        STEP * 8.0
                    } else {
                        STEP
                    };
                    let by = match key {
                        Key::Left => vec2(-d, 0.0),
                        Key::Right => vec2(d, 0.0),
                        Key::Up => vec2(0.0, -d),
                        _ => vec2(0.0, d),
                    };
                    let to = vec2((k.at.x + by.x).clamp(s.x, s.r() - 1.0), (k.at.y + by.y).clamp(s.y, s.b() - 1.0));
                    out.push(Event::Mods(mods));
                    out.push(Event::MouseMove { pos: to * scale, delta: (to - k.at) * scale });
                    k.at = to;
                }
                Event::Key { key: Key::Space, mods, repeat } if !mods.cmd() && !mods.ctrl() => {
                    if !repeat && !k.down {
                        out.push(Event::Mods(mods));
                        out.push(Event::MouseMove { pos, delta: vec2(0.0, 0.0) });
                        out.push(Event::MouseDown { pos, button: MouseButton::Left, clicks: 1 });
                        k.down = true;
                    }
                }
                Event::KeyUp { key: Key::Space, .. } => {
                    if std::mem::take(&mut k.down) {
                        out.push(Event::MouseUp { pos, button: MouseButton::Left });
                    }
                }
                // with ⌃ it is the right press, as a click with ⌃ is: the menu of the place, whatever is chosen
                Event::Key { key: Key::Enter, mods, repeat } if mods == Mods::CTRL => {
                    if !repeat && !k.down {
                        right(&mut out, k.at);
                        k.menu = true;
                    }
                }
                // (with ⌥, ⇧ and ⌘ as a pointer has them)
                Event::Key { key: Key::Enter, mods, repeat } if !mods.ctrl() => {
                    if !repeat {
                        let now = self.input.time;
                        let clicks = if now - k.last < TWICE && k.last_at == k.at { 2 } else { 1 };
                        (k.last, k.last_at) = (if clicks == 2 { f64::MIN } else { now }, k.at);
                        out.push(Event::Mods(mods));
                        out.push(Event::MouseMove { pos, delta: vec2(0.0, 0.0) });
                        out.push(Event::MouseDown { pos, button: MouseButton::Left, clicks });
                        out.push(Event::MouseUp { pos, button: MouseButton::Left });
                        out.push(Event::Mods(Mods::NONE));
                    }
                }
                // while the button is held it is Esc in the middle of a gesture, as by hand: the gesture is taken back (G-26, G-61), and the
                // button is let go in the next pass, when nothing is carried any more
                e @ Event::Key { key: Key::Escape, .. } => {
                    if k.down {
                        out.push(e);
                        self.m.keypoint_up = true;
                    }
                    end = true;
                }
                Event::KeyUp { key: Key::Left | Key::Right | Key::Up | Key::Down | Key::Enter | Key::Escape, .. } => {}
                // the hand is on the real pointer again, or Tab goes on to another stop
                Event::MouseMove { delta, .. } if delta.x != 0.0 || delta.y != 0.0 => {
                    end = true;
                    out.push(e);
                }
                e @ (Event::MouseDown { .. } | Event::Key { key: Key::Tab, .. }) => {
                    if k.down {
                        out.push(Event::MouseUp { pos, button: MouseButton::Left });
                    }
                    end = true;
                    out.push(e);
                }
                e => out.push(e),
            }
        }
        self.m.keypoint = if end { None } else { Some(k) };
        if end {
            self.repaint();
        }
        out
    }
    /// The cross where it is, and what the keys do on the line at the bottom.
    pub(crate) fn draw_key_pointer(&mut self) {
        let Some(k) = self.m.keypoint else { return };
        let t = self.theme;
        let menu = self.cmds.shortcut(POINTER_MENU).map_or_else(|| "⌃↩".to_string(), |s| s.label());
        let words = crate::i18n::trf("ui.key_pointer", &[("menu", &menu)]);
        // (while its menu has the keys, what they do is the menu's to say)
        if !k.menu {
            self.set_hint(&words);
        }
        let w = self.input.win;
        self.in_window(w, |ui| {
            ui.layer(super::Z_TOAST - 1, rect(0.0, 0.0, 0.0, 0.0), false, Id::NONE, |ui| {
                let c = k.at;
                let hair = ui.draw.hair();
                ui.draw.circle_bordered(c, 9.0, crate::color::Color::CLEAR, 3.0 + 2.0 * hair, t.osc_casing);
                ui.draw.circle_bordered(c, 9.0, crate::color::Color::CLEAR, 2.0, t.accent);
                for (a, b) in [(vec2(-14.0, 0.0), vec2(-5.0, 0.0)), (vec2(5.0, 0.0), vec2(14.0, 0.0)), (vec2(0.0, -14.0), vec2(0.0, -5.0)), (vec2(0.0, 5.0), vec2(0.0, 14.0))] {
                    ui.draw.line(c + a, c + b, 2.0, t.accent);
                }
                let r = rect(c.x - 14.0, c.y - 14.0, 28.0, 28.0);
                ui.node(Id::new("key-pointer"), "key-pointer", r, Role::Badge, &words, |n| {
                    n.value(format!("{:.0} {:.0}", c.x, c.y));
                });
            });
        });
    }
}
