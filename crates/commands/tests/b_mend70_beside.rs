//! b-mend70: **whatever is read because it lies beside a file of a film goes along with that file.** The sources of everything that reads media are looked through for the ways by which a file leads to another
//! one: each is here, with what it is and how archives and copies have it (`pn_engine::carry::needs`). A reader that begins to look beside its file is red until somebody has thought about it.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The file, how often, and what it leads to.
const WAYS: &[(&str, usize, &str)] = &[
    ("audio/src/vst3/mod.rs", 2, "plug-ins of this Mac: said by name"),
    ("audio/src/vst3/presets.rs", 1, "presets of plug-ins of this Mac"),
    ("color/src/ocio/mod.rs", 1, "tables of a configuration: `needs::behind`"),
    ("demux/src/motion.rs", 1, "the log of turns beside a recording: files::BESIDE (gcsv)"),
    ("demux/src/spans.rs", 4, "pieces of a recording, sound of P2: `needs::files_of`"),
    ("demux/src/vendor.rs", 1, "documents of cameras: files::BESIDE (xml, srt), and those of P2 in the folder CLIP: `needs::recording`"),
    ("media/src/allowed.rs", 3, "helpers of this Mac"),
    ("media/src/imp/audio/mod.rs", 1, "the cache of sounds"),
    ("media/src/imp/audio/store.rs", 3, "the cache of sounds"),
    ("media/src/imp/lottie.rs", 2, "pictures of an animation: `pn_media::pictures_beside`, `needs::files_of`"),
    ("media/src/imp/movie/service.rs", 1, "a test"),
    ("media/src/imp/write/mxf.rs", 1, "written"),
    ("media/src/imp/write/package.rs", 5, "written"),
    ("media/src/imp/write/passes.rs", 1, "written, for as long as it takes"),
    ("media/src/lib.rs", 4, "whether a disk is there; what camera a sidecar is of"),
    ("media/src/ofx/book.rs", 1, "plug-ins of this Mac: said by name"),
    ("media/src/web/ograf.rs", 4, "templates of graphics: `carry::along`"),
    ("render/src/comp/crypto.rs", 1, "when a folder of a run of pictures was changed"),
    ("render/src/comp/disk.rs", 1, "the cache of compositions"),
    ("render/src/identity/files.rs", 1, "the cache of what files hold"),
    ("vision/src/apple/coreml.rs", 1, "networks of this Mac"),
    ("vision/src/mask.rs", 1, "the cache of masks"),
    ("vision/src/nets.rs", 1, "networks of this Mac: said by name"),
    ("vision/src/stabilize.rs", 2, "the cache of measurements"),
    ("vision/src/stabilize/store.rs", 3, "the cache of measurements"),
];
const LEADS: [&str; 4] = [".with_extension(", ".with_file_name(", ".parent()", "read_dir("];
fn sources(d: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()) {
        if e.is_dir() { sources(&e, out) } else if e.extension().is_some_and(|x| x == "rs") { out.push(e) }
    }
}
#[test]
fn every_way_from_a_file_to_another_is_decided_about() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").canonicalize().unwrap();
    let mut found: BTreeMap<String, usize> = BTreeMap::new();
    for c in ["audio", "color", "demux", "image", "media", "render", "vision"] {
        let mut v = vec![];
        sources(&crates.join(c).join("src"), &mut v);
        for f in v.iter().filter(|f| !f.ends_with("tests.rs")) {
            let t = std::fs::read_to_string(f).unwrap();
            // (what stands behind it is a test)
            let t = t.split("#[cfg(test)]\nmod tests").next().unwrap();
            let n: usize = t.lines().filter(|l| !l.trim_start().starts_with("//")).map(|l| LEADS.iter().map(|c| l.matches(c).count()).sum::<usize>()).sum();
            if n > 0 {
                found.insert(f.strip_prefix(&crates).unwrap().to_string_lossy().into_owned(), n);
            }
        }
    }
    let want: BTreeMap<String, usize> = WAYS.iter().map(|w| (w.0.to_string(), w.1)).collect();
    assert_eq!(found, want);
}
