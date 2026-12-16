//! Project files: deterministic sparse JSON, relative media paths, rotating backups.
use crate::backups::{self, Backup, Saver};
use crate::model::*;
use crate::saves::{self, Film, Seen};
pub use crate::saves::{first as saves_of, shared as shared_saves_of};
use pn_base::*;
use std::path::{Path, PathBuf};

/// The project as it is written, with what a newer version put into its file.
pub fn project_value(p: &Project) -> Result<serde_json::Value> {
    value_in(p, p)
}
/// The same of a part of a project (`whole`): what versions before 8 read of its expressions (`older_numbers`) is said of what they name there.
fn value_in(part: &Project, whole: &Project) -> Result<serde_json::Value> {
    let mut v = crate::older_numbers::writing_in(whole, part, || serde_json::to_value(part))?;
    crate::foreign::restore(&mut v, &part.foreign);
    Ok(v)
}
/// Canonical bytes, sealed where the project is. With `base`, every media item also carries "rel", its path relative to that directory. Its records of whose
/// voice may be used are those that it has, with the last word of the person at this Mac (`voice_words::in_film`).
pub fn project_bytes(p: &Project, base: Option<&Path>) -> Result<String> {
    let p = &*crate::voice_words::in_film(p);
    crate::sealed::seal(plain_bytes(p, base)?, p)
}
/// The same as it can be read.
pub fn plain_bytes(p: &Project, base: Option<&Path>) -> Result<String> {
    if p.foreign.plain() {
        // (what is noted of its timelines and what is written of them is of one state, whoever reads one meanwhile: `timelines::frozen`)
        let frozen = frozen(p);
        let p = frozen.as_ref().unwrap_or(p);
        // timelines are most of a file: they are written as they are, beside a tree of values of the rest
        const HOLE: &str = "\n  \"sequences\": {}";
        let rest = tree(&Project { sequences: Default::default(), ..p.clone() }, p, base)?;
        let rest = serde_json::to_string_pretty(&rest)?;
        // (a string holds no line break: only the key of the whole file is found)
        if let Some((head, tail)) = rest.split_once(HOLE) {
            let mut out = Vec::with_capacity(rest.len() + p.sequences.loaded().map(|(_, s)| s.tracks().map(|t| t.clips.len()).sum::<usize>()).sum::<usize>() * 1024);
            out.extend_from_slice(head.as_bytes());
            out.extend_from_slice(&HOLE.as_bytes()[..HOLE.len() - 2]);
            // (timelines that are not read are written as their file has them: `timelines`)
            crate::timelines::write(&mut out, false, |out| crate::older_numbers::writing(p, || serde::Serialize::serialize(&p.sequences, &mut serde_json::Serializer::with_formatter(out, Within::new()))))?;
            out.extend_from_slice(tail.as_bytes());
            let out = String::from_utf8(out)?;
            #[cfg(debug_assertions)]
            {
                let tree = tree_bytes(&Project { sequences: p.sequences.detached(), ..p.clone() }, base)?;
                debug_assert!(out == tree, "a project is not written as its tree of values: {}", apart(out.as_bytes(), tree.as_bytes()));
            }
            return Ok(out);
        }
    }
    tree_bytes(p, base)
}
/// Work that is in no file: `about` under its own key, before everything that a file has. It is written all the time, so it is as short as it can be, and
/// no tree of values is made of it.
pub fn journal_bytes(about: &serde_json::Value, p: &Project) -> Result<Vec<u8>> {
    crate::sealed::seal_journal(plain_journal(about, p)?, about, p)
}
fn plain_journal(about: &serde_json::Value, p: &Project) -> Result<Vec<u8>> {
    if !p.foreign.plain() {
        return journal_tree(about, p);
    }
    let frozen = frozen(p);
    let p = frozen.as_ref().unwrap_or(p);
    let mut out = Vec::with_capacity(p.sequences.loaded().map(|(_, s)| s.tracks().map(|t| t.clips.len()).sum::<usize>()).sum::<usize>() * 512 + (64 << 10));
    out.extend_from_slice(b"{\"journal\":");
    serde_json::to_writer(&mut out, about)?;
    let at = out.len();
    crate::timelines::write(&mut out, true, |out| crate::older_numbers::writing(p, || serde::Serialize::serialize(p, &mut serde_json::Serializer::with_formatter(out, Short(serde_json::ser::CompactFormatter)))))?;
    // (what is written of a project begins and ends as an object, and is never empty)
    ensure!(out.get(at) == Some(&b'{') && out.len() > at + 2, "a project is not written as an object");
    out[at] = b',';
    #[cfg(debug_assertions)]
    {
        let tree = journal_tree(about, &Project { sequences: p.sequences.detached(), ..p.clone() })?;
        debug_assert!(out == tree, "unsaved work is not written as its tree of values: {}", apart(&out, &tree));
    }
    Ok(out)
}
/// The project with its timelines as they are now, of which those that are not read stay so while it is written (`timelines::frozen`). None: all are read.
fn frozen(p: &Project) -> Option<Project> {
    (p.sequences.unread() > 0).then(|| Project { sequences: p.sequences.frozen(), ..p.clone() })
}
/// Where two texts that should be the same part, with what each has there.
#[cfg(debug_assertions)]
fn apart(a: &[u8], b: &[u8]) -> String {
    let at = a.iter().zip(b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
    let near = |t: &[u8]| String::from_utf8_lossy(&t[at.saturating_sub(300)..(at + 200).min(t.len())]).into_owned();
    format!("at byte {at} of {} and {}:\n{}\n---- as values:\n{}", a.len(), b.len(), near(a), near(b))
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
/// A project as the values of its file in the folder `base`: with what lies below that named from there as well.
pub(crate) fn value_at(p: &Project, base: Option<&Path>) -> Result<serde_json::Value> {
    tree(p, p, base)
}
/// A project as values. `p`: what it is a part of.
fn tree(part: &Project, p: &Project, base: Option<&Path>) -> Result<serde_json::Value> {
    let mut v = value_in(part, p)?;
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
static BRINGS: std::sync::OnceLock<fn(&Project, &Path) -> Vec<String>> = std::sync::OnceLock::new();
/// Who is told of every film that is read, and where it lies: what it brings with it comes here. What is said of that is in its notes.
pub fn on_read(f: fn(&Project, &Path) -> Vec<String>) {
    let _ = BRINGS.set(f);
}
fn brought(p: &mut Project, film: &Path) {
    let n = BRINGS.get().map(|f| f(p, film)).unwrap_or_default();
    if !n.is_empty() {
        std::sync::Arc::make_mut(&mut p.foreign).notes.extend(n)
    }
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
    /// Whatever has the name is replaced.
    over: bool,
    /// The first id that is not given (`older::written`).
    next: pn_base::Id,
}
/// Writes everything but the name. `taken`: what happens to a file that has it.
pub fn prepare(p: &Project, path: &Path, taken: Taken) -> Result<Prepared> {
    prepare_at(p, path, taken, None)
}
/// The same, made at a place of the caller's.
pub(crate) fn prepare_at(p: &Project, path: &Path, taken: Taken, at: Option<PathBuf>) -> Result<Prepared> {
    let p = &*crate::voice_words::in_film(p);
    // through a link the file is written, the link stays
    let real = crate::guard::real(path)?;
    let path = real.as_path();
    let dir = path.parent().unwrap_or(Path::new("/"));
    let mut it = Prepared { path: path.into(), out: None, text: String::new(), uuid: p.uuid.clone(), made: vec![], names: Some(crate::fence::written(p, path)), over: taken == Taken::Replace, next: p.next_id };
    let missing: Vec<&Path> = dir.ancestors().take_while(|d| !d.exists()).collect();
    let there = dir.ancestors().nth(missing.len()).unwrap_or(Path::new("/"));
    ensure!(there.is_dir(), "cannot write {}: {} is not a folder", path.display(), there.display());
    if !missing.is_empty() {
        ground::file(path)?
    }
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
    let out = match &at {
        Some(at) => Output::create_at(path, taken, at)?,
        None => Output::create(path, taken)?,
    };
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
    /// What was seen is replaced, or nothing is.
    pub exactly: bool,
}
/// The file was written by somebody else in the moment in which it was to be replaced: nothing was written.
#[derive(Debug)]
pub(crate) struct Meanwhile;
impl std::fmt::Display for Meanwhile {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("the file was written by somebody else in this moment; nothing was written. save again")
    }
}
impl std::error::Error for Meanwhile {}
impl Prepared {
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// What is written.
    pub(crate) fn bytes(&self) -> &[u8] {
        self.text.as_bytes()
    }
    /// Takes the name; what had it is in the backups then. `keep`: it is replaced only when it could be kept.
    pub fn commit(self, keep: bool) -> Result<()> {
        self.commit_by(keep, Saver::now(), None).map(drop)
    }
    /// `own`: the project of a document, of which is known who saved it last, and which file it was. Returns where the state is that was replaced, when
    /// that was to be kept apart; and which file it is now, which may not be the one that has its name when somebody looks.
    pub(crate) fn commit_by(mut self, keep: bool, by: Saver, own: Option<Own>) -> Result<(Option<PathBuf>, Option<crate::lock::Disk>)> {
        let there = self.path.exists();
        // (the file that is looked at is the one that is replaced)
        let was = pn_base::Seen::of(&self.path);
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
        if let Some(o) = own.as_ref().filter(|o| o.exactly) {
            let there = kept.as_ref().map(|b| b.seen().hash);
            ensure!(there.is_some() && there == o.seen.map(|s| s.hash), Meanwhile);
        }
        let out = self.out.take().context("not prepared")?;
        // (what is there is another film, whose folder stays its own)
        let another = own.as_ref().is_some_and(|o| o.another);
        if by.agent && (there || own.is_some()) && !another {
            backups::sign(&film, kept.as_ref(), self.text.as_bytes());
        }
        let before = was;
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
        let disk = out.metadata().ok().map(|m| crate::lock::Disk::written(&self.path, &m, self.text.as_bytes()));
        // (what is replaced is what was looked at and kept: somebody who wrote since then keeps the name)
        match self.over {
            true => ensure!(out.commit_over(before)?, Meanwhile),
            false => drop(out.commit_exactly()?),
        }
        self.made.clear();
        // (what this version wrote, for when somebody else saves over it: `older::writer`)
        crate::older::note_written(&self.path, self.text.as_bytes(), self.next);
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
        Ok((apart, disk))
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
    settled(&mut p)?;
    Ok(p)
}
/// What opening does to a project that was read.
fn settled(p: &mut Project) -> Result<()> {
    let known = p.minor <= FORMAT_MINOR;
    let (repairs, by_older) = crate::load::settle_apart(p, known)?;
    crate::went::begin(p);
    let deep = crate::load::depth_note(p);
    // (what it carries is known before it is asked what is not)
    let mut colour = crate::own_spaces::taken(p);
    // (of timelines that are read later, those whose text may name a space that is not known are read apart for it, and stay unread)
    match p.sequences.unread() {
        0 => colour.extend(crate::load::colour_notes(p)),
        _ => colour.extend(crate::load::colour_notes(&Project { sequences: p.sequences.read_apart_where(crate::colour_ids::may_be_unknown), ..p.clone() })),
    }
    let mut beside = crate::beside::notes(p);
    beside.extend(crate::decode::beside::set_aside(p));
    if !repairs.is_empty() || deep.is_some() || !colour.is_empty() || !beside.is_empty() {
        let f = std::sync::Arc::make_mut(&mut p.foreign);
        f.add_repairs(repairs);
        f.by_older = by_older;
        f.notes.extend(deep);
        f.notes.extend(colour);
        f.notes.extend(beside);
    }
    crate::tight::tight(p);
    Ok(())
}
/// What a file says, with its damage: only for telling what is wrong with it.
pub fn project_unrepaired(s: &str, base: Option<&Path>) -> Result<Project> {
    project_unrepaired_with(s, base, &mut |_| {})
}
/// The same; `read` is given what was read, before anything is settled.
fn project_unrepaired_with(s: &str, base: Option<&Path>, read: &mut dyn FnMut(&mut Project)) -> Result<Project> {
    crate::load::check_size(s)?;
    if let Some((text, key)) = crate::sealed::opened(s)? {
        let mut p = project_unrepaired_with(&text, base, read)?;
        p.sealed = Some(key.into());
        return Ok(p);
    }
    crate::watch::forget_noted();
    let mut p = match crate::foreign::open_known(s) {
        Some(p) => p,
        None => look_closer(s)?,
    };
    read(&mut p);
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
    let sealed = match crate::sealed::opened(s) {
        Ok(t) => t,
        // (whose key is not here is as whole as one of a newer version)
        Err(e) => return if format!("{e:#}").contains("damaged") { Held::Nothing } else { Held::Whole },
    };
    let s = sealed.as_ref().map_or(s, |t| t.0.as_str());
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
    load_text(file, path, text_of(file)?)
}
/// The text of the file of a project, as it is read to be opened: in pages of its own, which the system has back when the project is made of it (the
/// allocator keeps what it is given back then: 11 MB of a film of 10,000 clips).
pub(crate) fn text_of(file: &Path) -> Result<pn_base::sys::PageText> {
    let cannot = || format!("cannot open {}", file.display());
    crate::load::check_bytes(std::fs::metadata(file).with_context(cannot)?.len()).with_context(cannot)?;
    pn_base::bounded::text_for_now(file, crate::load::MAX_FILE as u64).with_context(cannot)
}
/// The project in `file`, as if it stood at `path`, of its text as it was read (`text_of`).
pub(crate) fn load_text(file: &Path, path: &Path, s: pn_base::sys::PageText) -> Result<Project> {
    // (what somebody else made since this version saved it: `older::writer`)
    let by = crate::older::writer(file, &s);
    let later = (by == crate::older::Writer::This && crate::older::fields_as_here(file)).then(|| later(&s, path.parent())).flatten();
    let mut p = match later {
        Some(p) => p,
        None => crate::twin::read(by == crate::older::Writer::This, || project_from_str(&s, path.parent()))?,
    };
    made_since(&mut p, by, &s, true);
    p.path = path.to_string_lossy().into_owned();
    crate::fence::admit(&p, file, path)?;
    brought(&mut p, path);
    Ok(p)
}
/// A file that this version wrote last, of which the timelines that are not open are read when they are first used (core-scale, `timelines`): the
/// rest of it is read and settled as always, without them. None: it is read whole (another form, a fence, no timeline to leave, or it is not as
/// this version writes it).
fn later(s: &str, base: Option<&Path>) -> Option<Project> {
    if !s.starts_with("{\n  \"format\"") || crate::fence::now().is_some() {
        return None;
    }
    let spans = crate::timelines::spans(s)?;
    // the timeline that is open, as the file says it (its key comes after the timelines)
    let active: Id = {
        let key = "\n  \"active_sequence\": ";
        let at = spans.last().map_or(0, |x| x.1.end);
        let i = s[at..].find(key)? + at + key.len();
        s[i..].split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()?
    };
    let later: Vec<Id> = spans.iter().map(|x| x.0).filter(|id| *id != active).collect();
    if later.is_empty() {
        return None;
    }
    // (what is kept of the file is the text of those timelines alone: the rest of it is read now)
    let mut kept = String::with_capacity(spans.iter().filter(|x| later.contains(&x.0)).map(|x| x.1.len()).sum());
    let mut at: Vec<(Id, std::ops::Range<usize>)> = vec![];
    for (id, r) in spans.iter().filter(|x| later.contains(&x.0)) {
        let from = kept.len();
        kept.push_str(&s[r.clone()]);
        at.push((*id, from..kept.len()));
    }
    let text = std::sync::Arc::new(kept);
    let s = &*crate::timelines::without(s, &spans, &later);
    let p = crate::twin::read(true, || {
        crate::timelines::opening(|| {
            let mut p = project_unrepaired_with(s, base, &mut |p| {
                // (where its places are now, of what the file noted of them: known once the rest of it is read, `watch::noted`; the note stays in the
                // rest of the file)
                let how = std::sync::Arc::new(crate::timelines::How { known: true, places: crate::places::settling(s, base) });
                for (id, at) in &at {
                    p.sequences.later(*id, crate::timelines::Later::new(text.clone(), at.clone(), how.clone()))
                }
            })?;
            settled(&mut p)?;
            Ok::<_, AnyError>(p)
        })
    });
    match p {
        // (what is put right of a file that this version wrote is put right of it whole: it is read so. What is said of it is said of all of it, also of
        // timelines that are read later: `settled`)
        Ok(p) if p.foreign.plain() && p.foreign.repairs().is_empty() && p.minor == FORMAT_MINOR && p.version == FORMAT => Some(p),
        _ => None,
    }
}
/// What somebody else made in a film since this version saved it (`by`: who wrote it last), as it was there, also in its snapshots; and, of a film that is opened (`opened`),
/// what cannot be told of one without the note. Said in its notes.
fn made_since(p: &mut Project, by: crate::older::Writer, text: &str, opened: bool) {
    use crate::older::{self, Writer};
    let n = match by {
        Writer::This => vec![],
        Writer::Since(since) => {
            let mut n = older::made_since(p, Some(since));
            n.extend(older::kept_since(p, Some(since)));
            n
        }
        // (work that is in no file says whose it is in its header)
        Writer::Unknown => match older::work(p, text) {
            Some(n) => n,
            None if opened => older::unmarked(p, text),
            None => vec![],
        },
    };
    if !n.is_empty() {
        std::sync::Arc::make_mut(&mut p.foreign).notes.extend(n)
    }
}
/// What was read of the file of a project that is open.
pub(crate) fn project_of(text: &str, path: &Path) -> Result<Project> {
    // (states of a film that several computers share, which this version wrote: `doc::shared`)
    let by = crate::older::writer(path, text);
    let mut p = crate::twin::read(by == crate::older::Writer::This, || project_from_str(text, path.parent()))?;
    made_since(&mut p, by, text, false);
    p.path = path.to_string_lossy().into_owned();
    crate::fence::admit(&p, path, path)?;
    brought(&mut p, path);
    Ok(p)
}
