//! b-mend64, sub-interop: lines from top to bottom go out and come in again; where lines begin; white space as the document says.
use pn_base::*;
use pn_interchange::{ExportOptions, Format, ImportOptions, export, import, subtitle};
use pn_model::params::ParamSet;
use pn_model::*;

fn doc(root: &str, head: &str, body: &str) -> String {
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><tt xmlns=\"http://www.w3.org/ns/ttml\" xmlns:tts=\"http://www.w3.org/ns/ttml#styling\" xml:lang=\"ja\" {root}><head>{head}</head>{body}</tt>")
}
fn read(t: &str) -> (Vec<subtitle::Cue>, Vec<String>) {
    let (l, n) = subtitle::parse(t.as_bytes(), Format::Imsc, &ImportOptions::default()).unwrap();
    (l.cues, n.iter().map(|n| n.to_string()).collect())
}
fn f(s: &ParamSet, id: &str) -> f32 {
    s.find(id).map_or(f32::NAN, |x| x.v[0])
}
fn place(s: &ParamSet) -> (f32, f32, f32, f32, f32) {
    let p = s.find("position").map_or([f32::NAN; 4], |x| x.v);
    // (captions stand in the middle of their place and on it, where nothing else is said)
    let or = |id: &str, usual: f32| s.find(id).map_or(usual, |x| x.v[0]);
    (or("direction", 0.0), or("align", 1.0), or("valign", 2.0), p[0], p[1])
}
fn near(a: (f32, f32, f32, f32, f32), b: (f32, f32, f32, f32, f32)) -> bool {
    [(a.0, b.0), (a.1, b.1), (a.2, b.2), (a.3, b.3), (a.4, b.4)].iter().all(|(x, y)| (x - y).abs() < 1e-3 || x.is_nan() && y.is_nan())
}
/// A region whose lines run down: the first line at its right (before), in the middle, at its left (after); each begins at its top (start), in the middle, at its bottom.
#[test]
fn upright_lines_stand_where_they_are_said_to() {
    for (display, across, x) in [("before", 2.0, 0.9), ("center", 1.0, 0.8), ("after", 0.0, 0.7)] {
        for (text, along, y) in [("", 0.0, 0.1), ("start", 0.0, 0.1), ("center", 1.0, 0.4), ("end", 2.0, 0.7)] {
            let align = if text.is_empty() { String::new() } else { format!(" tts:textAlign=\"{text}\"") };
            let head = format!("<layout><region xml:id=\"v\" tts:origin=\"70% 10%\" tts:extent=\"20% 60%\" tts:displayAlign=\"{display}\" tts:writingMode=\"tbrl\"{align}/></layout>");
            let (v, n) = read(&doc("", &head, "<body><div><p region=\"v\" begin=\"0s\" end=\"1s\">縦書き</p></div></body>"));
            assert!(near(place(&v[0].style), (1.0, across, along, x, y)) && n.is_empty(), "{display} {text}: {:?} {n:?}", place(&v[0].style));
        }
    }
    // from left to right: said. Others in the same document lie as they are
    let head = "<layout><region xml:id=\"v\" tts:origin=\"10% 10%\" tts:extent=\"10% 80%\" tts:writingMode=\"tblr\"/><region xml:id=\"b\" tts:origin=\"10% 80%\" tts:extent=\"80% 10%\" tts:displayAlign=\"after\" tts:textAlign=\"center\" tts:writingMode=\"lrtb\"/></layout>";
    let (v, n) = read(&doc("", head, "<body><div><p region=\"v\" begin=\"0s\" end=\"1s\">a</p><p region=\"b\" begin=\"1s\" end=\"2s\">b</p></div></body>"));
    assert!(n.iter().any(|n| n.contains("from left to right")) && f(&v[0].style, "direction") == 1.0 && f(&v[1].style, "direction").is_nan(), "{n:?} {:?}", v.iter().map(|c| place(&c.style)).collect::<Vec<_>>());
}
#[test]
fn upright_captions_go_out_and_come_in_again() {
    let (schema, rate) = (schemas::title(), FrameRate::new(25, 1));
    let mut list = subtitle::CueList { rate, ..Default::default() };
    for (i, (x, y, across, along)) in [(0.9, 0.1, 2.0, 0.0), (0.1, 0.5, 0.0, 1.0), (0.5, 0.9, 1.0, 2.0), (0.8, 0.25, 2.0, 1.0)].into_iter().enumerate() {
        let mut c = subtitle::Cue { start: Time::from_secs(i as f64), end: Time::from_secs(i as f64 + 0.8), text: format!("縦{i}\n二行"), ..Default::default() };
        for (id, v) in [("position", [x, y, 0.0, 0.0]), ("align", [across, 0.0, 0.0, 0.0]), ("valign", [along, 0.0, 0.0, 0.0]), ("direction", [1.0, 0.0, 0.0, 0.0])] {
            c.style.set(schema, id, v, None).unwrap()
        }
        list.cues.push(c)
    }
    // and one that lies
    list.cues.push(subtitle::Cue { start: Time::from_secs(5.0), end: Time::from_secs(6.0), text: "横".into(), ..Default::default() });
    for fmt in [Format::Ttml, Format::Imsc, Format::EbuTt, Format::EbuTtD] {
        let mut p = Project::default();
        let q = p.add_sequence(Sequence { name: "S".into(), rate, width: 1920, height: 1080, ..Default::default() });
        subtitle::to_track(&mut p, q, &list, "", Time::ZERO, None).unwrap();
        let (files, notes) = export(&p, q, fmt, &ExportOptions::default()).unwrap();
        assert!(!notes.iter().any(|n| n.to_string().contains("direction")), "{fmt:?}: {notes:?}");
        let mut p2 = Project::default();
        let r = import(&mut p2, &files[0].1, fmt.id(), &ImportOptions { rate: Some(rate), ..Default::default() }).unwrap();
        let t = p2.seq(r.sequences[0]).unwrap().track(r.tracks[0]).unwrap().clone();
        for (c, w) in t.clips.iter().zip(&list.cues) {
            let mut l = t.style.clone();
            l.merge(&c.gen_params);
            if f(&w.style, "direction") == 1.0 {
                assert!(near(place(&l), place(&w.style)) && c.gen_params.text("text") == w.text, "{fmt:?} {}: {:?}\n{}", w.text, place(&l), String::from_utf8_lossy(&files[0].1))
            } else {
                assert!(f(&l, "direction").is_nan(), "{fmt:?}")
            }
        }
        let (again, _) = export(&p2, r.sequences[0], fmt, &ExportOptions::default()).unwrap();
        assert_eq!(String::from_utf8_lossy(&again[0].1).split("<body").nth(1), String::from_utf8_lossy(&files[0].1).split("<body").nth(1), "{fmt:?}");
    }
    // iTunes has top and bottom only: said
    let mut p = Project::default();
    let q = p.add_sequence(Sequence { name: "S".into(), rate, width: 1920, height: 1080, ..Default::default() });
    subtitle::to_track(&mut p, q, &list, "", Time::ZERO, None).unwrap();
    let (_, notes) = export(&p, q, Format::Itt, &ExportOptions::default()).unwrap();
    assert!(notes.iter().any(|n| n.to_string().contains("direction")), "{notes:?}");
}
/// Where lines begin: what is said, else the start of the region, which is its right where lines run to the left; without a place, where captions are.
#[test]
fn lines_begin_where_they_are_said_to() {
    let region = |more: &str| format!("<layout><region xml:id=\"r\" tts:origin=\"10% 20%\" tts:extent=\"40% 20%\" {more}/></layout>");
    for (more, p, align, x) in [("", "", 0.0, 0.1), ("", "tts:textAlign=\"end\"", 2.0, 0.5), ("tts:textAlign=\"center\"", "", 1.0, 0.3), ("tts:writingMode=\"rltb\"", "", 2.0, 0.5), ("tts:writingMode=\"rl\"", "tts:textAlign=\"end\"", 0.0, 0.1), ("tts:writingMode=\"rltb\"", "tts:textAlign=\"left\"", 0.0, 0.1)] {
        let (v, _) = read(&doc("", &region(more), &format!("<body><div><p region=\"r\" {p} begin=\"0s\" end=\"1s\">a</p></div></body>")));
        let g = place(&v[0].style);
        assert!(g.1 == align && (g.3 - x).abs() < 1e-3, "{more} {p}: {g:?}");
    }
    let (v, _) = read(&doc("", "", "<body><div><p begin=\"0s\" end=\"1s\">a</p></div></body>"));
    assert!(place(&v[0].style).1 == 1.0 && place(&v[0].style).3.is_nan(), "{:?}", place(&v[0].style));
}
/// What is said of white space around something holds in it, until it says otherwise.
#[test]
fn white_space_is_as_it_is_said() {
    let one = |root: &str, div: &str, p: &str, span: &str| read(&doc(root, "", &format!("<body><div {div}><p {p} begin=\"0s\" end=\"1s\"><span {span}>a  b</span></p></div></body>"))).0[0].text.clone();
    let (keep, not) = ("xml:space=\"preserve\"", "xml:space=\"default\"");
    assert_eq!([one("", "", "", ""), one(keep, "", "", ""), one("", keep, "", ""), one(keep, not, "", ""), one(keep, "", not, ""), one(keep, "", not, keep), one("", "", "", keep)], ["a b", "a  b", "a  b", "a b", "a b", "a  b", "a  b"].map(String::from));
}
