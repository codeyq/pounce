//! Line 21: pairs of seven bits and a parity, two of them a frame (one a field). 47 CFR 15.119 has the codes; the extended letters (first byte 12h and 13h)
//! came later, with CEA-608.
use crate::{COLS, Cell, Caption, ROWS, Row, Told};
use std::collections::BTreeMap;

pub type Page = [[Cell; COLS]; ROWS];
pub const EMPTY: Page = [[Cell::EMPTY; COLS]; ROWS];
/// Letters that differ from ASCII (Character Set Table, Standard characters).
const BASIC: [(u8, char); 11] = [(0x27, '’'), (0x2a, 'á'), (0x5c, 'é'), (0x5e, 'í'), (0x5f, 'ó'), (0x60, 'ú'), (0x7b, 'ç'), (0x7c, '÷'), (0x7d, 'Ñ'), (0x7e, 'ñ'), (0x7f, '█')];
/// 11h 30h to 3Fh (Special Characters); 39h is the transparent space.
const SPECIAL: &str = "®°½¿™¢£♪à\u{a0}èâêîôû";
/// 12h and 13h, 20h to 3Fh: each takes the place of the plain letter sent before it.
const EXTENDED: [&str; 2] = ["ÁÉÓÚÜü‘¡*'—©℠•“”ÀÂÇÈÊËëÎÏïÔÙùÛ«»", "ÃãÍÌìÒòÕõ{}\\^_|~ÄäÖöß¥¤│ÅåØø┌┐└┘"];
/// The row of a preamble's first byte (its low three bits), where bit 5 of the second is not set.
const FIRST: [usize; 8] = [11, 1, 3, 12, 14, 5, 7, 9];

/// How a letter is sent.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Code {
    /// Two of them are a pair.
    One(u8),
    Special(u8, u8),
    /// After the plain letter that stands for it where a receiver does not know it.
    Extended(u8, u8, u8),
}
pub fn code(c: char) -> Option<Code> {
    // (the apostrophe of ASCII is drawn as the one of type: 27h)
    if c == '\'' {
        return Some(Code::One(0x27));
    }
    if let Some(b) = BASIC.iter().find(|b| b.1 == c) {
        return Some(Code::One(b.0));
    }
    if matches!(c, ' '..='~') && !BASIC.iter().any(|b| b.0 as char == c) {
        return Some(Code::One(c as u8));
    }
    if let Some(i) = SPECIAL.chars().position(|s| s == c) {
        return Some(Code::Special(0x11, 0x30 + i as u8));
    }
    for (k, set) in EXTENDED.iter().enumerate() {
        if let Some(i) = set.chars().position(|s| s == c) {
            return Some(Code::Extended(plain(c), 0x12 + k as u8, 0x20 + i as u8));
        }
    }
    None
}
/// The letter that is read where an extended one is not known.
fn plain(c: char) -> u8 {
    const LIKE: [(&str, u8); 19] = [
        ("ÁÀÂÃÄÅ", b'A'), ("ÉÈÊË", b'E'), ("ÍÌÎÏ", b'I'), ("ÓÔÒÕÖØ", b'O'), ("ÚÜÙÛ", b'U'), ("ãäå", b'a'), ("ë", b'e'), ("ìï", b'i'), ("òõöø", b'o'), ("üù", b'u'), ("Ç", b'C'), ("ß", b's'),
        ("‘", 0x27), ("“”«»", b'"'), ("—_", b'-'), ("{", b'('), ("}", b')'), ("|│", b'/'), ("¡", b'!'),
    ];
    LIKE.iter().find(|l| l.0.contains(c)).map_or(b' ', |l| l.1)
}
/// With the bit that makes the number of ones odd.
pub fn parity(b: u8) -> u8 {
    let b = b & 0x7f;
    if b.count_ones().is_multiple_of(2) { b | 0x80 } else { b }
}
pub fn odd(b: u8) -> bool {
    b.count_ones() % 2 == 1
}

// ------------------------------------------------------------------ what stands on the screen
#[derive(Copy, Clone, Debug, PartialEq)]
enum Mode {
    None,
    PopOn,
    RollUp(usize),
    PaintOn,
}
/// A receiver of one channel of one field.
#[derive(Clone)]
pub struct Receiver {
    mode: Mode,
    pub shown: Page,
    hidden: Page,
    row: usize,
    col: usize,
    look: Cell,
    last: (u8, u8),
    mine: bool,
    /// The second channel of the field (CC2, CC4).
    second: bool,
    /// The second field, which says beside captions what the programme is (XDS).
    field2: bool,
    /// What comes is said of the programme.
    said: bool,
    /// What comes is of the text service of this channel.
    text: bool,
    /// Captions that were shown at once (pop-on): each is one of its own, whatever its words.
    pub turns: u32,
}
impl Receiver {
    pub fn new(second: bool) -> Receiver {
        Receiver { mode: Mode::None, shown: EMPTY, hidden: EMPTY, row: ROWS - 1, col: 0, look: Cell::EMPTY, last: (0, 0), mine: false, second, field2: false, said: false, text: false, turns: 0 }
    }
    /// CC3. (What says alone of which field it is, as a file does, is known by its commands.)
    pub fn of_second_field() -> Receiver {
        Receiver { field2: true, ..Receiver::new(false) }
    }
    fn page(&mut self) -> &mut Page {
        if self.mode == Mode::PopOn { &mut self.hidden } else { &mut self.shown }
    }
    fn put(&mut self, c: char) {
        if self.mode == Mode::None || self.text {
            return;
        }
        let (r, k, cell) = (self.row, self.col.min(COLS - 1), Cell { c, ..self.look });
        self.page()[r][k] = cell;
        self.col = (self.col + 1).min(COLS);
    }
    fn back(&mut self) {
        self.col = self.col.saturating_sub(1);
        let (r, k) = (self.row, self.col.min(COLS - 1));
        if self.mode != Mode::None {
            self.page()[r][k] = Cell::EMPTY;
        }
    }
    /// A pair, with or without its parity.
    pub fn feed(&mut self, a: u8, b: u8) {
        let (a, b) = (a & 0x7f, b & 0x7f);
        if a == 0 && b == 0 {
            return;
        }
        if (0x10..0x20).contains(&a) {
            // (a command takes the field back for captions)
            self.said = false;
            // (the miscellaneous ones are 15h there)
            self.field2 |= a & !8 == 0x15;
            // commands come twice
            if std::mem::replace(&mut self.last, (a, b)) == (a, b) {
                self.last = (0, 0);
                return;
            }
            self.mine = (a & 8 != 0) == self.second;
            if self.mine {
                self.command(a & !8, b);
            }
            return;
        }
        self.last = (0, 0);
        // a packet of XDS begins with 01h to 0Eh and ends with 0Fh
        if self.field2 && (1..0x10).contains(&a) {
            self.said = a != 0x0f;
        }
        if self.said || !self.mine || a < 0x20 && a != 0 {
            return;
        }
        for x in [a, b].into_iter().filter(|x| *x >= 0x20) {
            let c = BASIC.iter().find(|y| y.0 == x).map_or(x as char, |y| y.1);
            self.put(c);
        }
    }
    fn command(&mut self, a: u8, b: u8) {
        if let (0x14 | 0x15, 0x20..=0x2f) = (a, b) {
            // text begins with TR and RTD, and ends where captions go on (RCL, RU2 to RU4, RDC, EOC)
            self.text = matches!(b, 0x2a | 0x2b) || self.text && !matches!(b, 0x20 | 0x25..=0x27 | 0x29 | 0x2f);
        }
        // (what is seen of captions may be taken away meanwhile)
        if self.text && !matches!((a, b), (0x14 | 0x15, 0x2c | 0x2e)) {
            return;
        }
        match (a, b) {
            (0x14 | 0x15, 0x20..=0x2f) => match b {
                0x20 => self.mode = Mode::PopOn,
                0x21 => self.back(),
                0x24 => {
                    let (r, k) = (self.row, self.col.min(COLS));
                    if self.mode != Mode::None {
                        self.page()[r][k..].fill(Cell::EMPTY);
                    }
                }
                0x25..=0x27 => {
                    let n = (b - 0x23) as usize;
                    if !matches!(self.mode, Mode::RollUp(_)) {
                        (self.shown, self.hidden) = (EMPTY, EMPTY);
                        (self.row, self.col) = (ROWS - 1, 0);
                    }
                    self.mode = Mode::RollUp(n);
                }
                0x29 => self.mode = Mode::PaintOn,
                0x2c => self.shown = EMPTY,
                0x2d => {
                    if let Mode::RollUp(n) = self.mode {
                        let top = (self.row + 1).saturating_sub(n);
                        self.shown.copy_within(top + 1..self.row + 1, top);
                        self.shown[self.row] = [Cell::EMPTY; COLS];
                        self.shown[..top].fill([Cell::EMPTY; COLS]);
                        self.col = 0;
                        self.look = Cell::EMPTY;
                    }
                }
                0x2e => self.hidden = EMPTY,
                0x2f => {
                    self.mode = Mode::PopOn;
                    std::mem::swap(&mut self.shown, &mut self.hidden);
                    self.hidden = EMPTY;
                    self.turns += 1;
                }
                _ => {}
            },
            (0x17, 0x21..=0x23) => self.col = (self.col + (b - 0x20) as usize).min(COLS - 1),
            (0x11, 0x30..=0x3f) => self.put(SPECIAL.chars().nth((b - 0x30) as usize).unwrap_or(' ')),
            // an extended letter stands for the plain one that was sent before it
            (0x12 | 0x13, 0x20..=0x3f) => {
                self.back();
                self.put(EXTENDED[(a - 0x12) as usize].chars().nth((b - 0x20) as usize).unwrap_or(' '))
            }
            // a mid-row code is seen as a space: a colour ends what is slanted, "italics" leaves the colour
            (0x11, 0x20..=0x2f) => {
                let was = self.look;
                self.look = look(b >> 1 & 7, b & 1 == 1, was.colour);
                self.put(' ')
            }
            (0x10..=0x17, 0x40..=0x7f) => {
                let row = FIRST[(a & 7) as usize] + (b & 0x20 != 0 && a & 7 != 0) as usize - 1;
                if let Mode::RollUp(n) = self.mode
                    && row != self.row
                {
                    // the lines go along
                    let from = (self.row + 1).saturating_sub(n);
                    let lines: Vec<_> = self.shown[from..=self.row].to_vec();
                    self.shown = EMPTY;
                    for (k, l) in lines.iter().rev().enumerate().take(row + 1) {
                        self.shown[row - k] = *l;
                    }
                }
                let indent = b & 0x10 != 0;
                (self.row, self.col) = (row, if indent { (b & 0x0e) as usize * 2 } else { 0 });
                self.look = if indent { Cell { underline: b & 1 == 1, ..Cell::EMPTY } } else { look(b >> 1 & 7, b & 1 == 1, 0) };
            }
            _ => {}
        }
    }
}
impl Receiver {
    /// The lines of the caption that is there now. Of captions that roll up it is the line that is being written: those above it have had their time.
    pub fn now(&self) -> Vec<Row> {
        let mut v = rows(&self.shown);
        if matches!(self.mode, Mode::RollUp(_)) {
            v.retain(|r| r.row == self.row);
        }
        v
    }
    pub fn words(&self) -> String {
        self.now().iter().map(|r| r.text().trim().to_string()).collect::<Vec<_>>().join("\n")
    }
}
/// What a mid-row code or a preamble sets: 0 to 6 a colour, 7 slanted.
fn look(n: u8, underline: bool, was: u8) -> Cell {
    Cell { c: '\0', colour: if n == 7 { was } else { n }, italic: n == 7, underline }
}
/// The lines of a screen that have letters.
pub fn rows(p: &Page) -> Vec<Row> {
    let one = |(row, r): (usize, &[Cell; COLS])| {
        let a = r.iter().position(|c| !c.blank())?;
        let z = r.iter().rposition(|c| !c.blank())?;
        Some(Row { row, col: a, cells: r[a..=z].iter().map(|c| if c.c == '\0' { Cell { c: ' ', ..*c } } else { *c }).collect() })
    };
    p.iter().enumerate().filter_map(one).collect()
}
pub fn text(p: &Page) -> String {
    rows(p).iter().map(|r| r.text().trim().to_string()).collect::<Vec<_>>().join("\n")
}

// ------------------------------------------------------------------ what is sent
/// A field of line 21: CC1 and CC2 lie in the first one, CC3 and CC4 in the second.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Channel {
    pub second_field: bool,
    pub second_channel: bool,
}
impl Channel {
    fn control(self, a: u8) -> u8 {
        // (miscellaneous control codes of the second field begin with 15h)
        let a = if self.second_field && a == 0x14 { 0x15 } else { a };
        if self.second_channel { a | 8 } else { a }
    }
}
pub type Pair = [u8; 2];
/// Pairs that belong together: a command comes twice.
type Unit = Vec<Pair>;
const RCL: u8 = 0x20;
const EDM: u8 = 0x2c;
const ENM: u8 = 0x2e;
const EOC: u8 = 0x2f;

struct Codes {
    ch: Channel,
    out: Vec<Unit>,
    half: Option<u8>,
}
impl Codes {
    fn new(ch: Channel) -> Codes {
        Codes { ch, out: vec![], half: None }
    }
    fn end(&mut self) {
        if let Some(a) = self.half.take() {
            self.out.push(vec![[parity(a), parity(0)]]);
        }
    }
    fn command(&mut self, a: u8, b: u8) {
        self.end();
        let p = [parity(self.ch.control(a)), parity(b)];
        self.out.push(vec![p, p]);
    }
    fn byte(&mut self, b: u8) {
        match self.half.take() {
            Some(a) => self.out.push(vec![[parity(a), parity(b)]]),
            None => self.half = Some(b),
        }
    }
    fn letter(&mut self, c: char) {
        match code(c) {
            Some(Code::One(b)) => self.byte(b),
            Some(Code::Special(a, b)) => self.command(a, b),
            Some(Code::Extended(p, a, b)) => {
                self.byte(p);
                self.command(a, b)
            }
            None => self.byte(b' '),
        }
    }
    /// A line at its place. A preamble has a colour, or slants, at the beginning of the row alone; elsewhere the code for it stands in the column before.
    fn row(&mut self, r: &Row) {
        let first = r.cells.first().copied().unwrap_or_default();
        let (colour, italic, underline) = first.look();
        let k = FIRST.iter().position(|f| *f == r.row + 1 || *f == r.row && *f != 11).unwrap_or(0);
        let low = r.row + 1 != FIRST[k];
        let (a, b) = (0x10 + k as u8, 0x40 | (low as u8) << 5 | underline as u8);
        let home = r.col == 0;
        let mut before = vec![];
        if colour != 0 && !home {
            before.push(0x20 | colour << 1 | underline as u8);
        }
        if italic && (!home || colour != 0) {
            before.push(0x2e | underline as u8);
        }
        let col = r.col.saturating_sub(before.len());
        if home && (colour != 0 || italic) {
            self.command(a, b | if colour != 0 { colour << 1 } else { 0x0e });
        } else {
            self.command(a, b | 0x10 | ((col / 4) as u8) << 1);
        }
        if !col.is_multiple_of(4) {
            self.command(0x17, 0x20 + (col % 4) as u8);
        }
        before.into_iter().for_each(|x| self.command(0x11, x));
        let mut now = first.look();
        for (i, c) in r.cells.iter().enumerate() {
            // a space before letters that look different is the code itself
            let next = r.cells.get(i + 1).copied();
            if c.blank()
                && let Some(n) = next.filter(|n| !n.blank() && n.look() != now)
            {
                let (colour, italic, underline) = n.look();
                let b = if italic && (colour == now.0) { 0x2e } else { 0x20 | colour << 1 };
                self.command(0x11, b | underline as u8);
                now = (if b == 0x2e { now.0 } else { colour }, b == 0x2e, underline);
                continue;
            }
            self.letter(if c.c == '\0' { ' ' } else { c.c });
        }
        self.end();
    }
}
/// The captions of a channel as pairs in their places: pop-on, each loaded before it is seen. `at`: the slot (a field of line 21, counted from the beginning)
/// in which something that happens at a frame is sent; `frame`: the frame of a slot.
pub fn send(v: &[Caption], ch: Channel, at: &dyn Fn(i64) -> i64, frame: &dyn Fn(i64) -> i64) -> (BTreeMap<i64, Pair>, Told) {
    let (mut out, mut told): (BTreeMap<i64, Pair>, Told) = (BTreeMap::new(), Told::default());
    let twice = |b: u8| -> Unit {
        let mut c = Codes::new(ch);
        c.command(0x14, b);
        c.out.remove(0)
    };
    // the first slot in which the next caption can be loaded; until when something is seen
    let (mut free, mut seen) = (0i64, None::<i64>);
    for (i, c) in v.iter().enumerate() {
        let (from, to) = (at(c.from), at(c.to));
        if to <= from || c.rows.is_empty() {
            continue;
        }
        let mut codes = Codes::new(ch);
        codes.command(0x14, ENM);
        codes.command(0x14, RCL);
        c.rows.iter().for_each(|r| codes.row(r));
        let codes = codes.out;
        // what was seen goes at its own time, unless this caption takes its place then
        let erase = seen.map(|e| e.max(free)).filter(|e| *e + 2 <= from);
        let held = |s: i64, n: usize, e: Option<i64>| e.is_some_and(|e| s < e + 2 && e < s + n as i64);
        // (the screen is made empty once more where it is, in case the first time was not received)
        let again = seen.is_none() || erase.is_some_and(|e| e + 4 <= from);
        let before = |codes: &[Unit], again: bool| {
            let mut plan: Vec<(i64, Unit)> = vec![];
            let mut s = from;
            for u in again.then(|| twice(EDM)).iter().chain(codes.iter().rev()) {
                s -= u.len() as i64;
                while held(s, u.len(), erase) {
                    s -= 1;
                }
                plan.push((s, u.clone()));
            }
            (s >= free, plan)
        };
        let (mut there, mut plan) = before(&codes, again);
        let mut codes = codes;
        if !there {
            // where time is short commands are sent once (they come twice in case one is not received; letters that are commands have to)
            for u in codes.iter_mut().filter(|u| u.len() == 2 && u[0] == u[1] && !matches!((u[0][0] & 0x77, u[0][1] & 0x7f), (0x11, 0x30..=0x3f) | (0x12 | 0x13, 0x20..=0x3f))) {
                u.truncate(1);
            }
            (there, plan) = before(&codes, false);
        }
        let (mut begin, mut erase) = (from, erase);
        if !there {
            // no time for it before: as soon as it can be
            plan.clear();
            erase = seen.map(|e| e.max(free));
            let mut s = free;
            for u in &codes {
                while held(s, u.len(), erase) {
                    s += 1;
                }
                plan.push((s, u.clone()));
                s += u.len() as i64;
            }
            while held(s, 2, erase) {
                s += 1;
            }
            begin = s.max(from);
            if erase.is_some_and(|e| e >= begin) {
                erase = None;
            }
        }
        if begin >= to {
            // (it would be over before it is there; the one before it goes at its time)
            told.gone.push(i);
            continue;
        }
        if frame(begin) > c.from && begin > from {
            told.late.push((i, frame(begin) - c.from));
        }
        plan.extend(erase.map(|e| (e, twice(EDM))));
        plan.push((begin, twice(EOC)));
        for (s, u) in plan {
            out.extend(u.into_iter().enumerate().map(|(k, p)| (s + k as i64, p)));
        }
        (free, seen) = (begin + 2, Some(to));
    }
    if let Some(e) = seen {
        let e = e.max(free);
        out.extend(twice(EDM).into_iter().enumerate().map(|(k, p)| (e + k as i64, p)));
    }
    (out, told)
}
