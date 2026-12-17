//! Files that say who has something, on storage that several computers share: one name, one holder. Taken by a link, which the storage makes or refuses as a whole;
//! what a process or a computer held that is gone is taken away by a rename, which one of several who try wins. A claim names the computer by a name that it has given
//! itself by chance (`mac`) and by its start: what they are called (two Macs may be called alike) says nothing. Of one's own start it is known at once whether a process
//! is there; of all else a claim counts as that of somebody who is gone when its time is over and nothing is heard of it as long as it is watched. Ages are told by the
//! clock of the storage (the time that it gives to a file of one's own), and how long something was watched by a clock that nobody sets.
//!
//! Who writes the film has the turn: a folder of one name, in which the new film is made. It takes its place by a rename out of that folder. Whoever takes the turn away
//! takes the folder away, and what was made in it can take no place any more: however late somebody wakes, nothing that was saved meanwhile is written over.
use pn_base::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::ErrorKind;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

/// How often a claim says that it is meant, and how old it is when it is not any more.
pub const BEAT: Duration = Duration::from_secs(10);
pub const STALE: Duration = Duration::from_secs(60);
/// So long nothing was heard of a claim whose time is over before it is taken away: longer than between two words of its holder.
const WATCH: Duration = Duration::from_secs(13);
/// Times of files are not told more finely than this.
const FINE: Duration = Duration::from_secs(3);
/// No claim is longer.
const LONG: u64 = 64 << 10;
/// What Pounce has put there says so.
const MARK: &str = "pounce";

// ------------------------------------------------------------------ this computer
/// Names for a test that is another computer.
static OTHER: OnceLock<String> = OnceLock::new();
/// For tests: this process is on another computer from now on, with a start of its own, whatever it is called.
#[doc(hidden)]
pub fn another_computer(name: &str) {
    let _ = OTHER.set(name.into());
}
/// This start of this computer: no other one is called so.
pub fn boot() -> String {
    OTHER.get().cloned().unwrap_or_else(sys::boot_id)
}
/// What this computer calls itself: by chance, kept on it. It says nothing of it, and a copy of the disk in another computer is called otherwise.
pub fn mac() -> &'static str {
    static MAC: OnceLock<String> = OnceLock::new();
    MAC.get_or_init(|| match OTHER.get() {
        Some(o) => o.clone(),
        None => kept_name(&support_dir().join(format!("mac-{:016x}", hash64(&sys::hardware(), 5)))),
    })
}
fn kept_name(file: &Path) -> String {
    let there = || bounded::text(file, 64).ok().map(|s| s.trim().to_string()).filter(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()));
    if let Some(n) = there() {
        return n;
    }
    let new = crate::doc::new_uuid();
    let _ = make(file, &new);
    there().unwrap_or(new)
}
/// When the process with this number began, as the system has it: another one that has its number later began later, whatever a clock was set to meanwhile.
fn began(pid: i32) -> u64 {
    sys::process_began(pid).unwrap_or(0)
}

// ------------------------------------------------------------------ who
/// Who claims: an opening of a project in a process.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Who {
    pub token: String,
    pub host: String,
    pub pid: i32,
    /// "window", "pounce mcp".
    pub role: String,
    /// What the person calls themselves; may be empty.
    pub name: String,
    /// Seconds since 1970, by the computer that says it.
    pub since: u64,
    #[serde(skip)]
    boot: String,
    #[serde(skip)]
    mac: String,
    #[serde(skip)]
    began: u64,
}
impl std::fmt::Display for Who {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let host = self.host.trim_end_matches(".local");
        let what = if self.role.is_empty() { "Pounce" } else { &self.role };
        match self.name.is_empty() {
            true => write!(f, "{what} (process {} on {host})", self.pid),
            false => write!(f, "{} ({what} on {host})", self.name),
        }
    }
}
impl Who {
    pub fn me(token: &str, name: &str) -> Who {
        let pid = std::process::id() as i32;
        Who { token: token.into(), host: sys::host_name(), pid, role: crate::lock::role_name().into(), name: name.into(), since: now(), boot: boot(), mac: mac().into(), began: began(pid) }
    }
    fn value(&self, what: &Value) -> Value {
        json!({MARK: "claim", "token": self.token, "host": self.host, "mac": self.mac, "boot": self.boot, "pid": self.pid, "began": self.began, "role": self.role, "name": self.name, "since": self.since, "what": what})
    }
    fn read(v: &Value) -> Option<Who> {
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        Some(Who { token: v["token"].as_str()?.into(), host: v["host"].as_str()?.into(), pid: v["pid"].as_i64()?.try_into().ok()?, role: s("role"), name: s("name"), since: v["since"].as_u64().unwrap_or(0), boot: s("boot"), mac: s("mac"), began: v["began"].as_u64().unwrap_or(0) })
    }
    /// The lock beside a film, as this one would write it (`lock::Lock`): for a film that it has open and shared.
    pub(crate) fn as_lock(&self) -> Value {
        json!({"host": self.host, "mac": self.mac, "boot": self.boot, "pid": self.pid, "began": (self.began > 0).then_some(self.began), "role": self.role, "since": self.since, "at": now(), "shared": true})
    }
    /// Of this start of this computer it can be known at once; of all else (None) not, whatever they are called.
    fn gone_here(&self) -> Option<bool> {
        let other = || match self.began {
            0 => crate::lock::began_later(self.pid, self.since),
            b => sys::process_began(self.pid).is_some_and(|t| t != b),
        };
        (!self.boot.is_empty() && self.boot == boot()).then(|| !sys::process_alive(self.pid) || other())
    }
}
fn now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
/// A name that nobody can have guessed.
fn unique() -> String {
    crate::doc::new_uuid()
}

// ------------------------------------------------------------------ files in the folder
/// A file that was not there, and is no link to another one.
fn fresh(file: &Path, text: &str) -> std::io::Result<()> {
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).custom_flags(libc_nofollow()).open(file)?;
    std::io::Write::write_all(&mut f, text.as_bytes()).inspect_err(|_| _ = std::fs::remove_file(file))
}
/// `O_NOFOLLOW`.
const fn libc_nofollow() -> i32 {
    0x0100
}
/// One beside it, for a moment.
fn temporary(dir: &Path) -> PathBuf {
    dir.join(format!("tmp-{}", unique()))
}
/// How late it is where the files are.
fn clock(dir: &Path) -> Option<SystemTime> {
    let f = temporary(dir);
    fresh(&f, &json!({MARK: "clock"}).to_string()).ok()?;
    let t = std::fs::symlink_metadata(&f).and_then(|m| m.modified()).ok();
    let _ = std::fs::remove_file(&f);
    t
}
/// What a claim says: no more of it than there can be, whatever lies there.
fn read(file: &Path) -> std::io::Result<String> {
    if std::fs::symlink_metadata(file)?.file_type().is_symlink() {
        return Err(std::io::Error::new(ErrorKind::InvalidInput, "a link"));
    }
    bounded::text(file, LONG)
}
/// It is a file that Pounce has put there for a claim, or for a moment: what it says, not what it is called.
pub fn is_ours(file: &Path) -> bool {
    let v = read(file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    v.is_some_and(|v| matches!(v[MARK].as_str(), Some("claim" | "clock" | "shared" | "saved")) || Who::read(&v).is_some())
}
/// What a file of the folder says, as long as it is a file and no link.
pub(crate) fn text_of(file: &Path) -> Option<String> {
    read(file).ok()
}
/// Puts a file there as a whole, in the place of what has the name (a link is replaced, not followed). It is not waited for on the disk (it is written in the
/// moment in which somebody may write the film): where a power cut takes it, the film is asked against an older save, or joined as it was seen.
pub(crate) fn put(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let new = temporary(file.parent().unwrap_or(Path::new("/")));
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).custom_flags(libc_nofollow()).open(&new)?;
    let r = std::io::Write::write_all(&mut f, bytes).and_then(|_| std::fs::rename(&new, file));
    if r.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    r
}
/// What a claim says, and whether whoever made it is still there.
pub struct Seen {
    pub who: Who,
    pub what: Value,
    pub there: bool,
    /// Its time is over, and it is watched whether something is heard of it.
    pub quiet: bool,
    text: String,
}
#[derive(Clone, Copy, PartialEq)]
enum Life {
    There,
    Quiet,
    Gone,
}
/// Claims of other computers whose time is over: as they were, and since when they were watched.
type Watched = HashMap<PathBuf, ((SystemTime, u64), Instant)>;
static WATCHED: Mutex<Option<Watched>> = Mutex::new(None);
/// So long nothing was heard of it here.
fn watched(file: &Path, at: SystemTime, text: &str) -> Duration {
    let mut g = WATCHED.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_default();
    if m.len() > 4096 {
        m.retain(|_, x| x.1.elapsed() < STALE)
    }
    let is = (at, hash64(text.as_bytes(), 3));
    let e = m.entry(file.into()).or_insert((is, Instant::now()));
    if e.0 != is {
        *e = (is, Instant::now())
    }
    e.1.elapsed()
}
/// By the clock of the storage, and by whether anything is heard of it.
fn life_of(file: &Path, text: &str) -> Life {
    let Ok(at) = std::fs::symlink_metadata(file).and_then(|m| m.modified()) else { return Life::Gone };
    let late = file.parent().and_then(clock).unwrap_or_else(SystemTime::now);
    let over = match late.duration_since(at) {
        Ok(d) => d >= STALE,
        // (of a time to come: one of the clocks was wrong)
        Err(e) => e.duration() > FINE,
    };
    let quiet = watched(file, at, text);
    match over {
        false => Life::There,
        true if quiet >= WATCH => Life::Gone,
        true => Life::Quiet,
    }
}
fn seen(file: &Path, at: &Path) -> Option<Seen> {
    let text = read(file).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    let who = Who::read(&v)?;
    let life = match who.gone_here() {
        Some(true) => Life::Gone,
        Some(false) => Life::There,
        None => life_of(at, &text),
    };
    Some(Seen { who, what: v["what"].clone(), there: life != Life::Gone, quiet: life == Life::Quiet, text })
}
pub fn look(file: &Path) -> Option<Seen> {
    seen(file, file)
}
/// Given back when dropped.
#[derive(Debug)]
pub struct Claim {
    file: PathBuf,
    token: String,
    text: String,
}
/// Writes a file that is there as a whole or not at all, if nothing has the name.
fn make(file: &Path, text: &str) -> std::io::Result<()> {
    let new = temporary(file.parent().unwrap_or(Path::new("/")));
    fresh(&new, text)?;
    fault::step("claim");
    let no_links = fault::any() && fault::take(&format!("no links {}", file.display()));
    let linked = if no_links { Err(std::io::Error::from(ErrorKind::Unsupported)) } else { std::fs::hard_link(&new, file) };
    let r = match linked {
        // (a storage without links: made where nothing has the name, and filled)
        Err(e) if !matches!(e.kind(), ErrorKind::AlreadyExists | ErrorKind::NotFound) => fresh(file, text),
        r => r,
    };
    let _ = std::fs::remove_file(&new);
    fault::step("claim");
    r
}
/// What was judged is taken away, and nothing else.
fn take_away(file: &Path, text: &str) -> bool {
    let dead = temporary(file.parent().unwrap_or(Path::new("/")));
    if std::fs::rename(file, &dead).is_err() {
        return false;
    }
    let same = read(&dead).is_ok_and(|t| t == text);
    if !same {
        // somebody who is there has taken it meanwhile: it is theirs again
        let back = std::fs::hard_link(&dead, file);
        if back.is_err_and(|e| e.kind() != ErrorKind::AlreadyExists) {
            let _ = sys::rename_new(&dead, file);
        }
    }
    let _ = std::fs::remove_file(&dead);
    same
}
/// By the clock of the storage.
fn old(file: &Path, than: Duration) -> bool {
    let at = std::fs::symlink_metadata(file).and_then(|m| m.modified()).ok();
    let late = file.parent().and_then(clock);
    at.zip(late).is_some_and(|(at, late)| late.duration_since(at).is_ok_and(|d| d > than))
}
/// One at a time takes away what was judged: none takes away what another has just taken. None: try again.
fn gated<R>(file: &Path, f: impl FnOnce() -> R) -> Option<R> {
    let gate = file.with_file_name(format!("{}{GATE}", file_name(&file.to_string_lossy())));
    if std::fs::create_dir(&gate).is_err() {
        left_gate(&gate);
        std::thread::sleep(Duration::from_millis(5));
        return None;
    }
    fault::step("claim");
    let r = f();
    let _ = std::fs::remove_dir(&gate);
    Some(r)
}
const GATE: &str = ".taking";
/// Who was in it has died: nobody is in one for so long. Only what is empty goes.
fn left_gate(gate: &Path) {
    if old(gate, Duration::from_secs(10)) {
        let _ = std::fs::remove_dir(gate);
    }
}
/// The claim of somebody who is gone, as it was judged, becomes this one.
fn inherit(file: &Path, judged: &str, text: &str) -> Option<std::io::Result<()>> {
    let r = gated(file, || (read(file).is_ok_and(|t| t == judged) && take_away(file, judged)).then(|| make(file, text)))?;
    r.filter(|r| !r.as_ref().is_err_and(|e| e.kind() == ErrorKind::AlreadyExists))
}
/// Takes a claim; or who has it. One of somebody of whom nothing is heard any more is watched for a while first.
pub fn take(file: &Path, me: &Who, what: &Value) -> std::io::Result<Result<Claim, Who>> {
    let text = me.value(what).to_string();
    let mine_as = |text: String| Claim { file: file.into(), token: me.token.clone(), text };
    let mine = || mine_as(text.clone());
    let t0 = Instant::now();
    let mut tries = 0;
    while tries < 64 {
        match make(file, &text) {
            Ok(()) => return Ok(Ok(mine())),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
        match look(file) {
            Some(s) if s.who.token == me.token => return Ok(Ok(mine_as(s.text))),
            Some(s) if s.quiet && t0.elapsed() < WATCH + Duration::from_secs(1) => std::thread::sleep(Duration::from_millis(50)),
            Some(s) if s.there => return Ok(Err(s.who)),
            Some(s) => {
                tries += 1;
                if let Some(r) = inherit(file, &s.text, &text) {
                    r?;
                    return Ok(Ok(mine()));
                }
            }
            // being made, or damaged: nobody's when it stays so. What was never a claim is somebody's file
            None if damaged(file) && old(file, STALE) => {
                tries += 1;
                let t = read(file).unwrap_or_default();
                if let Some(r) = inherit(file, &t, &text) {
                    r?;
                    return Ok(Ok(mine()));
                }
            }
            None => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(20))
            }
        }
    }
    Err(std::io::Error::new(ErrorKind::WouldBlock, format!("{} is no claim that could be read", file.display())))
}
/// A claim that was begun: as it is begun by Pounce, and not whole.
fn damaged(file: &Path) -> bool {
    read(file).is_ok_and(|t| serde_json::from_str::<Value>(&t).is_err() && (t.is_empty() || t.starts_with('{')))
}
/// The claim of somebody who is gone goes; `true` when it did.
pub fn clear(file: &Path) -> bool {
    let Some(s) = look(file).filter(|s| !s.there) else { return false };
    gated(file, || read(file).is_ok_and(|t| t == s.text) && take_away(file, &s.text)) == Some(true)
}
impl Claim {
    pub fn file(&self) -> &Path {
        &self.file
    }
    /// It is still one's own.
    pub fn still(&self) -> bool {
        read(&self.file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).is_some_and(|v| v["token"] == *self.token)
    }
    /// Says so; false: somebody else has it.
    pub fn beat(&self) -> bool {
        say_again(&self.file, &self.text)
    }
    /// Says something else of it.
    pub fn say(&mut self, me: &Who, what: &Value) -> bool {
        let text = me.value(what).to_string();
        if text == self.text && self.still() {
            return true;
        }
        if !self.still() {
            return false;
        }
        let new = temporary(self.file.parent().unwrap_or(Path::new("/")));
        let done = fresh(&new, &text).and_then(|_| std::fs::rename(&new, &self.file)).inspect_err(|_| _ = std::fs::remove_file(&new)).is_ok();
        if done {
            self.text = text
        }
        done
    }
}
/// The same bytes: the storage notes the time.
fn say_again(file: &Path, text: &str) -> bool {
    use std::os::unix::fs::FileExt;
    let Ok(f) = std::fs::OpenOptions::new().read(true).write(true).custom_flags(libc_nofollow()).open(file) else { return false };
    let mut b = vec![0; text.len()];
    if f.metadata().map_or(0, |m| m.len()) != text.len() as u64 || f.read_exact_at(&mut b, 0).is_err() || b != text.as_bytes() {
        return false;
    }
    f.write_all_at(text.as_bytes(), 0).is_ok()
}
impl Drop for Claim {
    fn drop(&mut self) {
        if self.still() {
            take_away(&self.file, &self.text);
        }
    }
}

// ------------------------------------------------------------------ the turn
/// Who writes the film: a folder, in which it is made. Given back when dropped.
#[derive(Debug)]
pub struct Turn {
    at: PathBuf,
    text: String,
    /// Says again and again that it is meant, as long as this is there.
    _beats: std::sync::mpsc::Sender<()>,
}
const WHO: &str = "who";
/// What lies in the folder of a turn that Pounce makes there.
const FILM: &str = "film-";
/// Takes the turn; or who has it. `TURN_IS_ELSE`: something else has its name.
pub fn turn(dir: &Path, me: &Who) -> std::io::Result<Result<Turn, Who>> {
    let at = dir.join("turn");
    if let Some(s) = seen(&at.join(WHO), &at.join(WHO)).filter(|s| s.there) {
        return Ok(Err(s.who));
    }
    // (each time another one: what is told of it is told of this one)
    let text = me.value(&json!({"turn": unique()})).to_string();
    let new = temporary(dir);
    std::fs::create_dir(&new)?;
    let done = (|| {
        fault::step("turn");
        fresh(&new.join(WHO), &text)?;
        fault::step("turn");
        for _ in 0..64 {
            // (nothing is replaced by it but a folder in which nothing is)
            match std::fs::rename(&new, &at) {
                Ok(()) => return Ok(Ok(())),
                Err(e) if std::fs::symlink_metadata(&new).is_err() || !matches!(e.kind(), ErrorKind::DirectoryNotEmpty | ErrorKind::AlreadyExists | ErrorKind::NotADirectory) && std::fs::symlink_metadata(&at).is_err() => return Err(e),
                Err(_) => {}
            }
            let Ok(m) = std::fs::symlink_metadata(&at) else { continue };
            let (folder, who) = (m.is_dir(), if m.is_dir() { at.join(WHO) } else { at.clone() });
            match seen(&who, &who) {
                Some(s) if s.there => return Ok(Err(Some(s.who))),
                Some(s) => {
                    revoke(dir, &at, &s.text);
                }
                // (a volume on which a folder takes the place of none: what is empty is nobody's)
                None if folder && std::fs::remove_dir(&at).is_ok() => {}
                None if folder && old(&at, STALE) && std::fs::symlink_metadata(&who).is_err() => {
                    revoke(dir, &at, "");
                }
                None if !folder && damaged(&at) && old(&at, STALE) => {
                    revoke(dir, &at, &read(&at).unwrap_or_default());
                }
                None if folder && damaged(&who) && old(&who, STALE) => {
                    revoke(dir, &at, &read(&who).unwrap_or_default());
                }
                None if !folder && !damaged(&at) => return Err(std::io::Error::new(ErrorKind::InvalidInput, format!("{} is not Pounce's", at.display()))),
                None => return Ok(Err(None)),
            }
        }
        Ok(Err(None))
    })();
    match done {
        Ok(Ok(())) => Ok(Ok(Turn { _beats: beats(at.join(WHO), text.clone()), at, text })),
        r => {
            clear_folder(&new);
            match r {
                Ok(Err(Some(w))) => Ok(Err(w)),
                Err(e) => Err(e),
                _ => Err(std::io::Error::new(ErrorKind::WouldBlock, format!("{} changes all the time", at.display()))),
            }
        }
    }
}
/// The turn of somebody who is gone, as it was judged: the folder goes, and with it what was made in it, which can take no place any more. Where it is another one by
/// now, whoever has it begins again.
fn revoke(dir: &Path, at: &Path, judged: &str) -> bool {
    let is = |p: &Path| read(&if p.is_dir() { p.join(WHO) } else { p.into() }).unwrap_or_default() == judged;
    if !is(at) {
        return false;
    }
    let dead = temporary(dir);
    if std::fs::rename(at, &dead).is_err() {
        return false;
    }
    fault::step("turn");
    clear_folder(&dead);
    true
}
/// What Pounce has made in it, and the folder when nothing else is in there.
fn clear_folder(d: &Path) {
    if !std::fs::symlink_metadata(d).is_ok_and(|m| m.is_dir()) {
        if is_ours(d) || damaged(d) {
            let _ = std::fs::remove_file(d);
        }
        return;
    }
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let (f, n) = (e.path(), e.file_name().to_string_lossy().into_owned());
        let film = n.strip_prefix(FILM).is_some_and(|u| u.len() == 32 && u.bytes().all(|b| b.is_ascii_hexdigit()));
        if std::fs::symlink_metadata(&f).is_ok_and(|m| m.is_file()) && (film || n == WHO && (is_ours(&f) || damaged(&f))) {
            let _ = std::fs::remove_file(f);
        }
    }
    let _ = std::fs::remove_dir(d);
}
fn beats(who: PathBuf, text: String) -> std::sync::mpsc::Sender<()> {
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    sys::spawn("pounce.turn", sys::Qos::Utility, move || {
        while rx.recv_timeout(BEAT) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
            if !say_again(&who, &text) {
                break;
            }
        }
    });
    tx
}
/// Somebody who is there has the turn at this moment: who.
pub(crate) fn turn_held(dir: &Path) -> Option<Who> {
    let who = dir.join("turn").join(WHO);
    seen(&who, &who).filter(|s| s.there).map(|s| s.who)
}
impl Turn {
    /// It is still one's own.
    pub fn still(&self) -> bool {
        read(&self.at.join(WHO)).is_ok_and(|t| t == self.text)
    }
    /// Where the film is made.
    pub fn film(&self) -> PathBuf {
        self.at.join(format!("{FILM}{}", unique()))
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        if self.still() {
            revoke(self.at.parent().unwrap_or(Path::new("/")), &self.at, &self.text);
        }
    }
}

// ------------------------------------------------------------------ what is left
/// A film is shared no more: what Pounce has put into the folder goes (by what it says, not by its name), and the folder when nothing else is in it.
pub fn remove_all(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let (f, n) = (e.path(), e.file_name().to_string_lossy().into_owned());
        let Ok(m) = std::fs::symlink_metadata(&f) else { continue };
        let named = n == "turn" || n.strip_prefix("tmp-").is_some_and(|u| u.len() == 32 && u.bytes().all(|b| b.is_ascii_hexdigit()));
        // (what the last save wrote, as Pounce names it)
        let copy = n.strip_prefix("saved-").and_then(|n| n.strip_suffix(".pounce")).is_some_and(|h| h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit()));
        if m.is_dir() {
            match n.ends_with(GATE) {
                true => drop(std::fs::remove_dir(&f)),
                false if named => clear_folder(&f),
                false => {}
            }
        } else if m.is_file() && (is_ours(&f) || copy) {
            let _ = std::fs::remove_file(f);
        }
    }
    let _ = std::fs::remove_dir(dir);
}
/// What marks a folder as that of a film that is shared.
pub(crate) fn mark(film: &str) -> Value {
    json!({MARK: "shared", "film": film})
}
pub(crate) fn is_mark(file: &Path) -> bool {
    read(file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).is_some_and(|v| v["film"].is_string())
}
/// Puts it there, if nothing has the name.
pub(crate) fn put_mark(file: &Path, film: &str) -> std::io::Result<()> {
    match make(file, &mark(film).to_string()) {
        Err(e) if e.kind() == ErrorKind::AlreadyExists && is_mark(file) => Ok(()),
        r => r,
    }
}
/// Left for a moment by somebody who died in it: what was made there, the gate of a claim (whoever wants that claim opens it, but nobody may want it ever again, and with
/// the claim gone nobody looks for a gate), and the turn with the film that was made in it (whoever saves next takes it away, and that may be nobody).
pub(crate) fn sweep(dir: &Path) {
    let turn = dir.join("turn");
    if let Some(s) = seen(&turn.join(WHO), &turn.join(WHO)).filter(|s| !s.there) {
        revoke(dir, &turn, &s.text);
    }
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let (f, n) = (e.path(), e.file_name().to_string_lossy().into_owned());
        if n.ends_with(GATE) {
            left_gate(&f)
        }
        if n.strip_prefix("tmp-").is_some_and(|u| u.len() == 32 && u.bytes().all(|b| b.is_ascii_hexdigit())) && old(&f, STALE * 60) {
            match std::fs::symlink_metadata(&f).is_ok_and(|m| m.is_dir()) {
                true => clear_folder(&f),
                false if is_ours(&f) => drop(std::fs::remove_file(&f)),
                false => {}
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn dir(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pn-claims-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn set(f: &Path, age: Duration) {
        std::fs::File::options().write(true).open(f).unwrap().set_modified(SystemTime::now() - age).unwrap()
    }
    /// Another computer, whatever it is called.
    fn far(token: &str, name: &str) -> Who {
        Who { boot: "another start".into(), mac: "another".into(), ..Who::me(token, name) }
    }
    #[test]
    fn one_holder() {
        let d = dir("one");
        let f = d.join("x");
        let (a, b) = (Who::me("a", "Ann"), Who::me("b", ""));
        let c = take(&f, &a, &json!(1)).unwrap().unwrap();
        assert_eq!(take(&f, &b, &json!(2)).unwrap().unwrap_err().token, "a");
        assert!(c.still() && c.beat());
        // (asked for again by who has it: the same one)
        std::mem::forget(take(&f, &a, &json!(1)).unwrap().unwrap());
        assert_eq!(look(&f).unwrap().what, 1);
        drop(c);
        assert!(!f.exists() || look(&f).is_some());
        let mut c = take(&f, &b, &json!(2)).unwrap().unwrap();
        assert!(c.say(&b, &json!({"x": 3})) && look(&f).unwrap().what["x"] == 3 && c.still() && c.beat());
        drop(c);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0, "nothing is left");
    }
    #[test]
    fn who_is_gone_holds_nothing() {
        let d = dir("gone");
        let f = d.join("x");
        let me = Who::me("me", "");
        // a process of this start of this computer that ended, and one whose number another one has now
        let began = sys::process_began(std::process::id() as i32).unwrap();
        for who in [Who { pid: 999_999, ..Who::me("dead", "") }, Who { began: began - 3, ..Who::me("dead", "") }] {
            std::fs::write(&f, who.value(&json!(0)).to_string()).unwrap();
            let c = take(&f, &me, &json!(1)).unwrap().unwrap();
            assert!(c.still());
        }
        // (a clock that was set says nothing)
        std::fs::write(&f, Who { since: 1, ..Who::me("here", "Di") }.value(&json!(0)).to_string()).unwrap();
        assert_eq!(take(&f, &me, &json!(1)).unwrap().unwrap_err().name, "Di");
        std::fs::remove_file(&f).unwrap();
        // another computer, or another start of one of this name: by the clock of the storage, and by whether anything is heard of it
        let there = far("far", "Bo");
        std::fs::write(&f, there.value(&json!(0)).to_string()).unwrap();
        assert_eq!(take(&f, &me, &json!(1)).unwrap().unwrap_err().name, "Bo");
        set(&f, STALE / 2);
        assert!(take(&f, &me, &json!(1)).unwrap().is_err());
        for age in [1, -1] {
            let text = there.value(&json!(age)).to_string();
            std::fs::write(&f, &text).unwrap();
            let old = |f: &Path| match age {
                1 => set(f, STALE + Duration::from_secs(5)),
                _ => std::fs::File::options().write(true).open(f).unwrap().set_modified(SystemTime::now() + Duration::from_secs(86_400)).unwrap(),
            };
            old(&f);
            // it says something meanwhile: it is there
            let done = std::sync::atomic::AtomicBool::new(false);
            std::thread::scope(|s| {
                s.spawn(|| {
                    for _ in 0..10 {
                        std::thread::sleep(Duration::from_secs(2));
                        if !done.load(std::sync::atomic::Ordering::Relaxed) {
                            assert!(say_again(&f, &text));
                        }
                    }
                });
                assert_eq!(take(&f, &me, &json!(1)).unwrap().unwrap_err().name, "Bo", "{age}");
                done.store(true, std::sync::atomic::Ordering::Relaxed);
            });
            // nothing is heard of it
            old(&f);
            let t0 = Instant::now();
            let c = take(&f, &me, &json!(1)).unwrap().unwrap();
            assert!(t0.elapsed() >= BEAT && t0.elapsed() < WATCH + Duration::from_secs(5), "{age}: {:?}", t0.elapsed());
            // who comes back finds that it is not theirs any more, and takes nothing away
            let theirs = Claim { file: f.clone(), token: "far".into(), text };
            assert!(!theirs.still() && !theirs.beat());
            drop(theirs);
            assert!(c.still());
            drop(c);
        }
        // half a file: nobody's, when it stays so; what was never a claim stays
        std::fs::write(&f, "{\"tok").unwrap();
        assert!(take(&f, &me, &json!(1)).is_err());
        set(&f, STALE * 2);
        assert!(take(&f, &me, &json!(1)).unwrap().is_ok());
        std::fs::write(&f, "a person's").unwrap();
        set(&f, STALE * 2);
        assert!(take(&f, &me, &json!(1)).is_err() && std::fs::read_to_string(&f).unwrap() == "a person's");
    }
    /// The turn is taken away from somebody who only slept: what they made takes no place any more, and they take nothing away.
    #[test]
    fn who_slept_with_the_turn() {
        let d = dir("turn");
        let (a, b) = (Who::me("a", "Ann"), far("b", "Bo"));
        let t = turn(&d, &a).unwrap().unwrap();
        assert_eq!(turn(&d, &b).unwrap().unwrap_err().name, "Ann");
        let film = t.film();
        std::fs::write(&film, "of Ann").unwrap();
        // (somebody else takes it for gone)
        assert!(revoke(&d, &d.join("turn"), &t.text) && !film.exists() && !t.still());
        let u = turn(&d, &b).unwrap().unwrap();
        assert!(std::fs::rename(&film, d.join("film")).is_err(), "it cannot take its place");
        drop(t);
        assert!(u.still(), "the turn of the other one stays");
        drop(u);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0, "nothing is left");
        // one that is judged is not another one
        let t = turn(&d, &a).unwrap().unwrap();
        assert!(!revoke(&d, &d.join("turn"), "what was judged") && t.still());
        // one that died, and what it left
        std::fs::write(t.film(), "half").unwrap();
        std::mem::forget(t);
        let dead = Who { pid: 999_999, ..Who::me("dead", "") };
        std::fs::write(d.join("turn").join(WHO), dead.value(&json!(0)).to_string()).unwrap();
        let t = turn(&d, &a).unwrap().unwrap();
        assert!(t.still() && std::fs::read_dir(d.join("turn")).unwrap().count() == 1);
        drop(t);
        // a folder of a person's that is called so is nobody's turn
        std::fs::create_dir(d.join("turn")).unwrap();
        std::fs::write(d.join("turn/notes.txt"), "a person's").unwrap();
        assert!(turn(&d, &a).is_err() && d.join("turn/notes.txt").exists());
    }
    /// However long a save takes, the turn is that of somebody who is there.
    #[test]
    fn a_turn_is_said_again() {
        let d = dir("said");
        let t = turn(&d, &Who::me("me", "")).unwrap().unwrap();
        let who = d.join("turn").join(WHO);
        set(&who, STALE * 10);
        std::thread::sleep(BEAT + Duration::from_secs(2));
        assert!(who.metadata().unwrap().modified().unwrap().elapsed().unwrap() < STALE && t.still());
        drop(t);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
    }
    /// What lies in the way is not followed, not filled and not written over.
    #[test]
    fn nothing_is_written_through_links() {
        let d = dir("links");
        let person = d.join("diary");
        std::fs::write(&person, "a person's").unwrap();
        let l = d.join("l");
        std::os::unix::fs::symlink(&person, &l).unwrap();
        assert!(fresh(&l, "x").is_err());
        assert!(take(&l, &Who::me("me", ""), &json!(1)).is_err());
        assert!(!say_again(&l, "a person's"));
        assert!(put_mark(&l, "film").is_err() && !is_mark(&l));
        assert!(look(&l).is_none() && !is_ours(&l));
        // (a link to what looks like a claim is none either)
        let claim = d.join("elsewhere");
        std::fs::write(&claim, Who::me("x", "").value(&json!(0)).to_string()).unwrap();
        let k = d.join("who-x");
        std::os::unix::fs::symlink(&claim, &k).unwrap();
        assert!(look(&k).is_none() && !is_ours(&k) && !clear(&k));
        assert_eq!(std::fs::read_to_string(&person).unwrap(), "a person's");
    }
    /// What Pounce has put there goes, by what it says; all else stays.
    #[test]
    fn what_is_left() {
        let d = dir("left");
        let me = Who::me("me", "");
        std::mem::forget(take(&d.join("who-me"), &me, &json!(0)).unwrap().unwrap());
        std::mem::forget(take(&d.join("lock-media-0-1"), &me, &json!(0)).unwrap().unwrap());
        put_mark(&d.join("shared"), "film").unwrap();
        let t = turn(&d, &me).unwrap().unwrap();
        std::fs::write(t.film(), "x").unwrap();
        std::fs::write(d.join("turn/mine.txt"), "x").unwrap();
        std::mem::forget(t);
        std::fs::create_dir(d.join("lock-media-0-1.taking")).unwrap();
        for n in ["who-is-who.txt", "lock-x", "shared budget.xlsx", "tmp-1", "notes"] {
            std::fs::write(d.join(n), "a person's").unwrap();
        }
        std::fs::create_dir(d.join("full.taking")).unwrap();
        std::fs::write(d.join("full.taking/x"), "x").unwrap();
        std::os::unix::fs::symlink(d.join("notes"), d.join("who-link")).unwrap();
        remove_all(&d);
        let mut left: Vec<String> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["full.taking", "lock-x", "notes", "shared budget.xlsx", "tmp-1", "turn", "who-is-who.txt", "who-link"]);
        assert_eq!(std::fs::read_dir(d.join("turn")).unwrap().count(), 1);
    }
    /// What is taken away is what was judged: one that somebody took in the moment between is theirs again.
    #[test]
    fn what_was_judged_is_taken_away() {
        let d = dir("judged");
        let f = d.join("x");
        let (a, b) = (Who::me("a", "").value(&json!(0)).to_string(), Who::me("b", "").value(&json!(0)).to_string());
        std::fs::write(&f, &b).unwrap();
        assert!(!take_away(&f, &a) && std::fs::read_to_string(&f).unwrap() == b, "another one's stays");
        assert!(take_away(&f, &b) && !f.exists());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
    }
    /// The name of a computer is chance, and stays.
    #[test]
    fn a_name_by_chance() {
        let d = dir("mac");
        let (a, b) = (kept_name(&d.join("a")), kept_name(&d.join("b")));
        assert!(a != b && a.len() == 32 && kept_name(&d.join("a")) == a);
        assert!(!a.contains(&sys::host_name()) && mac() == mac());
        std::fs::write(d.join("c"), "damaged").unwrap();
        assert_eq!(kept_name(&d.join("c")).len(), 32);
    }
    /// Many at once: never two at the same time, also where everybody finds a dead one at first.
    #[test]
    fn never_two() {
        let d = dir("many");
        let f = d.join("x");
        std::fs::write(&f, Who { pid: 999_999, ..Who::me("dead", "") }.value(&json!(0)).to_string()).unwrap();
        let inside = std::sync::atomic::AtomicI32::new(0);
        let turns = std::sync::atomic::AtomicU64::new(0);
        std::thread::scope(|s| {
            for k in 0..8 {
                let (f, inside, turns) = (&f, &inside, &turns);
                s.spawn(move || {
                    let me = Who::me(&format!("t{k}"), "");
                    let t0 = std::time::Instant::now();
                    let mut n = 0;
                    while n < 20 && t0.elapsed() < Duration::from_secs(60) {
                        if let Ok(Ok(c)) = take(f, &me, &json!(k)) {
                            assert_eq!(inside.fetch_add(1, std::sync::atomic::Ordering::SeqCst), 0, "two at the same time");
                            std::thread::sleep(Duration::from_micros(300));
                            // (and now and then one is left behind by somebody who died)
                            inside.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                            if n % 5 == 4 {
                                std::fs::write(&c.file, Who { pid: 999_999, ..Who::me("dead", "") }.value(&json!(0)).to_string()).unwrap();
                                std::mem::forget(c)
                            } else {
                                drop(c)
                            }
                            n += 1;
                            turns.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        } else {
                            std::thread::sleep(Duration::from_micros(200))
                        }
                    }
                });
            }
        });
        assert_eq!(turns.load(std::sync::atomic::Ordering::Relaxed), 160);
    }
}
