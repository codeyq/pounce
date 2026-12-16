//! A line of words as it stands on paper: Arabic letters in the forms that join them (the presentation forms of the Unicode Standard, chapter 9.2
//! and its charts FB50–FDFF and FE70–FEFF), and letters that are written from the right in that order (the bidirectional algorithm, Unicode
//! Standard Annex #9, for one line without explicit embeddings: rules P2–P3, W1–W7, N1–N2, I1–I2, L1–L2 and L4 for the pairs of brackets).
//! What has no form of its own here (letters of Arabic beyond those of Arabic and Persian) stays as it is, unjoined.

/// Of a letter of Arabic: its forms (isolated, final, initial, medial), where it has them.
fn forms(c: char) -> Option<[char; 4]> {
    let c = c as u32;
    // the letters of FE80–FEF4 in the order of the block 0600, each with two forms (joined on its right only) or four (on both sides)
    const LETTERS: [(u32, u32); 36] = [
        (0x0621, 1), (0x0622, 2), (0x0623, 2), (0x0624, 2), (0x0625, 2), (0x0626, 4), (0x0627, 2), (0x0628, 4), (0x0629, 2), (0x062A, 4), (0x062B, 4), (0x062C, 4),
        (0x062D, 4), (0x062E, 4), (0x062F, 2), (0x0630, 2), (0x0631, 2), (0x0632, 2), (0x0633, 4), (0x0634, 4), (0x0635, 4), (0x0636, 4), (0x0637, 4), (0x0638, 4),
        (0x0639, 4), (0x063A, 4), (0x0641, 4), (0x0642, 4), (0x0643, 4), (0x0644, 4), (0x0645, 4), (0x0646, 4), (0x0647, 4), (0x0648, 2), (0x0649, 2), (0x064A, 4),
    ];
    // Persian letters, of the block FB50
    const MORE: [(u32, u32, u32); 6] = [(0x067E, 0xFB56, 4), (0x0686, 0xFB7A, 4), (0x0698, 0xFB8A, 2), (0x06A9, 0xFB8E, 4), (0x06AF, 0xFB92, 4), (0x06CC, 0xFBFC, 4)];
    let make = |at: u32, n: u32| {
        let f = |k: u32| char::from_u32(at + k.min(n - 1)).unwrap_or(' ');
        // (a letter of two forms has no initial and medial one: it is isolated or final there)
        if n == 4 { [f(0), f(1), f(2), f(3)] } else { [f(0), f(1), f(0), f(1)] }
    };
    let mut at = 0xFE80;
    for (l, n) in LETTERS {
        if l == c {
            return Some(make(at, n));
        }
        at += n
    }
    MORE.iter().find(|m| m.0 == c).map(|m| make(m.1, m.2))
}
/// The letter that a presentation form is a form of, and whether it is one of lam and alef.
pub fn plain(c: char) -> Vec<char> {
    let lam_alef = [(0xFEF5, 0x0622), (0xFEF7, 0x0623), (0xFEF9, 0x0625), (0xFEFB, 0x0627)];
    if let Some((_, a)) = lam_alef.iter().find(|l| c as u32 == l.0 || c as u32 == l.0 + 1) {
        return vec!['\u{0644}', char::from_u32(*a).unwrap_or(c)];
    }
    let base = (0x0621..=0x06CC).filter_map(char::from_u32).find(|b| forms(*b).is_some_and(|f| f.contains(&c)));
    vec![base.unwrap_or(c)]
}
/// How a character joins (Unicode Standard 9.2, ArabicShaping.txt): on both sides, on its right only, not at all, or it is a mark that the joining
/// looks through.
#[derive(Clone, Copy, PartialEq)]
enum Joins {
    Both,
    Right,
    Not,
    Through,
}
fn joins(c: char) -> Joins {
    match c as u32 {
        0x064B..=0x065F | 0x0670 | 0x06D6..=0x06DC | 0x06DF..=0x06E4 | 0x06E7 | 0x06E8 | 0x06EA..=0x06ED => Joins::Through,
        // tatweel and the zero width joiner join on both sides
        0x0640 | 0x200D => Joins::Both,
        _ => match forms(c) {
            Some(f) if f[2] != f[0] => Joins::Both,
            Some(_) if c != '\u{0621}' => Joins::Right,
            _ => Joins::Not,
        },
    }
}
/// Arabic letters in the forms that join them, lam and alef as one; in the order of the text.
pub fn joined(s: &[char]) -> Vec<char> {
    let kind: Vec<Joins> = s.iter().map(|c| joins(*c)).collect();
    // the nearest one before and after that is not looked through
    let before = |i: usize| (0..i).rev().find(|k| kind[*k] != Joins::Through);
    let after = |i: usize| (i + 1..s.len()).find(|k| kind[*k] != Joins::Through);
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        let Some(f) = forms(c) else {
            out.push(c);
            i += 1;
            continue;
        };
        let left = before(i).is_some_and(|k| kind[k] == Joins::Both);
        let next = after(i);
        // lam and the alef after it are one letter
        if c == '\u{0644}' {
            let ligature = next.and_then(|k| [(0x0622, 0xFEF5), (0x0623, 0xFEF7), (0x0625, 0xFEF9), (0x0627, 0xFEFB)].iter().find(|l| s[k] as u32 == l.0).map(|l| (k, l.1)));
            if let Some((k, l)) = ligature {
                out.push(char::from_u32(l + left as u32).unwrap_or(c));
                // (marks between the two stay)
                out.extend(&s[i + 1..k]);
                i = k + 1;
                continue;
            }
        }
        let right = kind[i] == Joins::Both && next.is_some_and(|k| matches!(kind[k], Joins::Both | Joins::Right));
        out.push(match (left, right) {
            (false, false) => f[0],
            (true, false) => f[1],
            (false, true) => f[2],
            (true, true) => f[3],
        });
        i += 1
    }
    out
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Class {
    L,
    R,
    Al,
    En,
    An,
    Es,
    Cs,
    Nsm,
    Ws,
    On,
}
fn class(c: char) -> Class {
    let u = c as u32;
    match u {
        0x30..=0x39 | 0x06F0..=0x06F9 | 0xFF10..=0xFF19 => Class::En,
        0x0660..=0x0669 | 0x066B | 0x066C => Class::An,
        0x2B | 0x2D => Class::Es,
        0x2C | 0x2E | 0x2F | 0x3A | 0xA0 => Class::Cs,
        0x0300..=0x036F | 0x0591..=0x05BD | 0x05BF | 0x05C1 | 0x05C2 | 0x05C4 | 0x05C5 | 0x05C7 | 0x0610..=0x061A | 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06DC | 0x06DF..=0x06E4 | 0x06E7 | 0x06E8 | 0x06EA..=0x06ED => Class::Nsm,
        0x0590..=0x05FF | 0x07C0..=0x085F | 0xFB1D..=0xFB4F | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF => Class::R,
        0x0600..=0x07BF | 0x0860..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => Class::Al,
        _ if c.is_whitespace() => Class::Ws,
        _ if c.is_alphabetic() => Class::L,
        _ => Class::On,
    }
}
fn strong(c: Class) -> Option<bool> {
    // (true: from the right)
    match c {
        Class::L => Some(false),
        Class::R | Class::Al => Some(true),
        _ => None,
    }
}
/// Whether a line is one that is written from the right: as its first letter that has a direction (P2, P3).
pub fn from_right(s: &[char]) -> bool {
    s.iter().find_map(|c| strong(class(*c))).unwrap_or(false)
}
/// The characters of one line in the order in which they stand from the left, Arabic joined.
pub fn visual(s: &[char]) -> Vec<char> {
    if !s.iter().any(|c| matches!(class(*c), Class::R | Class::Al | Class::An)) {
        return s.to_vec();
    }
    let s = joined(s);
    let n = s.len();
    let base = from_right(&s);
    let mut t: Vec<Class> = s.iter().map(|c| class(*c)).collect();
    // W1: a mark is of the kind of what it is on
    for i in 0..n {
        if t[i] == Class::Nsm {
            t[i] = if i == 0 { if base { Class::R } else { Class::L } } else { t[i - 1] }
        }
    }
    // W2, W3: numbers after Arabic letters are Arabic numbers; Arabic letters are letters from the right
    let mut last = if base { Class::R } else { Class::L };
    for k in t.iter_mut() {
        match *k {
            Class::L | Class::R | Class::Al => last = *k,
            Class::En if last == Class::Al => *k = Class::An,
            _ => {}
        }
    }
    t.iter_mut().filter(|k| **k == Class::Al).for_each(|k| *k = Class::R);
    // W4: one separator between two numbers of a kind is of that kind; W6: other separators are neutral
    for i in 1..n.saturating_sub(1) {
        let (a, b) = (t[i - 1], t[i + 1]);
        if a == b && (a == Class::En && matches!(t[i], Class::Es | Class::Cs) || a == Class::An && t[i] == Class::Cs) {
            t[i] = a
        }
    }
    t.iter_mut().filter(|k| matches!(k, Class::Es | Class::Cs)).for_each(|k| *k = Class::On);
    // W7: numbers after Latin letters are as Latin ones
    let mut last = base;
    for k in t.iter_mut() {
        match *k {
            Class::L => last = false,
            Class::R => last = true,
            Class::En if !last => *k = Class::L,
            _ => {}
        }
    }
    // N1, N2: what has no direction takes that of both sides where they agree (numbers count as from the right), else that of the line
    let dir = |k: Class| match k {
        Class::L => Some(false),
        Class::R | Class::En | Class::An => Some(true),
        _ => None,
    };
    let mut i = 0;
    while i < n {
        if dir(t[i]).is_some() {
            i += 1;
            continue;
        }
        let j = (i..n).find(|k| dir(t[*k]).is_some()).unwrap_or(n);
        let a = if i == 0 { base } else { dir(t[i - 1]).unwrap_or(base) };
        let b = if j == n { base } else { dir(t[j]).unwrap_or(base) };
        let k = if a == b { a } else { base };
        t[i..j].iter_mut().for_each(|x| *x = if k { Class::R } else { Class::L });
        i = j
    }
    // I1, I2
    let mut level: Vec<u8> = t
        .iter()
        .map(|k| match (base, k) {
            (false, Class::R) => 1,
            (false, Class::En | Class::An) => 2,
            (false, _) => 0,
            (true, Class::L | Class::En | Class::An) => 2,
            (true, _) => 1,
        })
        .collect();
    // L1: spaces at the end are of the line
    for i in (0..n).rev() {
        if !s[i].is_whitespace() {
            break;
        }
        level[i] = base as u8
    }
    // L2, from the highest level down to the lowest odd one: a mark stays after the letter that it is on
    let mut clusters: Vec<(u8, Vec<char>)> = vec![];
    for (c, l) in s.iter().zip(&level) {
        match clusters.last_mut() {
            Some(last) if class(*c) == Class::Nsm => last.1.push(*c),
            _ => clusters.push((*l, vec![*c])),
        }
    }
    let high = clusters.iter().map(|c| c.0).max().unwrap_or(0);
    for l in (1..=high).rev() {
        let mut i = 0;
        while i < clusters.len() {
            if clusters[i].0 < l {
                i += 1;
                continue;
            }
            let j = (i..clusters.len()).find(|k| clusters[*k].0 < l).unwrap_or(clusters.len());
            clusters[i..j].reverse();
            i = j
        }
    }
    // L4: brackets that are written from the right face the other way
    let mirror = |c: char| match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '«' => '»',
        '»' => '«',
        '‹' => '›',
        '›' => '‹',
        _ => c,
    };
    clusters.into_iter().flat_map(|(l, cs)| cs.into_iter().map(move |c| if l % 2 == 1 { mirror(c) } else { c })).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    fn v(s: &str) -> String {
        visual(&s.chars().collect::<Vec<_>>()).into_iter().collect()
    }
    /// Hebrew from the right, numbers and Latin words in it from the left, brackets facing the right way; Latin text as it is.
    #[test]
    fn lines_from_the_right() {
        assert_eq!(v("Grüße aus München"), "Grüße aus München");
        assert_eq!(v("שלום"), "םולש");
        assert_eq!(v("שלום עולם 2026"), "2026 םלוע םולש");
        assert_eq!(v("Tel Aviv שלום"), "Tel Aviv םולש");
        assert_eq!(v("(שלום)"), "(םולש)");
        assert_eq!(v("שלום 1.5 x"), "x 1.5 םולש");
    }
    /// Seen, lam with alef, meem: four letters, three forms, from the right; a letter alone is isolated.
    #[test]
    fn arabic_letters_join() {
        assert_eq!(v("سلام"), "\u{FEE1}\u{FEFC}\u{FEB3}");
        assert_eq!(joined(&['\u{0628}']), ['\u{FE8F}']);
        // beh, beh, beh: initial, medial, final
        assert_eq!(joined(&['\u{0628}'; 3]), ['\u{FE91}', '\u{FE92}', '\u{FE90}']);
        // dal joins on its right only: the beh after it begins anew
        assert_eq!(joined(&['\u{0628}', '\u{062F}', '\u{0628}']), ['\u{FE91}', '\u{FEAA}', '\u{FE8F}']);
        // a mark between two letters does not part them
        assert_eq!(joined(&['\u{0628}', '\u{064E}', '\u{0628}']), ['\u{FE91}', '\u{064E}', '\u{FE90}']);
        assert_eq!(plain('\u{FEFC}'), ['\u{0644}', '\u{0627}']);
        assert_eq!(plain('\u{FEB3}'), ['\u{0633}']);
        // Persian: keheh and gaf
        assert_eq!(joined(&['\u{06A9}', '\u{06AF}']), ['\u{FB90}', '\u{FB93}']);
    }
}
