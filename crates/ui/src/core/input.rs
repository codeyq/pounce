//! Platform-independent input events and the per-pass input snapshot.
use crate::i18n::{Lang, in_lang};
use crate::text::edit::{EditCmd, Motion};
use pn_base::{Vec2, vec2};
use std::ops::Range;
use std::path::PathBuf;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// Modifier keys.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Mods(pub u8);
impl Mods {
    pub const NONE: Mods = Mods(0);
    pub const SHIFT: Mods = Mods(1);
    pub const CTRL: Mods = Mods(2);
    pub const ALT: Mods = Mods(4);
    pub const CMD: Mods = Mods(8);
    pub const fn with(self, o: Mods) -> Mods {
        Mods(self.0 | o.0)
    }
    pub const fn without(self, o: Mods) -> Mods {
        Mods(self.0 & !o.0)
    }
    pub fn has(self, o: Mods) -> bool {
        self.0 & o.0 == o.0
    }
    pub fn shift(self) -> bool {
        self.0 & 1 != 0
    }
    pub fn ctrl(self) -> bool {
        self.0 & 2 != 0
    }
    pub fn alt(self) -> bool {
        self.0 & 4 != 0
    }
    pub fn cmd(self) -> bool {
        self.0 & 8 != 0
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}
impl std::ops::BitOr for Mods {
    type Output = Mods;
    fn bitor(self, o: Mods) -> Mods {
        self.with(o)
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// Printable key, lower case, independent of ⇧.
    Char(char),
    Space,
    Enter,
    Tab,
    Escape,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    F(u8),
}
impl Key {
    pub fn parse(s: &str) -> Option<Key> {
        let l = s.to_lowercase();
        Some(match l.as_str() {
            "space" | " " => Key::Space,
            "enter" | "return" => Key::Enter,
            "tab" => Key::Tab,
            "esc" | "escape" => Key::Escape,
            "backspace" => Key::Backspace,
            "delete" | "del" => Key::Delete,
            "left" => Key::Left,
            "right" => Key::Right,
            "up" => Key::Up,
            "down" => Key::Down,
            "home" => Key::Home,
            "end" => Key::End,
            "pageup" | "pgup" => Key::PageUp,
            "pagedown" | "pgdn" => Key::PageDown,
            "plus" => Key::Char('+'),
            "minus" => Key::Char('-'),
            _ => {
                let mut c = l.chars();
                let first = c.next()?;
                if c.next().is_none() {
                    Key::Char(first)
                } else if first == 'f' {
                    Key::F(l[1..].parse().ok().filter(|n| (1..=24).contains(n))?)
                } else {
                    return None;
                }
            }
        })
    }
    /// Menu glyph.
    pub fn symbol(self) -> String {
        self.symbol_in(crate::i18n::lang())
    }
    fn symbol_in(self, l: Lang) -> String {
        match self {
            Key::Char(c) => c.to_uppercase().collect(),
            Key::Space => in_lang(l, "Space", "空格").into(),
            Key::Enter => "↩".into(),
            Key::Tab => "⇥".into(),
            Key::Escape => "⎋".into(),
            Key::Backspace => "⌫".into(),
            Key::Delete => "⌦".into(),
            Key::Left => "←".into(),
            Key::Right => "→".into(),
            Key::Up => "↑".into(),
            Key::Down => "↓".into(),
            Key::Home => "↖".into(),
            Key::End => "↘".into(),
            Key::PageUp => "⇞".into(),
            Key::PageDown => "⇟".into(),
            Key::F(n) => format!("F{n}"),
        }
    }
}

/// Key plus modifiers.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Shortcut {
    pub mods: Mods,
    pub key: Key,
}
impl Shortcut {
    pub const fn new(mods: Mods, key: Key) -> Shortcut {
        Shortcut { mods, key }
    }
    pub const fn plain(key: Key) -> Shortcut {
        Shortcut { mods: Mods::NONE, key }
    }
    pub const fn ch(c: char) -> Shortcut {
        Shortcut { mods: Mods::NONE, key: Key::Char(c) }
    }
    pub const fn cmd(c: char) -> Shortcut {
        Shortcut { mods: Mods::CMD, key: Key::Char(c) }
    }
    pub const fn cmd_shift(c: char) -> Shortcut {
        Shortcut { mods: Mods(9), key: Key::Char(c) }
    }
    /// "cmd+shift+s", "alt+left", "f5", "j".
    pub fn parse(s: &str) -> Option<Shortcut> {
        let mut mods = Mods::NONE;
        let parts: Vec<&str> = if s == "+" { vec!["+"] } else { s.split('+').map(str::trim).collect() };
        let (last, rest) = parts.split_last()?;
        for m in rest {
            mods = mods
                | match m.to_lowercase().as_str() {
                    "cmd" | "command" | "meta" | "super" => Mods::CMD,
                    "shift" => Mods::SHIFT,
                    "alt" | "opt" | "option" => Mods::ALT,
                    "ctrl" | "control" => Mods::CTRL,
                    _ => return None,
                };
        }
        Some(Shortcut { mods, key: Key::parse(last)? })
    }
    /// "⇧⌘S" in the standard macOS modifier order.
    pub fn label(&self) -> String {
        self.label_in(crate::i18n::lang())
    }
    /// The same in a given language (agents are told it in English).
    pub fn label_in(&self, l: Lang) -> String {
        let mut o = String::new();
        for (m, g) in [(Mods::CTRL, '⌃'), (Mods::ALT, '⌥'), (Mods::SHIFT, '⇧'), (Mods::CMD, '⌘')] {
            if self.mods.has(m) {
                o.push(g);
            }
        }
        o.push_str(&self.key.symbol_in(l));
        o
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// Wheel click without gesture phases.
    #[default]
    None,
    Began,
    Changed,
    Ended,
    /// Inertia after the fingers left the trackpad.
    Momentum,
    MomentumEnded,
}
#[derive(Clone, Debug, PartialEq)]
pub enum ImeEvent {
    /// Composition changed: text, selection inside it (bytes), optional range of the document it replaces (bytes).
    Marked { text: String, sel: Range<usize>, replace: Option<Range<usize>> },
    /// Text committed, optionally replacing an explicit document range (bytes).
    Commit { text: String, replace: Option<Range<usize>> },
    /// Keep the composition as typed.
    Unmark,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DragPhase {
    Over,
    Leave,
    Drop,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TouchPhase {
    Began,
    Moved,
    Ended,
    /// The system has taken it for something else.
    Cancelled,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// `delta` is the physical motion; it keeps flowing while the cursor is captured and `pos` stands still.
    MouseMove {
        pos: Vec2,
        delta: Vec2,
    },
    MouseDown {
        pos: Vec2,
        button: MouseButton,
        clicks: u32,
    },
    MouseUp {
        pos: Vec2,
        button: MouseButton,
    },
    MouseLeave,
    /// Points; positive y scrolls towards the start of the content.
    Scroll {
        pos: Vec2,
        delta: Vec2,
        precise: bool,
        phase: Phase,
    },
    /// Relative scale change (0.1 = 10 % larger).
    Magnify {
        pos: Vec2,
        amount: f32,
    },
    SmartZoom {
        pos: Vec2,
    },
    /// Three fingers: x > 0 to the left, which is back, x < 0 to the right, forward (the signs of the system, as browsers read them).
    Swipe {
        pos: Vec2,
        delta: Vec2,
    },
    /// Stage 2: pressed harder than a click. Stage 0 with a pressure: a pen.
    Pressure {
        stage: u8,
        pressure: f32,
    },
    /// A finger or a pen on the display (`touch.rs`). `pressure`: a pen, and how hard it is pressed, 0 to 1.
    Touch {
        id: u64,
        pos: Vec2,
        phase: TouchPhase,
        pressure: Option<f32>,
    },
    Key {
        key: Key,
        mods: Mods,
        repeat: bool,
    },
    KeyUp {
        key: Key,
        mods: Mods,
    },
    Mods(Mods),
    /// Plain text input.
    Text(String),
    Ime(ImeEvent),
    /// Editing command resolved by the system key bindings or the Edit menu.
    Edit(EditCmd),
    /// Menu or application command.
    Command(String),
    /// What is being dragged goes back (the press of somebody else comes first).
    TakeBack,
    /// Files dragged over the window.
    Files {
        pos: Vec2,
        paths: Vec<PathBuf>,
        phase: DragPhase,
    },
    /// The pointer is in another window: positions that follow are in its points.
    Window(super::WindowId),
    /// Whose the events that follow are: 0 = the person's, else the number of an agent's request (`Ui::take_held_back`).
    By(u32),
    WindowFocus(bool),
    /// Nothing happened, just rebuild.
    Tick,
}
impl Event {
    /// Discrete events are delivered one per pass.
    pub(crate) fn discrete(&self) -> bool {
        matches!(
            self,
            Event::MouseDown { .. }
                | Event::MouseUp { .. }
                | Event::Key { .. }
                | Event::KeyUp { .. }
                | Event::Text(_)
                | Event::Ime(_)
                | Event::Edit(_)
                | Event::Command(_)
                | Event::SmartZoom { .. }
                | Event::TakeBack
                | Event::Swipe { .. }
                | Event::WindowFocus(_)
                | Event::Files { phase: DragPhase::Drop, .. }
        )
    }
}

#[derive(Copy, Clone, Debug)]
pub struct KeyEvent {
    pub key: Key,
    pub mods: Mods,
    pub repeat: bool,
}
#[derive(Copy, Clone, Debug)]
pub struct ScrollInput {
    pub delta: Vec2,
    pub precise: bool,
    pub phase: Phase,
    /// A gesture began among these events.
    pub began: bool,
}
#[derive(Clone, Debug)]
pub struct FileDrag {
    pub pos: Vec2,
    pub paths: Vec<PathBuf>,
    pub phase: DragPhase,
}

/// Input state of the current pass. At most one discrete event happens per pass.
#[derive(Clone, Debug)]
pub struct Input {
    /// Window under the pointer, and where the pointer is in it. `mouse` is far away while another window is being built.
    pub win: super::WindowId,
    pub(crate) pointer: (Vec2, bool),
    pub mouse: Vec2,
    /// Mouse is over the window.
    pub inside: bool,
    /// Motion since the previous pass.
    pub delta: Vec2,
    pub down: [bool; 3],
    /// Button pressed in this pass with its click count.
    pub pressed: Option<(MouseButton, u32)>,
    pub released: Option<MouseButton>,
    pub mods: Mods,
    pub scroll: Option<ScrollInput>,
    pub magnify: f32,
    pub smart_zoom: bool,
    pub swipe: Option<Vec2>,
    pub pressure: (u8, f32),
    /// The button that is down was pressed harder in this pass.
    pub force: bool,
    pub(crate) key: Option<KeyEvent>,
    pub key_up: Option<(Key, Mods)>,
    pub(crate) text: Option<String>,
    pub(crate) ime: Option<ImeEvent>,
    pub(crate) edit: Option<EditCmd>,
    pub(crate) command: Option<String>,
    pub files: Option<FileDrag>,
    /// Keys currently held.
    pub keys_down: Vec<Key>,
    pub window_focused: bool,
    /// Seconds since start.
    pub time: f64,
    /// Seconds since the previous frame (0 in extra passes).
    pub dt: f32,
    /// Discrete or continuous input arrived in this pass.
    pub any: bool,
}
impl Default for Input {
    fn default() -> Self {
        Input {
            win: super::WindowId::MAIN,
            pointer: (vec2(-1e4, -1e4), false),
            mouse: vec2(-1e4, -1e4),
            inside: false,
            delta: vec2(0.0, 0.0),
            down: [false; 3],
            pressed: None,
            released: None,
            mods: Mods::NONE,
            scroll: None,
            magnify: 0.0,
            smart_zoom: false,
            swipe: None,
            pressure: (0, 0.0),
            force: false,
            key: None,
            key_up: None,
            text: None,
            ime: None,
            edit: None,
            command: None,
            files: None,
            keys_down: vec![],
            window_focused: true,
            time: 0.0,
            dt: 0.0,
            any: false,
        }
    }
}
impl Input {
    pub(crate) fn begin_pass(&mut self) {
        self.delta = vec2(0.0, 0.0);
        self.pressed = None;
        self.released = None;
        self.scroll = None;
        self.magnify = 0.0;
        self.smart_zoom = false;
        self.swipe = None;
        self.force = false;
        self.key = None;
        self.key_up = None;
        self.text = None;
        self.ime = None;
        self.edit = None;
        self.command = None;
        self.files = None;
        self.any = false;
    }
    pub(crate) fn apply(&mut self, e: Event) {
        self.any |= !matches!(e, Event::Tick | Event::By(_));
        match e {
            Event::MouseMove { pos, delta } => {
                self.mouse = pos;
                self.inside = true;
                self.delta = self.delta + delta;
            }
            Event::MouseDown { pos, button, clicks } => {
                self.mouse = pos;
                self.inside = true;
                self.down[button as usize] = true;
                self.pressed = Some((button, clicks));
            }
            Event::MouseUp { pos, button } => {
                self.mouse = pos;
                self.down[button as usize] = false;
                self.released = Some(button);
            }
            Event::MouseLeave => {
                self.inside = false;
                if self.down == [false; 3] {
                    self.mouse = vec2(-1e4, -1e4);
                }
            }
            Event::Scroll { pos, delta, precise, phase } => {
                self.mouse = pos;
                self.inside = true;
                let s = self.scroll.get_or_insert(ScrollInput { delta: vec2(0.0, 0.0), precise, phase, began: false });
                // several may arrive at once: that a gesture began is not lost
                s.began |= matches!(phase, Phase::Began | Phase::None);
                s.delta = s.delta + delta;
                s.precise = precise;
                s.phase = phase;
            }
            Event::Magnify { pos, amount } => {
                self.mouse = pos;
                self.magnify += amount;
            }
            Event::SmartZoom { pos } => {
                self.mouse = pos;
                self.smart_zoom = true;
            }
            Event::Swipe { pos, delta } => {
                self.mouse = pos;
                self.swipe = Some(delta);
            }
            Event::Pressure { stage, pressure } => {
                self.force |= stage >= 2 && self.pressure.0 < 2;
                self.pressure = (stage, pressure);
            }
            Event::Key { key, mods, repeat } => {
                self.mods = mods;
                self.key = Some(KeyEvent { key, mods, repeat });
                if !self.keys_down.contains(&key) {
                    self.keys_down.push(key);
                }
            }
            Event::KeyUp { key, mods } => {
                self.mods = mods;
                self.key_up = Some((key, mods));
                self.keys_down.retain(|k| *k != key);
            }
            Event::Mods(m) => self.mods = m,
            Event::Text(t) => self.text = Some(t),
            Event::Ime(i) => self.ime = Some(i),
            Event::Edit(c) => self.edit = Some(c),
            Event::Command(c) => self.command = Some(c),
            Event::Files { pos, paths, phase } => {
                self.mouse = pos;
                self.inside = phase != DragPhase::Leave;
                self.files = Some(FileDrag { pos, paths, phase });
            }
            Event::Window(w) => {
                if self.win != w {
                    self.win = w;
                    (self.mouse, self.inside) = (vec2(-1e4, -1e4), false);
                }
            }
            Event::WindowFocus(f) => {
                self.window_focused = f;
                if !f {
                    self.mods = Mods::NONE;
                    self.keys_down.clear();
                }
            }
            Event::Tick | Event::By(_) | Event::TakeBack | Event::Touch { .. } => {}
        }
    }
    /// How hard a pen is pressed, 0 to 1; None: there is none, or it does not say.
    pub fn pen(&self) -> Option<f32> {
        (self.pressure.0 == 0 && self.pressure.1 > 0.0).then_some(self.pressure.1)
    }
    pub fn any_down(&self) -> bool {
        self.down != [false; 3]
    }
    /// The hand did something in this pass: let a button go, pressed a key, scrolled, typed, zoomed, swiped, chose from the menu bar or dropped files. A
    /// pointer that only moves, a button that is only pressed, a modifier, and a window that gains or loses the keyboard have done nothing yet.
    pub fn acted(&self) -> bool {
        let files = self.files.as_ref().is_some_and(|f| f.phase == DragPhase::Drop);
        self.released.is_some() || self.key.is_some() || self.scroll.is_some() || self.text.is_some() || self.ime.is_some() || self.edit.is_some() || self.command.is_some()
            || self.magnify != 0.0 || self.smart_zoom || self.swipe.is_some() || files
    }
    /// Where the pointer is, in the window that it is in, whichever is being built.
    pub fn pointer_at(&self) -> Vec2 {
        self.pointer.0
    }
    /// The key event of this pass, if nobody consumed it yet.
    pub fn peek_key(&self) -> Option<KeyEvent> {
        self.key
    }
    /// Consume the key event if it matches exactly.
    pub fn take(&mut self, mods: Mods, key: Key) -> bool {
        let hit = self.key.is_some_and(|k| k.key == key && k.mods == mods);
        if hit {
            self.key = None;
        }
        hit
    }
    pub fn take_shortcut(&mut self, s: Shortcut) -> bool {
        self.take(s.mods, s.key)
    }
    /// Consume the key event if `f` accepts it.
    pub fn take_if(&mut self, f: impl FnOnce(&KeyEvent) -> bool) -> Option<KeyEvent> {
        let k = self.key?;
        if f(&k) { self.key.take() } else { None }
    }
    /// Consume an application/menu command by id.
    pub fn take_command(&mut self, id: &str) -> bool {
        let hit = self.command.as_deref() == Some(id);
        if hit {
            self.command = None;
        }
        hit
    }
    /// Consume whatever command arrived.
    pub fn take_any_command(&mut self) -> Option<String> {
        self.command.take()
    }
    /// Consume typed text.
    pub fn take_text(&mut self) -> Option<String> {
        self.text.take()
    }
    pub fn take_edit(&mut self) -> Option<EditCmd> {
        self.edit.take()
    }
}

/// Default macOS key bindings for text editing, used when the system did not resolve the key (headless, fields inside menus).
pub fn edit_cmd(k: &KeyEvent) -> Option<EditCmd> {
    use EditCmd::*;
    let m = k.mods;
    let ext = m.shift();
    let (cmd, alt, ctrl) = (m.cmd(), m.alt(), m.ctrl());
    Some(match k.key {
        Key::Left if cmd => Move(Motion::LineStart, ext),
        Key::Right if cmd => Move(Motion::LineEnd, ext),
        Key::Up if cmd => Move(Motion::DocStart, ext),
        Key::Down if cmd => Move(Motion::DocEnd, ext),
        Key::Left if alt => Move(Motion::WordLeft, ext),
        Key::Right if alt => Move(Motion::WordRight, ext),
        Key::Up if alt => Move(Motion::ParaStart, ext),
        Key::Down if alt => Move(Motion::ParaEnd, ext),
        Key::Left => Move(Motion::Left, ext),
        Key::Right => Move(Motion::Right, ext),
        Key::Up => Move(Motion::Up, ext),
        Key::Down => Move(Motion::Down, ext),
        Key::Home => Move(Motion::DocStart, ext),
        Key::End => Move(Motion::DocEnd, ext),
        Key::PageUp => Move(Motion::PageUp, ext),
        Key::PageDown => Move(Motion::PageDown, ext),
        Key::Backspace if cmd => Delete(Motion::LineStart),
        Key::Backspace if alt => Delete(Motion::WordLeft),
        Key::Backspace => Delete(Motion::Left),
        Key::Delete if alt => Delete(Motion::WordRight),
        Key::Delete => Delete(Motion::Right),
        Key::Enter if !cmd => Newline,
        Key::Tab => {
            if ext {
                BackTab
            } else {
                Tab
            }
        }
        Key::Escape => Cancel,
        Key::Char('a') if cmd => SelectAll,
        Key::Char('c') if cmd => Copy,
        Key::Char('x') if cmd => Cut,
        Key::Char('v') if cmd => Paste,
        Key::Char('z') if cmd && ext => Redo,
        Key::Char('z') if cmd => Undo,
        Key::Char('a') if ctrl => Move(Motion::ParaStart, ext),
        Key::Char('e') if ctrl => Move(Motion::ParaEnd, ext),
        Key::Char('f') if ctrl => Move(Motion::Right, ext),
        Key::Char('b') if ctrl => Move(Motion::Left, ext),
        Key::Char('n') if ctrl => Move(Motion::Down, ext),
        Key::Char('p') if ctrl => Move(Motion::Up, ext),
        Key::Char('h') if ctrl => Delete(Motion::Left),
        Key::Char('d') if ctrl => Delete(Motion::Right),
        Key::Char('k') if ctrl => Delete(Motion::ParaEnd),
        Key::Char('t') if ctrl => Transpose,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcuts() {
        let s = Shortcut::parse("cmd+shift+s").unwrap();
        assert_eq!(s, Shortcut::cmd_shift('s'));
        assert_eq!(s.label(), "⇧⌘S");
        assert_eq!(Shortcut::parse("alt+left").unwrap().label(), "⌥←");
        assert_eq!(Shortcut::parse("f12").unwrap().key, Key::F(12));
        assert_eq!(Shortcut::parse("cmd+plus").unwrap().label(), "⌘+");
        assert!(Shortcut::parse("hyper+x").is_none());
        assert!(Shortcut::parse("f99").is_none());
    }
    #[test]
    fn consume() {
        let mut i = Input::default();
        i.apply(Event::Key { key: Key::Char('j'), mods: Mods::NONE, repeat: false });
        assert!(!i.take(Mods::SHIFT, Key::Char('j')));
        assert!(i.take(Mods::NONE, Key::Char('j')));
        assert!(!i.take(Mods::NONE, Key::Char('j')));
    }
}
