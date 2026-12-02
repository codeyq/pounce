//! Searching texts: plain words and regular expressions. The matcher runs all ways through a pattern side by side, so that its time grows with the
//! length of the text and of the pattern and no pattern can hang it.
use pn_base::*;
use regex_syntax::ParserBuilder;
use regex_syntax::hir::{Class, Hir, HirKind, Look};

enum Inst {
    /// One of these characters.
    Char(Vec<(char, char)>),
    /// Both, the first one is preferred.
    Split(usize, usize),
    Jump(usize),
    Save(usize),
    Look(Look),
    Match,
}
/// Places of a match and of its groups, bytes.
pub type Found = Vec<Option<(usize, usize)>>;
pub struct Pattern {
    prog: Vec<Inst>,
    groups: usize,
    names: Vec<(String, usize)>,
    whole: bool,
}
const MOST: usize = 20_000;

impl Pattern {
    /// `case`: upper and lower case differ. `whole`: not inside of a longer Latin word or number.
    pub fn new(find: &str, regex: bool, case: bool, whole: bool) -> Result<Pattern> {
        ensure!(!find.is_empty(), "find: what to look for is missing");
        let text = if regex { find.to_string() } else { regex_syntax::escape(find) };
        let hir = ParserBuilder::new().case_insensitive(!case).build().parse(&text).map_err(|e| {
            let words = e.to_string();
            let last = words.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim().trim_start_matches("error: ").to_string();
            anyhow!("find: '{find}' is not a regular expression: {last}")
        })?;
        let mut p = Pattern { prog: vec![], groups: 1, names: vec![], whole };
        p.prog.push(Inst::Save(0));
        p.compile(&hir)?;
        p.prog.push(Inst::Save(1));
        p.prog.push(Inst::Match);
        Ok(p)
    }
    fn push(&mut self, i: Inst) -> Result<usize> {
        ensure!(self.prog.len() < MOST, "find: the pattern is too long");
        self.prog.push(i);
        Ok(self.prog.len() - 1)
    }
    fn compile(&mut self, h: &Hir) -> Result<()> {
        match h.kind() {
            HirKind::Empty => {}
            HirKind::Literal(l) => {
                let s = std::str::from_utf8(&l.0).context("find: bytes that are no text")?.to_string();
                for c in s.chars() {
                    self.push(Inst::Char(vec![(c, c)]))?;
                }
            }
            HirKind::Class(Class::Unicode(c)) => {
                self.push(Inst::Char(c.iter().map(|r| (r.start(), r.end())).collect()))?;
            }
            HirKind::Class(Class::Bytes(_)) => bail!("find: bytes that are no text"),
            HirKind::Look(l) => {
                self.push(Inst::Look(*l))?;
            }
            HirKind::Capture(c) => {
                let i = c.index as usize;
                self.groups = self.groups.max(i + 1);
                if let Some(n) = &c.name {
                    self.names.push((n.to_string(), i))
                }
                self.push(Inst::Save(2 * i))?;
                self.compile(&c.sub)?;
                self.push(Inst::Save(2 * i + 1))?;
            }
            HirKind::Concat(v) => {
                for x in v {
                    self.compile(x)?
                }
            }
            HirKind::Alternation(v) => {
                let mut ends = vec![];
                for (k, x) in v.iter().enumerate() {
                    if k + 1 == v.len() {
                        self.compile(x)?;
                        break;
                    }
                    let s = self.push(Inst::Split(0, 0))?;
                    self.compile(x)?;
                    ends.push(self.push(Inst::Jump(0))?);
                    let n = self.prog.len();
                    self.prog[s] = Inst::Split(s + 1, n);
                }
                let n = self.prog.len();
                for e in ends {
                    self.prog[e] = Inst::Jump(n)
                }
            }
            HirKind::Repetition(r) => {
                let split = |a, b| if r.greedy { Inst::Split(a, b) } else { Inst::Split(b, a) };
                for _ in 0..r.min {
                    self.compile(&r.sub)?
                }
                match r.max {
                    None => {
                        let s = self.push(Inst::Split(0, 0))?;
                        self.compile(&r.sub)?;
                        self.push(Inst::Jump(s))?;
                        let n = self.prog.len();
                        self.prog[s] = split(s + 1, n);
                    }
                    Some(m) => {
                        let mut skips = vec![];
                        for _ in r.min..m {
                            skips.push(self.push(Inst::Split(0, 0))?);
                            self.compile(&r.sub)?
                        }
                        let n = self.prog.len();
                        for s in skips {
                            self.prog[s] = split(s + 1, n)
                        }
                    }
                }
            }
        }
        Ok(())
    }
    /// The first match at or behind `start`.
    pub fn find_at(&self, text: &str, start: usize) -> Option<Found> {
        struct Threads {
            list: Vec<(usize, Vec<usize>)>,
            on: Vec<usize>,
        }
        const NONE: usize = usize::MAX;
        let slots = 2 * self.groups;
        let mut now = Threads { list: vec![], on: vec![0; self.prog.len()] };
        let mut next = Threads { list: vec![], on: vec![0; self.prog.len()] };
        let mut step = 0;
        // follow everything that takes no character
        let add = |t: &mut Threads, step: usize, pc: usize, caps: Vec<usize>, at: usize| {
            let mut todo = vec![(pc, caps)];
            while let Some((pc, mut caps)) = todo.pop() {
                if t.on[pc] == step {
                    continue;
                }
                t.on[pc] = step;
                match &self.prog[pc] {
                    Inst::Jump(n) => todo.push((*n, caps)),
                    Inst::Split(a, b) => {
                        todo.push((*b, caps.clone()));
                        todo.push((*a, caps))
                    }
                    Inst::Save(s) => {
                        caps[*s] = at;
                        todo.push((pc + 1, caps))
                    }
                    Inst::Look(l) => {
                        if looks(*l, text, at) {
                            todo.push((pc + 1, caps))
                        }
                    }
                    Inst::Char(_) | Inst::Match => t.list.push((pc, caps)),
                }
            }
        };
        let mut best: Option<Vec<usize>> = None;
        let mut at = start;
        loop {
            step += 1;
            if best.is_none() {
                let fresh: Vec<(usize, Vec<usize>)> = std::mem::take(&mut now.list);
                for (pc, caps) in fresh {
                    // threads of before stay in front of a new one
                    now.on[pc] = step;
                    now.list.push((pc, caps))
                }
                add(&mut now, step, 0, vec![NONE; slots], at);
            }
            if now.list.is_empty() && best.is_some() {
                break;
            }
            let c = text[at..].chars().next();
            let after = at + c.map_or(0, char::len_utf8);
            next.list.clear();
            step += 1;
            for (pc, caps) in std::mem::take(&mut now.list) {
                match &self.prog[pc] {
                    Inst::Char(v) => {
                        if c.is_some_and(|c| v.iter().any(|r| r.0 <= c && c <= r.1)) {
                            add(&mut next, step, pc + 1, caps, after)
                        }
                    }
                    Inst::Match => {
                        best = Some(caps);
                        // ways that are less preferred end here
                        break;
                    }
                    _ => {}
                }
            }
            std::mem::swap(&mut now, &mut next);
            if c.is_none() {
                break;
            }
            at = after;
        }
        best.map(|b| b.chunks(2).map(|c| (c[0] != NONE && c[1] != NONE).then_some((c[0], c[1]))).collect())
    }
    /// All matches, from left to right, without overlaps.
    pub fn find_all(&self, text: &str) -> Vec<Found> {
        let mut out = vec![];
        let mut at = 0;
        while at <= text.len() {
            let Some(f) = self.find_at(text, at) else { break };
            let (a, b) = f[0].unwrap_or((at, at));
            let next = if b > a { b } else { b + text[b..].chars().next().map_or(1, char::len_utf8) };
            if !self.whole || alone(text, a, b) {
                out.push(f);
            }
            at = next.max(at + 1);
            while at < text.len() && !text.is_char_boundary(at) {
                at += 1
            }
        }
        out
    }
    /// The text in the place of a match: `$1`, `${name}`, `$0` are what was found, `$$` is a dollar.
    pub fn expand(&self, with: &str, text: &str, f: &Found) -> Result<String> {
        let group = |i: usize| -> Result<&str> {
            ensure!(i < self.groups, "with: there is no group {i}, the pattern has {}", self.groups - 1);
            Ok(f.get(i).copied().flatten().map_or("", |(a, b)| &text[a..b]))
        };
        let mut out = String::new();
        let mut rest = with;
        while let Some(i) = rest.find('$') {
            out.push_str(&rest[..i]);
            rest = &rest[i + 1..];
            if let Some(r) = rest.strip_prefix('$') {
                out.push('$');
                rest = r
            } else if let Some((name, r)) = rest.strip_prefix('{').and_then(|r| r.split_once('}')) {
                let i = match name.parse() {
                    Ok(i) => i,
                    Err(_) => self.names.iter().find(|n| n.0 == name).with_context(|| format!("with: there is no group '{name}'"))?.1,
                };
                out.push_str(group(i)?);
                rest = r
            } else {
                let n = rest.bytes().take_while(u8::is_ascii_digit).count();
                ensure!(n > 0, "with: $ is followed by the number of a group, {{name}} or another $");
                out.push_str(group(rest[..n].parse()?)?);
                rest = &rest[n..]
            }
        }
        out.push_str(rest);
        Ok(out)
    }
}
/// Not part of a longer word or number where words are parted.
fn alone(text: &str, a: usize, b: usize) -> bool {
    let edge = |i: usize| pn_model::transcript::word_edge(text[..i].chars().next_back(), text[i..].chars().next());
    edge(a) && edge(b)
}
fn looks(l: Look, text: &str, at: usize) -> bool {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let (before, after) = (text[..at].chars().next_back(), text[at..].chars().next());
    let (w0, w1) = (word(before), word(after));
    match l {
        Look::Start => at == 0,
        Look::End => at == text.len(),
        Look::StartLF | Look::StartCRLF => at == 0 || before == Some('\n'),
        Look::EndLF | Look::EndCRLF => at == text.len() || after == Some('\n'),
        Look::WordAscii | Look::WordUnicode => w0 != w1,
        Look::WordAsciiNegate | Look::WordUnicodeNegate => w0 == w1,
        Look::WordStartAscii | Look::WordStartUnicode => !w0 && w1,
        Look::WordEndAscii | Look::WordEndUnicode => w0 && !w1,
        Look::WordStartHalfAscii | Look::WordStartHalfUnicode => !w0,
        Look::WordEndHalfAscii | Look::WordEndHalfUnicode => !w1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn all(find: &str, regex: bool, text: &str) -> Vec<String> {
        let p = Pattern::new(find, regex, true, false).unwrap();
        p.find_all(text).iter().map(|f| text[f[0].unwrap().0..f[0].unwrap().1].to_string()).collect()
    }
    #[test]
    fn finds() {
        assert_eq!(all("a+b", false, "a+b aab"), ["a+b"]);
        assert_eq!(all("a+b", true, "a+b aab"), ["aab"]);
        assert_eq!(all(r"\d{4}年", true, "2025年与2026年"), ["2025年", "2026年"]);
        assert_eq!(all(r"\p{Han}+", true, "光 is 时间"), ["光", "时间"]);
        assert_eq!(all("<.+?>", true, "<a><b>"), ["<a>", "<b>"]);
        assert_eq!(all("<.+>", true, "<a><b>"), ["<a><b>"]);
        assert_eq!(all("cat|category", true, "category"), ["cat"], "the first way that fits, as everywhere");
        assert_eq!(all("(?i)ABC", true, "abc aBc"), ["abc", "aBc"]);
        assert_eq!(all("^.", true, "ab\ncd"), ["a"]);
        assert_eq!(all("(?m)^.", true, "ab\ncd"), ["a", "c"]);
        assert_eq!(all("x*", true, "axxb"), ["", "xx", "", ""]);
        assert!(Pattern::new("(", true, true, false).is_err() && Pattern::new("", false, true, false).is_err());
    }
    #[test]
    fn replaces_groups() {
        let p = Pattern::new(r"(?<y>\d+)-(\d+)", true, true, false).unwrap();
        let t = "on 2026-11 and 1-2";
        let f = p.find_all(t);
        assert_eq!(f.len(), 2);
        assert_eq!(p.expand("$2/${y}$$", t, &f[0]).unwrap(), "11/2026$");
        assert!(p.expand("$3", t, &f[0]).is_err() && p.expand("$x", t, &f[0]).is_err() && p.expand("${z}", t, &f[0]).is_err());
    }
    #[test]
    fn words_stand_alone() {
        let p = Pattern::new("art", false, false, true).unwrap();
        assert_eq!(p.find_all("Art, start, art艺术").len(), 2);
        let p = Pattern::new("光", false, false, true).unwrap();
        assert_eq!(p.find_all("时光里的光").len(), 2, "Chinese has no spaces between words");
        // nor have Thai, Lao, Khmer and Burmese; a part of a syllable is no word, and Latin words among them are
        for (find, text, n) in [("ทะเลสาบ", "เราพักที่ทะเลสาบไซรัมเมื่อวาน", 1), ("ที", "ที่นี่ที", 1), ("ก", "เกม ก", 1), ("ທະເລ", "ພວກເຮົາໄປທະເລສາບ", 1), ("បឹង", "យើងស្នាក់នៅបឹងសៃរ៉ាំ", 1), ("ကန်", "ဆိုင်ရမ်ကန်မှာ", 1), ("Sayram", "ไปSayramเมื่อวาน Sayrams", 1), ("๒", "๑๒ ๒", 1), ("cafe", "cafe\u{301} cafe", 1)] {
            let p = Pattern::new(find, false, false, true).unwrap();
            assert_eq!(p.find_all(text).len(), n, "{find} in {text}");
        }
    }
    /// No pattern hangs it, and what is found is a match.
    #[test]
    fn any_pattern_ends() {
        let t = "a".repeat(400);
        let p = Pattern::new("(a*)*(a|aa)*b", true, true, false).unwrap();
        let at = std::time::Instant::now();
        assert!(p.find_all(&t).is_empty());
        assert!(at.elapsed().as_secs() < 5, "{:?}", at.elapsed());
        let parts = ["a", "b", ".", "[a-c]", "(ab|c)", "x*", "a+?", "\\d", "^", "$", "\\b", "光", "(?:时|间){1,3}", "|"];
        let mut seed = 3u64;
        let mut rnd = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        for _ in 0..3000 {
            let re: String = (0..1 + rnd(6)).map(|_| parts[rnd(parts.len())]).collect();
            let text: String = (0..rnd(20)).map(|_| ["a", "b", "c", "x", "1", " ", "光", "时", "间", "\n"][rnd(10)]).collect();
            let Ok(p) = Pattern::new(&re, true, true, false) else { continue };
            let mut last = 0;
            for f in p.find_all(&text) {
                let (a, b) = f[0].unwrap();
                assert!(a <= b && b <= text.len() && a >= last && text.is_char_boundary(a) && text.is_char_boundary(b), "{re} in {text:?}");
                last = b
            }
        }
    }
}
