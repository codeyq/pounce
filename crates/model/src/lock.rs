//! Who has a project open (7.9): a small file beside it. Another Pounce reads the project and says who has it; it writes only after the project
//! was taken over on purpose. And what the file on disk was when it was read, so that nobody's changes are written over unseen.
use crate::claims;
use pn_base::*;
use serde_json::{Value, json};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::SystemTime;

/// How often a lock says that it is still meant.
pub const BEAT: std::time::Duration = std::time::Duration::from_secs(60);
/// How old the lock of another computer may be.
const STALE: u64 = 200;
static ROLE: OnceLock<String> = OnceLock::new();
/// What this process is, for the ones that find its lock: "window", "pounce mcp".
pub fn role(name: &str) {
    let _ = ROLE.set(name.into());
}
pub(crate) fn role_name() -> &'static str {
    ROLE.get().map_or("", String::as_str)
}
pub(crate) fn began_later(pid: i32, since: u64) -> bool {
    later(pid, since)
}
fn now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
/// Another process that has a project open.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Holder {
    pub host: String,
    pub pid: i32,
    /// "window", "pounce mcp"; empty when an older version wrote it.
    pub role: String,
    /// Seconds since 1970.
    pub since: u64,
}
impl std::fmt::Display for Holder {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let host = self.host.trim_end_matches(".local");
        let what = if self.role.is_empty() { "Pounce" } else { &self.role };
        write!(f, "{what} (process {}", self.pid)?;
        if self.host != sys::host_name() {
            write!(f, " on {host}")?
        }
        if self.since > 0 {
            write!(f, ", since {}", sys::local_time(self.since as i64))?
        }
        f.write_str(")")
    }
}
fn file_of(project: &Path) -> PathBuf {
    // one lock for the file, whatever link leads to it
    let project = crate::guard::real(project).unwrap_or_else(|_| project.into());
    project.with_file_name(crate::saves::beside(file_name(&project.to_string_lossy()), ".lock"))
}
/// Nothing has the name, or a lock has it, as Pounce writes them (or began to): not somebody's file, and not a link to one.
fn replaceable(f: &Path) -> bool {
    let ours = |d: Vec<u8>| match serde_json::from_slice::<Value>(&d) {
        Ok(v) => v["host"].is_string() && v["pid"].is_number(),
        Err(_) => d.is_empty() || [&b"{\"host\":"[..], b"{\"at\":"].iter().any(|x| d.starts_with(x)),
    };
    match std::fs::symlink_metadata(f) {
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        Ok(m) => m.is_file() && m.len() < 4096 && pn_base::bounded::read(f, 4096).is_ok_and(ours),
    }
}
/// The process with this number began after the lock was taken: it is another one.
fn later(pid: i32, since: u64) -> bool {
    since > 1_000_000_000 && sys::process_began(pid).is_some_and(|t| t > since + 1)
}
/// Who else has the project open. One that is shared is open in several places, and held by none of them for the others.
pub fn holder(project: &Path) -> Option<Holder> {
    use crate::doc::shared;
    if shared::is_shared(project) {
        if shared::here(project) {
            return None;
        }
        if let Some(w) = shared::somebody(project) {
            return Some(Holder { host: w.host, pid: w.pid, role: w.role, since: w.since });
        }
    }
    let v: Value = serde_json::from_str(&pn_base::bounded::text(&file_of(project), 64 << 10).ok()?).ok()?;
    let h = Holder {
        host: v["host"].as_str()?.into(),
        pid: v["pid"].as_i64().unwrap_or(0) as i32,
        role: v["role"].as_str().unwrap_or("").into(),
        since: v["since"].as_u64().unwrap_or(0),
    };
    let other = || match v["began"].as_u64() {
        Some(b) => sys::process_began(h.pid).is_some_and(|t| t != b),
        None => later(h.pid, h.since),
    };
    let alive = if v["boot"] == claims::boot() {
        // this start of this computer: it is known
        h.pid != std::process::id() as i32 && sys::process_alive(h.pid) && !other()
    } else if v["mac"] == claims::mac() {
        // this computer, before it started again
        false
    } else {
        // another one, whatever it is called
        now() < v["at"].as_u64().unwrap_or(0) + STALE
    };
    alive.then_some(h)
}
/// The lock of this process on a project; let go of when dropped.
#[derive(Default)]
pub(crate) struct Lock {
    file: Option<PathBuf>,
    since: u64,
    /// It was this process's, and somebody else took it.
    lost: bool,
    /// Several have the film open: it says so to versions that do not know that.
    pub(crate) shared: bool,
    /// The opening that shares it.
    pub(crate) opening: String,
    /// Of the lock that is held: the project, whether it was shared, by which opening.
    held: Option<(PathBuf, bool, String)>,
}
impl Lock {
    /// Who else has it: nothing is taken then.
    pub fn take(&mut self, project: &Path) -> Option<Holder> {
        match holder(project) {
            Some(h) => {
                self.release();
                Some(h)
            }
            None => {
                // a folder that cannot be written needs no lock; what was held is let go of all the same
                if self.seize(project).is_err() {
                    self.release()
                }
                None
            }
        }
    }
    /// Takes it, whoever has it. When it cannot be written, nothing changes.
    pub fn seize(&mut self, project: &Path) -> std::io::Result<()> {
        let f = file_of(project);
        let mine = self.file.as_ref() == Some(&f);
        let since = if mine { self.since } else { now() };
        let role = ROLE.get().map_or("", String::as_str);
        let pid = std::process::id();
        let mut v = json!({"host": sys::host_name(), "mac": claims::mac(), "boot": claims::boot(), "pid": pid, "began": sys::process_began(pid as i32), "role": role, "since": since, "at": now()});
        if self.shared {
            v["shared"] = json!(true)
        }
        if !replaceable(&f) {
            return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, format!("{} is not a lock of Pounce", f.display())));
        }
        fault::step("lock");
        std::fs::write(&f, v.to_string())?;
        fault::step("lock");
        if !mine {
            self.release();
        }
        (self.file, self.since, self.lost) = (Some(f), since, false);
        self.held = Some((project.into(), self.shared, self.opening.clone()));
        Ok(())
    }
    /// Whether the film is shared from now on, and by which opening.
    pub(crate) fn share(&mut self, opening: Option<String>) {
        self.shared = opening.is_some();
        self.opening = opening.unwrap_or_default();
    }
    /// Still meant. Somebody who took the project over meanwhile keeps it, and is returned.
    pub fn beat(&mut self, project: &Path) -> Option<Holder> {
        self.file.as_ref()?;
        let h = self.take(project);
        self.lost = h.is_some();
        h
    }
    /// Who took it from this process and has it still.
    pub fn lost(&mut self, project: &Path) -> Option<Holder> {
        if self.file.is_none() && !self.lost {
            return None;
        }
        let h = holder(project);
        // `beat` finds it as well, for whoever asks there
        self.lost = h.is_some();
        h
    }
    pub fn release(&mut self) {
        self.lost = false;
        let held = self.held.take();
        let Some(f) = self.file.take() else { return };
        // a film that others have open as well: its lock is theirs from now on, not given up (a version that knows nothing of sharing knows only this lock)
        if let Some((project, true, opening)) = &held
            && let Some(v) = crate::doc::shared::heir(project, opening)
        {
            if replaceable(&f) {
                fault::step("lock");
                let _ = std::fs::write(&f, v.to_string());
            }
            return;
        }
        // not one that somebody else has put there
        let mine = pn_base::bounded::text(&f, 64 << 10).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).is_some_and(|v| v["pid"] == std::process::id() && v["boot"] == claims::boot());
        if mine {
            let _ = std::fs::remove_file(f);
        }
    }
}
impl Drop for Lock {
    fn drop(&mut self) {
        self.release()
    }
}
/// Where the file of a project is.
#[derive(Clone, Debug, PartialEq)]
pub enum Whereabouts {
    /// Where it was read or written; also when the project has none.
    There,
    /// Renamed, or moved with or without its folder.
    Moved(PathBuf),
    /// Not found, or in the Trash.
    Gone(Option<PathBuf>),
    /// Found at `at`, and not followed: something else is in the old place (`taken`), or its name is not that of a project any more. It is
    /// somebody's backup, as far as can be told.
    Aside { at: PathBuf, taken: bool },
}
/// A file as it was when it was read or written.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Disk {
    /// Device and number: the same file under any name.
    id: (u64, u64),
    len: u64,
    at: Option<SystemTime>,
    hash: u64,
    volume: Option<String>,
}
/// The names end alike.
fn same_kind(a: &Path, b: &Path) -> bool {
    let end = |p: &Path| p.extension().map(|e| e.to_string_lossy().to_lowercase());
    end(a) == end(b)
}
impl Disk {
    /// Device and number.
    pub fn id(&self) -> (u64, u64) {
        self.id
    }
    /// Which file it is, and what it holds.
    pub fn seen(&self) -> crate::saves::Seen {
        crate::saves::Seen { ino: self.id.1, hash: self.hash }
    }
    pub fn of(p: &Path) -> Option<Disk> {
        Disk::of_bytes(p, &pn_base::bounded::read(p, pn_base::bounded::PROJECT).ok()?)
    }
    /// What was read of it is known.
    pub fn of_bytes(p: &Path, bytes: &[u8]) -> Option<Disk> {
        let m = std::fs::metadata(p).ok()?;
        Some(Disk { id: (m.dev(), m.ino()), len: m.len(), at: m.modified().ok(), hash: hash64(bytes, 0), volume: sys::volume(p) })
    }
    /// What was written here, under the name that it has taken.
    pub fn written(p: &Path, m: &std::fs::Metadata, bytes: &[u8]) -> Disk {
        Disk { id: (m.dev(), m.ino()), len: m.len(), at: m.modified().ok(), hash: hash64(bytes, 0), volume: sys::volume(p) }
    }
    /// For work that is begun from it.
    pub fn begun(&self, how: crate::whose::How) -> crate::whose::Begun {
        crate::whose::Begun { volume: self.volume.clone(), dev: Some(self.id.0), number: Some(self.id.1), hash: Some(self.hash), how }
    }
    /// Where it is now, when it was at `p`.
    pub fn whereabouts(&self, p: &Path) -> Whereabouts {
        let here = std::fs::metadata(p).ok();
        let found = sys::file_by_number(self.id.0, self.id.1);
        if here.as_ref().is_some_and(|m| (m.dev(), m.ino()) == self.id) {
            // the same place under a name that is written otherwise
            let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let other = |f: &PathBuf| name(f) != name(p) && name(f).eq_ignore_ascii_case(&name(p));
            return found.filter(other).map_or(Whereabouts::There, |f| Whereabouts::Moved(p.with_file_name(name(&f))));
        }
        let trash = |p: &Path| p.components().any(|c| matches!(c.as_os_str().to_str(), Some(".Trash" | ".Trashes")));
        match found {
            Some(f) if trash(&f) => Whereabouts::Gone(Some(f)),
            Some(f) if std::fs::symlink_metadata(p).is_ok() => Whereabouts::Aside { at: f, taken: true },
            Some(f) if !same_kind(&f, p) => Whereabouts::Aside { at: f, taken: false },
            Some(f) => Whereabouts::Moved(f),
            // something has its name: what it holds is looked at (`changed`)
            None if here.is_some() => Whereabouts::There,
            None => Whereabouts::Gone(None),
        }
    }
    /// Seconds since 1970 of the change when the file is not this one any more. A file that is gone has not been changed by anybody.
    pub fn changed(&self, p: &Path) -> Option<u64> {
        let m = std::fs::metadata(p).ok()?;
        let at = m.modified().ok();
        if (m.len(), at) == (self.len, self.at) || Disk::of(p).is_none_or(|d| d.hash == self.hash) {
            return None;
        }
        Some(at.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;
    fn dir(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pn-lock-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    /// Somebody's file of that name, and a link in its place, are not written over; the project is open all the same.
    /// H13 of V-6, round 17: a name as long as names can be has a lock; and a lock counts for the process that took it, not for whoever has its number now.
    #[test]
    fn long_names_and_old_numbers() {
        let d = std::env::temp_dir().join(format!("pn-lock-long-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        for n in [200, 242, 243, 248] {
            let f = d.join(format!("{}.pounce", "n".repeat(n)));
            std::fs::write(&f, "x").unwrap();
            let mut l = Lock::default();
            assert!(l.take(&f).is_none() && l.seize(&f).is_ok() && file_of(&f).exists(), "{n}");
            assert_eq!(n + 7 + 6 <= 255, file_of(&f).file_name().unwrap().to_string_lossy() == format!(".{}.pounce.lock", "n".repeat(n)));
        }
        let f = d.join("f.pounce");
        std::fs::write(&f, "x").unwrap();
        let mut other = std::process::Command::new("/bin/sleep").arg("60").spawn().unwrap();
        let began = sys::process_began(other.id() as i32).unwrap();
        assert!(now().abs_diff(began) < 60 && sys::process_began(1).is_none_or(|t| t < began));
        for (since, held) in [(began - 1000, false), (began - 2, false), (began, true), (began + 10, true), (1, true)] {
            let v = json!({"host": sys::host_name(), "boot": sys::boot_id(), "pid": other.id(), "role": "pounce mcp", "since": since, "at": since});
            std::fs::write(file_of(&f), v.to_string()).unwrap();
            assert_eq!(holder(&f).is_some(), held, "{since} {began}");
        }
        other.kill().unwrap();
        other.wait().unwrap();
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn only_a_lock_is_replaced() {
        let d = dir("foreign");
        let (project, theirs) = (d.join("film.pounce"), d.join("precious.mov"));
        std::fs::write(&theirs, "precious").unwrap();
        let f = file_of(&project);
        std::fs::write(&f, "my notes on this film").unwrap();
        let mut l = Lock::default();
        assert!(l.seize(&project).is_err());
        assert_eq!((l.take(&project), std::fs::read_to_string(&f).unwrap().as_str()), (None, "my notes on this film"));
        drop(l);
        std::fs::remove_file(&f).unwrap();
        std::os::unix::fs::symlink(&theirs, &f).unwrap();
        assert!(Lock::default().seize(&project).is_err());
        assert_eq!(std::fs::read_to_string(&theirs).unwrap(), "precious");
        // one that was being written when the power went, and one of a process that is gone
        std::fs::remove_file(&f).unwrap();
        for was in ["", "{\"at\":12", "{\"host\":\"a"] {
            std::fs::write(&f, was).unwrap();
            let mut l = Lock::default();
            l.seize(&project).unwrap();
            l.seize(&project).unwrap();
            assert!(std::fs::read_to_string(&f).unwrap().contains("boot"));
            l.release();
            assert!(!f.exists());
        }
        std::fs::remove_dir_all(d).unwrap();
    }
    fn named(n: &str) -> Project {
        Project { name: n.into(), ..Default::default() }
    }
    /// A lock as another process of this computer writes it.
    fn foreign(project: &Path, pid: u32) {
        let v = json!({"host": sys::host_name(), "boot": sys::boot_id(), "pid": pid, "role": "pounce mcp", "since": now(), "at": now()});
        std::fs::write(file_of(project), v.to_string()).unwrap();
    }
    #[test]
    fn one_place_writes() {
        let d = dir("one");
        let f = d.join("a.pounce");
        let doc = Document::new(named("one"));
        doc.save(Some(&f)).unwrap();
        assert!(file_of(&f).exists() && doc.holder().is_none());
        drop(doc);
        assert!(!file_of(&f).exists(), "let go of");
        // another process has it: it is read, not written, under any name that is taken
        let mut other = std::process::Command::new("/bin/sleep").arg("60").spawn().unwrap();
        foreign(&f, other.id());
        let before = std::fs::read(&f).unwrap();
        let doc = Document::new(Project::default());
        doc.open(&f).unwrap();
        let h = doc.holder().unwrap();
        assert!(h.pid == other.id() as i32 && h.to_string().contains("pounce mcp (process"), "{h}");
        doc.edit("x", "", |p| {
            p.name = "two".into();
            Ok(())
        })
        .unwrap();
        for r in [doc.save(None), doc.save(Some(&f))] {
            let e = format!("{:#}", r.unwrap_err());
            assert!(e.contains("is open in pounce mcp") && e.contains("take_over") && e.contains("save_as"), "{e}");
        }
        assert_eq!(std::fs::read(&f).unwrap(), before);
        assert!(doc.beat().is_none(), "what is not held is not lost");
        // somewhere else it may be written
        doc.save(Some(&d.join("b.pounce"))).unwrap();
        assert!(doc.holder().is_none() && file_of(&f).exists() && file_of(&d.join("b.pounce")).exists());
        // taken over on purpose
        doc.open(&f).unwrap();
        assert_eq!(doc.take_over().unwrap().unwrap().pid, other.id() as i32);
        doc.save(None).unwrap();
        // and taken away again: noticed at the next beat and at the next save
        foreign(&f, other.id());
        assert_eq!(doc.beat().unwrap().pid, other.id() as i32);
        assert!(doc.save(None).is_err());
        other.kill().unwrap();
        other.wait().unwrap();
        // the lock of a process that ended means nothing
        assert!(doc.holder().is_none());
        doc.save(None).unwrap();
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn what_changed_on_disk_is_not_written_over() {
        let d = dir("disk");
        let f = d.join("a.pounce");
        let (a, b) = (Document::new(named("a")), Document::new(Project::default()));
        a.save(Some(&f)).unwrap();
        b.open(&f).unwrap();
        let name = |doc: &Document, n: &str| {
            doc.edit("x", "", |p| {
                p.name = n.into();
                Ok(())
            })
            .unwrap()
        };
        name(&b, "from b");
        b.save(None).unwrap();
        name(&a, "from a");
        assert!(a.changed_on_disk().is_some() && b.changed_on_disk().is_none());
        let e = format!("{:#}", a.save(None).unwrap_err());
        assert!(e.contains("changed on disk") && e.contains("save_as") && e.contains("overwrite"), "{e}");
        assert!(std::fs::read_to_string(&f).unwrap().contains("from b"));
        // touched, with the same content: not a change
        let s = std::fs::read(&f).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&f, s).unwrap();
        assert!(b.changed_on_disk().is_none());
        name(&b, "b again");
        b.save(None).unwrap();
        // on purpose, and what was there is kept beside
        a.save_over(None).unwrap();
        assert!(std::fs::read_to_string(&f).unwrap().contains("from a") && a.changed_on_disk().is_none());
        let kept = std::fs::read_to_string(d.join(".a.pounce.saves/1.pounce")).unwrap();
        assert!(kept.contains("b again"));
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// A process that died between the copy and the turn: what it replaced becomes a backup with the next save.
    #[test]
    fn a_backup_that_was_not_turned_is_not_lost() {
        let d = dir("turn");
        let f = d.join("a.pounce");
        let doc = Document::new(named("one"));
        doc.save(Some(&f)).unwrap();
        let name = |n: &str| {
            doc.edit("x", "", |p| {
                p.name = n.into();
                Ok(())
            })
            .unwrap()
        };
        std::fs::create_dir(d.join(".a.pounce.saves")).unwrap();
        std::fs::write(d.join(".a.pounce.saves/replaced"), "older").unwrap();
        name("two");
        doc.save(None).unwrap();
        let read = |n: &str| std::fs::read_to_string(d.join(".a.pounce.saves").join(n)).unwrap_or_default();
        assert!(read("1.pounce").contains("one") && read("2.pounce") == "older" && !d.join(".a.pounce.saves/replaced").exists());
        // the same content as the file: it died before the name was taken, there is nothing to keep
        std::fs::copy(&f, d.join(".a.pounce.saves/replaced")).unwrap();
        name("three");
        doc.save(None).unwrap();
        assert!(read("1.pounce").contains("two") && read("2.pounce").contains("one") && read("3.pounce") == "older" && read("4.pounce").is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn two_processes_keep_two_autosaves() {
        let d = dir("auto");
        let f = d.join("a.pounce");
        let doc = Document::new(named("auto"));
        doc.save(Some(&f)).unwrap();
        let edit = |n: &str| {
            doc.edit("x", "", |p| {
                p.lut_dirs.push(n.into());
                Ok(())
            })
            .unwrap()
        };
        edit("/1");
        let one = doc.autosave().unwrap().unwrap();
        let mut other = std::process::Command::new("/bin/sleep").arg("60").spawn().unwrap();
        foreign(&f, other.id());
        edit("/2");
        assert_eq!(doc.autosave().unwrap().unwrap(), one, "what it has kept is its own, whoever has the file now");
        // and another opening has another one
        let b = crate::doc::Document::default();
        b.open(&f).unwrap();
        b.edit("x", "", |p| Ok(p.lut_dirs.push("/3".into()))).unwrap();
        let two = b.autosave().unwrap().unwrap();
        other.kill().unwrap();
        other.wait().unwrap();
        assert_ne!(one, two);
        let _ = (std::fs::remove_file(one), std::fs::remove_file(two));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
