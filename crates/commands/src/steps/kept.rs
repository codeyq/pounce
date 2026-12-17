//! The files that the history of a film lies in, in the folder of what is kept of it. The one that is written now is called `steps`. What cannot be read of it, or is the history of another
//! state than the one that was opened, is not written over: it is put aside under a name of its own (`steps-…`), and comes back when its place in the history is found again (by a version that
//! knows better, when the film is what it was then). A second session of Pounce that has the same film open writes one of its own as well: the lines of two are no history.
use super::*;
use std::fs::{File, TryLockError};
use std::io::Read;
use std::os::unix::fs::MetadataExt;

/// So many stay that are put aside, the newest ones.
const ASIDE: usize = 8;
pub(super) const NAME: &str = "steps";

/// Which file it is, and how long: what it was when it was read or written here.
pub(super) type Left = (u64, u64);
pub(super) fn left(f: &Path) -> Option<Left> {
    std::fs::metadata(f).ok().map(|m| (m.ino(), m.len()))
}
fn ours(f: &Path) -> bool {
    let own = |n: &str| n.strip_prefix(NAME).and_then(|n| n.strip_prefix('-')).is_some_and(|n| n.len() == 16 && n.bytes().all(|c| c.is_ascii_hexdigit()));
    f.file_name().and_then(|n| n.to_str()).is_some_and(|n| n == NAME || own(n))
}
/// All of them in a folder, `steps` first, then the newest ones first.
pub(crate) fn all(home: &Path) -> Vec<PathBuf> {
    let mut v: Vec<(bool, std::time::SystemTime, PathBuf)> = std::fs::read_dir(home)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|f| ours(f))
        .map(|f| (!f.ends_with(NAME), std::fs::metadata(&f).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), f))
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
    v.into_iter().map(|x| x.2).collect()
}
/// A name that no other has.
pub(super) fn another(home: &Path) -> PathBuf {
    home.join(format!("{NAME}-{}", &new_uuid()[..16]))
}
/// It is there under a name of its own from now on, and the place is free.
pub(super) fn aside(f: &Path) -> Result<PathBuf> {
    let to = another(f.parent().context("no folder")?);
    sys::rename_new(f, &to)?;
    Ok(to)
}
/// Of those that are put aside the newest ones stay, and `now` in any case.
pub(super) fn few(now: &Path) {
    let Some(home) = now.parent() else { return };
    for f in all(home).iter().filter(|f| !f.ends_with(NAME) && *f != now).skip(ASIDE) {
        let _ = std::fs::remove_file(f);
    }
}
/// None of it stays (the film is locked with a key: its history is in no file).
pub(crate) fn forget(home: &Path) -> Vec<PathBuf> {
    let gone = |f: &PathBuf| std::fs::remove_file(f).is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound);
    all(home).into_iter().filter(gone).collect()
}
/// Nobody else writes in it as long as this is held; None: somebody does, or it is not what it was when it was left.
pub(super) fn turn(f: &Path, was: Option<Left>) -> Option<File> {
    let file = std::fs::File::open(f).ok()?;
    match file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return None,
        // (a disk that knows no locks)
        Err(TryLockError::Error(_)) => {}
    }
    (left(f) == was && was.is_some()).then_some(file)
}
/// One of them as it was read.
pub(super) struct Kept {
    pub left: Option<Left>,
    /// Each a step; Null where one cannot be read.
    pub lines: Vec<Line>,
    /// Jobs that came by no step.
    pub came: Vec<Came>,
    /// How many lines it has.
    pub count: usize,
    /// Every line could be read. (One that was being written when the process died ends the file, and is none: the file is written anew with the next step, nothing is put behind it.)
    pub whole: bool,
    /// The last of them is the film, which goes on from the one before: nobody has written it.
    pub ahead: bool,
}
#[derive(Default)]
pub(super) struct Line {
    pub v: Value,
    /// How many jobs had come when it was written.
    pub had: usize,
}
impl Line {
    fn number(&self, k: &str) -> Option<u64> {
        self.v.get(k)?.as_u64()
    }
    pub fn mark(&self) -> Mark {
        match (self.number("v"), self.number("k")) {
            (Some(v), _) => Mark::Is(v),
            (_, Some(k)) => Mark::Text(k),
            _ => Mark::Unsaid,
        }
    }
    /// This version wrote it.
    pub fn of_now(&self) -> bool {
        self.v["by"] == VERSION
    }
}
/// What a line says its state is known by.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) enum Mark {
    /// `Known`.
    Is(u64),
    /// As Pounce 0.19.0 knew it, by its text (`older`).
    Text(u64),
    /// Versions before say what the film is that the last one leads to, and nobody has ever asked the others.
    Unsaid,
}
/// The bytes of one, and which file it was. Err: there is one that cannot be read.
pub(super) fn bytes(f: &Path) -> std::io::Result<Option<(Vec<u8>, Left)>> {
    let mut file = match std::fs::File::open(f) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        f => f?,
    };
    let ino = file.metadata()?.ino();
    let mut b = vec![];
    file.read_to_end(&mut b)?;
    let n = b.len() as u64;
    Ok(Some((b, (ino, n))))
}
/// It has no line for that state, which can be told of its text: none that this version wrote.
pub(super) fn lacks(b: &[u8], all: u64) -> bool {
    let s = String::from_utf8_lossy(b);
    let head = s.lines().next().and_then(|l| l.split_once("\"full\":")).map_or("", |x| x.0);
    head.contains(&format!("\"by\":{}", json!(VERSION))) && !s.contains(&format!("\"v\":{all},"))
}
impl Kept {
    pub fn of(b: &[u8], left: Left) -> Kept {
        let mut k = Kept { left: Some(left), lines: vec![], came: vec![], count: 0, whole: b.ends_with(b"\n"), ahead: false };
        let all: Vec<&[u8]> = b.split(|c| *c == b'\n').filter(|l| !l.is_empty()).collect();
        for (i, l) in all.iter().enumerate() {
            let v = serde_json::from_slice::<Value>(l).or_else(|_| serde_json::from_str(&String::from_utf8_lossy(l))).ok().filter(Value::is_object);
            let Some(mut v) = v else {
                // (the end of one that was being written is nothing; another one was a step, as like as not)
                if i + 1 < all.len() || b.ends_with(b"\n") {
                    k.lines.push(Line { v: Value::Null, had: k.came.len() })
                }
                k.whole = false;
                continue;
            };
            k.count += 1;
            if let Some(n) = v["cut"].as_u64() {
                k.lines.truncate(n as usize);
                continue;
            }
            if v.get("came").is_some() {
                match serde_json::from_value(v["came"].take()) {
                    Ok(c) => k.came.push(c),
                    Err(_) => k.whole = false,
                }
                continue;
            }
            k.lines.push(Line { v, had: k.came.len() })
        }
        k
    }
}
