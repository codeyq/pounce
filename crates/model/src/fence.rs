//! Folders that a program is held to (mcp-permissions). One gate, where something is taken into a project: whatever a project names after an edit and did
//! not name before lies in those folders, whichever command, parameter, pasted text or imported list it came from. Files are found by `places`, the one
//! list of them, and besides by how they look (`is_path`) wherever nobody writes words: a new parameter that is a file is held here without being
//! thought of. What an open project names was let in once; what Pounce itself puts into it (proxies, recordings, stills, LUTs of the library) is let in.
//!
//! A project that a program opens names what it names: that is let in when Pounce has had this very file before, opened without a limit or written by
//! itself, and it named that then (`keep`: in Pounce's own folder, where no program writes), or when it lies in the folders. A person who opens a project
//! once has let it in.
use crate::guard;
use crate::model::*;
use crate::places;
use crate::records::Folders;
use parking_lot::Mutex;
use pn_base::*;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Folders that a program is held to.
#[derive(Clone, Debug, Default)]
pub struct Fence {
    folders: Vec<PathBuf>,
    /// Places of Pounce's own that it puts things of this project into.
    own: Vec<PathBuf>,
    /// Who decides about it, behind a refusal.
    whose: String,
    /// Another one that holds as well: that of whoever has set up what runs.
    also: Option<Arc<Fence>>,
}
impl Fence {
    pub fn new(folders: &[PathBuf], own: &[PathBuf], whose: &str) -> Fence {
        let plain = |v: &[PathBuf]| v.iter().map(|d| guard::plain(d)).collect();
        Fence { folders: plain(folders), own: plain(own), whose: whose.into(), also: None }
    }
    /// Both hold.
    pub fn and(self, also: Option<Arc<Fence>>) -> Fence {
        match &self.also {
            None => Fence { also, ..self },
            Some(a) => Fence { also: Some(Arc::new(Fence::clone(a).and(also))), ..self },
        }
    }
    /// What a call says: in the folders, links followed.
    pub fn may_name(&self, s: &str) -> bool {
        let f = guard::plain(&leads(s));
        self.folders.iter().any(|d| f.starts_with(d)) && !turns(s) && self.also.as_ref().is_none_or(|a| a.may_name(s))
    }
    /// One of the folders is on this disk.
    pub fn is_on(&self, disk: &str) -> bool {
        let d = guard::plain(Path::new(disk));
        // (the disk of the system holds the others' places as well)
        let here = if d == Path::new("/") { self.folders.iter().any(|f| !f.starts_with("/volumes")) } else { self.folders.iter().any(|f| f.starts_with(&d)) };
        here && self.also.as_ref().is_none_or(|a| a.is_on(disk))
    }
    fn holds(&self, s: &str) -> bool {
        let f = guard::plain(&leads(s));
        self.folders.iter().chain(&self.own).any(|d| f.starts_with(d)) && !turns(s) && self.also.as_ref().is_none_or(|a| a.holds(s))
    }
    /// The words of a refusal: the name as it was given, and nothing of what is there.
    pub fn refused(&self, s: &str) -> AnyError {
        // (by the one that does not let it in)
        if let Some(a) = self.also.as_ref().filter(|a| !a.may_name(s)) {
            return a.refused(s);
        }
        let list = self.folders.iter().map(|d| d.display().to_string()).collect::<Vec<_>>().join(", ");
        anyhow!("not allowed: {s} is in none of the folders that agents may use ({list}). {}", self.whose)
    }
}
thread_local! {
    static NOW: RefCell<Option<Arc<Fence>>> = const { RefCell::new(None) };
    static ALSO: RefCell<Vec<ProjectRef>> = const { RefCell::new(vec![]) };
    static KEPT: RefCell<Option<(String, PathBuf)>> = const { RefCell::new(None) };
}
/// Runs `f` with the limits of whoever asked for it. None: a person, or a program without a limit.
pub fn within<R>(fence: Option<Arc<Fence>>, f: impl FnOnce() -> R) -> R {
    struct Back(Option<Arc<Fence>>);
    impl Drop for Back {
        fn drop(&mut self) {
            NOW.set(self.0.take())
        }
    }
    let _back = Back(NOW.replace(fence));
    f()
}
pub fn now() -> Option<Arc<Fence>> {
    NOW.with_borrow(Clone::clone)
}
/// Runs `f`, which takes a state of the open project back that Pounce has kept of it: what that named is let in again.
pub fn again<R>(p: &Project, f: impl FnOnce() -> R) -> R {
    struct Back(Option<(String, PathBuf)>);
    impl Drop for Back {
        fn drop(&mut self) {
            KEPT.set(self.0.take())
        }
    }
    let _back = Back(KEPT.replace((!p.path.is_empty()).then(|| (p.uuid.clone(), PathBuf::from(&p.path)))));
    f()
}
/// Runs `f`, which takes back what was done since these states of the open project were: what they named is let in again.
pub fn back_to<R>(states: Vec<ProjectRef>, f: impl FnOnce() -> R) -> R {
    struct Back(Vec<ProjectRef>);
    impl Drop for Back {
        fn drop(&mut self) {
            ALSO.set(std::mem::take(&mut self.0))
        }
    }
    let _back = Back(ALSO.replace(states));
    f()
}

// ------------------------------------------------------------------ what is a file
/// Parameters and fields whose text is a file or a folder, also when it does not look like one. (The test `every_text_is_a_file_or_words` fails when a
/// text of the model is neither here nor below.)
pub const FILES: &[&str] = &["path", "lut", "look", "ir", "cover", "location", "proxy", "proxy_path", "image_path", "image", "lut_dirs", "viewer_lut", "feed_lut", "scopes_lut", "output_lut", "ocio", "dynamic_hdr_file", "subtitle_font", "base_package", "master_package"];
/// Where people write, or a list of words is chosen from: nothing there is opened. (`file_name` and the words of a name never leave their folder.)
pub const WORDS: &[&str] = &[
    "text", "texts", "name", "name_zh", "names", "title", "label", "labels", "note", "notes", "keywords", "author", "by", "resolved_by", "language", "languages", "script", "ruby", "features", "axes", "metadata", "comment", "message", "description",
    "lines", "words", "query", "glossary", "prompt", "brief", "with", "find", "about", "file_name", "prefix", "suffix", "burn_top_left", "burn_top", "burn_top_right", "burn_bottom_left", "burn_bottom", "burn_bottom_right", "burn_track", "matte", "matte_of",
    "fill_stops", "renamed", "why", "album", "reason", "page", "code", "matrix", "pick", "over", "character", "store_provider", "store_title",
    // who made a photo and whose it is, and the name in the content credentials of a movie
    "artist", "copyright", "credentials_name", "border_words",
    // what somebody agreed to whose voice is used (`Consent::purpose`, "for" in the file)
    "purpose", "for",
];
/// Parts of a project that hold words alone, whatever they are called; what a window keeps for itself; and states that were let in when they were made.
const APART: &[&str] = &["meta", "fields", "vars", "ui", "snapshots", "luts", "transcript"];
/// Text that leads somewhere on this Mac.
pub fn is_path(s: &str) -> bool {
    let s = s.trim();
    if s.contains('\n') || s.len() > 4096 {
        return false;
    }
    // ("/2" and "/=2" are arithmetic)
    let rest = s.trim_start_matches('/');
    let root = s.starts_with('/') && rest.starts_with(|c: char| c.is_alphabetic() || matches!(c, '.' | '_' | '~') || c.is_numeric() && rest.contains('/'));
    root || s == "~" || ["~/", "./", "../"].iter().any(|h| s.starts_with(h)) || s.contains("/../") || s.ends_with("/..") || s.get(..5).is_some_and(|h| h.eq_ignore_ascii_case("file:"))
}
/// A ".." behind a link: for the disk it leads somewhere else than it reads.
fn turns(s: &str) -> bool {
    let mut at = if s.trim().starts_with('/') { PathBuf::from("/") } else { std::env::current_dir().unwrap_or_default() };
    for c in Path::new(s.trim().trim_start_matches("file:")).components() {
        match c {
            std::path::Component::ParentDir => {
                if std::fs::symlink_metadata(&at).is_ok_and(|m| m.is_symlink()) {
                    return true;
                }
                at.pop();
            }
            std::path::Component::Normal(n) if n == "~" => at = home_dir(),
            std::path::Component::Normal(n) => at.push(n),
            _ => {}
        }
    }
    false
}
/// Where such a text leads.
pub fn leads(s: &str) -> PathBuf {
    let s = s.trim();
    match s.get(..5).filter(|h| h.eq_ignore_ascii_case("file:")) {
        Some(_) => abs_path(&percent(s[5..].trim_start_matches("//").trim_start_matches("localhost"))),
        None => abs_path(s),
    }
}
/// %20 and the like.
fn percent(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        match (b[i], s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(x)) => {
                out.push(x);
                i += 3
            }
            (x, _) => {
                out.push(x);
                i += 1
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
/// Texts of a tree that lead somewhere, with the name that they stand under.
pub fn texts<'a>(key: &str, v: &'a serde_json::Value, out: &mut Vec<&'a str>) {
    match v {
        serde_json::Value::String(s) if !WORDS.contains(&key) && is_path(s) => out.push(s),
        serde_json::Value::Array(a) => a.iter().for_each(|x| texts(key, x, out)),
        serde_json::Value::Object(o) => o.iter().filter(|(k, _)| !APART.contains(&k.as_str())).for_each(|(k, x)| texts(k, x, out)),
        _ => {}
    }
}
/// A list of another program that is read (EDL, XML, OTIO …): what it spells out lies in the folders, before anything of it is looked for. So the answer
/// is the same whether it is there.
pub fn spelled(list: &[u8]) -> Result<()> {
    let Some(f) = now() else { return Ok(()) };
    // (the end of an element is no path)
    let text = String::from_utf8_lossy(list).replace("</", "<");
    for part in text.split(['"', '\'', '<', '>', '\n', '\r', '\t', ',', ';', '\0']) {
        // ("* SOURCE FILE: /Volumes/A/b.mov")
        for s in [part, part.rsplit_once(": ").map_or("", |x| x.1)] {
            if is_path(s) && !f.holds(s) {
                return Err(f.refused(s.trim()));
            }
        }
    }
    Ok(())
}
/// The places of a project, and the folders that it works in.
fn places_of(p: &Project) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = places::list(p).into_keys().map(|x| x.1).collect();
    for f in [&p.folders.media, &p.folders.proxies, &p.folders.stills, &p.folders.renders, &p.folders.cache].into_iter().chain(&p.folders.shots) {
        out.extend(places::folder(p, f).map(|d| d.to_string_lossy().into_owned()))
    }
    out
}
/// Everything that a project names.
fn names(p: &Project) -> BTreeSet<String> {
    let mut out = places_of(p);
    // (its folders count from its file: they are in it)
    if let Ok(v) = serde_json::to_value(Project { folders: Folders::default(), ..p.clone() }) {
        let mut found = vec![];
        texts("", &v, &mut found);
        out.extend(found.into_iter().map(str::to_string))
    }
    out
}
/// What a film names that is none of the places that are known: text that leads somewhere on this Mac, in a field that nobody has thought of. (What other applications keep in it has no effect here.)
pub fn besides(p: &Project) -> BTreeSet<String> {
    fn without(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(o) => {
                o.shift_remove("others");
                o.values_mut().for_each(without)
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(without),
            _ => {}
        }
    }
    let Ok(mut v) = serde_json::to_value(Project { folders: Folders::default(), snapshots: vec![], ..p.clone() }) else { return Default::default() };
    without(&mut v);
    let mut found = vec![];
    texts("", &v, &mut found);
    let known = places_of(p);
    found.into_iter().filter(|s| !known.contains(*s)).map(str::to_string).collect()
}
/// What is not as it was.
fn changed(before: &Project, after: &Project) -> Project {
    let mut p = Project { snapshots: vec![], luts: vec![], ..after.clone() };
    p.media.retain(|i, m| !before.media.get(i).is_some_and(|b| Arc::ptr_eq(b, m)));
    p.comps.retain(|i, c| !before.comps.get(i).is_some_and(|b| Arc::ptr_eq(b, c)));
    p.sequences.retain(|i, s| !before.sequences.get(i).is_some_and(|b| Arc::ptr_eq(b, s)));
    if Arc::ptr_eq(&before.story, &after.story) {
        p.story = Default::default()
    }
    for (i, s) in &mut p.sequences {
        let Some(b) = before.sequences.get(i) else { continue };
        let had: HashSet<*const Clip> = b.tracks().flat_map(|t| t.clips.iter().map(Arc::as_ptr)).collect();
        let s = Arc::make_mut(s);
        for t in s.tracks_mut() {
            if t.clips.iter().any(|c| had.contains(&Arc::as_ptr(c))) {
                Arc::make_mut(t).clips.retain(|c| !had.contains(&Arc::as_ptr(c)))
            }
        }
    }
    p
}
/// Every edit, rehearsed or real: what is named now and was not lies in the folders.
pub fn check(before: &Project, after: &Project) -> Result<()> {
    let Some(f) = now() else { return Ok(()) };
    let new: Vec<String> = names(&changed(before, after)).into_iter().filter(|n| !f.holds(n)).collect();
    if new.is_empty() {
        return Ok(());
    }
    let mut had = names(before);
    // (looked up only when it matters)
    if new.iter().any(|n| !had.contains(n)) {
        had.extend(KEPT.with_borrow(Clone::clone).map(|(u, film)| known(&u, &film)).unwrap_or_default());
        ALSO.with_borrow(Clone::clone).iter().for_each(|p| had.extend(places_of(p)));
    }
    match new.iter().find(|n| !had.contains(*n)) {
        Some(n) => Err(f.refused(n)),
        None => Ok(()),
    }
}

// ------------------------------------------------------------------ projects that are opened
fn kept(uuid: &str) -> Option<PathBuf> {
    crate::doc::safe_uuid(uuid).then(|| support_dir().join("Named").join(format!("{uuid}.json")))
}
fn read(uuid: &str) -> BTreeMap<String, BTreeSet<String>> {
    kept(uuid).and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
/// What a project file named when Pounce has had it.
fn known(uuid: &str, film: &Path) -> BTreeSet<String> {
    read(uuid).remove(&*guard::plain(film).to_string_lossy()).unwrap_or_default()
}
/// A project that Pounce opens for a person: what it names outside of its own folder is known from now on.
pub(crate) fn opened(p: &Project) {
    if now().is_none() && !p.path.is_empty() {
        keep(&p.uuid, Path::new(&p.path), names(p))
    }
}
/// One that it writes: what is in it was let in.
pub(crate) fn written(p: &Project, film: &Path) -> Written {
    Written { uuid: p.uuid.clone(), film: film.into(), names: places_of(p) }
}
/// An archive of it that Pounce has written, at `film`: programs may open it as it is.
pub fn wrote(p: &Project, film: &Path) {
    written(p, film).keep()
}
pub(crate) struct Written {
    uuid: String,
    film: PathBuf,
    names: BTreeSet<String>,
}
impl Written {
    /// It has its name.
    pub fn keep(self) {
        keep(&self.uuid, &self.film, self.names)
    }
}
fn keep(uuid: &str, film: &Path, mut names: BTreeSet<String>) {
    let Some(at) = kept(uuid) else { return };
    let dir = film.parent().map(Path::to_path_buf).unwrap_or_default();
    names.retain(|s| !leads(s).starts_with(&dir));
    if names.is_empty() {
        return;
    }
    // (a save that names what the last one did writes nothing)
    static LAST: Mutex<Option<HashMap<PathBuf, u64>>> = Mutex::new(None);
    let mark = hash64(format!("{uuid} {names:?}").as_bytes(), 0);
    if LAST.lock().get_or_insert_default().insert(film.into(), mark) == Some(mark) && at.exists() {
        return;
    }
    let mut all = read(uuid);
    let here = all.entry(guard::plain(film).to_string_lossy().into_owned()).or_default();
    let had = here.len();
    here.extend(names);
    if here.len() == had {
        return;
    }
    let dir = at.parent().map_or(Ok(()), std::fs::create_dir_all).map_err(AnyError::from);
    if let Err(e) = dir.and_then(|()| write_atomic(&at, &serde_json::to_vec(&all)?).map_err(AnyError::from)) {
        logw!("fence", "{}: {e:#}", at.display())
    }
}
/// A project file that is read as `film`: what it names lies in the folders, or is known of it. (What lies in Pounce's own folder was let in before.)
pub fn admit(p: &Project, file: &Path, film: &Path) -> Result<()> {
    let Some(f) = now().filter(|_| !guard::plain(file).starts_with(guard::plain(&support_dir()))) else { return Ok(()) };
    let out: Vec<String> = names(p).into_iter().filter(|n| !f.holds(n)).collect();
    if out.is_empty() {
        return Ok(());
    }
    let known = known(&p.uuid, film);
    match out.iter().find(|n| !known.contains(*n)) {
        Some(n) => Err(f.refused(n).context(format!("{} names files outside of the folders, and Pounce has not had it like that from a person: once a person has opened it here, programs may", film.display()))),
        None => Ok(()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_leads_somewhere() {
        for s in ["/etc/hosts", "//etc/hosts", "~", "~/x", "./x", "../x", "a/../b", "a/..", "file:///etc/hosts", "FILE:/etc", "/.hidden", "/_x", " /etc ", "/2024/x.cube"] {
            assert!(is_path(s), "{s}");
        }
        for s in ["", "/", "/=2", "/2", "/ 2", "a/b", "a.cube", "builtin:warm", "media:3", "1/2", "Take 3 / 4", "/\n", "http://x/y"] {
            assert!(!is_path(s), "{s}");
        }
        assert_eq!(leads("file:///tmp/a%20b"), abs_path("/tmp/a b"));
        assert_eq!(leads("file://localhost/tmp/a"), abs_path("/tmp/a"));
        assert_eq!(leads("/tmp/x/../a"), abs_path("/tmp/a"));
    }
}
