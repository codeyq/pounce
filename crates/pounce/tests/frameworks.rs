//! The program links the system libraries it uses and no others: tools/frameworks.txt is the list, tools/frameworks.sh compares (the same
//! script checks a bundle). A crate of Objective-C bindings with too many features brings whole frameworks into every launch.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn tools() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools")
}
fn run(script: &Path) -> Output {
    Command::new(script).arg(env!("CARGO_BIN_EXE_pounce")).output().expect("tools/frameworks.sh")
}
#[test]
fn links_only_what_it_uses() {
    let o = run(&tools().join("frameworks.sh"));
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let linked = String::from_utf8_lossy(&o.stdout);
    for l in ["AppKit", "Metal", "libSystem"] {
        assert!(linked.split_whitespace().any(|x| x == l), "{l} is not in: {linked}");
    }
}
/// The check notices: without one entry of the list it fails and names it.
#[test]
fn what_is_not_in_the_list_is_named() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("frameworks");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(tools().join("frameworks.sh"), dir.join("frameworks.sh")).unwrap();
    let list = std::fs::read_to_string(tools().join("frameworks.txt")).unwrap();
    let short: Vec<&str> = list.lines().filter(|l| !l.starts_with("Metal ")).collect();
    assert_eq!(short.len() + 1, list.lines().count());
    std::fs::write(dir.join("frameworks.txt"), short.join("\n")).unwrap();
    let o = run(&dir.join("frameworks.sh"));
    let said = String::from_utf8_lossy(&o.stderr);
    assert!(!o.status.success() && said.contains("Metal is linked"), "{said}");
    assert!(!said.contains("AppKit"), "{said}");
}
