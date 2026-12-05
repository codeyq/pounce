//! Finding words in what is said. Case, width, punctuation, and spaces between scripts make no difference.
use crate::text::{key, solid};
use crate::timeline::Said;
use std::ops::Range;

/// Letters of what is said, and the word each belongs to.
pub struct Index {
    letters: Vec<char>,
    word: Vec<u32>,
    words: usize,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    /// Words.
    pub words: Range<usize>,
    /// 1 = exactly what was looked for.
    pub score: f32,
}
impl Index {
    pub fn new<'a>(words: impl IntoIterator<Item = &'a str>) -> Index {
        let mut x = Index { letters: vec![], word: vec![], words: 0 };
        for (i, w) in words.into_iter().enumerate() {
            let k = key(w);
            // Latin words are apart
            if let (Some(a), Some(b)) = (x.letters.last(), k.first()) {
                if !solid(*a) && !solid(*b) {
                    x.letters.push(' ');
                    x.word.push(i as u32)
                }
            }
            x.word.extend(k.iter().map(|_| i as u32));
            x.letters.extend(k);
            x.words = i + 1
        }
        x
    }
    pub fn of(words: &[Said]) -> Index {
        Index::new(words.iter().map(|w| w.text.as_str()))
    }
    /// Everywhere the query is said, in order, without overlaps. Exactly: the letters, beginning where a word begins. `fuzzy`: about a quarter of
    /// the letters may differ; the best of hits that overlap.
    pub fn find(&self, query: &str, fuzzy: bool) -> Vec<Hit> {
        let q = Index::new(crate::text::tokens(query).iter().map(|s| s.as_str())).letters;
        if q.is_empty() || self.letters.is_empty() {
            return vec![];
        }
        let allowed = if fuzzy { if q.len() < 3 { 0 } else { (q.len() / 4).max(1) } } else { 0 };
        let raw = if allowed == 0 { self.exact(&q) } else { self.near(&q, allowed) };
        raw.into_iter()
            .map(|(r, d)| Hit {
                words: self.word[r.start] as usize..self.word[r.end - 1] as usize + 1,
                score: 1.0 - d as f32 / q.len() as f32,
            })
            .collect()
    }
    fn begins(&self, i: usize) -> bool {
        solid(self.letters[i]) || i == 0 || self.letters[i - 1] == ' ' || solid(self.letters[i - 1])
    }
    fn exact(&self, q: &[char]) -> Vec<(Range<usize>, usize)> {
        let mut out = vec![];
        let mut i = 0;
        while i + q.len() <= self.letters.len() {
            if self.letters[i] == q[0] && self.letters[i..i + q.len()] == *q && self.begins(i) {
                out.push((i..i + q.len(), 0));
                i += q.len()
            } else {
                i += 1
            }
        }
        out
    }
    /// Sellers: edit distance of the query to any stretch that begins where a word does; from[j] is where the stretch that ends here began.
    fn near(&self, q: &[char], most: usize) -> Vec<(Range<usize>, usize)> {
        self.near_ending(q, most, &|_| true)
    }
    /// The same of stretches that end where `ends` lets them: what may end there is chosen before the nearest of those that overlap is.
    fn near_ending(&self, q: &[char], most: usize, ends: &dyn Fn(usize) -> bool) -> Vec<(Range<usize>, usize)> {
        const FAR: usize = usize::MAX / 2;
        let m = q.len();
        // (a stretch that begins in the middle of a word is no beginning, however near it is)
        let start = |j: usize| if j < self.letters.len() && self.letters[j] != ' ' && self.begins(j) { 0 } else { FAR };
        let mut row: Vec<(usize, usize)> = (0..=m).map(|i| (start(0) + i, 0)).collect();
        let mut found: Vec<(Range<usize>, usize)> = vec![];
        for (j, c) in self.letters.iter().enumerate() {
            let mut diag = row[0];
            row[0] = if start(j + 1) == 0 { (0, j + 1) } else { (row[0].0 + 1, row[0].1) };
            for i in 1..=m {
                let up = row[i];
                let sub = (diag.0 + (q[i - 1] != *c) as usize, diag.1);
                let del = (row[i - 1].0 + 1, row[i - 1].1);
                let ins = (up.0 + 1, up.1);
                row[i] = sub.min(ins).min(del);
                diag = up
            }
            let (d, from) = row[m];
            if d <= most && from < j + 1 && ends(j + 1) {
                found.push((from..j + 1, d));
            }
        }
        // the nearest first, and nothing over it: whatever is left out lies over something as near
        found.sort_by_key(|(r, d)| (*d, r.start, r.end));
        let mut out: std::collections::BTreeMap<usize, (usize, usize)> = Default::default();
        for (r, d) in found {
            let free = out.range(..r.end).next_back().is_none_or(|(_, (end, _))| *end <= r.start);
            if free {
                out.insert(r.start, (r.end, d));
            }
        }
        out.into_iter().map(|(a, (b, d))| (a..b, d)).collect()
    }
    /// Letters that are looked at.
    pub fn len(&self) -> usize {
        self.letters.iter().filter(|c| **c != ' ').count()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Everywhere a text is said with at most `share` of its letters otherwise, in order, the nearest of those that overlap.
    pub fn within(&self, text: &str, share: f32) -> Vec<Hit> {
        let q = Index::new(crate::text::tokens(text).iter().map(|s| s.as_str())).letters;
        if q.is_empty() || self.letters.is_empty() {
            return vec![];
        }
        let most = (q.len() as f32 * share) as usize;
        // whole words: a stretch ends where a word does (looked at before the nearest is chosen: one that ends inside a word would hide a whole one)
        let ends = |e: usize| e == self.letters.len() || self.letters[e] == ' ' || solid(self.letters[e]) || solid(self.letters[e - 1]);
        self.near_ending(&q, most, &ends).into_iter().map(|(r, d)| Hit { words: self.word[r.start] as usize..self.word[r.end - 1] as usize + 1, score: 1.0 - d as f32 / q.len() as f32 }).collect()
    }
    /// The stretch of words that is closest to a longer text, and how close: 1 = the same.
    pub fn closest(&self, text: &str) -> Option<Hit> {
        let q = Index::new(crate::text::tokens(text).iter().map(|s| s.as_str())).letters;
        if q.is_empty() || self.letters.is_empty() {
            return None;
        }
        let best = self.near(&q, q.len() / 2).into_iter().min_by_key(|x| x.1)?;
        Some(Hit {
            words: self.word[best.0.start] as usize..self.word[best.0.end - 1] as usize + 1,
            score: 1.0 - best.1 as f32 / q.len() as f32,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    fn find(words: &[&str], q: &str, fuzzy: bool) -> Vec<Range<usize>> {
        Index::new(words.iter().copied()).find(q, fuzzy).into_iter().map(|h| h.words).collect()
    }
    #[test]
    fn exactly() {
        let w = ["Before", "sunrise,", "the", "valley", "is", "silent.", "The", "Sun", "rises."];
        assert_eq!(find(&w, "the", false), [2..3, 6..7]);
        assert_eq!(find(&w, "SUNRISE the", false), [1..3]);
        assert_eq!(find(&w, "sun", false), [1..2, 7..8], "the beginning of a word");
        assert_eq!(find(&w, "rise", false), [8..9], "not the middle of one");
        assert!(find(&w, "valley the", false).is_empty() && find(&w, " ", false).is_empty() && find(&w, "!?", false).is_empty());
        let z = ["日出", "之前，", "山谷", "里", "一片", "寂静。", "用", "Rust", "写"];
        assert_eq!(find(&z, "之前山谷", false), [1..3]);
        assert_eq!(find(&z, "谷里", false), [2..4], "inside of a word where words have no spaces");
        assert_eq!(find(&z, "用 rust 写", false), [6..9]);
        assert_eq!(find(&z, "ＲＵＳＴ", false), [7..8]);
    }
    #[test]
    fn about() {
        let w = ["We", "had", "driven", "all", "night", "to", "see", "this"];
        assert_eq!(find(&w, "drivin all nite", true), [2..5]);
        assert!(find(&w, "drivin all nite", false).is_empty());
        assert!(find(&w, "submarine", true).is_empty());
        assert_eq!(find(&w, "to", true), [5..6], "short words are looked for exactly");
        // more or less at the beginning of a word; not from its middle on
        assert_eq!((find(&["acaa"], "caa", true), find(&["the", "ssummit"], "summit", true), find(&["xxsummit"], "summit", true)), (vec![0..1], vec![1..2], vec![]));
        let h = Index::new(w).closest("had driving all the night").unwrap();
        assert!(h.words == (1..5) && h.score > 0.7, "{h:?}");
        assert!(Index::new(w).closest("完全不同").is_none());
    }
    proptest! {
        /// Hits are those that looking at every place finds.
        #[test]
        fn hits_are_the_truth(words in prop::collection::vec("[ab]{1,3}", 1..20), q in prop::collection::vec("[ab]{1,3}", 1..3)) {
            let v: Vec<&str> = words.iter().map(|s| s.as_str()).collect();
            let hits = find(&v, &q.join(" "), false);
            let mut truth = vec![];
            let mut i = 0;
            while i + q.len() <= v.len() {
                let n = q.len() - 1;
                if v[i..i + n].iter().zip(&q).all(|(a, b)| a == b) && v[i + n].starts_with(q[n].as_str()) {
                    truth.push(i..i + q.len());
                    i += q.len()
                } else {
                    i += 1
                }
            }
            prop_assert_eq!(hits, truth);
        }
        /// Nothing that is near enough anywhere is left out, and nothing is found that is not.
        #[test]
        fn near_hits_are_the_truth(words in prop::collection::vec("[abc]{1,4}", 1..12), q in "[abc]{3,8}") {
            let v: Vec<&str> = words.iter().map(|s| s.as_str()).collect();
            let hits = find(&v, &q, true);
            let letters: Vec<char> = words.join(" ").chars().collect();
            let word_of: Vec<usize> = letters.iter().scan(0, |n, c| { let w = *n; *n += (*c == ' ') as usize; Some(w) }).collect();
            let q: Vec<char> = q.chars().collect();
            let distance = |s: &[char]| {
                let mut row: Vec<usize> = (0..=q.len()).collect();
                for (j, c) in s.iter().enumerate() {
                    let mut diag = std::mem::replace(&mut row[0], j + 1);
                    for i in 1..=q.len() {
                        let up = row[i];
                        row[i] = (diag + (q[i - 1] != *c) as usize).min(row[i - 1] + 1).min(up + 1);
                        diag = up
                    }
                }
                row[q.len()]
            };
            let mut near = vec![];
            for a in (0..letters.len()).filter(|a| letters[*a] != ' ' && (*a == 0 || letters[*a - 1] == ' ')) {
                for b in (a + 1..=letters.len()).filter(|b| letters[*b - 1] != ' ') {
                    if distance(&letters[a..b]) <= (q.len() / 4).max(1) {
                        near.push(word_of[a]..word_of[b - 1] + 1)
                    }
                }
            }
            for n in &near {
                prop_assert!(hits.iter().any(|h| h.start < n.end && n.start < h.end), "{:?} is near and not found: {:?} in {:?}", n, hits, words);
            }
            for h in &hits {
                prop_assert!(near.contains(h), "{:?} is found and not near: {:?} in {:?}", h, near, words);
            }
        }
        #[test]
        fn near_hits_are_near(words in prop::collection::vec("[abc]{1,4}", 1..20), q in "[abc]{3,8}") {
            let v: Vec<&str> = words.iter().map(|s| s.as_str()).collect();
            let x = Index::new(v.iter().copied());
            for h in x.find(&q, true) {
                prop_assert!(h.words.end <= v.len() && h.words.start < h.words.end && h.score >= 0.6, "{:?}", h);
            }
            for w in x.find(&q, true).windows(2) {
                prop_assert!(w[0].words.start <= w[1].words.start);
            }
        }
    }
}
