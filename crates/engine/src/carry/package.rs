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
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

pub const EXTENSION: &str = "pouncepkg";
pub const MANIFEST: &str = "manifest.json";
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
    /// With names below the package.
    pub project: Project,
    pub copies: Vec<Copy>,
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
            // (tables that titles are filled from do not come along: their names do)
            Place::Data | Place::Written | Place::Package => file_name(s).to_string(),
            Place::LutFolder | Place::Render => String::new(),
        })
    });
}
/// Timelines that stay, what they need, and nothing else. The named states are of the whole project: they go when timelines are chosen.
pub fn only(p: &Project, timelines: &[Id], used_only: bool) -> Project {
    let mut q = p.clone();
    if !timelines.is_empty() {
        let keep = needs::reached(p, timelines);
        q.sequences.retain(|id, _| keep.contains(id));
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
        let used = needs::uses(&q, &[]);
        q.media.retain(|id, _| used.contains_key(id));
    }
    q
}
fn stat(p: &Path) -> Result<(u64, SystemTime)> {
    let m = std::fs::metadata(p).map_err(|e| anyhow!("{}", crate::walk::why(&e)))?;
    ensure!(m.is_file(), "it is not a file");
    Ok((m.len(), m.modified().unwrap_or(SystemTime::UNIX_EPOCH)))
}
/// Decides about every file. Nothing is written yet; what cannot be taken along is in the list of the manifest.
pub fn prepare(p: &Project, o: &Options, cut: &dyn Fn(&MediaItem, &[(Time, Time)]) -> Option<Cut>) -> Result<Prepared> {
    let mut q = only(p, &o.timelines, o.used_only);
    ensure!(!o.timelines.iter().any(|t| p.seq(*t).is_none()), "there is no such timeline");
    let mut names = Names::default();
    let file = names.give("", &format!("{}.pounce", clean(&p.name)));
    names.give("", MANIFEST);
    let mut m = Manifest { format: FORMAT.into(), version: VERSION, name: p.name.clone(), project: file, ..Default::default() };
    let mut copies: Vec<Copy> = vec![];
    // (kind of place, where it is) → name in the package
    let mut given: BTreeMap<(Place, String), String> = BTreeMap::new();
    let mut by_file: HashMap<PathBuf, usize> = HashMap::new();
    let mut left: Vec<LeftOut> = vec![];
    // a state is the whole project as it was, with everything that is taken out of the project itself
    if !o.keep_private {
        q.snapshots.clear();
    }
    for s in p.snapshots.iter().filter(|s| !q.snapshots.iter().any(|x| x.uid == s.uid)) {
        let why = if o.keep_private { "a state is of the whole project, only some timelines were asked for" } else { "a state holds paths, places and serial numbers of this Mac: keep_private takes it along" };
        left.push(LeftOut { what: s.name.clone(), why: why.into() });
    }
    let (uses, fresh) = (needs::uses(&q, &[]), q.up_to_date());
    // `is`: what the film calls it; `name`: the one that it was given with others, else its own
    let mut add = |copies: &mut Vec<Copy>, names: &mut Names, from: &Path, dir: &str, (kind, is): (Kind, Is), media: Option<Id>, cut: Option<Cut>, name: Option<String>| -> Result<String> {
        if let Some(i) = by_file.get(from) {
            let it: &mut Copy = &mut copies[*i];
            it.item.media.extend(media.filter(|x| !it.item.media.contains(x)));
            return Ok(it.item.path.clone());
        }
        // (what is copied is what was looked at: `Copy::same`)
        let ((size, modified), stamp) = (stat(from)?, pn_media::stamp(from).ok());
        looked::at(is, from)?;
        let rel = name.unwrap_or_else(|| names.give(dir, &from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
        let part = cut.as_ref().map(|c| [c.from.secs(), c.to.secs()]);
        copies.push(Copy { from: from.into(), modified, stamp, cut, item: Item { path: rel.clone(), kind, size, media: media.into_iter().collect(), part, ..Default::default() } });
        by_file.insert(from.into(), copies.len() - 1);
        Ok(rel)
    };
    let first = std::mem::take(&mut left);
    let mut began: HashSet<PathBuf> = HashSet::new();
    for x in q.media.values() {
        let mut say = |why: String| left.push(LeftOut { what: x.name.clone(), why });
        if let Some(t) = crate::reached::replaced(x) {
            say(format!("its file {t}. The one that lies there now is taken along"));
        }
        let path = PathBuf::from(&x.path);
        // sound and stills have no proxies: they come along themselves
        let light = o.media == With::Proxies && x.proxy_path.is_empty() && (!x.info.has_video() || x.info.is_still());
        if light || matches!(o.media, With::Originals | With::Both) {
            let files = needs::files_of(x);
            let shared = q.media.values().filter(|y| y.path == x.path).count() > 1;
            let part = match (o.handles, uses.get(&x.id)) {
                (Some(h), Some(u)) if files.len() == 1 && !shared && x.limit.is_none() && !x.info.is_still() => {
                    let mut r = u.with_handles(x, h);
                    if let Some(f) = r.first_mut() {
                        f.0 = super::tied::from(&q, x.id, f.0)
                    }
                    cut(x, &r).filter(|c| super::tied::from(&q, x.id, c.from) == c.from)
                }
                _ => None,
            };
            if files.len() > 1 {
                // a sequence keeps its numbers, pieces of a recording their names: a folder of their own
                let dir = names.give("Media", file_stem(&x.path));
                let mut whole = true;
                let mut named = None;
                for (f, rel) in needs::layout(x) {
                    let sub = rel.parent().map(|p| p.to_string_lossy().into_owned()).filter(|p| !p.is_empty());
                    let to = sub.map_or(dir.clone(), |s| format!("{dir}/{s}"));
                    match add(&mut copies, &mut names, &f, &to, (Kind::Media, Is::Recording(x)), Some(x.id), None, None) {
                        Ok(r) if f == path => named = Some(r),
                        Ok(_) => {}
                        Err(e) => {
                            whole = false;
                            say(format!("{}: {e:#}", file_name(&f.to_string_lossy())));
                        }
                    }
                }
                // a sequence may be named by a picture that is not there
                let sequence = x.info.container == "image_sequence";
                let first = named.is_some();
                if sequence && !copies.is_empty() {
                    named = named.or_else(|| Some(format!("{dir}/{}", file_name(&x.path))));
                }
                if let Some(n) = named.filter(|_| whole || sequence) {
                    given.insert((Place::Media, x.path.clone()), n);
                }
                if o.sidecars && !sequence && first {
                    for s in crate::files::sidecars(&path).iter().filter(|s| **s != Path::new(&x.proxy_path) && !files.contains(s)) {
                        if let Err(e) = add(&mut copies, &mut names, s, &dir, (Kind::Sidecar, Is::Beside), Some(x.id), None, None) {
                            say(format!("{}: {e:#}", file_name(&s.to_string_lossy())));
                        }
                    }
                }
            } else {
                // what cameras wrote beside it goes with it under its name, also when that is another one there
                let (side, missed) = if o.sidecars { crate::files::companions(&path) } else { Default::default() };
                let side: Vec<PathBuf> = side.into_iter().filter(|s| *s != Path::new(&x.proxy_path)).collect();
                let name = |f: &Path| f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let all: Vec<String> = std::iter::once(&path).chain(&side).map(|f| name(f)).collect();
                // (the same file for another item of the project is there already)
                let mut given_names = if began.insert(path.clone()) && path.is_file() { names.give_together("Media", &all).into_iter().map(Some).collect() } else { vec![None; all.len()] }.into_iter();
                match add(&mut copies, &mut names, &path, "Media", (Kind::Media, Is::Recording(x)), Some(x.id), part, given_names.next().flatten()) {
                    Ok(r) => {
                        given.insert((Place::Media, x.path.clone()), r);
                        for (s, n) in side.iter().zip(given_names) {
                            if let Err(e) = add(&mut copies, &mut names, s, "Media", (Kind::Sidecar, Is::Beside), Some(x.id), None, n) {
                                say(format!("{}: {e:#}", file_name(&s.to_string_lossy())));
                            }
                        }
                        missed.into_iter().for_each(|f| say(f.1));
                    }
                    Err(e) => say(format!("{e:#}")),
                }
            }
        } else {
            say(if o.media == With::Proxies { "only proxies were taken along".into() } else { "media were not taken along".into() });
        }
        if matches!(o.media, With::Proxies | With::Both) && is_file_name(&x.proxy_path) {
            match add(&mut copies, &mut names, Path::new(&x.proxy_path), "Proxies", (Kind::Proxy, Is::Proxy), Some(x.id), None, None) {
                Ok(r) => drop(given.insert((Place::Proxy, x.proxy_path.clone()), r)),
                Err(e) => say(format!("proxy: {e:#}")),
            }
        } else if o.media == With::Proxies && x.info.has_video() && !x.info.is_still() {
            say("it has no proxy".into());
        }
    }
    for x in q.media.values().filter(|x| o.caches && x.info.fingerprint != 0) {
        let whole = copies.iter().any(|c| c.item.kind == Kind::Media && c.cut.is_none() && c.item.media.contains(&x.id));
        for (dir, ext) in CACHES.iter().filter(|_| whole) {
            let mut v: Vec<PathBuf> = std::fs::read_dir(cache_dir().join(dir)).into_iter().flatten().flatten().map(|e| e.path()).collect();
            let head = format!("{:016x}-", x.pictured());
            v.retain(|f| f.extension().is_some_and(|e| e == *ext) && f.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&head)));
            v.sort();
            for f in v {
                if let Err(e) = add(&mut copies, &mut names, &f, &format!("Caches/{dir}"), (Kind::Cache, Is::Own), Some(x.id), None, None) {
                    left.push(LeftOut { what: x.name.clone(), why: format!("analysis: {e:#}") });
                }
            }
        }
    }
    // two recordings of one name are two
    let media = std::mem::replace(&mut left, first);
    for (k, s) in pn_model::places::list(&q).into_keys() {
        let (dir, kind, on) = match k {
            Place::Lut => ("LUTs", (Kind::Lut, Is::Lut), o.luts),
            Place::Picture => ("Stills", (Kind::Picture, Is::Picture), o.stills),
            Place::Response => ("Rooms", (Kind::Response, Is::Sound), true),
            // with what lies beside it, as it lies there: a folder of its own
            Place::Model | Place::Config | Place::Deep => {
                let (dir, kind, is, wanted) = match k {
                    Place::Model => ("Models", Kind::Model, (Is::Model, Is::OfModel), true),
                    Place::Config => ("OCIO", Kind::Lut, (Is::Config, Is::Lut), o.luts),
                    _ => ("Deep", Kind::Picture, (Is::Deep, Is::Deep), matches!(o.media, With::Originals | With::Both)),
                };
                if !wanted {
                    left.push(LeftOut { what: file_name(&s).into(), why: "it was not asked for".into() });
                    continue;
                }
                let at = Path::new(&s);
                let dir = names.give(dir, &clean(file_stem(&s).trim_end_matches(['#', '.', '_', '-'])));
                let home = at.parent().and_then(|p| p.canonicalize().ok()).unwrap_or_default();
                let (first, beside) = match k {
                    Place::Model => (Some(at), pn_render::three::assets::load(at).map(|l| l.asset.files()).unwrap_or_default()),
                    Place::Config => (Some(at), pn_color::ocio::Config::open(&s).map(|c| c.files()).unwrap_or_default().into_iter().filter(|f| f != at).collect()),
                    _ => (Some(at).filter(|_| !s.contains('#')), pn_model::places::frames(&s)),
                };
                let first = first.map(|at| add(&mut copies, &mut names, at, &dir, (kind, is.0), None, None, None)).transpose();
                match first {
                    Ok(r) => {
                        // (a run of pictures is called by its pattern)
                        given.insert((k, s.clone()), r.unwrap_or_else(|| format!("{dir}/{}", file_name(&s))));
                        for f in beside {
                            let sub = f.parent().and_then(|p| p.canonicalize().ok()).and_then(|p| p.strip_prefix(&home).ok().map(|p| p.to_string_lossy().into_owned())).filter(|p| !p.is_empty());
                            let to = sub.map_or(dir.clone(), |x| format!("{dir}/{x}"));
                            if let Err(e) = add(&mut copies, &mut names, &f, &to, (kind, is.1), None, None, None) {
                                left.push(LeftOut { what: f.to_string_lossy().into_owned(), why: format!("{e:#}") })
                            }
                        }
                    }
                    Err(e) => left.push(LeftOut { what: file_name(&s).into(), why: format!("{e:#}") }),
                }
                continue;
            }
            _ => continue,
        };
        if !on {
            left.push(LeftOut { what: file_name(&s).into(), why: "it was not asked for".into() });
            continue;
        }
        match add(&mut copies, &mut names, Path::new(&s), dir, kind, None, None, None) {
            Ok(r) => drop(given.insert((k, s), r)),
            Err(e) => left.push(LeftOut { what: file_name(&s).into(), why: format!("{e:#}") }),
        }
    }
    // the templates of graphics, each in a folder of its own by its key, as the library keeps it: a graphic draws on another Mac (title-html)
    let along = super::along::of(&q);
    left.extend(along.missing.into_iter().map(|(what, why)| LeftOut { what, why }));
    for (to, from) in along.files {
        // (a sidecar of no media: 0.4.x and 0.5.0 read the kinds strictly and would refuse the whole package for one that they do not know)
        if let Err(e) = add(&mut copies, &mut names, &from, "", (Kind::Sidecar, Is::Own), None, None, Some(to.clone())) {
            left.push(LeftOut { what: to, why: format!("{e:#}") })
        }
    }
    // what was cut begins later
    for c in copies.iter().filter(|c| c.cut.is_some()) {
        let Some(k) = &c.cut else { continue };
        for id in &c.item.media {
            shift(&mut q, *id, k);
        }
    }
    rename(&mut q, |k, s| given.get(&(k, s.to_string())).cloned());
    if !o.keep_private {
        strip_private(&mut q);
        // what is read in pictures goes where they go
        let along: HashSet<Id> = copies.iter().filter(|c| matches!(c.item.kind, Kind::Media | Kind::Proxy)).flat_map(|c| c.item.media.iter().copied()).collect();
        for m in q.media.values_mut().filter(|m| !m.seen.is_empty() && !along.contains(&m.id)) {
            Arc::make_mut(m).seen.clear()
        }
        name_only(&mut q);
    }
    q.renew(&fresh);
    q.path = String::new();
    m.fonts = super::fonts::named(&q).into_iter().map(|f| FontNeed { name: f.name, weights: f.weights, clips: f.clips }).collect();
    left.sort_by(|a, b| (&a.what, &a.why).cmp(&(&b.what, &b.why)));
    left.dedup();
    left.extend(media);
    left.sort_by(|a, b| (&a.what, &a.why).cmp(&(&b.what, &b.why)));
    m.left_out = left;
    Ok(Prepared { manifest: m, project: q, copies })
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
            takes.filter_map(|t| t.stabilization.as_mut()).for_each(move_);
        }
        if c.media != id {
            return;
        }
        let c = Arc::make_mut(c);
        c.stabilization.iter_mut().for_each(move_);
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
    let text = project_text(&pre.project, o.keep_private)?;
    let sum = z.add_bytes(&pre.manifest.project, text.as_bytes())?;
    let written = pn_model::older::written(text.as_bytes(), pre.project.next_id);
    let mut files = vec![Item { path: pre.manifest.project.clone(), kind: Kind::Project, size: text.len() as u64, xxh64: sum, written, ..Default::default() }];
    let passes = if o.verify { 2 } else { 1 };
    let mut done = 0u64;
    for c in &pre.copies {
        w.go()?;
        let name = file_name(&c.item.path);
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
    done: bool,
}
impl Stage {
    pub fn new(to: &Path) -> Result<Stage> {
        fresh_folder(to)?;
        let parent = to.parent().context("choose a folder in a folder")?;
        pn_base::ground::folder(parent)?;
        sweep(parent);
        let name = to.file_name().context("choose a folder in a folder")?.to_string_lossy().into_owned();
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = parent.join(format!(".{name}.staging-{}-{n}", pn_base::output::maker()));
        std::fs::create_dir(&dir).with_context(|| format!("cannot write into {}", parent.display()))?;
        Ok(Stage { dir, to: to.into(), done: false })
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
            let _ = std::fs::remove_dir_all(&self.dir);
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
        let [head, sub, name] = f.path.split('/').collect::<Vec<_>>()[..] else { continue };
        let known = head == "Caches" && CACHES.iter().any(|c| c.0 == sub && Path::new(name).extension().is_some_and(|e| e == c.1)) && pn_base::cache::made(sub, name);
        let to = cache_dir().join(sub).join(name);
        if !known || to.exists() {
            continue;
        }
        let Ok(from) = inside(dir, &f.path) else { continue };
        let put = || -> Result<()> {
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
}
pub(super) fn restored(dir: &Path, m: &Manifest) -> Result<Restored> {
    analyses(dir, m);
    let project = inside(dir, &m.project)?;
    let p = pn_model::serialize::load_project(&project)?;
    let here = super::fonts::named(&p);
    Ok(Restored {
        project,
        files: m.files.len(),
        bytes: m.bytes(),
        offline: p.media.values().filter(|x| x.offline).map(|x| x.id).collect(),
        left_out: m.left_out.clone(),
        missing_fonts: here.into_iter().filter(|f| !f.installed).map(|f| f.name).collect(),
        anyway: vec![],
    })
}
pub(super) fn sum_of(b: &[u8]) -> String {
    let mut s = Sum::new(Verify::Xxh64);
    s.update(b);
    s.hex()
}
