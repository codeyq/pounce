//! A script on paper: which words of the recordings say each of its lines.
use crate::search::Index;
use pn_base::*;
use pn_model::{MediaItem, Transcript};
use rayon::prelude::*;
use std::ops::Range;
use std::sync::Arc;

/// Lines that are found at least this well are used.
pub const ENOUGH: f32 = 0.65;

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    /// Index in the list of transcripts, words, how well it fits.
    pub found: Option<(usize, Range<usize>, f32)>,
}
/// Lines of a document; headings, speaker names ("Anna:") and what is in brackets are not looked for.
pub fn lines_of(document: &str) -> Vec<String> {
    document
        .lines()
        .map(|l| {
            let l = l.trim().trim_start_matches(['#', '-', '*', '>', '•']).trim();
            let l = match l.split_once([':', '：']) {
                Some((who, rest)) if !rest.trim().is_empty() && who.chars().count() <= 16 && !who.contains([' ', ',', '，', '.']) => {
                    rest.trim()
                }
                _ => l,
            };
            if l.starts_with(['(', '[', '（', '【']) && l.ends_with([')', ']', '）', '】']) { String::new() } else { l.to_string() }
        })
        .filter(|l| !l.is_empty())
        .collect()
}
/// The words that say each line. A line that is said several times takes the take that fits best, the first of equals.
pub fn find(lines: &[String], all: &[(Arc<MediaItem>, Arc<Transcript>)], stop: &(dyn Fn() -> bool + Sync)) -> Result<Vec<Line>> {
    let index: Vec<Index> = all.par_iter().map(|(_, t)| Index::new(t.words.iter().map(|w| w.text.as_str()))).collect();
    let out: Vec<Line> = lines
        .par_iter()
        .map(|l| {
            if stop() {
                return Line { text: l.clone(), found: None };
            }
            let mut best: Option<(usize, Range<usize>, f32)> = None;
            for (i, x) in index.iter().enumerate() {
                if let Some(h) = x.closest(l).filter(|h| h.score >= ENOUGH && best.as_ref().is_none_or(|b| h.score > b.2)) {
                    best = Some((i, h.words, h.score))
                }
            }
            Line { text: l.clone(), found: best }
        })
        .collect();
    ensure!(!stop(), "cancelled");
    Ok(out)
}
/// Media time of a run of words with handles that do not reach into the words around it: at most to the middle of the pauses.
pub fn span(t: &Transcript, r: &Range<usize>, handle: Time) -> (Time, Time) {
    let (a, b) = (&t.words[r.start], &t.words[r.end - 1]);
    let lo = r.start.checked_sub(1).map_or(Time::ZERO, |i| t.words[i].end + (a.start - t.words[i].end) / 2);
    let hi = t.words.get(r.end).map_or(Time(i64::MAX / 4), |n| b.end + (n.start - b.end) / 2);
    ((a.start - handle).max(lo).min(a.start), (b.end + handle).min(hi).max(b.end))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::tests::{ms, transcript};
    fn of(words: &str) -> (Arc<MediaItem>, Arc<Transcript>) {
        let v: Vec<&str> = words.split(' ').collect();
        (Arc::new(MediaItem::default()), Arc::new(transcript(&v)))
    }
    #[test]
    fn a_script_is_found_line_by_line() {
        let all = [
            of("so we had driven all nite to see this valley it was cold"),
            of("we had driven all night to see this and the sea was open"),
        ];
        let doc = "# Scene 1\nAnna: We had driven all night to see this.\n(pause)\n\n- it was cold\nNobody ever said this line of text\n";
        let l = lines_of(doc);
        assert_eq!(l, ["Scene 1", "We had driven all night to see this.", "it was cold", "Nobody ever said this line of text"]);
        let v = find(&l, &all, &|| false).unwrap();
        assert_eq!(v[1].found.as_ref().map(|f| (f.0, f.1.clone())), Some((1, 0..8)));
        assert_eq!(v[2].found.as_ref().map(|f| (f.0, f.1.clone())), Some((0, 10..13)));
        assert!(v[0].found.is_none() && v[3].found.is_none());
        assert!(find(&l, &all, &|| true).is_err());
        assert_eq!(lines_of("日出：山谷里"), ["山谷里"]);
        assert_eq!(lines_of("As she said: yes"), ["As she said: yes"]);
    }
    #[test]
    fn handles_stay_in_the_pauses() {
        let t = transcript(&["a", "b", "c"]);
        assert_eq!(span(&t, &(1..2), ms(50)), (ms(550), ms(950)));
        assert_eq!(span(&t, &(1..2), ms(500)), (ms(500), ms(1000)));
        assert_eq!(span(&t, &(0..3), ms(500)), (ms(0), ms(1900)));
    }
}
