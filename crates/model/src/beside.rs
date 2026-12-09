//! Media that lies beside a project file. A folder that was copied with its media works with its own copy of them: what lies where the file says
//! relative to itself comes first, when it is the recording that was imported; else the old place counts.
use crate::model::*;
use pn_base::*;
use std::collections::BTreeMap;
use std::os::macos::fs::MetadataExt as _;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};

/// Two files that an item of a project may be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Beside {
    /// The one that it is.
    pub used: String,
    pub other: String,
    /// It is the one beside the project; else that one is another recording.
    pub taken: bool,
}
/// Names in a note.
const SHOW: usize = 12;

/// Where media lies next to the file, by media id.
fn relative_paths(s: &str) -> std::collections::HashMap<Id, String> {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        media: std::collections::HashMap<Id, Item>,
    }
    #[derive(serde::Deserialize)]
    struct Item {
        rel: Option<serde_json::Value>,
    }
    let f: Option<File> = serde_json::from_str(s).ok();
    f.into_iter().flat_map(|f| f.media).filter_map(|(id, i)| Some((id, i.rel?.as_str()?.to_string()))).collect()
}
/// Every item lies where the file says it lies from here: the folder is where it was. Read without taking the file apart, as it is written (its media
/// before its timelines, one "rel" in each item, in their order); what looks otherwise is looked at closely.
fn settled(p: &Project, s: &str, base: &Path) -> Option<bool> {
    let (_, media) = s.split_once("\n  \"media\": {")?;
    let (media, _) = media.split_once("\n  \"sequences\"")?;
    let root = base.to_str()?;
    let mut items = p.media.values();
    for (at, key) in media.match_indices("\"rel\"") {
        let r = media[at + key.len()..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?.split_once('"')?.0;
        // an item that has no place from here has none in a file that was written here
        let here = loop {
            let m = items.next()?;
            if let Some(x) = m.path.strip_prefix(root).and_then(|x| x.strip_prefix('/')) {
                break x == r;
            }
            if let Some(x) = crate::places::relative(base, Path::new(&m.path)) {
                break x == r;
            }
        };
        if !here {
            return Some(false);
        }
    }
    Some(true)
}
/// Whether a file is the one that was imported, by its size and its ends. None: that cannot be told, or it is the very same file.
pub(crate) fn is(m: &MediaItem, there: &Path) -> Option<bool> {
    let was = m.imported();
    if let Pictures::Run { first, frames, .. } = was.pictures() {
        return is_run(m, there, first, frames);
    }
    let size = std::fs::metadata(there).ok().filter(|x| x.is_file() && was.fingerprint != 0)?.len();
    let id = content(Path::new(&m.path), there)?;
    Some(size == was.file_size && id == was.fingerprint)
}
/// What a file holds (its size and its ends); None: that cannot be told, or `old` is the very same file.
fn content(old: &Path, there: &Path) -> Option<u64> {
    let file = std::fs::metadata(there).ok().filter(|x| x.is_file())?;
    if std::fs::metadata(old).is_ok_and(|o| (o.dev(), o.ino()) == (file.dev(), file.ino())) {
        return None;
    }
    // its content lies in a cloud: not fetched for this
    const DATALESS: u32 = 0x4000_0000;
    if file.st_flags() & DATALESS != 0 {
        return None;
    }
    let (f, _) = pn_base::bounded::open(there).ok()?;
    let failed = std::cell::Cell::new(false);
    let read = |at: u64, n: usize| {
        let mut v = vec![0; n];
        failed.set(f.read_exact_at(&mut v, at).is_err() || failed.get());
        v
    };
    let id = content_id(file.len(), read);
    (!failed.get()).then_some(id)
}
/// The same of an image sequence: pictures of it that lie there (so many of them, all over it) are those that were imported.
fn is_run(m: &MediaItem, there: &Path, first: i64, frames: u32) -> Option<bool> {
    const ASKED: usize = 32;
    let was = m.imported();
    let (old, new) = (numbered::Numbered::any(Path::new(&m.path))?, numbered::Numbered::any(there)?);
    let all: Vec<usize> = (0..frames as usize).filter(|i| new.has(first + *i as i64)).collect();
    if was.members.0.len() != frames as usize {
        // of before they were remembered: what is known is the first of them
        return Some(content(&old.path(first), &new.path(first))? == was.fingerprint);
    }
    let mut told = None;
    for i in all.iter().step_by(all.len().div_ceil(ASKED).max(1)) {
        let k = first + *i as i64;
        let w = was.members.0[*i];
        // (nothing is known of what was not there, or was no picture)
        if w == 0 || Members::bad(w) {
            continue;
        }
        let id = content(&old.path(k), &new.path(k))?;
        if !Members::same(w, Members::one(Some(id), 0)) {
            return Some(false);
        }
        told = Some(true);
    }
    told
}
/// A file that belongs to another one (its small copy), where that one lies now: below the folders that both places have in common in their names.
fn along(f: &str, old: &str, new: &Path) -> Option<String> {
    let (f, mut old, mut new) = (Path::new(f), Path::new(old).parent()?, new.parent()?);
    loop {
        if let Ok(rest) = f.strip_prefix(old) {
            let there = new.join(rest);
            let len = |p: &Path| std::fs::metadata(p).ok().filter(|m| m.is_file()).map(|m| m.len());
            let same = len(f).is_none_or(|n| len(&there) == Some(n)) && len(&there).is_some();
            return same.then(|| there.to_string_lossy().into_owned());
        }
        if old.file_name()? != new.file_name()? {
            return None;
        }
        (old, new) = (old.parent()?, new.parent()?);
    }
}
/// Finds the media of a project that was read from `s`, as a file in the folder `base`.
pub(crate) fn find(p: &mut Project, s: &str, base: &Path) {
    if !s.contains("\"rel\"") || settled(p, s, base) == Some(true) {
        return;
    }
    let rels = relative_paths(s);
    let mut ask: Vec<(Id, PathBuf)> = vec![];
    for (id, r) in rels {
        let Some(m) = p.media.get_mut(&id) else { continue };
        let there = abs_path(&base.join(r).to_string_lossy());
        if there == Path::new(&m.path) {
            continue;
        }
        if !m.offline {
            ask.push((id, there))
        } else {
            let at = MediaItem { path: there.to_string_lossy().into_owned(), ..MediaItem::clone(m) };
            if at.lies_there() {
                let m = std::sync::Arc::make_mut(m);
                (m.path, m.offline) = (at.path, false);
            }
        }
    }
    if ask.is_empty() {
        return;
    }
    // (a disk answers several at once)
    let media = &p.media;
    let part = ask.len().div_ceil(8).max(16);
    let found: Vec<(Id, PathBuf, bool)> = std::thread::scope(|t| {
        let all: Vec<_> = ask.chunks(part).map(|c| t.spawn(move || c.iter().filter_map(|(id, f)| Some((*id, f.clone(), is(&media[id], f)?))).collect::<Vec<_>>())).collect();
        all.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    });
    let mut beside = BTreeMap::new();
    for (id, there, same) in found {
        let Some(m) = p.media.get_mut(&id) else { continue };
        let other = if same {
            let m = std::sync::Arc::make_mut(m);
            if let Some(x) = Some(&m.proxy_path).filter(|x| !x.is_empty()).and_then(|x| along(x, &m.path, &there)) {
                m.proxy_path = x
            }
            std::mem::replace(&mut m.path, there.to_string_lossy().into_owned())
        } else {
            there.to_string_lossy().into_owned()
        };
        beside.insert(id, Beside { used: m.path.clone(), other, taken: same });
    }
    if !beside.is_empty() {
        std::sync::Arc::make_mut(&mut p.foreign).beside = beside;
    }
}
/// Said once, when the project is opened.
pub(crate) fn notes(p: &Project) -> Vec<String> {
    let names = |taken: bool| {
        let v: Vec<&Beside> = p.foreign.beside.values().filter(|b| b.taken == taken).collect();
        let mut s = v.iter().take(SHOW).map(|b| crate::load::short(file_name(&b.used))).collect::<Vec<_>>().join(", ");
        if v.len() > SHOW {
            s += ", …"
        }
        (v.len(), s)
    };
    let mut out = vec![];
    let (n, s) = names(true);
    if n > 0 {
        out.push(format!("{n} media from beside the project, where this copy of it has them, not from their old place: {s}"))
    }
    let (n, s) = names(false);
    if n > 0 {
        out.push(format!("{n} media from their old place, another recording of that name lies beside the project: {s}"))
    }
    out
}
