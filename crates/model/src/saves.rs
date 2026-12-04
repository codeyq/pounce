//! Whose the states are that lie beside a film, and where a film is. A film is known by its `uuid`: not by its name, which may be given away.
//!
//! - The states of a film that were replaced lie in a folder of its own beside it: `.film.pounce.saves`, or, when that is another one's, with the
//!   film's identity in the name: `.film.pounce.<uuid>.saves`. Nobody writes into the folder of another film.
//! - `of` in there says whose it is: its uuid, the name of its file, and which file that was after the last save (number and content). So it is found when
//!   the film was renamed or moved while it was closed, and comes along with the next save; and another copy of the same template, which has the same
//!   uuid, does not take it for its own. Folders of versions before have no `of`: their states say whose they are.
//! - The library remembers where a film has been (`Films/<uuid>`): what it left in another folder is found there.
use crate::identity::identity;
use crate::line::Line;
use crate::whose::{From, Whose};
use pn_base::*;
use std::collections::BTreeSet;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Says whose a folder is: uuid, name of the film's file, its number.
pub(crate) const OF: &str = "of";
/// A name of a file, in bytes.
const LONGEST: usize = 255;

// ------------------------------------------------------------------ names
fn folder_name(film: &str, uuid: Option<&str>) -> String {
    beside(film, &uuid.map_or(".saves".to_string(), |u| format!(".{u}.saves")))
}
/// The hidden name beside a film that ends like that.
pub(crate) fn beside(film: &str, tail: &str) -> String {
    if 1 + film.len() + tail.len() <= LONGEST {
        return format!(".{film}{tail}");
    }
    // a long name is cut, and differs from others that begin alike
    let mark = format!("~{:08x}", hash64(film.as_bytes(), 0) as u32);
    let mut cut = LONGEST - 1 - tail.len() - mark.len();
    while !film.is_char_boundary(cut) {
        cut -= 1
    }
    format!(".{}{mark}{tail}", &film[..cut])
}
fn name(film: &Path) -> String {
    film.file_name().unwrap_or_default().to_string_lossy().into_owned()
}
/// The folder that a film has when nobody else has it.
pub fn first(film: &Path) -> PathBuf {
    film.with_file_name(folder_name(&name(film), None))
}
/// Where they were in versions before: by the name without its ending, so that `film.v1` and `film.v2` had one together. Read, and never written.
pub fn shared(film: &Path) -> PathBuf {
    film.with_file_name(format!(".{}.backups", film.file_stem().unwrap_or_default().to_string_lossy()))
}
/// A folder of states by its name.
fn is_folder(dir: &Path) -> bool {
    let n = name(dir);
    n.starts_with('.') && (n.ends_with(".saves") || n.ends_with(".backups"))
}

// ------------------------------------------------------------------ whose it is
/// A file as it was: its number, and its content.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub(crate) struct Seen {
    pub ino: u64,
    pub hash: u64,
}
impl Seen {
    pub fn of(bytes: &[u8], ino: u64) -> Seen {
        Seen { ino, hash: hash64(bytes, 0) }
    }
    pub fn text(&self) -> String {
        format!("{} {:016x}", self.ino, self.hash)
    }
}
/// The film that writes, as it was read or written last by who has it open.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Film<'a> {
    pub path: &'a Path,
    pub uuid: &'a str,
    pub seen: Option<Seen>,
    /// What is written comes from a state in this folder.
    pub from: Option<&'a Path>,
}
impl<'a> Film<'a> {
    pub fn at(path: &'a Path, uuid: &'a str) -> Film<'a> {
        Film { path, uuid, seen: None, from: None }
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Of {
    uuid: String,
    film: String,
    /// The film's file after the last save, and before it: whichever of them a process that died has left.
    pub seen: Vec<Seen>,
    /// The film's file when the folder was made: what another one was signed with last is an earlier part of the same.
    pub begun: Option<Seen>,
}
fn of(dir: &Path) -> Option<Of> {
    let t = pn_base::bounded::text(&dir.join(OF), pn_base::bounded::DOCUMENT).ok()?;
    let mut l = t.lines();
    let uuid = l.next().filter(|u| crate::doc::safe_uuid(u))?.to_string();
    let film = l.next().unwrap_or_default().into();
    let read = |l: &str| l.split_once(' ').and_then(|(i, h)| Some(Seen { ino: i.parse().ok()?, hash: u64::from_str_radix(h, 16).ok()? }));
    let rest: Vec<&str> = l.collect();
    Some(Of { uuid, film, seen: rest.iter().filter_map(|l| read(l)).collect(), begun: rest.iter().find_map(|l| read(l.strip_prefix("begun ")?)) })
}
/// Nothing can be said of a folder that cannot be looked at: then it is nobody's.
fn shut_off(dir: &Path) -> bool {
    let denied = |e: &std::io::Error| e.kind() != std::io::ErrorKind::NotFound;
    std::fs::read_dir(dir).is_err_and(|e| denied(&e)) || pn_base::bounded::open(&dir.join(OF)).is_err_and(|e| denied(&e))
}
/// Called as in versions before, which signed none: the name says whose it is. One that has an identity in its name was always signed.
fn legacy(dir: &Path) -> bool {
    let n = name(dir);
    let tail = n.strip_suffix(".saves").and_then(|n| n.rsplit_once('.')).map_or("", |t| t.1);
    let id = tail.split_once('-').map_or(tail, |t| t.0);
    !(id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit()))
}
fn put(dir: &Path, o: &Of) {
    let seen: String = o.seen.iter().map(|s| format!("{} {:016x}\n", s.ino, s.hash)).chain(o.begun.map(|s| format!("begun {} {:016x}\n", s.ino, s.hash))).collect();
    let text = format!("{}\n{}\n{seen}", o.uuid, o.film);
    // (who dies in between has the one before)
    let part = dir.join(format!("{OF}.part"));
    if pn_base::bounded::text(&dir.join(OF), pn_base::bounded::DOCUMENT).ok().as_ref() != Some(&text) {
        let _ = std::fs::write(&part, text).and_then(|()| std::fs::rename(&part, dir.join(OF)));
        fault::step("signed");
    }
}
/// Of which films there are states in a folder.
fn films_in(dir: &Path) -> BTreeSet<String> {
    if let Some(o) = of(dir) {
        return BTreeSet::from([o.uuid]);
    }
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
    files.filter(|f| f.extension().is_some_and(|x| x == "pounce") || name(f) == crate::backups::PENDING).filter_map(|f| Some(identity(&f)?.0)).collect()
}
fn is(film: &Path, uuid: &str) -> bool {
    identity(film).is_some_and(|i| i.0 == uuid)
}
/// The film is the one that a folder is of: the very file, or the very content (another volume, what came back from elsewhere). Copies of one template
/// have one identity and are different films. A folder of a version before does not say it: then the identity decides.
fn is_of(film: &Film, dir: &Path) -> bool {
    if shut_off(dir) {
        return false;
    }
    let Some(o) = of(dir) else { return legacy(dir) };
    // one that comes back to its place, where nothing is: made from a state of that folder, or from what it held last
    let back = || nothing(film.path) && (film.from.is_some_and(|f| crate::guard::same(f, dir)) || film.seen.is_some_and(|n| o.seen.iter().any(|s| s.hash == n.hash)));
    is_file(film, dir, &o) || back() || (is_content(film, &o) || went_on(film, dir, &o)) && !lives_on(film, dir, &o) && !went_away(film, dir, &o)
}
/// The file that the folder was of when it lay here was seen at another place since: what lies here now is something else, whatever it holds. (A folder
/// that was copied along says that it lay elsewhere.)
fn went_away(film: &Film, dir: &Path, o: &Of) -> bool {
    let Some(volume) = sys::volume(film.path).filter(|_| line(dir).is_at(film.path)) else { return false };
    last(film.uuid).is_some_and(|v| v.iter().any(|e| e.volume == volume && e.seen.ino != 0 && o.seen.iter().any(|s| s.ino == e.seen.ino) && e.path != film.path && !crate::guard::same(&e.path, film.path)))
}
/// What the folder says of the film's past.
pub(crate) fn line(dir: &Path) -> Line {
    Line::of(dir, of(dir).as_ref())
}
/// The folder was of this very file after the last save.
pub(crate) fn is_the_file(film: &Film, dir: &Path) -> bool {
    of(dir).is_some_and(|o| is_file(film, dir, &o))
}
/// It lies where the film lay, under another number and with another content: it is the film, when it holds an older state of it (a backup of the disk, a
/// version control system), or when a version of Pounce that signs nothing has saved it since, which keeps its states by the name.
fn went_on(film: &Film, dir: &Path, o: &Of) -> bool {
    let l = line(dir);
    if dir.parent() != film.path.parent() || !l.is_at(film.path) && (l.at.is_some() || o.film != name(film.path)) {
        return false;
    }
    let older = || pn_base::bounded::read(film.path, pn_base::bounded::PROJECT).is_ok_and(|b| l.at.is_some() && l.has(hash64(&b, 0)));
    // (it keeps them in the folder of that name, whosever that is, or in the one of versions before that)
    let signed = crate::line::written(dir).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    let turned = |f: &Path| std::fs::metadata(f).ok().map(|m| std::time::Duration::new(m.ctime().max(0) as u64, m.ctime_nsec() as u32));
    let since = |f: PathBuf| turned(&f).is_some_and(|t| signed.is_some_and(|s| t > s)) && is(&f, film.uuid);
    older() || since(dir.join("1.pounce")) || since(shared(film.path).join("1.pounce"))
}
/// The very file, by its number: or the one that who has the film open has read or written last, unless that goes on under another name.
fn is_file(film: &Film, dir: &Path, o: &Of) -> bool {
    let Ok(dev) = std::fs::metadata(dir).map(|m| m.dev()) else { return false };
    let has = |n: u64| n != 0 && o.seen.iter().any(|s| s.ino == n);
    let aside = |n: u64| sys::file_by_number(dev, n).is_some_and(|f| is(&f, film.uuid) && !crate::guard::same(&f, film.path));
    std::fs::metadata(film.path).is_ok_and(|m| m.dev() == dev && has(m.ino())) || film.seen.is_some_and(|s| has(s.ino) && !aside(s.ino))
}
fn is_content(film: &Film, o: &Of) -> bool {
    pn_base::bounded::read(film.path, pn_base::bounded::PROJECT).is_ok_and(|b| o.seen.iter().any(|s| s.hash == hash64(&b, 0)))
}
/// The very file is somewhere else: this one is a copy of it. (One that has its folder there was copied together with it.)
fn lives_on(film: &Film, dir: &Path, o: &Of) -> bool {
    let Ok(dev) = std::fs::metadata(dir).map(|m| m.dev()) else { return false };
    o.seen.iter().filter(|s| s.ino != 0).any(|s| {
        let Some(f) = sys::file_by_number(dev, s.ino).filter(|f| is(f, &o.uuid) && !crate::guard::same(f, film.path)) else { return false };
        let has = |d: PathBuf| d != dir && of(&d).is_some_and(|x| x.seen.iter().any(|y| y.ino == s.ino));
        !called(&Film::at(&f, &o.uuid)).into_iter().any(has)
    })
}
fn nothing(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}
/// A file was deleted or moved away: it is not there, and where it was can be looked at. A disk that is not connected, or rights that somebody does not
/// have, are no deletion.
pub fn gone(p: &Path) -> bool {
    let mut at = p.components();
    let disk = (at.next(), at.next(), at.next());
    let unplugged = match disk {
        (_, Some(v), Some(d)) if v.as_os_str() == "Volumes" => nothing(&Path::new("/Volumes").join(d)),
        _ => false,
    };
    nothing(p) && !unplugged
}
/// The film that a folder is of, beside it.
pub fn film_of(dir: &Path) -> PathBuf {
    let n = name(dir);
    let n = match of(dir) {
        Some(o) if !o.film.is_empty() => o.film,
        _ if n.ends_with(".backups") => format!("{}.pounce", n.trim_start_matches('.').trim_end_matches(".backups")),
        _ => n.strip_prefix('.').unwrap_or(&n).trim_end_matches(".saves").to_string(),
    };
    dir.with_file_name(n)
}
/// The names that the folder of a film can have: the first of them, when nobody else has it.
fn names(film: &Film) -> impl Iterator<Item = PathBuf> {
    let (path, uuid) = (film.path.to_path_buf(), if crate::doc::safe_uuid(film.uuid) { film.uuid.to_string() } else { format!("{:016x}", hash64(film.uuid.as_bytes(), 1)) });
    (0..100_000).map(move |k| match k {
        0 => first(&path),
        1 => path.with_file_name(folder_name(&name(&path), Some(&uuid))),
        k => path.with_file_name(folder_name(&name(&path), Some(&format!("{uuid}-{k}")))),
    })
}
/// The folders that are called as one of this film can be.
pub(crate) fn called(film: &Film) -> Vec<PathBuf> {
    let dir = film.path.parent().unwrap_or(Path::new("/"));
    let mut v: Vec<PathBuf> = names(film).take(2).filter(|d| d.is_dir()).collect();
    let safe = if crate::doc::safe_uuid(film.uuid) { film.uuid.to_string() } else { return v };
    for d in folders(Some(dir)) {
        let n = name(&d);
        let k = n.strip_suffix(".saves").and_then(|n| n.rsplit_once(&format!("{safe}-"))).map_or("", |x| x.1);
        if !k.is_empty() && k.bytes().all(|c| c.is_ascii_digit()) && n == folder_name(&name(film.path), Some(&format!("{safe}-{k}"))) && !v.contains(&d) {
            v.push(d)
        }
    }
    v
}
fn owns(film: &Film, dir: &Path) -> bool {
    dir.is_dir() && is_of(film, dir) && {
        let v = films_in(dir);
        v.is_empty() || v.len() == 1 && v.contains(film.uuid)
    }
}
/// Its own folder, if it has one: of those that say so, else one that nobody has.
pub(crate) fn own(film: &Film) -> Option<PathBuf> {
    // (nearly always, and this is asked several times with every save)
    let signed = |d: &Path| of(d).is_some_and(|o| o.uuid == film.uuid && is_file(film, d, &o)) && owns(film, d);
    if let Some(d) = names(film).take(2).find(|d| d.is_dir() && signed(d) && sys::may_write(d)) {
        return Some(d);
    }
    let mut v: Vec<PathBuf> = called(film).into_iter().filter(|d| owns(film, d)).collect();
    // (one that cannot be written has been gone on from)
    v.sort_by_key(|d| !sys::may_write(d));
    // (one that was left elsewhere and is the very file's comes before what only may be its own)
    if !v.is_empty() && !v.iter().any(|d| signed(d)) && left(film).iter().any(|d| is_the_file(film, d)) {
        return None;
    }
    v.iter().find(|d| signed(d)).or(v.iter().find(|d| of(d).is_some())).or(v.iter().find(|d| !films_in(d).is_empty())).or(v.first()).cloned()
}
/// What earlier parts of its states say, where they are on another volume: there the number is another one.
pub(crate) fn earlier_lines(film: &Film) -> Vec<Line> {
    let Some(dir) = own(film) else { return vec![] };
    let v = [left(film), called(film)].concat();
    let (volume, begun) = (sys::volume(&dir), of(&dir).and_then(|o| o.begun));
    earlier(film, &v).into_iter().filter(|d| sys::volume(d) != volume || begun.is_some_and(|b| of(d).is_some_and(|o| o.seen.contains(&b)))).map(|d| line(&d)).collect()
}
/// Earlier parts of its states: its own folder was begun from what one of them was signed with last (it is on another volume, or could not be read then),
/// that one from another, and no other film is the one that they are of.
fn earlier(film: &Film, of_these: &[PathBuf]) -> BTreeSet<PathBuf> {
    let begun = |d: &Path| of(d).and_then(|o| o.begun).map(|b| b.hash);
    let (mut v, mut next) = (BTreeSet::new(), own(film).and_then(|d| begun(&d)));
    let mut others: Option<Vec<PathBuf>> = None;
    while let Some(hash) = next.take() {
        let Some(d) = of_these.iter().find(|d| !v.contains(*d) && !shut_off(d) && of(d).is_some_and(|o| o.uuid == film.uuid && o.seen.iter().any(|s| s.hash == hash))) else { break };
        let others = others.get_or_insert_with(|| films(film.uuid, &[film.path, &film_of(d)]).into_iter().filter(|f| !crate::guard::same(f, film.path)).collect());
        if own(film).as_ref() == Some(d) || of(d).is_some_and(|o| lives_on(film, d, &o)) || others.iter().any(|f| is_of(&Film::at(f, film.uuid), d)) {
            break;
        }
        next = begun(d);
        v.insert(d.clone());
    }
    v
}
/// The folders of states in a folder.
fn folders(dir: Option<&Path>) -> Vec<PathBuf> {
    let all = dir.into_iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten());
    let mine = all.filter(|e| e.file_name().as_encoded_bytes().first() == Some(&b'.') && is_folder(Path::new(&e.file_name())));
    mine.map(|e| e.path()).filter(|d| d.is_dir()).collect()
}
/// The very files that the folders at the place of a film are of, wherever they are now.
pub(crate) fn gone_on(film: &Film) -> Vec<PathBuf> {
    let dev = |d: &Path| std::fs::metadata(d).ok().map(|m| m.dev());
    let of_this = called(film).into_iter().filter_map(|d| Some((dev(&d)?, of(&d).filter(|o| o.uuid == film.uuid)?)));
    of_this.flat_map(|(dev, o)| o.seen.into_iter().filter(|s| s.ino != 0).filter_map(move |s| sys::file_by_number(dev, s.ino))).filter(|f| is(f, film.uuid)).collect()
}
/// What a film has left where it was: folders with states of its identity, of which the film is not there any more. The newest first.
pub(crate) fn left(film: &Film) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = vec![];
    let dir = film.path.parent().unwrap_or(Path::new("/"));
    v.extend(folders(Some(dir)));
    let places: BTreeSet<PathBuf> = known(film.uuid).iter().filter_map(|k| k.parent()).filter(|d| *d != dir).map(Path::to_path_buf).collect();
    v.extend(places.iter().flat_map(|d| folders(Some(d))));
    v.extend(by_library(film));
    let here: Vec<PathBuf> = called(film).into_iter().chain([first(film.path), shared(film.path)]).collect();
    v.retain(|d| {
        !here.contains(d) && d.is_dir() && films_in(d).contains(film.uuid) && {
            let owner = film_of(d);
            let there = match identity(&owner) {
                Some((u, _)) => u == film.uuid && is_of(&Film::at(&owner, film.uuid), d),
                // (what is there and cannot be read may be it)
                None => !gone(&owner) && !of(d).is_some_and(|o| is_file(film, d, &o)),
            };
            !there
        }
    });
    let time = |d: &PathBuf| std::fs::metadata(d).and_then(|m| m.modified()).ok();
    // (one that was copied with its folder says that it lies elsewhere)
    let along = |d: &PathBuf| line(d).at.is_some_and(|a| a.1.parent() != d.parent());
    v.sort_by_cached_key(|d| (along(d), std::cmp::Reverse(time(d))));
    let mut seen = BTreeSet::new();
    v.retain(|d| seen.insert(d.clone()));
    v
}
/// Every folder with states that may be of a film, and whether they are its own: its folder first, then what it has left elsewhere, then what lies there
/// by its name, whosever it is.
pub fn all(path: &Path, uuid: Option<&str>) -> Vec<(PathBuf, bool)> {
    let mut v: Vec<(PathBuf, bool)> = vec![];
    let gone = !path.is_file();
    if let Some(uuid) = uuid {
        let film = Film::at(path, uuid);
        v.extend(own(&film).map(|d| (d, true)));
        let (left, called) = (left(&film), called(&film));
        let earlier = earlier(&film, &[&left[..], &called[..]].concat());
        v.extend(left.into_iter().map(|d| (d.clone(), is_of(&film, &d) || earlier.contains(&d))));
        v.extend(called.into_iter().map(|d| (d.clone(), gone || owns(&film, &d) || of(&d).is_none() && legacy(&d) && !shut_off(&d) || earlier.contains(&d))));
    }
    v.push((first(path), gone || uuid.is_none() || of(&first(path)).is_none() && !shut_off(&first(path))));
    v.push((shared(path), true));
    // (of others that were called like it)
    v.extend(folders(path.parent()).into_iter().filter(|d| name(d).ends_with(".saves") && film_of(d) == path).map(|d| (d, gone)));
    let mut seen = BTreeSet::new();
    v.retain(|d| d.0.is_dir() && seen.insert(d.0.clone()));
    v
}
/// It is the one that was there: the very file. What has the same content may be a copy of it, and of a version before nothing is said: then the only one
/// that it can be.
fn came_from(film: &Film, dir: &Path) -> bool {
    let o = of(dir);
    match &o {
        Some(o) if is_file(film, dir, o) => return true,
        Some(_) if !is_of(film, dir) => return false,
        _ => {}
    }
    let dirs: BTreeSet<&Path> = [film.path.parent(), dir.parent()].into_iter().flatten().collect();
    let beside = dirs.into_iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten()).map(|e| e.path()).filter(|f| f.extension().is_some_and(|x| x == "pounce"));
    let mut others = beside.chain(known(film.uuid)).filter(|f| f.is_file() && is(f, film.uuid) && !crate::guard::same(f, film.path));
    !others.any(|f| {
        let x = Film::at(&f, film.uuid);
        match &o {
            Some(o) => is_content(&x, o),
            None => own(&x).is_none(),
        }
    })
}
/// The folder that the states of a film go into, made by whoever writes there. What it has left where it was comes along.
pub(crate) fn to_write(film: &Film) -> PathBuf {
    let own = own(film);
    if let Some(d) = own.as_ref().filter(|d| sys::may_write(d)) {
        return d.clone();
    }
    let free = || {
        let to = names(film).find(|d| nothing(d)).unwrap_or_else(|| first(film.path));
        if let Some(d) = &own {
            pn_base::output::say(format!("{} cannot be written: states of {} go into {} from now on", d.display(), film.path.display(), to.display()))
        } else if let Some(d) = called(film).into_iter().find(|d| shut_off(d)) {
            pn_base::output::say(format!("{} cannot be read: until it can, states of {} go into {}", d.display(), film.path.display(), to.display()))
        }
        to
    };
    if own.is_some() {
        return free();
    }
    if let Some(from) = left(film).into_iter().find(|d| name(d).ends_with(".saves") && films_in(d).len() == 1 && came_from(film, d)) {
        let to = names(film).find(|d| nothing(d)).unwrap_or_else(|| first(film.path));
        if bring(&from, &to, film) {
            return to;
        }
        pn_base::output::say(format!("states of {} up to now stay in {}: they are listed with its versions", film.path.display(), from.display()))
    }
    free()
}
fn bring(from: &Path, to: &Path, film: &Film) -> bool {
    let r = if fault::any() && fault::take(&format!("another volume {}", from.display())) { Err(std::io::Error::from_raw_os_error(18)) } else { sys::rename_new(from, to) };
    match r {
        Ok(()) => {
            fault::step("brought");
            logi!("project", "{} is {} now", from.display(), to.display());
            match of(to) {
                Some(o) => put(to, &Of { film: name(film.path), ..o }),
                // (of a version before: a folder with an identity in its name that says nothing would be nobody's)
                None if crate::doc::safe_uuid(film.uuid) => {
                    let seen = pn_base::bounded::read(film.path, pn_base::bounded::PROJECT).ok().zip(std::fs::metadata(film.path).ok()).map(|(b, m)| Seen::of(&b, m.ino()));
                    put(to, &Of { uuid: film.uuid.into(), film: name(film.path), seen: seen.into_iter().collect(), begun: None })
                }
                None => {}
            }
            true
        }
        // (on another volume: it is found there)
        Err(e) => {
            logw!("project", "{} stays where it is: {e}", from.display());
            false
        }
    }
}
/// The film was renamed or moved while it was open.
pub(crate) fn follow(was: &Path, film: &Film) {
    let old = Film { path: was, ..*film };
    if own(film).is_some() || is(was, film.uuid) && own(&Film::at(was, film.uuid)).is_some() {
        return;
    }
    if let Some(from) = own(&old).filter(|d| films_in(d).contains(film.uuid)) {
        if let Some(to) = names(film).find(|d| nothing(d)) {
            bring(&from, &to, film);
        }
    }
}
/// A film that nobody has open, before it is moved, renamed or written anew by its name (the project manager).
pub struct Moving {
    uuid: String,
    from: PathBuf,
    dir: Option<PathBuf>,
    /// How it was.
    was: Option<Seen>,
}
impl Moving {
    pub fn of(film: &Path) -> Option<Moving> {
        let (uuid, _) = identity(film)?;
        let dir = own(&Film::at(film, &uuid)).filter(|d| films_in(d).contains(&uuid));
        let was = pn_base::bounded::read(film, pn_base::bounded::PROJECT).ok().zip(std::fs::metadata(film).ok()).map(|(b, m)| Seen::of(&b, m.ino()));
        Some(Moving { uuid, from: film.into(), dir, was })
    }
    /// It lies at `to` now, as it stays: its states are there, too, and know it. `copy` takes them to another volume.
    pub fn done(self, to: &Path, copy: &dyn Fn(&Path, &Path)) {
        let film = Film::at(to, &self.uuid);
        if let Some(from) = &self.dir {
            let dir = if to == self.from {
                from.clone()
            } else {
                // (what has that name already is somebody else's)
                let Some(dir) = names(&film).find(|d| std::fs::symlink_metadata(d).is_err()) else { return };
                if !bring(from, &dir, &film) {
                    copy(from, &dir)
                }
                dir
            };
            if let (Ok(b), Ok(m)) = (pn_base::bounded::read(to, pn_base::bounded::PROJECT), std::fs::metadata(to)) {
                // (it is the film that the folder was of, whoever wrote it anew: nothing in its line becomes another file's)
                sign_as(&dir, &film, Seen::of(&b, m.ino()), self.was, Some(true));
                shut(&dir, &m)
            }
        }
        remember(to, &self.uuid);
        if let (Ok(b), Ok(m)) = (pn_base::bounded::read(to, pn_base::bounded::PROJECT), std::fs::metadata(to)) {
            seen(to, &self.uuid, Seen::of(&b, m.ino()), self.was)
        }
    }
}
/// Before something takes the place of the film: whose the folder is, how the film is going to be, and how it was. Whatever a process that dies leaves
/// of it is known.
pub(crate) fn sign(dir: &Path, film: &Film, now: Seen, was: Option<Seen>) {
    sign_as(dir, film, now, was, None)
}
/// `same`: whether it is known to be the file that the folder was of.
fn sign_as(dir: &Path, film: &Film, now: Seen, was: Option<Seen>, same: Option<bool>) {
    if dir.is_dir() && crate::doc::safe_uuid(film.uuid) {
        let o = of(dir);
        let same = same.unwrap_or_else(|| o.as_ref().is_none_or(|o| is_file(film, dir, o)));
        // (before it says that it is this file's)
        crate::line::add(dir, film, o.as_ref(), now, was, same);
        put(dir, &Of { uuid: film.uuid.into(), film: name(film.path), seen: std::iter::once(now).chain(was).collect(), begun: o.and_then(|o| o.begun) })
    }
}
/// A folder that was just made, or says nothing yet: before anything is put there.
pub(crate) fn sign_new(dir: &Path, film: &Film) {
    if of(dir).is_none()
        && crate::doc::safe_uuid(film.uuid)
        && let (Ok(b), Ok(m)) = (pn_base::bounded::read(film.path, pn_base::bounded::PROJECT), std::fs::metadata(film.path))
    {
        let seen = Seen::of(&b, m.ino());
        put(dir, &Of { uuid: film.uuid.into(), film: name(film.path), seen: vec![seen], begun: Some(seen) });
        crate::line::begin(dir, film.path, seen)
    }
}
/// Who may read, and change, the film may do so with its states; nobody else. (What somebody has closed stays closed.)
pub(crate) fn shut(dir: &Path, film: &std::fs::Metadata) {
    let mode = film.permissions().mode() & 0o777;
    let mode = mode | (mode & 0o444) >> 2 | 0o700;
    if std::fs::metadata(dir).is_ok_and(|d| d.permissions().mode() & 0o777 != mode && d.permissions().mode() & 0o200 != 0) {
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode));
    }
}

// ------------------------------------------------------------------ where a film is
fn places(uuid: &str) -> PathBuf {
    support_dir().join("Films").join(uuid)
}
/// Folders and entries of the library that were read (a test counts them).
static LOOKED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
#[doc(hidden)]
pub fn looked() -> u64 {
    LOOKED.load(std::sync::atomic::Ordering::Relaxed)
}
pub(crate) fn look(n: usize) {
    LOOKED.fetch_add(n as u64, std::sync::atomic::Ordering::Relaxed);
}
/// The names of the folders in `Projects` of the library, which begin with the identity of a project. Read again only when one came or went: a library
/// grows with every project there ever was, and is asked with every look for a film.
pub fn projects() -> std::sync::Arc<BTreeSet<String>> {
    type Read = (std::time::SystemTime, std::sync::Arc<BTreeSet<String>>);
    static READ: std::sync::Mutex<std::collections::BTreeMap<PathBuf, Read>> = std::sync::Mutex::new(std::collections::BTreeMap::new());
    let dir = support_dir().join("Projects");
    // (looked at before it is read: what comes meanwhile is found the next time)
    let time = std::fs::metadata(&dir).and_then(|m| m.modified()).ok();
    if let Some(r) = READ.lock().unwrap_or_else(|e| e.into_inner()).get(&dir).filter(|r| Some(r.0) == time) {
        return r.1.clone();
    }
    let v: BTreeSet<String> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    look(v.len());
    let v = std::sync::Arc::new(v);
    // (a volume that counts whole seconds, or hundredths, does not say what came in the same one)
    let told = |t: &std::time::SystemTime| t.duration_since(std::time::UNIX_EPOCH).is_ok_and(|d| d.subsec_nanos() != 0) && t.elapsed().is_ok_and(|a| a.as_millis() > 50);
    if let Some(t) = time.filter(told) {
        let mut g = READ.lock().unwrap_or_else(|e| e.into_inner());
        if g.len() >= 64 {
            g.clear()
        }
        g.insert(dir, (t, v.clone()));
    }
    v
}
/// The folders there of a project: those of its places, and of copies of it.
pub fn projects_of(uuid: &str) -> Vec<PathBuf> {
    let dir = support_dir().join("Projects");
    projects().range(uuid.to_string()..).take_while(|n| n.starts_with(uuid)).filter(|n| n.len() == uuid.len() || n[uuid.len()..].starts_with('-')).map(|n| dir.join(n)).collect()
}
/// Where a film has been, the last place first.
fn known(uuid: &str) -> Vec<PathBuf> {
    if !crate::doc::safe_uuid(uuid) {
        return vec![];
    }
    let mut v: Vec<PathBuf> = std::fs::read_to_string(places(uuid)).unwrap_or_default().lines().map(PathBuf::from).collect();
    // of versions before, and of the window
    for d in projects_of(uuid) {
        look(1);
        v.extend(std::fs::read_to_string(d.join("path")).ok().filter(|p| !p.is_empty()).map(PathBuf::from))
    }
    let mut seen = BTreeSet::new();
    v.retain(|p| p.is_absolute() && seen.insert(p.clone()));
    v
}
/// It is there: for the day on which it is somewhere else.
pub(crate) fn remember(film: &Path, uuid: &str) {
    let Some(f) = film.to_str().filter(|f| film.is_absolute() && !f.contains('\n') && crate::doc::safe_uuid(uuid)) else { return };
    let at = places(uuid);
    let was = std::fs::read_to_string(&at).unwrap_or_default();
    if was.lines().next() == Some(f) {
        return;
    }
    let lines: Vec<&str> = std::iter::once(f).chain(was.lines().filter(|l| *l != f)).take(2000).collect();
    // (not worth to wait for the disk)
    let part = at.with_extension(format!("{}.part", std::process::id()));
    let _ = std::fs::create_dir_all(at.parent().unwrap_or(Path::new("/"))).and_then(|()| std::fs::write(&part, lines.join("\n") + "\n")).and_then(|()| std::fs::rename(&part, &at));
}
/// A file of a film, when it was last read or written here: a library knows by it where a film went that nobody has opened there.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Last {
    pub volume: String,
    pub seen: Seen,
    /// The number of its folder of states, 0: it had none.
    pub dir: u64,
    pub path: PathBuf,
}
fn lasts(uuid: &str) -> PathBuf {
    support_dir().join("Films").join(format!("{uuid}.files"))
}
/// None: a version before has kept none.
pub(crate) fn last(uuid: &str) -> Option<Vec<Last>> {
    if !crate::doc::safe_uuid(uuid) {
        return None;
    }
    let one = |l: &str| {
        let mut p = l.splitn(5, ' ');
        let (volume, ino, hash, dir, path) = (p.next()?, p.next()?.parse().ok()?, u64::from_str_radix(p.next()?, 16).ok()?, p.next()?.parse().ok()?, p.next()?);
        Some(Last { volume: volume.into(), seen: Seen { ino, hash }, dir, path: path.into() })
    };
    Some(std::fs::read_to_string(lasts(uuid)).ok()?.lines().filter_map(one).collect())
}
/// The file of a film was read, or written (`was`: the one that it has replaced).
pub(crate) fn seen(film: &Path, uuid: &str, now: Seen, was: Option<Seen>) {
    let Some(f) = film.to_str().filter(|f| film.is_absolute() && !f.contains('\n') && crate::doc::safe_uuid(uuid)) else { return };
    let volume = sys::volume(film).unwrap_or_else(|| "-".into());
    let mut v = last(uuid).unwrap_or_default();
    let before = v.clone();
    let dir = own(&Film::at(film, uuid)).and_then(|d| Some(std::fs::metadata(d).ok()?.ino()));
    // (where files have no numbers that count it is the place)
    let same = |e: &Last| e.volume == volume && if volume == "-" { e.path == film } else { e.seen.ino == now.ino || was.is_some_and(|w| w.ino != 0 && w.ino == e.seen.ino) };
    // (one that was moved alone has its folder where it was)
    let dir = dir.or(before.iter().find(|e| same(e)).map(|e| e.dir)).unwrap_or(0);
    let one = Last { volume: volume.clone(), seen: now, dir, path: f.into() };
    if before.contains(&one) && before.iter().filter(|e| same(e)).count() == 1 {
        return;
    }
    v.retain(|e| !same(e));
    v.insert(0, one);
    let text: String = v.iter().take(2000).map(|e| format!("{} {} {} {}\n", e.volume, e.seen.text(), e.dir, e.path.display())).collect();
    let at = lasts(uuid);
    let part = at.with_extension(format!("{}.part", std::process::id()));
    let _ = std::fs::create_dir_all(at.parent().unwrap_or(Path::new("/"))).and_then(|()| std::fs::write(&part, text)).and_then(|()| std::fs::rename(&part, &at));
}
/// The folder of states of this very file, wherever that is now.
fn by_library(film: &Film) -> Option<PathBuf> {
    let (volume, m) = (sys::volume(film.path)?, std::fs::metadata(film.path).ok()?);
    let e = last(film.uuid)?.into_iter().find(|e| e.volume == volume && e.seen.ino == m.ino() && e.dir != 0)?;
    sys::folder_by_number(m.dev(), e.dir).filter(|d| is_folder(d) && is_the_file(film, d))
}
/// Where those files are now which are not where they were, of the volumes that are there.
pub(crate) fn moved(v: &[Last], uuid: &str) -> Vec<PathBuf> {
    use std::collections::BTreeMap;
    let mut devs: BTreeMap<&str, Option<u64>> = BTreeMap::new();
    let mut out = vec![];
    for e in v.iter().filter(|e| e.volume != "-" && e.seen.ino != 0) {
        let there = e.path.ancestors().find_map(|p| std::fs::metadata(p).ok().map(|m| (p, m.dev())));
        let dev = *devs.entry(&e.volume).or_insert_with(|| there.filter(|t| sys::volume(t.0).as_deref() == Some(&e.volume)).map(|t| t.1));
        let Some(dev) = dev else {
            // (another place of that volume may be there)
            devs.remove(e.volume.as_str());
            continue;
        };
        if std::fs::metadata(&e.path).is_ok_and(|m| (m.dev(), m.ino()) == (dev, e.seen.ino)) {
            continue;
        }
        out.extend(sys::file_by_number(dev, e.seen.ino).filter(|f| is(f, uuid)))
    }
    out
}
/// A copy that Pounce has made of a film keeps its identity when it is made again.
fn copy_of(uuid: &str) -> PathBuf {
    support_dir().join("Films").join(format!("{uuid}.copy"))
}
/// The identity of a copy of the film `of` at this place: that of the one which is there, when it is a copy of it as well, else a new one.
pub fn copy_uuid(path: &Path, of: &str) -> String {
    let there = identity(path).map(|i| i.0).filter(|u| crate::doc::safe_uuid(u) && std::fs::read_to_string(copy_of(u)).is_ok_and(|t| t.trim() == of));
    there.unwrap_or_else(crate::new_uuid)
}
/// It was made.
pub fn copied(uuid: &str, of: &str) {
    if crate::doc::safe_uuid(uuid) && crate::doc::safe_uuid(of) {
        let at = copy_of(uuid);
        let _ = std::fs::create_dir_all(at.parent().unwrap_or(Path::new("/"))).and_then(|()| std::fs::write(at, of));
    }
}
/// Where the film with this identity is now: where it was when it is still there, else wherever it was seen or lies beside.
pub fn now(uuid: &str, was: &Path) -> Vec<PathBuf> {
    if is(was, uuid) {
        return vec![was.into()];
    }
    // (it may be there, and cannot be looked at)
    if identity(was).is_none() && !gone(was) {
        return vec![];
    }
    films(uuid, &[was])
}
/// Every film with this identity that is known: beside these places, and where the library remembers one.
pub fn films(uuid: &str, near: &[&Path]) -> Vec<PathBuf> {
    let dirs: BTreeSet<&Path> = near.iter().filter_map(|n| n.parent()).collect();
    let beside = dirs.into_iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten()).map(|e| e.path()).filter(|f| f.extension().is_some_and(|x| x == "pounce"));
    let mut v: Vec<PathBuf> = vec![];
    for f in beside.chain(known(uuid)).filter(|f| f.is_file() && is(f, uuid)) {
        if !v.iter().any(|x| crate::guard::same(x, &f)) {
            v.push(f)
        }
    }
    v
}
// ------------------------------------------------------------------ what is no film
/// What lies somewhere because Pounce keeps it: it is opened as a copy, and nothing is saved into it.
#[derive(Clone, Debug, PartialEq)]
pub enum Kept {
    /// A state that was replaced.
    Backup,
    /// A state of the library.
    Version,
    /// What somebody has not saved.
    Work,
    /// Saved by who took it up, or thrown away.
    Removed,
}
/// What a file is by the place where it lies.
pub fn kept(file: &Path) -> Option<Kept> {
    let file = std::fs::canonicalize(file).unwrap_or_else(|_| file.into());
    let dir = file.parent()?;
    if inside(&file) {
        return Some(Kept::Backup);
    }
    let home = support_dir();
    let home = std::fs::canonicalize(&home).unwrap_or(home);
    let rest = dir.strip_prefix(home).ok()?;
    let parts: Vec<String> = rest.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    match parts.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["Autosave"] => Some(Kept::Work),
        ["Removed"] => Some(Kept::Removed),
        ["Projects", _] if name(&file).starts_with("journal") => Some(Kept::Work),
        ["Projects", _, "Versions"] => Some(Kept::Version),
        _ => None,
    }
}
/// It lies in a folder of states of some film.
pub fn inside(file: &Path) -> bool {
    file.ancestors().skip(1).any(|d| {
        let n = name(d).to_lowercase();
        let saves = n.starts_with('.') && n.ends_with(".saves") && (n.contains(".pounce") || d.join(OF).is_file());
        // (a common word: one that has states, or is called like a film)
        let shared = n.starts_with('.') && n.ends_with(".backups") && (film_of(d).is_file() || !films_in(d).is_empty());
        saves || shared
    })
}
/// What is known of a thing that is kept.
#[derive(Clone, Debug)]
pub struct Found {
    pub kept: Kept,
    pub uuid: String,
    pub name: String,
    /// Seconds since 1970: the state is of that time.
    pub at: u64,
    /// The film that it is of, where it is now.
    pub film: Option<PathBuf>,
    /// Else films that it can be of: nobody can tell which, or whether it is one of them.
    pub maybe: Vec<PathBuf>,
    /// Where that was.
    pub was: Option<PathBuf>,
}
pub fn found(file: &Path) -> Option<Found> {
    let file = &std::fs::canonicalize(file).unwrap_or_else(|_| file.into());
    let (kept, (uuid, name)) = (kept(file)?, identity(file)?);
    let dir = file.parent()?;
    let was = match kept {
        Kept::Backup => file.ancestors().skip(1).find(|d| is_folder(d)).map(film_of),
        Kept::Version => std::fs::read_to_string(dir.parent()?.join("path")).ok().filter(|p| !p.is_empty()).map(PathBuf::from),
        Kept::Work | Kept::Removed => crate::unsaved::read(file).and_then(|w| w.of),
    };
    // by the number of its file, wherever that is on the volume
    let by_number = || {
        let o = of(dir).filter(|o| o.uuid == uuid)?;
        let dev = std::fs::metadata(dir).ok()?.dev();
        o.seen.iter().filter(|s| s.ino != 0).find_map(|s| sys::file_by_number(dev, s.ino)).filter(|f| is(f, &uuid))
    };
    let one = |v: Vec<PathBuf>| if v.len() == 1 { (v.into_iter().next(), vec![]) } else { (None, v) };
    let work = if matches!(kept, Kept::Work | Kept::Removed) { crate::unsaved::read(file) } else { None };
    let (film, maybe) = match (&was, by_number()) {
        // (the film that has its place may be another copy of the same template)
        (_, Some(f)) => (Some(f), vec![]),
        // (work that can be of several, or of none of them)
        (Some(w), None) if work.is_some() => {
            let begun = work.as_ref().map(|w| w.begun.clone()).unwrap_or_default();
            let all = crate::whose::judge(&From { uuid: &uuid, path: w, begun: &begun }, None);
            match all.iter().find(|f| f.1 == Whose::This) {
                Some(f) => (Some(f.0.clone()), vec![]),
                None => (None, all.into_iter().filter(|f| f.1 == Whose::Unknown).map(|f| f.0).collect()),
            }
        }
        (Some(w), _) if is(w, &uuid) => (Some(w.clone()), vec![]),
        (Some(w), None) => one(now(&uuid, w)),
        (None, None) if kept == Kept::Removed => {
            let mut v = films(&uuid, &[]);
            v.extend(moved(&last(&uuid).unwrap_or_default(), &uuid).into_iter().filter(|f| !v.iter().any(|x| crate::guard::same(x, f))).collect::<Vec<_>>());
            one(v)
        }
        (None, None) => (None, vec![]),
    };
    let at = crate::backups::named(file).unwrap_or_else(|| crate::backups::saved_at(file));
    Some(Found { kept, uuid, name, at, film, maybe, was })
}
