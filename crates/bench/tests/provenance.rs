//! The build script says which code a benchmark contains and refuses units of another tree: small workspaces with the real script, built by cargo.
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

/// A folder of its own for a test; nothing above it has a say in how cargo builds there, except the compiler wrapper of the repository.
fn scratch(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("provenance-{name}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn write(p: PathBuf, s: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, s).unwrap()
}
/// A tree with the benchmark and one crate it depends on.
fn tree(d: &Path, gpu: &str) {
    write(d.join("Cargo.toml"), "[workspace]\nresolver = \"2\"\nmembers = [\"crates/*\"]\n");
    write(d.join("crates/gpu/Cargo.toml"), "[package]\nname = \"pn-gpu\"\nversion = \"0.1.0\"\nedition = \"2021\"\n");
    write(d.join("crates/gpu/src/lib.rs"), &format!("pub fn which() -> &'static str {{ {gpu:?} }}\n"));
    write(
        d.join("crates/bench/Cargo.toml"),
        "[package]\nname = \"pn-bench\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\npn-gpu = { path = \"../gpu\" }\n",
    );
    write(d.join("crates/bench/build.rs"), include_str!("../build.rs"));
    write(d.join("crates/bench/src/main.rs"), "fn main() { println!(\"{} {}\", pn_gpu::which(), env!(\"PN_TREE\")) }\n");
}
struct Built {
    ok: bool,
    text: String,
}
/// Builds (or runs) the benchmark of a tree; `target`: where, None = the folder of the tree itself.
fn cargo(tree: &Path, target: Option<&Path>, run: bool) -> Built {
    let mut c = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    c.current_dir(tree).args([if run { "run" } else { "build" }, "-q", "--offline", "-p", "pn-bench"]);
    for k in ["CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_MANIFEST_DIR", "OUT_DIR"] {
        c.env_remove(k);
    }
    if let Some(t) = target {
        c.env("CARGO_TARGET_DIR", t);
    }
    let o = c.output().expect("cargo runs");
    Built { ok: o.status.success(), text: format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)) }
}
/// Every file below `d` gets this age, as `git archive` leaves them.
fn age(d: &Path, secs: u64) {
    for e in std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()) {
        if e.is_dir() {
            age(&e, secs)
        } else {
            std::fs::File::options().write(true).open(&e).unwrap().set_modified(SystemTime::now() - Duration::from_secs(secs)).unwrap()
        }
    }
}
fn copy(from: &Path, to: &Path) {
    assert!(Command::new("cp").arg("-Rp").arg(from).arg(to).status().unwrap().success())
}

#[test]
fn a_tree_whose_target_folder_was_there_before_cargo_builds() {
    let d = scratch("pre-existing");
    // the main tree, and a work tree inside its target folder, whose own target folder has only links in it and no tag of cargo
    let (main, wt) = (d.join("main"), d.join("main/target/trees/a"));
    tree(&main, "main");
    assert!(cargo(&main, None, false).ok);
    assert!(main.join("target/CACHEDIR.TAG").exists(), "cargo tags the main tree's target folder");
    tree(&wt, "work tree");
    std::fs::create_dir_all(wt.join("target/scratch")).unwrap();
    std::fs::create_dir_all(wt.join("target/tools")).unwrap();
    let r = cargo(&wt, None, true);
    assert!(r.ok && r.text.starts_with("work tree "), "{}", r.text);
    // and neither has touched the other's record
    for (tree, name) in [(&main, "main"), (&wt, "work tree")] {
        let r = cargo(tree, None, true);
        assert!(r.ok && r.text.starts_with(name), "{}", r.text);
    }
}
#[test]
fn a_folder_of_its_own_and_a_cold_one_become_this_trees() {
    let d = scratch("own");
    tree(&d.join("t"), "t");
    // one for an agent of the main tree, named by the environment; then the ordinary one of the same tree
    for target in [Some(d.join("target/agent-x")), None, Some(d.join("target/agent-x"))] {
        let r = cargo(&d.join("t"), target.as_deref(), true);
        assert!(r.ok && r.text.starts_with("t "), "{}", r.text);
    }
    let note = std::fs::read_to_string(d.join("target/agent-x/debug/.pn-bench-tree")).unwrap();
    assert_eq!(note.lines().next(), d.join("t").to_str());
}
#[test]
fn units_of_another_tree_are_refused() {
    let d = scratch("another");
    let (a, b) = (d.join("a"), d.join("b"));
    tree(&a, "a");
    tree(&b, "b");
    let shared = d.join("shared");
    assert!(cargo(&a, Some(&shared), false).ok);
    let r = cargo(&b, Some(&shared), false);
    assert!(!r.ok && r.text.contains("are those of another tree"), "{}", r.text);
    // a folder that was copied from the other tree is refused too, and says whose it is
    assert!(cargo(&a, None, false).ok);
    copy(&a.join("target"), &b.join("target"));
    let r = cargo(&b, None, false);
    assert!(!r.ok && r.text.contains("are those of another tree") && r.text.contains(a.to_str().unwrap()), "{}", r.text);
    // a copy of a folder of the same tree, as an agent's is seeded, is accepted
    copy(&a.join("target"), &d.join("seeded"));
    let r = cargo(&a, Some(&d.join("seeded")), true);
    assert!(r.ok && r.text.starts_with("a "), "{}", r.text);
}
#[test]
fn sources_that_changed_but_are_older_than_the_last_build_are_refused() {
    let d = scratch("older");
    let t = d.join("t");
    tree(&t, "old");
    assert!(cargo(&t, None, true).text.starts_with("old "));
    // what `git archive` of another commit leaves: other content, files older than the units
    std::thread::sleep(Duration::from_millis(1100));
    write(t.join("crates/gpu/src/lib.rs"), "pub fn which() -> &'static str { \"new\" }\n");
    age(&t.join("crates"), 3600);
    let r = cargo(&t, None, false);
    assert!(!r.ok && r.text.contains("older than that build"), "{}", r.text);
    // touched, it is built of the new sources, and it says so
    age(&t.join("crates"), 0);
    let r = cargo(&t, None, true);
    assert!(r.ok && r.text.starts_with("new "), "{}", r.text);
    // a change that is as new as it should be needs nothing
    write(t.join("crates/gpu/src/lib.rs"), "pub fn which() -> &'static str { \"newer\" }\n");
    let r = cargo(&t, None, true);
    assert!(r.ok && r.text.starts_with("newer "), "{}", r.text);
}
#[test]
fn the_hash_is_of_the_sources_and_not_of_the_folder() {
    let d = scratch("hash");
    let said = |name: &str, gpu: &str| {
        tree(&d.join(name), gpu);
        let r = cargo(&d.join(name), None, true);
        assert!(r.ok, "{}", r.text);
        r.text.split_whitespace().nth(1).unwrap().to_string()
    };
    let (a, b, c) = (said("a", "same"), said("b", "same"), said("c", "other"));
    assert_eq!(a, b, "the same sources in another folder");
    assert_ne!(a, c, "other sources");
}
