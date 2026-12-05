//! HUI: what its controls send, and what it shows. Zones and ports, the ping, the displays, the sign of wheels as orchetect/swift-midi-controlsurfaces has them
//! (HUIConstants.swift, HUISwitch/*.swift, HUI Encode Utilities.swift; MIT, Copyright (c) 2026 Steffan Andrews). Notice: tools/third_party.py.
use super::midi::{In, Message};

/// (zone, port, name) beside the strips.
const SWITCHES: &[(u8, u8, &str)] = &[
    (0x0a, 0, "channel/left"),
    (0x0a, 1, "bank/left"),
    (0x0a, 2, "channel/right"),
    (0x0a, 3, "bank/right"),
    (0x0d, 0, "down"),
    (0x0d, 1, "left"),
    (0x0d, 2, "zoom"),
    (0x0d, 3, "right"),
    (0x0d, 4, "up"),
    (0x0d, 5, "scrub"),
    (0x0d, 6, "shuttle"),
    (0x0e, 1, "rewind"),
    (0x0e, 2, "forward"),
    (0x0e, 3, "stop"),
    (0x0e, 4, "play"),
    (0x0e, 5, "record"),
    (0x0f, 0, "to_start"),
    (0x0f, 1, "to_end"),
    (0x0f, 3, "cycle"),
    (0x18, 0, "auto/trim"),
    (0x18, 1, "auto/latch"),
    (0x18, 2, "auto/read"),
    (0x18, 4, "auto/write"),
    (0x18, 5, "auto/touch"),
    (0x1b, 0, "f/1"),
    (0x1b, 1, "f/2"),
    (0x1b, 2, "f/3"),
    (0x1b, 3, "f/4"),
    (0x1b, 4, "f/5"),
    (0x1b, 5, "f/6"),
    (0x1b, 6, "f/7"),
    (0x1b, 7, "f/8"),
];
/// Ports of a strip.
const STRIP: [&str; 8] = ["touch", "select", "mute", "solo", "auto", "knob_press", "insert", "rec"];
/// Somebody answers the ping.
pub const PING: [u8; 3] = [0x90, 0, 0];
#[derive(Default)]
pub struct Reader {
    zone: Option<u8>,
    high: [u8; 8],
}
/// Steps of a wheel: here the bit of 64 is forwards.
pub fn ticks(v: u8) -> f64 {
    let n = (v & 0x3f) as f64;
    if v & 0x40 != 0 { n } else { -n }
}
impl Reader {
    pub fn read(&mut self, m: &Message) -> Option<(String, In)> {
        let Message::Cc { channel: 0, number, value } = m else { return None };
        match number {
            0..=7 => {
                self.high[*number as usize] = *value;
                None
            }
            0x20..=0x27 => {
                let s = number - 0x20;
                let v = (self.high[s as usize] as u16) << 7 | *value as u16;
                Some((format!("fader/{}", s + 1), In::At(v as f64 / 16383.0)))
            }
            0x40..=0x47 => Some((format!("knob/{}", number - 0x3f), In::By(ticks(*value)))),
            0x0d => Some(("wheel".into(), In::By(ticks(*value)))),
            0x0f => {
                self.zone = Some(*value);
                None
            }
            0x2f => {
                let zone = self.zone?;
                let (port, on) = (value & 0x0f, value & 0x40 != 0);
                let name = match zone {
                    0..=7 => format!("{}/{}", STRIP.get(port as usize)?, zone + 1),
                    z => SWITCHES.iter().find(|s| (s.0, s.1) == (z, port))?.2.to_string(),
                };
                Some((name, In::Pressed(on)))
            }
            _ => None,
        }
    }
}
pub fn fader(strip: u8, at: f64) -> Vec<u8> {
    let v = (at.clamp(0.0, 1.0) * 16383.0).round() as u16;
    vec![0xb0, strip, (v >> 7) as u8, 0xb0, 0x20 + strip, (v & 127) as u8]
}
fn lamp_at(zone: u8, port: u8, on: bool) -> Vec<u8> {
    vec![0xb0, 0x0c, zone, 0xb0, 0x2c, port | if on { 0x40 } else { 0 }]
}
/// The lamp of a button of a strip.
pub fn strip_lamp(name: &str, strip: u8, on: bool) -> Option<Vec<u8>> {
    STRIP.iter().position(|s| *s == name).map(|p| lamp_at(strip, p as u8, on))
}
pub fn lamp(name: &str, on: bool) -> Option<Vec<u8>> {
    SWITCHES.iter().find(|s| s.2 == name).map(|s| lamp_at(s.0, s.1, on))
}
/// Lamps of a ring: 1 to 11 for one lamp, with 0x40 the one below.
pub fn ring(strip: u8, at: Option<f64>) -> Vec<u8> {
    let v = at.map_or(0, |x| {
        let n = (x.clamp(0.0, 1.0) * 10.0).round() as u8 + 1;
        n | if (x - 0.5).abs() < 1e-3 { 0x40 } else { 0 }
    });
    vec![0xb0, 0x10 + strip, v]
}
const HEADER: [u8; 6] = [0xf0, 0x00, 0x00, 0x66, 0x05, 0x00];
/// Four letters over a strip.
pub fn name(strip: u8, s: &str) -> Vec<u8> {
    [&HEADER[..], &[0x10, strip], super::mcu::cell(s, 4).as_bytes(), &[0xf7]].concat()
}
/// The time display: digits from the right, 0x10 more with a point behind.
pub fn time(text: &str) -> Vec<u8> {
    let (mut out, mut point) = (vec![], false);
    for c in text.chars().rev() {
        match c {
            ':' | ';' | '.' => point = true,
            c => {
                if let Some(d) = c.to_digit(10).filter(|_| out.len() < 8) {
                    out.push(d as u8 | if std::mem::take(&mut point) { 0x10 } else { 0 })
                }
            }
        }
    }
    [&HEADER[..], &[0x11], &out, &[0xf7]].concat()
}
#[cfg(test)]
mod tests {
    use super::super::midi::Parser;
    use super::*;
    #[test]
    fn controls_by_their_names() {
        let mut p = Parser::default();
        let mut r = Reader::default();
        let mut all = |b: &[u8]| -> Vec<(String, In)> { p.feed(b).iter().filter_map(|m| r.read(m)).collect() };
        assert_eq!(all(&[0xb0, 2, 0x7f, 0x22, 0x7f]), [("fader/3".into(), In::At(1.0))]);
        assert_eq!(all(&[0xb0, 0x0f, 2, 0x2f, 0x42]), [("mute/3".into(), In::Pressed(true))]);
        assert_eq!(all(&[0x2f, 0x02]), [("mute/3".into(), In::Pressed(false))]);
        assert_eq!(all(&[0xb0, 0x0f, 0x0e, 0x2f, 0x44]), [("play".into(), In::Pressed(true))]);
        assert_eq!(all(&[0xb0, 0x0f, 0, 0x2f, 0x40]), [("touch/1".into(), In::Pressed(true))]);
        assert_eq!(all(&[0xb0, 0x41, 0x43, 0x41, 0x03, 0x0d, 0x41]), [("knob/2".into(), In::By(3.0)), ("knob/2".into(), In::By(-3.0)), ("wheel".into(), In::By(1.0))]);
        assert!(all(&[0xb0, 0x0f, 0x55, 0x2f, 0x40]).is_empty());
        // what is shown is read by the same table
        let mut q = Parser::default();
        let shown: Vec<Message> = q.feed(&lamp("stop", true).unwrap());
        assert_eq!(shown, [Message::Cc { channel: 0, number: 0x0c, value: 0x0e }, Message::Cc { channel: 0, number: 0x2c, value: 0x43 }]);
        assert_eq!(time("01:00:05:12"), [0xf0, 0, 0, 0x66, 5, 0, 0x11, 2, 1, 0x15, 0, 0x10, 0, 0x11, 0, 0xf7]);
        assert_eq!(name(1, "Dialogue"), [0xf0, 0, 0, 0x66, 5, 0, 0x10, 1, b'D', b'i', b'a', b'l', 0xf7]);
    }
}
