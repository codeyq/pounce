//! Character classes, kinsoku and paragraph line breaking.
use std::ops::Range;

// ------------------------------------------------------------------ character classes
pub(super) fn is_han(c: char) -> bool {
    matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x3FFFF | 0x3005..=0x3007)
}
pub(super) fn is_kana(c: char) -> bool {
    matches!(c as u32, 0x3041..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9D | 0x3105..=0x312F)
}
pub(super) fn is_hangul(c: char) -> bool {
    matches!(c as u32, 0xAC00..=0xD7AF | 0x1100..=0x11FF | 0x3130..=0x318F)
}
pub(super) fn is_wide_punct(c: char) -> bool {
    matches!(c as u32, 0x3000..=0x3004 | 0x3008..=0x303F | 0xFF01..=0xFF0F | 0xFF1A..=0xFF20 | 0xFF3B..=0xFF40 | 0xFF5B..=0xFF65 | 0xFFE0..=0xFFE6)
}
pub(super) fn is_ideo(c: char) -> bool {
    is_han(c) || is_kana(c)
}
pub(super) fn is_cjk(c: char) -> bool {
    is_ideo(c) || is_wide_punct(c) || matches!(c as u32, 0xFF10..=0xFF19 | 0xFF21..=0xFF3A | 0xFF41..=0xFF5A)
}
/// Scripts whose letters join: no tracking inside.
pub(super) fn is_joining(c: char) -> bool {
    matches!(c as u32, 0x0600..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFC | 0x1800..=0x18AF) || is_indic(c)
}
pub(super) fn is_indic(c: char) -> bool {
    matches!(c as u32, 0x0900..=0x0DFF)
}
/// Punctuation shared by Latin and CJK; takes the CJK face next to CJK text.
pub(super) fn is_ambiguous(c: char) -> bool {
    matches!(c, '“' | '”' | '‘' | '’' | '…' | '—' | '·')
}
pub(super) const OPENING: &str = "（〔［｛〈《「『【〘〖“‘";
pub(super) const CLOSING: &str = "）〕］｝〉》」』】〙〗”’，。、．；：？！";
pub(super) const NO_START: &str =
    "）〕］｝〉》」』】〙〗”’，。、．；：？！…—ー～〜·・々〻ぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮヵヶ!?,.:;)]}%‰℃°";
/// May begin a line where the rules are loose.
pub(super) const LOOSE_START: &str = "ー～〜·・々〻ぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮヵヶ";
pub(super) const NO_END: &str = "（〔［｛〈《「『【〘〖“‘([{$¥￥£＃#";

// ------------------------------------------------------------------ line breaking
/// How long the lines of a paragraph are.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum Balance {
    /// Alike in two lines, and when it is centred (up to eight); else full.
    #[default]
    Auto,
    Centered,
    /// Alike, whatever it is.
    Even,
    /// As full as they can be.
    Fill,
}
/// One breakable unit: advance and what may follow it.
#[derive(Copy, Clone, Debug)]
pub(super) struct Item {
    /// Advance including the gap to the next item.
    pub w: f32,
    /// Part of `w` that vanishes at the end of a line.
    pub gap: f32,
    pub space: bool,
    /// Cost of breaking after it; infinite = forbidden.
    pub brk: f32,
    /// A part of a sentence ends with it: the comma is a better place than the middle of what follows.
    pub clause: bool,
}
/// What it costs to part two lines elsewhere than behind a part of a sentence: lines of 2 and 3 are better than a phrase that is torn, lines of 1 and 3 are not.
const CLAUSE: f32 = 0.06;
/// Item ranges of each line. Headline-like text (up to `balance` lines) gets lines of similar length, longer text minimal raggedness.
/// `orphan`: a last line shorter than this many times its last item is avoided.
pub(super) fn break_lines(items: &[Item], max: f32, balance: Balance, orphan: f32) -> Vec<Range<usize>> {
    let n = items.len();
    let one = |n| std::iter::once(0..n).collect::<Vec<Range<usize>>>();
    if n == 0 {
        return one(0);
    }
    let mut sum = vec![0f32; n + 1];
    for i in 0..n {
        sum[i + 1] = sum[i] + items[i].w;
    }
    let width = |a: usize, b: usize| -> f32 {
        let mut e = b;
        while e > a && items[e - 1].space {
            e -= 1;
        }
        if e > a { sum[e] - sum[a] - items[e - 1].gap } else { 0.0 }
    };
    let max = max.max(1.0) + 0.01;
    if width(0, n) <= max {
        return one(n);
    }
    // emergency breaks inside segments that cannot fit on a line
    let mut brk: Vec<f32> = items.iter().map(|i| i.brk).collect();
    let mut s = 0;
    for e in 1..=n {
        if e == n || brk[e - 1].is_finite() {
            if width(s, e) > max {
                for b in &mut brk[s..e.saturating_sub(1)] {
                    *b = b.min(1.0);
                }
            }
            s = e;
        }
    }
    // greedy line count
    let greedy = |limit: f32| -> usize {
        let (mut a, mut lines) = (0, 0);
        while a < n {
            let mut e = a;
            for b in a + 1..=n {
                if (b == n || brk[b - 1].is_finite()) && (width(a, b) <= limit || e == a) {
                    e = b;
                }
                if width(a, b) > limit && e > a {
                    break;
                }
            }
            a = e.max(a + 1);
            lines += 1;
        }
        lines
    };
    let lines = greedy(max);
    let ends: Vec<usize> = (1..=n).filter(|&e| e == n || brk[e - 1].is_finite()).collect();
    let m = ends.len();
    let even = match balance {
        Balance::Auto => lines == 2,
        Balance::Centered => lines <= 8,
        Balance::Even => lines <= 40,
        Balance::Fill => false,
    };
    if balance == Balance::Fill {
        // each line takes what it can
        let (mut out, mut a) = (vec![], 0);
        while a < n {
            let mut e = a;
            for &b in ends.iter().filter(|b| **b > a) {
                if width(a, b) <= max || e == a {
                    e = b
                } else {
                    break;
                }
            }
            out.push(a..e);
            a = e;
        }
        return out;
    }
    if even && m <= 600 {
        let avg = (width(0, n) / lines as f32).min(max);
        let inf = f32::INFINITY;
        // best[k][j]: first k lines end at ends[j]
        let mut best = vec![vec![(inf, usize::MAX); m]; lines + 1];
        let clauses = lines == 2 && (0..n - 1).any(|i| items[i].clause && brk[i].is_finite());
        let cost = |a: usize, b: usize| -> f32 {
            let w = width(a, b);
            if w > max { inf } else { ((w - avg) / max).powi(2) + if b < n { brk[b - 1] + if clauses && !items[b - 1].clause { CLAUSE } else { 0.0 } } else { 0.0 } }
        };
        for j in 0..m {
            best[1][j] = (cost(0, ends[j]), usize::MAX);
        }
        for k in 2..=lines {
            for j in 0..m {
                for i in 0..j {
                    let c = best[k - 1][i].0;
                    if c.is_finite() {
                        let t = c + cost(ends[i], ends[j]);
                        if t < best[k][j].0 {
                            best[k][j] = (t, i);
                        }
                    }
                }
            }
        }
        if best[lines][m - 1].0.is_finite() {
            let (mut out, mut j, mut k) = (vec![], m - 1, lines);
            while k >= 1 {
                let i = best[k][j].1;
                let a = if k == 1 { 0 } else { ends[i] };
                out.push(a..ends[j]);
                j = i;
                k -= 1;
            }
            out.reverse();
            return out;
        }
    }
    // minimal raggedness, short last lines discouraged
    let mut best = vec![(f32::INFINITY, usize::MAX); m + 1];
    best[0].0 = 0.0;
    for j in 1..=m {
        let e = ends[j - 1];
        for i in (0..j).rev() {
            let a = if i == 0 { 0 } else { ends[i - 1] };
            let w = width(a, e);
            if w > max && i + 1 < j {
                break;
            }
            if !best[i].0.is_finite() {
                continue;
            }
            let slack = ((max - w) / max).max(0.0);
            let lone = orphan > 0.0 && i > 0 && w < orphan * items[e - 1].w;
            let c = if j == m {
                if lone {
                    4.0
                } else if w < 0.22 * max {
                    0.06
                } else {
                    0.0
                }
            } else {
                slack * slack + brk[e - 1]
            };
            if best[i].0 + c < best[j].0 {
                best[j] = (best[i].0 + c, i);
            }
        }
    }
    let (mut out, mut j) = (vec![], m);
    while j > 0 {
        let i = best[j].1;
        if i == usize::MAX {
            break;
        }
        out.push(if i == 0 { 0 } else { ends[i - 1] }..ends[j - 1]);
        j = i;
    }
    out.reverse();
    if out.is_empty() { one(n) } else { out }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn breaking_is_balanced_and_exact() {
        let it = |w: f32, space: bool, brk: f32| Item { w, gap: 0.0, space, brk, clause: false };
        // ten words of width 10 with spaces of 2
        let mut v = vec![];
        for _ in 0..10 {
            v.push(it(10.0, false, f32::INFINITY));
            v.push(it(2.0, true, 0.0));
        }
        let b = break_lines(&v, 60.0, Balance::Centered, 0.0);
        assert_eq!(b.len(), 2);
        assert_eq!((b[0].len(), b[1].len()), (10, 10));
        // as full as they can be: six words would be 70 wide
        let b = break_lines(&v, 60.0, Balance::Fill, 0.0);
        assert_eq!(b.iter().map(|r| r.len()).collect::<Vec<_>>(), [10, 10]);
        let b = break_lines(&v, 84.0, Balance::Fill, 0.0);
        assert_eq!(b.iter().map(|r| r.len()).collect::<Vec<_>>(), [14, 6]);
        let b = break_lines(&v, 84.0, Balance::Even, 0.0);
        assert_eq!(b.iter().map(|r| r.len()).collect::<Vec<_>>(), [10, 10]);
        // emergency breaks: one unbreakable run wider than the line
        let v: Vec<Item> = (0..30).map(|_| it(10.0, false, f32::INFINITY)).collect();
        let b = break_lines(&v, 95.0, Balance::Auto, 0.0);
        assert!(b.len() >= 4 && b.iter().all(|r| r.len() <= 9) && b.last().unwrap().end == 30);
        // a comma behind the ninth of 24 parts them there, one behind the third does not; nor does what is behind the last
        for (at, want) in [(9, 9), (15, 15), (3, 12), (21, 12), (24, 12)] {
            let v: Vec<Item> = (1..=24).map(|i| Item { clause: i == at, ..it(10.0, false, 0.0) }).collect();
            assert_eq!(break_lines(&v, 190.0, Balance::Centered, 0.0)[0].len(), want, "a comma behind {at}")
        }
        assert!(break_lines(&[], 10.0, Balance::Auto, 0.0).len() == 1 && break_lines(&[], 10.0, Balance::Auto, 0.0)[0].is_empty());
    }
}
