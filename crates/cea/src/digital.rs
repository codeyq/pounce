//! CEA-708: packets of services, each with windows that are filled, shown and taken away. (47 CFR 15.122: the predefined styles of windows and pens, the colours,
//! and the letters of the sets G0 to G2 that every receiver has.)
//! The fields of the commands are as generally known: the standard itself was not at hand, and no other program here reads them .
use crate::{COLOURS, COLS, Caption, Cell, ROWS, Told};
use std::collections::BTreeMap;

/// Letters of G2 (10h before them).
const G2: [(u8, char); 22] = [
    (0x20, ' '), (0x21, '\u{a0}'), (0x25, '…'), (0x2a, 'Š'), (0x2c, 'Œ'), (0x30, '█'), (0x31, '‘'), (0x32, '’'), (0x33, '“'), (0x34, '”'), (0x35, '•'), (0x39, '™'), (0x3a, 'š'), (0x3c, 'œ'),
    (0x3d, '℠'), (0x3f, 'Ÿ'), (0x76, '⅛'), (0x77, '⅜'), (0x78, '⅝'), (0x79, '⅞'), (0x7a, '│'), (0x7d, '─'),
];

// ------------------------------------------------------------------ what stands on the screen
#[derive(Clone, Default)]
struct Window {
    there: bool,
    shown: bool,
    rows: Vec<String>,
    row: usize,
    high: usize,
    anchor: u8,
    /// Its lines went up to make room for another one while it was seen.
    rolls: bool,
}
impl Window {
    /// Something of it is seen.
    fn seen(&self) -> bool {
        self.there && self.shown && self.rows.iter().any(|r| !r.trim().is_empty())
    }
}
/// A receiver of one service.
#[derive(Clone)]
pub struct Receiver {
    service: u8,
    packet: Vec<u8>,
    want: usize,
    windows: [Window; 8],
    now: usize,
    /// Text that was shown or taken away at once: what is seen then is another caption, whatever its words.
    pub turns: u32,
}
/// Bytes of a block, one after the other; nothing where they end.
struct Bytes<'a>(&'a [u8], usize);
impl<'a> Bytes<'a> {
    fn u8(&mut self) -> u8 {
        self.1 += 1;
        self.0.get(self.1 - 1).copied().unwrap_or(0)
    }
    fn left(&self) -> bool {
        self.1 < self.0.len()
    }
}
impl Receiver {
    pub fn new(service: u8) -> Receiver {
        Receiver { service, packet: vec![], want: 0, windows: Default::default(), now: 0, turns: 0 }
    }
    /// All that is seen.
    pub fn text(&self) -> String {
        self.lines(|_| 0)
    }
    /// The caption that is there now. Of one that rolls up it is the line that is being written, as in line 21: those above it have had their time.
    pub fn words(&self) -> String {
        self.lines(|w| if w.rolls { w.row } else { 0 })
    }
    fn lines(&self, from: impl Fn(&Window) -> usize) -> String {
        let mut w: Vec<&Window> = self.windows.iter().filter(|w| w.there && w.shown).collect();
        w.sort_by_key(|w| w.anchor);
        w.iter().flat_map(|w| w.rows.iter().skip(from(w))).map(|r| r.trim()).filter(|r| !r.is_empty()).collect::<Vec<_>>().join("\n")
    }
    /// The services that a packet has, of which something is said.
    pub fn services(p: &[u8]) -> u64 {
        let mut m = 0;
        blocks(p, |s, b| m |= (!b.is_empty() as u64) << s);
        m
    }
    /// A pair: 3 begins a packet, 2 goes on with it. The packet when it is whole: what stands there may have changed.
    pub fn feed(&mut self, kind: u8, a: u8, b: u8) -> Option<Vec<u8>> {
        if kind == 3 {
            self.packet.clear();
            self.want = match a & 0x3f {
                0 => 128,
                n => n as usize * 2,
            };
        } else if self.packet.is_empty() {
            return None;
        }
        self.packet.extend([a, b]);
        if self.packet.len() < self.want {
            return None;
        }
        let p = std::mem::take(&mut self.packet);
        blocks(&p, |s, b| {
            if s == self.service {
                self.block(b)
            }
        });
        Some(p)
    }
    fn put(&mut self, c: char) {
        let w = &mut self.windows[self.now];
        if !w.there {
            return;
        }
        if w.rows.len() <= w.row {
            w.rows.resize(w.row + 1, String::new());
        }
        if w.rows[w.row].len() < 256 {
            w.rows[w.row].push(c);
        }
    }
    fn block(&mut self, b: &[u8]) {
        let mut c = Bytes(b, 0);
        while c.left() {
            let x = c.u8();
            // (commands that show windows, empty them or take them away)
            let before = matches!(x, 0x0c | 0x88..=0x8c | 0x8f | 0x98..=0x9f).then(|| self.seen());
            match x {
                0x08 => {
                    let w = &mut self.windows[self.now];
                    if let Some(r) = w.rows.get_mut(w.row) {
                        r.pop();
                    }
                }
                0x0c => {
                    let w = &mut self.windows[self.now];
                    w.rows.clear();
                    w.row = 0;
                }
                0x0d => {
                    let w = &mut self.windows[self.now];
                    if w.there {
                        w.row += 1;
                        if w.row >= w.high.max(1) {
                            if !w.rows.is_empty() {
                                w.rows.remove(0);
                            }
                            w.rolls |= w.shown;
                            w.row = w.high.max(1) - 1;
                        }
                        w.rows.resize(w.row + 1, String::new());
                    }
                }
                0x0e => {
                    let w = &mut self.windows[self.now];
                    if let Some(r) = w.rows.get_mut(w.row) {
                        r.clear();
                    }
                }
                0x10 => {
                    let y = c.u8();
                    match y {
                        0x00..=0x07 => {}
                        0x08..=0x0f => c.1 += 1,
                        0x10..=0x17 => c.1 += 2,
                        0x18..=0x1f => c.1 += 3,
                        0x20..=0x7f => self.put(G2.iter().find(|g| g.0 == y).map_or('_', |g| g.1)),
                        0x80..=0x87 => c.1 += 4,
                        0x88..=0x8f => c.1 += 5,
                        _ => {}
                    }
                }
                0x11..=0x17 => c.1 += 1,
                // two bytes of another alphabet (P16)
                0x18 => {
                    let u = (c.u8() as u32) << 8 | c.u8() as u32;
                    self.put(char::from_u32(u).filter(|c| !c.is_control()).unwrap_or(' '))
                }
                0x19..=0x1f => c.1 += 2,
                0x7f => self.put('♪'),
                0x20..=0x7e | 0xa0..=0xff => self.put(x as char),
                0x80..=0x87 => self.now = (x - 0x80) as usize,
                0x88..=0x8c => {
                    let m = c.u8();
                    for (_, w) in self.windows.iter_mut().enumerate().filter(|(i, _)| m >> i & 1 == 1) {
                        match x {
                            0x88 => {
                                w.rows.clear();
                                w.row = 0
                            }
                            0x89 => w.shown = true,
                            0x8a => w.shown = false,
                            0x8b => w.shown = !w.shown,
                            _ => *w = Window::default(),
                        }
                    }
                }
                0x8d => c.1 += 1,
                0x8f => self.windows = Default::default(),
                0x90 => c.1 += 2,
                0x91 => c.1 += 3,
                0x92 => {
                    let r = (c.u8() & 15) as usize;
                    c.1 += 1;
                    let w = &mut self.windows[self.now];
                    w.row = r;
                    if w.there {
                        w.rows.resize(w.rows.len().max(r + 1), String::new());
                    }
                }
                0x97 => c.1 += 4,
                0x98..=0x9f => {
                    let v = [(); 6].map(|_| c.u8());
                    if c.1 <= b.len() {
                        self.now = (x - 0x98) as usize;
                        let w = &mut self.windows[self.now];
                        let new = !w.there;
                        (w.there, w.shown, w.anchor, w.high) = (true, v[0] & 0x20 != 0, v[1] & 0x7f, (v[3] & 15) as usize + 1);
                        if new {
                            w.rows.clear();
                            w.row = 0;
                        }
                    }
                }
                _ => {}
            }
            if before.is_some_and(|b| b != self.seen()) {
                self.turns += 1
            }
        }
    }
    fn seen(&self) -> [bool; 8] {
        [0, 1, 2, 3, 4, 5, 6, 7].map(|i| self.windows[i].seen())
    }
}
/// The blocks of a packet with their services.
fn blocks(p: &[u8], mut f: impl FnMut(u8, &[u8])) {
    let mut at = 1;
    while let Some(h) = p.get(at) {
        let (mut service, n) = (h >> 5, (h & 31) as usize);
        at += 1;
        if service == 7 {
            service = p.get(at).map_or(0, |x| x & 0x3f);
            at += 1;
        }
        if service == 0 && n == 0 {
            break;
        }
        let Some(block) = p.get(at..(at + n).min(p.len())) else { break };
        f(service, block);
        at += n;
    }
}

// ------------------------------------------------------------------ what is sent
/// A block has so many bytes at most.
const BLOCK: usize = 31;
/// Bytes of what shows a caption: the one before is taken away.
pub const SHOW: usize = 4;
fn letter(c: char) -> Vec<u8> {
    match c {
        '\0' => vec![b' '],
        '♪' => vec![0x7f],
        ' '..='~' => vec![c as u8],
        '\u{a0}'..='ÿ' => vec![c as u8],
        _ => G2.iter().find(|g| g.1 == c).map_or_else(|| stand_in(c), |g| vec![0x10, g.0]),
    }
}
/// Letters of line 21 that CEA-708 has not.
fn stand_in(c: char) -> Vec<u8> {
    match c {
        '—' => vec![b'-'],
        '┌' | '┐' | '└' | '┘' => vec![b'+'],
        _ => vec![b'_'],
    }
}
/// Colours have four steps.
fn colour(n: u8) -> u8 {
    COLOURS[n as usize % 7].iter().fold(0, |v, c| v << 2 | if *c > 127 { 2 } else { 0 })
}
/// A caption in a window that is not seen yet, in pieces that are not parted.
fn load(c: &Caption, window: u8) -> Vec<Vec<u8>> {
    let (first, last) = (c.rows.iter().map(|r| r.row).min().unwrap_or(0), c.rows.iter().map(|r| r.row).max().unwrap_or(0));
    let (left, right) = (c.rows.iter().map(|r| r.col).min().unwrap_or(0), c.rows.iter().map(|r| r.col + r.cells.len()).max().unwrap_or(1));
    let percent = |n: usize, of: usize| (n * 100 / of).min(99) as u8;
    // it hangs at its upper left corner where it is in the upper half, else at its lower one, in percent of the area that every screen shows
    let top = first < ROWS / 2;
    let (point, y) = if top { (0u8, percent(first, ROWS)) } else { (6, percent(last + 1, ROWS)) };
    // rows and columns are locked; window style 1 and pen style 1 (letters of one width on black, from the left)
    let (high, wide) = (last - first + 1, right - left);
    let mut v = vec![vec![0x98 + window, 0x18, 0x80 | y, percent(left, COLS), point << 4 | (high - 1) as u8 & 15, (wide.max(1) - 1) as u8 & 63, 1 << 3 | 1]];
    let mut now = Cell::EMPTY.look();
    for (k, r) in c.rows.iter().enumerate() {
        if k > 0 || r.col > left {
            v.push(vec![0x92, (r.row - first) as u8 & 15, (r.col - left) as u8 & 63]);
        }
        for x in &r.cells {
            if !x.blank() && x.look() != now {
                let (c, italic, underline) = x.look();
                if (italic, underline) != (now.1, now.2) {
                    // text of dialogue, of the standard size, on its line; no edge, the default font
                    v.push(vec![0x90, 0x05, (italic as u8) << 7 | (underline as u8) << 6]);
                }
                if c != now.0 {
                    v.push(vec![0x91, colour(c), 0, 0]);
                }
                now = x.look();
            }
            v.push(letter(x.c));
        }
    }
    // the end of a text
    v.push(vec![0x03]);
    v
}
/// Frames after which a caption that finds no place is given up.
const PATIENCE: i64 = 600;
/// The blocks of a service by frames. `room`: the bytes that a frame has for this service beside the command that shows a caption; none is longer than a block.
pub fn send(v: &[Caption], room: &dyn Fn(i64) -> usize) -> (BTreeMap<i64, Vec<u8>>, Told) {
    let (mut out, mut told): (BTreeMap<i64, Vec<u8>>, Told) = (BTreeMap::new(), Told::default());
    let room = |f: i64| room(f).min(BLOCK - SHOW);
    let used = |out: &BTreeMap<i64, Vec<u8>>, f: i64| out.get(&f).map_or(0, Vec::len);
    let (mut since, mut seen, mut window) = (0i64, None::<i64>, 0u8);
    for (i, c) in v.iter().enumerate() {
        if c.to <= c.from || c.rows.is_empty() {
            continue;
        }
        let pieces = load(c, window);
        // one is shown while the next is made in the other; the one before goes with it, or at its own time
        let show: [u8; SHOW] = [0x8c, 1 << (window ^ 1), 0x89, 1 << window];
        let gone = seen.filter(|e| *e < c.from);
        if let Some(e) = gone {
            out.entry(e).or_default().extend([0x8c, 1 << (window ^ 1)]);
        }
        // from the frame before it backwards, as late as it can be, with what else lies there
        let mut plan: BTreeMap<i64, Vec<&Vec<u8>>> = BTreeMap::new();
        let (mut f, mut left) = (c.from, 0);
        for p in pieces.iter().rev() {
            while left < p.len() {
                f -= 1;
                // (room for a window that goes in that frame)
                left = if f < since { usize::MAX } else { room(f).saturating_sub(used(&out, f)) };
            }
            plan.entry(f).or_default().push(p);
            left -= p.len();
        }
        let mut begin = c.from;
        if f < since {
            plan.clear();
            let (mut f, mut left) = (since, room(since).saturating_sub(used(&out, since)));
            for p in &pieces {
                while left < p.len() && f < since + PATIENCE {
                    f += 1;
                    left = room(f).saturating_sub(used(&out, f));
                }
                if left < p.len() {
                    break;
                }
                plan.entry(f).or_default().insert(0, p);
                left -= p.len();
            }
            begin = if f < since + PATIENCE { (f + 1).max(c.from) } else { c.to };
        }
        if begin >= c.to {
            told.gone.push(i);
            continue;
        }
        if begin > c.from {
            told.late.push((i, begin - c.from));
        }
        for (f, p) in plan {
            out.entry(f).or_default().extend(p.into_iter().rev().flatten());
        }
        out.entry(begin).or_default().extend(show);
        (since, seen, window) = (begin, Some(c.to), window ^ 1);
    }
    if let Some(e) = seen {
        out.entry(e).or_default().extend([0x8c, 1 << (window ^ 1)]);
    }
    (out, told)
}
/// Packets of blocks: a header with a number that goes on, the blocks of the services, an even number of bytes.
pub fn packet(number: i64, blocks: &[(u8, &[u8])]) -> Vec<u8> {
    let mut v = vec![0];
    for (s, b) in blocks.iter().filter(|b| !b.1.is_empty()) {
        v.push(s << 5 | (b.len().min(BLOCK)) as u8);
        v.extend(&b[..b.len().min(BLOCK)]);
    }
    if !v.len().is_multiple_of(2) {
        v.push(0);
    }
    v[0] = ((number & 3) as u8) << 6 | (v.len() / 2) as u8 & 63;
    v
}
