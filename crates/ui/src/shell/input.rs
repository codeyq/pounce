//! Key and modifier translation.
#![allow(unsafe_code)]
use super::app::push;
use super::frame;
use crate::core::{Event, Key, Mods, Shortcut, input as core_input};
use crate::text::edit::{EditCmd, Motion};
use objc2::runtime::Sel;
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};

pub(super) fn mods_of(f: NSEventModifierFlags) -> Mods {
    let mut m = Mods::NONE;
    for (n, k) in [
        (NSEventModifierFlags::Command, Mods::CMD),
        (NSEventModifierFlags::Shift, Mods::SHIFT),
        (NSEventModifierFlags::Option, Mods::ALT),
        (NSEventModifierFlags::Control, Mods::CTRL),
    ] {
        if f.contains(n) {
            m = m | k;
        }
    }
    m
}
pub(super) fn current_mods() -> Mods {
    frame::with_core(|c| c.ui.input.mods).unwrap_or(Mods::NONE)
}
/// Key without modifiers in the current layout; keys of non-Latin layouts by their place on a US keyboard.
pub(super) fn key_of(e: &NSEvent) -> Option<(Key, Mods)> {
    if e.r#type() != NSEventType::KeyDown && e.r#type() != NSEventType::KeyUp {
        return None;
    }
    let mods = mods_of(e.modifierFlags());
    let code = e.keyCode();
    let special = match code {
        36 | 76 => Some(Key::Enter),
        48 => Some(Key::Tab),
        49 => Some(Key::Space),
        51 => Some(Key::Backspace),
        53 => Some(Key::Escape),
        117 => Some(Key::Delete),
        123 => Some(Key::Left),
        124 => Some(Key::Right),
        125 => Some(Key::Down),
        126 => Some(Key::Up),
        115 => Some(Key::Home),
        119 => Some(Key::End),
        116 => Some(Key::PageUp),
        121 => Some(Key::PageDown),
        122 => Some(Key::F(1)),
        120 => Some(Key::F(2)),
        99 => Some(Key::F(3)),
        118 => Some(Key::F(4)),
        96 => Some(Key::F(5)),
        97 => Some(Key::F(6)),
        98 => Some(Key::F(7)),
        100 => Some(Key::F(8)),
        101 => Some(Key::F(9)),
        109 => Some(Key::F(10)),
        103 => Some(Key::F(11)),
        111 => Some(Key::F(12)),
        105 => Some(Key::F(13)),
        107 => Some(Key::F(14)),
        113 => Some(Key::F(15)),
        106 => Some(Key::F(16)),
        64 => Some(Key::F(17)),
        79 => Some(Key::F(18)),
        80 => Some(Key::F(19)),
        90 => Some(Key::F(20)),
        _ => None,
    };
    if let Some(k) = special {
        return Some((k, mods));
    }
    let s = e.charactersByApplyingModifiers(NSEventModifierFlags::empty()).or_else(|| e.charactersIgnoringModifiers())?.to_string();
    let c = s.chars().next()?;
    let c = if c.is_ascii() && !c.is_ascii_control() { c } else { us_key(code).unwrap_or(c) };
    if c.is_control() || ('\u{F700}'..='\u{F8FF}').contains(&c) {
        return None;
    }
    Some((Key::Char(c.to_lowercase().next().unwrap_or(c)), mods))
}
/// Characters of the US layout by key code.
fn us_key(code: u16) -> Option<char> {
    const T: &[(u16, char)] = &[
        (0, 'a'),
        (1, 's'),
        (2, 'd'),
        (3, 'f'),
        (4, 'h'),
        (5, 'g'),
        (6, 'z'),
        (7, 'x'),
        (8, 'c'),
        (9, 'v'),
        (11, 'b'),
        (12, 'q'),
        (13, 'w'),
        (14, 'e'),
        (15, 'r'),
        (16, 'y'),
        (17, 't'),
        (18, '1'),
        (19, '2'),
        (20, '3'),
        (21, '4'),
        (22, '6'),
        (23, '5'),
        (24, '='),
        (25, '9'),
        (26, '7'),
        (27, '-'),
        (28, '8'),
        (29, '0'),
        (30, ']'),
        (31, 'o'),
        (32, 'u'),
        (33, '['),
        (34, 'i'),
        (35, 'p'),
        (37, 'l'),
        (38, 'j'),
        (39, '\''),
        (40, 'k'),
        (41, ';'),
        (42, '\\'),
        (43, ','),
        (44, '/'),
        (45, 'n'),
        (46, 'm'),
        (47, '.'),
        (50, '`'),
        (65, '.'),
        (67, '*'),
        (69, '+'),
        (75, '/'),
        (78, '-'),
        (81, '='),
        (82, '0'),
        (83, '1'),
        (84, '2'),
        (85, '3'),
        (86, '4'),
        (87, '5'),
        (88, '6'),
        (89, '7'),
        (91, '8'),
        (92, '9'),
    ];
    T.iter().find(|k| k.0 == code).map(|k| k.1)
}
/// Would the interface use this ⌘ combination?
pub(super) fn wants(key: Key, mods: Mods) -> bool {
    frame::with_core(|c| {
        let s = Shortcut { mods, key };
        let editing = c.ui.editing_text();
        if editing && core_input::edit_cmd(&core_input::KeyEvent { key, mods, repeat: false }).is_some() {
            return true;
        }
        c.ui.cmds.lookup(s).is_some()
    })
    .unwrap_or(false)
}
pub(super) fn key_up(e: &NSEvent) {
    if let Some((key, mods)) = key_of(e) {
        push(Event::KeyUp { key, mods });
    }
}
/// Commands of the system's (and the user's) key bindings.
pub(super) fn edit_selector(s: Sel) -> Option<EditCmd> {
    use EditCmd::*;
    use Motion as M;
    let n = s.name().to_str().ok()?;
    Some(match n {
        "moveLeft:" | "moveBackward:" => Move(M::Left, false),
        "moveRight:" | "moveForward:" => Move(M::Right, false),
        "moveUp:" => Move(M::Up, false),
        "moveDown:" => Move(M::Down, false),
        "moveLeftAndModifySelection:" | "moveBackwardAndModifySelection:" => Move(M::Left, true),
        "moveRightAndModifySelection:" | "moveForwardAndModifySelection:" => Move(M::Right, true),
        "moveUpAndModifySelection:" => Move(M::Up, true),
        "moveDownAndModifySelection:" => Move(M::Down, true),
        "moveWordLeft:" | "moveWordBackward:" => Move(M::WordLeft, false),
        "moveWordRight:" | "moveWordForward:" => Move(M::WordRight, false),
        "moveWordLeftAndModifySelection:" | "moveWordBackwardAndModifySelection:" => Move(M::WordLeft, true),
        "moveWordRightAndModifySelection:" | "moveWordForwardAndModifySelection:" => Move(M::WordRight, true),
        "moveToBeginningOfLine:" | "moveToLeftEndOfLine:" => Move(M::LineStart, false),
        "moveToEndOfLine:" | "moveToRightEndOfLine:" => Move(M::LineEnd, false),
        "moveToBeginningOfLineAndModifySelection:" | "moveToLeftEndOfLineAndModifySelection:" => Move(M::LineStart, true),
        "moveToEndOfLineAndModifySelection:" | "moveToRightEndOfLineAndModifySelection:" => Move(M::LineEnd, true),
        "moveToBeginningOfParagraph:" => Move(M::ParaStart, false),
        "moveToEndOfParagraph:" => Move(M::ParaEnd, false),
        "moveToBeginningOfParagraphAndModifySelection:" | "moveParagraphBackwardAndModifySelection:" => Move(M::ParaStart, true),
        "moveToEndOfParagraphAndModifySelection:" | "moveParagraphForwardAndModifySelection:" => Move(M::ParaEnd, true),
        "moveToBeginningOfDocument:" | "scrollToBeginningOfDocument:" => Move(M::DocStart, false),
        "moveToEndOfDocument:" | "scrollToEndOfDocument:" => Move(M::DocEnd, false),
        "moveToBeginningOfDocumentAndModifySelection:" => Move(M::DocStart, true),
        "moveToEndOfDocumentAndModifySelection:" => Move(M::DocEnd, true),
        "pageUp:" | "scrollPageUp:" => Move(M::PageUp, false),
        "pageDown:" | "scrollPageDown:" => Move(M::PageDown, false),
        "pageUpAndModifySelection:" => Move(M::PageUp, true),
        "pageDownAndModifySelection:" => Move(M::PageDown, true),
        "deleteBackward:" | "deleteBackwardByDecomposingPreviousCharacter:" => Delete(M::Left),
        "deleteForward:" => Delete(M::Right),
        "deleteWordBackward:" => Delete(M::WordLeft),
        "deleteWordForward:" => Delete(M::WordRight),
        "deleteToBeginningOfLine:" => Delete(M::LineStart),
        "deleteToEndOfLine:" => Delete(M::LineEnd),
        "deleteToBeginningOfParagraph:" => Delete(M::ParaStart),
        "deleteToEndOfParagraph:" => Delete(M::ParaEnd),
        "insertNewline:" | "insertNewlineIgnoringFieldEditor:" | "insertLineBreak:" => Newline,
        "insertTab:" | "insertTabIgnoringFieldEditor:" => Tab,
        "insertBacktab:" => BackTab,
        "cancelOperation:" => Cancel,
        "selectAll:" => SelectAll,
        "transpose:" => Transpose,
        "copy:" => Copy,
        "cut:" => Cut,
        "paste:" | "pasteAsPlainText:" => Paste,
        _ => return None,
    })
}
