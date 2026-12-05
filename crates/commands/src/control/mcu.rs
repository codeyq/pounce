//! Mackie Control: what its controls send, and what it shows. Names and numbers of the buttons, the lamps, the displays and the rings as chabad360/gomcu has them
//! (switches.go, gomcu.go, vpotled.go, signal.go; MIT, Copyright (c) 2022 Mendel Greenberg); knobs and the wheel (a direction and a number of ticks) and the channel of the
//! time display as Do-sth-sharp/libMackieControl has them (MackieControl.h, MackieControl.cpp; MIT, Copyright (c) 2023). Notices: tools/third_party.py.
use super::midi::{In, Message};

/// Buttons of the device beside the strips, by their number.
const BUTTONS: &[(u8, &str)] = &[
    (0x28, "assign/track"),
    (0x29, "assign/send"),
    (0x2a, "assign/pan"),
    (0x2b, "assign/plugin"),
    (0x2c, "assign/eq"),
    (0x2d, "assign/instrument"),
    (0x2e, "bank/left"),
    (0x2f, "bank/right"),
    (0x30, "channel/left"),
    (0x31, "channel/right"),
    (0x32, "flip"),
    (0x33, "global"),
    (0x34, "name"),
    (0x35, "timecode"),
    (0x36, "f/1"),
    (0x37, "f/2"),
    (0x38, "f/3"),
    (0x39, "f/4"),
    (0x3a, "f/5"),
    (0x3b, "f/6"),
    (0x3c, "f/7"),
    (0x3d, "f/8"),
    (0x3e, "view/midi"),
    (0x3f, "view/inputs"),
    (0x40, "view/audio"),
    (0x41, "view/instruments"),
    (0x42, "view/aux"),
    (0x43, "view/buses"),
    (0x44, "view/outputs"),
    (0x45, "view/user"),
    (0x46, "shift"),
    (0x47, "option"),
    (0x48, "control"),
    (0x49, "command"),
    (0x4a, "auto/read"),
    (0x4b, "auto/write"),
    (0x4c, "auto/trim"),
    (0x4d, "auto/touch"),
    (0x4e, "auto/latch"),
    (0x4f, "group"),
    (0x50, "save"),
    (0x51, "undo"),
    (0x52, "cancel"),
    (0x53, "enter"),
    (0x54, "marker"),
    (0x55, "nudge"),
    (0x56, "cycle"),
    (0x57, "drop"),
    (0x58, "replace"),
    (0x59, "click"),
    (0x5a, "solo"),
    (0x5b, "rewind"),
    (0x5c, "forward"),
    (0x5d, "stop"),
    (0x5e, "play"),
    (0x5f, "record"),
    (0x60, "up"),
    (0x61, "down"),
    (0x62, "left"),
    (0x63, "right"),
    (0x64, "zoom"),
    (0x65, "scrub"),
    (0x66, "user/a"),
    (0x67, "user/b"),
];
/// Rows of buttons and knobs of the strips.
const ROWS: [&str; 5] = ["rec", "solo", "mute", "select", "knob_press"];
pub fn button(name: &str) -> Option<u8> {
    BUTTONS.iter().find(|b| b.1 == name).map(|b| b.0)
}
/// Steps of a wheel: the bit of 64 is its direction.
pub fn ticks(v: u8) -> f64 {
    let n = (v & 0x3f) as f64;
    if v & 0x40 != 0 { -n } else { n }
}
/// The control of a message, and what was done with it.
pub fn read(m: &Message) -> Option<(String, In)> {
    Some(match m {
        Message::Pitch { channel: 8, value } => ("fader/master".into(), In::At(*value as f64 / 16383.0)),
        Message::Pitch { channel: c @ 0..=7, value } => (format!("fader/{}", c + 1), In::At(*value as f64 / 16383.0)),
        Message::Cc { channel: 0, number: n @ 0x10..=0x17, value } => (format!("knob/{}", n - 0x0f), In::By(ticks(*value))),
        Message::Cc { channel: 0, number: 0x3c, value } => ("wheel".into(), In::By(ticks(*value))),
        Message::Note { channel: 0, key, velocity } => {
            let name = match key {
                0..=0x27 => format!("{}/{}", ROWS[(key / 8) as usize], key % 8 + 1),
                0x70 => "touch/master".into(),
                0x68..=0x6f => format!("touch/{}", key - 0x67),
                k => BUTTONS.iter().find(|b| b.0 == *k)?.1.to_string(),
            };
            (name, In::Pressed(*velocity > 0))
        }
        _ => return None,
    })
}
/// The header of what is said to the device (Mackie, Mackie Control).
const HEADER: [u8; 5] = [0xf0, 0x00, 0x00, 0x66, 0x14];
pub fn exclusive(command: u8, body: &[u8]) -> Vec<u8> {
    [&HEADER[..], &[command], body, &[0xf7]].concat()
}
pub fn fader(strip: u8, at: f64) -> Vec<u8> {
    let v = (at.clamp(0.0, 1.0) * 16383.0).round() as u16;
    vec![0xe0 | strip, (v & 127) as u8, (v >> 7) as u8]
}
pub fn lamp(number: u8, on: bool) -> Vec<u8> {
    vec![0x90, number, if on { 0x7f } else { 0 }]
}
pub fn strip_lamp(row: usize, strip: u8, on: bool) -> Vec<u8> {
    lamp((row * 8) as u8 + strip, on)
}
/// The ring around a knob: one lamp of eleven, the one in the middle below when it stands there.
pub fn ring(strip: u8, at: Option<f64>) -> Vec<u8> {
    let v = at.map_or(0, |x| {
        let n = (x.clamp(0.0, 1.0) * 10.0).round() as u8 + 1;
        n | if (x - 0.5).abs() < 1e-3 { 0x40 } else { 0 }
    });
    vec![0xb0, 0x30 + strip, v]
}
/// Text of the display from a place on: two lines of 56.
pub fn text(at: usize, s: &str) -> Vec<u8> {
    let mut b = vec![at as u8];
    b.extend(s.chars().map(|c| if c.is_ascii() && !c.is_ascii_control() { c as u8 } else { b'?' }));
    exclusive(0x12, &b)
}
/// A text in as many places, what is left is empty.
pub fn cell(s: &str, n: usize) -> String {
    let plain: String = s.chars().map(|c| if c.is_ascii() && !c.is_ascii_control() { c } else { '?' }).take(n).collect();
    format!("{plain:<n$}")
}
/// Ten places of the time display, from the right; a point stands behind a digit.
pub fn time(text: &str) -> Vec<Vec<u8>> {
    let mut digits: Vec<u8> = vec![];
    for c in text.chars().rev() {
        match c {
            ':' | ';' | '.' => {
                // (it belongs to the digit on its left, which comes next)
                digits.push(0xff)
            }
            c if c.is_ascii_digit() => digits.push(c as u8),
            _ => digits.push(b' '),
        }
    }
    let mut out = vec![];
    let mut point = false;
    let mut places = [b' '; 10];
    let mut i = 0;
    for d in digits {
        if d == 0xff {
            point = true;
            continue;
        }
        if i < 10 {
            places[i] = d | if std::mem::take(&mut point) { 0x40 } else { 0 };
            i += 1
        }
    }
    for (i, p) in places.iter().enumerate() {
        out.push(vec![0xb0, 0x40 + i as u8, *p])
    }
    out
}
/// The meter of a strip: steps of `signal.go` (-60, -50, -40, -30, -20, -14, -10, -8, -6, -4, -2, 0 dB).
pub fn meter(strip: u8, db: f64) -> Vec<u8> {
    const STEPS: [f64; 12] = [-60.0, -50.0, -40.0, -30.0, -20.0, -14.0, -10.0, -8.0, -6.0, -4.0, -2.0, 0.0];
    let n = STEPS.iter().filter(|x| db > **x).count() as u8;
    vec![0xd0, strip << 4 | n]
}
#[cfg(test)]
mod tests {
    use super::super::midi::Parser;
    use super::*;
    fn one(b: &[u8]) -> Option<(String, In)> {
        read(&Parser::default().feed(b)[0])
    }
    #[test]
    fn controls_by_their_names() {
        assert_eq!(one(&[0xe2, 0x7f, 0x7f]), Some(("fader/3".into(), In::At(1.0))));
        assert_eq!(one(&[0xe8, 0, 0]), Some(("fader/master".into(), In::At(0.0))));
        assert_eq!(one(&[0xb0, 0x10, 3]), Some(("knob/1".into(), In::By(3.0))));
        assert_eq!(one(&[0xb0, 0x17, 0x42]), Some(("knob/8".into(), In::By(-2.0))));
        assert_eq!(one(&[0xb0, 0x3c, 0x41]), Some(("wheel".into(), In::By(-1.0))));
        for (n, name) in [(0x00, "rec/1"), (0x0f, "solo/8"), (0x12, "mute/3"), (0x18, "select/1"), (0x27, "knob_press/8"), (0x2f, "bank/right"), (0x5e, "play"), (0x68, "touch/1"), (0x70, "touch/master")] {
            assert_eq!(one(&[0x90, n, 0x7f]), Some((name.into(), In::Pressed(true))), "{n:x}");
            assert_eq!(one(&[0x90, n, 0]), Some((name.into(), In::Pressed(false))));
        }
        assert_eq!(one(&[0x90, 0x7e, 0x7f]), None);
        // no name and no number twice
        let mut seen = std::collections::HashSet::new();
        assert!(BUTTONS.iter().all(|b| seen.insert(b.1.to_string()) && seen.insert(b.0.to_string())));
    }
    #[test]
    fn what_the_device_shows() {
        assert_eq!(fader(2, 0.75), [0xe2, 0x7f & 12287u16 as u8, (12287u16 >> 7) as u8]);
        assert_eq!(text(56, "Vo\u{0301}x"), [0xf0, 0, 0, 0x66, 0x14, 0x12, 56, b'V', b'o', b'?', b'x', 0xf7]);
        assert_eq!(cell("Music bed", 6), "Music ");
        assert_eq!(cell("A", 3), "A  ");
        assert_eq!(ring(0, Some(0.5)), [0xb0, 0x30, 0x46]);
        assert_eq!(ring(7, Some(1.0)), [0xb0, 0x37, 11]);
        assert_eq!(ring(7, None), [0xb0, 0x37, 0]);
        let t = time("01:02:03:04");
        assert_eq!(t.len(), 10);
        assert_eq!(t[0], [0xb0, 0x40, b'4']);
        assert_eq!(t[2], [0xb0, 0x42, b'3' | 0x40], "the point stands behind the seconds");
        assert_eq!(t[8], [0xb0, 0x48, b' ']);
        assert_eq!((meter(1, -3.0), meter(0, -90.0), meter(7, 1.0)), (vec![0xd0, 0x1a], vec![0xd0, 0], vec![0xd0, 0x7c]));
    }
}
