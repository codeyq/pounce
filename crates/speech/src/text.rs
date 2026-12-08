//! Words as text: what counts as the same, counting, tokens of typed text, spelling a transcript anew.
use pn_base::*;
use pn_model::Word;
use pn_model::transcript::{is_hangul, is_wide};
use std::collections::HashMap;

// ------------------------------------------------------------------ sameness
/// Letters without regard to case, width and punctuation.
pub fn fold(c: char) -> Option<char> {
    // full-width forms are the same letters
    let c = match c as u32 {
        v @ 0xFF01..=0xFF5E => char::from_u32(v - 0xFEE0).unwrap_or(c),
        _ => c,
    };
    let c = if c == '’' { '\'' } else { c };
    if c.is_alphanumeric() { c.to_lowercase().next() } else { None }
}
pub fn key(s: &str) -> Vec<char> {
    s.chars().filter_map(fold).collect()
}
/// A letter that is a word by itself.
pub fn solid(c: char) -> bool {
    is_wide(c) && !is_hangul(c) && !matches!(c as u32, 0xFF01..=0xFF5E)
}

// ------------------------------------------------------------------ tokens
/// Typed text as words: runs of letters, single characters of scripts without spaces; punctuation stays with what it follows (opening
/// punctuation with what comes after it).
pub fn tokens(s: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut open = String::new();
    // whether the next letter goes on with the last token
    let mut on = false;
    let mut before = ' ';
    for c in s.chars() {
        if c.is_whitespace() {
            on = false;
        } else if solid(c) && c.is_alphanumeric() {
            out.push(std::mem::take(&mut open) + &c.to_string());
            on = false;
        } else if c.is_alphanumeric()
            || matches!(c, '\'' | '’' | '-' | '_' | '.' | ',' | '&' | '+' | '@' | '/') && on && before.is_alphanumeric()
        {
            match out.last_mut().filter(|_| on) {
                Some(l) => l.push(c),
                None => out.push(std::mem::take(&mut open) + &c.to_string()),
            }
            on = true;
        } else if "([{“‘「『（【《〈〔［｛«¿¡".contains(c) {
            open.push(c);
            on = false;
        } else {
            match out.last_mut() {
                Some(l) => l.push(c),
                None => open.push(c),
            }
            // a letter directly behind a dot or comma goes on ("3.5"), behind other punctuation it does not
            on &= matches!(c, '.' | ',' | '%' | '’' | '\'');
        }
        before = c;
    }
    if !open.is_empty() {
        match out.last_mut() {
            Some(l) => l.push_str(&open),
            None => out.push(open),
        }
    }
    out
}
/// The words of a text by what they say, one per character in scripts without spaces: what error rates are counted in.
pub fn units(s: &str) -> Vec<String> {
    tokens(s).iter().map(|t| key(t).into_iter().collect::<String>()).filter(|t| !t.is_empty()).collect()
}
/// Steps from one list to the other: substitutions, insertions and deletions.
pub fn distance<T: PartialEq>(a: &[T], b: &[T]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = (up + 1).min(row[j] + 1).min(diag + (x != y) as usize);
            diag = up;
        }
    }
    row[b.len()]
}
/// Word error rate (character error rate in scripts without spaces).
pub fn error_rate(truth: &str, heard: &str) -> f64 {
    let (a, b) = (units(truth), units(heard));
    if a.is_empty() { if b.is_empty() { 0.0 } else { 1.0 } } else { distance(&a, &b) as f64 / a.len() as f64 }
}
/// Pairs of equal elements, in order, as many as possible.
pub fn matches<T: PartialEq>(a: &[T], b: &[T]) -> Vec<(usize, usize)> {
    // what is equal at both ends costs nothing
    let head = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (p, q) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    let mut out: Vec<(usize, usize)> = (0..head).map(|i| (i, i)).collect();
    let w = q.len() + 1;
    // long texts that differ everywhere are taken in order without looking for the best
    if p.len().saturating_mul(q.len()) <= 40_000_000 {
        let mut t = vec![0u32; (p.len() + 1) * w];
        for i in (0..p.len()).rev() {
            for j in (0..q.len()).rev() {
                t[i * w + j] = if p[i] == q[j] { t[(i + 1) * w + j + 1] + 1 } else { t[(i + 1) * w + j].max(t[i * w + j + 1]) }
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < p.len() && j < q.len() {
            if p[i] == q[j] {
                out.push((head + i, head + j));
                (i, j) = (i + 1, j + 1)
            } else if t[(i + 1) * w + j] >= t[i * w + j + 1] {
                i += 1
            } else {
                j += 1
            }
        }
    } else {
        out.extend(by_anchors(p, q, &|x, y| matches(&p[x], &q[y])).into_iter().map(|(i, j)| (head + i, head + j)))
    }
    out.extend((0..tail).map(|i| (a.len() - tail + i, b.len() - tail + i)));
    out
}

type Between<'a> = &'a dyn Fn(std::ops::Range<usize>, std::ops::Range<usize>) -> Vec<(usize, usize)>;
/// As many pairs as two lists may have that are compared each with each.
const SMALL: usize = 4_000_000;
/// Pairs in long lists: runs of three that each list has once, in order, hold it together; between them the best is looked for.
fn by_anchors<T: PartialEq>(a: &[T], b: &[T], inner: Between) -> Vec<(usize, usize)> {
    // each element as the place where it is first met, so that it can be a key
    let mut first: Vec<usize> = vec![];
    let mut number = |x: &T| -> usize {
        let of = |i: usize| if i < a.len() { &a[i] } else { &b[i - a.len()] };
        match first.iter().position(|i| of(*i) == x) {
            Some(n) => n,
            None => {
                first.push(a.iter().chain(b).position(|y| y == x).unwrap_or_default());
                first.len() - 1
            }
        }
    };
    let (x, y): (Vec<usize>, Vec<usize>) = (a.iter().map(&mut number).collect(), b.iter().map(&mut number).collect());
    between(&x, &y, inner)
}
fn between(a: &[usize], b: &[usize], inner: Between) -> Vec<(usize, usize)> {
    const RUN: usize = 3;
    let once = |v: &[usize]| -> HashMap<[usize; RUN], Option<usize>> {
        let mut m = HashMap::new();
        for (i, w) in v.array_windows::<RUN>().enumerate() {
            m.entry(*w).and_modify(|x| *x = None).or_insert(Some(i));
        }
        m
    };
    let there = once(b);
    let mut at: Vec<(usize, usize)> = once(a).into_iter().filter_map(|(w, i)| Some((i?, (*there.get(&w)?)?))).collect();
    at.sort_unstable();
    // the longest chain of them that is in order in both
    let mut ends: Vec<usize> = vec![];
    let mut before = vec![usize::MAX; at.len()];
    for k in 0..at.len() {
        let n = ends.partition_point(|e| at[*e].1 < at[k].1);
        before[k] = if n == 0 { usize::MAX } else { ends[n - 1] };
        if n == ends.len() { ends.push(k) } else { ends[n] = k }
    }
    let mut chain = vec![];
    let mut k = ends.last().copied().unwrap_or(usize::MAX);
    while k != usize::MAX {
        chain.push(at[k]);
        k = before[k];
    }
    chain.reverse();
    let mut out = vec![];
    let (mut i, mut j) = (0, 0);
    for (p, q) in chain.into_iter().chain([(a.len(), b.len())]) {
        if p < i || q < j {
            continue;
        }
        // (nothing holds a long stretch: in order, as far as it goes)
        let part = if (p - i).saturating_mul(q - j) <= SMALL { inner(i..p, j..q) } else { vec![] };
        out.extend(part.into_iter().map(|(x, y)| (i + x, j + y)));
        if p < a.len() && q < b.len() {
            out.push((p, q))
        }
        (i, j) = (p + 1, q + 1);
    }
    out
}

/// Words that are the same in two texts of which one is the other, corrected: in order, so that as little as possible was changed (a word that looks like
/// another one stands for it).
fn aligned(a: &[Vec<char>], b: &[Vec<char>]) -> Vec<(usize, usize)> {
    let head = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (p, q) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    let mut out: Vec<(usize, usize)> = (0..head).map(|i| (i, i)).collect();
    let inner = if p.len().saturating_mul(q.len()) <= SMALL { least(p, q) } else { by_anchors(p, q, &|x, y| least(&p[x], &q[y])) };
    out.extend(inner.into_iter().map(|(i, j)| (head + i, head + j)));
    out.extend((0..tail).map(|i| (a.len() - tail + i, b.len() - tail + i)));
    out
}
fn least(a: &[Vec<char>], b: &[Vec<char>]) -> Vec<(usize, usize)> {
    const GAP: u32 = 10;
    // 0 of the same to 15 of words with nothing in common
    let swap = |x: &[char], y: &[char]| -> u32 {
        if x == y {
            return 0;
        }
        let most = x.len().max(y.len()).max(1);
        let same = most - distance(x, y).min(most);
        7 + (8 * (most - same) / most) as u32
    };
    let w = b.len() + 1;
    let mut t = vec![0u32; (a.len() + 1) * w];
    for i in (0..=a.len()).rev() {
        for j in (0..=b.len()).rev() {
            t[i * w + j] = match (a.get(i), b.get(j)) {
                (None, None) => 0,
                (Some(_), None) => t[(i + 1) * w + j] + GAP,
                (None, Some(_)) => t[i * w + j + 1] + GAP,
                (Some(x), Some(y)) => {
                    let gap = t[(i + 1) * w + j].min(t[i * w + j + 1]) + GAP;
                    // (letters are compared only where it may be the best)
                    let on = t[(i + 1) * w + j + 1];
                    if x == y { on.min(gap) } else if on + 7 < gap { gap.min(on + swap(x, y)) } else { gap }
                }
            }
        }
    }
    let mut out = vec![];
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        let here = t[i * w + j];
        if here == t[(i + 1) * w + j + 1] + swap(&a[i], &b[j]) {
            if a[i] == b[j] {
                out.push((i, j))
            }
            (i, j) = (i + 1, j + 1)
        } else if here == t[(i + 1) * w + j] + GAP {
            i += 1
        } else {
            j += 1
        }
    }
    out
}

// ------------------------------------------------------------------ where words are heard
/// Levels of the sound, in dB, one for every [`STEP`], from a time on up to another.
pub type Ear<'a> = &'a dyn Fn(Time, Time) -> Vec<f32>;
pub const STEP: Time = Time(FLICKS / 200);
/// Where one word ends and the next one begins, near `t`: at the quietest moment (nearer counts for more), on both sides of it where it is silent.
fn parted(ear: Ear, t: Time, from: Time, to: Time) -> (Time, Time) {
    let reach = (t - from).max(to - t).0.max(1) as f32;
    let v = ear(from, to);
    let cost = |i: usize| {
        let m = v[i.saturating_sub(1)..(i + 2).min(v.len())].iter().fold(f32::MIN, |m, x| m.max(*x));
        let d = (from + STEP * i as i64 + STEP / 2 - t).0 as f32 / reach;
        m.max(-90.0) + 8.0 * d * d
    };
    let Some(i) = (0..v.len()).min_by(|a, b| cost(*a).total_cmp(&cost(*b))) else { return (t, t) };
    let low = v.iter().copied().fold(f32::MIN, f32::max) - 25.0;
    if v[i] > low {
        let m = (from + STEP * i as i64 + STEP / 2).clamp(from, to);
        return (m, m);
    }
    let a = v[..i].iter().rposition(|x| *x > low).map_or(i, |k| k + 1);
    let b = v[i..].iter().position(|x| *x > low).map_or(i + 1, |k| i + k);
    ((from + STEP * a as i64).clamp(from, to), (from + STEP * b as i64).clamp(from, to))
}
/// Where words part that came as one (`Word::estimated`), their lengths say roughly and the sound says better: at the quietest moment near it. They stay estimated: where
/// somebody speaks on, the quietest moment may be in a word.
pub fn settle(words: &mut [Word], ear: Ear) {
    let ms = |t: Time| Time::from_scale((t.secs() * 1000.0).round() as i64, 1000);
    for i in 1..words.len() {
        let (a, b) = (&words[i - 1], &words[i]);
        if !a.estimated || !b.estimated || a.end != b.start {
            continue;
        }
        let (x, y) = parted(ear, a.end, a.end - a.dur() * 3 / 5, b.start + b.dur() * 3 / 5);
        let (x, y) = (ms(x), ms(y));
        if x > a.start && y >= x && b.end > y {
            (words[i - 1].end, words[i].start) = (x, y)
        }
    }
}
/// The part of a pause in which something is heard that no word stands for.
fn heard_in(ear: Ear, from: Time, to: Time, loud: f32) -> Option<(Time, Time)> {
    let v = ear(from, to);
    // (the end of the word before and the beginning of the next one reach into it; a click is no word)
    let mut runs: Vec<std::ops::Range<usize>> = vec![];
    for i in (0..v.len()).filter(|i| v[*i] > loud) {
        match runs.last_mut().filter(|r| r.end == i) {
            Some(r) => r.end += 1,
            None => runs.push(i..i + 1),
        }
    }
    runs.retain(|r| r.len() >= 8);
    let (a, b) = (runs.first()?.start, runs.last()?.end);
    Some((from + STEP * a as i64, (from + STEP * b as i64).min(to)))
}
// ------------------------------------------------------------------ spelling
/// The words of a stretch of a transcript, spelled as `text`. Words that stay keep their times; new ones share the time of those they stand for,
/// by their length. An empty text leaves nothing.
pub fn respell(words: &[Word], text: &str) -> Vec<Word> {
    respell_by(words, text, None)
}
/// The same, with the sound: words that are new are parted where it is quiet, and stand where it is heard.
pub fn respell_by(words: &[Word], text: &str, ear: Option<Ear>) -> Vec<Word> {
    let mut new = tokens(text);
    if words.is_empty() || new.is_empty() {
        return vec![];
    }
    // typed characters (and parts of names) come together again as the words that were heard
    let mut keep: Vec<String> = vec![];
    let mut at = 0;
    let mut several: HashMap<char, Vec<Vec<char>>> = HashMap::new();
    for w in words.iter().filter(|w| tokens(&w.text).len() > 1) {
        let k = key(&w.text);
        let Some(c) = k.first() else { continue };
        let l = several.entry(*c).or_default();
        if !l.contains(&k) {
            l.push(k)
        }
    }
    'next: while at < new.len() {
        {
            let first = key(&new[at]).first().copied();
            for k in first.and_then(|c| several.get(&c)).into_iter().flatten() {
                let mut got: Vec<char> = vec![];
                let mut n = 0;
                while got.len() < k.len() && at + n < new.len() {
                    got.extend(key(&new[at + n]));
                    n += 1
                }
                if n > 1 && got == *k {
                    keep.push(pn_model::transcript::join(new[at..at + n].iter().map(String::as_str)));
                    at += n;
                    continue 'next;
                }
            }
        }
        keep.push(std::mem::take(&mut new[at]));
        at += 1
    }
    let new = keep;
    let old_keys: Vec<Vec<char>> = words.iter().map(|w| key(&w.text)).collect();
    let new_keys: Vec<Vec<char>> = new.iter().map(|t| key(t)).collect();
    let same = aligned(&old_keys, &new_keys);
    let mut out: Vec<Word> = vec![];
    let (mut i, mut j) = (0, 0);
    for (x, y) in same.into_iter().chain([(words.len(), new.len())]) {
        fill(&words[i..x], &new[j..y], words, i, ear, &mut out);
        if let (Some(w), Some(t)) = (words.get(x), new.get(y)) {
            // a word put in front of it may have taken half of its time
            let start = out.last().map_or(w.start, |l| w.start.max(l.end)).min(w.end - Time(1));
            out.push(Word {
                start,
                text: t.clone(),
                edited: w.edited || w.text != *t,
                confidence: if w.text == *t { w.confidence } else { 1.0 },
                ..w.clone()
            })
        }
        (i, j) = (x + 1, y + 1)
    }
    out
}
/// New spellings in the time of the words they replace; without any, in the pause in front of the next word, or of the last one.
fn fill(old: &[Word], new: &[String], all: &[Word], at: usize, ear: Option<Ear>, out: &mut Vec<Word>) {
    if new.is_empty() {
        return;
    }
    let (from, to, speaker) = match (old.first(), old.last()) {
        (Some(a), Some(b)) => {
            let (mut from, mut to) = (a.start, b.end);
            // more words than were heard: what sounds in the pauses around them is theirs too
            if let Some(e) = ear.filter(|_| new.len() > old.len()) {
                let loud = e(from, to).into_iter().fold(f32::MIN, f32::max) - 20.0;
                let before = out.last().map_or(Time::ZERO, |w| w.end).max(from - Time::SECOND * 2).min(from);
                let after = all.get(at + old.len()).map_or(to, |w| w.start).min(to + Time::SECOND * 2).max(to);
                from = heard_in(e, before, from, loud).map_or(from, |h| h.0);
                to = heard_in(e, to, after, loud).map_or(to, |h| h.1);
            }
            (from, to, a.speaker)
        }
        _ => {
            let before = at.checked_sub(1).and_then(|i| all.get(i));
            let after = all.get(at);
            let from = before.map_or(Time::ZERO, |w| w.end);
            let to = after.map_or(from + Time::SECOND / 2, |w| w.start);
            let speaker = before.or(after).map_or(0, |w| w.speaker);
            // as loud as what is said around it, if less by so much
            let loud = ear.map(|e| {
                let top = |w: Option<&Word>| w.map_or(f32::MIN, |w| e(w.start, w.end).into_iter().fold(f32::MIN, f32::max));
                top(before).max(top(after)) - 20.0
            });
            let there = ear.zip(loud).filter(|_| to - from >= Time::SECOND / 20).and_then(|(e, l)| heard_in(e, from, to, l));
            if let Some((a, b)) = there {
                (a, b, speaker)
            } else if to - from >= Time::SECOND / 20 {
                // not more time than such words take
                let most = Time::SECOND * new.len() as i64 / 4;
                (from.max(to - most), to, speaker)
            } else if let (Some(b), Some(l)) = (before, out.last_mut()) {
                // no pause: the word before gives half of its time
                let mid = b.start + (b.end - b.start) / 2;
                l.end = mid.max(l.start + Time(1));
                (l.end, b.end.max(l.end + Time(1)), speaker)
            } else if let Some(n) = after {
                // at the very beginning: half of the first word
                (from.min(n.start), n.start + n.dur() / 2, speaker)
            } else {
                (from, to.max(from + Time(FLICKS / 1000)), speaker)
            }
        }
    };
    let len = |t: &String| key(t).len().max(1) as i64;
    let total: i64 = new.iter().map(len).sum();
    let mut sum = 0;
    let mut a = from;
    for (k, t) in new.iter().enumerate() {
        sum += len(t);
        let mut b = from + Time(mul_div((to - from).0, sum, total));
        let mut then = b;
        if let Some(n) = new.get(k + 1) {
            // a word is never moved away by more than most of it and of the next one
            let share = |t: &String| Time(mul_div((to - from).0, len(t), total));
            if let Some(e) = ear {
                let (x, y) = (share(t) * 3 / 5, share(n) * 3 / 5);
                (b, then) = parted(e, b, (b - x).max(a + Time(1)), (b + y).min(to));
            }
        }
        let b = b.max(a + Time(1));
        out.push(Word { start: a, end: b, text: t.clone(), confidence: 1.0, speaker, edited: true, estimated: false });
        a = then.max(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    fn at(ms: i64) -> Time {
        Time::from_scale(ms, 1000)
    }
    fn heard(v: &[&str]) -> Vec<Word> {
        v.iter().enumerate().map(|(i, t)| Word { confidence: 0.5, ..Word::new(at(i as i64 * 400), at(i as i64 * 400 + 300), t) }).collect()
    }
    #[test]
    fn typed_text_as_words() {
        for (s, t) in [
            ("Hello, world!", vec!["Hello,", "world!"]),
            ("日出之前，山谷。", vec!["日", "出", "之", "前，", "山", "谷。"]),
            ("用 Rust 写的 “editor”", vec!["用", "Rust", "写", "的", "“editor”"]),
            ("it's 3.5% of U.S.A. (ok)", vec!["it's", "3.5%", "of", "U.S.A.", "(ok)"]),
            ("「寂静」与e-mail", vec!["「寂", "静」", "与", "e-mail"]),
            ("", vec![]),
            ("...", vec!["..."]),
        ] {
            assert_eq!(tokens(s), t, "{s}")
        }
    }
    #[test]
    fn error_rates() {
        assert_eq!(error_rate("Before sunrise, the valley", "before SUNRISE the valley."), 0.0);
        assert_eq!(error_rate("a b c d", "a x c d"), 0.25);
        assert_eq!(error_rate("日出之前", "日出以前"), 0.25);
        assert_eq!((error_rate("", ""), error_rate("", "x"), error_rate("x", "")), (0.0, 1.0, 1.0));
    }
    #[test]
    fn spelling_keeps_the_times() {
        let w = heard(&["We", "had", "driven", "all", "nite"]);
        let n = respell(&w, "We had driven all night, to see");
        assert_eq!(n.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["We", "had", "driven", "all", "night,", "to", "see"]);
        assert_eq!(n[..4], w[..4]);
        assert!(n[4].edited && n[4].start == w[4].start && n[6].end == w[4].end);
        // punctuation only
        let n = respell(&w, "We had driven, all nite.");
        assert_eq!((n[2].text.as_str(), n[2].start, n[2].edited, n[1].edited), ("driven,", w[2].start, true, false));
        // a word put in goes into the pause
        let n = respell(&w, "We all had driven all nite");
        assert_eq!((n[1].text.as_str(), n[1].start >= w[0].end, n[1].end <= w[1].start), ("all", true, true));
        // characters come together as the words that were heard
        let z = heard(&["日出", "之前", "山谷"]);
        let n = respell(&z, "日出之前，山谷里");
        assert_eq!(n.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["日出", "之前，", "山谷", "里"]);
        assert_eq!(n[2], z[2]);
        assert!(respell(&z, " ").is_empty());
    }
    #[test]
    fn long_texts_are_matched_by_what_they_have_once() {
        // two hours of words, one in seven of them another, a tenth of a minute missing and some put in
        let mut r = 7u32;
        let mut next = |n: u32| { r = r.wrapping_mul(1664525).wrapping_add(1013904223); (r >> 8) % n };
        let truth: Vec<u32> = (0..14000).map(|_| next(900)).collect();
        let mut heard: Vec<(u32, usize)> = truth.iter().enumerate().map(|(i, t)| (if next(7) == 0 { 5000 + next(50) } else { *t }, i)).collect();
        heard.drain(6000..6020);
        (0..15).for_each(|k| heard.insert(9000 + k, (7000, usize::MAX)));
        // a passage stands somewhere else in the document: it is not matched, and takes nothing else with it
        let moved: Vec<(u32, usize)> = heard.drain(12500..12700).collect();
        heard.splice(300..300, moved);
        let a: Vec<u32> = heard.iter().map(|x| x.0).collect();
        let m = matches(&a, &truth);
        assert!(m.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 < w[1].1));
        assert!(m.iter().all(|(i, j)| a[*i] == truth[*j]));
        let right = m.iter().filter(|(i, j)| heard[*i].1 == *j).count();
        let there = heard.iter().filter(|x| x.1 != usize::MAX && x.0 < 5000).count() - 200;
        assert!(right as f64 > 0.99 * there as f64, "{right} of {there}");
        // (nothing in common is nothing)
        assert!(matches(&vec![1u32; 9000], &vec![2u32; 9000]).is_empty());
    }
    /// Bursts of sound: from, to in milliseconds.
    fn bursts(v: &[(i64, i64)]) -> impl Fn(Time, Time) -> Vec<f32> {
        let v = v.to_vec();
        move |a, b| {
            let n = ((b - a).0 / STEP.0).max(0);
            (0..n).map(|i| { let t = (a + STEP * i + STEP / 2).secs() * 1000.0; if v.iter().any(|x| t >= x.0 as f64 && t < x.1 as f64) { -20.0 } else { -70.0 } }).collect()
        }
    }
    #[test]
    fn new_words_are_parted_where_it_is_quiet() {
        let w = [Word::new(at(0), at(300), "We"), Word::new(at(400), at(1600), "handsome"), Word::new(at(1700), at(2000), "here")];
        let say = [(0, 300), (410, 640), (700, 1590), (1700, 2000)];
        let e = bursts(&say);
        let n = respell_by(&w, "We had somebody here", Some(&e));
        assert_eq!(n.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["We", "had", "somebody", "here"]);
        assert!((n[1].end - at(640)).abs() < at(10) && (n[2].start - at(700)).abs() < at(10), "{n:?}");
        // without the sound by their letters
        assert!((respell(&w, "We had somebody here")[1].end - at(727)).abs() < at(2));
        // a word that was not heard stands where something is heard
        let w = [Word::new(at(0), at(300), "We"), Word::new(at(2000), at(2300), "here")];
        let e = bursts(&[(0, 300), (800, 1100), (2000, 2300)]);
        let n = respell_by(&w, "We are here", Some(&e));
        assert!((n[1].start - at(800)).abs() < at(10) && (n[1].end - at(1100)).abs() < at(10), "{n:?}");
        // where the words before and behind it reach into the pause
        let e = bursts(&[(0, 312), (800, 1100), (1990, 2300)]);
        let n = respell_by(&w, "We are here", Some(&e));
        assert!((n[1].start - at(800)).abs() < at(10) && (n[1].end - at(1100)).abs() < at(10), "{n:?}");
        // (a click is no word)
        let e = bursts(&[(0, 300), (800, 820), (2000, 2300)]);
        assert_eq!(respell_by(&w, "We are here", Some(&e)), respell(&w, "We are here"));
        // one word was heard of three that were said: what sounds in the pauses around it is theirs
        let w = [Word::new(at(0), at(300), "We"), Word::new(at(1000), at(1300), "sew"), Word::new(at(3000), at(3300), "here")];
        let e = bursts(&[(0, 300), (600, 900), (1000, 1300), (1500, 2000), (3000, 3300)]);
        let n = respell_by(&w, "We are so late here", Some(&e));
        assert_eq!(n.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["We", "are", "so", "late", "here"]);
        for (w, (a, b)) in n[1..4].iter().zip([(600, 900), (1000, 1300), (1500, 2000)]) {
            assert!((w.start - at(a)).abs() < at(10) && (w.end - at(b)).abs() < at(10), "{n:?}");
        }
    }
    #[test]
    fn what_sounds_beside_a_word_is_its_too() {
        let w = [Word::new(at(0), at(300), "We"), Word::new(at(1200), at(1600), "sunrixe"), Word::new(at(1700), at(2000), "here")];
        let e = bursts(&[(0, 300), (400, 1130), (1200, 1600), (1700, 2000)]);
        let n = respell_by(&w, "We believed sunrise here", Some(&e));
        assert!((n[1].start - at(400)).abs() < at(10) && (n[1].end - at(1130)).abs() < at(10) && (n[2].start - at(1200)).abs() < at(10) && n[2].end == at(1600), "{n:?}");
        // one for one it stays where it is
        assert_eq!(respell_by(&w, "We sunrise here", Some(&e))[1].start, at(1200));
    }
    #[test]
    fn a_word_is_not_taken_for_the_next_one_that_is_the_same() {
        let w = heard(&["we", "hadq", "had", "bla", "blub", "had"]);
        let n = respell(&w, "we had gone had nobody had");
        let at_of = |i: usize| (n[i].start, n[i].end);
        assert_eq!((at_of(3), at_of(5)), ((w[2].start, w[2].end), (w[5].start, w[5].end)), "{n:?}");
        assert!(n[1].start == w[1].start && n[2].end == w[1].end && n[4].start == w[3].start && n[4].end == w[4].end, "{n:?}");
    }
    #[test]
    fn names_of_several_parts_stay_one_word() {
        let w = heard(&["in", "New York", "it", "rains"]);
        assert_eq!(respell(&w, "in New York it rains"), w);
        assert_eq!(respell(&w, "in New York, it snows")[1].text, "New York,");
    }
    proptest! {
        #[test]
        fn spelling_is_sound(old in prop::collection::vec("[ab]{1,2}", 1..12), new in "[abc ,。天]{0,30}") {
            let v: Vec<&str> = old.iter().map(|s| s.as_str()).collect();
            let n = respell(&heard(&v), &new);
            let mut t = pn_model::Transcript { words: n.clone(), ..Default::default() };
            t.tidy();
            prop_assert_eq!(t.words.len(), n.len());
            prop_assert!(n.windows(2).all(|w| w[0].end <= w[1].start && w[0].start < w[0].end), "{:?}", n);
            let text: String = n.iter().map(|w| key(&w.text).into_iter().collect::<String>()).collect();
            prop_assert_eq!(text, key(&new).into_iter().collect::<String>());
        }
        #[test]
        fn matches_are_in_order(a in prop::collection::vec(0u8..3, 0..12), b in prop::collection::vec(0u8..3, 0..12)) {
            let m = matches(&a, &b);
            prop_assert!(m.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 < w[1].1));
            prop_assert!(m.iter().all(|(i, j)| a[*i] == b[*j]));
        }
    }
}
