//! What an OpenColorIO configuration needs of YAML 1.2: block and flow collections, plain and quoted scalars, literal and folded text, local tags, comments.
//! Not here: anchors, aliases, directives, several documents (they are refused by name). A configuration comes from strangers: how deep, how many and how
//! long is limited, every key stands once.
use pn_base::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Text(String),
    List(Vec<Node>),
    /// In the order of the file.
    Map(Vec<(String, Node)>),
    /// Nothing is written.
    None,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// Without its exclamation mark: `ColorSpace`.
    pub tag: String,
    pub kind: Kind,
    /// Where it begins, from 1.
    pub line: usize,
}
impl Node {
    fn new(kind: Kind, line: usize) -> Node {
        Node { tag: String::new(), kind, line }
    }
    pub fn get(&self, key: &str) -> Option<&Node> {
        match &self.kind {
            Kind::Map(m) => m.iter().find(|x| x.0 == key).map(|x| &x.1),
            _ => None,
        }
    }
    pub fn map(&self) -> &[(String, Node)] {
        match &self.kind {
            Kind::Map(m) => m,
            _ => &[],
        }
    }
    pub fn list(&self) -> &[Node] {
        match &self.kind {
            Kind::List(v) => v,
            _ => &[],
        }
    }
    pub fn text(&self) -> Option<&str> {
        match &self.kind {
            Kind::Text(s) => Some(s),
            _ => None,
        }
    }
}
const DEEP: usize = 48;
const NODES: usize = 400_000;
pub const BYTES: usize = 16 << 20;

struct Line<'a> {
    no: usize,
    indent: usize,
    /// Without its indentation, its comment and what is behind it.
    text: &'a str,
}
struct P<'a> {
    raw: Vec<&'a str>,
    /// Those with something in them.
    lines: Vec<Line<'a>>,
    i: usize,
    nodes: usize,
}
pub fn parse(text: &str) -> Result<Node> {
    ensure!(text.len() <= BYTES, "the file has {} bytes, at most {BYTES} are read", text.len());
    let raw: Vec<&str> = text.strip_prefix('\u{feff}').unwrap_or(text).lines().collect();
    let mut lines = vec![];
    for (k, l) in raw.iter().enumerate() {
        let l = l.trim_end_matches('\r');
        let body = l.trim_start_matches(' ');
        if k == 0 && body.starts_with('%') {
            bail!("line 1: YAML directives are not read")
        }
        if body.starts_with('\t') && !body.trim().is_empty() && !body.trim().starts_with('#') {
            bail!("line {}: tabs do not indent in YAML", k + 1)
        }
        let cut = uncommented(body);
        if cut.trim().is_empty() || l == "---" || l == "..." {
            continue;
        }
        lines.push(Line { no: k + 1, indent: l.len() - body.len(), text: cut.trim_end() })
    }
    let mut p = P { raw, lines, i: 0, nodes: 0 };
    if p.lines.is_empty() {
        return Ok(Node::new(Kind::None, 1));
    }
    let indent = p.lines[0].indent;
    let n = p.block(indent, 0)?;
    if let Some(l) = p.lines.get(p.i) {
        bail!("line {}: '{}' belongs to nothing", l.no, short(l.text))
    }
    Ok(n)
}
fn short(s: &str) -> String {
    s.chars().take(40).collect()
}
/// A line without its comment (not where a quote is open).
fn uncommented(l: &str) -> &str {
    if !l.contains('#') {
        return l;
    }
    let b = l.as_bytes();
    let mut q = 0u8;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' if q == b'"' => i += 1,
            c @ (b'"' | b'\'') if q == 0 && (i == 0 || matches!(b[i - 1], b' ' | b'[' | b'{' | b',' | b':')) => q = c,
            c if c == q && q != 0 => q = 0,
            b'#' if q == 0 && (i == 0 || b[i - 1] == b' ' || b[i - 1] == b'\t') => return &l[..i],
            _ => {}
        }
        i += 1
    }
    l
}
/// Where the value of `key: value` begins in a line; None: it is no entry of a map.
fn key_end(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = 0;
    if matches!(b.first(), Some(b'"' | b'\'')) {
        let q = b[0];
        i = 1;
        while i < b.len() && b[i] != q {
            i += if b[i] == b'\\' && q == b'"' { 2 } else { 1 }
        }
        i += 1;
        while i < b.len() && b[i] == b' ' {
            i += 1
        }
        return (i < b.len() && b[i] == b':' && (i + 1 == b.len() || b[i + 1] == b' ')).then_some(i);
    }
    if matches!(b.first(), Some(b'[' | b'{' | b'!' | b'|' | b'>')) {
        return None;
    }
    while i < b.len() {
        if b[i] == b':' && (i + 1 == b.len() || b[i + 1] == b' ') {
            return Some(i);
        }
        i += 1
    }
    None
}
impl<'a> P<'a> {
    fn count(&mut self, line: usize, deep: usize) -> Result<()> {
        self.nodes += 1;
        ensure!(self.nodes <= NODES, "line {line}: the file holds more than {NODES} values");
        ensure!(deep <= DEEP, "line {line}: it is nested more than {DEEP} deep");
        Ok(())
    }
    /// What begins at the line that is next and stands at `indent`.
    fn block(&mut self, indent: usize, deep: usize) -> Result<Node> {
        let l = &self.lines[self.i];
        let (no, text) = (l.no, l.text);
        self.count(no, deep)?;
        if text == "-" || text.starts_with("- ") {
            return self.list(indent, deep);
        }
        if key_end(text).is_some() {
            return self.map(indent, deep);
        }
        self.i += 1;
        self.value(text, no, indent, indent, deep)
    }
    fn list(&mut self, indent: usize, deep: usize) -> Result<Node> {
        let no = self.lines[self.i].no;
        let mut out = vec![];
        while let Some(l) = self.lines.get(self.i).filter(|l| l.indent == indent && (l.text == "-" || l.text.starts_with("- "))) {
            let (at, rest) = (l.no, l.text[1..].trim_start());
            // what stands behind the dash is a block of its own, further in
            let inner = indent + (l.text.len() - rest.len());
            self.count(at, deep)?;
            if rest.is_empty() {
                self.i += 1;
                out.push(self.below(indent + 1, at, deep)?);
            } else if key_end(rest).is_some() || rest.starts_with("- ") {
                self.lines[self.i] = Line { no: at, indent: inner, text: rest };
                out.push(self.block(inner, deep + 1)?);
            } else {
                self.i += 1;
                out.push(self.value(rest, at, indent, indent + 1, deep + 1)?);
            }
        }
        Ok(Node::new(Kind::List(out), no))
    }
    /// What stands in the lines below, if they are further in than `least`.
    fn below(&mut self, least: usize, no: usize, deep: usize) -> Result<Node> {
        match self.lines.get(self.i).filter(|l| l.indent >= least) {
            Some(l) => {
                let indent = l.indent;
                self.block(indent, deep + 1)
            }
            None => Ok(Node::new(Kind::None, no)),
        }
    }
    fn map(&mut self, indent: usize, deep: usize) -> Result<Node> {
        let no = self.lines[self.i].no;
        let mut out: Vec<(String, Node)> = vec![];
        let mut seen = std::collections::HashSet::new();
        while let Some(l) = self.lines.get(self.i).filter(|l| l.indent == indent) {
            let (at, text) = (l.no, l.text);
            if text.starts_with("- ") || text == "-" {
                break;
            }
            let k = key_end(text).with_context(|| format!("line {at}: '{}' is no entry of a map", short(text)))?;
            let key = scalar(text[..k].trim(), at)?;
            ensure!(key != "<<", "line {at}: merge keys are not read");
            ensure!(seen.insert(key.clone()), "line {at}: '{key}' stands twice");
            self.count(at, deep)?;
            let rest = text[k + 1..].trim();
            self.i += 1;
            let v = if rest.is_empty() {
                // a list may stand as far in as its key
                let same = self.lines.get(self.i).is_some_and(|l| l.indent == indent && (l.text == "-" || l.text.starts_with("- ")));
                self.below(if same { indent } else { indent + 1 }, at, deep)?
            } else {
                self.value(rest, at, indent, indent + 1, deep + 1)?
            };
            out.push((key, v));
        }
        Ok(Node::new(Kind::Map(out), no))
    }
    /// A value that begins in a line: a scalar, a flow collection, a block of text, or a tag with any of them behind or below it. `outer`: how far in
    /// the line is, `least`: how far what goes on below has to be.
    fn value(&mut self, s: &str, no: usize, outer: usize, least: usize, deep: usize) -> Result<Node> {
        self.count(no, deep)?;
        if let Some(t) = s.strip_prefix('!') {
            let (tag, rest) = t.split_once(' ').unwrap_or((t, ""));
            let tag = tag.trim_start_matches('<').trim_end_matches('>').trim_start_matches('!').to_string();
            ensure!(tag.len() <= 200, "line {no}: the tag is too long");
            let rest = rest.trim();
            let mut n = if rest.is_empty() { self.below(least, no, deep)? } else { self.value(rest, no, outer, least, deep + 1)? };
            n.tag = tag;
            return Ok(n);
        }
        if s.starts_with(['&', '*']) {
            bail!("line {no}: anchors and aliases are not read")
        }
        if let Some(c) = s.chars().next().filter(|c| matches!(c, '|' | '>')) {
            return self.text_block(c == '>', &s[1..], no, outer);
        }
        if s.starts_with(['[', '{']) {
            // it goes on until it is closed
            let mut all = s.to_string();
            while !closed(&all) {
                let l = self.lines.get(self.i).with_context(|| format!("line {no}: it is never closed"))?;
                all.push(' ');
                all += l.text;
                ensure!(all.len() <= BYTES, "line {no}: it is too long");
                self.i += 1;
            }
            let mut f = Flow { s: &all, i: 0, no, nodes: &mut self.nodes };
            let n = f.value(deep)?;
            f.space();
            ensure!(f.i == all.len(), "line {no}: '{}' stands behind it", short(&all[f.i..]));
            return Ok(n);
        }
        // a plain or quoted scalar may go on in the lines below
        let mut all = s.to_string();
        let open = |a: &str| match a.as_bytes().first() {
            Some(b'"') => !quoted(a, '"'),
            Some(b'\'') => !quoted(a, '\''),
            _ => false,
        };
        while let Some(l) = self.lines.get(self.i).filter(|l| l.indent >= least || open(&all)) {
            if !open(&all) && (key_end(l.text).is_some() || l.text.starts_with("- ")) {
                break;
            }
            all.push(' ');
            all += l.text;
            ensure!(all.len() <= 1 << 20, "line {no}: the text is too long");
            self.i += 1;
        }
        Ok(Node::new(if all == "~" || all == "null" { Kind::None } else { Kind::Text(scalar(&all, no)?) }, no))
    }
    fn text_block(&mut self, fold: bool, how: &str, no: usize, outer: usize) -> Result<Node> {
        ensure!(how.len() < 4 && how.chars().all(|c| matches!(c, '-' | '+' | '0'..='9')), "line {no}: '{}' is not read behind | or >", short(how));
        let mut lines: Vec<&str> = vec![];
        let mut k = no;
        let mut inner = None;
        while let Some(l) = self.raw.get(k) {
            let body = l.trim_start_matches(' ');
            let indent = l.len() - body.len();
            if body.trim().is_empty() {
                lines.push("");
            } else if indent > outer {
                let i = *inner.get_or_insert(indent);
                lines.push(l.get(i.min(indent)..).unwrap_or("").trim_end());
            } else {
                break;
            }
            k += 1
        }
        while lines.last().is_some_and(|l| l.is_empty()) {
            lines.pop();
        }
        while self.lines.get(self.i).is_some_and(|l| l.no <= k) {
            self.i += 1
        }
        let mut t = lines.join(if fold { " " } else { "\n" });
        if !how.contains('-') && !t.is_empty() {
            t.push('\n')
        }
        Ok(Node::new(Kind::Text(t), no))
    }
}
/// A quote that began is closed at the end.
fn quoted(s: &str, q: char) -> bool {
    let b = s.as_bytes();
    let q = q as u8;
    let mut i = 1;
    while i < b.len() {
        if b[i] == b'\\' && q == b'"' {
            i += 1
        } else if b[i] == q {
            if q == b'\'' && b.get(i + 1) == Some(&q) {
                i += 1
            } else {
                return true;
            }
        }
        i += 1
    }
    false
}
/// Every bracket is closed.
fn closed(s: &str) -> bool {
    let (mut n, mut q) = (0i64, 0u8);
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' if q == b'"' => i += 1,
            c @ (b'"' | b'\'') if q == 0 && (i == 0 || matches!(b[i - 1], b' ' | b'[' | b'{' | b',' | b':')) => q = c,
            c if q != 0 && c == q => q = 0,
            b'[' | b'{' if q == 0 => n += 1,
            b']' | b'}' if q == 0 => n -= 1,
            _ => {}
        }
        i += 1
    }
    n <= 0 && q == 0
}
fn scalar(s: &str, no: usize) -> Result<String> {
    let s = s.trim();
    Ok(match s.as_bytes().first() {
        Some(b'"') => {
            let inner = s.get(1..s.len().saturating_sub(1)).filter(|_| s.len() >= 2 && s.ends_with('"')).with_context(|| format!("line {no}: a quote is not closed"))?;
            let mut out = String::new();
            let mut it = inner.chars();
            while let Some(c) = it.next() {
                if c != '\\' {
                    out.push(c);
                    continue;
                }
                match it.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('r') => out.push('\r'),
                    Some(k @ ('x' | 'u' | 'U')) => {
                        let len = if k == 'x' { 2 } else if k == 'u' { 4 } else { 8 };
                        let hex: String = it.by_ref().take(len).collect();
                        out.push(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32).unwrap_or('\u{fffd}'))
                    }
                    Some(c) => out.push(c),
                    None => {}
                }
            }
            out
        }
        Some(b'\'') => s.get(1..s.len().saturating_sub(1)).filter(|_| s.len() >= 2 && s.ends_with('\'')).with_context(|| format!("line {no}: a quote is not closed"))?.replace("''", "'"),
        _ => s.to_string(),
    })
}
struct Flow<'a, 'n> {
    s: &'a str,
    i: usize,
    no: usize,
    nodes: &'n mut usize,
}
impl Flow<'_, '_> {
    fn space(&mut self) {
        while self.s[self.i..].starts_with([' ', '\t']) {
            self.i += 1
        }
    }
    fn peek(&self) -> Option<char> {
        self.s[self.i..].chars().next()
    }
    /// Up to one of these, outside of quotes.
    fn word(&mut self, key: bool) -> Result<String> {
        self.space();
        let from = self.i;
        let b = self.s.as_bytes();
        if let Some(q @ (b'"' | b'\'')) = b.get(self.i).copied() {
            let mut i = self.i + 1;
            while i < b.len() {
                if b[i] == b'\\' && q == b'"' {
                    i += 1
                } else if b[i] == q {
                    if q == b'\'' && b.get(i + 1) == Some(&q) {
                        i += 1
                    } else {
                        break;
                    }
                }
                i += 1
            }
            ensure!(i < b.len(), "line {}: a quote is not closed", self.no);
            self.i = i + 1;
            return scalar(&self.s[from..self.i], self.no);
        }
        while self.i < b.len() {
            match b[self.i] {
                b',' | b']' | b'}' => break,
                b':' if key && (self.i + 1 == b.len() || matches!(b[self.i + 1], b' ' | b',' | b']' | b'}')) => break,
                _ => self.i += 1,
            }
        }
        // (a byte of a longer character is none of these)
        scalar(self.s[from..self.i].trim(), self.no)
    }
    fn value(&mut self, deep: usize) -> Result<Node> {
        *self.nodes += 1;
        ensure!(*self.nodes <= NODES, "line {}: the file holds more than {NODES} values", self.no);
        ensure!(deep <= DEEP, "line {}: it is nested more than {DEEP} deep", self.no);
        self.space();
        let mut tag = String::new();
        if self.peek() == Some('!') {
            let end = self.s[self.i..].find([' ', ',', ']', '}']).map_or(self.s.len(), |k| self.i + k);
            tag = self.s[self.i..end].trim_start_matches('!').trim_start_matches('<').trim_end_matches('>').to_string();
            self.i = end;
            self.space();
        }
        let kind = match self.peek() {
            Some('[') => {
                self.i += 1;
                let mut v = vec![];
                loop {
                    self.space();
                    match self.peek() {
                        Some(']') => {
                            self.i += 1;
                            break Kind::List(v);
                        }
                        Some(',') => self.i += 1,
                        None => bail!("line {}: a list is not closed", self.no),
                        _ => {
                            let was = self.i;
                            v.push(self.value(deep + 1)?);
                            self.space();
                            ensure!(self.i > was && matches!(self.peek(), Some(',' | ']')), "line {}: a list is not understood at '{}'", self.no, short(&self.s[self.i..]));
                        }
                    }
                }
            }
            Some('{') => {
                self.i += 1;
                let mut v: Vec<(String, Node)> = vec![];
                loop {
                    self.space();
                    match self.peek() {
                        Some('}') => {
                            self.i += 1;
                            break Kind::Map(v);
                        }
                        Some(',') => self.i += 1,
                        None => bail!("line {}: a map is not closed", self.no),
                        _ => {
                            let was = self.i;
                            let k = self.word(true)?;
                            self.space();
                            let x = if self.peek() == Some(':') {
                                self.i += 1;
                                self.space();
                                if matches!(self.peek(), Some(',' | '}')) { Node::new(Kind::None, self.no) } else { self.value(deep + 1)? }
                            } else {
                                Node::new(Kind::None, self.no)
                            };
                            self.space();
                            ensure!(self.i > was && matches!(self.peek(), Some(',' | '}')), "line {}: a map is not understood at '{}'", self.no, short(&self.s[self.i..]));
                            ensure!(!v.iter().any(|x| x.0 == k), "line {}: '{k}' stands twice", self.no);
                            v.push((k, x));
                        }
                    }
                }
            }
            _ => {
                let w = self.word(false)?;
                if w == "~" || w == "null" { Kind::None } else { Kind::Text(w) }
            }
        };
        Ok(Node { tag, kind, line: self.no })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn t<'a>(n: &'a Node, way: &[&str]) -> &'a str {
        way.iter().fold(n, |n, k| k.parse::<usize>().ok().and_then(|i| n.list().get(i)).unwrap_or_else(|| n.get(k).unwrap_or_else(|| panic!("{k}")))).text().unwrap_or("")
    }
    #[test]
    fn what_a_configuration_is_written_in() {
        let n = parse("ocio_profile_version: 2.1\n# a comment\nsearch_path: \"a:b # no\"   # yes\nroles:\n  default: raw\n  scene_linear: 'Linear Rec.709 (sRGB)'\ndisplays:\n  sRGB:\n    - !<View> {name: Raw, colorspace: raw}\n    - !<View> {name: \"A, B\", view_transform: x, looks: \"+a, -b\"}\nlooks:\n- !<Look>\n  name: l\n  transform: !<GroupTransform>\n    children:\n      - !<MatrixTransform> {matrix: [1, 2, 3,\n          4.5, -5e-3]}\n      - !<LogTransform>\n        base: 2\ndescription: |\n  two\n    lines\n\nempty:\nfolded: >-\n  one\n  line\nlong: this goes\n  on: here\n").map_err(|e| e.to_string());
        // (a plain text does not go on over what looks like an entry)
        assert!(n.is_err());
        let n = parse("ocio_profile_version: 2.1\n# a comment\nsearch_path: \"a:b # no\"   # yes\nroles:\n  default: raw\n  scene_linear: 'Linear Rec.709 (sRGB)'\ndisplays:\n  sRGB:\n    - !<View> {name: Raw, colorspace: raw}\n    - !<View> {name: \"A, B\", view_transform: x, looks: \"+a, -b\"}\nlooks:\n- !<Look>\n  name: l\n  transform: !<GroupTransform>\n    children:\n      - !<MatrixTransform> {matrix: [1, 2, 3,\n          4.5, -5e-3]}\n      - !<LogTransform>\n        base: 2\ndescription: |\n  two\n    lines\n\nempty:\nfolded: >-\n  one\n  line\nlong: this goes\n  on here\n").unwrap();
        assert_eq!((t(&n, &["search_path"]), t(&n, &["roles", "scene_linear"]), t(&n, &["displays", "sRGB", "1", "name"])), ("a:b # no", "Linear Rec.709 (sRGB)", "A, B"));
        assert_eq!(n.get("displays").unwrap().get("sRGB").unwrap().list()[0].tag, "View");
        assert_eq!((t(&n, &["displays", "sRGB", "1", "looks"]), t(&n, &["looks", "0", "name"])), ("+a, -b", "l"));
        let g = n.get("looks").unwrap().list()[0].get("transform").unwrap();
        let c = g.get("children").unwrap().list();
        assert_eq!((g.tag.as_str(), c[0].tag.as_str(), c[1].tag.as_str(), t(&c[0], &["matrix", "4"]), t(&c[1], &["base"])), ("GroupTransform", "MatrixTransform", "LogTransform", "-5e-3", "2"));
        assert_eq!((t(&n, &["description"]), t(&n, &["folded"]), t(&n, &["long"])), ("two\n  lines\n", "one line", "this goes on here"));
        assert_eq!(n.get("empty").unwrap().kind, Kind::None);
    }
    #[test]
    fn what_is_damaged_is_said_with_its_line() {
        for (s, want) in [
            ("a: 1\na: 2", "line 2"),
            ("a: [1, 2", "line 1"),
            ("a: {b: 1", "line 1"),
            ("a: \"x", "line 1"),
            ("a:\n\t- x", "line 2"),
            ("a: *b", "aliases"),
            ("a: &b c", "anchors"),
            ("a: 1\n   b: 2\n c", "line"),
            ("a: {b: 1} c", "behind"),
            ("a: |x\n  b", "not read"),
        ] {
            let e = parse(s).unwrap_err().to_string();
            assert!(e.contains(want), "{s}: {e}");
        }
        let deep = "[".repeat(5000) + &"]".repeat(5000);
        assert!(parse(&format!("a: {deep}")).unwrap_err().to_string().contains("deep"));
        let deep: String = (0..5000).map(|i| format!("{}- \n", " ".repeat(i))).collect();
        assert!(parse(&deep).is_err());
        let deep: String = (0..5000).map(|_| "- ").collect::<String>() + "x";
        assert!(parse(&deep).is_err());
        assert!(parse("").unwrap().kind == Kind::None && parse("# x\n").unwrap().kind == Kind::None);
    }
    #[test]
    fn nothing_that_is_thrown_at_it_panics() {
        let seed = "ocio_profile_version: 2\nroles: {a: 'b''c', d: \"e\\n\"}\nx:\n  - !<T> {m: [1, 2], s: |}\n  - y: >\n      z\n# é中\n中: é";
        let mut r = 0x9e37_79b9u32;
        let mut next = move || {
            r ^= r << 13;
            r ^= r >> 17;
            r ^= r << 5;
            r
        };
        for _ in 0..20_000 {
            let mut b: Vec<char> = seed.chars().collect();
            for _ in 0..1 + next() % 5 {
                let i = next() as usize % b.len();
                match next() % 3 {
                    0 => b[i] = char::from_u32(next() % 128).unwrap_or('x'),
                    1 => drop(b.remove(i)),
                    _ => b.insert(i, ['[', '{', '"', '\'', ':', '\n', ' ', '-', '!', '|', '中'][next() as usize % 11]),
                }
            }
            let _ = parse(&b.into_iter().collect::<String>());
        }
    }
}
