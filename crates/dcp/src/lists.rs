//! The lists of a package as their schemas have them: the volume index and the asset map (ST 429-9:2014, Annex A), the packing list (ST 429-8:2007, Annex A; of IMF
//! ST 2067-2:2016, Annex J), and those of Interop, which have the same elements. What a schema refuses, players and checkers refuse. Findings are sentences.
use crate::xml::{self, Element};
use std::path::Path;

/// The namespace of an element by its prefix (Namespaces in XML 1.0).
fn namespace(e: &Element) -> &str {
    let key = e.qname.split_once(':').map_or("xmlns".to_string(), |(p, _)| format!("xmlns:{p}"));
    e.attrs.iter().find(|a| a.0 == key).map_or("", |a| a.1.as_str())
}
/// Is `s` the namespace of an asset map ("AM") or of a packing list ("PKL")?
fn known(s: &str, kind: &str) -> bool {
    let of: &[&str] = if kind == "AM" { &["http://www.smpte-ra.org/schemas/429-9/"] } else { &["http://www.smpte-ra.org/schemas/429-8/", "http://www.smpte-ra.org/schemas/2067-2/", "http://www.smpte-ra.org/ns/2067-2/"] };
    let year = |r: &str| r.split_once('/').is_some_and(|(y, k)| y.len() == 4 && y.bytes().all(|b| b.is_ascii_digit()) && k == kind);
    s.strip_prefix(&format!("http://www.digicine.com/PROTO-ASDCP-{kind}-")).is_some_and(|r| r.ends_with('#')) || of.iter().any(|o| s.strip_prefix(o).is_some_and(year))
}
/// xs:positiveInteger, or xs:nonNegativeInteger from 0 on.
fn number(s: &str, least: u64) -> bool {
    let d = s.strip_prefix('+').unwrap_or(s);
    d.bytes().all(|b| b.is_ascii_digit()) && d.parse::<u64>().is_ok_and(|n| n >= least)
}
/// xs:dateTime (XML Schema Part 2, 3.2.7).
fn moment(s: &str) -> bool {
    let shape = |s: &str, p: &str| s.len() == p.len() && s.bytes().zip(p.bytes()).all(|(a, b)| if b == b'0' { a.is_ascii_digit() } else { a == b });
    let Some((day, rest)) = s.split_once('T') else { return false };
    let (time, zone) = match rest.find(['Z', '+', '-']) {
        Some(i) => rest.split_at(i),
        None => (rest, "Z"),
    };
    let (time, part) = time.split_once('.').unwrap_or((time, "0"));
    shape(day, "0000-00-00") && shape(time, "00:00:00") && !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) && (zone == "Z" || shape(&zone[1..], "00:00"))
}
/// What has to be there (but where it `may` miss), and what it has to be.
fn says(e: &Element, name: &str, is: &dyn Fn(&str) -> bool, what: &str, of: &str, may: bool, v: &mut Vec<String>) {
    let t = e.text_of(name);
    if !is(&t) && !(may && e.child(name).is_none()) {
        v.push(if e.child(name).is_none() { format!("{of} has no {name}") } else { format!("{of}: {name} is '{t}', not {what}") })
    }
}
/// The asset map, which was read, and the volume index beside it. (A list without any namespace says of no schema that it is one of it: its elements are read as they
/// are, and none is asked for.)
pub fn map(dir: &Path, am: &Element, v: &mut Vec<String>) {
    let of = "the asset map";
    let bare = namespace(am).is_empty();
    if am.name != "AssetMap" || !bare && !known(namespace(am), "AM") {
        v.push(format!("{of} is none: its root is {} of the namespace '{}' (ST 429-9)", am.name, namespace(am)))
    }
    says(am, "VolumeCount", &|t| number(t, 1), "a number from 1 on", of, bare, v);
    says(am, "IssueDate", &moment, "a date and time", of, bare, v);
    for a in am.child("AssetList").map(|l| l.all("Asset").collect::<Vec<_>>()).unwrap_or_default() {
        let chunks: Vec<&Element> = a.child("ChunkList").map(|l| l.all("Chunk").collect()).unwrap_or_default();
        for c in chunks {
            let of = format!("the asset map, {}", c.text_of("Path"));
            for (name, least) in [("VolumeIndex", 1), ("Offset", 0), ("Length", 1)].into_iter().filter(|x| c.child(x.0).is_some()) {
                says(c, name, &|t| number(t, least), &format!("a number from {least} on"), &of, false, v)
            }
            let whole = crate::check::inside(dir, &c.text_of("Path")).ok().and_then(|p| p.metadata().ok()).map(|m| m.len());
            if let (Some(n), Ok(said), 0) = (whole, c.text_of("Length").parse::<u64>(), c.text_of("Offset").parse::<u64>().unwrap_or(0)) {
                if n != said && a.child("ChunkList").is_some_and(|l| l.children.len() == 1) {
                    v.push(format!("{of}: Length is {said}, the file has {n} bytes"))
                }
            }
        }
    }
    let Some(name) = ["VOLINDEX.xml", "VOLINDEX"].into_iter().find(|n| dir.join(n).exists()) else { return };
    let of = "the volume index";
    match crate::check::document(dir, name).and_then(|t| xml::parse(&t)) {
        Err(e) => v.push(format!("{of}: {e}")),
        Ok(e) => {
            if e.name != "VolumeIndex" || !known(namespace(&e), "AM") {
                v.push(format!("{of} is none: its root is {} of the namespace '{}' (ST 429-9)", e.name, namespace(&e)))
            }
            says(&e, "Index", &|t| number(t, 1), "a number from 1 on", of, false, v)
        }
    }
}
/// A packing list.
pub fn packing(pkl: &Element, v: &mut Vec<String>) {
    let of = "the packing list";
    let bare = namespace(pkl).is_empty();
    if !bare && !known(namespace(pkl), "PKL") {
        v.push(format!("{of} is none: its namespace is '{}' (ST 429-8, ST 2067-2)", namespace(pkl)))
    }
    says(pkl, "IssueDate", &moment, "a date and time", of, bare, v);
}
/// An output profile list (ST 2067-100:2014: Table 2, 5.2.9, 5.2.10, Table 5, 7, 8, Annex B) of the composition `cpl`, where that is at hand.
pub fn profile(of: &str, opl: &Element, cpl: Option<&Element>, v: &mut Vec<String>) {
    if namespace(opl) != "http://www.smpte-ra.org/schemas/2067-100/2014" {
        v.push(format!("{of} is none: its namespace is '{}' (ST 2067-100)", namespace(opl)))
    }
    for name in ["Id", "CompositionPlaylistId"] {
        says(opl, name, &|t| crate::Id::parse(t).is_some(), "a UUID", of, false, v)
    }
    says(opl, "IssueDate", &moment, "a date and time", of, false, v);
    let list = |name: &str, item: &'static str| opl.child(name).map(|l| l.all(item).collect::<Vec<_>>());
    let (aliases, macros) = (list("AliasList", "Alias"), list("MacroList", "Macro"));
    for (name, there) in [("AliasList", aliases.is_some()), ("MacroList", macros.as_ref().is_some_and(|m| !m.is_empty()))] {
        if !there {
            v.push(format!("{of} has no {name}"))
        }
    }
    let (aliases, macros) = (aliases.unwrap_or_default(), macros.unwrap_or_default());
    let names: Vec<String> = macros.iter().map(|m| m.text_of("Name")).collect();
    for (i, n) in names.iter().enumerate() {
        if !n.starts_with(|c: char| c.is_ascii_alphabetic()) || !n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            v.push(format!("{of}: '{n}' is no name of a macro"))
        }
        if names[..i].contains(n) {
            v.push(format!("{of} has two macros that are called '{n}'"))
        }
    }
    if macros.len() > 1 && macros.iter().any(|m| m.child("Preset").is_some()) {
        v.push(format!("{of} has a preset beside other macros"))
    }
    let words: Vec<&str> = aliases.iter().map(|a| a.text.trim()).collect();
    for (i, w) in words.iter().enumerate().filter(|(i, w)| words[..*i].contains(w)) {
        v.push(format!("{of}: the alias '{w}' is there twice, also as number {}", i + 1))
    }
    let mut all = vec![];
    if let Some(c) = cpl {
        c.walk(&mut all)
    }
    let tracks: Vec<crate::Id> = all.iter().filter_map(|e| crate::Id::parse(&e.child("TrackId")?.text)).collect();
    // what a handle means has to be there; what a macro takes was made by one before it (parts of a virtual track, as its channels, are of other standards)
    let mut handle = |h: &str, before: usize| {
        let there = match h.split_once('/') {
            Some(("macros", r)) => names[..before].iter().any(|n| r.split('/').next() == Some(n)),
            Some(("alias", r)) => words.contains(&r),
            Some(("cpl", r)) if cpl.is_some() => r.strip_prefix("virtual-tracks/").is_none_or(|t| crate::Id::parse(t.split('/').next().unwrap_or(t)).is_some_and(|t| tracks.contains(&t))),
            _ => true,
        };
        if !there {
            v.push(format!("{of}: '{h}' is the handle of nothing that is there"))
        }
    };
    aliases.iter().for_each(|a| handle(a.attr("handle").unwrap_or("alias/"), names.len()));
    for (i, m) in macros.iter().enumerate() {
        let mut parts = vec![];
        m.walk(&mut parts);
        parts.iter().filter(|e| e.name == "Handle").for_each(|e| handle(e.text.trim(), i))
    }
}
/// The type that a packing list has for a file (ST 429-8 6.7; Interop writes more behind it). Playlists and output profile lists are text/xml: by that they are found (ST 2067-2,
/// ST 2067-100 4.4; Photon refuses a package in which nothing is).
pub fn kind(path: &str, a: &Element, playlist: bool, v: &mut Vec<String>) {
    let want: &[&str] = match path.rsplit_once('.').map(|x| x.1) {
        Some("mxf") => &["application/mxf", "application/x-smpte-mxf"],
        Some("xml") if playlist => &["text/xml"],
        Some("xml") => &["text/xml", "application/xml"],
        _ => return,
    };
    let t = a.text_of("Type");
    if !want.contains(&t.split(';').next().unwrap_or("").trim()) {
        v.push(format!("{path}: the packing list says it is '{t}', not {}", want[0]))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_dates_and_names() {
        for s in ["2026-12-04T06:00:00+00:00", "2026-12-04T06:00:00", "2026-12-04T06:00:00.25Z", "2026-12-04T06:00:00-08:00"] {
            assert!(moment(s), "{s}");
        }
        for s in ["", "none 2026-12-04T06:00:00", "2026-12-04", "2026-12-04T06:00", "2026-12-04T06:00:00+1", "2026-12-04T06:00:00+é0:00"] {
            assert!(!moment(s), "{s}");
        }
        assert!(number("1", 1) && number("0", 0) && !number("0", 1) && !number("-1", 0) && !number("", 0) && !number("one", 0));
        for (s, k) in [("http://www.smpte-ra.org/schemas/429-9/2007/AM", "AM"), ("http://www.digicine.com/PROTO-ASDCP-AM-20040311#", "AM"), ("http://www.smpte-ra.org/schemas/2067-2/2016/PKL", "PKL"), ("http://www.smpte-ra.org/schemas/429-8/2007/PKL", "PKL")] {
            assert!(known(s, k), "{s}");
        }
        assert!(!known("http://www.smpte-ra.org/schemas/429-9/2007/PKL", "PKL") && !known("http://www.smpte-ra.org/schemas/429-9/2007/none", "AM") && !known("", "AM"));
        let e = xml::parse("<p:VolumeIndex xmlns:p=\"a\" xmlns=\"b\"/>").unwrap();
        assert_eq!(namespace(&e), "a");
    }
}
