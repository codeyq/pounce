//! What goes along with a film is what the film says it is. A film may have been written by somebody else, who can call any file of this Mac a recording, a LUT or a picture in
//! it: whatever takes files of a film to another place (a package, a hand-off, an archive, copies of its media, a movie for a review) has each of them looked at here, by what is
//! in it, before a byte of it is copied. What is something else stays where it is, and is said.
use pn_base::*;
use pn_model::{Decode, MediaItem, Pictures};
use std::path::Path;

/// What a file is said to be.
#[derive(Copy, Clone)]
pub enum Is<'a> {
    /// A recording, a still or a sound of the pool.
    Recording(&'a MediaItem),
    /// The small copy of one.
    Proxy,
    /// What a camera wrote beside a recording that was looked at.
    Beside,
    /// A film that was rendered.
    Movie,
    Picture,
    Deep,
    Sound,
    Lut,
    Config,
    Model,
    /// What a model that was looked at names (its reader finds it in the folder of the model, and nowhere else): a picture on it, or a part of it.
    OfModel,
    /// Pounce's own: analyses, templates of graphics.
    Own,
}
/// Endings of what lies beside a model and has no beginning of its own: numbers, materials, layers.
const PARTS: [&str; 8] = ["bin", "mtl", "mtlx", "usd", "usda", "usdc", "usdz", "abc"];
/// As much of a file as its kind is told by.
const HEAD: usize = 4096;
/// The file `f` is what it is said to be; else what it is.
pub fn at(is: Is, f: &Path) -> Result<()> {
    if matches!(is, Is::Own) {
        return Ok(());
    }
    if matches!(is, Is::Beside) {
        // (its name is all that it is known by: a link leads to a file of another name)
        let plain = std::fs::symlink_metadata(f).map_err(|e| anyhow!("{}", crate::walk::why(&e)))?.is_file();
        ensure!(plain, "it is a link to another file: it stays where it is");
        return Ok(());
    }
    // (of what cannot be read nothing can be copied: whoever copies says so, as of every file)
    let Ok(h) = pn_base::bounded::head(f, HEAD) else { return Ok(()) };
    let len = std::fs::metadata(f).map_or(0, |m| m.len());
    let probed = |d: &Decode| pn_gpu::autorelease(|| pn_media::probe_as(f, d));
    let paper = h.starts_with(b"%PDF");
    let called = || !paper && called(&h, f);
    let (what, right) = match is {
        Is::Recording(m) => {
            // (each picture of a sequence by itself: that it has others beside it says nothing of it.
            // What is in a file that they do not have nobody can say: one that is the very file that the film knows is what it says. Papers are pictures only so)
            let known = || m.imported().fingerprint != 0 && pn_media::fingerprint(f).is_ok_and(|x| x == m.imported().fingerprint);
            ("a recording", moving(&h, len) || picture(&h, len) || sound(&h) || known() || called() && probed(&Decode { pictures: Pictures::One, ..m.source() }).is_ok())
        }
        Is::Proxy => ("a proxy", moving(&h, len) || called() && probed(&Default::default()).is_ok()),
        Is::Movie => ("a movie", (moving(&h, len) || called()) && probed(&Default::default()).is_ok_and(|i| i.has_video() && !i.is_still())),
        Is::Picture => ("a picture", picture(&h, len) || !paper && pn_media::is_image(f) && probed(&Default::default()).is_ok()),
        Is::Deep => ("a deep picture", h.starts_with(&EXR)),
        Is::Sound => ("a sound", (sound(&h) || moving(&h, len) || called()) && probed(&Default::default()).is_ok_and(|i| !i.audio.is_empty())),
        Is::Lut => ("a LUT", pn_color::Lut::load(f).is_ok() || of_ocio(f)),
        Is::Config => ("a configuration of OpenColorIO", pn_color::ocio::Config::open(&f.to_string_lossy()).is_ok()),
        Is::Model => ("a model", pn_render::three::assets::load(f).is_ok()),
        Is::OfModel => ("a part of a model", PARTS.contains(&file_ext(&f.to_string_lossy()).as_str()) || picture(&h, len) || !paper && pn_media::is_image(f) && probed(&Default::default()).is_ok()),
        Is::Beside | Is::Own => return Ok(()),
    };
    ensure!(right, "it is not {what}, as the film says, but {}: it stays where it is", named(&h, len));
    Ok(())
}
/// Called as recordings, sounds and pictures are, the file itself at the end of every link. What does not begin as one of them is asked of macOS, which hears sound in much that is none (every
/// other text in UTF-16, lists of terminals, firmware): that is asked only of these.
fn called(h: &[u8], f: &Path) -> bool {
    const MORE: [&str; 22] = ["3g2", "amr", "ari", "arx", "crm", "dif", "dv", "hdr", "m1v", "m2p", "m2v", "mod", "mp2", "ogv", "pgm", "ppm", "qt", "snd", "tod", "vob", "w64", "y4m"];
    let end = file_ext(&std::fs::canonicalize(f).unwrap_or_else(|_| f.into()).to_string_lossy());
    let (video, sound, image) = (crate::import::VIDEO_EXT, crate::import::AUDIO_EXT, crate::import::IMAGE_EXT);
    !h.starts_with(&[0xff, 0xfe]) && [video, sound, image, &MORE].iter().any(|l| l.contains(&&*end))
}
/// A table or a correction that OpenColorIO reads and nothing else does.
fn of_ocio(f: &Path) -> bool {
    const ALONE: &str = "ocio_profile_version: 2\nroles:\n  default: raw\ncolorspaces:\n  - !<ColorSpace>\n    name: raw\n";
    let (Some(dir), Some(name)) = (f.parent(), f.file_name()) else { return false };
    pn_color::ocio::Config::parse(ALONE, dir).is_ok_and(|c| c.file(&name.to_string_lossy(), "", "linear", true).is_ok())
}
/// Movies and sound in the containers of movies, by how they begin.
fn moving(h: &[u8], len: u64) -> bool {
    const BOXES: [&[u8; 4]; 9] = [b"ftyp", b"moov", b"mdat", b"wide", b"free", b"skip", b"pnot", b"styp", b"moof"];
    // (a box says how long it is: words that a text begins with do not)
    let boxed = h.get(..8).is_some_and(|b| {
        let n = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as u64;
        BOXES.iter().any(|k| b[4..8] == k[..]) && (n < 2 || (8..=len).contains(&n))
    });
    let riff = h.starts_with(b"RIFF") && h.get(8..12) == Some(b"AVI ");
    // Matroska, MXF, a program stream; R3D and ARRIRAW, which have decoders elsewhere
    boxed || riff || [&[0x1a, 0x45, 0xdf, 0xa3][..], &[6, 14, 0x2b, 0x34], &[0, 0, 1, 0xba]].iter().any(|m| h.starts_with(m)) || h.get(4..7) == Some(b"RED") && h[..2] == [0, 0] || h.starts_with(b"ARRI\x78\x56\x34\x12")
}
fn sound(h: &[u8]) -> bool {
    let kind = h.get(8..12).unwrap_or_default();
    let riff = [&b"RIFF"[..], b"RF64", b"BW64"].iter().any(|m| h.starts_with(m)) && kind == b"WAVE";
    riff || h.starts_with(b"FORM") && (kind == b"AIFF" || kind == b"AIFC") || [&b"caff"[..], b"OggS", b"fLaC", b"ID3"].iter().any(|m| h.starts_with(m))
}
const EXR: [u8; 4] = [0x76, 0x2f, 0x31, 1];
fn picture(h: &[u8], len: u64) -> bool {
    let starts: [&[u8]; 24] = [
        b"\x89PNG\r\n\x1a\n", &[0xff, 0xd8, 0xff], b"GIF87a", b"GIF89a", b"II*\0", b"MM\0*", b"II+\0", b"MM\0+", b"8BPS", &EXR, b"SDPX", b"XPDS", &[0x80, 0x2a, 0x5f, 0xd7], &[0xd7, 0x5f, 0x2a, 0x80], &[0xff, 0x0a],
        b"\0\0\0\x0cJXL ", b"\0\0\0\x0cjP  ", &[0xff, 0x4f, 0xff, 0x51], b"#?RADIANCE", b"#?RGBE", b"FUJIFILMCCD-RAW", b"IIRO", b"IIRS", b"IIU\0",
    ];
    let bmp = h.starts_with(b"BM") && h.get(2..6).is_some_and(|n| u32::from_le_bytes([n[0], n[1], n[2], n[3]]) as u64 == len);
    let webp = h.starts_with(b"RIFF") && h.get(8..12) == Some(b"WEBP");
    let boxed = h.get(4..8) == Some(b"ftyp") && h.get(8..12).is_some_and(|b| [b"heic", b"heix", b"hevc", b"heim", b"mif1", b"msf1", b"avif", b"avis", b"crx ", b"jxl "].iter().any(|k| b == &k[..]));
    bmp || webp || boxed || starts.iter().any(|s| h.starts_with(s))
}
/// What a file is, in a few words.
fn named(h: &[u8], len: u64) -> &'static str {
    let starts = |m: &[u8]| h.starts_with(m);
    match () {
        _ if h.is_empty() => "an empty file",
        _ if starts(b"-----BEGIN") => "a key or a certificate",
        _ if starts(b"%PDF") => "a PDF document",
        _ if starts(b"PK\x03\x04") => "an archive or a document (zip)",
        _ if starts(b"SQLite format 3") => "a database",
        _ if starts(b"#!") => "a script",
        _ if [[0xcf, 0xfa, 0xed, 0xfe], [0xca, 0xfe, 0xba, 0xbe], [0xca, 0xfe, 0xba, 0xbf]].iter().any(|m| starts(m)) => "a program",
        _ if moving(h, len) || sound(h) => "a recording",
        _ if picture(h, len) => "a picture",
        // (the last letter may be cut)
        _ if !h.contains(&0) && std::str::from_utf8(h).map_or_else(|e| e.valid_up_to() + 4 > h.len(), |_| true) => "a text",
        _ => "a file of another kind",
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// How files begin that are pictures, sounds and movies, and how texts do that begin nearly so.
    #[test]
    fn kinds_are_told_by_how_files_begin() {
        let boxed = |n: u32, k: &[u8]| [&n.to_be_bytes()[..], k, &[0; 16]].concat();
        assert!(moving(&boxed(24, b"ftyp"), 1000) && moving(&boxed(1, b"mdat"), 1000) && moving(&boxed(0, b"mdat"), 1000));
        // a box that is longer than the file, a text that has the word in that place
        assert!(!moving(&boxed(2000, b"ftyp"), 1000));
        for t in ["The free passwords", "Let skip him: ", "far wide and deep", "ID 3", "BMW: 1234", "II. Chapter", "RIFFRAFF", "FORMULA 1 AIFF"] {
            assert!(!moving(t.as_bytes(), t.len() as u64) && !picture(t.as_bytes(), t.len() as u64) && !sound(t.as_bytes()), "{t}");
            assert_eq!(named(t.as_bytes(), t.len() as u64), "a text", "{t}");
        }
        assert_eq!(named("长".repeat(2000).as_bytes().get(..HEAD).unwrap(), 6000), "a text");
        assert_eq!(named(&[1, 0, 2, 0xff], 4), "a file of another kind");
    }
    /// Texts in UTF-16, which macOS takes for MPEG sound as often as not, are no recordings: under their own endings, by a link that is called as a recording is, and under its ending.
    #[test]
    fn no_text_is_a_recording() {
        let d = std::env::temp_dir().join(format!("pounce-looked-texts-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let m = MediaItem::default();
        let mut bad = vec![];
        for c in ('!'..='~').step_by(5).chain(['密', '我', 'Ä', 'П']) {
            for long in [2, 200] {
                let t: Vec<u8> = [0xff, 0xfe].into_iter().chain(format!("{c}ccount: a secret\r\n").repeat(long).encode_utf16().flat_map(u16::to_le_bytes)).collect();
                let (text, link, sound) = (d.join(format!("{}-{long}.txt", c as u32)), d.join(format!("{}-{long}.mp2", c as u32)), d.join(format!("{}-{long}.mp3", c as u32)));
                std::fs::write(&text, &t).unwrap();
                std::fs::write(&sound, &t).unwrap();
                std::os::unix::fs::symlink(&text, &link).unwrap();
                for f in [&text, &link, &sound] {
                    for is in [Is::Recording(&m), Is::Proxy, Is::Sound, Is::Movie] {
                        if at(is, f).is_ok() {
                            bad.push(f.display().to_string())
                        }
                    }
                }
            }
        }
        std::fs::remove_dir_all(&d).unwrap();
        assert!(bad.is_empty(), "{}: {}", bad.len(), bad.join(" "));
    }
}
