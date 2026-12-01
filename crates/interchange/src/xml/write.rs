use super::{Element, Node};

const INDENT: &str = "    ";

/// A complete document. Characters that XML 1.0 cannot hold become U+FFFD; their number is returned so that it can be reported.
pub(crate) fn write(root: &Element, doctype: Option<&str>) -> (Vec<u8>, usize) {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    if let Some(d) = doctype {
        out.push_str(&format!("<!DOCTYPE {d}>\n"));
    }
    let mut bad = 0;
    element(root, 0, &mut out, &mut bad);
    out.push('\n');
    (out.into_bytes(), bad)
}
fn element(e: &Element, depth: usize, out: &mut String, bad: &mut usize) {
    // mixed content keeps its white space, so it stays on one line
    if e.nodes.iter().any(|n| matches!(n, Node::Text(_))) || e.nodes.is_empty() {
        return inline(e, out, bad);
    }
    start(e, out, bad);
    out.push('>');
    for child in e.elements() {
        out.push('\n');
        out.push_str(&INDENT.repeat(depth + 1));
        element(child, depth + 1, out, bad);
    }
    out.push('\n');
    out.push_str(&INDENT.repeat(depth));
    out.push_str(&format!("</{}>", e.name));
}
fn inline(e: &Element, out: &mut String, bad: &mut usize) {
    start(e, out, bad);
    if e.nodes.is_empty() {
        return out.push_str("/>");
    }
    out.push('>');
    for n in &e.nodes {
        match n {
            Node::Text(t) => escape(t, false, out, bad),
            Node::Element(c) => inline(c, out, bad),
        }
    }
    out.push_str(&format!("</{}>", e.name));
}
fn start(e: &Element, out: &mut String, bad: &mut usize) {
    out.push('<');
    out.push_str(&e.name);
    for (k, v) in &e.attrs {
        out.push_str(&format!(" {k}=\""));
        escape(v, true, out, bad);
        out.push('"');
    }
}
fn escape(s: &str, attr: bool, out: &mut String, bad: &mut usize) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attr => out.push_str("&quot;"),
            '\n' | '\t' if attr => out.push_str(&format!("&#{};", c as u32)),
            '\r' => out.push_str("&#13;"),
            '\u{0}'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => {
                *bad += 1;
                out.push('\u{fffd}');
            }
            c => out.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::parse;
    use super::*;
    #[test]
    fn round_trip() {
        let e = Element::new("a")
            .attr("k", "\"<&>'\n\t é")
            .with(Element::leaf("b", "x < y & \"z\"\r\n 中"))
            .with(Element::new("c"))
            .with(Element::new("m").text_node("one ").with(Element::leaf("i", "two")).text_node(" three\n"))
            .with(Element::new("d").with(Element::new("e").attr("n", 1)));
        let (bytes, bad) = write(&e, Some("a"));
        let back = parse(&bytes).unwrap();
        assert_eq!(bad, 0);
        assert_eq!(back.get("k"), e.get("k"));
        assert_eq!(back.child("b").unwrap().deep_text(), "x < y & \"z\"\r\n 中");
        assert_eq!(back.child("m"), e.child("m"));
        assert_eq!(back.path(&["d", "e"]).unwrap().get("n"), Some("1"));
        assert_eq!(write(&Element::leaf("a", "x\u{1}\u{ffff}"), None).1, 2);
        let (bytes, _) = write(&Element::new("a").attr_if(false, "x", 1).attr_if(true, "y", 2), None);
        assert!(String::from_utf8(bytes).unwrap().ends_with(
            "<a y=\"2\"/>
"
        ));
    }
}
