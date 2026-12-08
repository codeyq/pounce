//! Disks, folders and files for the browser: volumes, camera cards, listings, what is in a file, whether media is still there. Every answer
//! comes from a cache that background threads fill, so the interface never waits for a disk or a server.
use crate::import::{self, AUDIO_EXT, IMAGE_EXT, VIDEO_EXT};
use crate::lazy::{Lazy, Wake};
use crate::walk::{Limits, Missed, walk, why};
use pn_base::*;
use pn_model::*;
use serde::Serialize;
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VolumeKind {
    Internal,
    External,
    Network,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Volume {
    pub path: String,
    pub name: String,
    pub kind: VolumeKind,
    pub total: u64,
    pub free: u64,
    pub read_only: bool,
    pub fs: String,
    /// Known camera folder structure on it.
    pub card: Option<Card>,
}
/// A folder structure that cameras write.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Card {
    /// "Sony XAVC", "DJI", "Nikon", "DCIM", ...
    pub system: &'static str,
    /// Folders that hold clips, below the root.
    pub clips: Vec<String>,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    Folder,
    Video,
    Audio,
    Image,
    Other,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Entry {
    pub path: Arc<str>,
    pub name: Arc<str>,
    pub kind: EntryKind,
    pub size: u64,
    /// Seconds since 1970.
    pub modified: i64,
    /// Changes with everything that is done to the file (`pn_media::mark`).
    #[serde(skip)]
    pub mark: i64,
}
impl Entry {
    pub fn is_media(&self) -> bool {
        matches!(self.kind, EntryKind::Video | EntryKind::Audio | EntryKind::Image)
    }
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Listing {
    pub entries: Vec<Entry>,
    /// Camera folder structure: its clips are listed without their folders.
    pub card: Option<Card>,
    pub error: String,
    /// Folders and files that could not be looked into, and why.
    pub missed: Vec<Missed>,
}
/// What is in a file, read without importing it.
#[derive(Clone, Debug, PartialEq)]
pub struct Info(pub Result<Arc<MediaItem>, String>);

pub struct Files {
    disks: Arc<parking_lot::RwLock<Arc<dyn crate::disks::Disks>>>,
    volumes: Lazy<(), Vec<Volume>>,
    lists: Lazy<(String, bool), Listing>,
    infos: Lazy<(String, i64), Info>,
    there: Lazy<String, bool>,
    missing: Lazy<Arc<Paths>, BTreeSet<Id>>,
    wake: Wake,
}
/// Media paths of a project, compared by identity.
pub struct Paths(pub Vec<Arc<pn_model::MediaItem>>);
impl PartialEq for Paths {
    fn eq(&self, o: &Paths) -> bool {
        std::ptr::eq(self, o)
    }
}
impl Eq for Paths {}
impl std::hash::Hash for Paths {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        (self as *const Paths as usize).hash(h)
    }
}
impl Default for Files {
    fn default() -> Files {
        let wake = Wake::default();
        let disks: Arc<parking_lot::RwLock<Arc<dyn crate::disks::Disks>>> = Arc::new(parking_lot::RwLock::new(Arc::new(crate::disks::System)));
        let of = disks.clone();
        Files {
            disks,
            volumes: Lazy::new("volumes", 1, Some(Duration::from_secs(3)), wake.clone(), move |_| {
                let d = of.read().clone();
                d.volumes()
            }),
            lists: Lazy::new("list", 2, Some(Duration::from_secs(2)), wake.clone(), |k: &(String, bool)| list(&k.0, k.1)),
            infos: Lazy::new("probe", 3, None, wake.clone(), |k: &(String, i64)| {
                // (the file itself, whatever it may be a part of)
                let f = Path::new(&k.0);
                let how = if pn_media::is_image(f) { pn_media::Pictures::One } else { pn_media::Pictures::Auto };
                Info(import::item_as(f, pn_model::Decode { pictures: how, ..Default::default() }).map(Arc::new).map_err(|e| format!("{e:#}")))
            }),
            there: Lazy::new("there", 1, Some(Duration::from_secs(5)), wake.clone(), |p: &String| Path::new(p).exists()),
            missing: Lazy::new("offline", 1, Some(Duration::from_secs(5)), wake.clone(), |p: &Arc<Paths>| {
                p.0.iter().filter(|m| !m.lies_there()).map(|m| m.id).collect()
            })
            .cap(4),
            wake,
        }
    }
}
impl Files {
    /// Called from a background thread when an answer changed.
    pub fn on_change(&self, f: impl Fn() + Send + Sync + 'static) {
        self.wake.set(f)
    }
    pub fn disks(&self) -> Arc<dyn crate::disks::Disks> {
        self.disks.read().clone()
    }
    /// Other volumes than those of this Mac (tests).
    pub fn set_disks(&self, d: Arc<dyn crate::disks::Disks>) {
        *self.disks.write() = d;
        self.volumes.expire(&());
    }
    pub fn volumes(&self) -> Option<Arc<Vec<Volume>>> {
        self.volumes.get(&())
    }
    /// Contents of a folder; `deep`: all media files below it instead.
    pub fn list(&self, dir: &str, deep: bool) -> Option<Arc<Listing>> {
        self.lists.get(&(dir.to_string(), deep))
    }
    pub fn refresh(&self, dir: &str) {
        self.lists.expire(&(dir.to_string(), false));
        self.lists.expire(&(dir.to_string(), true));
        self.volumes.expire(&());
    }
    /// Media facts of a file. `mark` tells versions of the file apart (`Entry::mark`).
    pub fn info(&self, path: &str, mark: i64) -> Option<Arc<Info>> {
        self.infos.get(&(path.to_string(), mark))
    }
    pub fn known_info(&self, path: &str, mark: i64) -> Option<Arc<Info>> {
        self.infos.peek(&(path.to_string(), mark))
    }
    /// Does this path exist? None = not known yet.
    pub fn exists(&self, path: &str) -> Option<bool> {
        self.there.get(&path.to_string()).map(|b| *b)
    }
    /// Media items whose file is not there; asked again every few seconds. Keep the same `Arc` while the project's media stay the same.
    pub fn missing(&self, p: &Arc<Paths>) -> Option<Arc<BTreeSet<Id>>> {
        self.missing.get(p)
    }
}
pub fn kind_of(name: &str) -> EntryKind {
    let e = file_ext(name);
    let e = e.as_str();
    if VIDEO_EXT.contains(&e) && !matches!(e, "lrf" | "lrv") {
        EntryKind::Video
    } else if AUDIO_EXT.contains(&e) {
        EntryKind::Audio
    } else if IMAGE_EXT.contains(&e) || import::PAGE_EXT.contains(&e) {
        EntryKind::Image
    } else {
        EntryKind::Other
    }
}
/// Bins beside each other as they are shown: those that were placed, then the others by name.
pub fn bins_in(p: &pn_model::Project, parent: pn_base::Id, smart: bool) -> Vec<&pn_model::Bin> {
    let mut v: Vec<&pn_model::Bin> = p.bins.iter().filter(|b| b.parent == parent && !b.trash && b.query.is_empty() != smart).collect();
    let place = |b: &pn_model::Bin| if b.order == 0 { u32::MAX } else { b.order };
    v.sort_by(|a, b| place(a).cmp(&place(b)).then_with(|| natural_cmp(&a.name, &b.name)));
    v
}
/// The same for every bin at once: by the bin they lie in, ordinary ones first.
pub fn bins_by_parent(p: &pn_model::Project) -> std::collections::HashMap<pn_base::Id, Vec<&pn_model::Bin>> {
    let mut m: std::collections::HashMap<pn_base::Id, Vec<&pn_model::Bin>> = Default::default();
    p.bins.iter().filter(|b| !b.trash).for_each(|b| m.entry(b.parent).or_default().push(b));
    let place = |b: &pn_model::Bin| (!b.query.is_empty(), if b.order == 0 { u32::MAX } else { b.order });
    m.values_mut().for_each(|v| v.sort_by(|a, b| place(a).cmp(&place(b)).then_with(|| natural_cmp(&a.name, &b.name))));
    m
}
/// "C2" before "C10", case ignored.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let num = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.peek().filter(|c| c.is_ascii_digit()) {
                        s.push(*c);
                        it.next();
                    }
                    let t = s.trim_start_matches('0').to_string();
                    (t.len(), t)
                };
                match num(&mut x).cmp(&num(&mut y)) {
                    Ordering::Equal => {}
                    o => return o,
                }
            }
            (Some(p), Some(q)) => match p.to_lowercase().cmp(q.to_lowercase()) {
                Ordering::Equal => {
                    x.next();
                    y.next();
                }
                o => return o,
            },
        }
    }
}
fn dirs(d: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(d) else { return vec![] };
    rd.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with('.')).collect()
}
/// The camera folder structure below `root`, if it has one.
pub fn card_of(root: &Path) -> Option<Card> {
    let has = |p: &str| root.join(p).is_dir();
    for (p, system) in [
        ("PRIVATE/M4ROOT/CLIP", "Sony XAVC"),
        ("M4ROOT/CLIP", "Sony XAVC"),
        ("XDROOT/Clip", "Sony XDCAM"),
        ("BPAV/CLPR", "Sony XDCAM EX"),
        ("PRIVATE/AVCHD/BDMV/STREAM", "AVCHD"),
        ("AVCHD/BDMV/STREAM", "AVCHD"),
        ("BDMV/STREAM", "AVCHD"),
        ("CONTENTS/CLIPS001", "Canon XF"),
        ("CONTENTS/VIDEO", "Panasonic P2"),
    ] {
        if has(p) {
            let mut clips = vec![p.to_string()];
            if p.starts_with("CONTENTS/CLIPS") {
                clips = dirs(&root.join("CONTENTS")).into_iter().filter(|d| d.starts_with("CLIPS")).map(|d| format!("CONTENTS/{d}")).collect();
                clips.sort();
            }
            // Sony cameras write stills beside the movies
            if has("DCIM") {
                clips.extend(dcim(root));
            }
            return Some(Card { system, clips });
        }
    }
    if !has("DCIM") {
        return None;
    }
    let clips = dcim(root);
    let any = |f: &dyn Fn(&str) -> bool| clips.iter().any(|c| f(&file_name(c).to_ascii_uppercase()));
    let system = if any(&|n| n.starts_with("DJI") || n.ends_with("MEDIA")) {
        "DJI"
    } else if any(&|n| n.contains("NCZ") || n.contains("NIKON") || n.contains("NZ_") || n.ends_with("NZ8") || n.ends_with("NZ9")) {
        "Nikon"
    } else if any(&|n| n.contains("GOPRO")) {
        "GoPro"
    } else if any(&|n| n.contains("CANON") || n.contains("EOS")) {
        "Canon"
    } else if any(&|n| n.contains("FUJI")) {
        "Fujifilm"
    } else if any(&|n| n.contains("PANA")) {
        "Panasonic"
    } else if any(&|n| n.contains("APPLE")) {
        "Apple"
    } else if any(&|n| n.contains("MSDCF")) {
        "Sony"
    } else if any(&|n| n.contains("LEICA")) {
        "Leica"
    } else {
        "DCIM"
    };
    Some(Card { system, clips })
}
fn dcim(root: &Path) -> Vec<String> {
    let mut v: Vec<String> = dirs(&root.join("DCIM")).into_iter().map(|d| format!("DCIM/{d}")).collect();
    v.sort_by(|a, b| natural_cmp(a, b));
    v
}
/// The kind of volume that holds a path, without touching it (a server that has gone away would hold us up). What cannot be told apart from a
/// disk that may be pulled out counts as one.
pub fn volume_of(path: &Path) -> VolumeKind {
    volume_among(path, &sys::mounts())
}
pub(crate) fn volume_among(path: &Path, all: &[sys::Mount]) -> VolumeKind {
    let m = all.iter().filter(|m| path.starts_with(&m.path)).max_by_key(|m| m.path.len());
    match m {
        Some(m) if !m.local => VolumeKind::Network,
        // the system's volume group
        Some(m) if m.path == "/" || m.path.starts_with("/System/Volumes/") => VolumeKind::Internal,
        _ => VolumeKind::External,
    }
}
pub fn volumes() -> Vec<Volume> {
    // the system volume is listed in /Volumes under its name as a link to /
    let root_name = std::fs::read_dir("/Volumes")
        .into_iter()
        .flatten()
        .flatten()
        .find(|e| std::fs::read_link(e.path()).is_ok_and(|t| t == Path::new("/")))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .unwrap_or_else(|| "Macintosh HD".into());
    let mut v: Vec<Volume> = sys::mounts()
        .into_iter()
        .filter(|m| m.visible && m.total > 0 && (m.path == "/" || m.path.starts_with("/Volumes/")))
        .map(|m| {
            let name = if m.path == "/" { root_name.clone() } else { file_name(&m.path).to_string() };
            let kind = if !m.local { VolumeKind::Network } else if m.path == "/" { VolumeKind::Internal } else { VolumeKind::External };
            let card = if kind == VolumeKind::External { card_of(Path::new(&m.path)) } else { None };
            Volume { path: m.path, name, kind, total: m.total, free: m.free, read_only: m.read_only && kind != VolumeKind::Internal, fs: m.fs, card }
        })
        .collect();
    v.sort_by(|a, b| a.kind.cmp(&b.kind).then(natural_cmp(&a.name, &b.name)));
    v
}
const MOST: usize = 50_000;
pub fn list(dir: &str, deep: bool) -> Listing {
    let root = Path::new(dir);
    let mut out = Listing { card: if deep { None } else { card_of(root) }, ..Default::default() };
    match &out.card {
        Some(c) => {
            // folders of the card that cannot be opened are part of what there is to say about it
            if root.join("DCIM").is_dir() {
                if let Err(e) = std::fs::read_dir(root.join("DCIM")) {
                    out.missed.push((root.join("DCIM").to_string_lossy().into_owned(), why(&e)));
                }
            }
            for d in c.clips.clone() {
                read(&root.join(d), &mut out, false);
            }
            out.entries.retain(Entry::is_media);
        }
        None if deep => {
            let w = walk(root, Limits { depth: 64, files: MOST }, &|p| !package(&p.to_string_lossy()), &|| false);
            out.missed = w.missed;
            for f in w.found {
                let name = f.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let kind = kind_of(&name);
                if matches!(kind, EntryKind::Video | EntryKind::Audio | EntryKind::Image) {
                    out.entries.push(Entry { path: f.path.to_string_lossy().into(), name: name.into(), kind, size: f.size, modified: secs(f.modified), mark: pn_media::mark(&f.path).unwrap_or(0) as i64 });
                }
            }
            if out.entries.is_empty() {
                if let Some((p, e)) = out.missed.first().filter(|m| m.0 == dir) {
                    let _ = p;
                    out.error = e.clone();
                }
            }
        }
        None => read(root, &mut out, true),
    }
    out.entries.sort_by(|a, b| (a.kind != EntryKind::Folder).cmp(&(b.kind != EntryKind::Folder)).then_with(|| natural_cmp(&a.name, &b.name)));
    out
}
/// Folders that are one document for people.
fn package(name: &str) -> bool {
    matches!(file_ext(name).as_str(), "app" | "bundle" | "photoslibrary" | "fcpbundle" | "framework" | "pounce" | "tvlibrary" | "musiclibrary")
}
fn secs(t: std::time::SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}
/// One folder. `alone`: its own error is the error of the listing.
fn read(d: &Path, out: &mut Listing, alone: bool) {
    let rd = match std::fs::read_dir(d) {
        Ok(r) => r,
        Err(e) if alone => {
            out.error = why(&e);
            return;
        }
        Err(e) => return out.missed.push((d.to_string_lossy().into_owned(), why(&e))),
    };
    for e in rd {
        let e = match e {
            Ok(e) => e,
            Err(e) => {
                out.missed.push((d.to_string_lossy().into_owned(), why(&e)));
                continue;
            }
        };
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if out.entries.len() >= MOST {
            out.missed.push((d.to_string_lossy().into_owned(), format!("there are more than {MOST} entries")));
            return;
        }
        let path = e.path();
        // links are followed
        let md = match std::fs::metadata(&path) {
            Ok(m) => m,
            Err(e) => {
                out.missed.push((path.to_string_lossy().into_owned(), why(&e)));
                continue;
            }
        };
        if md.is_dir() && package(&name) {
            continue;
        }
        let kind = if md.is_dir() { EntryKind::Folder } else { kind_of(&name) };
        let modified = md.modified().map_or(0, secs);
        out.entries.push(Entry { path: path.to_string_lossy().into(), name: name.into(), kind, size: if md.is_dir() { 0 } else { md.len() }, modified, mark: pn_media::mark_of(&md) as i64 });
    }
}
/// Endings of what cameras write beside a clip, and of logs of how they turned (`pn_demux::motion`).
pub const BESIDE: &[&str] = &["xml", "lrf", "lrv", "srt", "thm", "xmp", "bim", "ppn", "cdl", "aae", "gcsv"];
/// What lies in folders beside clips, each folder looked at once: one of photographs has twenty thousand of them.
#[derive(Default)]
pub struct Beside(HashMap<std::path::PathBuf, Folder>);
#[derive(Default)]
struct Folder {
    /// By what they belong to: a clip without its ending, or with it.
    of: HashMap<String, Vec<std::path::PathBuf>>,
    /// What could not be looked at.
    missed: Vec<String>,
}
impl Folder {
    fn look(dir: &Path) -> Folder {
        let mut f = Folder::default();
        let rd = match std::fs::read_dir(dir) {
            Ok(rd) => rd,
            Err(e) => {
                f.missed.push(why(&e));
                return f;
            }
        };
        for e in rd {
            let e = match e {
                Ok(e) => e,
                Err(e) => {
                    f.missed.push(why(&e));
                    continue;
                }
            };
            let name = e.file_name().to_string_lossy().into_owned();
            if !BESIDE.contains(&file_ext(&name).as_str()) || name.starts_with('.') {
                continue;
            }
            let p = e.path();
            let s = file_stem(&name);
            // Sony: C0001.MP4 + C0001M01.XML
            let sony = s.len().checked_sub(3).filter(|k| s.is_char_boundary(*k)).map(|k| s.split_at(k)).filter(|(_, r)| r.starts_with('M') && r[1..].bytes().all(|b| b.is_ascii_digit()));
            for of in [Some(s), sony.map(|x| x.0)].into_iter().flatten() {
                f.of.entry(of.to_string()).or_default().push(p.clone())
            }
        }
        f
    }
    fn of(&self, name: &str) -> impl Iterator<Item = &std::path::PathBuf> {
        self.of.get(name).into_iter().flatten()
    }
}
/// Files a camera writes beside a clip (metadata, low resolution copy, subtitles): they travel with it. And what kept them from being found.
pub fn companions(clip: &Path) -> (Vec<std::path::PathBuf>, Vec<Missed>) {
    companions_in(&mut Beside::default(), clip)
}
pub fn companions_in(known: &mut Beside, clip: &Path) -> (Vec<std::path::PathBuf>, Vec<Missed>) {
    let (Some(dir), Some(stem), Some(name)) = (clip.parent(), clip.file_stem(), clip.file_name()) else { return (vec![], vec![]) };
    let (stem, name) = (stem.to_string_lossy(), name.to_string_lossy());
    let f = known.0.entry(dir.into()).or_insert_with(|| Folder::look(dir));
    let missed = f.missed.iter().map(|e| (dir.to_string_lossy().into_owned(), format!("what lies beside {name} is unknown: {e}"))).collect();
    // (DSC_1.xmp of DSC_1.NEF, and DSC_1.NEF.xmp)
    let long = f.of(&name).filter(|p| file_ext(&p.to_string_lossy()) == "xmp");
    let mut out: Vec<std::path::PathBuf> = f.of(&stem).chain(long).filter(|p| *p != clip && !p.is_dir()).cloned().collect();
    // later pieces of a recording that lie beside its first
    out.extend(pn_media::others(clip).into_iter().filter(|p| p.parent() == Some(dir)));
    out.sort();
    out.dedup();
    (out, missed)
}
pub fn sidecars(clip: &Path) -> Vec<std::path::PathBuf> {
    companions(clip).0
}
#[cfg(test)]
mod tests {
    use super::*;
    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("pounce-files-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    #[test]
    fn natural_order() {
        let mut v = vec!["C10", "c2", "C1", "B9", "C002", "片段10", "片段9"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v[..2], ["B9", "C1"]);
        assert!(v.iter().position(|x| *x == "c2") < v.iter().position(|x| *x == "C10"));
        assert!(v.iter().position(|x| *x == "片段9") < v.iter().position(|x| *x == "片段10"));
    }
    #[test]
    fn cards_and_listing() {
        let d = tmp("card");
        for f in ["PRIVATE/M4ROOT/CLIP/C0001.MP4", "PRIVATE/M4ROOT/CLIP/C0001M01.XML", "PRIVATE/M4ROOT/CLIP/C0002.MP4", "DCIM/100MSDCF/DSC1.ARW"] {
            let p = d.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"x").unwrap();
        }
        let c = card_of(&d).unwrap();
        assert_eq!((c.system, c.clips.len()), ("Sony XAVC", 2));
        let l = list(d.to_str().unwrap(), false);
        assert_eq!(l.entries.iter().map(|e| &*e.name).collect::<Vec<_>>(), ["C0001.MP4", "C0002.MP4", "DSC1.ARW"]);
        assert_eq!(sidecars(&d.join("PRIVATE/M4ROOT/CLIP/C0001.MP4")).len(), 1);
        let e = tmp("dji");
        std::fs::create_dir_all(e.join("DCIM/DJI_001")).unwrap();
        assert_eq!(card_of(&e).unwrap().system, "DJI");
        assert!(card_of(&tmp("none")).is_none());
        // every layout by its folders, with the folders that its clips lie in
        for (k, (folders, system, clips)) in [
            (&["M4ROOT/CLIP"][..], "Sony XAVC", &["M4ROOT/CLIP"][..]),
            (&["XDROOT/Clip"], "Sony XDCAM", &["XDROOT/Clip"]),
            (&["BPAV/CLPR/A001_0001"], "Sony XDCAM EX", &["BPAV/CLPR"]),
            (&["PRIVATE/AVCHD/BDMV/STREAM"], "AVCHD", &["PRIVATE/AVCHD/BDMV/STREAM"]),
            (&["AVCHD/BDMV/STREAM"], "AVCHD", &["AVCHD/BDMV/STREAM"]),
            (&["BDMV/STREAM", "BDMV/CLIPINF"], "AVCHD", &["BDMV/STREAM"]),
            (&["CONTENTS/VIDEO", "CONTENTS/AUDIO", "CONTENTS/CLIP"], "Panasonic P2", &["CONTENTS/VIDEO"]),
            (&["CONTENTS/CLIPS002", "CONTENTS/CLIPS001", "CONTENTS/INDEX"], "Canon XF", &["CONTENTS/CLIPS001", "CONTENTS/CLIPS002"]),
            (&["DCIM/101MEDIA", "DCIM/100MEDIA"], "DJI", &["DCIM/100MEDIA", "DCIM/101MEDIA"]),
            (&["DCIM/100NCZ_F"], "Nikon", &["DCIM/100NCZ_F"]),
            (&["DCIM/100GOPRO"], "GoPro", &["DCIM/100GOPRO"]),
            (&["DCIM/100CANON"], "Canon", &["DCIM/100CANON"]),
            (&["DCIM/100_FUJI"], "Fujifilm", &["DCIM/100_FUJI"]),
            (&["DCIM/100_PANA"], "Panasonic", &["DCIM/100_PANA"]),
            (&["DCIM/100APPLE"], "Apple", &["DCIM/100APPLE"]),
            (&["DCIM/100MSDCF"], "Sony", &["DCIM/100MSDCF"]),
            (&["DCIM/100LEICA"], "Leica", &["DCIM/100LEICA"]),
            (&["DCIM/100ABCDE"], "DCIM", &["DCIM/100ABCDE"]),
        ]
        .into_iter()
        .enumerate()
        {
            let d = tmp(&format!("layout{k}"));
            for f in folders {
                std::fs::create_dir_all(d.join(f)).unwrap();
            }
            for (i, c) in clips.iter().enumerate() {
                std::fs::write(d.join(c).join(format!("C{i}.MP4")), b"x").unwrap();
            }
            let c = card_of(&d).unwrap_or_else(|| panic!("{folders:?}: no card"));
            assert_eq!((c.system, c.clips.iter().map(String::as_str).collect::<Vec<_>>()), (system, clips.to_vec()), "{folders:?}");
            // and what lies in them is what is listed, without the folders between
            let l = list(d.to_str().unwrap(), false);
            assert_eq!(l.entries.iter().map(|e| e.name.to_string()).collect::<Vec<_>>(), (0..clips.len()).map(|i| format!("C{i}.MP4")).collect::<Vec<_>>(), "{folders:?}");
        }
        let deep = list(d.to_str().unwrap(), true);
        assert_eq!(deep.entries.len(), 3);
        assert!(!list("/no/such/folder", false).error.is_empty());
    }
    #[test]
    fn a_path_knows_its_volume() {
        let m = |path: &str, local| sys::Mount {
            path: path.into(),
            from: String::new(),
            fs: String::new(),
            total: 1,
            free: 1,
            local,
            read_only: false,
            visible: true,
        };
        let all = [m("/", true), m("/System/Volumes/Data", true), m("/Volumes/CARD", true), m("/Volumes/CARDS", false), m("/net", false)];
        let of = |p: &str| volume_among(Path::new(p), &all);
        for p in ["/Users/a/b.mov", "/System/Volumes/Data/Users/a/b.mov", "/Volumes/Macintosh HD/b.mov", "/Volumes/CAR/b.mov"] {
            assert_eq!(of(p), VolumeKind::Internal, "{p}");
        }
        assert_eq!((of("/Volumes/CARD/DCIM/b.mov"), of("/Volumes/CARDS/b.mov"), of("/net/x")), (VolumeKind::External, VolumeKind::Network, VolumeKind::Network));
        assert_eq!(volume_among(Path::new("/x"), &[]), VolumeKind::External, "unknown is careful");
        assert_eq!(volume_of(Path::new("/usr/bin/true")), VolumeKind::Internal);
    }
    #[test]
    fn volumes_have_the_system_disk() {
        let v = volumes();
        assert!(v.iter().any(|x| x.path == "/" && x.total > 0 && x.kind == VolumeKind::Internal));
    }
}
