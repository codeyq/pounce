//! What goes along with a project, under which name, and the project as it is written beside it: independent of where it lies, without names
//! of people and folders of this Mac. And the single file (a zip that holds all of it) with the way back.
use super::zip::{Reader, Writer};
use super::looked::{self, Is};
use super::{Names, clean, fresh_folder, inside, needs};
use crate::hash::{Sum, Verify};
use pn_base::*;
use pn_model::places::{Place, is_file_name, rename, visit};
use pn_model::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

pub const EXTENSION: &str = "pouncepkg";
pub const MANIFEST: &str = "manifest.json";
/// Why the media of a package that was asked for without them are not in it.
pub const NO_MEDIA: &str = "media were not taken along";
/// Larger ones are damage.
const MAX_TEXT: u64 = 1 << 30;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum With {
    /// Project, LUTs and pictures only; media are found again by what they contain.
    #[default]
    None,
    Originals,
    /// The proxies in place of the originals, which stay away.
    Proxies,
    Both,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    pub media: With,
    /// Only these timelines (and what is nested in them); empty = all.
    pub timelines: Vec<Id>,
    /// Media that no timeline uses stay away.
    pub used_only: bool,
    /// Media are cut to what is used, with this much on both sides, where that is possible without changing a picture.
    pub handles: Option<Time>,
    /// Files that cameras write beside their clips.
    pub sidecars: bool,
    /// LUTs, pictures of stills.
    pub luts: bool,
    pub stills: bool,
    /// Analyses of the media that go along whole (masks, stabilization): they are found by the content of the file.
    pub caches: bool,
    /// Paths of this Mac, places, serial numbers and owners stay in the project.
    pub keep_private: bool,
    /// Read back and compare after writing.
    pub verify: bool,
    /// The package may take the place of a file that is there (a folder never does).
    pub replace: bool,
}
impl Options {
    pub fn new(media: With) -> Options {
        Options { media, sidecars: true, luts: true, stills: true, verify: true, ..Default::default() }
    }
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Project,
    Media,
    Proxy,
    Sidecar,
    Lut,
    Picture,
    Cache,
    Response,
    Model,
}
/// Folders of the cache that hold analyses, and the endings of their files.
const CACHES: [(&str, &str); 2] = [("masks", "pnmask"), ("stabilize", "pnstab")];
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    /// Name below the package.
    pub path: String,
    pub kind: Kind,
    pub size: u64,
    pub xxh64: String,
    /// Media items that use it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub media: Vec<Id>,
    /// The part of the original that it is, seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<[f64; 2]>,
    /// Of the project: what Pounce notes beside a film that it wrote (`pn_model::older::WRITTEN`), which a package cannot hold beside it. The film that
    /// is restored carries it again.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub written: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Manifest {
    pub format: String,
    pub version: u32,
    pub name: String,
    /// The project file among the items.
    pub project: String,
    pub files: Vec<Item>,
    /// Media that did not come along, with the reason.
    pub left_out: Vec<LeftOut>,
    pub fonts: Vec<FontNeed>,
    /// Of an archive: xxHash64 of this list as it is written, with zeros in the place of the sum. Empty in lists from before they had one.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub sum: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LeftOut {
    pub what: String,
    pub why: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FontNeed {
    pub name: String,
    pub weights: Vec<u16>,
    pub clips: usize,
}
pub(super) const FORMAT: &str = "pounce-package";
pub(super) const NOT_OURS: &str = "it holds no Pounce project";
pub(super) const VERSION: u32 = 1;
impl Manifest {
    pub(super) fn read(b: &[u8]) -> Result<Manifest> {
        let m: Manifest = serde_json::from_slice(b).context("its list of contents cannot be read")?;
        ensure!(m.format == FORMAT, "{NOT_OURS}");
        ensure!(m.version <= VERSION, "it was made by a newer Pounce (package format {}, this one reads {VERSION})", m.version);
        for f in &m.files {
            inside(Path::new("/"), &f.path)?;
        }
        ensure!(m.files.iter().any(|f| f.path == m.project && f.kind == Kind::Project), "its list of contents names no project");
        Ok(m)
    }
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}
/// A file that goes along.
pub struct Copy {
    pub from: PathBuf,
    pub item: Item,
    pub modified: SystemTime,
    /// The file that was looked at.
    pub stamp: Option<pn_media::Stamp>,
    /// Cut to this part of it.
    pub cut: Option<Cut>,
}
impl Copy {
    /// What was copied is what was looked at, and lies there.
    pub fn same(&self) -> bool {
        pn_media::stamp(&self.from).ok() == self.stamp
    }
}
/// A part of a movie that can be taken out without changing a picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    pub from: Time,
    pub to: Time,
}
pub struct Prepared {
    pub manifest: Manifest,
    /// With names below the package. Without its named states: `film`.
    pub project: Project,
    pub copies: Vec<Copy>,
    /// The named states that go along, and those that cannot be read.
    pub states: Vec<State>,
    rest: Vec<Snapshot>,
    /// The film and its states as they are here.
    pub here: Vec<Project>,
}
impl Prepared {
    /// The film as it is written.
    pub fn film(&self) -> Result<Project> {
        let one = |s: &State| -> Result<(Snapshot, Value)> {
            let v = s.film.as_ref().map_or_else(|| Ok(s.value.clone()), pn_model::named::content)?;
            Ok((Snapshot { hash: pn_model::named::hash(&v).into(), ..s.kept.clone() }, v))
        };
        let mut snapshots = pn_model::named::chain(self.states.iter().map(one).collect::<Result<_>>()?);
        snapshots.extend(self.rest.iter().cloned());
        Ok(Project { snapshots, ..self.project.clone() })
    }
    /// The film and its states.
    pub fn films_mut(&mut self) -> impl Iterator<Item = &mut Project> {
        std::iter::once(&mut self.project).chain(self.states.iter_mut().filter_map(|s| s.film.as_mut()))
    }
}
/// Metadata that says where somebody was, or whose camera it is.
pub fn private_key(k: &str) -> bool {
    let k = k.to_lowercase();
    ["gps", "location", "latitude", "longitude", "altitude", "serial", "owner", "artist", "author", "copyright", "email", "user", "host", "city", "country"].iter().any(|w| k.contains(w))
}
/// Takes out what belongs to this Mac and to people: the state of the interface, where renders go, folders, places and serial numbers of recordings.
pub fn strip_private(p: &mut Project) {
    p.ui = Value::Null;
    p.lut_dirs.clear();
    p.folders = Folders::default();
    for j in p.queue.iter_mut().chain([&mut p.draft]) {
        j.params.reset("location");
    }
    for m in p.media.values_mut() {
        if m.info.meta.keys().any(|k| private_key(k)) {
            Arc::make_mut(m).info.meta.retain(|k, _| !private_key(k));
        }
    }
}
/// The project as it is for others: what is left of absolute paths becomes the name of the file.
fn name_only(p: &mut Project) {
    visit(p, &mut |k, s| {
        if !s.starts_with('/') {
            return None;
        }
        Some(match k {
            Place::Media | Place::Proxy => format!("Media/{}", file_name(s)),
            Place::Lut => format!("LUTs/{}", file_name(s)),
            Place::Picture => format!("Stills/{}", file_name(s)),
            Place::Response => format!("Rooms/{}", file_name(s)),
            Place::Model => format!("Models/{}", file_name(s)),
            Place::Config => format!("OCIO/{}", file_name(s)),
            Place::Deep => format!("Deep/{}", file_name(s)),
            Place::Data => format!("Data/{}", file_name(s)),
            Place::Written | Place::Package => file_name(s).to_string(),
            Place::LutFolder | Place::Render => String::new(),
        })
    });
}
/// Timelines that stay, what they need, and nothing else. The named states are of the whole project: they go when timelines are chosen.
pub fn only(p: &Project, timelines: &[Id], used_only: bool) -> Project {
    let mut q = p.clone();
    if !timelines.is_empty() {
        let keep = needs::reached(p, timelines);
        // (those that go are not read for it)
        q.sequences.retain_ids(|id| keep.contains(id));
        if !q.sequences.contains_key(&q.active_sequence) {
            q.active_sequence = timelines.iter().copied().find(|t| q.sequences.contains_key(t)).unwrap_or(0);
        }
        q.queue.retain(|j| j.sequence == 0 || q.sequences.contains_key(&j.sequence));
        if q.draft.sequence != 0 && !q.sequences.contains_key(&q.draft.sequence) {
            q.draft.sequence = 0;
        }
        q.snapshots.clear();
        // a variant whose master stays behind is a timeline like any other
        if q.story.variants.iter().any(|(k, v)| !(keep.contains(k) && keep.contains(&v.master))) {
            Arc::make_mut(&mut q.story).variants.retain(|k, v| keep.contains(k) && keep.contains(&v.master));
        }
    }
    // compositions nothing shows stay behind with the rest
    if !timelines.is_empty() || used_only {
        let shown = needs::comps(&q, &q.sequences.keys().copied().collect::<Vec<_>>());
        q.comps.retain(|id, _| shown.contains(id));
    }
    if used_only {
        let (used, named) = (needs::uses(&q, &[]), pn_model::merge::named_media(&q));
        // (those that stay are put together: of a film of 5,000 a timeline needs some ten, and taking the others out took seven tenths of this)
        q.media = used.into_keys().chain(named).filter_map(|id| Some((id, q.media.get(&id)?.clone()))).collect::<BTreeMap<_, _>>().into();
    }
    q
}
/// Files that are read together, in a folder of their own.
struct Folder {
    /// The one that they lie in here, or below.
    root: PathBuf,
    /// And there.
    dir: String,
    files: HashSet<PathBuf>,
}
/// Where a copy goes.
enum To<'a> {
    /// Into this folder, under its name or the next one that is free: once, whoever names it.
    In(&'a str),
    /// The same, under this name.
    As(String),
    /// There, wherever else it is as well: what is read together lies together.
    Here(String),
}
/// What goes along, as it is found.
#[derive(Default)]
struct Gather {
    names: Names,
    copies: Vec<Copy>,
    /// Copies by their names there, and the first copy of each file.
    at: HashMap<String, usize>,
    of: HashMap<PathBuf, usize>,
    folders: Vec<Folder>,
}
impl Gather {
    /// `is`: what the film calls it.
    fn add(&mut self, from: &Path, to: To, (kind, is): (Kind, Is), media: Option<Id>, cut: Option<Cut>) -> Result<String> {
        let have = match &to {
            To::Here(rel) => self.at.get(rel).filter(|i| self.copies[**i].from == from),
            _ => self.of.get(from),
        };
        if let Some(i) = have {
            let it = &mut self.copies[*i].item;
            it.media.extend(media.filter(|x| !it.media.contains(x)));
            return Ok(it.path.clone());
        }
        // (what is copied is what was looked at: `Copy::same`)
        let ((size, modified), stamp) = (stat(from)?, pn_media::stamp(from).ok());
        looked::at(is, from)?;
        let rel = match to {
            To::In(dir) => self.names.give(dir, &name_of(from)),
            To::As(rel) => rel,
            To::Here(rel) => {
                inside(Path::new("/"), &rel)?;
                ensure!(!self.at.contains_key(&rel), "something else is called '{rel}' there");
                self.names.keep(&rel);
                rel
            }
        };
        let part = cut.as_ref().map(|c| [c.from.secs(), c.to.secs()]);
        self.copies.push(Copy { from: from.into(), modified, stamp, cut, item: Item { path: rel.clone(), kind, size, media: media.into_iter().collect(), part, ..Default::default() } });
        self.at.insert(rel.clone(), self.copies.len() - 1);
        self.of.entry(from.into()).or_insert(self.copies.len() - 1);
        Ok(rel)
    }
    /// The folder of files that are read together: one of its own in `dir`, which is called `name`; or that of others from the same folder that have some of them too, where they lie then as they do here.
    fn folder(&mut self, root: &Path, files: &[PathBuf], dir: &str, name: &str) -> String {
        let i = match self.folders.iter().position(|f| f.root == root && files.iter().any(|x| f.files.contains(x))) {
            Some(i) => i,
            None => {
                let dir = self.names.give(dir, name);
                self.folders.push(Folder { root: root.into(), dir, files: HashSet::new() });
                self.folders.len() - 1
            }
        };
        let f = &mut self.folders[i];
        f.files.extend(files.iter().cloned());
        f.dir.clone()
    }
    /// What the copy of a file is called.
    fn called(&self, f: &Path) -> Option<&str> {
        self.of.get(f).map(|i| self.copies[*i].item.path.as_str())
    }
}
fn name_of(f: &Path) -> String {
    f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}
/// Below a folder of a package, called as it is called here. (`by_name`: something else names it so; else without signs that some file systems do not take.)
fn below(dir: &str, rel: &Path, by_name: bool) -> String {
    let parts = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).map(|s| if by_name { s } else { super::plain(&s) });
    std::iter::once(dir.to_string()).chain(parts).collect::<Vec<_>>().join("/")
}
fn stat(p: &Path) -> Result<(u64, SystemTime)> {
    let m = std::fs::metadata(p).map_err(|e| anyhow!("{}", crate::walk::why(&e)))?;
    ensure!(m.is_file(), "it is not a file");
    Ok((m.len(), m.modified().unwrap_or(SystemTime::UNIX_EPOCH)))
}
/// Why what was measured is not there, in the order of `CACHES`.
const MEASURED_ANEW: [&str; 2] = ["what its masks follow was measured here and does not go along: it is measured anew there", "how to make it steady was measured here and does not go along: it is measured anew there"];
pub(super) fn measured_anew(name: &str) -> &'static str {
    MEASURED_ANEW[CACHES.iter().position(|c| name.ends_with(c.1)).unwrap_or(0)]
}
/// How the names of files begin that hold what was measured in the pictures of a recording.
fn measured_of(x: &MediaItem) -> String {
    format!("{:016x}-", x.pictured())
}
/// What an item of a pool is read of.
pub(super) type Read = (String, String);
pub(super) fn read_of(x: &MediaItem) -> Read {
    (x.path.clone(), format!("{:?}", x.pictures()))
}
/// A recording that is wanted: of which film, and all that it is made of (None: it stays here, or is there for another film already).
struct Wanted {
    film: usize,
    x: Arc<MediaItem>,
    of: Option<needs::Recording>,
}
/// Decides about every file. Nothing is written yet; what cannot be taken along is in the list of the manifest. **A named state is a film too** (`named`): whatever is found for the film is found for each
/// of its states, in the same way, and called there as it is called in the film.
pub fn prepare(p: &Project, o: &Options, cut: &dyn Fn(&MediaItem, &[(Time, Time)]) -> Option<Cut>) -> Result<Prepared> {
    let mut q = only(p, &o.timelines, o.used_only);
    ensure!(!o.timelines.iter().any(|t| p.seq(*t).is_none()), "there is no such timeline");
    let mut g = Gather::default();
    let file = g.names.give("", &format!("{}.pounce", clean(&p.name)));
    g.names.give("", MANIFEST);
    let mut m = Manifest { format: FORMAT.into(), version: VERSION, name: p.name.clone(), project: file, ..Default::default() };
    // (kind of place, where it is) → name in the package; and what items of a pool are called there
    let mut given: BTreeMap<(Place, String), String> = BTreeMap::new();
    let mut linked: HashMap<Read, String> = HashMap::new();
    let mut left: Vec<LeftOut> = vec![];
    // a state is the whole project as it was, with everything that is taken out of the project itself
    if !o.keep_private {
        q.snapshots.clear();
    }
    for s in p.snapshots.iter().filter(|s| !q.snapshots.iter().any(|x| x.uid == s.uid)) {
        let why = if o.keep_private { "a state is of the whole project, only some timelines were asked for" } else { "a state holds paths, places and serial numbers of this Mac: keep_private takes it along" };
        left.push(LeftOut { what: s.name.clone(), why: why.into() });
    }
    let graphics = super::along::of(&q);
    let (mut states, rest) = states(p, &mut q, o);
    left.extend(rest.iter().map(|s| LeftOut { what: s.name.clone(), why: "this snapshot is damaged: it goes along as it is, and what it names does not".into() }));
    // the film, and what each of its states was
    let mut films: Vec<Project> = std::iter::once(q).chain(states.iter_mut().filter_map(|s| s.film.take())).collect();
    // (what only a state has is said with the name of the state)
    let of_state: Vec<String> = std::iter::once(String::new()).chain(states.iter().filter(|s| s.whole).map(|s| format!(" ({})", s.kept.name))).collect();
    let here = films.clone();
    let fresh: Vec<Vec<Id>> = films.iter().map(|f| f.up_to_date()).collect();
    let uses: Vec<BTreeMap<Id, needs::MediaUse>> = if o.handles.is_some() { films.iter().map(|f| needs::uses(f, &[])).collect() } else { vec![] };

    // ---------------------------------------------------------------- recordings
    let mut media: Vec<LeftOut> = vec![];
    let mut wanted: Vec<Wanted> = vec![];
    let (mut beside, mut seen, mut small) = (crate::files::Beside::default(), HashSet::new(), HashSet::new());
    for (film, f) in here.iter().enumerate() {
        for x in f.media.values() {
            // (what the film has is there for its states, and is said once)
            let (new, proxy) = (seen.insert(read_of(x)) || film == 0, small.insert(x.proxy_path.clone()));
            if !new {
                if proxy {
                    wanted.push(Wanted { film, x: x.clone(), of: None })
                }
                continue;
            }
            // sound and stills have no proxies: they come along themselves
            let light = o.media == With::Proxies && x.proxy_path.is_empty() && (!x.info.has_video() || x.info.is_still());
            let of = (light || matches!(o.media, With::Originals | With::Both)).then(|| needs::recording_in(&mut beside, x, o.sidecars));
            let mut say = |why: &str| media.push(LeftOut { what: format!("{}{}", x.name, of_state[film]), why: why.into() });
            match &of {
                Some(of) => of.missed.iter().for_each(|w| say(w)),
                None => say(if o.media == With::Proxies { "only proxies were taken along" } else { NO_MEDIA }),
            }
            wanted.push(Wanted { film, x: x.clone(), of })
        }
    }
    // what is read together, first: a file that is an item by itself as well lies there
    let mut several: Vec<&Wanted> = wanted.iter().filter(|w| w.of.as_ref().is_some_and(|of| of.together)).collect();
    several.sort_by_key(|w| std::cmp::Reverse(w.of.as_ref().map_or(0, |of| of.files.len())));
    for Wanted { film, x, of } in several {
        let Some(of) = of else { continue };
        let mut say = |why: String| media.push(LeftOut { what: format!("{}{}", x.name, of_state[*film]), why });
        let sequence = x.info.container == "image_sequence";
        let path = Path::new(&x.path);
        let files: Vec<PathBuf> = of.files.iter().map(|f| f.0.clone()).collect();
        // a sequence keeps its numbers, pieces of a recording their names
        let dir = g.folder(&of.root, &files, "Media", file_stem(&x.path));
        let by_name = !pn_media::pictures_beside(path).0.is_empty();
        let (mut whole, mut some, mut strange, mut named) = (true, false, vec![], None);
        for (f, rel) in &of.files {
            match g.add(f, To::Here(below(&dir, rel, by_name)), (Kind::Media, Is::Recording(x)), Some(x.id), None) {
                Ok(r) => {
                    some = true;
                    if f == path {
                        named = Some(r)
                    }
                }
                Err(e) => {
                    whole = false;
                    // (a sequence has thousands of pictures)
                    if looked::stays(&e) { strange.push(f) } else { say(format!("{}: {e:#}", name_of(f))) }
                }
            }
        }
        if let Some(f) = strange.first() {
            let more = if strange.len() > 1 { format!(" and {} more of its {} files", strange.len() - 1, files.len()) } else { String::new() };
            say(format!("{}{more}: {}", name_of(f), looked::Stays::Other));
        }
        // (said of what goes along all the same)
        another(x).filter(|_| some).into_iter().for_each(&mut say);
        let first = named.is_some();
        // a sequence may be named by a picture that is not there
        if sequence && some {
            named = named.or_else(|| Some(below(&dir, Path::new(file_name(&x.path)), by_name)));
        }
        if let Some(n) = named.filter(|_| whole || sequence) {
            given.insert((Place::Media, x.path.clone()), n.clone());
            linked.insert(read_of(x), n);
        }
        if !sequence && first {
            for (s, rel) in &of.beside {
                if let Err(e) = g.add(s, To::Here(below(&dir, rel, by_name)), (Kind::Sidecar, Is::Beside), Some(x.id), None) {
                    say(format!("{}: {e:#}", name_of(s)));
                }
            }
        }
    }
    // the others, by their names: camera RAW and the picture beside it, and what cameras wrote beside them, go under one, also when that is another one there
    let mut groups: Vec<Vec<&Wanted>> = vec![];
    let mut by_name: HashMap<(PathBuf, String), usize> = HashMap::new();
    for w in wanted.iter().filter(|w| w.of.as_ref().is_some_and(|of| !of.together)) {
        let key = (Path::new(&w.x.path).parent().map(PathBuf::from).unwrap_or_default(), crate::recording::alike(file_stem(&w.x.path)));
        let i = *by_name.entry(key).or_insert_with(|| {
            groups.push(vec![]);
            groups.len() - 1
        });
        groups[i].push(w)
    }
    for group in groups {
        let mut all: Vec<&Path> = vec![];
        let own = group.iter().map(|w| Path::new(w.x.path.as_str()));
        let sides = group.iter().filter_map(|w| w.of.as_ref()).flat_map(|of| of.beside.iter().map(|s| s.0.as_path()));
        // (one of them lies with files that it is read together with: so do the others)
        let with = own.clone().find_map(|f| g.called(f)).and_then(|n| n.rsplit_once('/')).map(|x| x.0.to_string());
        for f in own.chain(sides) {
            if !all.contains(&f) && g.called(f).is_none() && f.is_file() {
                all.push(f)
            }
        }
        let names: Vec<String> = match &with {
            Some(dir) => all.iter().map(|f| below(dir, Path::new(&name_of(f)), false)).collect(),
            None => g.names.give_together("Media", &all.iter().map(|f| name_of(f)).collect::<Vec<_>>()),
        };
        let names: HashMap<&Path, String> = all.into_iter().zip(names).collect();
        let to = |f: &Path| match names.get(f).cloned() {
            Some(n) if with.is_some() => To::Here(n),
            Some(n) => To::As(n),
            None => To::In("Media"),
        };
        for Wanted { film, x, of } in group {
            let Some(of) = of else { continue };
            let mut say = |why: String| media.push(LeftOut { what: format!("{}{}", x.name, of_state[*film]), why });
            let path = Path::new(&x.path);
            // (whatever film has it: what it shows of it is in the part)
            let items = || here.iter().enumerate().flat_map(|(i, f)| f.media.values().filter(|y| y.path == x.path).map(move |y| (i, y)));
            let alone = || items().all(|(_, y)| y.id == x.id && y.limit.is_none()) && g.called(path).is_none() && !x.info.is_still();
            let part = match o.handles.filter(|_| alone()) {
                Some(h) => {
                    let mut u = needs::MediaUse::default();
                    items().filter_map(|(i, y)| uses[i].get(&y.id)).for_each(|w| u.also(w));
                    let from = |t: Time| items().map(|(i, _)| super::tied::from(&here[i], x.id, t)).min().unwrap_or(t);
                    let mut r = u.with_handles(x, h);
                    if let Some(f) = r.first_mut() {
                        f.0 = from(f.0)
                    }
                    if r.is_empty() { None } else { cut(x, &r).filter(|c| from(c.from) == c.from) }
                }
                None => None,
            };
            match g.add(path, to(path), (Kind::Media, Is::Recording(x)), Some(x.id), part) {
                Ok(r) => {
                    given.insert((Place::Media, x.path.clone()), r.clone());
                    linked.insert(read_of(x), r);
                    for (s, _) in &of.beside {
                        if let Err(e) = g.add(s, to(s), (Kind::Sidecar, Is::Beside), Some(x.id), None) {
                            say(format!("{}: {e:#}", name_of(s)));
                        }
                    }
                    another(x).into_iter().for_each(&mut say);
                }
                Err(e) => say(format!("{e:#}")),
            }
        }
    }
    for Wanted { film, x, .. } in &wanted {
        let mut say = |why: String| media.push(LeftOut { what: format!("{}{}", x.name, of_state[*film]), why });
        if matches!(o.media, With::Proxies | With::Both) && is_file_name(&x.proxy_path) {
            let of = if *film == 0 { p } else { &here[*film] };
            match g.add(Path::new(&x.proxy_path), To::In("Proxies"), (Kind::Proxy, Is::ProxyOf(of, x)), Some(x.id), None) {
                Ok(r) => drop(given.insert((Place::Proxy, x.proxy_path.clone()), r)),
                Err(e) => say(format!("proxy: {e:#}")),
            }
        } else if o.media == With::Proxies && x.info.has_video() && !x.info.is_still() {
            say("it has no proxy".into());
        }
    }
    // what was measured in their pictures, in the order of `CACHES`; what is not taken along is measured anew there
    let shown: Vec<[BTreeSet<Id>; 2]> = here.iter().map(needs::measured).collect();
    for (i, (dir, ext)) in CACHES.iter().enumerate().filter(|_| !wanted.is_empty()) {
        let mut known: HashMap<String, Vec<PathBuf>> = HashMap::new();
        for f in std::fs::read_dir(cache_dir().join(dir)).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| f.extension().is_some_and(|e| e == *ext)) {
            known.entry(name_of(&f).chars().take(17).collect()).or_default().push(f)
        }
        for Wanted { film, x, .. } in wanted.iter().filter(|w| w.x.info.fingerprint != 0) {
            let Some(v) = known.get_mut(&measured_of(x)) else { continue };
            let Some(c) = g.copies.iter().find(|c| c.item.kind == Kind::Media && c.item.media.contains(&x.id)) else { continue };
            if o.caches && c.cut.is_none() {
                v.sort();
                for f in v.iter() {
                    if let Err(e) = g.add(f, To::In(&format!("Caches/{dir}")), (Kind::Cache, Is::Own), Some(x.id), None) {
                        media.push(LeftOut { what: x.name.clone(), why: format!("analysis: {e:#}") });
                    }
                }
            } else if shown[*film][i].contains(&x.id) {
                media.push(LeftOut { what: format!("{}{}", x.name, of_state[*film]), why: MEASURED_ANEW[i].into() });
            }
        }
    }

    // ---------------------------------------------------------------- whatever else they name
    let mut places: BTreeMap<(Place, String), usize> = BTreeMap::new();
    for (film, f) in here.iter().enumerate() {
        pn_model::places::list(f).into_keys().for_each(|k| _ = places.entry(k).or_insert(film))
    }
    // (what is read together first, as of recordings)
    let together = |k: Place| matches!(k, Place::Model | Place::Config | Place::Deep);
    let (first, then): (Vec<_>, Vec<_>) = places.iter().partition(|x| together(x.0.0));
    for (&(k, ref s), &film) in first.into_iter().chain(then) {
        let mut say = |what: &str, why: String| left.push(LeftOut { what: format!("{what}{}", of_state[film]), why });
        // (whoever wrote the film: a picture or a sound that only it names may be any of this Mac)
        let (f, is) = (super::here::stands_for(s), match k {
            Place::Picture => Some(Is::Picture),
            Place::Response => Some(Is::Sound),
            Place::Model => Some(Is::Model),
            Place::Deep => Some(Is::Deep),
            Place::Data => Some(Is::Data),
            _ => None,
        });
        if let Some(is) = is.filter(|_| !looked::own(p, &f) && !(film > 0 && looked::own(&here[film], &f))) {
            // (what is none of them says that)
            let why = looked::at(is, &f).map_or_else(|e| format!("{e:#}"), |_| looked::Stays::Named.to_string());
            say(file_name(s), why);
            continue;
        }
        let (dir, kind, on) = match k {
            Place::Lut => ("LUTs", (Kind::Lut, Is::Lut), o.luts),
            Place::Picture => ("Stills", (Kind::Picture, Is::Picture), o.stills),
            Place::Response => ("Rooms", (Kind::Response, Is::Sound), true),
            // (a sidecar of no media, as the templates below)
            Place::Data => ("Data", (Kind::Sidecar, Is::Data), true),
            // with what lies beside it, as it lies there: a folder of its own
            Place::Model | Place::Config | Place::Deep => {
                let (dir, kind, is, wanted) = match k {
                    Place::Model => ("Models", Kind::Model, (Is::Model, Is::OfModel), true),
                    Place::Config => ("OCIO", Kind::Lut, (Is::Config, Is::Lut), o.luts),
                    _ => ("Deep", Kind::Picture, (Is::Deep, Is::Deep), matches!(o.media, With::Originals | With::Both)),
                };
                if !wanted {
                    say(file_name(s), "it was not asked for".into());
                    continue;
                }
                let of = needs::behind(k, s);
                let files: Vec<PathBuf> = of.files.iter().map(|f| f.0.clone()).collect();
                let dir = g.folder(&of.root, &files, dir, &clean(file_stem(s).trim_end_matches(['#', '.', '_', '-'])));
                // (a run of pictures is called by its pattern)
                let mut named = Some(format!("{dir}/{}", file_name(s)));
                for (f, rel) in of.files {
                    let main = f == Path::new(s);
                    // (what a model names lies in its folder: a link there leads elsewhere)
                    if k == Place::Model && !main && !f.canonicalize().is_ok_and(|r| r.starts_with(&of.root)) {
                        say(&f.to_string_lossy(), looked::Stays::Named.to_string());
                        continue;
                    }
                    if let Err(e) = g.add(&f, To::Here(below(&dir, &rel, true)), (kind, if main { is.0 } else { is.1 }), None, None) {
                        if main {
                            say(file_name(s), format!("{e:#}"));
                            named = None;
                            break;
                        }
                        say(&f.to_string_lossy(), format!("{e:#}"))
                    }
                }
                named.into_iter().for_each(|n| _ = given.insert((k, s.clone()), n));
                continue;
            }
            Place::Package => {
                say(file_name(s), "it is a folder that is read where it lies: it does not go along".into());
                continue;
            }
            // what the pool has is done; the rest is where something is written, or looked for
            Place::Media | Place::Proxy | Place::LutFolder | Place::Render | Place::Written => continue,
        };
        if !on {
            say(file_name(s), "it was not asked for".into());
            continue;
        }
        match g.add(Path::new(s), To::In(dir), kind, None, None) {
            Ok(r) => drop(given.insert((k, s.clone()), r)),
            Err(e) => say(file_name(s), format!("{e:#}")),
        }
    }
    // the templates of graphics, each in a folder of its own by its key, as the library keeps it: a graphic draws on another Mac (title-html)
    left.extend(graphics.missing.into_iter().map(|(what, why)| LeftOut { what, why }));
    for (to, from) in graphics.files {
        // (a sidecar of no media: 0.4.x and 0.5.0 read the kinds strictly and would refuse the whole package for one that they do not know)
        if let Err(e) = g.add(&from, To::As(to.clone()), (Kind::Sidecar, Is::Own), None, None) {
            left.push(LeftOut { what: to, why: format!("{e:#}") })
        }
    }
    for (film, f) in here.iter().enumerate() {
        let one = |what: String, why: String| LeftOut { what: format!("{what}{}", of_state[film]), why };
        let known = |l: &[LeftOut], what: &str| l.iter().any(|l| l.what == what);
        for (what, kind) in needs::installed(f) {
            if !known(&left, &what) {
                left.push(one(what, format!("it is {kind}, which is installed on each Mac: it does not go along")))
            }
        }
        // a file of this Mac that stands where none of the places is that are known (`places`): nobody has thought of it
        for s in pn_model::fence::besides(f) {
            let at = pn_model::fence::leads(&s);
            if at.is_file() && g.called(&at).is_none() && !known(&left, &s) {
                left.push(one(s, "the project names this file, and it is not known what for: it does not go along".into()))
            }
        }
    }
    for (film, f) in films.iter_mut().enumerate() {
        // what was cut begins later
        for (c, k) in g.copies.iter().filter_map(|c| Some((c, c.cut.as_ref()?))) {
            for id in &c.item.media {
                if f.media.get(id).is_some_and(|x| Path::new(&x.path) == c.from) {
                    shift(f, *id, k)
                }
            }
        }
        let own: Vec<(Id, String)> = here[film].media.values().filter_map(|x| Some((x.id, linked.get(&read_of(x))?.clone()))).collect();
        rename(f, |k, s| given.get(&(k, s.to_string())).cloned());
        for (id, at) in own {
            if f.media.get(&id).is_some_and(|x| x.path != at) {
                f.media_mut(id)?.path = at
            }
        }
        f.renew(&fresh[film])
    }
    let mut q = films.remove(0);
    if !o.keep_private {
        strip_private(&mut q);
        // what is read in pictures goes where they go
        let along: HashSet<Id> = g.copies.iter().filter(|c| matches!(c.item.kind, Kind::Media | Kind::Proxy)).flat_map(|c| c.item.media.iter().copied()).collect();
        for m in q.media.values_mut().filter(|m| !m.seen.is_empty() && !along.contains(&m.id)) {
            Arc::make_mut(m).seen.clear()
        }
        name_only(&mut q);
    }
    q.renew(&fresh[0]);
    q.path = String::new();
    for f in std::iter::once(&q).chain(&films).flat_map(super::fonts::named) {
        if !m.fonts.iter().any(|x| x.name == f.name) {
            m.fonts.push(FontNeed { name: f.name, weights: f.weights, clips: f.clips })
        }
    }
    let mut films = films.into_iter();
    for s in states.iter_mut().filter(|s| s.whole) {
        s.film = films.next()
    }
    left.sort_by(|a, b| (&a.what, &a.why).cmp(&(&b.what, &b.why)));
    left.dedup();
    // two recordings of one name are two
    left.extend(media);
    left.sort_by(|a, b| (&a.what, &a.why).cmp(&(&b.what, &b.why)));
    m.left_out = left;
    Ok(Prepared { manifest: m, project: q, copies: g.copies, states, rest, here })
}
/// That another file than the one that was imported lies under the name of an item.
fn another(x: &MediaItem) -> Option<String> {
    crate::reached::replaced(x).map(|t| format!("its file {t}. The one that lies there now is taken along"))
}
/// A named state that goes along.
pub struct State {
    pub kept: Snapshot,
    /// What it holds, as it was; and as a film, with what it names as that is called there.
    value: Value,
    pub film: Option<Project>,
    /// It is a film.
    whole: bool,
}
/// The named states of a film that goes along: out of it, each as the film that it is. And those that cannot be read.
fn states(p: &Project, q: &mut Project, o: &Options) -> (Vec<State>, Vec<Snapshot>) {
    let all = std::mem::take(&mut q.snapshots);
    let values = pn_model::named::each(&all);
    let (whole, rest): (Vec<_>, Vec<_>) = all.into_iter().zip(values).partition(|x| x.1.is_some());
    let one = |(kept, value): (Snapshot, Value)| {
        let film = pn_model::named::film(p, value.clone()).ok().map(|f| only(&Project { path: p.path.clone(), ..f }, &[], o.used_only));
        State { kept, value, whole: film.is_some(), film }
    };
    (whole.into_iter().filter_map(|(s, v)| Some((s, v?))).map(one).collect(), rest.into_iter().map(|x| x.0).collect())
}
/// A media item that begins `c.from` later and ends at `c.to`: everything that names a place in its source follows.
pub fn shift(p: &mut Project, id: Id, c: &Cut) {
    let d = c.from;
    let was = p.clone();
    if let Ok(m) = p.media_mut(id) {
        let len = c.to - c.from;
        if m.original.is_some() {
            m.original_in = m.rendered_from().map(|x| x.1 - d);
        }
        for v in &mut m.info.video {
            let first = v.rate.to_frame_round(d);
            v.frames = v.frames.min(v.rate.to_frame_round(c.to)) - first;
            v.duration = len.min(v.duration);
        }
        for a in &mut m.info.audio {
            let end = (a.start + a.duration).min(c.to);
            a.start = (a.start - d).max(Time::ZERO);
            a.duration = (end - d - a.start).max(Time::ZERO);
        }
        m.info.duration = len;
        if let (Some(tc), Some(r)) = (m.info.start_tc, m.info.tc_rate) {
            m.info.start_tc = Some(tc + r.to_frame_round(d));
        }
        for t in [&mut m.mark_in, &mut m.mark_out, &mut m.sound_in, &mut m.sound_out] {
            *t = t.map(|x| (x - d).clamp(Time::ZERO, len));
        }
        // (places that an analysis has written down)
        if let Some(t) = m.info.meta.get_mut("quality.best_frames") {
            *t = t.split(' ').filter_map(|s| s.parse::<f64>().ok()).map(|s| s - d.secs()).filter(|s| (0.0..len.secs()).contains(s)).map(|s| format!("{s:.3}")).collect::<Vec<_>>().join(" ")
        }
        // (and where the faces are that have names)
        if let Some(t) = m.info.meta.get_mut("faces.places") {
            let moved = |x: &str| {
                let (name, at) = x.rsplit_once('@')?;
                let (s, at) = at.split_once(' ')?;
                let s = s.parse::<f64>().ok()? - d.secs();
                (0.0..len.secs()).contains(&s).then(|| format!("{name}@{} {at}", (s * 1e4).round() / 1e4))
            };
            *t = t.split("; ").filter_map(moved).collect::<Vec<_>>().join("; ")
        }
        for t in &mut m.transcripts {
            Arc::make_mut(t).part(d, c.to);
        }
        for h in &mut m.measured {
            Arc::make_mut(h).part(d, c.to);
        }
        for s in &mut m.seen {
            Arc::make_mut(s).part(d, c.to);
        }
        // the file is another one
        (m.info.fingerprint, m.info.file_size, m.info.mtime_ns) = (0, 0, 0);
        m.proxy_path.clear();
    }
    let cut = |c: &mut ClipRef| {
        let own = c.media == id && c.kind == ClipKind::Media;
        if !own && !c.takes.iter().any(|t| t.media == id) {
            return;
        }
        let c = Arc::make_mut(c);
        if own {
            c.src_in -= d;
            c.remap.iter_mut().for_each(|r| r.src -= d);
        }
        pn_model::samples::begins_later(&mut c.afx, id, d);
        for t in c.takes.iter_mut().filter(|t| t.media == id && t.kind == ClipKind::Media) {
            t.src_in -= d;
            t.remap.iter_mut().for_each(|r| r.src -= d);
        }
    };
    // clocks of sounds that were recorded with it
    for m in p.media.values_mut().filter(|m| m.synced.iter().any(|s| s.media == id) || m.id == id && !m.synced.is_empty()) {
        let own = m.id == id;
        for s in &mut Arc::make_mut(m).synced {
            if own {
                s.at -= d;
            }
            if s.media == id {
                s.at += d.mul_f64(1.0 / s.speed);
            }
        }
    }
    // the recording of the right eye, which is seen at the same moment
    for m in p.media.values_mut().filter(|m| m.decode.right_eye.is_some_and(|e| m.id == id || e.media == id)) {
        let m = Arc::make_mut(m);
        let own = m.id == id;
        if let Some(e) = &mut m.decode.right_eye {
            if own {
                e.offset += d
            }
            if e.media == id {
                e.offset -= d
            }
        }
    }
    let ids: Vec<Id> = p.sequences.keys().copied().collect();
    for s in ids {
        let here = |c: &ClipRef| c.media == id && c.kind == ClipKind::Media || c.takes.iter().any(|t| t.media == id);
        let hit = p.seq(s).is_some_and(|s| s.tracks().any(|t| t.clips.iter().any(here)));
        let Ok(s) = p.seq_mut(s) else { continue };
        if !hit {
            continue;
        }
        for t in s.tracks_mut() {
            if t.clips.iter().any(here) {
                Arc::make_mut(t).clips.iter_mut().for_each(cut);
            }
        }
    }
    if made(p, id) {
        Arc::make_mut(&mut p.story).variants.values_mut().flat_map(|v| v.made.values_mut()).for_each(cut);
    }
    originals(p, id, &cut);
    if let Some(m) = p.media.get_mut(&id).filter(|m| !m.grades.is_empty()) {
        pn_model::edit::shared_later(Arc::make_mut(m), Time::ZERO - d)
    }
    let rate = p.media.get(&id).and_then(|m| m.info.video.first()).map(|v| v.rate);
    if let Some(r) = rate.filter(|r| r.num > 0) {
        let n = r.to_frame_round(d);
        source_frames(p, id, -n);
    }
    super::tied::keep(&was, p, id, d)
}
/// Whether variants keep clips of it as they were made.
fn made(p: &Project, id: Id) -> bool {
    p.story.variants.values().any(|v| v.made.values().any(|c| c.media == id))
}
/// Clips of it that other media were rendered from.
fn originals(p: &mut Project, id: Id, f: &dyn Fn(&mut ClipRef)) {
    for m in p.media.values_mut().filter(|m| m.original.as_ref().is_some_and(|o| o.media == id)) {
        Arc::make_mut(m).original.iter_mut().for_each(f);
    }
}
/// Windows and stabilisation remember frames of the source.
fn source_frames(p: &mut Project, id: Id, by: i64) {
    let ids: Vec<Id> = p.sequences.keys().copied().collect();
    let grade = |g: &mut Arc<Grade>| {
        super::tied::strokes(g, by, |m| m == 0 || m == id);
        if g.nodes.iter().any(|n| matches!(&*n.fx, "surface" | "dust")) {
            Arc::make_mut(g).nodes.iter_mut().for_each(|n| super::tied::effect(&n.fx, &mut n.params, by))
        }
        if g.nodes.iter().any(|n| n.windows.iter().any(|w| w.outline.is_some())) {
            for w in Arc::make_mut(g).nodes.iter_mut().flat_map(|n| &mut n.windows) {
                if let Some(o) = &mut w.outline {
                    o.frame += by;
                    o.first = (o.first + by).max(0);
                    o.last += by;
                }
            }
        }
    };
    if let Some(m) = p.media.get_mut(&id).filter(|m| !m.grades.is_empty()) {
        Arc::make_mut(m).grades.iter_mut().for_each(grade)
    }
    // (what was mended by hand in the window of a group is of one recording)
    p.groups.iter_mut().flat_map(|g| g.graphs_mut()).for_each(|g| super::tied::strokes(g, by, |m| m == id));
    let clip = |c: &mut ClipRef| {
        let move_ = |st: &mut Stabilize| {
            st.first = (st.first + by).max(0);
            st.last += by;
        };
        if c.takes.iter().any(|t| t.media == id && t.stabilization.is_some()) {
            let takes = Arc::make_mut(c).takes.iter_mut().filter(|t| t.media == id);
            takes.filter_map(|t| t.stabilization.as_deref_mut()).for_each(move_);
        }
        if c.media != id {
            return;
        }
        let c = Arc::make_mut(c);
        c.stabilization.as_deref_mut().into_iter().for_each(move_);
        c.fx.iter_mut().for_each(|f| super::tied::effect(&f.kind, &mut f.params, by));
        c.grade.iter_mut().chain(&mut c.versions).for_each(grade);
    };
    if made(p, id) {
        Arc::make_mut(&mut p.story).variants.values_mut().flat_map(|v| v.made.values_mut()).for_each(clip);
    }
    originals(p, id, &clip);
    for s in ids {
        let touched = |c: &ClipRef| c.media == id && (c.stabilization.is_some() || c.grade.is_some() || !c.versions.is_empty() || !c.fx.is_empty()) || c.takes.iter().any(|t| t.media == id && t.stabilization.is_some());
        let Some(hit) = p.seq(s).map(|s| s.tracks().any(|t| t.clips.iter().any(touched))) else { continue };
        if !hit {
            continue;
        }
        let Ok(s) = p.seq_mut(s) else { continue };
        for t in s.tracks_mut().filter(|t| t.clips.iter().any(touched)) {
            Arc::make_mut(t).clips.iter_mut().for_each(clip);
        }
    }
}
/// The bytes of the project in a package: the same for the same project, without the folder it lies in.
pub fn project_text(q: &Project, keep_private: bool) -> Result<String> {
    let mut v = pn_model::serialize::project_value(q)?;
    if !keep_private {
        scrub(&mut v, &home_dir().to_string_lossy());
    }
    Ok(serde_json::to_string_pretty(&v)?)
}
/// Whatever still names the home folder (unknown fields of newer versions, sidecars in metadata) keeps the file's name only.
fn scrub(v: &mut Value, home: &str) {
    match v {
        Value::String(s) if home.len() > 1 && (s.starts_with(&format!("{home}/")) || s == home) => *s = file_name(s).to_string(),
        Value::Array(a) => a.iter_mut().for_each(|x| scrub(x, home)),
        Value::Object(o) => o.values_mut().for_each(|x| scrub(x, home)),
        _ => {}
    }
}
/// Says how far it is, and stops when asked to.
pub struct Watch<'a> {
    pub progress: &'a (dyn Fn(f64, &str) + Sync),
    pub cancelled: &'a (dyn Fn() -> bool + Sync),
}
impl Watch<'_> {
    pub fn none() -> Watch<'static> {
        Watch { progress: &|_, _| {}, cancelled: &|| false }
    }
    pub(super) fn go(&self) -> Result<()> {
        ensure!(!(self.cancelled)(), "cancelled; nothing was left behind");
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Written {
    pub path: PathBuf,
    pub files: usize,
    pub bytes: u64,
    pub left_out: Vec<LeftOut>,
    pub fonts: Vec<FontNeed>,
    pub verified: bool,
}
/// Room for what is to be written, with some to spare.
pub(super) fn room(dir: &Path, bytes: u64) -> Result<()> {
    if let Some(free) = sys::free_space(dir) {
        ensure!(free > bytes + (64 << 20), "{} needs {} but has {} free", dir.display(), crate::ingest::size(bytes), crate::ingest::size(free));
    }
    Ok(())
}
/// Writes everything into one file.
pub fn write(p: &Project, to: &Path, o: &Options, w: &Watch) -> Result<Written> {
    ensure!(o.handles.is_none(), "a package holds whole files; archive into a folder to cut media to what is used");
    let mut pre = prepare(p, o, &|_, _| None)?;
    let dir = to.parent().context("a package needs a folder")?;
    ensure!(dir.is_dir(), "there is no folder {}; make it first (project_manager op=folder, to = the folder it goes into, name)", dir.display());
    let total: u64 = pre.copies.iter().map(|c| c.item.size).sum();
    room(dir, total)?;
    let mut z = if o.replace { Writer::over(to)? } else { Writer::create(to)? };
    let text = project_text(&pre.film()?, o.keep_private)?;
    let sum = z.add_bytes(&pre.manifest.project, text.as_bytes())?;
    let written = pn_model::older::written(text.as_bytes(), pre.project.next_id);
    let mut files = vec![Item { path: pre.manifest.project.clone(), kind: Kind::Project, size: text.len() as u64, xxh64: sum, written, ..Default::default() }];
    let passes = if o.verify { 2 } else { 1 };
    let mut done = 0u64;
    for c in &pre.copies {
        w.go()?;
        let name = file_name(&c.item.path);
        // (as in an archive: `folder::archive`)
        if c.item.kind == Kind::Cache && !c.same() {
            let of = c.item.media.iter().find_map(|id| pre.project.media.get(id)).map_or(name.to_string(), |m| m.name.clone());
            pre.manifest.left_out.push(LeftOut { what: of, why: measured_anew(name).into() });
            continue;
        }
        let (mut f, _) = pn_base::bounded::open(&c.from).map_err(|e| anyhow!("{}: {}", c.from.display(), crate::walk::why(&e)))?;
        let sum = z.add(&c.item.path, c.item.size, &mut f, &mut |n| {
            done += n;
            (w.progress)(done as f64 / (total * passes).max(1) as f64, name);
            w.go()
        })?;
        let now = f.metadata()?;
        ensure!(now.len() == c.item.size && now.modified().is_ok_and(|t| t == c.modified) && c.same(), "{} changed while it was copied", c.from.display());
        files.push(Item { xxh64: sum, ..c.item.clone() });
    }
    pre.manifest.files = files;
    z.add_bytes(MANIFEST, serde_json::to_string_pretty(&pre.manifest)?.as_bytes())?;
    let path = z.finish(|tmp| {
        if o.verify {
            check(tmp, &mut |n, name| {
                done += n;
                (w.progress)((done as f64 / (total * 2).max(1) as f64).min(1.0), name);
                w.go()
            })?;
        }
        w.go()
    })?;
    Ok(Written { path, files: pre.manifest.files.len(), bytes: pre.manifest.bytes(), left_out: pre.manifest.left_out, fonts: pre.manifest.fonts, verified: o.verify })
}
/// Reads everything and compares it with the list of contents.
fn check(path: &Path, step: &mut dyn FnMut(u64, &str) -> Result<()>) -> Result<Manifest> {
    let mut r = Reader::open(path)?;
    let m = Manifest::read(&r.bytes(MANIFEST, MAX_TEXT)?)?;
    for f in &m.files {
        let e = r.entry(&f.path).with_context(|| format!("'{}' is missing from the package", f.path))?;
        ensure!(e.size == f.size, "'{}' has {} bytes instead of {}", f.path, e.size, f.size);
        let name = file_name(&f.path).to_string();
        let sum = r.read(&f.path, &mut std::io::sink(), &mut |n| step(n, &name))?;
        ensure!(sum == f.xxh64, "'{}' is damaged: its checksum is another one", f.path);
    }
    Ok(m)
}
pub fn verify(path: &Path, w: &Watch) -> Result<Manifest> {
    let total = std::fs::metadata(path).map_or(1, |m| m.len().max(1));
    let mut done = 0;
    check(path, &mut |n, name| {
        done += n;
        (w.progress)(done as f64 / total as f64, name);
        w.go()
    })
}
/// The contents of a package without reading all of it.
pub fn contents(path: &Path) -> Result<Manifest> {
    Manifest::read(&Reader::open(path)?.bytes(MANIFEST, MAX_TEXT)?)
}
/// The project in a package, as it would be unpacked to `to`; nothing is.
pub fn project(path: &Path, to: &Path) -> Result<Project> {
    let mut r = Reader::open(path)?;
    let m = Manifest::read(&r.bytes(MANIFEST, MAX_TEXT)?).with_context(|| format!("{} cannot be read", path.display()))?;
    let at = inside(to, &m.project)?;
    let text = r.bytes(&m.project, MAX_TEXT)?;
    let mut p = pn_model::serialize::project_from_str(&String::from_utf8_lossy(&text), at.parent())?;
    p.path = at.to_string_lossy().into_owned();
    pn_model::fence::admit(&p, path, &at)?;
    Ok(p)
}
/// A folder that gets its name when everything in it is whole.
pub struct Stage {
    pub dir: PathBuf,
    to: PathBuf,
    /// Folders that were made for it, the first one first.
    made: Vec<PathBuf>,
    done: bool,
}
impl Stage {
    pub fn new(to: &Path) -> Result<Stage> {
        fresh_folder(to)?;
        // (into an empty folder that is called by a link, it goes there, and the link stays)
        let real = std::fs::symlink_metadata(to).is_ok_and(|m| m.is_symlink()).then(|| to.canonicalize().ok()).flatten();
        let to = real.as_deref().unwrap_or(to);
        let parent = to.parent().context("choose a folder in a folder")?;
        let mut it = Stage { dir: PathBuf::new(), to: to.into(), made: parent.ancestors().take_while(|d| !d.exists()).map(PathBuf::from).collect(), done: false };
        it.made.reverse();
        pn_base::ground::folder(parent)?;
        sweep(parent);
        let name = to.file_name().context("choose a folder in a folder")?.to_string_lossy().into_owned();
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = parent.join(format!(".{name}.staging-{}-{n}", pn_base::output::maker()));
        std::fs::create_dir(&dir).with_context(|| format!("cannot write into {}", parent.display()))?;
        it.dir = dir;
        Ok(it)
    }
    pub fn finish(mut self) -> Result<PathBuf> {
        life::check()?;
        if let Ok(f) = std::fs::File::open(&self.dir) {
            let _ = f.sync_all();
        }
        // an empty folder that the person made for it
        if self.to.is_dir() {
            let _ = std::fs::remove_file(self.to.join(".DS_Store"));
            std::fs::remove_dir(&self.to).with_context(|| format!("{} is not empty any more", self.to.display()))?;
        }
        match sys::rename_exclusive(&self.dir, &self.to) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => bail!("{} was made meanwhile; nothing was written over", self.to.display()),
            // servers that cannot do it in one step
            Err(_) if std::fs::symlink_metadata(&self.to).is_err() => std::fs::rename(&self.dir, &self.to).with_context(|| format!("cannot create {}", self.to.display()))?,
            Err(e) => return Err(e).with_context(|| format!("cannot create {}", self.to.display())),
        }
        self.done = true;
        life::did_file(&self.to);
        Ok(self.to.clone())
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        if !self.done {
            if !self.dir.as_os_str().is_empty() {
                let _ = std::fs::remove_dir_all(&self.dir);
            }
            // (only what is empty then)
            self.made.iter().rev().for_each(|d| _ = std::fs::remove_dir(d))
        }
    }
}
/// When something in a folder was last written.
fn written(d: &Path) -> Option<SystemTime> {
    let all = std::fs::read_dir(d).into_iter().flatten().flatten().filter_map(|e| if e.file_type().ok()?.is_dir() { written(&e.path()) } else { pn_base::output::touched(&e.metadata().ok()?) });
    all.max().max(std::fs::metadata(d).ok().and_then(|m| pn_base::output::touched(&m)))
}
/// Unfinished folders of processes of this Mac that are gone.
fn sweep(parent: &Path) {
    for e in std::fs::read_dir(parent).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let Some((_, tail)) = n.strip_prefix('.').and_then(|n| n.rsplit_once(".staging-")) else { continue };
        if tail.rsplit_once('-').is_some_and(|w| pn_base::output::ended(w.0, written(&e.path()))) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Restored {
    /// The project file.
    pub project: PathBuf,
    pub files: usize,
    pub bytes: u64,
    /// Media that are not where the project names them.
    pub offline: Vec<Id>,
    pub left_out: Vec<LeftOut>,
    pub missing_fonts: Vec<String>,
    /// Files that are not as they were archived and that were to be restored all the same.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub anyway: Vec<String>,
    /// What people have put into the archive since it was made.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub added: Vec<String>,
}
/// Puts a package into a new folder: everything is compared with the list of contents before the folder gets its name.
pub fn unpack(path: &Path, to: &Path, w: &Watch) -> Result<Restored> {
    let mut r = Reader::open(path)?;
    let m = Manifest::read(&r.bytes(MANIFEST, MAX_TEXT)?).with_context(|| format!("{} cannot be read", path.display()))?;
    let stage = Stage::new(to)?;
    let total = m.bytes();
    room(&stage.dir, total)?;
    let mut done = 0;
    for f in &m.files {
        w.go()?;
        let at = inside(&stage.dir, &f.path)?;
        let d = at.parent().context("no folder")?;
        pn_base::ground::folder(d)?;
        let mut out = Output::create(&at, Taken::Fail)?;
        let name = file_name(&f.path).to_string();
        let sum = r.read(&f.path, &mut out, &mut |n| {
            done += n;
            (w.progress)(done as f64 / total.max(1) as f64, &name);
            w.go()
        })?;
        ensure!(sum == f.xxh64, "'{}' is damaged: its checksum is another one; nothing was restored", f.path);
        out.commit()?;
        if f.kind == Kind::Project {
            // (what Pounce noted of the film that it packed: `pn_model::older::writer`)
            pn_model::older::note_as(&at, &f.written)
        }
    }
    let p = pn_model::serialize::load_project(&inside(&stage.dir, &m.project)?)?;
    drop(p);
    let dir = stage.finish()?;
    restored(&dir, &m)
}
/// Analyses that came along become known here; what is here already stays. They can be made again: nothing depends on it.
fn analyses(dir: &Path, m: &Manifest) {
    for f in m.files.iter().filter(|f| f.kind == Kind::Cache) {
        if let [head, sub, name] = f.path.split('/').collect::<Vec<_>>()[..]
            && head == MEASURED
        {
            learn(dir, sub, name)
        }
    }
}
/// The folder beside a film that holds what was measured in its recordings.
const MEASURED: &str = "Caches";
/// The same of a film that is read where it lies: an archive that is opened as it is. What is not as it was written, by the list of the archive, does not become known.
pub(super) fn analyses_of(p: &Project, dir: &Path) {
    if !dir.join(MEASURED).is_dir() {
        return;
    }
    let Some(m) = super::folder::whole_list(dir) else { return };
    // (of its own recordings, and of those of its states)
    let states: Vec<Project> = pn_model::named::films(p).into_iter().flatten().collect();
    let of: HashSet<String> = std::iter::once(p).chain(&states).flat_map(|f| f.media.values().map(|x| measured_of(x)).collect::<Vec<_>>()).collect();
    for f in m.files.iter().filter(|f| f.kind == Kind::Cache) {
        let [head, sub, name] = f.path.split('/').collect::<Vec<_>>()[..] else { continue };
        let own = head == MEASURED && name.get(..17).is_some_and(|h| of.contains(h));
        if own && !cache_dir().join(sub).join(name).exists() && super::folder::as_written(dir, f) {
            learn(dir, sub, name)
        }
    }
}
fn learn(dir: &Path, sub: &str, name: &str) {
    let known = CACHES.iter().any(|c| c.0 == sub && Path::new(name).extension().is_some_and(|e| e == c.1)) && pn_base::cache::made(sub, name);
    let to = cache_dir().join(sub).join(name);
    if !known || to.exists() {
        return;
    }
    let put = || -> Result<()> {
        let from = inside(dir, &format!("{MEASURED}/{sub}/{name}"))?;
        std::fs::create_dir_all(cache_dir().join(sub))?;
        let mut out = Output::create(&to, Taken::Fail)?;
        std::io::copy(&mut pn_base::bounded::open(&from)?.0, &mut out)?;
        out.commit()?;
        Ok(())
    };
    if let Err(e) = put() {
        logw!("carry", "analysis {name}: {e:#}");
    }
}
pub(super) fn restored(dir: &Path, m: &Manifest) -> Result<Restored> {
    analyses(dir, m);
    let project = inside(dir, &m.project)?;
    let p = match pn_model::serialize::load_project(&project) {
        // (locked: what is in it is known when it is opened)
        Err(_) if pn_model::sealed::is(&project) => Project::default(),
        p => p?,
    };
    let here = super::fonts::named(&p);
    let elsewhere = super::added::Uses::of(&p, dir).elsewhere;
    Ok(Restored {
        project,
        files: m.files.len(),
        bytes: m.bytes(),
        offline: p.media.values().filter(|x| x.offline).map(|x| x.id).collect(),
        left_out: m.left_out.iter().cloned().chain(elsewhere.iter().map(|f| super::added::elsewhere(f))).collect(),
        missing_fonts: here.into_iter().filter(|f| !f.installed).map(|f| f.name).collect(),
        anyway: vec![],
        added: vec![],
    })
}
pub(super) fn sum_of(b: &[u8]) -> String {
    let mut s = Sum::new(Verify::Xxh64);
    s.update(b);
    s.hex()
}
