//! Folders that a service keeps the same on several computers (iCloud Drive, Dropbox and the like; collab-cloud), by what such services do to files: some lie in the cloud and
//! only look as if they were here, some come late or in part, and where two computers wrote one file at the same time there is a copy of it with another name. Pounce talks to
//! none of them: it looks at the disk.
//!
//! So that two films that went their ways in such a folder can be joined, they have to know where they parted. Every save in one is told from every other one by a number that
//! is given for it (`Origins`: the numbers that an opening has given are its clock), and the film as it was when an opening first wrote over it lies in a folder beside it,
//! which goes to the others with it. There it is noted too which bytes are which save (`Note`): only a state of which that is known counts, for whatever else is kept of a film
//! on its way looks, by its numbers, like the save that it was made from, and what was done up to it would be taken for what both had.
use crate::model::*;
use crate::saves;
use pn_base::*;
use std::os::macos::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// Folders of services in a home folder, by what they are called there.
const HOMES: [(&str, &str); 7] = [("Dropbox", "Dropbox"), ("OneDrive", "OneDrive"), ("Google Drive", "Google Drive"), ("Nextcloud", "Nextcloud"), ("ownCloud", "ownCloud"), ("Box", "Box"), ("Nutstore Files", "Nutstore")];
/// Files by which programs that keep folders in step mark the topmost one.
const MARKS: [(&str, &str); 5] = [(".stfolder", "Syncthing"), (".dropbox", "Dropbox"), (".dropbox.cache", "Dropbox"), (".sync", "Resilio Sync"), (".nextcloudsync.log", "Nextcloud")];

/// Who keeps the folder of a path in step with other computers; None: nobody that is known here.
pub fn keeper(path: &Path) -> Option<String> {
    if let Ok(p) = path.strip_prefix(home_dir()) {
        if p.starts_with("Library/Mobile Documents") {
            return Some("iCloud Drive".into());
        }
        if let Ok(r) = p.strip_prefix("Library/CloudStorage") {
            let n = r.components().next()?.as_os_str().to_string_lossy().into_owned();
            let n = n.split('-').next().unwrap_or(&n).to_string();
            return Some(if n == "GoogleDrive" { "Google Drive".into() } else { n });
        }
        if let Some((_, n)) = HOMES.iter().find(|h| p.starts_with(h.0)) {
            return Some(n.to_string());
        }
    }
    let dir = if path.is_dir() { path } else { path.parent()? };
    // (what lies in a home folder itself is the settings of such programs)
    let home = home_dir();
    dir.ancestors().take_while(|d| *d != home).take(24).find_map(|d| MARKS.iter().find(|m| std::fs::symlink_metadata(d.join(m.0)).is_ok()).map(|m| m.1.to_string()))
}

// ------------------------------------------------------------------ what of a file is here
/// How much of a file is on this computer.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Here {
    Whole(u64),
    /// It lies in the cloud, and is so large: reading it fetches it.
    Cloud(u64),
    /// It is on its way: so much of it has come.
    Coming(u64),
    Gone,
}
static FAR: parking_lot::Mutex<Vec<PathBuf>> = parking_lot::Mutex::new(vec![]);
/// For tests: these files lie in the cloud. (Only the system makes a file that does.)
#[doc(hidden)]
pub fn lie_in_the_cloud(files: &[PathBuf]) {
    *FAR.lock() = files.to_vec()
}
const DATALESS: u32 = 0x4000_0000;
/// `size`: how large it was when it was seen last; 0: nobody knows.
pub fn here(f: &Path, size: u64) -> Here {
    let Some(name) = f.file_name().map(|n| n.to_string_lossy().into_owned()) else { return Here::Gone };
    match std::fs::metadata(f) {
        Ok(m) if m.st_flags() & DATALESS != 0 || FAR.lock().iter().any(|x| x == f) => Here::Cloud(m.len().max(size)),
        Ok(m) if m.is_file() && size > 0 && m.len() < size => Here::Coming(m.len()),
        Ok(m) => Here::Whole(m.len()),
        Err(_) => {
            // (what stands for a file of iCloud Drive that is not here, in older systems; a file of other services while it comes)
            if f.with_file_name(format!(".{name}.icloud")).exists() {
                return Here::Cloud(size);
            }
            let part = [format!("{name}.part"), format!(".{name}.part"), format!(".syncthing.{name}.tmp"), format!("~{name}.tmp"), format!("{name}.partial")];
            match part.iter().find_map(|p| std::fs::metadata(f.with_file_name(p)).ok()) {
                Some(m) => Here::Coming(m.len()),
                None => Here::Gone,
            }
        }
    }
}

// ------------------------------------------------------------------ copies of a film
/// What a service puts behind the name of a file that two computers wrote at once, as far as it is known.
fn is_copy_of(stem: &str, name: &str) -> bool {
    let Some(rest) = name.strip_prefix(stem).filter(|r| !r.is_empty()) else { return false };
    let low = rest.to_lowercase();
    let inside = |a: char, b: char| low.trim().strip_prefix(a).and_then(|r| r.strip_suffix(b)).map(str::trim);
    // "Film (Ann's conflicted copy 2026-12-07)", "Film (冲突副本)", "Film [Conflict]", "Film.sync-conflict-20261207-101112-ABC"
    if ["冲突", "衝突", "conflict"].iter().any(|w| low.contains(w)) {
        return true;
    }
    // "Film (1)", "Film 2"; "Film-MacBook" of OneDrive
    inside('(', ')').is_some_and(|x| x.parse::<u32>().is_ok()) || rest.strip_prefix(' ').is_some_and(|x| x.len() < 3 && x.parse::<u32>().is_ok_and(|n| n > 1)) || rest.starts_with('-') && sys::host_name().split('.').next().is_some_and(|h| low.trim_start_matches('-') == h.to_lowercase())
}
/// Copies of a film that a service made where two computers wrote it at the same time: of the same project, beside it.
pub fn copies(film: &Path, uuid: &str) -> Vec<PathBuf> {
    let (Some(dir), Some(stem)) = (film.parent(), film.file_stem().map(|s| s.to_string_lossy().into_owned())) else { return vec![] };
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|f| f != film && f.extension().is_some_and(|x| x == "pounce") && std::fs::symlink_metadata(f).is_ok_and(|m| m.is_file()))
        .filter(|f| f.file_stem().is_some_and(|s| is_copy_of(&stem, &s.to_string_lossy())))
        .filter(|f| crate::identity::identity(f).is_some_and(|i| i.0 == uuid))
        .collect();
    v.sort();
    v
}

// ------------------------------------------------------------------ where they parted
/// The folder beside a film with the states in which openings found it, and what is noted of saves.
pub fn bases(film: &Path) -> PathBuf {
    film.with_file_name(saves::beside(file_name(&film.to_string_lossy()), ".synced"))
}
/// The same where it is a folder. Whoever else writes there may have put a link in its place: nothing is read or written where that leads.
fn folder(film: &Path) -> Option<PathBuf> {
    let d = bases(film);
    std::fs::symlink_metadata(&d).is_ok_and(|m| m.is_dir()).then_some(d)
}
fn made(film: &Path) -> std::io::Result<PathBuf> {
    let d = bases(film);
    if std::fs::symlink_metadata(&d).is_err() {
        std::fs::create_dir(&d)?
    }
    folder(film).ok_or_else(|| std::io::Error::other(format!("{} is no folder: somebody else has put something in its place, and nothing is written there", d.display())))
}
fn short(s: &str) -> String {
    s.chars().filter(char::is_ascii_alphanumeric).take(8).collect()
}
/// Files of this computer in it, the oldest first (their names begin with whose they are and when they were made).
fn own(dir: &Path, ending: &str) -> Vec<PathBuf> {
    let mac = format!("{}-", short(crate::claims::mac()));
    let is = |f: &Path| f.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&mac) && n.to_string_lossy().ends_with(ending));
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| is(f)).collect();
    v.sort();
    v
}
fn put(dir: &Path, name: &str, b: &[u8]) -> std::io::Result<()> {
    let tmp = dir.join(format!(".{}.new", short(&crate::doc::new_uuid())));
    std::fs::write(&tmp, b)?;
    std::fs::rename(&tmp, dir.join(name)).inspect_err(|_| _ = std::fs::remove_file(&tmp))
}
/// What a state is known by: the hash of its bytes (as `lock::Disk` has it of the file that is open).
fn mark(b: &[u8]) -> String {
    format!("{:016x}", hash64(b, 0))
}
/// The beginning of the name of a file that is put there now: this computer, and when. The names of a computer's files are in the order in which they were made, whatever its clock does and
/// however many are made in one second, and no two are alike: which of them make room is told by that.
fn begins(dir: &Path) -> String {
    begins_at(dir, std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()))
}
fn begins_at(dir: &Path, now: u64) -> String {
    let last = own(dir, "").iter().filter_map(|f| when(f)).filter(|t| *t < LATEST).max();
    format!("{}-{:012}", short(crate::claims::mac()), last.map_or(now, |l| now.max(l + 1)))
}
/// Seconds that are written with as many digits as all others.
const LATEST: u64 = 999_999_999_998;
/// Seconds since 1970 in the name of such a file.
fn when(f: &Path) -> Option<u64> {
    f.file_name()?.to_str()?.split('-').nth(1)?.parse().ok()
}
/// So many states of each computer; and as many besides that came from another one, the last of them: however often the film is opened and saved here meanwhile, that is where the two part.
/// (What this computer has saved looks as if it came from another one where the folder was moved, or an older Pounce saved it.)
const EACH: usize = 3;
const OTHERS: &str = ".others.pounce";
/// What was written to this place from here last: what is found there and is something else came from another computer.
fn wrote(film: &Path) -> PathBuf {
    support_dir().join("Films").join(format!("{:016x}.wrote", hash64(film.as_os_str().as_encoded_bytes(), 0)))
}
/// Before an opening first writes over the film: as it found it, and the mark of that. None: it was kept before.
pub(crate) fn keep_base(film: &Path, opening: &str) -> std::io::Result<Option<String>> {
    let (mine, dir) = (short(opening), made(film)?);
    if own(&dir, ".pounce").iter().any(|f| f.to_string_lossy().contains(&format!("-{mine}."))) {
        return Ok(None);
    }
    let b = pn_base::bounded::read(film, pn_base::bounded::PROJECT)?;
    let mark = mark(&b);
    let theirs = pn_base::bounded::text(&wrote(film), 64).map_or(true, |m| m != mark);
    put(&dir, &format!("{}-{mine}{}", begins(&dir), if theirs { OTHERS } else { ".pounce" }), &b)?;
    make_room(&dir);
    Ok(Some(mark))
}
fn make_room(dir: &Path) {
    let v = own(dir, ".pounce");
    let came: Vec<&PathBuf> = v.iter().rev().filter(|f| f.to_string_lossy().ends_with(OTHERS)).take(EACH).collect();
    for f in v.iter().take(v.len().saturating_sub(EACH)).filter(|f| !came.contains(f)) {
        let _ = std::fs::remove_file(f);
    }
}
/// A file that is none of what somebody else leads elsewhere by: no link. (On the way to the folder of a service there may be one.)
fn bytes_of(f: &Path) -> Option<Vec<u8>> {
    if !std::fs::symlink_metadata(f).is_ok_and(|m| m.is_file()) {
        return None;
    }
    pn_base::bounded::read(f, pn_base::bounded::PROJECT).ok()
}
/// What is noted of a film: which bytes are which state. A state by itself does not say it: one that is kept on the way (a restore point, a save of a version that notes
/// nothing) has the numbers of the save that it was made from.
#[derive(Clone, Debug, PartialEq)]
enum Note {
    /// The opening that gives its numbers under this name went on from it.
    Found(u64),
    /// It is this save, or was brought into what this save wrote.
    Saved(crate::origins::Origin),
}
const NOTES: &str = ".saves";
/// So many openings of each computer are noted.
const NOTED: usize = 64;
/// An opening is about to write `bytes`, as the save `save` (`Project::saved_by`); `found`: what it went on from, where that is known; `joined`: copies that were brought in since
/// the last one, which are states that both come from then, on every computer: they lie with the others.
pub(crate) fn note(film: &Path, opening: &str, found: Option<&str>, save: crate::origins::Origin, bytes: &[u8], joined: &[Vec<u8>]) -> std::io::Result<()> {
    let (dir, mine, mark) = (made(film)?, format!("-{}{NOTES}", short(opening)), mark(bytes));
    let there = own(&dir, &mine).pop();
    let name = there.as_ref().and_then(|f| f.file_name()?.to_str().map(str::to_string)).unwrap_or_else(|| format!("{}{mine}", begins(&dir)));
    let mut text = there.and_then(|f| pn_base::bounded::text(&f, 4 << 20).ok()).unwrap_or_default();
    if let Some(f) = found.map(|f| format!("found {:016x} {f}\n", save.0)).filter(|f| !text.contains(f)) {
        text += &f
    }
    text += &format!("saved {:016x} {} {mark}\n", save.0, save.1);
    for (k, j) in joined.iter().enumerate() {
        text += &format!("saved {:016x} {} {}\n", save.0, save.1, self::mark(j));
        put(&dir, &format!("{}-{}j{k}{OTHERS}", begins(&dir), short(opening)), j)?
    }
    if !joined.is_empty() {
        make_room(&dir)
    }
    put(&dir, &name, text.as_bytes())?;
    let v = own(&dir, NOTES);
    for f in v.iter().take(v.len().saturating_sub(NOTED)) {
        let _ = std::fs::remove_file(f);
    }
    let w = wrote(film);
    std::fs::create_dir_all(w.parent().unwrap_or(Path::new("/")))?;
    std::fs::write(w, mark)
}
/// What all computers have noted, by the mark of a state.
fn notes(film: &Path) -> std::collections::HashMap<String, Vec<Note>> {
    let mut out: std::collections::HashMap<String, Vec<Note>> = Default::default();
    let files = folder(film).into_iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten()).map(|e| e.path()).filter(|f| f.to_string_lossy().ends_with(NOTES)).take(4096);
    for f in files {
        let text = bytes_of(&f).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        for l in text.lines() {
            let w: Vec<&str> = l.split(' ').collect();
            let giver = |t: &str| u64::from_str_radix(t, 16).ok().filter(|g| *g != 0);
            let (mark, n) = match w[..] {
                ["found", g, m] => (m, giver(g).map(Note::Found)),
                ["saved", g, n, m] => (m, giver(g).zip(n.parse().ok()).map(Note::Saved)),
                _ => continue,
            };
            out.entry(mark.into()).or_default().extend(n)
        }
    }
    out
}
/// One of two that are to be joined: the film, with the numbers of its saves, and the hashes of files that it is, or is made from, whatever is noted (`Document::for_joining`).
pub struct Side<'a> {
    pub film: &'a Project,
    pub files: Vec<u64>,
}
/// The state that two of a film were made from: the newest of those that are there of which it is known that both come from it. None: nobody knows. `also`: files that may hold
/// one besides what lies in its folder of states.
pub fn parted(film: &Path, ours: &Side, theirs: &Side, also: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    let noted = notes(film);
    let beside = folder(film).into_iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten()).map(|e| e.path()).filter(|f| f.extension().is_some_and(|x| x == "pounce"));
    let time = |f: &Path| when(f).or_else(|| Some(std::fs::metadata(f).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs()));
    let mut files: Vec<PathBuf> = beside.chain(also).collect();
    files.sort_by_cached_key(|f| time(f));
    let mut seen = std::collections::HashSet::new();
    // (its file, its hash, and what is noted of it)
    let mut best: Option<(PathBuf, u64, &[Note])> = None;
    for f in files {
        let Some(b) = bytes_of(&f) else { continue };
        let hash = hash64(&b, 0);
        if !seen.insert(hash) {
            continue;
        }
        let of = noted.get(&mark(&b)).map(Vec::as_slice).unwrap_or_default();
        // (a film comes from a state)
        let comes = |x: &Side, (hash, of): (u64, &[Note])| x.files.contains(&hash) || of.iter().any(|n| match n {
            Note::Found(g) => x.film.origins.givers().any(|o| o == *g),
            Note::Saved(s) => x.film.origins.number(*s).is_some(),
        });
        if !comes(ours, (hash, of)) || !comes(theirs, (hash, of)) {
            continue;
        }
        let Some(s) = crate::serialize::load_project(&f).ok().filter(|s| s.uuid == ours.film.uuid) else { continue };
        // (one that comes from the other one is the newer one)
        if best.as_ref().is_none_or(|b| comes(&Side { film: &s, files: vec![hash] }, (b.1, b.2))) {
            best = Some((f, hash, of))
        }
    }
    best.map(|b| b.0)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_of_copies() {
        for n in ["Film (Ann's conflicted copy 2026-12-07)", "Film (conflicted copy)", "Film (Case Conflict)", "Film (安的冲突副本 2026-12-07)", "Film [Conflict]", "Film.sync-conflict-20261207-101112-ABCDEFG", "Film (1)", "Film 2", "Film_conflict-20261207"] {
            assert!(is_copy_of("Film", n), "{n}");
        }
        for n in ["Film", "Film copy", "Film 2026", "Film v2", "Filmography", "Film (final)", "Film 1", "Other (1)", "Film-other"] {
            assert!(!is_copy_of("Film", n), "{n}");
        }
    }
    /// The states of a computer make room in the order in which they were kept: many in one second, and while its clock goes back.
    #[test]
    fn states_are_in_their_order() {
        let d = std::env::temp_dir().join(format!("pn-synced-order-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let mut names = vec![];
        for now in [1000, 1000, 1000, 400, 401, 5000, 5000] {
            let n = format!("{}-{}.pounce", begins_at(&d, now), short(&crate::doc::new_uuid()));
            std::fs::write(d.join(&n), "x").unwrap();
            names.push(n)
        }
        assert!(names.is_sorted() && when(Path::new(&names[6])) == Some(5001), "{names:?}");
        // (a name that nobody here has given is in nobody's way)
        std::fs::write(d.join(format!("{}-99999999999999999-x.pounce", short(crate::claims::mac()))), "x").unwrap();
        assert!(begins_at(&d, 6000).ends_with("-000000006000"), "{}", begins_at(&d, 6000));
        let _ = std::fs::remove_dir_all(&d);
        // a film that came from another computer, and was opened and saved here many times in a second: that state stays
        let d = std::env::temp_dir().join(format!("pn-synced-came-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for round in 0..20 {
            let film = d.join(format!("Film {round}.pounce"));
            let save = |text: &str, o: &str, n: i64| {
                note(&film, o, None, (7, n as _), text.as_bytes(), &[]).unwrap();
                std::fs::write(&film, text).unwrap();
            };
            // (what was there at first, which this computer wrote with no note)
            std::fs::write(&film, "begun").unwrap();
            let o = crate::doc::new_uuid();
            keep_base(&film, &o).unwrap();
            save("ours", &o, 1);
            std::fs::write(&film, "theirs").unwrap();
            for i in 0..6 {
                let o = crate::doc::new_uuid();
                keep_base(&film, &o).unwrap();
                save(&format!("ours {i}"), &o, 2 + i)
            }
            let held: Vec<String> = own(&bases(&film), ".pounce").iter().map(|f| std::fs::read_to_string(f).unwrap()).collect();
            assert_eq!(held, ["begun", "theirs", "ours 2", "ours 3", "ours 4"], "round {round}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn folders_that_are_kept() {
        let h = home_dir();
        for (p, n) in [("Library/Mobile Documents/com~apple~CloudDocs/Films/a.pounce", "iCloud Drive"), ("Library/CloudStorage/Dropbox/a.pounce", "Dropbox"), ("Library/CloudStorage/GoogleDrive-a@b.c/My Drive/a.pounce", "Google Drive"), ("Library/CloudStorage/OneDrive-Personal/a.pounce", "OneDrive"), ("Dropbox/x/a.pounce", "Dropbox")] {
            assert_eq!(keeper(&h.join(p)).as_deref(), Some(n), "{p}");
        }
        assert_eq!(keeper(&h.join("Movies/a.pounce")), None);
        let d = std::env::temp_dir().join(format!("pn-synced-{}", std::process::id()));
        std::fs::create_dir_all(d.join("a/b")).unwrap();
        assert_eq!(keeper(&d.join("a/b/f.pounce")), None);
        std::fs::create_dir_all(d.join(".stfolder")).unwrap();
        assert_eq!(keeper(&d.join("a/b/f.pounce")).as_deref(), Some("Syncthing"));
        let f = d.join("a/m.mov");
        assert_eq!(here(&f, 100), Here::Gone);
        std::fs::write(d.join("a/.m.mov.icloud"), "x").unwrap();
        assert_eq!(here(&f, 100), Here::Cloud(100));
        std::fs::write(&f, [0; 40]).unwrap();
        assert_eq!((here(&f, 100), here(&f, 40), here(&f, 0)), (Here::Coming(40), Here::Whole(40), Here::Whole(40)));
        lie_in_the_cloud(&[f.clone()]);
        assert_eq!(here(&f, 100), Here::Cloud(100));
        lie_in_the_cloud(&[]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
