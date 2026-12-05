//! Takes of a script (txt-script-align): every place in the recordings where a line of it is said, how well, the best first. A line is looked
//! for in each transcript with up to two fifths of its letters wrong (what a recogniser mishears, words left out or added). A short line ("Yes.")
//! is believed only beside a neighbour of the script that is said right before or after it in the same recording: alone it is said everywhere.
//! Where two lines claim the same words, the one that fits better keeps them.
use crate::search::Index;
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
