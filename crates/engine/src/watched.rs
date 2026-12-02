//! Folders that are watched (media-watch-folder): what is written into them from then on is imported, each file once, when it is whole: when it has stayed as it is for
//! a while, is there to the end that it says itself, nobody writes into it any more, and it can be read.
use crate::Engine;
use crate::import::{self, Watch};
use crate::lapse::Numbers;
use parking_lot::Mutex;
use pn_base::*;
use pn_model::Numbered;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::time::{Duration, Instant, SystemTime};

/// So long a file must have stayed as it is, when it says itself how long it is and is there to its end; one that says nothing rests longer. One of which something is
/// missing, or whose room was taken before all of it was written, is not whole and is not imported; a person can.
pub const REST: Duration = Duration::from_secs(2);
/// In halves of `REST`.
fn rests(p: &Path) -> Option<u32> {
    use std::os::macos::fs::MetadataExt;
    // (what takes less room on the disk than it is long has holes, unless the system keeps it compressed: UF_COMPRESSED)
    let holes = std::fs::metadata(p).is_ok_and(|m| m.st_flags() & 0x20 == 0 && m.st_blocks() * 512 + (1 << 13) < m.len());
    match pn_demux::whole::whole(p) {
        _ if holes => None,
        Some(false) => None,
        None => Some(5),
        Some(true) => Some(2),
    }
}
/// A file of which something is missing is being written when it was written to not longer ago than this.
const LATELY: Duration = Duration::from_secs(600);
const EVERY: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub path: PathBuf,
    pub bin: Id,
    /// Proxies are rendered of what came.
    pub proxy: bool,
    /// The project that it is for (`Document::opened`).
    opened: u64,
}
#[derive(Clone, Debug)]
enum Seen {
    /// It was there before, or was imported; its number on the volume.
    Done(u64),
    /// `whole`: how long it has to rest, once it was asked (nothing: it is not whole).
    Grows { len: u64, changed: Option<SystemTime>, since: Instant, tried: bool, whole: Option<Option<u32>> },
}
/// A file whatever it is called: its volume, its number there, its length and when it was written to.
type Same = (u64, u64, u64, i64, i64);
fn same(p: &Path) -> Option<Same> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(p).ok()?;
    Some((m.dev(), m.ino(), m.len(), m.mtime(), m.mtime_nsec()))
}
fn number(p: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(p).map_or(0, |m| m.ino())
}
#[derive(Default)]
pub struct Watched {
    list: Mutex<Vec<(Folder, HashMap<PathBuf, Seen>)>>,
    /// What was imported or there before, by folder: under another name in it, it is no other recording.
    known: Mutex<HashMap<PathBuf, std::collections::HashSet<Same>>>,
    running: AtomicBool,
}
/// Recordings and pictures in a folder, with their sizes and when they were changed.
fn there(folder: &Path) -> Vec<(PathBuf, u64, Option<SystemTime>)> {
    let media = |p: &Path| {
        let e = file_ext(&p.to_string_lossy());
        [import::VIDEO_EXT, import::AUDIO_EXT, import::IMAGE_EXT].iter().any(|l| l.contains(&e.as_str()))
    };
    let (files, ..) = import::names(&[folder.to_string_lossy().into_owned()], &|| false);
    let one = |p: PathBuf| std::fs::metadata(&p).ok().filter(|m| m.is_file()).map(|m| (p, m.len(), m.modified().ok()));
    files.into_iter().map(|f| f.0).filter(|p| media(p)).filter_map(one).collect()
}
impl Watched {
    pub fn folders(&self) -> Vec<Folder> {
        self.list.lock().iter().map(|x| x.0.clone()).collect()
    }
    /// Watches a folder from now on: what is in it already is left, but what is still being written.
    pub fn begin(&self, opened: u64, path: &Path, bin: Id) {
        let now = Instant::now();
        let all = there(path);
        let young = |changed: Option<SystemTime>| changed.is_some_and(|t| t.elapsed().map_or(true, |e| e < LATELY));
        // (who writes is asked once for all of them; what nobody has open and nobody wrote to for a while is not being written)
        let written = sys::written_by_others(&all.iter().map(|f| f.0.clone()).collect::<Vec<_>>());
        let seen: HashMap<PathBuf, Seen> = all
            .into_iter()
            .map(|(p, len, changed)| {
                let comes = written.contains(&p) || young(changed) && pn_demux::whole::whole(&p) == Some(false);
                let is = if comes { Seen::Grows { len, changed, since: now, tried: false, whole: None } } else { Seen::Done(number(&p)) };
                (p, is)
            })
            .collect();
        // (what came while it was watched already is new)
        let again = self.list.lock().iter().any(|x| x.0.path == path);
        if !again {
            self.known.lock().insert(path.to_path_buf(), seen.iter().filter(|s| matches!(s.1, Seen::Done(_))).filter_map(|s| same(s.0)).collect());
        }
        let folder = Folder { path: path.to_path_buf(), bin, proxy: false, opened };
        let mut l = self.list.lock();
        match l.iter_mut().find(|x| x.0.path == folder.path) {
            // (what it waits for goes on being waited for, and whether proxies are made of it stays as it is)
            Some(x) => x.0 = Folder { proxy: x.0.proxy, ..folder },
            None => l.push((folder, seen)),
        }
    }
    /// Whether proxies are rendered of what comes; none is watched there: false.
    pub fn proxies(&self, path: &Path, on: bool) -> bool {
        let mut l = self.list.lock();
        let Some(x) = l.iter_mut().find(|x| x.0.path == path) else { return false };
        x.0.proxy = on;
        true
    }
    /// Watches it no more; none: none of them. How many were.
    pub fn end(&self, path: Option<&Path>) -> usize {
        let mut l = self.list.lock();
        let n = l.len();
        l.retain(|x| path.is_some_and(|p| x.0.path != p));
        n - l.len()
    }
    /// The files that are whole now and were not imported yet.
    pub fn look(&self, now: Instant, rest: Duration) -> Vec<(Folder, Vec<PathBuf>)> {
        let mut out = vec![];
        let known = self.known.lock();
        for (folder, seen) in self.list.lock().iter_mut() {
            let mut ready = vec![];
            let files = there(&folder.path);
            for (p, len, changed) in files {
                match seen.get_mut(&p) {
                    // (what lies under its name now may be another file: one that is written anew is the same)
                    Some(Seen::Done(ino)) if *ino == number(&p) => {}
                    Some(Seen::Grows { len: l, changed: c, since, tried, whole }) if (*l, *c) == (len, changed) => {
                        let for_ = now.saturating_duration_since(*since);
                        if len > 0 && !*tried && for_ >= rest {
                            // (asked once: what is in it is read for that)
                            if whole.get_or_insert_with(|| rests(&p)).is_some_and(|n| for_ * 2 >= rest * n) {
                                ready.push(p)
                            }
                        }
                    }
                    old => {
                        let here = old.is_none() && same(&p).is_some_and(|s| known.get(&folder.path).is_some_and(|k| k.contains(&s)));
                        let now = if here { Seen::Done(number(&p)) } else { Seen::Grows { len, changed, since: now, tried: false, whole: None } };
                        seen.insert(p, now);
                    }
                }
            }
            // (nobody writes into them: asked once for all of them)
            if !ready.is_empty() {
                let written = sys::written_by_others(&ready);
                ready.retain(|p| !written.contains(p));
            }
            for p in &ready {
                if let Some(Seen::Grows { tried, .. }) = seen.get_mut(p) {
                    *tried = true
                }
            }
            if !ready.is_empty() {
                out.push((folder.clone(), ready))
            }
        }
        out
    }
    fn done(&self, folder: &Path, p: &Path) {
        if let Some(x) = self.list.lock().iter_mut().find(|x| x.0.path == folder) {
            x.1.insert(p.to_path_buf(), Seen::Done(number(p)));
        }
        self.known.lock().entry(folder.to_path_buf()).or_default().extend(same(p));
    }
}
/// Imports what is whole now; what cannot be read is tried again when it has changed. What came.
pub fn poll(e: &Engine, now: Instant, rest: Duration) -> Vec<Id> {
    let mut came = vec![];
    for (folder, files) in e.watched.look(now, rest) {
        if e.doc.opened() != folder.opened {
            e.watched.end(Some(&folder.path));
            continue;
        }
        let paths: Vec<String> = files.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        let name = file_name(&folder.path.to_string_lossy()).to_string();
        let how = Numbers { runs: Numbered::Auto, rate: None, parts: false };
        let rep = match import::import_numbers(&e.doc, &paths, folder.bin, &[], &format!("Watch folder · {name}"), how, &Watch { opened: Some(folder.opened), ..Watch::none() }) {
            Ok(r) => r,
            Err(x) => {
                logw!("watched", "{}: {x:#}", folder.path.display());
                continue;
            }
        };
        let failed = |p: &str| rep.failed.iter().any(|f| f.0 == p);
        files.iter().zip(&paths).filter(|(_, s)| !failed(s)).for_each(|(p, _)| e.watched.done(&folder.path, p));
        if folder.proxy {
            let p = e.doc.snapshot();
            for m in rep.imported.iter().filter_map(|i| p.media.get(i)).filter(|m| m.info.has_video() && !m.info.is_still()) {
                if let Err(x) = crate::proxies::generate(&e.exporter, &p, m, pn_media::VideoCodec::Prores422Proxy, 720, false) {
                    logw!("watched", "{}: {x:#}", m.path);
                }
            }
        }
        came.extend(rep.imported);
    }
    came
}
/// Looks as long as folders are watched.
pub fn run(e: &Arc<Engine>) {
    if e.watched.running.swap(true, AcqRel) {
        return;
    }
    let weak = Arc::downgrade(e);
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(EVERY);
            let Some(e) = weak.upgrade() else { return };
            {
                let l = e.watched.list.lock();
                if l.is_empty() {
                    e.watched.running.store(false, Release);
                    return;
                }
            }
            pn_gpu::autorelease(|| poll(&e, Instant::now(), REST));
        }
    });
}
