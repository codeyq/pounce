//! What files are, as far as a picture depends on them (`pn_media::stamp`): where, how large, when they were last written, what their ends hold. A
//! file is asked about twice a second at most, as often as whoever decodes it looks (`FrameServer`, `LutStore`), and at once when somebody found
//! that it was replaced (`look_again`).
use parking_lot::Mutex;
use pn_base::hash64;
use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const LOOK: Duration = Duration::from_millis(500);
/// Whoever reads a file notices a new one within this time: a picture made sooner may hold the old one.
pub(super) const REST: Duration = Duration::from_millis(2500);
const MANY: usize = 20_000;

#[derive(Copy, Clone)]
pub(super) struct Seen {
    pub id: u64,
    /// It has been what it is for at least so long that nobody works with an older one.
    pub rested: bool,
}
struct Entry {
    id: u64,
    since: Instant,
    looked: Instant,
}
fn stamp(p: &Path) -> u64 {
    // a recording may consist of several files
    pn_media::others(p).iter().fold(one(p, true), |h, q| hash64(&one(q, true).to_le_bytes(), h))
}
fn one(p: &Path, ends: bool) -> u64 {
    let Ok(m) = std::fs::metadata(p) else { return 0 };
    // (a copy of a file is the same file here: the number is left out; a folder has no ends)
    let held = if ends && m.is_file() { pn_media::ends(p) } else { 0 };
    [m.len(), m.mtime() as u64, m.mtime_nsec() as u64, held]
        .iter()
        .fold(hash64(p.as_os_str().as_encoded_bytes(), 0x1d), |h, v| hash64(&v.to_le_bytes(), h))
}
/// Files whose picture is another one all the time (a live input): what they are is said by who has them, and they never rest.
static LIVE: Mutex<Vec<(PathBuf, u64)>> = Mutex::new(Vec::new());
static ANY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// `picture`: the number of the picture that it has now; None: it is a file again.
pub(crate) fn live(p: &Path, picture: Option<u64>) {
    let mut l = LIVE.lock();
    l.retain(|x| x.0 != p);
    if let Some(n) = picture {
        l.push((p.to_path_buf(), hash64(&n.to_le_bytes(), 0x11fe)))
    }
    ANY.store(!l.is_empty(), std::sync::atomic::Ordering::Release)
}
#[derive(Default)]
pub(super) struct Files(Mutex<HashMap<PathBuf, Entry>>);
impl Files {
    pub fn global() -> &'static Files {
        static F: OnceLock<Files> = OnceLock::new();
        F.get_or_init(Files::default)
    }
    /// `fresh`: what it is right now, whenever somebody looked last.
    pub fn see(&self, p: &Path, fresh: bool) -> Seen {
        if ANY.load(std::sync::atomic::Ordering::Acquire)
            && let Some(id) = LIVE.lock().iter().find(|x| x.0 == p).map(|x| x.1)
        {
            return Seen { id, rested: false };
        }
        self.see_at(p, Instant::now(), fresh, stamp)
    }
    /// These files are asked about with the next picture.
    pub fn again<'a>(&self, paths: impl Iterator<Item = &'a Path>) {
        let mut g = self.0.lock();
        let Some(long) = Instant::now().checked_sub(LOOK * 2) else { return };
        for p in paths {
            if let Some(e) = g.get_mut(p) {
                e.looked = long
            }
        }
    }
    fn see_at(&self, p: &Path, now: Instant, fresh: bool, stamp: impl Fn(&Path) -> u64) -> Seen {
        if let Some(e) = self.0.lock().get(p).filter(|e| !fresh && now.saturating_duration_since(e.looked) < LOOK) {
            return Seen { id: e.id, rested: now.saturating_duration_since(e.since) >= REST };
        }
        // a disk may take its time: nobody else waits for it
        let id = stamp(p);
        let mut g = self.0.lock();
        if g.len() > MANY {
            g.clear()
        }
        let e = g.entry(p.to_path_buf()).or_insert(Entry { id, since: now, looked: now });
        if e.id != id {
            (e.id, e.since) = (id, now)
        }
        e.looked = now;
        Seen { id, rested: now.saturating_duration_since(e.since) >= REST }
    }
}
/// A run of numbered pictures (a film of a sensor, a time-lapse of photos, plates of effects): each picture is a file of its own, which may be painted over
/// by itself. What is made of one is named by that file.
pub(super) fn of_run(m: &pn_model::MediaItem) -> bool {
    m.info.container == "image_sequence"
}
/// The file of the frame so many frames after the one at a time of the medium. The folder is asked about as often as a file is.
pub(super) fn frame(m: &pn_model::MediaItem, t: pn_base::Time, step: i32) -> Option<PathBuf> {
    type Kept = Vec<(String, Instant, std::sync::Arc<Vec<PathBuf>>)>;
    static KEPT: Mutex<Kept> = Mutex::new(Vec::new());
    if !of_run(m) {
        return None;
    }
    let key = format!("{} {:?}", m.path, m.pictures());
    let have = KEPT.lock().iter().find(|x| x.0 == key && x.1.elapsed() < LOOK).map(|x| x.2.clone());
    let all = have.unwrap_or_else(|| {
        let all = crate::comp::crypto::pictures(m);
        let mut g = KEPT.lock();
        g.retain(|x| x.0 != key);
        if g.len() >= 16 {
            g.remove(0);
        }
        g.push((key, Instant::now(), all.clone()));
        all
    });
    let i = m.info.video.first()?.rate.to_frame(t) + step as i64;
    all.get(i.clamp(0, all.len().checked_sub(1)? as i64) as usize).cloned()
}
/// Fonts that can be found: letters of a title may come from any of them.
pub(super) fn fonts(fresh: bool) -> Seen {
    struct Fonts {
        tops: u64,
        id: u64,
        since: Instant,
        looked: Instant,
        listed: Instant,
    }
    static F: Mutex<Option<Fonts>> = Mutex::new(None);
    let now = Instant::now();
    let mut g = F.lock();
    let seen = |f: &Fonts| Seen { id: f.id, rested: now.saturating_duration_since(f.since) >= REST };
    if let Some(f) = g.as_ref().filter(|f| !fresh && now.saturating_duration_since(f.looked) < LOOK * 4) {
        return seen(f);
    }
    let places = [pn_base::home_dir().join("Library/Fonts"), "/Library/Fonts".into(), "/Network/Library/Fonts".into()];
    let tops = places.iter().fold(0u64, |h, p| hash64(&stamp(p).to_le_bytes(), h));
    // a folder changes its date when a file comes or goes; one that is written again in place is found by its own, once a minute
    if let Some(f) = g.as_mut().filter(|f| f.tops == tops && now.saturating_duration_since(f.listed) < Duration::from_secs(60)) {
        f.looked = now;
        return seen(f);
    }
    let mut all: Vec<u64> = vec![];
    places.iter().for_each(|p| list(p, 4, &mut all));
    all.sort_unstable();
    let id = all.iter().fold(tops, |h, v| hash64(&v.to_le_bytes(), h));
    let since = g.as_ref().filter(|o| o.id == id).map_or(now, |o| o.since);
    let f = Fonts { tops, id, since, looked: now, listed: now };
    let s = seen(&f);
    *g = Some(f);
    s
}
fn list(dir: &Path, depth: u32, out: &mut Vec<u64>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if depth > 0 && e.file_type().is_ok_and(|t| t.is_dir()) { list(&p, depth - 1, out) } else { out.push(one(&p, false)) }
    }
}
/// The code that makes pictures: this program, the system with its decoders and shader compiler, the graphics processor.
pub(super) fn machine() -> [u64; 2] {
    static M: OnceLock<[u64; 2]> = OnceLock::new();
    *M.get_or_init(|| {
        let program = std::env::current_exe().ok().and_then(|p| code(&p)).unwrap_or_else(|| pn_base::sys::boot_id().into_bytes());
        let system = std::fs::read("/System/Library/CoreServices/SystemVersion.plist").unwrap_or_default();
        let gpu = pn_gpu::gpu().name();
        let all = [b"pounce picture 1".as_slice(), &program, &system, gpu.as_bytes()].iter().fold(vec![], |mut v, x| {
            v.extend((x.len() as u64).to_le_bytes());
            v.extend_from_slice(x);
            v
        });
        [hash64(&all, 1), hash64(&all, 2)]
    })
}
/// The mark the linker leaves in a program: another program has another one. Without it, all of the program.
fn code(exe: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut head = vec![0u8; 64 << 10];
    let n = std::fs::File::open(exe).ok()?.read(&mut head).ok()?;
    head.truncate(n);
    uuid(&head)
        .map(|u| u.to_vec())
        .or_else(|| std::fs::read(exe).ok().map(|b| [hash64(&b, 1), hash64(&b, 2)].iter().flat_map(|v| v.to_le_bytes()).collect()))
}
fn uuid(head: &[u8]) -> Option<[u8; 16]> {
    let word = |at: usize| head.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    if word(0)? != 0xfeed_facf {
        return None;
    }
    let mut at = 32usize;
    for _ in 0..word(16)?.min(4096) {
        let (kind, len) = (word(at)?, word(at + 4)? as usize);
        if kind == 0x1b {
            return head.get(at + 8..at + 24)?.try_into().ok();
        }
        at = at.checked_add(len.max(8))?;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_file_is_what_it_is_until_it_has_rested() {
        let f = Files::default();
        let (p, t) = (Path::new("/a/b"), Instant::now());
        let at = |ms: u64| t + Duration::from_millis(ms);
        assert!(!f.see_at(p, at(0), false, |_| 1).rested);
        // not asked again so soon, unless it has to be known
        assert_eq!(f.see_at(p, at(400), false, |_| 2).id, 1);
        assert_eq!(f.see_at(p, at(600), false, |_| 2).id, 2);
        assert!(!f.see_at(p, at(2900), false, |_| 2).rested, "since it became the other file");
        assert!(f.see_at(p, at(3200), false, |_| 2).rested);
        assert!(!f.see_at(p, at(3300), true, |_| 3).rested);
    }
    #[test]
    fn this_program_has_a_mark() {
        let exe = std::env::current_exe().unwrap();
        let mut head = vec![0u8; 64 << 10];
        std::io::Read::read(&mut std::fs::File::open(&exe).unwrap(), &mut head).unwrap();
        assert!(uuid(&head).is_some_and(|u| u != [0; 16]));
        assert_eq!(uuid(b"#!/bin/sh"), None);
        assert_eq!(code(Path::new("/bin/sh")).map(|c| c.len()), Some(16));
        assert_ne!(machine(), [0; 2]);
        assert_eq!(fonts(false).id, fonts(true).id);
    }
}
