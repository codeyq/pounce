//! The states that lie beside films (G1, G2, G3 and G15 of V-6, round 16): films that are renamed, moved, deleted, begun anew under an old name, copied from
//! a template, opened by version and by the path of a backup, saved, at random, against a list of every state there was: none is lost but by the saves of
//! its own film, none is shown as that of another one.
use pn_base::*;
use pn_commands::versions;
use pn_model::backups::{self, NEWEST};
use pn_model::serialize::{load_project, saves_of};
use pn_model::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::os::unix::process::ExitStatusExt;
use std::sync::Arc;

fn dir(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-films-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn note(f: &Path) -> String {
    load_project(f).map(|p| p.notes.to_string()).unwrap_or_default()
}
fn edit(d: &Document, who: &str, text: &str) {
    acting_as(who, || d.edit("note", "", |p| { p.notes = text.into(); p.lut_dirs = vec![format!("/{text}")]; Ok(()) })).unwrap()
}
fn new(f: &Path, text: &str) {
    let mut p = Project { name: "film".into(), notes: text.into(), ..Default::default() };
    p.add_sequence(Sequence::default());
    Document::new(p).save(Some(f)).unwrap();
}
fn open(f: &Path) -> Arc<Document> {
    let d = Arc::new(Document::default());
    d.open(f).unwrap();
    d
}
/// Every state below a folder: text, how often.
fn states(d: &Path, out: &mut BTreeMap<String, Vec<PathBuf>>) {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            states(&p, out)
        } else if p.extension().is_some_and(|x| x == "pounce") {
            out.entry(note(&p)).or_default().push(p);
        }
    }
}
fn own(f: &Path) -> BTreeSet<String> {
    versions::of_file(f).own.iter().map(|p| note(&p.path)).collect()
}
fn save(f: &Path, texts: &[&str]) {
    let d = open(f);
    for t in texts {
        edit(&d, "person", t);
        d.save(None).unwrap();
    }
}
fn set(v: &[&str]) -> BTreeSet<String> {
    v.iter().map(|x| x.to_string()).collect()
}

/// What a version before has left: no word about whose it is. Its states say it.
#[test]
fn a_folder_of_a_version_before() {
    let _home = Home::new();
    let d = dir("old");
    let (f, g, h) = (d.join("f.pounce"), d.join("g.pounce"), d.join("sub/h.pounce"));
    new(&f, "f0");
    save(&f, &["f1", "f2"]);
    std::fs::remove_file(saves_of(&f).join("of")).unwrap();
    // in its place: as ever, and from now on it says whose it is
    assert_eq!(own(&f), set(&["f0", "f1"]));
    save(&f, &["f3"]);
    assert!(own(&f) == set(&["f0", "f1", "f2"]) && saves_of(&f).join("of").is_file());
    std::fs::remove_file(saves_of(&f).join("of")).unwrap();
    // renamed
    std::fs::rename(&f, &g).unwrap();
    assert_eq!(own(&g), set(&["f0", "f1", "f2"]));
    save(&g, &["f4"]);
    assert!(own(&g) == set(&["f0", "f1", "f2", "f3"]) && !saves_of(&f).exists());
    std::fs::remove_file(saves_of(&g).join("of")).unwrap();
    // another film at the name, which has been there before
    std::fs::rename(&g, d.join("away.pounce")).unwrap();
    new(&g, "g0");
    save(&g, &["g1", "g2"]);
    assert_eq!(own(&g), set(&["g0", "g1"]));
    assert_eq!(own(&d.join("away.pounce")), set(&["f0", "f1", "f2", "f3"]));
    // moved to another folder, where it was seen before
    std::fs::create_dir(d.join("sub")).unwrap();
    std::fs::rename(d.join("away.pounce"), &h).unwrap();
    assert_eq!(own(&h), set(&["f0", "f1", "f2", "f3"]));
    save(&h, &["f5"]);
    assert!(own(&h) == set(&["f0", "f1", "f2", "f3", "f4"]) && own(&g) == set(&["g0", "g1"]));
    // a folder that has states of two films (a version before wrote both into it) is nobody's: it stays as it is
    let m = d.join("m.pounce");
    new(&m, "m0");
    std::fs::create_dir(saves_of(&m)).unwrap();
    std::fs::copy(&m, saves_of(&m).join("1.pounce")).unwrap();
    std::fs::copy(&g, saves_of(&m).join("2.pounce")).unwrap();
    let was: BTreeMap<PathBuf, Vec<u8>> = std::fs::read_dir(saves_of(&m)).unwrap().flatten().map(|e| (e.path(), std::fs::read(e.path()).unwrap())).collect();
    for n in 1..12 {
        save(&m, &[&format!("m{n}")]);
    }
    for (p, b) in was {
        assert!(std::fs::read(&p).unwrap() == b, "{}", p.display());
    }
    let v = versions::of_file(&m);
    assert!(own(&m).contains("m0") && own(&m).contains("m10") && v.others.iter().any(|o| o.name == "film" && note(&o.path) == "g2" && !o.same_origin), "{v:?}");
    let ids: BTreeSet<String> = v.own.iter().map(|p| p.id.clone()).collect();
    assert!(ids.len() == v.own.len() && v.own.iter().all(|p| versions::version_of(&m, &v, &p.id).unwrap() == p.path), "{ids:?}");
    std::fs::remove_dir_all(&d).unwrap();
}
/// Of a version before: what is another one's stays with it, what two had together stays where it is.
#[test]
fn what_is_not_taken_along() {
    let _home = Home::new();
    let d = dir("stays");
    let (f, g, m) = (d.join("f.pounce"), d.join("g.pounce"), d.join("m.pounce"));
    let unsaid = |f: &Path| std::fs::remove_file(saves_of(f).join("of")).unwrap();
    // a copy beside a film has none of its states, and takes none
    new(&f, "f0");
    save(&f, &["f1", "f2"]);
    unsaid(&f);
    std::fs::copy(&f, &g).unwrap();
    assert!(own(&g).is_empty(), "{:?}", own(&g));
    save(&g, &["g1", "g2"]);
    assert!(own(&g) == set(&["f2", "g1"]) && own(&f) == set(&["f0", "f1"]));
    // one that has states of two films, and the one that was shared by name: they stay where they are, and are found
    new(&m, "m0");
    let (mixed, shared) = (saves_of(&m), d.join(".m.backups"));
    for (dir, n) in [(&mixed, "1.pounce"), (&shared, "1.pounce")] {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::copy(&m, dir.join(n)).unwrap();
        std::fs::copy(&g, dir.join("2.pounce")).unwrap();
    }
    let was = |dir: &Path| std::fs::read_dir(dir).unwrap().flatten().map(|e| (e.file_name(), std::fs::read(e.path()).unwrap())).collect::<BTreeMap<_, _>>();
    let before = (was(&mixed), was(&shared));
    let n = d.join("n.pounce");
    std::fs::rename(&m, &n).unwrap();
    save(&n, &["m1", "m2"]);
    assert!(own(&n) == set(&["m0", "m1"]) && (was(&mixed), was(&shared)) == before, "{:?}", own(&n));
    let v = versions::of_file(&n);
    let ids: BTreeSet<String> = v.own.iter().map(|p| p.id.clone()).collect();
    assert!(ids.len() == v.own.len() && ids.contains("backup:1") && ids.iter().any(|i| i.contains("m.pounce")), "{ids:?}");
    // only a shared one
    std::fs::remove_dir_all(&mixed).unwrap();
    let o = d.join("o.pounce");
    std::fs::remove_dir_all(saves_of(&n)).unwrap();
    std::fs::rename(&n, &o).unwrap();
    for alone in [false, true] {
        if alone {
            std::fs::remove_dir_all(saves_of(&o)).unwrap();
            std::fs::remove_file(shared.join("2.pounce")).unwrap();
        }
        let before = was(&shared);
        save(&o, &["m3", "m4"]);
        assert!(was(&shared) == before && own(&o).is_superset(&set(&["m0", "m3"])), "{:?}", own(&o));
    }
    std::fs::remove_dir_all(&d).unwrap();
}
/// What says whose a folder is, is there from the first state in it; and a film is found that was never opened.
#[test]
fn from_the_first_state() {
    let _home = Home::new();
    let d = dir("first");
    let f = d.join("f.pounce");
    let mut p = Project { name: "film".into(), notes: "0".into(), ..Default::default() };
    p.add_sequence(Sequence::default());
    let x = Document::new(p);
    edit(&x, "person", "p");
    edit(&x, "agent:lin", "a");
    acting_as("agent:lin", || x.save(Some(&f))).unwrap();
    let said = std::fs::read_to_string(saves_of(&f).join("of")).unwrap();
    assert!(said.contains(&x.uuid()) && said.contains("f.pounce") && saves_of(&f).join(backups::BEFORE).exists());
    edit(&x, "person", "b");
    x.save(None).unwrap();
    drop(x);
    let g = d.join("sub/g.pounce");
    std::fs::create_dir(d.join("sub")).unwrap();
    std::fs::rename(&f, &g).unwrap();
    assert!(own(&g).contains("a"), "{:?}", own(&g));
    // a person saves what an agent has begun: the folder is there because of that
    let h = d.join("h.pounce");
    let mut p = Project { name: "film".into(), notes: "0".into(), ..Default::default() };
    p.add_sequence(Sequence::default());
    let x = Document::new(p);
    edit(&x, "agent:lin", "a");
    acting_as("person", || x.save_by_itself()).unwrap_err();
    acting_as("person", || x.save(Some(&h))).unwrap();
    assert!(!saves_of(&h).exists() || saves_of(&h).join("of").is_file());
    // renamed while it is open: they come along at once, and another film at the old name has nothing of them
    let (o, o2) = (d.join("o.pounce"), d.join("o2.pounce"));
    new(&o, "o0");
    save(&o, &["o1"]);
    let x = open(&o);
    std::fs::rename(&o, &o2).unwrap();
    x.beat();
    assert!(x.path() == Some(o2.clone()) && saves_of(&o2).exists() && !saves_of(&o).exists());
    new(&o, "n0");
    let v = versions::of_file(&o);
    assert!(v.own.is_empty() && v.others.is_empty(), "{v:?}");
    drop(x);
    // a job that was saved once, and the next one of the same template
    let (t, job) = (d.join("t.pounce"), d.join("job.pounce"));
    new(&t, "t");
    std::fs::copy(&t, &job).unwrap();
    save(&job, &["one"]);
    std::fs::rename(&job, d.join("job one.pounce")).unwrap();
    std::fs::copy(&t, &job).unwrap();
    assert!(own(&job).is_empty() && own(&d.join("job one.pounce")) == set(&["t"]), "{:?}", own(&job));
    // a state of the first one, by its path: of the film that it is of
    let k = saves_of(&job).join("1.pounce");
    let mut o = serde_json::json!({});
    assert!(versions::copy_told(&mut o, &k).unwrap().film == Some(d.join("job one.pounce")), "{o}");
    save(&job, &["two"]);
    assert!(own(&job) == set(&["t"]) && own(&d.join("job one.pounce")) == set(&["t"]));
    std::fs::remove_file(d.join("job one.pounce")).unwrap();
    save(&job, &["two b"]);
    std::fs::remove_file(&job).unwrap();
    std::fs::copy(&t, &job).unwrap();
    assert!(own(&job).is_empty(), "{:?}", own(&job));
    std::fs::remove_dir_all(&d).unwrap();
}
/// A version of the library that is opened by its path is a copy as well.
#[test]
fn a_version_of_the_library() {
    let _home = Home::new();
    let d = dir("library");
    let f = d.join("f.pounce");
    new(&f, "0");
    let x = open(&f);
    let k = versions::keep(&x.snapshot(), true).unwrap().unwrap();
    versions::settle(&x.snapshot());
    edit(&x, "person", "1");
    x.save(None).unwrap();
    let bytes = std::fs::read(&k).unwrap();
    x.open(&k).unwrap();
    assert!(x.path().is_none() && x.snapshot().notes == "0");
    let mut o = serde_json::json!({});
    assert_eq!(versions::copy_told(&mut o, &k).unwrap().film, Some(f.clone()));
    assert!(o["copy_of"]["kind"] == "version" && o["copy_of"]["film"] == serde_json::json!(f) && o["copy_of"]["version"].as_str().is_some_and(|v| v.starts_with("kept:")), "{o}");
    let e = format!("{:#}", x.save(None).unwrap_err());
    assert!(e.contains(f.to_str().unwrap()) && std::fs::read(&k).unwrap() == bytes, "{e}");
    std::fs::remove_dir_all(&d).unwrap();
}
/// Renamed, and copied before it is saved again: the one that it is takes them along, whoever saves first.
#[test]
fn a_copy_of_a_film_that_was_renamed() {
    for first in [true, false] {
        let _home = Home::new();
        let d = dir("twin");
        let (f, g, h) = (d.join("f.pounce"), d.join("g.pounce"), d.join("h.pounce"));
        new(&f, "f0");
        save(&f, &["f1", "f2"]);
        std::fs::rename(&f, &g).unwrap();
        std::fs::copy(&g, &h).unwrap();
        if !first {
            save(&h, &["h1", "h2"]);
            assert_eq!(own(&h), set(&["f2", "h1"]));
        }
        save(&g, &["g1"]);
        assert!(own(&g) == set(&["f0", "f1", "f2"]) && !saves_of(&f).exists(), "{first}: {:?}", own(&g));
        // another film at the old name has nothing of it
        new(&f, "x0");
        let v = versions::of_file(&f);
        assert!(v.own.is_empty() && v.others.is_empty(), "{first}: {v:?}");
        // and one that is copied back to the old name is a copy
        std::fs::remove_file(&f).unwrap();
        std::fs::rename(&g, d.join("sub.pounce")).unwrap();
        std::fs::copy(d.join("sub.pounce"), &g).unwrap();
        assert!(own(&g).is_empty() && own(&d.join("sub.pounce")) == set(&["f0", "f1", "f2"]), "{first}: {:?}", own(&g));
        save(&g, &["k1", "k2"]);
        assert!(own(&g) == set(&["g1", "k1"]) && own(&d.join("sub.pounce")) == set(&["f0", "f1", "f2"]), "{first}: {:?}", own(&g));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
/// A new file with the same content (it went over another volume), and a copy of that: which of them it is, nobody knows. Both have what they come from;
/// nobody takes it away from the other before they differ.
#[test]
fn two_that_are_the_same() {
    let _home = Home::new();
    let d = dir("same");
    let (f, g, h) = (d.join("f.pounce"), d.join("g.pounce"), d.join("h.pounce"));
    new(&f, "f0");
    save(&f, &["f1", "f2"]);
    std::fs::copy(&f, &g).unwrap();
    std::fs::remove_file(&f).unwrap();
    std::fs::copy(&g, &h).unwrap();
    assert!(own(&g) == set(&["f0", "f1"]) && own(&h) == own(&g));
    save(&h, &["h1", "h2"]);
    assert!(saves_of(&f).exists() && own(&h) == set(&["f2", "h1"]) && own(&g) == set(&["f0", "f1"]), "{:?} {:?}", own(&g), own(&h));
    save(&g, &["g1"]);
    assert!(!saves_of(&f).exists() && own(&g) == set(&["f0", "f1", "f2"]) && own(&h) == set(&["f2", "h1"]));
    std::fs::remove_dir_all(&d).unwrap();
}
/// A film that may not be read is there: a copy of it takes nothing of it.
#[test]
fn a_film_that_may_not_be_read() {
    use std::os::unix::fs::PermissionsExt;
    let _home = Home::new();
    let d = dir("unread");
    let (f, g) = (d.join("f.pounce"), d.join("g.pounce"));
    new(&f, "f0");
    save(&f, &["f1", "f2"]);
    std::fs::copy(&f, &g).unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o000)).unwrap();
    save(&g, &["g1", "g2"]);
    let (there, v) = (saves_of(&f).exists(), own(&g));
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(there && v == set(&["f2", "g1"]) && own(&f) == set(&["f0", "f1"]), "{v:?}");
    std::fs::remove_dir_all(&d).unwrap();
}
/// Names as long as names can be, and such that are not written as they are.
#[test]
fn names_of_every_length() {
    let _home = Home::new();
    let d = dir("names");
    for (n, name) in ["a".repeat(248), "片".repeat(82), "x'\"; $(y) %".into(), ".hidden".into(), "Ünï".into()].into_iter().enumerate() {
        let f = d.join(format!("{name}.pounce").chars().rev().skip(0).collect::<String>().chars().rev().collect::<String>());
        let f = if f.file_name().unwrap().len() > 255 { d.join(format!("{}.pounce", &name[..if name.is_ascii() { 248 } else { 246 }])) } else { f };
        new(&f, "0");
        save(&f, &["1", "2", "3"]);
        assert_eq!(own(&f), set(&["0", "1", "2"]), "{name}");
        // another one at that name: its own folder has a longer name still
        let to = d.join(format!("other {n}.pounce"));
        std::fs::rename(&f, &to).unwrap();
        new(&f, "a");
        save(&f, &["b", "c"]);
        assert!(own(&f) == set(&["a", "b"]) && own(&to) == set(&["0", "1", "2"]), "{name}");
        save(&to, &["4"]);
        assert!(own(&f) == set(&["a", "b"]) && own(&to) == set(&["0", "1", "2", "3"]), "{name}");
    }
    // two long names that begin alike, beside each other
    let long = |x: &str| d.join(format!("{}{x}.pounce", "b".repeat(246)));
    let (one, two) = (long("1"), long("2"));
    for f in [&one, &two] {
        new(f, "0");
        save(f, &["1", "2"]);
    }
    assert_ne!(saves_of(&one), saves_of(&two));
    std::fs::remove_dir_all(&d).unwrap();
}
/// Saved into another film by agreement: what stood there is that film's, whoever goes on there; and it is found when it is put back.
#[test]
fn another_film_is_replaced() {
    let _home = Home::new();
    let d = dir("replaced");
    let (a, b) = (d.join("a.pounce"), d.join("b.pounce"));
    new(&a, "a0");
    new(&b, "b0");
    save(&a, &["a1", "a2"]);
    save(&b, &["b1", "b2"]);
    let x = open(&a);
    acting_as("person", || x.save_over(Some(&b))).unwrap();
    assert!(note(&b) == "a2" && own(&b).is_empty(), "{:?}", own(&b));
    let others: BTreeSet<String> = versions::of_file(&b).others.iter().map(|o| note(&o.path)).collect();
    assert_eq!(others, set(&["b0", "b1", "b2"]));
    assert_eq!(note(&saves_of(&b).join("1.pounce")), "b2", "with the others of that film");
    for n in 3..15 {
        edit(&x, "person", &format!("x{n}"));
        x.save(None).unwrap();
    }
    let others: BTreeSet<String> = versions::of_file(&b).others.iter().map(|o| note(&o.path)).collect();
    assert!(others == set(&["b0", "b1", "b2"]) && own(&b).contains("x13") && own(&a) == set(&["a0", "a1"]));
    // the last state of it, put back
    let last = versions::of_file(&b).others.iter().find(|o| note(&o.path) == "b2").unwrap().path.clone();
    let y = Document::default();
    y.open(&last).unwrap();
    assert!(y.path().is_none());
    acting_as("person", || y.save_over(Some(&b))).unwrap();
    edit(&y, "person", "b3");
    y.save(None).unwrap();
    assert!(own(&b).is_superset(&set(&["b0", "b1", "b2"])) && own(&b).iter().all(|t| t.starts_with('b')), "{:?}", own(&b));
    let others: BTreeSet<String> = versions::of_file(&b).others.iter().map(|o| note(&o.path)).collect();
    assert!(others.contains("x14") && others.contains("x13"), "{others:?}");
    std::fs::remove_dir_all(&d).unwrap();
}
/// What is kept apart stays for thirteen weeks from then.
#[test]
fn what_is_kept_apart_grows_old() {
    let _home = Home::new();
    let d = dir("apart");
    let f = d.join("f.pounce");
    new(&f, "0");
    save(&f, &["1", "2"]);
    let older = |id: &str| {
        let x = Document::default();
        let v = versions::version_of(&f, &versions::of_file(&f), id).unwrap();
        x.switch(Ready::older(&f, &v).unwrap());
        x.save(None).unwrap();
        x.kept_apart()
    };
    let one = older("backup:2").unwrap();
    assert!(note(&one) == "2" && note(&f) == "0" && backups::put_apart(&one).is_some());
    // the same is not there twice
    let x = Document::default();
    x.switch(Ready::older(&f, &one).unwrap());
    x.save(None).unwrap();
    let two = x.kept_apart().unwrap();
    assert!(note(&f) == "2" && note(&two) == "0" && two != one);
    assert_eq!(older("backup:1"), Some(one.clone()));
    // nothing changed, nothing is kept
    let x = open(&f);
    x.save(None).unwrap();
    assert!(x.kept_apart().is_none());
    // a save that fails keeps nothing more
    let n = std::fs::read_dir(saves_of(&f)).unwrap().count();
    let x = Document::default();
    x.switch(Ready::older(&f, &one).unwrap());
    fault::arm(&format!("named {}", f.display()), 1);
    assert!(x.save(None).is_err() && x.kept_apart().is_none() && std::fs::read_dir(saves_of(&f)).unwrap().count() == n && one.exists());
    x.save(None).unwrap();
    drop(x);
    // twelve weeks and a half, and more than thirteen
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let young = saves_of(&f).join(format!("replaced-{}.pounce", now - 88 * 86_400));
    let old = saves_of(&f).join(format!("replaced-{}-2.pounce", now - 92 * 86_400));
    std::fs::copy(&one, &young).unwrap();
    std::fs::copy(&one, &old).unwrap();
    save(&f, &["9"]);
    assert!(young.exists() && !old.exists() && one.exists() && two.exists());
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
struct Film {
    /// Where its file is; None: it was deleted.
    at: Option<PathBuf>,
    /// What stood in it, in the order of the saves; the first one may be that of a template.
    saved: Vec<String>,
    /// What it was made from: not only its own (of a copy: everything that the other one was until then).
    begun: BTreeSet<String>,
    /// What has to stay, whatever is saved.
    apart: BTreeSet<String>,
    doc: Option<Arc<Document>>,
    /// A new file with the same content, since it was saved last.
    anew: bool,
}
#[test]
fn films_at_random() {
    let seeds: u64 = std::env::var("PN_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(14);
    let mut seen: BTreeMap<&'static str, usize> = Default::default();
    for seed in 1..=seeds {
        let _home = Home::new();
        let d = dir(&format!("random-{seed}"));
        ["", "a", "a/b"].iter().for_each(|x| std::fs::create_dir_all(d.join(x)).unwrap());
        let mut g = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let (mut films, mut n, mut log): (Vec<Film>, usize, Vec<String>) = (vec![], 0, vec![]);
        // few names, so that they are used again and again
        let names: Vec<PathBuf> = ["f.pounce", "g.pounce", "a/f.pounce", "a/b/f.pounce"].map(|x| d.join(x)).to_vec();
        for step in 0..110 {
            let op = ["new", "copy", "rename", "rename", "delete", "open", "close", "save", "save", "save", "save", "agent saves", "older", "backup by its path", "copied away"][g.n(15)];
            let name = names[g.n(names.len())].clone();
            let free = !films.iter().any(|f| f.at.as_ref() == Some(&name));
            let here: Vec<usize> = (0..films.len()).filter(|i| films[*i].at.is_some()).collect();
            let pick = if here.is_empty() { None } else { Some(here[g.n(here.len())]) };
            let mut all = BTreeMap::new();
            states(&d, &mut all);
            n += 1;
            let text = format!("s{seed}.{n}");
            let mut who = pick;
            match (op, pick) {
                ("new", _) if free && films.len() < 14 => {
                    new(&name, &text);
                    who = Some(films.len());
                    films.push(Film { at: Some(name), saved: vec![text.clone()], begun: [text].into(), apart: Default::default(), doc: None, anew: false });
                }
                // a template, or a copy that somebody makes: another film of the same identity
                // (not of one that is a new file itself: which of the two is the film then, nothing says)
                ("copy", Some(i)) if free && films.len() < 14 && films[i].doc.is_none() && !films[i].anew => {
                    std::fs::copy(films[i].at.as_ref().unwrap(), &name).unwrap();
                    let last = films[i].saved.last().unwrap().clone();
                    let begun = films[i].saved.iter().chain(&films[i].begun).cloned().collect();
                    who = Some(films.len());
                    films.push(Film { at: Some(name), saved: vec![last], begun, apart: Default::default(), doc: None, anew: false });
                }
                ("rename", Some(i)) if free && films[i].doc.is_none() => {
                    std::fs::rename(films[i].at.as_ref().unwrap(), &name).unwrap();
                    films[i].at = Some(name);
                }
                // to another volume and back: the file is a new one with the same content. (Not while a copy of it is the same.)
                ("copied away", Some(i)) if free && films[i].doc.is_none() && films.iter().filter(|f| f.at.is_some() && f.saved.last() == films[i].saved.last()).count() == 1 => {
                    let at = films[i].at.clone().unwrap();
                    std::fs::copy(&at, &name).unwrap();
                    std::fs::remove_file(&at).unwrap();
                    (films[i].at, films[i].anew) = (Some(name), true);
                }
                ("delete", Some(i)) if films[i].doc.is_none() && g.n(3) == 0 && films.iter().filter(|f| f.at.is_some() && f.saved.last() == films[i].saved.last()).count() == 1 => {
                    std::fs::remove_file(films[i].at.as_ref().unwrap()).unwrap();
                    films[i].at = None;
                }
                ("open", Some(i)) if films[i].doc.is_none() => films[i].doc = Some(open(films[i].at.as_ref().unwrap())),
                ("close", Some(i)) if films[i].doc.is_some() => films[i].doc = None,
                ("save" | "agent saves", Some(i)) => {
                    let f = &mut films[i];
                    let doc = f.doc.clone().unwrap_or_else(|| open(f.at.as_ref().unwrap()));
                    let by = if op == "save" { "person" } else { "agent:lin" };
                    edit(&doc, by, &text);
                    acting_as(by, || doc.save(None)).unwrap();
                    assert!(doc.kept_apart().is_none(), "seed {seed} step {step}: an ordinary save\n{log:#?}");
                    f.saved.push(text);
                    f.anew = false;
                }
                ("older", Some(i)) if films[i].doc.is_none() => {
                    let at = films[i].at.clone().unwrap();
                    let v = versions::of_file(&at);
                    if v.own.is_empty() {
                        continue;
                    }
                    let x = &v.own[g.n(v.own.len())];
                    let t = note(&x.path);
                    let doc = Document::default();
                    doc.switch(Ready::older(&at, &versions::version_of(&at, &v, &x.id).unwrap()).unwrap());
                    let f = &mut films[i];
                    let was = f.saved.last().unwrap().clone();
                    acting_as("agent:mo", || doc.save(None)).unwrap();
                    if t != was {
                        let k = doc.kept_apart().unwrap_or_else(|| panic!("seed {seed} step {step}\n{log:#?}"));
                        assert_eq!(note(&k), was, "seed {seed} step {step}");
                        f.apart.insert(was);
                        f.saved.push(t);
                    }
                    f.anew = false;
                }
                ("backup by its path", Some(i)) => {
                    let v = versions::of_file(films[i].at.as_ref().unwrap());
                    let any: Vec<PathBuf> = v.own.iter().map(|p| p.path.clone()).chain(v.others.iter().map(|o| o.path.clone())).collect();
                    if any.is_empty() {
                        continue;
                    }
                    let k = &any[g.n(any.len())];
                    let bytes = std::fs::read(k).unwrap();
                    let doc = Document::default();
                    doc.open(k).unwrap();
                    assert!(doc.path().is_none() && doc.dirty() && doc.prepare_autosave(None).unwrap().is_none());
                    edit(&doc, "agent:mo", "x");
                    assert!(doc.save(None).is_err() && doc.save_over(Some(k)).is_err() && doc.save(Some(&k.with_file_name("mine.pounce"))).is_err());
                    assert_eq!(std::fs::read(k).unwrap(), bytes);
                    who = None;
                }
                _ => continue,
            }
            *seen.entry(op).or_default() += 1;
            log.push(format!("{op} {who:?} {}", who.and_then(|i| films[i].at.clone()).map_or(String::new(), |p| p.strip_prefix(&d).unwrap().display().to_string())));
            let mut now = BTreeMap::new();
            states(&d, &mut now);
            for (i, f) in films.iter().enumerate() {
                let at = |what: &str| format!("seed {seed} step {step} ({op}), film {i}: {what}\n{log:#?}\n{now:#?}");
                // whatever others do, its states are there; and what it did itself has left the newest of them
                // (what a copy began with is the state of two films)
                let copied = |t: &&String| films.iter().enumerate().any(|(k, x)| k != i && (x.begun.contains(*t) || x.saved.contains(t)));
                let mine: Vec<&String> = f.saved.iter().filter(|t| !copied(t)).collect();
                if Some(i) != who {
                    for t in &mine {
                        // (a film that was deleted takes the state that stood in it along)
                        let gone = op == "delete" && who.is_some_and(|w| films[w].saved.last() == Some(t));
                        assert!(gone || !all.contains_key(*t) || now.contains_key(*t), "{}", at(&format!("{t} is gone")));
                    }
                }
                for t in &f.apart {
                    assert!(now.contains_key(t), "{}", at(&format!("{t} was kept apart and is gone")));
                }
                let Some(p) = &f.at else { continue };
                // (in the file; and the last ones before it, the newest first, among its versions)
                assert_eq!(&note(p), f.saved.last().unwrap(), "{}", at("the film"));
                let v = own(p);
                let mut before: Vec<&String> = vec![];
                for t in f.saved.iter().rev().skip(1) {
                    if !before.contains(&t) && Some(t) != f.saved.last() {
                        before.push(t)
                    }
                }
                for t in before.iter().take(NEWEST - 2) {
                    assert!(v.contains(*t), "{}", at(&format!("{t} is not among its versions {v:?}")));
                }
                for t in &f.apart {
                    assert!(v.contains(t), "{}", at(&format!("{t} was kept apart and is not among its versions {v:?}")));
                }
                // and nothing of another film
                for t in &v {
                    assert!(f.saved.contains(t) || f.begun.contains(t), "{}", at(&format!("{t} is not its own: {v:?}")));
                }
            }
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
    assert!(seen.len() == 11 && seen.values().all(|n| *n > 4), "{seen:?}");
}

// ------------------------------------------------------------------ killed
/// What a film goes through, with a line for what was done.
fn act(d: &Path) {
    let (f, g) = (d.join("f.pounce"), d.join("g.pounce"));
    let say = |l: &str| {
        use std::io::Write;
        writeln!(std::fs::File::options().append(true).create(true).open(d.join("said")).unwrap(), "{l}").unwrap()
    };
    let save = |f: &Path, who: &str, t: &str| {
        let x = open(f);
        edit(&x, who, t);
        acting_as(who, || x.save(None)).unwrap();
        say(t);
    };
    save(&f, "person", "a1");
    save(&f, "agent:lin", "a2");
    save(&f, "person", "a3");
    std::fs::rename(&f, &g).unwrap();
    save(&g, "person", "a4");
    save(&g, "agent:lin", "a5");
    // an older one, saved over it
    let x = Document::default();
    let v = versions::of_file(&g);
    let old = v.own.iter().find(|p| note(&p.path) == "a3").unwrap();
    x.switch(Ready::older(&g, &old.path).unwrap());
    edit(&x, "person", "a6");
    x.save(None).unwrap();
    say("a6");
    drop(x);
    // a copy of the same template at the old name
    std::fs::copy(d.join("t.pounce"), &f).unwrap();
    for n in 1..4 {
        save(&f, "person", &format!("b{n}"));
    }
    save(&g, "person", "a7");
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
    // every third of them; PN_KILL_ALL: every one (a minute)
    let by = if std::env::var_os("PN_KILL_ALL").is_some() { 1 } else { 3 };
    for at in (1..2000u64).step_by(by) {
        let d = dir("kill");
        let home = Home::new();
        let (f, g, t) = (d.join("f.pounce"), d.join("g.pounce"), d.join("t.pounce"));
        new(&t, "0");
        std::fs::copy(&t, &f).unwrap();
        let s = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "the_child", "--quiet"])
            .env("PN_KILL_DIR", &d)
            .env("PN_KILL_AT", at.to_string())
            .env("POUNCE_HOME", home.path())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap();
        let said: Vec<String> = std::fs::read_to_string(d.join("said")).unwrap_or_default().lines().map(String::from).collect();
        // where each of the two films is
        let b = said.iter().any(|t| t.starts_with('b')) || g.exists() && f.exists();
        let a_at = if g.exists() { &g } else { &f };
        let mut all = BTreeMap::new();
        states(&d, &mut all);
        let order: Vec<&str> = said.iter().map(String::as_str).filter(|t| t.starts_with('a')).collect();
        // (a save may be done and not said yet)
        let check = |what: &str, film: &Path, order: &[&str], known: &BTreeMap<String, Vec<PathBuf>>| {
            let v = own(film);
            for t in order.iter().rev().take(4) {
                assert!(note(film) == *t || v.contains(*t), "step {at} {what}: {t} is neither in the film ({}) nor among its versions {v:?}\n{known:#?}", note(film));
            }
        };
        check("a", a_at, &order, &all);
        let twin: Vec<&str> = said.iter().map(String::as_str).filter(|t| t.starts_with('b')).collect();
        if b {
            check("b", &f, &twin, &all);
            assert!(own(&f).iter().all(|t| t.starts_with('b') || t == "0"), "step {at}: {:?}", own(&f));
        }
        assert!(own(a_at).iter().all(|t| t.starts_with('a') || t == "0"), "step {at}: {:?}", own(a_at));
        let a5 = order.contains(&"a6") || note(a_at) == "a6";
        if a5 {
            assert!(versions::of_file(a_at).own.iter().any(|p| note(&p.path) == "a5" && backups::put_apart(&p.path).is_some()), "step {at}: {all:#?}");
        }
        // they go on: what was is still there, each has its own, and nothing unfinished stays
        for n in 0..7 {
            save(a_at, &[&format!("a-next{n}")]);
            if b {
                save(&f, &[&format!("b-next{n}")]);
            }
        }
        assert!(own(a_at).contains("a-next5") && own(a_at).iter().all(|t| t.starts_with('a') || t == "0"), "step {at}: {:?}", own(a_at));
        if b {
            assert!(own(&f).contains("b-next5") && own(&f).iter().all(|t| t.starts_with('b') || t == "0"), "step {at}: {:?}", own(&f));
        }
        if a5 {
            assert!(own(a_at).contains("a5"), "step {at}");
        }
        for e in std::fs::read_dir(&d).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".saves")) {
            let left: Vec<String> = std::fs::read_dir(e.path()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".part") || n == "replaced").collect();
            assert!(left.is_empty(), "step {at}: {} {left:?}", e.path().display());
        }
        std::fs::remove_dir_all(&d).unwrap();
        if s.signal() != Some(9) {
            assert!(s.success(), "step {at}: {s}");
            break;
        }
        steps = at;
    }
    assert!(steps > 100, "{steps}");
}

// ------------------------------------------------------------------ other volumes, and what cannot be read (round 17)
/// H5: on another volume the folder stays where it is, which is said; before and after the first save there, and the next ones, its states are the film's.
#[test]
fn moved_to_another_volume() {
    let _home = Home::new();
    let d = dir("volume");
    let (f, g) = (d.join("one/f.pounce"), d.join("two/g.pounce"));
    std::fs::create_dir_all(d.join("one")).unwrap();
    std::fs::create_dir_all(d.join("two")).unwrap();
    new(&f, "f0");
    save(&f, &["f1", "f2"]);
    // (a new file with the same content, as between volumes)
    std::fs::copy(&f, &g).unwrap();
    std::fs::remove_file(&f).unwrap();
    assert_eq!(own(&g), set(&["f0", "f1"]));
    pn_base::output::not_kept();
    fault::arm(&format!("another volume {}", saves_of(&f).display()), 1);
    save(&g, &["g1"]);
    let said = pn_base::output::not_kept().join(" ");
    assert!(said.contains("stay in") && said.contains("one/.f.pounce.saves"), "{said}");
    assert!(saves_of(&f).exists() && own(&g) == set(&["f0", "f1", "f2"]), "{:?}", own(&g));
    save(&g, &["g2", "g3"]);
    assert!(own(&g) == set(&["f0", "f1", "f2", "g1", "g2"]) && pn_base::output::not_kept().is_empty(), "{:?}", own(&g));
    let v = versions::of_file(&g);
    let k = v.own.iter().find(|p| note(&p.path) == "f1").unwrap();
    assert_eq!(versions::version_of(&g, &v, &k.id).unwrap(), k.path);
    // renamed there, and saved: they go on together
    let h = d.join("two/h.pounce");
    std::fs::rename(&g, &h).unwrap();
    save(&h, &["h1"]);
    assert_eq!(own(&h), set(&["f0", "f1", "f2", "g1", "g2", "g3"]));
    // and to a third one: all of them
    let i = d.join("three/i.pounce");
    std::fs::create_dir_all(d.join("three")).unwrap();
    std::fs::copy(&h, &i).unwrap();
    std::fs::remove_file(&h).unwrap();
    fault::arm(&format!("another volume {}", saves_of(&h).display()), 1);
    save(&i, &["i1", "i2"]);
    assert!(saves_of(&h).exists() && own(&i).is_superset(&set(&["f0", "f1", "g2", "g3", "h1", "i1"])), "{:?}", own(&i));
    let _ = std::fs::remove_dir_all(&d);
}
/// A volume without an exclusive rename (exFAT): the folder is brought all the same, and never over anything.
#[test]
fn renamed_where_nothing_is_exclusive() {
    let _home = Home::new();
    let d = dir("fat");
    let (f, g) = (d.join("f.pounce"), d.join("g.pounce"));
    new(&f, "f0");
    save(&f, &["f1", "f2"]);
    std::fs::rename(&f, &g).unwrap();
    let way = format!("no exclusive rename {}", saves_of(&f).display());
    fault::arm(&way, 1);
    save(&g, &["g1"]);
    assert!(fault::left(&way) == 0 && !saves_of(&f).exists() && own(&g) == set(&["f0", "f1", "f2"]), "{:?}", own(&g));
    let (a, b) = (d.join("a"), d.join("b"));
    for (x, file) in [(&a, "1"), (&b, "2")] {
        std::fs::create_dir(x).unwrap();
        std::fs::write(x.join(file), file).unwrap();
    }
    fault::arm(&format!("no exclusive rename {}", a.display()), 1);
    assert_eq!(sys::rename_new(&a, &b).unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
    assert!(a.join("1").exists() && b.join("2").exists());
    std::fs::remove_dir_all(&d).unwrap();
}
/// H9, and its relatives: what cannot be read is not removed, not written over, not taken for nobody's.
#[test]
fn what_cannot_be_read_is_left_alone() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |f: &Path, m: u32| std::fs::set_permissions(f, std::fs::Permissions::from_mode(m)).unwrap();
    let _home = Home::new();
    let d = dir("closed");
    let f = d.join("f.pounce");
    new(&f, "f0");
    save(&f, &["f1", "f2"]);
    // the state before an agent: the next agent's does not take its place
    let before = saves_of(&f).join(backups::BEFORE);
    let agent = |who: &str, t: &str| {
        let x = open(&f);
        edit(&x, who, t);
        acting_as(who, || x.save(None)).unwrap();
    };
    agent("agent:a", "a1");
    let one = std::fs::read(&before).unwrap();
    mode(&before, 0o000);
    agent("agent:b", "b1");
    let find = |b: &[u8]| {
        let all: Vec<PathBuf> = std::fs::read_dir(saves_of(&f)).unwrap().flatten().map(|e| e.path()).collect();
        all.iter().filter(|p| p.metadata().unwrap().permissions().mode() & 0o777 == 0).for_each(|p| mode(p, 0o644));
        all.iter().any(|p| std::fs::read(p).unwrap() == b)
    };
    assert!(find(&one), "the state before the first agent");
    assert_eq!(note(&before), "a1", "and that before the second one");
    // what says whose a folder is cannot be read: it is nobody's until it can
    let said = saves_of(&f).join("of");
    mode(&said, 0o000);
    let was: BTreeSet<_> = std::fs::read_dir(saves_of(&f)).unwrap().flatten().map(|e| e.file_name()).collect();
    for n in 0..9 {
        save(&f, &[&format!("g{n}")]);
    }
    assert_eq!(was, std::fs::read_dir(saves_of(&f)).unwrap().flatten().map(|e| e.file_name()).collect(), "nothing is turned out of it");
    mode(&said, 0o644);
    let v = own(&f);
    assert!(v.contains("f1") && v.contains("g7"), "{v:?}");
    // one that has an identity in its name and does not say whose it is, is nobody's; and one that says so goes before one of a version before
    let q = d.join("q.pounce");
    new(&q, "q0");
    let uuid = load_project(&q).unwrap().uuid.to_string();
    let odd = d.join(format!(".q.pounce.{uuid}.saves"));
    std::fs::create_dir(&odd).unwrap();
    std::fs::copy(&q, odd.join("1.pounce")).unwrap();
    assert!(own(&q).is_empty(), "{:?}", own(&q));
    for n in 1..9 {
        save(&q, &[&format!("q{n}")]);
    }
    assert!(std::fs::read_dir(&odd).unwrap().count() == 1 && note(&odd.join("1.pounce")) == "q0");
    for anew in [false, true] {
        let w = d.join(format!("w{anew}.pounce"));
        new(&w, "w0");
        save(&w, &["w1"]);
        let uuid = load_project(&w).unwrap().uuid.to_string();
        let second = d.join(format!(".w{anew}.pounce.{uuid}.saves"));
        std::fs::rename(saves_of(&w), &second).unwrap();
        std::fs::create_dir(saves_of(&w)).unwrap();
        std::fs::copy(&w, saves_of(&w).join("1.pounce")).unwrap();
        if anew {
            let b = std::fs::read(&w).unwrap();
            std::fs::remove_file(&w).unwrap();
            std::fs::write(&w, b).unwrap();
        }
        save(&w, &["w2", "w3"]);
        assert!(note(&second.join("1.pounce")) == "w2" && std::fs::read_dir(saves_of(&w)).unwrap().count() == 1, "{anew}");
    }
    // a legacy folder in which a state cannot be read is nobody's
    let o = d.join("o.pounce");
    new(&o, "o0");
    save(&o, &["o1"]);
    std::fs::remove_file(saves_of(&o).join("of")).unwrap();
    let k = saves_of(&o).join("1795000000.pounce");
    std::fs::copy(&f, &k).unwrap();
    mode(&k, 0o000);
    for n in 2..12 {
        save(&o, &[&format!("o{n}")]);
    }
    mode(&k, 0o644);
    assert!(k.exists() && note(&k) == "g8", "{}", note(&k));
    std::fs::remove_dir_all(&d).unwrap();
}
/// The folder of a project in the library is not taken over by a copy because the place of the other one cannot be looked at.
#[test]
fn the_folder_in_the_library_stays_with_its_film() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |f: &Path, m: u32| std::fs::set_permissions(f, std::fs::Permissions::from_mode(m)).unwrap();
    let _home = Home::new();
    let d = dir("home");
    std::fs::create_dir(d.join("shut")).unwrap();
    let (f, g) = (d.join("shut/f.pounce"), d.join("g.pounce"));
    new(&f, "f0");
    std::fs::copy(&f, &g).unwrap();
    let (x, y) = (open(&f).snapshot(), open(&g).snapshot());
    versions::settle(&x);
    std::fs::write(versions::home(&x).join("notices"), "[]").unwrap();
    mode(&d.join("shut"), 0o000);
    versions::settle(&y);
    mode(&d.join("shut"), 0o755);
    assert!(versions::home(&x).join("notices").exists() && !versions::home(&y).join("notices").exists());
    // its own note of the place cannot be read
    let _ = std::fs::remove_dir_all(versions::home(&y));
    mode(&versions::home(&x).join("path"), 0o000);
    versions::settle(&y);
    mode(&versions::home(&x).join("path"), 0o644);
    assert!(versions::home(&x).join("notices").exists());
    // deleted: it comes along
    let _ = std::fs::remove_dir_all(versions::home(&y));
    std::fs::remove_file(&f).unwrap();
    versions::settle(&y);
    assert!(!versions::home(&x).exists() && versions::home(&y).join("notices").exists());
    std::fs::remove_dir_all(&d).unwrap();
}
/// H13: who has a film of a name as long as names can be.
#[test]
fn a_long_name_has_a_lock() {
    let _home = Home::new();
    let d = dir("lock");
    let f = d.join(format!("{}.pounce", "n".repeat(248)));
    new(&f, "0");
    let x = open(&f);
    let locks = || std::fs::read_dir(&d).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".lock")).count();
    assert_eq!(locks(), 1);
    drop(x);
    assert_eq!(locks(), 0);
    std::fs::remove_dir_all(&d).unwrap();
}
/// On real volumes: run by name, it mounts two small images in its own folder (`-- --ignored real_volumes`).
#[test]
#[ignore = "mounts disk images"]
fn real_volumes() {
    let _home = Home::new();
    let d = dir("images");
    let run = |c: &str, a: &[&str]| {
        let o = std::process::Command::new(c).args(a).output().unwrap();
        assert!(o.status.success(), "{c} {a:?}: {}", String::from_utf8_lossy(&o.stderr));
    };
    for fs in ["APFS", "ExFAT"] {
        let (image, at) = (d.join(format!("{fs}.dmg")), d.join(fs));
        std::fs::create_dir(&at).unwrap();
        run("/usr/bin/hdiutil", &["create", "-size", "40m", "-fs", fs, "-volname", "pnfilms", "-o", image.to_str().unwrap()]);
        run("/usr/bin/hdiutil", &["attach", "-nobrowse", "-noautoopen", "-noverify", "-mountpoint", at.to_str().unwrap(), image.to_str().unwrap()]);
        struct Gone(PathBuf);
        impl Drop for Gone {
            fn drop(&mut self) {
                let _ = std::process::Command::new("/usr/bin/hdiutil").args(["detach", "-force"]).arg(&self.0).output();
            }
        }
        let gone = Gone(at.clone());
        // a move between volumes: copied and removed
        let (f, g) = (d.join(format!("{fs}-f.pounce")), at.join("f.pounce"));
        new(&f, "f0");
        save(&f, &["f1", "f2"]);
        std::fs::copy(&f, &g).unwrap();
        std::fs::remove_file(&f).unwrap();
        save(&g, &["g1", "g2"]);
        assert_eq!(own(&g), set(&["f0", "f1", "f2", "g1"]), "{fs}");
        // renamed there
        let h = at.join("h.pounce");
        std::fs::rename(&g, &h).unwrap();
        save(&h, &["h1", "h2"]);
        assert!(own(&h).is_superset(&set(&["f0", "f1", "f2", "g1", "g2", "h1"])), "{fs}: {:?}", own(&h));
        assert!(!saves_of(&g).exists() && saves_of(&h).exists(), "{fs}: brought along");
        // and back to the first one
        std::fs::copy(&h, &f).unwrap();
        std::fs::remove_file(&h).unwrap();
        save(&f, &["i1", "i2"]);
        assert!(own(&f).is_superset(&set(&["f0", "g1", "h1", "h2", "i1"])), "{fs}: {:?}", own(&f));
        drop(gone);
    }
    std::fs::remove_dir_all(&d).unwrap();
}
