//! Takes of a script (txt-script-align): every place in the recordings where a line of it is said, how well, the best first. A line is looked
//! for in each transcript with up to two fifths of its letters wrong (what a recogniser mishears, words left out or added). A short line ("Yes.")
//! is believed only beside a neighbour of the script that is said right before or after it in the same recording: alone it is said everywhere.
//! Where two lines claim the same words, the one that fits better keeps them.
use crate::filler;
use crate::search::Index;
use crate::timeline::Said;
use pn_base::*;
use pn_model::{MediaItem, Transcript};
use rayon::prelude::*;
use std::ops::Range;
use std::sync::Arc;

/// What a hit must have of the letters of its line.
pub const ENOUGH: f32 = 0.6;
/// Lines that say less than this many letters of English need a neighbour: four words.
pub const SHORT: usize = 18;
/// How many letters of English a letter says: a character of Chinese is most of a word, a syllable of Japanese or Korean two or three letters.
fn says(c: char) -> usize {
    match c as u32 {
        0x3040..=0x30ff | 0x31f0..=0x31ff | 0x1100..=0x11ff | 0xac00..=0xd7af => 2,
        _ if crate::text::solid(c) => 3,
        _ => 1,
    }
}
/// Words between a short line and its neighbour.
const NEAR: usize = 6;

/// One reading of a line: the transcript (index), its words, how well they fit (1 = letter for letter).
#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    pub take: usize,
    pub words: Range<usize>,
    pub score: f32,
}
/// For each line, its reads in all transcripts, the best first (equals: in the order of the transcripts, then of time).
pub fn reads(lines: &[String], all: &[(Arc<MediaItem>, Arc<Transcript>)], stop: &(dyn Fn() -> bool + Sync)) -> Result<Vec<Vec<Read>>> {
    let letters: Vec<usize> = lines.iter().map(|l| crate::text::tokens(l).iter().flat_map(|w| crate::text::key(w)).map(says).sum()).collect();
    // per transcript, per line: hits
    let found: Vec<Vec<Vec<Read>>> = all
        .par_iter()
        .enumerate()
        .map(|(k, (_, t))| {
            let x = Index::new(t.words.iter().map(|w| w.text.as_str()));
            lines
                .iter()
                .map(|l| {
                    if stop() {
                        return vec![];
                    }
                    x.within(l, 1.0 - ENOUGH).into_iter().filter(|h| h.score >= ENOUGH).map(|h| Read { take: k, words: h.words, score: h.score }).collect()
                })
                .collect()
        })
        .collect();
    ensure!(!stop(), "cancelled");
    let mut out: Vec<Vec<Read>> = vec![vec![]; lines.len()];
    let all_words: Vec<&Transcript> = all.iter().map(|(_, t)| &**t).collect();
    let beside = |i: usize, r: &Read, hits: &[(usize, Read)]| {
        hits.iter().any(|(j, k)| {
            (*j + 1 == i && k.words.end <= r.words.start + 1 && r.words.start <= k.words.end + NEAR) || (i + 1 == *j && r.words.end <= k.words.start + 1 && k.words.start <= r.words.end + NEAR)
        })
    };
    for per in found {
        let all: Vec<(usize, Read)> = per.into_iter().enumerate().flat_map(|(i, v)| v.into_iter().map(move |r| (i, r))).collect();
        // a short line beside a neighbour of the script, or not at all
        let mut claims: Vec<(usize, Read)> = all.iter().filter(|(i, r)| letters[*i] >= SHORT || beside(*i, r, &all)).cloned().collect();
        // a word is of one line: the better claim keeps it (of equals, the longer line), the other loses what it reached into
        claims.sort_by(|a, b| b.1.score.total_cmp(&a.1.score).then(letters[b.0].cmp(&letters[a.0])).then(a.0.cmp(&b.0)).then(a.1.words.start.cmp(&b.1.words.start)));
        let mut kept: Vec<(usize, Read)> = vec![];
        for (i, mut r) in claims {
            let whole = r.words.len();
            for (_, k) in &kept {
                if k.words.start <= r.words.start && k.words.end > r.words.start {
                    r.words.start = k.words.end
                }
                if k.words.start < r.words.end && k.words.end >= r.words.end {
                    r.words.end = k.words.start
                }
            }
            let free = kept.iter().all(|(_, k)| k.words.end <= r.words.start || r.words.end <= k.words.start);
            if r.words.start < r.words.end && free && r.words.len() * 3 >= whole * 2 {
                kept.push((i, r))
            }
        }
        // a line that was not found between its two neighbours, which were: the words between them, where they are like it
        let mut more = vec![];
        for (i, a) in kept.iter().filter(|(i, _)| *i + 2 < lines.len()) {
            let Some((_, b)) = kept.iter().find(|(j, b)| *j == i + 2 && b.words.start > a.words.end) else { continue };
            if kept.iter().any(|(j, _)| *j == i + 1) || b.words.start - a.words.end > 3 * lines[i + 1].split_whitespace().count() + 2 {
                continue;
            }
            let said = crate::text::key(&words_of(&all_words[a.take], a.words.end..b.words.start));
            let want = crate::text::key(&lines[i + 1]);
            let score = 1.0 - distance(&said, &want) as f32 / want.len().max(1) as f32;
            // where the script puts it, a line that was heard in part (a word not heard, "No" of "No way.") is believed by a word of its own
            if score >= ENOUGH || shares_a_word(&all_words[a.take], a.words.end..b.words.start, &lines[i + 1]) {
                more.push((i + 1, Read { take: a.take, words: a.words.end..b.words.start, score }))
            }
        }
        for (i, r) in kept.into_iter().chain(more) {
            out[i].push(r)
        }
    }
    for v in &mut out {
        v.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.take.cmp(&b.take)).then(a.words.start.cmp(&b.words.start)));
    }
    Ok(out)
}

/// Sentences that are looked at for what is said again.
const SENTENCES: usize = 600;
/// A breath between two sentences.
pub const BREATH: Time = Time(Time::SECOND.0 * 7 / 10);
/// How alike two of them are when one is the other said again.
const AGAIN: f32 = 0.55;
/// Words that tell the beginning of a line from anything else that is said.
const EARLY: usize = 3;
/// And when both say the same.
const SAME: f32 = 0.85;

/// A sentence ends with this word.
fn ends(word: &str) -> bool {
    word.trim_end_matches(['"', '”', '’', ')']).ends_with(['.', '?', '!', '…', '。', '？', '！'])
}
/// Words in sentences: up to a mark that ends one, or to a breath.
pub fn sentences(t: &Transcript) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = vec![];
    let mut from = 0;
    for i in 0..t.words.len() {
        if ends(&t.words[i].text) || t.words.get(i + 1).is_none_or(|n| n.start - t.words[i].end >= BREATH) {
            out.push(from..i + 1);
            from = i + 1;
        }
    }
    out
}
/// Words of a transcript as the search for fillers takes them.
pub fn said(m: &MediaItem, t: &Transcript, r: Range<usize>) -> Vec<Said> {
    let one = |i: usize| {
        let w = &t.words[i];
        Said { start: w.start, end: w.end, text: w.text.clone(), confidence: w.confidence, speaker: w.speaker, estimated: w.estimated, clip: 0, track: 0, media: m.id, stream: t.stream, word: i }
    };
    r.map(one).collect()
}
/// What is said more than once: the line, and every sentence that is a reading of it (the transcript, its words).
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    pub said: Vec<(usize, Range<usize>)>,
}
/// A sentence without its fillers, and without what was begun again.
struct Sentence {
    at: (usize, Range<usize>),
    text: String,
    key: Vec<char>,
    words: usize,
    /// It ends with a mark, as a sentence does.
    ends: bool,
}
impl Sentence {
    fn of(take: usize, m: &MediaItem, t: &Transcript, r: Range<usize>, tongues: &filler::Tongues) -> Sentence {
        let found = filler::find(&said(m, t, r.clone()), tongues, false, true, &[]);
        let mut left: Vec<usize> = r.clone().filter(|i| !found.iter().any(|f| (f.from..f.to).contains(&(i - r.start)))).collect();
        let key = |i: &usize| crate::text::key(&t.words[*i].text);
        // the longest beginning that is said again right behind it
        while let Some(n) = (2..=left.len() / 2).rev().find(|n| left[..*n].iter().map(key).eq(left[*n..2 * n].iter().map(key))) {
            left.drain(..n);
        }
        let text = pn_model::transcript::join(left.iter().map(|i| t.words[*i].text.as_str()));
        let ends = left.last().is_some_and(|i| ends(&t.words[*i].text));
        Sentence { at: (take, r), key: crate::text::key(&text), words: crate::text::units(&text).len(), text, ends }
    }
    /// The other one begins as all of this does, and goes on by more than a word.
    fn begins(&self, o: &Sentence) -> bool {
        let n = self.key.len();
        o.words >= self.words + 2 && o.key.len() > n && distance(&self.key, &o.key[..n]) * 8 <= n
    }
    /// Somebody stopped here in the middle of what the other one says: it does not end as a sentence, or a good part of the other is missing.
    fn stops(&self, o: &Sentence) -> bool {
        self.begins(o) && (!self.ends && o.ends || o.words * 3 >= self.words * 4)
    }
}
/// What is said more than once, in the order in which it is said first: the lines of takes without a script. Of its readings the line is the one that is most like the others,
/// among those that did not stop in the middle: most takes may have been flubbed.
pub fn repeated(all: &[(Arc<MediaItem>, Arc<Transcript>)], stop: &(dyn Fn() -> bool + Sync)) -> Result<Vec<Line>> {
    let tongues: filler::Tongues = all.iter().map(|(m, t)| ((m.id, t.stream), t.language.clone())).collect();
    let sentence = |(k, (m, t)): (usize, &(Arc<MediaItem>, Arc<Transcript>))| sentences(t).into_iter().map(|r| Sentence::of(k, m, t, r, &tongues)).collect::<Vec<_>>();
    let (mut v, few): (Vec<Sentence>, Vec<Sentence>) = all.iter().enumerate().flat_map(sentence).partition(|s| s.key.iter().map(|c| says(*c)).sum::<usize>() >= SHORT);
    v.truncate(SENTENCES);
    let like = |a: &Sentence, b: &Sentence| {
        let (s, l) = (a.key.len().min(b.key.len()), a.key.len().max(b.key.len()));
        if s * 2 < l { 0.0 } else { 1.0 - distance(&a.key, &b.key) as f32 / l.max(1) as f32 }
    };
    let rows: Vec<Vec<f32>> = (0..v.len()).into_par_iter().map(|i| if stop() { vec![] } else { (0..v.len()).map(|j| if i == j { 0.0 } else { like(&v[i], &v[j]) }).collect() }).collect();
    ensure!(!stop(), "cancelled");
    // (somebody may stop early: little of the line is left then)
    let again = |i: usize, j: usize| rows[i][j] >= AGAIN || [(i, j), (j, i)].iter().any(|(a, b)| !v[*a].ends && v[*a].begins(&v[*b]));
    let mut of: Vec<bool> = vec![false; v.len()];
    let mut groups: Vec<Vec<usize>> = vec![];
    for i in 0..v.len() {
        if !std::mem::replace(&mut of[i], true) {
            let more: Vec<usize> = (i + 1..v.len()).filter(|j| !of[*j] && again(i, *j)).collect();
            more.iter().for_each(|j| of[*j] = true);
            groups.push([vec![i], more].concat())
        }
    }
    let line = |g: &Vec<usize>| {
        // (a whole sentence that many say is one, also where somebody once said more)
        let part = |i: usize| {
            let whole = g.iter().filter(|j| v[i].stops(&v[**j])).count();
            let so = 1 + g.iter().filter(|j| rows[i][**j] >= SAME).count();
            whole > 0 && (!v[i].ends || whole * 3 >= so)
        };
        let all: Vec<usize> = g.iter().copied().filter(|i| !part(*i)).collect();
        let sum = |i: usize| all.iter().map(|j| rows[i][*j]).sum::<f32>();
        let i = all.iter().copied().max_by(|a, b| sum(*a).total_cmp(&sum(*b)).then(b.cmp(a)))?;
        // (a few words are no line, and may be the beginning of one)
        let early = few.iter().filter(|s| !s.ends && s.words >= EARLY && s.begins(&v[i]));
        Some(Line { text: v[i].text.clone(), said: g.iter().map(|i| &v[*i]).chain(early).map(|s| s.at.clone()).collect() })
    };
    Ok(groups.iter().filter_map(line).filter(|l| l.said.len() > 1).collect())
}
/// A word of the line is said among these words, letter for letter (fillers of one or two letters do not count).
fn shares_a_word(t: &Transcript, r: Range<usize>, line: &str) -> bool {
    let own: Vec<Vec<char>> = crate::text::tokens(line).iter().map(|w| crate::text::key(w)).filter(|k| !k.is_empty()).collect();
    t.words[r].iter().map(|w| crate::text::key(&w.text)).any(|k| !k.is_empty() && own.contains(&k) && !matches!(k.iter().collect::<String>().as_str(), "um" | "uh" | "eh" | "ah" | "a"))
}
fn words_of(t: &Transcript, r: Range<usize>) -> String {
    t.words[r].iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
}
/// Letters to change, add or leave out to make one the other.
fn distance(a: &[char], b: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = (diag + usize::from(x != y)).min(up + 1).min(row[j] + 1);
            diag = up;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::tests::transcript;
    fn of(words: &str) -> (Arc<MediaItem>, Arc<Transcript>) {
        let v: Vec<&str> = words.split(' ').collect();
        (Arc::new(MediaItem::default()), Arc::new(transcript(&v)))
    }
    #[test]
    fn every_read_of_a_line_and_short_ones_by_their_neighbours() {
        let lines: Vec<String> = ["We had driven all night to see this.", "Yes.", "It was cold up there on the ridge."].iter().map(|s| s.to_string()).collect();
        let all = [
            of("action we had driven all nite to see this yes it was cold up there on the ridge cut"),
            of("um we had driven all night to see this okay again we had driven all night to see the sea yes yes it was cold up there on that ridge"),
            of("yes I said yes but nobody asked"),
        ];
        let r = reads(&lines, &all, &|| false).unwrap();
        // the first line: three times, the exact one first, then the better (a misheard word costs less than "the sea" for "this")
        assert_eq!(r[0].iter().map(|x| (x.take, x.words.clone())).collect::<Vec<_>>(), [(1, 1..9), (1, 11..19), (0, 1..9)]);
        // "yes" counts only beside its neighbours, not in the third recording; "yes yes" of the second is two reads, each beside one
        assert!(r[1].iter().all(|x| x.take != 2), "{:?}", r[1]);
        assert_eq!(r[1].iter().map(|x| (x.take, x.words.clone())).collect::<Vec<_>>(), [(0, 9..10), (1, 20..21), (1, 21..22)]);
        assert_eq!(r[2].len(), 2);
        assert!(reads(&lines, &all, &|| true).is_err());
    }
    /// Without a script: what is said again is a line, in the words that most of the takes have; what is said once is none.
    #[test]
    fn what_is_said_again_is_a_line() {
        let all = [
            of("we had driven all night to see this."),
            of("um we had we had driven all night to see this."),
            of("we had driven all night to see the sea. and then nobody came to open the gate."),
            of("we had driven all night to see this. cut."),
        ];
        assert_eq!(lines(&all), ["we had driven all night to see this."]);
        assert!(repeated(&all[..1], &|| false).unwrap().is_empty() && repeated(&all, &|| true).is_err());
    }
    fn lines(all: &[(Arc<MediaItem>, Arc<Transcript>)]) -> Vec<String> {
        repeated(all, &|| false).unwrap().into_iter().map(|l| l.text).collect()
    }
    /// Most takes may be flubbed: stopped in the middle (early, late, with a full stop of the recogniser), begun again, with fillers. The line is what they were to say; and
    /// what many say as a whole stays one where somebody goes on once.
    #[test]
    fn the_line_is_what_was_to_be_said() {
        let whole = "we had driven all night to see this.";
        for stop in ["we had driven all night", "we had driven all night.", "we had driven all night we had driven all night", "um we had driven uh all night to see this.", "we had driven all", "we had driven all night to"] {
            let v = lines(&[of(stop), of(stop), of(stop), of(whole)]);
            assert_eq!(v, [whole], "{stop}");
        }
        let more = "we had driven all night to see this today.";
        assert_eq!(lines(&[of(whole), of(whole), of(more)]), [whole]);
        let more = "we had driven all night to see this and nobody was there at all.";
        assert_eq!(lines(&[of(whole), of(more), of(whole), of(whole), of(whole)]), [whole]);
        // two lines of which one begins as the other
        let short = "we had driven all night.";
        let r = repeated(&[of(short), of(short), of(short), of("then we slept until the evening of the next day.")], &|| false).unwrap();
        assert_eq!((r.len(), r[0].text.as_str(), r[0].said.len()), (1, short, 3));
    }
    /// A line of seven characters says as much as four words: it is found by itself. "好的" is said everywhere.
    #[test]
    fn a_line_without_spaces_by_itself() {
        let lines: Vec<String> = ["火车六点离开车站", "好的"].iter().map(|s| s.to_string()).collect();
        let r = reads(&lines, &[of("嗯 火 车 六 点 离 开 车 站"), of("好 的 我 知 道 了")], &|| false).unwrap();
        assert_eq!(r[0].iter().map(|x| (x.take, x.words.clone())).collect::<Vec<_>>(), [(0, 1..9)]);
        assert!(r[1].is_empty(), "{:?}", r[1]);
    }
    /// A word is of one line: a line said letter for letter keeps its words, and a longer one that was misheard around them is no read here.
    #[test]
    fn a_word_is_of_one_line() {
        let lines: Vec<String> = ["No way to cross the river.", "We had no way to cross the river that night."].iter().map(|s| s.to_string()).collect();
        let r = reads(&lines, &[of("we hed no way to cross the river that night")], &|| false).unwrap();
        assert_eq!(r[0].iter().map(|x| x.words.clone()).collect::<Vec<_>>(), [2..8]);
        assert!(r[1].iter().all(|x| x.words.end <= 2 || x.words.start >= 8), "{:?}", r[1]);
    }
    /// A read ends where a word does: "this" in "thistles" is not said letter for letter.
    #[test]
    fn a_read_ends_where_a_word_ends() {
        let lines: Vec<String> = vec!["We had driven all night to see this.".into()];
        let r = reads(&lines, &[of("we had driven all night to see thistles")], &|| false).unwrap();
        assert_eq!(r[0].iter().map(|x| x.words.clone()).collect::<Vec<_>>(), [0..8]);
        assert!(r[0][0].score < 0.95, "{:?}", r[0]);
    }
    /// A line of which a word was not heard, between its neighbours: the word that was is the line; a filler there is not.
    #[test]
    fn a_line_heard_in_part_between_its_neighbours() {
        let lines: Vec<String> = ["We had driven all night to see this.", "No way.", "It was cold up there on the ridge."].iter().map(|s| s.to_string()).collect();
        let all = [of("we had driven all night to see this no it was cold up there on the ridge"), of("we had driven all night to see this um it was cold up there on the ridge")];
        let r = reads(&lines, &all, &|| false).unwrap();
        assert_eq!(r[1].iter().map(|x| (x.take, x.words.clone())).collect::<Vec<_>>(), [(0, 8..9)]);
        assert_eq!((r[0].len(), r[2].len()), (2, 2));
    }
}
