//! What the project holds, prepared once per change for every view of the browser: usage, cameras, what is offline, search texts, lists.
use crate::objects::Obj;
use crate::session::Session;
use parking_lot::Mutex;
use pn_base::*;
use pn_engine::files::{Paths, natural_cmp};
use pn_engine::looks::CameraKey;
use pn_engine::query::{self, Around, Query};
use pn_model::*;
use pn_ui::i18n::tr;
use pn_ui::prelude::{Sort, Waker};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// Bins that are not in the project: 0 is the main bin, these show what matches.
pub mod smart {
    use pn_base::Id;
    const BASE: Id = (1 << 53) - 64;
    pub const ROOT: Id = BASE;
    pub const ALL: Id = BASE + 1;
    pub const UNUSED: Id = BASE + 2;
    pub const OFFLINE: Id = BASE + 3;
    pub const REJECTED: Id = BASE + 4;
    pub const UNSURE: Id = BASE + 5;
    pub const CAMERAS: Id = BASE + 6;
    pub const TIMELINES: Id = BASE + 7;
    pub const GENERATORS: Id = BASE + 8;
    pub fn is(id: Id) -> bool {
        id >= 1 << 52
    }
    /// What it is called in addresses: "offline", or the number of a camera's bin.
    pub fn word(id: Id) -> String {
        match id {
            ROOT => "smart".into(),
            ALL => "all".into(),
            UNUSED => "unused".into(),
            OFFLINE => "offline".into(),
            REJECTED => "rejected".into(),
            UNSURE => "unsure".into(),
            CAMERAS => "cameras".into(),
            TIMELINES => "timelines".into(),
            GENERATORS => "generators".into(),
            id => format!("camera-{:x}", id & ((1 << 52) - 1)),
        }
    }
}
/// Automatic bin of one camera and colour space.
pub fn camera_bin(k: &CameraKey) -> Id {
    (1 << 52) | k.number()
}
#[derive(Clone)]
pub struct Camera {
    pub key: CameraKey,
    pub bin: Id,
    pub ids: Vec<Id>,
}
impl Camera {
    /// "NIKON Z f · N-Log"
    pub fn name(&self) -> String {
        camera_name(&self.key)
    }
}
pub fn camera_name(k: &CameraKey) -> String {
    let space = k.space_name();
    if k.model.is_empty() { format!("{} · {space}", tr("browser.no_camera")) } else { format!("{} · {space}", k.model) }
}
/// Numbers of automatic bins and what they were made from.
type Automatic = ((u64, u64, (u64, u64, u64)), Arc<HashMap<Id, usize>>);
type Texts = HashMap<Id, (usize, Arc<str>)>;
#[derive(Default)]
pub struct Catalog {
    p: Option<ProjectRef>,
    /// Changes whenever a list may come out differently.
    pub generation: u64,
    pub used: HashMap<Id, u32>,
    pub cameras: Vec<Camera>,
    pub offline: Arc<BTreeSet<Id>>,
    /// Media and timelines directly in a bin.
    counts: HashMap<Id, u32>,
    pub trash: Option<Id>,
    /// The Trash and the bins in it; those and the disabled ones.
    pub gone: HashSet<Id>,
    pub quiet: HashSet<Id>,
    /// Matches of the smart bins of the project, counted in the background.
    found: Arc<Mutex<((u64, u64, u64), HashMap<Id, usize>)>>,
    asked: (u64, u64, u64),
    auto: Mutex<Automatic>,
    paths: Option<Arc<Paths>>,
    texts: Arc<Mutex<Texts>>,
    texts_done: Arc<Mutex<u64>>,
    texts_seen: u64,
    offline_gen: u64,
    /// Files that are in the project already.
    pub by_path: Arc<HashMap<String, Id>>,
    /// Numbers beside the automatic bins.
    numbers: HashMap<Id, usize>,
    numbers_for: u64,
}
fn same<T>(a: &BTreeMap<Id, Arc<T>>, b: &BTreeMap<Id, Arc<T>>) -> bool {
    a.len() == b.len() && a.values().zip(b.values()).all(|(x, y)| Arc::ptr_eq(x, y))
}
impl Catalog {
    /// Once per frame.
    pub fn update(&mut self, s: &Session, waker: &Waker) {
        let p = &s.f.p;
        if self.p.as_ref().is_none_or(|q| !Arc::ptr_eq(p, q)) {
            let old = self.p.replace(p.clone());
            let bins = old.as_ref().is_some_and(|q| p.bins == q.bins);
            let media = bins && old.as_ref().is_some_and(|q| same(&p.media, &q.media));
            if !bins {
                self.gone = p.trashed_bins();
                self.quiet = p.quiet_bins();
            }
            let seqs = old.as_ref().is_some_and(|q| p.sequences.len() == q.sequences.len() && p.sequences.all_keys().all(|k| p.sequences.same(k, &q.sequences)) && same(&p.comps, &q.comps));
            if !media {
                self.read_media(p, waker);
            }
            if !(media && seqs) {
                let used = pn_model::use_counts(p);
                if used != self.used {
                    self.used = used;
                    self.generation += 1;
                }
            }
            if !(media && bins && seqs) {
                self.generation += 1;
                self.trash = p.bins.iter().find(|b| b.trash).map(|b| b.id);
                self.gone = p.trashed_bins();
                self.quiet = p.quiet_bins();
                self.counts.clear();
                for m in p.media.values() {
                    *self.counts.entry(m.bin).or_default() += 1;
                }
                // (of timelines that are not read, their text: `Glance`)
                for q in p.sequences.glances() {
                    *self.counts.entry(q.bin).or_default() += 1;
                }
            }
        }
        if let Some(paths) = &self.paths {
            if let Some(o) = s.app.engine.files.missing(paths) {
                if *o != *self.offline {
                    self.offline = o;
                    self.offline_gen += 1;
                }
            }
        }
        let done = *self.texts_done.lock();
        self.texts_seen = done;
        if self.numbers_for != self.generation {
            self.numbers_for = self.generation;
            let p = p.clone();
            self.numbers.clear();
            self.numbers = [smart::ALL, smart::UNUSED, smart::REJECTED, smart::UNSURE].into_iter().map(|b| (b, self.number(&p, b))).collect();
        }
        self.count_smart(p, waker);
    }
    fn read_media(&mut self, p: &ProjectRef, waker: &Waker) {
        let mut cams: BTreeMap<CameraKey, Vec<Id>> = BTreeMap::new();
        for m in p.media.values().filter(|m| !self.quiet.contains(&m.bin)) {
            if let Some(k) = CameraKey::of(m) {
                cams.entry(k).or_default().push(m.id);
            }
        }
        self.cameras = cams.into_iter().map(|(key, ids)| Camera { bin: camera_bin(&key), key, ids }).collect();
        // known cameras first
        self.cameras.sort_by(|a, b| (a.key.model.is_empty(), &a.key).cmp(&(b.key.model.is_empty(), &b.key)));
        self.by_path = Arc::new(p.media.values().map(|m| (m.path.clone(), m.id)).collect());
        let same = |x: &Paths| x.0.len() == p.media.len() && x.0.iter().zip(p.media.values()).all(|(a, b)| a.id == b.id && a.path == b.path && a.pictures() == b.pictures());
        if !self.paths.as_ref().is_some_and(|x| same(x)) {
            self.paths = Some(Arc::new(Paths(p.media.values().cloned().collect())));
        }
        // search texts: few at once, many on a thread
        let todo: Vec<Arc<MediaItem>> = {
            let t = self.texts.lock();
            p.media.values().filter(|m| t.get(&m.id).is_none_or(|x| x.0 != crate::number::number(m))).cloned().collect()
        };
        let (texts, done, waker) = (self.texts.clone(), self.texts_done.clone(), waker.clone());
        let many = todo.len() > 200;
        let work = move || {
            for c in todo.chunks(500) {
                let v: Vec<(Id, usize, Arc<str>)> = pn_ui::text::latin::together(|| c.iter().map(|m| (m.id, crate::number::number(m), text_of(m).into())).collect());
                let mut t = texts.lock();
                for (id, at, x) in v {
                    t.insert(id, (at, x));
                }
            }
            *done.lock() += 1;
            waker.wake();
        };
        if many {
            sys::spawn("pounce.texts", sys::Qos::Utility, work);
        } else {
            work();
            self.texts_seen = *self.texts_done.lock();
        }
    }
    /// Changes when this list may come out differently: a list that does not depend on the disk or on search texts stays when they change.
    pub fn list_key(&self, p: &Project, bin: Id, search: &str) -> (u64, u64, u64) {
        let query = p.bins.iter().find(|b| b.id == bin).is_some_and(|b| !b.query.is_empty());
        let searching = !search.trim().is_empty() || query;
        let generators = if searching || bin == smart::GENERATORS { super::library::stamp() } else { 0 };
        (self.generation, if searching || bin == smart::OFFLINE { self.offline_gen } else { 0 }, if searching { self.texts_seen ^ generators } else { generators })
    }
    /// Matches of every smart bin of the project: on a thread, because each looks at every item.
    fn count_smart(&mut self, p: &ProjectRef, waker: &Waker) {
        let key = (self.generation, self.offline_gen, self.texts_seen);
        if self.asked == key || !p.bins.iter().any(|b| !b.query.is_empty()) {
            return;
        }
        self.asked = key;
        let (p, found, texts, waker) = (p.clone(), self.found.clone(), self.texts.clone(), waker.clone());
        let (used, offline, quiet) = (self.used.clone(), self.offline.clone(), self.quiet.clone());
        sys::spawn("pounce.smart", sys::Qos::Utility, move || {
            let names = query::bin_paths(&p);
            let queries: Vec<(Id, Query)> = p.bins.iter().filter(|b| !b.query.is_empty()).map(|b| (b.id, Query::parse(&b.query))).collect();
            let mut n: HashMap<Id, usize> = queries.iter().map(|q| (q.0, 0)).collect();
            let all: Vec<&Arc<MediaItem>> = p.media.values().filter(|m| !quiet.contains(&m.bin)).collect();
            let photos = pn_commands::tools::PhotoFacts::of(&p, queries.iter().map(|q| &q.1));
            for part in all.chunks(500) {
                let t = texts.lock();
                for m in part {
                    let a = Around {
                        used: used.get(&m.id).copied().unwrap_or(0) as usize,
                        bin: names.get(&m.bin).map_or("", String::as_str),
                        offline: offline.contains(&m.id) || m.offline,
                        text: t.get(&m.id).map(|x| &*x.1),
                        more: "",
                        ..photos.around(m.id)
                    };
                    for (id, q) in &queries {
                        if q.matches(m, &a) {
                            *n.entry(*id).or_default() += 1;
                        }
                    }
                }
            }
            let mut f = found.lock();
            if f.1 != n || f.0 != key {
                *f = (key, n);
                drop(f);
                waker.wake();
            }
        });
    }
    /// Items directly in a bin, or matching a smart one.
    pub fn count(&self, p: &Project, bin: Id) -> usize {
        if let Some(n) = self.numbers.get(&bin) {
            return *n;
        }
        // the number counted last stands until a newer one is there
        if let Some(n) = self.found.lock().1.get(&bin) {
            return *n;
        }
        self.number(p, bin)
    }
    fn number(&self, p: &Project, bin: Id) -> usize {
        match bin {
            smart::ALL => p.media.values().filter(|m| !self.gone.contains(&m.bin)).count(),
            smart::OFFLINE => self.offline.iter().filter(|i| p.media.get(i).is_some_and(|m| self.here(m))).count(),
            smart::UNUSED => p.media.values().filter(|m| self.here(m) && !self.used.contains_key(&m.id)).count(),
            smart::REJECTED => p.media.values().filter(|m| self.here(m) && m.rating < 0).count(),
            smart::UNSURE => p.media.values().filter(|m| self.here(m) && unsure(m)).count(),
            smart::TIMELINES => p.sequences.glances().filter(|q| !self.gone.contains(&q.bin)).count(),
            smart::GENERATORS => super::library::how_many(),
            smart::CAMERAS => self.cameras.len(),
            b if smart::is(b) => self.cameras.iter().find(|c| c.bin == b).map_or(0, |c| c.ids.len()),
            b => self.counts.get(&b).copied().unwrap_or(0) as usize,
        }
    }
    /// Takes part in searches and automatic bins.
    fn here(&self, m: &MediaItem) -> bool {
        !self.quiet.contains(&m.bin)
    }
    pub fn is_offline(&self, m: &MediaItem) -> bool {
        self.offline.contains(&m.id) || m.offline
    }
    pub fn used(&self, id: Id) -> u32 {
        self.used.get(&id).copied().unwrap_or(0)
    }
    /// Numbers of the automatic bins, for whoever else shows them.
    pub fn automatic(&self, p: &Project) -> HashMap<Id, usize> {
        let mut v: HashMap<Id, usize> = [smart::ALL, smart::UNUSED, smart::OFFLINE, smart::REJECTED, smart::UNSURE, smart::TIMELINES, smart::GENERATORS, smart::CAMERAS].into_iter().map(|b| (b, self.count(p, b))).collect();
        v.extend(self.cameras.iter().map(|c| (c.bin, c.ids.len())));
        v.extend(p.bins.iter().filter(|b| !b.query.is_empty()).map(|b| (b.id, self.count(p, b.id))));
        v
    }
    /// The same, made again only when something changed.
    pub fn automatic_seen(&self, p: &Project) -> Arc<HashMap<Id, usize>> {
        let key = (self.generation, self.offline_gen, self.found.lock().0);
        let mut c = self.auto.lock();
        if c.0 != key {
            *c = (key, Arc::new(self.automatic(p)));
        }
        c.1.clone()
    }
    /// Objects of a bin in order. A search looks everywhere except in the Trash.
    pub fn list(&self, p: &Project, bin: Id, search: &str, sort: &Sort) -> Vec<Obj> {
        let q = Query::parse(search);
        let user = p.bins.iter().find(|b| b.id == bin).filter(|b| !b.query.is_empty()).map(|b| Query::parse(&b.query));
        let camera: Option<BTreeSet<Id>> = self.cameras.iter().find(|c| c.bin == bin).map(|c| c.ids.iter().copied().collect());
        let texts = self.texts.lock();
        let names = query::bin_paths(p);
        let photos = pn_commands::tools::PhotoFacts::of(p, user.iter().chain([&q]));
        let hit = |q: &Query, m: &MediaItem| {
            let a = Around {
                used: self.used(m.id) as usize,
                bin: names.get(&m.bin).map_or("", String::as_str),
                offline: self.is_offline(m),
                text: texts.get(&m.id).map(|x| &*x.1),
                more: "",
                ..photos.around(m.id)
            };
            q.matches(m, &a)
        };
        let mut out = vec![];
        let searching = !q.is_empty();
        if !searching && (bin == 0 || !smart::is(bin)) && user.is_none() {
            out.extend(pn_engine::files::bins_in(p, bin, false).into_iter().map(|b| Obj::Bin(b.id)));
        }
        let mut v: Vec<(Obj, Vec<Key>)> = vec![];
        let keys = |f: &dyn Fn(&str) -> Key| sort.iter().map(|x| f(&x.0)).collect::<Vec<_>>();
        for m in p.media.values() {
            let place = if searching {
                self.here(m)
            } else if let Some(u) = &user {
                self.here(m) && hit(u, m)
            } else if let Some(c) = &camera {
                c.contains(&m.id)
            } else {
                match bin {
                    smart::ALL => !self.gone.contains(&m.bin),
                    smart::UNUSED => self.here(m) && !self.used.contains_key(&m.id),
                    smart::OFFLINE => self.here(m) && self.is_offline(m),
                    smart::REJECTED => self.here(m) && m.rating < 0,
                    smart::UNSURE => self.here(m) && unsure(m),
                    smart::ROOT | smart::CAMERAS | smart::TIMELINES | smart::GENERATORS => false,
                    b => m.bin == b,
                }
            };
            if place && (!searching || hit(&q, m)) {
                v.push((Obj::Media(m.id), keys(&|c| self.key(m, c))));
            }
        }
        let timelines = searching || bin == smart::TIMELINES || (!smart::is(bin) && user.is_none());
        for t in p.sequences.glances().filter(|_| timelines) {
            let place = if searching { !t.off && !self.quiet.contains(&t.bin) } else { bin == smart::TIMELINES && !self.gone.contains(&t.bin) || t.bin == bin };
            if place && (!searching || q.matches_name(&t.name, &super::find::words_of(&[&t.name]))) {
                v.push((Obj::Timeline(t.id), keys(&|c| seq_key(&t, c))));
            }
        }
        // (they are not of this project: in the bins that one makes there are none)
        if bin == smart::GENERATORS && !searching || searching && !q.matches_name("", "") {
            for (n, (o, words)) in super::library::generators().into_iter().enumerate() {
                let name = super::apply::shown(&o);
                if !searching || q.matches_name(&name, &words) {
                    v.push((o, keys(&|c| generator_key(&name, n, c))));
                }
            }
        }
        v.sort_by(|a, b| {
            for (i, (_, desc)) in sort.iter().enumerate() {
                let o = a.1[i].cmp(&b.1[i], *desc);
                if o != Ordering::Equal {
                    return o;
                }
            }
            Ordering::Equal
        });
        out.extend(v.into_iter().map(|x| x.0));
        out
    }
    fn key(&self, m: &MediaItem, col: &str) -> Key {
        let v = m.info.video.first();
        let meta = |k: &str| m.info.meta.get(k).map(String::as_str).unwrap_or("");
        match col {
            "name" => Key::Text(m.name.clone()),
            "dur" => Key::Num(m.info.duration.secs()),
            "rate" => v.map_or(Key::None, |v| Key::Num(v.rate.fps())),
            "res" => v.map_or(Key::None, |v| Key::Num(v.width as f64 * v.height as f64)),
            "codec" => Key::Text(codec_of(m)),
            "camera" => Key::Text(m.info.camera().into()),
            "space" => v.map_or(Key::None, |_| Key::Text(m.color_space().into())),
            "used" => Key::Num(self.used(m.id) as f64),
            "rating" => Key::Num(m.rating as f64),
            "label" => Key::Num(m.label as u8 as f64),
            "date" => Key::Text(date_of(m)),
            "reel" => Key::Text(m.info.reel.clone()),
            "tc" => m.info.start_tc.map_or(Key::None, |t| Key::Num(t as f64)),
            "iso" => meta("iso").parse().map_or(Key::None, Key::Num),
            "lens" => Key::Text(meta("lens").into()),
            "audio" => Key::Num(m.info.audio.iter().map(|a| a.channels).sum::<u32>() as f64),
            "size" => Key::Num(m.info.file_size as f64),
            "notes" => Key::Text(m.notes.clone()),
            "keys" => Key::Text(m.keywords.join(" ")),
            "scene" | "shot" | "take" => Key::Text(m.field(col).into()),
            "flags" => m.flags.first().map_or(Key::None, |f| Key::Num(*f as u8 as f64)),
            "path" => Key::Text(m.path.clone()),
            "kind" => Key::Num(kind_rank(m)),
            "manual" => Key::Num(m.place()),
            _ => Key::None,
        }
    }
}
fn kind_rank(m: &MediaItem) -> f64 {
    if m.info.is_still() { 1.0 } else if m.info.has_video() { 0.0 } else { 2.0 }
}
fn seq_key(t: &pn_model::timelines::Glance, col: &str) -> Key {
    match col {
        "name" => Key::Text(t.name.clone()),
        "dur" => Key::Num(t.duration.secs()),
        "rate" => Key::Num(t.rate.fps()),
        "res" => Key::Num(t.width as f64 * t.height as f64),
        "kind" => Key::Num(-1.0),
        "manual" => Key::Num(t.id as f64),
        _ => Key::None,
    }
}
fn generator_key(name: &str, n: usize, col: &str) -> Key {
    match col {
        "name" => Key::Text(name.into()),
        "dur" => Key::Num(super::library::LENGTH.secs()),
        "kind" => Key::Num(3.0),
        "manual" => Key::Num(n as f64),
        _ => Key::None,
    }
}
fn text_of(m: &MediaItem) -> String {
    let mut t = String::new();
    let k = m.keywords.join(" ");
    for x in [m.name.as_str(), &m.notes, &k] {
        if !x.is_ascii() {
            t.push_str(&super::find::words_of(&[x]));
        }
    }
    query::text_with(m, &t)
}
/// The input colour space is a guess that should be looked at.
pub fn unsure(m: &MediaItem) -> bool {
    m.info.has_video() && m.color_space_override.is_empty() && m.info.color_confidence < 0.6 && !m.info.is_still()
}
/// Recording date, "2026-09-03 06:00".
pub fn date_of(m: &MediaItem) -> String {
    let meta = |k: &str| m.info.meta.get(k).map(String::as_str).filter(|s| !s.is_empty());
    let d = meta("date").or(meta("creation_time")).unwrap_or("");
    let d = d.replace('T', " ");
    d.chars().take(16).collect()
}
pub fn codec_of(m: &MediaItem) -> String {
    match m.info.video.first() {
        Some(v) => codec_name(&v.codec),
        None => m.info.audio.first().map_or(String::new(), |a| codec_name(&a.codec)),
    }
}
/// "prores_422_hq" → "422 HQ".
pub fn codec_name(id: &str) -> String {
    match id {
        "prores_422_proxy" => "422 Proxy".into(),
        "prores_422_lt" => "422 LT".into(),
        "prores_422" => "422".into(),
        "prores_422_hq" => "422 HQ".into(),
        "prores_4444" => "4444".into(),
        "prores_4444_xq" => "4444 XQ".into(),
        "prores_raw" => "ProRes RAW".into(),
        "cinemadng" => "CinemaDNG".into(),
        "prores_raw_hq" => "ProRes RAW HQ".into(),
        "h264" => "H.264".into(),
        "hevc" => "HEVC".into(),
        "pcm" => "PCM".into(),
        "aac" => "AAC".into(),
        "image" => "".into(),
        c => pn_media::adapters::slot(c).map_or_else(|| c.to_uppercase(), |s| s.name.into()),
    }
}
#[derive(Clone, Debug, PartialEq)]
enum Key {
    Text(String),
    Num(f64),
    None,
}
impl Key {
    /// What has no value comes last in both directions.
    fn cmp(&self, o: &Key, desc: bool) -> Ordering {
        let turn = |o: Ordering| if desc { o.reverse() } else { o };
        match (self, o) {
            (Key::Text(a), Key::Text(b)) => match (a.is_empty(), b.is_empty()) {
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                _ => turn(natural_cmp(a, b)),
            },
            (Key::Num(a), Key::Num(b)) => turn(a.total_cmp(b)),
            (Key::None, Key::None) => Ordering::Equal,
            (Key::None, _) => Ordering::Greater,
            (_, Key::None) => Ordering::Less,
            (Key::Num(_), Key::Text(_)) => Ordering::Less,
            (Key::Text(_), Key::Num(_)) => Ordering::Greater,
        }
    }
}
/// Name of any bin, also of those that are not in the project.
pub fn bin_name(p: &Project, cat: Option<&Catalog>, id: Id) -> String {
    match id {
        0 => tr("browser.main_bin").text.into(),
        smart::ROOT => tr("browser.smart").text.into(),
        smart::ALL => tr("browser.all_media").text.into(),
        smart::UNUSED => tr("browser.unused").text.into(),
        smart::OFFLINE => tr("browser.offline").text.into(),
        smart::REJECTED => tr("browser.rejected").text.into(),
        smart::UNSURE => tr("browser.unsure").text.into(),
        smart::CAMERAS => tr("browser.cameras").text.into(),
        smart::TIMELINES => tr("browser.timelines").text.into(),
        smart::GENERATORS => tr("browser.generators").text.into(),
        id if smart::is(id) => match cat.and_then(|c| c.cameras.iter().find(|c| c.bin == id)) {
            Some(c) => c.name(),
            None => p.media.values().filter_map(|m| CameraKey::of(m)).find(|k| camera_bin(k) == id).map_or(String::new(), |k| camera_name(&k)),
        },
        id => match p.bins.iter().find(|b| b.id == id) {
            Some(b) if b.trash => tr("browser.trash").text.into(),
            Some(b) => b.name.clone(),
            None => String::new(),
        },
    }
}
