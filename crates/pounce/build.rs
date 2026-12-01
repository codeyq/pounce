//! The commit that this binary is built from, for `app_info topic=server`.
use std::path::Path;
use std::process::Command;

fn main() {
    let root = Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    let git = |a: &[&str]| {
        let o = Command::new("git").arg("-C").arg(&root).args(a).output().ok().filter(|o| o.status.success())?;
        Some(String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    // again when the commit or a source of the product changes; the binary is built anew then anyway
    for f in ["Cargo.toml", "Cargo.lock"] {
        println!("cargo:rerun-if-changed={}", root.join(f).display());
    }
    for e in std::fs::read_dir(root.join("crates")).into_iter().flatten().flatten() {
        let name = e.file_name();
        if name != "e2e" && name != "bench" && e.path().join("src").is_dir() {
            println!("cargo:rerun-if-changed={}", e.path().join("src").display());
        }
    }
    let branch = git(&["symbolic-ref", "-q", "HEAD"]);
    for f in ["HEAD".to_string()].into_iter().chain(branch) {
        if let Some(p) = git(&["rev-parse", "--git-path", &f]) {
            println!("cargo:rerun-if-changed={}", root.join(p).display());
        }
    }
    // a repository around a tree that only lies inside of it is another one
    let own = git(&["rev-parse", "--show-toplevel"]).and_then(|p| Path::new(&p).canonicalize().ok()) == root.canonicalize().ok();
    let commit = git(&["rev-parse", "--short=10", "HEAD"]).filter(|_| own).unwrap_or_default();
    let dirty = git(&["status", "--porcelain", "--", "crates", "Cargo.toml", "Cargo.lock"]).is_some_and(|s| !s.is_empty());
    println!("cargo:rustc-env=PN_COMMIT={commit}{}", if !commit.is_empty() && dirty { "+changes" } else { "" });
}
