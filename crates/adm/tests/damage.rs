//! Damaged and hostile models and files: an error in words or a note, soon, and never more memory than there is of them. What is read can always be written.
mod common;
use common::*;
use pn_adm::{file::*, *};
use std::time::{Duration, Instant};

/// Numbers that are the same in every run (xorshift64*).
struct Dice(u64);
impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545f4914f6cdd1d) >> 33) as usize % n.max(1)
    }
}
/// What is read is a scene that can be written and read again as the same. How many beds and objects it has.
fn sound(axml: &str, chna: &[u8], channels: usize, frames: u64) -> usize {
    match read(axml, chna, RATE, channels, frames) {
        Ok((s, _)) => {
            let (axml, chna) = write(&s).unwrap_or_else(|e| panic!("{e}: {s:?}\n{axml}"));
            let (again, notes) = read(&axml, &chna, RATE, channels, frames).unwrap();
            assert_eq!((&again, notes), (&s, vec![]), "{axml}");
            s.items.len()
        }
        Err(e) => {
            assert!(!e.to_string().is_empty());
            0
        }
    }
}
#[test]
fn thousands_of_damaged_models_are_read_or_refused() {
    let s = scene();
    let (axml, chna) = write(&s).unwrap();
    let mut d = Dice(0x9e3779b97f4a7c15);
    let words = [
        "-1",
        "1e308",
        "-1e308",
        "NaN",
        "inf",
        "0",
        "",
        "<",
        ">",
        "&",
        "\"",
        "99999999999999999999",
        "AO_1001",
        "AO_1003",
        "AP_00010003",
        "AC_00010001",
        "AC_00031003",
        "00:00:00.00001S48000",
        "99:59:59.99999",
        "ATU_00000000",
        "ATU_00000001",
        "X",
        "coordinate",
        "é",
        "</audioObject>",
        "audioObjectIDRef",
        "0001",
        "0004",
        "dB",
    ];
    let mut some = [0; 2];
    for _ in 0..3000 {
        let (mut x, mut c) = (axml.clone(), chna.clone());
        for _ in 0..1 + d.below(4) {
            let mut at = || {
                let i = d.below(x.len());
                (i..=x.len()).find(|i| x.is_char_boundary(*i)).unwrap()
            };
            let (a, b) = (at(), at());
            match d.below(8) {
                0 => x.truncate(a),
                1 => x.insert_str(a, words[d.below(words.len())]),
                // a value for another one
                2..=4 => {
                    let ends = |c: char| matches!(c, '"' | '>' | '<');
                    let from = x[..a].rfind(ends).map_or(0, |i| i + 1);
                    let to = x[from..].find(ends).map_or(x.len(), |i| i + from);
                    x.replace_range(from..to, words[d.below(words.len())]);
                }
                // a piece that is missing, or there twice
                5 if b > a && b - a < 2000 => x.replace_range(a..b, ""),
                5 => x.insert_str(b, &axml[axml.len() / 2..][..500]),
                6 => c[d.below(chna.len())] = d.below(256) as u8,
                _ => c.truncate(d.below(chna.len())),
            }
            if x.is_empty() || c.len() < chna.len() {
                break;
            }
        }
        let n = sound(&x, &c, 16, s.frames);
        some[(n > 0) as usize] += 1;
    }
    // (both ways are taken often)
    assert!(some[0] > 300 && some[1] > 300, "{some:?}");
}
#[test]
fn thousands_of_damaged_files_are_read_or_refused() {
    let s =
        Scene { frames: 50, rate: RATE, items: vec![bed("b", 50, vec![0, 1], Speaker::layout("0+2+0").unwrap())], ..Default::default() };
    let t = Temp::new("damaged", &riff(&[chunk("JUNK", &[0; 28]), fmt(2, 16), chunk("data", &[1; 200])]));
    attach(&t.0, &s).unwrap();
    let good = std::fs::read(&t.0).unwrap();
    let (mut d, mut accepted) = (Dice(77), 0);
    for _ in 0..600 {
        let mut b = good.clone();
        for _ in 0..1 + d.below(3) {
            let i = d.below(120);
            b[i] = [0, 1, 0x7f, 0xff, d.below(256) as u8][d.below(5)];
        }
        if d.below(4) == 0 {
            b.truncate(d.below(good.len()));
        }
        std::fs::write(&t.0, &b).unwrap();
        let _ = read_file(&t.0);
        // what is accepted has its sound where it was
        if attach(&t.0, &s).is_ok() {
            accepted += 1;
            let f = read_file(&t.0).unwrap();
            assert_eq!(f.scene.as_ref(), Some(&s));
            let after = std::fs::read(&t.0).unwrap();
            let r = f.format.offset as usize..(f.format.offset + f.format.len) as usize;
            assert!(after[r.clone()] == b[r]);
        }
    }
    assert!((100..500).contains(&accepted), "{accepted}");
}
fn soon(what: &str, f: impl FnOnce()) {
    let at = Instant::now();
    f();
    assert!(at.elapsed() < Duration::from_secs(5), "{what}: {:?}", at.elapsed());
}
fn object_with(id: usize, inner: &str) -> String {
    format!("<audioObject audioObjectID='AO_{id:04x}' audioObjectName='o{id}'>{inner}</audioObject>")
}
fn inner(id: usize) -> String {
    format!("<audioObjectIDRef>AO_{id:04x}</audioObjectIDRef>")
}
#[test]
fn objects_and_packs_that_have_themselves_end() {
    let track = "<audioTrackUIDRef>ATU_00000001</audioTrackUIDRef><audioPackFormatIDRef>AP_00011001</audioPackFormatIDRef>";
    let packs = "<audioPackFormat audioPackFormatID='AP_00011001'><audioPackFormatIDRef>AP_00011002</audioPackFormatIDRef></audioPackFormat>\
        <audioPackFormat audioPackFormatID='AP_00011002'><audioPackFormatIDRef>AP_00011001</audioPackFormatIDRef></audioPackFormat>";
    let list = [&b"\x01\0\x01\0\x01\0ATU_00000001AC_00010003_00AP_00011001"[..], b"\0"].concat();
    let axml = format!(
        "<x><audioContent><audioObjectIDRef>AO_0001</audioObjectIDRef></audioContent>{packs}{}{}</x>",
        object_with(1, &(track.to_string() + &inner(2))),
        object_with(2, &inner(1))
    );
    let (s, notes) = read(&axml, &list, RATE, 1, 10).unwrap();
    assert_eq!(notes, ["\"o1\" is inside of itself: that is left out"]);
    assert_eq!(s.items, [bed("o1", 10, vec![0], speakers(&["M+000"]))]);
    // twenty objects have the next one twice: a million ways (not more, so that the test ends whatever becomes of the reader)
    soon("doubled", || {
        let many: String = (1..300).map(|i| object_with(i, &inner(i + 1).repeat(if i < 20 { 2 } else { 1 }))).collect();
        let (_, notes) = read(&format!("<x><audioContent>{}</audioContent>{many}</x>", inner(1)), &list, RATE, 1, 10).unwrap();
        assert!(notes.iter().any(|n| n.contains("more than 32 deep")), "{notes:?}");
        assert!(notes.contains(&"\"o2\" is named more than once and heard once".to_string()), "{notes:?}");
    });
}
#[test]
fn small_files_that_ask_for_much_get_little() {
    soon("deep", || {
        let e = read(&"<a>".repeat(1_000_000), &[], RATE, 1, 10).unwrap_err().to_string();
        assert!(e.contains("deep"), "{e}");
    });
    // one channel with many places, in many objects (200 MB of them, no more, where nothing stops it)
    soon("shared", || {
        let blocks = "<audioBlockFormat/>".repeat(50_000);
        let objects: String = (0x1001..0x1001 + 40).map(|i| object_with(i, "<audioTrackUIDRef>ATU_00000001</audioTrackUIDRef>")).collect();
        let axml = format!("<x>{objects}<audioChannelFormat audioChannelFormatID='AC_00031001'>{blocks}</audioChannelFormat></x>");
        let list = [&b"\x01\0\x01\0\x01\0ATU_00000001AC_00031001_00"[..], &[0; 12]].concat();
        let e = read(&axml, &list, RATE, 1, 10).unwrap_err().to_string();
        assert!(e.contains("share one channel"), "{e}");
    });
    // one object with many tracks, and a list of many beds
    soon("tracks", || {
        let axml = format!("<x>{}</x>", object_with(0x1001, &"<audioTrackUIDRef>ATU_00000001</audioTrackUIDRef>".repeat(300_000)));
        let list = [&b"\x01\0\x01\0\x01\0ATU_00000001AC_00010003_00"[..], &[0; 12]].concat();
        let (_, notes) = read(&axml, &list, RATE, 1, 10).unwrap();
        assert_eq!(notes, ["\"o4097\" has more than 256 channels: the others are left out"]);
        let rows: Vec<u8> = (0..60_000).flat_map(|i| format!("\x01\0ATU_{i:08x}AC_00010003_00AP_{i:08x}\0").into_bytes()).collect();
        let (s, notes) = read("", &[&60_000u16.to_le_bytes().repeat(2), &rows[..]].concat(), RATE, 1, 10).unwrap();
        assert_eq!((s.items.len(), notes.len()), (256, 1));
    });
    // wrong counts are said
    let (_, notes) = read("", b"\xff\xff\xff\xff\x09\0ATU_00000001AT_00010001_01AP_00010002\0\x01", RATE, 2, 10).unwrap();
    assert_eq!(
        notes,
        [
            "the list of channels (chna) names channel 9, the file has 2",
            "the list of channels (chna) says that it has 65535 entries, it has 1"
        ]
    );
}
