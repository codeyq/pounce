//! Text bytes ↔ strings. Every guess is returned to the caller so that it can be reported.
mod double;
mod gb18030;
use pn_base::*;
use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Encoding {
    #[default]
    Utf8,
    /// UTF-8 with a byte order mark (write only; always recognised).
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Gb18030,
    /// With the extension of Windows (CP949).
    EucKr,
    Big5,
    ShiftJis,
    EucJp,
    Windows1252,
}
impl Encoding {
    pub fn name(self) -> &'static str {
        match self {
            Encoding::Utf8 | Encoding::Utf8Bom => "UTF-8",
            Encoding::Utf16Le => "UTF-16 LE",
            Encoding::Utf16Be => "UTF-16 BE",
            Encoding::Gb18030 => "GB18030",
            Encoding::EucKr => "EUC-KR",
            Encoding::Big5 => "Big5",
            Encoding::ShiftJis => "Shift JIS",
            Encoding::EucJp => "EUC-JP",
            Encoding::Windows1252 => "Windows-1252",
        }
    }
    /// The encoding declared by an XML document or chosen by a caller, e.g. "gbk".
    pub fn from_label(label: &str) -> Option<Encoding> {
        Some(match label.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "utf-8" | "utf8" | "us-ascii" | "ascii" => Encoding::Utf8,
            "utf-16le" | "utf-16" => Encoding::Utf16Le,
            "utf-16be" => Encoding::Utf16Be,
            "gb18030" | "gbk" | "gb2312" | "cp936" | "windows-936" => Encoding::Gb18030,
            "euc-kr" | "ks-c-5601-1987" | "cp949" | "uhc" | "windows-949" => Encoding::EucKr,
            "big5" | "big5-hkscs" | "cp950" | "windows-950" => Encoding::Big5,
            "shift-jis" | "sjis" | "shiftjis" | "cp932" | "windows-31j" => Encoding::ShiftJis,
            "euc-jp" | "eucjp" => Encoding::EucJp,
            "windows-1252" | "cp1252" | "iso-8859-1" | "latin1" | "latin-1" => Encoding::Windows1252,
            _ => return None,
        })
    }
}
/// In which encoding a text was read, and how that was known.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReadAs {
    pub encoding: Encoding,
    pub how: How,
    /// 0 … 1. Below 1 it was found by what the text would be, and can be another one.
    pub sure: f32,
    /// Those that can read the bytes too, the most probable first.
    pub others: Vec<Encoding>,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    /// By the caller.
    Stated,
    /// By a byte order mark.
    Marked,
    /// Its bytes follow the rules of UTF-8, which other texts do not by chance.
    Valid,
    /// By the look of the bytes.
    Guessed,
}
impl ReadAs {
    pub fn guessed(&self) -> bool {
        self.how == How::Guessed
    }
    /// "GB18030", or (how sure that is) "EUC-KR, 97 %".
    pub fn said(&self) -> String {
        if self.guessed() { format!("{}, {:.0} %", self.encoding.name(), self.sure * 100.0) } else { self.encoding.name().into() }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Decoded {
    pub text: String,
    pub read: ReadAs,
}

/// Decodes without ever replacing characters: bytes that do not fit are an error that names the place.
pub(crate) fn decode(bytes: &[u8], stated: Option<Encoding>) -> Result<Decoded> {
    let is = |text, encoding, how, sure: f32, others| Decoded { text, read: ReadAs { encoding, how, sure, others } };
    let sure = |text, encoding| is(text, encoding, How::Marked, 1.0, vec![]);
    if let Some(rest) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        return Ok(sure(utf8(rest)?, Encoding::Utf8));
    }
    if let Some(rest) = bytes.strip_prefix(b"\xFF\xFE") {
        return Ok(sure(utf16(rest, u16::from_le_bytes)?, Encoding::Utf16Le));
    }
    if let Some(rest) = bytes.strip_prefix(b"\xFE\xFF") {
        return Ok(sure(utf16(rest, u16::from_be_bytes)?, Encoding::Utf16Be));
    }
    if let Some(rest) = bytes.strip_prefix(b"\x84\x31\x95\x33") {
        return Ok(sure(gb18030::decode(rest)?, Encoding::Gb18030));
    }
    if let Some(e) = stated {
        let text = match e {
            Encoding::Utf8 | Encoding::Utf8Bom => utf8(bytes)?,
            Encoding::Utf16Le => utf16(bytes, u16::from_le_bytes)?,
            Encoding::Utf16Be => utf16(bytes, u16::from_be_bytes)?,
            Encoding::Gb18030 => gb18030::decode(bytes)?,
            Encoding::EucKr | Encoding::Big5 | Encoding::ShiftJis | Encoding::EucJp => double::decode(bytes, e)?,
            Encoding::Windows1252 => windows1252(bytes)?,
        };
        return Ok(is(text, e, How::Stated, 1.0, vec![]));
    }
    if let Some((e, f)) = bare_utf16(bytes) {
        return Ok(is(utf16(bytes, f)?, e, How::Guessed, 0.99, vec![]));
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        ensure!(!s.contains('\0'), "this is binary data, not text (byte 0 at {})", s.find('\0').unwrap_or(0));
        // (two bytes of another writing can follow its rules by chance, in a text of a word or two)
        match double::chance(bytes) {
            Some((e, sure, others)) => return Ok(is(double::decode(bytes, e)?, e, How::Guessed, sure, others)),
            None => return Ok(is(s.to_string(), Encoding::Utf8, How::Valid, 1.0, vec![])),
        }
    }
    let western = windows1252(bytes).ok();
    if let Some((e, sure, mut others)) = double::guess(bytes, western.is_some() && (plausible_1252(bytes) || double::short_western(bytes))) {
        if western.is_some() && e != Encoding::Windows1252 && !others.contains(&Encoding::Windows1252) {
            others.push(Encoding::Windows1252)
        }
        // (the other alphabets of one byte are not read)
        let (text, sure) = if e == Encoding::Windows1252 { (windows1252(bytes)?, sure.min(0.8)) } else { (double::decode(bytes, e)?, sure) };
        return Ok(is(text, e, How::Guessed, sure, others));
    }
    if (plausible_1252(bytes) || double::short_western(bytes))
        && let Some(text) = western
    {
        let others: Vec<Encoding> = double::ALL.into_iter().filter(|e| double::decode(bytes, *e).is_ok()).collect();
        // (the other alphabets of one byte are not read)
        return Ok(is(text, Encoding::Windows1252, How::Guessed, 0.8, others));
    }
    bail!("unknown text encoding: not UTF-8, UTF-16, GB18030, EUC-KR, Big5, Shift JIS or EUC-JP. Convert the file to UTF-8 or state its encoding")
}
pub(crate) fn encode(s: &str, e: Encoding) -> Result<Vec<u8>> {
    Ok(match e {
        Encoding::Utf8 => s.as_bytes().to_vec(),
        Encoding::Utf8Bom => [b"\xEF\xBB\xBF", s.as_bytes()].concat(),
        Encoding::Utf16Le => [0xFEFF].into_iter().chain(s.encode_utf16()).flat_map(u16::to_le_bytes).collect(),
        Encoding::Utf16Be => [0xFEFF].into_iter().chain(s.encode_utf16()).flat_map(u16::to_be_bytes).collect(),
        Encoding::Gb18030 | Encoding::EucKr | Encoding::Big5 | Encoding::ShiftJis | Encoding::EucJp | Encoding::Windows1252 => bail!("cannot write {}: choose UTF-8 or UTF-16", e.name()),
    })
}

fn utf8(b: &[u8]) -> Result<String> {
    std::str::from_utf8(b).map(str::to_string).map_err(|e| anyhow!("not valid UTF-8 at byte {}", e.valid_up_to()))
}
fn utf16(b: &[u8], f: fn([u8; 2]) -> u16) -> Result<String> {
    ensure!(b.len().is_multiple_of(2), "truncated UTF-16 text (odd length)");
    let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| f(*c)).collect();
    String::from_utf16(&units).context("not valid UTF-16 (unpaired surrogate)")
}
/// UTF-16 without a mark: text that is mostly ASCII has a zero in every other byte.
fn bare_utf16(b: &[u8]) -> Option<(Encoding, fn([u8; 2]) -> u16)> {
    let head = &b[..b.len().min(4096) & !1];
    if head.len() < 4 || !b.len().is_multiple_of(2) {
        return None;
    }
    let zeros = |odd: usize| head.iter().skip(odd).step_by(2).filter(|x| **x == 0).count();
    match (zeros(0), zeros(1), head.len() / 2) {
        (even, odd, n) if odd * 10 >= n * 3 && even * 10 <= n => Some((Encoding::Utf16Le, u16::from_le_bytes)),
        (even, odd, n) if even * 10 >= n * 3 && odd * 10 <= n => Some((Encoding::Utf16Be, u16::from_be_bytes)),
        _ => None,
    }
}
const HIGH_1252: [u16; 32] = [
    0x20AC, 0, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0, 0x017D, 0, 0, 0x2018, 0x2019,
    0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0, 0x017E, 0x0178,
];
fn windows1252(b: &[u8]) -> Result<String> {
    b.iter()
        .enumerate()
        .map(|(i, &c)| {
            let u = if (0x80..0xA0).contains(&c) { HIGH_1252[c as usize - 0x80] } else { c as u16 };
            char::from_u32(u as u32)
                .filter(|_| u != 0 || c == 0)
                .with_context(|| format!("byte {i} (0x{c:02x}) is not a Windows-1252 character"))
        })
        .collect()
}
/// Western text: few accented letters, rarely two in a row, no control bytes.
fn plausible_1252(b: &[u8]) -> bool {
    let high = b.iter().filter(|c| **c >= 0x80).count();
    let runs = b.windows(3).filter(|w| w.iter().all(|c| *c >= 0x80)).count();
    let controls = b.iter().filter(|c| **c < 0x20 && !b"\t\n\r\x0c".contains(c)).count();
    controls == 0 && high * 5 < b.len() && runs * 50 <= high
}

/// Lines without their terminators; \r\n, \n and \r all end a line.
pub(crate) fn lines(s: &str) -> Vec<&str> {
    let mut out = vec![];
    let mut rest = s;
    while let Some(i) = rest.find(['\n', '\r']) {
        out.push(&rest[..i]);
        rest = rest[i..].strip_prefix("\r\n").unwrap_or(&rest[i + 1..]);
    }
    if !rest.is_empty() {
        out.push(rest);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn marks_and_guesses() {
        let s = "1\n00:00:01,000 --> 00:00:02,000\nCafé — 字幕 😀\n";
        for e in [Encoding::Utf8, Encoding::Utf8Bom, Encoding::Utf16Le, Encoding::Utf16Be] {
            let d = decode(&encode(s, e).unwrap(), None).unwrap();
            assert_eq!((d.text.as_str(), d.read.guessed()), (s, false), "{e:?}");
        }
        let bare: Vec<u8> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let d = decode(&bare, None).unwrap();
        assert_eq!((d.text.as_str(), d.read.encoding, d.read.guessed()), (s, Encoding::Utf16Le, true));
        let latin = b"1\n00:00:01,000 --> 00:00:02,000\nCaf\xe9 \x96 d\xe9j\xe0 vu, pr\xeat\n";
        let d = decode(latin, None).unwrap();
        assert_eq!((d.read.encoding, d.text.contains("Café – déjà vu, prêt")), (Encoding::Windows1252, true));
        assert!(d.read.how == How::Guessed && d.read.sure < 0.9 && d.read.said() == "Windows-1252, 80 %", "{:?}", d.read);
        let d = decode(b"Text\n\xc4rger\n", None).unwrap();
        assert_eq!((d.text.as_str(), d.read.encoding, d.read.guessed(), d.read.sure <= 0.8), ("Text\nÄrger\n", Encoding::Windows1252, true, true));
        let d = decode(b"\xbe\xc8\xb3\xe7", Some(Encoding::EucKr)).unwrap();
        assert_eq!((d.text.as_str(), d.read.said().as_str(), d.read.how), ("안녕", "EUC-KR", How::Stated));
        assert!(decode(b"\xff\xfe\x00", None).is_err() && decode(b"ab\x00cd", None).is_err());
        assert!(decode(b"\xef\xbb\xbf\xff", None).unwrap_err().to_string().contains("byte 0"));
        let noise: Vec<u8> = (0..4000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8 | 0x80).collect();
        assert!(decode(&noise, None).unwrap_err().to_string().contains("state its encoding"));
        assert!(encode(s, Encoding::Gb18030).is_err());
    }
    #[test]
    fn line_ends() {
        assert_eq!(lines("a\r\nb\rc\n\nd"), ["a", "b", "c", "", "d"]);
        assert_eq!(lines(""), Vec::<&str>::new());
    }
}
