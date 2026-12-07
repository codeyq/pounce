//! Damaged and malicious documents: never a panic, never a hang, never a broken project.
mod common;
use common::*;
use pn_base::*;
use pn_interchange::*;
use pn_model::*;
use std::time::{Duration, Instant};

/// Imports are milliseconds; this is for a machine under load.
const PATIENCE: Duration = Duration::from_secs(10);
const CAN: Can = Can { multicam: true, ..Can::ALL };

fn attempt(bytes: &[u8], kind: &str, what: &str) -> bool {
    let mut p = Project { default_rate: FrameRate::new(25, 1), default_w: 1920, default_h: 1080, ..Default::default() };
    p.add_sequence(Sequence { rate: FrameRate::new(25, 1), ..Default::default() });
    let before = p.clone();
    let start = Instant::now();
    let r = import(&mut p, bytes, kind, &ImportOptions::default());
    let took = start.elapsed();
    assert!(took < PATIENCE, "{what}: took {took:?}");
    match r {
        Ok(r) => {
            check(&p);
            // what came in can go out again
            for id in r.sequences {
                for f in FORMATS.iter().filter(|f| f.export) {
                    let _ = export(&p, id, f.format, &ExportOptions::default());
                }
            }
            true
        }
        Err(_) => {
            assert_eq!(p, before, "{what}: a failed import changed the project");
            false
        }
    }
}
/// One valid document per format.
fn document(f: Format, seed: u64) -> Option<Vec<u8>> {
    let mut rng = Rng(seed);
    let (p, id) = project(&mut rng, CAN);
    if f == Format::Stl {
        return Some(stl());
    }
    if f == Format::Jianying {
        return Some(include_bytes!("jianying/wide.json").to_vec());
    }
    export(&p, id, f, &ExportOptions::default()).ok().map(|(files, _)| files.last().unwrap().1.clone())
}
fn stl() -> Vec<u8> {
    let mut b = vec![b' '; 1024];
    b[..11].copy_from_slice(b"850STL25.01");
    b[12..16].copy_from_slice(b"0009");
    b[256..264].copy_from_slice(b"00000000");
    for n in 0..5u8 {
        let mut t = vec![0x8F; 128];
        t[..16].copy_from_slice(&[0, n, 0, 0xFF, 0, 0, 0, n, 0, 0, 0, n, 20, 20, 2, 0]);
        t[16..21].copy_from_slice(b"hello");
        b.extend(t);
    }
    b
}
const VALUES: [&str; 22] = [
    "0",
    "-1",
    "1",
    "-0",
    "99999999999999999999999",
    "-9223372036854775808",
    "9223372036854775807",
    "1e308",
    "-1e308",
    "NaN",
    "inf",
    "0.0000000001",
    "1/0",
    "0/1s",
    "9223372036854775807/1s",
    "1/9223372036854775807s",
    "99:99:99:99",
    "\u{0}",
    "\u{feff}",
    "",
    "TRUE",
    "]]>",
];
fn mutate(rng: &mut Rng, doc: &[u8]) -> Vec<u8> {
    let mut d = doc.to_vec();
    for _ in 0..rng.range(1, 4) {
        if d.is_empty() {
            break;
        }
        let at = rng.below(d.len());
        let end = (at + rng.range(1, 200) as usize).min(d.len());
        match rng.below(7) {
            0 => d[at] = rng.next() as u8,
            1 => d.truncate(at),
            2 => drop(d.drain(at..end)),
            3 => {
                let part = d[at..end].to_vec();
                let to = rng.below(d.len());
                d.splice(to..to, part);
            }
            // a number becomes another one
            _ => {
                let digit = |b: &u8| b.is_ascii_digit() || b"-./".contains(b);
                if let Some(a) = (at..d.len()).find(|i| d[*i].is_ascii_digit()) {
                    let b = (a..d.len()).find(|i| !digit(&d[*i])).unwrap_or(d.len());
                    let v = rng.pick(&VALUES);
                    d.splice(a..b, v.bytes());
                }
            }
        }
    }
    d
}
#[test]
fn mutated_documents() {
    for f in FORMATS.iter().filter(|f| f.import) {
        let (mut accepted, mut tried) = (0, 0);
        for seed in seeds(150) {
            let Some(doc) = document(f.format, seed % 10) else { continue };
            if seed < 10 {
                let ok = attempt(&doc, f.id, f.id);
                assert!(ok || f.class == Class::Markers, "{}: the document itself is refused", f.id);
            }
            let mut rng = Rng(seed ^ 0xD00D);
            accepted += attempt(&mutate(&mut rng, &doc), f.id, &format!("{} seed {seed}", f.id)) as usize;
            tried += 1;
        }
        // a checksum refuses all changes
        assert!(tried == 0 || accepted > 0 || f.format == Format::Otioz, "{}: no mutation is read, so none is tested", f.id);
    }
}
#[test]
fn every_prefix() {
    for f in FORMATS.iter().filter(|f| f.import) {
        let Some(doc) = document(f.format, 2) else { continue };
        for n in (0..doc.len()).step_by((doc.len() / 60).max(1)) {
            attempt(&doc[..n], f.id, &format!("{} cut at {n}", f.id));
        }
    }
}
#[test]
fn random_bytes() {
    for seed in seeds(40) {
        let mut rng = Rng(seed);
        let noise: Vec<u8> =
            (0..rng.range(0, 4000)).map(|_| if seed % 2 == 0 { rng.next() as u8 } else { rng.range(32, 126) as u8 }).collect();
        for f in FORMATS.iter().filter(|f| f.import) {
            attempt(&noise, f.id, f.id);
        }
        attempt(&noise, "", "detect");
    }
}
#[test]
fn bombs() {
    let laughs = |root: &str| {
        let mut s = String::from("<?xml version=\"1.0\"?><!DOCTYPE x [<!ENTITY a \"haha\">");
        for i in 0..10 {
            s.push_str(&format!("<!ENTITY a{i} \"{}\">", if i == 0 { "&a;".repeat(10) } else { format!("&a{};", i - 1).repeat(10) }));
        }
        s + &format!("]><{root}>&a9;</{root}>")
    };
    for (kind, root) in [("xmeml", "xmeml"), ("fcpxml", "fcpxml"), ("ttml", "tt"), ("itt", "tt")] {
        assert!(!attempt(laughs(root).as_bytes(), kind, "billion laughs"));
        assert!(!attempt(
            format!("<!DOCTYPE {root} [<!ENTITY x SYSTEM \"file:///etc/passwd\">]><{root}>&x;</{root}>").as_bytes(),
            kind,
            "external entity"
        ));
        let deep = format!("<{root}>{}{}</{root}>", "<spine>".repeat(100_000), "</spine>".repeat(100_000));
        assert!(!attempt(deep.as_bytes(), kind, "deep nesting"));
        attempt(format!("<{root} {}/>", (0..50_000).map(|i| format!("a{i}='1' ")).collect::<String>()).as_bytes(), kind, "attributes");
        attempt(format!("<{root}><!--{}</{root}>", "-".repeat(1_000_000)).as_bytes(), kind, "comment");
    }
    assert!(!attempt("[".repeat(1_000_000).as_bytes(), "otio", "deep JSON"));
    assert!(!attempt(
        ("{\"OTIO_SCHEMA\":\"Stack.1\",\"children\":[".repeat(50_000) + &"]}".repeat(50_000)).as_bytes(),
        "otio",
        "deep stacks"
    ));
    attempt("<b>".repeat(300_000).as_bytes(), "srt", "no cues");
    for (kind, head) in [("srt", "1\n00:00:01,000 --> 00:00:02,000\n"), ("vtt", "WEBVTT\n\n00:01.000 --> 00:02.000\n")] {
        attempt(format!("{head}{}", "<i><b><u>".repeat(100_000)).as_bytes(), kind, "open tags");
        attempt(format!("{head}{}", "{\\an".repeat(100_000)).as_bytes(), kind, "open braces");
        attempt(format!("{head}{}", "<".repeat(200_000)).as_bytes(), kind, "angle brackets");
    }
    let ass = "[Events]\nFormat: Start, End, Text\nDialogue: 0:00:01.00,0:00:02.00,";
    attempt(format!("{ass}{}", "{".repeat(200_000)).as_bytes(), "ass", "braces");
    attempt(format!("{ass}{}x", "{\\i1}".repeat(100_000)).as_bytes(), "ass", "tags");
    attempt(format!("[00:01.00]{}", "<".repeat(200_000)).as_bytes(), "lrc", "angle brackets");
    attempt("[00:01.00]".repeat(100_000).as_bytes(), "lrc", "times");
    // many captions at one moment
    let many: String = (0..5000).map(|i| format!("{i}\n00:00:01,000 --> 00:00:02,000\nx\n\n")).collect();
    attempt(many.as_bytes(), "srt", "overlaps");
    let events: String = (0..5000).map(|i| format!("{i:03}  AX V C 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n")).collect();
    attempt(format!("TITLE: x\n{events}").as_bytes(), "edl", "overlaps");
    attempt(format!("In,Name\n{}", "\"".repeat(200_001)).as_bytes(), "csv", "quotes");
    attempt(format!("{}\n", ",".repeat(500_000)).as_bytes(), "csv", "columns");
}
/// Documents on one line, longer than what is looked at to know them, in every encoding, whatever letter the look ends in.
#[test]
fn documents_on_one_line_are_known() {
    let rate = "<rate><timebase>25</timebase><ntsc>FALSE</ntsc></rate>";
    for shift in 0..4 {
        // three bytes a letter, so that one of them is cut
        let filler = format!("{}{}", "x".repeat(shift), "\u{4e00}".repeat(40_000));
        let docs = [
            ("xml", format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><!DOCTYPE xmeml><xmeml version=\"5\"><sequence id=\"s\"><name>{filler}</name><duration>25</duration>{rate}<media><video><track/></video></media></sequence></xmeml>")),
            ("xml", format!("<?xml version=\"1.0\"?><fcpxml version=\"1.10\"><resources><format id=\"f\" frameDuration=\"1/25s\" width=\"64\" height=\"64\"/></resources><project name=\"{filler}\"><sequence format=\"f\" duration=\"1s\"><spine><gap offset=\"0s\" duration=\"1s\"/></spine></sequence></project></fcpxml>")),
            ("xml", format!("<tt xmlns=\"http://www.w3.org/ns/ttml\"><body><div><p begin=\"1s\" end=\"2s\">{filler}</p></div></body></tt>")),
            ("json", format!("{{\"OTIO_SCHEMA\":\"Timeline.1\",\"name\":\"{filler}\",\"tracks\":{{\"OTIO_SCHEMA\":\"Stack.1\",\"children\":[]}}}}")),
        ];
        for (kind, text) in docs {
            let wide = |le: bool| -> Vec<u8> {
                let unit = |u: u16| if le { u.to_le_bytes() } else { u.to_be_bytes() };
                std::iter::once(0xfeff).chain(text.encode_utf16()).flat_map(unit).collect()
            };
            for bytes in [text.clone().into_bytes(), wide(true), wide(false)] {
                for kind in [kind, ""] {
                    let e = import(&mut Project::default(), &bytes, kind, &ImportOptions::default()).err().map(|e| format!("{e:#}")).unwrap_or_default();
                    assert!(!e.contains("not a known interchange format"), "'{kind}' {shift}: {}: {e}", &text[..40]);
                }
            }
        }
    }
}
