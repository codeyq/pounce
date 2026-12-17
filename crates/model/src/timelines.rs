//! The timelines of a project (core-scale, "lazy timeline loading"). A timeline that is not open when a file is opened is read from the file when it is first
//! used: whatever asks for it (`get`, `values`, `iter`, a change, a comparison, a file that is written of it as values) gets it read then, in the way the
//! rest of its file was read. Until then it is the text that its file has, which a file of this version writes again as it is (`write`).
//!
//! Only a file that this version wrote last is read so (`older::writer`, the version and minor of now, no fence): its timelines are as this version leaves
//! them, so that reading one later finds nothing to put right, and its text is what writing it would give. Every other file is read whole, as before.
//! Every state of a project that has a timeline that is not read yet shares it: once read, it is read in all of them, and is one object there (`Arc::ptr_eq`).
//! What looks at the timelines that are read only (`loaded`) leaves the others as their file has them.
use crate::model::SequenceRef;
use pn_base::Id;
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

mod glance;
pub use glance::{ClipUse, Counts, Glance};
pub(crate) use glance::{Light, any_text};

/// Every timeline of a project by its id.
#[derive(Clone, Default)]
pub struct Timelines(BTreeMap<Id, TimelineSlot>);

#[derive(Clone)]
enum TimelineSlot {
    Here(SequenceRef),
    Later(Arc<Later>),
}

/// A timeline that is not read yet: its text in its file, and what it is once it is read.
pub struct Later {
    text: Arc<String>,
    at: Range<usize>,
    how: Arc<How>,
    read: OnceLock<SequenceRef>,
    /// What was found of its text: shared with its copies (`detached`, `frozen`), whose text is the same.
    known: Arc<Known>,
    /// Read for itself, not for a check of its file (`detached`): counted.
    counted: bool,
    /// Which of `ASKED` its text has: an edit asks for them in every timeline (`having`), and the text does not change.
    asked: u8,
}
/// What is found of the text of a timeline that is not read, once.
#[derive(Default)]
struct Known {
    /// What it is at a glance, of its text (`Glance`).
    light: OnceLock<Light>,
    /// The places that it names (`places::list`), as they are named where its file is now (`places::Settling`).
    places: OnceLock<Vec<(crate::places::Place, String)>>,
    /// Whether its text has each word that was looked for in it (`having`): the same words are looked for at every edit.
    words: parking_lot::Mutex<Vec<(Box<str>, bool)>>,
    /// The whole numbers of its text, in their order (`numbers`).
    numbers: OnceLock<Vec<u64>>,
    /// How it is written now (`writes`).
    writes: OnceLock<Writes>,
    /// Of what its text is (`mark`).
    mark: OnceLock<u64>,
    /// Of what it is read (`said`).
    said: OnceLock<u64>,
}
/// How a timeline that is not read is written, where its file is now: what it is read is what it is written (core-scale, "nothing a person does loses
/// or changes a timeline not read").
enum Writes {
    /// As its file has it: what it names is named so where the file is now.
    Same,
    /// Its text with the places that are named otherwise where the file is now (a folder moved or copied, a rule of this Mac: `places::settle`) as
    /// they are named read, and nothing else changed.
    Moved(Box<str>),
    /// That cannot be told of its text: it is read to be written.
    Read,
}
/// What edits look for in the timelines that are not read yet (`having`): nested timelines and compounds after every edit, albums, gapless storylines.
const ASKED: [&str; 4] = ["\"sequence\": ", "\"comp\": ", "\"album\": true", "\"gapless\": true"];
fn asked_of(text: &str) -> u8 {
    static FINDERS: OnceLock<Vec<memchr::memmem::Finder<'static>>> = OnceLock::new();
    let f = FINDERS.get_or_init(|| ASKED.iter().map(|w| memchr::memmem::Finder::new(w.as_bytes())).collect());
    f.iter().enumerate().fold(0, |m, (k, f)| m | (f.find(text.as_bytes()).is_some() as u8) << k)
}
/// How the timelines of a file are read: as the rest of it was (`load::later`).
pub struct How {
    /// A version that knows what the twins say wrote it (`twin::read`).
    pub(crate) known: bool,
    /// Where its places are now (`places::Settling`).
    pub(crate) places: crate::places::Settling,
}

static READ: AtomicUsize = AtomicUsize::new(0);
/// How many timelines were read when they were first used, since this program began: for tests and measures.
pub fn read_later() -> usize {
    READ.load(Ordering::Relaxed)
}

impl Later {
    pub(crate) fn new(text: Arc<String>, at: Range<usize>, how: Arc<How>) -> Later {
        let asked = asked_of(&text[at.clone()]);
        Later { text, at, how, read: OnceLock::new(), known: Default::default(), counted: true, asked }
    }
    /// Another one of the same text, not read, that knows what this one found of it.
    fn copy(&self, counted: bool) -> Later {
        Later { text: self.text.clone(), at: self.at.clone(), how: self.how.clone(), read: OnceLock::new(), known: self.known.clone(), counted, asked: self.asked }
    }
    /// What it is at a glance, of its text: read once (a text that is not as this version writes it is read apart for it).
    fn light(&self) -> &Light {
        self.known.light.get_or_init(|| Light::of_text(self.text()).unwrap_or_else(|| Light::of(&crate::load::later(self.text(), &self.how))))
    }
    /// Its text in its file.
    fn text(&self) -> &str {
        &self.text[self.at.clone()]
    }
    /// Every whole number that its text has, also within texts ("media:12"): what it can name by an id. Read once.
    fn numbers(&self) -> &[u64] {
        self.known.numbers.get_or_init(|| {
            let b = self.text().as_bytes();
            let mut out = vec![];
            let mut i = 0;
            while i < b.len() {
                if !b[i].is_ascii_digit() {
                    i += 1;
                    continue;
                }
                let from = i;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1
                }
                // (a part of a number with a point or an exponent is no id)
                let float = from > 0 && b[from - 1] == b'.' || b.get(i).is_some_and(|c| matches!(c, b'.' | b'e' | b'E'));
                if !float && let Ok(n) = self.text()[from..i].parse::<u64>() {
                    out.push(n)
                }
            }
            out.sort_unstable();
            out.dedup();
            out
        })
    }
    /// Its text has `word`: the words that every edit asks for were found once when it was read in; others are looked for once and kept.
    fn has(&self, word: &str) -> bool {
        if let Some(k) = ASKED.iter().position(|w| *w == word) {
            return self.asked & (1 << k) != 0;
        }
        let mut known = self.known.words.lock();
        if let Some(x) = known.iter().find(|x| &*x.0 == word) {
            return x.1;
        }
        let yes = memchr::memmem::find(self.text().as_bytes(), word.as_bytes()).is_some();
        known.push((word.into(), yes));
        yes
    }
    /// The places that it names: none where its text has nothing that can be one, else of it read apart, once (`places::may_name`).
    fn places(&self) -> &[(crate::places::Place, String)] {
        self.known.places.get_or_init(|| match crate::places::may_name(self.text()) {
            true => crate::places::of_timeline(&crate::load::later(self.text(), &self.how)),
            false => vec![],
        })
    }
    /// How it is written where its file is now, once. Read, what it names is settled there (`places::Settling`): a place that is named otherwise then
    /// is named so in its text, where each time that its text has that name is one of its places; else it is read to be written.
    fn writes(&self) -> &Writes {
        self.known.writes.get_or_init(|| {
            let text = self.text();
            if !crate::places::may_name(text) || self.how.places.keeps(text) {
                return Writes::Same;
            }
            // (its places as its text has them, and read: in the same order, the same places)
            let mut s = crate::load::later_as_written(text, &self.how);
            let was = crate::places::of_timeline(&s);
            self.how.places.timeline(&mut s);
            let now = crate::places::of_timeline(&s);
            let _ = self.known.places.set(now.clone());
            if was.len() != now.len() {
                return Writes::Read;
            }
            let mut to: BTreeMap<&str, (&str, usize)> = BTreeMap::new();
            for ((_, a), (_, b)) in was.iter().zip(&now) {
                let e = to.entry(a).or_insert((b, 0));
                if e.0 != b {
                    return Writes::Read;
                }
                e.1 += 1;
            }
            to.retain(|a, (b, _)| a != b);
            if to.is_empty() {
                return Writes::Same;
            }
            // every time that its text has the name as a text is a place of it
            let mut at: Vec<(usize, usize, String)> = vec![];
            for (a, (b, n)) in &to {
                let (Ok(qa), Ok(qb)) = (serde_json::to_string(a), serde_json::to_string(b)) else { return Writes::Read };
                let found: Vec<usize> = memchr::memmem::find_iter(text.as_bytes(), qa.as_bytes()).collect();
                if found.len() != *n {
                    return Writes::Read;
                }
                at.extend(found.into_iter().map(|i| (i, qa.len(), qb.clone())));
            }
            at.sort_by_key(|x| x.0);
            if at.windows(2).any(|w| w[0].0 + w[0].1 > w[1].0) {
                return Writes::Read;
            }
            let mut out = String::with_capacity(text.len() + 64 * at.len());
            let mut from = 0;
            for (i, len, b) in &at {
                out.push_str(&text[from..*i]);
                out.push_str(b);
                from = i + len;
            }
            out.push_str(&text[from..]);
            Writes::Moved(out.into())
        })
    }
    /// Its text as it is written where its file is now (`writes`).
    fn written(&self) -> &str {
        match self.writes() {
            Writes::Moved(t) => t,
            Writes::Same | Writes::Read => self.text(),
        }
    }
    /// It can be written as its text (`writes`), without being read.
    fn writable(&self) -> bool {
        !matches!(self.writes(), Writes::Read)
    }
    /// The places that a file written at `base` notes of it (`places::note`): what its file noted of them, when it lies where it lay and nothing that
    /// it names is named otherwise now; else the places that it names (`places`).
    fn noted_at(&self, base: &std::path::Path) -> Vec<(crate::places::Place, String)> {
        let (from, noted) = self.how.places.noted();
        if from == Some(base) && self.how.places.keeps(self.text()) {
            return noted.filter(|n| serde_json::to_string(n).is_ok_and(|q| self.text().contains(&q))).map(|n| (crate::places::Place::Lut, n.clone())).collect();
        }
        self.places().to_vec()
    }
    fn get(&self) -> &SequenceRef {
        self.read.get_or_init(|| {
            if self.counted {
                READ.fetch_add(1, Ordering::Relaxed);
                trace();
            }
            crate::load::later(self.text(), &self.how)
        })
    }
}
/// `POUNCE_LATER_TRACE`: where a timeline is read from, once a place.
fn traced() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("POUNCE_LATER_TRACE").is_some())
}
fn trace() {
    if traced() {
        static SEEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(vec![]);
        let b = std::backtrace::Backtrace::force_capture().to_string();
        let at: Vec<&str> = b.lines().filter(|l| (l.contains("pn_") || l.contains("pounce::")) && !l.contains("timelines::") && !l.contains("std::") && !l.contains("core::")).take(6).collect();
        let at = format!("{} ({})", at.join(" | "), std::thread::current().name().unwrap_or("?"));
        let mut s = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        if !s.contains(&at) {
            eprintln!("timeline read later: {at}");
            s.push(at)
        }
    }
}
impl TimelineSlot {
    fn get(&self) -> &SequenceRef {
        match self {
            TimelineSlot::Here(s) => s,
            TimelineSlot::Later(l) => l.get(),
        }
    }
    /// Read already, without being made to be.
    fn read(&self) -> Option<&SequenceRef> {
        match self {
            TimelineSlot::Here(s) => Some(s),
            TimelineSlot::Later(l) => l.read.get(),
        }
    }
    fn here(&mut self) -> &mut SequenceRef {
        if let TimelineSlot::Later(l) = self {
            *self = TimelineSlot::Here(l.get().clone())
        }
        match self {
            TimelineSlot::Here(s) => s,
            TimelineSlot::Later(_) => unreachable!(),
        }
    }
    fn glance(&self) -> Glance {
        match (self, self.read()) {
            (_, Some(s)) => Glance::of(s),
            (TimelineSlot::Later(l), None) => l.light().glance.clone(),
            (TimelineSlot::Here(s), None) => Glance::of(s),
        }
    }
    /// `Timelines::same`.
    fn same(&self, o: &TimelineSlot) -> bool {
        match (self, o) {
            (TimelineSlot::Later(a), TimelineSlot::Later(b)) if Arc::ptr_eq(a, b) || Arc::ptr_eq(&a.known, &b.known) => true,
            _ => matches!((self.read(), o.read()), (Some(a), Some(b)) if Arc::ptr_eq(a, b)),
        }
    }
    fn take(self) -> SequenceRef {
        match self {
            TimelineSlot::Here(s) => s,
            TimelineSlot::Later(l) => l.get().clone(),
        }
    }
}

impl Timelines {
    pub fn new() -> Timelines {
        Timelines::default()
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn contains_key(&self, id: &Id) -> bool {
        self.0.contains_key(id)
    }
    pub fn keys(&self) -> impl DoubleEndedIterator<Item = &Id> + Clone + '_ {
        let b = blind();
        self.0.iter().filter(move |(_, s)| !b || s.read().is_some()).map(|(k, _)| k)
    }
    /// Every id, also while a file is opened (`opening`).
    pub fn all_keys(&self) -> impl DoubleEndedIterator<Item = &Id> + Clone + '_ {
        self.0.keys()
    }
    pub fn into_keys(self) -> impl DoubleEndedIterator<Item = Id> + ExactSizeIterator {
        self.0.into_keys()
    }
    pub fn get(&self, id: &Id) -> Option<&SequenceRef> {
        self.0.get(id).map(TimelineSlot::get)
    }
    pub fn get_mut(&mut self, id: &Id) -> Option<&mut SequenceRef> {
        self.0.get_mut(id).map(TimelineSlot::here)
    }
    pub fn insert(&mut self, id: Id, s: SequenceRef) -> Option<SequenceRef> {
        self.0.insert(id, TimelineSlot::Here(s)).map(TimelineSlot::take)
    }
    pub fn remove(&mut self, id: &Id) -> Option<SequenceRef> {
        self.0.remove(id).map(TimelineSlot::take)
    }
    /// Takes one away without reading it: one that is not read goes as its file has it. Whether it was there.
    pub fn forget(&mut self, id: &Id) -> bool {
        self.0.remove(id).is_some()
    }
    pub fn clear(&mut self) {
        self.0.clear()
    }
    #[track_caller]
    pub fn values(&self) -> impl DoubleEndedIterator<Item = &SequenceRef> + Clone + '_ {
        self.iter().map(|(_, s)| s)
    }
    #[track_caller]
    pub fn values_mut(&mut self) -> impl DoubleEndedIterator<Item = &mut SequenceRef> + '_ {
        self.iter_mut().map(|(_, s)| s)
    }
    #[track_caller]
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (&Id, &SequenceRef)> + Clone + '_ {
        let b = blind();
        self.all(b);
        self.0.iter().filter(move |(_, s)| !b || s.read().is_some()).map(|(k, s)| (k, s.get()))
    }
    #[track_caller]
    pub fn iter_mut(&mut self) -> impl DoubleEndedIterator<Item = (&Id, &mut SequenceRef)> + '_ {
        let b = blind();
        self.all(b);
        self.0.iter_mut().filter(move |(_, s)| !b || s.read().is_some()).map(|(k, s)| (k, s.here()))
    }
    #[track_caller]
    pub fn into_values(self) -> impl DoubleEndedIterator<Item = SequenceRef> + ExactSizeIterator {
        self.all(false);
        self.0.into_values().map(TimelineSlot::take)
    }
    #[track_caller]
    pub fn first_key_value(&self) -> Option<(&Id, &SequenceRef)> {
        self.iter().next()
    }
    #[track_caller]
    pub fn last_key_value(&self) -> Option<(&Id, &SequenceRef)> {
        self.iter().next_back()
    }
    #[track_caller]
    pub fn retain(&mut self, mut f: impl FnMut(&Id, &mut SequenceRef) -> bool) {
        let b = blind();
        self.all(b);
        self.0.retain(|k, s| b && s.read().is_none() || f(k, s.here()))
    }
    pub fn entry(&mut self, id: Id) -> Entry<'_> {
        Entry { map: self, id }
    }

    /// `POUNCE_LATER_TRACE`: a place that goes through all timelines while some are not read, once.
    #[track_caller]
    fn all(&self, blind: bool) {
        if (!blind || diagnose() && !BLIND.get()) && traced() && self.0.values().any(|s| s.read().is_none()) {
            let at = std::panic::Location::caller().to_string();
            static SEEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(vec![]);
            let mut s = SEEN.lock().unwrap_or_else(|e| e.into_inner());
            if !s.contains(&at) {
                let b = std::backtrace::Backtrace::force_capture().to_string();
                let by: Vec<&str> = b.lines().filter(|l| l.contains("pn_") && !l.contains("timelines::")).take(5).map(str::trim).collect();
                eprintln!("all timelines at {at} | {}", by.join(" < "));
                s.push(at)
            }
        }
    }

    // ------------------------------------------------------------------ what is read already
    /// The timelines that are read, without reading another one: for what concerns only what was changed or looked at since the file was read (a
    /// timeline that is not read is as its file has it, and was whole there).
    pub fn loaded(&self) -> impl DoubleEndedIterator<Item = (&Id, &SequenceRef)> + Clone + '_ {
        self.0.iter().filter_map(|(k, s)| Some((k, s.read()?)))
    }
    /// The same to be changed.
    pub fn loaded_mut(&mut self) -> impl DoubleEndedIterator<Item = (&Id, &mut SequenceRef)> + '_ {
        self.0.iter_mut().filter(|(_, s)| s.read().is_some()).map(|(k, s)| (k, s.here()))
    }
    /// Those that are not the same objects in `before` (`same`): changed or new since then. What neither has read is the same, and is not read for it.
    pub fn changed<'a>(&'a self, before: &'a Timelines) -> impl Iterator<Item = &'a SequenceRef> + 'a {
        self.0.keys().filter(move |k| !self.same(k, before)).filter_map(move |k| self.get(k))
    }
    /// The same of those that `may` be wanted at a glance: one that is not read is read for it only so (a timeline that went, as an album).
    pub fn changed_where<'a>(&'a self, before: &'a Timelines, may: impl Fn(&Glance) -> bool + 'a) -> impl Iterator<Item = &'a SequenceRef> + 'a {
        self.0.iter().filter(move |(k, _)| !self.same(k, before)).filter(move |(_, s)| match s {
            TimelineSlot::Later(l) if l.read.get().is_none() => may(&l.light().glance),
            _ => true,
        }).map(|(_, s)| s.get())
    }
    /// The ids of those that are another object than in `o`, or that it does not have, without reading any: one that is not read is the same only where both
    /// have it from the same file as it was opened (who is told that a timeline is another one now need not know what it has).
    pub fn others<'a>(&'a self, o: &'a Timelines) -> impl Iterator<Item = &'a Id> + 'a {
        self.0.iter().filter(move |(k, s)| o.0.get(k).is_none_or(|x| !s.same(x))).map(|(k, _)| k)
    }
    /// Takes in those of `o`, each in the place of the one of its id, as it is (read or not).
    pub fn put_all(&mut self, o: &Timelines) {
        self.0.extend(o.0.iter().map(|(k, s)| (*k, s.clone())))
    }
    /// How many tracks, clips, effects and nodes of grades each has, in the order of their ids; of one that is not read it is counted in its text.
    pub fn counts(&self) -> impl Iterator<Item = Counts> + '_ {
        self.0.values().map(|s| match (s, s.read()) {
            (TimelineSlot::Later(l), None) => Counts::of_text(l.text()).unwrap_or_else(|| Counts::of(&crate::load::later(l.text(), &l.how))),
            _ => Counts::of(s.get()),
        })
    }
    /// The pairs of the same id that are not the same objects (`same`), of those that both have: what an edit changed.
    pub fn differ<'a>(&'a self, o: &'a Timelines) -> impl Iterator<Item = ((&'a Id, &'a SequenceRef), &'a SequenceRef)> + 'a {
        self.0.keys().filter(move |k| o.0.contains_key(k) && !self.same(k, o)).filter_map(move |k| Some(((k, self.get(k)?), o.get(k)?)))
    }
    /// The same with their ids.
    pub fn changed_pairs<'a>(&'a self, before: &'a Timelines) -> impl Iterator<Item = (&'a Id, &'a SequenceRef)> + 'a {
        self.0.keys().filter(move |k| !self.same(k, before)).filter_map(move |k| Some((k, self.get(k)?)))
    }
    /// The same with their ids, of those that are not read only those whose text has one of `words`, which are read for it (the same film opened again is made
    /// of other objects throughout).
    pub fn changed_having<'a>(&'a self, before: &'a Timelines, words: &'a [&'a str]) -> impl Iterator<Item = (&'a Id, &'a SequenceRef)> + 'a {
        self.0.iter().filter(move |(k, _)| !self.same(k, before)).filter(move |(_, s)| match s {
            TimelineSlot::Later(l) if l.read.get().is_none() => words.iter().any(|w| l.has(w)),
            _ => true,
        }).map(|(k, s)| (k, s.get()))
    }
    /// Those that are read, and of those that are not those whose text has one of `words` (as this version writes it: `"album": true`), which are read
    /// for it: what is looked for in all timelines by something that only some have.
    pub fn having<'a>(&'a self, words: &'a [&'a str]) -> impl Iterator<Item = &'a SequenceRef> + 'a {
        self.0.values().filter(move |s| match s {
            TimelineSlot::Later(l) if l.read.get().is_none() => words.iter().any(|w| l.has(w)),
            _ => true,
        }).map(TimelineSlot::get)
    }
    /// Those that may have a thing of this id (a clip, a track, a marker) or name it: those that are read, and of the others those whose text has it,
    /// which are read for it.
    pub fn having_id(&self, id: Id) -> impl Iterator<Item = &SequenceRef> + '_ {
        self.having_ids(vec![id])
    }
    /// The same of any of these.
    pub fn having_ids(&self, mut ids: Vec<Id>) -> impl Iterator<Item = &SequenceRef> + '_ {
        ids.sort_unstable();
        self.0.values().filter(move |s| match s {
            TimelineSlot::Later(l) if l.read.get().is_none() => {
                let n = l.numbers();
                ids.iter().any(|i| n.binary_search(i).is_ok())
            }
            _ => true,
        }).map(TimelineSlot::get)
    }
    /// Of those that are not read those whose text has one of `words` and one of these numbers, which are read for it.
    pub(crate) fn unread_with(&self, words: &[&str], ids: &[Id]) -> Vec<&SequenceRef> {
        let of = self.0.values().filter(|s| matches!(s, TimelineSlot::Later(l) if l.read.get().is_none() && words.iter().any(|w| l.has(w)) && ids.iter().any(|i| l.numbers().binary_search(i).is_ok())));
        of.collect::<Vec<_>>().into_iter().map(TimelineSlot::get).collect()
    }
    /// Those that are read, and of the others those whose text has a member `key` of this id (as this version writes it: `"group": 12`), which are
    /// read for it: what looks for whatever names one thing by its id in a field of that name (a clip that shows a timeline, one of a grade group).
    pub fn naming(&self, key: &str, id: Id) -> impl Iterator<Item = &SequenceRef> + '_ {
        let words = [format!("\"{key}\": {id},"), format!("\"{key}\": {id}\n")];
        self.0.values().filter(move |s| match s {
            TimelineSlot::Later(l) if l.read.get().is_none() => words.iter().any(|w| l.has(w)),
            _ => true,
        }).map(TimelineSlot::get)
    }
    /// Those that are read, and of the others those that `may` be wanted at a glance and have a clip that uses a medium that `media` wants (its own, its
    /// takes, the pictures of its transitions, effects and grades: `Glance`), which are read for it: what looks for the clips of some media. (What
    /// compositions load is not seen so.)
    pub fn using<'a>(&'a self, may: impl Fn(&Glance) -> bool + 'a, media: impl Fn(Id) -> bool + 'a) -> impl Iterator<Item = &'a SequenceRef> + 'a {
        self.0.values().filter(move |s| match s {
            TimelineSlot::Later(l) if l.read.get().is_none() => {
                let l = l.light();
                may(&l.glance) && l.clips.iter().any(|u| u.all.iter().any(|m| media(*m)))
            }
            _ => true,
        }).map(TimelineSlot::get)
    }
    /// Those that are read, and of the others those with a clip of `media` (its own medium) that `may` be wanted by where it uses the medium to and
    /// whether it lies on a track of pictures (`Clip::source_range`, at a glance), which are read for it.
    pub fn using_to<'a>(&'a self, media: Id, may: impl Fn(pn_base::Time, bool) -> bool + 'a) -> impl Iterator<Item = &'a SequenceRef> + 'a {
        self.0.values().filter(move |s| match s {
            TimelineSlot::Later(l) if l.read.get().is_none() => l.light().clips.iter().any(|u| u.media == media && may(u.until, u.picture)),
            _ => true,
        }).map(TimelineSlot::get)
    }
    /// Those that are read, and of the others those with a clip that shows one of `timelines` (a compound or a multicam clip, at a glance), which are
    /// read for it. (What compositions load is not seen so.)
    pub fn showing<'a>(&'a self, timelines: &'a [Id]) -> impl Iterator<Item = &'a SequenceRef> + 'a {
        self.0.values().filter(move |s| match s {
            // (one whose text names no timeline shows none: what every edit asks of it was found when it was read in)
            TimelineSlot::Later(l) if l.read.get().is_none() => l.has(ASKED[0]) && l.light().clips.iter().any(|u| u.nests != 0 && timelines.contains(&u.nests)),
            _ => true,
        }).map(TimelineSlot::get)
    }
    /// The clips on the tracks of pictures of every timeline that show a medium, with their medium: the clip of one that is read (`Some`); of one that
    /// is not, as it is at a glance (`None`: it reads its medium as the medium says), without reading it. One that is not read and has a clip that may
    /// read its medium otherwise (`Clip::input`) is read for it.
    pub fn pictures(&self, f: &mut dyn FnMut(Id, Option<&crate::model::Clip>)) {
        for s in self.0.values() {
            let seen = match s {
                TimelineSlot::Later(l) if l.read.get().is_none() => Some(l.light()).filter(|l| !l.clips.iter().any(|u| u.picture && u.own_reading)),
                _ => None,
            };
            match seen {
                Some(l) => l.clips.iter().filter(|u| u.picture && u.media != 0).for_each(|u| f(u.media, None)),
                None => s.get().video.iter().flat_map(|t| &t.clips).filter(|c| c.media != 0).for_each(|c| f(c.media, Some(c))),
            }
        }
    }
    /// One of those that are not read has one of these words in its text.
    pub fn unread_have(&self, words: &[&str]) -> bool {
        self.0.values().any(|s| matches!(s, TimelineSlot::Later(l) if l.read.get().is_none() && words.iter().any(|w| l.has(w))))
    }
    /// Keeps those of the ids that `f` keeps, read or not; none is read for it.
    pub fn retain_ids(&mut self, mut f: impl FnMut(&Id) -> bool) {
        self.0.retain(|k, _| f(k))
    }
    /// The LUT files that those that are not read name (`places`), without reading them: of nodes, effects and grades, also of their other versions.
    pub fn unread_lut_files(&self) -> impl Iterator<Item = &str> + '_ {
        self.unread_places().filter(|x| x.0 == crate::places::Place::Lut).map(|x| x.1.as_str())
    }
    /// The albums of photos; those that are not albums are not read for it.
    pub fn albums(&self) -> impl Iterator<Item = &SequenceRef> + '_ {
        self.having(&["\"album\": true"]).filter(|q| q.album)
    }
    /// Those that are read, and of the others those that `may` be wanted by what they are at a glance and by what their text has (`has`), which are
    /// read for it: what looks for something that a glance cannot tell.
    pub fn read_where<'a>(&'a self, may: impl Fn(&Glance, &dyn Fn(&str) -> bool) -> bool + 'a) -> impl Iterator<Item = &'a SequenceRef> + 'a {
        self.0.values().filter(move |s| match s {
            TimelineSlot::Later(l) if l.read.get().is_none() => may(&l.light().glance, &|w| l.has(w)),
            _ => true,
        }).map(TimelineSlot::get)
    }
    /// All of them, those that are read first: what looks for one that is so reads the others only as far as it has to.
    pub fn read_first(&self) -> impl Iterator<Item = &SequenceRef> + '_ {
        let read = self.0.values().filter_map(TimelineSlot::read);
        read.chain(self.0.values().filter(|s| s.read().is_none()).map(TimelineSlot::get))
    }
    /// Those that are not read here are those of `o`, the same objects: nothing changed them.
    pub(crate) fn unread_as_in(&self, o: &Timelines) -> bool {
        self.0.iter().all(|(k, s)| match s {
            TimelineSlot::Later(l) if l.read.get().is_none() => matches!(o.0.get(k), Some(TimelineSlot::Later(x)) if Arc::ptr_eq(l, x)),
            _ => true,
        })
    }
    /// One that is not read names one of these by its id: its text has it as a whole number.
    pub(crate) fn unread_name_any(&self, ids: impl Iterator<Item = Id>) -> bool {
        let unread: Vec<&Later> = self.0.values().filter_map(|s| match s {
            TimelineSlot::Later(l) if l.read.get().is_none() => Some(&**l),
            _ => None,
        }).collect();
        let ids: Vec<Id> = ids.collect();
        unread.iter().any(|l| ids.iter().any(|i| l.numbers().binary_search(i).is_ok()))
    }
    /// It is read (or there is none of that id).
    pub fn is_read(&self, id: &Id) -> bool {
        self.0.get(id).is_none_or(|s| s.read().is_some())
    }
    /// How many are not read yet.
    pub fn unread(&self) -> usize {
        self.0.values().filter(|s| s.read().is_none()).count()
    }
    /// Every timeline at a glance, in the order of their ids; one that is not read is seen of its text and stays unread.
    pub fn glances(&self) -> impl DoubleEndedIterator<Item = Glance> + Clone + '_ {
        self.0.values().map(TimelineSlot::glance)
    }
    /// One of them.
    pub fn glance(&self, id: &Id) -> Option<Glance> {
        self.0.get(id).map(TimelineSlot::glance)
    }
    /// What the clips of one show and use, on all its tracks; one that is not read is seen of its text and stays unread.
    pub fn clip_uses(&self, id: &Id) -> std::borrow::Cow<'_, [ClipUse]> {
        match self.0.get(id) {
            Some(TimelineSlot::Later(l)) => l.light().clips.as_slice().into(),
            Some(TimelineSlot::Here(s)) => Light::of(s).clips.into(),
            None => vec![].into(),
        }
    }
    /// A number of what one is as its file has it, as long as nobody has changed it since, whether it is read or not: whoever keeps a picture of it knows it
    /// again by that. None: it was changed or made here, or it was never read later.
    pub fn mark(&self, id: &Id) -> Option<u64> {
        match self.0.get(id)? {
            TimelineSlot::Later(l) => Some(*l.known.mark.get_or_init(|| pn_base::hash64(l.text().as_bytes(), 0))),
            TimelineSlot::Here(_) => None,
        }
    }
    /// Those that are not read, with the places that each names, without reading them.
    pub(crate) fn unread_with_places(&self) -> impl Iterator<Item = (Id, &[(crate::places::Place, String)])> + '_ {
        self.0.iter().filter_map(|(k, s)| match s {
            TimelineSlot::Later(l) if l.read.get().is_none() => Some((*k, l.places())),
            _ => None,
        })
    }
    /// All of them to be changed but these, which stay as they are (read or not).
    #[track_caller]
    pub(crate) fn values_mut_but<'a>(&'a mut self, but: &'a [Id]) -> impl Iterator<Item = &'a mut SequenceRef> + 'a {
        let b = blind();
        self.0.iter_mut().filter(move |(k, s)| !but.contains(k) && (!b || s.read().is_some())).map(|(_, s)| s.here())
    }
    /// The places that those that are not read name (`places::list`), without reading them.
    pub(crate) fn unread_places(&self) -> impl Iterator<Item = &(crate::places::Place, String)> + '_ {
        self.0.values().flat_map(|s| match s {
            TimelineSlot::Later(l) if l.read.get().is_none() => l.places(),
            _ => &[],
        })
    }
    /// Every one once, as it is where it is read (`Ok`) and at a glance with what its clips use where it is not (`Err`), without reading it.
    pub(crate) fn seen(&self) -> impl Iterator<Item = (Id, Result<&SequenceRef, &Light>)> + '_ {
        self.0.iter().map(|(k, s)| match (s, s.read()) {
            (_, Some(q)) => (*k, Ok(q)),
            (TimelineSlot::Later(l), None) => (*k, Err(l.light())),
            (TimelineSlot::Here(q), None) => (*k, Ok(q)),
        })
    }
    /// The same of those that are read, and of the others of those alone whose text has one of `words`.
    pub(crate) fn seen_having<'a>(&'a self, words: &'a [&'a str]) -> impl Iterator<Item = (Id, Result<&'a SequenceRef, &'a Light>)> + 'a {
        self.0.iter().filter_map(move |(k, s)| match (s, s.read()) {
            (_, Some(q)) => Some((*k, Ok(q))),
            (TimelineSlot::Later(l), None) if words.iter().any(|w| l.has(w)) => Some((*k, Err(l.light()))),
            _ => None,
        })
    }
    /// Those that are not read, at a glance with what their clips use, of their text.
    pub(crate) fn unread_lights(&self) -> impl Iterator<Item = (&Id, &Light)> + '_ {
        self.0.iter().filter_map(|(k, s)| match s {
            TimelineSlot::Later(l) if l.read.get().is_none() => Some((k, l.light())),
            _ => None,
        })
    }
    /// The same timelines, of which those that are not read and whose text `f` says yes of are read apart from these (and stay unread here): what is
    /// said of a few of them at opening (`colour_ids::may_be_unknown`).
    pub(crate) fn read_apart_where(&self, f: impl Fn(&str) -> bool) -> Timelines {
        let one = |s: &TimelineSlot| match s {
            TimelineSlot::Later(l) if l.read.get().is_none() && f(l.text()) => TimelineSlot::Here(crate::load::later(l.text(), &l.how)),
            s => s.clone(),
        };
        Timelines(self.0.iter().map(|(k, s)| (*k, one(s))).collect())
    }
    /// A timeline that is not read yet names `path` (as a text of its own: what a place is).
    pub(crate) fn unread_names(&self, path: &str) -> bool {
        let Ok(q) = serde_json::to_string(path) else { return true };
        self.0.values().any(|s| matches!(s, TimelineSlot::Later(l) if l.read.get().is_none() && l.text().contains(&q)))
    }
    /// The texts of those that are not read yet, as they are written where their file is now (`Later::writes`).
    pub(crate) fn unread_texts(&self) -> Vec<&str> {
        self.0.values().filter_map(|s| match s {
            TimelineSlot::Later(l) if l.read.get().is_none() => Some(l.written()),
            _ => None,
        }).collect()
    }
    /// Each asked once whether it is read: those that are read, and those that are not, as they are. One that another thread reads meanwhile is in one of
    /// the two, never in neither (as it can be when what is read and what is not are asked one after the other).
    pub fn parted(&self) -> Parted<'_> {
        let mut out = Parted { read: vec![], unread: vec![] };
        for (k, s) in &self.0 {
            match (s, s.read()) {
                (_, Some(q)) => out.read.push((k, q)),
                (TimelineSlot::Later(l), None) => out.unread.push((k, l)),
                (TimelineSlot::Here(_), None) => unreachable!(),
            }
        }
        out
    }
    /// The same timelines, each asked once whether it is read, of which those that are not stay so here whoever reads them meanwhile: what a file is
    /// written of (what it notes and what it says of them is of one and the same state). One that cannot be written as its text is read first (`writes`).
    pub(crate) fn frozen(&self) -> Timelines {
        let one = |s: &TimelineSlot| match (s, s.read()) {
            (TimelineSlot::Later(l), None) if !l.writable() => TimelineSlot::Here(l.get().clone()),
            (TimelineSlot::Later(l), None) => TimelineSlot::Later(Arc::new(l.copy(l.counted))),
            (_, Some(q)) => TimelineSlot::Here(q.clone()),
            (TimelineSlot::Here(_), None) => unreachable!(),
        };
        Timelines(self.0.iter().map(|(k, s)| (*k, one(s))).collect())
    }
    /// One that is read already, without reading it: for who saw it before, and may have seen it in another film (which has others of the same numbers).
    pub fn read_get(&self, id: &Id) -> Option<&SequenceRef> {
        self.0.get(id)?.read()
    }
    /// Both have the same timelines that were not read when they were parted (`Parted::unread_only`), as the same objects: what is asked of them is not
    /// whether they are read now.
    pub(crate) fn same_slots(&self, o: &Timelines) -> bool {
        let one = |a: &TimelineSlot, b: &TimelineSlot| match (a, b) {
            (TimelineSlot::Later(p), TimelineSlot::Later(q)) => Arc::ptr_eq(p, q),
            (TimelineSlot::Here(p), TimelineSlot::Here(q)) => Arc::ptr_eq(p, q),
            _ => false,
        };
        self.0.len() == o.0.len() && self.0.iter().zip(&o.0).all(|(x, y)| x.0 == y.0 && one(x.1, y.1))
    }
    /// Takes in those of these that it does not have, as they are.
    pub(crate) fn join(&mut self, o: Timelines) {
        for (k, s) in o.0 {
            self.0.entry(k).or_insert(s);
        }
    }
    /// Those that are read.
    pub(crate) fn read_only(&self) -> Timelines {
        Timelines(self.0.iter().filter(|(_, s)| s.read().is_some()).map(|(k, s)| (*k, s.clone())).collect())
    }
    /// Read later, as its file has it.
    pub(crate) fn later(&mut self, id: Id, l: Later) {
        self.0.insert(id, TimelineSlot::Later(Arc::new(l)));
    }
    /// The same timelines, of which those that are not read yet are read apart from these when they are (a file that is checked against its values).
    pub fn detached(&self) -> Timelines {
        let one = |s: &TimelineSlot| match (s, s.read()) {
            (TimelineSlot::Later(l), None) => TimelineSlot::Later(Arc::new(l.copy(false))),
            (_, Some(q)) => TimelineSlot::Here(q.clone()),
            (TimelineSlot::Here(_), None) => unreachable!(),
        };
        Timelines(self.0.iter().map(|(k, s)| (*k, one(s))).collect())
    }
    /// Both are the same object, or both are of one text of one file (copies of one that is read later: `frozen`, `detached`). None is read for it: one that
    /// is not read is no object that anybody else has.
    pub fn same(&self, id: &Id, o: &Timelines) -> bool {
        match (self.0.get(id), o.0.get(id)) {
            (Some(a), Some(b)) => a.same(b),
            (None, None) => true,
            _ => false,
        }
    }
    /// A number of what one is, read or not, by which it is known again in another session: the same for one that was edited and for what its file gives of
    /// it later. One that is not read is read apart for it, once.
    pub fn said(&self, id: &Id) -> Option<u64> {
        let of = |s: &crate::model::Sequence| crate::said::of(s).unwrap_or(0);
        Some(match self.0.get(id)? {
            TimelineSlot::Here(s) => of(s),
            TimelineSlot::Later(l) => *l.known.said.get_or_init(|| l.read.get().map_or_else(|| of(&crate::load::later(l.text(), &l.how)), |s| of(s))),
        })
    }
    /// What `f` says of one; one that is not read is read apart for it and stays unread here.
    pub fn apart<T>(&self, id: &Id, f: impl FnOnce(&crate::model::Sequence) -> T) -> Option<T> {
        Some(match self.0.get(id)? {
            TimelineSlot::Later(l) if l.read.get().is_none() => f(&crate::load::later(l.text(), &l.how)),
            s => f(s.get()),
        })
    }
    /// Takes the one of that id as `o` has it (read or not) in the place of its own.
    pub fn put_as(&mut self, id: &Id, o: &Timelines) {
        if let Some(s) = o.0.get(id) {
            self.0.insert(*id, s.clone());
        }
    }
}
/// The timelines, each asked once whether it is read (`Timelines::parted`). What is asked of those that were not read is not asked again: one that is
/// read since is one of them here.
pub struct Parted<'a> {
    /// Those that are read, in the order of their ids.
    pub read: Vec<(&'a Id, &'a SequenceRef)>,
    unread: Vec<(&'a Id, &'a Arc<Later>)>,
}
impl<'a> Parted<'a> {
    /// How many were not read.
    pub fn unread_len(&self) -> usize {
        self.unread.len()
    }
    /// Those that are read, as timelines.
    pub(crate) fn read_only(&self) -> Timelines {
        Timelines(self.read.iter().map(|(k, s)| (**k, TimelineSlot::Here((*s).clone()))).collect())
    }
    /// Those that are not read, as they are.
    pub(crate) fn unread_only(&self) -> Timelines {
        Timelines(self.unread.iter().map(|(k, l)| (**k, TimelineSlot::Later((*l).clone()))).collect())
    }
    /// One of those that are not read has one of these words in its text.
    pub fn unread_have(&self, words: &[&str]) -> bool {
        self.unread.iter().any(|&(_, l)| words.iter().any(|w| l.has(w)))
    }
    /// The places that those that are not read name (`places::list`), without reading them.
    pub(crate) fn unread_places(&self) -> impl Iterator<Item = &'a (crate::places::Place, String)> + '_ {
        self.unread.iter().flat_map(|&(_, l)| l.places())
    }
    /// The LUT files that those that are not read name, without reading them.
    pub fn unread_lut_files(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.unread_places().filter(|x| x.0 == crate::places::Place::Lut).map(|x| x.1.as_str())
    }
    /// Those that are not read, at a glance with what their clips use, of their text.
    pub(crate) fn unread_lights(&self) -> impl Iterator<Item = (&'a Id, &'a Light)> + '_ {
        self.unread.iter().map(|&(k, l)| (k, l.light()))
    }
    /// The places that a file written at `base` notes of those that are not read (`Later::noted_at`).
    pub(crate) fn unread_noted(&self, base: &std::path::Path) -> Vec<(crate::places::Place, String)> {
        self.unread.iter().flat_map(|&(_, l)| l.noted_at(base)).collect()
    }
}
/// A place in the timelines (`Timelines::entry`): what `BTreeMap` has of it.
pub struct Entry<'a> {
    map: &'a mut Timelines,
    id: Id,
}
impl<'a> Entry<'a> {
    pub fn or_insert_with(self, f: impl FnOnce() -> SequenceRef) -> &'a mut SequenceRef {
        self.map.0.entry(self.id).or_insert_with(|| TimelineSlot::Here(f())).here()
    }
    pub fn or_insert(self, s: SequenceRef) -> &'a mut SequenceRef {
        self.or_insert_with(|| s)
    }
}
impl std::ops::Index<&Id> for Timelines {
    type Output = SequenceRef;
    fn index(&self, id: &Id) -> &SequenceRef {
        self.get(id).expect("no timeline of that id")
    }
}
impl FromIterator<(Id, SequenceRef)> for Timelines {
    fn from_iter<I: IntoIterator<Item = (Id, SequenceRef)>>(it: I) -> Timelines {
        Timelines(it.into_iter().map(|(k, s)| (k, TimelineSlot::Here(s))).collect())
    }
}
impl From<BTreeMap<Id, SequenceRef>> for Timelines {
    fn from(m: BTreeMap<Id, SequenceRef>) -> Timelines {
        m.into_iter().collect()
    }
}
impl Extend<(Id, SequenceRef)> for Timelines {
    fn extend<I: IntoIterator<Item = (Id, SequenceRef)>>(&mut self, it: I) {
        self.0.extend(it.into_iter().map(|(k, s)| (k, TimelineSlot::Here(s))))
    }
}
impl IntoIterator for Timelines {
    type Item = (Id, SequenceRef);
    type IntoIter = Box<dyn DoubleEndedIterator<Item = (Id, SequenceRef)>>;
    #[track_caller]
    fn into_iter(self) -> Self::IntoIter {
        self.all(false);
        Box::new(self.0.into_iter().map(|(k, s)| (k, s.take())))
    }
}
impl<'a> IntoIterator for &'a Timelines {
    type Item = (&'a Id, &'a SequenceRef);
    type IntoIter = Box<dyn DoubleEndedIterator<Item = (&'a Id, &'a SequenceRef)> + 'a>;
    #[track_caller]
    fn into_iter(self) -> Self::IntoIter {
        Box::new(self.iter())
    }
}
impl<'a> IntoIterator for &'a mut Timelines {
    type Item = (&'a Id, &'a mut SequenceRef);
    type IntoIter = Box<dyn DoubleEndedIterator<Item = (&'a Id, &'a mut SequenceRef)> + 'a>;
    #[track_caller]
    fn into_iter(self) -> Self::IntoIter {
        Box::new(self.iter_mut())
    }
}
impl PartialEq for Timelines {
    fn eq(&self, o: &Timelines) -> bool {
        self.0.len() == o.0.len() && self.0.keys().zip(o.0.keys()).all(|(a, b)| a == b) && self.0.keys().all(|k| self.same(k, o) || **self.0[k].get() == **o.0[k].get())
    }
}
impl fmt::Debug for Timelines {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_map().entries(self.0.iter().map(|(k, s)| (k, s.get()))).finish()
    }
}

// ------------------------------------------------------------------ while a file is opened
thread_local! {
    static BLIND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// Runs `f`, which opens a file: what goes through the timelines (`keys`, `values`, `iter`, `retain` and their kin) goes through those that are read,
/// and leaves those that are read later, which are as this version wrote them; `get`, `contains_key` and `len` are of all of them.
pub(crate) fn opening<T>(f: impl FnOnce() -> T) -> T {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            BLIND.set(self.0)
        }
    }
    let _back = Back(BLIND.replace(true));
    f()
}
/// Within `opening`.
pub(crate) fn is_opening() -> bool {
    BLIND.get()
}
fn blind() -> bool {
    BLIND.get() || diagnose()
}
/// `POUNCE_LATER_TRACE=blind`: to find every place that goes through all timelines (`all`), none is read for it. Never so in use.
fn diagnose() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("POUNCE_LATER_TRACE").is_ok_and(|v| v == "blind"))
}

// ------------------------------------------------------------------ files
thread_local! {
    /// While a file is written of a project (`write`): timelines that are not read are named by a mark, which is replaced by their text.
    static MARKS: std::cell::RefCell<Option<Vec<Arc<Later>>>> = const { std::cell::RefCell::new(None) };
}
/// A file is being written (`write`): timelines that are not read are written as their file has them.
pub(crate) fn marking() -> bool {
    MARKS.with_borrow(Option::is_some)
}
/// What stands for a timeline that is not read while a file is written: nothing that a project holds begins so (no text of a project has the
/// character 0 and this number, which is new with every program).
fn mark() -> &'static str {
    static M: OnceLock<String> = OnceLock::new();
    M.get_or_init(|| {
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64) ^ (std::process::id() as u64) << 32;
        format!("\u{0}pounce-later-{n:016x}-")
    })
}
/// The text of the file that `f` writes into `out`, where timelines that are not read stand as their file has them: `compact` without the spaces and
/// lines that the file has between its values.
pub(crate) fn write<T>(out: &mut Vec<u8>, compact: bool, f: impl FnOnce(&mut Vec<u8>) -> T) -> T {
    struct Done(Option<Vec<Arc<Later>>>);
    impl Drop for Done {
        fn drop(&mut self) {
            MARKS.set(self.0.take())
        }
    }
    let _done = Done(MARKS.replace(Some(vec![])));
    let at = out.len();
    let r = f(out);
    let marks = MARKS.replace(None).unwrap_or_default();
    if marks.is_empty() {
        return r;
    }
    // (in the order in which they were written; each is a text of JSON, written with its quotes and the 0 as \u0000)
    let tail = out.split_off(at);
    let quoted = format!("\"{}", mark().replace('\u{0}', "\\u0000"));
    let mut rest = &tail[..];
    for l in &marks {
        let i = find(rest, quoted.as_bytes()).expect("a timeline that is not read is written where its mark is");
        out.extend_from_slice(&rest[..i]);
        let end = i + rest[i + 1..].iter().position(|b| *b == b'"').expect("the end of a mark") + 2;
        match compact {
            true => squeeze(l.written(), out),
            false => out.extend_from_slice(l.written().as_bytes()),
        }
        rest = &rest[end..];
    }
    out.extend_from_slice(rest);
    r
}
fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}
/// JSON without what stands between its values.
fn squeeze(text: &str, out: &mut Vec<u8>) {
    let (mut inside, mut escaped) = (false, false);
    for b in text.bytes() {
        if inside {
            out.push(b);
            match (escaped, b) {
                (true, _) => escaped = false,
                (false, b'\\') => escaped = true,
                (false, b'"') => inside = false,
                _ => {}
            }
        } else if !b.is_ascii_whitespace() {
            inside = b == b'"';
            out.push(b)
        }
    }
}
struct Mark<'a>(&'a Arc<Later>);
impl Serialize for Mark<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        MARKS.with_borrow_mut(|m| m.as_mut().map(|m| m.push(self.0.clone())));
        s.serialize_str(mark())
    }
}
impl Serialize for Timelines {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let marks = MARKS.with_borrow(Option::is_some);
        let mut m = s.serialize_map(Some(self.0.len()))?;
        for (k, slot) in &self.0 {
            match slot {
                // (one that cannot be written as its text is read for it: `writes`)
                TimelineSlot::Later(l) if marks && l.read.get().is_none() && l.writable() => m.serialize_entry(k, &Mark(l))?,
                s => m.serialize_entry(k, &**s.get())?,
            }
        }
        m.end()
    }
}
impl<'de> Deserialize<'de> for Timelines {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        BTreeMap::<Id, TimelineSlot>::deserialize(d).map(Timelines)
    }
}
/// A timeline that is read with its file is here.
impl<'de> Deserialize<'de> for TimelineSlot {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        SequenceRef::deserialize(d).map(TimelineSlot::Here)
    }
}

// ------------------------------------------------------------------ where they are in a file
/// The timelines of a file as this version writes it, where they are in its text: `"sequences"` of the file itself, each by its id. None: it is not
/// written so.
pub(crate) fn spans(text: &str) -> Option<Vec<(Id, Range<usize>)>> {
    // (a string holds no line break: this is the key of the file itself)
    let key = "\n  \"sequences\": {";
    let start = text.find(key)? + key.len();
    let b = text.as_bytes();
    let mut i = start;
    let mut out = vec![];
    loop {
        i += b[i..].iter().position(|c| !c.is_ascii_whitespace())?;
        match b[i] {
            b'}' => return Some(out),
            b',' => {
                i += 1;
                continue;
            }
            b'"' => {}
            _ => return None,
        }
        let end = i + 1 + b[i + 1..].iter().position(|c| *c == b'"')?;
        let id: Id = text[i + 1..end].parse().ok()?;
        i = end + 1;
        i += b[i..].iter().position(|c| !c.is_ascii_whitespace())?;
        (b[i] == b':').then_some(())?;
        i += 1;
        i += b[i..].iter().position(|c| !c.is_ascii_whitespace())?;
        (b[i] == b'{').then_some(())?;
        let from = i;
        i = value_end(b, i)?;
        out.push((id, from..i));
    }
}
/// Where the object or list that begins at `i` ends.
pub(crate) fn value_end(b: &[u8], mut i: usize) -> Option<usize> {
    let (mut depth, mut inside, mut escaped) = (0usize, false, false);
    while i < b.len() {
        let c = b[i];
        i += 1;
        if inside {
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, b'\\') => escaped = true,
                (false, b'"') => inside = false,
                _ => {}
            }
            continue;
        }
        match c {
            b'"' => inside = true,
            b'{' | b'[' => depth += 1,
            b'}' | b']' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}
/// The text of a file without the timelines of `later`, which are left out of its `"sequences"`: no larger than what is in it.
pub(crate) fn without(text: &str, spans: &[(Id, Range<usize>)], later: &[Id]) -> String {
    let mut out = String::with_capacity(text.len() - spans.iter().filter(|x| later.contains(&x.0)).map(|x| x.1.len()).sum::<usize>());
    let (first, last) = (spans.first().map_or(0, |s| s.1.start), spans.last().map_or(0, |s| s.1.end));
    // (from the first key to the end of the last value: what is kept, each with its key, between commas)
    let key_of = |r: &Range<usize>| text[..r.start].rfind("\n    \"").unwrap_or(r.start);
    let begin = spans.first().map_or(first, |s| key_of(&s.1));
    out.push_str(&text[..begin]);
    let kept: Vec<&str> = spans.iter().filter(|(id, _)| !later.contains(id)).map(|(_, r)| &text[key_of(r)..r.end]).collect();
    kept.iter().enumerate().for_each(|(i, k)| { if i > 0 { out.push(',') } out.push_str(k) });
    out.push_str(&text[last..]);
    out
}
#[cfg(test)]
mod asked_tests {
    use super::*;
    /// What a timeline that is not read yet is said to have of the words that edits ask for is what its text has: at its start, at its end, inside, and of
    /// words that only begin there.
    #[test]
    fn the_words_asked_for_are_those_of_the_text() {
        let texts = [
            String::new(),
            "{\n  \"name\": \"Reel 1\",\n  \"video\": []\n}".to_string(),
            "\"sequence\": 12, \"comp\": 3".to_string(),
            "{\"album\": true}".to_string(),
            "x \"album\": false \"gapless\": tru".to_string(),
            format!("{}\"gapless\": true", "a".repeat(100_000)),
            format!("\"comp\": {}", " ".repeat(70_000)),
            "\"sequence\":12 \"comp\" : 3".to_string(),
        ];
        for t in &texts {
            let bits = asked_of(t);
            for (k, w) in ASKED.iter().enumerate() {
                assert_eq!(bits & (1 << k) != 0, t.contains(w), "{w} in {:?}", &t[..t.len().min(60)]);
            }
        }
    }
    /// The text of a file without some of its timelines is the text with nothing else changed: the same values as of the file with those taken out of its
    /// `"sequences"`, of every choice of them (none, all, the first, the last, every other one, all but one), and the values left are as they were written.
    #[test]
    fn what_is_left_out_is_all_that_goes() {
        let mut p = crate::Project::default();
        for t in 0..7 {
            let name = if t == 3 { "Reel \\ \"3\" é".to_string() } else { format!("Reel {t}") };
            p.add_sequence(crate::Sequence { name, width: 1920 + t, height: 1080, ..Default::default() });
        }
        let text = crate::serialize::project_bytes(&p, None).unwrap();
        let spans = spans(&text).unwrap();
        let ids: Vec<Id> = spans.iter().map(|x| x.0).collect();
        assert_eq!(ids.len(), 7);
        let choices: Vec<Vec<Id>> = vec![vec![], ids.clone(), vec![ids[0]], vec![ids[6]], ids.iter().step_by(2).copied().collect(), ids[1..].to_vec(), ids[..6].to_vec(), vec![ids[2], ids[3], ids[4]]];
        for later in choices {
            let rest = without(&text, &spans, &later);
            let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
            v["sequences"].as_object_mut().unwrap().retain(|k, _| !later.contains(&k.parse().unwrap()));
            assert_eq!(serde_json::from_str::<serde_json::Value>(&rest).unwrap(), v, "{later:?}");
            assert!(spans.iter().filter(|x| !later.contains(&x.0)).all(|x| rest.contains(&text[x.1.clone()])), "{later:?}");
            assert!(later.len() < 2 || rest.capacity() < text.len(), "as large as the file: {later:?}");
        }
    }
}
