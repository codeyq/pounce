//! A build or a test never uses the folders of the person at this Mac: without POUNCE_HOME it ends with what to set, before anything is made.
//! Every program here has a HOME in the scratch folder: a fault of the guard itself touches nothing else.
use pn_base::*;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn files(d: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        out.push(e.path());
        if e.path().is_dir() {
            out.extend(files(&e.path()))
        }
    }
    out
}
/// Folders of one case: that of the person, one for POUNCE_HOME, one for what is temporary.
struct Place(PathBuf);
impl Place {
    fn new(n: &str) -> Place {
        let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("person").join(format!("{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        ["person", "own", "tmp"].iter().for_each(|x| std::fs::create_dir_all(d.join(x)).unwrap());
        Place(d.canonicalize().unwrap())
    }
    fn run(&self, exe: &Path, what: &str, home: Option<&str>) -> Output {
        let mut c = Command::new(exe);
        c.args(["--exact", "the_child", "--nocapture", "--test-threads", "1"]).env("PN_PERSON", what);
        c.env("HOME", self.0.join("person")).env("TMPDIR", self.0.join("tmp")).env_remove("POUNCE_HOME");
        if let Some(h) = home {
            c.env("POUNCE_HOME", h);
        }
        c.output().unwrap()
    }
    fn persons(&self) -> Vec<PathBuf> {
        files(&self.0.join("person"))
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
/// What a program does with the folders, by name.
const WHAT: [&str; 6] = ["support", "cache", "log", "reports", "own and cache", "own and log"];
/// Started by the tests below, does nothing by itself.
#[test]
fn the_child() {
    let Ok(what) = std::env::var("PN_PERSON") else { return };
    let _own = what.starts_with("own").then(Home::new);
    match what.as_str() {
        "support" | "own" => {
            let d = support_dir();
            std::fs::write(d.join("settings.json"), "{}").unwrap();
        }
        "cache" | "own and cache" => drop(cache::cache_dir()),
        "log" | "own and log" => logi!("person", "a line"),
        "reports" => drop(diag::system_report_dir()),
        x => panic!("{x}"),
    }
    eprintln!("went on");
}
fn said(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}
#[test]
fn without_a_home_of_its_own_a_test_ends_and_makes_nothing() {
    let me = std::env::current_exe().unwrap();
    for what in WHAT {
        // an empty one is none
        for home in [None, Some("")] {
            let p = Place::new(&format!("none-{}", what.replace(' ', "-")));
            let o = p.run(&me, what, home);
            assert_eq!(o.status.code(), Some(person::STOPPED), "{what}: {}", said(&o));
            assert!(said(&o).contains("set POUNCE_HOME to a folder of its own") && said(&o).contains("Nothing was made or changed") && !said(&o).contains("went on"), "{what}: {}", said(&o));
            assert_eq!(p.persons(), Vec::<PathBuf>::new(), "{what}");
        }
    }
}
#[test]
fn with_one_it_works_there_and_nowhere_else() {
    let me = std::env::current_exe().unwrap();
    for what in WHAT {
        let p = Place::new(&format!("one-{}", what.replace(' ', "-")));
        let o = p.run(&me, what, Some(&p.0.join("own").to_string_lossy()));
        assert!(o.status.success() && said(&o).contains("went on"), "{what}: {}", said(&o));
        assert_eq!(p.persons(), Vec::<PathBuf>::new(), "{what}");
        assert!(what == "reports" || !files(&p.0.join("own")).is_empty(), "{what}: it works there");
    }
    // a thread with a home of its own has one
    let p = Place::new("thread");
    let o = p.run(&me, "own", None);
    assert!(o.status.success() && said(&o).contains("went on") && p.persons().is_empty(), "{}", said(&o));
}
/// An application, also one in a folder of Cargo's, and a program somewhere else are the person's: they work as ever.
#[test]
fn an_application_uses_the_folders_of_the_person() {
    let me = std::env::current_exe().unwrap();
    let copy = |to: PathBuf| {
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(&me, &to).unwrap();
        to
    };
    let p = Place::new("app");
    // (a place outside of every build folder, wherever the temporary files of this run are)
    let temp = std::env::temp_dir();
    let temp = if temp.components().any(|c| c.as_os_str() == "target") { PathBuf::from("/private/tmp") } else { temp };
    let outside = temp.join(format!("pn-person-{}", std::process::id()));
    let app = copy(p.0.join("Pounce.app/Contents/MacOS/pounce"));
    let alone = copy(outside.join("bin/pounce"));
    assert!(alone.canonicalize().unwrap().components().all(|c| c.as_os_str() != "target"));
    for exe in [&app, &alone] {
        for (what, made) in [("support", "Library/Application Support/Pounce/settings.json"), ("cache", "Library/Caches/Pounce"), ("log", "Library/Logs/Pounce/pounce.log")] {
            let o = p.run(exe, what, None);
            assert!(o.status.success() && said(&o).contains("went on"), "{} {what}: {}", exe.display(), said(&o));
            assert!(p.0.join("person").join(made).exists(), "{} {what}", exe.display());
            std::fs::remove_dir_all(p.0.join("person/Library")).unwrap();
        }
    }
    // another folder of Cargo's, whatever it is called
    std::fs::write(outside.join(".rustc_info.json"), "{}").unwrap();
    let o = p.run(&alone, "support", None);
    assert!(o.status.code() == Some(person::STOPPED) && p.persons().is_empty(), "{}", said(&o));
    std::fs::remove_dir_all(outside).unwrap();
}
/// One place knows each of these folders, and that place asks.
#[test]
fn nobody_finds_the_folders_of_the_person_by_itself() {
    fn sources(d: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() { sources(&p, out) } else if p.extension().is_some_and(|x| x == "rs") { out.push(p) }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").canonicalize().unwrap();
    let mut all = vec![];
    for c in std::fs::read_dir(&root).unwrap().flatten().filter(|c| c.path().join("src").is_dir()) {
        sources(&c.path().join("src"), &mut all)
    }
    assert!(all.len() > 200, "{}", all.len());
    let mut found: Vec<String> = vec![];
    for f in all {
        let text = std::fs::read_to_string(&f).unwrap();
        for l in text.split("#[cfg(test)]").next().unwrap().lines().filter(|l| !l.trim_start().starts_with("//")) {
            let folder = ["Library/Application Support/Pounce", "Library/Caches/Pounce", "Library/Logs/Pounce"].iter().any(|x| l.contains(x));
            if folder || l.contains("var_os(\"POUNCE_HOME\")") || l.contains("var(\"POUNCE_HOME\")") {
                found.push(format!("{}: {}", f.strip_prefix(&root).unwrap().display(), l.trim()))
            }
        }
    }
    found.sort();
    let of = |f: &str| found.iter().filter(|l| l.starts_with(f)).count();
    // the home of a thread of a test lies in POUNCE_HOME or in the temporary folder; whether it is set is asked before a cache is cleared without a window
    let known = [("base/src/cache.rs", 1), ("base/src/diag.rs", 1), ("base/src/lib.rs", 3), ("views/src/verbs/view.rs", 1)];
    assert!(known.iter().all(|k| of(k.0) == k.1) && found.len() == known.iter().map(|k| k.1).sum::<usize>(), "{found:#?}");
}
