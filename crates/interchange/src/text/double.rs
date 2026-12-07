//! Encodings of one and two bytes of Korea, Taiwan and Japan, and which of them (or GB18030) a text without a statement is in. The tables were generated with
//! Python's codecs `cp949`, `cp950` and `cp932`: the entry (lead − first lead) × 191 + (trail − 0x40) is the UTF-16 code unit, little endian, 0 = none.
use super::{Encoding, gb18030};
use pn_base::*;
use std::collections::{HashMap, HashSet};

const TRAILS: usize = 191;
static EUC_KR: &[u8; 125 * TRAILS * 2] = include_bytes!("euc_kr.bin");
static BIG5: &[u8; 89 * TRAILS * 2] = include_bytes!("big5.bin");
static SHIFT_JIS: &[u8; 60 * TRAILS * 2] = include_bytes!("shift_jis.bin");

fn pair(e: Encoding, lead: u8, trail: u8) -> Option<char> {
    let (table, row): (&[u8], usize) = match (e, lead) {
        (Encoding::EucKr, 0x81..=0xFD) => (EUC_KR, lead as usize - 0x81),
        (Encoding::Big5, 0xA1..=0xF9) => (BIG5, lead as usize - 0xA1),
        (Encoding::ShiftJis, 0x81..=0x9F) => (SHIFT_JIS, lead as usize - 0x81),
        (Encoding::ShiftJis, 0xE0..=0xFC) => (SHIFT_JIS, lead as usize - 0xE0 + 31),
        // the same rows and columns, differently numbered
        (Encoding::EucJp, 0xA1..=0xFE) if (0xA1..=0xFE).contains(&trail) => {
            let (r, c) = (lead as usize - 0xA1, trail as usize - 0xA1);
            let l = r / 2 + if r < 62 { 0x81 } else { 0xC1 };
            let t = match (r % 2, c) {
                (0, 0..=62) => 0x40 + c,
                (0, _) => 0x41 + c,
                (_, _) => 0x9F + c,
            };
            return pair(Encoding::ShiftJis, l as u8, t as u8);
        }
        _ => return None,
    };
    let i = (row * TRAILS + trail.checked_sub(0x40)? as usize) * 2;
    let u = u16::from_le_bytes([*table.get(i)?, *table.get(i + 1)?]);
    char::from_u32(u as u32).filter(|_| u != 0)
}
/// The next character and how many bytes it has.
fn next(e: Encoding, b: &[u8]) -> Option<(char, usize)> {
    let half = |c: u8| char::from_u32(0xFF61 + c as u32 - 0xA1);
    match (e, *b.first()?) {
        (_, c) if c < 0x80 => Some((c as char, 1)),
        (Encoding::ShiftJis, c @ 0xA1..=0xDF) => Some((half(c)?, 1)),
        (Encoding::EucJp, 0x8E) => b.get(1).filter(|c| (0xA1..=0xDF).contains(*c)).and_then(|c| Some((half(*c)?, 2))),
        (Encoding::Gb18030, _) => gb18030::next(b),
        (_, lead) => Some((pair(e, lead, *b.get(1)?)?, 2)),
    }
}
pub(super) fn decode(b: &[u8], e: Encoding) -> Result<String> {
    let mut out = String::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let (c, n) = next(e, &b[i..]).with_context(|| format!("not valid {} at byte {i}", e.name()))?;
        out.push(c);
        i += n;
    }
    Ok(out)
}

pub(super) const ALL: [Encoding; 5] = [Encoding::Gb18030, Encoding::EucKr, Encoding::Big5, Encoding::ShiftJis, Encoding::EucJp];
/// The most frequent characters of Chinese (as GB2312 writes it), Korean, Chinese (as Big5 does) and Japanese (its kanji): three lines for each, the most frequent
/// first. Counted with tools/qa/frequent.py from the readings of Unihan (kHanyuPinlu), the words of CLDR and the Universal Declaration of Human Rights in Unicode, and
/// frequent_hant.js (Unicode License V3).
static FREQUENT: std::sync::LazyLock<[HashMap<char, u8>; 4]> = std::sync::LazyLock::new(|| {
    let l: Vec<&str> = include_str!("frequent.txt").lines().collect();
    std::array::from_fn(|k| (0..3).flat_map(|t| l.get(k * 3 + t).into_iter().flat_map(|x| x.chars()).map(move |c| (c, t as u8))).collect())
});
/// Words that stand alone in a title or in a cell of a table of titles, in the order of the languages of `FREQUENT`: credits, headings, places, days. Typed for this; the
/// Chinese ones in the other writing too (ICU, Hans-Hant). Two characters say little of a language by how frequent they are ("鳴謝" is two frequent syllables of Korean),
/// and such words are most of what the shortest tables have.
static WORDS: std::sync::LazyLock<[HashSet<&str>; 4]> = std::sync::LazyLock::new(|| {
    let l: Vec<&str> = include_str!("titles.txt").lines().collect();
    std::array::from_fn(|k| l.get(k).into_iter().flat_map(|x| x.split(' ')).collect())
});
/// Bytes of a text that is told by such words too: a longer one is told by its characters.
const WORDY: usize = 4096;
fn word(e: Encoding, w: &str) -> bool {
    let k = match e {
        Encoding::Gb18030 => 0,
        Encoding::EucKr => 1,
        Encoding::Big5 => 2,
        _ => 3,
    };
    !w.is_empty() && WORDS[k].contains(w)
}
/// A text as one of an encoding, character by character.
#[derive(Default)]
struct Sum {
    /// The logarithm of how probable it is, of that the part of its characters of two bytes, and how many those are.
    sum: f64,
    far: f64,
    n: usize,
    /// The word that is being read, and what all of it was before.
    word: String,
    before: (f64, f64, usize),
}
impl Sum {
    /// A word is over. One that is known is as probable as such words are together, not as its characters are.
    fn end(&mut self, e: Encoding) {
        if word(e, &self.word) {
            let n = (self.n - self.before.2) as f64;
            self.sum = self.sum.max(self.before.0 + n * 0.5f64.ln() + (0.2f64 / 300.0).ln());
            self.far = self.far.max(self.before.1 + n * -5.0)
        }
        self.word.clear();
        self.before = (self.sum, self.far, self.n)
    }
}
/// How much of a language's text is of what kind, and how many characters that kind has: the probability of a character, as a logarithm.
fn likely(e: Encoding, b: &[u8], c: char) -> f64 {
    let (lead, trail) = (b[0], b.get(1).copied().unwrap_or(0));
    let wide = trail >= 0xA1;
    let of = |share: f64, n: f64| (share / n).ln();
    let tier = |k: usize| FREQUENT[k].get(&c).copied();
    // (a place that nobody has given a character)
    if ('\u{E000}'..='\u{F8FF}').contains(&c) {
        return of(0.0001, 6400.0);
    }
    match e {
        Encoding::Gb18030 => match tier(0) {
            Some(0) => of(0.30, 100.0),
            Some(1) => of(0.33, 500.0),
            Some(_) => of(0.18, 1400.0),
            None => match lead {
                0xA1 | 0xA3 if wide => of(0.12, 188.0),
                0xB0..=0xD7 if wide => of(0.03, 2000.0),
                0xD8..=0xF7 if wide => of(0.02, 2800.0),
                0xA4 | 0xA5 if wide => of(0.002, 169.0),
                _ => of(0.004, 15000.0),
            },
        },
        Encoding::EucKr => match tier(1) {
            Some(0) => of(0.43, 60.0),
            Some(1) => of(0.36, 240.0),
            Some(_) => of(0.10, 500.0),
            None => match lead {
                0xA1 | 0xA3 if wide => of(0.05, 188.0),
                0xB0..=0xC8 if wide => of(0.03, 1550.0),
                0xCA..=0xFD if wide => of(0.01, 4888.0),
                _ => of(0.005, 9800.0),
            },
        },
        Encoding::Big5 => match tier(2) {
            Some(0) => of(0.32, 102.0),
            Some(1) => of(0.33, 536.0),
            Some(_) => of(0.18, 1476.0),
            None => match lead {
                0xA1..=0xA3 => of(0.12, 400.0),
                0xA4..=0xC6 => of(0.03, 3400.0),
                _ => of(0.02, 7652.0),
            },
        },
        // Japanese, by what the character is
        _ => match (c, tier(3)) {
            ('ぁ'..='ん', _) => of(0.48, 83.0),
            ('ァ'..='ー', _) => of(0.12, 90.0),
            ('\u{3000}'..='\u{303F}' | '\u{FF01}'..='\u{FF5E}', _) => of(0.08, 150.0),
            ('\u{FF61}'..='\u{FF9F}', _) => of(0.02, 63.0),
            (_, Some(0)) => of(0.12, 100.0),
            (_, Some(1)) => of(0.11, 400.0),
            (_, Some(_)) => of(0.04, 700.0),
            // the frequent kanji stand first
            ('\u{4E00}'..='\u{9FFF}', _) if matches!((e, lead), (Encoding::ShiftJis, 0x88..=0x97) | (Encoding::EucJp, 0xB0..=0xCF)) => of(0.02, 1800.0),
            ('\u{4E00}'..='\u{9FFF}', _) => of(0.008, 3390.0),
            _ => of(0.01, 1000.0),
        },
    }
}
/// How usual it is that a text is in an encoding and does not say so: the tables of Excel and the texts of Notepad were in that of the Windows they were written on (936,
/// 949, 950, 932), which EUC-JP is of none.
fn usual(e: Encoding) -> f64 {
    match e {
        Encoding::Gb18030 => 1.5,
        Encoding::EucKr | Encoding::ShiftJis => 0.5,
        Encoding::EucJp => -1.5,
        _ => 0.0,
    }
}
/// How probable a text is that follows the rules of UTF-8 as one that is in UTF-8. Two bytes of Chinese or Korean can do so by chance, and are characters that hardly
/// anybody writes then. None: they do not, or three bytes or four, which do not come about by chance.
fn unicode(b: &[u8]) -> Option<f64> {
    let s = std::str::from_utf8(b).ok().filter(|s| !s.is_ascii())?;
    if s.chars().any(|c| c as u32 > 0x7FF) || s.chars().filter(|c| !c.is_ascii()).count() > 64 {
        return None;
    }
    let of = |share: f64, n: f64| (share / n).ln();
    // (which writing a letter is of)
    let kind = |c: char| match c as u32 {
        0x80..=0x24F => 1,
        0x386..=0x3CE => 2,
        0x400..=0x45F => 3,
        0x5D0..=0x5EA => 4,
        0x620..=0x64A => 5,
        0x531..=0x587 => 6,
        _ => 0,
    };
    let one = |c: char| match (c as u32, kind(c)) {
        // (letters that are there for older encodings alone: Unicode writes them as two, or as another one)
        (0x132 | 0x133 | 0x13F | 0x140 | 0x149 | 0x17F, _) => of(0.00001, 100.0),
        (0xC0..=0x17F, _) => if u8::try_from(c as u32).is_ok_and(|x| ACCENTS.contains(&x)) { of(0.06, 24.0) } else { of(0.02, 160.0) },
        // (Vietnamese, Romanian, Azerbaijani, the words of Pinyin, signs of the Pacific and of those who write down sounds)
        (0x1A0 | 0x1A1 | 0x1AF | 0x1B0 | 0x218..=0x21B | 0x18F | 0x259 | 0x1CD..=0x1DC | 0x2BB | 0x2BC | 0x2C8 | 0x2D0 | 0x250..=0x2AF, _) => of(0.002, 130.0),
        (0x80..=0xBF, _) => of(0.02, 32.0),
        (_, 2..=6) => of(0.5, 64.0),
        (0x300..=0x36F, _) => of(0.01, 112.0),
        _ => of(0.00001, 100.0),
    };
    // (Armenian is written by few, and two bytes of it are Chinese by chance)
    let (mut sum, mut before) = (if s.chars().any(|c| kind(c) == 6) { -5.0 } else { 0.0 }, 0);
    let b = s.as_bytes();
    for (i, c) in s.char_indices() {
        if c.is_ascii() {
            sum += (0.5f64 / 95.0).ln();
            continue;
        }
        let k = kind(c);
        // (writings are not mixed within a text of some words; a letter of another one is not written beside a Latin one)
        let latin = |j: Option<usize>| j.and_then(|j| b.get(j)).is_some_and(u8::is_ascii_alphabetic);
        let beside = k >= 2 && (latin(i.checked_sub(1)) || latin(Some(i + c.len_utf8())));
        sum += 0.5f64.ln() + one(c) + if before != 0 && k != before { -4.0 } else { 0.0 } + if beside { -3.0 } else { 0.0 };
        before = k
    }
    // most files are in UTF-8
    Some(sum + 4.0)
}
/// Letters that Western languages have beyond the plain ones, in Windows-1252: the frequent ones, then what they have besides.
const ACCENTS: &[u8] = b"\xe9\xe8\xea\xe0\xe2\xe7\xee\xf4\xfb\xe4\xf6\xfc\xdf\xc4\xd6\xdc\xf1\xe1\xed\xf3\xfa\xe3\xe5\xf8";
const MARKS: &[u8] = b"\x85\x91\x92\x93\x94\x96\x97\xab\xbb";
/// How probable a text is as one of a Western language.
fn western(b: &[u8]) -> f64 {
    let one = |i: usize| {
        let of = |share: f64, n: f64| (share / n).ln();
        match b[i] {
            c if c < 0x80 => of(0.5, 95.0),
            // (two of them in a row are rare)
            c => (if ACCENTS.contains(&c) { of(0.06, 24.0) } else if MARKS.contains(&c) { of(0.02, 9.0) } else { of(0.01, 95.0) }) + if i > 0 && b[i - 1] >= 0x80 { -3.0 } else { 0.0 },
        }
    };
    (0..b.len()).map(one).sum()
}
/// Words of a Western language: nothing but its letters and marks, of which one in three has an accent at most (one in two, of a word or two).
pub(super) fn short_western(b: &[u8]) -> bool {
    let high = b.iter().filter(|c| **c >= 0x80).count();
    let controls = b.iter().any(|c| *c < 0x20 && !b"\t\n\r\x0c".contains(c));
    let known = |c: &u8| *c < 0x80 || *c >= 0xC0 || ACCENTS.contains(c) || MARKS.contains(c) || *c == 0x80;
    !controls && high * (if b.len() <= 16 { 2 } else { 3 }) <= b.len() && b.iter().all(known) && !b.windows(3).any(|w| w.iter().all(|c| *c >= 0xC0))
}
/// A text that follows the rules of UTF-8 and is far more probable as one of another encoding: which, how sure that is, and which others. None: it is in UTF-8.
pub(super) fn chance(b: &[u8]) -> Option<(Encoding, f32, Vec<Encoding>)> {
    if b.is_ascii() || unicode(b).is_none() {
        return None;
    }
    guess(b, false).filter(|g| g.0 != Encoding::Utf8)
}
/// What a text of these bytes is: the encoding that makes it the most probable, how sure that is (against the others that can read it at all), and those others,
/// the most probable first. None: none of them reads it, or it would be the text of no language. `one`: it can be one of one byte a character. A text that follows
/// the rules of UTF-8 is one unless another one is far more probable.
pub(super) fn guess(b: &[u8], one: bool) -> Option<(Encoding, f32, Vec<Encoding>)> {
    let letter = |i: Option<usize>| i.and_then(|i| b.get(i)).is_some_and(u8::is_ascii_alphabetic);
    let mut found: Vec<(f64, bool, Encoding)> = ALL
        .into_iter()
        .filter_map(|e| {
            let (mut s, mut i) = (Sum::default(), 0);
            let wordy = b.len() <= WORDY;
            while i < b.len() {
                let (c, k) = next(e, &b[i..])?;
                if wordy && !c.is_alphanumeric() {
                    s.end(e)
                }
                if b[i] < 0x80 {
                    // of plain characters half the text is made, whatever else there is
                    s.sum += (0.5f64 / 95.0).ln();
                } else {
                    let p = likely(e, &b[i..i + k], c);
                    // (a letter right beside a character of two bytes is rare: there is a word of another language then, and within a Western word there always is one)
                    let beside = [i.checked_sub(1), Some(i + k)].into_iter().filter(|x| letter(*x)).count() as f64;
                    (s.sum, s.far, s.n) = (s.sum + 0.5f64.ln() + p - 2.3 * beside, s.far + p, s.n + 1);
                }
                if wordy {
                    if c.is_alphanumeric() { s.word.push(c) } else { s.before = (s.sum, s.far, s.n) }
                }
                i += k;
            }
            if wordy {
                s.end(e)
            }
            let Sum { sum, far, n, .. } = s;
            // (a character or two can be a rare name; a text has others)
            let least = match n {
                1 => -12.5,
                2..=8 => -11.0,
                _ => -10.0,
            };
            Some((sum + usual(e), n > 0 && far / n as f64 > least, e))
        })
        .collect();
    if one {
        found.push((western(b), true, Encoding::Windows1252))
    }
    if let Some(p) = unicode(b) {
        found.push((p, true, Encoding::Utf8))
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    // (where it can be a Western text, what is more probable than that is a text)
    let best = *found.iter().find(|f| f.1 || one)?;
    // (characters of a text follow from one another: what they say counts half)
    let rest: f64 = found.iter().filter(|f| f.2 != best.2).map(|f| (0.5 * (f.0 - best.0)).exp()).sum();
    let sure = (1.0 / (1.0 + rest)).clamp(0.0, 0.99);
    Some((best.2, sure as f32, found.iter().filter(|f| f.2 != best.2).map(|f| f.2).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    const KR: &[u8] = b"\xbe\xc8\xb3\xe7\xc7\xcf\xbc\xbc\xbf\xe4";
    #[test]
    fn they_decode() {
        for (e, b, s) in [
            (Encoding::EucKr, KR, "안녕하세요"),
            (Encoding::EucKr, b"\x8c\x63\x20\xca\xa8", "똠 哥"),
            (Encoding::Big5, b"\xc1\x63\xc5\xe9\xa4\xa4\xa4\xe5\xa6\x72\xb9\xf5", "繁體中文字幕"),
            (Encoding::ShiftJis, b"\x82\xb1\x82\xf1\x82\xc9\x82\xbf\x82\xcd\x90\xa2\x8a\x45 \xb1\xb2", "こんにちは世界 ｱｲ"),
            (Encoding::EucJp, b"\xa4\xb3\xa4\xf3\xa4\xcb\xa4\xc1\xa4\xcf\xc0\xa4\xb3\xa6 \x8e\xb1\x8e\xb2", "こんにちは世界 ｱｲ"),
        ] {
            assert_eq!(decode(b, e).unwrap(), s, "{e:?}");
            assert!(decode(&b[..1], e).unwrap_err().to_string().contains("at byte 0"));
        }
        // the two ways of the Japanese table agree everywhere
        for (l, t) in (0xA1..=0xF4u8).flat_map(|l| (0xA1..=0xFEu8).map(move |t| (l, t))) {
            let Some(c) = pair(Encoding::EucJp, l, t) else { continue };
            assert!(c as u32 >= 0x80 || l == 0xA1, "{l:x} {t:x} {c}");
        }
        assert_eq!((pair(Encoding::EucJp, 0xB0, 0xA1), pair(Encoding::EucJp, 0xCF, 0xD3), pair(Encoding::EucJp, 0xD0, 0xA1)), (Some('亜'), Some('腕'), Some('弌')));
        assert_eq!((pair(Encoding::EucJp, 0xE0, 0xA1), pair(Encoding::EucJp, 0xF4, 0xA6)), (Some('燹'), Some('熙')));
    }
    /// Sentences as subtitles have them are told apart, the shortest too; what is said of how sure it is grows with the text.
    #[test]
    fn languages_are_told_apart() {
        let all: [(Encoding, &str, &[u8]); 20] = [
            (Encoding::EucKr, "안녕하세요", b"\xbe\xc8\xb3\xe7\xc7\xcf\xbc\xbc\xbf\xe4"),
            (Encoding::EucKr, "오늘은 날씨가 참 좋네요.", b"\xbf\xc0\xb4\xc3\xc0\xba \xb3\xaf\xbe\xbe\xb0\xa1 \xc2\xfc \xc1\xc1\xb3\xd7\xbf\xe4."),
            (Encoding::EucKr, "그는 아무 말도 하지 않았다.", b"\xb1\xd7\xb4\xc2 \xbe\xc6\xb9\xab \xb8\xbb\xb5\xb5 \xc7\xcf\xc1\xf6 \xbe\xca\xbe\xd2\xb4\xd9."),
            (Encoding::EucKr, "우리 내일 다시 만나요, 알았죠?", b"\xbf\xec\xb8\xae \xb3\xbb\xc0\xcf \xb4\xd9\xbd\xc3 \xb8\xb8\xb3\xaa\xbf\xe4, \xbe\xcb\xbe\xd2\xc1\xd2?"),
            (Encoding::Gb18030, "你好。", b"\xc4\xe3\xba\xc3\xa1\xa3"),
            (Encoding::Gb18030, "今天天气真好。", b"\xbd\xf1\xcc\xec\xcc\xec\xc6\xf8\xd5\xe6\xba\xc3\xa1\xa3"),
            (Encoding::Gb18030, "我们明天再见面吧，好吗？", b"\xce\xd2\xc3\xc7\xc3\xf7\xcc\xec\xd4\xd9\xbc\xfb\xc3\xe6\xb0\xc9\xa3\xac\xba\xc3\xc2\xf0\xa3\xbf"),
            (Encoding::Gb18030, "他什么也没说就走了。", b"\xcb\xfb\xca\xb2\xc3\xb4\xd2\xb2\xc3\xbb\xcb\xb5\xbe\xcd\xd7\xdf\xc1\xcb\xa1\xa3"),
            (Encoding::Big5, "你好嗎", b"\xa7A\xa6n\xb6\xdc"),
            (Encoding::Big5, "今天天氣真好。", b"\xa4\xb5\xa4\xd1\xa4\xd1\xae\xf0\xafu\xa6n\xa1C"),
            (Encoding::Big5, "我們明天再見面吧，好嗎？", b"\xa7\xda\xad\xcc\xa9\xfa\xa4\xd1\xa6A\xa8\xa3\xad\xb1\xa7a\xa1A\xa6n\xb6\xdc\xa1H"),
            (Encoding::Big5, "他什麼也沒說就走了。", b"\xa5L\xa4\xb0\xbb\xf2\xa4]\xa8S\xbb\xa1\xb4N\xa8\xab\xa4F\xa1C"),
            (Encoding::ShiftJis, "こんにちは", b"\x82\xb1\x82\xf1\x82\xc9\x82\xbf\x82\xcd"),
            (Encoding::ShiftJis, "今日はいい天気ですね。", b"\x8d\xa1\x93\xfa\x82\xcd\x82\xa2\x82\xa2\x93V\x8bC\x82\xc5\x82\xb7\x82\xcb\x81B"),
            (Encoding::ShiftJis, "明日また会いましょう。", b"\x96\xbe\x93\xfa\x82\xdc\x82\xbd\x89\xef\x82\xa2\x82\xdc\x82\xb5\x82\xe5\x82\xa4\x81B"),
            (Encoding::ShiftJis, "彼は何も言わずに行ってしまった。", b"\x94\xde\x82\xcd\x89\xbd\x82\xe0\x8c\xbe\x82\xed\x82\xb8\x82\xc9\x8ds\x82\xc1\x82\xc4\x82\xb5\x82\xdc\x82\xc1\x82\xbd\x81B"),
            (Encoding::EucJp, "こんにちは", b"\xa4\xb3\xa4\xf3\xa4\xcb\xa4\xc1\xa4\xcf"),
            (Encoding::EucJp, "今日はいい天気ですね。", b"\xba\xa3\xc6\xfc\xa4\xcf\xa4\xa4\xa4\xa4\xc5\xb7\xb5\xa4\xa4\xc7\xa4\xb9\xa4\xcd\xa1\xa3"),
            (Encoding::EucJp, "明日また会いましょう。", b"\xcc\xc0\xc6\xfc\xa4\xde\xa4\xbf\xb2\xf1\xa4\xa4\xa4\xde\xa4\xb7\xa4\xe7\xa4\xa6\xa1\xa3"),
            (Encoding::EucJp, "彼は何も言わずに行ってしまった。", b"\xc8\xe0\xa4\xcf\xb2\xbf\xa4\xe2\xb8\xc0\xa4\xef\xa4\xba\xa4\xcb\xb9\xd4\xa4\xc3\xa4\xc6\xa4\xb7\xa4\xde\xa4\xc3\xa4\xbf\xa1\xa3"),
        ];
        for (e, s, b) in all {
            let (is, sure, _) = guess(b, false).unwrap_or_else(|| panic!("{s}"));
            assert_eq!((is, decode(b, e).unwrap().as_str()), (e, s), "{sure}");
            assert!(sure > 0.5, "{s}: {sure}");
        }
        for k in 0..5 {
            let (e, long) = (all[4 * k].0, all[4 * k + 1..4 * k + 4].iter().flat_map(|x| x.2.iter().copied().chain(*b"\r\n")).collect::<Vec<u8>>());
            let (is, sure, others) = guess(&long, false).unwrap();
            assert!(is == e && sure >= 0.99 && !others.contains(&e), "{e:?} {is:?} {sure}");
        }
        // one character is no proof, plain characters and noise are nothing
        let (_, sure, others) = guess(b"\xb0\xa1", false).unwrap();
        assert!(sure < 0.9 && others.len() >= 2, "{sure} {others:?}");
        assert!(guess(b"plain", false).is_none() && guess(b"\xff\xff", false).is_none());
        // the letters of other alphabets are no text of these, few accents are none either
        for other in [&b"\xcf\xf0\xe8\xe2\xe5\xf2, \xea\xe0\xea \xe4\xe5\xeb\xe0? \xc2\xf1\xb8 \xf5\xee\xf0\xee\xf8\xee."[..], b"D\xe9j\xe0 vu, o\xf9 \xe9tait-elle all\xe9e ?", b"Stra\xdfe \xfcber M\xfcnchen"] {
            assert!(guess(other, false).is_none(), "{:?}", guess(other, false));
        }
        let noise: Vec<u8> = (0..400u32).map(|i| 0xA1 + ((i.wrapping_mul(2_654_435_761) >> 13) % 94) as u8).collect();
        assert!(guess(&noise, false).is_none_or(|g| g.1 < 1.0));
    }
    /// Short texts of Western languages beside those of two bytes that could be the same bytes.
    #[test]
    fn western_texts_are_told_apart() {
        let w: [&[u8]; 8] = [b"Text\n\xc4rger\n", b"Name\nM\xfcller\nGr\xf6\xdfe\n", b"fa\xe7ade", b"na\xefve, d\xe9j\xe0 vu", b"S\xe3o Paulo, Jo\xe3o", b"Title\n\x93Fr\xfchling\x94 \x96 ein Film\n", b"El ni\xf1o peque\xf1o", b"Sm\xf8rrebr\xf8d"];
        for b in w {
            assert_eq!(guess(b, true).unwrap().0, Encoding::Windows1252, "{b:x?}")
        }
        let two: [(Encoding, &[u8]); 7] = [
            (Encoding::Gb18030, b"Text\n\xc4\xe3\xba\xc3\n"),
            // (the second byte of the middle one is a letter)
            (Encoding::Gb18030, b"Name\n\xd6\xec\xe9\x46\xbb\xf9\n"),
            (Encoding::Gb18030, b"\xbd\xf1\xcc\xec\xd3\xc3iPhone\xc5\xc4"),
            (Encoding::Big5, b"Title\n\xc1\x63\xc5\xe9\xa4\xa4\xa4\xe5\xa6\x72\xb9\xf5\n"),
            (Encoding::Big5, b"a,b\n1,\xa4\x6a\n"),
            (Encoding::ShiftJis, b"Title\n\x82\xb1\x82\xf1\x82\xc9\x82\xbf\x82\xcd\n"),
            (Encoding::EucKr, b"Text\n\xbe\xc8\xb3\xe7\xc7\xcf\xbc\xbc\xbf\xe4\n"),
        ];
        for (e, b) in two {
            assert_eq!(guess(b, true).unwrap().0, e, "{b:x?}")
        }
    }
}
