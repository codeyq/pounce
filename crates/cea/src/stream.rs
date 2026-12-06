//! The caption data of every frame: the pairs of line 21 first, then packets of CEA-708, 9600 bits a second in all (960 of them line 21).
use crate::{Caption, Told, digital, line21};
use std::collections::BTreeMap;

/// Three bytes: what the two behind are, and whether they are valid.
pub type Triplet = [u8; 3];
/// Kinds of pairs: line 21 of the first and of the second field, a packet that goes on, one that begins.
pub const FIELD1: u8 = 0;
pub const FIELD2: u8 = 1;
pub const DATA: u8 = 2;
pub const START: u8 = 3;
pub fn triplet(kind: u8, valid: bool, p: [u8; 2]) -> Triplet {
    [0xf8 | (valid as u8) << 2 | kind, p[0], p[1]]
}
/// Frames a second that captions can have: those that are counted as 24 to 60.
pub const RATES: [u32; 6] = [24, 25, 30, 50, 60, 48];

/// A language, with its captions in frames of the movie.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Service {
    /// ISO 639-2 ("eng").
    pub language: String,
    pub captions: Vec<Caption>,
}
/// Captions as they are sent: the first language as CC1 and service 1, the second as CC3 and service 2.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stream {
    fps: u32,
    fields: [BTreeMap<i64, line21::Pair>; 2],
    digital: BTreeMap<i64, Vec<u8>>,
    pub languages: Vec<String>,
}
/// Languages that a stream has room for.
pub const SERVICES: usize = 2;

/// Fields of line 21 are counted together, 60 a second.
fn frame_of(slot: i64, field: i64, fps: i64) -> i64 {
    (2 * slot + field) * fps / 60
}
fn slot_at(frame: i64, field: i64, fps: i64) -> i64 {
    // the first slot of the field whose frame is not before
    (60 * frame - field * fps + 2 * fps - 1).div_euclid(2 * fps).max(0)
}
impl Stream {
    pub fn new(v: &[Service], fps: u32) -> (Stream, Vec<Told>) {
        let n = fps.max(1) as i64;
        let (mut s, mut told) = (Stream { fps, ..Default::default() }, vec![]);
        let mut services: Vec<BTreeMap<i64, Vec<u8>>> = vec![];
        for (k, x) in v.iter().take(SERVICES).enumerate() {
            let ch = line21::Channel { second_field: k == 1, second_channel: false };
            let field = k as i64;
            let (pairs, t) = line21::send(&x.captions, ch, &|f| slot_at(f, field, n), &|p| frame_of(p, field, n));
            s.fields[k] = pairs;
            s.languages.push(x.language.clone());
            // what the languages before it left, beside what shows a caption of each (a header for every block, and one for the packet)
            let count = v.len().min(SERVICES);
            let before: &Vec<BTreeMap<i64, Vec<u8>>> = &services;
            let taken = |f: i64| before.iter().map(|b: &BTreeMap<i64, Vec<u8>>| b.get(&f).map_or(0, |b| b.len().saturating_sub(digital::SHOW))).sum::<usize>();
            let room = |f: i64| s.bytes(f).saturating_sub(1 + count * (1 + digital::SHOW) + taken(f));
            let (blocks, _) = digital::send(&x.captions, &room);
            services.push(blocks);
            told.push(t);
        }
        let frames: std::collections::BTreeSet<i64> = services.iter().flat_map(|b| b.keys().copied()).collect();
        for (number, f) in frames.into_iter().enumerate() {
            let b: Vec<(u8, &[u8])> = services.iter().enumerate().filter_map(|(k, b)| Some((k as u8 + 1, b.get(&f)?.as_slice()))).collect();
            s.digital.insert(f, digital::packet(number as i64, &b));
        }
        (s, told)
    }
    /// Triplets of a frame: 600 a second.
    pub fn count(&self) -> usize {
        (600 / self.fps.max(20)) as usize
    }
    /// The slots of line 21 that fall into a frame, in their order: (field, slot).
    fn slots(&self, frame: i64) -> Vec<(usize, i64)> {
        let n = self.fps.max(1) as i64;
        // k * n / 60 == frame
        let (a, z) = ((60 * frame + n - 1).div_euclid(n), (60 * (frame + 1) + n - 1).div_euclid(n));
        (a..z).map(|k| (k.rem_euclid(2) as usize, k.div_euclid(2))).collect()
    }
    /// Bytes of packets that a frame has room for.
    fn bytes(&self, frame: i64) -> usize {
        self.count().saturating_sub(self.slots(frame).len()) * 2
    }
    pub fn frame(&self, frame: i64) -> Vec<Triplet> {
        let mut v = vec![];
        for (field, slot) in self.slots(frame) {
            // (nothing is said: two zeros with their parity)
            v.push(triplet(field as u8, true, self.fields[field].get(&slot).copied().unwrap_or([0x80, 0x80])));
        }
        let packet = self.digital.get(&frame).map_or(&[][..], Vec::as_slice);
        for (i, p) in packet.chunks(2).enumerate() {
            v.push(triplet(if i == 0 { START } else { DATA }, true, [p[0], *p.get(1).unwrap_or(&0)]));
        }
        // the rate is always the same
        while v.len() < self.count() {
            v.push(triplet(DATA, false, [0, 0]));
        }
        v
    }
    /// Line 21 alone, of a field: the pairs of a frame, for tracks that hold nothing else.
    pub fn field(&self, frame: i64, field: usize) -> Vec<line21::Pair> {
        self.slots(frame).into_iter().filter(|s| s.0 == field).map(|(f, s)| self.fields[f].get(&s).copied().unwrap_or([0x80, 0x80])).collect()
    }
    pub fn fps(&self) -> u32 {
        self.fps
    }
}

/// What is received of caption data: line 21 of both fields and the services of CEA-708, as texts with their times.
#[derive(Clone)]
pub struct Receivers {
    pub line21: [line21::Receiver; 2],
    pub digital: [digital::Receiver; 2],
}
impl Default for Receivers {
    fn default() -> Self {
        Receivers { line21: [line21::Receiver::new(false), line21::Receiver::of_second_field()], digital: [digital::Receiver::new(1), digital::Receiver::new(2)] }
    }
}
impl Receivers {
    pub fn feed(&mut self, kind: u8, a: u8, b: u8) {
        match kind & 3 {
            k @ (FIELD1 | FIELD2) => self.line21[k as usize].feed(a, b),
            k => self.digital.iter_mut().for_each(|d| drop(d.feed(k, a, b))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cell, Row};
    fn caption(from: i64, to: i64, lines: &[(usize, usize, &str)]) -> Caption {
        Caption { from, to, rows: lines.iter().map(|(row, col, t)| Row { row: *row, col: *col, cells: t.chars().map(Cell::plain).collect() }).collect() }
    }
    /// What both receivers of a language show, frame by frame.
    fn seen(s: &Stream, frames: i64, k: usize) -> [Vec<(i64, String)>; 2] {
        let mut r = Receivers::default();
        let mut out = [vec![], vec![]];
        for f in 0..frames {
            let v = s.frame(f);
            assert_eq!(v.len(), s.count(), "frame {f}");
            for t in v {
                if t[0] & 4 != 0 {
                    if t[0] & 3 < 2 {
                        assert!(line21::odd(t[1]) && line21::odd(t[2]));
                        // (commands of the second field are 15h, of the first 14h; the other is of nobody there)
                        assert!(t[1] & 0x7f != if t[0] & 1 == 0 { 0x15 } else { 0x14 } || t[2] & 0x60 != 0x20, "{t:x?}");
                    }
                    r.feed(t[0], t[1], t[2]);
                }
            }
            for (o, text) in out.iter_mut().zip([line21::text(&r.line21[k].shown), r.digital[k].text()]) {
                if o.last().map_or("", |x: &(i64, String)| &x.1) != text {
                    o.push((f, text));
                }
            }
        }
        out
    }
    /// Every caption is there at its frame and gone at its frame, at all rates, in both standards and both languages.
    #[test]
    fn what_is_sent_is_seen_at_its_frames() {
        for fps in [24i64, 25, 30, 48, 50, 60] {
            let v = vec![
                caption(3 * fps, 5 * fps, &[(13, 4, "¿Qué dice “él”?"), (14, 10, "♪ Çà et là ♪")]),
                // one that takes its place, one after a hole, one at the top
                caption(5 * fps, 7 * fps, &[(14, 0, "Straight after it")]),
                caption(8 * fps, 10 * fps + 1, &[(0, 8, "At the top")]),
            ];
            let two = vec![caption(4 * fps, 6 * fps, &[(14, 8, "Something else")])];
            let (s, told) = Stream::new(&[Service { language: "eng".into(), captions: v.clone() }, Service { language: "spa".into(), captions: two.clone() }], fps as u32);
            assert_eq!(told, vec![Told::default(); 2], "{fps}");
            for (k, v) in [(0, &v), (1, &two)] {
                for (std, got) in seen(&s, 12 * fps, k).into_iter().enumerate() {
                    let mut want: Vec<(i64, String)> = vec![];
                    for c in v {
                        if want.last().is_some_and(|w| w.0 == c.from) {
                            want.pop();
                        }
                        want.push((c.from, c.rows.iter().map(Row::text).collect::<Vec<_>>().join("\n")));
                        want.push((c.to, String::new()));
                    }
                    assert_eq!(got.len(), want.len(), "{fps} {k} {std}: {got:?}");
                    for (g, w) in got.iter().zip(&want) {
                        assert_eq!(g.1, w.1, "{fps}");
                        // (line 21 has 30 moments a second for each field)
                        let late = g.0 - w.0;
                        assert!(late == 0 || std == 0 && fps > 30 && late == 1, "{fps} {k} {std}: {g:?} {w:?}");
                    }
                }
            }
        }
    }
    /// One that has no time to be loaded comes late and is told; one that would be over before is left out and told, and the others are as they were.
    #[test]
    fn what_is_too_fast_is_told() {
        let long = "x".repeat(32);
        let v = vec![caption(0, 90, &[(13, 0, &long), (14, 0, &long)]), caption(90, 94, &[(14, 0, &long)]), caption(94, 98, &[(14, 0, &long)]), caption(150, 200, &[(14, 0, "ok")])];
        let (s, told) = Stream::new(&[Service { language: String::new(), captions: v }], 30);
        assert_eq!(told[0].gone, [2]);
        assert!(matches!(told[0].late[..], [(0, n)] if (30..50).contains(&n)), "{told:?}");
        let got = &seen(&s, 240, 0)[0];
        assert_eq!(got.iter().map(|g| g.1.len()).collect::<Vec<_>>(), [65, 32, 0, 2, 0], "{got:?}");
        assert_eq!(got[1..].iter().map(|g| g.0).collect::<Vec<_>>(), [90, 94, 150, 200]);
    }
    /// Where there is hardly time commands are sent once, and the caption is in time; two notes one behind the other are still two.
    #[test]
    fn in_a_hurry() {
        let v = vec![caption(60, 90, &[(14, 0, "One")]), caption(90, 120, &[(13, 1, "Two ♪♪ lines of"), (14, 2, "nineteen letters and")])];
        let (s, told) = Stream::new(&[Service { language: String::new(), captions: v }], 30);
        assert_eq!(told[0], Told::default());
        let got = &seen(&s, 150, 0)[0];
        assert_eq!(got[1], (90, "Two ♪♪ lines of\nnineteen letters and".into()), "{got:?}");
    }
    /// A letter that is slanted, coloured or underlined stays it, wherever the line begins.
    #[test]
    fn looks_are_kept() {
        let cell = |c: char, colour, italic, underline| Cell { c, colour, italic, underline };
        for col in [0usize, 1, 5, 8, 11] {
            for (colour, italic, underline) in [(0, true, false), (4, false, false), (0, false, true), (5, true, true), (2, false, true)] {
                if col == 0 && colour > 0 && italic {
                    continue;
                }
                let col = col.max((col > 0) as usize * ((colour > 0) as usize + italic as usize));
                let mut cells: Vec<Cell> = "so".chars().map(|c| cell(c, colour, italic, underline)).collect();
                cells.push(Cell::plain(' '));
                cells.extend("plain".chars().map(Cell::plain));
                let c = Caption { from: 60, to: 90, rows: vec![Row { row: 14, col, cells: cells.clone() }] };
                let (s, _) = Stream::new(&[Service { language: String::new(), captions: vec![c] }], 30);
                let mut r = Receivers::default();
                (0..70).flat_map(|f| s.frame(f)).filter(|t| t[0] & 4 != 0).for_each(|t| r.feed(t[0], t[1], t[2]));
                let got = line21::rows(&r.line21[0].shown);
                assert_eq!(got.len(), 1);
                assert_eq!((got[0].row, got[0].col, got[0].text()), (14, col, "so plain".into()), "{colour} {italic}");
                for (g, w) in got[0].cells.iter().zip(&cells).filter(|x| !x.1.blank()) {
                    assert_eq!(g, w, "at {col}");
                }
            }
        }
    }
    /// Every letter that can be sent comes back as itself in line 21, and the two tables agree on which there are.
    #[test]
    fn letters_come_back() {
        let all: Vec<char> = (' '..='\u{2600}').filter(|c| crate::has(*c) && *c != ' ' && *c != '\u{a0}').collect();
        assert!(all.len() > 170, "{}", all.len());
        for (i, part) in all.chunks(30).enumerate() {
            let t: String = part.iter().collect();
            let (s, _) = Stream::new(&[Service { language: String::new(), captions: vec![caption(100, 200, &[(14, 0, &t)])] }], 30);
            let got = &seen(&s, 120, 0)[0];
            let want = t.replace('\'', "’");
            assert_eq!(got.last().map(|g| g.1.as_str()), Some(want.as_str()), "{i}");
        }
        assert!(!crate::has('字') && !crate::has('\n') && !crate::has('€'));
    }
}
