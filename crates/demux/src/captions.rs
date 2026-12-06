//! Closed captions of a file: in its pictures (ATSC A/53, in H.264, HEVC and MPEG-2), in ancillary data (SMPTE ST 436 in MXF: caption distribution packets of
//! ST 334-2, and line 21 itself, ST 334-1) and in caption tracks of QuickTime. What CEA-608 and CEA-708 (`pn_cea`) show, and when.
use crate::bytes::*;
use crate::texts::Cue;
use crate::*;
use pn_cea::carry::{self, Coding};
use pn_cea::stream::{Receivers, START, Triplet, triplet};
use pn_cea::digital;

/// Packets of one frame that are looked at, and bytes of one of them.
const MOST_PACKETS: u16 = 256;
const MOST_BYTES: usize = 1 << 16;
/// Frames in which a stream of captions has to show itself: so many at the beginning, then pieces all along.
const LOOK: usize = 3000;
const PIECE: usize = 60;
/// What is read of a picture: its captions stand in front of what is seen.
const HEAD: usize = 4096;

/// A frame of 29.97: a field of line 21 has a pair in each.
const PAIR: Time = Time(Time::SECOND.0 / 30_000 * 1001);

/// Where the captions of a track are.
#[derive(Copy, Clone, PartialEq)]
enum Place {
    Ancillary,
    /// What codes the pictures, and the bytes of the lengths of their units (0: start codes).
    Pictures(Coding, usize),
    Track,
}
fn place(t: &Track) -> Option<Place> {
    let len = |atom: &str, at: usize| match t.framing {
        Framing::LengthPrefixed => t.atom(atom).and_then(|a| a.get(at)).map_or(4, |b| (b & 3) as usize + 1),
        _ => 0,
    };
    Some(match t.codec.as_str() {
        "anc" => Place::Ancillary,
        _ if &t.fourcc == b"c608" => Place::Track,
        _ if t.kind != Kind::Video => return None,
        "h264" => Place::Pictures(Coding::H264, len("avcC", 4)),
        "hevc" => Place::Pictures(Coding::Hevc, len("hvcC", 21)),
        "mpeg2" => Place::Pictures(Coding::Mpeg2, 0),
        _ => return None,
    })
}
/// The ancillary packets of one frame: (DID, SDID, data).
fn packets(d: &[u8], mut f: impl FnMut(u8, u8, &[u8])) {
    let mut c = Cur::new(d);
    for _ in 0..c.u16().min(MOST_PACKETS) {
        c.skip(3);
        let coding = c.u8();
        let count = c.u16() as usize;
        let (n, size) = (c.u32() as usize, c.u32() as usize);
        let v = c.take(n.saturating_mul(size).min(MOST_BYTES));
        if !c.ok {
            return;
        }
        let eight: Vec<u8> = if (7..=9).contains(&coding) {
            // three samples of ten bits in four bytes
            v.as_chunks::<4>().0.iter().flat_map(|w| { let x = u32::from_be_bytes(*w); [x >> 24, x >> 14, x >> 4] }).map(|x| x as u8).take(count).collect()
        } else {
            v.to_vec()
        };
        if let [did, sdid, dc, rest @ ..] = eight.as_slice() {
            f(*did, *sdid, &rest[..(*dc as usize).min(rest.len())]);
        }
    }
}
/// What a sample says in captions.
fn said(c: &Container, t: &Track, p: Place, x: &Sample) -> Vec<Triplet> {
    match p {
        Place::Ancillary => {
            let mut out = vec![];
            packets(&c.reader.read_some(x.offset, (x.size as usize).min(MOST_BYTES)), |did, sdid, v| match (did, sdid) {
                (0x61, 1) => out.extend(carry::of_cdp(v)),
                (0x61, 2) if v.len() >= 3 => out.push(triplet((v[0] & 0x80 == 0) as u8, true, [v[1], v[2]])),
                _ => {}
            });
            out
        }
        Place::Pictures(coding, len) => {
            let n = (x.size as usize).min(HEAD);
            let d = match t.ts {
                Some(l) if l.packet > 0 => mpegts::read(&c.reader, l, x.offset, n).unwrap_or_default(),
                Some(_) => return vec![],
                None => c.reader.read_some(x.offset, n),
            };
            carry::of_picture(coding, &d, len)
        }
        Place::Track => {
            // boxes of pairs: those of the first field, those of the second
            let d = c.reader.read_some(x.offset, (x.size as usize).min(MOST_BYTES));
            let (mut at, mut out) = (0, vec![]);
            while let Some(h) = d.get(at..at + 8) {
                let n = be32(&d, at) as usize;
                let body = d.get(at + 8..at.saturating_add(n).min(d.len())).unwrap_or(&[]);
                let field = match &h[4..] {
                    b"cdat" => 0,
                    b"cdt2" => 1,
                    _ => 2,
                };
                if field < 2 {
                    out.extend(body.as_chunks::<2>().0.iter().map(|p| triplet(field, true, *p)));
                }
                if n < 8 {
                    break;
                }
                at += n;
            }
            out
        }
    }
}
/// What stands on the screen, as cues: text that is added to a line goes on in the same one; what is shown at once (another turn) is another one.
#[derive(Default)]
struct Screen { since: Time, text: String, turn: u32, out: Vec<Cue> }
impl Screen {
    fn show(&mut self, at: Time, turn: u32, text: String) {
        let new = std::mem::replace(&mut self.turn, turn) != turn;
        if text == self.text && !new {
            return;
        }
        if new || self.text.is_empty() || !text.starts_with(&self.text) {
            self.close(at);
            self.since = at;
        }
        self.text = text;
    }
    fn close(&mut self, at: Time) {
        let text = std::mem::take(&mut self.text);
        if !text.trim().is_empty() && at > self.since && self.out.len() < 200_000 {
            self.out.push(Cue { at: self.since, end: at, text: text.trim().into() });
        }
    }
}
/// The kinds of captions: of line 21 the first channel of each field, of CEA-708 the first two services.
pub const KINDS: [&str; 4] = ["cea-608", "cea-608 cc3", "cea-708", "cea-708 service 2"];
/// The kinds of captions that a track holds.
pub fn kinds(c: &Container, t: &Track) -> Vec<&'static str> {
    let Some(p) = place(t) else { return vec![] };
    let n = t.samples.len();
    // a movie with captions has them in every picture: without any in the first ones, and here and there, there are none
    let some = |i: &usize| !said(c, t, p, &t.samples[*i]).is_empty();
    if matches!(p, Place::Pictures(..)) && !(0..n.min(4)).chain((1..4).map(|k| k * n / 4)).any(|i| i < n && some(&i)) {
        return vec![];
    }
    let (mut v, mut r) = ([false; 4], Receivers::default());
    let step = (n.saturating_sub(LOOK) / LOOK).max(1) * PIECE;
    for x in t.samples.iter().enumerate().filter(|(i, _)| *i < LOOK || i % step < PIECE).map(|x| x.1) {
        for [k, a, b] in said(c, t, p, x).into_iter().filter(|t| t[0] & 4 != 0) {
            match k & 3 {
                // filling is no caption; what the second field says beside captions (its programmes) is none either
                k @ 0..=1 if (a & 0x7f, b & 0x7f) != (0, 0) => v[k as usize] |= k == 0 || (0x10..0x20).contains(&(a & 0x7f)),
                k @ 2..=3 => {
                    if let Some(p) = r.digital[0].feed(k, a, b) {
                        let s = digital::Receiver::services(&p);
                        (v[2], v[3]) = (v[2] || s & 2 != 0, v[3] || s & 4 != 0);
                    }
                }
                _ => {}
            }
        }
        if v == [true; 4] {
            break;
        }
    }
    KINDS.into_iter().zip(v).filter(|x| x.1).map(|x| x.0).collect()
}
pub fn cues(c: &Container, t: &Track, kind: &str) -> Vec<Cue> {
    let (Some(p), Some(kind)) = (place(t), KINDS.iter().position(|k| *k == kind)) else { return vec![] };
    let sc = index::Scale::new(t.timescale);
    let (mut s, mut r) = (Screen::default(), Receivers::default());
    let mut end = Time::ZERO;
    // in the order in which they are seen
    let mut order: Vec<u32> = (0..t.samples.len() as u32).collect();
    order.sort_by_key(|i| t.samples[*i as usize].pts);
    for x in order.into_iter().map(|i| &t.samples[i as usize]) {
        let at = t.start + sc.time(x.pts);
        end = at + sc.time(x.dur as i64);
        let v = said(c, t, p, x);
        // pairs of a sample of a track follow each other as those of a field do, 29.97 a second, however long it lasts (and where it is shorter: as long as it lasts)
        let each = |field: u8| PAIR.min(sc.time(x.dur as i64) / v.iter().filter(|t| t[0] & 3 == field).count().max(1) as i64);
        let each = [each(0), each(1)];
        let mut before = [0i64; 2];
        for [k, a, b] in v.into_iter().filter(|t| t[0] & 4 != 0) {
            let at = match p {
                Place::Track => {
                    let f = (k & 1) as usize;
                    before[f] += 1;
                    at + each[f] * (before[f] - 1)
                }
                _ => at,
            };
            match (kind, k & 3) {
                (f @ 0..=1, k) if k as usize == f => {
                    r.line21[f].feed(a, b);
                    s.show(at, r.line21[f].turns, r.line21[f].words());
                }
                (2..=3, k) if k + 1 >= START => {
                    if r.digital[kind - 2].feed(k, a, b).is_some() {
                        s.show(at, r.digital[kind - 2].turns, r.digital[kind - 2].words());
                    }
                }
                _ => {}
            }
        }
    }
    s.close(end);
    s.out
}
#[cfg(test)]
mod tests {
    use super::*;
    use pn_cea::line21::{Receiver, text};
    fn line21(pairs: &[(u8, u8)]) -> Receiver {
        let mut l = Receiver::new(false);
        pairs.iter().for_each(|p| l.feed(p.0, p.1));
        l
    }
    fn words(s: &str) -> Vec<(u8, u8)> {
        let b = s.as_bytes();
        b.chunks(2).map(|c| (c[0], *c.get(1).unwrap_or(&0x80))).collect()
    }
    #[test]
    fn line_21() {
        // pop-on: nothing before it is shown; commands come twice
        let mut v = vec![(0x94, 0x20), (0x94, 0x20), (0x94, 0xae), (0x94, 0x70), (0x94, 0x70)];
        v.extend(words("Caf"));
        v.extend([(0x92, 0x22), (0x61, 0x80)]);
        let l = line21(&v);
        assert_eq!(text(&l.shown), "");
        let l = line21(&[v.clone(), vec![(0x94, 0x2f), (0x94, 0x2f)]].concat());
        assert_eq!(text(&l.shown), "CaÓa");
        // roll-up: two lines, the third pushes the first away
        let mut v = vec![(0x14, 0x25), (0x14, 0x25), (0x14, 0x2d), (0x14, 0x70)];
        for s in ["one", "two", "three"] {
            v.extend(words(s));
            v.extend([(0x14, 0x2d), (0x14, 0x2d)]);
        }
        v.extend(words("four"));
        assert_eq!(text(&line21(&v).shown), "three\nfour");
        // the other channel is another one
        assert_eq!(text(&line21(&[vec![(0x1c, 0x29), (0x1c, 0x70)], words("no"), vec![(0x14, 0x29), (0x14, 0x70)], words("yes")].concat()).shown), "yes");
        // music, a place, erasing
        assert_eq!(text(&line21(&[vec![(0x14, 0x29), (0x11, 0x54), (0x11, 0x37)], words("la")].concat()).shown), "♪la");
        assert_eq!(text(&line21(&[vec![(0x14, 0x29)], words("gone"), vec![(0x14, 0x2c)]].concat()).shown), "");
    }
    #[test]
    fn digital_captions() {
        let mut d = digital::Receiver::new(1);
        let mut send = |d: &mut digital::Receiver, block: &[u8]| {
            let mut p = vec![0u8, 1 << 5 | block.len() as u8];
            p.extend(block);
            p.resize(p.len().next_multiple_of(2), 0);
            p[0] = (p.len() / 2) as u8;
            p.chunks(2).enumerate().map(|(i, c)| d.feed(if i == 0 { 3 } else { 2 }, c[0], c[1]).is_some()).last().unwrap()
        };
        // a window that is not shown, text, shown, hidden, cleared
        assert!(send(&mut d, &[0x98, 0x00, 0x46, 0x10, 0x01, 0x1f, 0x09]));
        send(&mut d, b"Hello ");
        send(&mut d, &[b"world".as_slice(), &[0x0d], b"caf\xe9 ", &[0x10, 0x25], &[0x03]].concat());
        assert_eq!(d.text(), "");
        send(&mut d, &[0x89, 0x01]);
        assert_eq!(d.text(), "Hello world\ncafé …");
        send(&mut d, &[0x8a, 0x01]);
        assert_eq!(d.text(), "");
        // a second window below the first one; commands with bytes of their own are stepped over
        send(&mut d, &[0x99, 0x20, 0x20, 0x10, 0x00, 0x1f, 0x09, 0x90, 1, 2, 0x91, 1, 2, 3, 0x97, 1, 2, 3, 4, 0x92, 0, 0, b'u', b'p']);
        send(&mut d, &[0x89, 0x01]);
        assert_eq!(d.text(), "up\nHello world\ncafé …");
        // a window of one row rolls
        send(&mut d, &[0x81, 0x0d, b'n', b'e', b'w']);
        assert!(d.text().starts_with("new\n"), "{}", d.text());
        send(&mut d, &[0x8f]);
        assert_eq!(d.text(), "");
        // nonsense
        for k in 0..2000u32 {
            let b: Vec<u8> = (0..24).map(|i| (k.wrapping_mul(2_654_435_761).rotate_left(i) >> 7) as u8).collect();
            send(&mut d, &b);
            d.feed((k % 4) as u8, b[0], b[1]);
        }
    }
}
