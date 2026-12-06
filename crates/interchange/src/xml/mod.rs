//! A small XML tree: enough of XML 1.0 for interchange documents, nothing that can be abused. No DTD processing, no custom entities, no external
//! references; depth, element and attribute counts are limited. Prefixes are dropped (`tts:color` reads as `color`).
mod read;
mod write;
pub(crate) use read::{parse, parse_xmp};
pub(crate) use write::write;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Node {
    Element(Element),
    Text(String),
}
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Element {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub nodes: Vec<Node>,
}
impl Element {
    pub fn new(name: &str) -> Self {
        Element { name: name.into(), ..Default::default() }
    }
    /// `<name>text</name>`
    pub fn leaf(name: &str, text: impl ToString) -> Self {
        Element::new(name).text_node(text)
    }

    // ---- building
    pub fn attr(mut self, name: &str, value: impl ToString) -> Self {
        self.set(name, value);
        self
    }
    pub fn attr_if(self, on: bool, name: &str, value: impl ToString) -> Self {
        if on { self.attr(name, value) } else { self }
    }
    pub fn set(&mut self, name: &str, value: impl ToString) {
        self.attrs.push((name.into(), value.to_string()))
    }
    pub fn with(mut self, child: Element) -> Self {
        self.push(child);
        self
    }
    pub fn with_all(mut self, children: impl IntoIterator<Item = Element>) -> Self {
        self.extend(children);
        self
    }
    pub fn text_node(mut self, text: impl ToString) -> Self {
        let t = text.to_string();
        if !t.is_empty() {
            self.nodes.push(Node::Text(t));
        }
        self
    }
    pub fn push(&mut self, child: Element) {
        self.nodes.push(Node::Element(child))
    }
    pub fn extend(&mut self, children: impl IntoIterator<Item = Element>) {
        self.nodes.extend(children.into_iter().map(Node::Element))
    }

    // ---- reading
    pub fn get(&self, attr: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0 == attr).map(|a| a.1.as_str())
    }
    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.nodes.iter().filter_map(|n| match n {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
    }
    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> {
        self.elements().filter(move |e| e.name == name)
    }
    pub fn child(&self, name: &str) -> Option<&Element> {
        self.elements().find(|e| e.name == name)
    }
    /// Descends through one child per name.
    pub fn path(&self, names: &[&str]) -> Option<&Element> {
        names.iter().try_fold(self, |e, n| e.child(n))
    }
    /// Trimmed text of a child element, None when missing or empty.
    pub fn value(&self, name: &str) -> Option<&str> {
        self.child(name).map(Element::text).filter(|t| !t.is_empty())
    }
    /// The first text node, trimmed.
    pub fn text(&self) -> &str {
        self.nodes
            .iter()
            .find_map(|n| match n {
                Node::Text(t) if !t.trim().is_empty() => Some(t.trim()),
                _ => None,
            })
            .unwrap_or("")
    }
    /// All text below, concatenated as written.
    pub fn deep_text(&self) -> String {
        let mut out = String::new();
        self.collect_text(&mut out);
        out
    }
    fn collect_text(&self, out: &mut String) {
        for n in &self.nodes {
            match n {
                Node::Text(t) => out.push_str(t),
                Node::Element(e) => e.collect_text(out),
            }
        }
    }
    pub fn number(&self, name: &str) -> Option<f64> {
        self.value(name).and_then(parse_f64)
    }
    pub fn integer(&self, name: &str) -> Option<i64> {
        self.value(name).and_then(parse_i64)
    }
    pub fn flag(&self, name: &str) -> Option<bool> {
        self.value(name).and_then(parse_bool)
    }
}
pub(crate) fn parse_f64(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}
/// Integers, also when written as "12.0"; far enough from the ends of the range to be added and negated.
pub(crate) fn parse_i64(s: &str) -> Option<i64> {
    let whole = s.trim().parse::<i64>().ok().filter(|v| v.unsigned_abs() < 1 << 60);
    whole.or_else(|| parse_f64(s).filter(|v| v.abs() < 9e15).map(|v| v.round() as i64))
}
pub(crate) fn parse_bool(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => Some(true),
        "false" | "0" | "no" => Some(false),
        _ => None,
    }
}
