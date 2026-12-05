//! What is removed or replaced is the very file that was made or agreed about: what somebody else puts there in the last moment stays, whole and under a name.
use pn_base::{Output, Seen, Taken, fault, output};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

/// What happens meanwhile happens to all files of a process: one test at a time.
fn alone() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}
fn dir(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-mend36-{n}-{}", std::process::id()));
    std::fs::create_dir(&d).unwrap();
    d
}
/// Names and what is in them, hidden ones too.
fn all(d: &Path) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = std::fs::read_dir(d).unwrap().flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read_to_string(e.path()).unwrap_or_default())).filter(|e| !e.0.starts_with("._") && e.0 != ".fseventsd").collect();
    v.sort();
    v
}
fn has(v: &[(&str, &str)]) -> Vec<(String, String)> {
    v.iter().map(|x| (x.0.into(), x.1.into())).collect()
}
/// Another program saves as programs do: beside it, and over it.
fn saves(f: &Path, text: &str) {
    let t = f.with_extension("other");
    std::fs::write(&t, text).unwrap();
    std::fs::rename(&t, f).unwrap()
}
fn made(o: Output) -> Output {
    o.write_all_at(b"mine", 0).unwrap();
    o
}

/// Between the look at what is there and the name: a save of another program.
#[test]
fn a_save_in_the_last_moment_stays() {
    let _one = alone();
    let d = dir("last");
    let f = d.join("a.mov");
    for fail in [false, true] {
        std::fs::write(&f, "agreed").unwrap();
        let was = Seen::of(&f);
        let o = made(Output::create(&f, if fail { Taken::OnlyOrFail(was) } else { Taken::Only(was) }).unwrap());
        let g = f.clone();
        fault::meanwhile("worn", move || {
            saves(&g, "theirs");
            true
        });
        let r = o.commit();
        if fail {
            assert!(format!("{:#}", r.unwrap_err()).contains("is not the file that was there"));
            assert_eq!(all(&d), has(&[("a.mov", "theirs")]));
        } else {
            assert_eq!(r.unwrap(), d.join("a 2.mov"));
            assert_eq!(all(&d), has(&[("a 2.mov", "mine"), ("a.mov", "theirs")]));
            std::fs::remove_file(d.join("a 2.mov")).unwrap();
        }
    }
    std::fs::remove_file(&f).unwrap();
    std::fs::remove_dir(&d).unwrap();
}
/// A film that several share: somebody saved in the moment, and theirs cannot have its name again as it had it (the name is gone, or a newer one has it).
#[test]
fn a_film_that_lost_its_name_gets_one() {
    let _one = alone();
    let d = dir("film");
    let f = d.join("film");
    for newer in [false, true] {
        std::fs::write(&f, "read").unwrap();
        let was = Seen::of(&f).unwrap();
        let o = made(Output::create_at(&f, Taken::Replace, &d.join("turn")).unwrap());
        let g = f.clone();
        fault::meanwhile("worn", move || {
            saves(&g, "theirs");
            true
        });
        // (what was made has the name now, and theirs the name that it was made under)
        let g = f.clone();
        fault::meanwhile("named", move || {
            if newer { saves(&g, "newest") } else { std::fs::remove_file(&g).unwrap() }
            true
        });
        assert!(!o.commit_over(was).unwrap());
        if newer {
            assert_eq!(all(&d), has(&[("film", "newest"), ("film 2", "theirs")]));
            std::fs::remove_file(d.join("film 2")).unwrap();
        } else {
            assert_eq!(all(&d), has(&[("film", "theirs")]));
        }
        std::fs::remove_file(&f).unwrap();
    }
    std::fs::remove_dir(&d).unwrap();
}
/// What is given up removes what it made and nothing that has its place.
#[test]
fn only_what_was_made_is_given_up() {
    let _one = alone();
    let d = dir("up");
    let t = d.join("turn");
    let o = made(Output::create_at(&d.join("f"), Taken::Replace, &t).unwrap());
    saves(&t, "theirs");
    drop(o);
    assert_eq!(all(&d), has(&[("turn", "theirs")]));
    drop(made(Output::create_at(&d.join("f"), Taken::Replace, &d.join("mine")).unwrap()));
    // a clone that cannot be made leaves nothing either
    assert!(Output::clone_of(&d.join("f"), &d.join("none"), Taken::Fail).is_err());
    assert_eq!(all(&d), has(&[("turn", "theirs")]));
    std::fs::remove_file(&t).unwrap();
    std::fs::remove_dir(&d).unwrap();
}
/// What a process made it takes back, as long as it is that: not what has its name now, not what somebody changed since.
#[test]
fn what_was_made_is_taken_back() {
    let _one = alone();
    let d = dir("back");
    let f = d.join("a.wav");
    let make = || made(Output::create(&f, Taken::Number).unwrap()).commit().unwrap();
    assert!(make() == f && output::unmake(&f) && !f.exists());
    assert!(!output::unmake(&f), "it is gone");
    // another file has the name: ours is known by the one that it got
    std::fs::write(&f, "theirs").unwrap();
    let ours = make();
    assert_eq!(ours, d.join("a 2.wav"));
    assert!(!output::unmake(&f) && output::unmake(&ours));
    assert_eq!(all(&d), has(&[("a.wav", "theirs")]));
    std::fs::remove_file(&f).unwrap();
    // somebody worked on it, or put another one there
    make();
    std::fs::OpenOptions::new().append(true).open(&f).and_then(|mut f| std::io::Write::write_all(&mut f, b" and more")).unwrap();
    assert!(!output::unmake(&f) && std::fs::read_to_string(&f).unwrap() == "mine and more");
    std::fs::remove_file(&f).unwrap();
    make();
    saves(&f, "mine");
    assert!(!output::unmake(&f));
    std::fs::remove_file(&f).unwrap();
    std::fs::remove_dir(&d).unwrap();
}
/// A volume of a file system in a file, gone with it.
struct Volume(PathBuf);
impl Volume {
    fn new(d: &Path, fs: &str) -> Volume {
        let run = |a: &[&str]| {
            let o = std::process::Command::new("/usr/bin/hdiutil").args(a).output().unwrap();
            assert!(o.status.success(), "{a:?}: {}", String::from_utf8_lossy(&o.stderr));
        };
        let (image, at) = (d.join(format!("{fs}.dmg")), d.join(fs));
        std::fs::create_dir(&at).unwrap();
        run(&["create", "-size", "40m", "-fs", fs, "-volname", "pnmend", "-o", image.to_str().unwrap()]);
        run(&["attach", "-nobrowse", "-noautoopen", "-noverify", "-mountpoint", at.to_str().unwrap(), image.to_str().unwrap()]);
        Volume(at)
    }
}
impl Drop for Volume {
    fn drop(&mut self) {
        let _ = std::process::Command::new("/usr/bin/hdiutil").args(["detach", "-force"]).arg(&self.0).output();
        let _ = std::fs::remove_file(self.0.with_extension("dmg"));
        let _ = std::fs::remove_dir(&self.0);
    }
}
/// Disks of cameras and sticks: FAT says that it has let two files change places when one of them is gone, and neither keeps that a file is read-only.
#[test]
fn nothing_is_lost_on_fat() {
    let _one = alone();
    let d = dir("fat");
    for fs in ["MS-DOS", "ExFAT", "HFS+"] {
        let v = Volume::new(&d, fs);
        let (a, b) = (v.0.join("a"), v.0.join("b"));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        assert!(pn_base::sys::rename_swap(&a, &b).is_err(), "{fs}");
        assert_eq!(all(&v.0), has(&[("a", "a"), ("b", "b")]), "{fs}");
        assert!(pn_base::sys::rename_new(&a, &b).is_err_and(|e| e.kind() == std::io::ErrorKind::AlreadyExists), "{fs}");
        pn_base::sys::rename_new(&a, &v.0.join("c")).unwrap();
        // in the place of the very file, and of no other one
        let was = Seen::of(&b);
        made(Output::create(&b, Taken::Only(was)).unwrap()).commit().unwrap();
        assert_eq!(made(Output::create(&b, Taken::Only(was)).unwrap()).commit().unwrap(), v.0.join("b 2"), "{fs}");
        assert!(output::unmake(&v.0.join("b 2")), "{fs}: what was made is known there as well");
        assert_eq!(all(&v.0), has(&[("b", "mine"), ("c", "a")]), "{fs}");
        // a process makes something that can have no name, and ends; what comes later cleans up behind it
        let into = v.0.join("into");
        std::fs::create_dir(&into).unwrap();
        let c = std::process::Command::new(std::env::current_exe().unwrap()).args(["--ignored", "--exact", "a_process_without_a_name"]).env("PN_M36", &into).output().unwrap();
        assert!(c.status.success(), "{fs}: {}", String::from_utf8_lossy(&c.stdout));
        let there = all(&into);
        assert!(there.len() == 1 && there[0].1 == "mine" && there[0].0.contains(".part-"), "{fs}: {there:?}");
        drop(Output::create(&into.join("x"), Taken::Fail).unwrap());
        assert_eq!(all(&into), there, "{fs}");
    }
    std::fs::remove_dir(&d).unwrap();
}
#[test]
#[ignore = "started by the one above"]
fn a_process_without_a_name() {
    let Ok(d) = std::env::var("PN_M36") else { return };
    let e = made(Output::create(&Path::new(&d).join("x".repeat(300)), Taken::Number).unwrap()).commit().unwrap_err();
    assert!(format!("{e:#}").contains("what was made is in"), "{e:#}");
}
