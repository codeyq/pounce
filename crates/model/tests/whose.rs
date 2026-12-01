//! Whose work that is in no file is (docs/PROJECT_FORMAT.md, "Whose it is"; J1 to J3 of V-6, round 18): every row of the table with real files, then
//! films that are copied, renamed, moved, deleted, brought back, written by other programs and by versions before, at random, against an oracle that
//! knows the truth.
use pn_base::*;
use pn_model::saves::{self, Found};
use pn_model::unsaved;
use pn_model::*;
use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn dir(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-whose-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn new(f: &Path, text: &str) {
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    let mut p = Project { name: "film".into(), notes: text.into(), ..Default::default() };
    p.add_sequence(Sequence::default());
    Document::new(p).save(Some(f)).unwrap();
}
fn edit(d: &Document, who: &str, text: &str) {
    acting_as(who, || d.edit("note", "", |p| { p.notes = text.into(); Ok(()) })).unwrap()
}
fn open(f: &Path) -> Arc<Document> {
    let d = Arc::new(Document::default());
    d.open(f).unwrap();
    d
}
/// A session that saves and ends.
fn saves(f: &Path, who: &str, texts: &[&str]) {
    let d = open(f);
    for t in texts {
        edit(&d, who, t);
        acting_as(who, || d.save(None)).unwrap();
    }
}
/// A session that edits and ends without saving: its work.
fn left(f: &Path, text: &str) -> PathBuf {
    let d = open(f);
    edit(&d, "agent:lin", text);
    d.autosave().unwrap().unwrap()
}
fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    let _ = std::fs::remove_file(to);
    std::fs::copy(from, to).unwrap();
}
/// A folder with everything in it, as the Finder copies it.
fn copy_all(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let t = to.join(e.file_name());
        if e.path().is_dir() {
            copy_all(&e.path(), &t)
        } else {
            std::fs::copy(e.path(), t).unwrap();
        }
    }
}
/// Another program writes the file anew: under another number.
fn written_anew(f: &Path, bytes: &[u8]) {
    let part = f.with_extension("sync-part");
    std::fs::write(&part, bytes).unwrap();
    std::fs::rename(part, f).unwrap()
}
/// A version before (preview-13): states go to the folder of that name, whosever that is, and nothing says whose they are.
fn saved_by_old(f: &Path, text: &str) {
    let b = serialize::saves_of(f);
    std::fs::create_dir_all(&b).unwrap();
    for n in (1..5).rev() {
        let _ = std::fs::rename(b.join(format!("{n}.pounce")), b.join(format!("{}.pounce", n + 1)));
    }
    std::fs::copy(f, b.join("1.pounce")).unwrap();
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(f).unwrap()).unwrap();
    v["notes"] = text.into();
    written_anew(f, serde_json::to_string_pretty(&v).unwrap().as_bytes())
}
/// Work of a version before says nothing but the place.
fn by_old(work: &Path) {
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(work).unwrap()).unwrap();
    let path = v["journal"]["path"].clone();
    v["journal"] = serde_json::json!({"path": path, "at": 1, "pid": 999_999, "boot": "x", "by": "agent"});
    std::fs::write(work, v.to_string()).unwrap()
}
#[derive(Copy, Clone, Debug, PartialEq)]
enum Said {
    Own,
    Perhaps,
    Not,
}
use Said::*;
fn said(film: &Path, work: &Path) -> Said {
    // (as it is asked: by who opens the film)
    let _ = Ready::read(film);
    match unsaved::of_file(film).iter().find(|w| w.file == work) {
        None => Not,
        Some(w) => if w.sure { Own } else { Perhaps },
    }
}
/// What it is taken for, seen from the work: one film, or several that it may be.
fn found(work: &Path) -> (Option<PathBuf>, BTreeSet<PathBuf>) {
    let Found { film, maybe, .. } = saves::found(work).unwrap();
    (film, maybe.into_iter().collect())
}
fn note(f: &Path) -> String {
    serialize::load_project(f).map(|p| p.notes.to_string()).unwrap_or_default()
}
/// What each film says, and what the work says: the same.
#[track_caller]
fn rows(name: &str, work: &Path, want: &[(&Path, Said)]) {
    let is: Vec<(&Path, Said)> = want.iter().map(|w| (w.0, said(w.0, work))).collect();
    assert_eq!(is, want, "{name}");
    let (film, maybe) = found(work);
    let own = want.iter().find(|w| w.1 == Own).map(|w| w.0.to_path_buf());
    assert_eq!(film, own, "{name}: {maybe:?}");
    let perhaps: BTreeSet<PathBuf> = want.iter().filter(|w| w.1 == Perhaps).map(|w| w.0.to_path_buf()).collect();
    assert_eq!(maybe, perhaps, "{name}");
}
struct Place {
    _home: Home,
    d: PathBuf,
    f: PathBuf,
}
impl Place {
    fn new(n: &str) -> Place {
        let home = Home::new();
        let d = dir(n);
        let f = d.join("films/f.pounce");
        new(&f, "f0");
        Place { _home: home, d, f }
    }
    fn at(&self, n: &str) -> PathBuf {
        self.d.join(n)
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.d);
    }
}
const SEVEN: [&str; 8] = ["s1", "s2", "s3", "s4", "s5", "s6", "s7", "s8"];

// ------------------------------------------------------------------ a: the number
#[test]
fn the_very_file() {
    // at its place, with a copy beside it, one elsewhere, and one that was saved since
    let p = Place::new("a1");
    let (c, e, g) = (p.at("films/f copy.pounce"), p.at("else/f.pounce"), p.at("films/g.pounce"));
    let w = left(&p.f, "work");
    for x in [&c, &e, &g] {
        copy(&p.f, x)
    }
    saves(&g, "person", &["g1"]);
    rows("at its place", &w, &[(&p.f, Own), (&c, Not), (&e, Not), (&g, Not)]);
    // renamed, and a copy takes its name
    let done = p.at("films/done.pounce");
    std::fs::rename(&p.f, &done).unwrap();
    rows("renamed", &w, &[(&done, Own), (&c, Not), (&e, Not), (&g, Not)]);
    copy(&c, &p.f);
    rows("renamed, and a copy in its place", &w, &[(&p.f, Not), (&done, Own), (&c, Not)]);
    saves(&p.f, "person", &["other1", "other2"]);
    rows("the copy was saved", &w, &[(&p.f, Not), (&done, Own), (&c, Not)]);
    // moved to a folder that nobody knows
    let far = p.at("far/away/x.pounce");
    std::fs::create_dir_all(far.parent().unwrap()).unwrap();
    std::fs::rename(&done, &far).unwrap();
    rows("moved", &w, &[(&p.f, Not), (&far, Own), (&c, Not)]);
    // another program changes it in its place
    let mut b = std::fs::read(&far).unwrap();
    b.push(b'\n');
    std::fs::write(&far, &b).unwrap();
    rows("changed in its place", &w, &[(&far, Own), (&p.f, Not)]);
}

// ------------------------------------------------------------------ b: the line has the pair
/// J2: with an identical copy in the folder, as soon as anybody has saved it once. J1: and when its states have turned out what the work was begun from.
#[test]
fn a_film_that_went_on() {
    for copies in 1..=2 {
        let p = Place::new(&format!("b{copies}"));
        let w = left(&p.f, "work");
        let all = [p.at("films/f copy.pounce"), p.at("films/f copy 2.pounce")];
        for c in &all[..copies] {
            copy(&p.f, c)
        }
        for k in 0..SEVEN.len() {
            let who = ["person", "agent:mo"][k % 2];
            saves(&p.f, who, &[SEVEN[k]]);
            let mut want = vec![(p.f.as_path(), Own)];
            want.extend(all[..copies].iter().map(|c| (c.as_path(), Not)));
            rows(&format!("{copies} copies, {} saves", k + 1), &w, &want);
        }
        // moved to where nobody has seen it: it is found by the number of its folder
        let far = p.at("far/x.pounce");
        std::fs::create_dir_all(far.parent().unwrap()).unwrap();
        std::fs::rename(&p.f, &far).unwrap();
        assert_eq!(found(&w), (Some(far.clone()), BTreeSet::new()));
        std::fs::rename(&far, &p.f).unwrap();
        // the copy is saved, too
        saves(&all[0], "person", &["c1", "c2"]);
        rows("the copy was saved", &w, &[(&p.f, Own), (&all[0], Not)]);
        // and the film renamed and saved
        let done = p.at("films/done.pounce");
        std::fs::rename(&p.f, &done).unwrap();
        rows("renamed", &w, &[(&done, Own), (&all[0], Not)]);
        saves(&done, "person", &["d1"]);
        rows("renamed and saved", &w, &[(&done, Own), (&all[0], Not)]);
        std::fs::rename(&all[0], &p.f).unwrap();
        rows("the copy in its place", &w, &[(&done, Own), (&p.f, Not)]);
        saves(&p.f, "person", &["e1"]);
        rows("the copy in its place was saved", &w, &[(&done, Own), (&p.f, Not)]);
    }
}
/// The template in the folder of the job; the work was begun before the first save of the job.
#[test]
fn a_copy_of_a_template() {
    let p = Place::new("template");
    let (t, job) = (p.f.clone(), p.at("films/job.pounce"));
    saves(&t, "person", &["t1"]);
    copy(&t, &job);
    let w = left(&job, "work");
    rows("at once", &w, &[(&job, Own), (&t, Not)]);
    for k in SEVEN {
        saves(&job, "person", &[k]);
        rows(k, &w, &[(&job, Own), (&t, Not)]);
    }
    // the next job of the same name
    let done = p.at("films/job-done.pounce");
    std::fs::rename(&job, &done).unwrap();
    copy(&t, &job);
    rows("the next job", &w, &[(&done, Own), (&job, Not), (&t, Not)]);
    saves(&job, "person", &["j1"]);
    saves(&done, "person", &["d1"]);
    rows("both saved since", &w, &[(&done, Own), (&job, Not), (&t, Not)]);
    let w2 = left(&job, "work of the second");
    saves(&job, "person", &SEVEN);
    rows("the second one's", &w2, &[(&done, Not), (&job, Own), (&t, Not)]);
    rows("the first one's", &w, &[(&done, Own), (&job, Not), (&t, Not)]);
    // ten jobs, each with work from before its first save, all renamed, all saved
    let mut all = vec![];
    for k in 0..10 {
        let d = p.at(&format!("films/ten-{k}.pounce"));
        std::fs::rename(&job, p.at(&format!("films/aside-{k}.pounce"))).ok();
        copy(&t, &job);
        let w = left(&job, &format!("ten{k}"));
        std::fs::rename(&job, &d).unwrap();
        all.push((d, w));
    }
    for (d, _) in &all {
        saves(d, "person", &["x1"]);
    }
    for (k, (d, w)) in all.iter().enumerate() {
        assert_eq!(all.iter().map(|x| said(&x.0, w)).collect::<Vec<_>>(), (0..10).map(|n| if n == k { Own } else { Not }).collect::<Vec<_>>(), "{}", d.display());
        assert_eq!(found(w), (Some(d.clone()), BTreeSet::new()));
    }
}
fn line(f: &Path) -> String {
    let mut v: Vec<PathBuf> = std::fs::read_dir(f.parent().unwrap()).unwrap().flatten().map(|e| e.path().join("line")).filter(|l| l.is_file()).collect();
    v.retain(|l| std::fs::read_to_string(l.with_file_name("of")).is_ok_and(|o| o.lines().nth(1) == f.file_name().unwrap().to_str()));
    // (of several of one name the newest)
    v.sort_by_key(|l| std::fs::metadata(l).unwrap().modified().unwrap());
    v.last().map_or(String::new(), |l| std::fs::read_to_string(l).unwrap().lines().map(|l| if l.contains(' ') { l.split(' ').next().unwrap().parse::<u64>().map_or_else(|_| l.split(' ').next().unwrap().to_string(), |_| "state".into()) } else { l.into() }).collect::<Vec<_>>().join(" "))
}
/// Whoever saves a film first, its line is whole from its beginning: it is not taken for another one of its identity.
#[test]
fn whoever_saves_it_first() {
    for who in ["agent:lin", "person", "cli", "window", "recovered"] {
        let home = Home::new();
        let p = Place { _home: home, d: dir(&format!("first-{}", who.replace(':', "-"))), f: PathBuf::new() };
        let (f, c) = (p.at("job 1/f.pounce"), p.at("job 2/f.pounce"));
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        let mut q = Project { name: "film".into(), ..Default::default() };
        q.add_sequence(Sequence::default());
        let d = Document::new(q);
        match who {
            // a window saves what an agent has edited
            "window" => {
                edit(&d, "agent:lin", "f0");
                acting_as("person", || d.save(Some(&f))).unwrap();
            }
            // work that has no film of its own any more
            "recovered" => {
                let first = p.at("gone/f.pounce");
                new(&first, "g0");
                let w = left(&first, "f0");
                std::fs::remove_dir_all(first.parent().unwrap()).unwrap();
                d.switch(Ready::unsaved(&w).unwrap());
                acting_as("agent:lin", || d.save(Some(&f))).unwrap();
            }
            _ => {
                edit(&d, who, "f0");
                acting_as(who, || d.save(Some(&f))).unwrap();
            }
        }
        drop(d);
        assert!(!line(&f).contains('?'), "{who}: {}", line(&f));
        saves(&f, "agent:lin", &["s1", "s2"]);
        assert!(!line(&f).contains('?') && !line(&f).contains("from"), "{who}: {}", line(&f));
        // the folder of the job is copied, with its states; both go on
        copy_all(f.parent().unwrap(), c.parent().unwrap());
        open(&c);
        saves(&c, "agent:mo", &["c1", "c2"]);
        let w = left(&c, "work");
        saves(&c, "agent:mo", &["c3"]);
        saves(&f, "agent:lin", &["s3"]);
        rows(who, &w, &[(&c, Own), (&f, Not)]);
        // the copy is deleted, and the film is put where it was
        std::fs::remove_dir_all(c.parent().unwrap()).unwrap();
        rows(&format!("{who}, the copy is gone"), &w, &[(&f, Not)]);
        std::fs::rename(f.parent().unwrap(), c.parent().unwrap()).unwrap();
        rows(&format!("{who}, the film in its place"), &w, &[(&c, Perhaps)]);
    }
    // a line that cannot be read may say anything: the film is not another one
    {
        use std::os::unix::fs::PermissionsExt;
        let p = Place::new("first-shut");
        let w = left(&p.f, "work");
        saves(&p.f, "agent:lin", &["s1"]);
        let l = serialize::saves_of(&p.f).join("line");
        let chmod = |m: u32| std::fs::set_permissions(&l, std::fs::Permissions::from_mode(m)).unwrap();
        chmod(0);
        let is = said(&p.f, &w);
        chmod(0o644);
        assert!(is != Not && said(&p.f, &w) == Own, "{is:?}");
    }
    // its name is taken by another one of its identity, and it is saved there with a word
    let p = Place::new("first-another");
    let g = p.at("films/g.pounce");
    saves(&p.f, "agent:lin", &["s1"]);
    let d = open(&p.f);
    edit(&d, "agent:lin", "s2");
    std::fs::rename(&p.f, &g).unwrap();
    copy(&g, &p.f);
    saves(&p.f, "agent:mo", &["x1"]);
    d.save_over(None).unwrap();
    assert!(!line(&p.f).contains('?') && !line(&p.f).is_empty(), "{}", line(&p.f));
}
/// What Pounce itself does with a film leaves its line one line: no state becomes another file's, and nothing is missing.
#[test]
fn what_pounce_writes_anew() {
    let p = Place::new("anew");
    saves(&p.f, "agent:lin", &["s1", "s2", "s3"]);
    let w = left(&p.f, "work");
    let ok = |what: &str, f: &Path, gaps: usize| {
        let l = line(f);
        assert!(!l.contains("from") && l.matches('?').count() == gaps && l.starts_with("begun"), "{what}: {l}");
    };
    // an older version in its place
    let state = serialize::saves_of(&p.f).join("2.pounce");
    let d = Arc::new(Document::default());
    d.switch(Ready::older(&p.f, &state).unwrap());
    edit(&d, "agent:lin", "v1");
    acting_as("agent:lin", || d.save(None)).unwrap();
    ok("an older version", &p.f, 0);
    drop(d);
    // a service writes it anew between two saves of one session
    let d = open(&p.f);
    for k in ["a1", "a2"] {
        edit(&d, "agent:lin", k);
        acting_as("agent:lin", || d.save_over(None)).unwrap();
        written_anew(&p.f, &std::fs::read(&p.f).unwrap());
    }
    ok("written anew in a session", &p.f, 0);
    // moved while it is open
    let g = p.at("there/g.pounce");
    std::fs::create_dir_all(g.parent().unwrap()).unwrap();
    edit(&d, "agent:lin", "a3");
    let _ = d.save_over(None);
    ok("saved", &p.f, 0);
    std::fs::rename(&p.f, &g).unwrap();
    edit(&d, "agent:lin", "a4");
    acting_as("agent:lin", || d.save(None)).unwrap();
    ok("moved while it is open", &g, 0);
    drop(d);
    // two names of one file are separated
    std::fs::hard_link(&g, p.at("there/link.pounce")).unwrap();
    let d = open(&g);
    edit(&d, "person", "b1");
    acting_as("person", || d.save_over(None)).unwrap();
    ok("hard links", &g, 0);
    drop(d);
    std::fs::remove_file(p.at("there/link.pounce")).unwrap();
    // work is put back over a newer film
    let y = Arc::new(Document::default());
    y.switch(Ready::unsaved(&w).unwrap());
    acting_as("agent:mo", || y.save_over(Some(&g))).unwrap();
    ok("work put back", &g, 0);
    drop(y);
    // a state of it is opened as a copy, and saved over it
    let state = serialize::saves_of(&g).join("2.pounce");
    let y = Arc::new(Document::default());
    y.switch(Ready::read(&state).unwrap());
    edit(&y, "agent:mo", "c1");
    acting_as("agent:mo", || y.save_over(Some(&g))).unwrap();
    ok("a state put back", &g, 0);
    drop(y);
    // another program has changed it meanwhile: that is missing, once
    let d = open(&g);
    let other = std::fs::read_to_string(&g).unwrap().replace("\"c1\"", "\"by hand\"");
    std::fs::write(&g, other).unwrap();
    edit(&d, "agent:lin", "d1");
    acting_as("agent:lin", || d.save_over(None)).unwrap();
    ok("changed on disk", &g, 1);
    drop(d);
    // deleted while it is open, and made again
    let d = open(&g);
    edit(&d, "agent:lin", "e1");
    std::fs::remove_file(&g).unwrap();
    acting_as("agent:lin", || d.save_over(None)).unwrap();
    ok("made again", &g, 1);
}
/// The whole folder was copied, hidden folders too: both lines have it.
#[test]
fn a_folder_that_was_copied_with_its_states() {
    for (copy_saved, film_saved) in [(false, false), (true, false), (false, true), (true, true)] {
        let p = Place::new(&format!("folder-{copy_saved}-{film_saved}"));
        saves(&p.f, "person", &["s1", "s2"]);
        let w = left(&p.f, "work");
        saves(&p.f, "person", &["s3"]);
        let c = p.at("films copy/f.pounce");
        copy_all(p.f.parent().unwrap(), c.parent().unwrap());
        if copy_saved {
            saves(&c, "person", &["c1", "c2", "c3", "c4", "c5", "c6", "c7"])
        }
        if film_saved {
            saves(&p.f, "person", &["s4"])
        }
        rows("both there", &w, &[(&p.f, Own), (&c, Not)]);
        // the film is renamed: it is known by its number all the same
        let done = p.at("films/done.pounce");
        std::fs::rename(&p.f, &done).unwrap();
        if film_saved {
            saves(&done, "person", &["d1"])
        }
        rows("renamed", &w, &[(&done, Own), (&c, Not)]);
        // it is gone: nobody can tell whether the copy is meant
        std::fs::remove_file(&done).unwrap();
        rows("deleted", &w, &[(&c, Perhaps)]);
    }
}

// ------------------------------------------------------------------ c: the line has the hash
/// A sync service writes the file anew, with what it held: no gap, however often.
#[test]
fn a_file_that_is_written_anew_as_it_was() {
    let p = Place::new("sync");
    let c = p.at("films/f copy.pounce");
    let w0 = left(&p.f, "work0");
    copy(&p.f, &c);
    written_anew(&p.f, &std::fs::read(&p.f).unwrap());
    // (its line has not begun, and a copy has the same content)
    rows("before any save", &w0, &[(&p.f, Perhaps), (&c, Not)]);
    // (nor has a new copy, which nobody can tell from it: whoever has the folder is it, from the first save on)
    std::fs::remove_file(&c).unwrap();
    rows("alone", &w0, &[(&p.f, Perhaps)]);
    let mut all = vec![];
    for k in SEVEN {
        saves(&p.f, "person", &[k]);
        written_anew(&p.f, &std::fs::read(&p.f).unwrap());
        all.push(left(&p.f, &format!("work {k}")));
        written_anew(&p.f, &std::fs::read(&p.f).unwrap());
    }
    copy(&p.f, &c);
    let line = std::fs::read_to_string(serialize::saves_of(&p.f).join("line")).unwrap();
    assert!(!line.contains('?') && !line.contains("from"), "{line}");
    for w in &all {
        rows("with a copy", w, &[(&p.f, Own), (&c, Not)]);
    }
    // all of that in a row, and then renamed and saved
    let done = p.at("films/done.pounce");
    std::fs::remove_file(&c).unwrap();
    std::fs::rename(&p.f, &done).unwrap();
    saves(&done, "person", &["d1"]);
    copy(&done, &c);
    // (another number, another place, the same content: a copy of one that was deleted looks like it)
    for w in &all {
        rows("renamed", w, &[(&done, Perhaps), (&c, Perhaps)]);
    }
}
/// The same after it was renamed; and of two folders that say that they are of it, the one that lies where it says comes along.
#[test]
fn renamed_and_written_anew() {
    let p = Place::new("renamed-sync");
    let (done, c) = (p.at("films/done.pounce"), p.at("films/f copy.pounce"));
    saves(&p.f, "person", &["s1"]);
    let w = left(&p.f, "work");
    saves(&p.f, "person", &["s2"]);
    std::fs::rename(&p.f, &done).unwrap();
    saves(&done, "person", &["s3"]);
    for k in ["s4", "s5", "s6"] {
        written_anew(&done, &std::fs::read(&done).unwrap());
        saves(&done, "person", &[k]);
    }
    copy(&done, &c);
    let line = std::fs::read_to_string(serialize::saves_of(&done).join("line")).unwrap();
    assert!(!line.contains('?') && !line.contains("from"), "{line}");
    rows("renamed and written anew", &w, &[(&done, Own), (&c, Not)]);
    // the folder is copied with its states, and then the film moved
    std::fs::remove_file(&c).unwrap();
    let along = p.at("films copy");
    copy_all(done.parent().unwrap(), &along);
    open(&along.join("done.pounce"));
    std::fs::remove_file(along.join("done.pounce")).unwrap();
    let there = p.at("there/done.pounce");
    std::fs::create_dir_all(there.parent().unwrap()).unwrap();
    std::fs::rename(&done, &there).unwrap();
    saves(&there, "person", &["s7"]);
    assert!(serialize::saves_of(&there).is_dir() && !serialize::saves_of(&done).exists() && serialize::saves_of(&along.join("done.pounce")).is_dir());
}
/// An older state comes back to the place (Time Machine, a version control system).
#[test]
fn an_older_state_at_the_place() {
    let p = Place::new("older");
    let c = p.at("films/f copy.pounce");
    let w0 = left(&p.f, "work0");
    saves(&p.f, "person", &["s1", "s2"]);
    let old = std::fs::read(&p.f).unwrap();
    let w2 = left(&p.f, "work2");
    saves(&p.f, "person", &["s3", "s4", "s5", "s6", "s7", "s8"]);
    let w8 = left(&p.f, "work8");
    copy(&p.f, &c);
    written_anew(&p.f, &old);
    for (w, n) in [(&w0, "0"), (&w2, "2"), (&w8, "8")] {
        rows(n, w, &[(&p.f, Own), (&c, Not)]);
    }
    saves(&p.f, "person", &["t1"]);
    for (w, n) in [(&w0, "0"), (&w2, "2"), (&w8, "8")] {
        rows(&format!("{n}, saved"), w, &[(&p.f, Own), (&c, Not)]);
    }
}
/// On another volume, with its folder: alone, beside another one, with a copy at the place.
#[test]
fn on_another_volume() {
    for (case, n) in [("alone", 1), ("two", 2)] {
        let p = Place::new(&format!("volume-{n}"));
        let disks: Vec<PathBuf> = (0..n).map(|k| p.at(&format!("disk{k}"))).collect();
        for d in &disks {
            std::fs::create_dir_all(d).unwrap();
            sys::pretend_volume(d, Some(&d.display().to_string()));
        }
        saves(&p.f, "person", &["s1", "s2"]);
        let w = left(&p.f, "work");
        saves(&p.f, "person", &["s3"]);
        for d in &disks {
            copy_all(p.f.parent().unwrap(), &d.join("films"));
        }
        let at = |k: usize| disks[k].join("films/f.pounce");
        let mut want = vec![(p.f.clone(), Own)];
        want.extend((0..n).map(|k| (at(k), Not)));
        rows(case, &w, &want.iter().map(|x| (x.0.as_path(), x.1)).collect::<Vec<_>>());
        // (they are found where somebody had them open)
        for k in 0..n {
            open(&at(k));
        }
        std::fs::remove_dir_all(p.f.parent().unwrap()).unwrap();
        if n == 1 {
            rows("alone, the old one is gone", &w, &[(&at(0), Own)]);
            saves(&at(0), "person", &["t1"]);
            rows("and saved", &w, &[(&at(0), Own)]);
            // a safety copy of the film in its old place
            copy(&at(0), &p.f);
            rows("a copy in the old place", &w, &[(&at(0), Perhaps), (&p.f, Perhaps)]);
            std::fs::remove_dir_all(p.f.parent().unwrap()).unwrap();
            rows("it is gone", &w, &[(&at(0), Own)]);
        } else {
            rows("two, the old one is gone", &w, &[(&at(0), Perhaps), (&at(1), Perhaps)]);
        }
    }
    // the file alone, as it is: a copy whose original was deleted looks like it
    let p = Place::new("volume-file");
    let disk = p.at("disk");
    std::fs::create_dir_all(&disk).unwrap();
    sys::pretend_volume(&disk, Some("the disk"));
    saves(&p.f, "person", &["s1"]);
    let w = left(&p.f, "work");
    let g = disk.join("f.pounce");
    copy(&p.f, &g);
    open(&g);
    rows("the film is there", &w, &[(&p.f, Own), (&g, Not)]);
    std::fs::remove_file(&p.f).unwrap();
    rows("alone on another volume", &w, &[(&g, Perhaps)]);
    // saved there: its folder goes on from the one that it has left
    let p = Place::new("volume-chain");
    let disk = p.at("disk");
    std::fs::create_dir_all(&disk).unwrap();
    sys::pretend_volume(&disk, Some("the other disk"));
    saves(&p.f, "person", &["s1"]);
    let w = left(&p.f, "work");
    saves(&p.f, "person", &["s2", "s3"]);
    let g = disk.join("f.pounce");
    copy(&p.f, &g);
    open(&g);
    std::fs::remove_file(&p.f).unwrap();
    fault::arm(&format!("another volume {}", serialize::saves_of(&p.f).display()), 2);
    saves(&g, "person", &["x1", "x2"]);
    assert!(serialize::saves_of(&p.f).is_dir() && serialize::saves_of(&g).is_dir());
    rows("saved on another volume", &w, &[(&g, Own)]);
    // something else of it is at the place: the one on the other volume fits better, and may be the film
    let p = Place::new("volume-better");
    let disk = p.at("disk");
    std::fs::create_dir_all(&disk).unwrap();
    sys::pretend_volume(&disk, Some("the better disk"));
    let (g, c) = (disk.join("f.pounce"), p.at("films/c.pounce"));
    let w = left(&p.f, "work");
    copy(&p.f, &g);
    open(&g);
    let other = std::fs::read_to_string(&p.f).unwrap().replace("\"f0\"", "\"by hand\"");
    written_anew(&p.f, other.as_bytes());
    copy(&p.f, &c);
    rows("better elsewhere", &w, &[(&p.f, Perhaps), (&g, Perhaps), (&c, Not)]);
    // the very file in the Trash, and its folder copied to another volume before
    let p = Place::new("volume-trash");
    let disk = p.at("disk");
    std::fs::create_dir_all(&disk).unwrap();
    sys::pretend_volume(&disk, Some("the third disk"));
    saves(&p.f, "person", &["s1"]);
    let w = left(&p.f, "work");
    copy_all(p.f.parent().unwrap(), &disk.join("films"));
    let g = disk.join("films/f.pounce");
    open(&g);
    std::fs::create_dir_all(p.at(".Trash")).unwrap();
    std::fs::rename(&p.f, p.at(".Trash/f.pounce")).unwrap();
    rows("thrown away", &w, &[(&g, Perhaps)]);
}

// ------------------------------------------------------------------ d, e, f
#[test]
fn a_copy_is_no_film() {
    // deleted, and a copy elsewhere, touched and not
    for touched in [false, true] {
        let p = Place::new(&format!("copy-{touched}"));
        let c = p.at("else/f.pounce");
        saves(&p.f, "person", &["s1"]);
        let w = left(&p.f, "work");
        copy(&p.f, &c);
        open(&c);
        if touched {
            saves(&c, "person", &["c1"])
        }
        std::fs::remove_file(&p.f).unwrap();
        rows("deleted", &w, &[(&c, Perhaps)]);
        // put into its place
        std::fs::rename(&c, &p.f).unwrap();
        if !touched {
            rows("put into its place", &w, &[(&p.f, Own)]);
        }
    }
    // deleted, and something of it that is older than anything that it was saved as has its place: a new job from the template
    let p = Place::new("copy-first");
    let first = std::fs::read(&p.f).unwrap();
    let w0 = left(&p.f, "work0");
    saves(&p.f, "person", &["s1", "s2"]);
    let w2 = left(&p.f, "work2");
    std::fs::remove_file(&p.f).unwrap();
    std::fs::write(&p.f, first).unwrap();
    for w in [&w0, &w2] {
        rows("a new one in its place", w, &[(&p.f, Perhaps)]);
    }
    saves(&p.f, "person", &["x1"]);
    for w in [&w0, &w2] {
        rows("which was saved", w, &[(&p.f, Perhaps)]);
    }
    // to the Trash, and a copy of it put into its place
    for saved in [0, 1, 8] {
        let p = Place::new(&format!("trash-{saved}"));
        let c = p.at("films/f copy.pounce");
        let w = left(&p.f, "work");
        copy(&p.f, &c);
        for k in &SEVEN[..saved] {
            saves(&p.f, "person", &[k])
        }
        let bin = p.at(".Trash/f.pounce");
        std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
        std::fs::rename(&p.f, &bin).unwrap();
        std::fs::rename(&c, &p.f).unwrap();
        assert_eq!((said(&p.f, &w), found(&w).0), (Perhaps, None), "{saved} saves");
    }
}
#[test]
fn nothing_is_known() {
    // work of a version before
    let p = Place::new("old-work");
    let c = p.at("films/f copy.pounce");
    saves(&p.f, "person", &["s1"]);
    let w = left(&p.f, "work");
    by_old(&w);
    rows("alone", &w, &[(&p.f, Own)]);
    copy(&p.f, &c);
    rows("with a copy", &w, &[(&p.f, Perhaps), (&c, Not)]);
    std::fs::remove_file(&p.f).unwrap();
    rows("gone", &w, &[(&c, Perhaps)]);
    // of a version that says the number and the content, and not the volume
    let p = Place::new("old-header");
    let c = p.at("films/f copy.pounce");
    let w = left(&p.f, "work");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&w).unwrap()).unwrap();
    v["journal"].as_object_mut().unwrap().remove("from").unwrap();
    assert!(v["journal"]["file"].is_array() && v["journal"]["base"].is_string());
    std::fs::write(&w, v.to_string()).unwrap();
    copy(&p.f, &c);
    rows("number and content", &w, &[(&p.f, Own), (&c, Not)]);
    saves(&p.f, "person", &SEVEN);
    let done = p.at("films/done.pounce");
    std::fs::rename(&p.f, &done).unwrap();
    rows("number and content, saved", &w, &[(&done, Own), (&c, Not)]);
    // begun from a state that a version before has saved and replaced: nobody has seen that
    let p = Place::new("old-gap");
    let c = p.at("films/f copy.pounce");
    saves(&p.f, "person", &["s1"]);
    saved_by_old(&p.f, "o1");
    let w = left(&p.f, "work");
    for k in SEVEN {
        saved_by_old(&p.f, k)
    }
    saves(&p.f, "person", &SEVEN);
    assert!(std::fs::read_to_string(serialize::saves_of(&p.f).join("line")).unwrap().contains("\n?\n"));
    rows("in a gap", &w, &[(&p.f, Own)]);
    copy(&p.f, &c);
    rows("in a gap, with a copy", &w, &[(&p.f, Perhaps), (&c, Not)]);
    // a film that a version before has saved: its line has a gap
    for copied in [false, true] {
        let p = Place::new(&format!("old-saves-{copied}"));
        let c = p.at("films/f copy.pounce");
        let w0 = left(&p.f, "work0");
        saves(&p.f, "person", &["s1", "s2"]);
        let w2 = left(&p.f, "work2");
        if copied {
            copy(&p.f, &c)
        }
        saved_by_old(&p.f, "o1");
        for (w, n) in [(&w0, "0"), (&w2, "2")] {
            rows(n, w, &[(&p.f, Own)]);
        }
        for k in ["o2", "o3", "o4", "o5", "o6", "o7", "o8"] {
            saved_by_old(&p.f, k)
        }
        for (w, n) in [(&w0, "0"), (&w2, "2")] {
            rows(&format!("{n}, after eight of those"), w, &[(&p.f, Own)]);
        }
        let w8 = left(&p.f, "work8");
        // and both in turn
        for k in 0..4 {
            saves(&p.f, "person", &[&format!("n{k}")]);
            saved_by_old(&p.f, &format!("m{k}"));
        }
        for (w, n) in [(&w0, "0"), (&w2, "2"), (&w8, "8")] {
            rows(&format!("{n}, in turn"), w, &[(&p.f, Own)]);
            if copied {
                assert_eq!(said(&c, w), Not);
            }
        }
        // its states are its own, whoever saved between, and nothing of them was lost
        assert_eq!(std::fs::read_dir(p.f.parent().unwrap()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".saves")).count(), 1);
    }
    // another program has written the film, and nothing of it was ever Pounce's
    let p = Place::new("other");
    let c = p.at("films/f copy.pounce");
    let w = left(&p.f, "work");
    let other = std::fs::read_to_string(&p.f).unwrap().replace("\"f0\"", "\"by hand\"");
    written_anew(&p.f, other.as_bytes());
    rows("alone", &w, &[(&p.f, Perhaps)]);
    copy(&p.f, &c);
    rows("with a copy", &w, &[(&p.f, Perhaps), (&c, Not)]);
}
/// Its line is whole and has another beginning.
#[test]
fn another_film() {
    let p = Place::new("another");
    let (disk, g) = (p.at("disk"), p.at("disk/f.pounce"));
    std::fs::create_dir_all(&disk).unwrap();
    saves(&p.f, "person", &["s1", "s2"]);
    let t = std::fs::read(&p.f).unwrap();
    saves(&p.f, "person", &["s3"]);
    let w = left(&p.f, "work");
    std::fs::rename(&p.f, &g).unwrap();
    // the next one in its place, of an older state
    std::fs::write(&p.f, t).unwrap();
    saves(&p.f, "person", &["x1", "x2"]);
    rows("both there", &w, &[(&g, Own), (&p.f, Not)]);
    // the film cannot be reached: it is said at the place
    std::fs::remove_file(&g).unwrap();
    rows("nobody fits", &w, &[(&p.f, Perhaps)]);
}
/// A place that cannot be looked at may have it.
#[test]
fn a_place_that_cannot_be_looked_at() {
    use std::os::unix::fs::PermissionsExt;
    let p = Place::new("shut");
    let c = p.at("else/films/f.pounce");
    saves(&p.f, "person", &["s1"]);
    let w = left(&p.f, "work");
    copy_all(p.f.parent().unwrap(), c.parent().unwrap());
    sys::pretend_volume(&p.at("else"), Some("else"));
    open(&c);
    let d = p.f.parent().unwrap().to_path_buf();
    std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0)).unwrap();
    let is = (said(&c, &w), found(&w).0);
    std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(is, (Perhaps, None));
    rows("again", &w, &[(&p.f, Own), (&c, Not)]);
}

// ------------------------------------------------------------------ round 19
/// K1: a place that is filled anew from a template. The film that was there went on, and nobody has opened it where it is now.
#[test]
fn a_new_file_at_an_old_place() {
    for (n, after) in [(1, false), (8, false), (1, true)] {
        for how in ["folder renamed", "folder moved", "film renamed, saved and moved", "another disk", "file to another disk", "deleted", "Trash"] {
            let name = format!("week-{n}-{after}-{}", how.replace([' ', ','], "-"));
            let p = Place::new(&name);
            let (t, week) = (p.f.clone(), p.at("This week/f.pounce"));
            saves(&t, "person", &["t1"]);
            copy(&t, &week);
            if after {
                saves(&week, "person", &["a1"]);
            }
            let w = left(&week, "work");
            saves(&week, "person", &SEVEN[..n.min(7)]);
            let old = p.at("This week");
            let disk = p.at("disk");
            std::fs::create_dir_all(&disk).unwrap();
            sys::pretend_volume(&disk, Some(&format!("disk of {name}")));
            let now = match how {
                "folder renamed" => {
                    std::fs::rename(&old, p.at("Week 47")).unwrap();
                    Some(p.at("Week 47/f.pounce"))
                }
                "folder moved" => {
                    std::fs::create_dir_all(p.at("Done/2026")).unwrap();
                    std::fs::rename(&old, p.at("Done/2026/Week 47")).unwrap();
                    Some(p.at("Done/2026/Week 47/f.pounce"))
                }
                "film renamed, saved and moved" => {
                    std::fs::rename(&week, old.join("week 47.pounce")).unwrap();
                    saves(&old.join("week 47.pounce"), "person", &["r1"]);
                    std::fs::create_dir_all(p.at("Done")).unwrap();
                    std::fs::rename(old.join("week 47.pounce"), p.at("Done/week 47.pounce")).unwrap();
                    Some(p.at("Done/week 47.pounce"))
                }
                "another disk" => {
                    copy_all(&old, &disk.join("Week 47"));
                    std::fs::remove_dir_all(&old).unwrap();
                    Some(disk.join("Week 47/f.pounce"))
                }
                "file to another disk" => {
                    copy(&week, &disk.join("f.pounce"));
                    std::fs::remove_file(&week).unwrap();
                    Some(disk.join("f.pounce"))
                }
                "Trash" => {
                    std::fs::create_dir_all(p.at(".Trash")).unwrap();
                    std::fs::rename(&old, p.at(".Trash/This week")).unwrap();
                    None
                }
                _ => {
                    std::fs::remove_dir_all(&old).unwrap();
                    None
                }
            };
            copy(&t, &week);
            let here = now.as_ref().is_some_and(|f| !f.starts_with(&disk));
            assert_eq!(said(&week, &w), if here { Not } else { Perhaps }, "{name}");
            assert_eq!(found(&w).0, now.clone().filter(|_| here), "{name}");
            saves(&week, "person", &["n1", "n2"]);
            assert_eq!(said(&week, &w), if here { Not } else { Perhaps }, "{name}, saved");
            // and opened where it is
            if let Some(f) = &now {
                let is = said(f, &w);
                assert!(is == Own || is == Perhaps && how == "file to another disk", "{name}: {is:?}");
                assert!(said(&week, &w) != Own, "{name}");
            }
        }
    }
}
/// A film of a version before was renamed to a name whose folder is another's: its states come along, and stay its own.
#[test]
fn states_of_a_version_before_come_along() {
    let p = Place::new("old-renamed");
    let g = p.at("films/g.pounce");
    for t in ["o1", "o2", "o3"] {
        saved_by_old(&p.f, t)
    }
    // the name has been another film's
    new(&g, "g0");
    saves(&g, "person", &["g1", "g2"]);
    std::fs::rename(&g, p.at("films/g before.pounce")).unwrap();
    std::fs::rename(&p.f, &g).unwrap();
    saves(&g, "agent:mo", &["s1", "s2"]);
    let own: BTreeSet<String> = saves::all(&g, Some(&identity::identity(&g).unwrap().0)).into_iter().filter(|d| d.1).flat_map(|d| std::fs::read_dir(d.0).unwrap().flatten().collect::<Vec<_>>()).map(|e| note(&e.path())).filter(|n| !n.is_empty()).collect();
    assert_eq!(own, ["f0", "o1", "o2", "o3", "s1"].iter().map(|s| s.to_string()).collect::<BTreeSet<_>>());
    let folders = std::fs::read_dir(p.at("films")).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(".g.pounce.") && e.path().is_dir()).count();
    assert_eq!(folders, 2, "its own, and the other one's");
}
/// A place has more than one spelling: what was read by a link, and written by another program, is at its place.
#[test]
fn a_place_by_another_name() {
    let p = Place::new("spelling");
    let link = p.at("link");
    std::os::unix::fs::symlink(p.at("films"), &link).unwrap();
    saves(&p.f, "person", &["s1", "s2"]);
    saves(&link.join("f.pounce"), "person", &["s3"]);
    let w = left(&link.join("f.pounce"), "work");
    written_anew(&p.f, &std::fs::read(&p.f).unwrap());
    assert_eq!((said(&p.f, &w), said(&link.join("f.pounce"), &w)), (Own, Own));
    saves(&p.f, "person", &["s4"]);
    assert_eq!(said(&p.f, &w), Own);
    assert!(!line(&p.f).contains('?') && !line(&p.f).contains("from"), "{}", line(&p.f));
}
/// What lies at the place, with or without states there, is not the film when the library knows better.
#[test]
fn what_the_library_knows() {
    // the film was seen elsewhere since it left its folder: what has its content lies there as a copy
    let p = Place::new("knows-away");
    saves(&p.f, "person", &["s1", "s2"]);
    let w = left(&p.f, "work");
    let (c, g) = (p.at("copies/f.pounce"), p.at("else/f.pounce"));
    copy(&p.f, &c);
    std::fs::create_dir_all(g.parent().unwrap()).unwrap();
    std::fs::rename(&p.f, &g).unwrap();
    assert_eq!(said(&g, &w), Own);
    copy(&c, &p.f);
    rows("both there", &w, &[(&g, Own), (&p.f, Not)]);
    std::fs::remove_file(&g).unwrap();
    assert_eq!(said(&p.f, &w), Perhaps);
    // a new file at the place that a version before has saved: nothing is known of its past, but its folder is not the film's
    let p = Place::new("knows-folder");
    let first = std::fs::read(&p.f).unwrap();
    saves(&p.f, "person", &["s1", "s2"]);
    let w = left(&p.f, "work");
    std::fs::remove_dir_all(p.at("films")).unwrap();
    std::fs::create_dir_all(p.at("films")).unwrap();
    std::fs::write(&p.f, first).unwrap();
    saved_by_old(&p.f, "o1");
    saves(&p.f, "person", &["x1"]);
    assert_eq!(said(&p.f, &w), Perhaps);
}
/// K6: a copy that is made again keeps its identity; what is another film's copy, or no copy, gets a new one.
#[test]
fn a_copy_keeps_its_identity() {
    let p = Place::new("copy-uuid");
    let of = |f: &Path| identity::identity(f).unwrap().0;
    let (film, other) = (of(&p.f), new_uuid());
    assert!(saves::copy_uuid(&p.at("films/none.pounce"), &film) != film && saves::copy_uuid(&p.f, &film) != film);
    saves::copied(&film, &other);
    assert_eq!((saves::copy_uuid(&p.f, &other), saves::copy_uuid(&p.f, &new_uuid()) == film), (film, false));
}
/// K2: the film is on another disk, and not saved there yet; a safety copy, or the template, lies where it was.
#[test]
fn a_film_that_went_and_a_copy_that_stays() {
    let p = Place::new("went");
    let (disk, c) = (p.at("disk"), p.at("films/f copy.pounce"));
    std::fs::create_dir_all(&disk).unwrap();
    sys::pretend_volume(&disk, Some("the disk it went to"));
    let w = left(&p.f, "work");
    copy(&p.f, &c);
    saves(&p.f, "person", &["s1"]);
    let g = disk.join("f.pounce");
    copy(&p.f, &g);
    std::fs::remove_file(&p.f).unwrap();
    rows("not saved there", &w, &[(&g, Perhaps), (&c, Perhaps)]);
}
/// K3: what was done again and saved is in the film, however often it was saved since.
#[test]
fn work_that_was_done_again() {
    for (how, sessions) in [("sessions", true), ("one session", false)] {
        let p = Place::new(&format!("again-{sessions}"));
        let w = left(&p.f, "the same edit");
        saves(&p.f, "agent:mo", &["the same edit"]);
        if sessions {
            for k in 0..9 {
                saves(&p.f, "person", &[&format!("n{k}")]);
                assert_eq!(said(&p.f, &w), Not, "{how} {k}");
            }
        } else {
            saves(&p.f, "person", &["n0", "n1", "n2", "n3", "n4", "n5", "n6", "n7", "n8"]);
        }
        assert_eq!(said(&p.f, &w), Not, "{how}");
        // what is in no state of it is told of
        let w2 = left(&p.f, "another edit");
        saves(&p.f, "person", &SEVEN);
        assert_eq!((said(&p.f, &w), said(&p.f, &w2)), (Not, Own), "{how}");
        // and another film of its identity has not got it
        let c = p.at("films/f copy.pounce");
        copy(&p.f, &c);
        let w3 = left(&c, "the same edit");
        assert_eq!(said(&c, &w3), Own, "{how}: it was made after that");
    }
}

// ------------------------------------------------------------------ how it was opened
/// J3: what the work was made from is not what the film held: that is kept apart, whoever puts the work there.
#[test]
fn work_on_a_version_that_was_brought_back() {
    for how in ["restored", "restored, and taken up again", "restored and undone", "older", "film"] {
        let p = Place::new(&format!("how-{}", how.replace([' ', ','], "-")));
        saves(&p.f, "person", &["s1", "s2", "ana"]);
        let state = serialize::saves_of(&p.f).join("2.pounce");
        let x = match how {
            "older" => {
                let d = Arc::new(Document::default());
                d.switch(Ready::older(&p.f, &state).unwrap());
                d
            }
            _ => open(&p.f),
        };
        if how.starts_with("restored") {
            edit(&x, "agent:lin", "s1");
            x.brought_back();
        }
        if how.ends_with("undone") {
            acting_as("agent:lin", || x.undo());
        }
        edit(&x, "agent:lin", "work");
        let mut w = x.autosave().unwrap().unwrap();
        drop(x);
        assert_eq!(said(&p.f, &w), Own, "{how}");
        if how.ends_with("again") {
            let y = Arc::new(Document::default());
            y.switch(Ready::unsaved(&w).unwrap());
            edit(&y, "agent:mo", "more");
            w = y.autosave().unwrap().unwrap();
            drop(y);
            let c = p.at("films/f copy.pounce");
            copy(&p.f, &c);
            rows(how, &w, &[(&p.f, Own), (&c, Not)]);
        }
        let y = Arc::new(Document::default());
        y.switch(Ready::unsaved(&w).unwrap());
        y.save_over(Some(&p.f)).unwrap();
        let apart = y.kept_apart();
        assert_eq!(apart.as_deref().map(note), (!matches!(how, "film" | "restored and undone")).then(|| "ana".to_string()), "{how}");
    }
}

/// J4: what is kept and cannot be read is said. J5: states that were kept in a folder which cannot be written stay the film's.
#[test]
fn what_cannot_be_read_or_written() {
    use std::os::unix::fs::PermissionsExt;
    let chmod = |f: &Path, m: u32| std::fs::set_permissions(f, std::fs::Permissions::from_mode(m)).unwrap();
    let p = Place::new("shut-work");
    let w = left(&p.f, "work");
    assert!(unsaved::unread().is_empty());
    let whole = std::fs::read(&w).unwrap();
    chmod(&w, 0);
    assert_eq!((unsaved::unread(), unsaved::all().len()), (vec![w.clone()], 0));
    chmod(&w, 0o644);
    for n in [0, 200] {
        std::fs::write(&w, &whole[..n]).unwrap();
        assert_eq!(unsaved::unread(), [w.clone()], "{n} bytes");
    }
    std::fs::write(&w, &whole).unwrap();
    chmod(w.parent().unwrap(), 0);
    let is = unsaved::unread();
    chmod(w.parent().unwrap(), 0o755);
    assert_eq!((is, unsaved::unread().len(), unsaved::all().len()), (vec![w.parent().unwrap().to_path_buf()], 0, 1));
    // a film that somebody has put there is no work, and can be read
    copy(&p.f, &w.with_file_name("film.pounce"));
    assert!(unsaved::unread().is_empty());
    // a folder of another account
    saves(&p.f, "person", &["s1", "s2"]);
    let w = left(&p.f, "work2");
    let dir = serialize::saves_of(&p.f);
    chmod(&dir, 0o555);
    saves(&p.f, "person", &["s3", "s4"]);
    let states = |f: &Path| -> BTreeSet<String> {
        let v = saves::all(f, Some(&identity::identity(f).unwrap().0)).into_iter().filter(|d| d.1).flat_map(|d| std::fs::read_dir(d.0).unwrap().flatten().collect::<Vec<_>>());
        v.map(|e| e.path()).filter(|f| f.extension().is_some_and(|x| x == "pounce")).map(|f| note(&f)).collect()
    };
    let all = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<BTreeSet<_>>();
    assert_eq!(states(&p.f), all(&["f0", "s1", "s2", "s3"]));
    let c = p.at("films/f copy.pounce");
    copy(&p.f, &c);
    rows("not written", &w, &[(&p.f, Own), (&c, Not)]);
    chmod(&dir, 0o755);
    saves(&p.f, "person", &["s5"]);
    assert_eq!(states(&p.f), all(&["f0", "s1", "s2", "s3", "s4"]));
    rows("written again", &w, &[(&p.f, Own), (&c, Not)]);
    // renamed and saved
    let done = p.at("films/done.pounce");
    std::fs::rename(&p.f, &done).unwrap();
    saves(&done, "person", &["s6"]);
    assert_eq!(states(&done), all(&["f0", "s1", "s2", "s3", "s4", "s5"]));
    rows("renamed", &w, &[(&done, Own), (&c, Not)]);
}

/// The same with a real version before (preview-13, 45592313), both ways and in turn: PN_OLD is a program of that code, `old save|left|open film text…`
/// (`open` says what is in it, `left` where its work is).
#[test]
#[ignore = "needs a program of a version before: PN_OLD"]
fn with_a_version_before() {
    let program = std::env::var("PN_OLD").expect("PN_OLD");
    for copied in [false, true] {
        let p = Place::new(&format!("real-old-{copied}"));
        let home = p._home.path().to_path_buf();
        let old = |op: &str, f: &Path, texts: &[&str]| -> String {
            let o = std::process::Command::new(&program).arg(op).arg(f).args(texts).env("POUNCE_HOME", &home).output().unwrap();
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
            String::from_utf8_lossy(&o.stdout).trim().into()
        };
        let c = p.at("films/f copy.pounce");
        let w0 = left(&p.f, "work0");
        saves(&p.f, "person", &["s1", "s2"]);
        assert_eq!(old("open", &p.f, &[]), "s2");
        let w2 = left(&p.f, "work2");
        if copied {
            copy(&p.f, &c)
        }
        let dir = serialize::saves_of(&p.f);
        let kept = || std::fs::read_dir(&dir).unwrap().flatten().map(|e| (e.file_name(), std::fs::read(e.path()).unwrap())).collect::<BTreeMap<_, _>>();
        let before = kept();
        // the old one saves: what the new one keeps is as it was, byte for byte
        old("save", &p.f, &["o1", "o2"]);
        let after = kept();
        // (states are turned by their numbers)
        assert!(["of", "line"].iter().all(|n| after[std::ffi::OsStr::new(n)] == before[std::ffi::OsStr::new(n)]), "{:?} {:?}", before.keys(), after.keys());
        assert!(before.values().all(|b| after.values().any(|a| a == b)), "{:?}", after.keys());
        assert_eq!(note(&p.f), "o2");
        for (w, n) in [(&w0, "0"), (&w2, "2")] {
            rows(n, w, &[(&p.f, Own)]);
            assert!(!copied || said(&c, w) == Not);
        }
        for k in 0..8 {
            old("save", &p.f, &[&format!("p{k}")]);
        }
        let w8 = left(&p.f, "work8");
        for k in 0..4 {
            saves(&p.f, "person", &[&format!("n{k}")]);
            assert_eq!(old("open", &p.f, &[]), format!("n{k}"));
            old("save", &p.f, &[&format!("m{k}")]);
            assert_eq!(note(&p.f), format!("m{k}"));
        }
        for (w, n) in [(&w0, "0"), (&w2, "2"), (&w8, "8")] {
            assert!(w.exists());
            rows(&format!("{n}, in turn"), w, &[(&p.f, Own)]);
            assert!(!copied || said(&c, w) == Not);
            // and the old one can read it
            assert!(old("open", w, &[]).starts_with("work"));
        }
        assert_eq!(std::fs::read_dir(p.f.parent().unwrap()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".saves")).count(), 1);
        // a state of each of the two is there
        let own: BTreeSet<String> = saves::all(&p.f, Some(&identity::identity(&p.f).unwrap().0)).into_iter().filter(|d| d.1).flat_map(|d| std::fs::read_dir(d.0).unwrap().flatten().collect::<Vec<_>>()).map(|e| note(&e.path())).collect();
        assert!(["m1", "m2", "n2", "n3"].iter().all(|t| own.contains(*t)), "{own:?}");
        // work of the old one: named at its place, with perhaps when there is a copy
        let w = PathBuf::from(old("left", &p.f, &["of the old one"]));
        assert_eq!(said(&p.f, &w), if copied { Perhaps } else { Own });
        assert!(!copied || said(&c, &w) == Not);
        let y = Arc::new(Document::default());
        y.switch(Ready::unsaved(&w).unwrap());
        y.save_over(Some(&p.f)).unwrap();
        assert_eq!((note(&p.f), y.kept_apart().map(|f| note(&f))), ("of the old one".into(), Some("m3".into())));
    }
}

// ------------------------------------------------------------------ at random
/// What is known of a file that nobody but the oracle knows.
#[allow(dead_code)]
#[derive(Clone, Debug)]
struct Truth {
    /// Which film it is; a copy is another one.
    film: u64,
    /// Pounce has saved it since it became one.
    touched: bool,
    /// Nothing but Pounce has written it, and it was renamed and moved only on its volume.
    plain: bool,
    /// Copied with its states.
    with_states: bool,
}
struct Left {
    work: PathBuf,
    film: u64,
    /// The path at which it was begun.
    at: PathBuf,
    text: String,
}
fn random(seed: u64) {
    let _home = Home::new();
    let d = dir(&format!("random-{seed}"));
    let mut r = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut roll = move |n: usize| {
        r ^= r << 13;
        r ^= r >> 7;
        r ^= r << 17;
        (r >> 11) as usize % n
    };
    let dirs: Vec<PathBuf> = ["a", "b", "a/c"].iter().map(|n| d.join(n)).collect();
    for x in &dirs {
        std::fs::create_dir_all(x).unwrap()
    }
    let bin = d.join(".Trash");
    std::fs::create_dir_all(&bin).unwrap();
    let names = ["job.pounce", "job copy.pounce", "done.pounce", "template.pounce"];
    let mut films: BTreeMap<PathBuf, Truth> = BTreeMap::new();
    // what is nowhere any more, and what lies in the Trash
    let mut trash: Vec<Truth> = vec![];
    let (mut left_v, mut next, mut log, mut n): (Vec<Left>, u64, Vec<String>, u64) = (vec![], 1, vec![], 0);
    // where each film has been
    let mut places: BTreeMap<u64, BTreeSet<PathBuf>> = BTreeMap::new();
    let first = dirs[0].join("template.pounce");
    new(&first, "t0");
    films.insert(first, Truth { film: 0, touched: true, plain: true, with_states: false });
    for step in 0..40 {
        let all: Vec<PathBuf> = films.keys().cloned().collect();
        let f = all[roll(all.len())].clone();
        let to = dirs[roll(dirs.len())].join(names[roll(names.len())]);
        n += 1;
        let op = roll(13);
        match op {
            0..=2 => {
                let k = if roll(4) == 0 { 8 } else { 1 + roll(2) };
                for j in 0..k {
                    saves(&f, ["person", "agent:mo"][roll(2)], &[&format!("s{n}-{j}")]);
                }
                log.push(format!("{step} save {} {k}", f.display()));
                films.get_mut(&f).unwrap().touched = true;
            }
            3..=5 => {
                let text = format!("w{n}");
                let work = left(&f, &text);
                log.push(format!("{step} left {} {text}", f.display()));
                left_v.push(Left { work, film: films[&f].film, at: f, text });
            }
            6 if !to.exists() => {
                copy(&f, &to);
                log.push(format!("{step} copy {} {}", f.display(), to.display()));
                films.insert(to, Truth { film: next, touched: false, plain: true, with_states: false });
                next += 1;
            }
            7..=8 if !to.exists() => {
                std::fs::rename(&f, &to).unwrap();
                log.push(format!("{step} rename {} {}", f.display(), to.display()));
                let t = films.remove(&f).unwrap();
                films.insert(to, t);
            }
            9 if films.len() > 2 => {
                let t = films.remove(&f).unwrap();
                if roll(2) == 0 {
                    std::fs::remove_file(&f).unwrap();
                    log.push(format!("{step} delete {}", f.display()));
                } else {
                    std::fs::rename(&f, bin.join(format!("{n}.pounce"))).unwrap();
                    log.push(format!("{step} trash {}", f.display()));
                    trash.push(t);
                }
            }
            10 => {
                written_anew(&f, &std::fs::read(&f).unwrap());
                log.push(format!("{step} written anew {}", f.display()));
                films.get_mut(&f).unwrap().plain = false;
            }
            11 => {
                saved_by_old(&f, &format!("o{n}"));
                log.push(format!("{step} saved by old {}", f.display()));
                films.get_mut(&f).unwrap().plain = false;
            }
            12 => {
                let into = d.join(format!("folder{n}"));
                copy_all(f.parent().unwrap(), &into);
                log.push(format!("{step} copied folder {} {}", f.parent().unwrap().display(), into.display()));
                let (from, inside): (PathBuf, Vec<PathBuf>) = (f.parent().unwrap().into(), films.keys().filter(|k| k.starts_with(f.parent().unwrap())).cloned().collect());
                for k in inside {
                    let t = films[&k].clone();
                    films.insert(into.join(k.strip_prefix(&from).unwrap()), Truth { film: next, touched: t.touched, plain: false, with_states: true });
                    next += 1;
                }
            }
            _ => {}
        }
        films.iter().for_each(|(f, t)| drop(places.entry(t.film).or_default().insert(f.clone())));
        // everything that is left, at every film
        let why = |what: &str, l: &Left, f: &Path| format!("seed {seed}, step {step}: {what}: work {} of film {} begun at {}, at {}\n{:#?}\n{}", l.text, l.film, l.at.display(), f.display(), films, log.join("\n"));
        // (what nobody has had open is not known)
        films.keys().for_each(|f| drop(Ready::read(f)));
        let told: BTreeMap<&PathBuf, Vec<(PathBuf, bool)>> = films.keys().map(|f| (f, unsaved::of_file(f).into_iter().map(|w| (w.file, w.sure)).collect())).collect();
        let said = |f: &PathBuf, work: &Path| told[f].iter().find(|w| w.0 == work).map_or(Not, |w| if w.1 { Own } else { Perhaps });
        for l in &left_v {
            let there: Vec<&PathBuf> = films.iter().filter(|x| x.1.film == l.film).map(|x| x.0).collect();
            let in_trash = trash.iter().any(|t| t.film == l.film);
            let mut sure = 0;
            for (f, t) in &films {
                let s = said(f, &l.work);
                sure += (s == Own) as usize;
                let same = t.film == l.film;
                // 1. never given to another film while its own is there, and never to a copy that nobody touched, but where it has the place of one that is gone
                let heir = there.is_empty() && !in_trash && *f == l.at;
                if s == Own && !same {
                    // (nor can anybody know one that was moved after another program wrote it: what has a place of it and its content is taken for it,
                    // and goes on as it)
                    let known = there.iter().any(|f| films[*f].plain) || trash.iter().any(|t| t.film == l.film && t.plain);
                    let lost = !known && places[&t.film].intersection(&places[&l.film]).next().is_some();
                    assert!(heir || lost || there.is_empty() && !in_trash && t.with_states, "{}", why("given to another", l, f));
                }
                // 2. never silent at its own place
                if same && *f == l.at {
                    // (but when another one is taken for it, for the same reason)
                    let taken = !t.plain && films.values().any(|x| x.film != l.film && places[&x.film].intersection(&places[&l.film]).next().is_some());
                    assert!(s != Not || taken, "{}", why("silent at its place", l, f));
                }
                // 3. known, as long as nothing but Pounce has written it
                if same && t.plain {
                    assert_eq!(s, Own, "{}", why("not known", l, f));
                }
                // never silent at all where it was begun by a version that says from what
                if same {
                    assert!(s != Not || !t.plain, "{}", why("silent", l, f));
                }
            }
            assert!(sure <= 1, "{}", why("two", l, &l.at));
            // and the work says the same
            let (film, maybe) = found(&l.work);
            let own: Vec<&PathBuf> = films.keys().filter(|f| said(f, &l.work) == Own).collect();
            let known = film.as_ref().filter(|f| !f.starts_with(&bin));
            assert_eq!(known.into_iter().collect::<Vec<_>>(), own, "{}", why("said otherwise", l, &l.at));
            assert!(film.is_none() || maybe.is_empty());
        }
    }
    std::fs::remove_dir_all(&d).unwrap();
}
#[test]
fn films_at_random() {
    let n = std::env::var("PN_SEEDS").ok().and_then(|s| s.parse().ok());
    let from = std::env::var("PN_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    // those that have found something once
    let found = [3, 6, 9, 10, 17, 18, 1001, 1034, 1038, 1053, 1061, 1103, 7009];
    for seed in (from..from + n.unwrap_or(0)).chain(found.into_iter().filter(|_| n.is_none())) {
        random(seed)
    }
}
/// Round 19: one film is asked at a time, by who opens it, and nobody has opened the others where they are now. Folders are renamed, places filled anew,
/// files swapped, thrown away and had back; `foreign`: another program writes films anew, and a version before saves them.
fn blind(seed: u64, foreign: bool) {
    let _home = Home::new();
    let d = dir(&format!("blind-{seed}-{foreign}"));
    let mut r = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut roll = move |n: usize| {
        r ^= r << 13;
        r ^= r >> 7;
        r ^= r << 17;
        (r >> 11) as usize % n
    };
    let week = d.join("This week");
    let bin = d.join(".Trash");
    for x in [&week, &bin, &d.join("Template"), &d.join("else")] {
        std::fs::create_dir_all(x).unwrap()
    }
    let names = ["f.pounce", "f copy.pounce", "done.pounce"];
    let hash = |f: &Path| hash64(&std::fs::read(f).unwrap(), 0);
    let mut films: BTreeMap<PathBuf, Truth> = BTreeMap::new();
    // in the Trash: from where; and what was deleted: the film, and what it held last
    let mut trash: BTreeMap<PathBuf, (PathBuf, Truth)> = BTreeMap::new();
    let mut gone: BTreeMap<u64, (u64, bool)> = BTreeMap::new();
    // what each film has held, and which deleted ones a film goes on as: something that one held lies where it was, as when a backup of the disk is put back
    let mut held: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
    let mut heirs: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
    let mut places: BTreeMap<u64, BTreeSet<PathBuf>> = BTreeMap::new();
    let (mut work, mut next, mut log): (Vec<Left>, u64, Vec<String>) = (vec![], 1, vec![]);
    let first = d.join("Template/f.pounce");
    new(&first, "t0");
    films.insert(first, Truth { film: 0, touched: true, plain: true, with_states: false });
    for n in 0..45 {
        let all: Vec<PathBuf> = films.keys().cloned().collect();
        let f = all[roll(all.len())].clone();
        let dirs: Vec<PathBuf> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_dir() && *p != bin).collect();
        let to = dirs[roll(dirs.len())].join(names[roll(names.len())]);
        match roll(if foreign { 14 } else { 12 }) {
            0..=2 => {
                let k = if roll(4) == 0 { 8 } else { 1 };
                (0..k).for_each(|j| saves(&f, ["person", "agent:mo"][roll(2)], &[&format!("s{n}-{j}")]));
                films.get_mut(&f).unwrap().touched = true;
                log.push(format!("{n} save {} {k}", f.display()));
            }
            3..=4 => {
                let text = format!("w{n}");
                work.push(Left { work: left(&f, &text), film: films[&f].film, at: f.clone(), text });
                log.push(format!("{n} left {}", f.display()));
            }
            5 if !to.exists() => {
                copy(&f, &to);
                films.insert(to.clone(), Truth { film: next, touched: false, plain: true, with_states: false });
                next += 1;
                log.push(format!("{n} copy {} {}", f.display(), to.display()));
            }
            // a new week
            6..=7 if films.keys().any(|k| k.starts_with(&week)) => {
                let into = d.join(format!("Week {n}"));
                std::fs::rename(&week, &into).unwrap();
                let moved: Vec<PathBuf> = films.keys().filter(|k| k.starts_with(&week)).cloned().collect();
                for k in moved {
                    let t = films.remove(&k).unwrap();
                    films.insert(into.join(k.file_name().unwrap()), t);
                }
                std::fs::create_dir_all(&week).unwrap();
                let from = films.keys().next().unwrap().clone();
                copy(&from, &week.join("f.pounce"));
                films.insert(week.join("f.pounce"), Truth { film: next, touched: false, plain: true, with_states: false });
                next += 1;
                log.push(format!("{n} new week, {} from {}", into.display(), from.display()));
            }
            8 if !to.exists() => {
                std::fs::rename(&f, &to).unwrap();
                let t = films.remove(&f).unwrap();
                films.insert(to.clone(), t);
                log.push(format!("{n} rename {} {}", f.display(), to.display()));
            }
            9 => {
                let g = all[roll(all.len())].clone();
                if g != f {
                    let part = d.join("swap.part");
                    std::fs::rename(&f, &part).unwrap();
                    std::fs::rename(&g, &f).unwrap();
                    std::fs::rename(&part, &g).unwrap();
                    let (a, b) = (films.remove(&f).unwrap(), films.remove(&g).unwrap());
                    films.insert(f.clone(), b);
                    films.insert(g.clone(), a);
                    log.push(format!("{n} swap {} {}", f.display(), g.display()));
                }
            }
            10 if films.len() > 2 => {
                let t = films.remove(&f).unwrap();
                if roll(2) == 0 {
                    gone.insert(t.film, (hash(&f), t.plain));
                    std::fs::remove_file(&f).unwrap();
                    log.push(format!("{n} delete {}", f.display()));
                } else {
                    let b = bin.join(format!("{n}.pounce"));
                    std::fs::rename(&f, &b).unwrap();
                    trash.insert(b, (f.clone(), t));
                    log.push(format!("{n} trash {}", f.display()));
                }
            }
            11 => {
                if let Some((b, (was, t))) = trash.iter().next().map(|x| (x.0.clone(), x.1.clone())).filter(|x| !x.1.0.exists() && x.1.0.parent().unwrap().is_dir()) {
                    std::fs::rename(&b, &was).unwrap();
                    trash.remove(&b);
                    log.push(format!("{n} back {}", was.display()));
                    films.insert(was, t);
                }
            }
            12 => {
                written_anew(&f, &std::fs::read(&f).unwrap());
                films.get_mut(&f).unwrap().plain = false;
                log.push(format!("{n} written anew {}", f.display()));
            }
            13 => {
                saved_by_old(&f, &format!("o{n}"));
                films.get_mut(&f).unwrap().plain = false;
                log.push(format!("{n} saved by old {}", f.display()));
            }
            _ => {}
        }
        films.iter().for_each(|(f, t)| drop(places.entry(t.film).or_default().insert(f.clone())));
        for (f, t) in &films {
            let h = hash(f);
            for g in gone.keys().filter(|g| places[*g].contains(f) && held[*g].contains(&h)) {
                heirs.entry(t.film).or_default().insert(*g);
            }
            held.entry(t.film).or_default().insert(h);
        }
        // one of them is opened; at the end all of them
        let all: Vec<PathBuf> = films.keys().cloned().collect();
        let asked: Vec<PathBuf> = if n == 44 { all } else { vec![all[roll(all.len())].clone()] };
        for f in &asked {
            let _ = Ready::read(f);
            log.push(format!("   asked {}", f.display()));
            let told: Vec<(PathBuf, bool)> = unsaved::of_file(f).into_iter().map(|w| (w.file, w.sure)).collect();
            let t = &films[f];
            for l in &work {
                let why = |what: &str| format!("blind {seed} {foreign}, step {n}: {what}: work {} of film {} begun at {}, at {}\n{films:#?}\n{trash:#?}\n{}", l.text, l.film, l.at.display(), f.display(), log.join("\n"));
                let s = told.iter().find(|w| w.0 == l.work).map_or(Not, |w| if w.1 { Own } else { Perhaps });
                let same = t.film == l.film;
                let there: Vec<&Truth> = films.values().chain(trash.values().map(|x| &x.1)).filter(|t| t.film == l.film).collect();
                // another program has written the film anew, and what has a place of it is taken for it
                let plain = there.iter().any(|t| t.plain) || gone.get(&l.film).is_some_and(|g| g.1);
                let lost = !plain && places[&t.film].intersection(&places[&l.film]).next().is_some();
                // (or the same thing lay there again and was saved by a version that keeps states by the name)
                let heir = there.is_empty() && (*f == l.at && foreign || heirs.get(&t.film).is_some_and(|h| h.contains(&l.film)));
                assert!(s != Own || same || lost || heir, "{}", why("given to another"));
                assert!(!same || !t.plain || s == Own, "{}", why(&format!("not known ({s:?})")));
                let taken = !t.plain && films.iter().any(|x| x.1.film != l.film && places[&x.1.film].intersection(&places[&l.film]).next().is_some());
                assert!(!same || *f != l.at || s != Not || taken, "{}", why("silent at its place"));
                // seen from the work: that film, or none
                if let Some(g) = found(&l.work).0.filter(|g| !g.starts_with(&bin)) {
                    let g = &films[&g];
                    let lost = !plain && places[&g.film].intersection(&places[&l.film]).next().is_some();
                    assert!(g.film == l.film || lost || there.is_empty(), "{}", why("found at another"));
                }
            }
        }
    }
    std::fs::remove_dir_all(&d).unwrap();
}
#[test]
fn films_that_nobody_has_opened() {
    let n = std::env::var("PN_SEEDS").ok().and_then(|s| s.parse().ok());
    let from = std::env::var("PN_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    // those that have found something once
    let found = [5, 128, 140, 165, 190, 195, 206, 211, 321, 343, 358, 675];
    for seed in (from..from + n.unwrap_or(0)).chain(found.into_iter().filter(|_| n.is_none())) {
        blind(seed, false);
        blind(seed, true);
    }
}
/// What a save adds is small, and a line has an end.
#[test]
fn a_line_is_bounded() {
    let p = Place::new("bounded");
    let w = left(&p.f, "work");
    saves(&p.f, "person", &["s1"]);
    let line = serialize::saves_of(&p.f).join("line");
    let bytes = || std::fs::metadata(&line).unwrap().len();
    let d = open(&p.f);
    let mut last = bytes();
    for k in 0..20 {
        edit(&d, "person", &format!("n{k}"));
        d.save(None).unwrap();
        assert!(bytes() - last <= 64, "{}", bytes() - last);
        last = bytes();
    }
    // four thousand saves
    let m = std::fs::metadata(&line).unwrap();
    let mut t = std::fs::read_to_string(&line).unwrap();
    for k in 0..6000u64 {
        t.push_str(&format!("{} {:016x}\n", m.ino() + 10_000 + k, hash64(&k.to_le_bytes(), 3)));
    }
    std::fs::write(&line, t).unwrap();
    edit(&d, "person", "after");
    d.save(None).unwrap();
    assert!(bytes() < 130_000, "{}", bytes());
    assert!(std::fs::read_to_string(&line).unwrap().contains(&format!("{:016x}", hash64(&5999u64.to_le_bytes(), 3))));
    let c = p.at("films/f copy.pounce");
    copy(&p.f, &c);
    // the beginning is there; what is not is a gap: it is at its place, and may be it
    rows("a long line", &w, &[(&p.f, Own), (&c, Not)]);
}
