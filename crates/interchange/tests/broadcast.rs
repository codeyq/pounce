//! Captions of broadcasters as files: Scenarist (SCC), EBU STL, IMSC 1.1, EBU-TT and EBU-TT-D. Byte for byte where a file is read and written again, rule for
//! rule where a document has to conform, and as somebody else (FFmpeg) reads them.
mod common;
use common::*;
use pn_base::*;
use pn_interchange::subtitle::{self, Cue, CueList};
use pn_interchange::*;
use pn_model::rich::TextRun;
use pn_model::*;

const NTSC: FrameRate = FrameRate { num: 30000, den: 1001 };
fn parse(b: &[u8], f: Format) -> (CueList, Vec<Warning>) {
    subtitle::parse(b, f, &ImportOptions::default()).unwrap_or_else(|e| panic!("{e:#}\n{}", String::from_utf8_lossy(b)))
}
fn write(l: &CueList, f: Format) -> Vec<u8> {
    subtitle::write(l, f, &ExportOptions::default()).unwrap().0
}

// ------------------------------------------------------------------ SCC
/// Drop frame, one line in the middle of row 15, one after it that takes its place, two lines, letters of both tables, a look inside of a line, the top.
/// Codes by the tables of 47 CFR 15.119.
const DROP: &str = "Scenarist_SCC V1.0\n\n\
00:00:59;13\t94ae 94ae 9420 9420 9476 9476 97a1 97a1 c8e5 ecec ef2c 20f7 eff2 ec64 942c 942c 942f 942f\n\n\
00:01:02;10\t94ae 94ae 9420 9420 94d6 94d6 97a1 97a1 9137 9137 20ec 6120 9137 9137 9476 9476 97a2 97a2 4361 e6a1 92a7 92a7 942f 942f\n\n\
00:01:05;00\t942c 942c\n\n";
/// No drop frame; a slanted line, a yellow word, upper left.
const PLAIN: &str = "Scenarist_SCC V1.0\n\n\
01:00:01:03\t94ae 94ae 9420 9420 9454 9454 97a1 97a1 91ae 91ae 57e5 20f7 e5f2 e580 912a 912a f468 e5f2 e580 942c 942c 942f 942f\n\n\
01:00:03:00\t942c 942c\n\n";
#[test]
fn scenarist_files_come_back_byte_for_byte() {
    for (name, text, drop) in [("drop", DROP, true), ("no drop", PLAIN, false)] {
        let (l, w) = parse(text.as_bytes(), Format::Scc);
        assert!(w.is_empty(), "{name}: {w:?}");
        assert_eq!((l.drop, l.rate), (drop, NTSC), "{name}");
        assert_eq!(String::from_utf8(write(&l, Format::Scc)).unwrap(), text, "{name}: {:#?}", l.cues);
        // the same through a timeline of any rate that has those frames
        let mut p = Project::default();
        let id = p.add_sequence(Sequence { rate: NTSC, drop_frame: drop, width: 1920, height: 1080, ..Default::default() });
        import(&mut p, text.as_bytes(), "scc", &ImportOptions::default()).unwrap();
        check(&p);
        let (files, _) = export(&p, id, Format::Scc, &ExportOptions { name: "x".into(), ..Default::default() }).unwrap();
        assert_eq!((files[0].0.as_str(), String::from_utf8(files[0].1.clone()).unwrap().as_str()), ("x.scc", text), "{name}");
    }
    let (l, _) = parse(DROP.as_bytes(), Format::Scc);
    // the first is seen when its last command comes: 16 pairs after 59;13, which is frame 1783
    let at = |f: i64| NTSC.from_frame(f);
    let got: Vec<_> = l.cues.iter().map(|c| (c.start, c.end, c.text.as_str())).collect();
    assert_eq!(got, [(at(1799), at(1890), "Hello, world"), (at(1890), at(1948), "♪ la ♪\nCaf¡")]);
    let (l, _) = parse(PLAIN.as_bytes(), Format::Scc);
    let c = &l.cues[0];
    assert_eq!(c.text, "We were there");
    assert_eq!(c.runs.iter().map(|r| (r.from, r.to, r.italic, r.color)).collect::<Vec<_>>(), [(0, 8, Some(true), None), (8, 13, None, Some([1.0, 1.0, 0.0, 1.0]))]);
}
const WORDS: [&str; 12] = ["Hello", "¿Qué", "was", "l’été", "Straße", "♪", "\"quoted\"", "- No.", "Ça", "half ½", "São", "1 + 1"];
fn random(rng: &mut Rng, rate: FrameRate) -> CueList {
    let s = schemas::title();
    // (there is time to send each before it is seen)
    let k = ((rate.nominal() + 29) / 30);
    let mut at = rng.range(60, 200) * k;
    let mut list = CueList { rate, language: "en".into(), ..Default::default() };
    for _ in 0..rng.range(1, 10) {
        let n = rng.range(60, 150) * k;
        let lines: Vec<String> = (0..rng.range(1, 3)).map(|_| (0..rng.range(1, 4)).map(|_| rng.pick(&WORDS)).collect::<Vec<_>>().join(" ")).collect();
        let mut c = Cue { start: rate.from_frame(at), end: rate.from_frame(at + n), text: lines.join("\n"), ..Default::default() };
        if rng.chance(25) {
            c.style.set_f(s, "italic", 1.0).unwrap();
        }
        if rng.chance(25) {
            c.style.set(s, "color", [1.0, 1.0, 0.0, 1.0], None).unwrap();
        }
        match rng.range(0, 4) {
            0 => {
                c.style.set_f(s, "valign", 0.0).unwrap();
                c.style.set(s, "position", [0.5, 0.1, 0.0, 0.0], None).unwrap();
            }
            1 => {
                c.style.set_f(s, "align", 0.0).unwrap();
                c.style.set(s, "position", [0.2, 0.93, 0.0, 0.0], None).unwrap();
            }
            _ => {}
        }
        list.cues.push(c);
        at += n + rng.range(0, 60);
    }
    list
}
/// What is written is read again as it was: frames, words, slants and colours, at every rate; and written again it is the same file.
#[test]
fn scenarist_files_hold_what_is_written() {
    for rate in [NTSC, FrameRate::new(24000, 1001), FrameRate::new(60000, 1001), FrameRate::new(25, 1)] {
        for seed in seeds(60) {
            let mut rng = Rng(seed);
            let list = random(&mut rng, rate);
            let (b, w) = subtitle::write(&list, Format::Scc, &ExportOptions::default()).unwrap();
            assert!(w.is_empty(), "{rate} {seed}: {w:?}");
            let (got, w) = parse(&b, Format::Scc);
            assert!(w.is_empty(), "{w:?}");
            assert_eq!(got.cues.len(), list.cues.len(), "{rate} {seed}");
            for (g, c) in got.cues.iter().zip(&list.cues) {
                // (line 21 has one moment for each frame of 29.97, and a caption that goes one before the next one comes goes with it)
                let near = |a: Time, b: Time| (a - b).abs() <= Time(NTSC.frame_dur().0 * 8 / 5);
                assert!(near(g.start, c.start) && near(g.end, c.end), "{rate} {seed}: {} {}, {} {}", g.start.clock(), c.start.clock(), g.end.clock(), c.end.clock());
                assert!(rate != NTSC || g.start == c.start, "{seed}");
                assert_eq!(g.text, c.text.replace('\'', "’"), "{rate} {seed}");
                assert_eq!((g.style.is_default("italic"), g.style.is_default("color")), (c.style.is_default("italic"), c.style.is_default("color")), "{rate} {seed}: {g:?}");
                assert_eq!(g.style.is_default("valign"), c.style.is_default("valign"), "{rate} {seed}");
            }
            let again = CueList { drop: list.drop, ..got };
            assert_eq!(String::from_utf8(write(&again, Format::Scc)).unwrap(), String::from_utf8(b).unwrap(), "{rate} {seed}");
        }
    }
}
/// The time codes are those of the timeline, and an import takes them for those; a film of 23.976 has those of the 29.97 that it is sent as.
#[test]
fn time_codes_of_the_programme() {
    for (rate, drop, want) in [(NTSC, true, "01:00:10;00"), (FrameRate::new(24000, 1001), false, "01:00:10:00")] {
        let start = rate.from_frame(rate.parse_timecode(if drop { "01:00:00;00" } else { "01:00:00:00" }).unwrap().0);
        let mut p = Project::default();
        let id = p.add_sequence(Sequence { rate, drop_frame: drop, start_tc: start, width: 1920, height: 1080, ..Default::default() });
        // (the end of it is a line of its own)
        let cue = Cue { start: rate.from_frame(5 * rate.nominal()), end: rate.from_frame(rate.nominal() * 10), text: "x".into(), ..Default::default() };
        subtitle::to_track(&mut p, id, &CueList { cues: vec![cue.clone()], ..Default::default() }, "", Time::ZERO, None).unwrap();
        let (files, _) = export(&p, id, Format::Scc, &ExportOptions::default()).unwrap();
        let text = String::from_utf8(files[0].1.clone()).unwrap();
        assert!(text.ends_with(&format!("{want}\t942c 942c\n\n")), "{text}");
        let r = import(&mut p, text.as_bytes(), "", &ImportOptions::default()).unwrap();
        check(&p);
        let c = &p.seq(id).unwrap().track(r.tracks[0]).unwrap().clips[0];
        assert_eq!((c.start, c.end()), (rate.snap(cue.start), rate.snap(cue.end)), "{rate}");
        assert!(r.warnings.iter().any(|w| w.what.contains("those of the timeline")), "{:?}", r.warnings);
    }
    // a file that counts the frames of a film says so by the person who reads it
    let film = FrameRate::new(24000, 1001);
    let text = "Scenarist_SCC V1.0\n\n00:00:10:12\t9420 9420 9470 9470 c8e9 942f 942f\n\n00:00:12:12\t942c 942c\n\n";
    let (l, _) = subtitle::parse(text.as_bytes(), Format::Scc, &ImportOptions { rate: Some(film), ..Default::default() }).unwrap();
    assert_eq!((l.cues[0].text.as_str(), l.cues[0].end), ("Hi", NTSC.from_frame(375)));
}
/// What cannot be said is told, and a language without Latin letters is refused instead of being written as holes.
#[test]
fn what_line_21_cannot_say() {
    let cue = |a: i64, b: i64, t: &str| Cue { start: NTSC.from_frame(a), end: NTSC.from_frame(b), text: t.into(), ..Default::default() };
    let list = |v: Vec<Cue>| CueList { cues: v, rate: NTSC, ..Default::default() };
    let e = subtitle::write(&list(vec![cue(90, 180, "冰川"), cue(200, 300, "ok")]), Format::Scc, &ExportOptions::default()).unwrap_err().to_string();
    assert!(e.contains("Latin letters") && e.contains('冰'), "{e}");
    let long = "one two three four five six seven eight nine ten eleven twelve thirteen";
    let (b, w) = subtitle::write(&list(vec![cue(90, 180, &format!("{long}\n5 € and more")), cue(300, 400, "a\nb\nc\nd\ne"), cue(402, 404, "x"), cue(404, 406, "y")]), Format::Scc, &ExportOptions::default()).unwrap();
    let has = |x: &str| w.iter().any(|w| w.what.contains(x));
    assert!(has("more than 32 letters") && has("letters that closed captions do not have") && has("from the fifth on") && has("too short"), "{w:?}");
    let (l, _) = parse(&b, Format::Scc);
    assert_eq!(l.cues[0].text, "one two three four five six\nseven eight nine ten eleven\ntwelve thirteen\n5  and more");
}
fn ffmpeg(args: &[&std::ffi::OsStr]) -> Option<String> {
    let o = std::process::Command::new("ffmpeg").args(["-hide_banner", "-nostdin", "-v", "error", "-y"]).args(args).output().ok()?;
    assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
    Some(String::from_utf8_lossy(&o.stdout).into_owned())
}
/// Another program reads the same words at the same times.
#[test]
fn ffmpeg_reads_our_scenarist_files() {
    let dir = std::env::temp_dir().join(format!("pn-scc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cue = |a: i64, b: i64, t: &str| Cue { start: NTSC.from_frame(a), end: NTSC.from_frame(b), text: t.into(), ..Default::default() };
    let list = CueList { cues: vec![cue(90, 180, "¿Qué dice él?\n♪ la la ♪"), cue(180, 240, "Straight after"), cue(300, 360, "Ça va?")], rate: NTSC, ..Default::default() };
    let f = dir.join("a.scc");
    std::fs::write(&f, write(&list, Format::Scc)).unwrap();
    let o = |s: &'static str| std::ffi::OsStr::new(s);
    let got = ffmpeg(&[o("-i"), f.as_os_str(), o("-f"), o("webvtt"), o("-")]);
    std::fs::remove_file(&f).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    let Some(got) = got else { return pn_base::skips::missing("ffmpeg") };
    let (l, _) = parse(got.as_bytes(), Format::Vtt);
    // (it takes the time of a line for that of its last command: the times are those of a movie's frames, see pn-media)
    let plain: Vec<String> = l.cues.iter().map(|c| c.text.replace("\\h", " ").split('\n').map(str::trim).collect::<Vec<_>>().join("\n")).collect();
    assert_eq!(plain, list.cues.iter().map(|c| c.text.clone()).collect::<Vec<_>>(), "{got}");
}
// ------------------------------------------------------------------ EBU STL
/// Fields by the tables of EBU Tech 3264: standard (0 open, 1 teletext), table of letters, language, title, blocks of (number, extension, in, out, row,
/// justification, text).
#[allow(clippy::type_complexity)]
fn stl(format: &str, standard: &str, letters: &str, language: &str, title: &str, widest: &str, start: &str, blocks: &[(u16, u8, [u8; 4], [u8; 4], u8, u8, &[u8])]) -> Vec<u8> {
    let mut h = vec![b' '; 1024];
    let numbers = blocks.iter().map(|b| b.0).collect::<std::collections::BTreeSet<_>>().len();
    let first: String = blocks[0].2.iter().map(|v| format!("{v:02}")).collect();
    for (at, s) in [(0, "850"), (3, format), (11, standard), (12, letters), (14, language), (16, title), (236, "00"), (238, &format!("{:05}", blocks.len())), (243, &format!("{numbers:05}")), (248, "001"), (251, widest), (253, "23"), (255, "1"), (256, start), (264, &first), (272, "11")] {
        h[at..at + s.len()].copy_from_slice(s.as_bytes());
    }
    for (number, ext, a, z, row, just, text) in blocks {
        let mut t = vec![0x8F; 128];
        t[0] = 0;
        t[1..3].copy_from_slice(&number.to_le_bytes());
        (t[3], t[4]) = (*ext, 0);
        t[5..9].copy_from_slice(a);
        t[9..13].copy_from_slice(z);
        (t[13], t[14], t[15]) = (*row, *just, 0);
        t[16..16 + text.len()].copy_from_slice(text);
        h.extend(t);
    }
    h
}
/// Files of every kind are read through a timeline and written again as the bytes that they were: slants and lines, letters with accents (ISO 6937), a caption
/// of two blocks, the colours of teletext in double height, Cyrillic, 30 frames with a programme that begins at ten o'clock.
#[test]
fn stl_files_come_back_byte_for_byte() {
    let long = [&b"\x80"[..], &[b'x'; 30], b"\x8a", &[b'y'; 30], b"\x8a", &[b'z'; 49]].concat();
    let open = stl("STL25.01", "0", "00", "0F", "Un film", "49", "00000000", &[
        (0, 0xFF, [0, 0, 1, 0], [0, 0, 2, 12], 21, 2, b"\x80Caf\xc2e\x81 \xd0 d\xc2ej\xc1a vu\x8a\x82tr\xc1es\x83 \xf1\xc4n \xa4 5"),
        (1, 0xFF, [0, 0, 3, 0], [0, 0, 4, 0], 2, 1, b"- En haut"),
        (2, 0x00, [0, 0, 5, 0], [0, 0, 9, 0], 20, 2, &long),
        (2, 0xFF, [0, 0, 5, 0], [0, 0, 9, 0], 20, 2, b"\x81"),
        (3, 0xFF, [0, 59, 59, 24], [1, 0, 1, 0], 22, 3, b"right"),
    ]);
    let teletext = stl("STL25.01", "1", "00", "09", "Subtitles", "40", "10000000", &[
        (0, 0xFF, [10, 0, 1, 0], [10, 0, 2, 12], 21, 2, b"\x0d\x03\x0b\x0bYellow, then\x07white\x0a\x0a"),
        (1, 0xFF, [10, 0, 4, 0], [10, 0, 6, 0], 19, 2, b"\x0d\x06\x0b\x0bTwo lines\x0a\x0a\x8a\x8a\x0d\x06\x0b\x0bof cyan\x0a\x0a"),
    ]);
    let cyrillic = stl("STL30.01", "0", "01", "57", "", "06", "00000000", &[(0, 0xFF, [0, 0, 1, 15], [0, 0, 2, 29], 22, 2, b"\xbf\xe0\xd8\xd2\xd5\xe2")]);
    for (name, b, rate, start, first) in [
        ("open", &open, FrameRate::new(25, 1), 0, "Café ― déjà vu\ntrès æñ $ 5"),
        ("teletext", &teletext, FrameRate::new(25, 1), 10, "Yellow, then white"),
        ("cyrillic", &cyrillic, NTSC, 0, "Привет"),
    ] {
        let (l, w) = parse(b, Format::Stl);
        assert!(w.is_empty(), "{name}: {w:?}");
        assert_eq!(l.cues[0].text, first, "{name}");
        let mut p = Project::default();
        let start_tc = rate.from_frame(start * 3600 * rate.nominal());
        let id = p.add_sequence(Sequence { name: l.title.clone(), rate, start_tc, width: 1920, height: 1080, ..Default::default() });
        import(&mut p, b, "stl", &ImportOptions::default()).unwrap();
        check(&p);
        let (files, w) = export(&p, id, Format::Stl, &ExportOptions { language: l.language.clone(), ..Default::default() }).unwrap();
        assert!(w.is_empty(), "{name}: {w:?}");
        let got = &files[0].1;
        for (i, (g, b)) in got.chunks(128).zip(b.chunks(128)).enumerate() {
            assert_eq!(g, b, "{name}, block {i}:\n{}\n{}", String::from_utf8_lossy(g), String::from_utf8_lossy(b));
        }
        assert_eq!(got.len(), b.len(), "{name}");
    }
}
/// What is written is read as it was, at the rates that the format has and those that it has not.
#[test]
fn stl_holds_what_is_written() {
    for rate in [FrameRate::new(25, 1), FrameRate::new(50, 1), FrameRate::new(30, 1), NTSC, FrameRate::new(24000, 1001)] {
        for seed in seeds(40) {
            let mut list = random(&mut Rng(seed), rate);
            list.cues.iter_mut().for_each(|c| c.text = c.text.replace('♪', "*"));
            let (b, w) = subtitle::write(&list, Format::Stl, &ExportOptions::default()).unwrap();
            let film = rate.nominal() == 24;
            assert!(w.iter().all(|w| film && w.what.contains("25 frames") || w.what.contains("italic")), "{rate} {seed}: {w:?}");
            let (got, w) = subtitle::parse(&b, Format::Stl, &ImportOptions { rate: Some(rate), ..Default::default() }).unwrap();
            assert!(w.is_empty(), "{w:?}");
            for (g, c) in got.cues.iter().zip(&list.cues) {
                let near = |a: Time, b: Time| (a - b).abs() <= if rate.nominal() % 25 == 0 || rate.nominal() == 30 { FrameRate::new(50, 1).frame_dur() } else { FrameRate::new(48, 1).frame_dur() };
                assert!(near(g.start, c.start) && near(g.end, c.end), "{rate} {seed}: {} {}", g.start.clock(), c.start.clock());
                assert_eq!(g.text, c.text, "{rate} {seed}");
                assert_eq!((g.style.is_default("color"), g.style.is_default("align")), (c.style.is_default("color"), c.style.is_default("align")), "{rate} {seed}");
            }
            assert_eq!(got.cues.len(), list.cues.len());
        }
    }
}
