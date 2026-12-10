//! A library grows with every project there ever was: a look for a film, its states and its work costs the same with ten of them and with thousands.
use pn_base::*;
use pn_model::saves::{looked, now, projects, projects_of};
use pn_model::unsaved;
use pn_model::*;
use std::path::{Path, PathBuf};

fn film(f: &Path, text: &str) {
    let mut p = Project { name: "film".into(), notes: text.into(), ..Default::default() };
    p.add_sequence(Sequence::default());
    Document::new(p).save(Some(f)).unwrap();
}
fn fill(n: usize) {
    for k in 0..n {
        let d = support_dir().join(format!("Projects/{:032x}-{k:08x}", k * 7919 + 1));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("path"), format!("/nowhere/{k}.pounce")).unwrap();
    }
    std::thread::sleep(std::time::Duration::from_millis(100));
}
/// What is read by a first opening, an edit, a save, and the looks of others.
fn cost(d: &Path, round: usize) -> u64 {
    let f = d.join(format!("f{round}.pounce"));
    film(&f, "0");
    let before = looked();
    let x = Document::default();
    x.open(&f).unwrap();
    for n in 0..5 {
        x.edit("note", "", |p| { p.notes = format!("{n}"); Ok(()) }).unwrap();
        x.autosave().unwrap();
        x.save(None).unwrap();
        assert!(unsaved::of_file(&f).is_empty() && unsaved::all().is_empty() && unsaved::lost().is_empty());
    }
    looked() - before
}
/// (One test in a process of its own: what is read is counted for the whole process.)
#[test]
fn a_look_costs_the_same() {
    let _home = Home::new();
    let d: PathBuf = std::env::temp_dir().join(format!("pn-library-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    fill(10);
    let first = cost(&d, 0);
    let few = cost(&d, 1);
    fill(3000);
    // once, after something came or went
    let once = cost(&d, 2);
    let many = cost(&d, 3);
    assert!(few < 200 && many == few && once < few + 3001 && first < few + 100, "{first} {few} {once} {many}");
    // what is there is found: by its identity, and journals of versions before, of windows, and where their folder was moved
    assert_eq!(projects().len(), 3000);
    let f = d.join("known.pounce");
    film(&f, "known");
    let uuid = pn_model::identity::identity(&f).unwrap().0;
    std::fs::remove_file(support_dir().join("Films").join(&uuid)).unwrap();
    for (n, f) in [(format!("{uuid}-00000001"), f.clone()), (format!("{uuid}0-00000001"), d.join("f0.pounce"))] {
        std::fs::create_dir_all(support_dir().join("Projects").join(&n)).unwrap();
        std::fs::write(support_dir().join("Projects").join(&n).join("path"), f.to_str().unwrap()).unwrap();
    }
    assert_eq!(projects_of(&uuid), [support_dir().join("Projects").join(format!("{uuid}-00000001"))]);
    assert_eq!(now(&uuid, &PathBuf::from("/nowhere/at/all.pounce")), [f.clone()]);
    let x = Document::new(Project { name: "j".into(), ..Default::default() });
    x.edit("note", "", |p| { p.notes = "work".into(); Ok(()) }).unwrap();
    let a = x.autosave().unwrap().unwrap();
    let home = support_dir().join("Projects").join(x.uuid());
    std::fs::create_dir_all(&home).unwrap();
    unsaved::point(&home).unwrap();
    let j = home.join("journal.pounce");
    std::fs::rename(&a, &j).unwrap();
    drop(x);
    let found = || unsaved::all().into_iter().map(|w| w.file).collect::<Vec<_>>();
    assert_eq!(found(), [j.clone()]);
    let uuid = home.file_name().unwrap().to_string_lossy().into_owned();
    let moved = home.with_file_name(format!("{uuid}-00c0ffee"));
    std::fs::rename(&home, &moved).unwrap();
    assert_eq!((found(), found()), (vec![moved.join("journal.pounce")], vec![moved.join("journal.pounce")]));
    let n = || std::fs::read_dir(support_dir().join("Unsaved")).unwrap().count();
    let says = |d: &Path| std::fs::read_dir(support_dir().join("Unsaved")).unwrap().flatten().any(|e| std::fs::read_to_string(e.path()).is_ok_and(|s| Path::new(&s) == d));
    assert!(n() == 2 && says(&moved) && !says(&home), "one for all, and one for where it is");
    // one that is being written is left to who writes it, however much of it is there
    let half = support_dir().join("Unsaved").join(".0123456789abcdef.part");
    for text in ["", "/nowhere/at/a"] {
        std::fs::write(&half, text).unwrap();
        assert!(found() == [moved.join("journal.pounce")] && half.exists());
    }
    std::fs::remove_file(&half).unwrap();
    // a library of a version before has no pointers; and they cannot be written
    std::fs::remove_dir_all(support_dir().join("Unsaved")).unwrap();
    std::fs::write(support_dir().join("Unsaved"), "").unwrap();
    assert_eq!((found(), found()), (vec![moved.join("journal.pounce")], vec![moved.join("journal.pounce")]));
    std::fs::remove_file(support_dir().join("Unsaved")).unwrap();
    std::fs::create_dir(support_dir().join("Unsaved")).unwrap();
    assert_eq!((found(), found()), (vec![moved.join("journal.pounce")], vec![moved.join("journal.pounce")]));
    // what a version before has left meanwhile is found the next day
    let aged = |f: &Path| std::fs::File::options().write(true).open(f).unwrap().set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(100_000)).unwrap();
    let late = support_dir().join("Projects").join(format!("{}-00000000", new_uuid()));
    std::fs::create_dir_all(&late).unwrap();
    std::fs::rename(moved.join("journal.pounce"), late.join("journal.pounce")).unwrap();
    assert!(found().is_empty());
    aged(&support_dir().join("Unsaved/all"));
    assert_eq!((found(), found()), (vec![late.join("journal.pounce")], vec![late.join("journal.pounce")]));
    // nothing there any more: the pointer stays for a while (somebody may be about to write), and goes
    std::fs::remove_file(late.join("journal.pounce")).unwrap();
    assert_eq!((found(), n()), (vec![], 3));
    for e in std::fs::read_dir(support_dir().join("Unsaved")).unwrap().flatten().filter(|e| e.file_name() != "all") {
        aged(&e.path());
    }
    // (somebody writes there now)
    unsaved::point(&late).unwrap();
    assert_eq!((found(), n()), (vec![], 2));
    std::fs::remove_dir_all(&d).unwrap();
}
