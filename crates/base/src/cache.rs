//! The folder for what can be made again. Where a person chooses a place, Pounce has a folder of its own inside of it, and what is removed from the
//! cache is only what Pounce made, inside of a folder that says whose it is:
//! - a folder of Pounce's has a marker that was written when it was made, or when it was found empty. The marker names the folder itself (its number
//!   and the time it was made, and where it is), so a copy of the marker, or of the folder, is none;
//! - inside of it only files are removed whose whole name is one that Pounce gives there. A folder called "audio" proves nothing, and what lies
//!   beside stays;
//! - links are never followed, and nothing on another volume is touched.
use crate::sys::Folder;
use crate::*;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};

/// The folder in a place that a person chose.
pub const FOLDER: &str = "Pounce Cache";
pub const MARKER: &str = ".pounce-cache";
const APP: &str = "app.pounce.editor";
/// Folders of the cache, and whether clearing empties them. The others are work of hours, or projects need their files as they are.
const PARTS: &[(&str, bool)] = &[("", true), ("audio", true), ("spool", true), ("masks", false), ("stabilize", false), ("proxies", false),
    ("previews", true), ("optimised", false), ("transcripts", false), ("story", false),
    // kept pictures lie in folders of their own in it and are cleared by name in their own place (engine/cache/store.rs)
    ("pictures", false),
    // pictures of nodes of compositions that are kept (render/comp/disk.rs)
    ("nodes", true),
    // older steps of what is open now (model/past.rs): they go with it, and what a process that died has left is swept by the next one
    ("undo", false)];

/// Is this the whole name of a file that Pounce makes in this folder of the cache ("" = the cache itself)?
pub fn made(part: &str, name: &str) -> bool {
    // a number of 16 digits stands in front of everything that has one
    let hex = |s: &str| s.len() == 16 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    let number = |s: &str| !s.is_empty() && s.len() < 20 && s.bytes().all(|b| b.is_ascii_digit());
    // (the names without such a number can be shorter)
    let (head, rest) = name.split_at_checked(16).unwrap_or((name, ""));
    let keyed = |end: &str| hex(head) && rest.strip_prefix('-').and_then(|r| r.strip_suffix(end)).and_then(|r| r.split_once('-')).is_some_and(|(n, k)| number(n) && hex(k));
    match part {
        "" => name == "projects.json" || name.strip_prefix("terrain-").and_then(|r| r.strip_suffix(".bin")).is_some_and(hex),
        "audio" => {
            let end = rest.strip_prefix('.').unwrap_or("");
            // what is being written: "part<process>-<number>"
            let part = |r: &str| r.strip_prefix("part").and_then(|r| r.split_once('-')).is_some_and(|(a, b)| number(a) && number(b));
            hex(head) && (matches!(end, "f32" | "peaks" | "bad") || part(end))
        }
        "spool" => {
            let stream = |r: &str| r.strip_prefix('-').and_then(|r| r.split_once('.')).is_some_and(|(n, e)| number(n) && matches!(e, "mp3" | "ac3"));
            let temporary = |r: &str| r.strip_prefix('.').and_then(|r| r.strip_suffix(".tmp")).is_some_and(number);
            hex(head) && (rest == ".samples" || temporary(rest) || stream(rest))
        }
        "masks" => keyed(".pnmask"),
        // a measurement, and a camera that was solved from it
        "stabilize" => keyed(".pnstab") || name.strip_suffix(".pnstab").and_then(|n| n.rsplit_once('.')).is_some_and(|(m, k)| hex(k) && made(part, &format!("{m}.pnstab")) && m.len() < 40),
        "nodes" => hex(head) && rest == ".pnnode",
        "previews" => name.strip_prefix("preview-").and_then(|r| r.strip_suffix(".mp4")).is_some_and(hex),
        // of a recording, in a language, by a recogniser; sound that a recogniser was given
        "transcripts" => {
            let words = |r: &str| r.strip_prefix('-').and_then(|r| r.strip_suffix(".json")).and_then(|r| r.rsplit_once('-')).is_some_and(|(l, k)| {
                hex(k) && l.split_once('-').is_some_and(|(n, l)| number(n) && !l.is_empty() && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
            });
            let heard = |r: &str| r.split_once('-').is_some_and(|(p, n)| number(p) && number(n));
            hex(head) && words(rest) || name.strip_prefix("listen-").and_then(|r| r.strip_suffix(".wav")).is_some_and(heard)
        }
        "story" => hex(head) && rest.strip_prefix('-').and_then(|r| r.strip_suffix(".json")).is_some_and(|k| k.len() == 8 && hex(&format!("{k}{k}"))),
        // "<process>-<when it began>-<opening>-<block>.steps"
        "undo" => name.strip_suffix(".steps").is_some_and(|n| n.split('-').count() == 4 && n.split('-').all(number)),
        "proxies" | "optimised" => hex(head) && rest.strip_prefix('-').and_then(|r| r.strip_suffix(".mov")).is_some_and(number),
        _ => false,
    }
}
// ------------------------------------------------------------------ whose it is
/// Why a folder is not Pounce's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotOwn {
    /// It is not there, or cannot be read.
    Missing(String),
    /// A link leads somewhere that is not known to be Pounce's.
    Link,
    /// A volume is mounted there.
    Mount,
    NoMarker,
    /// The marker is not one of Pounce's.
    Other,
    /// The marker belongs to another folder: it was copied, or the folder was.
    Copied,
}
impl std::fmt::Display for NotOwn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NotOwn::Missing(e) => write!(f, "it cannot be read: {e}"),
            NotOwn::Link => write!(f, "it is a link"),
            NotOwn::Mount => write!(f, "a volume is mounted there"),
            NotOwn::NoMarker => write!(f, "it has no marker of Pounce ({MARKER})"),
            NotOwn::Other => write!(f, "its marker ({MARKER}) is not one of Pounce"),
            NotOwn::Copied => write!(f, "its marker ({MARKER}) belongs to another folder: it was copied, or the folder was"),
        }
    }
}
impl std::error::Error for NotOwn {}
/// What a folder is whatever it is called, and where it is. One of both stays the same on file systems that number their folders anew.
fn says(d: &Path, f: &Folder) -> [String; 2] {
    let at = std::fs::canonicalize(d).unwrap_or_else(|_| d.into());
    [format!("folder: {}", f.identity()), format!("place: {:016x}", hash64(std::os::unix::ffi::OsStrExt::as_bytes(at.as_os_str()), 0xcace))]
}
/// Opens the folder itself: no link, and not where a volume is mounted.
fn open(d: &Path) -> std::result::Result<Folder, NotOwn> {
    let missing = |e: std::io::Error| NotOwn::Missing(e.to_string());
    if std::fs::symlink_metadata(d).map_err(missing)?.is_symlink() {
        return Err(NotOwn::Link);
    }
    let f = Folder::open(d).map_err(missing)?;
    // (what is above it, wherever links on the way lead)
    let above = f.above().map_err(missing)?;
    if above.device() != f.device() || above.identity() == f.identity() {
        return Err(NotOwn::Mount);
    }
    Ok(f)
}
/// Ok: this very folder is Pounce's, and is held open.
fn own(d: &Path) -> std::result::Result<Folder, NotOwn> {
    let f = open(d)?;
    // (an empty one is being written, or was when the power went)
    let Some(text) = f.read(MARKER, 4096).filter(|t| !t.is_empty()) else { return Err(NotOwn::NoMarker) };
    let text = String::from_utf8_lossy(&text);
    let lines: Vec<&str> = text.lines().collect();
    if lines.first() != Some(&format!("app: {APP}").as_str()) {
        return Err(NotOwn::Other);
    }
    if !says(d, &f).iter().any(|x| lines.contains(&x.as_str())) {
        return Err(NotOwn::Copied);
    }
    Ok(f)
}
/// Why this folder is not Pounce's, if it is not.
pub fn whose(d: &Path) -> std::result::Result<(), NotOwn> {
    own(d).map(drop)
}
fn mark(d: &Path) -> Result<()> {
    let f = open(d)?;
    let [a, b] = says(d, &f);
    let text = format!(
        "app: {APP}\n{a}\n{b}\n\nThe cache of Pounce. Clearing it removes what Pounce made in this folder and can make again, and nothing else.\n"
    );
    if f.look(MARKER).is_ok_and(|x| x.file && x.bytes == 0) {
        let _ = f.remove(MARKER);
    }
    match f.write_new(MARKER, text.as_bytes()) {
        // another process did it, with the same words
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && soon(d) => Ok(()),
        r => r.with_context(|| d.join(MARKER).display().to_string()),
    }
}
/// It is Pounce's, or is within a moment.
fn soon(d: &Path) -> bool {
    (0..50).any(|_| {
        whose(d).is_ok() || {
            std::thread::sleep(std::time::Duration::from_millis(4));
            false
        }
    })
}
/// Makes a folder Pounce's: one that is already, one that is made now, or an empty one. True: it is new. Never one with something in it.
fn claim(d: &Path) -> Result<bool> {
    let empty = || -> Result<bool> { Ok(open(d)?.names()?.iter().all(|n| n == MARKER)) };
    match std::fs::create_dir(d) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => match whose(d) {
            Ok(()) => return Ok(false),
            // another process makes it at this moment, or it is an empty folder
            Err(NotOwn::NoMarker) if empty()? => {
                if soon(d) {
                    return Ok(false);
                }
                ensure!(empty()?, "it is not a folder of Pounce's, and not empty");
            }
            Err(NotOwn::NoMarker) => bail!("it is not a folder of Pounce's, and not empty"),
            Err(e) => return Err(e.into()),
        },
        Err(e) => return Err(e.into()),
    }
    mark(d)?;
    Ok(true)
}
// ------------------------------------------------------------------ where it is
#[derive(Clone, Default, PartialEq, Debug)]
struct Place {
    /// What the person chose.
    chosen: PathBuf,
    /// Pounce's folder there.
    own: Option<PathBuf>,
    /// The folder was made just now in a place that had something in it.
    beside: bool,
    /// Why the choice cannot be used.
    problem: String,
    note: Option<Note>,
}
static PLACE: RwLock<Option<Place>> = RwLock::new(None);
fn place() -> Option<Place> {
    PLACE.read().unwrap_or_else(|e| e.into_inner()).clone()
}
/// The user's choice of another place for the cache; None = the default one. Caches already open stay where they are.
pub fn set_cache_dir(d: Option<PathBuf>) {
    let now = place();
    // as it is
    if now.as_ref().map(|p| &p.chosen) == d.as_ref() && now.as_ref().is_none_or(|p| p.own.as_ref().is_some_and(|o| o.join(MARKER).exists())) {
        return;
    }
    let p = d.map(|d| settled(&d));
    if let Some(p) = p.as_ref().filter(|p| p.own.is_none()) {
        logw!("cache", "the cache cannot be in {}: {}", p.chosen.display(), p.problem)
    }
    *PLACE.write().unwrap_or_else(|e| e.into_inner()) = p
}
fn settle(chosen: &Path) -> Place {
    let mut p = Place { chosen: chosen.into(), ..Default::default() };
    // one of Pounce's own folders was chosen itself
    if whose(chosen).is_ok() {
        p.own = Some(chosen.into());
        return p;
    }
    if let Err(e) = std::fs::create_dir_all(chosen) {
        p.problem = e.to_string();
        return p;
    }
    p.beside = std::fs::read_dir(chosen).is_ok_and(|mut d| d.any(|e| e.is_ok_and(|e| !e.file_name().to_string_lossy().starts_with('.'))));
    for n in 1..100 {
        let d = chosen.join(if n == 1 { FOLDER.to_string() } else { format!("{FOLDER} {n}") });
        match claim(&d) {
            Ok(new) => {
                p.beside &= new;
                p.own = Some(d);
                return p;
            }
            // somebody else's, or a copy: the next name
            Err(e) if n < 99 && std::fs::symlink_metadata(&d).is_ok() => logd!("cache", "{}: {e:#}", d.display()),
            Err(e) => {
                p.problem = format!("{e:#}");
                return p;
            }
        }
    }
    p
}
/// ~/Library/Caches/Pounce, or `cache` in the folder of a sandbox: Pounce's own. One of an earlier version gets its marker.
fn default_dir() -> PathBuf {
    let d = match crate::set_home() {
        Some(h) => h.join("cache"),
        None => home_dir().join("Library/Caches/Pounce"),
    };
    let _ = std::fs::create_dir_all(&d);
    mine(d)
}
/// The default folder as it is used.
fn mine(d: PathBuf) -> PathBuf {
    // a link leads to a place that somebody chose
    if std::fs::symlink_metadata(&d).is_ok_and(|m| m.is_symlink()) {
        let own = d.join(FOLDER);
        return if own.join(MARKER).exists() { own } else { settle(&d).own.unwrap_or(d) };
    }
    // looked at once in a process, and whenever the marker is gone
    static KNOWN: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if known.contains(&d) && std::fs::symlink_metadata(d.join(MARKER)).is_ok() {
        return d;
    }
    let r = match whose(&d) {
        Ok(()) => Ok(()),
        Err(NotOwn::NoMarker) => mark(&d),
        // this place is Pounce's: it came from another Mac, or out of a backup
        Err(NotOwn::Copied) => open(&d).map_err(Into::into).and_then(|f| Ok(f.remove(MARKER)?)).and_then(|_| mark(&d)),
        Err(e) => Err(e.into()),
    };
    if let Err(e) = r {
        logd!("cache", "{}: {e:#}", d.display())
    }
    if !known.contains(&d) {
        known.push(d.clone())
    }
    d
}
/// The folder for what can be made again: Pounce's own in the chosen place, else ~/Library/Caches/Pounce or $POUNCE_HOME/cache (created).
pub fn cache_dir() -> PathBuf {
    let Some(p) = place() else { return default_dir() };
    if let Some(d) = p.own.filter(|d| std::fs::symlink_metadata(d.join(MARKER)).is_ok()) {
        return d;
    }
    // it was removed, or its volume: again, and without it the default place has to do
    static AGAIN: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    let mut again = AGAIN.lock().unwrap_or_else(|e| e.into_inner());
    if again.is_none_or(|t| t.elapsed().as_secs() > 5) && p.chosen.is_dir() {
        *again = Some(std::time::Instant::now());
        drop(again);
        let p = settled(&p.chosen);
        if let Some(d) = p.own.clone() {
            *PLACE.write().unwrap_or_else(|e| e.into_inner()) = Some(p);
            return d;
        }
    }
    default_dir()
}
/// What a person should know of the place they chose.
#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    /// Earlier versions used the place itself: their files may lie there, and are not touched any more.
    Beside { chosen: PathBuf, own: PathBuf },
    Unusable { chosen: PathBuf, why: String },
}
pub fn note() -> Option<Note> {
    place()?.note
}
fn settled(chosen: &Path) -> Place {
    let p = settle(chosen);
    Place { note: note_of(&p), ..p }
}
fn note_of(p: &Place) -> Option<Note> {
    // (only a reason to mention it: a folder with such a name may be anybody's)
    let older = || PARTS.iter().filter(|x| !x.0.is_empty()).any(|x| p.chosen.join(x.0).is_dir());
    match &p.own {
        None => Some(Note::Unusable { chosen: p.chosen.clone(), why: p.problem.clone() }),
        Some(o) if p.beside && older() => Some(Note::Beside { chosen: p.chosen.clone(), own: o.clone() }),
        _ => None,
    }
}
/// A file of the cache that is read: where it is, or, when an earlier version made it in the chosen place itself, there. Written only to `cache_dir`.
pub fn cached(part: &str, name: &str) -> PathBuf {
    let own = cache_dir();
    let here = own.join(part).join(name);
    // (the folder in the place, with nothing else in front)
    let base = own.parent().filter(|_| own.file_name().is_some_and(|n| n.to_string_lossy().starts_with(FOLDER)));
    let old = base.map(|b| b.join(part).join(name)).filter(|_| made(part, name) && !here.exists());
    old.filter(|o| std::fs::symlink_metadata(o).is_ok_and(|m| m.is_file())).unwrap_or(here)
}
// ------------------------------------------------------------------ what is removed
/// What lies in the cache.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Size {
    /// Goes when it is cleared: files, bytes.
    pub files: usize,
    pub bytes: u64,
    /// Bytes that are kept: proxies, masks, measurements.
    pub kept: u64,
}
pub fn size() -> Size {
    open(&cache_dir()).map(|f| size_in(&f)).unwrap_or_default()
}
/// What clearing would find; Err: why it does nothing.
pub fn look() -> std::result::Result<Size, NotOwn> {
    own(&cache_dir()).map(|f| size_in(&f))
}
fn size_in(own: &Folder) -> Size {
    let mut s = Size::default();
    for (part, goes) in PARTS {
        each(own, part, |_, _, x| {
            match goes {
                true => (s.files, s.bytes) = (s.files + 1, s.bytes + x.bytes),
                false => s.kept += x.bytes,
            }
            true
        });
    }
    s
}
/// What clearing did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cleared {
    pub files: usize,
    pub bytes: u64,
    /// What could not be removed: (name, why).
    pub failed: Vec<(String, String)>,
    /// Entries of the folder that are not Pounce's: they stay.
    pub left: usize,
}
/// Removes what Pounce made in its own folder and can make again. Err: nothing was removed, and why. `go` is told how many are gone; false stops.
pub fn clear(go: &dyn Fn(usize) -> bool) -> std::result::Result<Cleared, NotOwn> {
    clear_in(&cache_dir(), go)
}
fn clear_in(d: &Path, go: &dyn Fn(usize) -> bool) -> std::result::Result<Cleared, NotOwn> {
    let own = own(d)?;
    let mut out = Cleared::default();
    for (part, _) in PARTS.iter().filter(|p| p.1) {
        each(&own, part, |dir, name, x| {
            if !go(out.files) {
                return false;
            }
            // another process writes it at this moment
            if unfinished(name) && !old(x) {
                return true;
            }
            match dir.remove(name) {
                Ok(()) => (out.files, out.bytes) = (out.files + 1, out.bytes + x.bytes),
                Err(e) => out.failed.push((name.into(), e.to_string())),
            }
            true
        });
    }
    let known = |n: &str| n.starts_with('.') || PARTS.iter().any(|p| !p.0.is_empty() && p.0 == n) || made("", n);
    for (part, _) in PARTS.iter().filter(|p| p.1) {
        let dir = if part.is_empty() { own.again() } else { own.inside(part) };
        let names = dir.and_then(|d| d.names()).unwrap_or_default();
        out.left += names.iter().filter(|n| if part.is_empty() { !known(n) } else { !n.starts_with('.') && !made(part, n) }).count();
    }
    Ok(out)
}
fn unfinished(name: &str) -> bool {
    name.contains(".part") || name.ends_with(".tmp")
}
/// Nobody has touched it for a day.
fn old(x: &sys::Look) -> bool {
    x.used.elapsed().is_ok_and(|t| t.as_secs() > 86_400)
}
/// A part of the cache: a folder in it, of the same volume, that is no link.
fn part_of(own: &Folder, part: &str) -> std::io::Result<Folder> {
    if part.is_empty() {
        return own.again();
    }
    let d = own.inside(part)?;
    if d.device() == own.device() { Ok(d) } else { Err(std::io::ErrorKind::CrossesDevices.into()) }
}
/// Every file that Pounce made in a part of the cache: plain files whose whole name is one of Pounce's. The folders are held open, so that they stay
/// the same ones whatever happens to their names meanwhile.
fn each(own: &Folder, part: &str, mut f: impl FnMut(&Folder, &str, &sys::Look) -> bool) {
    let Ok(dir) = part_of(own, part) else { return };
    for name in dir.names().unwrap_or_default().iter().filter(|n| made(part, n)) {
        let Ok(x) = dir.look(name) else { continue };
        if x.file && x.device == dir.device() && !f(&dir, name, &x) {
            return;
        }
    }
}
/// Removes the least recently used files in a part of the cache beyond `budget` bytes, and what a process that ended left unfinished. Only in a folder
/// that is Pounce's own, and only what Pounce made. `with`: what goes along with a file that counts; nothing for one that does not.
pub fn trim(part: &str, budget: u64, with: &dyn Fn(&str) -> Vec<String>) {
    if let Ok(f) = own(&cache_dir()) {
        trim_in(&f, part, budget, with)
    }
}
/// Removes the files of a part that nobody needs any more. Only in a folder that is Pounce's own, only what Pounce made, and of that only what
/// `gone` says of its whole name. How many went.
pub fn sweep(part: &str, gone: &dyn Fn(&str) -> bool) -> usize {
    own(&cache_dir()).map_or(0, |f| sweep_in(&f, part, gone))
}
fn sweep_in(own: &Folder, part: &str, gone: &dyn Fn(&str) -> bool) -> usize {
    let mut n = 0;
    each(own, part, |dir, name, _| {
        n += (gone(name) && dir.remove(name).is_ok()) as usize;
        true
    });
    n
}
fn trim_in(own: &Folder, part: &str, budget: u64, with: &dyn Fn(&str) -> Vec<String>) {
    let (mut all, mut gone) = (vec![], vec![]);
    each(own, part, |_, name, x| {
        match unfinished(name) {
            true if old(x) => gone.push(name.to_string()),
            true => {}
            false if with(name).is_empty() => {}
            false => all.push((std::cmp::Reverse(x.used), x.bytes, name.to_string())),
        }
        true
    });
    all.sort();
    let mut total = 0;
    for (_, len, name) in all {
        total += len;
        if total > budget {
            gone.extend(with(&name))
        }
    }
    each(own, part, |dir, name, _| {
        if gone.iter().any(|g| g == name) {
            let _ = dir.remove(name);
        }
        true
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    /// A folder of its own below the folder for temporary files, never the real cache. It goes with the value.
    struct Scratch(PathBuf);
    impl Scratch {
        fn new(name: &str) -> Scratch {
            let d = std::env::temp_dir().join(format!("pn-cache-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Scratch(std::fs::canonicalize(d).unwrap())
        }
        fn put(&self, p: &str) -> PathBuf {
            put(&self.0.join(p))
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn put(p: &Path) -> PathBuf {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b"12345").unwrap();
        p.into()
    }
    const H: &str = "0123456789abcdef";
    /// One of each that Pounce makes: (part, name).
    fn names() -> Vec<(&'static str, String)> {
        let k = format!("{H}-0-{H}");
        vec![
            ("", format!("terrain-{H}.bin")),
            ("audio", format!("{H}.f32")),
            ("audio", format!("{H}.peaks")),
            ("audio", format!("{H}.bad")),
            ("audio", format!("{H}.part812-3")),
            ("spool", format!("{H}.samples")),
            ("spool", format!("{H}-1.mp3")),
            ("spool", format!("{H}.812.tmp")),
            ("masks", format!("{k}.pnmask")),
            ("stabilize", format!("{k}.pnstab")),
            ("stabilize", format!("{k}.{H}.pnstab")),
            ("proxies", format!("{H}-1080.mov")),
            ("", "projects.json".into()),
            ("previews", format!("preview-{H}.mp4")),
            ("optimised", format!("{H}-123456.mov")),
            ("transcripts", format!("{H}-0-zh-Hans-{H}.json")),
            ("transcripts", "listen-812-3.wav".into()),
            ("transcripts", "listen-1-2.wav".into()),
            ("story", format!("{H}-01234567.json")),
            ("undo", "812-1764400000-1-0.steps".into()),
        ]
    }
    fn fill(own: &Path) -> Vec<PathBuf> {
        names().iter().map(|(p, n)| put(&own.join(p).join(n))).collect()
    }
    /// What lies in a place that a person chose: nothing of it is Pounce's, whatever it is called.
    fn foreign(s: &Scratch, at: &str) -> Vec<PathBuf> {
        ["film.mov", "audio/take 1.wav", "audio/recording.f32", "proxies/A001_C002.mov", "pictures/holiday/1.jpg", "spool/band.samples", "masks/venice.png", "project.pounce", "DCIM/100NCZ_f/DSC_0001.NEV", ".hidden"]
            .iter()
            .map(|p| s.put(&format!("{at}/{p}")))
            .collect()
    }
    fn lost(v: &[PathBuf]) -> Vec<&PathBuf> {
        v.iter().filter(|p| std::fs::symlink_metadata(p).is_err()).collect()
    }
    /// What cleared the cache until now.
    fn before(d: &Path) {
        let v: Vec<_> = std::fs::read_dir(d).unwrap().flatten().collect();
        for e in v {
            let p = e.path();
            let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
        }
    }
    fn clear_at(d: &Path) -> std::result::Result<Cleared, NotOwn> {
        clear_in(d, &|_| true)
    }

    #[test]
    fn a_chosen_place_is_not_the_cache() {
        // the home folder, a volume, the folder of a project, one with camera originals: all the same to Pounce
        for at in ["home", "Volumes/CARD", "project", "originals"] {
            let s = Scratch::new(&format!("chosen-{}", at.replace('/', "-")));
            let theirs = foreign(&s, at);
            let chosen = s.0.join(at);
            let p = settle(&chosen);
            let own = p.own.clone().unwrap();
            assert_eq!(own, chosen.join(FOLDER));
            assert!(whose(&own).is_ok() && p.beside);
            // an earlier version may have written there: it is said, and nothing is touched
            assert_eq!(note_of(&p), Some(Note::Beside { chosen: chosen.clone(), own: own.clone() }));
            let made = fill(&own);
            // theirs lie inside as well, in folders that are called like Pounce's
            let inside = foreign(&s, &format!("{at}/{FOLDER}"));
            let c = clear_at(&own).unwrap();
            assert_eq!((lost(&theirs), lost(&inside)), (vec![], vec![]), "{at}");
            assert!(c.left >= 5 && c.failed.is_empty(), "{c:?}");
            // what can be made again is gone, the work of hours is there
            let stays: Vec<_> = made.iter().filter(|p| p.exists()).map(|p| p.extension().unwrap().to_str().unwrap()).collect();
            assert_eq!(stays, ["part812-3", "tmp", "pnmask", "pnstab", "pnstab", "mov", "mov", "json", "wav", "wav", "json", "steps"]);
            assert_eq!((c.files, c.bytes), (8, 40));
            // the place itself is refused, and so is every other folder without a marker
            for d in [chosen.clone(), chosen.join("audio"), chosen.join("DCIM")] {
                assert_eq!(clear_at(&d), Err(NotOwn::NoMarker), "{}", d.display());
            }
            assert_eq!(lost(&theirs), Vec::<&PathBuf>::new());
            // the same place again is the same folder, without a word
            let again = settle(&chosen);
            assert_eq!((again.own.as_ref(), again.beside, note_of(&again)), (Some(&own), false, None));
            // and a folder of Pounce's that is chosen itself is used as it is
            assert_eq!(settle(&own).own.as_ref(), Some(&own));
            // these checks can fail: what was done until now takes everything (here, and only here)
            before(&chosen);
            assert_eq!(lost(&theirs).len(), theirs.len());
        }
    }
    #[test]
    fn a_marker_holds_for_its_own_folder_only() {
        let s = Scratch::new("marker");
        let own = settle(&s.0.join("a")).own.unwrap();
        let theirs = foreign(&s, "b");
        let b = s.0.join("b");
        // copied into somebody's folder
        std::fs::copy(own.join(MARKER), b.join(MARKER)).unwrap();
        let made = fill(&b);
        assert_eq!(clear_at(&b), Err(NotOwn::Copied));
        assert_eq!((lost(&theirs), lost(&made)), (vec![], vec![]));
        // a copy of the whole folder is not used either, and not written to
        std::fs::create_dir_all(s.0.join("c").join(FOLDER)).unwrap();
        std::fs::copy(own.join(MARKER), s.0.join("c").join(FOLDER).join(MARKER)).unwrap();
        let copy = put(&s.0.join("c").join(FOLDER).join(format!("audio/{H}.f32")));
        let p = settle(&s.0.join("c"));
        assert_eq!(p.own, Some(s.0.join("c").join(format!("{FOLDER} 2"))));
        clear_at(p.own.as_ref().unwrap()).unwrap();
        assert!(copy.exists());
        // moved along with its folder it is still that folder
        std::fs::rename(s.0.join("a"), s.0.join("moved")).unwrap();
        assert_eq!(whose(&s.0.join("moved").join(FOLDER)), Ok(()));
        // somebody else's marker, a folder of that name with something in it, a link in the place of the marker
        let d = s.0.join("d").join(FOLDER);
        put(&d.join("film.mov"));
        assert_eq!(settle(&s.0.join("d")).own, Some(s.0.join("d").join(format!("{FOLDER} 2"))));
        assert_eq!(whose(&d), Err(NotOwn::NoMarker));
        std::fs::write(d.join(MARKER), "app: somebody\n").unwrap();
        assert_eq!(whose(&d), Err(NotOwn::Other));
        std::fs::remove_file(d.join(MARKER)).unwrap();
        symlink(s.0.join("moved").join(FOLDER).join(MARKER), d.join(MARKER)).unwrap();
        assert_eq!(whose(&d), Err(NotOwn::NoMarker));
        assert!(matches!(whose(&s.0.join("none")), Err(NotOwn::Missing(_))));
        // an empty folder of that name is Pounce's from now on
        std::fs::create_dir_all(s.0.join("e").join(FOLDER)).unwrap();
        assert_eq!(settle(&s.0.join("e")).own, Some(s.0.join("e").join(FOLDER)));
    }
    #[test]
    fn links_and_volumes_are_not_followed() {
        let s = Scratch::new("links");
        let own = settle(&s.0.join("a")).own.unwrap();
        // a folder that is called like a part is a link to somebody's, which has files with Pounce's names in it
        let far: Vec<_> = [format!("{H}.f32"), format!("{H}.peaks"), "take.wav".into()].iter().map(|n| s.put(&format!("far/{n}"))).collect();
        symlink(s.0.join("far"), own.join("audio")).unwrap();
        // and a file of the cache is a link to one
        std::fs::create_dir(own.join("spool")).unwrap();
        let film = s.put("film.mov");
        symlink(&film, own.join(format!("spool/{H}.samples"))).unwrap();
        // a folder with the name of a file
        let deep = put(&own.join(format!("spool/{H}-1.mp3/film.mov")));
        let c = clear_at(&own).unwrap();
        assert_eq!(c.files, 0, "{c:?}");
        assert_eq!((lost(&far), film.exists(), deep.exists()), (vec![], true, true));
        assert!(own.join("audio").is_symlink() && own.join(format!("spool/{H}.samples")).is_symlink());
        assert_eq!(size_in(&open(&own).unwrap()), Size::default());
        // a link to Pounce's own folder is none of them; a place that is reached through a link has its folder where it leads
        symlink(&own, s.0.join("link")).unwrap();
        assert_eq!(clear_at(&s.0.join("link")), Err(NotOwn::Link));
        symlink(s.0.join("far"), s.0.join("way")).unwrap();
        assert_eq!(settle(&s.0.join("way")).own, Some(s.0.join("way").join(FOLDER)));
        assert!(s.0.join("far").join(FOLDER).join(MARKER).exists());
        assert!(clear_at(&s.0.join("way").join(FOLDER)).is_ok());
        assert_eq!(lost(&far), Vec::<&PathBuf>::new());
        // where a volume is mounted, and the root itself (looked at only)
        for d in ["/", "/dev"] {
            assert_eq!(whose(Path::new(d)), Err(NotOwn::Mount), "{d}");
        }
        let e = part_of(&Folder::open(Path::new("/")).unwrap(), "dev").err().map(|e| e.kind());
        assert_eq!(e, Some(std::io::ErrorKind::CrossesDevices));
    }
    #[test]
    fn only_what_has_the_name_is_swept() {
        let s = Scratch::new("sweep");
        let own = settle(&s.0.join("a")).own.unwrap();
        let film = s.put("film.mov");
        let made: Vec<_> = ["812-1764400000-1-0", "812-1764400000-1-15", "813-1764400000-1-0"].iter().map(|n| put(&own.join(format!("undo/{n}.steps")))).collect();
        let mut theirs: Vec<_> = ["812-1764400000-1", "812", "812-1764400000-1-0-1", "812-1764400000-one-0", "812-1764400000-1-", "812--1-0", "copy of 812-1764400000-1-0"]
            .iter()
            .map(|n| put(&own.join(format!("undo/{n}.steps"))))
            .collect();
        theirs.extend(["undo/812-1764400000-1-0.pounce", "undo/812-1764400000-1-0.steps.bak", "812-1764400000-1-0.steps", "spool/812-1764400000-1-0.steps", "undo/812-1764400000-1-3.steps/film.mov"].map(|n| put(&own.join(n))));
        symlink(&film, own.join("undo/812-1764400000-1-4.steps")).unwrap();
        assert_eq!(sweep_in(&open(&own).unwrap(), "undo", &|n| n.starts_with("812-")), 2);
        assert_eq!(lost(&made), [&made[0], &made[1]]);
        assert!(lost(&theirs).is_empty() && film.exists() && own.join("undo/812-1764400000-1-4.steps").is_symlink(), "{:?}", lost(&theirs));
        // where the folder is a link to somebody's, nothing is swept
        let b = settle(&s.0.join("b")).own.unwrap();
        let far = s.put("far/812-1764400000-1-0.steps");
        symlink(s.0.join("far"), b.join("undo")).unwrap();
        assert_eq!(sweep_in(&open(&b).unwrap(), "undo", &|_| true), 0);
        assert!(far.exists());
    }
    #[test]
    fn the_default_folder_gets_its_marker() {
        let s = Scratch::new("default");
        // one of an earlier version, with what it made
        let d = s.0.join("cache");
        let made = fill(&d);
        let theirs = s.put("cache/notes.txt");
        assert_eq!(mine(d.clone()), d);
        assert_eq!(whose(&d), Ok(()));
        let c = clear_at(&d).unwrap();
        assert_eq!((c.files, c.left, theirs.exists()), (8, 1, true));
        assert!(made.last().unwrap().exists(), "proxies stay");
        // of another Mac, or out of a backup
        let e = s.0.join("restored");
        std::fs::create_dir(&e).unwrap();
        std::fs::write(e.join(MARKER), format!("app: {APP}\nfolder: 1-2.3\nplace: 0\n")).unwrap();
        assert_eq!(whose(&e), Err(NotOwn::Copied));
        assert_eq!((mine(e.clone()), whose(&e)), (e, Ok(())));
        // somebody put a link there: a folder of Pounce's own where it leads
        let far = foreign(&s, "big");
        symlink(s.0.join("big"), s.0.join("linked")).unwrap();
        let own = mine(s.0.join("linked"));
        assert_eq!((own.clone(), mine(s.0.join("linked"))), (s.0.join("linked").join(FOLDER), own.clone()));
        fill(&own);
        assert!(clear_at(&own).is_ok_and(|c| c.files == 8));
        assert_eq!((clear_at(&s.0.join("linked")), lost(&far)), (Err(NotOwn::Link), vec![]));
    }
    /// The window and a session of an agent start at the same time.
    #[test]
    fn one_folder_for_everybody_who_comes_at_once() {
        let s = Scratch::new("once");
        for n in 0..40 {
            let at = s.0.join(format!("{n}"));
            let own: Vec<_> = std::thread::scope(|t| {
                let h: Vec<_> = (0..8).map(|_| t.spawn(|| settle(&at).own)).collect();
                h.into_iter().map(|h| h.join().unwrap()).collect()
            });
            assert!(own.iter().all(|o| o.as_ref() == Some(&at.join(FOLDER))), "{own:?}");
        }
    }
    #[test]
    fn a_place_that_cannot_be_used_says_why() {
        let s = Scratch::new("cannot");
        let f = s.put("a file");
        let p = settle(&f);
        assert!(p.own.is_none());
        assert!(matches!(note_of(&p), Some(Note::Unusable { chosen, why }) if chosen == f && !why.is_empty()));
        assert!(f.exists());
    }
    #[test]
    fn only_whole_names_are_pounces() {
        for (part, n) in names() {
            assert!(made(part, &n), "{part}/{n}");
            // in no other part (pictures of two kinds that stand in for the footage have names of one shape), and not with anything before or after
            let alike = |p: &str| matches!((p, part), ("proxies", "optimised") | ("optimised", "proxies"));
            assert!(PARTS.iter().all(|p| p.0 == part || alike(p.0) || !made(p.0, &n)), "{part}/{n}");
            for x in [format!("x{n}"), format!("{n}x"), format!("{n}.old"), format!("copy of {n}"), n.to_uppercase(), n.replacen("0123", "", 1)] {
                assert!(x == n || !made(part, &x), "{part}/{x}");
            }
        }
        for n in ["", ".", "..", "a", "é", "0123456789abcdéf.f32", MARKER] {
            assert!(PARTS.iter().all(|p| !made(p.0, n)), "{n}");
        }
        assert!(!made("pictures", &format!("{H}.f32")));
    }
    #[test]
    fn the_oldest_go_when_there_is_no_room() {
        let s = Scratch::new("trim");
        let own = settle(&s.0.join("a")).own.unwrap();
        let name = |i: u64, e: &str| own.join(format!("audio/{i:016x}.{e}"));
        let age = |p: &Path, days: u64| {
            let t = std::time::SystemTime::now() - std::time::Duration::from_secs(days * 86_400 + 60);
            let f = std::fs::File::options().write(true).open(p).unwrap();
            f.set_times(std::fs::FileTimes::new().set_accessed(t).set_modified(t)).unwrap();
        };
        for i in 0..4 {
            for e in ["f32", "peaks"] {
                put(&name(i, e));
                age(&name(i, e), 3 + i);
            }
        }
        let (dead, live) = (put(&name(7, "part1-1")), put(&name(8, "part1-1")));
        age(&dead, 2);
        let theirs = put(&own.join("audio/a very old song.f32"));
        age(&theirs, 900);
        let with = |n: &str| n.strip_suffix(".f32").map_or(vec![], |k| vec![format!("{k}.f32"), format!("{k}.peaks")]);
        trim_in(&open(&own).unwrap(), "audio", 10, &with);
        let there: Vec<bool> = (0..4).map(|i| name(i, "f32").exists() && name(i, "peaks").exists()).collect();
        let gone: Vec<bool> = (0..4).map(|i| !name(i, "f32").exists() && !name(i, "peaks").exists()).collect();
        assert_eq!((there, gone), (vec![true, true, false, false], vec![false, false, true, true]));
        assert_eq!((dead.exists(), live.exists(), theirs.exists()), (false, true, true));
    }
}
