//! EBU STL (Tech 3264): a 1024 byte header (Table 1) and 128 byte text blocks (Table 2).
use super::parts::{Look, Rich, pieces, report_runs};
use super::{CARRIED_ANYWAY, Cue, CueList, report_speakers, report_style, set, set_f, value};
use crate::clock::{Clock, can_drop, day};
use crate::notes::Notes;
use pn_base::*;
use std::collections::BTreeMap;

const HEADER: usize = 1024;
const BLOCK: usize = 128;

/// `drop`: where it counts 29.97 it leaves out numbers (the format does not say it).
pub(super) fn read(b: &[u8], rate: Option<FrameRate>, drop: bool, list: &mut CueList, notes: &mut Notes) -> Result<()> {
    ensure!(b.len() >= HEADER + BLOCK && &b[3..6] == b"STL", "not an EBU STL file");
    list.rate = match &b[6..8] {
        b"25" => FrameRate::new(25, 1),
        b"30" => rate.filter(|r| can_drop(*r)).map_or(FrameRate::new(30, 1), |_| FrameRate::new(30000, 1001)),
        b"24" => FrameRate::new(24, 1),
        f => bail!("unknown STL frame rate '{}'", String::from_utf8_lossy(f)),
    };
    let table = Table::of(&b[12..14])?;
    list.title = table.text(&b[16..48], notes).trim().to_string();
    list.language = language(&b[14..16]).into();
    let rows = digits(&b[253..255]).filter(|r| *r > 0).unwrap_or(23);
    list.drop = drop && can_drop(list.rate);
    let code = Clock::new(list.rate, list.drop, 0);
    // in-cues count from the start of programme; where that says nothing they may be those of the timeline
    let start = timecode_text(&b[256..264], code).unwrap_or_default();
    list.labels = (start == Time::ZERO).then_some((code.rate, code.drop));
    let whole = code.rate.from_frame(day(code.rate, code.drop));
    let mut parts: BTreeMap<(u8, u16), Vec<&[u8]>> = BTreeMap::new();
    for block in b[HEADER..].chunks(BLOCK) {
        if block.len() < BLOCK {
            notes.dropped("a truncated block at the end", "");
            break;
        }
        // comments and user data are not captions
        if block[15] == 1 || block[3] == 0xFE {
            continue;
        }
        parts.entry((block[0], u16::from_le_bytes([block[1], block[2]]))).or_default().push(block);
    }
    for ((_, number), blocks) in parts {
        let first = blocks[0];
        let at = format!("subtitle {number}");
        let (Some(a), Some(z)) = (timecode(&first[5..9], code), timecode(&first[9..13], code)) else {
            notes.dropped("captions with timecodes that do not exist", &at);
            continue;
        };
        // (a programme goes on over midnight, where its numbers begin again)
        let after = |t: Time, from: Time| if from - t > whole / 2 { t + whole } else { t };
        let a = after(a, start);
        let z = after(z, a);
        let base = if a >= start { start } else { Time::ZERO };
        if z <= a {
            notes.dropped("captions that end before they start", &at);
            continue;
        }
        let mut c = Cue { start: a - base, end: z - base, ..Default::default() };
        let field: Vec<u8> = blocks.iter().flat_map(|b| &b[16..]).copied().collect();
        let mut rich = Rich::default();
        decode(&field, &table, &mut rich, &at, notes);
        rich.finish(&mut c);
        match first[14] {
            1 => set_f(&mut c.style, "align", 0.0),
            3 => set_f(&mut c.style, "align", 2.0),
            _ => {}
        }
        // rows count from the top; the lower half is where captions are anyway
        let rows = rows.max(1) as f32;
        let row = first[13] as f32 / rows;
        let last = first[13] as f32 + field.iter().filter(|b| **b == 0x8A).count() as f32;
        if row > 0.0 && row < 0.5 {
            set_f(&mut c.style, "valign", 0.0);
            set(&mut c.style, "position", [0.5, row.max(0.07), 0.0, 0.0]);
        } else if row > 0.0 && last + 3.0 < rows {
            set(&mut c.style, "position", [0.5, last / rows, 0.0, 0.0]);
        }
        if c.text.trim().is_empty() {
            notes.dropped("captions without text", &at);
            continue;
        }
        list.cues.push(c);
    }
    Ok(())
}
fn digits(b: &[u8]) -> Option<u32> {
    std::str::from_utf8(b).ok()?.trim().parse().ok()
}
/// Binary hours, minutes, seconds, frames.
fn timecode(b: &[u8], code: Clock) -> Option<Time> {
    let [h, m, s, f] = [b[0], b[1], b[2], b[3]];
    crate::clock::parse_label(code.rate, &format!("{h}:{m}:{s}:{f}"), code.drop).filter(|_| h < 100).map(|n| code.rate.from_frame(n))
}
fn timecode_text(b: &[u8], code: Clock) -> Option<Time> {
    let v: Vec<u8> = b.chunks(2).filter_map(|c| digits(c).and_then(|n| u8::try_from(n).ok())).collect();
    (v.len() == 4).then(|| timecode(&v, code)).flatten()
}
fn language(b: &[u8]) -> &'static str {
    LANGUAGES.iter().find(|l| l.1 == b).map_or("", |l| l.0)
}
const LANGUAGES: [(&str, &[u8; 2]); 14] = [
    ("de", b"08"),
    ("en", b"09"),
    ("es", b"0A"),
    ("fr", b"0F"),
    ("it", b"15"),
    ("nl", b"1D"),
    ("nb", b"1E"),
    ("pl", b"20"),
    ("pt", b"21"),
    ("fi", b"27"),
    ("sv", b"28"),
    ("zh", b"75"),
    ("ja", b"69"),
    ("ru", b"57"),
];
fn decode(b: &[u8], table: &Table, rich: &mut Rich, at: &str, notes: &mut Notes) {
    let mut look = Look::default();
    let mut text: Vec<u8> = vec![];
    let flush = |text: &mut Vec<u8>, look: &Look, rich: &mut Rich, notes: &mut Notes| {
        let s = table.text(text, notes);
        // control codes take the place of a space
        let apart = s.starts_with(' ') && !rich.text.is_empty() && !rich.text.ends_with([' ', '\n']);
        let words = s.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
        rich.push(&if apart { format!(" {words}") } else { words }, look);
        text.clear();
    };
    for &c in b {
        match c {
            0x8F => break,
            0x20..=0x7F | 0xA0..=0xFF => text.push(c),
            _ => {
                let gap = text.last() == Some(&b' ') || !text.is_empty() && c < 0x20;
                flush(&mut text, &look, rich, notes);
                if gap && c != 0x8A && !rich.text.is_empty() && !rich.text.ends_with('\n') {
                    rich.text.push(' ');
                }
                match c {
                    0x80 => look.italic = true,
                    0x81 => look.italic = false,
                    0x82 => look.underline = true,
                    0x83 => look.underline = false,
                    0x8A if !rich.text.ends_with('\n') => rich.push("\n", &Look::default()),
                    0x00..=0x07 => {
                        let bit = |n: u8| if c & n != 0 { 1.0 } else { 0.0 };
                        look.color = (c != 7).then(|| [bit(1), bit(2), bit(4), 1.0]);
                    }
                    // boxes, heights and flashing of teletext
                    0x84 | 0x85 | 0x8A | 0x0A..=0x0D | 0x1C | 0x1D => {}
                    _ => notes.dropped("teletext control codes", at),
                }
            }
        }
    }
    flush(&mut text, &look, rich, notes);
}

// ---- writing
/// Letters of a row of teletext: 36 are left beside its control codes.
const WIDE: usize = 36;
const HIGH: usize = 23;
/// `clock`: what its time code shows at the beginning of the list; `keeps`: where it counts 29.97 it leaves out numbers.
pub(super) fn write(list: &CueList, clock: Clock, keeps: bool, notes: &mut Notes) -> Result<Vec<u8>> {
    let white = |c: &[f32; 4]| c[0].min(c[1]).min(c[2]) > 0.9;
    let coloured = !white(&value(&list.style, "color")) || list.cues.iter().any(|c| !white(&value(&list.look(c), "color")) || c.runs.iter().any(|r| r.color.as_ref().is_some_and(|c| !white(c))));
    // colours are those of teletext, which slants nothing
    let carried: &[&str] = if coloured { &["align", "valign", "position", "color"] } else { &["align", "valign", "position", "italic", "color"] };
    report_style(list, &[carried, &CARRIED_ANYWAY].concat(), notes);
    report_runs(list, if coloured { &["color"] } else { &["italic", "underline", "color"] }, notes);
    report_speakers(list, notes);
    let nominal = list.rate.nominal();
    let rate = match nominal % 30 {
        0 if nominal == 30 || !list.rate.is_ntsc() => FrameRate::new(if list.rate.is_ntsc() { 30000 } else { 30 }, if list.rate.is_ntsc() { 1001 } else { 1 }),
        0 => FrameRate::new(30000, 1001),
        _ => FrameRate::new(25, 1),
    };
    if nominal % 25 != 0 && nominal % 30 != 0 {
        notes.approximated("times: written in 25 frames a second", "");
    }
    let table = Table::for_text(list);
    let clock = clock.counted(rate, keeps);
    let label = |t: Time| {
        let mut f = [0u8; 4];
        clock.label(rate.to_frame_round(t).max(0)).split([':', ';']).zip(&mut f).for_each(|(s, f)| *f = s.parse().unwrap_or(0));
        f
    };
    let (mut blocks, mut widest, mut number): (Vec<u8>, usize, u16) = (vec![], 0, 0);
    for c in &list.cues {
        let look = list.look(c);
        let mut lines: Vec<Vec<(Look, String)>> = vec![vec![]];
        for (t, r) in pieces(c) {
            let own = Look {
                italic: r.italic.unwrap_or(value(&look, "italic")[0] > 0.5) && !coloured,
                underline: r.underline == Some(true) && !coloured,
                color: Some(r.color.unwrap_or(value(&look, "color"))).filter(|_| coloured),
                ..Default::default()
            };
            for (i, l) in t.split('\n').enumerate() {
                if i > 0 {
                    lines.push(vec![]);
                }
                if let Some(x) = lines.last_mut().filter(|_| !l.is_empty()) {
                    x.push((own.clone(), l.into()));
                }
            }
        }
        lines.retain(|l| l.iter().any(|x| !x.1.trim().is_empty()));
        if lines.is_empty() {
            continue;
        }
        let mut field: Vec<u8> = vec![];
        let mut on = Look::default();
        for (i, l) in lines.iter().enumerate() {
            let letters: usize = l.iter().map(|x| x.1.chars().count()).sum();
            widest = widest.max(letters);
            if coloured && letters > WIDE {
                notes.approximated("lines of more than 36 letters: teletext cuts them", c.start.clock());
            }
            // (rows of double height take two)
            field.extend(std::iter::repeat_n(0x8A, if i == 0 { 0 } else { 1 + coloured as usize }));
            for (k, (look, t)) in l.iter().enumerate() {
                if coloured {
                    let bit = |v: f32, n: u8| if v > 0.5 { n } else { 0 };
                    let k0 = look.color.map_or(7, |c| bit(c[0], 1) | bit(c[1], 2) | bit(c[2], 4));
                    // double height and the box begin with the row; a colour takes the place of a space
                    let k0 = if k0 == 0 { 7 } else { k0 };
                    if k == 0 {
                        field.extend([0x0D, k0, 0x0B, 0x0B]);
                    } else {
                        if field.last() == Some(&b' ') {
                            field.pop();
                        }
                        field.push(k0);
                    }
                } else {
                    for (want, is, code) in [(look.italic, &mut on.italic, 0x80), (look.underline, &mut on.underline, 0x82)] {
                        if want != *is {
                            field.push(code + (!want) as u8);
                            *is = want;
                        }
                    }
                }
                let t = if coloured && k > 0 { t.trim_start() } else { t };
                table.bytes(t, &mut field, c.start, notes);
            }
            if coloured {
                field.extend([0x0A, 0x0A]);
            }
        }
        for (is, code) in [(on.italic, 0x81), (on.underline, 0x83)] {
            if is {
                field.push(code);
            }
        }
        // the last block ends with the code for what is not used
        let parts: Vec<&[u8]> = field.chunks(112).collect();
        let spare = field.len().is_multiple_of(112);
        let high = lines.len() * (1 + coloured as usize);
        let p = value(&look, "position");
        let first = match value(&look, "valign")[0] as u8 {
            0 => ((p[1] * HIGH as f32).round() as usize).max(1),
            1 => ((p[1] * HIGH as f32).round() as usize).saturating_sub(high / 2).max(1),
            _ if p[1] >= 0.9 => HIGH - high.min(HIGH - 1),
            _ => (((p[1] * HIGH as f32).round() as usize + 1 + coloured as usize).saturating_sub(high)).max(1),
        };
        let justify = match value(&look, "align")[0] as u8 {
            0 | 3 => 1,
            2 => 3,
            _ => 2,
        };
        let many = parts.len() + spare as usize;
        ensure!(many <= 0xF0, "the caption at {} is too long for STL", c.start.clock());
        for k in 0..many {
            let mut t = [0x8Fu8; 128];
            t[0] = 0;
            t[1..3].copy_from_slice(&number.to_le_bytes());
            t[3] = if k + 1 == many { 0xFF } else { k as u8 };
            t[4] = 0;
            t[5..9].copy_from_slice(&label(c.start));
            t[9..13].copy_from_slice(&label(c.end));
            (t[13], t[14], t[15]) = (first.min(HIGH) as u8, justify, 0);
            if let Some(x) = parts.get(k) {
                t[16..16 + x.len()].copy_from_slice(x);
            }
            blocks.extend(t);
        }
        number = number.checked_add(1).context("STL holds 65,535 captions")?;
    }
    ensure!(!blocks.is_empty(), "there is no caption to write");
    let mut h = vec![b' '; HEADER];
    let mut put = |at: usize, n: usize, s: &str| {
        let s: Vec<u8> = s.chars().map(|c| if c.is_ascii() && !c.is_control() { c as u8 } else { b'?' }).take(n).collect();
        h[at..at + s.len()].copy_from_slice(&s);
    };
    let digits = |c: [u8; 4]| c.iter().map(|v| format!("{v:02}")).collect::<String>();
    let language = list.language.split('-').next().unwrap_or("");
    put(0, 3, "850");
    put(3, 8, if rate.nominal() == 25 { "STL25.01" } else { "STL30.01" });
    put(11, 1, if coloured { "1" } else { "0" });
    put(12, 2, table.code());
    put(14, 2, LANGUAGES.iter().find(|l| l.0 == language).and_then(|l| std::str::from_utf8(l.1).ok()).unwrap_or("00"));
    put(16, 32, &list.title);
    // (dates and names are nobody's: the same list is the same file)
    put(236, 2, "00");
    put(238, 5, &format!("{:05}", blocks.len() / BLOCK));
    put(243, 5, &format!("{number:05}"));
    put(248, 3, "001");
    put(251, 2, &format!("{:02}", if coloured { 40 } else { widest.clamp(1, 99) }));
    put(253, 2, &HIGH.to_string());
    put(255, 1, "1");
    put(256, 8, &digits(label(Time::ZERO)));
    put(264, 8, &digits([blocks[5], blocks[6], blocks[7], blocks[8]]));
    put(272, 2, "11");
    h.extend(blocks);
    Ok(h)
}

// ---- character code tables
#[derive(Copy, Clone, Debug, PartialEq)]
enum Table {
    Latin,
    Cyrillic,
    Arabic,
    Greek,
    Hebrew,
}
impl Table {
    fn of(code: &[u8]) -> Result<Table> {
        Ok(match code {
            b"00" | b"  " => Table::Latin,
            b"01" => Table::Cyrillic,
            b"02" => Table::Arabic,
            b"03" => Table::Greek,
            b"04" => Table::Hebrew,
            c => bail!("unknown STL character table '{}'", String::from_utf8_lossy(c)),
        })
    }
    fn code(self) -> &'static str {
        match self {
            Table::Latin => "00",
            Table::Cyrillic => "01",
            Table::Arabic => "02",
            Table::Greek => "03",
            Table::Hebrew => "04",
        }
    }
    /// The table that has the most of the letters.
    fn for_text(list: &CueList) -> Table {
        let letters = |t: Table| {
            let has = t.upper();
            list.cues.iter().flat_map(|c| c.text.chars()).filter(|c| !c.is_ascii() && has.iter().any(|h| h.1.chars().eq([*c]))).count()
        };
        [Table::Latin, Table::Cyrillic, Table::Arabic, Table::Greek, Table::Hebrew].into_iter().rev().max_by_key(|t| letters(*t)).unwrap_or(Table::Latin)
    }
    /// What the codes above ASCII mean, as they are read; letters with an accent are two.
    fn upper(self) -> Vec<(Vec<u8>, String)> {
        let mut quiet = Notes::default();
        let mut v: Vec<(Vec<u8>, String)> = (0xA0..=0xFFu8).map(|b| (vec![b], self.text(&[b], &mut quiet))).filter(|x| !x.1.is_empty()).collect();
        if self == Table::Latin {
            v.push((vec![0x24], "¤".into()));
            v.extend(COMPOSED.iter().flat_map(|(a, from, to)| from.bytes().zip(to.chars()).map(|(f, t)| (vec![*a, f], t.to_string()))));
        }
        v
    }
    fn bytes(self, t: &str, out: &mut Vec<u8>, at: Time, notes: &mut Notes) {
        let has = self.upper();
        for c in t.chars() {
            let other = match c {
                '…' => "...",
                '–' => "-",
                '—' if self != Table::Latin => "-",
                '’' | '‘' if self != Table::Latin => "'",
                '“' | '”' | '„' => "\"",
                _ => "",
            };
            match has.iter().find(|h| h.1.chars().eq([c])) {
                _ if matches!(c, ' '..='~') && !(self == Table::Latin && c == '$') => out.push(c as u8),
                Some(h) => out.extend(&h.0),
                None if !other.is_empty() => out.extend(other.bytes()),
                None => notes.dropped("letters that the STL table does not have", format!("{}: {c}", at.clock())),
            }
        }
    }
    fn text(self, b: &[u8], notes: &mut Notes) -> String {
        let mut out = String::new();
        let mut accent = None;
        for &c in b {
            let ch = match (self, c) {
                (Table::Latin, 0x24) => Some('¤'),
                (_, 0x20..=0x7E) => Some(c as char),
                (_, 0xA0) => Some('\u{a0}'),
                (Table::Latin, 0xC1..=0xCF) => {
                    accent = Some(c);
                    continue;
                }
                (Table::Latin, _) => latin(c),
                // ISO 8859-5, -6, -7, -8
                (Table::Cyrillic, 0xAD) => Some('\u{ad}'),
                (Table::Cyrillic, 0xF0) => Some('№'),
                (Table::Cyrillic, 0xFD) => Some('§'),
                (Table::Cyrillic, 0xA1..=0xFF) => char::from_u32(c as u32 - 0xA0 + 0x400),
                (Table::Arabic, 0xAC | 0xBB | 0xBF | 0xC1..=0xDA | 0xE0..=0xF2) => char::from_u32(c as u32 - 0xA0 + 0x600),
                (Table::Greek, 0xA1) => Some('\u{2018}'),
                (Table::Greek, 0xA2) => Some('\u{2019}'),
                (Table::Greek, 0xA3 | 0xA6..=0xA9 | 0xAB..=0xAD | 0xB0..=0xB3 | 0xB7 | 0xBB | 0xBD) => char::from_u32(c as u32),
                (Table::Greek, 0xB4..=0xFE) => char::from_u32(c as u32 - 0xA0 + 0x370),
                (Table::Hebrew, 0xE0..=0xFA) => char::from_u32(c as u32 - 0xE0 + 0x5D0),
                (Table::Hebrew, 0xA2..=0xBE) => char::from_u32(c as u32),
                _ => None,
            };
            let Some(ch) = ch else {
                notes.dropped("characters that the STL table does not define", format!("0x{c:02X}"));
                continue;
            };
            match accent.take() {
                Some(a) => accented(a, ch, &mut out),
                None => out.push(ch),
            }
        }
        out
    }
}
/// The upper half of ISO 6937 without the accents.
fn latin(c: u8) -> Option<char> {
    const A0: [char; 32] = [
        '\u{a0}', '¡', '¢', '£', '$', '¥', '#', '§', '¤', '‘', '“', '«', '←', '↑', '→', '↓', '°', '±', '²', '³', '×', 'µ', '¶', '·', '÷',
        '’', '”', '»', '¼', '½', '¾', '¿',
    ];
    const D0: [char; 48] = [
        '―', '¹', '®', '©', '™', '♪', '¬', '¦', '\0', '\0', '\0', '\0', '⅛', '⅜', '⅝', '⅞', 'Ω', 'Æ', 'Đ', 'ª', 'Ħ', '\0', 'Ĳ', 'Ŀ', 'Ł',
        'Ø', 'Œ', 'º', 'Þ', 'Ŧ', 'Ŋ', 'ŉ', 'ĸ', 'æ', 'đ', 'ð', 'ħ', 'ı', 'ĳ', 'ŀ', 'ł', 'ø', 'œ', 'ß', 'þ', 'ŧ', 'ŋ', '\u{ad}',
    ];
    match c {
        0xA0..=0xBF => Some(A0[c as usize - 0xA0]),
        0xD0..=0xFF => Some(D0[c as usize - 0xD0]).filter(|c| *c != '\0'),
        _ => None,
    }
}
const MARKS: [char; 15] = [
    '\u{300}', '\u{301}', '\u{302}', '\u{303}', '\u{304}', '\u{306}', '\u{307}', '\u{308}', '\u{308}', '\u{30a}', '\u{327}', '\u{332}',
    '\u{30b}', '\u{328}', '\u{30c}',
];
const COMPOSED: [(u8, &str, &str); 14] = [
    (0xC1, "AEIOUaeiou", "ÀÈÌÒÙàèìòù"),
    (0xC2, "ACEILNORSUYZacegilnorsuyz", "ÁĆÉÍĹŃÓŔŚÚÝŹáćéģíĺńóŕśúýź"),
    (0xC3, "ACEGHIJOSUWYaceghijosuwy", "ÂĈÊĜĤÎĴÔŜÛŴŶâĉêĝĥîĵôŝûŵŷ"),
    (0xC4, "AINOUainou", "ÃĨÑÕŨãĩñõũ"),
    (0xC5, "AEIOUaeiou", "ĀĒĪŌŪāēīōū"),
    (0xC6, "AGUagu", "ĂĞŬăğŭ"),
    (0xC7, "CEGIZcegz", "ĊĖĠİŻċėġż"),
    (0xC8, "AEIOUYaeiouy", "ÄËÏÖÜŸäëïöüÿ"),
    (0xC9, "AEIOUYaeiouy", "ÄËÏÖÜŸäëïöüÿ"),
    (0xCA, "AUau", "ÅŮåů"),
    (0xCB, "CGKLNRSTcklnrst", "ÇĢĶĻŅŖŞŢçķļņŗşţ"),
    (0xCD, "OUou", "ŐŰőű"),
    (0xCE, "AEIUaeiu", "ĄĘĮŲąęįų"),
    (0xCF, "CDELNRSTZcdelnrstz", "ČĎĚĽŇŘŠŤŽčďěľňřšťž"),
];
/// An accent stands before its letter. Composed where Unicode has the letter, combining otherwise.
fn accented(accent: u8, c: char, out: &mut String) {
    let composed = COMPOSED.iter().find(|x| x.0 == accent).and_then(|(_, from, to)| to.chars().nth(from.chars().position(|f| f == c)?));
    match composed {
        Some(ch) => out.push(ch),
        None => {
            out.push(c);
            out.push(MARKS[accent as usize - 0xC1]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tables() {
        let mut n = Notes::default();
        assert_eq!(Table::Latin.text(b"\xC2e\xC1a \xC8u\xCBc \xFB \xCFz\xC2x \xA4\x24", &mut n), "éà üç ß žx\u{301} $¤");
        assert_eq!(Table::Cyrillic.text(b"\xBF\xE0\xD8\xD2\xD5\xE2", &mut n), "Привет");
        assert_eq!(Table::Greek.text(b"\xC1\xE2\xE3", &mut n), "Αβγ");
        assert_eq!(Table::Hebrew.text(b"\xF9\xEC\xE5\xED", &mut n), "שלום");
        assert!(n.into_vec().is_empty());
        for (accent, from, to) in COMPOSED {
            assert_eq!(from.chars().count(), to.chars().count(), "0x{accent:02X}");
        }
    }
}
