//! Encodings of one and two bytes of Korea, Taiwan and Japan, and which of them (or GB18030) a text without a statement is in. The tables were generated with
//! Python's codecs `cp949`, `cp950` and `cp932`: the entry (lead − first lead) × 191 + (trail − 0x40) is the UTF-16 code unit, little endian, 0 = none.
use super::{Encoding, gb18030};
use pn_base::*;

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
/// The most frequent characters of each language.
const CHINESE: &str = "的一是不了人我在有他这个们中来上大为和国说时要就出会可也你对生能";
const TAIWAN: &str = "的一是不了人我在有他這個們中來上大為和國說時要就出會可也你對生能";
const KOREAN: &str = "이다는에을고가의도하지나어사한기들로자서그리를라아니해있은일게시만인";
/// How much of a language's text is of what kind, and how many characters that kind has: the probability of a character, as a logarithm.
fn likely(e: Encoding, b: &[u8], c: char) -> f64 {
    let (lead, trail) = (b[0], b.get(1).copied().unwrap_or(0));
    let wide = trail >= 0xA1;
    let of = |share: f64, n: f64| (share / n).ln();
    match e {
        Encoding::Gb18030 if CHINESE.contains(c) => of(0.35, 32.0),
        Encoding::Gb18030 => match lead {
            0xA1 | 0xA3 if wide => of(0.12, 188.0),
            0xB0..=0xD7 if wide => of(0.5, 3755.0),
            0xD8..=0xF7 if wide => of(0.02, 3008.0),
            0xA4 | 0xA5 if wide => of(0.002, 169.0),
            _ => of(0.008, 15000.0),
        },
        Encoding::EucKr if KOREAN.contains(c) => of(0.45, 34.0),
        Encoding::EucKr => match lead {
            0xA1 | 0xA3 if wide => of(0.05, 188.0),
            0xB0..=0xC8 if wide => of(0.47, 2350.0),
            0xCA..=0xFD if wide => of(0.01, 4888.0),
            _ => of(0.02, 9800.0),
        },
        Encoding::Big5 if TAIWAN.contains(c) => of(0.35, 32.0),
        Encoding::Big5 => match lead {
            0xA1..=0xA3 => of(0.12, 400.0),
            0xA4..=0xC6 => of(0.51, 5401.0),
            _ => of(0.02, 7652.0),
        },
        // Japanese, by what the character is
        _ => match c {
            'ぁ'..='ん' => of(0.5, 83.0),
            'ァ'..='ー' => of(0.1, 90.0),
            '\u{3000}'..='\u{303F}' | '\u{FF01}'..='\u{FF5E}' => of(0.08, 150.0),
            '\u{FF61}'..='\u{FF9F}' => of(0.02, 63.0),
            // the frequent kanji stand first
            '\u{4E00}'..='\u{9FFF}' if matches!((e, lead), (Encoding::ShiftJis, 0x88..=0x97) | (Encoding::EucJp, 0xB0..=0xCF)) => of(0.28, 2965.0),
            '\u{4E00}'..='\u{9FFF}' => of(0.01, 3390.0),
            _ => of(0.01, 1000.0),
        },
    }
}
/// What a text of these bytes is: the encoding that makes it the most probable, how sure that is (against the others that can read it at all), and those others,
/// the most probable first. None: none of them reads it, or it would be the text of no language.
pub(super) fn guess(b: &[u8]) -> Option<(Encoding, f32, Vec<Encoding>)> {
    let mut found: Vec<(f64, bool, Encoding)> = ALL
        .into_iter()
        .filter_map(|e| {
            let (mut sum, mut far, mut n, mut i) = (0.0, 0.0, 0usize, 0);
            while i < b.len() {
                let (c, k) = next(e, &b[i..])?;
                if b[i] < 0x80 {
                    // of plain characters half the text is made, whatever else there is
                    sum += (0.5f64 / 95.0).ln();
                } else {
                    let p = likely(e, &b[i..i + k], c);
                    (sum, far, n) = (sum + 0.5f64.ln() + p, far + p, n + 1);
                }
                i += k;
            }
            Some((sum, n > 0 && far / n as f64 > -10.0, e))
        })
        .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let best = *found.iter().find(|f| f.1)?;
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
            let (is, sure, _) = guess(b).unwrap_or_else(|| panic!("{s}"));
            assert_eq!((is, decode(b, e).unwrap().as_str()), (e, s), "{sure}");
            assert!(sure > 0.5, "{s}: {sure}");
        }
        for k in 0..5 {
            let (e, long) = (all[4 * k].0, all[4 * k + 1..4 * k + 4].iter().flat_map(|x| x.2.iter().copied().chain(*b"\r\n")).collect::<Vec<u8>>());
            let (is, sure, others) = guess(&long).unwrap();
            assert!(is == e && sure >= 0.99 && !others.contains(&e), "{e:?} {is:?} {sure}");
        }
        // one character is no proof, plain characters and noise are nothing
        let (_, sure, others) = guess(b"\xb0\xa1").unwrap();
        assert!(sure < 0.9 && others.len() >= 2, "{sure} {others:?}");
        assert!(guess(b"plain").is_none() && guess(b"\xff\xff").is_none());
        // the letters of other alphabets are no text of these, few accents are none either
        for other in [&b"\xcf\xf0\xe8\xe2\xe5\xf2, \xea\xe0\xea \xe4\xe5\xeb\xe0? \xc2\xf1\xb8 \xf5\xee\xf0\xee\xf8\xee."[..], b"D\xe9j\xe0 vu, o\xf9 \xe9tait-elle all\xe9e ?", b"Stra\xdfe \xfcber M\xfcnchen"] {
            assert!(guess(other).is_none(), "{:?}", guess(other));
        }
        let noise: Vec<u8> = (0..400u32).map(|i| 0xA1 + ((i.wrapping_mul(2_654_435_761) >> 13) % 94) as u8).collect();
        assert!(guess(&noise).is_none_or(|g| g.1 < 1.0));
    }
}
