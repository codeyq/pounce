//! EBU STL (Tech 3264), read only: a 1024 byte header and 128 byte text blocks.
use super::rich::{Look, Rich};
use super::{Cue, CueList, set, set_f};
use crate::notes::Notes;
use pn_base::*;
use std::collections::BTreeMap;

const HEADER: usize = 1024;
const BLOCK: usize = 128;

pub(super) fn read(b: &[u8], list: &mut CueList, notes: &mut Notes) -> Result<()> {
    ensure!(b.len() >= HEADER + BLOCK && &b[3..6] == b"STL", "not an EBU STL file");
    list.rate = match &b[6..8] {
        b"25" => FrameRate::new(25, 1),
        b"30" => FrameRate::new(30, 1),
        b"24" => FrameRate::new(24, 1),
        f => bail!("unknown STL frame rate '{}'", String::from_utf8_lossy(f)),
    };
    let table = Table::of(&b[12..14])?;
    list.title = table.text(&b[16..48], notes).trim().to_string();
    list.language = language(&b[14..16]).into();
    let rows = digits(&b[253..255]).filter(|r| *r > 0).unwrap_or(23);
    // in-cues count from the start of programme
    let start = timecode_text(&b[256..264], list.rate).unwrap_or_default();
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
        let (Some(a), Some(z)) = (timecode(&first[5..9], list.rate), timecode(&first[9..13], list.rate)) else {
            notes.dropped("captions with timecodes that do not exist", &at);
            continue;
        };
        let base = if a >= start { start } else { Time::ZERO };
        if z <= a {
            notes.dropped("captions that end before they start", &at);
            continue;
        }
        let mut c = Cue { start: a - base, end: z - base, ..Default::default() };
        let field: Vec<u8> = blocks.iter().flat_map(|b| &b[16..]).copied().collect();
        let mut rich = Rich::default();
        decode(&field, &table, &mut rich, &at, notes);
        c.text = rich.finish(&mut c.style, &at, notes);
        match first[14] {
            1 => set_f(&mut c.style, "align", 0.0),
            3 => set_f(&mut c.style, "align", 2.0),
            _ => {}
        }
        // rows count from the top; the lower half is where captions are anyway
        let row = first[13] as f32 / rows.max(1) as f32;
        if row > 0.0 && row < 0.5 {
            set_f(&mut c.style, "valign", 0.0);
            set(&mut c.style, "position", [0.5, row.max(0.07), 0.0, 0.0]);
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
fn timecode(b: &[u8], rate: FrameRate) -> Option<Time> {
    let [h, m, s, f] = [b[0], b[1], b[2], b[3]].map(i64::from);
    let sane = h < 100 && m < 60 && s < 60 && f < rate.nominal();
    sane.then(|| rate.from_frame((h * 3600 + m * 60 + s) * rate.nominal() + f))
}
fn timecode_text(b: &[u8], rate: FrameRate) -> Option<Time> {
    let v: Vec<u8> = b.chunks(2).filter_map(|c| digits(c).and_then(|n| u8::try_from(n).ok())).collect();
    (v.len() == 4).then(|| timecode(&v, rate)).flatten()
}
fn language(b: &[u8]) -> &'static str {
    match b {
        b"08" => "de",
        b"09" => "en",
        b"0A" => "es",
        b"0F" => "fr",
        b"15" => "it",
        b"1D" => "nl",
        b"1E" => "nb",
        b"20" => "pl",
        b"21" => "pt",
        b"27" => "fi",
        b"28" => "sv",
        b"75" => "zh",
        b"69" => "ja",
        b"57" => "ru",
        _ => "",
    }
}
fn decode(b: &[u8], table: &Table, rich: &mut Rich, at: &str, notes: &mut Notes) {
    let mut look = Look::default();
    let mut text: Vec<u8> = vec![];
    let flush = |text: &mut Vec<u8>, look: &Look, rich: &mut Rich, notes: &mut Notes| {
        let s = table.text(text, notes);
        // control codes take the place of a space
        rich.push(&s.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "), look);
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

// ---- character code tables
#[derive(Copy, Clone, PartialEq)]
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
