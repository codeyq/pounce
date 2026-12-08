//! The assistant's words, drawn as text: a small part of Markdown (paragraphs, lists, headings, quotes, code; bold, code and links in a line), read as a stranger's
//! text. Nothing in it is run, loaded or followed: a picture is its description, a tag is its letters, and a link is shown in full before it is opened. Letters
//! that hide or turn the line round are left out.
use pn_base::{Rect, rect};
use pn_ui::color::Color;
use pn_ui::prelude::*;
use pn_ui::text::Font;
use std::ops::Range;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Head,
    /// A line of a list: how deep it stands.
    Item(u8),
    Quote,
    Code,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Style {
    Bold,
    Code,
    /// An address of the web, whole; or a place in the window ("pounce:…").
    Link(String),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub kind: Kind,
    /// Before an item: "•", "2."
    pub mark: String,
    pub text: String,
    /// What of the text is drawn otherwise, in order, none over another (bytes).
    pub spans: Vec<(Range<usize>, Style)>,
}
/// The longest address that is a link.
const ADDRESS: usize = 2_000;
/// Blocks of one answer that are drawn.
const BLOCKS: usize = 4_000;

/// An address that a person may be asked to open.
pub fn address(s: &str) -> Option<String> {
    let low = s.to_ascii_lowercase();
    let rest = low.strip_prefix("https://").or_else(|| low.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next()?;
    let plain = s.len() <= ADDRESS && s.chars().all(|c| !c.is_whitespace() && !c.is_control() && !pn_base::plain::hidden(c));
    // (a name before the host is how one address is made to look like another)
    (plain && !host.is_empty() && !host.contains('@')).then(|| s.to_string())
}
/// A line of a list: its depth, its mark, and where its text begins.
fn item(l: &str) -> Option<(u8, String, usize)> {
    let body = l.trim_start_matches([' ', '\t']);
    let indent = l.len() - body.len();
    let depth = (indent / 2).min(3) as u8;
    if let Some(rest) = body.strip_prefix(['-', '*', '+', '•']).filter(|r| r.starts_with(' ')) {
        return Some((depth, "•".into(), l.len() - rest.trim_start().len()));
    }
    let n = body.bytes().take_while(u8::is_ascii_digit).count();
    let rest = body.get(n..)?.strip_prefix(['.', ')']).filter(|r| (1..=3).contains(&n) && r.starts_with(' '))?;
    Some((depth, format!("{}.", &body[..n]), l.len() - rest.trim_start().len()))
}
/// What a whole text is made of.
pub fn parse(md: &str) -> Vec<Block> {
    let mut out: Vec<Block> = vec![];
    let mut code: Option<Vec<&str>> = None;
    let mut open = false;
    let block = |kind, mark: String, text: &str| {
        let (text, spans) = if kind == Kind::Code { (clean(text), vec![]) } else { inline(text) };
        Block { kind, mark, text, spans }
    };
    // (a paragraph and an item go on with the next line; its text is read when it is whole)
    let mut pend: Option<(Kind, String, String)> = None;
    let flush = |p: &mut Option<(Kind, String, String)>, out: &mut Vec<Block>| {
        if let Some((k, m, t)) = p.take() {
            out.push(block(k, m, t.trim_end()))
        }
    };
    for l in md.lines() {
        if out.len() >= BLOCKS {
            break;
        }
        if l.trim_start().starts_with("```") {
            match code.take() {
                Some(c) => out.push(Block { kind: Kind::Code, mark: String::new(), text: clean(&c.join("\n")), spans: vec![] }),
                None => {
                    flush(&mut pend, &mut out);
                    code = Some(vec![])
                }
            }
            continue;
        }
        if let Some(c) = &mut code {
            c.push(l);
            continue;
        }
        let t = l.trim();
        if t.is_empty() || t.len() >= 3 && t.bytes().all(|c| c == b'-' || c == b'*' || c == b'_') {
            flush(&mut pend, &mut out);
            open = false;
            continue;
        }
        let head = t.bytes().take_while(|c| *c == b'#').count();
        if (1..=6).contains(&head) && t[head..].starts_with(' ') {
            flush(&mut pend, &mut out);
            out.push(block(Kind::Head, String::new(), t[head..].trim().trim_end_matches('#').trim_end()));
            open = false;
        } else if let Some((d, mark, at)) = item(l) {
            flush(&mut pend, &mut out);
            pend = Some((Kind::Item(d), mark, l[at..].into()));
            open = true;
        } else if let Some(q) = t.strip_prefix('>') {
            match &mut pend {
                Some((Kind::Quote, _, x)) => {
                    x.push('\n');
                    x.push_str(q.trim())
                }
                _ => {
                    flush(&mut pend, &mut out);
                    pend = Some((Kind::Quote, String::new(), q.trim().into()))
                }
            }
            open = false;
        } else {
            // the row of a table is a line
            let row = t.starts_with('|') && t.ends_with('|') && t.len() > 1;
            if row && t.bytes().all(|c| matches!(c, b'|' | b'-' | b':' | b' ')) {
                continue;
            }
            let t = if row { t.trim_matches('|').split('|').map(str::trim).collect::<Vec<_>>().join(" · ") } else { t.to_string() };
            match &mut pend {
                Some((Kind::Text, _, x)) => {
                    x.push('\n');
                    x.push_str(&t)
                }
                // (the line of an item that goes on is one line)
                Some((Kind::Item(_), _, x)) if open && l.starts_with([' ', '\t']) => {
                    if x.ends_with(|c: char| c.is_ascii()) {
                        x.push(' ')
                    }
                    x.push_str(&t)
                }
                _ => {
                    flush(&mut pend, &mut out);
                    pend = Some((Kind::Text, String::new(), t))
                }
            }
        }
    }
    flush(&mut pend, &mut out);
    if let Some(c) = code {
        out.push(Block { kind: Kind::Code, mark: String::new(), text: clean(&c.join("\n")), spans: vec![] })
    }
    out
}
/// Without what hides.
fn clean(s: &str) -> String {
    s.chars().map(|c| if c == '\t' { ' ' } else { c }).filter(|c| !pn_base::plain::hidden(*c)).collect()
}
/// As much of what follows as a mark looks at for its end: a text of any length is read in one go.
fn ahead(s: &str) -> &str {
    let mut n = s.len().min(ADDRESS + 500);
    while !s.is_char_boundary(n) {
        n -= 1
    }
    &s[..n]
}
/// The text of a line without its marks, and what they say.
fn inline(s: &str) -> (String, Vec<(Range<usize>, Style)>) {
    let s = clean(s);
    let (mut out, mut spans): (String, Vec<(Range<usize>, Style)>) = (String::with_capacity(s.len()), vec![]);
    let mut i = 0;
    let mut bold: Option<usize> = None;
    // a word set apart by stars has begun
    let mut apart = false;
    while i < s.len() {
        let r = ahead(&s[i..]);
        let c = r.chars().next().unwrap_or(' ');
        // code: its letters as they are
        if c == '`' {
            let n = r.bytes().take_while(|b| *b == b'`').count();
            if let Some(end) = r[n..].find(&r[..n]) {
                let a = out.len();
                out.push_str(r[n..n + end].trim());
                push(&mut spans, &mut bold, a..out.len(), Style::Code);
                i += n + end + n;
                continue;
            }
        }
        if let Some(x) = r.strip_prefix('\\').and_then(|x| x.chars().next()).filter(char::is_ascii_punctuation) {
            out.push(x);
            i += 2;
            continue;
        }
        if r.starts_with("**") || r.starts_with("__") {
            match bold.take() {
                Some(a) => {
                    if a < out.len() {
                        spans.push((a..out.len(), Style::Bold))
                    }
                    i += 2;
                    continue;
                }
                None if r[2..].contains(&r[..2]) && !r[2..].starts_with(' ') => {
                    bold = Some(out.len());
                    i += 2;
                    continue;
                }
                None => {}
            }
        }
        // a picture is what it is said to show
        if let Some(x) = r.strip_prefix("![")
            && let Some((text, _, n)) = bracket(x)
        {
            out.push_str(&text);
            i += 2 + n;
            continue;
        }
        if let Some(x) = r.strip_prefix('[')
            && let Some((text, to, n)) = bracket(x)
        {
            let a = out.len();
            out.push_str(&text);
            // (or a place in the window, which a press lights up)
            if let Some(to) = address(&to).or_else(|| crate::point::lead::place(&to)) {
                push(&mut spans, &mut bold, a..out.len(), Style::Link(to))
            }
            i += 1 + n;
            continue;
        }
        let begins = i == 0 || !s[..i].ends_with(|c: char| c.is_alphanumeric());
        if begins && (r.starts_with("https://") || r.starts_with("http://")) {
            let end = r.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '`' | '，' | '。' | '）' | '」')).unwrap_or(r.len());
            let url = r[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '*', '\'']);
            if let Some(to) = address(url) {
                let a = out.len();
                out.push_str(url);
                push(&mut spans, &mut bold, a..out.len(), Style::Link(to));
                i += url.len();
                continue;
            }
        }
        // a word set apart is not drawn otherwise: its stars go
        if c == '*' && if apart { !s[..i].ends_with(' ') } else { begins && !r.starts_with("* ") && r[1..].contains('*') } {
            apart = !apart;
            i += 1;
            continue;
        }
        out.push(c);
        i += c.len_utf8();
    }
    if let Some(a) = bold.filter(|a| *a < out.len()) {
        spans.push((a..out.len(), Style::Bold))
    }
    spans.sort_by_key(|s| s.0.start);
    (out, spans)
}
/// A span inside of bold text parts it.
fn push(spans: &mut Vec<(Range<usize>, Style)>, bold: &mut Option<usize>, r: Range<usize>, st: Style) {
    if let Some(a) = bold {
        if *a < r.start {
            spans.push((*a..r.start, Style::Bold))
        }
        *a = r.end
    }
    if !r.is_empty() {
        spans.push((r, st))
    }
}
/// `text](to)` after a bracket: both, and how long it is.
fn bracket(x: &str) -> Option<(String, String, usize)> {
    let mid = x.find("](").filter(|m| *m < 400 && !x[..*m].contains('['))?;
    let end = x[mid + 2..].find(')').filter(|e| *e <= ADDRESS)?;
    Some((x[..mid].replace(['*', '`'], ""), x[mid + 2..mid + 2 + end].trim().into(), mid + 2 + end + 1))
}

/// A piece of a line as it is drawn.
#[derive(Clone, Debug)]
struct Piece {
    x: f32,
    w: f32,
    text: String,
    style: Option<Style>,
}
#[derive(Clone, Debug)]
struct Row {
    y: f32,
    pieces: Vec<Piece>,
}
#[derive(Clone, Debug)]
struct Laid {
    kind: Kind,
    mark: String,
    y: f32,
    h: f32,
    rows: Vec<Row>,
}
/// A text laid out for a width. It is made when the text or the width is another one, and only drawn otherwise.
#[derive(Clone, Debug, Default)]
pub struct Page {
    of: (usize, u64, u32),
    laid: Vec<Laid>,
    /// The blocks of all but the last part of the text, which is the only one that grows.
    done: (usize, usize, f32),
    pub height: f32,
}
const BODY: Font = T12;
const LEAD: f32 = 18.0;
const GAP: f32 = 8.0;
fn font(k: Kind, s: Option<&Style>) -> Font {
    match (k, s) {
        (Kind::Code, _) => MONO,
        (_, Some(Style::Code)) => MONO,
        (Kind::Head, _) | (_, Some(Style::Bold)) => BODY.weight(600),
        _ => BODY,
    }
}
impl Page {
    /// Makes it for this text and width. What has not changed is not made again: while an answer is being written, only its last part is.
    pub fn make(&mut self, ui: &mut Ui, text: &str, width: f32) {
        let key = (text.len(), pn_base::hash64(text.as_bytes(), 0), (width * 2.0) as u32);
        if self.of == key {
            return;
        }
        // (what stands before the last empty line is whole; a piece of code has empty lines of its own)
        let whole = text.rfind("\n\n").map_or(0, |i| i + 2);
        let fences = |t: &str| t.matches("```").count() % 2 == 0;
        let whole = if fences(&text[..whole]) { whole } else { 0 };
        let grows = self.of.2 == key.2 && self.done.0 > 0 && whole >= self.done.0 && text.len() >= self.of.0 && text.is_char_boundary(self.done.0);
        let from = if grows { self.done.0 } else { 0 };
        self.laid.truncate(if grows { self.done.1 } else { 0 });
        let mut y = if grows { self.done.2 } else { 0.0 };
        for (part, settles) in [(from..whole.max(from), true), (whole.max(from)..text.len(), false)] {
            for b in parse(&text[part]) {
                // (lines of a list stand closer to each other than to what follows them)
                if self.laid.last().is_some_and(|l| matches!(l.kind, Kind::Item(_))) && !matches!(b.kind, Kind::Item(_)) {
                    y += GAP * 0.5
                }
                let l = lay(ui, &b, width, y);
                y = l.y + l.h + if matches!(b.kind, Kind::Item(_)) { GAP * 0.5 } else { GAP };
                self.laid.push(l)
            }
            if settles {
                self.done = (whole.max(from), self.laid.len(), y)
            }
        }
        self.of = key;
        self.height = self.laid.last().map_or(0.0, |l| l.y + l.h)
    }
    /// Draws it at a place; the address of a link that was pressed.
    pub fn draw(&self, ui: &mut Ui, at: Rect, ink: Color) -> Option<String> {
        let t = ui.theme;
        let mut pressed = None;
        for (n, b) in self.laid.iter().enumerate() {
            let r = rect(at.x, at.y + b.y, at.w, b.h);
            if !ui.draw.visible(r) {
                continue;
            }
            match b.kind {
                Kind::Code => ui.draw.rrect(r, R3, t.bg_well),
                Kind::Quote => ui.draw.rect(rect(r.x, r.y, 2.0, r.h), t.line_strong),
                _ => {}
            }
            if !b.mark.is_empty() {
                let x = r.x + indent(b.kind) - 18.0;
                let w = ui.draw.text.width(&b.mark, BODY);
                let by = ui.draw.baseline(r.y + LEAD * 0.5, BODY);
                ui.draw.text(x + (14.0 - w).max(0.0), by, &b.mark, BODY, t.text_3);
            }
            let ink = if b.kind == Kind::Quote { t.text_2 } else { ink };
            for (k, row) in b.rows.iter().enumerate() {
                let line = rect(at.x, at.y + row.y, at.w, LEAD);
                if !ui.draw.visible(line) {
                    continue;
                }
                for (j, p) in row.pieces.iter().enumerate() {
                    let f = font(b.kind, p.style.as_ref());
                    let by = ui.draw.baseline(line.cy(), f);
                    let x = at.x + p.x;
                    match &p.style {
                        Some(Style::Code) if b.kind != Kind::Code => {
                            ui.draw.rrect(rect(x - 2.0, line.y + 1.0, p.w + 4.0, LEAD - 2.0), R3, t.bg_well);
                            ui.draw.text(x, by, &p.text, f, ink);
                        }
                        Some(Style::Link(to)) => {
                            let hit = rect(x, line.y, p.w, LEAD);
                            let id = ui.make_id(("link", n * 10_000 + k * 100 + j));
                            let o = ui.interact(hit, id, Sense::PART);
                            ui.draw.text(x, by, &p.text, f, if o.hovered { t.text_1 } else { t.info });
                            ui.draw.hline(x, line.b() - 3.0, p.w, t.info.alpha(0.5));
                            ui.node(id, ("link", n * 10_000 + k * 100 + j), hit, Role::Link, &p.text, |x| {
                                x.value(to.clone());
                            });
                            ui.tooltip(&o, if to.starts_with("pounce:") { tr("chat.show").text } else { to }, None, None);
                            if o.clicked {
                                pressed = Some(to.clone())
                            }
                        }
                        _ => _ = ui.draw.text(x, by, &p.text, f, ink),
                    }
                }
            }
        }
        pressed
    }
}
fn indent(k: Kind) -> f32 {
    match k {
        Kind::Item(d) => 18.0 + 14.0 * d as f32,
        Kind::Quote => 10.0,
        Kind::Code => 8.0,
        _ => 0.0,
    }
}
fn lay(ui: &mut Ui, b: &Block, width: f32, y: f32) -> Laid {
    let left = indent(b.kind);
    let pad = if b.kind == Kind::Code { 6.0 } else { 0.0 };
    let base = font(b.kind, None);
    // (letters that are drawn otherwise are a little wider than those that the lines were broken with)
    let wide = (width - left - if b.kind == Kind::Code { 8.0 } else { 0.0 }) * if b.spans.is_empty() { 1.0 } else { 0.95 };
    let para = ui.draw.text.wrap(&b.text, base, wide.max(40.0));
    let mut rows = Vec::with_capacity(para.lines.len());
    for (k, l) in para.lines.iter().enumerate() {
        let line = l.range.start..l.range.start + b.text[l.range.clone()].trim_end().len();
        let mut x = left;
        let mut pieces = vec![];
        let mut add = |ui: &mut Ui, r: Range<usize>, style: Option<&Style>| {
            if !r.is_empty() {
                let text = &b.text[r];
                let w = ui.draw.text.width(text, font(b.kind, style));
                pieces.push(Piece { x, w, text: text.into(), style: style.cloned() });
                x += w
            }
        };
        let mut at = line.start;
        for (r, st) in b.spans.iter().filter(|s| s.0.start < line.end && s.0.end > line.start) {
            let (a, e) = (r.start.max(line.start), r.end.min(line.end));
            add(ui, at..a, None);
            add(ui, a..e, Some(st));
            at = e
        }
        add(ui, at..line.end, None);
        rows.push(Row { y: y + pad + k as f32 * LEAD, pieces })
    }
    Laid { kind: b.kind, mark: b.mark.clone(), y, h: para.lines.len() as f32 * LEAD + 2.0 * pad, rows }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn kinds(md: &str) -> Vec<(Kind, String)> {
        parse(md).into_iter().map(|b| (b.kind, b.text)).collect()
    }
    #[test]
    fn the_small_part_of_markdown() {
        assert_eq!(kinds("One\ntwo\n\nthree"), [(Kind::Text, "One\ntwo".into()), (Kind::Text, "three".into())]);
        assert_eq!(kinds("# Head #\n- a\n  more\n  - b\n2. c\n> q\n> r"), [(Kind::Head, "Head".into()), (Kind::Item(0), "a more".into()), (Kind::Item(1), "b".into()), (Kind::Item(0), "c".into()), (Kind::Quote, "q\nr".into())]);
        assert_eq!(kinds("```js\na  **b**\n\nc\n```\nend"), [(Kind::Code, "a  **b**\n\nc".into()), (Kind::Text, "end".into())]);
        assert_eq!(kinds("```\nnever closed"), [(Kind::Code, "never closed".into())]);
        assert_eq!(kinds("| a | b |\n|---|---|\n| 1 | 2 |"), [(Kind::Text, "a · b\n1 · 2".into())]);
        let b = &parse("Cut **three `x` pauses** and *two* more_or_less")[0];
        assert_eq!(b.text, "Cut three x pauses and two more_or_less");
        let of: Vec<(&str, &Style)> = b.spans.iter().map(|(r, s)| (&b.text[r.clone()], s)).collect();
        assert_eq!(of, [("three ", &Style::Bold), ("x", &Style::Code), (" pauses", &Style::Bold)]);
        assert_eq!(parse("2 * 3 * 4")[0].text, "2 * 3 * 4");
        assert_eq!(parse("**剪掉** 了 3 处停顿")[0].text, "剪掉 了 3 处停顿");
        assert_eq!(parse("1.5 s")[0].kind, Kind::Text);
    }
    #[test]
    fn links_are_addresses_of_the_web_and_nothing_else() {
        let links = |md: &str| parse(md).into_iter().flat_map(|b| b.spans).filter_map(|s| if let Style::Link(l) = s.1 { Some(l) } else { None }).collect::<Vec<_>>();
        assert_eq!(links("see [the manual](https://example.com/a?b=c) or https://example.org/x."), ["https://example.com/a?b=c", "https://example.org/x"]);
        for no in ["[x](javascript:alert(1))", "[x](file:///etc/passwd)", "[x](pounce://run)", "[x](https://good.example@evil.example/)", "[x](http://)", "[x](//evil.example)", "[x](HTTPS ://a)", "[x](https://a\u{202e}b.example)"] {
            let all = links(no);
            assert!(all.iter().all(|l| !l.contains('@') && !l.contains("script") && l != "http://"), "{no}: {all:?}");
            assert!(all.len() <= usize::from(no.contains('\u{202e}')), "{no}: {all:?}");
        }
        // a place in the window is one, and nothing that only looks like it
        assert_eq!(links("drag [Exposure](pounce:node:7/1.exposure) or press [Split](pounce:cut.split)"), ["pounce:node:7/1.exposure", "pounce:cut.split"]);
        for no in ["[x](pounce://run)", "[x](pounce:)", "[x](pounce:/x)", "[x](pounce:a b)", "[x](pounce:a?b=c)", "[x](POUNCE:a)", "[x](pounce:a%20b)"] {
            assert_eq!(links(no), Vec::<String>::new(), "{no}");
        }
        // a picture is not loaded, nor is it a link
        let p = parse("![a cat](https://tracker.example/pixel.png) <img src=https://tracker.example/2.png>");
        assert_eq!(p[0].text, "a cat <img src=https://tracker.example/2.png>");
        assert!(links("![a cat](https://tracker.example/pixel.png)").is_empty());
    }
    /// What a stranger may write: no panic, no letters that hide, spans inside of the text and in order.
    #[test]
    fn hostile_text_stays_text() {
        let bits = ["**", "`", "```", "[", "](", ")", "![", "\\", "*", "_", "#", "- ", "> ", "|", "\n", "\n\n", "https://a.b/", "é", "字", "\u{202e}", "\u{200b}", " ", "x", "1. ", "\t", "🎬"];
        let mut seed = 7u64;
        for _ in 0..4000 {
            let mut s = String::new();
            for _ in 0..24 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                s.push_str(bits[(seed >> 33) as usize % bits.len()])
            }
            for b in parse(&s) {
                assert!(!b.text.chars().any(pn_base::plain::hidden), "{s:?}");
                let mut at = 0;
                for (r, _) in &b.spans {
                    assert!(r.start >= at && r.end <= b.text.len() && b.text.is_char_boundary(r.start) && b.text.is_char_boundary(r.end), "{s:?} {b:?}");
                    at = r.end
                }
            }
        }
        // long and without end
        let t = std::time::Instant::now();
        for s in ["[".repeat(50_000), "**a".repeat(20_000), "`".repeat(50_000), "> ".repeat(20_000), "*x".repeat(30_000), "](".repeat(30_000)] {
            parse(&s);
        }
        assert!(t.elapsed().as_secs() < 20, "{:?}", t.elapsed());
    }
}
