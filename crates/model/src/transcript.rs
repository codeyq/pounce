//! What is said in a recording: words with their times in the media, who says them, and what is spelled how. Kept with the media item, so that
//! every clip of it, every timeline and every caption reads the same words. The file holds a word as `[start, end, "text", confidence, speaker,
//! edited]` without the defaults at its end: an hour of speech is ten thousand of them.
use crate::model::{LabelColor, MediaItem, dflt};
use pn_base::*;
use serde::de::{Error as _, SeqAccess, Visitor};
use serde::ser::SerializeSeq;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    /// Media time.
    pub start: Time,
    pub end: Time,
    /// As it is written, with the punctuation that follows it.
    pub text: String,
    /// 0 (a guess) to 1, 0 = not stated.
    pub confidence: f32,
    /// `Speaker::id`, 0 = not known.
    pub speaker: u32,
    /// Written by a person (or an agent).
    pub edited: bool,
    /// Its times are shared out by length: the recogniser gave several words one start and one end.
    pub estimated: bool,
}
impl Default for Word {
    fn default() -> Self {
        Word { start: Time::ZERO, end: Time::ZERO, text: String::new(), confidence: 0.0, speaker: 0, edited: false, estimated: false }
    }
}
impl Word {
    pub fn new(start: Time, end: Time, text: &str) -> Word {
        Word { start, end, text: text.into(), ..Default::default() }
    }
    pub fn dur(&self) -> Time {
        self.end - self.start
    }
}
impl Serialize for Word {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        let n = match (self.edited, self.speaker, self.confidence) {
            _ if self.estimated => 7,
            (true, ..) => 6,
            (_, 1.., _) => 5,
            (_, _, c) if c != 0.0 => 4,
            _ => 3,
        };
        let mut q = s.serialize_seq(Some(n))?;
        q.serialize_element(&self.start)?;
        q.serialize_element(&self.end)?;
        q.serialize_element(&self.text)?;
        if n > 3 {
            q.serialize_element(&self.confidence)?
        }
        if n > 4 {
            q.serialize_element(&self.speaker)?
        }
        if n > 5 {
            q.serialize_element(&self.edited)?
        }
        if n > 6 {
            q.serialize_element(&self.estimated)?
        }
        q.end()
    }
}
/// The seventh of a word: a newer version may say something else there.
#[derive(Deserialize)]
#[serde(untagged)]
enum More {
    Yes(bool),
    Other(serde::de::IgnoredAny),
}
impl<'de> Deserialize<'de> for Word {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Word, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Word;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a word: [start, end, text, confidence?, speaker?, edited?, estimated?]")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut q: A) -> std::result::Result<Word, A::Error> {
                let need = || A::Error::custom("a word needs start, end and text");
                let w = Word {
                    start: q.next_element()?.ok_or_else(need)?,
                    end: q.next_element()?.ok_or_else(need)?,
                    text: q.next_element()?.ok_or_else(need)?,
                    confidence: q.next_element()?.unwrap_or(0.0),
                    speaker: q.next_element()?.unwrap_or(0),
                    edited: q.next_element()?.unwrap_or(false),
                    estimated: matches!(q.next_element()?, Some(More::Yes(true))),
                };
                while q.next_element::<serde::de::IgnoredAny>()?.is_some() {}
                Ok(w)
            }
        }
        d.deserialize_seq(V)
    }
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Speaker {
    /// Counted from 1 inside the transcript; "n" in the file, where "id" is a number of the project.
    #[serde(rename = "n")]
    pub id: u32,
    #[serde(skip_serializing_if = "dflt")]
    pub name: String,
    #[serde(skip_serializing_if = "dflt")]
    pub label: LabelColor,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Transcript {
    /// Audio stream inside the media.
    #[serde(skip_serializing_if = "dflt")]
    pub stream: u32,
    /// BCP 47: "zh-Hans", "en".
    pub language: String,
    /// What wrote it: "apple", "import", "script".
    #[serde(skip_serializing_if = "dflt")]
    pub source: String,
    /// Content of the file it was made from (`MediaInfo::fingerprint`).
    #[serde(skip_serializing_if = "dflt")]
    pub fingerprint: u64,
    #[serde(skip_serializing_if = "dflt")]
    pub speakers: Vec<Speaker>,
    /// In order, none overlaps the next.
    pub words: Vec<Word>,
}
impl Transcript {
    /// Orders the words, parts those that overlap and leaves out what has no text.
    pub fn tidy(&mut self) {
        let least = Time(FLICKS / 1000);
        self.words.iter_mut().for_each(|w| w.text = w.text.split(blank).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" "));
        self.words.retain(|w| !w.text.is_empty());
        self.words.sort_by_key(|w| (w.start, w.end));
        let mut at = Time::ZERO;
        for i in 0..self.words.len() {
            let next = self.words.get(i + 1).map(|w| w.start);
            let w = &mut self.words[i];
            w.start = w.start.max(at);
            w.end = w.end.max(w.start + least);
            // where two overlap the earlier one ends
            if let Some(n) = next.filter(|n| *n < w.end) {
                w.end = n.max(w.start + least)
            }
            at = w.end;
            w.confidence = if w.confidence.is_finite() { (w.confidence.clamp(0.0, 1.0) * 1000.0).round() / 1000.0 } else { 0.0 };
            if !self.speakers.iter().any(|s| s.id == w.speaker) {
                w.speaker = 0
            }
        }
    }
    /// What is said between two times, counted from the first one (of a file that was cut to this part).
    pub fn part(&mut self, from: Time, to: Time) {
        self.words.retain(|w| w.end > from && w.start < to);
        for w in &mut self.words {
            (w.start, w.end) = (w.start.max(from) - from, w.end.min(to) - from);
        }
        self.fingerprint = 0;
    }
    /// Makes a loaded one sound.
    pub(crate) fn repair(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.speakers.retain(|s| s.id != 0 && seen.insert(s.id));
        self.tidy()
    }
    /// What is wrong with it.
    pub(crate) fn errors(&self) -> Option<&'static str> {
        if self.words.iter().any(|w| w.end <= w.start || w.start.0 < 0 || w.text.trim().is_empty()) {
            return Some("a word without text or length");
        }
        if self.words.windows(2).any(|w| w[1].start < w[0].end) {
            return Some("words that overlap");
        }
        let mut ids = std::collections::HashSet::new();
        if self.speakers.iter().any(|s| s.id == 0 || !ids.insert(s.id)) {
            return Some("speakers with the same number");
        }
        self.words.iter().any(|w| w.speaker != 0 && !ids.contains(&w.speaker)).then_some("a word of a missing speaker")
    }
    pub fn speaker(&self, id: u32) -> Option<&Speaker> {
        self.speakers.iter().find(|s| s.id == id)
    }
    /// What a list calls a speaker.
    pub fn speaker_name(&self, id: u32) -> String {
        match self.speaker(id) {
            Some(s) if !s.name.is_empty() => s.name.clone(),
            Some(s) => format!("Speaker {}", s.id),
            None => String::new(),
        }
    }
    /// Index of the word that is said at a time, else of the next one.
    pub fn at(&self, t: Time) -> usize {
        self.words.partition_point(|w| w.end <= t)
    }
    /// It was made of this recording, as far as either says what it is.
    pub fn is_of(&self, i: &crate::MediaInfo) -> bool {
        self.fingerprint == 0 || i.fingerprint == 0 || self.fingerprint == i.fingerprint
    }
    pub fn text(&self) -> String {
        join(self.words.iter().map(|w| w.text.as_str()))
    }
}
impl MediaItem {
    /// The transcript that is read for an audio stream: the first one of it that is of the recording that lies there.
    pub fn transcript(&self, stream: u32) -> Option<&Arc<Transcript>> {
        self.heard().find(|t| t.stream == stream)
    }
    /// Transcripts of the recording that lies there (one that was replaced has others in its item).
    pub fn heard(&self) -> impl Iterator<Item = &Arc<Transcript>> {
        self.transcripts.iter().filter(|t| t.is_of(&self.info))
    }
}

// ------------------------------------------------------------------ writing
/// Written without spaces between words: Han, kana, and the punctuation that belongs to them.
pub fn is_wide(c: char) -> bool {
    matches!(c as u32, 0x1100..=0x115F | 0x2E80..=0x303E | 0x3041..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x20000..=0x3FFFD)
}
pub fn is_hangul(c: char) -> bool {
    matches!(c as u32, 0xAC00..=0xD7A3 | 0x1100..=0x11FF | 0x3130..=0x318F)
}
/// Letters of scripts that part no words though their letters are narrow: Thai, Lao, Myanmar, Khmer, Tai Le, New Tai Lue, Tai Tham, Tai Viet (The Unicode Standard,
/// UAX #14, the line breaking class SA; by the blocks of these scripts in Blocks.txt).
pub fn is_unparted(c: char) -> bool {
    matches!(c as u32, 0x0E00..=0x0EFF | 0x1000..=0x109F | 0x1780..=0x17FF | 0x1950..=0x19FF | 0x1A20..=0x1AAF | 0xA9E0..=0xA9FF | 0xAA60..=0xAADF)
}
/// A sign that belongs to the letter in front of it, so that no word begins with it: combining marks, and of scripts that part no words the vowels, tones and the
/// vowels that are written behind (The Unicode Standard: general categories Mn and Mc of these blocks, and for Thai and Lao the vowels of UAX #29, SpacingMark,
/// with A and AA).
fn goes_on(c: char) -> bool {
    matches!(c as u32,
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0x200D | 0xFE00..=0xFE0F | 0x3099 | 0x309A
        | 0x0E30..=0x0E3A | 0x0E45 | 0x0E47..=0x0E4E | 0x0EB0..=0x0EBC | 0x0EC8..=0x0ECE
        | 0x102B..=0x103E | 0x1056..=0x1059 | 0x105E..=0x1060 | 0x1062..=0x1064 | 0x1067..=0x106D | 0x1071..=0x1074 | 0x1082..=0x108D | 0x108F | 0x109A..=0x109D
        | 0x17B4..=0x17D3 | 0x17DD | 0x1A55..=0x1A7F | 0xAAB0 | 0xAAB2..=0xAAB4 | 0xAAB7 | 0xAAB8 | 0xAABE | 0xAABF | 0xAAC1)
}
/// A sign that what comes next belongs to: the vowels of Thai, Lao, New Tai Lue and Tai Viet that are written in front of their consonant (Logical_Order_Exception of
/// PropList.txt), and what stacks the next consonant under this one (viramas of Myanmar, Khmer and Tai Tham).
fn leads(c: char) -> bool {
    matches!(c as u32, 0x0E40..=0x0E44 | 0x0EC0..=0x0EC4 | 0x19B5..=0x19B7 | 0x19BA | 0xAAB5 | 0xAAB6 | 0xAAB9 | 0xAABB | 0xAABC | 0x1039 | 0x17D2 | 0x1A60 | 0x200D)
}
/// Whether a word may begin or end between two letters: where words are parted only beside what is no letter, where they are not anywhere but inside of a syllable.
pub fn word_edge(before: Option<char>, after: Option<char>) -> bool {
    let (Some(a), Some(b)) = (before, after) else { return true };
    if goes_on(b) || leads(a) || a.is_numeric() && b.is_numeric() {
        return false;
    }
    // (and the narrow letters of Japanese)
    let free = |c: char| is_wide(c) || is_unparted(c) || matches!(c, '\u{ff61}'..='\u{ff9f}') || !(c.is_alphanumeric() || goes_on(c));
    free(a) || free(b)
}
/// Whether a space stands between two neighbouring pieces of text. Korean has spaces between its words.
pub fn spaced(before: &str, after: &str) -> bool {
    let (Some(a), Some(b)) = (before.chars().last(), after.chars().next()) else { return false };
    if a.is_whitespace() || b.is_whitespace() {
        return false;
    }
    let solid = |c: char| is_wide(c) && !is_hangul(c);
    if "([{“‘«¿¡".contains(a) || ",.;:!?)]}”’»%…".contains(b) && !b.is_alphanumeric() {
        return false;
    }
    !(solid(a) || solid(b))
}
/// Where a text may be parted; the spaces that hold together what stands beside them ("ça !", "12 000") may not.
pub fn blank(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\u{a0}' | '\u{202f}' | '\u{2007}')
}
/// Words as running text.
pub fn join<'a>(words: impl IntoIterator<Item = &'a str>) -> String {
    let mut out = String::new();
    for w in words {
        if spaced(&out, w) {
            out.push(' ')
        }
        out.push_str(w)
    }
    out
}

/// A word of a caption and when it is said (`Clip::words`): local time of the clip, like keyframes. The text of the caption is what is shown;
/// these say which part of it lights up when, by their order (`title_words`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CaptionWord {
    pub t: Time,
    pub dur: Time,
    pub text: String,
}
/// The part of `text` (bytes) that each word stands for. Words are looked for in order without regard to case and punctuation; a word that was
/// spelled differently takes what is left between its neighbours, one that was taken out takes nothing.
pub fn caption_spans(text: &str, words: &[CaptionWord]) -> Vec<std::ops::Range<usize>> {
    // letters of the text with their places
    let fold = |c: char| c.to_lowercase().next().unwrap_or(c);
    let letters: Vec<(char, usize, usize)> =
        text.char_indices().filter(|(_, c)| c.is_alphanumeric()).map(|(i, c)| (fold(c), i, i + c.len_utf8())).collect();
    let keys: Vec<Vec<char>> = words.iter().map(|w| w.text.chars().filter(|c| c.is_alphanumeric()).map(fold).collect()).collect();
    let mut found: Vec<Option<(usize, usize)>> = vec![None; words.len()];
    let mut at = 0;
    for (i, k) in keys.iter().enumerate() {
        if k.is_empty() || at >= letters.len() {
            continue;
        }
        // not further away than a few words: a misspelled one must not pull the rest along
        let reach = letters.len().min(at + 24 + k.len());
        let hit = (at..reach).find(|j| j + k.len() <= letters.len() && letters[*j..].iter().zip(k).all(|(l, c)| l.0 == *c));
        if let Some(j) = hit {
            found[i] = Some((j, j + k.len()));
            at = j + k.len()
        }
    }
    // unmatched words share what lies between matched ones
    let mut i = 0;
    while i < found.len() {
        if found[i].is_some() {
            i += 1;
            continue;
        }
        let end = (i..found.len()).find(|j| found[*j].is_some()).unwrap_or(found.len());
        let from = if i == 0 { 0 } else { found[i - 1].map_or(0, |f| f.1) };
        let to = if end < found.len() { found[end].map_or(letters.len(), |f| f.0) } else { letters.len() };
        let n = end - i;
        let total: usize = keys[i..end].iter().map(|k| k.len().max(1)).sum();
        let mut sum = 0;
        for j in i..end {
            let a = from + (to - from) * sum / total.max(1);
            sum += keys[j].len().max(1);
            let b = if j + 1 == end { to } else { from + (to - from) * sum / total.max(1) };
            found[j] = Some((a, b.max(a)))
        }
        i += n
    }
    found
        .into_iter()
        .map(|f| match f {
            Some((a, b)) if a < b => letters[a].1..letters[b - 1].2,
            Some((a, _)) => letters.get(a).map_or(text.len()..text.len(), |l| l.1..l.1),
            None => text.len()..text.len(),
        })
        .collect()
}
/// Word that is said at a local time: the last one that has begun, and whether it is still being said.
pub fn caption_word_at(words: &[CaptionWord], t: Time) -> Option<(usize, bool)> {
    let n = words.partition_point(|w| w.t <= t);
    let i = n.checked_sub(1)?;
    Some((i, t < words[i].t + words[i].dur))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn w(a: i64, b: i64, t: &str) -> Word {
        Word::new(Time::from_scale(a, 1000), Time::from_scale(b, 1000), t)
    }
    #[test]
    fn words_are_short_in_files() {
        let mut t = Transcript {
            language: "zh-Hans".into(),
            speakers: vec![Speaker { id: 1, name: "A".into(), ..Default::default() }],
            ..Default::default()
        };
        t.words = vec![
            w(0, 500, "你好，"),
            Word { confidence: 0.5, ..w(500, 900, "世界") },
            Word { speaker: 1, ..w(900, 1000, "a") },
            Word { edited: true, ..w(1000, 1200, "b") },
            Word { estimated: true, ..w(1200, 1300, "c") },
        ];
        let s = serde_json::to_string(&t).unwrap();
        assert!(s.contains(r#"[0,352800000,"你好，"]"#), "{s}");
        assert_eq!(serde_json::from_str::<Transcript>(&s).unwrap(), t);
        assert!(t.errors().is_none());
        // a newer file may say more about a word
        let more: Word = serde_json::from_str(r#"[0, 5, "x", 0.25, 2, true, {"y": 1}]"#).unwrap();
        assert_eq!((more.speaker, more.edited, more.confidence, more.estimated), (2, true, 0.25, false));
        for bad in ["[]", "[1,2]", r#"["a"]"#, "{}", "3"] {
            assert!(serde_json::from_str::<Word>(bad).is_err(), "{bad}")
        }
    }
    #[test]
    fn tidy_makes_it_sound() {
        let mut t = Transcript {
            words: vec![
                w(900, 800, "c"),
                w(0, 600, "a "),
                w(500, 700, "b"),
                w(700, 700, " "),
                Word { speaker: 9, confidence: 3.0, ..w(1000, 1100, "d  e") },
            ],
            ..Default::default()
        };
        assert!(t.errors().is_some());
        t.tidy();
        assert_eq!(t.errors(), None);
        let v: Vec<&str> = t.words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(v, ["a", "b", "c", "d e"]);
        assert_eq!((t.words[0].end, t.words[1].start), (Time::from_scale(500, 1000), Time::from_scale(500, 1000)));
        assert_eq!((t.words[3].confidence, t.words[3].speaker), (1.0, 0));
    }
    #[test]
    fn spaces_belong_to_scripts() {
        for (v, s) in [
            (vec!["Before", "sunrise,", "the", "valley"], "Before sunrise, the valley"),
            (vec!["日出", "之前，", "山谷", "里"], "日出之前，山谷里"),
            (vec!["用", "Rust", "写", "的", "editor"], "用Rust写的editor"),
            (vec!["안녕", "세상"], "안녕 세상"),
            (vec!["it", "is", "5", "%"], "it is 5%"),
            (vec!["“", "well", "”", "he", "said"], "“well” he said"),
        ] {
            assert_eq!(join(v), s)
        }
    }
    #[test]
    fn highlights_find_their_words() {
        let words = |v: &[&str]| {
            v.iter().enumerate().map(|(i, t)| CaptionWord { t: Time(i as i64 * 10), dur: Time(8), text: t.to_string() }).collect::<Vec<_>>()
        };
        let shown = |text: &str, v: &[&str]| caption_spans(text, &words(v)).into_iter().map(|r| text[r].to_string()).collect::<Vec<_>>();
        assert_eq!(shown("Before sunrise,\nthe valley", &["Before", "sunrise,", "the", "valley"]), ["Before", "sunrise", "the", "valley"]);
        assert_eq!(shown("第一缕光\n落在山顶", &["第一缕", "光", "落在", "山顶"]), ["第一缕", "光", "落在", "山顶"]);
        // respelled, taken out, repeated
        assert_eq!(shown("We had drove all", &["We", "had", "driven", "all"]), ["We", "had", "drove", "all"]);
        assert_eq!(shown("the cat the dog", &["the", "cat", "the", "dog"]), ["the", "cat", "the", "dog"]);
        assert_eq!(shown("a c", &["a", "b", "c"]), ["a", "", "c"]);
        assert_eq!(shown("", &["a"]), [""]);
        assert_eq!(shown("完全不同的字", &["hello", "world"]).concat().chars().count(), 6);
        let v = words(&["a", "b"]);
        assert_eq!(
            (caption_word_at(&v, Time(-1)), caption_word_at(&v, Time(0)), caption_word_at(&v, Time(9)), caption_word_at(&v, Time(10))),
            (None, Some((0, true)), Some((0, false)), Some((1, true)))
        );
    }
}
