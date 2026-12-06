//! XML as `axml` holds it (W3C XML 1.0): a writer with indentation, and a reader that gives one event after another, so that the hundreds of
//! thousands of blocks of a long programme never stand in memory as a tree. Elements, attributes, text, CDATA and the predefined entities;
//! prefixes are dropped; comments, processing instructions and a document type are passed over.

use pn_base::*;
use std::borrow::Cow;

/// Elements inside of one another, at most: a file can say anything. A model has about ten levels.
const DEEP: usize = 64;

/// Text and attribute values with the five predefined entities; what XML 1.0 2.2 does not allow is left out.
fn escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            // (a line break of an attribute would be read back as a space)
            '\t' | '\n' | '\r' => o.push_str(&format!("&#{};", c as u32)),
            ' '..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'.. => o.push(c),
            _ => {}
        }
    }
    o
}
/// A document written element by element.
pub struct Writer {
    out: String,
    open: Vec<&'static str>,
}
impl Default for Writer {
    fn default() -> Writer {
        Writer { out: "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n".into(), open: vec![] }
    }
}
impl Writer {
    fn start(&mut self, name: &str, attrs: &[(&str, &str)]) {
        for _ in 0..self.open.len() {
            self.out.push_str("  ");
        }
        self.out.push('<');
        self.out.push_str(name);
        for (k, v) in attrs {
            self.out.push_str(&format!(" {k}=\"{}\"", escape(v)));
        }
    }
    pub fn open(&mut self, name: &'static str, attrs: &[(&str, &str)]) {
        self.start(name, attrs);
        self.out.push_str(">\n");
        self.open.push(name);
    }
    pub fn close(&mut self) {
        if let Some(n) = self.open.pop() {
            for _ in 0..self.open.len() {
                self.out.push_str("  ");
            }
            self.out.push_str(&format!("</{n}>\n"));
        }
    }
    /// An element of text alone.
    pub fn leaf(&mut self, name: &str, attrs: &[(&str, &str)], text: &str) {
        self.start(name, attrs);
        if text.is_empty() {
            self.out.push_str("/>\n");
        } else {
            self.out.push_str(&format!(">{}</{name}>\n", escape(text)));
        }
    }
    pub fn finish(mut self) -> String {
        while !self.open.is_empty() {
            self.close();
        }
        self.out
    }
}

/// An element read whole: names without prefixes.
#[derive(Debug, Default)]
pub struct Element<'a> {
    pub name: &'a str,
    pub attrs: Vec<(&'a str, Cow<'a, str>)>,
    pub children: Vec<Element<'a>>,
    text: Cow<'a, str>,
}
impl<'a> Element<'a> {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0 == name).map(|a| a.1.as_ref())
    }
    pub fn text(&self) -> &str {
        self.text.trim()
    }
    pub fn child(&self, name: &str) -> Option<&Element<'a>> {
        self.children.iter().find(|c| c.name == name)
    }
    pub fn all<'b>(&'b self, name: &'b str) -> impl Iterator<Item = &'b Element<'a>> + 'b {
        self.children.iter().filter(move |c| c.name == name)
    }
    pub fn text_of(&self, name: &str) -> Option<&str> {
        self.child(name).map(Element::text)
    }
}
pub enum Event<'a> {
    /// A start tag; its children and its text come as events of their own.
    Open(Element<'a>),
    Text(Cow<'a, str>),
    Close,
}
pub struct Reader<'a> {
    s: &'a str,
    at: usize,
    open: Vec<&'a str>,
    /// The last start tag was an empty element: its end comes next.
    empty: bool,
    root: bool,
}
impl<'a> Reader<'a> {
    pub fn new(s: &'a str) -> Reader<'a> {
        // (some writers fill the chunk up with zeros)
        Reader { s: s.trim_start_matches('\u{feff}').trim_end_matches('\0'), at: 0, open: vec![], empty: false, root: false }
    }
    /// Everything up to `end`, which is passed over too.
    fn until(&mut self, skip: usize, end: &str, what: &str) -> Result<&'a str> {
        let from = self.at + skip;
        let n = self.s.get(from..).and_then(|r| r.find(end)).with_context(|| format!("{what} of the XML has no end"))?;
        self.at = from + n + end.len();
        Ok(&self.s[from..from + n])
    }
    /// The next event; `None` behind the root element.
    pub fn next(&mut self) -> Result<Option<Event<'a>>> {
        if std::mem::take(&mut self.empty) {
            self.open.pop();
            return Ok(Some(Event::Close));
        }
        loop {
            let rest = &self.s[self.at..];
            if rest.is_empty() {
                ensure!(self.open.is_empty(), "the XML ends inside <{}>", self.open.last().copied().unwrap_or_default());
                ensure!(self.root, "the XML has no element");
                return Ok(None);
            }
            if !rest.starts_with('<') {
                let t = &rest[..rest.find('<').unwrap_or(rest.len())];
                self.at += t.len();
                if self.open.is_empty() {
                    ensure!(t.trim().is_empty(), "the XML has text outside of its elements");
                    continue;
                }
                return Ok(Some(Event::Text(unescape(t)?)));
            }
            if rest.starts_with("<!--") {
                self.until(4, "-->", "a comment")?;
            } else if rest.starts_with("<![CDATA[") {
                let t = self.until(9, "]]>", "a CDATA section")?;
                if !self.open.is_empty() {
                    return Ok(Some(Event::Text(Cow::Borrowed(t))));
                }
            } else if rest.starts_with("<?") {
                self.until(2, "?>", "an instruction")?;
            } else if rest.starts_with("<!") {
                // a document type: entities of its own are not known here, and using one is an error below
                let t = self.until(2, ">", "a document type")?;
                if t.contains('[') && !t.contains(']') {
                    self.until(0, "]", "a document type")?;
                    self.until(0, ">", "a document type")?;
                }
            } else if rest.starts_with("</") {
                let name = self.until(2, ">", "an end tag")?.trim_end();
                let open = self.open.pop().with_context(|| format!("</{name}> of the XML closes nothing"))?;
                ensure!(open == name, "<{open}> of the XML is closed by </{name}>");
                return Ok(Some(Event::Close));
            } else {
                return self.tag().map(|e| Some(Event::Open(e)));
            }
        }
    }
    fn tag(&mut self) -> Result<Element<'a>> {
        let rest = &self.s[self.at + 1..];
        // (the end of the tag: the first '>' outside of quotes)
        let mut quote = None;
        let end = rest
            .bytes()
            .position(|c| {
                match quote {
                    None if c == b'>' => return true,
                    None if matches!(c, b'"' | b'\'') => quote = Some(c),
                    Some(q) if q == c => quote = None,
                    _ => {}
                }
                false
            })
            .context("a tag of the XML has no end")?;
        let inner = &rest[..end];
        self.at += end + 2;
        let (inner, empty) = match inner.strip_suffix('/') {
            Some(i) => (i, true),
            None => (inner, false),
        };
        let cut = inner.find(char::is_whitespace).unwrap_or(inner.len());
        let name = &inner[..cut];
        ensure!(!name.is_empty(), "a tag of the XML has no name");
        let mut attrs = vec![];
        let mut rest = inner[cut..].trim_start();
        while !rest.is_empty() {
            let (key, after) = rest.split_once('=').with_context(|| format!("an attribute of <{name}> has no value"))?;
            let after = after.trim_start();
            let q =
                after.chars().next().filter(|c| matches!(c, '"' | '\'')).with_context(|| format!("a value of <{name}> has no quotes"))?;
            let (value, behind) = after[1..].split_once(q).with_context(|| format!("a value of <{name}> has no end"))?;
            attrs.push((local(key.trim()), unescape(value)?));
            rest = behind.trim_start();
        }
        ensure!(self.open.len() < DEEP, "the XML has elements more than {DEEP} deep");
        ensure!(!self.open.is_empty() || !self.root, "the XML has two root elements");
        self.root = true;
        self.open.push(name);
        self.empty = empty;
        Ok(Element { name: local(name), attrs, children: vec![], text: Cow::Borrowed("") })
    }
    /// The whole of an element whose start tag was the last event.
    pub fn whole(&mut self, start: Element<'a>) -> Result<Element<'a>> {
        let mut stack = vec![start];
        while let Some(event) = self.next()? {
            match event {
                Event::Open(e) => stack.push(e),
                Event::Text(t) => {
                    if let Some(top) = stack.last_mut() {
                        if top.text.is_empty() { top.text = t } else { top.text.to_mut().push_str(&t) }
                    }
                }
                Event::Close => {
                    let Some(e) = stack.pop() else { break };
                    match stack.last_mut() {
                        Some(p) => p.children.push(e),
                        None => return Ok(e),
                    }
                }
            }
        }
        bail!("the XML ends inside of an element")
    }
}
fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}
fn unescape(s: &str) -> Result<Cow<'_, str>> {
    if !s.contains('&') {
        return Ok(Cow::Borrowed(s));
    }
    let mut o = String::with_capacity(s.len());
    let mut rest = s;
    while let Some((before, after)) = rest.split_once('&') {
        o.push_str(before);
        let (e, behind) = after.split_once(';').context("an entity of the XML has no ';'")?;
        let number = |t: &str, radix| u32::from_str_radix(t, radix).ok().and_then(char::from_u32);
        o.push(match e {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => match e.strip_prefix('#') {
                Some(n) => n.strip_prefix('x').map_or_else(|| number(n, 10), |x| number(x, 16)),
                None => None,
            }
            .with_context(|| format!("the XML uses &{}; which is not defined", e.chars().take(20).collect::<String>()))?,
        });
        rest = behind;
    }
    o.push_str(rest);
    Ok(Cow::Owned(o))
}
