//! Kept pictures on disk: one file per picture, named by its key, so that what is there is either the picture or nothing. Files are written beside
//! their place and renamed when complete, carry checksums, and are read by nobody who has not checked them; a file that is not what it says is
//! removed and the picture is made again. Several processes share one folder: the same key is the same picture, whoever wrote it.
//!
//! The folder has a size. What was used longest ago goes first, and the volume always keeps room for other things.
use super::pack::Packed;
use parking_lot::Mutex;
use pn_base::*;
use pn_gpu::Queue;
use pn_render::identity::Key;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAGIC: &[u8; 8] = b"PNPIC\0\0\x01";
const HEAD: usize = 64;
const EXT: &str = "pnpic";
/// Partial files that are this old belong to nobody any more.
const STRANGE: Duration = Duration::from_secs(3600);

/// The folder of a picture.
fn top_of(k: &Key) -> u8 {
    (k.0[0] >> 56) as u8
}
/// A partial file of ours: ".<32 hex digits>.pnpic.part-…".
fn left_behind(p: &Path) -> bool {
    let n = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let key = n.strip_prefix('.').and_then(|n| n.split_once(&format!(".{EXT}.part-"))).map(|x| x.0);
    key.is_some_and(|k| Key::parse(k).is_some())
}
fn now() -> u32 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as u32)
}
/// A picture as bytes: what files hold. Nothing here needs a GPU.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Raw<'a> {
    pub w: u32,
    pub h: u32,
    /// Last bits of its halves that are left out.
    pub shift: u32,
    pub parts: [&'a [u8]; 3],
}
/// Packed picture as a file.
pub fn encode(key: Key, p: &Packed) -> Vec<u8> {
    let [a, b, c] = p.parts();
    encode_raw(key, &Raw { w: p.w, h: p.h, shift: p.shift, parts: [&a, &b, &c] })
}
pub fn encode_raw(key: Key, p: &Raw) -> Vec<u8> {
    let parts = p.parts;
    let mut v = vec![0u8; HEAD];
    v.reserve(parts.iter().map(|b| b.len()).sum());
    parts.iter().for_each(|b| v.extend_from_slice(b));
    let mut put = |at: usize, b: &[u8]| v[at..at + b.len()].copy_from_slice(b);
    put(0, MAGIC);
    put(8, &key.0[0].to_le_bytes());
    put(16, &key.0[1].to_le_bytes());
    put(24, &p.w.to_le_bytes());
    put(28, &p.h.to_le_bytes());
    for (i, b) in parts.iter().enumerate() {
        put(32 + i * 4, &(b.len() as u32).to_le_bytes());
    }
    put(44, &p.shift.to_le_bytes());
    let body = hash64(&v[HEAD..], 0x70);
    v[48..56].copy_from_slice(&body.to_le_bytes());
    let head = hash64(&v[..56], 0x71);
    v[56..64].copy_from_slice(&head.to_le_bytes());
    v
}
/// The picture of a file, if the file is whole and this picture.
pub fn decode(key: Key, v: &[u8], q: &Queue) -> Result<Packed> {
    let r = whole(key, v)?;
    Packed::from_parts(q, r.w, r.h, r.shift, r.parts[0], r.parts[1], r.parts[2])
}
/// The bytes of a file, if the file is whole and this picture.
pub fn whole(key: Key, v: &[u8]) -> Result<Raw<'_>> {
    ensure!(v.len() >= HEAD && &v[..8] == MAGIC, "not a kept picture");
    let u32at = |at: usize| u32::from_le_bytes([v[at], v[at + 1], v[at + 2], v[at + 3]]);
    let u64at = |at: usize| u64::from_le_bytes([v[at], v[at + 1], v[at + 2], v[at + 3], v[at + 4], v[at + 5], v[at + 6], v[at + 7]]);
    ensure!(u64at(56) == hash64(&v[..56], 0x71), "its head is damaged");
    ensure!(Key([u64at(8), u64at(16)]) == key, "another picture");
    let lens = [32, 36, 40].map(|at| u32at(at) as usize);
    ensure!(lens.iter().sum::<usize>() == v.len() - HEAD, "cut short");
    ensure!(u64at(48) == hash64(&v[HEAD..], 0x70), "damaged");
    let (a, rest) = v[HEAD..].split_at(lens[0]);
    let (b, c) = rest.split_at(lens[1]);
    Ok(Raw { w: u32at(24), h: u32at(28), shift: u32at(44), parts: [a, b, c] })
}
#[derive(Copy, Clone, Debug)]
struct Entry {
    bytes: u32,
    /// Seconds since 1970 when it was used last.
    used: u32,
}
/// Folders that were listed: their date then, and when that was.
type Listed = HashMap<u8, (SystemTime, SystemTime)>;
/// No volume counts dates more coarsely.
const TICK: Duration = Duration::from_secs(4);
#[derive(Default)]
struct Index {
    map: HashMap<Key, Entry>,
    bytes: u64,
    /// While the folder is looked at: what was written (or removed) since that began.
    meanwhile: Option<HashMap<Key, Option<Entry>>>,
}
impl Index {
    fn put(&mut self, k: Key, e: Entry) {
        if let Some(m) = &mut self.meanwhile {
            m.insert(k, Some(e));
        }
        self.bytes += e.bytes as u64;
        if let Some(o) = self.map.insert(k, e) {
            self.bytes -= o.bytes as u64
        }
    }
    fn take(&mut self, k: &Key) -> bool {
        if let Some(m) = &mut self.meanwhile {
            m.insert(*k, None);
        }
        let e = self.map.remove(k);
        self.bytes -= e.map_or(0, |e| e.bytes as u64);
        e.is_some()
    }
}
/// Why there is no room for another picture.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Full {
    /// Everything that is there is in use, and it is as large as it may be.
    Limit,
    /// The volume has to keep some room.
    Volume,
}
pub struct Store {
    dir: PathBuf,
    index: Mutex<Index>,
    /// One look at a time.
    listed: Mutex<Listed>,
    known: AtomicBool,
    limit: AtomicU64,
    /// Bytes of the volume that stay free.
    reserve: AtomicU64,
    /// Files that were not what they said.
    pub spoiled: AtomicU64,
    pub written: AtomicU64,
    pub evicted: AtomicU64,
}
/// Files of a folder of kept pictures, and how many bytes they are.
#[derive(Copy, Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Size {
    pub pictures: u64,
    pub bytes: u64,
}
impl Store {
    /// Nothing is read yet: `look` does.
    pub fn new(dir: PathBuf, limit: u64, reserve: u64) -> Store {
        Store {
            dir,
            index: Mutex::default(),
            listed: Mutex::default(),
            known: false.into(),
            limit: limit.into(),
            reserve: reserve.into(),
            spoiled: 0.into(),
            written: 0.into(),
            evicted: 0.into(),
        }
    }
    pub fn dir(&self) -> &Path {
        &self.dir
    }
    pub fn set_limit(&self, limit: u64, reserve: u64) {
        self.limit.store(limit, Relaxed);
        self.reserve.store(reserve, Relaxed)
    }
    pub fn limit(&self) -> u64 {
        self.limit.load(Relaxed)
    }
    fn path(&self, k: Key) -> PathBuf {
        let s = k.to_string();
        self.dir.join(&s[..2]).join(format!("{s}.{EXT}"))
    }
    /// What is in the folder now; also what other processes wrote or removed. True: they did. Whoever reads the index meanwhile finds what was
    /// there before, whoever changes it is not overruled; only folders that have changed are listed, so that it can be asked for at any time.
    pub fn look(&self) -> bool {
        let mut listed = self.listed.lock();
        self.index.lock().meanwhile = Some(HashMap::new());
        let mut found: HashMap<Key, Entry> = HashMap::new();
        let mut now_listed: Listed = HashMap::new();
        let mut again: HashSet<u8> = HashSet::new();
        // the folder may be one that a person chose: only what is named like a picture of ours, where ours are, is ever touched
        for d in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let n = d.file_name().to_string_lossy().into_owned();
            let hex = n.len() == 2 && n.bytes().all(|b| b.is_ascii_hexdigit());
            let Some(top) = u8::from_str_radix(&n, 16).ok().filter(|_| hex) else { continue };
            let Some(at) = d.metadata().ok().filter(|m| m.is_dir()).and_then(|m| m.modified().ok()) else { continue };
            // a folder changes its date when a file comes or goes. Some volumes count in seconds: a date is believed when it was old already
            let when = SystemTime::now();
            if let Some((was, seen)) = listed.get(&top).filter(|x| x.0 == at && x.1.duration_since(x.0).is_ok_and(|a| a > TICK)) {
                now_listed.insert(top, (*was, *seen));
                continue;
            }
            again.insert(top);
            now_listed.insert(top, (at, when));
            for e in std::fs::read_dir(d.path()).into_iter().flatten().flatten() {
                let (p, Ok(m)) = (e.path(), e.metadata()) else { continue };
                let at = m.modified().ok();
                let key = p.extension().is_some_and(|x| x == EXT).then(|| p.file_stem().and_then(|s| Key::parse(s.to_str()?))).flatten();
                match key {
                    Some(k) if top_of(&k) != top => {}
                    Some(k) => {
                        let used = at.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as u32);
                        found.insert(k, Entry { bytes: m.len().min(u32::MAX as u64) as u32, used });
                    }
                    // left behind by a writer that died; a younger one is being written
                    None if left_behind(&p) && at.and_then(|t| t.elapsed().ok()).is_some_and(|a| a > STRANGE) => {
                        drop(std::fs::remove_file(p))
                    }
                    None => {}
                }
            }
        }
        *listed = now_listed;
        let mut g = self.index.lock();
        let mine = g.meanwhile.take().unwrap_or_default();
        let mut x = Index::default();
        for (k, e) in found {
            x.put(k, Entry { used: e.used.max(g.map.get(&k).map_or(0, |o| o.used)), ..e })
        }
        // folders that are as they were; those that are not there any more hold nothing
        g.map.iter().filter(|(k, _)| listed.contains_key(&top_of(k)) && !again.contains(&top_of(k))).for_each(|(k, e)| x.put(*k, *e));
        // what was written and removed here meanwhile
        for (k, e) in &mine {
            match e {
                Some(e) => x.put(*k, *e),
                None => drop(x.take(k)),
            }
        }
        let others = |k: &Key| !mine.contains_key(k);
        let differs =
            x.map.keys().any(|k| others(k) && !g.map.contains_key(k)) || g.map.keys().any(|k| others(k) && !x.map.contains_key(k));
        *g = x;
        self.known.store(true, Release);
        differs
    }
    /// What is there: bytes, and when it was used last.
    pub(super) fn entries(&self) -> HashMap<Key, (u32, u32)> {
        self.index.lock().map.iter().map(|(k, e)| (*k, (e.bytes, e.used))).collect()
    }
    /// `look` has been there.
    pub fn known(&self) -> bool {
        self.known.load(Acquire)
    }
    pub fn size(&self) -> Size {
        let g = self.index.lock();
        Size { pictures: g.map.len() as u64, bytes: g.bytes }
    }
    pub fn has(&self, k: Key) -> bool {
        self.index.lock().map.contains_key(&k)
    }
    /// It is wanted: it goes after everything that is not.
    pub fn touch(&self, k: Key) -> bool {
        match self.index.lock().map.get_mut(&k) {
            Some(e) => {
                e.used = now();
                true
            }
            None => false,
        }
    }
    /// Reads and checks a picture. A file that is not what it says is removed.
    pub fn get(&self, k: Key, q: &Queue) -> Option<Packed> {
        self.read(k, |v| decode(k, v, q))
    }
    /// The same for what is made of its bytes.
    pub fn read<T>(&self, k: Key, make: impl FnOnce(&[u8]) -> Result<T>) -> Option<T> {
        let _p = perf::scope("cache.read");
        let path = self.path(k);
        let mut v = vec![];
        let read = std::fs::File::open(&path).and_then(|mut f| {
            v.reserve(f.metadata()?.len() as usize + 1);
            f.read_to_end(&mut v)?;
            // what was used lately survives; once an hour is often enough to say so
            if f.metadata()?.modified()?.elapsed().is_ok_and(|a| a > Duration::from_secs(3600)) {
                let _ = f.set_modified(SystemTime::now());
            }
            Ok(())
        });
        if let Err(e) = read {
            let gone = e.kind() == std::io::ErrorKind::NotFound;
            if gone {
                self.index.lock().take(&k);
            } else {
                logw!("cache", "{}: {e}", path.display())
            }
            return None;
        }
        match make(&v) {
            Ok(p) => {
                self.index.lock().put(k, Entry { bytes: v.len().min(u32::MAX as usize) as u32, used: now() });
                Some(p)
            }
            Err(e) => {
                logw!("cache", "{}: {e:#}; it is made again", path.display());
                self.spoiled.fetch_add(1, Relaxed);
                self.remove(k);
                None
            }
        }
    }
    /// It is there, not only known from before: another process may have removed it. For whoever would make it otherwise.
    pub fn there(&self, k: Key) -> bool {
        if !self.has(k) {
            return false;
        }
        let there = self.path(k).is_file();
        if !there {
            self.index.lock().take(&k);
        }
        there
    }
    pub fn remove(&self, k: Key) {
        // the file goes first: a look that begins between the two would find it still there and list it again, having seen nothing taken away
        let _ = std::fs::remove_file(self.path(k));
        #[cfg(test)]
        BETWEEN.with(|b| b.borrow().as_ref().map(|f| f(self)));
        self.index.lock().take(&k);
    }
    /// Makes room for `bytes` by removing what was not used since `since` (seconds since 1970).
    fn room(&self, bytes: u64, since: u32) -> Result<(), Full> {
        let (limit, reserve) = (self.limit.load(Relaxed), self.reserve.load(Relaxed));
        let free = || sys::free_space(&self.dir).unwrap_or(u64::MAX);
        let over = self.index.lock().bytes + bytes;
        let mut more = over.saturating_sub(limit);
        let short = (reserve + bytes).saturating_sub(free());
        if more == 0 && short == 0 {
            return Ok(());
        }
        let why = if short > more { Full::Volume } else { Full::Limit };
        // a twentieth more, so that not every picture looks for victims
        more = more.max(short) + (limit / 20).min(1 << 30);
        let mut old: Vec<(u32, Key, u32)> =
            self.index.lock().map.iter().filter(|(_, e)| e.used < since).map(|(k, e)| (e.used, *k, e.bytes)).collect();
        old.sort_unstable();
        let mut freed = 0;
        for (_, k, b) in old {
            if freed >= more {
                break;
            }
            self.remove(k);
            self.evicted.fetch_add(1, Relaxed);
            freed += b as u64;
        }
        match self.index.lock().bytes + bytes > limit || free() < reserve + bytes {
            true => Err(why),
            false => Ok(()),
        }
    }
    /// Keeps a picture. What was used since `since` is not given up for it.
    pub fn put(&self, k: Key, p: &Packed, since: u32) -> Result<Result<(), Full>> {
        let [a, b, c] = p.parts();
        self.put_raw(k, &Raw { w: p.w, h: p.h, shift: p.shift, parts: [&a, &b, &c] }, since)
    }
    pub fn put_raw(&self, k: Key, p: &Raw, since: u32) -> Result<Result<(), Full>> {
        let _p = perf::scope("cache.write");
        if self.has(k) && self.path(k).exists() {
            self.touch(k);
            return Ok(Ok(()));
        }
        let v = encode_raw(k, p);
        if let Err(full) = self.room(v.len() as u64, since) {
            return Ok(Err(full));
        }
        let path = self.path(k);
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).with_context(|| format!("cannot make {}", d.display()))?;
        }
        let o = Output::create(&path, Taken::Replace)?;
        if let Err(e) = o.write_all_at(&v, 0) {
            if e.kind() == std::io::ErrorKind::StorageFull {
                return Ok(Err(Full::Volume));
            }
            return Err(AnyError::from(e).context(format!("cannot write {}", path.display())));
        }
        // not flushed to the disk first: a picture that a power cut leaves half written does not pass its checksum, and is made again
        std::fs::rename(o.temporary(), &path).with_context(|| format!("cannot write {}", path.display()))?;
        drop(o);
        self.index.lock().put(k, Entry { bytes: v.len().min(u32::MAX as usize) as u32, used: now() });
        self.written.fetch_add(1, Relaxed);
        Ok(Ok(()))
    }
    /// Removes what was not used for `age`, or everything.
    pub fn clean(&self, age: Option<Duration>) -> Size {
        self.look();
        let before = age.map_or(u32::MAX, |a| now().saturating_sub(a.as_secs().min(u32::MAX as u64) as u32));
        let old: Vec<(Key, u32)> =
            self.index.lock().map.iter().filter(|(_, e)| e.used < before || age.is_none()).map(|(k, e)| (*k, e.bytes)).collect();
        let mut s = Size::default();
        for (k, b) in old {
            self.remove(k);
            s.pictures += 1;
            s.bytes += b as u64;
        }
        s
    }
    /// Removes these.
    pub fn forget(&self, keys: impl IntoIterator<Item = Key>) -> Size {
        let mut s = Size::default();
        for k in keys {
            let b = self.index.lock().map.get(&k).map(|e| e.bytes);
            if let Some(b) = b {
                s.pictures += 1;
                s.bytes += b as u64;
                self.remove(k);
            }
        }
        s
    }
}
/// Seconds since 1970, as `Store::put` counts.
pub fn clock() -> u32 {
    now()
}

/// What runs between the file going and the index forgetting it, in tests.
#[cfg(test)]
thread_local! {
    static BETWEEN: std::cell::RefCell<Option<Box<dyn Fn(&Store)>>> = const { std::cell::RefCell::new(None) };
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::pack::pack;
    use pn_gpu::{fmt, gpu};
    use std::sync::Arc;
    fn dir(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pn-cache-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }
    fn picture(v: f32) -> Packed {
        let q = &gpu().background;
        let px: Vec<u16> = (0..64 * 36 * 4).map(|i| half::f16::from_f32(v + (i % 97) as f32 * 0.003).to_bits()).collect();
        pack(q, &q.texture_from(64, 36, fmt::RGBA16F, bytemuck::cast_slice(&px))).unwrap()
    }
    fn k(n: u64) -> Key {
        Key([n.wrapping_mul(0x9e37_79b9_7f4a_7c15), n])
    }
    fn same(a: &Packed, b: &Packed) -> bool {
        a.parts() == b.parts() && (a.w, a.h) == (b.w, b.h)
    }
    fn raw() -> Raw<'static> {
        Raw { w: 16, h: 16, shift: 0, parts: [&[1; 64], &[2; 32], &[3; 4]] }
    }
    fn nth(n: u64) -> Key {
        Key([n.wrapping_mul(0x9e37_79b9_7f4a_7c15), n])
    }
    /// While the folder is looked at (the thread that renders does, a list, another window), nobody sees fewer pictures than there are.
    #[test]
    fn looking_hides_nothing() {
        let d = std::env::temp_dir().join(format!("pn-look-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let s = Store::new(d.clone(), 1 << 40, 0);
        for n in 0..300 {
            s.put_raw(nth(n), &raw(), 0).unwrap().unwrap();
        }
        let all = s.size();
        assert_eq!(all.pictures, 300);
        let quit = AtomicBool::new(false);
        let (mut reads, mut fewer) = (0u32, 0u32);
        std::thread::scope(|t| {
            for _ in 0..2 {
                t.spawn(|| {
                    while !quit.load(Acquire) {
                        s.look();
                    }
                });
            }
            for n in 0..20_000 {
                reads += 1;
                fewer += (s.size() != all || !s.has(nth(n % 300)) || s.entries().len() != 300) as u32;
            }
            quit.store(true, Release);
        });
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(fewer, 0, "of {reads} readings");
    }
    /// A look that comes between the file going and the index forgetting it does not list it again: the order of `remove`.
    #[test]
    fn a_look_in_the_middle_of_a_removal_does_not_bring_it_back() {
        let d = std::env::temp_dir().join(format!("pn-between-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let s = Store::new(d.clone(), 1 << 40, 0);
        s.put_raw(nth(1), &raw(), 0).unwrap().unwrap();
        s.look();
        BETWEEN.with(|b| *b.borrow_mut() = Some(Box::new(|s: &Store| drop(s.look()))));
        s.remove(nth(1));
        BETWEEN.with(|b| *b.borrow_mut() = None);
        assert!(!s.has(nth(1)) && !s.path(nth(1)).exists(), "it is listed again");
        s.look();
        assert!(!s.has(nth(1)), "and after another look");
        let _ = std::fs::remove_dir_all(&d);
    }
    /// What is removed while the folder is looked at does not come back, and what is written meanwhile is not lost.
    #[test]
    fn what_changes_while_it_looks() {
        let d = std::env::temp_dir().join(format!("pn-changes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let s = Store::new(d.clone(), 1 << 40, 0);
        for n in 0..400 {
            s.put_raw(nth(n), &raw(), 0).unwrap().unwrap();
        }
        for round in 0..40u64 {
            std::thread::scope(|t| {
                t.spawn(|| s.look());
                t.spawn(|| s.look());
                for n in 0..10 {
                    s.remove(nth(round * 10 + n));
                    s.put_raw(nth(1000 + round * 10 + n), &raw(), 0).unwrap().unwrap();
                }
            });
            for n in 0..10 {
                let (gone, new) = (nth(round * 10 + n), nth(1000 + round * 10 + n));
                assert!(!s.path(gone).exists() && !s.has(gone), "round {round}: {n} was removed and is listed again");
                assert!(s.path(new).exists() && s.has(new), "round {round}: {n} was written and is not listed");
            }
            assert_eq!(s.size().pictures, 400);
        }
        let there = s.size();
        s.look();
        assert_eq!(s.size(), there, "and the bytes are right");
        let _ = std::fs::remove_dir_all(&d);
    }
    /// Another process removes and writes: the next look sees that, and says that something has changed.
    #[test]
    fn what_others_did_is_seen() {
        let d = std::env::temp_dir().join(format!("pn-others-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (s, other) = (Store::new(d.clone(), 1 << 40, 0), Store::new(d.clone(), 1 << 40, 0));
        for n in 0..50 {
            s.put_raw(nth(n), &raw(), 0).unwrap().unwrap();
        }
        s.look();
        other.look();
        for n in 0..20 {
            other.remove(nth(n));
        }
        for n in 50..55 {
            other.put_raw(nth(n), &raw(), 0).unwrap().unwrap();
        }
        // asked for one, the file decides
        assert!(!s.there(nth(0)) && !s.has(nth(0)) && s.there(nth(30)));
        s.look();
        assert_eq!((s.size().pictures, s.has(nth(1)), s.has(nth(52))), (35, false, true));
        other.clean(None);
        s.look();
        assert_eq!(s.size(), Size::default());
        // a folder that is gone as a whole
        s.put_raw(nth(1), &raw(), 0).unwrap().unwrap();
        std::fs::remove_dir_all(&d).unwrap();
        s.look();
        assert_eq!(s.size(), Size::default());
    }
    /// The folder may be one that a person chose, with things of theirs in it: they stay, however old and whatever they are called.
    #[test]
    fn what_is_not_ours_stays() {
        let d = std::env::temp_dir().join(format!("pn-strange-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let long_ago = SystemTime::now() - Duration::from_secs(90 * 86_400);
        let key = "ab".to_string() + &"0".repeat(30);
        let theirs = [
            "ab/holiday.jpg",
            "ab/notes.pnpic",
            "ab/.hidden",
            "ab/.x.pnpic.part-1",
            "AB2/x.txt",
            "dj/mix.wav",
            "zz/ab.pnpic",
            "ab/00.part-9",
            "top.txt",
        ];
        let ours = [format!("ab/.{key}.pnpic.part-0-1-2")];
        for f in theirs.iter().map(|f| f.to_string()).chain(ours.iter().cloned()) {
            let p = d.join(&f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, b"x").unwrap();
            std::fs::File::options().write(true).open(&p).unwrap().set_modified(long_ago).unwrap();
        }
        // a folder of somebody else that is only named like one of ours is not followed
        let out = d.with_extension("out");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join(format!(".{key}.pnpic.part-9")), b"x").unwrap();
        std::fs::File::options().write(true).open(out.join(format!(".{key}.pnpic.part-9"))).unwrap().set_modified(long_ago).unwrap();
        std::os::unix::fs::symlink(&out, d.join("cd")).unwrap();
        let s = Store::new(d.clone(), 1 << 40, 0);
        s.look();
        s.clean(None);
        s.clean(Some(Duration::ZERO));
        for f in theirs {
            assert!(d.join(f).exists(), "{f} is not ours");
        }
        assert!(!d.join(&ours[0]).exists(), "what a writer left behind goes");
        assert!(out.join(format!(".{key}.pnpic.part-9")).exists());
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&out);
    }
    #[test]
    fn what_is_kept_comes_back() {
        let d = dir("back");
        let s = Store::new(d.clone(), 1 << 30, 0);
        let q = &gpu().background;
        assert!(s.get(k(1), q).is_none());
        let p = picture(0.3);
        s.put(k(1), &p, 0).unwrap().unwrap();
        assert!(same(&s.get(k(1), q).unwrap(), &p));
        assert!(s.get(k(2), q).is_none());
        // another process finds it
        let t = Store::new(d.clone(), 1 << 30, 0);
        assert!(!t.known() && t.size().pictures == 0);
        t.look();
        assert_eq!((t.size(), t.has(k(1))), (s.size(), true));
        assert!(same(&t.get(k(1), q).unwrap(), &p));
        // and removes it: the first one notices
        t.forget([k(1)]);
        assert!(s.has(k(1)) && s.get(k(1), q).is_none() && !s.has(k(1)));
        assert_eq!(s.size(), Size::default());
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn a_file_that_is_not_what_it_says_is_made_again() {
        let d = dir("spoiled");
        let s = Store::new(d.clone(), 1 << 30, 0);
        let q = &gpu().background;
        let p = picture(0.3);
        let whole = encode(k(1), &p);
        let path = s.path(k(1));
        let mut rng = 5u64;
        let mut bad: Vec<Vec<u8>> = vec![
            vec![],
            whole[..10].to_vec(),
            whole[..HEAD].to_vec(),
            whole[..whole.len() - 1].to_vec(),
            [&whole[..], &[0]].concat(),
            encode(k(2), &p),
            vec![0; whole.len()],
        ];
        // any bit
        for _ in 0..200 {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let mut v = whole.clone();
            let i = (rng >> 20) as usize % (v.len() * 8);
            v[i / 8] ^= 1 << (i % 8);
            bad.push(v);
        }
        for (i, v) in bad.iter().enumerate() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, v).unwrap();
            assert!(s.get(k(1), q).is_none(), "{i}");
            assert!(!path.exists(), "{i}: removed");
        }
        assert_eq!(s.spoiled.load(Relaxed), bad.len() as u64);
        s.put(k(1), &p, 0).unwrap().unwrap();
        assert!(same(&s.get(k(1), q).unwrap(), &p));
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn it_stays_within_its_size() {
        let d = dir("size");
        let p = picture(0.3);
        let one = encode(k(0), &p).len() as u64;
        let s = Store::new(d.clone(), one * 10, 0);
        for n in 0..10 {
            s.put(k(n), &p, u32::MAX).unwrap().unwrap();
            if let Some(e) = s.index.lock().map.get_mut(&k(n)) {
                e.used = 100 + n as u32
            }
        }
        // what was used longest ago goes
        s.touch(k(0));
        s.put(k(10), &p, u32::MAX).unwrap().unwrap();
        assert!(s.has(k(0)) && !s.has(k(1)) && s.has(k(10)) && s.size().bytes <= one * 10);
        // what is in use does not
        let before = s.size();
        assert_eq!(s.put(k(11), &p, 50).unwrap(), if before.bytes + one > one * 10 { Err(Full::Limit) } else { Ok(()) });
        while s.put(k(20 + s.size().pictures), &p, 50).unwrap().is_ok() {}
        assert!(s.size().bytes <= one * 10 && s.has(k(0)) && s.has(k(9)));
        // the volume keeps its room
        let free = sys::free_space(&d).unwrap();
        s.set_limit(u64::MAX / 2, free * 2);
        assert_eq!(s.put(k(99), &p, 0).unwrap(), Err(Full::Volume));
        let there = s.size();
        assert_eq!((s.clean(None), s.size()), (there, Size::default()));
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn a_full_disk_leaves_nothing_behind() {
        let d = dir("full");
        let s = Store::new(d.clone(), 1 << 30, 0);
        let p = picture(0.3);
        s.put(k(1), &p, 0).unwrap().unwrap();
        output::simulate_full(&d, Some(100));
        assert_eq!(s.put(k(2), &p, 0).unwrap(), Err(Full::Volume));
        output::simulate_full(&d, None);
        let names = |d: &Path| -> Vec<String> {
            std::fs::read_dir(d)
                .unwrap()
                .flatten()
                .flat_map(|e| std::fs::read_dir(e.path()).unwrap().flatten())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        };
        assert_eq!(names(&d).len(), 1, "{:?}", names(&d));
        assert!(s.get(k(1), &gpu().background).is_some() && !s.has(k(2)));
        s.put(k(2), &p, 0).unwrap().unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }
    /// Many threads with a store each, as processes have, write, read, remove and clean the same pictures.
    #[test]
    fn many_at_once() {
        let d = dir("many");
        let all: Vec<Packed> = (0..6).map(|i| picture(0.1 * i as f32)).collect();
        let all = Arc::new(all);
        let one = encode(k(0), &all[0]).len() as u64;
        std::thread::scope(|t| {
            for n in 0..6u64 {
                let (d, all) = (d.clone(), all.clone());
                t.spawn(move || {
                    let s = Store::new(d, one * 4, 0);
                    let mut r = n + 1;
                    for i in 0..120 {
                        r = r.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                        let m = (r >> 33) % 6;
                        match (r >> 40) % 8 {
                            0 => drop(s.look()),
                            1 => s.remove(k(m)),
                            2 if i % 40 == 0 => drop(s.clean(None)),
                            3 | 4 => drop(s.put(k(m), &all[m as usize], clock() + 10).unwrap()),
                            _ => {
                                if let Some(p) = s.get(k(m), &gpu().background) {
                                    assert!(same(&p, &all[m as usize]), "a picture under another key")
                                }
                            }
                        }
                    }
                    assert_eq!(s.spoiled.load(Relaxed), 0, "nobody sees half a file");
                });
            }
        });
        let _ = std::fs::remove_dir_all(&d);
    }
}
