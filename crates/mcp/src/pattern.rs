//! Regular expression subset for schema `pattern`s. A state-set simulation, so matching time is linear and nothing can blow up.

const MAX_OPS: usize = 4096;

#[derive(Clone)]
enum Op {
    /// Any character in (or, negated, outside) the ranges.
    Set(Vec<(char, char)>, bool),
    Start,
    End,
    Split(usize, usize),
    Jump(usize),
    Match,
}
enum Node {
    Op(Op),
    Seq(Vec<Node>),
    Alt(Vec<Node>),
    Repeat(Box<Node>, usize, Option<usize>),
}
pub struct Pattern(Vec<Op>);
impl Pattern {
    /// `None` for syntax outside the subset.
    pub fn parse(re: &str) -> Option<Pattern> {
        let mut p = Parser { c: re.chars().collect(), i: 0, depth: 0 };
        let n = p.alternatives()?;
        let mut ops = vec![];
        emit(&n, &mut ops);
        ops.push(Op::Match);
        (p.i == p.c.len() && ops.len() < MAX_OPS).then_some(Pattern(ops))
    }
    /// Unanchored search, as JSON Schema demands.
    pub fn matches(&self, text: &str) -> bool {
        let n = text.chars().count();
        let mut now = vec![false; self.0.len()];
        for (i, c) in text.chars().map(Some).chain([None]).enumerate() {
            self.enter(0, i == 0, i == n, &mut now);
            let mut next = vec![false; now.len()];
            for (pc, op) in self.0.iter().enumerate().filter(|(pc, _)| now[*pc]) {
                match op {
                    Op::Match => return true,
                    Op::Set(r, neg) if c.is_some_and(|c| r.iter().any(|(a, b)| (*a..=*b).contains(&c)) != *neg) => {
                        self.enter(pc + 1, false, i + 1 == n, &mut next)
                    }
                    _ => {}
                }
            }
            now = next;
        }
        false
    }
    fn enter(&self, pc: usize, start: bool, end: bool, set: &mut [bool]) {
        let mut todo = vec![pc];
        while let Some(pc) = todo.pop() {
            if std::mem::replace(&mut set[pc], true) {
                continue;
            }
            match &self.0[pc] {
                Op::Split(a, b) => todo.extend([*a, *b]),
                Op::Jump(a) => todo.push(*a),
                Op::Start if start => todo.push(pc + 1),
                Op::End if end => todo.push(pc + 1),
                _ => {}
            }
        }
    }
}
fn emit(n: &Node, ops: &mut Vec<Op>) {
    if ops.len() >= MAX_OPS {
        return;
    }
    match n {
        Node::Op(o) => ops.push(o.clone()),
        Node::Seq(v) => v.iter().for_each(|n| emit(n, ops)),
        Node::Alt(v) => {
            let mut jumps = vec![];
            for (i, n) in v.iter().enumerate() {
                let split = ops.len();
                if i + 1 < v.len() {
                    ops.push(Op::Split(split + 1, 0));
                }
                emit(n, ops);
                if i + 1 < v.len() {
                    jumps.push(ops.len());
                    ops.push(Op::Jump(0));
                    ops[split] = Op::Split(split + 1, ops.len());
                }
            }
            let end = ops.len();
            jumps.into_iter().for_each(|j| ops[j] = Op::Jump(end));
        }
        Node::Repeat(n, min, max) => {
            for _ in 0..*min {
                emit(n, ops);
                if ops.len() >= MAX_OPS {
                    return;
                }
            }
            let Some(max) = max else {
                let top = ops.len();
                ops.push(Op::Match);
                emit(n, ops);
                ops.push(Op::Jump(top));
                ops[top] = Op::Split(top + 1, ops.len());
                return;
            };
            let mut splits = vec![];
            for _ in *min..*max {
                splits.push(ops.len());
                ops.push(Op::Match);
                emit(n, ops);
                if ops.len() >= MAX_OPS {
                    return;
                }
            }
            let end = ops.len();
            splits.into_iter().for_each(|s| ops[s] = Op::Split(s + 1, end));
        }
    }
}
struct Parser {
    c: Vec<char>,
    i: usize,
    depth: usize,
}
impl Parser {
    fn peek(&self) -> Option<char> {
        self.c.get(self.i).copied()
    }
    fn next(&mut self) -> Option<char> {
        self.i += 1;
        self.c.get(self.i - 1).copied()
    }
    fn eat(&mut self, c: char) -> bool {
        let hit = self.peek() == Some(c);
        self.i += hit as usize;
        hit
    }
    fn alternatives(&mut self) -> Option<Node> {
        let (mut alts, mut seq) = (vec![], vec![]);
        while let Some(c) = self.peek().filter(|c| *c != ')') {
            if c == '|' {
                self.i += 1;
                alts.push(Node::Seq(std::mem::take(&mut seq)));
            } else {
                seq.push(self.piece()?);
            }
        }
        alts.push(Node::Seq(seq));
        Some(Node::Alt(alts))
    }
    fn piece(&mut self) -> Option<Node> {
        let atom = match self.next()? {
            '.' => Node::Op(Op::Set(vec![('\n', '\n')], true)),
            '^' => Node::Op(Op::Start),
            '$' => Node::Op(Op::End),
            '[' => self.class()?,
            '\\' => match self.escape()? {
                Esc::Set(s, neg) => Node::Op(Op::Set(s, neg)),
                Esc::Char(c) => Node::Op(Op::Set(vec![(c, c)], false)),
            },
            '(' => {
                self.depth += 1;
                if self.depth > 16 || (self.eat('?') && !self.eat(':')) {
                    return None;
                }
                let n = self.alternatives()?;
                self.depth -= 1;
                if !self.eat(')') {
                    return None;
                }
                n
            }
            '*' | '+' | '?' | '{' => return None,
            c => Node::Op(Op::Set(vec![(c, c)], false)),
        };
        let (min, max) = match self.peek() {
            Some('*') => (0, None),
            Some('+') => (1, None),
            Some('?') => (0, Some(1)),
            Some('{') => {
                let len = self.c[self.i..].iter().position(|c| *c == '}')?;
                let body: String = self.c[self.i + 1..self.i + len].iter().collect();
                self.i += len;
                let (a, b) = body.split_once(',').unwrap_or((&body, &body));
                (a.parse().ok()?, if b.is_empty() { None } else { Some(b.parse().ok()?) })
            }
            _ => return Some(atom),
        };
        self.i += 1;
        let ok = !matches!(self.peek(), Some('*' | '+' | '?')) && max.is_none_or(|m| min <= m && m <= 1000) && min <= 1000;
        ok.then(|| Node::Repeat(Box::new(atom), min, max))
    }
    fn class(&mut self) -> Option<Node> {
        let neg = self.eat('^');
        let mut set = vec![];
        loop {
            let lo = match self.next()? {
                ']' if !set.is_empty() => return Some(Node::Op(Op::Set(set, neg))),
                '\\' => match self.escape()? {
                    Esc::Set(s, false) => {
                        set.extend(s);
                        continue;
                    }
                    Esc::Set(..) => return None,
                    Esc::Char(c) => c,
                },
                c => c,
            };
            let range = self.peek() == Some('-') && self.c.get(self.i + 1).is_some_and(|c| *c != ']');
            let hi = if range {
                self.i += 1;
                match self.next()? {
                    '\\' => match self.escape()? {
                        Esc::Char(c) => c,
                        Esc::Set(..) => return None,
                    },
                    c => c,
                }
            } else {
                lo
            };
            set.push((lo, hi));
        }
    }
    /// What follows a backslash.
    fn escape(&mut self) -> Option<Esc> {
        let c = self.next()?;
        let set = match c.to_ascii_lowercase() {
            'd' => vec![('0', '9')],
            'w' => vec![('0', '9'), ('A', 'Z'), ('_', '_'), ('a', 'z')],
            's' => vec![('\t', '\r'), (' ', ' ')],
            'n' | 't' | 'r' if c.is_lowercase() => {
                return Some(Esc::Char(if c == 'n' {
                    '\n'
                } else if c == 't' {
                    '\t'
                } else {
                    '\r'
                }));
            }
            _ => return (!c.is_alphanumeric()).then_some(Esc::Char(c)),
        };
        Some(Esc::Set(set, c.is_ascii_uppercase()))
    }
}
enum Esc {
    Char(char),
    Set(Vec<(char, char)>, bool),
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matching() {
        let cases: [(&str, &[&str], &[&str]); 17] = [
            ("abc", &["abc", "xabcx"], &["ab", ""]),
            ("^abc$", &["abc"], &["xabc", "abcx"]),
            ("^c[0-9]+$", &["c1", "c123"], &["c", "d1", "c1x"]),
            (r"^\d{2}:\d{2}:\d{2}[:;]\d{2}$", &["01:02:03:04", "01:02:03;04"], &["1:02:03:04", "01:02:03-04"]),
            ("^(in|out|both)$", &["in", "out", "both"], &["inout", "bot"]),
            ("^a*b?c{2,3}$", &["cc", "aaabccc"], &["c", "bcccc", "abbcc"]),
            ("^(a|b)*$", &["", "abba"], &["abc"]),
            ("^(?:ab)+$", &["ab", "abab"], &["aba", ""]),
            (r"^[^/\s]+$", &["x.y"], &["a/b", "a b"]),
            (r"^\W$", &["-"], &["a"]),
            ("^a.c$", &["abc", "a😀c"], &["a\nc"]),
            (r"^\.$", &["."], &["x"]),
            ("^[a-]$", &["a", "-"], &["b"]),
            ("^(a*)*$", &["aaaa", ""], &["b"]),
            ("^a{3}$", &["aaa"], &["aa", "aaaa"]),
            ("^a{2,}$", &["aa", "aaaaa"], &["a"]),
            ("", &["", "x"], &[]),
        ];
        for (re, yes, no) in cases {
            let p = Pattern::parse(re).unwrap_or_else(|| panic!("{re}"));
            yes.iter().for_each(|s| assert!(p.matches(s), "{re} should match {s:?}"));
            no.iter().for_each(|s| assert!(!p.matches(s), "{re} should not match {s:?}"));
        }
        for bad in [
            "(",
            "a)",
            "[",
            "*a",
            "a**",
            "(?=x)",
            r"\b",
            r"\1",
            "a{2",
            "a{3,2}",
            "a{9999}",
            "(((((((((((((((((a)))))))))))))))))",
            "(a{900}){900}",
        ] {
            assert!(Pattern::parse(bad).is_none(), "{bad}");
        }
    }
    #[test]
    fn no_blowup() {
        let p = Pattern::parse("^(a+)+(a|aa)*(a*)*b$").unwrap();
        assert!(!p.matches(&"a".repeat(5000)));
    }
}
