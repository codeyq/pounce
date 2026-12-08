//! The rules of the profiles of TTML, each from its document, against what is written: EBU-TT-D (EBU Tech 3380 v1.0.1), EBU-TT Part 1 (EBU Tech 3350 v1.2)
//! and the text profile of IMSC 1.1 (W3C Recommendation of 2018-11-08).
use super::ttml::Kind;
use super::{Cue, CueList, ttml};
use crate::notes::Notes;
use crate::xml::{self, Element, Node};
use pn_base::*;
use pn_model::{rich::TextRun, *};
use std::collections::BTreeSet;

fn number(s: &str, unit: &str) -> Option<f64> {
    let n = s.strip_suffix(unit)?;
    // "5." is none (Tech 3380 4.7)
    (!n.is_empty() && !n.starts_with(['-', '+', '.']) && !n.ends_with('.')).then(|| n.parse().ok()).flatten()
}
fn time(s: &str) -> bool {
    let p: Vec<&str> = s.split(':').collect();
    let digits = |x: &str, n: usize| x.len() >= n && x.bytes().all(|b| b.is_ascii_digit());
    let (whole, part) = p.get(2).map_or(("", None), |s| s.split_once('.').map_or((*s, None), |x| (x.0, Some(x.1))));
    p.len() == 3 && digits(p[0], 2) && digits(p[1], 2) && p[1].len() == 2 && digits(whole, 2) && whole.len() == 2 && part.is_none_or(|f| digits(f, 1))
}
fn colour(s: &str) -> bool {
    s.strip_prefix('#').is_some_and(|h| matches!(h.len(), 6 | 8) && h.bytes().all(|b| b.is_ascii_hexdigit()))
}
/// The attributes that an element may have, and whether the value may stand there. None: an element that is not allowed.
fn allowed(kind: Kind, e: &str, a: &str, v: &str) -> bool {
    let one = |of: &[&str]| of.contains(&v);
    // (the parser gives the names of name spaces without their "xmlns:")
    if matches!(a, "xmlns" | "ttp" | "tts" | "ttm" | "ebuttm") {
        return e == "tt" && (v.starts_with("http://www.w3.org/ns/ttml") || v == "urn:ebu:tt:metadata");
    }
    let styles = |a: &str| match a {
        "fontFamily" => !v.is_empty() && !v.starts_with(' '),
        // (IMSC: any length that is positive; what is written is in percent everywhere)
        "fontSize" => number(v, "%").is_some(),
        "lineHeight" => v == "normal" || number(v, "%").is_some(),
        "textAlign" => one(&["left", "center", "right", "start", "end"]),
        "color" | "backgroundColor" => colour(v),
        "fontStyle" => one(&["normal", "italic"]),
        "fontWeight" => one(&["normal", "bold"]),
        "textDecoration" => one(&["none", "underline"]) || kind == Kind::Imsc && v.split(' ').all(|x| ["underline", "lineThrough"].contains(&x)),
        _ => false,
    };
    match (e, a) {
        ("tt", "timeBase") => v == "media",
        ("tt", "cellResolution") => v.split(' ').all(|n| n.parse::<u32>().is_ok_and(|n| n > 0)) && v.split(' ').count() == 2,
        ("tt", "lang") => true,
        ("tt", "contentProfiles") => kind == Kind::Imsc && v == "http://www.w3.org/ns/ttml/profile/imsc1.1/text",
        ("style" | "region" | "p", "id") => !v.is_empty() && !v.starts_with(|c: char| c.is_ascii_digit()),
        ("style", a) => styles(a),
        ("region", "origin" | "extent") => v.split(' ').count() == 2 && v.split(' ').all(|x| number(x, "%").is_some()),
        ("region", "displayAlign") => one(&["before", "center", "after"]),
        ("region", "overflow") => one(&["visible", "hidden"]),
        ("region", "writingMode") => one(&["lrtb", "rltb", "tbrl", "tblr", "lr", "rl", "tb"]),
        ("body" | "div" | "p" | "span", "style") => true,
        ("body", "region") => kind == Kind::Imsc,
        ("p", "region") => true,
        ("p", "begin" | "end") => time(v),
        ("p", "space") => one(&["default", "preserve"]),
        ("span", "ruby") => kind == Kind::Imsc && one(&["container", "base", "text"]),
        _ => false,
    }
}
fn check(kind: Kind, root: &Element) -> Vec<String> {
    let mut bad = vec![];
    let mut ids = BTreeSet::new();
    let (mut styles, mut regions) = (BTreeSet::new(), BTreeSet::new());
    fn walk<'a>(e: &'a Element, f: &mut dyn FnMut(&'a Element)) {
        f(e);
        e.elements().for_each(|c| walk(c, f));
    }
    walk(root, &mut |e| {
        if let Some(id) = e.get("id") {
            if !ids.insert(id) {
                bad.push(format!("{id} twice"));
            }
            match e.name.as_str() {
                "style" => drop(styles.insert(id).then_some(())),
                "region" => drop(regions.insert(id).then_some(())),
                _ => {}
            }
        }
    });
    // what has to be there, and once
    for (path, least) in [(&["head"][..], 1), (&["head", "styling"], 1), (&["head", "layout"], 1), (&["head", "styling", "style"], 1), (&["head", "layout", "region"], 1), (&["body", "div"], 1)] {
        let mut at = vec![root];
        for n in path {
            at = at.into_iter().flat_map(|e| e.all(n)).collect();
        }
        let once = !["style", "region", "div"].contains(path.last().unwrap());
        if at.len() < least || once && at.len() > 1 {
            bad.push(format!("{} of {path:?}", at.len()));
        }
    }
    let need = |e: &Element, a: &str, bad: &mut Vec<String>| {
        if e.get(a).is_none() {
            bad.push(format!("<{}> without {a}", e.name));
        }
    };
    ["timeBase", "lang"].iter().for_each(|a| need(root, a, &mut bad));
    let metadata = root.path(&["head", "metadata"]);
    let mut inside = vec![];
    walk(root, &mut |e| inside.push(e));
    let in_metadata: Vec<*const Element> = metadata.map_or(vec![], |m| {
        let mut v = vec![];
        walk(m, &mut |e| v.push(e as *const Element));
        v
    });
    for e in inside.iter().filter(|e| !in_metadata.contains(&(**e as *const Element))) {
        if !["tt", "head", "metadata", "styling", "style", "layout", "region", "body", "div", "p", "span", "br"].contains(&e.name.as_str()) {
            bad.push(format!("<{}>", e.name));
        }
        for (a, v) in &e.attrs {
            let local = a.rsplit(':').next().unwrap_or(a);
            if !allowed(kind, &e.name, local, v) {
                bad.push(format!("<{} {a}=\"{v}\">", e.name));
            }
            for id in v.split(' ') {
                if local == "style" && !styles.contains(id) || local == "region" && !regions.contains(id) {
                    bad.push(format!("{a}=\"{v}\" leads nowhere"));
                }
            }
        }
        match e.name.as_str() {
            "style" => need(e, "id", &mut bad),
            "region" => {
                ["id", "origin", "extent"].iter().for_each(|a| need(e, a, &mut bad));
                let pair = |a: &str| -> Vec<f64> { e.get(a).unwrap_or("").split(' ').filter_map(|x| number(x, "%")).collect() };
                let (o, x) = (pair("origin"), pair("extent"));
                // it stays inside of the picture
                if o.len() != 2 || x.len() != 2 || o[0] + x[0] > 100.0 + 1e-9 || o[1] + x[1] > 100.0 + 1e-9 {
                    bad.push(format!("a region of {o:?} {x:?}"));
                }
            }
            "p" => {
                if kind != Kind::Imsc {
                    need(e, "id", &mut bad);
                }
                ["begin", "end"].iter().for_each(|a| need(e, a, &mut bad));
            }
            // text is in paragraphs and spans alone
            "span" | "br" => {}
            _ if e.nodes.iter().any(|n| matches!(n, Node::Text(t) if !t.trim().is_empty())) => bad.push(format!("text in <{}>", e.name)),
            _ => {}
        }
    }
    let says = |v: &str| metadata.is_some_and(|m| m.all("conformsToStandard").any(|c| c.text() == v));
    match kind {
        Kind::EbuTt if !says("urn:ebu:tt:exchange:2017-05") => bad.push("it does not say what it is (Tech 3350 2.5)".into()),
        Kind::EbuTtD if !says("urn:ebu:tt:distribution:2018-04") => bad.push("it does not say what it is (Tech 3380 2.4)".into()),
        Kind::Imsc if root.get("contentProfiles").is_none() => bad.push("no profile (IMSC 1.1 7.9)".into()),
        _ => {}
    }
    bad
}
/// Places, looks of all of it, of captions and of parts, a background, two languages: every document conforms, and is read again as it was.
fn list() -> CueList {
    let cue = |a: i64, t: &str, f: &dyn Fn(&mut ParamSet)| {
        let mut c = Cue { start: Time::from_scale(a * 1001, 24000), end: Time::from_scale((a + 30) * 1001, 24000), text: t.into(), ..Default::default() };
        f(&mut c.style);
        c
    };
    let (set, put) = (super::set_f, super::set);
    let mut v = vec![
        cue(10, "Where captions are", &|_| {}),
        cue(50, "<top> & left\nsecond  line", &|p| {
            set(p, "valign", 0.0);
            set(p, "align", 0.0);
            put(p, "position", [0.1234, 0.07, 0.0, 0.0]);
        }),
        cue(90, "right", &|p| {
            set(p, "align", 2.0);
            put(p, "position", [0.9, 0.6, 0.0, 0.0]);
        }),
        cue(130, "in the middle", &|p| {
            set(p, "valign", 1.0);
            put(p, "position", [0.4, 0.333, 0.0, 0.0]);
        }),
        cue(170, "large, slanted, on black", &|p| {
            set(p, "size", 69.0);
            set(p, "italic", 1.0);
            set(p, "box", 1.0);
            put(p, "box_color", [0.0, 0.0, 0.0, 1.0]);
            p.set_text("font", "Georgia");
        }),
        cue(210, "富士山 is red and loud", &|_| {}),
    ];
    let run = |from, to| TextRun { from, to, ..Default::default() };
    v[5].runs = vec![
        TextRun { color: Some([1.0, 0.0, 0.0, 1.0]), underline: Some(true), ..run(7, 10) },
        TextRun { weight: Some(700.0), size: Some(1.5), italic: Some(true), ..run(15, 19) },
    ];
    CueList { cues: v, language: "en".into(), title: "A film".into(), rate: FrameRate::new(24000, 1001), ..Default::default() }
}
#[test]
fn documents_conform() {
    for kind in [Kind::EbuTtD, Kind::EbuTt, Kind::Imsc] {
        for (n, l) in [list(), CueList { style: list().cues[4].style.clone(), language: String::new(), title: String::new(), ..list() }].into_iter().enumerate() {
            let mut notes = Notes::default();
            let b = ttml::write(&l, kind, &mut notes);
            let w = notes.into_vec();
            assert!(w.is_empty(), "{w:?}");
            let text = String::from_utf8(b.clone()).unwrap();
            let bad = check(kind, &xml::parse(&b).unwrap());
            assert!(bad.is_empty(), "{n}: {bad:#?}\n{text}");
            let (mut got, mut notes) = (CueList::default(), Notes::default());
            ttml::read(&b, None, &mut got, &mut notes).unwrap();
            assert!(notes.into_vec().is_empty());
            for (g, w) in got.cues.iter().zip(&l.cues) {
                assert_eq!((g.text.as_str(), g.runs.len()), (w.text.as_str(), w.runs.len()), "{text}");
                // (a time is never after its frame: IMSC 1.1 7.6)
                assert!(g.start <= w.start && w.start - g.start <= Time::from_scale(1, 1000), "{} {}", g.start.clock(), w.start.clock());
                for (a, b) in g.runs.iter().zip(&w.runs) {
                    let k = |r: &TextRun| (r.from, r.to, r.color, r.underline, r.italic.filter(|_| n == 0), r.weight, r.size.map(|s| (s * 100.0).round()));
                    assert_eq!(k(a), k(b));
                }
                if n == 0 {
                    for id in ["align", "valign", "position", "size", "italic", "box", "color"] {
                        let (a, b) = (super::value(&g.style, id), super::value(&w.style, id));
                        assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 2e-3 * b.abs().max(1.0)), "{kind:?} '{}' {id}: {a:?} {b:?}\n{text}", w.text);
                    }
                    assert_eq!(g.style.text("font"), w.style.text("font"));
                }
            }
        }
    }
}
/// Readings of words: IMSC 1.1 has them (ruby), the other two have not, and say so.
#[test]
fn readings() {
    let mut l = list();
    l.cues[5].runs = vec![TextRun { from: 0, to: 3, ruby: "ふじさん".into(), ..Default::default() }];
    let mut notes = Notes::default();
    let b = ttml::write(&l, Kind::Imsc, &mut notes);
    assert!(notes.into_vec().is_empty() && check(Kind::Imsc, &xml::parse(&b).unwrap()).is_empty());
    let mut got = CueList::default();
    ttml::read(&b, None, &mut got, &mut Notes::default()).unwrap();
    assert_eq!((got.cues[5].text.as_str(), &got.cues[5].runs), ("富士山 is red and loud", &l.cues[5].runs));
    let mut notes = Notes::default();
    ttml::write(&l, Kind::EbuTtD, &mut notes);
    assert!(notes.into_vec()[0].what.contains("parts of a caption"));
}
