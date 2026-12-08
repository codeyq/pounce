//! Folders that are watched (media-watch-folder): what is written into them from then on is imported, each file once, when it is whole: when it has stayed as it is for
//! a while, is there to the end that it says itself, nobody writes into it any more, and it can be read. Pictures with numbers that a program writes one after
//! another are one sequence. What came before it was whole (its writer paused longer than the folder waits) is taken up again whole, and says so (`MediaItem::grew`).
use crate::Engine;
use crate::import::{self, Watch};
use crate::lapse::Numbers;
use parking_lot::Mutex;
use pn_base::numbered::Numbered as Name;
use pn_base::*;
use pn_model::{Grew, MediaItem, Numbered, Pictures};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::time::{Duration, Instant, SystemTime};

/// So long a file must have stayed as it is, when it says itself how long it is and is there to its end. One that says nothing rests longer, one that may be silence or
/// room that nothing was written to longer still. One of which something is missing is not whole and is not imported; a person can. A folder may wait longer
/// (`Folder::wait`).
pub const REST: Duration = Duration::from_secs(2);
/// Of a file that says how long it is; that does not, made of pieces that do; of any other such file; of one that ends with noughts; of one that has holes on the disk
/// as well: in halves of `REST`.
const SAYS_IT: u32 = 2;
const PIECES: u32 = 5;
const SAYS_NOTHING: u32 = 30;
const NOUGHTS: u32 = 10;
const HOLES: u32 = 120;
/// The longest wait that a folder may be given.
pub const LONGEST: Duration = Duration::from_secs(3600);
/// Why a file is waited for, and for how long, in halves of `REST` (nothing: until it is another one).
fn rests(p: &Path) -> (Why, Option<u32>) {
    use std::os::macos::fs::MetadataExt;
    // (what takes less room on the disk than it is long has holes, unless the system keeps it compressed: UF_COMPRESSED)
    let holes = std::fs::metadata(p).is_ok_and(|m| m.st_flags() & 0x20 == 0 && m.st_blocks() * 512 + (1 << 13) < m.len());
    let whole = pn_demux::whole::whole(p);
    match (whole, if whole == Some(false) { None } else { pn_demux::whole::written(p, holes) }) {
        (Some(false), _) => (Why::Short, None),
        (_, Some(false)) => (Why::Room, None),
        (_, None) if holes => (Why::Noughts, Some(HOLES)),
        (None, _) => (Why::SaysNothing, Some(if pn_demux::whole::ends_with_a_piece(p) { PIECES } else { SAYS_NOTHING })),
        (Some(true), None) => (Why::Noughts, Some(NOUGHTS)),
        (Some(true), Some(true)) => (Why::Rests, Some(SAYS_IT)),
    }
}
/// Why a file that is there has not come yet.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// It changed a moment ago.
    Rests,
    /// There is less of it than it says.
    Short,
    /// Its room is there, and not all of its pictures.
    Room,
    /// It does not say how long it is.
    SaysNothing,
    /// It ends with noughts.
    Noughts,
    /// Another program has it open for writing.
    Written,
    /// It was whole, and could not be read.
    Unreadable,
    /// It is a picture of a sequence that is still being written.
    Sequence,
}
impl Why {
    pub fn id(self) -> &'static str {
        match self {
            Why::Rests => "rests",
            Why::Short => "incomplete",
            Why::Room => "room",
            Why::SaysNothing => "no_end",
            Why::Noughts => "zeros",
            Why::Written => "written",
            Why::Unreadable => "unreadable",
            Why::Sequence => "sequence",
        }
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
    /// So long at least a file stands still before it comes; None: as long as its kind needs (`REST` and the rests by kind).
    pub wait: Option<Duration>,
    /// What comes is not imported: it is told to whoever takes versions of shots (`Watched::on_came`), comp-io.
    pub returns: bool,
    /// What comes are photographs, one by one, and not the pictures of a sequence: `Photos` says where they go.
    pub photos: bool,
    /// Of returns: what is in it already is told once (it came while nobody watched).
    fresh: bool,
    /// The project that it is for (`Document::opened`).
    opened: u64,
}
impl Folder {
    /// How long a file of a kind that rests `halves` stands still here before it comes.
    fn rest(&self, rest: Duration, halves: u32) -> Duration {
        // (who photographs waits for every one of them; a program that writes it has it open)
        (rest * halves / if self.photos { 4 } else { 2 }).max(self.wait.unwrap_or_default())
    }
}
#[derive(Clone, Debug)]
enum Seen {
    /// It was there before, or was imported. `guess`: so long, without a word of its own that this is all of it.
    Done { is: Option<Same>, guess: Option<u64> },
    /// It was there before or was imported, and is not there any more.
    Gone(Option<Same>),
    Grows(Grows),
}
#[derive(Clone, Debug)]
struct Grows {
    len: u64,
    changed: Option<SystemTime>,
    since: Instant,
    tried: bool,
    /// Why it is waited for, and how long it has to rest, once that was asked (nothing: it is not whole).
    whole: Option<(Why, Option<u32>)>,
    why: Why,
    /// Another one lay under its name and went away, or lies there no more.
    anew: bool,
    /// It was imported as if it was all of it, and goes on.
    more: bool,
}
impl Grows {
    fn new(len: u64, changed: Option<SystemTime>, since: Instant) -> Grows {
        Grows { len, changed, since, tried: false, whole: None, why: Why::Rests, anew: false, more: false }
    }
}
/// A file that is whole, as far as it can be known.
pub struct Ready {
    pub path: PathBuf,
    /// Another one lay under its name and went away.
    pub anew: bool,
    /// The pool has the beginning of it.
    pub more: bool,
    /// It says nothing of its length.
    guess: Option<u64>,
    /// So long it stood still.
    waited: Duration,
}
/// Pictures of a sequence whose newest ones are whole (and none comes after them).
pub struct Run {
    key: Key,
    /// All of them that are there, by their numbers.
    all: BTreeMap<i64, PathBuf>,
    /// Those that came since it was taken last.
    new: Vec<Ready>,
    /// The item that it became before (or that its first picture became, alone).
    item: Option<Id>,
}
/// The pictures that are one sequence: folder, what their names begin and end with.
type Key = (PathBuf, String, String);
fn key_of(p: &Path) -> Option<(Key, i64)> {
    let (n, k) = Name::of(p)?;
    Some(((n.dir, n.prefix, n.ext), k))
}
/// Pictures with numbers that are written one after another are the frames of a sequence: film (EXR, DPX, ...), and what a program writes; what a camera says it took
/// is a photograph, documents and drawings are none.
fn frames(p: &Path) -> bool {
    const NONE: &[&str] = &["pdf", "ai", "eps", "svg", "psd", "psb", "json", "lottie", "gif"];
    pn_media::is_image(p) && !NONE.contains(&file_ext(&p.to_string_lossy()).as_str()) && (pn_media::is_film(p) || pn_media::recorded_by(p).is_none())
}
/// More numbers than this missing end a sequence (`numbers::HOLE`).
const HOLE: i64 = crate::numbers::HOLE;
/// A file whatever it is called: its volume, its number there, its length and when it was written to.
type Same = (u64, u64, u64, i64, i64);
fn same(p: &Path) -> Option<Same> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(p).ok()?;
    Some((m.dev(), m.ino(), m.len(), m.mtime(), m.mtime_nsec()))
}
/// The same file, as it was (a volume that was away may have another number).
fn still(a: &Option<Same>, b: &Option<Same>) -> bool {
    matches!((a, b), (Some(a), Some(b)) if (a.1, a.2, a.3, a.4) == (b.1, b.2, b.3, b.4))
}
/// What is known of a folder.
#[derive(Default)]
struct State {
    seen: HashMap<PathBuf, Seen>,
    /// Whether the pictures that begin and end so are frames (`frames`), asked once.
    kinds: HashMap<Key, bool>,
    /// What the pictures of a sequence became.
    items: HashMap<Key, Id>,
}
/// Told the folder that something came into, of folders whose files are versions of shots.
pub type Came = Arc<dyn Fn(&Path) + Send + Sync>;
/// Photographs that come into a folder: where they go, in the step that imports them, and what is done with them then.
pub struct Photos {
    pub place: Box<dyn Fn(&Path, &mut pn_model::Project, &[Id]) -> Result<()> + Send + Sync>,
    pub then: Box<dyn Fn(&Path, &[Id]) + Send + Sync>,
}
#[derive(Default)]
pub struct Watched {
    list: Mutex<Vec<(Folder, State)>>,
    /// Who takes what comes into folders of returns.
    came: Mutex<Option<Came>>,
    /// Who takes photographs that come.
    photos: Mutex<Option<Arc<Photos>>>,
    /// The shot folders of the project that is open as they were looked at last, and of which opening (`follow_shots`).
    shots: Mutex<(u64, Vec<String>)>,
    /// What was imported or there before, by folder: under another name in it, it is no other recording.
    known: Mutex<HashMap<PathBuf, std::collections::HashSet<Same>>>,
    running: AtomicBool,
    /// Held while what came is taken in, with what is done with it then.
    taking: Mutex<()>,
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
/// What came of a folder: files, and the pictures of sequences.
pub type Found = (Folder, Vec<Ready>, Vec<Run>);
impl Watched {
    pub fn folders(&self) -> Vec<Folder> {
        self.list.lock().iter().map(|x| x.0.clone()).collect()
    }
    /// Whether a folder is watched for media; nothing while it is being looked into.
    pub fn any(&self) -> Option<bool> {
        Some(self.list.try_lock()?.iter().any(|x| !x.0.photos))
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
                let is = if comes { Seen::Grows(Grows::new(len, changed, now)) } else { Seen::Done { is: same(&p), guess: None } };
                (p, is)
            })
            .collect();
        // (what came while it was watched already is new)
        let again = self.list.lock().iter().any(|x| x.0.path == path);
        if !again {
            self.known.lock().insert(path.to_path_buf(), seen.iter().filter(|s| matches!(s.1, Seen::Done { .. })).filter_map(|s| same(s.0)).collect());
        }
        let folder = Folder { path: path.to_path_buf(), bin, proxy: false, wait: None, returns: false, photos: false, fresh: false, opened };
        let mut l = self.list.lock();
        match l.iter_mut().find(|x| x.0.path == folder.path) {
            // (what it waits for goes on being waited for; whether proxies are made of it, how long it waits and whether it holds returns stay as they are)
            Some(x) => x.0 = Folder { proxy: x.0.proxy, wait: x.0.wait, returns: x.0.returns, photos: x.0.photos, fresh: x.0.fresh, ..folder },
            None => l.push((folder, State { seen, ..Default::default() })),
        }
    }
    /// What comes into it is a version of a shot, and goes to `on_came` instead of the pool; none is watched there: false.
    pub fn returns(&self, path: &Path, on: bool) -> bool {
        let mut l = self.list.lock();
        let Some(x) = l.iter_mut().find(|x| x.0.path == path) else { return false };
        x.0.returns = on;
        true
    }
    /// Who is told of what comes into folders of returns (the commands of shots, which place versions).
    pub fn on_came(&self, f: Came) {
        *self.came.lock() = Some(f)
    }
    /// What comes into it are photographs, and go to `on_photos`; none is watched there: false.
    pub fn photos(&self, path: &Path, on: bool) -> bool {
        let mut l = self.list.lock();
        let Some(x) = l.iter_mut().find(|x| x.0.path == path) else { return false };
        x.0.photos = on;
        true
    }
    /// Who takes the photographs that come (the commands of albums).
    pub fn on_photos(&self, f: Photos) {
        *self.photos.lock() = Some(Arc::new(f))
    }
    /// Whether proxies are rendered of what comes; none is watched there: false.
    pub fn proxies(&self, path: &Path, on: bool) -> bool {
        let mut l = self.list.lock();
        let Some(x) = l.iter_mut().find(|x| x.0.path == path) else { return false };
        x.0.proxy = on;
        true
    }
    /// How long at least a file stands still in it before it comes (None: as long as its kind needs); none is watched there: false.
    pub fn wait(&self, path: &Path, wait: Option<Duration>) -> bool {
        let mut l = self.list.lock();
        let Some(x) = l.iter_mut().find(|x| x.0.path == path) else { return false };
        x.0.wait = wait.map(|w| w.min(LONGEST));
        true
    }
    /// Watches it no more; none: none of them. How many were.
    pub fn end(&self, path: Option<&Path>) -> usize {
        let mut l = self.list.lock();
        let n = l.len();
        l.retain(|x| path.is_some_and(|p| x.0.path != p));
        n - l.len()
    }
    /// The look at the folders that is under way is through, with all that is done with what came; false: it takes longer than `most`.
    pub fn settled(&self, most: Duration) -> bool {
        self.taking.try_lock_for(most).is_some()
    }
    /// What is there in a folder that is watched and has not come yet, and why.
    pub fn waiting(&self, path: &Path) -> Vec<(PathBuf, Why)> {
        let l = self.list.lock();
        let of = |x: &State| x.seen.iter().filter_map(|(p, s)| if let Seen::Grows(g) = s { Some((p.clone(), g.why)) } else { None }).collect::<Vec<_>>();
        let mut v = l.iter().find(|x| x.0.path == path).map_or(vec![], |x| of(&x.1));
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    }
    /// The files that are whole now and were not imported yet.
    pub fn look(&self, now: Instant, rest: Duration) -> Vec<Found> {
        self.look_in(now, rest, None)
    }
    /// `look`, of the folders of the project that has the place (`opened`) and of returns: those of a project that lies beside it wait for it.
    fn look_in(&self, now: Instant, rest: Duration, opened: Option<u64>) -> Vec<Found> {
        let mut out = vec![];
        let known = self.known.lock();
        for (folder, state) in self.list.lock().iter_mut().filter(|x| x.0.returns || opened.is_none_or(|o| o == x.0.opened)) {
            let seen = &mut state.seen;
            let mut ready: Vec<(PathBuf, Duration)> = vec![];
            let files = there(&folder.path);
            // what is gone: another one may come under its name
            let here: std::collections::HashSet<&Path> = files.iter().map(|f| f.0.as_path()).collect();
            for (_, s) in seen.iter_mut().filter(|s| !here.contains(s.0.as_path())) {
                match s {
                    Seen::Done { is, .. } => *s = Seen::Gone(*is),
                    Seen::Grows(g) if g.more || g.anew => *s = Seen::Gone(None),
                    _ => {}
                }
            }
            seen.retain(|p, s| here.contains(p.as_path()) || matches!(s, Seen::Gone(_)));
            for (p, len, changed) in &files {
                let (len, changed) = (*len, *changed);
                match seen.get_mut(p) {
                    // (what lies under its name now may be another file: one that is written anew in its place is the same, and one that was taken for whole may go on)
                    Some(Seen::Done { is: Some(x), guess }) if same(p).is_some_and(|s| s.1 == x.1) => {
                        if guess.is_some_and(|g| len > g) {
                            seen.insert(p.clone(), Seen::Grows(Grows { more: true, ..Grows::new(len, changed, now) }));
                        } else if !still(&Some(*x), &same(p)) {
                            // (written again in its place: another recording, or the same one again, which brings nothing)
                            seen.insert(p.clone(), Seen::Grows(Grows { anew: true, ..Grows::new(len, changed, now) }));
                        }
                    }
                    Some(Seen::Grows(g)) if (g.len, g.changed) == (len, changed) => {
                        let for_ = now.saturating_duration_since(g.since);
                        // (asked once it stood still for a moment: what is in it is read for that)
                        if len > 0 && !g.tried && for_ >= rest / 4 {
                            let (why, n) = *g.whole.get_or_insert_with(|| rests(p));
                            g.why = why;
                            if let Some(need) = n.map(|n| folder.rest(rest, n)).filter(|need| for_ >= *need) {
                                ready.push((p.clone(), need))
                            }
                        }
                    }
                    Some(Seen::Gone(is)) if still(is, &same(p)) => {
                        let is = *is;
                        seen.insert(p.clone(), Seen::Done { is, guess: None });
                    }
                    old => {
                        // (another file under the name of one that came, or of one that went away, is another recording unless it is the same one)
                        let anew = matches!(old, Some(Seen::Gone(_) | Seen::Done { .. }) | Some(Seen::Grows(Grows { anew: true, .. })));
                        let more = matches!(old, Some(Seen::Grows(Grows { more: true, .. })));
                        let here = old.is_none() && same(p).is_some_and(|s| known.get(&folder.path).is_some_and(|k| k.contains(&s)));
                        let now = if here { Seen::Done { is: same(p), guess: None } } else { Seen::Grows(Grows { anew, more, ..Grows::new(len, changed, now) }) };
                        seen.insert(p.clone(), now);
                    }
                }
            }
            // (nobody writes into them: asked once for all of them)
            if !ready.is_empty() {
                let written = sys::written_by_others(&ready.iter().map(|r| r.0.clone()).collect::<Vec<_>>());
                ready.retain(|(p, _)| {
                    let held = written.contains(p);
                    if held && let Some(Seen::Grows(g)) = seen.get_mut(p) {
                        g.why = Why::Written
                    }
                    !held
                });
            }
            // pictures of a sequence come together, when the newest of them are whole and nothing came after them
            let mut runs: HashMap<Key, BTreeMap<i64, PathBuf>> = HashMap::new();
            for (p, ..) in files.iter().filter(|_| !folder.photos) {
                if let Some((k, n)) = key_of(p).filter(|_| pn_media::is_image(p)) {
                    runs.entry(k).or_default().insert(n, p.clone());
                }
            }
            let mut whole = vec![];
            for (k, all) in runs {
                // (what could not be read holds nothing back)
                let growing: Vec<&PathBuf> = all.values().filter(|p| matches!(seen.get(*p), Some(Seen::Grows(g)) if !g.tried)).collect();
                let item = state.items.get(&k).copied();
                if growing.is_empty() || all.len() < 2 {
                    continue;
                }
                if !*state.kinds.entry(k.clone()).or_insert_with(|| all.values().next().is_some_and(|p| frames(p))) {
                    continue;
                }
                let taken = growing.iter().all(|p| ready.iter().any(|r| r.0 == **p));
                let (mine, rest_of): (Vec<(PathBuf, Duration)>, Vec<(PathBuf, Duration)>) = ready.into_iter().partition(|r| all.values().any(|p| *p == r.0));
                ready = rest_of;
                if !taken {
                    for p in &growing {
                        if let Some(Seen::Grows(g)) = seen.get_mut(*p).filter(|_| mine.iter().any(|r| r.0 == **p)) {
                            g.why = Why::Sequence
                        }
                    }
                    continue;
                }
                let mut new = vec![];
                for (p, waited) in mine {
                    if let Some(Seen::Grows(g)) = seen.get_mut(&p) {
                        g.tried = true;
                        g.why = Why::Unreadable;
                        new.push(Ready { path: p, anew: g.anew, more: false, guess: None, waited })
                    }
                }
                whole.push(Run { key: k, all, new, item });
            }
            let mut found = vec![];
            for (p, waited) in ready {
                if let Some(Seen::Grows(g)) = seen.get_mut(&p) {
                    g.tried = true;
                    g.why = Why::Unreadable;
                    let sure = g.whole.is_some_and(|w| w.0 == Why::Rests);
                    found.push(Ready { path: p, anew: g.anew, more: g.more, guess: (!sure).then_some(g.len), waited })
                }
            }
            if !found.is_empty() || !whole.is_empty() {
                out.push((folder.clone(), found, whole))
            }
        }
        out
    }
    fn done(&self, folder: &Path, r: &Ready) {
        let is = same(&r.path);
        if let Some(x) = self.list.lock().iter_mut().find(|x| x.0.path == folder) {
            x.1.seen.insert(r.path.clone(), Seen::Done { is, guess: r.guess });
        }
        self.known.lock().entry(folder.to_path_buf()).or_default().extend(is);
    }
    /// What the pictures of a sequence became (or the first of them, alone).
    fn became(&self, folder: &Path, key: Key, id: Id) {
        if let Some(x) = self.list.lock().iter_mut().find(|x| x.0.path == folder) {
            x.1.items.insert(key, id);
        }
    }
}
/// The pictures of a sequence from `first` on, as long as no more of them are missing than a sequence may miss.
fn stretch(all: &BTreeMap<i64, PathBuf>, first: i64) -> u32 {
    let mut last = first;
    for k in all.keys().filter(|k| **k > first) {
        if *k - last > HOLE + 1 {
            break;
        }
        last = *k
    }
    (last - first + 1).clamp(1, u32::MAX as i64) as u32
}
/// The renders of every shot of the shot folders that a project names (`folders.shots`, comp-io): `<folder>/<shot>/renders` beside `<shot>.json`; and
/// the folders that are not there.
pub fn shot_renders(p: &pn_model::Project) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let (mut out, mut gone) = (vec![], vec![]);
    for root in p.folders.shots.iter().filter_map(|f| pn_model::places::folder(p, f)) {
        let Ok(d) = std::fs::read_dir(&root) else {
            gone.push(root);
            continue;
        };
        let mut shots: Vec<PathBuf> = d.flatten().map(|e| e.path()).filter(|d| d.join("renders").is_dir() && d.join(format!("{}.json", file_name(&d.to_string_lossy()))).is_file()).collect();
        shots.sort();
        out.extend(shots.into_iter().map(|d| d.join("renders")))
    }
    (out, gone)
}
/// Watches the renders of the shot folders that the project names, for as long as it names them: from now on, after every change of it (an export that names
/// one, its undo, another project that is opened), and anew when `again` (the folders were just written). What came into them goes to `Watched::on_came`.
pub fn follow_shots(e: &Arc<Engine>) {
    let w = Arc::downgrade(e);
    e.doc.listen(move |p, _| {
        if let Some(e) = w.upgrade() {
            shots(&e, p, false)
        }
    });
    shots(e, &e.doc.snapshot(), false)
}
pub fn shots(e: &Arc<Engine>, p: &pn_model::Project, again: bool) {
    let opened = e.doc.opened();
    let anew = {
        let mut seen = e.watched.shots.lock();
        if !again && seen.0 == opened && seen.1 == p.folders.shots {
            return;
        }
        let anew = seen.0 != opened;
        *seen = (opened, p.folders.shots.clone());
        anew
    };
    let (want, gone) = shot_renders(p);
    // (a project that is opened names a folder that was moved or taken away: said once; an export names its folder before it is made)
    if anew {
        gone.iter().for_each(|f| logw!("watched", "the shot folder {} is not there: its renders are not watched", f.display()));
    }
    let all: Vec<Folder> = e.watched.folders().into_iter().filter(|f| f.returns).collect();
    // (those of a project that was open before go with it)
    for f in all.iter().filter(|f| f.opened != opened || !want.contains(&f.path)) {
        e.watched.end(Some(&f.path));
    }
    let had: Vec<PathBuf> = all.into_iter().filter(|f| f.opened == opened && want.contains(&f.path)).map(|f| f.path).collect();
    for f in want.iter().filter(|f| !had.contains(f)) {
        e.watched.begin(opened, f, 0);
        e.watched.returns(f, true);
        // (what came while the project was closed is told by the next look)
        if let Some(x) = e.watched.list.lock().iter_mut().find(|x| x.0.path == *f) {
            x.0.fresh = true
        }
    }
    if !want.is_empty() {
        run(e)
    }
}
/// The name of the step that brings what came into a folder.
pub fn label(folder: &Path) -> String {
    format!("Watch folder · {}", file_name(&folder.to_string_lossy()))
}
/// The folders of a project that was closed go with it.
pub fn closed(e: &Engine) {
    let gone: Vec<PathBuf> = e.watched.folders().into_iter().filter(|f| !f.returns && !e.doc.is_open(f.opened)).map(|f| f.path).collect();
    gone.iter().for_each(|f| _ = e.watched.end(Some(f)));
}
/// Whose project a folder is watched for (`Document::opened`).
pub fn of_project(e: &Engine, path: &Path) -> Option<u64> {
    e.watched.list.lock().iter().find(|x| x.0.path == path).map(|x| x.0.opened)
}
/// Imports what is whole now; what cannot be read is tried again when it has changed. What came.
pub fn poll(e: &Engine, now: Instant, rest: Duration) -> Vec<Id> {
    let _taking = e.watched.taking.lock();
    let mut came = vec![];
    // folders of returns that are watched anew: what is in them is told once, whoever takes it sees what it holds already
    let fresh: Vec<PathBuf> = {
        let mut l = e.watched.list.lock();
        l.iter_mut().filter(|x| x.0.returns && x.0.fresh && x.0.opened == e.doc.opened()).map(|x| {
            x.0.fresh = false;
            x.0.path.clone()
        }).collect()
    };
    let hook = e.watched.came.lock().clone();
    if let Some(h) = hook {
        fresh.iter().filter(|f| !there(f).is_empty()).for_each(|f| h(f))
    }
    // (those of a project that lies beside the one that is worked in wait for it)
    closed(e);
    for (folder, files, runs) in e.watched.look_in(now, rest, Some(e.doc.opened())) {
        if e.doc.opened() != folder.opened {
            if folder.returns || !e.doc.is_open(folder.opened) {
                e.watched.end(Some(&folder.path));
            }
            continue;
        }
        if folder.returns {
            // versions of shots: told as a whole folder once something in it is whole, and not imported here
            let news: Vec<&Ready> = files.iter().chain(runs.iter().flat_map(|r| &r.new)).collect();
            let hook = e.watched.came.lock().clone();
            if let Some(h) = hook.filter(|_| !news.is_empty()) {
                h(&folder.path)
            }
            news.into_iter().for_each(|r| e.watched.done(&folder.path, r));
            continue;
        }
        let label = label(&folder.path);
        let mut grown: Vec<Id> = vec![];
        // of what was taken for whole, and goes on, the pool gets the rest
        let (more, files): (Vec<Ready>, Vec<Ready>) = files.into_iter().partition(|r| r.more);
        for r in more {
            let path = r.path.to_string_lossy().into_owned();
            let wait = Time::from_secs(r.waited.as_secs_f64());
            let up = |p: &mut pn_model::Project| -> Result<Vec<Id>> {
                let of: Vec<Id> = p.media.values().filter(|m| m.path == path).map(|m| m.id).collect();
                for id in &of {
                    let m = p.media_mut(*id)?;
                    let was = m.imported().duration;
                    (m.info, m.replaced, m.offline) = (import::facts(m, &r.path)?, None, false);
                    taken_up(m, was, wait);
                }
                Ok(of)
            };
            match e.doc.edit_in(Some(folder.opened), None, &label, "", up) {
                Ok((ids, _)) => {
                    e.watched.done(&folder.path, &r);
                    renewed(e, &[path.as_str()]);
                    grown.extend(ids)
                }
                Err(x) => logw!("watched", "{path}: {x:#}"),
            }
        }
        // the pictures of sequences: what they became grows, else they come as one
        let snap = e.doc.snapshot();
        for run in runs {
            let item = run.item.filter(|id| snap.media.contains_key(id));
            let first = |m: &MediaItem| key_of(Path::new(&m.path)).map(|x| x.1);
            match item.and_then(|id| Some((id, first(snap.media.get(&id)?)?))) {
                Some((id, at)) => {
                    // (what lay there before it came is left)
                    let begins = run.new.iter().filter_map(|r| key_of(&r.path)).map(|x| x.1).fold(at, i64::min);
                    let frames = stretch(&run.all, begins);
                    let wait = run.new.iter().map(|r| r.waited).max().unwrap_or(rest);
                    let wait = Time::from_secs(wait.as_secs_f64());
                    let film = run.all.values().next().is_some_and(|p| pn_media::is_film(p));
                    let rate = snap.active().map_or(snap.default_rate, |s| s.rate);
                    let path = run.all[&begins].clone();
                    let up = |p: &mut pn_model::Project| -> Result<()> {
                        let m = p.media_mut(id)?;
                        // (a picture that came alone was one picture of it)
                        let was = (!m.info.is_still()).then(|| m.imported().duration);
                        let named = m.name == crate::lapse::name(m).unwrap_or_else(|| file_name(&m.path).to_string());
                        let rate = m.decode.rate.or((!film).then_some(rate));
                        (m.path, m.decode.numbered, m.decode.rate) = (path.to_string_lossy().into_owned(), Numbered::Run, rate);
                        m.info = pn_gpu::autorelease(|| import::facts_as(m, &path, Pictures::run(begins, frames)))?;
                        let was = was.unwrap_or_else(|| m.info.video.first().map_or(Time::ZERO, |v| v.rate.frame_dur()));
                        (m.replaced, m.offline) = (None, false);
                        if named {
                            m.name = crate::lapse::name(m).unwrap_or_else(|| file_name(&m.path).to_string())
                        }
                        taken_up(m, was, wait);
                        Ok(())
                    };
                    match e.doc.edit_in(Some(folder.opened), None, &label, "", up) {
                        Ok(_) => {
                            run.new.iter().for_each(|r| e.watched.done(&folder.path, r));
                            renewed(e, &run.all.values().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>().iter().map(String::as_str).collect::<Vec<_>>());
                            grown.push(id)
                        }
                        Err(x) => logw!("watched", "{}: {x:#}", path.display()),
                    }
                }
                None => {
                    let paths: Vec<String> = run.new.iter().map(|r| r.path.to_string_lossy().into_owned()).collect();
                    let anew: Vec<PathBuf> = run.new.iter().filter(|r| r.anew).map(|r| r.path.clone()).collect();
                    // (one alone is a picture; it becomes the sequence when the next one comes)
                    let runs = if paths.len() > 1 { Numbered::Run } else { Numbered::Single };
                    let how = Numbers { runs, rate: None, parts: false };
                    match import::import_numbers(&e.doc, &paths, folder.bin, &[], &label, how, &Watch { opened: Some(folder.opened), anew: &anew, ..Watch::none() }) {
                        Ok(rep) => {
                            run.new.iter().filter(|r| !rep.failed.iter().any(|f| Path::new(&f.0) == r.path)).for_each(|r| e.watched.done(&folder.path, r));
                            if let Some(id) = rep.imported.first().or(rep.existing.first()) {
                                e.watched.became(&folder.path, run.key.clone(), *id)
                            }
                            came.extend(rep.imported.iter().copied());
                            if folder.proxy {
                                proxies(e, &rep.imported)
                            }
                        }
                        Err(x) => logw!("watched", "{}: {x:#}", folder.path.display()),
                    }
                }
            }
        }
        if folder.proxy {
            proxies(e, &grown)
        }
        if files.is_empty() {
            continue;
        }
        // (a photo that its program writes again in its place, with its stars or the rest of it, is the same photo: it is read again)
        let (again, files): (Vec<(Ready, Vec<Id>, pn_model::MediaInfo)>, Vec<Ready>) = files.into_iter().fold((vec![], vec![]), |(mut a, mut b), r| {
            match if folder.photos && r.anew { rewritten(e, &r) } else { None } {
                Some((ids, info)) => a.push((r, ids, info)),
                None => b.push(r),
            }
            (a, b)
        });
        for (r, ids, info) in again {
            let path = r.path.to_string_lossy().into_owned();
            let up = |p: &mut pn_model::Project| -> Result<()> {
                for id in &ids {
                    let m = p.media_mut(*id)?;
                    (m.info, m.replaced, m.offline) = (info.clone(), None, false);
                    m.measured.clear();
                }
                Ok(())
            };
            match e.doc.edit_in(Some(folder.opened), None, &label, "", up) {
                Ok(_) => {
                    e.watched.done(&folder.path, &r);
                    renewed(e, &[path.as_str()])
                }
                Err(x) => logw!("watched", "{path}: {x:#}"),
            }
        }
        if files.is_empty() {
            continue;
        }
        // (a picture with a number that comes alone is a picture: it becomes the sequence when the next one comes)
        let (single, files): (Vec<Ready>, Vec<Ready>) = files.into_iter().partition(|r| folder.photos || key_of(&r.path).is_some() && frames(&r.path));
        let photos = e.watched.photos.lock().clone().filter(|_| folder.photos);
        let place = |p: &mut pn_model::Project, ids: &[Id]| photos.as_ref().map_or(Ok(()), |f| (f.place)(&folder.path, p, ids));
        for (how, files) in [(Numbered::Auto, files), (Numbered::Single, single)] {
            if files.is_empty() {
                continue;
            }
            let paths: Vec<String> = files.iter().map(|r| r.path.to_string_lossy().into_owned()).collect();
            let anew: Vec<PathBuf> = files.iter().filter(|r| r.anew).map(|r| r.path.clone()).collect();
            let rep = match import::import_numbers(&e.doc, &paths, folder.bin, &[], &label, Numbers { runs: how, rate: None, parts: false }, &Watch { opened: Some(folder.opened), anew: &anew, then: photos.is_some().then_some(&place), ..Watch::none() }) {
                Ok(r) => r,
                Err(x) => {
                    logw!("watched", "{}: {x:#}", folder.path.display());
                    continue;
                }
            };
            let failed = |p: &str| rep.failed.iter().any(|f| f.0 == p);
            files.iter().zip(&paths).filter(|(_, s)| !failed(s)).for_each(|(r, _)| e.watched.done(&folder.path, r));
            if how == Numbered::Single && !folder.photos {
                let p = e.doc.snapshot();
                for m in rep.imported.iter().filter_map(|i| p.media.get(i)) {
                    if let Some((k, _)) = key_of(Path::new(&m.path)) {
                        e.watched.became(&folder.path, k, m.id)
                    }
                }
            }
            if folder.proxy {
                proxies(e, &rep.imported)
            }
            if let Some(f) = photos.as_ref().filter(|_| !rep.imported.is_empty()) {
                (f.then)(&folder.path, &rep.imported)
            }
            came.extend(rep.imported);
        }
    }
    came
}
/// The photos of the project that a file that came again under their name was before: it says that it was taken when they were, by the same camera.
fn rewritten(e: &Engine, r: &Ready) -> Option<(Vec<Id>, pn_model::MediaInfo)> {
    let snap = e.doc.snapshot();
    let path = r.path.to_string_lossy();
    let of: Vec<&MediaItem> = snap.media.values().filter(|m| m.path == path && m.info.is_still()).map(|m| &**m).collect();
    let info = import::facts(of.first()?, &r.path).ok()?;
    let said = |i: &pn_model::MediaInfo| ["date", "camera.model"].map(|k| i.meta.get(k).cloned());
    (said(&info)[0].is_some() && said(&info) == said(&of[0].info)).then(|| (of.iter().map(|m| m.id).collect(), info))
}
/// Everything that was read of files that grew is of the whole from now on: readers and their indexes of damage, what pictures are named by (and so
/// the pictures that are kept of them, and thumbnails), sound.
fn renewed(e: &Engine, paths: &[&str]) {
    pn_render::identity::look_again(paths.iter().map(Path::new));
    e.frames.look_again(&paths.iter().copied().collect());
    paths.iter().for_each(|p| e.sound.assets.renewed(p));
}
/// It was taken up again whole: what was measured of the part goes, and that it grew is said (the first time: how long it was when it came).
fn taken_up(m: &mut MediaItem, was: Time, wait: Time) {
    m.measured.clear();
    if m.grew.is_none() {
        m.grew = Some(Grew { was, wait })
    }
}
/// Proxies of films that came, or were taken up again (the whole has other ends than its part: its proxy is another file).
fn proxies(e: &Engine, ids: &[Id]) {
    let p = e.doc.snapshot();
    for m in ids.iter().filter_map(|i| p.media.get(i)).filter(|m| m.info.has_video() && !m.info.is_still()) {
        match crate::proxies::generate(&e.exporter, &p, m, pn_media::VideoCodec::Prores422Proxy, 720, false) {
            Ok((job, f)) => crate::proxies::attach_when_made(&e.exporter, job, m.id, f),
            Err(x) => logw!("watched", "{}: {x:#}", m.path),
        }
    }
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
