//! b-parts7, sub-interop ("import with regions and styles"): when a region is there, positions, initial values, what is not shown, and what is left out is said.
use pn_interchange::{Format, ImportOptions, subtitle};

fn read(head: &str, body: &str) -> (Vec<(f64, f64, String, pn_model::params::ParamSet)>, Vec<String>) {
    let t = format!(
        "<?xml version=\"1.0\"?><tt xmlns=\"http://www.w3.org/ns/ttml\" xmlns:tts=\"http://www.w3.org/ns/ttml#styling\" xmlns:smpte=\"http://www.smpte-ra.org/schemas/2052-1/2010/smpte-tt\" xml:lang=\"en\"><head>{head}</head><body>{body}</body></tt>"
    );
    let (list, notes) = subtitle::parse(t.as_bytes(), Format::Ttml, &ImportOptions::default()).unwrap_or_else(|e| panic!("{e:#}"));
    (list.cues.iter().map(|c| (c.start.secs(), c.end.secs(), c.text.clone(), c.style.clone())).collect(), notes.iter().map(|n| format!("{n:?}")).collect())
}
fn place(s: &pn_model::params::ParamSet) -> Option<(f32, f32, f32)> {
    let v = s.find("position")?.v;
    Some((v[0], v[1], s.find("valign").map_or(-1.0, |x| x.v[0])))
}
fn times(v: &[(f64, f64, String, pn_model::params::ParamSet)]) -> Vec<(f64, f64, &str)> {
    v.iter().map(|c| (c.0, c.1, c.2.as_str())).collect()
}
/// TTML 1, 9.3.2: a region that comes and goes shows what is in it then.
#[test]
fn a_region_is_there_when_it_says() {
    let head = r#"<layout><region xml:id="late" begin="2s" tts:origin="10% 10%" tts:extent="80% 20%"/><region xml:id="short" begin="1s" dur="2s" tts:origin="10% 70%" tts:extent="80% 20%"/><region xml:id="to" end="4s" tts:origin="0% 0%" tts:extent="100% 20%"/></layout>"#;
    let body = r#"<div><p region="late" begin="1s" end="5s">a</p><p region="short" begin="0s" end="10s">b</p><p region="to" begin="3s" end="6s">c</p><p region="to" begin="5s" end="6s">never</p><p begin="7s" end="8s">d</p></div>"#;
    let (v, notes) = read(head, body);
    let mut t = times(&v);
    t.sort_by(|x, y| x.partial_cmp(y).unwrap());
    assert_eq!(t, [(1.0, 3.0, "b"), (2.0, 5.0, "a"), (3.0, 4.0, "c"), (7.0, 8.0, "d")]);
    assert!(notes.iter().any(|n| n.contains("captions whose region is not there")), "{notes:?}");
}
/// A part of a caption with times of its own, in a region that comes later.
#[test]
fn parts_of_a_caption_in_a_region_that_comes_later() {
    let head = r#"<layout><region xml:id="r" begin="2s" end="6s" tts:origin="10% 10%" tts:extent="80% 20%"/></layout>"#;
    let (v, _) = read(head, r#"<div><p region="r" begin="1s" end="8s"><span>one </span><span begin="3s">two</span></p></div>"#);
    assert_eq!(times(&v), [(2.0, 4.0, "one"), (4.0, 6.0, "one two")]);
}
/// TTML 2, 10.2.33: a position, in words, in shares of the room that the region leaves, and in lengths.
#[test]
fn a_position_is_a_place() {
    for (position, extent, want) in [
        ("center top", "50% 20%", (0.5, 0.0, 0.0)),
        ("top left", "40% 20%", (0.2, 0.0, 0.0)),
        ("right 50%", "40% 20%", (0.8, 0.4, 0.0)),
        ("25% 50%", "20% 20%", (0.3, 0.4, 0.0)),
        ("192px 108px", "20% 20%", (0.2, 0.1, 0.0)),
        ("bottom", "60% 20%", (0.5, 0.8, 0.0)),
    ] {
        let head = format!(r#"<layout><region xml:id="r" tts:position="{position}" tts:extent="{extent}"/></layout>"#);
        let (v, _) = read(&head, r#"<div><p region="r" begin="0s" end="1s" tts:textAlign="center">x</p></div>"#);
        let p = place(&v[0].3).unwrap_or_else(|| panic!("{position}: no place"));
        assert!((p.0 - want.0).abs() < 1e-4 && (p.1 - want.1).abs() < 1e-4 && p.2 == want.2, "{position} {extent}: {p:?}, not {want:?}");
    }
    // an origin goes before it
    let (v, _) = read(r#"<layout><region xml:id="r" tts:position="center top" tts:origin="10% 30%" tts:extent="40% 20%"/></layout>"#, r#"<div><p region="r" begin="0s" end="1s">x</p></div>"#);
    assert_eq!(place(&v[0].3).map(|p| p.1), Some(0.3));
}
/// TTML 2, 8.1.1: what holds where nothing else is said; what the region, a style or the caption itself says goes before it.
#[test]
fn initial_values_hold_where_nothing_else_does() {
    let head = r##"<styling><initial tts:fontStyle="italic"/><style xml:id="s" tts:fontStyle="normal"/></styling><layout><region xml:id="r" tts:fontStyle="normal" tts:origin="0% 80%" tts:extent="100% 20%"/></layout>"##;
    let (v, _) = read(head, r#"<div><p begin="0s" end="1s">a</p><p begin="1s" end="2s" style="s">b</p><p begin="2s" end="3s" region="r">c</p></div>"#);
    let italic = |i: usize| {
        let s = &v[i].3;
        s.find("italic").is_some_and(|x| x.v[0] > 0.5)
    };
    assert_eq!((italic(0), italic(1), italic(2)), (true, false, false), "{:?}", v.iter().map(|x| format!("{:?}", x.3)).collect::<Vec<_>>());
}
/// What is not shown is no caption; animation and pictures are said.
#[test]
fn what_is_left_out_is_said() {
    let (v, notes) = read(
        r#"<layout><region xml:id="off" tts:display="none"/></layout>"#,
        r#"<div><p begin="0s" end="1s" tts:display="none">a</p><p begin="1s" end="2s" tts:visibility="hidden">b</p><p begin="2s" end="3s" region="off">c</p><p begin="3s" end="4s">d<set begin="0.5s" tts:color="red"/></p></div><div smpte:backgroundImage="x.png" begin="5s" end="6s"/>"#,
    );
    assert_eq!(times(&v), [(3.0, 4.0, "d")]);
    for w in ["captions that are not shown", "animation of captions", "captions that are pictures"] {
        assert!(notes.iter().any(|n| n.contains(w)), "{w}: {notes:?}");
    }
}
