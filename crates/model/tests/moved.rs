//! V-6, W7: a project file that is renamed, moved, deleted or replaced while the project is open. A save goes to the file, wherever it is now, and never
//! makes it again where it was; a file that cannot be found is asked about, and nothing is written by itself.
use pn_base::*;
use pn_model::doc::Whereabouts;
use pn_model::*;
use std::path::{Path, PathBuf};

struct Rig {
    dir: PathBuf,
    doc: Document,
    uuid: String,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    /// `a/film.pounce` is open, with a change that is not saved.
    fn new(name: &str) -> Rig {
        let dir = std::env::temp_dir().join(format!("pn-moved-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a")).unwrap();
        let dir = dir.canonicalize().unwrap();
        let doc = Document::new(Project { name: "film".into(), ..Default::default() });
        doc.save(Some(&dir.join("a/film.pounce"))).unwrap();
        let r = Rig { dir, uuid: doc.uuid(), doc };
        r.note("one");
        r.doc.save(None).unwrap();
        r.note("two");
        r
    }
    fn at(&self, p: &str) -> PathBuf {
        self.dir.join(p)
    }
    fn note(&self, t: &str) {
        self.doc.edit("note", "", |p| { p.notes = t.into(); Ok(()) }).unwrap();
    }
    fn mv(&self, from: &str, to: &str) {
        std::fs::create_dir_all(self.at(to).parent().unwrap()).unwrap();
        std::fs::rename(self.at(from), self.at(to)).unwrap();
    }
    fn holds(&self, p: &str) -> String {
        Project::clone(&serialize::load_project(&self.at(p)).unwrap()).notes.to_string()
    }
    /// Saved, and it is there: the same project, nothing else.
    #[track_caller]
    fn goes_to(&self, p: &str) {
        let to = self.doc.save(None).unwrap_or_else(|e| panic!("{e:#}"));
        assert_eq!((to, self.doc.path()), (self.at(p), Some(self.at(p))));
        assert_eq!((self.holds(p), self.doc.uuid(), self.doc.dirty()), (self.doc.snapshot().notes.to_string(), self.uuid.clone(), false));
        let q = serialize::load_project(&self.at(p)).unwrap();
        assert_eq!((q.uuid, self.doc.snapshot().path.to_string()), (self.uuid.clone(), self.at(p).to_string_lossy().into_owned()));
        assert!(matches!(self.doc.whereabouts(), Whereabouts::There));
    }
    /// Not saved: why; nothing was written anywhere, and the project is as unsaved as it was.
    #[track_caller]
    fn asks(&self) -> String {
        let before = tree(&self.dir);
        let e = format!("{:#}", self.doc.save(None).map(|p| p.display().to_string()).expect_err("it was written"));
        assert_eq!(tree(&self.dir), before, "{e}");
        assert!(self.doc.dirty() && self.doc.path() == Some(self.at("a/film.pounce")), "{e}");
        e
    }
}
/// Every file with its bytes, locks apart.
fn tree(d: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = vec![];
    let mut todo = vec![d.to_path_buf()];
    while let Some(d) = todo.pop() {
        out.push((d.clone(), vec![]));
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            match e.path() {
                p if p.is_dir() => todo.push(p),
                p if p.extension().is_some_and(|x| x == "lock") => {}
                p => out.push((p.clone(), std::fs::read(&p).unwrap())),
            }
        }
    }
    out.sort();
    out
}
#[test]
fn renamed() {
    let r = Rig::new("renamed");
    r.mv("a/film.pounce", "a/second.pounce");
    assert!(matches!(r.doc.whereabouts(), Whereabouts::Moved(p) if p == r.at("a/second.pounce")) && r.doc.changed_on_disk().is_none());
    r.goes_to("a/second.pounce");
    assert!(!r.at("a/film.pounce").exists());
    // its lock and its backups go along
    assert!(r.at("a/.second.pounce.lock").exists() && !r.at("a/.film.pounce.lock").exists());
    assert!(r.at("a/.second.pounce.saves/2.pounce").exists() && !r.at("a/.film.pounce.saves").exists());
    // and again
    r.note("three");
    r.mv("a/second.pounce", "a/third.pounce");
    r.goes_to("a/third.pounce");
    // the name it is written with
    r.note("four");
    r.mv("a/third.pounce", "a/Third.pounce");
    if std::fs::metadata(r.at("a/third.pounce")).is_ok() {
        r.goes_to("a/Third.pounce");
        assert!(std::fs::read_dir(r.at("a")).unwrap().flatten().any(|e| e.file_name() == "Third.pounce"));
    }
}
#[test]
fn moved_with_and_without_its_folder() {
    let r = Rig::new("moved");
    r.mv("a/film.pounce", "b/c/film.pounce");
    std::fs::remove_dir_all(r.at("a")).unwrap();
    r.goes_to("b/c/film.pounce");
    assert!(!r.at("a").exists(), "the folder was made again");
    r.note("three");
    r.mv("b", "other");
    r.goes_to("other/c/film.pounce");
    assert!(!r.at("b").exists());
    // undone and redone: the place is no part of the history
    r.note("four");
    r.doc.undo();
    r.mv("other/c/film.pounce", "film2.pounce");
    r.goes_to("film2.pounce");
    r.doc.redo();
    assert_eq!(r.doc.snapshot().path, r.at("film2.pounce").to_string_lossy());
    r.goes_to("film2.pounce");
}
#[test]
fn deleted_is_asked_about() {
    let r = Rig::new("deleted");
    std::fs::remove_file(r.at("a/film.pounce")).unwrap();
    assert!(matches!(r.doc.whereabouts(), Whereabouts::Gone(None)));
    let e = r.asks();
    assert!(e.contains("a/film.pounce is not there any more") && e.contains("save_as") && e.contains("overwrite=true") && e.contains("nothing was written"), "{e}");
    // the work is kept all the same
    assert!(r.doc.autosave().unwrap().is_some());
    // asked so, it is made again in its place, with what was open
    assert_eq!(r.doc.save_over(None).unwrap(), r.at("a/film.pounce"));
    assert!(r.holds("a/film.pounce") == "two" && r.doc.uuid() == r.uuid && !r.doc.dirty());
    // with its folder: not even then
    r.note("three");
    std::fs::remove_dir_all(r.at("a")).unwrap();
    assert!(r.asks().contains("is not there any more"));
    let e = format!("{:#}", r.doc.save_over(None).unwrap_err());
    assert!(e.contains("folder") && !r.at("a").exists(), "{e}");
    // a place that is named
    assert_eq!(r.doc.save(Some(&r.at("new.pounce"))).unwrap(), r.at("new.pounce"));
    assert!(r.holds("new.pounce") == "three" && !r.at("a").exists());
}
#[test]
fn the_trash_is_no_place() {
    let r = Rig::new("trash");
    r.mv("a/film.pounce", ".Trash/film.pounce");
    assert!(matches!(r.doc.whereabouts(), Whereabouts::Gone(Some(p)) if p == r.at(".Trash/film.pounce")));
    let e = r.asks();
    assert!(e.contains("in the Trash"), "{e}");
    // put back
    r.mv(".Trash/film.pounce", "a/film.pounce");
    r.goes_to("a/film.pounce");
}
/// V-6, N9: renamed, and something put back at the old name: the renamed one is as likely somebody's backup as the project. It is asked about.
#[test]
fn a_copy_at_the_old_name_is_asked_about() {
    for other in [false, true] {
        let r = Rig::new(if other { "copy2" } else { "copy" });
        r.mv("a/film.pounce", "a/film.orig.pounce");
        std::fs::copy(r.at("a/film.orig.pounce"), r.at("a/film.pounce")).unwrap();
        if other {
            let d = Document::new(Project::default());
            d.open(&r.at("a/film.pounce")).unwrap();
            d.edit("x", "", |p| { p.notes = "of the copy".into(); Ok(()) }).unwrap();
            d.save(None).unwrap();
        }
        assert!(matches!(r.doc.whereabouts(), Whereabouts::Aside { at, taken: true } if at == r.at("a/film.orig.pounce")));
        let e = r.asks();
        assert!(e.contains("film.orig.pounce") && e.contains("not followed") && e.contains("another file is in its place") && e.contains("save_as") && e.contains("overwrite=true"), "{e}");
        assert!(r.doc.beat().is_none() && r.doc.path() == Some(r.at("a/film.pounce")));
        // its old place again, when that is said: what is there is kept, the renamed one stays
        let was = std::fs::read(r.at("a/film.pounce")).unwrap();
        r.doc.save_over(None).unwrap();
        assert_eq!((r.holds("a/film.pounce").as_str(), r.holds("a/film.orig.pounce").as_str()), ("two", "one"));
        // (in the folder of the one that it was)
        let folders = std::fs::read_dir(r.at("a")).unwrap().flatten().map(|e| e.path()).filter(|d| d.to_string_lossy().ends_with(".saves"));
        assert!(folders.flat_map(|d| std::fs::read_dir(d).unwrap().flatten()).any(|e| std::fs::read(e.path()).unwrap() == was), "what was there is kept");
        r.note("three");
        r.goes_to("a/film.pounce");
    }
}
/// N9: a name that is no project's is a backup, or somebody's way to put it aside.
#[test]
fn no_backup_is_written() {
    for to in ["a/film.pounce.bak", "b/film.pounce.orig", "a/film", "a/film.txt"] {
        let r = Rig::new("bak");
        r.mv("a/film.pounce", to);
        assert!(matches!(r.doc.whereabouts(), Whereabouts::Aside { at, taken: false } if at == r.at(to)), "{to}");
        let e = r.asks();
        assert!(e.contains(&*r.at(to).to_string_lossy()) && e.contains("not followed") && e.contains("no name of a project"), "{to}: {e}");
        assert!(r.doc.beat().is_none() && r.doc.path() == Some(r.at("a/film.pounce")), "{to}");
        assert!(r.doc.changed_on_disk().is_none(), "{to}");
        // another place
        if to.ends_with("bak") {
            r.doc.save(Some(&r.at("a/next.pounce"))).unwrap();
            assert_eq!((r.holds("a/next.pounce").as_str(), r.holds(to).as_str()), ("two", "one"));
            assert!(!r.at("a/film.pounce").exists());
        } else {
            r.doc.save_over(None).unwrap();
            assert_eq!((r.holds("a/film.pounce").as_str(), r.holds(to).as_str()), ("two", "one"));
        }
    }
    // and back: it is the file again
    let r = Rig::new("bakback");
    r.mv("a/film.pounce", "a/film.pounce.bak");
    r.asks();
    r.mv("a/film.pounce.bak", "a/film.pounce");
    r.goes_to("a/film.pounce");
    // the ending written otherwise is the same kind
    r.note("three");
    r.mv("a/film.pounce", "a/other.POUNCE");
    r.goes_to("a/other.POUNCE");
}
/// N8: another project in the place of this one is never written over, whatever is agreed to: also behind a link.
#[test]
fn another_project_is_never_written_over() {
    let other = |r: &Rig, to: &str| {
        let d = Document::new(Project { name: "Holiday".into(), ..Default::default() });
        d.save(Some(&r.at(to))).unwrap();
        std::fs::read(r.at(to)).unwrap()
    };
    for how in ["onto", "onto, put aside", "link", "in its own file"] {
        let r = Rig::new(&format!("other-{}", how.len()));
        let bytes = other(&r, "a/holiday.pounce");
        match how {
            "onto" => r.mv("a/holiday.pounce", "a/film.pounce"),
            "onto, put aside" => {
                r.mv("a/film.pounce", "a/film2.pounce");
                r.mv("a/holiday.pounce", "a/film.pounce")
            }
            "link" => {
                std::fs::remove_file(r.at("a/film.pounce")).unwrap();
                std::os::unix::fs::symlink("holiday.pounce", r.at("a/film.pounce")).unwrap()
            }
            // the same file on the disk, with other content
            _ => std::fs::write(r.at("a/film.pounce"), &bytes).unwrap(),
        }
        let e = r.asks();
        assert!(e.contains("another project") && e.contains("'Holiday'") && e.contains("save_as") && !e.contains("overwrite"), "{how}: {e}");
        assert_eq!(e.contains("film2.pounce"), how.contains("aside"), "{how}: {e}");
        let before = tree(&r.dir);
        let e = format!("{:#}", r.doc.save_over(None).unwrap_err());
        assert!(tree(&r.dir) == before && e.contains("another project"), "{how}: {e}");
        let there = if how == "link" { "a/holiday.pounce" } else { "a/film.pounce" };
        assert_eq!(std::fs::read(r.at(there)).unwrap(), bytes, "{how}");
        r.doc.save(Some(&r.at("a/mine.pounce"))).unwrap();
        assert_eq!(r.holds("a/mine.pounce"), "two", "{how}");
    }
    // a link to its own file: that is the file that is written, and the one that is named
    let r = Rig::new("ownlink");
    r.mv("a/film.pounce", "b/film.pounce");
    std::os::unix::fs::symlink("../b/film.pounce", r.at("a/film.pounce")).unwrap();
    assert_eq!(r.doc.save(None).unwrap().canonicalize().unwrap(), r.at("b/film.pounce"));
    assert!(r.holds("b/film.pounce") == "two" && std::fs::symlink_metadata(r.at("a/film.pounce")).unwrap().file_type().is_symlink());
}
#[test]
fn a_file_in_its_place_is_looked_at() {
    // the file itself is gone, and what has its name is what was read: nothing is lost by writing there
    let r = Rig::new("same");
    let bytes = std::fs::read(r.at("a/film.pounce")).unwrap();
    std::fs::remove_file(r.at("a/film.pounce")).unwrap();
    std::fs::write(r.at("a/film.pounce"), &bytes).unwrap();
    r.goes_to("a/film.pounce");
    // or is something else: it is not written over
    r.note("three");
    let other = String::from_utf8(std::fs::read(r.at("a/film.pounce")).unwrap()).unwrap().replace("two", "somebody");
    std::fs::remove_file(r.at("a/film.pounce")).unwrap();
    std::fs::write(r.at("a/film.pounce"), &other).unwrap();
    assert!(r.asks().contains("changed on disk"));
}
#[test]
fn what_is_at_the_new_place_is_looked_at() {
    // somebody wrote into the file after it was moved
    let r = Rig::new("changed");
    r.mv("a/film.pounce", "b/film.pounce");
    let other = String::from_utf8(std::fs::read(r.at("b/film.pounce")).unwrap()).unwrap().replace("one", "somebody");
    use std::io::Write;
    std::fs::OpenOptions::new().write(true).truncate(true).open(r.at("b/film.pounce")).unwrap().write_all(other.as_bytes()).unwrap();
    let e = format!("{:#}", r.doc.save(None).unwrap_err());
    assert!(e.contains("b/film.pounce changed on disk") && r.holds("b/film.pounce") == "somebody" && !r.at("a/film.pounce").exists(), "{e}");
    // another process has it open there
    let r = Rig::new("held");
    r.mv("a/film.pounce", "b/film.pounce");
    let mut sleep = std::process::Command::new("/bin/sleep").arg("60").spawn().unwrap();
    let lock = serde_json::json!({"host": sys::host_name(), "boot": sys::boot_id(), "pid": sleep.id(), "role": "pounce mcp", "since": 1, "at": 1});
    std::fs::write(r.at("b/.film.pounce.lock"), lock.to_string()).unwrap();
    let e = format!("{:#}", r.doc.save(None).unwrap_err());
    assert!(e.contains("is open in pounce mcp") && r.holds("b/film.pounce") == "one", "{e}");
    let _ = sleep.kill();
    let _ = sleep.wait();
    // a Save As onto the old name is another project
    let r = Rig::new("as");
    r.mv("a/film.pounce", "b/film.pounce");
    assert_eq!(r.doc.save(Some(&r.at("a/film.pounce"))).unwrap(), r.at("a/film.pounce"));
    assert!(r.doc.uuid() != r.uuid && r.holds("b/film.pounce") == "one" && r.holds("a/film.pounce") == "two");
}
/// The lock is kept beside the file, so that another process that opens it there is told.
#[test]
fn the_lock_follows() {
    let r = Rig::new("lock");
    r.mv("a/film.pounce", "b/film.pounce");
    assert!(r.doc.beat().is_none());
    assert!(r.at("b/.film.pounce.lock").exists() && !r.at("a/.film.pounce.lock").exists());
    assert_eq!(r.doc.path(), Some(r.at("b/film.pounce")));
    r.goes_to("b/film.pounce");
}
