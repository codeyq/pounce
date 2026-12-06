//! One time code for a moment: what the timeline shows, what a file of captions says (47 CFR 15.119 and SMPTE ST 12-1 for SCC, EBU Tech 3264 for STL, Tech 3350
//! for EBU-TT). And TTML whose parts come and go.
mod common;
use common::*;
use pn_base::*;
use pn_interchange::subtitle::{self, Cue, CueList};
use pn_interchange::*;
use pn_model::*;

const NTSC: FrameRate = FrameRate { num: 30000, den: 1001 };
const FAST: FrameRate = FrameRate { num: 60000, den: 1001 };
const FILM: FrameRate = FrameRate { num: 24000, den: 1001 };
fn cue(a: Time, b: Time, text: &str) -> Cue {
    Cue { start: a, end: b, text: text.into(), ..Default::default() }
}
/// A timeline that begins at a time code, with a caption that is seen while it shows these.
fn programme(rate: FrameRate, begins: &str, from: &str, to: &str) -> (Project, Id, Time) {
    let frame = |s: &str| rate.parse_timecode(s).unwrap().0;
    let at = |s: &str| rate.from_frame(frame(s) - frame(begins));
    let mut p = Project::default();
    let id = p.add_sequence(Sequence { rate, drop_frame: begins.contains(';'), start_tc: rate.from_frame(frame(begins)), width: 1920, height: 1080, ..Default::default() });
    subtitle::to_track(&mut p, id, &CueList { cues: vec![cue(at(from), at(to), "x")], ..Default::default() }, "", Time::ZERO, None).unwrap();
    check(&p);
    (p, id, at(from))
}
/// An hour and forty minutes into a programme of any rate, SCC and STL say what the timeline shows; and the file is read where it was.
#[test]
fn a_file_says_what_the_timeline_shows() {
    let mut bad = vec![];
    for (rate, begins, from, to, scc) in [
        (NTSC, "01:00:00;00", "02:40:10;00", "02:40:20;00", "02:40:20;00"),
        (FAST, "01:00:00;00", "02:40:10;00", "02:40:20;00", "02:40:20;00"),
        (NTSC, "01:00:00:00", "02:40:10:00", "02:40:20:00", "02:40:20:00"),
        (FAST, "10:00:00:00", "11:40:10:00", "11:40:20:00", "11:40:20:00"),
        (FILM, "01:00:00:00", "02:40:10:00", "02:40:20:00", "02:40:20:00"),
        // (whole frames a second keep with the clock: so does drop frame)
        (FrameRate::new(25, 1), "10:00:00:00", "11:40:10:00", "11:40:20:00", "11:40:20;00"),
        (FrameRate::new(24, 1), "01:00:00:00", "02:40:10:00", "02:40:20:00", "02:40:20;00"),
        (FrameRate::new(50, 1), "10:00:00:00", "11:40:10:00", "11:40:20:00", "11:40:20;00"),
    ] {
        let (p, id, at) = programme(rate, begins, from, to);
        let (files, _) = export(&p, id, Format::Scc, &ExportOptions::default()).unwrap();
        let text = String::from_utf8(files[0].1.clone()).unwrap();
        if !text.ends_with(&format!("{scc}\t942c 942c\n\n")) {
            bad.push(format!("{rate} {begins}: SCC ends with {}", text.trim_end().lines().last().unwrap()));
        }
        let mut back = |b: &[u8], kind: &str| {
            let mut p = p.clone();
            let r = import(&mut p, b, kind, &ImportOptions::default()).unwrap();
            let got = p.seq(id).unwrap().track(r.tracks[0]).unwrap().clips[0].start;
            if (got - at).abs() > Time::SECOND / 10 {
                bad.push(format!("{rate} {begins}: {kind} read {:.2} s beside", (got - at).secs()));
            }
        };
        back(text.as_bytes(), "scc");
        let (files, _) = export(&p, id, Format::Stl, &ExportOptions::default()).unwrap();
        let b = &files[0].1;
        back(b, "stl");
        let label = |v: &[u8]| v.iter().map(|x| format!("{x:02}")).collect::<Vec<_>>().join(":");
        let want = from.replace(';', ":");
        // (of 23.976 and 24 it has 25, which keep with the clock)
        if rate != FILM && label(&b[1029..1033]) != want {
            bad.push(format!("{rate} {begins}: STL says {}, {want} is shown", label(&b[1029..1033])));
        }
        let first: String = begins.chars().filter(char::is_ascii_digit).collect();
        assert_eq!(String::from_utf8_lossy(&b[256..264]), first, "{rate}");
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// What the movie beside them begins with is what they begin with, however it counts.
#[test]
fn captions_go_with_the_movie_beside_them() {
    let (p, id, _) = programme(NTSC, "01:00:00;00", "02:40:10;00", "02:40:20;00");
    let s = p.seq(id).unwrap();
    // from 02:40:00;00 on, as a movie of 23.976 that has no drop frame
    let from = NTSC.from_frame(NTSC.parse_timecode("02:40:00;00").unwrap().0) - s.start_tc;
    let o = ExportOptions { range: Some((from, from + Time::SECOND * 30)), timecode: Some(Clock::new(FILM, false, FILM.parse_timecode("02:40:00:00").unwrap().0)), ..Default::default() };
    let (files, _) = export(&p, id, Format::Scc, &o).unwrap();
    let text = String::from_utf8(files[0].1.clone()).unwrap();
    assert!(text.ends_with("02:40:20:00\t942c 942c\n\n"), "{text}");
}
/// A show that goes on over midnight; a file that does not say where its programme begins.
#[test]
fn stl_over_midnight_and_without_a_beginning() {
    let (p, id, at) = programme(NTSC, "23:50:00;00", "24:10:00;00", "24:10:02;00");
    let (files, _) = export(&p, id, Format::Stl, &ExportOptions::default()).unwrap();
    let mut b = files[0].1.clone();
    assert_eq!(b[1029..1033], [0, 10, 0, 0]);
    let read = |b: &[u8], p: &Project| {
        let mut p = p.clone();
        let r = import(&mut p, b, "stl", &ImportOptions::default()).unwrap();
        (p.seq(id).unwrap().track(r.tracks[0]).unwrap().clips[0].start, r.warnings)
    };
    assert_eq!(read(&b, &p).0, at);
    let (p, _, at) = programme(FrameRate::new(25, 1), "10:00:00:00", "10:00:05:00", "10:00:07:00");
    let id2 = p.active().map_or(id, |s| s.id);
    b = export(&p, id2, Format::Stl, &ExportOptions::default()).unwrap().0[0].1.clone();
    b[256..264].copy_from_slice(b"00000000");
    let (got, w) = read(&b, &p);
    assert_eq!(got, at);
    assert!(w.iter().any(|w| w.what.contains("those of the timeline")), "{w:?}");
}
fn ttml(root: &str, body: &str) -> Vec<(i64, i64, String)> {
    let text = format!("<tt xmlns=\"http://www.w3.org/ns/ttml\" xmlns:ttp=\"http://www.w3.org/ns/ttml#parameter\" xmlns:tts=\"http://www.w3.org/ns/ttml#styling\" {root}><body>{body}</body></tt>");
    let (l, w) = subtitle::parse(text.as_bytes(), Format::Ttml, &ImportOptions::default()).unwrap();
    assert!(w.is_empty(), "{w:?}");
    l.cues.iter().map(|c| (c.start.to_scale(1000), c.end.to_scale(1000), c.text.clone())).collect()
}
/// Parts of a caption that are added while the rest is there; parts and captions one behind the other; a tape whose captions do not say where it begins.
#[test]
fn parts_that_come_and_go() {
    let s = |a, b, t: &str| (a, b, t.to_string());
    assert_eq!(
        ttml("", "<div><p begin=\"10s\" end=\"14s\"><span>One</span><br/><span begin=\"1s\">two</span> <span begin=\"2s\" end=\"3s\">three</span></p></div>"),
        [s(10_000, 11_000, "One"), s(11_000, 12_000, "One\ntwo"), s(12_000, 13_000, "One\ntwo three"), s(13_000, 14_000, "One\ntwo")]
    );
    assert_eq!(
        ttml("", "<div timeContainer=\"seq\"><p dur=\"2s\">a</p><p begin=\"1s\" timeContainer=\"seq\"><span dur=\"1s\">b</span><span dur=\"2s\">c</span></p><p dur=\"1s\">d</p></div>"),
        [s(0, 2000, "a"), s(3000, 4000, "b"), s(4000, 6000, "c"), s(6000, 7000, "d")]
    );
    // (a caption all of whose parts are there all the time is one)
    assert_eq!(ttml("", "<div><p begin=\"1s\" end=\"3s\"><span begin=\"0s\">One</span> <span>two</span></p></div>"), [s(1000, 3000, "One two")]);
    // (what stands between a word and its reading is no space)
    let ruby = "<div><p begin=\"1s\" end=\"2s\"><span tts:ruby=\"container\">\n<span tts:ruby=\"base\">漢</span>\n<span tts:ruby=\"text\">かん</span>\n</span>字</p></div>";
    assert_eq!(ttml("", ruby), [s(1000, 2000, "漢字")]);
    let tape = ttml("ttp:timeBase=\"smpte\" ttp:frameRate=\"25\"", "<div><p begin=\"10:00:05:00\" end=\"10:00:06:00\">a</p></div>");
    assert_eq!(tape, [s(36_005_000, 36_006_000, "a")]);
    let text = "<tt xmlns=\"http://www.w3.org/ns/ttml\" xmlns:ttp=\"http://www.w3.org/ns/ttml#parameter\" ttp:timeBase=\"smpte\" ttp:frameRate=\"30\" ttp:frameRateMultiplier=\"1000 1001\" ttp:dropMode=\"dropNTSC\"><body><div><p begin=\"02:40:10;00\" end=\"02:40:20;00\">x</p></div></body></tt>";
    let (mut p, id, at) = programme(NTSC, "01:00:00;00", "02:40:10;00", "02:40:20;00");
    let r = import(&mut p, text.as_bytes(), "ttml", &ImportOptions::default()).unwrap();
    assert_eq!(p.seq(id).unwrap().track(r.tracks[0]).unwrap().clips[0].start, at);
}
/// A document that says nothing of its cells has 15 rows of them (TTML 1, 6.2.1); those that are written here come back as they were, also of earlier versions.
#[test]
fn sizes_come_back() {
    for format in [Format::Ttml, Format::Itt, Format::Imsc, Format::EbuTt, Format::EbuTtD] {
        let list = CueList { cues: vec![cue(Time::SECOND, Time::SECOND * 2, "x")], rate: FrameRate::new(25, 1), language: "en".into(), ..Default::default() };
        let (b, _) = subtitle::write(&list, format, &ExportOptions::default()).unwrap();
        let text = String::from_utf8(b).unwrap();
        for text in [text.clone(), text.replace(" ttp:cellResolution=\"40 24\"", "")] {
            let (l, _) = subtitle::parse(text.as_bytes(), format, &ImportOptions::default()).unwrap();
            assert!(l.cues[0].style.is_default("size") && l.style.is_default("size"), "{format:?}: {text}");
        }
    }
    let text = "<tt xmlns=\"http://www.w3.org/ns/ttml\" xmlns:tts=\"http://www.w3.org/ns/ttml#styling\"><body><div><p begin=\"1s\" end=\"2s\" tts:fontSize=\"100%\">a</p></div></body></tt>";
    let (l, _) = subtitle::parse(text.as_bytes(), Format::Ttml, &ImportOptions::default()).unwrap();
    let size = l.cues[0].style.value(schemas::title(), "size", Time::ZERO)[0];
    assert!((size - 72.0).abs() < 4.0, "{size}");
}
