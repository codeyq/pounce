//! What tells apart the files that one name stands for, one after the other. Everything that keeps something of a file keeps it under this; nobody
//! asks the disk in a way of his own.
use crate::{Decode, Fault, MediaError, MediaInfo};
use parking_lot::Mutex;
use pn_base::numbered::Numbered;
use pn_base::*;
use pn_model::{Members, Pictures};
use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A file as it is now: its number, its size, its time, and what its ends hold. (The time of its inode changes with every write, also with one that
/// puts the other time back: it says when the ends have to be read again.)
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Stamp {
    pub dev: u64,
    pub ino: u64,
    pub size: u64,
    pub mtime_ns: i64,
    /// As `MediaInfo::fingerprint`; 0 = not read.
    pub ends: u64,
}
impl Stamp {
    pub fn hash(&self) -> u64 {
        [self.ino, self.size, self.mtime_ns as u64, self.ends].iter().fold(0x7370, |h, v| hash64(&v.to_le_bytes(), h))
    }
}
/// What the folder says.
#[derive(Copy, Clone, PartialEq, Eq)]
struct Entry {
    dev: u64,
    ino: u64,
    size: u64,
    mtime: i64,
    ctime: i64,
}
impl Entry {
    fn of(m: &std::fs::Metadata) -> Entry {
        let ns = |s: i64, n: i64| s.wrapping_mul(1_000_000_000).wrapping_add(n);
        Entry { dev: m.dev(), ino: m.ino(), size: m.len(), mtime: ns(m.mtime(), m.mtime_nsec()), ctime: ns(m.ctime(), m.ctime_nsec()) }
    }
    fn stamp(&self, ends: u64) -> Stamp {
        Stamp { dev: self.dev, ino: self.ino, size: self.size, mtime_ns: self.mtime, ends }
    }
}
#[derive(Default)]
struct Known {
    /// What the folder said at the last look, and what the ends held then, if they were read.
    ends: HashMap<PathBuf, (Entry, Option<u64>)>,
    /// What was found in a file that is not the one that was imported, as it is read.
    probed: HashMap<(PathBuf, Decode), ((Stamp, u64), Probed)>,
    /// The other files of recordings, when they were seen first.
    rests: HashMap<PathBuf, u64>,
    /// The pictures of sequences, as they were looked at last.
    runs: HashMap<RunKey, Vec<Seen>>,
    /// Of those that do not say what was imported: what they were at the first look.
    first: HashMap<RunKey, Members>,
}
type Probed = Arc<std::result::Result<MediaInfo, String>>;
static KNOWN: Mutex<Option<Known>> = Mutex::new(None);
/// Files that are remembered.
const MANY: usize = 50_000;

fn entry(path: &Path) -> Result<Entry> {
    let m = std::fs::metadata(path).with_context(|| format!("cannot open {}", path.display()))?;
    ensure!(m.is_file(), "{} is not a file", path.display());
    Ok(Entry::of(&m))
}
/// The ends of a file, as they were when the folder said this of it; None = nobody has read them.
fn known(path: &Path, e: &Entry) -> Option<u64> {
    KNOWN.lock().as_ref()?.ends.get(path).filter(|k| k.0 == *e)?.1
}
/// None: the folder said something else at an earlier look. Else what the ends held, if they were read since. The first look is kept.
fn glanced(path: &Path, e: &Entry) -> Option<Option<u64>> {
    let mut g = KNOWN.lock();
    let k = g.get_or_insert_default();
    match k.ends.get(path) {
        Some(old) => (old.0 == *e).then_some(old.1),
        None => {
            keep(k, path, *e, None);
            Some(None)
        }
    }
}
fn keep(k: &mut Known, path: &Path, e: Entry, ends: Option<u64>) {
    if k.ends.len() >= MANY {
        k.ends.clear()
    }
    k.ends.insert(path.to_path_buf(), (e, ends));
}
/// One file as it is now. Its ends are read once for everything that the folder says of it.
pub fn alone(path: &Path) -> Result<Stamp> {
    let mut e = entry(path)?;
    for _ in 0..4 {
        if let Some(ends) = known(path, &e) {
            return Ok(e.stamp(ends));
        }
        let Ok(ends) = crate::fingerprint(path) else { break };
        // written to meanwhile: it is another one again
        let after = entry(path)?;
        if after == e {
            keep(KNOWN.lock().get_or_insert_default(), path, e, Some(ends));
            return Ok(e.stamp(ends));
        }
        e = after;
    }
    Ok(e.stamp(0))
}
/// The other files of a recording that begins with this one.
fn others(path: &Path) -> Vec<PathBuf> {
    let s = pn_demux::spans::spans(path);
    if s.several() { s.files().into_iter().filter(|p| p != path).collect() } else { vec![] }
}
/// A recording as it is now: the file, and the others that belong to it.
pub fn stamp(path: &Path) -> Result<Stamp> {
    let mut s = alone(path)?;
    for p in others(path) {
        let o = alone(&p)?;
        s.ino = hash64(&o.hash().to_le_bytes(), s.ino);
        s.size += o.size;
    }
    Ok(s)
}
/// The other files of a recording, beside what they were when they were seen first; 0: the same, or there are none. (No facts of them are saved.)
fn rest(path: &Path) -> u64 {
    let all = others(path);
    let now = all.iter().fold(all.len() as u64, |h, p| alone(p).map_or(h, |s| hash64(&s.hash().to_le_bytes(), hash64(p.as_os_str().as_encoded_bytes(), h))));
    let mut g = KNOWN.lock();
    let k = g.get_or_insert_default();
    match k.rests.get(path) {
        Some(first) if *first == now => 0,
        // (a recording of one file is not remembered)
        Some(_) => now | 1,
        None if all.is_empty() => 0,
        None => {
            k.rests.insert(path.to_path_buf(), now);
            0
        }
    }
}
/// What the folder says of a file, as a number; also the time of its inode, which changes with everything that is done to it.
pub fn mark(m: &std::fs::Metadata) -> u64 {
    let e = Entry::of(m);
    [e.ino, e.size, e.mtime as u64, e.ctime as u64].iter().fold(0x6d6b, |h, v| hash64(&v.to_le_bytes(), h)).max(1)
}
/// What lies under a path, beside what was imported from there.
#[derive(Clone, Debug, PartialEq)]
pub enum There {
    /// It cannot be told.
    Unknown,
    Imported,
    /// The same size and ends, and another time; the facts are those of the import.
    Touched(MediaInfo),
    Other(MediaInfo),
    /// Nothing that can be read, and why; the facts are those of the import, under the stamp of now.
    Broken(MediaInfo, String),
}
impl There {
    /// Not the recording that was imported, for all that is known.
    pub fn another(&self) -> bool {
        matches!(self, There::Other(_) | There::Broken(..))
    }
}
/// What lies under `path`, of which `was` was imported. Without `closely` the ends are read only where something was touched since they were.
/// `read` finds out what another recording is.
pub fn there(path: &Path, was: &MediaInfo, d: &Decode, closely: bool, read: &dyn Fn(&Path) -> Result<MediaInfo>) -> There {
    if was.file_size == 0 && was.mtime_ns == 0 && was.fingerprint == 0 {
        // it was never read
        return There::Unknown;
    }
    if let Pictures::Run { first, frames, .. } = was.pictures() {
        return there_run(path, was, d, (first, frames), closely, read);
    }
    let e = match std::fs::metadata(path) {
        Ok(m) if m.is_file() => Entry::of(&m),
        // a folder that is a recording, or what took the place of a file
        Ok(_) if was.file_size == 0 => return There::Unknown,
        Ok(m) => {
            let what = if m.is_dir() { "a folder" } else { "no file" };
            return There::Broken(MediaInfo { mtime_ns: 0, fingerprint: hash64(what.as_bytes(), m.ino()), file_size: 0, ..was.clone() }, format!("it is {what}"));
        }
        Err(_) => return There::Unknown,
    };
    let file = path;
    let size = was.file_size == 0 || e.size == was.file_size;
    let time = was.mtime_ns == 0 || e.mtime == was.mtime_ns;
    let rest = rest(path);
    // what was read at an earlier look counts as long as the folder says the same; a glance does not read what nobody touched
    if rest == 0 && size && time {
        match glanced(file, &e) {
            Some(Some(ends)) if was.fingerprint == 0 || ends == was.fingerprint => return There::Imported,
            Some(None) if !closely => return There::Imported,
            _ => {}
        }
    }
    let Ok(s) = alone(file) else { return There::Unknown };
    if rest == 0 && size && (was.fingerprint == 0 || s.ends == 0 || s.ends == was.fingerprint) {
        return if time { There::Imported } else { There::Touched(MediaInfo { mtime_ns: s.mtime_ns, ..was.clone() }) };
    }
    match &*found(path, d, (s, rest), read) {
        // (what was read may be newer than what the folder said before: the stamp is of what was looked at, and the next look finds it)
        Ok(i) => There::Other(MediaInfo { mtime_ns: s.mtime_ns, fingerprint: s.ends, file_size: s.size, others: rest, ..i.clone() }),
        Err(why) => There::Broken(MediaInfo { mtime_ns: s.mtime_ns, fingerprint: s.ends, file_size: s.size, others: rest, ..was.clone() }, why.clone()),
    }
}
/// Where something of a file that grows is remembered: "offset:length:hash".
const MARK: &str = "growing.mark";
/// As many bytes of one as it is told from another by, at least.
const KNOWN_BY: usize = 1 << 12;
/// What stands at a place of a file. Bytes that are all alike say nothing (room that a writer took before it needs it).
fn stands(path: &Path, at: u64, n: usize) -> Option<u64> {
    let d = pn_demux::Reader::open(path).ok()?.read_some(at, n);
    (d.len() == n && d.iter().any(|b| *b != d[0])).then(|| hash64(&d, at))
}
/// All that was there is there: the file is as long as it was, or longer, and has the same ends up to there.
fn begins(path: &Path, was: &MediaInfo) -> bool {
    let same = |r: pn_demux::Reader| r.len >= was.file_size && pn_base::content_id(was.file_size, |at, n| r.read_some(at, n)) == was.fingerprint;
    pn_demux::Reader::open(path).is_ok_and(same)
}
/// The middle of what is there: writers come back to the beginning (sizes, times), and what is at the end may not be whole. (Where there is room for more, farther
/// to the front: something has to stand there.)
pub fn mark_growing(path: &Path, i: &mut MediaInfo) {
    let n = (i.file_size / 4).min(1 << 16) as usize;
    let some = || (1..12).map(|k| i.file_size >> k).take_while(|at| *at >= n as u64).find_map(|at| stands(path, at, n).map(|h| (at, h)));
    match Some(()).filter(|_| begins(path, i)).and_then(|_| some()) {
        Some((at, h)) => drop(i.meta.insert(MARK.into(), format!("{at}:{n}:{h:x}"))),
        None => drop(i.meta.remove(MARK)),
    }
}
/// What a file holds by now that is written to and is no longer for it: the room was taken before. Read once for every time that the folder says something else.
pub fn filled(path: &Path, d: &Decode, read: &dyn Fn(&Path) -> Result<MediaInfo>) -> Option<MediaInfo> {
    let (s, rest) = (alone(path).ok()?, rest(path));
    let i = found(path, d, (s, rest), read);
    let i = i.as_ref().as_ref().ok()?;
    Some(MediaInfo { mtime_ns: s.mtime_ns, fingerprint: s.ends, file_size: s.size, others: rest, ..i.clone() })
}
pub fn went_on(path: &Path, was: &MediaInfo, now: &MediaInfo) -> bool {
    let kind = |i: &MediaInfo| (i.container.clone(), i.video.first().map(|v| (v.codec.clone(), v.coded_w, v.coded_h)));
    let frame = was.video.first().filter(|v| v.rate.fps() > 0.0).map_or(Time(FLICKS / 20), |v| v.rate.frame_dur());
    let other_time = was.start_tc.zip(now.start_tc).is_some_and(|(a, b)| a != b);
    if kind(was) != kind(now) || other_time || now.duration + frame < was.duration {
        return false;
    }
    // (too little says nothing: how files of a kind begin is known to everybody)
    if was.fingerprint == 0 || was.file_size < 4 * KNOWN_BY as u64 {
        return false;
    }
    if begins(path, was) {
        return true;
    }
    let said = was.meta.get(MARK).and_then(|m| {
        let mut p = m.split(':');
        Some((p.next()?.parse::<u64>().ok()?, p.next()?.parse::<usize>().ok()?, u64::from_str_radix(p.next()?, 16).ok()?))
    });
    said.is_some_and(|(at, n, h)| (KNOWN_BY..=1 << 16).contains(&n) && stands(path, at, n) == Some(h))
}
/// The facts of what lies there now, read once for what the folder says of it.
fn found(path: &Path, d: &Decode, s: (Stamp, u64), read: &dyn Fn(&Path) -> Result<MediaInfo>) -> Probed {
    let key = (path.to_path_buf(), *d);
    if let Some(p) = KNOWN.lock().as_ref().and_then(|k| k.probed.get(&key)).filter(|p| p.0 == s) {
        return p.1.clone();
    }
    let r: Probed = Arc::new(pn_gpu::autorelease(|| read(path)).map_err(|e| format!("{e:#}")));
    let mut g = KNOWN.lock();
    let k = g.get_or_insert_default();
    if k.probed.len() >= 1000 {
        k.probed.clear()
    }
    k.probed.insert(key, (s, r.clone()));
    r
}

// ------------------------------------------------------------------ image sequences
/// A picture of a sequence, as it was looked at last.
#[derive(Copy, Clone, Default)]
struct Seen {
    entry: Option<Entry>,
    /// As in `Members`; 0 = not read.
    one: u64,
    /// Of the picture, upright; zeros = not read.
    size: (u32, u32),
}
type RunKey = (PathBuf, i64, u32);
/// What the folder says of each, where a file lies.
fn entries(path: &Path, first: i64, frames: u32) -> Vec<Option<Entry>> {
    let Some(n) = Numbered::any(path) else { return vec![None; frames as usize] };
    let one = |k: i64| entry(&n.path(k)).ok();
    let all: Vec<i64> = (first..first + frames as i64).collect();
    side_by_side(&all, 256, |k| one(*k))
}
fn side_by_side<T: Sync, R: Send>(v: &[T], least: usize, f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let side = (v.len() / least).clamp(1, 8);
    if side == 1 {
        return v.iter().map(f).collect();
    }
    std::thread::scope(|s| {
        let parts: Vec<_> = v.chunks(v.len().div_ceil(side)).map(|p| s.spawn(|| p.iter().map(&f).collect::<Vec<R>>())).collect();
        parts.into_iter().flat_map(|p| p.join().unwrap_or_default()).collect()
    })
}
fn file_of(e: &Entry) -> u64 {
    hash64(&e.mtime.to_le_bytes(), e.size)
}
/// What a sequence is now, as far as the folder says it.
pub fn stamp_run(path: &Path, first: i64, frames: u32) -> Result<Stamp> {
    let v = entries(path, first, frames);
    let (mut h, mut there) = (hash64(&first.to_le_bytes(), frames as u64), 0);
    for e in &v {
        there += e.is_some() as u64;
        let e = e.map_or([0; 4], |e| [e.ino, e.size, e.mtime as u64, e.ctime as u64]);
        e.iter().for_each(|x| h = hash64(&x.to_le_bytes(), h));
    }
    if there == 0 {
        return Err(MediaError::new(Fault::Missing, format!("none of the {frames} pictures of {} is there", path.display())).into());
    }
    let dev = v.iter().flatten().fold(0, |d, e| d ^ e.dev.rotate_left(1));
    Ok(Stamp { dev, ino: h, size: there, mtime_ns: 0, ends: 0 })
}
/// What each picture of a sequence is now. Without `closely` those that are of the size and the time of `was`, and that nobody touched since a look at
/// them, are taken for what they were.
pub fn members(path: &Path, first: i64, frames: u32, was: Option<&Members>, closely: bool) -> Members {
    let key: RunKey = (path.to_path_buf(), first, frames);
    let v = entries(path, first, frames);
    let old: Vec<Seen> = KNOWN.lock().as_ref().and_then(|k| k.runs.get(&key)).cloned().unwrap_or_default();
    let n = Numbered::any(path);
    let all: Vec<(usize, Option<Entry>)> = v.into_iter().enumerate().collect();
    let seen: Vec<Seen> = side_by_side(&all, 32, |(i, e)| {
        let Some(e) = e else { return Seen::default() };
        let before = old.get(*i).copied().unwrap_or_default();
        if before.entry == Some(*e) && before.one != 0 {
            return before;
        }
        let one = was.and_then(|w| w.0.get(*i)).copied().unwrap_or(0);
        // the first look, or the same as at the last one
        let calm = before.entry.is_none_or(|x| x == *e);
        if calm && !closely && one as u32 == Members::one(Some(0), file_of(e)) as u32 && one != 0 {
            return Seen { entry: Some(*e), one: 0, ..Seen::default() };
        }
        let Some(p) = n.as_ref().map(|n| n.path(first + *i as i64)) else { return Seen::default() };
        let size = super::picture_size(&p);
        let read = size.is_some().then(|| crate::fingerprint(&p).ok()).flatten();
        Seen { entry: Some(*e), one: Members::one(read, file_of(e)), size: size.unwrap_or_default() }
    });
    let out = seen.iter().enumerate().map(|(i, s)| match s {
        Seen { entry: None, .. } => 0,
        Seen { one: 0, .. } => was.and_then(|w| w.0.get(i)).copied().unwrap_or(0),
        s => s.one,
    });
    let out = Members(out.collect());
    let mut g = KNOWN.lock();
    let k = g.get_or_insert_default();
    if k.runs.len() >= 1000 {
        k.runs.clear();
        k.first.clear()
    }
    k.runs.insert(key, seen);
    out
}
/// The sizes of the pictures of a sequence, by their place, as far as they were looked at.
pub fn sizes(path: &Path, first: i64, frames: u32) -> Vec<(i64, (u32, u32))> {
    let g = KNOWN.lock();
    let Some(v) = g.as_ref().and_then(|k| k.runs.get(&(path.to_path_buf(), first, frames))) else { return vec![] };
    v.iter().enumerate().filter(|(_, s)| s.size.0 > 0).map(|(i, s)| (i as i64, s.size)).collect()
}
fn there_run(path: &Path, was: &MediaInfo, d: &Decode, (first, frames): (i64, u32), closely: bool, read: &dyn Fn(&Path) -> Result<MediaInfo>) -> There {
    // an item of before its pictures were remembered: what was there at the first look
    let own = was.members.0.len() == frames as usize;
    let key: RunKey = (path.to_path_buf(), first, frames);
    let base = if own { Some(was.members.clone()) } else { KNOWN.lock().as_ref().and_then(|k| k.first.get(&key)).cloned() };
    let now = members(path, first, frames, base.as_ref(), closely && own);
    if now.0.iter().all(|m| *m == 0) {
        return There::Unknown;
    }
    let base = base.unwrap_or_else(|| {
        // all of them were there, but for the holes that were counted
        let holes = was.meta.get("sequence.missing").and_then(|x| x.parse::<usize>().ok()).unwrap_or(0);
        let gone = now.0.iter().filter(|m| **m == 0).count();
        let b = Members(now.0.iter().map(|m| if *m == 0 && gone > holes { Members::LOST } else { *m }).collect());
        KNOWN.lock().get_or_insert_default().first.insert(key, b.clone());
        b
    });
    let pairs = || base.0.iter().zip(now.0.iter());
    if pairs().all(|(a, b)| a == b || *a == Members::LOST && *b != 0) {
        return There::Imported;
    }
    let same = pairs().all(|(a, b)| Members::same(*a, *b));
    if same {
        // (a time of its own for what the files say: one of them is written to while somebody has it open)
        let time = now.0.iter().fold(was.mtime_ns as u64, |h, m| hash64(&m.to_le_bytes(), h)) as i64;
        return There::Touched(MediaInfo { members: now, mtime_ns: time, ..was.clone() });
    }
    let stamp = Stamp { ino: now.0.iter().fold(0, |h, m| hash64(&m.to_le_bytes(), h)), ..Stamp::default() };
    match &*found(path, d, (stamp, 0), read) {
        // (a member that went on changing meanwhile is found at the next look)
        Ok(i) => There::Other(MediaInfo { members: now, ..i.clone() }),
        Err(why) => There::Broken(MediaInfo { members: now, ..was.clone() }, why.clone()),
    }
}
pub fn same_members(path: &Path, was: &MediaInfo) -> Option<bool> {
    let Pictures::Run { first, frames, .. } = was.pictures() else { return None };
    let now = members(path, first, frames, None, true);
    (was.members.0.len() == frames as usize).then(|| was.members.0.iter().zip(now.0.iter()).all(|(a, b)| Members::same(*a, *b)))
}
/// What was imported, or what was there at the first look.
pub fn remembered(path: &Path, was: &MediaInfo) -> Members {
    let Pictures::Run { first, frames, .. } = was.pictures() else { return Members::default() };
    if was.members.0.len() == frames as usize {
        return was.members.clone();
    }
    KNOWN.lock().as_ref().and_then(|k| k.first.get(&(path.to_path_buf(), first, frames))).cloned().unwrap_or_default()
}
/// These facts are those of the file that lies there now: what was made of it may be kept under its stamp.
pub fn still(path: &Path, info: &MediaInfo) -> bool {
    // (which picture a run begins with is not asked here: its pictures are told apart where they are read)
    if info.mtime_ns == 0 && info.file_size == 0 || info.container == "image_sequence" || !std::fs::metadata(path).is_ok_and(|m| m.is_file()) {
        return true;
    }
    if let Pictures::Run { first, frames, .. } = info.pictures() {
        return info.members.0.len() != frames as usize || members(path, first, frames, Some(&info.members), false) == info.members;
    }
    match std::fs::metadata(path) {
        Ok(m) if m.is_file() => {}
        // it is gone: what was read of it was the one that was there
        _ => return true,
    }
    let Ok(s) = alone(path) else { return true };
    (info.file_size == 0 || s.size == info.file_size || !others(path).is_empty())
        && (info.mtime_ns == 0 || s.mtime_ns == info.mtime_ns)
        && (info.fingerprint == 0 || s.ends == 0 || s.ends == info.fingerprint)
        && rest(path) == info.others
}
