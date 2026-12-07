//! Renders that other Macs take over (out-remote). A folder on storage that all of them see is the whole connection: a job is put there with the project as it was, a Mac
//! whose person has switched that on takes it, renders it with the code that renders everything, and puts the film there. Whose turn it is, and who is still there, is
//! told by claims (`pn_model::claims`), as with a film that several work on. Nothing is sent anywhere, no port is opened.
//!
//! Who writes into the folder could be anybody: a Mac reads nothing outside of it for a job, writes nothing outside of it, runs no hooks, and takes no name of a file as it is.
//! What it reads lies in folders of it without links, has one name (`MANY`), and is read from clones that this Mac made of what it opened through no link (`own_copies`);
//! where storage cannot clone, the film goes there only when nothing of what it reads was changed while it was made (`Watch`). It is made on this Mac.
//! What goes there of a project is what its job needs: one timeline and what it shows, without comments, notes and the names of what it does not use.
use crate::export::{ExportSettings, Exporter};
use crate::job;
use pn_base::*;
use pn_model::claims::{self, Claim, Who};
use pn_model::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::time::Duration;

/// Where jobs lie in the folder.
const PLACE: &str = "Pounce renders";
/// A job that failed so often stays so, until somebody sends it again.
pub const TRIES: usize = 3;
/// How often a Mac looks for work.
const LOOK: Duration = Duration::from_secs(2);
/// How long a drop or a stop of a worker waits for its thread: a render that it stops ends by itself, without anybody who waits for it.
const STOPS: Duration = Duration::from_secs(5);
/// Names that are tried for a film before it is said that none is free.
const NAMES: usize = 1000;
/// Files and folders that are watched for a job, at most.
const WATCHED: usize = 200_000;
/// Why a file of more than one name is not read for others, unless the person at the Mac that renders allows it for the job (`allow`).
pub const MANY: &str = "has more than one name (a hard link): its other name may be a file of this Mac, so it is not read for others. The person at this Mac may allow it for this job: deliver(op=node_add, allow=";
/// What the person at this Mac was shown or allows (`show`, `allow`): a job's files of more than one name, bound to that job in its folder as it is when it is allowed.
/// The shared folder and the job's folder are each known by device and inode, its job.json by device, inode and what it holds (a job made again
/// under its name, the same name in another folder, or job.json written anew is another job), and so is each file of more than one name that it
/// reads (one swapped for another name of something else is another file).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Seen {
    job: Job1,
    files: std::collections::BTreeSet<(PathBuf, u64, u64)>,
}
/// A job in its folder, as it is: the shared folder, the job's folder and its job.json by device and inode, and the hash of job.json.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Job1([(u64, u64); 3], [u8; 32]);
/// What the person allowed. Of this session.
static ALLOWED: parking_lot::Mutex<Vec<Seen>> = parking_lot::Mutex::new(vec![]);
/// What the person at this Mac was shown that a job asks for (`show`), the last one last, each with its mark: kept in this process, where whoever writes into
/// the shared folder does not reach it. What they allow is this.
static SHOWN: parking_lot::Mutex<Vec<(String, Seen)>> = parking_lot::Mutex::new(vec![]);
/// What this Mac itself refused to read in this session.
static REFUSED: parking_lot::Mutex<Vec<Seen>> = parking_lot::Mutex::new(vec![]);
/// So many of each are kept.
const KEPT: usize = 256;
fn keep<T>(all: &parking_lot::Mutex<Vec<T>>, x: T) {
    let mut v = all.lock();
    let n = (v.len() + 1).saturating_sub(KEPT);
    v.drain(..n);
    v.push(x)
}
/// Shared folders that this Mac has rendered for in this session (`Worker`), the last one last: where `allow` looks for a job when no folder is
/// named.
static FOLDERS: parking_lot::Mutex<Vec<PathBuf>> = parking_lot::Mutex::new(vec![]);
/// A file or folder by device and inode, as it is now (a link is none).
fn node(p: &Path) -> Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::symlink_metadata(p).with_context(|| format!("{} is not there", p.display()))?;
    ensure!(!m.file_type().is_symlink(), "{} is a link: other Macs follow none", p.display());
    Ok((m.dev(), m.ino()))
}
/// The job of `d` in the folder `root`, as it is now.
fn identity(root: &Path, d: &Path) -> Result<Job1> {
    let f = d.join("job.json");
    let nodes = [node(root)?, node(d)?, node(&f)?];
    let text = bounded::read_through_no_link(&f, 4 << 20).map_err(|e| anyhow!("{}: {e}", f.display()))?;
    Ok(Job1(nodes, sys::tls::sha256(&text)))
}
/// What the person allowed (`allow`): the folder of the job, and the files of more than one name that this Mac reads for it there.
#[derive(Clone, Debug)]
pub struct Allowed {
    pub folder: PathBuf,
    pub files: Vec<PathBuf>,
}
/// The person at this Mac is shown a job of the folder that asks for files of more than one name (`told`): what it asks for, as the job and the files are now.
/// The mark by which they allow exactly this (`allow`); None: it asks for nothing.
pub fn show(dir: &Path, j: &Job) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let State::Failed(x) = &j.state else { return None };
    if !x.iter().any(|e| e.error.contains(MANY)) {
        return None;
    }
    let root = std::fs::canonicalize(dir).ok()?;
    let job = identity(&root, &place(&root).join("jobs").join(&j.id)).ok()?;
    let one = |p: PathBuf| std::fs::symlink_metadata(&p).ok().filter(|m| m.is_file() && m.nlink() > 1).map(|m| (p, m.dev(), m.ino()));
    let seen = Seen { job, files: named(x).into_iter().filter_map(one).collect() };
    let mark: String = sys::tls::sha256(format!("{seen:?}").as_bytes())[..8].iter().map(|b| format!("{b:02x}")).collect();
    SHOWN.lock().retain(|s| s.0 != mark);
    keep(&SHOWN, (mark.clone(), seen));
    Some(mark)
}
/// A job as it is allowed: its id, or its id and the mark of what was shown of it, "id@mark".
pub fn job_and_mark(text: &str) -> (&str, Option<&str>) {
    match text.trim().rsplit_once('@') {
        Some((id, m)) if m.len() == 16 && m.bytes().all(|b| b.is_ascii_hexdigit()) => (id, Some(m)),
        _ => (text.trim(), None),
    }
}
/// The person at this Mac allows it to read files of more than one name of the job `id` of one shared folder: `folder`, or else the last of those that
/// this Mac rendered for in this session that has a job of that name. What is allowed is what the person was shown of it (`show`: by its `mark`, else what
/// was shown last); where they were shown nothing, what this Mac itself refused and the refusals that lie there name. Never what only lies there, which
/// anybody writes; not a job made again under that name, not the same name in another folder, not another file in the place of one (each is refused again
/// with the job's id).
pub fn allow(id: &str, mark: Option<&str>, folder: Option<&Path>) -> Result<Allowed> {
    let id = plain_name(id).context("this is no job of the folder")?;
    let has = |dir: &Path| within(dir, &place(dir).join("jobs").join(id)) && place(dir).join("jobs").join(id).join("job.json").is_file();
    let dir = match folder {
        Some(f) => {
            ensure!(has(f), "there is no job {id} in {}: nothing was allowed", f.display());
            f.to_path_buf()
        }
        None => FOLDERS.lock().iter().rev().find(|f| has(f)).cloned().with_context(|| format!("no shared folder that this Mac renders for has a job {id}: nothing was allowed"))?,
    };
    allow_in(id, mark, &dir)
}
/// The same of the job `id` of the folder `dir`, which has it.
fn allow_in(id: &str, mark: Option<&str>, dir: &Path) -> Result<Allowed> {
    let (root, at) = (std::fs::canonicalize(dir)?, place(dir).join("jobs").join(id));
    let s = read::<Sent>(&at.join("job.json")).with_context(|| format!("the job {id} of {} cannot be read: nothing was allowed", dir.display()))?;
    let d = root.join(at.strip_prefix(dir)?);
    // what it reads now, as a render reads it, and of that what has more than one name and was shown to the person
    let names = Names::of(&root, &d, id)?;
    let (_, _, read) = job_reads(&root, &d, &s)?;
    Watch::of(&root, &read, Some(&names))?;
    own_copies(&root, &read, None, &names)?;
    ensure!(identity(&root, &d).is_ok_and(|j| j == names.job), "{} was made again while this Mac read it: nothing was allowed", d.display());
    let shown = SHOWN.lock().iter().rev().find(|s| s.1.job == names.job && mark.is_none_or(|m| m == s.0)).map(|s| s.1.files.clone());
    ensure!(shown.is_some() || mark.is_none(), "the job {id} is not what was shown any more: nothing was allowed. Look at it again (deliver op=nodes)");
    let may = shown.unwrap_or_else(|| {
        let told = named(&failures(&d).into_iter().map(|f| f.1).collect::<Vec<_>>());
        REFUSED.lock().iter().filter(|r| r.job == names.job).flat_map(|r| r.files.iter().filter(|k| told.contains(&k.0)).cloned()).collect()
    });
    let files: std::collections::BTreeSet<(PathBuf, u64, u64)> = names.many.into_inner().into_iter().filter(|k| may.contains(k)).collect();
    let listed = files.iter().map(|k| k.0.clone()).collect();
    ALLOWED.lock().push(Seen { job: names.job, files });
    Ok(Allowed { folder: root, files: listed })
}
/// Files of more than one name that the refusals of a job name (`MANY`): all of those that this Mac wrote (`Outcome::many`); of others, those that
/// their words name.
pub fn named(failed: &[Outcome]) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = vec![];
    for o in failed.iter().filter(|o| o.error.contains(MANY)) {
        if !o.many.is_empty() {
            v.extend(o.many.iter().map(PathBuf::from));
            continue;
        }
        // "<file> has more than one name …[id]). So have <file>, <file> and 3 more"
        let (first, rest) = o.error.split_once(&format!(" {MANY}")).unwrap_or_default();
        v.push(first.into());
        if let Some((_, more)) = rest.split_once(" So have ") {
            let more = more.rsplit_once(" and ").filter(|x| x.1.ends_with(" more")).map_or(more, |x| x.0);
            v.extend(more.split(", ").map(PathBuf::from));
        }
    }
    v.retain(|p| p.is_absolute());
    v.sort();
    v.dedup();
    v
}
/// Files of more than one name that a job reads (`MANY`): those that the person allowed for this job as it is pass; the others are gathered and refused
/// together (`end`), with the job's id.
struct Names {
    id: String,
    job: Job1,
    allowed: std::collections::BTreeSet<(PathBuf, u64, u64)>,
    many: std::cell::RefCell<std::collections::BTreeSet<(PathBuf, u64, u64)>>,
}
impl Names {
    fn of(root: &Path, d: &Path, id: &str) -> Result<Names> {
        let job = identity(root, d)?;
        let allowed = ALLOWED.lock().iter().filter(|s| s.job == job).flat_map(|s| s.files.iter().cloned()).collect();
        Ok(Names { id: id.into(), job, allowed, many: Default::default() })
    }
    /// One name, or allowed.
    fn pass(&self, p: &Path, m: &std::fs::Metadata) -> bool {
        use std::os::unix::fs::MetadataExt;
        if !m.is_file() || m.nlink() <= 1 {
            return true;
        }
        let k = (p.to_path_buf(), m.dev(), m.ino());
        let ok = self.allowed.contains(&k);
        self.many.borrow_mut().insert(k);
        ok
    }
    /// What was not allowed, said: the person at this Mac may allow it for this job. Every file of it goes with the refusal (`Many`), which names
    /// them to the person (`Outcome::many`, `named`).
    fn end(&self) -> Result<()> {
        let many = self.many.borrow();
        let not: Vec<&PathBuf> = many.iter().filter(|k| !self.allowed.contains(*k)).map(|k| &k.0).collect();
        let Some(first) = not.first() else { return Ok(()) };
        keep(&REFUSED, Seen { job: self.job.clone(), files: many.iter().filter(|k| !self.allowed.contains(*k)).cloned().collect() });
        let more = if not.len() > 1 { format!(" So have {}", not[1..].iter().take(3).map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ")) } else { String::new() };
        let more = if not.len() > 4 { format!("{more} and {} more", not.len() - 4) } else { more };
        let text = format!("{} {MANY}[{}]).{more}", first.display(), self.id);
        Err(AnyError::new(Many(text, not.iter().map(|p| p.to_string_lossy().into_owned()).collect())))
    }
}
/// A refusal of files of more than one name: its words, and all of the files.
#[derive(Debug)]
struct Many(String, Vec<String>);
impl std::fmt::Display for Many {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Many {}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sent {
    pub name: String,
    /// What the film is called in the folder.
    pub file: String,
    pub timeline: Id,
    /// Frames of it, from and to.
    pub range: (i64, i64),
    /// The folder, as whoever sent it sees it: another Mac may have it under another name.
    pub folder: String,
    pub params: ParamSet,
    /// Seconds since 1970.
    pub at: u64,
    /// Version of Pounce: another one may make another film of it.
    pub version: String,
    /// What an AI chose of the settings of the job (`RenderJob::by_ai`): its credentials say it.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub by_ai: pn_model::by_ai::ByAi,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Outcome {
    pub node: String,
    pub file: String,
    pub size: u64,
    pub seconds: f64,
    pub error: String,
    pub warnings: Vec<String>,
    /// Of a refusal of files of more than one name (`MANY`): all of them, as this Mac reads them. Allow lets it read those alone (`allow`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub many: Vec<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Waiting,
    /// By whom, and how far (0 to 1).
    Rendering(String, f32),
    Done(Outcome),
    Failed(Vec<Outcome>),
    Cancelled,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub id: String,
    pub sent: Sent,
    pub state: State,
    /// Failures until now.
    pub tries: usize,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub name: String,
    /// It says again and again that it is there.
    pub there: bool,
    pub doing: String,
    pub version: String,
    pub mine: bool,
}
fn place(dir: &Path) -> PathBuf {
    dir.join(PLACE)
}
fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
/// A document of the folder: never more than it can be, whatever lies there.
fn read<T: for<'a> Deserialize<'a>>(f: &Path) -> Option<T> {
    if std::fs::symlink_metadata(f).ok()?.file_type().is_symlink() {
        return None;
    }
    serde_json::from_slice(&bounded::read(f, 4 << 20).ok()?).ok()
}
fn write(f: &Path, v: &impl Serialize) -> Result<()> {
    write_atomic(f, &serde_json::to_vec_pretty(v)?).with_context(|| format!("{} cannot be written: is the storage there, and may this Mac write to it?", f.display()))
}
/// A name that is one: no folders, nothing hidden.
fn plain_name(s: &str) -> Option<&str> {
    (!s.is_empty() && s.len() < 250 && !s.starts_with('.') && !s.contains(['/', '\\', '\0', ':'])).then_some(s)
}
/// Files that a project reads: those that it names, and those that its configurations of colour and its files of things in space name in folders of
/// theirs (a LUT of a configuration's search path, a picture below a model), as the render finds them (`Config::files`, `Asset::files`).
fn reads(p: &Project) -> Vec<String> {
    let mut v = vec![];
    for (k, f) in places::list(p).into_keys().filter(|(k, _)| k.read()) {
        v.extend(beneath(k, &f));
        v.push(f)
    }
    v.sort();
    v.dedup();
    v
}
/// What a file of a project names, where the render reads it: of a configuration of OpenColorIO, the files of its transforms (beside it or in the folders
/// of its search path, never outside of its folder); of a file of things in space, what it is drawn with (beside it or below it). What cannot be read
/// names nothing (the render says why).
fn beneath(k: places::Place, f: &str) -> Vec<String> {
    let files = match k {
        places::Place::Config => pn_render::ocio::config(f).map(|c| c.files()).unwrap_or_default(),
        places::Place::Model => pn_render::three::assets::load(Path::new(f)).map(|l| l.asset.files()).unwrap_or_default(),
        _ => vec![],
    };
    files.into_iter().map(|f| f.to_string_lossy().into_owned()).collect()
}
/// Files that a project reads and that do not lie in the folder.
fn outside(p: &Project, dir: &Path) -> Vec<String> {
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    let root = real(dir);
    reads(p).into_iter().filter(|f| !real(Path::new(f)).zip(root.clone()).is_some_and(|(f, r)| f.starts_with(r))).collect()
}
/// What a job reads where others write, as it was when its render began: the folders on the way to every file, the folder that it lies in and the file itself, each by what
/// it is (its inode) and when it was changed last (a time that nobody can set). Whoever puts a link there while the film is made, or one thing in the place of another
/// and takes it back, changes such a time: the film does not go into the folder then (`still`). A link is refused from the beginning, also beside a file, where readers
/// look for the rest of a recording.
struct Watch(Vec<(PathBuf, (u64, i64, i64))>, std::collections::BTreeSet<PathBuf>);
/// A folder on the way to what a job reads was changed while the film was made, and nothing of what it reads: the film is not put into the folder, and it is
/// made again without that counting as a failure (a card copied in beside the footage is no fault of the job), `AGAIN` times at most.
#[derive(Debug)]
struct Again(String);
impl std::fmt::Display for Again {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Again {}
/// Films that are made again for a job of which only folders on the way were changed, before that counts as a failure.
const AGAIN: usize = 20;
/// A file or folder by what it is and when it was changed. `names`: of the Mac that renders a job, where files of more than one name are gathered (`MANY`).
fn stamp(p: &Path, names: Option<&Names>) -> Result<(u64, i64, i64)> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::symlink_metadata(p).with_context(|| format!("{} is not there", p.display()))?;
    ensure!(!m.file_type().is_symlink(), "{} is a link: other Macs follow none", p.display());
    if let Some(n) = names {
        n.pass(p, &m);
    }
    Ok((m.ino(), m.ctime(), m.ctime_nsec()))
}
impl Watch {
    /// `root`: the folder without a link on the way to it (`canonicalize`); `read`: what the job reads, below it; `names`: as `stamp`.
    fn of(root: &Path, read: &[String], names: Option<&Names>) -> Result<Watch> {
        let mut seen: std::collections::BTreeMap<PathBuf, (u64, i64, i64)> = Default::default();
        let mut dirs = std::collections::BTreeSet::new();
        let mut many = 0;
        let mut look = |p: &Path, seen: &mut std::collections::BTreeMap<PathBuf, (u64, i64, i64)>| -> Result<()> {
            if !seen.contains_key(p) {
                many += 1;
                ensure!(many < WATCHED, "the job reads more than {WATCHED} files and folders: other Macs render one that reads fewer");
                seen.insert(p.into(), stamp(p, names)?);
                if std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()) {
                    dirs.insert(p.to_path_buf());
                }
            }
            Ok(())
        };
        // nothing in a folder is a link; the folders in it are looked at too, with `deep`
        fn inside(d: &Path, deep: bool, look: &mut dyn FnMut(&Path) -> Result<()>) -> Result<()> {
            for e in std::fs::read_dir(d).with_context(|| format!("{} cannot be read", d.display()))?.take(WATCHED) {
                let (e, f) = e.map(|e| (e.path(), e.file_type()))?;
                ensure!(!f?.is_symlink(), "{} is a link: other Macs follow none", e.display());
                if deep {
                    look(&e)?;
                    if std::fs::symlink_metadata(&e)?.is_dir() {
                        inside(&e, true, look)?
                    }
                }
            }
            Ok(())
        }
        for s in read {
            let p = Path::new(s);
            let rest = p.strip_prefix(root).ok().filter(|r| r.components().all(|c| matches!(c, std::path::Component::Normal(_))));
            let rest = rest.with_context(|| format!("this Mac reads nothing outside of {}: {s}", root.display()))?;
            let parts: Vec<&std::ffi::OsStr> = rest.iter().collect();
            ensure!(
                parts.len() >= 2 && parts[0] != PLACE,
                "{s} lies in {} itself: what other Macs read lies in a folder of it (films come into the folder itself); media_manage(op=copy, to=a folder in it, relink=true)",
                root.display()
            );
            // the folders on the way, and the one it lies in
            let mut at = root.to_path_buf();
            for c in &parts[..parts.len() - 1] {
                at.push(c);
                look(&at, &mut seen)?
            }
            inside(&at, false, &mut |_| Ok(()))?;
            // (the sound of a P2 card lies in a folder beside that of its pictures: pn_demux::spans)
            let sound = at.parent().filter(|g| g.starts_with(root) && *g != root).map(|g| g.join("AUDIO"));
            if let Some(a) = sound.filter(|a| std::fs::symlink_metadata(a).is_ok_and(|m| m.is_dir())) {
                look(&a, &mut seen)?;
                inside(&a, false, &mut |_| Ok(()))?
            }
            // the file itself, or a folder that is read where it lies (numbered pictures, # in the name, lie in the folder that is watched)
            if p.file_name().is_some_and(|n| n.to_string_lossy().contains('#')) {
                continue;
            }
            look(p, &mut seen)?;
            if std::fs::symlink_metadata(p)?.is_dir() {
                inside(p, true, &mut |e| look(e, &mut seen))?
            }
        }
        Ok(Watch(seen.into_iter().collect(), dirs))
    }
    /// Nothing of it was changed since. Where only folders on the way were changed, the error is `Again`.
    fn still(&self) -> Result<()> {
        let changed: Vec<&PathBuf> = self.0.iter().filter(|(p, was)| stamp(p, None).ok().as_ref() != Some(was)).map(|x| &x.0).collect();
        if let Some(p) = changed.iter().find(|p| !self.1.contains(**p)) {
            bail!("{} was changed while the film was made: whoever writes there may have put something of this Mac in the place of what the job reads, so the film is not put into the folder", p.display())
        }
        if let Some(p) = changed.first() {
            return Err(AnyError::new(Again(format!("{} was changed while the film was made: the film is made again", p.display()))));
        }
        Ok(())
    }
}
/// Times of files that change by a second at least (servers, HFS+, FAT): what changes during a render has another time than what was seen before it, if it begins
/// so much later.
fn coarse(root: &Path) -> bool {
    let all = sys::mounts();
    let m = all.iter().filter(|m| root.starts_with(&m.path)).max_by_key(|m| m.path.len());
    m.is_none_or(|m| m.fs != "apfs")
}

/// Clones of what a job reads, in `to` (a folder of this Mac that nobody else writes), under the names that they have below `root`: the files, and
/// what else lies in the folder of each (readers look there for the rest of a recording; the sound of a P2 card in `AUDIO` beside it), each opened
/// through no link on the way (`sys::open_no_link`) and cloned of what was opened, with one name unless the person allowed more for the job (`MANY`:
/// one that was not allowed is not cloned, and `names` refuses it).
/// What is done to the shared folder while the film is made reaches none of them: nothing needs to be watched then, and a card that is copied in beside
/// the footage spoils nothing. false: the storage cannot clone there (another volume than the temporary folder of this Mac, not APFS). Without `to`
/// nothing is cloned: what would be is looked at (`names` gathers its files of more than one name).
fn own_copies(root: &Path, read: &[String], to: Option<&Path>, names: &Names) -> Result<bool> {
    let mut done = std::collections::BTreeSet::<PathBuf>::new();
    let mut one = |from: &Path| -> Result<Option<bool>> {
        if done.len() >= WATCHED {
            bail!("the job reads more than {WATCHED} files and folders: other Macs render one that reads fewer")
        }
        if !done.insert(from.to_path_buf()) {
            return Ok(Some(true));
        }
        // (ELOOP: a link on the way)
        let f = sys::open_no_link(from).map_err(|e| match e.raw_os_error() {
            Some(62) => anyhow!("{} is a link: other Macs follow none", from.display()),
            _ => anyhow!("{} cannot be read: {e}", from.display()),
        })?;
        let m = f.metadata()?;
        if m.is_dir() {
            return Ok(None);
        }
        // (a pipe or a device is read by nobody: what is not cloned is not there for the render, which refuses what is missing)
        if !m.is_file() {
            return Ok(Some(true));
        }
        if !names.pass(from, &m) {
            return Ok(Some(true));
        }
        // (without a place for the clones: what would be cloned is only looked at)
        let Some(to) = to else { return Ok(Some(true)) };
        let at = to.join(from.strip_prefix(root)?);
        if let Some(d) = at.parent() {
            std::fs::create_dir_all(d)?
        }
        match sys::clone_opened(&f, &at) {
            Ok(()) => Ok(Some(true)),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::CrossesDevices | std::io::ErrorKind::Unsupported) => Ok(Some(false)),
            Err(e) => bail!("{} cannot be cloned on this Mac: {e}", from.display()),
        }
    };
    // a folder: what lies in it, and in its folders with `deep`
    fn all(d: &Path, deep: bool, one: &mut dyn FnMut(&Path) -> Result<Option<bool>>) -> Result<bool> {
        for e in std::fs::read_dir(d).with_context(|| format!("{} cannot be read", d.display()))?.take(WATCHED) {
            let e = e?.path();
            match one(&e)? {
                Some(false) => return Ok(false),
                None if deep => {
                    if !all(&e, true, one)? {
                        return Ok(false);
                    }
                }
                _ => {}
            }
        }
        Ok(true)
    }
    for s in read {
        let p = Path::new(s);
        let at = p.parent().context("a file without a folder")?;
        if !all(at, false, &mut one)? {
            return Ok(false);
        }
        let sound = at.parent().filter(|g| g.starts_with(root) && *g != root).map(|g| g.join("AUDIO"));
        if let Some(a) = sound.filter(|a| std::fs::symlink_metadata(a).is_ok_and(|m| m.is_dir())) {
            if !all(&a, false, &mut one)? {
                return Ok(false);
            }
        }
        if p.file_name().is_some_and(|n| n.to_string_lossy().contains('#')) {
            continue;
        }
        match one(p)? {
            Some(false) => return Ok(false),
            None => {
                if !all(p, true, &mut one)? {
                    return Ok(false);
                }
            }
            Some(true) => {}
        }
    }
    Ok(true)
}

// ------------------------------------------------------------------ who sends
/// Puts a job there. The film comes into the folder, under the name that the job has.
pub fn send(dir: &Path, p: &Project, j: &RenderJob) -> Result<String> {
    ensure!(dir.is_dir(), "there is no folder {}: it lies on storage that every Mac sees", dir.display());
    let seq = job::sequence(p, j).context("its timeline is gone; choose another one")?;
    let set = ExportSettings::from_params(&j.params)?;
    let out = job::output_path(j, p, seq);
    let ext = file_ext(&out.to_string_lossy());
    if let Some(e) = set.problems(seq, &ext).into_iter().next() {
        bail!("{e}")
    }
    ensure!(
        set.mode == crate::export::Mode::Single && !matches!(set.kind, crate::export::Kind::ImageSequence) && set.sidecar.is_empty() && job::files_at(&out, &set, seq).len() == 1,
        "another Mac renders one file: pictures of a sequence, clips by themselves and files beside the film are rendered here"
    );
    ensure!(!set.patch, "pictures are put into a movie where it lies: render it here");
    ensure!(!set.dcp.encrypt, "the keys of an encrypted package stay on the Mac that makes it: render it here");
    // only what the job needs: what the timeline does not use goes along for nothing, and others read it
    let p = for_others(p, seq.id, set.use_proxies);
    let along = crate::carry::along::of(&p);
    // (what was rendered in place is not drawn)
    let drawn = |k: &str| p.sequences.values().any(|s| s.tracks().any(|t| t.clips.iter().any(|c| c.generator == k)));
    if let Some((_, why)) = along.missing.iter().find(|m| drawn(&m.0)) {
        bail!("{why}")
    }
    let far = outside(&p, dir);
    ensure!(
        far.is_empty(),
        "{} files of the project do not lie in {}: {}; other Macs read nothing else. media_manage(op=copy, to=a folder in it, relink=true) brings them there",
        far.len(),
        dir.display(),
        far.iter().take(3).cloned().collect::<Vec<_>>().join(", ")
    );
    // as every Mac reads it: without a link on the way, under the name that the folder has without them
    let root = std::fs::canonicalize(dir)?;
    let mut p = p;
    places::rename(&mut p, |_, f| std::fs::canonicalize(f).ok().filter(|r| r.starts_with(&root)).map(|r| r.to_string_lossy().into_owned()).filter(|r| r != f));
    Watch::of(&root, &reads(&p), None)?;
    let file = out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let file = plain_name(&file).context("the file has no name that other Macs take")?.to_string();
    // (hooks are of the Mac that has them)
    let mut params = j.params.clone();
    params.reset("hooks");
    let s = Sent { name: if j.name.is_empty() { file_stem(&file).to_string() } else { j.name.clone() }, file, timeline: seq.id, range: job::range(j, seq)?, folder: root.to_string_lossy().into(), params, at: now(), version: version().into(), by_ai: j.by_ai.clone() };
    let id = pn_model::doc::new_uuid();
    let to = place(dir).join("jobs").join(&id);
    ground::folder(&to)?;
    write_atomic(&to.join("project.pounce"), pn_model::serialize::project_bytes(&p, None)?.as_bytes())?;
    // the templates of its graphics, which every Mac keeps in a library of its own
    for (f, from) in along.files {
        let at = to.join(f);
        ground::folder(at.parent().unwrap_or(&to))?;
        std::fs::copy(&from, &at).with_context(|| format!("{} cannot be written: is the storage there, and may this Mac write to it?", at.display()))?;
    }
    // (last: whoever sees it sees all of it)
    write(&to.join("job.json"), &s)?;
    Ok(id)
}
/// The project as a job needs it: its timeline and what that shows (`carry::package::only`), without what people wrote about it, what belongs to this Mac and the
/// names of what it does not use.
fn for_others(p: &Project, timeline: Id, proxies: bool) -> Project {
    let mut q = crate::carry::package::only(p, &[timeline], true);
    crate::carry::package::strip_private(&mut q);
    q.active_sequence = timeline;
    (q.queue, q.draft, q.snapshots, q.notes, q.bins, q.stills, q.handoffs, q.media_fields) = Default::default();
    q.writing = Default::default();
    for s in q.sequences.values_mut() {
        let s = Arc::make_mut(s);
        (s.comments, s.notes, s.script) = Default::default();
    }
    for m in q.media.values_mut() {
        let m = Arc::make_mut(m);
        (m.notes, m.keywords, m.fields, m.rating, m.flags) = Default::default();
        if !proxies {
            m.proxy_path.clear()
        }
    }
    q
}
/// It is not begun any more, and ends where it is rendered.
pub fn cancel(dir: &Path, id: &str) -> Result<()> {
    let d = job_dir(dir, id)?;
    ensure!(!d.join("done.json").exists(), "it is rendered already");
    write(&d.join("cancel.json"), &json!({"at": now()}))
}
/// What has failed is tried again.
pub fn again(dir: &Path, id: &str) -> Result<()> {
    let d = job_dir(dir, id)?;
    ensure!(!d.join("done.json").exists(), "it is rendered already");
    for f in failures(&d).into_iter().map(|f| f.0).chain([d.join("cancel.json")]) {
        let _ = std::fs::remove_file(f);
    }
    Ok(())
}
fn job_dir(dir: &Path, id: &str) -> Result<PathBuf> {
    let d = place(dir).join("jobs").join(plain_name(id).context("this is no job of the folder")?);
    // (a link leads elsewhere, where nothing is written or taken away)
    ensure!(within(dir, &d) && d.join("job.json").is_file(), "there is no job {id} in {}", dir.display());
    Ok(d)
}
fn failures(d: &Path) -> Vec<(PathBuf, Outcome)> {
    let mut v: Vec<PathBuf> = (0..100).map(|n| d.join(format!("failed-{n}.json"))).take_while(|f| f.is_file()).collect();
    v.sort();
    v.into_iter().filter_map(|f| read(&f).map(|o| (f, o))).collect()
}
fn look(d: &Path) -> Option<Job> {
    let (id, sent) = (d.file_name()?.to_string_lossy().into_owned(), read::<Sent>(&d.join("job.json"))?);
    let failed: Vec<Outcome> = failures(d).into_iter().map(|f| f.1).collect();
    let tries = failed.len();
    let claim = claims::look(&d.join("taken.json")).filter(|s| s.there);
    let state = if let Some(o) = read::<Outcome>(&d.join("done.json")) {
        State::Done(o)
    } else if d.join("cancel.json").exists() {
        State::Cancelled
    } else if let Some(c) = claim {
        State::Rendering(node_name(&c.who), c.what["progress"].as_f64().unwrap_or(0.0) as f32)
    } else if tries >= TRIES {
        State::Failed(failed)
    } else {
        State::Waiting
    };
    Some(Job { id, sent, state, tries })
}
/// Jobs of a folder, those that came first first.
pub fn jobs(dir: &Path) -> Vec<Job> {
    // (folders and no links: whoever writes there leads nobody elsewhere)
    let at = place(dir).join("jobs");
    if !within(dir, &at) {
        return vec![];
    }
    let own = |e: &std::fs::DirEntry| e.file_type().is_ok_and(|t| t.is_dir());
    let mut v: Vec<Job> = std::fs::read_dir(at).into_iter().flatten().flatten().take(10_000).filter(own).filter_map(|e| look(&e.path())).collect();
    v.sort_by(|a, b| (a.sent.at, &a.id).cmp(&(b.sent.at, &b.id)));
    v
}
/// It is what its name says: no link on the way there.
fn within(dir: &Path, p: &Path) -> bool {
    let rest = p.strip_prefix(dir).ok();
    std::fs::canonicalize(dir).ok().zip(rest).is_some_and(|(d, r)| std::fs::canonicalize(p).is_ok_and(|p| p == d.join(r)))
}
fn node_name(w: &Who) -> String {
    if w.name.is_empty() { w.host.trim_end_matches(".local").into() } else { w.name.clone() }
}
/// Macs that render for this folder, and whether they are there.
pub fn nodes(dir: &Path) -> Vec<Node> {
    let files = std::fs::read_dir(place(dir).join("macs")).into_iter().flatten().flatten().take(1000).map(|e| e.path());
    let one = |f: PathBuf| {
        let s = claims::look(&f)?;
        let word = |k: &str| s.what[k].as_str().unwrap_or("").to_string();
        Some(Node { name: node_name(&s.who), there: s.there, doing: word("doing"), version: word("version"), mine: s.who.host == sys::host_name() && s.who.pid == std::process::id() as i32 })
    };
    let mut v: Vec<Node> = files.filter_map(one).collect();
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v
}

// ------------------------------------------------------------------ who renders
/// This Mac renders for a folder, as long as this is there.
pub struct Worker {
    stop: Arc<AtomicBool>,
    ended: Option<std::sync::mpsc::Receiver<()>>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Release);
        // (it ends at its next look, or when the render that it stops has ended: nobody waits for that longer than STOPS, also not the window)
        if let Some(r) = self.ended.take() {
            let _ = r.recv_timeout(STOPS);
        }
    }
}
impl Worker {
    /// `told` hears what is being done, in words; empty: it waits for work.
    pub fn start(ex: Arc<Exporter>, dir: &Path, told: impl Fn(&str) + Send + 'static) -> Result<Worker> {
        ensure!(dir.is_dir(), "there is no folder {}: it lies on storage that every Mac sees", dir.display());
        for d in ["jobs", "macs"] {
            ground::folder(&place(dir).join(d))?
        }
        let at = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
        let mut f = FOLDERS.lock();
        f.retain(|x| *x != at);
        f.push(at);
        drop(f);
        let (stop, dir) = (Arc::new(AtomicBool::new(false)), dir.to_path_buf());
        let (s, (tx, rx)) = (stop.clone(), std::sync::mpsc::channel());
        std::thread::Builder::new().name("pounce.farm".into()).spawn(move || {
            serve(&ex, &dir, &s, &told);
            let _ = tx.send(());
        })?;
        Ok(Worker { stop, ended: Some(rx) })
    }
}
fn serve(ex: &Arc<Exporter>, dir: &Path, stop: &AtomicBool, told: &dyn Fn(&str)) {
    let me = Who::me(&pn_model::doc::new_uuid(), "");
    let mut own: Option<Claim> = None;
    let at = place(dir).join("macs").join(format!("{}-{}.json", claims::mac(), me.pid));
    let say = |own: &mut Option<Claim>, doing: &str| {
        let what = json!({"doing": doing, "version": version()});
        let there = own.as_mut().is_some_and(|c| c.say(&me, &what) && c.beat());
        if !there {
            *own = claims::take(&at, &me, &what).ok().and_then(|r| r.ok())
        }
    };
    let mut beat = std::time::Instant::now() - claims::BEAT;
    let mut agains: std::collections::HashMap<String, usize> = Default::default();
    while !stop.load(Acquire) && !life_over() {
        if beat.elapsed() >= claims::BEAT {
            say(&mut own, "");
            beat = std::time::Instant::now()
        }
        // (what failed here goes to another Mac first, if there is one)
        let others = nodes(dir).iter().any(|n| n.there && !n.mine);
        let next = jobs(dir).into_iter().filter(|j| j.state == State::Waiting).find(|j| {
            let failed_here = failures(&place(dir).join("jobs").join(&j.id)).iter().any(|f| f.1.node == node_name(&me) && f.1.file == me.token);
            !failed_here || !others
        });
        let d = next.as_ref().map(|j| place(dir).join("jobs").join(&j.id));
        let claim = d.as_ref().and_then(|d| claims::take(&d.join("taken.json"), &me, &json!({"progress": 0.0})).ok()?.ok());
        let (Some(j), Some(d), Some(mut c)) = (next, d, claim) else {
            let t = std::time::Instant::now();
            while t.elapsed() < LOOK && !stop.load(Acquire) {
                std::thread::sleep(Duration::from_millis(50))
            }
            continue;
        };
        // (somebody may have finished it between the look and the turn)
        if look(&d).is_none_or(|j| matches!(j.state, State::Done(_) | State::Cancelled)) {
            continue;
        }
        told(&j.sent.name);
        say(&mut own, &j.sent.name);
        let t0 = std::time::Instant::now();
        let r = render(ex, dir, &d, &j.sent, &mut |p| {
            if beat.elapsed() >= claims::BEAT {
                c.beat();
                say(&mut own, &j.sent.name);
                beat = std::time::Instant::now()
            }
            c.say(&me, &json!({"progress": (p * 100.0).round() / 100.0}));
            // (somebody else has taken it over: this Mac was silent for too long)
            !stop.load(Acquire) && c.still() && !d.join("cancel.json").exists()
        });
        let o = |r: Outcome| Outcome { node: node_name(&me), seconds: (t0.elapsed().as_secs_f64() * 10.0).round() / 10.0, ..r };
        // (only folders on the way were changed: made again, which is no failure as long as it is not always so)
        let again = r.as_ref().err().and_then(|e| e.downcast_ref::<Again>()).map(|a| a.0.clone());
        let n = again.as_ref().map_or(0, |_| *agains.entry(j.id.clone()).and_modify(|n| *n += 1).or_insert(1));
        let r = match again {
            Some(_) if n < AGAIN => Ok(None),
            Some(a) => Err(anyhow!("{a}, {n} times: what lies on the way to the footage changes all the time")),
            None => r,
        };
        let wrote = match r {
            Ok(Some(x)) => write(&d.join("done.json"), &o(x)),
            // (stopped here, or taken over: it is nobody's failure)
            Ok(None) => Ok(()),
            Err(e) => {
                let n = failures(&d).len();
                let many = e.downcast_ref::<Many>().map(|m| m.1.clone()).unwrap_or_default();
                write(&d.join(format!("failed-{n}.json")), &o(Outcome { error: format!("{e:#}"), file: me.token.clone(), many, ..Default::default() }))
            }
        };
        if let Err(e) = wrote {
            logw!("farm", "{e:#}")
        }
        told("")
    }
}
fn life_over() -> bool {
    life::check().is_err()
}
/// The project of the job of `d` in the folder `root` (read through no link: a project of this Mac is none of the job's), with the names that the
/// folder has here; a project of what the job itself reads (files beside the film, pictures to write over it); and what both read.
fn job_reads(root: &Path, d: &Path, s: &Sent) -> Result<(Project, Project, Vec<String>)> {
    let text = bounded::read_through_no_link(&d.join("project.pounce"), bounded::PROJECT).map_err(|e| anyhow!("{e}")).and_then(|b| Ok(String::from_utf8(b)?));
    let mut p = text.and_then(|t| pn_model::serialize::project_from_str(&t, Some(d))).context("the project of the job cannot be read")?;
    // the folder may have another name here
    let (there, here) = (s.folder.trim_end_matches('/').to_string(), root.to_string_lossy().trim_end_matches('/').to_string());
    if there != here {
        places::rename(&mut p, |_, f| f.strip_prefix(&there).filter(|r| r.starts_with('/')).map(|r| format!("{here}{r}")));
    }
    let mut own = Project { queue: vec![RenderJob { params: s.params.clone(), ..Default::default() }], ..Default::default() };
    own.draft = Default::default();
    let read = [reads(&p), reads(&own)].concat();
    Ok((p, own, read))
}
/// The templates of graphics that the job of `d` (named without a link on the way) brings come into the library of this Mac where it does not have them: each is
/// taken as it was read, once that is what its key says that it is, so that nothing comes that whoever put it there did not have before. No link is followed.
fn graphics(d: &Path, p: &Project) -> Result<()> {
    for key in crate::carry::along::keys(p) {
        let f = d.join(crate::carry::along::dir(&key));
        if std::fs::canonicalize(&f).is_ok_and(|r| r == f) {
            pn_media::web::ograf::take_in(&f, &key)?;
        }
    }
    Ok(())
}
/// Renders a job of the folder into the folder. None: it was stopped.
fn render(ex: &Arc<Exporter>, dir: &Path, d: &Path, s: &Sent, go_on: &mut dyn FnMut(f32) -> bool) -> Result<Option<Outcome>> {
    // (read through no link: a project of this Mac is none of the job's)
    let root = std::fs::canonicalize(dir)?;
    let d = &root.join(d.strip_prefix(dir).context("the job is not in the folder")?);
    // (the job as it is: what the person allowed for it is of this one)
    let names = Names::of(&root, d, &d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())?;
    let (mut p, mut own, read) = job_reads(&root, d, s)?;
    let far = outside(&p, dir);
    ensure!(far.is_empty(), "this Mac reads nothing outside of {}: {}", dir.display(), far.iter().take(3).cloned().collect::<Vec<_>>().join(", "));
    ensure!(p.seq(s.timeline).is_some(), "the timeline of the job is not in its project");
    let set = ExportSettings::from_params(&s.params)?;
    ensure!(!set.dcp.encrypt, "the keys of an encrypted package stay on the Mac that makes it: it is rendered there");
    ensure!(outside(&own, dir).is_empty(), "this Mac reads nothing outside of {}", dir.display());
    let name = plain_name(&s.file).context("the name of the film is none")?;
    ensure!(s.version == version(), "the job is of Pounce {}, this Mac has {}: another version may make another film", s.version, version());
    let watch = Watch::of(&root, &read, Some(&names))?;
    // made on this Mac, where nobody else reads it while it is made, under a name of its own
    struct Own(PathBuf, PathBuf, PathBuf);
    impl Drop for Own {
        fn drop(&mut self) {
            // (what was made and did not go to its place, the clones of what it read; then the folder, when it is empty)
            let _ = std::fs::remove_file(&self.1);
            let _ = std::fs::remove_dir_all(&self.2);
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let here = std::env::temp_dir().join(format!("pounce-farm-{}", pn_model::doc::new_uuid()));
    std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700).create(&here)?;
    let tmp = Own(here.clone(), here.join(name), here.join("read"));
    // what it reads, cloned where the storage can; else as it is now, watched; on storage whose times change by seconds, the render begins when such a
    // time has passed
    let cloned = own_copies(&root, &read, Some(&tmp.2), &names)?;
    names.end()?;
    ensure!(identity(&root, d).is_ok_and(|j| j == names.job), "{} was made again while this Mac read it: it is not rendered", d.display());
    graphics(d, &p)?;
    let watch = match cloned {
        true => {
            let (from, to) = (root.to_string_lossy().trim_end_matches('/').to_string(), tmp.2.to_string_lossy().into_owned());
            let there = |_: places::Place, f: &str| f.strip_prefix(&from).filter(|r| r.starts_with('/')).map(|r| format!("{to}{r}"));
            places::rename(&mut p, there);
            places::rename(&mut own, there);
            None
        }
        false => Some(watch),
    };
    let seq = p.seq(s.timeline).cloned().context("the timeline of the job is not in its project")?;
    let mut set = ExportSettings::from_params(&own.queue[0].params)?;
    (set.hooks, set.refuse_missing, set.by_ai) = (String::new(), true, s.by_ai.clone());
    if watch.is_some() && coarse(&root) {
        let t = std::time::Instant::now();
        while t.elapsed() < Duration::from_millis(2100) {
            if !go_on(0.0) {
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(50))
        }
    }
    ensure!(s.range.0 >= 0 && s.range.1 <= seq.frame_count(), "the timeline of the job has other frames than it says");
    let id = ex.add_snapshot_range(Arc::new(p), seq, &tmp.1, set, s.range)?;
    loop {
        let st = ex.wait(id, Duration::from_millis(250)).context("the render is gone")?;
        match st.state {
            JobState::Done => {
                ex.forget(id);
                if let Some(w) = &watch {
                    w.still()?
                }
                let to = put(Path::new(&st.path), d, dir, name)?;
                return Ok(Some(Outcome { file: to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), size: st.size, warnings: st.warnings, ..Default::default() }));
            }
            JobState::Failed => bail!("{}", st.error),
            JobState::Cancelled => return Ok(None),
            _ if !go_on(st.progress) => {
                ex.cancel(id);
                let _ = ex.wait(id, Duration::from_secs(30));
                return Ok(None);
            }
            _ => {}
        }
    }
}
/// The film, whole, into the folder, under its name or the next one that nothing has: never over anything, also not over what came meanwhile.
fn put(made: &Path, d: &Path, dir: &Path, name: &str) -> Result<PathBuf> {
    // (from another volume it is copied beside the job first, under a name of its own: in the folder it is whole or not there)
    struct Beside(PathBuf, PathBuf);
    impl Drop for Beside {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.1);
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let (mut from, mut beside) = (made.to_path_buf(), None);
    for _ in 0..NAMES {
        let to = free_place(&dir.join(name)).with_context(|| format!("no name like {name} is free in {}", dir.display()))?;
        match sys::rename_new(&from, &to) {
            Ok(()) => return Ok(to),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices && beside.is_none() => {
                let b = d.join(format!("film-{}", pn_model::doc::new_uuid()));
                std::fs::create_dir(&b)?;
                let b = Beside(b.clone(), b.join(name));
                // (a new file, not what somebody put there meanwhile: a link is not followed)
                let copied = std::fs::OpenOptions::new().write(true).create_new(true).open(&b.1).and_then(|mut o| std::io::copy(&mut std::fs::File::open(&from)?, &mut o));
                copied.with_context(|| format!("the film cannot be copied to {}", b.0.display()))?;
                from = b.1.clone();
                beside = Some(b)
            }
            Err(e) => bail!("the film cannot be put to {}: {e}", to.display()),
        }
    }
    bail!("no name like {name} is free in {}", dir.display())
}
/// The name, or the next one that nothing has: a link that leads nowhere has it too.
fn free_place(f: &Path) -> Option<PathBuf> {
    let (stem, ext) = (f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), f.extension().map_or(String::new(), |e| format!(".{}", e.to_string_lossy())));
    std::iter::once(f.to_path_buf()).chain((2..NAMES).map(|n| f.with_file_name(format!("{stem} {n}{ext}")))).find(|p| std::fs::symlink_metadata(p).is_err())
}
/// As it is told to agents and shown.
pub fn told(j: &Job) -> Value {
    let mut o = json!({"id": j.id, "name": j.sent.name, "file": j.sent.file, "sent_unix": j.sent.at, "tries": j.tries});
    match &j.state {
        State::Waiting => o["state"] = json!("waiting"),
        State::Rendering(by, p) => (o["state"], o["by"], o["progress"]) = (json!("rendering"), json!(by), json!(p)),
        State::Done(x) => (o["state"], o["by"], o["file"], o["bytes"], o["seconds"], o["warnings"]) = (json!("done"), json!(x.node), json!(x.file), json!(x.size), json!(x.seconds), json!(x.warnings)),
        State::Failed(x) => {
            (o["state"], o["errors"]) = (json!("failed"), json!(x.iter().map(|e| format!("{}: {}", e.node, e.error)).collect::<Vec<_>>()));
            // (the person at a Mac that renders may allow files of more than one name for it: deliver op=node_add allow, which lets it read
            // these, and no other)
            if x.iter().any(|e| e.error.contains(MANY)) {
                o["allow"] = json!(true);
                o["files"] = json!(named(x));
            }
        }
        State::Cancelled => o["state"] = json!("cancelled"),
    }
    o
}

#[cfg(test)]
mod tests;
