//! The plug-ins of the tests of capture cards, built here with clang into a folder of their own: `Sim` (sim.c), `Old` (another interface), `None` (a library that is no plug-in), `Text`; and put
//! where Pounce looks for them.
#![allow(dead_code)]
use std::path::{Path, PathBuf};
use std::process::Command;

/// Copies them into the folder of the library (of the home that a test has). None is allowed by that.
pub fn put() {
    std::fs::create_dir_all(pn_media::card::folder()).unwrap();
    for f in FILES {
        std::fs::copy(folder().join(f), pn_media::card::folder().join(f)).unwrap();
    }
}
pub const FILES: [&str; 4] = ["None.dylib", "Old.dylib", "Sim.dylib", "Text.dylib"];
fn folder() -> &'static Path {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("../media/tests/card");
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("b-probe-cards-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let empty = dir.join("none.c");
        std::fs::write(&empty, "int nothing(void) { return 1; }\n").unwrap();
        for (name, src, more) in [("Sim", here.join("sim.c"), vec![]), ("Old", here.join("sim.c"), vec!["-DOLD"]), ("None", empty, vec![])] {
            let o = Command::new("xcrun").args(["clang", "-dynamiclib", "-O1", "-Wall", "-Werror", "-o"]).arg(dir.join(format!("{name}.dylib"))).args(more).arg(src).output().unwrap();
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        }
        std::fs::write(dir.join("Text.dylib"), "hello").unwrap();
        dir
    })
}
