//! Keys as controls (hw-hid): `hid:keys/f13`, `hid:keys/ctrl+alt+1`. A macro pad that is a keyboard is never opened; its keys, and those of the keyboard, are
//! the keys that the Mac gives the window. On the page of its profile a key does what the profile says: the person's before the command that the keymap
//! gives the key, an agent's (or a file's) only on keys that the keymap gives none, for an agent never takes a key of the person's. On another page the
//! keymap's command stands.
use super::map::{Binding, File};
use crate::*;
use std::collections::BTreeMap;

/// The device of the keys.
pub const DEVICE: &str = "hid:keys";
/// It is a key.
pub fn is_key(control: &str) -> bool {
    control.strip_prefix(DEVICE).is_some_and(|r| r.starts_with('/'))
}
/// The names of keys that are no letters, as the keymap writes them; and what else they are called.
const NAMED: [(&str, &[&str]); 14] = [
    ("space", &[]),
    ("enter", &["return"]),
    ("tab", &[]),
    ("escape", &["esc"]),
    ("backspace", &[]),
    ("delete", &["del"]),
    ("left", &[]),
    ("right", &[]),
    ("up", &[]),
    ("down", &[]),
    ("home", &[]),
    ("end", &[]),
    ("pageup", &["pgup"]),
    ("pagedown", &["pgdn"]),
];
/// Modifiers in the order that the keymap writes them.
const MODS: [(&str, &[&str]); 4] =
    [("ctrl", &["control"]), ("alt", &["opt", "option"]), ("shift", &[]), ("cmd", &["command", "meta", "super"])];
/// Keys that never come to the window: the menu bar of Pounce does what they say first (Hide, Hide Others and Quit of the application menu, Minimize of the
/// Window menu: `pn_ui` `MenuRole::key`, held to this list by views `menus`), the Apple menu does (Lock Screen, Log Out), or macOS keeps them (its keyboard
/// shortcuts as it comes: switching programs and windows, Spotlight, input sources, emoji, screenshots, Mission Control, Force Quit, the Dock, moving the
/// focus of the keyboard, the Accessibility Shortcuts panel). No profile has one, nor any command of the keymap (`pn_ui` audit, G-14). Source: Apple, "Mac
/// keyboard shortcuts" (support.apple.com/en-us/102650, as published on 2026-12-14): common shortcuts; sleep, log out and shut down; Finder and system
/// shortcuts (Option-Command-D, Control-Space bar and the arrows); accessibility shortcuts (Control-F2 to Control-F8, the Grave accent ones,
/// Option-Command-F5). And the Mac's own table of System Settings › Keyboard › Keyboard Shortcuts (KeyboardSettings.appex, DefaultShortcutsTable.xml, macOS
/// 27.2), what is on there as it comes: Command-F5 (VoiceOver), Option-Command-Space bar (search in the Finder), Control-Shift-Command-3 and -4 (screenshots
/// to the clipboard), Control-F1 (keyboard access). Not here: F11, F14 and F15, which macro pads send and people free for it (they are told what macOS does
/// with them when they learn one: views `surfaces`); Control-Return and Shift-Command-/, which are commands of Pounce; what the page names only with Fn, the Power button or keys of media; Control-Option-Command-8, -Comma and -Period (invert
/// colours, contrast) and Control-Shift-F6 (the previous panel), for whether macOS takes them as it comes is not known here.
pub const RESERVED: [&str; 37] = [
    "cmd+h",
    "alt+cmd+h",
    "cmd+q",
    "cmd+m",
    "ctrl+cmd+q",
    "shift+cmd+q",
    "alt+shift+cmd+q",
    "cmd+tab",
    "shift+cmd+tab",
    "cmd+`",
    "cmd+space",
    // search in the Finder
    "alt+cmd+space",
    "ctrl+space",
    "ctrl+alt+space",
    "ctrl+cmd+space",
    "shift+cmd+3",
    "shift+cmd+4",
    "shift+cmd+5",
    // pictures of the screen, to the clipboard
    "ctrl+shift+cmd+3",
    "ctrl+shift+cmd+4",
    "ctrl+up",
    "ctrl+down",
    "ctrl+left",
    "ctrl+right",
    "alt+cmd+escape",
    // show or hide the Dock
    "alt+cmd+d",
    // move the focus to the window drawer
    "alt+cmd+`",
    // VoiceOver; the Accessibility Shortcuts panel
    "cmd+f5",
    "alt+cmd+f5",
    // keyboard access; move the focus to the menu bar, the Dock, the window, its toolbar, a floating window; how Tab moves it; the status menus
    "ctrl+f1",
    "ctrl+f2",
    "ctrl+f3",
    "ctrl+f4",
    "ctrl+f5",
    "ctrl+f6",
    "ctrl+f7",
    "ctrl+f8",
];
/// The last function key that macOS gives a window: there is no code of a key after F20 (Carbon, HIToolbox Events.h: kVK_F20 = 0x5A), so F21 to F24 of a
/// macro pad come to no window (`pn_ui` shell, the codes of keys).
pub const LAST_F: u8 = 20;
/// A key as the keymap writes it, whatever the order of its signs and their case ("Ctrl+Alt+1", "alt+ctrl+1" → "ctrl+alt+1"; "F13" → "f13").
pub fn written(s: &str) -> Result<String> {
    let s = s.trim();
    let parts: Vec<&str> = if s == "+" { vec!["+"] } else { s.split('+').map(str::trim).collect() };
    let not = || anyhow!("'{s}' is no key: write it like f13, ctrl+alt+1 or shift+cmd+k");
    let (last, rest) = parts.split_last().ok_or_else(not)?;
    let mut on = [false; 4];
    for m in rest {
        let m = m.to_lowercase();
        let i = MODS.iter().position(|(n, other)| *n == m || other.contains(&m.as_str())).ok_or_else(not)?;
        on[i] = true
    }
    let l = last.to_lowercase();
    let key = match NAMED.iter().find(|(n, other)| *n == l || other.contains(&l.as_str())) {
        Some((n, _)) => n.to_string(),
        None if l == "+" || l == "plus" => "plus".into(),
        None if l == "-" || l == "minus" => "minus".into(),
        None if l.chars().count() == 1 => l.clone(),
        None => match l.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
            Some(n) if (1..=LAST_F).contains(&n) && l == format!("f{n}") => l.clone(),
            Some(n) if (LAST_F + 1..=24).contains(&n) && l == format!("f{n}") => bail!("{} never comes to the window: macOS gives a window function keys up to F{}", l.to_uppercase(), LAST_F),
            _ => return Err(not()),
        },
    };
    let mut o: String = MODS.iter().zip(on).filter(|x| x.1).map(|x| format!("{}+", x.0.0)).collect();
    o.push_str(&key);
    ensure!(!RESERVED.contains(&o.as_str()), "{o} belongs to the system: it never comes to the window");
    ensure!(key != "escape", "Esc goes one level up, always: it is no control");
    Ok(o)
}
/// A control as it is kept: the key of a key written as the keymap writes it, every other as it is.
pub fn control(c: &str) -> Result<String> {
    match c.strip_prefix(DEVICE).and_then(|r| r.strip_prefix('/')) {
        Some(k) => Ok(format!("{DEVICE}/{}", written(k)?)),
        None => Ok(c.into()),
    }
}
/// The same where a control is only looked for: a key that cannot be is left as it was written.
pub fn plain(c: &str) -> String {
    control(c).unwrap_or_else(|_| c.into())
}
/// What the keymap of the window gives a key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Has {
    pub id: String,
    pub en: String,
    pub zh: String,
}
/// The keymap that the window has: key as it is written → its command.
pub type Keymap = BTreeMap<String, Has>;
/// A key that a profile has on a page.
#[derive(Clone, Debug, PartialEq)]
pub struct On {
    /// As the keymap writes it.
    pub key: String,
    /// The person put it there: it comes before the keymap.
    pub own: bool,
    /// Held, it comes again: a step of a parameter, the jog.
    pub repeat: bool,
    /// The parameter, the command or the word that it has.
    pub does: String,
    pub profile: String,
}
/// The keys that profiles have on a page, and what each one does there: of a key the binding that goes first (`File::of`).
pub fn on(f: &File, page: &str) -> Vec<On> {
    let mut v: Vec<On> = vec![];
    for b in f.on(page).into_iter().filter(|b| is_key(&b.control)) {
        let key = b.control[DEVICE.len() + 1..].to_string();
        if v.iter().any(|o| o.key == key) {
            continue;
        }
        let Some(first) = f.of(&b.control, page) else { continue };
        let profile =
            f.profiles.iter().find(|p| p.bindings.iter().any(|x| std::ptr::eq(x, first))).map(|p| p.name.clone()).unwrap_or_default();
        v.push(On { key, own: first.own(), repeat: repeats(first), does: first.what(), profile })
    }
    v
}
/// A held key comes again for what moves in steps.
fn repeats(b: &Binding) -> bool {
    if b.param.is_empty() { b.command == "jog" } else { b.mode.turns() }
}
/// What is said of a key that the keymap gives a command: whose it is now, by the binding that goes first.
pub fn said(key: &str, has: Option<&Has>, b: &Binding) -> Option<Value> {
    let h = has?;
    Some(if b.own() {
        json!({"instead_of": h.id, "note": format!("{key} is the shortcut of {} ({}): on the page of this profile it does this instead", h.en, h.id)})
    } else {
        json!({"keymap_first": h.id, "note": format!("{key} is the shortcut of {} ({}), which stands: what is not the person's own takes no key that has a command", h.en, h.id)})
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys_are_written_as_the_keymap_writes_them() {
        for (a, b) in [
            ("F13", "f13"),
            ("Alt+Ctrl+1", "ctrl+alt+1"),
            ("cmd+shift+K", "shift+cmd+k"),
            ("+", "plus"),
            ("ctrl+minus", "ctrl+minus"),
            ("ctrl+-", "ctrl+minus"),
            ("return", "enter"),
            ("option+pgdn", "alt+pagedown"),
            ("ctrl+/", "ctrl+/"),
        ] {
            assert_eq!(written(a).unwrap(), b, "{a}");
            assert_eq!(written(b).unwrap(), b, "{b}");
        }
        for bad in ["", "f25", "f0", "f013", "hyper+a", "ab", "ctrl+", "esc", "shift+escape", "cmd+q", "Cmd+Space", "alt+cmd+h", "Cmd+Ctrl+Q", "f21", "F24", "shift+f22"] {
            assert!(written(bad).is_err(), "{bad}");
        }
        assert_eq!(control("hid:keys/Ctrl+Alt+1").unwrap(), "hid:keys/ctrl+alt+1");
        assert_eq!(control("hid:Pad/button/1").unwrap(), "hid:Pad/button/1");
        assert!(is_key("hid:keys/f13") && !is_key("hid:keyspad/f13") && !is_key("midi:keys/1"));
    }
}
