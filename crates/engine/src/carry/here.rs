//! What somebody at this Mac has said of files that a film names. A film may have been written by somebody else, who can name any file of this Mac in it: so what goes along with one is
//! the file that the film knows (by its content, which nobody can say of a file that they have never had), or one of which the person at this Mac has said so in the window
//! (`let_along`). It is remembered on this Mac and never in a film: the file by its place and by what it holds. What a film has learnt here by itself, of a file that it only named before (an
//! agent has it read again, its picture turned), is no knowledge of the film's: that is remembered as well (`doubt`).
use parking_lot::Mutex;
use pn_base::*;
use pn_model::{MediaItem, Project};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const FILE: &str = "Along.json";
/// Files that are remembered, of each kind.
const MANY: usize = 50_000;
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Book {
    /// What each held when the person let it go along.
    along: BTreeMap<String, String>,
    /// What each held when the film learnt it here.
    doubted: BTreeMap<String, String>,
    /// Files that somebody at this Mac has chosen for a film that knows them by their place alone: the film, and the place.
    chosen: BTreeSet<String>,
}
type Read = (PathBuf, Option<(SystemTime, u64)>, Book);
static BOOK: Mutex<Option<Read>> = Mutex::new(None);

fn at() -> PathBuf {
    support_path().join(FILE)
}
/// What is remembered; read again where it was written since.
fn book<R>(f: impl FnOnce(&Book) -> R) -> R {
    let (at, mut g) = (at(), BOOK.lock());
    let now = std::fs::metadata(&at).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
    if !g.as_ref().is_some_and(|b| b.0 == at && b.1 == now) {
        let b = bounded::read(&at, bounded::DOCUMENT).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        *g = Some((at, now, b))
    }
    f(g.as_ref().map(|b| &b.2).unwrap_or(&Book::default()))
}
fn write(f: impl FnOnce(&mut Book)) -> Result<()> {
    // (one after the other: each has what the one before it wrote)
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock();
    let mut b = book(Book::clone);
    f(&mut b);
    for m in [&mut b.along, &mut b.doubted] {
        while m.len() > MANY {
            m.pop_first();
        }
    }
    while b.chosen.len() > MANY {
        b.chosen.pop_first();
    }
    support_dir();
    write_atomic(&at(), &serde_json::to_vec_pretty(&b)?)
}
/// A file, where it lies and by what it holds.
fn mark(f: &Path) -> Option<(String, String)> {
    let real = std::fs::canonicalize(f).ok()?;
    let ends = Some(pn_media::ends(&real)).filter(|e| *e != 0)?;
    Some((real.to_string_lossy().into_owned(), format!("{ends:016x}")))
}
/// The person at this Mac lets these files, as they are now, go along with films. (Nobody else says so: whoever calls this has asked them.)
pub fn let_along(files: &[PathBuf]) -> Result<()> {
    let all: Vec<(String, String)> = files.iter().map(|f| mark(f).with_context(|| format!("{} cannot be read", f.display()))).collect::<Result<_>>()?;
    write(|b| {
        for (f, is) in all {
            b.doubted.remove(&f);
            b.along.insert(f, is);
        }
    })
}
/// The film has learnt here what these files hold: nobody knew it before.
fn doubt(files: &[PathBuf]) {
    let all: Vec<(String, String)> = files.iter().filter_map(|f| mark(f)).collect();
    if let Err(e) = write(|b| b.doubted.extend(all)) {
        logw!("along", "{e:#}")
    }
}
/// It goes along; `known`: it is the file that the film knows.
pub fn goes(f: &Path, known: bool) -> bool {
    let some = |m: &BTreeMap<String, String>| !m.is_empty();
    // (nearly always nothing is remembered at all, and nothing has to be read)
    let (along, doubted) = book(|b| (some(&b.along), some(&b.doubted)));
    if known && !doubted || !known && !along {
        return known;
    }
    let Some((f, is)) = mark(f) else { return known };
    book(|b| b.along.get(&f) == Some(&is) || known && b.doubted.get(&f) != Some(&is))
}
/// Between two states of a film somebody has done something that was not to say which file it is: what it knows since then of a file that it has named all the time is doubted.
pub fn taught(was: &Project, now: &Project) {
    if was.uuid != now.uuid || was.media.same(&now.media) {
        return;
    }
    let mut named: BTreeMap<&str, Vec<&MediaItem>> = BTreeMap::new();
    was.media.values().for_each(|m| named.entry(&m.path).or_default().push(m));
    let said = |m: &MediaItem| (m.imported().fingerprint, m.imported().members.clone());
    let learnt = |m: &MediaItem| {
        let old = named.get(m.path.as_str()).map(Vec::as_slice).unwrap_or_default();
        !old.is_empty() && !old.iter().any(|o| said(o) == said(m))
    };
    let new = |m: &MediaItem| was.media.get(&m.id).is_none_or(|o| !std::ptr::eq(&**o, m));
    // (what it knew before it knows still, as the other pictures of a sequence; and what it has of another file, as after an undo, says nothing of this one)
    let is = |m: &MediaItem, f: &Path| f.is_file() && super::looked::knows(m, f) && !named.get(m.path.as_str()).is_some_and(|old| old.iter().any(|o| super::looked::knows(o, f)));
    // (an item that was not there before, as a run of pictures of which the first is an item by itself: its other files nobody has named until now, as those of whatever is imported)
    let of = |m: &MediaItem| -> Vec<PathBuf> {
        let all = super::needs::files_of(m);
        if was.media.contains_key(&m.id) {
            return all;
        }
        let had: BTreeSet<PathBuf> = named.get(m.path.as_str()).into_iter().flatten().flat_map(|o| super::needs::files_of(o)).collect();
        all.into_iter().filter(|f| had.contains(f)).collect()
    };
    let all: Vec<PathBuf> = now.media.values().filter(|m| new(m) && learnt(m)).flat_map(|m| of(m).into_iter().filter(|f| is(m, f)).collect::<Vec<_>>()).collect();
    if !all.is_empty() {
        doubt(&all)
    }
}

/// Of these files, those that lie there, as they are called without links.
fn real(files: &[PathBuf]) -> Vec<PathBuf> {
    files.iter().filter_map(|f| std::fs::canonicalize(f).ok()).collect()
}
/// A document of another program (a timeline, a draft) was read, with these files and folders in the arguments of the call: what it has brought into the film lies in its own folder, or in those that the
/// call names. Anything else it has only named, as a film can that somebody else wrote: what the film knows of it, it has learnt here. Which files that are.
pub fn by_document(was: &Project, now: &Project, files: &[PathBuf]) -> Vec<PathBuf> {
    if was.uuid != now.uuid || was.media.same(&now.media) {
        return vec![];
    }
    let had: BTreeSet<&str> = was.media.values().map(|m| m.path.as_str()).collect();
    let own = |f: PathBuf| if f.is_dir() { Some(f) } else { f.parent().map(PathBuf::from).filter(|d| !of_everything(d)) };
    let (files, dirs): (Vec<PathBuf>, Vec<PathBuf>) = (real(files), real(files).into_iter().filter_map(own).collect());
    let with = |f: &Path| std::fs::canonicalize(f).is_ok_and(|r| files.contains(&r) || dirs.iter().any(|d| r.starts_with(d)));
    let new = now.media.values().filter(|m| !had.contains(m.path.as_str()) && !was.media.contains_key(&m.id));
    let all: Vec<PathBuf> = new.flat_map(|m| super::needs::files_of(m)).filter(|f| f.is_file() && !with(f) && !goes(f, false)).collect();
    if !all.is_empty() {
        doubt(&all)
    }
    all
}
/// Somebody has imported these files themselves, or whole folders: they are named by whoever did, whatever was doubted of them before.
pub fn imported(was: &Project, now: &Project, files: &[PathBuf]) {
    if was.uuid != now.uuid || was.media.same(&now.media) || book(|b| b.doubted.is_empty()) {
        return;
    }
    let files = real(files);
    let had: BTreeSet<&str> = was.media.values().map(|m| m.path.as_str()).collect();
    let new = now.media.values().filter(|m| !had.contains(m.path.as_str()));
    let all: Vec<PathBuf> = new.flat_map(|m| super::needs::files_of(m)).filter_map(|f| std::fs::canonicalize(f).ok()).filter(|r| files.iter().any(|x| r.starts_with(x))).collect();
    let all: Vec<String> = all.iter().map(|f| f.to_string_lossy().into_owned()).filter(|f| book(|b| b.doubted.contains_key(f))).collect();
    if !all.is_empty() && let Err(e) = write(|b| all.iter().for_each(|f| _ = b.doubted.remove(f))) {
        logw!("along", "{e:#}")
    }
}
/// Somebody has named these small copies for recordings of the film, in a call with these files and folders in its arguments. (What Pounce has made, or found, nobody has named: it is the
/// film's where the recording is.)
pub fn proxies(was: &Project, now: &Project, files: &[PathBuf]) {
    if was.uuid != now.uuid || was.media.same(&now.media) {
        return;
    }
    let other = |m: &MediaItem| !m.proxy_path.is_empty() && was.media.get(&m.id).is_some_and(|o| o.proxy_path != m.proxy_path);
    let files = real(files);
    let named = |f: &PathBuf| std::fs::canonicalize(f).is_ok_and(|r| r.is_file() && files.iter().any(|x| r.starts_with(x)));
    let all: Vec<PathBuf> = now.media.values().filter(|m| other(m)).map(|m| PathBuf::from(&m.proxy_path)).filter(named).collect();
    if !all.is_empty() && let Err(e) = let_along(&all) {
        logw!("along", "{e:#}")
    }
}

// ------------------------------------------------------------------ what a film names by its place alone
/// Folders that hold all kinds of things of a person: that a film lies there too says nothing of them.
pub(super) fn of_everything(d: &Path) -> bool {
    let home = home_dir();
    let home = std::fs::canonicalize(&home).unwrap_or(home);
    let within = |p: &str| d == home.join(p);
    home.starts_with(d) || ["Desktop", "Documents", "Downloads", "Public", "Movies", "Pictures", "Music", "Library"].into_iter().any(within) || d == Path::new("/Users/Shared") || d.parent().is_none_or(|p| p == Path::new("/Volumes")) || cloud(&home, d)
}
/// The top of what a service keeps in a cloud: where macOS puts all of them (Google's has a folder for each drive in its own), where iCloud is, and where services of before put theirs.
fn cloud(home: &Path, d: &Path) -> bool {
    // (the second: Nutstore under its own name)
    const NAMES: [&str; 15] = ["nutstore", "\u{575a}\u{679c}\u{4e91}", "dropbox", "onedrive", "google drive", "googledrive", "box", "box sync", "icloud drive", "nextcloud", "owncloud", "pcloud drive", "mega", "sync", "proton drive"];
    let names = |p: &str| d.strip_prefix(home.join(p)).ok().map(|r| r.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>());
    if let Some(v) = names("Library/CloudStorage") {
        return v.len() < 2 || v[0].starts_with("GoogleDrive") && (v.len() == 2 || v.len() == 3 && v[1].to_lowercase().starts_with("shared"));
    }
    if let Some(v) = names("Library/Mobile Documents") {
        return v.len() < 2 || v.len() == 2 && v[1] == "Documents";
    }
    let name = d.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    d.parent() == Some(home) && NAMES.iter().any(|n| name.strip_prefix(n).is_some_and(|r| r.is_empty() || r.starts_with([' ', '-', '('])))
}
/// Folders of Pounce's library in which there is nothing but what Pounce has made, or what was put there to be used in films. (Photographs and recordings of films that have no file yet lie in the
/// library as well, under names that everybody knows.)
const LIBRARY: [&str; 7] = ["Stills", "Templates", "Graphics", "Grades", "LUTs", "Nodes", "Macros"];
/// A film, and a place of this Mac.
fn both(p: &Project, f: &Path) -> Option<String> {
    Some(format!("{} {}", p.uuid, std::fs::canonicalize(f).ok()?.display()))
}
/// Somebody at this Mac has chosen this file for this film.
pub fn chosen(p: &Project, f: &Path) {
    let Some(t) = both(p, f).filter(|t| !book(|b| b.chosen.contains(t))) else { return };
    if let Err(e) = write(|b| _ = b.chosen.insert(t)) {
        logw!("along", "{e:#}")
    }
}
/// A file that the film knows by its place alone (a table, a picture between letters, a watermark, a sound of a room) is its own: it lies with the film, in its own folder; Pounce has made it or
/// keeps it in its library (`LIBRARY`); or somebody at this Mac has chosen it for this film. Anything else a film can name that somebody else wrote. (What is not there is said by whoever reads it.)
pub fn is_its_own(p: &Project, f: &Path) -> bool {
    let Ok(real) = std::fs::canonicalize(f) else { return true };
    let under = |d: PathBuf| std::fs::canonicalize(d).is_ok_and(|d| real.starts_with(d));
    let home = Path::new(&p.path).parent().filter(|_| !p.path.is_empty()).and_then(|d| std::fs::canonicalize(d).ok());
    home.is_some_and(|d| !of_everything(&d) && real.starts_with(d)) || LIBRARY.into_iter().any(|d| under(support_path().join(d))) || under(cache_dir().join("stills")) || both(p, f).is_some_and(|t| book(|b| b.chosen.contains(&t)))
}
/// Places that a film names without knowing what lies there, of which a file of a person is one as easily as any: pictures, sounds, models, tables. (A LUT is numbers.)
pub fn by_place(k: pn_model::places::Place) -> bool {
    use pn_model::places::Place::*;
    matches!(k, Picture | Response | Model | Deep | Data)
}
/// The first file that such a place stands for: a run of numbered pictures is called by its pattern.
pub fn stands_for(s: &str) -> PathBuf {
    if s.contains('#') { pn_model::places::frames(s).into_iter().next().unwrap_or_else(|| s.into()) } else { s.into() }
}
/// Somebody has called something with these files in its arguments: those that the film names since are chosen here, and so is what the call has made itself (`began`: when it did).
pub fn called(was: &Project, now: &Project, files: &[PathBuf], began: SystemTime) {
    if was.uuid != now.uuid {
        return;
    }
    let real = real(files);
    let named = |p: &Project| pn_model::places::list(p).into_keys().filter(|x| by_place(x.0)).map(|x| x.1).collect::<BTreeSet<String>>();
    let before = named(was);
    for s in named(now).into_iter().filter(|s| !before.contains(s)) {
        let f = stands_for(&s);
        let made = || std::fs::metadata(&f).and_then(|m| m.modified()).is_ok_and(|t| t >= began);
        if std::fs::canonicalize(&f).is_ok_and(|r| real.iter().any(|x| r.starts_with(x) || s.contains('#') && x.parent() == r.parent())) || made() {
            chosen(now, &f)
        }
    }
}
