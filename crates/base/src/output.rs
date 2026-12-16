//! Files that appear under their name only when they are complete. The work goes on beside the destination (".name.part-…") and is renamed at
//! the end: over what is there when that was agreed to, else exclusively. What a process that died left behind is removed by the next one.
use crate::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io;
use std::os::unix::fs::{FileExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};
use std::sync::{Arc, Mutex, OnceLock};

/// When something is there already at the end.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Taken {
    /// It was agreed to replace it. What cannot be replaced (a folder, a locked file) stays, and what was made is kept like with `Number`.
    Replace,
    /// It was agreed to replace what was there then: this file, as it was, or nothing. What came or changed since, whoever wrote it, stays, and what
    /// was made is kept like with `Number`.
    Only(Option<Seen>),
    /// The same, but then it is an error and what was made is dropped: for what has no other name (a frame has its number).
    OnlyOrFail(Option<Seen>),
    /// What was made is kept under the next free number: "name 2.mov".
    #[default]
    Number,
    /// An error; what was made is dropped.
    Fail,
}
impl Taken {
    /// Over what has the name only when that was said (`overwrite`): else something that came since it was looked for stays.
    pub fn said(overwrite: bool) -> Taken {
        if overwrite { Taken::Replace } else { Taken::Fail }
    }
}
/// Which file has a name, and its state: what an agreement to replace it is about. A link is itself, not what it points to.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Seen {
    dev: u64,
    ino: u64,
    len: u64,
    modified: (i64, i64),
}
impl Seen {
    pub fn of(p: &Path) -> Option<Seen> {
        std::fs::symlink_metadata(p).ok().map(|m| Seen::by(&m))
    }
    pub fn by(m: &std::fs::Metadata) -> Seen {
        use std::os::unix::fs::MetadataExt;
        Seen { dev: m.dev(), ino: m.ino(), len: m.len(), modified: (m.mtime(), m.mtime_nsec()) }
    }
    /// Removes the file of this name when it is still this one, as it was. `false`: it is not, and what has the name stays.
    pub fn remove_exactly(&self, p: &Path) -> io::Result<bool> {
        match std::fs::symlink_metadata(p) {
            Ok(m) if Seen::by(&m) == *self => std::fs::remove_file(p).map(|_| true),
            Ok(_) => Ok(false),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }
    /// Which file it is, whatever is in it.
    pub fn alone(self) -> Seen {
        Seen { len: 0, modified: (0, 0), ..self }
    }
    /// The disk that it is on.
    pub fn disk(self) -> Seen {
        Seen { ino: 0, ..self.alone() }
    }
    /// Its size, and when it was changed (seconds since 1970).
    pub fn size(&self) -> (u64, i64) {
        (self.len, self.modified.0)
    }
}
pub struct Output {
    path: PathBuf,
    tmp: PathBuf,
    f: File,
    taken: Taken,
    /// Position of `Write` and `Seek`.
    pos: u64,
    full: Option<Arc<AtomicU64>>,
    /// Nothing was written since it was flushed to the disk.
    settled: AtomicBool,
    done: bool,
    /// An agent of this session makes it (0: nobody like that).
    agent: u64,
}
impl Output {
    pub fn create(path: &Path, taken: Taken) -> Result<Output> {
        Output::create_as(path, taken, None, false)
    }
    /// The same of what Pounce keeps for itself: the only way into its settings and its library (`ground`).
    pub fn own(path: &Path, taken: Taken) -> Result<Output> {
        Output::create_as(path, taken, None, true)
    }
    /// The same, made at a place of the caller's on the same volume until it takes its name. Whoever takes that place away keeps it from taking its name.
    pub fn create_at(path: &Path, taken: Taken, tmp: &Path) -> Result<Output> {
        Output::create_as(path, taken, Some(tmp), false)
    }
    fn create_as(path: &Path, taken: Taken, at: Option<&Path>, kept: bool) -> Result<Output> {
        static SEQ: AtomicU32 = AtomicU32::new(0);
        let name = path.file_name().context("no file name")?.to_string_lossy().into_owned();
        let asked = ground::ask(path, kept)?;
        if let Some(d) = path.parent() {
            sweep(d);
        }
        // a name of full length still has room for the rest
        let mut cut = name.len().min(190);
        while !name.is_char_boundary(cut) {
            cut -= 1
        }
        let beside = || path.with_file_name(format!(".{}{MARK}{}-{}-{}", &name[..cut], origin(), std::process::id(), SEQ.fetch_add(1, Relaxed)));
        let tmp = at.map_or_else(beside, Path::to_path_buf);
        // who may not read what is there may not read what is going to be there
        let was = replaced(path).filter(|_| !matches!(taken, Taken::Number | Taken::Fail));
        let mode = was.map_or(0o666, |m| m.permissions().mode() & 0o666 | 0o600);
        let f = std::fs::OpenOptions::new().read(true).write(true).create_new(true).mode(mode).open(&tmp);
        let f = f.with_context(|| format!("cannot write {}", path.display()))?;
        // (a folder may have given way to a link since)
        ground::still(&f, path, &asked, kept).inspect_err(|_| _ = std::fs::remove_file(&tmp))?;
        fault::step("part");
        let full = full_for(path);
        Ok(Output { path: path.into(), tmp, f, taken, pos: 0, full, settled: AtomicBool::new(false), done: false, agent: ground::for_agent() })
    }
    /// The same, beginning as what `from` holds: a clone where the disk makes one, which copies no byte.
    pub fn clone_of(path: &Path, from: &Path, taken: Taken) -> Result<Output> {
        let mut o = Output::create(path, taken)?;
        // (a clone is made under a name that is free)
        std::fs::remove_file(&o.tmp)?;
        crate::bounded::open(from).with_context(|| format!("cannot read {}", from.display()))?;
        let n = std::fs::copy(from, &o.tmp);
        // (what there is of it is the output now, which goes with it)
        match std::fs::OpenOptions::new().read(true).write(true).open(&o.tmp) {
            Ok(f) => o.f = f,
            Err(e) if n.is_ok() => return Err(AnyError::new(e).context(format!("cannot write {}", path.display()))),
            Err(_) => {}
        }
        let n = n.with_context(|| format!("cannot write {}", path.display()))?;
        o.room(0)?;
        o.settled.store(false, Relaxed);
        o.pos = n;
        Ok(o)
    }
    /// Where the work goes on until it is complete.
    pub fn temporary(&self) -> &Path {
        &self.tmp
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// The number of the file, which it keeps with its name.
    pub fn number(&self) -> u64 {
        use std::os::unix::fs::MetadataExt;
        self.f.metadata().map_or(0, |m| m.ino())
    }
    /// Of the file that is made, whatever has its name later.
    pub fn metadata(&self) -> io::Result<std::fs::Metadata> {
        self.f.metadata()
    }
    fn room(&self, n: usize) -> io::Result<()> {
        let Some(left) = &self.full else { return Ok(()) };
        match left.try_update(AcqRel, Acquire, |l| l.checked_sub(n as u64)) {
            Ok(_) => Ok(()),
            Err(_) => Err(io::Error::from(io::ErrorKind::StorageFull)),
        }
    }
    pub fn write_all_at(&self, d: &[u8], at: u64) -> io::Result<()> {
        self.put(d, at).inspect_err(|e| {
            if matches!(e.kind(), io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded) {
                tell_full(self.path())
            }
        })
    }
    fn put(&self, d: &[u8], at: u64) -> io::Result<()> {
        self.room(d.len())?;
        self.settled.store(false, Relaxed);
        if fault::any() {
            // in pieces, with a step between them
            for (i, c) in d.chunks(64 << 10).enumerate() {
                self.f.write_all_at(c, at + (i << 16) as u64)?;
                fault::step("bytes");
            }
            return Ok(());
        }
        self.f.write_all_at(d, at)
    }
    pub fn read_exact_at(&self, d: &mut [u8], at: u64) -> io::Result<()> {
        self.f.read_exact_at(d, at)
    }
    pub fn set_len(&self, n: u64) -> io::Result<()> {
        self.settled.store(false, Relaxed);
        if let Some(left) = &self.full {
            // (what is cut off is room again)
            left.fetch_add(self.f.metadata()?.len().saturating_sub(n), AcqRel);
        }
        self.f.set_len(n)
    }
    /// Flush to disk and take the name. Returns the name that was taken: what is complete is hours of work and is kept under another name
    /// when this one cannot be had, in the folder where it was made, wherever that is now. Only `Taken::Fail` drops it.
    pub fn commit(mut self) -> Result<PathBuf> {
        life::check()?;
        let r = match self.flushed() {
            Ok(()) if self.drops() => self.exactly(),
            Ok(()) => self.somewhere(),
            // it may be whole all the same: it stays, and the message says where
            Err(e) if self.drops() => Err(e),
            Err(e) => match self.somewhere() {
                Ok(p) => Err(e.context(format!("what was written is in {}", p.display()))),
                Err(_) => Err(e),
            },
        };
        // without any name it still has the one it was made under
        self.done = r.is_ok() || !self.drops();
        self.told(&r);
        r.with_context(|| format!("cannot write {}", self.path.display()))
    }
    /// Without the name it is dropped.
    fn drops(&self) -> bool {
        matches!(self.taken, Taken::Fail | Taken::OnlyOrFail(_))
    }
    /// What was written is on the disk: after this only the name can fail.
    pub fn settle(&self) -> Result<()> {
        self.flushed().with_context(|| format!("cannot write {}", self.path.display()))
    }
    fn flushed(&self) -> Result<()> {
        if !self.settled.load(Relaxed) {
            self.f.sync_all().context("flushing to disk")?;
            fault::step("on disk");
            self.settled.store(true, Relaxed);
        }
        Ok(())
    }
    /// The name or nothing: for data that somebody still has.
    pub fn commit_exactly(mut self) -> Result<PathBuf> {
        life::check()?;
        let r = self.flushed().and_then(|_| self.exactly());
        self.done = r.is_ok();
        self.told(&r);
        r.with_context(|| format!("cannot write {}", self.path.display()))
    }
    /// Takes the place of the file that was there (`was`; None: nothing was) and of no other one. `false`: something else is there, or what was made was taken away;
    /// nothing is changed then, and what was made is dropped.
    pub fn commit_over(mut self, was: impl Into<Option<Seen>>) -> Result<bool> {
        let was = was.into();
        life::check()?;
        let r = self.flushed().and_then(|_| self.over(was));
        self.done = matches!(r, Ok(true));
        if let Ok(true) = r {
            self.told(&Ok(self.path.clone()))
        }
        r.with_context(|| format!("cannot write {}", self.path.display()))
    }
    fn over(&self, was: Option<Seen>) -> Result<bool> {
        let new = || match sys::rename_new(&self.tmp, &self.path) {
            Ok(()) => {
                fault::step("named");
                Ok(true)
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(false),
            Err(e) => Err(e.into()),
        };
        match was.map_or_else(new, |w| self.instead(w)) {
            Err(e) if e.downcast_ref::<io::Error>().is_some_and(|e| e.kind() == io::ErrorKind::NotFound) && std::fs::symlink_metadata(&self.tmp).is_err() => Ok(false),
            r => r,
        }
    }
    /// This is the file that is made, whatever it is called.
    fn is(&self, p: &Path) -> bool {
        use std::os::unix::fs::MetadataExt;
        std::fs::symlink_metadata(p).ok().zip(self.f.metadata().ok()).is_some_and(|(a, b)| (a.dev(), a.ino()) == (b.dev(), b.ino()))
    }
    /// Takes the place of the very file that was there (`was`), with everything that it has besides its bytes. `false`: another one is there, and keeps its name.
    fn instead(&self, was: Seen) -> Result<bool> {
        if Seen::of(&self.path) != Some(was) {
            return Ok(false);
        }
        if replaced(&self.path).is_some() {
            self.wear()?;
            fault::step("worn");
        } else if self.path.is_dir() && !self.path.is_symlink() {
            return Err(io::Error::from(io::ErrorKind::IsADirectory).into());
        }
        let no_swap = fault::any() && fault::take(&format!("no swap {}", self.path.display()));
        match if no_swap { Err(io::Error::from_raw_os_error(libc::ENOTSUP)) } else { sys::rename_swap(&self.tmp, &self.path) } {
            Ok(()) => {
                fault::step("named");
                self.let_go(was)
            }
            // a volume that cannot do that (a server): looked at once more, and then at once
            Err(e) if matches!(e.raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL | libc::ENOSYS)) => {
                if Seen::of(&self.path) != Some(was) {
                    return Ok(false);
                }
                std::fs::rename(&self.tmp, &self.path)?;
                fault::step("named");
                Ok(true)
            }
            Err(e) => Err(e.into()),
        }
    }
    /// They have changed places: what had the name goes, when it is the one that was meant. Somebody who has no turn may have written in the moment between:
    /// theirs has its name again, and the newest of them; what cannot have it again has one beside it.
    fn let_go(&self, was: Seen) -> Result<bool> {
        match std::fs::symlink_metadata(&self.tmp) {
            Ok(m) if Seen::by(&m) == was => {
                let _ = std::fs::remove_file(&self.tmp);
                return Ok(true);
            }
            // (whoever took the turn from here meanwhile took what it was made in away, and reads what has the name now)
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(true),
            Ok(_) => {
                for _ in 0..2 {
                    if sys::rename_swap(&self.tmp, &self.path).is_err() || self.is(&self.tmp) {
                        break;
                    }
                }
            }
            // nobody knows what it is
            Err(_) => {}
        }
        if !self.is(&self.tmp) && std::fs::symlink_metadata(&self.tmp).is_ok() {
            match free(&self.tmp, &self.path) {
                Ok(p) => say(format!("{}: somebody else wrote it in the same moment; theirs is {}", self.path.display(), p.display())),
                Err(_) => keep(&self.tmp),
            }
        }
        Ok(self.is(&self.path))
    }
    fn exactly(&self) -> Result<PathBuf> {
        let at = self.named()?;
        fault::step("named");
        Ok(at)
    }
    fn named(&self) -> Result<PathBuf> {
        match self.taken {
            Taken::Replace => self.replace()?,
            Taken::Only(was) | Taken::OnlyOrFail(was) => match (was, Seen::of(&self.path)) {
                (Some(was), Some(_)) if self.instead(was)? => {}
                // nothing is there (any more): only as long as that is so
                (_, None) => match sys::rename_new(&self.tmp, &self.path) {
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists && matches!(self.taken, Taken::Only(_)) => return free(&self.tmp, &self.path),
                    r => r?,
                },
                (was, _) if matches!(self.taken, Taken::OnlyOrFail(_)) => {
                    let what = if was.is_some() { "what is there is not the file that was there when it was agreed to replace it" } else { "a file came to this place meanwhile" };
                    return Err(io::Error::new(io::ErrorKind::AlreadyExists, what).into());
                }
                _ => return free(&self.tmp, &self.path),
            },
            Taken::Fail => sys::rename_new(&self.tmp, &self.path)?,
            Taken::Number => return free(&self.tmp, &self.path),
        }
        Ok(self.path.clone())
    }
    /// Takes the place of a file, with everything that it has besides its bytes. Not of one that may not be changed.
    fn replace(&self) -> Result<()> {
        if replaced(&self.path).is_some() {
            self.wear()?;
            fault::step("worn");
        }
        Ok(std::fs::rename(&self.tmp, &self.path)?)
    }
    fn wear(&self) -> Result<()> {
        changeable(&self.path)?;
        let left = sys::wear(&self.path, &self.f);
        if !left.is_empty() {
            let said = format!("{}: {} could not be kept", self.path.display(), left.join(", "));
            logw!("files", "{said}");
            LEFT.with_borrow_mut(|l| if l.len() < 20 { l.push(said) })
        }
        Ok(())
    }
    /// A file of somebody has its name now (what Pounce keeps for itself is no news).
    fn told(&self, r: &Result<PathBuf>) {
        if let Ok(p) = r {
            made(p, &self.f);
            if self.agent != 0 {
                by_agent(p, &self.f, self.agent)
            }
            life::did_file(p)
        }
    }
    fn somewhere(&self) -> Result<PathBuf> {
        let first = match self.exactly() {
            Ok(p) => return Ok(p),
            Err(e) => e,
        };
        // the folder was renamed or moved meanwhile: the file went with it
        let now = sys::path_of(&self.f).filter(|p| self.is(p)).unwrap_or_else(|| self.tmp.clone());
        let name = self.path.file_name().unwrap_or_default();
        match free(&now, &now.with_file_name(name)) {
            Ok(p) => Ok(p),
            Err(_) if now.exists() => {
                keep(&now);
                Err(first.context(format!("what was made is in {}", now.display())))
            }
            Err(_) => match self.path.parent().filter(|d| !d.exists()) {
                Some(d) => Err(first.context(format!("the folder {} was removed meanwhile, and what was made with it", d.display()))),
                None => Err(first),
            },
        }
    }
}
impl io::Write for Output {
    fn write(&mut self, d: &[u8]) -> io::Result<usize> {
        self.room(d.len())?;
        self.settled.store(false, Relaxed);
        let n = self.f.write_at(d, self.pos)?;
        self.pos += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
impl io::Seek for Output {
    fn seek(&mut self, p: io::SeekFrom) -> io::Result<u64> {
        let at = match p {
            io::SeekFrom::Start(n) => n as i64,
            io::SeekFrom::Current(d) => self.pos as i64 + d,
            io::SeekFrom::End(d) => self.f.metadata()?.len() as i64 + d,
        };
        self.pos = u64::try_from(at).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        Ok(self.pos)
    }
}
impl Drop for Output {
    fn drop(&mut self) {
        if !self.done && self.is(&self.tmp) {
            let _ = std::fs::remove_file(&self.tmp);
        }
    }
}
/// What is at a path and can be replaced: a file, itself (what a link points to is not).
fn replaced(p: &Path) -> Option<std::fs::Metadata> {
    std::fs::symlink_metadata(p).ok().filter(std::fs::Metadata::is_file)
}
/// A file that its owner does not want changed (read-only, locked) is not replaced either, although its folder would allow that. What is not there
/// may be made.
pub fn changeable(p: &Path) -> io::Result<()> {
    use std::os::macos::fs::MetadataExt;
    let Some(m) = replaced(p).filter(|_| !sys::may_write(p)) else { return Ok(()) };
    let why = if m.st_flags() & (libc::UF_IMMUTABLE | libc::UF_APPEND) != 0 { "it is locked (operation not permitted); it stays as it is until it is unlocked" } else { "it is read-only (its permissions); it stays as it is until they are changed" };
    Err(io::Error::new(io::ErrorKind::PermissionDenied, why))
}
thread_local! {
    static LEFT: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(vec![]) };
}
/// Something that whoever asked for a file to be written should know, although it was.
pub fn say(s: String) {
    LEFT.with_borrow_mut(|l| if l.len() < 20 && !l.contains(&s) { l.push(s) })
}
/// What files that this thread has replaced had, and the new ones could not be given; and what else is to be said of them.
pub fn not_kept() -> Vec<String> {
    LEFT.take()
}
/// Files that got their names here, and how they were then.
static MADE: Mutex<VecDeque<(std::ffi::OsString, Seen)>> = Mutex::new(VecDeque::new());
const MADE_MOST: usize = 4096;
/// A file that this process made has this name now, and is whole.
pub fn made(p: &Path, f: &File) {
    if let Ok(m) = f.metadata() {
        let mut v = MADE.lock().unwrap_or_else(|e| e.into_inner());
        if v.len() >= MADE_MOST {
            v.pop_front();
        }
        v.push_back((p.file_name().unwrap_or_default().into(), Seen::by(&m)))
    }
}
/// Files that agents have made here: where each lies, in which session, and how it was then. Only what is all of that still is theirs.
static AGENTS: Mutex<Option<HashMap<PathBuf, (u64, Seen)>>> = Mutex::new(None);
const AGENTS_MOST: usize = 100_000;
fn by_agent(p: &Path, f: &File, session: u64) {
    let Ok(m) = f.metadata() else { return };
    let mut v = AGENTS.lock().unwrap_or_else(|e| e.into_inner());
    let v = v.get_or_insert_default();
    // (what is forgotten is somebody's)
    if v.len() >= AGENTS_MOST {
        v.clear()
    }
    v.insert(ground::plain(p), (session, Seen::by(&m)));
}
/// An agent of this session has made this very file, and nobody has changed it since.
pub fn is_agents(p: &Path, session: u64) -> bool {
    let Some(now) = Seen::of(p) else { return false };
    let v = AGENTS.lock().unwrap_or_else(|e| e.into_inner());
    v.as_ref().is_some_and(|v| !v.is_empty() && v.get(&ground::plain(p)) == Some(&(session, now)))
}
/// Takes back a file that this process made and nobody needs: that very file, as long as it has the name that it got and is as it was made. `false`: whatever
/// has the name is another one, or somebody has changed it, and stays.
pub fn unmake(p: &Path) -> bool {
    let (Some(now), Some(name)) = (Seen::of(p), p.file_name()) else { return false };
    // (folders have more than one spelling)
    let mine = MADE.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|m| m.1 == now && m.0 == name);
    mine && now.remove_exactly(p).unwrap_or(false)
}
/// A whole file at once.
pub fn write_output(path: &Path, data: &[u8], taken: Taken) -> Result<PathBuf> {
    whole(Output::create(path, taken)?, data)
}
/// The same of what Pounce keeps for itself (`Output::own`).
pub fn write_own(path: &Path, data: &[u8], taken: Taken) -> Result<PathBuf> {
    whole(Output::own(path, taken)?, data)
}
fn whole(o: Output, data: &[u8]) -> Result<PathBuf> {
    o.write_all_at(data, 0).with_context(|| format!("cannot write {}", o.path.display()))?;
    o.commit_exactly()
}
/// Files that are made together, each in place of what has its name (as `write_atomic`), made to last with one flush of the drive for several of them
/// rather than one each: what makes a file last (`File::sync_all`, F_FULLFSYNC) sends it to the drive and then flushes all that the drive holds. So
/// each is sent (`sys::push`), the drive is flushed once by the last of them on a volume, and then they take their names: each is on the disk before it
/// has its name, as with `write_own`. (99 copies of single timelines of 120 kB: 430 ms one by one, 20 ms so.) The name that each took, or why not.
pub fn write_own_together(files: &[(&Path, &[u8])]) -> Vec<Result<PathBuf>> {
    use std::os::unix::fs::MetadataExt;
    // (no more open at once than a process of an application has to spare)
    const AT_ONCE: usize = 32;
    let mut out = Vec::with_capacity(files.len());
    for some in files.chunks(AT_ONCE) {
        let made: Vec<Result<Output>> = some
            .iter()
            .map(|(p, d)| {
                let o = Output::own(p, Taken::Replace)?;
                o.write_all_at(d, 0).with_context(|| format!("cannot write {}", o.path.display()))?;
                sys::push(&o.f).with_context(|| format!("cannot write {}", o.path.display()))?;
                Ok(o)
            })
            .collect();
        // (once a volume, by the last of its files: what the others sent is flushed with it)
        let volume = |o: &Output| o.f.metadata().map_or(0, |m| m.dev());
        let mut flushed: Vec<(u64, bool)> = vec![];
        for o in made.iter().rev().flatten() {
            if !flushed.iter().any(|f| f.0 == volume(o)) {
                flushed.push((volume(o), o.flushed().is_ok()))
            }
        }
        for o in made {
            out.push(o.and_then(|o| {
                // (where the flush failed, each tries its own)
                if flushed.iter().any(|f| f == &(volume(&o), true)) && !o.settled.swap(true, Relaxed) {
                    fault::step("on disk")
                }
                o.commit_exactly()
            }))
        }
    }
    out
}
/// "name 2.mov"
pub fn numbered(p: &Path, n: usize) -> PathBuf {
    let name = p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    match name.rfind('.').filter(|i| *i > 0) {
        Some(i) => p.with_file_name(format!("{} {n}{}", &name[..i], &name[i..])),
        None => p.with_file_name(format!("{name} {n}")),
    }
}
/// Gives a file the first of "name", "name 2", … that nothing has.
fn free(from: &Path, to: &Path) -> Result<PathBuf> {
    for n in 1..10_000 {
        let p = if n == 1 { to.to_path_buf() } else { numbered(to, n) };
        match sys::rename_new(from, &p) {
            Ok(()) => return Ok(p),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    bail!("no free name")
}
const MARK: &str = ".part-";
/// What has no name but one that says that it is not finished, and is: whoever cleans up here later leaves it alone. It is read-only, and as there are volumes that
/// keep no such thing (exFAT), it is also written down on this Mac, the only one that would remove it.
fn keep(p: &Path) {
    if let Ok(m) = std::fs::symlink_metadata(p).map(|m| m.permissions()) {
        let mut m = m;
        m.set_readonly(true);
        let _ = std::fs::set_permissions(p, m);
    }
    if let Some(n) = p.file_name() {
        let _ = File::options().append(true).create(true).open(support_dir().join(UNNAMED)).and_then(|mut f| io::Write::write_all(&mut f, format!("{}\n", n.to_string_lossy()).as_bytes()));
    }
}
const UNNAMED: &str = "without-a-name";
fn is_kept(e: &std::fs::DirEntry) -> bool {
    e.metadata().is_ok_and(|m| m.permissions().readonly()) || bounded::text(&support_path().join(UNNAMED), bounded::DOCUMENT).is_ok_and(|t| t.lines().any(|l| e.file_name().to_str() == Some(l)))
}
/// This computer and this start of it, so that process numbers mean something.
fn origin() -> &'static str {
    static O: OnceLock<String> = OnceLock::new();
    O.get_or_init(|| {
        let h = |s: &str| s.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3)) as u32;
        format!("{:08x}-{:08x}", sys::this_computer(), h(&sys::boot_id()))
    })
}
/// Who makes something, for a name or a file beside it: this computer, this start of it, this process.
pub fn maker() -> String {
    format!("{}-{}", origin(), std::process::id())
}
/// When something was last done to a file. (Its date may be that of the recording that it is a copy of.)
pub fn touched(m: &std::fs::Metadata) -> Option<std::time::SystemTime> {
    use std::os::unix::fs::MetadataExt;
    let changed = std::time::UNIX_EPOCH + std::time::Duration::from_secs(m.ctime().max(0) as u64);
    Some(m.modified().ok()?.max(changed))
}
/// Whoever is called so (`maker`) was a process of this computer and has ended. `written`: when it last wrote there. What says that it is of an earlier start and
/// was written in this one is of another computer that takes itself for this one: copies of a virtual machine do. (Earlier versions did not say which start it was.)
pub fn ended(maker: &str, written: Option<std::time::SystemTime>) -> bool {
    let v: Vec<&str> = maker.split('-').collect();
    let Some((h, b)) = origin().split_once('-') else { return false };
    let (host, boot, pid) = match v[..] {
        [host, boot, pid] => (host, boot, pid),
        [host, pid] => (host, "", pid),
        _ => return false,
    };
    let Ok(pid) = pid.parse::<i32>() else { return false };
    host == h && if boot == b { !sys::process_alive(pid) } else { written.is_some_and(|w| w < sys::boot_time()) }
}
/// A name that only what is not finished has here, or what was replaced by a process that died in that moment: no file of anybody is called so.
pub(crate) fn is_part(p: &Path) -> bool {
    let tail = p.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_prefix('.')).and_then(|n| n.rsplit_once(MARK));
    tail.is_some_and(|t| t.1.split('-').count() == 4)
}
/// Is this what an ended process of this computer left behind?
fn abandoned(e: &std::fs::DirEntry) -> bool {
    let name = e.file_name();
    let tail = name.to_str().and_then(|n| n.strip_prefix('.')).and_then(|n| n.rsplit_once(MARK));
    tail.and_then(|t| t.1.rsplit_once('-')).is_some_and(|(who, _)| ended(who, e.metadata().ok().and_then(|m| touched(&m))))
}
/// Removes what ended processes left in a folder, once per folder.
fn sweep(dir: &Path) {
    static SEEN: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if !seen.get_or_insert_default().insert(dir.to_path_buf()) {
        return;
    }
    drop(seen);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if abandoned(&e) && !is_kept(&e) {
            match std::fs::remove_file(e.path()) {
                Ok(()) => logi!("files", "removed {}, left behind by a process that ended", e.path().display()),
                Err(x) => logw!("files", "cannot remove {}: {x}", e.path().display()),
            }
        }
    }
}
type Told = Box<dyn Fn(&Path) -> bool + Send>;
static TOLD: Mutex<Vec<Told>> = Mutex::new(vec![]);
/// `f` is told, by whoever writes, of a file for which there was no room, until it answers no.
pub fn on_full(f: impl Fn(&Path) -> bool + Send + 'static) {
    TOLD.lock().unwrap_or_else(|e| e.into_inner()).push(Box::new(f))
}
#[cold]
fn tell_full(p: &Path) {
    TOLD.lock().unwrap_or_else(|e| e.into_inner()).retain(|f| f(p))
}
/// Puts `d` behind what a file of ours holds (a record that grows by whole lines). What could not be written whole is taken off again.
pub fn append_own(path: &Path, d: &[u8]) -> io::Result<()> {
    use io::Write;
    let mut f = std::fs::OpenOptions::new().append(true).open(path)?;
    let was = f.metadata()?.len();
    let mut go = || -> io::Result<()> {
        let room = full_for(path).map_or(usize::MAX, |l| l.load(Acquire) as usize);
        if !fault::any() && room >= d.len() {
            return f.write_all(d);
        }
        // (for tests: in pieces, with a step between them, as far as there is room)
        for c in d[..d.len().min(room)].chunks((d.len() / 3).max(1)) {
            f.write_all(c)?;
            fault::step("behind");
        }
        if let Some(l) = full_for(path) {
            l.fetch_sub(d.len().min(room) as u64, AcqRel);
        }
        if room < d.len() { Err(io::ErrorKind::StorageFull.into()) } else { Ok(()) }
    };
    let r = go();
    if r.is_err() {
        _ = std::fs::OpenOptions::new().write(true).open(path).and_then(|f| f.set_len(was));
    }
    r
}
/// Bytes that can be written where `p` is, or is to be.
pub fn room(p: &Path) -> Option<u64> {
    let left = full_for(p).map(|l| l.load(Acquire));
    [left, sys::free_space(p)].into_iter().flatten().min()
}
type Full = Mutex<Vec<(PathBuf, Arc<AtomicU64>)>>;
fn fulls() -> &'static Full {
    static F: Full = Mutex::new(vec![]);
    &F
}
fn full_for(p: &Path) -> Option<Arc<AtomicU64>> {
    fulls().lock().unwrap_or_else(|e| e.into_inner()).iter().find(|x| p.starts_with(&x.0)).map(|x| x.1.clone())
}
/// For tests: outputs created below this folder from now on fail like on a full disk after so many bytes; None ends it.
#[doc(hidden)]
pub fn simulate_full(dir: &Path, bytes: Option<u64>) {
    let mut v = fulls().lock().unwrap_or_else(|e| e.into_inner());
    v.retain(|x| x.0 != dir);
    if let Some(n) = bytes {
        v.push((dir.into(), Arc::new(AtomicU64::new(n))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Seek, Write};
    fn dir(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pn-output-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn names(d: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }
    /// Files written together are each what was given, in place of what had the name, more of them than are open at once; one that cannot be made
    /// does not keep the others from theirs; nothing without a name is left.
    #[test]
    fn files_written_together_are_each_whole_in_their_place() {
        let d = dir("together");
        let sub = |k: usize| d.join(format!("t{}", k % 3));
        (0..3).for_each(|k| std::fs::create_dir_all(sub(k)).unwrap());
        let data: Vec<(PathBuf, Vec<u8>)> = (0..75).map(|k| (sub(k).join(format!("{k}.pounce")), format!("copy {k} ").repeat(k * 40 + 1).into_bytes())).collect();
        std::fs::write(&data[5].0, b"what was there").unwrap();
        let mut files: Vec<(&Path, &[u8])> = data.iter().map(|(p, b)| (p.as_path(), b.as_slice())).collect();
        let nowhere = d.join("no such folder").join("x.pounce");
        files.insert(40, (&nowhere, b"lost"));
        let r = write_own_together(&files);
        assert_eq!(r.len(), 76);
        assert!(r[40].is_err() && !nowhere.exists());
        for (k, (p, b)) in data.iter().enumerate() {
            let at = if k >= 40 { k + 1 } else { k };
            assert_eq!(r[at].as_ref().unwrap(), p);
            assert_eq!(&std::fs::read(p).unwrap(), b, "{k}");
        }
        for k in 0..3 {
            assert!(names(&sub(k)).iter().all(|n| n.ends_with(".pounce") && !n.starts_with('.')), "{:?}", names(&sub(k)));
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// A name that was taken with an empty file is given back; what somebody has put there meanwhile stays.
    #[test]
    fn only_an_empty_file_of_its_own_is_taken_back() {
        let d = dir("back");
        let f = d.join("x.mov");
        let new = || std::fs::OpenOptions::new().write(true).create_new(true).open(&f).unwrap().metadata().unwrap();
        let mine = new();
        sys::take_back(&mine, &f);
        assert!(!f.exists());
        let mine = new();
        std::fs::write(&f, "theirs").unwrap();
        sys::take_back(&mine, &f);
        assert!(f.exists());
        std::fs::rename(&f, d.join("away")).unwrap();
        let other = new();
        sys::take_back(&mine, &f);
        assert!(f.exists() && other.len() == 0);
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn appears_when_complete() {
        let d = dir("whole");
        let p = d.join("a.wav");
        std::fs::write(&p, b"old").unwrap();
        let mut o = Output::create(&p, Taken::Replace).unwrap();
        o.write_all(b"new stuff").unwrap();
        o.seek(io::SeekFrom::Start(0)).unwrap();
        o.write_all(b"NEW").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"old", "the old file is there until the new one is complete");
        assert_eq!(o.commit().unwrap(), p);
        assert_eq!(std::fs::read(&p).unwrap(), b"NEW stuff");
        // given up: nothing changes and nothing stays
        let mut o = Output::create(&p, Taken::Replace).unwrap();
        o.write_all(b"x").unwrap();
        drop(o);
        assert_eq!((std::fs::read(&p).unwrap().as_slice(), names(&d)), (&b"NEW stuff"[..], vec!["a.wav".to_string()]));
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// An agreement to replace is about the file that was there then, not about its name. Every state in which it can be found at the end.
    #[test]
    fn only_what_was_there_is_replaced() {
        let d = dir("only");
        let p = d.join("a.mov");
        let there = |s: &[u8]| std::fs::write(&p, s).unwrap();
        // (what was there at the start, what happens while it is made, replaced?)
        type Happens<'a> = Box<dyn Fn() + 'a>;
        let cases: Vec<(&str, bool, Happens, bool)> = vec![
            ("nothing happens", true, Box::new(|| {}), true),
            ("nothing is there", false, Box::new(|| {}), true),
            ("it goes away", true, Box::new(|| std::fs::remove_file(&p).unwrap()), true),
            ("one comes", false, Box::new(|| there(b"somebody's")), false),
            ("it is written anew", true, Box::new(|| there(b"somebody's")), false),
            ("the same length, another time", true, Box::new(|| { std::thread::sleep(std::time::Duration::from_millis(20)); there(b"old") }), false),
            ("another file takes its name", true, Box::new(|| { std::fs::write(d.join("n"), b"old").unwrap(); std::fs::rename(d.join("n"), &p).unwrap() }), false),
            ("a link takes its name", true, Box::new(|| { std::fs::remove_file(&p).unwrap(); std::os::unix::fs::symlink("else", &p).unwrap() }), false),
            ("a folder takes its name", true, Box::new(|| { std::fs::remove_file(&p).unwrap(); std::fs::create_dir(&p).unwrap() }), false),
        ];
        for (what, was, happens, replaced) in &cases {
            for fail in [false, true] {
                let _ = std::fs::remove_dir_all(&d);
                std::fs::create_dir_all(&d).unwrap();
                std::fs::write(d.join("else"), b"target").unwrap();
                if *was {
                    there(b"old")
                }
                let seen = Seen::of(&p);
                assert_eq!(seen.is_some(), *was);
                let o = Output::create(&p, if fail { Taken::OnlyOrFail(seen) } else { Taken::Only(seen) }).unwrap();
                o.write_all_at(b"hours of work", 0).unwrap();
                happens();
                let r = if fail { o.commit_exactly() } else { o.commit() };
                let found = std::fs::symlink_metadata(&p).ok().map(|m| m.len());
                match (replaced, fail) {
                    (true, _) => assert_eq!((r.unwrap(), std::fs::read(&p).unwrap()), (p.clone(), b"hours of work".to_vec()), "{what}"),
                    (false, false) => {
                        let q = r.unwrap();
                        assert_eq!((&q, std::fs::read(&q).unwrap()), (&d.join("a 2.mov"), b"hours of work".to_vec()), "{what}");
                        assert_ne!(found, Some(13), "{what}");
                    }
                    (false, true) => {
                        let e = format!("{:#}", r.unwrap_err());
                        assert!(e.contains("is not the file that was there") || e.contains("came to this place"), "{what}: {e}");
                        assert!(!names(&d).iter().any(|n| n.contains(MARK) || n.contains(" 2")), "{what}: {:?}", names(&d));
                    }
                }
                assert_eq!(std::fs::read(d.join("else")).unwrap(), b"target", "{what}: what a link points to stays");
            }
        }
        // a link that was there is replaced as a link, one that was turned to another file is not
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        for (turned, at) in [(false, "a.mov"), (true, "a 2.mov")] {
            let _ = std::fs::remove_file(&p);
            std::fs::write(d.join("else"), b"target").unwrap();
            std::os::unix::fs::symlink("else", &p).unwrap();
            let o = Output::create(&p, Taken::Only(Seen::of(&p))).unwrap();
            o.write_all_at(b"x", 0).unwrap();
            if turned {
                std::fs::remove_file(&p).unwrap();
                std::os::unix::fs::symlink("other", &p).unwrap();
            }
            assert_eq!(o.commit().unwrap(), d.join(at));
            assert_eq!(std::fs::read(d.join("else")).unwrap(), b"target");
        }
        // the folder was renamed meanwhile: it is there, and over nothing
        let (old, new) = (d.join("old"), d.join("new"));
        std::fs::create_dir(&old).unwrap();
        std::fs::write(old.join("b.mov"), b"old").unwrap();
        let o = Output::create(&old.join("b.mov"), Taken::Only(Seen::of(&old.join("b.mov")))).unwrap();
        o.write_all_at(b"hours of work", 0).unwrap();
        std::fs::rename(&old, &new).unwrap();
        let q = o.commit().unwrap();
        assert_eq!((q.file_name().unwrap().to_str(), std::fs::read(&q).unwrap()), (Some("b 2.mov"), b"hours of work".to_vec()));
        assert_eq!(std::fs::read(new.join("b.mov")).unwrap(), b"old");
        std::fs::remove_dir_all(&d).unwrap();
    }
    fn run(c: &str, a: &[&str], f: &Path) -> String {
        let o = std::process::Command::new(c).args(a).arg(f).output().unwrap();
        assert!(o.status.success(), "{c} {a:?} {}: {}", f.display(), String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).into_owned()
    }
    /// Mode, group, flags, dates, attributes, access list.
    fn worn(f: &Path) -> (u32, u32, u32, u32, i64, i64, Vec<String>, Vec<String>) {
        use std::os::macos::fs::MetadataExt as _;
        use std::os::unix::fs::MetadataExt as _;
        let m = std::fs::symlink_metadata(f).unwrap();
        let acl = run("/bin/ls", &["-lde"], f).lines().skip(1).map(String::from).collect();
        // (but for what the system writes)
        let names = run("/usr/bin/xattr", &[], f);
        let x = names.lines().filter(|n| *n != "com.apple.provenance").map(|n| format!("{n}: {}", run("/usr/bin/xattr", &["-px", n], f))).collect();
        (m.mode() & 0o7777, m.uid(), m.gid(), m.st_flags() & 0x8001, m.st_birthtime(), m.st_birthtime_nsec(), acl, x)
    }
    /// What takes the place of a file has what that had, whoever writes it and for whatever reason; a new file has what new files have.
    #[test]
    fn what_takes_a_place_wears_what_was_there() {
        let d = dir("worn");
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o755)).unwrap();
        // (a folder that gives every file in it an access list, as a shared one does)
        for given in [false, true] {
            if given {
                run("/bin/chmod", &["+a", "everyone allow readattr,file_inherit"], &d);
            }
            let old = d.join(format!("old {given}"));
            let groups = String::from_utf8(std::process::Command::new("/usr/bin/id").arg("-G").output().unwrap().stdout).unwrap();
            let groups: Vec<&str> = groups.split_whitespace().collect();
            for (k, mode) in [0o600, 0o664, 0o640, 0o755, 0o4711].into_iter().enumerate() {
                let _ = std::fs::remove_file(&old);
                std::fs::write(&old, "old").unwrap();
                run("/bin/chmod", &["-N"], &old);
                // born a year ago
                run("/usr/bin/touch", &["-t", "202501020304.05"], &old);
                run("/usr/bin/touch", &[], &old);
                run("/usr/bin/chgrp", &[groups[k % groups.len().min(3)]], &old);
                for (n, v) in [("com.apple.metadata:_kMDItemUserTags", "red"), ("com.apple.metadata:kMDItemFinderComment", "mine"), ("com.apple.FinderInfo", "0123456789abcdef0123456789abcdef"), ("empty", ""), ("com.apple.quarantine", "0081;00000000;Safari;")] {
                    if n.ends_with("Info") {
                        run("/usr/bin/xattr", &["-wx", n, "0000000000000000001000000000000000000000000000000000000000000000"], &old);
                    } else {
                        run("/usr/bin/xattr", &["-w", n, v], &old);
                    }
                }
                run("/usr/bin/chflags", &["hidden"], &old);
                if k % 2 == 0 {
                    run("/bin/chmod", &["+a", "everyone deny readextattr"], &old);
                    run("/bin/chmod", &["+a", "group:staff allow read"], &old);
                }
                std::fs::set_permissions(&old, std::fs::Permissions::from_mode(mode)).unwrap();
                if k % 2 == 0 {
                    // (what may not be read by whoever looks cannot be compared)
                    run("/bin/chmod", &["-a#", "0"], &old);
                }
                let before = worn(&old);
                assert!(before.4 == 1_735_787_045 || before.4 > 1_735_000_000, "{before:?}");
                for (n, taken) in [Taken::Replace, Taken::Only(Seen::of(&old)), Taken::OnlyOrFail(None)].into_iter().enumerate() {
                    let taken = if n == 2 { Taken::OnlyOrFail(Seen::of(&old)) } else { taken };
                    let text = format!("new {n}");
                    let o = Output::create(&old, if n == 1 { Taken::Only(Seen::of(&old)) } else { taken }).unwrap();
                    let part = std::fs::metadata(o.temporary()).unwrap().permissions().mode() & 0o777;
                    assert!(part & !(mode | 0o600) == 0, "{mode:o} {part:o}: nobody reads it while it is made");
                    o.write_all_at(text.as_bytes(), 0).unwrap();
                    assert_eq!(if n == 0 { o.commit_exactly() } else { o.commit() }.unwrap(), old);
                    assert_eq!(worn(&old), before, "{mode:o} {n}");
                    assert!(not_kept().is_empty());
                    assert!(std::fs::metadata(&old).unwrap().modified().unwrap().elapsed().unwrap().as_secs() < 60, "its time is its own");
                }
            }
            // what is new has nothing of it, and with a name that is taken, beside it, neither
            let new = write_output(&old, b"x", Taken::Number).unwrap();
            assert!(new != old && worn(&new).7.is_empty() && worn(&new).0 == 0o644, "{:?}", worn(&new));
            let _ = std::fs::remove_file(new);
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// Read-only, locked, denied by its access list: it stays, and what was made is kept beside it or is an error, as it was asked for.
    #[test]
    fn what_may_not_be_changed_is_not_replaced() {
        let d = dir("shut");
        let f = d.join("a.mov");
        type Shut<'a> = (&'a str, &'a [&'a str], &'a [&'a str], &'a str);
        let ways: [Shut; 3] = [("/bin/chmod", &["444"], &["644"], "read-only"), ("/usr/bin/chflags", &["uchg"], &["nouchg"], "locked"), ("/bin/chmod", &["+a", "everyone deny write"], &["-N"], "read-only")];
        for (c, shut, open, why) in ways {
            std::fs::write(&f, "old").unwrap();
            run(c, shut, &f);
            let e = format!("{:#}", changeable(&f).unwrap_err());
            assert!(e.contains(why), "{e}");
            let seen = Seen::of(&f);
            for taken in [Taken::Replace, Taken::OnlyOrFail(seen)] {
                let o = Output::create(&f, taken).unwrap();
                o.write_all_at(b"new", 0).unwrap();
                let e = format!("{:#}", o.commit_exactly().unwrap_err());
                assert!(e.contains(why), "{e}");
            }
            for taken in [Taken::Replace, Taken::Only(seen)] {
                let o = Output::create(&f, taken).unwrap();
                o.write_all_at(b"hours of work", 0).unwrap();
                let beside = o.commit().unwrap();
                assert!(beside != f && std::fs::read(&beside).unwrap() == b"hours of work");
                std::fs::remove_file(beside).unwrap();
            }
            assert!(std::fs::read(&f).unwrap() == b"old" && names(&d) == ["a.mov"], "{:?}", names(&d));
            run(c, open, &f);
            assert!(changeable(&f).is_ok());
            write_output(&f, b"new", Taken::Replace).unwrap();
            assert_eq!(std::fs::read(&f).unwrap(), b"new");
        }
        // what is not there, what is a folder, what is a link: as before
        assert!(changeable(&d.join("none")).is_ok() && changeable(&d).is_ok());
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o444)).unwrap();
        let link = d.join("link");
        std::os::unix::fs::symlink(&f, &link).unwrap();
        write_output(&link, b"of its own", Taken::Replace).unwrap();
        assert!(std::fs::read(&f).unwrap() == b"new" && std::fs::symlink_metadata(&link).unwrap().is_file());
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn never_over_what_was_not_agreed() {
        let d = dir("excl");
        let p = d.join("a.mov");
        let (a, b) = (Output::create(&p, Taken::Number).unwrap(), Output::create(&p, Taken::Number).unwrap());
        a.write_all_at(b"first", 0).unwrap();
        b.write_all_at(b"second", 0).unwrap();
        assert_eq!(a.commit().unwrap(), p);
        assert_eq!(b.commit().unwrap(), d.join("a 2.mov"), "finished work is kept beside");
        assert_eq!(std::fs::read(&p).unwrap(), b"first");
        let e = write_output(&p, b"third", Taken::Fail).unwrap_err();
        assert!(e.chain().any(|c| c.downcast_ref::<io::Error>().is_some_and(|e| e.kind() == io::ErrorKind::AlreadyExists)), "{e:#}");
        assert_eq!(names(&d), ["a 2.mov", "a.mov"]);
        assert_eq!(write_output(&d.join("long".repeat(60)), b"x", Taken::Fail).unwrap().file_name().unwrap().len(), 240);
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// A-43: what is complete is never thrown away.
    #[test]
    fn finished_work_is_kept() {
        let d = dir("kept");
        let made = |p: &Path, taken| {
            let o = Output::create(p, taken).unwrap();
            o.write_all_at(b"hours of work", 0).unwrap();
            o
        };
        let whole = |p: &Path| std::fs::read(p).unwrap() == b"hours of work";
        // a folder has the name
        let p = d.join("a.mov");
        std::fs::create_dir(&p).unwrap();
        for taken in [Taken::Replace, Taken::Number] {
            let q = made(&p, taken).commit().unwrap();
            assert!(q != p && whole(&q), "{q:?}");
        }
        assert!(made(&p, Taken::Fail).commit().is_err());
        assert_eq!(names(&d), ["a 2.mov", "a 3.mov", "a.mov"]);
        // data that the caller has is not scattered about
        assert!(write_output(&p, b"x", Taken::Replace).is_err());
        assert_eq!(names(&d).len(), 3);
        // the folder was renamed meanwhile: it is there
        let (old, new) = (d.join("old"), d.join("new"));
        std::fs::create_dir(&old).unwrap();
        let o = made(&old.join("b.mov"), Taken::Number);
        std::fs::rename(&old, &new).unwrap();
        let q = o.commit().unwrap();
        assert!(q.ends_with("new/b.mov") && whole(&q), "{q:?}");
        // the folder is a link that was turned to another folder meanwhile: it is where it was made, and nothing there is touched
        let (one, two, link) = (d.join("one"), d.join("two"), d.join("link"));
        for (taken, agreed) in [(Taken::Number, false), (Taken::Replace, false), (Taken::Number, true)] {
            for f in [&one, &two] {
                let _ = std::fs::remove_dir_all(f);
                std::fs::create_dir(f).unwrap();
            }
            std::fs::write(two.join("l.mov"), b"somebody's").unwrap();
            let _ = std::fs::remove_file(&link);
            std::os::unix::fs::symlink("one", &link).unwrap();
            let to = link.join("l.mov");
            if agreed {
                std::fs::write(&to, b"old").unwrap();
            }
            let o = made(&to, if agreed { Taken::Only(Seen::of(&to)) } else { taken });
            std::fs::remove_file(&link).unwrap();
            std::os::unix::fs::symlink("two", &link).unwrap();
            let q = o.commit().unwrap();
            assert!(whole(&q) && q.canonicalize().unwrap().starts_with(one.canonicalize().unwrap()), "{taken:?} {agreed}: {q:?}");
            assert_eq!((names(&two), std::fs::read(two.join("l.mov")).unwrap().as_slice()), (vec!["l.mov".to_string()], &b"somebody's"[..]));
            assert_eq!(std::fs::read(one.join("l.mov")).unwrap().as_slice(), if agreed { &b"old"[..] } else { &b"hours of work"[..] });
        }
        // the folder is gone, and the unfinished file with it: an error that says so, never another place
        for taken in [Taken::Number, Taken::Replace] {
            let gone = d.join("gone");
            std::fs::create_dir(&gone).unwrap();
            let o = made(&gone.join("g.mov"), taken);
            std::fs::remove_dir_all(&gone).unwrap();
            let before = names(&d);
            let e = format!("{:#}", o.commit().unwrap_err());
            assert!(e.contains("g.mov") && e.contains("was removed"), "{e}");
            assert_eq!(names(&d), before);
        }
        // nothing can be renamed in the folder: the message says where it is
        use std::os::unix::fs::PermissionsExt;
        let shut = d.join("shut");
        std::fs::create_dir(&shut).unwrap();
        let o = made(&shut.join("c.mov"), Taken::Replace);
        std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o555)).unwrap();
        let e = format!("{:#}", o.commit().unwrap_err());
        std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o755)).unwrap();
        let left = names(&shut);
        assert!(left.len() == 1 && e.contains(&left[0]) && whole(&shut.join(&left[0])), "{e} {left:?}");
        assert!(std::fs::metadata(shut.join(&left[0])).unwrap().permissions().readonly(), "cleaning up would remove it");
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// In the place of the very file that was looked at, or of nothing: another one stays, and what was made goes.
    #[test]
    fn over_what_was_read() {
        let d = dir("over");
        let f = d.join("film");
        for swap in [true, false] {
            std::fs::write(&f, "read").unwrap();
            let was = Seen::of(&f).unwrap();
            let arm = || if !swap { crate::fault::arm(&format!("no swap {}", f.display()), 1) };
            let o = Output::create_at(&f, Taken::Replace, &d.join("tmp-1")).unwrap();
            o.write_all_at(b"new", 0).unwrap();
            arm();
            assert!(o.commit_over(was).unwrap() && std::fs::read_to_string(&f).unwrap() == "new", "{swap}");
            // somebody wrote meanwhile
            let was = Seen::of(&f).unwrap();
            std::fs::write(d.join("theirs"), "theirs").unwrap();
            std::fs::rename(d.join("theirs"), &f).unwrap();
            let o = Output::create_at(&f, Taken::Replace, &d.join("tmp-2")).unwrap();
            o.write_all_at(b"mine", 0).unwrap();
            arm();
            assert!(!o.commit_over(was).unwrap() && std::fs::read_to_string(&f).unwrap() == "theirs", "{swap}");
            // what was made was taken away
            let was = Seen::of(&f).unwrap();
            let o = Output::create_at(&f, Taken::Replace, &d.join("tmp-3")).unwrap();
            o.write_all_at(b"late", 0).unwrap();
            std::fs::remove_file(d.join("tmp-3")).unwrap();
            arm();
            assert!(!o.commit_over(was).unwrap() && std::fs::read_to_string(&f).unwrap() == "theirs", "{swap}");
            assert_eq!(names(&d), ["film"], "{swap}");
            crate::fault::arm(&format!("no swap {}", f.display()), 0);
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn leftovers_of_the_dead_only() {
        let d = dir("sweep");
        let (h, b) = origin().split_once('-').unwrap();
        // a process that ended (this one's child), one that lives, another boot, another computer, a file of the user
        let mut c = std::process::Command::new("/usr/bin/true").spawn().unwrap();
        let dead = c.id();
        c.wait().unwrap();
        let me = std::process::id();
        let kept = d.join(format!(".k.mov.part-{h}-{b}-{dead}-1"));
        std::fs::write(&kept, b"").unwrap();
        let mut m = std::fs::metadata(&kept).unwrap().permissions();
        m.set_readonly(true);
        std::fs::set_permissions(&kept, m).unwrap();
        for n in [format!(".a.mov.part-{h}-{b}-{dead}-1"), format!(".b.mov.part-{h}-{b}-{me}-1"), format!(".c.mov.part-{h}-00000000-{me}-1"), format!(".d.mov.part-00000000-{b}-{dead}-1"), "x.part-1".into(), ".e.part-1".into(), format!(".d.copy.part-{h}-00000000-{dead}-2")] {
            std::fs::write(d.join(&n), b"").unwrap();
            // (a copy has the date of its recording)
            File::options().write(true).open(d.join(n)).unwrap().set_modified(std::time::UNIX_EPOCH).unwrap();
        }
        let _o = Output::create(&d.join("z.mov"), Taken::Fail).unwrap();
        let v = names(&d);
        assert!(!v.iter().any(|n| n.starts_with(".a.mov")), "{v:?}");
        // another start: what was written since this one began is of a copy of this computer, what was written before it is not
        let before = sys::boot_time() - std::time::Duration::from_secs(60);
        let now = std::time::SystemTime::now();
        for (who, at, gone) in [(format!("{h}-00000000-{me}"), before, true), (format!("{h}-00000000-{dead}"), now, false), (format!("{h}-{dead}"), before, true), (format!("{h}-{dead}"), now, false), (format!("{h}-{b}-{dead}"), now, true), (format!("00000000-{b}-{dead}"), before, false), (maker(), before, false), (dead.to_string(), before, false)] {
            assert_eq!(ended(&who, Some(at)), gone, "{who}");
        }
        assert!(kept.exists(), "what could not be renamed was made read-only to be kept");
        std::fs::remove_file(&kept).unwrap();
        assert_eq!(v.iter().filter(|n| n.starts_with(".b.mov") || n.starts_with(".d.mov") || n.contains("part-1") || n.starts_with(".z.mov") || n.starts_with(".d.copy") || n.starts_with(".c.mov")).count(), 7, "{v:?}");
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn a_full_disk_is_an_io_error() {
        let d = dir("full");
        simulate_full(&d, Some(10));
        let e = write_output(&d.join("a"), &[0; 11], Taken::Fail).unwrap_err();
        assert!(e.chain().any(|c| c.downcast_ref::<io::Error>().is_some_and(|e| e.kind() == io::ErrorKind::StorageFull)), "{e:#}");
        assert!(names(&d).is_empty());
        simulate_full(&d, None);
        write_output(&d.join("a"), &[0; 11], Taken::Fail).unwrap();
        std::fs::remove_dir_all(&d).unwrap();
    }
}
