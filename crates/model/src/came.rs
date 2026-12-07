//! What a timeline has from other programs and keeps as it is: the project of which it is the export (xchg-proprietary), and a document of Dolby Vision metadata
//! that is passed through byte for byte (cm-dv-master).
use pn_base::*;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// The project of another program that a timeline was exported from. Names only: where it lies is this Mac's own business.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Came {
    /// The name of its file: "Cut.prproj".
    pub project: String,
    pub program: String,
    /// The document that was read: "Cut.xml".
    pub file: String,
}
/// A document that goes out as it came in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Carried {
    pub name: String,
    pub text: String,
}
pub type CameRef = Option<Arc<Came>>;
pub type CarriedRef = Option<Arc<Carried>>;

/// Largest document that a project carries: it is in every copy of the project that is saved.
pub const MOST: usize = 16 << 20;
/// What a document of Dolby Vision metadata says of itself, as far as it is read here: nothing of it is changed.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Metadata {
    pub version: String,
    pub shots: usize,
    /// Frames from the first of its shots to the end of the last.
    pub frames: u64,
    pub rate: Option<(u32, u32)>,
}
impl Carried {
    /// The bytes of a file. Refused: what is no such document.
    pub fn new(name: &str, bytes: &[u8]) -> Result<Carried> {
        ensure!(bytes.len() <= MOST, "{name} has {} bytes: a project carries up to {MOST}", bytes.len());
        let text = std::str::from_utf8(bytes).ok().with_context(|| format!("{name} is no metadata of Dolby Vision: no XML in UTF-8"))?;
        let c = Carried { name: name.into(), text: text.into() };
        ensure!(root(text) == Some("DolbyLabsMDF"), "{name} is no metadata of Dolby Vision: its XML does not begin with DolbyLabsMDF");
        Ok(c)
    }
    pub fn metadata(&self) -> Metadata {
        let mut m = Metadata::default();
        let (mut end, mut first) = (0u64, u64::MAX);
        // tags alone, one after another: nothing of it grows with how deep it is
        let (mut record, mut within, mut at) = (false, false, 0u64);
        for (name, attrs, text) in tags(&self.text) {
            match name {
                "DolbyLabsMDF" => m.version = attr(attrs, "version").unwrap_or("").chars().take(40).collect(),
                "EditRate" | "Rate" if m.rate.is_none() => m.rate = rate(attrs, text),
                "n" if m.rate.is_none() => m.rate = text.trim().parse().ok().map(|n| (n, 0)),
                "d" if m.rate.is_some_and(|r| r.1 == 0) => m.rate = m.rate.and_then(|r| Some((r.0, text.trim().parse().ok()?))),
                "Shot" => (record, m.shots, at) = (true, m.shots + 1, 0),
                "/Shot" => record = false,
                "Record" => within = record,
                "/Record" => within = false,
                "In" if within => {
                    at = text.trim().parse().unwrap_or(0);
                    first = first.min(at)
                }
                "Duration" if within => end = end.max(at.saturating_add(text.trim().parse().unwrap_or(0))),
                _ => {}
            }
        }
        m.rate = m.rate.filter(|r| r.0 > 0 && r.1 > 0);
        m.frames = if first == u64::MAX { 0 } else { end.saturating_sub(first) };
        m
    }
}
fn rate(attrs: &str, text: &str) -> Option<(u32, u32)> {
    if let (Some(n), Some(d)) = (attr(attrs, "n"), attr(attrs, "d")) {
        return Some((n.parse().ok()?, d.parse().ok()?));
    }
    let mut p = text.split_whitespace();
    let n = p.next()?.parse().ok()?;
    Some((n, p.next().map_or(Some(1), |d| d.parse().ok())?))
}
fn attr<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    attrs.match_indices(name).find_map(|(i, _)| {
        let before = attrs[..i].chars().next_back().is_none_or(char::is_whitespace);
        let v = attrs[i + name.len()..].trim_start().strip_prefix('=')?.trim_start();
        let q = v.chars().next().filter(|c| before && matches!(c, '"' | '\''))?;
        v[1..].split_once(q).map(|x| x.0)
    })
}
/// The tags of an XML document in their order: name (an end begins with a slash), attributes, and the text behind it. Comments and declarations are left out.
fn tags(xml: &str) -> impl Iterator<Item = (&str, &str, &str)> {
    let mut rest = xml;
    std::iter::from_fn(move || loop {
        let i = rest.find('<')?;
        rest = &rest[i + 1..];
        if let Some(c) = rest.strip_prefix("!--") {
            rest = c.split_once("-->")?.1;
            continue;
        }
        if let Some(c) = rest.strip_prefix("![CDATA[") {
            rest = c.split_once("]]>")?.1;
            continue;
        }
        let (tag, after) = rest.split_once('>')?;
        rest = after;
        if tag.starts_with(['?', '!']) {
            continue;
        }
        let end = tag.find(|c: char| c.is_whitespace()).unwrap_or(tag.len());
        let name = tag[..end].trim_end_matches('/');
        // (a name may have a space of its own in front)
        let short = match name.strip_prefix('/') {
            Some(_) => name,
            None => name.rsplit(':').next().unwrap_or(name),
        };
        return Some((short, &tag[end..], after.split('<').next().unwrap_or("")));
    })
}
fn root(xml: &str) -> Option<&str> {
    tags(xml).next().map(|t| t.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    const XML: &str = "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<!-- <x> <Shot> -->\r\n<DolbyLabsMDF version=\"4.0.2\" xmlns=\"x\"><Outputs><Output><Video><Track><EditRate>24000 1001</EditRate>\
        <Shot><Record><In>0</In><Duration>48</Duration></Record><PluginNode><In>7</In></PluginNode></Shot><Shot><Record><In>48</In><Duration>24</Duration></Record></Shot></Track></Video></Output></Outputs></DolbyLabsMDF>\r\n";
    #[test]
    fn what_it_says_and_what_it_is() {
        let c = Carried::new("a.xml", XML.as_bytes()).unwrap();
        assert_eq!(c.text.as_bytes(), XML.as_bytes());
        assert_eq!(c.metadata(), Metadata { version: "4.0.2".into(), shots: 2, frames: 72, rate: Some((24000, 1001)) });
        for bad in [&b"<fcpxml version='1.10'/>"[..], b"", b"\xff\xfe<\0D\0", b"{\"a\":1}", b"<!-- <DolbyLabsMDF> -->"] {
            assert!(Carried::new("a.xml", bad).is_err(), "{bad:?}");
        }
        assert!(format!("{:#}", Carried::new("a.xml", &vec![b' '; MOST + 1]).unwrap_err()).contains("bytes"));
    }
    /// Damaged anywhere: never a panic.
    #[test]
    fn damaged() {
        let b = XML.as_bytes();
        for i in 0..b.len() {
            for x in [0u8, b'<', b'>', b'"', b'9', 0xe4] {
                let mut d = b.to_vec();
                d[i] = x;
                if let Ok(c) = Carried::new("x", &d) {
                    let _ = c.metadata();
                    assert_eq!(c.text.as_bytes(), d);
                }
            }
            if let Ok(c) = Carried::new("x", &b[..i]) {
                let _ = c.metadata();
            }
        }
        let many = format!("<DolbyLabsMDF>{}", "<a ".repeat(100_000));
        let _ = Carried::new("x", many.as_bytes()).map(|c| c.metadata());
        let far = "<DolbyLabsMDF><Shot><Record><In>18446744073709551615</In><Duration>18446744073709551615</Duration>";
        assert_eq!(Carried::new("x", far.as_bytes()).unwrap().metadata().shots, 1);
    }
}
