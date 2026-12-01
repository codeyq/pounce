//! Closed captions in ancillary data (SMPTE ST 436 in MXF): caption distribution packets (ST 334-2) and line 21 itself (ST 334-1), with CEA-608 (channel
//! CC1) and CEA-708 (service 1) decoded into what stands on the screen, and when.
use crate::bytes::*;
use crate::texts::Cue;
use crate::*;

/// Packets of one frame that are looked at, and bytes of one of them.
const MOST_PACKETS: u16 = 256;
const MOST_BYTES: usize = 1 << 16;
/// Frames in which a stream of captions has to show itself.
const LOOK: usize = 3000;

/// A pair of bytes: field 1 or 2 of line 21 (0, 1), or of a packet of 708 (2 data, 3 its beginning).
type Pair = (u8, u8, u8);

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
/// What a frame says in captions.
fn pairs(d: &[u8], out: &mut Vec<Pair>) {
    packets(d, |did, sdid, v| match (did, sdid) {
        (0x61, 1) => cdp(v, out),
        (0x61, 2) if v.len() >= 3 => out.push((if v[0] & 0x80 != 0 { 0 } else { 1 }, v[1], v[2])),
        _ => {}
    })
}
fn cdp(d: &[u8], out: &mut Vec<Pair>) {
    if d.len() < 7 || d[..2] != [0x96, 0x69] {
        return;
    }
    let end = (d[2] as usize).min(d.len());
    let mut p = 7;
    while p + 2 <= end {
        match d[p] {
            0x71 => p += 5,
            0x72 => {
                let n = (d[p + 1] & 31) as usize;
                for t in d.get(p + 2..(p + 2 + n * 3).min(d.len())).unwrap_or(&[]).as_chunks::<3>().0 {
                    // marker bits and "valid"
                    if t[0] & 4 != 0 {
                        out.push((t[0] & 3, t[1], t[2]));
                    }
                }
                p += 2 + n * 3;
            }
            0x73 => p += 2 + (d[p + 1] & 15) as usize * 7,
            _ => return,
        }
    }
}
/// What stands on the screen, as cues: text that is added to a line goes on in the same one.
#[derive(Default)]
struct Screen { since: Time, text: String, out: Vec<Cue> }
impl Screen {
    fn show(&mut self, at: Time, text: String) {
        if text == self.text {
            return;
        }
        if self.text.is_empty() || !text.starts_with(&self.text) {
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
// ------------------------------------------------------------------ 608
const ROWS: usize = 15;
const COLS: usize = 32;
type Page = [[char; COLS]; ROWS];
const EMPTY: Page = [['\0'; COLS]; ROWS];
#[derive(Copy, Clone, PartialEq)]
enum Mode { None, PopOn, RollUp(usize), PaintOn }
struct Line21 { mode: Mode, shown: Page, hidden: Page, row: usize, col: usize, last: (u8, u8), mine: bool }
impl Default for Line21 {
    fn default() -> Self { Line21 { mode: Mode::None, shown: EMPTY, hidden: EMPTY, row: ROWS - 1, col: 0, last: (0, 0), mine: false } }
}
const BASIC: &[(u8, char)] = &[(0x27, '’'), (0x2a, 'á'), (0x5c, 'é'), (0x5e, 'í'), (0x5f, 'ó'), (0x60, 'ú'), (0x7b, 'ç'), (0x7c, '÷'), (0x7d, 'Ñ'), (0x7e, 'ñ'), (0x7f, '█')];
const SPECIAL: &str = "®°½¿™¢£♪à èâêîôû";
const EXTENDED: [&str; 2] = ["ÁÉÓÚÜü‘¡*'—©℠•“”ÀÂÇÈÊËëÎÏïÔÙùÛ«»", "ÃãÍÌìÒòÕõ{}\\^_|~ÄäÖöß¥¤│ÅåØø┌┐└┘"];
fn text(p: &Page) -> String {
    let rows = p.iter().filter(|r| r.iter().any(|c| *c != '\0' && *c != ' '));
    rows.map(|r| r.iter().map(|c| if *c == '\0' { ' ' } else { *c }).collect::<String>().trim().to_string()).collect::<Vec<_>>().join("\n")
}
impl Line21 {
    fn page(&mut self) -> &mut Page { if self.mode == Mode::PopOn { &mut self.hidden } else { &mut self.shown } }
    fn put(&mut self, c: char) {
        if self.mode == Mode::None {
            return;
        }
        let (r, k) = (self.row, self.col.min(COLS - 1));
        self.page()[r][k] = c;
        self.col = (self.col + 1).min(COLS);
    }
    fn back(&mut self) {
        self.col = self.col.saturating_sub(1);
        let (r, k) = (self.row, self.col.min(COLS - 1));
        if self.mode != Mode::None {
            self.page()[r][k] = '\0';
        }
    }
    fn feed(&mut self, a: u8, b: u8) {
        let (a, b) = (a & 0x7f, b & 0x7f);
        if a == 0 && b == 0 {
            return;
        }
        if (0x10..0x20).contains(&a) {
            // commands come twice
            if std::mem::replace(&mut self.last, (a, b)) == (a, b) {
                self.last = (0, 0);
                return;
            }
            self.mine = a & 8 == 0;
            if self.mine {
                self.command(a, b);
            }
            return;
        }
        self.last = (0, 0);
        if !self.mine || a < 0x20 {
            return;
        }
        for x in [a, b].into_iter().filter(|x| *x >= 0x20) {
            let c = BASIC.iter().find(|y| y.0 == x).map_or(x as char, |y| y.1);
            self.put(c);
        }
    }
    fn command(&mut self, a: u8, b: u8) {
        match (a, b) {
            (0x14 | 0x15, 0x20..=0x2f) => match b {
                0x20 => self.mode = Mode::PopOn,
                0x21 => self.back(),
                0x24 => {
                    let (r, k) = (self.row, self.col.min(COLS));
                    if self.mode != Mode::None {
                        self.page()[r][k..].fill('\0');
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
                        self.shown[self.row] = ['\0'; COLS];
                        self.shown[..top].fill(['\0'; COLS]);
                        self.col = 0;
                    }
                }
                0x2e => self.hidden = EMPTY,
                0x2f => {
                    self.mode = Mode::PopOn;
                    std::mem::swap(&mut self.shown, &mut self.hidden);
                    self.hidden = EMPTY;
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
            (0x11, 0x20..=0x2f) => self.put(' '),
            (0x10..=0x17, 0x40..=0x7f) => {
                const FIRST: [usize; 8] = [11, 1, 3, 12, 14, 5, 7, 9];
                let row = FIRST[(a & 7) as usize] + (b & 0x20 != 0 && a & 7 != 0) as usize - 1;
                if let Mode::RollUp(n) = self.mode && row != self.row {
                    // the lines go along
                    let from = (self.row + 1).saturating_sub(n);
                    let lines: Vec<_> = self.shown[from..=self.row].to_vec();
                    self.shown = EMPTY;
                    for (k, l) in lines.iter().rev().enumerate().take(row + 1) {
                        self.shown[row - k] = *l;
                    }
                }
                (self.row, self.col) = (row, if b & 0x10 != 0 { (b & 0x0e) as usize * 2 } else { 0 });
            }
            _ => {}
        }
    }
}
// ------------------------------------------------------------------ 708
#[derive(Clone, Default)]
struct Window { there: bool, shown: bool, rows: Vec<String>, row: usize, high: usize, anchor: u8 }
#[derive(Default)]
struct Digital { packet: Vec<u8>, want: usize, windows: [Window; 8], now: usize }
const G2: &[(u8, char)] = &[(0x20, ' '), (0x21, ' '), (0x25, '…'), (0x2a, 'Š'), (0x2c, 'Œ'), (0x30, '█'), (0x31, '‘'), (0x32, '’'), (0x33, '“'), (0x34, '”'), (0x35, '•'), (0x39, '™'), (0x3a, 'š'), (0x3c, 'œ'), (0x3d, '℠'), (0x3f, 'Ÿ'), (0x76, '⅛'), (0x77, '⅜'), (0x78, '⅝'), (0x79, '⅞')];
impl Digital {
    fn text(&self) -> String {
        let mut w: Vec<&Window> = self.windows.iter().filter(|w| w.there && w.shown).collect();
        w.sort_by_key(|w| w.anchor);
        w.iter().flat_map(|w| w.rows.iter()).map(|r| r.trim()).filter(|r| !r.is_empty()).collect::<Vec<_>>().join("\n")
    }
    /// True when a packet is whole: what stands there may have changed.
    fn feed(&mut self, kind: u8, a: u8, b: u8) -> bool {
        if kind == 3 {
            self.packet.clear();
            self.want = match a & 0x3f { 0 => 128, n => n as usize * 2 };
        } else if self.packet.is_empty() {
            return false;
        }
        self.packet.extend([a, b]);
        if self.packet.len() < self.want {
            return false;
        }
        let p = std::mem::take(&mut self.packet);
        let mut at = 1;
        while let Some(h) = p.get(at..).and_then(|x| x.first()) {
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
            if service == 1 {
                self.block(block);
            }
            at += n;
        }
        true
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
        let mut c = Cur::new(b);
        while c.left() > 0 {
            let x = c.u8();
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
                        0x08..=0x0f => c.skip(1),
                        0x10..=0x17 => c.skip(2),
                        0x18..=0x1f => c.skip(3),
                        0x20..=0x7f => self.put(G2.iter().find(|g| g.0 == y).map_or('_', |g| g.1)),
                        0x80..=0x87 => c.skip(4),
                        0x88..=0x8f => c.skip(5),
                        _ => {}
                    }
                }
                0x11..=0x17 => c.skip(1),
                // two bytes of another alphabet (P16)
                0x18 => {
                    let u = c.u16();
                    self.put(char::from_u32(u as u32).filter(|c| !c.is_control()).unwrap_or(' '))
                }
                0x19..=0x1f => c.skip(2),
                0x7f => self.put('♪'),
                0x20..=0x7e => self.put(x as char),
                0xa0..=0xff => self.put(x as char),
                0x80..=0x87 => self.now = (x - 0x80) as usize,
                0x88..=0x8c => {
                    let m = c.u8();
                    for (i, w) in self.windows.iter_mut().enumerate().filter(|(i, _)| m >> i & 1 == 1) {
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
                        let _ = i;
                    }
                }
                0x8d => c.skip(1),
                0x8f => self.windows = Default::default(),
                0x90 => c.skip(2),
                0x91 => c.skip(3),
                0x92 => {
                    let r = (c.u8() & 15) as usize;
                    c.skip(1);
                    let w = &mut self.windows[self.now];
                    w.row = r;
                    if w.there {
                        w.rows.resize(w.rows.len().max(r + 1), String::new());
                    }
                }
                0x97 => c.skip(4),
                0x98..=0x9f => {
                    let v = c.take(6);
                    if v.len() == 6 {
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
        }
    }
}
// ------------------------------------------------------------------ streams
/// The kinds of captions that the ancillary data of a track hold.
pub fn kinds(c: &Container, t: &Track) -> Vec<&'static str> {
    let (mut v, mut p) = ([false; 2], vec![]);
    for x in t.samples.iter().take(LOOK) {
        p.clear();
        pairs(&c.reader.read_some(x.offset, (x.size as usize).min(MOST_BYTES)), &mut p);
        for (k, a, b) in &p {
            // filling is no caption
            if *k < 2 && (a & 0x7f, b & 0x7f) != (0, 0) {
                v[0] |= *k == 0
            } else if *k == 3 && a & 0x3f != 0 {
                v[1] = true
            }
        }
        if v == [true; 2] {
            break;
        }
    }
    ["cea-608", "cea-708"].into_iter().zip(v).filter(|x| x.1).map(|x| x.0).collect()
}
pub fn cues(c: &Container, t: &Track, digital: bool) -> Vec<Cue> {
    let sc = index::Scale::new(t.timescale);
    let (mut s, mut a, mut d, mut p) = (Screen::default(), Line21::default(), Digital::default(), vec![]);
    let mut end = Time::ZERO;
    for x in t.samples.iter() {
        let at = t.start + sc.time(x.pts);
        end = at + sc.time(x.dur as i64);
        p.clear();
        pairs(&c.reader.read_some(x.offset, (x.size as usize).min(MOST_BYTES)), &mut p);
        for (k, b0, b1) in &p {
            match (digital, k) {
                (false, 0) => {
                    a.feed(*b0, *b1);
                    s.show(at, text(&a.shown));
                }
                (true, 2 | 3) => {
                    if d.feed(*k, *b0, *b1) {
                        s.show(at, d.text());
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
    fn line21(pairs: &[(u8, u8)]) -> Line21 {
        let mut l = Line21::default();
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
        assert_eq!((text(&l.shown).as_str(), text(&l.hidden).as_str()), ("", "CaÓa"));
        let l = line21(&[v.clone(), vec![(0x94, 0x2f), (0x94, 0x2f)]].concat());
        assert_eq!((text(&l.shown).as_str(), text(&l.hidden).as_str()), ("CaÓa", ""));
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
        let mut d = Digital::default();
        let mut send = |d: &mut Digital, block: &[u8]| {
            let mut p = vec![0u8, 1 << 5 | block.len() as u8];
            p.extend(block);
            p.resize(p.len().next_multiple_of(2), 0);
            p[0] = (p.len() / 2) as u8;
            p.chunks(2).enumerate().map(|(i, c)| d.feed(if i == 0 { 3 } else { 2 }, c[0], c[1])).last().unwrap()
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
