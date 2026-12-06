use super::{Element, Node};
use crate::text::{self, Encoding};
use pn_base::*;

const MAX_BYTES: usize = 1 << 30;
const MAX_DEPTH: usize = 256;
const MAX_ELEMENTS: usize = 4_000_000;
const MAX_ATTRS: usize = 256;

/// The same of a packet of XMP: programs write every setting of a photo as an attribute of one element. `prefixed`: names keep their prefixes.
const MAX_ATTRS_XMP: usize = 4096;

pub(crate) fn parse(bytes: &[u8]) -> Result<Element> {
    parsed(bytes, MAX_ATTRS, false)
}
pub(crate) fn parse_xmp(bytes: &[u8], prefixed: bool) -> Result<Element> {
    parsed(bytes, MAX_ATTRS_XMP, prefixed)
}
fn parsed(bytes: &[u8], most: usize, prefixed: bool) -> Result<Element> {
    ensure!(bytes.len() <= MAX_BYTES, "XML document is larger than 1 GiB");
    let stated = declared_encoding(bytes)?;
    let text = text::decode(bytes, stated)?.text;
    Parser { s: &text, at: 0, elements: 0, most, prefixed }.document()
}
/// The encoding named by `<?xml … encoding="…"?>`; UTF-16 documents are found by their byte order mark instead.
fn declared_encoding(bytes: &[u8]) -> Result<Option<Encoding>> {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(256)]).into_owned();
    let Some(decl) = head.trim_start_matches('\u{feff}').strip_prefix("<?xml").and_then(|r| r.split("?>").next()) else { return Ok(None) };
    let Some(value) = decl.split("encoding").nth(1).map(|r| r.trim_start_matches(|c: char| c == '=' || c.is_whitespace())) else {
        return Ok(None);
    };
    let label: String = value.chars().skip(1).take_while(|c| *c != '"' && *c != '\'').collect();
    match Encoding::from_label(&label) {
        Some(Encoding::Utf16Le | Encoding::Utf16Be) => Ok(None),
        Some(e) => Ok(Some(e)),
        None => bail!("XML encoding '{label}' is not supported (UTF-8, UTF-16, GB18030, EUC-KR, Big5, Shift JIS, EUC-JP and ISO-8859-1 are)"),
    }
}

struct Parser<'a> {
    s: &'a str,
    at: usize,
    elements: usize,
    /// Attributes of one element.
    most: usize,
    prefixed: bool,
}
impl<'a> Parser<'a> {
    fn named(&self, name: &'a str) -> &'a str {
        if self.prefixed { name } else { local(name) }
    }
    fn rest(&self) -> &'a str {
        &self.s[self.at..]
    }
    fn line(&self) -> usize {
        self.s[..self.at].bytes().filter(|b| *b == b'\n').count() + 1
    }
    fn fail<T>(&self, what: impl std::fmt::Display) -> Result<T> {
        bail!("XML line {}: {what}", self.line())
    }
    fn skip_space(&mut self) {
        self.at += self.rest().len() - self.rest().trim_start().len()
    }
    /// Everything up to `end`, which is consumed.
    fn until(&mut self, end: &str, what: &str) -> Result<&'a str> {
        match self.rest().find(end) {
            Some(i) => {
                let r = &self.rest()[..i];
                self.at += i + end.len();
                Ok(r)
            }
            None => self.fail(format!("{what} is not closed")),
        }
    }
    fn document(mut self) -> Result<Element> {
        let mut stack: Vec<Element> = vec![];
        loop {
            let text = match self.rest().find('<') {
                Some(i) => &self.rest()[..i],
                None => self.rest(),
            };
            match stack.last_mut() {
                Some(top) if !text.is_empty() => {
                    let t = self.unescape(text)?;
                    push_text(top, t);
                }
                None if !text.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}').is_empty() => {
                    return self.fail("text outside the root element");
                }
                _ => {}
            }
            self.at += text.len();
            let rest = self.rest();
            if rest.is_empty() {
                return match stack.last() {
                    Some(e) => self.fail(format!("the document ends inside <{}>", e.name)),
                    None => self.fail("no root element"),
                };
            }
            if rest.starts_with("<!--") {
                self.at += 4;
                self.until("-->", "a comment")?;
            } else if rest.starts_with("<![CDATA[") {
                self.at += 9;
                let t = self.until("]]>", "a CDATA section")?;
                match stack.last_mut() {
                    Some(top) => push_text(top, t.to_string()),
                    None => return self.fail("CDATA outside the root element"),
                }
            } else if rest.starts_with("<!") {
                self.doctype()?;
            } else if rest.starts_with("<?") {
                self.until("?>", "a processing instruction")?;
            } else if rest.starts_with("</") {
                self.at += 2;
                let name = self.until(">", "an end tag")?.trim();
                let name = self.named(name);
                match stack.pop() {
                    Some(e) if e.name == name => {
                        if let Some(root) = close(&mut stack, e) {
                            return Ok(root);
                        }
                    }
                    Some(e) => return self.fail(format!("</{name}> closes <{}>", e.name)),
                    None => return self.fail(format!("</{name}> without a start tag")),
                }
            } else {
                let (e, empty) = self.start_tag()?;
                if stack.len() >= MAX_DEPTH {
                    return self.fail(format!("elements are nested deeper than {MAX_DEPTH}"));
                }
                if empty {
                    if let Some(root) = close(&mut stack, e) {
                        return Ok(root);
                    }
                } else {
                    stack.push(e);
                }
            }
        }
    }
    /// Skips `<!DOCTYPE …>` including an internal subset. Nothing in it is ever interpreted.
    fn doctype(&mut self) -> Result<()> {
        let (mut quote, mut subset) = (None, false);
        for (i, c) in self.rest().char_indices() {
            match (quote, c) {
                (Some(q), c) if c == q => quote = None,
                (Some(_), _) => {}
                (None, '"' | '\'') => quote = Some(c),
                (None, '[') => subset = true,
                (None, ']') => subset = false,
                (None, '>') if !subset => {
                    self.at += i + 1;
                    return Ok(());
                }
                _ => {}
            }
        }
        self.fail("the document type declaration is not closed")
    }
    fn start_tag(&mut self) -> Result<(Element, bool)> {
        self.elements += 1;
        if self.elements > MAX_ELEMENTS {
            return self.fail(format!("more than {MAX_ELEMENTS} elements"));
        }
        self.at += 1;
        let name = self.name()?;
        let mut e = Element::new(name);
        loop {
            self.skip_space();
            let rest = self.rest();
            if rest.starts_with("/>") {
                self.at += 2;
                return Ok((e, true));
            }
            if rest.starts_with('>') {
                self.at += 1;
                return Ok((e, false));
            }
            if e.attrs.len() >= self.most {
                return self.fail(format!("<{}> has more than {} attributes", e.name, self.most));
            }
            let key = self.name()?;
            self.skip_space();
            if !self.rest().starts_with('=') {
                return self.fail(format!("attribute '{key}' has no value"));
            }
            self.at += 1;
            self.skip_space();
            let quote = match self.rest().chars().next() {
                Some(q @ ('"' | '\'')) => q,
                _ => return self.fail(format!("attribute '{key}' is not quoted")),
            };
            self.at += 1;
            let raw = self.until(if quote == '"' { "\"" } else { "'" }, "an attribute value")?;
            let value = self.unescape(raw)?;
            e.attrs.push((key.to_string(), value));
        }
    }
    /// A name, without its namespace prefix unless those are kept.
    fn name(&mut self) -> Result<&'a str> {
        let rest = self.rest();
        let n = rest.find(|c: char| c.is_whitespace() || "/>=<\"'&".contains(c)).unwrap_or(rest.len());
        if n == 0 {
            return self.fail("a name is expected");
        }
        self.at += n;
        Ok(self.named(&rest[..n]))
    }
    fn unescape(&self, raw: &str) -> Result<String> {
        let raw = if raw.contains('\r') { std::borrow::Cow::Owned(raw.replace("\r\n", "\n").replace('\r', "\n")) } else { raw.into() };
        if !raw.contains('&') {
            return Ok(raw.into_owned());
        }
        let mut out = String::with_capacity(raw.len());
        let mut parts = raw.split('&');
        out.push_str(parts.next().unwrap_or(""));
        for part in parts {
            // a bare ampersand is tolerated, an entity that is not predefined is not: expanding those is how XML bombs work
            let Some((entity, tail)) = part.split_once(';').filter(|(e, _)| is_reference(e)) else {
                out.push('&');
                out.push_str(part);
                continue;
            };
            let c = match entity {
                "lt" => '<',
                "gt" => '>',
                "amp" => '&',
                "quot" => '"',
                "apos" => '\'',
                _ => match entity
                    .strip_prefix('#')
                    .map(|n| n.strip_prefix(['x', 'X']).map(|h| u32::from_str_radix(h, 16)).unwrap_or_else(|| n.parse()))
                {
                    Some(Ok(code)) => match char::from_u32(code).filter(|_| code != 0) {
                        Some(c) => c,
                        None => return self.fail(format!("&{entity}; is not a character")),
                    },
                    Some(Err(_)) => return self.fail(format!("&{entity}; is not a character")),
                    None => return self.fail(format!("entity &{entity}; is not predefined in XML; custom entities are not supported")),
                },
            };
            out.push(c);
            out.push_str(tail);
        }
        Ok(out)
    }
}
fn is_reference(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_alphanumeric() || "#._-:".contains(c))
}
fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}
fn push_text(e: &mut Element, t: String) {
    match e.nodes.last_mut() {
        Some(Node::Text(prev)) => prev.push_str(&t),
        _ => e.nodes.push(Node::Text(t)),
    }
}
/// Adds a finished element to its parent; returns it when it is the root.
fn close(stack: &mut [Element], e: Element) -> Option<Element> {
    match stack.last_mut() {
        Some(parent) => {
            parent.push(e);
            None
        }
        None => Some(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_what_documents_contain() {
        let doc = br#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE x [ <!ENTITY a "b>"> <!ELEMENT x (#PCDATA)> ]>
<!-- c -->
<x:root xmlns:x='urn:x' x:lang="zh" e="">
  <a b='1 &lt; 2 &#38; &#x4E2D;'>t&amp;u<b/><![CDATA[<raw&>]]></a> A&B R& D
</x:root>"#;
        let r = parse(doc).unwrap();
        assert_eq!((r.name.as_str(), r.get("lang"), r.get("e")), ("root", Some("zh"), Some("")));
        let a = r.child("a").unwrap();
        assert_eq!((a.get("b"), a.text(), a.deep_text().as_str()), (Some("1 < 2 & 中"), "t&u", "t&u<raw&>"));
        assert!(parse(&doc[..doc.len() - 3]).is_err());
        assert!(r.deep_text().contains("A&B R& D"), "{:?}", r.deep_text());
    }
    #[test]
    fn hostile() {
        let bomb = r#"<!DOCTYPE l [<!ENTITY lol "lol"><!ENTITY lol1 "&lol;&lol;&lol;">]><l>&lol1;</l>"#;
        assert!(parse(bomb.as_bytes()).unwrap_err().to_string().contains("custom entities"));
        let deep = "<a>".repeat(100_000);
        assert!(parse(deep.as_bytes()).unwrap_err().to_string().contains("deeper than"));
        for bad in [
            "",
            "x",
            "<",
            "<a",
            "<a>",
            "<a></b>",
            "</a>",
            "<a b>",
            "<a b=c>",
            "<a b='",
            "<a>&#0;</a>",
            "<a>&#xD800;</a>",
            "<a>&#99999999999;</a>",
            "<!DOCTYPE",
            "<!-- ",
            "<a><![CDATA[",
            "<?xml",
            "<a/>x<",
            "< a/>",
        ] {
            let r = parse(bad.as_bytes());
            assert!(r.is_err() || bad == "<a/>x<", "{bad}");
        }
        let many: String = (0..300).map(|i| format!(" a{i}='1'")).collect();
        assert!(parse(format!("<a{many}/>").as_bytes()).unwrap_err().to_string().contains("attributes"));
        assert!(parse(br#"<?xml version="1.0" encoding="EBCDIC"?><a/>"#).unwrap_err().to_string().contains("EBCDIC"));
    }
    #[test]
    fn encodings() {
        let s = r#"<?xml version="1.0" encoding="UTF-16"?><a>字</a>"#;
        let mut b = vec![0xFF, 0xFE];
        b.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(parse(&b).unwrap().text(), "字");
        assert_eq!(parse(b"<?xml version='1.0' encoding='ISO-8859-1'?><a>\xe9</a>").unwrap().text(), "é");
        assert_eq!(parse(b"<?xml version='1.0' encoding='gb2312'?><a>\xd6\xd0</a>").unwrap().text(), "中");
    }
}
