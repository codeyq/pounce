//! b-mend64: DTS that is asked for in a delivery (fmt-dts), DTS behind silence, and libraries of other programs on a card (xchg-proprietary).
mod common;
use common::*;
use serde_json::{Value, json};
use std::path::Path;

fn film(name: &str) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36]}));
    k
}
fn wav_of(data: &[u8]) -> Vec<u8> {
    let mut b = b"RIFF".to_vec();
    b.extend((36 + data.len() as u32).to_le_bytes());
    b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    b.extend(48000u32.to_le_bytes());
    b.extend(192_000u32.to_le_bytes());
    b.extend(b"\x04\0\x10\0data");
    b.extend((data.len() as u32).to_le_bytes());
    b.extend(data);
    b
}
fn wav(f: &Path) {
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(f, wav_of(&[7; 9600])).unwrap()
}
fn text(r: pn_base::Result<Value>) -> String {
    r.map_or_else(|e| format!("{e:#}"), |v| v.to_string())
}
/// However it is asked for: the same kind of answer, which names PCM; in the window's language too. What is only called so is written.
#[test]
fn dts_however_it_is_asked_for() {
    let k = film("bm64-dts");
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
    let f = k.dir.join("a.wav");
    wav(&f);
    let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    k.ok("place", json!({"source": {"media": m}, "mode": "append"}));
    let job = k.ok("render", json!({"op": "add", "path": k.dir.join("dts mix.wav"), "settings": {"kind": "audio_only"}, "start": false}));
    let id = job.to_string().split('"').find(|s| s.starts_with("job:")).unwrap().to_string();
    for a in [
        json!({"op": "add", "path": k.dir.join("X.DTS"), "settings": {"kind": "audio_only"}, "start": false}),
        json!({"op": "add", "path": k.dir.join("x.mov"), "settings": {"audio": "DTS-HD MA"}, "start": false}),
        json!({"op": "add", "path": k.dir.join("x.mov"), "settings": {"audio": "dtshd"}, "start": false}),
        json!({"op": "set", "job": id, "values": {"audio": "dts"}}),
    ] {
        let x = text(k.run("render", a.clone()));
        let told = pn_commands::errors::told("render", &x);
        assert!(told["code"] == "unsupported" && x.contains("PCM") && x.contains("licensed encoder"), "{a}: {told} {x}");
    }
    let x = text(k.run("render", json!({"op": "add", "path": k.dir.join("x.mov"), "settings": {"audio": "nothing of the kind"}, "start": false})));
    assert!(!x.contains("DTS"), "{x}");
}
/// Seconds and a minute of silence before it; a sound after silence, and silence alone, are sound.
#[test]
fn silence_before_sound() {
    let k = film("bm64-silence");
    let mut x = 7u32;
    let mut byte = || {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (x >> 24) as u8
    };
    for (name, silence, begins) in [("a", 0, true), ("b", 192_000 * 3 + 2, true), ("c", 192_000 * 60 + 4, true), ("d", 192_000 * 3, false), ("e", 192_000, false)] {
        let mut d = vec![0u8; silence];
        for _ in 0..if name == "e" { 0 } else { 60 } {
            d.extend(if begins { [0xfe, 0x7f, 0x01, 0x80] } else { [0x11, 0x22, 0x33, 0x44] });
            d.extend((0..2044).map(|_| byte()))
        }
        let p = k.dir.join(format!("{name}.wav"));
        std::fs::write(&p, wav_of(&d)).unwrap();
        let t = text(k.run("media_import", json!({"paths": [p]})));
        assert_eq!((t.contains("sound in DTS"), pn_media::open_audio(&p, 0, 48000).is_ok()), (begins, !begins), "{name}: {t}");
    }
}
/// A card on which a library lies: it is copied as it is, what is beside it comes into the pool, and what to do with the library is said. A copy that brings nothing in is a copy.
#[test]
fn a_library_on_a_card() {
    let k = film("bm64-card");
    let card = k.dir.join("CARD");
    wav(&card.join("a.wav"));
    wav(&card.join("Trip.fcpbundle/2026/Original Media/b.wav"));
    wav(&card.join("Trip.fcpbundle/2026/Render Files/r.wav"));
    let o = k.ok("media_ingest", json!({"paths": [card], "to": k.dir.join("copies")}));
    let names = || k.p().media.values().map(|m| m.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(), ["a.wav"], "{o}");
    let failed: Vec<&Value> = o["failed"].as_array().unwrap().iter().collect();
    assert!(failed.len() == 1 && failed[0]["error"].as_str().unwrap().contains("only Final Cut Pro reads"), "{o}");
    assert!(o["copied"] == 3, "{o}");
    let lib = card.join("Trip.fcpbundle");
    let e = k.no("media_ingest", json!({"paths": [lib], "to": k.dir.join("again")}));
    assert!(e.contains("only Final Cut Pro reads") && !k.dir.join("again").exists(), "{e}");
    let o = k.ok("media_ingest", json!({"paths": [lib], "to": k.dir.join("kept"), "import": false}));
    assert!(o["copied"] == 2 && names() == ["a.wav"], "{o}");
}
