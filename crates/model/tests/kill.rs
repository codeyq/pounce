//! `core-save`: a process that is killed at any moment of a save leaves the project as it was before that save or as it is after it, and everything
//! that was in the backups. A child process kills itself with SIGKILL at the n-th step of writing (`pn_base::fault::step`: a part begun, bytes
//! written, flushed, named, a backup copied or turned, a lock written); a hundred different steps, one after the other, no clock. And the order of
//! the steps: a file is on the disk before it has its name.
use pn_base::fault;
use pn_model::serialize::{load_project, saves_of, shared_saves_of};
use pn_model::*;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard};

const SAVES: usize = 12;
/// Steps are counted for the process.
fn one_at_a_time() -> MutexGuard<'static, ()> {
    static M: Mutex<()> = Mutex::new(());
    M.lock().unwrap_or_else(|e| e.into_inner())
}
fn dir(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-kill-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
/// A project that takes several pieces to write.
fn film() -> Project {
    let mut p = Project { name: "state 0".into(), ..Default::default() };
    for i in 0..1500 {
        p.add_media(MediaItem { name: format!("clip {i}"), path: format!("/nowhere/{i:05}/{}.mov", "x".repeat(40)), offline: true, ..Default::default() });
    }
    p
}
fn path(d: &Path) -> PathBuf {
    d.join("film.pounce")
}
fn name_of(n: usize) -> String {
    format!("state {n}")
}
fn number(p: &Project) -> usize {
    p.name.strip_prefix("state ").and_then(|n| n.parse().ok()).unwrap_or_else(|| panic!("'{}' is no state of this test", p.name))
}
/// Saves state 1, 2, 3 …, and writes the number of each into `said` when the save came back. With PN_KILL_AGENT the states after that one are an
/// agent's.
fn child(d: &Path) {
    let person: usize = std::env::var("PN_KILL_AGENT").ok().and_then(|n| n.parse().ok()).unwrap_or(SAVES);
    let doc = Document::new(film());
    for n in 1..=SAVES {
        acting_as(if n > person { "agent:k" } else { "person" }, || {
            doc.edit("x", "", |p| Ok(p.name = name_of(n))).unwrap();
            doc.save(Some(&path(d))).unwrap();
        });
        std::fs::write(d.join("said"), n.to_string()).unwrap();
    }
}
/// The child process of `a_killed_save_loses_nothing`; does nothing otherwise.
#[test]
fn the_child() {
    let (Some(d), Ok(n)) = (std::env::var_os("PN_KILL_DIR"), std::env::var("PN_KILL_AT")) else { return };
    fault::die_at(n.parse().unwrap());
    child(Path::new(&d));
    fault::die_at(0);
}
fn spawn(d: &Path, n: u64) -> std::process::ExitStatus {
    spawn_with(d, n, SAVES)
}
/// `person`: the last state that is a person's.
fn spawn_with(d: &Path, n: u64, person: usize) -> std::process::ExitStatus {
    let home = d.join("home");
    Command::new(std::env::current_exe().unwrap()).args(["--exact", "the_child", "--quiet"]).env("PN_KILL_DIR", d).env("PN_KILL_AT", n.to_string()).env("POUNCE_HOME", home).env("PN_KILL_AGENT", person.to_string()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().unwrap()
}
/// What lies there is whole: the file is the state that was saved last or the one that was being saved, and the backups are the ones before it.
fn whole(d: &Path, at: u64) -> usize {
    let said: usize = std::fs::read_to_string(d.join("said")).ok().and_then(|s| s.parse().ok()).unwrap_or(0);
    let f = path(d);
    let now = match load_project(&f) {
        Ok(p) => number(&p),
        Err(_) if said == 0 && !f.exists() => 0,
        Err(e) => panic!("step {at}: the project does not open after {said} saves: {e:#}"),
    };
    assert!(now == said || now == said + 1, "step {at}: state {now} after {said} saves");
    let saves = saves_of(&f);
    let of = |n: &str| load_project(&saves.join(n)).map(|p| number(&p)).ok();
    let mut kept = vec![];
    for i in 1..=5 {
        let file = format!("{i}.pounce");
        if saves.join(&file).exists() {
            kept.push(of(&file).unwrap_or_else(|| panic!("step {at}: backup {i} does not open")))
        }
    }
    // (one that was copied and not turned yet counts: the next save turns it)
    if let Some(n) = of("replaced").filter(|n| *n != now) {
        kept.push(n)
    }
    // the states before this one, as far back as there are places, none of them twice and none missing
    kept.sort_by(|a, b| b.cmp(a));
    let want: Vec<usize> = (1..now).rev().take(5).collect();
    let enough = want.iter().take(4).all(|n| kept.contains(n));
    assert!(enough && kept.windows(2).all(|w| w[0] != w[1]) && kept.iter().all(|n| *n < now && *n > 0), "step {at}: state {now}, backups {kept:?}");
    now
}
#[test]
fn a_killed_save_loses_nothing() {
    let _one = one_at_a_time();
    let (mut killed, mut during, mut last) = (0, std::collections::BTreeSet::new(), 0);
    for at in 1..=100u64 {
        let d = dir(&format!("at{at}"));
        let s = spawn(&d, at);
        assert_eq!(s.signal(), Some(9), "step {at}: the child was not killed ({s}): there are fewer steps than a hundred");
        killed += 1;
        let now = whole(&d, at);
        during.insert(now);
        assert!(now >= last, "steps go on");
        last = now;
        // and the project goes on: it opens, saves, and what the dead process left unfinished goes
        let f = path(&d);
        let doc = Document::new(Project::default());
        if f.exists() {
            doc.open(&f).unwrap();
            assert!(doc.holder().is_none(), "step {at}: nobody has it");
        }
        doc.edit("x", "", |p| Ok(p.name = name_of(now + 1))).unwrap();
        doc.save(Some(&f)).unwrap();
        assert_eq!(number(&load_project(&f).unwrap()), now + 1, "step {at}");
        let left: Vec<String> = [d.clone(), saves_of(&f)].iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.contains(".part-") || n == "replaced").collect();
        assert!(left.is_empty(), "step {at}: {left:?} is left");
        // the line of the film has no gap, whenever it died
        let line = std::fs::read_to_string(saves_of(&f).join("line")).unwrap_or_default();
        assert!(!line.contains('?') && !line.contains("from"), "step {at}: {line}");
        // nothing half was turned into the backups
        for e in std::fs::read_dir(saves_of(&f)).into_iter().flatten().flatten().filter(|e| !["of", "of.part", "line"].iter().any(|n| e.file_name() == *n)) {
            let n = load_project(&e.path()).map(|p| number(&p));
            assert!(n.as_ref().is_ok_and(|n| *n <= now), "step {at}: {}: {n:?}", e.path().display());
        }
        assert!(!shared_saves_of(&f).exists());
        drop(doc);
        std::fs::remove_dir_all(&d).unwrap();
    }
    // the hundred steps are of several saves, the first one without a file among them
    assert!(killed == 100 && during.len() >= 4 && during.contains(&0), "{during:?}");
}
/// The same when an agent goes on after a person: what the person saved is there at every step, and the agent of the next process does not turn it out.
#[test]
fn a_killed_save_of_an_agent_loses_nothing_of_a_person() {
    let _one = one_at_a_time();
    let mut during = std::collections::BTreeSet::new();
    // the steps of the saves of the agent: those of one save of a person are about a dozen
    for at in (18..118u64).step_by(2) {
        let d = dir(&format!("agent{at}"));
        let s = spawn_with(&d, at, 2);
        assert_eq!(s.signal(), Some(9), "step {at}: {s}");
        let now = whole(&d, at);
        during.insert(now);
        let f = path(&d);
        let held = |f: &Path| -> Vec<usize> { std::fs::read_dir(saves_of(f)).into_iter().flatten().flatten().filter_map(|e| load_project(&e.path()).ok()).map(|p| number(&p)).collect() };
        assert!(now <= 2 || held(&f).contains(&2), "step {at}: state {now}, {:?}", held(&f));
        // another process of an agent
        let doc = Document::new(Project::default());
        doc.open(&f).unwrap();
        for k in 1..=9 {
            acting_as("agent:next", || {
                doc.edit("x", "", |p| Ok(p.name = name_of(now + k))).unwrap();
                doc.save(None).unwrap();
            });
        }
        let kept = load_project(&saves_of(&f).join("person.pounce")).map(|p| number(&p)).unwrap_or(0);
        assert_eq!(kept, now.min(2), "step {at}: state {now}, what the person saved: {:?}", held(&f));
        assert!(held(&f).len() <= 5 + 7 + 12 + 3);
        drop(doc);
        std::fs::remove_dir_all(&d).unwrap();
    }
    assert!(during.len() >= 3 && during.contains(&3), "{during:?}");
}
/// Without a fault the child saves them all: what is found above is not an accident of the check.
#[test]
fn the_child_saves_when_it_lives() {
    let _one = one_at_a_time();
    let d = dir("lives");
    assert!(spawn(&d, 1 << 40).success());
    assert_eq!(whole(&d, 0), SAVES);
    std::fs::remove_dir_all(&d).unwrap();
}
/// Bytes, then the disk, then the name, for the project and for its backup; the backup is there before the file is replaced.
#[test]
fn the_disk_before_the_name() {
    let _one = one_at_a_time();
    let d = dir("order");
    let doc = Document::new(film());
    doc.save(Some(&path(&d))).unwrap();
    doc.edit("x", "", |p| Ok(p.name = name_of(1))).unwrap();
    fault::listen(true);
    doc.save(None).unwrap();
    let steps = fault::listen(false);
    let at = |what: &str| steps.iter().rposition(|s| *s == what).unwrap_or_else(|| panic!("no '{what}' in {steps:?}"));
    let (begun, bytes, disk, name) = (at("part"), at("bytes"), at("on disk"), at("named"));
    assert!(begun < bytes && bytes < disk && disk < name, "{steps:?}");
    assert!(steps.iter().filter(|s| **s == "bytes").count() >= 2, "written in one piece: the test has nothing to kill in between");
    let (copy, turned) = (at("backup"), at("turned"));
    assert!(copy < name && name < turned, "{steps:?}");
    drop(doc);
    std::fs::remove_dir_all(&d).unwrap();
}
