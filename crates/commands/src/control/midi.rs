//! What bytes of MIDI 1.0 mean (MIDI 1.0 Detailed Specification, 4.2: channel voice messages, running status, system exclusive, real time), and what a control of
//! a device without a protocol of its own is called.

#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    Note { channel: u8, key: u8, velocity: u8 },
    Cc { channel: u8, number: u8, value: u8 },
    Pitch { channel: u8, value: u16 },
    Pressure { channel: u8, value: u8 },
    Program { channel: u8, number: u8 },
    Exclusive(Vec<u8>),
}
/// Bytes as they come, in pieces of any length.
#[derive(Default)]
pub struct Parser {
    status: u8,
    data: Vec<u8>,
    exclusive: Option<Vec<u8>>,
}
impl Parser {
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Message> {
        let mut out = vec![];
        for b in bytes {
            match *b {
                // real time may stand anywhere
                0xf8.. => {}
                0xf0 => (self.exclusive, self.status) = (Some(vec![]), 0),
                0xf7 => out.extend(self.exclusive.take().map(Message::Exclusive)),
                0xf1..=0xf6 => (self.exclusive, self.status) = (None, 0),
                s @ 0x80..=0xef => {
                    (self.exclusive, self.status) = (None, s);
                    self.data.clear()
                }
                d => match &mut self.exclusive {
                    // (nothing that a surface says is as long)
                    Some(x) if x.len() < 64 << 10 => x.push(d),
                    Some(_) => self.exclusive = None,
                    None if self.status >= 0x80 => {
                        self.data.push(d);
                        out.extend(self.whole())
                    }
                    None => {}
                },
            }
        }
        out
    }
    fn whole(&mut self) -> Option<Message> {
        let (kind, channel) = (self.status & 0xf0, self.status & 0x0f);
        let need = if matches!(kind, 0xc0 | 0xd0) { 1 } else { 2 };
        if self.data.len() < need {
            return None;
        }
        let (a, b) = (self.data[0], self.data.get(1).copied().unwrap_or(0));
        // the status goes on for the next one
        self.data.clear();
        Some(match kind {
            0x80 => Message::Note { channel, key: a, velocity: 0 },
            0x90 => Message::Note { channel, key: a, velocity: b },
            0xb0 => Message::Cc { channel, number: a, value: b },
            0xc0 => Message::Program { channel, number: a },
            0xd0 => Message::Pressure { channel, value: a },
            0xe0 => Message::Pitch { channel, value: (b as u16) << 7 | a as u16 },
            // pressure of one key is none of a control
            _ => return None,
        })
    }
}
/// What somebody did with a control.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum In {
    /// Where it stands, 0..1.
    At(f64),
    /// By how many steps it was turned.
    By(f64),
    Pressed(bool),
}
/// The name of a control of a device that speaks plain MIDI, what it says, and the number as it came.
pub fn plain(m: &Message) -> Option<(String, In, u32)> {
    Some(match m {
        Message::Cc { channel, number, value } => (format!("cc/{}/{number}", channel + 1), In::At(*value as f64 / 127.0), *value as u32),
        Message::Note { channel, key, velocity } => (format!("note/{}/{key}", channel + 1), In::Pressed(*velocity > 0), *velocity as u32),
        Message::Pitch { channel, value } => (format!("pitch/{}", channel + 1), In::At(*value as f64 / 16383.0), *value as u32),
        Message::Pressure { channel, value } => (format!("pressure/{}", channel + 1), In::At(*value as f64 / 127.0), *value as u32),
        Message::Program { channel, number } => (format!("program/{}/{number}", channel + 1), In::Pressed(true), *number as u32),
        Message::Exclusive(_) => return None,
    })
}
/// What is sent back to such a control: where it stands now.
pub fn plain_out(control: &str, at: f64) -> Option<Vec<u8>> {
    let mut p = control.split('/');
    let (kind, channel) = (p.next()?, p.next()?.parse::<u8>().ok().filter(|c| (1..=16).contains(c))? - 1);
    let number = p.next().and_then(|n| n.parse::<u8>().ok()).filter(|n| *n < 128);
    let v = (at.clamp(0.0, 1.0) * 127.0).round() as u8;
    Some(match kind {
        "cc" => vec![0xb0 | channel, number?, v],
        "note" => vec![0x90 | channel, number?, v],
        "pitch" => {
            let v = (at.clamp(0.0, 1.0) * 16383.0).round() as u16;
            vec![0xe0 | channel, (v & 127) as u8, (v >> 7) as u8]
        }
        _ => return None,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bytes_in_pieces_are_read() {
        let mut p = Parser::default();
        let whole = [0xb0, 16, 65, 17, 1, 0xf8, 0x90, 60, 127, 60, 0, 0xf0, 0, 0, 0x66, 0xfe, 0x14, 0xf7, 0xe2, 0x7f, 0x7f, 0xd0, 0x21, 0xc5, 9, 0x85, 1, 2];
        let want = p.feed(&whole);
        let mut q = Parser::default();
        let pieces: Vec<Message> = whole.iter().flat_map(|b| q.feed(&[*b])).collect();
        assert_eq!(want, pieces);
        use Message::*;
        assert_eq!(
            want,
            [
                Cc { channel: 0, number: 16, value: 65 },
                Cc { channel: 0, number: 17, value: 1 },
                Note { channel: 0, key: 60, velocity: 127 },
                Note { channel: 0, key: 60, velocity: 0 },
                Exclusive(vec![0, 0, 0x66, 0x14]),
                Pitch { channel: 2, value: 16383 },
                Pressure { channel: 0, value: 0x21 },
                Program { channel: 5, number: 9 },
                Note { channel: 5, key: 1, velocity: 0 },
            ]
        );
        // data without a status says nothing, and what is cut off by a new status is forgotten
        assert!(Parser::default().feed(&[1, 2, 3]).is_empty());
        assert_eq!(Parser::default().feed(&[0xb0, 7, 0xb1, 7, 9]), [Cc { channel: 1, number: 7, value: 9 }]);
        assert!(Parser::default().feed(&[0xf0, 1, 2, 0xb0, 1, 2]).len() == 1);
    }
    #[test]
    fn what_is_sent_back_is_what_comes() {
        for (m, at) in [(vec![0xb3, 7, 127], 1.0), (vec![0x90, 60, 127], 1.0), (vec![0xe0, 0, 0x40], 0.5000305)] {
            let (name, _, _) = plain(&Parser::default().feed(&m)[0]).unwrap();
            assert_eq!(plain_out(&name, at).unwrap(), m, "{name}");
        }
        assert_eq!(plain_out("cc/17/1", 1.0), None);
        assert_eq!(plain_out("x", 1.0), None);
    }
}
