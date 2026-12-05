//! XML as the documents of a package need it (W3C XML 1.0, UTF-8: ST 429-2 6.3): a writer with indentation, and a reader of elements,
//! attributes and text (no DTD, no processing instructions beyond the declaration) for what is read back.

/// Elements inside of one another, and elements and attributes of a document, at most: a document of somebody else's can say anything, and every reader of it
/// walks down what is inside. Playlists and packing lists have some ten levels.
const DEEP: usize = 100;
const MANY: usize = 1 << 20;

/// What a document may hold (XML 1.0 2.2, Char).
fn allowed(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | ' '..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..)
}
/// Text and attribute values with the five predefined entities; characters that XML does not allow are left out.
pub fn escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&apos;"),
            c if allowed(c) => o.push(c),
            _ => {}
        }
    }
    o
}
/// A document written element by element.
pub struct Writer {
    out: String,
    open: Vec<String>,
}
impl Default for Writer {
    fn default() -> Writer {
        Writer { out: "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n".into(), open: vec![] }
    }
}
impl Writer {
    fn indent(&mut self) {
        for _ in 0..self.open.len() {
            self.out.push_str("  ");
        }
    }
    fn attrs(&mut self, attrs: &[(&str, &str)]) {
        for (k, v) in attrs {
            self.out.push_str(&format!(" {k}=\"{}\"", escape(v)));
        }
    }
    pub fn open(&mut self, name: &str, attrs: &[(&str, &str)]) -> &mut Self {
        self.indent();
        self.out.push('<');
        self.out.push_str(name);
        self.attrs(attrs);
        self.out.push_str(">\n");
        self.open.push(name.to_string());
        self
    }
    pub fn close(&mut self) -> &mut Self {
        if let Some(n) = self.open.pop() {
            self.indent();
            self.out.push_str(&format!("</{n}>\n"));
        }
        self
    }
    /// An element of text alone.
    pub fn leaf(&mut self, name: &str, text: &str) -> &mut Self {
        self.leaf_with(name, &[], text)
    }
    pub fn leaf_with(&mut self, name: &str, attrs: &[(&str, &str)], text: &str) -> &mut Self {
        self.indent();
        self.out.push('<');
        self.out.push_str(name);
        self.attrs(attrs);
        if text.is_empty() {
            self.out.push_str("/>\n");
        } else {
            self.out.push_str(&format!(">{}</{name}>\n", escape(text)));
        }
        self
    }
    /// An element whose content is written already, on one line: every space counts.
    pub fn line(&mut self, name: &str, attrs: &[(&str, &str)], inner: &str) -> &mut Self {
        self.indent();
        self.out.push_str(&format!("<{name}"));
        self.attrs(attrs);
        self.out.push_str(&format!(">{inner}</{name}>\n"));
        self
    }
    pub fn finish(mut self) -> String {
        while !self.open.is_empty() {
            self.close();
        }
        self.out
    }
}

/// An element read back: its name without the prefix, attributes, children and text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Element {
    pub name: String,
    /// The name as it is written, with its prefix.
    pub qname: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Element>,
    pub text: String,
}
impl Element {
    pub fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|c| c.name == name)
    }
    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }
    /// The text of a child, trimmed; "" where there is none.
    pub fn text_of(&self, name: &str) -> String {
        self.child(name).map(|c| c.text.trim().to_string()).unwrap_or_default()
    }
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0 == name || a.0.rsplit(':').next() == Some(name)).map(|a| a.1.as_str())
    }
    /// Every element below, depth first.
    pub fn walk<'a>(&'a self, out: &mut Vec<&'a Element>) {
        for c in &self.children {
            out.push(c);
            c.walk(out);
        }
    }
}
fn unescape(s: &str) -> Result<String, String> {
    let mut o = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        o.push_str(&rest[..i]);
        let end = rest[i..].find(';').ok_or("an entity without ';'")? + i;
        let e = &rest[i + 1..end];
        match e {
            "amp" => o.push('&'),
            "lt" => o.push('<'),
            "gt" => o.push('>'),
            "quot" => o.push('"'),
            "apos" => o.push('\''),
            _ if e.starts_with("#x") => {
                o.push(u32::from_str_radix(&e[2..], 16).ok().and_then(char::from_u32).ok_or("a bad character reference")?)
            }
            _ if e.starts_with('#') => o.push(e[1..].parse::<u32>().ok().and_then(char::from_u32).ok_or("a bad character reference")?),
            _ => return Err(format!("the entity &{e}; is not one of XML's")),
        }
        rest = &rest[end + 1..];
    }
    o.push_str(rest);
    Ok(o)
}
/// Reads a document; what is not well-formed, or larger or deeper than a document is, is an error with words.
pub fn parse(doc: &str) -> Result<Element, String> {
    let b = doc.as_bytes();
    let (mut i, mut many) = (0, 0);
    let mut stack: Vec<Element> = vec![];
    let mut root: Option<Element> = None;
    while i < b.len() {
        if b[i] == b'<' {
            if doc[i..].starts_with("<?") {
                i += doc[i..].find("?>").ok_or("a declaration without its end")? + 2;
            } else if doc[i..].starts_with("<!--") {
                i += doc[i..].find("-->").ok_or("a comment without its end")? + 3;
            } else if doc[i..].starts_with("<![CDATA[") {
                let end = doc[i..].find("]]>").ok_or("CDATA without its end")?;
                if let Some(top) = stack.last_mut() {
                    top.text.push_str(&doc[i + 9..i + end]);
                }
                i += end + 3;
            } else if doc[i..].starts_with("<!") {
                i += doc[i..].find('>').ok_or("a declaration without its end")? + 1;
            } else if doc[i..].starts_with("</") {
                let end = doc[i..].find('>').ok_or("an end tag without '>'")? + i;
                let name = doc[i + 2..end].trim();
                let e = stack.pop().ok_or_else(|| format!("</{name}> closes nothing"))?;
                if e.qname != name {
                    return Err(format!("<{}> is closed by </{name}>", e.qname));
                }
                match stack.last_mut() {
                    Some(p) => p.children.push(e),
                    None => {
                        if root.is_some() {
                            return Err("two root elements".into());
                        }
                        root = Some(e)
                    }
                }
                i = end + 1;
            } else {
                // a start tag: name, attributes, maybe empty
                let mut j = i + 1;
                let mut quote = None;
                while j < b.len() {
                    match (quote, b[j]) {
                        (None, b'"' | b'\'') => quote = Some(b[j]),
                        (Some(q), c) if c == q => quote = None,
                        (None, b'>') => break,
                        _ => {}
                    }
                    j += 1;
                }
                if j >= b.len() {
                    return Err("a start tag without '>'".into());
                }
                let empty = b[j - 1] == b'/';
                let inner = &doc[i + 1..if empty { j - 1 } else { j }];
                let name_end = inner.find(|c: char| c.is_whitespace()).unwrap_or(inner.len());
                let qname = inner[..name_end].to_string();
                if qname.is_empty() {
                    return Err("a tag without a name".into());
                }
                let mut attrs = vec![];
                let mut rest = inner[name_end..].trim_start();
                while !rest.is_empty() {
                    let eq = rest.find('=').ok_or_else(|| format!("an attribute of <{qname}> without '='"))?;
                    let key = rest[..eq].trim().to_string();
                    let after = rest[eq + 1..].trim_start();
                    let q = after
                        .chars()
                        .next()
                        .filter(|c| *c == '"' || *c == '\'')
                        .ok_or_else(|| format!("the attribute {key} of <{qname}> without quotes"))?;
                    let close = after[1..].find(q).ok_or_else(|| format!("the attribute {key} of <{qname}> is not closed"))?;
                    attrs.push((key, unescape(&after[1..1 + close])?));
                    rest = after[close + 2..].trim_start();
                }
                many += 1 + attrs.len();
                if many > MANY {
                    return Err(format!("more than {MANY} elements"));
                }
                let name = qname.rsplit(':').next().unwrap_or(&qname).to_string();
                let e = Element { name, qname, attrs, children: vec![], text: String::new() };
                if empty {
                    match stack.last_mut() {
                        Some(p) => p.children.push(e),
                        None if root.is_some() => return Err("two root elements".into()),
                        None => root = Some(e),
                    }
                } else {
                    if stack.len() == DEEP {
                        return Err(format!("elements inside of one another, more than {DEEP} deep"));
                    }
                    stack.push(e);
                }
                i = j + 1;
            }
        } else {
            let end = doc[i..].find('<').map_or(b.len(), |k| k + i);
            let t = unescape(&doc[i..end])?;
            match stack.last_mut() {
                Some(top) => top.text.push_str(&t),
                None if t.trim().is_empty() => {}
                None => return Err("text outside of the root element".into()),
            }
            i = end;
        }
    }
    if let Some(e) = stack.last() {
        return Err(format!("<{}> is not closed", e.qname));
    }
    root.ok_or_else(|| "no root element".into())
}
