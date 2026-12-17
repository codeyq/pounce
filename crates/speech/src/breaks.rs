//! Where a caption may be broken into lines, and where it reads best.
use crate::text::solid;
use pn_model::transcript::{blank, is_wide, spaced};

/// Never at the beginning of a line, never at the end.
const NO_START: &str = "）〕］｝〉》」』】〙〗”’，。、．；：？！…—ー～〜·・々ぁぃぅぇぉっゃゅょァィゥェォッャュョ!?,.:;)]}%‰℃°";
const NO_END: &str = "（〔［｛〈《「『【〘〖“‘([{$¥￥£＃#";
/// Latin words that belong to what follows them: a line does not end with one.
const LEADS: &[&str] = &[
    "a", "an", "the", "of", "to", "in", "on", "at", "for", "with", "by", "from", "and", "or", "but", "if", "that", "my", "your", "his",
    "her", "its", "our", "their", "this", "these", "those", "is", "are", "was", "were", "be", "not", "no", "very", "so", "as", "than", "i",
    "we", "you", "he", "she", "they", "it", "mr.", "mrs.", "ms.", "dr.",
];
/// Chinese words that end what precedes them, and that begin something.
const ZH_END: &[&str] = &["的", "了", "着", "过", "吗", "呢", "吧", "啊", "呀", "嘛", "地", "得", "们"];
const ZH_LEAD: &[&str] = &[
    "在", "和", "与", "或", "但", "而", "把", "被", "从", "向", "对", "为", "因", "所", "如", "当", "是", "很", "不", "没", "就", "都",
    "也", "还",
];

/// Room a text takes: full-width characters count 1 in `wide` rules and half-width ones a half; otherwise every character counts 1.
pub fn units(s: &str, wide: bool) -> f32 {
    s.chars().map(|c| if !wide || is_wide(c) { 1.0 } else { 0.5 }).sum()
}
/// What cannot be broken: a Latin word, a Han word as it was heard (or a character), with its punctuation.
#[derive(Clone, Debug, PartialEq)]
struct Atom {
    text: String,
    /// A space stands in front of it when it does not begin a line.
    space: bool,
    /// Cost of beginning a line with it.
    cost: f32,
}
/// Costs of breaking between two pieces of text, 0 = a good place.
pub fn break_cost(before: &str, after: &str) -> f32 {
    let last = before.chars().last().unwrap_or(' ');
    match last {
        '。' | '！' | '？' | '.' | '!' | '?' | '…' => return 0.0,
        '，' | '；' | '：' | ',' | ';' | ':' | '—' | '–' => return 0.5,
        '、' => return 1.5,
        _ => {}
    }
    let low = before.to_lowercase();
    if LEADS.contains(&low.as_str()) {
        return 7.0;
    }
    let next = after.to_lowercase();
    if solid(last) || after.chars().next().is_some_and(solid) {
        let end = ZH_END.iter().any(|e| before.ends_with(e));
        let lead = ZH_LEAD.iter().any(|l| after.starts_with(l));
        return if end {
            2.0
        } else if lead {
            2.5
        } else {
            4.0
        };
    }
    // in front of a conjunction or a preposition
    if ["and", "or", "but", "because", "when", "where", "while", "which", "who", "that", "if", "so", "then"].contains(&next.as_str()) {
        1.5
    } else if LEADS.contains(&next.as_str()) {
        2.5
    } else {
        4.0
    }
}
/// Pieces of `text` at `bounds` (byte offsets where words begin), or at every possible place.
fn atoms(text: &str, bounds: Option<&[usize]>) -> Vec<Atom> {
    // raw pieces
    let mut raw: Vec<(String, bool)> = vec![];
    let mut space = false;
    let mut inside = false;
    for (i, c) in text.char_indices() {
        if blank(c) {
            (space, inside) = (true, false);
            continue;
        }
        let word = bounds.is_some_and(|b| b.binary_search(&i).is_ok());
        let alone = solid(c) && bounds.is_none();
        let starts = !inside
            || alone
            || word && solid(c)
            || raw.last().is_some_and(|r| solid(r.0.chars().last().unwrap_or(' ')) != solid(c) && bounds.is_none());
        // in known words a Latin piece ends where a Han one begins and the other way round
        let turns = raw.last().is_some_and(|r| {
            !space && inside && {
                let l = r.0.chars().last().unwrap_or(' ');
                l.is_alphanumeric() && c.is_alphanumeric() && solid(l) != solid(c)
            }
        });
        if starts || turns {
            raw.push((String::new(), space));
        }
        if let Some(r) = raw.last_mut() {
            r.0.push(c)
        }
        (space, inside) = (false, true);
    }
    // punctuation goes where it must
    let mut out: Vec<Atom> = vec![];
    for (t, space) in raw {
        let glued = t.chars().next().is_some_and(|c| NO_START.contains(c))
            || out.last().is_some_and(|a| a.text.chars().last().is_some_and(|c| NO_END.contains(c)));
        match out.last_mut() {
            Some(l) if glued => {
                if space {
                    l.text.push(' ')
                }
                l.text.push_str(&t)
            }
            _ => out.push(Atom { text: t, space, cost: 0.0 }),
        }
    }
    for i in 1..out.len() {
        out[i].cost = if out[i].space && solid(out[i - 1].text.chars().last().unwrap_or(' ')) {
            0.5
        } else {
            break_cost(&out[i - 1].text, &out[i].text)
        };
    }
    out
}
/// The best lines for a text: at most `lines` of at most `most` units (`units`). None when it does not fit.
pub fn lines(text: &str, bounds: Option<&[usize]>, most: f32, lines: usize, wide: bool) -> Option<Vec<String>> {
    let text = text.trim();
    let mut v = atoms(text, bounds);
    if v.is_empty() {
        return Some(vec![]);
    }
    // a word that is longer than a line is broken anyway
    if v.iter().any(|a| units(&a.text, wide) > most) {
        v = v.into_iter().flat_map(|a| force(a, most, wide)).collect()
    }
    let n = v.len();
    let len = |i: usize, j: usize| -> f32 {
        v[i..j].iter().enumerate().map(|(k, a)| units(&a.text, wide) + if k > 0 && a.space { units(" ", wide) } else { 0.0 }).sum()
    };
    let total = len(0, n);
    // as few lines as it takes
    for rows in 1..=lines {
        if total > most * rows as f32 {
            continue;
        }
        if rows == 1 {
            return Some(vec![line(&v[..])]);
        }
        let ideal = total / rows as f32;
        // best[r][j]: cost of the first j atoms in r lines
        let mut best = vec![vec![(f32::INFINITY, 0usize); n + 1]; rows + 1];
        best[0][0] = (0.0, 0);
        for r in 1..=rows {
            for j in r..=n {
                for i in (r - 1)..j {
                    if best[r - 1][i].0.is_infinite() {
                        continue;
                    }
                    let l = len(i, j);
                    if l > most {
                        continue;
                    }
                    let mut c = best[r - 1][i].0 + if i > 0 { 1.3 * v[i].cost } else { 0.0 } + ((l - ideal) / most).powi(2) * 22.0;
                    // longer lines below read better than above
                    if r == 1 && l > ideal {
                        c += 0.6 * (l - ideal) / most * 10.0
                    }
                    if c < best[r][j].0 {
                        best[r][j] = (c, i)
                    }
                }
            }
        }
        if best[rows][n].0.is_finite() {
            let (mut j, mut out) = (n, vec![]);
            for r in (1..=rows).rev() {
                let i = best[r][j].1;
                out.push(line(&v[i..j]));
                j = i
            }
            out.reverse();
            return Some(out);
        }
    }
    None
}
fn line(v: &[Atom]) -> String {
    let mut out = String::new();
    for (i, a) in v.iter().enumerate() {
        if i > 0 && a.space {
            out.push(' ')
        }
        out.push_str(&a.text)
    }
    out
}
/// A piece that is longer than a line, in pieces that are not: what must not begin a line takes what stands before it along, and what must not end one goes with what follows.
fn force(a: Atom, most: f32, wide: bool) -> Vec<Atom> {
    if units(&a.text, wide) <= most {
        return vec![a];
    }
    let of = |v: &[char]| v.iter().map(|c| units(c.encode_utf8(&mut [0; 4]), wide)).sum::<f32>();
    let mut out = vec![];
    let (mut l, mut space, mut cost): (Vec<char>, bool, f32) = (vec![], a.space, a.cost);
    for c in a.text.chars() {
        l.push(c);
        if of(&l) <= most {
            continue;
        }
        let may = |i: &usize| {
            let before = l[..*i].iter().rev().find(|c| !blank(**c));
            !blank(l[*i]) && !NO_START.contains(l[*i]) && before.is_some_and(|b| !NO_END.contains(*b)) && of(&l[*i..]) <= most
        };
        // (more marks in a row than a line has room for hang over its end: no text has them)
        let Some(i) = (1..l.len()).rev().find(may) else { continue };
        let rest = l.split_off(i);
        out.push(Atom { text: l.iter().collect::<String>().trim_end().into(), space, cost });
        (space, cost) = (blank(l[i - 1]), 12.0);
        l = rest
    }
    out.push(Atom { text: l.into_iter().collect(), space, cost });
    out
}
/// The lines of a text as one: a break is a space where a space belongs.
pub fn unbroken(text: &str) -> String {
    let mut out = String::new();
    for l in text.split('\n').map(str::trim).filter(|l| !l.is_empty()) {
        if spaced(&out, l) {
            out.push(' ')
        }
        out.push_str(l)
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    #[test]
    fn latin() {
        let l = |s: &str, n: f32| lines(s, None, n, 2, false).unwrap();
        assert_eq!(l("Before sunrise, the valley is completely silent.", 42.0), ["Before sunrise,", "the valley is completely silent."]);
        assert_eq!(l("We had driven all night to see this.", 42.0), ["We had driven all night to see this."]);
        let v = l("The first light touches the summit, and for a few minutes everything turns to gold.", 50.0);
        assert_eq!(v, ["The first light touches the summit,", "and for a few minutes everything turns to gold."]);
        // not behind an article
        let v = l("He gave the book to the old man and his dog", 28.0);
        assert!(!v[0].ends_with("the") && !v[0].ends_with("to"), "{v:?}");
        assert_eq!(lines("far too long for two lines of ten", None, 10.0, 2, false), None);
        assert_eq!(l("Donaudampfschifffahrtsgesellschaft", 20.0).concat(), "Donaudampfschifffahrtsgesellschaft");
        // a word that is as long as a line, with its mark (in French behind a space): the mark neither begins a line nor makes it longer
        assert_eq!(lines("C'est vraiment incroyablement !", None, 14.0, 3, false).unwrap(), ["C'est vraiment", "incroyablemen", "t !"]);
        assert_eq!(l("Donaudampfschiff,", 16.0), ["Donaudampfschif", "f,"]);
    }
    #[test]
    fn chinese() {
        let l = |s: &str| lines(s, None, 16.0, 2, true).unwrap();
        assert_eq!(l("日出之前，山谷里一片寂静。"), ["日出之前，山谷里一片寂静。"]);
        assert_eq!(l("第一缕光落在山顶，短短几分钟，一切都变成了金色。"), ["第一缕光落在山顶，", "短短几分钟，一切都变成了金色。"]);
        // marks in a row, behind a word that they make longer than a line: they stay with its end, and no line begins with the space between them
        let v = lines("a aaaaaa 。。。」 」。」。 ，", None, 12.0, 4, true).unwrap();
        assert_eq!(v, ["a aaaaa", "a 。。。」 」。」。 ，"]);
        // known words are not broken
        let text = "我们在沙漠与城市之间渐渐忘记了今天的日期是哪一天";
        let words = ["我们", "在", "沙漠", "与", "城市", "之间", "渐渐", "忘记", "了", "今天", "的", "日期", "是", "哪", "一天"];
        let mut at = 0;
        let b: Vec<usize> = words
            .iter()
            .map(|w| {
                at += w.len();
                at - w.len()
            })
            .collect();
        let v = lines(text, Some(&b), 16.0, 2, true).unwrap();
        assert_eq!(v.concat(), text);
        assert!(words.iter().all(|w| v.iter().any(|l| l.contains(w)) || w.len() == 3), "{v:?}");
        // a space (for a comma) is a good place, Latin words stay whole
        assert_eq!(
            lines("用Rust写的视频剪辑软件 在苹果电脑上运行", None, 12.0, 2, true).unwrap(),
            ["用Rust写的视频剪辑软件", "在苹果电脑上运行"]
        );
    }
    #[test]
    fn joining() {
        assert_eq!(unbroken("Before sunrise,\nthe valley"), "Before sunrise, the valley");
        assert_eq!(unbroken("第一缕光\n落在山顶"), "第一缕光落在山顶");
    }
    proptest! {
        #[test]
        fn lines_hold_the_text_and_the_rules(s in "[a-d]{1,5}( [a-d]{1,9}|[一-十，。「」]{1,6}| ){0,12}") {
            // (the characters are drawn one by one, so that a dozen marks in a row come as often as a dozen words. No text has more of them than a line has room for, and what may not be
            // parted then has no place: those are left out, down to the last mark that fits)
            let (mut whole, mut most) = (String::new(), 0f32);
            for c in s.chars() {
                let before = whole.chars().rev().find(|c| !c.is_whitespace());
                if !c.is_whitespace() && !NO_START.contains(c) && before.is_none_or(|b| !NO_END.contains(b)) {
                    whole.clear()
                }
                whole.push(c);
                most = most.max(units(whole.trim(), true))
            }
            prop_assume!(most <= 12.0);
            for (most, n, wide) in [(16.0, 2, true), (42.0, 2, false), (12.0, 4, true)] {
                let Some(v) = lines(&s, None, most, n, wide) else { continue };
                prop_assert!(v.len() <= n);
                let solid_text = |t: &str| t.chars().filter(|c| !c.is_whitespace()).collect::<String>();
                prop_assert_eq!(solid_text(&v.concat()), solid_text(&s));
                for l in &v {
                    prop_assert!(units(l, wide) <= most && l.trim() == l, "{:?}", v);
                }
                for l in v.iter().skip(1) {
                    prop_assert!(!l.starts_with(['，', '。', '」']), "{:?}", v);
                }
                for l in v.iter().rev().skip(1) {
                    prop_assert!(!l.ends_with('「') , "{:?}", v);
                }
            }
        }
    }
}
