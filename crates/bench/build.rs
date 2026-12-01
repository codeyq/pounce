//! What this binary contains: the commit and a hash of every source of the tree it is built from, compiled in.
//!
//! Cargo takes a unit as fresh by the times of its files. Two trees that share a target folder can therefore hand each other their units (files
//! that `git archive` wrote carry the time of the commit, which is older than the units): a benchmark then measures code that is not in its tree.
//! A folder of units belongs to one tree, and sources that changed must be newer than the units; both are checked here, the build fails otherwise.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    // always: what is checked is not only what cargo watches
    println!("cargo:rerun-if-changed=.always");
    let root = Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../..").canonicalize().unwrap();
    let crates = crates(&root);
    let tree = crates.iter().fold(FNV, |h, (name, c)| fnv(&c.hash.to_le_bytes(), fnv(name.as_bytes(), h)));
    let git = |a: &[&str]| Command::new("git").arg("-C").arg(&root).args(a).output().ok().filter(|o| o.status.success());
    let text = |o: Option<std::process::Output>| o.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let commit = text(git(&["rev-parse", "--short=10", "HEAD"]))
        .filter(|_| git(&["rev-parse", "--show-toplevel"]).is_some_and(|o| same_root(&o.stdout, &root)));
    let dirty = text(git(&["status", "--porcelain", "--", "crates", "Cargo.toml"])).is_some_and(|s| !s.is_empty());
    println!("cargo:rustc-env=PN_TREE={tree:016x}");
    println!(
        "cargo:rustc-env=PN_COMMIT={}{}",
        commit.as_deref().unwrap_or("no repository"),
        if commit.is_some() && dirty { "+changes" } else { "" }
    );
    println!("cargo:rustc-env=PN_ROOT={}", root.display());
    if let Err(e) = owns(&root, &crates) {
        // an error of the build script, not a panic: the text is what matters
        eprintln!("\n{e}\n");
        println!("cargo::error={}", e.replace('\n', " "));
        std::process::exit(1)
    }
}
/// `git` finds the repository around a tree that only lies inside one (an archive below target/): its commit is not that of the tree.
fn same_root(out: &[u8], root: &Path) -> bool {
    Path::new(String::from_utf8_lossy(out).trim()).canonicalize().is_ok_and(|p| p == root)
}
struct Source {
    hash: u64,
    /// Time of its newest file, in seconds.
    newest: u64,
}
fn crates(root: &Path) -> BTreeMap<String, Source> {
    let mut out = BTreeMap::new();
    for e in std::fs::read_dir(root.join("crates")).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name != "e2e" && e.path().is_dir() {
            let mut files = vec![];
            walk(&e.path().join("src"), &mut files);
            files.extend([e.path().join("Cargo.toml"), e.path().join("build.rs")]);
            files.sort();
            let mut s = Source { hash: FNV, newest: 0 };
            for f in files.iter().filter(|f| f.is_file()) {
                s.hash = fnv(f.strip_prefix(root).unwrap_or(f).as_os_str().as_encoded_bytes(), s.hash);
                s.hash = fnv(&std::fs::read(f).unwrap_or_default(), s.hash);
                let m = std::fs::metadata(f).and_then(|m| m.modified()).ok().and_then(|m| m.duration_since(UNIX_EPOCH).ok());
                s.newest = s.newest.max(m.map_or(0, |d| d.as_secs()));
            }
            out.insert(name, s);
        }
    }
    out.insert("workspace".into(), Source { hash: fnv(&std::fs::read(root.join("Cargo.toml")).unwrap_or_default(), FNV), newest: 0 });
    out
}
fn walk(d: &Path, out: &mut Vec<PathBuf>) {
    for p in std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()) {
        if p.is_dir() {
            walk(&p, out)
        } else if matches!(p.extension().and_then(|e| e.to_str()), Some("rs" | "metal")) {
            out.push(p)
        }
    }
}
const FNV: u64 = 0xcbf2_9ce4_8422_2325;
fn fnv(b: &[u8], h: u64) -> u64 {
    b.iter().fold(h, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3))
}
/// Where cargo keeps the units of this build: the folder of the profile (target/debug), two trees that share it share their units. It is the
/// parent of the last `build` in the path of the script's output; looking for the target folder from outside would find the one of another tree
/// that this one lies in (target/wt/NAME lies in the target folder of the main tree).
fn units(out: &Path) -> Option<&Path> {
    out.ancestors().find(|p| p.file_name().is_some_and(|n| n == "build"))?.parent()
}
/// The units are those of this tree, and no crate has changed without its files being newer than what was built of it. A folder without a record
/// is new to this: it becomes the folder of this tree.
fn owns(root: &Path, crates: &BTreeMap<String, Source>) -> Result<(), String> {
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let Some(units) = units(&out) else { return Ok(()) };
    let note = units.join(".pn-bench-tree");
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut built: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    if let Ok(old) = std::fs::read_to_string(&note) {
        let mut lines = old.lines();
        let of = lines.next().unwrap_or_default();
        if of != root.display().to_string() {
            return Err(format!(
                "The units in {} are those of another tree ({of}): cargo may take them for the ones of {}. Build in a folder of its own \
                 (tools/perf/build-bench, or CARGO_TARGET_DIR), or touch every source of this tree and remove {}.",
                units.display(),
                root.display(),
                note.display()
            ));
        }
        for l in lines {
            let mut w = l.split(' ');
            if let (Some(n), Some(h), Some(t)) = (w.next(), w.next(), w.next()) {
                built.insert(n.into(), (u64::from_str_radix(h, 16).unwrap_or(0), t.parse().unwrap_or(0)));
            }
        }
        for (name, s) in crates {
            if let Some((h, t)) = built.get(name) {
                if *h != s.hash && s.newest > 0 && s.newest + 1 < *t {
                    return Err(format!(
                        "The sources of crates/{name} differ from what this folder was last built of, but their files are older than that build: cargo \
                         takes the old unit for fresh. Touch them (find crates/{name} -name '*.rs' -o -name '*.metal' | xargs touch)."
                    ));
                }
            }
        }
    }
    let mut text = format!("{}\n", root.display());
    for (name, s) in crates {
        // a crate that is the same keeps the time of its first build
        let t = built.get(name).filter(|b| b.0 == s.hash).map_or(now, |b| b.1);
        text += &format!("{name} {:016x} {t}\n", s.hash);
    }
    std::fs::write(&note, text).map_err(|e| format!("{}: {e}", note.display()))
}
