//! What the mixer and the helper process say to each other, over a socket pair that is the helper's standard input. Little endian;
//! every message is a kind, a length and that many bytes.
use pn_base::{Result, bail, ensure};
use std::io::{Read, Write};

/// Frames per exchange.
pub const HOP: usize = 512;
/// Parameter changes per exchange.
pub const EVENTS: usize = 256;
const LONGEST: usize = 64 << 20;

pub const OPEN: u32 = 1;
pub const PROCESS: u32 = 2;
pub const RESET: u32 = 3;
pub const STATE: u32 = 4;
pub const PRESET: u32 = 5;
pub const INFO: u32 = 6;
/// On the second channel: the application asks for the window, the helper says what happens in it (`control::Say`).
pub const SHOW: u32 = 20;
pub const HIDE: u32 = 21;
/// The project has another value of a parameter (id, value).
pub const SET: u32 = 22;
pub const SHOWN: u32 = 120;
pub const BEGIN: u32 = 121;
pub const VALUE: u32 = 122;
pub const END: u32 = 123;
pub const CLOSED: u32 = 124;
/// Tells a helper that its standard output is the second channel.
pub const CONTROL: &str = "POUNCE_AU_CONTROL";

pub const OK: u32 = 100;
pub const FAILED: u32 = 101;

/// A parameter has a new value from this frame of the block on.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Event {
    pub frame: u32,
    pub id: u32,
    pub value: f32,
}
pub fn send(w: &mut impl Write, kind: u32, body: &[&[u8]]) -> std::io::Result<()> {
    let n: usize = body.iter().map(|b| b.len()).sum();
    let mut head = [0u8; 8];
    head[..4].copy_from_slice(&kind.to_le_bytes());
    head[4..].copy_from_slice(&(n as u32).to_le_bytes());
    w.write_all(&head)?;
    for b in body {
        w.write_all(b)?;
    }
    Ok(())
}
/// Reads a message into `buf` (kept between calls) and returns its kind.
pub fn receive(r: &mut impl Read, buf: &mut Vec<u8>) -> Result<u32> {
    let mut head = [0u8; 8];
    r.read_exact(&mut head)?;
    let (kind, n) = (u32::from_le_bytes([head[0], head[1], head[2], head[3]]), u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize);
    ensure!(n <= LONGEST, "a message of {n} bytes");
    buf.clear();
    buf.resize(n, 0);
    r.read_exact(buf)?;
    Ok(kind)
}
/// Body of a PROCESS message: number of events, events, left, right.
pub fn pack(out: &mut Vec<u8>, l: &[f32], r: &[f32], events: &[Event]) {
    out.clear();
    out.extend((events.len() as u32).to_le_bytes());
    for e in events {
        out.extend(e.frame.to_le_bytes());
        out.extend(e.id.to_le_bytes());
        out.extend(e.value.to_le_bytes());
    }
    for v in l.iter().chain(r) {
        out.extend(v.to_le_bytes());
    }
}
pub fn unpack(b: &[u8], events: &mut Vec<Event>, l: &mut Vec<f32>, r: &mut Vec<f32>) -> Result<()> {
    let word = |i: usize| b.get(i * 4..i * 4 + 4).map(|x| [x[0], x[1], x[2], x[3]]);
    let Some(n) = word(0).map(|x| u32::from_le_bytes(x) as usize) else { bail!("short message") };
    ensure!(n <= EVENTS && b.len() % 4 == 0 && b.len() / 4 > n * 3, "bad message");
    let words = b.len() / 4;
    let frames = (words - 1 - n * 3) / 2;
    ensure!(words == 1 + n * 3 + frames * 2, "bad message");
    events.clear();
    for k in 0..n {
        let at = |j: usize| word(1 + k * 3 + j).unwrap_or_default();
        events.push(Event { frame: u32::from_le_bytes(at(0)), id: u32::from_le_bytes(at(1)), value: f32::from_le_bytes(at(2)) });
    }
    let first = 1 + n * 3;
    let f = |i: usize| word(i).map_or(0.0, f32::from_le_bytes);
    l.clear();
    l.extend((0..frames).map(|i| f(first + i)));
    r.clear();
    r.extend((0..frames).map(|i| f(first + frames + i)));
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocks_travel_and_damage_is_refused() {
        let (l, r): (Vec<f32>, Vec<f32>) = ((0..HOP).map(|i| i as f32).collect(), (0..HOP).map(|i| -(i as f32)).collect());
        let ev = [Event { frame: 64, id: 7, value: 0.5 }, Event { frame: 128, id: 9, value: -3.0 }];
        let mut b = vec![];
        pack(&mut b, &l, &r, &ev);
        let mut wire = vec![];
        send(&mut wire, PROCESS, &[&b]).unwrap();
        let mut buf = vec![];
        assert_eq!(receive(&mut &wire[..], &mut buf).unwrap(), PROCESS);
        let (mut e, mut x, mut y) = (vec![], vec![], vec![]);
        unpack(&buf, &mut e, &mut x, &mut y).unwrap();
        assert!(e == ev && x == l && y == r);
        assert!(unpack(&buf[..buf.len() - 4], &mut e, &mut x, &mut y).is_err() && unpack(&[], &mut e, &mut x, &mut y).is_err());
        assert!(unpack(&u32::MAX.to_le_bytes(), &mut e, &mut x, &mut y).is_err());
        assert!(receive(&mut &[2u8, 0, 0, 0, 255, 255, 255, 255][..], &mut buf).is_err() && receive(&mut &wire[..20], &mut buf).is_err());
    }
}
