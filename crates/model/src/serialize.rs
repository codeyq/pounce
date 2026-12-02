//! Project files: deterministic sparse JSON, relative media paths, rotating backups.
use crate::backups::{self, Backup, Saver};
use crate::model::*;
use crate::saves::{self, Film, Seen};
pub use crate::saves::{first as saves_of, shared as shared_saves_of};
use pn_base::*;
use std::path::{Path, PathBuf};

/// The project as it is written, with what a newer version put into its file.
pub fn project_value(p: &Project) -> Result<serde_json::Value> {
    let mut v = serde_json::to_value(p)?;
    crate::foreign::restore(&mut v, &p.foreign);
    Ok(v)
}
/// Canonical bytes. With `base`, every media item also carries "rel", its path relative to that directory.
pub fn project_bytes(p: &Project, base: Option<&Path>) -> Result<String> {
    if p.foreign.plain() {
        // timelines are most of a file: they are written as they are, beside a tree of values of the rest
        const HOLE: &str = "\n  \"sequences\": {}";
        let rest = tree(&Project { sequences: Default::default(), ..p.clone() }, p, base)?;
        let rest = serde_json::to_string_pretty(&rest)?;
        // (a string holds no line break: only the key of the whole file is found)
        if let Some((head, tail)) = rest.split_once(HOLE) {
            let mut out = Vec::with_capacity(rest.len() + p.sequences.values().map(|s| s.tracks().map(|t| t.clips.len()).sum::<usize>()).sum::<usize>() * 1024);
            out.extend_from_slice(head.as_bytes());
            out.extend_from_slice(&HOLE.as_bytes()[..HOLE.len() - 2]);
            serde::Serialize::serialize(&p.sequences, &mut serde_json::Serializer::with_formatter(&mut out, Within::new()))?;
            out.extend_from_slice(tail.as_bytes());
            let out = String::from_utf8(out)?;
            debug_assert!(out == tree_bytes(p, base)?, "a project is not written as its tree of values");
            return Ok(out);
        }
    }
    tree_bytes(p, base)
}
/// Work that is in no file: `about` under its own key, before everything that a file has. It is written all the time, so it is as short as it can be, and
/// no tree of values is made of it.
pub fn journal_bytes(about: &serde_json::Value, p: &Project) -> Result<Vec<u8>> {
    if !p.foreign.plain() {
        return journal_tree(about, p);
    }
    let mut out = Vec::with_capacity(p.sequences.values().map(|s| s.tracks().map(|t| t.clips.len()).sum::<usize>()).sum::<usize>() * 512 + (64 << 10));
    out.extend_from_slice(b"{\"journal\":");
    serde_json::to_writer(&mut out, about)?;
    let at = out.len();
    serde::Serialize::serialize(p, &mut serde_json::Serializer::with_formatter(&mut out, Short(serde_json::ser::CompactFormatter)))?;
    // (what is written of a project begins and ends as an object, and is never empty)
    ensure!(out.get(at) == Some(&b'{') && out.len() > at + 2, "a project is not written as an object");
    out[at] = b',';
    debug_assert!(out == journal_tree(about, p)?, "unsaved work is not written as its tree of values");
    Ok(out)
}
/// The same, all of it as a tree of values first: what it has to be.
#[doc(hidden)]
pub fn journal_tree(about: &serde_json::Value, p: &Project) -> Result<Vec<u8>> {
    let mut v = serde_json::Map::from_iter([("journal".to_string(), about.clone())]);
    if let serde_json::Value::Object(m) = project_value(p)? {
        v.extend(m)
    }
    Ok(serde_json::to_vec(&v)?)
}
/// The same, all of it as a tree of values first: what the file has to be.
#[doc(hidden)]
pub fn tree_bytes(p: &Project, base: Option<&Path>) -> Result<String> {
    Ok(serde_json::to_string_pretty(&tree(p, p, base)?)?)
}
/// A value of the whole file, as a tree of values would be written there: one step in, and a short float as the long one that a tree makes of it.
struct Within(serde_json::ser::PrettyFormatter<'static>);
impl Within {
    fn new() -> Within {
        let mut f = serde_json::ser::PrettyFormatter::new();
        let _ = serde_json::ser::Formatter::begin_object(&mut f, &mut std::io::sink());
        Within(f)
    }
}
macro_rules! as_in_it { ($($f:ident($($a:ident: $t:ty)?);)*) => { $( fn $f<W: ?Sized + std::io::Write>(&mut self, w: &mut W $(, $a: $t)?) -> std::io::Result<()> { self.0.$f(w $(, $a)?) } )* } }
impl serde_json::ser::Formatter for Within {
    as_in_it! { begin_array(); end_array(); begin_array_value(first: bool); end_array_value(); begin_object(); end_object(); begin_object_key(first: bool); begin_object_value(); end_object_value(); }
    fn write_f32<W: ?Sized + std::io::Write>(&mut self, w: &mut W, x: f32) -> std::io::Result<()> {
        self.0.write_f64(w, x.into())
    }
}
/// The shortest form, with the numbers that a tree of values would have.
struct Short(serde_json::ser::CompactFormatter);
impl serde_json::ser::Formatter for Short {
    fn write_f32<W: ?Sized + std::io::Write>(&mut self, w: &mut W, x: f32) -> std::io::Result<()> {
        self.0.write_f64(w, x.into())
    }
}
/// A project as values. `p`: what it is a part of.
fn tree(part: &Project, p: &Project, base: Option<&Path>) -> Result<serde_json::Value> {
    let mut v = project_value(part)?;
    if let (Some(base), Some(m)) = (base, v.get_mut("media").and_then(|m| m.as_object_mut())) {
        for item in m.values_mut() {
            let rel = item.get("path").and_then(|p| p.as_str()).and_then(|p| crate::places::relative(base, Path::new(p)));
            if let (Some(r), Some(o)) = (rel, item.as_object_mut()) {
                o.insert("rel".into(), r.into());
            }
        }
    }
    if let Some(base) = base {
        crate::places::note(&mut v, p, base);
    }
    Ok(v)
}
pub fn save_project(p: &Project, path: &Path) -> Result<()> {
    prepare(p, path, Taken::Replace)?.commit(false)
}
static SAVED: std::sync::OnceLock<fn(&Path, &[u8])> = std::sync::OnceLock::new();
/// Who is told of every project that was saved: where, and what is in it.
pub fn on_saved(f: fn(&Path, &[u8])) {
    let _ = SAVED.set(f);
}
/// A project file that is whole, beside its place, and takes its name with `commit`. Dropped before that, nothing is left of it.
pub struct Prepared {
    path: PathBuf,
    out: Option<Output>,
    text: String,
    /// Which film it is.
    uuid: String,
    /// Folders that were made for it.
    made: Vec<PathBuf>,
    /// What it names.
    names: Option<crate::fence::Written>,
}
/// Writes everything but the name. `taken`: what happens to a file that has it.
pub fn prepare(p: &Project, path: &Path, taken: Taken) -> Result<Prepared> {
    // through a link the file is written, the link stays
    let real = crate::guard::real(path)?;
    let path = real.as_path();
    let dir = path.parent().unwrap_or(Path::new("/"));
    let mut it = Prepared { path: path.into(), out: None, text: String::new(), uuid: p.uuid.clone(), made: vec![], names: Some(crate::fence::written(p, path)) };
    let missing: Vec<&Path> = dir.ancestors().take_while(|d| !d.exists()).collect();
    let there = dir.ancestors().nth(missing.len()).unwrap_or(Path::new("/"));
    ensure!(there.is_dir(), "cannot write {}: {} is not a folder", path.display(), there.display());
    for d in missing.into_iter().rev() {
        std::fs::create_dir(d).with_context(|| format!("cannot write {}: cannot make the folder {}", path.display(), d.display()))?;
        it.made.push(d.into());
    }
    let text = project_bytes(p, Some(dir))?;
    // what could not be opened again is not written
    crate::load::check_size(&text).with_context(|| format!("cannot write {}", path.display()))?;
    if taken == Taken::Replace {
        pn_base::output::changeable(path).with_context(|| format!("cannot write {}", path.display()))?;
    }
    let out = Output::create(path, taken)?;
    out.write_all_at(text.as_bytes(), 0).with_context(|| format!("cannot write {}", path.display()))?;
    out.settle()?;
    (it.out, it.text) = (Some(out), text);
    Ok(it)
}
/// What is known of the file that a document replaces.
#[derive(Default)]
pub(crate) struct Own {
    /// As it was read or written here.
    pub seen: Option<Seen>,
    /// Another film of its identity has the place.
    pub another: bool,
    /// The folder of states that it was read from.
    pub from: Option<PathBuf>,
    /// What is replaced is not what this was made from: it is kept apart from the states that make room.
    pub apart: bool,
}
impl Prepared {
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// Takes the name; what had it is in the backups then. `keep`: it is replaced only when it could be kept.
    pub fn commit(self, keep: bool) -> Result<()> {
        self.commit_by(keep, Saver::now(), None).map(drop)
    }
    /// `own`: the project of a document, of which is known who saved it last, and which file it was. Returns where the state is that was replaced, when
    /// that was to be kept apart.
    pub(crate) fn commit_by(mut self, keep: bool, by: Saver, own: Option<Own>) -> Result<Option<PathBuf>> {
        let there = self.path.exists();
        let film = Film { path: &self.path, uuid: &self.uuid, seen: own.as_ref().and_then(|o| o.seen), from: own.as_ref().and_then(|o| o.from.as_deref()) };
        let kept = match Backup::of(&film, self.text.as_bytes(), keep, own.as_ref().is_some_and(|o| o.apart)) {
            Ok(b) => b,
            Err(e) if keep => return Err(e.context(format!("cannot write {}: what is there could not be kept in the backups", self.path.display()))),
            Err(e) => {
                pn_base::output::say(format!("no backup of {} could be made of what was there: {e:#}", self.path.display()));
                logw!("project", "no backup of {}: {e:#}", self.path.display());
                None
            }
        };
        let out = self.out.take().context("not prepared")?;
        // (what is there is another film, whose folder stays its own)
        let another = own.as_ref().is_some_and(|o| o.another);
        if by.agent && (there || own.is_some()) && !another {
            backups::sign(&film, kept.as_ref(), self.text.as_bytes());
        }
        let was = kept.as_ref().filter(|b| b.is_of(&film)).map(|b| b.seen()).or(film.seen).filter(|_| !another);
        // (work that is done again and saved is in the film, also when this state has made room)
        let works = crate::unsaved::any(&self.uuid);
        let old = works.then(|| crate::unsaved::state(&self.path)).flatten();
        // whose the folder is, whatever a process that dies leaves
        let now = Seen::of(self.text.as_bytes(), out.number());
        let dir = saves::own(&film).filter(|_| !another);
        if let Some(d) = &dir {
            saves::sign(d, &film, now, was)
        }
        ensure!(!(fault::any() && fault::take(&format!("named {}", self.path.display()))), "cannot write {}: the last step failed", self.path.display());
        out.commit_exactly()?;
        self.made.clear();
        if let Some(f) = SAVED.get() {
            f(&self.path, self.text.as_bytes())
        }
        if let Some(n) = self.names.take() {
            n.keep()
        }
        let apart = kept.and_then(|b| b.turn(by));
        if another {
            let d = saves::to_write(&Film::at(film.path, film.uuid));
            if std::fs::create_dir_all(&d).is_ok() {
                saves::sign(&d, &film, now, None);
                if by.agent {
                    backups::sign(&Film::at(film.path, film.uuid), None, self.text.as_bytes());
                }
            }
        }
        if by.asked {
            backups::settled(&film);
        }
        if let Some(d) = &dir {
            saves::sign(d, &film, now, None);
        }
        saves::remember(film.path, film.uuid);
        saves::seen(film.path, film.uuid, now, was);
        if let Some(d) = saves::own(&film).filter(|_| works) {
            crate::line::held(&d, old.into_iter().chain(crate::unsaved::state_of(self.text.as_bytes())))
        }
        Ok(apart)
    }
}
impl Drop for Prepared {
    fn drop(&mut self) {
        drop(self.out.take());
        // only those that are still empty
        for d in self.made.drain(..).rev() {
            let _ = std::fs::remove_dir(d);
        }
    }
}
pub fn project_from_str(s: &str, base: Option<&Path>) -> Result<Project> {
    let mut p = project_unrepaired(s, base)?;
    let known = p.minor <= FORMAT_MINOR;
    let repairs = crate::load::settle(&mut p, known)?;
    let deep = crate::load::depth_note(&p);
    // (what it carries is known before it is asked what is not)
    let mut colour = crate::own_spaces::taken(&p);
    colour.extend(crate::load::colour_notes(&p));
    let beside = crate::beside::notes(&p);
    if !repairs.is_empty() || deep.is_some() || !colour.is_empty() || !beside.is_empty() {
        let f = std::sync::Arc::make_mut(&mut p.foreign);
        f.add_repairs(repairs);
        f.notes.extend(deep);
        f.notes.extend(colour);
        f.notes.extend(beside);
    }
    crate::tight::tight(&mut p);
    Ok(p)
}
/// What a file says, with its damage: only for telling what is wrong with it.
pub fn project_unrepaired(s: &str, base: Option<&Path>) -> Result<Project> {
    crate::load::check_size(s)?;
    crate::watch::forget_noted();
    let mut p = match crate::foreign::open_known(s) {
        Some(p) => p,
        None => look_closer(s)?,
    };
    crate::places::settle(&mut p, s, base);
    for m in p.media.values_mut() {
        let there = m.lies_there();
        if m.offline == there {
            std::sync::Arc::make_mut(m).offline = !there;
        }
    }
    if let Some(base) = base {
        crate::beside::find(&mut p, s, base)
    }
    Ok(p)
}
/// What the bytes of a project file are worth.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Held {
    /// Nothing that can be opened.
    Nothing,
    /// A project, after repairs.
    Repaired,
    /// A project as it was written, also one of a newer version.
    Whole,
}
#[cfg(test)]
thread_local!(pub(crate) static READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });
/// Nothing is asked of the media.
pub(crate) fn holds(bytes: &[u8]) -> Held {
    #[cfg(test)]
    READ.set(READ.get() + 1);
    let Some(s) = std::str::from_utf8(bytes).ok().filter(|s| crate::load::check_size(s).is_ok()) else { return Held::Nothing };
    let Some(mut p) = crate::foreign::open_known(s).or_else(|| look_closer(s).ok()) else {
        #[derive(serde::Deserialize)]
        struct Head {
            format: String,
            version: u64,
        }
        let newer = serde_json::from_str::<Head>(s).is_ok_and(|h| h.format == "pounce" && h.version > FORMAT as u64);
        return if newer { Held::Whole } else { Held::Nothing };
    };
    let known = p.minor <= FORMAT_MINOR;
    match crate::load::settle(&mut p, known) {
        Ok(r) if r.is_empty() && p.foreign.repairs().is_empty() => Held::Whole,
        Ok(_) => Held::Repaired,
        Err(_) => Held::Nothing,
    }
}
/// A file in which something is damaged or unknown.
#[doc(hidden)]
pub fn look_closer(s: &str) -> Result<Project> {
    let v: serde_json::Value = serde_json::from_str(s).context("not a valid project file")?;
    let mut notes = crate::load::Notes::default();
    crate::load::twice(s, &v, &mut notes);
    ensure!(v.get("format").and_then(|f| f.as_str()) == Some("pounce"), "not a Pounce project");
    let ver = v.get("version").and_then(|x| x.as_u64()).unwrap_or(0);
    ensure!(ver <= FORMAT as u64, "project was saved by a newer Pounce (format {ver})");
    let mut p = crate::foreign::open(&v)?;
    let notes = notes.lines();
    if !notes.is_empty() {
        std::sync::Arc::make_mut(&mut p.foreign).add_repairs(notes);
    }
    Ok(p)
}
pub fn load_project(path: &Path) -> Result<Project> {
    load_as(path, path)
}
/// The project in `file`, as if it stood at `path`: a backup, a kept state.
pub fn load_as(file: &Path, path: &Path) -> Result<Project> {
    let cannot = || format!("cannot open {}", file.display());
    crate::load::check_bytes(std::fs::metadata(file).with_context(cannot)?.len()).with_context(cannot)?;
    let s = std::fs::read_to_string(file).with_context(cannot)?;
    let mut p = project_from_str(&s, path.parent())?;
    p.path = path.to_string_lossy().into_owned();
    crate::fence::admit(&p, file, path)?;
    Ok(p)
}
