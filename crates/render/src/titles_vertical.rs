//! Vertical text: which characters stand upright, which lie on their side, which change their form.
use super::linebreak::*;

/// Characters that stand upright in a column; the others lie on their side (UAX #50 for what titles use).
pub(super) fn upright(c: char) -> bool {
    is_cjk(c)
        || is_hangul(c)
        || matches!(c as u32,
            0x2460..=0x24FF | 0x25A0..=0x27BF | 0x2B00..=0x2BFF | 0x2E80..=0x33FF | 0xFE10..=0xFE1F | 0xFE30..=0xFE4F | 0xA960..=0xA97F
            | 0x1F000..=0x1FAFF | 0xFFE0..=0xFFE7 | 0x00A9 | 0x00AE | 0x00B1 | 0x00D7 | 0x00F7 | 0x2016 | 0x2030..=0x203B | 0x2121 | 0x2122 | 0x221E)
}
/// Quotes of horizontal Chinese become the corner brackets of vertical text (GB/T 15834).
pub(super) fn substitute(c: char) -> char {
    match c {
        '“' => '『',
        '”' => '』',
        '‘' => '「',
        '’' => '」',
        c => c,
    }
}
/// Parts of a text that stand side by side in one place: numbers of one or two digits, pairs of exclamation and question marks.
/// Ranges over `chars`; `own`: what the run of a character says.
pub(super) fn side_by_side(chars: &[char], own: &dyn Fn(usize) -> Option<bool>) -> Vec<std::ops::Range<usize>> {
    let mut out = vec![];
    let mut i = 0;
    while i < chars.len() {
        if own(i) == Some(true) {
            let a = i;
            while i < chars.len() && own(i) == Some(true) && !chars[i].is_whitespace() {
                i += 1
            }
            if i > a {
                out.push(a..i)
            } else {
                i += 1
            }
            continue;
        }
        let class = |c: char| {
            if c.is_ascii_digit() {
                1
            } else if matches!(c, '!' | '?') {
                2
            } else {
                0
            }
        };
        let k = class(chars[i]);
        if k > 0 {
            let a = i;
            while i < chars.len() && class(chars[i]) == k && own(i).is_none() {
                i += 1
            }
            let n = i - a;
            // part of a longer Latin word or number: 3.14, A1
            let latin = |c: Option<&char>| c.is_some_and(|c| (c.is_ascii_graphic()) && !c.is_whitespace());
            let alone = !latin(a.checked_sub(1).and_then(|j| chars.get(j))) && !latin(chars.get(i));
            if alone && (n == 2 || n == 1) {
                out.push(a..i)
            }
            i = i.max(a + 1);
            continue;
        }
        i += 1
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_stand_side_by_side() {
        let of = |s: &str| {
            let c: Vec<char> = s.chars().collect();
            side_by_side(&c, &|_| None).into_iter().map(|r| c[r].iter().collect::<String>()).collect::<Vec<_>>()
        };
        assert_eq!(of("11月25日"), ["11", "25"]);
        assert_eq!(of("2026年"), Vec::<String>::new());
        assert_eq!(of("第3章!!"), ["3", "!!"]);
        assert_eq!(of("A1 3.14"), Vec::<String>::new());
        let c: Vec<char> = "2026年".chars().collect();
        assert_eq!(side_by_side(&c, &|i| (i < 4).then_some(true)), vec![0..4]);
    }
}
