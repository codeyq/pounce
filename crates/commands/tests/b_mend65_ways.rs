//! Every way by which files are copied as they are: each is decided about. A film may have been written by somebody else, who names whatever file of this Mac they like in it; what a
//! film names is looked at (`pn_engine::carry::looked`) before it is copied to where others have it. A call that is not in this list is red until somebody has thought about it.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The file, how many calls, and whose files they copy.
const WAYS: &[(&str, usize, &str)] = &[
    ("engine/src/carry/folder.rs", 3, "an archive: what `package::prepare` has looked at (what was measured apart: it may go missing); and what lies in an archive that is restored, by its own list"),
    ("engine/src/carry/added.rs", 1, "what people have put into an archive that is restored, out of its folder into the new one; nothing that a link leads to"),
    ("engine/src/carry/package.rs", 2, "a package: what `prepare` has looked at; and analyses of one that came, into the cache"),
    ("engine/src/farm.rs", 2, "templates of graphics, of the library of this Mac; a film that this Mac rendered for others"),
    ("commands/src/files.rs", 1, "what a command made aside"),
    ("commands/src/providers.rs", 1, "the folder that the person puts among the providers"),
    ("commands/src/review_service.rs", 1, "a version for people who see a folder: `review::a_movie`"),
    ("commands/src/scripts/mod.rs", 1, "what a script prints when it is over, into nothing"),
    ("engine/src/tether/mod.rs", 1, "a photograph of a camera, from the library of this Mac into its own folder"),
    ("commands/src/tools/generate.rs", 1, "what a provider made"),
    ("commands/src/tools/manage.rs", 3, "copies of media: looked at"),
    ("commands/src/tools/photo/moved/catalogue.rs", 1, "the catalogue that a call names, aside, to be read"),
    ("commands/src/tools/review.rs", 1, "a movie beside a page: `review::a_movie`"),
    ("commands/src/updates.rs", 1, "the library of this Mac, of the version before"),
    ("interchange/src/aaf/cfb.rs", 1, "sound that was made for the document"),
];
const CALLS: [&str; 7] = ["z.add(", "copy_file(", "fs::copy(", "io::copy(", "clone_of(", "clonefile(", "hard_link("];
fn sources(d: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()) {
        if e.is_dir() { sources(&e, out) } else if e.extension().is_some_and(|x| x == "rs") { out.push(e) }
    }
}
#[test]
fn every_way_that_copies_is_decided_about() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").canonicalize().unwrap();
    let mut found: BTreeMap<String, usize> = BTreeMap::new();
    for c in ["engine", "commands", "interchange", "live", "mcp"] {
        let mut v = vec![];
        sources(&crates.join(c).join("src"), &mut v);
        for f in v.iter().filter(|f| !f.ends_with("tests.rs")) {
            let t = std::fs::read_to_string(f).unwrap();
            // (what stands behind it is a test)
            let t = t.split("#[cfg(test)]\nmod tests").next().unwrap();
            let n = t.lines().filter(|l| !l.trim_start().starts_with("//") && !l.contains("fn copy_file(") && !l.trim_start().starts_with("(\"")).map(|l| CALLS.iter().map(|c| l.matches(c).count()).sum::<usize>()).sum();
            if n > 0 {
                found.insert(f.strip_prefix(&crates).unwrap().to_string_lossy().into_owned(), n);
            }
        }
    }
    let want: BTreeMap<String, usize> = WAYS.iter().map(|w| (w.0.to_string(), w.1)).collect();
    assert_eq!(found, want);
}
