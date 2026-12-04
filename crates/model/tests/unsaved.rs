//! Work that is in no file belongs to who made it (F1 and F5 of V-6, round 15): every opening of a project has a file of its own for it, nobody else
//! writes over it, moves it or removes it, and who opens the project is told of it. Sessions, crashes, edits, opens and recovers at random against a list
//! of what was ever in no file; and processes that are killed at every step of it.
use pn_base::*;
use pn_model::serialize::{load_project, saves_of};
use pn_model::unsaved::{self, Work};
use pn_model::*;
use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

const LIMIT: Duration = Duration::from_secs(60);
fn dir(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-unsaved-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn film(name: &str) -> Project {
    let mut p = Project { name: name.into(), ..Default::default() };
    p.add_sequence(Sequence::default());
    p
}
fn note(f: &Path) -> String {
    load_project(f).map(|p| p.notes.to_string()).unwrap_or_default()
}
fn edit(d: &Document, who: &str, text: &str) {
    acting_as(who, || d.edit("note", "", |p| { p.notes = text.into(); p.lut_dirs = vec![format!("/{text}")]; Ok(()) })).unwrap()
}
/// As the thread does that keeps work: now.
fn keep(d: &Arc<Document>) -> Option<PathBuf> {
    d.autosave_at_end(LIMIT).unwrap()
}
fn open(f: &Path) -> Arc<Document> {
    let d = Arc::new(Document::new(Project::default()));
    d.open(f).unwrap();
    d
}
/// A process that is not there any more had it.
fn of_the_dead(f: &Path) {
    let t = std::fs::metadata(f).unwrap().modified().unwrap();
    let text = std::fs::read_to_string(f).unwrap().replace(&format!("\"pid\": {}", std::process::id()), "\"pid\": 999999");
    std::fs::write(f, text).unwrap();
    set(f, t)
}
fn set(f: &Path, t: SystemTime) {
    std::fs::File::options().write(true).open(f).unwrap().set_modified(t).unwrap()
}
fn ago(secs: u64) -> SystemTime {
    SystemTime::now() - Duration::from_secs(secs)
}
fn said(v: &[Work]) -> Vec<(String, Option<u64>, Vec<&str>)> {
    v.iter().map(|w| (note(&w.file), w.edits, w.who.iter().map(String::as_str).collect())).collect()
}

#[test]
fn every_opening_has_a_file_of_its_own() {
    let _home = Home::new();
    let d = dir("own");
    let f = d.join("film.pounce");
    Document::new(film("film")).save(Some(&f)).unwrap();
    let lin = open(&f);
    edit(&lin, "agent:lin", "l1");
    edit(&lin, "person", "l2");
    let a = keep(&lin).unwrap();
    edit(&lin, "agent:lin", "l3");
    assert_eq!(keep(&lin).unwrap(), a, "the same opening goes on in its file");
    assert!(unsaved::of_file(&f).is_empty(), "it is open here");
    // another project takes its place in the document: the file stays as it is, also when the first one is opened again
    let p = lin.prepare_autosave(None).unwrap().unwrap();
    assert_eq!(lin.keep_now(p).unwrap(), a);
    lin.switch(Ready::new(film("other")));
    let state = std::fs::read(&a).unwrap();
    lin.open(&f).unwrap();
    let v = unsaved::of_file(&f);
    assert_eq!(said(&v), [("l3".into(), Some(3), vec!["agent:lin", "person"])]);
    assert!(!v[0].file_is_newer && v[0].open.is_none() && v[0].of.as_ref() == Some(&f) && v[0].at > 1_700_000_000 && v[0].bytes == state.len() as u64);
    edit(&lin, "agent:lin", "l4");
    let b = keep(&lin).unwrap();
    assert!(a != b && std::fs::read(&a).unwrap() == state);
    // saved: its own goes, the other one stays, and the file is newer than it
    lin.save(None).unwrap();
    assert!(!b.exists() && std::fs::read(&a).unwrap() == state);
    set(&f, SystemTime::now() + Duration::from_secs(2));
    let v = unsaved::of_file(&f);
    assert!(v.len() == 1 && v[0].file_is_newer, "{v:?}");
    // taken back: there is nothing that is not in the file
    edit(&lin, "agent:lin", "l5");
    let c = keep(&lin).unwrap();
    assert!(lin.undo());
    assert!(keep(&lin).is_none() && !c.exists());
    assert!(lin.redo());
    assert!(keep(&lin).unwrap().exists());
    lin.save(None).unwrap();
    assert_eq!(unsaved::all().len(), 1);
    // edits are counted since the save
    edit(&lin, "agent:lin", "l6");
    keep(&lin).unwrap();
    assert_eq!(unsaved::all().iter().find(|w| note(&w.file) == "l6").unwrap().edits, Some(1));
    // edited while it is saved: what was kept of that stays
    let x = Arc::new(Document::new(film("untitled")));
    edit(&x, "person", "x1");
    let a = keep(&x).unwrap();
    let (weak, once) = (Arc::downgrade(&x), std::sync::atomic::AtomicBool::new(true));
    x.listen(move |p, _| {
        if !p.path.is_empty() && once.swap(false, std::sync::atomic::Ordering::AcqRel) {
            let x = weak.upgrade().unwrap();
            edit(&x, "person", "x2");
            x.autosave().unwrap().unwrap();
        }
    });
    let g = d.join("x.pounce");
    x.save(Some(&g)).unwrap();
    assert!(x.dirty() && note(&g) == "x1");
    let v: Vec<Work> = unsaved::all().into_iter().filter(|w| note(&w.file) == "x2").collect();
    assert!(v.len() == 1 && v[0].edits == Some(1) && (v[0].file == a || !a.exists()), "{v:?}");
    std::fs::remove_dir_all(&d).unwrap();
}
/// What was prepared for one opening does not become the file of the next one; two that were prepared at the same time leave one.
#[test]
fn prepared_for_another_opening() {
    let _home = Home::new();
    let x = Arc::new(Document::new(film("m")));
    edit(&x, "agent:a", "one");
    let k = x.prepare_autosave(None).unwrap().unwrap();
    x.switch(Ready::new(film("n")));
    let one = x.keep_now(k).unwrap();
    edit(&x, "agent:a", "two");
    let two = keep(&x).unwrap();
    assert!(one != two && note(&one) == "one" && note(&two) == "two");
    x.switch(Ready::new(film("o")));
    edit(&x, "agent:a", "three");
    let (k, l) = (x.prepare_autosave(None).unwrap().unwrap(), x.prepare_autosave(None).unwrap().unwrap());
    x.keep_now(k).unwrap();
    x.keep_now(l).unwrap();
    assert_eq!(std::fs::read_dir(unsaved::folder()).unwrap().count(), 3);
}
/// Taken up by somebody else: where it was until that is saved; then it is out of sight, and kept for a month.
#[test]
fn what_is_taken_up_stays_until_it_is_saved() {
    let _home = Home::new();
    let d = dir("taken");
    let f = d.join("film.pounce");
    Document::new(film("film")).save(Some(&f)).unwrap();
    let make = |text: &str| {
        let x = open(&f);
        edit(&x, "agent:lin", text);
        let a = keep(&x).unwrap();
        drop(x);
        a
    };
    let a = make("work");
    let state = std::fs::read(&a).unwrap();
    let mo = Arc::new(Document::default());
    mo.recover(&a).unwrap();
    assert!(mo.dirty() && mo.snapshot().path.is_empty() && mo.taken_up() == Some(a.clone()) && note(&f).is_empty());
    // (a look leaves no copy: it is where it was)
    assert!(keep(&mo).is_none() && mo.prepare_autosave(None).unwrap().is_none() && unsaved::all().len() == 1);
    // what he makes of it belongs to the same file, with the edits of both
    edit(&mo, "agent:mo", "more");
    let b = keep(&mo).unwrap();
    assert!(a != b);
    assert!(mo.undo() && keep(&mo).is_none() && !b.exists() && mo.redo());
    let b = keep(&mo).unwrap();
    let v = unsaved::all();
    let his = v.iter().find(|w| w.file == b).unwrap();
    assert_eq!((his.of.as_ref(), his.edits, &his.who[..]), (Some(&f), Some(2), &["agent:lin".to_string(), "agent:mo".into()][..]));
    // he goes away without saving
    drop(mo);
    assert_eq!(said(&unsaved::of_file(&f)).len(), 2);
    // and somebody saves the first of them
    let ana = Arc::new(Document::default());
    ana.recover(&a).unwrap();
    edit(&ana, "person", "saved");
    ana.save_over(Some(&f)).unwrap();
    assert!(!a.exists() && std::fs::read(saves_of(&f).join("1.pounce")).is_ok() && note(&f) == "saved");
    let removed = support_dir().join("Removed");
    let kept: Vec<PathBuf> = std::fs::read_dir(&removed).unwrap().flatten().map(|e| e.path()).collect();
    assert!(kept.len() == 1 && std::fs::read(&kept[0]).unwrap() == state, "{kept:?}");
    assert_eq!(said(&unsaved::of_file(&f)).into_iter().map(|x| x.0).collect::<Vec<_>>(), ["more"]);
    // in its file at once (the window): nothing is written before it is saved, and what was in the file is in the backups
    let w = make("again");
    let file = std::fs::read(&f).unwrap();
    let x = Arc::new(Document::default());
    x.switch(Ready::again(&w, &f).unwrap());
    assert!(x.dirty() && x.path() == Some(f.clone()) && std::fs::read(&f).unwrap() == file && w.exists());
    x.save(None).unwrap();
    assert!(note(&f) == "again" && !w.exists() && std::fs::read(saves_of(&f).join("1.pounce")).unwrap() == file);
    // somebody wrote into it after it was taken up: that was not taken
    let w = make("third");
    let y = Arc::new(Document::default());
    y.recover(&w).unwrap();
    std::fs::write(&w, std::fs::read_to_string(&w).unwrap().replace("third", "fourth and more")).unwrap();
    y.save_over(Some(&f)).unwrap();
    assert!(w.exists());
    // given up by who took it up: it is still that of who made it
    let z = Arc::new(Document::default());
    z.recover(&w).unwrap();
    edit(&z, "agent:mo", "mine");
    let own = keep(&z).unwrap();
    let to = z.give_up().unwrap().unwrap();
    assert!(!own.exists() && to.starts_with(&removed) && note(&to) == "mine" && w.exists());
    assert!(z.give_up().unwrap().is_none());
    std::fs::remove_dir_all(&d).unwrap();
}
/// Only with a word, and only what is such work.
#[test]
fn it_is_thrown_away_with_a_word() {
    let _home = Home::new();
    let d = dir("forget");
    let f = d.join("film.pounce");
    Document::new(film("film")).save(Some(&f)).unwrap();
    let x = open(&f);
    edit(&x, "agent:lin", "work");
    let a = keep(&x).unwrap();
    let e = unsaved::forget(&a).unwrap_err().to_string();
    assert!(e.contains("being worked on") && a.exists(), "{e}");
    drop(x);
    for g in [&f, &d.join("nothing.pounce"), &d] {
        assert!(unsaved::forget(g).is_err());
    }
    assert!(f.exists());
    let to = unsaved::forget(&a).unwrap();
    assert!(!a.exists() && note(&to) == "work" && unsaved::all().is_empty());
    assert!(unsaved::forget(&to).is_err() && to.exists(), "what is thrown away is not such work any more");
    std::fs::remove_dir_all(&d).unwrap();
}
/// To which file it belongs.
/// The thread that keeps work finds an edit that has just been given up: it is not kept again, and what somebody does after that is.
#[test]
fn what_was_given_up_is_not_kept_again() {
    let _home = Home::new();
    let d = Arc::new(Document::new(film("given up")));
    d.keep_safe();
    edit(&d, "person", "one");
    let f = d.give_up().unwrap().expect("it was thrown away");
    assert_eq!(note(&f), "one");
    let of = d.opening();
    let kept = || std::fs::read_dir(unsaved::folder()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.contains(&of)).collect::<Vec<_>>();
    // (a quarter of a second after the edit it would be)
    std::thread::sleep(Duration::from_millis(1200));
    assert_eq!(kept(), Vec::<String>::new());
    assert_eq!(d.autosave_at_end(LIMIT).unwrap(), None);
    edit(&d, "person", "two");
    let t0 = std::time::Instant::now();
    while kept().is_empty() && t0.elapsed() < LIMIT {
        std::thread::sleep(Duration::from_millis(20))
    }
    assert_eq!(kept().len(), 1, "an edit after that is work again");
    drop(d.give_up());
}
#[test]
fn it_belongs_to_its_file() {
    let _home = Home::new();
    let d = dir("of");
    let (f, copy, moved) = (d.join("film.pounce"), d.join("copy.pounce"), d.join("sub/moved.pounce"));
    Document::new(film("film")).save(Some(&f)).unwrap();
    std::fs::copy(&f, &copy).unwrap();
    let work = |f: &Path, text: &str| {
        let x = open(f);
        edit(&x, "agent:lin", text);
        keep(&x).unwrap()
    };
    let (a, b) = (work(&f, "film"), work(&copy, "copy"));
    let of = |f: &Path| unsaved::of_file(f).into_iter().map(|w| w.file).collect::<Vec<_>>();
    assert_eq!((of(&f), of(&copy)), (vec![a.clone()], vec![b.clone()]), "a copy has the same identity");
    // through a link
    std::os::unix::fs::symlink(&f, d.join("link.pounce")).unwrap();
    assert_eq!(of(&d.join("link.pounce")), [a.clone()]);
    // the file was moved since
    std::fs::create_dir_all(d.join("sub")).unwrap();
    std::fs::rename(&f, &moved).unwrap();
    assert!(of(&moved) == [a.clone()] && of(&copy).contains(&b));
    std::fs::rename(&moved, &f).unwrap();
    // another project is in its place
    let g = std::fs::read(&f).unwrap();
    std::fs::remove_file(&f).unwrap();
    Document::new(film("other")).save(Some(&f)).unwrap();
    assert!(of(&f).is_empty() && unsaved::all().iter().any(|w| w.file == a), "it is in the list all the same");
    // damaged: whatever says that it belongs there
    std::fs::write(&f, &g[..20]).unwrap();
    assert_eq!(of(&f), [a.clone()]);
    std::fs::write(&f, &g).unwrap();
    // an older version that was opened and not changed is a copy of what is kept
    let x = Arc::new(Document::default());
    x.switch(Ready::older(&f, &f).unwrap());
    let c = keep(&x).unwrap();
    drop(x);
    assert!(c.exists() && of(&f) == [a.clone()]);
    std::fs::remove_dir_all(&d).unwrap();
}
/// What is in the file is no such work: a process that ended between the save and its end, and what earlier versions left.
#[test]
fn what_is_in_its_file_is_not_named() {
    let _home = Home::new();
    let d = dir("in");
    let f = d.join("film.pounce");
    let x = Arc::new(Document::new(film("film")));
    x.save(Some(&f)).unwrap();
    edit(&x, "agent:lin", "one");
    let a = keep(&x).unwrap();
    let bytes = std::fs::read(&a).unwrap();
    x.save(None).unwrap();
    assert!(!a.exists());
    // as if it had ended before that
    std::fs::write(&a, &bytes).unwrap();
    of_the_dead(&a);
    set(&a, ago(100));
    drop(x);
    assert!(unsaved::of_file(&f).is_empty(), "{:?}", said(&unsaved::of_file(&f)));
    // and somebody saved after that
    let y = open(&f);
    edit(&y, "agent:mo", "two");
    y.save(None).unwrap();
    drop(y);
    assert!(unsaved::of_file(&f).is_empty(), "it is the newest backup");
    // one that is not in it, also when the file is newer
    let y = open(&f);
    edit(&y, "agent:mo", "three");
    let b = keep(&y).unwrap();
    drop(y);
    set(&b, ago(50));
    assert_eq!(said(&unsaved::of_file(&f)), [("three".into(), Some(1), vec!["agent:mo"])]);
    // gone back to what the file was before, and not saved: that is work as well
    let y = open(&f);
    edit(&y, "agent:mo", "one");
    let back = keep(&y).unwrap();
    drop(y);
    assert_eq!(said(&unsaved::of_file(&f))[0].0, "one");
    unsaved::forget(&back).unwrap();
    // what earlier versions left says nothing of itself: it is compared with everything that was replaced
    let old = |text: &str, name: &str| {
        let to = unsaved::folder().join(name);
        let mut v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        v["journal"] = serde_json::json!({"path": f, "at": 1, "pid": 999999, "boot": "x", "by": "agent"});
        v["notes"] = text.into();
        v["lut_dirs"] = serde_json::json!([format!("/{text}")]);
        std::fs::write(&to, v.to_string()).unwrap();
        set(&to, ago(200));
        to
    };
    old("one", "film-1.pounce");
    let c = old("never saved", "film-2.pounce");
    let y = open(&f);
    for k in 0..3 {
        edit(&y, "person", &format!("later {k}"));
        y.save(None).unwrap();
    }
    drop(y);
    let v = unsaved::of_file(&f);
    assert_eq!(said(&v).into_iter().map(|x| x.0).collect::<Vec<_>>(), ["three", "never saved"]);
    assert!(v[1].file == c && v[1].edits.is_none() && v[1].who.is_empty());
    std::fs::remove_dir_all(&d).unwrap();
}
/// For the start panel: what nobody has open and is in no file, wherever that is by now.
#[test]
fn what_is_lost() {
    let _home = Home::new();
    let d = dir("lost");
    let f = d.join("film.pounce");
    let x = Arc::new(Document::new(film("film")));
    x.save(Some(&f)).unwrap();
    edit(&x, "person", "one");
    let a = keep(&x).unwrap();
    let names = || unsaved::lost().iter().map(|w| note(&w.file)).collect::<Vec<_>>();
    assert!(names().is_empty(), "it is open");
    let bytes = std::fs::read(&a).unwrap();
    x.save(None).unwrap();
    drop(x);
    // in its file, whatever the order in there is
    std::fs::write(&a, &bytes).unwrap();
    set(&a, ago(100));
    assert!(names().is_empty());
    // the same file, of the same length and another content, a moment later
    std::fs::write(&a, String::from_utf8(bytes.clone()).unwrap().replace("\"one\"", "\"two\"")).unwrap();
    set(&a, ago(99));
    assert_eq!(names(), ["two"]);
    // another project is there by now, with the same in it; and no file
    let g = std::fs::read_to_string(&f).unwrap();
    std::fs::write(&a, &bytes).unwrap();
    set(&a, ago(98));
    let uuid = load_project(&f).unwrap().uuid.to_string();
    std::fs::write(&f, g.replace(&uuid, "00000000000000000000000000000000")).unwrap();
    assert_eq!(names(), ["one"]);
    std::fs::remove_file(&f).unwrap();
    assert_eq!(names(), ["one"]);
    // an older version that was looked at is no work
    std::fs::write(&f, &g).unwrap();
    let y = Arc::new(Document::default());
    y.switch(Ready::older(&f, &f).unwrap());
    keep(&y).unwrap();
    drop(y);
    assert!(names().is_empty(), "{:?}", names());
    std::fs::remove_dir_all(&d).unwrap();
}
/// F5: however many there are, what is in no file stays; what is certainly in its file makes room.
#[test]
fn only_what_is_in_its_file_makes_room() {
    let _home = Home::new();
    let d = dir("room");
    // unsaved work: without a file, and of files that were saved by others since
    let mut stays: Vec<PathBuf> = (0..60)
        .map(|k| {
            let x = Arc::new(Document::new(film("m")));
            edit(&x, if k % 2 == 0 { "agent:a" } else { "person" }, &format!("u{k}"));
            let f = keep(&x).unwrap();
            set(&f, ago(86_400 * (k + 1)));
            f
        })
        .collect();
    for k in 0..20 {
        let f = d.join(format!("s{k}.pounce"));
        Document::new(film("s")).save(Some(&f)).unwrap();
        let x = open(&f);
        edit(&x, "agent:a", &format!("s{k}"));
        let a = keep(&x).unwrap();
        drop(x);
        set(&a, ago(86_400 * (k + 1)));
        let y = open(&f);
        edit(&y, "agent:b", "another");
        y.save(None).unwrap();
        stays.push(a)
    }
    // what is in its file, as earlier versions left it
    let redundant: Vec<PathBuf> = (0..60u64)
        .map(|k| {
            let f = d.join(format!("r{k}.pounce"));
            let x = Arc::new(Document::new(film("r")));
            x.save(Some(&f)).unwrap();
            edit(&x, "agent:a", &format!("r{k}"));
            let a = keep(&x).unwrap();
            let text = std::fs::read_to_string(&a).unwrap();
            x.save(None).unwrap();
            std::fs::write(&a, text).unwrap();
            of_the_dead(&a);
            set(&a, ago(1000 + k));
            a
        })
        .collect();
    // of each of them the window has an older state
    let journals: Vec<PathBuf> = redundant
        .iter()
        .enumerate()
        .filter(|(_, f)| f.exists())
        .map(|(k, f)| {
            let j = support_dir().join(format!("Projects/r{k}/journal.pounce"));
            unsaved::point(j.parent().unwrap()).unwrap();
            std::fs::create_dir_all(j.parent().unwrap()).unwrap();
            let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(f).unwrap()).unwrap();
            (v["journal"]["rev"], v["notes"]) = (0.into(), "older".into());
            std::fs::write(&j, v.to_string()).unwrap();
            j
        })
        .collect();
    let left = |v: &[PathBuf]| v.iter().filter(|f| f.exists()).count();
    let (n, bytes) = unsaved::total(&unsaved::all());
    assert!(n >= 100 && bytes > n as u64 * 500 && left(&stays) == 80, "{n} {bytes}");
    // others are made
    for k in 0..200 {
        if left(&redundant) == unsaved::AUTOSAVES {
            break;
        }
        let x = Arc::new(Document::new(film("m")));
        edit(&x, "agent:a", &format!("n{k}"));
        stays.push(keep(&x).unwrap());
    }
    assert_eq!(left(&stays), stays.len(), "nothing that is in no file is gone");
    assert_eq!(left(&redundant), unsaved::AUTOSAVES);
    assert!(redundant[..unsaved::AUTOSAVES].iter().all(|f| f.exists()), "the newest of them");
    assert!(unsaved::all().iter().all(|w| note(&w.file) != "older") && left(&journals) == unsaved::AUTOSAVES && journals.len() > unsaved::AUTOSAVES);
    std::fs::remove_dir_all(&d).unwrap();
}

/// Prepared, and edited and kept by somebody else before it took its name: the older state does not take the place of the newer one.
#[test]
fn an_older_state_is_not_kept_over_a_newer_one() {
    let _home = Home::new();
    let x = Arc::new(Document::new(film("m")));
    edit(&x, "agent:a", "one");
    for first in [true, false] {
        let (one, two) = (format!("one {first}"), format!("two {first}"));
        edit(&x, "agent:a", &one);
        let k = x.prepare_autosave(None).unwrap().unwrap();
        edit(&x, "agent:b", &two);
        let newer = keep(&x).unwrap();
        let f = x.keep_now(k).unwrap();
        assert!(f == newer && note(&f) == two && unsaved::all().len() == 1, "{f:?} {:?}", texts(&unsaved::all()));
    }
}
/// Of one opening there may be two files (the window has a journal, and what it left for something else lies in `Autosave`): the newest is named, and
/// the other one goes with it.
#[test]
fn one_opening_is_named_once() {
    let _home = Home::new();
    let x = Arc::new(Document::new(film("m")));
    edit(&x, "person", "one");
    let older = keep(&x).unwrap();
    let journal = support_dir().join("Projects/m/journal.pounce");
    std::fs::create_dir_all(journal.parent().unwrap()).unwrap();
    unsaved::point(journal.parent().unwrap()).unwrap();
    std::fs::copy(&older, &journal).unwrap();
    set(&journal, ago(10));
    edit(&x, "person", "two");
    let newer = keep(&x).unwrap();
    assert!(newer == older && unsaved::all().len() == 1);
    drop(x);
    let v = unsaved::all();
    assert!(v.len() == 1 && v[0].file == newer && note(&newer) == "two" && note(&journal) == "one", "{v:?}");
    // which one is newer is said by the files, whatever their times are
    let (a, b) = (std::fs::read(&newer).unwrap(), std::fs::read(&journal).unwrap());
    std::fs::write(&journal, &a).unwrap();
    std::fs::write(&newer, &b).unwrap();
    set(&journal, ago(10));
    let v = unsaved::all();
    assert!(v.len() == 1 && v[0].file == journal && v[0].window, "{v:?}");
    std::fs::write(&journal, &b).unwrap();
    std::fs::write(&newer, &a).unwrap();
    // taken up and saved: both
    let d = dir("once");
    let y = Document::default();
    y.recover(&newer).unwrap();
    y.save(Some(&d.join("two.pounce"))).unwrap();
    assert!(!newer.exists() && !journal.exists() && unsaved::all().is_empty());
    let aside = std::fs::read_dir(support_dir().join("Removed")).unwrap().count();
    assert_eq!(aside, 2);
    // the newer one is not touched by what becomes of the older one
    let x = Arc::new(Document::new(film("m")));
    edit(&x, "person", "three");
    std::fs::copy(keep(&x).unwrap(), &journal).unwrap();
    set(&journal, ago(10));
    edit(&x, "person", "four");
    let newer = keep(&x).unwrap();
    drop(x);
    unsaved::forget(&journal).unwrap();
    assert!(!journal.exists() && newer.exists() && unsaved::all().len() == 1);
    std::fs::remove_dir_all(&d).unwrap();
}
/// Another process that has the project open, until it ends.
#[test]
fn the_holder() {
    let Some(d) = std::env::var_os("PN_HOLD_DIR") else { return };
    let f = Path::new(&d).join("film.pounce");
    let x = open(&f);
    edit(&x, "agent:other", "theirs");
    keep(&x).unwrap();
    std::fs::write(Path::new(&d).join("ready"), "").unwrap();
    let _ = std::io::stdin().read_line(&mut String::new());
    // (as if it had crashed)
    std::process::exit(0)
}
#[test]
fn what_another_process_has_open() {
    let home = Home::new();
    let d = dir("other");
    let f = d.join("film.pounce");
    Document::new(film("film")).save(Some(&f)).unwrap();
    let mut other = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "the_holder", "--quiet"])
        .env("PN_HOLD_DIR", &d)
        .env("POUNCE_HOME", home.path())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let t = std::time::Instant::now();
    while !d.join("ready").exists() {
        assert!(t.elapsed() < LIMIT);
        std::thread::sleep(Duration::from_millis(5));
    }
    let v = unsaved::of_file(&f);
    assert!(v.len() == 1 && v[0].open == Some(other.id()) && note(&v[0].file) == "theirs", "{v:?}");
    // what cannot be asked is not let go of
    use std::os::unix::fs::PermissionsExt;
    let lives = support_dir().join("Open").join(&v[0].session);
    std::fs::set_permissions(&lives, std::fs::Permissions::from_mode(0o000)).unwrap();
    assert!(unsaved::of_file(&f)[0].open.is_some() && lives.exists());
    std::fs::set_permissions(&lives, std::fs::Permissions::from_mode(0o644)).unwrap();
    let e = unsaved::forget(&v[0].file).unwrap_err().to_string();
    assert!(e.contains(&format!("process {}", other.id())) && v[0].file.exists(), "{e}");
    // taken up and saved elsewhere while it is being worked on: it stays
    let y = Document::default();
    y.recover(&v[0].file).unwrap();
    y.save(Some(&d.join("mine.pounce"))).unwrap();
    assert!(v[0].file.exists());
    drop(other.stdin.take());
    other.wait().unwrap();
    let v = unsaved::of_file(&f);
    assert!(v.len() == 1 && v[0].open.is_none(), "{v:?}");
    std::fs::remove_dir_all(&d).unwrap();
}
// ------------------------------------------------------------------ at random
struct Rng(u64);
impl Rng {
    fn n(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n
    }
}
struct Session {
    who: &'static str,
    doc: Arc<Document>,
    /// The state that is open and in no file.
    text: Option<String>,
    /// What it was taken up from: in a file with the next save.
    taken: Option<String>,
}
/// What was ever in no file and is not since, by the text of the state.
#[derive(Default)]
struct List {
    out: BTreeSet<String>,
    /// May still be there: a second copy of what was saved, with something more, by who had taken it up.
    copies: BTreeSet<String>,
    /// Thrown away with a word.
    words: BTreeSet<String>,
    /// Ever in a file: who goes back to it has nothing that is in none.
    saved: BTreeSet<String>,
}
fn texts(v: &[Work]) -> BTreeMap<String, PathBuf> {
    v.iter().map(|w| (note(&w.file), w.file.clone())).collect()
}
#[test]
fn sessions_at_random() {
    let seeds: u64 = std::env::var("PN_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(20);
    let mut seen: BTreeMap<&'static str, usize> = Default::default();
    for seed in 1..=seeds {
        let _home = Home::new();
        let d = dir("random");
        let mut g = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let files: Vec<PathBuf> = (0..3).map(|k| d.join(format!("f{k}.pounce"))).collect();
        files.iter().enumerate().for_each(|(k, f)| drop(Document::new(film(&format!("f{k}"))).save(Some(f)).unwrap()));
        let (mut all, mut list, mut n): (Vec<Session>, List, usize) = (vec![], List::default(), 0);
        let mut log: Vec<String> = vec![];
        for step in 0..120 {
            let who = ["person", "agent:a", "agent:b"][g.n(3)];
            let pick = if all.is_empty() { None } else { Some(g.n(all.len())) };
            let op = ["begin", "edit", "edit", "edit", "save", "undo", "leave", "leave and discard", "crash", "end", "take up", "forget", "untitled", "save as", "saved by itself"][g.n(15)];
            let f = files[g.n(files.len())].clone();
            match (op, pick) {
                ("begin", _) if all.len() < 4 => all.push(Session { who, doc: open(&f), text: None, taken: None }),
                ("untitled", _) if all.len() < 4 => all.push(Session { who, doc: Arc::new(Document::new(film("untitled"))), text: None, taken: None }),
                ("edit", Some(i)) => {
                    let s = &mut all[i];
                    n += 1;
                    let t = format!("{} {seed}.{n}", s.who.trim_start_matches("agent:"));
                    edit(&s.doc, s.who, &t);
                    s.text = Some(t);
                    keep(&s.doc).unwrap();
                }
                ("undo", Some(i)) => {
                    let s = &mut all[i];
                    if acting_as(s.who, || s.doc.undo()) {
                        keep(&s.doc);
                        s.text = s.doc.dirty().then(|| s.doc.snapshot().notes.to_string());
                    }
                }
                ("save" | "saved by itself", Some(i)) if all[i].doc.path().is_some() => {
                    let s = &mut all[i];
                    let r = acting_as(s.who, || if op == "save" { s.doc.save_over(None) } else { s.doc.save_by_itself() });
                    if r.is_ok() {
                        list.saved.insert(s.doc.snapshot().notes.to_string());
                        if let Some(t) = s.text.take() {
                            list.out.remove(&t);
                            list.copies.insert(t);
                        }
                        if let Some(t) = s.taken.take() {
                            list.out.remove(&t);
                            list.copies.insert(t);
                        }
                        assert!(!s.doc.dirty());
                    }
                }
                ("save as", Some(i)) => {
                    let s = &mut all[i];
                    let to = d.join(format!("as{step}.pounce"));
                    if acting_as(s.who, || s.doc.save(Some(&to))).is_ok() {
                        list.saved.insert(s.doc.snapshot().notes.to_string());
                        for t in [s.text.take(), s.taken.take()].into_iter().flatten() {
                            list.out.remove(&t);
                            list.copies.insert(t);
                        }
                    }
                }
                ("leave" | "leave and discard", Some(i)) => {
                    let s = &mut all[i];
                    let next = if g.n(3) == 0 { Ready::new(film("next")) } else { Ready::read(&f).unwrap() };
                    if op == "leave" {
                        let k = s.doc.prepare_autosave(None).unwrap();
                        let kept = k.map(|k| s.doc.keep_now(k).unwrap());
                        let copy = s.text == s.taken && kept.is_none();
                        assert!(copy || kept.as_deref().map(note) == s.text, "seed {seed} step {step}: what is told to be kept is that state");
                        list.out.extend(s.text.take());
                    } else {
                        let to = s.doc.give_up().unwrap();
                        assert!(s.text == s.taken && to.is_none() || to.as_deref().map(note) == s.text, "seed {seed} step {step} {log:?}");
                        if let Some(t) = s.text.take() {
                            // (what it was taken up from is still there)
                            if s.taken.as_ref() != Some(&t) {
                                list.words.insert(t);
                            }
                        }
                    }
                    s.taken = None;
                    s.doc.switch(next);
                }
                ("crash" | "end", Some(i)) => {
                    let s = all.remove(i);
                    if op == "end" {
                        keep(&s.doc);
                    }
                    list.out.extend(s.text);
                }
                ("take up", Some(i)) => {
                    let v: Vec<Work> = unsaved::all().into_iter().filter(|w| w.open.is_none()).collect();
                    if !v.is_empty() {
                        let w = &v[g.n(v.len())];
                        let s = &mut all[i];
                        if let Some(k) = s.doc.prepare_autosave(Some(&w.file)).unwrap() {
                            s.doc.keep_now(k).unwrap();
                        }
                        list.out.extend(s.text.take());
                        let t = note(&w.file);
                        match &w.of {
                            Some(f) if g.n(2) == 0 && f.exists() => s.doc.switch(Ready::again(&w.file, f).unwrap()),
                            _ => s.doc.recover(&w.file).unwrap(),
                        }
                        keep(&s.doc);
                        assert!(w.file.exists() && s.doc.snapshot().notes == t);
                        (s.text, s.taken) = (Some(t.clone()), Some(t));
                    }
                }
                ("forget", _) if g.n(3) == 0 => {
                    let v: Vec<Work> = unsaved::all();
                    if !v.is_empty() {
                        let w = &v[g.n(v.len())];
                        let t = note(&w.file);
                        match unsaved::forget(&w.file) {
                            Ok(to) => {
                                assert!(w.open.is_none() && note(&to) == t);
                                // (there may be a second one of it that nobody has open)
                                if !unsaved::all().iter().any(|w| w.open.is_none() && note(&w.file) == t) {
                                    list.out.remove(&t);
                                    list.words.insert(t);
                                }
                            }
                            Err(_) => assert!(w.open.is_some()),
                        }
                    }
                }
                _ => continue,
            }
            *seen.entry(op).or_default() += 1;
            log.push(format!("{op} {pick:?}"));
            // everything that is in no file is there
            let v = unsaved::all();
            let there = texts(&v);
            // (what two have taken up and not changed is in the file of the one that has saved it, or where what was thrown away lies)
            let looked = |s: &&Session| !(s.text == s.taken && s.text.as_ref().is_some_and(|t| list.saved.contains(t) || list.words.contains(t)));
            for t in list.out.iter().chain(all.iter().filter(looked).filter_map(|s| s.text.as_ref())) {
                assert!(there.contains_key(t), "seed {seed} step {step} ({op}): {t} is gone\n{log:#?}");
            }
            // it is named with its file, and nothing is named that is in a file
            let open: BTreeSet<&String> = all.iter().filter_map(|s| s.text.as_ref()).collect();
            for f in &files {
                for w in unsaved::of_file(f) {
                    let t = note(&w.file);
                    assert!(list.out.contains(&t) || list.copies.contains(&t) || open.contains(&t), "seed {seed} step {step} ({op}): {t} is named and is in a file, or was thrown away");
                    assert!(w.open.is_none() && w.edits.is_some_and(|n| n > 0) && !w.who.is_empty(), "{w:?}");
                }
            }
            for w in v.iter().filter(|w| w.open.is_none() && list.out.contains(&note(&w.file))) {
                if let Some(f) = w.of.as_ref().filter(|f| files.contains(f) && !note(&w.file).is_empty() && !list.saved.contains(&note(&w.file))) {
                    assert!(unsaved::of_file(f).iter().any(|x| note(&x.file) == note(&w.file)), "seed {seed} step {step} ({op}): {} is not named", note(&w.file));
                }
            }
        }
        drop(all);
        // what was thrown away is kept for a while
        let removed: BTreeSet<String> = std::fs::read_dir(support_dir().join("Removed")).into_iter().flatten().flatten().map(|e| note(&e.path())).collect();
        for t in &list.words {
            assert!(removed.contains(t), "seed {seed}: {t}");
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
    assert!(seen.len() == 13 && seen.values().all(|n| *n > 5), "{seen:?}");
}

// ------------------------------------------------------------------ killed
/// What a session does, with what it has said to be in no file (a line each time: "+" it is, "-" it is in a file or was thrown away).
fn act(d: &Path) {
    let f = d.join("film.pounce");
    let say = |l: &str| {
        use std::io::Write;
        writeln!(std::fs::File::options().append(true).create(true).open(d.join("said")).unwrap(), "{l}").unwrap()
    };
    let doc = Arc::new(Document::default());
    doc.open(&f).unwrap();
    for n in 0..2 {
        edit(&doc, "agent:lin", &format!("lin {n}"));
        keep(&doc).unwrap();
        say(&format!("+lin {n}"));
        if n == 0 {
            say("-lin 0")
        }
    }
    // goes away and comes back
    let k = doc.prepare_autosave(None).unwrap().unwrap();
    doc.keep_now(k).unwrap();
    doc.switch(Ready::new(film("other")));
    edit(&doc, "agent:lin", "other");
    keep(&doc).unwrap();
    say("+other");
    let k = doc.prepare_autosave(None).unwrap().unwrap();
    doc.keep_now(k).unwrap();
    doc.open(&f).unwrap();
    edit(&doc, "person", "ana 0");
    keep(&doc).unwrap();
    say("+ana 0");
    say("-ana 0 saved");
    doc.save(None).unwrap();
    edit(&doc, "person", "ana 1");
    keep(&doc).unwrap();
    say("+ana 1");
    // taken back
    say("-ana 1");
    doc.undo();
    keep(&doc);
    // takes up what was left, goes on with it, and saves
    let w = unsaved::of_file(&f).into_iter().find(|w| note(&w.file) == "lin 1").unwrap();
    doc.switch(Ready::again(&w.file, &f).unwrap());
    keep(&doc).unwrap();
    say("+lin 1");
    say("-lin 1 saved");
    doc.save(None).unwrap();
    // throws one away
    let w = unsaved::all().into_iter().find(|w| note(&w.file) == "other").unwrap();
    say("-other");
    unsaved::forget(&w.file).unwrap();
    edit(&doc, "agent:mo", "mo");
    keep(&doc).unwrap();
    say("+mo");
}
#[test]
fn the_child() {
    let (Some(d), Ok(n)) = (std::env::var_os("PN_KILL_DIR"), std::env::var("PN_KILL_AT")) else { return };
    fault::die_at(n.parse().unwrap());
    act(Path::new(&d));
    fault::die_at(0);
}
#[test]
fn killed_at_every_step() {
    let mut steps = 0;
    for at in 1..2000u64 {
        let d = dir("kill");
        let home = Home::new();
        Document::new(film("film")).save(Some(&d.join("film.pounce"))).unwrap();
        let s = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "the_child", "--quiet"])
            .env("PN_KILL_DIR", &d)
            .env("PN_KILL_AT", at.to_string())
            .env("POUNCE_HOME", home.path())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap();
        let (mut out, mut last) = (BTreeSet::new(), String::new());
        for l in std::fs::read_to_string(d.join("said")).unwrap_or_default().lines() {
            let t = l[1..].trim_end_matches(" saved").to_string();
            last = l.to_string();
            if l.starts_with('+') { drop(out.insert(t)) } else { drop(out.remove(&t)) }
        }
        let v = unsaved::all();
        let there = texts(&v);
        for t in &out {
            assert!(there.contains_key(t), "step {at}: {t} is gone; {last}; {there:?}");
        }
        // while it is being saved it is in the one or in the other
        let f = d.join("film.pounce");
        if let Some(t) = last.strip_prefix('-').and_then(|l| l.strip_suffix(" saved")) {
            assert!(there.contains_key(t) || note(&f) == t, "step {at}: {t} is neither in the file nor kept");
        }
        // thrown away: it is kept for a while
        if last == "-other" {
            let aside = std::fs::read_dir(support_dir().join("Removed")).into_iter().flatten().flatten().any(|e| note(&e.path()) == "other");
            assert!(there.contains_key("other") || aside, "step {at}");
        }
        // the next one is told of it, and writes over nothing
        let named: BTreeSet<String> = unsaved::of_file(&f).iter().map(|w| note(&w.file)).collect();
        for t in out.iter().filter(|t| *t != "other") {
            assert!(named.contains(t), "step {at}: {t} is not named: {named:?}");
        }
        let now = note(&f);
        assert!(!named.contains(&now) || now.is_empty(), "step {at}: {now} is in the file and is named");
        let before: BTreeMap<PathBuf, Vec<u8>> = v.iter().map(|w| (w.file.clone(), std::fs::read(&w.file).unwrap())).collect();
        let next = open(&f);
        edit(&next, "agent:next", "next");
        keep(&next).unwrap();
        next.save(None).unwrap();
        for (p, b) in &before {
            assert!(std::fs::read(p).ok().as_ref() == Some(b), "step {at}: {}", p.display());
        }
        drop(next);
        std::fs::remove_dir_all(&d).unwrap();
        if s.signal() != Some(9) {
            assert!(s.success(), "step {at}: {s}");
            break;
        }
        steps = at;
    }
    assert!(steps > 70, "{steps}");
}
/// Many of them, and large ones, hold nobody up: what is read of them is bounded, and is read once.
#[test]
fn many_and_large_ones_hold_nobody_up() {
    let _home = Home::new();
    let d = dir("large");
    let f = d.join("film.pounce");
    Document::new(film("film")).save(Some(&f)).unwrap();
    // 1 MB each
    let large: String = (0..20_000).map(|n| format!("line {n} of a very long note that somebody wrote\n")).collect();
    for k in 0..60 {
        let x = open(&f);
        acting_as("agent:a", || x.edit("note", "", |p| { p.notes = format!("{k} {large}"); Ok(()) })).unwrap();
        let a = keep(&x).unwrap();
        set(&a, ago(1000 + k));
        drop(x);
    }
    for k in 0..300 {
        let x = Arc::new(Document::new(film("m")));
        edit(&x, "agent:a", &format!("{k}"));
        keep(&x).unwrap();
    }
    // somebody has saved since: each is compared with that
    set(&f, SystemTime::now() + Duration::from_secs(5));
    let time = |f: &dyn Fn() -> usize| {
        let t = std::time::Instant::now();
        let n = f();
        (n, t.elapsed().as_secs_f64())
    };
    let (n, first) = time(&|| unsaved::of_file(&f).len());
    let (m, again) = time(&|| unsaved::of_file(&f).len());
    let (k, all) = time(&|| unsaved::lost().len());
    eprintln!("{first:.3} {again:.3} {all:.3} s");
    assert!(first.max(again).max(all) < 20.0, "{first} {again} {all}");
    assert!((n, m, k) == (60, 60, 360), "{n} {m} {k}");
}

/// What is kept is streamed, and to the byte what a tree of values would be: short floats, texts of every kind, a project with everything in it.
#[test]
fn unsaved_work_is_written_as_its_tree_of_values() {
    let mut p = Project { name: "Wörter \u{1f3ac} \"quoted\" \\ \u{2028}".into(), uuid: new_uuid(), ..Default::default() };
    let media = p.add_media(MediaItem { name: "a/b\n.mov".into(), path: "/nowhere/a.mov".into(), ..Default::default() });
    let rate = FrameRate::new(24000, 1001);
    let mut n = Node { id: p.new_id(), inputs: vec![0], ..Default::default() };
    n.params.set_f(schemas::node(), "exposure", 0.1).unwrap();
    n.params.set(schemas::node(), "gain", [1.1, 0.3, 1.0 / 3.0, 1e-7], None).unwrap();
    n.curves.y = vec![[0.0, 0.0], [0.3, 0.27], [1.0, 1.0]];
    let grade = Grade { output: n.id, nodes: vec![n], ..Default::default() };
    let mut clip = Clip { id: p.new_id(), media, name: "片段".into(), dur: rate.from_frame(101), grade: Some(Arc::new(grade)), ..Default::default() };
    clip.video.set(schemas::clip_video(), "zoom", [1.1, 0.7, 0.0, 0.0], None).unwrap();
    clip.video.add_key(schemas::clip_video(), "opacity", Keyframe::new(rate.from_frame(3), 33.3)).unwrap();
    let t = Track { id: p.new_id(), clips: vec![Arc::new(clip)], height: 61.7, ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { name: "T".into(), rate, width: 1920, height: 1080, video: vec![Arc::new(t)], ..Default::default() });
    let about = serde_json::json!({"session": "x", "edits": 3, "who": ["a", 0.1]});
    let b = serialize::journal_bytes(&about, &p).unwrap();
    assert!(b == serialize::journal_tree(&about, &p).unwrap(), "{}", String::from_utf8_lossy(&b));
    let v: serde_json::Value = serde_json::from_slice(&b).unwrap();
    assert_eq!((v.as_object().unwrap().keys().next().unwrap().as_str(), &v["journal"]), ("journal", &about));
    // what is taken up again is what a file of it would be, to the last bit of a float
    let back = serialize::project_from_str(std::str::from_utf8(&b).unwrap(), None).unwrap();
    let saved = serialize::project_from_str(&serialize::project_bytes(&p, None).unwrap(), None).unwrap();
    assert_eq!((&back.name, &back.media, &back.sequences), (&saved.name, &saved.media, &saved.sequences));
    let zoom = |p: &Project| p.sequences.values().next().unwrap().video[0].clips[0].video.v2(schemas::clip_video(), schemas::clip_video().find("zoom").unwrap(), Time::ZERO);
    assert_eq!((zoom(&back).x, zoom(&back).y), (1.1, 0.7));
}
