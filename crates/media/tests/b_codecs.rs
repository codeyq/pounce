//! Who decodes what (fmt-media-extensions, fmt-braw): the list says it for every codec, and a recording that nobody here decodes is known for what it is,
//! stays in the project, and says what would help.
#[path = "../../demux/tests/common/bmff.rs"]
mod bmff;
mod common;
use bmff::*;
use pn_media::*;

#[test]
fn the_list_says_who_decodes() {
    common::home();
    let l = decoders();
    let mut names: Vec<&str> = l.iter().map(|d| d.codec).collect();
    names.sort();
    names.dedup();
    assert!(names.len() == l.len() && l.len() >= 16, "{l:?}");
    for d in &l {
        assert!(["hardware", "system", "extension", "Pounce", "none"].contains(&d.by), "{d:?}");
        // an extension is named, nothing else has one; what nobody decodes says what would
        assert_eq!(d.by == "extension", !d.extension.is_empty(), "{d:?}");
        assert_eq!(d.by == "none", d.note.contains("media extension") && d.note.contains("add one"), "{d:?}");
    }
    let by = |c: &str| l.iter().find(|d| d.codec == c).unwrap().by;
    for c in ["H.264", "H.265", "ProRes 422", "ProRes 4444"] {
        assert!(matches!(by(c), "hardware" | "system"), "{c}: {}", by(c));
    }
    for c in ["DNxHD / DNxHR", "AVC-Intra 100"] {
        assert!(matches!(by(c), "Pounce" | "extension" | "system"), "{c}: {}", by(c));
    }
    assert!(matches!(by("DVCPRO HD"), "none" | "extension" | "system"), "{}", by("DVCPRO HD"));
}
/// A movie of a codec that has no decoder here: what it is, how large and how long is known; its pictures are an error of the kind that a decoder would
/// take away, with the words that say so, never a black picture.
#[test]
fn recordings_without_a_decoder_say_what_would_help() {
    common::home();
    let d = common::dir().join("out").join(format!("{}-codecs", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let none: Vec<String> = decoders().into_iter().filter(|d| d.by == "none").map(|d| d.fourcc).collect();
    let mut asked = 0;
    for (entry, codec, w, h) in [(b"brhq", "braw", 4096u16, 2160u16), (b"CFHD", "cineform", 1920, 1080), (b"dvhp", "", 1280, 720)] {
        if !none.contains(&String::from_utf8_lossy(entry).into_owned()) {
            println!("{}: something decodes it here", String::from_utf8_lossy(entry));
            continue;
        }
        let f = d.join(format!("{}.mov", String::from_utf8_lossy(entry)));
        let t = T { w: w as u32, h: h as u32, ..video(visual(entry, w, h, &[]), 24, 1, 48, 64, w as u32, h as u32) };
        std::fs::write(&f, file(b"qt  ", &[0x5a; 4800], &moov(24, 48, &[t], &[]), &[])).unwrap();
        let i = probe(&f).unwrap_or_else(|e| panic!("{codec}: {e:#}"));
        let v = &i.video[0];
        assert_eq!((v.width, v.height, v.frames, v.rate.fps()), (w as u32, h as u32, 48, 24.0), "{v:?}");
        assert!(codec.is_empty() || v.codec == codec, "{v:?}");
        let e = match open_video(&f, 0, OpenOptions::default()) {
            Ok(s) => s.get(0).err().unwrap_or_else(|| panic!("{codec}: a picture came")),
            Err(e) => e,
        };
        assert_eq!(MediaError::of(&e), Some(Fault::Decoder), "{codec}: {e:#}");
        assert!(format!("{e:#}").contains("media extension"), "{codec}: {e:#}");
        asked += 1;
    }
    assert!(asked > 0 || none.is_empty());
    std::fs::remove_dir_all(&d).unwrap();
}
